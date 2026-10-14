//! Screen capture for `[rgb] source = "screen"`: DXGI desktop duplication of one monitor on a
//! Direct3D device of the adapter that drives it, reduced to the RGB canvas on that GPU and
//! read back without stalling. The decisions (retry delays, rotation) are in
//! [`crate::capture`]; this module only talks to DXGI.
//!
//! Owned by the render thread, but independent of its device: capture never runs package
//! shaders, and a lost render device does not interrupt it (nor the other way round).

use std::time::Instant;

use tessera_core::Rect;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Graphics::Direct3D11::{ID3D11Buffer, ID3D11PixelShader, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180,
    DXGI_MODE_ROTATION_ROTATE270,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE, DXGI_ERROR_NOT_FOUND,
    DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter, IDXGIFactory1,
    IDXGIOutput, IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::Interface;

use super::compile::ShaderCache;
use super::gpu::{Gpu, GpuError, Readback, RenderTexture, is_device_lost};
use super::util::from_wide;
use crate::canvas::{CANVAS_HEIGHT, CANVAS_WIDTH, CpuImage};
use crate::capture::{Attempts, CaptureFailure, INTERMEDIATE, Rotation, rotation_transform};
use crate::plan::{CaptureTelemetry, FULL_REGION};
use crate::schedule::{FrameStats, Pacer};
use crate::shader::{CAPTURE_PS, CaptureConstants};

/// An open duplication with the objects that reduce its images.
struct Session {
    gpu: Gpu,
    output: String,
    duplication: IDXGIOutputDuplication,
    transform: [[f32; 3]; 2],
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    intermediate: RenderTexture,
    canvas: RenderTexture,
    readback: Readback,
}

/// A failure with its kind (for the retry policy) and a message.
type Failure = (CaptureFailure, String);

fn failure(what: &str, e: &windows::core::Error) -> Failure {
    let code = e.code();
    let kind = if code == DXGI_ERROR_ACCESS_LOST {
        CaptureFailure::AccessLost
    } else if code == E_ACCESSDENIED {
        CaptureFailure::AccessDenied
    } else if code == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
        CaptureFailure::Busy
    } else if code == DXGI_ERROR_SESSION_DISCONNECTED {
        CaptureFailure::Disconnected
    } else if is_device_lost(code) {
        CaptureFailure::DeviceLost
    } else {
        CaptureFailure::Unsupported
    };
    (kind, format!("{what}: {e}"))
}

fn gpu_failure(e: GpuError) -> Failure {
    match e {
        GpuError::Lost(m) => (CaptureFailure::DeviceLost, m),
        GpuError::Failed(m) => (CaptureFailure::Unsupported, m),
    }
}

const fn rotation(r: DXGI_MODE_ROTATION) -> Rotation {
    match r {
        DXGI_MODE_ROTATION_ROTATE90 => Rotation::Rotate90,
        DXGI_MODE_ROTATION_ROTATE180 => Rotation::Rotate180,
        DXGI_MODE_ROTATION_ROTATE270 => Rotation::Rotate270,
        _ => Rotation::Identity,
    }
}

/// Finds the adapter output that shows `rect` (desktop coordinates).
fn find_output(rect: &Rect) -> Result<(IDXGIAdapter, IDXGIOutput, String), Failure> {
    // SAFETY: plain factory creation.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(|e| failure("CreateDXGIFactory1", &e))?;
    for a in 0.. {
        // SAFETY: enumeration on a live factory; the end is reported as DXGI_ERROR_NOT_FOUND.
        let adapter = match unsafe { factory.EnumAdapters1(a) } {
            Ok(adapter) => adapter,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(failure("EnumAdapters1", &e)),
        };
        for o in 0.. {
            // SAFETY: as above.
            let output = match unsafe { adapter.EnumOutputs(o) } {
                Ok(output) => output,
                Err(_) => break,
            };
            // SAFETY: plain getter on a live output.
            let Ok(desc) = (unsafe { output.GetDesc() }) else { continue };
            let r = desc.DesktopCoordinates;
            if desc.AttachedToDesktop.as_bool()
                && Rect::from_ltrb(r.left, r.top, r.right, r.bottom) == *rect
                && let Ok(adapter) = adapter.cast::<IDXGIAdapter>()
            {
                return Ok((adapter, output, from_wide(&desc.DeviceName)));
            }
        }
    }
    Err((CaptureFailure::NoOutput, "no display output shows this monitor (display configuration changing?)".into()))
}

impl Session {
    fn open(cache: &ShaderCache, rect: &Rect) -> Result<Self, Failure> {
        let (adapter, output, name) = find_output(rect)?;
        let gpu = Gpu::on_adapter(cache, &adapter).map_err(gpu_failure)?;
        // DuplicateOutput1 lets Windows convert HDR desktops to 8-bit images for us; older
        // systems only have DuplicateOutput.
        let duplication = match output.cast::<IDXGIOutput5>() {
            // SAFETY: duplication of a live output with a device of its adapter; the process is
            // per-monitor DPI aware (v2), as DuplicateOutput1 requires.
            Ok(o5) => unsafe { o5.DuplicateOutput1(&gpu.device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]) },
            Err(_) => {
                let o1: IDXGIOutput1 = output.cast().map_err(|e| failure("IDXGIOutput1", &e))?;
                // SAFETY: as above.
                unsafe { o1.DuplicateOutput(&gpu.device) }
            }
        }
        .map_err(|e| failure("DuplicateOutput", &e))?;
        // SAFETY: plain getter on a live duplication.
        let desc = unsafe { duplication.GetDesc() };
        if desc.DesktopImageInSystemMemory.as_bool() {
            return Err((
                CaptureFailure::Unsupported,
                "the desktop image of this display is kept in system memory, which is not supported".into(),
            ));
        }
        let ps = gpu.internal_pixel_shader(cache, CAPTURE_PS).map_err(gpu_failure)?;
        let cb = gpu.constant_buffer(std::mem::size_of::<CaptureConstants>()).map_err(gpu_failure)?;
        let intermediate = gpu.render_texture(INTERMEDIATE.0, INTERMEDIATE.1).map_err(gpu_failure)?;
        let canvas = gpu.render_texture(CANVAS_WIDTH, CANVAS_HEIGHT).map_err(gpu_failure)?;
        let readback = gpu.readback(CANVAS_WIDTH, CANVAS_HEIGHT).map_err(gpu_failure)?;
        Ok(Self {
            gpu,
            output: name,
            duplication,
            transform: rotation_transform(rotation(desc.Rotation)),
            ps,
            cb,
            intermediate,
            canvas,
            readback,
        })
    }

    /// Takes the next desktop image if it changed and queues its reduction. Returns whether
    /// a new image was captured and whether it contained protected content.
    fn capture(&mut self) -> Result<Option<bool>, Failure> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: out pointers outlive the call; a zero timeout never blocks.
        match unsafe { self.duplication.AcquireNextFrame(0, &raw mut info, &raw mut resource) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) => return Err(failure("AcquireNextFrame", &e)),
        }
        // Only the pointer moved: the image is unchanged.
        let result = if info.LastPresentTime == 0 { Ok(None) } else { self.reduce(resource.as_ref()) };
        // The frame must be released before the next one can be acquired; the commands that
        // read it are queued in order before anything that could reuse it.
        // SAFETY: a frame was acquired above.
        if let Err(e) = unsafe { self.duplication.ReleaseFrame() }
            && result.is_ok()
        {
            return Err(failure("ReleaseFrame", &e));
        }
        result.map(|captured| captured.map(|()| info.ProtectedContentMaskedOut.as_bool()))
    }

    fn reduce(&mut self, resource: Option<&IDXGIResource>) -> Result<Option<()>, Failure> {
        let Some(resource) = resource else { return Ok(None) };
        let texture: ID3D11Texture2D = resource.cast().map_err(|e| failure("ID3D11Texture2D", &e))?;
        let srv = self.gpu.shader_view(&texture).map_err(gpu_failure)?;
        let constants = CaptureConstants::new(self.transform, self.intermediate.width, self.intermediate.height);
        self.gpu.filter(&self.intermediate, &self.ps, &self.cb, &constants, &srv).map_err(gpu_failure)?;
        self.gpu.downsample(&self.intermediate, &self.canvas, FULL_REGION).map_err(gpu_failure)?;
        self.readback.copy_from(&self.gpu, &self.canvas.texture);
        self.gpu.submit();
        Ok(Some(()))
    }
}

/// The capture of one monitor. See the module documentation.
pub(crate) struct ScreenCapture {
    cache: ShaderCache,
    monitor: String,
    rect: Rect,
    active: bool,
    session: Option<Session>,
    failure: Option<Failure>,
    attempts: Attempts,
    retry: Option<Instant>,
    pacer: Pacer,
    stats: FrameStats,
    protected: bool,
    image: Option<CpuImage>,
}

impl std::fmt::Debug for ScreenCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenCapture")
            .field("monitor", &self.monitor)
            .field("active", &self.active)
            .field("open", &self.session.is_some())
            .field("failure", &self.failure)
            .finish_non_exhaustive()
    }
}

impl ScreenCapture {
    pub(crate) fn new(cache: ShaderCache, monitor: &str, rect: Rect, active: bool, fps: u32) -> Self {
        tracing::info!(monitor, "screen capture for the RGB canvas");
        Self {
            cache,
            monitor: monitor.to_owned(),
            rect,
            active,
            session: None,
            failure: None,
            attempts: Attempts::default(),
            retry: None,
            pacer: Pacer::new(fps),
            stats: FrameStats::default(),
            protected: false,
            image: None,
        }
    }

    /// Whether this capture is for `monitor` at `rect`.
    pub(crate) fn captures(&self, monitor: &str, rect: &Rect) -> bool {
        self.monitor == monitor && self.rect == *rect
    }

    /// Follows the plan: pauses (and releases the duplication) while nothing can be seen.
    pub(crate) fn update(&mut self, active: bool, fps: u32) {
        self.pacer.set_fps(fps.min(60));
        if active != self.active {
            self.active = active;
            if active {
                self.retry = None;
                self.attempts.reset();
            } else {
                tracing::debug!("screen capture paused");
                self.session = None;
                self.stats.idle();
            }
        }
    }

    /// When the capture needs the render thread next (`None` = not until the plan changes).
    pub(crate) fn next_due(&self, now: Instant) -> Option<Instant> {
        if !self.active {
            return None;
        }
        if self.session.is_none() {
            return Some(self.retry.unwrap_or(now));
        }
        Some(self.pacer.deadline().unwrap_or(now))
    }

    /// Opens the duplication when due, takes a new image when due.
    pub(crate) fn tick(&mut self, now: Instant) {
        if !self.active {
            return;
        }
        if self.session.is_none() {
            if self.retry.is_some_and(|t| now < t) {
                return;
            }
            match Session::open(&self.cache, &self.rect) {
                Ok(session) => {
                    // After a temporary interruption (logged at debug level) the restart is not
                    // news either: a duplication that keeps getting lost right away must not
                    // fill the log.
                    if self.failure.take().is_some_and(|(kind, _)| kind.temporary()) {
                        tracing::debug!(output = %session.output, "screen capture started again");
                    } else {
                        tracing::info!(output = %session.output, "screen capture started");
                    }
                    self.session = Some(session);
                    self.attempts.opened(now);
                    self.retry = None;
                    self.pacer.reset();
                }
                Err(f) => {
                    self.fail(now, f);
                    return;
                }
            }
        }
        if !self.pacer.is_due(now) {
            return;
        }
        self.pacer.frame_done(now);
        let started = Instant::now();
        let Some(session) = self.session.as_mut() else { return };
        // The newest finished reduction (usually the previous frame's).
        match session.readback.read(&session.gpu) {
            Ok(Some(image)) => self.image = Some(image),
            Ok(None) => {}
            Err(e) => {
                self.fail(now, gpu_failure(e));
                return;
            }
        }
        match session.capture() {
            Ok(Some(protected)) => {
                self.protected = protected;
                self.stats.record(now, started.elapsed());
            }
            Ok(None) => {}
            Err(f) => self.fail(now, f),
        }
    }

    fn fail(&mut self, now: Instant, (kind, message): Failure) {
        let delay = self.attempts.failed(kind, now);
        if self.failure.as_ref().is_none_or(|(k, m)| *k != kind || *m != message) {
            if kind.temporary() {
                tracing::debug!("screen capture interrupted ({message}); retrying in {delay:?}");
            } else {
                tracing::warn!("screen capture failed ({message}); retrying in {delay:?}");
            }
        }
        self.session = None;
        self.failure = Some((kind, message));
        self.retry = Some(now + delay);
        self.stats.idle();
    }

    /// The newest captured picture, if there is one that was not taken yet.
    pub(crate) fn take_image(&mut self) -> Option<CpuImage> {
        self.image.take()
    }

    /// Whether new pictures keep coming (the LEDs follow at the full rate).
    pub(crate) fn live(&self) -> bool {
        self.active && self.session.is_some()
    }

    pub(crate) fn telemetry(&self) -> CaptureTelemetry {
        let state = match (&self.session, &self.failure) {
            _ if !self.active => "paused",
            (Some(_), _) => "capturing",
            (None, Some((kind, _))) if kind.temporary() => "waiting",
            (None, Some(_)) => "failed",
            (None, None) => "starting",
        };
        CaptureTelemetry {
            state: state.to_owned(),
            output: self.session.as_ref().map(|s| s.output.clone()),
            fps: self.stats.fps,
            protected_content: self.protected,
            error: self.failure.as_ref().map(|(_, m)| m.clone()),
        }
    }
}

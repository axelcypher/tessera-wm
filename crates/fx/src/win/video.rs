//! Video backgrounds with Media Foundation.
//!
//! One [`VideoPlayer`] per video file, whatever the number of monitors that show it: the render
//! thread copies the frame that is due into one texture, and every surface samples its part of
//! it (see `tessera_config::media`). A decoder thread reads the file with a Source Reader:
//!
//! * **Hardware decoding** where possible: the reader gets the render device through a DXGI
//!   device manager and converts to RGB on the GPU, so a frame is a texture of the render device
//!   and is copied on the GPU, never through the CPU. The render device is multithread protected
//!   for that (Media Foundation uses it from its own threads).
//! * **Software decoding** otherwise (no device manager, a driver without video support, WARP):
//!   the frames arrive as pixels and are uploaded.
//!
//! The video loops without a gap at the end and has no sound (only the first video stream is
//! read). Decoding runs ahead by at most [`QUEUE`] frames: while no monitor shows the video
//! (all of them paused) nobody takes frames, the queue stays full and the decoder thread sleeps,
//! so a paused video costs nothing. Frames are shown at the video's own rate, never faster.
//!
//! The render thread never touches the file: even whether it exists is checked on the decoder
//! thread (on a network drive that is away that alone takes about 20 seconds).
//!
//! Dropping a player never waits for its decoder thread on the render thread: a thread that is
//! still opening the file (negotiating the hardware decoder, reading from a slow network drive)
//! stops on its own once that returns, and a short-lived helper thread collects it.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Device, ID3D11Resource,
    ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFSample, IMFSourceReader, MF_E_INVALIDMEDIATYPE,
    MF_E_INVALIDSTREAMNUMBER, MF_E_NO_MORE_TYPES, MF_E_TOPO_CODEC_NOT_FOUND, MF_E_UNSUPPORTED_BYTESTREAM_TYPE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_GEOMETRIC_APERTURE, MF_MT_MAJOR_TYPE,
    MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_PD_DURATION,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_VERSION, MFCreateAttributes, MFCreateDXGIDeviceManager,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_LITE, MFShutdown, MFStartup,
    MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::VT_I8;
use windows::core::{HSTRING, Interface};

use super::gpu::{Gpu, GpuError, gpu_error};
use super::util::{ComGuard, Event};

/// Frames decoded ahead of the one shown.
pub(crate) const QUEUE: usize = 3;
/// How long the helper thread of a dropped player waits for its decoder thread.
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
/// The longest step of the playback clock (a stalled render thread does not skip ahead).
const MAX_STEP: Duration = Duration::from_millis(250);
/// The playback clock never runs further ahead of the shown frame than this (a decoder that
/// cannot keep up): the video slows down instead of skipping.
const MAX_LEAD: f64 = 0.5;
/// The frame rate assumed when the file does not say.
const DEFAULT_FPS: f64 = 30.0;

/// What is known about a video once it is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VideoInfo {
    /// Size of the visible picture in pixels.
    pub(crate) width: u32,
    /// See `width`.
    pub(crate) height: u32,
    /// Where the visible picture starts in a decoded frame (decoders pad frames to their block
    /// size, e.g. 1080 rows to 1088).
    pub(crate) offset: [u32; 2],
    /// Size of a decoded frame (the visible picture plus padding).
    pub(crate) coded: [u32; 2],
    /// The size the picture is shown at: the visible size with non-square pixels corrected.
    pub(crate) display: [u32; 2],
    /// Frames per second.
    pub(crate) fps: f64,
    /// Decoded on the GPU (frames are textures of the render device).
    pub(crate) hardware: bool,
}

/// The pixels of a decoded frame.
enum FrameData {
    /// A texture of the render device (hardware decoding); the sample keeps it alive and in use
    /// by nobody else until it is dropped.
    Gpu { texture: ID3D11Texture2D, subresource: u32, _sample: IMFSample },
    /// BGRX rows (software decoding).
    Cpu { pixels: Vec<u8>, pitch: usize },
}

/// A decoded frame waiting to be shown.
struct Frame {
    /// Presentation time in seconds since the start of the first loop.
    pts: f64,
    data: FrameData,
}

/// What the decoder thread hands to the render thread.
#[derive(Default)]
struct State {
    frames: VecDeque<Frame>,
    info: Option<VideoInfo>,
    error: Option<String>,
    stop: bool,
}

// SAFETY: the COM objects in a frame (a sample and its texture, both free-threaded Media
// Foundation and Direct3D 11 objects) are used by one thread at a time: created on the decoder
// thread, then only touched by the render thread, which takes them out of the queue.
unsafe impl Send for State {}

/// The state shared with the decoder thread.
struct Shared {
    state: Mutex<State>,
    /// Signalled when a frame was taken (room in the queue) or the player stops.
    room: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The texture the surfaces sample.
#[derive(Debug)]
struct Target {
    texture: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
}

/// What a player can show right now.
#[derive(Debug, Clone)]
pub(crate) enum VideoStatus {
    /// Opening the file or decoding the first frame.
    Loading,
    /// A frame is shown: the texture, its size and a counter that changes with every frame.
    /// `live` is false once the video broke after this frame: it is held, and no new frames
    /// come ([`VideoPlayer::error`] says why).
    Ready { srv: ID3D11ShaderResourceView, size: [u32; 2], serial: u64, live: bool },
    /// The video cannot be shown ([`VideoPlayer::error`] says why).
    Failed,
}

/// One video, decoded once for every monitor that shows it.
pub(crate) struct VideoPlayer {
    path: PathBuf,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    target: Option<Target>,
    /// Counts the frames shown.
    serial: u64,
    /// Presentation time of the shown frame.
    shown: Option<f64>,
    /// The playback position in seconds (`None` until the first frame).
    clock: Option<f64>,
    last: Option<Instant>,
    /// Why a frame could not be shown (an upload failed).
    error: Option<String>,
}

impl std::fmt::Debug for VideoPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoPlayer")
            .field("path", &self.path)
            .field("serial", &self.serial)
            .field("clock", &self.clock)
            .finish_non_exhaustive()
    }
}

impl VideoPlayer {
    /// Starts decoding `path` with the render device of `gpu` (hardware decoding unless the
    /// device is WARP). `wake` is signalled when the first frame or an error arrives. Returns at
    /// once: the file is not touched on the calling (render) thread.
    pub(crate) fn open(gpu: &Gpu, path: &Path, wake: Arc<Event>) -> Self {
        Self::open_checked(gpu, path, wake, Path::is_file)
    }

    /// [`Self::open`] with the check whether the file exists (`exists`; the tests give it one
    /// that blocks). The check runs on the decoder thread like everything else that touches the
    /// file: on a network drive that is away it alone takes about 20 seconds.
    pub(crate) fn open_checked(
        gpu: &Gpu,
        path: &Path,
        wake: Arc<Event>,
        exists: impl FnOnce(&Path) -> bool + Send + 'static,
    ) -> Self {
        let device = (!gpu.software).then(|| gpu.device.clone()).filter(|_| gpu.protect_for_video());
        let thread_path = path.to_path_buf();
        let device = DeviceHandle(device);
        Self::spawn(path, move |shared| {
            let device = device;
            if !exists(&thread_path) {
                // Dropped meanwhile: nobody waits for the answer.
                if !shared.lock().stop {
                    set_failed(shared, &wake, format!("{} does not exist", thread_path.display()));
                }
                return;
            }
            decoder(&thread_path, device.0.as_ref(), shared, &wake);
        })
    }

    /// A player without a decoder thread.
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            shared: Arc::new(Shared { state: Mutex::new(State::default()), room: Condvar::new() }),
            thread: None,
            target: None,
            serial: 0,
            shown: None,
            clock: None,
            last: None,
            error: None,
        }
    }

    /// A player whose decoder thread runs `decode` (the tests give it a stand-in).
    fn spawn(path: &Path, decode: impl FnOnce(&Shared) + Send + 'static) -> Self {
        let mut player = Self::new(path);
        let shared = Arc::clone(&player.shared);
        match std::thread::Builder::new().name("fx-video".into()).spawn(move || decode(&shared)) {
            Ok(handle) => player.thread = Some(handle),
            Err(e) => player.shared.lock().error = Some(format!("cannot start the video decoder: {e}")),
        }
        player
    }

    /// What the video looks like, once open.
    pub(crate) fn info(&self) -> Option<VideoInfo> {
        self.shared.lock().info
    }

    /// What the surfaces can show. A video that played and then broke keeps its last frame (no
    /// longer `live`).
    pub(crate) fn status(&self) -> VideoStatus {
        let failed = self.failed();
        match &self.target {
            Some(t) if self.serial > 0 => {
                // The shown size corrects non-square pixels.
                let size = self.info().map_or([t.width, t.height], |i| i.display);
                VideoStatus::Ready { srv: t.srv.clone(), size, serial: self.serial, live: !failed }
            }
            _ if failed => VideoStatus::Failed,
            _ => VideoStatus::Loading,
        }
    }

    /// Whether the video cannot be shown or stopped playing (no more frames come).
    pub(crate) fn failed(&self) -> bool {
        self.error.is_some() || self.shared.lock().error.is_some()
    }

    /// Whether the video plays: it showed a frame and more come.
    pub(crate) fn is_live(&self) -> bool {
        self.serial > 0 && !self.failed()
    }

    /// The presentation time of the shown frame (tests).
    #[cfg(test)]
    pub(crate) const fn shown_pts(&self) -> Option<f64> {
        self.shown
    }

    /// Frames decoded and waiting (tests).
    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        self.shared.lock().frames.len()
    }

    /// The error, if the video cannot be shown (or stopped playing).
    pub(crate) fn error(&self) -> Option<String> {
        self.error.clone().or_else(|| self.shared.lock().error.clone())
    }

    /// Advances playback to `now` (only while `playing`: some monitor shows the video) and puts
    /// the frame that is due into the texture. Only the loss of the device is an error; a frame
    /// that cannot be copied marks the video as failed.
    pub(crate) fn advance(&mut self, gpu: &Gpu, now: Instant, playing: bool) -> Result<(), GpuError> {
        // A broken video holds its last frame (frames still queued are left alone).
        if self.failed() {
            return Ok(());
        }
        if playing {
            if let (Some(clock), Some(last)) = (self.clock.as_mut(), self.last) {
                *clock += now.saturating_duration_since(last).min(MAX_STEP).as_secs_f64();
            }
            self.last = Some(now);
        } else {
            self.last = None;
        }
        let frame = {
            let mut state = self.shared.lock();
            // The first frame is shown at once and starts the clock.
            if self.clock.is_none()
                && let Some(first) = state.frames.front()
            {
                self.clock = Some(first.pts);
            }
            let clock = self.clock.unwrap_or(0.0);
            let mut due = None;
            while state.frames.front().is_some_and(|f| f.pts <= clock + 1e-4) {
                due = state.frames.pop_front();
            }
            if due.is_some() {
                self.shared.room.notify_all();
            }
            due
        };
        let Some(frame) = frame else { return Ok(()) };
        if let Some(clock) = self.clock.as_mut() {
            *clock = clock.min(frame.pts + MAX_LEAD);
        }
        match self.show(gpu, &frame) {
            Ok(()) => {
                self.serial += 1;
                self.shown = Some(frame.pts);
                Ok(())
            }
            Err(GpuError::Failed(e)) => {
                tracing::warn!(path = %self.path.display(), "cannot show a video frame: {e}");
                self.error = Some(e);
                Ok(())
            }
            Err(lost) => Err(lost),
        }
    }

    /// Copies `frame` into the texture the surfaces sample.
    fn show(&mut self, gpu: &Gpu, frame: &Frame) -> Result<(), GpuError> {
        let info = self.shared.lock().info.ok_or_else(|| GpuError::Failed("video frame without format".into()))?;
        match &frame.data {
            FrameData::Gpu { texture, subresource, .. } => {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                // SAFETY: plain getter on a live texture.
                unsafe { texture.GetDesc(&raw mut desc) };
                let target = self.target(gpu, info.width, info.height, desc.Format)?;
                // Only the visible part of the (padded) frame.
                let [x, y] = info.offset;
                let region = D3D11_BOX {
                    left: x.min(desc.Width),
                    top: y.min(desc.Height),
                    front: 0,
                    right: (x + info.width).min(desc.Width),
                    bottom: (y + info.height).min(desc.Height),
                    back: 1,
                };
                let source: ID3D11Resource = texture.cast().map_err(|e| gpu_error("ID3D11Resource", &e))?;
                let dest: ID3D11Resource = target.texture.cast().map_err(|e| gpu_error("ID3D11Resource", &e))?;
                gpu.copy_region(&dest, &source, *subresource, &region);
            }
            FrameData::Cpu { pixels, pitch } => {
                let target = self.target(gpu, info.width, info.height, DXGI_FORMAT_B8G8R8A8_UNORM)?;
                if *pitch < info.width as usize * 4 || pixels.len() < pitch * info.height as usize {
                    return Err(GpuError::Failed("video frame smaller than its format".into()));
                }
                gpu.update_texture(&target.texture, pixels, *pitch);
            }
        }
        Ok(())
    }

    /// The texture of the shown frame, (re)created for `width` × `height` pixels of `format`.
    fn target(&mut self, gpu: &Gpu, width: u32, height: u32, format: DXGI_FORMAT) -> Result<&Target, GpuError> {
        let fits = self.target.as_ref().is_some_and(|t| (t.width, t.height, t.format) == (width, height, format));
        if !fits {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width.max(1),
                Height: height.max(1),
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let texture = gpu.texture_2d(&desc)?;
            let srv = gpu.shader_view(&texture)?;
            self.target = Some(Target { texture, srv, width, height, format });
        }
        self.target.as_ref().ok_or_else(|| GpuError::Failed("no video texture".into()))
    }
}

impl Drop for VideoPlayer {
    /// Stops the decoder without waiting for it: the render thread must not stall while a
    /// decoder finishes opening a file (hundreds of milliseconds, more on a slow drive).
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            state.stop = true;
            // Frames hold textures of the device; they go now, not with the thread.
            state.frames.clear();
        }
        self.shared.room.notify_all();
        let Some(handle) = self.thread.take() else { return };
        if handle.is_finished() {
            collect(handle, &self.path);
            return;
        }
        // The decoder stops on its own (it looks at `stop` before every frame, also right after
        // opening the file); a helper thread collects it. Without a helper it exits alone.
        let path = self.path.clone();
        let helper = std::thread::Builder::new().name("fx-video-stop".into()).spawn(move || {
            let deadline = Instant::now() + STOP_TIMEOUT;
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if handle.is_finished() {
                collect(handle, &path);
            } else {
                // A read that hangs (a network file): the thread exits once the read returns.
                tracing::warn!(path = %path.display(), "the video decoder did not stop in time");
            }
        });
        if let Err(e) = helper {
            tracing::debug!(path = %self.path.display(), "the video decoder stops on its own ({e})");
        }
    }
}

/// Joins a decoder thread that has finished.
fn collect(handle: JoinHandle<()>, path: &Path) {
    if handle.join().is_err() {
        tracing::error!(path = %path.display(), "the video decoder panicked");
    }
}

/// The render device handed to the decoder thread.
struct DeviceHandle(Option<ID3D11Device>);

// SAFETY: Direct3D 11 devices are free-threaded; the device is multithread protected before it
// is handed over (`Gpu::protect_for_video`), because Media Foundation also uses its context.
unsafe impl Send for DeviceHandle {}

/// Why a video cannot be decoded, in words.
fn describe(e: &windows::core::Error) -> String {
    let code = e.code();
    if code == MF_E_UNSUPPORTED_BYTESTREAM_TYPE {
        "the file is not a video Windows can read (unknown container or damaged file)".into()
    } else if [MF_E_TOPO_CODEC_NOT_FOUND, MF_E_INVALIDMEDIATYPE, MF_E_NO_MORE_TYPES].contains(&code) {
        "no decoder for this video format is installed (for example HEVC needs the \"HEVC Video Extensions\" \
         from the Microsoft Store), or the video cannot be converted to RGB"
            .into()
    } else if code == MF_E_INVALIDSTREAMNUMBER {
        "the file has no video stream".into()
    } else {
        format!("cannot decode the video: {e}")
    }
}

/// Media Foundation is started for the life of the decoder thread.
struct MediaFoundation;

impl MediaFoundation {
    fn start() -> Result<Self, String> {
        // SAFETY: plain call; balanced by `MFShutdown` in `Drop`.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.map(|()| Self).map_err(|e| {
            format!("Media Foundation is not available ({e}); on Windows N install the Media Feature Pack")
        })
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: balances the successful `MFStartup` of this thread.
        let _ = unsafe { MFShutdown() };
    }
}

/// An open video.
struct Reader {
    reader: IMFSourceReader,
    info: VideoInfo,
    /// Length of one loop in seconds (0 = unknown).
    duration: f64,
    /// Bytes per row of software frames (negative: bottom-up rows).
    stride: i32,
    /// Keeps the device manager alive as long as the reader.
    _manager: Option<IMFDXGIDeviceManager>,
}

/// The device manager that lends `device` to Media Foundation.
fn device_manager(device: &ID3D11Device) -> windows::core::Result<IMFDXGIDeviceManager> {
    let mut token = 0u32;
    let mut manager = None;
    // SAFETY: out pointers that outlive the call.
    unsafe { MFCreateDXGIDeviceManager(&raw mut token, &raw mut manager) }?;
    let manager = manager.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    // SAFETY: the device is live and multithread protected; the token is the manager's.
    unsafe { manager.ResetDevice(device, token) }?;
    Ok(manager)
}

/// Opens `path` for RGB32 frames, on the GPU with `device`, otherwise in memory.
fn open_reader(path: &Path, device: Option<&ID3D11Device>) -> windows::core::Result<Reader> {
    let manager = device.map(device_manager).transpose()?;
    let mut attributes = None;
    // SAFETY: out pointer that outlives the call.
    unsafe { MFCreateAttributes(&raw mut attributes, 3) }?;
    let attributes =
        attributes.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    // SAFETY: setting attributes of a live attribute store.
    unsafe {
        match &manager {
            Some(m) => {
                attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, m)?;
                attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            }
            None => attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?,
        }
    }
    // SAFETY: a file path and a live attribute store.
    let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path), &attributes) }?;
    let first = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: stream selection and media types of the reader created above.
    let (info, stride) = unsafe {
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(first, true)?;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(first, None, &wanted)?;
        read_format(&reader, manager.is_some())?
    };
    // SAFETY: the duration is a UINT64 attribute of the media source (100 ns units).
    let duration = unsafe { reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) }
        .ok()
        // SAFETY: a VT_UI8 value; reading the union member of that type.
        .map_or(0.0, |v| unsafe { v.Anonymous.Anonymous.Anonymous.uhVal } as f64 / 1e7);
    Ok(Reader { reader, info, duration, stride, _manager: manager })
}

/// The frame size, rate and row stride of the reader's current output type.
///
/// # Safety
///
/// `reader` must be a live source reader with a selected video stream.
unsafe fn read_format(reader: &IMFSourceReader, hardware: bool) -> windows::core::Result<(VideoInfo, i32)> {
    let first = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: guaranteed by the caller.
    let current = unsafe { reader.GetCurrentMediaType(first) }?;
    // SAFETY: attributes of a live media type; `MF_MT_FRAME_SIZE` packs width and height.
    let size = unsafe { current.GetUINT64(&MF_MT_FRAME_SIZE) }?;
    let coded = [(size >> 32) as u32, (size & 0xffff_ffff) as u32];
    // The visible part of the padded frame: the minimum display aperture, else the geometric
    // one (an `MFVideoArea`: offsets as 16.16 fixed point, then the size).
    let mut area = [0u8; 16];
    let aperture = [MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_GEOMETRIC_APERTURE]
        .iter()
        // SAFETY: the blob is copied into `area`, whose length is passed along.
        .find(|key| unsafe { current.GetBlob(*key, &mut area, None) }.is_ok())
        .map(|_| {
            let int = |at: usize| i32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]]);
            let offset = |at: usize| i16::from_le_bytes([area[at + 2], area[at + 3]]);
            visible_area([offset(0), offset(4)], [int(8), int(12)], coded)
        });
    let (offset, [width, height]) = aperture.unwrap_or(([0, 0], coded));
    // SAFETY: as above; the pixel aspect ratio packs numerator and denominator.
    let display = unsafe { current.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO) }
        .ok()
        .map_or([width, height], |par| display_size([width, height], ((par >> 32) as u32, (par & 0xffff_ffff) as u32)));
    // SAFETY: as above; the rate packs numerator and denominator.
    let fps = unsafe { current.GetUINT64(&MF_MT_FRAME_RATE) }.ok().map_or(DEFAULT_FPS, |r| {
        let (num, den) = ((r >> 32) as f64, (r & 0xffff_ffff) as f64);
        if num > 0.0 && den > 0.0 { num / den } else { DEFAULT_FPS }
    });
    // SAFETY: as above; RGB rows are bottom-up unless the stride says otherwise.
    let stride = unsafe { current.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(-(coded[0] as i32 * 4), |s| s as i32);
    let fps = fps.clamp(1.0, 240.0);
    Ok((VideoInfo { width, height, offset, coded, display, fps, hardware }, stride))
}

/// The visible part of a frame `coded` pixels large, from an aperture's offset and size
/// (clamped into the frame; an empty aperture is the whole frame).
pub(crate) fn visible_area(offset: [i16; 2], size: [i32; 2], coded: [u32; 2]) -> ([u32; 2], [u32; 2]) {
    let x = u32::try_from(offset[0]).unwrap_or(0).min(coded[0]);
    let y = u32::try_from(offset[1]).unwrap_or(0).min(coded[1]);
    let w = u32::try_from(size[0]).unwrap_or(0).min(coded[0] - x);
    let h = u32::try_from(size[1]).unwrap_or(0).min(coded[1] - y);
    if w == 0 || h == 0 { ([0, 0], coded) } else { ([x, y], [w, h]) }
}

/// The size a picture of `size` pixels with the pixel aspect ratio `par` (numerator,
/// denominator) is shown at: wider pixels widen it.
pub(crate) fn display_size(size: [u32; 2], par: (u32, u32)) -> [u32; 2] {
    if par.0 == 0 || par.1 == 0 || par.0 == par.1 {
        return size;
    }
    let width = (f64::from(size[0]) * f64::from(par.0) / f64::from(par.1)).round();
    [(width as u32).max(1), size[1]]
}

/// Opens the video: on the GPU if possible, otherwise in memory.
fn open(path: &Path, device: Option<&ID3D11Device>) -> Result<Reader, String> {
    if let Some(device) = device {
        match open_reader(path, Some(device)) {
            Ok(reader) => return Ok(reader),
            Err(e) => {
                tracing::info!(path = %path.display(), "no hardware decoding ({e}); decoding the video in software");
            }
        }
    }
    open_reader(path, None).map_err(|e| describe(&e))
}

/// Seeks to the start (looping).
fn rewind(reader: &IMFSourceReader) -> windows::core::Result<()> {
    let mut position = PROPVARIANT::default();
    // SAFETY: a zeroed PROPVARIANT; the type and the matching union member are set.
    unsafe {
        (*position.Anonymous.Anonymous).vt = VT_I8;
        (*position.Anonymous.Anonymous).Anonymous.hVal = 0;
    }
    // SAFETY: the GUID_NULL time format (100 ns units) and a VT_I8 position.
    unsafe { reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &raw const position) }
}

/// The pixels or texture of a decoded sample.
fn frame_data(sample: IMFSample, info: &VideoInfo, stride: i32) -> windows::core::Result<FrameData> {
    if info.hardware {
        // SAFETY: the sample's first buffer; on the GPU path it is normally a DXGI buffer.
        let buffer = unsafe { sample.GetBufferByIndex(0) }?;
        // A decoder without Direct3D support can deliver frames in system memory even with the
        // device manager: such a frame is copied like a software frame (below).
        if let Ok(dxgi) = buffer.cast::<IMFDXGIBuffer>() {
            let mut texture: Option<ID3D11Texture2D> = None;
            // SAFETY: asks the buffer for its texture interface; `texture` receives an owned one.
            unsafe { dxgi.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast()) }?;
            // SAFETY: plain getter.
            let subresource = unsafe { dxgi.GetSubresourceIndex() }?;
            let texture =
                texture.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
            return Ok(FrameData::Gpu { texture, subresource, _sample: sample });
        }
    }
    // SAFETY: a contiguous copy of the sample's buffers.
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }?;
    // The visible part of the (padded) frame: rows `top..top + height`, bytes `left..left + row`.
    let (width, height) = (info.width as usize, info.height as usize);
    let (left, top, coded_height) = (info.offset[0] as usize * 4, info.offset[1] as usize, info.coded[1] as usize);
    let row = width * 4;
    let mut pixels = vec![0u8; row * height];
    if let Ok(two_d) = buffer.cast::<IMF2DBuffer>() {
        let (mut scan0, mut pitch) = (std::ptr::null_mut::<u8>(), 0i32);
        // SAFETY: locks the buffer; `scan0` is the top row and `pitch` the (signed) distance
        // between rows, valid until `Unlock2D`.
        unsafe { two_d.Lock2D(&raw mut scan0, &raw mut pitch) }?;
        if !scan0.is_null() && pitch.unsigned_abs() as usize >= left + row && top + height <= coded_height {
            for y in 0..height {
                let line = (top + y) as isize * pitch as isize + left as isize;
                // SAFETY: row `top + y` of the locked frame starts `(top + y) * pitch` bytes
                // from the top row; `left + row` bytes of it are within the pitch (checked).
                let src = unsafe { std::slice::from_raw_parts(scan0.offset(line), row) };
                pixels[y * row..(y + 1) * row].copy_from_slice(src);
            }
        }
        // SAFETY: balances `Lock2D`.
        unsafe { two_d.Unlock2D() }?;
    } else {
        let (mut data, mut length) = (std::ptr::null_mut::<u8>(), 0u32);
        // SAFETY: locks the buffer for reading; `length` bytes at `data` until `Unlock`.
        unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut length)) }?;
        let pitch = stride.unsigned_abs() as usize;
        let fits = pitch >= left + row && top + height <= coded_height && length as usize >= pitch * coded_height;
        if !data.is_null() && fits {
            // SAFETY: `length` bytes are readable (checked above).
            let all = unsafe { std::slice::from_raw_parts(data, length as usize) };
            for y in 0..height {
                // Bottom-up rows (negative stride) start with the last row.
                let line = if stride < 0 { coded_height - 1 - (top + y) } else { top + y };
                let start = line * pitch + left;
                pixels[y * row..(y + 1) * row].copy_from_slice(&all[start..start + row]);
            }
        }
        // SAFETY: balances `Lock`.
        unsafe { buffer.Unlock() }?;
    }
    Ok(FrameData::Cpu { pixels, pitch: row })
}

/// The video cannot be shown (or stopped playing): hands `message` to the render thread and
/// wakes it. The render thread logs it (once per series of attempts, see `render.rs`).
fn set_failed(shared: &Shared, wake: &Event, message: String) {
    shared.lock().error = Some(message);
    wake.set();
}

/// The decoder thread: opens the video, then decodes frames into the queue (waiting while it is
/// full) and starts over at the end, until the player stops or the video breaks.
fn decoder(path: &Path, device: Option<&ID3D11Device>, shared: &Shared, wake: &Event) {
    let fail = |message: String| {
        tracing::debug!(path = %path.display(), "video cannot be shown: {message}");
        set_failed(shared, wake, message);
    };
    let _com = match ComGuard::mta() {
        Ok(com) => com,
        Err(e) => return fail(e),
    };
    let _mf = match MediaFoundation::start() {
        Ok(mf) => mf,
        Err(e) => return fail(e),
    };
    // Dropped already: opening (seconds on a slow drive) would be for nothing.
    if shared.lock().stop {
        return;
    }
    let mut reader = match open(path, device) {
        Ok(reader) => reader,
        Err(e) => return fail(e),
    };
    tracing::info!(
        path = %path.display(),
        width = reader.info.width,
        height = reader.info.height,
        fps = reader.info.fps,
        hardware = reader.info.hardware,
        "video opened"
    );
    shared.lock().info = Some(reader.info);
    let first = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let frame_time = 1.0 / reader.info.fps;
    let (mut offset, mut last_pts, mut frames) = (0.0f64, 0.0f64, 0u64);
    // Loops in a row without a frame: the file has none.
    let mut empty_loops = 0;
    loop {
        {
            let mut state = shared.lock();
            while state.frames.len() >= QUEUE && !state.stop {
                state = shared.room.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
            if state.stop {
                return;
            }
        }
        let (mut flags, mut timestamp, mut sample) = (0u32, 0i64, None::<IMFSample>);
        // SAFETY: a synchronous read of the selected stream; the out pointers outlive the call.
        let read = unsafe {
            reader.reader.ReadSample(
                first,
                0,
                None,
                Some(&raw mut flags),
                Some(&raw mut timestamp),
                Some(&raw mut sample),
            )
        };
        if let Err(e) = read {
            return fail(describe(&e));
        }
        let flags = flags as i32;
        if flags & MF_SOURCE_READERF_ERROR.0 != 0 {
            return fail("the video stream reported an error (damaged file?)".into());
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 != 0 {
            // SAFETY: the reader is live and its video stream selected.
            match unsafe { read_format(&reader.reader, reader.info.hardware) } {
                Ok((info, stride)) => {
                    reader.info = info;
                    reader.stride = stride;
                    shared.lock().info = Some(info);
                }
                Err(e) => return fail(describe(&e)),
            }
        }
        if let Some(sample) = sample {
            let pts = offset + timestamp as f64 / 1e7;
            match frame_data(sample, &reader.info, reader.stride) {
                Ok(data) => {
                    let mut state = shared.lock();
                    let first_frame = frames == 0;
                    state.frames.push_back(Frame { pts, data });
                    drop(state);
                    if first_frame {
                        wake.set();
                    }
                    frames += 1;
                    empty_loops = 0;
                    last_pts = last_pts.max(pts);
                }
                Err(e) => return fail(describe(&e)),
            }
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 != 0 {
            empty_loops += 1;
            if empty_loops > 1 {
                return fail("the video has no frames".into());
            }
            // The next loop starts one frame after the last one (or after the file's length).
            offset = (last_pts + frame_time).max(offset + reader.duration);
            if let Err(e) = rewind(&reader.reader) {
                return fail(format!("cannot restart the video: {e}"));
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::mpsc;

    use windows::Win32::Media::MediaFoundation::{MFCreateMemoryBuffer, MFCreateSample};

    use super::*;
    use crate::win::bench::temp_cache;

    fn info(width: u32, height: u32, hardware: bool) -> VideoInfo {
        VideoInfo {
            width,
            height,
            offset: [0, 0],
            coded: [width, height],
            display: [width, height],
            fps: 30.0,
            hardware,
        }
    }

    /// Dropping a player whose decoder is busy (still opening a file on a slow drive, which it
    /// does without looking at `stop`) returns at once instead of waiting for the decoder.
    #[test]
    fn dropping_a_player_does_not_wait_for_its_decoder() {
        let (started, wait) = mpsc::channel();
        let player = VideoPlayer::spawn(Path::new("slow.mp4"), move |_| {
            let _ = started.send(());
            std::thread::sleep(Duration::from_millis(1500));
        });
        wait.recv().unwrap();
        let t = Instant::now();
        drop(player);
        assert!(t.elapsed() < Duration::from_millis(100), "the drop blocked for {:?}", t.elapsed());
        // A decoder that has finished is collected at once.
        let player = VideoPlayer::spawn(Path::new("done.mp4"), |_| {});
        let deadline = Instant::now() + Duration::from_secs(5);
        while player.thread.as_ref().is_some_and(|h| !h.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(player);
    }

    /// P11v2-M1: `open` does not look at the file on the calling (render) thread. A check that
    /// blocks (a network drive that is away: about 20 s) runs on the decoder thread; `open`
    /// returns at once, the player loads meanwhile and fails afterwards; dropping it while the
    /// check still runs does not wait either.
    #[test]
    fn opening_never_waits_for_the_file_system() {
        let (cache, dir) = temp_cache("video-slow-check");
        let gpu = Gpu::warp(&cache).unwrap();
        let slow = |_: &Path| {
            std::thread::sleep(Duration::from_millis(1500));
            false
        };
        let wake = Arc::new(Event::new().unwrap());
        let t = Instant::now();
        let mut player = VideoPlayer::open_checked(&gpu, Path::new(r"\\nas\away\video.mp4"), Arc::clone(&wake), slow);
        assert!(t.elapsed() < Duration::from_millis(200), "open blocked for {:?}", t.elapsed());
        assert!(matches!(player.status(), VideoStatus::Loading) && !player.failed());
        player.advance(&gpu, Instant::now(), true).unwrap();
        assert!(t.elapsed() < Duration::from_millis(200), "advance blocked for {:?}", t.elapsed());
        // The answer comes later, with a wake-up of the render thread.
        wake.wait(Some(Duration::from_secs(10)));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !player.failed() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(player.status(), VideoStatus::Failed), "{:?}", player.status());
        assert!(player.error().is_some_and(|e| e.ends_with("does not exist")), "{:?}", player.error());
        drop(player);
        // Dropped while the check still runs: returns at once, and no error is set afterwards.
        let player = VideoPlayer::open_checked(&gpu, Path::new("slow.mp4"), Arc::new(Event::new().unwrap()), slow);
        let t = Instant::now();
        drop(player);
        assert!(t.elapsed() < Duration::from_millis(100), "the drop blocked for {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// P11v2-M1 against a real unreachable network path (an address of the documentation range,
    /// RFC 5737): `open` returns at once, the check takes its time on the decoder thread. Not in
    /// the regular suite: it needs the network stack and waits for its timeout (about 20 s).
    #[test]
    #[ignore = "waits for the timeout of an unreachable network path"]
    #[allow(clippy::print_stdout)]
    fn opening_a_video_on_an_unreachable_share_returns_at_once() {
        let (cache, dir) = temp_cache("video-unc");
        let gpu = Gpu::warp(&cache).unwrap();
        let t = Instant::now();
        let player =
            VideoPlayer::open(&gpu, Path::new(r"\\192.0.2.1\share\video.mp4"), Arc::new(Event::new().unwrap()));
        let opened = t.elapsed();
        let deadline = Instant::now() + Duration::from_secs(60);
        while !player.failed() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("open returned after {opened:?}; the decoder thread answered after {:?}", t.elapsed());
        assert!(opened < Duration::from_millis(200), "open blocked for {opened:?}");
        assert!(player.error().is_some_and(|e| e.ends_with("does not exist")), "{:?}", player.error());
        drop(player);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A video that breaks while it plays holds its last frame, no longer `live`, and shows no
    /// further frames; it counts as failed (so it is opened again later).
    #[test]
    fn a_video_that_breaks_holds_its_last_frame() {
        let (cache, dir) = temp_cache("video-break");
        let gpu = Gpu::warp(&cache).unwrap();
        let (breaks, wait) = mpsc::channel::<()>();
        let mut player = VideoPlayer::spawn(Path::new("breaks.mp4"), move |shared| {
            {
                let mut state = shared.lock();
                state.info = Some(info(2, 2, false));
                for (i, pts) in [0.0, 1.0].into_iter().enumerate() {
                    let pixels = vec![u8::try_from(i * 100).unwrap_or(0); 16];
                    state.frames.push_back(Frame { pts, data: FrameData::Cpu { pixels, pitch: 8 } });
                }
            }
            let _ = wait.recv();
            shared.lock().error = Some("the stream broke".into());
        });
        let start = Instant::now();
        while !player.is_live() && start.elapsed() < Duration::from_secs(10) {
            player.advance(&gpu, Instant::now(), true).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(matches!(player.status(), VideoStatus::Ready { serial: 1, live: true, .. }), "{:?}", player.status());
        breaks.send(()).unwrap();
        while !player.failed() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(player.failed() && !player.is_live());
        // The second frame is due a second later, but a broken video stands still.
        player.advance(&gpu, start + Duration::from_secs(2), true).unwrap();
        player.advance(&gpu, start + Duration::from_secs(3), true).unwrap();
        assert!(
            matches!(player.status(), VideoStatus::Ready { serial: 1, live: false, .. }),
            "the last frame is held: {:?}",
            player.status()
        );
        assert_eq!(player.error().as_deref(), Some("the stream broke"));
        drop(player);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// On the GPU path a decoder may still hand out a frame in system memory: it is copied like a
    /// software frame instead of failing the video.
    #[test]
    fn frames_in_system_memory_on_the_gpu_path_are_copied() {
        let _com = ComGuard::mta().unwrap();
        let _mf = MediaFoundation::start().unwrap();
        let (width, height) = (4u32, 2u32);
        let bytes: Vec<u8> = (0..width * height * 4).map(|i| u8::try_from(i).unwrap_or(0)).collect();
        let length = u32::try_from(bytes.len()).unwrap();
        // SAFETY: a new memory buffer of `length` bytes, written while it is locked; the sample
        // takes a reference to it.
        let sample = unsafe {
            let buffer = MFCreateMemoryBuffer(length).unwrap();
            let mut data = std::ptr::null_mut();
            buffer.Lock(&raw mut data, None, None).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
            buffer.Unlock().unwrap();
            buffer.SetCurrentLength(length).unwrap();
            let sample = MFCreateSample().unwrap();
            sample.AddBuffer(&buffer).unwrap();
            sample
        };
        let stride = i32::try_from(width * 4).unwrap();
        match frame_data(sample, &info(width, height, true), stride).unwrap() {
            FrameData::Cpu { pixels, pitch } => {
                assert_eq!(pitch, 16);
                assert_eq!(pixels, bytes, "the rows of the frame, top to bottom");
            }
            FrameData::Gpu { .. } => panic!("a frame in system memory has no texture"),
        }
    }
}

//! The render thread: owns the Direct3D 11 device, one swap chain per wallpaper window, the RGB
//! canvas and the RGB [`DeviceManager`].
//!
//! It reconciles its objects with the latest [`RenderPlan`] (from the controller) and window
//! list (from the UI thread), renders every consumer whose frame is due and then sleeps on a
//! waitable timer until the next deadline, or indefinitely when nothing is due (everything
//! paused or idle), waking early when a command arrives. It never spins: every consumer that is
//! due either renders or is rescheduled.
//!
//! Programs are compiled and their textures decoded on a worker thread ([`super::compile`]);
//! until a new program is ready, a surface keeps showing the previous one (or the fallback
//! colour), so hot reload never flashes.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use tessera_config::RgbConfig;
use tessera_core::Rect;
use tessera_rgb::DeviceManager;
use windows::Win32::Foundation::{POINT, WAIT_FAILED};
use windows::Win32::Graphics::Direct3D11::{ID3D11PixelShader, ID3D11RenderTargetView, ID3D11ShaderResourceView};
use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use super::compile::{PrepareJob, Prepared, ShaderCache, spawn_worker};
use super::gpu::{Gpu, GpuError, Readback, RenderTexture, STALLED_SWAP_CHAIN, SwapTarget};
use super::util::{Event, WaitableTimer, hwnd_from_isize, msg, post_to_ui};
use crate::audio::SharedAudio;
use crate::canvas::{CANVAS_HEIGHT, CANVAS_WIDTH, CpuImage, Flash, blend_flash};
use crate::control::ControlEvent;
use crate::package::Program;
use crate::package::params::PackedParams;
use crate::plan::{
    CanvasSource, GpuTelemetry, RenderPlan, RgbPlan, ShaderStatus, SharedTelemetry, SurfaceKey, SurfacePlan,
    SurfaceTelemetry,
};
use crate::rgb_ext;
use crate::schedule::{FrameStats, Pacer, ShaderClock};
use crate::service::Input;
use crate::shader::FrameConstants;

/// Shown by a wallpaper whose program cannot run (a calm dark grey, close to most themes).
const WALLPAPER_FALLBACK: [f32; 4] = [0.059, 0.063, 0.078, 1.0];
/// Shown on the RGB canvas when the effect cannot run (LEDs dark).
const EFFECT_FALLBACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Device update rate while the canvas content cannot change (keeps devices that fall back to
/// their own effect after a timeout, like WLED, on our colours without wasting CPU).
const RGB_KEEPALIVE_FPS: u32 = 2;
/// Telemetry is published at most this often while rendering.
const TELEMETRY_INTERVAL: Duration = Duration::from_secs(1);
const GPU_RETRY_MIN: Duration = Duration::from_secs(1);
const GPU_RETRY_MAX: Duration = Duration::from_secs(30);
/// Delay before retrying a failed swap chain creation.
const SWAP_RETRY: Duration = Duration::from_secs(2);

/// A wallpaper window as reported by the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SurfaceWindow {
    pub(crate) key: SurfaceKey,
    /// The window handle as an integer.
    pub(crate) hwnd: isize,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Window area in screen coordinates (for the `mouse` input).
    pub(crate) screen: Rect,
}

/// Commands for the render thread.
#[derive(Debug)]
pub(crate) enum RenderCommand {
    /// The desired render state.
    Plan(Box<RenderPlan>),
    /// The current wallpaper windows.
    Windows(Vec<SurfaceWindow>),
    /// A program prepared by the worker.
    Prepared(Box<Prepared>),
    /// Turn the LEDs off, release everything and exit.
    Shutdown,
}

/// Sends commands to the render thread and wakes it up.
#[derive(Debug, Clone)]
pub(crate) struct RenderSender {
    tx: Sender<RenderCommand>,
    wake: Arc<Event>,
}

impl RenderSender {
    /// Queues a command; returns `false` if the render thread is gone.
    pub(crate) fn send(&self, command: RenderCommand) -> bool {
        let ok = self.tx.send(command).is_ok();
        if ok {
            self.wake.set();
        }
        ok
    }
}

/// A running render thread.
#[derive(Debug)]
pub(crate) struct RenderThread {
    pub(crate) sender: RenderSender,
    /// Signalled when the thread has released everything and is about to exit (also after a
    /// panic).
    pub(crate) done: Arc<Event>,
    pub(crate) handle: JoinHandle<()>,
}

/// Signals `done` when dropped, i.e. on every exit path of the thread including unwinding.
struct DoneGuard(Arc<Event>);

impl Drop for DoneGuard {
    fn drop(&mut self) {
        self.0.set();
    }
}

/// Starts the render thread and its program worker.
pub(crate) fn spawn(
    control: Sender<ControlEvent>,
    telemetry: SharedTelemetry,
    audio: SharedAudio,
) -> Result<RenderThread, String> {
    let wake = Arc::new(Event::new().map_err(|e| format!("CreateEvent: {e}"))?);
    let done = Arc::new(Event::manual().map_err(|e| format!("CreateEvent: {e}"))?);
    let (tx, rx) = crossbeam_channel::unbounded();
    let sender = RenderSender { tx, wake: Arc::clone(&wake) };
    let (jobs, _worker) = spawn_worker(sender.clone()).map_err(|e| format!("cannot start the shader worker: {e}"))?;
    let thread_done = Arc::clone(&done);
    let handle = std::thread::Builder::new()
        .name("fx-render".into())
        .spawn(move || {
            let _done = DoneGuard(thread_done);
            match WaitableTimer::new() {
                Ok(timer) => {
                    tracing::debug!(high_resolution = timer.high_resolution, "frame timer created");
                    Renderer::new(rx, wake, timer, jobs, control, telemetry, audio).run();
                }
                Err(e) => tracing::error!("cannot create the frame timer; rendering is disabled: {e}"),
            }
        })
        .map_err(|e| format!("cannot start the render thread: {e}"))?;
    Ok(RenderThread { sender, done, handle })
}

/// GPU objects of a prepared program.
#[derive(Debug)]
struct GpuProgram {
    hash: u64,
    name: String,
    ps: ID3D11PixelShader,
    textures: [Option<ID3D11ShaderResourceView>; 4],
    audio: bool,
    mouse: bool,
}

#[derive(Debug)]
enum ProgramState {
    Pending,
    Ready(Rc<GpuProgram>),
    /// Shows the fallback colour (the reason was reported to the controller and logged).
    Failed,
}

#[derive(Debug)]
struct ProgramEntry {
    program: Arc<Program>,
    state: ProgramState,
    /// The cached bytecode was already rejected once.
    recompiled: bool,
}

/// What a consumer should draw this frame.
#[derive(Debug, Clone)]
enum Show {
    Program(Rc<GpuProgram>),
    Fallback,
    /// Nothing new yet (keep the current frame).
    Keep,
}

/// Picks the program to show for `hash`, keeping the current one while a new one is pending.
fn resolve(programs: &HashMap<u64, ProgramEntry>, hash: u64, current: Option<&Rc<GpuProgram>>) -> Show {
    match programs.get(&hash).map(|e| &e.state) {
        Some(ProgramState::Ready(p)) => Show::Program(Rc::clone(p)),
        Some(ProgramState::Failed) => Show::Fallback,
        Some(ProgramState::Pending) | None => match current {
            Some(p) => Show::Program(Rc::clone(p)),
            None => Show::Keep,
        },
    }
}

/// A wallpaper surface.
#[derive(Debug)]
struct Surface {
    window: SurfaceWindow,
    swap: Option<SwapTarget>,
    swap_retry: Option<Instant>,
    offscreen: Option<RenderTexture>,
    shown: Option<Rc<GpuProgram>>,
    showing_fallback: bool,
    clock: ShaderClock,
    pacer: Pacer,
    stats: FrameStats,
    paused: bool,
    /// Render one frame even while paused (new or resized swap chain, new program).
    needs_frame: bool,
    /// We hold a frame slot of the latency waitable object (waited but not yet presented).
    token: bool,
    not_ready_since: Option<Instant>,
}

impl Surface {
    fn new(window: SurfaceWindow) -> Self {
        Self {
            window,
            swap: None,
            swap_retry: None,
            offscreen: None,
            shown: None,
            showing_fallback: false,
            clock: ShaderClock::default(),
            pacer: Pacer::new(30),
            stats: FrameStats::default(),
            paused: false,
            needs_frame: true,
            token: false,
            not_ready_since: None,
        }
    }

    /// Draws one frame into `backbuffer` (through the offscreen texture when scaling or when the
    /// RGB canvas samples this surface).
    fn draw(
        &mut self,
        gpu: &Gpu,
        plan: &SurfacePlan,
        (backbuffer, width, height): (&ID3D11RenderTargetView, u32, u32),
        scale: f32,
        rgb: Option<(&mut Canvas, [f32; 4])>,
        audio: &SharedAudio,
    ) -> Result<(), GpuError> {
        let Some(program) = self.shown.clone() else {
            gpu.clear(backbuffer, WALLPAPER_FALLBACK);
            self.offscreen = None;
            return Ok(());
        };
        let offscreen_size = (scaled(width, scale), scaled(height, scale));
        if scale < 0.999 || rgb.is_some() {
            if self.offscreen.as_ref().is_none_or(|t| (t.width, t.height) != offscreen_size) {
                self.offscreen = Some(gpu.render_texture(offscreen_size.0, offscreen_size.1)?);
            }
        } else {
            self.offscreen = None;
        }
        let (rw, rh) = self.offscreen.as_ref().map_or((width, height), |t| (t.width, t.height));
        let constants = frame_constants(
            &mut self.clock,
            &program,
            &plan.params,
            plan.monitor_index,
            (rw, rh),
            audio,
            Some(&self.window.screen),
        );
        match &self.offscreen {
            Some(target) => {
                gpu.draw_program(&target.rtv, rw, rh, &program.ps, &program.textures, &constants)?;
                gpu.blit(target, backbuffer, width, height);
                if let Some((canvas, region)) = rgb {
                    gpu.downsample(target, &canvas.target, region)?;
                    canvas.readback.copy_from(gpu, &canvas.target.texture);
                }
                Ok(())
            }
            None => gpu.draw_program(backbuffer, width, height, &program.ps, &program.textures, &constants),
        }
    }

    fn drop_swap_chain(&mut self) {
        self.swap = None;
        self.offscreen = None;
        self.token = false;
        self.not_ready_since = None;
        self.needs_frame = true;
    }

    /// When this surface next needs the thread (`None` = not until something changes).
    fn next_due(&self, plan: Option<&SurfacePlan>, now: Instant) -> Option<Instant> {
        let plan = plan?;
        if plan.paused && !self.needs_frame {
            return None;
        }
        if self.swap.is_none() {
            return Some(self.swap_retry.unwrap_or(now));
        }
        // A frame dropped for back pressure (see `render_surface`) reschedules the pacer, so a
        // pending `needs_frame` waits for the next slot instead of spinning.
        Some(self.pacer.deadline().unwrap_or(now))
    }
}

/// The RGB canvas on the GPU.
#[derive(Debug)]
struct Canvas {
    target: RenderTexture,
    readback: Readback,
}

/// The effect rendered to the canvas.
#[derive(Debug, Default)]
struct EffectState {
    shown: Option<Rc<GpuProgram>>,
    showing_fallback: bool,
    clock: ShaderClock,
    pacer: Option<Pacer>,
}

/// RGB devices.
struct Rgb {
    manager: DeviceManager,
    config: Arc<RgbConfig>,
    pacer: Pacer,
    image: CpuImage,
    /// `all_off` was sent for the current "off" period.
    off: bool,
    aspect: f32,
    stats: FrameStats,
}

impl std::fmt::Debug for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rgb").field("off", &self.off).field("aspect", &self.aspect).finish_non_exhaustive()
    }
}

struct Renderer {
    rx: Receiver<RenderCommand>,
    wake: Arc<Event>,
    timer: WaitableTimer,
    jobs: Sender<PrepareJob>,
    control: Sender<ControlEvent>,
    telemetry: SharedTelemetry,
    audio: SharedAudio,
    cache: ShaderCache,
    plan: RenderPlan,
    windows: Vec<SurfaceWindow>,
    gpu: Option<Gpu>,
    gpu_error: Option<String>,
    gpu_retry: Option<Instant>,
    gpu_backoff: Duration,
    gpu_created: Option<Instant>,
    programs: HashMap<u64, ProgramEntry>,
    surfaces: Vec<Surface>,
    canvas: Option<Canvas>,
    effect: EffectState,
    rgb: Option<Rgb>,
    published: Option<Instant>,
    telemetry_dirty: bool,
}

impl Renderer {
    fn new(
        rx: Receiver<RenderCommand>,
        wake: Arc<Event>,
        timer: WaitableTimer,
        jobs: Sender<PrepareJob>,
        control: Sender<ControlEvent>,
        telemetry: SharedTelemetry,
        audio: SharedAudio,
    ) -> Self {
        Self {
            rx,
            wake,
            timer,
            jobs,
            control,
            telemetry,
            audio,
            cache: ShaderCache::default(),
            plan: RenderPlan::default(),
            windows: Vec::new(),
            gpu: None,
            gpu_error: None,
            gpu_retry: None,
            gpu_backoff: GPU_RETRY_MIN,
            gpu_created: None,
            programs: HashMap::new(),
            surfaces: Vec::new(),
            canvas: None,
            effect: EffectState::default(),
            rgb: None,
            published: None,
            telemetry_dirty: true,
        }
    }

    fn run(mut self) {
        loop {
            loop {
                match self.rx.try_recv() {
                    Ok(RenderCommand::Shutdown) | Err(TryRecvError::Disconnected) => {
                        self.shutdown();
                        return;
                    }
                    Ok(command) => self.command(command),
                    Err(TryRecvError::Empty) => break,
                }
            }
            let now = Instant::now();
            self.ensure_gpu(now);
            if let Err(e) = self.render_due(now) {
                self.handle_gpu_error(e);
            }
            self.publish(Instant::now());
            self.wait();
        }
    }

    // ---- commands ------------------------------------------------------------------------

    fn command(&mut self, command: RenderCommand) {
        match command {
            RenderCommand::Plan(plan) => self.apply_plan(*plan),
            RenderCommand::Windows(windows) => self.apply_windows(windows),
            RenderCommand::Prepared(prepared) => self.prepared(*prepared),
            RenderCommand::Shutdown => {}
        }
        self.telemetry_dirty = true;
    }

    fn apply_plan(&mut self, plan: RenderPlan) {
        // RGB devices.
        match plan.rgb.as_ref() {
            None => {
                if let Some(rgb) = self.rgb.take() {
                    tracing::info!("RGB disabled; switching the LEDs off");
                    rgb_ext::shutdown(rgb.manager);
                }
            }
            Some(r) => match self.rgb.as_mut() {
                Some(rgb) => {
                    if !Arc::ptr_eq(&rgb.config, &r.config) && *rgb.config != *r.config {
                        rgb.manager.update_config(&r.config);
                    }
                    rgb.config = Arc::clone(&r.config);
                }
                None => {
                    tracing::info!(devices = r.config.devices.len(), "RGB enabled");
                    self.rgb = Some(Rgb {
                        manager: DeviceManager::new(&r.config),
                        config: Arc::clone(&r.config),
                        pacer: Pacer::new(r.fps),
                        image: CpuImage::solid([0.0; 3]),
                        off: false,
                        aspect: 0.0,
                        stats: FrameStats::default(),
                    });
                }
            },
        }
        if let (Some(rgb), Some(r)) = (&mut self.rgb, &plan.rgb) {
            if r.canvas.is_none() {
                if !rgb.off {
                    rgb.manager.all_off();
                    rgb.off = true;
                    rgb.stats.idle();
                }
            } else {
                rgb.off = false;
            }
        }
        if !matches!(plan.rgb.as_ref().and_then(|r| r.canvas.as_ref()), Some(CanvasSource::Effect { .. })) {
            self.effect.pacer = None;
        }
        self.plan = plan;
        self.request_programs();
        self.evict_programs();
    }

    fn apply_windows(&mut self, windows: Vec<SurfaceWindow>) {
        // Release surfaces whose window is gone or was replaced.
        let mut released = Vec::new();
        self.surfaces.retain_mut(|s| {
            let still = windows.iter().any(|w| w.hwnd == s.window.hwnd && w.key == s.window.key);
            if !still {
                s.drop_swap_chain();
                released.push(s.window.hwnd);
            }
            still
        });
        if !released.is_empty() {
            if let Some(gpu) = &self.gpu {
                // Make sure the swap chains are really gone before the windows are destroyed.
                gpu.flush();
            }
            for hwnd in released {
                post_to_ui(msg::RELEASED, hwnd as usize, 0);
            }
        }
        for w in &windows {
            match self.surfaces.iter_mut().find(|s| s.window.hwnd == w.hwnd) {
                Some(s) => {
                    if s.window.width != w.width || s.window.height != w.height {
                        s.needs_frame = true;
                    }
                    s.window = w.clone();
                }
                None => self.surfaces.push(Surface::new(w.clone())),
            }
        }
        self.windows = windows;
    }

    fn all_programs(&self) -> Vec<Arc<Program>> {
        let mut list: Vec<Arc<Program>> = self.plan.surfaces.iter().map(|s| Arc::clone(&s.program)).collect();
        if let Some(CanvasSource::Effect { program, .. }) = self.plan.rgb.as_ref().and_then(|r| r.canvas.as_ref()) {
            list.push(Arc::clone(program));
        }
        list
    }

    /// Submits programs of the plan that are not known yet (only while a device exists).
    fn request_programs(&mut self) {
        if self.gpu.is_none() {
            return;
        }
        for program in self.all_programs() {
            if self.programs.contains_key(&program.hash) {
                continue;
            }
            let state = match &program.source {
                // Invalid packages are reported by the service from the program itself.
                Err(_) => ProgramState::Failed,
                Ok(_) => {
                    if self.jobs.send(PrepareJob { program: Arc::clone(&program), skip_cache: false }).is_err() {
                        tracing::error!("the shader worker is not running");
                        ProgramState::Failed
                    } else {
                        ProgramState::Pending
                    }
                }
            };
            self.programs.insert(program.hash, ProgramEntry { program, state, recompiled: false });
        }
    }

    fn evict_programs(&mut self) {
        let used: Vec<u64> = self.all_programs().iter().map(|p| p.hash).collect();
        self.programs.retain(|hash, _| used.contains(hash));
    }

    fn prepared(&mut self, prepared: Prepared) {
        enum Outcome {
            Ready(GpuProgram),
            Failed(String),
            /// The cached bytecode was rejected; a fresh compilation was requested.
            Recompiling,
        }
        let Some(gpu) = &self.gpu else { return };
        let Some(entry) = self.programs.get_mut(&prepared.hash) else { return };
        if !matches!(entry.state, ProgramState::Pending) {
            return;
        }
        let outcome = match prepared.result {
            Err(e) => Outcome::Failed(e),
            Ok(p) => match gpu.pixel_shader(&p.bytecode) {
                Err(GpuError::Failed(e)) if p.from_cache.is_some() && !entry.recompiled => {
                    // A damaged or foreign cache entry: drop it and compile again.
                    tracing::warn!(name = %prepared.name, "cached shader rejected ({e}); recompiling");
                    if let Some(path) = &p.from_cache {
                        ShaderCache::invalidate(path);
                    }
                    entry.recompiled = true;
                    if self.jobs.send(PrepareJob { program: Arc::clone(&entry.program), skip_cache: true }).is_ok() {
                        Outcome::Recompiling
                    } else {
                        Outcome::Failed("the shader worker is not running".into())
                    }
                }
                Err(GpuError::Lost(e)) => {
                    // The next GPU call reports the loss and recreates everything.
                    tracing::debug!("{e}");
                    return;
                }
                Err(e) => Outcome::Failed(e.to_string()),
                Ok(ps) => {
                    let mut textures: [Option<ID3D11ShaderResourceView>; 4] = Default::default();
                    let mut failed = None;
                    for (slot, image) in &p.textures {
                        match gpu.image_texture(image.width, image.height, &image.rgba) {
                            Ok(srv) => {
                                if let Some(t) = textures.get_mut(*slot as usize) {
                                    *t = Some(srv);
                                }
                            }
                            Err(e) => {
                                failed = Some(format!("textures.t{slot}: {e}"));
                                break;
                            }
                        }
                    }
                    match failed {
                        Some(e) => Outcome::Failed(e),
                        None => Outcome::Ready(GpuProgram {
                            hash: prepared.hash,
                            name: prepared.name.clone(),
                            ps,
                            textures,
                            audio: entry.program.audio,
                            mouse: entry.program.mouse,
                        }),
                    }
                }
            },
        };
        let error = match outcome {
            Outcome::Recompiling => return,
            Outcome::Ready(program) => {
                tracing::info!(kind = prepared.kind.as_str(), name = %prepared.name, "program ready");
                entry.state = ProgramState::Ready(Rc::new(program));
                None
            }
            Outcome::Failed(e) => {
                tracing::warn!(kind = prepared.kind.as_str(), name = %prepared.name, "program failed: {e}");
                entry.state = ProgramState::Failed;
                Some(e)
            }
        };
        let status = ShaderStatus { kind: prepared.kind, name: prepared.name, hash: prepared.hash, error };
        let _ = self.control.send(ControlEvent::Input(Input::Shader(status)));
    }

    // ---- device lifecycle ------------------------------------------------------------------

    fn ensure_gpu(&mut self, now: Instant) {
        let needed = self.plan.needs_gpu();
        if !needed {
            if self.gpu.is_some() {
                tracing::info!("nothing to render; releasing the GPU device");
                self.release_gpu();
                self.gpu_backoff = GPU_RETRY_MIN;
            }
            return;
        }
        if self.gpu.is_some() || self.gpu_retry.is_some_and(|t| now < t) {
            return;
        }
        match Gpu::new(&self.cache) {
            Ok(gpu) => {
                self.gpu = Some(gpu);
                self.gpu_error = None;
                self.gpu_retry = None;
                self.gpu_created = Some(now);
                self.request_programs();
            }
            Err(e) => {
                tracing::error!("cannot create the GPU device: {e}; retrying in {:?}", self.gpu_backoff);
                self.gpu_error = Some(e.to_string());
                self.gpu_retry = Some(now + self.gpu_backoff);
                self.gpu_backoff = (self.gpu_backoff * 2).min(GPU_RETRY_MAX);
            }
        }
        self.telemetry_dirty = true;
    }

    /// Drops every GPU object (swap chains are recreated for the same windows later).
    fn release_gpu(&mut self) {
        for s in &mut self.surfaces {
            s.drop_swap_chain();
            s.shown = None;
        }
        self.canvas = None;
        self.effect.shown = None;
        self.programs.clear();
        if let Some(gpu) = &self.gpu {
            gpu.flush();
        }
        self.gpu = None;
        self.telemetry_dirty = true;
    }

    fn handle_gpu_error(&mut self, error: GpuError) {
        match error {
            GpuError::Lost(message) => {
                let reason = self.gpu.as_ref().and_then(Gpu::removed_reason).unwrap_or_default();
                tracing::error!("{message} (reason: {reason}); recreating the device");
                // Repeated losses shortly after creation back off; an isolated one (driver
                // update, TDR) recovers immediately.
                let now = Instant::now();
                let recent = self.gpu_created.is_some_and(|t| now.duration_since(t) < Duration::from_secs(10));
                self.release_gpu();
                self.gpu_error = Some(message);
                if recent {
                    self.gpu_retry = Some(now + self.gpu_backoff);
                    self.gpu_backoff = (self.gpu_backoff * 2).min(GPU_RETRY_MAX);
                } else {
                    self.gpu_retry = None;
                    self.gpu_backoff = GPU_RETRY_MIN;
                }
            }
            GpuError::Failed(message) => {
                tracing::warn!("{message}");
                self.gpu_error = Some(message);
            }
        }
    }

    // ---- rendering -------------------------------------------------------------------------

    /// Renders every consumer that is due. A failure of one consumer is logged and does not
    /// affect the others (each failure path reschedules its consumer); only the loss of the
    /// device is returned.
    fn render_due(&mut self, now: Instant) -> Result<(), GpuError> {
        fn contain(result: Result<(), GpuError>) -> Result<(), GpuError> {
            match result {
                Err(GpuError::Failed(e)) => {
                    tracing::warn!("{e}");
                    Ok(())
                }
                other => other,
            }
        }
        contain(self.update_canvas_target())?;
        for i in 0..self.surfaces.len() {
            contain(self.render_surface(i, now))?;
        }
        contain(self.render_effect(now))?;
        contain(self.update_devices(now))
    }

    fn canvas_source(&self) -> Option<&CanvasSource> {
        self.plan.rgb.as_ref().and_then(|r| r.canvas.as_ref())
    }

    /// Creates or drops the GPU side of the RGB canvas.
    fn update_canvas_target(&mut self) -> Result<(), GpuError> {
        let wanted = self.canvas_source().is_some();
        match (&self.gpu, wanted, &self.canvas) {
            (Some(gpu), true, None) => {
                let target = gpu.render_texture(CANVAS_WIDTH, CANVAS_HEIGHT)?;
                let readback = gpu.readback(CANVAS_WIDTH, CANVAS_HEIGHT)?;
                gpu.clear(&target.rtv, EFFECT_FALLBACK);
                self.canvas = Some(Canvas { target, readback });
            }
            (_, false, Some(_)) | (None, _, Some(_)) => self.canvas = None,
            _ => {}
        }
        Ok(())
    }

    fn render_surface(&mut self, index: usize, now: Instant) -> Result<(), GpuError> {
        let Self { gpu, surfaces, programs, plan, canvas, audio, .. } = self;
        let Some(gpu) = gpu.as_ref() else { return Ok(()) };
        let Some(surface) = surfaces.get_mut(index) else { return Ok(()) };
        let Some(sp) = plan.surfaces.iter().find(|p| p.key == surface.window.key) else { return Ok(()) };

        // Pause transitions.
        if sp.paused != surface.paused {
            surface.paused = sp.paused;
            if sp.paused {
                surface.clock.pause();
                surface.stats.idle();
            } else {
                surface.pacer.reset();
            }
        }
        surface.pacer.set_fps(sp.fps);

        // Program switches.
        match resolve(programs, sp.program.hash, surface.shown.as_ref()) {
            Show::Program(p) => {
                if surface.shown.as_ref().is_none_or(|s| s.hash != p.hash) || surface.showing_fallback {
                    if surface.shown.as_ref().is_some_and(|s| s.name != p.name) {
                        surface.clock.restart();
                    }
                    surface.shown = Some(p);
                    surface.showing_fallback = false;
                    surface.needs_frame = true;
                }
            }
            Show::Fallback => {
                if !surface.showing_fallback {
                    surface.shown = None;
                    surface.showing_fallback = true;
                    surface.needs_frame = true;
                }
            }
            Show::Keep => {}
        }

        let due = surface.needs_frame || (!sp.paused && surface.pacer.is_due(now));
        if !due {
            return Ok(());
        }
        // Nothing to show yet (first program still compiling): wait for it, it wakes us.
        if surface.shown.is_none() && !surface.showing_fallback {
            return Ok(());
        }

        // Swap chain.
        if surface.swap.is_none() {
            if surface.swap_retry.is_some_and(|t| now < t) {
                return Ok(());
            }
            match gpu.swap_chain(hwnd_from_isize(surface.window.hwnd), surface.window.width, surface.window.height) {
                Ok(swap) => {
                    tracing::debug!(key = ?surface.window.key, flip = swap.flip, "swap chain created");
                    surface.swap = Some(swap);
                    surface.swap_retry = None;
                }
                Err(GpuError::Failed(e)) => {
                    tracing::warn!(key = ?surface.window.key, "{e}; retrying in {SWAP_RETRY:?}");
                    surface.swap_retry = Some(now + SWAP_RETRY);
                    return Ok(());
                }
                Err(lost) => return Err(lost),
            }
        }
        let Some(swap) = surface.swap.as_mut() else { return Ok(()) };
        if swap.width != surface.window.width || swap.height != surface.window.height {
            match swap.resize(gpu, surface.window.width, surface.window.height) {
                Ok(()) => {}
                Err(GpuError::Failed(e)) => {
                    tracing::warn!(key = ?surface.window.key, "{e}; recreating the swap chain");
                    surface.drop_swap_chain();
                    surface.swap_retry = Some(now + SWAP_RETRY);
                    return Ok(());
                }
                Err(lost) => return Err(lost),
            }
        }

        // Frame latency: never queue more than one frame.
        if !surface.token {
            if swap.ready() {
                surface.token = true;
                surface.not_ready_since = None;
            } else {
                let since = *surface.not_ready_since.get_or_insert(now);
                if now.duration_since(since) > STALLED_SWAP_CHAIN {
                    tracing::warn!(key = ?surface.window.key, "swap chain stalled; recreating it");
                    surface.drop_swap_chain();
                } else {
                    // Drop this frame; the next one is scheduled normally.
                    surface.pacer.frame_done(now);
                }
                return Ok(());
            }
        }
        let Some((backbuffer, width, height)) =
            surface.swap.as_ref().and_then(|swap| swap.rtv().map(|rtv| (rtv.clone(), swap.width, swap.height)))
        else {
            return Ok(());
        };
        let started = Instant::now();
        let rgb = match canvas_source_of(plan.rgb.as_ref()) {
            Some(CanvasSource::Wallpaper { key, region }) if *key == surface.window.key => {
                canvas.as_mut().map(|c| (c, *region))
            }
            _ => None,
        };
        let scale = plan.render_scale.clamp(0.1, 1.0);
        let result = surface
            .draw(gpu, sp, (&backbuffer, width, height), scale, rgb, audio)
            .and_then(|()| surface.swap.as_ref().map_or(Ok(()), SwapTarget::present));
        // The frame slot is used up whether or not the frame made it.
        surface.token = false;
        match result {
            Ok(()) => {}
            Err(GpuError::Failed(e)) => {
                tracing::warn!(key = ?surface.window.key, "{e}; recreating the swap chain");
                surface.drop_swap_chain();
                surface.swap_retry = Some(now + SWAP_RETRY);
                return Ok(());
            }
            Err(lost) => return Err(lost),
        }
        surface.needs_frame = false;
        surface.pacer.frame_done(now);
        if !surface.paused {
            surface.stats.record(now, started.elapsed());
        }
        Ok(())
    }

    fn render_effect(&mut self, now: Instant) -> Result<(), GpuError> {
        let Self { gpu, programs, plan, canvas, effect, audio, .. } = self;
        let (Some(gpu), Some(canvas)) = (gpu.as_ref(), canvas.as_mut()) else { return Ok(()) };
        let Some(CanvasSource::Effect { program, params, fps }) = canvas_source_of(plan.rgb.as_ref()) else {
            return Ok(());
        };
        let pacer = effect.pacer.get_or_insert_with(|| Pacer::new(*fps));
        pacer.set_fps(*fps);
        let mut changed = false;
        match resolve(programs, program.hash, effect.shown.as_ref()) {
            Show::Program(p) => {
                if effect.shown.as_ref().is_none_or(|s| s.hash != p.hash) || effect.showing_fallback {
                    if effect.shown.as_ref().is_some_and(|s| s.name != p.name) {
                        effect.clock.restart();
                    }
                    effect.shown = Some(p);
                    effect.showing_fallback = false;
                    changed = true;
                }
            }
            Show::Fallback => {
                if !effect.showing_fallback {
                    effect.shown = None;
                    effect.showing_fallback = true;
                    changed = true;
                }
            }
            Show::Keep => {}
        }
        if !changed && !pacer.is_due(now) {
            return Ok(());
        }
        let target = &canvas.target;
        let result = match &effect.shown {
            Some(p) => {
                let constants =
                    frame_constants(&mut effect.clock, p, params, 0, (target.width, target.height), audio, None);
                gpu.draw_program(&target.rtv, target.width, target.height, &p.ps, &p.textures, &constants)
            }
            None if effect.showing_fallback => {
                gpu.clear(&target.rtv, EFFECT_FALLBACK);
                Ok(())
            }
            // Still compiling the first program.
            None => Ok(()),
        };
        if result.is_ok() {
            canvas.readback.copy_from(gpu, &target.texture);
        }
        // Rescheduled even after a failure, so a broken effect cannot keep the thread busy.
        pacer.frame_done(now);
        result
    }

    /// Reads the canvas back and feeds the devices.
    fn update_devices(&mut self, now: Instant) -> Result<(), GpuError> {
        let Some(r) = self.plan.rgb.as_ref() else { return Ok(()) };
        let Some(source) = r.canvas.as_ref() else { return Ok(()) };
        let flash = r.flash;
        let fps = r.fps;
        // Whether the canvas can change: an effect, a wallpaper that is rendering, or a flash.
        let flashing = flash.is_some_and(|f| now.saturating_duration_since(f.started) < crate::canvas::FLASH_DURATION);
        let (dynamic, aspect) = match source {
            CanvasSource::Effect { .. } => (true, CANVAS_WIDTH as f32 / CANVAS_HEIGHT as f32),
            CanvasSource::Wallpaper { key, region } => {
                let surface = self.surfaces.iter().find(|s| &s.window.key == key);
                let rendering = self.plan.surfaces.iter().any(|s| &s.key == key && !s.paused);
                let aspect = surface.map_or(16.0 / 9.0, |s| {
                    (s.window.width as f32 * region[2]) / (s.window.height as f32 * region[3]).max(1.0)
                });
                (rendering, aspect)
            }
        };
        let Some(rgb) = self.rgb.as_mut() else { return Ok(()) };
        rgb.pacer.set_fps(if dynamic || flashing { fps } else { RGB_KEEPALIVE_FPS.min(fps) });
        if (aspect - rgb.aspect).abs() > 1e-3 && aspect.is_finite() && aspect > 0.0 {
            rgb.aspect = aspect;
            rgb_ext::set_canvas_aspect(&mut rgb.manager, aspect);
        }
        if !rgb.pacer.is_due(now) {
            return Ok(());
        }
        let started = Instant::now();
        let mut result = Ok(());
        if let (Some(gpu), Some(canvas)) = (&self.gpu, self.canvas.as_mut()) {
            match canvas.readback.read(gpu) {
                Ok(Some(image)) => rgb.image = image,
                // Not finished yet: the devices get the previous frame.
                Ok(None) => {}
                Err(e) => result = Err(e),
            }
        }
        let image = &rgb.image;
        let flash = flash.map(|f| (Flash { color: f.color }, now.saturating_duration_since(f.started)));
        let sample = |x: f32, y: f32| -> [f32; 3] {
            let base = image.sample(x, y);
            match &flash {
                Some((f, elapsed)) => blend_flash(base, f, *elapsed),
                None => base,
            }
        };
        rgb.manager.render(&sample, 1.0);
        rgb.pacer.frame_done(now);
        rgb.stats.record(now, started.elapsed());
        result
    }

    // ---- waiting and telemetry -------------------------------------------------------------

    fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |t: Instant| next = Some(next.map_or(t, |n: Instant| n.min(t)));
        if self.gpu.is_none() {
            if self.plan.needs_gpu()
                && let Some(t) = self.gpu_retry
            {
                consider(t);
            }
        } else {
            for s in &self.surfaces {
                let plan = self.plan.surfaces.iter().find(|p| p.key == s.window.key);
                if s.shown.is_none() && !s.showing_fallback {
                    continue;
                }
                if let Some(t) = s.next_due(plan, now) {
                    consider(t);
                }
            }
            if let (Some(pacer), Some(_)) = (&self.effect.pacer, &self.canvas) {
                consider(pacer.deadline().unwrap_or(now));
            }
        }
        if let (Some(rgb), Some(r)) = (&self.rgb, &self.plan.rgb)
            && r.canvas.is_some()
        {
            consider(rgb.pacer.deadline().unwrap_or(now));
        }
        next
    }

    /// Sleeps until the next deadline or a command (never longer than needed, never spinning).
    fn wait(&self) {
        let now = Instant::now();
        let deadline = self.next_deadline(now);
        let result = match deadline {
            Some(t) if t <= now => return,
            Some(t) => {
                if let Err(e) = self.timer.set(t - now) {
                    tracing::error!("SetWaitableTimer failed: {e}");
                    // Fall back to a bounded wait on the wake event.
                    self.wake.wait(Some(t - now));
                    return;
                }
                let handles = [self.wake.raw(), self.timer.raw()];
                // SAFETY: both handles are owned by `self` and valid during the wait.
                unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }
            }
            None => {
                self.timer.cancel();
                let handles = [self.wake.raw()];
                // SAFETY: the handle is owned by `self` and valid during the wait.
                unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }
            }
        };
        if result == WAIT_FAILED {
            tracing::error!("WaitForMultipleObjects failed: {}", windows::core::Error::from_thread());
            // Avoid a hot loop if waiting is broken.
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn publish(&mut self, now: Instant) {
        if !self.telemetry_dirty && self.published.is_some_and(|t| now.duration_since(t) < TELEMETRY_INTERVAL) {
            return;
        }
        self.telemetry_dirty = false;
        self.published = Some(now);
        let surfaces: Vec<SurfaceTelemetry> = self
            .surfaces
            .iter()
            .map(|s| {
                let (width, height) = s
                    .offscreen
                    .as_ref()
                    .map(|t| (t.width, t.height))
                    .or_else(|| s.swap.as_ref().map(|t| (t.width, t.height)))
                    .unwrap_or((s.window.width, s.window.height));
                SurfaceTelemetry {
                    key: s.window.key.clone(),
                    width,
                    height,
                    fps: s.stats.fps,
                    frame_ms: s.stats.frame_ms,
                    frames: s.stats.frames,
                }
            })
            .collect();
        let gpu = GpuTelemetry {
            adapter: self.gpu.as_ref().map(|g| g.adapter.clone()),
            software: self.gpu.as_ref().is_some_and(|g| g.software),
            active: self.gpu.is_some(),
            error: self.gpu_error.clone(),
        };
        let (rgb_fps, devices) = match self.rgb.as_ref() {
            Some(rgb) => (if rgb.off { 0.0 } else { rgb.stats.fps }, rgb.manager.devices()),
            None => (0.0, Vec::new()),
        };
        self.telemetry.update(|t| {
            t.gpu = gpu;
            t.surfaces = surfaces;
            t.rgb_fps = rgb_fps;
            t.devices = devices;
        });
    }

    fn shutdown(&mut self) {
        tracing::debug!("render thread stopping");
        if let Some(rgb) = self.rgb.take() {
            rgb_ext::shutdown(rgb.manager);
        }
        let hwnds: Vec<isize> = self.surfaces.iter().map(|s| s.window.hwnd).collect();
        self.release_gpu();
        self.surfaces.clear();
        for hwnd in hwnds {
            post_to_ui(msg::RELEASED, hwnd as usize, 0);
        }
        self.telemetry.update(|t| {
            t.gpu = GpuTelemetry::default();
            t.surfaces.clear();
            t.rgb_fps = 0.0;
        });
    }
}

fn canvas_source_of(rgb: Option<&RgbPlan>) -> Option<&CanvasSource> {
    rgb.and_then(|r| r.canvas.as_ref())
}

fn scaled(size: u32, scale: f32) -> u32 {
    ((size as f32 * scale).round() as u32).clamp(1, size.max(1))
}

/// The cursor position relative to `screen`, normalized (may lie outside 0..1).
fn mouse_in(screen: &Rect) -> [f32; 2] {
    let mut pt = POINT::default();
    // SAFETY: `pt` outlives the call.
    if unsafe { GetCursorPos(&raw mut pt) }.is_err() || screen.is_empty() {
        return [0.0; 2];
    }
    [(pt.x - screen.x) as f32 / screen.width as f32, (pt.y - screen.y) as f32 / screen.height as f32]
}

/// Builds the constant buffer of one frame (advancing the shader clock).
fn frame_constants(
    clock: &mut ShaderClock,
    program: &GpuProgram,
    params: &PackedParams,
    monitor_index: u32,
    (width, height): (u32, u32),
    audio: &SharedAudio,
    screen: Option<&Rect>,
) -> FrameConstants {
    let tick = clock.tick(Instant::now());
    let mut c = FrameConstants {
        time: tick.time,
        delta: tick.delta,
        frame: tick.frame,
        resolution: [width as f32, height as f32],
        monitor_index,
        aspect: width as f32 / height.max(1) as f32,
        params: *params,
        ..FrameConstants::default()
    };
    if program.mouse
        && let Some(screen) = screen
    {
        c.mouse = mouse_in(screen);
    }
    if program.audio {
        let a = audio.get();
        c.audio_level = a.level;
        c.audio_bass = a.bass;
        c.audio_mid = a.mid;
        c.audio_treble = a.treble;
        c.audio_bands = a.packed_bands();
    }
    c
}

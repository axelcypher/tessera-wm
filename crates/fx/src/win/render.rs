//! The render thread: owns the Direct3D 11 device, one swap chain per wallpaper window, the RGB
//! canvas, the screen capture and the RGB [`DeviceManager`].
//!
//! It reconciles its objects with the latest [`RenderPlan`] (from the controller) and window
//! list (from the UI thread), renders every consumer whose frame is due and then sleeps on a
//! waitable timer until the next deadline, or indefinitely when nothing is due (everything
//! paused or idle), waking early when a command arrives. It never spins: every consumer that is
//! due either renders or is rescheduled. The scheduling decisions are the pure functions of
//! [`crate::schedule`].
//!
//! Programs are compiled and their textures decoded on a worker thread ([`super::compile`]).
//! A new program then renders one test frame into a 16×16 target and is only shown at full
//! size once the GPU finished it ([`crate::gpu_guard`]); until then a surface keeps showing the
//! previous program (or the fallback colour), so hot reload never flashes. Device losses are
//! attributed to programs by the [`GpuGuard`], which quarantines culprits, restarts suspects one
//! at a time and stops GPU work for a while after repeated losses. On the software rasterizer
//! wallpapers and the canvas are throttled, and a hardware GPU is looked for again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use tessera_config::RgbConfig;
use tessera_config::fx::MediaKind;
use tessera_config::{media, parallax};
use tessera_core::Rect;
use tessera_homelab::{TileQuery, TileResult};
use tessera_lyrics::{LyricsInfo, LyricsQuery};
use tessera_rgb::DeviceManager;
use windows::Win32::Foundation::{POINT, WAIT_FAILED};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11ShaderResourceView,
};
use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use super::capture::ScreenCapture;
use super::click::TileHits;
use super::compile::{LoadedImage, PrepareJob, Prepared, ShaderCache, WorkerJob, spawn_worker};
use super::gpu::{
    AdapterId, CompositeTextures, Gpu, GpuError, GpuTimer, Probe, Readback, RenderTexture, STALLED_SWAP_CHAIN,
    SwapTarget, hardware_adapters,
};
use super::text::TextRasterizer;
use super::tiles::TileRasterizer;
use super::util::{Event, WaitableTimer, hwnd_from_isize, msg, post_to_ui};
use super::video::{VideoPlayer, VideoStatus};
use crate::audio::SharedAudio;
use crate::canvas::{CANVAS_HEIGHT, CANVAS_WIDTH, CpuImage, Flash, blend_flash};
use crate::control::ControlEvent;
use crate::gpu_guard::{self, GpuGuard, HardwareRecheck, LossCause, PROBE_SIZE, PROBE_TIMEOUT, ProgramRun};
use crate::homelab::{TileHit, TileRequest, TileResults, hits_of, tile_requests};
use crate::layers::{LayerMotion, TickInputs, composite_constants, plan_tick};
use crate::lyrics::{PiecePivot, TextRequest, break_pose, moved_picture};
use crate::package::params::PackedParams;
use crate::package::{Origin, PackageKind, Program};
use crate::plan::{
    CanvasPlacement, CanvasSource, CanvasTelemetry, GpuNotice, GpuTelemetry, ImageKey, LayerPlan, MediaNotice,
    MediaPlan, MediaTelemetry, RenderPlan, ShaderStatus, SharedTelemetry, SurfaceKey, SurfacePlan, SurfaceTelemetry,
    WorkspaceInputs, effective_scale, proxy_size,
};
use crate::playlist::{LocalClock, LocalTime, SystemClock};
use crate::rgb_ext;
use crate::schedule::{
    DeviceState, FrameStats, Pacer, Retry, ShaderClock, SharedClock, Showing, Slot, SurfaceFrame, Wakeups, frame_slot,
    next_deadline,
};
use crate::service::Input;
use crate::shader::{FrameConstants, MAX_LAYERS, MediaConstants};
use crate::widgets::{Capsule, WidgetDraw, Widgets, overlay_layers};

/// Shown by a wallpaper whose program cannot run (a calm dark grey, close to most themes).
const WALLPAPER_FALLBACK: [f32; 4] = [0.059, 0.063, 0.078, 1.0];
/// Shown on the RGB canvas when the effect cannot run (LEDs dark).
const EFFECT_FALLBACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Device update rate while the canvas content cannot change: a device that connects later
/// still gets the colours within half a second.
const RGB_KEEPALIVE_FPS: u32 = 2;
/// Telemetry is published at most this often while rendering.
const TELEMETRY_INTERVAL: Duration = Duration::from_secs(1);
const GPU_RETRY_MIN: Duration = Duration::from_secs(1);
const GPU_RETRY_MAX: Duration = Duration::from_secs(30);
/// First delay before retrying a failed swap chain (doubles up to [`GPU_RETRY_MAX`]).
const SWAP_RETRY: Duration = Duration::from_secs(2);
/// First delay before retrying a canvas target that could not be created.
const CANVAS_RETRY: Duration = Duration::from_secs(1);
/// First gap between two checks of a probe frame; doubles up to [`PROBE_CHECK_MAX`].
const PROBE_CHECK_MIN: Duration = Duration::from_millis(1);
const PROBE_CHECK_MAX: Duration = Duration::from_millis(100);
/// How long a suspending PC waits for the LEDs to be switched off.
const SUSPEND_OFF_TIMEOUT: Duration = Duration::from_millis(400);
/// Largest side of the target a covered wallpaper is rendered into for the LEDs.
const PROXY_MAX: u32 = 1024;
/// How long shutdown waits for RGB managers that were switched off earlier.
const RGB_RETIRE_TIMEOUT: Duration = Duration::from_secs(3);
/// First delay before a video that cannot be played is opened again (doubles up to
/// [`VIDEO_RETRY_MAX`]): a decoder reset after a foreign GPU timeout, a network drive that was
/// away.
const VIDEO_RETRY: Duration = Duration::from_secs(2);
const VIDEO_RETRY_MAX: Duration = Duration::from_secs(300);
/// A video that played this long since it was opened again ends its series of retries: a later
/// break waits [`VIDEO_RETRY`] again and is reported again.
const VIDEO_STABLE: Duration = Duration::from_secs(60);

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
    /// A scene layer image decoded by the worker.
    Image(Box<LoadedImage>),
    /// The PC is suspending: switch the LEDs off (with `off_when_idle`) and confirm through the
    /// event once they were sent black (or after a short timeout).
    Suspend(Arc<Event>),
    /// The PC resumed.
    Resume,
    /// "Retry now" for the RGB device of this name (`None`: every device with a problem).
    RgbRetry(Option<String>),
    /// The display configuration changed (also during a driver installation): look for a
    /// hardware GPU while rendering in software, and end a GPU lockout if the GPUs changed.
    DisplayChanged,
    /// The lyrics source has a new result for the lyrics widgets with this query (`None`:
    /// nothing plays).
    Lyrics(LyricsQuery, Option<LyricsInfo>),
    /// The lyrics source stopped: the lyrics widgets show nothing.
    LyricsStopped,
    /// The tile source has a new result for the status tiles with this query.
    Tile(Box<(TileQuery, TileResult)>),
    /// The tile source stopped: the status tiles forget their results.
    TilesStopped,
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
    hits: TileHits,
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
                    Renderer::new(rx, wake, timer, jobs, control, telemetry, audio, hits).run();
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
    /// Suspected of a GPU timeout together with another program: waits until no other suspect
    /// is on trial ([`GpuGuard::admit`]).
    Held,
    /// Being prepared by the worker.
    Pending,
    /// Its test frame was submitted; not shown until the GPU finished it.
    Probing { program: Rc<GpuProgram>, probe: Probe, started: Instant, next_check: Instant, interval: Duration },
    /// Shown; `since` it passed its probe.
    Ready { program: Rc<GpuProgram>, since: Instant },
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

/// Picks the program to show for `hash`, keeping the current one while a new one is pending
/// or on probation (a held suspect shows the fallback colour if there is nothing to keep).
fn resolve(programs: &HashMap<u64, ProgramEntry>, hash: u64, current: Option<&Rc<GpuProgram>>) -> Show {
    match programs.get(&hash).map(|e| &e.state) {
        Some(ProgramState::Ready { program, .. }) => Show::Program(Rc::clone(program)),
        Some(ProgramState::Failed) => Show::Fallback,
        Some(ProgramState::Held) => current.map_or(Show::Fallback, |p| Show::Program(Rc::clone(p))),
        Some(ProgramState::Pending | ProgramState::Probing { .. }) | None => match current {
            Some(p) => Show::Program(Rc::clone(p)),
            None => Show::Keep,
        },
    }
}

const fn showing(shown: Option<&Rc<GpuProgram>>, fallback: bool) -> Showing {
    match (shown, fallback) {
        (Some(_), _) => Showing::Program,
        (None, true) => Showing::Fallback,
        (None, false) => Showing::Nothing,
    }
}

/// A scene layer image on the GPU.
#[derive(Debug)]
enum LayerImage {
    /// Being decoded by the worker.
    Pending,
    /// Uploaded (premultiplied alpha, with mips).
    Ready { srv: ID3D11ShaderResourceView, size: [u32; 2] },
    /// Cannot be shown (the reason; the layer is left out).
    Failed(String),
}

/// What an image or video background shows on a surface.
#[derive(Debug, Clone)]
enum MediaShown {
    /// The picture: its texture and size, whether it is a video, the video's frame counter, and
    /// whether new frames come (`live`: a video that plays or pauses; not an image, not a video
    /// that broke and holds its last frame).
    Picture { srv: ID3D11ShaderResourceView, size: [u32; 2], video: bool, serial: u64, live: bool },
    /// It cannot be shown and there is no fallback package: the background colour.
    Fill([f32; 4]),
}

impl MediaShown {
    /// Whether `other` is the same picture (a new video frame is not a new picture).
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Picture { srv: a, size: sa, video: va, .. }, Self::Picture { srv: b, size: sb, video: vb, .. }) => {
                a == b && sa == sb && va == vb
            }
            (Self::Fill(a), Self::Fill(b)) => a == b,
            _ => false,
        }
    }

    /// The frame counter of a video (0 for anything else).
    const fn serial(&self) -> u64 {
        match self {
            Self::Picture { video: true, serial, .. } => *serial,
            _ => 0,
        }
    }

    const fn is_video(&self) -> bool {
        matches!(self, Self::Picture { video: true, .. })
    }

    /// A video that delivers frames: the surface is animated (a broken one stands still).
    const fn is_moving(&self) -> bool {
        matches!(self, Self::Picture { video: true, live: true, .. })
    }
}

/// The state of a surface's image or video.
enum MediaStatus {
    /// Being decoded or opened.
    Pending,
    /// Ready to draw.
    Ready(MediaShown),
    /// It cannot be shown (the fallback is shown).
    Failed,
}

/// The state of the image or video `plan` (`can_draw`: the device can draw media at all). While
/// a replaced image loads, its previous version stays visible.
fn media_status(
    images: &HashMap<ImageKey, LayerImage>,
    videos: &HashMap<ImageKey, VideoPlayer>,
    plan: &MediaPlan,
    can_draw: bool,
) -> MediaStatus {
    if !can_draw {
        return MediaStatus::Failed;
    }
    match plan.kind {
        MediaKind::Image => {
            let ready = |image: &&LayerImage| matches!(image, LayerImage::Ready { .. });
            let image = images
                .get(&plan.key)
                .filter(ready)
                .or_else(|| images.iter().find(|(k, i)| k.0 == plan.key.0 && ready(i)).map(|(_, i)| i))
                .or_else(|| images.get(&plan.key));
            match image {
                Some(LayerImage::Ready { srv, size }) => MediaStatus::Ready(MediaShown::Picture {
                    srv: srv.clone(),
                    size: *size,
                    video: false,
                    serial: 0,
                    live: false,
                }),
                Some(LayerImage::Failed(_)) => MediaStatus::Failed,
                Some(LayerImage::Pending) | None => MediaStatus::Pending,
            }
        }
        MediaKind::Video => match videos.get(&plan.key).map(VideoPlayer::status) {
            Some(VideoStatus::Ready { srv, size, serial, live }) => {
                MediaStatus::Ready(MediaShown::Picture { srv, size, video: true, serial, live })
            }
            Some(VideoStatus::Failed) => MediaStatus::Failed,
            Some(VideoStatus::Loading) | None => MediaStatus::Pending,
        },
    }
}

/// What a surface with an image or video background shows next.
#[derive(Debug)]
enum MediaChoice {
    /// The picture, or the background colour.
    Show(MediaShown),
    /// The program: the fallback package of a picture that cannot be shown.
    Program,
    /// Nothing new: what the surface shows stays (the previous wallpaper while the picture
    /// loads for the first time).
    Keep,
}

/// Decides what a surface shows from the state of its picture (`status`), the picture it shows
/// (`current`), whether there is a fallback package and whether the surface shows anything yet
/// (a program or the fallback colour). The fallback package is only for a picture that cannot
/// be shown: while it loads for the first time the surface keeps what it shows, or shows the
/// background colour when it shows nothing yet.
fn choose_media(
    status: MediaStatus,
    current: Option<&MediaShown>,
    fallback: bool,
    shows_something: bool,
    color: [f32; 4],
) -> MediaChoice {
    match status {
        MediaStatus::Ready(shown) => MediaChoice::Show(shown),
        MediaStatus::Pending => match current {
            Some(shown) => MediaChoice::Show(shown.clone()),
            None if shows_something => MediaChoice::Keep,
            None => MediaChoice::Show(MediaShown::Fill(color)),
        },
        MediaStatus::Failed if fallback => MediaChoice::Program,
        MediaStatus::Failed => MediaChoice::Show(MediaShown::Fill(color)),
    }
}

/// What [`VideoRetry::step`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoStep {
    /// Nothing to do.
    Wait,
    /// The player failed (cannot play, or broke while playing): it is opened again after
    /// `delay`. `first`: the first failure of a series (warn and report it; the others are
    /// repeats).
    Failed { delay: Duration, first: bool },
    /// Open the video again now.
    Reopen,
    /// The video played long enough ([`VIDEO_STABLE`]): the series ended, a later break is a
    /// new one (reported again, retried after [`VIDEO_RETRY`]).
    Stable,
}

/// The retry schedule of one video. Every failure waits twice as long as the one before
/// ([`VIDEO_RETRY`] up to [`VIDEO_RETRY_MAX`]), counted from the failure, also when the video
/// opened and played a while before it broke again (a damaged part of the file breaks it at the
/// same place every time). Only a video that played for [`VIDEO_STABLE`] starts a new series.
#[derive(Debug)]
struct VideoRetry {
    retry: Retry,
    /// The failure of the current player was counted (it waits for its attempt).
    counted: bool,
    /// Since when the current player plays (shows frames and more come).
    playing_since: Option<Instant>,
}

impl VideoRetry {
    fn new() -> Self {
        Self { retry: Retry::new(VIDEO_RETRY, VIDEO_RETRY_MAX), counted: false, playing_since: None }
    }

    /// The next step for a player that `failed` or is `live` (delivers frames) at `now`.
    fn step(&mut self, failed: bool, live: bool, now: Instant) -> VideoStep {
        if live {
            let since = *self.playing_since.get_or_insert(now);
            if self.retry.next().is_some() && now.saturating_duration_since(since) >= VIDEO_STABLE {
                self.retry.succeeded();
                return VideoStep::Stable;
            }
            return VideoStep::Wait;
        }
        self.playing_since = None;
        if !failed {
            // Loading.
            return VideoStep::Wait;
        }
        if !self.counted {
            self.counted = true;
            let (delay, first) = self.retry.failed(now);
            return VideoStep::Failed { delay, first };
        }
        if self.retry.ready(now) {
            self.counted = false;
            return VideoStep::Reopen;
        }
        VideoStep::Wait
    }

    /// When the failed player is due to be opened again (`None`: nothing failed).
    fn next(&self) -> Option<Instant> {
        self.retry.next().filter(|_| self.counted)
    }
}

/// The constants that draw `picture` (`size` pixels) with `plan`'s fit and colour on a surface
/// of `surface` physical pixels, or its part `canvas` of the desktop canvas.
pub(crate) fn media_constants(
    plan: &MediaPlan,
    size: [u32; 2],
    surface: [u32; 2],
    canvas: Option<&CanvasPlacement>,
    video: bool,
) -> MediaConstants {
    let own = [f64::from(surface[0].max(1)), f64::from(surface[1].max(1))];
    let (area, offset, shown) = match canvas {
        Some(c) => (c.view.canvas, c.view.offset, c.view.size),
        None => (own, [0.0; 2], own),
    };
    let rect = media::placement(plan.fit, [f64::from(size[0]), f64::from(size[1])], area);
    let tiled = if media::tiled(plan.fit) { 1.0 } else { 0.0 };
    MediaConstants {
        transform: media::texture_transform(rect, offset, shown),
        fill: plan.color,
        flags: [tiled, if video { 1.0 } else { 0.0 }, 0.0, 0.0],
    }
}

/// Draws a surface's image or video (or its colour) into `target` (`size` pixels; the
/// surface itself is `surface` physical pixels).
fn draw_media(
    gpu: &Gpu,
    shown: &MediaShown,
    plan: Option<&SurfacePlan>,
    surface: [u32; 2],
    (target, size): (&ID3D11RenderTargetView, (u32, u32)),
) -> Result<(), GpuError> {
    match (shown, plan.and_then(|p| p.media.as_deref())) {
        (MediaShown::Picture { srv, size: picture, video, .. }, Some(media)) => {
            let canvas = plan.and_then(|p| p.canvas.as_ref());
            gpu.draw_media(target, size, srv, &media_constants(media, *picture, surface, canvas, *video))
        }
        (MediaShown::Fill(color), _) => {
            gpu.clear(target, *color);
            Ok(())
        }
        (MediaShown::Picture { .. }, None) => {
            gpu.clear(target, WALLPAPER_FALLBACK);
            Ok(())
        }
    }
}

/// The image layers of a surface (a scene): the background program renders into `background`
/// at its own rate, and the layers are composited over it at the window resolution
/// ([`crate::layers`]).
#[derive(Debug)]
struct SurfaceLayers {
    plan: Arc<LayerPlan>,
    motion: LayerMotion,
    /// Paces the background program; the surface's pacer paces the ticks.
    background_pacer: Pacer,
    /// The tick rate decided by the last tick.
    tick_fps: u32,
    /// The background frame (at the internal render resolution).
    background: Option<RenderTexture>,
    /// The composited frame, only while the RGB canvas samples the surface.
    composite: Option<RenderTexture>,
    /// The layers changed (an image was loaded, the plan was edited) since the last composite.
    dirty: bool,
}

impl SurfaceLayers {
    fn new(plan: Arc<LayerPlan>) -> Self {
        Self {
            tick_fps: plan.fps,
            plan,
            motion: LayerMotion::default(),
            background_pacer: Pacer::new(30),
            background: None,
            composite: None,
            dirty: true,
        }
    }

    /// Drops the GPU objects (the motion state stays).
    fn release(&mut self) {
        self.background = None;
        self.composite = None;
        self.dirty = true;
    }
}

/// The GPU objects of a surface's widgets, kept while they draw anything.
#[derive(Debug)]
struct WidgetTargets {
    /// Coverage of line and glow (at least as large as the largest widget area).
    coverage: RenderTexture,
    /// The capsules of a frame.
    instances: ID3D11Buffer,
    /// Capsules `instances` holds at most.
    capacity: usize,
}

/// The picture of a lyrics widget's text on the GPU, or of a word that broke off.
#[derive(Debug)]
struct TextSlot {
    /// What it shows.
    request: TextRequest,
    /// The texture and where it is drawn (`[x, y, width, height]`); `None`: nothing visible.
    picture: Option<(ID3D11ShaderResourceView, [f32; 4])>,
    /// For a word that broke off: where it joined its line, which it falls away from.
    pivot: Option<PiecePivot>,
    /// The font size it was drawn at (the fall scales with it).
    font_px: f32,
}

/// The latest results of the lyrics source and the rasterizer of the lyrics widgets.
#[derive(Debug, Default)]
struct LyricsState {
    infos: HashMap<LyricsQuery, Option<LyricsInfo>>,
    /// Counts the changes of `infos`.
    serial: u64,
    /// Created with the first picture; `Err` once it could not be (logged then).
    rasterizer: Option<Result<TextRasterizer, String>>,
}

impl LyricsState {
    /// The rasterizer, created on first use (`None` if that failed).
    fn rasterizer(&mut self) -> Option<&TextRasterizer> {
        let r = self.rasterizer.get_or_insert_with(|| {
            TextRasterizer::new().inspect_err(|e| tracing::error!("lyrics widgets are unavailable: {e}"))
        });
        r.as_ref().ok()
    }

    /// Why no rasterizer could be created, once that was tried.
    fn problem(&self) -> Option<String> {
        match &self.rasterizer {
            Some(Err(e)) => Some(format!("lyrics: {e}")),
            _ => None,
        }
    }
}

/// The picture of a status tile on the GPU.
#[derive(Debug)]
struct TileSlot {
    /// What it shows.
    request: TileRequest,
    /// The texture and where it is drawn (`[x, y, width, height]`); `None`: nothing visible.
    picture: Option<(ID3D11ShaderResourceView, [f32; 4])>,
}

/// The latest results of the tile source and the rasterizer of the status tiles.
#[derive(Debug, Default)]
struct TileState {
    results: TileResults,
    /// Counts the changes of `results`.
    serial: u64,
    /// Created with the first picture; `Err` once it could not be (logged then).
    rasterizer: Option<Result<TileRasterizer, String>>,
}

impl TileState {
    /// The rasterizer, created on first use (`None` if that failed).
    fn rasterizer(&mut self) -> Option<&TileRasterizer> {
        let r = self.rasterizer.get_or_insert_with(|| {
            TileRasterizer::new().inspect_err(|e| tracing::error!("status tiles are unavailable: {e}"))
        });
        r.as_ref().ok()
    }

    /// Why no rasterizer could be created, once that was tried.
    fn problem(&self) -> Option<String> {
        match &self.rasterizer {
            Some(Err(e)) => Some(format!("status tiles: {e}")),
            _ => None,
        }
    }
}

/// Inputs every frame of this loop iteration shares.
struct FrameInputs<'a> {
    now: Instant,
    local: &'a LocalTime,
    audio: &'a SharedAudio,
}

/// A wallpaper surface.
#[derive(Debug)]
struct Surface {
    window: SurfaceWindow,
    swap: Option<SwapTarget>,
    /// Retries of a swap chain that failed (created, resized or presented).
    swap_retry: Retry,
    offscreen: Option<RenderTexture>,
    shown: Option<Rc<GpuProgram>>,
    showing_fallback: bool,
    /// The image or video background shown instead of the program (`None`: the program).
    media: Option<MediaShown>,
    /// The video frame (its counter) of the last drawn frame.
    media_drawn: u64,
    /// The surface holds what it shows while its picture loads for the first time: the previous
    /// wallpaper stands still (it cannot be drawn with the inputs of the new scene).
    holding: bool,
    clock: ShaderClock,
    pacer: Pacer,
    stats: FrameStats,
    timer: Option<GpuTimer>,
    paused: bool,
    /// Image layers drawn over the program (a scene).
    layers: Option<SurfaceLayers>,
    /// Widgets drawn over the wallpaper.
    widgets: Widgets,
    widget_targets: Option<WidgetTargets>,
    /// The draw list of the current frame (kept for its allocations).
    capsules: Vec<Capsule>,
    draws: Vec<WidgetDraw>,
    /// The last error drawing the widgets (logged once).
    widget_error: Option<String>,
    /// The pictures of the lyrics widgets as drawn.
    texts: Vec<TextSlot>,
    /// The pictures the lyrics widgets want ([`TextRequest`]s); drawn with the next frame.
    wanted_texts: Vec<TextRequest>,
    /// The [`LyricsState::serial`] the widgets last took their text from.
    lyrics_seen: u64,
    /// Why the last pictures of the lyrics widgets could not be made or drawn (`None`: fine).
    text_error: Option<String>,
    /// The pictures of the status tiles as drawn.
    tiles: Vec<TileSlot>,
    /// The pictures the status tiles want; drawn with the next frame.
    wanted_tiles: Vec<TileRequest>,
    /// The [`TileState::serial`] and the minute the tiles were last laid out for.
    tiles_seen: (u64, i64),
    /// The tiles must be laid out anew (once the surface is not paused).
    tiles_dirty: bool,
    /// Why the last pictures of the status tiles could not be made or drawn (`None`: fine).
    tile_error: Option<String>,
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
            swap_retry: Retry::new(SWAP_RETRY, GPU_RETRY_MAX),
            offscreen: None,
            shown: None,
            showing_fallback: false,
            media: None,
            media_drawn: 0,
            holding: false,
            clock: ShaderClock::default(),
            pacer: Pacer::new(30),
            stats: FrameStats::default(),
            timer: None,
            paused: false,
            layers: None,
            widgets: Widgets::default(),
            widget_targets: None,
            capsules: Vec::new(),
            draws: Vec::new(),
            widget_error: None,
            texts: Vec::new(),
            wanted_texts: Vec::new(),
            lyrics_seen: 0,
            text_error: None,
            tiles: Vec::new(),
            wanted_tiles: Vec::new(),
            tiles_seen: (0, 0),
            tiles_dirty: true,
            tile_error: None,
            needs_frame: true,
            token: false,
            not_ready_since: None,
        }
    }

    /// What the surface shows: its image or video, or its program.
    fn showing(&self) -> Showing {
        match &self.media {
            Some(m) if m.is_moving() => Showing::Program,
            Some(_) => Showing::Still,
            None if self.holding => Showing::Still,
            None => showing(self.shown.as_ref(), self.showing_fallback),
        }
    }

    /// A frame must be drawn while the surface holds the previous wallpaper (a new size, new
    /// layers): it shows `color` from now on until its picture is ready, instead of drawing the
    /// previous program with the parameters and the time of the new scene.
    fn stop_holding(&mut self, color: [f32; 4]) {
        if self.holding {
            self.holding = false;
            self.media = Some(MediaShown::Fill(color));
        }
    }

    /// Whether the background changes by itself (a program or a video).
    fn animated(&self) -> bool {
        self.showing() == Showing::Program
    }

    fn frame(&self, paused: bool) -> SurfaceFrame {
        SurfaceFrame {
            showing: self.showing(),
            paused,
            needs_frame: self.needs_frame,
            has_swap_chain: self.swap.is_some(),
            swap_retry: self.swap_retry.next(),
            deadline: self.pacer.deadline(),
            layered: self.layers.is_some(),
        }
    }

    /// The swap chain failed: drop it and try again later (warning once per series).
    fn swap_failed(&mut self, now: Instant, error: &str) {
        self.drop_swap_chain();
        let (delay, first) = self.swap_retry.failed(now);
        if first {
            tracing::warn!(key = ?self.window.key, "{error}; recreating the swap chain in {delay:?}");
        } else {
            tracing::debug!(key = ?self.window.key, "{error}; recreating the swap chain in {delay:?}");
        }
    }

    /// Draws one frame into `backbuffer` (through the offscreen texture when scaling or when the
    /// RGB canvas samples this surface). `shared` is the time base of the program on the desktop
    /// canvas.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        gpu: &Gpu,
        plan: &SurfacePlan,
        (backbuffer, width, height): (&ID3D11RenderTargetView, u32, u32),
        scale: f32,
        rgb: Option<(&mut Canvas, [f32; 4])>,
        inputs: &FrameInputs<'_>,
        shared: Option<&mut SharedClock>,
    ) -> Result<(), GpuError> {
        let surface = [self.window.width, self.window.height];
        if let Some(media) = self.media.clone() {
            // An image or video at the monitor's resolution (no render scale: sampling a picture
            // is cheap, and it stays sharp); through a texture only for the RGB canvas.
            self.media_drawn = media.serial();
            return match rgb {
                Some((canvas, region)) => {
                    if self.offscreen.as_ref().is_none_or(|t| (t.width, t.height) != (width, height)) {
                        self.offscreen = Some(gpu.render_texture(width, height)?);
                    }
                    let Some(target) = self.offscreen.as_ref() else { return Ok(()) };
                    draw_media(gpu, &media, Some(plan), surface, (&target.rtv, (width, height)))?;
                    gpu.blit(target, backbuffer, width, height);
                    gpu.downsample(target, &canvas.target, region)?;
                    canvas.readback.copy_from(gpu, &canvas.target.texture);
                    Ok(())
                }
                None => {
                    self.offscreen = None;
                    draw_media(gpu, &media, Some(plan), surface, (backbuffer, (width, height)))
                }
            };
        }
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
            ClockSource { own: &mut self.clock, shared },
            &program,
            &ShaderInputs::of(plan, Some(&self.window.screen)),
            (rw, rh),
            inputs,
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

    /// Draws one frame of a surface with image layers: renders the background program into its
    /// texture (when `render_background`, or when the texture is new) and composites the
    /// layers over it into `backbuffer` (through the composite texture when the RGB canvas
    /// samples this surface).
    #[allow(clippy::too_many_arguments)]
    fn draw_layered(
        &mut self,
        gpu: &Gpu,
        plan: &SurfacePlan,
        (backbuffer, width, height): (&ID3D11RenderTargetView, u32, u32),
        scale: f32,
        rgb: Option<(&mut Canvas, [f32; 4])>,
        inputs: &FrameInputs<'_>,
        images: &HashMap<ImageKey, LayerImage>,
        mut render_background: bool,
        shared: Option<&mut SharedClock>,
    ) -> Result<(), GpuError> {
        self.offscreen = None;
        let Some(layers) = self.layers.as_mut() else { return Ok(()) };
        let size = (scaled(width, scale), scaled(height, scale));
        if layers.background.as_ref().is_none_or(|t| (t.width, t.height) != size) {
            layers.background = Some(gpu.render_texture(size.0, size.1)?);
            render_background = true;
        }
        let Some(background) = layers.background.as_ref() else { return Ok(()) };
        if render_background {
            match (self.media.as_ref(), self.shown.as_ref()) {
                (Some(media), _) => {
                    let surface = [self.window.width, self.window.height];
                    draw_media(gpu, media, Some(plan), surface, (&background.rtv, size))?;
                    self.media_drawn = media.serial();
                }
                (None, Some(program)) => {
                    let constants = frame_constants(
                        ClockSource { own: &mut self.clock, shared },
                        program,
                        &ShaderInputs::of(plan, Some(&self.window.screen)),
                        size,
                        inputs,
                    );
                    gpu.draw_program(&background.rtv, size.0, size.1, &program.ps, &program.textures, &constants)?;
                }
                (None, None) => gpu.clear(&background.rtv, WALLPAPER_FALLBACK),
            }
            layers.background_pacer.frame_done(inputs.now);
        }
        let mut textures: CompositeTextures = Default::default();
        textures[0] = Some(background.srv.clone());
        let mut sizes = Vec::with_capacity(layers.plan.layers.len());
        for (i, key) in layers.plan.images().enumerate() {
            // While a replaced file loads, its previous version stays visible.
            let ready = |image: &&LayerImage| matches!(image, LayerImage::Ready { .. });
            let image = images
                .get(&key)
                .filter(ready)
                .or_else(|| images.iter().find(|(k, i)| k.0 == key.0 && ready(i)).map(|(_, i)| i));
            match image {
                Some(LayerImage::Ready { srv, size }) if i < MAX_LAYERS => {
                    textures[i + 1] = Some(srv.clone());
                    sizes.push(Some(*size));
                }
                _ => sizes.push(None),
            }
        }
        let view = plan.canvas.as_ref().map(|c| &c.view);
        let constants = composite_constants(&layers.plan, &sizes, [width, height], layers.motion.position(), view);
        match rgb {
            Some((canvas, region)) => {
                if layers.composite.as_ref().is_none_or(|t| (t.width, t.height) != (width, height)) {
                    layers.composite = Some(gpu.render_texture(width, height)?);
                }
                let Some(target) = layers.composite.as_ref() else { return Ok(()) };
                gpu.composite(&target.rtv, width, height, &textures, &constants)?;
                gpu.blit(target, backbuffer, width, height);
                gpu.downsample(target, &canvas.target, region)?;
                canvas.readback.copy_from(gpu, &canvas.target.texture);
            }
            None => {
                layers.composite = None;
                gpu.composite(backbuffer, width, height, &textures, &constants)?;
            }
        }
        layers.motion.drawn();
        layers.dirty = false;
        Ok(())
    }

    /// Draws the widgets over the finished frame in `backbuffer`: the status tiles, the audio
    /// traces, then the text of the lyrics widgets.
    fn draw_widgets(
        &mut self,
        gpu: &Gpu,
        backbuffer: &ID3D11RenderTargetView,
        lyrics: &mut LyricsState,
        tiles: &mut TileState,
    ) -> Result<(), GpuError> {
        // Failed tiles keep neither the traces nor the lyrics from being drawn (their error stays
        // in the status, `tile_error`); only the loss of the device ends the frame at once.
        let drawn_tiles = self.draw_tiles(gpu, backbuffer, tiles);
        self.tile_error = match &drawn_tiles {
            Err(GpuError::Failed(e)) => Some(e.clone()),
            _ => None,
        };
        if let Err(GpuError::Lost(_)) = drawn_tiles {
            return drawn_tiles;
        }
        // A failed trace pass does not keep the lyrics from being drawn (P9v9-N5); only the loss
        // of the device ends the frame at once.
        let traces = self.draw_traces(gpu, backbuffer);
        if let Err(GpuError::Lost(_)) = traces {
            return traces;
        }
        let texts = self.draw_texts(gpu, backbuffer, lyrics);
        self.text_error = match &texts {
            Err(GpuError::Failed(e)) => Some(e.clone()),
            _ => None,
        };
        // Both failed: the traces' error is passed on and the lyrics' error stays in the status
        // (`text_error`), so that neither is lost (P9v10-N2).
        traces?;
        texts?;
        self.widget_error = None;
        Ok(())
    }

    /// Draws the pictures of the status tiles (made anew where what they show changed).
    fn draw_tiles(
        &mut self,
        gpu: &Gpu,
        backbuffer: &ID3D11RenderTargetView,
        tiles: &mut TileState,
    ) -> Result<(), GpuError> {
        let mut old = std::mem::take(&mut self.tiles);
        for request in &self.wanted_tiles {
            if let Some(i) = old.iter().position(|s| s.request == *request) {
                self.tiles.push(old.swap_remove(i));
                continue;
            }
            let Some(rasterizer) = tiles.rasterizer() else { continue };
            let picture = match rasterizer.render(&request.layout) {
                Ok(Some(image)) => {
                    let texture = gpu.text_texture(image.width, image.height, &image.rgba)?;
                    Some((texture, [request.at[0], request.at[1], image.width as f32, image.height as f32]))
                }
                Ok(None) => None,
                Err(e) => return Err(GpuError::Failed(format!("status tiles: {e}"))),
            };
            self.tiles.push(TileSlot { request: request.clone(), picture });
        }
        for slot in &self.tiles {
            if let Some((picture, rect)) = &slot.picture {
                gpu.draw_text(backbuffer, picture, *rect)?;
            }
        }
        Ok(())
    }

    /// The tiles with a link that are drawn, in screen pixels (a click opens their link); none
    /// while the surface is paused (nobody sees them).
    fn tile_hits(&self) -> Vec<TileHit> {
        if self.paused {
            return Vec::new();
        }
        let origin = [self.window.screen.x, self.window.screen.y];
        let drawn: Vec<TileRequest> =
            self.tiles.iter().filter(|t| t.picture.is_some()).map(|t| t.request.clone()).collect();
        hits_of(origin, &drawn).collect()
    }

    /// Draws the pictures of the lyrics widgets (made anew where their text changed).
    fn draw_texts(
        &mut self,
        gpu: &Gpu,
        backbuffer: &ID3D11RenderTargetView,
        lyrics: &mut LyricsState,
    ) -> Result<(), GpuError> {
        self.update_texts(gpu, lyrics)?;
        for slot in &self.texts {
            let Some((picture, rect)) = &slot.picture else { continue };
            match slot.pivot {
                None => gpu.draw_text(backbuffer, picture, *rect)?,
                // A word that broke off, turned and moved for the time since then.
                Some(pivot) => {
                    let age = self.widgets.piece_age(&slot.request.text);
                    let Some(pose) = age.and_then(|age| break_pose(age, slot.font_px, pivot.rtl)) else { continue };
                    let (transform, area) = moved_picture(*rect, pivot.point, &pose);
                    gpu.draw_text_moved(backbuffer, picture, transform, area, pose.opacity)?;
                }
            }
        }
        Ok(())
    }

    /// Brings the pictures of the lyrics widgets up to date: unchanged ones stay, new ones are
    /// rasterized and uploaded ([`TextRasterizer`]), the others go.
    fn update_texts(&mut self, gpu: &Gpu, lyrics: &mut LyricsState) -> Result<(), GpuError> {
        let mut old = std::mem::take(&mut self.texts);
        for request in &self.wanted_texts {
            if let Some(i) = old.iter().position(|s| s.request == *request) {
                self.texts.push(old.swap_remove(i));
                continue;
            }
            let Some(rasterizer) = lyrics.rasterizer() else { continue };
            let (picture, pivot, font_px) = match rasterizer.render(request) {
                Ok(Some(image)) => {
                    let texture = gpu.text_texture(image.width, image.height, &image.rgba)?;
                    let rect = [image.at[0], image.at[1], image.width as f32, image.height as f32];
                    (Some((texture, rect)), image.pivot, image.font_px)
                }
                Ok(None) => (None, None, request.layout.font_px),
                Err(e) => return Err(GpuError::Failed(format!("lyrics: {e}"))),
            };
            self.texts.push(TextSlot { request: request.clone(), picture, pivot, font_px });
        }
        Ok(())
    }

    /// Draws the audio traces. Their GPU objects are created when they draw anything and
    /// released when they draw nothing.
    fn draw_traces(&mut self, gpu: &Gpu, backbuffer: &ID3D11RenderTargetView) -> Result<(), GpuError> {
        self.capsules.clear();
        self.draws.clear();
        if gpu.can_draw_widgets() {
            self.widgets.draw(&mut self.capsules, &mut self.draws);
        }
        if self.draws.is_empty() {
            self.widget_targets = None;
            return Ok(());
        }
        let side = |i: usize| self.draws.iter().map(|d| d.area[i].ceil().max(1.0) as u32).max().unwrap_or(1);
        let (width, height) = (side(2), side(3));
        let needed = self.capsules.len();
        let old = self.widget_targets.take();
        let (coverage, instances) = match old {
            Some(t) => (Some(t.coverage), Some((t.instances, t.capacity))),
            None => (None, None),
        };
        let coverage = match coverage {
            Some(c) if c.width >= width && c.height >= height => c,
            _ => gpu.coverage_texture(width, height)?,
        };
        let (instances, capacity) = match instances {
            Some((buffer, capacity)) if capacity >= needed => (buffer, capacity),
            _ => {
                let capacity = needed.next_power_of_two().max(1024);
                (gpu.instance_buffer(capacity)?, capacity)
            }
        };
        gpu.draw_widgets(backbuffer, &coverage, &instances, &self.capsules, &self.draws)?;
        self.widget_targets = Some(WidgetTargets { coverage, instances, capacity });
        Ok(())
    }

    /// Drawing the widgets failed: the frame is shown without them (warned once per error).
    fn widgets_failed(&mut self, error: &str) {
        if self.widget_error.as_deref() != Some(error) {
            tracing::warn!(key = ?self.window.key, "cannot draw the wallpaper widgets: {error}");
            self.widget_error = Some(error.to_owned());
        }
        self.widget_targets = None;
    }

    fn drop_swap_chain(&mut self) {
        self.swap = None;
        self.offscreen = None;
        self.token = false;
        self.not_ready_since = None;
        self.needs_frame = true;
    }

    /// Drops every object of the device (the device is gone or being released); a new device
    /// creates its swap chain right away.
    fn release(&mut self) {
        self.drop_swap_chain();
        self.swap_retry.succeeded();
        self.shown = None;
        self.media = None;
        self.media_drawn = 0;
        self.holding = false;
        self.timer = None;
        self.widget_targets = None;
        self.texts.clear();
        self.tiles.clear();
        if let Some(layers) = self.layers.as_mut() {
            layers.release();
        }
    }
}

/// The RGB canvas on the GPU.
#[derive(Debug)]
struct Canvas {
    target: RenderTexture,
    readback: Readback,
}

/// A shader rendered into the RGB canvas: the effect, or a covered wallpaper (proxy).
#[derive(Debug)]
struct CanvasShader {
    shown: Option<Rc<GpuProgram>>,
    showing_fallback: bool,
    needs_frame: bool,
    clock: ShaderClock,
    /// The clock continues a surface's animation: do not restart it for the program switch.
    continued: bool,
    pacer: Option<Pacer>,
    /// The offscreen target of a proxy (the wallpaper's aspect ratio).
    proxy_target: Option<RenderTexture>,
    /// Retries of a proxy target that could not be created.
    proxy_retry: Retry,
    /// The last frame could not be drawn (warned about once).
    draw_failed: bool,
    timer: Option<GpuTimer>,
    stats: FrameStats,
}

impl Default for CanvasShader {
    fn default() -> Self {
        Self {
            shown: None,
            showing_fallback: false,
            needs_frame: false,
            clock: ShaderClock::default(),
            continued: false,
            pacer: None,
            proxy_target: None,
            proxy_retry: Retry::new(CANVAS_RETRY, GPU_RETRY_MAX),
            draw_failed: false,
            timer: None,
            stats: FrameStats::default(),
        }
    }
}

impl CanvasShader {
    fn release(&mut self) {
        self.shown = None;
        self.proxy_target = None;
        self.proxy_retry.succeeded();
        self.timer = None;
        self.needs_frame = true;
    }
}

/// RGB devices.
struct Rgb {
    manager: DeviceManager,
    config: Arc<RgbConfig>,
    pacer: Pacer,
    image: CpuImage,
    /// `all_off` was sent for the current "off" period.
    off: bool,
    /// The PC is suspending: no updates until it resumed.
    suspended: bool,
    aspect: f32,
    stats: FrameStats,
}

impl std::fmt::Debug for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rgb")
            .field("off", &self.off)
            .field("suspended", &self.suspended)
            .field("aspect", &self.aspect)
            .finish_non_exhaustive()
    }
}

struct Renderer {
    rx: Receiver<RenderCommand>,
    wake: Arc<Event>,
    timer: WaitableTimer,
    jobs: Sender<WorkerJob>,
    control: Sender<ControlEvent>,
    telemetry: SharedTelemetry,
    audio: SharedAudio,
    cache: ShaderCache,
    /// Scene layer images (one entry per version of a file in the plan).
    images: HashMap<ImageKey, LayerImage>,
    plan: RenderPlan,
    windows: Vec<SurfaceWindow>,
    gpu: Option<Gpu>,
    gpu_error: Option<String>,
    gpu_retry: Option<Instant>,
    gpu_backoff: Duration,
    gpu_created: Option<Instant>,
    guard: GpuGuard,
    gpu_epoch: u64,
    device_losses: u32,
    /// Names of quarantined programs (`kind/name`) for the status.
    quarantined: BTreeMap<u64, String>,
    /// Names of suspected programs (`kind/name`) for the status.
    suspects: BTreeMap<u64, String>,
    /// The hardware adapters when GPU work was stopped (a change ends the lockout).
    lockout_adapters: Option<Vec<AdapterId>>,
    /// When to look for a hardware GPU while rendering in software.
    recheck: HardwareRecheck,
    programs: HashMap<u64, ProgramEntry>,
    probe_target: Option<RenderTexture>,
    surfaces: Vec<Surface>,
    canvas: Option<Canvas>,
    /// Retries of a canvas target that could not be created.
    canvas_retry: Retry,
    shader: CanvasShader,
    capture: Option<ScreenCapture>,
    rgb: Option<Rgb>,
    /// RGB managers that were switched off and are turning their LEDs off in the background.
    retiring_rgb: Vec<JoinHandle<()>>,
    local: LocalTime,
    published: Option<Instant>,
    telemetry_dirty: bool,
    /// The grid the frames of the desktop canvas are rendered on (see [`Pacer::set_anchor`]).
    epoch: Instant,
    /// The time base of every program shown on the desktop canvas, by program name.
    clocks: HashMap<String, SharedClock>,
    /// One player per video in the plan (per file version), shared by its surfaces.
    videos: HashMap<ImageKey, VideoPlayer>,
    /// When a video that cannot be played is opened again (see [`VideoRetry`]).
    video_retry: HashMap<ImageKey, VideoRetry>,
    /// Images and videos whose failure was reported (once per file version; a video again once
    /// it played for [`VIDEO_STABLE`] in between).
    media_reported: HashSet<ImageKey>,
    /// What the lyrics widgets show.
    lyrics: LyricsState,
    /// What the status tiles show.
    tiles: TileState,
    /// The drawn status tiles with a link, shared with the UI thread (which opens a link on a
    /// click), and what was last published there.
    hits: TileHits,
    published_hits: Vec<TileHit>,
}

impl Renderer {
    #[allow(clippy::too_many_arguments)]
    fn new(
        rx: Receiver<RenderCommand>,
        wake: Arc<Event>,
        timer: WaitableTimer,
        jobs: Sender<WorkerJob>,
        control: Sender<ControlEvent>,
        telemetry: SharedTelemetry,
        audio: SharedAudio,
        hits: TileHits,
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
            images: HashMap::new(),
            plan: RenderPlan::default(),
            windows: Vec::new(),
            gpu: None,
            gpu_error: None,
            gpu_retry: None,
            gpu_backoff: GPU_RETRY_MIN,
            gpu_created: None,
            guard: GpuGuard::default(),
            gpu_epoch: 0,
            device_losses: 0,
            quarantined: BTreeMap::new(),
            suspects: BTreeMap::new(),
            lockout_adapters: None,
            recheck: HardwareRecheck::default(),
            programs: HashMap::new(),
            probe_target: None,
            surfaces: Vec::new(),
            canvas: None,
            canvas_retry: Retry::new(CANVAS_RETRY, GPU_RETRY_MAX),
            shader: CanvasShader::default(),
            capture: None,
            rgb: None,
            retiring_rgb: Vec::new(),
            local: SystemClock.now(),
            published: None,
            telemetry_dirty: true,
            epoch: Instant::now(),
            clocks: HashMap::new(),
            videos: HashMap::new(),
            video_retry: HashMap::new(),
            media_reported: HashSet::new(),
            lyrics: LyricsState::default(),
            tiles: TileState::default(),
            hits,
            published_hits: Vec::new(),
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
            self.local = SystemClock.now();
            self.check_guard(now);
            self.ensure_gpu(now);
            self.check_trial(now);
            if let Err(e) = self.check_probes(now).and_then(|()| self.render_due(now)) {
                self.handle_gpu_error(e);
            }
            if let Some(capture) = self.capture.as_mut() {
                capture.tick(now);
            }
            if let Err(e) = self.update_devices(now) {
                self.handle_gpu_error(e);
            }
            self.publish(Instant::now());
            self.wait();
        }
    }

    // ---- commands ------------------------------------------------------------------------

    fn command(&mut self, command: RenderCommand) {
        // Lyrics come at word times and change no telemetry.
        match command {
            RenderCommand::Lyrics(query, info) => {
                self.lyrics.infos.insert(query, info);
                self.lyrics.serial += 1;
                return;
            }
            RenderCommand::LyricsStopped => {
                self.lyrics.infos.clear();
                self.lyrics.serial += 1;
                return;
            }
            // A tile's result changes its state in the status.
            RenderCommand::Tile(done) => {
                let (query, result) = *done;
                self.tiles.results.insert(query, result);
                self.tiles.serial += 1;
                self.telemetry_dirty = true;
                return;
            }
            RenderCommand::TilesStopped => {
                self.tiles.results.clear();
                self.tiles.serial += 1;
                self.telemetry_dirty = true;
                return;
            }
            _ => {}
        }
        match command {
            RenderCommand::Plan(plan) => self.apply_plan(*plan),
            RenderCommand::Windows(windows) => self.apply_windows(windows),
            RenderCommand::Prepared(prepared) => self.prepared(*prepared),
            RenderCommand::Image(loaded) => self.image_loaded(*loaded),
            RenderCommand::Suspend(done) => {
                self.suspend();
                done.set();
            }
            RenderCommand::Resume => {
                if let Some(rgb) = self.rgb.as_mut() {
                    // Windows reports a resume twice (automatic, then by the user): the devices
                    // are set up anew once.
                    if rgb.suspended {
                        rgb_ext::resumed(&rgb.manager);
                    }
                    rgb.suspended = false;
                    rgb.pacer.reset();
                }
            }
            RenderCommand::RgbRetry(device) => {
                if let Some(rgb) = self.rgb.as_ref() {
                    rgb_ext::retry(&rgb.manager, device.as_deref());
                }
            }
            RenderCommand::DisplayChanged => self.display_changed(Instant::now()),
            RenderCommand::Shutdown
            | RenderCommand::Lyrics(..)
            | RenderCommand::LyricsStopped
            | RenderCommand::Tile(..)
            | RenderCommand::TilesStopped => {}
        }
        self.telemetry_dirty = true;
    }

    /// The PC suspends: the LEDs go off right now (the controller's plan follows a moment
    /// later, which may be too late), and nothing is sent until it resumed.
    fn suspend(&mut self) {
        let Some(rgb) = self.rgb.as_mut() else { return };
        rgb.suspended = true;
        if rgb.config.off_when_idle {
            rgb.manager.all_off();
            rgb.off = true;
            rgb.stats.idle();
            if rgb.manager.wait_off(SUSPEND_OFF_TIMEOUT) {
                tracing::debug!("LEDs switched off for the suspend");
            } else {
                tracing::warn!("not every RGB device confirmed \"off\" before the suspend");
            }
        }
    }

    fn apply_plan(&mut self, plan: RenderPlan) {
        if plan.gpu_epoch != self.gpu_epoch {
            self.gpu_epoch = plan.gpu_epoch;
            if self.guard.disabled().is_some() || !self.quarantined.is_empty() || !self.suspects.is_empty() {
                tracing::info!("trying the GPU and the quarantined programs again");
            }
            self.guard.reset();
            self.quarantined.clear();
            self.suspects.clear();
            self.lockout_adapters = None;
            // Failed programs are prepared again; held ones are admitted by `check_trial`.
            self.programs.retain(|_, e| !matches!(e.state, ProgramState::Failed));
            self.gpu_retry = None;
            self.gpu_backoff = GPU_RETRY_MIN;
            // Images that failed (a file that was fixed meanwhile) are loaded again.
            self.images.retain(|_, i| !matches!(i, LayerImage::Failed(_)));
        }
        self.apply_rgb(&plan);
        // A covered wallpaper rendered for the LEDs continues the surface's animation, and the
        // surface continues the LEDs' when it becomes visible again.
        let proxy_key = |p: &RenderPlan| match p.canvas() {
            Some(CanvasSource::Proxy(proxy)) => Some(proxy.key.clone()),
            _ => None,
        };
        let (old, new) = (proxy_key(&self.plan), proxy_key(&plan));
        if old != new {
            if let Some(key) = &new
                && let Some(s) = self.surfaces.iter().find(|s| &s.window.key == key)
            {
                self.shader.clock.continue_from(&s.clock);
                self.shader.continued = true;
            }
            if let Some(key) = &old
                && let Some(s) = self.surfaces.iter_mut().find(|s| &s.window.key == key)
            {
                s.clock.continue_from(&self.shader.clock);
            }
        }
        // Screen capture.
        match plan.canvas() {
            Some(CanvasSource::Screen { monitor, rect, active }) => {
                let fps = plan.rgb.as_ref().map_or(30, |r| r.fps);
                match self.capture.as_mut() {
                    Some(c) if c.captures(monitor, rect) => c.update(*active, fps),
                    _ => self.capture = Some(ScreenCapture::new(self.cache.clone(), monitor, *rect, *active, fps)),
                }
            }
            _ => {
                if self.capture.take().is_some() {
                    tracing::debug!("screen capture stopped");
                }
            }
        }
        if !matches!(plan.canvas(), Some(CanvasSource::Effect { .. } | CanvasSource::Proxy(_))) {
            self.shader.pacer = None;
            self.shader.proxy_target = None;
        }
        if !matches!(plan.canvas(), Some(CanvasSource::Proxy(_))) {
            self.shader.proxy_retry.succeeded();
        }
        self.plan = plan;
        // The time of a program that left the desktop canvas starts again when it returns.
        let shared: Vec<&str> = self
            .plan
            .surfaces
            .iter()
            .filter(|s| s.canvas.is_some())
            .filter_map(|s| s.program.as_ref())
            .map(|p| p.name.as_str())
            .collect();
        self.clocks.retain(|name, _| shared.contains(&name.as_str()));
        self.request_programs();
        self.evict_programs();
        self.request_images();
    }

    /// Every version of an image file the plan's layers and image backgrounds show.
    fn wanted_images(&self) -> Vec<ImageKey> {
        let layers = self.plan.surfaces.iter().filter_map(|s| s.layers.as_ref()).flat_map(|l| l.images());
        let backgrounds = self
            .plan
            .surfaces
            .iter()
            .filter_map(|s| s.media.as_ref())
            .filter(|m| m.kind == MediaKind::Image)
            .map(|m| m.key.clone());
        layers.chain(backgrounds).collect()
    }

    /// Asks the worker for the layer images of the plan that are not known yet (only while a
    /// device exists) and forgets the ones no longer shown. The loaded version of a replaced
    /// file stays until the new one is ready.
    fn request_images(&mut self) {
        let wanted = self.wanted_images();
        self.images.retain(|key, image| {
            wanted.contains(key)
                || (matches!(image, LayerImage::Ready { .. }) && wanted.iter().any(|(path, _)| *path == key.0))
        });
        if self.gpu.is_none() {
            return;
        }
        for key in wanted {
            if self.images.contains_key(&key) {
                continue;
            }
            let state = if self.jobs.send(WorkerJob::Image(key.clone())).is_ok() {
                LayerImage::Pending
            } else {
                LayerImage::Failed("the image worker is not running".into())
            };
            self.images.insert(key, state);
        }
    }

    /// A layer image was decoded: upload it and redraw the surfaces that show it.
    fn image_loaded(&mut self, loaded: LoadedImage) {
        let LoadedImage { key, result } = loaded;
        if !matches!(self.images.get(&key), Some(LayerImage::Pending)) {
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else { return };
        let uploaded = match result {
            Ok(image) => gpu.image_texture(image.width, image.height, &image.rgba).map(|srv| {
                tracing::debug!(path = %key.0.display(), width = image.width, height = image.height, "layer image loaded");
                LayerImage::Ready { srv, size: [image.width, image.height] }
            }),
            Err(e) => Ok(LayerImage::Failed(e)),
        };
        let state = match uploaded {
            Ok(state) => state,
            Err(GpuError::Failed(e)) => LayerImage::Failed(e),
            Err(lost) => {
                self.handle_gpu_error(lost);
                return;
            }
        };
        if let LayerImage::Failed(e) = &state {
            tracing::warn!("scene layer image cannot be shown: {e}");
        }
        // Older versions of the file are no longer needed.
        self.images.retain(|k, _| k.0 != key.0);
        self.images.insert(key.clone(), state);
        for s in &mut self.surfaces {
            if let Some(layers) = s.layers.as_mut()
                && layers.plan.images().any(|k| k == key)
            {
                layers.dirty = true;
                // Shown with the next tick, also on a surface that ticks slowly.
                s.pacer.reset();
            }
        }
    }

    fn apply_rgb(&mut self, plan: &RenderPlan) {
        self.retiring_rgb.retain(|h| !h.is_finished());
        match plan.rgb.as_ref() {
            None => {
                if let Some(rgb) = self.rgb.take() {
                    // Turning the LEDs off waits for the devices (up to a few seconds); the
                    // wallpapers must not stand still meanwhile.
                    tracing::info!("RGB disabled; switching the LEDs off in the background");
                    let manager = rgb.manager;
                    match std::thread::Builder::new()
                        .name("fx-rgb-off".into())
                        .spawn(move || rgb_ext::shutdown(manager))
                    {
                        Ok(handle) => self.retiring_rgb.push(handle),
                        // The manager was dropped with the closure, which switched the LEDs off.
                        Err(e) => tracing::warn!("cannot start a thread to switch the LEDs off: {e}"),
                    }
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
                        suspended: false,
                        aspect: 0.0,
                        stats: FrameStats::default(),
                    });
                }
            },
        }
        if let (Some(rgb), Some(r)) = (&mut self.rgb, &plan.rgb) {
            // Devices placed in desktop coordinates: where the canvas lies on the desktop (the
            // LED positions are computed again only when it changes).
            rgb_ext::set_canvas_frame(&mut rgb.manager, r.frame.as_ref());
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
        // The fallback package of an image or video is prepared too, so that it shows at once
        // when the picture fails.
        let mut list: Vec<Arc<Program>> = self.plan.surfaces.iter().filter_map(|s| s.program.clone()).collect();
        match self.plan.canvas() {
            Some(CanvasSource::Effect { program, .. }) => list.push(Arc::clone(program)),
            Some(CanvasSource::Proxy(proxy)) => list.push(Arc::clone(&proxy.program)),
            _ => {}
        }
        list
    }

    fn report(&self, kind: PackageKind, name: &str, hash: u64, error: Option<String>) {
        let status = ShaderStatus { kind, name: name.to_owned(), hash, error };
        let _ = self.control.send(ControlEvent::Input(Input::Shader(status)));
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
                    if let Some(message) = self.guard.quarantined(program.hash) {
                        self.report(program.kind, &program.name, program.hash, Some(message.to_owned()));
                        ProgramState::Failed
                    } else if !self.guard.admit(program.hash) {
                        tracing::info!(
                            kind = program.kind.as_str(),
                            name = %program.name,
                            "suspected of a GPU timeout together with another program: waiting until that one ran \
                             cleanly"
                        );
                        ProgramState::Held
                    } else {
                        self.prepare(&program)
                    }
                }
            };
            self.programs.insert(program.hash, ProgramEntry { program, state, recompiled: false });
        }
    }

    /// Sends a program to the worker (it is pending until prepared).
    fn prepare(&self, program: &Arc<Program>) -> ProgramState {
        if self.guard.is_suspect(program.hash) {
            tracing::info!(
                kind = program.kind.as_str(),
                name = %program.name,
                "trying a program suspected of a GPU timeout on its own"
            );
        }
        if self.jobs.send(WorkerJob::Program(PrepareJob { program: Arc::clone(program), skip_cache: false })).is_err() {
            tracing::error!("the shader worker is not running");
            return ProgramState::Failed;
        }
        ProgramState::Pending
    }

    /// A program the render thread prepares or runs, for the GPU guard.
    fn run_of(hash: u64, entry: &ProgramEntry) -> Option<ProgramRun> {
        let (probing, since) = match &entry.state {
            ProgramState::Pending => (false, None),
            ProgramState::Probing { .. } => (true, None),
            ProgramState::Ready { since, .. } => (false, Some(*since)),
            ProgramState::Held | ProgramState::Failed => return None,
        };
        Some(ProgramRun { hash, probing, since, builtin: entry.program.origin == Some(Origin::Builtin) })
    }

    /// Every program the render thread prepares or runs.
    fn runs(&self) -> Vec<ProgramRun> {
        self.programs.iter().filter_map(|(&hash, e)| Self::run_of(hash, e)).collect()
    }

    /// The suspect on trial, if it is prepared or runs (without allocating: checked every loop).
    fn trial_run(&self) -> Option<ProgramRun> {
        let hash = self.guard.trial()?;
        Self::run_of(hash, self.programs.get(&hash)?)
    }

    /// Clears a suspect that ran cleanly long enough, and starts the next one.
    fn check_trial(&mut self, now: Instant) {
        if self.gpu.is_none() {
            return;
        }
        let run = self.trial_run();
        if let Some(hash) = self.guard.check_trial(now, run.as_slice())
            && let Some(name) = self.suspects.remove(&hash)
        {
            tracing::info!(program = %name, "ran cleanly after a GPU timeout; no longer suspected");
            self.telemetry_dirty = true;
        }
        let held: Vec<u64> =
            self.programs.iter().filter(|(_, e)| matches!(e.state, ProgramState::Held)).map(|(&h, _)| h).collect();
        for hash in held {
            if self.guard.admit(hash) {
                let Some(program) = self.programs.get(&hash).map(|e| Arc::clone(&e.program)) else { continue };
                let state = self.prepare(&program);
                if let Some(entry) = self.programs.get_mut(&hash) {
                    entry.state = state;
                }
            }
        }
        // A suspect cleared by `tesserac fx resume` is no longer listed.
        let guard = &self.guard;
        self.suspects.retain(|hash, _| guard.is_suspect(*hash));
    }

    fn evict_programs(&mut self) {
        let used: Vec<u64> = self.all_programs().iter().map(|p| p.hash).collect();
        self.programs.retain(|hash, _| used.contains(hash));
    }

    /// Constants for the test frame of a program: the parameters and resolution it will run
    /// with (loops often depend on them).
    fn probe_constants(&self, hash: u64, kind: PackageKind) -> FrameConstants {
        let params = self
            .plan
            .surfaces
            .iter()
            .find(|s| s.program.as_ref().is_some_and(|p| p.hash == hash))
            .map(|s| s.params)
            .or_else(|| match self.plan.canvas() {
                Some(CanvasSource::Effect { program, params, .. }) if program.hash == hash => Some(**params),
                Some(CanvasSource::Proxy(p)) if p.program.hash == hash => Some(p.params),
                _ => None,
            })
            .unwrap_or_default();
        let resolution = match kind {
            PackageKind::Effect => (CANVAS_WIDTH, CANVAS_HEIGHT),
            PackageKind::Wallpaper => {
                self.windows.iter().map(|w| (w.width, w.height)).max_by_key(|(w, h)| w * h).unwrap_or((1920, 1080))
            }
        };
        let mut constants = FrameConstants {
            time: 1.0,
            delta: 1.0 / 30.0,
            frame: 1,
            resolution: [resolution.0 as f32, resolution.1 as f32],
            aspect: resolution.0 as f32 / resolution.1.max(1) as f32,
            workspace_count: 1,
            local_time: self.local.seconds(),
            date: self.local.date(),
            params,
            ..FrameConstants::default()
        };
        // The canvas of the surface the program runs on (loops may depend on its size too).
        let placement = self
            .plan
            .surfaces
            .iter()
            .find(|s| s.program.as_ref().is_some_and(|p| p.hash == hash))
            .and_then(|s| s.canvas);
        constants.set_canvas(placement.as_ref().map(|p| &p.view));
        constants
    }

    fn prepared(&mut self, prepared: Prepared) {
        enum Outcome {
            Probing(Rc<GpuProgram>, Probe),
            Failed(String),
            /// The cached bytecode was rejected; a fresh compilation was requested.
            Recompiling,
            /// The device was lost meanwhile; the next GPU call reports it.
            Lost,
        }
        let Some(gpu) = &self.gpu else { return };
        let Some(entry) = self.programs.get(&prepared.hash) else { return };
        if !matches!(entry.state, ProgramState::Pending) {
            return;
        }
        let builtin = entry.program.origin == Some(Origin::Builtin);
        let (audio, mouse, recompiled) = (entry.program.audio, entry.program.mouse, entry.recompiled);
        let program_arc = Arc::clone(&entry.program);
        let constants = self.probe_constants(prepared.hash, prepared.kind);
        if self.probe_target.is_none() {
            match gpu.render_texture(PROBE_SIZE, PROBE_SIZE) {
                Ok(t) => self.probe_target = Some(t),
                Err(e) => tracing::debug!("cannot create the probe target: {e}"),
            }
        }
        let outcome = match prepared.result {
            Err(e) => Outcome::Failed(e),
            Ok(_) if !gpu_guard::may_run(gpu.software, builtin) => Outcome::Failed(gpu_guard::SOFTWARE_REFUSED.into()),
            Ok(p) => match gpu.pixel_shader(&p.bytecode) {
                Err(GpuError::Failed(e)) if p.from_cache.is_some() && !recompiled => {
                    // A damaged or foreign cache entry: the worker drops it and compiles again
                    // (the render thread does not touch the file system).
                    tracing::warn!(name = %prepared.name, "cached shader rejected ({e}); recompiling");
                    if let Some(entry) = self.programs.get_mut(&prepared.hash) {
                        entry.recompiled = true;
                    }
                    let job = PrepareJob { program: Arc::clone(&program_arc), skip_cache: true };
                    if self.jobs.send(WorkerJob::Program(job)).is_ok() {
                        Outcome::Recompiling
                    } else {
                        Outcome::Failed("the shader worker is not running".into())
                    }
                }
                Err(GpuError::Lost(e)) => {
                    tracing::debug!("{e}");
                    Outcome::Lost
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
                    match (failed, &self.probe_target) {
                        (Some(e), _) => Outcome::Failed(e),
                        (None, None) => Outcome::Failed("cannot create the probe target".into()),
                        (None, Some(target)) => {
                            let program = GpuProgram {
                                hash: prepared.hash,
                                name: prepared.name.clone(),
                                ps,
                                textures,
                                audio,
                                mouse,
                            };
                            match gpu.start_probe(target, &program.ps, &program.textures, &constants) {
                                Ok(probe) => Outcome::Probing(Rc::new(program), probe),
                                Err(GpuError::Lost(e)) => {
                                    tracing::debug!("{e}");
                                    Outcome::Lost
                                }
                                Err(GpuError::Failed(e)) => Outcome::Failed(e),
                            }
                        }
                    }
                }
            },
        };
        let Some(entry) = self.programs.get_mut(&prepared.hash) else { return };
        match outcome {
            Outcome::Recompiling | Outcome::Lost => {}
            Outcome::Probing(program, probe) => {
                tracing::debug!(kind = prepared.kind.as_str(), name = %prepared.name, "program ready; test frame submitted");
                let now = Instant::now();
                entry.state = ProgramState::Probing {
                    program,
                    probe,
                    started: now,
                    next_check: now + PROBE_CHECK_MIN,
                    interval: PROBE_CHECK_MIN,
                };
            }
            Outcome::Failed(e) => {
                tracing::warn!(kind = prepared.kind.as_str(), name = %prepared.name, "program failed: {e}");
                entry.state = ProgramState::Failed;
                self.report(prepared.kind, &prepared.name, prepared.hash, Some(e));
            }
        }
    }

    /// Checks the test frames of programs on probation that are due.
    fn check_probes(&mut self, now: Instant) -> Result<(), GpuError> {
        let Some(gpu) = &self.gpu else { return Ok(()) };
        let mut reports = Vec::new();
        for (hash, entry) in &mut self.programs {
            let ProgramState::Probing { program, probe, started, next_check, interval } = &mut entry.state else {
                continue;
            };
            if now < *next_check {
                continue;
            }
            match gpu.poll_probe(probe)? {
                Some(time) if GpuGuard::probe_passes(time) => {
                    tracing::info!(
                        kind = entry.program.kind.as_str(),
                        name = %entry.program.name,
                        probe_ms = time.map(|t| t.as_secs_f64() * 1000.0),
                        "program ready"
                    );
                    entry.state = ProgramState::Ready { program: Rc::clone(program), since: now };
                    reports.push((entry.program.kind, entry.program.name.clone(), *hash, None));
                }
                Some(time) => {
                    let message = self.guard.probe_failed(*hash, time);
                    entry.state = ProgramState::Failed;
                    reports.push((entry.program.kind, entry.program.name.clone(), *hash, Some(message)));
                }
                None if now.saturating_duration_since(*started) > PROBE_TIMEOUT => {
                    let message = self.guard.probe_failed(*hash, None);
                    entry.state = ProgramState::Failed;
                    reports.push((entry.program.kind, entry.program.name.clone(), *hash, Some(message)));
                }
                None => {
                    *interval = (*interval * 2).min(PROBE_CHECK_MAX);
                    *next_check = now + *interval;
                }
            }
        }
        for (kind, name, hash, error) in reports {
            if let Some(message) = &error {
                tracing::error!(kind = kind.as_str(), name = %name, "{message}");
                self.quarantined.insert(hash, format!("{}/{name}", kind.as_str()));
            }
            self.report(kind, &name, hash, error);
            self.telemetry_dirty = true;
        }
        Ok(())
    }

    // ---- device lifecycle ------------------------------------------------------------------

    fn ensure_gpu(&mut self, now: Instant) {
        let needed = self.plan.needs_gpu() && self.guard.disabled().is_none();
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
                if gpu.software {
                    tracing::warn!(
                        adapter = %gpu.adapter,
                        "rendering in software (no GPU driver): only built-in packages run, wallpapers at most \
                         {} fps and {} pixels high; looking for a GPU again from time to time",
                        gpu_guard::SOFTWARE_WALLPAPER_FPS,
                        gpu_guard::SOFTWARE_RENDER_HEIGHT
                    );
                }
                self.recheck.device_created(now, gpu.software);
                self.gpu = Some(gpu);
                self.gpu_error = None;
                self.gpu_retry = None;
                self.gpu_created = Some(now);
                self.request_programs();
                self.request_images();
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
            s.release();
        }
        // The decoders use the device: they are told to stop (without waiting for them; a
        // decoder may hold the old device until its current read returns), and a new device
        // starts them again.
        self.videos.clear();
        self.video_retry.clear();
        self.canvas = None;
        self.canvas_retry.succeeded();
        self.shader.release();
        self.probe_target = None;
        self.programs.clear();
        self.images.clear();
        if let Some(gpu) = &self.gpu {
            gpu.flush();
        }
        self.gpu = None;
        self.recheck.device_released();
        self.telemetry_dirty = true;
    }

    /// Ends a GPU lockout whose time is up, and looks for a hardware GPU when it is time to.
    fn check_guard(&mut self, now: Instant) {
        if self.guard.expire(now) {
            tracing::info!("the GPU lockout is over; resuming GPU work");
            self.gpu_enabled();
        }
        if self.gpu.as_ref().is_some_and(|g| g.software) && self.recheck.due(now) {
            self.look_for_hardware(now);
        }
    }

    /// Tells the service that GPU work may resume (after a lockout).
    fn gpu_enabled(&mut self) {
        self.lockout_adapters = None;
        self.gpu_retry = None;
        self.gpu_backoff = GPU_RETRY_MIN;
        self.telemetry_dirty = true;
        let notice = GpuNotice::Enabled { epoch: self.gpu_epoch };
        let _ = self.control.send(ControlEvent::Input(Input::Gpu(notice)));
    }

    /// The display configuration changed: a driver installation, a new or removed GPU.
    fn display_changed(&mut self, now: Instant) {
        if self.guard.disabled().is_some()
            && let Some(before) = &self.lockout_adapters
        {
            match hardware_adapters() {
                Ok(adapters) if &adapters != before => {
                    if self.guard.adapters_changed(now) {
                        tracing::info!("the GPUs changed (driver update or new adapter); resuming GPU work");
                        self.gpu_enabled();
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::debug!("cannot list the GPUs: {e}"),
            }
        }
        if self.gpu.as_ref().is_some_and(|g| g.software) {
            self.look_for_hardware(now);
        }
    }

    /// While rendering in software: recreates the device if a hardware adapter is listed.
    fn look_for_hardware(&mut self, now: Instant) {
        match hardware_adapters() {
            Ok(adapters) if !adapters.is_empty() => {
                tracing::info!(adapters = adapters.len(), "a GPU is available; leaving the software renderer");
                self.release_gpu();
                self.recheck.switching();
                self.gpu_retry = None;
                self.gpu_backoff = GPU_RETRY_MIN;
            }
            Ok(_) => self.recheck.none_found(now),
            Err(e) => {
                tracing::debug!("cannot list the GPUs: {e}");
                self.recheck.none_found(now);
            }
        }
    }

    fn handle_gpu_error(&mut self, error: GpuError) {
        match error {
            GpuError::Lost(message) => {
                let now = Instant::now();
                let (mut reason, mut cause) = self
                    .gpu
                    .as_ref()
                    .and_then(Gpu::removed_reason)
                    .unwrap_or_else(|| ("unknown".to_owned(), LossCause::Other));
                // A driver update gives the adapter a new id; whatever the driver reports, the
                // loss is not caused by a program then.
                if cause != LossCause::Removed && self.gpu.as_ref().and_then(Gpu::adapter_gone) == Some(true) {
                    reason.push_str("; the GPU adapter changed (driver update or removal)");
                    cause = LossCause::Removed;
                }
                tracing::error!("{message} (reason: {reason}); recreating the device");
                self.device_losses = self.device_losses.saturating_add(1);
                let verdict = self.guard.device_lost(now, cause, &self.runs());
                for (hash, message) in verdict.quarantine {
                    self.suspects.remove(&hash);
                    if let Some(entry) = self.programs.get(&hash) {
                        let (kind, name) = (entry.program.kind, entry.program.name.clone());
                        tracing::error!(kind = kind.as_str(), name = %name, "{message}");
                        self.quarantined.insert(hash, format!("{}/{name}", kind.as_str()));
                        self.report(kind, &name, hash, Some(message));
                    }
                }
                for hash in verdict.suspects {
                    if let Some(entry) = self.programs.get(&hash) {
                        let (kind, name) = (entry.program.kind, &entry.program.name);
                        tracing::warn!(
                            kind = kind.as_str(),
                            name = %name,
                            "suspected of the GPU timeout together with another program; the suspects start again \
                             one at a time"
                        );
                        self.suspects.insert(hash, format!("{}/{name}", kind.as_str()));
                    }
                }
                if let Some(reason) = verdict.disable {
                    self.lockout_adapters = hardware_adapters().ok();
                    let notice = GpuNotice::Disabled { reason, epoch: self.gpu_epoch };
                    let _ = self.control.send(ControlEvent::Input(Input::Gpu(notice)));
                }
                // Repeated losses shortly after creation back off; an isolated one (driver
                // update, TDR) recovers immediately.
                let recent = self.gpu_created.is_some_and(|t| now.duration_since(t) < Duration::from_secs(10));
                self.release_gpu();
                self.gpu_error = Some(format!("{message} ({reason})"));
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

    /// Renders every consumer of the render device that is due. A failure of one consumer is
    /// logged and does not affect the others (each failure path reschedules its consumer);
    /// only the loss of the device is returned.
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
        self.update_canvas_target(now)?;
        self.update_media(now)?;
        for i in 0..self.surfaces.len() {
            contain(self.render_surface(i, now))?;
        }
        self.publish_hits();
        contain(self.render_canvas(now))
    }

    /// Hands the drawn status tiles with a link to the UI thread when they changed; it watches
    /// the mouse only while there are any.
    fn publish_hits(&mut self) {
        let hits: Vec<TileHit> = self.surfaces.iter().flat_map(Surface::tile_hits).collect();
        if hits == self.published_hits {
            return;
        }
        let any = !hits.is_empty();
        let had = !self.published_hits.is_empty();
        self.hits.set(hits.clone());
        self.published_hits = hits;
        if any != had {
            post_to_ui(msg::TILES, usize::from(any), 0);
        }
    }

    /// Keeps one player per video of the plan (per file version; a video spanned over several
    /// monitors is decoded once), plays it while any surface that shows it is not paused, and
    /// reports images and videos that cannot be shown (once per file version).
    fn update_media(&mut self, now: Instant) -> Result<(), GpuError> {
        let Some(gpu) = self.gpu.as_ref() else { return Ok(()) };
        let mut wanted: Vec<(ImageKey, bool)> = Vec::new();
        for s in &self.plan.surfaces {
            let Some(m) = s.media.as_ref().filter(|m| m.kind == MediaKind::Video) else { continue };
            match wanted.iter_mut().find(|(k, _)| *k == m.key) {
                Some((_, playing)) => *playing |= !s.paused,
                None => wanted.push((m.key.clone(), !s.paused)),
            }
        }
        self.videos.retain(|key, _| wanted.iter().any(|(k, _)| k == key));
        self.video_retry.retain(|key, _| wanted.iter().any(|(k, _)| k == key));
        for (key, playing) in &wanted {
            // A video that cannot be played (or broke while playing) is opened again later,
            // waiting longer every time; one that played for a while is reported again when it
            // breaks. Only the first failure of a series is a warning.
            if let Some(player) = self.videos.get(key) {
                let retry = self.video_retry.entry(key.clone()).or_insert_with(VideoRetry::new);
                match retry.step(player.failed(), player.is_live(), now) {
                    VideoStep::Wait => {}
                    VideoStep::Failed { delay, first } => {
                        let error = player.error().unwrap_or_default();
                        if first {
                            tracing::warn!(path = %key.0.display(), "video cannot be shown: {error}; opening it again in {delay:?}");
                        } else {
                            tracing::debug!(path = %key.0.display(), "video cannot be shown: {error}; opening it again in {delay:?}");
                        }
                    }
                    VideoStep::Reopen => {
                        tracing::debug!(path = %key.0.display(), "opening the video again");
                        self.videos.remove(key);
                    }
                    VideoStep::Stable => {
                        self.media_reported.remove(key);
                    }
                }
            }
            if !self.videos.contains_key(key) && gpu.can_draw_media() {
                tracing::debug!(path = %key.0.display(), "starting a video player");
                self.videos.insert(key.clone(), VideoPlayer::open(gpu, &key.0, Arc::clone(&self.wake)));
            }
            if let Some(player) = self.videos.get_mut(key) {
                player.advance(gpu, now, *playing)?;
            }
        }
        // Failures, for the `media-error` notification (the log has them already): once per
        // file version, for a video once per series of retries.
        let mut failed = Vec::new();
        for m in self.plan.surfaces.iter().filter_map(|s| s.media.as_ref()) {
            let error = match m.kind {
                MediaKind::Image => match self.images.get(&m.key) {
                    Some(LayerImage::Failed(e)) => Some(e.clone()),
                    _ => None,
                },
                MediaKind::Video => self.videos.get(&m.key).and_then(VideoPlayer::error),
            };
            if let Some(error) = error
                && !self.media_reported.contains(&m.key)
                && !failed.iter().any(|(k, _): &(ImageKey, String)| *k == m.key)
            {
                failed.push((m.key.clone(), error));
            }
        }
        let shown: Vec<&ImageKey> =
            self.plan.surfaces.iter().filter_map(|s| s.media.as_ref()).map(|m| &m.key).collect();
        self.media_reported.retain(|k| shown.contains(&k));
        for (key, error) in failed {
            let notice = MediaNotice { path: key.0.clone(), error };
            let _ = self.control.send(ControlEvent::Input(Input::Media(notice)));
            self.media_reported.insert(key);
            self.telemetry_dirty = true;
        }
        Ok(())
    }

    /// Creates or drops the GPU side of the RGB canvas (screen capture has its own). A target
    /// that cannot be created is retried with a growing delay (warned about once); only the
    /// loss of the device is returned.
    fn update_canvas_target(&mut self, now: Instant) -> Result<(), GpuError> {
        let wanted = self.plan.canvas().is_some_and(|c| !matches!(c, CanvasSource::Screen { .. }));
        match (&self.gpu, wanted, &self.canvas) {
            (Some(gpu), true, None) if self.canvas_retry.ready(now) => {
                let created = gpu.render_texture(CANVAS_WIDTH, CANVAS_HEIGHT).and_then(|target| {
                    let readback = gpu.readback(CANVAS_WIDTH, CANVAS_HEIGHT)?;
                    gpu.clear(&target.rtv, EFFECT_FALLBACK);
                    Ok(Canvas { target, readback })
                });
                match created {
                    Ok(canvas) => {
                        self.canvas = Some(canvas);
                        self.canvas_retry.succeeded();
                    }
                    Err(GpuError::Failed(e)) => {
                        let (delay, first) = self.canvas_retry.failed(now);
                        if first {
                            tracing::warn!("cannot create the RGB canvas ({e}); retrying in {delay:?}");
                        } else {
                            tracing::debug!("cannot create the RGB canvas ({e}); retrying in {delay:?}");
                        }
                    }
                    Err(lost) => return Err(lost),
                }
            }
            (_, false, Some(_)) | (None, _, Some(_)) => self.canvas = None,
            (_, false, None) => self.canvas_retry.succeeded(),
            _ => {}
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn render_surface(&mut self, index: usize, now: Instant) -> Result<(), GpuError> {
        let Self {
            gpu,
            surfaces,
            programs,
            plan,
            canvas,
            audio,
            local,
            images,
            clocks,
            epoch,
            videos,
            lyrics,
            tiles,
            ..
        } = self;
        let Some(gpu) = gpu.as_ref() else { return Ok(()) };
        let Some(surface) = surfaces.get_mut(index) else { return Ok(()) };
        let Some(sp) = plan.surfaces.iter().find(|p| p.key == surface.window.key) else { return Ok(()) };
        // The surfaces of the desktop canvas render on a common grid with a common time base.
        let anchor = sp.canvas.is_some().then_some(*epoch);

        let resynced = surface.widgets.sync(&sp.widgets);
        surface.widgets.set_audio(sp.widget_audio);
        // The lyrics widgets take the newest result of the lyrics source.
        if resynced || surface.lyrics_seen != lyrics.serial {
            surface.lyrics_seen = lyrics.serial;
            surface.widgets.set_lyrics(&lyrics.infos);
        }
        // The status says why lyrics are not drawn (P9v9-N3).
        let text_problem = if gpu.can_draw_text() {
            lyrics.problem().or_else(|| surface.text_error.clone())
        } else {
            Some("lyrics: the text shader is unavailable (see the log)".to_owned())
        };
        surface.widgets.set_text_problem(text_problem);
        // The status tiles take the newest results of the tile source (and the time they name, by
        // the minute).
        let minute = chrono::Utc::now().timestamp().div_euclid(60);
        if resynced || surface.tiles_seen != (tiles.serial, minute) {
            surface.tiles_seen = (tiles.serial, minute);
            surface.widgets.set_tiles(&tiles.results);
            surface.tiles_dirty = true;
        }
        let tile_problem = if gpu.can_draw_text() {
            tiles.problem().or_else(|| surface.tile_error.clone())
        } else {
            Some("status tiles: the text shader is unavailable (see the log)".to_owned())
        };
        surface.widgets.set_tile_problem(tile_problem);

        // An image or video: the picture once it is ready; when it cannot be shown, the
        // fallback package (the program switches below) or the background colour.
        let use_program = match sp.media.as_deref() {
            None => {
                if surface.media.take().is_some() {
                    surface.needs_frame = true;
                }
                surface.holding = false;
                true
            }
            Some(m) => {
                let status = media_status(images, videos, m, gpu.can_draw_media());
                let shows_something = surface.shown.is_some() || surface.showing_fallback;
                let choice =
                    choose_media(status, surface.media.as_ref(), sp.program.is_some(), shows_something, m.color);
                surface.holding = matches!(choice, MediaChoice::Keep);
                let (next, use_program) = match choice {
                    MediaChoice::Show(shown) => (Some(shown), false),
                    MediaChoice::Program => (None, true),
                    MediaChoice::Keep => (None, false),
                };
                let changed = match (&surface.media, &next) {
                    (Some(a), Some(b)) => !a.same(b),
                    (None, None) => false,
                    _ => true,
                };
                if changed {
                    surface.needs_frame = true;
                }
                surface.media = next;
                use_program
            }
        };
        // The frame rate: a video's own rate at most, a package's cap (also as a fallback).
        let showing_video = surface.media.as_ref().is_some_and(MediaShown::is_moving);
        let video_fps = sp
            .media
            .as_ref()
            .filter(|_| showing_video)
            .and_then(|m| videos.get(&m.key))
            .and_then(VideoPlayer::info)
            .map(|i| i.fps.ceil() as u32);
        let program_cap = sp.program.as_ref().and_then(|p| p.fps).filter(|_| use_program);
        let surface_fps = sp.fps.min(video_fps.or(program_cap).unwrap_or(u32::MAX)).max(1);

        // Image layers appear, change or go (without the composite shader, scenes show their
        // background alone). Animating widgets without a scene composite like a scene without
        // image layers, so that they animate at their own rate over a background with a lower
        // one; idle ones are drawn over the background's own frames (unless the background is
        // drawn too rarely to notice audio).
        let background_fps = surface
            .animated()
            .then(|| gpu_guard::wallpaper_limits(gpu.software, surface_fps, plan.max_render_height).0);
        let overlay_wanted = sp.layers.is_none() && surface.widgets.wants_overlay(background_fps);
        let overlay = overlay_wanted.then(|| match surface.layers.as_ref() {
            Some(l) if *l.plan == overlay_layers(sp.widget_fps) => Arc::clone(&l.plan),
            _ => Arc::new(overlay_layers(sp.widget_fps)),
        });
        let wanted_layers = sp.layers.as_ref().or(overlay.as_ref()).filter(|_| gpu.can_composite());
        match (wanted_layers, surface.layers.as_mut()) {
            (None, Some(_)) => {
                surface.layers = None;
                surface.needs_frame = true;
            }
            (Some(wanted), None) => {
                surface.layers = Some(SurfaceLayers::new(Arc::clone(wanted)));
                surface.needs_frame = true;
            }
            (Some(wanted), Some(layers)) if layers.plan != *wanted => {
                layers.plan = Arc::clone(wanted);
                layers.dirty = true;
                surface.pacer.reset();
            }
            _ => {}
        }
        // A new text of a lyrics widget (a word, a line, a setting) needs one frame; between
        // words nothing is drawn for it (with layers: one composite without a new background).
        // A word that broke off is a picture of its own while it falls (the widgets animate
        // meanwhile, so frames come at the widget rate).
        let wanted_texts: Vec<TextRequest> = if gpu.can_draw_text() && !sp.paused {
            let lines = surface.widgets.texts().map(|(p, t)| TextRequest::of(p, t));
            lines.chain(surface.widgets.pieces().map(|(p, t)| TextRequest::of(p, t))).collect()
        } else {
            Vec::new()
        };
        // A paused surface keeps its last frame until it resumes.
        if !sp.paused && wanted_texts != surface.wanted_texts {
            surface.wanted_texts = wanted_texts;
            match surface.layers.as_mut() {
                Some(layers) => layers.dirty = true,
                None => surface.needs_frame = true,
            }
        }
        // A tile that shows something new needs one frame, like a new line of lyrics.
        if surface.tiles_dirty && !sp.paused {
            surface.tiles_dirty = false;
            let wanted = if gpu.can_draw_text() && surface.widgets.has_tiles() {
                tile_requests(&sp.widgets, &tiles.results, chrono::Utc::now())
            } else {
                Vec::new()
            };
            if wanted != surface.wanted_tiles {
                surface.wanted_tiles = wanted;
                match surface.layers.as_mut() {
                    Some(layers) => layers.dirty = true,
                    None => surface.needs_frame = true,
                }
            }
        }

        // Pause transitions.
        if sp.paused != surface.paused {
            surface.paused = sp.paused;
            if sp.paused {
                surface.clock.pause();
                surface.stats.idle();
                surface.widgets.pause();
                if let Some(layers) = surface.layers.as_mut() {
                    layers.motion.pause();
                }
            } else {
                surface.pacer.reset();
            }
        }
        // The software rasterizer renders on the CPU: fewer, smaller frames.
        let (fps, max_render_height) = gpu_guard::wallpaper_limits(gpu.software, surface_fps, plan.max_render_height);
        surface.pacer.set_anchor(anchor);
        match surface.layers.as_mut() {
            Some(layers) => {
                // The surface ticks at the rate the last tick chose; the background has its own.
                layers.background_pacer.set_anchor(anchor);
                layers.background_pacer.set_fps(fps);
                surface.pacer.set_fps(layers.tick_fps);
                surface.clock.set_interval(layers.background_pacer.interval());
            }
            None => {
                surface.pacer.set_fps(fps);
                surface.clock.set_interval(surface.pacer.interval());
            }
        }

        // Program switches (a surface whose image or video is shown keeps its program state).
        let show = match sp.program.as_ref().filter(|_| use_program) {
            Some(program) => resolve(programs, program.hash, surface.shown.as_ref()),
            None => Show::Keep,
        };
        match show {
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

        if !surface.frame(sp.paused).due(now) {
            return Ok(());
        }
        // Holding the previous wallpaper (it stands still), a frame without layers is only due
        // when one must be drawn.
        let hold_color = sp.media.as_ref().map_or(WALLPAPER_FALLBACK, |m| m.color);
        if surface.layers.is_none() {
            surface.stop_holding(hold_color);
        }
        // A video draws a frame only when the decoder delivered a new one.
        let fresh_video = surface.media.as_ref().is_some_and(|m| m.is_video() && m.serial() != surface.media_drawn);
        let stale_video = surface.media.as_ref().is_some_and(MediaShown::is_video) && !fresh_video;
        if stale_video && surface.layers.is_none() && !surface.needs_frame {
            surface.pacer.frame_done(now);
            return Ok(());
        }
        // Widgets advance once per tick, with the latest audio analysis.
        if !surface.widgets.is_empty() {
            surface.widgets.update(now, &audio.get());
        }
        // Images and videos are drawn at the monitor's resolution (sampling a picture is cheap,
        // and it stays sharp); programs at the internal render resolution.
        let scale = if surface.media.is_some() {
            1.0
        } else {
            effective_scale(plan.render_scale, max_render_height, surface.window.height)
        };

        // Image layers: follow the cursor and decide what this tick draws (often nothing).
        let mut render_background = true;
        let animated = surface.animated();
        let video = surface.media.as_ref().is_some_and(MediaShown::is_video);
        if let Some(layers) = surface.layers.as_mut() {
            // On the desktop canvas the layers lie on the canvas and follow the cursor over all
            // of its monitors.
            let (size, area) = match &sp.canvas {
                Some(c) => ([c.view.canvas[0] as f32, c.view.canvas[1] as f32], screen_area(&c.canvas.rect)),
                None => {
                    ([surface.window.width as f32, surface.window.height as f32], screen_area(&surface.window.screen))
                }
            };
            // Layers that cannot move do not need the cursor.
            let can_move = parallax::max_shift_px(&layers.plan.parallax, &layers.plan.layers, size) > 0.0;
            let target = if can_move {
                cursor().map_or_else(|| layers.motion.target(), |c| parallax::cursor_position(c, area))
            } else {
                layers.motion.target()
            };
            let moving = layers.motion.update(&layers.plan, target, size, now);
            let background_size = (scaled(surface.window.width, scale), scaled(surface.window.height, scale));
            // Within half a frame counts as due: the tick and the background pacers drift apart
            // by a little when the tick rate changes.
            let half = layers.background_pacer.interval() / 2;
            let (layer_fps, _) = gpu_guard::wallpaper_limits(gpu.software, layers.plan.fps, plan.max_render_height);
            // Widgets that stopped moving need one more frame without what they drew last.
            if surface.widgets.settled() {
                layers.dirty = true;
            }
            let tick = plan_tick(&TickInputs {
                needs_frame: surface.needs_frame || layers.dirty,
                needs_background: surface.needs_frame
                    || layers.background.as_ref().is_none_or(|t| (t.width, t.height) != background_size),
                animated,
                // A video's background is due with each new frame of the video.
                background_due: if video {
                    fresh_video
                } else {
                    layers.background_pacer.deadline().is_none_or(|d| now + half >= d)
                },
                moved: layers.motion.changed(&layers.plan, size),
                moving,
                background_fps: fps,
                layer_fps,
                can_move,
                overlay_animating: surface.widgets.animating(),
                overlay_listening: surface.widgets.listening(),
            });
            if tick.fps != layers.tick_fps {
                layers.tick_fps = tick.fps;
                surface.pacer.set_fps(tick.fps);
            }
            if !tick.composite {
                surface.pacer.frame_done(now);
                return Ok(());
            }
            render_background = tick.background;
            // The layers composite over the held background; it is only drawn anew when it must.
            if render_background {
                surface.stop_holding(hold_color);
            }
        }

        // Swap chain.
        if surface.swap.is_none() {
            if !surface.swap_retry.ready(now) {
                return Ok(());
            }
            match gpu.swap_chain(hwnd_from_isize(surface.window.hwnd), surface.window.width, surface.window.height) {
                Ok(swap) => {
                    tracing::debug!(key = ?surface.window.key, flip = swap.flip, "swap chain created");
                    if !swap.flip {
                        // The bitblt model draws into the window's redirection surface, which a
                        // child of the raised desktop (24H2) only gets as a layered window.
                        post_to_ui(msg::BITBLT, surface.window.hwnd as usize, 0);
                    }
                    surface.swap = Some(swap);
                }
                Err(GpuError::Failed(e)) => {
                    surface.swap_failed(now, &e);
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
                    surface.swap_failed(now, &e);
                    return Ok(());
                }
                Err(lost) => return Err(lost),
            }
        }

        // Frame latency: never queue more than one frame.
        let ready = surface.token || swap.ready();
        match frame_slot(surface.token, ready, surface.not_ready_since, now, STALLED_SWAP_CHAIN) {
            Slot::Render => {
                surface.token = true;
                surface.not_ready_since = None;
            }
            Slot::Skip { since } => {
                surface.not_ready_since = Some(since);
                // Drop this frame; the next one is scheduled normally.
                surface.pacer.frame_done(now);
                return Ok(());
            }
            Slot::Recreate => {
                tracing::warn!(key = ?surface.window.key, "swap chain stalled; recreating it");
                surface.drop_swap_chain();
                return Ok(());
            }
        }
        let Some((backbuffer, width, height)) =
            surface.swap.as_ref().and_then(|swap| swap.rtv().map(|rtv| (rtv.clone(), swap.width, swap.height)))
        else {
            return Ok(());
        };
        let started = Instant::now();
        let rgb = match plan.canvas() {
            Some(CanvasSource::Wallpaper { key, region }) if *key == surface.window.key => {
                canvas.as_mut().map(|c| (c, *region))
            }
            _ => None,
        };
        if surface.timer.is_none() && (surface.shown.is_some() || surface.media.is_some()) {
            surface.timer = GpuTimer::new(gpu).inspect_err(|e| tracing::debug!("no GPU timing: {e}")).ok();
        }
        let measurement = surface.timer.as_mut().and_then(|t| t.begin(gpu));
        let inputs = FrameInputs { now, local, audio };
        let shared =
            sp.program.as_ref().filter(|_| sp.canvas.is_some()).map(|p| clocks.entry(p.name.clone()).or_default());
        let target = (&backbuffer, width, height);
        let drawn = if surface.layers.is_some() {
            surface.draw_layered(gpu, sp, target, scale, rgb, &inputs, images, render_background, shared)
        } else {
            surface.draw(gpu, sp, target, scale, rgb, &inputs, shared)
        };
        let drawn = drawn.and_then(|()| match surface.draw_widgets(gpu, &backbuffer, lyrics, tiles) {
            Err(GpuError::Failed(e)) => {
                surface.widgets_failed(&e);
                Ok(())
            }
            other => other,
        });
        if let (Some(timer), Some(m)) = (surface.timer.as_mut(), measurement) {
            timer.end(gpu, m);
        }
        let result = drawn.and_then(|()| surface.swap.as_ref().map_or(Ok(()), SwapTarget::present));
        // The frame slot is used up whether or not the frame made it.
        surface.token = false;
        match result {
            Ok(()) => surface.swap_retry.succeeded(),
            Err(GpuError::Failed(e)) => {
                surface.swap_failed(now, &e);
                return Ok(());
            }
            Err(lost) => return Err(lost),
        }
        surface.needs_frame = false;
        surface.pacer.frame_done(now);
        if !surface.paused {
            surface.stats.record(now, started.elapsed());
        }
        if let Some(timer) = surface.timer.as_mut() {
            let stats = &mut surface.stats;
            timer.collect(gpu, |ms| stats.record_gpu(ms))?;
        }
        Ok(())
    }

    /// Renders the effect, or the wallpaper of a covered surface, into the RGB canvas.
    fn render_canvas(&mut self, now: Instant) -> Result<(), GpuError> {
        let Self { gpu, programs, plan, canvas, shader, audio, local, clocks, .. } = self;
        let (Some(gpu), Some(canvas)) = (gpu.as_ref(), canvas.as_mut()) else { return Ok(()) };
        let (program, params, fps, monitor_index, workspace, proxy) = match plan.canvas() {
            Some(CanvasSource::Effect { program, params, fps, workspace }) => {
                (program, **params, *fps, 0, *workspace, None)
            }
            Some(CanvasSource::Proxy(p)) => {
                (&p.program, p.params, p.fps, p.monitor_index, p.workspace, Some((p.surface, p.region, p.canvas)))
            }
            _ => return Ok(()),
        };
        // An effect is stretched over its area on the desktop: drawn with that aspect ratio, as
        // the whole of a desktop canvas of that size.
        let effect_frame = plan.rgb.as_ref().and_then(|r| r.frame.as_ref());
        let (effect_aspect, effect_view) =
            (crate::rgb_frame::effect_aspect(effect_frame), crate::rgb_frame::effect_view(effect_frame));
        let (fps, proxy_max) = gpu_guard::canvas_limits(gpu.software, fps, PROXY_MAX);
        let pacer = shader.pacer.get_or_insert_with(|| Pacer::new(fps));
        pacer.set_fps(fps);
        shader.clock.set_interval(pacer.interval());
        match resolve(programs, program.hash, shader.shown.as_ref()) {
            Show::Program(p) => {
                if shader.shown.as_ref().is_none_or(|s| s.hash != p.hash) || shader.showing_fallback {
                    if shader.shown.as_ref().is_some_and(|s| s.name != p.name) && !shader.continued {
                        shader.clock.restart();
                    }
                    shader.shown = Some(p);
                    shader.showing_fallback = false;
                    shader.needs_frame = true;
                }
            }
            Show::Fallback => {
                if !shader.showing_fallback {
                    shader.shown = None;
                    shader.showing_fallback = true;
                    shader.needs_frame = true;
                }
            }
            Show::Keep => {}
        }
        shader.continued = false;
        let frame = SurfaceFrame {
            showing: showing(shader.shown.as_ref(), shader.showing_fallback),
            paused: false,
            needs_frame: shader.needs_frame,
            has_swap_chain: true,
            swap_retry: None,
            deadline: pacer.deadline(),
            layered: false,
        };
        if !frame.due(now) {
            return Ok(());
        }
        let started = Instant::now();
        let target = &canvas.target;
        if let Some((surface, region, _)) = proxy {
            let (w, h) = proxy_size(surface, region, (CANVAS_WIDTH, CANVAS_HEIGHT), proxy_max);
            if shader.proxy_target.as_ref().is_none_or(|t| (t.width, t.height) != (w, h)) {
                shader.proxy_target = None;
                if !shader.proxy_retry.ready(now) {
                    // The canvas wakes up for the retry (see `wakeups`).
                    return Ok(());
                }
                match gpu.render_texture(w, h) {
                    Ok(t) => {
                        shader.proxy_target = Some(t);
                        shader.proxy_retry.succeeded();
                    }
                    Err(GpuError::Failed(e)) => {
                        let (delay, first) = shader.proxy_retry.failed(now);
                        if first {
                            tracing::warn!(
                                "cannot create the target for the LEDs' wallpaper ({e}); retrying in {delay:?}"
                            );
                        } else {
                            tracing::debug!(
                                "cannot create the target for the LEDs' wallpaper ({e}); retrying in {delay:?}"
                            );
                        }
                        return Ok(());
                    }
                    Err(lost) => return Err(lost),
                }
            }
        }
        let result = match shader.shown.clone() {
            Some(p) => {
                if shader.timer.is_none() {
                    shader.timer = GpuTimer::new(gpu).ok();
                }
                let measurement = shader.timer.as_mut().and_then(|t| t.begin(gpu));
                let inputs = FrameInputs { now, local, audio };
                let drawn = match proxy {
                    Some((_, region, placement)) => match &shader.proxy_target {
                        Some(t) => {
                            // On the desktop canvas the LEDs see the monitor's part of it, at the
                            // time the other monitors show.
                            let shared = placement.map(|_| clocks.entry(p.name.clone()).or_default());
                            let inputs_of = ShaderInputs {
                                params: &params,
                                monitor_index,
                                workspace,
                                screen: None,
                                canvas: placement.as_ref(),
                            };
                            let c = frame_constants(
                                ClockSource { own: &mut shader.clock, shared },
                                &p,
                                &inputs_of,
                                (t.width, t.height),
                                &inputs,
                            );
                            gpu.draw_program(&t.rtv, t.width, t.height, &p.ps, &p.textures, &c)
                                .and_then(|()| gpu.downsample(t, target, region))
                        }
                        None => Ok(()),
                    },
                    None => {
                        let inputs_of =
                            ShaderInputs { params: &params, monitor_index, workspace, screen: None, canvas: None };
                        let mut c = frame_constants(
                            ClockSource { own: &mut shader.clock, shared: None },
                            &p,
                            &inputs_of,
                            (target.width, target.height),
                            &inputs,
                        );
                        c.aspect = effect_aspect;
                        c.set_canvas(effect_view.as_ref());
                        gpu.draw_program(&target.rtv, target.width, target.height, &p.ps, &p.textures, &c)
                    }
                };
                if let (Some(timer), Some(m)) = (shader.timer.as_mut(), measurement) {
                    timer.end(gpu, m);
                }
                drawn
            }
            None if shader.showing_fallback => {
                gpu.clear(&target.rtv, EFFECT_FALLBACK);
                Ok(())
            }
            // Still preparing the first program.
            None => return Ok(()),
        };
        // Rescheduled even after a failure, so a broken shader cannot keep the thread busy.
        shader.needs_frame = false;
        pacer.frame_done(now);
        match result {
            Ok(()) => {
                canvas.readback.copy_from(gpu, &target.texture);
                shader.stats.record(now, started.elapsed());
                shader.draw_failed = false;
            }
            Err(GpuError::Failed(e)) => {
                if shader.draw_failed {
                    tracing::debug!("cannot draw the RGB canvas: {e}");
                } else {
                    tracing::warn!("cannot draw the RGB canvas: {e}");
                }
                shader.draw_failed = true;
            }
            Err(lost) => return Err(lost),
        }
        if let Some(timer) = shader.timer.as_mut() {
            let stats = &mut shader.stats;
            timer.collect(gpu, |ms| stats.record_gpu(ms))?;
        }
        Ok(())
    }

    /// Reads the canvas (or the screen capture) and feeds the devices.
    fn update_devices(&mut self, now: Instant) -> Result<(), GpuError> {
        let Some(r) = self.plan.rgb.as_ref() else { return Ok(()) };
        let Some(source) = r.canvas.as_ref() else { return Ok(()) };
        let flash = r.flash;
        let fps = r.fps;
        // Whether the canvas can change: a shader, a wallpaper that is rendering, a live
        // capture, or a flash.
        let flashing = flash.is_some_and(|f| now.saturating_duration_since(f.started) < crate::canvas::FLASH_DURATION);
        let (dynamic, aspect) = match source {
            CanvasSource::Effect { .. } => (true, CANVAS_WIDTH as f32 / CANVAS_HEIGHT as f32),
            CanvasSource::Proxy(p) => {
                let (w, h) = (p.surface[0] as f32 * p.region[2], p.surface[1] as f32 * p.region[3]);
                (true, w / h.max(1.0))
            }
            CanvasSource::Wallpaper { key, region } => {
                let surface = self.surfaces.iter().find(|s| &s.window.key == key);
                let rendering = self.plan.surfaces.iter().any(|s| &s.key == key && !s.paused);
                let aspect = surface.map_or(16.0 / 9.0, |s| {
                    (s.window.width as f32 * region[2]) / (s.window.height as f32 * region[3]).max(1.0)
                });
                (rendering, aspect)
            }
            CanvasSource::Screen { rect, .. } => (
                self.capture.as_ref().is_some_and(ScreenCapture::live),
                rect.width as f32 / (rect.height as f32).max(1.0),
            ),
        };
        let screen = matches!(source, CanvasSource::Screen { .. });
        let Some(rgb) = self.rgb.as_mut() else { return Ok(()) };
        if rgb.suspended {
            return Ok(());
        }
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
        if screen {
            if let Some(image) = self.capture.as_mut().and_then(ScreenCapture::take_image) {
                rgb.image = image;
            }
        } else if let (Some(gpu), Some(canvas)) = (&self.gpu, self.canvas.as_mut()) {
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

    fn wakeups(&self, now: Instant) -> Wakeups {
        let device = match &self.gpu {
            Some(_) => DeviceState::Ready,
            None if self.plan.needs_gpu() && self.guard.disabled().is_none() => DeviceState::Missing(self.gpu_retry),
            None => DeviceState::Missing(None),
        };
        let surfaces = self
            .surfaces
            .iter()
            .filter_map(|s| {
                let plan = self.plan.surfaces.iter().find(|p| p.key == s.window.key)?;
                Some(s.frame(plan.paused))
            })
            .collect();
        let canvas = match (&self.shader.pacer, &self.canvas) {
            (Some(pacer), Some(_)) => {
                let frame = SurfaceFrame {
                    showing: showing(self.shader.shown.as_ref(), self.shader.showing_fallback),
                    paused: false,
                    needs_frame: self.shader.needs_frame,
                    has_swap_chain: true,
                    swap_retry: None,
                    deadline: pacer.deadline(),
                    layered: false,
                };
                // A proxy target that could not be created waits for its retry.
                let retry = matches!(self.plan.canvas(), Some(CanvasSource::Proxy(_)))
                    .then(|| self.shader.proxy_retry.next())
                    .flatten();
                frame.next_due(now).map(|t| Some(retry.map_or(t, |r| r.max(t))))
            }
            _ => None,
        };
        let probes = self
            .programs
            .values()
            .filter_map(|e| match &e.state {
                ProgramState::Probing { next_check, .. } => Some(*next_check),
                _ => None,
            })
            .chain(self.guard.trial_ends(self.trial_run().as_slice()))
            .min();
        // Videos that cannot be played are opened again later.
        let videos = self
            .video_retry
            .iter()
            .filter(|(key, _)| self.videos.get(*key).is_some_and(VideoPlayer::failed))
            .filter_map(|(_, r)| r.next());
        let canvas_retry = (self.canvas.is_none()).then(|| self.canvas_retry.next()).flatten();
        let retry = videos.chain(canvas_retry).min();
        let lookout = self.gpu.as_ref().filter(|g| g.software).and_then(|_| self.recheck.next());
        let guard = [self.guard.lockout_ends(), lookout].into_iter().flatten().min();
        let devices = match (&self.rgb, self.plan.canvas()) {
            (Some(rgb), Some(_)) if !rgb.suspended => Some(rgb.pacer.deadline()),
            _ => None,
        };
        Wakeups {
            device,
            surfaces,
            canvas,
            probes,
            retry,
            guard,
            capture: self.capture.as_ref().and_then(|c| c.next_due(now)).map(Some),
            devices,
        }
    }

    /// Sleeps until the next deadline or a command (never longer than needed, never spinning).
    fn wait(&self) {
        let now = Instant::now();
        let deadline = next_deadline(&self.wakeups(now), now);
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
                    .or_else(|| s.layers.as_ref().and_then(|l| l.background.as_ref()))
                    .map(|t| (t.width, t.height))
                    .or_else(|| s.swap.as_ref().map(|t| (t.width, t.height)))
                    .unwrap_or((s.window.width, s.window.height));
                let layer_errors = s
                    .layers
                    .as_ref()
                    .map(|l| {
                        l.plan
                            .images()
                            .enumerate()
                            .filter_map(|(i, key)| match self.images.get(&key) {
                                Some(LayerImage::Failed(e)) => Some(format!("layers[{i}]: {e}")),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let plan = self.plan.surfaces.iter().find(|p| p.key == s.window.key);
                SurfaceTelemetry {
                    key: s.window.key.clone(),
                    width,
                    height,
                    fps: s.stats.fps,
                    frame_ms: s.stats.frame_ms,
                    gpu_ms: s.stats.gpu_ms,
                    frames: s.stats.frames,
                    layer_errors,
                    widgets: s.widgets.telemetry(),
                    media: plan.and_then(|p| self.media_telemetry(s, p)),
                }
            })
            .collect();
        let gpu = GpuTelemetry {
            adapter: self.gpu.as_ref().map(|g| g.adapter.clone()),
            software: self.gpu.as_ref().is_some_and(|g| g.software),
            active: self.gpu.is_some(),
            error: self.gpu_error.clone(),
            device_losses: self.device_losses,
            disabled: self.guard.disabled().map(str::to_owned),
            quarantined: self.quarantined.values().cloned().collect(),
            suspects: self.suspects.values().cloned().collect(),
        };
        let canvas = (self.shader.pacer.is_some() && self.canvas.is_some())
            .then_some(CanvasTelemetry { fps: self.shader.stats.fps, gpu_ms: self.shader.stats.gpu_ms });
        let capture = self.capture.as_ref().map(ScreenCapture::telemetry);
        let (rgb_fps, devices, leds, canvas_image) = match self.rgb.as_mut() {
            Some(rgb) => (
                if rgb.off { 0.0 } else { rgb.stats.fps },
                rgb.manager.devices(),
                rgb_ext::led_positions(&mut rgb.manager),
                (!rgb.off).then(|| rgb.image.clone()),
            ),
            None => (0.0, Vec::new(), Vec::new(), None),
        };
        self.telemetry.update(|t| {
            t.gpu = gpu;
            t.surfaces = surfaces;
            t.rgb_fps = rgb_fps;
            t.canvas = canvas;
            t.capture = capture;
            t.devices = devices;
            t.leds = leds;
            t.canvas_image = canvas_image;
        });
    }

    /// The state of a surface's image or video for the status.
    fn media_telemetry(&self, s: &Surface, plan: &SurfacePlan) -> Option<MediaTelemetry> {
        let m = plan.media.as_ref()?;
        let (error, info) = match m.kind {
            MediaKind::Image => match self.images.get(&m.key) {
                Some(LayerImage::Failed(e)) => (Some(e.clone()), None),
                _ => (None, None),
            },
            MediaKind::Video => {
                let player = self.videos.get(&m.key);
                (player.and_then(VideoPlayer::error), player.and_then(VideoPlayer::info))
            }
        };
        let can_draw = self.gpu.as_ref().is_some_and(Gpu::can_draw_media);
        let error = error.or_else(|| {
            let unable = self.gpu.as_ref().is_some_and(|g| !g.can_draw_media());
            unable.then(|| "this GPU cannot draw image or video backgrounds (see the log)".to_owned())
        });
        let (state, size) = match &s.media {
            Some(MediaShown::Picture { size, video: true, live: true, .. }) => {
                (if plan.paused { "paused" } else { "playing" }, Some(*size))
            }
            // A video that broke holds its last frame while it is opened again.
            Some(MediaShown::Picture { size, video: true, .. }) => {
                (if error.is_some() { "failed" } else { "loading" }, Some(*size))
            }
            Some(MediaShown::Picture { size, .. }) => ("shown", Some(*size)),
            _ if error.is_some() || !can_draw => ("failed", None),
            _ => ("loading", None),
        };
        Some(MediaTelemetry {
            state,
            size: size.or_else(|| info.map(|i| [i.width, i.height])),
            fps: info.map(|i| i.fps),
            decoder: info.map(|i| if i.hardware { "hardware" } else { "software" }),
            error,
        })
    }

    fn shutdown(&mut self) {
        tracing::debug!("render thread stopping");
        self.capture = None;
        if let Some(rgb) = self.rgb.take() {
            rgb_ext::shutdown(rgb.manager);
        }
        // Managers switched off earlier finish turning their LEDs off before the process ends.
        let deadline = Instant::now() + RGB_RETIRE_TIMEOUT;
        for handle in self.retiring_rgb.drain(..) {
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() && handle.join().is_err() {
                tracing::error!("an RGB shutdown thread panicked");
            }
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
            t.canvas = None;
            t.capture = None;
        });
    }
}

fn scaled(size: u32, scale: f32) -> u32 {
    ((size as f32 * scale).round() as u32).clamp(1, size.max(1))
}

/// The cursor position in screen coordinates (physical pixels; the process is per-monitor DPI
/// aware), `None` while it cannot be read (e.g. on the secure desktop).
fn cursor() -> Option<[f64; 2]> {
    let mut pt = POINT::default();
    // SAFETY: `pt` outlives the call.
    unsafe { GetCursorPos(&raw mut pt) }.ok()?;
    Some([f64::from(pt.x), f64::from(pt.y)])
}

/// A screen rectangle as `[x, y, width, height]`.
fn screen_area(r: &Rect) -> [f64; 4] {
    [f64::from(r.x), f64::from(r.y), f64::from(r.width), f64::from(r.height)]
}

/// The cursor position relative to `screen`, normalized (may lie outside 0..1).
fn mouse_in(screen: &Rect) -> [f32; 2] {
    let Some(c) = cursor().filter(|_| !screen.is_empty()) else { return [0.0; 2] };
    let a = screen_area(screen);
    [((c[0] - a[0]) / a[2]) as f32, ((c[1] - a[1]) / a[3]) as f32]
}

/// The clock of a shader instance and, on the desktop canvas, the time base it shares.
struct ClockSource<'a> {
    own: &'a mut ShaderClock,
    shared: Option<&'a mut SharedClock>,
}

/// What a shader instance shows: its parameters and where.
struct ShaderInputs<'a> {
    params: &'a PackedParams,
    monitor_index: u32,
    workspace: WorkspaceInputs,
    /// The surface in screen coordinates (for the `mouse` input; `None` for the RGB canvas).
    screen: Option<&'a Rect>,
    /// The surface's part of the desktop canvas (`None`: its own canvas).
    canvas: Option<&'a CanvasPlacement>,
}

impl<'a> ShaderInputs<'a> {
    fn of(plan: &'a SurfacePlan, screen: Option<&'a Rect>) -> Self {
        Self {
            params: &plan.params,
            monitor_index: plan.monitor_index,
            workspace: plan.workspace,
            screen,
            canvas: plan.canvas.as_ref(),
        }
    }
}

/// Builds the constant buffer of one frame (advancing the shader clock).
fn frame_constants(
    clock: ClockSource<'_>,
    program: &GpuProgram,
    shader: &ShaderInputs<'_>,
    (width, height): (u32, u32),
    inputs: &FrameInputs<'_>,
) -> FrameConstants {
    let tick = match clock.shared {
        Some(shared) => clock.own.tick_shared(inputs.now, shared),
        None => clock.own.tick(inputs.now),
    };
    let workspace = shader.workspace;
    let mut c = FrameConstants {
        time: tick.time,
        delta: tick.delta,
        frame: tick.frame,
        resolution: [width as f32, height as f32],
        monitor_index: shader.monitor_index,
        aspect: width as f32 / height.max(1) as f32,
        workspace_index: workspace.index,
        workspace_count: workspace.count,
        workspace_changed: workspace.seconds_since_change(inputs.now),
        local_time: inputs.local.seconds(),
        date: inputs.local.date(),
        params: *shader.params,
        ..FrameConstants::default()
    };
    c.set_canvas(shader.canvas.map(|p| &p.view));
    if program.mouse
        && let Some(screen) = shader.screen
    {
        c.mouse = mouse_in(screen);
    }
    if program.audio {
        let a = inputs.audio.get();
        c.audio_level = a.level;
        c.audio_bass = a.bass;
        c.audio_mid = a.mid;
        c.audio_treble = a.treble;
        c.audio_bands = a.packed_bands();
    }
    c
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::win::bench::temp_cache;

    const COLOR: [f32; 4] = [0.1, 0.2, 0.3, 1.0];

    fn fill(choice: &MediaChoice) -> Option<[f32; 4]> {
        match choice {
            MediaChoice::Show(MediaShown::Fill(c)) => Some(*c),
            _ => None,
        }
    }

    /// While a picture loads for the first time the fallback package does not flash up: the
    /// surface keeps what it shows (the previous wallpaper), or shows the background colour
    /// when it shows nothing yet. The fallback is for a picture that cannot be shown.
    #[test]
    fn the_fallback_only_shows_for_pictures_that_fail() {
        let pending = || MediaStatus::Pending;
        // First load, the previous wallpaper (or the fallback colour) is on the surface.
        assert!(matches!(choose_media(pending(), None, true, true, COLOR), MediaChoice::Keep));
        assert!(matches!(choose_media(pending(), None, false, true, COLOR), MediaChoice::Keep));
        // First load on a new surface: the colour, not the fallback package.
        assert_eq!(fill(&choose_media(pending(), None, true, false, COLOR)), Some(COLOR));
        // A replaced picture stays until the new one is ready.
        let shown = MediaShown::Fill([1.0; 4]);
        assert_eq!(fill(&choose_media(pending(), Some(&shown), true, true, COLOR)), Some([1.0; 4]));
        // Cannot be shown: the fallback package, or the colour without one.
        assert!(matches!(choose_media(MediaStatus::Failed, None, true, true, COLOR), MediaChoice::Program));
        assert!(matches!(choose_media(MediaStatus::Failed, Some(&shown), true, true, COLOR), MediaChoice::Program));
        assert_eq!(fill(&choose_media(MediaStatus::Failed, None, false, true, COLOR)), Some(COLOR));
        // Ready: the picture.
        let ready = MediaStatus::Ready(MediaShown::Fill([0.5; 4]));
        assert_eq!(fill(&choose_media(ready, None, true, true, COLOR)), Some([0.5; 4]));
    }

    /// A video that cannot be played is opened again with a growing delay, counted from each
    /// failure; only the first failure of a series is a warning.
    #[test]
    fn broken_videos_are_retried_with_backoff() {
        let ms = Duration::from_millis;
        let t0 = Instant::now();
        let mut r = VideoRetry::new();
        assert_eq!(r.step(false, false, t0), VideoStep::Wait, "loading: nothing to do");
        assert_eq!(r.next(), None);
        assert_eq!(r.step(true, false, t0), VideoStep::Failed { delay: VIDEO_RETRY, first: true });
        assert_eq!(r.next(), Some(t0 + VIDEO_RETRY));
        assert_eq!(r.step(true, false, t0 + VIDEO_RETRY - ms(1)), VideoStep::Wait);
        let t1 = t0 + VIDEO_RETRY;
        assert_eq!(r.step(true, false, t1), VideoStep::Reopen);
        assert_eq!(r.next(), None, "no wake-up while the new player loads");
        // The new player loads, then fails: the next attempt waits twice as long, quietly.
        assert_eq!(r.step(false, false, t1 + ms(1)), VideoStep::Wait);
        let t2 = t1 + ms(300);
        assert_eq!(r.step(true, false, t2), VideoStep::Failed { delay: VIDEO_RETRY * 2, first: false });
        assert_eq!(r.next(), Some(t2 + VIDEO_RETRY * 2));
        // The delay is capped.
        let mut now = t2;
        for _ in 0..20 {
            now = r.next().unwrap();
            assert_eq!(r.step(true, false, now), VideoStep::Reopen);
            assert!(matches!(r.step(true, false, now), VideoStep::Failed { first: false, .. }));
        }
        assert_eq!(r.next(), Some(now + VIDEO_RETRY_MAX));
    }

    /// P11v2-N1: a video that opens, plays a few seconds and breaks again at the same place is
    /// not opened again every few seconds: the delays keep growing, and only the first break
    /// is a warning. Only after it played for [`VIDEO_STABLE`] does a later break start anew.
    #[test]
    fn a_video_that_breaks_again_after_playing_backs_off() {
        let s = Duration::from_secs;
        let mut r = VideoRetry::new();
        let mut now = Instant::now();
        // It plays for 5 s, then breaks: the first failure of the series.
        assert_eq!(r.step(false, true, now), VideoStep::Wait);
        now += s(5);
        assert_eq!(r.step(true, false, now), VideoStep::Failed { delay: VIDEO_RETRY, first: true });
        let mut delays = Vec::new();
        for _ in 0..8 {
            now = r.next().unwrap();
            assert_eq!(r.step(true, false, now), VideoStep::Reopen);
            // Opened again, it plays for 5 s and breaks at the same place.
            now += s(1);
            assert_eq!(r.step(false, true, now), VideoStep::Wait);
            now += s(5);
            match r.step(true, false, now) {
                VideoStep::Failed { delay, first: false } => delays.push(delay.as_secs()),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(delays, [4, 8, 16, 32, 64, 128, 256, 300], "counted from each break");
        // Once it plays for a minute, the series ends: a later break waits 2 s and is reported.
        now = r.next().unwrap();
        assert_eq!(r.step(true, false, now), VideoStep::Reopen);
        now += s(1);
        assert_eq!(r.step(false, true, now), VideoStep::Wait);
        assert_eq!(r.step(false, true, now + VIDEO_STABLE - s(1)), VideoStep::Wait);
        now += VIDEO_STABLE;
        assert_eq!(r.step(false, true, now), VideoStep::Stable);
        assert_eq!(r.step(false, true, now + s(1)), VideoStep::Wait, "once");
        now += s(10);
        assert_eq!(r.step(true, false, now), VideoStep::Failed { delay: VIDEO_RETRY, first: true });
    }

    /// A renderer on WARP without a window, its control channel (notifications to the service)
    /// and the surface plan of a video background `path` without a fallback.
    fn renderer_with_video(
        path: &std::path::Path,
    ) -> (Renderer, Receiver<ControlEvent>, SurfacePlan, std::path::PathBuf) {
        let (_tx, rx) = crossbeam_channel::unbounded();
        let (jobs, _jobs_rx) = crossbeam_channel::unbounded();
        let (control, control_rx) = crossbeam_channel::unbounded();
        let mut renderer = Renderer::new(
            rx,
            Arc::new(Event::new().unwrap()),
            WaitableTimer::new().unwrap(),
            jobs,
            control,
            SharedTelemetry::default(),
            SharedAudio::default(),
            TileHits::default(),
        );
        let (cache, dir) = temp_cache("render-video-retry");
        renderer.gpu = Some(Gpu::warp(&cache).unwrap());
        let media = MediaPlan {
            kind: MediaKind::Video,
            key: (path.to_path_buf(), None),
            fit: tessera_config::fx::MediaFit::default(),
            color: COLOR,
        };
        let plan = SurfacePlan {
            key: SurfaceKey::Monitor("m".into()),
            monitor_index: 0,
            program: None,
            media: Some(Arc::new(media)),
            layers: None,
            params: [[0.0; 4]; crate::package::manifest::MAX_PARAMS],
            fps: 30,
            paused: false,
            rgb_sample: false,
            workspace: WorkspaceInputs::default(),
            widgets: Vec::new(),
            widget_fps: 30,
            widget_audio: false,
            canvas: None,
        };
        renderer.plan.surfaces = vec![plan.clone()];
        (renderer, control_rx, plan, dir)
    }

    /// P11v2-M1 and N1, through `update_media`: a video that cannot be opened (a missing file;
    /// the check runs on the decoder thread) is opened again with growing delays, and the
    /// service hears about it once, not with every attempt.
    #[test]
    fn a_missing_video_is_retried_quietly() {
        let path = std::env::temp_dir().join(format!("tessera-fx-{}-missing.mp4", std::process::id()));
        let (mut renderer, control, plan, dir) = renderer_with_video(&path);
        let key = plan.media.as_ref().map(|m| m.key.clone()).unwrap();
        let failed = |r: &Renderer| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !r.videos.get(&key).is_some_and(VideoPlayer::failed) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(r.videos.get(&key).is_some_and(VideoPlayer::failed), "the player did not fail");
        };
        let mut now = Instant::now();
        let t = Instant::now();
        renderer.update_media(now).unwrap();
        assert!(t.elapsed() < Duration::from_millis(200), "update_media blocked for {:?}", t.elapsed());
        let mut delays = Vec::new();
        for _ in 0..5 {
            failed(&renderer);
            renderer.update_media(now).unwrap();
            let next = renderer.video_retry.get(&key).and_then(VideoRetry::next).unwrap();
            delays.push((next - now).as_secs());
            now = next;
            // The attempt: a new player.
            renderer.update_media(now).unwrap();
        }
        assert_eq!(delays, [2, 4, 8, 16, 32]);
        let notices: Vec<String> = control
            .try_iter()
            .filter_map(|e| match e {
                ControlEvent::Input(Input::Media(n)) => Some(n.error),
                _ => None,
            })
            .collect();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(notices[0].ends_with("does not exist"), "{notices:?}");
        drop(renderer);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// P11v2-N2: while a picture loads for the first time the surface holds what it shows (the
    /// previous wallpaper) as a still picture: no frames of the previous program with the inputs
    /// of the new scene. When a frame must be drawn meanwhile (a new size), it shows the colour.
    #[test]
    fn a_held_wallpaper_stands_still_while_the_picture_loads() {
        let window = SurfaceWindow {
            key: SurfaceKey::Monitor("m".into()),
            hwnd: 0,
            width: 4,
            height: 4,
            screen: Rect::new(0, 0, 4, 4),
        };
        let mut surface = Surface::new(window);
        surface.showing_fallback = true;
        surface.needs_frame = false;
        let now = Instant::now();
        surface.pacer.frame_done(now);
        assert_eq!(surface.showing(), Showing::Fallback);
        surface.holding = true;
        assert_eq!(surface.showing(), Showing::Still, "held: no animation");
        assert!(!surface.animated());
        assert!(!surface.frame(false).due(now + Duration::from_secs(5)), "no frames while held");
        // A frame is needed: the colour from now on, until the picture is ready.
        surface.needs_frame = true;
        assert!(surface.frame(false).due(now));
        surface.stop_holding(COLOR);
        assert!(!surface.holding);
        assert!(matches!(surface.media, Some(MediaShown::Fill(c)) if c == COLOR));
        assert!(matches!(
            choose_media(MediaStatus::Pending, surface.media.as_ref(), false, true, [0.0; 4]),
            MediaChoice::Show(MediaShown::Fill(c)) if c == COLOR
        ));
        // Not holding: nothing changes.
        surface.media = None;
        surface.stop_holding([1.0; 4]);
        assert!(surface.media.is_none());
    }

    /// A video that broke holds its last frame like a still image: the surface is no longer
    /// animated, so the render thread does not wake at the video's rate for it.
    #[test]
    fn a_broken_video_stands_still() {
        let (cache, dir) = temp_cache("render-broken-video");
        let gpu = Gpu::warp(&cache).unwrap();
        let texture = gpu.render_texture(4, 4).unwrap();
        let window = SurfaceWindow {
            key: SurfaceKey::Monitor("m".into()),
            hwnd: 0,
            width: 4,
            height: 4,
            screen: Rect::new(0, 0, 4, 4),
        };
        let mut surface = Surface::new(window);
        let picture =
            |live| MediaShown::Picture { srv: texture.srv.clone(), size: [4, 4], video: true, serial: 3, live };
        surface.media = Some(picture(true));
        assert_eq!(surface.showing(), Showing::Program, "a playing video is animated");
        surface.media = Some(picture(false));
        assert_eq!(surface.showing(), Showing::Still, "a broken video stands still");
        assert!(!surface.animated());
        assert!(picture(false).same(&picture(true)), "holding the frame needs no new frame");
        drop(surface);
        let _ = std::fs::remove_dir_all(dir);
    }
}

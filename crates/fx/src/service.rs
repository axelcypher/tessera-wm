//! The FX service state machine.
//!
//! [`Service`] owns everything that is not a GPU or window handle: the configuration, the
//! package registries, runtime overrides (`tesserac fx wallpaper/effect/pause`), the monitor
//! list, pause inputs, the daemon snapshot and the latest errors. It consumes [`Input`]s and
//! IPC requests and produces [`Outputs`]: a new [`RenderPlan`] for the render thread, a new
//! [`WindowConfig`] for the UI thread, whether audio capture and the lyrics source should run,
//! which package files to watch for hot reload, and notifications for subscribers. Outputs are only emitted when
//! they change.
//!
//! Nothing here touches Windows, which keeps the complete service behaviour testable.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tessera_config::bar::MonitorFacts;
use tessera_config::desktop_space::{DesktopCanvas, DesktopRect};
use tessera_config::fx::{
    MAX_SCENE_LAYERS, MediaBackground, ParamValue, RgbSource, WallpaperLayer, WallpaperScene, WallpaperSpan,
};
use tessera_config::rgb_layout::CanvasFrame;
use tessera_config::widget::WallpaperWidget;
use tessera_config::{Config, RgbConfig, WallpaperConfig};
use tessera_core::{MonitorInfo, Rect, StateSnapshot};
use tessera_ipc::{FxRequest, Notification, Response};

use crate::audio::{AudioFrame, AudioStatus};
use crate::homelab::{HomelabRun, homelab_run};
use crate::lyrics::{LyricsRun, lyrics_run};
use crate::monitors::{
    OrderedMonitor, bounding_box, covered_by_workspace, focused_workspace_index, order_monitors, region_in,
    workspace_switched,
};
use crate::offload::{FileVersions, PackageScan, PackageScanner, scan_packages};
use crate::package::params::{self, PackedParams};
use crate::package::{PackageKind, Program, Registry};
use crate::pause::{MonitorInputs, PauseDecision, PauseInputs, PausePolicy, PauseReason, SystemState, decide};
use crate::plan::{
    CanvasPlacement, CanvasSource, DesktopState, FULL_REGION, FlashPlan, GpuNotice, LayerPlan, MediaNotice, MediaPlan,
    ProxyPlan, RenderPlan, RgbPlan, ShaderStatus, SurfaceKey, SurfacePlan, SystemUpdate, Telemetry, WindowConfig,
    WorkspaceInputs,
};
use crate::playlist::{self, LocalClock, LocalTime, SystemClock};
use crate::rgb_frame::{self, Shows};
use crate::widgets::WidgetPlan;

/// Shortest wait for the next schedule change (guards against a clock that reports a change
/// as due right away, e.g. around daylight saving changes).
const MIN_SCHEDULE_WAKE: Duration = Duration::from_millis(500);
/// Woken this long after a schedule change, so the local clock has surely passed it.
const SCHEDULE_MARGIN: Duration = Duration::from_millis(50);

/// Parameter override layers: `(configuration key for warnings, values)`, lowest precedence
/// first.
type Layers<'a> = Vec<(String, &'a BTreeMap<String, ParamValue>)>;

/// Returns the package search directories for a kind (injected so tests can use temporary
/// directories).
pub use crate::offload::SearchFn;

/// The standard search directories.
#[must_use]
pub fn standard_search() -> SearchFn {
    Arc::new(crate::package::registry::search_dirs)
}

/// An update from the window manager daemon subscription.
#[derive(Debug, Clone, PartialEq)]
pub enum DaemonUpdate {
    /// A state snapshot; `event` is the reason (`state` for the initial snapshot, `workspace`,
    /// `focus`, `monitors`, ...).
    State {
        /// Why the snapshot was sent.
        event: String,
        /// The window manager state.
        state: Box<StateSnapshot>,
    },
    /// The connection was lost.
    Disconnected,
}

/// Inputs of the state machine (besides IPC requests).
#[derive(Debug)]
pub enum Input {
    /// The monitors changed (from the UI thread).
    Monitors(Vec<MonitorInfo>),
    /// Fullscreen / coverage observations changed.
    Desktop(DesktopState),
    /// Power, lock, display or suspend state changed.
    System(SystemUpdate),
    /// Daemon subscription update.
    Daemon(DaemonUpdate),
    /// The render thread prepared a program.
    Shader(ShaderStatus),
    /// An image or video background cannot be shown (from the render thread).
    Media(MediaNotice),
    /// The audio capture state changed.
    Audio(AudioStatus),
    /// Files of an active package changed (hot reload).
    PackagesChanged,
    /// The package directories were scanned (on the scanner thread, see
    /// [`Service::work_in_background`]).
    Packages(Box<PackageScan>),
    /// An image or video file of the configuration changed (its version, see
    /// [`FileVersions`]).
    FilesChanged,
    /// The configuration was reloaded (or failed to load).
    Config(Result<Box<Config>, String>),
    /// GPU state reported by the render thread.
    Gpu(GpuNotice),
    /// Time passed (the schedule's next change is due) or the system clock was changed.
    Tick,
}

/// What changed as the result of an input or request.
#[derive(Debug, Default)]
pub struct Outputs {
    /// New render plan.
    pub plan: Option<RenderPlan>,
    /// New window configuration.
    pub windows: Option<WindowConfig>,
    /// Audio capture on/off.
    pub audio: Option<bool>,
    /// The output device to capture (`[wallpaper] audio_device`, trimmed; empty = the default
    /// one).
    pub audio_device: Option<String>,
    /// How the lyrics source runs (`Some(None)`: it stops; see [`crate::lyrics::lyrics_run`]).
    pub lyrics: Option<Option<LyricsRun>>,
    /// How the source of the status tiles runs (`Some(None)`: it stops; see
    /// [`crate::homelab::homelab_run`]).
    pub homelab: Option<Option<HomelabRun>>,
    /// Package search directories to watch for hot reload (recursively; directories that do
    /// not exist yet are watched for their creation).
    pub watch: Option<Vec<PathBuf>>,
    /// Notifications for subscribers.
    pub notifications: Vec<Notification>,
    /// "Retry now" for the RGB device of this name (`Some(None)`: every device with a problem).
    pub rgb_retry: Option<Option<String>>,
}

/// Live values from other threads used for the status.
#[derive(Debug, Clone, Default)]
pub struct RuntimeInfo {
    /// Render thread telemetry.
    pub telemetry: Telemetry,
    /// Latest audio analysis.
    pub audio: AudioFrame,
}

/// Runtime overrides; not persisted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Overrides {
    all: Option<String>,
    monitors: BTreeMap<usize, String>,
    effect: Option<String>,
    paused: bool,
}

/// What was last emitted, to emit only changes.
#[derive(Debug, Default)]
struct Emitted {
    plan: Option<RenderPlan>,
    windows: Option<WindowConfig>,
    audio: Option<bool>,
    audio_device: Option<String>,
    lyrics: Option<Option<LyricsRun>>,
    homelab: Option<Option<HomelabRun>>,
    watch: Option<Vec<PathBuf>>,
    wallpapers: Option<Vec<(usize, String)>>,
    effect: Option<Option<String>>,
    pause: Option<Vec<(usize, Option<PauseReason>)>>,
}

/// One wallpaper surface as decided by the service.
#[derive(Debug, Clone)]
struct Assignment {
    index: usize,
    key: SurfaceKey,
    monitor: Option<OrderedMonitor>,
    /// The program (see [`SurfacePlan::program`]).
    program: Option<Arc<Program>>,
    /// The image or video background of a scene.
    media: Option<Arc<MediaPlan>>,
    /// The image layers of a scene.
    layers: Option<Arc<LayerPlan>>,
    params: PackedParams,
    warnings: Vec<String>,
    fps: u32,
    pause: Option<PauseReason>,
    /// The `[[wallpaper.schedule]]` entry that chose the wallpaper.
    schedule: Option<usize>,
    workspace: WorkspaceInputs,
    /// Size of the surface in pixels.
    size: [u32; 2],
    /// The widgets drawn over the wallpaper.
    widgets: Vec<WidgetPlan>,
    /// The surface's part of the desktop canvas.
    canvas: Option<CanvasPlacement>,
    /// The chosen wallpaper or scene name.
    name: String,
}

impl Assignment {
    /// The name in notifications: the rendered package, or the scene of an image or video.
    fn shown_name(&self) -> String {
        match (&self.program, &self.media) {
            (Some(p), None) => p.name.clone(),
            _ => self.name.clone(),
        }
    }
}

/// Whether a surface shows a program that reads the audio inputs (an image or video background
/// does not; its fallback package only runs when it fails).
fn shows_audio_program(s: &SurfacePlan) -> bool {
    s.media.is_none() && s.program.as_ref().is_some_and(|p| p.audio)
}

/// Where a monitor's wallpaper comes from (highest precedence first).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    name: String,
    schedule: Option<usize>,
}

/// The state machine. See the module documentation.
pub struct Service {
    wallpaper: WallpaperConfig,
    /// `wallpaper.widgets`, shared with the render plans.
    widgets: Vec<Arc<WallpaperWidget>>,
    rgb: Arc<RgbConfig>,
    config_path: PathBuf,
    config_error: Option<String>,
    search: SearchFn,
    wallpapers: Registry,
    effects: Registry,
    /// The program of every package found by the last scan.
    scanned: HashMap<(PackageKind, String), Arc<Program>>,
    /// The programs in use (kept while they do not change, so plans stay equal).
    programs: HashMap<(PackageKind, String), Arc<Program>>,
    /// Scans the packages on a helper thread (`None`: on the caller).
    scanner: Option<PackageScanner>,
    /// Whether a scan was applied (until then no plan is emitted: it would name packages that
    /// are not known yet).
    scanned_once: bool,
    /// The number of the last scan applied ([`PackageScan::generation`]).
    scan_generation: u64,
    /// The versions of image and video files (a replaced file is loaded again).
    versions: FileVersions,
    overrides: Overrides,
    raw_monitors: Vec<MonitorInfo>,
    monitors: Vec<OrderedMonitor>,
    daemon: Option<StateSnapshot>,
    desktop: DesktopState,
    system: SystemState,
    shader_errors: BTreeMap<(PackageKind, String), (u64, String)>,
    last_shader_error: Option<(PackageKind, String, String)>,
    audio_status: AudioStatus,
    flash: Option<FlashPlan>,
    watch_dirs: Vec<PathBuf>,
    emitted: Emitted,
    clock: Box<dyn LocalClock>,
    /// The local time of the current decision.
    local: LocalTime,
    /// When the shown workspace of each monitor (by id) last changed.
    switched: HashMap<String, Instant>,
    /// GPU work is disabled after repeated device losses (the reason).
    gpu_disabled: Option<String>,
    gpu_epoch: u64,
    /// When the schedule changes next (relative to the last decision).
    wake: Option<Duration>,
    /// Keys the machine policy locks ([`tessera_config::LoadedConfig::runtime_locked_keys`]):
    /// requests that would change them are refused (see [`settings_changed_by`]).
    locked_keys: Vec<String>,
}

/// The configuration keys an FX request changes at runtime, like
/// [`tessera_config::policy::settings_changed_by`] for window manager commands. A request is
/// refused while one of them is locked by the machine policy. The `match` is exhaustive: a new
/// request does not compile until it is classified.
#[must_use]
pub const fn settings_changed_by(request: &FxRequest) -> &'static [&'static str] {
    match request {
        // Which wallpaper a monitor shows: the default, the monitor entries and the schedule.
        FxRequest::SetWallpaper { .. } => &["wallpaper.default", "wallpaper.monitors", "wallpaper.schedule"],
        FxRequest::SetEffect { .. } => &["rgb.effect"],
        // Pausing switches the wallpapers off until `resume`; resuming changes no setting.
        FxRequest::SetPaused { paused: true } => &["wallpaper.enabled"],
        FxRequest::SetPaused { paused: false }
        | FxRequest::ListWallpapers
        | FxRequest::ListEffects
        | FxRequest::ListDevices
        | FxRequest::RgbRetry { .. }
        | FxRequest::RgbPreview
        | FxRequest::Status
        | FxRequest::Subscribe
        | FxRequest::Ping => &[],
    }
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("wallpaper", &self.wallpaper)
            .field("rgb", &self.rgb)
            .field("overrides", &self.overrides)
            .field("monitors", &self.monitors.len())
            .finish_non_exhaustive()
    }
}

fn notification(event: &str, data: Value) -> Notification {
    Notification { event: event.to_owned(), state: None, data: Some(data) }
}

/// The `ListDevices` answer: the status of every device and, once its LEDs are known, their
/// canvas positions in LED order (`leds`: `[x, y]`, 0–1 from the top-left corner of the
/// canvas, rounded to 4 decimals), which `tesserac fx devices --leds` draws as a preview.
fn devices_json(telemetry: &Telemetry) -> Value {
    let round = |v: f32| (f64::from(v) * 10_000.0).round() / 10_000.0;
    let list = telemetry
        .devices
        .iter()
        .map(|d| {
            let mut value = json!(d);
            let leds = telemetry.leds.iter().find(|l| l.name == d.name && l.backend == d.backend);
            if let (Some(leds), Some(object)) = (leds, value.as_object_mut()) {
                let positions: Vec<[f64; 2]> = leds.positions.iter().map(|p| [round(p[0]), round(p[1])]).collect();
                object.insert("leds".into(), json!(positions));
                object.insert("geometry".into(), json!(leds.geometry));
            }
            value
        })
        .collect();
    Value::Array(list)
}

/// An image or video background for the status: the file, how it fills the surface and what
/// the render thread reports about it.
fn media_json(m: &MediaPlan, t: Option<&crate::plan::MediaTelemetry>) -> Value {
    let kind = match m.kind {
        tessera_config::fx::MediaKind::Image => "image",
        tessera_config::fx::MediaKind::Video => "video",
    };
    json!({
        "kind": kind,
        "path": m.key.0.display().to_string(),
        "fit": m.fit.as_str(),
        "state": t.map(|t| t.state),
        "size": t.and_then(|t| t.size),
        "fps": t.and_then(|t| t.fps),
        "decoder": t.and_then(|t| t.decoder),
        "error": t.and_then(|t| t.error.clone()),
    })
}

/// A surface's place in the desktop canvas for the status: the canvas in virtual desktop
/// coordinates (`[x, y, width, height]`) and the surface in canvas pixels (`view`).
fn canvas_json(c: &CanvasPlacement) -> Value {
    let r = c.canvas.rect;
    json!({
        "rect": [r.x, r.y, r.width, r.height],
        "view": [c.view.offset[0], c.view.offset[1], c.view.size[0], c.view.size[1]],
    })
}

/// Bytes as lower-case hexadecimal text.
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

impl Service {
    /// Creates the service from the initial configuration (`config_error` is set if loading it
    /// failed and defaults are used).
    #[must_use]
    pub fn new(config: &Config, config_path: PathBuf, config_error: Option<String>, search: SearchFn) -> Self {
        let service = Self {
            wallpaper: config.wallpaper.clone(),
            widgets: config.wallpaper.widgets.iter().cloned().map(Arc::new).collect(),
            rgb: Arc::new(config.rgb.clone()),
            config_path,
            config_error,
            search,
            wallpapers: Registry::builtin_only(PackageKind::Wallpaper),
            effects: Registry::builtin_only(PackageKind::Effect),
            scanned: crate::offload::builtin_programs(),
            programs: HashMap::new(),
            scanner: None,
            scanned_once: false,
            scan_generation: 0,
            versions: FileVersions::direct(),
            overrides: Overrides::default(),
            raw_monitors: Vec::new(),
            monitors: Vec::new(),
            daemon: None,
            desktop: DesktopState::default(),
            system: SystemState::default(),
            shader_errors: BTreeMap::new(),
            last_shader_error: None,
            audio_status: AudioStatus::Stopped,
            flash: None,
            watch_dirs: Vec::new(),
            emitted: Emitted::default(),
            clock: Box::new(SystemClock),
            local: SystemClock.now(),
            switched: HashMap::new(),
            gpu_disabled: None,
            gpu_epoch: 0,
            wake: None,
            locked_keys: Vec::new(),
        };
        // The packages are scanned before the first decision: on the scanner thread with
        // `work_in_background`, otherwise on the first input.
        service
    }

    /// From now on the file system work of the service runs on helper threads, so that the
    /// controller never waits for a file or directory on a network drive that is away
    /// ([`crate::offload`]): package scans (with the watch for hot reload) and the versions of
    /// image and video files. Their results come back as inputs through `post`. Without a
    /// helper thread (it cannot be started) the work stays on the caller.
    pub fn work_in_background(&mut self, post: impl Fn(Input) + Send + Sync + 'static) {
        if self.scanner.is_some() {
            return;
        }
        let post = Arc::new(post);
        let (done, changed, files) = (Arc::clone(&post), Arc::clone(&post), post);
        match FileVersions::spawn(crate::offload::modified_time, move || files(Input::FilesChanged)) {
            Ok(v) => self.versions = v,
            Err(e) => tracing::warn!("cannot start the file version helper: {e}"),
        }
        let changed = move || changed(Input::PackagesChanged);
        match PackageScanner::spawn(
            Arc::clone(&self.search),
            move |scan| done(Input::Packages(Box::new(scan))),
            changed,
        ) {
            Ok(scanner) => {
                // The scanner watches the package directories itself.
                self.watch_dirs.clear();
                self.scanner = Some(scanner);
                self.rescan();
            }
            Err(e) => tracing::warn!("cannot start the package scanner: {e}"),
        }
    }

    /// Sets the keys the machine policy locks (requests that change them are refused).
    pub fn set_locked_keys(&mut self, keys: Vec<String>) {
        self.locked_keys = keys;
    }

    /// The keys the machine policy locks.
    #[must_use]
    pub fn locked_keys(&self) -> &[String] {
        &self.locked_keys
    }

    /// Replaces the local clock (tests use a controllable one).
    pub fn set_clock(&mut self, clock: Box<dyn LocalClock>) {
        self.local = clock.now();
        self.clock = clock;
    }

    /// How long until the wallpaper schedule changes next (`None` = it does not change by
    /// itself). The controller sends [`Input::Tick`] then.
    #[must_use]
    pub const fn next_wake(&self) -> Option<Duration> {
        self.wake
    }

    /// The outputs for the initial state (everything is "changed"). With the scanner nothing is
    /// emitted until its first scan arrived.
    pub fn start(&mut self) -> Outputs {
        self.ensure_scanned();
        self.emit(Vec::new())
    }

    /// Without the scanner thread the packages are scanned before the first decision, here.
    fn ensure_scanned(&mut self) {
        if !self.scanned_once && self.scanner.is_none() {
            self.rescan();
        }
    }

    /// For a request that names or lists packages (`fx wallpapers`, `fx effects`, `wallpaper
    /// set`, `effect set`) with the scanner thread: asks it for a scan and returns its number.
    /// The answer should wait until that scan arrived ([`Service::has_scan`]), so that a
    /// package installed just before is found; the controller waits a short while at most.
    pub fn scan_for(&mut self, request: &FxRequest) -> Option<u64> {
        let names_packages = matches!(
            request,
            FxRequest::ListWallpapers
                | FxRequest::ListEffects
                | FxRequest::SetWallpaper { .. }
                | FxRequest::SetEffect { .. }
        );
        // A request the machine policy refuses is answered at once.
        let refused = tessera_config::policy::locked_setting_among(settings_changed_by(request), &self.locked_keys);
        let directories = self.wallpaper.directories.clone();
        self.scanner.as_mut().filter(|_| names_packages && refused.is_none()).map(|s| s.request(directories))
    }

    /// Whether the scan `generation` (or a later one) was applied.
    #[must_use]
    pub const fn has_scan(&self, generation: u64) -> bool {
        self.scan_generation >= generation
    }

    /// Handles an input.
    pub fn handle(&mut self, input: Input, now: Instant) -> Outputs {
        self.ensure_scanned();
        let mut notes = Vec::new();
        match input {
            Input::Monitors(monitors) => {
                self.raw_monitors = monitors;
                self.reorder();
            }
            Input::Desktop(desktop) => self.desktop = desktop,
            Input::System(update) => match update {
                SystemUpdate::OnBattery(v) => self.system.on_battery = v,
                SystemUpdate::Locked(v) => self.system.session_locked = v,
                SystemUpdate::DisplayOff(v) => self.system.display_off = v,
                SystemUpdate::Suspended(v) => self.system.suspended = v,
            },
            Input::Daemon(DaemonUpdate::State { event, state }) => {
                let colors = &self.rgb.workspace_colors;
                if event == "workspace"
                    && !colors.is_empty()
                    && workspace_switched(self.daemon.as_ref(), &state)
                    && let Some(index) = focused_workspace_index(&state)
                {
                    self.flash = Some(FlashPlan { color: colors[index % colors.len()].to_f32(), started: now });
                }
                if let Some(previous) = &self.daemon {
                    for m in &state.monitors {
                        let before = previous.monitors.iter().find(|p| p.id == m.id).map(|p| p.focused_workspace);
                        if before.is_some_and(|b| b != m.focused_workspace) {
                            self.switched.insert(m.id.clone(), now);
                        }
                    }
                }
                self.daemon = Some(*state);
                self.reorder();
            }
            Input::Daemon(DaemonUpdate::Disconnected) => {
                self.daemon = None;
                self.reorder();
            }
            Input::Shader(status) => {
                if let Some(n) = self.shader_status(status) {
                    notes.push(n);
                }
            }
            Input::Media(notice) => {
                let path = notice.path.display().to_string();
                notes.push(notification("media-error", json!({ "path": path, "message": notice.error })));
            }
            Input::Audio(status) => self.audio_status = status,
            Input::PackagesChanged => self.rescan(),
            Input::Packages(scan) => self.apply_scan(*scan),
            // The plan below takes the new version.
            Input::FilesChanged => {}
            Input::Config(Ok(config)) => self.apply_config(*config),
            Input::Config(Err(e)) => {
                tracing::warn!("configuration not applied: {e}");
                self.config_error = Some(e);
            }
            // Notices from before the last `resume` (the render thread had not applied it yet)
            // are outdated.
            Input::Gpu(GpuNotice::Disabled { epoch, .. } | GpuNotice::Enabled { epoch }) if epoch != self.gpu_epoch => {
                tracing::debug!(epoch, current = self.gpu_epoch, "outdated GPU notice ignored");
            }
            Input::Gpu(GpuNotice::Disabled { reason, .. }) => {
                tracing::error!("{reason}");
                notes.push(notification("gpu-disabled", json!({ "reason": reason })));
                self.gpu_disabled = Some(reason);
            }
            Input::Gpu(GpuNotice::Enabled { .. }) => {
                if self.gpu_disabled.take().is_some() {
                    tracing::info!("GPU work resumes after the lockout");
                    notes.push(notification("gpu-enabled", json!({})));
                }
            }
            Input::Tick => {}
        }
        self.emit(notes)
    }

    /// The workspace inputs of the monitor `id` (from the window manager).
    fn workspace_inputs(&self, id: &str) -> WorkspaceInputs {
        let Some(m) = self.daemon.as_ref().and_then(|s| s.monitors.iter().find(|m| m.id == id)) else {
            return WorkspaceInputs::default();
        };
        WorkspaceInputs {
            index: u32::try_from(m.focused_workspace).unwrap_or(0),
            count: u32::try_from(m.workspaces.len()).unwrap_or(u32::MAX),
            changed: self.switched.get(id).copied(),
        }
    }

    /// The workspace inputs of the focused monitor (span mode, effects).
    fn focused_workspace_inputs(&self) -> WorkspaceInputs {
        self.daemon
            .as_ref()
            .and_then(|s| s.monitors.iter().find(|m| m.index == s.focused_monitor))
            .map(|m| self.workspace_inputs(&m.id))
            .unwrap_or_default()
    }

    fn reorder(&mut self) {
        self.monitors = order_monitors(&self.raw_monitors, self.daemon.as_ref());
    }

    fn apply_config(&mut self, config: Config) {
        let assignments = |w: &WallpaperConfig| {
            (w.default.clone(), w.monitors.iter().map(|m| (m.monitor, m.wallpaper.clone())).collect::<Vec<_>>())
        };
        if assignments(&self.wallpaper) != assignments(&config.wallpaper) {
            // The user edited the assignments: they take precedence over runtime switches.
            self.overrides.all = None;
            self.overrides.monitors.clear();
        }
        if self.rgb.effect != config.rgb.effect {
            self.overrides.effect = None;
        }
        if self.wallpaper.widgets != config.wallpaper.widgets {
            self.widgets = config.wallpaper.widgets.iter().cloned().map(Arc::new).collect();
        }
        self.wallpaper = config.wallpaper;
        if *self.rgb != config.rgb {
            self.rgb = Arc::new(config.rgb);
        }
        self.config_error = None;
        self.rescan();
        // A scene hides the package of the same name everywhere (validation names built-ins).
        for name in self.wallpaper.scenes.keys().filter(|n| self.wallpapers.get(n).is_some()) {
            tracing::warn!(
                "scene '{name}' hides the wallpaper package of the same name wherever that name is used; give the \
                 scene another name"
            );
        }
    }

    /// Re-reads the package directories and the sources of every package: on the scanner
    /// thread when there is one (the result arrives as [`Input::Packages`]; until then the last
    /// scan stays), otherwise right here.
    fn rescan(&mut self) {
        match &mut self.scanner {
            Some(scanner) => {
                let _ = scanner.request(self.wallpaper.directories.clone());
            }
            None => {
                let scan = scan_packages(&self.search, &self.wallpaper.directories);
                self.apply_scan(scan);
            }
        }
    }

    /// The packages as they are now, for a request that names or lists them: scanned here
    /// without the scanner thread; with it the controller waited for the scan it asked for
    /// ([`Service::scan_for`]).
    fn rescan_for_request(&mut self) {
        if self.scanner.is_none() {
            self.rescan();
        }
    }

    /// Takes over a scan: the registries, and the programs in use that changed.
    fn apply_scan(&mut self, scan: PackageScan) {
        self.scanned_once = true;
        self.scan_generation = self.scan_generation.max(scan.generation);
        self.wallpapers = scan.wallpapers;
        self.effects = scan.effects;
        self.scanned = scan.programs;
        if self.scanner.is_none() {
            self.watch_dirs = scan.watch;
        }
        let keys: Vec<(PackageKind, String)> = self.programs.keys().cloned().collect();
        for key in keys {
            let fresh = self.build_program(key.0, &key.1);
            if let Some(old) = self.programs.get_mut(&key)
                && old.hash != fresh.hash
            {
                *old = fresh;
            }
        }
    }

    fn registry(&self, kind: PackageKind) -> &Registry {
        match kind {
            PackageKind::Wallpaper => &self.wallpapers,
            PackageKind::Effect => &self.effects,
        }
    }

    /// The program of a package from the last scan (no file is read here).
    fn build_program(&self, kind: PackageKind, name: &str) -> Arc<Program> {
        match self.scanned.get(&(kind, name.to_owned())) {
            Some(p) => Arc::clone(p),
            None => Arc::new(Program::unavailable(kind, name, format!("there is no {} named '{name}'", kind.as_str()))),
        }
    }

    fn program(&mut self, kind: PackageKind, name: &str) -> Arc<Program> {
        if let Some(p) = self.programs.get(&(kind, name.to_owned())) {
            return Arc::clone(p);
        }
        let p = self.build_program(kind, name);
        self.programs.insert((kind, name.to_owned()), Arc::clone(&p));
        p
    }

    fn resolve_params(&self, kind: PackageKind, name: &str, layers: &Layers<'_>) -> params::Resolved {
        let specs = self.registry(kind).get(name).and_then(|p| p.manifest.as_ref()).map(|m| m.params.as_slice());
        let layers: Vec<(&str, &BTreeMap<String, ParamValue>)> = layers.iter().map(|(o, l)| (o.as_str(), *l)).collect();
        match specs {
            Some(specs) => params::resolve(specs, &layers),
            None => params::Resolved::default(),
        }
    }

    /// Which wallpaper monitor `index` shows: a runtime override (`tesserac fx wallpaper`), the
    /// first matching `[[wallpaper.schedule]]` entry, its `[[wallpaper.monitors]]` entry or
    /// `default`, in this order.
    fn choice_for(&self, index: usize) -> Choice {
        if let Some(name) = self.overrides.monitors.get(&index).or(self.overrides.all.as_ref()) {
            return Choice { name: name.clone(), schedule: None };
        }
        if let Some((entry, name)) = playlist::pick(&self.wallpaper.schedule, index, self.local.wall) {
            return Choice { name: name.trim().to_owned(), schedule: Some(entry) };
        }
        // An entry without a wallpaper (one that only sets `span`) leaves the choice to `default`.
        let name = self
            .wallpaper
            .monitors
            .iter()
            .find(|m| m.monitor == index && !m.wallpaper.trim().is_empty())
            .map_or_else(|| self.wallpaper.default.clone(), |e| e.wallpaper.clone());
        Choice { name, schedule: None }
    }

    /// The wallpaper choice of monitor `index`, its scene (if the name is one), the package
    /// that is rendered (the scene's background package or the fallback of its image or video;
    /// `None` for an image or video without one) and the parameter layers of that package.
    fn wallpaper_for(&self, index: usize) -> (Choice, Option<&WallpaperScene>, Option<String>, Layers<'_>) {
        let entry = self.wallpaper.monitors.iter().find(|m| m.monitor == index);
        let choice = self.choice_for(index);
        let name = choice.name.clone();
        let scene = self.wallpaper.scenes.get(&name);
        let package = match scene {
            Some(s) => s.background.package().map(str::to_owned),
            None => Some(name.clone()),
        };
        let mut layers = Vec::new();
        let Some(package) = package else { return (choice, scene, None, layers) };
        if let Some(global) = self.wallpaper.params.get(&package) {
            layers.push((format!("wallpaper.params.{package}"), global));
        }
        if let Some(s) = scene.filter(|s| !s.params.is_empty()) {
            layers.push((format!("wallpaper.scenes.{name}.params"), &s.params));
        }
        // Per monitor parameters belong to the wallpaper configured for that monitor; they do
        // not apply to a different wallpaper chosen at runtime.
        if let Some(e) = entry.filter(|e| e.wallpaper == name) {
            layers.push((format!("wallpaper.monitors[monitor = {index}].params"), &e.params));
        }
        (choice, scene, Some(package), layers)
    }

    /// The image or video of a scene's background, with its absolute path (`None` if it names
    /// neither).
    fn media_plan(&self, media: &MediaBackground) -> Option<Arc<MediaPlan>> {
        let (kind, path) = media.resolve(&self.config_dir())?;
        // A replaced file gets a new plan (and is loaded again); the version is found out
        // without waiting for the file (see `FileVersions`).
        let version = self.versions.version(&path);
        Some(Arc::new(MediaPlan { kind, key: (path, version), fit: media.fit, color: media.color.to_f32() }))
    }

    /// The directory relative image paths of scenes are resolved against: the directory of
    /// the configuration file.
    fn config_dir(&self) -> PathBuf {
        self.config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(tessera_config::paths::config_dir, Path::to_path_buf)
    }

    /// The image layers of `scene` (named `name`), with absolute image paths; `None` without
    /// layers.
    fn layer_plan(&self, name: &str, scene: &WallpaperScene) -> Option<Arc<LayerPlan>> {
        let base = self.config_dir();
        let layers: Vec<WallpaperLayer> = scene
            .layers
            .iter()
            .filter(|l| !l.image.as_os_str().is_empty())
            .take(MAX_SCENE_LAYERS)
            .map(|l| WallpaperLayer { image: l.resolve_image(&base), ..l.clone() })
            .collect();
        // A replaced image file gets a new plan (and is loaded again), as in `media_plan`.
        let modified = layers.iter().map(|l| self.versions.version(&l.image)).collect();
        (!layers.is_empty()).then(|| {
            Arc::new(LayerPlan {
                scene: name.to_owned(),
                parallax: scene.parallax,
                layers,
                modified,
                fps: self.wallpaper.fps.max(1),
            })
        })
    }

    fn effective_effect(&self) -> String {
        self.overrides.effect.clone().unwrap_or_else(|| self.rgb.effect.clone())
    }

    fn pause_decision(&self) -> PauseDecision {
        let monitors: Vec<MonitorInputs> = self
            .monitors
            .iter()
            .map(|m| {
                let id = &m.info.id;
                MonitorInputs {
                    fullscreen_window: self.desktop.fullscreen.contains(id),
                    covered: match &self.daemon {
                        Some(snapshot) => covered_by_workspace(snapshot, id),
                        None => self.desktop.covered.contains(id),
                    },
                    foreground: self.desktop.foreground_monitor.as_ref() == Some(id),
                }
            })
            .collect();
        decide(&PauseInputs {
            policy: PausePolicy::from_config(&self.wallpaper, &self.rgb),
            manual: self.overrides.paused,
            system: self.system,
            notification: self.desktop.notification,
            monitors: &monitors,
        })
    }

    fn assignments(&mut self, decision: &PauseDecision) -> Vec<Assignment> {
        if !self.wallpaper.enabled || self.monitors.is_empty() || self.gpu_disabled.is_some() {
            return Vec::new();
        }
        let size = |r: &tessera_core::Rect| {
            [u32::try_from(r.width).unwrap_or(1).max(1), u32::try_from(r.height).unwrap_or(1).max(1)]
        };
        let window_span = self.wallpaper.span == WallpaperSpan::Window;
        #[allow(clippy::type_complexity)]
        let targets: Vec<(
            usize,
            SurfaceKey,
            Option<OrderedMonitor>,
            Option<PauseReason>,
            WorkspaceInputs,
            [u32; 2],
        )> = if window_span {
            let bbox = bounding_box(self.monitors.iter().map(|m| m.info.rect));
            vec![(0, SurfaceKey::Span, None, decision.span(), self.focused_workspace_inputs(), size(&bbox))]
        } else {
            self.monitors
                .iter()
                .map(|m| {
                    let pause = decision.monitors.get(m.index).copied().flatten();
                    let workspace = self.workspace_inputs(&m.info.id);
                    let key = SurfaceKey::Monitor(m.info.id.clone());
                    (m.index, key, Some(m.clone()), pause, workspace, size(&m.info.rect))
                })
                .collect()
        };
        let span_box = window_span.then(|| bounding_box(self.monitors.iter().map(|m| m.info.rect)));
        let canvas = self.desktop_canvas();
        targets
            .into_iter()
            .map(|(index, key, monitor, pause, workspace, size)| {
                let canvas = monitor
                    .as_ref()
                    .filter(|m| self.wallpaper.monitor_span(m.index) == WallpaperSpan::Desktop)
                    .map(|m| CanvasPlacement::new(canvas, m.info.rect));
                let widgets = self.widget_plans(monitor.as_ref(), span_box);
                let (choice, scene, package, layers) = self.wallpaper_for(index);
                let image_layers = scene.and_then(|s| self.layer_plan(&choice.name, s));
                let media = scene.and_then(|s| s.background.media()).and_then(|m| self.media_plan(m));
                let resolved = package
                    .as_deref()
                    .map(|p| self.resolve_params(PackageKind::Wallpaper, p, &layers))
                    .unwrap_or_default();
                let program = match package {
                    Some(p) => Some(self.program(PackageKind::Wallpaper, &p)),
                    None if media.is_none() => Some(Arc::new(Program::unavailable(
                        PackageKind::Wallpaper,
                        &choice.name,
                        format!("the background of scene '{}' names no image, video or package", choice.name),
                    ))),
                    None => None,
                };
                // An image or video draws at most at `[wallpaper] fps` (a video at its own rate,
                // see the renderer); a package at its own cap.
                let cap = program.as_ref().filter(|_| media.is_none()).and_then(|p| p.fps);
                let fps = cap.map_or(self.wallpaper.fps, |cap| cap.min(self.wallpaper.fps)).max(1);
                Assignment {
                    index,
                    key,
                    monitor,
                    params: resolved.packed(),
                    warnings: resolved.warnings,
                    program,
                    media,
                    layers: image_layers,
                    fps,
                    pause,
                    schedule: choice.schedule,
                    workspace,
                    size,
                    widgets,
                    canvas,
                    name: choice.name,
                }
            })
            .collect()
    }

    /// The desktop canvas: the bounding box of the monitors that take part in it
    /// (`span = "desktop"`, or their `[[wallpaper.monitors]]` entry says so). It follows the
    /// monitors: hot-plug, resolution and arrangement changes arrive as [`Input::Monitors`].
    fn desktop_canvas(&self) -> DesktopCanvas {
        self.wallpaper.desktop_canvas(self.monitors.iter().map(|m| (m.index, m.info.rect)))
    }

    /// The widgets of a surface: those of `monitor`, or of every monitor in its area of the
    /// spanned surface `span` (the bounding box of all monitors).
    fn widget_plans(&self, monitor: Option<&OrderedMonitor>, span: Option<Rect>) -> Vec<WidgetPlan> {
        if self.widgets.is_empty() {
            return Vec::new();
        }
        let monitors: Vec<&OrderedMonitor> = match (monitor, span) {
            (Some(m), _) => vec![m],
            (None, Some(_)) => self.monitors.iter().collect(),
            (None, None) => Vec::new(),
        };
        let mut out = Vec::new();
        for m in monitors {
            let alias = self
                .daemon
                .as_ref()
                .and_then(|d| d.monitors.iter().find(|s| s.id == m.info.id))
                .and_then(|s| s.alias.as_deref());
            let facts =
                MonitorFacts { index: m.index, primary: m.info.primary, model: &m.info.name, alias, id: &m.info.id };
            let r = m.info.rect;
            let origin = span.map_or((0, 0), |b| (r.x - b.x, r.y - b.y));
            let area = [origin.0 as f32, origin.1 as f32, r.width.max(0) as f32, r.height.max(0) as f32];
            let scale = if m.info.dpi > 0 { m.info.dpi as f32 / 96.0 } else { 1.0 };
            for (index, w) in self.widgets.iter().enumerate() {
                if w.enabled && w.shown_on(&facts) {
                    out.push(WidgetPlan { index, monitor: m.index, area, scale, widget: Arc::clone(w) });
                }
            }
        }
        out
    }

    /// The monitor sampled by `source = "wallpaper"`: `rgb.sample_monitor`, or the first monitor
    /// if that index does not exist (with a note for the status).
    fn sample_monitor(&self) -> Option<(&OrderedMonitor, Option<String>)> {
        let wanted = self.rgb.sample_monitor;
        match self.monitors.iter().find(|m| m.index == wanted) {
            Some(m) => Some((m, None)),
            None => self.monitors.first().map(|m| {
                (m, Some(format!("rgb.sample_monitor = {wanted} does not exist; sampling monitor {}", m.index)))
            }),
        }
    }

    /// What `source = "wallpaper"` samples: the surface showing the sample monitor and the part
    /// of it that belongs to that monitor. `None` when no wallpaper is shown.
    fn wallpaper_sample(&self, assignments: &[Assignment]) -> Option<(SurfaceKey, [f32; 4], Option<String>)> {
        if !self.wallpaper.enabled {
            return None;
        }
        let (monitor, note) = self.sample_monitor()?;
        if self.wallpaper.span == WallpaperSpan::Window {
            let bbox = bounding_box(self.monitors.iter().map(|m| m.info.rect));
            assignments.iter().find(|a| a.key == SurfaceKey::Span)?;
            // Devices placed on the desktop sample the whole spanned wallpaper (see
            // `rgb_frame`); canvas coordinates alone refer to the sampled monitor's part.
            let region =
                if rgb_frame::uses_desktop(&self.rgb) { FULL_REGION } else { region_in(&monitor.info.rect, &bbox) };
            return Some((SurfaceKey::Span, region, note));
        }
        let a = assignments.iter().find(|a| a.index == monitor.index)?;
        Some((a.key.clone(), FULL_REGION, note))
    }

    /// The monitor rectangles in desktop coordinates, in window manager order.
    fn monitor_rects(&self) -> Vec<DesktopRect> {
        self.monitors.iter().map(|m| DesktopRect::from_rect(&m.info.rect)).collect()
    }

    /// What the RGB canvas shows, for its frame on the desktop.
    fn shows(canvas: &CanvasSource) -> Shows {
        match canvas {
            CanvasSource::Effect { .. } => Shows::Effect,
            CanvasSource::Wallpaper { key: SurfaceKey::Span, .. } => Shows::Span,
            CanvasSource::Proxy(proxy) if proxy.key == SurfaceKey::Span => Shows::Span,
            CanvasSource::Wallpaper { .. } | CanvasSource::Proxy(_) | CanvasSource::Screen { .. } => Shows::Monitor,
        }
    }

    /// Where the RGB canvas lies on the desktop (`None` while every device uses canvas
    /// coordinates, see [`rgb_frame`]).
    fn rgb_frame(&self, canvas: Option<&CanvasSource>) -> Option<CanvasFrame> {
        let sampled = self.sample_monitor().map(|(m, _)| DesktopRect::from_rect(&m.info.rect));
        rgb_frame::canvas_frame(&self.rgb, &self.monitor_rects(), sampled, Self::shows(canvas?))
    }

    /// The answer to `rgb-preview`: the monitors, where the canvas lies on the desktop (also
    /// for canvas coordinates alone), the last canvas image and the devices with their LED
    /// geometry. The settings app samples the image at the LED positions it edits.
    fn rgb_preview(&self, info: &RuntimeInfo) -> Value {
        let rgb = self.emitted.plan.as_ref().and_then(|p| p.rgb.as_ref());
        let canvas = rgb.and_then(|r| r.canvas.as_ref());
        let sampled = self.sample_monitor().map(|(m, _)| DesktopRect::from_rect(&m.info.rect));
        let shows = canvas.map_or(Shows::Effect, Self::shows);
        let frame = rgb_frame::preview_frame(rgb.and_then(|r| r.frame.as_ref()), sampled, shows);
        let image = info
            .telemetry
            .canvas_image
            .as_ref()
            .filter(|_| canvas.is_some())
            .map(|image| json!({ "width": image.width(), "height": image.height(), "rgb": hex(&image.to_rgb8()) }));
        let monitors: Vec<Value> = self
            .monitors
            .iter()
            .map(|m| {
                let r = m.info.rect;
                json!({
                    "index": m.index,
                    "id": m.info.id,
                    "name": m.info.name,
                    "primary": m.info.primary,
                    "rect": [r.x, r.y, r.width, r.height],
                })
            })
            .collect();
        json!({
            "enabled": self.rgb.enabled,
            "sample_monitor": self.sample_monitor().map(|(m, _)| m.index),
            "monitors": monitors,
            "frame": frame,
            "image": image,
            "devices": devices_json(&info.telemetry),
        })
    }

    /// The RGB canvas (or `None` = LEDs off), the reason it is off and a note for the status.
    fn rgb_canvas(
        &mut self,
        decision: &PauseDecision,
        assignments: &[Assignment],
    ) -> (Option<CanvasSource>, Value, Option<String>) {
        if let Some(reason) = decision.rgb_off {
            return (None, json!(reason), None);
        }
        if self.rgb.source == RgbSource::Off {
            return (None, json!("source-off"), None);
        }
        if self.gpu_disabled.is_some() && self.rgb.source != RgbSource::Screen {
            return (None, json!("gpu-disabled"), None);
        }
        if self.rgb.source == RgbSource::Screen {
            let Some((monitor, note)) = self.sample_monitor() else {
                return (None, json!("no-monitor"), Some("no monitor to capture".to_owned()));
            };
            let s = self.system;
            let canvas = CanvasSource::Screen {
                monitor: monitor.info.id.clone(),
                rect: monitor.info.rect,
                active: !(s.session_locked || s.display_off || s.suspended),
            };
            return (Some(canvas), Value::Null, note);
        }
        if self.rgb.source == RgbSource::Wallpaper
            && let Some((key, region, note)) = self.wallpaper_sample(assignments)
        {
            // A paused surface shows a still frame; the LEDs keep following the wallpaper by
            // rendering it into the canvas itself (a few thousand pixels). An image or video
            // background is not rendered twice: the LEDs keep its last frame.
            let paused = assignments.iter().find(|a| a.key == key && a.pause.is_some());
            if let Some((a, program)) =
                paused.and_then(|a| a.program.as_ref().filter(|_| a.media.is_none()).map(|p| (a, p)))
            {
                let proxy = ProxyPlan {
                    key,
                    program: Arc::clone(program),
                    params: a.params,
                    fps: self.rgb.fps.min(a.fps).max(1),
                    monitor_index: u32::try_from(a.index).unwrap_or(u32::MAX),
                    surface: a.size,
                    region,
                    workspace: a.workspace,
                    canvas: a.canvas,
                };
                return (Some(CanvasSource::Proxy(Box::new(proxy))), Value::Null, note);
            }
            return (Some(CanvasSource::Wallpaper { key, region }), Value::Null, note);
        }
        // `source = "wallpaper"` without a wallpaper to sample falls back to the effect.
        let name = self.effective_effect();
        // `effect_params` belong to the configured effect; an effect chosen at runtime with
        // `tesserac fx effect` uses its own defaults (like per-monitor wallpaper parameters).
        let layers = if name == self.rgb.effect {
            vec![("rgb.effect_params".to_owned(), &self.rgb.effect_params)]
        } else {
            Vec::new()
        };
        let resolved = self.resolve_params(PackageKind::Effect, &name, &layers);
        let program = self.program(PackageKind::Effect, &name);
        let fps = program.fps.map_or(self.rgb.fps, |cap| cap.min(self.rgb.fps)).max(1);
        let note = (self.rgb.source == RgbSource::Wallpaper)
            .then(|| "no wallpaper is shown; rendering the effect instead".to_owned());
        let workspace = self.focused_workspace_inputs();
        (Some(CanvasSource::Effect { program, params: Box::new(resolved.packed()), fps, workspace }), Value::Null, note)
    }

    /// The outputs before the first package scan (on the scanner thread; with a package
    /// directory on a drive that is away it takes about 20 seconds). No wallpaper yet: a plan now
    /// would show the user's packages as missing, so the desktop keeps its wallpaper. The LEDs
    /// start at once when they need no package of the user: with `source = "screen"` or a
    /// built-in effect (a user package of the same name replaces it when the scan arrives). An
    /// effect of the user and `source = "wallpaper"` wait for the scan. A configuration that
    /// turns early LEDs off, or to a source that waits, reaches them too: they go off until the
    /// scan arrives (`rgb` without a canvas, or no `rgb` when RGB is disabled).
    fn emit_before_scan(&mut self, notifications: Vec<Notification>) -> Outputs {
        let mut out = Outputs { notifications, ..Outputs::default() };
        let effect = self.effective_effect();
        let builtin = crate::package::builtin::of_kind(PackageKind::Effect).iter().any(|b| b.name == effect);
        let early = self.rgb.enabled
            && match self.rgb.source {
                RgbSource::Screen => true,
                RgbSource::Effect => builtin,
                RgbSource::Wallpaper | RgbSource::Off => false,
            };
        // Nothing was planned yet and nothing may start early: no plan until the scan.
        if !early && self.emitted.plan.is_none() {
            return out;
        }
        self.local = self.clock.now();
        let canvas = if early {
            let decision = self.pause_decision();
            self.rgb_canvas(&decision, &[]).0
        } else {
            None
        };
        let audio =
            self.wallpaper.audio && matches!(&canvas, Some(CanvasSource::Effect { program, .. }) if program.audio);
        let rgb = self.rgb.enabled.then(|| {
            let frame = self.rgb_frame(canvas.as_ref());
            RgbPlan { config: Arc::clone(&self.rgb), canvas, fps: self.rgb.fps.max(1), flash: self.flash, frame }
        });
        let plan = RenderPlan {
            render_scale: self.wallpaper.render_scale.clamp(0.1, 1.0),
            max_render_height: self.wallpaper.max_render_height,
            surfaces: Vec::new(),
            rgb,
            gpu_epoch: self.gpu_epoch,
        };
        if self.emitted.plan.as_ref() != Some(&plan) {
            self.emitted.plan = Some(plan.clone());
            out.plan = Some(plan);
        }
        self.emit_audio_device(&mut out);
        if self.emitted.audio != Some(audio) {
            self.emitted.audio = Some(audio);
            out.audio = Some(audio);
        }
        out
    }

    /// Emits `[wallpaper] audio_device` (trimmed) when it changed.
    fn emit_audio_device(&mut self, out: &mut Outputs) {
        let device = self.wallpaper.audio_device.trim();
        if self.emitted.audio_device.as_deref() != Some(device) {
            self.emitted.audio_device = Some(device.to_owned());
            out.audio_device = Some(device.to_owned());
        }
    }

    /// Computes the desired outputs and emits what changed.
    fn emit(&mut self, mut notifications: Vec<Notification>) -> Outputs {
        if !self.scanned_once {
            return self.emit_before_scan(notifications);
        }
        self.local = self.clock.now();
        let decision = self.pause_decision();
        let assignments = self.assignments(&decision);
        let canvas = if self.rgb.enabled { self.rgb_canvas(&decision, &assignments).0 } else { None };
        let sample = match &canvas {
            Some(CanvasSource::Wallpaper { key, .. }) => Some(key.clone()),
            _ => None,
        };
        let surfaces: Vec<SurfacePlan> = assignments
            .iter()
            .map(|a| SurfacePlan {
                key: a.key.clone(),
                monitor_index: u32::try_from(a.index).unwrap_or(u32::MAX),
                program: a.program.clone(),
                media: a.media.clone(),
                layers: a.layers.clone(),
                params: a.params,
                fps: a.fps,
                paused: a.pause.is_some(),
                rgb_sample: sample.as_ref() == Some(&a.key),
                workspace: a.workspace,
                widgets: a.widgets.clone(),
                widget_fps: self.wallpaper.fps.max(1),
                widget_audio: self.wallpaper.audio,
                canvas: a.canvas,
            })
            .collect();
        let frame = self.rgb_frame(canvas.as_ref());
        let rgb = self.rgb.enabled.then(|| RgbPlan {
            config: Arc::clone(&self.rgb),
            canvas,
            fps: self.rgb.fps.max(1),
            flash: self.flash,
            frame,
        });
        let plan = RenderPlan {
            render_scale: self.wallpaper.render_scale.clamp(0.1, 1.0),
            max_render_height: self.wallpaper.max_render_height,
            surfaces,
            rgb,
            gpu_epoch: self.gpu_epoch,
        };

        // Only programs in use stay cached.
        let mut used: Vec<(PackageKind, String)> = plan
            .surfaces
            .iter()
            .filter_map(|s| s.program.as_ref())
            .map(|p| (PackageKind::Wallpaper, p.name.clone()))
            .collect();
        if let Some(CanvasSource::Effect { program, .. }) = plan.canvas() {
            used.push((PackageKind::Effect, program.name.clone()));
        }
        self.programs.retain(|k, _| used.contains(k));
        self.shader_errors.retain(|k, _| used.contains(k));
        if self.last_shader_error.as_ref().is_some_and(|(kind, name, _)| !used.contains(&(*kind, name.clone()))) {
            self.last_shader_error = None;
        }

        let canvas_audio = match plan.canvas() {
            Some(CanvasSource::Effect { program, .. }) => program.audio,
            Some(CanvasSource::Proxy(proxy)) => proxy.program.audio,
            _ => false,
        };
        let audio = self.wallpaper.audio
            && (plan
                .surfaces
                .iter()
                .any(|s| !s.paused && (shows_audio_program(s) || s.widgets.iter().any(|w| w.widget.uses_audio())))
                || canvas_audio);
        // The lyrics source runs while a lyrics widget is planned, paused with its surfaces.
        let lyrics = lyrics_run(&plan.surfaces);
        // The tile source runs while a status tile is planned, paused with its surfaces.
        let homelab = homelab_run(&plan.surfaces);

        let watch = self.watch_dirs.clone();

        // The next change of the wallpaper schedule, for the monitors that follow it (a runtime
        // override takes precedence).
        let following: Vec<usize> = assignments
            .iter()
            .map(|a| a.index)
            .filter(|i| self.overrides.all.is_none() && !self.overrides.monitors.contains_key(i))
            .collect();
        self.wake = playlist::next_change(&self.wallpaper.schedule, &following, self.local.wall)
            .map(|at| (self.clock.until(at) + SCHEDULE_MARGIN).max(MIN_SCHEDULE_WAKE));

        // Without GPU work (after repeated device losses) the windows go and the desktop shows
        // the static wallpaper again.
        let enabled = self.wallpaper.enabled && self.gpu_disabled.is_none();
        let windows = WindowConfig {
            enabled,
            span: self.wallpaper.span == WallpaperSpan::Window,
            poll_coverage: enabled && self.wallpaper.pause_when_covered && self.daemon.is_none(),
            track_fullscreen: enabled && self.wallpaper.pause_on_fullscreen,
        };

        let wallpapers: Vec<(usize, String)> = assignments.iter().map(|a| (a.index, a.shown_name())).collect();
        if self.emitted.wallpapers.as_ref().is_some_and(|w| *w != wallpapers) {
            let list: Vec<Value> = wallpapers.iter().map(|(i, n)| json!({ "monitor": i, "name": n })).collect();
            // `span` is written like in the file: false, true or "desktop".
            notifications
                .push(notification("wallpaper-changed", json!({ "span": self.wallpaper.span, "monitors": list })));
        }
        self.emitted.wallpapers = Some(wallpapers);

        let effect = plan.rgb.as_ref().and_then(|r| match &r.canvas {
            Some(CanvasSource::Effect { program, .. }) => Some(program.name.clone()),
            _ => None,
        });
        if self.emitted.effect.as_ref().is_some_and(|e| *e != effect) {
            notifications.push(notification("effect-changed", json!({ "name": effect })));
        }
        self.emitted.effect = Some(effect);

        let pause: Vec<(usize, Option<PauseReason>)> = assignments.iter().map(|a| (a.index, a.pause)).collect();
        if self.emitted.pause.as_ref().is_some_and(|p| *p != pause) {
            let list: Vec<Value> =
                pause.iter().map(|(i, r)| json!({ "monitor": i, "paused": r.is_some(), "reason": r })).collect();
            notifications.push(notification("paused", json!({ "manual": self.overrides.paused, "monitors": list })));
        }
        self.emitted.pause = Some(pause);

        let mut out = Outputs { notifications, ..Outputs::default() };
        if self.emitted.plan.as_ref() != Some(&plan) {
            self.emitted.plan = Some(plan.clone());
            out.plan = Some(plan);
        }
        if self.emitted.windows != Some(windows) {
            self.emitted.windows = Some(windows);
            out.windows = Some(windows);
        }
        self.emit_audio_device(&mut out);
        if self.emitted.audio != Some(audio) {
            self.emitted.audio = Some(audio);
            out.audio = Some(audio);
        }
        if self.emitted.lyrics.as_ref() != Some(&lyrics) {
            self.emitted.lyrics = Some(lyrics.clone());
            out.lyrics = Some(lyrics);
        }
        if self.emitted.homelab.as_ref() != Some(&homelab) {
            self.emitted.homelab = Some(homelab.clone());
            out.homelab = Some(homelab);
        }
        if self.emitted.watch.as_ref() != Some(&watch) {
            self.emitted.watch = Some(watch.clone());
            out.watch = Some(watch);
        }
        out
    }

    fn shader_status(&mut self, status: ShaderStatus) -> Option<Notification> {
        let key = (status.kind, status.name.clone());
        // Ignore reports about programs that were replaced in the meantime.
        if self.programs.get(&key).is_none_or(|p| p.hash != status.hash) {
            return None;
        }
        match status.error {
            None => {
                self.shader_errors.remove(&key);
                if self.last_shader_error.as_ref().is_some_and(|(k, n, _)| (*k, n) == (key.0, &key.1)) {
                    self.last_shader_error = None;
                }
                None
            }
            Some(message) => {
                let known = self.shader_errors.get(&key).is_some_and(|(h, m)| *h == status.hash && *m == message);
                self.shader_errors.insert(key, (status.hash, message.clone()));
                let data = json!({ "kind": status.kind, "name": status.name, "message": message });
                self.last_shader_error = Some((status.kind, status.name.clone(), message.clone()));
                (!known).then(|| {
                    tracing::warn!(kind = status.kind.as_str(), name = %status.name, "shader error:\n{message}");
                    notification("shader-error", data)
                })
            }
        }
    }

    /// Handles an IPC request. `Subscribe` and `Ping` are answered by the transport and only
    /// handled here for completeness.
    pub fn request(&mut self, request: FxRequest, info: &RuntimeInfo) -> (Response, Outputs) {
        self.ensure_scanned();
        if let Some(key) =
            tessera_config::policy::locked_setting_among(settings_changed_by(&request), &self.locked_keys)
        {
            return (
                Response::error(format!("the request was refused: the setting {key} is locked by the machine policy")),
                Outputs::default(),
            );
        }
        let mut rgb_retry = None;
        let response = match request {
            FxRequest::SetWallpaper { monitor, name } => self.set_wallpaper(monitor, name.trim()),
            FxRequest::RgbRetry { device } => {
                let device = device.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty());
                let response = self.rgb_retry(device.as_deref(), info);
                if matches!(response, Response::Ok { .. }) {
                    rgb_retry = Some(device);
                }
                response
            }
            FxRequest::SetEffect { name } => self.set_effect(name.trim()),
            FxRequest::SetPaused { paused } => {
                self.overrides.paused = paused;
                let mut message = if paused {
                    "wallpapers paused until `tesserac fx resume` or a restart (not saved; RGB lighting keeps running)"
                        .to_owned()
                } else {
                    "wallpapers resumed".to_owned()
                };
                if !paused {
                    // Resuming also retries what the GPU guard stopped.
                    self.gpu_epoch += 1;
                    if self.gpu_disabled.take().is_some() {
                        tracing::info!("GPU work enabled again on request");
                        message.push_str("; GPU work is enabled again after the device losses");
                    }
                    let timeouts = self.shader_errors.values().filter(|(_, m)| m.starts_with("GPU timeout")).count();
                    if timeouts > 0 {
                        message.push_str(&format!("; {timeouts} program(s) stopped for a GPU timeout are tried again"));
                    }
                }
                Response::Ok { message: Some(message) }
            }
            FxRequest::ListWallpapers => {
                self.rescan_for_request();
                let in_use: Vec<(usize, String)> = self.emitted.wallpapers.clone().unwrap_or_default();
                Response::Json {
                    value: self.wallpapers.list_json(|name| {
                        json!(in_use.iter().filter(|(_, n)| n == name).map(|(i, _)| *i).collect::<Vec<_>>())
                    }),
                }
            }
            FxRequest::ListEffects => {
                self.rescan_for_request();
                let active = self.emitted.effect.clone().flatten();
                Response::Json {
                    value: self.effects.list_json(|name| json!(active.as_deref() == Some(name) && self.rgb.enabled)),
                }
            }
            FxRequest::ListDevices => Response::Json { value: devices_json(&info.telemetry) },
            FxRequest::RgbPreview => Response::Json { value: self.rgb_preview(info) },
            FxRequest::Status => Response::Json { value: self.status(info) },
            FxRequest::Ping => Response::pong(tessera_common::display_version()),
            FxRequest::Subscribe => Response::error("subscribe is handled by the IPC transport"),
        };
        let mut outputs = self.emit(Vec::new());
        outputs.rgb_retry = rgb_retry;
        (response, outputs)
    }

    /// The answer to `rgb-retry` (the render thread asks the devices).
    fn rgb_retry(&self, device: Option<&str>, info: &RuntimeInfo) -> Response {
        if !self.rgb.enabled {
            return Response::error("RGB is disabled ([rgb] enabled = false)");
        }
        let devices = &info.telemetry.devices;
        match device {
            Some(name) => match devices.iter().find(|d| d.name == name) {
                None => {
                    let known: Vec<&str> = devices.iter().map(|d| d.name.as_str()).collect();
                    Response::error(format!("there is no RGB device named '{name}' (known: {})", known.join(", ")))
                }
                // Left out (disabled, or for its configuration): no connection that could retry.
                Some(d) if d.activity.since.is_none() => Response::error(format!(
                    "'{name}' has no connection to retry: {}",
                    d.error.as_deref().unwrap_or("it is disabled")
                )),
                Some(_) => Response::Ok { message: Some(format!("'{name}' tries to connect again now")) },
            },
            None => {
                // As `DeviceManager::retry`: devices with a connection that failed or has a problem.
                let failing = devices
                    .iter()
                    .filter(|d| {
                        d.activity.since.is_some()
                            && (d.state == tessera_rgb::ConnectionState::Failed
                                || (d.state != tessera_rgb::ConnectionState::Disabled && d.error.is_some()))
                    })
                    .count();
                let message = match failing {
                    0 => "no RGB device has a problem".to_owned(),
                    n => format!("{n} RGB device(s) with a problem try to connect again now"),
                };
                Response::Ok { message: Some(message) }
            }
        }
    }

    fn known_names(registry: &Registry) -> String {
        registry.entries().map(|e| e.package.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    fn set_wallpaper(&mut self, monitor: Option<usize>, name: &str) -> Response {
        self.rescan_for_request();
        if !self.wallpaper.scenes.contains_key(name) {
            let Some(pkg) = self.wallpapers.get(name) else {
                let mut known = Self::known_names(&self.wallpapers);
                for scene in self.wallpaper.scenes.keys() {
                    known.push_str(&format!(", {scene} (scene)"));
                }
                return Response::error(format!("there is no wallpaper named '{name}' (available: {known})"));
            };
            if let Some(e) = &pkg.error {
                return Response::error(format!("wallpaper '{name}' is invalid: {e}"));
            }
        }
        let target = match monitor {
            Some(_) if self.wallpaper.span == WallpaperSpan::Window => {
                return Response::error("span mode shows a single wallpaper on all monitors; omit --monitor");
            }
            Some(i) if !self.monitors.is_empty() && i >= self.monitors.len() => {
                return Response::error(format!(
                    "monitor {i} does not exist ({} monitor{} connected, indices start at 0)",
                    self.monitors.len(),
                    if self.monitors.len() == 1 { "" } else { "s" }
                ));
            }
            Some(i) => {
                self.overrides.monitors.insert(i, name.to_owned());
                format!("monitor {i}")
            }
            None => {
                self.overrides.monitors.clear();
                self.overrides.all = Some(name.to_owned());
                "all monitors".to_owned()
            }
        };
        let mut message = format!(
            "showing '{name}' on {target} until the next restart (set [wallpaper] default / [[wallpaper.monitors]] in tessera.toml to keep it)"
        );
        if !self.wallpaper.enabled {
            message.push_str("; note: wallpapers are disabled ([wallpaper] enabled = false)");
        } else if !self.scanned_once {
            // The scan of the package directories is still on its way (a drive that is away).
            message.push_str("; it appears once the package directories are scanned");
        }
        Response::Ok { message: Some(message) }
    }

    fn set_effect(&mut self, name: &str) -> Response {
        self.rescan_for_request();
        let Some(pkg) = self.effects.get(name) else {
            return Response::error(format!(
                "there is no effect named '{name}' (available: {})",
                Self::known_names(&self.effects)
            ));
        };
        if let Some(e) = &pkg.error {
            return Response::error(format!("effect '{name}' is invalid: {e}"));
        }
        self.overrides.effect = Some(name.to_owned());
        let mut message =
            format!("using effect '{name}' until the next restart (set [rgb] effect in tessera.toml to keep it)");
        if !self.rgb.enabled {
            message.push_str("; note: RGB is disabled ([rgb] enabled = false)");
        } else if self.rgb.source != RgbSource::Effect {
            message.push_str("; note: it is only shown while [rgb] source = \"effect\"");
        }
        Response::Ok { message: Some(message) }
    }

    /// The widgets of a surface for the status: what they are and what they do (`drawing`,
    /// `silent`, `stopped`, `idle`, or `paused` with the wallpaper).
    fn widget_status(&self, a: &Assignment, t: Option<&crate::plan::SurfaceTelemetry>) -> Vec<Value> {
        let audio_problem = match (&self.audio_status, self.wallpaper.audio) {
            (_, false) => Some("audio capture is off ([wallpaper] audio = false)".to_owned()),
            (AudioStatus::Error { message }, true) => Some(format!("no audio: {message}")),
            _ => None,
        };
        a.widgets
            .iter()
            .map(|w| {
                let running = t.and_then(|t| t.widgets.iter().find(|x| (x.index, x.monitor) == (w.index, w.monitor)));
                let state = match (a.pause, running) {
                    (Some(_), _) => json!("paused"),
                    (None, Some(r)) if r.problem.is_some() => json!("unavailable"),
                    (None, Some(r)) => json!(r.state),
                    (None, None) => Value::Null,
                };
                json!({
                    "index": w.index,
                    "name": w.widget.label(w.index),
                    "kind": w.widget.kind.as_str(),
                    "monitor": w.monitor,
                    "state": state,
                    "points": running.map(|r| r.samples),
                    "audio_problem": if w.widget.uses_audio() { audio_problem.clone() } else { None },
                    "problem": running.and_then(|r| r.problem.clone()),
                    "source_error": running.and_then(|r| r.source_error.clone()),
                })
            })
            .collect()
    }

    fn program_error(&self, program: &Program) -> Option<String> {
        program
            .error()
            .map(str::to_owned)
            .or_else(|| self.shader_errors.get(&(program.kind, program.name.clone())).map(|(_, m)| m.clone()))
    }

    /// Why a surface does not show what it should: its image or video cannot be shown (and why
    /// its fallback package cannot run either), or its program cannot run.
    fn surface_error(&self, a: &Assignment, t: Option<&crate::plan::SurfaceTelemetry>) -> Option<String> {
        let program = a.program.as_ref().and_then(|p| self.program_error(p));
        if a.media.is_none() {
            return program;
        }
        let media = t.and_then(|t| t.media.as_ref()).and_then(|m| m.error.clone())?;
        Some(match program {
            Some(p) => format!("{media}; the fallback cannot run either: {p}"),
            None => media,
        })
    }

    /// The `Status` response.
    #[must_use]
    pub fn status(&mut self, info: &RuntimeInfo) -> Value {
        self.local = self.clock.now();
        let decision = self.pause_decision();
        let assignments = self.assignments(&decision);
        let telemetry = &info.telemetry;
        let monitors: Vec<Value> = assignments
            .iter()
            .map(|a| {
                let t = telemetry.surfaces.iter().find(|s| s.key == a.key);
                json!({
                    "index": a.index,
                    "id": a.monitor.as_ref().map(|m| m.info.id.clone()),
                    "name": a.monitor.as_ref().map(|m| m.info.name.clone()),
                    "span": a.key == SurfaceKey::Span,
                    "canvas": a.canvas.map(|c| canvas_json(&c)),
                    "wallpaper": a.program.as_ref().map(|p| p.name.clone()),
                    "scene": a.layers.as_ref().map(|l| l.scene.clone()).or_else(|| a.media.as_ref().map(|_| a.name.clone())),
                    "background": a.media.as_ref().map(|m| media_json(m, t.and_then(|t| t.media.as_ref()))),
                    "origin": a.program.as_ref().and_then(|p| p.origin),
                    "schedule": a.schedule,
                    "workspace": (a.workspace.count > 0).then_some(a.workspace.index),
                    "paused": a.pause.is_some(),
                    "pause_reason": a.pause,
                    "target_fps": a.fps,
                    "fps": t.map(|t| t.fps),
                    "frame_ms": t.map(|t| t.frame_ms),
                    "gpu_ms": t.and_then(|t| t.gpu_ms),
                    "resolution": t.map(|t| [t.width, t.height]),
                    "frames": t.map(|t| t.frames),
                    "error": self.surface_error(a, t),
                    "layer_errors": t.map(|t| t.layer_errors.clone()).unwrap_or_default(),
                    "param_warnings": a.warnings,
                    "widgets": self.widget_status(a, t),
                })
            })
            .collect();
        let (canvas, off_reason, rgb_note) =
            if self.rgb.enabled { self.rgb_canvas(&decision, &assignments) } else { (None, Value::Null, None) };
        let (effective_source, effect_error) = match &canvas {
            Some(CanvasSource::Effect { program, .. }) => ("effect", self.program_error(program)),
            Some(CanvasSource::Wallpaper { .. }) => ("wallpaper", None),
            // The sampled wallpaper is paused: it is rendered into the canvas for the LEDs.
            Some(CanvasSource::Proxy(proxy)) => ("wallpaper-offscreen", self.program_error(&proxy.program)),
            Some(CanvasSource::Screen { .. }) => ("screen", None),
            None => ("off", None),
        };
        let frame = self.rgb_frame(canvas.as_ref());
        let next_change = self.wake.map(|d| d.as_secs());
        let mut gpu = serde_json::to_value(&telemetry.gpu).unwrap_or(Value::Null);
        if let (Some(reason), Some(g)) = (&self.gpu_disabled, gpu.as_object_mut()) {
            g.insert("disabled".into(), json!(reason));
        }
        json!({
            "version": tessera_common::version(),
            "config": { "path": self.config_path.display().to_string(), "error": self.config_error },
            "daemon_connected": self.daemon.is_some(),
            "wallpaper": {
                "enabled": self.wallpaper.enabled,
                "span": self.wallpaper.span,
                "fps": self.wallpaper.fps,
                "render_scale": self.wallpaper.render_scale,
                "max_render_height": self.wallpaper.max_render_height,
                "manual_pause": self.overrides.paused,
                "runtime_override": self.overrides.all.is_some() || !self.overrides.monitors.is_empty(),
                "schedule_entries": self.wallpaper.schedule.len(),
                "next_schedule_change_s": next_change,
                "monitors": monitors,
            },
            "rgb": {
                "enabled": self.rgb.enabled,
                "source": self.rgb.source,
                "effective_source": if self.rgb.enabled { effective_source } else { "disabled" },
                "effect": self.effective_effect(),
                "effect_error": effect_error,
                "off_reason": off_reason,
                "note": rgb_note,
                "fps": self.rgb.fps,
                "measured_fps": telemetry.rgb_fps,
                "canvas": telemetry.canvas,
                "frame": frame,
                "capture": telemetry.capture,
                "brightness": self.rgb.brightness,
                "devices": telemetry.devices,
            },
            "audio": {
                "enabled": self.wallpaper.audio,
                "capturing": self.emitted.audio.unwrap_or(false),
                "capture": self.audio_status,
                "level": info.audio.level,
                "bass": info.audio.bass,
                "mid": info.audio.mid,
                "treble": info.audio.treble,
            },
            "gpu": gpu,
            "shader_error": self.last_shader_error.as_ref().map(|(kind, name, message)| {
                json!({ "kind": kind, "name": name, "message": message })
            }),
            "system": self.system,
            "desktop": self.desktop,
        })
    }
}

#[cfg(test)]
mod tests;

//! The FX service state machine.
//!
//! [`Service`] owns everything that is not a GPU or window handle: the configuration, the
//! package registries, runtime overrides (`tesserac fx wallpaper/effect/pause`), the monitor
//! list, pause inputs, the daemon snapshot and the latest errors. It consumes [`Input`]s and
//! IPC requests and produces [`Outputs`]: a new [`RenderPlan`] for the render thread, a new
//! [`WindowConfig`] for the UI thread, whether audio capture should run, which package files
//! to watch for hot reload, and notifications for subscribers. Outputs are only emitted when
//! they change.
//!
//! Nothing here touches Windows, which keeps the complete service behaviour testable.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{Value, json};
use tessera_config::fx::{ParamValue, RgbSource};
use tessera_config::{Config, RgbConfig, WallpaperConfig};
use tessera_core::{MonitorInfo, StateSnapshot};
use tessera_ipc::{FxRequest, Notification, Response};

use crate::audio::{AudioFrame, AudioStatus};
use crate::monitors::{
    OrderedMonitor, bounding_box, covered_by_workspace, focused_workspace_index, order_monitors, region_in,
    workspace_switched,
};
use crate::package::params::{self, PackedParams};
use crate::package::{PackageKind, Program, Registry, SearchDir};
use crate::pause::{MonitorInputs, PauseDecision, PauseInputs, PausePolicy, PauseReason, SystemState, decide};
use crate::plan::{
    CanvasSource, DesktopState, FULL_REGION, FlashPlan, RenderPlan, RgbPlan, ShaderStatus, SurfaceKey, SurfacePlan,
    SystemUpdate, Telemetry, WindowConfig,
};

/// Parameter override layers: `(configuration key for warnings, values)`, lowest precedence
/// first.
type Layers<'a> = Vec<(String, &'a BTreeMap<String, ParamValue>)>;

/// Returns the package search directories for a kind (injected so tests can use temporary
/// directories).
pub type SearchFn = Box<dyn Fn(PackageKind, &[PathBuf]) -> Vec<SearchDir> + Send>;

/// The standard search directories.
#[must_use]
pub fn standard_search() -> SearchFn {
    Box::new(crate::package::registry::search_dirs)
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
    /// The audio capture state changed.
    Audio(AudioStatus),
    /// Files of an active package changed (hot reload).
    PackagesChanged,
    /// The configuration was reloaded (or failed to load).
    Config(Result<Box<Config>, String>),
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
    /// Package search directories to watch for hot reload (recursively; directories that do
    /// not exist yet are watched for their creation).
    pub watch: Option<Vec<PathBuf>>,
    /// Notifications for subscribers.
    pub notifications: Vec<Notification>,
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
    program: Arc<Program>,
    params: PackedParams,
    warnings: Vec<String>,
    fps: u32,
    pause: Option<PauseReason>,
}

/// The state machine. See the module documentation.
pub struct Service {
    wallpaper: WallpaperConfig,
    rgb: Arc<RgbConfig>,
    config_path: PathBuf,
    config_error: Option<String>,
    search: SearchFn,
    wallpapers: Registry,
    effects: Registry,
    programs: HashMap<(PackageKind, String), Arc<Program>>,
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

impl Service {
    /// Creates the service from the initial configuration (`config_error` is set if loading it
    /// failed and defaults are used).
    #[must_use]
    pub fn new(config: &Config, config_path: PathBuf, config_error: Option<String>, search: SearchFn) -> Self {
        let mut service = Self {
            wallpaper: config.wallpaper.clone(),
            rgb: Arc::new(config.rgb.clone()),
            config_path,
            config_error,
            search,
            wallpapers: Registry::builtin_only(PackageKind::Wallpaper),
            effects: Registry::builtin_only(PackageKind::Effect),
            programs: HashMap::new(),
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
        };
        service.rescan();
        service
    }

    /// The outputs for the initial state (everything is "changed").
    pub fn start(&mut self) -> Outputs {
        self.emit(Vec::new())
    }

    /// Handles an input.
    pub fn handle(&mut self, input: Input, now: Instant) -> Outputs {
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
            Input::Audio(status) => self.audio_status = status,
            Input::PackagesChanged => self.rescan(),
            Input::Config(Ok(config)) => self.apply_config(*config),
            Input::Config(Err(e)) => {
                tracing::warn!("configuration not applied: {e}");
                self.config_error = Some(e);
            }
        }
        self.emit(notes)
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
        self.wallpaper = config.wallpaper;
        if *self.rgb != config.rgb {
            self.rgb = Arc::new(config.rgb);
        }
        self.config_error = None;
        self.rescan();
    }

    /// Re-reads the package directories and the sources of the active programs.
    fn rescan(&mut self) {
        let wallpaper_dirs = (self.search)(PackageKind::Wallpaper, &self.wallpaper.directories);
        let effect_dirs = (self.search)(PackageKind::Effect, &[]);
        let mut watch: Vec<PathBuf> = wallpaper_dirs.iter().chain(&effect_dirs).map(|d| d.path.clone()).collect();
        watch.sort();
        watch.dedup();
        self.watch_dirs = watch;
        self.wallpapers = Registry::scan(PackageKind::Wallpaper, &wallpaper_dirs);
        self.effects = Registry::scan(PackageKind::Effect, &effect_dirs);
        let keys: Vec<(PackageKind, String)> = self.programs.keys().cloned().collect();
        for key in keys {
            let fresh = self.build_program(key.0, &key.1);
            if let Some(old) = self.programs.get_mut(&key)
                && old.hash != fresh.hash
            {
                *old = Arc::new(fresh);
            }
        }
    }

    fn registry(&self, kind: PackageKind) -> &Registry {
        match kind {
            PackageKind::Wallpaper => &self.wallpapers,
            PackageKind::Effect => &self.effects,
        }
    }

    fn build_program(&self, kind: PackageKind, name: &str) -> Program {
        match self.registry(kind).get(name) {
            Some(pkg) => pkg.program(),
            None => Program::unavailable(kind, name, format!("there is no {} named '{name}'", kind.as_str())),
        }
    }

    fn program(&mut self, kind: PackageKind, name: &str) -> Arc<Program> {
        if let Some(p) = self.programs.get(&(kind, name.to_owned())) {
            return Arc::clone(p);
        }
        let p = Arc::new(self.build_program(kind, name));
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

    /// The wallpaper name and parameter layers of monitor `index`.
    fn wallpaper_for(&self, index: usize) -> (String, Layers<'_>) {
        let entry = self.wallpaper.monitors.iter().find(|m| m.monitor == index);
        let name = self
            .overrides
            .monitors
            .get(&index)
            .or(self.overrides.all.as_ref())
            .cloned()
            .or_else(|| entry.map(|e| e.wallpaper.clone()))
            .unwrap_or_else(|| self.wallpaper.default.clone());
        let mut layers = Vec::new();
        if let Some(global) = self.wallpaper.params.get(&name) {
            layers.push((format!("wallpaper.params.{name}"), global));
        }
        // Per monitor parameters belong to the wallpaper configured for that monitor; they do
        // not apply to a different wallpaper chosen at runtime.
        if let Some(e) = entry.filter(|e| e.wallpaper == name) {
            layers.push((format!("wallpaper.monitors[monitor = {index}].params"), &e.params));
        }
        (name, layers)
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
        if !self.wallpaper.enabled || self.monitors.is_empty() {
            return Vec::new();
        }
        let targets: Vec<(usize, SurfaceKey, Option<OrderedMonitor>, Option<PauseReason>)> = if self.wallpaper.span {
            vec![(0, SurfaceKey::Span, None, decision.span())]
        } else {
            self.monitors
                .iter()
                .map(|m| {
                    let pause = decision.monitors.get(m.index).copied().flatten();
                    (m.index, SurfaceKey::Monitor(m.info.id.clone()), Some(m.clone()), pause)
                })
                .collect()
        };
        targets
            .into_iter()
            .map(|(index, key, monitor, pause)| {
                let (name, layers) = self.wallpaper_for(index);
                let resolved = self.resolve_params(PackageKind::Wallpaper, &name, &layers);
                let program = self.program(PackageKind::Wallpaper, &name);
                let fps = program.fps.map_or(self.wallpaper.fps, |cap| cap.min(self.wallpaper.fps)).max(1);
                Assignment {
                    index,
                    key,
                    monitor,
                    params: resolved.packed(),
                    warnings: resolved.warnings,
                    program,
                    fps,
                    pause,
                }
            })
            .collect()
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
        if self.wallpaper.span {
            let bbox = bounding_box(self.monitors.iter().map(|m| m.info.rect));
            assignments.iter().find(|a| a.key == SurfaceKey::Span)?;
            return Some((SurfaceKey::Span, region_in(&monitor.info.rect, &bbox), note));
        }
        let a = assignments.iter().find(|a| a.index == monitor.index)?;
        Some((a.key.clone(), FULL_REGION, note))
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
        if self.rgb.source == RgbSource::Wallpaper
            && let Some((key, region, note)) = self.wallpaper_sample(assignments)
        {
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
        (Some(CanvasSource::Effect { program, params: Box::new(resolved.packed()), fps }), Value::Null, note)
    }

    /// Computes the desired outputs and emits what changed.
    fn emit(&mut self, mut notifications: Vec<Notification>) -> Outputs {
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
                program: Arc::clone(&a.program),
                params: a.params,
                fps: a.fps,
                paused: a.pause.is_some(),
                rgb_sample: sample.as_ref() == Some(&a.key),
            })
            .collect();
        let rgb = self.rgb.enabled.then(|| RgbPlan {
            config: Arc::clone(&self.rgb),
            canvas,
            fps: self.rgb.fps.max(1),
            flash: self.flash,
        });
        let plan = RenderPlan { render_scale: self.wallpaper.render_scale.clamp(0.1, 1.0), surfaces, rgb };

        // Only programs in use stay cached.
        let mut used: Vec<(PackageKind, String)> =
            plan.surfaces.iter().map(|s| (PackageKind::Wallpaper, s.program.name.clone())).collect();
        if let Some(CanvasSource::Effect { program, .. }) = plan.rgb.as_ref().and_then(|r| r.canvas.as_ref()) {
            used.push((PackageKind::Effect, program.name.clone()));
        }
        self.programs.retain(|k, _| used.contains(k));
        self.shader_errors.retain(|k, _| used.contains(k));
        if self.last_shader_error.as_ref().is_some_and(|(kind, name, _)| !used.contains(&(*kind, name.clone()))) {
            self.last_shader_error = None;
        }

        let audio = self.wallpaper.audio
            && (plan.surfaces.iter().any(|s| !s.paused && s.program.audio)
                || matches!(plan.rgb.as_ref().and_then(|r| r.canvas.as_ref()), Some(CanvasSource::Effect { program, .. }) if program.audio));

        let watch = self.watch_dirs.clone();

        let windows = WindowConfig {
            enabled: self.wallpaper.enabled,
            span: self.wallpaper.span,
            poll_coverage: self.wallpaper.enabled && self.wallpaper.pause_when_covered && self.daemon.is_none(),
            track_fullscreen: self.wallpaper.enabled && self.wallpaper.pause_on_fullscreen,
        };

        let wallpapers: Vec<(usize, String)> = assignments.iter().map(|a| (a.index, a.program.name.clone())).collect();
        if self.emitted.wallpapers.as_ref().is_some_and(|w| *w != wallpapers) {
            let list: Vec<Value> = wallpapers.iter().map(|(i, n)| json!({ "monitor": i, "name": n })).collect();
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
        if self.emitted.audio != Some(audio) {
            self.emitted.audio = Some(audio);
            out.audio = Some(audio);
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
        let response = match request {
            FxRequest::SetWallpaper { monitor, name } => self.set_wallpaper(monitor, name.trim()),
            FxRequest::SetEffect { name } => self.set_effect(name.trim()),
            FxRequest::SetPaused { paused } => {
                self.overrides.paused = paused;
                Response::Ok {
                    message: Some(if paused {
                        "wallpapers paused until `tesserac fx resume` or a restart (not saved; RGB lighting keeps \
                         running)"
                            .to_owned()
                    } else {
                        "wallpapers resumed".to_owned()
                    }),
                }
            }
            FxRequest::ListWallpapers => {
                self.rescan();
                let in_use: Vec<(usize, String)> = self.emitted.wallpapers.clone().unwrap_or_default();
                Response::Json {
                    value: self.wallpapers.list_json(|name| {
                        json!(in_use.iter().filter(|(_, n)| n == name).map(|(i, _)| *i).collect::<Vec<_>>())
                    }),
                }
            }
            FxRequest::ListEffects => {
                self.rescan();
                let active = self.emitted.effect.clone().flatten();
                Response::Json {
                    value: self.effects.list_json(|name| json!(active.as_deref() == Some(name) && self.rgb.enabled)),
                }
            }
            FxRequest::ListDevices => Response::Json { value: json!(info.telemetry.devices) },
            FxRequest::Status => Response::Json { value: self.status(info) },
            FxRequest::Ping => Response::pong(),
            FxRequest::Subscribe => Response::error("subscribe is handled by the IPC transport"),
        };
        let outputs = self.emit(Vec::new());
        (response, outputs)
    }

    fn known_names(registry: &Registry) -> String {
        registry.entries().map(|e| e.package.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    fn set_wallpaper(&mut self, monitor: Option<usize>, name: &str) -> Response {
        self.rescan();
        let Some(pkg) = self.wallpapers.get(name) else {
            return Response::error(format!(
                "there is no wallpaper named '{name}' (available: {})",
                Self::known_names(&self.wallpapers)
            ));
        };
        if let Some(e) = &pkg.error {
            return Response::error(format!("wallpaper '{name}' is invalid: {e}"));
        }
        let target = match monitor {
            Some(_) if self.wallpaper.span => {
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
        }
        Response::Ok { message: Some(message) }
    }

    fn set_effect(&mut self, name: &str) -> Response {
        self.rescan();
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

    fn program_error(&self, program: &Program) -> Option<String> {
        program
            .error()
            .map(str::to_owned)
            .or_else(|| self.shader_errors.get(&(program.kind, program.name.clone())).map(|(_, m)| m.clone()))
    }

    /// The `Status` response.
    #[must_use]
    pub fn status(&mut self, info: &RuntimeInfo) -> Value {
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
                    "wallpaper": a.program.name,
                    "origin": a.program.origin,
                    "paused": a.pause.is_some(),
                    "pause_reason": a.pause,
                    "target_fps": a.fps,
                    "fps": t.map(|t| t.fps),
                    "frame_ms": t.map(|t| t.frame_ms),
                    "resolution": t.map(|t| [t.width, t.height]),
                    "frames": t.map(|t| t.frames),
                    "error": self.program_error(&a.program),
                    "param_warnings": a.warnings,
                })
            })
            .collect();
        let (canvas, off_reason, rgb_note) =
            if self.rgb.enabled { self.rgb_canvas(&decision, &assignments) } else { (None, Value::Null, None) };
        let (effective_source, effect_error) = match &canvas {
            Some(CanvasSource::Effect { program, .. }) => ("effect", self.program_error(program)),
            Some(CanvasSource::Wallpaper { .. }) => ("wallpaper", None),
            None => ("off", None),
        };
        json!({
            "version": tessera_common::version(),
            "config": { "path": self.config_path.display().to_string(), "error": self.config_error },
            "daemon_connected": self.daemon.is_some(),
            "wallpaper": {
                "enabled": self.wallpaper.enabled,
                "span": self.wallpaper.span,
                "fps": self.wallpaper.fps,
                "render_scale": self.wallpaper.render_scale,
                "manual_pause": self.overrides.paused,
                "runtime_override": self.overrides.all.is_some() || !self.overrides.monitors.is_empty(),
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
            "gpu": telemetry.gpu,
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

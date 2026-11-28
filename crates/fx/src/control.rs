//! The controller thread and the platform independent service threads.
//!
//! * The **controller** owns the [`Service`] and is the only thread that mutates it. Every other
//!   thread talks to it through a single channel of [`ControlEvent`]s; IPC requests carry a
//!   oneshot sender for the reply. The controller applies [`Outputs`] through the [`Platform`]
//!   trait (render plan, window configuration, audio capture) and broadcasts notifications.
//! * The **IPC thread** runs the `tessera-ipc` server on a tokio `current_thread` runtime and
//!   forwards requests to the controller.
//! * The **daemon subscriber** keeps a subscription to the window manager (reconnecting with
//!   0.5 s → 5 s backoff) and forwards its snapshots.
//! * File watchers (the configuration files, the package search directories) post change
//!   events; see [`crate::watch`].
//! * Helper threads do the file system work of the controller, which never waits for a file or
//!   directory the user chose (it may lie on a network drive that is away): loading the
//!   configuration ([`ControlEvent::ConfigLoaded`]), scanning and watching the packages and
//!   reading the versions of image and video files ([`crate::offload`]).

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_ipc::{Client, FxRequest, Notification, Reply, Request, Response, SERVICE_DAEMON, SERVICE_FX};
use tokio::sync::{broadcast, oneshot};

use crate::audio::SharedAudio;
use crate::homelab::HomelabRun;
use crate::lyrics::LyricsRun;
use crate::plan::{RenderPlan, SharedTelemetry, WindowConfig};
use crate::service::{DaemonUpdate, Input, Outputs, RuntimeInfo, Service};
use crate::watch::PackageWatcher;

/// How long an IPC request may wait for the controller.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a request that names or lists packages waits for the package scan it started (a
/// package directory on a network drive that is away); then it is answered from the last scan.
const SCAN_WAIT: Duration = Duration::from_secs(2);
/// First reconnect delay of the daemon subscription.
const DAEMON_BACKOFF_MIN: Duration = Duration::from_millis(500);
/// Longest reconnect delay of the daemon subscription.
const DAEMON_BACKOFF_MAX: Duration = Duration::from_secs(5);

/// Messages to the controller.
#[derive(Debug)]
pub enum ControlEvent {
    /// An IPC request and where to send the response.
    Request(FxRequest, oneshot::Sender<Response>),
    /// A state machine input.
    Input(Input),
    /// A configuration file changed (it is loaded on a helper thread).
    ConfigChanged,
    /// The configuration was loaded after [`ControlEvent::ConfigChanged`]: what to run with and,
    /// if the files could not be applied as they are, the error.
    ConfigLoaded(Box<tessera_config::LoadedConfig>, Option<String>),
    /// Stop the controller.
    Shutdown,
}

/// The platform side of the controller's outputs.
pub trait Platform {
    /// A new render plan for the render thread.
    fn plan(&mut self, plan: RenderPlan);
    /// A new window configuration for the UI thread.
    fn windows(&mut self, config: WindowConfig);
    /// Start or stop audio capture.
    fn audio(&mut self, enabled: bool);
    /// The output device to capture (`[wallpaper] audio_device`, trimmed; empty = the default
    /// one), given before [`Self::audio`]. A running capture restarts with a new one. Platforms
    /// that cannot choose a device ignore it.
    fn audio_device(&mut self, device: &str) {
        let _ = device;
    }
    /// "Retry now" for the RGB device of this name (`None`: every device with a problem).
    /// Platforms without RGB ignore it.
    fn rgb_retry(&mut self, device: Option<&str>) {
        let _ = device;
    }
    /// Start, change, pause or stop (`None`) the lyrics source of the lyrics widgets. Platforms
    /// without a media session ignore it.
    fn lyrics(&mut self, run: Option<LyricsRun>) {
        let _ = run;
    }
    /// Start, change, pause or stop (`None`) the source of the status tiles. Platforms without
    /// HTTP ignore it.
    fn homelab(&mut self, run: Option<HomelabRun>) {
        let _ = run;
    }
}

/// Loads the configuration for a reload, like [`tessera_config::load_with_fallback`]: the
/// configuration to run with and, if the files could not be applied as they are, the error.
/// Called on a helper thread.
pub type ConfigLoader = Arc<dyn Fn() -> (Box<tessera_config::LoadedConfig>, Option<String>) + Send + Sync>;

/// The standard loader: [`tessera_config::load_with_fallback`] with an optional explicit user file.
#[must_use]
pub fn standard_loader(user: Option<PathBuf>) -> ConfigLoader {
    Arc::new(move || {
        let (loaded, error) = tessera_config::load_with_fallback(user.as_deref());
        for w in &loaded.warnings {
            tracing::warn!("configuration: {w}");
        }
        (Box::new(loaded), error)
    })
}

/// A request waiting for the package scan it started (see [`Service::scan_for`]).
struct Parked {
    request: FxRequest,
    reply: oneshot::Sender<Response>,
    generation: u64,
    until: Instant,
}

/// The controller thread's state.
pub struct Controller<P: Platform> {
    service: Service,
    events: Receiver<ControlEvent>,
    sender: Sender<ControlEvent>,
    platform: P,
    notifications: broadcast::Sender<Notification>,
    telemetry: SharedTelemetry,
    audio: SharedAudio,
    loader: ConfigLoader,
    /// The thread that loads the configuration (started with the first reload).
    config_jobs: Option<Sender<()>>,
    package_watcher: Option<PackageWatcher>,
    watched_dirs: Vec<PathBuf>,
    /// When the wallpaper schedule changes next ([`Input::Tick`] is handled then).
    deadline: Option<Instant>,
    /// Requests waiting for a package scan (answered in order).
    parked: Vec<Parked>,
}

impl<P: Platform> std::fmt::Debug for Controller<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller").field("service", &self.service).finish_non_exhaustive()
    }
}

impl<P: Platform> Controller<P> {
    /// Creates the controller. `sender` must belong to the same channel as `events`; it is
    /// used by the package file watcher.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        service: Service,
        events: Receiver<ControlEvent>,
        sender: Sender<ControlEvent>,
        platform: P,
        notifications: broadcast::Sender<Notification>,
        telemetry: SharedTelemetry,
        audio: SharedAudio,
        loader: ConfigLoader,
    ) -> Self {
        Self {
            service,
            events,
            sender,
            platform,
            notifications,
            telemetry,
            audio,
            loader,
            config_jobs: None,
            package_watcher: None,
            watched_dirs: Vec::new(),
            deadline: None,
            parked: Vec::new(),
        }
    }

    /// Runs until [`ControlEvent::Shutdown`] or until every sender is gone. Between events
    /// the thread sleeps; it only wakes up by itself when the wallpaper schedule changes or a
    /// request stops waiting for a package scan.
    pub fn run(mut self) {
        let sender = self.sender.clone();
        self.service.work_in_background(move |input| {
            // Fails only while shutting down.
            let _ = sender.send(ControlEvent::Input(input));
        });
        let outputs = self.service.start();
        self.apply(outputs);
        loop {
            let wake = self.parked.iter().map(|p| p.until).chain(self.deadline).min();
            let event = match wake {
                Some(at) => match self.events.recv_deadline(at) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => {
                        let now = Instant::now();
                        self.answer_parked(now);
                        if self.deadline.is_none_or(|d| d > now) {
                            continue;
                        }
                        tracing::debug!("wallpaper schedule changes");
                        ControlEvent::Input(Input::Tick)
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match self.events.recv() {
                    Ok(event) => event,
                    Err(_) => break,
                },
            };
            if !self.step(event) {
                break;
            }
        }
        tracing::debug!("controller stopped");
    }

    /// Handles one event; returns `false` to stop.
    pub fn step(&mut self, event: ControlEvent) -> bool {
        let outputs = match event {
            ControlEvent::Request(request, reply) => match self.service.scan_for(&request) {
                // A request that names or lists packages waits for the scan it started (a
                // package installed just before is found), without blocking the controller.
                Some(generation) => {
                    let until = Instant::now() + SCAN_WAIT;
                    self.parked.push(Parked { request, reply, generation, until });
                    return true;
                }
                None => self.answer(request, reply),
            },
            ControlEvent::Input(Input::PackagesChanged) => {
                tracing::debug!("package files changed; rescanning");
                // A search directory that appeared (or vanished) needs a different watch.
                if self.package_watcher.as_ref().is_some_and(PackageWatcher::layout_changed) {
                    let dirs = self.watched_dirs.clone();
                    self.watch_packages(&dirs);
                }
                self.service.handle(Input::PackagesChanged, Instant::now())
            }
            ControlEvent::Input(input) => self.service.handle(input, Instant::now()),
            ControlEvent::ConfigChanged => {
                tracing::info!("configuration changed; reloading");
                self.load_config();
                return true;
            }
            ControlEvent::ConfigLoaded(loaded, error) => {
                let result = match error {
                    None => Ok(loaded),
                    // The machine policy locks more than before: what can be applied is applied
                    // with its locks (fail closed), as in the daemon.
                    Some(e) if !loaded.locks_beyond(self.service.locked_keys()).is_empty() => {
                        tracing::error!("configuration not applied completely: {e}");
                        Ok(loaded)
                    }
                    Some(e) => {
                        tracing::error!("configuration not applied (keeping the previous one): {e}");
                        Err(e)
                    }
                };
                let result = result.map(|loaded| {
                    self.service.set_locked_keys(loaded.runtime_locked_keys());
                    Box::new(loaded.config)
                });
                self.service.handle(Input::Config(result), Instant::now())
            }
            ControlEvent::Shutdown => return false,
        };
        self.apply(outputs);
        self.answer_parked(Instant::now());
        true
    }

    /// Answers a request.
    fn answer(&mut self, request: FxRequest, reply: oneshot::Sender<Response>) -> Outputs {
        let info = RuntimeInfo { telemetry: self.telemetry.get(), audio: self.audio.get() };
        let (response, outputs) = self.service.request(request, &info);
        // The client may have given up (timeout); that is not an error here.
        let _ = reply.send(response);
        outputs
    }

    /// Answers the parked requests whose scan arrived or that waited long enough.
    fn answer_parked(&mut self, now: Instant) {
        while let Some(i) = self.parked.iter().position(|p| self.service.has_scan(p.generation) || p.until <= now) {
            let p = self.parked.remove(i);
            if !self.service.has_scan(p.generation) {
                tracing::debug!("the package scan takes long; answering from the last one");
            }
            let outputs = self.answer(p.request, p.reply);
            self.apply(outputs);
        }
    }

    fn apply(&mut self, outputs: Outputs) {
        if let Some(windows) = outputs.windows {
            self.platform.windows(windows);
        }
        if let Some(plan) = outputs.plan {
            self.platform.plan(plan);
        }
        if let Some(device) = outputs.audio_device {
            self.platform.audio_device(&device);
        }
        if let Some(audio) = outputs.audio {
            self.platform.audio(audio);
        }
        if let Some(lyrics) = outputs.lyrics {
            self.platform.lyrics(lyrics);
        }
        if let Some(homelab) = outputs.homelab {
            self.platform.homelab(homelab);
        }
        if let Some(device) = outputs.rgb_retry {
            self.platform.rgb_retry(device.as_deref());
        }
        if let Some(dirs) = outputs.watch {
            self.watch_packages(&dirs);
        }
        for n in outputs.notifications {
            tracing::debug!(event = %n.event, "notification");
            // An error only means that nobody is subscribed.
            let _ = self.notifications.send(n);
        }
        self.deadline = self.service.next_wake().map(|d| Instant::now() + d);
    }

    /// Loads the configuration on the loader thread, which posts
    /// [`ControlEvent::ConfigLoaded`]; changes that come while it loads make one more load.
    fn load_config(&mut self) {
        if let Some(jobs) = &self.config_jobs
            && jobs.send(()).is_ok()
        {
            return;
        }
        let (tx, rx) = crossbeam_channel::unbounded::<()>();
        let (loader, controller) = (Arc::clone(&self.loader), self.sender.clone());
        let spawned = std::thread::Builder::new().name("fx-config".into()).spawn(move || {
            while rx.recv().is_ok() {
                while rx.try_recv().is_ok() {}
                let (loaded, error) = loader();
                if controller.send(ControlEvent::ConfigLoaded(loaded, error)).is_err() {
                    return;
                }
            }
        });
        match spawned {
            Ok(_) => {
                let _ = tx.send(());
                self.config_jobs = Some(tx);
            }
            Err(e) => tracing::error!("cannot start the configuration loader; configuration not reloaded: {e}"),
        }
    }

    fn watch_packages(&mut self, dirs: &[PathBuf]) {
        self.package_watcher = None;
        self.watched_dirs = dirs.to_vec();
        if dirs.is_empty() {
            return;
        }
        let sender = self.sender.clone();
        match PackageWatcher::new(dirs, move || {
            // Fails only while shutting down.
            let _ = sender.send(ControlEvent::Input(Input::PackagesChanged));
        }) {
            Ok(w) => {
                tracing::debug!(?dirs, "watching package directories for hot reload");
                self.package_watcher = Some(w);
            }
            Err(e) => tracing::warn!("cannot watch package directories (hot reload disabled): {e}"),
        }
    }
}

/// Watches the configuration files and posts [`ControlEvent::ConfigChanged`] (debounced). The
/// returned watcher must be kept alive; `None` means the files cannot be watched (logged).
#[must_use]
pub fn watch_config(files: &[PathBuf], controller: Sender<ControlEvent>) -> Option<notify::RecommendedWatcher> {
    match tessera_config::watch::watch_files(files, move || {
        let _ = controller.send(ControlEvent::ConfigChanged);
    }) {
        Ok(w) => Some(w),
        Err(e) => {
            tracing::warn!("cannot watch the configuration (changes need a restart): {e}");
            None
        }
    }
}

/// Routes an IPC request: `Subscribe` and `Ping` are answered directly, everything else is
/// forwarded to the controller and awaited (with a timeout, so a stuck controller cannot hang
/// clients).
pub async fn route_request(request: FxRequest, controller: Sender<ControlEvent>) -> Reply {
    match request {
        FxRequest::Subscribe => Reply::Subscribe,
        FxRequest::Ping => Reply::Response(Response::pong(tessera_common::display_version())),
        other => {
            let (tx, rx) = oneshot::channel();
            if controller.send(ControlEvent::Request(other, tx)).is_err() {
                return Reply::Response(Response::error("tessera-fx is shutting down"));
            }
            match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
                Ok(Ok(response)) => Reply::Response(response),
                Ok(Err(_)) => Reply::Response(Response::error("tessera-fx is shutting down")),
                Err(_) => Reply::Response(Response::error("tessera-fx did not answer in time")),
            }
        }
    }
}

/// Spawns the IPC server thread. It serves until `shutdown` fires; if the server fails (for
/// example because the pipe cannot be created) it is restarted with a growing delay.
pub fn spawn_ipc(
    controller: Sender<ControlEvent>,
    notifications: broadcast::Sender<Notification>,
    shutdown: oneshot::Receiver<()>,
) -> io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name("fx-ipc".into()).spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                tracing::error!("cannot start the IPC runtime: {e}");
                return;
            }
        };
        runtime.block_on(async move {
            let serve_forever = async {
                let mut delay = Duration::from_secs(1);
                loop {
                    let tx = controller.clone();
                    let result = tessera_ipc::serve::<FxRequest, _, _>(
                        SERVICE_FX,
                        move |request| route_request(request, tx.clone()),
                        notifications.clone(),
                    )
                    .await;
                    if let Err(e) = result {
                        tracing::error!("IPC server failed: {e}; restarting in {delay:?}");
                    }
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(Duration::from_secs(30));
                }
            };
            tokio::select! {
                () = serve_forever => {}
                _ = shutdown => tracing::debug!("IPC server stopped"),
            }
        });
    })
}

/// Doubles a reconnect delay up to the maximum.
#[must_use]
pub fn next_backoff(current: Duration) -> Duration {
    (current * 2).clamp(DAEMON_BACKOFF_MIN, DAEMON_BACKOFF_MAX)
}

/// Spawns the daemon subscriber. The thread blocks in reads while connected and sleeps between
/// reconnect attempts; it is not joined at exit (it holds no resources that need cleanup).
pub fn spawn_daemon_subscriber(controller: Sender<ControlEvent>, stop: Arc<AtomicBool>) -> io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name("fx-daemon".into()).spawn(move || {
        let mut backoff = DAEMON_BACKOFF_MIN;
        while !stop.load(Ordering::Relaxed) {
            let mut connected = false;
            let result = subscribe_once(&controller, &mut connected);
            if connected {
                backoff = DAEMON_BACKOFF_MIN;
                if controller.send(ControlEvent::Input(Input::Daemon(DaemonUpdate::Disconnected))).is_err() {
                    return;
                }
            }
            match result {
                Ok(()) => tracing::info!("window manager connection closed"),
                Err(e) if connected => tracing::info!("window manager connection lost: {e}"),
                Err(e) => tracing::trace!("window manager not reachable: {e}"),
            }
            std::thread::sleep(backoff);
            backoff = next_backoff(backoff);
        }
    })
}

fn subscribe_once(controller: &Sender<ControlEvent>, connected: &mut bool) -> Result<(), String> {
    let timeout = Duration::from_secs(1);
    // Subscribe first, then fetch the full state: no change can fall between the two.
    let subscription = Client::connect(SERVICE_DAEMON, timeout)
        .and_then(|c| c.subscribe(&Request::Subscribe))
        .map_err(|e| e.to_string())?;
    let mut client = Client::connect(SERVICE_DAEMON, timeout).map_err(|e| e.to_string())?;
    let state = match client.request(&Request::State).map_err(|e| e.to_string())? {
        Response::State { state } => state,
        other => return Err(format!("unexpected response to state request: {other:?}")),
    };
    drop(client);
    *connected = true;
    tracing::info!("connected to the window manager");
    let send = |event: String, state| {
        controller.send(ControlEvent::Input(Input::Daemon(DaemonUpdate::State { event, state }))).is_ok()
    };
    if !send("state".into(), state) {
        return Ok(());
    }
    for notification in subscription {
        let notification = notification.map_err(|e| e.to_string())?;
        if let Some(state) = notification.state
            && !send(notification.event, Box::new(state))
        {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::package::{Origin, SearchDir};
    use crate::service::SearchFn;

    #[derive(Default, Clone)]
    struct Recorder(Arc<Mutex<Vec<String>>>);

    impl Platform for Recorder {
        fn plan(&mut self, plan: RenderPlan) {
            let names: Vec<String> =
                plan.surfaces.iter().filter_map(|s| s.program.as_ref()).map(|p| p.name.clone()).collect();
            self.0.lock().unwrap().push(format!("plan {}", names.join(",")));
        }
        fn windows(&mut self, config: WindowConfig) {
            self.0.lock().unwrap().push(format!("windows {}", config.enabled));
        }
        fn audio(&mut self, enabled: bool) {
            self.0.lock().unwrap().push(format!("audio {enabled}"));
        }
    }

    fn controller(
        config: &str,
        loader: ConfigLoader,
    ) -> (Controller<Recorder>, Sender<ControlEvent>, Recorder, broadcast::Receiver<Notification>) {
        let cfg = tessera_config::parse_str(config, "test").unwrap();
        let search: SearchFn = Arc::new(|kind, _| {
            vec![SearchDir {
                path: PathBuf::from("/nonexistent/tessera-test").join(kind.dir_name()),
                origin: Origin::User,
            }]
        });
        let service = Service::new(&cfg, "tessera.toml".into(), None, search);
        let (tx, rx) = crossbeam_channel::unbounded();
        let (ntx, nrx) = broadcast::channel(16);
        let recorder = Recorder::default();
        let ctl = Controller::new(
            service,
            rx,
            tx.clone(),
            recorder.clone(),
            ntx,
            SharedTelemetry::default(),
            SharedAudio::default(),
            loader,
        );
        (ctl, tx, recorder, nrx)
    }

    #[test]
    fn requests_round_trip_through_the_controller_thread() {
        let (ctl, tx, recorder, mut notifications) =
            controller("[wallpaper]\nenabled = true\n", Arc::new(|| (loaded("", &[]), Some("unused".into()))));
        let handle = std::thread::spawn(move || ctl.run());
        tx.send(ControlEvent::Input(Input::Monitors(vec![tessera_core::MonitorInfo {
            id: "M".into(),
            name: "M".into(),
            serial: String::new(),
            rect: tessera_core::Rect::new(0, 0, 100, 100),
            work_area: tessera_core::Rect::new(0, 0, 100, 100),
            dpi: 96,
            primary: true,
        }])))
        .unwrap();

        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let reply = runtime
            .block_on(route_request(FxRequest::SetWallpaper { monitor: Some(0), name: "plasma".into() }, tx.clone()));
        assert!(matches!(reply, Reply::Response(Response::Ok { .. })), "{reply:?}");
        let reply = runtime.block_on(route_request(FxRequest::Status, tx.clone()));
        let Reply::Response(Response::Json { value }) = reply else { panic!("{reply:?}") };
        assert_eq!(value["wallpaper"]["monitors"][0]["wallpaper"], "plasma");
        assert!(matches!(runtime.block_on(route_request(FxRequest::Subscribe, tx.clone())), Reply::Subscribe));
        let reply = runtime.block_on(route_request(FxRequest::Ping, tx.clone()));
        let Reply::Response(Response::Pong { version, .. }) = reply else { panic!("{reply:?}") };
        assert_eq!(version, tessera_common::display_version());

        tx.send(ControlEvent::Shutdown).unwrap();
        handle.join().unwrap();
        let log = recorder.0.lock().unwrap().clone();
        // Nothing is emitted before the first package scan (on the scanner thread); whether the
        // monitors arrive before it decides whether an empty plan comes first.
        let plans: Vec<&str> =
            log.iter().map(String::as_str).filter(|e| e.starts_with("plan") && *e != "plan ").collect();
        assert_eq!(log.first().map(String::as_str), Some("windows true"), "{log:?}");
        assert!(log.iter().any(|e| e == "audio false"), "{log:?}");
        assert_eq!(plans, ["plan aurora", "plan plasma"], "{log:?}");
        assert_eq!(notifications.try_recv().unwrap().event, "wallpaper-changed");

        // After shutdown, requests fail cleanly instead of hanging.
        let reply = runtime.block_on(route_request(FxRequest::Status, tx));
        assert!(matches!(reply, Reply::Response(Response::Error { .. })), "{reply:?}");
    }

    /// A loaded configuration as the loader returns it.
    fn loaded(text: &str, locked_keys: &[&str]) -> Box<tessera_config::LoadedConfig> {
        let user = PathBuf::from("tessera.toml");
        Box::new(tessera_config::LoadedConfig {
            config: tessera_config::parse_str(text, "t").unwrap(),
            path: user.clone(),
            user_file_exists: true,
            files: vec![user.clone()],
            sources: tessera_config::Sources { machine_defaults: None, user, policy: None },
            locked_keys: locked_keys.iter().map(|k| (*k).to_owned()).collect(),
            appended_keys: Vec::new(),
            warnings: Vec::new(),
        })
    }

    /// A reload: the configuration is loaded on the loader thread, which hands it back.
    fn reload(ctl: &mut Controller<Recorder>) -> bool {
        assert!(ctl.step(ControlEvent::ConfigChanged));
        let event = ctl.events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(event, ControlEvent::ConfigLoaded(..)), "{event:?}");
        ctl.step(event)
    }

    #[test]
    fn config_reload_uses_the_loader_and_keeps_old_config_on_error() {
        let loads = Arc::new(Mutex::new(vec![
            (loaded("", &[]), Some("broken".to_owned())),
            (loaded("[wallpaper]\nenabled = true\n", &[]), None),
        ]));
        let l = Arc::clone(&loads);
        let (mut ctl, _tx, recorder, _n) = controller("", Arc::new(move || l.lock().unwrap().remove(0)));
        let outputs = ctl.service.start();
        ctl.apply(outputs);
        assert!(reload(&mut ctl));
        assert_eq!(recorder.0.lock().unwrap().len(), 3, "an invalid configuration changes nothing");
        assert!(reload(&mut ctl));
        assert!(recorder.0.lock().unwrap().contains(&"windows true".to_owned()));
        assert!(!ctl.step(ControlEvent::Shutdown));
    }

    #[test]
    fn a_policy_that_cannot_be_applied_is_enforced_at_reload() {
        // N9 (phase 2, attempt 3): the FX service fails closed like the daemon.
        let loads = Arc::new(Mutex::new(vec![(loaded("", &["rgb.effect"]), Some("broken policy".to_owned()))]));
        let l = Arc::clone(&loads);
        let (mut ctl, _tx, _recorder, _n) = controller("", Arc::new(move || l.lock().unwrap().remove(0)));
        let outputs = ctl.service.start();
        ctl.apply(outputs);
        assert!(ctl.service.locked_keys().is_empty());
        assert!(reload(&mut ctl));
        assert_eq!(ctl.service.locked_keys(), ["rgb.effect"], "the new lock applies although the files are broken");
    }

    #[test]
    fn requests_that_change_locked_settings_are_refused() {
        // N9 (phase 2, attempt 3): FX requests are checked against the policy like commands.
        let (mut ctl, _tx, _recorder, _n) = controller("", Arc::new(|| (loaded("", &[]), None)));
        let info = crate::service::RuntimeInfo::default();
        let refused =
            |response: &Response| matches!(response, Response::Error { message } if message.contains("locked"));
        ctl.service.set_locked_keys(vec!["rgb.effect".into(), "wallpaper".into()]);
        for request in [
            FxRequest::SetEffect { name: "spectrum".into() },
            FxRequest::SetWallpaper { monitor: None, name: "plasma".into() },
            FxRequest::SetWallpaper { monitor: Some(0), name: "plasma".into() },
            FxRequest::SetPaused { paused: true },
        ] {
            let (response, _) = ctl.service.request(request.clone(), &info);
            assert!(refused(&response), "{request:?}: {response:?}");
        }
        for request in [FxRequest::SetPaused { paused: false }, FxRequest::ListEffects, FxRequest::Ping] {
            let (response, _) = ctl.service.request(request.clone(), &info);
            assert!(!refused(&response), "{request:?}: {response:?}");
        }
        ctl.service.set_locked_keys(vec!["wallpaper.fps".into()]);
        let (response, _) = ctl.service.request(FxRequest::SetPaused { paused: true }, &info);
        assert!(!refused(&response), "another key of the section is locked: {response:?}");
    }

    /// A clock whose time the test sets; every wall time is "10 ms away".
    #[derive(Clone)]
    struct TestClock(Arc<Mutex<crate::playlist::LocalTime>>);

    impl crate::playlist::LocalClock for TestClock {
        fn now(&self) -> crate::playlist::LocalTime {
            *self.0.lock().unwrap()
        }
        fn until(&self, _at: crate::playlist::WallTime) -> Duration {
            Duration::from_millis(10)
        }
    }

    #[test]
    fn the_controller_wakes_up_for_schedule_changes() {
        let config = "[wallpaper]\nenabled = true\n\
                      [[wallpaper.schedule]]\nplaylist = [\"plasma\", \"waves\"]\ninterval_minutes = 1\n";
        let (mut ctl, tx, recorder, _n) = controller(config, Arc::new(|| (loaded("", &[]), Some("unused".into()))));
        let minute = |m: u32| crate::playlist::LocalTime::from_civil(2026, 10, 14, m * 60_000).unwrap();
        let clock = TestClock(Arc::new(Mutex::new(minute(0))));
        ctl.service.set_clock(Box::new(clock.clone()));
        let handle = std::thread::spawn(move || ctl.run());
        tx.send(ControlEvent::Input(Input::Monitors(vec![tessera_core::MonitorInfo {
            id: "M".into(),
            name: "M".into(),
            serial: String::new(),
            rect: tessera_core::Rect::new(0, 0, 100, 100),
            work_area: tessera_core::Rect::new(0, 0, 100, 100),
            dpi: 96,
            primary: true,
        }])))
        .unwrap();
        let seen = |entry: &str| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if recorder.0.lock().unwrap().iter().any(|e| e == entry) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };
        assert!(seen("plan plasma"), "{:?}", recorder.0.lock().unwrap());
        // The next playlist step comes without any event from outside.
        *clock.0.lock().unwrap() = minute(1);
        assert!(seen("plan waves"), "{:?}", recorder.0.lock().unwrap());
        tx.send(ControlEvent::Shutdown).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn backoff_grows_to_five_seconds() {
        let mut d = DAEMON_BACKOFF_MIN;
        let mut seen = vec![d];
        for _ in 0..6 {
            d = next_backoff(d);
            seen.push(d);
        }
        assert_eq!(seen[1], Duration::from_secs(1));
        assert_eq!(*seen.last().unwrap(), Duration::from_secs(5));
    }
}

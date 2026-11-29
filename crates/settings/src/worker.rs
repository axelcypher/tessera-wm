//! Background work, so the user interface never waits. Results arrive as [`Event`]s; after each
//! one the worker asks the UI to repaint (the UI does not repaint on its own otherwise).
//!
//! Two threads share the work:
//!
//! * the *file* thread reads and saves the configuration file and the machine files, in the
//!   order the jobs were sent. A save therefore never waits for the daemon (starting or stopping
//!   it can take seconds);
//! * the *daemon* thread does IPC, starts and stops the daemon, lists packages and the
//!   recognised USB devices and runs the komorebi migration. Every few seconds, also while
//!   other jobs keep it busy, it checks whether the daemon runs and reports only changes; a
//!   request that finds the daemon gone reports that at once.
//!
//! Changes of the configuration file are reported by a file watcher (no polling).
//!
//! When the worker is finished ([`Worker::finish`], also when it is dropped), the file thread
//! completes the jobs already sent (a save in progress is written completely) before the
//! application exits.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use tessera_core::StateSnapshot;

use crate::backend::config::{self as adapter, FileWatch, KomorebiFiles, Layers, MigrationPreview};
use crate::backend::ipc::{self, DaemonStatus, PackageKind};
use crate::packages::{self, Packages};
use crate::storage::{self, DiskState, Fingerprint, StorageError};

/// How often the daemon status is checked.
const PING_INTERVAL: Duration = Duration::from_secs(4);
/// How long to wait for the daemon after starting or stopping it.
const START_STOP_TIMEOUT: Duration = Duration::from_secs(6);

/// Why a command is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandReason {
    /// Reload after saving.
    Reload,
    /// Requested by the user.
    User,
}

/// Why the file is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadReason {
    /// The watcher reported a change.
    Changed,
    /// The user asked to reload.
    Reload,
    /// The save was refused because of a conflict; resolve it.
    Conflict,
}

/// Work for the background thread.
#[derive(Debug, Clone)]
pub enum Job {
    /// Check whether the daemon runs (always reports).
    Ping,
    /// Fetch the window manager state.
    FetchState,
    /// Run a daemon command.
    Command {
        /// The command line.
        command: String,
        /// Why.
        reason: CommandReason,
    },
    /// Save the configuration.
    Save {
        /// The file.
        path: PathBuf,
        /// The new content.
        text: String,
        /// Write a byte order mark.
        bom: bool,
        /// The version the edit is based on.
        expected: Fingerprint,
    },
    /// Read the configuration file.
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        reason: ReadReason,
    },
    /// Re-read the machine defaults and policy.
    Layers {
        /// The user file they apply to.
        path: PathBuf,
    },
    /// List wallpaper and effect packages.
    Packages {
        /// Additional wallpaper directories from the configuration.
        extra_dirs: Vec<PathBuf>,
    },
    /// Start the daemon.
    StartDaemon {
        /// `--config` argument.
        config: Option<PathBuf>,
    },
    /// Stop the daemon.
    StopDaemon,
    /// Ask the daemon for the status of the community rules.
    CommunityStatus,
    /// Ask the daemon what it does with the desktop icons.
    DesktopIconsStatus,
    /// Ask the daemon to check for a new version of the community rules now.
    UpdateCommunityRules,
    /// Read the cached community rules (the list on the rules page).
    CommunityList {
        /// The cache file.
        cache: PathBuf,
    },
    /// Ask the FX service for the RGB canvas (the device layout and its live colours).
    RgbPreview,
    /// "Retry now" for an RGB device (`None`: every device with a problem).
    RgbRetry {
        /// The device's name as the FX service reports it.
        device: Option<String>,
    },
    /// List the recognised USB devices, for the `match` of USB RGB devices (only reads the
    /// device lists, see [`crate::backend::usb`]).
    UsbDevices,
    /// Look for a scheduled task that starts Tessera elevated at sign-in (only reads the Task
    /// Scheduler).
    ElevatedTask,
    /// Ask the daemon for the status of the automatic updates.
    UpdateStatus,
    /// Ask the daemon to look for a new version of Tessera now.
    CheckForUpdate,
    /// Ask the daemon to install the version the user confirmed.
    InstallUpdate {
        /// The version (`0.2.1`).
        version: String,
    },
    /// The entries of Tessera's app list for Castellan and whether each one is in the Credential
    /// Manager (the area "Credentials").
    Credentials {
        /// The configuration file the list is built from.
        config: PathBuf,
    },
    /// Store a value typed for an entry of the app list (only a name of the list of `config` is
    /// written, see [`crate::credentials::store`]); the rows are checked again afterwards.
    StoreCredential {
        /// The configuration file the list is built from.
        config: PathBuf,
        /// The entry's name.
        target: String,
        /// The value (never shown, wiped when dropped).
        value: crate::credentials::SecretValue,
    },
    /// Convert a komorebi configuration and/or a yasb bar.
    Migrate {
        /// The komorebi and yasb files (boxed: they are large).
        files: Box<KomorebiFiles>,
        /// The configuration file the result is meant for.
        target: PathBuf,
    },
}

/// Results of the background thread.
#[derive(Debug, Clone)]
pub enum Event {
    /// The daemon status (sent on change and after [`Job::Ping`]).
    Status(DaemonStatus),
    /// Result of [`Job::FetchState`].
    State(Result<Box<StateSnapshot>, String>),
    /// Result of [`Job::Command`].
    Command {
        /// The command line.
        command: String,
        /// Why it was sent.
        reason: CommandReason,
        /// The daemon's answer.
        result: Result<Option<String>, String>,
    },
    /// Result of [`Job::Save`].
    Saved {
        /// The text that was saved.
        text: String,
        /// The new file state.
        result: Result<DiskState, StorageError>,
        /// Why Tessera will not load the saved file although it was written (the machine files
        /// fail on their own, see [`adapter::check_before_save`]).
        notes: Vec<String>,
    },
    /// Result of [`Job::Read`].
    Read {
        /// Why it was read.
        reason: ReadReason,
        /// The file state.
        result: Result<DiskState, StorageError>,
    },
    /// Result of [`Job::Layers`].
    Layers(Box<Layers>),
    /// The configuration file changed on disk.
    FileChanged,
    /// Result of [`Job::Packages`].
    Packages(Packages),
    /// Result of [`Job::StartDaemon`] / [`Job::StopDaemon`]: a message for the user.
    StartStop(Result<String, String>),
    /// Result of [`Job::Migrate`].
    Migration(Result<Box<MigrationPreview>, String>),
    /// Result of [`Job::CommunityStatus`].
    CommunityStatus(Result<Box<tessera_config::community::CommunityStatus>, String>),
    /// Result of [`Job::DesktopIconsStatus`].
    DesktopIcons(Result<tessera_config::desktop_icons::DesktopIconsStatus, String>),
    /// Result of [`Job::UpdateCommunityRules`].
    CommunityUpdate(Result<Option<String>, String>),
    /// Result of [`Job::CommunityList`] (`None`: there is no cache yet).
    CommunityList(Result<Option<Box<crate::community::CommunityList>>, String>),
    /// Result of [`Job::RgbPreview`].
    RgbPreview(Box<crate::device_layout::Fetched>),
    /// Result of [`Job::RgbRetry`]: the FX service's message, or why it failed.
    RgbRetry(Result<Option<String>, String>),
    /// Result of [`Job::UsbDevices`].
    UsbDevices(Result<Vec<crate::choices::UsbChoice>, String>),
    /// Result of [`Job::ElevatedTask`]: the elevated task and the tasks that cannot be read.
    ElevatedTask(Result<tessera_common::autostart::TaskSearch, String>),
    /// Result of [`Job::UpdateStatus`].
    UpdateStatus(Result<Box<tessera_config::update::UpdateStatus>, String>),
    /// Result of [`Job::CheckForUpdate`] or [`Job::InstallUpdate`].
    UpdateRequest(Result<Option<String>, String>),
    /// Result of [`Job::Credentials`] (and of [`Job::StoreCredential`], after its outcome).
    Credentials(Vec<crate::credentials::Row>),
    /// The outcome of [`Job::StoreCredential`].
    CredentialStored {
        /// The entry.
        target: String,
        /// Whether it was stored.
        result: Result<(), String>,
    },
}

/// Wakes the user interface.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Handle of the worker threads. Dropping it ends the threads; it waits for the file thread
/// ([`Worker::finish`]).
pub struct Worker {
    jobs: Sender<Job>,
    /// The queue of the file thread; `None` once the worker is finished.
    file_jobs: Option<Sender<Job>>,
    file_thread: Option<std::thread::JoinHandle<()>>,
    events: Receiver<Event>,
    event_tx: Sender<Event>,
    wake: Waker,
    watch: Option<FileWatch>,
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker").field("watching", &self.watch.is_some()).finish_non_exhaustive()
    }
}

impl Worker {
    /// Starts the worker threads and the file watcher for `config_path`.
    #[must_use]
    pub fn start(config_path: &Path, wake: Waker) -> Self {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (file_jobs, file_rx) = mpsc::channel::<Job>();
        let (event_tx, events) = mpsc::channel::<Event>();
        let (tx, w) = (event_tx.clone(), Arc::clone(&wake));
        let spawned = std::thread::Builder::new()
            .name("tessera-settings-daemon".into())
            .spawn(move || run(&job_rx, &tx, &w, Some(StatusCheck { interval: PING_INTERVAL, probe: ipc::ping })));
        if let Err(e) = spawned {
            tracing::error!("cannot start the worker thread: {e}");
        }
        let (tx, w) = (event_tx.clone(), Arc::clone(&wake));
        let file_thread = std::thread::Builder::new()
            .name("tessera-settings-files".into())
            .spawn(move || run(&file_rx, &tx, &w, None))
            .inspect_err(|e| tracing::error!("cannot start the file thread: {e}"))
            .ok();
        let mut worker = Self { jobs, file_jobs: Some(file_jobs), file_thread, events, event_tx, wake, watch: None };
        worker.watch(config_path);
        worker
    }

    /// (Re)starts watching `path` (e.g. after its directory was created).
    pub fn watch(&mut self, path: &Path) {
        let tx = self.event_tx.clone();
        let wake = Arc::clone(&self.wake);
        match adapter::watch_file(path, move || {
            if tx.send(Event::FileChanged).is_ok() {
                wake();
            }
        }) {
            Ok(w) => self.watch = Some(w),
            Err(e) => {
                tracing::debug!(path = %path.display(), "not watching the configuration file: {e}");
                self.watch = None;
            }
        }
    }

    /// Whether the file watcher runs.
    #[must_use]
    pub const fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    /// Queues a job (on the file thread or the daemon thread, see the module documentation).
    pub fn send(&self, job: Job) {
        let sent = match job {
            Job::Save { .. } | Job::Read { .. } | Job::Layers { .. } => {
                self.file_jobs.as_ref().is_some_and(|q| q.send(job).is_ok())
            }
            _ => self.jobs.send(job).is_ok(),
        };
        if !sent {
            tracing::error!("the worker thread is gone");
        }
    }

    /// Waits until the file thread has done the jobs sent so far (a save in progress is written
    /// completely) and ends it; further file jobs are not done. Called before the application
    /// exits.
    pub fn finish(&mut self) {
        self.file_jobs = None; // The file thread ends when its queue is empty.
        if let Some(thread) = self.file_thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the file thread panicked");
        }
    }

    /// All results that arrived since the last call.
    #[must_use]
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.finish();
    }
}

/// How the daemon thread checks whether the daemon runs.
#[derive(Debug, Clone, Copy)]
struct StatusCheck {
    /// Time between two checks.
    interval: Duration,
    /// The check ([`ipc::ping`]; tests count the calls).
    probe: fn() -> DaemonStatus,
}

/// Runs the jobs of one thread; with `check`, the daemon status is checked at its interval.
///
/// The checks keep their pace however often jobs arrive (P10v3-N3: the *Desktop icons* tab asks
/// every two seconds; a check only after a quiet interval never came while it was shown). Only a
/// job that checks the status itself (ping, start, stop) moves the next check.
fn run(jobs: &Receiver<Job>, events: &Sender<Event>, wake: &Waker, check: Option<StatusCheck>) {
    let mut status = DaemonStatus::Unknown;
    let mut due = check.map(|c| Instant::now() + c.interval);
    loop {
        let next = match due {
            Some(due) => jobs.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut out = match next {
            Ok(job) => {
                let checks = matches!(job, Job::Ping | Job::StartDaemon { .. } | Job::StopDaemon);
                let out = handle(job, &mut status);
                if checks && let Some(c) = check {
                    due = Some(Instant::now() + c.interval);
                }
                out
            }
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if let (Some(c), Some(at)) = (check, due)
            && Instant::now() >= at
        {
            let now = (c.probe)();
            due = Some(Instant::now() + c.interval);
            if now != status {
                status = now.clone();
                out.push(Event::Status(now));
            }
        }
        if out.is_empty() {
            continue;
        }
        for e in out {
            if events.send(e).is_err() {
                return;
            }
        }
        wake();
    }
}

fn wait_for(running: bool) -> DaemonStatus {
    let deadline = Instant::now() + START_STOP_TIMEOUT;
    loop {
        let s = ipc::ping();
        if s.is_running() == running || Instant::now() >= deadline {
            return s;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Whether a request to the daemon failed because the daemon is gone.
const fn stopped<T>(result: &Result<T, ipc::IpcError>) -> bool {
    matches!(result, Err(ipc::IpcError::NotRunning(_)))
}

/// `event`, and the status "not running" if a request just found the daemon gone: reported at
/// once, not only at the next status check.
fn noticed(stopped: bool, status: &mut DaemonStatus, event: Event) -> Vec<Event> {
    if !stopped || *status == DaemonStatus::NotRunning {
        return vec![event];
    }
    *status = DaemonStatus::NotRunning;
    vec![event, Event::Status(DaemonStatus::NotRunning)]
}

fn handle(job: Job, status: &mut DaemonStatus) -> Vec<Event> {
    match job {
        Job::Ping => {
            *status = ipc::ping();
            vec![Event::Status(status.clone())]
        }
        Job::FetchState => {
            let result = ipc::state();
            noticed(stopped(&result), status, Event::State(result.map(Box::new).map_err(|e| e.to_string())))
        }
        Job::CommunityStatus => {
            let result = ipc::community_status();
            noticed(stopped(&result), status, Event::CommunityStatus(result.map(Box::new).map_err(|e| e.to_string())))
        }
        Job::DesktopIconsStatus => {
            let result = ipc::desktop_icons_status();
            noticed(stopped(&result), status, Event::DesktopIcons(result.map_err(|e| e.to_string())))
        }
        Job::UpdateCommunityRules => {
            let result = ipc::update_community_rules();
            noticed(stopped(&result), status, Event::CommunityUpdate(result.map_err(|e| e.to_string())))
        }
        Job::UpdateStatus => {
            let result = ipc::update_status();
            noticed(stopped(&result), status, Event::UpdateStatus(result.map(Box::new).map_err(|e| e.to_string())))
        }
        Job::CheckForUpdate => {
            let result = ipc::check_for_update();
            noticed(stopped(&result), status, Event::UpdateRequest(result.map_err(|e| e.to_string())))
        }
        Job::InstallUpdate { version } => {
            let result = ipc::install_update(&version);
            noticed(stopped(&result), status, Event::UpdateRequest(result.map_err(|e| e.to_string())))
        }
        Job::CommunityList { cache } => {
            vec![Event::CommunityList(crate::community::CommunityList::load(&cache).map(|l| l.map(Box::new)))]
        }
        Job::RgbPreview => vec![Event::RgbPreview(Box::new(crate::device_layout::Fetched::fetch()))],
        Job::RgbRetry { device } => vec![Event::RgbRetry(ipc::rgb_retry(device).map_err(|e| e.to_string()))],
        Job::UsbDevices => {
            vec![Event::UsbDevices(crate::backend::usb::recognised(&crate::backend::usb::SystemBus))]
        }
        Job::ElevatedTask => {
            vec![Event::ElevatedTask(tessera_common::autostart::find_elevated_task().map_err(|e| e.to_string()))]
        }
        Job::Credentials { config } => {
            let store = crate::platform::SystemCredentials;
            vec![Event::Credentials(crate::credentials::rows(&store, &crate::credentials::app_list_of_file(&config)))]
        }
        Job::StoreCredential { config, target, value } => {
            let store = crate::platform::SystemCredentials;
            // The list of the saved file now: only its names are written.
            let list = crate::credentials::app_list_of_file(&config);
            let result = crate::credentials::store(&store, &list, &target, &value).map_err(|e| e.to_string());
            drop(value);
            vec![
                Event::CredentialStored { target, result },
                Event::Credentials(crate::credentials::rows(&store, &list)),
            ]
        }
        Job::Command { command, reason } => {
            let result = ipc::command(&command);
            noticed(
                stopped(&result),
                status,
                Event::Command { command, reason, result: result.map_err(|e| e.to_string()) },
            )
        }
        Job::Save { path, text, bom, expected } => {
            // The authoritative check: the daemon must be able to load the new content.
            let (result, notes) = match adapter::check_before_save(&path, &text) {
                Ok(notes) => (storage::save(&path, &text, bom, &expected), notes),
                Err(errors) => (Err(StorageError::Invalid(errors)), Vec::new()),
            };
            vec![Event::Saved { text, result, notes }]
        }
        Job::Read { path, reason } => vec![Event::Read { reason, result: storage::read(&path) }],
        Job::Layers { path } => vec![Event::Layers(Box::new(adapter::machine_layers(&path)))],
        Job::Packages { extra_dirs } => vec![Event::Packages(list_packages(&extra_dirs))],
        Job::StartDaemon { config } => {
            let result = start_daemon(config.as_deref());
            *status = ipc::ping();
            vec![Event::StartStop(result), Event::Status(status.clone())]
        }
        Job::StopDaemon => {
            let result = match ipc::command("stop") {
                Ok(_) => match wait_for(false) {
                    s if !s.is_running() => Ok("Tessera stopped".to_owned()),
                    _ => Err("Tessera did not stop in time".to_owned()),
                },
                Err(e) => Err(e.to_string()),
            };
            *status = ipc::ping();
            vec![Event::StartStop(result), Event::Status(status.clone())]
        }
        Job::Migrate { files, target } => {
            vec![Event::Migration(adapter::migrate_komorebi(&files, &target).map(Box::new))]
        }
    }
}

fn start_daemon(config: Option<&Path>) -> Result<String, String> {
    if ipc::ping().is_running() {
        return Ok("Tessera is already running".into());
    }
    let exe = tessera_common::process::companion_path("tessera");
    let config_arg = config.map(|c| c.display().to_string());
    let mut args: Vec<&str> = Vec::new();
    if let Some(c) = &config_arg {
        args.push("--config");
        args.push(c);
    }
    tessera_common::process::spawn_companion(&exe, &args)
        .map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
    match wait_for(true) {
        DaemonStatus::Running { version } => Ok(format!("Tessera {version} started")),
        _ => Err("Tessera did not respond after starting; see the log files".into()),
    }
}

fn list_packages(extra_dirs: &[PathBuf]) -> Packages {
    let service = (ipc::fx_packages(PackageKind::Wallpapers), ipc::fx_packages(PackageKind::Effects));
    if let (Ok(w), Ok(e)) = service {
        return Packages {
            wallpapers: packages::from_service_json(&w),
            effects: packages::from_service_json(&e),
            from_service: true,
        };
    }
    Packages {
        wallpapers: packages::scan(
            &adapter::package_dirs("wallpapers", extra_dirs),
            "wallpaper.toml",
            packages::BUILTIN_WALLPAPERS,
        ),
        effects: packages::scan(&adapter::package_dirs("effects", &[]), "effect.toml", packages::BUILTIN_EFFECTS),
        from_service: false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn next_event(w: &Worker) -> Event {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(e) = w.poll().into_iter().find(|e| !matches!(e, Event::Status(_) | Event::FileChanged)) {
                return e;
            }
            assert!(Instant::now() < deadline, "no event");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn jobs_produce_events_and_wake_the_ui() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tessera.toml");
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&wakes);
        let worker = Worker::start(
            &path,
            Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
        );

        let text = "[general]\nresize_delta = 30\n";
        worker.send(Job::Save {
            path: path.clone(),
            text: "[general]\nbogus = 1\n".into(),
            bom: false,
            expected: Fingerprint::missing(),
        });
        let Event::Saved { result: Err(StorageError::Invalid(errors)), .. } = next_event(&worker) else {
            panic!("invalid content was saved")
        };
        assert!(errors.iter().any(|e| e.contains("bogus")), "{errors:?}");
        assert!(!path.exists());
        worker.send(Job::Save { path: path.clone(), text: text.into(), bom: false, expected: Fingerprint::missing() });
        let Event::Saved { result: Ok(state), .. } = next_event(&worker) else { panic!("save failed") };
        assert_eq!(state.text, text);

        worker.send(Job::Read { path: path.clone(), reason: ReadReason::Reload });
        let Event::Read { result: Ok(state), reason: ReadReason::Reload } = next_event(&worker) else { panic!() };
        assert!(state.exists());

        worker.send(Job::Migrate { files: Box::default(), target: path.clone() });
        assert!(matches!(next_event(&worker), Event::Migration(Err(_))));

        // Nothing serves the endpoints of the tests (`backend::ipc::request`): the packages are
        // scanned, never asked from a tessera-fx that runs on this machine.
        worker.send(Job::Packages { extra_dirs: Vec::new() });
        let Event::Packages(p) = next_event(&worker) else { panic!() };
        assert!(!p.from_service);
        assert!(p.wallpaper("aurora").is_some());

        // Reads the Task Scheduler on Windows (on this thread, off the UI thread).
        worker.send(Job::ElevatedTask);
        let Event::ElevatedTask(found) = next_event(&worker) else { panic!() };
        assert!(found.is_ok(), "{found:?}");

        assert!(wakes.load(Ordering::SeqCst) >= 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Runs the daemon thread's loop with status checks every `interval` (`probe` counts them)
    /// and sends a job without IPC every `every` (none with `None`) for `during`; returns the
    /// status events.
    fn status_events(
        interval: Duration,
        probe: fn() -> DaemonStatus,
        every: Option<Duration>,
        during: Duration,
    ) -> Vec<DaemonStatus> {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (tx, events) = mpsc::channel::<Event>();
        let wake: Waker = Arc::new(|| {});
        let thread = std::thread::spawn(move || run(&job_rx, &tx, &wake, Some(StatusCheck { interval, probe })));
        let cache = std::env::temp_dir().join(format!("tessera-settings-no-cache-{}.json", std::process::id()));
        let start = Instant::now();
        while start.elapsed() < during {
            match every {
                Some(every) => {
                    jobs.send(Job::CommunityList { cache: cache.clone() }).unwrap();
                    std::thread::sleep(every);
                }
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        drop(jobs);
        thread.join().unwrap();
        events
            .try_iter()
            .filter_map(|e| match e {
                Event::Status(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    /// Reports another status at every check, so that every check shows as an event.
    fn flipping(calls: &AtomicUsize) -> DaemonStatus {
        if calls.fetch_add(1, Ordering::SeqCst).is_multiple_of(2) {
            DaemonStatus::Running { version: "test".into() }
        } else {
            DaemonStatus::NotRunning
        }
    }

    /// Without jobs the loop checks the status at its interval (from the review of phase 10,
    /// attempt 3).
    #[test]
    fn an_idle_worker_checks_the_status() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let events = status_events(Duration::from_millis(300), || flipping(&CALLS), None, Duration::from_millis(1_500));
        assert!(events.len() >= 2, "{events:?}");
        assert_eq!(events.len(), CALLS.load(Ordering::SeqCst), "every check reported its change");
    }

    /// P10v3-N3: jobs that come more often than the check interval (the *Desktop icons* tab asks
    /// every two seconds, the interval is four) do not stop the status checks. They used to: the
    /// header kept "running" and *Start* stayed disabled after Tessera stopped. Scaled: checks
    /// every 400 ms, a job every 200 ms, for 3 s.
    #[test]
    fn jobs_more_often_than_the_check_interval_do_not_stop_the_status_checks() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        assert_eq!(PING_INTERVAL, Duration::from_secs(4), "the interval this test scales");
        let interval = Duration::from_millis(400);
        let busy = Some(Duration::from_millis(200));
        let events = status_events(interval, || flipping(&CALLS), busy, Duration::from_secs(3));
        // 7 checks are due in 3 s; under load some may come late, none may be skipped for long.
        assert!(events.len() >= 4, "only {} status checks in 3 s while jobs kept coming", events.len());
    }

    /// A request that finds the daemon gone reports "not running" at once, and only once.
    #[test]
    fn a_request_that_finds_the_daemon_gone_reports_it() {
        let mut status = DaemonStatus::Running { version: "test".into() };
        // Nothing serves the endpoints of the tests (`backend::ipc::request`).
        let out = handle(Job::DesktopIconsStatus, &mut status);
        assert!(matches!(out[..], [Event::DesktopIcons(Err(_)), Event::Status(DaemonStatus::NotRunning)]), "{out:?}");
        assert_eq!(status, DaemonStatus::NotRunning);
        let out =
            handle(Job::Command { command: "reload-configuration".into(), reason: CommandReason::Reload }, &mut status);
        assert!(matches!(out[..], [Event::Command { result: Err(_), .. }]), "{out:?}");
        let out = handle(Job::CommunityList { cache: PathBuf::from("does-not-exist.json") }, &mut status);
        assert!(!out.iter().any(|e| matches!(e, Event::Status(_))), "{out:?}");
    }

    /// P6-N18: closing the application while a save is in progress waits until the file is
    /// written; the file thread is not cut off.
    #[test]
    fn dropping_the_worker_completes_the_save_in_progress() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-worker-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tessera.toml");
        let text = format!("[general]\nresize_delta = 30\n{}", "# padding\n".repeat(20_000));
        let worker = Worker::start(&path, Arc::new(|| {}));
        worker.send(Job::Save { path: path.clone(), text: text.clone(), bom: false, expected: Fingerprint::missing() });
        drop(worker);
        let written = std::fs::read_to_string(&path).ok();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(written.as_deref(), Some(text.as_str()), "the save in progress was cut off");
    }
}

//! The Windows service: process setup, thread wiring and shutdown.
//!
//! See the crate documentation for the thread model. Start-up order matters:
//!
//! 1. DPI awareness (per monitor v2) before any window exists, so all coordinates are physical
//!    pixels.
//! 2. Configuration, logging and the single instance lock.
//! 3. The render thread (and its shader worker), then the UI's control window, which publishes
//!    the window handle that the other threads post to.
//! 4. The controller, IPC server, daemon subscriber, parent watcher and configuration watcher.
//! 5. The message loop on this (main) thread until shutdown.
//!
//! Shutdown runs in reverse: the controller stops (and with it audio capture), the UI tears
//! down (it stops the render thread, which switches the LEDs off and releases the swap chains,
//! then destroys the windows and repaints the desktop), and the IPC server stops.

mod audio;
#[cfg(test)]
mod bench;
#[cfg(test)]
mod brightness_tests;
#[cfg(test)]
mod canvas_tests;
mod capture;
mod click;
mod compile;
mod desktop;
mod gpu;
#[cfg(test)]
mod media_tests;
mod render;
#[cfg(test)]
mod review_p11;
#[cfg(test)]
mod review_p11a2;
#[cfg(test)]
mod review_p11a3;
#[cfg(test)]
mod review_p9a10;
#[cfg(test)]
mod review_p9a11;
#[cfg(test)]
mod review_p9a12;
#[cfg(test)]
mod review_p9a9;
mod text;
mod tiles;
mod ui;
mod util;
mod video;

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_common::logging::{self, LogOptions};
use tessera_config::{Config, Sources};
use tessera_homelab::{SystemSecrets, TileQuery, TileResult, TileSink, TileThread, WinHttp};
use tessera_lyrics::{LyricsInfo, LyricsQuery, LyricsSink, LyricsThread, SourceOptions};
use tokio::sync::{broadcast, oneshot};
use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

use crate::audio::SharedAudio;
use crate::cli::Args;
use crate::control::{self, ControlEvent, Controller, Platform};
use crate::homelab::HomelabRun;
use crate::lyrics::LyricsRun;
use crate::plan::{RenderPlan, SharedTelemetry, WindowConfig};
use crate::service::{Service, standard_search};
use audio::AudioCapture;
use click::TileHits;
use render::{RenderCommand, RenderSender};
use ui::{EXIT_FATAL, Ui, UiHandle};
use util::{OwnedHandle, msg, post_to_ui};

/// How long shutdown waits for a service thread before leaving it to process exit.
const JOIN_TIMEOUT: Duration = Duration::from_secs(5);

/// The controller's view of the platform threads.
struct WinPlatform {
    render: RenderSender,
    ui: UiHandle,
    audio: AudioCapture,
    /// The lyrics source of the lyrics widgets and how it runs, while one is planned.
    lyrics: Option<(LyricsThread, LyricsRun)>,
    /// The source of the status tiles and how it runs, while one is planned.
    homelab: Option<(TileThread, HomelabRun)>,
}

/// Hands the results of the lyrics source to the render thread (which wakes up for them).
struct RenderSink(RenderSender);

impl LyricsSink for RenderSink {
    fn post(&self, query: LyricsQuery, info: Option<LyricsInfo>) {
        if !self.0.send(RenderCommand::Lyrics(query, info)) {
            tracing::debug!("render thread is gone; lyrics dropped");
        }
    }
}

impl TileSink for RenderSink {
    fn post(&self, query: TileQuery, result: TileResult) {
        if !self.0.send(RenderCommand::Tile(Box::new((query, result)))) {
            tracing::debug!("render thread is gone; tile result dropped");
        }
    }

    fn panicked(&self, name: &str) {
        tracing::error!("the thread {name} of the status tiles panicked");
    }
}

impl Platform for WinPlatform {
    fn plan(&mut self, plan: RenderPlan) {
        if !self.render.send(RenderCommand::Plan(Box::new(plan))) {
            tracing::debug!("render thread is gone; plan dropped");
        }
    }

    fn windows(&mut self, config: WindowConfig) {
        self.ui.set_config(config);
    }

    fn audio(&mut self, enabled: bool) {
        self.audio.set_enabled(enabled);
    }

    fn audio_device(&mut self, device: &str) {
        self.audio.set_device(device);
    }

    fn rgb_retry(&mut self, device: Option<&str>) {
        if !self.render.send(RenderCommand::RgbRetry(device.map(str::to_owned))) {
            tracing::debug!("render thread is gone; retry dropped");
        }
    }

    fn lyrics(&mut self, run: Option<LyricsRun>) {
        match (run, self.lyrics.as_mut()) {
            (None, _) => {
                // Dropping the thread stops it; the widgets show nothing any more.
                if self.lyrics.take().is_some() {
                    tracing::debug!("lyrics source stopped");
                    self.render.send(RenderCommand::LyricsStopped);
                }
            }
            (Some(run), Some((thread, current))) => {
                if run.plan != current.plan {
                    thread.plan(run.plan.clone());
                }
                if run.paused != current.paused {
                    thread.pause(run.paused);
                }
                *current = run;
            }
            (Some(run), None) => {
                let options = SourceOptions {
                    thread_prefix: "fx".to_owned(),
                    // LRCLIB asks clients to name themselves.
                    user_agent: format!(
                        "tessera-fx/{} (https://github.com/axelcypher/windowmanager)",
                        env!("CARGO_PKG_VERSION")
                    ),
                };
                let sink = Arc::new(RenderSink(self.render.clone()));
                match LyricsThread::spawn(options, sink, run.plan.clone(), run.paused) {
                    Ok(thread) => {
                        tracing::debug!(queries = run.plan.queries.len(), paused = run.paused, "lyrics source started");
                        self.lyrics = Some((thread, run));
                    }
                    Err(e) => tracing::error!("cannot start the lyrics source: {e}"),
                }
            }
        }
    }

    fn homelab(&mut self, run: Option<HomelabRun>) {
        match (run, self.homelab.as_mut()) {
            (None, _) => {
                // Dropping the thread stops it; the tiles forget their results.
                if self.homelab.take().is_some() {
                    tracing::debug!("tile source stopped");
                    self.render.send(RenderCommand::TilesStopped);
                }
            }
            (Some(run), Some((thread, current))) => {
                if run.queries != current.queries {
                    thread.plan(run.queries.clone());
                }
                if run.paused != current.paused {
                    thread.pause(run.paused);
                }
                *current = run;
            }
            (Some(run), None) => {
                let fetch = match WinHttp::open() {
                    Ok(fetch) => Arc::new(fetch),
                    Err(e) => {
                        tracing::error!("status tiles cannot fetch: {e}");
                        return;
                    }
                };
                let sink = Arc::new(RenderSink(self.render.clone()));
                match TileThread::spawn("fx", fetch, Arc::new(SystemSecrets), sink, run.queries.clone(), run.paused) {
                    Ok(thread) => {
                        tracing::debug!(queries = run.queries.len(), paused = run.paused, "tile source started");
                        self.homelab = Some((thread, run));
                    }
                    Err(e) => tracing::error!("cannot start the tile source: {e}"),
                }
            }
        }
    }
}

/// The internal compiler process (`tessera-fx --compile-shader <target>`): compiles the source
/// on stdin and writes the result to stdout. The service starts it to compile package shaders
/// under a time and memory limit.
#[must_use]
pub fn compile_child(target: &str) -> ExitCode {
    compile::compile_child(target)
}

/// Attaches to the console of the parent process (if there is one), so that `--help` output is
/// visible although release builds use the GUI subsystem.
pub fn attach_console() {
    // SAFETY: plain call; fails harmlessly without a parent console or when already attached.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

fn set_dpi_awareness() {
    // SAFETY: process wide setting made before any window is created.
    if let Err(e) = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        // Fails when a manifest already set it, which is fine.
        tracing::debug!("SetProcessDpiAwarenessContext: {e}");
    }
}

/// Exits when the parent process ends (the daemon starts FX as a companion).
fn watch_parent(pid: u32) {
    // SAFETY: requesting only SYNCHRONIZE access; the handle is owned below.
    match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(handle) => {
            let Some(handle) = OwnedHandle::new(handle) else { return };
            let spawned = std::thread::Builder::new().name("fx-parent".into()).spawn(move || {
                // SAFETY: waiting on a process handle owned by this thread.
                let result = unsafe { WaitForSingleObject(handle.raw(), INFINITE) };
                if result == WAIT_OBJECT_0 {
                    tracing::info!(pid, "parent process exited; shutting down");
                    post_to_ui(msg::SHUTDOWN, 0, 0);
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("cannot watch the parent process: {e}");
            }
        }
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => {
            tracing::info!(pid, "parent process is not running; shutting down");
            post_to_ui(msg::SHUTDOWN, 0, 0);
        }
        Err(e) => tracing::warn!(pid, "cannot watch the parent process: {e}"),
    }
}

/// Waits for a thread with a timeout (a stuck driver call must not prevent the exit).
fn join_with_timeout(name: &str, handle: std::thread::JoinHandle<()>) {
    let deadline = Instant::now() + JOIN_TIMEOUT;
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            tracing::warn!("{name} thread did not stop in time");
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if handle.join().is_err() {
        tracing::error!("{name} thread panicked");
    }
}

/// Loads the configuration like the daemon: what cannot be applied is left out and the machine
/// policy stays enforceable (fail closed). Returns the configuration, the keys the policy locks at
/// runtime and the error, if not everything could be applied. The image and video files it names
/// are not looked at here (one on a network drive that is away would hold up the start for about
/// 20 seconds); the renderer reports missing ones.
fn load_config(args: &Args) -> (Config, Vec<String>, Option<String>) {
    let sources = tessera_config::Sources::standard(args.config.as_deref());
    let options = tessera_config::LoadOptions::standard().without_file_checks();
    let (loaded, error) = tessera_config::load_from_with_fallback(&sources, &options);
    for w in &loaded.warnings {
        tracing::warn!("configuration: {w}");
    }
    let locked_keys = loaded.runtime_locked_keys();
    (loaded.config, locked_keys, error)
}

/// Runs the service; returns when it shuts down.
pub fn run(args: &Args) -> ExitCode {
    set_dpi_awareness();
    let (config, locked_keys, config_error) = load_config(args);
    let _log = logging::init(&LogOptions {
        app: "tessera-fx",
        level: args.log_level.unwrap_or(config.daemon.log_level),
        retention_days: config.daemon.log_retention_days,
        stderr: cfg!(debug_assertions),
    });
    tracing::info!(version = %tessera_common::version(), "tessera-fx starting");
    if let Some(e) = &config_error {
        tracing::error!("configuration not applied completely: {e}");
    }
    let _instance = match tessera_common::instance::acquire("fx") {
        Ok(guard) => guard,
        Err(tessera_common::instance::InstanceError::AlreadyRunning(_)) => {
            tracing::info!("tessera-fx is already running; exiting");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    // A panic on any thread shuts the service down (cleanly, via the UI thread).
    tessera_common::install_panic_hook(|| {
        post_to_ui(msg::SHUTDOWN, EXIT_FATAL as usize, 0);
    });

    match serve(args, &config, locked_keys, config_error) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn serve(args: &Args, config: &Config, locked_keys: Vec<String>, config_error: Option<String>) -> Result<i32, String> {
    let sources = Sources::standard(args.config.as_deref());
    let (control_tx, control_rx) = crossbeam_channel::unbounded::<ControlEvent>();
    let (notify_tx, _) = broadcast::channel(64);
    let telemetry = SharedTelemetry::default();
    let shared_audio = SharedAudio::default();

    let hits = TileHits::default();
    let render = render::spawn(control_tx.clone(), telemetry.clone(), shared_audio.clone(), hits.clone())?;
    let ui_handle = UiHandle::default();
    let ui = Ui::new(control_tx.clone(), render.sender.clone(), Arc::clone(&render.done), ui_handle.clone(), hits);
    let mut ui = match ui {
        Ok(ui) => ui,
        Err(e) => {
            render.sender.send(RenderCommand::Shutdown);
            join_with_timeout("render", render.handle);
            return Err(e);
        }
    };

    let platform = WinPlatform {
        render: render.sender.clone(),
        ui: ui_handle,
        audio: AudioCapture::new(shared_audio.clone(), control_tx.clone()),
        lyrics: None,
        homelab: None,
    };
    let mut service = Service::new(config, sources.user.clone(), config_error, standard_search());
    service.set_locked_keys(locked_keys);
    let controller = Controller::new(
        service,
        control_rx,
        control_tx.clone(),
        platform,
        notify_tx.clone(),
        telemetry,
        shared_audio,
        control::standard_loader(args.config.clone()),
    );
    let controller = std::thread::Builder::new()
        .name("fx-control".into())
        .spawn(move || controller.run())
        .map_err(|e| format!("cannot start the controller: {e}"))?;

    let (ipc_stop, ipc_stop_rx) = oneshot::channel();
    let ipc = control::spawn_ipc(control_tx.clone(), notify_tx, ipc_stop_rx)
        .map_err(|e| tracing::error!("cannot start the IPC server: {e}"))
        .ok();
    let daemon_stop = Arc::new(AtomicBool::new(false));
    if let Err(e) = control::spawn_daemon_subscriber(control_tx.clone(), Arc::clone(&daemon_stop)) {
        tracing::warn!("cannot subscribe to the window manager: {e}");
    }
    if let Some(pid) = args.parent_pid {
        watch_parent(pid);
    }
    let mut watched: Vec<_> = vec![sources.user.clone()];
    watched.extend(sources.machine_defaults.iter().cloned());
    watched.extend(sources.policy.iter().cloned());
    let _config_watch = control::watch_config(&watched, control_tx.clone());

    tracing::info!("tessera-fx running");
    let code = ui.run();

    // Shutdown.
    daemon_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    stop_controller(&control_tx, controller);
    drop(ui);
    join_with_timeout("render", render.handle);
    let _ = ipc_stop.send(());
    if let Some(ipc) = ipc {
        join_with_timeout("IPC", ipc);
    }
    tracing::info!(code, "tessera-fx stopped");
    Ok(code)
}

fn stop_controller(control: &Sender<ControlEvent>, handle: std::thread::JoinHandle<()>) {
    let _ = control.send(ControlEvent::Shutdown);
    join_with_timeout("controller", handle);
}

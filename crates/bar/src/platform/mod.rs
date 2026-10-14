//! The Windows implementation: process setup, the UI thread and the worker threads.
//!
//! See the [crate documentation](crate) for the architecture and the thread model. Every
//! `unsafe` block in this module tree carries a `// SAFETY:` comment; Win32 handles are owned
//! by RAII wrappers (`OwnedHandle`, `Bar`, `Tooltip`, the menu guard) wherever their lifetime
//! is not the life of the process.

mod app;
mod appbar;
mod audio;
mod bar;
mod bluetooth;
mod brightness;
mod command;
mod gfx;
mod gpu;
mod ipc;
mod mailbox;
mod media;
mod poller;
mod popup;
mod power;
mod render;
mod sampler;
mod stats;
mod system;
mod tooltip;
mod tray;
mod util;
mod weather;
mod wifi;
mod window;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use tessera_common::instance::InstanceError;
use tessera_common::logging::{LogOptions, init as init_logging};
use tessera_config::{Config, LoadedConfig};

use crate::cli::{self, Invocation};
use mailbox::Mailbox;

/// Process exit codes (also documented in `docs/bar.md`).
pub(crate) mod exit {
    /// Normal exit: stopped on request, the parent process ended or the bar is disabled. The
    /// daemon does not restart the bar until the configuration changes.
    pub(crate) const OK: u8 = 0;
    /// A fatal error (no graphics, a panic, ...). The daemon restarts the bar with backoff.
    pub(crate) const FAILURE: u8 = 1;
    /// Invalid command line.
    pub(crate) const USAGE: u8 = 2;
    /// Another instance is running. Non-zero so that a supervising daemon retries: the other
    /// instance may be one that is about to exit because its own parent ended.
    pub(crate) const ALREADY_RUNNING: u8 = 3;
}

/// Entry point of `tessera-bar` on Windows.
pub fn main() -> ExitCode {
    let console = system::attach_parent_console();
    let options = match cli::parse(std::env::args_os().skip(1)) {
        Ok(Invocation::Run(options)) => options,
        Ok(Invocation::Help) => {
            eprint!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(Invocation::Version) => {
            eprintln!("tessera-bar {}", tessera_common::version());
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(exit::USAGE);
        }
    };
    // Before any window exists: all coordinates are physical pixels from here on.
    system::enable_per_monitor_dpi_awareness();

    let (loaded, load_error) = load_config(options.config.as_deref());
    let _log = init_logging(&LogOptions {
        app: "tessera-bar",
        level: options.log_level.unwrap_or(loaded.config.daemon.log_level),
        retention_days: loaded.config.daemon.log_retention_days,
        stderr: console,
    });
    tracing::info!(version = %tessera_common::version(), build = system::os_build(), "tessera-bar starting");
    if let Some(e) = &load_error {
        tracing::error!("the configuration could not be loaded; using the defaults until it is fixed: {e}");
    }
    for warning in &loaded.warnings {
        tracing::warn!("{warning}");
    }
    if !loaded.config.bar.enabled {
        tracing::info!("the bar is disabled in the configuration ([bar] enabled = false); exiting");
        return ExitCode::from(exit::OK);
    }

    let _instance = match tessera_common::instance::acquire("bar") {
        Ok(guard) => guard,
        Err(InstanceError::AlreadyRunning(_)) => {
            eprintln!("tessera-bar is already running");
            tracing::warn!("another instance of tessera-bar is already running; exiting");
            return ExitCode::from(exit::ALREADY_RUNNING);
        }
        Err(e) => {
            // Without the lock a second bar could reserve the screen edge twice; refuse to run.
            eprintln!("error: {e}");
            tracing::error!("cannot acquire the instance lock: {e}");
            return ExitCode::from(exit::FAILURE);
        }
    };

    let mailbox = Arc::new(mailbox::new());
    // A panic on any thread (including COM callback and watcher threads) releases the reserved
    // screen space at once, so the work area is never left shrunk by a bar that no longer
    // exists, and then ends the bar; the supervising daemon restarts it in a clean state.
    let hook_mailbox = Arc::clone(&mailbox);
    tessera_common::install_panic_hook(move || {
        appbar::remove_all();
        hook_mailbox.signal_panic();
    });
    // A crash that is not a panic (an access violation in a driver or system DLL) releases the
    // reserved screen space as well (P4-N10). An abort (`__fastfail`) cannot be intercepted.
    system::install_crash_filter();
    system::install_console_handler(&mailbox);
    if let Some(pid) = options.parent_pid {
        system::spawn_parent_watcher(pid, Arc::clone(&mailbox));
    }
    let code = app::run(loaded, options.config, options.stats, &mailbox);
    // Lets a console close handler (which blocks the process exit) return.
    system::signal_shutdown_complete();
    tracing::info!(code, "tessera-bar stopped");
    ExitCode::from(code)
}

/// Loads the configuration; on failure the defaults are used (like the daemon does) and the
/// error is returned for logging. The file watcher picks up the fixed file later.
fn load_config(path: Option<&Path>) -> (LoadedConfig, Option<String>) {
    match tessera_config::load(path) {
        Ok(loaded) => (loaded, None),
        Err(e) => {
            let sources = tessera_config::Sources::standard(path);
            let fallback = LoadedConfig {
                config: Config::default(),
                user_file_exists: sources.user.exists(),
                path: sources.user.clone(),
                files: vec![sources.user],
                locked_keys: Vec::new(),
                warnings: Vec::new(),
            };
            (fallback, Some(e.to_string()))
        }
    }
}

/// Starts a named worker thread. A panic in the worker (which the panic hook has already
/// logged) ends the whole bar with [`exit::FAILURE`] so that the supervising daemon restarts
/// it in a clean state, instead of leaving a bar with a silently dead data source.
pub(crate) fn spawn_worker(
    name: &str,
    mailbox: Arc<Mailbox>,
    work: impl FnOnce() + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    let thread_name = name.to_owned();
    std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        if catch_unwind(AssertUnwindSafe(work)).is_err() {
            mailbox.request_quit(exit::FAILURE, format!("the {thread_name} thread panicked"));
        }
    })
}

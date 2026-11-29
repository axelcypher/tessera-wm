//! Windows platform layer: process setup, the platform thread and the effect executor.

mod app_icon;
mod border;
pub mod http;
mod icons;
pub mod info;
mod mover;
pub mod platform;
mod stackbar;
mod stackbar_paint;
mod tray;
pub mod ui;
pub mod update;
mod worker;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Mutex, OnceLock, TryLockError};

use crossbeam_channel::Sender;
use tessera_common::instance::InstanceError;
use tessera_common::logging::{LogOptions, init as init_logging};
use tessera_core::WindowId;
use tessera_core::settings::HidingBehaviour;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT,
    CTRL_SHUTDOWN_EVENT, SetConsoleCtrlHandler,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::core::{BOOL, w};

use crate::manager::{self, Exit, Manager, Options};
use crate::msg::{Msg, StopSignal};

/// Options from the command line.
#[derive(Debug, Clone)]
pub struct StartOptions {
    /// Explicit configuration file.
    pub config: Option<PathBuf>,
    /// Do not restore the previous session.
    pub clean: bool,
    /// Start the bar and the FX service.
    pub companions: bool,
    /// Also log to the console.
    pub foreground: bool,
}

/// Attaches to the console of the parent process (if any). Only used for `--help`, usage errors
/// and `--foreground`: the binary uses the GUI subsystem, and a daemon attached to a terminal
/// would be terminated when that terminal closes.
pub fn attach_console() {
    // SAFETY: no preconditions; fails harmlessly without a parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// System DPI (for sizing the tray icon).
#[must_use]
pub fn system_dpi() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetDpiForSystem() }.max(96)
}

/// The Windows build number (e.g. 22631), `0` if unknown.
#[must_use]
pub fn os_build() -> u32 {
    let mut buf = [0u16; 32];
    let mut len = u32::try_from(std::mem::size_of_val(&buf)).unwrap_or(0);
    // SAFETY: the output buffer and its size in bytes are valid.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut len),
        )
    };
    if status != ERROR_SUCCESS {
        return 0;
    }
    let chars = (len as usize / 2).min(buf.len());
    String::from_utf16_lossy(&buf[..chars]).trim_end_matches('\0').trim().parse().unwrap_or(0)
}

static CTRL_TX: OnceLock<Sender<Msg>> = OnceLock::new();
static CTRL_STOP: OnceLock<StopSignal> = OnceLock::new();
static CTRL_DONE: OnceLock<crossbeam_channel::Receiver<()>> = OnceLock::new();

unsafe extern "system" fn console_ctrl(event: u32) -> BOOL {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT) {
        if let Some(stop) = CTRL_STOP.get() {
            stop.request("console control event");
        }
        if let Some(tx) = CTRL_TX.get() {
            let _ = tx.send(Msg::Shutdown("console control event"));
        }
        // The process is terminated when this handler returns for close/logoff/shutdown.
        if let Some(done) = CTRL_DONE.get() {
            let _ = done.recv_timeout(std::time::Duration::from_secs(4));
        }
        return BOOL(1);
    }
    BOOL(0)
}

/// Stops the platform thread when dropped.
struct QuitOnDrop(ui::UiHandle);

impl Drop for QuitOnDrop {
    fn drop(&mut self) {
        self.0.send(ui::UiCmd::Quit);
    }
}

/// Shows the windows Tessera hid (used by the panic hook), the way they were hidden.
fn restore_hidden(mirror: &Mutex<BTreeMap<WindowId, HidingBehaviour>>) {
    let hidden = match mirror.try_lock() {
        Ok(map) => map.clone(),
        Err(TryLockError::Poisoned(p)) => p.into_inner().clone(),
        Err(TryLockError::WouldBlock) => return,
    };
    for (w, how) in hidden {
        platform::undo_hide(info::hwnd(w), how);
    }
}

/// The arguments with which Windows starts Tessera again after an installer closed it: the same
/// configuration file (as an absolute path) and companions; never `--clean` or `--foreground`.
fn restart_arguments(opts: &StartOptions) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(config) = &opts.config {
        let config = std::path::absolute(config).unwrap_or_else(|_| config.clone());
        args.push("--config".to_owned());
        args.push(config.to_string_lossy().into_owned());
    }
    if !opts.companions {
        args.push("--no-companions".to_owned());
    }
    args
}

/// Whether Windows shows its user interface in German (the language of the app list's purposes).
fn german_ui() -> bool {
    // SAFETY: no arguments; returns a language identifier.
    let id = unsafe { GetUserDefaultUILanguage() };
    // PRIMARYLANGID: the low ten bits; 0x07 is LANG_GERMAN.
    id & 0x3ff == 0x07
}

/// Registers Tessera with the Restart Manager, so that an installer that closes it to replace
/// its files (an upgrade with the MSI) starts it again when it is done. Tessera closes on that
/// request the regular way, restoring every window (see `ui::end_session`). Crashes, hangs and
/// reboots do not restart it: crash recovery and the autostart entry cover those.
fn register_installer_restart(opts: &StartOptions) {
    tessera_common::end_session::register_restart(&restart_arguments(opts));
}

/// Runs the daemon until it is stopped.
pub fn run(opts: StartOptions) -> ExitCode {
    // SAFETY: called once before any window is created.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let (loaded, config_error) = manager::load_config(opts.config.as_deref());
    let _log = init_logging(&LogOptions {
        app: "tessera",
        level: loaded.config.daemon.log_level,
        retention_days: loaded.config.daemon.log_retention_days,
        stderr: opts.foreground,
    });
    tracing::info!(version = %tessera_common::version(), build = os_build(), "Tessera starting");
    if let Some(e) = &config_error {
        tracing::error!("the configuration could not be applied completely: {e}");
    }
    for w in &loaded.warnings {
        tracing::warn!("{w}");
    }
    let _instance = match tessera_common::instance::acquire("tessera") {
        Ok(guard) => guard,
        Err(InstanceError::AlreadyRunning(_)) => {
            eprintln!("Tessera is already running");
            tracing::warn!("another instance is already running");
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("{e}");
            tracing::error!(error = %e, "cannot acquire the instance lock");
            return ExitCode::FAILURE;
        }
    };
    register_installer_restart(&opts);

    let mut options = Options::standard(opts.config.clone());
    options.restore_session = !opts.clean;
    options.companions = opts.companions;
    options.credential_list = tessera_config::paths::credential_list_file()
        .map(|path| crate::credential_list::CredentialListOptions { path, german: german_ui() });
    let mirror = std::sync::Arc::clone(&options.hidden_mirror);
    let options_stop = options.stop.clone();
    tessera_common::install_panic_hook(move || {
        // Panics on the manager thread are recovered from by the manager itself, panics on
        // the platform thread end the process: in both cases hidden windows must reappear.
        let name = std::thread::current().name().map(str::to_owned);
        if matches!(name.as_deref(), Some("main" | manager::THREAD_NAME)) {
            restore_hidden(&mirror);
        }
    });

    let (msg_tx, msg_rx) = crossbeam_channel::unbounded::<Msg>();
    let (done_tx, done_rx) = crossbeam_channel::bounded::<()>(1);
    let (notifications, _) = tokio::sync::broadcast::channel(256);
    let settings = loaded.config.wm_settings();
    let ui = match ui::Ui::create(
        msg_tx.clone(),
        done_rx.clone(),
        options.stop.clone(),
        loaded.config.daemon.tray_icon,
        settings.border.clone(),
        settings.stackbar.clone(),
    ) {
        Ok(ui) => ui,
        Err(e) => {
            tracing::error!(error = %e, "cannot create the platform window");
            return ExitCode::FAILURE;
        }
    };
    let platform = match platform::WinPlatform::new(ui.handle(), msg_tx.clone(), &settings) {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(error = %e, "cannot start the mover thread");
            return ExitCode::FAILURE;
        }
    };
    let mut manager = match Manager::new(platform, loaded, options, notifications.clone(), Some(msg_tx.clone())) {
        Ok(m) => m,
        Err(e) => {
            tracing::error!("invalid window manager settings: {e}");
            return ExitCode::FAILURE;
        }
    };
    if opts.foreground {
        // Only a foreground run belongs to its terminal (Ctrl+C, closing the window).
        let _ = CTRL_TX.set(msg_tx.clone());
        let _ = CTRL_STOP.set(options_stop.clone());
        let _ = CTRL_DONE.set(done_rx);
        // SAFETY: registers a static handler function.
        unsafe {
            let _ = SetConsoleCtrlHandler(Some(console_ctrl), true);
        }
    }
    if let Err(e) = crate::ipc::spawn(msg_tx.clone(), notifications) {
        tracing::error!(error = %e, "cannot start the IPC thread");
        return ExitCode::FAILURE;
    }

    let quit = QuitOnDrop(ui.handle());
    let manager_thread = std::thread::Builder::new().name(manager::THREAD_NAME.into()).spawn(move || {
        // Whatever happens on this thread, the platform thread must stop with it: a process
        // without a manager would keep hotkeys registered and the instance lock held.
        let _quit = quit;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            manager.start();
            if let Some(e) = config_error {
                manager.report("Tessera: configuration not fully applied", &e);
            }
            manager.run(&msg_rx)
        }));
        let _ = done_tx.send(());
        result.unwrap_or_else(|_| Exit::Failed("the window manager stopped after an internal error".into()))
    });
    let manager_thread = match manager_thread {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, "cannot start the manager thread");
            return ExitCode::FAILURE;
        }
    };

    ui.run();
    // The platform thread stopped (normally because the manager asked it to).
    let _ = msg_tx.send(Msg::Shutdown("platform thread ended"));
    match manager_thread.join() {
        Ok(Exit::Stopped(reason)) => {
            tracing::info!(reason, "Tessera stopped");
            ExitCode::SUCCESS
        }
        Ok(Exit::Failed(reason)) => {
            tracing::error!(reason, "Tessera stopped after internal errors");
            ExitCode::FAILURE
        }
        Err(_) => {
            tracing::error!("the manager thread panicked");
            ExitCode::FAILURE
        }
    }
}

/// Serialises the tests that create GDI objects: the leak tests count them for the whole
/// process.
#[cfg(test)]
pub(crate) fn gdi_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The GDI and USER objects of this process.
#[cfg(test)]
pub(crate) fn gui_objects() -> (u32, u32) {
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};
    // SAFETY: pseudo handle of the own process.
    unsafe {
        let p = GetCurrentProcess();
        (GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(config: Option<&str>, companions: bool) -> StartOptions {
        StartOptions { config: config.map(PathBuf::from), clean: true, companions, foreground: true }
    }

    #[test]
    fn a_restart_keeps_the_configuration_file_and_companions() {
        assert!(restart_arguments(&options(None, true)).is_empty());
        assert_eq!(restart_arguments(&options(None, false)), ["--no-companions"]);
        let args = restart_arguments(&options(Some("tessera.toml"), true));
        assert_eq!(args[0], "--config");
        assert!(std::path::Path::new(&args[1]).is_absolute(), "{args:?}");
        assert!(args[1].ends_with("tessera.toml"));
        assert_eq!(args.len(), 2, "never --clean or --foreground: {args:?}");
    }
}

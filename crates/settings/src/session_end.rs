//! Closing when an installer needs the program's files.
//!
//! Windows Installer closes running programs through the Restart Manager before it replaces
//! their files (an upgrade with the MSI): it sends `WM_QUERYENDSESSION` and `WM_ENDSESSION` with
//! `ENDSESSION_CLOSEAPP` to their top-level windows and waits for the processes to exit. The
//! window library (winit) does not handle these messages, so the settings application keeps a
//! hidden top-level window of its own on a small thread ([`watch`]) that answers them:
//!
//! * **No unsaved changes:** it agrees, and on `WM_ENDSESSION` the window closes the regular way
//!   (a save in progress is completed first, see `on_exit`). The application is registered with
//!   the Restart Manager ([`restart_arguments`]), so the installer opens it again afterwards.
//! * **Unsaved changes** (also text typed into the TOML editor that was not applied, a key
//!   combination typed into a field that still has the focus or a complete new binding that was
//!   not added yet): it refuses, so nothing the user typed is lost, and the window tells the user
//!   to save or discard the changes and close it. The installer then lists the application as a
//!   program in use (with its user interface) or replaces the files at the next restart (exit
//!   code 3010).
//!
//! The answer is given on the thread of the hidden window with the state the UI thread reported
//! after its last frame. Before the window closes, the UI thread checks again with its current
//! state (the same check as when the user closes the window): something changed in between keeps
//! the window open as well. Such a late refusal also calls off the exit after [`CLOSE_GRACE`]
//! ([`SessionEnd::cancel_close`]), so the window stays open until the user closes it, even when
//! the changes are saved within those seconds.
//!
//! The end of the session (sign-out, shutdown) is left to Windows as before. A forced shutdown
//! (`RmForceShutdown`, Windows Installer with `MSIRMSHUTDOWN=1`) ends the process after a while
//! even when it refuses; that cannot be prevented.
//!
//! The decisions live in [`SessionEnd`], which has no Windows dependency and is tested on every
//! platform.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tessera_common::end_session::EndSession;

/// How long the window may take to close after an installer asked for it before the process
/// exits anyway (only when nothing is unsaved, no save is running and the UI thread did not
/// refuse, see [`SessionEnd::may_exit_now`]). The UI thread normally closes within a frame.
pub const CLOSE_GRACE: Duration = Duration::from_secs(10);

/// Wakes the UI thread (requests a repaint).
type Wake = Arc<dyn Fn() + Send + Sync>;

/// State shared by the UI thread (which reports whether something is unsaved and acts on the
/// requests) and the thread that receives the end session messages (which decides).
#[derive(Default)]
pub struct SessionEnd {
    /// Something would be lost by closing (`ui::unsaved_input`, updated after every frame).
    unsaved: AtomicBool,
    /// A save is being written.
    saving: AtomicBool,
    /// An installer asked to close and nothing is unsaved: close the window.
    close: AtomicBool,
    /// An installer asked to close and was refused: tell the user.
    refused: AtomicBool,
    /// The UI thread refused the close the installer was told yes to (something unsaved by
    /// then): the exit after [`CLOSE_GRACE`] is called off.
    cancelled: AtomicBool,
    wake: Mutex<Option<Wake>>,
}

impl std::fmt::Debug for SessionEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionEnd")
            .field("unsaved", &self.unsaved.load(Ordering::Relaxed))
            .field("saving", &self.saving.load(Ordering::Relaxed))
            .field("close", &self.close.load(Ordering::Relaxed))
            .field("refused", &self.refused.load(Ordering::Relaxed))
            .field("cancelled", &self.cancelled.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl SessionEnd {
    /// New state; `wake` makes the UI thread look at the requests.
    #[must_use]
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        let state = Self::default();
        *state.wake.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(wake));
        Arc::new(state)
    }

    /// The UI thread, after every frame: whether something would be lost by closing now, and
    /// whether a save is being written.
    pub fn set_state(&self, unsaved: bool, saving: bool) {
        self.unsaved.store(unsaved, Ordering::SeqCst);
        self.saving.store(saving, Ordering::SeqCst);
    }

    /// The answer to `WM_QUERYENDSESSION`: whether the application may be closed. Only an
    /// installer is refused, and only while something is unsaved; the end of the session is
    /// never refused.
    pub fn query(&self, end: EndSession) -> bool {
        if end == EndSession::CloseApp && self.unsaved.load(Ordering::SeqCst) {
            tracing::warn!("an installer asked to close the settings, but there are unsaved changes; refused");
            self.refused.store(true, Ordering::SeqCst);
            self.wake();
            return false;
        }
        true
    }

    /// `WM_ENDSESSION`: returns whether the window is going to close (an installer asked and
    /// nothing is unsaved). Unsaved changes made after the question are kept as well.
    pub fn end(&self, end: EndSession) -> bool {
        if end != EndSession::CloseApp {
            return false;
        }
        if self.unsaved.load(Ordering::SeqCst) {
            tracing::warn!("an installer closes the settings, but there are unsaved changes; staying open");
            self.refused.store(true, Ordering::SeqCst);
            self.wake();
            return false;
        }
        tracing::info!("{}", end.reason());
        // A new close the installer was told yes to; an earlier refusal of the UI thread no
        // longer counts.
        self.cancelled.store(false, Ordering::SeqCst);
        self.close.store(true, Ordering::SeqCst);
        self.wake();
        true
    }

    /// The UI thread: whether to close the window now (once). Unsaved changes reported since
    /// the installer was told yes keep the window open (the user is told, see
    /// [`SessionEnd::take_refused`]); the UI thread checks its current state again before it
    /// closes.
    pub fn take_close(&self) -> bool {
        if !self.close.swap(false, Ordering::SeqCst) {
            return false;
        }
        if self.unsaved.load(Ordering::SeqCst) {
            tracing::warn!("an installer closes the settings, but there are unsaved changes by now; staying open");
            self.refused.store(true, Ordering::SeqCst);
            self.cancelled.store(true, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// The UI thread kept the window open although the installer was told yes (it found
    /// something unsaved right before closing): the process does not exit after
    /// [`CLOSE_GRACE`] either, also when the changes are saved within that time. The window
    /// stays open until the user closes it, as the notice says.
    pub fn cancel_close(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// The UI thread: whether to tell the user that an installer waits for the window (once).
    pub fn take_refused(&self) -> bool {
        self.refused.swap(false, Ordering::SeqCst)
    }

    /// Whether the process may exit without the UI thread after [`CLOSE_GRACE`]: only when
    /// nothing is unsaved, no save is being written and the UI thread did not refuse the close
    /// ([`SessionEnd::cancel_close`]).
    #[must_use]
    pub fn may_exit_now(&self) -> bool {
        !self.unsaved.load(Ordering::SeqCst)
            && !self.saving.load(Ordering::SeqCst)
            && !self.cancelled.load(Ordering::SeqCst)
    }

    fn wake(&self) {
        let wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(wake) = wake {
            wake();
        }
    }
}

/// The arguments with which an installer starts the settings application again: the same
/// configuration file (absolute, as the working directory may differ), nothing else.
#[must_use]
pub fn restart_arguments(config: Option<&Path>) -> Vec<String> {
    match config {
        Some(config) => {
            let config = std::path::absolute(config).unwrap_or_else(|_| config.to_path_buf());
            vec!["--config".to_owned(), config.to_string_lossy().into_owned()]
        }
        None => Vec::new(),
    }
}

/// Answers the end session messages for this process from now on (Windows: a hidden top-level
/// window on its own thread). Does nothing on other platforms.
pub fn watch(state: &Arc<SessionEnd>) {
    #[cfg(windows)]
    win::spawn(Arc::clone(state));
    #[cfg(not(windows))]
    let _ = state;
}

#[cfg(windows)]
mod win {
    use std::sync::{Arc, OnceLock};

    use tessera_common::end_session::EndSession;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, TranslateMessage,
        WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;

    use super::{CLOSE_GRACE, SessionEnd};

    static STATE: OnceLock<Arc<SessionEnd>> = OnceLock::new();

    pub(super) fn spawn(state: Arc<SessionEnd>) {
        if STATE.set(state).is_err() {
            return; // Already watching.
        }
        let spawned = std::thread::Builder::new().name("session-end".into()).spawn(|| {
            if let Err(e) = run() {
                tracing::warn!("cannot watch for installers closing the settings: {e}");
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("cannot start the session end thread: {e}");
        }
    }

    fn run() -> windows::core::Result<()> {
        // SAFETY: class registration and creation of our own window with static strings; the
        // window is never shown. A hidden top-level window (not message-only: those do not get
        // the end session messages).
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("TesseraSettingsSession"),
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("TesseraSettingsSession"),
                w!("Tessera Settings (session)"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
        }
        let mut msg = MSG::default();
        // SAFETY: standard message loop of this thread's window.
        unsafe {
            while GetMessageW(&raw mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
        Ok(())
    }

    unsafe extern "system" fn window_proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let Some(state) = STATE.get() else {
            // SAFETY: default processing of a message of our window.
            return unsafe { DefWindowProcW(window, msg, wparam, lparam) };
        };
        match msg {
            WM_QUERYENDSESSION => LRESULT(isize::from(state.query(EndSession::query(lparam.0)))),
            WM_ENDSESSION => {
                if state.end(EndSession::end(wparam.0, lparam.0)) {
                    exit_if_stuck(Arc::clone(state));
                }
                LRESULT(0)
            }
            // SAFETY: default processing of a message of our window.
            _ => unsafe { DefWindowProcW(window, msg, wparam, lparam) },
        }
    }

    /// The installer waits for the process to exit. Should the window not close (the UI thread
    /// does not get to its next frame), exit after a grace period, but never while something is
    /// unsaved or being saved, and not when the UI thread refused the close.
    fn exit_if_stuck(state: Arc<SessionEnd>) {
        let _ = std::thread::Builder::new().name("session-end-exit".into()).spawn(move || {
            std::thread::sleep(CLOSE_GRACE);
            if state.may_exit_now() {
                tracing::warn!("the settings window did not close for the installer; exiting");
                std::process::exit(0);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn state() -> (Arc<SessionEnd>, Arc<AtomicUsize>) {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&wakes);
        let state = SessionEnd::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        (state, wakes)
    }

    /// V2-M1: without unsaved changes an installer may close the window, which then closes the
    /// regular way.
    #[test]
    fn an_installer_closes_the_window_without_unsaved_changes() {
        let (state, wakes) = state();
        state.set_state(false, false);
        assert!(state.query(EndSession::CloseApp));
        assert!(!state.take_close(), "only the end message closes the window");
        assert!(state.end(EndSession::CloseApp));
        assert_eq!(wakes.load(Ordering::SeqCst), 1, "the UI thread is woken up");
        assert!(state.take_close());
        assert!(!state.take_close(), "once");
        assert!(!state.take_refused());
    }

    /// Unsaved changes are never dropped for an installer: it is refused, the user is told.
    #[test]
    fn unsaved_changes_refuse_an_installer() {
        let (state, wakes) = state();
        state.set_state(true, false);
        assert!(!state.query(EndSession::CloseApp));
        assert!(state.take_refused());
        assert!(!state.take_refused(), "the notice is shown once");
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        // Changes made between the question and the end message are kept as well.
        assert!(!state.end(EndSession::CloseApp));
        assert!(!state.take_close());
        assert!(state.take_refused());
    }

    /// Saving and closing the window lets the installer close it on its next attempt.
    #[test]
    fn after_saving_the_next_attempt_closes() {
        let (state, _) = state();
        state.set_state(true, false);
        assert!(!state.query(EndSession::CloseApp));
        state.set_state(false, false);
        assert!(state.query(EndSession::CloseApp));
        assert!(state.end(EndSession::CloseApp));
        assert!(state.take_close());
    }

    /// The end of the session is left to Windows as before: never refused, nothing to do.
    #[test]
    fn the_end_of_the_session_is_not_refused() {
        let (state, wakes) = state();
        state.set_state(true, true);
        assert!(state.query(EndSession::SessionEnd));
        assert!(!state.end(EndSession::SessionEnd));
        assert!(!state.end(EndSession::Cancelled));
        assert!(!state.take_close() && !state.take_refused());
        assert_eq!(wakes.load(Ordering::SeqCst), 0);
    }

    /// The process only exits without the UI thread when nothing would be lost.
    #[test]
    fn exiting_without_the_window_needs_nothing_unsaved_or_saving() {
        let (state, _) = state();
        state.set_state(false, false);
        assert!(state.may_exit_now());
        state.set_state(true, false);
        assert!(!state.may_exit_now());
        state.set_state(false, true);
        assert!(!state.may_exit_now(), "a save is being written");
    }

    /// P7v4-N1: the UI thread refused the close the installer was told yes to; saving within
    /// the grace period does not end the process, the window stays open until the user closes
    /// it. A later attempt of the installer that is told yes arms the exit again.
    #[test]
    fn a_refusal_of_the_ui_thread_calls_off_the_exit() {
        let (state, _) = state();
        state.set_state(false, false);
        assert!(state.query(EndSession::CloseApp));
        assert!(state.end(EndSession::CloseApp));
        assert!(state.take_close());
        state.cancel_close();
        state.set_state(false, false);
        assert!(!state.may_exit_now(), "saved within the grace period: still no exit");
        assert!(state.query(EndSession::CloseApp));
        assert!(state.end(EndSession::CloseApp));
        assert!(state.may_exit_now(), "the installer retried and was told yes");
    }

    /// The same when `take_close` finds unsaved changes reported since the installer was told
    /// yes.
    #[test]
    fn a_late_refusal_in_take_close_calls_off_the_exit() {
        let (state, _) = state();
        state.set_state(false, false);
        assert!(state.end(EndSession::CloseApp));
        state.set_state(true, false);
        assert!(!state.take_close());
        assert!(state.take_refused());
        state.set_state(false, false);
        assert!(!state.may_exit_now());
    }

    #[test]
    fn a_restart_opens_the_same_file() {
        assert!(restart_arguments(None).is_empty());
        let args = restart_arguments(Some(Path::new("tessera.toml")));
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "--config");
        assert!(Path::new(&args[1]).is_absolute(), "{args:?}");
        assert!(args[1].ends_with("tessera.toml"));
    }
}

//! The window class shared by the bars and the hidden controller window, the window procedure
//! and the message loop.
//!
//! # Re-entrancy
//!
//! The [`App`] lives in a thread local `RefCell` and is borrowed mutably for every message. Win32
//! delivers *sent* messages synchronously while the UI thread is inside calls such as
//! `SetWindowPos`, `DestroyWindow` or `SHAppBarMessage` (the shell notifies AppBars and
//! broadcasts `WM_SETTINGCHANGE` while it handles our request) — i.e. while the `App` is already
//! borrowed. Such a nested message must not touch the `App`; [`reentrant`] instead re-posts it
//! (or a deferred equivalent) so that it is handled once the outer call has returned. Posted
//! messages (input, timers, `WM_APP_*` wake-ups) are only retrieved by a message loop and can
//! therefore never arrive nested inside a borrow.
//!
//! Modal loops (the power menu and its confirmation box) are started *after* the borrow is
//! released ([`Deferred`]), so the bars keep working while a menu is open.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use tessera_common::end_session::EndSession;
use tessera_core::Rect;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, IDC_ARROW,
    LoadCursorW, MA_NOACTIVATE, MSG, MSGFLT_ALLOW, PBT_POWERSETTINGCHANGE, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SPI_SETWORKAREA, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WM_POWERBROADCAST, WM_QUERYENDSESSION,
    WM_SETTINGCHANGE, WM_WINDOWPOSCHANGED, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::app::App;
use super::mailbox::WM_APP_MAILBOX;
use super::{appbar, exit, power, system};

/// Class of every window of the bar. The window manager ignores windows of this class.
pub(crate) const CLASS_NAME: PCWSTR = w!("TesseraBar");
/// Title of the bar windows (shown by tools such as Spy++ only).
const WINDOW_TITLE: PCWSTR = w!("Tessera Bar");

/// Posted to one of our windows when a display related message arrived while the `App` was
/// borrowed; it schedules the (debounced) display refresh.
pub(crate) const WM_APP_DISPLAY: u32 = WM_APP + 3;

/// Posted to the controller window when the display was turned on (`wParam` 1) or off (0) while
/// the `App` was borrowed (the `PBT_POWERSETTINGCHANGE` data is only valid during the message).
pub(crate) const WM_APP_DISPLAY_STATE: u32 = WM_APP + 4;

/// `WM_ACTIVATE` of a popup that arrived while the `App` was borrowed (same parameters).
pub(crate) const WM_APP_ACTIVATE: u32 = WM_APP + 5;

/// Posted to the controller window to close the popup after the message that asked for it.
pub(crate) const WM_APP_CLOSE_POPUP: u32 = WM_APP + 6;

/// The registered `TaskbarCreated` message (Explorer restarted; AppBars must register again).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// Set after a panic was caught in the window procedure: the `App` may be inconsistent, so it
/// is not touched again until the message loop has ended.
static PANICKED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// The `TaskbarCreated` message id (`0` before [`register_class`]).
pub(crate) fn taskbar_created() -> u32 {
    TASKBAR_CREATED.load(Ordering::Relaxed)
}

/// Work to do after the `App` borrow of the current message has ended.
#[derive(Debug)]
pub(crate) enum Deferred {
    /// Show the power menu (a modal loop).
    PowerMenu {
        /// Owner of the menu (the hidden controller window).
        owner: HWND,
        /// Screen point the menu is anchored at.
        anchor: POINT,
        /// Open the menu above the anchor (bottom bars).
        upwards: bool,
        /// The entries.
        entries: Vec<crate::power::MenuEntry>,
    },
    /// Show the windows of a taskbar button (a modal loop).
    WindowMenu {
        /// Owner of the menu (the hidden controller window).
        owner: HWND,
        /// Screen point the menu is anchored at.
        anchor: POINT,
        /// Open the menu above the anchor (bottom bars).
        upwards: bool,
        /// The windows.
        entries: Vec<crate::widget::WindowMenuEntry>,
    },
}

/// Makes `app` the application of this (UI) thread. Returns `false` (and drops `app`) if the
/// slot is in use, which would be a programming error.
pub(crate) fn install(app: App) -> bool {
    let rejected = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => {
            *slot = Some(app);
            None
        }
        Err(_) => Some(app),
    });
    // Dropped outside of the borrow.
    rejected.is_none()
}

/// Removes and returns the application (after the message loop ended). The caller drops it
/// outside of the borrow, so the window messages sent while the windows are destroyed find no
/// application instead of a borrowed one.
pub(crate) fn uninstall() -> Option<App> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut slot| slot.take()))
}

/// Runs `f` with the application, unless it is missing or already borrowed.
pub(crate) fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut slot| slot.as_mut().map(f)))
}

/// Registers the window class.
pub(crate) fn register_class(instance: HINSTANCE) -> windows::core::Result<()> {
    // SAFETY: loading a predefined system cursor has no preconditions.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }?;
    let class = WNDCLASSEXW {
        // The structure is 80 bytes; the cast cannot truncate.
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        hCursor: cursor,
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    // SAFETY: `class` is fully initialised; the class name is a static string.
    if unsafe { RegisterClassExW(&raw const class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    // SAFETY: static, NUL-terminated message name.
    let id = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    TASKBAR_CREATED.store(id, Ordering::Relaxed);
    Ok(())
}

/// Lets the shell's messages through the UIPI message filter of `hwnd` (P4-M1).
///
/// The daemon may run elevated and starts the bar with its own token, so the bar can run at a
/// higher integrity level than Explorer. Windows then silently drops the registered
/// `TaskbarCreated` broadcast and the AppBar callback message (`WM_APP_APPBAR`), which Explorer
/// sends from medium integrity: the bar would neither register again after an Explorer restart
/// nor hide for fullscreen applications. Both are plain notifications without pointers, so
/// allowing them is safe. For a bar that is not elevated the call changes nothing.
pub(crate) fn allow_shell_messages(hwnd: HWND) {
    for msg in [taskbar_created(), appbar::WM_APP_APPBAR] {
        if msg == 0 {
            continue;
        }
        // SAFETY: our own window; no CHANGEFILTERSTRUCT is requested.
        if let Err(e) = unsafe { ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None) } {
            tracing::debug!("ChangeWindowMessageFilterEx({msg:#x}) failed: {e}");
        }
    }
}

/// Creates the hidden controller window. It is a (never shown) top-level window rather than a
/// message-only window because only top-level windows receive the broadcasts the bar needs
/// (`WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`, `WM_POWERBROADCAST`, `TaskbarCreated`,
/// `WM_ENDSESSION`).
pub(crate) fn create_controller(instance: HINSTANCE) -> windows::core::Result<HWND> {
    // SAFETY: the class is registered; the strings are static; no creation parameter.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS_NAME,
            WINDOW_TITLE,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }?;
    allow_shell_messages(hwnd);
    Ok(hwnd)
}

/// Creates a (hidden) bar window at `rect`.
///
/// * `WS_EX_NOACTIVATE`: clicking the bar never takes the focus from the user's window.
/// * `WS_EX_TOOLWINDOW`: no taskbar button, not in Alt+Tab.
/// * `WS_EX_NOREDIRECTIONBITMAP`: the content comes only from the DirectComposition visual,
///   which gives per-pixel alpha without a redirection surface.
/// * `WS_EX_TOPMOST` only when the bar does not reserve its screen space: windows may then
///   overlap the bar's area and must not cover it.
pub(crate) fn create_bar_window(instance: HINSTANCE, rect: Rect, topmost: bool) -> windows::core::Result<HWND> {
    let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
    if topmost {
        ex_style |= WS_EX_TOPMOST;
    }
    // SAFETY: the class is registered; the strings are static; no creation parameter.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            WINDOW_TITLE,
            WS_POPUP,
            rect.x,
            rect.y,
            rect.width.max(1),
            rect.height.max(1),
            None,
            None,
            Some(instance),
            None,
        )
    }?;
    allow_shell_messages(hwnd);
    Ok(hwnd)
}

/// Runs the message loop until `WM_QUIT`; returns the exit code passed to `PostQuitMessage`.
pub(crate) fn run_message_loop() -> u8 {
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid out pointer; messages of every window of the thread.
        let result = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
        match result.0 {
            0 => return u8::try_from(msg.wParam.0).unwrap_or(exit::FAILURE),
            -1 => {
                tracing::error!("GetMessageW failed: {}", windows::core::Error::from_thread());
                return exit::FAILURE;
            }
            _ => {
                // No keyboard input reaches the bar (it is never activated), so
                // TranslateMessage is not needed.
                // SAFETY: `msg` was filled by GetMessageW.
                unsafe { DispatchMessageW(&raw const msg) };
            }
        }
    }
}

fn default(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwards the unmodified arguments of a message received by the window procedure.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn post_quit(code: u8) {
    // SAFETY: no preconditions; posts WM_QUIT to this thread's queue.
    unsafe { PostQuitMessage(i32::from(code)) };
}

/// The window procedure of every window of the class.
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A panic must not unwind into user32 (that would abort without cleanup). The panic hook
    // has already logged it and released the AppBars; end the message loop.
    match catch_unwind(AssertUnwindSafe(|| dispatch(hwnd, msg, wparam, lparam))) {
        Ok(result) => result,
        Err(_) => {
            PANICKED.store(true, Ordering::Release);
            post_quit(exit::FAILURE);
            default(hwnd, msg, wparam, lparam)
        }
    }
}

fn dispatch(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(result) = stateless(hwnd, msg, wparam, lparam) {
        return result;
    }
    let mut deferred = None;
    let handled = APP
        .try_with(|cell| match cell.try_borrow_mut() {
            Ok(mut slot) => slot.as_mut().and_then(|app| app.handle(hwnd, msg, wparam, lparam, &mut deferred)),
            Err(_) => reentrant(hwnd, msg, wparam, lparam),
        })
        .ok()
        .flatten();
    if let Some(work) = deferred {
        run_deferred(work);
    }
    handled.unwrap_or_else(|| default(hwnd, msg, wparam, lparam))
}

/// Messages handled without the application state.
fn stateless(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if PANICKED.load(Ordering::Acquire) {
        return Some(default(hwnd, msg, wparam, lparam));
    }
    match msg {
        WM_PAINT => {
            // The content is a DirectComposition visual; there is nothing to paint. Validating
            // is required, or WM_PAINT would be generated again and again.
            // SAFETY: plain call on our own window.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        // Clicks never activate the bar (in addition to WS_EX_NOACTIVATE).
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
        WM_QUERYENDSESSION => Some(LRESULT(1)),
        WM_ENDSESSION => {
            let end = EndSession::end(wparam.0, lparam.0);
            if end.stops() {
                // At the end of the session the process may be terminated as soon as this
                // returns: release the screen space now, the regular cleanup may never run. An
                // installer (Restart Manager) does not terminate it; the bar then exits through
                // the message loop with 0, so the window manager does not restart it.
                tracing::debug!(reason = end.reason(), "stopping");
                appbar::remove_all();
                post_quit(exit::OK);
            }
            Some(LRESULT(0))
        }
        // `taskkill` (without /F) and other tools ask windows to close: exit cleanly.
        WM_CLOSE => {
            post_quit(exit::OK);
            Some(LRESULT(0))
        }
        // Required by the AppBar protocol.
        WM_WINDOWPOSCHANGED => {
            if appbar::is_registered(hwnd) {
                appbar::window_pos_changed(hwnd);
            }
            Some(default(hwnd, msg, wparam, lparam))
        }
        // Bars: required by the AppBar protocol. Popups handle activation in the `App`.
        WM_ACTIVATE if appbar::is_registered(hwnd) => {
            appbar::activate(hwnd);
            Some(default(hwnd, msg, wparam, lparam))
        }
        _ => None,
    }
}

fn repost(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    // SAFETY: posting a message to our own window has no memory safety preconditions; the
    // parameters are plain values (never pointers) for every message reposted here.
    if let Err(e) = unsafe { PostMessageW(Some(hwnd), msg, wparam, lparam) } {
        tracing::warn!("cannot defer message {msg:#x}: {e}");
    }
    Some(LRESULT(0))
}

/// A message that arrived while the `App` was borrowed (see the module documentation).
fn reentrant(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        // Shell notifications, session changes and our own wake-ups carry plain values: handle
        // them later.
        appbar::WM_APP_APPBAR | WM_APP_MAILBOX | WM_APP_DISPLAY | WM_APP_DISPLAY_STATE | WM_WTSSESSION_CHANGE => {
            repost(hwnd, msg, wparam, lparam)
        }
        WM_POWERBROADCAST if wparam.0 == PBT_POWERSETTINGCHANGE as usize => {
            // SAFETY: the lParam of a PBT_POWERSETTINGCHANGE notification that is being handled.
            match unsafe { system::display_state(lparam) } {
                Some(on) => repost(hwnd, WM_APP_DISPLAY_STATE, WPARAM(usize::from(on)), LPARAM(0)),
                None => None,
            }
        }
        // A popup losing the activation while the `App` is busy: handled right after.
        WM_ACTIVATE => {
            let _ = repost(hwnd, WM_APP_ACTIVATE, wparam, LPARAM(0));
            None
        }
        // Resume notifications carry plain values; the answer (TRUE) is given now.
        WM_POWERBROADCAST => {
            let _ = repost(hwnd, msg, wparam, LPARAM(0));
            Some(LRESULT(1))
        }
        m if m != 0 && m == taskbar_created() => repost(hwnd, msg, WPARAM(0), LPARAM(0)),
        // The lParam of WM_DPICHANGED points to a RECT that is only valid now; the display
        // refresh re-reads everything anyway.
        WM_DPICHANGED | WM_DISPLAYCHANGE => repost(hwnd, WM_APP_DISPLAY, WPARAM(0), LPARAM(0)),
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => {
            let _ = repost(hwnd, WM_APP_DISPLAY, WPARAM(0), LPARAM(0));
            None
        }
        _ => None,
    }
}

fn run_deferred(work: Deferred) {
    match work {
        Deferred::PowerMenu { owner, anchor, upwards, entries } => {
            if let Some(commands) = power::show_menu(owner, anchor, upwards, &entries) {
                // The borrow of the message that opened the menu has ended.
                if with_app(|app| app.send_commands(commands)).is_none() {
                    tracing::warn!("cannot run the commands of the power menu: the bar is busy");
                }
            }
        }
        Deferred::WindowMenu { owner, anchor, upwards, entries } => {
            let items: Vec<(String, bool)> = entries.iter().map(|e| (e.title.clone(), e.checked)).collect();
            let Some(chosen) = super::tasks::show_window_menu(owner, anchor, upwards, &items) else { return };
            let Some(entry) = entries.into_iter().nth(chosen) else { return };
            // The borrow of the message that opened the menu has ended.
            if with_app(|app| app.run_window_choice(entry.action)).is_none() {
                tracing::warn!("cannot run the entry of the window menu: the bar is busy");
            }
        }
    }
}

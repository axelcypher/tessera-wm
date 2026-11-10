//! The platform thread: hidden window, WinEvent hooks, hotkeys, tray icon, raw mouse input and
//! system broadcasts.
//!
//! All callbacks are cheap: they translate the notification into a [`Msg`] for the manager.
//! The thread is re-entrant (modal menu loops and cross-process sends dispatch WinEvent
//! callbacks while another callback is running), so state is kept in separate thread locals that
//! are only borrowed for short, non-reentrant operations, and every borrow is a `try_borrow`.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use tessera_common::end_session::EndSession;
use tessera_config::Hotkey;
use tessera_config::hotkey::Modifiers;
use tessera_core::Color;
use tessera_core::Stackbar;
use tessera_core::settings::{BorderSettings, StackbarSettings};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, LASTINPUTINFO, MAPVK_VK_TO_VSC, MOD_NOREPEAT, MapVirtualKeyW,
    RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU,
    VK_RBUTTON, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE, RegisterRawInputDevices};
use windows::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART,
    GA_ROOT, GetAncestor, GetCursorPos, GetForegroundWindow, GetMessageW, KillTimer, MSG, MSGFLT_ALLOW, OBJID_WINDOW,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SM_CXSMICON, SetTimer, TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ENDSESSION, WM_HOTKEY, WM_INPUT, WM_LBUTTONDBLCLK, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP, WindowFromPoint,
};
use windows::core::w;

use super::app_icon::{IconLoader, LoadedIcon};
use super::border::Border;
use super::info::window_id;
use super::stackbar::Stackbars;
use super::tray::{Tray, WM_TRAY};
use crate::desktop_icons::activity::{self, ActivityWatch, DesktopProbe, Under};
use crate::hotkeys::KeyBinding;
use crate::msg::{Msg, RawEvent, RawKind, StopSignal, TrayCommand};
use crate::platform::TrayStatus;

/// Posted to wake the platform thread when commands are queued.
const WM_UI_COMMAND: u32 = WM_APP + 1;
/// Timer used to re-check the window under the cursor after throttled mouse input.
const FFM_TIMER: usize = 1;
/// Timer used to re-add the tray icon when Explorer restarted during a re-entrant call.
const TRAY_RETRY_TIMER: usize = 2;
/// Timer that registers hotkeys again after their key combination was passed to an application.
const PASS_TIMER: usize = 3;
/// Timer of the looks for activity over the desktop (auto-hiding desktop icons, every
/// [`activity::LOOK_MS`] while auto-hide watches).
const DESKTOP_TIMER: usize = 4;
/// How long a passed-through hotkey stays unregistered (the injected keys must be processed
/// first, or they would trigger the hotkey again).
const PASS_THROUGH_MS: u32 = 60;
/// Minimum interval between focus follows mouse checks.
const FFM_INTERVAL_MS: u64 = 40;
const WTS_SESSION_LOCK: usize = 0x7;
const WTS_SESSION_UNLOCK: usize = 0x8;
const DBT_DEVNODES_CHANGED: usize = 0x0007;
/// Upper bound for waiting on the manager when the session ends.
const END_SESSION_WAIT: Duration = Duration::from_secs(4);

/// Whether `WM_ENDSESSION` has to wait until the manager restored the windows before it
/// returns. Only at the end of the session: Windows terminates the process right after the
/// message. An installer (the Restart Manager) does not terminate it but waits for Tessera to
/// exit by itself; there the message returns at once and Tessera stops the regular way (the
/// manager restores the windows and then ends the message loop).
fn end_session_waits(end: EndSession) -> bool {
    end.terminates_process()
}

/// Commands for the platform thread.
#[derive(Debug, Clone)]
pub enum UiCmd {
    /// Replace the registered hotkeys.
    SetHotkeys(Vec<KeyBinding>),
    /// Let the focused application receive a registered key combination.
    PassThrough(Hotkey),
    /// Enable or disable focus follows mouse tracking.
    FocusFollowsMouse(bool),
    /// Enable or disable the reports of activity over the desktop (desktop icons).
    DesktopTracking(bool),
    /// Observe location changes of these processes.
    WatchProcesses(Vec<u32>),
    /// Update the tray icon.
    Tray(TrayStatus),
    /// Show a notification.
    Notify {
        /// Title.
        title: String,
        /// Text.
        body: String,
    },
    /// Announce the update offered (a click on the notification asks to install it).
    NotifyUpdate {
        /// Title.
        title: String,
        /// Text.
        body: String,
    },
    /// Draw the overlay border around a window.
    BorderShow {
        /// Target window.
        window: tessera_core::WindowId,
        /// Colour.
        color: Color,
    },
    /// Remove the overlay border from a window.
    BorderHide {
        /// Target window.
        window: tessera_core::WindowId,
    },
    /// New border settings.
    BorderSettings(BorderSettings),
    /// Display exactly these stackbars.
    Stackbars(Vec<Stackbar>),
    /// New stackbar appearance.
    StackbarSettings(StackbarSettings),
    /// A program icon read in the background for the stackbars.
    StackbarIcon(LoadedIcon),
    /// Leave the message loop.
    Quit,
}

/// Handle used by other threads to send commands to the platform thread.
#[derive(Debug, Clone)]
pub struct UiHandle {
    window: isize,
    tx: Sender<UiCmd>,
}

impl UiHandle {
    /// Queues a command and wakes the platform thread.
    pub fn send(&self, cmd: UiCmd) {
        if self.tx.send(cmd).is_ok() {
            // SAFETY: posting to our own window from any thread is allowed.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.window as *mut core::ffi::c_void)),
                    WM_UI_COMMAND,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

thread_local! {
    static MSG_TX: OnceCell<Sender<Msg>> = const { OnceCell::new() };
    static CMD_RX: OnceCell<Receiver<UiCmd>> = const { OnceCell::new() };
    static DONE_RX: OnceCell<Receiver<()>> = const { OnceCell::new() };
    static STOP: OnceCell<StopSignal> = const { OnceCell::new() };
    static BORDER: RefCell<Option<Border>> = const { RefCell::new(None) };
    static STACKBARS: RefCell<Option<Stackbars>> = const { RefCell::new(None) };
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static HOTKEYS: RefCell<Vec<KeyBinding>> = const { RefCell::new(Vec::new()) };
    /// Indices into HOTKEYS that are unregistered while their keys are passed through.
    static PASSING: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static LOCATION_HOOKS: RefCell<HashMap<u32, isize>> = RefCell::new(HashMap::new());
    static GLOBAL_HOOKS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    /// Focus follows mouse wants the mouse input.
    static FFM: Cell<bool> = const { Cell::new(false) };
    /// The desktop icons want to know about activity over the desktop.
    static DESKTOP_TRACKING: Cell<bool> = const { Cell::new(false) };
    /// Raw mouse input is registered (for focus follows mouse).
    static RAW_MOUSE: Cell<bool> = const { Cell::new(false) };
    /// What the looks for activity over the desktop found so far.
    static DESKTOP_WATCH: RefCell<ActivityWatch> = const { RefCell::new(ActivityWatch::new()) };
    /// The last top level window under the cursor and whether it is the desktop.
    static DESKTOP_LAST_ROOT: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    /// The last foreground window and whether it is the desktop.
    static DESKTOP_LAST_FOREGROUND: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    static FFM_LAST_CHECK: Cell<u64> = const { Cell::new(0) };
    static FFM_LAST_WINDOW: Cell<isize> = const { Cell::new(0) };
    static FFM_TIMER_PENDING: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static SESSION_REGISTERED: Cell<bool> = const { Cell::new(false) };
    static START: std::time::Instant = std::time::Instant::now();
}

fn send(msg: Msg) {
    MSG_TX.with(|tx| {
        if let Some(tx) = tx.get() {
            let _ = tx.send(msg);
        }
    });
}

fn tick_ms() -> u64 {
    START.with(|s| u64::try_from(s.elapsed().as_millis()).unwrap_or(u64::MAX))
}

/// The platform thread's window and hooks.
#[derive(Debug)]
pub struct Ui {
    window: HWND,
    handle: UiHandle,
}

impl Ui {
    /// Creates the hidden window, installs the hooks and (optionally) the tray icon. Must be
    /// called on the thread that will run [`Self::run`].
    pub fn create(
        msg_tx: Sender<Msg>,
        manager_done: Receiver<()>,
        stop: StopSignal,
        tray: bool,
        border: BorderSettings,
        stackbar: StackbarSettings,
    ) -> windows::core::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        MSG_TX.with(|c| {
            let _ = c.set(msg_tx);
        });
        CMD_RX.with(|c| {
            let _ = c.set(rx);
        });
        DONE_RX.with(|c| {
            let _ = c.set(manager_done);
        });
        STOP.with(|c| {
            let _ = c.set(stop);
        });
        // SAFETY: class registration and creation of our own window with static strings.
        let window = unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("TesseraDaemon"),
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            // A hidden top level window (not message-only: those miss broadcasts such as
            // WM_DISPLAYCHANGE and TaskbarCreated).
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("TesseraDaemon"),
                w!("Tessera"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?
        };
        // SAFETY: plain registration calls for our own window.
        unsafe {
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            TASKBAR_CREATED.with(|c| c.set(taskbar_created));
            // An elevated daemon must still receive these from Explorer (UIPI).
            for m in [taskbar_created, WM_TRAY, WM_CONTEXTMENU, WM_COMMAND] {
                let _ = ChangeWindowMessageFilterEx(window, m, MSGFLT_ALLOW, None);
            }
            if WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION).is_ok() {
                SESSION_REGISTERED.with(|c| c.set(true));
            }
        }
        install_global_hooks();
        // Windows 11 (build 22000) draws rounded window corners.
        let rounded = super::os_build() >= 22_000;
        match Border::create(border, rounded) {
            Ok(b) => BORDER.with(|c| *c.borrow_mut() = Some(b)),
            Err(e) => tracing::warn!(error = %e, "cannot create the overlay border window"),
        }
        let handle = UiHandle { window: window.0 as isize, tx };
        let icons = handle.clone();
        let mut bars = Stackbars::with_icon_loader(IconLoader::new(move |icon| icons.send(UiCmd::StackbarIcon(icon))));
        bars.set_settings(stackbar);
        Stackbars::set_click_handler(send);
        STACKBARS.with(|c| *c.borrow_mut() = Some(bars));
        if tray {
            // SAFETY: GetSystemMetricsForDpi has no preconditions.
            let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, super::system_dpi()) }.max(16);
            TRAY.with(|c| *c.borrow_mut() = Some(Tray::new(window, size)));
        }
        Ok(Self { window, handle })
    }

    /// A handle for other threads.
    #[must_use]
    pub fn handle(&self) -> UiHandle {
        self.handle.clone()
    }

    /// Runs the message loop until [`UiCmd::Quit`] or the end of the session.
    pub fn run(self) {
        let mut msg = MSG::default();
        // SAFETY: standard message loop on the thread that owns the window.
        unsafe {
            loop {
                // 0 means WM_QUIT, -1 an error (an invalid window handle): both end the loop.
                let r = GetMessageW(&raw mut msg, None, 0, 0).0;
                if r == 0 || r == -1 {
                    if r == -1 {
                        tracing::error!("GetMessageW failed; stopping the platform thread");
                    }
                    break;
                }
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
        self.cleanup();
    }

    fn cleanup(&self) {
        GLOBAL_HOOKS.with(|h| {
            for hook in h.borrow_mut().drain(..) {
                // SAFETY: hooks installed by this thread.
                unsafe {
                    let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut core::ffi::c_void));
                }
            }
        });
        set_location_hooks(&[]);
        set_hotkeys(self.window, Vec::new());
        set_desktop_tracking(self.window, false);
        set_ffm(self.window, false);
        TRAY.with(|c| c.borrow_mut().take());
        BORDER.with(|c| c.borrow_mut().take());
        STACKBARS.with(|c| c.borrow_mut().take());
        if SESSION_REGISTERED.with(Cell::get) {
            // SAFETY: registered for this window in `create`.
            unsafe {
                let _ = WTSUnRegisterSessionNotification(self.window);
            }
        }
    }
}

fn install_global_hooks() {
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ];
    let mut hooks = Vec::new();
    for (min, max) in ranges {
        // SAFETY: out-of-context hook with a static callback, called on this thread.
        let hook = unsafe {
            SetWinEventHook(min, max, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
        };
        if hook.is_invalid() {
            tracing::error!(min, max, "cannot install a WinEvent hook");
        } else {
            hooks.push(hook.0 as isize);
        }
    }
    GLOBAL_HOOKS.with(|h| *h.borrow_mut() = hooks);
}

/// Location changes are frequent (every caret and window move on the desktop); they are only
/// observed for processes that own managed windows.
fn set_location_hooks(pids: &[u32]) {
    LOCATION_HOOKS.with(|cell| {
        let Ok(mut hooks) = cell.try_borrow_mut() else { return };
        hooks.retain(|pid, hook| {
            if pids.contains(pid) {
                return true;
            }
            // SAFETY: hook installed by this thread.
            unsafe {
                let _ = UnhookWinEvent(HWINEVENTHOOK(*hook as *mut core::ffi::c_void));
            }
            false
        });
        for pid in pids {
            if hooks.contains_key(pid) {
                continue;
            }
            // SAFETY: out-of-context hook restricted to one process.
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(win_event),
                    *pid,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if !hook.is_invalid() {
                hooks.insert(*pid, hook.0 as isize);
            }
        }
    });
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        return;
    }
    let kind = match event {
        EVENT_OBJECT_SHOW => RawKind::Shown,
        EVENT_OBJECT_UNCLOAKED => RawKind::Uncloaked,
        EVENT_OBJECT_HIDE => RawKind::Hidden,
        EVENT_OBJECT_CLOAKED => RawKind::Cloaked,
        EVENT_OBJECT_DESTROY => RawKind::Destroyed,
        EVENT_SYSTEM_MINIMIZESTART => RawKind::MinimizeStart,
        EVENT_SYSTEM_MINIMIZEEND => RawKind::MinimizeEnd,
        EVENT_SYSTEM_FOREGROUND => RawKind::Foreground,
        EVENT_SYSTEM_MOVESIZESTART => RawKind::MoveSizeStart,
        EVENT_SYSTEM_MOVESIZEEND => RawKind::MoveSizeEnd,
        EVENT_OBJECT_NAMECHANGE => RawKind::NameChanged,
        EVENT_OBJECT_LOCATIONCHANGE => RawKind::LocationChanged,
        _ => return,
    };
    BORDER.with(|cell| {
        if let Ok(mut border) = cell.try_borrow_mut()
            && let Some(b) = border.as_mut()
        {
            b.on_event(kind, hwnd);
        }
    });
    send(Msg::Raw(RawEvent { kind, window: window_id(hwnd) }));
}

fn register(window: HWND, id: i32, binding: KeyBinding) -> windows::core::Result<()> {
    let mut modifiers = HOT_KEY_MODIFIERS(binding.key.modifiers.bits());
    if !binding.repeat {
        modifiers |= MOD_NOREPEAT;
    }
    // SAFETY: registration for our own window.
    unsafe { RegisterHotKey(Some(window), id, modifiers, u32::from(binding.key.key.vk)) }
}

fn set_hotkeys(window: HWND, keys: Vec<KeyBinding>) -> Vec<(Hotkey, String)> {
    let mut errors = Vec::new();
    let passing = PASSING.with(|p| p.try_borrow_mut().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default());
    HOTKEYS.with(|cell| {
        let Ok(mut current) = cell.try_borrow_mut() else { return };
        // Keys that are being passed through right now (e.g. the key that ended a one-shot mode):
        // the injected key may not have reached the application yet.
        let passed: Vec<Hotkey> = passing.iter().filter_map(|i| current.get(*i).map(|b| b.key)).collect();
        for id in 1..=current.len() {
            // SAFETY: ids registered by this thread for this window.
            unsafe {
                let _ = UnregisterHotKey(Some(window), i32::try_from(id).unwrap_or(i32::MAX));
            }
        }
        current.clear();
        let deferred = still_passing(&passed, &keys);
        for binding in keys {
            let index = current.len();
            let id = i32::try_from(index + 1).unwrap_or(i32::MAX);
            if deferred.contains(&index) {
                // Registered with the others once the pass-through ends (`end_pass_through`).
            } else if let Err(e) = register(window, id, binding) {
                errors.push((binding.key, e.message()));
            }
            // A failed registration keeps its id slot so that ids stay aligned with the list.
            current.push(binding);
        }
        if !deferred.is_empty() {
            PASSING.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    p.extend(deferred.iter().copied());
                }
            });
        }
    });
    errors
}

/// The indices of the new hotkeys whose combination is being passed through to the focused
/// application (`passed`): registering one now could catch the injected key itself, so it is
/// registered when the pass-through ends.
fn still_passing(passed: &[Hotkey], keys: &[KeyBinding]) -> Vec<usize> {
    keys.iter().enumerate().filter(|(_, b)| passed.contains(&b.key)).map(|(i, _)| i).collect()
}

/// Virtual keys that need `KEYEVENTF_EXTENDEDKEY` when injected.
fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5)
}

/// A keyboard input event for `vk` (`up`: release).
fn key_input(vk: u16, up: bool) -> INPUT {
    // SAFETY: MapVirtualKeyW has no preconditions.
    let scan = u16::try_from(unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) }).unwrap_or(0);
    let mut flags = if is_extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// The input events that type `key` now: the key, wrapped in presses and releases of the
/// modifiers of the combination that the user no longer holds (the hotkey travelled through two
/// threads before it is passed on; the application must get Ctrl+W, not W).
fn pass_through_inputs(key: Hotkey) -> Vec<INPUT> {
    let held = |vk: VIRTUAL_KEY| {
        // SAFETY: GetAsyncKeyState accepts any virtual key code.
        unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
    };
    let missing: Vec<u16> = [
        (Modifiers::CTRL, VK_CONTROL),
        (Modifiers::ALT, VK_MENU),
        (Modifiers::SHIFT, VK_SHIFT),
        (Modifiers::WIN, VK_LWIN),
    ]
    .into_iter()
    .filter(|(m, vk)| key.modifiers.contains(*m) && !held(*vk))
    .map(|(_, vk)| vk.0)
    .collect();
    let mut inputs: Vec<INPUT> = missing.iter().map(|vk| key_input(*vk, false)).collect();
    inputs.push(key_input(key.key.vk, false));
    inputs.push(key_input(key.key.vk, true));
    inputs.extend(missing.iter().rev().map(|vk| key_input(*vk, true)));
    inputs
}

/// Passes a registered key combination to the focused application: the hotkey is unregistered,
/// the key is injected (with the modifiers the user no longer holds) and the hotkey is registered
/// again shortly after.
fn pass_through(window: HWND, key: Hotkey) {
    let index = HOTKEYS.with(|cell| cell.try_borrow().ok().and_then(|k| k.iter().position(|b| b.key == key)));
    let Some(index) = index else { return };
    let id = i32::try_from(index + 1).unwrap_or(i32::MAX);
    // SAFETY: an id registered by this thread for this window.
    unsafe {
        let _ = UnregisterHotKey(Some(window), id);
    }
    let inputs = pass_through_inputs(key);
    // SAFETY: the array of initialised INPUT structures and its element size are passed.
    let sent = unsafe { SendInput(&inputs, i32::try_from(size_of::<INPUT>()).unwrap_or(0)) };
    if sent as usize != inputs.len() {
        tracing::debug!(%key, "the key combination could not be passed to the application");
    }
    PASSING.with(|p| {
        if let Ok(mut p) = p.try_borrow_mut()
            && !p.contains(&index)
        {
            p.push(index);
        }
    });
    // SAFETY: a timer on our own window.
    unsafe {
        SetTimer(Some(window), PASS_TIMER, PASS_THROUGH_MS, None);
    }
}

/// Registers the hotkeys again whose keys were passed through.
fn end_pass_through(window: HWND) {
    // SAFETY: our own timer.
    unsafe {
        let _ = KillTimer(Some(window), PASS_TIMER);
    }
    let pending = PASSING.with(|p| p.try_borrow_mut().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default());
    HOTKEYS.with(|cell| {
        let Ok(current) = cell.try_borrow() else { return };
        for index in pending {
            if let Some(binding) = current.get(index) {
                let id = i32::try_from(index + 1).unwrap_or(i32::MAX);
                if let Err(e) = register(window, id, *binding) {
                    tracing::warn!(key = %binding.key, error = %e, "cannot register the hotkey again");
                }
            }
        }
    });
}

fn set_ffm(window: HWND, enabled: bool) {
    FFM.with(|c| c.set(enabled));
    sync_raw_mouse(window);
}

/// Starts or stops the looks for activity over the desktop: a timer four times per second, not
/// raw input (a mouse with a high report rate would wake the thread up to a thousand times per
/// second).
fn set_desktop_tracking(window: HWND, enabled: bool) {
    if DESKTOP_TRACKING.with(|c| c.replace(enabled)) == enabled {
        return;
    }
    if enabled {
        // Input before now is no activity.
        with_desktop_watch(|w| w.start(&mut WinProbe));
        let interval = u32::try_from(activity::LOOK_MS).unwrap_or(250);
        // SAFETY: periodic timer on our own window.
        unsafe {
            SetTimer(Some(window), DESKTOP_TIMER, interval, None);
        }
    } else {
        // SAFETY: our own timer.
        unsafe {
            let _ = KillTimer(Some(window), DESKTOP_TIMER);
        }
        with_desktop_watch(ActivityWatch::stop);
    }
}

/// Runs `f` on the state of the looks for activity over the desktop (skipped if it is borrowed:
/// the thread is re-entrant).
fn with_desktop_watch<R: Default>(f: impl FnOnce(&mut ActivityWatch) -> R) -> R {
    DESKTOP_WATCH.with(|cell| cell.try_borrow_mut().map(|mut w| f(&mut w)).unwrap_or_default())
}

/// Registers for raw mouse input while focus follows mouse needs it.
fn sync_raw_mouse(window: HWND) {
    let wanted = FFM.with(Cell::get);
    if RAW_MOUSE.with(Cell::get) == wanted {
        return;
    }
    let device = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: if wanted { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if wanted { window } else { HWND::default() },
    };
    // SAFETY: one valid RAWINPUTDEVICE.
    match unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) } {
        Ok(()) => RAW_MOUSE.with(|c| c.set(wanted)),
        Err(e) => tracing::warn!(error = %e, "cannot register for mouse input (focus follows mouse)"),
    }
}

/// The tick count of the last input in this session (keyboard or mouse, `GetLastInputInfo`).
fn last_input_time() -> Option<u32> {
    let mut info = LASTINPUTINFO { cbSize: u32::try_from(size_of::<LASTINPUTINFO>()).unwrap_or(8), dwTime: 0 };
    // SAFETY: valid structure with its size set.
    unsafe { GetLastInputInfo(&raw mut info) }.as_bool().then_some(info.dwTime)
}

fn cursor_position() -> Option<POINT> {
    let mut p = POINT::default();
    // SAFETY: valid output pointer.
    unsafe { GetCursorPos(&raw mut p) }.ok().map(|()| p)
}

/// What the top level window at `p` is (whether it is the desktop is cached per window).
fn under_point(p: POINT) -> Under {
    // SAFETY: WindowFromPoint/GetAncestor only read window state (WindowFromPoint sends hit
    // tests to windows of the calling thread only).
    let root = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
    if root.is_invalid() {
        return Under::Nothing;
    }
    let raw = root.0 as isize;
    let (last, last_desktop) = DESKTOP_LAST_ROOT.with(Cell::get);
    let desktop = if last == raw { last_desktop } else { tessera_common::desktop::is_desktop_window(root) };
    DESKTOP_LAST_ROOT.with(|c| c.set((raw, desktop)));
    if desktop { Under::Desktop } else { Under::Window }
}

/// Whether the desktop has the focus (cached per window).
fn desktop_focused() -> bool {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return false;
    }
    let raw = fg.0 as isize;
    let (last, last_desktop) = DESKTOP_LAST_FOREGROUND.with(Cell::get);
    let desktop = if last == raw { last_desktop } else { tessera_common::desktop::is_desktop_window(fg) };
    DESKTOP_LAST_FOREGROUND.with(|c| c.set((raw, desktop)));
    desktop
}

/// What the looks for activity over the desktop read from Windows (each only when
/// [`ActivityWatch::look`] needs it).
struct WinProbe;

impl DesktopProbe for WinProbe {
    fn last_input(&mut self) -> Option<u32> {
        last_input_time()
    }
    fn cursor(&mut self) -> Option<(i32, i32)> {
        cursor_position().map(|p| (p.x, p.y))
    }
    fn under(&mut self, (x, y): (i32, i32)) -> Under {
        under_point(POINT { x, y })
    }
    fn desktop_focused(&mut self) -> bool {
        desktop_focused()
    }
    fn modifiers_down(&mut self) -> bool {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|vk| {
            // SAFETY: GetAsyncKeyState accepts any virtual key code and only reads the key state.
            unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
        })
    }
}

/// One look for activity over the desktop (every [`activity::LOOK_MS`] while auto-hide
/// watches): without input since the last look (`GetLastInputInfo`) that is all; what counts as
/// activity and when the manager hears of it is decided by [`ActivityWatch::look`].
fn desktop_look() {
    if with_desktop_watch(|w| w.look(&mut WinProbe, tick_ms())) {
        send(Msg::DesktopActivity);
    }
}

fn mouse_button_down() -> bool {
    // SAFETY: GetAsyncKeyState has no preconditions.
    unsafe {
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|vk| (GetAsyncKeyState(i32::from(vk.0)) as u16 & 0x8000) != 0)
    }
}

fn ffm_check() {
    FFM_LAST_CHECK.with(|c| c.set(tick_ms()));
    if mouse_button_down() {
        return;
    }
    let mut p = POINT::default();
    // SAFETY: valid output pointer; WindowFromPoint/GetAncestor only read window state.
    let root = unsafe {
        if GetCursorPos(&raw mut p).is_err() {
            return;
        }
        GetAncestor(WindowFromPoint(p), GA_ROOT)
    };
    if root.is_invalid() {
        return;
    }
    let raw = root.0 as isize;
    if FFM_LAST_WINDOW.with(Cell::get) == raw {
        return;
    }
    FFM_LAST_WINDOW.with(|c| c.set(raw));
    let is_border =
        BORDER.with(|cell| cell.try_borrow().ok().and_then(|b| b.as_ref().map(Border::window)) == Some(root));
    let is_stackbar =
        STACKBARS.with(|cell| cell.try_borrow().ok().is_some_and(|b| b.as_ref().is_some_and(|b| b.contains(root))));
    if !is_border && !is_stackbar {
        send(Msg::MouseEntered(window_id(root)));
    }
}

fn on_mouse_input(window: HWND) {
    let now = tick_ms();
    if !FFM.with(Cell::get) {
        return;
    }
    if now.saturating_sub(FFM_LAST_CHECK.with(Cell::get)) >= FFM_INTERVAL_MS {
        ffm_check();
    } else if !FFM_TIMER_PENDING.with(Cell::get) {
        // Make sure the final position is evaluated once the mouse stops.
        // SAFETY: timer on our own window.
        unsafe {
            SetTimer(Some(window), FFM_TIMER, u32::try_from(FFM_INTERVAL_MS).unwrap_or(40), None);
        }
        FFM_TIMER_PENDING.with(|c| c.set(true));
    }
}

fn process_commands(window: HWND) {
    let commands: Vec<UiCmd> = CMD_RX.with(|rx| rx.get().map(|rx| rx.try_iter().collect()).unwrap_or_default());
    for cmd in commands {
        match cmd {
            UiCmd::PassThrough(key) => pass_through(window, key),
            UiCmd::SetHotkeys(keys) => {
                let errors = set_hotkeys(window, keys);
                if !errors.is_empty() {
                    send(Msg::HotkeyErrors(errors));
                }
            }
            UiCmd::FocusFollowsMouse(enabled) => set_ffm(window, enabled),
            UiCmd::DesktopTracking(enabled) => set_desktop_tracking(window, enabled),
            UiCmd::WatchProcesses(pids) => set_location_hooks(&pids),
            UiCmd::Tray(status) => TRAY.with(|cell| {
                if let Ok(mut tray) = cell.try_borrow_mut()
                    && let Some(t) = tray.as_mut()
                {
                    t.set_status(status.paused, &status.tooltip, status.update);
                }
            }),
            UiCmd::Notify { title, body } => TRAY.with(|cell| {
                if let Ok(mut tray) = cell.try_borrow_mut()
                    && let Some(t) = tray.as_mut()
                {
                    t.notify(&title, &body, true, false);
                }
            }),
            UiCmd::NotifyUpdate { title, body } => TRAY.with(|cell| {
                if let Ok(mut tray) = cell.try_borrow_mut()
                    && let Some(t) = tray.as_mut()
                {
                    t.notify(&title, &body, false, true);
                }
            }),
            UiCmd::BorderShow { window: target, color } => with_border(|b| b.show(target, color)),
            UiCmd::BorderHide { window: target } => with_border(|b| b.hide_for(target)),
            UiCmd::BorderSettings(settings) => with_border(|b| b.set_settings(settings)),
            UiCmd::Stackbars(bars) => {
                with_border(|b| b.set_stackbars(&bars));
                STACKBARS.with(|cell| {
                    if let Ok(mut s) = cell.try_borrow_mut()
                        && let Some(s) = s.as_mut()
                    {
                        s.set(bars);
                    }
                });
            }
            UiCmd::StackbarSettings(settings) => STACKBARS.with(|cell| {
                if let Ok(mut s) = cell.try_borrow_mut()
                    && let Some(s) = s.as_mut()
                {
                    s.set_settings(settings);
                }
            }),
            UiCmd::StackbarIcon(icon) => STACKBARS.with(|cell| {
                if let Ok(mut s) = cell.try_borrow_mut()
                    && let Some(s) = s.as_mut()
                {
                    s.icon_loaded(icon);
                }
            }),
            UiCmd::Quit => {
                // SAFETY: destroying our own window ends the message loop (WM_DESTROY).
                unsafe {
                    let _ = DestroyWindow(window);
                }
                return;
            }
        }
    }
}

fn with_border(f: impl FnOnce(&mut Border)) {
    BORDER.with(|cell| {
        if let Ok(mut border) = cell.try_borrow_mut()
            && let Some(b) = border.as_mut()
        {
            f(b);
        }
    });
}

fn show_tray_menu(window: HWND) {
    let (paused, update) = TRAY.with(|cell| {
        cell.try_borrow().ok().and_then(|t| t.as_ref().map(|t| (t.paused(), t.update()))).unwrap_or((false, None))
    });
    // No borrow is held while the modal menu loop runs.
    if let Some(cmd) = Tray::menu(window, paused, update.as_deref()) {
        send(Msg::Tray(cmd));
    }
}

unsafe extern "system" fn window_proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_UI_COMMAND => {
            process_commands(window);
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0;
            let key = HOTKEYS.with(|cell| {
                cell.try_borrow().ok().and_then(|k| id.checked_sub(1).and_then(|i| k.get(i).map(|b| b.key)))
            });
            if let Some(key) = key {
                send(Msg::Hotkey(key));
            }
            if DESKTOP_TRACKING.with(Cell::get) {
                // Tessera's hotkeys are no activity over the desktop.
                with_desktop_watch(|w| w.hotkey(last_input_time()));
            }
            LRESULT(0)
        }
        WM_INPUT => {
            on_mouse_input(window);
            // SAFETY: default processing releases the raw input buffer.
            unsafe { DefWindowProcW(window, msg, wparam, lparam) }
        }
        WM_TIMER if wparam.0 == PASS_TIMER => {
            end_pass_through(window);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TRAY_RETRY_TIMER => {
            // SAFETY: our own timer.
            unsafe {
                let _ = KillTimer(Some(window), TRAY_RETRY_TIMER);
            }
            let msg = TASKBAR_CREATED.with(Cell::get);
            // SAFETY: re-delivers the TaskbarCreated handling to ourselves.
            unsafe { window_proc(window, msg, WPARAM(0), LPARAM(0)) }
        }
        WM_TIMER if wparam.0 == DESKTOP_TIMER => {
            if DESKTOP_TRACKING.with(Cell::get) {
                desktop_look();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == FFM_TIMER => {
            // SAFETY: our own timer.
            unsafe {
                let _ = KillTimer(Some(window), FFM_TIMER);
            }
            FFM_TIMER_PENDING.with(|c| c.set(false));
            ffm_check();
            LRESULT(0)
        }
        WM_TRAY => {
            // NOTIFYICON_VERSION_4: the event is in the low word of lparam.
            let event = (lparam.0 & 0xffff) as u32;
            match event {
                WM_CONTEXTMENU | WM_RBUTTONUP => show_tray_menu(window),
                WM_LBUTTONDBLCLK => send(Msg::Tray(TrayCommand::OpenSettings)),
                NIN_BALLOONUSERCLICK => {
                    let update =
                        TRAY.with(|cell| cell.try_borrow().ok().and_then(|t| t.as_ref().map(Tray::update_balloon)));
                    if update == Some(true) {
                        send(Msg::Tray(TrayCommand::InstallUpdate));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            send(Msg::DisplayChanged);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Work area changes, scaling changes of monitors without a taskbar and other display
            // related settings arrive here. The manager debounces and only acts if the monitor
            // configuration really changed, so every notification is forwarded.
            send(Msg::DisplayChanged);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            send(Msg::DisplayChanged);
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            if wparam.0 == DBT_DEVNODES_CHANGED {
                send(Msg::DisplayChanged);
            }
            LRESULT(1)
        }
        WM_WTSSESSION_CHANGE => {
            match wparam.0 {
                WTS_SESSION_LOCK => send(Msg::SessionLocked(true)),
                WTS_SESSION_UNLOCK => send(Msg::SessionLocked(false)),
                _ => {}
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            let event = u32::try_from(wparam.0).unwrap_or(0);
            if event == PBT_APMRESUMEAUTOMATIC || event == PBT_APMRESUMESUSPEND {
                send(Msg::Resumed);
            }
            LRESULT(1)
        }
        // Tessera never refuses: neither the end of the session nor an installer that needs its
        // files (the Restart Manager, with ENDSESSION_CLOSEAPP).
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            let end = EndSession::end(wparam.0, lparam.0);
            if end.stops() {
                tracing::info!(reason = end.reason(), "stopping");
                // Restore the windows ahead of the notifications still queued.
                STOP.with(|s| {
                    if let Some(s) = s.get() {
                        s.request(end.reason());
                    }
                });
                send(Msg::Shutdown(end.reason()));
            }
            if end_session_waits(end) {
                // The process is terminated when this message returns: wait for the manager.
                DONE_RX.with(|rx| {
                    if let Some(rx) = rx.get() {
                        let _ = rx.recv_timeout(END_SESSION_WAIT);
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => LRESULT(0),
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            if msg != 0 && msg == TASKBAR_CREATED.with(Cell::get) {
                // Explorer restarted: the tray icon must be added again. If the tray is busy
                // (re-entrant call), retry shortly.
                let added = TRAY.with(|cell| match cell.try_borrow_mut() {
                    Ok(mut tray) => {
                        if let Some(t) = tray.as_mut() {
                            t.add();
                        }
                        true
                    }
                    Err(_) => false,
                });
                if !added {
                    // SAFETY: timer on our own window.
                    unsafe {
                        SetTimer(Some(window), TRAY_RETRY_TIMER, 500, None);
                    }
                }
                send(Msg::DisplayChanged);
                // Its new desktop icon view looks normal again.
                send(Msg::ShellRestarted);
                return LRESULT(0);
            }
            // SAFETY: default processing.
            unsafe { DefWindowProcW(window, msg, wparam, lparam) }
        }
    }
}

#[cfg(test)]
mod tests {
    use tessera_common::end_session::{ENDSESSION_CLOSEAPP, ENDSESSION_LOGOFF};

    use super::*;

    const CLOSEAPP: isize = ENDSESSION_CLOSEAPP as isize;
    const LOGOFF: isize = ENDSESSION_LOGOFF as isize;

    /// V2-M1: the window procedure blocks for the manager only when Windows terminates the
    /// process afterwards. An installer's request returns at once: the Restart Manager waits for
    /// the process to exit, and the manager ends the message loop once the windows are restored.
    #[test]
    fn only_the_end_of_the_session_waits_for_the_manager() {
        let installer = EndSession::end(1, CLOSEAPP);
        assert!(installer.stops());
        assert!(!end_session_waits(installer));
        for lparam in [0, LOGOFF] {
            let end = EndSession::end(1, lparam);
            assert!(end.stops() && end_session_waits(end), "{lparam:#x}");
        }
        let cancelled = EndSession::end(0, CLOSEAPP);
        assert!(!cancelled.stops() && !end_session_waits(cancelled));
    }

    /// The stop reason names the installer, so the log tells an upgrade from a sign-out.
    #[test]
    fn the_stop_reason_names_the_installer() {
        assert!(EndSession::end(1, CLOSEAPP).reason().contains("installer"));
        assert_eq!(EndSession::end(1, LOGOFF).reason(), "session end");
    }

    fn binding(key: &str) -> KeyBinding {
        KeyBinding { key: key.parse().expect("a valid combination"), repeat: false }
    }

    /// R3-5: a one-shot mode that ends with a key that is passed through to the application
    /// registers the base set right away; a base binding of the same combination waits until
    /// the injected key has reached the application.
    #[test]
    fn bindings_of_a_key_being_passed_through_wait() {
        let passed: Vec<Hotkey> = vec!["alt+w".parse().expect("valid")];
        let keys = [binding("alt+q"), binding("alt+w"), binding("alt+shift+w")];
        assert_eq!(still_passing(&passed, &keys), vec![1]);
        assert!(still_passing(&[], &keys).is_empty());
    }
}

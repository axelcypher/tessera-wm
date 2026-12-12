//! The UI thread (the process' main thread): it owns every window and runs the message loop.
//!
//! * A hidden top-level **control window** receives broadcasts (`TaskbarCreated`,
//!   `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`, `WM_POWERBROADCAST`), session notifications, timers
//!   and the messages other threads post to this one (see [`super::util::msg`]). It is not a
//!   message-only window because those do not receive broadcasts.
//! * The control window also receives the raw mouse input while a status tile with a link is
//!   drawn, to open the link on a click (see [`super::click`]).
//! * One **wallpaper window** per monitor (or one spanning all monitors) is created as a child
//!   of the desktop host (see [`crate::host`]). The render thread presents into them.
//!
//! Window procedures do as little as possible: they translate a message into a [`UiEvent`],
//! queue it and make sure the loop wakes up. The loop handles queued events between messages,
//! so the handlers never run re-entrantly (a handler may pump sent messages, e.g. inside
//! `SendMessageTimeoutW`, which only queues more events).
//!
//! The wallpaper windows are children of an Explorer window, which attaches the input queues of
//! the two threads: this thread must never block. It never waits for another thread except
//! during teardown, where it keeps pumping messages while it waits.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_common::end_session::EndSession;
use tessera_core::{MonitorInfo, Rect};
use windows::Win32::Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory,
    WTSINFOEXW, WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
    WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE};
use windows::Win32::System::Threading::{GetCurrentProcessId, INFINITE};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow, DispatchMessageW,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    GWL_EXSTYLE, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowThreadProcessId, HTTRANSPARENT,
    IsWindow, KillTimer, LWA_ALPHA, MA_NOACTIVATE, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, OBJID_WINDOW,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, PM_REMOVE, PeekMessageW,
    QS_ALLINPUT, RegisterClassExW, RegisterWindowMessageW, SPI_SETDESKWALLPAPER, SPI_SETWORKAREA, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_INPUT, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WM_POWERBROADCAST,
    WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_CHILD,
    WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};
use windows::core::{PCWSTR, PWSTR, w};

use super::click::{Button, ClickWatch, TileHits, primary_button};
use super::desktop::{
    Host, acquire_host, covering_rects, fullscreen_monitors, monitor_of, notification_state, repaint_desktop,
    window_facts,
};
use super::render::{RenderCommand, RenderSender, SurfaceWindow};
use super::util::{Event, hwnd_from_isize, hwnd_to_isize, msg, set_ui_window};
use crate::control::ControlEvent;
use crate::host::recheck_delay;
use crate::monitors::{area_covered, bounding_box, order_monitors};
use crate::pause::NotificationState;
use crate::plan::{DesktopState, SurfaceKey, SystemUpdate, WindowConfig};
use crate::service::Input;

/// Exit code after a normal shutdown.
pub(crate) const EXIT_OK: i32 = 0;
/// Exit code after a fatal error (panic in a service thread).
pub(crate) const EXIT_FATAL: i32 = 1;

const CONTROL_CLASS: PCWSTR = w!("TesseraFxControl");
const WALLPAPER_CLASS: PCWSTR = w!("TesseraFxWallpaper");

/// Collapses bursts of display change notifications.
const TIMER_DISPLAY: usize = 1;
/// Evaluates the foreground window after it changed or moved.
const TIMER_FULLSCREEN: usize = 2;
/// Coverage polling without the daemon (1 Hz).
const TIMER_COVERAGE: usize = 3;
/// Re-checks the shell notification state while it is not normal (to notice its end).
const TIMER_NOTIFICATION: usize = 4;
/// Retries finding the desktop host.
const TIMER_HOST: usize = 5;
/// Destroys retired windows the render thread did not release in time.
const TIMER_RETIRE: usize = 6;
/// Re-evaluates a desktop layout that was not final (see [`crate::host`]).
const TIMER_HOST_CHECK: usize = 7;

const DISPLAY_DEBOUNCE_MS: u32 = 300;
const FULLSCREEN_DEBOUNCE_MS: u32 = 150;
const COVERAGE_INTERVAL_MS: u32 = 1000;
const NOTIFICATION_INTERVAL_MS: u32 = 5000;
const RETIRE_CHECK_MS: u32 = 500;
/// A retired window is destroyed after this long even without the render thread's release.
const RETIRE_TIMEOUT: Duration = Duration::from_secs(2);
const HOST_RETRY_MIN: Duration = Duration::from_secs(1);
const HOST_RETRY_MAX: Duration = Duration::from_secs(30);
/// How long teardown waits for the render thread.
const RENDER_STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the suspend notification waits for the LEDs to be switched off (Windows allows
/// about two seconds for all applications).
const SUSPEND_TIMEOUT: Duration = Duration::from_millis(600);

/// Something the UI thread has to handle.
#[derive(Debug, Clone, Copy, PartialEq)]
enum UiEvent {
    /// The window configuration slot changed.
    Config,
    /// The render thread released a window.
    Released(isize),
    /// Shut down with an exit code.
    Shutdown(i32),
    /// Explorer (re)started.
    TaskbarCreated,
    /// Monitors, work areas or DPI changed.
    DisplayChanged,
    /// The static wallpaper changed (Explorer may rebuild the desktop windows).
    HostCheck,
    /// Power, lock, display or suspend state changed.
    System(SystemUpdate),
    /// A timer fired.
    Timer(usize),
    /// The foreground window changed.
    Foreground,
    /// The foreground window moved, was resized, minimized or restored.
    ForegroundMoved,
    /// A wallpaper window was destroyed.
    WindowDestroyed(isize),
    /// The render thread presents into this wallpaper window with a bitblt swap chain.
    Bitblt(isize),
    /// The system time or time zone changed.
    ClockChanged,
    /// Status tiles with a link are drawn (`true`) or none any more.
    Tiles(bool),
    /// The primary mouse button went down or up (raw input).
    Button(Button),
}

thread_local! {
    static EVENTS: RefCell<VecDeque<UiEvent>> = const { RefCell::new(VecDeque::new()) };
    static WAKE_PENDING: Cell<bool> = const { Cell::new(false) };
    static CONTROL: Cell<isize> = const { Cell::new(0) };
    static FOREGROUND: Cell<isize> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static END_SESSION: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static RENDER: RefCell<Option<RenderSender>> = const { RefCell::new(None) };
}

/// Queues an event and makes sure the message loop wakes up to handle it (sent messages and
/// WinEvent callbacks are processed inside `GetMessageW` without returning from it).
fn push(event: UiEvent) {
    EVENTS.with_borrow_mut(|q| q.push_back(event));
    if !WAKE_PENDING.replace(true) {
        let control = CONTROL.get();
        if control != 0 {
            // SAFETY: posting to our own control window; failure only delays the event.
            let _ = unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd_from_isize(control)),
                    msg::WAKE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }
}

fn pop() -> Option<UiEvent> {
    EVENTS.with_borrow_mut(VecDeque::pop_front)
}

/// Runs a window procedure body, turning a panic (which must not unwind into Windows) into a
/// fatal shutdown.
fn guarded(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    body: fn(HWND, u32, WPARAM, LPARAM) -> Option<LRESULT>,
) -> LRESULT {
    match std::panic::catch_unwind(|| body(hwnd, message, wparam, lparam)) {
        Ok(Some(result)) => result,
        Ok(None) => {
            // SAFETY: default processing of a message we received for this window.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        Err(_) => {
            push(UiEvent::Shutdown(EXIT_FATAL));
            LRESULT(0)
        }
    }
}

unsafe extern "system" fn control_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    guarded(hwnd, message, wparam, lparam, control_message)
}

fn control_message(_hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match message {
        msg::CONFIG => push(UiEvent::Config),
        msg::RELEASED => push(UiEvent::Released(wparam.0 as isize)),
        msg::SHUTDOWN => push(UiEvent::Shutdown(i32::try_from(wparam.0).unwrap_or(EXIT_FATAL))),
        // The loop handles queued events after every message.
        msg::WAKE => {}
        msg::BITBLT => push(UiEvent::Bitblt(wparam.0 as isize)),
        msg::TILES => push(UiEvent::Tiles(wparam.0 != 0)),
        WM_INPUT => {
            if let Some(button) = primary_button(lparam) {
                push(UiEvent::Button(button));
            }
            // DefWindowProc cleans up after the input.
            return None;
        }
        WM_TIMECHANGE => push(UiEvent::ClockChanged),
        WM_CLOSE => push(UiEvent::Shutdown(EXIT_OK)),
        WM_QUERYENDSESSION => return Some(LRESULT(1)),
        WM_ENDSESSION => match end_session_action(EndSession::end(wparam.0, lparam.0)) {
            EndAction::None => {}
            EndAction::Exit => {
                // An installer needs the files (Restart Manager): the process is not terminated.
                // Shut down the regular way, as for `tesserac stop`: the RGB devices are released
                // (LEDs off, connections closed, so they return to their own lighting), the
                // wallpaper windows are removed and the desktop is repainted, and the process
                // exits with 0 (the window manager does not restart it; its restarted new version
                // starts the new service).
                tracing::info!("{}", EndSession::CloseApp.reason());
                push(UiEvent::Shutdown(EXIT_OK));
            }
            EndAction::StopNow => {
                // The process may be terminated as soon as this returns: switch the LEDs off and
                // stop rendering synchronously.
                END_SESSION.with_borrow(|f| {
                    if let Some(f) = f {
                        f();
                    }
                });
            }
        },
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(UiEvent::DisplayChanged),
        WM_SETTINGCHANGE => {
            if wparam.0 == SPI_SETWORKAREA.0 as usize {
                push(UiEvent::DisplayChanged);
            } else if wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
                push(UiEvent::HostCheck);
            }
        }
        WM_POWERBROADCAST => {
            power_broadcast(wparam, lparam);
            return Some(LRESULT(1));
        }
        WM_WTSSESSION_CHANGE => match wparam.0 as u32 {
            WTS_SESSION_LOCK => push(UiEvent::System(SystemUpdate::Locked(true))),
            WTS_SESSION_UNLOCK => push(UiEvent::System(SystemUpdate::Locked(false))),
            _ => {}
        },
        WM_TIMER => push(UiEvent::Timer(wparam.0)),
        m if m != 0 && m == TASKBAR_CREATED.get() => push(UiEvent::TaskbarCreated),
        _ => return None,
    }
    Some(LRESULT(0))
}

/// What `WM_ENDSESSION` makes the service do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndAction {
    /// Nothing (the end was cancelled).
    None,
    /// Shut down the regular way: the RGB devices are released, the wallpaper windows removed
    /// (an installer closes the service and waits for it to exit; the process is not terminated,
    /// so stopping the rendering alone would leave it running).
    Exit,
    /// Switch the LEDs off and stop rendering before the message returns (the session ends and
    /// the process is terminated right after it).
    StopNow,
}

fn end_session_action(end: EndSession) -> EndAction {
    match end {
        EndSession::Cancelled => EndAction::None,
        EndSession::CloseApp => EndAction::Exit,
        EndSession::SessionEnd => EndAction::StopNow,
    }
}

fn power_broadcast(wparam: WPARAM, lparam: LPARAM) {
    match wparam.0 as u32 {
        PBT_APMSUSPEND => {
            push(UiEvent::System(SystemUpdate::Suspended(true)));
            // The machine may stop as soon as this message returns: switch the LEDs off now,
            // waiting (briefly, while pumping messages) until they were sent black.
            suspend_render();
        }
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
            RENDER.with_borrow(|r| {
                if let Some(r) = r {
                    r.send(RenderCommand::Resume);
                }
            });
            push(UiEvent::System(SystemUpdate::Suspended(false)));
        }
        PBT_POWERSETTINGCHANGE => {
            let ptr = lparam.0 as *const POWERBROADCAST_SETTING;
            if ptr.is_null() {
                return;
            }
            // SAFETY: for PBT_POWERSETTINGCHANGE, lParam points to a POWERBROADCAST_SETTING that
            // is valid for the duration of the message and followed by `DataLength` bytes of
            // data. Unaligned reads avoid assumptions about the struct's packing.
            let (setting, len) = unsafe {
                (
                    std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).PowerSetting)),
                    std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).DataLength)),
                )
            };
            if len < 4 {
                return;
            }
            // SAFETY: `DataLength >= 4`, so four bytes of data follow the header.
            let value = unsafe { std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).Data).cast::<u32>()) };
            if setting == GUID_ACDC_POWER_SOURCE {
                // 0 = AC, 1 = battery, 2 = short term (UPS).
                push(UiEvent::System(SystemUpdate::OnBattery(value != 0)));
            } else if setting == GUID_CONSOLE_DISPLAY_STATE {
                // 0 = off, 1 = on, 2 = dimmed.
                push(UiEvent::System(SystemUpdate::DisplayOff(value == 0)));
            }
        }
        _ => {}
    }
}

/// Asks the render thread to switch the LEDs off before the PC suspends and waits for it, at
/// most [`SUSPEND_TIMEOUT`].
fn suspend_render() {
    let Some(render) = RENDER.with_borrow(Clone::clone) else { return };
    let Ok(done) = Event::manual().map(Arc::new) else { return };
    if render.send(RenderCommand::Suspend(Arc::clone(&done))) && !Ui::wait_pumping(&done, SUSPEND_TIMEOUT) {
        tracing::warn!("the render thread did not confirm the LEDs off before the suspend");
    }
}

/// Whether the session is locked right now (at start-up; changes arrive as notifications).
fn session_locked() -> bool {
    let mut buffer = PWSTR::null();
    let mut bytes = 0u32;
    // SAFETY: out pointers outlive the call; the buffer is freed below.
    let queried = unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &raw mut buffer,
            &raw mut bytes,
        )
    };
    if let Err(e) = queried {
        tracing::debug!("WTSQuerySessionInformationW: {e}");
        return false;
    }
    if buffer.is_null() {
        return false;
    }
    let mut locked = false;
    if bytes as usize >= std::mem::size_of::<WTSINFOEXW>() {
        // SAFETY: the buffer holds a WTSINFOEXW (checked size); unaligned reads avoid assumptions
        // about the allocation. Level 1 is the only level and the one returned.
        let info = unsafe { std::ptr::read_unaligned(buffer.0.cast::<WTSINFOEXW>()) };
        if info.Level == 1 {
            // SAFETY: level 1 means the union holds WTSInfoExLevel1.
            let flags = unsafe { info.Data.WTSInfoExLevel1.SessionFlags };
            locked = flags == WTS_SESSIONSTATE_LOCK as i32;
        }
    }
    // SAFETY: frees the buffer allocated by WTSQuerySessionInformationW exactly once.
    unsafe { WTSFreeMemory(buffer.0.cast()) };
    locked
}

unsafe extern "system" fn wallpaper_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    guarded(hwnd, message, wparam, lparam, wallpaper_message)
}

fn wallpaper_message(hwnd: HWND, message: u32, _wparam: WPARAM, _lparam: LPARAM) -> Option<LRESULT> {
    match message {
        // Input belongs to the desktop icons above.
        WM_NCHITTEST => Some(LRESULT(HTTRANSPARENT as isize)),
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
        // The swap chain provides every pixel; GDI must not paint over it.
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            // SAFETY: validating our own window's update region.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            Some(LRESULT(0))
        }
        WM_DESTROY => {
            push(UiEvent::WindowDestroyed(hwnd_to_isize(hwnd)));
            Some(LRESULT(0))
        }
        _ => None,
    }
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
    // Must not unwind into Windows.
    let _ = std::panic::catch_unwind(|| match event {
        EVENT_SYSTEM_FOREGROUND => push(UiEvent::Foreground),
        EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => push(UiEvent::ForegroundMoved),
        EVENT_OBJECT_LOCATIONCHANGE
            if id_object == OBJID_WINDOW.0 && id_child == 0 && hwnd_to_isize(hwnd) == FOREGROUND.get() =>
        {
            push(UiEvent::ForegroundMoved);
        }
        _ => {}
    });
}

/// A WinEvent hook removed on drop.
#[derive(Debug)]
struct Hook(HWINEVENTHOOK);

impl Hook {
    fn install(min: u32, max: u32, process: u32, thread: u32, flags: u32) -> Option<Self> {
        // SAFETY: out-of-context hook with a static callback; it is removed in `Drop` on this
        // thread, which is the thread that receives the callbacks.
        let hook = unsafe { SetWinEventHook(min, max, None, Some(win_event), process, thread, flags) };
        if hook.is_invalid() {
            tracing::warn!("SetWinEventHook({min:#x}..{max:#x}) failed");
            None
        } else {
            Some(Self(hook))
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: the hook was installed by this thread and is removed once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// Hooks for the fullscreen pause.
#[derive(Debug, Default)]
struct Hooks {
    foreground: Option<Hook>,
    minimize: Option<Hook>,
    /// Location changes of the foreground window's thread, with its (process, thread) ids.
    location: Option<(Hook, u32, u32)>,
}

/// A wallpaper window.
#[derive(Debug, Clone)]
struct WallpaperWindow {
    key: SurfaceKey,
    hwnd: HWND,
    /// Area in screen coordinates.
    rect: Rect,
}

/// The window configuration shared with the controller.
#[derive(Debug, Clone, Default)]
pub(crate) struct UiHandle {
    slot: Arc<Mutex<Option<WindowConfig>>>,
}

impl UiHandle {
    /// Hands a new window configuration to the UI thread.
    pub(crate) fn set_config(&self, config: WindowConfig) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(config);
        if !super::util::post_to_ui(msg::CONFIG, 0, 0) {
            tracing::debug!("UI thread is not running; window configuration not delivered");
        }
    }
}

/// The UI thread's state. Created and used on the main thread only.
pub(crate) struct Ui {
    control: HWND,
    instance: HINSTANCE,
    control_tx: Sender<ControlEvent>,
    render: RenderSender,
    render_done: Arc<Event>,
    handle: UiHandle,
    config: WindowConfig,
    monitors: Vec<MonitorInfo>,
    host: Option<Host>,
    host_failures: u32,
    /// Re-evaluations of the current (unsettled) host so far.
    host_checks: u32,
    windows: Vec<WallpaperWindow>,
    retiring: Vec<(HWND, Instant)>,
    power: Vec<HPOWERNOTIFY>,
    session_registered: bool,
    hooks: Hooks,
    desktop: DesktopState,
    sent_desktop: Option<DesktopState>,
    /// Session locked, displays off or suspending: nothing is visible, so polling stops.
    idle: (bool, bool, bool),
    exit: Option<i32>,
    /// The drawn status tiles with a link (from the render thread) and the mouse watch.
    hits: TileHits,
    clicks: ClickWatch,
}

impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ui")
            .field("config", &self.config)
            .field("monitors", &self.monitors.len())
            .field("host", &self.host)
            .field("windows", &self.windows.len())
            .finish_non_exhaustive()
    }
}

fn register_class(
    instance: HINSTANCE,
    name: PCWSTR,
    proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) -> Result<(), String> {
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: name,
        ..Default::default()
    };
    // SAFETY: `class` is fully initialized; the class name is a static string.
    if unsafe { RegisterClassExW(&raw const class) } == 0 {
        return Err(format!("RegisterClassExW failed: {}", windows::core::Error::from_thread()));
    }
    Ok(())
}

impl Ui {
    /// Creates the control window and registers for system notifications.
    pub(crate) fn new(
        control_tx: Sender<ControlEvent>,
        render: RenderSender,
        render_done: Arc<Event>,
        handle: UiHandle,
        hits: TileHits,
    ) -> Result<Self, String> {
        // SAFETY: the module handle of our own executable.
        let module = unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let instance = HINSTANCE(module.0);
        register_class(instance, CONTROL_CLASS, control_proc)?;
        register_class(instance, WALLPAPER_CLASS, wallpaper_proc)?;
        // SAFETY: registered class, no parent; the window is never shown.
        let control = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CONTROL_CLASS,
                w!("tessera-fx"),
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
        }
        .map_err(|e| format!("cannot create the control window: {e}"))?;
        CONTROL.set(hwnd_to_isize(control));
        set_ui_window(Some(control));
        // SAFETY: registering a well-known message name.
        TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });

        let mut power = Vec::new();
        for guid in [GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE] {
            // SAFETY: `control` is our window; Windows immediately sends the current value.
            match unsafe {
                RegisterPowerSettingNotification(HANDLE(control.0), &raw const guid, DEVICE_NOTIFY_WINDOW_HANDLE)
            } {
                Ok(h) => power.push(h),
                Err(e) => tracing::warn!("RegisterPowerSettingNotification failed: {e}"),
            }
        }
        // SAFETY: `control` is our window; unregistered in `Drop`.
        let session_registered = match unsafe { WTSRegisterSessionNotification(control, NOTIFY_FOR_THIS_SESSION) } {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("WTSRegisterSessionNotification failed (lock detection disabled): {e}");
                false
            }
        };

        RENDER.with_borrow_mut(|slot| *slot = Some(render.clone()));
        // Session end: stop the render thread (which switches the LEDs off) before returning.
        let end_render = render.clone();
        let end_done = Arc::clone(&render_done);
        END_SESSION.with_borrow_mut(|slot| {
            *slot = Some(Box::new(move || {
                tracing::info!("session is ending");
                end_render.send(RenderCommand::Shutdown);
                end_done.wait(Some(RENDER_STOP_TIMEOUT));
            }));
        });

        let mut ui = Self {
            control,
            instance,
            control_tx,
            render,
            render_done,
            handle,
            config: WindowConfig::default(),
            monitors: Vec::new(),
            host: None,
            host_failures: 0,
            host_checks: 0,
            windows: Vec::new(),
            retiring: Vec::new(),
            power,
            session_registered,
            hooks: Hooks::default(),
            desktop: DesktopState::default(),
            sent_desktop: None,
            idle: (false, false, false),
            exit: None,
            hits,
            clicks: ClickWatch::default(),
        };
        ui.refresh_monitors(true);
        // A restart while the session is locked would otherwise render (and light the LEDs)
        // until the next lock change.
        if session_registered && session_locked() {
            tracing::info!("the session is locked");
            push(UiEvent::System(SystemUpdate::Locked(true)));
        }
        Ok(ui)
    }

    /// Runs the message loop until shutdown; returns the exit code.
    pub(crate) fn run(&mut self) -> i32 {
        let mut message = MSG::default();
        loop {
            // SAFETY: `message` is a valid MSG buffer; all windows of this thread.
            let result = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
            if result.0 == -1 {
                tracing::error!("GetMessageW failed: {}", windows::core::Error::from_thread());
                return EXIT_FATAL;
            }
            if result.0 == 0 {
                // WM_QUIT (not used by us, but honour it).
                return self.exit.unwrap_or(EXIT_OK);
            }
            // SAFETY: dispatching a message retrieved by GetMessageW.
            unsafe {
                let _ = TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
            self.drain();
            if let Some(code) = self.exit {
                return code;
            }
        }
    }

    fn drain(&mut self) {
        WAKE_PENDING.set(false);
        while let Some(event) = pop() {
            self.handle_event(event);
            if self.exit.is_some() {
                return;
            }
        }
    }

    fn handle_event(&mut self, event: UiEvent) {
        match event {
            UiEvent::Config => {
                let new = self.handle.slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some(config) = new {
                    self.apply_config(config);
                }
            }
            UiEvent::Released(raw) => {
                if let Some(pos) = self.retiring.iter().position(|(h, _)| hwnd_to_isize(*h) == raw) {
                    let (hwnd, _) = self.retiring.swap_remove(pos);
                    destroy_window(hwnd);
                }
            }
            UiEvent::Shutdown(code) => {
                tracing::info!(code, "shutting down");
                self.exit = Some(code);
            }
            UiEvent::TaskbarCreated => {
                tracing::info!("Explorer restarted; re-attaching the wallpaper windows");
                self.host = None;
                self.rebuild_windows();
            }
            UiEvent::DisplayChanged => self.set_timer(TIMER_DISPLAY, DISPLAY_DEBOUNCE_MS),
            UiEvent::HostCheck => {
                // The wallpaper changed: Explorer may have rebuilt its desktop windows.
                self.host_checks = 0;
                self.set_timer(TIMER_HOST_CHECK, DISPLAY_DEBOUNCE_MS);
            }
            UiEvent::System(update) => {
                tracing::debug!(?update, "system state");
                let was_polling = self.coverage_wanted();
                match update {
                    SystemUpdate::Locked(v) => self.idle.0 = v,
                    SystemUpdate::DisplayOff(v) => self.idle.1 = v,
                    SystemUpdate::Suspended(v) => self.idle.2 = v,
                    SystemUpdate::OnBattery(_) => {}
                }
                if was_polling != self.coverage_wanted() {
                    self.update_coverage_timer();
                }
                let _ = self.control_tx.send(ControlEvent::Input(Input::System(update)));
            }
            UiEvent::Timer(id) => self.timer(id),
            UiEvent::Foreground => self.foreground_changed(),
            UiEvent::ForegroundMoved => self.set_timer(TIMER_FULLSCREEN, FULLSCREEN_DEBOUNCE_MS),
            UiEvent::WindowDestroyed(raw) => {
                if let Some(pos) = self.windows.iter().position(|w| hwnd_to_isize(w.hwnd) == raw) {
                    let window = self.windows.remove(pos);
                    tracing::warn!(key = ?window.key, "wallpaper window was destroyed by its parent; re-attaching");
                    self.publish_windows();
                    self.set_timer(TIMER_HOST, DISPLAY_DEBOUNCE_MS);
                }
            }
            UiEvent::Bitblt(raw) => self.bitblt_window(raw),
            UiEvent::ClockChanged => {
                tracing::debug!("system time changed");
                let _ = self.control_tx.send(ControlEvent::Input(Input::Tick));
            }
            UiEvent::Tiles(on) => self.clicks.watch(self.control, on),
            UiEvent::Button(button) => self.clicks.button(button, &self.hits),
        }
    }

    /// A window presented with a bitblt swap chain draws into its redirection surface, which a
    /// child of the raised desktop (24H2: `Progman` has no redirection bitmap) only has as a
    /// layered window.
    fn bitblt_window(&self, raw: isize) {
        let Some(host) = self.host else { return };
        if !host.choice.raised() {
            return;
        }
        let Some(window) = self.windows.iter().find(|w| hwnd_to_isize(w.hwnd) == raw) else { return };
        // SAFETY: plain style query on our own window.
        let ex = unsafe { GetWindowLongPtrW(window.hwnd, GWL_EXSTYLE) };
        if ex as u32 & WS_EX_LAYERED.0 != 0 {
            return;
        }
        // SAFETY: our own window; adds the layered style and makes it fully opaque.
        unsafe { SetWindowLongPtrW(window.hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize) };
        // SAFETY: as above (a layered window needs its attributes before it is shown again).
        if let Err(e) = unsafe { SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA) } {
            tracing::warn!("cannot make the wallpaper window layered: {e}");
        } else {
            tracing::info!(key = ?window.key, "wallpaper window made layered for its bitblt swap chain (raised desktop)");
        }
    }

    fn schedule_host_check(&self) {
        match recheck_delay(self.host_checks) {
            Some(delay) => self.set_timer(TIMER_HOST_CHECK, u32::try_from(delay.as_millis()).unwrap_or(u32::MAX)),
            None => tracing::debug!("the desktop layout did not settle; keeping the current host"),
        }
    }

    /// Evaluates the desktop layout again and moves the windows if the host changed (Explorer
    /// finished splitting the desktop late, or rebuilt its windows).
    fn recheck_host(&mut self) {
        let Some(current) = self.host else { return };
        if self.desired_windows().is_empty() {
            return;
        }
        match acquire_host() {
            Ok(fresh) => {
                if (fresh.parent, fresh.below, fresh.choice) == (current.parent, current.below, current.choice) {
                    self.host = Some(fresh);
                } else {
                    tracing::info!(
                        from = current.choice.as_str(),
                        to = fresh.choice.as_str(),
                        "the desktop layout changed; moving the wallpaper windows"
                    );
                    self.retire_all();
                    self.host = Some(fresh);
                    self.rebuild_windows();
                }
                if fresh.settled {
                    self.host_checks = 0;
                } else {
                    self.host_checks += 1;
                    self.schedule_host_check();
                }
            }
            Err(e) => {
                tracing::debug!("re-checking the desktop layout failed: {e}");
                self.host_checks += 1;
                self.schedule_host_check();
            }
        }
    }

    fn timer(&mut self, id: usize) {
        match id {
            TIMER_DISPLAY => {
                self.kill_timer(TIMER_DISPLAY);
                // Driver installations change the display mode too: the render thread checks
                // whether the GPUs changed.
                self.render.send(RenderCommand::DisplayChanged);
                self.refresh_monitors(false);
                self.rebuild_windows();
                self.evaluate_fullscreen();
                if self.coverage_wanted() {
                    self.poll_coverage();
                }
            }
            TIMER_FULLSCREEN => {
                self.kill_timer(TIMER_FULLSCREEN);
                self.evaluate_fullscreen();
            }
            TIMER_NOTIFICATION => self.evaluate_fullscreen(),
            TIMER_COVERAGE => self.poll_coverage(),
            TIMER_HOST => {
                self.kill_timer(TIMER_HOST);
                self.rebuild_windows();
            }
            TIMER_HOST_CHECK => {
                self.kill_timer(TIMER_HOST_CHECK);
                self.recheck_host();
            }
            TIMER_RETIRE => {
                let now = Instant::now();
                let (expired, keep): (Vec<_>, Vec<_>) =
                    self.retiring.drain(..).partition(|(_, since)| now.duration_since(*since) >= RETIRE_TIMEOUT);
                self.retiring = keep;
                for (hwnd, _) in expired {
                    tracing::debug!("render thread did not release a window in time; destroying it anyway");
                    destroy_window(hwnd);
                }
                if self.retiring.is_empty() {
                    self.kill_timer(TIMER_RETIRE);
                }
            }
            _ => {}
        }
    }

    fn set_timer(&self, id: usize, ms: u32) {
        // SAFETY: timer on our own control window; re-setting an id restarts it.
        if unsafe { SetTimer(Some(self.control), id, ms, None) } == 0 {
            tracing::warn!(id, "SetTimer failed");
        }
    }

    fn kill_timer(&self, id: usize) {
        // SAFETY: timer on our own control window; killing an inactive timer is harmless.
        let _ = unsafe { KillTimer(Some(self.control), id) };
    }

    fn apply_config(&mut self, config: WindowConfig) {
        let old = std::mem::replace(&mut self.config, config);
        tracing::debug!(?config, "window configuration");
        if old.enabled != config.enabled || old.span != config.span {
            self.rebuild_windows();
        }
        if old.track_fullscreen != config.track_fullscreen {
            self.set_fullscreen_tracking(config.track_fullscreen);
        }
        if (config.poll_coverage && config.enabled) != (old.poll_coverage && old.enabled) {
            self.update_coverage_timer();
        }
    }

    /// Coverage polling (without the window manager) runs only while it can matter: wallpapers
    /// are enabled and the session is active.
    fn coverage_wanted(&self) -> bool {
        let (locked, display_off, suspended) = self.idle;
        self.config.poll_coverage && self.config.enabled && !(locked || display_off || suspended)
    }

    fn update_coverage_timer(&mut self) {
        if self.coverage_wanted() {
            self.set_timer(TIMER_COVERAGE, COVERAGE_INTERVAL_MS);
            self.poll_coverage();
        } else {
            self.kill_timer(TIMER_COVERAGE);
            if !(self.config.poll_coverage && self.config.enabled) {
                self.desktop.covered.clear();
                self.send_desktop();
            }
        }
    }

    /// Re-reads the monitors and reports them if they changed (or `force`).
    fn refresh_monitors(&mut self, force: bool) {
        let monitors = tessera_common::display::monitors();
        if force || monitors != self.monitors {
            tracing::info!(count = monitors.len(), "monitors changed");
            self.monitors.clone_from(&monitors);
            let _ = self.control_tx.send(ControlEvent::Input(Input::Monitors(monitors)));
        }
    }

    /// The windows that should exist: key and area in screen coordinates.
    fn desired_windows(&self) -> Vec<(SurfaceKey, Rect)> {
        if !self.config.enabled || self.monitors.is_empty() {
            return Vec::new();
        }
        if self.config.span {
            return vec![(SurfaceKey::Span, bounding_box(self.monitors.iter().map(|m| m.rect)))];
        }
        order_monitors(&self.monitors, None)
            .into_iter()
            .filter(|m| !m.info.rect.is_empty())
            .map(|m| (SurfaceKey::Monitor(m.info.id), m.info.rect))
            .collect()
    }

    /// Reconciles the wallpaper windows with the configuration, the monitors and the host.
    fn rebuild_windows(&mut self) {
        let desired = self.desired_windows();
        if desired.is_empty() {
            self.retire_all();
            self.host = None;
            self.publish_windows();
            return;
        }
        // SAFETY: plain validity check of a window handle.
        let host_alive = self.host.is_some_and(|h| unsafe { IsWindow(Some(h.parent)) }.as_bool());
        if !host_alive {
            // A new host means new parents: the old windows (if any survived) are replaced.
            self.retire_all();
            match acquire_host() {
                Ok(host) => {
                    tracing::info!(host = host.choice.as_str(), settled = host.settled, "attached to the desktop");
                    self.host = Some(host);
                    self.host_failures = 0;
                    self.host_checks = 0;
                    if !host.settled {
                        self.schedule_host_check();
                    }
                }
                Err(e) => {
                    self.host = None;
                    self.schedule_host_retry(&e);
                    self.publish_windows();
                    return;
                }
            }
        }
        let Some(host) = self.host else { return };
        let mut failed = None;
        let mut keep: Vec<WallpaperWindow> = Vec::with_capacity(desired.len());
        for (key, rect) in desired {
            if let Some(pos) = self.windows.iter().position(|w| w.key == key) {
                let mut window = self.windows.swap_remove(pos);
                if window.rect != rect {
                    match place_window(&host, window.hwnd, rect) {
                        Ok(()) => window.rect = rect,
                        Err(e) => tracing::warn!(?key, "cannot move a wallpaper window: {e}"),
                    }
                }
                keep.push(window);
                continue;
            }
            match create_wallpaper_window(&host, self.instance, rect) {
                Ok(hwnd) => keep.push(WallpaperWindow { key, hwnd, rect }),
                Err(e) => failed = Some(e),
            }
        }
        // Whatever is left over is no longer wanted.
        self.retire_all();
        self.windows = keep;
        self.publish_windows();
        if let Some(e) = failed {
            // The host may have died between the check and the creation.
            self.host = None;
            self.schedule_host_retry(&e);
        }
    }

    fn schedule_host_retry(&mut self, error: &str) {
        let delay = HOST_RETRY_MIN.saturating_mul(1 << self.host_failures.min(5)).min(HOST_RETRY_MAX);
        self.host_failures = self.host_failures.saturating_add(1);
        tracing::warn!("cannot attach the wallpaper to the desktop ({error}); retrying in {delay:?}");
        self.set_timer(TIMER_HOST, u32::try_from(delay.as_millis()).unwrap_or(30_000));
    }

    /// Moves every window to the retiring list (destroyed once the render thread released it).
    fn retire_all(&mut self) {
        if self.windows.is_empty() {
            return;
        }
        let now = Instant::now();
        self.retiring.extend(self.windows.drain(..).map(|w| (w.hwnd, now)));
        self.set_timer(TIMER_RETIRE, RETIRE_CHECK_MS);
    }

    /// Tells the render thread which windows exist.
    fn publish_windows(&self) {
        let list = self
            .windows
            .iter()
            .map(|w| SurfaceWindow {
                key: w.key.clone(),
                hwnd: hwnd_to_isize(w.hwnd),
                width: u32::try_from(w.rect.width).unwrap_or(1).max(1),
                height: u32::try_from(w.rect.height).unwrap_or(1).max(1),
                screen: w.rect,
            })
            .collect();
        self.render.send(RenderCommand::Windows(list));
    }

    fn set_fullscreen_tracking(&mut self, on: bool) {
        if on {
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            self.hooks.foreground = Hook::install(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0, 0, flags);
            self.hooks.minimize = Hook::install(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0, 0, flags);
            self.foreground_changed();
        } else {
            self.hooks = Hooks::default();
            FOREGROUND.set(0);
            self.kill_timer(TIMER_NOTIFICATION);
            self.desktop.notification = NotificationState::Normal;
            self.desktop.foreground_monitor = None;
            self.desktop.fullscreen.clear();
            self.send_desktop();
        }
    }

    /// The foreground window changed: follow its location changes (scoped to its thread, so
    /// that unrelated windows and the mouse cursor do not wake this thread) and re-evaluate.
    fn foreground_changed(&mut self) {
        if !self.config.track_fullscreen {
            return;
        }
        // SAFETY: plain query.
        let fg = unsafe { GetForegroundWindow() };
        FOREGROUND.set(hwnd_to_isize(fg));
        let mut pid = 0u32;
        // SAFETY: `pid` outlives the call; a null window yields 0.
        let tid = if fg.0.is_null() { 0 } else { unsafe { GetWindowThreadProcessId(fg, Some(&raw mut pid)) } };
        let target = (pid, tid);
        if self.hooks.location.as_ref().map(|(_, p, t)| (*p, *t)) != Some(target) {
            self.hooks.location = None;
            // SAFETY: plain query.
            let own = unsafe { GetCurrentProcessId() };
            if tid != 0 && pid != own {
                self.hooks.location = Hook::install(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    pid,
                    tid,
                    WINEVENT_OUTOFCONTEXT,
                )
                .map(|h| (h, pid, tid));
            }
        }
        self.set_timer(TIMER_FULLSCREEN, FULLSCREEN_DEBOUNCE_MS);
    }

    fn evaluate_fullscreen(&mut self) {
        if !self.config.track_fullscreen {
            return;
        }
        // SAFETY: plain query.
        let fg = unsafe { GetForegroundWindow() };
        let facts = window_facts(fg);
        let mut notification = notification_state();
        if facts.is_none() && notification == NotificationState::FullscreenApp {
            // The shell itself (desktop, taskbar) or nothing has the focus: whatever the shell
            // reports, no application is fullscreen in front of the wallpaper.
            notification = NotificationState::Normal;
        }
        self.desktop.notification = notification;
        self.desktop.foreground_monitor = monitor_of(fg, &self.monitors);
        self.desktop.fullscreen = facts.map(|f| fullscreen_monitors(&f, &self.monitors)).unwrap_or_default();
        if notification == NotificationState::Normal {
            self.kill_timer(TIMER_NOTIFICATION);
        } else {
            self.set_timer(TIMER_NOTIFICATION, NOTIFICATION_INTERVAL_MS);
        }
        self.send_desktop();
    }

    fn poll_coverage(&mut self) {
        if !self.coverage_wanted() {
            return;
        }
        let rects = covering_rects();
        self.desktop.covered =
            self.monitors.iter().filter(|m| area_covered(&rects, &m.work_area)).map(|m| m.id.clone()).collect();
        self.send_desktop();
    }

    fn send_desktop(&mut self) {
        if self.sent_desktop.as_ref() == Some(&self.desktop) {
            return;
        }
        self.sent_desktop = Some(self.desktop.clone());
        let _ = self.control_tx.send(ControlEvent::Input(Input::Desktop(self.desktop.clone())));
    }

    /// Pumps messages until `event` is signalled or `timeout` passes (sent messages from the
    /// render thread, e.g. inside DXGI calls, must not deadlock with this wait).
    fn wait_pumping(event: &Event, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let ms = u32::try_from(left.as_millis()).unwrap_or(INFINITE - 1);
            let handles = [event.raw()];
            // SAFETY: waiting on a valid event handle owned by `event`.
            let result = unsafe { MsgWaitForMultipleObjectsEx(Some(&handles), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            if result == WAIT_OBJECT_0 {
                return true;
            }
            if result.0 != WAIT_OBJECT_0.0 + 1 {
                return false;
            }
            let mut message = MSG::default();
            // SAFETY: standard message pump on this thread.
            while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: dispatching a retrieved message.
                unsafe {
                    let _ = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
            }
        }
    }
}

impl Drop for Ui {
    /// Teardown on every exit path (including unwinding from a panic on this thread): stop the
    /// render thread so no swap chain references our windows, destroy the windows, repaint the
    /// desktop and unregister everything.
    fn drop(&mut self) {
        END_SESSION.with_borrow_mut(|slot| *slot = None);
        RENDER.with_borrow_mut(|slot| *slot = None);
        self.render.send(RenderCommand::Shutdown);
        if !Self::wait_pumping(&self.render_done, RENDER_STOP_TIMEOUT) {
            tracing::warn!("render thread did not stop in time");
        }
        let had_windows = !self.windows.is_empty() || !self.retiring.is_empty();
        for w in std::mem::take(&mut self.windows) {
            destroy_window(w.hwnd);
        }
        for (hwnd, _) in std::mem::take(&mut self.retiring) {
            destroy_window(hwnd);
        }
        if had_windows && let Some(host) = &self.host {
            repaint_desktop(host);
        }
        self.hooks = Hooks::default();
        for h in self.power.drain(..) {
            // SAFETY: registered in `new`, unregistered once.
            let _ = unsafe { UnregisterPowerSettingNotification(h) };
        }
        if self.session_registered {
            // SAFETY: registered in `new` for this window.
            let _ = unsafe { WTSUnRegisterSessionNotification(self.control) };
        }
        set_ui_window(None);
        CONTROL.set(0);
        destroy_window(self.control);
        EVENTS.with_borrow_mut(VecDeque::clear);
    }
}

/// Converts a screen rectangle into the host's client coordinates.
fn client_origin(host: &Host, rect: Rect) -> Result<POINT, String> {
    let mut origin = POINT { x: rect.x, y: rect.y };
    // SAFETY: `origin` outlives the call; a stale host fails.
    if unsafe { ScreenToClient(host.parent, &raw mut origin) }.as_bool() {
        Ok(origin)
    } else {
        Err("ScreenToClient failed (the desktop host is gone)".into())
    }
}

fn create_wallpaper_window(host: &Host, instance: HINSTANCE, rect: Rect) -> Result<HWND, String> {
    let origin = client_origin(host, rect)?;
    // SAFETY: registered class, a live parent window (checked by the caller; a stale one makes
    // the call fail) and no creation parameter.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            WALLPAPER_CLASS,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_DISABLED | WS_CLIPSIBLINGS,
            origin.x,
            origin.y,
            rect.width,
            rect.height,
            Some(host.parent),
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("cannot create a wallpaper window: {e}"))?;
    if let Some(below) = host.below {
        // SAFETY: both windows exist; placing ours directly below the icons.
        if let Err(e) = unsafe { SetWindowPos(hwnd, Some(below), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
        {
            tracing::warn!("cannot order the wallpaper below the desktop icons: {e}");
        }
    }
    Ok(hwnd)
}

fn place_window(host: &Host, hwnd: HWND, rect: Rect) -> Result<(), String> {
    let origin = client_origin(host, rect)?;
    // SAFETY: our own window; moves and resizes it without changing the z-order.
    unsafe { SetWindowPos(hwnd, None, origin.x, origin.y, rect.width, rect.height, SWP_NOZORDER | SWP_NOACTIVATE) }
        .map_err(|e| e.to_string())
}

fn destroy_window(hwnd: HWND) {
    // SAFETY: only windows created by this thread are destroyed here; a window that is already
    // gone (destroyed with its parent) makes the call fail harmlessly.
    if let Err(e) = unsafe { DestroyWindow(hwnd) } {
        tracing::trace!("DestroyWindow: {e}");
    }
}

#[cfg(test)]
mod tests {
    use tessera_common::end_session::{ENDSESSION_CLOSEAPP, ENDSESSION_LOGOFF};

    use super::*;

    /// V2-M1: an installer (Restart Manager) closes the service the regular way, because the
    /// process is not terminated afterwards; at the end of the session the LEDs go off before the
    /// message returns, because it is.
    #[test]
    fn an_installer_stops_the_service_the_regular_way() {
        let closeapp = ENDSESSION_CLOSEAPP as isize;
        assert_eq!(end_session_action(EndSession::end(1, closeapp)), EndAction::Exit);
        assert_eq!(end_session_action(EndSession::end(1, ENDSESSION_LOGOFF as isize)), EndAction::StopNow);
        assert_eq!(end_session_action(EndSession::end(1, 0)), EndAction::StopNow);
        assert_eq!(end_session_action(EndSession::end(0, closeapp)), EndAction::None);
    }
}

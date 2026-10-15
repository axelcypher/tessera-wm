//! Process level integration: DPI awareness, the parent process watcher, console control
//! events, the crash filter, the backdrop, fullscreen detection and the session lock / display
//! state notifications.

use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use tessera_config::bar::Backdrop;
use windows::Win32::Foundation::{
    ERROR_INVALID_PARAMETER, ERROR_NOT_ALL_ASSIGNED, FILETIME, GetLastError, HANDLE, HWND, LPARAM, LUID, RECT,
    WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, SetConsoleCtrlHandler};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
    WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSRegisterSessionNotification,
    WTSSessionInfoEx, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, INFINITE, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, GetClassNameW, GetForegroundWindow, GetWindowRect,
};
use windows::core::PWSTR;
use windows::core::{BOOL, s, w};

use super::mailbox::Mailbox;
use super::util::{OwnedHandle, from_wide};

/// Attaches to the console of the parent process, if any, so that `--help` and errors are
/// visible when the bar is started from a terminal (the binary uses the GUI subsystem).
/// Returns whether a console is attached.
pub(crate) fn attach_parent_console() -> bool {
    // SAFETY: no preconditions; fails harmlessly when the parent has no console.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}

/// The Windows build number (e.g. `22631`), `0` if unknown. Read once.
pub(crate) fn os_build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(read_os_build)
}

fn read_os_build() -> u32 {
    let mut buf = [0u16; 32];
    let mut len = u32::try_from(std::mem::size_of_val(&buf)).unwrap_or(0);
    // SAFETY: the output buffer and its size in bytes are valid for the duration of the call.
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
    if status.is_err() {
        return 0;
    }
    let chars = (len as usize / 2).min(buf.len());
    from_wide(&buf[..chars]).trim().parse().unwrap_or(0)
}

/// First build with `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2).
const BACKDROP_MIN_BUILD: u32 = 22_621;

/// Makes the process per-monitor DPI aware (v2), so that all coordinates are physical pixels
/// and the bar renders crisply on every monitor.
pub(crate) fn enable_per_monitor_dpi_awareness() {
    // SAFETY: no preconditions; fails harmlessly if the awareness was already set (manifest).
    if let Err(e) = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        tracing::debug!("SetProcessDpiAwarenessContext failed (already set by a manifest?): {e}");
    }
}

fn filetime_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

fn creation_time(process: HANDLE) -> Option<u64> {
    let (mut created, mut exited, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: valid process handle and out pointers to initialised FILETIMEs.
    unsafe { GetProcessTimes(process, &raw mut created, &raw mut exited, &raw mut kernel, &raw mut user) }
        .ok()
        .map(|()| filetime_u64(created))
}

/// Exits the bar (via the mailbox) when the process `pid` terminates.
///
/// A parent that already exited is detected even if its process id has been reused: a process
/// created after the bar cannot be its parent.
pub(crate) fn spawn_parent_watcher(pid: u32, mailbox: Arc<Mailbox>) {
    // SAFETY: OpenProcess has no memory safety preconditions; the handle is owned below.
    let handle = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => OwnedHandle(h),
        // There is no process with this id (any more).
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => {
            tracing::info!(pid, "the parent process is gone; exiting");
            mailbox.request_quit(super::exit::OK, "parent process is gone");
            return;
        }
        // E.g. access denied: the parent may well be alive, so keep running unsupervised.
        Err(e) => {
            tracing::warn!(pid, "cannot watch the parent process ({e}); the bar will not exit with it");
            return;
        }
    };
    // SAFETY: the pseudo handle of the current process is always valid.
    let own = creation_time(unsafe { GetCurrentProcess() });
    if let (Some(parent), Some(own)) = (creation_time(handle.0), own)
        && parent > own
    {
        tracing::info!(pid, "process id was reused; the parent is gone; exiting");
        mailbox.request_quit(super::exit::OK, "parent process is gone");
        return;
    }
    let spawned = std::thread::Builder::new().name("tessera-bar-parent".into()).spawn(move || {
        // Move the whole owner (not just the raw field) into the thread.
        let handle = handle;
        // SAFETY: `handle` stays open until the wait returns.
        let result = unsafe { WaitForSingleObject(handle.0, INFINITE) };
        if result == WAIT_OBJECT_0 {
            tracing::info!(pid, "parent process exited; exiting");
            mailbox.request_quit(super::exit::OK, "parent process exited");
        } else {
            tracing::warn!(pid, "waiting for the parent process failed ({result:?})");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("cannot start the parent watcher: {e}");
    }
}

static CONSOLE_MAILBOX: OnceLock<Arc<Mailbox>> = OnceLock::new();
static SHUTDOWN_DONE: Mutex<bool> = Mutex::new(false);
static SHUTDOWN_CV: Condvar = Condvar::new();

const CTRL_C: u32 = 0;
const CTRL_BREAK: u32 = 1;
const CTRL_CLOSE: u32 = 2;
const CTRL_LOGOFF: u32 = 5;
const CTRL_SHUTDOWN: u32 = 6;

/// Time the console close handler waits for the cleanup (the system kills the process after
/// about five seconds).
const CLOSE_GRACE: Duration = Duration::from_millis(4_500);

unsafe extern "system" fn console_handler(ctrl: u32) -> BOOL {
    let Some(mailbox) = CONSOLE_MAILBOX.get() else { return false.into() };
    match ctrl {
        CTRL_C | CTRL_BREAK => {
            mailbox.request_quit(super::exit::OK, "console interrupt");
            true.into()
        }
        CTRL_CLOSE | CTRL_LOGOFF | CTRL_SHUTDOWN => {
            mailbox.request_quit(super::exit::OK, "console closed");
            // The process is terminated when this handler returns: wait until the UI thread
            // has removed the AppBars (bounded by the system's own timeout).
            let guard = SHUTDOWN_DONE.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = SHUTDOWN_CV.wait_timeout_while(guard, CLOSE_GRACE, |done| !*done);
            true.into()
        }
        _ => false.into(),
    }
}

/// Routes console control events (Ctrl+C, closing the console window) to a graceful exit.
pub(crate) fn install_console_handler(mailbox: &Arc<Mailbox>) {
    let _ = CONSOLE_MAILBOX.set(Arc::clone(mailbox));
    // SAFETY: the handler is a valid `extern "system"` function for the life of the process.
    if let Err(e) = unsafe { SetConsoleCtrlHandler(Some(console_handler), true) } {
        tracing::debug!("SetConsoleCtrlHandler failed: {e}");
    }
}

/// Signals a waiting console handler that cleanup has finished.
pub(crate) fn signal_shutdown_complete() {
    *SHUTDOWN_DONE.lock().unwrap_or_else(PoisonError::into_inner) = true;
    SHUTDOWN_CV.notify_all();
}

fn set_attribute<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> windows::core::Result<()> {
    // The attribute values are 4-byte integers; the size always fits into u32.
    let size = std::mem::size_of::<T>() as u32;
    // SAFETY: `value` points to `size` readable bytes for the duration of the call.
    unsafe { DwmSetWindowAttribute(hwnd, attribute, std::ptr::from_ref(value).cast(), size) }
}

/// First build with `ACCENT_ENABLE_ACRYLICBLURBEHIND` (Windows 10 1803).
const ACRYLIC_MIN_BUILD: u32 = 17_134;

/// `ACCENT_STATE` values of the (undocumented, but stable since Windows 10) accent policy.
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
/// `WCA_ACCENT_POLICY`.
const WCA_ACCENT_POLICY: u32 = 19;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    /// Tint as `0xAABBGGRR`.
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct CompositionAttribute {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetWindowCompositionAttributeFn = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> BOOL;

/// `user32!SetWindowCompositionAttribute`, looked up at run time because it is not in the
/// import library. Explorer, yasb and most other bars use it for blur and acrylic.
fn set_window_composition_attribute() -> Option<SetWindowCompositionAttributeFn> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| {
        // SAFETY: user32 is loaded in every GUI process; the name is a static string.
        let module = unsafe { GetModuleHandleW(w!("user32.dll")) }.ok()?;
        // SAFETY: valid module handle and a static, NUL-terminated name.
        let proc = unsafe { GetProcAddress(module, s!("SetWindowCompositionAttribute")) }?;
        Some(proc as usize)
    });
    // SAFETY: the address was returned by GetProcAddress for this export, whose signature
    // `BOOL WINAPI SetWindowCompositionAttribute(HWND, WINDOWCOMPOSITIONATTRIBDATA*)` matches
    // `SetWindowCompositionAttributeFn`.
    addr.map(|a| unsafe { std::mem::transmute::<usize, SetWindowCompositionAttributeFn>(a) })
}

/// Enables a blur or acrylic accent behind the window. Unlike the DWM system backdrops it does
/// not depend on the window being active, so it works for the bar, which never is (P4-N2).
fn apply_accent(hwnd: HWND, state: u32) -> bool {
    let Some(set) = set_window_composition_attribute() else {
        tracing::debug!("SetWindowCompositionAttribute is not available");
        return false;
    };
    // The bar draws its own (translucent) background over the accent, so the accent's own tint
    // is almost transparent (a zero alpha disables acrylic on some builds).
    let mut policy =
        AccentPolicy { accent_state: state, accent_flags: 0, gradient_color: 0x0100_0000, animation_id: 0 };
    let mut data = CompositionAttribute {
        attribute: WCA_ACCENT_POLICY,
        data: (&raw mut policy).cast(),
        size: std::mem::size_of::<AccentPolicy>(),
    };
    // SAFETY: `data` points to a valid accent policy of the given size for the duration of
    // the call; the window is ours.
    let ok = unsafe { set(hwnd, &raw mut data) }.as_bool();
    if !ok {
        tracing::debug!("SetWindowCompositionAttribute failed: {}", windows::core::Error::from_thread());
    }
    ok
}

/// Applies `backdrop`:
///
/// * `blur` and `acrylic` use the window's accent policy (Windows 10 and 11; acrylic needs
///   1803 or newer and falls back to blur). They do not depend on the window being active.
/// * `mica` uses the DWM system backdrop (Windows 11 22H2+). Windows renders mica's inactive
///   appearance for a window that is never activated (see docs/bar.md).
///
/// On Windows 11 DWM rounds the corners when `rounded` is set (the accent is clipped to the
/// window's shape).
pub(crate) fn apply_backdrop(hwnd: HWND, backdrop: Backdrop, dark: bool, rounded: bool) {
    let build = os_build();
    match backdrop {
        Backdrop::None => return,
        Backdrop::Blur => {
            apply_accent(hwnd, ACCENT_ENABLE_BLURBEHIND);
        }
        Backdrop::Acrylic => {
            let state =
                if build >= ACRYLIC_MIN_BUILD { ACCENT_ENABLE_ACRYLICBLURBEHIND } else { ACCENT_ENABLE_BLURBEHIND };
            apply_accent(hwnd, state);
        }
        Backdrop::Mica => {
            if build < BACKDROP_MIN_BUILD {
                tracing::debug!(build, "backdrop mica ignored: it needs Windows 11 22H2 (build 22621) or newer");
                return;
            }
            let dark: BOOL = dark.into();
            if let Err(e) = set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark) {
                tracing::debug!("DWMWA_USE_IMMERSIVE_DARK_MODE not supported: {e}");
            }
            let kind: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW;
            if let Err(e) = set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind) {
                tracing::debug!("system backdrop mica not supported: {e}");
                return;
            }
            let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            // SAFETY: valid window handle and pointer to an initialised MARGINS.
            if let Err(e) = unsafe { DwmExtendFrameIntoClientArea(hwnd, &raw const margins) } {
                tracing::debug!("DwmExtendFrameIntoClientArea failed: {e}");
            }
        }
    }
    if build >= BACKDROP_MIN_BUILD {
        let corner: DWM_WINDOW_CORNER_PREFERENCE = if rounded { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        if let Err(e) = set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner) {
            tracing::debug!("DWMWA_WINDOW_CORNER_PREFERENCE not supported: {e}");
        }
    }
}

/// The top level exception filter: releases the reserved screen space and lets the default
/// handling (Windows Error Reporting, termination) continue.
unsafe extern "system" fn crash_filter(_info: *const EXCEPTION_POINTERS) -> i32 {
    super::appbar::remove_all();
    EXCEPTION_CONTINUE_SEARCH
}

/// Installs [`crash_filter`] for exceptions no handler caught (access violations and other
/// structured exceptions on any thread). Panics are handled by the panic hook; an abort ends
/// the process with `__fastfail`, which no filter sees.
pub(crate) fn install_crash_filter() {
    // SAFETY: the filter is a valid `extern "system"` function for the life of the process; the
    // previous filter (none in a Rust program) is not chained.
    let _ = unsafe { SetUnhandledExceptionFilter(Some(crash_filter)) };
}

/// Session lock and display state notifications of the controller window (P4-N14). Dropping it
/// unregisters them.
#[derive(Debug)]
pub(crate) struct ActivityNotifications {
    hwnd: HWND,
    session: bool,
    display: Option<HPOWERNOTIFY>,
}

impl ActivityNotifications {
    /// Registers `hwnd` for `WM_WTSSESSION_CHANGE` (lock/unlock) and the console display state
    /// (`PBT_POWERSETTINGCHANGE` with `GUID_CONSOLE_DISPLAY_STATE`).
    pub(crate) fn register(hwnd: HWND) -> Self {
        // SAFETY: our own top-level window; unregistered in `Drop`.
        let session = match unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } {
            Ok(()) => true,
            Err(e) => {
                tracing::debug!("no session lock notifications: {e}");
                false
            }
        };
        // SAFETY: a window handle passed as the recipient (DEVICE_NOTIFY_WINDOW_HANDLE) and a
        // static GUID; unregistered in `Drop`.
        let display = match unsafe {
            RegisterPowerSettingNotification(HANDLE(hwnd.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE)
        } {
            Ok(h) => Some(h),
            Err(e) => {
                tracing::debug!("no display state notifications: {e}");
                None
            }
        };
        Self { hwnd, session, display }
    }
}

impl Drop for ActivityNotifications {
    fn drop(&mut self) {
        if self.session {
            // SAFETY: registered for this window in `register`.
            let _ = unsafe { WTSUnRegisterSessionNotification(self.hwnd) };
        }
        if let Some(h) = self.display.take() {
            // SAFETY: the handle was returned by RegisterPowerSettingNotification.
            let _ = unsafe { UnregisterPowerSettingNotification(h) };
        }
    }
}

/// Whether the session is locked right now. The lock notifications only report changes, so a
/// bar started in a locked session (restarted by the daemon after a crash, or started by a
/// configuration change) asks once (V2-N18). The display state needs no such query: Windows
/// sends the current state right after `RegisterPowerSettingNotification`. `None` when Windows
/// cannot tell.
pub(crate) fn session_locked() -> Option<bool> {
    let mut buffer = PWSTR::null();
    let mut bytes = 0u32;
    // SAFETY: valid out pointers; the buffer is allocated by WTS and freed below.
    if let Err(e) = unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &raw mut buffer,
            &raw mut bytes,
        )
    } {
        tracing::debug!("cannot query the session state: {e}");
        return None;
    }
    let info = buffer.0.cast::<WTSINFOEXW>();
    let flags = if !info.is_null() && usize::try_from(bytes).unwrap_or(0) >= std::mem::size_of::<WTSINFOEXW>() {
        // SAFETY: WTS returned a WTSINFOEXW of at least its size; it is copied (without assuming
        // the alignment of the allocation) before it is freed.
        let info = unsafe { info.read_unaligned() };
        // SAFETY: level 1 is the only member of the union, and the one WTS fills.
        let flags = unsafe { info.Data.WTSInfoExLevel1.SessionFlags };
        (info.Level == 1).then_some(flags)
    } else {
        None
    };
    // SAFETY: allocated by WTSQuerySessionInformationW and freed exactly once.
    unsafe { WTSFreeMemory(buffer.0.cast()) };
    // (Windows 7 reported these two values swapped; Tessera needs Windows 10 or newer.)
    match u32::from_ne_bytes(flags?.to_ne_bytes()) {
        WTS_SESSIONSTATE_LOCK => Some(true),
        WTS_SESSIONSTATE_UNLOCK => Some(false),
        _ => None,
    }
}

/// The display state of a `PBT_POWERSETTINGCHANGE` notification: `Some(true)` on (or dimmed),
/// `Some(false)` off, `None` for another setting.
///
/// # Safety
///
/// `lparam` must be the lParam of a `WM_POWERBROADCAST` / `PBT_POWERSETTINGCHANGE` message that
/// is being handled (it points to a `POWERBROADCAST_SETTING` valid for the message).
pub(crate) unsafe fn display_state(lparam: LPARAM) -> Option<bool> {
    let setting = lparam.0 as *const POWERBROADCAST_SETTING;
    // SAFETY: guaranteed by the caller; the pointer is checked for null.
    let setting = unsafe { setting.as_ref() }?;
    if setting.PowerSetting != GUID_CONSOLE_DISPLAY_STATE || setting.DataLength < 4 {
        return None;
    }
    // SAFETY: DataLength >= 4, so a DWORD follows the header; it is read unaligned because the
    // field is declared as a byte array.
    let value = unsafe { std::ptr::addr_of!(setting.Data).cast::<u32>().read_unaligned() };
    Some(value != 0)
}

/// Window classes of the desktop, which covers the monitor without being a fullscreen app.
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// Whether the foreground window covers the whole monitor of `bar`.
pub(crate) fn foreground_is_fullscreen_on(bar: HWND) -> bool {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() || fg == bar {
        return false;
    }
    let mut class = [0u16; 64];
    // SAFETY: `class` is a writable buffer of the given length.
    let len = unsafe { GetClassNameW(fg, &mut class) };
    let class = from_wide(&class[..usize::try_from(len).unwrap_or(0).min(class.len())]);
    if DESKTOP_CLASSES.iter().any(|c| class.eq_ignore_ascii_case(c)) {
        return false;
    }
    // SAFETY: plain handle queries.
    let (fg_monitor, bar_monitor) =
        unsafe { (MonitorFromWindow(fg, MONITOR_DEFAULTTONULL), MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST)) };
    if fg_monitor.is_invalid() || fg_monitor != bar_monitor {
        return false;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is a MONITORINFO with a correct cbSize.
    if !unsafe { GetMonitorInfoW(fg_monitor, &raw mut info) }.as_bool() {
        return false;
    }
    let mut rect = RECT::default();
    // SAFETY: valid out pointer.
    if unsafe { GetWindowRect(fg, &raw mut rect) }.is_err() {
        return false;
    }
    let m = info.rcMonitor;
    rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
}

/// Enables `SeShutdownPrivilege` for this process (needed for restart, shut down and sleep).
pub(crate) fn enable_shutdown_privilege() -> windows::core::Result<()> {
    let mut token = HANDLE::default();
    // SAFETY: valid pseudo handle and out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &raw mut token) }?;
    let token = OwnedHandle(token);
    let mut luid = LUID::default();
    // SAFETY: constant privilege name and valid out pointer.
    unsafe { LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &raw mut luid) }?;
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
    };
    // SAFETY: `privileges` is a valid TOKEN_PRIVILEGES with one entry; no previous state.
    unsafe { AdjustTokenPrivileges(token.0, false, Some(&raw const privileges), 0, None, None) }?;
    // AdjustTokenPrivileges succeeds but sets ERROR_NOT_ALL_ASSIGNED if the user lacks it.
    // SAFETY: no preconditions.
    if unsafe { GetLastError() } == ERROR_NOT_ALL_ASSIGNED {
        return Err(windows::core::Error::from(ERROR_NOT_ALL_ASSIGNED.to_hresult()));
    }
    Ok(())
}

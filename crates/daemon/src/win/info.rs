//! Gathering information about windows and processes.
//!
//! Only functions that never send messages to the inspected window are used
//! (`InternalGetWindowText` instead of `GetWindowTextW`), so a hung application can never block
//! the window manager.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use tessera_core::{Rect, WindowFlags, WindowId, WindowInfo};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, FILETIME, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    WS_CAPTION, WS_CHILD, WS_EX_APPWINDOW, WS_EX_DLGMODALFRAME, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};
use windows::core::{BOOL, HSTRING, PWSTR, w};

/// Process information is cached briefly: bursts of events for the same application are common,
/// while process ids can be reused after a process exits.
const PROCESS_TTL: Duration = Duration::from_secs(5);
/// Upper bound of cached processes.
const MAX_CACHED_PROCESSES: usize = 512;

/// Converts a window id into a handle.
#[must_use]
pub fn hwnd(w: WindowId) -> HWND {
    HWND(w.0 as usize as *mut c_void)
}

/// Converts a handle into a window id.
#[must_use]
pub fn window_id(h: HWND) -> WindowId {
    WindowId(h.0 as usize as u64)
}

/// Closes a handle when dropped.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by OpenProcess/OpenProcessToken and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Debug, Clone)]
struct ProcessEntry {
    path: String,
    exe: String,
    elevated: bool,
    /// Process creation time (FILETIME ticks), `0` if unknown.
    started: u64,
    at: Instant,
}

/// Window information provider with a small process cache.
#[derive(Debug)]
pub struct InfoCache {
    processes: HashMap<u32, ProcessEntry>,
    own_pid: u32,
    self_elevated: bool,
}

impl InfoCache {
    /// Creates the cache.
    #[must_use]
    pub fn new() -> Self {
        Self { processes: HashMap::new(), own_pid: std::process::id(), self_elevated: current_process_elevated() }
    }

    /// Whether the daemon itself runs elevated.
    #[must_use]
    pub const fn self_elevated(&self) -> bool {
        self.self_elevated
    }

    /// Information about a top level window of another process.
    pub fn window_info(&mut self, w: WindowId) -> Option<WindowInfo> {
        let h = hwnd(w);
        // SAFETY: all calls below accept arbitrary (even stale) window handles and only read
        // window state; none of them sends a message to the window.
        unsafe {
            if !IsWindow(Some(h)).as_bool() {
                return None;
            }
            let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
            if style & WS_CHILD.0 != 0 {
                return None;
            }
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&raw mut pid));
            if pid == 0 || pid == self.own_pid {
                return None;
            }
            let class = class_name(h);
            let title = window_text(h);
            let mut process = self.process(pid);
            if class == "ApplicationFrameWindow"
                && let Some(app_pid) = uwp_app_pid(h, pid)
            {
                // UWP apps are hosted by ApplicationFrameHost.exe; rules should see the app.
                process = self.process(app_pid);
            }
            let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            let visible = IsWindowVisible(h).as_bool();
            let minimized = IsIconic(h).as_bool();
            let maximized = IsZoomed(h).as_bool();
            let flags = WindowFlags {
                visible,
                minimized,
                maximized,
                fullscreen: visible && !minimized && !maximized && covers_monitor_without_frame(h, style),
                cloaked: is_cloaked(h),
                caption: style & WS_CAPTION.0 == WS_CAPTION.0,
                resizable: style & WS_THICKFRAME.0 != 0,
                popup: style & WS_POPUP.0 != 0,
                child: false,
                tool_window: ex & WS_EX_TOOLWINDOW.0 != 0,
                app_window: ex & WS_EX_APPWINDOW.0 != 0,
                no_activate: ex & WS_EX_NOACTIVATE.0 != 0,
                layered: ex & WS_EX_LAYERED.0 != 0,
                transparent: ex & WS_EX_TRANSPARENT.0 != 0,
                topmost: ex & WS_EX_TOPMOST.0 != 0,
                dialog_frame: ex & WS_EX_DLGMODALFRAME.0 != 0,
                owned,
                elevated: process.elevated && !self.self_elevated,
            };
            Some(WindowInfo {
                id: w,
                pid,
                title,
                class,
                exe: process.exe,
                path: process.path,
                process_started: process.started,
                rect: frame_rect(h).unwrap_or_default(),
                flags,
            })
        }
    }

    fn process(&mut self, pid: u32) -> ProcessEntry {
        let now = Instant::now();
        if let Some(e) = self.processes.get(&pid)
            && now.duration_since(e.at) < PROCESS_TTL
        {
            return e.clone();
        }
        if self.processes.len() >= MAX_CACHED_PROCESSES {
            self.processes.retain(|_, e| now.duration_since(e.at) < PROCESS_TTL);
        }
        let entry = query_process(pid, now);
        self.processes.insert(pid, entry.clone());
        entry
    }
}

impl Default for InfoCache {
    fn default() -> Self {
        Self::new()
    }
}

fn query_process(pid: u32, now: Instant) -> ProcessEntry {
    // SAFETY: OpenProcess returns an owned handle (closed by OwnedHandle); the buffers passed
    // to QueryFullProcessImageNameW are valid for the given length.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return ProcessEntry { path: String::new(), exe: String::new(), elevated: false, started: 0, at: now };
        };
        let handle = OwnedHandle(handle);
        let path = image_path(handle.0);
        let exe = path.rsplit(['\\', '/']).next().unwrap_or_default().to_owned();
        let elevated = token_elevated(handle.0).unwrap_or(true);
        let (mut created, mut exited, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let started =
            if GetProcessTimes(handle.0, &raw mut created, &raw mut exited, &raw mut kernel, &raw mut user).is_ok() {
                (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
            } else {
                0
            };
        ProcessEntry { path, exe, elevated, started, at: now }
    }
}

/// The path of the executable of `process` (empty if it cannot be read).
fn image_path(process: HANDLE) -> String {
    let mut buf = vec![0u16; 1024];
    for _ in 0..2 {
        let mut len = buf.len() as u32;
        // SAFETY: `process` is a valid process handle; the buffer is valid for `len` characters.
        if unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &raw mut len) }
            .is_ok()
        {
            return String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
        }
        buf.resize(32 * 1024, 0);
    }
    String::new()
}

/// The path of the executable that owns window `h` (sends the window no message).
#[must_use]
pub fn window_process_path(h: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: valid out pointer; any window handle is accepted.
    unsafe { GetWindowThreadProcessId(h, Some(&raw mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: OpenProcess returns an owned handle (closed by OwnedHandle).
    let handle = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    Some(image_path(handle.0)).filter(|p| !p.is_empty())
}

/// Whether the process behind `process` runs elevated. `None` if the token cannot be inspected
/// (callers treat that as elevated: such windows cannot be moved by a non-elevated process).
fn token_elevated(process: HANDLE) -> Option<bool> {
    // SAFETY: `process` is a valid process handle; the token handle is owned and closed; the
    // output buffer is a TOKEN_ELEVATION of the size passed.
    unsafe {
        let mut token = HANDLE::default();
        if let Err(e) = OpenProcessToken(process, TOKEN_QUERY, &raw mut token) {
            return if e.code() == E_ACCESSDENIED { None } else { Some(false) };
        }
        let token = OwnedHandle(token);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut len,
        )
        .ok()?;
        Some(elevation.TokenIsElevated != 0)
    }
}

/// Whether the daemon process runs elevated.
#[must_use]
pub fn current_process_elevated() -> bool {
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    token_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer is valid for its length.
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0).min(buf.len())])
}

fn window_text(h: HWND) -> String {
    let mut buf = vec![0u16; 1024];
    // SAFETY: the buffer is valid for its length; InternalGetWindowText does not send messages.
    let n = unsafe { InternalGetWindowText(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0).min(buf.len())])
}

fn is_cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: the output buffer is a u32 of the size passed.
    unsafe {
        DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32).is_ok()
            && cloaked != 0
    }
}

fn to_rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top))
}

/// The visible frame of a window (without the invisible resize borders of Windows 10/11).
pub fn frame_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: the output buffer is a RECT of the size passed.
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).is_ok()
        {
            return Some(to_rect(&r));
        }
        GetWindowRect(h, &raw mut r).ok()?;
    }
    Some(to_rect(&r))
}

/// Whether a window covers its whole monitor without a caption (borderless fullscreen: games,
/// video players, browsers in fullscreen mode). `style` is its `GWL_STYLE`.
#[must_use]
pub fn covers_monitor_without_frame(h: HWND, style: u32) -> bool {
    if style & WS_CAPTION.0 == WS_CAPTION.0 {
        return false;
    }
    let Some(rect) = window_rect(h) else { return false };
    // SAFETY: monitor queries with a valid, size-initialised MONITORINFO; no message is sent to
    // the window.
    unsafe {
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
        if monitor.is_invalid() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &raw mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        rect.x <= m.left && rect.y <= m.top && rect.right() >= m.right && rect.bottom() >= m.bottom
    }
}

/// Whether a window is borderless fullscreen right now (cheap check for location changes).
#[must_use]
pub fn is_fullscreen(h: HWND) -> bool {
    // SAFETY: plain state queries that accept any handle.
    unsafe {
        IsWindowVisible(h).as_bool()
            && !IsIconic(h).as_bool()
            && !IsZoomed(h).as_bool()
            && covers_monitor_without_frame(h, GetWindowLongPtrW(h, GWL_STYLE) as u32)
    }
}

/// The window rectangle including invisible borders.
pub fn window_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: the output buffer is a valid RECT.
    unsafe { GetWindowRect(h, &raw mut r).ok()? };
    Some(to_rect(&r))
}

struct UwpSearch {
    frame_pid: u32,
    found: Option<u32>,
}

unsafe extern "system" fn uwp_child(h: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam points to the UwpSearch owned by `uwp_app_pid` for the duration of the
    // enumeration.
    let search = unsafe { &mut *(lparam.0 as *mut UwpSearch) };
    if class_name(h) == "Windows.UI.Core.CoreWindow" {
        let mut pid = 0u32;
        // SAFETY: valid output pointer.
        unsafe { GetWindowThreadProcessId(h, Some(&raw mut pid)) };
        if pid != 0 && pid != search.frame_pid {
            search.found = Some(pid);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn uwp_app_pid(frame: HWND, frame_pid: u32) -> Option<u32> {
    let mut search = UwpSearch { frame_pid, found: None };
    // SAFETY: the callback only dereferences `search`, which outlives the call.
    unsafe {
        let _ = EnumChildWindows(Some(frame), Some(uwp_child), LPARAM((&raw mut search) as isize));
    }
    search.found
}

unsafe extern "system" fn collect_window(h: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam points to the Vec owned by `top_level_windows` during the enumeration.
    let list = unsafe { &mut *(lparam.0 as *mut Vec<WindowId>) };
    list.push(window_id(h));
    BOOL(1)
}

/// All top level windows in z-order (topmost first).
#[must_use]
pub fn top_level_windows() -> Vec<WindowId> {
    let mut list: Vec<WindowId> = Vec::with_capacity(256);
    // SAFETY: the callback only pushes into `list`, which outlives the call.
    unsafe {
        let _ = EnumWindows(Some(collect_window), LPARAM((&raw mut list) as isize));
    }
    list
}

/// The file description in the version resource of an executable (`Google Chrome` for
/// `chrome.exe`; the names whkd matches and Task Manager shows), `None` if it has none.
///
/// The languages of the resource's translation table are tried in order, then US English with
/// the Unicode and the Windows-1252 code page (used by executables without a table).
#[must_use]
pub fn file_description(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let wide = HSTRING::from(path);
    // SAFETY: `wide` is a NUL terminated path that outlives the call.
    let size = unsafe { GetFileVersionInfoSizeW(&wide, None) };
    if size == 0 {
        return None;
    }
    // A u32 buffer: the structures of a version resource are 32-bit aligned, so the UTF-16 data
    // VerQueryValueW points into is aligned for u16 reads.
    let mut data = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: `data` is writable for at least `size` bytes.
    unsafe { GetFileVersionInfoW(&wide, None, size, data.as_mut_ptr().cast()) }.ok()?;
    let block: *const c_void = data.as_ptr().cast();
    let mut languages: Vec<(u16, u16)> = Vec::new();
    let mut table: *mut c_void = std::ptr::null_mut();
    let mut table_len = 0u32;
    // SAFETY: `block` is the version resource read above; on success `table` points into it and
    // `table_len` is the size of the translation table in bytes.
    let found = unsafe { VerQueryValueW(block, w!("\\VarFileInfo\\Translation"), &raw mut table, &raw mut table_len) };
    if found.as_bool() && !table.is_null() {
        let count = table_len as usize / 2;
        // SAFETY: the translation table consists of `count` aligned u16 values inside `data`,
        // which outlives the slice.
        let values = unsafe { std::slice::from_raw_parts(table.cast::<u16>(), count) };
        languages.extend(values.chunks_exact(2).map(|pair| (pair[0], pair[1])));
    }
    languages.extend([(0x0409, 0x04B0), (0x0409, 0x04E4)]);
    for (language, code_page) in languages {
        let query = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{code_page:04x}\\FileDescription"));
        let mut value: *mut c_void = std::ptr::null_mut();
        let mut chars = 0u32;
        // SAFETY: as above; on success `value` points to `chars` UTF-16 units inside `data`.
        let found = unsafe { VerQueryValueW(block, &query, &raw mut value, &raw mut chars) };
        if !found.as_bool() || value.is_null() || chars == 0 {
            continue;
        }
        // SAFETY: `value` points to `chars` aligned UTF-16 units inside `data`, which outlives the
        // slice.
        let units = unsafe { std::slice::from_raw_parts(value.cast::<u16>(), chars as usize) };
        let text = String::from_utf16_lossy(units).trim_matches(char::from(0)).trim().to_owned();
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_descriptions_come_from_the_version_resource() {
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let notepad = format!(r"{system}\System32\notepad.exe");
        if std::path::Path::new(&notepad).exists() {
            let description = file_description(&notepad);
            assert!(description.as_deref().is_some_and(|d| !d.is_empty()), "{description:?}");
        }
        assert_eq!(file_description(""), None);
        assert_eq!(file_description(r"C:\does\not\exist.exe"), None);
    }
}

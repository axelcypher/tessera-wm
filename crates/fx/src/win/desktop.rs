//! Win32 queries about the desktop: finding the wallpaper host, analysing the foreground
//! window for the fullscreen pause, collecting window rectangles for the coverage fallback and
//! repainting the desktop on exit. Decisions are made by the pure functions in
//! [`crate::host`], [`crate::monitors`] and [`crate::pause`].

use tessera_core::{MonitorInfo, Rect};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE,
    RedrawWindow,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SMTO_ABORTIFHUNG, SMTO_NORMAL, SendMessageTimeoutW,
    WS_CAPTION, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use windows::core::{BOOL, w};

use crate::host::{HostChoice, ShellLayout, TopLevel, choose_host};
use crate::monitors::fullscreen_covers;
use crate::pause::NotificationState;

/// Undocumented message that makes Explorer split the desktop (see [`crate::host`]).
const SPAWN_WORKERW: u32 = 0x052C;
/// How long Explorer may take to answer [`SPAWN_WORKERW`].
const SPAWN_TIMEOUT_MS: u32 = 1000;
/// Windows smaller than this (in either dimension) are ignored for coverage.
const MIN_COVERING_SIZE: i32 = 32;

/// Classes of shell windows that never count as covering or fullscreen applications.
const SHELL_CLASSES: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// The window hosting the wallpaper windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Host {
    /// Parent of the wallpaper windows.
    pub(crate) parent: HWND,
    /// Wallpaper windows are ordered directly below this window (`SHELLDLL_DefView` on the
    /// raised desktop); `None` = no ordering needed.
    pub(crate) below: Option<HWND>,
    /// How the host was chosen.
    pub(crate) choice: HostChoice,
    /// The layout is final (otherwise it is checked again, see [`crate::host::recheck_delay`]).
    pub(crate) settled: bool,
}

/// The class name of a window.
pub(crate) fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: `buf` is a writable buffer; the function writes at most its length (with NUL).
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn defview_child(parent: HWND) -> Option<HWND> {
    // SAFETY: plain window lookup; a missing child is reported as an error.
    unsafe { FindWindowExW(Some(parent), None, w!("SHELLDLL_DefView"), None) }.ok()
}

fn worker_child(parent: HWND) -> Option<HWND> {
    // SAFETY: plain window lookup; a missing child is reported as an error.
    unsafe { FindWindowExW(Some(parent), None, w!("WorkerW"), None) }.ok()
}

/// Collects all top-level windows in z-order.
fn top_level_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `&mut Vec<HWND>` passed by `top_level_windows`, which outlives
        // the synchronous EnumWindows call. Pushing cannot unwind across the FFI boundary
        // except on allocation failure, which aborts anyway.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
        list.push(hwnd);
        true.into()
    }
    let mut list: Vec<HWND> = Vec::with_capacity(256);
    // SAFETY: the callback only pushes into `list`, which lives until EnumWindows returns.
    // EnumWindows reports an error when the callback stops early, which it never does.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) };
    list
}

/// Finds (and if necessary asks Explorer to create) the wallpaper host.
pub(crate) fn acquire_host() -> Result<Host, String> {
    // SAFETY: plain window lookup.
    let progman = unsafe { FindWindowW(w!("Progman"), None) }
        .map_err(|e| format!("Progman not found ({e}); is Explorer running?"))?;
    let mut result = 0usize;
    // SAFETY: `progman` is a window handle (a stale one makes the call fail); `result` outlives
    // the call. The timeout and SMTO_ABORTIFHUNG keep a hung Explorer from blocking us.
    let sent = unsafe {
        SendMessageTimeoutW(
            progman,
            SPAWN_WORKERW,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL | SMTO_ABORTIFHUNG,
            SPAWN_TIMEOUT_MS,
            Some(&raw mut result),
        )
    };
    let answered = sent.0 != 0;
    if !answered {
        tracing::debug!("Progman did not answer 0x052C in time; using the current desktop layout");
    }
    let defview_in_progman = defview_child(progman);
    // SAFETY: plain style query; a stale handle yields 0.
    let progman_style = unsafe { GetWindowLongPtrW(progman, GWL_EXSTYLE) } as u32;
    let windows = top_level_windows();
    let layout = ShellLayout {
        answered,
        defview_in_progman: defview_in_progman.is_some(),
        worker_in_progman: worker_child(progman).is_some(),
        progman_no_redirection: progman_style & WS_EX_NOREDIRECTIONBITMAP.0 != 0,
        top_level: windows
            .iter()
            .map(|&hwnd| {
                let is_worker = class_name(hwnd) == "WorkerW";
                TopLevel { is_worker, has_defview: is_worker && defview_child(hwnd).is_some() }
            })
            .collect(),
    };
    let decision = choose_host(&layout);
    let (choice, settled) = (decision.choice, decision.settled);
    let host = match choice {
        HostChoice::Progman => Host { parent: progman, below: defview_in_progman, choice, settled },
        HostChoice::Worker(i) => {
            let parent = windows.get(i).copied().ok_or("the desktop window list changed while it was read")?;
            Host { parent, below: None, choice, settled }
        }
        HostChoice::ProgmanFallback => Host { parent: progman, below: None, choice, settled },
    };
    tracing::debug!(
        answered = layout.answered,
        worker_in_progman = layout.worker_in_progman,
        no_redirection = layout.progman_no_redirection,
        settled,
        "desktop layout"
    );
    Ok(host)
}

/// Asks Explorer to repaint the desktop area that the wallpaper windows covered. Only
/// invalidates (no synchronous paint), so a busy Explorer cannot block the exit.
pub(crate) fn repaint_desktop(host: &Host) {
    // SAFETY: a stale handle makes the call fail harmlessly.
    let ok = unsafe { RedrawWindow(Some(host.parent), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN) };
    if !ok.as_bool() {
        tracing::debug!("could not repaint the desktop host");
    }
}

/// The shell's notification state.
pub(crate) fn notification_state() -> NotificationState {
    // SAFETY: no arguments; failures are reported as an error.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) if s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN => NotificationState::FullscreenApp,
        Ok(s) if s == QUNS_PRESENTATION_MODE => NotificationState::Presentation,
        Ok(_) => NotificationState::Normal,
        Err(e) => {
            tracing::debug!("SHQueryUserNotificationState failed: {e}");
            NotificationState::Normal
        }
    }
}

fn to_rect(r: RECT) -> Rect {
    Rect::from_ltrb(r.left, r.top, r.right, r.bottom)
}

/// Facts about a top-level window relevant to pausing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WindowFacts {
    /// Visible frame (without the invisible resize borders).
    pub(crate) rect: Rect,
    /// The window has a caption (title bar).
    pub(crate) caption: bool,
    /// Click-through or layered overlay (may be transparent).
    pub(crate) overlay: bool,
}

/// Facts about a visible, non-minimized, non-cloaked application window; `None` for shell
/// windows, our own windows and invisible ones.
pub(crate) fn window_facts(hwnd: HWND) -> Option<WindowFacts> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: plain queries on a window handle; stale handles yield FALSE / errors.
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` outlives the call.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    // SAFETY: no arguments.
    if pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    if SHELL_CLASSES.contains(&class_name(hwnd).as_str()) {
        return None;
    }
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` is a u32 as documented for DWMWA_CLOAKED; the size matches.
    let cloak = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), std::mem::size_of::<u32>() as u32)
    };
    if cloak.is_ok() && cloaked != 0 {
        return None;
    }
    let mut frame = RECT::default();
    // SAFETY: `frame` is a RECT as documented for DWMWA_EXTENDED_FRAME_BOUNDS; the size matches.
    let bounds = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut frame).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if bounds.is_err() {
        // SAFETY: `frame` outlives the call.
        unsafe { GetWindowRect(hwnd, &raw mut frame) }.ok()?;
    }
    // SAFETY: plain style queries.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    // SAFETY: as above.
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let caption = style & WS_CAPTION.0 == WS_CAPTION.0;
    let overlay =
        ex_style & WS_EX_TRANSPARENT.0 != 0 || (ex_style & WS_EX_LAYERED.0 != 0 && ex_style & WS_EX_TOOLWINDOW.0 != 0);
    Some(WindowFacts { rect: to_rect(frame), caption, overlay })
}

/// The id of the monitor showing most of `hwnd`, matched against `monitors` by rectangle.
pub(crate) fn monitor_of(hwnd: HWND, monitors: &[MonitorInfo]) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: plain query; returns a null monitor for stale handles.
    let hmonitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    if hmonitor.is_invalid() {
        return None;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is a correctly sized MONITORINFO.
    if !unsafe { GetMonitorInfoW(hmonitor, &raw mut info) }.as_bool() {
        return None;
    }
    let rect = to_rect(info.rcMonitor);
    monitors.iter().find(|m| m.rect == rect).map(|m| m.id.clone())
}

/// Monitors (ids) covered by `hwnd` like a fullscreen application.
pub(crate) fn fullscreen_monitors(facts: &WindowFacts, monitors: &[MonitorInfo]) -> Vec<String> {
    monitors
        .iter()
        .filter(|m| fullscreen_covers(&facts.rect, facts.caption, &m.rect, &m.work_area))
        .map(|m| m.id.clone())
        .collect()
}

/// Rectangles of all windows that can hide the desktop (for the coverage fallback).
pub(crate) fn covering_rects() -> Vec<Rect> {
    top_level_windows()
        .into_iter()
        .filter_map(window_facts)
        .filter(|f| !f.overlay && f.rect.width >= MIN_COVERING_SIZE && f.rect.height >= MIN_COVERING_SIZE)
        .map(|f| f.rect)
        .collect()
}

//! The windows of the taskbar widget: finding them, noticing changes, their program icons, and
//! what clicks do to them.
//!
//! * **Which windows**: like the taskbar of Windows, the visible, uncloaked top-level windows
//!   without owner that are no tool windows (or that ask for a taskbar button with
//!   `WS_EX_APPWINDOW`), plus every window the window manager manages, also the ones it hides.
//!   Shell windows and the bar's own process are left out. Only calls that send the windows no
//!   message are used (`InternalGetWindowText`, class and process queries), so a hung
//!   application cannot block the UI thread.
//! * **Packaged apps** are hosted by `ApplicationFrameHost.exe`; their program is the process
//!   of the `Windows.UI.Core.CoreWindow` inside the frame.
//! * **Changes** arrive as WinEvents (out of context, on the UI thread): windows shown, hidden,
//!   destroyed, renamed, minimized, restored, moved, cloaked and the foreground. They post
//!   [`WM_APP_TASKS`] to the controller window, which enumerates again after a short delay (at
//!   most once per delay, however many events arrive).
//! * **Icons** are read on a thread of their own (class icon, else the executable's icon) and
//!   handed to the UI thread through the mailbox.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use tessera_common::app_icon::{class_icon, executable_icon, is_shared_host};
use windows::Win32::Foundation::{FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CHILDID_SELF, CreatePopupMenu, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EnumWindows, FindWindowExW, GA_PARENT, GA_ROOTOWNER,
    GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText, IsIconic,
    IsWindow, IsWindowVisible, MF_CHECKED, MF_STRING, OBJID_WINDOW, PostMessageW, SW_MINIMIZE, SW_RESTORE,
    SetForegroundWindow, ShowWindowAsync, WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use super::mailbox::Mailbox;
use super::power::{Menu, track};
use super::util::{OwnedHandle, from_win_rect, hwnd_to_raw, raw_to_hwnd, wide};
use crate::taskbar::{TaskIcon, TaskWindow};

/// Loaded program icons by program and size in physical pixels (`None`: the program has none).
pub(crate) type IconCache = HashMap<(String, u32), Option<tessera_common::app_icon::IconImage>>;

/// Posted to the controller window when the windows may have changed.
pub(crate) const WM_APP_TASKS: u32 = WM_APP + 7;

/// How long changes are collected before the windows are enumerated again.
pub(crate) const TASKS_DELAY: Duration = Duration::from_millis(60);

/// Process information is kept briefly: process ids are reused after a process exits.
const PROCESS_TTL: Duration = Duration::from_secs(5);
/// Most cached processes.
const MAX_PROCESSES: usize = 512;

/// Classes of shell windows that are never taskbar buttons.
const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// The controller window that WinEvents are reported to (0: none).
static TARGET: AtomicIsize = AtomicIsize::new(0);

/// A process: its executable and when it started.
#[derive(Debug, Clone)]
struct Process {
    path: String,
    started: u64,
    at: Instant,
}

/// A request for a program icon.
#[derive(Debug)]
struct IconRequest {
    key: String,
    exe: String,
    window: isize,
    px: u32,
}

/// The window list source of the taskbar: the WinEvent hooks and the icon thread. Dropping it
/// removes the hooks and ends the thread.
pub(crate) struct Tasks {
    hooks: Vec<HWINEVENTHOOK>,
    processes: HashMap<u32, Process>,
    /// The program last found for a frame of a packaged app, by window: a minimized or
    /// suspended app's content window leaves its frame (P4v7-N2).
    hosted: HashMap<u64, (String, u64)>,
    icons: Option<Sender<IconRequest>>,
    own_pid: u32,
}

impl std::fmt::Debug for Tasks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tasks").field("hooks", &self.hooks.len()).finish_non_exhaustive()
    }
}

impl Tasks {
    /// Installs the hooks (reporting to `controller`) and starts the icon thread.
    pub(crate) fn start(controller: HWND, mailbox: &Arc<Mailbox>) -> Self {
        TARGET.store(hwnd_to_raw(controller), Ordering::Release);
        let ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            // The end of a move: a window dragged to another monitor changes its scope (P4v7-N3).
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ];
        let mut hooks = Vec::new();
        for (min, max) in ranges {
            // SAFETY: an out-of-context hook with a static callback; it is called on this (UI)
            // thread while it retrieves messages, and removed in `drop`.
            let hook = unsafe {
                SetWinEventHook(min, max, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
            };
            if hook.is_invalid() {
                tracing::warn!(min, max, "cannot watch the windows for the taskbar; it updates less often");
            } else {
                hooks.push(hook);
            }
        }
        let (tx, rx) = channel::<IconRequest>();
        let mailbox = Arc::clone(mailbox);
        let spawned = std::thread::Builder::new().name("taskbar-icons".into()).spawn(move || {
            for r in rx {
                let size = i32::try_from(r.px).unwrap_or(16);
                let window = raw_to_hwnd(r.window);
                let from_class = (r.window != 0).then(|| class_icon(window, size)).flatten();
                let image =
                    from_class.or_else(|| (!is_shared_host(&r.exe)).then(|| executable_icon(&r.exe, size)).flatten());
                mailbox.post_icon(TaskIcon { key: r.key, px: r.px, image });
            }
        });
        let icons = match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                tracing::warn!("cannot start the thread that loads the taskbar icons: {e}");
                None
            }
        };
        // SAFETY: no preconditions.
        let own_pid = unsafe { GetCurrentProcessId() };
        Self { hooks, processes: HashMap::new(), hosted: HashMap::new(), icons, own_pid }
    }

    /// Asks for the icon of a program at `px` physical pixels; it arrives through the mailbox.
    /// Returns `false` if it cannot be loaded.
    pub(crate) fn request_icon(&self, key: &str, exe: &str, window: u64, px: u32) -> bool {
        let request = IconRequest { key: key.to_owned(), exe: exe.to_owned(), window: window as isize, px };
        self.icons.as_ref().is_some_and(|tx| tx.send(request).is_ok())
    }

    /// The windows of the taskbar (in Z order, topmost first) and the foreground window. The
    /// windows in `managed` are listed even while they are hidden.
    pub(crate) fn enumerate(&mut self, managed: &HashSet<u64>) -> (Vec<TaskWindow>, Option<u64>) {
        let now = Instant::now();
        self.processes.retain(|_, p| now.duration_since(p.at) < PROCESS_TTL);
        if self.processes.len() > MAX_PROCESSES {
            self.processes.clear();
        }
        let mut out = Vec::new();
        for (z, h) in top_level_windows().into_iter().enumerate() {
            let id = hwnd_to_raw(h) as u64;
            let mut pid = 0u32;
            // SAFETY: valid out pointer; any window handle is accepted.
            unsafe { GetWindowThreadProcessId(h, Some(&raw mut pid)) };
            if pid == 0 || pid == self.own_pid || !(managed.contains(&id) || is_taskbar_window(h)) {
                continue;
            }
            if SHELL_CLASSES.iter().any(|c| class_name(h).eq_ignore_ascii_case(c)) {
                continue;
            }
            let own = self.process(pid, now);
            let framed = own.as_ref().is_some_and(|p| is_shared_host(&p.path));
            // Packaged apps: the program is the process of the content window in the frame;
            // while that window is away (the app is minimized or suspended), the program found
            // before (P4v7-N2). The frame host is no program of its own: a frame whose program
            // was never found has no group.
            let program = if framed { core_window_pid(h).and_then(|pid| self.process(pid, now)) } else { own.clone() };
            let (exe, started) = match (program, framed) {
                (Some(p), true) => {
                    self.hosted.insert(id, (p.path.clone(), p.started));
                    (p.path, p.started)
                }
                (Some(p), false) => (p.path, p.started),
                (None, true) => {
                    self.hosted.get(&id).cloned().unwrap_or_else(|| (String::new(), own.map_or(0, |p| p.started)))
                }
                (None, false) => (String::new(), 0),
            };
            out.push(TaskWindow {
                id,
                title: window_text(h),
                exe,
                // SAFETY: plain query on a window handle.
                minimized: unsafe { IsIconic(h) }.as_bool(),
                rect: restored_rect(h),
                started,
                z: u32::try_from(z).unwrap_or(u32::MAX),
            });
        }
        // Kept while the frame exists, also while it is cloaked on another virtual desktop and
        // not listed (P4v8-N1).
        // SAFETY: plain query on a window handle; a stale handle gives `false`.
        self.hosted.retain(|id, _| unsafe { IsWindow(Some(raw_to_hwnd(*id as isize))) }.as_bool());
        (out, foreground())
    }

    /// A process by id, from the cache or queried.
    fn process(&mut self, pid: u32, now: Instant) -> Option<Process> {
        if let Some(p) = self.processes.get(&pid) {
            return Some(p.clone());
        }
        let p = query_process(pid, now)?;
        self.processes.insert(pid, p.clone());
        Some(p)
    }
}

impl Drop for Tasks {
    fn drop(&mut self) {
        TARGET.store(0, Ordering::Release);
        for hook in self.hooks.drain(..) {
            // SAFETY: a hook installed by `start` on this thread, removed exactly once.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        // Dropping the sender ends the icon thread after its current icon.
    }
}

/// Reports changes of top-level windows to the controller window.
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
    // Shown, hidden, renamed and cloaked child windows (controls) are no taskbar windows; a
    // destroyed window may be gone already, so it always counts.
    if event != EVENT_OBJECT_DESTROY && event != EVENT_SYSTEM_FOREGROUND {
        // SAFETY: plain queries on window handles.
        let top_level = unsafe { GetAncestor(hwnd, GA_PARENT) == GetDesktopWindow() };
        if !top_level {
            return;
        }
    }
    let target = TARGET.load(Ordering::Acquire);
    if target != 0 {
        // SAFETY: posting a message has no memory safety preconditions.
        let _ = unsafe { PostMessageW(Some(raw_to_hwnd(target)), WM_APP_TASKS, WPARAM(0), LPARAM(0)) };
    }
}

unsafe extern "system" fn collect_window(h: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `Vec` passed by `top_level_windows`, alive during EnumWindows.
    let list = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
    list.push(h);
    BOOL(1)
}

/// All top-level windows in Z order (topmost first).
fn top_level_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::with_capacity(256);
    // SAFETY: the callback only pushes into `list`, which outlives the call.
    unsafe {
        let _ = EnumWindows(Some(collect_window), LPARAM((&raw mut list) as isize));
    }
    list
}

/// Whether Windows would give the window a taskbar button: visible, not cloaked (another
/// virtual desktop, a suspended app), and either `WS_EX_APPWINDOW` or an unowned window that is
/// neither a tool window nor one that cannot be activated.
fn is_taskbar_window(h: HWND) -> bool {
    // SAFETY: plain queries on a window handle.
    let (visible, ex) = unsafe { (IsWindowVisible(h).as_bool(), GetWindowLongPtrW(h, GWL_EXSTYLE)) };
    if !visible || is_cloaked(h) {
        return false;
    }
    // The extended style is a 32-bit value; the cast keeps its bits.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ex = ex as u32;
    if ex & WS_EX_APPWINDOW.0 != 0 {
        return true;
    }
    // SAFETY: plain query on a window handle.
    let owned = unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    !owned && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
}

fn is_cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: the output buffer is a u32 of the size passed.
    unsafe {
        DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32).is_ok()
            && cloaked != 0
    }
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer is valid for its length.
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0).min(buf.len())])
}

fn window_text(h: HWND) -> String {
    let mut buf = vec![0u16; 512];
    // SAFETY: the buffer is valid for its length; InternalGetWindowText sends no message.
    let n = unsafe { InternalGetWindowText(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(n).unwrap_or(0).min(buf.len())])
}

/// Where the window is, or where it returns to while it is minimized.
fn restored_rect(h: HWND) -> tessera_core::Rect {
    let mut placement = WINDOWPLACEMENT {
        // The structure is a few dozen bytes; the cast cannot truncate.
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: valid structures of the sizes the calls expect.
    unsafe {
        if IsIconic(h).as_bool() && GetWindowPlacement(h, &raw mut placement).is_ok() {
            return from_win_rect(placement.rcNormalPosition);
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &raw mut r).is_ok() {
            return from_win_rect(r);
        }
    }
    tessera_core::Rect::default()
}

/// The process of the content window of a packaged app's frame.
fn core_window_pid(frame: HWND) -> Option<u32> {
    // SAFETY: a plain window search below the frame; static class name.
    let core = unsafe { FindWindowExW(Some(frame), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }.ok()?;
    let mut pid = 0u32;
    // SAFETY: valid out pointer.
    unsafe { GetWindowThreadProcessId(core, Some(&raw mut pid)) };
    (pid != 0).then_some(pid)
}

fn query_process(pid: u32, now: Instant) -> Option<Process> {
    // SAFETY: OpenProcess returns an owned handle (closed by OwnedHandle).
    let handle = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let path = image_path(handle.0);
    let (mut created, mut exited, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: a valid process handle and four out pointers.
    let started =
        if unsafe { GetProcessTimes(handle.0, &raw mut created, &raw mut exited, &raw mut kernel, &raw mut user) }
            .is_ok()
        {
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
        } else {
            0
        };
    Some(Process { path, started, at: now })
}

/// The path of the executable of `process` (empty if it cannot be read).
fn image_path(process: HANDLE) -> String {
    let mut buf = vec![0u16; 1024];
    for _ in 0..2 {
        // The buffer has at most 32 Ki characters; the cast cannot truncate.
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

/// The foreground window; an owned window (a dialog) stands for its owner.
fn foreground() -> Option<u64> {
    // SAFETY: plain queries.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return None;
    }
    // SAFETY: plain query on a window handle.
    let root = unsafe { GetAncestor(fg, GA_ROOTOWNER) };
    let h = if root.is_invalid() { fg } else { root };
    Some(hwnd_to_raw(h) as u64)
}

/// Restores a window if it is minimized and brings it to the front. The bar may do so: the
/// click that asked for it was the last input.
pub(crate) fn activate(id: u64) {
    let h = raw_to_hwnd(id as isize);
    // SAFETY: plain window manager calls; a stale handle makes them fail harmlessly.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return;
        }
        if IsIconic(h).as_bool() {
            // Asynchronous: a hung program must not block the bar (P4v7-N1).
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        if !SetForegroundWindow(h).as_bool() {
            tracing::debug!(window = id, "SetForegroundWindow was refused");
        }
    }
}

/// Minimizes a window (Windows activates the next one).
pub(crate) fn minimize(id: u64) {
    let h = raw_to_hwnd(id as isize);
    // SAFETY: plain window manager calls; a stale handle makes them fail harmlessly.
    unsafe {
        if IsWindow(Some(h)).as_bool() {
            let _ = ShowWindowAsync(h, SW_MINIMIZE);
        }
    }
}

/// Shows the menu of a taskbar button (`(title, checked)` per window) and returns the index of
/// the chosen window.
pub(crate) fn show_window_menu(
    owner: HWND,
    anchor: POINT,
    open_upwards: bool,
    entries: &[(String, bool)],
) -> Option<usize> {
    // SAFETY: plain menu construction; every label is a NUL-terminated buffer that outlives its
    // AppendMenuW call (the menu copies the text).
    let menu = unsafe {
        let menu = Menu(CreatePopupMenu().ok()?);
        for (i, (title, checked)) in entries.iter().enumerate() {
            // `&` would mark an access key.
            let label = wide(&crate::power::menu_text(title));
            let flags = if *checked { MF_STRING | MF_CHECKED } else { MF_STRING };
            if let Err(e) = AppendMenuW(menu.0, flags, i + 1, PCWSTR(label.as_ptr())) {
                tracing::warn!("cannot create the window menu: {e}");
                return None;
            }
        }
        menu
    };
    track(&menu, owner, anchor, open_upwards)
}

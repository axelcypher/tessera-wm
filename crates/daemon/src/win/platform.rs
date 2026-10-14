//! The Windows implementation of [`Platform`]: the effect executor.
//!
//! Runs on the manager thread. Every call that targets another application's window is either
//! asynchronous (`SetWindowPos` with `SWP_ASYNCWINDOWPOS`, `ShowWindowAsync`, `PostMessageW`)
//! or does not involve the target's message queue, so a hung application cannot block window
//! management.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use tessera_config::Hotkey;
use tessera_core::settings::{
    AnimationSettings, BorderImplementation, BorderSettings, HidingBehaviour, StackbarSettings,
};
use tessera_core::{BorderKind, Color, Effect, MonitorInfo, Point, Rect, WindowId, WindowInfo, WmSettings};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetShellWindow, GetWindowLongPtrW, GetWindowPlacement,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed, LWA_ALPHA, PostMessageW, SW_HIDE, SW_MAXIMIZE,
    SW_MINIMIZE, SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_NOZORDER, SetCursorPos, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPlacement, SetWindowPos, ShowWindowAsync, WINDOWPLACEMENT, WM_CLOSE, WPF_RESTORETOMAXIMIZED,
    WS_EX_LAYERED,
};

use super::info::{self, InfoCache, frame_rect, hwnd, window_rect};
use super::mover::{MoveCmd, Mover};
use super::ui::{UiCmd, UiHandle};
use crate::platform::{Companion, Platform, TrayStatus};

/// `DWMWA_COLOR_DEFAULT`: let the system draw its own border colour.
const DWM_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
/// Delay of the position fix-up after a move to another monitor.
const CROSS_MONITOR_FIXUP: Duration = Duration::from_millis(150);

/// Widths of the invisible resize borders around a window's visible frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Offsets {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Offsets {
    /// Derives the offsets from the window rectangle and the visible frame.
    #[must_use]
    pub fn measure(window: Rect, frame: Rect) -> Self {
        let clamp = |v: i32| v.clamp(0, 64);
        Self {
            left: clamp(frame.x - window.x),
            top: clamp(frame.y - window.y),
            right: clamp((window.x + window.width) - (frame.x + frame.width)),
            bottom: clamp((window.y + window.height) - (frame.y + frame.height)),
        }
    }

    /// The window rectangle that shows the visible frame `frame`.
    #[must_use]
    pub const fn expand(self, frame: Rect) -> Rect {
        Rect::new(
            frame.x - self.left,
            frame.y - self.top,
            frame.width + self.left + self.right,
            frame.height + self.top + self.bottom,
        )
    }
}

/// Moves a window without activating it or changing its z-order. Never blocks.
pub fn set_window_pos(h: HWND, r: Rect) {
    // SAFETY: SetWindowPos accepts any window handle; SWP_ASYNCWINDOWPOS posts the request to
    // the window's thread instead of waiting for it.
    unsafe {
        let _ = SetWindowPos(
            h,
            None,
            r.x,
            r.y,
            r.width.max(1),
            r.height.max(1),
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
        );
    }
}

fn show_async(h: HWND, cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
    // SAFETY: ShowWindowAsync accepts any window handle and does not wait for the target.
    unsafe {
        let _ = ShowWindowAsync(h, cmd);
    }
}

/// Shows a window without activating it, restoring it if it is minimized.
pub fn show_window(h: HWND) {
    // SAFETY: IsIconic only reads window state.
    let iconic = unsafe { IsIconic(h).as_bool() };
    show_async(h, if iconic { SW_SHOWNOACTIVATE } else { SW_SHOWNA });
}

/// The effect executor.
pub struct WinPlatform {
    start: Instant,
    info: InfoCache,
    ui: UiHandle,
    mover: Mover,
    hiding: HidingBehaviour,
    border: BorderSettings,
    animation: AnimationSettings,
    stackbar: StackbarSettings,
    /// Windows that only became layered because of Tessera's transparency.
    layered: HashSet<WindowId>,
    /// Last measured invisible borders (used while a window is hidden).
    offsets: HashMap<WindowId, Offsets>,
    /// Positions of minimized windows, applied when they are shown.
    deferred: HashMap<WindowId, Rect>,
    /// Hidden windows that must be restored (from minimized or maximized) when shown.
    deferred_restore: HashSet<WindowId>,
    /// Hidden windows whose native maximization must end when they are shown.
    deferred_unmaximize: HashSet<WindowId>,
    dwm_border_unsupported: bool,
}

impl std::fmt::Debug for WinPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinPlatform").field("hiding", &self.hiding).finish_non_exhaustive()
    }
}

impl WinPlatform {
    /// Creates the executor.
    pub fn new(ui: UiHandle, settings: &WmSettings) -> io::Result<Self> {
        Ok(Self {
            start: Instant::now(),
            info: InfoCache::new(),
            ui,
            mover: Mover::spawn()?,
            hiding: settings.general.window_hiding,
            border: settings.border.clone(),
            animation: settings.animation.clone(),
            stackbar: settings.stackbar.clone(),
            layered: HashSet::new(),
            offsets: HashMap::new(),
            deferred: HashMap::new(),
            deferred_restore: HashSet::new(),
            deferred_unmaximize: HashSet::new(),
            dwm_border_unsupported: false,
        })
    }

    fn measure_offsets(&mut self, w: WindowId, h: HWND) -> Offsets {
        // SAFETY: read-only state queries.
        let measurable = unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
        if measurable && let (Some(win), Some(frame)) = (window_rect(h), frame_rect(h)) {
            let o = Offsets::measure(win, frame);
            self.offsets.insert(w, o);
            return o;
        }
        self.offsets.get(&w).copied().unwrap_or_default()
    }

    fn position(&mut self, w: WindowId, rect: Rect, cross_monitor: bool, animate: bool) {
        let h = hwnd(w);
        // SAFETY: read-only state queries.
        let (exists, iconic, visible) =
            unsafe { (IsWindow(Some(h)).as_bool(), IsIconic(h).as_bool(), IsWindowVisible(h).as_bool()) };
        if !exists {
            return;
        }
        if iconic {
            // Moving a minimized window only moves its icon; apply when it is shown again.
            self.deferred.insert(w, rect);
            return;
        }
        self.deferred.remove(&w);
        let target = self.measure_offsets(w, h).expand(rect);
        let raw = h.0 as isize;
        if animate
            && self.animation.enabled
            && visible
            && !cross_monitor
            && let Some(from) = window_rect(h)
        {
            self.mover.send(MoveCmd::Animate {
                hwnd: raw,
                from,
                to: target,
                duration: Duration::from_millis(u64::from(self.animation.duration_ms)),
                easing: self.animation.easing,
                fps: self.animation.fps,
            });
            return;
        }
        if self.animation.enabled {
            self.mover.send(MoveCmd::Cancel(raw));
        }
        set_window_pos(h, target);
        if cross_monitor {
            // The first move changes the window's DPI; the application then resizes itself.
            // The second request (queued behind the DPI change) and the delayed fix-up restore
            // the exact frame.
            set_window_pos(h, target);
            self.mover.send(MoveCmd::Fixup { hwnd: raw, frame: rect, delay: CROSS_MONITOR_FIXUP });
        }
    }

    fn show(&mut self, w: WindowId) {
        let h = hwnd(w);
        let unmaximize = self.deferred_unmaximize.remove(&w);
        if self.deferred_restore.remove(&w) {
            show_async(h, SW_SHOWNOACTIVATE);
        } else {
            match self.hiding {
                // SW_SHOWNA keeps a window the user minimized minimized: only the user restores
                // what the user minimized.
                HidingBehaviour::Hide => show_async(h, SW_SHOWNA),
                // Tessera minimized the window to hide it: restore it.
                HidingBehaviour::Minimize => show_window(h),
            }
            if unmaximize {
                self.unmaximize(w);
            }
        }
        if let Some(rect) = self.deferred.remove(&w) {
            // Queued behind the show request, so the window is restored when it moves.
            let target = self.offsets.get(&w).copied().unwrap_or_default().expand(rect);
            set_window_pos(h, target);
        }
    }

    fn hide(&mut self, w: WindowId) {
        let h = hwnd(w);
        if self.animation.enabled {
            self.mover.send(MoveCmd::Cancel(h.0 as isize));
        }
        match self.hiding {
            HidingBehaviour::Hide => show_async(h, SW_HIDE),
            HidingBehaviour::Minimize => show_async(h, SW_SHOWMINNOACTIVE),
        }
    }

    fn unmaximize(&mut self, w: WindowId) {
        let h = hwnd(w);
        // SAFETY: read-only state queries; the placement structure is initialised with its size
        // and only modified fields are written back; IsHungAppWindow avoids blocking on
        // SetWindowPlacement (which sends messages) to a hung application.
        unsafe {
            if !IsWindowVisible(h).as_bool() {
                // Restoring would show the window; do it when it becomes visible.
                self.deferred_unmaximize.insert(w);
                return;
            }
            if IsIconic(h).as_bool() {
                // Minimized (by the user): stay minimized, but restore to the normal size later.
                if IsHungAppWindow(h).as_bool() {
                    return;
                }
                let mut placement =
                    WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                if GetWindowPlacement(h, &raw mut placement).is_ok() && placement.flags.contains(WPF_RESTORETOMAXIMIZED)
                {
                    placement.flags &= !WPF_RESTORETOMAXIMIZED;
                    placement.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
                    let _ = SetWindowPlacement(h, &raw const placement);
                }
                return;
            }
            if IsZoomed(h).as_bool() {
                show_async(h, SW_SHOWNOACTIVATE);
            }
        }
    }

    fn restore(&mut self, w: WindowId) {
        let h = hwnd(w);
        // SAFETY: read-only state query.
        if unsafe { IsWindowVisible(h).as_bool() } {
            show_async(h, SW_SHOWNOACTIVATE);
        } else {
            // Restoring would show the window; do it when it becomes visible.
            self.deferred_restore.insert(w);
        }
    }

    fn focus(&mut self, w: WindowId, move_cursor: bool) {
        let h = hwnd(w);
        // SAFETY: plain Win32 calls on a window handle; SendInput receives a valid INPUT array.
        unsafe {
            if !IsWindow(Some(h)).as_bool() {
                return;
            }
            // A show requested just before is asynchronous; give it a moment to complete.
            for _ in 0..25 {
                if IsWindowVisible(h).as_bool() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
                // The foreground lock only lets the process that received the last input event
                // change the foreground window: generate an (empty) input event first.
                let input = INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: 0,
                            dwFlags: MOUSEEVENTF_MOVE,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                SendInput(&[input], size_of::<INPUT>() as i32);
                if !SetForegroundWindow(h).as_bool() {
                    tracing::debug!(window = %w, "SetForegroundWindow was refused");
                }
            }
        }
        if move_cursor && let Some(r) = frame_rect(h) {
            cursor_into(r);
        }
    }

    fn set_alpha(&mut self, w: WindowId, alpha: Option<u8>) {
        let h = hwnd(w);
        // SAFETY: style changes and layered attributes on a window handle; IsHungAppWindow
        // avoids blocking on WM_STYLECHANGING sent to a hung application.
        unsafe {
            if !IsWindow(Some(h)).as_bool() || IsHungAppWindow(h).as_bool() {
                return;
            }
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let layered = ex as u32 & WS_EX_LAYERED.0 != 0;
            match alpha {
                Some(a) => {
                    if !layered {
                        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                        self.layered.insert(w);
                    } else if !self.layered.contains(&w) {
                        // The application uses layering itself (e.g. colour keys); leave it.
                        return;
                    }
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
                }
                None => {
                    if self.layered.remove(&w) {
                        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
                    }
                }
            }
        }
    }

    fn border_color(&self, kind: BorderKind) -> Color {
        let c = &self.border.colors;
        match kind {
            BorderKind::Single => c.single,
            BorderKind::Stack => c.stack,
            BorderKind::Monocle => c.monocle,
            BorderKind::Floating => c.floating,
            BorderKind::Unfocused => c.unfocused,
        }
    }

    fn set_border(&mut self, w: WindowId, kind: Option<BorderKind>) {
        match self.border.implementation {
            BorderImplementation::System => {
                if self.dwm_border_unsupported {
                    return;
                }
                let value = kind.map_or(DWM_COLOR_DEFAULT, |k| self.border_color(k).to_colorref());
                // SAFETY: DWMWA_BORDER_COLOR takes a COLORREF (u32) of the size passed.
                let result = unsafe {
                    DwmSetWindowAttribute(
                        hwnd(w),
                        DWMWA_BORDER_COLOR,
                        (&raw const value).cast(),
                        size_of::<u32>() as u32,
                    )
                };
                if let Err(e) = result
                    && e.code() == windows::Win32::Foundation::E_INVALIDARG
                {
                    // Windows 10 has no coloured system borders.
                    tracing::info!("coloured system borders need Windows 11; use border.implementation = \"overlay\"");
                    self.dwm_border_unsupported = true;
                }
            }
            BorderImplementation::Overlay => match kind {
                Some(k) if k != BorderKind::Unfocused => {
                    self.ui.send(UiCmd::BorderShow { window: w, color: self.border_color(k) });
                }
                _ => self.ui.send(UiCmd::BorderHide { window: w }),
            },
        }
    }
}

/// Moves the cursor to the centre of `r` unless it is already inside.
fn cursor_into(r: Rect) {
    let mut p = POINT::default();
    // SAFETY: valid output pointer; SetCursorPos takes plain coordinates.
    unsafe {
        if GetCursorPos(&raw mut p).is_ok() && r.contains(Point { x: p.x, y: p.y }) {
            return;
        }
        let _ = SetCursorPos(r.x + r.width / 2, r.y + r.height / 2);
    }
}

impl Platform for WinPlatform {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn window_info(&mut self, window: WindowId) -> Option<WindowInfo> {
        self.info.window_info(window)
    }

    fn is_window(&mut self, window: WindowId) -> bool {
        // SAFETY: IsWindow accepts any value.
        unsafe { IsWindow(Some(hwnd(window))).as_bool() }
    }

    fn is_maximized(&mut self, window: WindowId) -> bool {
        // SAFETY: IsZoomed accepts any value.
        unsafe { IsZoomed(hwnd(window)).as_bool() }
    }

    fn top_level_windows(&mut self) -> Vec<WindowId> {
        info::top_level_windows()
    }

    fn foreground_window(&mut self) -> Option<WindowId> {
        // SAFETY: no arguments.
        let h = unsafe { GetForegroundWindow() };
        (!h.is_invalid()).then(|| info::window_id(h))
    }

    fn monitors(&mut self) -> Vec<MonitorInfo> {
        tessera_common::display::monitors()
    }

    fn cursor_position(&mut self) -> Point {
        let mut p = POINT::default();
        // SAFETY: valid output pointer.
        unsafe {
            let _ = GetCursorPos(&raw mut p);
        }
        Point { x: p.x, y: p.y }
    }

    fn elevated(&self) -> bool {
        self.info.self_elevated()
    }

    fn configure(&mut self, settings: &WmSettings) {
        self.hiding = settings.general.window_hiding;
        self.animation = settings.animation.clone();
        if settings.border != self.border {
            self.border = settings.border.clone();
            self.dwm_border_unsupported = false;
            self.ui.send(UiCmd::BorderSettings(self.border.clone()));
        }
        if settings.stackbar != self.stackbar {
            self.stackbar = settings.stackbar.clone();
            self.ui.send(UiCmd::StackbarSettings(self.stackbar.clone()));
        }
    }

    fn apply(&mut self, effect: &Effect) {
        match *effect {
            Effect::Position { window, rect, cross_monitor, animate } => {
                self.position(window, rect, cross_monitor, animate);
            }
            Effect::Show(w) => self.show(w),
            Effect::Hide(w) => self.hide(w),
            Effect::Focus { window, move_cursor } => self.focus(window, move_cursor),
            Effect::FocusDesktop { monitor_rect, move_cursor } => {
                // SAFETY: GetShellWindow takes no arguments; SetForegroundWindow accepts any
                // window.
                unsafe {
                    let shell = GetShellWindow();
                    if !shell.is_invalid() {
                        let _ = SetForegroundWindow(shell);
                    }
                }
                if move_cursor {
                    cursor_into(monitor_rect);
                }
            }
            Effect::Minimize(w) => show_async(hwnd(w), SW_MINIMIZE),
            Effect::Maximize(w) => show_async(hwnd(w), SW_MAXIMIZE),
            Effect::Restore(w) => self.restore(w),
            Effect::Unmaximize(w) => self.unmaximize(w),
            Effect::Close(w) => {
                // SAFETY: PostMessageW does not wait for the target window.
                unsafe {
                    let _ = PostMessageW(Some(hwnd(w)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            Effect::SetAlpha { window, alpha } => self.set_alpha(window, alpha),
            Effect::SetBorder { window, kind } => self.set_border(window, kind),
            Effect::Stackbars(ref bars) => self.ui.send(UiCmd::Stackbars(bars.clone())),
            Effect::Recheck { .. } | Effect::Exec(_) | Effect::StateChanged(_) => {}
        }
    }

    fn set_hotkeys(&mut self, hotkeys: Vec<Hotkey>) {
        self.ui.send(UiCmd::SetHotkeys(hotkeys));
    }

    fn set_focus_follows_mouse(&mut self, enabled: bool) {
        self.ui.send(UiCmd::FocusFollowsMouse(enabled));
    }

    fn set_watched_processes(&mut self, pids: Vec<u32>) {
        self.ui.send(UiCmd::WatchProcesses(pids));
    }

    fn set_tray_status(&mut self, status: &TrayStatus) {
        self.ui.send(UiCmd::Tray(status.clone()));
    }

    fn notify(&mut self, title: &str, body: &str) {
        self.ui.send(UiCmd::Notify { title: title.to_owned(), body: body.to_owned() });
    }

    fn exec(&mut self, command_line: &str) -> io::Result<()> {
        tessera_common::process::exec(command_line)
    }

    fn open_path(&mut self, path: &Path) {
        if let Err(e) = std::process::Command::new("explorer.exe").arg(path).spawn() {
            tracing::warn!(path = %path.display(), error = %e, "cannot open path");
        }
    }

    fn spawn_companion(&mut self, name: &str, args: &[String]) -> io::Result<Box<dyn Companion>> {
        let path = tessera_common::process::companion_path(name);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let child = tessera_common::process::spawn_companion(&path, &args)?;
        Ok(Box::new(child))
    }

    fn quit(&mut self) {
        self.ui.send(UiCmd::Quit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_roundtrip() {
        let window = Rect::new(-7, 0, 974, 1047);
        let frame = Rect::new(0, 0, 960, 1040);
        let o = Offsets::measure(window, frame);
        assert_eq!(o, Offsets { left: 7, top: 0, right: 7, bottom: 7 });
        assert_eq!(o.expand(frame), window);
    }
}

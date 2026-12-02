//! The Windows implementation of [`Platform`]: the effect executor.
//!
//! Runs on the manager thread. Every call made here that targets another application's window is
//! either asynchronous (`SetWindowPos` with `SWP_ASYNCWINDOWPOS`, `ShowWindowAsync`,
//! `PostMessageW`) or does not involve the target's message queue (state queries, DWM attributes,
//! `SetForegroundWindow`). Calls that make Windows send messages to the target (extended style
//! and placement changes) run on the style worker (`super::worker`), so a hung application cannot
//! block window management.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_core::settings::{
    AnimationSettings, BorderImplementation, BorderSettings, HidingBehaviour, StackbarSettings,
};
use tessera_core::{BorderKind, Color, Effect, MonitorInfo, Point, Rect, WindowId, WindowInfo, WmSettings};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
use windows::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetCursorPos, GetForegroundWindow, GetShellWindow, GetWindowThreadProcessId, HWND_NOTOPMOST,
    HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE,
    SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetCursorPos, SetForegroundWindow, SetWindowPos, ShowWindowAsync,
    WM_CLOSE,
};

use super::info::{self, InfoCache, frame_rect, hwnd, window_rect};
use super::mover::{MoveCmd, Mover};
use super::ui::{UiCmd, UiHandle};
use super::worker::{StyleCmd, StyleWorker};
use crate::descriptions::Descriptions;
use crate::hotkeys::KeyBinding;
use crate::motion::{EarlierTargets, plan_position};
use crate::msg::Msg;
use crate::platform::{Companion, Platform, TrayStatus};

/// `DWMWA_COLOR_DEFAULT`: let the system draw its own border colour.
const DWM_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
/// How long a hotkey waits for the file description of the focused application (normally it
/// was read in the background when the application got the focus).
const DESCRIPTION_WAIT: Duration = Duration::from_millis(100);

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

/// Makes a window always on top or takes that away, without moving, showing or activating it.
/// Never blocks. Its owned windows (dialogs) follow it. Taking it away places the window above
/// the windows that are not always on top; it does nothing to a window that is not. A window of
/// an elevated process refuses the change while Tessera does not run elevated: its next report
/// still shows the old state.
fn set_topmost(h: HWND, topmost: bool) {
    let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: SetWindowPos accepts any window handle; SWP_ASYNCWINDOWPOS posts the request to
    // the window's thread instead of waiting for it.
    unsafe {
        if let Err(e) =
            SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
        {
            tracing::debug!(error = %e, topmost, "could not change the always-on-top state of a window");
        }
    }
}

fn show_async(h: HWND, cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
    // SAFETY: ShowWindowAsync accepts any window handle and does not wait for the target.
    unsafe {
        let _ = ShowWindowAsync(h, cmd);
    }
}

/// Whether a window is visible (minimized windows are).
fn is_visible(h: HWND) -> bool {
    // SAFETY: IsWindowVisible accepts any value.
    unsafe { IsWindowVisible(h).as_bool() }
}

/// Whether a window is minimized.
fn is_iconic(h: HWND) -> bool {
    // SAFETY: IsIconic accepts any value.
    unsafe { IsIconic(h).as_bool() }
}

/// Whether a window is maximized.
fn is_zoomed(h: HWND) -> bool {
    // SAFETY: IsZoomed accepts any value.
    unsafe { IsZoomed(h).as_bool() }
}

/// Whether a minimized window returns to the maximized state when it is restored (its
/// placement says so). Reads the placement without sending the window a message.
fn restores_maximized(h: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED};
    let mut placement =
        WINDOWPLACEMENT { length: u32::try_from(size_of::<WINDOWPLACEMENT>()).unwrap_or(0), ..Default::default() };
    // SAFETY: the structure is initialised with its size; a stale handle fails the call.
    let read = unsafe { GetWindowPlacement(h, &raw mut placement) }.is_ok();
    // Unknown: taken as maximized (one request too many does no harm).
    !read || placement.flags.contains(WPF_RESTORETOMAXIMIZED)
}

/// Shows a window Tessera hid, without activating it, the way it was hidden. A window hidden
/// with `SW_HIDE` is shown with `SW_SHOWNA`, which keeps a window the user minimized minimized
/// (only the user restores what the user minimized). A window Tessera minimized to hide it is
/// restored, even if it is not minimized yet: the minimize request may still be queued for the
/// window's thread (`IsIconic` is false until it ran), and `SW_SHOWNA` would then leave the
/// window minimized for good. Minimizing never makes a window invisible: an invisible window was
/// hidden by its application since (closed to the tray) and stays hidden.
pub fn undo_hide(h: HWND, how: HidingBehaviour) {
    undo_hide_of(h, how, is_visible(h));
}

/// [`undo_hide`] of a window that is visible, or becomes visible through requests that are
/// already queued (`shown`). Returns whether a request was posted.
fn undo_hide_of(h: HWND, how: HidingBehaviour, shown: bool) -> bool {
    match how {
        HidingBehaviour::Hide => show_async(h, SW_SHOWNA),
        HidingBehaviour::Minimize if shown => show_async(h, SW_SHOWNOACTIVATE),
        HidingBehaviour::Minimize => return false,
    }
    true
}

/// The effect executor.
pub struct WinPlatform {
    start: Instant,
    info: InfoCache,
    ui: UiHandle,
    msg_tx: Sender<Msg>,
    mover: Mover,
    hiding: HidingBehaviour,
    border: BorderSettings,
    animation: AnimationSettings,
    stackbar: StackbarSettings,
    /// Thread for calls that send messages to the target window.
    style: StyleWorker,
    /// Last measured invisible borders (used while a window cannot be measured).
    offsets: HashMap<WindowId, Offsets>,
    /// The visible frame each window was last asked to take (the cursor follows the focus to
    /// where the window is going, not where it was).
    targets: HashMap<WindowId, Rect>,
    /// The frames each window was asked to take before its target (see [`EarlierTargets`]).
    earlier_targets: HashMap<WindowId, EarlierTargets>,
    /// Windows this executor hid, with the hiding behaviour used (it can change at runtime).
    hidden: HashMap<WindowId, HidingBehaviour>,
    /// Positions of minimized windows, applied when they are shown (frame, moved to another
    /// monitor).
    deferred: HashMap<WindowId, (Rect, bool)>,
    /// Hidden windows that must be restored (from minimized or maximized) when shown.
    deferred_restore: HashSet<WindowId>,
    /// Hidden windows whose native maximization must end when they are shown.
    deferred_unmaximize: HashSet<WindowId>,
    /// Windows hidden with `SW_HIDE` that this executor asked to show again (see
    /// [`Self::shown`]).
    unhiding: HashSet<WindowId>,
    /// Minimized windows this executor asked to restore (`SW_SHOWNOACTIVATE`); the request may
    /// still be queued, so a position is applied at once (queued behind it) instead of being
    /// deferred to a show that already happened.
    restoring: HashSet<WindowId>,
    /// Windows this executor asked to minimize for the user (`Effect::Minimize`) that have not
    /// been restored since: the request may still be queued, so the window may look restored
    /// although it is about to be minimized (see [`Self::unmaximize_now`]).
    minimizing: HashSet<WindowId>,
    /// Windows whose maximization must end when they are restored: it was to end while a
    /// minimize was still queued (see [`Self::unmaximize_now`]).
    unmaximize_restored: HashSet<WindowId>,
    /// The window whose last show or hide is not echoed (see `Platform::unechoed`).
    unechoed: Option<WindowId>,
    /// Windows the style worker was asked to change (it only needs to forget those).
    styled: HashSet<WindowId>,
    dwm_border_unsupported: bool,
    /// File descriptions of executables (application specific hotkeys).
    descriptions: Descriptions,
}

impl std::fmt::Debug for WinPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinPlatform").field("hiding", &self.hiding).finish_non_exhaustive()
    }
}

impl WinPlatform {
    /// Creates the executor.
    pub fn new(ui: UiHandle, msg_tx: Sender<Msg>, settings: &WmSettings) -> io::Result<Self> {
        Ok(Self {
            start: Instant::now(),
            info: InfoCache::new(),
            ui,
            msg_tx: msg_tx.clone(),
            mover: Mover::spawn()?,
            hiding: settings.general.window_hiding,
            border: settings.border.clone(),
            animation: settings.animation.clone(),
            stackbar: settings.stackbar.clone(),
            style: StyleWorker::spawn(msg_tx.clone())?,
            offsets: HashMap::new(),
            targets: HashMap::new(),
            earlier_targets: HashMap::new(),
            hidden: HashMap::new(),
            deferred: HashMap::new(),
            deferred_restore: HashSet::new(),
            deferred_unmaximize: HashSet::new(),
            unhiding: HashSet::new(),
            restoring: HashSet::new(),
            minimizing: HashSet::new(),
            unmaximize_restored: HashSet::new(),
            unechoed: None,
            styled: HashSet::new(),
            dwm_border_unsupported: false,
            descriptions: Descriptions::spawn(info::file_description),
        })
    }

    /// Whether a frameless window covers its monitor because Tessera put it there (a monocle
    /// tile without gaps on a monitor with an auto-hiding taskbar): that is not fullscreen.
    fn placed_over_monitor(&self, w: WindowId) -> bool {
        self.targets.get(&w).is_some_and(|t| frame_rect(hwnd(w)) == Some(*t))
    }

    /// The invisible borders of a window. Returns `None` if they cannot be measured now (hidden,
    /// minimized or still maximized windows report different borders) and none are known.
    fn measure_offsets(&mut self, w: WindowId, h: HWND) -> Option<Offsets> {
        // SAFETY: read-only state queries.
        let measurable = unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && !IsZoomed(h).as_bool() };
        if measurable && let (Some(win), Some(frame)) = (window_rect(h), frame_rect(h)) {
            let o = Offsets::measure(win, frame);
            self.offsets.insert(w, o);
            return Some(o);
        }
        self.offsets.get(&w).copied()
    }

    fn position(&mut self, w: WindowId, rect: Rect, cross_monitor: bool, animate: bool) {
        let h = hwnd(w);
        // SAFETY: read-only state queries.
        let (exists, iconic, visible) =
            unsafe { (IsWindow(Some(h)).as_bool(), IsIconic(h).as_bool(), IsWindowVisible(h).as_bool()) };
        if !exists {
            return;
        }
        if let Some(old) = self.targets.insert(w, rect)
            && old != rect
        {
            let now = self.now_ms();
            self.earlier_targets.entry(w).or_default().replaced(old, now);
        }
        // Moving a minimized window only moves its icon: the position is applied when the window
        // is shown again. That includes a window this executor is minimizing (the request may
        // still be queued, the move would run after it), but not one it is restoring (the move
        // runs after the restore).
        let minimized = if self.hidden.get(&w) == Some(&HidingBehaviour::Minimize) {
            true
        } else if iconic {
            !self.restoring.contains(&w)
        } else {
            self.restoring.remove(&w);
            false
        };
        if minimized {
            let cross = cross_monitor || self.deferred.get(&w).is_some_and(|(_, c)| *c);
            self.deferred.insert(w, (rect, cross));
            return;
        }
        self.deferred.remove(&w);
        let measured = self.measure_offsets(w, h);
        let target = measured.unwrap_or_default().expand(rect);
        let animation = (animate && self.animation.enabled && visible)
            .then(|| window_rect(h))
            .flatten()
            .map(|from| (from, &self.animation));
        // Every position request supersedes what the mover still has planned for the window (a
        // fix-up of an earlier frame would move it back over its neighbour).
        let plan = plan_position(h.0 as isize, rect, target, measured.is_some(), cross_monitor, animation);
        self.mover.send(plan.mover);
        for _ in 0..plan.moves {
            set_window_pos(h, target);
        }
    }

    /// Whether a window is visible, or becomes visible once its thread processed a show request
    /// of this executor that may still be queued: a window hidden with `SW_HIDE` looks
    /// invisible until then, and must not be taken for one its application hid. (Whether the
    /// request ran cannot be observed: the window may also look visible because the `SW_HIDE`
    /// before it has not run yet. An invisible window that is minimized was minimized by
    /// Tessera after the show ran and hidden by its application since: windows hidden with
    /// `SW_HIDE` are not minimized.)
    fn shown(&self, w: WindowId) -> bool {
        let h = hwnd(w);
        is_visible(h) || (self.unhiding.contains(&w) && !is_iconic(h))
    }

    fn show(&mut self, w: WindowId) {
        let h = hwnd(w);
        let shown = self.shown(w);
        // Shown the way it was hidden: the hiding behaviour may have changed since.
        let hidden_by = self.hidden.remove(&w);
        // Hidden with `SW_HIDE` (by this executor, or by a previous instance if invisible).
        let unhide = hidden_by == Some(HidingBehaviour::Hide) || (hidden_by.is_none() && !is_visible(h));
        let unmaximize = self.deferred_unmaximize.remove(&w);
        // Showing a window hidden with `SW_HIDE` (`SW_SHOWNA`) does not undo a minimize for the
        // user that may still be queued (`minimizing` stays); a restore does.
        let posted = if self.deferred_restore.remove(&w) {
            show_async(h, SW_SHOWNOACTIVATE);
            self.restoring.insert(w);
            self.minimizing.remove(&w);
            if unmaximize {
                // Queued behind the restore, which may return the window to the maximized state.
                self.unmaximize_now(w, h, true);
            }
            true
        } else {
            let posted = match hidden_by {
                Some(how) => {
                    let posted = undo_hide_of(h, how, shown);
                    if posted && how == HidingBehaviour::Minimize {
                        self.restoring.insert(w);
                        self.minimizing.remove(&w);
                    }
                    posted
                }
                // Not hidden by Tessera (windows a previous instance hid are adopted with how they
                // were hidden): shown without changing its minimized state, a window the user
                // minimized stays minimized.
                None => {
                    show_async(h, SW_SHOWNA);
                    true
                }
            };
            if unmaximize {
                if posted {
                    // Queued behind the show request: the window is visible when it runs. A
                    // window Tessera minimized is restored by that request, maybe to the
                    // maximized state.
                    self.unmaximize_now(w, h, hidden_by == Some(HidingBehaviour::Minimize));
                } else {
                    self.deferred_unmaximize.insert(w);
                }
            }
            posted
        };
        if posted && unhide {
            self.unhiding.insert(w);
        }
        // Tessera minimized it, its application hid it since: nothing was sent, nothing echoes.
        self.unechoed = (!posted && hidden_by == Some(HidingBehaviour::Minimize)).then_some(w);
        if let Some((rect, cross_monitor)) = self.deferred.remove(&w) {
            // Queued behind the show request, so the window is restored when it moves. A DPI
            // change or unknown borders are corrected once the window is visible.
            let known = self.offsets.get(&w).copied();
            let target = known.unwrap_or_default().expand(rect);
            let plan = plan_position(h.0 as isize, rect, target, known.is_some(), cross_monitor, None);
            self.mover.send(plan.mover);
            for _ in 0..plan.moves {
                set_window_pos(h, target);
            }
        }
    }

    fn hide(&mut self, w: WindowId) {
        let h = hwnd(w);
        self.hidden.insert(w, self.hiding);
        // Minimized already and not being restored by this executor: minimizing it again is not
        // reported (Tessera's minimize ran before, or the user minimized it).
        self.unechoed =
            (self.hiding == HidingBehaviour::Minimize && is_iconic(h) && !self.restoring.contains(&w)).then_some(w);
        self.restoring.remove(&w);
        let shown = self.shown(w);
        self.mover.send(MoveCmd::Cancel(h.0 as isize));
        match self.hiding {
            HidingBehaviour::Hide => {
                self.unhiding.remove(&w);
                show_async(h, SW_HIDE);
            }
            // Minimizing an invisible window would show it (as a taskbar button): its application
            // hid it a moment ago (the notification is still on its way). Nothing to hide. (A
            // window Tessera showed a moment ago is minimized: the show request runs first.)
            HidingBehaviour::Minimize if !shown => {}
            HidingBehaviour::Minimize => show_async(h, SW_SHOWMINNOACTIVE),
        }
    }

    fn unmaximize(&mut self, w: WindowId) {
        let h = hwnd(w);
        if self.hidden.get(&w) == Some(&HidingBehaviour::Minimize) && is_iconic(h) {
            // Minimized by Tessera: its placement is changed now, which does not show it, so it
            // comes back in its normal state (shown by Tessera, or restored by the user). Still
            // marked: if the style worker has not changed the placement by then (the
            // application does not respond), the show ends the maximization (`unmaximize_now`).
            self.restore_to_normal(w, h);
            self.deferred_unmaximize.insert(w);
        } else if self.hidden.contains_key(&w) || !is_visible(h) {
            // Restoring would show the window; do it when it becomes visible.
            self.deferred_unmaximize.insert(w);
        } else {
            self.unmaximize_now(w, h, false);
        }
    }

    /// Drops what is remembered about hiding and placing a window (`release_window`,
    /// `release_hidden`).
    fn release_placement(&mut self, window: WindowId) {
        self.hidden.remove(&window);
        self.deferred.remove(&window);
        self.deferred_restore.remove(&window);
        self.deferred_unmaximize.remove(&window);
        self.unhiding.remove(&window);
        self.restoring.remove(&window);
        // Every window the mover may know was positioned (and has a target). The target stays
        // known as an earlier one for a moment: the notifications of moves Tessera asked for may
        // still be on their way when the window is managed again (after an internal error).
        if let Some(old) = self.targets.remove(&window) {
            let now = self.now_ms();
            self.earlier_targets.entry(window).or_default().replaced(old, now);
            self.mover.send(MoveCmd::Cancel(hwnd(window).0 as isize));
        }
    }

    /// A minimized window stays minimized but returns to its normal state when it is restored
    /// (the style worker changes its placement).
    fn restore_to_normal(&mut self, w: WindowId, h: HWND) {
        self.styled.insert(w);
        self.style.send(StyleCmd::RestoreToNormal { hwnd: h.0 as isize });
    }

    /// Ends the maximization of a visible window. `restoring`: a request that restores the
    /// window from the minimized state was posted just before (it has not run yet, so the window
    /// still looks minimized, and it may return the window to the maximized state).
    fn unmaximize_now(&mut self, w: WindowId, h: HWND, restoring: bool) {
        let iconic = is_iconic(h);
        if iconic && !restoring {
            // Minimized (by the user): stay minimized, but restore to the normal size later.
            self.restore_to_normal(w, h);
        } else if !restoring && self.minimizing.contains(&w) {
            // A minimize this executor posted for the user may still be queued: a restore now
            // would run after it and undo the user's minimize. The placement is changed once the
            // window is minimized (if the style worker comes too early, nothing changes), and
            // the maximization ends at the latest when the window is restored.
            self.restore_to_normal(w, h);
            self.unmaximize_restored.insert(w);
        } else if (iconic && restores_maximized(h)) || is_zoomed(h) {
            // Maximized, or being restored to the maximized state (the placement was not changed
            // before, or not yet: a change on the style worker now could come after that restore
            // and leave the window maximized): this request, queued behind the restore, ends the
            // maximization. A window restored to its normal state needs nothing.
            show_async(h, SW_SHOWNOACTIVATE);
            // The window returns to the frame it had before it was maximized, not to the one
            // Tessera asked for meanwhile (a move of a maximized window only changes the
            // maximized frame): ask again, queued behind the restore.
            if let Some(rect) = self.targets.get(&w).copied() {
                let known = self.offsets.get(&w).copied();
                let target = known.unwrap_or_default().expand(rect);
                let plan = plan_position(h.0 as isize, rect, target, known.is_some(), false, None);
                self.mover.send(plan.mover);
                for _ in 0..plan.moves {
                    set_window_pos(h, target);
                }
            }
        }
    }

    fn restore(&mut self, w: WindowId) {
        let h = hwnd(w);
        // SAFETY: read-only state query.
        if self.hidden.contains_key(&w) || !unsafe { IsWindowVisible(h).as_bool() } {
            // Restoring would show the window; do it when it becomes visible.
            self.deferred_restore.insert(w);
        } else {
            show_async(h, SW_SHOWNOACTIVATE);
            self.restoring.insert(w);
            self.minimizing.remove(&w);
            if self.deferred_unmaximize.remove(&w) {
                // Deferred while the window was invisible; it is shown now.
                self.unmaximize_now(w, h, true);
            }
        }
    }

    fn focus(&mut self, w: WindowId, move_cursor: bool) {
        let h = hwnd(w);
        // SAFETY: IsWindow accepts any value.
        if !unsafe { IsWindow(Some(h)).as_bool() } {
            return;
        }
        // A show requested just before is still queued for the window's thread; the activation
        // is queued behind it, so there is no need to wait.
        force_foreground(h);
        if move_cursor && let Some(r) = self.targets.get(&w).copied().or_else(|| frame_rect(h)) {
            cursor_into(r);
        }
    }

    fn set_alpha(&mut self, w: WindowId, alpha: Option<u8>) {
        self.styled.insert(w);
        self.style.send(StyleCmd::Alpha { hwnd: hwnd(w).0 as isize, alpha });
    }

    fn border_color(&self, kind: BorderKind) -> Color {
        let c = &self.border.colors;
        match kind {
            BorderKind::Single => c.single,
            BorderKind::Stack => c.stack,
            BorderKind::Monocle => c.monocle,
            BorderKind::Floating => c.floating,
            BorderKind::Unfocused => c.unfocused,
            BorderKind::Front => c.front,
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
                Some(k) if !matches!(k, BorderKind::Unfocused | BorderKind::Front) => {
                    self.ui.send(UiCmd::BorderShow { window: w, color: self.border_color(k) });
                }
                _ => self.ui.send(UiCmd::BorderHide { window: w }),
            },
        }
    }
}

/// Brings a window to the foreground despite the foreground lock: only the process that received
/// the last input event may change the foreground window, so an (empty) input event is generated
/// first when the plain request is refused.
fn force_foreground(h: HWND) {
    // SAFETY: plain Win32 calls on a window handle; SendInput receives a valid INPUT array.
    unsafe {
        if SetForegroundWindow(h).as_bool() && GetForegroundWindow() == h {
            return;
        }
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 },
            },
        };
        SendInput(&[input], size_of::<INPUT>() as i32);
        if !SetForegroundWindow(h).as_bool() {
            tracing::debug!(window = ?h.0, "SetForegroundWindow was refused");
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

/// Sends [`Msg::CompanionExited`] when the process ends (the manager does not poll).
fn watch_exit(pid: u32, tx: Sender<Msg>) {
    // SAFETY: opens a handle that only allows waiting. The caller holds the process's own
    // handle, so the id cannot have been reused yet.
    let handle = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(h) => h.0 as isize,
        Err(e) => {
            tracing::warn!(pid, error = %e, "cannot watch the companion; relying on the periodic check");
            return;
        }
    };
    let spawned =
        std::thread::Builder::new().name("tessera-companion-wait".into()).stack_size(64 * 1024).spawn(move || {
            let h = HANDLE(handle as *mut core::ffi::c_void);
            // SAFETY: the handle was opened above and is closed exactly once, here.
            unsafe {
                WaitForSingleObject(h, INFINITE);
                let _ = CloseHandle(h);
            }
            let _ = tx.send(Msg::CompanionExited);
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot watch the companion; relying on the periodic check");
        // SAFETY: the handle was not moved to a thread.
        unsafe {
            let _ = CloseHandle(HANDLE(handle as *mut core::ffi::c_void));
        }
    }
}

impl Platform for WinPlatform {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn window_info(&mut self, window: WindowId) -> Option<WindowInfo> {
        let mut info = self.info.window_info(window)?;
        if info.flags.fullscreen && self.placed_over_monitor(window) {
            info.flags.fullscreen = false;
        }
        Some(info)
    }

    fn is_fullscreen(&mut self, window: WindowId) -> bool {
        info::is_fullscreen(hwnd(window)) && !self.placed_over_monitor(window)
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

    fn file_description(&mut self, exe_path: &str) -> Option<String> {
        self.descriptions.get(exe_path, DESCRIPTION_WAIT)
    }

    fn prefetch_file_description(&mut self, exe_path: &str) {
        self.descriptions.prefetch(exe_path);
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
                // SAFETY: GetShellWindow takes no arguments.
                let shell = unsafe { GetShellWindow() };
                if !shell.is_invalid() {
                    force_foreground(shell);
                }
                if move_cursor {
                    cursor_into(monitor_rect);
                }
            }
            // Both would show an invisible window: its application hid it after the user's
            // request was issued (the notification is still on its way).
            Effect::Minimize(w) if is_visible(hwnd(w)) => {
                show_async(hwnd(w), SW_MINIMIZE);
                self.minimizing.insert(w);
            }
            Effect::Maximize(w) if is_visible(hwnd(w)) => {
                show_async(hwnd(w), SW_MAXIMIZE);
                self.minimizing.remove(&w);
            }
            Effect::Minimize(_) | Effect::Maximize(_) => {}
            Effect::Restore(w) => self.restore(w),
            Effect::Unmaximize(w) => self.unmaximize(w),
            Effect::Close(w) => {
                // SAFETY: PostMessageW does not wait for the target window.
                unsafe {
                    let _ = PostMessageW(Some(hwnd(w)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            Effect::SetAlpha { window, alpha } => self.set_alpha(window, alpha),
            Effect::SetTitlebar { window, visible } => {
                self.styled.insert(window);
                self.style.send(StyleCmd::Titlebar { hwnd: hwnd(window).0 as isize, visible });
            }
            Effect::SetTopmost { window, topmost } => set_topmost(hwnd(window), topmost),
            Effect::SetBorder { window, kind } => self.set_border(window, kind),
            Effect::Stackbars(ref bars) => self.ui.send(UiCmd::Stackbars(bars.clone())),
            Effect::Recheck { .. } | Effect::Exec(_) | Effect::StateChanged(_) => {}
        }
    }

    fn set_hotkeys(&mut self, hotkeys: Vec<KeyBinding>) {
        self.ui.send(UiCmd::SetHotkeys(hotkeys));
    }

    fn pass_through(&mut self, key: tessera_config::Hotkey) {
        self.ui.send(UiCmd::PassThrough(key));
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

    fn notify_update(&mut self, title: &str, body: &str) {
        self.ui.send(UiCmd::NotifyUpdate { title: title.to_owned(), body: body.to_owned() });
    }

    fn exec(&mut self, command_line: &str) -> io::Result<()> {
        // An elevated daemon starts programs with the user's normal rights: the command comes
        // from a file any unelevated process of the user can change.
        if self.info.self_elevated() {
            return tessera_common::process::unelevated::exec(command_line);
        }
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
        // The bar runs commands from the user's configuration: like `exec`, an elevated daemon
        // starts its companions with the user's normal rights.
        let child = if self.info.self_elevated() {
            Spawned::Unelevated(tessera_common::process::unelevated::spawn_companion(&path, &args)?)
        } else {
            Spawned::Direct(tessera_common::process::spawn_companion(&path, &args)?)
        };
        let process = CompanionProcess { child, fx: name == "tessera-fx" };
        watch_exit(process.id(), self.msg_tx.clone());
        Ok(Box::new(process))
    }

    fn reset_alpha(&mut self, window: WindowId) {
        self.styled.insert(window);
        self.style.send(StyleCmd::ResetAlpha { hwnd: hwnd(window).0 as isize });
    }

    fn restore_titlebar(&mut self, window: WindowId) {
        self.styled.insert(window);
        self.style.send(StyleCmd::RestoreTitlebar { hwnd: hwnd(window).0 as isize });
    }

    fn flush_styles(&mut self, timeout: Duration) -> Option<Vec<WindowId>> {
        self.style.flush(timeout).map(|raw| super::worker::window_ids(&raw))
    }

    fn confirms_titlebars(&self) -> bool {
        true
    }

    fn set_desktop_icons(&mut self, look: crate::desktop_icons::Look) {
        self.style.send(StyleCmd::DesktopIcons { visible: look.visible, alpha: look.alpha });
    }

    fn reset_desktop_icons(&mut self, changes: tessera_common::desktop::IconChanges) {
        self.style.send(StyleCmd::ResetDesktopIcons { layered: changes.layered, hidden: changes.hidden });
    }

    fn desktop_icons_changed(&self) -> tessera_common::desktop::IconChanges {
        self.style.icons_changed()
    }

    fn desktop_icons_look(&mut self) -> Option<crate::desktop_icons::Look> {
        self.style.icons_look()
    }

    fn set_desktop_tracking(&mut self, enabled: bool) {
        self.ui.send(UiCmd::DesktopTracking(enabled));
    }

    fn adopt_hidden(&mut self, window: WindowId, how: HidingBehaviour) {
        self.hidden.insert(window, how);
    }

    fn quit(&mut self) {
        self.ui.send(UiCmd::Quit);
    }

    fn forget_window(&mut self, window: WindowId) {
        self.release_window(window);
        self.earlier_targets.remove(&window);
        self.offsets.remove(&window);
        if self.styled.remove(&window) {
            self.style.send(StyleCmd::Forget(hwnd(window).0 as isize));
        }
    }

    fn unechoed(&mut self, window: WindowId) -> bool {
        let unechoed = self.unechoed == Some(window);
        if unechoed {
            self.unechoed = None;
        }
        unechoed
    }

    fn release_window(&mut self, window: WindowId) {
        self.release_placement(window);
        // No longer managed: `window_restored` is not called for it any more, so a minimize for
        // the user it remembers could outlive the window's restore (P3v10-N2).
        self.minimizing.remove(&window);
        self.unmaximize_restored.remove(&window);
    }

    fn release_hidden(&mut self, window: WindowId) {
        let h = hwnd(window);
        if self.deferred_unmaximize.remove(&window) && is_visible(h) {
            // Shown without a show of Tessera's (the user restored it, its application showed
            // it): the maximization the core asked to end while it was hidden ends now. Released
            // because of a minimize for the user that may still be queued, it ends without
            // undoing that minimize (`unmaximize_now`). The window stays managed: what is known
            // about that minimize stays too.
            self.unmaximize_now(window, h, false);
        }
        self.release_placement(window);
    }

    fn window_restored(&mut self, window: WindowId) {
        let h = hwnd(window);
        self.minimizing.remove(&window);
        if self.unmaximize_restored.remove(&window) && !is_iconic(h) && is_zoomed(h) {
            // Restored to the maximized state that was to end while a minimize was queued.
            self.unmaximize_now(window, h, false);
            return;
        }
        if is_iconic(h) || is_zoomed(h) {
            // Minimized again meanwhile, or restored to the maximized state (not positioned).
            return;
        }
        self.restoring.remove(&window);
        // A position requested while it was minimized, or one that a minimize still queued
        // when it was requested swallowed: the window returns to its own normal frame.
        let wanted = self.deferred.remove(&window).or_else(|| self.targets.get(&window).map(|r| (*r, false)));
        if let Some((rect, cross_monitor)) = wanted {
            let measured = self.measure_offsets(window, h);
            let target = measured.unwrap_or_default().expand(rect);
            let plan = plan_position(h.0 as isize, rect, target, measured.is_some(), cross_monitor, None);
            self.mover.send(plan.mover);
            for _ in 0..plan.moves {
                set_window_pos(h, target);
            }
        }
    }

    fn moved_by_user(&mut self, window: WindowId) {
        // Where the user puts the window is where it is; a pending fix-up must not move it back.
        self.targets.remove(&window);
        self.earlier_targets.remove(&window);
        self.mover.send(MoveCmd::Cancel(hwnd(window).0 as isize));
    }

    fn moved_elsewhere(&mut self, window: WindowId) {
        let Some(target) = self.targets.get(&window).copied() else { return };
        let h = hwnd(window);
        if is_iconic(h) || is_zoomed(h) {
            // Not a frame of its own (minimized, or maximized: its normal frame is kept).
            return;
        }
        let Some(frame) = frame_rect(h) else { return };
        if frame == target {
            // Tessera's latest move has run: earlier frames are no longer on their way.
            self.earlier_targets.remove(&window);
        } else if !self.earlier_targets.get(&window).is_some_and(|e| e.reports_own(frame, self.now_ms())) {
            self.targets.remove(&window);
            self.earlier_targets.remove(&window);
        }
    }
}

/// How a companion was started.
enum Spawned {
    /// With the daemon's rights.
    Direct(std::process::Child),
    /// As a child of the user's shell, with the user's normal rights (the daemon runs elevated).
    Unelevated(tessera_common::process::unelevated::ShellChild),
}

/// A companion process. `tessera-fx` can be asked to exit through its control window, so a
/// restart lets it switch the LEDs off, end its sessions and repaint the desktop.
struct CompanionProcess {
    child: Spawned,
    fx: bool,
}

impl Companion for CompanionProcess {
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        match &mut self.child {
            Spawned::Direct(child) => Companion::try_wait(child),
            Spawned::Unelevated(child) => child.try_wait(),
        }
    }

    fn kill(&mut self) {
        match &mut self.child {
            Spawned::Direct(child) => Companion::kill(child),
            Spawned::Unelevated(child) => child.kill(),
        }
    }

    fn id(&self) -> u32 {
        match &self.child {
            Spawned::Direct(child) => child.id(),
            Spawned::Unelevated(child) => child.id(),
        }
    }

    fn request_close(&mut self) -> bool {
        if !self.fx {
            return false;
        }
        let pid = self.id();
        let mut asked = false;
        let mut after = None;
        // SAFETY: plain lookups of top-level windows of the class; each found handle is only
        // used for queries and a posted message, which fail harmlessly for a stale handle.
        while let Ok(window) = unsafe { FindWindowExW(None, after, windows::core::w!("TesseraFxControl"), None) } {
            let mut owner = 0u32;
            // SAFETY: as above; `owner` outlives the call.
            unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
            if owner == pid {
                // SAFETY: as above.
                asked |= unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok();
            }
            after = Some(window);
        }
        asked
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

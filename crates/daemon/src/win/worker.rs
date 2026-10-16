//! The style worker: window changes that make Windows *send* messages to the target window.
//!
//! Changing a window's extended style (`SetWindowLongPtrW(GWL_EXSTYLE)`) or its placement
//! (`SetWindowPlacement`) sends `WM_STYLECHANGING`/`WM_WINDOWPOSCHANGING` synchronously to the
//! window's thread. A hung application would block the caller until it responds, so these calls
//! never run on the manager thread: they are queued to this worker. Before such a change the
//! worker checks that the window responds (`SendMessageTimeoutW` with `WM_NULL`); the commands for
//! a window that does not wait and are retried every second, the commands for other windows go
//! ahead ([`StyleQueue`]). A hung window therefore delays neither window management nor the
//! changes of other windows. When Tessera stops, [`StyleWorker::flush`] waits (bounded) until
//! everything queued has run and reports the windows that still wait.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_common::desktop::IconChanges;
use tessera_core::WindowId;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowPlacement, IsIconic, IsWindow,
    IsZoomed, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT,
    SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SendMessageTimeoutW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos,
    ShowWindowAsync, WINDOWPLACEMENT, WM_NULL, WPF_RESTORETOMAXIMIZED, WS_CAPTION, WS_EX_LAYERED,
};

use super::icons::{ICONS_KEY, IconView, Published as IconsPublished};
use crate::desktop_icons::Look;
use crate::msg::Msg;
use crate::style_queue::StyleQueue;

/// How long the worker waits for a window to answer before it leaves the window's commands
/// waiting. Windows that Windows already considers hung (no response for 5 s) fail at once.
const PING_TIMEOUT_MS: u32 = 200;
/// Interval in which waiting commands are retried.
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// Requests for the style worker. Windows are identified by their raw handle value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleCmd {
    /// Set (or clear with `None`) the opacity of a window.
    Alpha {
        /// Window handle.
        hwnd: isize,
        /// Opacity, `None` for fully opaque.
        alpha: Option<u8>,
    },
    /// Remove transparency a previous (crashed) instance set on the window.
    ResetAlpha {
        /// Window handle.
        hwnd: isize,
    },
    /// Remove (`visible: false`) or restore the title bar (`WS_CAPTION`) of a window.
    Titlebar {
        /// Window handle.
        hwnd: isize,
        /// Whether the title bar is shown.
        visible: bool,
    },
    /// Give back the title bar a previous (crashed) instance removed.
    RestoreTitlebar {
        /// Window handle.
        hwnd: isize,
    },
    /// Make a minimized window restore to its normal (not maximized) size.
    RestoreToNormal {
        /// Window handle.
        hwnd: isize,
    },
    /// Restore a minimized window without activating it (`SW_SHOWNOACTIVATE`), in order with the
    /// commands for it before (a [`StyleCmd::RestoreToNormal`]).
    ShowNoActivate {
        /// Window handle.
        hwnd: isize,
    },
    /// End the maximization of a window shown meanwhile, in order with the commands for it
    /// before (a [`StyleCmd::RestoreToNormal`] that came too late leaves it as it is).
    EndMaximization {
        /// Window handle.
        hwnd: isize,
    },
    /// The window was destroyed: forget it.
    Forget(isize),
    /// Give the desktop icon view a look (see [`crate::desktop_icons`]).
    DesktopIcons {
        /// The view is shown.
        visible: bool,
        /// Its opacity.
        alpha: u8,
    },
    /// Undo what a previous instance changed on the desktop icon view.
    ResetDesktopIcons {
        /// It made the view layered.
        layered: bool,
        /// It hid the view.
        hidden: bool,
    },
}

impl StyleCmd {
    const fn hwnd(self) -> isize {
        match self {
            Self::Alpha { hwnd, .. }
            | Self::ResetAlpha { hwnd }
            | Self::Titlebar { hwnd, .. }
            | Self::RestoreTitlebar { hwnd }
            | Self::RestoreToNormal { hwnd }
            | Self::ShowNoActivate { hwnd }
            | Self::EndMaximization { hwnd }
            | Self::Forget(hwnd) => hwnd,
            // One key for the icon view, whatever its handle is now (Explorer restarts).
            Self::DesktopIcons { .. } | Self::ResetDesktopIcons { .. } => ICONS_KEY,
        }
    }
}

enum Job {
    Cmd(StyleCmd),
    /// Run everything queued (until `deadline`) and answer with the windows whose commands still
    /// wait.
    Flush {
        deadline: Instant,
        done: Sender<Vec<isize>>,
    },
}

/// Handle to the style worker.
#[derive(Debug, Clone)]
pub struct StyleWorker {
    tx: Sender<Job>,
    /// Tessera's changes to the desktop icon view in place (see `icons::changes`).
    icons_changed: Arc<IconsPublished>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cmd(c) => c.fmt(f),
            Self::Flush { .. } => f.write_str("Flush"),
        }
    }
}

impl StyleWorker {
    /// Starts the worker thread. Restored title bars are confirmed to the manager with
    /// [`Msg::TitlebarRestored`].
    pub fn spawn(msg_tx: Sender<Msg>) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let icons_changed = Arc::new(IconsPublished::default());
        let changed = Arc::clone(&icons_changed);
        std::thread::Builder::new().name("tessera-style".into()).spawn(move || run(&rx, &msg_tx, changed))?;
        Ok(Self { tx, icons_changed })
    }

    /// Tessera's changes to the desktop icons still in place (after [`Self::flush`]: what
    /// Explorer did not let the worker undo).
    #[must_use]
    pub fn icons_changed(&self) -> IconChanges {
        super::icons::changes(&self.icons_changed)
    }

    /// What the icon view the worker knows looks like now (`None`: another view, a new one the
    /// worker has not seen yet, or none). Only reads the window.
    #[must_use]
    pub fn icons_look(&self) -> Option<Look> {
        super::icons::current_look(&self.icons_changed)
    }

    /// Queues a request (ignored if the thread is gone).
    pub fn send(&self, cmd: StyleCmd) {
        let _ = self.tx.send(Job::Cmd(cmd));
    }

    /// Waits at most `timeout` until everything queued so far has run. Returns the windows whose
    /// commands still wait because they do not respond, or `None` if the worker did not answer
    /// in time (a window stopped responding in the middle of a change) or is gone.
    pub fn flush(&self, timeout: Duration) -> Option<Vec<isize>> {
        let (done, rx) = crossbeam_channel::bounded(1);
        // The worker stops retrying a little early, so that its answer arrives in time.
        let deadline = Instant::now() + timeout.saturating_sub(Duration::from_millis(u64::from(PING_TIMEOUT_MS)));
        self.tx.send(Job::Flush { deadline, done }).ok()?;
        rx.recv_timeout(timeout).ok()
    }
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

/// Whether the window's thread answers a message in time (or the window is gone: commands for
/// it complete at once).
fn responsive(h: HWND) -> bool {
    // SAFETY: IsWindow accepts any value; SendMessageTimeoutW with WM_NULL has no effect on the
    // target and returns after the timeout at the latest (at once for a hung window).
    unsafe {
        !IsWindow(Some(h)).as_bool()
            || SendMessageTimeoutW(
                h,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                PING_TIMEOUT_MS,
                None,
            )
            .0 != 0
    }
}

struct Worker<'a> {
    /// Windows that only became layered because of Tessera. The style is set once and kept: a
    /// layered window at full opacity looks and behaves like a normal one, and every further
    /// style change would send messages (and repaint) again.
    layered: HashSet<isize>,
    /// Windows whose title bar Tessera removed (only those get it back).
    captionless: HashSet<isize>,
    /// The desktop icon view.
    icons: IconView,
    msg_tx: &'a Sender<Msg>,
}

impl Worker<'_> {
    /// Executes a command. Returns `false` (without changing anything) if the window has to be
    /// changed but does not respond.
    fn execute(&mut self, cmd: StyleCmd) -> bool {
        match cmd {
            StyleCmd::Alpha { hwnd: raw, alpha } => set_alpha(&mut self.layered, raw, alpha),
            StyleCmd::ResetAlpha { hwnd: raw } => {
                reset_alpha(&mut self.layered, raw);
                true
            }
            StyleCmd::Titlebar { hwnd: raw, visible: false } => match set_caption(raw, false) {
                Some(changed) => {
                    if changed {
                        self.captionless.insert(raw);
                    }
                    true
                }
                None => false,
            },
            StyleCmd::Titlebar { hwnd: raw, visible: true } => {
                if self.captionless.contains(&raw) && set_caption(raw, true).is_none() {
                    return false;
                }
                self.captionless.remove(&raw);
                self.confirm_titlebar(raw);
                true
            }
            StyleCmd::RestoreTitlebar { hwnd: raw } => {
                if set_caption(raw, true).is_none() {
                    return false;
                }
                self.captionless.remove(&raw);
                self.confirm_titlebar(raw);
                true
            }
            StyleCmd::RestoreToNormal { hwnd: raw } => restore_to_normal(raw),
            StyleCmd::ShowNoActivate { hwnd: raw } => {
                // SAFETY: posted; any handle is accepted.
                unsafe {
                    let _ = ShowWindowAsync(hwnd(raw), SW_SHOWNOACTIVATE);
                }
                true
            }
            StyleCmd::EndMaximization { hwnd: raw } => {
                let h = hwnd(raw);
                // SAFETY: state queries accept any handle; the restore is posted.
                unsafe {
                    if IsZoomed(h).as_bool() && !IsIconic(h).as_bool() {
                        let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                    }
                }
                true
            }
            StyleCmd::DesktopIcons { visible, alpha } => {
                self.icons.apply(Look { visible, alpha }, PING_TIMEOUT_MS, self.msg_tx)
            }
            StyleCmd::ResetDesktopIcons { layered, hidden } => {
                self.icons.reset(IconChanges { layered, hidden }, PING_TIMEOUT_MS)
            }
            StyleCmd::Forget(raw) => {
                self.layered.remove(&raw);
                self.captionless.remove(&raw);
                true
            }
        }
    }

    fn confirm_titlebar(&self, raw: isize) {
        let _ = self.msg_tx.send(Msg::TitlebarRestored(super::info::window_id(hwnd(raw))));
    }
}

fn run(rx: &Receiver<Job>, msg_tx: &Sender<Msg>, icons_changed: Arc<IconsPublished>) {
    let mut worker =
        Worker { layered: HashSet::new(), captionless: HashSet::new(), icons: IconView::new(icons_changed), msg_tx };
    let mut queue: StyleQueue<isize, StyleCmd> = StyleQueue::default();
    loop {
        let job = if queue.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(RETRY_INTERVAL)
        };
        match job {
            Ok(Job::Cmd(StyleCmd::Forget(raw))) => {
                queue.forget(raw);
                worker.execute(StyleCmd::Forget(raw));
            }
            // While Explorer does not respond, only the latest look of the icons waits (a fade
            // would queue ten per step otherwise).
            Ok(Job::Cmd(cmd @ StyleCmd::DesktopIcons { .. })) => {
                queue.submit_latest(
                    ICONS_KEY,
                    cmd,
                    |c| matches!(c, StyleCmd::DesktopIcons { .. }),
                    |c| worker.execute(*c),
                );
            }
            Ok(Job::Cmd(cmd)) => queue.submit(cmd.hwnd(), cmd, |c| worker.execute(*c)),
            Ok(Job::Flush { deadline, done }) => {
                queue.retry(|_, c| worker.execute(*c), || Instant::now() < deadline);
                if queue.waiting().any(|k| k == ICONS_KEY) {
                    // Changes of the icon view still wait (Explorer does not respond, maybe with
                    // the undoing of a previous instance's changes): any of them may be left.
                    worker.icons.pending();
                }
                // The icon view is not a window of the answer (see `StyleWorker::icons_changed`).
                let _ = done.send(queue.waiting().filter(|k| *k != ICONS_KEY).collect());
            }
            Err(RecvTimeoutError::Timeout) => queue.retry(|_, c| worker.execute(*c), || true),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Returns `false` if the window has to be made layered but does not respond.
fn set_alpha(layered: &mut HashSet<isize>, raw: isize, alpha: Option<u8>) -> bool {
    let h = hwnd(raw);
    // SAFETY: plain style queries and changes on a window handle (which may be stale; the calls
    // then fail harmlessly). SetWindowLongPtrW may block on a window that stops responding right
    // after the check: that is why this runs on its own thread.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            layered.remove(&raw);
            return true;
        }
        match alpha {
            Some(a) => {
                if !layered.contains(&raw) {
                    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                    if ex as u32 & WS_EX_LAYERED.0 != 0 {
                        // The application uses layering itself (e.g. colour keys); leave it.
                        return true;
                    }
                    if !responsive(h) {
                        return false;
                    }
                    SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                    layered.insert(raw);
                }
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
            }
            None => {
                if layered.contains(&raw) {
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                }
            }
        }
    }
    true
}

/// Makes a window that a crashed instance layered opaque again and adopts it (so that later
/// opacity changes apply). Windows that use colour keys or per-pixel alpha
/// (`UpdateLayeredWindow`, where the attributes cannot be read) are left alone.
fn reset_alpha(layered: &mut HashSet<isize>, raw: isize) {
    let h = hwnd(raw);
    // SAFETY: style and attribute queries with valid out pointers; the window may be stale, the
    // calls then fail harmlessly.
    unsafe {
        if !IsWindow(Some(h)).as_bool() || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0 {
            return;
        }
        let mut alpha = 255u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if GetLayeredWindowAttributes(h, None, Some(&raw mut alpha), Some(&raw mut flags)).is_err()
            || !flags.contains(LWA_ALPHA)
            || flags.contains(LWA_COLORKEY)
        {
            return;
        }
        if alpha < 255 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        }
        layered.insert(raw);
    }
}

/// Adds or removes `WS_CAPTION` and lets the window recalculate its frame (the outer size stays
/// the same; the client area grows or shrinks). Returns whether the style was changed, `None` if
/// the window does not respond (nothing changed).
fn set_caption(raw: isize, visible: bool) -> Option<bool> {
    let h = hwnd(raw);
    // SAFETY: style query and change on a window handle that may be stale (the calls then fail
    // harmlessly); SetWindowPos with SWP_FRAMECHANGED sends WM_NCCALCSIZE, which is why this
    // runs on the worker thread.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return Some(false);
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        let has = style as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        if has == visible {
            return Some(false);
        }
        if !responsive(h) {
            return None;
        }
        let caption = WS_CAPTION.0 as isize;
        let new = if visible { style | caption } else { style & !caption };
        SetWindowLongPtrW(h, GWL_STYLE, new);
        let _ = SetWindowPos(
            h,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        );
        Some(true)
    }
}

/// Returns `false` if the window has to be changed but does not respond.
fn restore_to_normal(raw: isize) -> bool {
    let h = hwnd(raw);
    // SAFETY: the placement structure is initialised with its size; only the flags and the show
    // command are changed before it is written back.
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsIconic(h).as_bool() {
            return true;
        }
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(h, &raw mut placement).is_ok() && placement.flags.contains(WPF_RESTORETOMAXIMIZED) {
            if !responsive(h) {
                return false;
            }
            // While the window answered, its thread may have run a restore posted before (Tessera
            // showed the window): writing the placement with `SW_SHOWMINNOACTIVE` now would
            // minimize it again. Read its state again: restored meanwhile, it is left shown, and
            // if the restore brought it back maximized, the maximization is ended like
            // `WinPlatform::unmaximize_now` does.
            if !IsIconic(h).as_bool() {
                if IsZoomed(h).as_bool() {
                    let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                }
                return true;
            }
            if GetWindowPlacement(h, &raw mut placement).is_err() {
                return true;
            }
            placement.flags &= !WPF_RESTORETOMAXIMIZED;
            placement.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
            let _ = SetWindowPlacement(h, &raw const placement);
        }
    }
    true
}

/// The windows of a [`StyleWorker::flush`] answer.
#[must_use]
pub fn window_ids(raw: &[isize]) -> Vec<WindowId> {
    raw.iter().map(|r| super::info::window_id(hwnd(*r))).collect()
}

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
use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow};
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
    /// Windows that are layered only because Tessera made them translucent. The style is
    /// removed again as soon as the window is opaque: a layered window does not behave like a
    /// normal one at full opacity. Programs that draw with OpenGL, Vulkan or DirectX (the
    /// settings app, games, many editors) present their frames through the layered window's
    /// redirection surface then, and their window flickers with every frame.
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
            StyleCmd::ResetAlpha { hwnd: raw } => reset_alpha(&mut self.layered, raw),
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
                    return make_opaque(layered, raw);
                }
            }
        }
    }
    true
}

/// Alpha of a window that should be opaque but does not answer yet: looks opaque, and its value
/// below 255 still marks it as made translucent by Tessera (see [`make_opaque`]).
const OPAQUE_WAITING: u8 = 254;

/// Makes a window that Tessera made layered opaque and removes the layered style again (Windows'
/// own advice for a layered window that is opaque again), once the window answers. Returns
/// `false` if it does not: it gets [`OPAQUE_WAITING`] at once (an attribute change, no message)
/// and the command waits. Never full opacity while still layered: if Tessera stops before the
/// window answers, the next start must still tell it from a window that uses layering itself, and
/// only an alpha below 255 does ([`reset_alpha`]).
fn make_opaque(layered: &mut HashSet<isize>, raw: isize) -> bool {
    let h = hwnd(raw);
    if !responsive(h) {
        // SAFETY: attribute change on a window handle that may be stale (fails harmlessly then);
        // sends the window no message.
        let _ = unsafe { SetLayeredWindowAttributes(h, COLORREF(0), OPAQUE_WAITING, LWA_ALPHA) };
        return false;
    }
    // SAFETY: style changes on a window handle that may be stale (the calls then fail
    // harmlessly). SetWindowLongPtrW sends WM_STYLECHANGING/WM_STYLECHANGED and could block on a
    // window that stops responding right after the check: that is why this runs on the worker
    // thread. RedrawWindow only invalidates (no RDW_UPDATENOW/RDW_ERASENOW).
    unsafe {
        layered.remove(&raw);
        if !IsWindow(Some(h)).as_bool() {
            return true;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if ex as u32 & WS_EX_LAYERED.0 != 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
            // Without the layered window's surface the window paints itself anew.
            let _ = RedrawWindow(Some(h), None, None, RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
    }
    true
}

/// Gives a window a crashed instance made translucent its normal look back: opaque and no longer
/// layered (see [`make_opaque`]). Only a window still translucent (alpha below 255) counts as
/// Tessera's: a layered window at full opacity may as well use layering itself, and windows with
/// colour keys or per-pixel alpha (`UpdateLayeredWindow`, where the attributes cannot be read)
/// are left alone. Returns `false` if the window does not respond (it is adopted and the command
/// is retried).
fn reset_alpha(layered: &mut HashSet<isize>, raw: isize) -> bool {
    let h = hwnd(raw);
    if !layered.contains(&raw) {
        // SAFETY: style and attribute queries with valid out pointers; the window may be stale,
        // the calls then fail harmlessly.
        unsafe {
            if !IsWindow(Some(h)).as_bool() || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0 {
                return true;
            }
            let mut alpha = 255u8;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            if GetLayeredWindowAttributes(h, None, Some(&raw mut alpha), Some(&raw mut flags)).is_err()
                || !flags.contains(LWA_ALPHA)
                || flags.contains(LWA_COLORKEY)
                || alpha == 255
            {
                return true;
            }
        }
        layered.insert(raw);
    }
    make_opaque(layered, raw)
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    use super::*;

    unsafe extern "system" fn proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: the default handling of a test window's messages.
        unsafe { DefWindowProcW(window, msg, wparam, lparam) }
    }

    /// A hidden top level window of the test thread: the worker's messages to it (the ping, the
    /// style change) run at once, without a message loop.
    struct TestWindow(HWND);

    impl TestWindow {
        fn new(ex: WINDOW_EX_STYLE) -> Self {
            // SAFETY: registration (repeated registrations fail harmlessly) and creation of a
            // window of our own with static strings; it is destroyed on drop.
            unsafe {
                let instance = GetModuleHandleW(None).unwrap();
                let class = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: instance.into(),
                    lpszClassName: w!("TesseraStyleWorkerTest"),
                    ..Default::default()
                };
                RegisterClassW(&raw const class);
                let h = CreateWindowExW(
                    ex,
                    w!("TesseraStyleWorkerTest"),
                    w!("style worker test"),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    200,
                    100,
                    None,
                    None,
                    Some(instance.into()),
                    None,
                )
                .unwrap();
                Self(h)
            }
        }

        /// A window that uses layering itself: layered with `alpha` (and a colour key).
        fn self_layered(alpha: u8, colour_key: bool) -> Self {
            let w = Self::new(WS_EX_LAYERED);
            let flags = if colour_key { LWA_ALPHA | LWA_COLORKEY } else { LWA_ALPHA };
            // SAFETY: attributes of our own window.
            unsafe { SetLayeredWindowAttributes(w.0, COLORREF(0x00ff_00ff), alpha, flags) }.unwrap();
            w
        }

        /// Left translucent by a crashed instance: layered with `alpha`, unknown to the worker.
        fn left_translucent(alpha: u8) -> Self {
            let w = Self::new(WINDOW_EX_STYLE(0));
            // SAFETY: style and attributes of our own window.
            unsafe {
                let ex = GetWindowLongPtrW(w.0, GWL_EXSTYLE);
                SetWindowLongPtrW(w.0, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                SetLayeredWindowAttributes(w.0, COLORREF(0), alpha, LWA_ALPHA).unwrap();
            }
            w
        }

        fn raw(&self) -> isize {
            self.0.0 as isize
        }

        fn layered(&self) -> bool {
            // SAFETY: a style query on our own window.
            unsafe { GetWindowLongPtrW(self.0, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0 }
        }

        /// The layered alpha (`None` if the attributes cannot be read).
        fn alpha(&self) -> Option<u8> {
            let mut alpha = 0u8;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            // SAFETY: valid out pointers; our own window.
            unsafe { GetLayeredWindowAttributes(self.0, None, Some(&raw mut alpha), Some(&raw mut flags)) }
                .ok()
                .map(|()| alpha)
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: our own window, destroyed on the thread that created it.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    /// The flicker of OpenGL windows (the settings app) with `[transparency]`: a window is only
    /// layered while it is translucent. Focused again, it is opaque and no longer layered, and
    /// it becomes translucent again the next time.
    #[test]
    fn a_window_is_layered_only_while_translucent() {
        // The window tests change the process's USER object count, which leak tests count.
        let _gui = crate::win::gdi_test_lock();
        let w = TestWindow::new(WINDOW_EX_STYLE(0));
        let mut layered = HashSet::new();
        assert!(set_alpha(&mut layered, w.raw(), Some(110)));
        assert!(w.layered());
        assert_eq!(w.alpha(), Some(110));
        assert!(layered.contains(&w.raw()));

        assert!(set_alpha(&mut layered, w.raw(), None));
        assert!(!w.layered(), "opaque windows are not layered");
        assert!(!layered.contains(&w.raw()));
        // Nothing to undo for a window that is opaque already.
        assert!(set_alpha(&mut layered, w.raw(), None));
        assert!(!w.layered());

        assert!(set_alpha(&mut layered, w.raw(), Some(200)));
        assert!(w.layered());
        assert_eq!(w.alpha(), Some(200));
        assert!(set_alpha(&mut layered, w.raw(), Some(90)), "a new alpha needs no new style");
        assert_eq!(w.alpha(), Some(90));
        assert!(set_alpha(&mut layered, w.raw(), None));
        assert!(!w.layered());
    }

    /// Windows that use layering themselves are never changed: neither made translucent nor
    /// stripped of their layering when they are focused.
    #[test]
    fn windows_that_use_layering_themselves_are_left_alone() {
        // The window tests change the process's USER object count, which leak tests count.
        let _gui = crate::win::gdi_test_lock();
        let w = TestWindow::self_layered(255, false);
        let mut layered = HashSet::new();
        assert!(set_alpha(&mut layered, w.raw(), Some(110)));
        assert_eq!(w.alpha(), Some(255));
        assert!(set_alpha(&mut layered, w.raw(), None));
        assert!(w.layered());
        assert_eq!(w.alpha(), Some(255));
        assert!(layered.is_empty());
    }

    /// Crash recovery: a window left translucent gets its normal look back (opaque, not layered);
    /// a layered window at full opacity may use layering itself and is neither changed nor
    /// adopted, nor is one with a colour key.
    #[test]
    fn crash_recovery_unlayers_only_translucent_windows() {
        // The window tests change the process's USER object count, which leak tests count.
        let _gui = crate::win::gdi_test_lock();
        let mut layered = HashSet::new();
        let left = TestWindow::left_translucent(110);
        assert!(reset_alpha(&mut layered, left.raw()));
        assert!(!left.layered());
        assert!(layered.is_empty());

        let own = TestWindow::self_layered(255, false);
        assert!(reset_alpha(&mut layered, own.raw()));
        assert!(own.layered());
        assert!(layered.is_empty(), "not adopted: focusing it later must not remove its layering");
        assert!(set_alpha(&mut layered, own.raw(), None));
        assert!(own.layered());

        let keyed = TestWindow::self_layered(110, true);
        assert!(reset_alpha(&mut layered, keyed.raw()));
        assert!(keyed.layered());
        assert_eq!(keyed.alpha(), Some(110));

        let plain = TestWindow::new(WINDOW_EX_STYLE(0));
        assert!(reset_alpha(&mut layered, plain.raw()));
        assert!(!plain.layered());
        assert!(layered.is_empty());
    }

    /// P3v13-N1, P3v14-N1: a window that does not answer looks opaque at once but keeps an alpha
    /// below 255, also over a stop: the next start still knows it as Tessera's by that, and once
    /// it answers it is no longer layered.
    #[test]
    fn a_window_that_does_not_answer_is_unlayered_once_it_does() {
        use std::sync::mpsc::channel;
        use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

        /// Handles the messages of the thread's windows until `stop` says so.
        fn pump_until(stop: &std::sync::mpsc::Receiver<()>) {
            while stop.try_recv().is_err() {
                let mut msg = MSG::default();
                // SAFETY: the message loop of this thread's own window.
                unsafe {
                    while PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&raw const msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        let _gui = crate::win::gdi_test_lock();
        let (window_tx, window_rx) = channel();
        let (busy_tx, busy_rx) = channel::<()>();
        let (busy_ack_tx, busy_ack_rx) = channel::<()>();
        let (answer_tx, answer_rx) = channel::<()>();
        let (done_tx, done_rx) = channel::<()>();
        let owner = std::thread::spawn(move || {
            let w = TestWindow::new(WINDOW_EX_STYLE(0));
            window_tx.send(w.raw()).unwrap();
            pump_until(&busy_rx);
            // Busy: no messages until told to answer again.
            busy_ack_tx.send(()).unwrap();
            answer_rx.recv().unwrap();
            pump_until(&done_rx);
        });
        let raw = window_rx.recv().unwrap();
        let alpha = |raw: isize| {
            let mut a = 0u8;
            // SAFETY: attribute query with a valid out pointer.
            unsafe { GetLayeredWindowAttributes(hwnd(raw), None, Some(&raw mut a), None) }.ok().map(|()| a)
        };
        // SAFETY: style query.
        let layered_now =
            |raw: isize| unsafe { GetWindowLongPtrW(hwnd(raw), GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 != 0;

        let mut layered = HashSet::new();
        assert!(set_alpha(&mut layered, raw, Some(110)));
        busy_tx.send(()).unwrap();
        busy_ack_rx.recv().unwrap();
        // Focused while busy (and Tessera stops): opaque to the eye, still layered and marked.
        assert!(!set_alpha(&mut layered, raw, None));
        assert_eq!(alpha(raw), Some(OPAQUE_WAITING));
        assert!(layered_now(raw));
        // The next start: alpha below 255, so Tessera's; adopted while the window is still busy.
        let mut next = HashSet::new();
        assert!(!reset_alpha(&mut next, raw));
        assert!(next.contains(&raw));
        assert_eq!(alpha(raw), Some(OPAQUE_WAITING));
        // It answers again: the retry finishes the job.
        answer_tx.send(()).unwrap();
        assert!(reset_alpha(&mut next, raw));
        assert!(!layered_now(raw));
        assert!(next.is_empty());
        done_tx.send(()).unwrap();
        owner.join().unwrap();
    }

    /// Removing the layered style keeps every other extended style of the window (from review
    /// phase 3, attempt 13).
    #[test]
    fn unlayering_keeps_the_other_extended_styles() {
        use windows::Win32::UI::WindowsAndMessaging::{WS_EX_TOOLWINDOW, WS_EX_TOPMOST};
        let _gui = crate::win::gdi_test_lock();
        let w = TestWindow::new(WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
        // SAFETY: style query on our own window.
        let before = unsafe { GetWindowLongPtrW(w.0, GWL_EXSTYLE) };
        let mut layered = HashSet::new();
        for i in 0..20u8 {
            assert!(set_alpha(&mut layered, w.raw(), Some(100 + i)));
            assert!(set_alpha(&mut layered, w.raw(), None));
        }
        // SAFETY: style query on our own window.
        let after = unsafe { GetWindowLongPtrW(w.0, GWL_EXSTYLE) };
        assert_eq!(before, after);
        assert!(layered.is_empty());
    }

    /// A window a crashed instance left translucent that gets the focus before the reset ran:
    /// `Alpha(None)` alone leaves it (not adopted), the queued `ResetAlpha` finishes the job; in
    /// the other order it ends the same (from review phase 3, attempt 13).
    #[test]
    fn reset_and_focus_in_either_order() {
        let _gui = crate::win::gdi_test_lock();
        let a = TestWindow::left_translucent(110);
        let mut layered = HashSet::new();
        assert!(set_alpha(&mut layered, a.raw(), None));
        assert!(a.layered(), "unknown windows are not touched");
        assert!(reset_alpha(&mut layered, a.raw()));
        assert!(!a.layered());
        let b = TestWindow::left_translucent(110);
        assert!(reset_alpha(&mut layered, b.raw()));
        assert!(set_alpha(&mut layered, b.raw(), Some(90)));
        assert_eq!(b.alpha(), Some(90));
        assert!(set_alpha(&mut layered, b.raw(), None));
        assert!(!b.layered());
    }

    /// A window that is gone: nothing waits for it.
    #[test]
    fn a_destroyed_window_completes_at_once() {
        // The window tests change the process's USER object count, which leak tests count.
        let _gui = crate::win::gdi_test_lock();
        let mut layered = HashSet::new();
        let raw = {
            let w = TestWindow::new(WINDOW_EX_STYLE(0));
            assert!(set_alpha(&mut layered, w.raw(), Some(110)));
            w.raw()
        };
        assert!(set_alpha(&mut layered, raw, None));
        assert!(reset_alpha(&mut layered, raw));
        assert!(layered.is_empty());
    }
}

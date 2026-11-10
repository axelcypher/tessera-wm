//! The desktop icon view as changed by the style worker (the decisions are made by
//! [`crate::desktop_icons`]).
//!
//! Only window level calls on Explorer's `SysListView32`, from this process: `WS_EX_LAYERED` with
//! `SetLayeredWindowAttributes` for the opacity (layered child windows exist since Windows 8),
//! `ShowWindowAsync` to hide and show it. Nothing is loaded into Explorer. Style changes send
//! `WM_STYLECHANGING` to Explorer synchronously, so they are only made after Explorer answered
//! (the worker retries later otherwise); showing and hiding is posted.
//!
//! On the raised desktop (Windows 11 24H2 and later) the shell composes the icons on a layered
//! `SHELLDLL_DefView` whose surface carries the transparency between them. There the opacity is
//! that host's alpha (an attribute change, no style change, no message to Explorer): a layered
//! icon view inside it gets a surface of its own that is drawn opaque, and its transparent
//! background darkened the whole wallpaper (see [`desktop::layered_icon_host`]; checked on a
//! real desktop on 10 November 2026).
//!
//! Every look is compared with the window as it is now, not with what Tessera did last: Explorer
//! may reset its view (display and setting changes, `TaskbarCreated`). Reading styles and
//! attributes sends Explorer no message. A new view (Explorer restarted, or the view appeared
//! after it was missing) is not changed but reported ([`IconsReport::Found`]): it looks normal,
//! and the manager fades the current look in from there.
//!
//! If the opacity cannot be set (the style does not stick, the alpha cannot be read back as set,
//! or a view that was shown is no longer shown with a size once it became layered), the view is
//! made opaque again at once, the manager is told ([`IconsReport::OpacityUnsupported`]) and from
//! then on only shows and hides it. These checks read window attributes; whether the desktop
//! window manager draws the translucent view as intended is not something they can see (see
//! `docs/daemon.md`).

use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicU8, AtomicU32, Ordering};

use crossbeam_channel::Sender;
use tessera_common::desktop::{self, IconChanges, RestoreOutcome};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowThreadProcessId,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, SW_HIDE, SW_SHOWNA, SetLayeredWindowAttributes, SetWindowLongPtrW,
    ShowWindowAsync, WS_EX_LAYERED, WS_VISIBLE,
};

use crate::desktop_icons::{IconsReport, Look};
use crate::msg::Msg;

/// The key of the icon view in the style queue. Not a window handle: handles are never negative
/// (and the negative `HWND_*` values are markers, not windows).
pub(super) const ICONS_KEY: isize = isize::MIN;

const CHANGED_LAYERED: u8 = 1;
const CHANGED_HIDDEN: u8 = 2;

/// What the worker publishes about the icon view, for other threads.
#[derive(Debug, Default)]
pub(super) struct Published {
    /// Tessera's changes in place (`CHANGED_*` bits).
    changed: AtomicU8,
    /// The view the worker knows (raw handle, 0: none) and its process.
    view: AtomicIsize,
    pid: AtomicU32,
}

/// What Tessera's changes to the icon view still in place are, as published by the worker.
pub(super) fn changes(published: &Published) -> IconChanges {
    let bits = published.changed.load(Ordering::SeqCst);
    IconChanges { layered: bits & CHANGED_LAYERED != 0, hidden: bits & CHANGED_HIDDEN != 0 }
}

/// What Tessera did to the icon view.
#[derive(Debug)]
pub(super) struct IconView {
    /// The icon view (raw handle) and its process; the state below belongs to it.
    view: Option<(isize, u32)>,
    /// The view Tessera knew is gone, or was not found: the next one found is new.
    stale: bool,
    /// Tessera made it layered.
    layered: bool,
    /// Tessera lowered the alpha of its layered host (the raised desktop).
    host_alpha: bool,
    /// Tessera hid it.
    hidden: bool,
    /// A show was posted that Explorer may not have handled yet: a hide is posted after it even
    /// while the view does not have `WS_VISIBLE` yet.
    show_posted: bool,
    /// The opacity can be changed (until an attempt failed).
    opacity_ok: bool,
    /// Shared with the platform: Tessera's changes in place and the view.
    published: Arc<Published>,
}

/// The result of looking for the icon view.
enum Lookup {
    /// The view the state belongs to.
    Known(HWND),
    /// A new view (reported to the manager, not changed).
    New,
    /// No view (reported to the manager).
    Missing,
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn ex_style(h: HWND) -> u32 {
    // SAFETY: plain style query; a stale handle yields 0.
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

fn visible_now(h: HWND) -> bool {
    // SAFETY: plain style query.
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 }
}

/// The alpha value of a layered window, if it has one.
fn layered_alpha(h: HWND) -> Option<u8> {
    let mut alpha = 0u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
    // SAFETY: attribute query with valid out pointers; sends no message.
    let ok = unsafe { GetLayeredWindowAttributes(h, None, Some(&raw mut alpha), Some(&raw mut flags)) }.is_ok();
    (ok && flags.contains(LWA_ALPHA)).then_some(alpha)
}

fn process_id(h: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: valid out pointer; a stale handle leaves it 0.
    unsafe { GetWindowThreadProcessId(h, Some(&raw mut pid)) };
    pid
}

/// Whether the view is shown with a size (its client area is not empty).
fn shown_with_size(h: HWND) -> bool {
    let mut rect = RECT::default();
    // SAFETY: valid out pointer; reads the window's geometry without sending it a message.
    let sized = unsafe { GetClientRect(h, &raw mut rect) }.is_ok() && rect.right > rect.left && rect.bottom > rect.top;
    visible_now(h) && sized
}

/// What the icon view looks like now: only the view the worker knows (`published`), the one
/// whose state it holds; `None` for another view (a new one Explorer created, which the worker
/// has not seen or not given a look yet) or none. Only reads the window, so it may run on any thread.
pub(super) fn current_look(published: &Published) -> Option<Look> {
    let h = desktop::find_icon_view()?;
    let known = published.view.load(Ordering::SeqCst);
    if known == 0 || h.0 as isize != known || process_id(h) != published.pid.load(Ordering::SeqCst) {
        return None;
    }
    Some(Look { visible: visible_now(h), alpha: opacity(h) })
}

/// The opacity of the icons of view `h`: its layered host's alpha on the raised desktop,
/// otherwise its own.
fn opacity(h: HWND) -> u8 {
    match desktop::layered_icon_host(h) {
        Some(host) => desktop::constant_alpha(host).unwrap_or(255),
        None if ex_style(h) & WS_EX_LAYERED.0 != 0 => layered_alpha(h).unwrap_or(255),
        None => 255,
    }
}

impl IconView {
    pub(super) fn new(published: Arc<Published>) -> Self {
        Self {
            view: None,
            stale: false,
            layered: false,
            host_alpha: false,
            hidden: false,
            show_posted: false,
            opacity_ok: true,
            published,
        }
    }

    /// Gives the view a look. Returns `false` if Explorer does not respond (the command waits
    /// and is tried again; what was done so far is repeated harmlessly).
    pub(super) fn apply(&mut self, look: Look, timeout_ms: u32, tx: &Sender<Msg>) -> bool {
        let h = match self.window(tx) {
            Lookup::Known(h) => h,
            Lookup::New | Lookup::Missing => {
                // A new view is not published before it was given a look (the next one, sent
                // after the manager handled `Found`): until then a status reads nothing, so the
                // manager cannot take a view that Explorer created shown for one that the shell
                // showed after Tessera hid it.
                self.publish_view(false);
                return true;
            }
        };
        if self.layered && ex_style(h) & WS_EX_LAYERED.0 == 0 {
            // Explorer reset the style of its view: there is no layering of Tessera's left.
            self.layered = false;
        }
        let done = if look.visible {
            let alpha = if self.opacity_ok { look.alpha } else { 255 };
            // The opacity first: the view appears with it.
            let set = self.set_alpha(h, alpha, timeout_ms, tx);
            if set {
                self.show(h);
            }
            set
        } else {
            self.hide(h);
            true
        };
        self.publish();
        done
    }

    /// Undoes what a previous instance changed (`changes`, from the recovery list).
    pub(super) fn reset(&mut self, changes: IconChanges, timeout_ms: u32) -> bool {
        let outcome = desktop::restore_icon_view(timeout_ms, changes);
        if outcome == RestoreOutcome::NotResponding {
            return false;
        }
        // The view looks normal now: the next look is applied to it as it is.
        self.view = None;
        self.stale = false;
        self.layered = false;
        self.host_alpha = false;
        self.hidden = false;
        // A show the restore posted may not have been handled yet.
        self.show_posted = outcome == RestoreOutcome::Restored { shown: true };
        self.publish();
        true
    }

    /// Commands for the view still wait (Explorer does not respond): until one runs, any change
    /// may be in place (what the platform reports at a stop, so that the recovery list keeps it).
    pub(super) fn pending(&self) {
        self.published.changed.store(CHANGED_LAYERED | CHANGED_HIDDEN, Ordering::SeqCst);
    }

    fn publish(&self) {
        self.publish_view(true);
    }

    /// Publishes Tessera's changes and, with `view`, the view the state belongs to (otherwise
    /// none).
    fn publish_view(&self, view: bool) {
        let translucent = self.layered || self.host_alpha;
        let bits = if translucent { CHANGED_LAYERED } else { 0 } | if self.hidden { CHANGED_HIDDEN } else { 0 };
        self.published.changed.store(bits, Ordering::SeqCst);
        let (view, pid) = if view { self.view.unwrap_or((0, 0)) } else { (0, 0) };
        self.published.pid.store(pid, Ordering::SeqCst);
        self.published.view.store(view, Ordering::SeqCst);
    }

    /// The icon view the state belongs to; a new one (Explorer restarted, or found after it was
    /// missing) is reported and left as it is.
    fn window(&mut self, tx: &Sender<Msg>) -> Lookup {
        if let Some((raw, pid)) = self.view {
            let h = hwnd(raw);
            if desktop::is_icon_view(h) && process_id(h) == pid {
                return Lookup::Known(h);
            }
            self.view = None;
            self.stale = true;
        }
        if self.stale {
            // Nothing Tessera did is left on a view that is gone (nor on its host).
            self.layered = false;
            self.host_alpha = false;
            self.hidden = false;
            self.show_posted = false;
        }
        let Some(h) = desktop::find_icon_view() else {
            self.stale = true;
            let _ = tx.send(Msg::DesktopIcons(IconsReport::NotFound));
            return Lookup::Missing;
        };
        self.view = Some((h.0 as isize, process_id(h)));
        if std::mem::take(&mut self.stale) {
            let _ = tx.send(Msg::DesktopIcons(IconsReport::Found));
            return Lookup::New;
        }
        Lookup::Known(h)
    }

    /// Returns `false` if the style has to be changed but Explorer does not respond.
    fn set_alpha(&mut self, h: HWND, alpha: u8, timeout_ms: u32, tx: &Sender<Msg>) -> bool {
        if let Some(host) = desktop::layered_icon_host(h) {
            // A layering of the view's own from before goes first (the view is opaque at once).
            if self.layered && !self.unlayer(h, timeout_ms) {
                return false;
            }
            self.set_host_alpha(h, host, alpha, timeout_ms, tx);
            return true;
        }
        // The host is not layered (any more): an alpha of its went with its style.
        self.host_alpha = false;
        if alpha == 255 {
            return !self.layered || self.unlayer(h, timeout_ms);
        }
        let mut layered_now = false;
        let mut was_shown = false;
        if !self.layered {
            let ex = ex_style(h);
            if ex & WS_EX_LAYERED.0 != 0 {
                self.unsupported(h, timeout_ms, "the shell made the icon view layered itself".into(), tx);
                return true;
            }
            if !desktop::responds(h, timeout_ms) {
                return false;
            }
            was_shown = !self.hidden && shown_with_size(h);
            // SAFETY: style change of a window that just answered; sends WM_STYLECHANGING, which
            // is why this runs on the worker thread.
            unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize) };
            if ex_style(h) & WS_EX_LAYERED.0 == 0 {
                self.unsupported(h, timeout_ms, "Windows does not allow a layered icon view on this system".into(), tx);
                return true;
            }
            self.layered = true;
            layered_now = true;
        }
        // Compared with the window, not with the last value set (Explorer may have reset it).
        if !layered_now && layered_alpha(h) == Some(alpha) {
            return true;
        }
        // SAFETY: attribute change; sends no message to Explorer.
        let applied = match unsafe { SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA) } {
            Err(e) => Err(format!("SetLayeredWindowAttributes failed ({e})")),
            Ok(()) if layered_alpha(h) != Some(alpha) => Err("the opacity of the icon view did not apply".to_owned()),
            // More than the attributes: a view that was shown is still shown, with a size.
            Ok(()) if was_shown && !shown_with_size(h) => {
                Err("the icon view was no longer shown after it became translucent".to_owned())
            }
            Ok(()) => Ok(()),
        };
        if let Err(reason) = applied {
            self.unsupported(h, timeout_ms, reason, tx);
        }
        true
    }

    /// The raised desktop: the opacity is the alpha of the view's layered host `host` (an
    /// attribute change that sends Explorer no message; the style is the shell's). Compared with
    /// the window, not with the last value set (Explorer may have reset it). The shell keeps the
    /// host at full opacity, so a lower alpha is Tessera's, also one this instance lost track of
    /// (a new view in the same host) — the same rule as [`desktop::restore_icon_host`].
    fn set_host_alpha(&mut self, h: HWND, host: HWND, alpha: u8, timeout_ms: u32, tx: &Sender<Msg>) {
        let Some(current) = desktop::constant_alpha(host) else {
            // A colour key or per-pixel alpha: not a host Tessera can make translucent.
            if alpha < 255 {
                let reason = "the shell draws the desktop icons in a way Tessera cannot make translucent";
                self.unsupported(h, timeout_ms, reason.into(), tx);
            }
            return;
        };
        if current == alpha {
            self.host_alpha = alpha < 255;
            return;
        }
        // SAFETY: attribute change of the shell's layered window; sends it no message.
        let applied = match unsafe { SetLayeredWindowAttributes(host, COLORREF(0), alpha, LWA_ALPHA) } {
            Err(e) => Err(format!("SetLayeredWindowAttributes failed ({e})")),
            Ok(()) if desktop::constant_alpha(host) != Some(alpha) => {
                Err("the opacity of the desktop icons did not apply".to_owned())
            }
            Ok(()) => Ok(()),
        };
        match applied {
            Ok(()) => self.host_alpha = alpha < 255,
            Err(reason) => {
                // Whatever applied is undone with the rest.
                self.host_alpha = true;
                self.unsupported(h, timeout_ms, reason, tx);
            }
        }
    }

    /// Removes the layering Tessera added. Returns `false` if Explorer does not respond (the view
    /// is opaque already then).
    fn unlayer(&mut self, h: HWND, timeout_ms: u32) -> bool {
        if !desktop::remove_layering(h, timeout_ms) {
            return false;
        }
        self.layered = false;
        true
    }

    /// The opacity cannot be changed: the view is made opaque again, the manager is told, and
    /// from now on the view is only shown and hidden.
    fn unsupported(&mut self, h: HWND, timeout_ms: u32, reason: String, tx: &Sender<Msg>) {
        tracing::warn!(%reason, "cannot change the opacity of the desktop icons");
        self.opacity_ok = false;
        if std::mem::take(&mut self.host_alpha) {
            // Sends no message: opaque at once.
            let _ = desktop::restore_icon_host(h);
        }
        if self.layered && !self.unlayer(h, timeout_ms) {
            // Opaque, but still layered: removed when Explorer answers again (a later look, or
            // the stop).
            tracing::debug!("Explorer does not respond; the icon view stays layered (opaque) for now");
        }
        // Published before the report: the manager asks what is left to undo when it arrives.
        self.publish();
        let _ = tx.send(Msg::DesktopIcons(IconsReport::OpacityUnsupported(reason)));
    }

    /// Shows the view if Tessera hid it (not if the shell hides the icons on its own by now).
    fn show(&mut self, h: HWND) {
        if std::mem::take(&mut self.hidden) && !desktop::shell_hides_icons() {
            // SAFETY: posted: a busy Explorer cannot block the worker.
            unsafe {
                let _ = ShowWindowAsync(h, SW_SHOWNA);
            }
            self.show_posted = true;
        }
    }

    /// Hides the view if it is shown, or will be once Explorer handled a show posted before
    /// (posted messages are handled in order).
    fn hide(&mut self, h: HWND) {
        if visible_now(h) || std::mem::take(&mut self.show_posted) {
            // SAFETY: posted, see `show`.
            unsafe {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
            self.hidden = true;
            self.show_posted = false;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, LWA_COLORKEY, RegisterClassW, WINDOW_EX_STYLE, WNDCLASSW,
        WS_POPUP,
    };
    use windows::core::{PCWSTR, w};

    use super::*;
    use crate::desktop_icons::IconsReport;

    unsafe extern "system" fn proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: the default handling of a test window's messages.
        unsafe { DefWindowProcW(window, msg, wparam, lparam) }
    }

    /// A hidden window of the test thread of class `class` (registered here; the host class has
    /// the shell's name), destroyed on drop.
    struct TestWindow(HWND);

    impl TestWindow {
        /// With `parent`, a window owned by it: `GetParent` returns the owner as it returns the
        /// parent of a child window, and Windows makes child windows layered only for programs
        /// that declare Windows 8 in their manifest, which test programs do not.
        fn new(class: PCWSTR, ex: WINDOW_EX_STYLE, parent: Option<&Self>) -> Self {
            // SAFETY: registration (repeated registrations fail harmlessly) and creation of a
            // window of our own with static strings.
            unsafe {
                let instance = GetModuleHandleW(None).unwrap();
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: instance.into(),
                    lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassW(&raw const wc);
                let h = CreateWindowExW(
                    ex,
                    class,
                    w!("icons test"),
                    WS_POPUP,
                    0,
                    0,
                    300,
                    200,
                    parent.map(|p| p.0),
                    None,
                    Some(instance.into()),
                    None,
                )
                .unwrap();
                Self(h)
            }
        }

        /// A desktop like the raised one: a layered `SHELLDLL_DefView` (alpha `alpha`, with a
        /// colour key if asked) and an icon view inside it.
        fn desktop(alpha: u8, colour_key: bool) -> (Self, Self) {
            let host = Self::new(w!("SHELLDLL_DefView"), WS_EX_LAYERED, None);
            let flags = if colour_key { LWA_ALPHA | LWA_COLORKEY } else { LWA_ALPHA };
            // SAFETY: attributes of our own window.
            unsafe { SetLayeredWindowAttributes(host.0, COLORREF(0x00ff_00ff), alpha, flags) }.unwrap();
            let view = Self::new(w!("TesseraIconsTestView"), WINDOW_EX_STYLE(0), Some(&host));
            (host, view)
        }

        fn alpha(&self) -> Option<u8> {
            layered_alpha(self.0)
        }

        fn layered(&self) -> bool {
            ex_style(self.0) & WS_EX_LAYERED.0 != 0
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: our own window, destroyed on the thread that created it.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    fn icon_view() -> (IconView, Sender<Msg>, crossbeam_channel::Receiver<Msg>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        (IconView::new(Arc::new(Published::default())), tx, rx)
    }

    fn unsupported(rx: &crossbeam_channel::Receiver<Msg>) -> bool {
        rx.try_iter().any(|m| matches!(m, Msg::DesktopIcons(IconsReport::OpacityUnsupported(_))))
    }

    /// The raised desktop: the opacity is the alpha of the layered host, the view itself is not
    /// made layered (its own surface would darken the whole wallpaper); full opacity gives the
    /// host its alpha back, and the change is recorded for crash recovery meanwhile.
    #[test]
    fn on_a_layered_host_the_opacity_is_the_hosts() {
        let _gui = crate::win::gdi_test_lock();
        let (host, view) = TestWindow::desktop(255, false);
        assert_eq!(desktop::layered_icon_host(view.0), Some(host.0));
        let (mut icons, tx, rx) = icon_view();
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        assert_eq!(host.alpha(), Some(51));
        assert!(!view.layered(), "the view keeps the host's surface");
        assert_eq!(opacity(view.0), 51);
        icons.publish();
        assert_eq!(changes(&icons.published), IconChanges { layered: true, hidden: false });

        assert!(icons.set_alpha(view.0, 128, 200, &tx), "a fade step");
        assert_eq!(host.alpha(), Some(128));
        assert!(icons.set_alpha(view.0, 255, 200, &tx));
        assert_eq!(host.alpha(), Some(255));
        assert!(!view.layered());
        icons.publish();
        assert_eq!(changes(&icons.published), IconChanges::default());
        assert!(!unsupported(&rx));
    }

    /// P3v13-N6: a translucent host is Tessera's also when this instance lost track of it (a new
    /// view in the same host): full opacity gives the host its alpha back. A host with a colour
    /// key cannot carry the opacity (only showing and hiding is left, nothing changed).
    #[test]
    fn a_translucent_host_is_tesseras_and_a_keyed_one_is_left_alone() {
        let _gui = crate::win::gdi_test_lock();
        let (host, view) = TestWindow::desktop(255, false);
        let (mut icons, tx, rx) = icon_view();
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        let (mut fresh, fresh_tx, _fresh_rx) = icon_view();
        assert!(fresh.set_alpha(view.0, 255, 200, &fresh_tx));
        assert_eq!(host.alpha(), Some(255));

        let (keyed, keyed_view) = TestWindow::desktop(255, true);
        assert!(icons.set_alpha(keyed_view.0, 51, 200, &tx));
        assert_eq!(keyed.alpha(), Some(255));
        assert!(!keyed_view.layered());
        assert!(unsupported(&rx));
        assert!(!icons.opacity_ok);
    }

    /// Explorer resets the host's alpha (display change, `TaskbarCreated`): the look read back
    /// follows the window, the next look sets the alpha again, and full opacity then leaves
    /// nothing in the recovery list (from review phase 3, attempt 13).
    #[test]
    fn explorer_resetting_the_host_alpha() {
        let _gui = crate::win::gdi_test_lock();
        let (host, view) = TestWindow::desktop(255, false);
        let (mut icons, tx, rx) = icon_view();
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        // SAFETY: attributes of our own window (Explorer's reset).
        unsafe { SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_ALPHA) }.unwrap();
        assert_eq!(opacity(view.0), 255);
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        assert_eq!(host.alpha(), Some(51));
        // SAFETY: as above.
        unsafe { SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_ALPHA) }.unwrap();
        assert!(icons.set_alpha(view.0, 255, 200, &tx));
        icons.publish();
        assert_eq!(changes(&icons.published), IconChanges::default());
        assert!(!unsupported(&rx));
    }

    /// The desktop changes under a running instance (the host becomes layered): Tessera's own
    /// layering of the view is removed first and the opacity moves to the host; when the host is
    /// no longer layered, the view carries it again (from review phase 3, attempt 13).
    #[test]
    fn the_host_becomes_layered_and_plain_again() {
        let _gui = crate::win::gdi_test_lock();
        let host = TestWindow::new(w!("SHELLDLL_DefView"), WINDOW_EX_STYLE(0), None);
        let view = TestWindow::new(w!("TesseraIconsTestView"), WINDOW_EX_STYLE(0), Some(&host));
        let (mut icons, tx, rx) = icon_view();
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        assert!(view.layered());
        // SAFETY: style and attributes of our own window.
        unsafe {
            let ex = GetWindowLongPtrW(host.0, GWL_EXSTYLE);
            SetWindowLongPtrW(host.0, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
            SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_ALPHA).unwrap();
        }
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        assert!(!view.layered());
        assert_eq!(host.alpha(), Some(51));
        // SAFETY: style of our own window.
        unsafe {
            let ex = GetWindowLongPtrW(host.0, GWL_EXSTYLE);
            SetWindowLongPtrW(host.0, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
        }
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        assert!(view.layered());
        assert_eq!(view.alpha(), Some(51));
        assert!(icons.set_alpha(view.0, 255, 200, &tx));
        assert!(!view.layered());
        assert!(!unsupported(&rx));
    }

    /// When the opacity turns out not to be possible after the host was changed, the host gets
    /// its full opacity back at once.
    #[test]
    fn giving_up_the_opacity_restores_the_host() {
        let _gui = crate::win::gdi_test_lock();
        let (host, view) = TestWindow::desktop(255, false);
        let (mut icons, tx, rx) = icon_view();
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        icons.unsupported(view.0, 200, "test".into(), &tx);
        assert_eq!(host.alpha(), Some(255));
        assert!(!icons.host_alpha);
        assert!(unsupported(&rx));
    }

    /// Crash recovery of the raised desktop: a translucent host is made opaque; an opaque one,
    /// or a view without a layered host, is left as it is.
    #[test]
    fn crash_recovery_restores_a_translucent_host() {
        let _gui = crate::win::gdi_test_lock();
        let (host, view) = TestWindow::desktop(51, false);
        assert!(desktop::restore_icon_host(view.0));
        assert_eq!(host.alpha(), Some(255));
        assert!(!desktop::restore_icon_host(view.0), "nothing left to do");

        let plain = TestWindow::new(w!("TesseraIconsTestPlain"), WINDOW_EX_STYLE(0), None);
        let inside = TestWindow::new(w!("TesseraIconsTestView"), WINDOW_EX_STYLE(0), Some(&plain));
        assert_eq!(desktop::layered_icon_host(inside.0), None);
        assert!(!desktop::restore_icon_host(inside.0));
    }

    /// Other desktops (the host is not layered): the view itself is made layered, as before.
    #[test]
    fn without_a_layered_host_the_view_is_layered() {
        let _gui = crate::win::gdi_test_lock();
        let host = TestWindow::new(w!("SHELLDLL_DefView"), WINDOW_EX_STYLE(0), None);
        let view = TestWindow::new(w!("TesseraIconsTestView"), WINDOW_EX_STYLE(0), Some(&host));
        assert_eq!(desktop::layered_icon_host(view.0), None);
        let (mut icons, tx, rx) = icon_view();
        assert!(icons.set_alpha(view.0, 51, 200, &tx));
        assert!(view.layered());
        assert_eq!(view.alpha(), Some(51));
        assert!(!host.layered());
        assert!(icons.set_alpha(view.0, 255, 200, &tx));
        assert!(!view.layered());
        assert!(!unsupported(&rx));
    }
}

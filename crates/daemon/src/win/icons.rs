//! The desktop icon view as changed by the style worker (the decisions are made by
//! [`crate::desktop_icons`]).
//!
//! Only window level calls on Explorer's `SysListView32`, from this process: `WS_EX_LAYERED` with
//! `SetLayeredWindowAttributes` for the opacity (layered child windows exist since Windows 8),
//! `ShowWindowAsync` to hide and show it. Nothing is loaded into Explorer. Style changes send
//! `WM_STYLECHANGING` to Explorer synchronously, so they are only made after Explorer answered
//! (the worker retries later otherwise); showing and hiding is posted.
//!
//! If the opacity cannot be set (the style does not stick, or the alpha cannot be read back as
//! set), the view is made opaque again at once, the manager is told
//! ([`IconsReport::OpacityUnsupported`]) and from then on only shows and hides it: an error never
//! leaves the icons invisible. The raised desktop of Windows 11 24H2 (the live wallpaper is a
//! child of `Progman` below `SHELLDLL_DefView`) is not affected: only the icon view is layered,
//! the wallpaper windows and `SHELLDLL_DefView` stay as they are.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::Sender;
use tessera_common::desktop::{self, RestoreOutcome};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetLayeredWindowAttributes, GetWindowLongPtrW, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA,
    SW_HIDE, SW_SHOWNA, SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindowAsync, WS_EX_LAYERED, WS_VISIBLE,
};

use crate::desktop_icons::{IconsReport, Look};
use crate::msg::Msg;

/// The key of the icon view in the style queue. Not a window handle: handles are never negative
/// (and the negative `HWND_*` values are markers, not windows).
pub(super) const ICONS_KEY: isize = isize::MIN;

/// What Tessera did to the icon view.
#[derive(Debug)]
pub(super) struct IconView {
    /// The icon view (raw handle) the state below belongs to.
    hwnd: Option<isize>,
    /// Tessera made it layered.
    layered: bool,
    /// The alpha Tessera set (255 while not layered).
    alpha: u8,
    /// Tessera hid it.
    hidden: bool,
    /// The opacity can be changed (until an attempt failed).
    opacity_ok: bool,
    /// The view was not found the last time.
    missing: bool,
    /// Shared with the platform: the view differs from its normal look because of Tessera.
    changed: Arc<AtomicBool>,
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn ex_style(h: HWND) -> u32 {
    // SAFETY: plain style query; a stale handle yields 0.
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

impl IconView {
    pub(super) fn new(changed: Arc<AtomicBool>) -> Self {
        Self { hwnd: None, layered: false, alpha: 255, hidden: false, opacity_ok: true, missing: false, changed }
    }

    /// Gives the view a look. Returns `false` if Explorer does not respond (the command waits
    /// and is tried again; what was done so far is repeated harmlessly).
    pub(super) fn apply(&mut self, look: Look, timeout_ms: u32, tx: &Sender<Msg>) -> bool {
        let Some(h) = self.window(tx) else { return true };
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

    /// Gives the view its normal look back after a previous instance changed it.
    pub(super) fn reset(&mut self, timeout_ms: u32) -> bool {
        if desktop::restore_icon_view(timeout_ms) == RestoreOutcome::NotResponding {
            return false;
        }
        self.hwnd = None;
        self.layered = false;
        self.alpha = 255;
        self.hidden = false;
        self.publish();
        true
    }

    fn publish(&self) {
        self.changed.store(self.layered || self.hidden, Ordering::SeqCst);
    }

    /// The icon view. A new one (first use, Explorer restarted) has its normal look.
    fn window(&mut self, tx: &Sender<Msg>) -> Option<HWND> {
        if let Some(raw) = self.hwnd
            && desktop::is_icon_view(hwnd(raw))
        {
            return Some(hwnd(raw));
        }
        self.hwnd = None;
        self.layered = false;
        self.alpha = 255;
        self.hidden = false;
        let Some(h) = desktop::find_icon_view() else {
            self.missing = true;
            let _ = tx.send(Msg::DesktopIcons(IconsReport::NotFound));
            return None;
        };
        if std::mem::take(&mut self.missing) {
            let _ = tx.send(Msg::DesktopIcons(IconsReport::Found));
        }
        self.hwnd = Some(h.0 as isize);
        Some(h)
    }

    /// Returns `false` if the style has to be changed but Explorer does not respond.
    fn set_alpha(&mut self, h: HWND, alpha: u8, timeout_ms: u32, tx: &Sender<Msg>) -> bool {
        if alpha == 255 {
            return !self.layered || self.unlayer(h, timeout_ms);
        }
        if !self.layered {
            let ex = ex_style(h);
            if ex & WS_EX_LAYERED.0 != 0 {
                self.unsupported(h, timeout_ms, "the shell made the icon view layered itself".into(), tx);
                return true;
            }
            if !desktop::responds(h, timeout_ms) {
                return false;
            }
            // SAFETY: style change of a window that just answered; sends WM_STYLECHANGING, which
            // is why this runs on the worker thread.
            unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize) };
            self.layered = true;
            self.alpha = 255;
            if ex_style(h) & WS_EX_LAYERED.0 == 0 {
                self.layered = false;
                self.unsupported(h, timeout_ms, "Windows does not allow a layered icon view on this system".into(), tx);
                return true;
            }
        }
        if alpha == self.alpha {
            return true;
        }
        // SAFETY: attribute change and query with valid out pointers; neither sends a message
        // to Explorer.
        let applied = unsafe {
            match SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA) {
                Err(e) => Err(format!("SetLayeredWindowAttributes failed ({e})")),
                Ok(()) => {
                    let mut got = 0u8;
                    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                    if GetLayeredWindowAttributes(h, None, Some(&raw mut got), Some(&raw mut flags)).is_ok()
                        && flags.contains(LWA_ALPHA)
                        && got == alpha
                    {
                        Ok(())
                    } else {
                        Err("the opacity of the icon view did not apply".to_owned())
                    }
                }
            }
        };
        match applied {
            Ok(()) => self.alpha = alpha,
            Err(reason) => self.unsupported(h, timeout_ms, reason, tx),
        }
        true
    }

    /// Removes the layering Tessera added. Returns `false` if Explorer does not respond (the view
    /// is opaque already then).
    fn unlayer(&mut self, h: HWND, timeout_ms: u32) -> bool {
        // SAFETY: attribute change without messages to Explorer; the style change below only
        // after Explorer answered.
        unsafe {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            self.alpha = 255;
            if !desktop::responds(h, timeout_ms) {
                return false;
            }
            let ex = ex_style(h);
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !WS_EX_LAYERED.0) as isize);
            // Without the layering the view paints itself again.
            let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
        }
        self.layered = false;
        true
    }

    /// The opacity cannot be changed: the view is made opaque again, the manager is told, and
    /// from now on the view is only shown and hidden.
    fn unsupported(&mut self, h: HWND, timeout_ms: u32, reason: String, tx: &Sender<Msg>) {
        tracing::warn!(%reason, "cannot change the opacity of the desktop icons");
        self.opacity_ok = false;
        if self.layered && !self.unlayer(h, timeout_ms) {
            // Opaque, but still layered: removed when Explorer answers again (a later look, or
            // the stop).
            tracing::debug!("Explorer does not respond; the icon view stays layered (opaque) for now");
        }
        let _ = tx.send(Msg::DesktopIcons(IconsReport::OpacityUnsupported(reason)));
    }

    fn visible_now(h: HWND) -> bool {
        // SAFETY: plain style query.
        unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 }
    }

    /// Shows the view if Tessera hid it (not if the shell's own setting hides the icons by now).
    fn show(&mut self, h: HWND) {
        if std::mem::take(&mut self.hidden) && !desktop::shell_hides_icons() {
            // SAFETY: posted: a busy Explorer cannot block the worker.
            unsafe {
                let _ = ShowWindowAsync(h, SW_SHOWNA);
            }
        }
    }

    fn hide(&mut self, h: HWND) {
        if Self::visible_now(h) {
            // SAFETY: posted, see `show`.
            unsafe {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
            self.hidden = true;
        }
    }
}

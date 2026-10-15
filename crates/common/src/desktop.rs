//! The desktop window and its icon view.
//!
//! The desktop icons are a list view (`SysListView32`) inside `SHELLDLL_DefView`. Where that
//! lives depends on the Windows build and on whether a wallpaper program asked Explorer to split
//! the desktop (message `0x052C`, see `tessera-fx`): it is a child of `Progman` (before the split,
//! and always on the "raised desktop" of Windows 11 24H2 and later, where the live wallpaper is a
//! `WorkerW` child of `Progman` directly below `SHELLDLL_DefView`), or of a top level `WorkerW`
//! (after the split on older builds). The daemon makes the icon view translucent or hides it
//! from its own process (`tessera` changes only that window, nothing inside Explorer); this
//! module finds it and gives it back its normal look after a crash (used by the next start and
//! by `tesserac stop`).

/// Window classes of the desktop window itself (the window that has the focus when the desktop
/// was clicked or shown with Win+D).
pub const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// Whether a top level window of this class is the desktop.
#[must_use]
pub fn is_desktop_class(class: &str) -> bool {
    DESKTOP_CLASSES.contains(&class)
}

#[cfg(windows)]
pub use imp::{
    RestoreOutcome, find_icon_view, is_desktop_window, is_icon_view, responds, restore_icon_view, shell_hides_icons,
};

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetLayeredWindowAttributes, GetParent,
        GetWindowLongPtrW, IsWindow, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY, SMTO_ABORTIFHUNG,
        SMTO_ERRORONEXIT, SW_SHOWNA, SendMessageTimeoutW, SetLayeredWindowAttributes, SetWindowLongPtrW,
        ShowWindowAsync, WM_NULL, WS_EX_LAYERED, WS_VISIBLE,
    };
    use windows::core::w;

    /// Upper bound of top level `WorkerW` windows looked at (there are a handful).
    const MAX_WORKERS: usize = 64;

    fn class_name(h: HWND) -> String {
        let mut buf = [0u16; 64];
        // SAFETY: `buf` is a writable buffer; the function writes at most its length.
        let len = unsafe { GetClassNameW(h, &mut buf) };
        let len = usize::try_from(len).unwrap_or(0).min(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    fn defview_in(parent: HWND) -> Option<HWND> {
        // SAFETY: plain window lookup; a missing child is reported as an error.
        unsafe { FindWindowExW(Some(parent), None, w!("SHELLDLL_DefView"), None) }.ok()
    }

    /// `SHELLDLL_DefView` of the desktop: in `Progman`, or in a top level `WorkerW`.
    fn find_defview() -> Option<HWND> {
        // SAFETY: plain window lookup.
        if let Ok(progman) = unsafe { FindWindowW(w!("Progman"), None) }
            && let Some(d) = defview_in(progman)
        {
            return Some(d);
        }
        let mut after: Option<HWND> = None;
        for _ in 0..MAX_WORKERS {
            // SAFETY: plain lookup of the next top level WorkerW after `after`.
            let worker = unsafe { FindWindowExW(None, after, w!("WorkerW"), None) }.ok()?;
            if let Some(d) = defview_in(worker) {
                return Some(d);
            }
            after = Some(worker);
        }
        None
    }

    /// The icon view of the desktop, if the shell runs.
    #[must_use]
    pub fn find_icon_view() -> Option<HWND> {
        let defview = find_defview()?;
        // SAFETY: plain window lookup.
        unsafe { FindWindowExW(Some(defview), None, w!("SysListView32"), None) }.ok()
    }

    /// Whether the top level window `h` is the desktop (see [`super::is_desktop_class`]).
    #[must_use]
    pub fn is_desktop_window(h: HWND) -> bool {
        super::is_desktop_class(&class_name(h))
    }

    /// Whether `h` still is the desktop's icon view (handles are reused, Explorer restarts).
    #[must_use]
    pub fn is_icon_view(h: HWND) -> bool {
        // SAFETY: IsWindow accepts any value.
        if !unsafe { IsWindow(Some(h)).as_bool() } || class_name(h) != "SysListView32" {
            return false;
        }
        // SAFETY: GetParent accepts any value.
        unsafe { GetParent(h) }.is_ok_and(|p| class_name(p) == "SHELLDLL_DefView")
    }

    /// Whether the shell's own "Show desktop icons" setting is off (the shell hides the icon view
    /// then, and it must stay hidden).
    #[must_use]
    pub fn shell_hides_icons() -> bool {
        let mut value = 0u32;
        let mut len = u32::try_from(size_of::<u32>()).unwrap_or(4);
        // SAFETY: the output buffer and its size in bytes are valid for the call.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
                w!("HideIcons"),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&raw mut len),
            )
        };
        status == ERROR_SUCCESS && value != 0
    }

    /// Whether the thread of `h` answers a message within `timeout_ms` (Windows that Windows
    /// considers hung fail at once). Changing a window's style sends it messages synchronously:
    /// only a window that responds is changed.
    #[must_use]
    pub fn responds(h: HWND, timeout_ms: u32) -> bool {
        // SAFETY: WM_NULL has no effect on the target; the call returns after the timeout at the
        // latest.
        unsafe {
            SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, timeout_ms, None)
                .0
                != 0
        }
    }

    /// What [`restore_icon_view`] did.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum RestoreOutcome {
        /// The icon view was not found (Explorer does not run).
        NotFound,
        /// The icons look normal already.
        Unchanged,
        /// Made opaque and/or shown again.
        Restored,
        /// Explorer does not respond; nothing was changed.
        NotResponding,
    }

    /// Gives the desktop icons their normal look back after Tessera stopped without doing so (a
    /// crash): opaque, without the layering Tessera added, and visible unless the shell's own
    /// setting hides them. A view layered with a colour key or per-pixel alpha is not Tessera's
    /// doing and is left alone.
    #[must_use]
    pub fn restore_icon_view(timeout_ms: u32) -> RestoreOutcome {
        let Some(h) = find_icon_view() else { return RestoreOutcome::NotFound };
        let mut changed = false;
        // SAFETY: style and attribute queries with valid out pointers on a window that may be
        // stale (the calls then fail harmlessly). The style change sends WM_STYLECHANGING to
        // Explorer: it is only made after Explorer answered.
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            if ex as u32 & WS_EX_LAYERED.0 != 0 {
                let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                if GetLayeredWindowAttributes(h, None, None, Some(&raw mut flags)).is_ok()
                    && flags.contains(LWA_ALPHA)
                    && !flags.contains(LWA_COLORKEY)
                {
                    if !responds(h, timeout_ms) {
                        return RestoreOutcome::NotResponding;
                    }
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                    SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
                    let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
                    changed = true;
                }
            }
            let shown = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
            if !shown && !shell_hides_icons() {
                // Posted: a busy Explorer cannot block the caller.
                let _ = ShowWindowAsync(h, SW_SHOWNA);
                changed = true;
            }
        }
        if changed { RestoreOutcome::Restored } else { RestoreOutcome::Unchanged }
    }
}

//! The desktop window and its icon view.
//!
//! The desktop icons are a list view (`SysListView32`) inside `SHELLDLL_DefView`. Where that
//! lives depends on the Windows build and on whether a wallpaper program asked Explorer to split
//! the desktop (message `0x052C`, see `tessera-fx`): it is a child of `Progman` (before the split,
//! and always on the "raised desktop" of Windows 11 24H2 and later, where the live wallpaper is a
//! `WorkerW` child of `Progman` directly below `SHELLDLL_DefView`), or of a top level `WorkerW`
//! (after the split on older builds). The daemon makes the icons translucent or hides the view
//! from its own process (nothing is loaded into Explorer): the translucency is the alpha of the
//! icon view, or on the raised desktop, where the shell already composes the icons on a layered
//! `SHELLDLL_DefView`, the alpha of that host (`layered_icon_host`, Windows). This module finds the
//! windows and gives them back their normal look after a crash (used by the next start and by
//! `tesserac stop`), undoing only what the recovery list says Tessera changed
//! ([`IconChanges`]).

use serde::{Deserialize, Serialize};

/// Window classes of the desktop window itself (the window that has the focus when the desktop
/// was clicked or shown with Win+D).
pub const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// Whether a top level window of this class is the desktop.
#[must_use]
pub fn is_desktop_class(class: &str) -> bool {
    DESKTOP_CLASSES.contains(&class)
}

/// What Tessera changed on the desktop icon view (recorded for crash recovery before the change).
///
/// In the recovery file (field `desktop_icons`, read by the daemon and by `tesserac stop`) it is
/// written as `{"layered": .., "hidden": ..}`; the first format, `true`, reads as both changes
/// ([`Self::ALL`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "IconChangesFile")]
pub struct IconChanges {
    /// Tessera made the icons translucent: it made the view a layered window, or (on the raised
    /// desktop) lowered the alpha of the layered window the shell composes the icons on.
    pub layered: bool,
    /// Tessera hid the view.
    pub hidden: bool,
}

impl IconChanges {
    /// Both changes (what a recovery file of the first format, `"desktop_icons": true`, means).
    pub const ALL: Self = Self { layered: true, hidden: true };

    /// Whether anything was changed.
    #[must_use]
    pub const fn any(self) -> bool {
        self.layered || self.hidden
    }

    /// Whether nothing was changed (for `skip_serializing_if`).
    #[must_use]
    pub const fn is_none(&self) -> bool {
        !self.any()
    }

    /// Both sets of changes.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self { layered: self.layered || other.layered, hidden: self.hidden || other.hidden }
    }
}

/// The forms [`IconChanges`] had in the recovery file: `true` (first format) or the record.
#[derive(Deserialize)]
#[serde(untagged)]
enum IconChangesFile {
    Changed(bool),
    Record {
        #[serde(default)]
        layered: bool,
        #[serde(default)]
        hidden: bool,
    },
}

impl From<IconChangesFile> for IconChanges {
    fn from(file: IconChangesFile) -> Self {
        match file {
            IconChangesFile::Changed(any) => Self { layered: any, hidden: any },
            IconChangesFile::Record { layered, hidden } => Self { layered, hidden },
        }
    }
}

#[cfg(windows)]
pub use imp::{
    RestoreOutcome, constant_alpha, find_icon_view, is_desktop_window, is_icon_view, layered_icon_host,
    remove_layering, responds, restore_icon_host, restore_icon_view, shell_hides_icons,
};

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetLayeredWindowAttributes, GetParent,
        GetWindowLongPtrW, IsWindow, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY, SMTO_ABORTIFHUNG,
        SMTO_ERRORONEXIT, SW_SHOWNA, SendMessageTimeoutW, SetLayeredWindowAttributes, SetWindowLongPtrW,
        ShowWindowAsync, WM_NULL, WS_EX_LAYERED, WS_VISIBLE,
    };
    use windows::core::{PCWSTR, w};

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

    /// The layered host the shell composes the icons on, if it does: the icon view's parent
    /// (`SHELLDLL_DefView`) when it is a layered window itself, as on the raised desktop of
    /// Windows 11 24H2 and later. Its surface carries the transparency between the icons, so the
    /// opacity of the icons goes there (only its alpha, the style is the shell's). A layered icon
    /// view inside it would get a surface of its own that the desktop window manager draws
    /// opaque: its transparent background became a dark film over the whole wallpaper, as dark
    /// as the view was opaque. Only reads the windows.
    #[must_use]
    pub fn layered_icon_host(view: HWND) -> Option<HWND> {
        // SAFETY: GetParent accepts any value.
        let host = unsafe { GetParent(view) }.ok()?;
        // SAFETY: plain style query on a window that may be stale (yields 0 then).
        let layered = unsafe { GetWindowLongPtrW(host, GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 != 0;
        (layered && class_name(host) == "SHELLDLL_DefView").then_some(host)
    }

    /// The alpha value of a window layered with a constant alpha (no colour key), if it is one.
    /// Sends no message.
    #[must_use]
    pub fn constant_alpha(h: HWND) -> Option<u8> {
        let mut alpha = 255u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        // SAFETY: attribute query with valid out pointers on a window that may be stale (it
        // fails harmlessly then).
        let ok = unsafe { GetLayeredWindowAttributes(h, None, Some(&raw mut alpha), Some(&raw mut flags)) }.is_ok();
        (ok && flags.contains(LWA_ALPHA) && !flags.contains(LWA_COLORKEY)).then_some(alpha)
    }

    /// Makes the layered host of the icon view (see `layered_icon_host`) fully opaque again if
    /// it is translucent: the shell keeps it at full opacity, so a lower alpha is Tessera's.
    /// Sends no message. Returns whether it changed anything.
    #[must_use]
    pub fn restore_icon_host(view: HWND) -> bool {
        let Some(host) = layered_icon_host(view) else { return false };
        if !constant_alpha(host).is_some_and(|a| a < 255) {
            return false;
        }
        // SAFETY: attribute change of the shell's layered window; sends it no message.
        unsafe { SetLayeredWindowAttributes(host, COLORREF(0), 255, LWA_ALPHA) }.is_ok()
    }

    /// A DWORD value from the registry, if it exists.
    fn registry_dword(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<u32> {
        let mut value = 0u32;
        let mut len = u32::try_from(size_of::<u32>()).unwrap_or(4);
        // SAFETY: the output buffer and its size in bytes are valid for the call.
        let status = unsafe {
            RegGetValueW(root, key, name, RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&raw mut len))
        };
        (status == ERROR_SUCCESS).then_some(value)
    }

    /// Whether the shell hides the desktop icons on its own: Windows' own "Show desktop icons"
    /// setting is off (`HideIcons`), or the policy "Hide and disable all items on the desktop"
    /// (`NoDesktop`) applies. The icon view must stay hidden then.
    #[must_use]
    pub fn shell_hides_icons() -> bool {
        let advanced = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
        let policy = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer");
        registry_dword(HKEY_CURRENT_USER, advanced, w!("HideIcons")).is_some_and(|v| v != 0)
            || [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
                .into_iter()
                .any(|root| registry_dword(root, policy, w!("NoDesktop")).is_some_and(|v| v != 0))
    }

    /// Removes the layering of the icon view (alpha 255 first, then the style). Returns `false` if
    /// Explorer does not respond: the view is opaque then, but still layered.
    #[must_use]
    pub fn remove_layering(h: HWND, timeout_ms: u32) -> bool {
        // SAFETY: the attribute change sends no message to Explorer; the style change (which sends
        // WM_STYLECHANGING) is only made after Explorer answered.
        unsafe {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            if !responds(h, timeout_ms) {
                return false;
            }
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
            // Without the layering the view paints itself again.
            let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
        }
        true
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
        /// Made opaque and/or shown again (`shown`: a show of the view was posted).
        Restored {
            /// A show of the view was posted (Explorer may not have handled it yet).
            shown: bool,
        },
        /// Explorer does not respond; nothing was changed.
        NotResponding,
    }

    /// Gives the desktop icons their normal look back after Tessera stopped without doing so (a
    /// crash), undoing only what Tessera changed (`changes`, from the recovery list): the
    /// opacity — the alpha of the layered host on the raised desktop ([`restore_icon_host`]), or
    /// the layering it added to the view (a view layered with a colour key or per-pixel alpha is
    /// not Tessera's doing and is left alone) — and the hiding unless the shell hides the icons
    /// on its own by now (see [`shell_hides_icons`]).
    #[must_use]
    pub fn restore_icon_view(timeout_ms: u32, changes: super::IconChanges) -> RestoreOutcome {
        let Some(h) = find_icon_view() else { return RestoreOutcome::NotFound };
        let mut changed = false;
        let mut shown_now = false;
        if changes.layered {
            // The raised desktop: the opacity was the host's alpha.
            changed |= restore_icon_host(h);
            // SAFETY: style and attribute queries with valid out pointers on a window that may be
            // stale (the calls then fail harmlessly).
            let alpha_layered = unsafe {
                let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0
                    && GetLayeredWindowAttributes(h, None, None, Some(&raw mut flags)).is_ok()
                    && flags.contains(LWA_ALPHA)
                    && !flags.contains(LWA_COLORKEY)
            };
            if alpha_layered {
                if !remove_layering(h, timeout_ms) {
                    return RestoreOutcome::NotResponding;
                }
                changed = true;
            }
        }
        if changes.hidden {
            // SAFETY: plain style query.
            let shown = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0;
            if !shown && !shell_hides_icons() {
                // SAFETY: posted: a busy Explorer cannot block the caller.
                unsafe {
                    let _ = ShowWindowAsync(h, SW_SHOWNA);
                }
                changed = true;
                shown_now = true;
            }
        }
        if changed { RestoreOutcome::Restored { shown: shown_now } } else { RestoreOutcome::Unchanged }
    }
}

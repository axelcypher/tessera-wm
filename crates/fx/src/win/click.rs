//! A click on a status tile opens its link.
//!
//! The wallpaper windows lie behind the desktop icons and never receive mouse input, so the UI
//! thread watches the mouse buttons with raw input (`RIDEV_INPUTSINK`: also while another window
//! has the focus), but only while a tile with a link is drawn ([`TileHits`], published by the
//! render thread, only from surfaces that are not paused: a fullscreen game on the tile's monitor
//! pauses it and stops the watch; one on another monitor does not, and its mouse movements then
//! reach the UI thread as well).
//! A press and release of the primary button within [`crate::homelab::CLICK_TIME`] and
//! [`crate::homelab::CLICK_SLOP`] pixels is a click. It opens the link of the tile under the pointer when
//!
//! * the window under the pointer belongs to the desktop (`Progman` or `WorkerW`) when the
//!   button goes down and when it goes up: a window over the tile takes the click itself, also
//!   one that the click closes (a close button, a menu entry, a flyout), and
//! * no desktop icon is under the pointer (UI Automation: not a list item), so a click on an
//!   icon over a tile stays a click on the icon, and
//! * the same link was not opened within [`REOPEN_AFTER`] (a double click opens it once).
//!
//! Raw input brings every movement of the mouse as well; each costs the UI thread one
//! `GetRawInputData` (a movement without a button needs nothing more), and none arrives while no
//! tile with a link is visible.
//!
//! The icon check and `ShellExecuteW` run on a short-lived thread (`fx-tile-click`): both talk to
//! Explorer and may take a moment, and the UI thread must never block. Nothing is injected into
//! Explorer; UI Automation asks it through its own interface.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, UIA_ListItemControlTypeId};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
    RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetSystemMetrics, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
    RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP, SM_SWAPBUTTON, SW_SHOWNORMAL, WindowFromPoint,
};
use windows::core::{PCWSTR, w};

use super::desktop::class_name;
use super::util::ComGuard;
use crate::homelab::{REOPEN_AFTER, TileHit, hit_at, is_click, on_desktop};

/// The drawn status tiles with a link, in screen pixels; written by the render thread, read by
/// the UI thread.
#[derive(Debug, Clone, Default)]
pub(crate) struct TileHits(Arc<Mutex<Vec<TileHit>>>);

impl TileHits {
    /// Replaces the tiles.
    pub(crate) fn set(&self, hits: Vec<TileHit>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = hits;
    }

    /// The link of the tile at `p`.
    fn link_at(&self, p: [i32; 2]) -> Option<String> {
        hit_at(&self.0.lock().unwrap_or_else(PoisonError::into_inner), p).map(str::to_owned)
    }
}

/// The mouse watch of the UI thread.
#[derive(Debug, Default)]
pub(crate) struct ClickWatch {
    /// Raw input is registered.
    registered: bool,
    /// Where and when the primary button went down.
    down: Option<([i32; 2], Instant)>,
    /// The link opened last and when.
    opened: Option<(String, Instant)>,
}

/// What a raw input message means for the watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    /// The primary button went down.
    Down,
    /// The primary button went up.
    Up,
}

/// The primary button's transition in a `WM_INPUT` message (`None`: none, or not a mouse).
pub(crate) fn primary_button(lparam: LPARAM) -> Option<Button> {
    let mut input = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    // SAFETY: `input` has room for `size` bytes; the handle comes with the message.
    let read = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as *mut core::ffi::c_void),
            RID_INPUT,
            Some((&raw mut input).cast()),
            &raw mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || read == 0 || input.header.dwType != RIM_TYPEMOUSE.0 {
        return None;
    }
    // SAFETY: the header says this is mouse input, so `mouse` is the valid field.
    let flags = u32::from(unsafe { input.data.mouse.Anonymous.Anonymous.usButtonFlags });
    if flags == 0 {
        // A movement: the common case, answered without another call.
        return None;
    }
    // SAFETY: plain query.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let (down, up) = if swapped {
        (RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP)
    } else {
        (RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP)
    };
    if flags & up != 0 {
        Some(Button::Up)
    } else if flags & down != 0 {
        Some(Button::Down)
    } else {
        None
    }
}

fn cursor() -> Option<[i32; 2]> {
    let mut p = POINT::default();
    // SAFETY: `p` is a valid out pointer.
    unsafe { GetCursorPos(&raw mut p) }.ok()?;
    Some([p.x, p.y])
}

impl ClickWatch {
    /// Watches the mouse buttons (raw input to `window`) or stops watching them.
    pub(crate) fn watch(&mut self, window: HWND, on: bool) {
        if on == self.registered {
            return;
        }
        let device = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if on { window } else { HWND::default() },
        };
        // SAFETY: one fully initialized device entry of the declared size.
        match unsafe { RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32) } {
            Ok(()) => {
                self.registered = on;
                self.down = None;
                tracing::debug!(on, "watching clicks on status tiles");
            }
            Err(e) => {
                tracing::warn!("cannot {} the mouse for status tiles: {e}", if on { "watch" } else { "stop watching" })
            }
        }
    }

    /// A button transition; on a click on a tile, its link is opened.
    pub(crate) fn button(&mut self, button: Button, hits: &TileHits) {
        let now = Instant::now();
        match button {
            // Only a press on a tile, on the desktop, can start a click: a window that the click
            // closes is gone when the button goes up.
            Button::Down => {
                self.down = cursor().filter(|&p| hits.link_at(p).is_some() && desktop_at(p)).map(|p| (p, now));
            }
            Button::Up => {
                let Some((down, at)) = self.down.take() else { return };
                let Some(up) = cursor() else { return };
                if !is_click(down, up, now.saturating_duration_since(at)) {
                    return;
                }
                let Some(link) = hits.link_at(up) else { return };
                if !desktop_at(up) {
                    return;
                }
                if self
                    .opened
                    .as_ref()
                    .is_some_and(|(l, t)| *l == link && now.saturating_duration_since(*t) < REOPEN_AFTER)
                {
                    return;
                }
                self.opened = Some((link.clone(), now));
                open(link, up);
            }
        }
    }
}

/// Whether the window under `p` belongs to the desktop.
fn desktop_at(p: [i32; 2]) -> bool {
    // SAFETY: plain window lookups; a stale handle yields an empty class name.
    let root = unsafe {
        let hwnd = WindowFromPoint(POINT { x: p[0], y: p[1] });
        if hwnd.is_invalid() {
            return false;
        }
        GetAncestor(hwnd, GA_ROOT)
    };
    on_desktop(&class_name(root))
}

/// Opens `link` unless a desktop icon is at `p` (on a thread of its own).
fn open(link: String, p: [i32; 2]) {
    let spawned = std::thread::Builder::new().name("fx-tile-click".into()).spawn(move || {
        let com = match ComGuard::sta() {
            Ok(com) => com,
            Err(e) => {
                tracing::warn!("cannot open a status tile's link: {e}");
                return;
            }
        };
        if icon_at(p) {
            tracing::debug!("click on a desktop icon over a status tile");
            return;
        }
        let target: Vec<u16> = link.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: NUL-terminated verb and target that outlive the call; COM is initialized.
        let result = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(target.as_ptr()), None, None, SW_SHOWNORMAL) };
        // Values above 32 mean success.
        if result.0 as isize <= 32 {
            tracing::warn!(code = result.0 as isize, "cannot open {link}");
        } else {
            tracing::info!("opened {link}");
        }
        drop(com);
    });
    if let Err(e) = spawned {
        tracing::warn!("cannot open a status tile's link: {e}");
    }
}

/// Whether a desktop icon (a list item of the desktop's folder view) is at `p`. Without UI
/// Automation the click counts as one on the tile.
fn icon_at(p: [i32; 2]) -> bool {
    // SAFETY: COM is initialized on this thread; plain UI Automation queries.
    let item = unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            .and_then(|uia| uia.ElementFromPoint(POINT { x: p[0], y: p[1] }))
            .and_then(|element| element.CurrentControlType())
    };
    match item {
        Ok(kind) => kind == UIA_ListItemControlTypeId,
        Err(e) => {
            tracing::debug!("UI Automation cannot tell what is under a click: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_are_shared() {
        let hits = TileHits::default();
        assert_eq!(hits.link_at([5, 5]), None);
        hits.set(vec![TileHit { rect: [0, 0, 10, 10], link: "https://a.example.internal".into() }]);
        assert_eq!(hits.clone().link_at([5, 5]).as_deref(), Some("https://a.example.internal"));
    }
}

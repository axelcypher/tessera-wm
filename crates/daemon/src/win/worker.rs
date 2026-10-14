//! The style worker: window changes that make Windows *send* messages to the target window.
//!
//! Changing a window's extended style (`SetWindowLongPtrW(GWL_EXSTYLE)`) or its placement
//! (`SetWindowPlacement`) sends `WM_STYLECHANGING`/`WM_WINDOWPOSCHANGING` synchronously to the
//! window's thread. A hung application would block the caller until it responds, so these calls
//! never run on the manager thread: they are queued to this worker. A hung window can only
//! delay the transparency of other windows, never window management.

use std::collections::HashSet;

use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowPlacement, IsIconic, IsWindow,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY, SW_SHOWMINNOACTIVE, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPlacement, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED,
};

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
    /// Make a minimized window restore to its normal (not maximized) size.
    RestoreToNormal {
        /// Window handle.
        hwnd: isize,
    },
    /// The window was destroyed: forget it.
    Forget(isize),
}

/// Handle to the style worker.
#[derive(Debug, Clone)]
pub struct StyleWorker {
    tx: Sender<StyleCmd>,
}

impl StyleWorker {
    /// Starts the worker thread.
    pub fn spawn() -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::Builder::new().name("tessera-style".into()).spawn(move || run(&rx))?;
        Ok(Self { tx })
    }

    /// Queues a request (ignored if the thread is gone).
    pub fn send(&self, cmd: StyleCmd) {
        let _ = self.tx.send(cmd);
    }
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn run(rx: &Receiver<StyleCmd>) {
    // Windows that only became layered because of Tessera. The style is set once and kept: a
    // layered window at full opacity looks and behaves like a normal one, and every further style
    // change would send messages (and repaint) again.
    let mut layered: HashSet<isize> = HashSet::new();
    while let Ok(cmd) = rx.recv() {
        match cmd {
            StyleCmd::Alpha { hwnd: raw, alpha } => set_alpha(&mut layered, raw, alpha),
            StyleCmd::ResetAlpha { hwnd: raw } => reset_alpha(&mut layered, raw),
            StyleCmd::RestoreToNormal { hwnd: raw } => restore_to_normal(raw),
            StyleCmd::Forget(raw) => {
                layered.remove(&raw);
            }
        }
    }
}

fn set_alpha(layered: &mut HashSet<isize>, raw: isize, alpha: Option<u8>) {
    let h = hwnd(raw);
    // SAFETY: plain style queries and changes on a window handle (which may be stale; the calls
    // then fail harmlessly). SetWindowLongPtrW may block on a hung window: that is why this runs
    // on its own thread.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            layered.remove(&raw);
            return;
        }
        match alpha {
            Some(a) => {
                if !layered.contains(&raw) {
                    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                    if ex as u32 & WS_EX_LAYERED.0 != 0 {
                        // The application uses layering itself (e.g. colour keys); leave it.
                        return;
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

fn restore_to_normal(raw: isize) {
    let h = hwnd(raw);
    // SAFETY: the placement structure is initialised with its size; only the flags and the show
    // command are changed before it is written back.
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsIconic(h).as_bool() {
            return;
        }
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(h, &raw mut placement).is_ok() && placement.flags.contains(WPF_RESTORETOMAXIMIZED) {
            placement.flags &= !WPF_RESTORETOMAXIMIZED;
            placement.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
            let _ = SetWindowPlacement(h, &raw const placement);
        }
    }
}

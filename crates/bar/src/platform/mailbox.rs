//! The Windows side of the [mailbox](crate::mailbox): waking the UI thread with one
//! `WM_APP_MAILBOX` message posted to the controller window.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::util::{hwnd_to_raw, raw_to_hwnd};
use crate::mailbox::Wake;

/// Posted to the controller window when the mailbox has content.
pub(crate) const WM_APP_MAILBOX: u32 = WM_APP + 1;

/// Posts `WM_APP_MAILBOX` to the controller window once it exists.
#[derive(Debug, Default)]
pub(crate) struct WindowWaker {
    target: AtomicIsize,
}

impl Wake for WindowWaker {
    fn wake(&self) -> bool {
        let target = self.target.load(Ordering::Acquire);
        if target == 0 {
            // Not ready yet; `set_target` delivers it.
            return false;
        }
        // SAFETY: posting a message has no memory safety preconditions; a stale or destroyed
        // window only makes the call fail (then the next producer retries).
        unsafe { PostMessageW(Some(raw_to_hwnd(target)), WM_APP_MAILBOX, WPARAM(0), LPARAM(0)) }.is_ok()
    }
}

/// The mailbox of the bar.
pub(crate) type Mailbox = crate::mailbox::Mailbox<WindowWaker>;

/// Creates the mailbox (without a target window yet).
pub(crate) fn new() -> Mailbox {
    Mailbox::new(WindowWaker::default())
}

/// Sets the window that receives `WM_APP_MAILBOX` and delivers anything already pending.
pub(crate) fn set_target(mailbox: &Mailbox, hwnd: HWND) {
    mailbox.waker().target.store(hwnd_to_raw(hwnd), Ordering::Release);
    mailbox.notify();
}

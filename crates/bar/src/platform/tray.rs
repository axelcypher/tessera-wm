//! The `tray` widget's action: opens the overflow of the taskbar's notification area ("show
//! hidden icons") with the keyboard, the way a user would: Win+B moves the keyboard focus to
//! the notification area (onto the overflow button), Enter opens it.
//!
//! Enter is only sent once the taskbar really is the foreground window, so the key can never
//! end up in the application the user was working in. Everything runs on a short-lived worker
//! thread; the UI thread never waits. This needs Explorer's taskbar (it may be auto-hidden) and
//! does not work when Win+B is taken by a `[keys]` binding.

use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_B,
    VK_LWIN, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};

use super::util::from_wide;

/// How long to wait for the taskbar to take the focus.
const FOCUS_TIMEOUT: Duration = Duration::from_millis(1_000);
const FOCUS_POLL: Duration = Duration::from_millis(20);

fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn send(inputs: &[INPUT]) -> bool {
    // The structure is a few dozen bytes; the cast cannot truncate.
    let size = std::mem::size_of::<INPUT>() as i32;
    // SAFETY: a slice of initialised keyboard INPUT structures with their size.
    let sent = unsafe { SendInput(inputs, size) };
    usize::try_from(sent).unwrap_or(0) == inputs.len()
}

/// Whether the foreground window is the taskbar.
fn taskbar_focused() -> bool {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return false;
    }
    let mut class = [0u16; 64];
    // SAFETY: `class` is a writable buffer of the given length.
    let len = unsafe { GetClassNameW(fg, &mut class) };
    let class = from_wide(&class[..usize::try_from(len).unwrap_or(0).min(class.len())]);
    class == "Shell_TrayWnd"
}

fn open_overflow() {
    let win_b = [
        key(VK_LWIN, KEYBD_EVENT_FLAGS(0)),
        key(VK_B, KEYBD_EVENT_FLAGS(0)),
        key(VK_B, KEYEVENTF_KEYUP),
        key(VK_LWIN, KEYEVENTF_KEYUP),
    ];
    if !send(&win_b) {
        tracing::warn!("cannot open the hidden icons: the input was blocked");
        return;
    }
    let deadline = Instant::now() + FOCUS_TIMEOUT;
    while !taskbar_focused() {
        if Instant::now() >= deadline {
            tracing::warn!(
                "cannot open the hidden icons: the taskbar did not take the focus (is Win+B bound in [keys]?)"
            );
            return;
        }
        std::thread::sleep(FOCUS_POLL);
    }
    if !send(&[key(VK_RETURN, KEYBD_EVENT_FLAGS(0)), key(VK_RETURN, KEYEVENTF_KEYUP)]) {
        tracing::warn!("cannot open the hidden icons: the input was blocked");
    }
}

/// Opens the overflow of the notification area (on a worker thread).
pub(crate) fn show_hidden_icons() {
    if let Err(e) = std::thread::Builder::new().name("tessera-bar-tray".to_owned()).spawn(open_overflow) {
        tracing::warn!("cannot open the hidden icons: {e}");
    }
}

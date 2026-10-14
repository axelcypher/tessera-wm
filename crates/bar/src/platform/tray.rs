//! The `tray` widget's action: opens the overflow of the taskbar's notification area ("show
//! hidden icons") with the keyboard, the way a user would: Win+B moves the keyboard focus to
//! the notification area (onto the overflow button), Enter opens it.
//!
//! Enter is only sent once the taskbar is the foreground window *and* UI Automation reports that
//! the focused element is the overflow button of the taskbar's own process (V2-N15, decided by
//! [`is_overflow_button`]); both are checked right before Enter is sent. So the key never ends
//! up in the application the user was working in, and never presses another element of the
//! taskbar (the Start button, a tray icon) when the taskbar already had the focus before Win+B
//! moved it. Everything runs on a short-lived worker thread; the UI thread never waits. This
//! needs Explorer's taskbar (it may be auto-hidden) and does not work when Win+B is taken by a
//! `[keys]` binding.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_B,
    VK_LWIN, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetParent, GetWindowThreadProcessId,
};

use super::util::{ComApartment, from_wide};
use crate::shell::{FocusedElement, is_overflow_button};

/// How long to wait for the overflow button to take the focus.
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

/// The window class of `hwnd` (empty for no window).
fn class_of(hwnd: HWND) -> String {
    if hwnd.is_invalid() {
        return String::new();
    }
    let mut class = [0u16; 64];
    // SAFETY: `class` is a writable buffer of the given length.
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    from_wide(&class[..usize::try_from(len).unwrap_or(0).min(class.len())])
}

/// The process of the taskbar if it is the foreground window.
fn taskbar_process() -> Option<u32> {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if class_of(fg) != "Shell_TrayWnd" {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: valid window handle and out pointer.
    unsafe { GetWindowThreadProcessId(fg, Some(&raw mut pid)) };
    (pid != 0).then_some(pid)
}

/// Whether the taskbar is the foreground window and its overflow button has the keyboard focus.
fn overflow_button_focused(automation: &IUIAutomation) -> bool {
    let Some(taskbar) = taskbar_process() else { return false };
    // SAFETY: plain UI Automation queries on a valid automation object; the element and the
    // strings are owned by the returned wrappers.
    let element = match unsafe { automation.GetFocusedElement() } {
        Ok(e) => e,
        Err(e) => {
            tracing::trace!("no focused element: {e}");
            return false;
        }
    };
    // SAFETY: as above.
    let (pid, id, hwnd) = unsafe {
        (
            element.CurrentProcessId().unwrap_or(0),
            element.CurrentAutomationId().map(|s| s.to_string()).unwrap_or_default(),
            element.CurrentNativeWindowHandle().unwrap_or_default(),
        )
    };
    // SAFETY: plain window query; an invalid handle yields an error.
    let parent = if hwnd.is_invalid() { HWND::default() } else { unsafe { GetParent(hwnd) }.unwrap_or_default() };
    let (window_class, parent_class) = (class_of(hwnd), class_of(parent));
    let focused = FocusedElement {
        in_taskbar_process: u32::try_from(pid).is_ok_and(|p| p == taskbar),
        automation_id: &id,
        window_class: &window_class,
        parent_class: &parent_class,
    };
    let ok = is_overflow_button(&focused);
    if !ok {
        tracing::trace!(?focused, "the focused element is not the overflow button");
    }
    ok
}

fn open_overflow() {
    let Some(_com) = ComApartment::multithreaded() else {
        tracing::warn!("cannot open the hidden icons: COM is not available");
        return;
    };
    // SAFETY: creates the in-process UI Automation client object.
    let automation: IUIAutomation = match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!("cannot open the hidden icons: UI Automation is not available ({e})");
            return;
        }
    };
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
    // The focus moves to the overflow button only after Explorer handled Win+B; until then the
    // taskbar may already be the foreground window with the focus on another element (V2-N15).
    let deadline = Instant::now() + FOCUS_TIMEOUT;
    while !overflow_button_focused(&automation) {
        if Instant::now() >= deadline {
            tracing::warn!(
                "cannot open the hidden icons: the overflow button of the taskbar did not take the focus (is Win+B \
                 bound in [keys], or is the taskbar's hidden icon menu turned off?)"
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

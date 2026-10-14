//! Shell application desktop toolbar ("AppBar") registration.
//!
//! A bar window is registered with `ABM_NEW` when it reserves space (`reserve_space`) or hides
//! for fullscreen applications (`hide_on_fullscreen`); the registration delivers the shell
//! notifications `ABN_POSCHANGED` and `ABN_FULLSCREENAPP`. Only bars with `reserve_space = true`
//! also claim a band of the screen with `ABM_QUERYPOS` / `ABM_SETPOS`; a registration without
//! `ABM_SETPOS` does not change the work area.
//!
//! Registrations are tracked in a process-wide list so that they can be removed (and the work
//! area restored) from the panic hook, whichever thread panics.

use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};

use tessera_config::bar::BarPosition;
use tessera_core::Rect;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_TOP, ABM_ACTIVATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_WINDOWPOSCHANGED, APPBARDATA,
    SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use super::util::{from_win_rect, hwnd_to_raw, raw_to_hwnd, to_win_rect};

/// Callback message of the shell notifications.
pub(crate) const WM_APP_APPBAR: u32 = WM_APP + 2;

static REGISTERED: Mutex<Vec<isize>> = Mutex::new(Vec::new());

fn registered() -> MutexGuard<'static, Vec<isize>> {
    REGISTERED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        // The structure is a few dozen bytes; the cast cannot truncate.
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    }
}

fn message(msg: u32, abd: &mut APPBARDATA) -> usize {
    // SAFETY: `abd` is a fully initialised APPBARDATA with the correct `cbSize` that lives for
    // the duration of the call.
    unsafe { SHAppBarMessage(msg, abd) }
}

/// Whether the window is registered.
pub(crate) fn is_registered(hwnd: HWND) -> bool {
    registered().contains(&hwnd_to_raw(hwnd))
}

/// Registers the window as an AppBar. Returns `false` if the shell refused (e.g. Explorer is
/// not running).
pub(crate) fn register(hwnd: HWND) -> bool {
    if is_registered(hwnd) {
        return true;
    }
    let mut abd = data(hwnd);
    abd.uCallbackMessage = WM_APP_APPBAR;
    let ok = message(ABM_NEW, &mut abd) != 0;
    if ok {
        registered().push(hwnd_to_raw(hwnd));
    }
    ok
}

/// Removes the registration and the reserved space (a no-op for unregistered windows).
pub(crate) fn unregister(hwnd: HWND) {
    if !is_registered(hwnd) {
        return;
    }
    let mut abd = data(hwnd);
    message(ABM_REMOVE, &mut abd);
    registered().retain(|h| *h != hwnd_to_raw(hwnd));
}

fn edge(position: BarPosition) -> u32 {
    match position {
        BarPosition::Top => ABE_TOP,
        BarPosition::Bottom => ABE_BOTTOM,
    }
}

/// Asks the shell where `band` may go (`ABM_QUERYPOS`) and restores the band's thickness at
/// its outer edge (the shell only moves the edge that touches other AppBars). Nothing is
/// reserved.
fn query(hwnd: HWND, position: BarPosition, band: Rect) -> APPBARDATA {
    let mut abd = data(hwnd);
    abd.uEdge = edge(position);
    abd.rc = to_win_rect(band);
    message(ABM_QUERYPOS, &mut abd);
    match position {
        BarPosition::Top => abd.rc.bottom = abd.rc.top.saturating_add(band.height),
        BarPosition::Bottom => abd.rc.top = abd.rc.bottom.saturating_sub(band.height),
    }
    abd
}

/// The band the shell would grant for `band` right now, without reserving anything.
pub(crate) fn query_pos(hwnd: HWND, position: BarPosition, band: Rect) -> Rect {
    from_win_rect(query(hwnd, position, band).rc)
}

/// Reserves `band` at the edge of the monitor (`ABM_QUERYPOS` + `ABM_SETPOS`) and returns the
/// band the shell granted (it may be moved, e.g. below a taskbar on the same edge).
pub(crate) fn set_pos(hwnd: HWND, position: BarPosition, band: Rect) -> Rect {
    let mut abd = query(hwnd, position, band);
    message(ABM_SETPOS, &mut abd);
    from_win_rect(abd.rc)
}

/// Must be sent when an AppBar receives `WM_WINDOWPOSCHANGED`.
pub(crate) fn window_pos_changed(hwnd: HWND) {
    let mut abd = data(hwnd);
    message(ABM_WINDOWPOSCHANGED, &mut abd);
}

/// Must be sent when an AppBar receives `WM_ACTIVATE`.
pub(crate) fn activate(hwnd: HWND) {
    let mut abd = data(hwnd);
    message(ABM_ACTIVATE, &mut abd);
}

/// Removes every registration of the process. Used by the panic hook and on session end; it
/// never blocks indefinitely on the registration list.
pub(crate) fn remove_all() {
    let mut list = None;
    for _ in 0..200 {
        match REGISTERED.try_lock() {
            Ok(mut guard) => {
                list = Some(std::mem::take(&mut *guard));
                break;
            }
            Err(TryLockError::Poisoned(p)) => {
                list = Some(std::mem::take(&mut *p.into_inner()));
                break;
            }
            Err(TryLockError::WouldBlock) => std::thread::yield_now(),
        }
    }
    for raw in list.unwrap_or_default() {
        let mut abd = data(raw_to_hwnd(raw));
        message(ABM_REMOVE, &mut abd);
    }
}

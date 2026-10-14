//! Small Win32 helpers shared by the platform modules.

use std::ffi::c_void;

use tessera_core::Rect;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// `HWND` as an integer, for storage in atomics and `Send` types (an `HWND` is a plain
/// identifier that is valid in every thread of the session).
pub(crate) fn hwnd_to_raw(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

/// Inverse of [`hwnd_to_raw`].
pub(crate) fn raw_to_hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Converts a Win32 rectangle.
pub(crate) fn from_win_rect(r: RECT) -> Rect {
    Rect::from_ltrb(r.left, r.top, r.right, r.bottom)
}

/// Converts to a Win32 rectangle.
pub(crate) fn to_win_rect(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

/// Signed client coordinates of a mouse message (`GET_X_LPARAM` / `GET_Y_LPARAM`).
pub(crate) fn lparam_point(lp: LPARAM) -> (i32, i32) {
    let raw = lp.0 as usize;
    (i32::from((raw & 0xFFFF) as u16 as i16), i32::from(((raw >> 16) & 0xFFFF) as u16 as i16))
}

/// Wheel distance of a `WM_MOUSEWHEEL` message (`GET_WHEEL_DELTA_WPARAM`).
pub(crate) fn wheel_delta(wp: WPARAM) -> i32 {
    i32::from(((wp.0 >> 16) & 0xFFFF) as u16 as i16)
}

/// NUL-terminated UTF-16 copy of a string.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// String from a (possibly NUL-terminated) UTF-16 buffer.
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// A kernel handle that is closed when dropped.
#[derive(Debug)]
pub(crate) struct OwnedHandle(pub(crate) HANDLE);

impl OwnedHandle {
    /// Gives up the ownership without closing the handle.
    pub(crate) fn into_raw(self) -> HANDLE {
        let handle = self.0;
        std::mem::forget(self);
        handle
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the handle is owned by this wrapper and closed exactly once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

// SAFETY: kernel handles may be used and closed from any thread.
unsafe impl Send for OwnedHandle {}

/// COM (and WinRT) initialised for the current thread in the multithreaded apartment;
/// uninitialised when dropped. Not `Send`: it must be dropped on the thread that created it.
#[derive(Debug)]
pub(crate) struct ComApartment(std::marker::PhantomData<*const ()>);

impl ComApartment {
    /// Joins the multithreaded apartment; `None` if COM cannot be initialised.
    pub(crate) fn multithreaded() -> Option<Self> {
        // SAFETY: initialises COM for this thread; paired with CoUninitialize in `Drop` (only
        // when the call succeeded, which includes S_FALSE for an already initialised thread).
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() {
            tracing::warn!("CoInitializeEx failed: {hr:?}");
            return None;
        }
        Some(Self(std::marker::PhantomData))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: paired with a successful CoInitializeEx on this thread (the type is not Send).
        unsafe { CoUninitialize() };
    }
}

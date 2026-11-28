//! Small RAII wrappers around Win32 handles shared by the platform threads.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, CreateEventW, CreateWaitableTimerExW, INFINITE,
    SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// A kernel handle closed on drop.
#[derive(Debug)]
pub(crate) struct OwnedHandle(HANDLE);

// SAFETY: kernel object handles are process wide values that may be used and closed from any
// thread; the wrapper only exposes the raw value and closes it exactly once.
unsafe impl Send for OwnedHandle {}
// SAFETY: see `Send`; waiting on or signalling a kernel object concurrently is allowed.
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    /// Takes ownership of `handle` (`None` for null or invalid handles).
    pub(crate) fn new(handle: HANDLE) -> Option<Self> {
        (!handle.is_invalid() && !handle.0.is_null()).then_some(Self(handle))
    }

    /// The raw handle (valid while `self` lives).
    pub(crate) const fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this wrapper and has not been closed yet.
        if let Err(e) = unsafe { CloseHandle(self.0) } {
            tracing::debug!("CloseHandle failed: {e}");
        }
    }
}

/// A Win32 event object.
#[derive(Debug)]
pub(crate) struct Event(OwnedHandle);

impl Event {
    /// Creates an unsignalled auto-reset event (a satisfied wait resets it).
    pub(crate) fn new() -> windows::core::Result<Self> {
        Self::create(false)
    }

    /// Creates an unsignalled manual-reset event (stays signalled once set; for "done" flags
    /// that several waits may observe).
    pub(crate) fn manual() -> windows::core::Result<Self> {
        Self::create(true)
    }

    fn create(manual_reset: bool) -> windows::core::Result<Self> {
        // SAFETY: no security attributes and no name; the returned handle is owned by `Self`.
        let handle = unsafe { CreateEventW(None, manual_reset, false, None) }?;
        OwnedHandle::new(handle).map(Self).ok_or_else(windows::core::Error::from_thread)
    }

    /// Signals the event (wakes one waiter).
    pub(crate) fn set(&self) {
        // SAFETY: the handle is a valid event handle owned by `self`.
        if let Err(e) = unsafe { SetEvent(self.0.raw()) } {
            tracing::warn!("SetEvent failed: {e}");
        }
    }

    /// Waits until the event is signalled or `timeout` passes; returns whether it was signalled.
    pub(crate) fn wait(&self, timeout: Option<Duration>) -> bool {
        let ms = timeout.map_or(INFINITE, |t| u32::try_from(t.as_millis()).unwrap_or(INFINITE - 1));
        // SAFETY: the handle is a valid event handle owned by `self`.
        unsafe { WaitForSingleObject(self.0.raw(), ms) == WAIT_OBJECT_0 }
    }

    /// The raw handle for `WaitForMultipleObjects`.
    pub(crate) const fn raw(&self) -> HANDLE {
        self.0.raw()
    }
}

/// A waitable timer used for frame pacing: high resolution where available (Windows 10 1803+),
/// a normal waitable timer otherwise.
#[derive(Debug)]
pub(crate) struct WaitableTimer {
    handle: OwnedHandle,
    /// Whether the high resolution flavour is used.
    pub(crate) high_resolution: bool,
}

impl WaitableTimer {
    /// Creates the timer (synchronization timer: auto-reset when a wait is satisfied).
    pub(crate) fn new() -> windows::core::Result<Self> {
        // SAFETY: no attributes or name; the returned handle is owned by `Self`.
        let high =
            unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) };
        if let Some(handle) = high.ok().and_then(OwnedHandle::new) {
            return Ok(Self { handle, high_resolution: true });
        }
        // SAFETY: as above, without the high resolution flag (unsupported before 1803).
        let handle = unsafe { CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0) }?;
        let handle = OwnedHandle::new(handle).ok_or_else(windows::core::Error::from_thread)?;
        Ok(Self { handle, high_resolution: false })
    }

    /// Arms the timer to fire once after `after` (rounded up to 100 ns, at least 100 ns).
    pub(crate) fn set(&self, after: Duration) -> windows::core::Result<()> {
        let ticks = i64::try_from(after.as_nanos().div_ceil(100)).unwrap_or(i64::MAX).max(1);
        // Negative due times are relative.
        let due = -ticks;
        // SAFETY: `due` outlives the call; no completion routine is used.
        unsafe { SetWaitableTimer(self.handle.raw(), &raw const due, 0, None, None, false) }
    }

    /// Disarms the timer (its signalled state is left as is).
    pub(crate) fn cancel(&self) {
        // SAFETY: the handle is a valid timer owned by `self`.
        let _ = unsafe { CancelWaitableTimer(self.handle.raw()) };
    }

    /// The raw handle for `WaitForMultipleObjects`.
    pub(crate) const fn raw(&self) -> HANDLE {
        self.handle.raw()
    }
}

/// Initializes COM (multithreaded apartment) for the current thread while alive.
#[derive(Debug)]
pub(crate) struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    /// Joins the multithreaded apartment. Fails only if COM cannot be initialized at all; a
    /// thread already in an apartment keeps it (and nothing is uninitialized on drop).
    pub(crate) fn mta() -> Result<Self, String> {
        // SAFETY: plain COM initialization of the calling thread; balanced in `Drop`.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            // S_OK and S_FALSE both need a matching CoUninitialize.
            Ok(Self { initialized: true })
        } else if hr == windows::Win32::Foundation::RPC_E_CHANGED_MODE {
            Ok(Self { initialized: false })
        } else {
            Err(format!("CoInitializeEx failed: {}", windows::core::Error::from(hr)))
        }
    }
}

impl ComGuard {
    /// Joins a single-threaded apartment (for the shell: `ShellExecuteW`). A thread already in an
    /// apartment keeps it (and nothing is uninitialized on drop).
    pub(crate) fn sta() -> Result<Self, String> {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
        // SAFETY: plain COM initialization of the calling thread; balanced in `Drop`.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if hr.is_ok() {
            Ok(Self { initialized: true })
        } else if hr == windows::Win32::Foundation::RPC_E_CHANGED_MODE {
            Ok(Self { initialized: false })
        } else {
            Err(format!("CoInitializeEx failed: {}", windows::core::Error::from(hr)))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: balances the successful CoInitializeEx of this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// `HWND` as a plain integer that can cross threads (window handles are global values; using
/// one from another thread is fine for posting messages and the DXGI calls made here).
pub(crate) fn hwnd_to_isize(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

/// Inverse of [`hwnd_to_isize`].
pub(crate) fn hwnd_from_isize(value: isize) -> HWND {
    HWND(value as *mut core::ffi::c_void)
}

/// Messages understood by the UI thread's control window.
pub(crate) mod msg {
    use super::WM_APP;

    /// The window configuration in the shared slot changed.
    pub(crate) const CONFIG: u32 = WM_APP + 1;
    /// The render thread released the window in `wParam`; it may be destroyed now.
    pub(crate) const RELEASED: u32 = WM_APP + 2;
    /// Shut down with the exit code in `wParam`.
    pub(crate) const SHUTDOWN: u32 = WM_APP + 3;
    /// Process queued events (posted by hooks and sent messages).
    pub(crate) const WAKE: u32 = WM_APP + 4;
    /// The render thread presents into the window in `wParam` with a bitblt swap chain.
    pub(crate) const BITBLT: u32 = WM_APP + 5;
    /// Status tiles with a link are drawn (`wParam` 1) or none any more (0): watch the mouse
    /// or stop watching it.
    pub(crate) const TILES: u32 = WM_APP + 6;
}

/// The UI thread's control window (0 while it does not exist).
static UI_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Publishes (or, with `None`, withdraws) the control window.
pub(crate) fn set_ui_window(hwnd: Option<HWND>) {
    UI_WINDOW.store(hwnd.map_or(0, hwnd_to_isize), Ordering::Release);
}

/// Posts a message to the UI thread's control window; returns whether it was queued.
pub(crate) fn post_to_ui(message: u32, wparam: usize, lparam: isize) -> bool {
    let raw = UI_WINDOW.load(Ordering::Acquire);
    if raw == 0 {
        return false;
    }
    // SAFETY: PostMessageW accepts any window handle; a stale one fails with an error.
    unsafe { PostMessageW(Some(hwnd_from_isize(raw)), message, WPARAM(wparam), LPARAM(lparam)) }.is_ok()
}

/// Converts a NUL terminated UTF-16 buffer (possibly without terminator) to a string.
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

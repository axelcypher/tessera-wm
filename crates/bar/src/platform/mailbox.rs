//! The hand-over point between the worker threads and the UI thread.
//!
//! Producers store their data in a shared slot and post a single `WM_APP_MAILBOX` message to
//! the controller window; further posts are suppressed until the UI thread has drained the
//! slot. Only the newest value per kind is kept (newest snapshot, newest reading per source,
//! newest configuration), so a burst of updates costs one wake-up of the UI thread.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tessera_config::LoadedConfig;
use tessera_core::StateSnapshot;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::util::raw_to_hwnd;
use crate::sources::{SourceKey, SourceUpdate};

/// Posted to the controller window when the mailbox has content.
pub(crate) const WM_APP_MAILBOX: u32 = WM_APP + 1;

/// Everything waiting for the UI thread.
#[derive(Debug, Default)]
pub(crate) struct Pending {
    /// `Some(None)`: the daemon disconnected; `Some(Some(_))`: a new state.
    pub(crate) snapshot: Option<Option<Box<StateSnapshot>>>,
    /// Newest reading per source.
    pub(crate) sources: HashMap<SourceKey, SourceUpdate>,
    /// Result of a configuration reload.
    pub(crate) config: Option<Result<Box<LoadedConfig>, String>>,
    /// Exit code and reason of a requested shutdown.
    pub(crate) quit: Option<(u8, String)>,
}

/// See the [module documentation](self).
#[derive(Debug, Default)]
pub(crate) struct Mailbox {
    target: AtomicIsize,
    pending: Mutex<Pending>,
    posted: AtomicBool,
    /// Set by the panic hook (lock free, so that it works whatever the panicking thread holds).
    panicked: AtomicBool,
}

impl Mailbox {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Sets the window that receives `WM_APP_MAILBOX` and delivers anything already pending.
    pub(crate) fn set_target(&self, hwnd: windows::Win32::Foundation::HWND) {
        self.target.store(super::util::hwnd_to_raw(hwnd), Ordering::Release);
        self.notify();
    }

    fn lock(&self) -> MutexGuard<'_, Pending> {
        // A panic while holding the lock cannot leave `Pending` inconsistent (every update is
        // a single assignment), so a poisoned lock is still usable.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wakes the UI thread unless a wake-up is already pending.
    fn notify(&self) {
        if self.posted.swap(true, Ordering::AcqRel) {
            return;
        }
        let target = self.target.load(Ordering::Acquire);
        if target == 0 {
            // Not ready yet; `set_target` delivers it.
            self.posted.store(false, Ordering::Release);
            return;
        }
        // SAFETY: posting a message has no memory safety preconditions; a stale or destroyed
        // window only makes the call fail.
        if unsafe { PostMessageW(Some(raw_to_hwnd(target)), WM_APP_MAILBOX, WPARAM(0), LPARAM(0)) }.is_err() {
            // The queue is full or the window is gone: allow the next producer to retry.
            self.posted.store(false, Ordering::Release);
        }
    }

    /// Hands over a new window manager state (`None`: disconnected).
    pub(crate) fn post_snapshot(&self, snapshot: Option<StateSnapshot>) {
        self.lock().snapshot = Some(snapshot.map(Box::new));
        self.notify();
    }

    /// Hands over a source reading.
    pub(crate) fn post_source(&self, update: SourceUpdate) {
        self.lock().sources.insert(update.key(), update);
        self.notify();
    }

    /// Hands over a reloaded configuration.
    pub(crate) fn post_config(&self, config: Result<Box<LoadedConfig>, String>) {
        self.lock().config = Some(config);
        self.notify();
    }

    /// Asks the UI thread to exit. The first request wins.
    pub(crate) fn request_quit(&self, code: u8, reason: impl Into<String>) {
        {
            let mut p = self.lock();
            if p.quit.is_none() {
                p.quit = Some((code, reason.into()));
            }
        }
        self.notify();
    }

    /// Asks the UI thread to exit with [`super::exit::FAILURE`] after a panic. Lock free: the
    /// panicking thread may hold the mailbox lock.
    pub(crate) fn signal_panic(&self) {
        self.panicked.store(true, Ordering::Release);
        let target = self.target.load(Ordering::Acquire);
        if target != 0 {
            // SAFETY: posting a message has no memory safety preconditions.
            let _ = unsafe { PostMessageW(Some(raw_to_hwnd(target)), WM_APP_MAILBOX, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Takes everything pending (UI thread).
    pub(crate) fn take(&self) -> Pending {
        // Clear the flag first: a producer that adds data after this point posts again.
        self.posted.store(false, Ordering::Release);
        let mut pending = std::mem::take(&mut *self.lock());
        if self.panicked.load(Ordering::Acquire) {
            pending.quit = Some((super::exit::FAILURE, "a thread panicked".to_owned()));
        }
        pending
    }
}

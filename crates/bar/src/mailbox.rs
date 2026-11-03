//! The hand-over point between the worker threads and the UI thread.
//!
//! Producers store their data in a shared slot and wake the UI thread through a [`Wake`]
//! implementation (on Windows: one `PostMessageW` to the controller window). Further wake-ups
//! are suppressed until the UI thread has drained the slot with [`Mailbox::take`]. Only the
//! newest value per kind is kept (newest snapshot, newest reading per source, newest
//! configuration), so a burst of updates costs one wake-up of the UI thread.
//!
//! Ordering: [`Mailbox::take`] clears the "posted" flag *before* it takes the data, and a
//! producer stores its data *before* it tests the flag. A producer that adds data after the
//! flag was cleared therefore wakes the UI thread again; data added before is taken. Nothing is
//! lost and no wake-up is sent while one is already pending.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tessera_config::LoadedConfig;
use tessera_core::StateSnapshot;

use crate::sources::{SourceKey, SourceUpdate};

/// Exit code of a quit request after a panic (see `platform::exit::FAILURE`).
pub const PANIC_EXIT_CODE: u8 = 1;

/// Wakes the consumer of a [`Mailbox`].
pub trait Wake {
    /// Delivers one wake-up. Returns `false` if it could not be delivered (no target yet, a
    /// full message queue); the mailbox then lets the next producer try again.
    fn wake(&self) -> bool;
}

/// Connection state of the window manager daemon, as far as the bar knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WmStatus {
    /// No connection attempt has finished yet (the bar just started).
    #[default]
    Connecting,
    /// Connected; snapshots arrive.
    Connected,
    /// The daemon is not running (or refused the connection).
    Offline,
}

/// Everything waiting for the UI thread.
#[derive(Debug, Default)]
pub struct Pending {
    /// `Some(None)`: the daemon disconnected; `Some(Some(_))`: a new state.
    pub snapshot: Option<Option<Box<StateSnapshot>>>,
    /// The newest connection status of the daemon, if it changed.
    pub status: Option<WmStatus>,
    /// Newest reading per source.
    pub sources: HashMap<SourceKey, SourceUpdate>,
    /// Result of a configuration reload.
    pub config: Option<Result<Box<LoadedConfig>, String>>,
    /// Exit code and reason of a requested shutdown.
    pub quit: Option<(u8, String)>,
    /// Program icons of the taskbar, in the order they were loaded.
    pub icons: Vec<crate::taskbar::TaskIcon>,
}

impl Pending {
    /// Whether nothing is pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.snapshot.is_none()
            && self.status.is_none()
            && self.sources.is_empty()
            && self.config.is_none()
            && self.quit.is_none()
            && self.icons.is_empty()
    }
}

/// See the [module documentation](self).
#[derive(Debug, Default)]
pub struct Mailbox<W> {
    waker: W,
    pending: Mutex<Pending>,
    posted: AtomicBool,
    /// Set by the panic hook (lock free, so that it works whatever the panicking thread holds).
    panicked: AtomicBool,
}

impl<W: Wake> Mailbox<W> {
    /// Creates an empty mailbox that wakes its consumer with `waker`.
    pub fn new(waker: W) -> Self {
        Self {
            waker,
            pending: Mutex::new(Pending::default()),
            posted: AtomicBool::new(false),
            panicked: AtomicBool::new(false),
        }
    }

    /// The waker (e.g. to set the target window once it exists).
    pub const fn waker(&self) -> &W {
        &self.waker
    }

    fn lock(&self) -> MutexGuard<'_, Pending> {
        // A panic while holding the lock cannot leave `Pending` inconsistent (every update is
        // a single assignment), so a poisoned lock is still usable.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wakes the consumer unless a wake-up is already pending. Also used after the waker became
    /// able to deliver (the target window was created) to deliver what is already pending.
    pub fn notify(&self) {
        if self.posted.swap(true, Ordering::AcqRel) {
            return;
        }
        if !self.waker.wake() {
            // Not deliverable now: allow the next producer (or `notify`) to retry.
            self.posted.store(false, Ordering::Release);
        }
    }

    /// Hands over a new window manager state (`None`: disconnected).
    pub fn post_snapshot(&self, snapshot: Option<StateSnapshot>) {
        self.lock().snapshot = Some(snapshot.map(Box::new));
        self.notify();
    }

    /// Hands over a change of the daemon's connection status.
    pub fn post_status(&self, status: WmStatus) {
        self.lock().status = Some(status);
        self.notify();
    }

    /// Hands over a source reading. A newer reading of the same source replaces an older one
    /// that was not taken yet.
    pub fn post_source(&self, update: SourceUpdate) {
        self.lock().sources.insert(update.key(), update);
        self.notify();
    }

    /// Hands over a reloaded configuration.
    pub fn post_config(&self, config: Result<Box<LoadedConfig>, String>) {
        self.lock().config = Some(config);
        self.notify();
    }

    /// Hands over a loaded program icon of the taskbar.
    pub fn post_icon(&self, icon: crate::taskbar::TaskIcon) {
        self.lock().icons.push(icon);
        self.notify();
    }

    /// Asks the consumer to exit. The first request wins.
    pub fn request_quit(&self, code: u8, reason: impl Into<String>) {
        {
            let mut p = self.lock();
            if p.quit.is_none() {
                p.quit = Some((code, reason.into()));
            }
        }
        self.notify();
    }

    /// Asks the consumer to exit with [`PANIC_EXIT_CODE`] after a panic. Lock free: the
    /// panicking thread may hold the mailbox lock. Always tries to wake the consumer (a
    /// pending wake-up may have been consumed already without the flag being seen).
    pub fn signal_panic(&self) {
        self.panicked.store(true, Ordering::Release);
        let _ = self.waker.wake();
    }

    /// Takes everything pending (consumer side).
    pub fn take(&self) -> Pending {
        // Clear the flag first: a producer that adds data after this point wakes again.
        self.posted.store(false, Ordering::Release);
        let mut pending = std::mem::take(&mut *self.lock());
        if self.panicked.load(Ordering::Acquire) {
            pending.quit = Some((PANIC_EXIT_CODE, "a thread panicked".to_owned()));
        }
        pending
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// Counts wake-ups; refuses them while `deliverable` is false.
    #[derive(Debug, Default)]
    struct Counter {
        wakes: AtomicUsize,
        refuse: AtomicBool,
    }

    impl Wake for Counter {
        fn wake(&self) -> bool {
            if self.refuse.load(Ordering::SeqCst) {
                return false;
            }
            self.wakes.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    fn wakes(m: &Mailbox<Counter>) -> usize {
        m.waker().wakes.load(Ordering::SeqCst)
    }

    #[test]
    fn bursts_coalesce_into_one_wake_up_with_the_newest_values() {
        let m = Mailbox::new(Counter::default());
        for v in 0..10 {
            m.post_source(SourceUpdate::Cpu(v as f32));
        }
        m.post_source(SourceUpdate::Memory(crate::metrics::MemoryInfo { total: 2, available: 1 }));
        m.post_snapshot(None);
        m.post_snapshot(Some(StateSnapshot::default()));
        assert_eq!(wakes(&m), 1, "one wake-up for the whole burst");
        let p = m.take();
        assert_eq!(p.sources.len(), 2);
        assert_eq!(p.sources[&SourceKey::Cpu], SourceUpdate::Cpu(9.0), "the newest reading wins");
        assert!(matches!(p.snapshot, Some(Some(_))), "the newest snapshot wins");
        assert!(m.take().is_empty(), "taken once");
        // After taking, the next post wakes again.
        m.post_status(WmStatus::Offline);
        assert_eq!(wakes(&m), 2);
        assert_eq!(m.take().status, Some(WmStatus::Offline));
    }

    #[test]
    fn undeliverable_wake_ups_are_retried() {
        let m = Mailbox::new(Counter::default());
        m.waker().refuse.store(true, Ordering::SeqCst);
        m.post_source(SourceUpdate::ClockTick);
        assert_eq!(wakes(&m), 0);
        // The target appears: the next notify delivers what is pending.
        m.waker().refuse.store(false, Ordering::SeqCst);
        m.notify();
        assert_eq!(wakes(&m), 1);
        assert_eq!(m.take().sources.len(), 1);
    }

    #[test]
    fn the_first_quit_request_wins_and_panics_override() {
        let m = Mailbox::new(Counter::default());
        m.request_quit(0, "first");
        m.request_quit(3, "second");
        assert_eq!(m.take().quit, Some((0, "first".to_owned())));
        m.signal_panic();
        let p = m.take();
        assert_eq!(p.quit.map(|q| q.0), Some(PANIC_EXIT_CODE));
        assert!(wakes(&m) >= 2, "a panic always wakes");
    }

    #[test]
    fn concurrent_producers_never_lose_data_or_wake_twice_per_drain() {
        let m = Arc::new(Mailbox::new(Counter::default()));
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let m = Arc::clone(&m);
                std::thread::spawn(move || {
                    for i in 0..500 {
                        m.post_source(SourceUpdate::Custom { widget: format!("w{t}"), output: Some(i.to_string()) });
                    }
                })
            })
            .collect();
        let mut takes = 0;
        let mut seen = std::collections::HashMap::new();
        while threads.iter().any(|t| !t.is_finished()) {
            let p = m.take();
            takes += 1;
            for (k, v) in p.sources {
                seen.insert(k, v);
            }
        }
        for t in threads {
            t.join().unwrap();
        }
        for (k, v) in m.take().sources {
            seen.insert(k, v);
        }
        assert_eq!(seen.len(), 4);
        for t in 0..4 {
            let key = SourceKey::Custom(format!("w{t}"));
            assert_eq!(seen[&key], SourceUpdate::Custom { widget: format!("w{t}"), output: Some("499".into()) });
        }
        // No wake-up is sent while one is pending: at most one per take, plus the first.
        assert!(wakes(&m) <= takes + 2, "{} wake-ups for {takes} takes", wakes(&m));
        assert!(wakes(&m) >= 1);
    }
}

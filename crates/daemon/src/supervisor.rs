//! Supervision of the companion processes (the bar and the FX service).
//!
//! A companion that crashes is restarted with exponential backoff. A companion that exits with
//! code `0` stopped on purpose (for example because it was disabled in the configuration) and is
//! only started again when the configuration changes.

use crate::platform::Companion;

/// Backoff after the first crash.
const INITIAL_BACKOFF_MS: u64 = 1_000;
/// Upper bound of the backoff.
const MAX_BACKOFF_MS: u64 = 60_000;
/// A companion that ran at least this long is considered healthy again.
const HEALTHY_AFTER_MS: u64 = 60_000;

/// Lifecycle of one companion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Not wanted (disabled in the configuration) or stopped on purpose.
    Stopped,
    /// Running since the given time.
    Running {
        /// Start time in milliseconds.
        since_ms: u64,
    },
    /// Crashed; restart at the given time.
    Backoff {
        /// Restart time in milliseconds.
        until_ms: u64,
    },
}

/// What the supervisor wants the caller to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Nothing to do.
    None,
    /// Start the process now.
    Start,
    /// Check again at the given time.
    RetryAt(u64),
}

/// Restart policy and process handle of one companion.
pub struct Supervised {
    /// Program name (`tessera-bar`, `tessera-fx`).
    pub name: &'static str,
    state: State,
    failures: u32,
    wanted: bool,
    child: Option<Box<dyn Companion>>,
}

impl std::fmt::Debug for Supervised {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supervised")
            .field("name", &self.name)
            .field("state", &self.state)
            .field("failures", &self.failures)
            .field("wanted", &self.wanted)
            .field("pid", &self.child.as_ref().map(|c| c.id()))
            .finish()
    }
}

impl Supervised {
    /// A companion that is not running yet.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self { name, state: State::Stopped, failures: 0, wanted: false, child: None }
    }

    /// Current state.
    #[must_use]
    pub const fn state(&self) -> State {
        self.state
    }

    /// Process id while running.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }

    /// Declares whether the companion should run (from the configuration). Returns what to do.
    pub fn set_wanted(&mut self, wanted: bool, now_ms: u64) -> Action {
        self.wanted = wanted;
        if !wanted {
            if let State::Backoff { .. } = self.state {
                self.state = State::Stopped;
            }
            // A running companion follows the configuration itself (it watches the same file);
            // it is not killed so that it can shut down cleanly.
            return Action::None;
        }
        match self.state {
            State::Stopped => {
                self.failures = 0;
                Action::Start
            }
            State::Running { .. } => Action::None,
            State::Backoff { until_ms } if until_ms <= now_ms => Action::Start,
            State::Backoff { until_ms } => Action::RetryAt(until_ms),
        }
    }

    /// Records a successful start.
    pub fn started(&mut self, child: Box<dyn Companion>, now_ms: u64) {
        tracing::info!(companion = self.name, pid = child.id(), "companion started");
        self.child = Some(child);
        self.state = State::Running { since_ms: now_ms };
    }

    /// Records a failed start (e.g. the executable is missing).
    pub fn start_failed(&mut self, now_ms: u64) -> Action {
        self.crashed(now_ms)
    }

    /// Polls the process. Returns what to do next.
    pub fn poll(&mut self, now_ms: u64) -> Action {
        match self.state {
            State::Running { since_ms } => {
                let exit = match self.child.as_mut().map(|c| c.try_wait()) {
                    Some(Ok(code)) => code,
                    Some(Err(e)) => {
                        tracing::warn!(companion = self.name, error = %e, "cannot query companion process");
                        None
                    }
                    None => Some(-1),
                };
                let Some(code) = exit else {
                    if now_ms.saturating_sub(since_ms) >= HEALTHY_AFTER_MS {
                        self.failures = 0;
                    }
                    return Action::None;
                };
                self.child = None;
                if code == 0 {
                    tracing::info!(companion = self.name, "companion exited");
                    self.state = State::Stopped;
                    return Action::None;
                }
                tracing::warn!(companion = self.name, code, "companion exited unexpectedly");
                if now_ms.saturating_sub(since_ms) >= HEALTHY_AFTER_MS {
                    self.failures = 0;
                }
                self.crashed(now_ms)
            }
            State::Backoff { until_ms } if self.wanted && until_ms <= now_ms => Action::Start,
            State::Backoff { until_ms } if self.wanted => Action::RetryAt(until_ms),
            _ => Action::None,
        }
    }

    fn crashed(&mut self, now_ms: u64) -> Action {
        let backoff = INITIAL_BACKOFF_MS.saturating_mul(1 << self.failures.min(16)).min(MAX_BACKOFF_MS);
        self.failures = self.failures.saturating_add(1);
        let until_ms = now_ms + backoff;
        self.state = State::Backoff { until_ms };
        if self.wanted { Action::RetryAt(until_ms) } else { Action::None }
    }

    /// Terminates the process (used for "restart companions").
    pub fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            tracing::info!(companion = self.name, "stopping companion");
            c.kill();
        }
        self.state = State::Stopped;
        self.failures = 0;
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Option<i32>>>);

    impl Companion for Fake {
        fn try_wait(&mut self) -> io::Result<Option<i32>> {
            Ok(*self.0.lock().unwrap())
        }
        fn kill(&mut self) {
            *self.0.lock().unwrap() = Some(-1);
        }
        fn id(&self) -> u32 {
            42
        }
    }

    #[test]
    fn crash_backoff_grows_and_resets_after_healthy_run() {
        let mut s = Supervised::new("tessera-bar");
        assert_eq!(s.set_wanted(true, 0), Action::Start);
        let exit = Fake::default();
        s.started(Box::new(exit.clone()), 0);
        assert_eq!(s.poll(10), Action::None);

        *exit.0.lock().unwrap() = Some(3);
        assert_eq!(s.poll(100), Action::RetryAt(1_100));
        assert_eq!(s.poll(500), Action::RetryAt(1_100));
        assert_eq!(s.poll(1_100), Action::Start);

        let exit = Fake::default();
        s.started(Box::new(exit.clone()), 1_100);
        *exit.0.lock().unwrap() = Some(3);
        assert_eq!(s.poll(1_200), Action::RetryAt(3_200), "second crash doubles the backoff");

        // A long healthy run resets the backoff.
        let exit = Fake::default();
        s.started(Box::new(exit.clone()), 3_200);
        assert_eq!(s.poll(3_200 + HEALTHY_AFTER_MS), Action::None);
        *exit.0.lock().unwrap() = Some(3);
        assert_eq!(s.poll(3_300 + HEALTHY_AFTER_MS), Action::RetryAt(4_300 + HEALTHY_AFTER_MS));
    }

    #[test]
    fn backoff_is_capped() {
        let mut s = Supervised::new("tessera-fx");
        s.set_wanted(true, 0);
        let mut last = Action::None;
        for _ in 0..40 {
            last = s.start_failed(0);
        }
        assert_eq!(last, Action::RetryAt(MAX_BACKOFF_MS));
    }

    #[test]
    fn clean_exit_is_not_restarted_until_wanted_again() {
        let mut s = Supervised::new("tessera-bar");
        s.set_wanted(true, 0);
        let exit = Fake::default();
        s.started(Box::new(exit.clone()), 0);
        *exit.0.lock().unwrap() = Some(0);
        assert_eq!(s.poll(10), Action::None);
        assert_eq!(s.state(), State::Stopped);
        assert_eq!(s.poll(100_000), Action::None);
        // A configuration reload asks again.
        assert_eq!(s.set_wanted(true, 100_000), Action::Start);
    }

    #[test]
    fn unwanted_companions_are_not_restarted() {
        let mut s = Supervised::new("tessera-bar");
        s.set_wanted(true, 0);
        s.started(Box::new(Fake(Arc::new(Mutex::new(Some(1))))), 0);
        assert!(matches!(s.poll(1), Action::RetryAt(_)));
        assert_eq!(s.set_wanted(false, 2), Action::None);
        assert_eq!(s.poll(1_000_000), Action::None);
        assert_eq!(s.state(), State::Stopped);
    }
}

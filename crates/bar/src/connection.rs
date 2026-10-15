//! What the bar tells about its connection to the window manager daemon: the status shown by
//! the window manager widgets ([`WmStatus`]) and the log lines.
//!
//! The IPC thread retries every few seconds for as long as the bar runs. A permanent problem
//! (the daemon is not running, an incompatible protocol, a pipe the user may not open) would
//! otherwise write the same line every few seconds, so only *changes* are logged (P4-N6):
//! the same failure repeated is silent until something else happened in between.

use crate::mailbox::WmStatus;

/// The outcome of one connection attempt (or of a connection that ended).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionEvent {
    /// Connected and subscribed.
    Connected,
    /// The daemon closed the connection normally (it is stopping or restarting).
    Closed,
    /// The daemon's pipe does not exist.
    NotRunning,
    /// The attempt or the connection failed.
    Failed {
        /// The connection had been established before it failed.
        connected: bool,
        /// What went wrong.
        error: String,
    },
}

/// Severity of a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Normal operation.
    Info,
    /// Something is wrong.
    Warn,
}

/// What to do after an event.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// A line to log.
    pub log: Option<(Level, String)>,
    /// The new status, if it changed.
    pub status: Option<WmStatus>,
}

/// See the [module documentation](self).
#[derive(Debug, Clone, Default)]
pub struct ConnectionLog {
    last: Option<ConnectionEvent>,
    status: WmStatus,
}

impl ConnectionLog {
    /// Creates the log for a bar that has not tried to connect yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The current status.
    #[must_use]
    pub const fn status(&self) -> WmStatus {
        self.status
    }

    /// Records an event. A connection that ended (closed or failed after it was established)
    /// keeps the status at [`WmStatus::Connecting`] until the next attempt decided, so that a
    /// quick daemon restart does not flash the "offline" label.
    pub fn observe(&mut self, event: ConnectionEvent) -> Outcome {
        let repeated = self.last.as_ref() == Some(&event);
        let (status, log) = match &event {
            ConnectionEvent::Connected => {
                (WmStatus::Connected, Some((Level::Info, "connected to the window manager daemon".to_owned())))
            }
            ConnectionEvent::Closed => {
                (WmStatus::Connecting, Some((Level::Info, "the daemon closed the connection".to_owned())))
            }
            ConnectionEvent::NotRunning => (
                WmStatus::Offline,
                Some((
                    Level::Info,
                    format!(
                        "the window manager daemon is not running{}; waiting for it",
                        tessera_ipc::namespace_note()
                    ),
                )),
            ),
            ConnectionEvent::Failed { connected, error } => (
                if *connected { WmStatus::Connecting } else { WmStatus::Offline },
                Some((
                    Level::Warn,
                    format!("daemon connection failed: {error} (retrying; repeats of this error are not logged)"),
                )),
            ),
        };
        let changed = status != self.status;
        self.status = status;
        self.last = Some(event);
        Outcome { log: if repeated { None } else { log }, status: changed.then_some(status) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(error: &str) -> ConnectionEvent {
        ConnectionEvent::Failed { connected: false, error: error.to_owned() }
    }

    #[test]
    fn repeated_failures_are_logged_once() {
        let mut log = ConnectionLog::new();
        let first = log.observe(failed("protocol mismatch"));
        assert_eq!(first.log.map(|l| l.0), Some(Level::Warn));
        assert_eq!(first.status, Some(WmStatus::Offline));
        for _ in 0..1000 {
            assert_eq!(log.observe(failed("protocol mismatch")), Outcome::default(), "17 000 lines a day before");
        }
        // Another error is logged again, and so is the first one after it.
        assert!(log.observe(failed("access denied")).log.is_some());
        assert!(log.observe(failed("protocol mismatch")).log.is_some());
    }

    #[test]
    fn status_transitions() {
        let mut log = ConnectionLog::new();
        assert_eq!(log.status(), WmStatus::Connecting);
        let o = log.observe(ConnectionEvent::NotRunning);
        assert_eq!(o.status, Some(WmStatus::Offline));
        assert!(o.log.is_some());
        assert_eq!(log.observe(ConnectionEvent::NotRunning), Outcome::default());
        let o = log.observe(ConnectionEvent::Connected);
        assert_eq!((o.status, o.log.map(|l| l.0)), (Some(WmStatus::Connected), Some(Level::Info)));
        // A closed connection reconnects without showing "offline" first.
        assert_eq!(log.observe(ConnectionEvent::Closed).status, Some(WmStatus::Connecting));
        assert_eq!(log.observe(ConnectionEvent::Connected).status, Some(WmStatus::Connected));
        let o = log.observe(ConnectionEvent::Failed { connected: true, error: "broken pipe".into() });
        assert_eq!(o.status, Some(WmStatus::Connecting));
        assert_eq!(log.observe(ConnectionEvent::NotRunning).status, Some(WmStatus::Offline));
    }
}

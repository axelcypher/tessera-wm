//! The control logic of the media thread that does not need WinRT: the requests it handles,
//! how bursts of session events are coalesced, and when the current session must be
//! subscribed again.
//!
//! The media thread re-reads the session after every event. A track change raises several
//! events within a few milliseconds, so the events that arrive within a short window are folded
//! into one re-read ([`fold`]); requests that are not events (play/pause, ...) are kept in
//! order. The safety-net poll compares the session Windows reports as current with the one
//! the thread is subscribed to ([`session_switched`], P4-M2), so a new session is picked up
//! even when `CurrentSessionChanged` is never raised (which some players cause, and which a
//! failed event registration would cause too).

use std::time::Duration;

/// Requests to the media thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCmd {
    /// Toggle play/pause of the current session.
    PlayPause,
    /// Next track.
    Next,
    /// Previous track.
    Previous,
    /// Change the safety-net poll interval.
    Interval(Duration),
    /// The properties or the playback state of the session changed (from an event handler).
    Changed,
    /// The current session or the list of sessions changed (from an event handler).
    SessionChanged,
    /// Pause (nobody can see the bar: no session queries, no safety-net poll) or resume (and
    /// read the session again).
    Pause(bool),
    /// Unregister the event handlers and end the thread.
    Stop,
}

impl MediaCmd {
    /// Whether the request comes from an event handler.
    #[must_use]
    pub const fn is_event(self) -> bool {
        matches!(self, Self::Changed | Self::SessionChanged)
    }
}

/// The result of folding a burst of requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Burst {
    /// The session must be looked up (and subscribed) again.
    pub session_changed: bool,
    /// The session must be read again.
    pub changed: bool,
    /// Requests that are not events, in order (after a [`MediaCmd::Stop`] nothing follows).
    pub commands: Vec<MediaCmd>,
    /// The last pause request of the burst, if any.
    pub pause: Option<bool>,
    /// The thread must end.
    pub stop: bool,
}

/// Folds `first` and the requests that arrived within the coalescing window.
#[must_use]
pub fn fold(first: MediaCmd, rest: impl IntoIterator<Item = MediaCmd>) -> Burst {
    let mut burst = Burst::default();
    for cmd in std::iter::once(first).chain(rest) {
        match cmd {
            MediaCmd::Changed => burst.changed = true,
            MediaCmd::SessionChanged => burst.session_changed = true,
            MediaCmd::Pause(paused) => burst.pause = Some(paused),
            MediaCmd::Stop => {
                burst.stop = true;
                break;
            }
            other => burst.commands.push(other),
        }
    }
    burst
}

/// Whether the session Windows reports as current (`current`, its `SourceAppUserModelId`) is
/// another one than the subscribed session (`subscribed`). `None` means no session; an empty
/// id counts as no session.
#[must_use]
pub fn session_switched(subscribed: Option<&str>, current: Option<&str>) -> bool {
    let norm = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_ascii_lowercase);
    norm(subscribed) != norm(current)
}

/// Shortest safety-net poll interval (events deliver the changes).
pub const MIN_RESYNC: Duration = Duration::from_secs(15);

/// The safety-net poll interval for a widget interval.
#[must_use]
pub fn resync_interval(interval: Duration) -> Duration {
    interval.max(MIN_RESYNC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_of_events_become_one_reread() {
        let b = fold(MediaCmd::Changed, [MediaCmd::Changed, MediaCmd::Changed]);
        assert_eq!(b, Burst { changed: true, ..Burst::default() });
        let b = fold(MediaCmd::Changed, [MediaCmd::SessionChanged, MediaCmd::Changed]);
        assert!(b.session_changed && b.changed && b.commands.is_empty());
    }

    #[test]
    fn requests_inside_a_burst_keep_their_order_and_stop_ends_it() {
        let b = fold(MediaCmd::Changed, [MediaCmd::PlayPause, MediaCmd::Changed, MediaCmd::Next]);
        assert_eq!(b.commands, [MediaCmd::PlayPause, MediaCmd::Next]);
        let b = fold(MediaCmd::SessionChanged, [MediaCmd::Previous, MediaCmd::Stop, MediaCmd::Next]);
        assert!(b.stop && b.session_changed);
        assert_eq!(b.commands, [MediaCmd::Previous], "nothing after stop");
        assert!(fold(MediaCmd::Stop, []).stop);
        let b = fold(MediaCmd::Interval(Duration::from_secs(20)), []);
        assert_eq!(b.commands, [MediaCmd::Interval(Duration::from_secs(20))]);
        assert!(MediaCmd::Changed.is_event() && !MediaCmd::PlayPause.is_event());
    }

    /// V2-N18: the last pause request of a burst counts; it is no command for the session.
    #[test]
    fn pause_requests_are_folded() {
        let b = fold(MediaCmd::Pause(true), [MediaCmd::Changed, MediaCmd::Pause(false), MediaCmd::Pause(true)]);
        assert_eq!(b.pause, Some(true));
        assert!(b.changed && b.commands.is_empty());
        assert_eq!(fold(MediaCmd::Changed, []).pause, None);
        assert!(!MediaCmd::Pause(true).is_event());
    }

    #[test]
    fn session_identity() {
        assert!(!session_switched(None, None));
        assert!(session_switched(None, Some("Spotify.exe")), "a session appeared without an event (P4-M2)");
        assert!(session_switched(Some("Spotify.exe"), None), "the session ended");
        assert!(session_switched(Some("Spotify.exe"), Some("chrome")));
        assert!(!session_switched(Some("Spotify.exe"), Some("spotify.exe ")));
        assert!(!session_switched(Some(""), None), "an empty id is no session");
        assert_eq!(resync_interval(Duration::from_secs(1)), MIN_RESYNC);
        assert_eq!(resync_interval(Duration::from_secs(60)), Duration::from_secs(60));
    }
}

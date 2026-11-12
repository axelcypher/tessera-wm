//! The media source: the current Windows media session ("System Media Transport Controls")
//! via WinRT, on a dedicated MTA thread — never on the UI thread.
//!
//! The thread subscribes to `CurrentSessionChanged` and `SessionsChanged` of the session
//! manager and to `MediaPropertiesChanged` / `PlaybackInfoChanged` of the current session. The
//! event handlers run on WinRT threads and only send a signal to this thread, which then
//! re-reads the session (bursts of events are coalesced, see [`crate::media::fold`]).
//!
//! A slow poll at the widget's interval (at least [`crate::media::MIN_RESYNC`]) is the safety
//! net for players that do not raise events reliably and for a failed event registration: it
//! asks the manager for the current session again and subscribes to it when it is another one
//! than the subscribed session (compared by `SourceAppUserModelId`, P4-M2) or when the
//! subscribed session can no longer be read.
//!
//! Every asynchronous WinRT call is awaited with a timeout and cancelled when it expires, so an
//! unresponsive media application cannot hang the thread. Only changed information is posted to
//! the UI thread. While nobody can see the bar (session locked, display off) the thread neither
//! reads nor polls the session; it catches up when it is resumed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows_core::RuntimeType;
use windows_future::IAsyncOperation;

use super::mailbox::Mailbox;
use super::util::ComApartment;
pub(crate) use crate::media::MediaCmd;
use crate::media::{fold, resync_interval, session_switched};
use crate::metrics::{MediaInfo, PlaybackState};
use crate::sources::SourceUpdate;

/// Longest wait for a WinRT operation.
const OP_TIMEOUT: Duration = Duration::from_secs(3);
/// Delay before retrying when the session manager is unavailable.
const MANAGER_RETRY: Duration = Duration::from_secs(30);
/// Events arriving within this window are handled with one query.
const COALESCE: Duration = Duration::from_millis(50);

/// Handle of the media thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Media {
    tx: Sender<MediaCmd>,
}

impl Media {
    /// Starts the thread, paused if `paused` (nobody can see the bar).
    pub(crate) fn spawn(mailbox: Arc<Mailbox>, interval: Duration, paused: bool) -> std::io::Result<Self> {
        // Bounded: event handlers use `try_send` and a full queue already guarantees a query.
        let (tx, rx) = crossbeam_channel::bounded(64);
        let events = tx.clone();
        super::spawn_worker("tessera-bar-media", Arc::clone(&mailbox), move || {
            run(&mailbox, &rx, &events, interval, paused);
        })?;
        Ok(Self { tx })
    }

    /// Sends a request (never blocks; requests beyond a full queue are dropped).
    pub(crate) fn send(&self, cmd: MediaCmd) {
        if self.tx.try_send(cmd).is_err() {
            tracing::debug!("media request {cmd:?} dropped");
        }
    }

    /// Pauses or resumes the thread. Waits briefly if the queue is full: the request must
    /// arrive, and the thread drains the queue quickly.
    pub(crate) fn pause(&self, paused: bool) {
        if self.tx.send_timeout(MediaCmd::Pause(paused), Duration::from_millis(200)).is_err() {
            tracing::debug!(paused, "the media thread did not take the pause request");
        }
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        // The event handlers hold senders too, so dropping ours does not disconnect the channel.
        // Waits briefly if the queue is full: Stop must arrive, and the thread drains it quickly.
        let _ = self.tx.send_timeout(MediaCmd::Stop, Duration::from_millis(200));
    }
}

/// Waits for a WinRT operation for at most `timeout`; cancels it on timeout.
pub(super) fn wait<T>(op: &IAsyncOperation<T>, timeout: Duration) -> Option<T>
where
    T: RuntimeType + Send + 'static,
{
    let (tx, rx) = crossbeam_channel::bounded(1);
    if let Err(e) = op.when(move |result| {
        let _ = tx.send(result);
    }) {
        tracing::debug!("cannot wait for a media operation: {e}");
        return None;
    }
    match rx.recv_timeout(timeout) {
        Ok(Ok(value)) => Some(value),
        Ok(Err(e)) => {
            tracing::debug!("media operation failed: {e}");
            None
        }
        Err(_) => {
            tracing::debug!("media operation timed out");
            let _ = op.Cancel();
            None
        }
    }
}

/// The session manager with its `CurrentSessionChanged` and `SessionsChanged` registrations.
struct ManagerSub {
    manager: Manager,
    current: Option<i64>,
    sessions: Option<i64>,
}

impl ManagerSub {
    fn new(events: &Sender<MediaCmd>) -> Option<Self> {
        let manager = match Manager::RequestAsync() {
            Ok(op) => wait(&op, OP_TIMEOUT)?,
            Err(e) => {
                tracing::info!("the media session manager is not available: {e}");
                return None;
            }
        };
        let tx = events.clone();
        let current = manager
            .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.try_send(MediaCmd::SessionChanged);
                Ok(())
            }))
            .map_err(|e| tracing::debug!("current session changes are only polled: {e}"))
            .ok();
        let tx = events.clone();
        let sessions = manager
            .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.try_send(MediaCmd::SessionChanged);
                Ok(())
            }))
            .map_err(|e| tracing::debug!("session list changes are only polled: {e}"))
            .ok();
        Some(Self { manager, current, sessions })
    }

    /// The `SourceAppUserModelId` of the session Windows reports as current.
    fn current_id(&self) -> Option<String> {
        // No session is reported as an error (a null object).
        let session = self.manager.GetCurrentSession().ok()?;
        session.SourceAppUserModelId().ok().map(|id| id.to_string_lossy())
    }
}

impl Drop for ManagerSub {
    fn drop(&mut self) {
        if let Some(token) = self.current.take()
            && let Err(e) = self.manager.RemoveCurrentSessionChanged(token)
        {
            tracing::debug!("RemoveCurrentSessionChanged failed: {e}");
        }
        if let Some(token) = self.sessions.take()
            && let Err(e) = self.manager.RemoveSessionsChanged(token)
        {
            tracing::debug!("RemoveSessionsChanged failed: {e}");
        }
    }
}

/// The current session with its event registrations.
struct SessionSub {
    session: Session,
    /// `SourceAppUserModelId` of the session.
    id: Option<String>,
    properties: Option<i64>,
    playback: Option<i64>,
}

impl SessionSub {
    fn new(manager: &Manager, events: &Sender<MediaCmd>) -> Option<Self> {
        // No session is reported as an error (a null object).
        let session = manager.GetCurrentSession().ok()?;
        let id = session.SourceAppUserModelId().ok().map(|id| id.to_string_lossy());
        let tx = events.clone();
        let properties = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.try_send(MediaCmd::Changed);
                Ok(())
            }))
            .ok();
        let tx = events.clone();
        let playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.try_send(MediaCmd::Changed);
                Ok(())
            }))
            .ok();
        tracing::debug!(session = id.as_deref().unwrap_or("?"), "media session subscribed");
        Some(Self { session, id, properties, playback })
    }

    fn query(&self) -> Option<MediaInfo> {
        let state = match self.session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()) {
            Ok(Status::Playing) => PlaybackState::Playing,
            Ok(Status::Paused) => PlaybackState::Paused,
            _ => PlaybackState::Stopped,
        };
        let props = wait(&self.session.TryGetMediaPropertiesAsync().ok()?, OP_TIMEOUT)?;
        let text =
            |r: windows::core::Result<windows::core::HSTRING>| r.map(|s| s.to_string_lossy()).unwrap_or_default();
        Some(MediaInfo {
            title: text(props.Title()),
            artist: text(props.Artist()),
            album: text(props.AlbumTitle()),
            state,
        })
    }

    fn control(&self, cmd: MediaCmd) {
        let op = match cmd {
            MediaCmd::PlayPause => self.session.TryTogglePlayPauseAsync(),
            MediaCmd::Next => self.session.TrySkipNextAsync(),
            MediaCmd::Previous => self.session.TrySkipPreviousAsync(),
            _ => return,
        };
        match op {
            Ok(op) => {
                if wait(&op, OP_TIMEOUT) != Some(true) {
                    tracing::debug!("the media session rejected {cmd:?}");
                }
            }
            Err(e) => tracing::debug!("{cmd:?} failed: {e}"),
        }
    }
}

impl Drop for SessionSub {
    fn drop(&mut self) {
        if let Some(token) = self.properties.take()
            && let Err(e) = self.session.RemoveMediaPropertiesChanged(token)
        {
            tracing::debug!("RemoveMediaPropertiesChanged failed: {e}");
        }
        if let Some(token) = self.playback.take()
            && let Err(e) = self.session.RemovePlaybackInfoChanged(token)
        {
            tracing::debug!("RemovePlaybackInfoChanged failed: {e}");
        }
    }
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<MediaCmd>, events: &Sender<MediaCmd>, interval: Duration, paused: bool) {
    let Some(_com) = ComApartment::multithreaded() else {
        tracing::warn!("COM is not available; the media widget is disabled");
        return;
    };
    let mut resync = resync_interval(interval);
    let mut manager: Option<ManagerSub> = None;
    let mut session: Option<SessionSub> = None;
    let mut last: Option<Option<MediaInfo>> = None;
    let mut next_manager_try = Instant::now();
    // Whether the current session must be compared with the subscribed one (safety-net poll).
    let mut check_current = false;
    // The session must be looked up and subscribed again.
    let mut resubscribe = false;
    // While nobody can see the bar (session locked, display off) the session is neither read
    // nor polled; events only mark what must be done on resume (V2-N18).
    let mut paused = paused;
    loop {
        if !paused {
            if manager.is_none() && Instant::now() >= next_manager_try {
                manager = ManagerSub::new(events);
                session = None;
                resubscribe = true;
                next_manager_try = Instant::now() + MANAGER_RETRY;
            }
            if resubscribe {
                // Unregister from the old session before subscribing to the new one.
                drop(session.take());
                session = manager.as_ref().and_then(|m| SessionSub::new(&m.manager, events));
                resubscribe = false;
            }
            let mut info = session.as_ref().and_then(SessionSub::query);
            if check_current && let Some(m) = &manager {
                // A new session without `CurrentSessionChanged`, or a subscribed session that can
                // no longer be read (its application ended).
                let switched =
                    session_switched(session.as_ref().and_then(|s| s.id.as_deref()), m.current_id().as_deref());
                if switched || (session.is_some() && info.is_none()) {
                    drop(session.take());
                    session = SessionSub::new(&m.manager, events);
                    info = session.as_ref().and_then(SessionSub::query);
                }
            }
            check_current = false;
            if last.as_ref() != Some(&info) {
                mailbox.post_source(SourceUpdate::Media(info.clone()));
                last = Some(info);
            }
        }
        let first = if paused {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(if manager.is_some() { resync } else { MANAGER_RETRY })
        };
        let first = match first {
            Ok(cmd) => cmd,
            Err(RecvTimeoutError::Timeout) => {
                check_current = true;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Coalesce a burst of events (a track change raises several).
        let mut rest = Vec::new();
        if first.is_event() {
            let deadline = Instant::now() + COALESCE;
            while let Ok(next) = rx.recv_deadline(deadline) {
                rest.push(next);
            }
        }
        let burst = fold(first, rest);
        for cmd in &burst.commands {
            handle(*cmd, &mut resync, session.as_ref());
        }
        if burst.stop {
            return;
        }
        resubscribe |= burst.session_changed;
        if let Some(p) = burst.pause {
            if paused && !p {
                // Whatever happened meanwhile: compare the current session on resume.
                check_current = true;
            }
            paused = p;
        }
    }
}

/// Handles a request that is not an event.
fn handle(cmd: MediaCmd, resync: &mut Duration, session: Option<&SessionSub>) {
    match cmd {
        MediaCmd::Interval(i) => *resync = resync_interval(i),
        MediaCmd::PlayPause | MediaCmd::Next | MediaCmd::Previous => match session {
            Some(s) => s.control(cmd),
            None => tracing::debug!("no media session for {cmd:?}"),
        },
        MediaCmd::Changed | MediaCmd::SessionChanged | MediaCmd::Pause(_) | MediaCmd::Stop => {}
    }
}

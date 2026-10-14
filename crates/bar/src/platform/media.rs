//! The media source: the current Windows media session ("System Media Transport Controls")
//! via WinRT, on a dedicated MTA thread — never on the UI thread.
//!
//! The thread subscribes to `CurrentSessionChanged` of the session manager and to
//! `MediaPropertiesChanged` / `PlaybackInfoChanged` of the current session. The event handlers
//! run on WinRT threads and only send a signal to this thread, which then re-reads the session
//! (bursts of events are coalesced). A slow poll at the widget's interval (at least
//! [`MIN_RESYNC`]) is a safety net for players that do not raise events reliably.
//!
//! Every asynchronous WinRT call is awaited with a timeout and cancelled when it expires, so an
//! unresponsive media application cannot hang the thread. Only changed information is posted to
//! the UI thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_core::RuntimeType;
use windows_future::IAsyncOperation;

use super::mailbox::Mailbox;
use crate::metrics::{MediaInfo, PlaybackState};
use crate::sources::SourceUpdate;

/// Longest wait for a WinRT operation.
const OP_TIMEOUT: Duration = Duration::from_secs(3);
/// Delay before retrying when the session manager is unavailable.
const MANAGER_RETRY: Duration = Duration::from_secs(30);
/// Shortest safety-net poll interval (events deliver the changes).
const MIN_RESYNC: Duration = Duration::from_secs(15);
/// Events arriving within this window are handled with one query.
const COALESCE: Duration = Duration::from_millis(50);

/// Requests to the media thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaCmd {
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
    /// Another session became the current one (from an event handler).
    SessionChanged,
    /// Unregister the event handlers and end the thread.
    Stop,
}

/// Handle of the media thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Media {
    tx: Sender<MediaCmd>,
}

impl Media {
    pub(crate) fn spawn(mailbox: Arc<Mailbox>, interval: Duration) -> std::io::Result<Self> {
        // Bounded: event handlers use `try_send` and a full queue already guarantees a query.
        let (tx, rx) = crossbeam_channel::bounded(64);
        let events = tx.clone();
        super::spawn_worker("tessera-bar-media", Arc::clone(&mailbox), move || run(&mailbox, &rx, &events, interval))?;
        Ok(Self { tx })
    }

    /// Sends a request (never blocks; requests beyond a full queue are dropped).
    pub(crate) fn send(&self, cmd: MediaCmd) {
        if self.tx.try_send(cmd).is_err() {
            tracing::debug!("media request {cmd:?} dropped");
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
fn wait<T>(op: &IAsyncOperation<T>, timeout: Duration) -> Option<T>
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

/// Uninitialises COM on drop.
struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: paired with a successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

/// The session manager with its `CurrentSessionChanged` registration.
struct ManagerSub {
    manager: Manager,
    token: Option<i64>,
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
        let handler = TypedEventHandler::new(move |_, _| {
            let _ = tx.try_send(MediaCmd::SessionChanged);
            Ok(())
        });
        let token = match manager.CurrentSessionChanged(&handler) {
            Ok(t) => Some(t),
            Err(e) => {
                tracing::debug!("session changes are only polled: {e}");
                None
            }
        };
        Some(Self { manager, token })
    }
}

impl Drop for ManagerSub {
    fn drop(&mut self) {
        if let Some(token) = self.token.take()
            && let Err(e) = self.manager.RemoveCurrentSessionChanged(token)
        {
            tracing::debug!("RemoveCurrentSessionChanged failed: {e}");
        }
    }
}

/// The current session with its event registrations.
struct SessionSub {
    session: Session,
    properties: Option<i64>,
    playback: Option<i64>,
}

impl SessionSub {
    fn new(manager: &Manager, events: &Sender<MediaCmd>) -> Option<Self> {
        // No session is reported as an error (a null object).
        let session = manager.GetCurrentSession().ok()?;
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
        Some(Self { session, properties, playback })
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

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<MediaCmd>, events: &Sender<MediaCmd>, interval: Duration) {
    // SAFETY: initialises COM (and WinRT) for this thread; uninitialised by `ComGuard`.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr.is_err() {
        tracing::warn!("CoInitializeEx failed ({hr:?}); the media widget is disabled");
        return;
    }
    let _com = ComGuard;
    let mut resync = interval.max(MIN_RESYNC);
    let mut manager: Option<ManagerSub> = None;
    let mut session: Option<SessionSub> = None;
    let mut last: Option<Option<MediaInfo>> = None;
    let mut next_manager_try = Instant::now();
    loop {
        if manager.is_none() && Instant::now() >= next_manager_try {
            manager = ManagerSub::new(events);
            session = manager.as_ref().and_then(|m| SessionSub::new(&m.manager, events));
            next_manager_try = Instant::now() + MANAGER_RETRY;
        }
        let info = session.as_ref().and_then(SessionSub::query);
        if last.as_ref() != Some(&info) {
            mailbox.post_source(SourceUpdate::Media(info.clone()));
            last = Some(info);
        }
        let wait_for = if manager.is_some() { resync } else { MANAGER_RETRY };
        let mut cmd = rx.recv_timeout(wait_for);
        // Coalesce a burst of events (a track change raises several).
        if matches!(cmd, Ok(MediaCmd::Changed | MediaCmd::SessionChanged)) {
            let deadline = Instant::now() + COALESCE;
            while let Ok(next) = rx.recv_deadline(deadline) {
                match (cmd, next) {
                    (_, MediaCmd::SessionChanged) | (Ok(MediaCmd::SessionChanged), MediaCmd::Changed) => {
                        cmd = Ok(MediaCmd::SessionChanged);
                    }
                    (_, MediaCmd::Changed) => {}
                    // Anything else is handled right away (after this re-read).
                    (_, other) => {
                        handle(other, &mut resync, session.as_ref());
                        if other == MediaCmd::Stop {
                            return;
                        }
                    }
                }
            }
        }
        match cmd {
            Ok(MediaCmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(MediaCmd::SessionChanged) => {
                // Unregister from the old session before subscribing to the new one.
                drop(session.take());
                session = manager.as_ref().and_then(|m| SessionSub::new(&m.manager, events));
            }
            Ok(MediaCmd::Changed) | Err(RecvTimeoutError::Timeout) => {}
            Ok(other) => handle(other, &mut resync, session.as_ref()),
        }
    }
}

/// Handles a request that is not an event.
fn handle(cmd: MediaCmd, resync: &mut Duration, session: Option<&SessionSub>) {
    match cmd {
        MediaCmd::Interval(i) => *resync = i.max(MIN_RESYNC),
        MediaCmd::PlayPause | MediaCmd::Next | MediaCmd::Previous => match session {
            Some(s) => s.control(cmd),
            None => tracing::debug!("no media session for {cmd:?}"),
        },
        MediaCmd::Changed | MediaCmd::SessionChanged | MediaCmd::Stop => {}
    }
}

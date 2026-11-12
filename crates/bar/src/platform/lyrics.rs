//! The lyrics source: the current Windows media session (as for the `media` widget) read on a
//! dedicated MTA thread a few times per second, the [`Engine`] that turns it into what the
//! lyrics widgets show, and LRCLIB requests on short-lived worker threads.
//!
//! Every reading takes the playback state, the rate and the timeline (position, the time of
//! that position, start and end); the position is carried forward to the time of the reading
//! ([`reported_position_ms`]). The track's title, artist and album come from an asynchronous
//! call with a timeout; they are read again every [`PROPERTIES_EVERY`], when the session changes
//! and when the position jumps back (a new track starts at zero), not on every reading.
//!
//! Between readings the thread sleeps until the next reading or the next word, whichever comes
//! first, and posts only changed results. While nobody can see the bar it neither reads nor
//! fetches.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;

use super::mailbox::Mailbox;
use super::media::wait;
use super::util::ComApartment;
use super::weather::Session as HttpSession;
use crate::lyrics::lrclib::{self, Http, HttpResponse, Outcome};
use crate::lyrics::store::FileStore;
use crate::lyrics::{Engine, LyricsInfo, LyricsQuery, Snapshot, Track, reported_position_ms};
use crate::sources::{LyricsPlan, SourceUpdate};

/// Longest wait for a WinRT operation.
const OP_TIMEOUT: Duration = Duration::from_secs(3);
/// Delay before retrying when the session manager is unavailable.
const MANAGER_RETRY: Duration = Duration::from_secs(30);
/// How often the session is read while there is none, it has no track or it is paused.
const IDLE_READ: Duration = Duration::from_secs(2);
/// The track's properties are read at least this often.
const PROPERTIES_EVERY: Duration = Duration::from_secs(2);

/// Requests to the lyrics thread.
#[derive(Debug)]
pub(crate) enum LyricsCmd {
    /// New widget queries or reading interval.
    Plan(LyricsPlan),
    /// Pause (nobody can see the bar) or resume.
    Pause(bool),
    /// A worker finished a lookup.
    Fetched(Track, Result<Outcome, String>),
    /// End the thread.
    Stop,
}

/// Handle of the lyrics thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Lyrics {
    tx: Sender<LyricsCmd>,
}

impl Lyrics {
    /// Starts the thread, paused if `paused`.
    pub(crate) fn spawn(mailbox: Arc<Mailbox>, plan: LyricsPlan, paused: bool) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::bounded(32);
        let worker_tx = tx.clone();
        let worker_mailbox = Arc::clone(&mailbox);
        super::spawn_worker("tessera-bar-lyrics", Arc::clone(&mailbox), move || {
            run(&worker_mailbox, &rx, &worker_tx, plan, paused);
        })?;
        Ok(Self { tx })
    }

    /// Sends a request; waits briefly if the queue is full (the thread drains it quickly).
    pub(crate) fn send(&self, cmd: LyricsCmd) {
        if let Err(e) = self.tx.send_timeout(cmd, Duration::from_millis(200)) {
            tracing::debug!("the lyrics thread did not take {:?}", e.into_inner());
        }
    }
}

impl Drop for Lyrics {
    fn drop(&mut self) {
        let _ = self.tx.send_timeout(LyricsCmd::Stop, Duration::from_millis(200));
    }
}

/// LRCLIB over WinHTTP.
struct WinHttp(HttpSession);

impl Http for WinHttp {
    fn get(&self, path: &str) -> Result<HttpResponse, String> {
        let (status, body) = self.0.request(lrclib::HOST, path)?;
        Ok(HttpResponse { status: u16::try_from(status).unwrap_or(0), body })
    }
}

/// Looks the track up on a worker thread and reports to the lyrics thread.
fn spawn_fetch(mailbox: &Arc<Mailbox>, tx: &Sender<LyricsCmd>, track: Track) {
    let tx = tx.clone();
    let result = super::spawn_worker("tessera-bar-lyrics-fetch", Arc::clone(mailbox), move || {
        // LRCLIB asks clients to name themselves.
        let agent = format!("tessera-bar/{} (https://github.com/axelcypher/windowmanager)", env!("CARGO_PKG_VERSION"));
        let result = HttpSession::open_as(&agent).and_then(|s| lrclib::fetch(&WinHttp(s), &track));
        let _ = tx.send(LyricsCmd::Fetched(track, result));
    });
    if let Err(e) = result {
        tracing::warn!("cannot start a lyrics request: {e}");
    }
}

/// The current time as FILETIME ticks (100 ns since 1601), like the media session's time stamps.
fn filetime_now() -> i64 {
    // SAFETY: a plain query of the system time.
    let ft = unsafe { GetSystemTimePreciseAsFileTime() };
    i64::try_from((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)).unwrap_or(0)
}

/// What the media session reported last, to decide when the properties are read again.
#[derive(Default)]
struct Reader {
    session: Option<String>,
    track: Option<Track>,
    position_ms: u64,
    read_at: Option<Instant>,
}

impl Reader {
    fn read(&mut self, manager: &Manager) -> Snapshot {
        let none = Snapshot { track: None, position_ms: 0, playing: false, rate: 1.0 };
        // No session is reported as an error (a null object).
        let Ok(session) = manager.GetCurrentSession() else {
            *self = Self::default();
            return none;
        };
        let info = session.GetPlaybackInfo().ok();
        let playing = info.as_ref().and_then(|i| i.PlaybackStatus().ok()) == Some(Status::Playing);
        let rate = info.as_ref().and_then(|i| i.PlaybackRate().ok()).and_then(|r| r.Value().ok()).unwrap_or(1.0);
        let (position_ms, duration_ms) = timeline(&session, playing, rate);
        let id = session.SourceAppUserModelId().ok().map(|s| s.to_string_lossy());
        let now = Instant::now();
        let stale = self.session != id
            || self.read_at.is_none_or(|t| now.duration_since(t) >= PROPERTIES_EVERY)
            || position_ms + 2_000 < self.position_ms;
        if stale {
            self.track = properties(&session, duration_ms);
            self.session = id;
            self.read_at = Some(now);
        } else if let Some(t) = &mut self.track {
            t.duration_ms = duration_ms;
        }
        self.position_ms = position_ms;
        Snapshot { track: self.track.clone(), position_ms, playing, rate }
    }
}

/// The position (carried forward to now) and the length of the session's track.
fn timeline(session: &Session, playing: bool, rate: f64) -> (u64, Option<u64>) {
    let Ok(t) = session.GetTimelineProperties() else { return (0, None) };
    let ticks = |r: windows::core::Result<windows::Foundation::TimeSpan>| r.map(|s| s.Duration).unwrap_or(0);
    let (start, end, position) = (ticks(t.StartTime()), ticks(t.EndTime()), ticks(t.Position()));
    let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
    let length = (end > start).then_some(end - start);
    let position_ms = reported_position_ms(position - start, updated, filetime_now(), playing, rate, length);
    (position_ms, length.and_then(|l| u64::try_from(l / 10_000).ok()))
}

/// Title, artist and album (`None` without a title).
fn properties(session: &Session, duration_ms: Option<u64>) -> Option<Track> {
    let props = wait(&session.TryGetMediaPropertiesAsync().ok()?, OP_TIMEOUT)?;
    let text = |r: windows::core::Result<windows::core::HSTRING>| r.map(|s| s.to_string_lossy()).unwrap_or_default();
    let title = text(props.Title());
    if title.trim().is_empty() {
        return None;
    }
    Some(Track { title, artist: text(props.Artist()), album: text(props.AlbumTitle()), duration_ms })
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<LyricsCmd>, tx: &Sender<LyricsCmd>, plan: LyricsPlan, paused: bool) {
    let Some(_com) = ComApartment::multithreaded() else {
        tracing::warn!("COM is not available; the lyrics widget is disabled");
        return;
    };
    let store = FileStore::default_location();
    let mut engine = Engine::new(plan.queries);
    let mut interval = plan.interval;
    let mut paused = paused;
    let mut manager: Option<Manager> = None;
    let mut next_manager_try = Instant::now();
    let mut reader = Reader::default();
    let mut next_read = Instant::now();
    let mut last: HashMap<LyricsQuery, Option<LyricsInfo>> = HashMap::new();
    loop {
        let now = Instant::now();
        if !paused {
            if manager.is_none() && now >= next_manager_try {
                manager = match Manager::RequestAsync() {
                    Ok(op) => wait(&op, OP_TIMEOUT),
                    Err(e) => {
                        tracing::info!("the media session manager is not available: {e}");
                        None
                    }
                };
                next_manager_try = now + MANAGER_RETRY;
            }
            if now >= next_read {
                let snapshot = match &manager {
                    Some(m) => reader.read(m),
                    None => Snapshot { track: None, position_ms: 0, playing: false, rate: 1.0 },
                };
                let read_at = Instant::now();
                if let Some(track) = engine.observe(&snapshot, read_at, &store) {
                    spawn_fetch(mailbox, tx, track);
                }
                // A paused or absent track is read less often; resuming shows within IDLE_READ.
                next_read = read_at + if snapshot.track.is_some() && snapshot.playing { interval } else { IDLE_READ };
            } else if let Some(track) = engine.due_fetch(now) {
                spawn_fetch(mailbox, tx, track);
            }
            let now = Instant::now();
            for (query, info) in engine.infos(now) {
                if last.get(&query) != Some(&info) {
                    last.insert(query.clone(), info.clone());
                    mailbox.post_source(SourceUpdate::Lyrics { query, info });
                }
            }
        }
        let cmd = if paused {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            let now = Instant::now();
            let wake = engine.next_change(now).map_or(next_read, |t| t.min(next_read));
            rx.recv_timeout(wake.saturating_duration_since(now))
        };
        match cmd {
            Ok(LyricsCmd::Plan(plan)) => {
                engine.set_queries(plan.queries, &store);
                last.retain(|q, _| engine.queries().contains(q));
                if plan.interval < interval {
                    next_read = Instant::now();
                }
                interval = plan.interval;
            }
            Ok(LyricsCmd::Pause(p)) => {
                if paused && !p {
                    next_read = Instant::now();
                }
                paused = p;
            }
            Ok(LyricsCmd::Fetched(track, result)) => engine.fetched(&track, result, Instant::now(), &store),
            Ok(LyricsCmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

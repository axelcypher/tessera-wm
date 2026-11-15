//! # tessera-lyrics
//!
//! Synchronized lyrics for the `lyrics` widget of the bar (`tessera-bar`) and the `lyrics`
//! wallpaper widget (`tessera-fx`): which lyrics belong to the playing track, where the playback
//! is between two readings of the media session, and which words of which line are visible.
//!
//! | Module | Contents |
//! |---|---|
//! | this one | the [`Engine`], its [`Clock`] and what it produces ([`LyricsInfo`]) |
//! | [`lrc`] | LRC parsing, word timing and what is shown at a position |
//! | [`lrclib`] | LRCLIB requests and the reading of the answers |
//! | [`store`] | local `.lrc` files and the cache in `%LOCALAPPDATA%\Tessera\lyrics` |
//! | [`https`] | percent encoding and (on Windows) a small HTTPS GET client over WinHTTP |
//! | `source` (Windows) | [`LyricsThread`]: the media session reader thread and LRCLIB requests |
//!
//! The lyrics thread reads the current media session (title, artist, album, length, position,
//! playing or not) a few times per second and hands each reading to the [`Engine`] as a
//! [`Snapshot`]. The engine
//!
//! * keeps a [`Clock`] that runs on between readings at the playback rate and only follows a
//!   reading when it differs by more than [`JUMP_MS`] (a seek, a skip, a stall), so the words
//!   appear smoothly;
//! * finds the lyrics of a new track: a local `.lrc` file (`lyrics_dir`), else the cache, else
//!   LRCLIB when the widget may go online ([`lrclib`]; the request itself runs on a worker thread
//!   of the Windows layer, which reports back with [`Engine::fetched`]). Failed requests are
//!   retried after [`RETRY_MIN`], then less and less often up to [`RETRY_MAX`];
//! * turns the position into a [`LyricsInfo`] per [`LyricsQuery`] (the settings of the widgets
//!   that change what is shown: offset, folder, online) and says when that changes next, so
//!   the thread can sleep until the next word.
//!
//! Each step gets the time from the caller, which makes everything testable with a fake
//! media session, a fake store and a fake clock.

#![warn(missing_docs)]

pub mod https;
pub mod lrc;
pub mod lrclib;
#[cfg(windows)]
mod source;
pub mod store;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(windows)]
pub use self::source::{LyricsSink, LyricsThread, SourceOptions};

use self::lrc::{Lyrics, Shown};
use self::lrclib::Outcome;
use self::store::{Cached, LyricsStore};

/// A reading that differs more than this from the running clock moves it (a seek).
pub const JUMP_MS: f64 = 250.0;
/// First delay before a failed LRCLIB request is repeated.
pub const RETRY_MIN: Duration = Duration::from_secs(60);
/// Longest delay between repeated failed requests.
pub const RETRY_MAX: Duration = Duration::from_secs(30 * 60);
/// The text of a music break.
pub const MUSIC: &str = "\u{266a}";
/// The playback rates believed; a player reporting another one (0, a denormal, NaN) is taken
/// as playing at the nearest of them (1.0 for one that is not a number).
pub const RATE_RANGE: (f64, f64) = (0.0625, 16.0);

/// The playback rate within [`RATE_RANGE`].
fn clamp_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 { rate.clamp(RATE_RANGE.0, RATE_RANGE.1) } else { 1.0 }
}

/// The track a media session plays.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Track {
    /// Title.
    pub title: String,
    /// Artist (may be empty).
    pub artist: String,
    /// Album (may be empty).
    pub album: String,
    /// Length, when the player reports one.
    pub duration_ms: Option<u64>,
}

impl Track {
    /// Whether both are the same song (title, artist and album; a length that appears or
    /// changes later does not make another song).
    #[must_use]
    pub fn same_song(&self, other: &Self) -> bool {
        self.title == other.title && self.artist == other.artist && self.album == other.album
    }
}

/// One reading of the media session.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The track (`None` without session or without a title).
    pub track: Option<Track>,
    /// Playback position at the time of the reading, in milliseconds.
    pub position_ms: u64,
    /// Whether it plays (not paused or stopped).
    pub playing: bool,
    /// Playback rate (1.0 normally).
    pub rate: f64,
}

/// The settings of a lyrics widget that change what the lyrics thread produces.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LyricsQuery {
    /// `offset_ms`: positive values show the words later.
    pub offset_ms: i32,
    /// `lyrics_dir`: a folder with `.lrc` files.
    pub dir: Option<String>,
    /// `online`: LRCLIB may be asked.
    pub online: bool,
}

impl LyricsQuery {
    /// The query of a widget's settings, unset ones at their defaults: `offset_ms` (0, clamped
    /// to [`tessera_config::bar::LYRICS_OFFSET_RANGE`]), `lyrics_dir` (none; blank counts as
    /// none) and `online` (`true`).
    #[must_use]
    pub fn new(offset_ms: Option<i32>, lyrics_dir: Option<&str>, online: Option<bool>) -> Self {
        let (lo, hi) = tessera_config::bar::LYRICS_OFFSET_RANGE;
        Self {
            offset_ms: offset_ms.unwrap_or(0).clamp(lo, hi),
            dir: lyrics_dir.map(str::trim).filter(|d| !d.is_empty()).map(str::to_owned),
            online: online.unwrap_or(true),
        }
    }
}

/// What the lyrics thread produces: one [`LyricsInfo`] per distinct query, reading the media
/// session every `interval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsPlan {
    /// How often the media session is read while a track plays.
    pub interval: Duration,
    /// The distinct queries of the lyrics widgets, sorted.
    pub queries: Vec<LyricsQuery>,
}

impl LyricsPlan {
    /// Adds a query unless the plan has it already (keeps the queries sorted).
    pub fn add(&mut self, query: LyricsQuery) {
        if let Err(i) = self.queries.binary_search(&query) {
            self.queries.insert(i, query);
        }
    }
}

/// Where the shown lyrics come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LyricsSource {
    /// A local `.lrc` file.
    File,
    /// LRCLIB, from the cache.
    Cache,
    /// LRCLIB, just downloaded.
    Lrclib,
}

impl LyricsSource {
    /// The name for tooltips and `{source}`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::File => "local file",
            Self::Cache => "LRCLIB (cached)",
            Self::Lrclib => "LRCLIB",
        }
    }
}

/// The state of the lyrics of the playing track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LyricsStatus {
    /// They are being looked up.
    Searching,
    /// There are no synchronized lyrics.
    Missing,
    /// The last request to LRCLIB failed (no network, a server error); it is repeated later.
    Unavailable,
    /// The track is instrumental.
    Instrumental,
    /// Lyrics are shown.
    Ready {
        /// Where they come from.
        source: LyricsSource,
        /// Whether the word times are estimated (no word stamps in the file).
        estimated: bool,
        /// A music break: no line is sung.
        music: bool,
    },
}

/// What a lyrics widget shows, as produced by the lyrics thread.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LyricsInfo {
    /// Title of the track.
    pub title: String,
    /// Artist.
    pub artist: String,
    /// Album.
    pub album: String,
    /// Whether it plays.
    pub playing: bool,
    /// The state of the lyrics.
    pub status: LyricsStatus,
    /// The words of the current line sung so far (empty in a break).
    pub sung: String,
    /// The whole current line (empty in a break).
    pub line: String,
    /// The last word of the current line has been sung: its end is past, or it is shortly before
    /// the next line ([`lrc::Line::over_ms`]); false in a break.
    pub over: bool,
    /// The next line with text (empty after the last one).
    pub next: String,
}

/// The playback position between two readings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Clock {
    base_ms: f64,
    at: Option<Instant>,
    playing: bool,
    rate: f64,
}

impl Clock {
    /// The position at `now` in milliseconds.
    #[must_use]
    pub fn position(&self, now: Instant) -> u64 {
        let ms = match self.at {
            Some(at) if self.playing => {
                self.base_ms + now.saturating_duration_since(at).as_secs_f64() * 1000.0 * self.rate
            }
            _ => self.base_ms,
        };
        ms.max(0.0) as u64
    }

    /// Takes a reading: the clock follows it when it differs more than [`JUMP_MS`] from the
    /// running clock, or when playing or the rate changed; otherwise it runs on undisturbed.
    pub fn sync(&mut self, position_ms: u64, playing: bool, rate: f64, now: Instant) {
        let rate = clamp_rate(rate);
        let reported = position_ms as f64;
        let predicted = self.position(now) as f64;
        let moved = self.at.is_none()
            || playing != self.playing
            || (rate - self.rate).abs() > 1e-3
            || (predicted - reported).abs() > JUMP_MS;
        if moved {
            *self = Self { base_ms: reported, at: Some(now), playing, rate };
        }
    }

    /// The time at which the position reaches `target_ms` (`None` while paused or when it lies
    /// behind).
    #[must_use]
    pub fn when(&self, target_ms: u64, now: Instant) -> Option<Instant> {
        if !self.playing {
            return None;
        }
        let pos = self.position(now);
        let ahead = target_ms.checked_sub(pos)?;
        Some(now + Duration::from_secs_f64(ahead as f64 / 1000.0 / self.rate))
    }
}

/// What is known about the lyrics of a track.
#[derive(Debug, Clone)]
enum Found {
    Lyrics(Arc<Lyrics>, LyricsSource),
    Instrumental,
    Missing,
}

/// The state of the LRCLIB lookup of the current track.
#[derive(Debug, Clone)]
enum Remote {
    /// Not in the cache, not asked yet.
    Unknown,
    /// A request runs.
    Fetching,
    /// The answer (from the cache or LRCLIB).
    Known(Found),
    /// The last request failed; try again at `retry_at`.
    Failed { retry_at: Instant },
}

#[derive(Debug, Clone)]
struct TrackState {
    track: Track,
    /// The local lyrics per folder.
    local: Vec<(String, Option<Arc<Lyrics>>)>,
    remote: Remote,
    /// The delay before the next retry after a failure.
    retry_delay: Duration,
}

/// The lyrics of the playing track and the position in it, for every lyrics widget.
#[derive(Debug, Default)]
pub struct Engine {
    queries: Vec<LyricsQuery>,
    current: Option<TrackState>,
    clock: Clock,
}

impl Engine {
    /// An engine for the given widget queries.
    #[must_use]
    pub fn new(queries: Vec<LyricsQuery>) -> Self {
        Self { queries, ..Self::default() }
    }

    /// The queries.
    #[must_use]
    pub fn queries(&self) -> &[LyricsQuery] {
        &self.queries
    }

    /// Changes the widget queries (local folders added since are read at once).
    pub fn set_queries(&mut self, queries: Vec<LyricsQuery>, store: &dyn LyricsStore) {
        self.queries = queries;
        if let Some(state) = &mut self.current {
            load_local(state, &self.queries, store);
        }
    }

    /// Takes a reading of the media session at `now`. Returns the track to look up on LRCLIB
    /// when a request is due (the caller runs it and reports with [`Engine::fetched`]).
    pub fn observe(&mut self, snapshot: &Snapshot, now: Instant, store: &dyn LyricsStore) -> Option<Track> {
        let Some(track) = &snapshot.track else {
            self.current = None;
            self.clock = Clock::default();
            return None;
        };
        if let Some(state) = self.current.as_mut().filter(|s| s.track.same_song(track)) {
            // A length reported late changes nothing but the length.
            state.track.duration_ms = track.duration_ms.or(state.track.duration_ms);
        } else {
            let remote = from_cache(store, track).map_or(Remote::Unknown, Remote::Known);
            let mut state = TrackState { track: track.clone(), local: Vec::new(), remote, retry_delay: RETRY_MIN };
            load_local(&mut state, &self.queries, store);
            self.current = Some(state);
            self.clock = Clock::default();
        }
        self.clock.sync(snapshot.position_ms, snapshot.playing, snapshot.rate, now);
        self.due_fetch(now, store)
    }

    /// The track to look up now, if any (marks the lookup as running). Before a repeated
    /// request the cache is read again: another program (the bar and the wallpaper service each
    /// run a lyrics source) may have stored the answer meanwhile.
    pub fn due_fetch(&mut self, now: Instant, store: &dyn LyricsStore) -> Option<Track> {
        let state = self.current.as_mut()?;
        let wanted = self.queries.iter().any(|q| q.online && local_of(state, q).is_none());
        let due = match state.remote {
            Remote::Unknown => true,
            Remote::Failed { retry_at } => now >= retry_at,
            Remote::Fetching | Remote::Known(_) => false,
        };
        if !(wanted && due) {
            return None;
        }
        if matches!(state.remote, Remote::Failed { .. })
            && let Some(found) = from_cache(store, &state.track)
        {
            state.remote = Remote::Known(found);
            return None;
        }
        state.remote = Remote::Fetching;
        Some(state.track.clone())
    }

    /// The result of a lookup started for `track` (a result for another track than the current
    /// one is only cached).
    pub fn fetched(&mut self, track: &Track, result: Result<Outcome, String>, now: Instant, store: &dyn LyricsStore) {
        let found = match result {
            Ok(Outcome::Synced(text)) => match lrc::parse(&text) {
                Some(l) => {
                    store.store(track, &Cached::Synced(text));
                    Some(Found::Lyrics(Arc::new(l), LyricsSource::Lrclib))
                }
                None => {
                    store.store(track, &Cached::Missing);
                    Some(Found::Missing)
                }
            },
            Ok(Outcome::Instrumental) => {
                store.store(track, &Cached::Instrumental);
                Some(Found::Instrumental)
            }
            Ok(Outcome::NotFound) => {
                store.store(track, &Cached::Missing);
                Some(Found::Missing)
            }
            Err(e) => {
                tracing::info!("lyrics of \"{}\" cannot be fetched: {e}", track.title);
                None
            }
        };
        let Some(state) = self.current.as_mut().filter(|s| s.track.same_song(track)) else { return };
        state.remote = match found {
            Some(f) => Remote::Known(f),
            None => {
                let delay = state.retry_delay;
                state.retry_delay = (delay * 2).min(RETRY_MAX);
                Remote::Failed { retry_at: now + delay }
            }
        };
    }

    /// What every query shows at `now` (`None`: no track).
    #[must_use]
    pub fn infos(&self, now: Instant) -> Vec<(LyricsQuery, Option<LyricsInfo>)> {
        self.queries.iter().map(|q| (q.clone(), self.info(q, now))).collect()
    }

    /// The position in the lyrics' time for a query.
    fn lyrics_position(&self, q: &LyricsQuery, now: Instant) -> u64 {
        let pos = i64::try_from(self.clock.position(now)).unwrap_or(i64::MAX);
        u64::try_from(pos.saturating_sub(i64::from(q.offset_ms)).max(0)).unwrap_or(0)
    }

    /// The lyrics a query shows and where they come from.
    fn found(&self, q: &LyricsQuery) -> Option<Result<(Arc<Lyrics>, LyricsSource), LyricsStatus>> {
        let state = self.current.as_ref()?;
        if let Some(l) = local_of(state, q) {
            return Some(Ok((l, LyricsSource::File)));
        }
        Some(match &state.remote {
            Remote::Known(Found::Lyrics(l, source)) => Ok((Arc::clone(l), *source)),
            Remote::Known(Found::Instrumental) => Err(LyricsStatus::Instrumental),
            Remote::Known(Found::Missing) => Err(LyricsStatus::Missing),
            Remote::Failed { .. } => Err(LyricsStatus::Unavailable),
            Remote::Unknown | Remote::Fetching if q.online => Err(LyricsStatus::Searching),
            Remote::Unknown | Remote::Fetching => Err(LyricsStatus::Missing),
        })
    }

    fn info(&self, q: &LyricsQuery, now: Instant) -> Option<LyricsInfo> {
        let state = self.current.as_ref()?;
        let mut info = LyricsInfo {
            title: state.track.title.clone(),
            artist: state.track.artist.clone(),
            album: state.track.album.clone(),
            playing: self.clock.playing,
            status: LyricsStatus::Missing,
            sung: String::new(),
            line: String::new(),
            over: false,
            next: String::new(),
        };
        match self.found(q)? {
            Err(status) => info.status = status,
            Ok((lyrics, source)) => {
                let pos = self.lyrics_position(q, now);
                let (shown, _) = lrc::show(&lyrics, pos);
                let estimated = !lyrics.word_timed;
                let next_from = match shown {
                    Shown::Break => {
                        info.status = LyricsStatus::Ready { source, estimated, music: true };
                        lyrics.lines.partition_point(|l| l.start_ms <= pos)
                    }
                    Shown::Line { index, words } => {
                        let line = &lyrics.lines[index];
                        info.status = LyricsStatus::Ready { source, estimated, music: false };
                        info.sung = line.sung(words);
                        info.line = line.text();
                        let next_start = lyrics.lines.get(index + 1).map(|l| l.start_ms);
                        info.over = line.over_ms(next_start).is_some_and(|t| pos >= t);
                        index + 1
                    }
                };
                info.next = lyrics.lines[next_from.min(lyrics.lines.len())..]
                    .iter()
                    .find(|l| !l.is_empty())
                    .map(lrc::Line::text)
                    .unwrap_or_default();
            }
        }
        Some(info)
    }

    /// When the result of [`Engine::infos`] may change next without a new reading: the next
    /// word, the end of the line's last word, the next line or break, or the next retry of a
    /// failed request. `None`: not by itself.
    #[must_use]
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        let retry = match self.current.as_ref().map(|s| &s.remote) {
            Some(Remote::Failed { retry_at }) if self.queries.iter().any(|q| q.online) => Some(*retry_at),
            _ => None,
        };
        let words = self.queries.iter().filter_map(|q| {
            let Some(Ok((lyrics, _))) = self.found(q) else { return None };
            let pos = self.lyrics_position(q, now);
            let (_, next) = lrc::show(&lyrics, pos);
            // The clock runs in track time; the offset shifts both sides equally.
            self.clock.when(self.clock.position(now) + (next? - pos), now)
        });
        words.chain(retry).min()
    }
}

/// The cached answer for a track (`None`: none, or cached lyrics that do not parse).
fn from_cache(store: &dyn LyricsStore, track: &Track) -> Option<Found> {
    match store.cached(track)? {
        Cached::Synced(text) => lrc::parse(&text).map(|l| Found::Lyrics(Arc::new(l), LyricsSource::Cache)),
        Cached::Instrumental => Some(Found::Instrumental),
        Cached::Missing => Some(Found::Missing),
    }
}

/// The local lyrics of a query for the track.
fn local_of(state: &TrackState, q: &LyricsQuery) -> Option<Arc<Lyrics>> {
    let dir = q.dir.as_deref()?;
    state.local.iter().find(|(d, _)| d == dir).and_then(|(_, l)| l.clone())
}

/// Reads the local lyrics of the folders not read yet.
fn load_local(state: &mut TrackState, queries: &[LyricsQuery], store: &dyn LyricsStore) {
    for dir in queries.iter().filter_map(|q| q.dir.as_deref()) {
        if state.local.iter().any(|(d, _)| d == dir) {
            continue;
        }
        let lyrics = store.local(Path::new(dir), &state.track).and_then(|text| lrc::parse(&text)).map(Arc::new);
        state.local.push((dir.to_owned(), lyrics));
    }
}

/// The playback position a media session reports, carried forward to `now`: `position` at
/// `last_updated` (both in 100 ns units; times as FILETIME ticks), plus the time since, at
/// `rate`, while playing. A time stamp in the future or more than a day old counts as `now`.
/// Never beyond `end` when the end is known.
#[must_use]
pub fn reported_position_ms(
    position: i64,
    last_updated: i64,
    now: i64,
    playing: bool,
    rate: f64,
    end: Option<i64>,
) -> u64 {
    const DAY: i64 = 864_000_000_000;
    let since = now.saturating_sub(last_updated);
    let since = if (0..DAY).contains(&since) && last_updated > 0 { since } else { 0 };
    let rate = clamp_rate(rate);
    let mut ticks = position as f64 + if playing { since as f64 * rate } else { 0.0 };
    if let Some(end) = end.filter(|e| *e > 0) {
        ticks = ticks.min(end as f64);
    }
    (ticks.max(0.0) / 10_000.0) as u64
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::*;

    /// A store in memory that records what was stored.
    #[derive(Default)]
    struct FakeStore {
        local: HashMap<(PathBuf, String), String>,
        cache: RefCell<HashMap<String, Cached>>,
    }

    impl LyricsStore for FakeStore {
        fn local(&self, dir: &Path, track: &Track) -> Option<String> {
            self.local.get(&(dir.to_path_buf(), track.title.clone())).cloned()
        }
        fn cached(&self, track: &Track) -> Option<Cached> {
            self.cache.borrow().get(&track.title).cloned()
        }
        fn store(&self, track: &Track, entry: &Cached) {
            self.cache.borrow_mut().insert(track.title.clone(), entry.clone());
        }
    }

    const SONG: &str = "[00:01.00]<00:01.00>Hello <00:01.50>there <00:02.00>world <00:02.50>\n\
                        [00:10.00]<00:10.00>Second <00:10.50>line <00:11.00>\n";

    fn track(title: &str) -> Track {
        Track { title: title.into(), artist: "Artist".into(), album: String::new(), duration_ms: Some(200_000) }
    }

    /// A reading of the fake media session.
    fn playing(title: &str, position_ms: u64) -> Snapshot {
        Snapshot { track: Some(track(title)), position_ms, playing: true, rate: 1.0 }
    }

    fn online() -> LyricsQuery {
        LyricsQuery { offset_ms: 0, dir: None, online: true }
    }

    fn info(e: &Engine, now: Instant) -> LyricsInfo {
        e.infos(now).remove(0).1.unwrap()
    }

    #[test]
    fn the_clock_runs_between_readings_and_follows_jumps() {
        let t0 = Instant::now();
        let mut c = Clock::default();
        c.sync(1_000, true, 1.0, t0);
        assert_eq!(c.position(t0 + Duration::from_millis(500)), 1_500);
        // A reading close to the clock does not move it (no jitter).
        c.sync(1_640, true, 1.0, t0 + Duration::from_millis(500));
        assert_eq!(c.position(t0 + Duration::from_millis(500)), 1_500);
        // A seek does.
        c.sync(60_000, true, 1.0, t0 + Duration::from_secs(1));
        assert_eq!(c.position(t0 + Duration::from_secs(2)), 61_000);
        // Paused: it stands still; the rate counts.
        c.sync(61_000, false, 1.0, t0 + Duration::from_secs(2));
        assert_eq!(c.position(t0 + Duration::from_secs(9)), 61_000);
        assert_eq!(c.when(62_000, t0 + Duration::from_secs(9)), None);
        c.sync(61_000, true, 2.0, t0 + Duration::from_secs(9));
        assert_eq!(c.position(t0 + Duration::from_secs(10)), 63_000);
        assert_eq!(c.when(65_000, t0 + Duration::from_secs(10)), Some(t0 + Duration::from_secs(11)));
        c.sync(0, true, f64::NAN, t0);
        assert_eq!(c.position(t0 + Duration::from_secs(1)), 1_000, "a bad rate counts as 1");
    }

    #[test]
    fn reported_positions_are_carried_forward() {
        let s = 10_000_000; // one second in 100 ns units
        assert_eq!(reported_position_ms(5 * s, 100 * s, 102 * s, true, 1.0, None), 7_000);
        assert_eq!(reported_position_ms(5 * s, 100 * s, 102 * s, false, 1.0, None), 5_000, "paused");
        assert_eq!(reported_position_ms(5 * s, 100 * s, 102 * s, true, 1.5, None), 8_000);
        assert_eq!(reported_position_ms(5 * s, 100 * s, 99 * s, true, 1.0, None), 5_000, "time stamp in the future");
        assert_eq!(reported_position_ms(5 * s, 0, 99 * s, true, 1.0, None), 5_000, "no time stamp");
        assert_eq!(reported_position_ms(5 * s, 100 * s, 102 * s, true, 1.0, Some(6 * s)), 6_000, "not past the end");
    }

    #[test]
    fn words_appear_while_they_are_sung() {
        let store = FakeStore::default();
        store.store(&track("Song"), &Cached::Synced(SONG.into()));
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        assert_eq!(e.observe(&playing("Song", 1_100), t0, &store), None, "cached: no request");
        let i = info(&e, t0);
        assert_eq!((i.sung.as_str(), i.line.as_str(), i.next.as_str()), ("Hello", "Hello there world", "Second line"));
        assert_eq!(i.status, LyricsStatus::Ready { source: LyricsSource::Cache, estimated: false, music: false });
        // The next word comes at 1.5 s, without a new reading.
        assert_eq!(e.next_change(t0), Some(t0 + Duration::from_millis(400)));
        assert_eq!(info(&e, t0 + Duration::from_millis(400)).sung, "Hello there");
        let i = info(&e, t0 + Duration::from_millis(900));
        assert_eq!((i.sung.as_str(), i.over), ("Hello there world", false));
        // The last word ends at 2.5 s (the end stamp): the line is over, and that is a change.
        assert_eq!(e.next_change(t0 + Duration::from_millis(900)), Some(t0 + Duration::from_millis(1_400)));
        let i = info(&e, t0 + Duration::from_millis(1_400));
        assert_eq!((i.sung.as_str(), i.over), ("Hello there world", true));
        // A long gap after the line: a music break, then the next line.
        let i = info(&e, t0 + Duration::from_millis(5_000));
        assert_eq!(i.status, LyricsStatus::Ready { source: LyricsSource::Cache, estimated: false, music: true });
        assert_eq!((i.sung.as_str(), i.next.as_str(), i.over), ("", "Second line", false));
        assert_eq!(info(&e, t0 + Duration::from_millis(8_950)).sung, "Second");
    }

    #[test]
    fn pause_freezes_the_line_and_seeking_jumps() {
        let store = FakeStore::default();
        store.store(&track("Song"), &Cached::Synced(SONG.into()));
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        e.observe(&playing("Song", 1_600), t0, &store);
        let paused = Snapshot { playing: false, ..playing("Song", 1_600) };
        e.observe(&paused, t0, &store);
        let later = t0 + Duration::from_secs(30);
        let i = info(&e, later);
        assert!(!i.playing);
        assert_eq!(i.sung, "Hello there", "frozen while paused");
        assert_eq!(e.next_change(later), None, "nothing to wait for");
        // A seek to the second line.
        e.observe(&playing("Song", 10_600), later, &store);
        assert_eq!(info(&e, later).sung, "Second line");
        // And back.
        e.observe(&playing("Song", 1_000), later, &store);
        assert_eq!(info(&e, later).sung, "Hello");
    }

    #[test]
    fn the_offset_shifts_the_words() {
        let store = FakeStore::default();
        store.store(&track("Song"), &Cached::Synced(SONG.into()));
        let late = LyricsQuery { offset_ms: 500, ..online() };
        let early = LyricsQuery { offset_ms: -500, ..online() };
        let mut e = Engine::new(vec![late, early]);
        let t0 = Instant::now();
        e.observe(&playing("Song", 1_600), t0, &store);
        let infos = e.infos(t0);
        assert_eq!(infos[0].1.as_ref().unwrap().sung, "Hello", "500 ms later: 'there' not yet");
        assert_eq!(infos[1].1.as_ref().unwrap().sung, "Hello there world", "500 ms earlier");
        // The next change is the earliest of both: 'there' for the late one at 2.0 s track time.
        assert_eq!(e.next_change(t0), Some(t0 + Duration::from_millis(400)));
    }

    #[test]
    fn lyrics_are_fetched_once_cached_and_failures_retried() {
        let store = FakeStore::default();
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        assert_eq!(e.observe(&playing("New", 0), t0, &store), Some(track("New")));
        assert_eq!(info(&e, t0).status, LyricsStatus::Searching);
        assert_eq!(e.observe(&playing("New", 500), t0, &store), None, "one request at a time");
        e.fetched(&track("New"), Err("offline".into()), t0, &store);
        assert_eq!(info(&e, t0).status, LyricsStatus::Unavailable, "not \"no lyrics\"");
        assert_eq!(e.next_change(t0), Some(t0 + RETRY_MIN));
        assert_eq!(e.observe(&playing("New", 1_000), t0 + Duration::from_secs(59), &store), None);
        let t1 = t0 + RETRY_MIN;
        assert_eq!(e.observe(&playing("New", 1_000), t1, &store), Some(track("New")));
        e.fetched(&track("New"), Err("still offline".into()), t1, &store);
        assert_eq!(e.next_change(t1), Some(t1 + RETRY_MIN * 2), "the delay grows");
        let t2 = t1 + RETRY_MIN * 2;
        assert_eq!(e.observe(&playing("New", 1_100), t2, &store), Some(track("New")));
        e.fetched(&track("New"), Ok(Outcome::Synced(SONG.into())), t2, &store);
        assert_eq!(info(&e, t2).sung, "Hello");
        assert_eq!(
            info(&e, t2).status,
            LyricsStatus::Ready { source: LyricsSource::Lrclib, estimated: false, music: false }
        );
        assert_eq!(store.cached(&track("New")), Some(Cached::Synced(SONG.into())));
        // Not found and instrumental are remembered as well.
        e.observe(&playing("Nothing", 0), t2, &store);
        e.fetched(&track("Nothing"), Ok(Outcome::NotFound), t2, &store);
        assert_eq!(info(&e, t2).status, LyricsStatus::Missing);
        assert_eq!(store.cached(&track("Nothing")), Some(Cached::Missing));
        e.observe(&playing("Drums", 0), t2, &store);
        e.fetched(&track("Drums"), Ok(Outcome::Instrumental), t2, &store);
        assert_eq!(info(&e, t2).status, LyricsStatus::Instrumental);
        // Garbage from the server counts as missing.
        e.observe(&playing("Bad", 0), t2, &store);
        e.fetched(&track("Bad"), Ok(Outcome::Synced("no stamps".into())), t2, &store);
        assert_eq!(info(&e, t2).status, LyricsStatus::Missing);
    }

    #[test]
    fn a_late_answer_for_a_skipped_track_is_only_cached() {
        let store = FakeStore::default();
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        assert!(e.observe(&playing("First", 0), t0, &store).is_some());
        assert!(e.observe(&playing("Second", 0), t0, &store).is_some(), "the new track is looked up at once");
        e.fetched(&track("First"), Ok(Outcome::Synced(SONG.into())), t0, &store);
        assert_eq!(info(&e, t0).title, "Second");
        assert_eq!(info(&e, t0).status, LyricsStatus::Searching);
        assert!(store.cached(&track("First")).is_some());
    }

    #[test]
    fn offline_widgets_use_local_files_and_the_cache_only() {
        let mut store = FakeStore::default();
        store.local.insert((PathBuf::from("C:/lrc"), "Local".into()), "[00:00.50]From a file".into());
        let offline = LyricsQuery { offset_ms: 0, dir: Some("C:/lrc".into()), online: false };
        let mut e = Engine::new(vec![offline]);
        let t0 = Instant::now();
        assert_eq!(e.observe(&playing("Local", 1_000), t0, &store), None);
        let i = info(&e, t0);
        assert_eq!(i.line, "From a file");
        assert_eq!(i.status, LyricsStatus::Ready { source: LyricsSource::File, estimated: true, music: false });
        assert_eq!(e.observe(&playing("Other", 0), t0, &store), None, "never online");
        assert_eq!(info(&e, t0).status, LyricsStatus::Missing);
        // A local file wins over the cache, and an online widget with one needs no request.
        store.store(&track("Local"), &Cached::Missing);
        let mut e = Engine::new(vec![LyricsQuery::new(None, None, None)]);
        e.set_queries(vec![LyricsQuery { online: true, dir: Some("C:/lrc".into()), offset_ms: 0 }], &store);
        assert_eq!(e.observe(&playing("Local", 1_000), t0, &store), None);
        assert_eq!(info(&e, t0).line, "From a file");
    }

    #[test]
    fn no_session_no_info() {
        let store = FakeStore::default();
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        e.observe(&Snapshot { track: None, position_ms: 0, playing: false, rate: 1.0 }, t0, &store);
        assert_eq!(e.infos(t0), vec![(online(), None)]);
        assert_eq!(e.next_change(t0), None);
    }

    #[test]
    fn queries_from_settings() {
        assert_eq!(LyricsQuery::new(None, None, None), LyricsQuery { offset_ms: 0, dir: None, online: true });
        assert_eq!(
            LyricsQuery::new(Some(99_999), Some("  "), Some(false)),
            LyricsQuery { offset_ms: 10_000, dir: None, online: false }
        );
        assert_eq!(LyricsQuery::new(Some(-99_999), Some(" D:/Lyrics "), None).dir.as_deref(), Some("D:/Lyrics"));
        let mut plan = LyricsPlan { interval: Duration::from_millis(500), queries: Vec::new() };
        plan.add(LyricsQuery::new(Some(5), None, None));
        plan.add(LyricsQuery::new(None, None, None));
        plan.add(LyricsQuery::new(Some(5), None, None));
        assert_eq!(plan.queries, [LyricsQuery::new(None, None, None), LyricsQuery::new(Some(5), None, None)]);
    }

    /// P4v9-N1: absurd rates from a buggy player are clamped instead of panicking.
    #[test]
    fn absurd_rates_are_clamped() {
        let t0 = Instant::now();
        let mut c = Clock::default();
        c.sync(1_000, true, 1e-20, t0);
        assert!(c.when(2_000, t0).is_some(), "no panic, a time far ahead");
        c.sync(1_000, true, 1e9, t0 + Duration::from_secs(1));
        assert_eq!(c.position(t0 + Duration::from_secs(2)), 1_000 + 16_000);
        let s = 10_000_000;
        assert_eq!(reported_position_ms(0, 100 * s, 101 * s, true, f64::MIN_POSITIVE, None), 62);
    }

    /// P9v9-N2: after a failed request the cache is read again before the next one; an answer
    /// another program stored meanwhile is used without asking LRCLIB.
    #[test]
    fn a_retry_uses_an_answer_another_program_cached() {
        let store = FakeStore::default();
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        assert!(e.observe(&playing("Song", 1_100), t0, &store).is_some());
        e.fetched(&track("Song"), Err("offline".into()), t0, &store);
        // The other program got the lyrics.
        store.store(&track("Song"), &Cached::Synced(SONG.into()));
        let t1 = t0 + RETRY_MIN;
        assert_eq!(e.due_fetch(t1, &store), None, "no second request");
        assert!(matches!(info(&e, t1).status, LyricsStatus::Ready { source: LyricsSource::Cache, .. }));
    }

    /// P4v9-N3: a length that appears later is the same song: no second request, no flicker.
    #[test]
    fn a_late_length_is_the_same_song() {
        let store = FakeStore::default();
        let mut e = Engine::new(vec![online()]);
        let t0 = Instant::now();
        let without = Snapshot { track: Some(Track { duration_ms: None, ..track("Song") }), ..playing("Song", 0) };
        assert!(e.observe(&without, t0, &store).is_some());
        assert_eq!(e.observe(&playing("Song", 100), t0, &store), None, "still the same request");
        e.fetched(&Track { duration_ms: None, ..track("Song") }, Ok(Outcome::Synced(SONG.into())), t0, &store);
        assert!(matches!(info(&e, t0).status, LyricsStatus::Ready { .. }), "the answer counts for the song");
        assert!(!track("A").same_song(&track("B")));
    }
}

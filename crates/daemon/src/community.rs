//! Community application rules: the background updater.
//!
//! komorebi's community-maintained `applications.json` (see [`tessera_config::community`]) is
//! downloaded on the **updater thread**, never on the manager thread:
//!
//! * at start, once the cache is older than `[community_rules] interval_hours` (after a short
//!   delay, so that the network is up after logging in), then every interval;
//! * with conditional requests (`If-None-Match` / `If-Modified-Since`): an unchanged file costs
//!   a "304 Not Modified";
//! * HTTPS only, at most [`MAX_DOWNLOAD_SIZE`] bytes, with timeouts; failures are retried with a
//!   growing delay ([`retry_delay`]).
//!
//! A download is only accepted if it converts into rules; it is then written atomically to the
//! cache file (`community-rules.json` in the data directory) and handed to the manager
//! ([`Msg::CommunityRules`]), which converts it with the current `exclude` list and applies the
//! rules as the layer below the configured rules. A failed or invalid download keeps the last
//! good cache; without network the cache is used; without a cache Tessera runs without community
//! rules until a download succeeds.
//!
//! The scheduling is a pure function of wall clock times ([`next_check`]); the HTTP client is a
//! trait ([`Http`]), WinHTTP on Windows (`crate::win::http`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_config::community::{
    self, CACHE_VERSION, Cache, CommunityRulesConfig, CommunityStatus, MAX_DOWNLOAD_SIZE, count_entries,
};
use tessera_core::rules::Rule;

use crate::msg::Msg;
use crate::store::{self, Durability};

/// Delay of the first retry after a failure (doubled for every further failure).
pub const FIRST_RETRY_SECS: u64 = 120;
/// Longest delay between retries (it is never longer than the interval either).
pub const MAX_RETRY_SECS: u64 = 6 * 3600;
/// Delay of the first check after the daemon started (the network may not be up yet).
pub const STARTUP_DELAY_SECS: u64 = 15;
/// Longest time the updater sleeps without looking at the clock again (the monotonic clock may
/// stand still while the computer sleeps).
const MAX_SLEEP: Duration = Duration::from_secs(15 * 60);
/// A last check further in the future than this means the clock was set back: check again.
const CLOCK_SKEW_SECS: u64 = 24 * 3600;

/// A GET request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// The `https://` address.
    pub url: String,
    /// `If-None-Match`.
    pub etag: Option<String>,
    /// `If-Modified-Since`.
    pub last_modified: Option<String>,
    /// Larger bodies are an error.
    pub max_size: usize,
}

/// An answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The `ETag` header.
    pub etag: Option<String>,
    /// The `Last-Modified` header.
    pub last_modified: Option<String>,
    /// The body (empty for a 304).
    pub body: Vec<u8>,
}

/// An HTTP client (WinHTTP on Windows, a fake in tests).
pub trait Http: Send {
    /// Performs a GET request. Transport errors, timeouts and bodies larger than
    /// [`HttpRequest::max_size`] are errors; every status code is an answer.
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

/// The HTTP client of this platform.
#[must_use]
pub fn system_http() -> Box<dyn Http> {
    #[cfg(windows)]
    {
        Box::new(crate::win::http::WinHttp::default())
    }
    #[cfg(not(windows))]
    {
        Box::new(Unsupported)
    }
}

/// Downloads are only implemented on Windows.
#[cfg(not(windows))]
#[derive(Debug)]
struct Unsupported;

#[cfg(not(windows))]
impl Http for Unsupported {
    fn get(&mut self, _: &HttpRequest) -> Result<HttpResponse, String> {
        Err("downloads are only supported on Windows".into())
    }
}

impl<H: Http + ?Sized> Http for Box<H> {
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        (**self).get(request)
    }
}

/// The current time as a Unix time in seconds.
#[must_use]
pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Delay before the retry after `failures` failed checks in a row: 2 minutes, doubled for every
/// further failure, at most 6 hours and never longer than the interval.
#[must_use]
pub fn retry_delay(failures: u32, interval_secs: u64) -> u64 {
    let doubled = FIRST_RETRY_SECS.saturating_mul(1u64 << failures.saturating_sub(1).min(20));
    doubled.min(MAX_RETRY_SECS).min(interval_secs).max(1)
}

/// What decides when the next check is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Schedule {
    /// The check interval in seconds.
    pub interval_secs: u64,
    /// The last successful check of the configured address (`None`: never, or the cache is from
    /// another address).
    pub last_check: Option<u64>,
    /// Failed checks in a row.
    pub failures: u32,
    /// When the last of them failed.
    pub last_failure: Option<u64>,
    /// No check before this time (the delay after starting).
    pub not_before: u64,
}

/// When the next check is due (Unix time; a time `<= now` means "now").
///
/// A check is due an interval after the last successful one, at once without one (or when the
/// clock was set back far behind it). Failures while a check was due are retried after
/// [`retry_delay`]; a failure of an early check (`tesserac rules update`) does not move the
/// regular check.
#[must_use]
pub fn next_check(s: &Schedule, now: u64) -> u64 {
    let due = match s.last_check {
        Some(t) if t <= now.saturating_add(CLOCK_SKEW_SECS) => t.saturating_add(s.interval_secs),
        _ => 0,
    };
    let due = match s.last_failure {
        Some(failed) if s.failures > 0 && failed >= due => {
            failed.saturating_add(retry_delay(s.failures, s.interval_secs))
        }
        _ => due,
    };
    due.max(s.not_before)
}

/// Result of a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// A new file was downloaded, validated and cached.
    Updated(Box<Cache>),
    /// The file did not change.
    Unchanged,
    /// The check failed; the cache stays as it was.
    Failed(String),
}

/// The updater's state: configuration, cache metadata, failures and status. Everything except
/// [`Updater::check`] is free of input and output beyond the cache file.
#[derive(Debug)]
pub struct Updater<H: Http> {
    http: H,
    cache_path: PathBuf,
    config: CommunityRulesConfig,
    cache: Option<Cache>,
    failures: u32,
    last_failure: Option<u64>,
    not_before: u64,
    status: CommunityStatus,
}

impl<H: Http> Updater<H> {
    /// Creates the updater and reads the cache. `now`: the current Unix time (the first check
    /// waits [`STARTUP_DELAY_SECS`]).
    pub fn new(http: H, cache_path: PathBuf, config: CommunityRulesConfig, now: u64) -> Self {
        let cache = match community::load_cache(&cache_path) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("community rules: {e}; downloading them again");
                None
            }
        };
        let status = CommunityStatus { cache_file: cache_path.display().to_string(), ..CommunityStatus::default() };
        let mut updater = Self {
            http,
            cache_path,
            config,
            cache,
            failures: 0,
            last_failure: None,
            not_before: now.saturating_add(STARTUP_DELAY_SECS),
            status,
        };
        updater.refresh_status(now);
        updater
    }

    /// The cache, if it belongs to the configured address.
    fn usable_cache(&self) -> Option<&Cache> {
        self.cache.as_ref().filter(|c| c.is_from(&self.config.url))
    }

    /// The scheduling state.
    #[must_use]
    pub fn schedule(&self) -> Schedule {
        Schedule {
            interval_secs: self.config.interval_secs(),
            last_check: self.usable_cache().map(|c| c.checked_at),
            failures: self.failures,
            last_failure: self.last_failure,
            not_before: self.not_before,
        }
    }

    /// When the next check is due (`None` while disabled).
    #[must_use]
    pub fn due(&self, now: u64) -> Option<u64> {
        self.config.enabled.then(|| next_check(&self.schedule(), now))
    }

    /// Applies a changed configuration. A new address makes a check due at once (and starts
    /// over with the failures).
    pub fn configure(&mut self, config: CommunityRulesConfig, now: u64) {
        if config.url != self.config.url {
            self.failures = 0;
            self.last_failure = None;
            self.status.last_error = None;
            self.not_before = 0;
        }
        self.config = config;
        self.refresh_status(now);
    }

    /// The status (without the manager's part: rules, entries, exclusions).
    #[must_use]
    pub fn status(&self) -> CommunityStatus {
        self.status.clone()
    }

    fn refresh_status(&mut self, now: u64) {
        let cache = self.usable_cache().map(|c| (c.checked_at, c.fetched_at));
        let next = self.due(now).map(|d| d.max(now));
        let s = &mut self.status;
        s.enabled = self.config.enabled;
        s.url.clone_from(&self.config.url);
        s.interval_hours = self.config.interval_hours;
        s.last_check = cache.map(|(checked, _)| checked);
        s.downloaded_at = cache.map(|(_, fetched)| fetched);
        s.next_check = next;
    }

    /// Marks the start of a check in the status.
    pub fn begin(&mut self) {
        self.status.checking = true;
    }

    /// Checks for a new version now (whether due or not) and updates the cache.
    pub fn check(&mut self, now: u64) -> Checked {
        let result = self.fetch(now);
        self.status.checking = false;
        self.status.checks += 1;
        match &result {
            Checked::Failed(e) => {
                self.failures = self.failures.saturating_add(1);
                self.last_failure = Some(now);
                self.status.last_error = Some(e.clone());
                self.status.last_error_at = Some(now);
            }
            Checked::Updated(_) | Checked::Unchanged => {
                self.failures = 0;
                self.last_failure = None;
                self.status.last_error = None;
                self.status.last_error_at = None;
            }
        }
        self.not_before = 0;
        self.refresh_status(now);
        result
    }

    fn fetch(&mut self, now: u64) -> Checked {
        let url = self.config.url.clone();
        if let Err(e) = community::parse_https_url(&url) {
            return Checked::Failed(e);
        }
        let (etag, last_modified) =
            self.usable_cache().map(|c| (c.etag.clone(), c.last_modified.clone())).unwrap_or_default();
        let request = HttpRequest { url: url.clone(), etag, last_modified, max_size: MAX_DOWNLOAD_SIZE };
        let response = match self.http.get(&request) {
            Ok(r) => r,
            Err(e) => return Checked::Failed(e),
        };
        match response.status {
            304 => {
                let Some(mut cache) = self.usable_cache().cloned() else {
                    return Checked::Failed("the server answered \"not modified\" without a cached file".into());
                };
                cache.checked_at = now;
                // Only the time of the check changes: a failure to save it is not worth a retry.
                if let Err(e) = self.save(&cache) {
                    tracing::warn!("community rules: cannot update the cache: {e}");
                }
                self.cache = Some(cache);
                Checked::Unchanged
            }
            200 => {
                if response.body.len() > MAX_DOWNLOAD_SIZE {
                    return Checked::Failed(format!("the file is larger than {} MiB", MAX_DOWNLOAD_SIZE >> 20));
                }
                let text = match String::from_utf8(response.body) {
                    Ok(t) => t.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(t),
                    Err(_) => return Checked::Failed("the file is not UTF-8 text".into()),
                };
                if let Err(e) = community::convert(&text, &[]) {
                    return Checked::Failed(format!("the downloaded file was rejected: {e}"));
                }
                let unchanged = self.usable_cache().is_some_and(|c| c.text == text);
                let cache = Cache {
                    version: CACHE_VERSION,
                    source: url,
                    fetched_at: if unchanged { self.usable_cache().map_or(now, |c| c.fetched_at) } else { now },
                    checked_at: now,
                    etag: response.etag,
                    last_modified: response.last_modified,
                    entries: count_entries(&text),
                    text,
                };
                if let Err(e) = self.save(&cache) {
                    return Checked::Failed(format!("cannot write {}: {e}", self.cache_path.display()));
                }
                self.cache = Some(cache.clone());
                if unchanged { Checked::Unchanged } else { Checked::Updated(Box::new(cache)) }
            }
            404 => Checked::Failed(format!("{url} was not found (HTTP 404)")),
            status => Checked::Failed(format!("the server answered with HTTP status {status}")),
        }
    }

    fn save(&self, cache: &Cache) -> std::io::Result<()> {
        let data = serde_json::to_vec_pretty(cache).map_err(std::io::Error::other)?;
        store::write_atomic(&self.cache_path, &data, Durability::Durable)
    }
}

/// Requests to the updater thread.
#[derive(Debug)]
enum Control {
    Configure(CommunityRulesConfig),
    CheckNow,
}

/// Handle of the updater thread. Dropping it ends the thread (a download in progress finishes
/// first; nothing waits for it).
#[derive(Debug)]
pub struct Handle {
    tx: Sender<Control>,
    status: Arc<Mutex<CommunityStatus>>,
}

impl Handle {
    /// Applies a changed `[community_rules]` section.
    pub fn configure(&self, config: CommunityRulesConfig) {
        let _ = self.tx.send(Control::Configure(config));
    }

    /// Checks for a new version now.
    pub fn check_now(&self) {
        if let Ok(mut s) = self.status.lock() {
            s.checking = true;
        }
        let _ = self.tx.send(Control::CheckNow);
    }

    /// The updater's status.
    #[must_use]
    pub fn status(&self) -> CommunityStatus {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Starts the updater thread. New downloads are sent to the manager as [`Msg::CommunityRules`].
pub fn spawn(
    http: Box<dyn Http>,
    cache_path: PathBuf,
    config: CommunityRulesConfig,
    msg_tx: Sender<Msg>,
) -> std::io::Result<Handle> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let status = Arc::new(Mutex::new(CommunityStatus::default()));
    let shared = Arc::clone(&status);
    std::thread::Builder::new().name("tessera-community-rules".into()).spawn(move || {
        let updater = Updater::new(http, cache_path, config, unix_now());
        run(updater, &rx, &shared, &msg_tx);
    })?;
    Ok(Handle { tx, status })
}

fn run<H: Http>(
    mut updater: Updater<H>,
    rx: &Receiver<Control>,
    shared: &Mutex<CommunityStatus>,
    msg_tx: &Sender<Msg>,
) {
    let publish = |u: &Updater<H>| {
        *shared.lock().unwrap_or_else(PoisonError::into_inner) = u.status();
    };
    let check = |u: &mut Updater<H>| {
        u.begin();
        publish(u);
        match u.check(unix_now()) {
            Checked::Updated(cache) => {
                tracing::info!(entries = cache.entries, "community rules: downloaded a new version");
                let _ = msg_tx.send(Msg::CommunityRules(cache));
            }
            Checked::Unchanged => tracing::debug!("community rules: no new version"),
            Checked::Failed(e) => {
                let retry = u.due(unix_now()).map(|d| d.saturating_sub(unix_now()) / 60);
                tracing::warn!(retry_in_minutes = ?retry, "community rules: the check failed: {e}");
            }
        }
        publish(u);
    };
    publish(&updater);
    loop {
        let now = unix_now();
        let wait =
            updater.due(now).map_or(MAX_SLEEP, |due| Duration::from_secs(due.saturating_sub(now)).min(MAX_SLEEP));
        match rx.recv_timeout(wait) {
            Ok(Control::CheckNow) => check(&mut updater),
            Ok(Control::Configure(config)) => {
                updater.configure(config, unix_now());
                publish(&updater);
            }
            Err(RecvTimeoutError::Timeout) => {
                if updater.due(unix_now()).is_some_and(|due| due <= unix_now()) {
                    check(&mut updater);
                } else {
                    updater.refresh_status(unix_now());
                    publish(&updater);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Converts the cached file with the configuration: the rules to apply (none while disabled or
/// when the cache belongs to another address) and the status fields that describe them.
#[must_use]
pub fn rules_from(cache: Option<&Cache>, config: &CommunityRulesConfig) -> (Vec<Rule>, CommunityStatus) {
    let mut status = CommunityStatus::default();
    let Some(cache) = cache.filter(|c| config.enabled && c.is_from(&config.url)) else {
        return (Vec::new(), status);
    };
    match community::convert(&cache.text, &config.exclude) {
        Ok(c) => {
            status.entries = c.entries.len();
            status.rules = c.rules.len();
            status.excluded = c.excluded;
            status.skipped = c.skipped;
            (c.rules, status)
        }
        Err(e) => {
            // Downloads are validated before they are cached; this is a damaged file.
            tracing::warn!("community rules: the cached file cannot be used: {e}");
            (Vec::new(), status)
        }
    }
}

/// How many rules of `new` are not in `old` and how many of `old` are not in `new` (as
/// multisets).
#[must_use]
pub fn diff(old: &[Rule], new: &[Rule]) -> (usize, usize) {
    let key = |r: &Rule| serde_json::to_string(r).unwrap_or_default();
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    for r in old {
        *counts.entry(key(r)).or_default() -= 1;
    }
    for r in new {
        *counts.entry(key(r)).or_default() += 1;
    }
    let added = counts.values().filter(|n| **n > 0).map(|n| n.unsigned_abs()).sum::<u64>();
    let removed = counts.values().filter(|n| **n < 0).map(|n| n.unsigned_abs()).sum::<u64>();
    (usize::try_from(added).unwrap_or(usize::MAX), usize::try_from(removed).unwrap_or(usize::MAX))
}

#[cfg(test)]
mod tests;

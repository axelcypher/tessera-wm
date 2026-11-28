//! Community application rules: the background updater.
//!
//! komorebi's community-maintained `applications.json` (see [`tessera_config::community`]) is
//! downloaded, converted and compiled on the **updater thread**, never on the manager thread:
//!
//! * at start, once the cache is older than `[community_rules] interval_hours` (after a short
//!   delay, so that the network is up after logging in), then every interval;
//! * with conditional requests (`If-None-Match` / `If-Modified-Since`): an unchanged file costs
//!   a "304 Not Modified";
//! * HTTPS only, at most [`MAX_DOWNLOAD_SIZE`] bytes, with timeouts; failures are retried with a
//!   growing delay ([`retry_delay`]).
//!
//! A download is only accepted if it converts into rules within the limits of the community rules
//! ([`tessera_config::community::BUDGET`]); it is then written atomically to the cache file
//! (`community-rules.json` in the data directory). The thread converts the file with the
//! `exclude` list, compiles the rules once and hands the compiled layer to the manager
//! ([`Msg::CommunityRules`] with a [`Prepared`]); the manager only swaps it in, and reloads,
//! runtime rules and restarts reuse it. The cache is read and compiled the same way at start,
//! and a cache that exceeds the limits is not used. A failed or invalid download keeps the last
//! good cache; without network the cache is used; without a cache Tessera runs without community
//! rules until a download succeeds.
//!
//! The scheduling is a pure function of wall clock times ([`next_check`]); the HTTP client
//! ([`Http`], WinHTTP on Windows: `crate::win::http`) and the clock ([`Clock`]) are traits.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_config::community::{
    self, CACHE_VERSION, Cache, CommunityRulesConfig, CommunityStatus, Compiled, MAX_DOWNLOAD_SIZE, Overridden,
    Overrides, Uncovered, count_entries,
};
use tessera_core::rules::{Rule, RuleLayer, RuleSet};

use crate::msg::Msg;
use crate::store::{self, Durability};

/// Delay of the first retry after a failure (doubled for every further failure).
pub const FIRST_RETRY_SECS: u64 = 120;
/// Longest delay between retries (it is never longer than the interval either).
pub const MAX_RETRY_SECS: u64 = 6 * 3600;
/// Delay of the first check after the daemon started with a cache that is due (the network may
/// not be up yet; the cache is in use meanwhile).
pub const STARTUP_DELAY_SECS: u64 = 15;
/// Delay of the first check after the daemon started without a usable cache (the windows that
/// are open already follow the rules once they arrive, see `WindowManager::set_community_layer`).
pub const FIRST_START_DELAY_SECS: u64 = 3;
/// Longest time the updater sleeps without looking at the clock again (the monotonic clock may
/// stand still while the computer sleeps).
const MAX_SLEEP: Duration = Duration::from_secs(15 * 60);
/// A last check further in the future than this means the clock was set back: check again.
const CLOCK_SKEW_SECS: u64 = 24 * 3600;

/// A GET request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HttpRequest {
    /// The `https://` address.
    pub url: String,
    /// `If-None-Match`.
    pub etag: Option<String>,
    /// `If-Modified-Since`.
    pub last_modified: Option<String>,
    /// Larger bodies are an error.
    pub max_size: usize,
    /// `Accept` (`None`: the client's default).
    pub accept: Option<&'static str>,
    /// A GitHub token, sent as `Authorization: Bearer …` (the updater, see
    /// [`crate::updater`]). Only sent to `https://api.github.com` (the client refuses other hosts),
    /// and a request with a token never follows a redirect: the next host must not get it.
    pub token: Option<Token>,
    /// Do not follow redirects: a 3xx is the answer, with its [`HttpResponse::location`].
    pub no_redirects: bool,
}

/// A GitHub token (from the credential manager, see [`crate::updater::System::token`]). Its
/// `Debug` does not show it, and it holds only visible ASCII characters (it goes into a header).
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

/// Longest token accepted (GitHub's tokens have 40 to 93 characters).
const MAX_TOKEN_LEN: usize = 1024;

impl Token {
    /// The token in `text` (surrounding white space is removed), or `None` if it is empty, too
    /// long or holds anything but visible ASCII characters (no line breaks: it goes into a
    /// header).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim();
        (!t.is_empty() && t.len() <= MAX_TOKEN_LEN && t.bytes().all(|b| b.is_ascii_graphic()))
            .then(|| Self(t.to_owned()))
    }

    /// The token in the password of a credential: UTF-16LE (as `cmdkey` and Windows store it) or
    /// UTF-8.
    #[must_use]
    pub fn from_credential_blob(blob: &[u8]) -> Option<Self> {
        if blob.len().is_multiple_of(2) {
            let units: Vec<u16> = blob.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            if let Some(token) = String::from_utf16(&units).ok().and_then(|t| Self::parse(&t)) {
                return Some(token);
            }
        }
        std::str::from_utf8(blob).ok().and_then(Self::parse)
    }

    /// The token itself (for the `Authorization` header only).
    #[must_use]
    pub fn secret(&self) -> &str {
        &self.0
    }
}

/// The only host a token is sent to (GitHub's API).
pub const TOKEN_HOST: &str = "api.github.com";

/// The request headers of `req` for the client (CRLF-terminated lines; `host` is the request's
/// host). A token is refused unless the host is [`TOKEN_HOST`] and redirects are not followed.
pub fn request_headers(req: &HttpRequest, host: &str) -> Result<String, String> {
    let mut headers = String::new();
    let mut add = |name: &str, value: &str| {
        // A value with a control character (a line break) would start another header: an ETag
        // or date the server sent must not add one.
        if value.chars().any(char::is_control) {
            return Err(format!("invalid value of the request header {name}"));
        }
        headers.push_str(&format!("{name}: {value}\r\n"));
        Ok(())
    };
    if let Some(etag) = &req.etag {
        add("If-None-Match", etag)?;
    }
    if let Some(date) = &req.last_modified {
        add("If-Modified-Since", date)?;
    }
    if let Some(accept) = req.accept {
        add("Accept", accept)?;
    }
    if host == TOKEN_HOST {
        add("X-GitHub-Api-Version", "2022-11-28")?;
    }
    if let Some(token) = &req.token {
        if host != TOKEN_HOST || !req.no_redirects {
            return Err(format!("a token is only sent to {TOKEN_HOST}, without following redirects"));
        }
        add("Authorization", &format!("Bearer {}", token.secret()))?;
    }
    Ok(headers)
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
    /// The `Location` header of a redirect (requests with [`HttpRequest::no_redirects`]).
    pub location: Option<String>,
    /// The body (empty for a 304 and a redirect).
    pub body: Vec<u8>,
}

/// An HTTP client (WinHTTP on Windows, a fake in tests).
pub trait Http: Send {
    /// Performs a GET request. Transport errors, timeouts and bodies larger than
    /// [`HttpRequest::max_size`] are errors; every status code is an answer.
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String>;

    /// Like [`Self::get`], for large files (the updater's installer): the whole request may take
    /// up to `deadline`, and `progress` is told the bytes read so far and the size, once known.
    fn download(
        &mut self,
        request: &HttpRequest,
        deadline: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        let _ = (deadline, progress);
        self.get(request)
    }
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

    fn download(
        &mut self,
        request: &HttpRequest,
        deadline: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        (**self).download(request, deadline, progress)
    }
}

/// The current time as a Unix time in seconds.
#[must_use]
pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The updater's clock (a fake in tests).
pub trait Clock: Send {
    /// The current Unix time in seconds.
    fn now(&self) -> u64;

    /// Longest time the updater waits without looking at the clock again.
    fn max_sleep(&self) -> Duration {
        MAX_SLEEP
    }
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        unix_now()
    }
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

/// The community rules ready to apply: converted with the configuration and compiled on the
/// updater thread, with what the status reports about them.
#[derive(Debug, Default)]
pub struct Prepared {
    /// Increases with every new version handed to the manager (0: none yet).
    pub generation: u64,
    /// The compiled rules (empty while disabled, without a cache or with the cache of another
    /// address).
    pub layer: Arc<RuleLayer>,
    /// Applications in the file.
    pub entries: usize,
    /// Rules left out because of `exclude`.
    pub excluded: usize,
    /// Rules that could not be converted or exceed the limits.
    pub skipped: Vec<String>,
    /// Community rules the configured rules override.
    pub overridden: Vec<Overridden>,
    /// Community `ignore`s that configured rules for the same application do not cover.
    pub uncovered: Vec<Uncovered>,
    /// Rules added and removed compared with the previous version.
    pub added: usize,
    /// See [`Self::added`].
    pub removed: usize,
    /// What led to it (logged): `cache`, `download` or `configuration`.
    pub source: &'static str,
}

/// A cached file compiled with an `exclude` list.
#[derive(Debug)]
struct Memo {
    text: String,
    exclude: Vec<String>,
    compiled: Result<Arc<Compiled>, String>,
}

/// The updater's state: configuration, cache metadata, failures, status and the compiled rules.
/// Everything except [`Updater::check`] is free of input and output beyond the cache file.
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
    /// The configured rules (to report the community rules they override).
    user_rules: Vec<Rule>,
    /// The last compilation (the download is compiled when it is validated, and used as is).
    memo: Option<Memo>,
    /// What [`Self::prepare`] produced last.
    prepared: Arc<Prepared>,
}

impl<H: Http> Updater<H> {
    /// Creates the updater, removes temporary files an interrupted write left behind, reads the
    /// cache and compiles it (a cache that cannot be used is downloaded again). `now`: the current
    /// Unix time (the first check waits [`STARTUP_DELAY_SECS`], or [`FIRST_START_DELAY_SECS`]
    /// without a usable cache).
    pub fn new(http: H, cache_path: PathBuf, config: CommunityRulesConfig, now: u64) -> Self {
        let stale = store::remove_stale_temp_files(&cache_path);
        if stale > 0 {
            tracing::info!(files = stale, "community rules: removed temporary files of an interrupted write");
        }
        let mut cache = match community::load_cache(&cache_path) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("community rules: {e}; downloading them again");
                None
            }
        };
        let mut memo = None;
        if let Some(c) = cache.as_ref().filter(|c| c.is_from(&config.url)) {
            let compiled = community::compile(&c.text, &config.exclude).map(Arc::new);
            if let Err(e) = &compiled {
                tracing::warn!("community rules: the cached file cannot be used ({e}); downloading it again");
                cache = None;
            } else {
                memo = Some(Memo { text: c.text.clone(), exclude: config.exclude.clone(), compiled });
            }
        }
        let usable = cache.as_ref().is_some_and(|c| c.is_from(&config.url));
        let delay = if usable { STARTUP_DELAY_SECS } else { FIRST_START_DELAY_SECS };
        let status = CommunityStatus { cache_file: cache_path.display().to_string(), ..CommunityStatus::default() };
        let mut updater = Self {
            http,
            cache_path,
            config,
            cache,
            failures: 0,
            last_failure: None,
            not_before: now.saturating_add(delay),
            status,
            user_rules: Vec::new(),
            memo,
            prepared: Arc::default(),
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

    /// Sets the configured rules (the status lists the community rules they override).
    pub fn set_user_rules(&mut self, rules: Vec<Rule>) {
        self.user_rules = rules;
    }

    /// The status (without the parts that describe the rules applied: see [`Prepared`]).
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

    /// Checks for a new version now (whether due or not) and updates the cache. A failure of a
    /// check that was not due yet (`tesserac rules update`) is reported but does not count for
    /// the back-off of the regular checks.
    pub fn check(&mut self, now: u64) -> Checked {
        let due = self.due(now).is_some_and(|d| d <= now);
        let result = self.fetch(now);
        self.finish(now, due, &result);
        result
    }

    /// Records the end of a check (also one that ended with an internal error).
    fn finish(&mut self, now: u64, due: bool, result: &Checked) {
        self.status.checking = false;
        self.status.checks += 1;
        match result {
            Checked::Failed(e) => {
                if due {
                    self.failures = self.failures.saturating_add(1);
                    self.last_failure = Some(now);
                }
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
        if due || !matches!(result, Checked::Failed(_)) {
            // A failed early check leaves the start-up delay as it is.
            self.not_before = 0;
        }
        self.refresh_status(now);
    }

    fn fetch(&mut self, now: u64) -> Checked {
        let url = self.config.url.clone();
        if let Err(e) = community::parse_https_url(&url) {
            return Checked::Failed(e);
        }
        let (etag, last_modified) =
            self.usable_cache().map(|c| (c.etag.clone(), c.last_modified.clone())).unwrap_or_default();
        let request = HttpRequest {
            url: url.clone(),
            etag,
            last_modified,
            max_size: MAX_DOWNLOAD_SIZE,
            ..HttpRequest::default()
        };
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
                let unchanged = self.usable_cache().is_some_and(|c| c.text == text);
                if !unchanged {
                    // Validated within the limits, and compiled for use at the same time.
                    match community::compile(&text, &self.config.exclude) {
                        Ok(compiled) => {
                            self.memo = Some(Memo {
                                text: text.clone(),
                                exclude: self.config.exclude.clone(),
                                compiled: Ok(Arc::new(compiled)),
                            });
                        }
                        Err(e) => return Checked::Failed(format!("the downloaded file was rejected: {e}")),
                    }
                }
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

    /// The cache converted with the configuration and compiled (reused while the cache and
    /// `exclude` stay the same). `None` while disabled or without a usable cache.
    fn compiled(&mut self) -> Option<Result<Arc<Compiled>, String>> {
        if !self.config.enabled {
            return None;
        }
        let text = self.usable_cache()?.text.clone();
        let fresh = self.memo.as_ref().is_some_and(|m| m.text == text && m.exclude == self.config.exclude);
        if !fresh {
            let compiled = community::compile(&text, &self.config.exclude).map(Arc::new);
            if let Err(e) = &compiled {
                // Downloads are validated before they are cached: a damaged file.
                tracing::warn!("community rules: the cached file cannot be used: {e}");
            }
            self.memo = Some(Memo { text, exclude: self.config.exclude.clone(), compiled });
        }
        self.memo.as_ref().map(|m| m.compiled.clone())
    }

    /// Converts and compiles the cache for the configuration and the configured rules. Returns
    /// the result if it differs from the last one (`source` says why, for the log).
    pub fn prepare(&mut self, source: &'static str) -> Option<Arc<Prepared>> {
        let compiled = match self.compiled() {
            Some(Ok(c)) => Some(c),
            Some(Err(_)) | None => None,
        };
        let layer = compiled.as_ref().map_or_else(Arc::default, |c| Arc::clone(&c.layer));
        let (entries, excluded, skipped) = compiled.as_ref().map_or((0, 0, Vec::new()), |c| {
            (c.converted.entries.len(), c.converted.excluded, c.converted.skipped.clone())
        });
        let Overrides { overridden, uncovered } = match (&compiled, self.user_rules.is_empty()) {
            (Some(c), false) => match RuleSet::compile(&self.user_rules) {
                Ok(user) => c.overrides(&user),
                Err(_) => Overrides::default(),
            },
            _ => Overrides::default(),
        };
        let last = &self.prepared;
        let last_rules: Vec<Rule> = last.layer.rules().cloned().collect();
        let new_rules = compiled.as_ref().map(|c| c.converted.rules.as_slice()).unwrap_or_default();
        // The same rules and the same exempt executables (`exclude` may change only those).
        let same_rules = new_rules == last_rules.as_slice() && layer.exempt() == last.layer.exempt();
        if same_rules
            && entries == last.entries
            && excluded == last.excluded
            && skipped == last.skipped
            && overridden == last.overridden
            && uncovered == last.uncovered
        {
            return None;
        }
        let (added, removed) = diff(&last_rules, new_rules);
        // The same rules keep the compiled layer the manager has (nothing is evaluated again).
        let layer = if same_rules { Arc::clone(&last.layer) } else { layer };
        let prepared = Arc::new(Prepared {
            generation: last.generation + 1,
            layer,
            entries,
            excluded,
            skipped,
            overridden,
            uncovered,
            added,
            removed,
            source,
        });
        self.prepared = Arc::clone(&prepared);
        Some(prepared)
    }

    /// What [`Self::prepare`] produced last (generation 0: nothing yet).
    #[must_use]
    pub fn prepared(&self) -> Arc<Prepared> {
        Arc::clone(&self.prepared)
    }
}

/// Requests to the updater thread.
#[derive(Debug)]
enum Control {
    /// The `[community_rules]` section and the configured rules.
    Configure(CommunityRulesConfig, Vec<Rule>),
    CheckNow,
}

/// What the updater thread shares with its handle.
#[derive(Debug, Default)]
struct Shared {
    status: Mutex<CommunityStatus>,
    /// `Configure` requests handled (see [`Handle::status`]).
    configured: AtomicU64,
}

impl Shared {
    fn status(&self) -> std::sync::MutexGuard<'_, CommunityStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Handle of the updater thread. Dropping it ends the thread (a download in progress finishes
/// first; nothing waits for it).
#[derive(Debug)]
pub struct Handle {
    tx: Sender<Control>,
    shared: Arc<Shared>,
    /// `Configure` requests sent.
    configures: AtomicU64,
    /// The rules of the cache, compiled at start.
    initial: Receiver<Arc<Prepared>>,
}

/// The error of requests to an updater thread that ended.
pub const NOT_RUNNING: &str = "the community rules updater is not running";

impl Handle {
    /// Applies a changed `[community_rules]` section or changed configured rules: the thread
    /// converts and compiles the rules again if needed and sends them to the manager.
    pub fn configure(&self, config: CommunityRulesConfig, user_rules: Vec<Rule>) {
        if self.tx.send(Control::Configure(config, user_rules)).is_ok() {
            self.configures.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Checks for a new version now. Fails if the thread ended.
    pub fn check_now(&self) -> Result<(), String> {
        // Marked while the status is locked: the thread cannot publish the end of the check
        // before the mark.
        let mut status = self.shared.status();
        if self.tx.send(Control::CheckNow).is_err() {
            return Err(NOT_RUNNING.to_owned());
        }
        status.checking = true;
        Ok(())
    }

    /// The updater's status (`preparing` while configuration changes are being handled).
    #[must_use]
    pub fn status(&self) -> CommunityStatus {
        let mut s = self.shared.status().clone();
        s.preparing |= self.configures.load(Ordering::SeqCst) != self.shared.configured.load(Ordering::SeqCst);
        s
    }

    /// Waits at most `timeout` for the rules of the cache (compiled when the thread starts).
    #[must_use]
    pub fn initial(&self, timeout: Duration) -> Option<Arc<Prepared>> {
        self.initial.recv_timeout(timeout).ok()
    }
}

/// Starts the updater thread with the system clock and no configured rules (see [`spawn_with`]).
pub fn spawn(
    http: Box<dyn Http>,
    cache_path: PathBuf,
    config: CommunityRulesConfig,
    msg_tx: Sender<Msg>,
) -> std::io::Result<Handle> {
    spawn_with(http, Box::new(SystemClock), cache_path, config, Vec::new(), msg_tx)
}

/// Starts the updater thread. It reads and compiles the cache first ([`Handle::initial`]), then
/// sends every new version of the compiled rules to the manager as [`Msg::CommunityRules`].
pub fn spawn_with(
    http: Box<dyn Http>,
    clock: Box<dyn Clock>,
    cache_path: PathBuf,
    config: CommunityRulesConfig,
    user_rules: Vec<Rule>,
    msg_tx: Sender<Msg>,
) -> std::io::Result<Handle> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let (initial_tx, initial) = crossbeam_channel::bounded(1);
    let shared = Arc::new(Shared::default());
    shared.status().preparing = true;
    let thread_shared = Arc::clone(&shared);
    std::thread::Builder::new().name("tessera-community-rules".into()).spawn(move || {
        let shared = thread_shared;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut updater = Updater::new(http, cache_path, config, clock.now());
            updater.set_user_rules(user_rules);
            if let Err(e) = guarded(|| updater.prepare("cache")) {
                tracing::error!("community rules: {e}");
            }
            let prepared = updater.prepared();
            if prepared.generation > 0 {
                let _ = msg_tx.send(Msg::CommunityRules(Arc::clone(&prepared)));
            }
            let _ = initial_tx.try_send(prepared);
            run(updater, &*clock, &rx, &shared, &msg_tx);
        }));
        if let Err(panic) = result {
            tracing::error!("community rules: the updater stopped after an internal error: {}", panic_message(&*panic));
            let mut s = shared.status();
            s.checking = false;
            s.preparing = false;
            s.next_check = None;
            s.last_error = Some(format!("{NOT_RUNNING} (internal error)"));
        }
    })?;
    Ok(Handle { tx, shared, configures: AtomicU64::new(0), initial })
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Runs `f`, turning a panic into an error (the updater thread keeps running).
fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|p| format!("internal error: {}", panic_message(&*p)))
}

fn run<H: Http>(
    mut updater: Updater<H>,
    clock: &dyn Clock,
    rx: &Receiver<Control>,
    shared: &Shared,
    msg_tx: &Sender<Msg>,
) {
    let publish = |u: &Updater<H>| {
        *shared.status() = u.status();
    };
    let send = |prepared: Result<Option<Arc<Prepared>>, String>| match prepared {
        Ok(Some(p)) => {
            let _ = msg_tx.send(Msg::CommunityRules(p));
        }
        Ok(None) => {}
        Err(e) => tracing::error!("community rules: {e}"),
    };
    let check = |u: &mut Updater<H>| {
        u.begin();
        publish(u);
        let now = clock.now();
        let due = u.due(now).is_some_and(|d| d <= now);
        let result = guarded(|| u.check(now)).unwrap_or_else(|e| {
            let failed = Checked::Failed(e);
            u.finish(now, due, &failed);
            failed
        });
        match result {
            Checked::Updated(cache) => {
                tracing::info!(entries = cache.entries, "community rules: downloaded a new version");
                send(guarded(|| u.prepare("download")));
            }
            Checked::Unchanged => tracing::debug!("community rules: no new version"),
            Checked::Failed(e) => {
                let now = clock.now();
                let retry = u.due(now).map(|d| d.saturating_sub(now) / 60);
                tracing::warn!(retry_in_minutes = ?retry, "community rules: the check failed: {e}");
            }
        }
        publish(u);
    };
    publish(&updater);
    loop {
        let now = clock.now();
        let max = clock.max_sleep();
        let wait = updater.due(now).map_or(max, |due| Duration::from_secs(due.saturating_sub(now)).min(max));
        match rx.recv_timeout(wait) {
            Ok(Control::CheckNow) => check(&mut updater),
            Ok(Control::Configure(config, rules)) => {
                updater.configure(config, clock.now());
                updater.set_user_rules(rules);
                send(guarded(|| updater.prepare("configuration")));
                publish(&updater);
                // After the rules were sent: a status asked for later (through the manager, which
                // handles messages in order) describes them.
                shared.configured.fetch_add(1, Ordering::SeqCst);
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = clock.now();
                if updater.due(now).is_some_and(|due| due <= now) {
                    check(&mut updater);
                } else {
                    updater.refresh_status(now);
                    publish(&updater);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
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

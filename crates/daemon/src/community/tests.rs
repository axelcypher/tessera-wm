#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tessera_config::community::{CommunityRulesConfig, DEFAULT_URL, load_cache};
use tessera_core::rules::{Matcher, RuleAction};

use super::*;

const V1: &str = r#"{"Calculator": {"floating": [{"kind": "Exe", "id": "CalculatorApp.exe", "matching_strategy": "Equals"}]},
    "Steam": {"ignore": [{"kind": "Class", "id": "SteamPopup", "matching_strategy": "Equals"}]}}"#;
const V2: &str = r#"{"Calculator": {"floating": [{"kind": "Exe", "id": "CalculatorApp.exe", "matching_strategy": "Equals"}]},
    "Zoom": {"floating": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]},
    "Steam": {"ignore": [{"kind": "Class", "id": "SteamPopup", "matching_strategy": "Equals"}]}}"#;

/// A fake HTTP client: answers from a queue and records the requests.
#[derive(Clone, Default)]
struct Fake {
    answers: Arc<Mutex<VecDeque<Result<HttpResponse, String>>>>,
    requests: Arc<Mutex<Vec<HttpRequest>>>,
}

impl Fake {
    fn answer(&self, a: Result<HttpResponse, String>) {
        self.answers.lock().unwrap().push_back(a);
    }

    fn ok(&self, body: &str, etag: &str) {
        self.answer(Ok(HttpResponse {
            status: 200,
            etag: Some(etag.into()),
            last_modified: None,
            location: None,
            body: body.as_bytes().to_vec(),
        }));
    }

    fn status(&self, status: u16) {
        self.answer(Ok(HttpResponse { status, ..HttpResponse::default() }));
    }

    fn last_request(&self) -> HttpRequest {
        self.requests.lock().unwrap().last().cloned().unwrap()
    }
}

impl Http for Fake {
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests.lock().unwrap().push(request.clone());
        self.answers.lock().unwrap().pop_front().unwrap_or_else(|| Err("no answer queued".into()))
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-community-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn cache(&self) -> PathBuf {
        self.0.join("community-rules.json")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const T0: u64 = 1_700_000_000;
const DAY: u64 = 24 * 3600;

fn updater(cache: &Path, fake: &Fake) -> Updater<Fake> {
    Updater::new(fake.clone(), cache.to_path_buf(), CommunityRulesConfig::default(), T0)
}

fn rules_of(cache: &Cache, exclude: &[&str]) -> Vec<Rule> {
    let exclude: Vec<String> = exclude.iter().map(|s| (*s).to_owned()).collect();
    community::convert(&cache.text, &exclude).unwrap().rules
}

#[test]
fn download_then_not_modified() {
    let dir = Dir::new("download");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    // No cache: the first check is due once the (short) start-up delay has passed.
    assert_eq!(u.due(T0), Some(T0 + FIRST_START_DELAY_SECS));
    fake.ok(V1, "\"v1\"");
    let Checked::Updated(cache) = u.check(T0 + 20) else { panic!("expected an update") };
    assert_eq!(fake.last_request().etag, None);
    assert_eq!(fake.last_request().max_size, MAX_DOWNLOAD_SIZE);
    assert_eq!((cache.entries, cache.fetched_at, cache.checked_at), (2, T0 + 20, T0 + 20));
    assert_eq!(load_cache(&dir.cache()).unwrap().as_ref(), Some(&*cache), "written to the cache file");
    assert_eq!(rules_of(&cache, &[]).len(), 2);
    assert_eq!(u.due(T0 + 20), Some(T0 + 20 + DAY));
    let status = u.status();
    assert_eq!((status.last_check, status.downloaded_at, status.checks), (Some(T0 + 20), Some(T0 + 20), 1));

    // The next check is conditional; "not modified" only moves the time of the last check.
    fake.status(304);
    assert_eq!(u.check(T0 + DAY + 20), Checked::Unchanged);
    assert_eq!(fake.last_request().etag.as_deref(), Some("\"v1\""));
    let cached = load_cache(&dir.cache()).unwrap().unwrap();
    assert_eq!((cached.fetched_at, cached.checked_at), (T0 + 20, T0 + DAY + 20));
    assert_eq!(u.due(T0 + DAY + 20), Some(T0 + 2 * DAY + 20));

    // A new version replaces the cache.
    fake.ok(V2, "\"v2\"");
    let Checked::Updated(cache) = u.check(T0 + 2 * DAY) else { panic!("expected an update") };
    assert_eq!(rules_of(&cache, &[]).len(), 3);
    assert_eq!(cache.etag.as_deref(), Some("\"v2\""));
    // The same text again (a server without ETag) is no update.
    fake.ok(V2, "\"v2b\"");
    assert_eq!(u.check(T0 + 3 * DAY), Checked::Unchanged);
}

#[test]
fn failures_keep_the_last_good_cache_and_back_off() {
    let dir = Dir::new("failures");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    fake.ok(V1, "\"v1\"");
    assert!(matches!(u.check(T0), Checked::Updated(_)));
    let good = load_cache(&dir.cache()).unwrap().unwrap();
    let mut now = T0 + DAY;
    let large = "x".repeat(MAX_DOWNLOAD_SIZE + 1);
    let response = |status: u16, body: &[u8]| -> Result<HttpResponse, String> {
        Ok(HttpResponse { status, etag: Some("\"x\"".into()), body: body.to_vec(), ..HttpResponse::default() })
    };
    let failures = [
        (response(404, b""), "not found (HTTP 404)"),
        (response(500, b""), "HTTP status 500"),
        (Err("timed out".to_owned()), "timed out"),
        (response(200, large.as_bytes()), "larger than 4 MiB"),
        (response(200, b"{ not json"), "not valid JSON"),
        (response(200, b"{}"), "no rules"),
        (response(200, &[0xff, 0xfe, 0]), "UTF-8"),
        (
            response(200, br#"{"A": {"ignore": [{"kind": "Title", "id": "\\w{50}", "matching_strategy": "Regex"}]}}"#),
            "no usable rules",
        ),
    ];
    for (n, (answer, message)) in failures.into_iter().enumerate() {
        fake.answer(answer);
        let Checked::Failed(e) = u.check(now) else { panic!("expected a failure for {message}") };
        assert!(e.contains(message), "{e}");
        assert_eq!(load_cache(&dir.cache()).unwrap().as_ref(), Some(&good), "the last good cache stays");
        let status = u.status();
        assert_eq!(status.last_error.as_deref(), Some(e.as_str()));
        assert_eq!(status.last_error_at, Some(now));
        let failures = u32::try_from(n + 1).unwrap();
        assert_eq!(u.due(now), Some(now + retry_delay(failures, DAY)));
        // A manual check before the retry fails too: reported, but the back-off stays.
        fake.answer(Err("offline".into()));
        assert!(matches!(u.check(now + 1), Checked::Failed(e) if e == "offline"));
        assert_eq!(u.status().last_error_at, Some(now + 1));
        assert_eq!(u.due(now + 1), Some(now + retry_delay(failures, DAY)), "manual failures do not count");
        now += retry_delay(failures, DAY);
    }
    // Success clears the failures and the error.
    fake.status(304);
    assert_eq!(u.check(now + 60), Checked::Unchanged);
    assert_eq!(u.status().last_error, None);
    assert_eq!(u.due(now + 60), Some(now + 60 + DAY));
}

#[test]
fn a_304_without_cache_is_a_failure() {
    let dir = Dir::new("304");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    fake.status(304);
    assert!(matches!(u.check(T0), Checked::Failed(e) if e.contains("not modified")));
}

#[test]
fn the_cache_of_another_address_is_not_used() {
    let dir = Dir::new("address");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    fake.ok(V1, "\"v1\"");
    assert!(matches!(u.check(T0), Checked::Updated(_)));
    assert_eq!(u.prepare("download").unwrap().layer.len(), 2);
    let other = CommunityRulesConfig { url: "https://mirror.example/apps.json".into(), ..Default::default() };
    u.configure(other, T0 + 10);
    assert!(u.prepare("configuration").unwrap().layer.is_empty(), "rules of another address are not applied");
    assert_eq!(u.due(T0 + 10), Some(0), "a new address is checked at once");
    fake.ok(V2, "\"m\"");
    assert!(matches!(u.check(T0 + 10), Checked::Updated(c) if c.source == "https://mirror.example/apps.json"));
    assert_eq!(fake.last_request().etag, None, "no conditional request with another address's ETag");
    assert_eq!(fake.last_request().url, "https://mirror.example/apps.json");
    // Disabled: nothing is due.
    u.configure(CommunityRulesConfig { enabled: false, ..Default::default() }, T0 + 20);
    assert_eq!(u.due(T0 + 20), None);
    assert_eq!(u.status().next_check, None);
}

#[test]
fn a_broken_cache_file_is_ignored() {
    let dir = Dir::new("broken");
    std::fs::write(dir.cache(), b"{ broken").unwrap();
    let fake = Fake::default();
    let u = updater(&dir.cache(), &fake);
    assert_eq!(u.status().last_check, None);
    assert_eq!(u.due(T0), Some(T0 + FIRST_START_DELAY_SECS));
}

/// P8-H1: a cache that exceeds the limits (written by an older version, or edited) is not used
/// and is downloaded again; stray temporary files are removed at start (P8-N3).
#[test]
fn a_cache_over_the_limits_is_not_used() {
    let dir = Dir::new("over-budget");
    let regexes: Vec<String> = (0..300)
        .map(|i| format!(r#""A{i}": {{"ignore": [{{"kind": "Title", "id": "^{i}$", "matching_strategy": "Regex"}}]}}"#))
        .collect();
    let text = format!("{{{}}}", regexes.join(","));
    let cache = Cache {
        version: tessera_config::community::CACHE_VERSION,
        source: DEFAULT_URL.into(),
        fetched_at: T0,
        checked_at: T0,
        etag: Some("\"x\"".into()),
        last_modified: None,
        entries: 300,
        text,
    };
    std::fs::write(dir.cache(), serde_json::to_vec(&cache).unwrap()).unwrap();
    let stray = dir.0.join("community-rules.json.4242-0.tmp");
    std::fs::write(&stray, b"partial").unwrap();
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    assert!(!stray.exists(), "the temporary file of an interrupted write is removed");
    assert_eq!(u.status().last_check, None, "the cache is not used");
    assert_eq!(u.due(T0), Some(T0 + FIRST_START_DELAY_SECS));
    assert!(u.prepare("cache").is_none(), "no rules");
    fake.ok(V1, "\"v1\"");
    assert!(matches!(u.check(T0 + 5), Checked::Updated(_)));
    assert_eq!(fake.last_request().etag, None, "downloaded unconditionally");
}

/// The download is compiled once, when it is validated; `prepare` hands that layer on and
/// compiles again only when `exclude` changes. Unchanged inputs produce nothing new.
#[test]
fn prepare_reuses_the_compiled_download() {
    let dir = Dir::new("prepare");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    assert_eq!(u.prepared().generation, 0);
    assert!(u.prepare("cache").is_none(), "no cache: nothing to apply");
    fake.ok(V2, "\"v2\"");
    assert!(matches!(u.check(T0), Checked::Updated(_)));
    let memo = Arc::clone(&u.memo.as_ref().unwrap().compiled.as_ref().unwrap().layer);
    let p = u.prepare("download").unwrap();
    assert!(Arc::ptr_eq(&p.layer, &memo), "not compiled again");
    assert_eq!((p.generation, p.entries, p.layer.len(), p.added, p.removed), (1, 3, 3, 3, 0));
    assert!(u.prepare("download").is_none(), "nothing changed");
    // Exclusions are compiled again.
    u.configure(CommunityRulesConfig { exclude: vec!["Steam".into()], ..Default::default() }, T0 + 1);
    let p = u.prepare("configuration").unwrap();
    assert_eq!((p.generation, p.entries, p.excluded, p.layer.len(), p.added, p.removed), (2, 3, 1, 2, 0, 1));
    // Configured rules that override a community rule are reported; the layer stays the same.
    u.set_user_rules(vec![Rule {
        exe: Some(Matcher::Equals("zoom.exe".into())),
        action: Some(RuleAction::Tile),
        ..Rule::default()
    }]);
    let q = u.prepare("configuration").unwrap();
    assert!(Arc::ptr_eq(&p.layer, &q.layer));
    assert_eq!(q.overridden.len(), 1);
    assert_eq!((q.overridden[0].entry.as_str(), q.overridden[0].instead.as_str()), ("Zoom", "tile"));
    // Disabled: no rules.
    u.configure(CommunityRulesConfig { enabled: false, ..Default::default() }, T0 + 2);
    assert!(u.prepare("configuration").unwrap().layer.is_empty());
}

#[test]
fn a_fresh_cache_is_not_downloaded_again_at_start() {
    let dir = Dir::new("fresh");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    fake.ok(V1, "\"v1\"");
    assert!(matches!(u.check(T0), Checked::Updated(_)));
    let restarted = Updater::new(fake.clone(), dir.cache(), CommunityRulesConfig::default(), T0 + 3600);
    assert_eq!(restarted.due(T0 + 3600), Some(T0 + DAY));
    // An old cache is checked shortly after the start.
    let late = Updater::new(fake, dir.cache(), CommunityRulesConfig::default(), T0 + 2 * DAY);
    assert_eq!(late.due(T0 + 2 * DAY), Some(T0 + 2 * DAY + STARTUP_DELAY_SECS));
}

#[test]
fn scheduling() {
    let s = Schedule { interval_secs: DAY, ..Schedule::default() };
    assert_eq!(next_check(&s, T0), 0, "never checked: due now");
    let s = Schedule { last_check: Some(T0), ..s };
    assert_eq!(next_check(&s, T0 + 10), T0 + DAY);
    // The clock was set back by more than a day: check again.
    assert_eq!(next_check(&s, T0 - 2 * DAY), 0);
    // Failures while due are retried with a growing delay.
    let failing = Schedule { failures: 1, last_failure: Some(T0 + DAY), ..s };
    assert_eq!(next_check(&failing, T0 + DAY), T0 + DAY + FIRST_RETRY_SECS);
    let failing = Schedule { failures: 3, ..failing };
    assert_eq!(next_check(&failing, T0 + DAY), T0 + DAY + 4 * FIRST_RETRY_SECS);
    // A failed early check (`rules update`) does not move the regular check.
    let early = Schedule { failures: 1, last_failure: Some(T0 + 100), ..s };
    assert_eq!(next_check(&early, T0 + 100), T0 + DAY);
    // Not before the start-up delay.
    let starting = Schedule { not_before: T0 + 15, ..Schedule { interval_secs: DAY, ..Schedule::default() } };
    assert_eq!(next_check(&starting, T0), T0 + 15);
}

#[test]
fn retry_delays() {
    assert_eq!(retry_delay(1, DAY), 120);
    assert_eq!(retry_delay(2, DAY), 240);
    assert_eq!(retry_delay(8, DAY), 15_360);
    assert_eq!(retry_delay(9, DAY), MAX_RETRY_SECS, "at most 6 hours");
    assert_eq!(retry_delay(u32::MAX, DAY), MAX_RETRY_SECS);
    assert_eq!(retry_delay(8, 3600), 3600, "never longer than the interval");
    assert_eq!(retry_delay(0, DAY), 120);
}

#[test]
fn diff_counts_added_and_removed_rules() {
    let rule = |exe: &str| Rule {
        name: Some("x".into()),
        exe: Some(Matcher::Equals(exe.into())),
        action: Some(RuleAction::Float),
        ..Rule::default()
    };
    assert_eq!(diff(&[], &[]), (0, 0));
    assert_eq!(diff(&[rule("a"), rule("b")], &[rule("b"), rule("a")]), (0, 0), "order does not matter");
    assert_eq!(diff(&[rule("a"), rule("b")], &[rule("b"), rule("c"), rule("d")]), (2, 1));
    assert_eq!(diff(&[rule("a")], &[rule("a"), rule("a")]), (1, 0), "duplicates count");
}

// ------------------------------------------------------------------------------------------------
// The updater thread (P8-N5): a fake HTTP client and a fake clock
// ------------------------------------------------------------------------------------------------

/// A clock the test sets; the thread looks at it every few milliseconds.
#[derive(Clone)]
struct FakeClock(Arc<std::sync::atomic::AtomicU64>);

impl FakeClock {
    fn new(now: u64) -> Self {
        Self(Arc::new(std::sync::atomic::AtomicU64::new(now)))
    }

    fn set(&self, now: u64) {
        self.0.store(now, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    fn max_sleep(&self) -> Duration {
        Duration::from_millis(5)
    }
}

/// An HTTP client that panics once when asked to (the panic protection of the thread).
#[derive(Clone, Default)]
struct Panicky {
    fake: Fake,
    panic: Arc<AtomicBool>,
}

impl Http for Panicky {
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        assert!(!self.panic.swap(false, Ordering::SeqCst), "the HTTP client panicked");
        self.fake.get(request)
    }
}

const WAIT: Duration = Duration::from_secs(10);

fn next_rules(rx: &Receiver<Msg>) -> Arc<Prepared> {
    loop {
        match rx.recv_timeout(WAIT) {
            Ok(Msg::CommunityRules(p)) => return p,
            Ok(_) => {}
            Err(e) => panic!("no community rules: {e}"),
        }
    }
}

fn wait_for(handle: &Handle, what: &str, f: impl Fn(&CommunityStatus) -> bool) -> CommunityStatus {
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        let s = handle.status();
        if f(&s) {
            return s;
        }
        assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}: {s:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The run loop: the first check waits for the start-up delay of the clock, a download is sent
/// to the manager, `check_now` checks at once, `configure` compiles again and reports
/// `preparing` until the rules are sent, and the regular check comes an interval later.
#[test]
fn the_thread_follows_the_clock_and_the_requests() {
    let dir = Dir::new("thread");
    let fake = Fake::default();
    let clock = FakeClock::new(T0);
    let (msg_tx, msg_rx) = crossbeam_channel::unbounded();
    let handle = spawn_with(
        Box::new(fake.clone()),
        Box::new(clock.clone()),
        dir.cache(),
        CommunityRulesConfig::default(),
        Vec::new(),
        msg_tx,
    )
    .unwrap();
    // No cache: the initial rules are empty and not sent as a message.
    let initial = handle.initial(WAIT).unwrap();
    assert_eq!((initial.generation, initial.layer.len()), (0, 0));
    let s = wait_for(&handle, "the first status", |s| !s.preparing);
    assert_eq!(s.next_check, Some(T0 + FIRST_START_DELAY_SECS));
    std::thread::sleep(Duration::from_millis(30));
    assert!(fake.requests.lock().unwrap().is_empty(), "nothing before the start-up delay");
    // The clock passes the delay: the check runs and the rules arrive.
    fake.ok(V1, "\"v1\"");
    clock.set(T0 + FIRST_START_DELAY_SECS);
    let p = next_rules(&msg_rx);
    assert_eq!((p.generation, p.entries, p.layer.len(), p.source), (1, 2, 2, "download"));
    let s = wait_for(&handle, "the end of the check", |s| s.checks == 1 && !s.checking);
    assert_eq!(s.next_check, Some(T0 + FIRST_START_DELAY_SECS + DAY));
    // A manual check while nothing is due.
    fake.status(304);
    handle.check_now().unwrap();
    wait_for(&handle, "the manual check", |s| s.checks == 2 && !s.checking);
    assert_eq!(fake.requests.lock().unwrap().len(), 2);
    // A changed configuration: compiled again and sent; `preparing` until then.
    handle.configure(CommunityRulesConfig { exclude: vec!["Steam".into()], ..Default::default() }, Vec::new());
    let p = next_rules(&msg_rx);
    assert_eq!((p.generation, p.layer.len(), p.excluded, p.source), (2, 1, 1, "configuration"));
    wait_for(&handle, "the end of preparing", |s| !s.preparing);
    // The same configuration again changes nothing.
    handle.configure(CommunityRulesConfig { exclude: vec!["Steam".into()], ..Default::default() }, Vec::new());
    wait_for(&handle, "the end of preparing", |s| !s.preparing);
    assert!(msg_rx.try_recv().is_err());
    // A day later the regular check runs.
    fake.ok(V2, "\"v2\"");
    clock.set(T0 + FIRST_START_DELAY_SECS + DAY);
    let p = next_rules(&msg_rx);
    assert_eq!((p.generation, p.layer.len(), p.added, p.removed), (3, 2, 1, 0));
    // Dropping the handle ends the thread (its message sender is dropped).
    drop(handle);
    loop {
        match msg_rx.recv_timeout(WAIT) {
            Ok(_) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            Err(e) => panic!("the thread did not end: {e}"),
        }
    }
}

/// With a cache, the thread compiles it at start: the manager gets it through `initial` (and as
/// a message, should it have stopped waiting).
#[test]
fn the_cache_is_compiled_at_start() {
    let dir = Dir::new("thread-cache");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    fake.ok(V2, "\"v2\"");
    assert!(matches!(u.check(T0), Checked::Updated(_)));
    drop(u);
    let (msg_tx, msg_rx) = crossbeam_channel::unbounded();
    let user = vec![Rule {
        exe: Some(Matcher::Equals("zoom.exe".into())),
        workspace: Some(tessera_core::rules::WorkspaceRef::Index(1)),
        ..Rule::default()
    }];
    let handle = spawn_with(
        Box::new(fake),
        Box::new(FakeClock::new(T0 + 60)),
        dir.cache(),
        CommunityRulesConfig::default(),
        user,
        msg_tx,
    )
    .unwrap();
    let initial = handle.initial(WAIT).unwrap();
    assert_eq!((initial.generation, initial.layer.len(), initial.source), (1, 3, "cache"));
    assert!(initial.overridden.is_empty(), "a placement does not override a community float");
    let p = next_rules(&msg_rx);
    assert!(Arc::ptr_eq(&p, &initial));
    let s = wait_for(&handle, "the status", |s| !s.preparing);
    assert_eq!((s.last_check, s.next_check), (Some(T0), Some(T0 + DAY)));
}

/// P8-N3: a panic during a check is caught: `checking` is reset, the error is reported, the
/// thread keeps running and the next check works.
#[test]
fn a_panic_during_a_check_is_caught() {
    let dir = Dir::new("thread-panic");
    let http = Panicky::default();
    let (msg_tx, msg_rx) = crossbeam_channel::unbounded();
    let handle = spawn_with(
        Box::new(http.clone()),
        Box::new(FakeClock::new(T0)),
        dir.cache(),
        CommunityRulesConfig::default(),
        Vec::new(),
        msg_tx,
    )
    .unwrap();
    http.panic.store(true, Ordering::SeqCst);
    handle.check_now().unwrap();
    let s = wait_for(&handle, "the failed check", |s| s.checks == 1 && !s.checking);
    let error = s.last_error.unwrap_or_default();
    assert!(error.contains("internal error") && error.contains("panicked"), "{error}");
    http.fake.ok(V1, "\"v1\"");
    handle.check_now().unwrap();
    assert_eq!(next_rules(&msg_rx).layer.len(), 2);
    let s = wait_for(&handle, "the second check", |s| s.checks == 2 && !s.checking);
    assert_eq!(s.last_error, None);
}

fn api_request(token: Option<&str>, no_redirects: bool) -> HttpRequest {
    HttpRequest {
        url: "https://api.github.com/repos/axelcypher/tessera-wm/releases".into(),
        accept: Some("application/vnd.github+json"),
        token: token.and_then(Token::parse),
        no_redirects,
        ..HttpRequest::default()
    }
}

#[test]
fn the_token_goes_only_to_githubs_api_without_redirects() {
    let headers = request_headers(&api_request(Some("ghp_abc"), true), TOKEN_HOST).unwrap_or_default();
    assert!(headers.contains("Authorization: Bearer ghp_abc\r\n"), "{headers}");
    assert!(headers.contains("Accept: application/vnd.github+json\r\n"));
    assert!(headers.contains("X-GitHub-Api-Version: 2022-11-28\r\n"));
    assert!(request_headers(&api_request(Some("ghp_abc"), true), "objects.githubusercontent.com").is_err());
    assert!(request_headers(&api_request(Some("ghp_abc"), false), TOKEN_HOST).is_err());
    let anonymous = request_headers(&api_request(None, false), TOKEN_HOST).unwrap_or_default();
    assert!(!anonymous.contains("Authorization"), "{anonymous}");
    let storage = request_headers(&HttpRequest::default(), "objects.githubusercontent.com").unwrap_or_default();
    assert!(storage.is_empty(), "{storage}");
}

#[test]
fn headers_cannot_be_injected() {
    let mut r = api_request(None, false);
    r.etag = Some("\"x\"\r\nAuthorization: Bearer stolen".into());
    assert!(request_headers(&r, TOKEN_HOST).is_err());
}

#[test]
fn tokens_are_read_from_credential_passwords() {
    let utf16: Vec<u8> = "github_pat_11ABC\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(Token::from_credential_blob(&utf16).map(|t| t.secret().to_owned()).as_deref(), Some("github_pat_11ABC"));
    assert_eq!(Token::from_credential_blob(b"ghp_utf8").map(|t| t.secret().to_owned()).as_deref(), Some("ghp_utf8"));
    // An even number of UTF-8 bytes that is no UTF-16 token is read as UTF-8.
    assert_eq!(Token::from_credential_blob(b"ghp_ab").map(|t| t.secret().to_owned()).as_deref(), Some("ghp_ab"));
    for bad in [&b""[..], b"   ", b"two words", b"line\r\nbreak", b"\xff\xfe\xfd"] {
        assert_eq!(Token::from_credential_blob(bad), None, "{bad:?}");
    }
    assert_eq!(Token::parse(&"x".repeat(1025)), None);
    assert_eq!(format!("{:?}", Token::parse("ghp_secret")), "Some(Token(…))");
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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
    let config =
        CommunityRulesConfig { exclude: exclude.iter().map(|s| (*s).to_owned()).collect(), ..Default::default() };
    rules_from(Some(cache), &config).0
}

#[test]
fn download_then_not_modified() {
    let dir = Dir::new("download");
    let fake = Fake::default();
    let mut u = updater(&dir.cache(), &fake);
    // No cache: the first check is due once the start-up delay has passed.
    assert_eq!(u.due(T0), Some(T0 + STARTUP_DELAY_SECS));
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
    let now = T0 + DAY;
    let large = "x".repeat(MAX_DOWNLOAD_SIZE + 1);
    let response = |status: u16, body: &[u8]| -> Result<HttpResponse, String> {
        Ok(HttpResponse { status, etag: Some("\"x\"".into()), last_modified: None, body: body.to_vec() })
    };
    let failures = [
        (response(404, b""), "not found (HTTP 404)"),
        (response(500, b""), "HTTP status 500"),
        (Err("timed out".to_owned()), "timed out"),
        (response(200, large.as_bytes()), "larger than 4 MiB"),
        (response(200, b"{ not json"), "not valid JSON"),
        (response(200, b"{}"), "no rules"),
        (response(200, &[0xff, 0xfe, 0]), "UTF-8"),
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
    let Checked::Updated(cache) = u.check(T0) else { panic!() };
    let other = CommunityRulesConfig { url: "https://mirror.example/apps.json".into(), ..Default::default() };
    assert!(rules_from(Some(&cache), &other).0.is_empty(), "rules of another address are not applied");
    u.configure(other, T0 + 10);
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
    assert_eq!(u.due(T0), Some(T0 + STARTUP_DELAY_SECS));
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
fn exclude_and_disable() {
    let cache = Cache {
        version: tessera_config::community::CACHE_VERSION,
        source: DEFAULT_URL.into(),
        fetched_at: T0,
        checked_at: T0,
        etag: None,
        last_modified: None,
        entries: 3,
        text: V2.into(),
    };
    assert_eq!(rules_of(&cache, &[]).len(), 3);
    let rules = rules_of(&cache, &["zoom"]);
    assert_eq!(rules.len(), 2);
    assert!(rules.iter().all(|r| r.name.as_deref() != Some("Zoom")));
    let rules = rules_of(&cache, &["calculatorapp.exe"]);
    assert_eq!(rules.len(), 2);
    let (_, status) =
        rules_from(Some(&cache), &CommunityRulesConfig { exclude: vec!["Steam".into()], ..Default::default() });
    assert_eq!((status.entries, status.rules, status.excluded), (3, 2, 1));
    let disabled = CommunityRulesConfig { enabled: false, ..Default::default() };
    assert!(rules_from(Some(&cache), &disabled).0.is_empty());
    assert!(rules_from(None, &CommunityRulesConfig::default()).0.is_empty());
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

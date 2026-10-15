//! Tests of the review of phase 8, attempt 1 (`docs/reviews/phase-8-attempt-1.md`): komorebi's
//! community rules (`[community_rules]`, the rule layer below the configured rules, the updater
//! thread).
//!
//! Run as an integration test of `tessera-daemon` (it uses only public APIs):
//!
//! ```text
//! cp review-tests/phase-8-attempt-1.rs crates/daemon/tests/review_p8a1.rs
//! # optional: the real community file for `measure_real_file`
//! git clone --depth 1 https://github.com/LGUG2Z/komorebi-application-specific-configuration /tmp/asc
//! REVIEW_ASC=/tmp/asc/applications.json cargo test -p tessera-daemon --test review_p8a1 -- --nocapture --test-threads 1
//! rm crates/daemon/tests/review_p8a1.rs
//! ```
//!
//! `ok_*` tests check behaviour the review relies on and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open. `measure_*` tests
//! print timings and memory (run them with `--release --nocapture --test-threads 1`; the report
//! quotes release timings, `REVIEW_REGEX_RULES=300`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss, clippy::print_stdout)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proptest::prelude::*;
use tessera_config::community::{self, CommunityRulesConfig, DEFAULT_URL, MAX_DOWNLOAD_SIZE, MAX_RULES};
use tessera_core::WindowInfo;
use tessera_core::rules::{Geometry, Length, Matcher, Pattern, Rule, RuleAction, RuleOption, RuleSet};
use tessera_daemon::community::{Checked, Http, HttpRequest, HttpResponse, Updater, spawn};
use tessera_daemon::msg::Msg;

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo { exe: exe.into(), class: class.into(), title: title.into(), ..WindowInfo::default() }
}

fn exe_rule(exe: &str, action: Option<RuleAction>) -> Rule {
    Rule { exe: Some(Matcher::Equals(exe.into())), action, ..Rule::default() }
}

/// Resident memory of this process in MiB (Linux).
fn rss_mib() -> f64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: f64 = statm.split_whitespace().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0.0);
    pages * 4096.0 / (1024.0 * 1024.0)
}

/// A komorebi `applications.json` with one `ignore` entry per title regex.
fn regex_file(regexes: &[String]) -> String {
    let entries: Vec<String> = regexes
        .iter()
        .enumerate()
        .map(|(i, re)| {
            let id = serde_json::to_string(re).unwrap();
            format!(r#""App{i}": {{"ignore": [{{"kind": "Title", "id": {id}, "matching_strategy": "Regex"}}]}}"#)
        })
        .collect();
    format!("{{{}}}", entries.join(",\n"))
}

// ------------------------------------------------------------------------------------------------
// Precedence of the layers
// ------------------------------------------------------------------------------------------------

/// The precedence the project claims: configured actions beat the community layer, `ignore` wins
/// within a layer, community options and `transparency = false` stay unless overridden.
#[test]
fn ok_precedence_matrix() {
    let base = [
        exe_rule("a.exe", Some(RuleAction::Ignore)),
        Rule { transparency: Some(false), options: vec![RuleOption::Layered], ..exe_rule("a.exe", None) },
        exe_rule("b.exe", Some(RuleAction::Manage)),
        exe_rule("c.exe", Some(RuleAction::Float)),
    ];
    let user = [
        exe_rule("a.exe", Some(RuleAction::Tile)),
        exe_rule("b.exe", Some(RuleAction::Ignore)),
        Rule { transparency: Some(true), ..exe_rule("c.exe", None) },
    ];
    let rs = RuleSet::compile_layered(&base, &user).unwrap();
    let a = rs.evaluate(&win("a.exe", "", ""));
    assert_eq!(a.action, Some(RuleAction::Tile));
    assert!(!a.transparency && a.has_option(RuleOption::Layered), "community attributes stay");
    assert_eq!(
        rs.evaluate(&win("b.exe", "", "")).action,
        Some(RuleAction::Ignore),
        "user ignore beats community manage"
    );
    let c = rs.evaluate(&win("c.exe", "", ""));
    assert_eq!(c.action, Some(RuleAction::Float));
    assert!(c.transparency, "a user transparency = true overrides the community's false");
    // A user geometry implies float over a community ignore.
    let g = Geometry { x: None, y: None, width: Length::Px(10), height: Length::Px(10) };
    let rs = RuleSet::compile_layered(&base, &[Rule { geometry: Some(g), ..exe_rule("a.exe", None) }]).unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "", "")).action, Some(RuleAction::Float));
}

/// Finding P8-M1: a configured rule that places an application (workspace, monitor, slot) but sets
/// no action is silently shadowed by a community `ignore` of the same application. Configurations
/// written before the update (e.g. `exe = "Zoom.exe"`, `workspace = "chat"`) stop working once the
/// community file ignores the executable (the real file ignores `Zoom.exe`, `paintdotnet.exe`,
/// `Dropbox.exe`, `1Password.exe`, `SnippingTool.exe`, ...). Expected: the configured placement
/// rule wins (it implies management), or at least the shadowing is reported.
#[test]
fn bug_placement_rule_is_shadowed_by_a_community_ignore() {
    let base = [exe_rule("zoom.exe", Some(RuleAction::Ignore))];
    let user = [Rule {
        workspace: Some(tessera_core::rules::WorkspaceRef::Name("chat".into())),
        ..exe_rule("zoom.exe", None)
    }];
    let without = RuleSet::compile(&user).unwrap().evaluate(&win("Zoom.exe", "ZPContentViewWndClass", "Zoom"));
    assert_eq!(without.action, None, "without the community layer the window is managed and placed");
    let with =
        RuleSet::compile_layered(&base, &user).unwrap().evaluate(&win("Zoom.exe", "ZPContentViewWndClass", "Zoom"));
    assert_ne!(
        with.action,
        Some(RuleAction::Ignore),
        "the user's placement rule for Zoom.exe is shadowed by the community ignore"
    );
}

#[derive(Debug, Clone, Copy)]
enum A {
    None,
    Ignore,
    Manage,
    Tile,
    Float,
}

impl A {
    const fn action(self) -> Option<RuleAction> {
        match self {
            Self::None => None,
            Self::Ignore => Some(RuleAction::Ignore),
            Self::Manage => Some(RuleAction::Manage),
            Self::Tile => Some(RuleAction::Tile),
            Self::Float => Some(RuleAction::Float),
        }
    }
}

fn any_action() -> impl Strategy<Value = A> {
    prop_oneof![Just(A::None), Just(A::Ignore), Just(A::Manage), Just(A::Tile), Just(A::Float)]
}

/// The oracle of the documented precedence for rules that all match.
fn oracle(base: &[A], upper: &[A]) -> Option<RuleAction> {
    let pick = |layer: &[A]| {
        let actions: Vec<RuleAction> = layer.iter().filter_map(|a| a.action()).collect();
        if actions.contains(&RuleAction::Ignore) { Some(RuleAction::Ignore) } else { actions.last().copied() }
    };
    pick(upper).or_else(|| pick(base))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// Random layers of matching rules: the merged action follows the oracle, also when the upper
    /// rules are appended one by one (`evaluate_from`, as `float-rule` does).
    #[test]
    fn ok_layered_actions_follow_the_oracle(
        base in proptest::collection::vec(any_action(), 0..6),
        upper in proptest::collection::vec(any_action(), 0..6),
        split in 0usize..6,
    ) {
        let rules = |l: &[A]| l.iter().map(|a| exe_rule("x.exe", a.action())).collect::<Vec<_>>();
        let (b, u) = (rules(&base), rules(&upper));
        let w = win("x.exe", "c", "t");
        let full = RuleSet::compile_layered(&b, &u).unwrap();
        let out = full.evaluate(&w);
        prop_assert_eq!(out.action, oracle(&base, &upper));
        let split = split.min(u.len());
        let mut inc = RuleSet::compile_layered(&b, &u[..split]).unwrap();
        let mut acc = inc.evaluate(&w);
        for r in &u[split..] {
            let start = inc.len();
            inc.push(r).unwrap();
            acc = inc.evaluate_from(&w, start, acc);
        }
        prop_assert_eq!(acc, out);
    }
}

// ------------------------------------------------------------------------------------------------
// The real file, garbage and pathological files
// ------------------------------------------------------------------------------------------------

/// Converts the real community file (path in `REVIEW_ASC`) and times what runs on the manager
/// thread for a new version: the conversion with `exclude` plus compiling the layer.
#[test]
fn measure_real_file() {
    let Ok(path) = std::env::var("REVIEW_ASC") else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let text = std::fs::read_to_string(path).unwrap();
    let t = Instant::now();
    let c = community::convert(&text, &[]).unwrap();
    let convert = t.elapsed();
    let t = Instant::now();
    let rs = RuleSet::compile_layered(&c.rules, &[]).unwrap();
    let compile = t.elapsed();
    let windows: Vec<WindowInfo> = (0..1000)
        .map(|i| win(&format!("app{i}.exe"), "Chrome_WidgetWin_1", &format!("Some title {i} - Browser")))
        .collect();
    let t = Instant::now();
    let mut matched = 0;
    for w in &windows {
        matched += rs.evaluate(w).matched.len();
    }
    let eval = t.elapsed() / 1000;
    println!(
        "real file: {} bytes, {} entries, {} rules, {} skipped {:?}; convert {convert:?}, compile {compile:?}, \
         evaluate {eval:?}/window (matched {matched}), title conditions: {}",
        text.len(),
        c.entries.len(),
        c.rules.len(),
        c.skipped.len(),
        c.skipped,
        rs.has_title_conditions()
    );
    assert!(c.rules.len() > 300 && c.entries.len() > 200);
    assert_eq!(c.entries.iter().map(|e| e.rules.len()).sum::<usize>(), c.rules.len(), "no rule is lost");
    // Zoom.exe is ignored as a whole (see P8-M1).
    assert_eq!(rs.evaluate(&win("Zoom.exe", "x", "y")).action, Some(RuleAction::Ignore));
}

/// The largest repetition count `n` for which `template` with `{n}` still compiles as a
/// case-insensitive title regex (the rule compiler's 1 MiB size limit).
fn largest_compiling(template: &str) -> (usize, String) {
    let compiles = |n: usize| {
        let re = template.replace("{n}", &n.to_string());
        let rule = Rule {
            title: Some(Matcher::Pattern(Pattern { regex: Some(re), ..Pattern::default() })),
            ..Rule::default()
        };
        RuleSet::compile(&[rule]).is_ok()
    };
    let (mut lo, mut hi) = (1usize, 1usize << 16);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if compiles(mid) { lo = mid } else { hi = mid - 1 }
    }
    (lo, template.replace("{n}", &lo.to_string()))
}

/// Finding P8-H1: a hostile or broken community file made of regular expressions just below the
/// compiler's size limit. Each is a few bytes in the file, so 10 000 of them (the accepted
/// maximum) fit easily into 4 MiB; the manager thread compiles each one twice (the conversion
/// with `exclude` validates every rule, then the layer is compiled) and keeps all of them.
/// The test compiles `REVIEW_REGEX_RULES` (default 200) of them and extrapolates to the maximum.
/// Expected: the work and memory a downloaded file can cause on the manager thread is bounded
/// (e.g. a total budget for regular expressions, or compiled once off the manager thread).
#[test]
fn bug_regex_heavy_file_is_bounded() {
    let (n, re) = largest_compiling(r"\w{{n}}");
    let count: usize = std::env::var("REVIEW_REGEX_RULES").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let text = regex_file(&vec![re.clone(); count]);
    let per_rule_bytes = text.len() / count;
    let fit = (MAX_DOWNLOAD_SIZE / per_rule_bytes).min(MAX_RULES);
    let rss0 = rss_mib();
    let t = Instant::now();
    let converted = community::convert(&text, &[]).unwrap();
    let convert = t.elapsed();
    let t = Instant::now();
    let rs = RuleSet::compile_layered(&converted.rules, &[]).unwrap();
    let compile = t.elapsed();
    let rss1 = rss_mib();
    let t = Instant::now();
    let _ = rs.evaluate(&win("a.exe", "c", "a reasonably long window title - Application"));
    let eval = t.elapsed();
    let scale = fit as f64 / count as f64;
    let manager_secs = (convert + compile).as_secs_f64() * scale;
    let memory_mib = (rss1 - rss0) * scale;
    println!(
        "regex {re:?} (n = {n}): {count} rules in {} bytes ({per_rule_bytes} per rule); convert {convert:?}, \
         compile {compile:?}, first evaluate {eval:?}, +{:.0} MiB. A 4 MiB file holds {fit} such rules: about \
         {manager_secs:.0} s on the manager thread and {memory_mib:.0} MiB",
        text.len(),
        rss1 - rss0
    );
    drop(rs);
    assert!(manager_secs < 2.0, "a downloaded file can block the manager thread for ~{manager_secs:.0} s");
    assert!(memory_mib < 512.0, "a downloaded file can make the daemon allocate ~{memory_mib:.0} MiB");
}

/// One rule with tens of thousands of conditions passes the 10 000 rule limit (it counts rules,
/// not conditions); every window event that evaluates the rules pays for all conditions.
#[test]
fn measure_one_rule_with_many_conditions() {
    let ids: Vec<String> = (0..40_000)
        .map(|i| format!(r#"{{"kind": "Title", "id": "zq{i}", "matching_strategy": "DoesNotContain"}}"#))
        .collect();
    let text = format!(r#"{{"A": {{"ignore": [[{}]]}}}}"#, ids.join(","));
    assert!(text.len() < MAX_DOWNLOAD_SIZE);
    let c = community::convert(&text, &[]).unwrap();
    assert_eq!(c.rules.len(), 1);
    let rs = RuleSet::compile_layered(&c.rules, &[]).unwrap();
    let w = win("a.exe", "c", "a reasonably long window title - Application");
    let t = Instant::now();
    for _ in 0..100 {
        let _ = rs.evaluate(&w);
    }
    println!("one rule, 40 000 conditions, {} bytes: {:?} per evaluation", text.len(), t.elapsed() / 100);
}

/// Garbage is rejected and never replaces the last good cache.
#[test]
fn ok_garbage_is_rejected() {
    let deep = "[".repeat(10_000);
    for bad in [
        "",
        "null",
        "[]",
        "{}",
        r#"{"A": 1}"#,
        r#"{"A": {"ignore": "x"}}"#,
        r#"{"A": {"ignore": [{"kind": "Exe"}]}}"#,
        r#"{"A": {"ignore": [{"kind": "Title", "id": "(", "matching_strategy": "Regex"}]}}"#,
        deep.as_str(),
    ] {
        assert!(community::convert(bad, &[]).is_err(), "{bad:.40}");
    }
    // A regular expression above the size limit is skipped, not fatal.
    let text = regex_file(&[r"\w{100000}".to_owned(), "^ok$".to_owned()]);
    let c = community::convert(&text, &[]).unwrap();
    assert_eq!(c.rules.len(), 1);
    assert_eq!(c.skipped.len(), 1, "{:?}", c.skipped);
}

// ------------------------------------------------------------------------------------------------
// The updater thread
// ------------------------------------------------------------------------------------------------

/// An HTTP client whose answers are released by the test.
#[derive(Clone)]
struct Gate {
    started: crossbeam_channel::Sender<()>,
    release: crossbeam_channel::Receiver<Result<HttpResponse, String>>,
}

impl Http for Gate {
    fn get(&mut self, _: &HttpRequest) -> Result<HttpResponse, String> {
        let _ = self.started.send(());
        self.release.recv().unwrap_or_else(|_| Err("released".into()))
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-p8-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const GOOD: &str = r#"{"Calc": {"floating": [{"kind": "Exe", "id": "calc.exe", "matching_strategy": "Equals"}]}}"#;

/// Dropping the handle while a request is in flight neither blocks nor loses the thread: the
/// request finishes, its result is dropped, the thread ends (its message sender is released).
#[test]
fn ok_shutdown_with_a_request_in_flight() {
    let dir = temp_dir("shutdown");
    let (started_tx, started) = crossbeam_channel::unbounded();
    let (release, release_rx) = crossbeam_channel::unbounded();
    let (msg_tx, msg_rx) = crossbeam_channel::unbounded::<Msg>();
    let handle = spawn(
        Box::new(Gate { started: started_tx, release: release_rx }),
        dir.join("community-rules.json"),
        CommunityRulesConfig::default(),
        msg_tx,
    )
    .unwrap();
    handle.check_now();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let t = Instant::now();
    drop(handle);
    assert!(t.elapsed() < Duration::from_millis(100), "dropping the handle does not wait");
    release
        .send(Ok(HttpResponse { status: 200, etag: None, last_modified: None, body: GOOD.as_bytes().to_vec() }))
        .unwrap();
    // The download still completes and is sent (the receiver is alive here), then the thread ends.
    match msg_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Msg::CommunityRules(c)) => assert_eq!(c.entries, 1),
        other => panic!("expected the new rules, got {other:?}"),
    }
    assert!(
        matches!(msg_rx.recv_timeout(Duration::from_secs(5)), Err(crossbeam_channel::RecvTimeoutError::Disconnected)),
        "the updater thread ended"
    );
    assert!(dir.join("community-rules.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A scripted HTTP client for the scheduling property test.
#[derive(Clone, Default)]
struct Script(Arc<Mutex<VecDeque<Result<HttpResponse, String>>>>);

impl Http for Script {
    fn get(&mut self, _: &HttpRequest) -> Result<HttpResponse, String> {
        self.0.lock().unwrap().pop_front().unwrap_or_else(|| Err("no answer".into()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Whatever the server answers and however the clock jumps, the run loop never spins: after
    /// every check the next one is due later, at most an interval (or 6 h of back-off) away.
    #[test]
    fn ok_no_hot_loop_and_bounded_delays(
        answers in proptest::collection::vec(0u8..5, 1..25),
        jumps in proptest::collection::vec(0u64..200_000, 25),
        interval_hours in 1u32..48,
    ) {
        let dir = temp_dir("sched");
        let script = Script::default();
        let config = CommunityRulesConfig { interval_hours, ..CommunityRulesConfig::default() };
        let interval = u64::from(interval_hours) * 3600;
        let mut now = 1_700_000_000u64;
        let mut u = Updater::new(script.clone(), dir.join("c.json"), config, now);
        for (i, a) in answers.iter().enumerate() {
            let answer = match a {
                0 => Ok(HttpResponse { status: 200, body: GOOD.replace("Calc", &format!("C{i}")).into_bytes(), etag: Some(format!("\"{i}\"")), last_modified: None }),
                1 => Ok(HttpResponse { status: 304, ..HttpResponse::default() }),
                2 => Ok(HttpResponse { status: 500, ..HttpResponse::default() }),
                3 => Ok(HttpResponse { status: 200, body: b"{}".to_vec(), ..HttpResponse::default() }),
                _ => Err("timeout".into()),
            };
            script.0.lock().unwrap().push_back(answer);
            let result = u.check(now);
            let due = u.due(now).unwrap();
            prop_assert!(due > now, "check {i} ({result:?}): due {due} <= now {now}");
            match result {
                // A failed check that was due is retried after at most 6 h; a failed early check
                // keeps the regular time (at most an interval away).
                Checked::Failed(_) => prop_assert!(due - now <= interval, "retry after {} s", due - now),
                _ => prop_assert_eq!(due - now, interval),
            }
            now = now.saturating_add(jumps[i]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn ok_default_url_is_https() {
    assert!(community::parse_https_url(DEFAULT_URL).is_ok());
}

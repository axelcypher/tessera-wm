//! Review tests of phase 9, attempt 14 (homelab status tiles, corrections in commit `f3220b4`).
//!
//! Platform independent; run inside `tessera-fx` (`crates/fx/src/lib.rs`, temporarily:
//! `#[cfg(test)] #[path = "../../../review-tests/phase-9-attempt-14.rs"] mod review_p9a14;`).
//!
//! Checks of the corrections (all green):
//! - The configuration check and the transport accept the same addresses (`WebTarget`).
//! - `source_error` names neither host, port nor query, also for a query in `url`.
//! - crontab-ui: with more than three failed jobs the three soonest failures show; the request
//!   asks for 50 jobs (crontab-ui's maximum).
//! - Tone and shown percent agree for every value from 0 to 100 in steps of 0.01.
//! - backup-ui: German text as it is, English in a unit of the same length.
//!
//! Evidence for the new findings:
//! - P9v14-N1: the table "What each tile asks" in `docs/wallpapers.md` is cut in two by a
//!   paragraph; the rows `gatus`, `argocd` and `komodo` are no longer part of it.
//! - P9v14-N2: a tile with `opacity = 0` is still asked every `refresh` and reported as
//!   `drawing`, although it is never drawn.
//! - P9v14-N3: the description of `crontab-ui` in the schema still says "the next three jobs".

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, clippy::panic)]

use std::sync::Arc;

use chrono::{DateTime, Utc};
use tessera_config::widget::{WallpaperWidget, WidgetKind};
use tessera_config::{Severity, parse_str, validate};
use tessera_homelab::data::{self, TileData};
use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse, paths};
use tessera_homelab::view::{self, Levels, Tone};
use tessera_homelab::{Fetch, Lang, Secrets, TileQuery, TileResult, fetch_tile};

use crate::homelab::{TileRequest, TileResults};
use crate::widgets::{WidgetPlan, Widgets};

fn t(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn widget(kind: WidgetKind, url: &str) -> WallpaperWidget {
    WallpaperWidget { kind, url: url.into(), language: tessera_config::widget::TileLanguage::En, ..Default::default() }
}

fn plan(w: WallpaperWidget) -> WidgetPlan {
    WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, 1920.0, 1080.0], scale: 1.0, widget: Arc::new(w) }
}

fn url_errors(url: &str) -> Vec<String> {
    let text = format!("[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"{url}\"\n");
    let cfg = parse_str(&text, "review").unwrap();
    validate(&cfg)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.to_string())
        .filter(|e| e.contains(".url"))
        .collect()
}

/// The check and the transport agree on every address: what the check accepts is asked.
#[test]
fn check_and_transport_accept_the_same_addresses() {
    for url in [
        "https://gatus.example.internal",
        "HTTPS://gatus.example.internal:443/",
        "http://gatus.example.internal:65535/x?y=1",
        "http://[fd00::1]:8080/x",
        "https://[fd00::1]",
        "https://gatus.example.internal:65536",
        "https://gatus.example.internal:",
        "https://:8080",
        "https://[fd00::1",
        "https://[fd00::1]x",
        "https://fd00::1/",
        "https://u:p@gatus.example.internal",
        "https://gatus.example.internal/a b",
        "ftp://gatus.example.internal",
        "gatus.example.internal",
    ] {
        let accepted = url_errors(url).is_empty();
        let asked = TileQuery::of(&widget(WidgetKind::Gatus, url)).is_some();
        assert_eq!(accepted, asked, "{url}: check {accepted}, transport {asked}: {:?}", url_errors(url));
    }
}

struct Down;

impl Fetch for Down {
    fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
        Err(FetchError::Unreachable(format!("{}: receiving the answer: timed out", request.url)))
    }
}

struct Plain;

impl Secrets for Plain {
    fn read(&self, _: &tessera_config::secret::SecretRef) -> Result<String, String> {
        Ok("s3cr3t".into())
    }
}

/// `source_error` carries the static path and the reason only.
#[test]
fn source_error_has_no_host_port_or_query() {
    for url in ["https://gatus.example.internal:8443/sub", "https://gatus.example.internal/sub?tenant=t1"] {
        let q = TileQuery::of(&widget(WidgetKind::Gatus, url)).unwrap();
        let e = fetch_tile(&q, &Down, &Plain).unwrap_err();
        for bad in ["example.internal", "8443", "tenant", "s3cr3t", "https"] {
            assert!(!e.detail.contains(bad), "{url}: {bad} in {}", e.detail);
        }
        assert!(e.detail.starts_with("/api/v1/endpoints/statuses") && e.detail.contains("timed out"), "{}", e.detail);
    }
}

/// More than three failures: the three soonest failures show, all red; crontab-ui is asked for its
/// maximum of 50 jobs.
#[test]
fn several_failures_fill_the_three_places() {
    let body = br#"{"jobs":[
        {"name":"a","at":"2026-11-28T16:00:00Z","health":"ok"},
        {"name":"f1","at":"2026-11-29T01:00:00Z","health":"failed"},
        {"name":"f2","at":"2026-11-29T02:00:00Z","health":"missed"},
        {"name":"f3","at":"2026-11-29T03:00:00Z","health":"failed"},
        {"name":"f4","at":"2026-11-29T04:00:00Z","health":"failed"}]}"#;
    let j = data::jobs(body, tessera_homelab::fetch::MAX_JOBS).unwrap();
    let names: Vec<&str> = j.iter().map(|j| j.name.as_str()).collect();
    assert_eq!(names, ["f1", "f2", "f3"]);
    let v = view::view(&TileData::Jobs(j), "C", t("2026-11-28T15:00:00Z"), Levels::default(), Lang::De);
    assert!(v.columns[0].iter().all(|m| m.tone == Tone::Critical), "{v:?}");
    let q = TileQuery::of(&widget(WidgetKind::CrontabUi, "https://cron.example.internal")).unwrap();
    assert_eq!(paths(&q), [("/api/upcoming?limit=50", true)]);
}

/// Tone and shown percent agree everywhere, not only at 84.6 and 94.5.
#[test]
fn tone_follows_the_shown_percent_everywhere() {
    let l = Levels::default();
    for i in 0..=10_000 {
        let v = f64::from(i) / 100.0;
        let shown: f64 = view::percent(v, Lang::En).trim_end_matches(" %").parse().unwrap();
        assert_eq!(l.tone(v), l.tone(shown), "{v} shown as {shown}");
    }
}

/// backup-ui's text in German as it is; in English the same length of time.
#[test]
fn last_success_in_both_languages() {
    let shown = |text: &str, lang| {
        let b = data::backups(format!("{{\"ok\":1,\"lastSuccess\":\"{text}\"}}").as_bytes()).unwrap();
        let v = view::view(&TileData::Backups(b), "B", Utc::now(), Levels::default(), lang);
        v.columns[0][1].value.clone()
    };
    assert_eq!(shown("vor 12 Minuten", Lang::De), "vor 12 Minuten");
    assert_eq!(shown("vor 12 Minuten", Lang::En), "12 minutes ago");
    assert_eq!(shown("vor 3 Stunden", Lang::En), "3 hours ago");
    // The same time, in another unit than the text (a matter of wording only).
    assert_eq!(shown("vor 7 Tagen", Lang::En), "1 week ago");
    assert_eq!(shown("gestern", Lang::En), "1 day ago");
}

/// P9v14-N1: the table of requests is cut in two by a paragraph.
#[test]
fn the_table_of_requests_is_cut_in_two() {
    let doc = include_str!("../docs/wallpapers.md");
    let start = doc.find("**What each tile asks.**").unwrap();
    let table: Vec<&str> = doc[start..].lines().skip(2).take_while(|l| !l.starts_with("For `kubernetes`")).collect();
    let first_gap = table.iter().position(|l| !l.starts_with('|')).unwrap();
    let komodo = table.iter().position(|l| l.starts_with("| `komodo`")).unwrap();
    assert!(first_gap < komodo, "a line that is not a table row comes before komodo: {table:#?}");
}

/// P9v14-N2: a tile with `opacity = 0` is never drawn, but it is still asked and reported as
/// `drawing`.
#[test]
fn a_transparent_tile_is_asked_and_reported_drawing() {
    let w = WallpaperWidget { opacity: 0.0, ..widget(WidgetKind::Gatus, "https://gatus.example.internal") };
    let q = TileQuery::of(&w).unwrap();
    let mut results = TileResults::new();
    let now = Utc::now();
    let fig = data::endpoints(br#"[{"name":"a","results":[{"success":true,"duration":1000000}]}]"#).unwrap();
    results.insert(q.clone(), TileResult { data: Ok(TileData::Endpoints(fig)), at: now, failing_since: None });
    assert!(TileRequest::of(&plan(w.clone()), &results, now).is_none(), "not drawn");
    let mut widgets = Widgets::default();
    widgets.sync(&[plan(w)]);
    widgets.set_tiles(&results);
    let tm = &widgets.telemetry()[0];
    assert_eq!(tm.state, tessera_config::trace::TraceState::Drawing, "reported as drawing");
    assert_eq!(tm.problem, None);
}

/// P9v14-N3: the schema still describes the old choice of jobs.
#[test]
fn the_schema_names_the_old_choice_of_jobs() {
    let schema = include_str!("../schema/tessera.schema.json");
    assert!(schema.contains("Status tile of crontab-ui (`/api/upcoming`): the next three jobs"));
}

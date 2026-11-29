//! Review tests of phase 9, attempt 13 (homelab status tiles, commit `fe984f1`).
//!
//! Platform independent; run inside `tessera-fx` (`crates/fx/src/lib.rs`, temporarily:
//! `#[cfg(test)] #[path = "../../../review-tests/phase-9-attempt-13.rs"] mod review_p9a13;`).
//!
//! - The seven parsers with the answers the homelab team described (backup-ui, crontab-ui) and
//!   with the published shapes (Kubernetes, Glances, Gatus, Argo CD, Komodo).
//! - Thresholds 85/95 and the backup-ui colour rule.
//! - `source_error` carries the transport detail, which on Windows starts with the address
//!   (P9v13-N1).
//! - A failed cron job that is not among the next three shows no red at all (P9v13-N2).
//! - An address the check accepts but the transport cannot split: the tile is drawn "loading"
//!   for ever, without `source_error` (P9v13-N3).
//! - The rounded percent and its tone disagree at the thresholds (P9v13-N4).
//! - backup-ui's relative "vor 1 Stunde" becomes a clock time to the minute (P9v13-N5).
//! - An emptied secret field is reported as a plaintext secret (P9v13-N6).
//! - `docs/configuration.md` still says "at most 16" widgets (P9v13-N7).
//! - A tile with `opacity = 0` is invisible but still counts as visible: it is rasterized, its
//!   link is a click target and the mouse is watched for it (P9v13-N11).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, clippy::panic)]

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use tessera_config::widget::{MAX_WIDGETS, WallpaperWidget, WidgetKind};
use tessera_config::{Severity, parse_str, validate};
use tessera_homelab::data::{self, TileData};
use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};
use tessera_homelab::layout::Shape;
use tessera_homelab::view::{self, Levels, Tone};
use tessera_homelab::{Fetch, Lang, Secrets, TileQuery, TileResult, fetch_tile};

use crate::homelab::{TileRequest, TileResults, homelab_run};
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

fn texts(r: &TileRequest) -> String {
    r.layout
        .shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Text { runs, .. } => Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// A transport that fails like `WinHttp` does when a request gets no answer: the detail starts
/// with the address (`failure(&request.url, &e)`, `crates/homelab/src/win.rs:193`).
struct DownTransport(Mutex<Vec<String>>);

impl Fetch for DownTransport {
    fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
        self.0.lock().unwrap().push(request.url.clone());
        Err(FetchError::Unreachable(format!("{}: Zeitüberschreitung des Vorgangs", request.url)))
    }
}

struct NoSecrets;

impl Secrets for NoSecrets {
    fn read(&self, _: &tessera_config::secret::SecretRef) -> Result<String, String> {
        Ok("s3cr3t".into())
    }
}

// ---- parsers ---------------------------------------------------------------------------------

#[test]
fn all_seven_parsers_read_their_answers() {
    // backup-ui, exactly as described by the homelab team.
    let b = data::backups(
        br#"{"generatedAt":"2026-11-28T15:30:00Z","status":"x","ok":50,"warning":2,"overdue":2,"nodata":25,
            "undocumented":3,"lastSuccess":"vor 1 Stunde","storageFullest":"NAS ds218j 93 %","url":"https://b.example.internal"}"#,
    )
    .unwrap();
    assert_eq!((b.on_schedule(), b.total()), (50, 79), "im Plan x/y");
    assert_eq!((b.fullest_name.as_deref(), b.fullest_percent), (Some("NAS ds218j"), Some(93.0)));
    let v =
        view::view(&TileData::Backups(b.clone()), "Backups", t("2026-11-28T15:30:00Z"), Levels::default(), Lang::De);
    assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("50/79", Tone::Critical), "overdue > 0: red");
    assert_eq!(v.columns[1][0].tone, Tone::Warn, "93 % fullest: yellow");
    let mut quiet = b;
    quiet.overdue = 0;
    let v = view::view(&TileData::Backups(quiet.clone()), "B", Utc::now(), Levels::default(), Lang::De);
    assert_eq!(v.columns[0][0].tone, Tone::Warn, "warning or nodata: yellow");
    quiet.warning = 0;
    quiet.nodata = 0;
    let v = view::view(&TileData::Backups(quiet), "B", Utc::now(), Levels::default(), Lang::De);
    assert_eq!(v.columns[0][0].tone, Tone::Normal);
    // "–" for never.
    let b = data::backups("{\"lastSuccess\":\"–\",\"storageFullest\":\"–\",\"ok\":1}".as_bytes()).unwrap();
    assert_eq!((b.last_success, b.last_success_text, b.fullest_percent), (None, None, None));

    // crontab-ui, as described.
    let j = data::jobs(
        br#"{"generatedAt":"2026-11-28T15:00:00Z","displayTz":"Europe/Berlin","jobs":[
            {"name":"a","at":"2026-11-28T16:00:00Z","health":"ok"},
            {"name":"b","at":"2026-11-28T16:05:00Z","health":"running"},
            {"name":"c","at":"2026-11-28T16:10:00Z","health":"failed"},
            {"name":"d","at":"2026-11-28T16:15:00Z","health":"missed"},
            {"name":"e","at":"2026-11-28T16:20:00Z","health":"planned"},
            {"name":"f","at":"2026-11-28T16:25:00Z","health":"unknown"}]}"#,
        10,
    )
    .unwrap();
    let problems: Vec<bool> = j.iter().map(|j| j.problem).collect();
    assert_eq!(problems, [false, false, true, true, false, false], "failed and missed are red");

    // Kubernetes (nodes, metrics, Longhorn).
    let c = data::cluster(
        br#"{"kind":"NodeList","items":[{"metadata":{"name":"n1"},"status":{"capacity":{"cpu":"8","memory":"32780552Ki"},
            "conditions":[{"type":"MemoryPressure","status":"False"},{"type":"Ready","status":"True"}]}}]}"#,
        Some(br#"{"kind":"NodeMetricsList","items":[{"usage":{"cpu":"1987654321n","memory":"16390276Ki"}}]}"#),
        Some(br#"{"items":[{"status":{"diskStatus":{"default-disk-1":{"storageAvailable":53687091200,"storageMaximum":107374182400}}}}]}"#),
    )
    .unwrap();
    assert!((c.cpu_percent.unwrap() - 24.85).abs() < 0.01);
    assert!((c.mem_percent.unwrap() - 50.0).abs() < 0.01);
    assert_eq!(c.longhorn.unwrap().used_percent(), 50.0);

    // Glances v4.
    let h = data::host(
        br#"{"total":7.5,"user":5.0}"#,
        br#"{"total":8000000000,"available":2000000000,"percent":75.0,"used":6000000000,"free":1000000000}"#,
        br#"[{"device_name":"/dev/mapper/vg-root","fs_type":"ext4","mnt_point":"/","size":100000000000,"used":90000000000,
              "free":10000000000,"percent":90.0,"key":"mnt_point"}]"#,
        &[],
    )
    .unwrap();
    assert_eq!((h.cpu_percent, h.mem_percent, h.disks.len()), (Some(7.5), Some(75.0), 1));

    // Gatus (one result per endpoint, nanoseconds).
    let e = data::endpoints(
        br#"[{"name":"a","group":"g","key":"g_a","results":[{"status":200,"duration":120000000,"success":true}]},
             {"name":"b","key":"_b","results":[{"status":0,"duration":0,"success":false}]}]"#,
    )
    .unwrap();
    assert_eq!((e.up, e.total, e.down.clone(), e.mean_ms), (1, 2, vec!["b".to_owned()], Some(60.0)));

    // Argo CD (fields filter) and Komodo.
    let a = data::apps(br#"{"items":[{"metadata":{"name":"x"},"status":{"sync":{"status":"Synced"},"health":{"status":"Progressing"}}}]}"#).unwrap();
    assert_eq!((a.total, a.synced, a.healthy), (1, 1, 0));
    let s = data::stacks(br#"{"total":3,"running":2,"stopped":0,"down":1,"unhealthy":0,"unknown":0}"#).unwrap();
    assert_eq!((s.running, s.stopped), (2, 1));
}

#[test]
fn bars_turn_yellow_at_85_and_red_at_95() {
    let l = Levels::default();
    assert_eq!(
        [l.tone(84.99), l.tone(85.0), l.tone(94.99), l.tone(95.0)],
        [Tone::Normal, Tone::Warn, Tone::Warn, Tone::Critical]
    );
}

// ---- findings --------------------------------------------------------------------------------

/// P9v13-N1: `source_error` is `TileError::detail`, which keeps the transport's text. On
/// Windows that text starts with the whole address of the request (`win.rs:193`, `:196`,
/// `:211`, `:222`, `:229`); the documentation promises "without addresses".
#[test]
fn source_error_carries_the_address_of_the_request() {
    let w = widget(WidgetKind::Gatus, "https://gatus.example.internal");
    let q = TileQuery::of(&w).unwrap();
    let transport = DownTransport(Mutex::new(Vec::new()));
    let e = fetch_tile(&q, &transport, &NoSecrets).unwrap_err();
    assert!(!e.detail.contains("s3cr3t"));
    let mut results = TileResults::new();
    results.insert(q, TileResult { data: Err(e), at: Utc::now(), failing_since: Some(Utc::now()) });
    let mut widgets = Widgets::default();
    widgets.sync(&[plan(w)]);
    widgets.set_tiles(&results);
    let source_error = widgets.telemetry()[0].source_error.clone().unwrap();
    assert!(
        source_error.starts_with("https://gatus.example.internal/api/v1/endpoints/statuses"),
        "the status shows the address: {source_error}"
    );
}

/// P9v13-N2: the tile lists the next three jobs only; a job that failed but runs later than
/// three others leaves no trace on the tile (no red line, no hint).
#[test]
fn a_failed_job_after_the_next_three_is_not_shown() {
    let body = br#"{"jobs":[
        {"name":"hourly-a","at":"2026-11-28T16:00:00Z","health":"ok"},
        {"name":"hourly-b","at":"2026-11-28T16:05:00Z","health":"ok"},
        {"name":"hourly-c","at":"2026-11-28T16:10:00Z","health":"ok"},
        {"name":"nightly-backup","at":"2026-11-29T03:00:00Z","health":"failed"}]}"#;
    let jobs = data::jobs(body, tessera_homelab::fetch::MAX_JOBS).unwrap();
    let v = view::view(&TileData::Jobs(jobs), "Crontab", t("2026-11-28T15:00:00Z"), Levels::default(), Lang::De);
    let red = v.columns.iter().flatten().any(|m| m.tone == Tone::Critical || m.label_tone == Tone::Critical);
    assert!(!red && v.hint.is_none(), "the failed job is invisible: {v:?}");
}

/// P9v13-N3: `is_web_address` (the check) accepts addresses that `Target::of` refuses (port 0
/// or above 65535, a port that is not a number). The source then has no query, yet the tile is
/// drawn and says "loading" for ever, without `source_error`; the docs say such a tile is not
/// drawn.
#[test]
fn an_address_the_transport_refuses_shows_loading_for_ever() {
    for url in ["https://gatus.example.internal:99999", "https://gatus.example.internal:abc"] {
        let text = format!("[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"{url}\"\n");
        let cfg = parse_str(&text, "review").unwrap();
        let errors: Vec<String> =
            validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect();
        assert!(errors.is_empty(), "{url}: the check accepts it: {errors:?}");
        let w = widget(WidgetKind::Gatus, url);
        assert!(TileQuery::of(&w).is_none(), "{url}: no query");
        let r = TileRequest::of(&plan(w.clone()), &TileResults::new(), Utc::now()).expect("drawn anyway");
        assert!(texts(&r).contains("loading"), "{url}: {}", texts(&r));
        let mut widgets = Widgets::default();
        widgets.sync(&[plan(w)]);
        widgets.set_tiles(&TileResults::new());
        assert_eq!(widgets.telemetry()[0].source_error, None, "{url}: nothing in the status");
    }
    // The source does not even start for it.
    let w = widget(WidgetKind::Gatus, "https://gatus.example.internal:99999");
    let surface = crate::plan::SurfacePlan {
        key: crate::plan::SurfaceKey::Span,
        monitor_index: 0,
        program: None,
        media: None,
        layers: None,
        params: Default::default(),
        fps: 30,
        paused: false,
        rgb_sample: false,
        workspace: crate::plan::WorkspaceInputs::default(),
        widgets: vec![plan(w)],
        widget_fps: 30,
        widget_audio: false,
        canvas: None,
    };
    assert_eq!(homelab_run(&[surface]), None);
}

/// P9v13-N4: the value is rounded for display, the tone uses the exact load: 84.6 % reads
/// "85 %" in white, 94.5 % reads "95 %" in yellow.
#[test]
fn rounded_percent_and_tone_disagree_at_the_thresholds() {
    let host = |cpu: f64| data::Host { cpu_percent: Some(cpu), mem_percent: None, mem_free: None, disks: Vec::new() };
    let v = view::view(&TileData::Host(host(84.6)), "h", Utc::now(), Levels::default(), Lang::De);
    assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("85 %", Tone::Normal));
    let v = view::view(&TileData::Host(host(94.5)), "h", Utc::now(), Levels::default(), Lang::De);
    assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("95 %", Tone::Warn));
}

/// P9v13-N5: "vor 1 Stunde" (rounded by backup-ui) and "vor 2 Tagen" become exact clock times
/// taken from `generatedAt`; the tile shows minutes that backup-ui never said.
#[test]
fn a_relative_last_success_becomes_a_clock_time() {
    let b = data::backups(br#"{"generatedAt":"2026-11-28T15:37:00Z","ok":1,"lastSuccess":"vor 2 Tagen"}"#).unwrap();
    assert_eq!(b.last_success, Some(t("2026-11-26T15:37:00Z")), "minute of generatedAt, two days back");
    let v = view::view(&TileData::Backups(b), "B", t("2026-11-28T15:37:30Z"), Levels::default(), Lang::De);
    let shown = &v.columns[0][1];
    assert!(shown.value.contains(':') && shown.value.contains(' '), "a weekday and a clock time: {}", shown.value);
}

/// P9v13-N6: emptying the token field in the settings writes `token = ""`, which the check
/// reports as a secret written into the file and which blocks saving.
#[test]
fn an_emptied_secret_reads_as_a_plaintext_secret() {
    let cfg = parse_str(
        "[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\"\ntoken = \"\"\n",
        "review",
    )
    .unwrap();
    let errors: Vec<String> =
        validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect();
    assert!(errors.iter().any(|e| e.contains("token") && e.contains("looks like a secret")), "{errors:?}");
}

/// P9v13-N7: the limit went from 16 to 32, the reference still says 16.
#[test]
fn the_reference_names_the_old_widget_limit() {
    let doc = include_str!("../docs/configuration.md");
    assert_eq!(MAX_WIDGETS, 32);
    assert!(doc.contains("Widgets drawn over the wallpaper (at most 16)"));
}

/// P9v13-N11: `TileRequest::visible` only looks at the size. A tile with `opacity = 0` shows
/// nothing, yet it is rasterized, published as a click target and keeps raw input on.
#[test]
fn a_fully_transparent_tile_still_counts_as_visible() {
    let w = WallpaperWidget { opacity: 0.0, ..widget(WidgetKind::Gatus, "https://gatus.example.internal") };
    let r = TileRequest::of(&plan(w), &TileResults::new(), Utc::now()).unwrap();
    assert!(r.layout.shapes.iter().all(|s| match s {
        Shape::Card { fill, edge, .. } => fill.0[3] == 0 && edge.0[3] == 0,
        Shape::Text { runs, .. } => runs.iter().all(|run| run.color.0[3] == 0),
        Shape::Bar { track, fill, .. } => track.0[3] == 0 && fill.0[3] == 0,
        Shape::Icon { color, .. } => color.0[3] == 0,
    }));
    assert!(r.visible(), "counted as visible");
    let hits: Vec<_> = crate::homelab::hits_of([0, 0], std::slice::from_ref(&r)).collect();
    assert_eq!(hits.len(), 1, "a click target although nothing is drawn");
}

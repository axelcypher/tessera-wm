//! Review tests of phase 9, attempt 13 (homelab status tiles), adopted into the regular suite.
//!
//! The parser test is kept as the reviewer wrote it; the threshold test now takes the rounding
//! of P9v13-N4 into account. The tests of the findings check the corrections:
//!
//! - `source_error` names the path and the reason, never the address (P9v13-N1).
//! - A failed cron job later than the next three still shows, in red (P9v13-N2).
//! - An address the transport cannot split is refused by the check and the tile is not drawn
//!   (P9v13-N3).
//! - The tone follows the rounded percent (P9v13-N4).
//! - backup-ui's relative "vor 2 Tagen" is shown as text, never as a clock time (P9v13-N5).
//! - An emptied secret field removes the key: `tessera-settings`,
//!   `tile_editor::tests::emptied_fields_remove_their_key` (P9v13-N6).
//! - The reference names the limit of 32 widgets: `tessera-config`,
//!   `configuration_doc::wallpaper_widgets_reference_names_the_limit` (P9v13-N7).
//! - A tile with `opacity = 0` is not drawn and takes no clicks (P9v13-N11).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, clippy::panic)]

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use tessera_config::widget::{WallpaperWidget, WidgetKind};
use tessera_config::{Severity, parse_str, validate};
use tessera_homelab::data::{self, TileData};
use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};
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

/// A transport whose failure names the whole address, the way a careless transport could.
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
        [l.tone(84.49), l.tone(84.5), l.tone(94.49), l.tone(94.5)],
        [Tone::Normal, Tone::Warn, Tone::Warn, Tone::Critical]
    );
}

// ---- findings --------------------------------------------------------------------------------

/// P9v13-N1: `source_error` names the path that failed and the reason, never the address, even
/// when the transport puts the address into its text.
#[test]
fn source_error_names_the_path_never_the_address() {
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
    assert!(!source_error.contains("example.internal"), "no address: {source_error}");
    assert!(source_error.starts_with("/api/v1/endpoints/statuses?page=1&pageSize=1: "), "the path: {source_error}");
    assert!(source_error.contains("Zeitüberschreitung"), "the reason: {source_error}");
}

/// P9v13-N2: a job that failed but runs later than three others still shows, in red.
#[test]
fn a_failed_job_after_the_next_three_is_shown_in_red() {
    let body = br#"{"jobs":[
        {"name":"hourly-a","at":"2026-11-28T16:00:00Z","health":"ok"},
        {"name":"hourly-b","at":"2026-11-28T16:05:00Z","health":"ok"},
        {"name":"hourly-c","at":"2026-11-28T16:10:00Z","health":"ok"},
        {"name":"nightly-backup","at":"2026-11-29T03:00:00Z","health":"failed"}]}"#;
    let jobs = data::jobs(body, tessera_homelab::fetch::MAX_JOBS).unwrap();
    assert!(jobs.iter().any(|j| j.name == "nightly-backup" && j.problem), "{jobs:?}");
    let v = view::view(&TileData::Jobs(jobs), "Crontab", t("2026-11-28T15:00:00Z"), Levels::default(), Lang::De);
    let red = v.columns.iter().flatten().any(|m| m.tone == Tone::Critical || m.label_tone == Tone::Critical);
    assert!(red, "the failed job is red: {v:?}");
}

/// P9v13-N3: an address the transport cannot split is an error of the check, and such a tile is
/// neither drawn nor fetched; the status says why.
#[test]
fn an_address_the_transport_refuses_is_refused_and_not_drawn() {
    for url in ["https://gatus.example.internal:99999", "https://gatus.example.internal:abc"] {
        let text = format!("[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"{url}\"\n");
        let cfg = parse_str(&text, "review").unwrap();
        let errors: Vec<String> =
            validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect();
        assert!(errors.iter().any(|e| e.contains("usable address")), "{url}: refused: {errors:?}");
        let w = widget(WidgetKind::Gatus, url);
        assert!(TileQuery::of(&w).is_none(), "{url}: no query");
        assert!(TileRequest::of(&plan(w.clone()), &TileResults::new(), Utc::now()).is_none(), "{url}: not drawn");
        let mut widgets = Widgets::default();
        widgets.sync(&[plan(w)]);
        widgets.set_tiles(&TileResults::new());
        let t = &widgets.telemetry()[0];
        assert_eq!(t.source_error, None, "{url}");
        assert_eq!(t.problem.as_deref(), Some("the tile has no usable url"), "{url}");
    }
    // The source does not start for it.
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

/// P9v13-N4: the tone follows the rounded value: "85 %" is yellow, "95 %" red.
#[test]
fn rounded_percent_and_tone_agree_at_the_thresholds() {
    let host = |cpu: f64| data::Host { cpu_percent: Some(cpu), mem_percent: None, mem_free: None, disks: Vec::new() };
    let v = view::view(&TileData::Host(host(84.6)), "h", Utc::now(), Levels::default(), Lang::De);
    assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("85 %", Tone::Warn));
    let v = view::view(&TileData::Host(host(94.5)), "h", Utc::now(), Levels::default(), Lang::De);
    assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("95 %", Tone::Critical));
    let v = view::view(&TileData::Host(host(84.4)), "h", Utc::now(), Levels::default(), Lang::De);
    assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("84 %", Tone::Normal));
}

/// P9v13-N5: "vor 2 Tagen" (rounded by backup-ui) is shown as backup-ui says it, never as a
/// clock time worked out from `generatedAt`.
#[test]
fn a_relative_last_success_stays_relative() {
    let b = data::backups(br#"{"generatedAt":"2026-11-28T15:37:00Z","ok":1,"lastSuccess":"vor 2 Tagen"}"#).unwrap();
    assert_eq!(b.last_success, None, "no clock time from a rounded text");
    let v = view::view(&TileData::Backups(b.clone()), "B", t("2026-11-28T15:37:30Z"), Levels::default(), Lang::De);
    let shown = &v.columns[0][1];
    assert!(!shown.value.contains(':'), "no clock time: {}", shown.value);
    assert!(shown.value.contains("2 Tagen"), "the text of backup-ui: {}", shown.value);
    let v = view::view(&TileData::Backups(b), "B", t("2026-11-28T15:37:30Z"), Levels::default(), Lang::En);
    assert!(v.columns[0][1].value.contains("2 days ago"), "{}", v.columns[0][1].value);
}

/// P9v13-N11: a tile with `opacity = 0` shows nothing, so it is not drawn, is no click target and
/// keeps no raw input on.
#[test]
fn a_fully_transparent_tile_is_hidden() {
    let w = WallpaperWidget { opacity: 0.0, ..widget(WidgetKind::Gatus, "https://gatus.example.internal") };
    assert!(TileRequest::of(&plan(w), &TileResults::new(), Utc::now()).is_none());
}

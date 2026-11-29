//! Review tests of phase 9, attempt 16 (rules as high as the body, the tiles of a surface share
//! the tallest body; corrections of P9v15-N1 to N5).
//!
//! Written as a test module of `tessera-fx` (like `review_p9a15.rs`): copy to
//! `crates/fx/src/review_p9a16.rs` and add `#[cfg(test)] mod review_p9a16;` to
//! `crates/fx/src/lib.rs`. They use `crate::homelab` and `crate::widgets` of `tessera-fx` and the
//! public API of `tessera-homelab`.
//!
//! Six tests check the target state; one documents a behaviour the report names (P9v16-N1: the
//! shared height is shared at 100 %, so tiles of different `scale` get rules of different
//! length on the same monitor).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, clippy::panic)]

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use tessera_config::widget::{WallpaperWidget, WidgetKind};
use tessera_homelab::data::{Disk, Host, Job, Storage, TileData};
use tessera_homelab::layout::{Shape, TileLayout};
use tessera_homelab::view::{Lang, Levels, view};
use tessera_homelab::{TileQuery, TileResult, sample};

use crate::homelab::{TileRequest, TileResults, tile_requests};
use crate::widgets::WidgetPlan;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-28T15:00:00Z").unwrap().with_timezone(&Utc)
}

/// A tile of `kind` with an address of its own (`i` keeps the queries apart).
fn plan(kind: WidgetKind, i: usize, dpi: f32, f: impl FnOnce(&mut WallpaperWidget)) -> WidgetPlan {
    let mut w = WallpaperWidget {
        kind,
        url: format!("https://tile-{i}.example.internal"),
        position: Some([0.1 * i as f32, 0.1]),
        ..WallpaperWidget::default()
    };
    f(&mut w);
    WidgetPlan { index: i, monitor: 0, area: [0.0, 0.0, 2560.0, 1440.0], scale: dpi, widget: Arc::new(w) }
}

fn answer(results: &mut TileResults, p: &WidgetPlan, data: TileData) {
    results.insert(TileQuery::of(&p.widget).unwrap(), TileResult { data: Ok(data), at: now(), failing_since: None });
}

fn host(disks: usize) -> TileData {
    let disk = |i: usize| Disk { mount: format!("/d{i}"), space: Storage { total: 100.0 * GIB, free: 40.0 * GIB } };
    TileData::Host(Host {
        cpu_percent: Some(10.0),
        mem_percent: Some(20.0),
        mem_free: Some(2.0 * GIB),
        disks: (0..disks).map(disk).collect(),
    })
}

fn rules(l: &TileLayout) -> Vec<[f32; 4]> {
    l.shapes.iter().filter_map(|s| if let Shape::Rule { rect, .. } = s { Some(*rect) } else { None }).collect()
}

/// The top of the name (the last shape, centred text below the body).
fn name_top(l: &TileLayout) -> f32 {
    match l.shapes.last() {
        Some(Shape::Text { rect, .. }) => rect[1],
        other => panic!("the name comes last: {other:?}"),
    }
}

/// Every kind with its sample and a host with four disks, side by side on one surface: all
/// tiles are as tall as the host (four rows, 94 px at 100 %), every rule spans that body, on whole
/// pixels, and every name lies on the same line. At DPI 1.0, 1.25, 1.5 and 1.75.
#[test]
fn every_tile_of_a_surface_shares_the_tallest_body() {
    for dpi in [1.0, 1.25, 1.5, 1.75] {
        let mut results = TileResults::new();
        let mut plans = Vec::new();
        for (i, &kind) in WidgetKind::TILES.iter().enumerate() {
            let p = plan(kind, i, dpi, |_| {});
            answer(&mut results, &p, sample(kind, now()).unwrap());
            plans.push(p);
        }
        let four = plan(WidgetKind::Glances, 99, dpi, |_| {});
        answer(&mut results, &four, host(4));
        plans.push(four);
        let tiles = tile_requests(&plans, &results, now());
        assert_eq!(tiles.len(), plans.len());
        let body = 4.0 * 22.0 + 3.0 * 2.0;
        let height = ((6.0 + body + 4.0 + 16.0 + 6.0) * dpi).round();
        for t in &tiles {
            assert_eq!(t.layout.size[1], height, "at {dpi}: {:?}", t.layout.size);
            assert!((name_top(&t.layout) - (6.0 + body + 4.0) * dpi).abs() < 1e-3, "names on one line at {dpi}");
            for r in rules(&t.layout) {
                assert_eq!(r[0].fract(), 0.0, "rule on a whole pixel at {dpi}: {r:?}");
                assert!((r[1] - 6.0 * dpi).abs() < 1e-3 && (r[3] - body * dpi).abs() < 1e-3, "at {dpi}: {r:?}");
            }
        }
    }
}

/// Only tiles that are drawn set the shared height: a tall host that is disabled, fully
/// transparent or without a usable address leaves the Gatus tile at its own height.
#[test]
fn tiles_that_are_not_drawn_do_not_stretch_the_others() {
    let gatus = plan(WidgetKind::Gatus, 0, 1.0, |_| {});
    let mut results = TileResults::new();
    answer(&mut results, &gatus, sample(WidgetKind::Gatus, now()).unwrap());
    let alone = TileRequest::of(&gatus, &results, now()).unwrap();
    assert_eq!(alone.layout.size[1], 78.0);
    let tall = plan(WidgetKind::Glances, 1, 1.0, |_| {});
    answer(&mut results, &tall, host(4));
    type Case = (&'static str, fn(&mut WallpaperWidget));
    let cases: [Case; 3] = [
        ("disabled", |w| w.enabled = false),
        ("transparent", |w| w.opacity = 0.0),
        ("no usable url", |w| w.url = "not an address".into()),
    ];
    for (why, f) in cases {
        let mut w = (*tall.widget).clone();
        f(&mut w);
        let hidden = WidgetPlan { widget: Arc::new(w), ..tall.clone() };
        let tiles = tile_requests(&[gatus.clone(), hidden], &results, now());
        assert_eq!(tiles, std::slice::from_ref(&alone), "{why}");
    }
}

/// A tile before its first answer and a tile in error stand in the shared height too, figures
/// and icon centred in it; a crontab list of three jobs (54.4 px) makes the others as tall
/// (P9v15-N5 b: the names line up).
#[test]
fn loading_error_and_list_tiles_share_the_height() {
    let mut results = TileResults::new();
    let loading = plan(WidgetKind::Gatus, 0, 1.0, |_| {});
    let failed = plan(WidgetKind::ArgoCd, 1, 1.0, |_| {});
    results.insert(
        TileQuery::of(&failed.widget).unwrap(),
        TileResult {
            data: Err(tessera_homelab::TileError {
                kind: tessera_homelab::fetch::ErrorKind::Http(500),
                detail: "HTTP 500".into(),
            }),
            at: now(),
            failing_since: Some(now() - Duration::minutes(3)),
        },
    );
    let cron = plan(WidgetKind::CrontabUi, 2, 1.0, |_| {});
    let job = |h: i64, name: &str| Job { at: Some(now() + Duration::hours(h)), name: name.into(), problem: false };
    answer(&mut results, &cron, TileData::Jobs(vec![job(1, "a"), job(30, "b"), job(60, "c")]));
    let tiles = tile_requests(&[loading, failed, cron], &results, now());
    let body = 3.0 * 16.0 + 2.0 * 3.2;
    for t in &tiles {
        assert!((t.layout.size[1] - (6.0_f32 + body + 26.0).round()).abs() < 1e-3, "{:?}", t.layout.size);
        assert!((name_top(&t.layout) - (6.0 + body + 4.0)).abs() < 1e-3);
        // The big icon is centred in the body.
        let icon = t
            .layout
            .shapes
            .iter()
            .find_map(|s| if let Shape::Icon { rect, .. } = s { (rect[0] == 0.0).then_some(*rect) } else { None })
            .unwrap();
        assert!((icon[1] + icon[3] / 2.0 - (6.0 + body / 2.0)).abs() < 1e-3);
    }
}

/// The figures of a shorter column are centred in the shared body: the gap above the first row
/// equals the gap below the last one.
#[test]
fn shorter_columns_are_centred() {
    let mut results = TileResults::new();
    let short = plan(WidgetKind::Glances, 0, 1.0, |_| {});
    answer(&mut results, &short, host(1));
    let tall = plan(WidgetKind::Glances, 1, 1.0, |_| {});
    answer(&mut results, &tall, host(4));
    let tiles = tile_requests(&[short, tall], &results, now());
    let body = 94.0;
    let bars: Vec<[f32; 4]> = tiles[0]
        .layout
        .shapes
        .iter()
        .filter_map(|s| if let Shape::Bar { rect, .. } = s { Some(*rect) } else { None })
        .collect();
    // Two rows on the left (CPU, memory) and one disk on the right: rows are 22 px, the bar
    // ends a row.
    for (x, rows) in [(32.0, 2.0), (bars.iter().map(|b| b[0]).fold(0.0, f32::max), 1.0)] {
        let col: Vec<_> = bars.iter().filter(|b| b[0] == x).collect();
        assert_eq!(col.len() as f32, rows, "rows of column at {x}");
        let top = col.iter().map(|b| b[1]).fold(f32::MAX, f32::min) - 16.0 - 2.0;
        let bottom = col.iter().map(|b| b[1] + b[3]).fold(0.0, f32::max);
        assert!(((top - 6.0) - (6.0 + body - bottom)).abs() < 1e-3, "column at {x}: {top}..{bottom}");
    }
}

/// English times keep two letters for the day, like German ones, so that they fit the time
/// column of 56 px (P9v15-N4): every weekday.
#[test]
fn english_days_have_two_letters() {
    for d in 1..=7 {
        let job = Job { at: Some(now() + Duration::days(d)), name: "x".into(), problem: false };
        let v = view(&TileData::Jobs(vec![job]), "Crontab", now(), Levels::default(), Lang::En);
        let tag = &v.columns[0][0].tag;
        let day = tag.split(' ').next().unwrap();
        assert_eq!(day.chars().count(), 2, "{tag}");
        assert!(tag.chars().count() <= 8, "{tag}");
    }
}

/// Changing the figures of one tile so that its body grows changes the layout of every tile of
/// the surface, so all of them are rasterized anew (rare: disks or nodes come and go, a tile
/// fails); unchanged bodies keep the pictures.
#[test]
fn a_taller_tile_changes_every_request_of_the_surface() {
    let mut results = TileResults::new();
    let gatus = plan(WidgetKind::Gatus, 0, 1.0, |_| {});
    answer(&mut results, &gatus, sample(WidgetKind::Gatus, now()).unwrap());
    let host_plan = plan(WidgetKind::Glances, 1, 1.0, |_| {});
    answer(&mut results, &host_plan, host(2));
    let before = tile_requests(&[gatus.clone(), host_plan.clone()], &results, now());
    answer(&mut results, &host_plan, host(1));
    let same = tile_requests(&[gatus.clone(), host_plan.clone()], &results, now());
    assert_eq!(before[0], same[0], "the host still has two rows: Gatus keeps its picture");
    answer(&mut results, &host_plan, host(3));
    let after = tile_requests(&[gatus, host_plan], &results, now());
    assert_ne!(before[0], after[0], "Gatus is drawn anew in the taller body");
}

/// Documents P9v16-N1: the body is shared at 100 % and every tile multiplies it by its own
/// `scale`; a tile at `scale = 1.5` beside one at 1.0 has rules half again as long, although the
/// docs say every line on the monitor has the same length.
#[test]
fn finding_tiles_of_other_scale_have_rules_of_other_length() {
    let mut results = TileResults::new();
    let a = plan(WidgetKind::Glances, 0, 1.0, |_| {});
    let b = plan(WidgetKind::Glances, 1, 1.0, |w| w.scale = 1.5);
    answer(&mut results, &a, host(2));
    answer(&mut results, &b, host(2));
    let tiles = tile_requests(&[a, b], &results, now());
    let [ra, rb] = [rules(&tiles[0].layout)[0], rules(&tiles[1].layout)[0]];
    assert_eq!((ra[3], rb[3]), (46.0, 69.0));
}

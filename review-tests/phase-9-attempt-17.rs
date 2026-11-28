//! Review tests of phase 9, attempt 17 (short rules within a tile: 24 px at 100 %, centred on the
//! body, as on the homepage since gitops-homelab #144).
//!
//! Written to be mounted as `crates/fx/src/review_p9a17.rs` with `#[cfg(test)] mod review_p9a17;`
//! in `crates/fx/src/lib.rs`. Five tests check the target state; one documents the half-pixel
//! ends of the rule (P9v17-N2, not a requirement).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, clippy::panic)]

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use tessera_config::widget::{WallpaperWidget, WidgetKind};
use tessera_homelab::data::{Disk, Host, Job, Storage, TileData};
use tessera_homelab::layout::{Look, Rgba, Shape, TEXT, TileLayout, body_of, layout_in};
use tessera_homelab::view::{Icon, Metric, TileView, Tone};
use tessera_homelab::{TileQuery, TileResult, sample, tile_layout};

use crate::homelab::{TileResults, tile_requests};
use crate::widgets::WidgetPlan;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const DPIS: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-28T15:00:00Z").unwrap().with_timezone(&Utc)
}

fn metric() -> Metric {
    Metric { value: "23 %".into(), tag: "/data".into(), mini: None, tone: Tone::Normal, bar: Some(0.5), long: false }
}

fn two_columns(left: usize, right: usize) -> TileView {
    TileView {
        icon: Icon::Pulse,
        columns: vec![vec![metric(); left], vec![metric(); right]],
        list: false,
        name: "a".into(),
    }
}

fn rules(l: &TileLayout) -> Vec<([f32; 4], Rgba)> {
    l.shapes
        .iter()
        .filter_map(|s| if let Shape::Rule { rect, color } = s { Some((*rect, *color)) } else { None })
        .collect()
}

/// The vertical span of the figures of all columns: the top of the first value to the bottom of
/// the last bar.
fn figures_span(l: &TileLayout) -> (f32, f32) {
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for s in &l.shapes {
        match s {
            Shape::Pair { rect, .. } => top = top.min(rect[1]),
            Shape::Bar { rect, .. } => bottom = bottom.max(rect[1] + rect[3]),
            _ => {}
        }
    }
    (top, bottom)
}

/// Every body from two to ten rows (in either column), alone and in shared heights (also the
/// fractional ones a Crontab list brings, and values beyond the cap), at DPI 1.0, 1.25, 1.5 and
/// 2.0: one rule, 24 px × scale high, its middle at the middle of the body and of the figures of
/// the taller column, inside the body, on whole pixels horizontally.
#[test]
fn the_rule_is_24_px_and_centred_for_every_body() {
    for s in DPIS {
        let look = Look { scale: s, color: TEXT, opacity: 1.0 };
        for rows in 2..=10 {
            for view in [two_columns(2, rows), two_columns(rows, 2)] {
                for shared in [0.0, 46.0, 54.4, 70.0, 73.6, 94.0, 238.0, 1e6, f32::NAN] {
                    let l = layout_in(&view, &look, shared);
                    let shared = if shared.is_finite() { shared.min(238.0) } else { 0.0 };
                    let body = shared.max(body_of(&view));
                    let r = rules(&l);
                    assert_eq!(r.len(), 1, "one rule between two columns");
                    let [x, y, w, h] = r[0].0;
                    let ctx = format!("rows {rows}, shared {shared}, scale {s}: {:?}", r[0].0);
                    assert!((h - 24.0 * s).abs() < 1e-3, "24 px high: {ctx}");
                    assert!((y + h / 2.0 - (6.0 + body / 2.0) * s).abs() < 1e-3, "centred on the body: {ctx}");
                    assert!(y >= 6.0 * s - 1e-3 && y + h <= (6.0 + body) * s + 1e-3, "inside the body: {ctx}");
                    let (top, bottom) = figures_span(&l);
                    assert!(((top + bottom) / 2.0 - (y + h / 2.0)).abs() < 1e-3, "centred on the figures: {ctx}");
                    assert_eq!((x.fract(), w.fract()), (0.0, 0.0), "whole pixels horizontally: {ctx}");
                    assert!(w >= 1.0, "at least a pixel wide: {ctx}");
                }
            }
        }
    }
}

/// The rule keeps its colour: the track of the bars (the text at 20 %), faded by the opacity.
#[test]
fn the_rule_keeps_the_colour_of_the_track() {
    let color = Rgba::rgb(0x12, 0x34, 0x56);
    for opacity in [1.0, 0.5] {
        let l = layout_in(&two_columns(2, 3), &Look { scale: 1.25, color, opacity }, 0.0);
        let track = l.shapes.iter().find_map(|s| if let Shape::Bar { track, .. } = s { Some(*track) } else { None });
        assert_eq!(Some(rules(&l)[0].1), track);
        assert_eq!(rules(&l)[0].1, color.faded(0.2 * opacity));
    }
}

/// Only a second column brings a rule: Argo CD, Komodo, Crontab, Backup and Gatus have none
/// (Tessera has no combined Argo CD · Komodo tile; each is a widget of its own), the others one.
#[test]
fn only_a_second_column_brings_a_rule() {
    for kind in WidgetKind::TILES {
        let result = TileResult { data: Ok(sample(kind, now()).unwrap()), at: now(), failing_since: None };
        let w = WallpaperWidget { kind, ..WallpaperWidget::default() };
        let l = tile_layout(&w, Some(&result), 1.0, now());
        let columns = tessera_homelab::tile::tile_view(&w, Some(&result), now()).columns.len();
        assert_eq!(rules(&l).len(), columns.saturating_sub(1), "{kind:?}");
        for (r, _) in rules(&l) {
            assert_eq!(r[3], 24.0, "{kind:?}: {r:?}");
        }
    }
}

fn plan(kind: WidgetKind, i: usize, dpi: f32) -> WidgetPlan {
    let w = WallpaperWidget {
        kind,
        url: format!("https://tile-{i}.example.internal"),
        position: Some([0.1 * i as f32, 0.1]),
        ..WallpaperWidget::default()
    };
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

/// On a surface whose tallest tile is a Crontab list of four jobs (73.6 px, a fractional body),
/// the host beside it gets the shared body: its rule stays 24 px × DPI and centred on that body,
/// its figures centred around the rule.
#[test]
fn on_a_surface_the_rule_is_centred_on_the_shared_body() {
    for dpi in DPIS {
        let list = plan(WidgetKind::CrontabUi, 0, dpi);
        let glances = plan(WidgetKind::Glances, 1, dpi);
        let mut results = TileResults::new();
        let job = |m: i64| Job { at: Some(now() + Duration::minutes(m)), name: format!("job {m}"), problem: false };
        answer(&mut results, &list, TileData::Jobs((1..=4).map(job).collect()));
        answer(&mut results, &glances, host(2));
        let tiles = tile_requests(&[list, glances], &results, now());
        let body = 4.0 * 16.0 + 3.0 * 3.2;
        assert_eq!(tiles[0].layout.size[1], tiles[1].layout.size[1], "one height at {dpi}");
        let r = rules(&tiles[1].layout);
        assert_eq!(r.len(), 1);
        let [_, y, _, h] = r[0].0;
        assert!((h - 24.0 * dpi).abs() < 1e-3 && (y + h / 2.0 - (6.0 + body / 2.0) * dpi).abs() < 1e-3, "{dpi}: {r:?}");
        let (top, bottom) = figures_span(&tiles[1].layout);
        assert!(((top + bottom) / 2.0 - (y + h / 2.0)).abs() < 1e-3, "figures around the rule at {dpi}");
    }
}

/// The rule's width is the scaled 1 px, rounded: 1 px up to 1.49, 2 px at 1.5 and 2.0 (unchanged
/// since P9v15-N2).
#[test]
fn the_rule_is_one_pixel_wide_at_100_and_125() {
    let width =
        |s: f32| rules(&layout_in(&two_columns(2, 2), &Look { scale: s, color: TEXT, opacity: 1.0 }, 0.0))[0].0[2];
    assert_eq!([width(1.0), width(1.25), width(1.5), width(2.0)], [1.0, 1.0, 2.0, 2.0]);
}

/// P9v17-N2 (evidence): y and height are not rounded, so at 125 % and 150 % the ends of the rule
/// fall between pixels (two rows: 21.25 to 51.25 at 125 %, 25.5 to 61.5 at 150 %). With a bar
/// track of 20 % alpha the soft end pixels are 5–15 % alpha, practically invisible.
#[test]
fn finding_the_ends_of_the_rule_fall_between_pixels() {
    let top =
        |s: f32| rules(&layout_in(&two_columns(2, 2), &Look { scale: s, color: TEXT, opacity: 1.0 }, 0.0))[0].0[1];
    assert_eq!([top(1.0), top(1.25), top(1.5), top(2.0)], [17.0, 21.25, 25.5, 34.0]);
    // A Crontab list as the shared body (54.4 px) puts the rule off the grid even at 100 %.
    let off = rules(&layout_in(&two_columns(2, 2), &Look { scale: 1.0, color: TEXT, opacity: 1.0 }, 54.4))[0].0[1];
    assert!((off - 21.2).abs() < 1e-4, "{off}");
}

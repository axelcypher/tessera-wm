//! Review tests of phase 9, attempt 15 (homelab status tiles look like the homepage's info bar),
//! adopted into the regular suite.
//!
//! The checks of the target state (grid, bounds, ear clipping, parity of the pair) are kept as
//! the reviewer wrote them; the check of the rules follows the info bar's change to rules as high
//! as the body. The evidence for the findings now checks their corrections:
//!
//! - Longhorn asked but not read shows "Longhorn – keine Daten" in yellow (P9v15-N1).
//! - Every rule lies on whole pixels (P9v15-N2).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, clippy::panic)]

use chrono::{DateTime, Utc};
use tessera_config::widget::{WallpaperWidget, WidgetKind};
use tessera_homelab::data::{Cluster, Disk, Endpoints, Host, Storage, TileData};
use tessera_homelab::layout::{Shape, Stroke, TileLayout, icon_strokes, triangles};
use tessera_homelab::view::{Icon, Lang, Levels, Tone, error_view, loading_view, view};
use tessera_homelab::{TileResult, sample, tile_layout};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-28T15:00:00Z").unwrap().with_timezone(&Utc)
}

fn widget(kind: WidgetKind, scale: f32) -> WallpaperWidget {
    WallpaperWidget { kind, scale, ..WallpaperWidget::default() }
}

fn laid_out(kind: WidgetKind, data: TileData, scale: f32, dpi: f32) -> TileLayout {
    let result = TileResult { data: Ok(data), at: now(), failing_since: None };
    tile_layout(&widget(kind, scale), Some(&result), dpi, now())
}

fn rect_of(s: &Shape) -> [f32; 4] {
    match s {
        Shape::Text { rect, .. }
        | Shape::Pair { rect, .. }
        | Shape::Bar { rect, .. }
        | Shape::Rule { rect, .. }
        | Shape::Icon { rect, .. } => *rect,
    }
}

fn rules(l: &TileLayout) -> Vec<[f32; 4]> {
    l.shapes.iter().filter_map(|s| if let Shape::Rule { rect, .. } = s { Some(*rect) } else { None }).collect()
}

/// The big icon: the first icon of 20 pixels (at 100 %) on the left.
fn big_icon(l: &TileLayout) -> [f32; 4] {
    l.shapes
        .iter()
        .find_map(|s| if let Shape::Icon { rect, .. } = s { (rect[0] == 0.0).then_some(*rect) } else { None })
        .expect("the big icon on the left")
}

/// Tiles with all kinds of row counts: every sample, a host with four disks, a cluster with
/// nodes not ready, a Gatus with many endpoints down.
fn variety() -> Vec<(WidgetKind, TileData)> {
    let mut out: Vec<_> = WidgetKind::TILES.iter().map(|&k| (k, sample(k, now()).unwrap())).collect();
    let disk = |m: &str| Disk { mount: m.into(), space: Storage { total: 100.0 * GIB, free: 3.0 * GIB } };
    out.push((
        WidgetKind::Glances,
        TileData::Host(Host {
            cpu_percent: Some(99.0),
            mem_percent: Some(90.0),
            mem_free: Some(1.0 * GIB),
            disks: vec![disk("/"), disk("/data/with/a/very/long/mount/point"), disk("/srv"), disk("/backup")],
        }),
    ));
    out.push((
        WidgetKind::Kubernetes,
        TileData::Cluster(Cluster {
            cpu_percent: Some(12.0),
            mem_percent: Some(40.0),
            mem_free: Some(20.0 * GIB),
            nodes: 5,
            nodes_ready: 2,
            longhorn: Some(Storage { total: 1000.0 * GIB, free: 10.0 * GIB }),
            longhorn_asked: true,
        }),
    ));
    out.push((
        WidgetKind::Gatus,
        TileData::Endpoints(Endpoints {
            up: 1,
            total: 40,
            down: (0..39).map(|i| format!("endpoint-with-a-long-name-{i}")).collect(),
            mean_ms: None,
        }),
    ));
    out
}

const SCALES: [(f32, f32); 6] = [(0.5, 1.0), (0.5, 1.25), (1.0, 1.0), (1.0, 1.5), (2.0, 1.75), (3.0, 1.0)];

/// Since Homelab's change of the info bar (gitops-homelab #129) a rule spans the whole body,
/// which the tallest tile of the surface sets (reviewer's check of two rows adapted).
#[test]
fn every_rule_spans_the_body_and_is_centred_on_it() {
    for (scale, dpi) in SCALES {
        let s = scale * dpi;
        for (kind, data) in variety() {
            let l = laid_out(kind, data, scale, dpi);
            let icon = big_icon(&l);
            let middle = icon[1] + icon[3] / 2.0;
            for r in rules(&l) {
                assert!((r[1] - 6.0 * s).abs() < 1e-3, "{kind:?} at {s}: rule {r:?} does not start at the body");
                assert!(r[3] >= 46.0 * s - 1e-3, "{kind:?} at {s}: rule {r:?} lower than two rows");
                assert!((r[1] + r[3] / 2.0 - middle).abs() < 1e-3, "{kind:?} at {s}: rule {r:?} not centred");
            }
        }
    }
}

#[test]
fn rows_follow_the_grid_of_the_info_bar() {
    let host = Host {
        cpu_percent: Some(10.0),
        mem_percent: Some(50.0),
        mem_free: Some(8.0 * GIB),
        disks: vec![
            Disk { mount: "/".into(), space: Storage { total: 100.0 * GIB, free: 40.0 * GIB } },
            Disk { mount: "/data".into(), space: Storage { total: 100.0 * GIB, free: 70.0 * GIB } },
        ],
    };
    let l = laid_out(WidgetKind::Glances, TileData::Host(host), 1.0, 1.0);
    // 20 icon + 12 + 104 + 12 + 104; 6 + 46 + 4 + 16 + 6.
    assert_eq!(l.size, [252.0, 78.0]);
    assert_eq!(rules(&l), [[148.0, 6.0, 1.0, 46.0]]);
    let bars: Vec<[f32; 4]> =
        l.shapes.iter().filter_map(|s| if let Shape::Bar { rect, .. } = s { Some(*rect) } else { None }).collect();
    // Left column at x = 32, 104 wide; right column after the rule and the gap, 91 wide.
    assert_eq!(
        bars,
        [[32.0, 24.0, 104.0, 4.0], [32.0, 48.0, 104.0, 4.0], [161.0, 24.0, 91.0, 4.0], [161.0, 48.0, 91.0, 4.0]]
    );
    let minis: Vec<[f32; 4]> = l
        .shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Icon { rect, icon: Icon::Cpu | Icon::Mem, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(minis, [[124.0, 8.0, 12.0, 12.0], [124.0, 32.0, 12.0, 12.0]], "12 px at the right edge");
    let pairs: Vec<[f32; 4]> =
        l.shapes.iter().filter_map(|s| if let Shape::Pair { rect, .. } = s { Some(*rect) } else { None }).collect();
    assert_eq!(pairs, [[163.0, 6.0, 89.0, 16.0], [163.0, 30.0, 89.0, 16.0]], "value 2 px inside");
    // The name: centred under the whole tile, 4 px below the body.
    assert!(l.shapes.iter().any(|s| matches!(s, Shape::Text { rect, .. } if *rect == [0.0, 56.0, 252.0, 16.0])));
}

#[test]
fn shapes_stay_inside_the_tile_at_every_scale() {
    let long = "a-very-long-name-of-a-host-that-does-not-fit-into-any-tile-at-all".repeat(3);
    for (scale, dpi) in SCALES {
        let mut layouts: Vec<TileLayout> = variety()
            .into_iter()
            .map(|(kind, data)| {
                let result = TileResult { data: Ok(data), at: now(), failing_since: None };
                let w = WallpaperWidget { name: long.clone(), ..widget(kind, scale) };
                tile_layout(&w, Some(&result), dpi, now())
            })
            .collect();
        for kind in WidgetKind::TILES {
            layouts.push(tile_layout(&widget(kind, scale), None, dpi, now()));
        }
        for l in &layouts {
            for shape in &l.shapes {
                let [x, y, w, h] = rect_of(shape);
                assert!(x >= 0.0 && y >= 0.0, "{shape:?}");
                // The size is rounded, the shapes are not: half a pixel of slack.
                assert!(x + w <= l.size[0] + 0.5 && y + h <= l.size[1] + 0.5, "{:?}: {shape:?}", l.size);
            }
        }
    }
}

#[test]
fn only_lists_of_names_cut_their_value() {
    // Values of figures are shown whole (cut_value false), lists of names give way to the tag.
    for (kind, data) in variety() {
        let v = view(&data, "x", now(), Levels::default(), Lang::De);
        for m in v.columns.iter().flatten() {
            let is_figure = m.bar.is_some() || m.mini.is_some();
            assert!(!(is_figure && m.long), "{kind:?}: a figure that may be cut: {m:?}");
        }
    }
    let e = error_view(WidgetKind::Gatus, "Gatus", "no answer from the system", Some(now()), now(), Lang::En);
    assert!(e.columns[0][1].long && e.columns[0][1].tag.starts_with("since "), "{e:?}");
    let l = loading_view(WidgetKind::Glances, "vm");
    assert_eq!((l.columns.len(), l.columns[0].len()), (1, 2), "two rows like the homepage: … and an empty one");
}

/// Twice the signed area of a triangle.
fn cross(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn shoelace(p: &[[f32; 2]]) -> f32 {
    (0..p.len()).map(|i| cross([0.0, 0.0], p[i], p[(i + 1) % p.len()])).sum::<f32>() / 2.0
}

/// The triangles cover the polygon exactly once: all turn the polygon's way and their areas add
/// up to its area.
fn assert_covers(p: &[[f32; 2]], what: &str) {
    let t = triangles(p);
    assert_eq!(t.len(), p.len() - 2, "{what}: n - 2 triangles");
    let whole = shoelace(p);
    let mut sum = 0.0;
    for &[a, b, c] in &t {
        let twice = cross(p[a], p[b], p[c]);
        assert!(twice * whole.signum() >= 0.0, "{what}: a triangle turned the other way");
        sum += twice / 2.0;
    }
    assert!((sum - whole).abs() <= 1e-3 * whole.abs().max(1.0), "{what}: {sum} vs {whole}");
}

#[test]
fn ear_clipping_covers_concave_polygons_once() {
    // Stars with 5 to 24 points, both ways round.
    for n in 5..=24 {
        let mut star: Vec<[f32; 2]> = (0..2 * n)
            .map(|i| {
                let a = i as f32 * std::f32::consts::PI / n as f32;
                let r = if i % 2 == 0 { 10.0 } else { 3.0 + (i % 3) as f32 };
                [12.0 + r * a.cos(), 12.0 + r * a.sin()]
            })
            .collect();
        assert_covers(&star, &format!("star {n}"));
        star.reverse();
        assert_covers(&star, &format!("star {n} reversed"));
    }
    // A comb: deep notches, each a reflex corner next to the next tooth.
    let mut comb = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0]];
    for i in (0..10).rev() {
        let x = i as f32 * 2.0;
        comb.extend([[x + 2.0, 10.0], [x + 1.0, 10.0], [x + 1.0, 2.0], [x, 2.0]]);
    }
    comb.pop();
    comb.push([0.0, 10.0]);
    assert_covers(&comb, "comb");
    // The whale both ways round.
    let Stroke::Fill(whale) = icon_strokes(Icon::Docker)[0] else { panic!("the whale is filled") };
    assert_covers(whale, "whale");
    let mut back = whale.to_vec();
    back.reverse();
    assert_covers(&back, "whale reversed");
    // Nothing to fill: no panic, no triangles.
    assert!(triangles(&[]).is_empty() && triangles(&[[0.0, 0.0], [1.0, 1.0]]).is_empty());
    assert!(triangles(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]]).is_empty(), "collinear");
    assert!(triangles(&[[f32::NAN, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]).len() <= 2, "NaN does not panic");
}

/// P9v15-N1: with `longhorn = true` and no Longhorn answer the tile says so in yellow, like the
/// homepage ("Longhorn – keine Daten"), and keeps its two columns.
#[test]
fn a_missing_longhorn_is_said_in_yellow() {
    let w = widget(WidgetKind::Kubernetes, 1.0);
    assert!(w.longhorn, "Longhorn is asked for by default");
    let c = Cluster {
        cpu_percent: Some(12.0),
        mem_percent: Some(40.0),
        mem_free: Some(20.0 * GIB),
        nodes: 3,
        nodes_ready: 3,
        longhorn: None,
        longhorn_asked: true,
    };
    let v = view(&TileData::Cluster(c.clone()), "k3s", now(), Levels::default(), Lang::De);
    let row = &v.columns[1][0];
    assert_eq!((row.value.as_str(), row.tag.as_str(), row.tone), ("Longhorn", "keine Daten", Tone::Warn));
    let l = laid_out(WidgetKind::Kubernetes, TileData::Cluster(c), 1.0, 1.0);
    assert_eq!(l.size[0], 252.0, "two columns, as with an answer");
    assert_eq!(rules(&l).len(), 1);
}

/// P9v15-N2: every rule starts on a whole pixel and is whole pixels wide, at every scale (at
/// 0.625 it was at x = 92.5, spread over two columns of pixels at half strength).
#[test]
fn rules_lie_on_whole_pixels() {
    let l = laid_out(WidgetKind::Glances, sample(WidgetKind::Glances, now()).unwrap(), 0.5, 1.25);
    let [r] = rules(&l)[..] else { panic!("one rule") };
    assert_eq!((r[0], r[2]), (93.0, 1.0));
    for (scale, dpi) in SCALES {
        for (kind, data) in variety() {
            for r in rules(&laid_out(kind, data, scale, dpi)) {
                assert!(r[0].fract() == 0.0 && r[2].fract() == 0.0, "{kind:?} at {scale} × {dpi}: {r:?}");
            }
        }
    }
}

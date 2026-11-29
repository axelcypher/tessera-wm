//! Review tests, phase 9, attempt 21: the areas of the wallpaper widgets
//! (`tessera_settings::widget_area`). Run them by copying this file to
//! `crates/settings/tests/review_p9a21_area.rs` and `cargo test -p tessera-settings --test
//! review_p9a21_area`.
#![allow(clippy::unwrap_used, clippy::float_cmp)]

use chrono::Utc;
use tessera_config::bar::BarMonitor;
use tessera_config::widget::{TextAlign, TileAnchor, TraceDirection, WallpaperWidget, WidgetKind};
use tessera_settings::widget_area::{
    Footprint, Monitor, Point, area, example_tile, footprint, intersection, lyrics_block, monitors, overlaps,
    overlaps_by_widget, tile_origin,
};

const FULL_HD: Monitor = Monitor { size: [1920.0, 1080.0], scale: 1.0 };

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<Point> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn widget(kind: WidgetKind, position: [f32; 2]) -> WallpaperWidget {
    WallpaperWidget { kind, position: Some(position), ..WallpaperWidget::default() }
}

/// Sutherland–Hodgman against reference values: a triangle in a square, a rotated square, nested
/// polygons, identical polygons, a polygon touching in a single corner.
#[test]
fn intersections_match_reference_areas() {
    let square = rect(0.0, 0.0, 10.0, 10.0);
    let triangle = vec![[5.0, -5.0], [15.0, 5.0], [5.0, 5.0]];
    // The part of the triangle in the square: x 5..10, y 0..5 (the hypotenuse y = x - 10 stays
    // below the square).
    let cut = intersection(&triangle, &square);
    assert!((area(&cut) - 25.0).abs() < 1e-3, "{cut:?}");
    assert!((area(&intersection(&square, &square)) - 100.0).abs() < 1e-3, "identical");
    let inner = rect(2.0, 2.0, 3.0, 3.0);
    assert!((area(&intersection(&inner, &square)) - 9.0).abs() < 1e-3, "nested, subject inside");
    assert!((area(&intersection(&square, &inner)) - 9.0).abs() < 1e-3, "nested, clip inside");
    let corner = rect(10.0, 10.0, 5.0, 5.0);
    assert!(area(&intersection(&square, &corner)) < 1e-3, "one corner in common");
    // Symmetric in its arguments (as areas).
    let diamond = vec![[5.0, -2.0], [12.0, 5.0], [5.0, 12.0], [-2.0, 5.0]];
    let (a, b) = (area(&intersection(&square, &diamond)), area(&intersection(&diamond, &square)));
    assert!((a - b).abs() < 1e-3, "{a} {b}");
    // Square minus four corner triangles of legs 3: 100 - 4 × 4.5 = 82.
    assert!((a - 82.0).abs() < 1e-3, "{a}");
}

/// A clip polygon without area (collinear points) does not count as containing everything:
/// `f32::signum(0.0)` is 1, so the edges of the line still cut the subject away.
#[test]
fn a_degenerate_clip_polygon_contains_nothing() {
    let square = rect(0.0, 0.0, 10.0, 10.0);
    let far = vec![[100.0, 100.0], [200.0, 100.0], [300.0, 100.0]];
    assert!(area(&intersection(&square, &far)) < 1e-3);
    let through = vec![[-5.0, 5.0], [5.0, 5.0], [15.0, 5.0]];
    assert!(area(&intersection(&square, &through)) < 1e-3, "a line through the square");
}

/// A trace with height 0, no dot and a thickness the file cannot use (`nan`) has a band of
/// width 0; it overlaps nothing (it is not drawn either).
#[test]
fn a_flat_trace_without_line_overlaps_nothing() {
    let trace = WallpaperWidget {
        amplitude: 0.0,
        dot_size: 0.0,
        thickness: f32::NAN,
        direction: TraceDirection::Right,
        ..widget(WidgetKind::AudioTrace, [0.5, 0.9])
    };
    let tile = widget(WidgetKind::Gatus, [0.02, 0.05]);
    let through = widget(WidgetKind::Gatus, [0.6, 0.88]);
    let now = Utc::now();
    let ft = footprint(&trace, &FULL_HD, now);
    let (fg, fh) = (footprint(&tile, &FULL_HD, now), footprint(&through, &FULL_HD, now));
    assert!(area(&ft.outline) < 1.0, "the band has no area: {:?}", ft.outline);
    assert!(overlaps(&[(0, &fg), (1, &ft), (2, &fh)]).is_empty());
    // With the thinnest allowed line the band has an area and a tile on its way overlaps it.
    let thin = WallpaperWidget { thickness: 0.5, ..trace };
    let ft = footprint(&thin, &FULL_HD, now);
    let found = overlaps(&[(0, &fg), (1, &ft), (2, &fh)]);
    assert_eq!(found.iter().map(|o| o.pair).collect::<Vec<_>>(), [(1, 2)], "{found:?}");
}

/// Non-finite values in the file never produce non-finite areas (the renderers fall back to the
/// defaults).
#[test]
fn non_finite_settings_give_finite_areas() {
    let now = Utc::now();
    let finite = |f: &Footprint| {
        f.outline.iter().all(|p| p[0].is_finite() && p[1].is_finite()) && f.grip.iter().all(|v| v.is_finite())
    };
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for kind in [WidgetKind::AudioTrace, WidgetKind::Lyrics, WidgetKind::Gatus, WidgetKind::Glances] {
            let w = WallpaperWidget {
                kind,
                position: Some([v, v]),
                amplitude: v,
                dot_size: v,
                font_size: v,
                max_width: v,
                scale: v,
                direction: TraceDirection::Degrees(v),
                ..WallpaperWidget::default()
            };
            let f = footprint(&w, &FULL_HD, now);
            assert!(finite(&f), "{kind:?} {v}: {f:?}");
            assert!(area(&f.outline) > 0.0, "{kind:?} {v}: something stays visible");
        }
    }
}

/// The lyrics block follows `tessera_fx::lyrics::place` for a text exactly as wide as
/// `max_width`: same anchor, alignment and clamping (centred when larger than the monitor).
#[test]
fn lyrics_block_follows_the_renderer_rules() {
    for (align, x, expected) in [
        (TextAlign::Left, 0.9, 1920.0 - 0.6 * 1920.0),
        (TextAlign::Right, 0.9, 0.9 * 1920.0 - 0.6 * 1920.0),
        (TextAlign::Center, 0.0, 0.0),
    ] {
        let w = WallpaperWidget { align, ..widget(WidgetKind::Lyrics, [x, 0.5]) };
        let [bx, ..] = lyrics_block(&w, &FULL_HD);
        assert!((bx - expected).abs() < 1e-2, "{align:?}: {bx} != {expected}");
    }
    // Font size at 200 %: twice as high.
    let w = widget(WidgetKind::Lyrics, [0.5, 0.5]);
    let one = lyrics_block(&w, &FULL_HD)[3];
    let two = lyrics_block(&w, &Monitor { scale: 2.0, ..FULL_HD })[3];
    assert!((two - 2.0 * one).abs() < 1e-3);
}

/// A tile at the right edge with its top left at the position: moving the position does not move
/// the tile until the position is a tile width inside. (Background for P9v21-N1: the drag works
/// on the stored position, not on where the tile is drawn.)
#[test]
fn a_tile_at_the_edge_ignores_small_moves_of_its_position() {
    let now = Utc::now();
    let w = WallpaperWidget { anchor: TileAnchor::TopLeft, ..widget(WidgetKind::Gatus, [1.0, 0.5]) };
    let size = example_tile(&w, 1.0, now).size;
    let at_edge = tile_origin(&w, &FULL_HD, size);
    let moved = WallpaperWidget { position: Some([1.0 - 0.5 * size[0] / 1920.0, 0.5]), ..w.clone() };
    assert_eq!(tile_origin(&moved, &FULL_HD, size), at_edge, "half a tile to the left: still in place");
}

/// Overlaps per monitor: a widget on a named monitor counts on every stand-in, and a pair is
/// named once per monitor.
#[test]
fn overlaps_by_widget_with_named_monitors_on_stand_ins() {
    let now = Utc::now();
    let named =
        WallpaperWidget { monitors: vec![BarMonitor::Name("tv".into())], ..widget(WidgetKind::Gatus, [0.1, 0.1]) };
    let on_one = WallpaperWidget { monitors: vec![BarMonitor::Index(1)], ..widget(WidgetKind::Komodo, [0.1, 0.1]) };
    let widgets = [named, on_one];
    let stand_ins = monitors(&[], &widgets);
    assert_eq!(stand_ins.len(), 2);
    let found = overlaps_by_widget(&widgets, &stand_ins, now);
    assert_eq!(found[0], [(1, 1)], "only on monitor 1, where both are");
    assert_eq!(found[1], [(0, 1)]);
}

/// The load the tab puts on every frame: the list computes the overlaps of all widgets on all
/// monitors, the preview those of one monitor. 32 tiles on three monitors.
#[test]
fn overlaps_of_32_widgets_on_three_monitors_are_cheap() {
    let now = Utc::now();
    let kinds = WidgetKind::TILES;
    let widgets: Vec<WallpaperWidget> =
        (0..32).map(|i| widget(kinds[i % kinds.len()], [0.03 * (i % 8) as f32, 0.2 * (i / 8) as f32])).collect();
    let stand_ins = monitors(&[], &widgets);
    let three = [stand_ins[0].clone(), stand_ins[0].clone(), stand_ins[0].clone()];
    let start = std::time::Instant::now();
    let rounds = 20;
    let mut pairs = 0;
    for _ in 0..rounds {
        pairs = overlaps_by_widget(&widgets, &three, now).iter().map(Vec::len).sum::<usize>();
    }
    let per_frame = start.elapsed() / rounds;
    eprintln!("32 tiles, 3 monitors: {per_frame:?} per frame (debug build), {pairs} overlap entries");
    assert!(pairs > 0);
    // Generous even for a debug build; a release build is about ten times faster.
    assert!(per_frame.as_millis() < 100, "{per_frame:?}");
}

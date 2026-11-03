//! Review phase 12, attempt 1 (`docs/reviews/phase-12-attempt-1.md`), part A: the geometry of
//! `tessera_config::rgb_layout` and `tessera_config::desktop_space` (reviewed commit `cab45d8`).
//!
//! How to run: copy this file temporarily to `crates/config/tests/review_p12a1.rs` and run
//! `cargo test -p tessera-config --test review_p12a1`. It only uses the public API.
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests fail on the reviewed commit and
//! document a finding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines, clippy::cast_precision_loss)]

use std::sync::Arc;

use tessera_config::desktop_space::{DesktopRect, nearest_point};
use tessera_config::fx::{LedLayout, RgbDevice};
use tessera_config::rgb_layout::{
    AutoGeometry, CanvasFrame, Placement, Rect, desktop_positions, positions, sample_positions,
};

/// A small deterministic generator (no extra dependency).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    /// Uniform in `lo..hi`.
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() % 1_000_000) as f32 / 1_000_000.0 * (hi - lo)
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[(self.next() % v.len() as u64) as usize]
    }
}

/// The rotation of `crates/rgb/src/mapping.rs` before commit `867429a` (copied verbatim): the
/// reference for "configurations with canvas coordinates keep working exactly as before".
fn old_rotate(points: &mut [[f32; 2]], center: [f32; 2], degrees: f32, aspect: f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    for p in points {
        let dx = (p[0] - center[0]) * aspect;
        let dy = p[1] - center[1];
        let (rx, ry) = (dx * cos - dy * sin, dx * sin + dy * cos);
        *p = [center[0] + rx / aspect, center[1] + ry];
    }
}

fn old_unit(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

fn old_sane_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.0 { aspect.clamp(0.1, 10.0) } else { 16.0 / 9.0 }
}

const LAYOUTS: [LedLayout; 5] = [LedLayout::Horizontal, LedLayout::Vertical, LedLayout::Ring, LedLayout::Custom, LedLayout::Auto];

/// Canvas coordinates without rotation are computed by the same (moved) functions: bit for bit
/// the old result.
#[test]
fn ok_unrotated_canvas_positions_are_unchanged() {
    // Spot values computed with the code before 867429a (crates/rgb/src/mapping.rs tests).
    let p = Placement::new(Rect::new(0.0, 0.5, 1.0, 0.2), LedLayout::Horizontal, false);
    assert_eq!(positions(&p, 4, &AutoGeometry::Line, 1.0), [[0.125, 0.6], [0.375, 0.6], [0.625, 0.6], [0.875, 0.6]]);
    let p = Placement::new(Rect::new(-0.5, 0.95, 2.0, 0.1), LedLayout::Horizontal, false);
    assert_eq!(positions(&p, 4, &AutoGeometry::Line, 1.0), [[0.0, 1.0], [0.25, 1.0], [0.75, 1.0], [1.0, 1.0]]);
    // Without a frame `sample_positions` is `positions`.
    let mut rng = Lcg(7);
    for _ in 0..2000 {
        let mut p = Placement::new(
            Rect::new(rng.f(-0.5, 1.5), rng.f(-0.5, 1.5), rng.f(0.0, 2.0), rng.f(0.0, 2.0)),
            rng.pick(&LAYOUTS),
            rng.next() % 2 == 0,
        );
        p.leds = Arc::new([[0.1, 0.2], [0.9, 0.5], [0.4, 0.8]]);
        p.rotation = rng.pick(&[0.0, 30.0, -45.0, 90.0, 177.3]);
        let n = (rng.next() % 40) as usize;
        let aspect = rng.f(0.3, 4.0);
        let geometry = AutoGeometry::grid(3, 4);
        let a = positions(&p, n, &geometry, aspect);
        let b = sample_positions(&p, n, &geometry, aspect, None);
        assert_eq!(a, b);
    }
}

/// Rotated devices with canvas coordinates: the new `rotate` (through `rotate_point`) is
/// compared bit for bit with the old one. `rgb_frame.rs` says "everything stays exactly as it was
/// before desktop placement existed".
#[test]
fn bug_rotated_canvas_positions_are_bit_identical_to_the_old_mapping() {
    let mut rng = Lcg(42);
    let (mut cases, mut different, mut max_diff) = (0usize, 0usize, 0.0f32);
    for _ in 0..20_000 {
        // Rectangles inside the canvas, so that the unrotated positions are not clamped and can be
        // read back unchanged from `positions` with rotation 0.
        let w = rng.f(0.01, 0.6);
        let h = rng.f(0.01, 0.6);
        let x = rng.f(0.0, 1.0 - w);
        let y = rng.f(0.0, 1.0 - h);
        let layout = rng.pick(&[LedLayout::Horizontal, LedLayout::Vertical, LedLayout::Ring, LedLayout::Custom]);
        let mut p = Placement::new(Rect::new(x, y, w, h), layout, rng.next() % 2 == 0);
        p.leds = Arc::new([[0.1, 0.2], [0.9, 0.5], [0.4, 0.8], [0.0, 1.0]]);
        let n = 1 + (rng.next() % 30) as usize;
        let aspect = rng.f(0.5, 3.6);
        let degrees = rng.f(-359.0, 359.0);
        let unrotated = positions(&p, n, &AutoGeometry::Line, aspect);
        let mut old = unrotated.clone();
        old_rotate(&mut old, p.rect.center(), degrees, old_sane_aspect(aspect));
        let old: Vec<[f32; 2]> = old.into_iter().map(|q| [old_unit(q[0]), old_unit(q[1])]).collect();
        p.rotation = degrees;
        let new = positions(&p, n, &AutoGeometry::Line, aspect);
        cases += 1;
        if old.iter().zip(&new).any(|(a, b)| a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits()) {
            different += 1;
            for (a, b) in old.iter().zip(&new) {
                max_diff = max_diff.max((a[0] - b[0]).abs()).max((a[1] - b[1]).abs());
            }
        }
    }
    println!("{different} of {cases} rotated placements differ, largest difference {max_diff:e}");
    assert!(max_diff < 1e-5, "the difference is not just rounding: {max_diff}");
    assert_eq!(different, 0, "{different} of {cases} rotated placements differ (largest {max_diff:e})");
}

/// Every LED of a device placed on the desktop lies inside its rectangle turned by `rotation`
/// (also mirrored, for every layout that keeps its LEDs inside the rectangle), so the editor's
/// outline and hit test (`device_layout::contains`) cover all LEDs.
#[test]
fn ok_desktop_leds_stay_inside_the_turned_rectangle() {
    let mut rng = Lcg(3);
    for _ in 0..20_000 {
        let rect = Rect::desktop([rng.f(-8000.0, 8000.0), rng.f(-3000.0, 3000.0)], Some([rng.f(1.0, 3000.0), rng.f(1.0, 900.0)]));
        let layout = rng.pick(&[
            LedLayout::Horizontal,
            LedLayout::Vertical,
            LedLayout::Ring,
            LedLayout::Circle,
            LedLayout::Custom,
            LedLayout::Matrix,
            LedLayout::Point,
            LedLayout::Auto,
        ]);
        let mut p = Placement::new(rect, layout, rng.next() % 2 == 0);
        p.desktop = true;
        p.flip_x = rng.next() % 2 == 0;
        p.flip_y = rng.next() % 2 == 0;
        p.rotation = rng.f(-360.0, 360.0) % 360.0;
        p.columns = (rng.next() % 9) as u32;
        p.leds = Arc::new([[0.0, 0.0], [1.0, 1.0], [0.3, 0.7]]);
        let geometry = rng.pick(&[0u8, 1, 2]);
        let geometry = match geometry {
            0 => AutoGeometry::Line,
            1 => AutoGeometry::grid(6, 22),
            _ => AutoGeometry::points(&[[0.0, 0.0], [19.0, 0.0], [19.0, 6.0], [3.0, 5.5]]),
        };
        let n = 1 + (rng.next() % 140) as usize;
        let legacy = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
        let leds = desktop_positions(&p, n, &geometry, &legacy);
        let c = rect.center();
        let (sin, cos) = p.rotation.to_radians().sin_cos();
        for q in &leds {
            // Back into the frame of the unturned rectangle.
            let (dx, dy) = (q[0] - c[0], q[1] - c[1]);
            let (lx, ly) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            let tol = 1e-3 * (rect.w + rect.h) + 1e-2;
            assert!(
                lx.abs() <= rect.w / 2.0 + tol && ly.abs() <= rect.h / 2.0 + tol,
                "{layout:?} rotation {} flip {}/{}: LED {q:?} outside {rect:?}",
                p.rotation,
                p.flip_x,
                p.flip_y
            );
        }
    }
}

/// `flip_x` and `rotation = 180` of a horizontal strip, and mirroring is undone by mirroring
/// twice; a device turned by 360 degrees is where it was.
#[test]
fn ok_mirroring_and_full_turns() {
    let d: RgbDevice = serde_json::from_value(serde_json::json!({
        "name": "s", "backend": "wled", "position": [-1000, 500], "size": [400, 40], "layout": "horizontal"
    }))
    .unwrap();
    let legacy = DesktopRect::new(0.0, 0.0, 1920.0, 1080.0);
    let base = Placement::from_device(&d);
    let plain = desktop_positions(&base, 5, &AutoGeometry::Line, &legacy);
    let mut flipped = base.clone();
    flipped.flip_x = true;
    let mut reversed = plain.clone();
    reversed.reverse();
    assert_eq!(desktop_positions(&flipped, 5, &AutoGeometry::Line, &legacy), reversed);
    for turn in [360.0, -360.0, 720.0] {
        let mut d2 = d.clone();
        d2.rotation = turn;
        let p = Placement::from_device(&d2);
        let leds = desktop_positions(&p, 5, &AutoGeometry::Line, &legacy);
        for (a, b) in leds.iter().zip(&plain) {
            assert!((a[0] - b[0]).abs() < 1e-2 && (a[1] - b[1]).abs() < 1e-2, "{turn}: {leds:?}");
        }
    }
}

/// A strip below two monitors of the same height that touch: the sampled point runs on without a
/// jump across the border (the span is sampled as a whole). Below two monitors of different
/// heights the sampled height jumps at the border, as "nearest point of the nearest monitor"
/// implies (an LED never samples the empty corner).
#[test]
fn ok_strips_across_two_monitors() {
    let left = DesktopRect::new(-1920.0, 0.0, 1920.0, 1080.0);
    let right = DesktopRect::new(0.0, 0.0, 1920.0, 1080.0);
    let area = DesktopRect::bounding_box([left, right]).unwrap();
    let frame = CanvasFrame { area, legacy: right, visible: vec![left, right] };
    let strip: Vec<[f32; 2]> = (0..64).map(|i| frame.sample_point([-1000.0 + i as f32 * 31.25, 1300.0])).collect();
    for w in strip.windows(2) {
        assert!(w[1][0] > w[0][0] && (w[1][0] - w[0][0]) < 0.009, "{w:?}");
        assert_eq!(w[0][1], 1.0);
    }
    // Different heights: below the left monitor its bottom (y 1080), below the right one its
    // bottom (y 1440): one jump at the border, nothing in between.
    let tall = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
    let area = DesktopRect::bounding_box([left, tall]).unwrap();
    let frame = CanvasFrame { area, legacy: tall, visible: vec![left, tall] };
    let ys: Vec<f32> = (0..64).map(|i| frame.sample_point([-1000.0 + i as f32 * 31.25, 1600.0])[1]).collect();
    let jumps = ys.windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!(jumps, 1, "{ys:?}");
    // A point outside every monitor never lands in the empty corner of the bounding box.
    let corner = nearest_point(&[left, tall], [-100.0, 1300.0]);
    assert!(left.contains(corner) || tall.contains(corner), "{corner:?}");
}

/// Garbage in the frame (as it could come from an answer of `rgb-preview`) never panics and keeps
/// the sampled position on the canvas.
#[test]
fn ok_degenerate_frames_stay_on_the_canvas() {
    let frames = [
        CanvasFrame::default(),
        CanvasFrame { area: DesktopRect::new(0.0, 0.0, f32::INFINITY, 10.0), ..CanvasFrame::default() },
        CanvasFrame {
            area: DesktopRect::new(0.0, 0.0, 100.0, 100.0),
            legacy: DesktopRect::new(0.0, 0.0, 0.0, 0.0),
            visible: vec![DesktopRect::new(f32::NAN, 0.0, 1.0, 1.0), DesktopRect::new(1e30, 1e30, 1e30, 1e30)],
        },
    ];
    let p = Placement::from_device(
        &serde_json::from_value::<RgbDevice>(serde_json::json!({
            "name": "s", "backend": "wled", "position": [5, 5], "size": [10, 10], "layout": "ring"
        }))
        .unwrap(),
    );
    for f in &frames {
        for q in sample_positions(&p, 12, &AutoGeometry::Line, 2.0, Some(f)) {
            assert!((0.0..=1.0).contains(&q[0]) && (0.0..=1.0).contains(&q[1]), "{f:?}: {q:?}");
        }
    }
}

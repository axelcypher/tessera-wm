//! Tests of the follow-up review of phase 5 (`docs/reviews/phase-5-attempt-3.md`), part A: the
//! parallax math of wallpaper scenes (public API of `tessera-config`, with proptest). Part B
//! (QMK, Roccat) lives in `crates/rgb/src/tests/review_p5a3.rs`; the original file is
//! `review-tests/phase-5-attempt-3.rs`.
//!
//! `ok_*` tests check behaviour the review relies on. The `bug_*` test described finding P5v3-N4
//! (the smoothing never settled at the largest valid shift); it passes since the fix and guards
//! it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss, clippy::float_cmp)]

use proptest::prelude::*;
use tessera_config::fx::{Parallax, WallpaperLayer};
use tessera_config::parallax::{self, MAX_SMOOTHING, MAX_STRENGTH, Smoothed};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// Scale 1 and no offset: the layer covers the whole surface at every cursor position, for
    /// every valid strength and depth and any image and surface size (the overscan formula).
    #[test]
    fn ok_layers_at_scale_1_never_uncover_the_surface(
        strength in 0.0f32..=MAX_STRENGTH,
        depth in -2.0f32..=2.0,
        px in -1.0f32..=1.0,
        py in -1.0f32..=1.0,
        iw in 1u32..=8192,
        ih in 1u32..=8192,
        sw in 16u32..=11520,
        sh in 16u32..=4320,
        invert in any::<bool>(),
        x in any::<bool>(),
        y in any::<bool>(),
    ) {
        let p = Parallax { strength, invert, x, y, ..Parallax::default() };
        let layer = WallpaperLayer { depth, ..WallpaperLayer::new("a.png") };
        let size = [sw as f32, sh as f32];
        let r = parallax::layer_rect(&p, &layer, [iw as f32, ih as f32], size, [px, py]);
        let eps = 0.01 + 2e-6 * size[0].max(size[1]) * (1.0 + depth.abs());
        prop_assert!(r[0] <= eps && r[1] <= eps, "left/top edge visible: {r:?} on {size:?}");
        prop_assert!(r[0] + r[2] >= size[0] - eps && r[1] + r[3] >= size[1] - eps, "right/bottom edge visible: {r:?} on {size:?}");
        // The texture transform maps the surface corners onto the layer rectangle.
        let t = parallax::uv_transform(r, size);
        let u0 = t[2];
        let u1 = t[0] + t[2];
        prop_assert!((u0 - (-r[0] / r[2])).abs() < 1e-4 && (u1 - (size[0] - r[0]) / r[2]).abs() < 1e-3, "{t:?} {r:?}");
        prop_assert!(u0 >= -1e-4 && u1 <= 1.0 + 1e-3, "uv outside the image: {u0} {u1}");
    }

    /// The smoothing settles (nothing left to draw) within the expected number of frames for
    /// the shifts of a single monitor up to 4K, at every valid smoothing and frame rate.
    #[test]
    fn ok_smoothing_settles_on_a_single_monitor(
        smoothing in 0.01f32..=MAX_SMOOTHING,
        fps in prop::sample::select(vec![15u32, 20, 30, 60, 144]),
        strength in 0.0f32..=MAX_STRENGTH,
        depth in 0.0f32..=2.0,
        target in -1.0f32..=1.0,
    ) {
        let max = strength * depth * 3840.0;
        let dt = 1.0 / fps as f32;
        let mut s = Smoothed::default();
        // The exact count (f64), with room for f32 rounding.
        let exact = f64::from(smoothing) / f64::from(dt) * (f64::from(max.max(0.05)) / 0.05).ln();
        let bound = (exact * 1.1).ceil() as usize + 10;
        let mut steps = 0;
        while s.step([target, target], dt, smoothing, max) {
            steps += 1;
            prop_assert!(steps <= bound, "not settled after {steps} frames (bound {bound})");
        }
        prop_assert_eq!(s.position, [target, target]);
    }
}

/// The largest valid shift (strength 0.25, depth 2) on a span of three 4K monitors with the
/// longest smoothing: the f32 position stops changing before it counts as settled, so the
/// layers "move" forever (the renderer keeps ticking at the layer rate, the preview repaints).
#[test]
fn bug_smoothing_settles_at_the_largest_valid_shift() {
    let max = MAX_STRENGTH * 2.0 * 11_520.0;
    let mut s = Smoothed::default();
    let mut frames = 0;
    while s.step([1.0, 1.0], 1.0 / 60.0, MAX_SMOOTHING, max) {
        frames += 1;
        assert!(frames < 100_000, "still moving after {frames} frames at {:?}", s.position);
    }
}

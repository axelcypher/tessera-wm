//! The parallax math of wallpaper scenes, shared by the renderer (`tessera-fx`) and the live
//! preview of the settings app, so that both move the layers exactly alike.
//!
//! A *surface* is the area a wallpaper covers (one monitor, or the bounding box of all monitors
//! in span mode), `size` pixels large. The cursor maps to a *position* of -1..1 per axis
//! relative to the surface centre ([`cursor_position`]); the shown position follows it with
//! exponential smoothing ([`smooth`]). A layer at depth 1 then shifts by up to
//! `strength` × the surface size per axis, away from the cursor (towards it with `invert`), and
//! is enlarged by [`overscan`] so that the shift never uncovers its edges.

use crate::fx::{Parallax, WallpaperLayer};

/// Remaining motion below this many pixels counts as settled (nothing left to draw).
pub const SETTLE_PX: f32 = 0.05;
/// A smoothing step that f32 can no longer represent ends the motion when less than this many
/// pixels are left (the last steps of a long smoothing on a wide surface).
pub const STALL_PX: f32 = 1.0;

/// Largest `strength` (a quarter of the surface size).
pub const MAX_STRENGTH: f32 = 0.25;
/// Largest `smoothing` time constant in seconds.
pub const MAX_SMOOTHING: f32 = 5.0;
/// Range of a layer's `depth`.
pub const DEPTH_RANGE: (f32, f32) = (-2.0, 2.0);
/// Range of a layer's `scale`.
pub const SCALE_RANGE: (f32, f32) = (0.1, 10.0);

fn finite_clamp(v: f32, lo: f32, hi: f32, default: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { default }
}

fn strength(p: &Parallax) -> f32 {
    finite_clamp(p.strength, 0.0, MAX_STRENGTH, 0.0)
}

fn depth(layer_depth: f32) -> f32 {
    finite_clamp(layer_depth, DEPTH_RANGE.0, DEPTH_RANGE.1, 1.0)
}

/// The cursor position relative to an area `[x, y, width, height]` (screen pixels): -1..1 per
/// axis from the area's centre, clamped, so a cursor on another monitor holds the layers at
/// their outermost position. An empty area gives the centre.
#[must_use]
pub fn cursor_position(cursor: [f64; 2], area: [f64; 4]) -> [f32; 2] {
    let axis = |c: f64, start: f64, len: f64| {
        if !(len > 0.0 && c.is_finite() && start.is_finite()) {
            return 0.0;
        }
        (((c - start) / len) * 2.0 - 1.0).clamp(-1.0, 1.0) as f32
    };
    [axis(cursor[0], area[0], area[2]), axis(cursor[1], area[1], area[3])]
}

/// One smoothing step of `dt` seconds: `position` approaches `target` exponentially with the
/// time constant `smoothing` (seconds; 0 jumps to the target). Never overshoots.
#[must_use]
pub fn smooth(position: [f32; 2], target: [f32; 2], dt: f32, smoothing: f32) -> [f32; 2] {
    let tau = finite_clamp(smoothing, 0.0, MAX_SMOOTHING, 0.0);
    let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
    if tau <= 0.0 {
        return target;
    }
    let k = 1.0 - (-dt / tau).exp();
    [position[0] + (target[0] - position[0]) * k, position[1] + (target[1] - position[1]) * k]
}

/// The largest shift any of `layers` can have on a surface of `size` pixels, in pixels.
#[must_use]
pub fn max_shift_px(parallax: &Parallax, layers: &[WallpaperLayer], size: [f32; 2]) -> f32 {
    let deepest = layers.iter().map(|l| depth(l.depth).abs()).fold(0.0, f32::max);
    let x = if parallax.x { size[0] } else { 0.0 };
    let y = if parallax.y { size[1] } else { 0.0 };
    strength(parallax) * deepest * x.max(y).max(0.0)
}

/// Whether `position` is so close to `target` that no layer would move by [`SETTLE_PX`] or
/// more (`max_shift_px` from [`max_shift_px`]).
#[must_use]
pub fn settled(position: [f32; 2], target: [f32; 2], max_shift_px: f32) -> bool {
    let d = (position[0] - target[0]).abs().max((position[1] - target[1]).abs());
    d * max_shift_px.max(0.0) < SETTLE_PX
}

/// The shift of a layer at `depth` for the (smoothed) `position`, in pixels.
#[must_use]
pub fn layer_shift(parallax: &Parallax, layer_depth: f32, position: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let sign = if parallax.invert { 1.0 } else { -1.0 };
    let k = sign * strength(parallax) * depth(layer_depth);
    let axis = |enabled: bool, p: f32, len: f32| if enabled { k * p.clamp(-1.0, 1.0) * len } else { 0.0 };
    [axis(parallax.x, position[0], size[0]), axis(parallax.y, position[1], size[1])]
}

/// The enlargement of a layer at `depth` that keeps its edges outside the surface at the
/// largest shift (1 when it does not move).
#[must_use]
pub fn overscan(parallax: &Parallax, layer_depth: f32) -> f32 {
    if !(parallax.x || parallax.y) {
        return 1.0;
    }
    1.0 + 2.0 * strength(parallax) * depth(layer_depth).abs()
}

/// Where a layer is drawn for `position`: `[x, y, width, height]` in surface pixels. With
/// scale 1 the image covers the surface (aspect ratio kept, centred, cropped), enlarged by the
/// [`overscan`]; then it is scaled, offset and shifted.
#[must_use]
pub fn layer_rect(
    parallax: &Parallax,
    layer: &WallpaperLayer,
    image: [f32; 2],
    size: [f32; 2],
    position: [f32; 2],
) -> [f32; 4] {
    let size = [size[0].max(1.0), size[1].max(1.0)];
    let image = if image[0] >= 1.0 && image[1] >= 1.0 { image } else { size };
    let cover = (size[0] / image[0]).max(size[1] / image[1]);
    let scale = finite_clamp(layer.scale, SCALE_RANGE.0, SCALE_RANGE.1, 1.0);
    let k = cover * overscan(parallax, layer.depth) * scale;
    let (w, h) = (image[0] * k, image[1] * k);
    let shift = layer_shift(parallax, layer.depth, position, size);
    let offset = |o: f32| finite_clamp(o, -1.0, 1.0, 0.0);
    let cx = size[0] * (0.5 + offset(layer.offset[0])) + shift[0];
    let cy = size[1] * (0.5 + offset(layer.offset[1])) + shift[1];
    [cx - w / 2.0, cy - h / 2.0, w, h]
}

/// The texture transform of a layer drawn at `rect` on a surface of `size` pixels:
/// `layer_uv = uv * [x, y] + [z, w]`, where `uv` runs 0..1 over the surface.
#[must_use]
pub fn uv_transform(rect: [f32; 4], size: [f32; 2]) -> [f32; 4] {
    let (w, h) = (rect[2].max(1e-3), rect[3].max(1e-3));
    [size[0] / w, size[1] / h, -rect[0] / w, -rect[1] / h]
}

/// A layer's opacity, clamped to 0..1.
#[must_use]
pub fn opacity(layer: &WallpaperLayer) -> f32 {
    finite_clamp(layer.opacity, 0.0, 1.0, 1.0)
}

/// The smoothed parallax position of one surface.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Smoothed {
    /// The shown position (-1..1 per axis).
    pub position: [f32; 2],
    /// Where the cursor is (-1..1 per axis).
    pub target: [f32; 2],
}

impl Smoothed {
    /// Moves towards `target` for `dt` seconds; returns whether the layers still move
    /// afterwards (not [`settled`]). A settled position snaps onto the target, and so does one
    /// that a step no longer changes (f32 resolution) while less than [`STALL_PX`] is left.
    pub fn step(&mut self, target: [f32; 2], dt: f32, smoothing: f32, max_shift_px: f32) -> bool {
        self.target = target;
        let before = self.position;
        self.position = smooth(before, target, dt, smoothing);
        let left = (self.position[0] - target[0]).abs().max((self.position[1] - target[1]).abs());
        let stalled = self.position == before && dt > 0.0 && left * max_shift_px.max(0.0) < STALL_PX;
        if stalled || settled(self.position, target, max_shift_px) {
            self.position = target;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(depth: f32) -> WallpaperLayer {
        WallpaperLayer { depth, ..WallpaperLayer::new("a.png") }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn cursor_positions_are_relative_to_the_area_and_clamped() {
        let area = [1920.0, 0.0, 1920.0, 1080.0];
        assert_eq!(cursor_position([2880.0, 540.0], area), [0.0, 0.0], "centre");
        assert_eq!(cursor_position([1920.0, 0.0], area), [-1.0, -1.0], "top left");
        assert_eq!(cursor_position([3840.0, 1080.0], area), [1.0, 1.0], "bottom right");
        assert_eq!(cursor_position([0.0, 2000.0], area), [-1.0, 1.0], "another monitor: clamped");
        assert_eq!(cursor_position([5.0, 5.0], [0.0, 0.0, 0.0, 0.0]), [0.0, 0.0], "empty area");
        assert_eq!(cursor_position([f64::NAN, 0.0], area), [0.0, -1.0]);
    }

    #[test]
    fn smoothing_converges_without_overshooting() {
        let mut p = [0.0, 0.0];
        let mut last = 0.0;
        for _ in 0..300 {
            p = smooth(p, [1.0, -0.5], 1.0 / 60.0, 0.3);
            assert!(p[0] >= last && p[0] <= 1.0, "monotonic, no overshoot");
            last = p[0];
        }
        assert!(close(p[0], 1.0) && close(p[1], -0.5), "{p:?}");
        // One time constant covers about 63 % of the way, independent of the frame rate.
        let at_30 = (0..30).fold([0.0, 0.0], |p, _| smooth(p, [1.0, 0.0], 0.01, 0.3));
        let at_10 = (0..10).fold([0.0, 0.0], |p, _| smooth(p, [1.0, 0.0], 0.03, 0.3));
        assert!(close(at_30[0], 1.0 - (-1.0f32).exp()) && close(at_10[0], at_30[0]), "{at_30:?} {at_10:?}");
        assert_eq!(smooth([0.0, 0.0], [1.0, 1.0], 0.01, 0.0), [1.0, 1.0], "no smoothing jumps");
        assert_eq!(smooth([0.2, 0.2], [1.0, 1.0], -1.0, 0.3), [0.2, 0.2], "negative time does nothing");
        assert_eq!(smooth([0.2, 0.2], [1.0, 1.0], 10.0, f32::NAN), [1.0, 1.0]);
    }

    #[test]
    fn smoothed_positions_settle() {
        let size = [1920.0, 1080.0];
        let p = Parallax::default();
        let max = max_shift_px(&p, &[layer(1.0)], size);
        assert!(close(max, 0.03 * 1920.0));
        let mut s = Smoothed::default();
        let mut frames = 0;
        while s.step([1.0, 1.0], 1.0 / 30.0, p.smoothing, max) {
            frames += 1;
            assert!(frames < 1000, "never settles");
        }
        assert_eq!(s.position, [1.0, 1.0], "snaps onto the target");
        assert!((40..120).contains(&frames), "{frames} frames to settle");
        assert!(!s.step([1.0, 1.0], 1.0 / 30.0, p.smoothing, max), "stays settled");
        assert!(s.step([0.9, 1.0], 1.0 / 30.0, p.smoothing, max), "a new target moves again");
        // Nothing can move: settled at once.
        let mut still = Smoothed::default();
        assert!(!still.step([1.0, 1.0], 0.0, 0.3, 0.0));
        assert!(settled([0.0, 0.0], [0.001, 0.0], 40.0) && !settled([0.0, 0.0], [0.01, 0.0], 40.0));
    }

    #[test]
    fn the_longest_smoothing_settles_on_the_widest_surfaces() {
        // f32 cannot represent the last steps: they end the motion once less than a pixel is
        // left (P5v3-N4).
        for (width, fps) in [(11_520.0, 60.0), (30_720.0, 240.0), (3840.0, 15.0)] {
            let max = MAX_STRENGTH * DEPTH_RANGE.1 * width;
            for target in [[1.0, 1.0], [-1.0, 0.5], [0.3, -1.0]] {
                let mut s = Smoothed::default();
                let mut frames = 0;
                while s.step(target, 1.0 / fps, MAX_SMOOTHING, max) {
                    frames += 1;
                    assert!(frames < 20_000, "still moving at {:?} ({width} px, {fps} fps)", s.position);
                }
                assert_eq!(s.position, target);
            }
        }
        // A step without time never jumps, however close the target is.
        let mut s = Smoothed { position: [0.999, 0.0], target: [1.0, 0.0] };
        assert!(s.step([1.0, 0.0], 0.0, MAX_SMOOTHING, 5760.0));
        assert_eq!(s.position, [0.999, 0.0]);
    }

    #[test]
    fn shifts_are_bounded_inverted_and_per_axis() {
        let size = [1920.0, 1080.0];
        let mut p = Parallax { strength: 0.05, ..Parallax::default() };
        let s = layer_shift(&p, 1.0, [1.0, -1.0], size);
        assert!(close(s[0], -96.0) && close(s[1], 54.0), "away from the cursor: {s:?}");
        p.invert = true;
        let s = layer_shift(&p, 1.0, [1.0, -1.0], size);
        assert!(close(s[0], 96.0) && close(s[1], -54.0), "towards the cursor: {s:?}");
        assert!(close(layer_shift(&p, -0.5, [1.0, 0.0], size)[0], -48.0), "negative depth: other way");
        assert_eq!(layer_shift(&p, 0.0, [1.0, 1.0], size), [0.0, 0.0], "depth 0 stays");
        p.y = false;
        assert_eq!(layer_shift(&p, 1.0, [0.0, 1.0], size), [0.0, 0.0], "y disabled");
        // Out of range values are clamped.
        let wild = Parallax { strength: 9.0, ..Parallax::default() };
        let s = layer_shift(&wild, 7.0, [3.0, 0.0], size);
        assert!(close(s[0], -MAX_STRENGTH * DEPTH_RANGE.1 * 1920.0), "{s:?}");
        let off = Parallax { x: false, y: false, ..Parallax::default() };
        assert_eq!(overscan(&off, 1.0), 1.0);
        assert_eq!(max_shift_px(&off, &[layer(1.0)], size), 0.0);
    }

    /// With scale 1 and no offset a layer covers the surface at every possible position, for
    /// any image aspect ratio and depth (the overscan works).
    #[test]
    fn overscan_never_uncovers_an_edge() {
        let positions = [[-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [0.3, -0.7], [0.0, 0.0]];
        for size in [[1920.0, 1080.0], [1080.0, 1920.0], [5760.0, 1080.0]] {
            for image in [[3840.0, 2160.0], [1000.0, 1000.0], [800.0, 3000.0]] {
                for d in [1.0, 2.0, -1.5, 0.0] {
                    for invert in [false, true] {
                        let p = Parallax { strength: 0.1, invert, ..Parallax::default() };
                        for pos in positions {
                            let r = layer_rect(&p, &layer(d), image, size, pos);
                            assert!(r[0] <= 1e-3 && r[1] <= 1e-3, "{size:?} {image:?} {d} {pos:?}: {r:?}");
                            assert!(r[0] + r[2] >= size[0] - 1e-3 && r[1] + r[3] >= size[1] - 1e-3, "{r:?}");
                            // The texture coordinates of the surface corners stay inside the image.
                            let t = uv_transform(r, size);
                            for uv in [[0.0, 0.0], [1.0, 1.0]] {
                                let l = [uv[0] * t[0] + t[2], uv[1] * t[1] + t[3]];
                                assert!((-1e-4..=1.0001).contains(&l[0]) && (-1e-4..=1.0001).contains(&l[1]));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn rects_follow_scale_and_offset() {
        let p = Parallax { strength: 0.0, ..Parallax::default() };
        let size = [1920.0, 1080.0];
        let full = layer_rect(&p, &layer(1.0), [1920.0, 1080.0], size, [1.0, 1.0]);
        assert_eq!(full, [0.0, 0.0, 1920.0, 1080.0], "no parallax: exactly the surface");
        assert_eq!(uv_transform(full, size), [1.0, 1.0, 0.0, 0.0]);
        let small = WallpaperLayer { scale: 0.5, offset: [0.25, 0.0], ..layer(1.0) };
        let r = layer_rect(&p, &small, [1920.0, 1080.0], size, [0.0, 0.0]);
        assert_eq!(r, [960.0, 270.0, 960.0, 540.0], "half size, a quarter screen to the right");
        let t = uv_transform(r, size);
        // The surface pixel (1440, 540) is the centre of the image.
        let l = [0.75 * t[0] + t[2], 0.5 * t[1] + t[3]];
        assert!(close(l[0], 0.5) && close(l[1], 0.5), "{l:?}");
        // An unknown image size counts as the surface size.
        assert_eq!(layer_rect(&p, &layer(1.0), [0.0, 0.0], size, [0.0, 0.0]), full);
        assert_eq!(opacity(&WallpaperLayer { opacity: 3.0, ..layer(1.0) }), 1.0);
    }
}

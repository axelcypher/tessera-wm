//! Where each LED sits on the canvas.
//!
//! Every device occupies a rectangle on the normalized canvas and its LEDs are distributed
//! inside it according to the configured [`LedLayout`]. Positions are LED *centres*: `n` LEDs
//! on a line of length `l` sit at `(i + 0.5) / n * l`. A `rotation` turns the positions around
//! the centre of the rectangle on the physical canvas (`circle` instead moves its first LED
//! along the ellipse). Positions are computed only when the layout or the LED count changes;
//! rendering reuses them.

use std::sync::Arc;

use tessera_config::fx::{LedLayout, RgbDevice};

use crate::color::unit;

/// Canvas aspect ratio (width / height) assumed until the caller sets the real one. Only the
/// `ring` layout depends on it: LEDs are spread evenly along the *physical* perimeter, so a
/// 16:9 monitor gets more LEDs on its top edge than on its sides.
pub(crate) const DEFAULT_ASPECT: f32 = 16.0 / 9.0;

/// Matrix cell without an LED (OpenRGB uses `0xFFFFFFFF`).
pub(crate) const NO_LED: u32 = u32::MAX;

/// A rectangle on the normalized canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// Creates a rectangle, replacing non-finite values by the configuration defaults and
    /// negative sizes by zero.
    pub(crate) fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
        Self { x: finite(x, 0.0), y: finite(y, 0.0), w: finite(w, 1.0).max(0.0), h: finite(h, 0.1).max(0.0) }
    }

    fn center(&self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }
}

/// Where and how a device is placed on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placement {
    pub rect: Rect,
    pub layout: LedLayout,
    pub reverse: bool,
    /// Clockwise rotation in degrees.
    pub rotation: f32,
    /// `layout = "custom"`: LED positions relative to the rectangle.
    pub leds: Arc<[[f32; 2]]>,
}

impl Placement {
    /// A placement without rotation or custom positions.
    pub(crate) fn new(rect: Rect, layout: LedLayout, reverse: bool) -> Self {
        Self { rect, layout, reverse, rotation: 0.0, leds: Arc::new([]) }
    }

    pub(crate) fn from_device(d: &RgbDevice) -> Self {
        let rotation = if d.rotation.is_finite() { d.rotation % 360.0 } else { 0.0 };
        Self {
            rect: Rect::new(d.x, d.y, d.width, d.height),
            layout: d.layout,
            reverse: d.reverse,
            rotation,
            leds: d.leds.iter().map(|&[x, y]| [finite_or(x, 0.5), finite_or(y, 0.5)]).collect(),
        }
    }
}

fn finite_or(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

/// A rectangular LED map (OpenRGB matrix zone, Razer grid).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Matrix {
    width: usize,
    height: usize,
    /// Row-major cells holding zone-relative LED indices or [`NO_LED`].
    map: Vec<u32>,
}

impl Matrix {
    /// Returns `None` for empty or inconsistent maps.
    pub(crate) fn new(width: usize, height: usize, map: Vec<u32>) -> Option<Self> {
        (width > 0 && height > 0 && width.checked_mul(height) == Some(map.len())).then_some(Self { width, height, map })
    }

    /// A full grid whose LEDs are numbered row by row.
    pub(crate) fn grid(rows: usize, cols: usize) -> Option<Self> {
        let cells = u32::try_from(rows.checked_mul(cols)?).ok()?;
        Self::new(cols, rows, (0..cells).collect())
    }
}

/// One zone of a device, in LED order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ZoneGeometry {
    pub leds: usize,
    pub matrix: Option<Matrix>,
}

/// The geometry a device reports for itself, used by [`LedLayout::Auto`].
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum AutoGeometry {
    /// No geometry: the LEDs form a horizontal line.
    #[default]
    Line,
    /// The zones of the device in LED order. If at least one has a matrix, every non-empty zone
    /// gets its own horizontal band (top to bottom, matrix zones as tall as their row count,
    /// other zones one row) and matrix LEDs sit at their cell centres. Otherwise this is a line.
    Zones(Vec<ZoneGeometry>),
    /// Free positions in LED order (Nanoleaf panel centres), normalized to their bounding box
    /// (`0..=1` in both axes; `aspect` = width / height of the box in physical units). They are
    /// fitted into the device rectangle without distortion, centred.
    Points {
        /// Normalized positions.
        points: Vec<[f32; 2]>,
        /// Width / height of the bounding box (1 for a single point).
        aspect: f32,
    },
}

impl AutoGeometry {
    /// Normalizes raw positions (any unit, y down) into [`Self::Points`].
    pub(crate) fn points(raw: &[[f32; 2]]) -> Self {
        let finite: Vec<[f32; 2]> = raw.iter().map(|&[x, y]| [finite_or(x, 0.0), finite_or(y, 0.0)]).collect();
        let (mut min, mut max) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for p in &finite {
            for a in 0..2 {
                min[a] = min[a].min(p[a]);
                max[a] = max[a].max(p[a]);
            }
        }
        let size = [max[0] - min[0], max[1] - min[1]];
        let norm = |v: f32, a: usize| if size[a] > 0.0 { (v - min[a]) / size[a] } else { 0.5 };
        let aspect = match (size[0] > 0.0, size[1] > 0.0) {
            (true, true) => size[0] / size[1],
            (true, false) => f32::INFINITY,
            (false, true) => 0.0,
            (false, false) => 1.0,
        };
        Self::Points { points: finite.iter().map(|p| [norm(p[0], 0), norm(p[1], 1)]).collect(), aspect }
    }
}

impl AutoGeometry {
    /// A single full grid (`rows × cols`, row-major).
    pub(crate) fn grid(rows: usize, cols: usize) -> Self {
        Self::Zones(vec![ZoneGeometry { leds: rows * cols, matrix: Matrix::grid(rows, cols) }])
    }

    fn has_matrix(&self) -> bool {
        matches!(self, Self::Zones(z) if z.iter().any(|z| z.leds > 0 && z.matrix.is_some()))
    }
}

/// Computes the canvas position of each of `count` LEDs. The result is clamped to the canvas
/// (`0.0..=1.0`), so devices that stick out of it sample its edge.
pub(crate) fn positions(placement: &Placement, count: usize, auto: &AutoGeometry, aspect: f32) -> Vec<[f32; 2]> {
    let r = placement.rect;
    let aspect = sane_aspect(aspect);
    let mut out = match placement.layout {
        LedLayout::Horizontal => horizontal(r, count),
        LedLayout::Vertical => vertical(r, count),
        LedLayout::Ring => ring(r, count, aspect),
        LedLayout::Circle => circle(r, count, placement.rotation),
        LedLayout::Custom => custom(r, count, &placement.leds),
        LedLayout::Auto => match auto {
            AutoGeometry::Zones(zones) if auto.has_matrix() => banded(r, count, zones),
            AutoGeometry::Points { points, aspect: box_aspect } => fitted(r, count, points, *box_aspect, aspect),
            _ => horizontal(r, count),
        },
    };
    if placement.reverse {
        out.reverse();
    }
    // A circle's rotation moves its first LED along the ellipse (handled above).
    if placement.layout != LedLayout::Circle && placement.rotation != 0.0 {
        rotate(&mut out, r.center(), placement.rotation, aspect);
    }
    for p in &mut out {
        *p = [unit(p[0]), unit(p[1])];
    }
    out
}

fn sane_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.0 { aspect.clamp(0.1, 10.0) } else { DEFAULT_ASPECT }
}

/// Rotates positions clockwise by `degrees` around `center`, in physical canvas units (the
/// canvas is `aspect` times as wide as it is high).
fn rotate(points: &mut [[f32; 2]], center: [f32; 2], degrees: f32, aspect: f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    for p in points {
        let dx = (p[0] - center[0]) * aspect;
        let dy = p[1] - center[1];
        // Clockwise on screen (y points down).
        let (rx, ry) = (dx * cos - dy * sin, dx * sin + dy * cos);
        *p = [center[0] + rx / aspect, center[1] + ry];
    }
}

/// On the ellipse inscribed in the rectangle, clockwise; LED 0 at the top (12 o'clock), moved
/// clockwise by `degrees`.
fn circle(r: Rect, n: usize, degrees: f32) -> Vec<[f32; 2]> {
    let [cx, cy] = r.center();
    (0..n)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / n as f32 + degrees.to_radians();
            [cx + r.w / 2.0 * angle.sin(), cy - r.h / 2.0 * angle.cos()]
        })
        .collect()
}

/// The configured positions (relative to the rectangle); LEDs beyond the list sample the centre.
fn custom(r: Rect, n: usize, leds: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let center = r.center();
    (0..n).map(|i| leds.get(i).map_or(center, |&[x, y]| [r.x + x * r.w, r.y + y * r.h])).collect()
}

/// Free positions fitted into the rectangle without distortion; see [`AutoGeometry::Points`].
fn fitted(r: Rect, n: usize, points: &[[f32; 2]], box_aspect: f32, aspect: f32) -> Vec<[f32; 2]> {
    // Work in physical units: the rectangle is `r.w * aspect` wide and `r.h` high.
    let (rw, rh) = (r.w * aspect, r.h);
    let (w, h) = if rh <= 0.0 || box_aspect >= rw / rh { (rw, rw / box_aspect) } else { (rh * box_aspect, rh) };
    let (w, h) = (if w.is_finite() { w } else { 0.0 }, if h.is_finite() { h } else { 0.0 });
    let [cx, cy] = r.center();
    let center = [cx, cy];
    (0..n)
        .map(|i| points.get(i).map_or(center, |&[px, py]| [cx + (px - 0.5) * w / aspect, cy + (py - 0.5) * h]))
        .collect()
}

/// Centre of LED `i` of `n` on a line of length `len`.
fn along(i: usize, n: usize, len: f32) -> f32 {
    (i as f32 + 0.5) / n as f32 * len
}

fn horizontal(r: Rect, n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|i| [r.x + along(i, n, r.w), r.y + r.h / 2.0]).collect()
}

fn vertical(r: Rect, n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|i| [r.x + r.w / 2.0, r.y + along(i, n, r.h)]).collect()
}

/// Clockwise around the rectangle edge, starting at the top-left corner, evenly spaced along
/// the physical perimeter.
fn ring(r: Rect, n: usize, aspect: f32) -> Vec<[f32; 2]> {
    let aspect = if aspect.is_finite() && aspect > 0.0 { aspect.clamp(0.1, 10.0) } else { DEFAULT_ASPECT };
    // Edge lengths in canvas-height units.
    let top = r.w * aspect;
    let side = r.h;
    let perimeter = 2.0 * (top + side);
    if perimeter <= 0.0 {
        return vec![[r.x, r.y]; n];
    }
    (0..n)
        .map(|i| {
            let d = along(i, n, perimeter);
            if d < top {
                [r.x + d / aspect, r.y]
            } else if d < top + side {
                [r.x + r.w, r.y + (d - top)]
            } else if d < 2.0 * top + side {
                [r.x + r.w - (d - top - side) / aspect, r.y + r.h]
            } else {
                [r.x, r.y + r.h - (d - 2.0 * top - side)]
            }
        })
        .collect()
}

/// Zones stacked as horizontal bands; see [`AutoGeometry::Zones`].
fn banded(r: Rect, n: usize, zones: &[ZoneGeometry]) -> Vec<[f32; 2]> {
    let weight = |z: &ZoneGeometry| z.matrix.as_ref().map_or(1, |m| m.height) as f32;
    let total: f32 = zones.iter().filter(|z| z.leds > 0).map(weight).sum();
    let mut out = vec![[f32::NAN; 2]; n];
    let mut end = 0usize;
    let mut y = r.y;
    for zone in zones {
        let start = end;
        end = end.saturating_add(zone.leds);
        if zone.leds == 0 {
            continue;
        }
        let band = Rect { x: r.x, y, w: r.w, h: r.h * weight(zone) / total };
        y += band.h;
        // The zone's LEDs that exist on the device (defensive against inconsistent counts).
        let leds = start.min(n)..end.min(n);
        match &zone.matrix {
            Some(m) => {
                for (cell, &index) in m.map.iter().enumerate() {
                    if index == NO_LED {
                        continue;
                    }
                    let index = index as usize;
                    if index >= zone.leds || start + index >= leds.end {
                        continue; // an index outside the zone
                    }
                    let p = &mut out[start + index];
                    if p[0].is_nan() {
                        let (row, col) = (cell / m.width, cell % m.width);
                        *p = [band.x + along(col, m.width, band.w), band.y + along(row, m.height, band.h)];
                    }
                }
            }
            None => {
                let k = leds.len();
                for (j, p) in out[leds].iter_mut().enumerate() {
                    *p = [band.x + along(j, k, band.w), band.y + band.h / 2.0];
                }
            }
        }
    }
    // LEDs missing from their matrix (or not covered by any zone) sample the centre.
    let center = r.center();
    for p in &mut out {
        if p[0].is_nan() {
            *p = center;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: f32, y: f32, w: f32, h: f32, layout: LedLayout, reverse: bool) -> Placement {
        Placement::new(Rect::new(x, y, w, h), layout, reverse)
    }

    #[test]
    fn circle_runs_clockwise_from_the_top_and_rotation_moves_the_start() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Circle, false);
        let top_right_bottom_left = [[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]];
        assert_close(&positions(&p, 4, &AutoGeometry::Line, 1.0), &top_right_bottom_left);
        // The canvas aspect does not distort the inscribed ellipse of the rectangle.
        assert_close(&positions(&p, 4, &AutoGeometry::Line, 2.0), &top_right_bottom_left);
        let mut rotated = p.clone();
        rotated.rotation = 90.0;
        assert_close(
            &positions(&rotated, 4, &AutoGeometry::Line, 1.0),
            &[[1.0, 0.5], [0.5, 1.0], [0.0, 0.5], [0.5, 0.0]],
        );
        // A fan in the corner of the canvas: a quarter of the way the LEDs sit at the right.
        let fan = place(0.6, 0.0, 0.2, 0.4, LedLayout::Circle, false);
        let pos = positions(&fan, 12, &AutoGeometry::Line, 1.0);
        assert_close(&pos[..1], &[[0.7, 0.0]]);
        assert_close(&pos[3..4], &[[0.8, 0.2]]);
    }

    #[test]
    fn custom_positions_are_relative_to_the_rectangle() {
        let mut p = place(0.5, 0.0, 0.5, 0.5, LedLayout::Custom, false);
        p.leds = Arc::new([[0.0, 0.0], [1.0, 1.0]]);
        // The third LED has no position and samples the centre.
        assert_close(&positions(&p, 3, &AutoGeometry::Line, 1.0), &[[0.5, 0.0], [1.0, 0.5], [0.75, 0.25]]);
        assert_close(&positions(&p, 1, &AutoGeometry::Line, 1.0), &[[0.5, 0.0]]);
        p.reverse = true;
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[1.0, 0.5], [0.5, 0.0]]);
    }

    #[test]
    fn rotation_turns_positions_on_the_physical_canvas() {
        let mut p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Horizontal, false);
        p.rotation = 90.0;
        // A horizontal strip turned clockwise by 90 degrees runs from top to bottom.
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.5, 0.25], [0.5, 0.75]]);
        // On a 2:1 canvas physical distances are kept: the LEDs are half a canvas height (a
        // quarter canvas width) from the centre, so turned upright they reach the edges.
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 2.0), &[[0.5, 0.0], [0.5, 1.0]]);
        let mut small = place(0.4, 0.4, 0.2, 0.2, LedLayout::Horizontal, false);
        small.rotation = 90.0;
        assert_close(&positions(&small, 2, &AutoGeometry::Line, 2.0), &[[0.5, 0.4], [0.5, 0.6]]);
        // 180 degrees reverses the direction.
        p.rotation = 180.0;
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.75, 0.5], [0.25, 0.5]]);
        // Rotation from the configuration is taken modulo 360; garbage is ignored.
        let mut d: RgbDevice =
            serde_json::from_value(serde_json::json!({ "name": "d", "backend": "wled", "rotation": 450.0 })).unwrap();
        assert_eq!(Placement::from_device(&d).rotation, 90.0);
        d.rotation = f32::NAN;
        d.leds = vec![[f32::NAN, 0.25]];
        let p = Placement::from_device(&d);
        assert_eq!((p.rotation, &p.leds[..]), (0.0, &[[0.5, 0.25]][..]));
    }

    #[test]
    fn free_points_are_fitted_without_distortion() {
        // Three panels in a row (x 0..200), one panel lower: a box twice as wide as high.
        let geometry = AutoGeometry::points(&[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [100.0, 100.0]]);
        let AutoGeometry::Points { points, aspect } = &geometry else { panic!("{geometry:?}") };
        assert_eq!(*aspect, 2.0);
        assert_close(points, &[[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [0.5, 1.0]]);
        // A square rectangle on a square canvas: full width, half height, centred.
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        assert_close(
            &positions(&p, 5, &geometry, 1.0),
            &[[0.0, 0.25], [0.5, 0.25], [1.0, 0.25], [0.5, 0.75], [0.5, 0.5]],
        );
        // The same rectangle on a 4:1 canvas is physically 4 wide and 1 high: full height.
        assert_close(&positions(&p, 4, &geometry, 4.0), &[[0.25, 0.0], [0.5, 0.0], [0.75, 0.0], [0.5, 1.0]]);
        // Degenerate layouts: a single point sits in the centre, a line spreads over the width.
        assert_close(&positions(&p, 1, &AutoGeometry::points(&[[7.0, 7.0]]), 1.0), &[[0.5, 0.5]]);
        let line = AutoGeometry::points(&[[0.0, 5.0], [10.0, 5.0]]);
        assert_close(&positions(&p, 2, &line, 1.0), &[[0.0, 0.5], [1.0, 0.5]]);
    }

    fn assert_close(actual: &[[f32; 2]], expected: &[[f32; 2]]) {
        assert_eq!(actual.len(), expected.len(), "{actual:?}");
        for (a, e) in actual.iter().zip(expected) {
            assert!((a[0] - e[0]).abs() < 1e-5 && (a[1] - e[1]).abs() < 1e-5, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn horizontal_and_vertical_use_led_centres() {
        let p = place(0.0, 0.5, 1.0, 0.2, LedLayout::Horizontal, false);
        assert_close(
            &positions(&p, 4, &AutoGeometry::Line, 1.0),
            &[[0.125, 0.6], [0.375, 0.6], [0.625, 0.6], [0.875, 0.6]],
        );
        let p = place(0.2, 0.0, 0.4, 1.0, LedLayout::Vertical, false);
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.4, 0.25], [0.4, 0.75]]);
        // A single LED sits in the middle; zero LEDs give no positions.
        assert_close(&positions(&p, 1, &AutoGeometry::Line, 1.0), &[[0.4, 0.5]]);
        assert!(positions(&p, 0, &AutoGeometry::Line, 1.0).is_empty());
    }

    #[test]
    fn reverse_inverts_the_order() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Horizontal, true);
        assert_close(
            &positions(&p, 4, &AutoGeometry::Line, 1.0),
            &[[0.875, 0.5], [0.625, 0.5], [0.375, 0.5], [0.125, 0.5]],
        );
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, true);
        let forward = positions(&place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false), 8, &AutoGeometry::Line, 1.0);
        let mut backward = positions(&p, 8, &AutoGeometry::Line, 1.0);
        backward.reverse();
        assert_close(&backward, &forward);
    }

    #[test]
    fn ring_runs_clockwise_from_the_top_left_corner() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false);
        assert_close(
            &positions(&p, 8, &AutoGeometry::Line, 1.0),
            &[
                [0.25, 0.0], // top, left to right
                [0.75, 0.0],
                [1.0, 0.25], // right, top to bottom
                [1.0, 0.75],
                [0.75, 1.0], // bottom, right to left
                [0.25, 1.0],
                [0.0, 0.75], // left, bottom to top
                [0.0, 0.25],
            ],
        );
    }

    #[test]
    fn ring_spreads_leds_along_the_physical_perimeter() {
        // A 16:9 monitor backlight with 50 LEDs: 16 + 9 + 16 + 9.
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false);
        let pos = positions(&p, 50, &AutoGeometry::Line, 16.0 / 9.0);
        let count = |f: &dyn Fn(&[f32; 2]) -> bool| pos.iter().filter(|p| f(p)).count();
        assert_eq!(count(&|p| p[1] == 0.0), 16);
        assert_eq!(count(&|p| p[0] == 1.0), 9);
        assert_eq!(count(&|p| p[1] == 1.0), 16);
        assert_eq!(count(&|p| p[0] == 0.0), 9);
        // Neighbouring LEDs are equally far apart in physical units (except around corners).
        let dx = (pos[1][0] - pos[0][0]) * 16.0 / 9.0;
        let dy = pos[17][1] - pos[16][1];
        assert!((dx - dy).abs() < 1e-4, "{dx} vs {dy}");
        // An invalid aspect falls back to 16:9.
        assert_close(&positions(&p, 50, &AutoGeometry::Line, f32::NAN), &pos);
    }

    #[test]
    fn auto_without_a_matrix_is_a_horizontal_line() {
        let p = place(0.0, 0.0, 1.0, 0.5, LedLayout::Auto, false);
        let line = positions(&place(0.0, 0.0, 1.0, 0.5, LedLayout::Horizontal, false), 3, &AutoGeometry::Line, 1.0);
        assert_close(&positions(&p, 3, &AutoGeometry::Line, 1.0), &line);
        let zones =
            AutoGeometry::Zones(vec![ZoneGeometry { leds: 1, matrix: None }, ZoneGeometry { leds: 2, matrix: None }]);
        assert_close(&positions(&p, 3, &zones, 1.0), &line);
    }

    #[test]
    fn auto_lays_out_matrix_zones_in_bands() {
        // Zone 0: 2 rows x 3 columns, 5 LEDs with a gap at row 1 col 1 and a stray index.
        // Zone 1: a linear zone with 2 LEDs.
        let map = vec![0, 1, 2, 3, NO_LED, 4];
        let zones = AutoGeometry::Zones(vec![
            ZoneGeometry { leds: 5, matrix: Matrix::new(3, 2, map) },
            ZoneGeometry { leds: 0, matrix: None },
            ZoneGeometry { leds: 2, matrix: None },
        ]);
        let p = place(0.0, 0.0, 1.0, 0.3, LedLayout::Auto, false);
        // Bands: the matrix gets 2/3 of the height (0.0..0.2), the line 1/3 (0.2..0.3).
        let third = 1.0 / 3.0;
        assert_close(
            &positions(&p, 7, &zones, 1.0),
            &[
                [third / 2.0, 0.05],
                [0.5, 0.05],
                [1.0 - third / 2.0, 0.05],
                [third / 2.0, 0.15],
                [1.0 - third / 2.0, 0.15],
                [0.25, 0.25],
                [0.75, 0.25],
            ],
        );
    }

    #[test]
    fn auto_matrix_leds_missing_from_the_map_sample_the_centre() {
        let zones = AutoGeometry::Zones(vec![ZoneGeometry { leds: 3, matrix: Matrix::new(2, 1, vec![1, 99]) }]);
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        assert_close(&positions(&p, 3, &zones, 1.0), &[[0.5, 0.5], [0.25, 0.5], [0.5, 0.5]]);
        // An explicit layout ignores the device geometry.
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Vertical, false);
        assert_close(&positions(&p, 3, &zones, 1.0), &[[0.5, 1.0 / 6.0], [0.5, 0.5], [0.5, 5.0 / 6.0]]);
    }

    #[test]
    fn grid_is_row_major() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        let pos = positions(&p, 6, &AutoGeometry::grid(2, 3), 1.0);
        assert_close(&pos[..4], &[[1.0 / 6.0, 0.25], [0.5, 0.25], [5.0 / 6.0, 0.25], [1.0 / 6.0, 0.75]]);
        assert!(Matrix::new(0, 3, vec![]).is_none());
        assert!(Matrix::new(2, 2, vec![0; 3]).is_none());
    }

    #[test]
    fn positions_are_clamped_and_rects_sanitized() {
        let p = place(-0.5, 0.95, 2.0, 0.1, LedLayout::Horizontal, false);
        let pos = positions(&p, 4, &AutoGeometry::Line, 1.0);
        assert_close(&pos, &[[0.0, 1.0], [0.25, 1.0], [0.75, 1.0], [1.0, 1.0]]);
        let r = Rect::new(f32::NAN, f32::INFINITY, -1.0, f32::NAN);
        assert_eq!(r, Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.1 });
        // A degenerate ring collapses to a point instead of dividing by zero.
        let p = Placement::new(Rect::new(0.3, 0.3, 0.0, 0.0), LedLayout::Ring, false);
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.3, 0.3], [0.3, 0.3]]);
    }
}

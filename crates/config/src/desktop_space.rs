//! Virtual desktop coordinates: the one coordinate system shared by everything that is placed
//! across monitors (the RGB device layout, and the wallpaper canvas over all monitors).
//!
//! # The space
//!
//! Windows puts every monitor into one space, the *virtual screen*:
//!
//! * **Physical pixels**, the space of a per-monitor-v2 DPI aware process (every Tessera process
//!   is one). It is the space of [`tessera_core::Rect`], [`tessera_core::Point`] and
//!   `MonitorInfo::rect` (`rcMonitor`); the window manager places windows in it, `GetCursorPos`
//!   reports it and Windows' display settings show the arrangement in it.
//! * **Origin** at the top-left corner of the primary monitor, x to the right, y down. Monitors
//!   left of or above the primary one have negative coordinates.
//! * **Rotated monitors** are simply tall (or wide) rectangles: Windows reports the size as
//!   seen, so a portrait 1440 × 2560 monitor covers 1440 × 2560 pixels here, addressed upright.
//! * **Mixed scaling** does not change the pixels: a 4K monitor at 150 % next to a 1080p
//!   monitor at 100 % is 3840 pixels wide here. Distances in this space are therefore
//!   proportional to the real distances on the monitors only as far as the pixel densities
//!   agree, like on the desktop itself.
//! * **Gaps** between monitors, and monitors offset against each other, are part of the space:
//!   the coordinates of a gap exist, but no monitor shows them.
//!
//! # Why physical pixels
//!
//! * They are the coordinates in which Windows arranges the monitors for DPI aware processes:
//!   monitors that touch in the display settings share an edge exactly, so a picture that
//!   continues across the edge needs no correction there. In logical (scaled) pixels, monitors
//!   with different scaling can overlap or leave gaps that do not exist on the desk.
//! * A pixel of the space is a pixel of the screen: an image shown at its size (wallpaper
//!   backgrounds with `center` or `tile`) is sharp on every monitor.
//! * The alternative, physical size (millimetres from the EDID), is often missing or wrong
//!   (projectors, TVs, adapters) and would depend on data the user cannot see.
//!
//! The cost: on a monitor with a higher pixel density a pattern of a fixed size in pixels looks
//! smaller than on its neighbour. Shaders that want the same apparent size everywhere scale by
//! the monitor's resolution themselves.
//!
//! # The types
//!
//! * [`DesktopRect`] is a rectangle in this space with fractional coordinates (RGB devices).
//!   [`DesktopRect::to_unit`] and [`DesktopRect::from_unit`] map between the space and the
//!   normalized coordinates (`0..=1` per axis, origin top-left) of an image that shows a
//!   rectangle of it: the RGB canvas, a wallpaper surface. [`nearest_point`] moves a point onto
//!   the nearest of some rectangles (the monitors), for places outside every monitor.
//! * [`DesktopCanvas`] is the rectangle one picture spans: the bounding box of the monitors that
//!   share it (whole pixels, monitor edges). *Canvas pixels* are counted from its top-left
//!   corner, so they are never negative inside it; [`DesktopCanvas::area`] is the same rectangle
//!   as a [`DesktopRect`] for normalized canvas coordinates.
//! * [`CanvasView`] is the part of a canvas one surface (one monitor) shows. [`CanvasView::point`]
//!   turns a position on the surface (`uv`, `0..=1` from its top-left corner, whatever its
//!   internal resolution) into canvas pixels. Two monitors that touch map the pixels on both
//!   sides of their common edge to neighbouring canvas pixels, so a picture defined in canvas
//!   coordinates continues across the edge; across a gap it continues behind the gap, like
//!   behind the bezels. The wallpaper shaders get it as `canvas_rect` and `canvas_size`.

use serde::{Deserialize, Serialize};
use tessera_core::{MonitorInfo, Rect};

/// An axis-aligned rectangle in virtual desktop coordinates (physical pixels, may be negative
/// and fractional). A rectangle whose width or height is not positive (or not finite) is
/// empty.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct DesktopRect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl DesktopRect {
    /// A rectangle from its top-left corner and size.
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    /// The rectangle of a monitor (or any integer rectangle of the virtual screen).
    #[must_use]
    pub fn from_rect(r: &Rect) -> Self {
        Self::new(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
    }

    /// A rectangle from two corners in any order.
    #[must_use]
    pub fn from_corners(a: [f32; 2], b: [f32; 2]) -> Self {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Whether the width or height is not positive, or a value is not finite.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        let finite = [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite());
        !(finite && self.width > 0.0 && self.height > 0.0)
    }

    /// The right edge (`x + width`).
    #[must_use]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    /// The bottom edge (`y + height`).
    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// The centre.
    #[must_use]
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.width / 2.0, self.y + self.height / 2.0]
    }

    /// Width / height (1 for an empty rectangle).
    #[must_use]
    pub fn aspect(&self) -> f32 {
        if self.is_empty() { 1.0 } else { self.width / self.height }
    }

    /// Whether `p` lies inside (edges included).
    #[must_use]
    pub fn contains(&self, p: [f32; 2]) -> bool {
        !self.is_empty() && p[0] >= self.x && p[0] <= self.right() && p[1] >= self.y && p[1] <= self.bottom()
    }

    /// The point of the rectangle nearest to `p` (`p` itself when it is inside).
    #[must_use]
    pub fn clamp(&self, p: [f32; 2]) -> [f32; 2] {
        [p[0].clamp(self.x, self.right().max(self.x)), p[1].clamp(self.y, self.bottom().max(self.y))]
    }

    /// The squared distance from `p` to the rectangle (0 inside).
    #[must_use]
    pub fn distance_squared(&self, p: [f32; 2]) -> f32 {
        let c = self.clamp(p);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        dx * dx + dy * dy
    }

    /// `p` in normalized coordinates of the rectangle: `[0, 0]` at its top-left corner,
    /// `[1, 1]` at its bottom-right corner; outside the rectangle the values leave `0..=1`. The
    /// centre (`[0.5, 0.5]`) for an empty rectangle or a non-finite point.
    #[must_use]
    pub fn to_unit(&self, p: [f32; 2]) -> [f32; 2] {
        if self.is_empty() || !p[0].is_finite() || !p[1].is_finite() {
            return [0.5, 0.5];
        }
        [(p[0] - self.x) / self.width, (p[1] - self.y) / self.height]
    }

    /// The point at normalized coordinates `u` of the rectangle (the inverse of
    /// [`to_unit`](Self::to_unit)).
    #[must_use]
    pub fn from_unit(&self, u: [f32; 2]) -> [f32; 2] {
        [self.x + u[0] * self.width, self.y + u[1] * self.height]
    }

    /// The smallest rectangle containing both (an empty one is ignored).
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        match (self.is_empty(), other.is_empty()) {
            (true, _) => *other,
            (_, true) => *self,
            _ => Self::from_corners(
                [self.x.min(other.x), self.y.min(other.y)],
                [self.right().max(other.right()), self.bottom().max(other.bottom())],
            ),
        }
    }

    /// The bounding box of all non-empty rectangles (`None` without one).
    #[must_use]
    pub fn bounding_box(rects: impl IntoIterator<Item = Self>) -> Option<Self> {
        rects.into_iter().filter(|r| !r.is_empty()).reduce(|a, b| a.union(&b))
    }

    /// The four corners after turning the rectangle clockwise by `degrees` around its centre
    /// (top-left, top-right, bottom-right, bottom-left of the unturned rectangle).
    #[must_use]
    pub fn rotated_corners(&self, degrees: f32) -> [[f32; 2]; 4] {
        let corners =
            [[self.x, self.y], [self.right(), self.y], [self.right(), self.bottom()], [self.x, self.bottom()]];
        let center = self.center();
        corners.map(|p| rotate_point(p, center, degrees))
    }

    /// The bounding box of the rectangle turned clockwise by `degrees` around its centre.
    #[must_use]
    pub fn rotated_bounds(&self, degrees: f32) -> Self {
        let c = self.rotated_corners(degrees);
        let xs = c.map(|p| p[0]);
        let ys = c.map(|p| p[1]);
        let min = |v: [f32; 4]| v.into_iter().fold(f32::INFINITY, f32::min);
        let max = |v: [f32; 4]| v.into_iter().fold(f32::NEG_INFINITY, f32::max);
        Self::from_corners([min(xs), min(ys)], [max(xs), max(ys)])
    }
}

/// Turns `p` clockwise (on screen, y points down) by `degrees` around `center`. Non-finite
/// angles leave the point where it is.
#[must_use]
pub fn rotate_point(p: [f32; 2], center: [f32; 2], degrees: f32) -> [f32; 2] {
    if !degrees.is_finite() || degrees == 0.0 {
        return p;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (p[0] - center[0], p[1] - center[1]);
    [center[0] + dx * cos - dy * sin, center[1] + dx * sin + dy * cos]
}

/// The point nearest to `p` on any of `rects` (empty ones are skipped): `p` itself when it lies
/// on one of them, otherwise the closest point of the closest rectangle. Without a usable
/// rectangle `p` is returned unchanged.
///
/// Monitors rarely form one rectangle (different sizes, offsets, an L shape), so a place next to
/// a monitor is moved onto that monitor and not into a gap of their bounding box, which shows
/// nothing.
#[must_use]
pub fn nearest_point(rects: &[DesktopRect], p: [f32; 2]) -> [f32; 2] {
    if !p[0].is_finite() || !p[1].is_finite() {
        return p;
    }
    rects
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| (r.distance_squared(p), r))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(p, |(_, r)| r.clamp(p))
}

/// The rectangle of virtual desktop coordinates that one picture spans, normally the bounding
/// box of the monitors that share it; see the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
pub struct DesktopCanvas {
    /// The canvas in virtual desktop coordinates (physical pixels).
    pub rect: Rect,
}

impl DesktopCanvas {
    /// The canvas covering `rect` (virtual desktop coordinates).
    #[must_use]
    pub const fn new(rect: Rect) -> Self {
        Self { rect }
    }

    /// The bounding box of `rects` (empty rectangles are ignored; none at all gives an empty
    /// canvas).
    #[must_use]
    pub fn bounding(rects: impl IntoIterator<Item = Rect>) -> Self {
        let mut iter = rects.into_iter().filter(|r| !r.is_empty());
        let Some(first) = iter.next() else { return Self::default() };
        let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.right(), first.bottom());
        for rect in iter {
            l = l.min(rect.x);
            t = t.min(rect.y);
            r = r.max(rect.right());
            b = b.max(rect.bottom());
        }
        Self::new(Rect::from_ltrb(l, t, r, b))
    }

    /// The canvas over every monitor of `monitors`.
    #[must_use]
    pub fn of_monitors(monitors: &[MonitorInfo]) -> Self {
        Self::bounding(monitors.iter().map(|m| m.rect))
    }

    /// Whether the canvas has no area.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rect.is_empty()
    }

    /// Width and height in canvas pixels.
    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        [f64::from(self.rect.width.max(0)), f64::from(self.rect.height.max(0))]
    }

    /// The canvas as a [`DesktopRect`]: its [`to_unit`](DesktopRect::to_unit) gives the
    /// normalized canvas coordinates (`canvas_uv` of the shaders) of a desktop point.
    #[must_use]
    pub fn area(&self) -> DesktopRect {
        DesktopRect::from_rect(&self.rect)
    }

    /// Canvas pixels of a point given in virtual desktop coordinates.
    #[must_use]
    pub fn to_canvas(&self, desktop: [f64; 2]) -> [f64; 2] {
        [desktop[0] - f64::from(self.rect.x), desktop[1] - f64::from(self.rect.y)]
    }

    /// The view of a surface covering `area` (virtual desktop coordinates, usually a monitor).
    #[must_use]
    pub fn view(&self, area: Rect) -> CanvasView {
        CanvasView {
            offset: self.to_canvas([f64::from(area.x), f64::from(area.y)]),
            size: [f64::from(area.width.max(0)), f64::from(area.height.max(0))],
            canvas: self.size(),
        }
    }
}

/// The part of a [`DesktopCanvas`] one surface shows; see the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct CanvasView {
    /// The top-left corner of the surface in canvas pixels.
    pub offset: [f64; 2],
    /// The size of the surface in canvas pixels.
    pub size: [f64; 2],
    /// The size of the whole canvas in canvas pixels.
    pub canvas: [f64; 2],
}

impl CanvasView {
    /// The view of a surface that is its own canvas (`size` pixels; per-monitor wallpapers).
    #[must_use]
    pub const fn whole(size: [f64; 2]) -> Self {
        Self { offset: [0.0; 2], size, canvas: size }
    }

    /// Whether the surface is the whole canvas.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.offset == [0.0; 2] && self.size == self.canvas
    }

    /// Canvas pixels of the surface position `uv` (`0..=1` from the surface's top-left corner).
    #[must_use]
    pub fn point(&self, uv: [f64; 2]) -> [f64; 2] {
        [self.offset[0] + uv[0] * self.size[0], self.offset[1] + uv[1] * self.size[1]]
    }

    /// Normalized canvas coordinates of the surface position `uv` (`[0, 0]` on an empty canvas).
    #[must_use]
    pub fn uv(&self, uv: [f64; 2]) -> [f64; 2] {
        let p = self.point(uv);
        let n = |v: f64, len: f64| if len > 0.0 { v / len } else { 0.0 };
        [n(p[0], self.canvas[0]), n(p[1], self.canvas[1])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    fn close64(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    /// The centre of pixel `(x, y)` of a surface `size` pixels large as surface `uv`.
    fn pixel_uv(x: f64, y: f64, size: [f64; 2]) -> [f64; 2] {
        [(x + 0.5) / size[0], (y + 0.5) / size[1]]
    }

    #[test]
    fn canvases_left_of_and_above_the_primary_monitor() {
        // A monitor left of the primary one and one above it.
        let left = Rect::new(-1920, 0, 1920, 1080);
        let primary = Rect::new(0, 0, 2560, 1440);
        let above = Rect::new(0, -1080, 1920, 1080);
        let canvas = DesktopCanvas::bounding([left, primary, above]);
        assert_eq!(canvas.rect, Rect::new(-1920, -1080, 4480, 2520));
        assert_eq!(canvas.size(), [4480.0, 2520.0]);
        // The primary monitor's origin lies inside the canvas, at positive canvas coordinates.
        assert_eq!(canvas.to_canvas([0.0, 0.0]), [1920.0, 1080.0]);
        // Normalized canvas coordinates are those of the canvas area.
        let area = canvas.area();
        assert_eq!(area, DesktopRect::new(-1920.0, -1080.0, 4480.0, 2520.0));
        assert_eq!(area.to_unit([-1920.0, -1080.0]), [0.0, 0.0]);
        assert_eq!(area.to_unit([2560.0, 1440.0]), [1.0, 1.0]);
        let v = canvas.view(left);
        assert_eq!(v, CanvasView { offset: [0.0, 1080.0], size: [1920.0, 1080.0], canvas: [4480.0, 2520.0] });
        // A view's normalized coordinates agree with the area's.
        let corner = v.uv([1.0, 1.0]);
        let expected = area.to_unit([0.0, 1080.0]);
        assert!(close([corner[0] as f32, corner[1] as f32], expected), "{corner:?} {expected:?}");
    }

    /// Neighbouring pixels on both sides of a common edge are neighbouring canvas pixels, and the
    /// edge itself is the same canvas coordinate seen from both monitors.
    #[test]
    fn edges_between_touching_monitors_are_continuous() {
        let a = Rect::new(-1920, 0, 1920, 1080);
        let b = Rect::new(0, -200, 2560, 1440);
        let canvas = DesktopCanvas::bounding([a, b]);
        let (va, vb) = (canvas.view(a), canvas.view(b));
        for y in [0.0, 539.0, 1079.0] {
            // The same desktop row on both monitors.
            let desktop_y = f64::from(a.y) + y + 0.5;
            let row_b = desktop_y - f64::from(b.y) - 0.5;
            let last_of_a = va.point(pixel_uv(1919.0, y, va.size));
            let first_of_b = vb.point(pixel_uv(0.0, row_b, vb.size));
            assert!(close64([first_of_b[0] - last_of_a[0], first_of_b[1] - last_of_a[1]], [1.0, 0.0]), "row {y}");
            // The common edge (uv.x = 1 on a, 0 on b).
            let edge_a = va.point([1.0, (y + 0.5) / 1080.0]);
            let edge_b = vb.point([0.0, (row_b + 0.5) / 1440.0]);
            assert!(close64(edge_a, edge_b), "{edge_a:?} {edge_b:?}");
            assert!(close64(va.uv([1.0, (y + 0.5) / 1080.0]), vb.uv([0.0, (row_b + 0.5) / 1440.0])));
        }
    }

    /// A 4K monitor at 150 % next to a 1080p one at 100 %: the canvas is in physical pixels, so
    /// the edge matches pixel for pixel whatever the scaling.
    #[test]
    fn mixed_dpi_monitors_meet_in_physical_pixels() {
        let mut big = MonitorInfo { dpi: 144, rect: Rect::new(0, 0, 3840, 2160), ..MonitorInfo::default() };
        big.work_area = big.rect;
        let small = MonitorInfo { dpi: 96, rect: Rect::new(3840, 540, 1920, 1080), ..MonitorInfo::default() };
        let canvas = DesktopCanvas::of_monitors(&[big.clone(), small.clone()]);
        assert_eq!(canvas.rect, Rect::new(0, 0, 5760, 2160));
        let (vb, vs) = (canvas.view(big.rect), canvas.view(small.rect));
        assert_eq!(vs.offset, [3840.0, 540.0]);
        // Along the shared edge (desktop y 540..1620) both sides name the same canvas point.
        for t in [0.0, 0.25, 0.5, 1.0] {
            let desktop_y = 540.0 + t * 1080.0;
            let on_big = vb.point([1.0, desktop_y / 2160.0]);
            let on_small = vs.point([0.0, t]);
            assert!(close64(on_big, on_small), "{on_big:?} {on_small:?}");
        }
        // One pixel of either monitor is one canvas pixel.
        assert!(close64(vb.point(pixel_uv(1.0, 0.0, vb.size)), [1.5, 0.5]));
        assert!(close64(vs.point(pixel_uv(1.0, 0.0, vs.size)), [3841.5, 540.5]));
    }

    /// A portrait (rotated) monitor is its rotated rectangle; its upright pixels map to the canvas
    /// like any other monitor's.
    #[test]
    fn rotated_monitors_are_their_rotated_rectangle() {
        let portrait = Rect::new(-1080, -420, 1080, 1920);
        let landscape = Rect::new(0, 0, 1920, 1080);
        let canvas = DesktopCanvas::bounding([portrait, landscape]);
        assert_eq!(canvas.rect, Rect::new(-1080, -420, 3000, 1920));
        let vp = canvas.view(portrait);
        assert_eq!((vp.offset, vp.size), ([0.0, 0.0], [1080.0, 1920.0]));
        // The bottom-right corner of the portrait monitor (upright) is at its full height.
        assert!(close64(vp.point([1.0, 1.0]), [1080.0, 1920.0]));
        // Its right edge meets the landscape monitor at the landscape monitor's rows.
        let vl = canvas.view(landscape);
        let on_portrait = vp.point([1.0, (540.0 + 420.0) / 1920.0]);
        assert!(close64(on_portrait, vl.point([0.0, 0.5])), "{on_portrait:?}");
    }

    /// A gap between monitors is part of the canvas: the picture continues behind it.
    #[test]
    fn gaps_are_part_of_the_canvas() {
        let a = Rect::new(0, 0, 1920, 1080);
        let b = Rect::new(2020, 100, 1920, 1080); // 100 px gap, 100 px lower
        let canvas = DesktopCanvas::bounding([a, b]);
        assert_eq!(canvas.rect, Rect::new(0, 0, 3940, 1180));
        let (va, vb) = (canvas.view(a), canvas.view(b));
        assert!(close64(va.point([1.0, 0.5]), [1920.0, 540.0]));
        let left_of_b = vb.point([0.0, (540.0 - 100.0) / 1080.0]);
        assert!(close64(left_of_b, [2020.0, 540.0]), "the same row, 100 canvas pixels further: {left_of_b:?}");
    }

    #[test]
    fn whole_views_and_empty_canvases() {
        let whole = CanvasView::whole([1920.0, 1080.0]);
        assert!(whole.is_whole());
        assert!(close64(whole.uv([0.25, 0.75]), [0.25, 0.75]), "the canvas is the surface");
        assert!(close64(whole.point([0.5, 0.5]), [960.0, 540.0]));
        let canvas = DesktopCanvas::bounding([Rect::new(0, 0, 0, 10)]);
        assert!(canvas.is_empty() && canvas.area().is_empty());
        assert_eq!(canvas.view(Rect::new(0, 0, 10, 10)).uv([1.0, 1.0]), [0.0, 0.0]);
        let one = DesktopCanvas::bounding([Rect::new(100, 50, 1920, 1080)]);
        assert!(one.view(Rect::new(100, 50, 1920, 1080)).is_whole());
    }

    #[test]
    fn unit_mapping_round_trips_with_negative_coordinates() {
        // A monitor left of the primary one.
        let left = DesktopRect::from_rect(&tessera_core::Rect::new(-1920, -200, 1920, 1080));
        assert_eq!(left.to_unit([-1920.0, -200.0]), [0.0, 0.0]);
        assert_eq!(left.to_unit([0.0, 880.0]), [1.0, 1.0]);
        assert!(close(left.to_unit([-960.0, 340.0]), [0.5, 0.5]));
        assert!(close(left.from_unit(left.to_unit([-123.0, 456.0])), [-123.0, 456.0]));
        // Outside the rectangle the values leave 0..1.
        assert!(close(left.to_unit([1920.0, -200.0]), [2.0, 0.0]));
        assert_eq!(DesktopRect::default().to_unit([5.0, 5.0]), [0.5, 0.5], "empty");
        assert_eq!(left.to_unit([f32::NAN, 0.0]), [0.5, 0.5]);
    }

    #[test]
    fn portrait_monitors_are_tall_rectangles() {
        // A 2560 x 1440 monitor turned to portrait right of a 1920 x 1080 primary monitor.
        let portrait = DesktopRect::from_rect(&tessera_core::Rect::new(1920, -700, 1440, 2560));
        assert_eq!(portrait.aspect(), 1440.0 / 2560.0);
        assert!(close(portrait.to_unit([2640.0, 580.0]), [0.5, 0.5]));
        assert!(close(portrait.from_unit([1.0, 1.0]), [3360.0, 1860.0]));
    }

    #[test]
    fn nearest_point_prefers_the_closest_monitor() {
        let primary = DesktopRect::new(0.0, 0.0, 1920.0, 1080.0);
        let right = DesktopRect::new(1920.0, -700.0, 1440.0, 2560.0);
        let monitors = [primary, right];
        // Inside: unchanged.
        assert_eq!(nearest_point(&monitors, [100.0, 100.0]), [100.0, 100.0]);
        // Below the primary monitor (a keyboard): its bottom edge.
        assert_eq!(nearest_point(&monitors, [900.0, 1500.0]), [900.0, 1080.0]);
        // Above the primary monitor but next to the tall one: the tall one is nearer.
        assert_eq!(nearest_point(&monitors, [1800.0, -600.0]), [1920.0, -600.0]);
        // Left of everything (a microphone): the left edge, at its height.
        assert_eq!(nearest_point(&monitors, [-300.0, 500.0]), [0.0, 500.0]);
        // No monitors, or garbage: unchanged.
        assert_eq!(nearest_point(&[], [7.0, 8.0]), [7.0, 8.0]);
        assert_eq!(nearest_point(&[DesktopRect::default()], [7.0, 8.0]), [7.0, 8.0]);
    }

    #[test]
    fn bounding_boxes_and_rotation() {
        let a = DesktopRect::new(-1920.0, 0.0, 1920.0, 1080.0);
        let b = DesktopRect::new(0.0, -100.0, 2560.0, 1440.0);
        assert_eq!(
            DesktopRect::bounding_box([a, b, DesktopRect::default()]),
            Some(DesktopRect::new(-1920.0, -100.0, 4480.0, 1440.0))
        );
        assert_eq!(DesktopRect::bounding_box([]), None);
        // A 200 x 100 rectangle turned by 90 degrees is 100 x 200 around the same centre.
        let r = DesktopRect::new(0.0, 0.0, 200.0, 100.0);
        let turned = r.rotated_bounds(90.0);
        assert!(close([turned.x, turned.y], [50.0, -50.0]) && close([turned.width, turned.height], [100.0, 200.0]));
        // Clockwise: the top-left corner goes to the top-right.
        let c = r.rotated_corners(90.0);
        assert!(close(c[0], [150.0, -50.0]), "{c:?}");
        assert!(close(rotate_point([1.0, 0.0], [0.0, 0.0], 90.0), [0.0, 1.0]), "x to the right turns down");
        assert_eq!(rotate_point([1.0, 2.0], [0.0, 0.0], f32::NAN), [1.0, 2.0]);
    }

    #[test]
    fn emptiness_and_clamping() {
        assert!(DesktopRect::new(0.0, 0.0, 0.0, 10.0).is_empty());
        assert!(DesktopRect::new(f32::NAN, 0.0, 10.0, 10.0).is_empty());
        assert!(DesktopRect::new(0.0, 0.0, f32::INFINITY, 10.0).is_empty());
        let r = DesktopRect::new(10.0, 20.0, 30.0, 40.0);
        assert!(r.contains([10.0, 60.0]) && !r.contains([9.9, 30.0]));
        assert_eq!(r.clamp([0.0, 100.0]), [10.0, 60.0]);
        assert_eq!(r.distance_squared([7.0, 16.0]), 25.0);
        assert_eq!(DesktopRect::from_corners([5.0, 1.0], [1.0, 5.0]), DesktopRect::new(1.0, 1.0, 4.0, 4.0));
    }
}

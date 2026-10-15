//! The desktop canvas: one coordinate system for everything that spans monitors, such as a
//! wallpaper drawn across all monitors (`span = "desktop"`) or RGB devices placed around them.
//!
//! # Virtual desktop coordinates
//!
//! Positions on the desktop are *virtual desktop coordinates*, the coordinate system of the
//! Windows virtual screen in **physical pixels** as a per-monitor DPI aware (v2) process sees it
//! (every Tessera process is one):
//!
//! * The origin (0, 0) is the top-left corner of the primary monitor. `x` grows to the right,
//!   `y` downwards. Monitors left of or above the primary monitor have negative coordinates.
//! * Every monitor is the rectangle [`MonitorInfo::rect`] (`rcMonitor`), one unit per physical
//!   pixel of that monitor, whatever its scaling (DPI). A 4K monitor at 150 % is 3840 units wide.
//! * A rotated monitor is its rotated rectangle (a portrait monitor is taller than wide), and its
//!   pixels are addressed upright, as Windows shows them.
//! * Monitors can have gaps between them or be offset against each other. The coordinates of a
//!   gap exist, but no monitor shows them.
//!
//! These are the coordinates of [`crate::Rect`] and [`crate::Point`] everywhere in Tessera, the
//! coordinates `GetCursorPos` reports and the arrangement Windows' display settings show.
//!
//! # The canvas
//!
//! A [`DesktopCanvas`] is a rectangle of virtual desktop coordinates, normally the bounding box of
//! the monitors that share it ([`DesktopCanvas::bounding`]). *Canvas coordinates* are relative to
//! its top-left corner (canvas pixels are physical pixels, so they are never negative inside the
//! canvas); *normalized canvas coordinates* run from 0 to 1 over its width and height.
//!
//! A [`CanvasView`] is the part of a canvas that one surface (one monitor) shows: where the
//! surface lies in the canvas and how large the canvas is. [`CanvasView::point`] turns a position
//! on the surface (`uv`, 0..1 from its top-left corner, whatever its internal resolution) into
//! canvas pixels. Two monitors that touch map the pixels on both sides of their common edge to
//! neighbouring canvas pixels, so a picture defined in canvas coordinates continues across the
//! edge; across a gap it continues behind the gap, like behind the bezels.
//!
//! # Why physical pixels
//!
//! * They are the coordinates in which Windows arranges the monitors for DPI aware processes:
//!   monitors that touch in the display settings share an edge exactly, so continuity at the
//!   edges needs no correction. In logical (scaled) pixels, monitors with different scaling can
//!   overlap or leave gaps that do not exist on the desk.
//! * A pixel of the canvas is a pixel of the screen: an image shown at its size (`center`,
//!   `tile`) is sharp on every monitor.
//! * The alternative, physical size (millimetres from the EDID), is often missing or wrong
//!   (projectors, TVs, adapters) and would make the canvas depend on data the user cannot see.
//!
//! The cost of this choice: on a monitor with a higher pixel density a pattern of a fixed size in
//! canvas pixels looks smaller than on its neighbour. Shaders that want the same apparent size
//! everywhere can scale by the monitor's DPI themselves.

use serde::Serialize;

use crate::geometry::{Point, Rect};
use crate::model::MonitorInfo;

/// A rectangle of virtual desktop coordinates that a picture (or a device layout) spans; see the
/// module documentation.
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

    /// The top-left corner in virtual desktop coordinates (may be negative).
    #[must_use]
    pub const fn origin(&self) -> Point {
        Point::new(self.rect.x, self.rect.y)
    }

    /// Width and height in canvas pixels.
    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        [f64::from(self.rect.width.max(0)), f64::from(self.rect.height.max(0))]
    }

    /// Canvas coordinates of a point given in virtual desktop coordinates.
    #[must_use]
    pub fn to_canvas(&self, desktop: [f64; 2]) -> [f64; 2] {
        [desktop[0] - f64::from(self.rect.x), desktop[1] - f64::from(self.rect.y)]
    }

    /// Virtual desktop coordinates of a point given in canvas coordinates.
    #[must_use]
    pub fn to_desktop(&self, canvas: [f64; 2]) -> [f64; 2] {
        [canvas[0] + f64::from(self.rect.x), canvas[1] + f64::from(self.rect.y)]
    }

    /// Normalized canvas coordinates (0..1 inside the canvas) of a point in virtual desktop
    /// coordinates; `[0, 0]` for an empty canvas.
    #[must_use]
    pub fn normalize(&self, desktop: [f64; 2]) -> [f64; 2] {
        let [w, h] = self.size();
        if w <= 0.0 || h <= 0.0 {
            return [0.0; 2];
        }
        let c = self.to_canvas(desktop);
        [c[0] / w, c[1] / h]
    }

    /// Virtual desktop coordinates of a point in normalized canvas coordinates.
    #[must_use]
    pub fn denormalize(&self, normalized: [f64; 2]) -> [f64; 2] {
        let [w, h] = self.size();
        self.to_desktop([normalized[0] * w, normalized[1] * h])
    }

    /// A rectangle of virtual desktop coordinates in normalized canvas coordinates:
    /// `[x, y, width, height]`.
    #[must_use]
    pub fn normalize_rect(&self, rect: Rect) -> [f64; 4] {
        let [w, h] = self.size();
        if w <= 0.0 || h <= 0.0 {
            return [0.0; 4];
        }
        let o = self.to_canvas([f64::from(rect.x), f64::from(rect.y)]);
        [o[0] / w, o[1] / h, f64::from(rect.width.max(0)) / w, f64::from(rect.height.max(0)) / h]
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

/// The part of a canvas one surface shows; see the module documentation.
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

    /// Canvas pixels of the surface position `uv` (0..1 from the surface's top-left corner).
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

    /// The surface in normalized canvas coordinates: `[x, y, width, height]`.
    #[must_use]
    pub fn normalized_rect(&self) -> [f64; 4] {
        let n = |v: f64, len: f64| if len > 0.0 { v / len } else { 0.0 };
        [
            n(self.offset[0], self.canvas[0]),
            n(self.offset[1], self.canvas[1]),
            n(self.size[0], self.canvas[0]),
            n(self.size[1], self.canvas[1]),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    /// The centre of pixel `(x, y)` of a surface `size` pixels large as surface `uv`.
    fn pixel_uv(x: f64, y: f64, size: [f64; 2]) -> [f64; 2] {
        [(x + 0.5) / size[0], (y + 0.5) / size[1]]
    }

    #[test]
    fn negative_origins_left_of_and_above_the_primary_monitor() {
        // A monitor left of the primary one and one above it.
        let left = Rect::new(-1920, 0, 1920, 1080);
        let primary = Rect::new(0, 0, 2560, 1440);
        let above = Rect::new(0, -1080, 1920, 1080);
        let canvas = DesktopCanvas::bounding([left, primary, above]);
        assert_eq!(canvas.rect, Rect::new(-1920, -1080, 4480, 2520));
        assert_eq!(canvas.origin(), Point::new(-1920, -1080));
        assert_eq!(canvas.size(), [4480.0, 2520.0]);
        // The primary monitor's origin lies inside the canvas, at positive canvas coordinates.
        assert_eq!(canvas.to_canvas([0.0, 0.0]), [1920.0, 1080.0]);
        assert_eq!(canvas.to_desktop([1920.0, 1080.0]), [0.0, 0.0]);
        assert_eq!(canvas.normalize([-1920.0, -1080.0]), [0.0, 0.0]);
        assert_eq!(canvas.normalize([2560.0, 1440.0]), [1.0, 1.0]);
        assert!(close(canvas.denormalize(canvas.normalize([123.5, -77.25])), [123.5, -77.25]));
        let v = canvas.view(left);
        assert_eq!(v, CanvasView { offset: [0.0, 1080.0], size: [1920.0, 1080.0], canvas: [4480.0, 2520.0] });
        assert_eq!(canvas.normalize_rect(above), [1920.0 / 4480.0, 0.0, 1920.0 / 4480.0, 1080.0 / 2520.0]);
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
            assert!(close([first_of_b[0] - last_of_a[0], first_of_b[1] - last_of_a[1]], [1.0, 0.0]), "row {y}");
            // The common edge (uv.x = 1 on a, 0 on b).
            let edge_a = va.point([1.0, (y + 0.5) / 1080.0]);
            let edge_b = vb.point([0.0, (row_b + 0.5) / 1440.0]);
            assert!(close(edge_a, edge_b), "{edge_a:?} {edge_b:?}");
            assert!(close(va.uv([1.0, (y + 0.5) / 1080.0]), vb.uv([0.0, (row_b + 0.5) / 1440.0])));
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
            assert!(close(on_big, on_small), "{on_big:?} {on_small:?}");
        }
        // One pixel of either monitor is one canvas pixel.
        assert!(close(vb.point(pixel_uv(1.0, 0.0, vb.size)), [1.5, 0.5]));
        assert!(close(vs.point(pixel_uv(1.0, 0.0, vs.size)), [3841.5, 540.5]));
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
        assert!(close(vp.point([1.0, 1.0]), [1080.0, 1920.0]));
        // Its right edge meets the landscape monitor at the landscape monitor's rows.
        let vl = canvas.view(landscape);
        let y = 0.5; // the landscape monitor's middle row, desktop y 540
        let on_portrait = vp.point([1.0, (540.0 + 420.0) / 1920.0]);
        assert!(close(on_portrait, vl.point([0.0, y])), "{on_portrait:?}");
    }

    /// A gap between monitors is part of the canvas: the picture continues behind it.
    #[test]
    fn gaps_are_part_of_the_canvas() {
        let a = Rect::new(0, 0, 1920, 1080);
        let b = Rect::new(2020, 100, 1920, 1080); // 100 px gap, 100 px lower
        let canvas = DesktopCanvas::bounding([a, b]);
        assert_eq!(canvas.rect, Rect::new(0, 0, 3940, 1180));
        let (va, vb) = (canvas.view(a), canvas.view(b));
        let right_of_a = va.point([1.0, 0.5]);
        let left_of_b = vb.point([0.0, (540.0 - 100.0) / 1080.0]);
        assert!(close(right_of_a, [1920.0, 540.0]));
        assert!(close(left_of_b, [2020.0, 540.0]), "the same row, 100 canvas pixels further: {left_of_b:?}");
    }

    #[test]
    fn whole_views_and_empty_canvases() {
        let whole = CanvasView::whole([1920.0, 1080.0]);
        assert!(whole.is_whole());
        assert!(close(whole.uv([0.25, 0.75]), [0.25, 0.75]), "the canvas is the surface");
        assert!(close(whole.point([0.5, 0.5]), [960.0, 540.0]));
        assert_eq!(whole.normalized_rect(), [0.0, 0.0, 1.0, 1.0]);
        let canvas = DesktopCanvas::bounding([Rect::new(0, 0, 0, 10)]);
        assert!(canvas.is_empty());
        assert_eq!(canvas.normalize([5.0, 5.0]), [0.0, 0.0]);
        assert_eq!(canvas.normalize_rect(Rect::new(0, 0, 10, 10)), [0.0; 4]);
        assert_eq!(canvas.view(Rect::new(0, 0, 10, 10)).uv([1.0, 1.0]), [0.0, 0.0]);
        let one = DesktopCanvas::bounding([Rect::new(100, 50, 1920, 1080)]);
        assert!(one.view(Rect::new(100, 50, 1920, 1080)).is_whole());
    }
}

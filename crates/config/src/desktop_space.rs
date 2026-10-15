//! Virtual desktop coordinates: the one coordinate system shared by everything that is placed
//! across monitors (the RGB device layout, and the wallpaper canvas over all monitors).
//!
//! Windows puts every monitor into one space, the *virtual screen*:
//!
//! * **Physical pixels**, the space of a per-monitor-v2 DPI aware process. It is the space of
//!   [`tessera_core::Rect`] and `MonitorInfo::rect`; the window manager places windows in it.
//! * **Origin** at the top-left corner of the primary monitor, x to the right, y down. Monitors
//!   left of or above the primary one have negative coordinates.
//! * **Rotated monitors** are simply tall (or wide) rectangles: Windows reports the size as
//!   seen, so a portrait 1440 × 2560 monitor covers 1440 × 2560 pixels here.
//! * **Mixed scaling** does not change the pixels: a 4K monitor at 150 % next to a 1080p
//!   monitor at 100 % is 3840 pixels wide here. Distances in this space are therefore
//!   proportional to the real distances on the monitors only as far as the pixel densities
//!   agree, like on the desktop itself.
//!
//! [`DesktopRect`] is a rectangle in this space with fractional coordinates.
//! [`DesktopRect::to_unit`] and [`DesktopRect::from_unit`] map between the space and the
//! normalized coordinates (`0..=1` per axis, origin top-left) of an image that shows a
//! rectangle of it: the RGB canvas, a wallpaper surface. [`nearest_point`] moves a point onto
//! the nearest of some rectangles (the monitors), for places outside every monitor.

use serde::{Deserialize, Serialize};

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
    pub fn from_rect(r: &tessera_core::Rect) -> Self {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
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

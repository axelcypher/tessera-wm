//! Integer geometry primitives used by every layout and placement routine.
//!
//! All coordinates are physical pixels in the virtual desktop coordinate space
//! (the same space `SetWindowPos` uses for a per-monitor-v2 DPI aware process).

use std::fmt;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A point in virtual desktop coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
pub struct Point {
    /// Horizontal coordinate in pixels.
    pub x: i32,
    /// Vertical coordinate in pixels.
    pub y: i32,
}

impl Point {
    /// Creates a point.
    #[must_use]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// An axis aligned rectangle described by its top-left corner and its size.
///
/// Rectangles with a non-positive width or height are considered empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
pub struct Rect {
    /// Left edge in pixels.
    pub x: i32,
    /// Top edge in pixels.
    pub y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
}

/// Insets or offsets for the four sides of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Sides {
    /// Left side in pixels.
    pub left: i32,
    /// Top side in pixels.
    pub top: i32,
    /// Right side in pixels.
    pub right: i32,
    /// Bottom side in pixels.
    pub bottom: i32,
}

impl Sides {
    /// The same value on all four sides.
    #[must_use]
    pub const fn uniform(v: i32) -> Self {
        Self { left: v, top: v, right: v, bottom: v }
    }

    /// Component-wise sum (saturating, so absurd configuration values cannot overflow).
    #[must_use]
    pub const fn add(self, other: Self) -> Self {
        Self {
            left: self.left.saturating_add(other.left),
            top: self.top.saturating_add(other.top),
            right: self.right.saturating_add(other.right),
            bottom: self.bottom.saturating_add(other.bottom),
        }
    }

    /// Scales every side by `factor` (e.g. a DPI scale), rounding to the nearest pixel.
    #[must_use]
    pub fn scale(self, factor: f32) -> Self {
        let s = |v: i32| scale_i32(v, factor);
        Self { left: s(self.left), top: s(self.top), right: s(self.right), bottom: s(self.bottom) }
    }
}

/// Scales an integer by a floating point factor, rounding to the nearest integer.
#[must_use]
pub fn scale_i32(v: i32, factor: f32) -> i32 {
    // Saturating conversion: `as` on f32 -> i32 saturates and maps NaN to 0.
    let f = if factor.is_finite() { factor } else { 1.0 };
    (v as f32 * f).round() as i32
}

/// One of the two screen axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Axis {
    /// The horizontal axis (width, left/right).
    X,
    /// The vertical axis (height, up/down).
    Y,
}

/// A cardinal direction, used for focus/move/resize operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    /// Towards smaller x.
    Left,
    /// Towards larger x.
    Right,
    /// Towards smaller y.
    Up,
    /// Towards larger y.
    Down,
}

impl Direction {
    /// All four directions.
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    /// The direction pointing the other way.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }

    /// The axis the direction moves along.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::X,
            Self::Up | Self::Down => Axis::Y,
        }
    }

    /// Mirrors the direction according to a layout flip.
    #[must_use]
    pub const fn flipped(self, horizontal: bool, vertical: bool) -> Self {
        match self {
            Self::Left if horizontal => Self::Right,
            Self::Right if horizontal => Self::Left,
            Self::Up if vertical => Self::Down,
            Self::Down if vertical => Self::Up,
            d => d,
        }
    }

    /// Lower case name as used by the command language (`left`, `right`, `up`, `down`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Direction {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "left" | "l" | "west" => Ok(Self::Left),
            "right" | "r" | "east" => Ok(Self::Right),
            "up" | "u" | "north" => Ok(Self::Up),
            "down" | "d" | "south" => Ok(Self::Down),
            other => Err(format!("invalid direction '{other}' (expected left, right, up or down)")),
        }
    }
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    #[must_use]
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    /// Builds a rectangle from its left, top, right and bottom edges.
    #[must_use]
    pub const fn from_ltrb(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { x: left, y: top, width: right.saturating_sub(left), height: bottom.saturating_sub(top) }
    }

    /// The exclusive right edge (`x + width`).
    #[must_use]
    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    /// The exclusive bottom edge (`y + height`).
    #[must_use]
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    /// Returns `true` if the width or height is not positive.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// The center point (rounded towards the top-left).
    #[must_use]
    pub const fn center(&self) -> Point {
        Point { x: self.x.saturating_add(self.width / 2), y: self.y.saturating_add(self.height / 2) }
    }

    /// The area in square pixels (`0` for empty rectangles).
    #[must_use]
    pub const fn area(&self) -> i64 {
        if self.is_empty() { 0 } else { self.width as i64 * self.height as i64 }
    }

    /// Returns `true` if the point lies inside the rectangle (right/bottom edges exclusive).
    #[must_use]
    pub const fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    /// The overlapping part of two rectangles, `None` if they do not overlap.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Option<Self> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        let r = Self::from_ltrb(left, top, right, bottom);
        (!r.is_empty()).then_some(r)
    }

    /// The area of the overlapping part of two rectangles (`0` if they do not overlap).
    #[must_use]
    pub fn intersection_area(&self, other: &Self) -> i64 {
        self.intersection(other).map_or(0, |r| r.area())
    }

    /// Shrinks the rectangle by the given insets. The result never has a negative size.
    #[must_use]
    pub fn inset(&self, s: Sides) -> Self {
        let width = self.width.saturating_sub(s.left).saturating_sub(s.right).max(0);
        let height = self.height.saturating_sub(s.top).saturating_sub(s.bottom).max(0);
        Self { x: self.x.saturating_add(s.left), y: self.y.saturating_add(s.top), width, height }
    }

    /// Shrinks the rectangle by `p` pixels on every side (komorebi compatible padding semantics).
    #[must_use]
    pub fn pad(&self, p: i32) -> Self {
        self.inset(Sides::uniform(p))
    }

    /// Grows the rectangle by the given amounts (negative values shrink).
    #[must_use]
    pub fn outset(&self, s: Sides) -> Self {
        Self {
            x: self.x.saturating_sub(s.left),
            y: self.y.saturating_sub(s.top),
            width: self.width.saturating_add(s.left).saturating_add(s.right),
            height: self.height.saturating_add(s.top).saturating_add(s.bottom),
        }
    }

    /// Splits the rectangle along `axis` so that the first part gets `ratio` of the extent.
    ///
    /// The two parts always cover the original rectangle exactly (no rounding gaps).
    #[must_use]
    pub fn split(&self, axis: Axis, ratio: f32) -> (Self, Self) {
        let ratio = sanitize_ratio(ratio);
        match axis {
            Axis::X => {
                let width = self.width.max(0);
                let first = ((width as f32) * ratio).round() as i32;
                let first = first.clamp(0, width);
                (
                    Self::new(self.x, self.y, first, self.height),
                    Self::new(self.x.saturating_add(first), self.y, width - first, self.height),
                )
            }
            Axis::Y => {
                let height = self.height.max(0);
                let first = ((height as f32) * ratio).round() as i32;
                let first = first.clamp(0, height);
                (
                    Self::new(self.x, self.y, self.width, first),
                    Self::new(self.x, self.y.saturating_add(first), self.width, height - first),
                )
            }
        }
    }

    /// Splits the rectangle into `weights.len()` parts along `axis`, proportional to the weights.
    ///
    /// Parts are computed from cumulative boundaries so they tile the rectangle exactly.
    #[must_use]
    pub fn split_weighted(&self, axis: Axis, weights: &[f32]) -> Vec<Self> {
        if weights.is_empty() {
            return Vec::new();
        }
        let sanitized: Vec<f32> = weights.iter().map(|w| if w.is_finite() && *w > 0.0 { *w } else { 1.0 }).collect();
        let total: f32 = sanitized.iter().sum();
        let extent = match axis {
            Axis::X => self.width,
            Axis::Y => self.height,
        }
        .max(0);
        let origin = match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
        };
        let mut out = Vec::with_capacity(sanitized.len());
        let mut acc = 0.0_f32;
        let mut prev = origin;
        for (i, w) in sanitized.iter().enumerate() {
            acc += w;
            let boundary = if i + 1 == sanitized.len() {
                origin.saturating_add(extent)
            } else {
                origin.saturating_add(((extent as f32) * (acc / total)).round() as i32)
            };
            let size = boundary.saturating_sub(prev).max(0);
            out.push(match axis {
                Axis::X => Self::new(prev, self.y, size, self.height),
                Axis::Y => Self::new(self.x, prev, self.width, size),
            });
            prev = boundary.max(prev);
        }
        out
    }

    /// Splits the rectangle into `n` equal parts along `axis`.
    #[must_use]
    pub fn split_even(&self, axis: Axis, n: usize) -> Vec<Self> {
        self.split_weighted(axis, &vec![1.0; n])
    }

    /// Mirrors this rectangle inside `area` horizontally and/or vertically.
    #[must_use]
    pub const fn mirrored(&self, area: &Self, horizontal: bool, vertical: bool) -> Self {
        let x = if horizontal { area.x.saturating_add(area.right().saturating_sub(self.right())) } else { self.x };
        let y = if vertical { area.y.saturating_add(area.bottom().saturating_sub(self.bottom())) } else { self.y };
        Self { x, y, width: self.width, height: self.height }
    }

    /// A rectangle of the given size centred inside `self`.
    #[must_use]
    pub fn centered(&self, width: i32, height: i32) -> Self {
        let width = width.min(self.width).max(1);
        let height = height.min(self.height).max(1);
        Self::new(
            self.x.saturating_add(self.width.saturating_sub(width) / 2),
            self.y.saturating_add(self.height.saturating_sub(height) / 2),
            width,
            height,
        )
    }

    /// Moves (and if necessary shrinks) the rectangle so it lies fully within `area`.
    #[must_use]
    pub fn clamped_into(&self, area: &Self) -> Self {
        let width = self.width.min(area.width).max(1);
        let height = self.height.min(area.height).max(1);
        let x = self.x.clamp(area.x, area.right().saturating_sub(width).max(area.x));
        let y = self.y.clamp(area.y, area.bottom().saturating_sub(height).max(area.y));
        Self { x, y, width, height }
    }

    /// Distance from this rectangle's edge in `dir` to the opposite edge of `other`.
    /// Positive values mean `other` lies beyond that edge.
    #[must_use]
    pub const fn gap_towards(&self, other: &Self, dir: Direction) -> i32 {
        match dir {
            Direction::Left => self.x.saturating_sub(other.right()),
            Direction::Right => other.x.saturating_sub(self.right()),
            Direction::Up => self.y.saturating_sub(other.bottom()),
            Direction::Down => other.y.saturating_sub(self.bottom()),
        }
    }

    /// Length of the overlap of both rectangles projected on the axis perpendicular to `dir`.
    #[must_use]
    pub fn perpendicular_overlap(&self, other: &Self, dir: Direction) -> i32 {
        match dir.axis() {
            Axis::X => self.bottom().min(other.bottom()).saturating_sub(self.y.max(other.y)),
            Axis::Y => self.right().min(other.right()).saturating_sub(self.x.max(other.x)),
        }
    }
}

/// Clamps a ratio into a range that always leaves both parts of a split usable.
#[must_use]
pub fn sanitize_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() { ratio.clamp(MIN_RATIO, MAX_RATIO) } else { 0.5 }
}

/// Smallest allowed split ratio.
pub const MIN_RATIO: f32 = 0.05;
/// Largest allowed split ratio.
pub const MAX_RATIO: f32 = 0.95;

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}+{}+{}", self.width, self.height, self.x, self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn split_covers_exactly() {
        let r = Rect::new(10, 20, 101, 51);
        let (a, b) = r.split(Axis::X, 0.5);
        assert_eq!(a.x, 10);
        assert_eq!(a.width + b.width, 101);
        assert_eq!(b.x, a.right());
        let (c, d) = r.split(Axis::Y, 0.3);
        assert_eq!(c.height + d.height, 51);
        assert_eq!(d.y, c.bottom());
    }

    #[test]
    fn split_ratio_is_clamped() {
        let r = Rect::new(0, 0, 100, 100);
        let (a, _) = r.split(Axis::X, -3.0);
        assert_eq!(a.width, 5);
        let (a, _) = r.split(Axis::X, f32::NAN);
        assert_eq!(a.width, 50);
    }

    #[test]
    fn weighted_split_tiles_area() {
        let r = Rect::new(0, 0, 1000, 10);
        let parts = r.split_weighted(Axis::X, &[1.0, 2.0, 1.0]);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].width, 250);
        assert_eq!(parts[1].width, 500);
        assert_eq!(parts[2].right(), 1000);
    }

    #[test]
    fn mirror_and_center() {
        let area = Rect::new(0, 0, 100, 100);
        let r = Rect::new(0, 0, 30, 20);
        assert_eq!(r.mirrored(&area, true, false), Rect::new(70, 0, 30, 20));
        assert_eq!(r.mirrored(&area, false, true), Rect::new(0, 80, 30, 20));
        assert_eq!(area.centered(50, 50), Rect::new(25, 25, 50, 50));
    }

    #[test]
    fn clamp_into_area() {
        let area = Rect::new(0, 0, 100, 100);
        assert_eq!(Rect::new(90, 90, 50, 50).clamped_into(&area), Rect::new(50, 50, 50, 50));
        assert_eq!(Rect::new(-10, 5, 500, 10).clamped_into(&area), Rect::new(0, 5, 100, 10));
    }

    #[test]
    fn intersection_works() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(5, 5, 10, 10);
        assert_eq!(a.intersection(&b), Some(Rect::new(5, 5, 5, 5)));
        assert_eq!(a.intersection(&Rect::new(10, 0, 5, 5)), None);
    }

    #[test]
    fn direction_parse_roundtrip() {
        for d in Direction::ALL {
            assert_eq!(d.to_string().parse::<Direction>().unwrap(), d);
        }
        assert!("sideways".parse::<Direction>().is_err());
    }

    proptest! {
        #[test]
        fn weighted_split_is_exact(x in -5000i32..5000, w in 0i32..8000, weights in proptest::collection::vec(0.01f32..10.0, 1..12)) {
            let r = Rect::new(x, 0, w, 100);
            let parts = r.split_weighted(Axis::X, &weights);
            prop_assert_eq!(parts.len(), weights.len());
            prop_assert_eq!(parts[0].x, x);
            prop_assert_eq!(parts.last().unwrap().right(), x + w);
            for pair in parts.windows(2) {
                prop_assert_eq!(pair[0].right(), pair[1].x);
                prop_assert!(pair[0].width >= 0);
            }
        }

        #[test]
        fn extreme_values_do_not_overflow(x in proptest::num::i32::ANY, w in proptest::num::i32::ANY, p in proptest::num::i32::ANY) {
            let r = Rect::new(x, x, w, w);
            let s = Sides::uniform(p);
            let _ = r.inset(s).outset(s).centered(w, w).clamped_into(&r).mirrored(&r, true, true);
            let _ = s.add(s).scale(1e9);
            let _ = (r.gap_towards(&r, Direction::Left), r.perpendicular_overlap(&r, Direction::Up), r.area(), r.center());
            let _ = r.split(Axis::X, 0.5);
            let _ = r.split_weighted(Axis::Y, &[1.0, 2.0]);
        }

        #[test]
        fn inset_never_negative(w in 0i32..100, h in 0i32..100, p in 0i32..200) {
            let r = Rect::new(0, 0, w, h).pad(p);
            prop_assert!(r.width >= 0 && r.height >= 0);
        }
    }
}

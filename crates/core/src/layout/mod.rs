//! Tiling layout algorithms.
//!
//! Every layout is a pure function from `(area, container count, parameters)` to a list of
//! rectangles, one per container. Containers that are not visible in the current layout (only
//! possible for the scrolling layout) get `None`.
//!
//! Layouts are always computed in "unflipped" space and mirrored afterwards, which keeps the
//! algorithms simple and makes resize/flip semantics consistent across all layouts.

mod custom;
mod resize;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use custom::{
    ColumnKind, ColumnSplit, CustomColumn, CustomLayout, CustomLayoutError, CustomParams, CustomRow, Orientation,
    Percent,
};
pub use resize::resize;

use crate::geometry::{Axis, Rect, sanitize_ratio};

/// A tiling layout.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Layout {
    /// Binary space partitioning (fibonacci spiral), alternating vertical and horizontal splits.
    #[default]
    Bsp,
    /// Equal width columns.
    Columns,
    /// Equal height rows.
    Rows,
    /// A main container on the left and a vertical stack on the right.
    VerticalStack,
    /// A main container on the right and a vertical stack on the left.
    RightMainVerticalStack,
    /// A main container on top and a horizontal stack below.
    HorizontalStack,
    /// Main container centred, one secondary on the left, a vertical stack on the right.
    UltrawideVerticalStack,
    /// A balanced grid.
    Grid,
    /// A horizontally scrolling strip of columns (PaperWM / niri style).
    Scrolling,
    /// A user defined layout, referenced by name (see `[layouts.<name>]`).
    Custom(String),
}

impl Layout {
    /// All built-in layouts, in the default `cycle-layout` order.
    pub const BUILTIN: [Self; 9] = [
        Self::Bsp,
        Self::Columns,
        Self::Rows,
        Self::VerticalStack,
        Self::RightMainVerticalStack,
        Self::HorizontalStack,
        Self::UltrawideVerticalStack,
        Self::Grid,
        Self::Scrolling,
    ];

    /// Canonical name of the layout as used in configuration files and commands.
    #[must_use]
    pub fn name(&self) -> Cow<'_, str> {
        match self {
            Self::Bsp => "bsp".into(),
            Self::Columns => "columns".into(),
            Self::Rows => "rows".into(),
            Self::VerticalStack => "vertical-stack".into(),
            Self::RightMainVerticalStack => "right-main-vertical-stack".into(),
            Self::HorizontalStack => "horizontal-stack".into(),
            Self::UltrawideVerticalStack => "ultrawide-vertical-stack".into(),
            Self::Grid => "grid".into(),
            Self::Scrolling => "scrolling".into(),
            Self::Custom(name) => format!("custom:{name}").into(),
        }
    }

    /// Whether resize commands have an effect on this layout.
    #[must_use]
    pub const fn supports_resize(&self) -> bool {
        !matches!(self, Self::Grid | Self::Scrolling)
    }
}

impl fmt::Display for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

impl FromStr for Layout {
    type Err = String;

    /// Parses a layout name. Accepts Tessera's kebab-case names as well as komorebi's
    /// PascalCase names (`BSP`, `VerticalStack`, ...). `custom:<name>` references a custom layout.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if let Some(name) = trimmed.strip_prefix("custom:") {
            let name = name.trim();
            if name.is_empty() {
                return Err("custom layout name must not be empty".into());
            }
            return Ok(Self::Custom(name.to_owned()));
        }
        let normalized: String =
            trimmed.chars().filter(|c| !matches!(c, '-' | '_' | ' ')).collect::<String>().to_ascii_lowercase();
        Ok(match normalized.as_str() {
            "bsp" => Self::Bsp,
            "columns" => Self::Columns,
            "rows" => Self::Rows,
            "verticalstack" => Self::VerticalStack,
            "rightmainverticalstack" => Self::RightMainVerticalStack,
            "horizontalstack" => Self::HorizontalStack,
            "ultrawideverticalstack" | "ultrawide" => Self::UltrawideVerticalStack,
            "grid" => Self::Grid,
            "scrolling" => Self::Scrolling,
            _ => {
                return Err(format!(
                    "unknown layout '{trimmed}' (expected one of: {}, or custom:<name>)",
                    Self::BUILTIN.iter().map(|l| l.name().into_owned()).collect::<Vec<_>>().join(", ")
                ));
            }
        })
    }
}

impl Serialize for Layout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.name())
    }
}

impl<'de> Deserialize<'de> for Layout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Layout {
    fn schema_name() -> Cow<'static, str> {
        "Layout".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Layout name: bsp, columns, rows, vertical-stack, right-main-vertical-stack, horizontal-stack, ultrawide-vertical-stack, grid, scrolling or custom:<name>",
            "anyOf": [
                { "enum": ["bsp", "columns", "rows", "vertical-stack", "right-main-vertical-stack", "horizontal-stack", "ultrawide-vertical-stack", "grid", "scrolling"] },
                { "pattern": "^custom:.+$" }
            ]
        })
    }
}

/// Mirroring applied to a layout after it has been computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Flip {
    /// Mirror left/right.
    pub horizontal: bool,
    /// Mirror top/bottom.
    pub vertical: bool,
}

/// The axis argument of `flip-layout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FlipAxis {
    /// Mirror left/right.
    Horizontal,
    /// Mirror top/bottom.
    Vertical,
    /// Mirror both left/right and top/bottom.
    HorizontalAndVertical,
}

impl Flip {
    /// Toggles the given axis (komorebi compatible: flipping twice restores the original).
    pub const fn toggle(&mut self, axis: FlipAxis) {
        match axis {
            FlipAxis::Horizontal => self.horizontal = !self.horizontal,
            FlipAxis::Vertical => self.vertical = !self.vertical,
            FlipAxis::HorizontalAndVertical => {
                self.horizontal = !self.horizontal;
                self.vertical = !self.vertical;
            }
        }
    }

    /// Combines two flips (an axis is mirrored if exactly one of them mirrors it).
    #[must_use]
    pub const fn xor(self, other: Self) -> Self {
        Self { horizontal: self.horizontal ^ other.horizontal, vertical: self.vertical ^ other.vertical }
    }
}

impl FlipAxis {
    /// Name as used by the command language, e.g. `horizontal-and-vertical`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::HorizontalAndVertical => "horizontal-and-vertical",
        }
    }
}

impl fmt::Display for FlipAxis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for FlipAxis {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().replace('_', "-").as_str() {
            "horizontal" | "h" | "x" => Ok(Self::Horizontal),
            "vertical" | "v" | "y" => Ok(Self::Vertical),
            "horizontal-and-vertical" | "horizontalandvertical" | "both" | "hv" => Ok(Self::HorizontalAndVertical),
            other => {
                Err(format!("invalid flip axis '{other}' (expected horizontal, vertical or horizontal-and-vertical)"))
            }
        }
    }
}

/// Adjustable proportions of a workspace layout. Every field has a sensible default, so an empty
/// value means "evenly balanced". Each layout family has its own field, and every custom layout
/// its own entry (by name), so that switching layouts does not distort the proportions of
/// another layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct LayoutParams {
    /// Fraction of the area used by the main container of stack layouts (and the primary
    /// container of a two-container ultrawide layout).
    pub main_ratio: f32,
    /// Split ratio for each BSP split (index = container index that is split off).
    pub splits: Vec<f32>,
    /// Relative widths of the columns of the `columns` layout.
    pub columns: Vec<f32>,
    /// Relative heights of the rows of the `rows` layout.
    pub rows: Vec<f32>,
    /// Relative sizes of the stack items of stack layouts (vertical, right-main, horizontal and
    /// the right column of ultrawide).
    pub stack: Vec<f32>,
    /// Relative widths of the three ultrawide columns `[secondary, primary, stack]`.
    pub ultrawide: Vec<f32>,
    /// The resize state of the custom layouts, by layout name (a layout without an entry is
    /// arranged as configured).
    pub custom: BTreeMap<String, CustomParams>,
    /// First visible container of the scrolling layout.
    pub scroll_offset: usize,
}

impl Default for LayoutParams {
    fn default() -> Self {
        Self {
            main_ratio: 0.5,
            splits: Vec::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            stack: Vec::new(),
            ultrawide: Vec::new(),
            custom: BTreeMap::new(),
            scroll_offset: 0,
        }
    }
}

impl LayoutParams {
    /// The resize state of the custom layout `name` (empty if it was not resized).
    #[must_use]
    pub fn custom_params(&self, name: &str) -> Cow<'_, CustomParams> {
        self.custom.get(name).map_or_else(|| Cow::Owned(CustomParams::default()), Cow::Borrowed)
    }

    /// Ratio of BSP split `i` (0.5 when unset).
    #[must_use]
    pub fn split(&self, i: usize) -> f32 {
        sanitize_ratio(self.splits.get(i).copied().unwrap_or(0.5))
    }

    /// The main ratio, clamped to a usable range.
    #[must_use]
    pub fn main(&self) -> f32 {
        sanitize_ratio(self.main_ratio)
    }

    /// `n` positive weights taken from `v` (1.0 for missing or invalid entries).
    #[must_use]
    pub fn weights(v: &[f32], n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| match v.get(i) {
                Some(w) if w.is_finite() && *w > 0.0 => *w,
                _ => 1.0,
            })
            .collect()
    }

    /// Column weights of the ultrawide layout: `[secondary, primary, stack]`.
    #[must_use]
    pub fn ultrawide_weights(&self) -> Vec<f32> {
        let defaults = [1.0, 2.0, 1.0];
        (0..3)
            .map(|i| match self.ultrawide.get(i) {
                Some(w) if w.is_finite() && *w > 0.0 => *w,
                _ => defaults[i],
            })
            .collect()
    }
}

/// Everything needed to arrange a workspace.
#[derive(Debug, Clone, Copy)]
pub struct LayoutContext<'a> {
    /// The layout to compute.
    pub layout: &'a Layout,
    /// Definition of the custom layout if `layout` is [`Layout::Custom`].
    pub custom: Option<&'a CustomLayout>,
    /// Area to distribute among the containers (the work area minus workspace padding).
    pub area: Rect,
    /// Number of containers to arrange.
    pub count: usize,
    /// Adjustable proportions of the workspace.
    pub params: &'a LayoutParams,
    /// Mirroring configured for the workspace.
    pub flip: Flip,
    /// Number of visible columns of the scrolling layout.
    pub scrolling_columns: usize,
}

impl LayoutContext<'_> {
    /// The flip that is effectively applied, including the implicit mirror of
    /// [`Layout::RightMainVerticalStack`].
    #[must_use]
    pub fn effective_flip(&self) -> Flip {
        if matches!(self.layout, Layout::RightMainVerticalStack) {
            self.flip.xor(Flip { horizontal: true, vertical: false })
        } else {
            self.flip
        }
    }
}

/// Computes one rectangle per container. The returned vector always has `ctx.count` entries.
#[must_use]
pub fn arrange(ctx: &LayoutContext<'_>) -> Vec<Option<Rect>> {
    let n = ctx.count;
    if n == 0 {
        return Vec::new();
    }
    let area = ctx.area;
    let raw: Vec<Option<Rect>> = match ctx.layout {
        Layout::Bsp => bsp(area, n, ctx.params).0.into_iter().map(Some).collect(),
        Layout::Columns => {
            area.split_weighted(Axis::X, &LayoutParams::weights(&ctx.params.columns, n)).into_iter().map(Some).collect()
        }
        Layout::Rows => {
            area.split_weighted(Axis::Y, &LayoutParams::weights(&ctx.params.rows, n)).into_iter().map(Some).collect()
        }
        Layout::VerticalStack | Layout::RightMainVerticalStack => {
            vertical_stack(area, n, ctx.params).into_iter().map(Some).collect()
        }
        Layout::HorizontalStack => horizontal_stack(area, n, ctx.params).into_iter().map(Some).collect(),
        Layout::UltrawideVerticalStack => ultrawide(area, n, ctx.params).into_iter().map(Some).collect(),
        Layout::Grid => grid(area, n).into_iter().map(Some).collect(),
        Layout::Scrolling => scrolling(area, n, ctx.params, ctx.scrolling_columns),
        Layout::Custom(name) => match ctx.custom.map(|c| c.arrange(area, n, &ctx.params.custom_params(name))) {
            // A custom layout must produce exactly one rectangle per container; anything else
            // (an invalid definition) falls back to BSP instead of hiding windows.
            Some(rects) if rects.len() == n => rects.into_iter().map(Some).collect(),
            _ => bsp(area, n, ctx.params).0.into_iter().map(Some).collect(),
        },
    };
    let flip = ctx.effective_flip();
    if !flip.horizontal && !flip.vertical {
        return raw;
    }
    raw.into_iter().map(|r| r.map(|r| r.mirrored(&area, flip.horizontal, flip.vertical))).collect()
}

/// Axis used by BSP split `i`.
#[must_use]
pub const fn bsp_axis(i: usize) -> Axis {
    if i.is_multiple_of(2) { Axis::X } else { Axis::Y }
}

/// BSP layout. Returns the container rectangles and, for every split `j`, the area that was split.
pub(crate) fn bsp(area: Rect, n: usize, params: &LayoutParams) -> (Vec<Rect>, Vec<Rect>) {
    let mut out = Vec::with_capacity(n);
    let mut split_areas = Vec::with_capacity(n.saturating_sub(1));
    let mut rest = area;
    for i in 0..n {
        if i + 1 == n {
            out.push(rest);
            break;
        }
        split_areas.push(rest);
        let (first, second) = rest.split(bsp_axis(i), params.split(i));
        out.push(first);
        rest = second;
    }
    (out, split_areas)
}

fn vertical_stack(area: Rect, n: usize, params: &LayoutParams) -> Vec<Rect> {
    if n == 1 {
        return vec![area];
    }
    let (main, stack) = area.split(Axis::X, params.main());
    let mut out = Vec::with_capacity(n);
    out.push(main);
    out.extend(stack.split_weighted(Axis::Y, &LayoutParams::weights(&params.stack, n - 1)));
    out
}

fn horizontal_stack(area: Rect, n: usize, params: &LayoutParams) -> Vec<Rect> {
    if n == 1 {
        return vec![area];
    }
    let (main, stack) = area.split(Axis::Y, params.main());
    let mut out = Vec::with_capacity(n);
    out.push(main);
    out.extend(stack.split_weighted(Axis::X, &LayoutParams::weights(&params.stack, n - 1)));
    out
}

/// Ultrawide vertical stack (komorebi compatible container order):
/// container 0 is the primary (centre), container 1 the secondary (left), the rest stack on the right.
fn ultrawide(area: Rect, n: usize, params: &LayoutParams) -> Vec<Rect> {
    match n {
        0 => Vec::new(),
        1 => vec![area],
        2 => {
            // Secondary on the left, primary on the right; `main_ratio` is the primary's share.
            let (secondary, primary) = area.split(Axis::X, 1.0 - params.main());
            vec![primary, secondary]
        }
        _ => {
            let cols = area.split_weighted(Axis::X, &params.ultrawide_weights());
            let mut out = Vec::with_capacity(n);
            out.push(cols[1]);
            out.push(cols[0]);
            out.extend(cols[2].split_weighted(Axis::Y, &LayoutParams::weights(&params.stack, n - 2)));
            out
        }
    }
}

/// Grid layout: `ceil(sqrt(n))` columns, filled column by column with as even a row count as
/// possible (later columns receive the extra rows).
fn grid(area: Rect, n: usize) -> Vec<Rect> {
    let cols = grid_columns(n);
    let mut out = Vec::with_capacity(n);
    let mut remaining = n;
    for (c, col) in area.split_even(Axis::X, cols).into_iter().enumerate() {
        let remaining_cols = cols - c;
        let rows = (remaining / remaining_cols).max(1).min(remaining);
        out.extend(col.split_even(Axis::Y, rows));
        remaining -= rows;
        if remaining == 0 {
            break;
        }
    }
    out
}

fn grid_columns(n: usize) -> usize {
    let mut c = 1;
    while c * c < n {
        c += 1;
    }
    c
}

/// Clamps the scroll offset so that `focused` is visible and the viewport is filled.
#[must_use]
pub fn clamp_scroll_offset(offset: usize, focused: usize, n: usize, columns: usize) -> usize {
    let columns = columns.max(1);
    if n <= columns {
        return 0;
    }
    let mut offset = offset.min(n - columns);
    if focused < offset {
        offset = focused;
    } else if focused >= offset + columns {
        offset = focused + 1 - columns;
    }
    offset.min(n - columns)
}

fn scrolling(area: Rect, n: usize, params: &LayoutParams, columns: usize) -> Vec<Option<Rect>> {
    let columns = columns.max(1);
    let visible = n.min(columns);
    let offset = params.scroll_offset.min(n - visible);
    let slots = area.split_even(Axis::X, visible);
    (0..n).map(|i| if i >= offset && i < offset + visible { slots.get(i - offset).copied() } else { None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ctx<'a>(layout: &'a Layout, params: &'a LayoutParams, n: usize) -> LayoutContext<'a> {
        LayoutContext {
            layout,
            custom: None,
            area: Rect::new(0, 0, 1000, 800),
            count: n,
            params,
            flip: Flip::default(),
            scrolling_columns: 2,
        }
    }

    fn all(v: Vec<Option<Rect>>) -> Vec<Rect> {
        v.into_iter().map(Option::unwrap).collect()
    }

    #[test]
    fn layout_names_roundtrip() {
        for l in Layout::BUILTIN {
            assert_eq!(l.name().parse::<Layout>().unwrap(), l);
        }
        assert_eq!("BSP".parse::<Layout>().unwrap(), Layout::Bsp);
        assert_eq!("VerticalStack".parse::<Layout>().unwrap(), Layout::VerticalStack);
        assert_eq!("UltrawideVerticalStack".parse::<Layout>().unwrap(), Layout::UltrawideVerticalStack);
        assert_eq!("custom:mine".parse::<Layout>().unwrap(), Layout::Custom("mine".into()));
        assert!("nonsense".parse::<Layout>().is_err());
        assert!("custom:".parse::<Layout>().is_err());
    }

    #[test]
    fn bsp_spiral() {
        let p = LayoutParams::default();
        let r = all(arrange(&ctx(&Layout::Bsp, &p, 4)));
        assert_eq!(r[0], Rect::new(0, 0, 500, 800));
        assert_eq!(r[1], Rect::new(500, 0, 500, 400));
        assert_eq!(r[2], Rect::new(500, 400, 250, 400));
        assert_eq!(r[3], Rect::new(750, 400, 250, 400));
    }

    #[test]
    fn single_window_fills_area_for_every_layout() {
        let p = LayoutParams::default();
        for l in Layout::BUILTIN {
            let r = all(arrange(&ctx(&l, &p, 1)));
            assert_eq!(r, vec![Rect::new(0, 0, 1000, 800)], "layout {l}");
        }
    }

    #[test]
    fn vertical_stack_and_right_main() {
        let p = LayoutParams::default();
        let r = all(arrange(&ctx(&Layout::VerticalStack, &p, 3)));
        assert_eq!(r[0], Rect::new(0, 0, 500, 800));
        assert_eq!(r[1], Rect::new(500, 0, 500, 400));
        assert_eq!(r[2], Rect::new(500, 400, 500, 400));
        let r = all(arrange(&ctx(&Layout::RightMainVerticalStack, &p, 3)));
        assert_eq!(r[0], Rect::new(500, 0, 500, 800));
        assert_eq!(r[1], Rect::new(0, 0, 500, 400));
    }

    #[test]
    fn horizontal_stack() {
        let p = LayoutParams::default();
        let r = all(arrange(&ctx(&Layout::HorizontalStack, &p, 3)));
        assert_eq!(r[0], Rect::new(0, 0, 1000, 400));
        assert_eq!(r[1], Rect::new(0, 400, 500, 400));
        assert_eq!(r[2], Rect::new(500, 400, 500, 400));
    }

    #[test]
    fn ultrawide_matches_komorebi_order() {
        let p = LayoutParams::default();
        let r = all(arrange(&ctx(&Layout::UltrawideVerticalStack, &p, 2)));
        assert_eq!(r[0], Rect::new(500, 0, 500, 800), "primary right");
        assert_eq!(r[1], Rect::new(0, 0, 500, 800), "secondary left");
        let r = all(arrange(&ctx(&Layout::UltrawideVerticalStack, &p, 4)));
        assert_eq!(r[0], Rect::new(250, 0, 500, 800));
        assert_eq!(r[1], Rect::new(0, 0, 250, 800));
        assert_eq!(r[2], Rect::new(750, 0, 250, 400));
        assert_eq!(r[3], Rect::new(750, 400, 250, 400));
    }

    #[test]
    fn grid_distribution() {
        let p = LayoutParams::default();
        let r = all(arrange(&ctx(&Layout::Grid, &p, 5)));
        assert_eq!(r.len(), 5);
        // 3 columns: 1, 2, 2 rows
        assert_eq!(r[0].height, 800);
        assert_eq!(r[1].height, 400);
        assert_eq!(r[4].height, 400);
        let r = all(arrange(&ctx(&Layout::Grid, &p, 4)));
        assert!(r.iter().all(|x| x.width == 500 && x.height == 400));
    }

    #[test]
    fn scrolling_hides_offscreen_columns() {
        let p = LayoutParams { scroll_offset: 1, ..LayoutParams::default() };
        let r = arrange(&ctx(&Layout::Scrolling, &p, 4));
        assert_eq!(r[0], None);
        assert_eq!(r[1], Some(Rect::new(0, 0, 500, 800)));
        assert_eq!(r[2], Some(Rect::new(500, 0, 500, 800)));
        assert_eq!(r[3], None);
        assert_eq!(clamp_scroll_offset(0, 3, 4, 2), 2);
        assert_eq!(clamp_scroll_offset(2, 0, 4, 2), 0);
        assert_eq!(clamp_scroll_offset(5, 1, 4, 2), 1);
        assert_eq!(clamp_scroll_offset(3, 0, 1, 2), 0);
    }

    #[test]
    fn flip_mirrors() {
        let p = LayoutParams::default();
        let mut c = ctx(&Layout::Columns, &p, 2);
        c.flip = Flip { horizontal: true, vertical: false };
        let r = all(arrange(&c));
        assert_eq!(r[0], Rect::new(500, 0, 500, 800));
        assert_eq!(r[1], Rect::new(0, 0, 500, 800));
    }

    #[test]
    fn missing_custom_definition_falls_back_to_bsp() {
        let p = LayoutParams::default();
        let l = Layout::Custom("x".into());
        let r = all(arrange(&ctx(&l, &p, 2)));
        assert_eq!(r[0], Rect::new(0, 0, 500, 800));
    }

    #[test]
    fn flip_axis_parse() {
        assert_eq!("horizontal-and-vertical".parse::<FlipAxis>().unwrap(), FlipAxis::HorizontalAndVertical);
        assert_eq!(
            "HorizontalAndVertical".to_ascii_lowercase().parse::<FlipAxis>().unwrap(),
            FlipAxis::HorizontalAndVertical
        );
        let mut f = Flip::default();
        f.toggle(FlipAxis::Horizontal);
        f.toggle(FlipAxis::Horizontal);
        assert_eq!(f, Flip::default());
    }

    fn layouts() -> impl Strategy<Value = Layout> {
        prop::sample::select(Layout::BUILTIN.to_vec())
    }

    proptest! {
        /// Visible rectangles never overlap, stay inside the area and (for non-scrolling layouts)
        /// cover it completely.
        #[test]
        fn layouts_tile_area(layout in layouts(), n in 1usize..14, w in 200i32..4000, h in 200i32..3000,
                             ratio in 0.0f32..1.0, flip_h: bool, flip_v: bool, focused in 0usize..14) {
            let params = LayoutParams { main_ratio: ratio, splits: vec![ratio; 3], ..LayoutParams::default() };
            let area = Rect::new(-1920, 0, w, h);
            let ctx = LayoutContext { layout: &layout, custom: None, area, count: n, params: &params,
                flip: Flip { horizontal: flip_h, vertical: flip_v }, scrolling_columns: 3 };
            let _ = focused;
            let rects = arrange(&ctx);
            prop_assert_eq!(rects.len(), n);
            let visible: Vec<Rect> = rects.iter().flatten().copied().collect();
            prop_assert!(!visible.is_empty());
            let mut total = 0i64;
            for (i, a) in visible.iter().enumerate() {
                prop_assert!(a.x >= area.x && a.y >= area.y && a.right() <= area.right() && a.bottom() <= area.bottom(), "{a:?} outside {area:?}");
                total += a.area();
                for b in visible.iter().skip(i + 1) {
                    prop_assert_eq!(a.intersection_area(b), 0, "{:?} overlaps {:?}", a, b);
                }
            }
            prop_assert_eq!(total, area.area());
        }
    }
}

//! Custom layouts made of columns (left to right) or rows (top to bottom). The column model is
//! compatible with komorebi's custom layouts; rows are the same model with the axes swapped (for
//! monitors in portrait orientation).
//!
//! Exactly one column or row is the *primary* one (it receives container 0), *secondary* ones
//! receive a fixed number of containers (their capacity) and at most one *tertiary* one receives
//! all remaining containers. Columns and rows without containers are collapsed and their size is
//! redistributed.
//!
//! Columns and rows share one implementation: both are turned into a list of tracks along an axis
//! (`x` for columns, `y` for rows), so the two cannot drift apart.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::geometry::{Axis, Rect};

/// The role of a column or row in a custom layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ColumnKind {
    /// The column or row that receives the first container (exactly one per layout).
    Primary,
    /// A column or row that receives a fixed number of containers (its capacity).
    Secondary,
    /// The column or row that receives all remaining containers (at most one per layout).
    Tertiary,
}

/// How the containers inside a column or row are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ColumnSplit {
    /// Containers are stacked on top of each other (horizontal dividers).
    #[default]
    Horizontal,
    /// Containers are placed side by side (vertical dividers).
    Vertical,
}

impl ColumnSplit {
    /// The axis along which the containers are placed.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Horizontal => Axis::Y,
            Self::Vertical => Axis::X,
        }
    }
}

/// The default split of a row: containers side by side.
const fn row_split() -> ColumnSplit {
    ColumnSplit::Vertical
}

/// One column of a custom layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomColumn {
    /// Role of the column.
    pub kind: ColumnKind,
    /// Width in percent of the work area. Columns without a width share the remaining space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// Number of containers a secondary column holds (default 1). Ignored for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<usize>,
    /// How the containers inside the column are arranged (default: on top of each other).
    #[serde(default)]
    pub split: ColumnSplit,
}

/// One row of a custom layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomRow {
    /// Role of the row.
    pub kind: ColumnKind,
    /// Height in percent of the work area. Rows without a height share the remaining space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    /// Number of containers a secondary row holds (default 1). Ignored for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<usize>,
    /// How the containers inside the row are arranged (default: side by side).
    #[serde(default = "row_split")]
    pub split: ColumnSplit,
}

/// The resize state of one custom layout. Empty lists mean "as configured".
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CustomParams {
    /// Resize factors of the columns or rows (index = column or row of the definition; 1.0 when
    /// unset).
    pub tracks: Vec<f32>,
    /// Relative sizes of the containers inside a column or row (index = container; 1.0 when
    /// unset).
    pub cells: Vec<f32>,
}

/// A user defined layout of columns or rows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomLayout {
    /// The columns, left to right. A layout has either `columns` or `rows`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<CustomColumn>,
    /// The rows, top to bottom (for a monitor in portrait orientation). A layout has either
    /// `columns` or `rows`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<CustomRow>,
}

/// Whether a custom layout is made of columns or of rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// Columns, left to right.
    Columns,
    /// Rows, top to bottom.
    Rows,
}

impl Orientation {
    /// The axis along which the columns or rows follow each other.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Columns => Axis::X,
            Self::Rows => Axis::Y,
        }
    }

    /// The name of one column or row: `column` or `row`.
    #[must_use]
    pub const fn track(self) -> &'static str {
        match self {
            Self::Columns => "column",
            Self::Rows => "row",
        }
    }

    /// The name of the size of a column or row: `width` or `height`.
    #[must_use]
    pub const fn size(self) -> &'static str {
        match self {
            Self::Columns => "width",
            Self::Rows => "height",
        }
    }
}

impl fmt::Display for Orientation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.track())
    }
}

/// Validation errors of a custom layout definition.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CustomLayoutError {
    /// The layout has neither columns nor rows.
    #[error("a custom layout needs at least one column or row")]
    NoColumns,
    /// The layout has both columns and rows.
    #[error("a custom layout has either columns or rows, not both")]
    ColumnsAndRows,
    /// The layout does not have exactly one primary column or row (number found).
    #[error("a custom layout needs exactly one primary {0} (found {1})")]
    PrimaryCount(Orientation, usize),
    /// The layout has more than one tertiary column or row (number found).
    #[error("a custom layout may have at most one tertiary {0} (found {1})")]
    TertiaryCount(Orientation, usize),
    /// The column or row with this index has a width or height outside `1..=100` percent.
    #[error("{0} {1} has an invalid {size} (must be between 1 and 100 percent)", size = .0.size())]
    InvalidSize(Orientation, usize),
    /// The secondary column or row with this index has a capacity of 0.
    #[error("{0} {1} has a capacity of 0")]
    ZeroCapacity(Orientation, usize),
    /// The explicit widths or heights add up to more than 100 percent.
    #[error("the explicit {0} {size}s add up to more than 100 percent ({1})", size = .0.size())]
    SizeOverflow(Orientation, Percent),
}

/// A percentage used in error messages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Percent(pub f32);

impl Eq for Percent {}

impl fmt::Display for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.1}%", self.0)
    }
}

/// A column or row, independent of the axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Track {
    pub kind: ColumnKind,
    /// Width or height in percent.
    pub size: Option<f32>,
    pub capacity: Option<usize>,
    pub split: ColumnSplit,
}

impl From<&CustomColumn> for Track {
    fn from(c: &CustomColumn) -> Self {
        Self { kind: c.kind, size: c.width, capacity: c.capacity, split: c.split }
    }
}

impl From<&CustomRow> for Track {
    fn from(r: &CustomRow) -> Self {
        Self { kind: r.kind, size: r.height, capacity: r.capacity, split: r.split }
    }
}

/// How `n` containers are placed in the tracks of a layout.
#[derive(Debug, Clone)]
pub(super) struct Plan {
    /// The axis along which the tracks follow each other.
    pub axis: Axis,
    pub tracks: Vec<Track>,
    /// Tracks that receive containers, in their order along the axis.
    pub used: Vec<usize>,
    /// Base weight of every used track (same order as `used`): its size in percent.
    pub base: Vec<f32>,
    /// Container indices of every track (empty for collapsed tracks).
    pub cells: Vec<Vec<usize>>,
    /// Track and position inside the track of every container.
    pub owner: Vec<(usize, usize)>,
}

/// A positive, finite weight of `v` at `i` (1.0 otherwise).
fn factor(v: &[f32], i: usize) -> f32 {
    match v.get(i) {
        Some(w) if w.is_finite() && *w > 0.0 => *w,
        _ => 1.0,
    }
}

impl Plan {
    /// Effective weights of the used tracks: the base weight times the resize factor.
    pub fn track_weights(&self, params: &CustomParams) -> Vec<f32> {
        self.used.iter().zip(&self.base).map(|(t, b)| b * factor(&params.tracks, *t)).collect()
    }

    /// Weights of the containers inside track `t`.
    pub fn cell_weights(&self, t: usize, params: &CustomParams) -> Vec<f32> {
        self.cells[t].iter().map(|c| factor(&params.cells, *c)).collect()
    }

    /// The rectangle of every used track (same order as `used`).
    pub fn track_rects(&self, area: Rect, params: &CustomParams) -> Vec<Rect> {
        area.split_weighted(self.axis, &self.track_weights(params))
    }
}

impl CustomLayout {
    /// A layout of these columns.
    #[must_use]
    pub const fn with_columns(columns: Vec<CustomColumn>) -> Self {
        Self { columns, rows: Vec::new() }
    }

    /// A layout of these rows.
    #[must_use]
    pub const fn with_rows(rows: Vec<CustomRow>) -> Self {
        Self { columns: Vec::new(), rows }
    }

    /// Whether the layout is made of columns or rows (columns if it has columns).
    #[must_use]
    pub const fn orientation(&self) -> Orientation {
        if self.columns.is_empty() && !self.rows.is_empty() { Orientation::Rows } else { Orientation::Columns }
    }

    /// The columns or rows, independent of the axis.
    pub(super) fn tracks(&self) -> Vec<Track> {
        match self.orientation() {
            Orientation::Columns => self.columns.iter().map(Track::from).collect(),
            Orientation::Rows => self.rows.iter().map(Track::from).collect(),
        }
    }

    /// Checks the structural invariants of the layout.
    pub fn validate(&self) -> Result<(), CustomLayoutError> {
        if !self.columns.is_empty() && !self.rows.is_empty() {
            return Err(CustomLayoutError::ColumnsAndRows);
        }
        let o = self.orientation();
        let tracks = self.tracks();
        if tracks.is_empty() {
            return Err(CustomLayoutError::NoColumns);
        }
        let primaries = tracks.iter().filter(|c| c.kind == ColumnKind::Primary).count();
        if primaries != 1 {
            return Err(CustomLayoutError::PrimaryCount(o, primaries));
        }
        let tertiaries = tracks.iter().filter(|c| c.kind == ColumnKind::Tertiary).count();
        if tertiaries > 1 {
            return Err(CustomLayoutError::TertiaryCount(o, tertiaries));
        }
        let mut sum = 0.0;
        for (i, c) in tracks.iter().enumerate() {
            if let Some(w) = c.size {
                if !w.is_finite() || !(1.0..=100.0).contains(&w) {
                    return Err(CustomLayoutError::InvalidSize(o, i));
                }
                sum += w;
            }
            if c.kind == ColumnKind::Secondary && c.capacity == Some(0) {
                return Err(CustomLayoutError::ZeroCapacity(o, i));
            }
        }
        if sum > 100.0 + f32::EPSILON {
            return Err(CustomLayoutError::SizeOverflow(o, Percent(sum)));
        }
        Ok(())
    }

    /// Number of containers assigned to each track for `n` containers.
    fn distribute(tracks: &[Track], n: usize) -> Vec<usize> {
        let mut counts = vec![0usize; tracks.len()];
        let mut remaining = n;
        let primary = tracks.iter().position(|c| c.kind == ColumnKind::Primary).unwrap_or(0);
        if remaining > 0 && !tracks.is_empty() {
            counts[primary] = 1;
            remaining -= 1;
        }
        for (i, c) in tracks.iter().enumerate() {
            if remaining == 0 {
                break;
            }
            if c.kind == ColumnKind::Secondary {
                let take = c.capacity.unwrap_or(1).max(1).min(remaining);
                counts[i] = take;
                remaining -= take;
            }
        }
        if remaining > 0 && !tracks.is_empty() {
            // Overflow goes to the tertiary track, else the last non-primary track, else primary.
            let target = tracks
                .iter()
                .position(|c| c.kind == ColumnKind::Tertiary)
                .or_else(|| tracks.iter().rposition(|c| c.kind != ColumnKind::Primary))
                .unwrap_or(primary);
            counts[target] += remaining;
        }
        counts
    }

    /// How `n` containers are placed. Container order: primary first, then the secondary tracks
    /// in their order, then the tertiary track.
    pub(super) fn plan(&self, n: usize) -> Plan {
        let tracks = self.tracks();
        let axis = self.orientation().axis();
        let counts = Self::distribute(&tracks, n);
        let used: Vec<usize> = (0..tracks.len()).filter(|i| counts[*i] > 0).collect();

        let explicit: f32 = used.iter().filter_map(|i| tracks[*i].size).sum();
        let implicit = used.iter().filter(|i| tracks[**i].size.is_none()).count();
        let share = if implicit > 0 { ((100.0 - explicit) / implicit as f32).max(5.0) } else { 0.0 };
        let base: Vec<f32> = used.iter().map(|i| tracks[*i].size.unwrap_or(share).max(1.0)).collect();

        let mut order: Vec<usize> = Vec::with_capacity(tracks.len());
        order.extend(tracks.iter().position(|c| c.kind == ColumnKind::Primary));
        order.extend((0..tracks.len()).filter(|i| tracks[*i].kind == ColumnKind::Secondary));
        order.extend((0..tracks.len()).filter(|i| tracks[*i].kind == ColumnKind::Tertiary));

        let mut cells: Vec<Vec<usize>> = vec![Vec::new(); tracks.len()];
        let mut owner = Vec::with_capacity(n);
        for t in order {
            for pos in 0..counts[t] {
                if owner.len() == n {
                    break;
                }
                cells[t].push(owner.len());
                owner.push((t, pos));
            }
        }
        Plan { axis, tracks, used, base, cells, owner }
    }

    /// Arranges `n` containers with the resize factors of `params`. The result is in container
    /// order (primary first, then the secondary tracks in their order, then the tertiary one).
    #[must_use]
    pub fn arrange(&self, area: Rect, n: usize, params: &CustomParams) -> Vec<Rect> {
        if n == 0 {
            return Vec::new();
        }
        let plan = self.plan(n);
        if plan.tracks.is_empty() {
            return Vec::new();
        }
        let track_rects = plan.track_rects(area, params);
        let mut out = vec![Rect::default(); plan.owner.len()];
        for (slot, t) in plan.used.iter().enumerate() {
            let rects = track_rects[slot].split_weighted(plan.tracks[*t].split.axis(), &plan.cell_weights(*t, params));
            for (c, r) in plan.cells[*t].iter().zip(rects) {
                out[*c] = r;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn col(kind: ColumnKind, width: Option<f32>, capacity: Option<usize>) -> CustomColumn {
        CustomColumn { kind, width, capacity, split: ColumnSplit::Horizontal }
    }

    fn row(kind: ColumnKind, height: Option<f32>, capacity: Option<usize>) -> CustomRow {
        CustomRow { kind, height, capacity, split: ColumnSplit::Vertical }
    }

    fn sample() -> CustomLayout {
        CustomLayout::with_columns(vec![
            col(ColumnKind::Secondary, Some(25.0), Some(1)),
            col(ColumnKind::Primary, Some(50.0), None),
            col(ColumnKind::Tertiary, None, None),
        ])
    }

    /// [`sample`] with the axes swapped.
    fn sample_rows() -> CustomLayout {
        CustomLayout::with_rows(vec![
            row(ColumnKind::Secondary, Some(25.0), Some(1)),
            row(ColumnKind::Primary, Some(50.0), None),
            row(ColumnKind::Tertiary, None, None),
        ])
    }

    fn arrange(layout: &CustomLayout, area: Rect, n: usize) -> Vec<Rect> {
        layout.arrange(area, n, &CustomParams::default())
    }

    #[test]
    fn validates() {
        assert!(sample().validate().is_ok());
        assert_eq!(CustomLayout::default().validate(), Err(CustomLayoutError::NoColumns));
        let two_primary = CustomLayout::with_columns(vec![
            col(ColumnKind::Primary, None, None),
            col(ColumnKind::Primary, None, None),
        ]);
        assert_eq!(two_primary.validate(), Err(CustomLayoutError::PrimaryCount(Orientation::Columns, 2)));
        let overflow = CustomLayout::with_columns(vec![
            col(ColumnKind::Primary, Some(80.0), None),
            col(ColumnKind::Tertiary, Some(30.0), None),
        ]);
        assert!(matches!(overflow.validate(), Err(CustomLayoutError::SizeOverflow(Orientation::Columns, _))));
    }

    #[test]
    fn validates_rows() {
        assert!(sample_rows().validate().is_ok());
        let two_primary =
            CustomLayout::with_rows(vec![row(ColumnKind::Primary, None, None), row(ColumnKind::Primary, None, None)]);
        let e = two_primary.validate();
        assert_eq!(e, Err(CustomLayoutError::PrimaryCount(Orientation::Rows, 2)));
        assert_eq!(e.unwrap_err().to_string(), "a custom layout needs exactly one primary row (found 2)");
        let two_tertiary = CustomLayout::with_rows(vec![
            row(ColumnKind::Primary, None, None),
            row(ColumnKind::Tertiary, None, None),
            row(ColumnKind::Tertiary, None, None),
        ]);
        assert_eq!(two_tertiary.validate(), Err(CustomLayoutError::TertiaryCount(Orientation::Rows, 2)));
        let overflow = CustomLayout::with_rows(vec![
            row(ColumnKind::Primary, Some(80.0), None),
            row(ColumnKind::Tertiary, Some(30.0), None),
        ]);
        let e = overflow.validate().unwrap_err();
        assert!(matches!(e, CustomLayoutError::SizeOverflow(Orientation::Rows, _)));
        assert_eq!(e.to_string(), "the explicit row heights add up to more than 100 percent (110.0%)");
        let bad_height = CustomLayout::with_rows(vec![row(ColumnKind::Primary, Some(0.5), None)]);
        let e = bad_height.validate().unwrap_err();
        assert_eq!(e, CustomLayoutError::InvalidSize(Orientation::Rows, 0));
        assert_eq!(e.to_string(), "row 0 has an invalid height (must be between 1 and 100 percent)");
        let zero = CustomLayout::with_rows(vec![
            row(ColumnKind::Primary, None, None),
            row(ColumnKind::Secondary, None, Some(0)),
        ]);
        assert_eq!(zero.validate(), Err(CustomLayoutError::ZeroCapacity(Orientation::Rows, 1)));
        let both = CustomLayout { columns: sample().columns, rows: sample_rows().rows };
        assert_eq!(both.validate(), Err(CustomLayoutError::ColumnsAndRows));
        let bad_width = CustomLayout::with_columns(vec![col(ColumnKind::Primary, Some(101.0), None)]);
        assert_eq!(
            bad_width.validate().unwrap_err().to_string(),
            "column 0 has an invalid width (must be between 1 and 100 percent)"
        );
    }

    #[test]
    fn single_container_fills_area() {
        let area = Rect::new(0, 0, 1000, 500);
        assert_eq!(arrange(&sample(), area, 1), vec![area]);
        assert_eq!(arrange(&sample_rows(), area, 1), vec![area]);
    }

    #[test]
    fn three_columns() {
        let area = Rect::new(0, 0, 1000, 500);
        let r = arrange(&sample(), area, 4);
        assert_eq!(r.len(), 4);
        assert_eq!(r[0], Rect::new(250, 0, 500, 500), "primary in the middle");
        assert_eq!(r[1], Rect::new(0, 0, 250, 500), "secondary on the left");
        assert_eq!(r[2], Rect::new(750, 0, 250, 250));
        assert_eq!(r[3], Rect::new(750, 250, 250, 250));
    }

    #[test]
    fn three_rows() {
        let area = Rect::new(0, 0, 500, 1000);
        let r = arrange(&sample_rows(), area, 4);
        assert_eq!(r.len(), 4);
        assert_eq!(r[0], Rect::new(0, 250, 500, 500), "primary in the middle");
        assert_eq!(r[1], Rect::new(0, 0, 500, 250), "secondary on top");
        assert_eq!(r[2], Rect::new(0, 750, 250, 250), "tertiary side by side by default");
        assert_eq!(r[3], Rect::new(250, 750, 250, 250));
    }

    #[test]
    fn rows_split_horizontal_stacks_inside_the_row() {
        let mut layout = sample_rows();
        layout.rows[2].split = ColumnSplit::Horizontal;
        let r = arrange(&layout, Rect::new(0, 0, 500, 1000), 4);
        assert_eq!(r[2], Rect::new(0, 750, 500, 125));
        assert_eq!(r[3], Rect::new(0, 875, 500, 125));
    }

    #[test]
    fn the_example_of_the_documentation() {
        let json = r#"{ "rows": [
            { "kind": "primary", "height": 50 },
            { "kind": "secondary", "height": 25, "capacity": 2, "split": "vertical" },
            { "kind": "tertiary" }
        ] }"#;
        let layout: CustomLayout = serde_json::from_str(json).unwrap();
        assert!(layout.validate().is_ok());
        assert_eq!(layout.orientation(), Orientation::Rows);
        assert_eq!(layout.rows[2].split, ColumnSplit::Vertical, "rows default to side by side");
        let r = arrange(&layout, Rect::new(0, 0, 1080, 1920), 5);
        assert_eq!(r[0], Rect::new(0, 0, 1080, 960));
        assert_eq!(r[1], Rect::new(0, 960, 540, 480));
        assert_eq!(r[2], Rect::new(540, 960, 540, 480));
        assert_eq!(r[3], Rect::new(0, 1440, 540, 480));
        assert_eq!(r[4], Rect::new(540, 1440, 540, 480));
        let columns: CustomLayout = serde_json::from_str(r#"{ "columns": [{ "kind": "primary" }] }"#).unwrap();
        assert_eq!(columns.columns[0].split, ColumnSplit::Horizontal, "columns default to on top of each other");
        assert!(serde_json::from_str::<CustomLayout>(r#"{ "rows": [{ "kind": "primary", "width": 50 }] }"#).is_err());
        // Only the used key is written.
        assert_eq!(serde_json::to_value(&layout).unwrap().as_object().unwrap().len(), 1);
    }

    #[test]
    fn collapsed_rows_give_their_height_away() {
        let r = arrange(&sample_rows(), Rect::new(0, 0, 500, 1000), 2);
        // Primary (50) and secondary (25): the tertiary row is collapsed.
        assert_eq!(r[1], Rect::new(0, 0, 500, 333));
        assert_eq!(r[0], Rect::new(0, 333, 500, 667));
    }

    #[test]
    fn overflow_without_tertiary() {
        let layout = CustomLayout::with_columns(vec![
            col(ColumnKind::Primary, None, None),
            col(ColumnKind::Secondary, None, Some(1)),
        ]);
        let r = arrange(&layout, Rect::new(0, 0, 100, 100), 3);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1].height + r[2].height, 100);
    }

    #[test]
    fn overflow_without_tertiary_rows() {
        let layout = CustomLayout::with_rows(vec![
            row(ColumnKind::Primary, None, None),
            row(ColumnKind::Secondary, None, Some(1)),
        ]);
        let r = arrange(&layout, Rect::new(0, 0, 100, 100), 3);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1].width + r[2].width, 100);
        assert_eq!(r[1].y, 50);
    }

    #[test]
    fn rows_mirror_columns() {
        // The same layout as columns and as rows gives transposed rectangles (when the splits are
        // transposed too).
        let transpose = |r: Rect| Rect::new(r.y, r.x, r.height, r.width);
        for n in 1..9 {
            let cols = arrange(&sample(), Rect::new(0, 0, 1000, 600), n);
            let rows = arrange(&sample_rows(), Rect::new(0, 0, 600, 1000), n);
            assert_eq!(rows, cols.into_iter().map(transpose).collect::<Vec<_>>(), "{n} containers");
        }
    }

    #[test]
    fn resize_factors_scale_tracks_and_cells() {
        let params = CustomParams { tracks: vec![1.0, 1.0, 2.0], cells: vec![1.0, 1.0, 3.0, 1.0] };
        let r = sample_rows().arrange(Rect::new(0, 0, 400, 1000), 4, &params);
        // Base 25 / 50 / 25, the tertiary row doubled: 20 % / 40 % / 40 %.
        assert_eq!(r[1].height, 200);
        assert_eq!(r[0].height, 400);
        assert_eq!(r[2], Rect::new(0, 600, 300, 400));
        assert_eq!(r[3], Rect::new(300, 600, 100, 400));
    }

    /// A random layout of columns or rows: a primary track, up to four secondary tracks and maybe a
    /// tertiary one in random order, with random sizes, capacities and splits.
    fn layouts() -> impl Strategy<Value = CustomLayout> {
        let track = (
            prop_oneof![Just(None), (1.0f32..16.0).prop_map(Some)],
            prop_oneof![Just(None), (1usize..4).prop_map(Some)],
            any::<bool>(),
        );
        (
            any::<bool>(),
            any::<bool>(),
            proptest::collection::vec(track.clone(), 1..=6),
            any::<prop::sample::Index>(),
            any::<prop::sample::Index>(),
        )
            .prop_map(|(rows, tertiary, specs, primary, tertiary_at)| {
                let len = specs.len();
                let primary = primary.index(len);
                let tertiary_at = tertiary_at.index(len);
                let kinds: Vec<ColumnKind> = (0..len)
                    .map(|i| {
                        if i == primary {
                            ColumnKind::Primary
                        } else if tertiary && i == tertiary_at {
                            ColumnKind::Tertiary
                        } else {
                            ColumnKind::Secondary
                        }
                    })
                    .collect();
                let split = |v: bool| if v { ColumnSplit::Vertical } else { ColumnSplit::Horizontal };
                if rows {
                    CustomLayout::with_rows(
                        specs
                            .iter()
                            .zip(&kinds)
                            .map(|((size, capacity, s), kind)| CustomRow {
                                kind: *kind,
                                height: *size,
                                capacity: *capacity,
                                split: split(*s),
                            })
                            .collect(),
                    )
                } else {
                    CustomLayout::with_columns(
                        specs
                            .iter()
                            .zip(&kinds)
                            .map(|((size, capacity, s), kind)| CustomColumn {
                                kind: *kind,
                                width: *size,
                                capacity: *capacity,
                                split: split(*s),
                            })
                            .collect(),
                    )
                }
            })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20_000))]

        /// Random column and row layouts (all valid: at most six sizes of up to 16 percent) with
        /// random resize factors tile the area: one rectangle per container, inside the area,
        /// without overlap and without a gap.
        #[test]
        fn random_layouts_tile_area(layout in layouts(), n in 1usize..16, w in 100i32..4000, h in 100i32..4000,
                                    tracks in proptest::collection::vec(0.05f32..20.0, 0..7),
                                    cells in proptest::collection::vec(0.05f32..20.0, 0..16)) {
            prop_assert!(layout.validate().is_ok(), "{layout:?}");
            let params = CustomParams { tracks, cells };
            let area = Rect::new(-1080, 40, w, h);
            let rects = layout.arrange(area, n, &params);
            prop_assert_eq!(rects.len(), n);
            let mut total = 0i64;
            for (i, a) in rects.iter().enumerate() {
                prop_assert!(a.x >= area.x && a.y >= area.y && a.right() <= area.right() && a.bottom() <= area.bottom(), "{a:?} outside {area:?}");
                total += a.area();
                for b in rects.iter().skip(i + 1) {
                    prop_assert_eq!(a.intersection_area(b), 0, "{:?} overlaps {:?}", a, b);
                }
            }
            prop_assert_eq!(total, area.area());
            // The primary container is in the primary track.
            let plan = layout.plan(n);
            prop_assert_eq!(plan.tracks[plan.owner[0].0].kind, ColumnKind::Primary);
        }
    }

    include!("tests_p1v12.rs");
}

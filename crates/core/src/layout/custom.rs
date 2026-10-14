//! Column based custom layouts (compatible with komorebi's custom layout model).
//!
//! A custom layout is a list of columns, left to right. Exactly one column is the *primary*
//! column (it receives container 0), *secondary* columns receive a fixed number of containers
//! (their capacity) and at most one *tertiary* column receives all remaining containers.
//! Columns without containers are collapsed and their width is redistributed.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::geometry::{Axis, Rect};

/// The role of a column in a custom layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ColumnKind {
    /// The column that receives the first container (exactly one per layout).
    Primary,
    /// A column that receives a fixed number of containers (its capacity).
    Secondary,
    /// The column that receives all remaining containers (at most one per layout).
    Tertiary,
}

/// How the containers inside a column are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ColumnSplit {
    /// Containers are stacked on top of each other (horizontal dividers).
    #[default]
    Horizontal,
    /// Containers are placed side by side (vertical dividers).
    Vertical,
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
    /// How the containers inside the column are arranged.
    #[serde(default)]
    pub split: ColumnSplit,
}

/// A user defined column layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomLayout {
    /// The columns, left to right.
    pub columns: Vec<CustomColumn>,
}

/// Validation errors of a custom layout definition.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CustomLayoutError {
    /// The layout has no columns.
    #[error("a custom layout needs at least one column")]
    NoColumns,
    /// The layout does not have exactly one primary column (number found).
    #[error("a custom layout needs exactly one primary column (found {0})")]
    PrimaryCount(usize),
    /// The layout has more than one tertiary column (number found).
    #[error("a custom layout may have at most one tertiary column (found {0})")]
    TertiaryCount(usize),
    /// The column with this index has a width outside `1..=100` percent.
    #[error("column {0} has an invalid width (must be between 1 and 100 percent)")]
    InvalidWidth(usize),
    /// The secondary column with this index has a capacity of 0.
    #[error("column {0} has a capacity of 0")]
    ZeroCapacity(usize),
    /// The explicit column widths add up to more than 100 percent.
    #[error("the explicit column widths add up to more than 100 percent ({0})")]
    WidthOverflow(Percent),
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

impl CustomLayout {
    /// Checks the structural invariants of the layout.
    pub fn validate(&self) -> Result<(), CustomLayoutError> {
        if self.columns.is_empty() {
            return Err(CustomLayoutError::NoColumns);
        }
        let primaries = self.columns.iter().filter(|c| c.kind == ColumnKind::Primary).count();
        if primaries != 1 {
            return Err(CustomLayoutError::PrimaryCount(primaries));
        }
        let tertiaries = self.columns.iter().filter(|c| c.kind == ColumnKind::Tertiary).count();
        if tertiaries > 1 {
            return Err(CustomLayoutError::TertiaryCount(tertiaries));
        }
        let mut sum = 0.0;
        for (i, c) in self.columns.iter().enumerate() {
            if let Some(w) = c.width {
                if !w.is_finite() || !(1.0..=100.0).contains(&w) {
                    return Err(CustomLayoutError::InvalidWidth(i));
                }
                sum += w;
            }
            if c.kind == ColumnKind::Secondary && c.capacity == Some(0) {
                return Err(CustomLayoutError::ZeroCapacity(i));
            }
        }
        if sum > 100.0 + f32::EPSILON {
            return Err(CustomLayoutError::WidthOverflow(Percent(sum)));
        }
        Ok(())
    }

    /// Number of containers assigned to each column for `n` containers.
    fn distribute(&self, n: usize) -> Vec<usize> {
        let mut counts = vec![0usize; self.columns.len()];
        let mut remaining = n;
        let primary = self.columns.iter().position(|c| c.kind == ColumnKind::Primary).unwrap_or(0);
        if remaining > 0 {
            counts[primary] = 1;
            remaining -= 1;
        }
        for (i, c) in self.columns.iter().enumerate() {
            if remaining == 0 {
                break;
            }
            if c.kind == ColumnKind::Secondary {
                let take = c.capacity.unwrap_or(1).max(1).min(remaining);
                counts[i] = take;
                remaining -= take;
            }
        }
        if remaining > 0 {
            // Overflow goes to the tertiary column, else the last non-primary column, else primary.
            let target = self
                .columns
                .iter()
                .position(|c| c.kind == ColumnKind::Tertiary)
                .or_else(|| self.columns.iter().rposition(|c| c.kind != ColumnKind::Primary))
                .unwrap_or(primary);
            counts[target] += remaining;
        }
        counts
    }

    /// Arranges `n` containers. The result is in container order (primary first, then the
    /// secondary columns left to right, then the tertiary column).
    #[must_use]
    pub fn arrange(&self, area: Rect, n: usize) -> Vec<Rect> {
        if n == 0 || self.columns.is_empty() {
            return Vec::new();
        }
        let counts = self.distribute(n);
        let used: Vec<usize> = (0..self.columns.len()).filter(|i| counts[*i] > 0).collect();

        let explicit: f32 = used.iter().filter_map(|i| self.columns[*i].width).sum();
        let implicit = used.iter().filter(|i| self.columns[**i].width.is_none()).count();
        let share = if implicit > 0 { ((100.0 - explicit) / implicit as f32).max(5.0) } else { 0.0 };
        let weights: Vec<f32> = used.iter().map(|i| self.columns[*i].width.unwrap_or(share).max(1.0)).collect();
        let column_rects = area.split_weighted(Axis::X, &weights);

        // Per column rectangles, keyed by the column index.
        let mut per_column: Vec<Vec<Rect>> = vec![Vec::new(); self.columns.len()];
        for (slot, col_idx) in used.iter().enumerate() {
            let col = &self.columns[*col_idx];
            let axis = match col.split {
                ColumnSplit::Horizontal => Axis::Y,
                ColumnSplit::Vertical => Axis::X,
            };
            per_column[*col_idx] = column_rects[slot].split_even(axis, counts[*col_idx]);
        }

        // Emit in container order: primary, secondaries (left to right), tertiary/overflow.
        let mut order: Vec<usize> = Vec::with_capacity(self.columns.len());
        order.extend(self.columns.iter().position(|c| c.kind == ColumnKind::Primary));
        order.extend((0..self.columns.len()).filter(|i| self.columns[*i].kind == ColumnKind::Secondary));
        order.extend((0..self.columns.len()).filter(|i| self.columns[*i].kind == ColumnKind::Tertiary));

        let mut out = Vec::with_capacity(n);
        for col_idx in order {
            out.extend(per_column[col_idx].iter().copied());
        }
        out.truncate(n);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(kind: ColumnKind, width: Option<f32>, capacity: Option<usize>) -> CustomColumn {
        CustomColumn { kind, width, capacity, split: ColumnSplit::Horizontal }
    }

    fn sample() -> CustomLayout {
        CustomLayout {
            columns: vec![
                col(ColumnKind::Secondary, Some(25.0), Some(1)),
                col(ColumnKind::Primary, Some(50.0), None),
                col(ColumnKind::Tertiary, None, None),
            ],
        }
    }

    #[test]
    fn validates() {
        assert!(sample().validate().is_ok());
        assert_eq!(CustomLayout { columns: vec![] }.validate(), Err(CustomLayoutError::NoColumns));
        let two_primary =
            CustomLayout { columns: vec![col(ColumnKind::Primary, None, None), col(ColumnKind::Primary, None, None)] };
        assert_eq!(two_primary.validate(), Err(CustomLayoutError::PrimaryCount(2)));
        let overflow = CustomLayout {
            columns: vec![col(ColumnKind::Primary, Some(80.0), None), col(ColumnKind::Tertiary, Some(30.0), None)],
        };
        assert!(matches!(overflow.validate(), Err(CustomLayoutError::WidthOverflow(_))));
    }

    #[test]
    fn single_container_fills_area() {
        let area = Rect::new(0, 0, 1000, 500);
        assert_eq!(sample().arrange(area, 1), vec![area]);
    }

    #[test]
    fn three_columns() {
        let area = Rect::new(0, 0, 1000, 500);
        let r = sample().arrange(area, 4);
        assert_eq!(r.len(), 4);
        assert_eq!(r[0], Rect::new(250, 0, 500, 500), "primary in the middle");
        assert_eq!(r[1], Rect::new(0, 0, 250, 500), "secondary on the left");
        assert_eq!(r[2], Rect::new(750, 0, 250, 250));
        assert_eq!(r[3], Rect::new(750, 250, 250, 250));
    }

    #[test]
    fn overflow_without_tertiary() {
        let layout = CustomLayout {
            columns: vec![col(ColumnKind::Primary, None, None), col(ColumnKind::Secondary, None, Some(1))],
        };
        let r = layout.arrange(Rect::new(0, 0, 100, 100), 3);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1].height + r[2].height, 100);
    }
}

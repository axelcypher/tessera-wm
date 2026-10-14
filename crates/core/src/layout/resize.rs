//! Resizing of tiled containers by moving one of their edges.
//!
//! Resizes are expressed in pixels (komorebi's `resize_delta` semantics) and converted into the
//! ratio/weight parameters of the active layout, so they survive monitor and DPI changes.

use crate::geometry::{Axis, Direction, MAX_RATIO, MIN_RATIO, sanitize_ratio};

use super::{Layout, LayoutContext, LayoutParams, bsp, bsp_axis};

/// Minimum weight of a column/row relative to the average weight.
const MIN_WEIGHT_FRACTION: f32 = 0.1;

/// Moves the `edge` of container `idx` outwards by `delta_px` pixels (inwards if negative).
///
/// Returns `true` if any parameter changed. Edges that lie on the border of the work area, and
/// layouts that do not support resizing, return `false`.
pub fn resize(ctx: &LayoutContext<'_>, params: &mut LayoutParams, idx: usize, edge: Direction, delta_px: i32) -> bool {
    let n = ctx.count;
    if n < 2 || idx >= n || delta_px == 0 {
        return false;
    }
    let flip = ctx.effective_flip();
    // Work in unflipped space.
    let edge = edge.flipped(flip.horizontal, flip.vertical);
    let area = ctx.area;
    let delta = delta_px as f32;

    match ctx.layout {
        Layout::Bsp => resize_bsp(params, area, n, idx, edge, delta),
        Layout::Columns => {
            let extent = area.width as f32;
            match edge {
                Direction::Right if idx + 1 < n => transfer(&mut params.columns, n, idx, idx + 1, delta, extent),
                Direction::Left if idx > 0 => transfer(&mut params.columns, n, idx, idx - 1, delta, extent),
                _ => false,
            }
        }
        Layout::Rows => {
            let extent = area.height as f32;
            match edge {
                Direction::Down if idx + 1 < n => transfer(&mut params.rows, n, idx, idx + 1, delta, extent),
                Direction::Up if idx > 0 => transfer(&mut params.rows, n, idx, idx - 1, delta, extent),
                _ => false,
            }
        }
        Layout::VerticalStack | Layout::RightMainVerticalStack => {
            let stack_n = n - 1;
            match (idx, edge) {
                (0, Direction::Right) => adjust_ratio(&mut params.main_ratio, delta / area.width as f32),
                (i, Direction::Left) if i > 0 => adjust_ratio(&mut params.main_ratio, -delta / area.width as f32),
                (i, Direction::Up) if i > 1 => {
                    transfer(&mut params.rows, stack_n, i - 1, i - 2, delta, area.height as f32)
                }
                (i, Direction::Down) if i > 0 && i < n - 1 => {
                    transfer(&mut params.rows, stack_n, i - 1, i, delta, area.height as f32)
                }
                _ => false,
            }
        }
        Layout::HorizontalStack => {
            let stack_n = n - 1;
            match (idx, edge) {
                (0, Direction::Down) => adjust_ratio(&mut params.main_ratio, delta / area.height as f32),
                (i, Direction::Up) if i > 0 => adjust_ratio(&mut params.main_ratio, -delta / area.height as f32),
                (i, Direction::Left) if i > 1 => {
                    transfer(&mut params.columns, stack_n, i - 1, i - 2, delta, area.width as f32)
                }
                (i, Direction::Right) if i > 0 && i < n - 1 => {
                    transfer(&mut params.columns, stack_n, i - 1, i, delta, area.width as f32)
                }
                _ => false,
            }
        }
        Layout::UltrawideVerticalStack => resize_ultrawide(params, area, n, idx, edge, delta),
        Layout::Grid | Layout::Scrolling | Layout::Custom(_) => false,
    }
}

fn resize_bsp(
    params: &mut LayoutParams,
    area: crate::geometry::Rect,
    n: usize,
    idx: usize,
    edge: Direction,
    delta: f32,
) -> bool {
    // The split that owns the requested edge, and whether the container is the first part of it.
    let target = match edge {
        Direction::Right if idx + 1 < n && bsp_axis(idx) == Axis::X => Some((idx, true)),
        Direction::Down if idx + 1 < n && bsp_axis(idx) == Axis::Y => Some((idx, true)),
        Direction::Left => (0..idx).rev().find(|j| bsp_axis(*j) == Axis::X).map(|j| (j, false)),
        Direction::Up => (0..idx).rev().find(|j| bsp_axis(*j) == Axis::Y).map(|j| (j, false)),
        _ => None,
    };
    let Some((j, first_part)) = target else { return false };
    let (_, split_areas) = bsp(area, n, params);
    let Some(split_area) = split_areas.get(j) else { return false };
    let extent = match bsp_axis(j) {
        Axis::X => split_area.width,
        Axis::Y => split_area.height,
    };
    if extent <= 0 {
        return false;
    }
    if params.splits.len() <= j {
        params.splits.resize(j + 1, 0.5);
    }
    let change = delta / extent as f32;
    adjust_ratio(&mut params.splits[j], if first_part { change } else { -change })
}

fn resize_ultrawide(
    params: &mut LayoutParams,
    area: crate::geometry::Rect,
    n: usize,
    idx: usize,
    edge: Direction,
    delta: f32,
) -> bool {
    let width = area.width as f32;
    if n == 2 {
        // Secondary left, primary right, main_ratio = primary share.
        return match (idx, edge) {
            (0, Direction::Left) => adjust_ratio(&mut params.main_ratio, delta / width),
            (1, Direction::Right) => adjust_ratio(&mut params.main_ratio, -delta / width),
            _ => false,
        };
    }
    // Column of each container: 0 = secondary (left), 1 = primary (centre), 2 = stack (right).
    let column = match idx {
        0 => 1,
        1 => 0,
        _ => 2,
    };
    if params.columns.len() < 3 {
        let w = params.ultrawide_weights();
        params.columns = w;
    }
    match edge {
        Direction::Right if column < 2 => transfer(&mut params.columns, 3, column, column + 1, delta, width),
        Direction::Left if column > 0 => transfer(&mut params.columns, 3, column, column - 1, delta, width),
        Direction::Up if idx > 2 => transfer(&mut params.rows, n - 2, idx - 2, idx - 3, delta, area.height as f32),
        Direction::Down if idx >= 2 && idx < n - 1 => {
            transfer(&mut params.rows, n - 2, idx - 2, idx - 1, delta, area.height as f32)
        }
        _ => false,
    }
}

/// Adds `change` to a ratio, clamping it into the valid range. Returns `true` if it changed.
fn adjust_ratio(ratio: &mut f32, change: f32) -> bool {
    let before = sanitize_ratio(*ratio);
    let after = (before + change).clamp(MIN_RATIO, MAX_RATIO);
    *ratio = after;
    (after - before).abs() > f32::EPSILON
}

/// Moves `delta` pixels worth of weight from `shrink` to `grow` among `n` weights spanning
/// `extent` pixels.
fn transfer(weights: &mut Vec<f32>, n: usize, grow: usize, shrink: usize, delta: f32, extent: f32) -> bool {
    if extent <= 0.0 || grow >= n || shrink >= n {
        return false;
    }
    if weights.len() < n {
        weights.resize(n, 1.0);
    }
    for w in weights.iter_mut() {
        if !w.is_finite() || *w <= 0.0 {
            *w = 1.0;
        }
    }
    let total: f32 = weights.iter().take(n).sum();
    let min = (total / n as f32) * MIN_WEIGHT_FRACTION;
    let pair = weights[grow] + weights[shrink];
    let change = delta / extent * total;
    let new_grow = (weights[grow] + change).clamp(min, (pair - min).max(min));
    let changed = (new_grow - weights[grow]).abs() > f32::EPSILON;
    weights[grow] = new_grow;
    weights[shrink] = (pair - new_grow).max(min);
    changed
}

#[cfg(test)]
mod tests {
    use super::super::{Flip, LayoutContext, arrange};
    use super::*;
    use crate::geometry::Rect;

    fn ctx<'a>(layout: &'a Layout, params: &'a LayoutParams, n: usize, flip: Flip) -> LayoutContext<'a> {
        LayoutContext {
            layout,
            custom: None,
            area: Rect::new(0, 0, 1000, 800),
            count: n,
            params,
            flip,
            focused: 0,
            scrolling_columns: 2,
        }
    }

    fn apply(
        layout: &Layout,
        params: &mut LayoutParams,
        n: usize,
        flip: Flip,
        idx: usize,
        edge: Direction,
        d: i32,
    ) -> Vec<Rect> {
        let snapshot = params.clone();
        let changed = resize(&ctx(layout, &snapshot, n, flip), params, idx, edge, d);
        assert!(changed, "resize of {idx} {edge} on {layout} should change something");
        arrange(&ctx(layout, params, n, flip)).into_iter().map(Option::unwrap).collect()
    }

    #[test]
    fn bsp_right_edge_grows_first_window() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::Bsp, &mut p, 2, Flip::default(), 0, Direction::Right, 100);
        assert_eq!(r[0].width, 600);
        assert_eq!(r[1].x, 600);
    }

    #[test]
    fn bsp_left_edge_of_second_window() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::Bsp, &mut p, 3, Flip::default(), 2, Direction::Left, 100);
        assert_eq!(r[0].width, 400);
        assert_eq!(r[2].x, 400);
    }

    #[test]
    fn bsp_up_edge() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::Bsp, &mut p, 3, Flip::default(), 2, Direction::Up, 100);
        assert_eq!(r[1].height, 300);
        assert_eq!(r[2].y, 300);
    }

    #[test]
    fn bsp_outer_edges_are_noops() {
        let p = LayoutParams::default();
        let mut q = p.clone();
        assert!(!resize(&ctx(&Layout::Bsp, &p, 2, Flip::default()), &mut q, 0, Direction::Left, 50));
        assert!(!resize(&ctx(&Layout::Bsp, &p, 2, Flip::default()), &mut q, 1, Direction::Right, 50));
    }

    #[test]
    fn flipped_bsp_resize() {
        let mut p = LayoutParams::default();
        let flip = Flip { horizontal: true, vertical: false };
        // Container 0 is on the right when flipped; its left edge is the split.
        let r = apply(&Layout::Bsp, &mut p, 2, flip, 0, Direction::Left, 100);
        assert_eq!(r[0], Rect::new(400, 0, 600, 800));
    }

    #[test]
    fn columns_transfer() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::Columns, &mut p, 2, Flip::default(), 1, Direction::Left, 100);
        assert_eq!(r[1].width, 600);
        assert_eq!(r[0].width, 400);
    }

    #[test]
    fn vertical_stack_main_and_rows() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::VerticalStack, &mut p, 3, Flip::default(), 0, Direction::Right, 100);
        assert_eq!(r[0].width, 600);
        let r = apply(&Layout::VerticalStack, &mut p, 3, Flip::default(), 1, Direction::Down, 80);
        assert_eq!(r[1].height, 480);
        assert_eq!(r[2].height, 320);
        let r = apply(
            &Layout::RightMainVerticalStack,
            &mut LayoutParams::default(),
            3,
            Flip::default(),
            0,
            Direction::Left,
            100,
        );
        assert_eq!(r[0], Rect::new(400, 0, 600, 800));
    }

    #[test]
    fn horizontal_stack_main() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::HorizontalStack, &mut p, 3, Flip::default(), 1, Direction::Up, 80);
        assert_eq!(r[0].height, 320);
    }

    #[test]
    fn ultrawide_columns() {
        let mut p = LayoutParams::default();
        let r = apply(&Layout::UltrawideVerticalStack, &mut p, 3, Flip::default(), 0, Direction::Right, 100);
        assert_eq!(r[0].width, 600);
        assert_eq!(r[2].width, 150);
        let mut p = LayoutParams::default();
        let r = apply(&Layout::UltrawideVerticalStack, &mut p, 2, Flip::default(), 0, Direction::Left, 100);
        assert_eq!(r[0].width, 600);
    }

    #[test]
    fn ratios_are_clamped() {
        let mut p = LayoutParams::default();
        for _ in 0..100 {
            let snapshot = p.clone();
            resize(&ctx(&Layout::Bsp, &snapshot, 2, Flip::default()), &mut p, 0, Direction::Right, 500);
        }
        let r: Vec<Rect> = arrange(&ctx(&Layout::Bsp, &p, 2, Flip::default())).into_iter().flatten().collect();
        assert!(r[1].width >= 49, "second window keeps a minimum size: {r:?}");
    }

    #[test]
    fn unsupported_layouts() {
        let p = LayoutParams::default();
        let mut q = p.clone();
        assert!(!resize(&ctx(&Layout::Grid, &p, 4, Flip::default()), &mut q, 0, Direction::Right, 50));
        assert!(!resize(&ctx(&Layout::Bsp, &p, 1, Flip::default()), &mut q, 0, Direction::Right, 50));
    }
}

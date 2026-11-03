// Review phase 1, attempt 12: custom layouts of rows and resizing of custom layouts (`05bdafa`).
//
// Included temporarily at the end of the `tests` module of `crates/core/src/layout/custom.rs`
// (it uses the `layouts()` strategy of that module):
//     include!("../../../../review-tests/phase-1-attempt-12.rs");
// Run: `cargo test -p tessera-core --release --lib p1v12_ -- --nocapture`.
//
// On `e8c921e`: all tests pass. `p1v12_resize_of_a_narrow_track_goes_the_wrong_way` and
// `p1v12_factors_of_one_custom_layout_distort_another` pass because they assert the behaviour of
// the findings P1v12-N1 and P1v12-N2.

use crate::geometry::Direction;
use crate::layout::{Flip, Layout, LayoutContext};

/// The arrangement of `c863fe7` (before rows), for columns only: even splits inside a column.
fn p1v12_old_arrange(layout: &CustomLayout, area: Rect, n: usize) -> Vec<Rect> {
    let cols = &layout.columns;
    if n == 0 || cols.is_empty() {
        return Vec::new();
    }
    let mut counts = vec![0usize; cols.len()];
    let mut remaining = n;
    let primary = cols.iter().position(|c| c.kind == ColumnKind::Primary).unwrap_or(0);
    counts[primary] = 1;
    remaining -= 1;
    for (i, c) in cols.iter().enumerate() {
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
        let target = cols
            .iter()
            .position(|c| c.kind == ColumnKind::Tertiary)
            .or_else(|| cols.iter().rposition(|c| c.kind != ColumnKind::Primary))
            .unwrap_or(primary);
        counts[target] += remaining;
    }
    let used: Vec<usize> = (0..cols.len()).filter(|i| counts[*i] > 0).collect();
    let explicit: f32 = used.iter().filter_map(|i| cols[*i].width).sum();
    let implicit = used.iter().filter(|i| cols[**i].width.is_none()).count();
    let share = if implicit > 0 { ((100.0 - explicit) / implicit as f32).max(5.0) } else { 0.0 };
    let weights: Vec<f32> = used.iter().map(|i| cols[*i].width.unwrap_or(share).max(1.0)).collect();
    let column_rects = area.split_weighted(Axis::X, &weights);
    let mut per_column: Vec<Vec<Rect>> = vec![Vec::new(); cols.len()];
    for (slot, ci) in used.iter().enumerate() {
        per_column[*ci] = column_rects[slot].split_even(cols[*ci].split.axis(), counts[*ci]);
    }
    let mut order: Vec<usize> = Vec::new();
    order.extend(cols.iter().position(|c| c.kind == ColumnKind::Primary));
    order.extend((0..cols.len()).filter(|i| cols[*i].kind == ColumnKind::Secondary));
    order.extend((0..cols.len()).filter(|i| cols[*i].kind == ColumnKind::Tertiary));
    let mut out = Vec::new();
    for ci in order {
        out.extend(per_column[ci].iter().copied());
    }
    out.truncate(n);
    out
}

fn p1v12_ctx<'a>(
    layout: &'a Layout,
    def: &'a CustomLayout,
    params: &'a LayoutParams,
    area: Rect,
    n: usize,
    flip: Flip,
) -> LayoutContext<'a> {
    LayoutContext { layout, custom: Some(def), area, count: n, params, flip, scrolling_columns: 2 }
}

fn p1v12_tiles(rects: &[Option<Rect>], area: Rect) -> Result<(), String> {
    let rects: Vec<Rect> = rects.iter().map(|r| r.ok_or("missing rect")).collect::<Result<_, _>>()?;
    let mut total = 0i64;
    for (i, a) in rects.iter().enumerate() {
        if a.x < area.x || a.y < area.y || a.right() > area.right() || a.bottom() > area.bottom() {
            return Err(format!("{a:?} outside {area:?}"));
        }
        total += a.area();
        for b in rects.iter().skip(i + 1) {
            if a.intersection_area(b) != 0 {
                return Err(format!("{a:?} overlaps {b:?}"));
            }
        }
    }
    if total != area.area() { Err(format!("area {total} != {}", area.area())) } else { Ok(()) }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// Backward compatibility: every column layout arranges exactly as before the change when no
    /// resize factor is set.
    #[test]
    fn p1v12_columns_match_the_previous_implementation(layout in layouts(), n in 1usize..16,
                                                        w in 100i32..4000, h in 100i32..4000) {
        // Rows of the strategy become columns with the same keys.
        let layout = if layout.columns.is_empty() {
            CustomLayout::with_columns(layout.rows.iter().map(|r| CustomColumn { kind: r.kind, width: r.height, capacity: r.capacity, split: r.split }).collect())
        } else {
            layout
        };
        let area = Rect::new(-1920, 0, w, h);
        prop_assert_eq!(layout.arrange(area, n, &LayoutParams::default()), p1v12_old_arrange(&layout, area, n));
    }

    /// Random sequences of resizes (any container, any edge, positive and negative deltas, with
    /// flips), mixed with changes of the number of containers: no panic, finite factors, and the
    /// work area stays tiled.
    #[test]
    fn p1v12_random_resizes_keep_the_area_tiled(
        def in layouts(),
        ops in proptest::collection::vec((1usize..14, 0usize..14, 0usize..4, -900i32..900, any::<bool>(), any::<bool>()), 1..25),
    ) {
        let layout = Layout::Custom("x".into());
        let area = Rect::new(0, 0, 1600, 1000);
        let mut params = LayoutParams::default();
        for (n, idx, edge, delta, fh, fv) in ops {
            let flip = Flip { horizontal: fh, vertical: fv };
            let edge = [Direction::Left, Direction::Right, Direction::Up, Direction::Down][edge];
            let snapshot = params.clone();
            let c = p1v12_ctx(&layout, &def, &snapshot, area, n, flip);
            let _ = crate::layout::resize(&c, &mut params, idx, edge, delta);
            prop_assert!(params.custom_tracks.iter().chain(&params.custom_cells).all(|f| f.is_finite() && *f > 0.0), "{params:?}");
            let c = p1v12_ctx(&layout, &def, &params, area, n, flip);
            let rects = crate::layout::arrange(&c);
            prop_assert_eq!(rects.len(), n);
            if let Err(e) = p1v12_tiles(&rects, area) {
                prop_assert!(false, "{e} for {def:?} {params:?}");
            }
        }
    }
}

/// P1v12-N1: a track whose configured size is below a tenth of the average track size is clamped
/// to that minimum by `transfer`. Growing the large neighbour then shrinks it instead.
#[test]
fn p1v12_resize_of_a_narrow_track_goes_the_wrong_way() {
    let def = CustomLayout::with_columns(vec![
        CustomColumn { kind: ColumnKind::Primary, width: None, capacity: None, split: ColumnSplit::Horizontal },
        CustomColumn { kind: ColumnKind::Secondary, width: Some(2.0), capacity: None, split: ColumnSplit::Horizontal },
    ]);
    let layout = Layout::Custom("x".into());
    let area = Rect::new(0, 0, 1000, 800);
    let before = def.arrange(area, 2, &LayoutParams::default());
    assert_eq!(before[0].width, 980);
    let mut params = LayoutParams::default();
    let snapshot = params.clone();
    let c = p1v12_ctx(&layout, &def, &snapshot, area, 2, Flip::default());
    // Grow the primary column to the right by 10 px.
    assert!(crate::layout::resize(&c, &mut params, 0, Direction::Right, 10));
    let after = def.arrange(area, 2, &params);
    assert_eq!(after[0].width, 950, "the primary column shrinks by 30 px instead of growing: {after:?}");
}

/// P1v12-N2: all custom layouts share `custom_tracks`/`custom_cells` (indexed by position), and
/// `set_layout` keeps them. The resize of one custom layout distorts another one.
#[test]
fn p1v12_factors_of_one_custom_layout_distort_another() {
    let col = |kind, width| CustomColumn { kind, width, capacity: None, split: ColumnSplit::Horizontal };
    let a = CustomLayout::with_columns(vec![col(ColumnKind::Primary, Some(50.0)), col(ColumnKind::Tertiary, None)]);
    let b = CustomLayout::with_columns(vec![
        col(ColumnKind::Secondary, Some(30.0)),
        col(ColumnKind::Primary, Some(40.0)),
        col(ColumnKind::Tertiary, None),
    ]);
    let layout = Layout::Custom("a".into());
    let area = Rect::new(0, 0, 1000, 800);
    let mut params = LayoutParams::default();
    let snapshot = params.clone();
    let c = p1v12_ctx(&layout, &a, &snapshot, area, 3, Flip::default());
    assert!(crate::layout::resize(&c, &mut params, 0, Direction::Right, 200));
    // Layout `b` was never resized, but it is no longer arranged as configured.
    assert_ne!(b.arrange(area, 3, &params), b.arrange(area, 3, &LayoutParams::default()));
}

// Adopted from the review of phase 1, attempt 12 (`review-tests/phase-1-attempt-12.rs`), included
// at the end of the `tests` module of `custom.rs` (it uses the `layouts()` strategy of that module).
// The tests of P1v12-N1 and P1v12-N2 check the corrected behaviour.

use crate::geometry::Direction;
use crate::layout::{Flip, Layout, LayoutContext, LayoutParams};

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
        prop_assert_eq!(layout.arrange(area, n, &CustomParams::default()), p1v12_old_arrange(&layout, area, n));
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
            prop_assert!(params.custom.values().flat_map(|c| c.tracks.iter().chain(&c.cells)).all(|f| f.is_finite() && *f > 0.0), "{params:?}");
            let c = p1v12_ctx(&layout, &def, &params, area, n, flip);
            let rects = crate::layout::arrange(&c);
            prop_assert_eq!(rects.len(), n);
            if let Err(e) = p1v12_tiles(&rects, area) {
                prop_assert!(false, "{e} for {def:?} {params:?}");
            }
        }
    }
}

/// P1v12-N1: a track configured narrower than a tenth of the average track size keeps working:
/// growing the large neighbour by 10 px grows it by 10 px (the narrow track shrinks to its
/// configured minimum of 1 percent), and a resize never works in the opposite direction.
#[test]
fn p1v12_resize_of_a_narrow_track_goes_the_right_way() {
    let def = CustomLayout::with_columns(vec![
        CustomColumn { kind: ColumnKind::Primary, width: None, capacity: None, split: ColumnSplit::Horizontal },
        CustomColumn { kind: ColumnKind::Secondary, width: Some(2.0), capacity: None, split: ColumnSplit::Horizontal },
    ]);
    let layout = Layout::Custom("x".into());
    let area = Rect::new(0, 0, 1000, 800);
    let arranged = |params: &LayoutParams| -> Vec<Rect> {
        crate::layout::arrange(&p1v12_ctx(&layout, &def, params, area, 2, Flip::default())).into_iter().flatten().collect()
    };
    assert_eq!(arranged(&LayoutParams::default())[0].width, 980);
    let mut params = LayoutParams::default();
    let snapshot = params.clone();
    let c = p1v12_ctx(&layout, &def, &snapshot, area, 2, Flip::default());
    // Grow the primary column to the right by 10 px.
    assert!(crate::layout::resize(&c, &mut params, 0, Direction::Right, 10));
    let after = arranged(&params);
    assert_eq!(after[0].width, 990, "the primary column grows by 10 px: {after:?}");
    assert_eq!(after[1].width, 10, "the narrow column shrinks to 1 percent");
    // At its minimum the narrow column does not shrink further, and the primary column does not
    // shrink instead.
    let snapshot = params.clone();
    let c = p1v12_ctx(&layout, &def, &snapshot, area, 2, Flip::default());
    let _ = crate::layout::resize(&c, &mut params, 0, Direction::Right, 10);
    assert_eq!(arranged(&params)[0].width, 990);
    // Growing the narrow column works.
    let snapshot = params.clone();
    let c = p1v12_ctx(&layout, &def, &snapshot, area, 2, Flip::default());
    assert!(crate::layout::resize(&c, &mut params, 1, Direction::Left, 50));
    assert_eq!(arranged(&params)[1].width, 60);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// P1v12-N1: a resize never works in the opposite direction: growing an edge never makes the
    /// container smaller, shrinking it never makes it larger.
    #[test]
    fn p1v12_resizes_never_go_the_wrong_way(def in layouts(), n in 2usize..10, idx in 0usize..10, edge in 0usize..4,
                                            delta in -400i32..400, factors in proptest::collection::vec(0.05f32..20.0, 0..7)) {
        let layout = Layout::Custom("x".into());
        let area = Rect::new(0, 0, 1600, 1000);
        let mut params = LayoutParams::default();
        params.custom.insert("x".into(), CustomParams { tracks: factors, cells: Vec::new() });
        let idx = idx % n;
        let edge = [Direction::Left, Direction::Right, Direction::Up, Direction::Down][edge];
        let size = |r: Rect| if matches!(edge, Direction::Left | Direction::Right) { r.width } else { r.height };
        let before = crate::layout::arrange(&p1v12_ctx(&layout, &def, &params, area, n, Flip::default()));
        let snapshot = params.clone();
        let c = p1v12_ctx(&layout, &def, &snapshot, area, n, Flip::default());
        let _ = crate::layout::resize(&c, &mut params, idx, edge, delta);
        let after = crate::layout::arrange(&p1v12_ctx(&layout, &def, &params, area, n, Flip::default()));
        let (b, a) = (before[idx].map(size).unwrap_or(0), after[idx].map(size).unwrap_or(0));
        if delta > 0 {
            prop_assert!(a >= b, "grew {b} -> {a} for {def:?}");
        } else {
            prop_assert!(a <= b, "shrank {b} -> {a} for {def:?}");
        }
    }
}

/// P1v12-N2: every custom layout keeps its own resize state (by name): resizing `custom:a` does
/// not change how `custom:b` is arranged.
#[test]
fn p1v12_factors_of_one_custom_layout_leave_another_alone() {
    let col = |kind, width| CustomColumn { kind, width, capacity: None, split: ColumnSplit::Horizontal };
    let a = CustomLayout::with_columns(vec![col(ColumnKind::Primary, Some(50.0)), col(ColumnKind::Tertiary, None)]);
    let b = CustomLayout::with_columns(vec![
        col(ColumnKind::Secondary, Some(30.0)),
        col(ColumnKind::Primary, Some(40.0)),
        col(ColumnKind::Tertiary, None),
    ]);
    let layout_a = Layout::Custom("a".into());
    let layout_b = Layout::Custom("b".into());
    let area = Rect::new(0, 0, 1000, 800);
    let mut params = LayoutParams::default();
    let snapshot = params.clone();
    let c = p1v12_ctx(&layout_a, &a, &snapshot, area, 3, Flip::default());
    assert!(crate::layout::resize(&c, &mut params, 0, Direction::Right, 200));
    let resized = crate::layout::arrange(&p1v12_ctx(&layout_a, &a, &params, area, 3, Flip::default()));
    assert_eq!(resized[0].map(|r| r.width), Some(700), "layout a is resized");
    // Layout `b` was never resized: it is arranged as configured.
    let arranged = |p: &LayoutParams| crate::layout::arrange(&p1v12_ctx(&layout_b, &b, p, area, 3, Flip::default()));
    assert_eq!(arranged(&params), arranged(&LayoutParams::default()));
    // Switching back to `a` finds its sizes again.
    assert_eq!(crate::layout::arrange(&p1v12_ctx(&layout_a, &a, &params, area, 3, Flip::default())), resized);
}

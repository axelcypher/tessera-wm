//! Geometry of a bar: where the bar window goes on its monitor and where each widget cell goes
//! inside the bar.
//!
//! # Window geometry
//!
//! All window coordinates are physical pixels (the process is per-monitor DPI aware). The bar's
//! `height`, `margin` and paddings are logical pixels and are scaled by `dpi / 96`.
//!
//! With `reserve_space = true` the bar reserves a *band* along the monitor edge: the full
//! monitor width, `margin.top + height + margin.bottom` high. The shell may move the band (for
//! instance below a taskbar on the same edge); the bar window is then placed inside the band
//! the shell granted, inset by the margins.
//!
//! # Cell layout
//!
//! Cells are laid out in device independent pixels (DIPs, 1/96 inch):
//!
//! 1. Left cells start at `padding`, right cells end at `width - padding`, cells are separated
//!    by `spacing` (as are the sections).
//! 2. The centre section is centred on the bar. If it would overlap the left or right section
//!    it is shifted towards the free side.
//! 3. If everything does not fit, shrinkable cells (title, media, custom, text) are truncated,
//!    widest first ("water filling"), down to their minimum width. The renderer draws truncated
//!    text with an ellipsis.
//! 4. If it still does not fit, cells are dropped: centre cells from the end, then right cells
//!    from the inside (start of the section), then left cells from the end. The space the
//!    dropped cells free is given back to the truncated cells (step 3 is repeated from the
//!    natural widths), so that no space stays unused while a cell is truncated.

use tessera_config::bar::BarPosition;
use tessera_core::{Rect, Sides};

use crate::widget::Section;

/// Scale factor of a DPI value (`96` = 100 %).
#[must_use]
pub fn dpi_scale(dpi: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let dpi = dpi.clamp(48, 960) as f32;
    dpi / 96.0
}

/// Scales a logical length to physical pixels (rounded, never negative).
#[must_use]
pub fn scale_px(logical: f32, dpi: u32) -> i32 {
    let v = (logical.max(0.0) * dpi_scale(dpi)).round();
    // The value is non-negative and bounded by the clamped scale; saturating cast.
    #[allow(clippy::cast_possible_truncation)]
    let px = v.min(1_000_000.0) as i32;
    px
}

/// Height of the bar window in physical pixels (at least one pixel).
#[must_use]
pub fn bar_height_px(height: u32, dpi: u32) -> i32 {
    #[allow(clippy::cast_precision_loss)]
    let logical = height.min(10_000) as f32;
    scale_px(logical, dpi).max(1)
}

/// Margins in physical pixels (negative values are treated as zero).
#[must_use]
pub fn margin_px(margin: Sides, dpi: u32) -> Sides {
    #[allow(clippy::cast_precision_loss)]
    let s = |v: i32| scale_px(v.clamp(0, 10_000) as f32, dpi);
    Sides { left: s(margin.left), top: s(margin.top), right: s(margin.right), bottom: s(margin.bottom) }
}

fn non_negative(s: Sides) -> Sides {
    Sides { left: s.left.max(0), top: s.top.max(0), right: s.right.max(0), bottom: s.bottom.max(0) }
}

/// The band reserved along the edge of `area` for a bar of `height` physical pixels.
#[must_use]
pub fn reserved_band(area: Rect, position: BarPosition, height: i32, margin: Sides) -> Rect {
    let margin = non_negative(margin);
    let thickness = margin.top.saturating_add(height).saturating_add(margin.bottom).clamp(1, area.height.max(1));
    match position {
        BarPosition::Top => Rect::new(area.x, area.y, area.width, thickness),
        BarPosition::Bottom => Rect::new(area.x, area.bottom() - thickness, area.width, thickness),
    }
}

/// The bar window inside a band: inset horizontally by the left/right margins and placed at
/// the band's outer edge plus the top (or bottom) margin. Always at least 1×1 pixels and never
/// outside the band.
#[must_use]
pub fn window_in_band(band: Rect, position: BarPosition, height: i32, margin: Sides) -> Rect {
    let margin = non_negative(margin);
    let width = band.width.saturating_sub(margin.left).saturating_sub(margin.right).max(1);
    let x = if width == 1 { band.x } else { band.x + margin.left };
    let height = height.clamp(1, band.height.max(1));
    let y = match position {
        BarPosition::Top => band.y + margin.top.min(band.height - height).max(0),
        BarPosition::Bottom => band.bottom() - height - margin.bottom.min(band.height - height).max(0),
    };
    Rect::new(x, y, width, height)
}

/// The bar window on `area` (the monitor rectangle, or its work area for bars that do not
/// reserve space).
#[must_use]
pub fn bar_rect(area: Rect, position: BarPosition, height: i32, margin: Sides) -> Rect {
    window_in_band(reserved_band(area, position, height, margin), position, height, margin)
}

/// The band to use after the shell answered an AppBar position request.
///
/// The shell moves the requested band away from other AppBars on the same edge (a taskbar at
/// the top pushes the bar down). An answer that would put the bar off its monitor, change its
/// thickness or leave it without area (a misbehaving shell extension, or every pixel of the edge
/// already taken) is ignored and the requested band is used instead.
#[must_use]
pub fn usable_band(requested: Rect, granted: Rect, monitor: Rect) -> Rect {
    let on_monitor = granted.intersection(&monitor) == Some(granted);
    if granted.is_empty() || granted.height != requested.height || !on_monitor { requested } else { granted }
}

/// Converts a physical x coordinate inside the bar window to DIPs.
#[must_use]
pub fn px_to_dip(px: i32, dpi: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let px = px as f32;
    px / dpi_scale(dpi)
}

/// One cell to lay out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayoutItem {
    /// Index of the widget in the bar.
    pub widget: usize,
    /// Index of the cell in the widget's view.
    pub cell: usize,
    /// Section of the widget.
    pub section: Section,
    /// Width the cell needs to show all its content (DIPs).
    pub natural: f32,
    /// Smallest width a shrinkable cell may be truncated to (DIPs).
    pub min: f32,
    /// The cell may be truncated.
    pub shrinkable: bool,
    /// Fixed space before the cell (the widget's margin, on its first cell).
    pub lead: f32,
    /// Fixed space after the cell (the widget's margin, on its last cell).
    pub trail: f32,
}

/// Where a cell goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellBox {
    /// Index of the widget in the bar.
    pub widget: usize,
    /// Index of the cell in the widget's view.
    pub cell: usize,
    /// Left edge (DIPs from the left edge of the bar).
    pub x: f32,
    /// Assigned width (DIPs).
    pub width: f32,
    /// The cell is narrower than its natural width (its text must be trimmed).
    pub truncated: bool,
}

impl CellBox {
    /// Right edge.
    #[must_use]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }
}

/// Bar dimensions for [`arrange`] (DIPs).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutParams {
    /// Width of the bar.
    pub width: f32,
    /// Space before the first and after the last cell.
    pub padding: f32,
    /// Space between cells.
    pub spacing: f32,
}

fn sanitize(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Total width of a run of cells including the spacing between them.
fn run_width(widths: impl Iterator<Item = f32>, spacing: f32) -> f32 {
    let (sum, n) = widths.fold((0.0f32, 0usize), |(s, n), w| (s + w, n + 1));
    #[allow(clippy::cast_precision_loss)]
    let gaps = n.saturating_sub(1) as f32 * spacing;
    sum + gaps
}

/// A cell during the layout.
struct Slot {
    item: LayoutItem,
    width: f32,
    visible: bool,
}

impl Slot {
    /// The space the cell takes: its width and its fixed margins.
    fn footprint(&self) -> f32 {
        self.item.lead + self.width + self.item.trail
    }
}

/// Width needed by all visible slots of the three sections, including section gaps.
fn needed(slots: &[Slot], spacing: f32) -> f32 {
    let mut total = 0.0;
    let mut sections = 0usize;
    for section in [Section::Left, Section::Center, Section::Right] {
        let mut widths =
            slots.iter().filter(|s| s.visible && s.item.section == section).map(Slot::footprint).peekable();
        if widths.peek().is_some() {
            total += run_width(widths, spacing);
            sections += 1;
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let gaps = sections.saturating_sub(1) as f32 * spacing;
    total + gaps
}

/// Shrinks shrinkable slots by `excess` in total, widest first. Returns the excess that could
/// not be absorbed.
fn water_fill(slots: &mut [Slot], excess: f32) -> f32 {
    let shrinkable = |s: &Slot| s.visible && s.item.shrinkable && s.width > s.item.min;
    let reduction = |slots: &[Slot], level: f32| -> f32 {
        slots.iter().filter(|s| shrinkable(s)).map(|s| s.width - level.clamp(s.item.min, s.width)).sum()
    };
    let max = slots.iter().filter(|s| shrinkable(s)).map(|s| s.width).fold(0.0f32, f32::max);
    if max <= 0.0 {
        return excess;
    }
    let available = reduction(slots, 0.0);
    let level = if available <= excess {
        0.0
    } else {
        // Binary search the cut level; reduction() is monotonically decreasing in the level.
        let (mut lo, mut hi) = (0.0f32, max);
        for _ in 0..48 {
            let mid = (lo + hi) / 2.0;
            if reduction(slots, mid) >= excess { lo = mid } else { hi = mid }
        }
        lo
    };
    let mut absorbed = 0.0;
    for s in slots.iter_mut().filter(|s| shrinkable(s)) {
        // Whole DIPs keep text crisp; the epsilon absorbs the binary search's imprecision.
        let w = (level.clamp(s.item.min, s.width) + 1e-3).floor().clamp(s.item.min.min(s.width), s.width);
        absorbed += s.width - w;
        s.width = w;
    }
    // Rounding down took up to one DIP too much from every truncated cell: hand whole DIPs back
    // (in input order) so that less than one DIP stays unused while a cell is truncated.
    let mut spare = absorbed - excess;
    for s in slots.iter_mut().filter(|s| s.visible && s.item.shrinkable && s.width < s.item.natural) {
        if spare < 1.0 {
            break;
        }
        let grown = (s.width + 1.0).min(s.item.natural);
        spare -= grown - s.width;
        absorbed -= grown - s.width;
        s.width = grown;
    }
    (excess - absorbed).max(0.0)
}

/// Order in which cells are dropped when even truncation is not enough.
fn drop_order(slots: &[Slot]) -> Vec<usize> {
    let of =
        |section: Section| slots.iter().enumerate().filter(move |(_, s)| s.item.section == section).map(|(i, _)| i);
    let mut order: Vec<usize> = of(Section::Center).rev().collect();
    order.extend(of(Section::Right));
    order.extend(of(Section::Left).rev());
    order
}

/// Lays out the cells of a bar, see the [module documentation](self). Dropped cells are
/// omitted from the result; the boxes are in input order.
#[must_use]
pub fn arrange(items: &[LayoutItem], params: &LayoutParams) -> Vec<CellBox> {
    let width = sanitize(params.width);
    let spacing = sanitize(params.spacing);
    let padding = sanitize(params.padding).min(width / 2.0);
    let avail = width - 2.0 * padding;
    let mut slots: Vec<Slot> = items
        .iter()
        .map(|item| {
            let natural = sanitize(item.natural);
            let min = sanitize(item.min).min(natural);
            let (lead, trail) = (sanitize(item.lead), sanitize(item.trail));
            Slot { item: LayoutItem { natural, min, lead, trail, ..*item }, width: natural, visible: natural > 0.0 }
        })
        .collect();

    let mut excess = needed(&slots, spacing) - avail;
    if excess > 0.0 {
        excess = water_fill(&mut slots, excess);
    }
    if excess > 0.0 {
        for i in drop_order(&slots) {
            if needed(&slots, spacing) <= avail {
                break;
            }
            slots[i].visible = false;
        }
        // The dropped cells freed space that the truncated cells (all at their minimum by now)
        // must get back: truncate once more, starting from the natural widths.
        for s in &mut slots {
            s.width = s.item.natural;
        }
        let excess = needed(&slots, spacing) - avail;
        if excess > 0.0 {
            water_fill(&mut slots, excess);
        }
    }

    let run = |section: Section| {
        run_width(slots.iter().filter(|s| s.visible && s.item.section == section).map(Slot::footprint), spacing)
    };
    let (left, center, right) = (run(Section::Left), run(Section::Center), run(Section::Right));
    let has = |section: Section| slots.iter().any(|s| s.visible && s.item.section == section);

    // Sections start on whole DIPs where they can (crisp text). The right section is placed
    // first and the centre's bounds are derived from the rounded start, so that rounding never
    // makes the centre overlap a neighbour (V2-N2): the centre is rounded inside its bounds, or
    // sits exactly at a bound when no whole DIP fits.
    let right_start = (width - padding - right).round();
    let center_start = {
        let ideal = (width - center) / 2.0;
        let lo = padding + left + if has(Section::Left) { spacing } else { 0.0 };
        let hi = right_start - center - if has(Section::Right) { spacing } else { 0.0 };
        if lo > hi {
            lo
        } else if lo.ceil() <= hi.floor() {
            ideal.round().clamp(lo.ceil(), hi.floor())
        } else {
            ideal.clamp(lo, hi)
        }
    };

    let mut cursor = [padding, center_start, right_start];
    let mut out = Vec::with_capacity(slots.len());
    for s in slots.iter().filter(|s| s.visible) {
        let idx = match s.item.section {
            Section::Left => 0,
            Section::Center => 1,
            Section::Right => 2,
        };
        out.push(CellBox {
            widget: s.item.widget,
            cell: s.item.cell,
            x: cursor[idx] + s.item.lead,
            width: s.width,
            truncated: s.width + 0.01 < s.item.natural,
        });
        cursor[idx] += s.footprint() + spacing;
    }
    out
}

/// The cell under `x` (DIPs). Each box covers `[x, x + width)`; the gaps between cells do not
/// belong to any cell.
#[must_use]
pub fn hit_test(boxes: &[CellBox], x: f32) -> Option<&CellBox> {
    if !x.is_finite() {
        return None;
    }
    boxes.iter().find(|b| x >= b.x && x < b.right())
}

/// The widget whose span (from its first to its last cell, gaps between its cells included)
/// contains `x`. Used for the mouse wheel, so that scrolling over the gap between two workspace
/// buttons still switches workspaces.
#[must_use]
pub fn hit_test_widget(boxes: &[CellBox], x: f32) -> Option<usize> {
    if !x.is_finite() {
        return None;
    }
    let mut spans: Vec<(usize, f32, f32)> = Vec::new();
    for b in boxes {
        match spans.iter_mut().find(|(w, _, _)| *w == b.widget) {
            Some((_, left, right)) => {
                *left = left.min(b.x);
                *right = right.max(b.right());
            }
            None => spans.push((b.widget, b.x, b.right())),
        }
    }
    spans.into_iter().find(|&(_, left, right)| x >= left && x < right).map(|(w, _, _)| w)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(widget: usize, section: Section, natural: f32) -> LayoutItem {
        LayoutItem { widget, cell: 0, section, natural, min: 0.0, shrinkable: false, ..LayoutItem::default() }
    }

    fn shrinkable(widget: usize, section: Section, natural: f32, min: f32) -> LayoutItem {
        LayoutItem { widget, cell: 0, section, natural, min, shrinkable: true, ..LayoutItem::default() }
    }

    const P: LayoutParams = LayoutParams { width: 1000.0, padding: 8.0, spacing: 6.0 };

    fn xs(boxes: &[CellBox]) -> Vec<(usize, f32, f32)> {
        boxes.iter().map(|b| (b.widget, b.x, b.width)).collect()
    }

    #[test]
    fn sections_are_placed_and_centre_is_centred() {
        let items = [
            item(0, Section::Left, 100.0),
            item(1, Section::Left, 50.0),
            item(2, Section::Center, 200.0),
            item(3, Section::Right, 40.0),
            item(4, Section::Right, 60.0),
        ];
        let b = arrange(&items, &P);
        assert_eq!(xs(&b), [(0, 8.0, 100.0), (1, 114.0, 50.0), (2, 400.0, 200.0), (3, 886.0, 40.0), (4, 932.0, 60.0)]);
        assert!(b.iter().all(|b| !b.truncated));
    }

    #[test]
    fn centre_shifts_instead_of_overlapping() {
        // The left section ends at 8 + 500 = 508, the centred section would start at 450.
        let items = [item(0, Section::Left, 500.0), item(1, Section::Center, 100.0), item(2, Section::Right, 50.0)];
        let b = arrange(&items, &P);
        assert_eq!(b[1].x, 514.0, "shifted right of the left section plus spacing");
        // Same on the right side.
        let items = [item(0, Section::Left, 50.0), item(1, Section::Center, 100.0), item(2, Section::Right, 500.0)];
        let b = arrange(&items, &P);
        assert_eq!(b[2].x, 492.0);
        assert_eq!(b[1].right(), 486.0, "ends spacing before the right section");
    }

    #[test]
    fn overflow_truncates_the_widest_shrinkable_cells_first() {
        let items = [
            item(0, Section::Left, 200.0),
            shrinkable(1, Section::Left, 700.0, 40.0),
            item(2, Section::Center, 60.0),
            shrinkable(3, Section::Right, 600.0, 40.0),
        ];
        let b = arrange(&items, &P);
        let total_avail = 1000.0 - 16.0;
        let used: f32 = b.iter().map(|b| b.width).sum::<f32>() + 3.0 * 6.0;
        assert!(used <= total_avail + 0.01, "{used}");
        assert!(b[1].truncated && b[3].truncated);
        assert_eq!(b[0].width, 200.0, "fixed cells keep their width");
        // Water filling: both shrinkable cells end up at the same level.
        assert!((b[1].width - b[3].width).abs() <= 1.0, "{:?}", xs(&b));
        // No overlaps, sorted left to right.
        let mut sorted = b.clone();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        for w in sorted.windows(2) {
            assert!(w[0].right() <= w[1].x + 0.01, "{:?}", xs(&b));
        }
    }

    #[test]
    fn only_the_wide_cell_is_truncated_when_that_suffices() {
        let items = [shrinkable(0, Section::Left, 950.0, 40.0), shrinkable(1, Section::Right, 50.0, 40.0)];
        let b = arrange(&items, &P);
        assert_eq!(b[1].width, 50.0);
        assert!(!b[1].truncated);
        assert_eq!(b[0].width, 1000.0 - 16.0 - 6.0 - 50.0);
    }

    #[test]
    fn cells_are_dropped_when_truncation_is_not_enough() {
        let items = [
            item(0, Section::Left, 400.0),
            item(1, Section::Center, 300.0),
            item(2, Section::Right, 200.0),
            item(3, Section::Right, 200.0),
        ];
        let b = arrange(&items, &P);
        let widgets: Vec<usize> = b.iter().map(|b| b.widget).collect();
        // Centre goes first; then the innermost right cell.
        assert_eq!(widgets, [0, 2, 3]);
        let b = arrange(&items, &LayoutParams { width: 500.0, ..P });
        let widgets: Vec<usize> = b.iter().map(|b| b.widget).collect();
        assert_eq!(widgets, [0]);
        assert!(arrange(&items, &LayoutParams { width: 0.0, ..P }).is_empty());
    }

    #[test]
    fn margins_are_space_outside_the_cells() {
        // Widget 0 has a 10 DIP margin; its two cells get it on the outer sides only.
        let mut items = vec![item(0, Section::Left, 30.0), item(0, Section::Left, 30.0), item(1, Section::Right, 40.0)];
        items[1].cell = 1;
        items[0].lead = 10.0;
        items[1].trail = 10.0;
        items[2].lead = 4.0;
        items[2].trail = 4.0;
        let b = arrange(&items, &P);
        assert_eq!(xs(&b), [(0, 18.0, 30.0), (0, 54.0, 30.0), (1, 948.0, 40.0)]);
        // Margins are never truncated: a too narrow bar shrinks the shrinkable cells instead.
        let items = [
            LayoutItem { lead: 20.0, trail: 20.0, ..shrinkable(0, Section::Left, 500.0, 40.0) },
            item(1, Section::Right, 100.0),
        ];
        let b = arrange(&items, &LayoutParams { width: 400.0, ..P });
        assert_eq!(b[0].x, 28.0);
        assert_eq!(b[0].width, 400.0 - 16.0 - 40.0 - 6.0 - 100.0);
        assert_eq!(b[1].right(), 392.0);
    }

    #[test]
    fn degenerate_inputs() {
        assert!(arrange(&[], &P).is_empty());
        let items = [item(0, Section::Left, f32::NAN), item(1, Section::Left, -5.0), item(2, Section::Left, 10.0)];
        let b = arrange(&items, &P);
        assert_eq!(xs(&b), [(2, 8.0, 10.0)], "zero-width and invalid cells are skipped");
        let b = arrange(&[item(0, Section::Center, 10.0)], &LayoutParams { width: f32::INFINITY, ..P });
        assert!(b.is_empty() || b[0].x.is_finite());
    }

    #[test]
    fn hit_testing_boundaries() {
        let items = [item(0, Section::Left, 100.0), item(1, Section::Left, 50.0)];
        let b = arrange(&items, &P);
        assert_eq!(hit_test(&b, 8.0).map(|b| b.widget), Some(0), "left edge is inside");
        assert_eq!(hit_test(&b, 107.99).map(|b| b.widget), Some(0));
        assert_eq!(hit_test(&b, 108.0), None, "right edge is outside");
        assert_eq!(hit_test(&b, 110.0), None, "gap");
        assert_eq!(hit_test(&b, 114.0).map(|b| b.widget), Some(1));
        assert_eq!(hit_test(&b, 0.0), None, "padding");
        assert_eq!(hit_test(&b, -1.0), None);
        assert_eq!(hit_test(&b, f32::NAN), None);
    }

    #[test]
    fn bar_rect_top_bottom_margins_and_dpi() {
        let mon = Rect::new(-1920, 0, 1920, 1080);
        let h = bar_height_px(32, 96);
        assert_eq!(bar_rect(mon, BarPosition::Top, h, Sides::default()), Rect::new(-1920, 0, 1920, 32));
        assert_eq!(bar_rect(mon, BarPosition::Bottom, h, Sides::default()), Rect::new(-1920, 1048, 1920, 32));
        // 150 % scaling.
        let h = bar_height_px(32, 144);
        let m = margin_px(Sides { left: 10, top: 4, right: 10, bottom: 2 }, 144);
        assert_eq!(h, 48);
        assert_eq!(m, Sides { left: 15, top: 6, right: 15, bottom: 3 });
        let band = reserved_band(mon, BarPosition::Top, h, m);
        assert_eq!(band, Rect::new(-1920, 0, 1920, 57));
        assert_eq!(window_in_band(band, BarPosition::Top, h, m), Rect::new(-1905, 6, 1890, 48));
        let band = reserved_band(mon, BarPosition::Bottom, h, m);
        assert_eq!(band, Rect::new(-1920, 1023, 1920, 57));
        assert_eq!(window_in_band(band, BarPosition::Bottom, h, m), Rect::new(-1905, 1029, 1890, 48));
        // A band moved by the shell (below a top taskbar) carries the bar along.
        let moved = Rect::new(-1920, 40, 1920, 57);
        assert_eq!(window_in_band(moved, BarPosition::Top, h, m), Rect::new(-1905, 46, 1890, 48));
        // 125 % rounds to the nearest pixel.
        assert_eq!(bar_height_px(30, 120), 38);
    }

    #[test]
    fn widget_spans_include_the_gaps_between_their_cells() {
        let mut items = vec![item(0, Section::Left, 30.0), item(0, Section::Left, 30.0), item(1, Section::Left, 30.0)];
        items[1].cell = 1;
        let b = arrange(&items, &P);
        // Widget 0: cells at 8..38 and 44..74; widget 1 at 80..110.
        assert_eq!(hit_test(&b, 40.0), None, "the gap belongs to no cell");
        assert_eq!(hit_test_widget(&b, 40.0), Some(0), "but to the widget");
        assert_eq!(hit_test_widget(&b, 8.0), Some(0));
        assert_eq!(hit_test_widget(&b, 74.0), None, "between widgets");
        assert_eq!(hit_test_widget(&b, 80.0), Some(1));
        assert_eq!(hit_test_widget(&b, 110.0), None);
        assert_eq!(hit_test_widget(&b, f32::NAN), None);
        assert_eq!(hit_test_widget(&[], 1.0), None);
    }

    #[test]
    fn pixel_to_dip_conversion() {
        assert_eq!(px_to_dip(150, 144), 100.0);
        assert_eq!(px_to_dip(120, 96), 120.0);
        assert_eq!(px_to_dip(-30, 192), -15.0);
        assert_eq!(px_to_dip(10, 0), 20.0, "DPI is clamped to 48");
        // A click at the right edge of a scaled cell maps back into that cell.
        let b = arrange(&[item(0, Section::Left, 100.0)], &P);
        let edge_px = ((b[0].right() - 0.01) * dpi_scale(120)).floor() as i32;
        assert_eq!(hit_test(&b, px_to_dip(edge_px, 120)).map(|b| b.widget), Some(0));
    }

    #[test]
    fn shell_answers_are_validated() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let requested = Rect::new(0, 0, 1920, 32);
        // Below a 40 px taskbar at the top: accepted.
        assert_eq!(usable_band(requested, Rect::new(0, 40, 1920, 32), monitor), Rect::new(0, 40, 1920, 32));
        // Narrower because of a vertical AppBar on the left: accepted.
        assert_eq!(usable_band(requested, Rect::new(60, 0, 1860, 32), monitor), Rect::new(60, 0, 1860, 32));
        // Off the monitor, empty or of another thickness: the requested band is kept.
        assert_eq!(usable_band(requested, Rect::new(0, 1070, 1920, 32), monitor), requested);
        assert_eq!(usable_band(requested, Rect::new(0, 0, 0, 32), monitor), requested);
        assert_eq!(usable_band(requested, Rect::new(0, 0, 1920, 8), monitor), requested);
        assert_eq!(usable_band(requested, Rect::new(-1920, 0, 1920, 32), monitor), requested);
    }

    /// A small deterministic pseudo random generator (no external dependency, reproducible).
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as u32
        }

        fn below(&mut self, n: u32) -> u32 {
            self.next() % n.max(1)
        }

        fn float(&mut self, max: f32) -> f32 {
            self.below(10_000) as f32 / 10_000.0 * max
        }
    }

    #[test]
    fn arrange_invariants_hold_for_random_inputs() {
        let mut rng = Lcg(0x5EED);
        for case in 0..3_000 {
            let params = LayoutParams {
                width: if rng.below(20) == 0 { 0.0 } else { 50.0 + rng.float(2_500.0) },
                padding: rng.float(20.0),
                spacing: rng.float(12.0),
            };
            let n = rng.below(14) as usize;
            let items: Vec<LayoutItem> = (0..n)
                .map(|i| {
                    let section = match rng.below(3) {
                        0 => Section::Left,
                        1 => Section::Center,
                        _ => Section::Right,
                    };
                    let natural = (rng.float(400.0) + 1.0).ceil();
                    let shrinkable = rng.below(3) == 0;
                    let min = if shrinkable { (rng.float(natural)).floor() } else { natural };
                    LayoutItem { widget: i, cell: 0, section, natural, min, shrinkable, ..LayoutItem::default() }
                })
                .collect();
            let boxes = arrange(&items, &params);
            let ctx = format!("case {case}: {params:?} {items:?} -> {boxes:?}");
            let padding = params.padding.min(params.width / 2.0);
            let avail = params.width - 2.0 * padding;
            let eps = 0.51;
            // Boxes are in input order, inside the bar, never wider than natural and never
            // narrower than the minimum.
            let mut last_index = None;
            for b in &boxes {
                let item = &items[b.widget];
                assert!(last_index.is_none_or(|l| l < b.widget), "input order: {ctx}");
                last_index = Some(b.widget);
                assert!(b.x.is_finite() && b.width.is_finite(), "{ctx}");
                assert!(b.width <= item.natural + 1e-3, "wider than natural: {ctx}");
                assert!(b.width + 1e-3 >= item.min.min(item.natural), "narrower than min: {ctx}");
                assert_eq!(b.truncated, b.width + 0.01 < item.natural, "{ctx}");
                assert!(b.x + eps >= padding && b.right() <= params.width - padding + eps, "outside the bar: {ctx}");
            }
            // No overlaps, and the sections keep their order from left to right.
            let mut sorted = boxes.clone();
            sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
            let rank = |b: &CellBox| match items[b.widget].section {
                Section::Left => 0,
                Section::Center => 1,
                Section::Right => 2,
            };
            for pair in sorted.windows(2) {
                assert!(pair[0].right() <= pair[1].x + eps, "overlap: {ctx}");
                assert!(rank(&pair[0]) <= rank(&pair[1]), "section order: {ctx}");
            }
            // Everything that is shown fits.
            let used: f32 = boxes.iter().map(|b| b.width).sum::<f32>()
                + boxes.len().saturating_sub(1) as f32 * params.spacing.max(0.0);
            assert!(used <= avail + 3.0 * eps + params.spacing, "too wide: {ctx}");
            // No space stays unused while a cell is truncated (whole DIPs: less than one DIP
            // may stay free).
            if boxes.iter().any(|b| b.truncated) {
                assert!(avail - used < 1.0 + 1e-3, "{} DIPs unused although a cell is truncated: {ctx}", avail - used);
            }
            // When everything fits naturally, nothing is truncated or dropped.
            let total: f32 = items.iter().map(|i| i.natural).sum::<f32>()
                + (items.len() + 2).saturating_sub(1) as f32 * params.spacing;
            if total <= avail {
                assert_eq!(boxes.len(), items.len(), "dropped although it fits: {ctx}");
                assert!(boxes.iter().all(|b| !b.truncated), "truncated although it fits: {ctx}");
            }
            // The centre section is centred on the bar whenever that does not collide with the
            // left or right section.
            let span = |section: Section| {
                let mut it = boxes.iter().filter(|b| items[b.widget].section == section);
                it.next().map(|first| it.fold((first.x, first.right()), |(l, r), b| (l.min(b.x), r.max(b.right()))))
            };
            if let Some((cl, cr)) = span(Section::Center) {
                let width = cr - cl;
                let ideal = (params.width - width) / 2.0;
                let lo = span(Section::Left).map_or(padding, |(_, r)| r + params.spacing);
                let hi = span(Section::Right).map_or(params.width - padding, |(l, _)| l - params.spacing) - width;
                if ideal >= lo + eps && ideal <= hi - eps {
                    assert!((cl - ideal).abs() <= 0.5 + 1e-3, "not centred: {ctx}");
                }
            }
            // Hit testing finds every box at its centre.
            for b in boxes.iter().filter(|b| b.width >= 1.0) {
                let hit = hit_test(&boxes, b.x + b.width / 2.0).map(|h| h.widget);
                assert_eq!(hit, Some(b.widget), "hit test: {ctx}");
            }
        }
    }

    #[test]
    fn bar_rect_survives_absurd_values() {
        let mon = Rect::new(0, 0, 800, 600);
        let r = bar_rect(mon, BarPosition::Top, 5000, Sides::uniform(-50));
        assert_eq!(r, Rect::new(0, 0, 800, 600), "clamped to the monitor, negative margins ignored");
        let m = margin_px(Sides { left: 500, top: 0, right: 500, bottom: 0 }, 96);
        let r = bar_rect(mon, BarPosition::Top, 30, m);
        assert_eq!((r.width, r.height), (1, 30));
        assert!(r.x >= 0 && r.right() <= 800);
        let r = bar_rect(Rect::new(0, 0, 0, 0), BarPosition::Bottom, 30, Sides::default());
        assert!(r.width >= 1 && r.height >= 1);
        assert_eq!(bar_height_px(0, 96), 1);
        assert_eq!(dpi_scale(0), 0.5, "DPI is clamped");
    }
}

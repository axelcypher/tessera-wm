//! Review phase 4 (attempt 1): regression tests for findings in tessera-bar (P4-N1).

// The items are built with `..LayoutItem::default()` so that fields added later (margins)
// keep their defaults.
#![allow(clippy::needless_update)]

use tessera_bar::layout::{CellBox, LayoutItem, LayoutParams, arrange};
use tessera_bar::widget::Section;

fn item(widget: usize, section: Section, natural: f32, shrinkable: bool) -> LayoutItem {
    // Minimum of a shrinkable cell as computed by `scene::cell_widths` for
    // widget_padding = 8 and font_size = 13: 2 * 8 + 3 * 13 = 55.
    let min = if shrinkable { 55.0 } else { natural };
    LayoutItem { widget, cell: 0, section, natural, min, shrinkable, ..LayoutItem::default() }
}

fn width_of(boxes: &[CellBox], widget: usize) -> Option<f32> {
    boxes.iter().find(|b| b.widget == widget).map(|b| b.width)
}

/// P4-N1: once cells had to be dropped, the shrinkable cells that were truncated before the
/// drop keep their minimum width although the dropped cells freed enough room.
#[test]
fn space_freed_by_dropping_is_given_back_to_truncated_cells() {
    // A single wide (non-shrinkable) centre clock and a long window title.
    let items = [item(0, Section::Left, 600.0, true), item(1, Section::Center, 950.0, false)];
    let boxes = arrange(&items, &LayoutParams { width: 1000.0, padding: 8.0, spacing: 6.0 });
    assert_eq!(boxes.len(), 1, "the clock does not fit and is dropped: {boxes:?}");
    // 984 DIPs are free for a 600 DIPs title.
    assert_eq!(width_of(&boxes, 0), Some(600.0), "title must regain the freed space: {boxes:?}");
}

/// The same effect with a realistic default bar on a portrait monitor (1080 px at 150 % =
/// 720 DIPs): after the clock and the media widget are dropped, the title must use the room.
#[test]
fn portrait_monitor_with_default_widgets() {
    let mut items = Vec::new();
    for i in 0..5 {
        items.push(LayoutItem {
            widget: 0,
            cell: i,
            section: Section::Left,
            natural: 28.0,
            min: 28.0,
            shrinkable: false,
            ..LayoutItem::default()
        });
    }
    items.push(item(1, Section::Left, 420.0, true)); // title
    items.push(item(2, Section::Center, 60.0, false)); // clock
    items.push(item(3, Section::Right, 280.0, true)); // media
    for (w, n) in [(4, 58.0), (5, 58.0), (6, 150.0), (7, 56.0), (8, 56.0), (9, 30.0)] {
        items.push(item(w, Section::Right, n, false));
    }
    let boxes = arrange(&items, &LayoutParams { width: 720.0, padding: 8.0, spacing: 6.0 });
    let used: f32 = boxes.iter().map(|b| b.width).sum::<f32>() + (boxes.len() as f32 - 1.0) * 6.0;
    let free = 720.0 - 16.0 - used;
    let title = width_of(&boxes, 1).expect("the title is shown");
    assert!(
        free < 1.0 || title >= 420.0,
        "title {title} DIPs wide (natural 420) while {free} DIPs stay unused: {boxes:?}"
    );
}

//! Review tests, phase 9, attempt 21: the preview of the widgets tab
//! (`crates/settings/src/ui/widget_editor.rs`). Run them by copying this file to
//! `crates/settings/src/ui/widget_editor/review_p9a21_ui.rs`, adding
//! `#[cfg(test)] mod review_p9a21_ui;` at the end of `widget_editor.rs` and
//! `cargo test -p tessera-settings --lib review_p9a21_ui`.
#![allow(clippy::unwrap_used)]

use chrono::Utc;
use eframe::egui::{self, Color32, Shape, Vec2};

use super::{SPLIT_GAP, editor, widget_of};
use crate::keypath::KeyPath;
use crate::ui::test_support::{doc, drawn_texts, shapes};
use crate::ui::widgets::{Ctx, Live, UiState};
use crate::widget_area::{self, Monitor};

fn frame(
    c: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
    d: &mut crate::document::Document,
    state: &mut UiState,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1000.0))),
        events,
        ..egui::RawInput::default()
    };
    let live = Live::default();
    c.run(input, |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
            editor(ui, &mut ctx);
        });
    })
}

fn settled(c: &egui::Context, width: f32, d: &mut crate::document::Document, state: &mut UiState) -> egui::FullOutput {
    let mut out = frame(c, width, Vec::new(), d, state);
    for _ in 0..3 {
        out = frame(c, width, Vec::new(), d, state);
    }
    out
}

fn context() -> egui::Context {
    let c = egui::Context::default();
    crate::ui::theme::install(&c);
    c
}

fn canvas_at(out: &egui::FullOutput) -> egui::Rect {
    let top = Color32::from_rgb(0x1b, 0x23, 0x3a);
    shapes(out)
        .iter()
        .find_map(|s| match s {
            Shape::Mesh(m) if m.vertices.len() == 4 && m.vertices[0].color == top => {
                Some(egui::Rect::from_two_pos(m.vertices[0].pos, m.vertices[2].pos))
            }
            _ => None,
        })
        .unwrap()
}

fn position(d: &crate::document::Document, i: usize) -> [f32; 2] {
    let w = widget_of(&d.user_value(&KeyPath::parse(&format!("wallpaper.widgets[{i}]"))).cloned().unwrap());
    w.position()
}

/// The tile's top left corner in monitor pixels on the stand-in monitor.
fn tile_corner(d: &crate::document::Document, i: usize) -> [f32; 2] {
    let w = widget_of(&d.user_value(&KeyPath::parse(&format!("wallpaper.widgets[{i}]"))).cloned().unwrap());
    let monitor = Monitor::new(widget_area::STAND_IN, 0);
    let grip = widget_area::footprint(&w, &monitor, Utc::now()).grip;
    [grip[0], grip[1]]
}

fn grip_centre(canvas: egui::Rect, d: &crate::document::Document, i: usize) -> egui::Pos2 {
    let w = widget_of(&d.user_value(&KeyPath::parse(&format!("wallpaper.widgets[{i}]"))).cloned().unwrap());
    let monitor = Monitor::new(widget_area::STAND_IN, 0);
    let [x, y, width, height] = widget_area::footprint(&w, &monitor, Utc::now()).grip;
    let k = canvas.width() / widget_area::STAND_IN[0];
    canvas.min + Vec2::new((x + width / 2.0) * k, (y + height / 2.0) * k)
}

fn drag(
    c: &egui::Context,
    width: f32,
    from: egui::Pos2,
    by: Vec2,
    d: &mut crate::document::Document,
    state: &mut UiState,
) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(c, width, vec![egui::Event::PointerMoved(from), button(from, true)], d, state);
    for step in 1..=8 {
        frame(c, width, vec![egui::Event::PointerMoved(from + by * (step as f32 / 8.0))], d, state);
    }
    frame(c, width, vec![button(from + by, false)], d, state);
    settled(c, width, d, state);
}

const AT_THE_EDGE: &str = "[wallpaper]\nenabled = true\n\
    [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\"\nposition = [1.0, 0.5]\n\
    [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argocd.example.internal\"\nposition = [0.1, 0.1]\n";

/// FINDING P9v21-N1: a drag keeps the offset between the pointer and the stored `position`, not
/// the point of the tile that was grabbed. A tile pushed against the right edge (position 1.0,
/// top left anchor: the tile is moved inside the monitor) does not follow the pointer: dragged
/// 40 points to the left, it stays where it is.
#[test]
fn finding_a_tile_at_the_edge_does_not_follow_the_drag() {
    let c = context();
    let mut d = doc(AT_THE_EDGE);
    let mut state = UiState::default();
    state.widget_editor.selected = Some(0);
    let out = settled(&c, 1600.0, &mut d, &mut state);
    let canvas = canvas_at(&out);
    let k = canvas.width() / widget_area::STAND_IN[0];
    let before = tile_corner(&d, 0);
    let from = grip_centre(canvas, &d, 0);
    drag(&c, 1600.0, from, Vec2::new(-40.0, 0.0), &mut d, &mut state);
    let after = tile_corner(&d, 0);
    let moved_px = before[0] - after[0];
    let pointer_px = 40.0 / k;
    eprintln!("pointer moved {pointer_px:.0} px, tile moved {moved_px:.0} px, position {:?}", position(&d, 0));
    // Expected per docs/settings.md ("it keeps the point where it was grabbed"): about
    // `pointer_px`. Today: the stored position moved, the tile did not.
    assert!(moved_px.abs() < 1.0, "today the tile stays: moved {moved_px}");
    assert!(position(&d, 0)[0] < 1.0, "only the stored position moved");
}

/// FINDING P9v21-N2: a click (without moving) on the selected tile moves it: its anchor jumps
/// to the pointer. docs/settings.md says a click on the free area places the selected widget.
#[test]
fn finding_a_click_on_the_selected_tile_moves_it() {
    let c = context();
    let mut d = doc(AT_THE_EDGE);
    let mut state = UiState::default();
    state.widget_editor.selected = Some(1);
    let out = settled(&c, 1600.0, &mut d, &mut state);
    let canvas = canvas_at(&out);
    let before = tile_corner(&d, 1);
    let at = grip_centre(canvas, &d, 1);
    for events in crate::ui::test_support::click(at) {
        frame(&c, 1600.0, events, &mut d, &mut state);
    }
    settled(&c, 1600.0, &mut d, &mut state);
    let after = tile_corner(&d, 1);
    eprintln!("tile corner {before:?} -> {after:?}");
    assert!(d.is_dirty(), "today the click writes a new position");
    assert!(after[0] > before[0] + 50.0, "the top left corner jumped to the pointer: {after:?}");
}

/// A drag that starts on the free area moves the selected widget's position with the pointer,
/// clamped to the monitor (0–1), in one undo step.
#[test]
fn a_drag_on_the_free_area_moves_the_selected_widget_in_one_step() {
    let c = context();
    let mut d = doc(AT_THE_EDGE);
    let mut state = UiState::default();
    state.widget_editor.selected = Some(1);
    let out = settled(&c, 1600.0, &mut d, &mut state);
    let canvas = canvas_at(&out);
    let from = canvas.center() + Vec2::new(0.0, canvas.height() * 0.3);
    drag(&c, 1600.0, from, Vec2::new(canvas.width(), 0.0), &mut d, &mut state);
    let p = position(&d, 1);
    assert_eq!(p[0], 1.0, "clamped to the right edge: {p:?}");
    assert_eq!(state.widget_editor.selected, Some(1));
    assert!(d.undo());
    assert_eq!(position(&d, 1), [0.1, 0.1], "one undo step");
}

/// How far the shapes that start in the left column (the list and the settings) reach past it,
/// in points, at a window `width` with one widget of `kind`.
fn left_overflow(width: f32, kind: &str) -> (f32, Vec<String>) {
    let text = format!(
        "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"{kind}\"\nurl = \"https://x.example.internal\"\n"
    );
    let c = context();
    let mut d = doc(&text);
    let mut state = UiState::default();
    let out = settled(&c, width, &mut d, &mut state);
    assert!(!d.is_dirty());
    let canvas = canvas_at(&out);
    let border = canvas.left() - SPLIT_GAP;
    let mut over = 0.0_f32;
    let mut cut = Vec::new();
    for s in shapes(&out) {
        let r = s.visual_bounding_rect();
        // Shapes of the left column only (not the page, not the preview column).
        if r.left() < border && r.width() < width && r.right() < canvas.left() {
            over = over.max(r.right() - border);
            if let Shape::Text(t) = &s
                && r.right() > border + 0.5
            {
                cut.push(t.galley.text().to_owned());
            }
        }
    }
    (over, cut)
}

/// Beside the preview, the settings of a status tile stay inside the left column (650 points
/// at the narrowest split, 1084 points wide window) and the preview column inside the window.
#[test]
fn tile_settings_fit_the_left_column() {
    for width in [1084.0_f32, 1200.0, 1400.0] {
        for kind in ["kubernetes", "crontab-ui", "backup-ui", "gatus", "argocd", "komodo"] {
            let (over, cut) = left_overflow(width, kind);
            assert!(over <= 1.0, "{width} {kind}: {over} {cut:?}");
        }
    }
}

/// FINDING P9v21-N3: the cards of an audio trace and of a lyrics widget are about 11 points
/// wider than the left column at every split (also at 1400 points), so their right edge is cut
/// off by the clip of the column, and the intro of the lyrics group ("Shows the current line
/// ...") wraps at the widened width and loses about 7 points at the end of its lines. The
/// host tile (glances) reaches 3 points past it.
#[test]
fn finding_trace_and_lyrics_cards_reach_past_the_left_column() {
    for width in [1084.0_f32, 1200.0, 1400.0] {
        let (trace, _) = left_overflow(width, "audio-trace");
        let (lyrics, cut) = left_overflow(width, "lyrics");
        eprintln!("{width}: trace {trace:.1}, lyrics {lyrics:.1}, cut {cut:?}");
        assert!(trace > 5.0 && lyrics > 5.0, "today both reach past: {trace} {lyrics}");
        assert!(cut.iter().any(|t| t.starts_with("Shows the current line")), "{cut:?}");
    }
}

/// The preview of a widget that is off: it is not drawn, the line says so, and a click still
/// places it (the documented behaviour of the free area).
#[test]
fn a_widget_that_is_off_is_named_below_the_preview() {
    let text = "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"gatus\"\nenabled = false\n";
    let c = context();
    let mut d = doc(text);
    let mut state = UiState::default();
    let out = settled(&c, 1600.0, &mut d, &mut state);
    let texts: Vec<String> = drawn_texts(&out).into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "This widget is off (Show): it is not drawn."), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "No overlaps on this monitor."));
    let canvas = canvas_at(&out);
    for events in crate::ui::test_support::click(canvas.center()) {
        frame(&c, 1600.0, events, &mut d, &mut state);
    }
    let p = d.user_value(&KeyPath::parse("wallpaper.widgets[0].position")).cloned();
    assert_eq!(p.and_then(|v| v.as_array().map(Vec::len)), Some(2));
}

//! Review tests, phase 9, attempt 22: the preview of the widgets tab
//! (`crates/settings/src/ui/widget_editor.rs`), taken over from
//! `review-tests/tessera-phase-9-attempt-22/`; the tests of the findings P9v22-N1 to N3 check
//! the fixed behaviour.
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

/// P9v22-N1: a drag keeps the offset between the pointer and the point where the position lies
/// as drawn. A tile pushed against the right edge (position 1.0, top left anchor: the tile is
/// moved inside the monitor) follows the pointer at once: dragged 40 points to the left, it
/// moves as far.
#[test]
fn a_tile_at_the_edge_follows_the_drag() {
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
    assert!((moved_px - pointer_px).abs() < 2.0, "pointer {pointer_px} px, tile {moved_px} px");
    assert!(position(&d, 0)[0] < 1.0);
    assert!(d.undo());
    assert_eq!(position(&d, 0), [1.0, 0.5], "one undo step");
}

/// P9v22-N2: a click (without moving) on the selected tile leaves it where it is; only a click
/// on the free area places the selected widget.
#[test]
fn a_click_on_the_selected_tile_leaves_it() {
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
    assert!(!d.is_dirty(), "the click writes nothing");
    assert_eq!(after, before);
    assert_eq!(state.widget_editor.selected, Some(1));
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

/// Beside the preview, the settings of every kind stay inside the left column (650 points at
/// the narrowest split, 1084 points wide window), no text is cut at its edge (P9v22-N3: the
/// cards of a trace, of lyrics and of a host reached 3 to 12 points past it).
#[test]
fn the_settings_of_every_kind_fit_the_left_column() {
    for width in [1084.0_f32, 1200.0, 1400.0] {
        for kind in
            ["audio-trace", "lyrics", "kubernetes", "glances", "crontab-ui", "backup-ui", "gatus", "argocd", "komodo"]
        {
            let (over, cut) = left_overflow(width, kind);
            assert!(over <= 1.0 && cut.is_empty(), "{width} {kind}: {over} {cut:?}");
        }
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

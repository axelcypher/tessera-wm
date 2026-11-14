//! Review tests of phase 6, attempt 19 (lyrics widget on the wallpaper page, commit 8b055bc).
//!
//! Run them by adding, temporarily, to `crates/settings/src/ui/mod.rs`:
//! `#[cfg(test)] #[path = "../../../../review-tests/phase-6-attempt-19.rs"] mod review_p6a19;`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use eframe::egui;
use toml::Value;

use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::keypath::KeyPath;
use crate::schema::Schema;
use crate::storage::{DiskState, Fingerprint};

use super::widgets::{Ctx, Live, UiState};

/// The made-up line of the lyrics preview (private in `widget_editor.rs`).
const SAMPLE_LINE: &str = "Paint the evening silver while the city hums along";

fn doc_with(text: &str, layers: Layers) -> Document {
    let disk = DiskState {
        path: "tessera.toml".into(),
        text: text.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    };
    Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(layers))
}

fn doc(text: &str) -> Document {
    doc_with(text, Layers::builtin_only())
}

/// One frame of the widget editor in a central panel `width` points wide, drawn in every pass.
fn frame(
    c: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
    d: &mut Document,
    state: &mut UiState,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 4000.0))),
        events,
        ..egui::RawInput::default()
    };
    let live = Live::default();
    c.run(input, |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
            super::widget_editor::editor(ui, &mut ctx);
        });
    })
}

fn settle(c: &egui::Context, width: f32, d: &mut Document, state: &mut UiState) -> egui::FullOutput {
    let mut out = frame(c, width, Vec::new(), d, state);
    for _ in 0..3 {
        out = frame(c, width, Vec::new(), d, state);
    }
    out
}

fn context() -> egui::Context {
    let c = egui::Context::default();
    super::theme::install(&c);
    c
}

/// The text shapes with text, colour, italics and rectangle.
fn texts(out: &egui::FullOutput) -> Vec<(String, egui::Color32, bool, egui::Rect)> {
    super::test_support::shapes(out)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_owned(),
                super::test_support::drawn_color(t),
                t.galley.job.sections.iter().any(|s| s.format.italics),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

fn find<'a>(
    all: &'a [(String, egui::Color32, bool, egui::Rect)],
    text: &str,
) -> &'a (String, egui::Color32, bool, egui::Rect) {
    all.iter()
        .find(|(t, ..)| t == text)
        .unwrap_or_else(|| panic!("{text}: {:?}", all.iter().map(|t| &t.0).collect::<Vec<_>>()))
}

/// Unset choices of a lyrics widget (alignment, reveal, fallback) show their default label in
/// grey italics; once set they are drawn normally. Showing changes nothing.
#[test]
fn unset_lyrics_choices_are_grey_italics_and_set_ones_are_not() {
    let unset = super::theme::palette().unset;
    let c = context();
    let mut d = doc("[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"lyrics\"\n");
    let mut state = UiState::default();
    let all = texts(&settle(&c, 1600.0, &mut d, &mut state));
    for label in ["centred on it", "word by word as it is sung", "artist and title, muted"] {
        let (_, color, italics, _) = find(&all, label);
        assert_eq!((*color, *italics), (unset, true), "{label}");
    }
    // Unset numbers, the colour and the position show the kind's defaults in the grey of unset values.
    for value in ["32 px", "0.60", "1.00", "0 ms", "#ffffff", "x 0.500", "y 0.820"] {
        assert_eq!(find(&all, value).1, unset, "{value}");
    }
    assert!(!d.is_dirty(), "showing writes nothing");

    let c = context();
    let mut d = doc(
        "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"lyrics\"\nalign = \"left\"\nreveal = \"line\"\n\
         fallback = \"hide\"\n",
    );
    let all = texts(&settle(&c, 1600.0, &mut d, &mut UiState::default()));
    for label in ["left: the lines start there", "each line whole", "nothing (hidden)"] {
        let (_, color, italics, _) = find(&all, label);
        assert!(*color != unset && !*italics, "{label}: {color:?} {italics}");
    }
    assert!(!d.is_dirty());
}

/// A click on the preview writes only `position` into the widget's table, and a drag across the
/// preview is a single undo step that brings back the table with just its kind.
#[test]
fn placing_lyrics_writes_only_the_position_and_one_drag_is_one_undo_step() {
    let c = context();
    let mut d = doc("[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"lyrics\"\n");
    let mut state = UiState::default();
    let all = texts(&settle(&c, 1600.0, &mut d, &mut state));
    let at = find(&all, SAMPLE_LINE).3.center();
    let target = at + egui::vec2(-60.0, -40.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&c, 1600.0, vec![egui::Event::PointerMoved(at), button(at, true)], &mut d, &mut state);
    for step in 1..=6 {
        let p = at + (target - at) * (step as f32 / 6.0);
        frame(&c, 1600.0, vec![egui::Event::PointerMoved(p)], &mut d, &mut state);
    }
    frame(&c, 1600.0, vec![button(target, false)], &mut d, &mut state);
    settle(&c, 1600.0, &mut d, &mut state);

    let table = d.user_value(&KeyPath::parse("wallpaper.widgets[0]")).cloned().unwrap();
    let keys: Vec<&String> = table.as_table().unwrap().keys().collect();
    assert_eq!(keys, ["kind", "position"], "{table:?}");
    let pos = table.get("position").and_then(Value::as_array).cloned().unwrap();
    let y = pos[1].as_float().unwrap();
    assert!(y < 0.82, "dragged upwards: {y}");

    assert!(d.undo());
    let back = d.user_value(&KeyPath::parse("wallpaper.widgets[0]")).cloned().unwrap();
    assert_eq!(toml::to_string(&back).unwrap(), "kind = \"lyrics\"\n", "one undo step for the whole drag");
}

/// A policy that locks the widgets: the preview does not move the text and nothing is written.
#[test]
fn a_locked_lyrics_widget_is_not_moved_by_the_preview() {
    let mut layers = Layers::builtin_only();
    let widgets: toml::Table = toml::from_str(
        "[[widgets]]
kind = \"lyrics\"
",
    )
    .unwrap();
    let list = widgets.get("widgets").cloned().unwrap();
    crate::value::set(&mut layers.policy_values, &KeyPath::parse("wallpaper.widgets"), list.clone()).unwrap();
    crate::value::set(&mut layers.policy, &KeyPath::parse("wallpaper.widgets"), list).unwrap();
    layers.locked.push(KeyPath::parse("wallpaper.widgets"));
    let c = context();
    let mut d = doc_with("[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"lyrics\"\n", layers);
    let mut state = UiState::default();
    let all = texts(&settle(&c, 1600.0, &mut d, &mut state));
    let at = find(&all, SAMPLE_LINE).3.center() + egui::vec2(-80.0, -50.0);
    for events in super::test_support::click(at) {
        frame(&c, 1600.0, events, &mut d, &mut state);
    }
    settle(&c, 1600.0, &mut d, &mut state);
    assert!(d.user_value(&KeyPath::parse("wallpaper.widgets[0].position")).is_none());
    assert!(!d.is_dirty());
}

/// Keys of the other kind that are set anyway are neither shown nor removed by showing.
#[test]
fn keys_of_the_other_kind_stay_hidden_and_untouched() {
    let c = context();
    let mut d = doc(
        "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\nreveal = \"line\"\nshadow = false\n\
         [[wallpaper.widgets]]\nkind = \"lyrics\"\nspeed = 0.5\nglow = 0.2\n",
    );
    let mut state = UiState::default();
    let first: Vec<String> = texts(&settle(&c, 1600.0, &mut d, &mut state)).into_iter().map(|t| t.0).collect();
    assert!(first.iter().any(|t| t == "Dot position"));
    assert!(!first.iter().any(|t| t == "Reveal" || t == "Shadow"), "{first:?}");
    state.widget_editor.selected = Some(1);
    let second: Vec<String> = texts(&settle(&c, 1600.0, &mut d, &mut state)).into_iter().map(|t| t.0).collect();
    assert!(second.iter().any(|t| t == "Reveal"));
    assert!(!second.iter().any(|t| t == "Speed" || t == "Glow"), "{second:?}");
    assert!(!d.is_dirty());
    assert!(d.user_value(&KeyPath::parse("wallpaper.widgets[0].reveal")).is_some());
    assert!(d.user_value(&KeyPath::parse("wallpaper.widgets[1].speed")).is_some());
}

/// The font field of a lyrics widget offers the fonts that come with Windows.
#[test]
fn the_lyrics_font_has_suggestions() {
    let mut d = doc("[[wallpaper.widgets]]\nkind = \"lyrics\"\n");
    let mut state = UiState::default();
    let live = Live::default();
    let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    let p = KeyPath::parse("wallpaper.widgets[0].font_family");
    let fonts = crate::choices::choices(crate::choices::Source::Fonts, &p, &ctx.known());
    assert!(fonts.items.iter().any(|i| format!("{i:?}").contains("Segoe UI")), "{:?}", fonts.items);
}

/// At the narrowest window (760 pt minimum, 14 pt page margins: about 732 pt of content) and a
/// wide one the lyrics editor shows the preview line and the lyrics rows, the "New widget" row
/// keeps its button inside the window and nothing is written. (The row itself does not wrap: it
/// needs about 665 pt, below that the button is cut off; the window cannot get that narrow.)
#[test]
fn the_lyrics_editor_fits_narrow_and_wide_windows() {
    for width in [740.0, 1600.0] {
        let c = context();
        let mut d = doc("[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"lyrics\"\n");
        let all = texts(&settle(&c, width, &mut d, &mut UiState::default()));
        let add = find(&all, "Add widget").3;
        assert!(add.right() <= width + 0.5, "{width}: Add widget at {add:?}");
        for shown in ["Look up online (LRCLIB)", "Max width", "Position"] {
            let r = find(&all, shown).3;
            assert!(r.left() >= 0.0 && r.right() <= width + 0.5, "{width}: {shown} at {r:?}");
        }
        assert!(all.iter().any(|t| t.0.contains("Paint the evening")), "{width}: the preview line");
        assert!(!d.is_dirty(), "{width}");
    }
}

//! Helpers of the page tests: a document from TOML text, and a page drawn in a headless egui
//! context with the texts it shows (labels, the selected values of choices, hints).

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eframe::egui::{self, Shape, Ui};

use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::schema::Schema;
use crate::storage::{DiskState, Fingerprint};

use super::widgets::{Ctx, Live, UiState};

/// A document with `text` as its file (no machine files).
pub(crate) fn doc(text: &str) -> Document {
    let disk = DiskState {
        path: "tessera.toml".into(),
        text: text.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    };
    Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
}

fn texts_of(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Text(t) => out.push(t.galley.text().to_owned()),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| texts_of(s, out)),
        _ => {}
    }
}

/// Draws `body` for a few frames (grids measure their columns in the first one) and returns the
/// texts of the last frame.
pub(crate) fn render(
    d: &mut Document,
    state: &mut UiState,
    live: &Live,
    body: impl Fn(&mut Ui, &mut Ctx<'_>),
) -> Vec<String> {
    let egui_ctx = egui::Context::default();
    super::theme::install(&egui_ctx);
    render_in(&egui_ctx, d, state, live, body)
}

/// [`render`] in `egui_ctx`, which keeps what egui remembers (open sections) between calls.
pub(crate) fn render_in(
    egui_ctx: &egui::Context,
    d: &mut Document,
    state: &mut UiState,
    live: &Live,
    body: impl Fn(&mut Ui, &mut Ctx<'_>),
) -> Vec<String> {
    let mut texts = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 4000.0))),
            ..egui::RawInput::default()
        };
        let output = egui_ctx.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live };
                body(ui, &mut ctx);
            });
        });
        texts.clear();
        for clipped in &output.shapes {
            texts_of(&clipped.shape, &mut texts);
        }
    }
    texts
}

/// Draws `body` like [`render`] when only what it does to the document matters.
pub(crate) fn show(d: &mut Document, state: &mut UiState, live: &Live, body: impl Fn(&mut Ui, &mut Ctx<'_>)) {
    let _ = render(d, state, live, body);
}

/// A window manager state with the monitors `names` (index 0, 1, …; 1920 × 1080 side by side).
pub(crate) fn snapshot(names: &[&str]) -> tessera_core::StateSnapshot {
    let monitors = names
        .iter()
        .enumerate()
        .map(|(index, name)| tessera_core::snapshot::MonitorSnapshot {
            index,
            id: format!("\\\\?\\DISPLAY#{name}#{index}"),
            name: (*name).to_owned(),
            alias: None,
            rect: tessera_core::Rect::new(i32::try_from(index).unwrap() * 1920, 0, 1920, 1080),
            work_area: tessera_core::Rect::new(i32::try_from(index).unwrap() * 1920, 0, 1920, 1040),
            dpi: 96,
            focused_workspace: 0,
            workspaces: Vec::new(),
        })
        .collect();
    tessera_core::StateSnapshot { monitors, ..tessera_core::StateSnapshot::default() }
}

/// The shapes of `output`, with nested lists of shapes flattened.
pub(crate) fn shapes(output: &egui::FullOutput) -> Vec<Shape> {
    fn flatten(shape: &Shape, out: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        flatten(&clipped.shape, &mut out);
    }
    out
}

/// The filled rectangles of `shapes`, with their fill.
pub(crate) fn filled_rects(shapes: &[Shape]) -> Vec<(egui::Rect, egui::Color32)> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT => Some((r.rect, r.fill)),
            _ => None,
        })
        .collect()
}

/// A frame of a headless context in the `theme` of the settings, with `events` as its input.
pub(crate) fn frame(egui_ctx: &egui::Context, events: Vec<egui::Event>, body: impl FnMut(&mut Ui)) -> egui::FullOutput {
    let mut body = body;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..egui::RawInput::default()
    };
    egui_ctx.run(input, |c| {
        // As the application does at the start of every frame.
        super::theme::follow(c);
        egui::CentralPanel::default().show(c, |ui| body(ui));
    })
}

/// A headless context with the settings' styles in `theme`.
pub(crate) fn themed(theme: egui::Theme) -> egui::Context {
    let egui_ctx = egui::Context::default();
    super::theme::install(&egui_ctx);
    egui_ctx.set_theme(theme);
    egui_ctx
}

/// The events of a click (press and release of the primary button) at `pos`.
pub(crate) fn click(pos: egui::Pos2) -> [Vec<egui::Event>; 2] {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    [vec![egui::Event::PointerMoved(pos), button(true)], vec![button(false)]]
}

/// Whether one of `texts` is exactly `text`.
pub(crate) fn shows(texts: &[String], text: &str) -> bool {
    texts.iter().any(|t| t == text)
}

/// Whether one of `texts` contains `part`.
pub(crate) fn shows_part(texts: &[String], part: &str) -> bool {
    texts.iter().any(|t| t.contains(part))
}

/// The colour a text shape is drawn in.
pub(crate) fn drawn_color(text: &egui::epaint::TextShape) -> egui::Color32 {
    let own = text.galley.job.sections.first().map_or(egui::Color32::PLACEHOLDER, |s| s.format.color);
    match text.override_text_color {
        Some(c) => c,
        None if own == egui::Color32::PLACEHOLDER => text.fallback_color,
        None => own,
    }
}

/// The text shapes of `out` with their text, colour and rectangle.
pub(crate) fn drawn_texts(out: &egui::FullOutput) -> Vec<(String, egui::Color32, egui::Rect)> {
    shapes(out)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                drawn_color(text),
                egui::Rect::from_min_size(text.pos, text.galley.size()),
            )),
            _ => None,
        })
        .collect()
}

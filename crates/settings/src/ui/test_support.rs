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

/// Whether one of `texts` is exactly `text`.
pub(crate) fn shows(texts: &[String], text: &str) -> bool {
    texts.iter().any(|t| t == text)
}

/// Whether one of `texts` contains `part`.
pub(crate) fn shows_part(texts: &[String], part: &str) -> bool {
    texts.iter().any(|t| t.contains(part))
}

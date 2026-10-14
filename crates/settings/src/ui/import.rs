//! "Import from komorebi": choose the komorebi files, preview the converted configuration and
//! the migration report, then load the result into the editor (nothing is written until the
//! user saves).

use std::path::PathBuf;

use eframe::egui::{self, RichText};

use crate::backend::config::{self as adapter, KomorebiFiles, MigrationPreview};
use crate::strings as s;

use super::widgets;

/// State of the dialog.
#[derive(Debug, Default)]
pub(crate) struct ImportDialog {
    paths: [String; 5],
    pub(crate) pending: bool,
    pub(crate) result: Option<Result<MigrationPreview, String>>,
    show_report: bool,
}

/// What the dialog asks the application to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportAction {
    None,
    Close,
    Preview(KomorebiFiles),
    Load(String),
}

const LABELS: [&str; 5] = ["komorebi.json", "applications.json", "whkdrc", "komorebi.ahk", "komorebi.bar.json"];

fn to_strings(files: &KomorebiFiles) -> [String; 5] {
    let f = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    [f(&files.komorebi_json), f(&files.applications_json), f(&files.whkdrc), f(&files.ahk), f(&files.bar_json)]
}

fn to_files(paths: &[String; 5]) -> KomorebiFiles {
    let p = |s: &String| (!s.trim().is_empty()).then(|| PathBuf::from(s.trim()));
    KomorebiFiles {
        komorebi_json: p(&paths[0]),
        applications_json: p(&paths[1]),
        whkdrc: p(&paths[2]),
        ahk: p(&paths[3]),
        bar_json: p(&paths[4]),
    }
}

impl ImportDialog {
    /// A dialog prefilled with the files found in the standard locations.
    pub(crate) fn discovered() -> Self {
        Self { paths: to_strings(&adapter::discover_komorebi()), ..Self::default() }
    }

    pub(crate) fn show(&mut self, egui_ctx: &egui::Context) -> ImportAction {
        let mut action = ImportAction::None;
        let mut open = true;
        egui::Window::new(s::IMPORT_TITLE).open(&mut open).default_size([720.0, 560.0]).show(egui_ctx, |ui| {
            widgets::hint(ui, s::IMPORT_INTRO);
            egui::Grid::new("import-files").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                for (i, label) in LABELS.iter().enumerate() {
                    ui.label(*label);
                    ui.add(egui::TextEdit::singleline(&mut self.paths[i]).desired_width(480.0).hint_text("not used"));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Find the other files next to komorebi.json").clicked() && !self.paths[0].trim().is_empty() {
                    self.paths = to_strings(&adapter::discover_near(std::path::Path::new(self.paths[0].trim())));
                }
                if ui.add_enabled(!self.pending, egui::Button::new(s::IMPORT_PREVIEW)).clicked() {
                    self.pending = true;
                    action = ImportAction::Preview(to_files(&self.paths));
                }
                if self.pending {
                    ui.spinner();
                }
            });
            ui.separator();
            match &self.result {
                None => {}
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(widgets::ERROR));
                }
                Some(Ok(preview)) => {
                    let [m, a, sk] = preview.counts;
                    ui.label(format!("Migrated: {m}, approximated: {a}, skipped: {sk}"));
                    if preview.has_hotkeys {
                        ui.label(
                            RichText::new(
                                "Hotkeys were converted: stop whkd/AutoHotkey before starting Tessera, or disable them in [hotkeys].",
                            )
                            .color(widgets::WARNING),
                        );
                    }
                    for p in &preview.problems {
                        ui.label(RichText::new(p).color(widgets::WARNING));
                    }
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.show_report, false, "Resulting tessera.toml");
                        ui.selectable_value(&mut self.show_report, true, "Migration report");
                    });
                    let mut text = if self.show_report { preview.report.clone() } else { preview.toml.clone() };
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut text).code_editor().interactive(false).desired_width(f32::INFINITY));
                    });
                    if ui.button(s::IMPORT_LOAD).clicked() {
                        action = ImportAction::Load(preview.toml.clone());
                    }
                }
            }
        });
        if !open {
            return ImportAction::Close;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_roundtrip() {
        let files = KomorebiFiles {
            komorebi_json: Some("C:/k/komorebi.json".into()),
            whkdrc: Some("w".into()),
            ..KomorebiFiles::default()
        };
        let strings = to_strings(&files);
        assert_eq!(strings[1], "");
        assert_eq!(to_files(&strings), files);
    }
}

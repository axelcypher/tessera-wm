//! "Import from komorebi / yasb": choose the komorebi files and/or yasb's bar configuration,
//! preview the converted configuration and the migration report, then load the result into the
//! editor (nothing is written until the user saves).

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::backend::config::{self as adapter, KomorebiFiles, MigrationPreview};
use crate::strings as s;

use super::widgets;

/// Where the answer of a file dialog arrives (see [`crate::platform::pick_file`]).
type PickedFile = std::sync::mpsc::Receiver<Result<Option<PathBuf>, String>>;

/// State of the dialog.
#[derive(Debug, Default)]
pub(crate) struct ImportDialog {
    paths: [String; 7],
    pub(crate) pending: bool,
    pub(crate) result: Option<Result<MigrationPreview, String>>,
    show_report: bool,
    /// A file dialog that is open: the field it fills in and where its answer arrives.
    picking: Option<(usize, PickedFile)>,
    /// Why the last file dialog could not be shown.
    pick_error: Option<String>,
}

/// The kinds of file of each field for the file dialog: label and extensions.
const FILE_KINDS: [(&str, &[&str]); 7] = [
    ("komorebi.json", &["json"]),
    ("applications.json", &["json"]),
    ("whkdrc", &["*"]),
    ("AutoHotkey scripts", &["ahk"]),
    ("komorebi.bar.json", &["json"]),
    ("YAML files", &["yaml", "yml"]),
    ("Style sheets", &["css"]),
];

/// What the dialog asks the application to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportAction {
    None,
    Close,
    Preview(KomorebiFiles),
    Load(String),
}

const LABELS: [&str; 7] = [
    "komorebi.json",
    "applications.json",
    "whkdrc",
    "komorebi.ahk",
    "komorebi.bar.json",
    "yasb config.yaml",
    "yasb styles.css",
];

/// Index of yasb's `config.yaml` and `styles.css` in the fields.
const YASB_CONFIG: usize = 5;
const YASB_STYLES: usize = 6;

fn to_strings(files: &KomorebiFiles) -> [String; 7] {
    let f = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    [
        f(&files.komorebi_json),
        f(&files.applications_json),
        f(&files.whkdrc),
        f(&files.ahk),
        f(&files.bar_json),
        f(&files.yasb_config),
        f(&files.yasb_styles),
    ]
}

fn to_files(paths: &[String; 7]) -> KomorebiFiles {
    let p = |s: &String| (!s.trim().is_empty()).then(|| PathBuf::from(s.trim()));
    KomorebiFiles {
        komorebi_json: p(&paths[0]),
        applications_json: p(&paths[1]),
        whkdrc: p(&paths[2]),
        ahk: p(&paths[3]),
        bar_json: p(&paths[4]),
        yasb_config: p(&paths[YASB_CONFIG]),
        yasb_styles: p(&paths[YASB_STYLES]),
    }
}

/// The hint of an empty field.
fn placeholder(index: usize, paths: &[String; 7]) -> String {
    if index != YASB_STYLES {
        return "not used".to_owned();
    }
    // Like `tesserac migrate --yasb`: the stylesheet next to config.yaml.
    match adapter::yasb_styles_path(&to_files(paths)) {
        Some(found) => format!("{} (next to config.yaml)", found.display()),
        None => "styles.css next to config.yaml, if there is one".to_owned(),
    }
}

impl ImportDialog {
    /// A dialog prefilled with the files found in the standard locations.
    pub(crate) fn discovered() -> Self {
        Self { paths: to_strings(&adapter::discover_komorebi()), ..Self::default() }
    }

    /// Takes the answer of an open file dialog, if it has arrived.
    fn poll_picked(&mut self, egui_ctx: &egui::Context) {
        let Some((field, rx)) = &self.picking else { return };
        match rx.try_recv() {
            Ok(Ok(Some(path))) => {
                self.paths[*field] = path.display().to_string();
                self.picking = None;
            }
            Ok(Ok(None)) => self.picking = None,
            Ok(Err(e)) => {
                self.pick_error = Some(e);
                self.picking = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => egui_ctx.request_repaint_after(Duration::from_millis(100)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picking = None,
        }
    }

    pub(crate) fn show(&mut self, egui_ctx: &egui::Context) -> ImportAction {
        let mut action = ImportAction::None;
        let mut open = true;
        self.poll_picked(egui_ctx);
        egui::Window::new(s::IMPORT_TITLE).open(&mut open).default_size([720.0, 560.0]).show(egui_ctx, |ui| {
            widgets::hint(ui, s::IMPORT_INTRO);
            egui::Grid::new("import-files").num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
                for (i, label) in LABELS.iter().enumerate() {
                    let hint = placeholder(i, &self.paths);
                    ui.label(*label);
                    ui.add(egui::TextEdit::singleline(&mut self.paths[i]).desired_width(420.0).hint_text(hint));
                    let busy = self.picking.is_some();
                    if ui.add_enabled(!busy, egui::Button::new("Browse…")).on_hover_text("Choose the file").clicked() {
                        let (kind, extensions) = FILE_KINDS[i];
                        let title = format!("Choose {label}");
                        self.pick_error = None;
                        self.picking = Some((i, crate::platform::pick_file(&title, kind, extensions)));
                    }
                    ui.end_row();
                }
            });
            if let Some(e) = &self.pick_error {
                ui.label(RichText::new(e).color(widgets::warning()));
            }
            widgets::hint(ui, s::IMPORT_YASB_HINT);
            ui.horizontal(|ui| {
                if ui.button("Find the other files next to komorebi.json").clicked() && !self.paths[0].trim().is_empty() {
                    // The yasb files are not next to komorebi.json; keep what was entered.
                    let yasb = [self.paths[YASB_CONFIG].clone(), self.paths[YASB_STYLES].clone()];
                    self.paths = to_strings(&adapter::discover_near(std::path::Path::new(self.paths[0].trim())));
                    [self.paths[YASB_CONFIG], self.paths[YASB_STYLES]] = yasb;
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
                    ui.label(RichText::new(e).color(widgets::error()));
                }
                Some(Ok(preview)) => {
                    let [m, a, sk] = preview.counts;
                    ui.label(format!("Migrated: {m}, approximated: {a}, skipped: {sk}"));
                    if preview.has_hotkeys {
                        ui.label(
                            RichText::new(
                                "Hotkeys were converted: stop whkd/AutoHotkey before starting Tessera, or disable them in [hotkeys].",
                            )
                            .color(widgets::warning()),
                        );
                    }
                    for p in &preview.problems {
                        ui.label(RichText::new(p).color(widgets::warning()));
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
            yasb_config: Some("C:/u/.config/yasb/config.yaml".into()),
            ..KomorebiFiles::default()
        };
        let strings = to_strings(&files);
        assert_eq!(strings[1], "");
        assert_eq!(strings[YASB_CONFIG], "C:/u/.config/yasb/config.yaml");
        assert_eq!(to_files(&strings), files);
        assert_eq!(placeholder(0, &strings), "not used");
        assert!(placeholder(YASB_STYLES, &strings).contains("next to config.yaml"));
    }

    /// B21: every field has a file dialog ("Browse…"); its answer fills the field.
    #[test]
    fn browse_fills_the_field() {
        assert_eq!(FILE_KINDS.len(), LABELS.len());
        assert!(FILE_KINDS.iter().all(|(label, ext)| !label.is_empty() && !ext.is_empty()));
        let mut dialog = ImportDialog::default();
        let (tx, rx) = std::sync::mpsc::channel();
        dialog.picking = Some((YASB_CONFIG, rx));
        let egui_ctx = egui::Context::default();
        let _ = egui_ctx.run(egui::RawInput::default(), |c| {
            assert_eq!(dialog.show(c), ImportAction::None);
        });
        assert!(dialog.picking.is_some(), "still waiting");
        tx.send(Ok(Some(PathBuf::from("C:/u/.config/yasb/config.yaml")))).unwrap();
        let _ = egui_ctx.run(egui::RawInput::default(), |c| {
            dialog.show(c);
        });
        assert!(dialog.picking.is_none());
        assert_eq!(PathBuf::from(&dialog.paths[YASB_CONFIG]), PathBuf::from("C:/u/.config/yasb/config.yaml"));
        let (tx, rx) = std::sync::mpsc::channel();
        dialog.picking = Some((0, rx));
        tx.send(Err("no dialog here".into())).unwrap();
        let _ = egui_ctx.run(egui::RawInput::default(), |c| {
            dialog.show(c);
        });
        assert_eq!(dialog.pick_error.as_deref(), Some("no dialog here"));
    }
}

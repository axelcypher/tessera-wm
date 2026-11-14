//! "Import settings" (the ⋯ menu): the settings of the window manager, hotkey program or bar the
//! user had before. **Choose files…** (several at once) or **Look in the usual places**; the
//! files are sorted by what they hold (their content tells, see
//! [`crate::backend::config::detect_file`]) and listed by meaning — window settings, app rules,
//! hotkeys, bar, bar styles —, each with a tick and **Change…**. The preview counts what was
//! imported, approximated and skipped and lists the latter by setting; **Load into the editor**
//! replaces the editor's settings (nothing is written until the user saves).
//!
//! The client's decision of 14.11.2026: the dialog never names the programs the files come from
//! (nor shows the files' paths, whose folders and names usually contain those names); the
//! importer simply supports them.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::backend::config::{self as adapter, FileKind, KomorebiFiles, MigrationPreview, PreviewItem};
use crate::strings as s;

use super::{kit, theme, widgets};

/// The kinds of settings the dialog lists, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Slot {
    Windows,
    Rules,
    Hotkeys,
    Bar,
    Styles,
}

impl Slot {
    const ALL: [Self; 5] = [Self::Windows, Self::Rules, Self::Hotkeys, Self::Bar, Self::Styles];

    fn of(kind: FileKind) -> Self {
        match kind {
            FileKind::KomorebiJson => Self::Windows,
            FileKind::ApplicationsJson => Self::Rules,
            FileKind::Whkdrc | FileKind::Ahk => Self::Hotkeys,
            FileKind::BarJson | FileKind::YasbConfig => Self::Bar,
            FileKind::YasbStyles => Self::Styles,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Windows => s::IMPORT_KIND_WINDOWS,
            Self::Rules => s::IMPORT_KIND_RULES,
            Self::Hotkeys => s::IMPORT_KIND_HOTKEYS,
            Self::Bar => s::IMPORT_KIND_BAR,
            Self::Styles => s::IMPORT_KIND_STYLES,
        }
    }

    /// The file of this kind in `files`.
    fn file(self, files: &KomorebiFiles) -> Option<&PathBuf> {
        match self {
            Self::Windows => files.komorebi_json.as_ref(),
            Self::Rules => files.applications_json.as_ref(),
            Self::Hotkeys => files.whkdrc.as_ref().or(files.ahk.as_ref()),
            Self::Bar => files.yasb_config.as_ref().or(files.bar_json.as_ref()),
            Self::Styles => files.yasb_styles.as_ref(),
        }
    }

    /// `files` without the file of this kind.
    fn clear(self, files: &mut KomorebiFiles) {
        match self {
            Self::Windows => files.komorebi_json = None,
            Self::Rules => files.applications_json = None,
            Self::Hotkeys => (files.whkdrc, files.ahk) = (None, None),
            Self::Bar => (files.yasb_config, files.bar_json) = (None, None),
            Self::Styles => files.yasb_styles = None,
        }
    }
}

/// The files of a file dialog with what they hold (or why they cannot be read).
type Detected = Vec<(PathBuf, Result<Option<FileKind>, String>)>;

/// What the dialog is waiting for.
#[derive(Debug)]
enum Waiting {
    /// The answer of "Choose files…".
    Files(Receiver<Result<Vec<PathBuf>, String>>),
    /// The answer of "Change…" of a kind.
    One(Slot, Receiver<Result<Option<PathBuf>, String>>),
    /// What the chosen files hold (read on a background thread); for "Change…", its kind.
    Detecting(Option<Slot>, Receiver<Detected>),
}

/// State of the dialog.
#[derive(Debug, Default)]
pub(crate) struct ImportDialog {
    /// The files found or chosen.
    files: KomorebiFiles,
    /// The kinds whose tick the user cleared.
    off: BTreeSet<Slot>,
    /// "Look in the usual places" found nothing.
    nothing_found: bool,
    /// A preview was asked for and has not arrived yet.
    pub(crate) pending: bool,
    pub(crate) result: Option<Result<MigrationPreview, String>>,
    /// The files changed since the last preview was asked for.
    dirty: bool,
    waiting: Option<Waiting>,
    /// What the last file dialog or file could not do (in neutral words).
    notice: Option<String>,
}

/// What the dialog asks the application to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportAction {
    None,
    Close,
    Preview(KomorebiFiles),
    Load(String),
}

/// The file dialogs show every file: the content tells what a file holds.
const ANY_FILE: &[&str] = &["*"];

/// "N settings imported, N approximated, N skipped".
fn counts_line([imported, approximated, skipped]: [usize; 3]) -> String {
    let settings = if imported == 1 { "setting" } else { "settings" };
    format!("{imported} {settings} imported, {approximated} approximated, {skipped} skipped")
}

/// The notice about files that hold nothing to import.
fn unknown_notice(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some(s::IMPORT_UNKNOWN_ONE.to_owned()),
        n => Some(format!("{n} {}", s::IMPORT_UNKNOWN_MANY)),
    }
}

/// Reads `paths` on a background thread and tells what each holds.
fn detect_in_background(paths: Vec<PathBuf>) -> Receiver<Detected> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("import-detect".into()).spawn({
        let paths = paths.clone();
        let tx = tx.clone();
        move || {
            let detected = paths.into_iter().map(|p| (p.clone(), adapter::detect_file(&p))).collect();
            let _ = tx.send(detected);
        }
    });
    if spawned.is_err() {
        let _ = tx.send(paths.into_iter().map(|p| (p, Err("Cannot read the file.".to_owned()))).collect());
    }
    rx
}

impl ImportDialog {
    /// The files the preview converts: the ones found or chosen, without the ones whose tick was
    /// cleared.
    pub(crate) fn selection(&self) -> KomorebiFiles {
        let mut files = self.files.clone();
        for slot in &self.off {
            slot.clear(&mut files);
        }
        files
    }

    /// The kinds that have a file.
    fn found(&self) -> Vec<Slot> {
        Slot::ALL.into_iter().filter(|k| k.file(&self.files).is_some()).collect()
    }

    /// Takes the files of "Look in the usual places".
    pub(crate) fn take_found(&mut self, files: KomorebiFiles) {
        self.files = files;
        self.off.clear();
        self.notice = None;
        self.nothing_found = self.found().is_empty();
        self.dirty = true;
    }

    /// Puts the detected files into their places. `change`: the kind whose "Change…" chose them.
    pub(crate) fn take_detected(&mut self, change: Option<Slot>, detected: Detected) {
        let mut unknown = 0;
        let mut notice = None;
        for (path, kind) in detected {
            match kind {
                Ok(Some(kind)) => {
                    let slot = Slot::of(kind);
                    if let Some(wanted) = change.filter(|w| *w != slot) {
                        notice = Some(format!(
                            "That file holds {}, not {}; it was put there.",
                            slot.label().to_lowercase(),
                            wanted.label().to_lowercase()
                        ));
                    }
                    adapter::place_file(&mut self.files, kind, path);
                    self.off.remove(&slot);
                    self.nothing_found = false;
                    self.dirty = true;
                }
                Ok(None) => unknown += 1,
                Err(e) => notice = Some(e),
            }
        }
        self.notice = notice.or_else(|| unknown_notice(unknown));
    }

    /// Takes the answer of a file dialog or of the detection, if it has arrived.
    fn poll(&mut self, egui_ctx: &egui::Context) {
        let Some(waiting) = self.waiting.take() else { return };
        let still = |w| {
            egui_ctx.request_repaint_after(Duration::from_millis(100));
            Some(w)
        };
        self.waiting = match waiting {
            Waiting::Files(rx) => match rx.try_recv() {
                Ok(Ok(paths)) if paths.is_empty() => None,
                Ok(Ok(paths)) => still(Waiting::Detecting(None, detect_in_background(paths))),
                Ok(Err(e)) => {
                    self.notice = Some(e);
                    None
                }
                Err(TryRecvError::Empty) => still(Waiting::Files(rx)),
                Err(TryRecvError::Disconnected) => None,
            },
            Waiting::One(slot, rx) => match rx.try_recv() {
                Ok(Ok(Some(path))) => still(Waiting::Detecting(Some(slot), detect_in_background(vec![path]))),
                Ok(Ok(None)) => None,
                Ok(Err(e)) => {
                    self.notice = Some(e);
                    None
                }
                Err(TryRecvError::Empty) => still(Waiting::One(slot, rx)),
                Err(TryRecvError::Disconnected) => None,
            },
            Waiting::Detecting(change, rx) => match rx.try_recv() {
                Ok(detected) => {
                    self.take_detected(change, detected);
                    None
                }
                Err(TryRecvError::Empty) => still(Waiting::Detecting(change, rx)),
                Err(TryRecvError::Disconnected) => None,
            },
        };
    }

    pub(crate) fn show(&mut self, egui_ctx: &egui::Context) -> ImportAction {
        let mut action = ImportAction::None;
        let mut open = true;
        self.poll(egui_ctx);
        egui::Window::new(s::IMPORT_TITLE).open(&mut open).default_size([560.0, 520.0]).collapsible(false).show(
            egui_ctx,
            |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                    action = self.body(ui);
                });
            },
        );
        if !open {
            return ImportAction::Close;
        }
        // The preview follows the files: asked for once nothing else is pending (a change made
        // while one is converted asks again when it has arrived).
        if action == ImportAction::None && self.dirty && !self.pending {
            self.dirty = false;
            let files = self.selection();
            if files == KomorebiFiles::default() {
                self.result = None;
            } else {
                self.pending = true;
                self.result = None;
                action = ImportAction::Preview(files);
            }
        }
        action
    }

    fn body(&mut self, ui: &mut egui::Ui) -> ImportAction {
        let p = theme::palette();
        ui.label(RichText::new(s::IMPORT_INTRO).color(p.weak));
        ui.add_space(theme::GAP_L);
        let busy = self.waiting.is_some();
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(s::IMPORT_CHOOSE)).on_hover_text(s::IMPORT_CHOOSE_HINT).clicked()
            {
                self.notice = None;
                self.waiting =
                    Some(Waiting::Files(crate::platform::pick_files(s::IMPORT_CHOOSE, s::IMPORT_TITLE, ANY_FILE)));
            }
            if ui.add_enabled(!busy, egui::Button::new(s::IMPORT_LOOK)).on_hover_text(s::IMPORT_LOOK_HINT).clicked() {
                self.take_found(adapter::discover_usual());
            }
            if busy {
                ui.spinner();
            }
        });
        if let Some(n) = &self.notice {
            ui.label(RichText::new(n).color(widgets::warning()));
        }
        let found = self.found();
        if found.is_empty() {
            ui.add_space(theme::GAP_L);
            let text = if self.nothing_found { s::IMPORT_NOTHING_FOUND } else { s::IMPORT_EMPTY };
            ui.label(widgets::unset_text(text));
            return ImportAction::None;
        }
        kit::section(ui, s::IMPORT_FOUND, None, |ui| {
            for slot in found {
                ui.horizontal(|ui| {
                    let mut used = !self.off.contains(&slot);
                    if ui.checkbox(&mut used, slot.label()).on_hover_text(s::IMPORT_USE_HINT).changed() {
                        if used {
                            self.off.remove(&slot);
                        } else {
                            self.off.insert(slot);
                        }
                        self.dirty = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let change = egui::Button::new(s::IMPORT_CHANGE);
                        if ui.add_enabled(!busy, change).on_hover_text(s::IMPORT_CHANGE_HINT).clicked() {
                            self.notice = None;
                            let title = format!("{} – {}", s::IMPORT_TITLE, slot.label());
                            let rx = crate::platform::pick_file(&title, slot.label(), ANY_FILE);
                            self.waiting = Some(Waiting::One(slot, rx));
                        }
                    });
                });
            }
        });
        self.preview(ui)
    }

    fn preview(&self, ui: &mut egui::Ui) -> ImportAction {
        let mut action = ImportAction::None;
        kit::section_title(ui, None, s::IMPORT_PREVIEW, None);
        if self.pending {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(s::IMPORT_CONVERTING).color(theme::palette().weak));
            });
            return action;
        }
        match &self.result {
            None => {
                ui.label(widgets::unset_text(s::IMPORT_EMPTY));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(adapter::neutral_text(e)).color(widgets::error()));
            }
            Some(Ok(preview)) => {
                kit::card(ui, |ui| {
                    ui.label(RichText::new(counts_line(preview.counts)).strong());
                    if preview.has_hotkeys {
                        ui.label(RichText::new(s::IMPORT_HOTKEYS_NOTE).color(widgets::warning()));
                    }
                    items(ui, s::IMPORT_APPROXIMATED, &preview.approximated);
                    items(ui, s::IMPORT_SKIPPED, &preview.skipped);
                    if !preview.problems.is_empty() {
                        ui.add_space(theme::GAP_L);
                        ui.label(RichText::new(s::IMPORT_PROBLEMS).strong());
                        for p in &preview.problems {
                            ui.label(RichText::new(adapter::neutral_text(p)).color(widgets::warning()));
                        }
                    }
                });
                ui.add_space(theme::GAP_L);
                if widgets::primary_button(ui, true, s::IMPORT_LOAD).on_hover_text(s::IMPORT_LOAD_HINT).clicked() {
                    action = ImportAction::Load(preview.toml.clone());
                }
            }
        }
        action
    }
}

/// A list of approximated or skipped settings under its title: "Bar: what happened".
fn items(ui: &mut egui::Ui, title: &str, items: &[PreviewItem]) {
    if items.is_empty() {
        return;
    }
    ui.add_space(theme::GAP_L);
    ui.label(RichText::new(format!("{title} ({})", items.len())).strong());
    for item in items {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_S;
            ui.label(RichText::new(format!("{}:", item.setting)).color(theme::palette().text));
            ui.label(RichText::new(adapter::neutral_text(&item.message)).color(theme::palette().weak));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The texts a frame drew.
    fn texts(output: &egui::FullOutput) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    /// Draws the dialog for a few frames and returns the texts of the last one and the last action.
    pub(crate) fn draw(dialog: &mut ImportDialog) -> (Vec<String>, ImportAction) {
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        let mut last = (Vec::new(), ImportAction::None);
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 1600.0))),
                ..egui::RawInput::default()
            };
            let mut action = ImportAction::None;
            let output = egui_ctx.run(input, |c| action = dialog.show(c));
            last = (texts(&output), action);
        }
        last
    }

    /// Draws the content of the dialog on a large panel (a long preview is not cut off by the
    /// window's scroll area) and returns its texts.
    pub(crate) fn draw_body(dialog: &mut ImportDialog) -> Vec<String> {
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        let mut texts_drawn = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 3000.0))),
                ..egui::RawInput::default()
            };
            let output = egui_ctx.run(input, |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    dialog.body(ui);
                });
            });
            texts_drawn = texts(&output);
        }
        texts_drawn
    }

    /// Files of every kind, at paths that name the programs (as the user's files do).
    fn every_kind() -> KomorebiFiles {
        KomorebiFiles {
            komorebi_json: Some("C:/Users/u/komorebi.json".into()),
            applications_json: Some("C:/Users/u/applications.json".into()),
            whkdrc: Some("C:/Users/u/.config/whkdrc".into()),
            ahk: None,
            bar_json: None,
            yasb_config: Some("C:/Users/u/.config/yasb/config.yaml".into()),
            yasb_styles: Some("C:/Users/u/.config/yasb/styles.css".into()),
        }
    }

    fn preview() -> MigrationPreview {
        let item = |setting: &str, message: &str| PreviewItem { setting: setting.into(), message: message.into() };
        MigrationPreview {
            toml: "[bar]\nenabled = true\n".into(),
            report: "# Imported settings\n".into(),
            counts: [12, 2, 1],
            approximated: vec![item("Bar", "the bar does not reserve space"), item("Hotkeys", "alt+n → per app")],
            skipped: vec![item("Window settings", "option 'something_new' has no Tessera equivalent")],
            problems: vec!["bar.height: a warning".into()],
            has_hotkeys: true,
        }
    }

    fn assert_neutral(texts: &[String]) {
        for t in texts {
            assert!(!s::names_other_programs(t), "names another program: {t:?}");
        }
    }

    /// Empty: the two ways to find files and the empty state, no program named.
    #[test]
    fn empty_dialog() {
        let mut dialog = ImportDialog::default();
        let (texts, action) = draw(&mut dialog);
        assert_eq!(action, ImportAction::None, "no preview without files");
        for expected in [s::IMPORT_TITLE, s::IMPORT_CHOOSE, s::IMPORT_LOOK, s::IMPORT_EMPTY] {
            assert!(texts.iter().any(|t| t == expected), "{expected} in {texts:?}");
        }
        assert_neutral(&texts);
        dialog.take_found(KomorebiFiles::default());
        let (texts, _) = draw(&mut dialog);
        assert!(texts.iter().any(|t| t == s::IMPORT_NOTHING_FOUND), "{texts:?}");
        assert_neutral(&texts);
    }

    /// Found files are listed by meaning with a tick and "Change…", without their paths; the
    /// preview is asked for with the files that are ticked.
    #[test]
    fn found_files_by_meaning() {
        let mut dialog = ImportDialog::default();
        dialog.take_found(every_kind());
        let (texts, action) = draw(&mut dialog);
        assert_eq!(action, ImportAction::None, "the first frame asked already");
        assert!(dialog.pending, "a preview was asked for");
        for slot in Slot::ALL {
            assert!(texts.iter().any(|t| t == slot.label()), "{} in {texts:?}", slot.label());
        }
        assert_eq!(texts.iter().filter(|t| *t == s::IMPORT_CHANGE).count(), 5, "{texts:?}");
        assert!(texts.iter().any(|t| t == s::IMPORT_CONVERTING), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("C:/") || t.contains(".json")), "no paths: {texts:?}");
        assert_neutral(&texts);

        // The first frame's action carries the files.
        let mut dialog = ImportDialog::default();
        dialog.take_found(every_kind());
        let egui_ctx = egui::Context::default();
        let mut action = ImportAction::None;
        let _ = egui_ctx.run(egui::RawInput::default(), |c| action = dialog.show(c));
        assert_eq!(action, ImportAction::Preview(every_kind()));

        // Clearing a tick leaves that file out (and asks again once the pending one arrived).
        dialog.off.insert(Slot::Hotkeys);
        dialog.dirty = true;
        dialog.pending = false;
        let _ = egui_ctx.run(egui::RawInput::default(), |c| action = dialog.show(c));
        assert_eq!(action, ImportAction::Preview(KomorebiFiles { whkdrc: None, ..every_kind() }));
    }

    /// The preview: the counts, the hotkey note, the approximated and skipped settings by
    /// setting, and "Load into the editor", which hands over the converted text.
    #[test]
    fn preview_and_load() {
        let mut dialog = ImportDialog::default();
        dialog.take_found(every_kind());
        dialog.dirty = false;
        dialog.result = Some(Ok(preview()));
        let texts = draw_body(&mut dialog);
        for expected in [
            "12 settings imported, 2 approximated, 1 skipped",
            s::IMPORT_HOTKEYS_NOTE,
            "Approximated (2)",
            "Skipped (1)",
            "Bar:",
            "the bar does not reserve space",
            "Window settings:",
            s::IMPORT_PROBLEMS,
            s::IMPORT_LOAD,
        ] {
            assert!(texts.iter().any(|t| t == expected), "{expected} in {texts:?}");
        }
        assert_neutral(&texts);
        assert_eq!(counts_line([1, 0, 0]), "1 setting imported, 0 approximated, 0 skipped");

        // A failed conversion shows its (neutral) error.
        dialog.result = Some(Err(adapter::NO_FILES.to_owned()));
        let texts = draw_body(&mut dialog);
        assert!(texts.iter().any(|t| t == adapter::NO_FILES), "{texts:?}");
        assert_neutral(&texts);
    }

    /// Files chosen in the file dialog go to the place their content tells; a file that holds
    /// nothing to import is reported without its name.
    #[test]
    fn detected_files_are_sorted_in() {
        let mut dialog = ImportDialog::default();
        dialog.take_detected(
            None,
            vec![
                ("C:/a/one".into(), Ok(Some(FileKind::Ahk))),
                ("C:/a/two".into(), Ok(Some(FileKind::YasbConfig))),
                ("C:/a/notes.txt".into(), Ok(None)),
            ],
        );
        assert_eq!(dialog.found(), vec![Slot::Hotkeys, Slot::Bar]);
        assert_eq!(dialog.selection().ahk, Some(PathBuf::from("C:/a/one")));
        assert_eq!(dialog.notice.as_deref(), Some(s::IMPORT_UNKNOWN_ONE));
        assert!(dialog.dirty);
        // A hotkey file replaces the script; "Change…" of another kind says where it went.
        dialog.take_detected(Some(Slot::Windows), vec![("C:/a/three".into(), Ok(Some(FileKind::Whkdrc)))]);
        let files = dialog.selection();
        assert_eq!((files.whkdrc, files.ahk), (Some(PathBuf::from("C:/a/three")), None));
        assert_eq!(dialog.notice.as_deref(), Some("That file holds hotkeys, not window settings; it was put there."));
        dialog.take_detected(None, vec![("x".into(), Ok(None)), ("y".into(), Ok(None))]);
        assert_eq!(dialog.notice.as_deref(), Some(format!("2 {}", s::IMPORT_UNKNOWN_MANY).as_str()));
        assert!(dialog.notice.iter().all(|n| !s::names_other_programs(n)));
    }

    /// The answer of "Choose files…" is read on a background thread and sorted in; a file dialog
    /// that cannot be shown says so.
    #[test]
    fn chosen_files_arrive() {
        let dir = std::env::temp_dir().join(format!("tessera-import-dialog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hotkeys = dir.join("keys");
        std::fs::write(&hotkeys, ".shell pwsh\nalt + h : focus left\n").unwrap();
        let mut dialog = ImportDialog::default();
        let (tx, rx) = std::sync::mpsc::channel();
        dialog.waiting = Some(Waiting::Files(rx));
        tx.send(Ok(vec![hotkeys.clone()])).unwrap();
        let egui_ctx = egui::Context::default();
        for _ in 0..200 {
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                dialog.show(c);
            });
            if dialog.waiting.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(dialog.waiting.is_none());
        assert_eq!(dialog.files.whkdrc, Some(hotkeys));
        let _ = std::fs::remove_dir_all(&dir);

        let (tx, rx) = std::sync::mpsc::channel();
        dialog.waiting = Some(Waiting::One(Slot::Bar, rx));
        tx.send(Err("cannot show the file dialog".into())).unwrap();
        let _ = egui_ctx.run(egui::RawInput::default(), |c| {
            dialog.show(c);
        });
        assert_eq!(dialog.notice.as_deref(), Some("cannot show the file dialog"));
    }
}

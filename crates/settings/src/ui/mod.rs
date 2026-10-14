//! The user interface (egui/eframe with the OpenGL renderer).
//!
//! The application repaints only on input and when the worker thread delivers a result (the
//! worker calls `request_repaint`); there is no animation loop. All IPC and file IO of the
//! running application happens on the worker thread.

mod advanced;
mod bar;
mod fx;
mod generic;
mod hotkeys_page;
mod import;
mod monitors;
mod pages;
mod rules_page;
mod widgets;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText, Ui};

use crate::backend::config as adapter;
use crate::backend::ipc::DaemonStatus;
use crate::document::{Document, Origin};
use crate::storage::{DiskState, StorageError};
use crate::strings as s;
use crate::validation::Severity;
use crate::worker::{CommandReason, Event, Job, ReadReason, Worker};

use pages::Page;
use widgets::{Action, Ctx, Live, NoticeKind, UiState};

/// Everything the window needs at start.
#[derive(Debug)]
pub struct Startup {
    /// The configuration file.
    pub path: PathBuf,
    /// `--config` as given (passed on when starting the daemon).
    pub config_arg: Option<PathBuf>,
    /// The loaded document.
    pub document: Document,
    /// Why the file could not be read (saving is then disabled).
    pub load_error: Option<String>,
    /// Page to open.
    pub page: Option<String>,
}

/// Opens the window and runs until it is closed.
pub fn run(startup: Startup) -> Result<(), String> {
    let size = 64;
    let icon = egui::IconData { rgba: crate::icon::rgba(size), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(s::APP_TITLE)
            .with_app_id("tessera-settings")
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([760.0, 480.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(s::APP_TITLE, options, Box::new(move |cc| Ok(Box::new(App::new(cc, startup)))))
        .map_err(|e| e.to_string())
}

/// A modal dialog.
#[derive(Debug)]
enum Dialog {
    ConfirmClose,
    Conflict(Box<DiskState>),
    PatchFailed(String),
    SaveRefused(String),
}

struct Notice {
    kind: NoticeKind,
    text: String,
}

struct App {
    path: PathBuf,
    config_arg: Option<PathBuf>,
    doc: Document,
    worker: Worker,
    page: Page,
    live: Live,
    state: UiState,
    notices: Vec<Notice>,
    load_error: Option<String>,
    saving: bool,
    close_after_save: bool,
    allow_close: bool,
    dialog: Option<Dialog>,
    external: Option<DiskState>,
    raw: advanced::RawEditor,
    import: Option<import::ImportDialog>,
    entered: Option<Page>,
}

/// Status of the daemon as a coloured label.
pub(crate) fn status_badge(ui: &mut Ui, live: &Live) {
    match &live.status {
        Some(DaemonStatus::Running { version }) => {
            ui.label(RichText::new(format!("⏺ {} ({version})", s::DAEMON_RUNNING)).color(widgets::OK));
        }
        Some(DaemonStatus::NotRunning) => {
            ui.label(RichText::new(format!("○ {}", s::DAEMON_NOT_RUNNING)).weak());
        }
        Some(DaemonStatus::Unreachable(e)) => {
            ui.label(RichText::new(format!("⚠ {}", s::DAEMON_UNREACHABLE)).color(widgets::WARNING)).on_hover_text(e);
        }
        Some(DaemonStatus::Unknown) | None => {
            ui.label(RichText::new(s::DAEMON_UNKNOWN).weak());
        }
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        let egui_ctx = cc.egui_ctx.clone();
        let worker = Worker::start(&startup.path, Arc::new(move || egui_ctx.request_repaint()));
        worker.send(Job::Ping);
        cc.egui_ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::System);
        let page = match startup.page.as_deref().map(Page::parse) {
            Some(Some(p)) => p,
            Some(None) => Page::General,
            None if startup.document.syntax_error().is_some() => Page::Advanced,
            None => Page::General,
        };
        let mut app = Self {
            path: startup.path,
            config_arg: startup.config_arg,
            doc: startup.document,
            worker,
            page,
            live: Live::default(),
            state: UiState::default(),
            notices: Vec::new(),
            load_error: startup.load_error,
            saving: false,
            close_after_save: false,
            allow_close: false,
            dialog: None,
            external: None,
            raw: advanced::RawEditor::default(),
            import: None,
            entered: None,
        };
        if let Some(e) = app.doc.layers().error.clone() {
            app.notice(
                NoticeKind::Error,
                format!(
                    "The machine configuration cannot be loaded, so its defaults and locks are not shown: {e}. \
                     Tessera refuses to start until an administrator fixes it."
                ),
            );
        }
        app
    }

    fn notice(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notices.push(Notice { kind, text: text.into() });
        if self.notices.len() > 4 {
            self.notices.remove(0);
        }
    }

    fn handle_events(&mut self, ctx: &egui::Context) {
        for event in self.worker.poll() {
            match event {
                Event::Status(status) => {
                    let became_running = status.is_running() && !self.live.running();
                    self.live.status = Some(status);
                    if became_running && matches!(self.page, Page::Rules | Page::Monitors) {
                        self.fetch_state();
                    }
                }
                Event::State(result) => {
                    self.live.snapshot_pending = false;
                    match result {
                        Ok(snapshot) => {
                            self.live.windows = crate::rules::open_windows(&snapshot);
                            self.live.snapshot = Some(*snapshot);
                            self.live.snapshot_error = None;
                        }
                        Err(e) => {
                            self.live.snapshot = None;
                            self.live.windows.clear();
                            self.live.snapshot_error = Some(e);
                        }
                    }
                }
                Event::Command { command, reason, result } => match (reason, result) {
                    (CommandReason::Reload, Ok(_)) => {
                        self.notice(NoticeKind::Success, "Saved; Tessera reloaded the configuration.")
                    }
                    (CommandReason::Reload, Err(e)) => {
                        self.notice(
                            NoticeKind::Error,
                            format!("Saved, but Tessera reported a problem when reloading: {e}"),
                        );
                    }
                    (CommandReason::User, Ok(msg)) => {
                        self.notice(NoticeKind::Success, msg.unwrap_or_else(|| format!("{command}: done")));
                    }
                    (CommandReason::User, Err(e)) => self.notice(NoticeKind::Error, format!("{command}: {e}")),
                },
                Event::Saved { text, result } => self.saved(ctx, &text, result),
                Event::Read { reason, result } => match result {
                    Ok(disk) => self.disk_read(reason, disk),
                    Err(e) => self.notice(NoticeKind::Error, e.to_string()),
                },
                Event::Layers(layers) => {
                    self.doc.set_layers(Arc::new(*layers));
                }
                Event::FileChanged => {
                    if !self.saving {
                        self.worker.send(Job::Read { path: self.path.clone(), reason: ReadReason::Changed });
                    }
                }
                Event::Packages(p) => {
                    self.live.packages = p;
                    self.live.packages_pending = false;
                    self.live.packages_loaded = true;
                }
                Event::StartStop(result) => match result {
                    Ok(m) => self.notice(NoticeKind::Success, m),
                    Err(e) => self.notice(NoticeKind::Error, e),
                },
                Event::Migration(result) => {
                    if let Some(dialog) = &mut self.import {
                        dialog.pending = false;
                        dialog.result = Some(result.map(|b| *b));
                    }
                }
            }
        }
    }

    fn disk_read(&mut self, reason: ReadReason, disk: DiskState) {
        match reason {
            ReadReason::Reload | ReadReason::Conflict => {
                self.doc.reload(disk);
                self.raw.reset();
                self.external = None;
                self.notice(NoticeKind::Info, "Reloaded tessera.toml from disk.");
            }
            ReadReason::Changed => {
                if disk.fingerprint == self.doc.disk().fingerprint {
                    return; // Our own save, or a touch without changes.
                }
                if self.doc.is_dirty() || self.raw.has_unapplied() {
                    self.external = Some(disk);
                } else {
                    self.doc.reload(disk);
                    self.raw.reset();
                    self.notice(NoticeKind::Info, "tessera.toml was changed by another program and has been reloaded.");
                }
            }
        }
    }

    fn fetch_state(&mut self) {
        if !self.live.snapshot_pending {
            self.live.snapshot_pending = true;
            self.worker.send(Job::FetchState);
        }
    }

    /// Starts saving; returns whether a save was started.
    fn save(&mut self) -> bool {
        if self.saving {
            return false;
        }
        if let Some(e) = &self.load_error {
            self.notice(NoticeKind::Error, format!("Saving is disabled because the file could not be read: {e}"));
            return false;
        }
        if !self.doc.can_save() {
            self.notice(NoticeKind::Error, s::SAVE_BLOCKED);
            return false;
        }
        match self.doc.render() {
            Ok(text) => {
                self.send_save(text, self.doc.disk().fingerprint);
                true
            }
            Err(e) => {
                self.dialog = Some(Dialog::PatchFailed(e.to_string()));
                false
            }
        }
    }

    fn send_save(&mut self, text: String, expected: crate::storage::Fingerprint) {
        self.saving = true;
        self.worker.send(Job::Save { path: self.path.clone(), text, bom: self.doc.disk().bom, expected });
    }

    fn saved(&mut self, ctx: &egui::Context, text: &str, result: Result<DiskState, StorageError>) {
        self.saving = false;
        match result {
            Ok(disk) => {
                self.doc.saved(text, disk);
                self.raw.reset();
                self.external = None;
                if !self.worker.is_watching() {
                    self.worker.watch(&self.path);
                }
                let watching = self
                    .doc
                    .effective_value(&crate::keypath::KeyPath::parse("daemon.watch_config"))
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(true);
                if self.live.running() && !watching {
                    self.worker
                        .send(Job::Command { command: "reload-configuration".into(), reason: CommandReason::Reload });
                } else if self.live.running() {
                    self.notice(NoticeKind::Success, "Saved. Tessera applies the changes automatically.");
                } else {
                    self.notice(NoticeKind::Success, "Saved. The changes apply when Tessera starts.");
                }
                if self.close_after_save {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(StorageError::Conflict(current)) => {
                self.close_after_save = false;
                self.dialog = Some(Dialog::Conflict(current));
            }
            Err(StorageError::Invalid(errors)) => {
                self.close_after_save = false;
                self.dialog = Some(Dialog::SaveRefused(errors.join("\n")));
            }
            Err(e) => {
                self.close_after_save = false;
                self.notice(NoticeKind::Error, format!("Not saved: {e}"));
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S))) {
            self.save();
        }
        let no_focus = ctx.memory(|m| m.focused().is_none());
        if no_focus && self.state.capture.is_none() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z))) {
                self.doc.undo();
            }
            if ctx.input_mut(|i| {
                i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y))
                    || i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))
            }) {
                self.doc.redo();
            }
        }
    }

    fn close_requests(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && (self.doc.is_dirty() || self.raw.has_unapplied())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::ConfirmClose);
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.menu_button(s::MENU_FILE, |ui| {
                if ui.button(s::OPEN_CONFIG_FOLDER).clicked() {
                    let dir = self.path.parent().map_or_else(adapter::config_dir, std::path::Path::to_path_buf);
                    self.state.actions.push(Action::OpenPath(dir));
                    ui.close();
                }
                if ui.button(s::OPEN_LOGS).clicked() {
                    self.state.actions.push(Action::OpenPath(adapter::log_dir()));
                    ui.close();
                }
                if ui.button(s::IMPORT_KOMOREBI).clicked() {
                    self.state.actions.push(Action::OpenImport);
                    ui.close();
                }
                if ui.button(s::RELOAD_FROM_DISK).clicked() {
                    self.worker.send(Job::Read { path: self.path.clone(), reason: ReadReason::Reload });
                    self.worker.send(Job::Layers { path: self.path.clone() });
                    ui.close();
                }
                ui.separator();
                if ui.button(s::QUIT).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    ui.close();
                }
            });
            ui.separator();
            let dirty = self.doc.is_dirty();
            let errors = self.doc.problems().has_errors();
            let can_save =
                !self.saving && self.load_error.is_none() && !errors && (dirty || self.doc.origin() != Origin::Disk);
            let save = ui.add_enabled(can_save, egui::Button::new(RichText::new(s::SAVE).strong()));
            let save =
                if errors { save.on_disabled_hover_text(s::SAVE_BLOCKED) } else { save.on_hover_text(s::SAVE_HINT) };
            if save.clicked() {
                self.save();
            }
            if self.saving {
                ui.spinner();
            }
            if ui.add_enabled(dirty, egui::Button::new(s::DISCARD)).on_hover_text(s::DISCARD_HINT).clicked() {
                self.worker.send(Job::Read { path: self.path.clone(), reason: ReadReason::Reload });
            }
            let (undo, redo) = self.doc.history();
            if ui.add_enabled(undo, egui::Button::new(s::UNDO)).on_hover_text(s::UNDO_HINT).clicked() {
                self.doc.undo();
            }
            if ui.add_enabled(redo, egui::Button::new(s::REDO)).on_hover_text(s::REDO_HINT).clicked() {
                self.doc.redo();
            }
            ui.separator();
            let name = self
                .path
                .file_name()
                .map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned());
            ui.label(RichText::new(name).weak())
                .on_hover_text(format!("The edited configuration file:\n{}", self.path.display()));
            if !self.doc.disk().exists() {
                ui.label(RichText::new(s::NEW_FILE).italics());
            } else if dirty {
                ui.label(RichText::new(s::UNSAVED).color(widgets::WARNING))
                    .on_hover_text(format!("{} changed value(s)", self.doc.changes().len()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let running = self.live.running();
                if ui.add_enabled(running, egui::Button::new(s::STOP)).on_hover_text(s::STOP_HINT).clicked() {
                    self.worker.send(Job::StopDaemon);
                }
                if ui.add_enabled(!running, egui::Button::new(s::START)).on_hover_text(s::START_HINT).clicked() {
                    self.worker.send(Job::StartDaemon { config: self.config_arg.clone() });
                }
                status_badge(ui, &self.live);
            });
        });
    }

    fn page_counts(&self, page: Page) -> (usize, usize) {
        let mut counts = (0, 0);
        for p in self.doc.problems().all() {
            if Page::for_path(&p.path) == page {
                if p.severity == Severity::Error {
                    counts.0 += 1;
                } else {
                    counts.1 += 1;
                }
            }
        }
        counts
    }

    fn sidebar(&mut self, ui: &mut Ui, has_other: bool) {
        ui.add_space(6.0);
        for page in Page::ALL {
            if page == Page::Other && !has_other {
                continue;
            }
            if page == Page::All {
                ui.separator();
            }
            let (errors, warnings) = self.page_counts(page);
            let mut text = RichText::new(page.title());
            if errors > 0 {
                text = text.color(widgets::ERROR);
            }
            ui.horizontal(|ui| {
                if ui.selectable_label(self.page == page, text).clicked() {
                    self.page = page;
                }
                if errors > 0 {
                    ui.label(RichText::new(format!("⛔{errors}")).color(widgets::ERROR).small());
                } else if warnings > 0 {
                    ui.label(RichText::new(format!("⚠{warnings}")).color(widgets::WARNING).small());
                }
            });
        }
    }

    fn problems_panel(&mut self, ui: &mut Ui) {
        let (errors, warnings) = self.doc.problems().counts();
        let title = if errors + warnings == 0 {
            RichText::new(s::NO_PROBLEMS).color(widgets::OK)
        } else {
            let color = if errors > 0 { widgets::ERROR } else { widgets::WARNING };
            RichText::new(format!("{}: {errors} {}, {warnings} {}", s::PROBLEMS, s::ERRORS, s::WARNINGS)).color(color)
        };
        egui::CollapsingHeader::new(title).id_salt("problems").default_open(errors > 0).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                let problems: Vec<crate::validation::Problem> = self.doc.problems().all().to_vec();
                for p in problems {
                    ui.horizontal(|ui| {
                        let (icon, color) = if p.severity == Severity::Error {
                            ("⛔", widgets::ERROR)
                        } else {
                            ("⚠", widgets::WARNING)
                        };
                        ui.label(RichText::new(icon).color(color));
                        let target = if p.path.is_root() { "tessera.toml".to_owned() } else { p.path.to_string() };
                        if ui.link(RichText::new(target).monospace()).clicked() {
                            self.page = Page::for_path(&p.path);
                            self.state.highlight = Some(p.path.clone());
                        }
                        ui.label(&p.message);
                    });
                }
            });
        });
    }

    fn banners(&mut self, ui: &mut Ui) {
        let mut dismiss = None;
        for (i, n) in self.notices.iter().enumerate() {
            let color = match n.kind {
                NoticeKind::Info => ui.visuals().weak_text_color(),
                NoticeKind::Success => widgets::OK,
                NoticeKind::Error => widgets::ERROR,
            };
            egui::Frame::group(ui.style()).stroke(egui::Stroke::new(1.0_f32, color)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").clicked() {
                        dismiss = Some(i);
                    }
                    ui.label(RichText::new(&n.text).color(color));
                });
            });
        }
        if let Some(i) = dismiss {
            self.notices.remove(i);
        }
        if let Some(e) = &self.load_error {
            ui.label(
                RichText::new(format!("Cannot read the configuration file: {e}. Saving is disabled."))
                    .color(widgets::ERROR),
            );
        }
        if let Some(disk) = self.external.clone() {
            egui::Frame::group(ui.style()).stroke(egui::Stroke::new(1.0_f32, widgets::WARNING)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(s::EXTERNAL_CHANGE).color(widgets::WARNING));
                    if ui.button(s::EXTERNAL_RELOAD).clicked() {
                        self.doc.reload(disk.clone());
                        self.raw.reset();
                        self.external = None;
                    }
                    if ui.button(s::EXTERNAL_MERGE).clicked() {
                        self.merge(disk.clone());
                        self.external = None;
                    }
                    if ui.button(s::EXTERNAL_IGNORE).clicked() {
                        self.external = None;
                    }
                });
            });
        }
        for note in &self.doc.layers().notes {
            ui.label(RichText::new(format!("Machine configuration: {note}")).color(widgets::WARNING));
        }
    }

    fn merge(&mut self, disk: DiskState) {
        match self.doc.rebase(disk) {
            Ok(conflicts) if conflicts.is_empty() => {
                self.notice(NoticeKind::Info, "Merged your changes into the new version of the file. Review and save.");
            }
            Ok(conflicts) => {
                let list: Vec<String> = conflicts.iter().map(ToString::to_string).collect();
                self.notice(
                    NoticeKind::Info,
                    format!("Merged. Changed both here and in the file (your value was kept): {}", list.join(", ")),
                );
            }
            Err(e) => self.notice(NoticeKind::Error, format!("Cannot merge: {e}")),
        }
        self.raw.reset();
    }

    fn page_entered(&mut self) {
        if self.entered == Some(self.page) {
            return;
        }
        self.entered = Some(self.page);
        match self.page {
            Page::Rules | Page::Monitors | Page::Bar | Page::Wallpaper
                if self.live.running() && self.live.snapshot.is_none() =>
            {
                self.fetch_state();
            }
            _ => {}
        }
        if matches!(self.page, Page::Wallpaper | Page::Rgb) && !self.live.packages_pending && !self.live.packages_loaded
        {
            self.live.packages_pending = true;
            let ctx = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            let extra = fx::directories(&ctx);
            self.worker.send(Job::Packages { extra_dirs: extra });
        }
    }

    fn central(&mut self, ui: &mut Ui) {
        self.banners(ui);
        if self.doc.syntax_error().is_some() && self.page != Page::Advanced {
            widgets::heading(ui, "tessera.toml has a syntax error", None);
            ui.label(RichText::new(self.doc.syntax_error().unwrap_or_default()).monospace().color(widgets::ERROR));
            if ui.button("Open the text editor to fix it").clicked() {
                self.page = Page::Advanced;
            }
            return;
        }
        let page = self.page;
        let config_arg = self.config_arg.clone();
        // Edits while a save is in flight would be replaced by the saved content: the page is
        // read-only for the few milliseconds a save takes.
        let saving = self.saving;
        egui::ScrollArea::vertical().id_salt(page.name()).auto_shrink([false, false]).show(ui, |ui| {
            if saving {
                ui.disable();
            }
            let mut ctx = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            match page {
                Page::General => pages::general(ui, &mut ctx),
                Page::Layout => pages::layout(ui, &mut ctx),
                Page::Monitors => monitors::page(ui, &mut ctx),
                Page::Rules => rules_page::page(ui, &mut ctx),
                Page::Hotkeys => hotkeys_page::page(ui, &mut ctx),
                Page::Appearance => pages::appearance(ui, &mut ctx),
                Page::Bar => bar::page(ui, &mut ctx),
                Page::Wallpaper => fx::wallpaper(ui, &mut ctx),
                Page::Rgb => fx::rgb(ui, &mut ctx),
                Page::Daemon => pages::daemon(ui, &mut ctx, config_arg.as_deref()),
                Page::Other => pages::other(ui, &mut ctx),
                Page::All => pages::all(ui, &mut ctx),
                Page::Advanced => advanced::page(ui, &mut ctx, &mut self.raw),
            }
            ui.add_space(24.0);
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::new("dialog")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            match &dialog {
                Dialog::ConfirmClose => {
                    ui.heading(s::CLOSE_TITLE);
                    ui.label(s::CLOSE_TEXT);
                    ui.horizontal(|ui| {
                        let errors = self.doc.problems().has_errors();
                        if ui.add_enabled(!errors, egui::Button::new(s::SAVE_AND_CLOSE)).clicked() {
                            self.close_after_save = self.save();
                            keep = false;
                        }
                        if ui.button(s::CLOSE_WITHOUT_SAVING).clicked() {
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            keep = false;
                        }
                        if ui.button(s::CANCEL).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Conflict(current) => {
                    ui.heading(s::CONFLICT_TITLE);
                    ui.label(s::CONFLICT_TEXT);
                    if ui.button(s::CONFLICT_MERGE).clicked() {
                        self.merge((**current).clone());
                        keep = false;
                    }
                    if ui.button(s::CONFLICT_RELOAD).clicked() {
                        self.doc.reload((**current).clone());
                        self.raw.reset();
                        keep = false;
                    }
                    if ui.button(s::CONFLICT_OVERWRITE).clicked() {
                        match self.doc.render() {
                            Ok(text) => self.send_save(text, current.fingerprint),
                            Err(e) => self.notice(NoticeKind::Error, e.to_string()),
                        }
                        keep = false;
                    }
                    if ui.button(s::CANCEL).clicked() {
                        keep = false;
                    }
                }
                Dialog::PatchFailed(e) => {
                    ui.heading(s::PATCH_FAILED_TITLE);
                    ui.label(s::PATCH_FAILED_TEXT);
                    ui.label(RichText::new(e).monospace().small());
                    ui.horizontal(|ui| {
                        if ui.button(s::SAVE_REFORMATTED).clicked() {
                            match self.doc.render_reformatted() {
                                Ok(text) => self.send_save(text, self.doc.disk().fingerprint),
                                Err(e) => self.notice(NoticeKind::Error, e),
                            }
                            keep = false;
                        }
                        if ui.button(s::CANCEL).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::SaveRefused(e) => {
                    ui.heading("Not saved");
                    ui.label("Tessera would not accept the new configuration:");
                    ui.label(RichText::new(e).monospace().color(widgets::ERROR));
                    if ui.button("OK").clicked() {
                        keep = false;
                    }
                }
            }
        });
        if modal.should_close() && !matches!(dialog, Dialog::Conflict(_)) {
            keep = false;
        }
        if keep {
            self.dialog = Some(dialog);
        }
    }

    fn process_actions(&mut self, ctx: &egui::Context) {
        for action in std::mem::take(&mut self.state.actions) {
            match action {
                Action::Job(job) => {
                    if matches!(job, Job::FetchState) {
                        self.fetch_state();
                    } else {
                        if matches!(job, Job::Packages { .. }) {
                            self.live.packages_pending = true;
                        }
                        self.worker.send(job);
                    }
                }
                Action::Notice(kind, text) => self.notice(kind, text),
                Action::OpenImport => self.import = Some(import::ImportDialog::discovered()),
                Action::OpenPath(path) => {
                    let _ = std::fs::create_dir_all(&path);
                    if let Err(e) = crate::platform::open_path(&path) {
                        self.notice(NoticeKind::Error, format!("Cannot open {}: {e}", path.display()));
                    }
                }
            }
        }
        if let Some(dialog) = &mut self.import {
            match dialog.show(ctx) {
                import::ImportAction::None => {}
                import::ImportAction::Close => self.import = None,
                import::ImportAction::Preview(files) => {
                    self.worker.send(Job::Migrate { files, target: self.path.clone() });
                }
                import::ImportAction::Load(text) => {
                    match self.doc.replace_text(&text) {
                        Ok(()) => {
                            self.raw.reset();
                            self.notice(
                                NoticeKind::Success,
                                "The komorebi configuration was loaded into the editor. Review it and save to write tessera.toml \
                                 (the previous file is kept as tessera.toml.bak).",
                            );
                        }
                        Err(e) => self.notice(NoticeKind::Error, e),
                    }
                    self.import = None;
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_events(ctx);
        self.doc.refresh();
        {
            let mut c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            hotkeys_page::capture_window(ctx, &mut c);
        }
        self.shortcuts(ctx);
        self.close_requests(ctx);
        self.page_entered();
        let has_other = {
            let c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            !pages::uncovered_sections(&c).is_empty()
        };
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(2.0);
        });
        egui::TopBottomPanel::bottom("problems").resizable(false).show(ctx, |ui| self.problems_panel(ui));
        egui::SidePanel::left("pages").resizable(false).exact_width(210.0).show(ctx, |ui| self.sidebar(ui, has_other));
        egui::CentralPanel::default().show(ctx, |ui| self.central(ui));
        {
            let mut c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            hotkeys_page::palette_window(ctx, &mut c);
        }
        self.dialogs(ctx);
        self.process_actions(ctx);
        self.doc.refresh();
    }
}

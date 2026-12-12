//! The user interface (egui/eframe with the OpenGL renderer).
//!
//! The application repaints only on input and when the worker thread delivers a result (the
//! worker calls `request_repaint`); there is no animation loop. Statuses of the running Tessera
//! that change on their own are asked for again while they are shown (the community rules while
//! a check runs, the desktop icons every two seconds). All IPC and file IO of the running
//! application happens on the worker thread.

mod advanced;
mod app_icons;
mod bar;
mod chrome;
mod credentials_page;
mod custom_layout;
mod desktop_icons;
mod device_layout;
mod fx;
mod generic;
mod hotkeys_page;
mod icons;
mod import;
mod kit;
mod monitor_list;
mod monitors;
mod pages;
#[cfg(test)]
mod review_p6a10;
#[cfg(test)]
mod review_p6a10_pages;
#[cfg(test)]
mod review_p6a11;
#[cfg(test)]
mod review_p6a15;
#[cfg(test)]
mod review_p6a16;
#[cfg(test)]
mod review_p6a17;
#[cfg(test)]
mod review_p6a18;
#[cfg(test)]
mod review_p6a19;
#[cfg(test)]
mod review_p6a9;
#[cfg(test)]
mod review_p7a3;
#[cfg(test)]
mod review_p7a4;
mod rgb_page;
mod rgb_status;
mod rules_page;
mod scene;
mod search;
mod startup;
#[cfg(test)]
mod test_support;
mod theme;
mod updates;
mod widget_editor;
mod widgets;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};

use crate::backend::ipc::DaemonStatus;
use crate::document::Document;
use crate::raw_text::{self, PendingText, RawText, SavePlan};
use crate::session_end::SessionEnd;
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
            .with_icon(icon)
            // Latinum Glas: the acrylic backdrop shows through the veil of the page
            // (`App::clear_color`, `theme::set_glass`). The glow renderer asks for a surface with
            // alpha; without the backdrop every pixel stays opaque.
            .with_transparent(cfg!(windows)),
        ..Default::default()
    };
    eframe::run_native(s::APP_TITLE, options, Box::new(move |cc| Ok(Box::new(App::new(cc, startup)))))
        .map_err(|e| e.to_string())
}

/// A modal dialog.
#[derive(Debug)]
enum Dialog {
    ConfirmClose,
    /// "Reload from disk" with unsaved changes.
    ConfirmReload,
    Conflict(Box<DiskState>),
    PatchFailed(String),
    SaveRefused(String),
    /// Saving with stale text in the TOML editor: apply it or not?
    StaleText,
}

/// A message shown over the bottom right corner of the page (it never moves the page).
struct Notice {
    kind: NoticeKind,
    text: String,
    /// The outcome of saving: replaced by the next outcome.
    about_saving: bool,
    /// When it was shown or last pointed at.
    since: Instant,
}

/// How long information and success messages stay; warnings and errors stay until they are
/// closed.
const NOTICE_TIME: Duration = Duration::from_secs(8);

impl Notice {
    /// How long the notice stays from now (`None`: until it is closed).
    fn remaining(&self, now: Instant) -> Option<Duration> {
        match self.kind {
            NoticeKind::Info | NoticeKind::Success => Some(NOTICE_TIME.saturating_sub(now - self.since)),
            NoticeKind::Warning | NoticeKind::Error => None,
        }
    }
}

/// Whether closing now would lose something the user entered: unsaved changes, text typed into
/// the TOML editor that was not applied, a key combination typed into a field that still has the
/// focus, or a complete new binding that was not added yet. The one check behind the question
/// when the window is closed and the answer to an installer that wants to close it (reported to
/// [`SessionEnd`] after every frame, checked again on the UI thread before it closes).
pub(crate) fn unsaved_input(doc: &Document, raw: &RawText, state: &UiState) -> bool {
    doc.is_dirty() || raw.has_unapplied() || hotkeys_page::has_uncommitted_keys(doc, state)
}

/// The text of the "Reload from disk?" question: what reloading drops, and whether Undo brings
/// it back (unsaved changes: yes; text typed into the TOML editor: no).
fn reload_question(dirty: bool, typed: bool) -> Vec<&'static str> {
    let mut lines = Vec::new();
    if dirty {
        lines.push(s::RELOAD_TEXT);
    }
    if typed {
        lines.push(s::RELOAD_TEXT_RAW);
    }
    lines
}

struct App {
    path: PathBuf,
    /// The "Start Tessera when I sign in" switch.
    autostart: crate::autostart::Autostart,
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
    raw: RawText,
    import: Option<import::ImportDialog>,
    entered: Option<Page>,
    /// What the search box finds.
    search_index: Vec<search::Entry>,
    /// When to ask the daemon for the community rules status again (while a check runs).
    community_poll: Option<Instant>,
    /// Keep asking for the community rules status until then (after saving: the daemon reloads
    /// the configuration and converts the rules again).
    community_follow: Option<Instant>,
    /// "Update now": the number of finished checks before it, and when to stop waiting.
    community_wait: Option<(u64, Instant)>,
    /// When to ask for the status of the desktop icons (while their tab is shown).
    icons_refresh: desktop_icons::StatusRefresh,
    /// Asks for the status of the updates while the Updates page is shown.
    update_refresh: desktop_icons::StatusRefresh,
    /// The application icon of the title bar (loaded in the first frame).
    icon_texture: Option<egui::TextureHandle>,
    /// The pages shown last, newest first (an area's tab opens the page last shown of it).
    last_pages: Vec<Page>,
    /// The custom title bar that replaces the caption of the window (`None`: the window keeps
    /// the Windows title bar).
    #[cfg(windows)]
    titlebar: Option<crate::platform::titlebar::TitleBar>,
    /// Requests of installers to close the window ([`crate::session_end`]).
    session_end: Arc<SessionEnd>,
    /// The close requested now comes from an installer (it was told yes with the state of an
    /// earlier frame; [`App::close_requests`] checks again).
    installer_close: bool,
}

/// How often the status of the community rules is asked for while a check runs.
const COMMUNITY_POLL: Duration = Duration::from_secs(1);
/// How long the status is asked for after saving (the daemon reloads after a short delay).
const COMMUNITY_FOLLOW: Duration = Duration::from_secs(4);
/// How long "Update now" waits for the result (WinHTTP's timeouts are 30 s per step).
const COMMUNITY_WAIT: Duration = Duration::from_secs(150);

/// Status of the daemon as a coloured label.
pub(crate) fn status_badge(ui: &mut Ui, live: &Live) {
    match &live.status {
        Some(DaemonStatus::Running { version }) => {
            let text = RichText::new(format!("{}: {version}", s::DAEMON_RUNNING)).color(widgets::ok());
            icons::label(ui, icons::Symbol::CircleCheck, widgets::ok(), text);
        }
        Some(DaemonStatus::NotRunning) => {
            let namespace = crate::backend::ipc::namespace_note();
            let text = RichText::new(format!("{}{namespace}", s::DAEMON_NOT_RUNNING)).weak();
            icons::label(ui, icons::Symbol::Circle, ui.visuals().weak_text_color(), text);
        }
        Some(DaemonStatus::Unreachable(e)) => {
            let text = RichText::new(s::DAEMON_UNREACHABLE).color(widgets::warning());
            icons::label(ui, icons::Symbol::TriangleAlert, widgets::warning(), text).on_hover_text(e);
        }
        Some(DaemonStatus::Unknown) | None => {
            ui.label(RichText::new(s::DAEMON_UNKNOWN).weak());
        }
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        let autostart = crate::autostart::Autostart::for_file(&startup.path);
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut app = Self::create(&cc.egui_ctx, startup, autostart);
        #[cfg(windows)]
        {
            app.titlebar = chrome::install_title_bar(cc);
            chrome::install_glass(cc);
        }
        // Segoe UI Variable (or Segoe UI), Segoe UI Semibold and Cascadia Mono from the Windows
        // font folder, read once (after `create`, which sets the built-in fonts); the built-in
        // fonts without them.
        theme::install_fonts(&cc.egui_ctx, &theme::windows_font_dir());
        crate::session_end::watch(&app.session_end);
        app
    }

    /// The application without the window that answers installers ([`crate::session_end::watch`]),
    /// which [`App::new`] adds; the tests drive [`SessionEnd`] directly.
    fn create(ctx: &egui::Context, startup: Startup, autostart: crate::autostart::Autostart) -> Self {
        let egui_ctx = ctx.clone();
        let worker = Worker::start(&startup.path, Arc::new(move || egui_ctx.request_repaint()));
        let egui_ctx = ctx.clone();
        let session_end = SessionEnd::new(move || egui_ctx.request_repaint());
        worker.send(Job::Ping);
        ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::System);
        theme::install(ctx);
        let page = match startup.page.as_deref().map(Page::parse) {
            Some(Some(p)) => p,
            Some(None) => Page::General,
            None if startup.document.syntax_error().is_some() => Page::Advanced,
            None => Page::General,
        };
        let mut app = Self {
            autostart,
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
            raw: RawText::default(),
            import: None,
            entered: None,
            search_index: Vec::new(),
            community_poll: None,
            community_follow: None,
            community_wait: None,
            icons_refresh: desktop_icons::StatusRefresh::default(),
            update_refresh: desktop_icons::StatusRefresh::default(),
            icon_texture: None,
            last_pages: vec![page],
            #[cfg(windows)]
            titlebar: None,
            session_end,
            installer_close: false,
        };
        app.search_index = search::index(app.doc.schema());
        if let Some(e) = app.load_error.clone() {
            app.notice(NoticeKind::Error, format!("Cannot read the configuration file: {e}. Saving is disabled."));
        }
        app.machine_notes(&[]);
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
        let text = text.into();
        // The same message again (e.g. saving twice) shows once, as the newest.
        self.notices.retain(|n| n.text != text);
        self.notices.push(Notice { kind, text, about_saving: false, since: Instant::now() });
        if self.notices.len() > 4 {
            self.notices.remove(0);
        }
    }

    /// Shows the notes about the machine configuration files that are not in `before`.
    fn machine_notes(&mut self, before: &[String]) {
        let notes: Vec<String> = self.doc.layers().notes.iter().filter(|n| !before.contains(n)).cloned().collect();
        for note in notes {
            self.notice(NoticeKind::Warning, format!("Machine configuration: {note}"));
        }
    }

    /// Shows `page`, scrolled to `target` (a setting or a section): the subpage that shows it is
    /// opened, or the page itself without a target.
    fn jump(&mut self, page: Page, target: Option<crate::keypath::KeyPath>) {
        self.page = page;
        self.state.sub = target.as_ref().and_then(|t| page.locate(t, &self.doc));
        self.state.highlight = target;
        self.state.highlight_frames = 0;
        self.last_pages.retain(|p| *p != page);
        self.last_pages.insert(0, page);
    }

    /// A notice about the outcome of saving; it replaces the previous one.
    fn save_notice(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notices.retain(|n| !n.about_saving);
        self.notice(kind, text);
        if let Some(n) = self.notices.last_mut() {
            n.about_saving = true;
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
                    if became_running && self.page == Page::Rules {
                        self.worker.send(Job::CommunityStatus);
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
                        self.save_notice(NoticeKind::Success, "Saved; Tessera reloaded the configuration.");
                        self.follow_community_status();
                        self.icons_refresh.soon();
                    }
                    (CommandReason::Reload, Err(e)) => {
                        self.save_notice(
                            NoticeKind::Error,
                            format!("Saved, but Tessera reported a problem when reloading: {e}"),
                        );
                    }
                    (CommandReason::User, Ok(msg)) => {
                        self.notice(NoticeKind::Success, msg.unwrap_or_else(|| format!("{command}: done")));
                        if command.ends_with("desktop-icons") {
                            self.icons_refresh.soon();
                        }
                    }
                    (CommandReason::User, Err(e)) => self.notice(NoticeKind::Error, format!("{command}: {e}")),
                },
                Event::Saved { text, result, notes } => {
                    self.saved(ctx, &text, result, &notes);
                    // The list follows the saved file.
                    if self.page == Page::Credentials {
                        self.check_credentials();
                    }
                }
                Event::Read { reason, result } => match result {
                    Ok(disk) => self.disk_read(reason, disk),
                    Err(e) => self.notice(NoticeKind::Error, e.to_string()),
                },
                Event::Layers(layers) => {
                    let before = self.doc.layers().notes.clone();
                    self.doc.set_layers(Arc::new(*layers));
                    self.machine_notes(&before);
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
                Event::RgbPreview(fetched) => {
                    self.live.rgb = Some(*fetched);
                    self.live.rgb_pending = false;
                    self.live.rgb_seq = self.live.rgb_seq.wrapping_add(1);
                }
                Event::RgbRetry(result) => {
                    match result {
                        Ok(message) => {
                            self.notice(NoticeKind::Info, message.unwrap_or_else(|| "Trying again now".to_owned()));
                        }
                        Err(e) => self.notice(NoticeKind::Error, format!("Retry: {e}")),
                    }
                    // Show what the attempt brings.
                    self.state.device_layout.ask_soon();
                }
                Event::UsbDevices(result) => {
                    self.live.usb_pending = false;
                    match result {
                        Ok(list) => self.live.usb_devices = Some(list),
                        // Not on Windows: the `match` fields stay text fields with their hint.
                        Err(e) => tracing::debug!("{e}"),
                    }
                }
                Event::CommunityStatus(result) => self.community_status(result),
                Event::DesktopIcons(result) => {
                    self.icons_refresh.answered();
                    match result {
                        Ok(status) => {
                            self.live.desktop_icons = Some(status);
                            self.live.desktop_icons_error = None;
                        }
                        Err(e) => {
                            self.live.desktop_icons = None;
                            self.live.desktop_icons_error = Some(e);
                        }
                    }
                }
                Event::CommunityUpdate(result) => match result {
                    Ok(_) => self.community_poll = Some(Instant::now() + COMMUNITY_POLL / 2),
                    Err(e) => {
                        self.live.community_updating = false;
                        self.community_wait = None;
                        self.notice(NoticeKind::Error, format!("Update of the community rules: {e}"));
                    }
                },
                Event::CommunityList(result) => match result {
                    Ok(list) => {
                        self.live.community_list = list.map(|l| *l);
                        self.live.community_list_error = None;
                    }
                    Err(e) => {
                        self.live.community_list = None;
                        self.live.community_list_error =
                            Some(format!("The cached community rules cannot be read: {e}"));
                    }
                },
                Event::UpdateStatus(result) => {
                    self.update_refresh.answered();
                    match result {
                        Ok(status) => {
                            self.live.update = Some(*status);
                            self.live.update_error = None;
                        }
                        Err(e) => {
                            self.live.update = None;
                            self.live.update_error = Some(e);
                        }
                    }
                }
                Event::UpdateRequest(result) => {
                    self.update_refresh.soon();
                    if let Err(e) = result {
                        self.notice(NoticeKind::Error, format!("Update: {e}"));
                    }
                }
                Event::Credentials(rows) => {
                    self.live.credentials = Some(rows);
                    self.live.credentials_pending = false;
                }
                Event::CredentialStored { target, result } => match result {
                    Ok(()) => self.notice(NoticeKind::Success, format!("Stored {target} in the Credential Manager.")),
                    Err(e) => self.notice(NoticeKind::Error, format!("Not stored: {e}")),
                },
                Event::ElevatedTask(result) => {
                    let search = result.unwrap_or_else(|e| {
                        tracing::warn!("cannot look for the elevated scheduled task: {e}");
                        tessera_common::autostart::TaskSearch::default()
                    });
                    self.autostart.set_task_search(&search);
                }
            }
        }
    }

    /// A new status of the community rules: keeps asking while a check runs, reports the end of
    /// "Update now" and reads the list again after a new download.
    fn community_status(&mut self, result: Result<Box<tessera_config::community::CommunityStatus>, String>) {
        let status = match result {
            Ok(s) => *s,
            Err(e) => {
                self.live.community = None;
                self.live.community_error = Some(e);
                self.live.community_updating = false;
                self.community_wait = None;
                return;
            }
        };
        let now = Instant::now();
        if let Some((before, deadline)) = self.community_wait {
            if status.checks > before && !status.checking {
                self.community_wait = None;
                self.live.community_updating = false;
                match &status.last_error {
                    Some(e) => self.notice(NoticeKind::Error, format!("The check failed: {e}")),
                    None => self.notice(
                        NoticeKind::Success,
                        format!(
                            "Community rules are up to date: {} rules from {} applications.",
                            status.rules, status.entries
                        ),
                    ),
                }
            } else if now >= deadline {
                self.community_wait = None;
                self.live.community_updating = false;
                self.notice(NoticeKind::Info, "The check is still running; the page shows its result later.");
            }
        }
        let follow = self.community_follow.is_some_and(|t| now < t);
        if (status.checking || status.preparing || follow || self.community_wait.is_some()) && self.page == Page::Rules
        {
            self.community_poll = Some(now + COMMUNITY_POLL);
        }
        let list_time = self.live.community_list.as_ref().map(|l| l.fetched_at);
        if status.downloaded_at.is_some() && status.downloaded_at != list_time {
            self.worker.send(Job::CommunityList { cache: tessera_config::paths::community_rules_cache() });
        }
        self.live.community = Some(status);
        self.live.community_error = None;
    }

    /// After saving: the community rules status changes once the daemon reloaded the
    /// configuration (a switch, `exclude`, the address), so the page asks again for a while.
    fn follow_community_status(&mut self) {
        if self.page == Page::Rules {
            let now = Instant::now();
            self.community_follow = Some(now + COMMUNITY_FOLLOW);
            self.community_poll = Some(now + COMMUNITY_POLL / 2);
        }
    }

    /// Asks for the status of the desktop icons while their subpage is shown (see
    /// [`desktop_icons::StatusRefresh`]).
    fn icons_tick(&mut self, ctx: &egui::Context) {
        let shown = fx::shows_desktop_icons(self.page, self.state.sub.as_ref()) && self.live.running();
        match self.icons_refresh.poll(shown, Instant::now()) {
            desktop_icons::Refresh::Ask => self.worker.send(Job::DesktopIconsStatus),
            desktop_icons::Refresh::After(wait) => ctx.request_repaint_after(wait),
            desktop_icons::Refresh::Idle => {}
        }
    }

    /// Asks for the status of the updates while the Daemon page is shown.
    fn update_tick(&mut self, ctx: &egui::Context) {
        let shown = self.page == Page::Updates && self.live.running();
        match self.update_refresh.poll(shown, Instant::now()) {
            desktop_icons::Refresh::Ask => self.worker.send(Job::UpdateStatus),
            desktop_icons::Refresh::After(wait) => ctx.request_repaint_after(wait),
            desktop_icons::Refresh::Idle => {}
        }
    }

    /// Asks for the community rules status when it is due (see [`Self::community_status`]).
    fn community_tick(&mut self, ctx: &egui::Context) {
        let Some(at) = self.community_poll else { return };
        let now = Instant::now();
        if now >= at {
            self.community_poll = None;
            self.worker.send(Job::CommunityStatus);
        } else {
            ctx.request_repaint_after(at - now);
        }
    }

    fn disk_read(&mut self, reason: ReadReason, disk: DiskState) {
        match reason {
            ReadReason::Reload | ReadReason::Conflict => {
                let dropped = self.doc.is_dirty();
                self.doc.reload(disk);
                self.raw.revert();
                self.external = None;
                let text = if dropped {
                    "Reloaded tessera.toml from disk; Undo brings back the dropped changes."
                } else {
                    "Reloaded tessera.toml from disk."
                };
                self.notice(NoticeKind::Info, text);
            }
            ReadReason::Changed => {
                if disk.fingerprint == self.doc.disk().fingerprint {
                    return; // Our own save, or a touch without changes.
                }
                if self.doc.is_dirty() || self.raw.has_unapplied() || self.saving {
                    self.external = Some(disk);
                } else {
                    // An undo step: Undo goes back to the version before (saving that version
                    // then is a conflict, see `Document::edited_against`).
                    self.doc.reload(disk);
                    self.raw.revert();
                    self.notice(NoticeKind::Info, s::EXTERNAL_RELOADED);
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

    /// Saves (Ctrl+S, the Save button, "Save and close"): text typed into the TOML editor is
    /// included or the user is asked about it ([`raw_text::plan_save`]); nothing is written when
    /// the file already has the content. With `close_after_save` set, the window closes once the
    /// file is saved (or there was nothing to save).
    fn save(&mut self, ctx: &egui::Context, pending: PendingText) {
        if self.saving {
            self.save_notice(NoticeKind::Info, s::WAIT_FOR_SAVE);
            return;
        }
        if let Some(e) = &self.load_error {
            let text = format!("Saving is disabled because the file could not be read: {e}");
            self.close_after_save = false;
            self.save_notice(NoticeKind::Error, text);
            return;
        }
        if self.commit_typed_keys() {
            // A key combination typed into a field is not valid (reported); it stays there.
            self.close_after_save = false;
            return;
        }
        match raw_text::plan_save(&mut self.doc, &mut self.raw, pending) {
            // The version the edits were made against: after Undo went back past a reload of a
            // version another program wrote, saving is a conflict.
            SavePlan::Write(text) => self.send_save(text, self.doc.edited_against()),
            SavePlan::Unchanged => {
                self.save_notice(NoticeKind::Info, s::NOTHING_TO_SAVE);
                self.close_if_requested(ctx);
            }
            SavePlan::InvalidText(e) => {
                self.close_after_save = false;
                self.page = Page::Advanced;
                self.save_notice(NoticeKind::Error, format!("{}: {}", s::TEXT_INVALID, raw_text::summary(&e)));
            }
            SavePlan::StaleText => self.dialog = Some(Dialog::StaleText),
            SavePlan::Blocked => {
                self.close_after_save = false;
                self.save_notice(NoticeKind::Error, s::SAVE_BLOCKED);
            }
            SavePlan::PatchFailed(e) => self.dialog = Some(Dialog::PatchFailed(e)),
        }
    }

    /// Stores key combinations typed into a field that still has the focus; returns whether an
    /// invalid one is left ([`hotkeys_page::commit_typed_keys`]).
    fn commit_typed_keys(&mut self) -> bool {
        let mut c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
        hotkeys_page::commit_typed_keys(&mut c)
    }

    /// Reads tessera.toml and the machine files again; unsaved changes are dropped (an undo step).
    fn reload_from_disk(&mut self) {
        self.worker.send(Job::Read { path: self.path.clone(), reason: ReadReason::Reload });
        self.worker.send(Job::Layers { path: self.path.clone() });
    }

    /// Closes the window after "Save and close" if nothing is left unsaved; otherwise asks again.
    fn close_if_requested(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.close_after_save) {
            return;
        }
        if self.doc.is_dirty() || self.raw.has_unapplied() {
            // Changed while saving, or text the user chose to leave in the TOML editor.
            self.dialog = Some(Dialog::ConfirmClose);
        } else {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn send_save(&mut self, text: String, expected: crate::storage::Fingerprint) {
        self.saving = true;
        self.doc.begin_save();
        self.worker.send(Job::Save { path: self.path.clone(), text, bom: self.doc.disk().bom, expected });
    }

    fn saved(&mut self, ctx: &egui::Context, text: &str, result: Result<DiskState, StorageError>, notes: &[String]) {
        self.saving = false;
        match result {
            Ok(disk) => {
                // Edits made meanwhile stay (unsaved), and so does text typed into the TOML
                // editor that was not applied.
                self.doc.saved(text, disk);
                self.external = None;
                if !self.worker.is_watching() {
                    self.worker.watch(&self.path);
                }
                let watching = self
                    .doc
                    .effective_value(&crate::keypath::KeyPath::parse("daemon.watch_config"))
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(true);
                if !notes.is_empty() {
                    self.save_notice(
                        NoticeKind::Error,
                        format!(
                            "Saved, but Tessera will not load the configuration until your administrator fixes the \
                             machine configuration files:\n{}",
                            notes.join("\n")
                        ),
                    );
                } else if self.live.running() && !watching {
                    self.worker
                        .send(Job::Command { command: "reload-configuration".into(), reason: CommandReason::Reload });
                } else if self.live.running() {
                    self.save_notice(NoticeKind::Success, "Saved. Tessera applies the changes automatically.");
                    self.follow_community_status();
                } else {
                    self.save_notice(NoticeKind::Success, "Saved. The changes apply when Tessera starts.");
                }
                self.close_if_requested(ctx);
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
                self.save_notice(NoticeKind::Error, format!("Not saved: {e}"));
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S))) {
            self.save(ctx, PendingText::Include);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::F))) {
            self.state.focus_search = true;
        }
        // Back from a subpage to its page: Alt+Left or the back button of the mouse.
        let back = ctx.input_mut(|i| {
            i.consume_shortcut(&KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft))
                || i.pointer.button_clicked(egui::PointerButton::Extra1)
        });
        if back {
            self.state.sub = None;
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

    /// An installer that needs the files closes the window when nothing is unsaved; otherwise
    /// the user is asked to save or discard the changes ([`crate::session_end`]). The window
    /// closes the regular way, so [`App::close_requests`] checks again with the current state.
    fn installer_requests(&mut self, ctx: &egui::Context) {
        if self.session_end.take_close() {
            self.installer_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.session_end.take_refused() {
            self.notice(NoticeKind::Warning, s::INSTALLER_WAITS);
        }
    }

    /// Asks before closing with unsaved changes (also a key combination still being typed); an
    /// installer's close is refused the same way and the user is told.
    fn close_requests(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        let installer = std::mem::take(&mut self.installer_close);
        if self.allow_close || !self.ask_before_closing() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if installer {
            tracing::warn!("an installer closes the settings, but there are unsaved changes; staying open");
            // The window stays open until the user closes it, also when the changes are saved
            // within the grace period of the exit armed for the installer.
            self.session_end.cancel_close();
            self.notice(NoticeKind::Warning, s::INSTALLER_WAITS);
        } else {
            self.dialog = Some(Dialog::ConfirmClose);
        }
    }

    /// Whether closing has to wait for the user: stores the key combinations typed into fields
    /// (and complete new bindings) first, so that they count as unsaved changes, then checks
    /// [`unsaved_input`] (an invalid typed combination stays in its field and counts as well).
    fn ask_before_closing(&mut self) -> bool {
        self.commit_typed_keys();
        unsaved_input(&self.doc, &self.raw, &self.state)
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

    fn problems_panel(&mut self, ui: &mut Ui) {
        let (errors, warnings) = self.doc.problems().counts();
        let title = if errors + warnings == 0 {
            RichText::new(s::NO_PROBLEMS).color(widgets::ok())
        } else {
            let color = if errors > 0 { widgets::error() } else { widgets::warning() };
            RichText::new(format!("{}: {errors} {}, {warnings} {}", s::PROBLEMS, s::ERRORS, s::WARNINGS)).color(color)
        };
        widgets::accordion(ui, title, "problems").default_open(errors > 0).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                let problems: Vec<crate::validation::Problem> = self.doc.problems().all().to_vec();
                for p in problems {
                    ui.horizontal(|ui| {
                        let color = widgets::severity_color(p.severity);
                        icons::show(ui, icons::severity_symbol(p.severity), icons::SIZE_SMALL, color);
                        let target = if p.path.is_root() { "tessera.toml".to_owned() } else { p.path.to_string() };
                        if ui.link(RichText::new(target).monospace()).clicked() {
                            self.jump(Page::for_path(&p.path), Some(p.path.clone()));
                        }
                        ui.label(&p.message);
                    });
                }
            });
        });
    }

    /// The notices and the question about a file changed by another program, over the bottom
    /// right corner of `area` (the page): they never move the page. Information disappears after
    /// a few seconds (not while the pointer is on it); warnings, errors and the question stay.
    fn toasts(&mut self, ctx: &egui::Context, area: egui::Rect) {
        let now = Instant::now();
        self.notices.retain(|n| n.remaining(now).is_none_or(|r| !r.is_zero()));
        if self.notices.is_empty() && self.external.is_none() {
            return;
        }
        let mut dismiss = None;
        let mut hovered = Vec::new();
        let width = (area.width() - 40.0).clamp(240.0, 520.0);
        egui::Area::new(egui::Id::new("toasts"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(area.right_bottom() - egui::vec2(16.0, 12.0))
            .show(ctx, |ui| {
                ui.set_max_width(width);
                for (i, n) in self.notices.iter().enumerate() {
                    let (icon, color) = match n.kind {
                        NoticeKind::Info => (icons::Symbol::Info, theme::palette().info),
                        NoticeKind::Success => (icons::Symbol::CircleCheck, widgets::ok()),
                        NoticeKind::Warning => (icons::Symbol::TriangleAlert, widgets::warning()),
                        NoticeKind::Error => (icons::Symbol::OctagonX, widgets::error()),
                    };
                    let frame = notice_frame(ui, color);
                    let resp = frame
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                icons::show(ui, icon, icons::SIZE, color);
                                ui.add(egui::Label::new(&n.text).wrap());
                                if icons::icon_button(ui, true, icons::Symbol::X, "Close", icons::SIZE_SMALL, true)
                                    .clicked()
                                {
                                    dismiss = Some(i);
                                }
                            });
                        })
                        .response;
                    if resp.contains_pointer() {
                        hovered.push(i);
                    }
                    ui.add_space(theme::GAP_S);
                }
                if let Some(disk) = self.external.clone() {
                    let frame = notice_frame(ui, widgets::warning());
                    frame.show(ui, |ui| {
                        let text = RichText::new(s::EXTERNAL_CHANGE).color(widgets::warning());
                        icons::label(ui, icons::Symbol::TriangleAlert, widgets::warning(), text);
                        ui.horizontal_wrapped(|ui| {
                            // Not while a save is in flight: it decides which version is on disk.
                            let idle = !self.saving;
                            let reload = ui.add_enabled(idle, egui::Button::new(s::EXTERNAL_RELOAD));
                            if reload.on_disabled_hover_text(s::WAIT_FOR_SAVE).clicked() {
                                self.doc.reload(disk.clone());
                                self.raw.revert();
                                self.external = None;
                            }
                            let merge = ui.add_enabled(idle, egui::Button::new(s::EXTERNAL_MERGE));
                            if merge.on_disabled_hover_text(s::WAIT_FOR_SAVE).clicked() {
                                self.merge(disk.clone());
                                self.external = None;
                            }
                            if ui.button(s::EXTERNAL_IGNORE).clicked() {
                                self.external = None;
                            }
                        });
                    });
                }
            });
        for i in hovered {
            if let Some(n) = self.notices.get_mut(i) {
                n.since = now;
            }
        }
        if let Some(i) = dismiss {
            self.notices.remove(i);
        }
        // Wake up when the next notice is due to disappear (no repaint loop in between).
        if let Some(next) = self.notices.iter().filter_map(|n| n.remaining(now)).min() {
            ctx.request_repaint_after(next);
        }
    }

    /// Merges the edits into a new version of the file. Valid, current text typed into the TOML
    /// editor is part of the edits; other typed text stays in the editor (then out of date).
    fn merge(&mut self, disk: DiskState) {
        if self.raw.has_unapplied()
            && !self.raw.is_stale(&self.doc)
            && self.raw.check().is_ok()
            && let Err(e) = self.raw.apply(&mut self.doc)
        {
            self.notice(NoticeKind::Error, e);
        }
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
    }

    /// Looks up the entries of the area "Credentials" (on the worker thread).
    fn check_credentials(&mut self) {
        self.live.credentials_pending = true;
        self.worker.send(Job::Credentials { config: self.path.clone() });
    }

    fn page_entered(&mut self) {
        if self.entered == Some(self.page) {
            return;
        }
        self.entered = Some(self.page);
        if self.page == Page::Credentials {
            self.check_credentials();
        }
        if self.page == Page::Daemon {
            // `tesserac autostart` may have changed the entry meanwhile.
            self.autostart.refresh();
            // The elevated scheduled task, on the worker thread (the Task Scheduler is slow).
            self.worker.send(Job::ElevatedTask);
        }
        match self.page {
            // The choice fields of the generic pages offer monitors and workspaces as well.
            // The hotkeys page offers the applications of the open windows.
            Page::Rules
            | Page::Monitors
            | Page::Hotkeys
            | Page::Bar
            | Page::Wallpaper
            | Page::Rgb
            | Page::Devices
            | Page::DeviceLayout
            | Page::All
            | Page::Other
                if self.live.running() && self.live.snapshot.is_none() =>
            {
                self.fetch_state();
            }
            _ => {}
        }
        // The drives for the path of a disk widget (a bit mask from Windows, no disk access).
        if matches!(self.page, Page::Bar | Page::All | Page::Other) {
            self.live.drives = Some(crate::platform::drives());
        }
        if self.page == Page::Rules {
            if self.live.running() {
                self.worker.send(Job::CommunityStatus);
            }
            if self.live.community_list.is_none() {
                self.worker.send(Job::CommunityList { cache: tessera_config::paths::community_rules_cache() });
            }
        }
        // The recognised USB devices for the `match` of USB RGB devices: listed again on every visit
        // of the RGB page (a device may have been plugged in), once for the generic pages.
        if (matches!(self.page, Page::Rgb | Page::Devices)
            || (matches!(self.page, Page::All | Page::Other) && self.live.usb_devices.is_none()))
            && !self.live.usb_pending
        {
            self.live.usb_pending = true;
            self.worker.send(Job::UsbDevices);
        }
        if matches!(self.page, Page::Wallpaper | Page::Rgb | Page::Devices | Page::All | Page::Other)
            && !self.live.packages_pending
            && !self.live.packages_loaded
        {
            self.live.packages_pending = true;
            let ctx = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            let extra = fx::directories(&ctx);
            self.worker.send(Job::Packages { extra_dirs: extra });
        }
    }

    fn central(&mut self, ui: &mut Ui) {
        if self.doc.syntax_error().is_some() && self.page != Page::Advanced {
            widgets::page_title(ui, "tessera.toml has a syntax error", None);
            ui.label(RichText::new(self.doc.syntax_error().unwrap_or_default()).monospace().color(widgets::error()));
            if ui.button("Open the text editor to fix it").clicked() {
                self.page = Page::Advanced;
            }
            return;
        }
        let page = self.page;
        let config_arg = self.config_arg.clone();
        let sub = self.state.sub.clone();
        // The pages stay editable while a save is in flight: `Document::saved` keeps edits made
        // meanwhile. The app rules scroll their list and the app on their own.
        if page == Page::Rules && rules_page::scrolls_itself(sub.as_ref()) {
            let mut ctx = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            rules_page::page(ui, &mut ctx);
            return;
        }
        // So do the wallpaper widgets: the preview stays in view while the settings scroll.
        if page == Page::Wallpaper && fx::wallpaper_scrolls_itself(sub.as_ref()) {
            let mut ctx = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            fx::wallpaper(ui, &mut ctx);
            return;
        }
        // Every subpage starts at the top.
        egui::ScrollArea::vertical().id_salt((page.name(), sub)).auto_shrink([false, false]).show(ui, |ui| {
            if !page.wide() {
                ui.set_max_width(theme::CONTENT_MAX_WIDTH);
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
                Page::Devices => fx::devices(ui, &mut ctx),
                Page::DeviceLayout => fx::device_layout(ui, &mut ctx),
                Page::Daemon => pages::daemon(ui, &mut ctx, config_arg.as_deref(), &self.autostart),
                Page::Updates => updates::page(ui, &mut ctx),
                Page::Credentials => credentials_page::page(ui, &mut ctx),
                Page::Other => pages::other(ui, &mut ctx),
                Page::All => pages::all(ui, &mut ctx),
                Page::Advanced => advanced::page(ui, &mut ctx, &mut self.raw),
            }
            ui.add_space(theme::PAGE_END);
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let mut keep = true;
        // Latinum Glas: `#0C0C0C` at 95 % with an edge of 10 % and corners of 8 px over the page
        // darkened by 40 %.
        let frame = egui::Frame::popup(&ctx.style()).inner_margin(theme::DIALOG_MARGIN);
        let modal = egui::Modal::new(egui::Id::new("dialog"))
            .frame(frame)
            .backdrop_color(egui::Color32::from_black_alpha(102))
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                match &dialog {
                    Dialog::ConfirmClose => {
                        ui.heading(s::CLOSE_TITLE);
                        ui.label(s::CLOSE_TEXT);
                        let typed = self.raw.has_unapplied();
                        if typed {
                            ui.label(s::CLOSE_TEXT_RAW);
                        }
                        ui.horizontal(|ui| {
                            let errors = self.doc.problems().has_errors();
                            if ui.add_enabled(typed || !errors, egui::Button::new(s::SAVE_AND_CLOSE)).clicked() {
                                self.close_after_save = true;
                                keep = false;
                                self.save(ctx, PendingText::Include);
                            }
                            if widgets::danger_button(ui, s::CLOSE_WITHOUT_SAVING).clicked() {
                                self.allow_close = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                keep = false;
                            }
                            if ui.button(s::CANCEL).clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::ConfirmReload => {
                        ui.heading(s::RELOAD_TITLE);
                        for line in reload_question(self.doc.is_dirty(), self.raw.has_unapplied()) {
                            ui.label(line);
                        }
                        ui.horizontal(|ui| {
                            if widgets::danger_button(ui, s::RELOAD_CONFIRM).clicked() {
                                self.reload_from_disk();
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
                            self.raw.revert();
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
                            self.close_after_save = false;
                            keep = false;
                        }
                    }
                    Dialog::StaleText => {
                        ui.heading(s::STALE_TITLE);
                        ui.label(s::STALE_TEXT);
                        if ui.button(s::STALE_APPLY).clicked() {
                            keep = false;
                            self.save(ctx, PendingText::ApplyStale);
                        }
                        if ui.button(s::STALE_LEAVE).clicked() {
                            keep = false;
                            self.save(ctx, PendingText::Leave);
                        }
                        if ui.button(s::CANCEL).clicked() {
                            self.close_after_save = false;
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
                                    Ok(text) => self.send_save(text, self.doc.edited_against()),
                                    Err(e) => self.notice(NoticeKind::Error, e),
                                }
                                keep = false;
                            }
                            if ui.button(s::CANCEL).clicked() {
                                self.close_after_save = false;
                                keep = false;
                            }
                        });
                    }
                    Dialog::SaveRefused(e) => {
                        ui.heading("Not saved");
                        ui.label("Tessera would not accept the new configuration:");
                        ui.label(RichText::new(e).monospace().color(widgets::error()));
                        if ui.button("OK").clicked() {
                            keep = false;
                        }
                    }
                }
            });
        if modal.should_close() && !matches!(dialog, Dialog::Conflict(_)) {
            if matches!(dialog, Dialog::StaleText | Dialog::PatchFailed(_)) {
                self.close_after_save = false;
            }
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
                        if matches!(job, Job::UpdateCommunityRules) {
                            self.live.community_updating = true;
                            let before = self.live.community.as_ref().map_or(0, |s| s.checks);
                            self.community_wait = Some((before, Instant::now() + COMMUNITY_WAIT));
                        }
                        if matches!(job, Job::Packages { .. }) {
                            self.live.packages_pending = true;
                        }
                        if matches!(job, Job::RgbPreview) {
                            self.live.rgb_pending = true;
                        }
                        self.worker.send(job);
                    }
                }
                Action::Notice(kind, text) => self.notice(kind, text),
                Action::Open(page, target) => {
                    self.jump(page, target);
                    ctx.request_repaint();
                }
                Action::OpenImport => self.import = Some(import::ImportDialog::default()),
                Action::CheckCredentials => self.check_credentials(),
                Action::StoreCredential { target, value } => {
                    self.live.credentials_pending = true;
                    self.worker.send(Job::StoreCredential { config: self.path.clone(), target, value });
                }
                Action::Autostart(request) => {
                    let outcome = self.autostart.apply(request);
                    let kind = if outcome.ok { NoticeKind::Success } else { NoticeKind::Error };
                    self.notice(kind, outcome.text);
                }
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
                    self.worker.send(Job::Migrate { files: Box::new(files), target: self.path.clone() });
                }
                // Also while a save is in flight: `Document::saved` keeps the replaced text.
                import::ImportAction::Load(text) => {
                    match self.doc.replace_text(&text) {
                        Ok(()) => {
                            self.raw.revert();
                            self.notice(NoticeKind::Success, s::IMPORT_LOADED);
                        }
                        Err(e) => self.notice(NoticeKind::Error, e),
                    }
                    self.import = None;
                }
            }
        }
    }
}

/// The frame of a notice: the fill of menus, an edge in the colour of its kind at 45 % and
/// corners of 8 px (Latinum Glas).
fn notice_frame(ui: &Ui, color: egui::Color32) -> egui::Frame {
    egui::Frame::popup(ui.style())
        .inner_margin(theme::NOTICE_MARGIN)
        .corner_radius(theme::RADIUS_CARD)
        .stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(theme::NOTICE_EDGE_ALPHA)))
}

impl eframe::App for App {
    /// Transparent while the page is a veil over the acrylic backdrop, else the opaque page.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if theme::glass_shown() { [0.0; 4] } else { visuals.panel_fill.to_normalized_gamma_f32() }
    }

    /// A save in progress is written completely before the application exits.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.worker.finish();
        // The window goes away with the process: dropping the title bar first would give the
        // window its Windows caption back for a moment. The subclass releases its data itself
        // when the window is destroyed.
        #[cfg(windows)]
        if let Some(titlebar) = self.titlebar.take() {
            std::mem::forget(titlebar);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        theme::follow(ctx);
        self.handle_events(ctx);
        self.doc.refresh();
        {
            let mut c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            hotkeys_page::capture_window(ctx, &mut c);
        }
        self.shortcuts(ctx);
        self.installer_requests(ctx);
        self.close_requests(ctx);
        self.page_entered();
        self.community_tick(ctx);
        let has_other = {
            let c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            !pages::uncovered_sections(&c).is_empty()
        };
        let bar = egui::Frame::new().fill(theme::page_fill());
        let frame = self.frame_state();
        let rects = egui::TopBottomPanel::top("title-bar")
            .frame(bar)
            .exact_height(theme::TITLE_BAR_HEIGHT)
            .show_separator_line(false)
            .show(ctx, |ui| self.title_bar(ui, frame))
            .inner;
        self.report_title_bar(ctx, &rects);
        egui::TopBottomPanel::top("page-tabs")
            .frame(bar)
            .exact_height(theme::TAB_ROW_HEIGHT)
            .show_separator_line(false)
            .show(ctx, |ui| self.tab_row(ui, has_other));
        let status =
            egui::Frame::new().fill(theme::page_fill()).inner_margin(egui::Margin::symmetric(theme::EDGE as i8, 2));
        egui::TopBottomPanel::bottom("problems")
            .frame(status)
            .resizable(false)
            .show_separator_line(false)
            .min_height(theme::STATUS_LINE_HEIGHT)
            .show(ctx, |ui| {
                // A fine line above the status line (Latinum Glas).
                let top = ui.max_rect().top() - 2.0;
                let line = egui::Stroke::new(1.0_f32, theme::palette().border_fine);
                ui.painter().hline(ui.max_rect().x_range().expand(theme::EDGE), top + 0.5, line);
                self.problems_panel(ui);
            });
        let content = egui::Frame::central_panel(&ctx.style()).inner_margin(theme::CONTENT_MARGIN);
        let page = egui::CentralPanel::default().frame(content).show(ctx, |ui| self.central(ui)).response.rect;
        self.toasts(ctx, page);
        // A field to scroll to that the page did not show (e.g. in a closed section) is dropped
        // after a few frames, so that it does not scroll later by surprise.
        if self.state.highlight.is_some() {
            self.state.highlight_frames += 1;
            if self.state.highlight_frames > 3 {
                self.state.highlight = None;
            } else {
                ctx.request_repaint();
            }
        }
        {
            let mut c = Ctx { doc: &mut self.doc, state: &mut self.state, live: &self.live };
            hotkeys_page::palette_window(ctx, &mut c);
        }
        self.dialogs(ctx);
        self.process_actions(ctx);
        // After the page: it may have switched the tab.
        self.icons_tick(ctx);
        self.update_tick(ctx);
        self.doc.refresh();
        // What an installer that wants to close the window would drop.
        self.session_end.set_state(unsaved_input(&self.doc, &self.raw, &self.state), self.saving);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P6-N21: the question before "Reload from disk" promises Undo only for unsaved changes,
    /// never for text typed into the TOML editor.
    #[test]
    fn reload_question_promises_undo_only_for_changes() {
        assert_eq!(reload_question(true, false), [s::RELOAD_TEXT]);
        assert_eq!(reload_question(false, true), [s::RELOAD_TEXT_RAW]);
        assert_eq!(reload_question(true, true), [s::RELOAD_TEXT, s::RELOAD_TEXT_RAW]);
        assert!(!s::RELOAD_TEXT_RAW.contains("Undo brings"), "typed text is not part of the undo history");
    }

    /// Information disappears after a while; warnings and errors stay until they are closed.
    #[test]
    fn notices_disappear_unless_they_need_attention() {
        let since = Instant::now();
        let notice = |kind| Notice { kind, text: String::new(), about_saving: false, since };
        let later = since + NOTICE_TIME + Duration::from_millis(1);
        assert_eq!(notice(NoticeKind::Info).remaining(since), Some(NOTICE_TIME));
        assert_eq!(notice(NoticeKind::Success).remaining(later), Some(Duration::ZERO));
        assert_eq!(notice(NoticeKind::Warning).remaining(later), None);
        assert_eq!(notice(NoticeKind::Error).remaining(later), None);
    }
}

//! Building blocks of the pages: the shared page context, labelled field rows with their status
//! (policy lock, machine default, reset, problems), the "⋯" menus of rows and list elements,
//! page and section titles, and editors for single values.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Color32, RichText, TextEdit, Ui};
use tessera_core::StateSnapshot;
use toml::Value;

use crate::backend::ipc::DaemonStatus;
use crate::document::{Document, EditError, Source};
use crate::keypath::KeyPath;
use crate::packages::Packages;
use crate::rules::OpenWindow;
use crate::strings as s;
use crate::validation::Severity;
use crate::value;
use crate::worker::Job;

use super::theme;

/// Colour of errors in the theme of the frame ([`super::theme::palette`]).
pub(crate) fn error() -> Color32 {
    super::theme::palette().error
}

/// Colour of warnings in the theme of the frame.
pub(crate) fn warning() -> Color32 {
    super::theme::palette().warning
}

/// Colour of success messages in the theme of the frame.
pub(crate) fn ok() -> Color32 {
    super::theme::palette().ok
}

/// Kind of a notice shown over the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Something a page asks the application to do after the frame.
#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// Run a background job.
    Job(Job),
    /// Show a message.
    Notice(NoticeKind, String),
    /// Open the komorebi import dialog.
    OpenImport,
    /// Open a folder or file.
    OpenPath(std::path::PathBuf),
    /// Show a page, scrolled to a setting.
    Open(super::pages::Page, Option<KeyPath>),
    /// Change the sign-in entry (takes effect at once; not part of the file).
    Autostart(crate::autostart::Request),
}

/// What is known about the running system.
#[derive(Debug, Default)]
pub(crate) struct Live {
    pub status: Option<DaemonStatus>,
    pub snapshot: Option<StateSnapshot>,
    pub snapshot_error: Option<String>,
    pub snapshot_pending: bool,
    pub windows: Vec<OpenWindow>,
    pub packages: Packages,
    pub packages_pending: bool,
    pub packages_loaded: bool,
    /// The daemon's status of the community rules.
    pub community: Option<tessera_config::community::CommunityStatus>,
    pub community_error: Option<String>,
    /// The cached community rules (`None` until read or when there is no cache yet).
    pub community_list: Option<crate::community::CommunityList>,
    pub community_list_error: Option<String>,
    /// An "Update now" is running.
    pub community_updating: bool,
    /// What the daemon does with the desktop icons.
    pub desktop_icons: Option<tessera_config::desktop_icons::DesktopIconsStatus>,
    pub desktop_icons_error: Option<String>,
    /// The RGB canvas of the FX service (the device layout); `rgb_seq` counts the answers.
    pub rgb: Option<crate::device_layout::Fetched>,
    pub rgb_pending: bool,
    pub rgb_seq: u64,
    /// The recognised USB devices for the `match` of USB RGB devices (`None` until listed).
    pub usb_devices: Option<Vec<crate::choices::UsbChoice>>,
    /// The USB devices are being listed.
    pub usb_pending: bool,
    /// The drives of this PC, for the `path` of a disk widget (`None` until listed).
    pub drives: Option<Vec<String>>,
}

impl Live {
    pub(crate) fn running(&self) -> bool {
        self.status.as_ref().is_some_and(DaemonStatus::is_running)
    }
}

/// A hotkey field that is waiting for a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Capture {
    /// The binding table (`hotkeys.bindings` or a mode's bindings), or the exact value to set.
    pub target: CaptureTarget,
    /// Add the Windows key.
    pub win: bool,
}

/// Where a captured key combination goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CaptureTarget {
    /// Rename the key `old` of the binding table at the path.
    BindingKey(KeyPath, String),
    /// The key combination of the new binding of the table at the path (its draft, see
    /// [`BindingDraft`]).
    NewBinding(KeyPath),
    /// Set a string value (a mode's `enter` or an `exit` entry).
    Value(KeyPath),
    /// The key combination that enters the new mode (the "New mode" row).
    NewMode,
}

/// Where a command chosen from the command list goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PaletteTarget {
    /// The command field of this value.
    Value(KeyPath),
    /// The command of the new binding of the binding table at the path.
    NewBinding(KeyPath),
}

/// A binding being typed into the "New binding" row of a binding table; it becomes part of the
/// configuration only when it is complete and added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BindingDraft {
    pub keys: String,
    pub command: String,
}

/// Temporary state of the widgets (not part of the configuration).
#[derive(Debug, Default)]
pub(crate) struct UiState {
    /// Text of fields that are being typed into and may be invalid in between.
    pub buffers: HashMap<KeyPath, String>,
    /// Key combination fields being typed into (stored when they lose the focus, or by
    /// `hotkeys_page::commit_typed_keys` before saving and closing): the buffer key,
    /// where the combination goes and the combination the field showed.
    pub typed_keys: HashMap<KeyPath, (CaptureTarget, String)>,
    /// Names typed for new map entries.
    pub new_keys: HashMap<KeyPath, String>,
    /// Choice fields for which "Other value…" was picked: they show their text field.
    pub custom_values: HashSet<KeyPath>,
    /// The lists of monitors left for "every" or "the primary monitor": they come back with "these
    /// monitors" (`monitor_list`).
    pub monitor_lists: HashMap<KeyPath, Vec<Value>>,
    /// The "New binding" rows, per binding table.
    pub new_bindings: HashMap<KeyPath, BindingDraft>,
    /// Hotkey capture in progress.
    pub capture: Option<Capture>,
    /// The command field the command list inserts into.
    pub palette: Option<PaletteTarget>,
    pub palette_query: String,
    pub hotkey_filter: String,
    /// Field or section to scroll to (from the problems list or the search).
    pub highlight: Option<KeyPath>,
    /// Frames the highlight has waited for its field (it is dropped when the field is not shown).
    pub highlight_frames: u8,
    /// The text of the search box of the sidebar.
    pub search: String,
    /// Give the search box the keyboard focus (Ctrl+F).
    pub focus_search: bool,
    /// Selected open window of the rule builder (window id).
    pub rule_window: Option<u64>,
    pub rule_draft: Option<crate::rules::RuleDraft>,
    pub rule_filter: String,
    /// The search text of the community rules list.
    pub community_filter: String,
    /// Selected bar widget.
    pub bar_widget: Option<String>,
    /// The tab of the wallpaper page.
    pub wallpaper_tab: super::fx::WallpaperTab,
    /// The scene editor of the wallpaper page.
    pub scene: super::scene::SceneEditor,
    /// The widgets tab of the wallpaper page.
    pub widget_editor: super::widget_editor::WidgetEditor,
    /// The tab of the RGB page.
    pub rgb_tab: super::fx::RgbTab,
    /// The device layout tab of the RGB page.
    pub device_layout: super::device_layout::DeviceLayoutEditor,
    pub actions: Vec<Action>,
    /// The key combination typed or recorded for a new binding mode (its name is in
    /// `new_keys` under `hotkeys.modes`).
    pub new_mode_keys: String,
}

/// Everything a page needs.
pub(crate) struct Ctx<'a> {
    pub doc: &'a mut Document,
    pub state: &'a mut UiState,
    pub live: &'a Live,
}

impl Ctx<'_> {
    pub(crate) fn act(&mut self, a: Action) {
        self.state.actions.push(a);
    }

    pub(crate) fn error(&mut self, text: impl Into<String>) {
        self.act(Action::Notice(NoticeKind::Error, text.into()));
    }

    /// Stores a value; failures become notices.
    pub(crate) fn set(&mut self, path: &KeyPath, v: Value) {
        if let Err(e) = self.doc.set(path, v) {
            self.error(e.to_string());
        }
    }

    pub(crate) fn reset(&mut self, path: &KeyPath) {
        if let Err(e) = self.doc.reset(path) {
            self.error(e.to_string());
        }
    }

    pub(crate) fn insert(&mut self, array: &KeyPath, index: usize, v: Value) {
        if let Err(e) = self.doc.insert_element(array, index, v) {
            self.error(e.to_string());
        }
    }

    pub(crate) fn remove(&mut self, array: &KeyPath, index: usize) {
        if let Err(e) = self.doc.remove_element(array, index) {
            self.error(e.to_string());
        }
    }

    pub(crate) fn move_element(&mut self, array: &KeyPath, from: usize, to: usize) {
        if let Err(e) = self.doc.move_element(array, from, to) {
            self.error(e.to_string());
        }
    }

    pub(crate) fn rename(&mut self, table: &KeyPath, old: &str, new: &str) {
        match self.doc.rename_key(table, old, new) {
            Ok(()) => {}
            Err(EditError::Exists(_)) => self.error(format!("{new} is already bound; change that binding instead")),
            Err(e) => self.error(e.to_string()),
        }
    }

    /// Adds a binding (one undo step); an existing combination is never replaced. Returns
    /// whether it was added.
    pub(crate) fn add_binding(&mut self, table: &KeyPath, combo: &str, command: &str) -> bool {
        self.doc.end_edit();
        let result = self.doc.add_binding(table, combo, Value::String(command.to_owned()));
        self.doc.end_edit();
        match result {
            Ok(()) => true,
            Err(EditError::Exists(_)) => {
                self.error(format!("{combo} is already bound; change that binding instead"));
                false
            }
            Err(e) => {
                self.error(e.to_string());
                false
            }
        }
    }

    /// Whether the highlight (a jump from the problems list or the search) is at or inside
    /// `path`: sections that contain it open.
    pub(crate) fn highlight_inside(&self, path: &KeyPath) -> bool {
        self.state.highlight.as_ref().is_some_and(|h| h.starts_with(path))
    }

    /// Scrolls to `resp` and marks it if the highlight is exactly `path`.
    pub(crate) fn take_highlight(&mut self, path: &KeyPath, resp: &egui::Response) {
        if self.state.highlight.as_ref() == Some(path) {
            resp.scroll_to_me(Some(egui::Align::Center));
            resp.clone().highlight();
            self.state.highlight = None;
        }
    }

    /// The effective value (cloned).
    pub(crate) fn value(&self, path: &KeyPath) -> Option<Value> {
        self.doc.effective_value(path).cloned()
    }

    pub(crate) fn locked(&self, path: &KeyPath) -> bool {
        self.doc.locked_by(path).is_some()
    }

    /// What the option sources of the choice fields can use ([`crate::choices`]).
    pub(crate) fn known(&self) -> crate::choices::Known<'_> {
        crate::choices::Known {
            config: self.doc.effective(),
            snapshot: self.live.snapshot.as_ref(),
            packages: self.live.packages_loaded.then_some(&self.live.packages),
            rgb: self.live.rgb.as_ref().and_then(|f| f.live.as_ref().ok()),
            usb: self.live.usb_devices.as_deref(),
            windows: &self.live.windows,
            community: self.live.community_list.as_ref(),
            drives: self.live.drives.as_deref(),
        }
    }
}

/// The label of a field, coloured by its worst finding, with the documentation and the key in
/// the file as tooltip.
pub(crate) fn label(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, text: &str, description: Option<&str>) {
    label_with_help(ui, ctx, path, text, None, description);
}

/// [`label`] with a short help line below it.
pub(crate) fn label_with_help(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    help: Option<&str>,
    description: Option<&str>,
) {
    let worst = ctx.doc.problems().at(path).map(|p| p.severity).max();
    let rich = marked(RichText::new(text), worst);
    let resp = match help {
        Some(help) => {
            ui.vertical(|ui| {
                // The same width in every group of a page, so that the editors line up.
                ui.set_width(HELP_WIDTH);
                // The help line has the size and colour of normal text (weak small text is hard to
                // read); the label above it stands out instead.
                let resp = ui.label(rich.strong());
                ui.label(help);
                resp
            })
            .inner
        }
        None => ui.label(rich),
    };
    let resp = resp.on_hover_ui(|ui| {
        ui.set_max_width(420.0);
        if let Some(d) = description {
            ui.label(d);
            ui.add_space(4.0);
        }
        ui.label(RichText::new(path.to_string()).monospace().weak());
    });
    ctx.take_highlight(path, &resp);
}

/// Width of a label with a help line below it.
const HELP_WIDTH: f32 = 300.0;

/// The status after a field: policy lock, machine default, **Reset** and problems.
pub(crate) fn status(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
    status_with(ui, ctx, path, true);
}

/// [`status`] without **Reset**, for rows whose "⋯" menu removes or restores the value.
pub(crate) fn status_icons(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
    status_with(ui, ctx, path, false);
}

fn status_with(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, reset: bool) {
    ui.horizontal(|ui| {
        match ctx.doc.source(path) {
            Source::Policy => {
                let file = ctx.doc.layers().policy_file.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                let mut hint = format!("{}.\nThe value is set in {file} and cannot be changed here.", s::LOCKED_HINT);
                if let Some(v) = ctx.doc.user_value(path) {
                    hint.push_str(&format!("\nYour file sets {}, which is ignored.", value::display_short(v)));
                }
                ui.label(RichText::new(format!("{} {}", s::LOCKED, s::LOCKED_LABEL)).color(warning()))
                    .on_hover_text(hint);
            }
            Source::Machine => {
                let file = ctx.doc.layers().defaults_file.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                ui.label(RichText::new(format!("{} {}", s::MACHINE, s::MACHINE_LABEL)).weak())
                    .on_hover_text(format!("{} ({file}).", s::MACHINE_HINT));
            }
            _ => {}
        }
        let partly_locked = ctx.doc.lock_inside(path).is_some();
        if partly_locked && !ctx.locked(path) {
            ui.label(RichText::new(format!("{} {}", s::LOCKED, s::PARTLY_LOCKED_LABEL)).color(warning()))
                .on_hover_text(s::PARTLY_LOCKED_HINT);
        }
        if reset && ctx.doc.source(path) == Source::User && !ctx.locked(path) && !partly_locked {
            let inherited = ctx
                .doc
                .inherited_value(path)
                .map_or_else(|| s::NOT_SET.to_owned(), |v| format!("default: {}", value::display_short(v)));
            let button = egui::Button::new(RichText::new(s::RESET).small()).small();
            if ui.add(button).on_hover_text(format!("{} ({inherited})", s::RESET_HINT)).clicked() {
                ctx.reset(path);
            }
        }
        problem_icon(ui, ctx, path);
    });
}

/// The colour of a finding of `severity`.
pub(crate) fn severity_color(severity: Severity) -> Color32 {
    match severity {
        Severity::Error => error(),
        Severity::Warning => warning(),
    }
}

/// `text` in the colour of the worst finding (`worst`, e.g. [`Document::worst_under`] for the
/// title of a section or list element); unchanged without findings.
pub(crate) fn marked(text: RichText, worst: Option<Severity>) -> RichText {
    match worst {
        Some(severity) => text.color(severity_color(severity)),
        None => text,
    }
}

/// ⓘ with `note` as its tooltip: where the values of a choice come from, or why there are none.
/// Nothing without a note.
pub(crate) fn note_icon(ui: &mut Ui, note: Option<&str>) {
    if let Some(n) = note {
        ui.label(RichText::new("ⓘ").weak()).on_hover_text(n);
    }
}

/// An icon summarising the findings for exactly this value.
pub(crate) fn problem_icon(ui: &mut Ui, ctx: &Ctx<'_>, path: &KeyPath) {
    let problems: Vec<String> = ctx.doc.problems().at(path).map(|p| p.message.clone()).collect();
    if problems.is_empty() {
        return;
    }
    let worst = ctx.doc.problems().at(path).map(|p| p.severity).max();
    let worst = worst.unwrap_or(Severity::Warning);
    let icon = if worst == Severity::Error { "⛔" } else { "⚠" };
    ui.label(RichText::new(icon).color(severity_color(worst))).on_hover_text(problems.join("\n"));
}

/// One labelled row of a [`egui::Grid`] with three columns.
pub(crate) fn row(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    description: Option<&str>,
    editor: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) {
    row_with_help(ui, ctx, path, text, None, description, editor);
}

/// [`row`] with a short help line below the label.
pub(crate) fn row_with_help(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    help: Option<&str>,
    description: Option<&str>,
    editor: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) {
    label_with_help(ui, ctx, path, text, help, description);
    let locked = ctx.locked(path);
    // The status (Reset, lock, problems) right after the editor, also after a narrow one.
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!locked, |ui| editor(ui, ctx));
        status(ui, ctx, path);
    });
    ui.end_row();
}

/// A grid for field rows.
pub(crate) fn grid(ui: &mut Ui, id: impl std::hash::Hash, body: impl FnOnce(&mut Ui)) {
    let spacing = [theme::COLUMN_GAP, theme::ROW_GAP];
    egui::Grid::new(id).num_columns(3).spacing(spacing).min_col_width(170.0).show(ui, body);
}

/// The title of a page with an optional explanation.
pub(crate) fn page_title(ui: &mut Ui, title: &str, intro: Option<&str>) {
    ui.add_space(2.0);
    ui.heading(RichText::new(title).strong());
    if let Some(t) = intro {
        ui.label(RichText::new(t).weak());
    }
    ui.add_space(4.0);
}

/// The title of a section of a page with an optional explanation. Every section of every page
/// starts like this (the same space above, the same size).
pub(crate) fn section_title(ui: &mut Ui, title: &str, intro: Option<&str>) {
    section_title_at(ui, None, title, intro);
}

/// [`section_title`] of the section that edits `path`: a jump to `path` (search) scrolls to it.
pub(crate) fn section_title_at(ui: &mut Ui, at: Option<(&mut Ctx<'_>, &KeyPath)>, title: &str, intro: Option<&str>) {
    ui.add_space(10.0);
    let resp = ui.label(RichText::new(title).strong().size(SECTION_SIZE));
    if let Some((ctx, path)) = at {
        ctx.take_highlight(path, &resp);
    }
    if let Some(t) = intro {
        ui.label(RichText::new(t).weak());
    }
    ui.add_space(2.0);
}

/// Text size of section titles (between the body text and the page title).
pub(crate) const SECTION_SIZE: f32 = theme::SECTION_SIZE;

/// A single-line text field as high as the other input widgets ([`theme::INPUT_HEIGHT`]; egui's
/// own is only as high as its text plus 4 px), with the text centred vertically. Every
/// single-line text field of the settings is made here.
pub(crate) fn field(text: &mut dyn egui::TextBuffer) -> TextEdit<'_> {
    TextEdit::singleline(text)
        .min_size(egui::vec2(0.0, theme::INPUT_HEIGHT))
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin::symmetric(6, 2))
}

/// A combo box with Scry's arrow ([`theme::paint_chevron`]). Every combo box of the settings is
/// made here.
pub(crate) fn combo(id_salt: impl std::hash::Hash) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id_salt).icon(theme::paint_chevron)
}

/// A switch (Scry's toggle) for a boolean value; the response is changed when it was switched.
/// It is as high as the other input widgets; the track is [`theme::TOGGLE_SIZE`].
pub(crate) fn toggle(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(theme::TOGGLE_SIZE.x, ui.spacing().interact_size.y);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (value, enabled) = (*on, ui.is_enabled());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, value, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, value);
        let theme = theme::theme_of(ui.visuals());
        let (p, f) = (theme::of(theme), theme::form_of(theme));
        let track = egui::Rect::from_center_size(rect.center(), theme::TOGGLE_SIZE);
        let radius = track.height() / 2.0;
        let (fill, edge, knob) = if value {
            (p.accent, p.accent, p.on_accent)
        } else if resp.hovered() {
            (f.fill_hover, f.border_hover, p.text)
        } else {
            (f.fill, f.border_hover, p.weak)
        };
        let painter = ui.painter();
        painter.rect(track, radius, fill, egui::Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
        if resp.has_focus() {
            let outline = egui::Stroke::new(1.5_f32, p.accent_fg);
            painter.rect_stroke(track.expand(2.0), radius + 2.0, outline, egui::StrokeKind::Outside);
        }
        let x = egui::lerp((track.left() + radius)..=(track.right() - radius), t);
        painter.circle_filled(egui::pos2(x, track.center().y), radius - 4.0 + 1.0 * t, knob);
    }
    resp
}

/// [`toggle`] with a text after it; a click on the text switches too.
pub(crate) fn toggle_labeled(ui: &mut Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.horizontal(|ui| {
        let mut resp = toggle(ui, on);
        let label = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
        if label.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        resp | label
    })
    .inner
}

/// A navigation entry of the sidebar (Scry's `.nav-item`): weak text, a background under the
/// pointer, and the open page on the accent background ([`theme::Palette::selected`]) in normal
/// text. `color` colours the text of an entry that is not open (errors); `badge` is drawn at the
/// right end (counts of findings).
pub(crate) fn nav_item(
    ui: &mut Ui,
    selected: bool,
    text: &str,
    color: Option<Color32>,
    badge: Option<(&str, Color32)>,
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), theme::NAV_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, selected, text));
    if ui.is_rect_visible(rect) {
        let p = theme::of(theme::theme_of(ui.visuals()));
        let hovered = resp.hovered();
        let painter = ui.painter();
        if selected || hovered {
            let fill = if selected { p.selected } else { p.surface_hover };
            painter.rect_filled(rect, theme::RADIUS, fill);
        }
        let fg = match (selected, color) {
            (true, _) => p.text,
            (false, Some(c)) => c,
            (false, None) if hovered => p.text,
            (false, None) => p.weak,
        };
        let body = egui::TextStyle::Body.resolve(ui.style());
        let left = egui::pos2(rect.left() + theme::NAV_PADDING, rect.center().y);
        painter.text(left, egui::Align2::LEFT_CENTER, text, body, fg);
        if let Some((badge, c)) = badge {
            let small = egui::TextStyle::Small.resolve(ui.style());
            let right = egui::pos2(rect.right() - theme::NAV_PADDING, rect.center().y);
            painter.text(right, egui::Align2::RIGHT_CENTER, badge, small, if selected { p.text } else { c });
        }
    }
    resp
}

/// A card (Scry's `.card`): a list entry or a group of fields on a surface with an edge, with
/// little space inside ([`theme::CARD_MARGIN`]).
pub(crate) fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let p = theme::of(theme::theme_of(ui.visuals()));
    egui::Frame::new()
        .fill(p.surface)
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(theme::RADIUS)
        .inner_margin(theme::CARD_MARGIN)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
}

/// The primary button of the window (Scry's `button.primary`: **Save**): the accent with white
/// text; disabled it looks like any other disabled button.
pub(crate) fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    if !enabled {
        return ui.add_enabled(false, egui::Button::new(text));
    }
    let p = theme::of(theme::theme_of(ui.visuals()));
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (v, fill) in [(&mut w.inactive, p.primary), (&mut w.hovered, p.primary_hover), (&mut w.active, p.primary)] {
            v.weak_bg_fill = fill;
            v.bg_fill = fill;
            v.bg_stroke.color = fill;
            v.fg_stroke.color = p.on_accent;
        }
        ui.add(egui::Button::new(RichText::new(text).strong()))
    })
    .inner
}

/// Text that is shown as a hint/explanation.
pub(crate) fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).weak().italics());
}

/// A switch for a boolean setting.
pub(crate) fn edit_bool(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: bool) {
    let mut v = current;
    if toggle(ui, &mut v).changed() {
        ctx.set(path, Value::Boolean(v));
    }
}

/// Three states for optional booleans: not set, on, off.
pub(crate) fn edit_tristate(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<bool>) {
    let text = |v: Option<bool>| match v {
        None => s::DEFAULT_SUFFIX.trim_matches(['(', ')']).to_owned(),
        Some(true) => "yes".to_owned(),
        Some(false) => "no".to_owned(),
    };
    combo(path).selected_text(text(current)).show_ui(ui, |ui| {
        for choice in [None, Some(true), Some(false)] {
            if ui.selectable_label(current == choice, text(choice)).clicked() && current != choice {
                match choice {
                    None => ctx.reset(path),
                    Some(b) => ctx.set(path, Value::Boolean(b)),
                }
            }
        }
    });
}

pub(crate) fn edit_int(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    current: i64,
    min: Option<i64>,
    max: Option<i64>,
) {
    let mut v = current;
    let lo = min.unwrap_or(i64::MIN);
    let hi = max.unwrap_or(i64::MAX);
    let speed = if hi.saturating_sub(lo) <= 300 { 0.1 } else { 1.0 };
    // A value outside the range stays as it is until it is edited (egui would clamp it, and so
    // change the file, just by showing it); the problems list reports it.
    let resp = ui.add(egui::DragValue::new(&mut v).range(lo..=hi).clamp_existing_to_range(false).speed(speed));
    if resp.changed() && v != current {
        ctx.set(path, Value::Integer(v));
    }
    // One undo step per drag or typed value.
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

pub(crate) fn edit_float(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    current: f64,
    min: Option<f64>,
    max: Option<f64>,
) {
    let mut v = current;
    let lo = min.unwrap_or(f64::MIN);
    let hi = max.unwrap_or(f64::MAX);
    let speed = if hi - lo <= 2.0 { 0.01 } else { 0.1 };
    let drag = egui::DragValue::new(&mut v).range(lo..=hi).clamp_existing_to_range(false).speed(speed);
    let resp = ui.add(drag.max_decimals(3));
    if resp.changed() && v.to_bits() != current.to_bits() {
        ctx.set(path, Value::Float(v));
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

pub(crate) fn edit_string(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: &str, hint_text: &str) {
    let mut v = current.to_owned();
    let resp = ui.add(field(&mut v).hint_text(hint_text).desired_width(260.0));
    if resp.changed() {
        ctx.set(path, Value::String(v));
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// A combo box of fixed values with their documentation as tooltips.
pub(crate) fn edit_enum(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    current: &str,
    options: &[(String, Option<String>)],
) {
    let shown = if current.is_empty() { s::DEFAULT_SUFFIX } else { current };
    combo(path).selected_text(shown).width(220.0).show_ui(ui, |ui| {
        for (value, description) in options {
            let resp = ui.selectable_label(current == value, value);
            let resp = match description {
                Some(d) => resp.on_hover_text(d),
                None => resp,
            };
            if resp.clicked() && current != value {
                ctx.set(path, Value::String(value.clone()));
            }
        }
    });
}

fn to_color32(c: tessera_core::Color) -> Color32 {
    let [r, g, b, a] = [c.r, c.g, c.b, c.a];
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A colour button with a picker (including alpha) and the hex value.
pub(crate) fn edit_color(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let parsed: Option<tessera_core::Color> = current.and_then(|v| v.clone().try_into::<tessera_core::Color>().ok());
    let mut c = parsed.map_or(Color32::WHITE, to_color32);
    if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::OnlyBlend).changed() {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        ctx.set(path, Value::String(tessera_core::Color::rgba(r, g, b, a).to_hex()));
    }
    let display = parsed.map(|c| c.to_hex()).unwrap_or_default();
    buffered_text(ui, ctx, path, display, 100.0, |t| {
        t.trim()
            .parse::<tessera_core::Color>()
            .map(|c| Value::String(c.to_hex()))
            .map_err(|_| "expected #rgb, #rrggbb or #rrggbbaa".to_owned())
    });
}

/// Pixels or a percentage (`400`, `"60%"`).
pub(crate) fn edit_length(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let display = current.map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default();
    buffered_text(ui, ctx, path, display, 100.0, |t| {
        let length: tessera_core::rules::Length = t.parse().map_err(|e: String| e)?;
        Ok(match length {
            tessera_core::rules::Length::Px(px) => Value::Integer(i64::from(px)),
            tessera_core::rules::Length::Percent(_) => Value::String(t.trim().to_owned()),
        })
    });
    ui.label(RichText::new("px or %").weak());
}

/// A text field whose content is only stored when it parses. While it has the focus the typed
/// text is kept (even when invalid) and the error is shown next to it.
pub(crate) fn buffered_text(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    display: String,
    width: f32,
    parse: impl Fn(&str) -> Result<Value, String>,
) {
    let mut text = ctx.state.buffers.get(path).cloned().unwrap_or(display);
    let resp = ui.add(field(&mut text).desired_width(width));
    let parsed = parse(&text);
    if resp.changed()
        && let Ok(v) = &parsed
    {
        ctx.set(path, v.clone());
    }
    if resp.has_focus() {
        if let Err(e) = &parsed {
            ui.label(RichText::new("⚠").color(warning())).on_hover_text(e);
        }
        ctx.state.buffers.insert(path.clone(), text);
    } else {
        ctx.state.buffers.remove(path);
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// A command line field, validated with the daemon's parser, with a button that opens the
/// searchable command list.
pub(crate) fn edit_command(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: &str, width: f32) {
    let mut v = current.to_owned();
    let check = crate::hotkeys::check_command(&v);
    let mut edit = field(&mut v).desired_width(width).font(egui::TextStyle::Monospace).hint_text("command");
    if check.is_err() {
        edit = edit.text_color(error());
    }
    let resp = ui.add(edit);
    let resp = match &check {
        Err(e) => resp.on_hover_text(e),
        Ok(()) => resp,
    };
    if resp.changed() {
        ctx.set(path, Value::String(v));
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
    if ui.small_button(s::CHOOSE_COMMAND).on_hover_text(s::CHOOSE_COMMAND_HINT).clicked() {
        ctx.state.palette = Some(PaletteTarget::Value(path.clone()));
        ctx.state.palette_query.clear();
    }
}

/// Any value as inline TOML text (the universal fallback editor).
pub(crate) fn edit_inline_toml(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let display = current.map(value::to_inline).unwrap_or_default();
    buffered_text(ui, ctx, path, display, 320.0, value::parse_inline);
    ui.label(RichText::new("TOML").weak())
        .on_hover_text("Edited as a TOML value, e.g. \"text\", 42, [1, 2] or { a = 1 }");
}

/// A "▾" button next to a text field that lists values the system knows (`choices`, e.g. the
/// executables of the open windows for a new application entry); returns the picked one. Nothing
/// is shown without values; the note of the list is the tooltip of the button.
pub(crate) fn suggestions(ui: &mut Ui, id: impl std::hash::Hash, choices: &crate::choices::Choices) -> Option<Value> {
    if choices.items.is_empty() {
        return None;
    }
    let mut picked = None;
    ui.push_id(id, |ui| {
        let button = egui::Button::new(RichText::new("▾").monospace()).small();
        let (resp, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            ui.set_min_width(160.0);
            for c in &choices.items {
                let resp = ui.button(&c.label);
                let resp = match &c.hint {
                    Some(h) => resp.on_hover_text(h),
                    None => resp,
                };
                if resp.clicked() {
                    picked = Some(c.value.clone());
                    ui.close();
                }
            }
        });
        resp.on_hover_text(choices.note.as_deref().unwrap_or(s::SUGGESTIONS_HINT));
    });
    picked
}

/// One labelled action of a "⋯" menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuItem<A> {
    pub action: A,
    pub label: String,
    /// Why the action is not available (it is then shown greyed out with this tooltip).
    pub disabled: Option<String>,
    pub hint: Option<String>,
    /// A line above the item (it starts another group of actions).
    pub separator: bool,
}

impl<A> MenuItem<A> {
    pub(crate) fn new(action: A, label: impl Into<String>) -> Self {
        Self { action, label: label.into(), disabled: None, hint: None, separator: false }
    }

    #[must_use]
    pub(crate) fn disabled_if(mut self, reason: Option<&str>) -> Self {
        self.disabled = reason.map(str::to_owned);
        self
    }

    #[must_use]
    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    #[must_use]
    pub(crate) fn separated(mut self) -> Self {
        self.separator = true;
        self
    }
}

/// The "⋯" button of a row or list element with its menu of labelled actions; returns the chosen
/// action. Nothing is shown without items.
pub(crate) fn menu<A: Clone>(ui: &mut Ui, items: &[MenuItem<A>]) -> Option<A> {
    if items.is_empty() {
        return None;
    }
    // The default proportional font has no "⋯"; the monospace one has.
    let button = egui::Button::new(RichText::new(s::ROW_MENU).monospace().strong()).small();
    let (resp, inner) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        ui.set_min_width(160.0);
        let mut chosen = None;
        for item in items {
            if item.separator {
                ui.separator();
            }
            let resp = ui.add_enabled(item.disabled.is_none(), egui::Button::new(&item.label));
            let resp = match (&item.disabled, &item.hint) {
                (Some(reason), _) => resp.on_disabled_hover_text(reason),
                (None, Some(hint)) => resp.on_hover_text(hint),
                (None, None) => resp,
            };
            if resp.clicked() {
                chosen = Some(item.action.clone());
                ui.close();
            }
        }
        chosen
    });
    resp.on_hover_text(s::ROW_MENU_HINT);
    inner.and_then(|i| i.inner)
}

/// The actions of the element `index` of a list of `len` elements; `remove` is the label of
/// removing it.
pub(crate) fn element_items(index: usize, len: usize, remove: &str) -> Vec<MenuItem<ElementOp>> {
    let first = (index == 0).then_some("It is the first one.");
    let last = (index + 1 >= len).then_some("It is the last one.");
    vec![
        MenuItem::new(ElementOp::Up, s::MOVE_UP).disabled_if(first),
        MenuItem::new(ElementOp::Down, s::MOVE_DOWN).disabled_if(last),
        MenuItem::new(ElementOp::Remove, remove).separated(),
    ]
}

/// The "⋯" menu of a list element: move up, move down, remove.
pub(crate) fn element_menu(ui: &mut Ui, index: usize, len: usize) -> Option<ElementOp> {
    menu(ui, &element_items(index, len, s::REMOVE))
}

/// An operation on a list element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ElementOp {
    Up,
    Down,
    Remove,
}

/// Applies an [`ElementOp`] to the array at `array`.
pub(crate) fn apply_element_op(ctx: &mut Ctx<'_>, array: &KeyPath, index: usize, op: ElementOp) {
    match op {
        ElementOp::Up => ctx.move_element(array, index, index - 1),
        ElementOp::Down => ctx.move_element(array, index, index + 1),
        ElementOp::Remove => ctx.remove(array, index),
    }
}

/// Read-only list of entries the administrator policy adds to an array.
pub(crate) fn appended_note(ui: &mut Ui, ctx: &Ctx<'_>, array: &KeyPath, describe: impl Fn(&Value) -> String) {
    let extra = ctx.doc.appended_items(array);
    if extra.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(format!("{} Added by your administrator (read-only):", s::LOCKED)).strong());
    for v in extra {
        ui.label(format!("  • {}", describe(v)));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use eframe::egui::Theme;

    use super::super::test_support as t;
    use super::*;

    /// `fg` at `alpha` over `bg`, as Scry's translucent tokens are drawn.
    fn mix(fg: Color32, alpha: f32, bg: Color32) -> [u8; 3] {
        let m = |f: u8, b: u8| (f32::from(f) * alpha + f32::from(b) * (1.0 - alpha)).round() as u8;
        [m(fg.r(), bg.r()), m(fg.g(), bg.g()), m(fg.b(), bg.b())]
    }

    /// The open page in the navigation is drawn on the accent background (Scry's `--selected`:
    /// the accent at 22 % or 16 % over the page); the other entries have none.
    #[test]
    fn selected_navigation_entry_has_the_accent() {
        for (theme, alpha) in [(Theme::Dark, 0.22), (Theme::Light, 0.16)] {
            let p = theme::of(theme);
            let selected = p.selected;
            assert_eq!([selected.r(), selected.g(), selected.b()], mix(theme::ACCENT, alpha, p.bg), "{theme:?}");
            let egui_ctx = t::themed(theme);
            let mut entries = Vec::new();
            let mut rects = Vec::new();
            for _ in 0..2 {
                entries.clear();
                let out = t::frame(&egui_ctx, Vec::new(), |ui| {
                    ui.set_width(200.0);
                    entries.push(nav_item(ui, false, "General", None, None).rect);
                    entries.push(nav_item(ui, true, "Bar", None, Some(("⚠1", warning()))).rect);
                    entries.push(nav_item(ui, false, "Rules", Some(error()), Some(("⛔2", error()))).rect);
                });
                rects = t::filled_rects(&t::shapes(&out));
            }
            let accented: Vec<_> = rects.iter().filter(|(_, fill)| *fill == selected).map(|(r, _)| *r).collect();
            assert_eq!(accented, [entries[1]], "{theme:?}: only the open page has the accent: {rects:?}");
            assert_eq!(entries[1].height(), theme::NAV_HEIGHT);
            for other in [entries[0], entries[2]] {
                assert!(
                    rects.iter().all(|(r, _)| *r != other),
                    "{theme:?}: an entry that is not open has no background"
                );
            }
        }
    }

    /// Draws [`edit_bool`] for `path` with `events` as input.
    fn draw_bool(
        egui_ctx: &egui::Context,
        doc: &mut Document,
        state: &mut UiState,
        path: &KeyPath,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let live = Live::default();
        t::frame(egui_ctx, events, |ui| {
            let current = doc.effective_value(path).and_then(Value::as_bool).unwrap_or(false);
            let mut ctx = Ctx { doc: &mut *doc, state: &mut *state, live: &live };
            edit_bool(ui, &mut ctx, path, current);
        })
    }

    /// A boolean setting is a switch (a rounded track of [`theme::TOGGLE_SIZE`], the accent when
    /// on), not a check box; a click switches it and writes the value.
    #[test]
    fn boolean_settings_are_switches() {
        for theme in [Theme::Dark, Theme::Light] {
            let (p, f) = (theme::of(theme), theme::form_of(theme));
            let mut doc = t::doc("[desktop_icons]\nauto_hide = false\n");
            let mut state = UiState::default();
            let path = KeyPath::parse("desktop_icons.auto_hide");
            let egui_ctx = t::themed(theme);
            let track = |out: &egui::FullOutput| {
                t::shapes(out).into_iter().find_map(|s| match s {
                    egui::Shape::Rect(r) if r.rect.size() == theme::TOGGLE_SIZE => Some(r),
                    _ => None,
                })
            };
            let _ = draw_bool(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
            let off = track(&draw_bool(&egui_ctx, &mut doc, &mut state, &path, Vec::new())).unwrap();
            assert_eq!(off.fill, f.fill, "{theme:?}: off");
            assert_eq!(off.corner_radius, egui::CornerRadius::same(8), "{theme:?}: a rounded track");
            let [press, release] = t::click(off.rect.center());
            let _ = draw_bool(&egui_ctx, &mut doc, &mut state, &path, press);
            let _ = draw_bool(&egui_ctx, &mut doc, &mut state, &path, release);
            assert_eq!(doc.effective_value(&path), Some(&Value::Boolean(true)), "{theme:?}: the click switched it on");
            let on = track(&draw_bool(&egui_ctx, &mut doc, &mut state, &path, Vec::new())).unwrap();
            assert_eq!(on.fill, p.accent, "{theme:?}: on is the accent");
        }
    }
}

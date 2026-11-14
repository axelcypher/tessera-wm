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
    /// The daemon's status of the automatic updates.
    pub update: Option<tessera_config::update::UpdateStatus>,
    pub update_error: Option<String>,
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
    /// The unit chosen for a length that is not set yet (it applies to the number typed next).
    pub length_units: HashMap<KeyPath, LengthUnit>,
    /// A length a switch to pixels rounded: the whole number written and the number before
    /// (`"13"`, `"12.5"`); switching back to % restores it.
    pub length_rounded: HashMap<KeyPath, (String, String)>,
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
    /// The app selected on the rules page.
    pub rule_app: Option<crate::app_rules::AppKey>,
    /// The search text of the app list.
    pub rule_filter: String,
    /// The "Add app" picker is open, with the executable typed into it.
    pub rule_adding: bool,
    pub rule_new_exe: String,
    /// The icons of the running apps.
    pub app_icons: super::app_icons::AppIcons,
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
    /// The version whose installation is being confirmed (the dialog of the Updates section).
    pub update_confirm: Option<String>,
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

/// [`label`] with a short help line below it (Scry's `.help`: small, in the weak colour, which
/// has 4.5:1).
pub(crate) fn label_with_help(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    help: Option<&str>,
    description: Option<&str>,
) {
    label_marked(ui, ctx, path, text, help, description, None);
}

/// Whether the value at `path` must be set: the schema lists its key as required in its table.
pub(crate) fn is_required(ctx: &Ctx<'_>, path: &KeyPath) -> bool {
    ctx.doc.schema_arc().is_required(path, Some(ctx.doc.user()))
}

/// Whether the value at `path` is not set in a file (only Tessera's built-in default, an
/// administrator default or nothing applies): its editor shows it in the weak colour, like a
/// placeholder, so that an unset field is told apart from a set one at a glance.
pub(crate) fn is_unset(ctx: &Ctx<'_>, path: &KeyPath) -> bool {
    matches!(ctx.doc.source(path), Source::Builtin | Source::Machine | Source::Unset)
}

/// The text of a value that is not set ("not set", "Default (x)", "any"): the weak colour.
pub(crate) fn unset_text(text: impl Into<String>) -> RichText {
    RichText::new(text).weak()
}

/// The text of a value in a combo box or on a button: the weak colour while it is not set
/// ([`unset_text`]), the normal colour once it is.
pub(crate) fn value_text(text: impl Into<String>, unset: bool) -> RichText {
    if unset { unset_text(text) } else { RichText::new(text) }
}

/// The small red "*" after the label of a field that must be set, with `hint` as its tooltip.
pub(crate) fn required_mark(ui: &mut Ui, hint: &str) -> egui::Response {
    let mark = RichText::new(s::REQUIRED_MARK).size(theme::REQUIRED_SIZE).strong().color(error());
    ui.label(mark).on_hover_text(hint)
}

/// [`label_with_help`] with the required mark: `required` forces it with that tooltip (a choice
/// of conditions of which one is needed); `None` marks the keys the schema requires.
pub(crate) fn label_marked(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    help: Option<&str>,
    description: Option<&str>,
    required: Option<&str>,
) {
    let worst = ctx.doc.problems().at(path).map(|p| p.severity).max();
    let rich = marked(RichText::new(text), worst);
    let required = required.or_else(|| is_required(ctx, path).then_some(s::REQUIRED_HINT));
    let text_line = |ui: &mut Ui, rich: RichText| match required {
        Some(hint) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::GAP_XS;
                let resp = ui.label(rich);
                required_mark(ui, hint);
                resp
            })
            .inner
        }
        None => ui.label(rich),
    };
    let resp = match help {
        Some(help) => {
            ui.vertical(|ui| {
                // The same width in every group of a page, so that the editors line up.
                ui.set_width(theme::LABEL_WIDTH);
                let resp = text_line(ui, rich);
                help_line(ui, help);
                resp
            })
            .inner
        }
        None => text_line(ui, rich),
    };
    let resp = resp.on_hover_ui(|ui| {
        ui.set_max_width(420.0);
        if let Some(d) = description {
            ui.label(d);
            ui.add_space(theme::GAP_S);
        }
        ui.label(RichText::new(path.to_string()).monospace().weak());
    });
    ctx.take_highlight(path, &resp);
}

/// A help line: small text in the weak colour (Scry: 0.82 em, `--text-dim`).
pub(crate) fn help_line(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(theme::SMALL_SIZE).weak());
}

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

/// [`row`] with a short help line below the editor, in the editor's column (Scry's `.help`).
/// Rows are separated by a line (Scry: the bottom edge of a `.field`).
pub(crate) fn row_with_help(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    help: Option<&str>,
    description: Option<&str>,
    editor: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) {
    row_with(ui, ctx, path, text, RowOpts { help, description, ..RowOpts::default() }, editor);
}

/// [`row`] of a value that must be set although the schema does not say so (one of several
/// conditions): the label has the required mark with `hint` as its tooltip.
pub(crate) fn required_row(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    description: Option<&str>,
    hint: &str,
    editor: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) {
    row_with(ui, ctx, path, text, RowOpts { description, required: Some(hint), ..RowOpts::default() }, editor);
}

/// What a row of [`row_with`] shows besides its label and editor.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RowOpts<'a> {
    /// A help line below the editor (the row is then [`theme::ROW_HELP_HEIGHT`] high).
    pub help: Option<&'a str>,
    /// The documentation, as the tooltip of the label.
    pub description: Option<&'a str>,
    /// The required mark with this tooltip (`None`: the keys the schema requires).
    pub required: Option<&'a str>,
    /// No **Reset** after the editor (a value that must stay, e.g. the key that enters a mode).
    pub without_reset: bool,
}

/// A row of a [`grid`] in one of the fixed heights ([`theme::ROW_HEIGHT`], with a help line
/// [`theme::ROW_HELP_HEIGHT`]): the label in the first line, the editor with its status, and the
/// help line below it.
pub(crate) fn row_with(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    text: &str,
    opts: RowOpts<'_>,
    editor: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) {
    let RowOpts { help, description, required, without_reset } = opts;
    let height = if help.is_some() { theme::ROW_HELP_HEIGHT } else { theme::ROW_HEIGHT };
    // The label in the first line of the row (the grid centres its cells vertically).
    ui.vertical(|ui| {
        ui.set_min_height(height);
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW_HEIGHT);
            label_marked(ui, ctx, path, text, None, description, required);
        });
    });
    let locked = ctx.locked(path);
    ui.vertical(|ui| {
        ui.set_min_height(height);
        // The help line follows the editor without a gap: a row with help is 26 + 16 px.
        let spacing = ui.spacing().item_spacing.y;
        if help.is_some() {
            ui.spacing_mut().item_spacing.y = 0.0;
        }
        // The status (Reset, lock, problems) right after the editor, also after a narrow one.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.y = spacing;
            ui.set_min_height(theme::ROW_HEIGHT);
            ui.add_enabled_ui(!locked, |ui| editor(ui, ctx));
            status_with(ui, ctx, path, !without_reset);
        });
        if let Some(help) = help {
            row_help_line(ui, help);
        }
    });
    ui.end_row();
    row_line(ui);
}

/// The help line of a field row (P6v10-N2): one line of [`theme::HELP_LINE_HEIGHT`] below the
/// editor that may be wider than the editor column, up to [`theme::HELP_MAX_WIDTH`] and the edge
/// of the page; a longer text ends in "…" and shows in full as the tooltip (egui's own for cut
/// labels).
fn row_help_line(ui: &mut Ui, text: &str) {
    let room = (ui.clip_rect().right() - ui.cursor().left()).clamp(theme::LABEL_WIDTH, theme::HELP_MAX_WIDTH);
    let size = egui::vec2(room, theme::HELP_LINE_HEIGHT);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(theme::HELP_LINE_HEIGHT);
        ui.set_max_width(room);
        ui.add(egui::Label::new(RichText::new(text).size(theme::SMALL_SIZE).weak()).truncate());
    });
}

/// The line below a row of a [`grid`], in the middle of the gap to the next row.
fn row_line(ui: &mut Ui) {
    let y = ui.cursor().top() - theme::ROW_GAP / 2.0;
    let color = theme::of(theme::theme_of(ui.visuals())).border;
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0_f32, color));
}

/// A grid for field rows: the labels in a column of [`theme::LABEL_WIDTH`], every row at least
/// [`theme::ROW_HEIGHT`] high and [`theme::ROW_GAP`] apart.
pub(crate) fn grid(ui: &mut Ui, id: impl std::hash::Hash, body: impl FnOnce(&mut Ui)) {
    let spacing = [theme::COLUMN_GAP, theme::ROW_GAP];
    egui::Grid::new(id)
        .num_columns(3)
        .spacing(spacing)
        .min_col_width(theme::LABEL_WIDTH)
        .min_row_height(theme::ROW_HEIGHT)
        .show(ui, body);
}

/// The title of a folding section (an accordion or the card of a list element): semibold in the
/// size of section titles ([`theme::ACCORDION_SIZE`]), so that it stands out from the labels of
/// the fields. A colour `title` has (findings) is kept.
pub(crate) fn accordion_title(ui: &Ui, title: RichText) -> RichText {
    title.strong().size(theme::ACCORDION_SIZE).family(theme::title_family(ui))
}

/// A folding section (an accordion): its title in [`accordion_title`] and the arrow of
/// [`theme::paint_accordion_chevron`]. Every folding section of the settings is made here (the
/// cards of list elements in `generic::collapsing_with_menu`).
pub(crate) fn accordion(ui: &Ui, title: impl Into<RichText>, id_salt: impl std::hash::Hash) -> egui::CollapsingHeader {
    egui::CollapsingHeader::new(accordion_title(ui, title.into())).id_salt(id_salt).icon(theme::paint_accordion_chevron)
}

/// "More options" (or another title): a button with an arrow that shows `body` below it, hidden
/// at first (Scry's `details.advanced`, drawn as a secondary button so that it reads as one).
/// `open` opens (`Some(true)`) or closes it, e.g. for a jump to a field inside. Returns the
/// response of the button and what `body` returned while it is shown.
pub(crate) fn more_options<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    title: &str,
    open: Option<bool>,
    body: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, Option<R>) {
    let id = ui.make_persistent_id(id_salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    if let Some(open) = open {
        state.set_open(open);
    }
    let shown = state.is_open();
    let resp = more_options_button(ui, title, shown);
    let resp = resp.on_hover_text(if shown { s::MORE_OPTIONS_HIDE_HINT } else { s::MORE_OPTIONS_SHOW_HINT });
    if resp.clicked() {
        state.toggle(ui);
    }
    let inner = state.show_body_unindented(ui, body).map(|r| r.inner);
    (resp, inner)
}

/// The button of [`more_options`]: the title and an arrow (down while the options are hidden, up
/// while they are shown) on the fill and edge of a button, as high as the input widgets.
fn more_options_button(ui: &mut Ui, title: &str, open: bool) -> egui::Response {
    let padding = ui.spacing().button_padding;
    let gap = ui.spacing().icon_spacing;
    let galley = egui::WidgetText::from(title).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let width = 2.0 * padding.x + galley.size().x + gap + theme::CHEVRON_WIDTH;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, theme::INPUT_HEIGHT), egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, enabled, open, title));
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact(&resp);
        let painter = ui.painter();
        painter.rect(rect, v.corner_radius, v.weak_bg_fill, v.bg_stroke, egui::StrokeKind::Inside);
        let text = egui::pos2(rect.left() + padding.x, rect.center().y - galley.size().y / 2.0);
        painter.galley(text, galley, v.text_color());
        let arrow = egui::pos2(rect.right() - padding.x - theme::CHEVRON_WIDTH / 2.0, rect.center().y);
        theme::paint_toggle_chevron(painter, arrow, open, theme::form_of(theme::theme_of(ui.visuals())).chevron);
    }
    resp
}

/// The title of a page with an optional explanation (Scry: 1.3 em, weight 600).
pub(crate) fn page_title(ui: &mut Ui, title: &str, intro: Option<&str>) {
    ui.label(RichText::new(title).size(theme::HEADING_SIZE).family(theme::title_family(ui)).strong());
    if let Some(t) = intro {
        ui.label(RichText::new(t).weak());
    }
    ui.add_space(theme::GAP_S);
}

/// The title of a section of a page with an optional explanation. Every section of every page
/// starts like this (the same space above, the same size).
pub(crate) fn section_title(ui: &mut Ui, title: &str, intro: Option<&str>) {
    section_title_at(ui, None, title, intro);
}

/// [`section_title`] of the section that edits `path`: a jump to `path` (search) scrolls to it.
pub(crate) fn section_title_at(ui: &mut Ui, at: Option<(&mut Ctx<'_>, &KeyPath)>, title: &str, intro: Option<&str>) {
    ui.add_space(theme::GROUP_GAP);
    let resp = ui.label(RichText::new(title).strong().size(SECTION_SIZE).family(theme::title_family(ui)));
    if let Some((ctx, path)) = at {
        ctx.take_highlight(path, &resp);
    }
    if let Some(t) = intro {
        ui.label(RichText::new(t).weak());
    }
    ui.add_space(theme::GAP_XS);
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
        .margin(theme::FIELD_MARGIN)
}

/// A combo box with Scry's arrow ([`theme::paint_chevron`]). Every combo box of the settings is
/// made here.
pub(crate) fn combo(id_salt: impl std::hash::Hash) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id_salt).icon(theme::paint_chevron)
}

/// A check box in the accent colour (Scry: a native 18 px check box with `accent-color`) for a
/// boolean value, with `text` after it (a click on the text switches too); the response is
/// changed when it was switched. It is as high as the other input widgets.
pub(crate) fn checkbox(ui: &mut Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    mark_box(ui, on, text.into(), Mark::Check)
}

/// A radio button drawn like [`checkbox`] (Scry: a native radio button in the accent colour):
/// an empty circle with an edge in the weak colour, the chosen one in the accent with a dot.
/// The response is clicked when it is chosen.
pub(crate) fn radio(ui: &mut Ui, selected: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let mut selected = selected;
    mark_box(ui, &mut selected, text.into(), Mark::Radio)
}

/// The two kinds of [`mark_box`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Check,
    Radio,
}

/// A check box or radio button of [`theme::CHECKBOX_SIZE`] with `text` after it, as high as the
/// other input widgets; a check box switches `on` when clicked.
fn mark_box(ui: &mut Ui, on: &mut bool, text: egui::WidgetText, mark: Mark) -> egui::Response {
    let gap = ui.spacing().icon_spacing;
    let galley = (!text.is_empty())
        .then(|| text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body));
    let width = theme::CHECKBOX_SIZE + galley.as_ref().map_or(0.0, |g| gap + g.size().x);
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if mark == Mark::Check && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (value, enabled) = (*on, ui.is_enabled());
    let label = galley.as_ref().map(|g| g.text().to_owned()).unwrap_or_default();
    let kind = if mark == Mark::Check { egui::WidgetType::Checkbox } else { egui::WidgetType::RadioButton };
    resp.widget_info(|| egui::WidgetInfo::selected(kind, enabled, value, &label));
    if ui.is_rect_visible(rect) {
        let theme = theme::theme_of(ui.visuals());
        let (p, f) = (theme::of(theme), theme::form_of(theme));
        let size = egui::Vec2::splat(theme::CHECKBOX_SIZE);
        let square = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - size.y / 2.0), size);
        // The edge of an empty one in the weak colour: 3:1 against the page (WCAG 1.4.11).
        let edge = egui::Stroke::new(1.0_f32, if resp.hovered() { p.text } else { p.weak });
        let focus = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
        let painter = ui.painter();
        match mark {
            Mark::Check => {
                let radius = theme::CHECKBOX_RADIUS;
                if value {
                    painter.rect_filled(square, radius, p.accent);
                    let at = |x: f32, y: f32| square.min + egui::vec2(x, y) * theme::CHECKBOX_SIZE;
                    let tick = vec![at(0.26, 0.52), at(0.43, 0.69), at(0.75, 0.33)];
                    painter.add(egui::epaint::PathShape::line(tick, egui::Stroke::new(2.0_f32, p.on_accent)));
                } else {
                    painter.rect(square, radius, f.fill, edge, egui::StrokeKind::Inside);
                }
                if resp.has_focus() {
                    let ring = square.expand(theme::FOCUS_GAP);
                    painter.rect_stroke(ring, f32::from(radius) + theme::FOCUS_GAP, focus, egui::StrokeKind::Outside);
                }
            }
            Mark::Radio => {
                let (center, r) = (square.center(), theme::CHECKBOX_SIZE / 2.0);
                if value {
                    painter.circle_filled(center, r, p.accent);
                    painter.circle_filled(center, r * 0.4, p.on_accent);
                } else {
                    painter.circle(center, r - 0.5, f.fill, edge);
                }
                if resp.has_focus() {
                    painter.circle_stroke(center, r + theme::FOCUS_GAP + theme::FOCUS_WIDTH / 2.0, focus);
                }
            }
        }
        if let Some(galley) = galley {
            let pos = egui::pos2(square.right() + gap, rect.center().y - galley.size().y / 2.0);
            painter.galley(pos, galley, ui.visuals().text_color());
        }
    }
    resp
}

/// The keyboard focus outline around `resp` (Scry's `:focus-visible`), for widgets egui draws
/// without one.
fn focus_ring(ui: &Ui, resp: &egui::Response) {
    if resp.has_focus() {
        let p = theme::of(theme::theme_of(ui.visuals()));
        let ring = resp.rect.expand(theme::FOCUS_GAP);
        let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
        let radius = f32::from(theme::RADIUS) + theme::FOCUS_GAP;
        ui.painter().rect_stroke(ring, radius, stroke, egui::StrokeKind::Outside);
    }
}

/// A navigation entry of the sidebar (Scry's `.nav-item`): weak text, a background under the
/// pointer, and the open page on the accent background ([`theme::Palette::selected`]) in normal
/// text. `color` colours the text of an entry that is not open (errors); `pill` is a count drawn
/// as a pill in its colour at the right end (Scry's `.count`); `mark` a sign before it.
pub(crate) fn nav_item(
    ui: &mut Ui,
    selected: bool,
    text: &str,
    color: Option<Color32>,
    pill: Option<(&str, Color32)>,
    mark: Option<(&str, Color32)>,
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
        // Under the pointer normal text, also for a page with errors (the error colour on the
        // hover fill has 4.3:1 in the light theme; the pill keeps it).
        let fg = match (selected || hovered, color) {
            (true, _) => p.text,
            (false, Some(c)) => c,
            (false, None) => p.weak,
        };
        let body = egui::TextStyle::Body.resolve(ui.style());
        let left = egui::pos2(rect.left() + theme::NAV_PADDING, rect.center().y);
        painter.text(left, egui::Align2::LEFT_CENTER, text, body, fg);
        let mut right = rect.right() - theme::NAV_PADDING;
        if let Some((count, fill)) = pill {
            let font = egui::FontId::proportional(theme::BADGE_SIZE);
            let galley = painter.layout_no_wrap(count.to_owned(), font, theme::text_on(fill));
            let size = galley.size() + 2.0 * theme::PILL_PADDING;
            // At least round: a single digit is a circle.
            let size = egui::vec2(size.x.max(size.y), size.y);
            let pill = egui::Rect::from_min_size(egui::pos2(right - size.x, rect.center().y - size.y / 2.0), size);
            painter.rect_filled(pill, egui::CornerRadius::same(u8::MAX), fill);
            painter.galley(pill.center() - galley.size() / 2.0, galley, theme::text_on(fill));
            right = pill.left() - theme::PILL_GAP;
        }
        if let Some((sign, c)) = mark {
            let small = egui::TextStyle::Small.resolve(ui.style());
            painter.text(egui::pos2(right, rect.center().y), egui::Align2::RIGHT_CENTER, sign, small, c);
        }
        // The keyboard focus inside the entry: the sidebar ends at its edges.
        if resp.has_focus() {
            let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
            painter.rect_stroke(rect, theme::RADIUS, stroke, egui::StrokeKind::Inside);
        }
    }
    resp
}

/// A card (Scry's `.card`): a list entry on a surface with an edge, with little space inside
/// ([`theme::CARD_MARGIN`]).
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

/// A group of the fields of a nested table (Scry's `fieldset.nested`): an edge without a
/// surface.
pub(crate) fn group<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let p = theme::of(theme::theme_of(ui.visuals()));
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(theme::RADIUS)
        .inner_margin(theme::CARD_MARGIN)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
}

/// A box with a dashed edge (Scry's `.unused`: values that have no effect).
pub(crate) fn dashed_box<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let inner = egui::Frame::new().inner_margin(theme::CARD_MARGIN).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui)
    });
    let r = inner.response.rect.shrink(0.5);
    let edge = egui::Stroke::new(1.0_f32, theme::form_of(theme::theme_of(ui.visuals())).border_hover);
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    ui.painter().extend(egui::Shape::dashed_line(&corners, edge, 4.0, 3.0));
    inner
}

/// A button with `fill` (normal, under the pointer), optionally the edge `edge`, and the text
/// colour `fg` in every state.
fn coloured_button(ui: &mut Ui, text: &str, fill: [Color32; 2], edge: Option<Color32>, fg: Color32) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (v, fill) in [(&mut w.inactive, fill[0]), (&mut w.hovered, fill[1]), (&mut w.active, fill[0])] {
            v.weak_bg_fill = fill;
            v.bg_fill = fill;
            if let Some(edge) = edge {
                v.bg_stroke.color = edge;
            }
            v.fg_stroke.color = fg;
        }
        ui.add(egui::Button::new(RichText::new(text).strong()))
    })
    .inner
}

/// The primary button of the window (Scry's `button.primary`: **Save**): the accent with white
/// text and the focus outline around it; disabled it looks like any other disabled button.
pub(crate) fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    if !enabled {
        return ui.add_enabled(false, egui::Button::new(text));
    }
    let p = theme::of(theme::theme_of(ui.visuals()));
    let resp = coloured_button(ui, text, [p.primary, p.primary_hover], Some(p.primary), p.on_accent);
    focus_ring(ui, &resp);
    resp
}

/// A button without a fill (Scry's `button.ghost`: **Discard**); under the pointer it has the
/// fill of a button.
pub(crate) fn ghost_button(ui: &mut Ui, text: &str) -> egui::Response {
    let theme = theme::theme_of(ui.visuals());
    let (p, f) = (theme::of(theme), theme::form_of(theme));
    coloured_button(ui, text, [Color32::TRANSPARENT, f.fill_hover], None, p.widget_text)
}

/// A button whose text is in the colour of errors (Scry's `button.danger`: an action that loses
/// changes). Under the pointer only its edge changes: on the hover fill of buttons the dark
/// theme's error colour has 4.3:1.
pub(crate) fn danger_button(ui: &mut Ui, text: &str) -> egui::Response {
    let theme = theme::theme_of(ui.visuals());
    let (p, f) = (theme::of(theme), theme::form_of(theme));
    coloured_button(ui, text, [f.fill, f.fill], None, p.error)
}

/// A segmented choice (Scry's segmented control): the options side by side, the chosen one on
/// the accent background; each option's hint is its tooltip. Returns the option clicked (if it is
/// not the current one) and the response of the whole control.
pub(crate) fn segmented<T: PartialEq + Clone>(
    ui: &mut Ui,
    current: &T,
    options: &[(T, String, String)],
) -> (Option<T>, egui::Response) {
    let mut chosen = None;
    let inner = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_XS;
        for (value, label, hint) in options {
            let selected = value == current;
            let resp = ui.add(egui::Button::selectable(selected, label.as_str())).on_hover_text(hint.as_str());
            if resp.clicked() && !selected {
                chosen = Some(value.clone());
            }
        }
    });
    (chosen, inner.response)
}

/// Text that is shown as a hint/explanation.
pub(crate) fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).weak().italics());
}

/// A check box for a boolean setting.
pub(crate) fn edit_bool(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: bool) {
    let mut v = current;
    if checkbox(ui, &mut v, "").changed() {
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
    let unset = current.is_none() || is_unset(ctx, path);
    combo(path).selected_text(value_text(text(current), unset)).show_ui(ui, |ui| {
        for choice in [None, Some(true), Some(false)] {
            let label = value_text(text(choice), choice.is_none());
            if ui.selectable_label(current == choice, label).clicked() && current != choice {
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
    let drag = egui::DragValue::new(&mut v).range(lo..=hi).clamp_existing_to_range(false).speed(speed);
    let resp = add_value(ui, is_unset(ctx, path), drag);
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
    let resp = add_value(ui, is_unset(ctx, path), drag.max_decimals(3));
    if resp.changed() && v.to_bits() != current.to_bits() {
        ctx.set(path, Value::Float(v));
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// Adds `widget` (a number field or a slider) with its text in the weak colour while the value
/// is `unset` (normal under the pointer). Always in a scope of its own, so that its id stays the
/// same when the value becomes set while it is edited.
pub(crate) fn add_value(ui: &mut Ui, unset: bool, widget: impl egui::Widget) -> egui::Response {
    ui.scope(|ui| {
        if unset {
            let weak = ui.visuals().weak_text_color();
            ui.visuals_mut().widgets.inactive.fg_stroke.color = weak;
        }
        ui.add(widget)
    })
    .inner
}

/// A text field of a value: its hint says "not set" while the value is not set, and a default
/// it shows is in the weak colour like a placeholder.
fn value_field<'t>(ui: &Ui, text: &'t mut dyn egui::TextBuffer, unset: bool, hint_text: &str) -> TextEdit<'t> {
    let edit = field(text);
    if !unset {
        return edit.hint_text(hint_text);
    }
    let hint = if hint_text.is_empty() { s::NOT_SET } else { hint_text };
    edit.hint_text(hint).text_color(ui.visuals().weak_text_color())
}

pub(crate) fn edit_string(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: &str, hint_text: &str) {
    let mut v = current.to_owned();
    let unset = is_unset(ctx, path);
    let resp = ui.add(value_field(ui, &mut v, unset, hint_text).desired_width(260.0));
    if resp.changed() {
        ctx.set(path, Value::String(v));
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// A combo box of fixed choices stored as text, `(value, label)`: it shows the label of
/// `current` (in the weak colour while the value is not set, `current` is then the default).
pub(crate) fn edit_choice(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: &str, options: &[(&str, &str)]) {
    let shown = options.iter().find(|(v, _)| *v == current).map_or(current, |(_, label)| *label);
    let shown = value_text(shown, is_unset(ctx, path));
    combo(path).selected_text(shown).width(220.0).show_ui(ui, |ui| {
        for (value, label) in options {
            if ui.selectable_label(*value == current, *label).clicked() && *value != current {
                ctx.set(path, Value::String((*value).to_owned()));
            }
        }
    });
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
    let unset = current.is_empty() || is_unset(ctx, path);
    combo(path).selected_text(value_text(shown, unset)).width(220.0).show_ui(ui, |ui| {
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

/// The unit of a length (`tessera_core::rules::Length`): pixels or percent of the work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LengthUnit {
    Px,
    Percent,
}

impl LengthUnit {
    fn label(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Percent => "%",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Px => s::LENGTH_PX_HINT,
            Self::Percent => s::LENGTH_PERCENT_HINT,
        }
    }
}

/// How a length is written in the file: a bare number (pixels, `99`), pixels with their unit
/// (`"99px"`, explicitly meant; `tesserac check` does not suggest percent for them) or percent
/// (`"99%"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Notation {
    Bare,
    Px,
    Percent,
}

impl Notation {
    pub(crate) fn unit(self) -> LengthUnit {
        if self == Self::Percent { LengthUnit::Percent } else { LengthUnit::Px }
    }
}

/// Whether `t` is a number as a length writes it (the schema's `-?[0-9.]+`): digits with at
/// most one point, no exponent, no `inf` or `NaN`.
fn is_decimal(t: &str) -> bool {
    let digits = t.strip_prefix('-').unwrap_or(t);
    digits.chars().any(|c| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
}

/// The number of a length as it is written in the file (the text, so that `"33.3%"` stays
/// `33.3`) and its notation; `None` for a value that is no length. A float is pixels (Tessera
/// rounds it).
pub(crate) fn split_length(v: &Value) -> Option<(String, Notation)> {
    let (number, notation) = match v {
        Value::Integer(i) => (i.to_string(), Notation::Bare),
        Value::Float(f) => (f.to_string(), Notation::Bare),
        Value::String(t) => {
            let t = t.trim();
            match (t.strip_suffix('%'), t.strip_suffix("px")) {
                (Some(n), _) => (n.trim().to_owned(), Notation::Percent),
                (None, Some(n)) => (n.trim().to_owned(), Notation::Px),
                (None, None) => (t.to_owned(), Notation::Bare),
            }
        }
        _ => return None,
    };
    is_decimal(&number).then_some((number, notation))
}

/// `number` written as a length in `notation`: `99`, `"99px"` or `"33.3%"` (the number as it
/// is typed). Pixels are whole numbers in the range of the configuration (`i32`); percent is
/// any finite number.
pub(crate) fn length_value(number: &str, notation: Notation) -> Result<Value, String> {
    let n = number.trim();
    if !is_decimal(n) {
        return Err(format!("expected a number, e.g. 50 ({})", notation.unit().hint()));
    }
    match notation {
        Notation::Bare | Notation::Px => {
            let px: i32 = n.parse().map_err(|_| {
                if n.contains('.') { "pixels are whole numbers".to_owned() } else { "too large for pixels".to_owned() }
            })?;
            Ok(if notation == Notation::Px { Value::String(format!("{px}px")) } else { Value::Integer(px.into()) })
        }
        Notation::Percent => {
            let finite = n.parse::<f32>().is_ok_and(f32::is_finite);
            if finite { Ok(Value::String(format!("{n}%"))) } else { Err("too large a percentage".to_owned()) }
        }
    }
}

/// `number` rounded to whole pixels (`12.5` → `13`); `None` outside the range of pixels.
fn whole_pixels(number: &str) -> Option<String> {
    let n: f64 = number.trim().parse().ok()?;
    let rounded = n.round();
    (rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX)).then(|| format!("{rounded:.0}"))
}

/// A length (P6, user report: `width = 99` was meant as 99 %): the number, and the unit chosen
/// next to it (Scry's duration pattern). The number is shown and written as it is in the file.
/// Switching the unit keeps the number and changes how it is written: `99` → `"99%"`, and a
/// deliberate switch to pixels writes `"99px"` (explicit pixels, no "did you mean percent").
/// Pixels are whole: switching `"12.5%"` to px writes `"13px"` and says "rounded from 12.5";
/// switching back to % restores `"12.5%"` (as does Undo). A number typed with its unit
/// (`"99%"`, `"400px"`) takes that unit.
pub(crate) fn edit_length(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let written = current.and_then(split_length);
    let notation = written.as_ref().map(|(_, n)| *n).unwrap_or_else(|| match ctx.state.length_units.get(path) {
        Some(LengthUnit::Percent) => Notation::Percent,
        Some(LengthUnit::Px) | None => Notation::Bare,
    });
    let unit = notation.unit();
    let display = match (&written, current) {
        (Some((n, _)), _) => n.clone(),
        (None, Some(v)) => v.as_str().map_or_else(|| v.to_string(), str::to_owned),
        (None, None) => String::new(),
    };
    ui.scope(|ui| {
        // The number and its unit belong together.
        ui.spacing_mut().item_spacing.x = theme::GAP_XS;
        buffered_text(ui, ctx, path, display, theme::LENGTH_WIDTH, move |t| {
            let t = t.trim();
            match (t.strip_suffix('%'), t.strip_suffix("px")) {
                (Some(n), _) => length_value(n, Notation::Percent),
                (None, Some(n)) => length_value(n, Notation::Px),
                (None, None) => length_value(t, notation),
            }
        });
        let mut chosen = unit;
        let unit_text = value_text(unit.label(), is_unset(ctx, path));
        let combo = combo((path, "unit")).selected_text(unit_text).width(theme::LENGTH_UNIT_WIDTH);
        combo
            .show_ui(ui, |ui| {
                for u in [LengthUnit::Px, LengthUnit::Percent] {
                    ui.selectable_value(&mut chosen, u, u.label()).on_hover_text(u.hint());
                }
            })
            .response
            .on_hover_text(unit.hint());
        // The number a switch to pixels rounded, while the value is still that rounded number.
        let rounded_from = match (&written, ctx.state.length_rounded.get(path)) {
            (Some((n, Notation::Px | Notation::Bare)), Some((rounded, original))) if n == rounded => {
                Some(original.clone())
            }
            _ => None,
        };
        if let Some(original) = &rounded_from {
            ui.label(RichText::new(format!("{} {original}", s::LENGTH_ROUNDED)).size(theme::SMALL_SIZE).weak())
                .on_hover_text(s::LENGTH_ROUNDED_HINT);
        }
        if chosen == unit {
            return;
        }
        ctx.state.length_units.insert(path.clone(), chosen);
        ctx.state.buffers.remove(path);
        let Some((number, _)) = written else { return };
        let value = match chosen {
            LengthUnit::Percent => length_value(rounded_from.as_deref().unwrap_or(&number), Notation::Percent),
            LengthUnit::Px => {
                let whole = whole_pixels(&number).unwrap_or_else(|| number.clone());
                if whole != number {
                    ctx.state.length_rounded.insert(path.clone(), (whole.clone(), number.clone()));
                }
                length_value(&whole, Notation::Px)
            }
        };
        match value {
            Ok(v) => {
                ctx.doc.end_edit();
                ctx.set(path, v);
                ctx.doc.end_edit();
            }
            Err(e) => ctx.error(e),
        }
    });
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
    let unset = is_unset(ctx, path);
    let resp = ui.add(value_field(ui, &mut text, unset, "").desired_width(width));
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
    let unset = is_unset(ctx, path);
    let mut edit = field(&mut v).desired_width(width).font(egui::TextStyle::Monospace).hint_text("command");
    if check.is_err() {
        edit = edit.text_color(error());
    } else if unset {
        edit = edit.text_color(ui.visuals().weak_text_color());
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
            ui.set_min_width(theme::MENU_MIN_WIDTH);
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
        ui.set_min_width(theme::MENU_MIN_WIDTH);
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
    ui.add_space(theme::GAP_S);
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
                    entries.push(nav_item(ui, false, "General", None, None, None).rect);
                    entries.push(nav_item(ui, true, "Bar", None, Some(("1", p.warning)), None).rect);
                    let rules =
                        nav_item(ui, false, "Rules", Some(p.error), Some(("2", p.error)), Some(("⏺", p.warning)));
                    entries.push(rules.rect);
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
            // The counts of findings are pills in the colour of errors or warnings at the right end.
            for (entry, fill) in [(entries[1], p.warning), (entries[2], p.error)] {
                let pill = rects.iter().find(|(r, c)| *c == fill && entry.contains_rect(*r));
                let pill = pill.map(|(r, _)| *r).unwrap();
                assert!(pill.right() < entry.right() && pill.center().x > entry.center().x, "{theme:?}: {pill:?}");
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

    /// A boolean setting is a check box in the accent colour (Scry: an 18 px native check box
    /// with `accent-color`): empty it has the fill of a field and an edge in the weak colour,
    /// ticked the accent; a click ticks it and writes the value.
    #[test]
    fn boolean_settings_are_accent_check_boxes() {
        for theme in [Theme::Dark, Theme::Light] {
            let (p, f) = (theme::of(theme), theme::form_of(theme));
            let mut doc = t::doc("[desktop_icons]\nauto_hide = false\n");
            let mut state = UiState::default();
            let path = KeyPath::parse("desktop_icons.auto_hide");
            let egui_ctx = t::themed(theme);
            let square = |out: &egui::FullOutput| {
                t::shapes(out).into_iter().find_map(|s| match s {
                    egui::Shape::Rect(r) if r.rect.size() == egui::Vec2::splat(theme::CHECKBOX_SIZE) => Some(r),
                    _ => None,
                })
            };
            let _ = draw_bool(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
            let off = square(&draw_bool(&egui_ctx, &mut doc, &mut state, &path, Vec::new())).unwrap();
            assert_eq!((off.fill, off.stroke.color), (f.fill, p.weak), "{theme:?}: empty");
            let [press, release] = t::click(off.rect.center());
            let _ = draw_bool(&egui_ctx, &mut doc, &mut state, &path, press);
            let _ = draw_bool(&egui_ctx, &mut doc, &mut state, &path, release);
            assert_eq!(doc.effective_value(&path), Some(&Value::Boolean(true)), "{theme:?}: the click ticked it");
            let on = square(&draw_bool(&egui_ctx, &mut doc, &mut state, &path, Vec::new())).unwrap();
            assert_eq!(on.fill, p.accent, "{theme:?}: ticked is the accent");
        }
    }

    /// Lengths are a number and a notation: a bare number is pixels, `"NNpx"` explicit pixels,
    /// `"NN%"` percent; the number is kept as it is written (`33.3`, not the f32 value), and only
    /// lengths the configuration reads are written (P6v11-N1, N2).
    #[test]
    fn lengths_are_a_number_and_a_notation() {
        let s = |t: &str| Value::String(t.to_owned());
        let n = |t: &str, notation| Some((t.to_owned(), notation));
        assert_eq!(split_length(&Value::Integer(99)), n("99", Notation::Bare));
        assert_eq!(split_length(&Value::Float(99.5)), n("99.5", Notation::Bare));
        assert_eq!(split_length(&s("99%")), n("99", Notation::Percent));
        assert_eq!(split_length(&s("33.3%")), n("33.3", Notation::Percent));
        assert_eq!(split_length(&s("400px")), n("400", Notation::Px));
        assert_eq!(split_length(&s("wide")), None);
        assert_eq!(split_length(&s("inf%")), None);
        assert_eq!(length_value("99", Notation::Bare), Ok(Value::Integer(99)));
        assert_eq!(length_value("99", Notation::Px), Ok(s("99px")));
        assert_eq!(length_value("33.3", Notation::Percent), Ok(s("33.3%")));
        for (typed, notation) in [
            ("inf", Notation::Percent),
            ("NaN", Notation::Percent),
            ("1e5", Notation::Percent),
            ("1e12", Notation::Bare),
            ("1000000000000", Notation::Bare),
            ("12.5", Notation::Px),
            ("", Notation::Bare),
            ("1.2.3", Notation::Percent),
        ] {
            assert!(length_value(typed, notation).is_err(), "{typed} {notation:?}");
        }
        // Whatever is written is a length the configuration reads.
        for (number, notation) in [("99", Notation::Bare), ("-5", Notation::Px), ("33.3", Notation::Percent)] {
            let v = length_value(number, notation).unwrap();
            let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            assert!(text.parse::<tessera_core::rules::Length>().is_ok(), "{text}");
        }
    }

    /// Draws [`edit_length`] for `path` with `events` as input; the texts with their centres.
    fn draw_length(
        egui_ctx: &egui::Context,
        doc: &mut Document,
        state: &mut UiState,
        path: &KeyPath,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let live = Live::default();
        let out = t::frame(egui_ctx, events, |ui| {
            let current = doc.effective_value(path).cloned();
            let mut ctx = Ctx { doc: &mut *doc, state: &mut *state, live: &live };
            ui.horizontal(|ui| edit_length(ui, &mut ctx, path, current.as_ref()));
        });
        t::shapes(&out)
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos + text.galley.size() / 2.0)),
                _ => None,
            })
            .collect()
    }

    /// User report: `geometry = { width = 99, … }` was meant as 99 % but is 99 pixels. The field
    /// shows the number with its unit next to it; switching the unit to % keeps the number and
    /// writes `"99%"`; back to px writes `"99px"`.
    #[test]
    fn a_length_shows_its_unit_and_switches_the_notation() {
        let mut doc = t::doc("[[rules]]\nexe = \"chrome.exe\"\ngeometry = { width = 99, height = 99 }\n");
        let mut state = UiState::default();
        let path = KeyPath::parse("rules[0].geometry.width");
        let egui_ctx = t::themed(Theme::Dark);
        let at = |texts: &[(String, egui::Pos2)], text: &str| {
            texts.iter().rev().find(|(t, _)| t == text).map(|(_, p)| *p).unwrap_or_else(|| panic!("{text}: {texts:?}"))
        };
        let switch = |doc: &mut Document, state: &mut UiState, from: &str, to: &str| {
            let _ = draw_length(&egui_ctx, doc, state, &path, Vec::new());
            let texts = draw_length(&egui_ctx, doc, state, &path, Vec::new());
            assert!(texts.iter().any(|(t, _)| t == "99"), "{texts:?}");
            let [press, release] = t::click(at(&texts, from));
            let _ = draw_length(&egui_ctx, doc, state, &path, press);
            let _ = draw_length(&egui_ctx, doc, state, &path, release);
            let texts = draw_length(&egui_ctx, doc, state, &path, Vec::new());
            let [press, release] = t::click(at(&texts, to));
            let _ = draw_length(&egui_ctx, doc, state, &path, press);
            let _ = draw_length(&egui_ctx, doc, state, &path, release);
        };
        switch(&mut doc, &mut state, "px", "%");
        assert_eq!(doc.effective_value(&path), Some(&Value::String("99%".into())));
        // A deliberate switch to pixels writes them with their unit (P6v11-N3).
        switch(&mut doc, &mut state, "%", "px");
        assert_eq!(doc.effective_value(&path), Some(&Value::String("99px".into())));
    }

    /// "More options" is a button with an arrow (a fill and an edge, as high as the input
    /// widgets), its options hidden at first; a click shows them, another hides them, and a jump
    /// to a field inside (`open`) shows them.
    #[test]
    fn more_options_is_a_button_that_shows_its_options() {
        let egui_ctx = t::themed(Theme::Dark);
        // Hidden at once, without the closing animation.
        egui_ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let f = theme::form_of(Theme::Dark);
        let draw = |events: Vec<egui::Event>, open: Option<bool>| {
            let mut button = None;
            let mut shown = false;
            let out = t::frame(&egui_ctx, events, |ui| {
                let (resp, inner) = more_options(ui, "more", s::MORE_OPTIONS, open, |ui| ui.label("Inside"));
                button = Some(resp.rect);
                shown = inner.is_some();
            });
            (button.unwrap(), shown, out)
        };
        let (rect, shown, out) = draw(Vec::new(), None);
        assert!(!shown, "hidden at first");
        assert!((rect.height() - theme::INPUT_HEIGHT).abs() <= 0.5, "{rect:?}");
        let frame = t::shapes(&out).into_iter().find_map(|s| match s {
            egui::Shape::Rect(r) if r.rect == rect => Some(r),
            _ => None,
        });
        let frame = frame.unwrap();
        assert_eq!((frame.fill, frame.stroke.color), (f.fill, f.border), "the fill and edge of a button");
        let texts = t::drawn_texts(&out);
        assert!(texts.iter().any(|(text, _, r)| text == s::MORE_OPTIONS && rect.contains_rect(*r)), "{texts:?}");
        let arrow =
            t::shapes(&out).into_iter().any(|s| matches!(s, egui::Shape::Path(p) if rect.contains(p.points[1])));
        assert!(arrow, "an arrow in the button");
        for (what, expected) in [("a click shows the options", true), ("another click hides them", false)] {
            let [press, release] = t::click(rect.center());
            let _ = draw(press, None);
            let _ = draw(release, None);
            assert_eq!(draw(Vec::new(), None).1, expected, "{what}");
        }
        assert!(draw(Vec::new(), Some(true)).1, "a jump to a field inside shows them");
    }

    /// Rows have fixed heights: a single-line row is 32 px from the next, a row with a help line
    /// 48 px, and the label sits in the line of the editor; a required key has a small red "*".
    #[test]
    fn rows_have_fixed_heights_and_required_marks() {
        let mut doc = t::doc("[[rgb.devices]]\nname = \"a\"\nbackend = \"wled\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let egui_ctx = t::themed(Theme::Dark);
        let device = KeyPath::parse("rgb.devices[0]");
        let mut tops = Vec::new();
        let mut out = None;
        for _ in 0..3 {
            tops.clear();
            out = Some(t::frame(&egui_ctx, Vec::new(), |ui| {
                let mut ctx = Ctx { doc: &mut doc, state: &mut state, live: &live };
                grid(ui, "rows", |ui| {
                    for (key, help) in [("name", Some("A help line")), ("host", None), ("port", None)] {
                        let p = device.key(key);
                        row_with_help(ui, &mut ctx, &p, key, help, None, |ui, _| {
                            tops.push(ui.add(egui::Button::new("x")).rect);
                        });
                    }
                });
            }));
        }
        let pitch = |i: usize| tops[i + 1].top() - tops[i].top();
        assert!((pitch(0) - (theme::ROW_HELP_HEIGHT + theme::ROW_GAP)).abs() <= 0.5, "with help: {tops:?}");
        assert!((pitch(1) - (theme::ROW_HEIGHT + theme::ROW_GAP)).abs() <= 0.5, "single line: {tops:?}");
        let texts = t::drawn_texts(&out.unwrap());
        let label = texts.iter().find(|(text, _, _)| text == "name").unwrap();
        assert!((label.2.center().y - tops[0].center().y).abs() <= 1.5, "the label in the line of the editor");
        // `name` is required by the schema, `host` is not.
        let marks: Vec<_> = texts.iter().filter(|(text, _, _)| text == s::REQUIRED_MARK).collect();
        assert_eq!(marks.len(), 1, "{texts:?}");
        assert_eq!(marks[0].1, theme::of(Theme::Dark).error, "the mark is red");
        assert!(marks[0].2.left() > label.2.right() && (marks[0].2.top() - label.2.top()).abs() < 8.0);
        let ctx = Ctx { doc: &mut doc, state: &mut state, live: &live };
        assert!(is_required(&ctx, &device.key("backend")) && !is_required(&ctx, &device.key("host")));
        assert!(!is_required(&ctx, &KeyPath::parse("rgb.devices")), "only keys of a table");
    }

    /// A value that is not set is drawn in the weak colour, like a placeholder; a set one in the
    /// normal colour: the text of a number field, a text field and a combo box.
    #[test]
    fn unset_values_are_drawn_in_the_weak_colour() {
        for theme in [Theme::Dark, Theme::Light] {
            let p = theme::of(theme);
            let egui_ctx = t::themed(theme);
            let colors = |text: &str| {
                let mut doc = t::doc(text);
                let mut state = UiState::default();
                let live = Live::default();
                let mut out = None;
                for _ in 0..2 {
                    out = Some(t::frame(&egui_ctx, Vec::new(), |ui| {
                        let mut ctx = Ctx { doc: &mut doc, state: &mut state, live: &live };
                        edit_int(ui, &mut ctx, &KeyPath::parse("general.resize_delta"), 77, None, None);
                        edit_string(ui, &mut ctx, &KeyPath::parse("community_rules.url"), "https://x", "");
                        edit_tristate(ui, &mut ctx, &KeyPath::parse("rules[0].follow"), None);
                    }));
                }
                t::drawn_texts(&out.unwrap())
            };
            let color_of = |texts: &[(String, Color32, egui::Rect)], text: &str| {
                texts.iter().find(|(t, _, _)| t == text).map(|(_, c, _)| *c).unwrap_or_else(|| panic!("{text}"))
            };
            let unset = colors("[[rules]]\nexe = \"a.exe\"\n");
            for text in ["77", "https://x", "default"] {
                assert_eq!(color_of(&unset, text), p.weak, "{theme:?}: unset {text}");
            }
            let set = colors(
                "[general]\nresize_delta = 77\n[community_rules]\nurl = \"https://x\"\n[[rules]]\nexe = \"a.exe\"\n",
            );
            for text in ["77", "https://x"] {
                assert_eq!(color_of(&set, text), p.widget_text, "{theme:?}: set {text}");
            }
        }
    }

    /// On the App rules page the condition of an app (its executable) has the required mark.
    #[test]
    fn the_condition_of_an_app_is_required() {
        let mut doc = t::doc(
            "[[rules]]
exe = \"a.exe\"
action = \"float\"
",
        );
        let mut state = UiState::default();
        let texts = t::render(&mut doc, &mut state, &Live::default(), super::super::rules_page::page);
        assert!(t::shows(&texts, "Executable"), "{texts:?}");
        assert_eq!(texts.iter().filter(|t| *t == s::REQUIRED_MARK).count(), 1, "{texts:?}");
        assert!(!doc.is_dirty(), "rendering changes nothing");
    }
}

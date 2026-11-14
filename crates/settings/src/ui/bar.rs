//! The status bar: appearance, the monitors that show it, the widgets in the left, center and
//! right sections, the options of each widget and the settings of the bar on some monitors.

use eframe::egui::{self, RichText, Ui};
use tessera_config::bar::{BarAction, WidgetKind};
use toml::{Table, Value};

use crate::choices::{self, Source};
use crate::keypath::KeyPath;
use crate::strings as s;

use super::theme;
use super::widgets::{self, Ctx, MenuItem};
use super::{generic, monitor_list};

/// The subpages of the Bar page of which there is only one, with the settings they show (see
/// [`super::pages::SubDef`]).
pub(crate) const SUBPAGES: &[super::pages::SubDef] = &[];

/// The subpage of the Bar page that shows `path`, for subpages of list elements (`None`: the static
/// subpages decide, see [`super::pages::Page::locate`]).
pub(crate) fn locate(path: &KeyPath, doc: &crate::document::Document) -> Option<super::pages::Sub> {
    let _ = (path, doc);
    None
}

/// The title of a subpage of the Bar page that shows a list element (`None`: the title of its
/// [`super::pages::SubDef`]).
pub(crate) fn sub_title(sub: &super::pages::Sub, doc: &crate::document::Document) -> Option<String> {
    let _ = (sub, doc);
    None
}

const SECTIONS: [(&str, &str); 3] = [("left", "Left"), ("center", "Center"), ("right", "Right")];

/// The click and scroll actions of a widget: key and label.
const GESTURES: [(&str, &str); 5] = [
    ("on_click", "Left click"),
    ("on_right_click", "Right click"),
    ("on_middle_click", "Middle click"),
    ("on_scroll_up", "Scroll up"),
    ("on_scroll_down", "Scroll down"),
];

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(
        ui,
        s::PAGE_BAR,
        Some("The built-in status bar (tessera-bar). See docs/bar.md for the widget formats."),
    );
    let bar = KeyPath::parse("bar");
    generic::fields(ui, ctx, &bar, &["enabled", "position", "height"]);
    monitor_selection(ui, ctx, &bar.key("monitors"), "Which monitors show a bar.");
    widgets::section_title(
        ui,
        "Widgets",
        Some(
            "Click a widget to edit its options; its menu button moves or removes it. Built-in widget names need no definition.",
        ),
    );
    layout(ui, ctx);
    ui.add_space(theme::GAP_L);
    widget_options(ui, ctx);
    overrides(ui, ctx);
    ui.add_space(theme::GROUP_GAP);
    // Colours, fonts and sizes: folded, but open for a jump to one of them (search, problems).
    let shown = ["enabled", "position", "height", "monitors", "left", "center", "right", "widgets", "overrides"];
    let open = ctx.highlight_inside(&bar) && !shown.iter().any(|k| ctx.highlight_inside(&bar.key(*k)));
    widgets::accordion(ui, "Appearance", "bar-appearance").open(open.then_some(true)).show(ui, |ui| {
        widgets::hint(ui, "Colours, fonts and sizes of the bar.");
        generic::section(ui, ctx, &bar, &shown);
    });
}

/// Which monitors show a bar (`bar.monitors`) or an override applies to: the one monitor list
/// editor ([`monitor_list::editor`]) in a labelled row.
pub(crate) fn monitor_selection(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, help: &str) {
    widgets::grid(ui, (path, "monitors"), |ui| {
        widgets::row(ui, ctx, path, "Monitors", Some(help), |ui, ctx| {
            monitor_list::editor(ui, ctx, path, monitor_list::Form::Keywords);
        });
    });
}

/// A short summary of a monitor selection ("all monitors", "monitor 1, \"DELL\"").
fn selection_text(v: Option<&Value>) -> String {
    monitor_list::summary(monitor_list::Form::Keywords, v)
}

/// The widgets the sections offer: those of `[bar.widgets]` and the built-in kinds.
fn available_widgets(ctx: &Ctx<'_>) -> choices::Choices {
    choices::choices(Source::BarWidgets, &KeyPath::parse("bar.left[0]"), &ctx.known())
}

fn layout(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let available = available_widgets(ctx);
    ui.columns(3, |cols| {
        for (c, (key, title)) in SECTIONS.iter().enumerate() {
            let ui = &mut cols[c];
            let path = KeyPath::parse("bar").key(*key);
            ui.horizontal(|ui| {
                ui.strong(*title);
                widgets::status(ui, ctx, &path);
            });
            let items: Vec<String> =
                ctx.doc.own_items(&path).iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
            let len = items.len();
            ui.add_enabled_ui(!ctx.locked(&path), |ui| {
                for (i, name) in items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let selected = ctx.state.bar_widget.as_deref() == Some(name.as_str());
                        let mut text = RichText::new(name);
                        if ctx.doc.problems().at(&path.index(i)).next().is_some() {
                            text = text.color(widgets::error());
                        }
                        if ui.selectable_label(selected, text).clicked() {
                            ctx.state.bar_widget = Some(name.clone());
                        }
                        widgets::problem_icon(ui, ctx, &path.index(i));
                        match widgets::menu(ui, &widget_items(c, i, len)) {
                            Some(WidgetAction::Element(op)) => widgets::apply_element_op(ctx, &path, i, op),
                            Some(WidgetAction::MoveTo(to)) => move_between(ctx, i, name, key, SECTIONS[to].0),
                            None => {}
                        }
                    });
                }
                widgets::combo((&path, "add")).selected_text(s::ADD).show_ui(ui, |ui| {
                    for item in &available.items {
                        let resp = ui.selectable_label(false, &item.label);
                        let resp = match &item.hint {
                            Some(h) => resp.on_hover_text(h),
                            None => resp,
                        };
                        if resp.clicked() {
                            ctx.insert(&path, len, item.value.clone());
                        }
                    }
                });
            });
        }
    });
}

/// An action of the "⋯" menu of a widget in a section of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WidgetAction {
    Element(widgets::ElementOp),
    /// Move it to the end of another section (index into [`SECTIONS`]).
    MoveTo(usize),
}

/// The "⋯" menu of the widget `index` (of `len`) in the section `section` (index into
/// [`SECTIONS`]): move up, down and to the other sections, remove.
pub(crate) fn widget_items(section: usize, index: usize, len: usize) -> Vec<MenuItem<WidgetAction>> {
    let mut items: Vec<MenuItem<WidgetAction>> = widgets::element_items(index, len, "Remove from the bar")
        .into_iter()
        .map(|i| MenuItem {
            action: WidgetAction::Element(i.action),
            label: i.label,
            disabled: i.disabled,
            hint: i.hint,
            separator: i.separator,
        })
        .collect();
    let others = SECTIONS.iter().enumerate().filter(|(c, _)| *c != section);
    let moves: Vec<MenuItem<WidgetAction>> = others
        .enumerate()
        .map(|(n, (c, (_, title)))| {
            let item = MenuItem::new(WidgetAction::MoveTo(c), format!("Move to the {} section", title.to_lowercase()));
            if n == 0 { item.separated() } else { item }
        })
        .collect();
    // Moves within the section, moves to the others, removing.
    let remove = items.pop();
    items.extend(moves);
    items.extend(remove);
    items
}

fn move_between(ctx: &mut Ctx<'_>, index: usize, name: &str, from: &str, to: &str) {
    let bar = KeyPath::parse("bar");
    let target_len = ctx.doc.own_items(&bar.key(to)).len();
    ctx.remove(&bar.key(from), index);
    ctx.insert(&bar.key(to), target_len, Value::String(name.to_owned()));
}

/// The kind chosen for a new widget (kept with the typed name).
fn new_kind_key() -> KeyPath {
    KeyPath::parse("bar.widgets").key("#type")
}

/// The table of a new widget `name` of `kind`: the type, unless the name is the kind's.
pub(crate) fn new_widget(name: &str, kind: WidgetKind) -> Table {
    let mut t = Table::new();
    if name != kind.name() {
        t.insert("type".into(), Value::String(kind.name().to_owned()));
    }
    t
}

/// The types the "New widget" row offers (the schema's `type` values) with their documentation.
fn new_widget_kinds(ctx: &Ctx<'_>) -> Vec<(String, Option<String>)> {
    let schema = ctx.doc.schema_arc();
    let kinds = schema.node_at(&KeyPath::parse("bar.widgets.x.type"), None).map(|n| generic::enum_options(ctx, n));
    kinds.unwrap_or_default()
}

/// The text of a widget type in the "New widget" list: its name and what it shows
/// ("lyrics — the sung line of the playing song").
pub(crate) fn kind_text(kind: &str) -> String {
    match WidgetKind::from_name(kind) {
        Some(k) => format!("{kind} — {}", choices::bar_kind_summary(k)),
        None => kind.to_owned(),
    }
}

/// Whether a new widget may not be called `name`: a widget of that name is defined
/// (`[bar.widgets.<name>]`) or in a section of the bar or of a `[[bar.overrides]]` entry (a
/// built-in widget needs no table to be in the bar).
pub(crate) fn name_taken(ctx: &Ctx<'_>, name: &str) -> bool {
    if ctx.doc.effective_value(&KeyPath::parse("bar.widgets").key(name)).is_some() {
        return true;
    }
    let is_name = |v: &Value| v.as_str() == Some(name);
    let overrides = ctx.value(&KeyPath::parse("bar.overrides")).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    placed_widgets(ctx).iter().any(|n| n == name)
        || overrides.iter().any(|o| {
            SECTIONS.iter().any(|(key, _)| o.get(*key).and_then(Value::as_array).is_some_and(|a| a.iter().any(is_name)))
        })
}

/// A name for a new widget of `kind`: the kind's own name while it is not taken
/// ([`name_taken`]), else the first free one of `<kind>2`, `<kind>3`, …
pub(crate) fn free_name(ctx: &Ctx<'_>, kind: WidgetKind) -> String {
    std::iter::once(kind.name().to_owned())
        .chain((2..).map(|n| format!("{}{n}", kind.name())))
        .find(|name| !name_taken(ctx, name))
        .unwrap_or_default()
}

/// The widgets in the left, center and right sections of the bar.
fn placed_widgets(ctx: &Ctx<'_>) -> Vec<String> {
    SECTIONS
        .iter()
        .flat_map(|(key, _)| ctx.doc.own_items(&KeyPath::parse("bar").key(*key)))
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// The kind of the widget `name` (its `type`, or the built-in kind of its name).
fn kind_of(ctx: &Ctx<'_>, name: &str) -> Option<WidgetKind> {
    let table = ctx.value(&KeyPath::parse("bar.widgets").key(name)).and_then(|v| v.as_table().cloned());
    choices::bar_widget_kind(name, table.as_ref())
}

/// Defines the widget `name` of `kind` (unless it is defined already), places it at the end of
/// `section` and selects it: one undo step.
pub(crate) fn add_widget(ctx: &mut Ctx<'_>, name: &str, kind: WidgetKind, section: &str) {
    let path = KeyPath::parse("bar.widgets").key(name);
    ctx.doc.end_edit();
    let mark = ctx.doc.undo_mark();
    if ctx.doc.effective_value(&path).is_none() {
        ctx.set(&path, Value::Table(new_widget(name, kind)));
    }
    let target = KeyPath::parse("bar").key(section);
    let len = ctx.doc.own_items(&target).len();
    ctx.insert(&target, len, Value::String(name.to_owned()));
    ctx.doc.join_since(mark);
    ctx.doc.end_edit();
    ctx.state.bar_widget = Some(name.to_owned());
}

/// **Add lyrics**: places a lyrics widget in the center section: one that is defined but not in
/// the bar, else a new `[bar.widgets.lyrics]` (or `lyrics2`, … when that name is taken).
pub(crate) fn add_lyrics(ctx: &mut Ctx<'_>) {
    let placed = placed_widgets(ctx);
    let defined: Vec<String> = ctx
        .value(&KeyPath::parse("bar.widgets"))
        .and_then(|v| v.as_table().map(|t| t.keys().cloned().collect()))
        .unwrap_or_default();
    let unplaced = defined.into_iter().find(|n| !placed.contains(n) && kind_of(ctx, n) == Some(WidgetKind::Lyrics));
    let name = unplaced.unwrap_or_else(|| free_name(ctx, WidgetKind::Lyrics));
    add_widget(ctx, &name, WidgetKind::Lyrics, "center");
}

/// The quick way to the lyrics widget (new in 0.3.0, easy to miss in the list of types): shown
/// while no lyrics widget is in the bar.
fn quick_add(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let has_lyrics = placed_widgets(ctx).iter().any(|n| kind_of(ctx, n) == Some(WidgetKind::Lyrics));
    let locked = ctx.locked(&KeyPath::parse("bar.widgets")) || ctx.locked(&KeyPath::parse("bar.center"));
    if has_lyrics || locked {
        return;
    }
    ui.horizontal(|ui| {
        let hint = "Defines a lyrics widget and places it in the center section; its options appear below.";
        if ui.button(format!("{} lyrics", s::ADD)).on_hover_text(hint).clicked() {
            add_lyrics(ctx);
        }
        widgets::help_line(
            ui,
            "The sung line of the playing song, from synchronized lyrics (local .lrc files or LRCLIB).",
        );
    });
}

/// The "New widget" row: a name, the kind (e.g. a second clock `clock2` of type `clock`) and
/// **Add**, which defines the widget and places it in the right section. Choosing a kind while
/// the name is empty (or still the one suggested for the previous kind) suggests a free name.
fn new_widget_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let widgets_path = KeyPath::parse("bar.widgets");
    if ctx.locked(&widgets_path) {
        return;
    }
    let kinds = new_widget_kinds(ctx);
    ui.horizontal(|ui| {
        ui.strong("New widget:");
        let name = ctx.state.new_keys.entry(widgets_path.clone()).or_default();
        ui.add(widgets::field(name).hint_text("name, e.g. clock2").desired_width(150.0));
        let name = name.trim().to_owned();
        let chosen = ctx.state.new_keys.get(&new_kind_key()).cloned().unwrap_or_else(|| "custom".to_owned());
        ui.label("of type");
        let mut picked: Option<String> = None;
        widgets::combo("new-widget-type").selected_text(&chosen).width(150.0).show_ui(ui, |ui| {
            // The list is wider than the box: every entry says what the widget shows.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for (kind, description) in &kinds {
                let resp = ui.selectable_label(*kind == chosen, kind_text(kind));
                let resp = match description {
                    Some(d) => resp.on_hover_text(d),
                    None => resp,
                };
                if resp.clicked() {
                    picked = Some(kind.clone());
                }
            }
        });
        if let Some(picked) = picked {
            let suggested = WidgetKind::from_name(&chosen).map(|k| free_name(ctx, k));
            if let Some(kind) = WidgetKind::from_name(&picked)
                && (name.is_empty() || suggested.as_deref() == Some(name.as_str()))
            {
                ctx.state.new_keys.insert(widgets_path.clone(), free_name(ctx, kind));
            }
            ctx.state.new_keys.insert(new_kind_key(), picked);
        }
        let name = ctx.state.new_keys.get(&widgets_path).map(|n| n.trim().to_owned()).unwrap_or_default();
        let chosen = ctx.state.new_keys.get(&new_kind_key()).cloned().unwrap_or(chosen);
        let kind = WidgetKind::from_name(&chosen);
        let exists = name_taken(ctx, &name);
        let reason = if name.is_empty() {
            Some("Type a name for the widget.")
        } else if exists {
            Some("A widget of this name is defined or in the bar already.")
        } else {
            None
        };
        let button = ui.add_enabled(reason.is_none(), egui::Button::new(s::ADD));
        if button.on_disabled_hover_text(reason.unwrap_or_default()).clicked()
            && let Some(kind) = kind
        {
            add_widget(ctx, &name, kind, "right");
            ctx.state.new_keys.remove(&widgets_path);
        }
    });
    quick_add(ui, ctx);
}

/// An action of the "⋯" menu of the selected widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptionsAction {
    Remove,
}

fn widget_options(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    new_widget_row(ui, ctx);
    let Some(selected) = ctx.state.bar_widget.clone() else {
        widgets::hint(ui, "Select a widget above to edit its options.");
        return;
    };
    let wp = KeyPath::parse("bar.widgets").key(selected.clone());
    let table = ctx.value(&wp).and_then(|v| v.as_table().cloned());
    let kind = choices::bar_widget_kind(&selected, table.as_ref());
    let kind_text = match (kind, table.as_ref().and_then(|t| t.get("type"))) {
        (Some(k), Some(_)) => k.name().to_owned(),
        (Some(k), None) => format!("{} (built-in)", k.name()),
        (None, _) => "unknown".to_owned(),
    };
    ui.add_space(theme::GROUP_GAP);
    ui.horizontal(|ui| {
        let resp = ui.label(RichText::new(format!("Widget \"{selected}\"")).strong().size(widgets::SECTION_SIZE));
        ctx.take_highlight(&wp, &resp);
        let set = ctx.doc.user_value(&wp).is_some();
        let reason = (!set).then_some("The widget has no options in tessera.toml.");
        let items = [MenuItem::new(OptionsAction::Remove, format!("Remove the options of \"{selected}\""))
            .hint("Use the widget's defaults again (it stays in the bar)")
            .disabled_if(reason.or(ctx.locked(&wp).then_some(s::LOCKED_HINT)))];
        if widgets::menu(ui, &items) == Some(OptionsAction::Remove) {
            ctx.reset(&wp);
        }
    });
    widgets::hint(
        ui,
        &format!(
            "Type: {kind_text}. Only the options of this type are shown; empty options use the widget's defaults."
        ),
    );
    let mut skip: Vec<&str> = GESTURES.iter().map(|(k, _)| *k).collect();
    if kind == Some(WidgetKind::Lyrics) {
        lyrics_options(ui, ctx, &wp);
        skip.extend(LYRICS_KEYS);
    }
    generic::section(ui, ctx, &wp, &skip);
    ui.add_space(theme::GAP_M);
    ui.label(RichText::new("Mouse actions").strong());
    widgets::grid(ui, (&wp, "actions"), |ui| {
        for (key, label) in GESTURES {
            let p = wp.key(key);
            let description = ctx.doc.schema_arc().node_at(&p, None).and_then(|n| n.description().map(str::to_owned));
            widgets::row(ui, ctx, &p, label, description.as_deref(), |ui, ctx| action_editor(ui, ctx, &p, kind));
        }
    });
}

/// The options of a lyrics widget, edited by [`lyrics_options`].
const LYRICS_KEYS: [&str; 5] = ["offset_ms", "online", "lyrics_dir", "reveal", "fallback"];

/// The options of a lyrics widget (`offset_ms`, `online`, `lyrics_dir`, `reveal`, `fallback`)
/// in a group of their own, with what the widget shows when.
fn lyrics_options(ui: &mut Ui, ctx: &mut Ctx<'_>, wp: &KeyPath) {
    ui.add_space(theme::GAP_M);
    ui.label(RichText::new("Lyrics").strong());
    widgets::hint(
        ui,
        "Shows the current line while a song with synchronized lyrics plays, word by word as it is sung; \
         for other songs artist and title (see Without lyrics). Hidden while nothing plays.",
    );
    let text = |ctx: &Ctx<'_>, key: &str| ctx.value(&wp.key(key)).and_then(|v| v.as_str().map(str::to_owned));
    widgets::grid(ui, (wp, "lyrics"), |ui| {
        let p = wp.key("offset_ms");
        let (lo, hi) = tessera_config::bar::LYRICS_OFFSET_RANGE;
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Offset",
            Some("Positive: the words come later; negative: earlier."),
            Some("For players whose reported position is ahead of or behind what you hear (−10000 to 10000 ms)."),
            |ui, ctx| {
                let current = ctx.value(&p).and_then(|v| v.as_integer()).unwrap_or(0);
                let mut v = current;
                let slider = egui::Slider::new(&mut v, i64::from(lo)..=i64::from(hi))
                    .clamping(egui::SliderClamping::Edits)
                    .suffix(" ms");
                let resp = widgets::add_value(ui, widgets::is_unset(ctx, &p), slider);
                if resp.changed() && v != current {
                    ctx.set(&p, Value::Integer(v));
                }
                if resp.drag_stopped() || resp.lost_focus() {
                    ctx.doc.end_edit();
                }
            },
        );
        let p = wp.key("online");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Look up online (LRCLIB)",
            Some("Sends the title, artist, album and length of the playing track to lrclib.net."),
            Some("Asked only when no local file and no cached copy has the lyrics; off: nothing is sent."),
            |ui, ctx| {
                let on = ctx.value(&p).and_then(|v| v.as_bool()).unwrap_or(true);
                widgets::edit_bool(ui, ctx, &p, on);
            },
        );
        let p = wp.key("lyrics_dir");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Lyrics folder",
            Some("Your own .lrc files (Artist - Title.lrc or Title.lrc); they win over LRCLIB."),
            Some("An absolute path; subfolders are not searched."),
            |ui, ctx| {
                let current = text(ctx, "lyrics_dir").unwrap_or_default();
                widgets::edit_string(ui, ctx, &p, &current, "e.g. D:\\Music\\Lyrics");
            },
        );
        let p = wp.key("reveal");
        widgets::row(ui, ctx, &p, "Reveal", Some("How a line appears."), |ui, ctx| {
            let current = text(ctx, "reveal").unwrap_or_else(|| "word".to_owned());
            widgets::edit_choice(
                ui,
                ctx,
                &p,
                &current,
                &[("word", "word by word as it is sung"), ("line", "each line whole")],
            );
        });
        let p = wp.key("fallback");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Without lyrics",
            Some("While a song has no synchronized lyrics, they are looked up or cannot be fetched."),
            None,
            |ui, ctx| {
                let current = text(ctx, "fallback").unwrap_or_else(|| "title".to_owned());
                widgets::edit_choice(
                    ui,
                    ctx,
                    &p,
                    &current,
                    &[("title", "artist and title, muted"), ("hide", "nothing (hidden)")],
                );
            },
        );
    });
}

/// What an `on_*` option holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActionForm {
    /// Not set: the widget's built-in behaviour.
    BuiltIn,
    /// `[]`: the button does nothing.
    Nothing,
    /// One built-in bar action.
    Bar(BarAction),
    /// Tessera commands.
    Commands,
    /// A list that mixes bar actions and commands (edited as TOML).
    Mixed,
}

/// The form of the value of an `on_*` option.
pub(crate) fn action_form(v: Option<&Value>) -> ActionForm {
    let command = |v: &Value| v.as_str().is_some_and(|s| BarAction::from_name(s).is_none());
    match v {
        None => ActionForm::BuiltIn,
        Some(Value::Array(a)) if a.is_empty() => ActionForm::Nothing,
        Some(Value::String(s)) => BarAction::from_name(s).map_or(ActionForm::Commands, ActionForm::Bar),
        Some(Value::Array(a)) if a.iter().all(command) => ActionForm::Commands,
        Some(_) => ActionForm::Mixed,
    }
}

/// The editor of an `on_*` option of a widget of `kind`: the built-in behaviour, nothing, one of
/// the bar actions that do something on this kind, or commands (with the command check and the
/// command list).
pub(crate) fn action_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, kind: Option<WidgetKind>) {
    let current = ctx.value(path);
    let typing = ctx.state.custom_values.contains(path);
    let form = action_form(current.as_ref());
    let shown_form = if typing && form != ActionForm::Commands { ActionForm::Commands } else { form };
    let shown = match shown_form {
        ActionForm::BuiltIn => s::DEFAULT_SUFFIX.to_owned(),
        ActionForm::Nothing => "nothing".to_owned(),
        ActionForm::Bar(a) => a.name().to_owned(),
        ActionForm::Commands => "Commands…".to_owned(),
        ActionForm::Mixed => "Actions and commands".to_owned(),
    };
    let mut chosen: Option<ActionForm> = None;
    let shown = widgets::value_text(shown, shown_form == ActionForm::BuiltIn);
    widgets::combo((path, "action")).selected_text(shown).width(170.0).show_ui(ui, |ui| {
        let entries = [
            (ActionForm::BuiltIn, s::DEFAULT_SUFFIX, "The widget's built-in behaviour (docs/bar.md, Mouse actions)"),
            (ActionForm::Nothing, "nothing", "The button does nothing"),
        ];
        for (f, label, hint) in entries {
            let label = widgets::value_text(label, f == ActionForm::BuiltIn);
            if ui.selectable_label(shown_form == f, label).on_hover_text(hint).clicked() {
                chosen = Some(f);
            }
        }
        ui.separator();
        for a in
            BarAction::ALL.into_iter().filter(|a| kind.is_none_or(|k| a.applies_to(k)) || form == ActionForm::Bar(*a))
        {
            let f = ActionForm::Bar(a);
            if ui.selectable_label(shown_form == f, a.name()).on_hover_text(a.description()).clicked() {
                chosen = Some(f);
            }
        }
        ui.separator();
        let hint = "Run Tessera commands, e.g. cycle-layout next or exec calc.exe";
        if ui.selectable_label(shown_form == ActionForm::Commands, "Commands…").on_hover_text(hint).clicked() {
            chosen = Some(ActionForm::Commands);
        }
    });
    match chosen {
        Some(ActionForm::Commands) => {
            if form != ActionForm::Commands {
                ctx.state.custom_values.insert(path.clone());
            }
        }
        Some(f) => {
            ctx.state.custom_values.remove(path);
            match f {
                ActionForm::BuiltIn if current.is_some() => ctx.reset(path),
                ActionForm::Nothing if f != form => ctx.set(path, Value::Array(Vec::new())),
                ActionForm::Bar(a) if f != form => ctx.set(path, Value::String(a.name().to_owned())),
                _ => {}
            }
        }
        None => {}
    }
    match shown_form {
        ActionForm::Commands if form == ActionForm::Commands => {
            ctx.state.custom_values.remove(path);
            generic::actions_editor(ui, ctx, path, current.as_ref(), true);
        }
        ActionForm::Commands => widgets::edit_command(ui, ctx, path, "", 240.0),
        ActionForm::Mixed => widgets::edit_inline_toml(ui, ctx, path, current.as_ref()),
        _ => {}
    }
}

/// The settings of the bar on some monitors (`[[bar.overrides]]`): which monitors, and the
/// options that differ there.
fn overrides(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = KeyPath::parse("bar.overrides");
    widgets::section_title_at(
        ui,
        Some((ctx, &path)),
        "Per monitor",
        Some(
            "Other settings of the bar on some monitors: position, height, margin, padding or own widgets. \
             When several entries select a monitor, later entries win.",
        ),
    );
    let own = ctx.doc.own_items(&path);
    let len = own.len();
    let locked = ctx.locked(&path);
    if own.is_empty() {
        widgets::hint(ui, "Every monitor shows the bar as set above.");
    }
    for (i, o) in own.iter().enumerate() {
        let p = path.index(i);
        let mut title = RichText::new(format!("{}. On {}", i + 1, selection_text(o.get("monitors"))));
        title = widgets::marked(title, ctx.doc.worst_under(&p));
        let op = generic::collapsing_with_menu(
            ui,
            ctx,
            &p,
            title,
            len <= 2,
            |ui, _| {
                let items = widgets::element_items(i, len, "Remove these settings");
                ui.add_enabled_ui(!locked, |ui| widgets::menu(ui, &items)).inner
            },
            |ui, ctx| {
                ui.add_enabled_ui(!locked, |ui| {
                    monitor_selection(ui, ctx, &p.key("monitors"), "The monitors these settings apply to.");
                    generic::section(ui, ctx, &p, &["monitors"]);
                });
            },
        );
        if let Some(op) = op {
            widgets::apply_element_op(ctx, &path, i, op);
        }
    }
    ui.add_enabled_ui(!locked, |ui| {
        if ui.button(format!("{} settings for some monitors", s::ADD)).clicked() {
            let mut t = Table::new();
            t.insert("monitors".into(), Value::String("primary".into()));
            ctx.insert(&path, len, Value::Table(t));
        }
    });
    widgets::appended_note(ui, ctx, &path, |v| selection_text(v.get("monitors")));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tessera_core::Rect;
    use tessera_core::snapshot::MonitorSnapshot;

    use super::*;
    use crate::document::Document;
    use crate::ui::test_support::{click, doc, drawn_texts, render, show, shows};
    use crate::ui::widgets::{Live, UiState};

    fn live_with_monitors(n: usize) -> Live {
        let monitor = |index: usize| MonitorSnapshot {
            index,
            id: format!("DISPLAY#{index}"),
            name: format!("Model {index}"),
            alias: None,
            rect: Rect::new(0, 0, 1920, 1080),
            work_area: Rect::new(0, 0, 1920, 1040),
            dpi: 96,
            focused_workspace: 0,
            workspaces: Vec::new(),
        };
        let snapshot = tessera_core::StateSnapshot { monitors: (0..n).map(monitor).collect(), ..Default::default() };
        Live { snapshot: Some(snapshot), ..Live::default() }
    }

    fn s(text: &str) -> Value {
        Value::String(text.into())
    }

    /// B1: a list with names, `"primary"` and indices of monitors that are not connected is shown
    /// as it is, with and without Tessera (the editor is `monitor_list`, tested there).
    #[test]
    fn a_monitor_list_is_kept_as_it_is() {
        let text = "[bar]\nmonitors = [0, \"primary\", \"left\", 7]\n[[monitors]]\nname = \"left\"\n\
                    [[bar.overrides]]\nmonitors = [\"DELL\"]\nheight = 24\n[[bar.overrides]]\n";
        let mut d = doc(text);
        for live in [Live::default(), live_with_monitors(2)] {
            let mut state = UiState::default();
            state.custom_values.insert(KeyPath::parse("bar.monitors.#add"));
            show(&mut d, &mut state, &live, page);
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        let kept = d.user_value(&KeyPath::parse("bar.monitors")).cloned();
        assert_eq!(kept, Some(Value::Array(vec![Value::Integer(0), s("primary"), s("left"), Value::Integer(7)])));
        assert_eq!(
            selection_text(Some(&Value::Array(vec![Value::Integer(1), s("primary")]))),
            "monitor 1, the primary monitor"
        );
        assert_eq!(selection_text(None), "all monitors");
    }

    /// B3: the `on_*` options: built-in behaviour, nothing, a bar action, commands, or both.
    #[test]
    fn widget_actions_by_form() {
        assert_eq!(action_form(None), ActionForm::BuiltIn);
        assert_eq!(action_form(Some(&Value::Array(Vec::new()))), ActionForm::Nothing);
        assert_eq!(action_form(Some(&s("popup"))), ActionForm::Bar(BarAction::Popup));
        assert_eq!(action_form(Some(&s("exec calc.exe"))), ActionForm::Commands);
        assert_eq!(action_form(Some(&Value::Array(vec![s("retile"), s("close")]))), ActionForm::Commands);
        assert_eq!(action_form(Some(&Value::Array(vec![s("toggle-alt"), s("retile")]))), ActionForm::Mixed);
        let mut d = doc(
            "[bar.widgets.clock]\non_click = \"popup\"\non_right_click = []\non_middle_click = \"exec calc.exe\"\n\
             on_scroll_up = [\"toggle-alt\", \"retile\"]\n",
        );
        let mut state = UiState { bar_widget: Some("clock".into()), ..UiState::default() };
        state.custom_values.insert(KeyPath::parse("bar.widgets.clock.on_scroll_down"));
        show(&mut d, &mut state, &Live::default(), page);
        assert!(!d.is_dirty(), "rendering changes nothing");
    }

    /// B2, B4: a widget shows the options of its type; a new widget gets the chosen type.
    #[test]
    fn widget_options_follow_the_type() {
        let mut d = doc(
            "[bar.widgets.data]\ntype = \"disk\"\npath = \"D:\\\\\"\nmenu = [\"lock\"]\n[bar]\nright = [\"data\"]\n",
        );
        let mut state = UiState::default();
        let live = Live { drives: Some(vec!["C:\\".into(), "D:\\".into()]), ..Live::default() };
        let keys = |d: &mut Document, name: &str| {
            let mut state = UiState::default();
            let ctx = Ctx { doc: d, state: &mut state, live: &live };
            generic::section_keys(&ctx, &KeyPath::parse("bar.widgets").key(name), &[])
        };
        let disk = keys(&mut d, "data");
        assert!(disk.iter().any(|k| k == "path") && disk.iter().any(|k| k == "warning"), "{disk:?}");
        assert!(!disk.iter().any(|k| k == "menu" || k == "command" || k == "week_start"), "{disk:?}");
        let clock = keys(&mut d, "clock");
        assert!(clock.iter().any(|k| k == "week_numbers") && !clock.iter().any(|k| k == "interval_ms"), "{clock:?}");
        assert!(clock.len() < 30, "far fewer than the {} options of every widget", 43);
        for name in ["data", "clock", "mystery"] {
            state.bar_widget = Some(name.into());
            show(&mut d, &mut state, &live, page);
        }
        assert!(!d.is_dirty(), "rendering changes nothing; menu stays until removed");
        assert_eq!(new_widget("clock2", WidgetKind::Clock).get("type").and_then(Value::as_str), Some("clock"));
        assert!(new_widget("clock", WidgetKind::Clock).is_empty(), "a built-in name needs no type");
    }

    /// A frame of the bar page with `events`: the drawn texts with their rectangles.
    fn page_frame(
        c: &egui::Context,
        events: Vec<egui::Event>,
        d: &mut Document,
        state: &mut UiState,
    ) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 4000.0))),
            events,
            ..egui::RawInput::default()
        };
        let live = Live::default();
        let out = c.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                page(ui, &mut ctx);
            });
        });
        drawn_texts(&out).into_iter().map(|(t, _, r)| (t, r)).collect()
    }

    /// The lyrics widget is offered with what it shows: in the types of the "New widget" row and
    /// in the widgets each section can add.
    #[test]
    fn lyrics_are_listed_with_what_they_show() {
        let mut d = doc("");
        let mut state = UiState::default();
        let live = Live::default();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let kinds = new_widget_kinds(&ctx);
        assert!(kinds.iter().any(|(k, _)| k == "lyrics"), "{kinds:?}");
        assert!(kinds.iter().all(|(k, _)| kind_text(k).len() > k.len() + 3), "every type says what it shows");
        assert_eq!(kind_text("lyrics"), "lyrics — the sung line of the playing song");
        let available = available_widgets(&ctx);
        let lyrics = available.items.iter().find(|c| c.label == "lyrics").unwrap();
        assert!(lyrics.hint.as_deref().is_some_and(|h| h.contains("the sung line")), "{:?}", lyrics.hint);
        // Choosing a type suggests its name, or the next free one.
        assert_eq!(free_name(&ctx, WidgetKind::Lyrics), "lyrics");
        let mut taken = doc("[bar.widgets.lyrics]\ntype = \"clock\"\n[bar.widgets.lyrics2]\n");
        let ctx = Ctx { doc: &mut taken, state: &mut state, live: &live };
        assert_eq!(free_name(&ctx, WidgetKind::Lyrics), "lyrics3");
    }

    /// **Add lyrics** defines `[bar.widgets.lyrics]` and places it in the center section, then
    /// shows its options; with a lyrics widget in the bar it is not offered.
    #[test]
    fn lyrics_are_one_click_away() {
        let mut d = doc("[bar]\ncenter = [\"title\"]\nright = [\"clock\"]\n");
        let mut state = UiState::default();
        let c = egui::Context::default();
        theme::install(&c);
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = page_frame(&c, Vec::new(), &mut d, &mut state);
        }
        let add = format!("{} lyrics", s::ADD);
        let at = texts.iter().find(|(t, _)| *t == add).map(|(_, r)| r.center()).unwrap();
        for events in click(at) {
            page_frame(&c, events, &mut d, &mut state);
        }
        let center = d.user_value(&KeyPath::parse("bar.center")).cloned();
        assert_eq!(center, Some(Value::Array(vec![s("title"), s("lyrics")])));
        assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_some_and(Value::is_table));
        assert_eq!(state.bar_widget.as_deref(), Some("lyrics"));
        let texts: Vec<String> = page_frame(&c, Vec::new(), &mut d, &mut state).into_iter().map(|(t, _)| t).collect();
        assert!(!shows(&texts, &add), "offered only while no lyrics widget is in the bar");
        assert!(shows(&texts, "Look up online (LRCLIB)"), "{texts:?}");

        // A lyrics widget that is defined but not in the bar is placed; a taken name is avoided.
        let live = Live::default();
        let mut d = doc("[bar]\ncenter = []\n[bar.widgets.words]\ntype = \"lyrics\"\n");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        add_lyrics(&mut ctx);
        assert_eq!(ctx.doc.user_value(&KeyPath::parse("bar.center")).cloned(), Some(Value::Array(vec![s("words")])));
        let mut d = doc("[bar.widgets.lyrics]\ntype = \"clock\"\n[bar]\ncenter = [\"lyrics\"]\n");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        add_lyrics(&mut ctx);
        let kind = ctx.doc.user_value(&KeyPath::parse("bar.widgets.lyrics2.type")).cloned();
        assert_eq!(kind, Some(s("lyrics")));
        let center = ctx.doc.user_value(&KeyPath::parse("bar.center")).cloned();
        assert_eq!(center, Some(Value::Array(vec![s("lyrics"), s("lyrics2")])));
    }

    /// The options of a lyrics widget have a group of their own with readable choices; the
    /// generic rows of these keys are not shown as well, and showing them changes nothing.
    #[test]
    fn lyrics_options_read_well() {
        let mut d = doc("[bar.widgets.lyrics]\nfallback = \"hide\"\n[bar]\ncenter = [\"lyrics\"]\n");
        let mut state = UiState { bar_widget: Some("lyrics".into()), ..UiState::default() };
        let texts = render(&mut d, &mut state, &Live::default(), page);
        for shown in [
            "Offset",
            "Look up online (LRCLIB)",
            "Sends the title, artist, album and length of the playing track to lrclib.net.",
            "Lyrics folder",
            "Reveal",
            "word by word as it is sung",
            "Without lyrics",
            "nothing (hidden)",
        ] {
            assert!(shows(&texts, shown), "{shown}: {texts:?}");
        }
        for generic in ["Offset ms", "Lyrics dir", "Fallback"] {
            assert!(!shows(&texts, generic), "{generic} is not shown twice");
        }
        assert!(!shows(&texts, &format!("{} lyrics", s::ADD)));
        assert!(!d.is_dirty(), "rendering changes nothing");
        let mut d = doc("[bar.widgets.lyrics]\n");
        let texts = render(&mut d, &mut state, &Live::default(), page);
        assert!(shows(&texts, "artist and title, muted"), "the default fallback: {texts:?}");
    }

    /// P6v14-N1: a built-in widget in the bar takes its name although it has no table: in the
    /// default sections `clock` is in the center, so a new clock is `clock2`, and **Add** refuses
    /// a name that is in a section of the bar or of an override.
    #[test]
    fn placed_builtins_take_their_name() {
        let live = Live::default();
        let mut state = UiState::default();
        let mut d = doc("");
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert_eq!(free_name(&ctx, WidgetKind::Clock), "clock2", "`clock` is in the center section already");
        assert!(name_taken(&ctx, "clock") && !name_taken(&ctx, "uptime"));
        let mut d = doc("[[bar.overrides]]\nmonitors = \"primary\"\nright = [\"uptime\"]\n");
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(name_taken(&ctx, "uptime"), "in the right section of an override");
        assert_eq!(free_name(&ctx, WidgetKind::Uptime), "uptime2");
    }

    /// P6v14-N2: **Add lyrics** (and **Add** of the "New widget" row, the same code) is one undo
    /// step: one undo removes the table and the placement.
    #[test]
    fn adding_a_widget_is_one_undo_step() {
        let live = Live::default();
        let mut state = UiState::default();
        let mut d = doc("[bar]\ncenter = [\"title\"]\n");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        add_lyrics(&mut ctx);
        assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_some());
        assert!(d.undo());
        assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_none());
        assert_eq!(d.user_value(&KeyPath::parse("bar.center")).cloned(), Some(Value::Array(vec![s("title")])));
        assert!(!d.is_dirty() && !d.undo());

        // With the default sections the default center widget stays and the lyrics follow it.
        let mut d = doc("");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        add_lyrics(&mut ctx);
        assert_eq!(
            d.user_value(&KeyPath::parse("bar.center")).cloned(),
            Some(Value::Array(vec![s("clock"), s("lyrics")]))
        );

        // An unplaced lyrics widget keeps its name and options; placing it alone is one step.
        let mut d = doc("[bar]\ncenter = []\n[bar.widgets.words]\ntype = \"lyrics\"\noffset_ms = 300\n");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        add_lyrics(&mut ctx);
        assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_none());
        assert_eq!(d.user_value(&KeyPath::parse("bar.widgets.words.offset_ms")).cloned(), Some(Value::Integer(300)));
        assert!(d.undo() && !d.is_dirty());
    }

    /// Picking a type in the "New widget" row suggests a free name while the name is empty or
    /// still the suggestion; a typed name stays.
    #[test]
    fn picking_a_type_suggests_a_name() {
        let mut d = doc("");
        let mut state = UiState::default();
        let c = egui::Context::default();
        theme::install(&c);
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = page_frame(&c, Vec::new(), &mut d, &mut state);
        }
        let mut pick = |texts: &mut Vec<(String, egui::Rect)>, entry: &str, state: &mut UiState| {
            // The type box is the one right of "of type".
            let label = texts.iter().find(|(t, _)| t == "of type").map(|(_, r)| *r).unwrap();
            let current = state.new_keys.get(&new_kind_key()).cloned().unwrap_or_else(|| "custom".into());
            let combo = texts
                .iter()
                .find(|(t, r)| {
                    *t == current && r.left() > label.right() && (r.center().y - label.center().y).abs() < 8.0
                })
                .map(|(_, r)| r.center())
                .unwrap();
            for events in click(combo) {
                page_frame(&c, events, &mut d, state);
            }
            let open = page_frame(&c, Vec::new(), &mut d, state);
            let item = open
                .iter()
                .find(|(t, _)| t == entry)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{entry}: {open:?}"));
            for events in click(item) {
                page_frame(&c, events, &mut d, state);
            }
            *texts = page_frame(&c, Vec::new(), &mut d, state);
        };
        let name = |state: &UiState| state.new_keys.get(&KeyPath::parse("bar.widgets")).cloned();
        pick(&mut texts, "clock — time and date", &mut state);
        assert_eq!(name(&state).as_deref(), Some("clock2"), "`clock` is in the center already");
        assert_eq!(state.new_keys.get(&new_kind_key()).map(String::as_str), Some("clock"));
        pick(&mut texts, "layout — the layout of the focused workspace", &mut state);
        assert_eq!(name(&state).as_deref(), Some("layout2"), "the suggestion follows the type");
        state.new_keys.insert(KeyPath::parse("bar.widgets"), "words".into());
        pick(&mut texts, "clock — time and date", &mut state);
        assert_eq!(name(&state).as_deref(), Some("words"), "a typed name stays");
        assert!(!d.is_dirty(), "picking changes nothing");
    }
}

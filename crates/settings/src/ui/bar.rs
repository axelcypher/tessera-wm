//! The status bar (Look › Bar): where it shows as the page's quick choice (off, at the top, at
//! the bottom), and tiles that open the subpages: the monitors that show it, the widgets in the
//! left, center and right sections with the options of each widget, its size and behaviour, its
//! appearance and the settings of the bar on some monitors.

use eframe::egui::{self, RichText, Ui};
use tessera_config::bar::{BarAction, WidgetKind};
use toml::{Table, Value};

use crate::choices::{self, Source};
use crate::keypath::KeyPath;
use crate::strings as s;

use super::icons::{self, Symbol};
use super::kit::{self, Icon, Part};
use super::pages::{Page, Sub, SubDef, short};
use super::theme;
use super::widgets::{self, Ctx, MenuItem};
use super::{generic, monitor_list};

/// The description in the header of the page.
const DESCRIPTION: &str = "The status bar at the edge of the monitors: where it shows, its widgets and its look.";

/// The keys of `[bar]` on the subpage "Size and behaviour".
const SIZE_KEYS: [&str; 5] = ["height", "margin", "padding", "reserve_space", "hide_on_fullscreen"];

/// The sections of the subpage "Appearance": title and keys of `[bar]`.
const APPEARANCE_GROUPS: [(&str, &[&str]); 4] = [
    ("Colours", &["background", "foreground", "accent", "muted", "warning_color", "critical_color", "backdrop"]),
    ("Fonts", &["font_family", "font_size", "icon_font_family"]),
    ("Edge", &["border_width", "border_color", "corner_radius"]),
    (
        "Widgets",
        &["widget_background", "widget_hover_background", "widget_corner_radius", "widget_padding", "widget_spacing"],
    ),
];

/// The keys of `[bar]` the page itself edits (its quick choice).
const MAIN_KEYS: [&str; 2] = ["enabled", "position"];

/// The subpages of the Bar page. Keys of `[bar]` no subpage lists (newer settings) are on
/// "Appearance" too (see [`locate`]).
pub(crate) const SUBPAGES: &[SubDef] = &[
    SubDef { id: "monitors", title: "Monitors", keys: &["bar.monitors"] },
    SubDef { id: "widgets", title: "Widgets", keys: &["bar.left", "bar.center", "bar.right", "bar.widgets"] },
    SubDef {
        id: "size",
        title: "Size and behaviour",
        keys: &["bar.height", "bar.margin", "bar.padding", "bar.reserve_space", "bar.hide_on_fullscreen"],
    },
    SubDef {
        id: "appearance",
        title: "Appearance",
        keys: &[
            "bar.background",
            "bar.foreground",
            "bar.accent",
            "bar.muted",
            "bar.warning_color",
            "bar.critical_color",
            "bar.backdrop",
            "bar.font_family",
            "bar.font_size",
            "bar.icon_font_family",
            "bar.border_width",
            "bar.border_color",
            "bar.corner_radius",
            "bar.widget_background",
            "bar.widget_hover_background",
            "bar.widget_corner_radius",
            "bar.widget_padding",
            "bar.widget_spacing",
        ],
    },
    SubDef { id: "overrides", title: "Per monitor", keys: &["bar.overrides"] },
];

/// The subpage of the Bar page that shows `path` when no subpage lists it: a key of `[bar]` that
/// is newer than this page is on "Appearance" (its last section shows every key no other place
/// shows); `enabled` and `position` are on the page itself.
pub(crate) fn locate(path: &KeyPath, doc: &crate::document::Document) -> Option<Sub> {
    let _ = doc;
    let keys = path.without_indices();
    if keys.first().copied() != Some("bar") {
        return None;
    }
    let key = keys.get(1).copied()?;
    if MAIN_KEYS.contains(&key) || super::pages::locate_in(SUBPAGES, path).is_some() {
        return None;
    }
    Some(Sub::of("appearance"))
}

/// The title of a subpage of the Bar page that shows a list element (`None`: the title of its
/// [`SubDef`]).
pub(crate) fn sub_title(sub: &Sub, doc: &crate::document::Document) -> Option<String> {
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

/// Where the bar shows: the quick choice of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placement {
    Off,
    Top,
    Bottom,
}

/// The options of the quick choice.
const PLACEMENTS: [(Placement, &str, &str); 3] = [
    (Placement::Off, "Off", "No bar. Tessera does not start it."),
    (Placement::Top, "Top", "A bar at the top edge of the monitors."),
    (Placement::Bottom, "Bottom", "A bar at the bottom edge of the monitors."),
];

/// Where the bar shows by `[bar] enabled` and `position` (their defaults when the file does not
/// set them); `None` for a position the quick choice does not offer.
pub(crate) fn placement(ctx: &Ctx<'_>) -> Option<Placement> {
    let bar = KeyPath::parse("bar");
    if !ctx.value(&bar.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(true) {
        return Some(Placement::Off);
    }
    match ctx.value(&bar.key("position")).as_ref().and_then(Value::as_str) {
        None | Some("top") => Some(Placement::Top),
        Some("bottom") => Some(Placement::Bottom),
        Some(_) => None,
    }
}

/// Stores the quick choice: off turns the bar off (its position stays); top and bottom turn it
/// on and set the position. Only what changes is written, as one undo step.
pub(crate) fn set_placement(ctx: &mut Ctx<'_>, to: Placement) {
    let bar = KeyPath::parse("bar");
    let enabled = ctx.value(&bar.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(true);
    ctx.doc.end_edit();
    let mark = ctx.doc.undo_mark();
    match to {
        Placement::Off => {
            if enabled {
                ctx.set(&bar.key("enabled"), Value::Boolean(false));
            }
        }
        Placement::Top | Placement::Bottom => {
            if !enabled {
                ctx.set(&bar.key("enabled"), Value::Boolean(true));
            }
            let name = if to == Placement::Top { "top" } else { "bottom" };
            let position = ctx.value(&bar.key("position"));
            if position.as_ref().and_then(Value::as_str).unwrap_or("top") != name {
                ctx.set(&bar.key("position"), Value::String(name.to_owned()));
            }
        }
    }
    ctx.doc.join_since(mark);
    ctx.doc.end_edit();
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if let Some(sub) = ctx.state.sub.clone() {
        subpage(ui, ctx, &sub);
        return;
    }
    kit::page_header(ui, ctx, Page::Bar, DESCRIPTION);
    let bar = KeyPath::parse("bar");
    let choices: Vec<kit::Choice<'_, Placement>> = PLACEMENTS
        .iter()
        .map(|(value, title, description)| kit::Choice { value: *value, title, description })
        .collect();
    let current = placement(ctx);
    let locked = MAIN_KEYS.iter().any(|k| ctx.locked(&bar.key(*k)));
    let paths: Vec<KeyPath> = MAIN_KEYS.iter().map(|k| bar.key(*k)).collect();
    let picked =
        ui.add_enabled_ui(!locked, |ui| kit::quick_choice_at(ui, ctx, &paths, &choices, current.as_ref())).inner;
    if let Some(to) = picked {
        set_placement(ctx, to);
    }
    defaults_line(ui, ctx, &bar);
    kit::tiles(ui, |ui| {
        let monitors = [Part::of(ctx, &bar.key("monitors"), |v| selection_text(Some(v)), "all monitors")];
        kit::open_tile(ui, ctx, Page::Bar, Sub::of("monitors"), Icon::Monitor, "Monitors", &monitors);
        let count = |side: &'static str| move |v: &Value| format!("{} {side}", v.as_array().map_or(0, Vec::len));
        let sections = [
            Part::of(ctx, &bar.key("left"), count("left"), "left not set"),
            Part::of(ctx, &bar.key("center"), count("center"), "center not set"),
            Part::of(ctx, &bar.key("right"), count("right"), "right not set"),
        ];
        kit::open_tile(ui, ctx, Page::Bar, Sub::of("widgets"), Icon::Widget, "Widgets", &sections);
        let size = [
            Part::of(ctx, &bar.key("height"), |v| format!("{} px high", short(v)), "height not set"),
            Part::of(
                ctx,
                &bar.key("reserve_space"),
                |v| if v.as_bool() == Some(false) { "windows may cover it" } else { "keeps its space free" }.to_owned(),
                "",
            ),
            Part::of(
                ctx,
                &bar.key("hide_on_fullscreen"),
                |v| {
                    if v.as_bool() == Some(false) { "stays over fullscreen apps" } else { "hides for fullscreen apps" }
                        .to_owned()
                },
                "",
            ),
        ];
        kit::open_tile(ui, ctx, Page::Bar, Sub::of("size"), Icon::Bar, "Size and behaviour", &size);
        let look = [
            Part::of(ctx, &bar.key("font_family"), short, "font not set"),
            Part::of(ctx, &bar.key("font_size"), |v| format!("{} px", short(v)), ""),
            Part::of(ctx, &bar.key("backdrop"), |v| format!("backdrop {}", short(v)), ""),
        ];
        kit::open_tile(ui, ctx, Page::Bar, Sub::of("appearance"), Icon::Palette, "Appearance", &look);
        let entries = ctx.doc.own_items(&bar.key("overrides")).len();
        let overrides = match entries {
            0 => Part::unset("the same on every monitor"),
            1 => Part::set("other settings on 1 group of monitors"),
            n => Part::set(format!("other settings on {n} groups of monitors")),
        };
        kit::open_tile(ui, ctx, Page::Bar, Sub::of("overrides"), Icon::Layout, "Per monitor", &[overrides]);
    });
}

/// Below the quick choice: the defaults it shows while the file does not set `enabled` or
/// `position` (grey italics), so that an unset choice differs from a set one.
fn defaults_line(ui: &mut Ui, ctx: &Ctx<'_>, bar: &KeyPath) {
    let text = |key: &str, v: &Value| match key {
        "enabled" => format!("the bar is {}", short(v)),
        _ => format!("at the {}", short(v)),
    };
    let unset: Vec<String> = MAIN_KEYS
        .iter()
        .filter(|k| widgets::is_unset(ctx, &bar.key(**k)))
        .filter_map(|k| ctx.value(&bar.key(*k)).map(|v| text(k, &v)))
        .collect();
    if !unset.is_empty() {
        ui.label(widgets::unset_text(format!("Not set in the file: {}", unset.join(", "))));
        ui.add_space(theme::GAP_L);
    }
}

/// A subpage of the Bar page.
fn subpage(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub) {
    let bar = KeyPath::parse("bar");
    match sub.id {
        "monitors" => {
            kit::sub_header(ui, ctx, Page::Bar, sub, Some("Which monitors show a bar."));
            kit::card(ui, |ui| monitor_selection(ui, ctx, &bar.key("monitors"), "Which monitors show a bar."));
        }
        "widgets" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Bar,
                sub,
                Some(
                    "Click a widget to edit its options; its menu button moves or removes it. Built-in widget \
                     names need no definition.",
                ),
            );
            select_from_highlight(ctx);
            kit::section(ui, "Sections", None, |ui| layout(ui, ctx));
            kit::section(ui, "New widget", None, |ui| new_widget_row(ui, ctx));
            widget_options(ui, ctx);
        }
        "size" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Bar,
                sub,
                Some("The height of the bar, the space around it and when it makes way for windows."),
            );
            kit::card(ui, |ui| generic::fields(ui, ctx, &bar, &SIZE_KEYS));
        }
        "overrides" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Bar,
                sub,
                Some(
                    "Other settings of the bar on some monitors: position, height, margin, padding or own widgets. \
                     When several entries select a monitor, later entries win.",
                ),
            );
            overrides(ui, ctx);
        }
        _ => {
            kit::sub_header(ui, ctx, Page::Bar, sub, Some("Colours, fonts and the look of the widgets."));
            for (title, keys) in APPEARANCE_GROUPS {
                kit::section(ui, title, None, |ui| generic::fields(ui, ctx, &bar, keys));
            }
            // Settings newer than this page.
            let shown = shown_keys();
            if !generic::section_keys(ctx, &bar, &shown).is_empty() {
                kit::section(ui, s::MORE_OPTIONS, None, |ui| generic::section(ui, ctx, &bar, &shown));
            }
        }
    }
}

/// The keys of `[bar]` the page and its subpages show (every other key is under "More options"
/// of "Appearance").
fn shown_keys() -> Vec<&'static str> {
    let mut shown: Vec<&str> = vec!["monitors", "left", "center", "right", "widgets", "overrides"];
    shown.extend(MAIN_KEYS);
    shown.extend(SIZE_KEYS);
    shown.extend(APPEARANCE_GROUPS.iter().flat_map(|(_, keys)| keys.iter().copied()));
    shown
}

/// A jump (search, problems) to an option of a widget selects that widget.
fn select_from_highlight(ctx: &mut Ctx<'_>) {
    let widgets_path = KeyPath::parse("bar.widgets");
    let name = ctx
        .state
        .highlight
        .as_ref()
        .filter(|h| h.starts_with(&widgets_path) && **h != widgets_path)
        .and_then(|h| h.without_indices().get(2).map(|n| (*n).to_owned()));
    if let Some(name) = name {
        ctx.state.bar_widget = Some(name);
    }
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
                let resp = ui.strong(*title);
                ctx.take_highlight(&path, &resp);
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
        if icons::button(ui, true, Symbol::Plus, format!("{} lyrics", s::ADD), false).on_hover_text(hint).clicked() {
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
        widgets::hint(ui, s::LOCKED_HINT);
        return;
    }
    let kinds = new_widget_kinds(ctx);
    ui.horizontal(|ui| {
        ui.label("Name");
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
        let button = icons::button(ui, reason.is_none(), Symbol::Plus, s::ADD, false);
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

/// The options of the selected widget: those of its type, the lyrics of a lyrics widget and the
/// mouse actions, each in a section of the subpage "Widgets".
fn widget_options(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let Some(selected) = ctx.state.bar_widget.clone() else {
        kit::section(ui, "Widget options", None, |ui| {
            widgets::hint(ui, "Select a widget above to edit its options.");
        });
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
    let intro =
        format!("Type: {kind_text}. Only the options of this type are shown; empty options use the widget's defaults.");
    kit::section_title(ui, Some((ctx, &wp)), &format!("Widget \"{selected}\""), Some(&intro));
    let mut skip: Vec<&str> = GESTURES.iter().map(|(k, _)| *k).collect();
    if kind == Some(WidgetKind::Lyrics) {
        skip.extend(LYRICS_KEYS);
    }
    kit::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::help_line(ui, "Options");
            let set = ctx.doc.user_value(&wp).is_some();
            let reason = (!set).then_some("The widget has no options in tessera.toml.");
            let items = [MenuItem::new(OptionsAction::Remove, format!("Remove the options of \"{selected}\""))
                .hint("Use the widget's defaults again (it stays in the bar)")
                .disabled_if(reason.or(ctx.locked(&wp).then_some(s::LOCKED_HINT)))];
            if widgets::menu(ui, &items) == Some(OptionsAction::Remove) {
                ctx.reset(&wp);
            }
        });
        generic::section(ui, ctx, &wp, &skip);
    });
    if kind == Some(WidgetKind::Lyrics) {
        lyrics_options(ui, ctx, &wp);
    }
    kit::section(ui, "Mouse actions", None, |ui| {
        widgets::grid(ui, (&wp, "actions"), |ui| {
            for (key, label) in GESTURES {
                let p = wp.key(key);
                let description =
                    ctx.doc.schema_arc().node_at(&p, None).and_then(|n| n.description().map(str::to_owned));
                widgets::row(ui, ctx, &p, label, description.as_deref(), |ui, ctx| action_editor(ui, ctx, &p, kind));
            }
        });
    });
}

/// The options of a lyrics widget, edited by [`lyrics_options`].
const LYRICS_KEYS: [&str; 5] = ["offset_ms", "online", "lyrics_dir", "reveal", "fallback"];

/// The options of a lyrics widget (`offset_ms`, `online`, `lyrics_dir`, `reveal`, `fallback`)
/// in a section of their own, with what the widget shows when.
fn lyrics_options(ui: &mut Ui, ctx: &mut Ctx<'_>, wp: &KeyPath) {
    kit::section_title(
        ui,
        None,
        "Lyrics",
        Some(
            "Shows the current line while a song with synchronized lyrics plays, word by word as it is sung; \
             for other songs artist and title (see Without lyrics). Hidden while nothing plays.",
        ),
    );
    kit::card(ui, |ui| lyrics_rows(ui, ctx, wp));
}

/// The rows of the lyrics options (`offset_ms`, `online`, `lyrics_dir`, `reveal`, `fallback`) of
/// the widget table at `wp`: of a bar widget ([`lyrics_options`]) and of a lyrics widget on the
/// wallpaper (the same keys with the same defaults).
pub(crate) fn lyrics_rows(ui: &mut Ui, ctx: &mut Ctx<'_>, wp: &KeyPath) {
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
    let own = ctx.doc.own_items(&path);
    let len = own.len();
    let locked = ctx.locked(&path);
    if own.is_empty() {
        kit::card(ui, |ui| widgets::hint(ui, "Every monitor shows the bar as the other subpages set it."));
        ui.add_space(theme::GAP_M);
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
        let add = icons::button(ui, true, Symbol::Plus, format!("{} settings for some monitors", s::ADD), false);
        ctx.take_highlight(&path, &add);
        if add.clicked() {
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

    /// The state with the subpage "Widgets" open.
    fn widgets_sub() -> UiState {
        UiState { sub: Some(Sub::of("widgets")), ..UiState::default() }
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
            for sub in [None, Some("monitors"), Some("overrides")] {
                let mut state = UiState { sub: sub.map(Sub::of), ..UiState::default() };
                state.custom_values.insert(KeyPath::parse("bar.monitors.#add"));
                show(&mut d, &mut state, &live, page);
            }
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
        let mut state = UiState { bar_widget: Some("clock".into()), ..widgets_sub() };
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
        let mut state = widgets_sub();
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
        let mut state = widgets_sub();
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
        let mut state = UiState { bar_widget: Some("lyrics".into()), ..widgets_sub() };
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
        let mut state = widgets_sub();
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

    /// Every key of `[bar]` is on the page (the quick choice) or on exactly the subpage `locate`
    /// returns for it, and that subpage shows it; newer keys go to "Appearance".
    #[test]
    fn every_key_has_its_place() {
        let d = doc("");
        let at = |p: &str| Page::Bar.locate(&KeyPath::parse(p), &d).map(|s| s.id);
        assert_eq!(at("bar.enabled"), None);
        assert_eq!(at("bar.position"), None);
        assert_eq!(at("bar.monitors"), Some("monitors"));
        assert_eq!(at("bar.right[2]"), Some("widgets"));
        assert_eq!(at("bar.widgets.clock.format"), Some("widgets"));
        assert_eq!(at("bar.height"), Some("size"));
        assert_eq!(at("bar.margin.top"), Some("size"));
        assert_eq!(at("bar.font_size"), Some("appearance"));
        assert_eq!(at("bar.overrides[0].height"), Some("overrides"));
        assert_eq!(at("bar.from_a_newer_version"), Some("appearance"), "shown under More options there");
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        let Some(crate::schema::Kind::Object { fields, .. }) =
            schema.node_at(&KeyPath::parse("bar"), None).map(|n| n.non_null().kind())
        else {
            panic!("[bar] is a table");
        };
        let shown = shown_keys();
        for (name, _) in &fields {
            assert_eq!(shown.iter().filter(|k| *k == name).count(), 1, "bar.{name} is shown once");
            let sub = at(&format!("bar.{name}"));
            match sub {
                None => assert!(MAIN_KEYS.contains(name), "bar.{name}"),
                Some("size") => assert!(SIZE_KEYS.contains(name), "bar.{name}"),
                Some("appearance") => {
                    assert!(APPEARANCE_GROUPS.iter().any(|(_, k)| k.contains(name)), "bar.{name}");
                }
                Some(other) => assert!(SUBPAGES.iter().any(|d| d.id == other), "bar.{name}: {other}"),
            }
        }
        assert_eq!(shown.len(), fields.len(), "{shown:?}");
    }

    /// The quick choice writes `enabled` and `position`, only what changes and as one undo step;
    /// a click on its tile does the same.
    #[test]
    fn the_quick_choice_writes_enabled_and_position() {
        let live = Live::default();
        let mut state = UiState::default();
        let mut d = doc("");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert_eq!(placement(&ctx), Some(Placement::Top), "the defaults: on, at the top");
        set_placement(&mut ctx, Placement::Bottom);
        assert_eq!(placement(&ctx), Some(Placement::Bottom));
        assert_eq!(d.user_value(&KeyPath::parse("bar.position")).cloned(), Some(s("bottom")));
        assert!(d.user_value(&KeyPath::parse("bar.enabled")).is_none(), "on already");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_placement(&mut ctx, Placement::Off);
        assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")).cloned(), Some(Value::Boolean(false)));
        assert_eq!(d.user_value(&KeyPath::parse("bar.position")).cloned(), Some(s("bottom")), "kept");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_placement(&mut ctx, Placement::Top);
        assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")).cloned(), Some(Value::Boolean(true)));
        assert_eq!(d.user_value(&KeyPath::parse("bar.position")).cloned(), Some(s("top")));
        assert!(d.undo(), "one step");
        assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")).cloned(), Some(Value::Boolean(false)));
        assert_eq!(d.user_value(&KeyPath::parse("bar.position")).cloned(), Some(s("bottom")));

        let mut d = doc("[bar]\nenabled = true\n");
        let mut state = UiState::default();
        let c = egui::Context::default();
        theme::install(&c);
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = page_frame(&c, Vec::new(), &mut d, &mut state);
        }
        let at = texts.iter().find(|(t, _)| t == "Off").map(|(_, r)| r.center()).unwrap();
        for events in click(at) {
            page_frame(&c, events, &mut d, &mut state);
        }
        assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")).cloned(), Some(Value::Boolean(false)));
    }

    /// The summaries on the tiles and the line below the quick choice mark what the file does not
    /// set (grey italics); a jump to an option of a widget selects that widget.
    #[test]
    fn summaries_mark_unset_parts() {
        use crate::ui::test_support::{frame, shapes};
        let summary = |text: &str, wanted: &str| -> (bool, String) {
            let mut d = doc(text);
            let mut state = UiState::default();
            let live = Live::default();
            let c = egui::Context::default();
            theme::install(&c);
            let mut out = None;
            for _ in 0..3 {
                out = Some(frame(&c, Vec::new(), |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    page(ui, &mut ctx);
                }));
            }
            assert!(!d.is_dirty(), "rendering changes nothing");
            let shapes = shapes(&out.unwrap());
            let found = shapes
                .iter()
                .find_map(|s| match s {
                    egui::Shape::Text(t) if t.galley.text().starts_with(wanted) => Some(t.galley.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{wanted} in {text:?}"));
            (found.job.sections.iter().any(|s| s.format.italics), found.text().to_owned())
        };
        let (italic, text) = summary("", "32 px high");
        assert!(italic, "unset: {text}");
        let (italic, text) = summary("[bar]\nheight = 40\nreserve_space = false\nhide_on_fullscreen = true\n", "40 px");
        assert!(!italic, "set: {text}");
        assert_eq!(text, "40 px high · windows may cover it · hides for fullscreen apps");
        let (italic, text) = summary("", "Not set in the file");
        assert!(italic && text.contains("the bar is on") && text.contains("at the top"), "{text}");
        let (italic, _) = summary("[[bar.overrides]]\nmonitors = [1]\n", "other settings on 1 group");
        assert!(!italic);

        let mut d = doc("[bar]\nright = [\"disk\"]\n[bar.widgets.disk]\npath = \"D:\\\\\"\n");
        let mut state = UiState { highlight: Some(KeyPath::parse("bar.widgets.disk.path")), ..widgets_sub() };
        let texts = render(&mut d, &mut state, &Live::default(), page);
        assert_eq!(state.bar_widget.as_deref(), Some("disk"));
        assert!(shows(&texts, "Widget \"disk\""), "{texts:?}");
        assert!(!d.is_dirty());
    }
}

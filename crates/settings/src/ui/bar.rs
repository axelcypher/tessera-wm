//! The status bar: appearance, the monitors that show it, the widgets in the left, center and
//! right sections, the options of each widget and the settings of the bar on some monitors.

use eframe::egui::{self, RichText, Ui};
use tessera_config::bar::{BarAction, WidgetKind};
use toml::{Table, Value};

use crate::choices::{self, Source};
use crate::keypath::KeyPath;
use crate::strings as s;
use crate::value;

use super::generic;
use super::widgets::{self, Ctx, MenuItem};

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
    ui.add_space(8.0);
    widget_options(ui, ctx);
    overrides(ui, ctx);
    ui.add_space(14.0);
    // Colours, fonts and sizes: folded, but open for a jump to one of them (search, problems).
    let shown = ["enabled", "position", "height", "monitors", "left", "center", "right", "widgets", "overrides"];
    let open = ctx.highlight_inside(&bar) && !shown.iter().any(|k| ctx.highlight_inside(&bar.key(*k)));
    egui::CollapsingHeader::new(RichText::new("Appearance").strong().size(widgets::SECTION_SIZE))
        .id_salt("bar-appearance")
        .open(open.then_some(true))
        .show(ui, |ui| {
            widgets::hint(ui, "Colours, fonts and sizes of the bar.");
            generic::section(ui, ctx, &bar, &shown);
        });
}

/// Whether two entries of a monitor list name the same monitor (names ignore case, like the bar).
fn same_monitor(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.trim().eq_ignore_ascii_case(b.trim()),
        _ => choices::same_value(a, b),
    }
}

/// The list with the monitor `entry` switched on or off; every other entry stays as it is, in
/// its place (also names, `"primary"` and indices of monitors that are not connected).
pub(crate) fn toggled(list: &[Value], entry: &Value) -> Vec<Value> {
    match list.iter().position(|v| same_monitor(v, entry)) {
        Some(i) => list.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, v)| v.clone()).collect(),
        None => list.iter().cloned().chain(std::iter::once(entry.clone())).collect(),
    }
}

/// The list a selection becomes when "these monitors" is chosen: `"primary"` stays the primary
/// monitor; "all" becomes the connected monitors (`offered`, by index), or the primary one when
/// they are not known (no monitor is made up).
pub(crate) fn first_list(current: Option<&Value>, offered: &choices::Choices) -> Vec<Value> {
    if current.and_then(Value::as_str) == Some("primary") {
        return vec![Value::String("primary".into())];
    }
    let connected: Vec<Value> = offered.items.iter().map(|c| c.value.clone()).filter(Value::is_integer).collect();
    if connected.is_empty() { vec![Value::String("primary".into())] } else { connected }
}

/// A monitor typed into the list: an index, or a name (`"primary"` is the primary monitor).
pub(crate) fn typed_monitor(text: &str) -> Option<Value> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    Some(t.parse::<i64>().ok().filter(|i| *i >= 0).map_or_else(|| Value::String(t.to_owned()), Value::Integer))
}

/// How an entry of a monitor list is shown.
fn monitor_text(v: &Value) -> String {
    match v {
        Value::String(name) if name.trim().eq_ignore_ascii_case("primary") => "the primary monitor".to_owned(),
        Value::String(name) => format!("\"{name}\""),
        other => format!("monitor {}", value::display_short(other)),
    }
}

/// A short summary of a monitor selection ("all monitors", "monitor 1, \"DELL\"").
fn selection_text(v: Option<&Value>) -> String {
    match v {
        None => "all monitors".to_owned(),
        Some(Value::String(k)) if k == "all" => "all monitors".to_owned(),
        Some(Value::String(k)) if k == "primary" => "the primary monitor".to_owned(),
        Some(Value::Array(list)) if list.is_empty() => "no monitor".to_owned(),
        Some(Value::Array(list)) => list.iter().map(monitor_text).collect::<Vec<_>>().join(", "),
        Some(other) => value::display_short(other),
    }
}

/// Which monitors show a bar (`bar.monitors`) or an override applies to: every monitor, the
/// primary one, or a list. The list has a check box per monitor Tessera knows (the
/// `[[monitors]]` names and the connected monitors); other entries (model names, `"primary"`,
/// monitors that are not connected) are listed with a button that removes them, and more can be
/// added. Entries are never dropped by switching another one.
pub(crate) fn monitor_selection(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, help: &str) {
    let current = ctx.value(path);
    let keyword = current.as_ref().and_then(Value::as_str).map(str::to_owned);
    let list = current.as_ref().and_then(Value::as_array).cloned();
    let offered = choices::choices(Source::Monitors, &path.index(0), &ctx.known());
    widgets::grid(ui, (path, "monitors"), |ui| {
        widgets::row(ui, ctx, path, "Monitors", Some(help), |ui, ctx| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let all = list.is_none() && keyword.as_deref().is_none_or(|k| k == "all");
                    if ui.radio(all, "all").on_hover_text("Every monitor").clicked() && !all {
                        ctx.set(path, Value::String("all".into()));
                    }
                    let primary = keyword.as_deref() == Some("primary");
                    if ui.radio(primary, "primary").on_hover_text("Only the primary monitor").clicked() && !primary {
                        ctx.set(path, Value::String("primary".into()));
                    }
                    let these = ui.radio(list.is_some(), "these:").on_hover_text("The monitors chosen below");
                    if these.clicked() && list.is_none() {
                        ctx.set(path, Value::Array(first_list(current.as_ref(), &offered)));
                    }
                });
                if let Some(list) = &list {
                    monitor_list(ui, ctx, path, list, &offered);
                }
            });
        });
    });
}

fn monitor_list(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, list: &[Value], offered: &choices::Choices) {
    ui.horizontal_wrapped(|ui| {
        for c in &offered.items {
            let mut on = list.iter().any(|v| same_monitor(v, &c.value));
            let resp = ui.checkbox(&mut on, &c.label);
            let resp = match &c.hint {
                Some(h) => resp.on_hover_text(h),
                None => resp,
            };
            if resp.changed() {
                ctx.set(path, Value::Array(toggled(list, &c.value)));
            }
        }
    });
    if let Some(note) = &offered.note {
        widgets::hint(ui, note);
    }
    // The other entries, each with a button that removes it.
    for (i, v) in list.iter().enumerate() {
        if offered.items.iter().any(|c| same_monitor(v, &c.value)) {
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(monitor_text(v));
            widgets::problem_icon(ui, ctx, &path.index(i));
            if ui.small_button("✖").on_hover_text("Remove it from the list").clicked() {
                let rest: Vec<Value> =
                    list.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, v)| v.clone()).collect();
                ctx.set(path, Value::Array(rest));
            }
        });
    }
    // More entries: the primary monitor, the model names of the connected monitors, or typed.
    let typed_key = path.key("#add");
    let mut extra: Vec<choices::Choice> = Vec::new();
    extra.push(choices::Choice::text("primary").hint("The primary monitor"));
    let names = choices::choices(Source::MonitorNames, &path.index(0), &ctx.known());
    extra.extend(names.items.into_iter().map(|c| c.hint("A part of the model name")));
    extra.retain(|c| !list.iter().any(|v| same_monitor(v, &c.value)));
    let typing = ctx.state.custom_values.contains(&typed_key);
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt((path, "add")).selected_text(s::ADD).width(140.0).show_ui(ui, |ui| {
            for c in &extra {
                let resp = ui.selectable_label(false, &c.label);
                let resp = match &c.hint {
                    Some(h) => resp.on_hover_text(h),
                    None => resp,
                };
                if resp.clicked() {
                    ctx.set(path, Value::Array(toggled(list, &c.value)));
                }
            }
            ui.separator();
            if ui
                .selectable_label(typing, s::OTHER_VALUE)
                .on_hover_text("An index, a [[monitors]] name, a part of the model name or the device id")
                .clicked()
            {
                ctx.state.custom_values.insert(typed_key.clone());
            }
        });
        if typing {
            let text = ctx.state.new_keys.entry(typed_key.clone()).or_default();
            ui.add(egui::TextEdit::singleline(text).hint_text("index or name").desired_width(140.0));
            let entry = typed_monitor(text);
            let known = entry.as_ref().is_some_and(|e| list.iter().any(|v| same_monitor(v, e)));
            if ui.add_enabled(entry.is_some() && !known, egui::Button::new(s::ADD).small()).clicked()
                && let Some(e) = entry
            {
                ctx.set(path, Value::Array(toggled(list, &e)));
                ctx.state.new_keys.remove(&typed_key);
                ctx.state.custom_values.remove(&typed_key);
            }
        }
    });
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
                            text = text.color(widgets::ERROR);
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
                egui::ComboBox::from_id_salt((&path, "add")).selected_text(s::ADD).show_ui(ui, |ui| {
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

/// The "New widget" row: a name, the kind (e.g. a second clock `clock2` of type `clock`) and
/// **Add**, which defines the widget and places it in the right section.
fn new_widget_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let widgets_path = KeyPath::parse("bar.widgets");
    if ctx.locked(&widgets_path) {
        return;
    }
    let schema = ctx.doc.schema_arc();
    let kinds = schema.node_at(&KeyPath::parse("bar.widgets.x.type"), None).map(|n| generic::enum_options(ctx, n));
    let kinds = kinds.unwrap_or_default();
    ui.horizontal(|ui| {
        ui.strong("New widget:");
        let name = ctx.state.new_keys.entry(widgets_path.clone()).or_default();
        ui.add(egui::TextEdit::singleline(name).hint_text("name, e.g. clock2").desired_width(150.0));
        let name = name.trim().to_owned();
        let chosen = ctx.state.new_keys.get(&new_kind_key()).cloned().unwrap_or_else(|| "custom".to_owned());
        ui.label("of type");
        egui::ComboBox::from_id_salt("new-widget-type").selected_text(&chosen).width(150.0).show_ui(ui, |ui| {
            for (kind, description) in &kinds {
                let resp = ui.selectable_label(*kind == chosen, kind);
                let resp = match description {
                    Some(d) => resp.on_hover_text(d),
                    None => resp,
                };
                if resp.clicked() {
                    ctx.state.new_keys.insert(new_kind_key(), kind.clone());
                }
            }
        });
        let kind = WidgetKind::from_name(&chosen);
        let exists = ctx.doc.effective_value(&widgets_path.key(name.clone())).is_some();
        let reason = if name.is_empty() {
            Some("Type a name for the widget.")
        } else if exists {
            Some("A widget of this name is defined already.")
        } else {
            None
        };
        let button = ui.add_enabled(reason.is_none(), egui::Button::new(s::ADD));
        if button.on_disabled_hover_text(reason.unwrap_or_default()).clicked()
            && let Some(kind) = kind
        {
            ctx.doc.end_edit();
            ctx.set(&widgets_path.key(name.clone()), Value::Table(new_widget(&name, kind)));
            let right = KeyPath::parse("bar.right");
            let len = ctx.doc.own_items(&right).len();
            ctx.insert(&right, len, Value::String(name.clone()));
            ctx.doc.end_edit();
            ctx.state.bar_widget = Some(name);
            ctx.state.new_keys.remove(&widgets_path);
        }
    });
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
    ui.add_space(14.0);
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
    let skip: Vec<&str> = GESTURES.iter().map(|(k, _)| *k).collect();
    generic::section(ui, ctx, &wp, &skip);
    ui.add_space(6.0);
    ui.label(RichText::new("Mouse actions").strong());
    widgets::grid(ui, (&wp, "actions"), |ui| {
        for (key, label) in GESTURES {
            let p = wp.key(key);
            let description = ctx.doc.schema_arc().node_at(&p, None).and_then(|n| n.description().map(str::to_owned));
            widgets::row(ui, ctx, &p, label, description.as_deref(), |ui, ctx| action_editor(ui, ctx, &p, kind));
        }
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
    egui::ComboBox::from_id_salt((path, "action")).selected_text(shown).width(170.0).show_ui(ui, |ui| {
        let entries = [
            (ActionForm::BuiltIn, s::DEFAULT_SUFFIX, "The widget's built-in behaviour (docs/bar.md, Mouse actions)"),
            (ActionForm::Nothing, "nothing", "The button does nothing"),
        ];
        for (f, label, hint) in entries {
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
        if let Some(sev) = ctx.doc.worst_under(&p) {
            title =
                title.color(if sev == crate::validation::Severity::Error { widgets::ERROR } else { widgets::WARNING });
        }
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

    use std::sync::Arc;

    use tessera_core::Rect;
    use tessera_core::snapshot::MonitorSnapshot;

    use super::*;
    use crate::backend::config::{Layers, schema_json};
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};
    use crate::ui::widgets::{Live, UiState};

    fn doc(text: &str) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
    }

    fn show(d: &mut Document, state: &mut UiState, live: &Live, body: impl Fn(&mut Ui, &mut Ctx<'_>)) {
        let egui_ctx = egui::Context::default();
        let _ = egui_ctx.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live };
                body(ui, &mut ctx);
            });
        });
    }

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

    /// B1: switching a monitor of the list keeps every other entry (names, `"primary"`, indices
    /// of monitors that are not connected); before, the first click dropped all but the indices.
    #[test]
    fn switching_a_monitor_keeps_the_other_entries() {
        let list = [Value::Integer(0), s("primary"), s("left")];
        assert_eq!(toggled(&list, &Value::Integer(1)), [Value::Integer(0), s("primary"), s("left"), Value::Integer(1)]);
        assert_eq!(toggled(&list, &Value::Integer(0)), [s("primary"), s("left")]);
        assert_eq!(toggled(&list, &s("LEFT")), [Value::Integer(0), s("primary")], "names ignore case");
        assert_eq!(toggled(&[], &s("primary")), [s("primary")]);
        // Rendering the page with such a list, with and without Tessera, changes nothing.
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
    }

    /// B1: without Tessera no monitors are made up; "these monitors" starts with the connected
    /// ones, or with the primary monitor.
    #[test]
    fn the_first_list_names_only_known_monitors() {
        let empty = Table::new();
        let path = KeyPath::parse("bar.monitors[0]");
        let none = choices::choices(Source::Monitors, &path, &choices::Known::config(&empty));
        assert!(none.items.is_empty() && !none.available, "nothing is made up");
        assert_eq!(first_list(None, &none), [s("primary")]);
        assert_eq!(first_list(Some(&s("primary")), &none), [s("primary")]);
        let live = live_with_monitors(2);
        let known = choices::Known { snapshot: live.snapshot.as_ref(), ..choices::Known::config(&empty) };
        let two = choices::choices(Source::Monitors, &path, &known);
        assert_eq!(first_list(Some(&s("all")), &two), [Value::Integer(0), Value::Integer(1)]);
        assert_eq!(typed_monitor(" 2 "), Some(Value::Integer(2)));
        assert_eq!(typed_monitor("DELL U2720Q"), Some(s("DELL U2720Q")));
        assert_eq!((typed_monitor("  "), typed_monitor("-1")), (None, Some(s("-1"))));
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
}

//! The one editor of a list of monitors: which monitors show a bar (`bar.monitors`), which ones a
//! `[[bar.overrides]]` entry applies to, and where a wallpaper widget is drawn
//! (`[[wallpaper.widgets]] monitors`). All of them are monitor references of the same kind
//! (`BarMonitor`: an index, `"primary"` or a name); the bar's lists also take the keywords
//! `"all"` and `"primary"` instead of a list, the widget's list is every monitor when it is empty.
//!
//! The editor offers *every monitor*, *the primary monitor* or *these monitors*: a check box per
//! monitor Tessera knows ([`Source::Monitors`]), the other entries of the file with a button that
//! removes them, and **Add** (with a plus) for the primary monitor, a model name or a typed entry
//! ([`parse`]). Switching an entry keeps all others; switching to every or the primary monitor
//! keeps the list until the user empties it (it comes back with *these monitors*, P6v9-N5).

use eframe::egui::Ui;
use toml::Value;

use crate::choices::{self, Source};
use crate::keypath::KeyPath;
use crate::schema::Node;
use crate::strings as s;
use crate::value;

use super::icons::{self, Symbol};
use super::widgets::{self, Ctx};

/// How a monitor list is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// `"all"`, `"primary"` or a list (`BarMonitors`: the bar and its overrides).
    Keywords,
    /// A list; empty or not set is every monitor (the monitors of a wallpaper widget).
    List,
}

/// Which monitors are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    All,
    Primary,
    These,
}

/// The form of the monitor list at `path`, if it is one.
pub(crate) fn form(path: &KeyPath, node: Node<'_>) -> Option<Form> {
    if node.non_null().type_name() == Some("BarMonitors") || node.type_name() == Some("BarMonitors") {
        Some(Form::Keywords)
    } else if path.fits("wallpaper.widgets[].monitors") {
        Some(Form::List)
    } else {
        None
    }
}

fn is_primary(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.trim().eq_ignore_ascii_case("primary"))
}

/// What `current` chooses.
pub(crate) fn mode(form: Form, current: Option<&Value>) -> Mode {
    match (form, current) {
        (_, Some(Value::Array(list))) if form == Form::List && list.is_empty() => Mode::All,
        (Form::List, Some(Value::Array(list))) if list.len() == 1 && is_primary(&list[0]) => Mode::Primary,
        (_, Some(Value::Array(_))) => Mode::These,
        (Form::Keywords, Some(v)) if is_primary(v) => Mode::Primary,
        _ => Mode::All,
    }
}

/// The value `mode` (with `list` for [`Mode::These`]) is written as; `None` removes the key.
pub(crate) fn written(form: Form, mode: Mode, list: &[Value]) -> Option<Value> {
    let primary = || Value::String("primary".into());
    match (form, mode) {
        (Form::Keywords, Mode::All) => Some(Value::String("all".into())),
        (Form::Keywords, Mode::Primary) => Some(primary()),
        (Form::List, Mode::All) => None,
        (Form::List, Mode::Primary) => Some(Value::Array(vec![primary()])),
        (_, Mode::These) => Some(Value::Array(list.to_vec())),
    }
}

/// A monitor typed into the list: an index (`2`), the primary monitor (`primary`, in any case)
/// or a name (a `[[monitors]]` name, a part of the model name or of the device id). The one
/// parser of every monitor list.
pub(crate) fn parse(text: &str) -> Option<Value> {
    let t = text.trim();
    if t.is_empty() {
        None
    } else if let Ok(i) = t.parse::<u32>() {
        Some(Value::Integer(i64::from(i)))
    } else if t.eq_ignore_ascii_case("primary") {
        Some(Value::String("primary".into()))
    } else {
        Some(Value::String(t.to_owned()))
    }
}

/// Whether two entries name the same monitor (names ignore case, like the bar and the FX service).
pub(crate) fn same_monitor(a: &Value, b: &Value) -> bool {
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

/// The list *these monitors* starts with when there is none to come back to: the primary
/// monitor stays the primary one; every monitor becomes the connected ones (`offered`, by
/// index), or the primary one when they are not known (no monitor is made up).
pub(crate) fn first_list(mode: Mode, offered: &choices::Choices) -> Vec<Value> {
    let primary = vec![Value::String("primary".into())];
    if mode == Mode::Primary {
        return primary;
    }
    let connected: Vec<Value> = offered.items.iter().map(|c| c.value.clone()).filter(Value::is_integer).collect();
    if connected.is_empty() { primary } else { connected }
}

/// How an entry is shown.
fn entry_text(v: &Value) -> String {
    match v {
        v if is_primary(v) => "the primary monitor".to_owned(),
        Value::String(name) => format!("\"{name}\""),
        other => format!("monitor {}", value::display_short(other)),
    }
}

/// A short summary ("all monitors", "the primary monitor", "monitor 1, \"DELL\"").
pub(crate) fn summary(form: Form, v: Option<&Value>) -> String {
    match (mode(form, v), v) {
        (Mode::All, _) => "all monitors".to_owned(),
        (Mode::Primary, _) => "the primary monitor".to_owned(),
        (Mode::These, Some(Value::Array(list))) if list.is_empty() => "no monitor".to_owned(),
        (Mode::These, Some(Value::Array(list))) => list.iter().map(entry_text).collect::<Vec<_>>().join(", "),
        (Mode::These, other) => other.map(value::display_short).unwrap_or_default(),
    }
}

/// The editor (see the module documentation).
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, form: Form) {
    let current = ctx.value(path);
    let mode = mode(form, current.as_ref());
    let list: Vec<Value> = current.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
    let offered = choices::choices(Source::Monitors, &path.index(0), &ctx.known());
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            for (choice, label, hint) in [
                (Mode::All, "every monitor", "Every monitor"),
                (Mode::Primary, "the primary monitor", "Only the primary monitor, whichever it is"),
                (Mode::These, "these:", "The monitors chosen below"),
            ] {
                if widgets::radio(ui, mode == choice, label).on_hover_text(hint).clicked() && mode != choice {
                    switch(ctx, path, form, mode, &list, choice, &offered);
                }
            }
        });
        if mode == Mode::These {
            these(ui, ctx, path, form, &list, &offered);
        }
    });
}

/// Switches from `from` to `to`: a list that is left is kept in the state (until the user
/// empties it) and comes back with *these monitors*.
fn switch(
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    form: Form,
    from: Mode,
    list: &[Value],
    to: Mode,
    offered: &choices::Choices,
) {
    if from == Mode::These && !list.is_empty() {
        ctx.state.monitor_lists.insert(path.clone(), list.to_vec());
    }
    let new = match to {
        Mode::These => ctx.state.monitor_lists.remove(path).unwrap_or_else(|| first_list(from, offered)),
        _ => Vec::new(),
    };
    match written(form, to, &new) {
        Some(v) => ctx.set(path, v),
        None => ctx.reset(path),
    }
}

/// The list of *these monitors*.
fn these(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, form: Form, list: &[Value], offered: &choices::Choices) {
    // An empty widget list would mean every monitor: its last entry stays.
    let store = |ctx: &mut Ctx<'_>, new: Vec<Value>| {
        if !(form == Form::List && new.is_empty()) {
            ctx.set(path, Value::Array(new));
        }
    };
    ui.horizontal_wrapped(|ui| {
        for c in &offered.items {
            let mut on = list.iter().any(|v| same_monitor(v, &c.value));
            let resp = widgets::checkbox(ui, &mut on, &c.label);
            let resp = match &c.hint {
                Some(h) => resp.on_hover_text(h),
                None => resp,
            };
            if resp.changed() {
                store(ctx, toggled(list, &c.value));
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
            ui.label(entry_text(v));
            widgets::problem_icon(ui, ctx, &path.index(i));
            if icons::icon_button(ui, true, Symbol::X, "Remove it from the list", icons::SIZE_SMALL, true).clicked() {
                store(ctx, list.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, v)| v.clone()).collect());
            }
        });
    }
    // More entries: the primary monitor, the model names of the connected monitors, or typed.
    let typed_key = path.key("#add");
    let mut extra: Vec<choices::Choice> = vec![choices::Choice::text("primary").hint("The primary monitor")];
    let names = choices::choices(Source::MonitorNames, &path.index(0), &ctx.known());
    extra.extend(names.items.into_iter().map(|c| c.hint("A part of the model name")));
    extra.retain(|c| !list.iter().any(|v| same_monitor(v, &c.value)));
    let typing = ctx.state.custom_values.contains(&typed_key);
    ui.horizontal(|ui| {
        widgets::combo((path, "add")).selected_text(s::ADD).width(140.0).show_ui(ui, |ui| {
            for c in &extra {
                let resp = ui.selectable_label(false, &c.label);
                let resp = match &c.hint {
                    Some(h) => resp.on_hover_text(h),
                    None => resp,
                };
                if resp.clicked() {
                    store(ctx, toggled(list, &c.value));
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
            ui.add(widgets::field(text).hint_text("index or name").desired_width(140.0));
            let entry = parse(text);
            let known = entry.as_ref().is_some_and(|e| list.iter().any(|v| same_monitor(v, e)));
            if icons::button(ui, entry.is_some() && !known, Symbol::Plus, s::ADD, true).clicked()
                && let Some(e) = entry
            {
                store(ctx, toggled(list, &e));
                ctx.state.new_keys.remove(&typed_key);
                ctx.state.custom_values.remove(&typed_key);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use toml::Table;

    use super::super::test_support::{doc, render, shows, snapshot};
    use super::super::widgets::{Live, UiState};
    use super::*;
    use crate::schema::Schema;

    fn s(text: &str) -> Value {
        Value::String(text.into())
    }

    fn list(values: &[Value]) -> Value {
        Value::Array(values.to_vec())
    }

    #[test]
    fn modes_and_values_of_both_forms() {
        use Form::{Keywords, List};
        assert_eq!(mode(Keywords, None), Mode::All);
        assert_eq!(mode(Keywords, Some(&s("all"))), Mode::All);
        assert_eq!(mode(Keywords, Some(&s("primary"))), Mode::Primary);
        assert_eq!(mode(Keywords, Some(&list(&[s("primary")]))), Mode::These, "a list of the bar is a list");
        assert_eq!(mode(Keywords, Some(&list(&[]))), Mode::These, "no monitor");
        assert_eq!(mode(List, None), Mode::All);
        assert_eq!(mode(List, Some(&list(&[]))), Mode::All, "an empty widget list is every monitor");
        assert_eq!(mode(List, Some(&list(&[s("Primary")]))), Mode::Primary);
        assert_eq!(mode(List, Some(&list(&[Value::Integer(1)]))), Mode::These);
        assert_eq!(written(Keywords, Mode::All, &[]), Some(s("all")));
        assert_eq!(written(List, Mode::All, &[]), None);
        assert_eq!(written(List, Mode::Primary, &[]), Some(list(&[s("primary")])));
        for form in [Keywords, List] {
            assert_eq!(written(form, Mode::These, &[Value::Integer(2)]), Some(list(&[Value::Integer(2)])));
        }
        assert_eq!(
            summary(Keywords, Some(&list(&[Value::Integer(1), s("primary")]))),
            "monitor 1, the primary monitor"
        );
        assert_eq!(summary(List, Some(&list(&[]))), "all monitors");
        assert_eq!(summary(Keywords, Some(&list(&[]))), "no monitor");
        assert_eq!(summary(Keywords, None), "all monitors");
    }

    /// One parser for every monitor list (P6v9-N4): the bar and the widgets read the same text the
    /// same way.
    #[test]
    fn typed_monitors() {
        assert_eq!(parse(" 2 "), Some(Value::Integer(2)));
        assert_eq!(parse("Primary"), Some(s("primary")));
        assert_eq!(parse("PRIMARY "), Some(s("primary")));
        assert_eq!(parse("DELL U2720Q"), Some(s("DELL U2720Q")));
        assert_eq!(parse("-1"), Some(s("-1")), "not an index: a name");
        assert_eq!(parse("  "), None);
    }

    #[test]
    fn switching_a_monitor_keeps_the_other_entries() {
        let l = [Value::Integer(0), s("primary"), s("left")];
        assert_eq!(toggled(&l, &Value::Integer(1)), [Value::Integer(0), s("primary"), s("left"), Value::Integer(1)]);
        assert_eq!(toggled(&l, &Value::Integer(0)), [s("primary"), s("left")]);
        assert_eq!(toggled(&l, &s("LEFT")), [Value::Integer(0), s("primary")], "names ignore case");
        assert_eq!(toggled(&[], &s("primary")), [s("primary")]);
    }

    #[test]
    fn the_first_list_names_only_known_monitors() {
        let empty = Table::new();
        let path = KeyPath::parse("bar.monitors[0]");
        let none = choices::choices(Source::Monitors, &path, &choices::Known::config(&empty));
        assert_eq!(first_list(Mode::All, &none), [s("primary")], "nothing is made up");
        assert_eq!(first_list(Mode::Primary, &none), [s("primary")]);
        let state = snapshot(&["DELL", "LG"]);
        let known = choices::Known { snapshot: Some(&state), ..choices::Known::config(&empty) };
        let two = choices::choices(Source::Monitors, &path, &known);
        assert_eq!(first_list(Mode::All, &two), [Value::Integer(0), Value::Integer(1)]);
    }

    /// Every monitor list of the schema gets this editor (the bar, its overrides, the widgets).
    #[test]
    fn the_monitor_lists_of_the_schema() {
        let schema = Schema::new(crate::backend::config::schema_json());
        let at = |p: &str| form(&KeyPath::parse(p), schema.node_at(&KeyPath::parse(p), None).unwrap());
        assert_eq!(at("bar.monitors"), Some(Form::Keywords));
        assert_eq!(at("bar.overrides[0].monitors"), Some(Form::Keywords));
        assert_eq!(at("wallpaper.widgets[0].monitors"), Some(Form::List));
        assert_eq!(at("rules[0].monitor"), None);
    }

    /// P6v9-N5: switching to every or the primary monitor and back brings the list back (names
    /// and all), for the bar and for a widget; rendering changes nothing.
    #[test]
    fn a_left_list_comes_back() {
        let text = "[bar]\nmonitors = [0, \"left\", \"DELL\"]\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n\
                    monitors = [1, \"tv\"]\n";
        let mut d = doc(text);
        let live = Live { snapshot: Some(snapshot(&["DELL", "LG"])), ..Live::default() };
        let mut state = UiState::default();
        for (p, form) in [("bar.monitors", Form::Keywords), ("wallpaper.widgets[0].monitors", Form::List)] {
            let path = KeyPath::parse(p);
            let before = d.user_value(&path).cloned().unwrap();
            let offered = choices::Choices::default();
            let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
            let list = before.as_array().cloned().unwrap();
            switch(&mut ctx, &path, form, Mode::These, &list, Mode::All, &offered);
            assert_eq!(mode(form, ctx.value(&path).as_ref()), Mode::All, "{p}");
            switch(&mut ctx, &path, form, Mode::All, &[], Mode::Primary, &offered);
            assert_eq!(mode(form, ctx.value(&path).as_ref()), Mode::Primary, "{p}");
            switch(&mut ctx, &path, form, Mode::Primary, &[], Mode::These, &offered);
            assert_eq!(ctx.value(&path), Some(before), "{p}: the list is back");
        }
        assert!(state.monitor_lists.is_empty());
        let texts = render(&mut d, &mut UiState::default(), &live, |ui, ctx| {
            editor(ui, ctx, &KeyPath::parse("bar.monitors"), Form::Keywords);
            editor(ui, ctx, &KeyPath::parse("wallpaper.widgets[0].monitors"), Form::List);
        });
        assert!(shows(&texts, "0: DELL") && shows(&texts, "\"tv\"") && shows(&texts, "these:"), "{texts:?}");
    }
}

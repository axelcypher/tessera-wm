//! Hotkeys: bindings (with key capture and per-application variants), binding modes and the
//! searchable command list.
//!
//! Each binding is one row: the key combination (typed, or recorded with ⏺), its command(s),
//! its status and a "⋯" menu with the labelled actions of the row. New bindings are typed into
//! a row of their own and added only when they are complete and valid.
//!
//! The page has a switch tile for the built-in hotkeys, a tile for the bindings that are the
//! same in every application (subpage `bindings`), one for those that differ per application
//! (subpage `apps`) and one tile per binding mode (`Sub::item("mode", name)`), below which a new
//! mode is added. The key capture and the command palette are windows over every subpage.

use eframe::egui::{self, RichText, Ui};
use toml::{Table, Value};

use crate::backend::config::parse_hotkey;
use crate::document::{Document, Source};
use crate::hotkeys::{self, AppEntry, BindingForm};
use crate::keypath::{KeyPath, Seg};
use crate::strings as s;
use crate::value;

use super::generic;
use super::icons::{self, Symbol};
use super::kit;
use super::pages::{Page, Sub, SubDef};
use super::theme;
use super::widgets::{self, Action, BindingDraft, Capture, CaptureTarget, Ctx, MenuItem, PaletteTarget};

/// The id of the subpage of the bindings that are the same in every application.
const BINDINGS: &str = "bindings";
/// The id of the subpage of the bindings that differ per application.
const APPS: &str = "apps";
/// The id of the subpage of one binding mode (its item is the mode's name).
const MODE: &str = "mode";

const DESCRIPTION: &str =
    "Key combinations and the commands they run. Commands are checked with the same parser as Tessera.";
const ENABLED_TITLE: &str = "Built-in hotkeys";
const ENABLED_OFF: &str = "Off: the key combinations reach other programs";
const BINDINGS_TITLE: &str = "Key bindings";
const BINDINGS_INTRO: &str = "Key combinations that run the same commands in every application.";
const NEW_BINDING_SECTION: &str = "New binding";
const RECORD_INTRO: &str = "Type a key combination or record it with the record button (the dot in a ring). Combinations that Tessera or another \
                            program already uses cannot be recorded while it runs (Windows delivers them to that \
                            program); type them instead.";
const BINDINGS_SECTION: &str = "Bindings";
const APPS_TITLE: &str = "Application-specific bindings";
const APPS_INTRO: &str = "Bindings that run other commands in some applications, or leave the key to them.";
const NO_APP_BINDINGS: &str =
    "No binding differs per application yet. Choose it in the menu (three dots) of a binding on the Key bindings page.";
const MODES_TITLE: &str = "Binding modes";
const MODES_INTRO: &str = "Modal sets of bindings (like i3/sway modes), e.g. a resize mode entered with alt+r.";
const MODE_INTRO: &str = "Bindings that apply while the mode is on, and the keys that enter and leave it.";
const MODE_SECTION: &str = "Entering and leaving";
const MODE_BINDINGS_SECTION: &str = "Bindings in this mode";
const FILTER_LABEL: &str = "Filter";
const FILTER_HINT: &str = "key or command";
const NO_BINDINGS: &str = "No bindings yet.";
const NO_MATCHES: &str = "No binding matches the filter.";

/// The subpages of the Hotkeys page of which there is only one, with the settings they show (see
/// [`SubDef`]). Which of the two shows a binding depends on its value ([`locate`]); the modes
/// have subpages of their own.
pub(crate) const SUBPAGES: &[SubDef] = &[
    SubDef { id: BINDINGS, title: BINDINGS_TITLE, keys: &["hotkeys.bindings"] },
    SubDef { id: APPS, title: APPS_TITLE, keys: &[] },
];

/// The subpage of the Hotkeys page that shows `path`: a mode (`hotkeys.modes.<name>…`) has one of
/// its own, a binding of `hotkeys.bindings` with entries per application is on `apps`, every
/// other binding on `bindings` (`None`: the static subpages decide, see [`Page::locate`]).
pub(crate) fn locate(path: &KeyPath, doc: &Document) -> Option<Sub> {
    match path.segments() {
        [Seg::Key(h), Seg::Key(m), Seg::Key(name), ..] if h == "hotkeys" && m == "modes" => {
            Some(Sub::item(MODE, name.clone()))
        }
        [Seg::Key(h), Seg::Key(b), Seg::Key(key), ..] if h == "hotkeys" && b == "bindings" => {
            let kp = KeyPath::parse("hotkeys.bindings").key(key.clone());
            let value = doc.effective_value(&kp).or_else(|| doc.user_value(&kp));
            Some(Sub::of(if value.is_some_and(is_per_app) { APPS } else { BINDINGS }))
        }
        _ => None,
    }
}

/// The title of the subpage of a mode: `Mode "resize"`.
pub(crate) fn sub_title(sub: &Sub, doc: &Document) -> Option<String> {
    let _ = doc;
    (sub.id == MODE).then(|| mode_title(sub.item.as_deref().unwrap_or_default()))
}

fn mode_title(name: &str) -> String {
    format!("Mode \"{name}\"")
}

/// Whether a binding has entries per application.
fn is_per_app(value: &Value) -> bool {
    matches!(hotkeys::binding_form(value), Some(BindingForm::PerApp { .. }))
}

/// Which bindings of a table a list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    /// All of them (the bindings of a mode).
    All,
    /// Those that are the same in every application.
    Everywhere,
    /// Those with entries per application.
    PerApp,
}

impl Show {
    fn shows(self, value: &Value) -> bool {
        match self {
            Self::All => true,
            Self::Everywhere => !is_per_app(value),
            Self::PerApp => is_per_app(value),
        }
    }
}

/// The bindings of the table at `table` (key as Tessera merges it, value).
fn binding_entries(doc: &Document, table: &KeyPath) -> Vec<(String, Value)> {
    doc.effective_value(table)
        .and_then(Value::as_table)
        .map(|t| t.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

/// The names of the binding modes.
fn mode_names(doc: &Document) -> Vec<String> {
    doc.effective_value(&KeyPath::parse("hotkeys.modes"))
        .and_then(Value::as_table)
        .map(|t| t.keys().cloned().collect())
        .unwrap_or_default()
}

/// "3 bindings" (or a part that is not set for none).
fn count_part(n: usize, none: &str) -> kit::Part {
    match n {
        0 => kit::Part::unset(none),
        1 => kit::Part::set("1 binding"),
        n => kit::Part::set(format!("{n} bindings")),
    }
}

/// Up to `max` texts joined by commas, with "…" when there are more.
fn first_of(items: &[String], max: usize) -> String {
    let mut text = items.iter().take(max).cloned().collect::<Vec<_>>().join(", ");
    if items.len() > max {
        text.push_str(", …");
    }
    text
}

/// The summary of the switch tile: off, or how many bindings and modes there are.
fn enabled_summary(ctx: &Ctx<'_>) -> Vec<kit::Part> {
    let on = ctx.doc.effective_value(&KeyPath::parse("hotkeys.enabled")).and_then(Value::as_bool).unwrap_or(true);
    if !on {
        return vec![kit::Part::set(ENABLED_OFF)];
    }
    let bindings = binding_entries(ctx.doc, &KeyPath::parse("hotkeys.bindings")).len();
    let modes = mode_names(ctx.doc).len();
    let mut parts = vec![count_part(bindings, "no bindings yet")];
    match modes {
        0 => {}
        1 => parts.push(kit::Part::set("1 mode")),
        n => parts.push(kit::Part::set(format!("{n} modes"))),
    }
    parts
}

/// The summary of the tile of a list of bindings: how many, and the first key combinations.
fn bindings_summary(entries: &[&(String, Value)], none: &str) -> Vec<kit::Part> {
    let mut parts = vec![count_part(entries.len(), none)];
    if !entries.is_empty() {
        let keys: Vec<String> = entries.iter().map(|(k, _)| k.clone()).collect();
        parts.push(kit::Part::set(first_of(&keys, 4)));
    }
    parts
}

/// The summary of the tile of the bindings per application: how many, and for which
/// applications.
fn apps_summary(entries: &[&(String, Value)]) -> Vec<kit::Part> {
    let mut parts = vec![count_part(entries.len(), "none")];
    let mut apps: Vec<String> = Vec::new();
    for (_, v) in entries {
        if let Some(BindingForm::PerApp { apps: entries, .. }) = hotkeys::binding_form(v) {
            for (exe, _) in entries {
                if !apps.iter().any(|a| a.eq_ignore_ascii_case(&exe)) {
                    apps.push(exe);
                }
            }
        }
    }
    if !apps.is_empty() {
        parts.push(kit::Part::set(first_of(&apps, 3)));
    }
    parts
}

/// The summary of the tile of a mode: the key that enters it and its bindings.
fn mode_summary(ctx: &Ctx<'_>, mp: &KeyPath) -> Vec<kit::Part> {
    let enter = kit::Part::of(
        ctx,
        &mp.key("enter"),
        |v| format!("entered with {}", value::display_short(v)),
        "no key enters it",
    );
    let bindings = binding_entries(ctx.doc, &mp.key("bindings")).len();
    vec![enter, count_part(bindings, "no bindings")]
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if let Some(sub) = ctx.state.sub.clone() {
        match sub.id {
            MODE => mode_page(ui, ctx, &sub),
            APPS => apps_page(ui, ctx, &sub),
            _ => bindings_page(ui, ctx, &sub),
        }
        return;
    }
    kit::page_header(ui, ctx, Page::Hotkeys, DESCRIPTION);
    let hotkeys = KeyPath::parse("hotkeys");
    let entries = binding_entries(ctx.doc, &hotkeys.key("bindings"));
    let per_app: Vec<&(String, Value)> = entries.iter().filter(|(_, v)| is_per_app(v)).collect();
    let everywhere: Vec<&(String, Value)> = entries.iter().filter(|(_, v)| !is_per_app(v)).collect();
    kit::tiles(ui, |ui| {
        let summary = enabled_summary(ctx);
        let enabled = hotkeys.key("enabled");
        kit::switch_tile(ui, ctx, Page::Hotkeys, &enabled, None, kit::Icon::Power, ENABLED_TITLE, &summary);
        let summary = bindings_summary(&everywhere, "none yet");
        kit::open_tile(ui, ctx, Page::Hotkeys, Sub::of(BINDINGS), kit::Icon::Keyboard, BINDINGS_TITLE, &summary);
        let summary = apps_summary(&per_app);
        kit::open_tile(ui, ctx, Page::Hotkeys, Sub::of(APPS), kit::Icon::Window, APPS_TITLE, &summary);
    });
    let modes_path = hotkeys.key("modes");
    kit::section_title(ui, Some((ctx, &modes_path)), MODES_TITLE, Some(MODES_INTRO));
    let names = mode_names(ctx.doc);
    if !names.is_empty() {
        kit::tiles(ui, |ui| {
            for name in &names {
                let summary = mode_summary(ctx, &modes_path.key(name.clone()));
                let sub = Sub::item(MODE, name.clone());
                kit::open_tile(ui, ctx, Page::Hotkeys, sub, kit::Icon::Stack, &mode_title(name), &summary);
            }
        });
    }
    if !ctx.locked(&modes_path) {
        new_mode_row(ui, ctx, &modes_path);
    }
}

/// The filter of the lists of bindings (the same on every subpage).
fn filter_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(FILTER_LABEL).color(theme::palette().weak));
        ui.add(widgets::field(&mut ctx.state.hotkey_filter).hint_text(FILTER_HINT).desired_width(200.0));
    });
}

/// The subpage of the bindings that are the same in every application: the row that adds one and
/// the list.
fn bindings_page(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub) {
    let table = KeyPath::parse("hotkeys.bindings");
    kit::sub_header(ui, ctx, Page::Hotkeys, sub, Some(BINDINGS_INTRO));
    if !ctx.locked(&table) {
        kit::section_title(ui, None, NEW_BINDING_SECTION, Some(RECORD_INTRO));
        new_binding_row(ui, ctx, &table);
    }
    kit::section_title(ui, Some((ctx, &table)), BINDINGS_SECTION, None);
    kit::card(ui, |ui| {
        filter_row(ui, ctx);
        bindings(ui, ctx, &table, Show::Everywhere);
    });
}

/// The subpage of the bindings that differ per application.
fn apps_page(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub) {
    let table = KeyPath::parse("hotkeys.bindings");
    kit::sub_header(ui, ctx, Page::Hotkeys, sub, Some(APPS_INTRO));
    let any = binding_entries(ctx.doc, &table).iter().any(|(_, v)| is_per_app(v));
    kit::section(ui, BINDINGS_SECTION, None, |ui| {
        if any {
            filter_row(ui, ctx);
            bindings(ui, ctx, &table, Show::PerApp);
        } else {
            widgets::hint(ui, NO_APP_BINDINGS);
            if kit::link(ui, BINDINGS_TITLE).clicked() {
                ctx.state.sub = Some(Sub::of(BINDINGS));
            }
        }
    });
}

/// The subpage of a binding mode: its "⋯" menu (remove), the keys that enter and leave it and
/// its bindings. The subpage of a mode that is gone closes.
fn mode_page(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub) {
    let name = sub.item.clone().unwrap_or_default();
    let mp = KeyPath::parse("hotkeys.modes").key(name.clone());
    if ctx.doc.effective_value(&mp).is_none() {
        ctx.state.sub = None;
        return;
    }
    kit::sub_header(ui, ctx, Page::Hotkeys, sub, Some(MODE_INTRO));
    let locked = ctx.locked(&mp);
    let in_file = ctx.doc.user_value(&mp).is_some();
    let remove = ui
        .horizontal(|ui| {
            widgets::status_icons(ui, ctx, &mp);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match ctx.doc.inherited_value(&mp) {
                    None => format!("Remove mode \"{name}\""),
                    Some(_) => format!("Restore the default of mode \"{name}\""),
                };
                let reason = if locked {
                    Some(s::LOCKED_HINT)
                } else if !in_file {
                    Some("The mode comes from the machine defaults, not from your file.")
                } else {
                    None
                };
                let items = [MenuItem::new(ModeAction::Remove, label).disabled_if(reason)];
                widgets::menu(ui, &items) == Some(ModeAction::Remove)
            })
            .inner
        })
        .inner;
    if remove {
        ctx.reset(&mp);
        if ctx.doc.effective_value(&mp).is_none() {
            ctx.state.sub = None;
        }
        return;
    }
    mode_body(ui, ctx, &mp, locked);
}

/// A key combination field: typed text (stored when it loses focus) and a record button. Returns
/// the response of the text field.
fn key_field(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    target: CaptureTarget,
    current: &str,
    buffer_key: &KeyPath,
) -> egui::Response {
    let mut text = ctx.state.buffers.get(buffer_key).cloned().unwrap_or_else(|| current.to_owned());
    let parsed = parse_hotkey(&text);
    let mut edit = widgets::field(&mut text).desired_width(175.0).font(egui::TextStyle::Monospace);
    if parsed.is_err() {
        edit = edit.text_color(widgets::error());
    } else if widgets::is_unset(ctx, buffer_key) {
        // P6v13-N1: keys from the machine defaults (the file does not set them) in the weak colour.
        edit = edit.text_color(ui.visuals().weak_text_color());
    }
    let resp = ui.add(edit);
    let resp = match &parsed {
        Err(e) => resp.on_hover_text(e),
        Ok(_) => resp,
    };
    if resp.has_focus() {
        ctx.state.buffers.insert(buffer_key.clone(), text.clone());
        ctx.state.typed_keys.insert(buffer_key.clone(), (target.clone(), current.to_owned()));
    } else {
        ctx.state.buffers.remove(buffer_key);
        ctx.state.typed_keys.remove(buffer_key);
    }
    if resp.lost_focus() && text != current {
        store_key(ctx, &target, &text);
    }
    record_button(ui, ctx, target, current);
    resp
}

/// The record button (a dot in a ring): records the key combination for `target`.
fn record_button(ui: &mut Ui, ctx: &mut Ctx<'_>, target: CaptureTarget, current: &str) {
    let recording = ctx.state.capture.as_ref().is_some_and(|c| c.target == target);
    if icons::icon_toggle(ui, recording, Symbol::CircleDot, s::RECORD_HINT).clicked() {
        ctx.state.capture = if recording { None } else { Some(Capture { target, win: hotkeys::has_win(current) }) };
    }
}

/// Stores a typed key combination; returns whether it was valid.
fn store_key(ctx: &mut Ctx<'_>, target: &CaptureTarget, text: &str) -> bool {
    match (target, parse_hotkey(text)) {
        (_, Err(e)) => {
            ctx.error(format!("'{text}': {e}"));
            return false;
        }
        (CaptureTarget::BindingKey(table, old), Ok(new)) => ctx.rename(table, old, &new),
        (CaptureTarget::NewBinding(table), Ok(new)) => {
            ctx.state.new_bindings.entry(table.clone()).or_default().keys = new;
        }
        (CaptureTarget::Value(path), Ok(new)) => ctx.set(path, Value::String(new)),
        (CaptureTarget::NewMode, Ok(new)) => ctx.state.new_mode_keys = new,
    }
    true
}

/// Stores the key combinations typed into fields that still have the focus (their text is
/// otherwise stored when they lose it), before saving and before closing, so that Ctrl+S saves
/// them and closing asks about them; a complete and valid new binding that was not added yet is
/// added as well. Returns whether a typed combination is left that is not valid (it stays in its
/// field; the error is shown). An incomplete new binding is not part of the configuration: it
/// stays in its row.
pub(crate) fn commit_typed_keys(ctx: &mut Ctx<'_>) -> bool {
    let mut invalid = false;
    for (key, (target, current)) in std::mem::take(&mut ctx.state.typed_keys) {
        let Some(text) = ctx.state.buffers.get(&key).cloned() else { continue };
        if text == current {
            continue;
        }
        if store_key(ctx, &target, &text) {
            // The field shows the stored value; losing the focus later stores nothing again.
            ctx.state.buffers.remove(&key);
        } else {
            invalid = true;
            ctx.state.typed_keys.insert(key, (target, current));
        }
    }
    let tables: Vec<KeyPath> = ctx.state.new_bindings.keys().cloned().collect();
    for table in tables {
        let draft = ctx.state.new_bindings.get(&table).cloned().unwrap_or_default();
        if let Ok((combo, command)) = check_draft(ctx.doc, &table, &draft)
            && ctx.add_binding(&table, &combo, &command)
        {
            ctx.state.new_bindings.remove(&table);
        }
    }
    ctx.doc.end_edit();
    invalid
}

/// Whether [`commit_typed_keys`] has something to store: a key combination typed into a field
/// that still has the focus (also an invalid one, which closing asks about), or a complete and
/// valid new binding that was not added yet. Changes nothing (it is checked after every frame,
/// see [`super::unsaved_input`]).
pub(crate) fn has_uncommitted_keys(doc: &Document, state: &widgets::UiState) -> bool {
    state.typed_keys.iter().any(|(key, (_, current))| state.buffers.get(key).is_some_and(|text| text != current))
        || state.new_bindings.iter().any(|(table, draft)| check_draft(doc, table, draft).is_ok())
}

/// The binding a "New binding" row would add (key combination as Tessera writes it, command), or
/// why it cannot be added yet.
pub(crate) fn check_draft(doc: &Document, table: &KeyPath, draft: &BindingDraft) -> Result<(String, String), String> {
    let keys = draft.keys.trim();
    if keys.is_empty() {
        return Err(s::NEW_BINDING_NEEDS_KEYS.to_owned());
    }
    let combo = parse_hotkey(keys).map_err(|e| format!("{keys}: {e}"))?;
    if doc.effective_value(&table.key(combo.clone())).is_some() {
        return Err(format!("{combo} is already bound; change that binding instead."));
    }
    let command = draft.command.trim();
    if command.is_empty() {
        return Err(s::NEW_BINDING_NEEDS_COMMAND.to_owned());
    }
    hotkeys::check_command(command)?;
    Ok((combo, command.to_owned()))
}

/// The "New binding" row: key combination, command and **Add binding**, which adds the binding
/// once both are valid (also with Enter in one of the fields).
fn new_binding_row(ui: &mut Ui, ctx: &mut Ctx<'_>, table: &KeyPath) {
    if ctx.locked(table) {
        return;
    }
    let mut draft = ctx.state.new_bindings.get(table).cloned().unwrap_or_default();
    let check = check_draft(ctx.doc, table, &draft);
    let mut add = false;
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(s::NEW_BINDING);
            let keys_ok = draft.keys.trim().is_empty() || parse_hotkey(&draft.keys).is_ok();
            let mut keys = widgets::field(&mut draft.keys)
                .hint_text(s::NEW_BINDING_KEYS)
                .desired_width(175.0)
                .font(egui::TextStyle::Monospace);
            if !keys_ok {
                keys = keys.text_color(widgets::error());
            }
            let keys = ui.add(keys);
            let current = draft.keys.clone();
            record_button(ui, ctx, CaptureTarget::NewBinding(table.clone()), &current);
            let command_ok = draft.command.trim().is_empty() || hotkeys::check_command(&draft.command).is_ok();
            let mut command = widgets::field(&mut draft.command)
                .hint_text("command, e.g. focus left")
                .desired_width(240.0)
                .font(egui::TextStyle::Monospace);
            if !command_ok {
                command = command.text_color(widgets::error());
            }
            let command = ui.add(command);
            if icons::icon_button(ui, true, Symbol::ChevronDown, s::CHOOSE_COMMAND_HINT, icons::SIZE_SMALL, true)
                .clicked()
            {
                ctx.state.palette = Some(PaletteTarget::NewBinding(table.clone()));
                ctx.state.palette_query.clear();
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let submitted = enter && (keys.lost_focus() || command.lost_focus());
            let button = ui.add_enabled(check.is_ok(), egui::Button::new(s::ADD_BINDING));
            let button = match &check {
                Err(reason) => button.on_disabled_hover_text(reason),
                Ok(_) => button,
            };
            add = button.clicked() || (submitted && check.is_ok());
        });
        // Why it cannot be added yet (always one line, so that the list below does not move).
        let line = match &check {
            Err(_) if draft == BindingDraft::default() => s::NEW_BINDING_HINT.to_owned(),
            Err(reason) => reason.clone(),
            Ok((combo, command)) => format!("Adds {combo} = \"{command}\" (Enter)."),
        };
        ui.add(egui::Label::new(RichText::new(line).small().weak()).truncate());
    });
    // A recorded combination and a chosen command are stored outside of this function (before
    // and after the pages are drawn), so the edited copy is the current draft.
    if add
        && let Ok((combo, command)) = check_draft(ctx.doc, table, &draft)
        && ctx.add_binding(table, &combo, &command)
    {
        draft = BindingDraft::default();
    }
    if draft == BindingDraft::default() {
        ctx.state.new_bindings.remove(table);
    } else {
        ctx.state.new_bindings.insert(table.clone(), draft);
    }
}

fn matches_filter(filter: &str, key: &str, value: &Value) -> bool {
    if filter.is_empty() {
        return true;
    }
    let f = filter.to_lowercase();
    key.to_lowercase().contains(&f) || crate::value::to_inline(value).to_lowercase().contains(&f)
}

/// An action of the "⋯" menu of a binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BindingAction {
    AddCommand,
    PerApp,
    SameEverywhere,
    Remove,
}

/// The "⋯" menu of the binding at `kp` with the value `value`. Removing appears once: as
/// "Remove binding" for a binding of the user file, as "Restore the default binding" when the
/// user file changes a binding of the machine defaults, and not at all for a binding of the
/// machine defaults (the file does not contain it).
pub(crate) fn binding_items(doc: &Document, kp: &KeyPath, value: &Value) -> Vec<MenuItem<BindingAction>> {
    let mut items = Vec::new();
    match hotkeys::binding_form(value) {
        Some(BindingForm::Always(commands)) => {
            if commands.len() <= 1 {
                items.push(MenuItem::new(BindingAction::AddCommand, s::ADD_COMMAND));
            }
            items.push(MenuItem::new(BindingAction::PerApp, s::PER_APP).hint(s::PER_APP_HINT));
        }
        Some(BindingForm::PerApp { default, .. }) => {
            let reason = default.is_none().then_some(s::SAME_EVERYWHERE_DISABLED);
            items.push(
                MenuItem::new(BindingAction::SameEverywhere, s::SAME_EVERYWHERE)
                    .hint(s::SAME_EVERYWHERE_HINT)
                    .disabled_if(reason),
            );
        }
        None => {}
    }
    if doc.source(kp) == Source::User {
        let item = match doc.inherited_value(kp) {
            None => MenuItem::new(BindingAction::Remove, s::REMOVE_BINDING),
            Some(default) => MenuItem::new(BindingAction::Remove, s::RESTORE_BINDING)
                .hint(format!("Use the binding of the machine defaults again: {}", value::display_short(default))),
        };
        items.push(if items.is_empty() { item } else { item.separated() });
    }
    items
}

fn apply_binding_action(ctx: &mut Ctx<'_>, kp: &KeyPath, value: &Value, action: BindingAction) {
    match (action, hotkeys::binding_form(value)) {
        (BindingAction::AddCommand, Some(BindingForm::Always(commands))) => {
            // A placeholder the user replaces (it is valid, so nothing turns red).
            let mut commands = commands;
            commands.push("retile".into());
            ctx.set(kp, hotkeys::actions_value(&commands));
        }
        (BindingAction::PerApp, Some(BindingForm::Always(commands))) => {
            let per_app = BindingForm::PerApp { default: Some(commands), apps: Vec::new() };
            ctx.set(kp, hotkeys::binding_value(&per_app));
            follow_binding(ctx, kp);
        }
        (BindingAction::SameEverywhere, Some(BindingForm::PerApp { default: Some(commands), .. })) => {
            ctx.set(kp, hotkeys::actions_value(&commands));
            follow_binding(ctx, kp);
        }
        (BindingAction::Remove, _) => ctx.reset(kp),
        _ => {}
    }
    ctx.doc.end_edit();
}

/// A binding of `hotkeys.bindings` that became one per application (or the same everywhere
/// again) moves to the other subpage: the page follows it there.
fn follow_binding(ctx: &mut Ctx<'_>, kp: &KeyPath) {
    if kp.parent().is_some_and(|t| t == KeyPath::parse("hotkeys.bindings")) {
        ctx.act(Action::Open(Page::Hotkeys, Some(kp.clone())));
    }
}

/// The bindings of a table (`hotkeys.bindings` or a mode's bindings) that `show` takes, and that
/// match the filter.
fn bindings(ui: &mut Ui, ctx: &mut Ctx<'_>, table: &KeyPath, show: Show) {
    let entries: Vec<(String, Value)> =
        binding_entries(ctx.doc, table).into_iter().filter(|(_, v)| show.shows(v)).collect();
    if entries.is_empty() {
        widgets::hint(ui, NO_BINDINGS);
        return;
    }
    let filter = ctx.state.hotkey_filter.clone();
    if !entries.iter().any(|(k, v)| matches_filter(&filter, k, v)) {
        widgets::hint(ui, NO_MATCHES);
        return;
    }
    egui::Grid::new((table, "bindings")).striped(true).num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
        for (key, value) in &entries {
            if !matches_filter(&filter, key, value) {
                continue;
            }
            let kp = table.key(key.clone());
            let locked = ctx.locked(&kp);
            // A binding of which the policy locks a part (e.g. the entry of one application)
            // can be edited, but not replaced, renamed or removed as a whole.
            let whole = !ctx.doc.has_locks_inside(&kp);
            // The key as the user file spells it (`Alt + H`), else as Tessera merges it.
            let written = ctx.doc.user_path(&kp).last_key().unwrap_or(key).to_owned();
            ui.add_enabled_ui(whole, |ui| {
                ui.horizontal(|ui| {
                    let resp = key_field(
                        ui,
                        ctx,
                        CaptureTarget::BindingKey(table.clone(), written.clone()),
                        &written,
                        &kp.key("#key"),
                    );
                    // A jump to the binding (search, problems, a move between the subpages).
                    ctx.take_highlight(&kp, &resp);
                });
            });
            ui.add_enabled_ui(!locked, |ui| binding_editor(ui, ctx, &kp, value));
            ui.horizontal(|ui| {
                widgets::status_icons(ui, ctx, &kp);
                let nested: Vec<String> =
                    ctx.doc.problems().under(&kp).filter(|p| p.path != kp).map(|p| p.message.clone()).collect();
                if !nested.is_empty() {
                    icons::show(ui, Symbol::OctagonX, icons::SIZE_SMALL, widgets::error())
                        .on_hover_text(nested.join("\n"));
                }
            });
            ui.add_enabled_ui(whole, |ui| {
                let items = binding_items(ctx.doc, &kp, value);
                if let Some(action) = widgets::menu(ui, &items) {
                    apply_binding_action(ctx, &kp, value, action);
                }
            });
            ui.end_row();
        }
    });
}

/// An action of the "⋯" menu of an application entry of a binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppAction {
    Remove,
}

/// The commands of one binding.
fn binding_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, kp: &KeyPath, value: &Value) {
    match hotkeys::binding_form(value) {
        Some(BindingForm::Always(_)) => generic::actions_editor(ui, ctx, kp, Some(value), false),
        Some(BindingForm::PerApp { default, apps }) => {
            ui.vertical(|ui| {
                let default_path = kp.key("default");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!ctx.locked(&default_path), |ui| {
                        ui.label("Other applications:");
                        let mut pass = default.is_none();
                        if widgets::checkbox(ui, &mut pass, "receive the key").changed() {
                            if pass {
                                ctx.reset(&default_path);
                            } else {
                                ctx.set(&default_path, Value::String("retile".into()));
                            }
                        }
                    });
                    widgets::status_icons(ui, ctx, &default_path);
                });
                if default.is_some() {
                    let current = ctx.value(&default_path);
                    ui.add_enabled_ui(!ctx.locked(&default_path), |ui| {
                        generic::actions_editor(ui, ctx, &default_path, current.as_ref(), true);
                    });
                }
                let apps_path = kp.key("apps");
                for (exe, entry) in &apps {
                    let ap = apps_path.key(exe.clone());
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!ctx.locked(&ap), |ui| {
                            ui.label(RichText::new(exe).monospace());
                            let mut pass = *entry == AppEntry::Pass;
                            if widgets::checkbox(ui, &mut pass, "receives the key").changed() {
                                ctx.set(
                                    &ap,
                                    if pass { Value::String("pass".into()) } else { Value::String("retile".into()) },
                                );
                            }
                            if let AppEntry::Run(_) = entry {
                                let current = ctx.value(&ap);
                                generic::actions_editor(ui, ctx, &ap, current.as_ref(), true);
                            }
                        });
                        widgets::status_icons(ui, ctx, &ap);
                        ui.add_enabled_ui(!ctx.locked(&ap), |ui| {
                            let items = [MenuItem::new(AppAction::Remove, format!("Remove the entry of {exe}"))];
                            if widgets::menu(ui, &items) == Some(AppAction::Remove) {
                                ctx.reset(&ap);
                            }
                        });
                    });
                }
                new_app_row(ui, ctx, &apps_path, &apps);
            });
        }
        None => widgets::edit_inline_toml(ui, ctx, kp, Some(value)),
    }
}

/// The applications a binding (whose entries are `apps`) can get an entry for: the executables
/// of the open windows that have none yet (names ignore case, like Tessera).
pub(crate) fn offered_apps(found: crate::choices::Choices, apps: &[(String, AppEntry)]) -> crate::choices::Choices {
    let items = found
        .items
        .into_iter()
        .filter(|c| c.value.as_str().is_none_or(|exe| !apps.iter().any(|(a, _)| a.eq_ignore_ascii_case(exe))))
        .collect();
    crate::choices::Choices { items, ..found }
}

/// The row that adds an application entry to the binding at `apps_path`: the executable, typed
/// or picked from the open windows (▾), and **Add**.
fn new_app_row(ui: &mut Ui, ctx: &mut Ctx<'_>, apps_path: &KeyPath, apps: &[(String, AppEntry)]) {
    let found = crate::choices::choices(crate::choices::Source::OpenExes, apps_path, &ctx.known());
    let offered = offered_apps(found, apps);
    ui.horizontal(|ui| {
        let name = ctx.state.new_keys.entry(apps_path.clone()).or_default();
        ui.add(widgets::field(name).hint_text("application.exe").desired_width(150.0));
        if let Some(Value::String(picked)) = widgets::suggestions(ui, (apps_path, "apps"), &offered) {
            *name = picked;
        }
        let name = name.trim().to_owned();
        let exists = apps.iter().any(|(a, _)| a.eq_ignore_ascii_case(&name));
        let reason = if name.is_empty() {
            Some("Type or pick an executable.")
        } else if exists {
            Some("This application has an entry already.")
        } else {
            None
        };
        let button = icons::button(ui, reason.is_none(), Symbol::Plus, s::ADD, true);
        if button.on_disabled_hover_text(reason.unwrap_or_default()).clicked() {
            ctx.set(&apps_path.key(name), Value::String("pass".into()));
            ctx.state.new_keys.remove(apps_path);
        }
    });
}

/// The mode a "New mode" row would add (name, key combination as Tessera writes it), or why it
/// cannot be added yet: a mode needs a name of its own and a valid combination that enters it
/// (without one it would be an error right away).
pub(crate) fn check_new_mode(doc: &Document, name: &str, keys: &str) -> Result<(String, String), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name for the mode.".to_owned());
    }
    let modes = KeyPath::parse("hotkeys.modes");
    if doc.effective_value(&modes.key(name)).is_some() {
        return Err(format!("A mode \"{name}\" exists already."));
    }
    let keys = keys.trim();
    if keys.is_empty() {
        return Err("Type or record the key combination that enters the mode.".to_owned());
    }
    let combo = parse_hotkey(keys).map_err(|e| format!("{keys}: {e}"))?;
    Ok((name.to_owned(), combo))
}

/// The table of a new mode entered with `combo` (left with Escape or Enter).
pub(crate) fn new_mode(combo: &str) -> Table {
    let mut t = Table::new();
    t.insert("enter".into(), Value::String(combo.to_owned()));
    t.insert("exit".into(), Value::Array(vec![Value::String("escape".into()), Value::String("enter".into())]));
    t
}

/// The "New mode" row: name, the key combination that enters it (typed or recorded) and
/// **Add mode**, which adds the mode once both are valid.
fn new_mode_row(ui: &mut Ui, ctx: &mut Ctx<'_>, modes_path: &KeyPath) {
    let name = ctx.state.new_keys.get(modes_path).cloned().unwrap_or_default();
    let keys = ctx.state.new_mode_keys.clone();
    let check = check_new_mode(ctx.doc, &name, &keys);
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("New mode:");
            let name = ctx.state.new_keys.entry(modes_path.clone()).or_default();
            ui.add(widgets::field(name).hint_text("name, e.g. resize").desired_width(150.0));
            ui.label("entered with");
            let keys_ok = keys.trim().is_empty() || parse_hotkey(&keys).is_ok();
            let mut edit = widgets::field(&mut ctx.state.new_mode_keys)
                .hint_text(s::NEW_BINDING_KEYS)
                .desired_width(175.0)
                .font(egui::TextStyle::Monospace);
            if !keys_ok {
                edit = edit.text_color(widgets::error());
            }
            ui.add(edit);
            record_button(ui, ctx, CaptureTarget::NewMode, &keys);
            let button = ui.add_enabled(check.is_ok(), egui::Button::new("Add mode"));
            let button = match &check {
                Err(reason) => button.on_disabled_hover_text(reason),
                Ok(_) => button,
            };
            if button.clicked()
                && let Ok((name, combo)) = &check
            {
                ctx.set(&modes_path.key(name.clone()), Value::Table(new_mode(combo)));
                ctx.doc.end_edit();
                ctx.state.new_keys.remove(modes_path);
                ctx.state.new_mode_keys.clear();
            }
        });
        let line = match &check {
            Err(_) if name.is_empty() && keys.is_empty() => {
                "Type a name and the key combination that enters the mode, then Add mode.".to_owned()
            }
            Err(reason) => reason.clone(),
            Ok((name, combo)) => {
                format!("Adds the mode \"{name}\", entered with {combo} and left with Escape or Enter.")
            }
        };
        ui.add(egui::Label::new(RichText::new(line).small().weak()).truncate());
    });
}

/// An action of the "⋯" menu of a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModeAction {
    Remove,
}

/// The settings and bindings of the mode at `mp`, in cards.
fn mode_body(ui: &mut Ui, ctx: &mut Ctx<'_>, mp: &KeyPath, locked: bool) {
    ui.add_enabled_ui(!locked, |ui| {
        kit::section_at(ui, ctx, mp, MODE_SECTION, None, |ui, ctx| mode_settings(ui, ctx, mp));
        let mode_bindings = mp.key("bindings");
        kit::section_title(ui, Some((ctx, &mode_bindings)), MODE_BINDINGS_SECTION, None);
        new_binding_row(ui, ctx, &mode_bindings);
        ui.add_space(theme::GAP_S);
        kit::card(ui, |ui| {
            filter_row(ui, ctx);
            bindings(ui, ctx, &mode_bindings, Show::All);
        });
    });
}

/// The keys that enter and leave the mode at `mp`, and whether it ends after one command.
fn mode_settings(ui: &mut Ui, ctx: &mut Ctx<'_>, mp: &KeyPath) {
    // Rows like those of the other pages (`enter` is required: it has the mark); neither has
    // **Reset** (a mode needs its key, and the exits are edited in the list).
    let opts = widgets::RowOpts { without_reset: true, ..widgets::RowOpts::default() };
    widgets::grid(ui, (mp, "mode"), |ui| {
        let enter_path = mp.key("enter");
        widgets::row_with(ui, ctx, &enter_path, "Enter with", opts, |ui, ctx| {
            let enter = ctx.value(&enter_path).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            key_field(ui, ctx, CaptureTarget::Value(enter_path.clone()), &enter, &enter_path);
        });
        widgets::row_with(ui, ctx, &mp.key("exit"), "Leave with", opts, |ui, ctx| {
            ui.vertical(|ui| {
                let exits = ctx.doc.own_items(&mp.key("exit"));
                let len = exits.len();
                for (i, e) in exits.iter().enumerate() {
                    let ep = mp.key("exit").index(i);
                    ui.horizontal(|ui| {
                        let text = e.as_str().unwrap_or_default().to_owned();
                        key_field(ui, ctx, CaptureTarget::Value(ep.clone()), &text, &ep);
                        widgets::problem_icon(ui, ctx, &ep);
                        if let Some(op) = widgets::element_menu(ui, i, len) {
                            widgets::apply_element_op(ctx, &mp.key("exit"), i, op);
                        }
                    });
                }
                if icons::button(ui, true, Symbol::Plus, s::ADD, true).clicked() {
                    ctx.insert(&mp.key("exit"), len, Value::String("escape".into()));
                }
            });
        });
    });
    generic::fields(ui, ctx, mp, &["oneshot"]);
}

/// Applies a recorded key combination.
pub(crate) fn apply_capture(ctx: &mut Ctx<'_>, capture: &Capture, combo: &str) {
    match &capture.target {
        CaptureTarget::BindingKey(table, old) => {
            if combo != old {
                ctx.rename(table, old, combo);
            }
        }
        // The new binding row is filled in; the binding is added with its command.
        CaptureTarget::NewBinding(table) => {
            ctx.state.new_bindings.entry(table.clone()).or_default().keys = combo.to_owned();
        }
        CaptureTarget::Value(path) => ctx.set(path, Value::String(combo.to_owned())),
        CaptureTarget::NewMode => combo.clone_into(&mut ctx.state.new_mode_keys),
    }
}

/// The window shown while a key combination is recorded.
pub(crate) fn capture_window(egui_ctx: &egui::Context, ctx: &mut Ctx<'_>) {
    let Some(capture) = ctx.state.capture.clone() else { return };
    // Read the key press of this frame and keep it away from the other widgets.
    let pressed = egui_ctx.input_mut(|i| {
        let found = i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => hotkeys::combo(*key, *modifiers, capture.win),
            egui::Event::Copy => hotkeys::combo(egui::Key::C, egui::Modifiers::CTRL, capture.win),
            egui::Event::Cut => hotkeys::combo(egui::Key::X, egui::Modifiers::CTRL, capture.win),
            _ => None,
        });
        if found.is_some() {
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        }
        found
    });
    if let Some(combo) = pressed {
        apply_capture(ctx, &capture, &combo);
        ctx.state.capture = None;
        return;
    }
    let mut open = true;
    egui::Window::new("Record hotkey")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .open(&mut open)
        .show(egui_ctx, |ui| {
            ui.label("Press the key combination now (with Ctrl, Alt and Shift as needed).");
            let mut win = capture.win;
            if widgets::checkbox(ui, &mut win, "Add the Windows key").changed()
                && let Some(c) = ctx.state.capture.as_mut()
            {
                c.win = win;
            }
            widgets::hint(ui, "The Windows key itself cannot be recorded; tick the box instead.");
            if ui.button(s::CANCEL).clicked() {
                ctx.state.capture = None;
            }
        });
    if !open {
        ctx.state.capture = None;
    }
}

/// The searchable list of commands; picking one fills the command field that opened it.
pub(crate) fn palette_window(egui_ctx: &egui::Context, ctx: &mut Ctx<'_>) {
    let Some(target) = ctx.state.palette.clone() else { return };
    let mut open = true;
    let mut picked: Option<String> = None;
    egui::Window::new("Commands").open(&mut open).default_size([520.0, 480.0]).show(egui_ctx, |ui| {
        ui.add(widgets::field(&mut ctx.state.palette_query).hint_text("search commands").desired_width(f32::INFINITY));
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut category = "";
            for spec in hotkeys::search(&ctx.state.palette_query) {
                if ctx.state.palette_query.is_empty() && spec.category != category {
                    category = spec.category;
                    ui.add_space(theme::GAP_S);
                    ui.label(RichText::new(category).strong());
                }
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(spec.name).monospace()).clicked() {
                        picked = Some(hotkeys::template(spec));
                    }
                    ui.label(RichText::new(spec.args).monospace().weak());
                });
                ui.label(RichText::new(crate::strings::neutral_help(spec.description).into_owned()).small());
            }
        });
    });
    if let Some(text) = picked {
        match target {
            PaletteTarget::Value(path) => {
                ctx.set(&path, Value::String(text));
                ctx.doc.end_edit();
            }
            PaletteTarget::NewBinding(table) => ctx.state.new_bindings.entry(table).or_default().command = text,
        }
        ctx.state.palette = None;
    } else if !open {
        ctx.state.palette = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::backend::config::{Layers, schema_json};
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};
    use crate::ui::widgets::{Action, Live, NoticeKind, UiState};

    fn doc_with(text: &str, layers: Layers) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(layers))
    }

    fn doc(text: &str) -> Document {
        doc_with(text, Layers::builtin_only())
    }

    /// Machine layers from the text of a defaults file or a policy file.
    fn machine(name: &str, defaults: Option<&str>, policy: Option<&str>) -> Layers {
        let dir = std::env::temp_dir().join(format!("tessera-settings-hotkeys-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: Option<&str>| {
            text.map(|t| {
                let f = dir.join(name);
                std::fs::write(&f, t).unwrap();
                f
            })
        };
        let (d, p) = (file("defaults.toml", defaults), file("policy.toml", policy));
        let layers = crate::backend::config::layers_from(d, p, &tessera_config::LoadOptions::unverified());
        let _ = std::fs::remove_dir_all(&dir);
        layers
    }

    /// Types `text` into a focused key combination field (what `key_field` records).
    fn typing(state: &mut UiState, field: &str, target: CaptureTarget, current: &str, text: &str) {
        let key = KeyPath::parse(field);
        state.buffers.insert(key.clone(), text.to_owned());
        state.typed_keys.insert(key, (target, current.to_owned()));
    }

    fn draft(keys: &str, command: &str) -> BindingDraft {
        BindingDraft { keys: keys.into(), command: command.into() }
    }

    /// P6-N19: a key combination typed into a field that still has the focus is stored before
    /// saving and closing (Ctrl+S saves it, closing asks about it); an invalid one stays in its
    /// field and is reported. A complete new binding is added; an incomplete one stays in its
    /// row and is not part of the configuration.
    #[test]
    fn typed_key_combinations_are_stored_before_saving() {
        let file = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";
        let mut d = doc(file);
        let mut state = UiState::default();
        let live = Live::default();
        let bindings = KeyPath::parse("hotkeys.bindings");
        typing(&mut state, "key-h", CaptureTarget::BindingKey(bindings.clone(), "alt+h".into()), "alt+h", "alt+j");
        state.new_bindings.insert(bindings.clone(), draft("Alt+K", "close"));
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(!commit_typed_keys(&mut ctx), "nothing invalid is left");
        assert!(d.is_dirty(), "the typed binding counts as unsaved");
        assert!(d.user_value(&bindings.key("alt+j")).is_some(), "renamed");
        assert_eq!(d.user_value(&bindings.key("alt+k")).and_then(Value::as_str), Some("close"), "added");
        assert!(!state.buffers.contains_key(&KeyPath::parse("key-h")), "the field shows the stored value");
        assert!(state.new_bindings.is_empty(), "the new binding row is empty again");
        assert!(state.actions.is_empty());
        // Committing again (or the field losing the focus) does not add it twice.
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(!commit_typed_keys(&mut ctx));
        assert!(state.actions.is_empty(), "no 'already bound' error");

        // An invalid combination stays in its field and is reported; an incomplete new binding
        // stays in its row.
        let mut d = doc(file);
        let mut state = UiState::default();
        typing(&mut state, "key-h", CaptureTarget::BindingKey(bindings.clone(), "alt+h".into()), "alt+h", "alt+");
        state.new_bindings.insert(bindings.clone(), draft("alt+u", ""));
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(commit_typed_keys(&mut ctx), "an invalid combination is left");
        assert_eq!(state.buffers.get(&KeyPath::parse("key-h")).map(String::as_str), Some("alt+"));
        assert!(state.typed_keys.contains_key(&KeyPath::parse("key-h")));
        assert!(matches!(state.actions.as_slice(), [Action::Notice(NoticeKind::Error, _)]));
        assert_eq!(state.new_bindings.get(&bindings), Some(&draft("alt+u", "")));
        assert!(!d.is_dirty(), "nothing incomplete is added");
    }

    /// The "New binding" row adds a binding only when the key combination and the command are
    /// valid, and never one with an empty command (which was an error right away).
    #[test]
    fn new_binding_needs_keys_and_a_valid_command() {
        let layers = machine("draft", None, Some("[hotkeys.bindings]\n\"alt+j\" = \"focus down\"\n"));
        let d = doc_with("[hotkeys.bindings]\n\"Alt + H\" = \"focus left\"\n", layers);
        let table = KeyPath::parse("hotkeys.bindings");
        let check = |keys: &str, command: &str| check_draft(&d, &table, &draft(keys, command));
        assert_eq!(check("", "close"), Err(s::NEW_BINDING_NEEDS_KEYS.to_owned()));
        assert!(check("alt+", "close").is_err(), "not a key combination");
        assert!(check("alt+h", "close").is_err_and(|e| e.contains("already bound")), "in another spelling");
        assert!(check("alt+j", "close").is_err_and(|e| e.contains("already bound")), "bound by the policy");
        assert_eq!(check("alt+u", "  "), Err(s::NEW_BINDING_NEEDS_COMMAND.to_owned()));
        assert!(check("alt+u", "no-such-command").is_err());
        assert_eq!(check(" Alt+U ", " focus right "), Ok(("alt+u".to_owned(), "focus right".to_owned())));
    }

    /// Adding from the row is one undo step and clears the row; recording fills the row
    /// instead of adding a binding without a command.
    #[test]
    fn adding_a_binding_from_the_row() {
        let mut d = doc("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let table = KeyPath::parse("hotkeys.bindings");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let capture = Capture { target: CaptureTarget::NewBinding(table.clone()), win: false };
        apply_capture(&mut ctx, &capture, "alt+u");
        assert!(!ctx.doc.is_dirty(), "recording adds nothing yet");
        assert_eq!(ctx.state.new_bindings.get(&table).map(|d| d.keys.as_str()), Some("alt+u"));
        ctx.state.new_bindings.entry(table.clone()).or_default().command = "close".into();
        assert!(!commit_typed_keys(&mut ctx));
        assert_eq!(d.user_value(&table.key("alt+u")).and_then(Value::as_str), Some("close"));
        assert!(d.undo());
        assert!(d.user_value(&table.key("alt+u")).is_none(), "one undo step");
        assert!(!d.is_dirty());
    }

    /// The "⋯" menu of a binding offers removing once, with a label that says what it does.
    #[test]
    fn binding_menus() {
        let layers =
            machine("menus", Some("[hotkeys.bindings]\n\"alt+j\" = \"focus down\"\n\"alt+k\" = \"focus up\"\n"), None);
        let d = doc_with(
            "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\"alt+k\" = \"close\"\n\n\
             [hotkeys.bindings.\"alt+p\"]\ndefault = \"retile\"\napps = { \"code.exe\" = \"pass\" }\n\n\
             [hotkeys.bindings.\"alt+q\"]\napps = { \"code.exe\" = \"close\" }\n",
            layers,
        );
        let table = KeyPath::parse("hotkeys.bindings");
        let labels = |key: &str| -> Vec<(String, bool)> {
            let kp = table.key(key);
            let value = d.effective_value(&kp).cloned().unwrap_or(Value::Boolean(false));
            binding_items(&d, &kp, &value).into_iter().map(|i| (i.label, i.disabled.is_none())).collect()
        };
        let enabled = |l: &str| (l.to_owned(), true);
        // Only in the user file: removing removes it.
        assert_eq!(labels("alt+h"), [enabled(s::ADD_COMMAND), enabled(s::PER_APP), enabled(s::REMOVE_BINDING)]);
        // Changes a binding of the machine defaults: removing restores that one.
        assert_eq!(labels("alt+k"), [enabled(s::ADD_COMMAND), enabled(s::PER_APP), enabled(s::RESTORE_BINDING)]);
        // Only in the machine defaults: nothing to remove from the file.
        assert_eq!(labels("alt+j"), [enabled(s::ADD_COMMAND), enabled(s::PER_APP)]);
        // Per application: back to one command, if there is one for the other applications.
        assert_eq!(labels("alt+p"), [enabled(s::SAME_EVERYWHERE), enabled(s::REMOVE_BINDING)]);
        assert_eq!(labels("alt+q"), [(s::SAME_EVERYWHERE.to_owned(), false), enabled(s::REMOVE_BINDING)]);
    }

    /// B14: a mode is added only with a name of its own and a valid combination that enters it
    /// (before, "Add mode" wrote `enter = ""`, an error right away); recording fills the row.
    #[test]
    fn a_new_mode_needs_a_name_and_a_key_combination() {
        let d = doc("[hotkeys.modes.resize]\nenter = \"alt+r\"\n");
        assert!(check_new_mode(&d, " ", "alt+m").is_err());
        assert!(check_new_mode(&d, "resize", "alt+m").is_err_and(|e| e.contains("exists already")));
        assert!(check_new_mode(&d, "move", "").is_err_and(|e| e.contains("key combination")));
        assert!(check_new_mode(&d, "move", "alt+").is_err());
        assert_eq!(check_new_mode(&d, " move ", "Alt+M"), Ok(("move".to_owned(), "alt+m".to_owned())));
        let t = new_mode("alt+m");
        assert_eq!(t.get("enter").and_then(Value::as_str), Some("alt+m"));
        let mut d = doc("");
        let mut state = UiState::default();
        let live = Live::default();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        apply_capture(&mut ctx, &Capture { target: CaptureTarget::NewMode, win: false }, "alt+shift+m");
        assert_eq!(ctx.state.new_mode_keys, "alt+shift+m");
        assert!(!ctx.doc.is_dirty(), "recording adds nothing yet");
        let mode = KeyPath::parse("hotkeys.modes.move");
        ctx.set(&mode, Value::Table(new_mode("alt+m")));
        let problems: Vec<String> = ctx.doc.problems().under(&mode).map(|p| p.message.clone()).collect();
        assert!(problems.is_empty(), "a new mode is valid: {problems:?}");
    }

    /// B13, B15: application entries offer the executables of the open windows that have no entry
    /// yet; the mode's ⋯ menu removes it. Rendering changes nothing.
    #[test]
    fn application_entries_and_modes_render() {
        let window = |exe: &str| crate::rules::OpenWindow {
            id: 1,
            exe: exe.into(),
            class: "C".into(),
            title: "T".into(),
            location: String::new(),
            monitor: None,
            workspace: None,
            floating: false,
        };
        let windows = vec![window("Code.exe"), window("firefox.exe")];
        let empty = toml::Table::new();
        let known = crate::choices::Known { windows: &windows, ..crate::choices::Known::config(&empty) };
        let path = KeyPath::parse("hotkeys.bindings.\"alt+p\".apps");
        let found = crate::choices::choices(crate::choices::Source::OpenExes, &path, &known);
        let offered = offered_apps(found, &[("code.exe".to_owned(), AppEntry::Pass)]);
        let values: Vec<&str> = offered.items.iter().filter_map(|c| c.value.as_str()).collect();
        assert_eq!(values, ["firefox.exe"], "code.exe has an entry (names ignore case)");
        let mut d = doc("[hotkeys.bindings.\"alt+p\"]\ndefault = \"retile\"\napps = { \"code.exe\" = \"pass\" }\n\
             [hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\nh = \"resize left\"\n");
        let live = Live { windows, ..Live::default() };
        let subs = [None, Some(Sub::of(BINDINGS)), Some(Sub::of(APPS)), Some(Sub::item(MODE, "resize"))];
        for sub in subs {
            let mut state = UiState { new_mode_keys: "alt+".into(), sub: sub.clone(), ..UiState::default() };
            state.new_keys.insert(KeyPath::parse("hotkeys.modes"), "move".into());
            let texts = crate::ui::test_support::render(&mut d, &mut state, &live, page);
            assert!(!d.is_dirty(), "{sub:?}: rendering changes nothing");
            assert_eq!(state.sub, sub, "the subpage stays open");
            let shows = |t: &str| texts.iter().any(|x| x == t);
            match sub.as_ref().map(|s| s.id) {
                None => assert!(shows(ENABLED_TITLE) && shows(APPS_TITLE) && shows("Mode \"resize\""), "{texts:?}"),
                Some(APPS) => assert!(shows("code.exe") && shows("alt+p"), "{texts:?}"),
                Some(BINDINGS) => assert!(!shows("alt+p"), "per application: on the other subpage: {texts:?}"),
                _ => assert!(shows("Enter with") && shows("h") && shows(MODE_BINDINGS_SECTION), "{texts:?}"),
            }
        }
    }

    /// Settings of a mode open its subpage; a binding opens the subpage of its kind (per
    /// application or not), also in another spelling of the key.
    #[test]
    fn locate_opens_the_subpage() {
        let d = doc("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\
             [hotkeys.bindings.\"alt+p\"]\ndefault = \"retile\"\napps = { \"code.exe\" = \"pass\" }\n\
             [hotkeys.modes.resize]\nenter = \"alt+r\"\n");
        let at = |k: &str| Page::Hotkeys.locate(&KeyPath::parse(k), &d);
        assert_eq!(at("hotkeys.bindings"), Some(Sub::of(BINDINGS)));
        assert_eq!(at("hotkeys.bindings.\"alt+h\""), Some(Sub::of(BINDINGS)));
        assert_eq!(at("hotkeys.bindings.\"alt+p\".apps.\"code.exe\""), Some(Sub::of(APPS)));
        assert_eq!(at("hotkeys.bindings.\"alt+p\".default"), Some(Sub::of(APPS)));
        assert_eq!(at("hotkeys.bindings.\"alt+z\""), Some(Sub::of(BINDINGS)), "a binding not there yet");
        assert_eq!(at("hotkeys.modes.resize.enter"), Some(Sub::item(MODE, "resize")));
        assert_eq!(at("hotkeys.modes.resize.bindings.h"), Some(Sub::item(MODE, "resize")));
        assert_eq!(at("hotkeys.modes"), None, "the modes are tiles of the page");
        assert_eq!(at("hotkeys.enabled"), None, "a switch tile of the page");
        assert_eq!(Page::Hotkeys.sub_title(&Sub::item(MODE, "resize"), &d), "Mode \"resize\"");
        assert_eq!(Page::Hotkeys.sub_title(&Sub::of(APPS), &d), APPS_TITLE);
    }

    /// The summaries of the tiles say what is there and mark what is not set; the switch tile
    /// writes `hotkeys.enabled`.
    #[test]
    fn summaries_and_the_switch() {
        let mut d = doc("[hotkeys.modes.resize]\nexit = [\"escape\"]\n");
        let mut state = UiState::default();
        let live = Live::default();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let parts = enabled_summary(&ctx);
        assert_eq!(parts, [kit::Part::unset("no bindings yet"), kit::Part::set("1 mode")]);
        let parts = mode_summary(&ctx, &KeyPath::parse("hotkeys.modes.resize"));
        assert!(parts.iter().all(|p| p.unset), "no key, no bindings: {parts:?}");
        assert_eq!(apps_summary(&[]), [kit::Part::unset("none")]);
        let e =
            [
                (
                    "alt+p".to_owned(),
                    toml::from_str::<Value>("x = { apps = { \"Code.exe\" = \"pass\" } }").unwrap()["x"].clone(),
                ),
                (
                    "alt+q".to_owned(),
                    toml::from_str::<Value>("x = { apps = { \"code.exe\" = \"close\", \"a.exe\" = \"pass\" } }")
                        .unwrap()["x"]
                        .clone(),
                ),
            ];
        let refs: Vec<&(String, Value)> = e.iter().collect();
        assert_eq!(apps_summary(&refs), [kit::Part::set("2 bindings"), kit::Part::set("Code.exe, a.exe")]);
        assert_eq!(bindings_summary(&refs, "none yet")[1], kit::Part::set("alt+p, alt+q"));
        // The switch tile: a click anywhere switches the built-in hotkeys off.
        use crate::ui::test_support::{frame, themed};
        let mut d = doc("");
        let egui_ctx = themed(egui::Theme::Dark);
        let draw = |d: &mut Document, state: &mut UiState, events: Vec<egui::Event>| {
            frame(&egui_ctx, events, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                page(ui, &mut ctx);
            })
        };
        let out = draw(&mut d, &mut state, Vec::new());
        let texts = crate::ui::test_support::drawn_texts(&out);
        let title = texts.iter().find(|(t, _, _)| t == ENABLED_TITLE).map(|(_, _, r)| *r).unwrap();
        let at = title.center();
        let click = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&mut d, &mut state, vec![egui::Event::PointerMoved(at), click(true), click(false)]);
        assert_eq!(d.user_value(&KeyPath::parse("hotkeys.enabled")), Some(&Value::Boolean(false)));
    }

    /// Making a binding differ per application moves it to the other subpage: the page follows.
    #[test]
    fn a_binding_made_per_application_is_followed() {
        let mut d = doc("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n[hotkeys.modes.m]\nenter = \"alt+m\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let kp = KeyPath::parse("hotkeys.bindings.\"alt+h\"");
        let value = ctx.value(&kp).unwrap();
        apply_binding_action(&mut ctx, &kp, &value, BindingAction::PerApp);
        assert!(matches!(ctx.state.actions.as_slice(), [Action::Open(Page::Hotkeys, Some(p))] if *p == kp));
        assert_eq!(Page::Hotkeys.locate(&kp, ctx.doc), Some(Sub::of(APPS)));
        // In a mode, all bindings are on the mode's subpage: nothing to follow.
        ctx.state.actions.clear();
        let mk = KeyPath::parse("hotkeys.modes.m.bindings.h");
        ctx.set(&mk, Value::String("close".into()));
        apply_binding_action(&mut ctx, &mk, &Value::String("close".into()), BindingAction::PerApp);
        assert!(ctx.state.actions.is_empty());
    }

    /// The subpage of a mode that is gone closes.
    #[test]
    fn the_subpage_of_a_removed_mode_closes() {
        let mut d = doc("");
        let mut state = UiState { sub: Some(Sub::item(MODE, "gone")), ..UiState::default() };
        crate::ui::test_support::show(&mut d, &mut state, &Live::default(), page);
        assert_eq!(state.sub, None);
    }

    #[test]
    fn filter() {
        let v = Value::String("focus left".into());
        assert!(matches_filter("", "alt+h", &v));
        assert!(matches_filter("ALT", "alt+h", &v));
        assert!(matches_filter("left", "alt+h", &v));
        assert!(!matches_filter("right", "alt+h", &v));
    }

    /// P6v12-N1, N3: the settings of a mode are rows of the field grid (32 px apart, like the
    /// other pages) and "Enter with" (required by the schema) has the required mark.
    #[test]
    fn mode_settings_are_field_rows_with_the_required_mark() {
        use crate::ui::test_support::{drawn_texts, frame, themed};
        let mut d = doc("[hotkeys.modes.resize]\nenter = \"alt+r\"\nexit = [\"escape\"]\n");
        let mut state = UiState::default();
        let live = Live::default();
        let egui_ctx = themed(egui::Theme::Dark);
        let mp = KeyPath::parse("hotkeys.modes.resize");
        let mut out = None;
        for _ in 0..3 {
            out = Some(frame(&egui_ctx, Vec::new(), |ui| {
                let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                mode_body(ui, &mut ctx, &mp, false);
            }));
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        let texts = drawn_texts(&out.unwrap());
        let at = |text: &str| texts.iter().find(|(t, _, _)| t == text).map(|(_, _, r)| *r).unwrap();
        let (enter, leave) = (at("Enter with"), at("Leave with"));
        let pitch = crate::ui::theme::ROW_HEIGHT + crate::ui::theme::ROW_GAP;
        assert!((leave.top() - enter.top() - pitch).abs() <= 1.0, "{enter:?} {leave:?}");
        let marks: Vec<_> = texts.iter().filter(|(t, _, _)| t == s::REQUIRED_MARK).collect();
        assert_eq!(marks.len(), 1, "only enter is required: {texts:?}");
        assert!((marks[0].2.center().y - enter.center().y).abs() < 8.0, "after Enter with");
        assert!(!texts.iter().any(|(t, _, _)| t == s::RESET), "no Reset for the key of a mode");
    }
}

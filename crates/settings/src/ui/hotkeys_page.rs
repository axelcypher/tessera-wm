//! Hotkeys: bindings (with key capture and per-application variants), binding modes and the
//! searchable command list.

use eframe::egui::{self, RichText, Ui};
use toml::{Table, Value};

use crate::backend::config::parse_hotkey;
use crate::hotkeys::{self, AppEntry, BindingForm};
use crate::keypath::KeyPath;
use crate::strings as s;

use super::generic;
use super::widgets::{self, Capture, CaptureTarget, Ctx};

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::heading(
        ui,
        s::PAGE_HOTKEYS,
        Some("Key combinations and the commands they run. Commands are checked with the same parser as the daemon."),
    );
    generic::fields(ui, ctx, &KeyPath::parse("hotkeys"), &["enabled"]);
    widgets::hint(
        ui,
        "Combinations that Tessera or another program already uses cannot be recorded while it runs (Windows delivers \
         them to that program); type them instead, e.g. win+alt+h.",
    );
    ui.horizontal(|ui| {
        ui.label("Filter:");
        ui.add(
            egui::TextEdit::singleline(&mut ctx.state.hotkey_filter).hint_text("key or command").desired_width(200.0),
        );
    });
    widgets::heading(ui, "Bindings", None);
    bindings(ui, ctx, &KeyPath::parse("hotkeys.bindings"));
    ui.separator();
    widgets::heading(
        ui,
        "Modes",
        Some("Modal sets of bindings (like i3/sway modes), e.g. a resize mode entered with alt+r."),
    );
    modes(ui, ctx);
}

/// A key combination field: typed text (renamed when it loses focus) and a record button.
fn key_field(ui: &mut Ui, ctx: &mut Ctx<'_>, target: CaptureTarget, current: &str, buffer_key: &KeyPath) {
    let mut text = ctx.state.buffers.get(buffer_key).cloned().unwrap_or_else(|| current.to_owned());
    let parsed = parse_hotkey(&text);
    let mut edit = egui::TextEdit::singleline(&mut text).desired_width(175.0).font(egui::TextStyle::Monospace);
    if parsed.is_err() {
        edit = edit.text_color(widgets::ERROR);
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
    let recording = ctx.state.capture.as_ref().is_some_and(|c| c.target == target);
    if ui.selectable_label(recording, "⏺").on_hover_text("Record: press the key combination").clicked() {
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
        (CaptureTarget::NewBinding(table), Ok(new)) => ctx.add_binding(table, &new),
        (CaptureTarget::Value(path), Ok(new)) => ctx.set(path, Value::String(new)),
    }
    true
}

/// Stores the key combinations typed into fields that still have the focus (their text is
/// otherwise stored when they lose it), before saving and before closing, so that Ctrl+S saves
/// them and closing asks about them. Returns whether a typed combination is left that is not
/// valid (it stays in its field; the error is shown).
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
    ctx.doc.end_edit();
    invalid
}

fn matches_filter(filter: &str, key: &str, value: &Value) -> bool {
    if filter.is_empty() {
        return true;
    }
    let f = filter.to_lowercase();
    key.to_lowercase().contains(&f) || crate::value::to_inline(value).to_lowercase().contains(&f)
}

/// The bindings of a table (`hotkeys.bindings` or a mode's bindings).
fn bindings(ui: &mut Ui, ctx: &mut Ctx<'_>, table: &KeyPath) {
    let entries: Vec<(String, Value)> = ctx
        .doc
        .effective_value(table)
        .and_then(Value::as_table)
        .map(|t| t.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let filter = ctx.state.hotkey_filter.clone();
    let table_locked = ctx.locked(table);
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
                    key_field(
                        ui,
                        ctx,
                        CaptureTarget::BindingKey(table.clone(), written.clone()),
                        &written,
                        &kp.key("#key"),
                    );
                });
            });
            ui.add_enabled_ui(!locked, |ui| binding_editor(ui, ctx, &kp, value));
            ui.add_enabled_ui(whole, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("🗑").on_hover_text(s::REMOVE_HINT).clicked() {
                        ctx.reset(&kp);
                    }
                    match hotkeys::binding_form(value) {
                        Some(BindingForm::Always(commands)) => {
                            if ui.small_button("per app").on_hover_text("Different commands per application").clicked()
                            {
                                let per_app = BindingForm::PerApp { default: Some(commands), apps: Vec::new() };
                                ctx.set(&kp, hotkeys::binding_value(&per_app));
                            }
                        }
                        Some(BindingForm::PerApp { default, .. }) => {
                            let button =
                                ui.add_enabled(default.is_some(), egui::Button::new("same everywhere").small());
                            let button = button
                                .on_hover_text("Drop the application specific entries")
                                .on_disabled_hover_text("Set a command for the other applications first");
                            if button.clicked()
                                && let Some(commands) = default
                            {
                                ctx.set(&kp, hotkeys::actions_value(&commands));
                            }
                        }
                        None => {}
                    }
                });
            });
            ui.horizontal(|ui| {
                widgets::status(ui, ctx, &kp);
                let nested: Vec<String> =
                    ctx.doc.problems().under(&kp).filter(|p| p.path != kp).map(|p| p.message.clone()).collect();
                if !nested.is_empty() {
                    ui.label(RichText::new("⛔").color(widgets::ERROR)).on_hover_text(nested.join("\n"));
                }
            });
            ui.end_row();
        }
    });
    if table_locked {
        return;
    }
    ui.horizontal(|ui| {
        ui.label("New binding:");
        key_field(ui, ctx, CaptureTarget::NewBinding(table.clone()), "", &table.key("#new"));
    });
}

/// The commands of one binding.
fn binding_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, kp: &KeyPath, value: &Value) {
    match hotkeys::binding_form(value) {
        Some(BindingForm::Always(_)) => generic::actions_editor(ui, ctx, kp, Some(value)),
        Some(BindingForm::PerApp { default, apps }) => {
            ui.vertical(|ui| {
                let default_path = kp.key("default");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!ctx.locked(&default_path), |ui| {
                        ui.label("Other applications:");
                        let mut pass = default.is_none();
                        if ui.checkbox(&mut pass, "receive the key").changed() {
                            if pass {
                                ctx.reset(&default_path);
                            } else {
                                ctx.set(&default_path, Value::String("retile".into()));
                            }
                        }
                    });
                    widgets::status(ui, ctx, &default_path);
                });
                if default.is_some() {
                    let current = ctx.value(&default_path);
                    ui.add_enabled_ui(!ctx.locked(&default_path), |ui| {
                        generic::actions_editor(ui, ctx, &default_path, current.as_ref());
                    });
                }
                let apps_path = kp.key("apps");
                for (exe, entry) in &apps {
                    let ap = apps_path.key(exe.clone());
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!ctx.locked(&ap), |ui| {
                            ui.label(RichText::new(exe).monospace());
                            let mut pass = *entry == AppEntry::Pass;
                            if ui.checkbox(&mut pass, "receives the key").changed() {
                                ctx.set(
                                    &ap,
                                    if pass { Value::String("pass".into()) } else { Value::String("retile".into()) },
                                );
                            }
                            if let AppEntry::Run(_) = entry {
                                let current = ctx.value(&ap);
                                generic::actions_editor(ui, ctx, &ap, current.as_ref());
                            }
                            if ui.small_button("🗑").on_hover_text(s::REMOVE_HINT).clicked() {
                                ctx.reset(&ap);
                            }
                        });
                        widgets::status(ui, ctx, &ap);
                    });
                }
                ui.horizontal(|ui| {
                    let name = ctx.state.new_keys.entry(apps_path.clone()).or_default();
                    ui.add(egui::TextEdit::singleline(name).hint_text("application.exe").desired_width(150.0));
                    let name = name.trim().to_owned();
                    if ui.add_enabled(!name.is_empty(), egui::Button::new(s::ADD)).clicked() {
                        ctx.set(&apps_path.key(name), Value::String("pass".into()));
                        ctx.state.new_keys.remove(&apps_path);
                    }
                });
            });
        }
        None => widgets::edit_inline_toml(ui, ctx, kp, Some(value)),
    }
}

fn modes(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let modes_path = KeyPath::parse("hotkeys.modes");
    let names: Vec<String> = ctx
        .doc
        .effective_value(&modes_path)
        .and_then(Value::as_table)
        .map(|t| t.keys().cloned().collect())
        .unwrap_or_default();
    for name in &names {
        let mp = modes_path.key(name.clone());
        let locked = ctx.locked(&mp);
        egui::CollapsingHeader::new(RichText::new(format!("Mode \"{name}\"")).strong()).id_salt(&mp).show(ui, |ui| {
            ui.add_enabled_ui(!locked, |ui| {
                egui::Grid::new((&mp, "mode")).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("Enter with");
                    ui.horizontal(|ui| {
                        let enter =
                            ctx.value(&mp.key("enter")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
                        key_field(ui, ctx, CaptureTarget::Value(mp.key("enter")), &enter, &mp.key("enter"));
                        widgets::problem_icon(ui, ctx, &mp.key("enter"));
                    });
                    ui.end_row();
                    ui.label("Leave with");
                    ui.vertical(|ui| {
                        let exits = ctx.doc.own_items(&mp.key("exit"));
                        let len = exits.len();
                        for (i, e) in exits.iter().enumerate() {
                            let ep = mp.key("exit").index(i);
                            ui.horizontal(|ui| {
                                let text = e.as_str().unwrap_or_default().to_owned();
                                key_field(ui, ctx, CaptureTarget::Value(ep.clone()), &text, &ep);
                                if let Some(op) = widgets::element_buttons(ui, i, len) {
                                    widgets::apply_element_op(ctx, &mp.key("exit"), i, op);
                                }
                                widgets::problem_icon(ui, ctx, &ep);
                            });
                        }
                        if ui.small_button(s::ADD).clicked() {
                            ctx.insert(&mp.key("exit"), len, Value::String("escape".into()));
                        }
                    });
                    ui.end_row();
                });
                generic::fields(ui, ctx, &mp, &["oneshot"]);
                ui.label(RichText::new("Bindings in this mode").strong());
                bindings(ui, ctx, &mp.key("bindings"));
                if ui.button(format!("🗑 Remove mode \"{name}\"")).clicked() {
                    ctx.reset(&mp);
                }
            });
        });
    }
    if ctx.locked(&modes_path) {
        return;
    }
    ui.horizontal(|ui| {
        let name = ctx.state.new_keys.entry(modes_path.clone()).or_default();
        ui.add(egui::TextEdit::singleline(name).hint_text("new mode name").desired_width(150.0));
        let name = name.trim().to_owned();
        if ui.add_enabled(!name.is_empty() && !names.contains(&name), egui::Button::new(s::ADD)).clicked() {
            let mut t = Table::new();
            t.insert("enter".into(), Value::String(String::new()));
            t.insert("exit".into(), Value::Array(vec![Value::String("escape".into()), Value::String("enter".into())]));
            ctx.set(&modes_path.key(name), Value::Table(t));
            ctx.state.new_keys.remove(&modes_path);
        }
    });
}

/// Applies a recorded key combination. Returns `true` when the capture is finished.
pub(crate) fn apply_capture(ctx: &mut Ctx<'_>, capture: &Capture, combo: &str) {
    match &capture.target {
        CaptureTarget::BindingKey(table, old) => {
            if combo != old {
                ctx.rename(table, old, combo);
            }
        }
        CaptureTarget::NewBinding(table) => ctx.add_binding(table, combo),
        CaptureTarget::Value(path) => ctx.set(path, Value::String(combo.to_owned())),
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
            if ui.checkbox(&mut win, "Add the Windows key").changed()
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
        ui.add(
            egui::TextEdit::singleline(&mut ctx.state.palette_query)
                .hint_text("search commands")
                .desired_width(f32::INFINITY),
        );
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut category = "";
            for spec in hotkeys::search(&ctx.state.palette_query) {
                if ctx.state.palette_query.is_empty() && spec.category != category {
                    category = spec.category;
                    ui.add_space(4.0);
                    ui.label(RichText::new(category).strong());
                }
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(spec.name).monospace()).clicked() {
                        picked = Some(hotkeys::template(spec));
                    }
                    ui.label(RichText::new(spec.args).monospace().weak());
                });
                ui.label(RichText::new(spec.description).small());
            }
        });
    });
    if let Some(text) = picked {
        ctx.set(&target, Value::String(text));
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

    fn doc(text: &str) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
    }

    /// Types `text` into a focused key combination field (what `key_field` records).
    fn typing(state: &mut UiState, field: &str, target: CaptureTarget, current: &str, text: &str) {
        let key = KeyPath::parse(field);
        state.buffers.insert(key.clone(), text.to_owned());
        state.typed_keys.insert(key, (target, current.to_owned()));
    }

    /// P6-N19: a key combination typed into a field that still has the focus is stored before
    /// saving and closing (Ctrl+S saves it, closing asks about it); an invalid one stays in its
    /// field and is reported.
    #[test]
    fn typed_key_combinations_are_stored_before_saving() {
        let file = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";
        let mut d = doc(file);
        let mut state = UiState::default();
        let live = Live::default();
        let bindings = KeyPath::parse("hotkeys.bindings");
        typing(&mut state, "new-binding", CaptureTarget::NewBinding(bindings.clone()), "", "alt+k");
        typing(&mut state, "key-h", CaptureTarget::BindingKey(bindings.clone(), "alt+h".into()), "alt+h", "alt+h");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(!commit_typed_keys(&mut ctx), "nothing invalid is left");
        assert!(d.is_dirty(), "the typed binding counts as unsaved");
        assert!(d.user_value(&bindings.key("alt+k")).is_some());
        assert!(d.user_value(&bindings.key("alt+h")).is_some(), "an unchanged field changes nothing");
        assert!(!state.buffers.contains_key(&KeyPath::parse("new-binding")), "the field shows the stored value");
        assert!(state.actions.is_empty());
        // Committing again (or the field losing the focus) does not add it twice.
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(!commit_typed_keys(&mut ctx));
        assert!(state.actions.is_empty(), "no 'already bound' error");

        let mut d = doc(file);
        let mut state = UiState::default();
        typing(&mut state, "new-binding", CaptureTarget::NewBinding(bindings), "", "alt+");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(commit_typed_keys(&mut ctx), "an invalid combination is left");
        assert_eq!(state.buffers.get(&KeyPath::parse("new-binding")).map(String::as_str), Some("alt+"));
        assert!(state.typed_keys.contains_key(&KeyPath::parse("new-binding")));
        assert!(matches!(state.actions.as_slice(), [Action::Notice(NoticeKind::Error, _)]));
        assert!(!d.is_dirty());
    }

    #[test]
    fn filter() {
        let v = Value::String("focus left".into());
        assert!(matches_filter("", "alt+h", &v));
        assert!(matches_filter("ALT", "alt+h", &v));
        assert!(matches_filter("left", "alt+h", &v));
        assert!(!matches_filter("right", "alt+h", &v));
    }
}

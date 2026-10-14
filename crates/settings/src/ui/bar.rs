//! The status bar: appearance, the monitors that show it, the widgets in the left, center and
//! right sections and the options of each widget.

use eframe::egui::{self, RichText, Ui};
use toml::Value;

use crate::keypath::KeyPath;
use crate::strings as s;

use super::generic;
use super::widgets::{self, Ctx};

const SECTIONS: [(&str, &str); 3] = [("left", "Left"), ("center", "Center"), ("right", "Right")];

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::heading(
        ui,
        s::PAGE_BAR,
        Some("The built-in status bar (tessera-bar). See docs/bar.md for the widget formats."),
    );
    let bar = KeyPath::parse("bar");
    generic::fields(ui, ctx, &bar, &["enabled", "position", "height"]);
    monitors(ui, ctx);
    ui.separator();
    widgets::heading(
        ui,
        "Widgets",
        Some("Click a widget to edit its options. Built-in widget names need no definition."),
    );
    layout(ui, ctx);
    ui.separator();
    widget_options(ui, ctx);
    ui.separator();
    egui::CollapsingHeader::new(RichText::new("Appearance").strong()).id_salt("bar-appearance").show(ui, |ui| {
        generic::section(
            ui,
            ctx,
            &bar,
            &["enabled", "position", "height", "monitors", "left", "center", "right", "widgets"],
        );
    });
}

fn monitors(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = KeyPath::parse("bar.monitors");
    let current = ctx.value(&path).unwrap_or(Value::String("all".into()));
    let count = ctx.live.snapshot.as_ref().map_or(3, |s| s.monitors.len().max(1));
    widgets::grid(ui, "bar-monitors", |ui| {
        widgets::row(ui, ctx, &path, "Monitors", Some("Which monitors show a bar."), |ui, ctx| {
            ui.horizontal(|ui| {
                for keyword in ["all", "primary"] {
                    if ui.radio(current.as_str() == Some(keyword), keyword).clicked() {
                        ctx.set(&path, Value::String(keyword.into()));
                    }
                }
                let list: Vec<i64> =
                    current.as_array().map(|a| a.iter().filter_map(Value::as_integer).collect()).unwrap_or_default();
                if ui.radio(current.is_array(), "selected:").clicked() && !current.is_array() {
                    ctx.set(&path, Value::Array(vec![Value::Integer(0)]));
                }
                if current.is_array() {
                    let names: Vec<String> = ctx
                        .live
                        .snapshot
                        .as_ref()
                        .map(|s| {
                            s.monitors
                                .iter()
                                .map(|m| format!("{} {}", m.index, m.alias.as_deref().unwrap_or(&m.name)))
                                .collect()
                        })
                        .unwrap_or_default();
                    for i in 0..count.max(list.iter().map(|v| usize::try_from(*v).unwrap_or(0) + 1).max().unwrap_or(0))
                    {
                        let index = i64::try_from(i).unwrap_or(0);
                        let mut on = list.contains(&index);
                        let label = names.get(i).cloned().unwrap_or_else(|| i.to_string());
                        if ui.checkbox(&mut on, label).changed() {
                            let mut new: Vec<i64> = list.iter().copied().filter(|v| *v != index).collect();
                            if on {
                                new.push(index);
                                new.sort_unstable();
                            }
                            ctx.set(&path, Value::Array(new.into_iter().map(Value::Integer).collect()));
                        }
                    }
                }
            });
        });
    });
}

/// Built-in widget kinds (from the schema) and widgets defined in `[bar.widgets]`.
fn available_widgets(ctx: &Ctx<'_>) -> Vec<String> {
    let schema = ctx.doc.schema_arc();
    let mut out: Vec<String> = schema
        .node_at(&KeyPath::parse("bar.widgets.x.type"), None)
        .map(|n| generic::enum_options(ctx, n).into_iter().map(|(v, _)| v).collect())
        .unwrap_or_default();
    for name in ctx
        .doc
        .effective()
        .get("bar")
        .and_then(|b| b.get("widgets"))
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .map(|(k, _)| k)
    {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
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
                        if c > 0
                            && ui.small_button("◀").on_hover_text(format!("Move to {}", SECTIONS[c - 1].1)).clicked()
                        {
                            move_between(ctx, i, name, key, SECTIONS[c - 1].0);
                        }
                        if c < 2
                            && ui.small_button("▶").on_hover_text(format!("Move to {}", SECTIONS[c + 1].1)).clicked()
                        {
                            move_between(ctx, i, name, key, SECTIONS[c + 1].0);
                        }
                        if let Some(op) = widgets::element_buttons(ui, i, len) {
                            widgets::apply_element_op(ctx, &path, i, op);
                        }
                        widgets::problem_icon(ui, ctx, &path.index(i));
                    });
                }
                egui::ComboBox::from_id_salt((&path, "add")).selected_text(s::ADD).show_ui(ui, |ui| {
                    for name in &available {
                        if ui.selectable_label(false, name).clicked() {
                            ctx.insert(&path, len, Value::String(name.clone()));
                        }
                    }
                });
            });
        }
    });
}

fn move_between(ctx: &mut Ctx<'_>, index: usize, name: &str, from: &str, to: &str) {
    let bar = KeyPath::parse("bar");
    let target_len = ctx.doc.own_items(&bar.key(to)).len();
    ctx.remove(&bar.key(from), index);
    ctx.insert(&bar.key(to), target_len, Value::String(name.to_owned()));
}

fn widget_options(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let widgets_path = KeyPath::parse("bar.widgets");
    ui.horizontal(|ui| {
        ui.strong("New custom widget:");
        let name = ctx.state.new_keys.entry(widgets_path.clone()).or_default();
        ui.add(egui::TextEdit::singleline(name).hint_text("name, e.g. weather").desired_width(150.0));
        let name = name.trim().to_owned();
        let exists = ctx.doc.effective_value(&widgets_path.key(name.clone())).is_some();
        if ui.add_enabled(!name.is_empty() && !exists, egui::Button::new(s::ADD)).clicked() {
            ctx.set(&widgets_path.key(name.clone()).key("type"), Value::String("custom".into()));
            let right = KeyPath::parse("bar.right");
            let len = ctx.doc.own_items(&right).len();
            ctx.insert(&right, len, Value::String(name.clone()));
            ctx.state.bar_widget = Some(name);
            ctx.state.new_keys.remove(&widgets_path);
        }
    });
    let Some(selected) = ctx.state.bar_widget.clone() else {
        widgets::hint(ui, "Select a widget above to edit its options.");
        return;
    };
    let wp = widgets_path.key(selected.clone());
    let kind = ctx
        .value(&wp.key("type"))
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{selected} (built-in)"));
    widgets::heading(
        ui,
        &format!("Widget \"{selected}\""),
        Some(&format!("Type: {kind}. Empty options use the widget's defaults.")),
    );
    generic::section(ui, ctx, &wp, &[]);
    if ctx.doc.user_value(&wp).is_some() && ui.button("🗑 Remove this widget's options").clicked() {
        ctx.reset(&wp);
    }
}

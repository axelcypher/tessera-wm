//! Monitors & workspaces: the monitors connected right now (from the daemon), the default
//! workspace names and the `[[monitors]]` entries with their workspaces.

use eframe::egui::{self, RichText, Ui};
use toml::{Table, Value};

use crate::keypath::KeyPath;
use crate::strings as s;
use crate::worker::Job;

use super::generic;
use super::widgets::{self, Action, Ctx};

fn monitors_path() -> KeyPath {
    KeyPath::parse("monitors")
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(
        ui,
        s::PAGE_MONITORS,
        Some(
            "Monitors are numbered left to right. A [[monitors]] entry gives a monitor its own workspaces; it is matched by index, device id, model name or serial number.",
        ),
    );
    connected(ui, ctx);
    ui.add_space(6.0);
    widgets::section_title(
        ui,
        "Default workspaces",
        Some("Workspace names for monitors without a [[monitors]] entry."),
    );
    generic::field(ui, ctx, &KeyPath::parse("general.default_workspaces"));
    ui.add_space(14.0);
    configured(ui, ctx);
}

fn connected(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Connected monitors").strong().size(widgets::SECTION_SIZE));
        if ui.small_button(s::REFRESH).clicked() {
            ctx.act(Action::Job(Job::FetchState));
        }
        if ctx.live.snapshot_pending {
            ui.spinner();
        }
    });
    let Some(snapshot) = &ctx.live.snapshot else {
        widgets::hint(ui, ctx.live.snapshot_error.as_deref().unwrap_or(s::NEEDS_DAEMON));
        return;
    };
    egui::Grid::new("live-monitors").striped(true).num_columns(6).spacing([12.0, 4.0]).show(ui, |ui| {
        for h in ["#", "Name", "Configured as", "Device id", "Resolution", "Workspaces"] {
            ui.strong(h);
        }
        ui.end_row();
        for m in &snapshot.monitors {
            ui.label(m.index.to_string());
            ui.label(&m.name);
            ui.label(m.alias.as_deref().unwrap_or("—"));
            ui.label(RichText::new(&m.id).monospace().small());
            ui.label(format!("{}×{} @ {}%", m.rect.width, m.rect.height, m.dpi * 100 / 96));
            let names: Vec<&str> = m.workspaces.iter().map(|w| w.name.as_str()).collect();
            ui.label(names.join(", "));
            ui.end_row();
        }
    });
}

fn match_summary(m: &Value) -> String {
    let Some(t) = m.get("match").and_then(Value::as_table) else { return "matched by position".into() };
    let parts: Vec<String> = t.iter().map(|(k, v)| format!("{k} {}", crate::value::display_short(v))).collect();
    if parts.is_empty() { "matched by position".into() } else { parts.join(", ") }
}

fn configured(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = monitors_path();
    let own = ctx.doc.own_items(&path);
    let locked = ctx.locked(&path);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Configured monitors ([[monitors]])").strong().size(widgets::SECTION_SIZE));
        widgets::status(ui, ctx, &path);
    });
    if own.is_empty() {
        widgets::hint(ui, "No monitor has its own configuration; every monitor uses the default workspaces.");
    }
    let len = own.len();
    for (i, m) in own.iter().enumerate() {
        let p = path.index(i);
        let name = m.get("name").and_then(Value::as_str).unwrap_or("unnamed");
        let mut title = RichText::new(format!("Monitor entry {}: {name} — {}", i + 1, match_summary(m))).strong();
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
                let items = widgets::element_items(i, len, "Remove this monitor entry");
                ui.add_enabled_ui(!locked, |ui| widgets::menu(ui, &items)).inner
            },
            |ui, ctx| {
                ui.add_enabled_ui(!locked, |ui| monitor_entry(ui, ctx, &p));
            },
        );
        if let Some(op) = op {
            widgets::apply_element_op(ctx, &path, i, op);
        }
    }
    // Names of all configured monitors (also those the policy adds): new entries get other names.
    let mut taken: Vec<String> = ctx
        .value(&path)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();
    ui.add_enabled_ui(!locked, |ui| {
        ui.horizontal(|ui| {
            if ui.button(format!("{} monitor", s::ADD)).clicked() {
                let mut ws = Table::new();
                ws.insert("name".into(), Value::String(format!("{}", len * 10 + 1)));
                let mut t = Table::new();
                t.insert("name".into(), Value::String(unique_name(&format!("monitor-{}", len + 1), &taken)));
                t.insert("workspaces".into(), Value::Array(vec![Value::Table(ws)]));
                ctx.insert(&path, len, Value::Table(t));
            }
            let live: Vec<(String, String)> = ctx
                .live
                .snapshot
                .as_ref()
                .map(|s| {
                    s.monitors
                        .iter()
                        .map(|m| (m.id.clone(), m.alias.clone().unwrap_or_else(|| m.name.clone())))
                        .collect()
                })
                .unwrap_or_default();
            let unmatched: Vec<&(String, String)> = live
                .iter()
                .filter(|(id, _)| {
                    !own.iter().any(|m| m.get("match").and_then(|x| x.get("id")).and_then(Value::as_str) == Some(id))
                })
                .collect();
            if !unmatched.is_empty()
                && ui
                    .button("Add the connected monitors")
                    .on_hover_text("One entry per connected monitor that has none yet, matched by device id")
                    .clicked()
            {
                for (n, (id, label)) in unmatched.iter().enumerate() {
                    // Identical models get distinct names (`dell-u2720q`, `dell-u2720q-2`).
                    let name = unique_name(&slug(label, len + n), &taken);
                    taken.push(name.clone());
                    let mut t = Table::new();
                    t.insert("name".into(), Value::String(name));
                    let mut m = Table::new();
                    m.insert("id".into(), Value::String(id.clone()));
                    t.insert("match".into(), Value::Table(m));
                    let names: Vec<Value> = (1..=3).map(|w| Value::String(format!("{}", (len + n) * 10 + w))).collect();
                    t.insert(
                        "workspaces".into(),
                        Value::Array(
                            names
                                .into_iter()
                                .map(|n| {
                                    let mut ws = Table::new();
                                    ws.insert("name".into(), n);
                                    Value::Table(ws)
                                })
                                .collect(),
                        ),
                    );
                    ctx.insert(&path, len + n, Value::Table(t));
                }
            }
        });
    });
    widgets::appended_note(ui, ctx, &path, match_summary);
}

/// A monitor alias from its display name (`DELL U2720Q` → `dell-u2720q`).
fn slug(label: &str, index: usize) -> String {
    let s: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() { format!("monitor-{}", index + 1) } else { s }
}

/// `base`, or `base-2`, `base-3`, ... if that name is taken (monitor names are compared without
/// regard to case, like the validation does).
fn unique_name(base: &str, taken: &[String]) -> String {
    let free = |name: &str| !taken.iter().any(|t| t.eq_ignore_ascii_case(name));
    if free(base) {
        return base.to_owned();
    }
    (2..).map(|n| format!("{base}-{n}")).find(|name| free(name)).unwrap_or_else(|| base.to_owned())
}

fn monitor_entry(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath) {
    generic::fields(ui, ctx, p, &["name"]);
    ui.horizontal(|ui| {
        ui.label("Which monitor:");
        let live: Vec<(String, String, usize)> = ctx
            .live
            .snapshot
            .as_ref()
            .map(|s| s.monitors.iter().map(|m| (m.id.clone(), m.name.clone(), m.index)).collect())
            .unwrap_or_default();
        egui::ComboBox::from_id_salt((p, "pick")).selected_text("Use a connected monitor…").show_ui(ui, |ui| {
            for (id, name, index) in &live {
                if ui.selectable_label(false, format!("{index}: {name}")).on_hover_text(id).clicked() {
                    let mut m = Table::new();
                    m.insert("id".into(), Value::String(id.clone()));
                    ctx.set(&p.key("match"), Value::Table(m));
                }
            }
            if live.is_empty() {
                ui.label(s::NEEDS_DAEMON);
            }
        });
    });
    ui.label(RichText::new("Matched by (all given criteria must match; none = position in the list):").weak());
    generic::section(ui, ctx, &p.key("match"), &[]);
    generic::fields(ui, ctx, p, &["work_area_offset"]);
    workspaces(ui, ctx, &p.key("workspaces"));
}

fn workspaces(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
    ui.strong("Workspaces");
    let own = ctx.doc.own_items(path);
    let len = own.len();
    let schema = ctx.doc.schema_arc();
    let layout_node = schema.node_at(&path.index(0).key("layout"), None);
    let mut layouts = layout_node.map(|n| generic::enum_options(ctx, n)).unwrap_or_default();
    layouts.insert(0, (s::DEFAULT_SUFFIX.to_owned(), Some("Use [layout] default".to_owned())));
    egui::Grid::new((path, "ws")).num_columns(7).spacing([10.0, 4.0]).show(ui, |ui| {
        for h in ["Name", "Layout", "Tiling", "Container padding", "Workspace padding", "", ""] {
            ui.label(RichText::new(h).weak());
        }
        ui.end_row();
        for i in 0..len {
            let w = path.index(i);
            let name = ctx.value(&w.key("name")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            widgets::edit_string(ui, ctx, &w.key("name"), &name, "name");
            let layout = ctx.value(&w.key("layout")).and_then(|v| v.as_str().map(str::to_owned));
            let shown = layout.clone().unwrap_or_else(|| s::DEFAULT_SUFFIX.to_owned());
            egui::ComboBox::from_id_salt(w.key("layout")).selected_text(&shown).width(170.0).show_ui(ui, |ui| {
                for (value, description) in &layouts {
                    let resp = ui.selectable_label(*value == shown, value);
                    let resp = match description {
                        Some(d) => resp.on_hover_text(d),
                        None => resp,
                    };
                    if resp.clicked() {
                        if value == s::DEFAULT_SUFFIX {
                            ctx.reset(&w.key("layout"));
                        } else {
                            ctx.set(&w.key("layout"), Value::String(value.clone()));
                        }
                    }
                }
            });
            let tiling = ctx.value(&w.key("tiling")).and_then(|v| v.as_bool()).unwrap_or(true);
            widgets::edit_bool(ui, ctx, &w.key("tiling"), tiling);
            for key in ["container_padding", "workspace_padding"] {
                let kp = w.key(key);
                match ctx.value(&kp).and_then(|v| v.as_integer()) {
                    Some(v) => {
                        ui.horizontal(|ui| {
                            widgets::edit_int(ui, ctx, &kp, v, Some(0), Some(500));
                            if ui.small_button(s::RESET).on_hover_text("Use the global value").clicked() {
                                ctx.reset(&kp);
                            }
                        });
                    }
                    None => {
                        if ui.small_button(s::DEFAULT_SUFFIX).on_hover_text("Set a value for this workspace").clicked()
                        {
                            let global =
                                ctx.value(&KeyPath::parse("layout").key(key)).and_then(|v| v.as_integer()).unwrap_or(8);
                            ctx.set(&kp, Value::Integer(global));
                        }
                    }
                }
            }
            ui.horizontal(|ui| {
                if let Some(op) = widgets::menu(ui, &widgets::element_items(i, len, "Remove workspace")) {
                    widgets::apply_element_op(ctx, path, i, op);
                }
            });
            ui.horizontal(|ui| {
                for key in ["name", "layout", "container_padding", "workspace_padding"] {
                    widgets::problem_icon(ui, ctx, &w.key(key));
                }
            });
            ui.end_row();
        }
    });
    if ui.small_button(format!("{} workspace", s::ADD)).clicked() {
        let mut ws = Table::new();
        ws.insert("name".into(), Value::String(format!("{}", len + 1)));
        ctx.insert(path, len, Value::Table(ws));
    }
    if len > 0 {
        egui::CollapsingHeader::new("Layout rules and mirroring").id_salt((path, "advanced")).show(ui, |ui| {
            for i in 0..len {
                let w = path.index(i);
                let name = ctx.value(&w.key("name")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
                ui.label(RichText::new(format!("Workspace {name}")).strong());
                generic::fields(ui, ctx, &w, &["layout_rules", "flip"]);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("DELL U2720Q", 0), "dell-u2720q");
        assert_eq!(slug("  ", 2), "monitor-3");
        assert_eq!(
            match_summary(&toml::from_str::<Table>("match = { id = \"X\" }").map(Value::Table).unwrap()),
            "id X"
        );
        assert_eq!(match_summary(&Value::Table(Table::new())), "matched by position");
    }

    /// P6-N7: two monitors of the same model get different names.
    #[test]
    fn unique_names() {
        let mut taken = vec!["Main".to_owned()];
        for label in ["DELL U2720Q", "DELL U2720Q", "DELL U2720Q", "main"] {
            let name = unique_name(&slug(label, taken.len()), &taken);
            taken.push(name);
        }
        assert_eq!(taken, ["Main", "dell-u2720q", "dell-u2720q-2", "dell-u2720q-3", "main-2"]);
    }
}

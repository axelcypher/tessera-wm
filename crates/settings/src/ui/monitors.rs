//! Monitors & workspaces: the monitors connected right now (from the daemon), the default
//! workspace names and the `[[monitors]]` entries with their workspaces.

use eframe::egui::{self, RichText, Ui};
use toml::{Table, Value};

use crate::keypath::{KeyPath, Seg};
use crate::schema::Kind;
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

/// Which connected monitor a `[[monitors]]` entry is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Assigned {
    /// The monitor with this index (as in the list of connected monitors).
    Monitor(usize),
    /// None of the connected monitors.
    None,
    /// Not known here: an entry matches by serial number, which the window manager does not
    /// report.
    Unknown,
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// The connected monitor of every `[[monitors]]` entry, the way Tessera assigns them: the
/// monitors are ordered left to right (then top to bottom); entries with criteria take the first
/// free monitor that matches all of them, the entries without criteria the free monitors in
/// order.
pub(crate) fn assigned_monitors(
    entries: &[Value],
    connected: &[tessera_core::snapshot::MonitorSnapshot],
) -> Vec<Assigned> {
    let mut positional: Vec<usize> = (0..connected.len()).collect();
    positional.sort_by_key(|i| (connected[*i].rect.x, connected[*i].rect.y, connected[*i].id.clone()));
    let criteria = |e: &Value| e.get("match").and_then(Value::as_table).cloned().unwrap_or_default();
    if entries.iter().any(|e| criteria(e).contains_key("serial")) {
        return vec![Assigned::Unknown; entries.len()];
    }
    let fits = |m: &Table, pos: usize, i: usize| {
        let info = &connected[i];
        let text = |k: &str| m.get(k).and_then(Value::as_str);
        m.get("index").and_then(Value::as_integer).is_none_or(|x| usize::try_from(x).ok() == Some(pos))
            && text("id").is_none_or(|id| contains_ci(&info.id, id))
            && text("name").is_none_or(|n| contains_ci(&info.name, n))
    };
    let mut out = vec![Assigned::None; entries.len()];
    let mut taken = vec![false; connected.len()];
    for (ci, e) in entries.iter().enumerate() {
        let m = criteria(e);
        if m.is_empty() {
            continue;
        }
        if let Some((_, &i)) = positional.iter().enumerate().find(|(pos, i)| !taken[**i] && fits(&m, *pos, **i)) {
            taken[i] = true;
            out[ci] = Assigned::Monitor(connected[i].index);
        }
    }
    for (ci, e) in entries.iter().enumerate() {
        if !criteria(e).is_empty() {
            continue;
        }
        if let Some(&i) = positional.iter().find(|i| !taken[**i]) {
            taken[i] = true;
            out[ci] = Assigned::Monitor(connected[i].index);
        }
    }
    out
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
        // The connected monitor this entry is for now (with the values shown, also unsaved ones).
        if let (Some(snapshot), Some(Seg::Index(i))) = (&ctx.live.snapshot, p.last()) {
            let entries = ctx.value(&monitors_path()).and_then(|v| v.as_array().cloned()).unwrap_or_default();
            let text = match assigned_monitors(&entries, &snapshot.monitors).get(*i) {
                Some(Assigned::Monitor(index)) => {
                    let m = snapshot.monitors.iter().find(|m| m.index == *index);
                    format!("Now: {index}: {}", m.map(|m| m.name.as_str()).unwrap_or_default())
                }
                Some(Assigned::Unknown) => "Serial numbers are not known here.".to_owned(),
                _ => "Now: none of the connected monitors.".to_owned(),
            };
            ui.label(RichText::new(text).weak()).on_hover_text("The connected monitor Tessera uses for this entry");
        }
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
    egui::Grid::new((path, "ws")).num_columns(7).spacing([10.0, 4.0]).show(ui, |ui| {
        for h in ["Name", "Layout", "Tiling", "Container padding", "Workspace padding", "", ""] {
            ui.label(RichText::new(h).weak());
        }
        ui.end_row();
        for i in 0..len {
            let w = path.index(i);
            let name = ctx.value(&w.key("name")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            widgets::edit_string(ui, ctx, &w.key("name"), &name, "name");
            // The layouts of the schema and the custom layouts, "not set" for [layout] default.
            match schema.node_at(&w.key("layout"), Some(ctx.doc.user())) {
                Some(node) => generic::simple_editor(ui, ctx, &w.key("layout"), node),
                None => {
                    ui.label("");
                }
            }
            let tiling = ctx.value(&w.key("tiling")).and_then(|v| v.as_bool()).unwrap_or(true);
            widgets::edit_bool(ui, ctx, &w.key("tiling"), tiling);
            for key in ["container_padding", "workspace_padding"] {
                let kp = w.key(key);
                let (min, max) = int_range(schema.node_at(&kp, None));
                match ctx.value(&kp).and_then(|v| v.as_integer()) {
                    Some(v) => {
                        ui.horizontal(|ui| {
                            widgets::edit_int(ui, ctx, &kp, v, min, max);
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

/// The range of an integer (or optional integer) of the schema.
fn int_range(node: Option<crate::schema::Node<'_>>) -> (Option<i64>, Option<i64>) {
    match node.map(|n| n.non_null().kind()) {
        Some(Kind::Integer { min, max }) => (min, max),
        Some(Kind::Optional(inner)) => int_range(Some(inner)),
        _ => (None, None),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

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

    fn connected() -> Vec<tessera_core::snapshot::MonitorSnapshot> {
        let monitor = |index: usize, x: i32, name: &str| tessera_core::snapshot::MonitorSnapshot {
            index,
            id: format!("\\\\?\\DISPLAY#{name}#{index}"),
            name: name.into(),
            alias: None,
            rect: tessera_core::Rect::new(x, 0, 1920, 1080),
            work_area: tessera_core::Rect::new(x, 0, 1920, 1040),
            dpi: 96,
            focused_workspace: 0,
            workspaces: Vec::new(),
        };
        // The window manager lists the configured monitors first: index 0 is the right one.
        vec![monitor(0, 1920, "LG 27GL850"), monitor(1, 0, "DELL U2720Q")]
    }

    /// B17: the connected monitor of each entry, assigned like Tessera does (criteria first, then
    /// the entries without criteria in left-to-right order).
    #[test]
    fn entries_are_assigned_like_tessera_does() {
        let entries = |text: &str| -> Vec<Value> {
            toml::from_str::<Table>(text).unwrap()["monitors"].as_array().cloned().unwrap_or_default()
        };
        let monitors = connected();
        let e = entries("[[monitors]]\nname = \"a\"\n[[monitors]]\nname = \"b\"\nmatch = { name = \"lg\" }\n");
        assert_eq!(assigned_monitors(&e, &monitors), [Assigned::Monitor(1), Assigned::Monitor(0)]);
        let e = entries("[[monitors]]\nmatch = { index = 1 }\n[[monitors]]\nmatch = { id = \"nope\" }\n");
        assert_eq!(assigned_monitors(&e, &monitors), [Assigned::Monitor(0), Assigned::None], "index = position");
        let e = entries("[[monitors]]\nmatch = { serial = \"X\" }\n");
        assert_eq!(assigned_monitors(&e, &monitors), [Assigned::Unknown]);
        assert_eq!(assigned_monitors(&e, &[]), [Assigned::Unknown]);
        let e = entries("[[monitors]]\nname = \"a\"\n");
        assert_eq!(assigned_monitors(&e, &[]), [Assigned::None]);
    }

    /// B16, B17: the page renders with and without Tessera; the layout of a workspace is the
    /// generic choice (with the custom layouts), the paddings keep values outside the range.
    #[test]
    fn the_page_renders() {
        use std::sync::Arc;

        use crate::backend::config::{Layers, schema_json};
        use crate::document::Document;
        use crate::storage::{DiskState, Fingerprint};
        use crate::ui::widgets::{Live, UiState};

        let text = "[layouts.wide]\ncolumns = [{ width = 50 }, { width = 50 }]\n\
                    [[monitors]]\nname = \"main\"\nmatch = { name = \"dell\" }\n\
                    workspaces = [{ name = \"1\", layout = \"custom:wide\", container_padding = 900 }, { name = \"2\" }]\n";
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        let mut d =
            Document::open(disk, Arc::new(crate::schema::Schema::new(schema_json())), Arc::new(Layers::builtin_only()));
        let snapshot = tessera_core::StateSnapshot { monitors: connected(), ..Default::default() };
        for live in [Live::default(), Live { snapshot: Some(snapshot), ..Live::default() }] {
            let mut state = UiState::default();
            let egui_ctx = egui::Context::default();
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    page(ui, &mut ctx);
                });
            });
        }
        assert!(!d.is_dirty(), "rendering changes nothing (also the padding of 900)");
        let schema = d.schema_arc();
        let node = schema.node_at(&KeyPath::parse("monitors[0].workspaces[0].container_padding"), None);
        assert_eq!(int_range(node), (Some(0), Some(500)), "the range of the schema");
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

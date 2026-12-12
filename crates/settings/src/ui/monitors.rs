//! Monitors & workspaces: the monitors connected right now (from the daemon), the default
//! workspace names and the `[[monitors]]` entries with their workspaces.
//!
//! The page shows the connected monitors in a card, a tile for the default workspaces (subpage
//! `workspaces`) and one tile per `[[monitors]]` entry; each entry has a subpage of its own
//! (`Sub::item("monitor", index)`) with its name, how it is matched, its work area and its
//! workspaces.

use eframe::egui::{self, RichText, Ui};
use toml::{Table, Value};

use crate::document::Document;
use crate::keypath::{KeyPath, Seg};
use crate::schema::Kind;
use crate::strings as s;
use crate::worker::Job;

use super::generic;
use super::icons::{self, Symbol};
use super::kit;
use super::pages::{Page, Sub, SubDef};
use super::theme;
use super::widgets::{self, Action, Ctx};

/// The id of the subpage of one `[[monitors]]` entry (its item is the index).
const ENTRY: &str = "monitor";
/// The id of the subpage of the default workspaces.
const DEFAULT_WORKSPACES: &str = "workspaces";

const DESCRIPTION: &str = "Monitors are numbered left to right. An entry gives a monitor workspaces of its own.";
const CONNECTED_TITLE: &str = "Connected monitors";
const CONFIGURED_TITLE: &str = "Workspaces per monitor";
const CONFIGURED_INTRO: &str = "Monitors without an entry use the default workspaces. An entry is matched by index, device id, model name or \
     serial number.";
const DEFAULT_TITLE: &str = "Default workspaces";
const DEFAULT_INTRO: &str = "Workspace names for monitors without an entry of their own.";
const NO_ENTRIES: &str = "No monitor has its own configuration; every monitor uses the default workspaces.";
const ADD_CONNECTED: &str = "Add the connected monitors";
const ADD_CONNECTED_HINT: &str = "One entry per connected monitor that has none yet, matched by device id";
const ENTRY_INTRO: &str = "The workspaces of one monitor, and how Tessera finds that monitor.";
const ENTRY_SECTION: &str = "Monitor";
const MATCH_SECTION: &str = "Which monitor";
const MATCH_INTRO: &str = "All given criteria must match; with none, the entry takes the next free monitor in order.";
const PICK_LABEL: &str = "Use a connected monitor:";
const PICK_TEXT: &str = "Choose…";
const NOW_HINT: &str = "The connected monitor Tessera uses for this entry";
const WORKSPACES_SECTION: &str = "Workspaces";
const WORKSPACES_INTRO: &str = "A layout or padding that is not set uses the value of Layout & gaps.";
const REMOVE_ENTRY: &str = "Remove this monitor entry";
const BY_POSITION: &str = "matched by position";

/// The subpages of the Monitors page of which there is only one, with the settings they show (see
/// [`SubDef`]); the entries have subpages of their own ([`locate`]).
pub(crate) const SUBPAGES: &[SubDef] =
    &[SubDef { id: DEFAULT_WORKSPACES, title: DEFAULT_TITLE, keys: &["general.default_workspaces"] }];

/// The subpage of the Monitors page that shows `path`: an entry of `[[monitors]]` the user edits
/// (`monitors[i]…`) has one of its own; the list itself and the entries the policy appends are on
/// the page (`None`: the static subpages decide, see [`Page::locate`]).
pub(crate) fn locate(path: &KeyPath, doc: &Document) -> Option<Sub> {
    match path.segments() {
        [Seg::Key(section), Seg::Index(i), ..]
            if section == "monitors" && *i < doc.own_items(&monitors_path()).len() =>
        {
            Some(Sub::item(ENTRY, i.to_string()))
        }
        _ => None,
    }
}

/// The title of the subpage of a `[[monitors]]` entry: its name, or "Monitor N".
pub(crate) fn sub_title(sub: &Sub, doc: &Document) -> Option<String> {
    if sub.id != ENTRY {
        return None;
    }
    let i = sub.index()?;
    let entry = doc.own_items(&monitors_path()).get(i).cloned();
    Some(entry_title(entry.as_ref(), i))
}

/// The title of the entry `index`: its name, or "Monitor N" (counted from 1).
fn entry_title(entry: Option<&Value>, index: usize) -> String {
    match entry.and_then(|m| m.get("name")).and_then(Value::as_str).map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => format!("Monitor {}", index + 1),
    }
}

fn monitors_path() -> KeyPath {
    KeyPath::parse("monitors")
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if let Some(sub) = ctx.state.sub.clone() {
        if sub.id == ENTRY {
            entry_page(ui, ctx, &sub);
        } else {
            kit::sub_header(ui, ctx, Page::Monitors, &sub, Some(DEFAULT_INTRO));
            kit::card(ui, |ui| generic::field(ui, ctx, &KeyPath::parse("general.default_workspaces")));
        }
        return;
    }
    kit::page_header(ui, ctx, Page::Monitors, DESCRIPTION);
    connected(ui, ctx);
    configured(ui, ctx);
}

/// The connected monitors as Tessera reports them, in a card with a refresh button.
fn connected(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(CONNECTED_TITLE).strong().size(theme::SECTION_SIZE).family(theme::title_family(ui)));
        if icons::button(ui, true, Symbol::RefreshCw, s::REFRESH, true).clicked() {
            ctx.act(Action::Job(Job::FetchState));
        }
        if ctx.live.snapshot_pending {
            ui.spinner();
        }
    });
    ui.add_space(theme::GAP_S);
    kit::card(ui, |ui| {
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
    });
}

fn match_summary(m: &Value) -> String {
    let Some(t) = m.get("match").and_then(Value::as_table) else { return BY_POSITION.into() };
    let parts: Vec<String> = t.iter().map(|(k, v)| format!("{k} {}", crate::value::display_short(v))).collect();
    if parts.is_empty() { BY_POSITION.into() } else { parts.join(", ") }
}

/// The summary of the tile of an entry: how it is matched (by position: not set), its workspaces
/// and, with Tessera running, which connected monitor it is for now.
fn entry_summary(entry: &Value, assigned: Option<&Assigned>, ctx: &Ctx<'_>) -> Vec<kit::Part> {
    let matcher = match_summary(entry);
    let mut parts =
        vec![if matcher == BY_POSITION { kit::Part::unset(matcher) } else { kit::Part::set(format!("by {matcher}")) }];
    let workspaces = entry.get("workspaces").and_then(Value::as_array).map_or(0, Vec::len);
    parts.push(match workspaces {
        0 => kit::Part::unset("no workspaces"),
        1 => kit::Part::set("1 workspace"),
        n => kit::Part::set(format!("{n} workspaces")),
    });
    if let Some(snapshot) = &ctx.live.snapshot {
        parts.push(match assigned {
            Some(Assigned::Monitor(index)) => {
                let name = snapshot.monitors.iter().find(|m| m.index == *index).map_or("", |m| m.name.as_str());
                kit::Part::set(format!("Now: {index}: {name}"))
            }
            Some(Assigned::Unknown) => kit::Part::unset("now: not known (serial number)"),
            _ => kit::Part::unset("now: none of the connected monitors"),
        });
    }
    parts
}

/// The names of a list of workspaces for a summary (`1, 2, 3`).
fn workspace_names(v: &Value) -> String {
    match v.as_array() {
        Some(a) if a.is_empty() => "none".to_owned(),
        Some(a) => a
            .iter()
            .map(|n| n.as_str().map_or_else(|| crate::value::display_short(n), str::to_owned))
            .collect::<Vec<_>>()
            .join(", "),
        None => crate::value::display_short(v),
    }
}

/// The default workspaces and the `[[monitors]]` entries as tiles, and the buttons that add
/// entries.
fn configured(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = monitors_path();
    let own = ctx.doc.own_items(&path);
    let locked = ctx.locked(&path);
    kit::section_title(ui, Some((ctx, &path)), CONFIGURED_TITLE, Some(CONFIGURED_INTRO));
    let entries = ctx.value(&path).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let assigned = ctx.live.snapshot.as_ref().map(|s| assigned_monitors(&entries, &s.monitors));
    kit::tiles(ui, |ui| {
        let defaults = KeyPath::parse("general.default_workspaces");
        let names = kit::Part::of(ctx, &defaults, workspace_names, "not set");
        let sub = Sub::of(DEFAULT_WORKSPACES);
        kit::open_tile(ui, ctx, Page::Monitors, sub, kit::Icon::Layout, DEFAULT_TITLE, &[names]);
        for (i, m) in own.iter().enumerate() {
            let summary = entry_summary(m, assigned.as_ref().and_then(|a| a.get(i)), ctx);
            let title = entry_title(Some(m), i);
            let sub = Sub::item(ENTRY, i.to_string());
            kit::open_tile(ui, ctx, Page::Monitors, sub, kit::Icon::Monitor, &title, &summary);
        }
    });
    if own.is_empty() {
        widgets::hint(ui, NO_ENTRIES);
    }
    let len = own.len();
    // Names of all configured monitors (also those the policy adds): new entries get other names.
    let mut taken: Vec<String> =
        entries.iter().filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_owned)).collect();
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!locked, |ui| {
            if icons::button(ui, true, Symbol::Plus, format!("{} monitor", s::ADD), false).clicked() {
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
            if !unmatched.is_empty() && ui.button(ADD_CONNECTED).on_hover_text(ADD_CONNECTED_HINT).clicked() {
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
        widgets::status(ui, ctx, &path);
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

/// The connected monitor of every `[[monitors]]` entry, the way Tessera assigns them: with the
/// window manager's own [`tessera_core::wm::assign_monitors`] (monitors in positional order;
/// entries with criteria take the first free monitor that matches all of them, the others the
/// free monitors in order). The snapshot has no serial numbers: with an entry that matches by
/// serial number the assignment is not known here.
pub(crate) fn assigned_monitors(
    entries: &[Value],
    connected: &[tessera_core::snapshot::MonitorSnapshot],
) -> Vec<Assigned> {
    use tessera_core::settings::{MonitorMatch, MonitorSettings};
    let matcher = |e: &Value| -> MonitorMatch {
        e.get("match").and_then(|m| m.clone().try_into::<MonitorMatch>().ok()).unwrap_or_default()
    };
    let configs: Vec<MonitorSettings> =
        entries.iter().map(|e| MonitorSettings { matcher: matcher(e), ..MonitorSettings::default() }).collect();
    if configs.iter().any(|c| c.matcher.serial.is_some()) {
        return vec![Assigned::Unknown; entries.len()];
    }
    let infos: Vec<tessera_core::MonitorInfo> = connected
        .iter()
        .map(|m| tessera_core::MonitorInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            serial: String::new(),
            rect: m.rect,
            work_area: m.work_area,
            dpi: m.dpi,
            primary: false,
        })
        .collect();
    let mut out = vec![Assigned::None; entries.len()];
    for (info, config) in tessera_core::wm::assign_monitors(&infos, &configs) {
        if let Some(ci) = config {
            out[ci] = Assigned::Monitor(connected[info].index);
        }
    }
    out
}

/// The subpage of one `[[monitors]]` entry: its name and work area, which monitor it is for and
/// its workspaces. Its "⋯" menu moves and removes it.
fn entry_page(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub) {
    let path = monitors_path();
    let len = ctx.doc.own_items(&path).len();
    let Some(i) = sub.index().filter(|i| *i < len) else {
        // The entry is gone (removed, undone, reloaded).
        ctx.state.sub = None;
        return;
    };
    let p = path.index(i);
    let locked = ctx.locked(&path);
    kit::sub_header(ui, ctx, Page::Monitors, sub, Some(ENTRY_INTRO));
    let op = ui
        .horizontal(|ui| {
            widgets::status(ui, ctx, &p);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let items = widgets::element_items(i, len, REMOVE_ENTRY);
                ui.add_enabled_ui(!locked, |ui| widgets::menu(ui, &items)).inner
            })
            .inner
        })
        .inner;
    if let Some(op) = op {
        widgets::apply_element_op(ctx, &path, i, op);
        // The subpage follows the entry it shows.
        ctx.state.sub = match op {
            widgets::ElementOp::Up => Some(Sub::item(ENTRY, (i - 1).to_string())),
            widgets::ElementOp::Down => Some(Sub::item(ENTRY, (i + 1).to_string())),
            widgets::ElementOp::Remove => None,
        };
        return;
    }
    ui.add_enabled_ui(!locked, |ui| {
        kit::section_at(ui, ctx, &p, ENTRY_SECTION, None, |ui, ctx| {
            generic::fields(ui, ctx, &p, &["name", "work_area_offset"]);
        });
        kit::section_at(ui, ctx, &p.key("match"), MATCH_SECTION, Some(MATCH_INTRO), |ui, ctx| {
            pick_monitor(ui, ctx, &p);
            generic::section(ui, ctx, &p.key("match"), &[]);
        });
        let ws = p.key("workspaces");
        kit::section_at(ui, ctx, &ws, WORKSPACES_SECTION, Some(WORKSPACES_INTRO), |ui, ctx| {
            workspaces(ui, ctx, &ws);
        });
    });
}

/// A connected monitor to match the entry at `p` by its device id, and the connected monitor the
/// entry is for now (with the values shown, also unsaved ones).
fn pick_monitor(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath) {
    ui.horizontal(|ui| {
        ui.label(PICK_LABEL);
        let live: Vec<(String, String, usize)> = ctx
            .live
            .snapshot
            .as_ref()
            .map(|s| s.monitors.iter().map(|m| (m.id.clone(), m.name.clone(), m.index)).collect())
            .unwrap_or_default();
        widgets::combo((p, "pick")).selected_text(PICK_TEXT).show_ui(ui, |ui| {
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
            ui.label(RichText::new(text).color(theme::palette().weak)).on_hover_text(NOW_HINT);
        }
    });
}

fn workspaces(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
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
                        let button = egui::Button::new(widgets::unset_text(s::DEFAULT_SUFFIX)).small();
                        if ui.add(button).on_hover_text("Set a value for this workspace").clicked() {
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
    if icons::button(ui, true, Symbol::Plus, format!("{} workspace", s::ADD), true).clicked() {
        let mut ws = Table::new();
        ws.insert("name".into(), Value::String(format!("{}", len + 1)));
        ctx.insert(path, len, Value::Table(ws));
    }
    if len > 0 {
        let inside = |i: usize| ["layout_rules", "flip"].iter().any(|k| ctx.highlight_inside(&path.index(i).key(*k)));
        let open = (0..len).any(inside).then_some(true);
        widgets::more_options(ui, (path, "advanced"), "Layout rules and mirroring", open, |ui| {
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
    use crate::ui::test_support::{doc, render, show};
    use crate::ui::widgets::{Live, UiState};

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

    const TWO: &str = "[layouts.wide]\ncolumns = [{ width = 50 }, { width = 50 }]\n\
                       [[monitors]]\nname = \"main\"\nmatch = { name = \"dell\" }\n\
                       workspaces = [{ name = \"1\", layout = \"custom:wide\", container_padding = 900 }, { name = \"2\" }]\n\
                       [[monitors]]\nworkspaces = [{ name = \"9\", flip = \"horizontal\" }]\n";

    fn with_tessera() -> Live {
        Live {
            snapshot: Some(tessera_core::StateSnapshot { monitors: connected(), ..Default::default() }),
            ..Live::default()
        }
    }

    /// B16, B17: the page and the subpage of every entry render with and without Tessera; the
    /// layout of a workspace is the generic choice (with the custom layouts), the paddings keep
    /// values outside the range.
    #[test]
    fn the_page_renders() {
        let mut d = doc(TWO);
        for live in [Live::default(), with_tessera()] {
            let subs =
                [None, Some(Sub::of(DEFAULT_WORKSPACES)), Some(Sub::item(ENTRY, "0")), Some(Sub::item(ENTRY, "1"))];
            for sub in subs {
                let mut state = UiState { sub: sub.clone(), ..UiState::default() };
                show(&mut d, &mut state, &live, page);
                assert_eq!(state.sub, sub, "the subpage stays open");
            }
        }
        assert!(!d.is_dirty(), "rendering changes nothing (also the padding of 900)");
        let schema = d.schema_arc();
        let node = schema.node_at(&KeyPath::parse("monitors[0].workspaces[0].container_padding"), None);
        assert_eq!(int_range(node), (Some(0), Some(500)), "the range of the schema");
    }

    /// The main page: the connected monitors, a tile for the default workspaces and one per entry
    /// (its name or "Monitor N", how it is matched, its workspaces, the monitor it is for now).
    #[test]
    fn the_main_page_has_a_tile_per_entry() {
        let mut d = doc(TWO);
        let texts = render(&mut d, &mut UiState::default(), &with_tessera(), page);
        for text in [CONNECTED_TITLE, DEFAULT_TITLE, "main", "Monitor 2", ADD_CONNECTED, "DELL U2720Q"] {
            assert!(texts.iter().any(|t| t == text), "{text} in {texts:?}");
        }
        let summary = |part: &str| texts.iter().any(|t| t.contains(part));
        assert!(summary("by name dell · 2 workspaces · Now: 1: DELL U2720Q"), "{texts:?}");
        assert!(summary("matched by position · 1 workspace · Now: 0: LG 27GL850"), "{texts:?}");
        assert!(summary("1, 2, 3, 4, 5"), "the default workspaces: {texts:?}");
        // Without Tessera: a hint instead of the table, and no "Now".
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), page);
        assert!(texts.iter().any(|t| t == s::NEEDS_DAEMON), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("Now:")), "{texts:?}");
        assert!(!d.is_dirty());
    }

    /// The summary of an entry marks what is not set: matching by position, no workspaces, a
    /// monitor that is not connected.
    #[test]
    fn entry_summaries_mark_unset_parts() {
        let mut d = doc("");
        let mut state = UiState::default();
        let live = with_tessera();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let entry = toml::from_str::<Table>("name = \"x\"").map(Value::Table).unwrap();
        let parts = entry_summary(&entry, Some(&Assigned::None), &ctx);
        assert!(parts.iter().all(|p| p.unset), "{parts:?}");
        let entry = toml::from_str::<Table>("match = { id = \"A\" }\nworkspaces = [{ name = \"1\" }]")
            .map(Value::Table)
            .unwrap();
        let parts = entry_summary(&entry, Some(&Assigned::Monitor(0)), &ctx);
        assert_eq!(
            parts.iter().map(|p| (p.text.as_str(), p.unset)).collect::<Vec<_>>(),
            [("by id A", false), ("1 workspace", false), ("Now: 0: LG 27GL850", false)]
        );
        assert_eq!(entry_title(Some(&entry), 2), "Monitor 3");
        assert_eq!(entry_title(None, 0), "Monitor 1");
    }

    /// Settings of an entry open its subpage, the default workspaces theirs; the list itself and
    /// entries that do not exist stay on the page. The subpage is titled by the entry's name.
    #[test]
    fn locate_opens_the_entry() {
        let d = doc(TWO);
        let at = |k: &str| Page::Monitors.locate(&KeyPath::parse(k), &d);
        assert_eq!(at("monitors[0].name"), Some(Sub::item(ENTRY, "0")));
        assert_eq!(at("monitors[1].workspaces[0].flip"), Some(Sub::item(ENTRY, "1")));
        assert_eq!(at("monitors[1]"), Some(Sub::item(ENTRY, "1")));
        assert_eq!(at("monitors[2].name"), None, "no such entry");
        assert_eq!(at("monitors"), None);
        assert_eq!(at("general.default_workspaces"), Some(Sub::of(DEFAULT_WORKSPACES)));
        assert_eq!(at("general.default_workspaces[2]"), Some(Sub::of(DEFAULT_WORKSPACES)));
        assert_eq!(Page::Monitors.sub_title(&Sub::item(ENTRY, "0"), &d), "main");
        assert_eq!(Page::Monitors.sub_title(&Sub::item(ENTRY, "1"), &d), "Monitor 2");
        assert_eq!(Page::Monitors.sub_title(&Sub::of(DEFAULT_WORKSPACES), &d), DEFAULT_TITLE);
    }

    /// A jump to a setting of an entry shows its subpage with the title and that setting; a
    /// subpage of an entry that is gone closes.
    #[test]
    fn the_subpage_of_an_entry() {
        let mut d = doc(TWO);
        let target = KeyPath::parse("monitors[1].workspaces[0].flip");
        let sub = Page::Monitors.locate(&target, &d);
        let mut state = UiState { sub, highlight: Some(target), ..UiState::default() };
        let texts = render(&mut d, &mut state, &with_tessera(), page);
        for text in ["Monitor 2", MATCH_SECTION, WORKSPACES_SECTION, "Workspace 9"] {
            assert!(texts.iter().any(|t| t == text), "{text} in {texts:?}");
        }
        assert!(!d.is_dirty());
        let mut state = UiState { sub: Some(Sub::item(ENTRY, "7")), ..UiState::default() };
        show(&mut d, &mut state, &Live::default(), page);
        assert_eq!(state.sub, None, "back to the page");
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

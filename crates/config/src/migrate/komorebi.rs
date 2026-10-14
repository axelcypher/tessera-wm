//! `komorebi.json` → `tessera.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value};
use tessera_core::Color;
use tessera_core::geometry::Sides;
use tessera_core::layout::{ColumnKind, ColumnSplit, CustomColumn, CustomLayout, Flip, Layout};
use tessera_core::rules::{Enforce, MonitorRef, Rule, RuleAction, RuleOption, WorkspaceRef};
use tessera_core::settings::{
    BorderImplementation, BorderStyle, CrossMonitorMove, Easing, HidingBehaviour, LayoutRule, MonitorMatch,
    MonitorSettings, NewWindowBehaviour, StackbarMode, WorkspaceSettings,
};

use super::{MigrationReport, rules};
use crate::Config;

const SRC: &str = "komorebi.json";

/// komorebi work area offsets subtract `right`/`bottom` from the width/height after moving the
/// origin by `left`/`top`; Tessera offsets are plain insets.
fn offset(v: &Value) -> Option<Sides> {
    let get = |k: &str| v.get(k).and_then(Value::as_i64).and_then(|x| i32::try_from(x).ok()).unwrap_or(0);
    v.is_object().then(|| {
        let (l, t, r, b) = (get("left"), get("top"), get("right"), get("bottom"));
        Sides { left: l, top: t, right: r - l, bottom: b - t }
    })
}

pub(super) fn parse_color(v: &Value) -> Option<Color> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Object(o) => {
            let c = |k: &str| o.get(k).and_then(Value::as_u64).and_then(|x| u8::try_from(x).ok());
            Some(Color::rgb(c("r")?, c("g")?, c("b")?))
        }
        // komorebi also accepts a u32 colour as 0x00BBGGRR.
        Value::Number(n) => n
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .map(|x| Color::rgb((x & 0xff) as u8, ((x >> 8) & 0xff) as u8, ((x >> 16) & 0xff) as u8)),
        _ => None,
    }
}

fn parse_layout(name: &str, report: &mut MigrationReport, ctx: &str) -> Option<Layout> {
    match name.parse::<Layout>() {
        Ok(l) => Some(l),
        Err(_) => {
            report.skipped(SRC, format!("{ctx}: unknown layout '{name}'; using the default layout"));
            None
        }
    }
}

/// Converts a komorebi custom layout file (JSON) into a Tessera custom layout.
pub(super) fn convert_custom_layout(text: &str) -> Result<CustomLayout, String> {
    let v: Value = serde_json::from_str(text)
        .map_err(|e| format!("not valid JSON ({e}); YAML layouts must be converted manually"))?;
    let items = v.as_array().ok_or("expected a JSON array of columns")?;
    let mut columns = Vec::new();
    for item in items {
        let kind = match item.get("column").and_then(Value::as_str) {
            Some("Primary") => ColumnKind::Primary,
            Some("Secondary") => ColumnKind::Secondary,
            Some("Tertiary") => ColumnKind::Tertiary,
            other => return Err(format!("unknown column type {other:?}")),
        };
        let width =
            item.get("column_width").and_then(|w| w.get("WidthPercentage")).and_then(Value::as_f64).map(|w| w as f32);
        let custom = item.get("column_customisation").or_else(|| item.get("column_split"));
        let (split, capacity) = match custom {
            Some(Value::String(s)) => {
                (if s == "Vertical" { ColumnSplit::Vertical } else { ColumnSplit::Horizontal }, None)
            }
            Some(Value::Object(o)) => {
                let (dir, n) = o.iter().next().map_or(("Horizontal", None), |(k, v)| (k.as_str(), v.as_u64()));
                (
                    if dir == "Vertical" { ColumnSplit::Vertical } else { ColumnSplit::Horizontal },
                    n.and_then(|n| usize::try_from(n).ok()),
                )
            }
            _ => (ColumnSplit::Horizontal, None),
        };
        columns.push(CustomColumn {
            kind,
            width,
            capacity: if kind == ColumnKind::Secondary { capacity } else { None },
            split,
        });
    }
    let layout = CustomLayout { columns };
    layout.validate().map_err(|e| e.to_string())?;
    Ok(layout)
}

fn custom_layout_name(path: &str) -> String {
    let stem =
        Path::new(&path.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let cleaned: String =
        stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    if cleaned.is_empty() { "custom".into() } else { cleaned.to_lowercase() }
}

fn resolve_custom(
    path: &str,
    files: &BTreeMap<String, String>,
    cfg: &mut Config,
    report: &mut MigrationReport,
    ctx: &str,
) -> Option<Layout> {
    let name = custom_layout_name(path);
    if cfg.layouts.contains_key(&name) {
        return Some(Layout::Custom(name));
    }
    let Some(text) = files.get(path) else {
        report.skipped(
            SRC,
            format!("{ctx}: custom layout file '{path}' was not found; convert it manually into [layouts.{name}]"),
        );
        return None;
    };
    match convert_custom_layout(text) {
        Ok(layout) => {
            cfg.layouts.insert(name.clone(), layout);
            report.migrated(SRC, format!("{ctx}: custom layout '{path}' → [layouts.{name}]"));
            Some(Layout::Custom(name))
        }
        Err(e) => {
            report.skipped(SRC, format!("{ctx}: custom layout '{path}': {e}"));
            None
        }
    }
}

fn bool_or_first(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| v.as_object().and_then(|o| o.values().find_map(Value::as_bool)))
}

fn num_or_first(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_object().and_then(|o| o.values().find_map(Value::as_f64)))
}

fn str_or_first(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| v.as_object().and_then(|o| o.values().find_map(Value::as_str)))
}

fn rule_list(
    root: &Map<String, Value>,
    key: &str,
    report: &mut MigrationReport,
    mut apply: impl FnMut(&mut Rule),
    cfg: &mut Config,
    what: &str,
) {
    let Some(list) = root.get(key).and_then(Value::as_array) else { return };
    for (i, item) in list.iter().enumerate() {
        match rules::convert(item) {
            Ok(mut rule) => {
                apply(&mut rule);
                report.migrated(SRC, format!("{key}[{i}]: {} → {what}", rules::describe(&rule)));
                cfg.rules.push(rule);
            }
            Err(e) => report.skipped(SRC, format!("{key}[{i}]: {e}")),
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn migrate(
    text: &str,
    layout_files: &BTreeMap<String, String>,
    cfg: &mut Config,
    report: &mut MigrationReport,
) {
    let root: Map<String, Value> = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => o,
        Ok(_) => {
            report.skipped(SRC, "the file does not contain a JSON object");
            return;
        }
        Err(e) => {
            report.skipped(SRC, format!("cannot parse: {e}"));
            return;
        }
    };
    let mut handled: Vec<&str> = vec!["$schema"];

    // ---- general ----------------------------------------------------------------------
    if let Some(v) = root.get("window_hiding_behaviour").and_then(Value::as_str) {
        handled.push("window_hiding_behaviour");
        cfg.general.window_hiding = match v {
            "Minimize" => HidingBehaviour::Minimize,
            "Hide" => HidingBehaviour::Hide,
            _ => {
                report.approximated(SRC, format!("window_hiding_behaviour '{v}' → \"hide\" (cloaking relies on undocumented Windows APIs and is not used)"));
                HidingBehaviour::Hide
            }
        };
    }
    if let Some(v) = root.get("cross_monitor_move_behaviour").and_then(Value::as_str) {
        handled.push("cross_monitor_move_behaviour");
        cfg.general.cross_monitor_move = match v {
            "Swap" => CrossMonitorMove::Swap,
            "NoOp" => CrossMonitorMove::NoOp,
            _ => CrossMonitorMove::Insert,
        };
        report.migrated(SRC, format!("cross_monitor_move_behaviour = {v}"));
    }
    if let Some(v) = root.get("window_container_behaviour").and_then(Value::as_str) {
        handled.push("window_container_behaviour");
        cfg.general.new_window = if v == "Append" { NewWindowBehaviour::Append } else { NewWindowBehaviour::Create };
        report.migrated(SRC, format!("window_container_behaviour = {v}"));
    }
    if let Some(v) = root.get("float_override").and_then(Value::as_bool) {
        handled.push("float_override");
        cfg.general.float_override = v;
        report.migrated(SRC, format!("float_override = {v}"));
    }
    if let Some(v) = root.get("resize_delta").and_then(Value::as_i64) {
        handled.push("resize_delta");
        cfg.general.resize_delta = i32::try_from(v).unwrap_or(50).clamp(1, 2000);
        report.migrated(SRC, format!("resize_delta = {v}"));
    }
    if let Some(v) = root.get("mouse_follows_focus").and_then(Value::as_bool) {
        handled.push("mouse_follows_focus");
        cfg.general.mouse_follows_focus = v;
        report.migrated(SRC, format!("mouse_follows_focus = {v}"));
    }
    if let Some(v) = root.get("focus_follows_mouse") {
        handled.push("focus_follows_mouse");
        cfg.general.focus_follows_mouse = !v.is_null() && v.as_bool() != Some(false);
        report.migrated(SRC, format!("focus_follows_mouse = {}", cfg.general.focus_follows_mouse));
    }
    if let Some(v) = root.get("global_work_area_offset").and_then(offset) {
        handled.push("global_work_area_offset");
        cfg.general.global_work_area_offset = v;
        report.migrated(
            SRC,
            "global_work_area_offset (converted from komorebi's width/height subtraction to plain insets)",
        );
    }
    if let Some(v) = root.get("slow_application_compensation_time").and_then(Value::as_u64) {
        handled.push("slow_application_compensation_time");
        cfg.general.slow_start_delay_ms = v.min(10_000);
        report.migrated(SRC, format!("slow_application_compensation_time → general.slow_start_delay_ms = {v}"));
    }

    // ---- paddings ---------------------------------------------------------------------
    let mut padding_seen = false;
    if let Some(v) = root.get("default_workspace_padding").and_then(Value::as_i64) {
        handled.push("default_workspace_padding");
        cfg.layout.workspace_padding = i32::try_from(v).unwrap_or(0).clamp(0, 500);
        padding_seen = true;
    }
    if let Some(v) = root.get("default_container_padding").and_then(Value::as_i64) {
        handled.push("default_container_padding");
        cfg.layout.container_padding = i32::try_from(v).unwrap_or(0).clamp(0, 500);
        padding_seen = true;
    }
    if padding_seen {
        cfg.layout.scale_with_dpi = false;
        report.migrated(SRC, format!(
            "paddings: workspace {} / container {} (layout.scale_with_dpi = false keeps komorebi's physical pixel gaps)",
            cfg.layout.workspace_padding, cfg.layout.container_padding
        ));
    }

    // ---- borders ----------------------------------------------------------------------
    if let Some(v) = root.get("border").and_then(Value::as_bool) {
        handled.push("border");
        cfg.border.enabled = v;
        report.migrated(SRC, format!("border = {v}"));
    }
    if let Some(v) = root.get("border_width").and_then(Value::as_i64) {
        handled.push("border_width");
        cfg.border.width = i32::try_from(v).unwrap_or(3).clamp(0, 50);
    }
    if let Some(v) = root.get("border_offset").and_then(Value::as_i64) {
        handled.push("border_offset");
        cfg.border.offset = i32::try_from(v).unwrap_or(0).clamp(-50, 50);
    }
    if let Some(colours) = root.get("border_colours").and_then(Value::as_object) {
        handled.push("border_colours");
        for (k, v) in colours {
            let Some(c) = parse_color(v) else {
                report.skipped(SRC, format!("border_colours.{k}: unrecognised colour {v}"));
                continue;
            };
            match k.as_str() {
                "single" => cfg.border.colors.single = c,
                "stack" => cfg.border.colors.stack = c,
                "monocle" => cfg.border.colors.monocle = c,
                "unfocused" => cfg.border.colors.unfocused = c,
                "floating" => cfg.border.colors.floating = c,
                other => report.skipped(SRC, format!("border_colours.{other} has no Tessera equivalent")),
            }
        }
        report.migrated(SRC, "border_colours");
    }
    if let Some(v) = root.get("border_style").and_then(Value::as_str) {
        handled.push("border_style");
        cfg.border.style = match v {
            "Rounded" => BorderStyle::Rounded,
            "Square" => BorderStyle::Square,
            _ => BorderStyle::System,
        };
    }
    if let Some(v) = root.get("border_implementation").and_then(Value::as_str) {
        handled.push("border_implementation");
        cfg.border.implementation =
            if v == "Windows" { BorderImplementation::System } else { BorderImplementation::Overlay };
        report.migrated(SRC, format!("border_implementation {v} → {:?}", cfg.border.implementation));
    }
    for key in ["border_z_order"] {
        if root.contains_key(key) {
            handled.push(key);
            report.skipped(
                SRC,
                format!("{key} is not needed (overlay borders are always placed directly behind the window)"),
            );
        }
    }

    // ---- transparency / animation / stackbar --------------------------------------------
    if let Some(v) = root.get("transparency").and_then(Value::as_bool) {
        handled.push("transparency");
        cfg.transparency.enabled = v;
        report.migrated(SRC, format!("transparency = {v}"));
    }
    if let Some(v) = root.get("transparency_alpha").and_then(Value::as_u64) {
        handled.push("transparency_alpha");
        cfg.transparency.alpha = u8::try_from(v).unwrap_or(230);
    }
    if let Some(a) = root.get("animation").and_then(Value::as_object) {
        handled.push("animation");
        if let Some(v) = a.get("enabled").and_then(bool_or_first) {
            cfg.animation.enabled = v;
        }
        if let Some(v) = a.get("duration").and_then(num_or_first) {
            cfg.animation.duration_ms = (v as u32).min(2000);
        }
        if let Some(v) = a.get("fps").and_then(num_or_first) {
            cfg.animation.fps = (v as u32).clamp(1, 240);
        }
        if let Some(v) = a.get("style").and_then(str_or_first) {
            cfg.animation.easing = match v {
                "Linear" => Easing::Linear,
                "EaseInOutCubic" => Easing::EaseInOutCubic,
                "EaseOutQuint" => Easing::EaseOutQuint,
                "EaseOutBack" => Easing::EaseOutBack,
                "EaseOutCubic" => Easing::EaseOutCubic,
                other => {
                    report.approximated(SRC, format!("animation style '{other}' → ease-out-cubic"));
                    Easing::EaseOutCubic
                }
            };
        }
        report.migrated(SRC, "animation");
    }
    if let Some(s) = root.get("stackbar").and_then(Value::as_object) {
        handled.push("stackbar");
        if let Some(v) = s.get("mode").and_then(Value::as_str) {
            cfg.stackbar.mode = match v {
                "Always" => StackbarMode::Always,
                "Never" => StackbarMode::Never,
                _ => StackbarMode::OnStack,
            };
        }
        if let Some(v) = s.get("height").and_then(Value::as_i64) {
            cfg.stackbar.height = i32::try_from(v).unwrap_or(28).clamp(8, 200);
        }
        if let Some(t) = s.get("tabs").and_then(Value::as_object) {
            if let Some(v) = t.get("width").and_then(Value::as_i64) {
                cfg.stackbar.tab_width = i32::try_from(v).unwrap_or(180).clamp(20, 2000);
            }
            if let Some(c) = t.get("focused_text").and_then(parse_color) {
                cfg.stackbar.focused_text = c;
            }
            if let Some(c) = t.get("unfocused_text").and_then(parse_color) {
                cfg.stackbar.unfocused_text = c;
            }
            if let Some(c) = t.get("background").and_then(parse_color) {
                cfg.stackbar.unfocused_background = c;
            }
            if let Some(f) = t.get("font_family").and_then(Value::as_str) {
                cfg.stackbar.font_family = f.to_owned();
            }
            if let Some(f) = t.get("font_size").and_then(Value::as_f64) {
                cfg.stackbar.font_size = (f as f32).clamp(4.0, 72.0);
            }
        }
        report.migrated(SRC, "stackbar");
    }
    if root.contains_key("theme") {
        handled.push("theme");
        report.approximated(SRC, "theme: palettes are not converted; border and bar colours default to Catppuccin Mocha. Adjust [border.colors] and [bar] colours if needed");
    }

    // ---- monitors and workspaces --------------------------------------------------------
    let mut preferences: BTreeMap<usize, String> = BTreeMap::new();
    for key in ["display_index_preferences", "monitor_index_preferences"] {
        if let Some(p) = root.get(key).and_then(Value::as_object) {
            handled.push(key);
            for (k, v) in p {
                if let (Ok(i), Some(id)) = (k.parse::<usize>(), v.as_str()) {
                    preferences.insert(i, id.to_owned());
                } else if let (Ok(i), Some(obj)) = (k.parse::<usize>(), v.as_object()) {
                    // monitor_index_preferences stores rectangles; they cannot identify a monitor.
                    let _ = (i, obj);
                    report.skipped(
                        SRC,
                        format!(
                            "{key}.{k}: rectangle based monitor preferences are not supported; use [[monitors]] match"
                        ),
                    );
                }
            }
        }
    }
    if let Some(monitors) = root.get("monitors").and_then(Value::as_array) {
        handled.push("monitors");
        for (mi, m) in monitors.iter().enumerate() {
            let mut ms = MonitorSettings::default();
            if let Some(id) = preferences.get(&mi) {
                ms.matcher = MonitorMatch { id: Some(id.clone()), ..MonitorMatch::default() };
                report.migrated(SRC, format!("display_index_preferences.{mi} → monitors[{mi}].match.id = {id:?}"));
            }
            if let Some(o) = m.get("work_area_offset").and_then(offset) {
                ms.work_area_offset = o;
                report.migrated(SRC, format!("monitors[{mi}].work_area_offset"));
            }
            for key in ["window_based_work_area_offset", "window_based_work_area_offset_limit"] {
                if m.get(key).is_some() {
                    report.skipped(SRC, format!("monitors[{mi}].{key} is not supported"));
                }
            }
            for (wi, w) in m.get("workspaces").and_then(Value::as_array).into_iter().flatten().enumerate() {
                let ctx = format!("monitors[{mi}].workspaces[{wi}]");
                let name = w.get("name").and_then(Value::as_str).map_or_else(|| format!("{}", wi + 1), str::to_owned);
                let mut ws = WorkspaceSettings::named(name.clone());
                if let Some(l) = w.get("layout").and_then(Value::as_str) {
                    ws.layout = parse_layout(l, report, &ctx);
                }
                if let Some(p) = w.get("custom_layout").and_then(Value::as_str)
                    && let Some(l) = resolve_custom(p, layout_files, cfg, report, &ctx)
                {
                    ws.layout = Some(l);
                }
                if let Some(rules) = w.get("layout_rules").and_then(Value::as_object) {
                    for (threshold, layout) in rules {
                        let (Ok(n), Some(l)) = (threshold.parse::<usize>(), layout.as_str()) else { continue };
                        if let Some(layout) = parse_layout(l, report, &ctx) {
                            ws.layout_rules.push(LayoutRule { min_windows: n, layout });
                        }
                    }
                }
                if let Some(rules) = w.get("custom_layout_rules").and_then(Value::as_object) {
                    for (threshold, path) in rules {
                        let (Ok(n), Some(p)) = (threshold.parse::<usize>(), path.as_str()) else { continue };
                        if let Some(layout) = resolve_custom(p, layout_files, cfg, report, &ctx) {
                            ws.layout_rules.push(LayoutRule { min_windows: n, layout });
                        }
                    }
                }
                ws.layout_rules.sort_by_key(|r| r.min_windows);
                if let Some(p) = w.get("container_padding").and_then(Value::as_i64) {
                    ws.container_padding = i32::try_from(p).ok().map(|p| p.clamp(0, 500));
                }
                if let Some(p) = w.get("workspace_padding").and_then(Value::as_i64) {
                    ws.workspace_padding = i32::try_from(p).ok().map(|p| p.clamp(0, 500));
                }
                if let Some(t) = w.get("tile").and_then(Value::as_bool) {
                    ws.tiling = t;
                }
                if let Some(f) = w.get("layout_flip").and_then(Value::as_str) {
                    ws.flip = match f {
                        "Horizontal" => Flip { horizontal: true, vertical: false },
                        "Vertical" => Flip { horizontal: false, vertical: true },
                        "HorizontalAndVertical" => Flip { horizontal: true, vertical: true },
                        _ => Flip::default(),
                    };
                }
                for key in
                    ["float_override", "window_container_behaviour", "apply_window_based_work_area_offset", "layer"]
                {
                    if w.get(key).is_some() {
                        report.skipped(
                            SRC,
                            format!("{ctx}.{key}: per-workspace overrides of this option are not supported"),
                        );
                    }
                }
                for (key, enforce) in
                    [("initial_workspace_rules", Enforce::Initial), ("workspace_rules", Enforce::Always)]
                {
                    for (ri, item) in w.get(key).and_then(Value::as_array).into_iter().flatten().enumerate() {
                        match rules::convert(item) {
                            Ok(mut rule) => {
                                rule.workspace = Some(WorkspaceRef::Name(name.clone()));
                                rule.monitor = Some(MonitorRef::Index(mi));
                                rule.enforce = enforce;
                                report.migrated(
                                    SRC,
                                    format!("{ctx}.{key}[{ri}]: {} → workspace \"{name}\"", rules::describe(&rule)),
                                );
                                cfg.rules.push(rule);
                            }
                            Err(e) => report.skipped(SRC, format!("{ctx}.{key}[{ri}]: {e}")),
                        }
                    }
                }
                ms.workspaces.push(ws);
            }
            report.migrated(SRC, format!("monitors[{mi}] with {} workspace(s)", ms.workspaces.len()));
            cfg.monitors.push(ms);
        }
        // Disambiguate workspace names that komorebi allowed to repeat on one monitor.
        for (mi, m) in cfg.monitors.iter_mut().enumerate() {
            let mut seen = std::collections::BTreeSet::new();
            for ws in &mut m.workspaces {
                let mut name = ws.name.clone();
                let mut n = 2;
                while !seen.insert(name.to_lowercase()) {
                    name = format!("{} ({n})", ws.name);
                    n += 1;
                }
                if name != ws.name {
                    report.approximated(
                        SRC,
                        format!("monitors[{mi}]: duplicate workspace name '{}' renamed to '{name}'", ws.name),
                    );
                    ws.name = name;
                }
            }
        }
    }

    // ---- rules -------------------------------------------------------------------------
    let ignore = |r: &mut Rule| r.action = Some(RuleAction::Ignore);
    rule_list(&root, "ignore_rules", report, ignore, cfg, "action = \"ignore\"");
    rule_list(&root, "manage_rules", report, |r| r.action = Some(RuleAction::Manage), cfg, "action = \"manage\"");
    rule_list(
        &root,
        "floating_applications",
        report,
        |r| r.action = Some(RuleAction::Float),
        cfg,
        "action = \"float\"",
    );
    rule_list(
        &root,
        "layered_applications",
        report,
        |r| {
            r.action = Some(RuleAction::Manage);
            r.options.push(RuleOption::Layered);
        },
        cfg,
        "options = [\"layered\"]",
    );
    rule_list(
        &root,
        "tray_and_multi_window_applications",
        report,
        |r| r.options.push(RuleOption::TrayAndMultiWindow),
        cfg,
        "options = [\"tray-and-multi-window\"]",
    );
    rule_list(
        &root,
        "object_name_change_applications",
        report,
        |r| r.options.push(RuleOption::ObjectNameChange),
        cfg,
        "options = [\"object-name-change\"]",
    );
    rule_list(
        &root,
        "slow_application_identifiers",
        report,
        |r| r.options.push(RuleOption::SlowStart),
        cfg,
        "options = [\"slow-start\"]",
    );
    rule_list(
        &root,
        "border_overflow_applications",
        report,
        |r| r.options.push(RuleOption::BorderOverflow),
        cfg,
        "options = [\"border-overflow\"] (no effect)",
    );
    rule_list(
        &root,
        "transparency_ignore_rules",
        report,
        |r| r.transparency = Some(false),
        cfg,
        "transparency = false",
    );
    for key in [
        "ignore_rules",
        "manage_rules",
        "floating_applications",
        "layered_applications",
        "tray_and_multi_window_applications",
        "object_name_change_applications",
        "slow_application_identifiers",
        "border_overflow_applications",
        "transparency_ignore_rules",
    ] {
        if root.contains_key(key) {
            handled.push(key);
        }
    }

    // ---- references to other files ------------------------------------------------------
    if root.contains_key("app_specific_configuration_path") {
        handled.push("app_specific_configuration_path");
        report.migrated(
            SRC,
            "app_specific_configuration_path: pass the file with --applications (auto-detected next to komorebi.json)",
        );
    }
    if root.contains_key("bar_configurations") {
        handled.push("bar_configurations");
        report.approximated(SRC, "bar_configurations: only one bar configuration is migrated (pass it with --bar)");
    }
    for key in ["invisible_borders", "active_window_border", "active_window_border_colours"] {
        if root.contains_key(key) {
            handled.push(key);
            report.skipped(SRC, format!("{key} is a deprecated komorebi option and was ignored"));
        }
    }

    for key in root.keys() {
        if !handled.contains(&key.as_str()) {
            report.skipped(SRC, format!("option '{key}' has no Tessera equivalent and was not migrated"));
        }
    }
}

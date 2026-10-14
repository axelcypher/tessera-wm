//! `komorebi.json` → `tessera.toml`.
//!
//! Every key of every object (top level, monitors, workspaces, animation, stackbar, theme, ...)
//! is either converted or listed in the report: objects are read through [`Obj`], which reports
//! every key that was not looked at.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value};
use tessera_core::Color;
use tessera_core::geometry::Sides;
use tessera_core::layout::{ColumnKind, ColumnSplit, CustomColumn, CustomLayout, Flip, Layout};
use tessera_core::rules::{Enforce, MonitorRef, Rule, RuleAction, RuleOption, WorkspaceRef};
use tessera_core::settings::{
    BorderImplementation, BorderStyle, CrossMonitorMove, Easing, HidingBehaviour, LayoutRule, MonitorMatch,
    MonitorSettings, NewWindowBehaviour, StackbarMode, UnmanagedWindowOperation, WorkspaceSettings,
};

use super::{MigrationReport, Obj, rules, theme};
use crate::Config;

const SRC: &str = "komorebi.json";

/// komorebi's default container and workspace padding (physical pixels).
const KOMOREBI_DEFAULT_PADDING: i32 = 10;

/// What the bar reconciliation needs to know about the migrated `komorebi.json`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Facts {
    /// A global or per-monitor work area offset reserves space at the top (e.g. for a bar).
    pub(super) top_offset: bool,
}

/// komorebi work area offsets subtract `right`/`bottom` from the width/height after moving the
/// origin by `left`/`top`; Tessera offsets are plain insets. Values come from user input, so the
/// arithmetic saturates.
pub(super) fn offset(v: &Value) -> Option<Sides> {
    let get = |k: &str| {
        v.get(k).and_then(Value::as_i64).map_or(0, |x| x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    };
    v.is_object().then(|| {
        let (l, t, r, b) = (get("left"), get("top"), get("right"), get("bottom"));
        Sides { left: l, top: t, right: r.saturating_sub(l), bottom: b.saturating_sub(t) }
    })
}

/// Parses a komorebi colour: `"#rrggbb"`, `{ "r": .., "g": .., "b": .. }` or a `0x00BBGGRR` number.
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

fn clamp_i32(v: i64, min: i32, max: i32) -> i32 {
    v.clamp(i64::from(min), i64::from(max)) as i32
}

fn parse_layout(name: &str, report: &mut MigrationReport, ctx: &str) -> Option<Layout> {
    // Custom layouts are referenced with `custom_layout`; Tessera's `custom:<name>` syntax is not a
    // komorebi layout name.
    match name.parse::<Layout>() {
        Ok(l) if !matches!(l, Layout::Custom(_)) => Some(l),
        _ => {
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

fn custom_layout_base_name(path: &str) -> String {
    let stem =
        Path::new(&path.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let cleaned: String =
        stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    if cleaned.is_empty() { "custom".into() } else { cleaned.to_lowercase() }
}

/// State shared by the conversion of all workspaces.
struct Context<'a> {
    layout_files: &'a BTreeMap<String, String>,
    /// Custom layout file path (as written) → name of the converted `[layouts.<name>]`.
    custom_names: BTreeMap<String, Option<String>>,
}

impl Context<'_> {
    /// Converts a custom layout file once and returns its layout. Different files with the same
    /// file name get distinct names (`wide`, `wide-2`, ...).
    fn resolve_custom(
        &mut self,
        path: &str,
        cfg: &mut Config,
        report: &mut MigrationReport,
        ctx: &str,
    ) -> Option<Layout> {
        if let Some(known) = self.custom_names.get(path) {
            return known.clone().map(Layout::Custom);
        }
        let base = custom_layout_base_name(path);
        let mut name = base.clone();
        let mut n = 2;
        while cfg.layouts.contains_key(&name) {
            name = format!("{base}-{n}");
            n += 1;
        }
        let result = match self.layout_files.get(path) {
            None => {
                report.skipped(
                    SRC,
                    format!(
                        "{ctx}: custom layout file '{path}' was not found; convert it manually into [layouts.{name}]"
                    ),
                );
                None
            }
            Some(text) => match convert_custom_layout(text) {
                Ok(layout) => {
                    cfg.layouts.insert(name.clone(), layout);
                    if name == base {
                        report.migrated(SRC, format!("{ctx}: custom layout '{path}' → [layouts.{name}]"));
                    } else {
                        report.approximated(
                            SRC,
                            format!("{ctx}: custom layout '{path}' → [layouts.{name}] (renamed: another file is also called '{base}')"),
                        );
                    }
                    Some(name)
                }
                Err(e) => {
                    report.skipped(SRC, format!("{ctx}: custom layout '{path}': {e}"));
                    None
                }
            },
        };
        self.custom_names.insert(path.to_owned(), result.clone());
        result.map(Layout::Custom)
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

/// Converts the rule list under `key` (if present).
fn rule_list(
    key: &str,
    list: Option<&Value>,
    report: &mut MigrationReport,
    apply: impl Fn(&mut Rule),
    cfg: &mut Config,
    what: &str,
) {
    let Some(list) = list else { return };
    let Some(items) = list.as_array() else {
        report.skipped(SRC, format!("{key}: expected an array of rules"));
        return;
    };
    for (i, item) in items.iter().enumerate() {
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

/// Converts `komorebi.json`. `applications_given` tells whether the file referenced by
/// `app_specific_configuration_path` is part of the migration.
pub(super) fn migrate(
    text: &str,
    layout_files: &BTreeMap<String, String>,
    applications_given: bool,
    cfg: &mut Config,
    report: &mut MigrationReport,
) -> Facts {
    let root: Map<String, Value> = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => o,
        Ok(_) => {
            report.skipped(SRC, "the file does not contain a JSON object");
            return Facts::default();
        }
        Err(e) => {
            report.skipped(SRC, format!("cannot parse: {e}"));
            return Facts::default();
        }
    };
    let mut top = Obj::new(&root, "");
    top.take("$schema");
    let mut facts = Facts::default();
    report.approximated(
        SRC,
        "options that komorebi.json does not set use Tessera's defaults, which can differ from komorebi's \
         (see docs/migration.md)",
    );

    general(&mut top, cfg, report, &mut facts);
    paddings(&mut top, cfg, report);
    borders(&mut top, cfg, report);
    effects(&mut top, cfg, report);
    if let Some(t) = top.get("theme") {
        theme::apply_komorebi_theme(t, cfg, report, SRC);
    }
    let mut ctx = Context { layout_files, custom_names: BTreeMap::new() };
    monitors(&mut top, &mut ctx, cfg, report, &mut facts);
    rule_lists(&mut top, cfg, report);

    // ---- references to other files ------------------------------------------------------
    if let Some(v) = top.get("app_specific_configuration_path") {
        if applications_given {
            report.migrated(SRC, format!("app_specific_configuration_path {v} (the file was migrated)"));
        } else {
            report.skipped(
                SRC,
                format!("app_specific_configuration_path {v}: the file was not found; pass it with --applications"),
            );
        }
    }
    if top.get("bar_configurations").is_some() {
        report.approximated(SRC, "bar_configurations: only one bar configuration is migrated (pass it with --bar)");
    }
    for key in ["invisible_borders", "active_window_border", "active_window_border_colours"] {
        if top.take(key) {
            report.skipped(SRC, format!("{key} is a deprecated komorebi option and was ignored"));
        }
    }
    top.finish(SRC, report);
    facts
}

fn general(top: &mut Obj<'_>, cfg: &mut Config, report: &mut MigrationReport, facts: &mut Facts) {
    if let Some(v) = top.get("window_hiding_behaviour").and_then(Value::as_str) {
        cfg.general.window_hiding = match v {
            "Minimize" => HidingBehaviour::Minimize,
            "Hide" => HidingBehaviour::Hide,
            _ => {
                report.approximated(
                    SRC,
                    format!(
                        "window_hiding_behaviour '{v}' → \"hide\" (cloaking relies on undocumented Windows APIs and is not used)"
                    ),
                );
                HidingBehaviour::Hide
            }
        };
        if matches!(v, "Minimize" | "Hide") {
            report.migrated(SRC, format!("window_hiding_behaviour = {v}"));
        }
    }
    if let Some(v) = top.get("cross_monitor_move_behaviour").and_then(Value::as_str) {
        match v {
            "Swap" => cfg.general.cross_monitor_move = CrossMonitorMove::Swap,
            "NoOp" => cfg.general.cross_monitor_move = CrossMonitorMove::NoOp,
            "Insert" => cfg.general.cross_monitor_move = CrossMonitorMove::Insert,
            other => {
                report.skipped(SRC, format!("cross_monitor_move_behaviour: unknown value '{other}'"));
            }
        }
        report.migrated(SRC, format!("cross_monitor_move_behaviour = {v}"));
    }
    if let Some(v) = top.get("window_container_behaviour").and_then(Value::as_str) {
        cfg.general.new_window = if v == "Append" { NewWindowBehaviour::Append } else { NewWindowBehaviour::Create };
        report.migrated(SRC, format!("window_container_behaviour = {v}"));
    }
    if let Some(v) = top.get("unmanaged_window_operation_behaviour").and_then(Value::as_str) {
        cfg.general.unmanaged_window_operation =
            if v == "Op" { UnmanagedWindowOperation::Op } else { UnmanagedWindowOperation::NoOp };
        report.migrated(SRC, format!("unmanaged_window_operation_behaviour = {v}"));
    }
    if let Some(v) = top.get("float_override").and_then(Value::as_bool) {
        cfg.general.float_override = v;
        report.migrated(SRC, format!("float_override = {v}"));
    }
    if let Some(v) = top.get("resize_delta").and_then(Value::as_i64) {
        cfg.general.resize_delta = clamp_i32(v, 1, 2000);
        report.migrated(SRC, format!("resize_delta = {v}"));
    }
    if let Some(v) = top.get("mouse_follows_focus").and_then(Value::as_bool) {
        cfg.general.mouse_follows_focus = v;
        report.migrated(SRC, format!("mouse_follows_focus = {v}"));
    }
    if let Some(v) = top.get("focus_follows_mouse") {
        cfg.general.focus_follows_mouse = !v.is_null() && v.as_bool() != Some(false);
        report.migrated(SRC, format!("focus_follows_mouse = {}", cfg.general.focus_follows_mouse));
    }
    if let Some(v) = top.get("global_work_area_offset").and_then(offset) {
        cfg.general.global_work_area_offset = v;
        facts.top_offset |= v.top > 0;
        report.migrated(
            SRC,
            "global_work_area_offset (converted from komorebi's width/height subtraction to plain insets)",
        );
    }
    if let Some(v) = top.get("slow_application_compensation_time").and_then(Value::as_u64) {
        cfg.general.slow_start_delay_ms = v.min(10_000);
        report.migrated(SRC, format!("slow_application_compensation_time → general.slow_start_delay_ms = {v}"));
    }
}

fn paddings(top: &mut Obj<'_>, cfg: &mut Config, report: &mut MigrationReport) {
    let workspace = top.get("default_workspace_padding").and_then(Value::as_i64);
    let container = top.get("default_container_padding").and_then(Value::as_i64);
    // komorebi's defaults differ from Tessera's (10 physical pixels vs. 8 DPI scaled pixels), so
    // they are written explicitly even when komorebi.json does not set them.
    cfg.layout.workspace_padding = workspace.map_or(KOMOREBI_DEFAULT_PADDING, |v| clamp_i32(v, 0, 500));
    cfg.layout.container_padding = container.map_or(KOMOREBI_DEFAULT_PADDING, |v| clamp_i32(v, 0, 500));
    cfg.layout.scale_with_dpi = false;
    let note =
        if workspace.is_none() || container.is_none() { " (komorebi's default of 10 px where unset)" } else { "" };
    report.migrated(
        SRC,
        format!(
            "paddings: workspace {} / container {}{note}; layout.scale_with_dpi = false keeps komorebi's physical pixel gaps",
            cfg.layout.workspace_padding, cfg.layout.container_padding
        ),
    );
}

fn borders(top: &mut Obj<'_>, cfg: &mut Config, report: &mut MigrationReport) {
    if let Some(v) = top.get("border").and_then(Value::as_bool) {
        cfg.border.enabled = v;
        report.migrated(SRC, format!("border = {v}"));
    }
    if let Some(v) = top.get("border_width").and_then(Value::as_i64) {
        cfg.border.width = clamp_i32(v, 0, 50);
        report.migrated(SRC, format!("border_width = {v}"));
    }
    if let Some(v) = top.get("border_offset").and_then(Value::as_i64) {
        cfg.border.offset = clamp_i32(v, -50, 50);
        report.migrated(SRC, format!("border_offset = {v}"));
    }
    if let Some(colours) = top.get("border_colours").and_then(Value::as_object) {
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
                other => {
                    report.skipped(SRC, format!("border_colours.{other} has no Tessera equivalent"));
                    continue;
                }
            }
            report.migrated(SRC, format!("border_colours.{k}"));
        }
    }
    if let Some(v) = top.get("border_style").and_then(Value::as_str) {
        cfg.border.style = match v {
            "Rounded" => BorderStyle::Rounded,
            "Square" => BorderStyle::Square,
            _ => BorderStyle::System,
        };
        report.migrated(SRC, format!("border_style = {v}"));
    }
    if let Some(v) = top.get("border_implementation").and_then(Value::as_str) {
        cfg.border.implementation =
            if v == "Windows" { BorderImplementation::System } else { BorderImplementation::Overlay };
        report.migrated(SRC, format!("border_implementation {v} → {:?}", cfg.border.implementation));
    }
    if top.take("border_z_order") {
        report.skipped(
            SRC,
            "border_z_order is not needed (overlay borders are always placed directly behind the window)",
        );
    }
}

fn effects(top: &mut Obj<'_>, cfg: &mut Config, report: &mut MigrationReport) {
    if let Some(v) = top.get("transparency").and_then(Value::as_bool) {
        cfg.transparency.enabled = v;
        report.migrated(SRC, format!("transparency = {v}"));
    }
    if let Some(v) = top.get("transparency_alpha").and_then(Value::as_u64) {
        cfg.transparency.alpha = u8::try_from(v).unwrap_or(u8::MAX);
        report.migrated(SRC, format!("transparency_alpha = {v}"));
    }
    if let Some(a) = top.get("animation").and_then(Value::as_object) {
        let mut a = Obj::new(a, "animation");
        if let Some(v) = a.get("enabled").and_then(bool_or_first) {
            cfg.animation.enabled = v;
        }
        if let Some(v) = a.get("duration").and_then(num_or_first) {
            cfg.animation.duration_ms = (v.max(0.0) as u32).min(2000);
        }
        if let Some(v) = a.get("fps").and_then(num_or_first) {
            cfg.animation.fps = (v.max(0.0) as u32).clamp(1, 240);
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
        a.finish(SRC, report);
    }
    if let Some(s) = top.get("stackbar").and_then(Value::as_object) {
        let mut s = Obj::new(s, "stackbar");
        if let Some(v) = s.get("mode").and_then(Value::as_str) {
            cfg.stackbar.mode = match v {
                "Always" => StackbarMode::Always,
                "Never" => StackbarMode::Never,
                _ => StackbarMode::OnStack,
            };
        }
        if let Some(v) = s.get("height").and_then(Value::as_i64) {
            cfg.stackbar.height = clamp_i32(v, 8, 200);
        }
        if let Some(t) = s.get("tabs").and_then(Value::as_object) {
            let mut t = Obj::new(t, "stackbar.tabs");
            if let Some(v) = t.get("width").and_then(Value::as_i64) {
                cfg.stackbar.tab_width = clamp_i32(v, 20, 2000);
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
            t.finish(SRC, report);
        }
        report.migrated(SRC, "stackbar");
        s.finish(SRC, report);
    }
}

/// Monitor index preferences: index → device id or serial number.
fn preferences(top: &mut Obj<'_>, report: &mut MigrationReport) -> BTreeMap<usize, String> {
    let mut out = BTreeMap::new();
    for key in ["display_index_preferences", "monitor_index_preferences"] {
        let Some(p) = top.get(key) else { continue };
        let Some(p) = p.as_object() else {
            report.skipped(SRC, format!("{key}: expected an object"));
            continue;
        };
        for (k, v) in p {
            match (k.parse::<usize>(), v) {
                (Ok(i), Value::String(id)) => {
                    out.insert(i, id.clone());
                }
                (Ok(_), Value::Object(_)) => report.skipped(
                    SRC,
                    format!("{key}.{k}: rectangle based monitor preferences are not supported; use [monitors.match]"),
                ),
                _ => report.skipped(SRC, format!("{key}.{k}: unrecognised value {v}")),
            }
        }
    }
    out
}

/// komorebi matches a preference against the monitor's serial number *or* its device id. Device
/// ids (`DEL4310-5&1a6c0954&0&UID209155`) contain `&` or `UID`; anything else is a serial number.
pub(super) fn monitor_match_for(preference: &str) -> MonitorMatch {
    let upper = preference.to_ascii_uppercase();
    if preference.contains('&') || upper.contains("UID") || preference.contains('#') || preference.contains('\\') {
        MonitorMatch { id: Some(preference.to_owned()), ..MonitorMatch::default() }
    } else {
        MonitorMatch { serial: Some(preference.to_owned()), ..MonitorMatch::default() }
    }
}

/// A workspace whose rules are created after all names are final.
struct PendingRules<'a> {
    monitor: usize,
    workspace: usize,
    ctx: String,
    lists: Vec<(&'static str, Enforce, &'a Value)>,
}

#[allow(clippy::too_many_lines)]
fn monitors(
    top: &mut Obj<'_>,
    ctx: &mut Context<'_>,
    cfg: &mut Config,
    report: &mut MigrationReport,
    facts: &mut Facts,
) {
    let preferences = preferences(top, report);
    let Some(monitors) = top.get("monitors") else {
        for (i, p) in &preferences {
            report.skipped(SRC, format!("display_index_preferences.{i} = {p:?}: there is no monitors[{i}] entry"));
        }
        return;
    };
    let Some(monitors) = monitors.as_array() else {
        report.skipped(SRC, "monitors: expected an array");
        return;
    };
    let mut pending = Vec::new();
    let mut scrolling_columns: BTreeSet<usize> = BTreeSet::new();
    for (mi, m) in monitors.iter().enumerate() {
        let mctx = format!("monitors[{mi}]");
        let Some(m) = m.as_object() else {
            report.skipped(SRC, format!("{mctx}: expected an object"));
            cfg.monitors.push(MonitorSettings::default());
            continue;
        };
        let mut mo = Obj::new(m, mctx.clone());
        let mut ms = MonitorSettings::default();
        if let Some(id) = preferences.get(&mi) {
            ms.matcher = monitor_match_for(id);
            let field = if ms.matcher.serial.is_some() { "serial" } else { "id" };
            report.migrated(SRC, format!("display_index_preferences.{mi} → monitors[{mi}].match.{field} = {id:?}"));
        }
        if let Some(o) = mo.get("work_area_offset").and_then(offset) {
            ms.work_area_offset = o;
            facts.top_offset |= o.top > 0;
            report.migrated(SRC, format!("{mctx}.work_area_offset"));
        }
        for key in ["window_based_work_area_offset", "window_based_work_area_offset_limit"] {
            if mo.take(key) {
                report.skipped(SRC, format!("{mctx}.{key} is not supported"));
            }
        }
        // Monitor wide paddings apply to the workspaces that do not set their own.
        let monitor_container = mo.get("container_padding").and_then(Value::as_i64).map(|p| clamp_i32(p, 0, 500));
        let monitor_workspace = mo.get("workspace_padding").and_then(Value::as_i64).map(|p| clamp_i32(p, 0, 500));
        if monitor_container.is_some() || monitor_workspace.is_some() {
            report.migrated(SRC, format!("{mctx} paddings → the paddings of its workspaces"));
        }
        let workspaces = match mo.get("workspaces") {
            Some(Value::Array(list)) => list.as_slice(),
            Some(other) => {
                report.skipped(SRC, format!("{mctx}.workspaces: expected an array, found {other}"));
                &[]
            }
            None => &[],
        };
        for (wi, w) in workspaces.iter().enumerate() {
            let wctx = format!("{mctx}.workspaces[{wi}]");
            let Some(w) = w.as_object() else {
                report.skipped(SRC, format!("{wctx}: expected an object"));
                continue;
            };
            let mut wo = Obj::new(w, wctx.clone());
            let name = match wo.get("name").and_then(Value::as_str) {
                Some(n) if !n.trim().is_empty() => n.to_owned(),
                Some(_) => {
                    report.approximated(SRC, format!("{wctx}: empty workspace name replaced by '{}'", wi + 1));
                    format!("{}", wi + 1)
                }
                None => format!("{}", wi + 1),
            };
            let mut ws = WorkspaceSettings::named(name);
            if let Some(l) = wo.get("layout").and_then(Value::as_str) {
                ws.layout = parse_layout(l, report, &wctx);
            }
            if let Some(p) = wo.get("custom_layout").and_then(Value::as_str)
                && let Some(l) = ctx.resolve_custom(p, cfg, report, &wctx)
            {
                ws.layout = Some(l);
            }
            if let Some(rules) = wo.get("layout_rules").and_then(Value::as_object) {
                for (threshold, layout) in rules {
                    let (Ok(n), Some(l)) = (threshold.parse::<usize>(), layout.as_str()) else {
                        report.skipped(SRC, format!("{wctx}.layout_rules.{threshold}: unrecognised entry {layout}"));
                        continue;
                    };
                    if let Some(layout) = parse_layout(l, report, &wctx) {
                        ws.layout_rules.push(LayoutRule { min_windows: n, layout });
                    }
                }
            }
            if let Some(rules) = wo.get("custom_layout_rules").and_then(Value::as_object) {
                for (threshold, path) in rules {
                    let (Ok(n), Some(p)) = (threshold.parse::<usize>(), path.as_str()) else {
                        report
                            .skipped(SRC, format!("{wctx}.custom_layout_rules.{threshold}: unrecognised entry {path}"));
                        continue;
                    };
                    if let Some(layout) = ctx.resolve_custom(p, cfg, report, &wctx) {
                        ws.layout_rules.push(LayoutRule { min_windows: n, layout });
                    }
                }
            }
            ws.layout_rules.sort_by_key(|r| r.min_windows);
            ws.container_padding =
                wo.get("container_padding").and_then(Value::as_i64).map(|p| clamp_i32(p, 0, 500)).or(monitor_container);
            ws.workspace_padding =
                wo.get("workspace_padding").and_then(Value::as_i64).map(|p| clamp_i32(p, 0, 500)).or(monitor_workspace);
            if let Some(t) = wo.get("tile").and_then(Value::as_bool) {
                ws.tiling = t;
            }
            if let Some(f) = wo.get("layout_flip").and_then(Value::as_str) {
                ws.flip = match f {
                    "Horizontal" => Flip { horizontal: true, vertical: false },
                    "Vertical" => Flip { horizontal: false, vertical: true },
                    "HorizontalAndVertical" => Flip { horizontal: true, vertical: true },
                    _ => Flip::default(),
                };
            }
            if let Some(options) = wo.get("layout_options") {
                layout_options(options, &wctx, &mut scrolling_columns, report);
            }
            for key in [
                "float_override",
                "window_container_behaviour",
                "window_container_behaviour_rules",
                "apply_window_based_work_area_offset",
                "floating_layer_behaviour",
                "layer",
                "work_area_offset",
                "wallpaper",
            ] {
                if wo.take(key) {
                    report.skipped(
                        SRC,
                        format!("{wctx}.{key}: per-workspace overrides of this option are not supported"),
                    );
                }
            }
            let lists: Vec<(&'static str, Enforce, &Value)> =
                [("initial_workspace_rules", Enforce::Initial), ("workspace_rules", Enforce::Always)]
                    .into_iter()
                    .filter_map(|(key, enforce)| wo.get(key).map(|v| (key, enforce, v)))
                    .collect();
            if !lists.is_empty() {
                pending.push(PendingRules { monitor: mi, workspace: ms.workspaces.len(), ctx: wctx.clone(), lists });
            }
            wo.finish(SRC, report);
            ms.workspaces.push(ws);
        }
        for key in ["wallpaper", "floating_layer_behaviour"] {
            if mo.take(key) {
                report.skipped(SRC, format!("{mctx}.{key}: per-monitor overrides of this option are not supported"));
            }
        }
        mo.finish(SRC, report);
        report.migrated(SRC, format!("{mctx} with {} workspace(s)", ms.workspaces.len()));
        cfg.monitors.push(ms);
    }
    if preferences.is_empty() && cfg.monitors.len() > 1 {
        report.approximated(
            SRC,
            "monitors without display_index_preferences are assigned from left to right (komorebi uses the Windows \
             enumeration order); add [monitors.match] entries if the order differs",
        );
    }
    for (i, p) in &preferences {
        if *i >= cfg.monitors.len() {
            report.skipped(SRC, format!("display_index_preferences.{i} = {p:?}: there is no monitors[{i}] entry"));
        }
    }
    match scrolling_columns.len() {
        0 => {}
        1 => {
            let columns = scrolling_columns.first().copied().unwrap_or(2);
            cfg.layout.scrolling_columns = columns.clamp(1, 8);
            report.approximated(
                SRC,
                format!("layout_options.scrolling.columns = {columns} → layout.scrolling_columns (applies to every workspace)"),
            );
        }
        _ => {
            let columns = scrolling_columns.iter().max().copied().unwrap_or(2);
            cfg.layout.scrolling_columns = columns.clamp(1, 8);
            report.approximated(
                SRC,
                format!(
                    "layout_options.scrolling.columns differs between workspaces ({scrolling_columns:?}); \
                     layout.scrolling_columns = {} applies to every workspace",
                    cfg.layout.scrolling_columns
                ),
            );
        }
    }
    disambiguate_workspace_names(cfg, report);
    // Rules are created after renaming so that they reference the final names.
    for p in pending {
        let name = cfg.monitors[p.monitor].workspaces[p.workspace].name.clone();
        for (key, enforce, list) in p.lists {
            let Some(items) = list.as_array() else {
                report.skipped(SRC, format!("{}.{key}: expected an array of rules", p.ctx));
                continue;
            };
            for (ri, item) in items.iter().enumerate() {
                match rules::convert(item) {
                    Ok(mut rule) => {
                        rule.workspace = Some(WorkspaceRef::Name(name.clone()));
                        rule.monitor = Some(MonitorRef::Index(p.monitor));
                        rule.enforce = enforce;
                        report.migrated(
                            SRC,
                            format!("{}.{key}[{ri}]: {} → workspace \"{name}\"", p.ctx, rules::describe(&rule)),
                        );
                        cfg.rules.push(rule);
                    }
                    Err(e) => report.skipped(SRC, format!("{}.{key}[{ri}]: {e}", p.ctx)),
                }
            }
        }
    }
}

fn layout_options(options: &Value, wctx: &str, scrolling_columns: &mut BTreeSet<usize>, report: &mut MigrationReport) {
    let Some(map) = options.as_object() else {
        report.skipped(SRC, format!("{wctx}.layout_options: expected an object"));
        return;
    };
    let mut o = Obj::new(map, format!("{wctx}.layout_options"));
    if let Some(s) = o.get("scrolling").and_then(Value::as_object) {
        let mut s = Obj::new(s, format!("{wctx}.layout_options.scrolling"));
        if let Some(c) = s.get("columns").and_then(Value::as_u64) {
            scrolling_columns.insert(usize::try_from(c).unwrap_or(usize::MAX));
        }
        s.finish(SRC, report);
    }
    o.finish(SRC, report);
}

/// komorebi allows a workspace name to repeat on one monitor; Tessera does not.
fn disambiguate_workspace_names(cfg: &mut Config, report: &mut MigrationReport) {
    for (mi, m) in cfg.monitors.iter_mut().enumerate() {
        let originals: BTreeSet<String> = m.workspaces.iter().map(|w| w.name.to_lowercase()).collect();
        let mut seen = BTreeSet::new();
        for ws in &mut m.workspaces {
            let mut name = ws.name.clone();
            let mut n = 2;
            while !seen.insert(name.to_lowercase()) {
                name = format!("{} ({n})", ws.name);
                n += 1;
                // Never collide with a name that a later workspace has in the original file.
                while originals.contains(&name.to_lowercase()) {
                    name = format!("{} ({n})", ws.name);
                    n += 1;
                }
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

fn rule_lists(top: &mut Obj<'_>, cfg: &mut Config, report: &mut MigrationReport) {
    let ignore = |r: &mut Rule| r.action = Some(RuleAction::Ignore);
    rule_list("ignore_rules", top.get("ignore_rules"), report, ignore, cfg, "action = \"ignore\"");
    // `float_rules` is the name komorebi used for `ignore_rules` before 0.1.29 (still accepted).
    if let Some(list) = top.get("float_rules") {
        report.approximated(SRC, "float_rules is komorebi's old name of ignore_rules; migrated as action = \"ignore\"");
        rule_list("float_rules", Some(list), report, ignore, cfg, "action = \"ignore\"");
    }
    rule_list(
        "manage_rules",
        top.get("manage_rules"),
        report,
        |r| r.action = Some(RuleAction::Manage),
        cfg,
        "action = \"manage\"",
    );
    rule_list(
        "floating_applications",
        top.get("floating_applications"),
        report,
        |r| r.action = Some(RuleAction::Float),
        cfg,
        "action = \"float\"",
    );
    // `layered` only lifts the exclusion of WS_EX_LAYERED windows; forcing management would also
    // tile tooltips and popups of the application.
    rule_list(
        "layered_applications",
        top.get("layered_applications"),
        report,
        |r| r.options.push(RuleOption::Layered),
        cfg,
        "options = [\"layered\"]",
    );
    rule_list(
        "tray_and_multi_window_applications",
        top.get("tray_and_multi_window_applications"),
        report,
        |r| r.options.push(RuleOption::TrayAndMultiWindow),
        cfg,
        "options = [\"tray-and-multi-window\"]",
    );
    rule_list(
        "object_name_change_applications",
        top.get("object_name_change_applications"),
        report,
        |r| r.options.push(RuleOption::ObjectNameChange),
        cfg,
        "options = [\"object-name-change\"]",
    );
    rule_list(
        "slow_application_identifiers",
        top.get("slow_application_identifiers"),
        report,
        |r| r.options.push(RuleOption::SlowStart),
        cfg,
        "options = [\"slow-start\"]",
    );
    rule_list(
        "border_overflow_applications",
        top.get("border_overflow_applications"),
        report,
        |r| r.options.push(RuleOption::BorderOverflow),
        cfg,
        "options = [\"border-overflow\"] (no effect)",
    );
    rule_list(
        "transparency_ignore_rules",
        top.get("transparency_ignore_rules"),
        report,
        |r| r.transparency = Some(false),
        cfg,
        "transparency = false",
    );
}

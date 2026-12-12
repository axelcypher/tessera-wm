//! Semantic validation of a parsed configuration.
//!
//! Structural problems (unknown keys, wrong types, unparsable commands) are rejected by the TOML
//! parser with line numbers. This module checks everything that needs context: value ranges,
//! references between sections, duplicate hotkeys, regular expressions and so on.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tessera_core::layout::Layout;
use tessera_core::rules::{
    ConditionsMatch, FlatRule, MAX_ALTERNATIVES, MonitorRef, Rule, RuleSet, TooManyAlternatives, WindowVariant,
    WindowsMatch, WorkspaceRef,
};
use tessera_core::settings::{BorderImplementation, TransparencyMode};

use crate::Config;
use crate::bar::{BarMonitor, BarMonitorKeyword, BarMonitors, WidgetKind};
use crate::fx::RgbBackend;
use crate::hotkey::{Binding, Hotkey, app_key};

/// Severity of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// The configuration works, but probably not as intended.
    Warning,
    /// The configuration cannot be used.
    Error,
}

/// One validation finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// How serious the finding is.
    pub severity: Severity,
    /// Dotted path of the offending value, e.g. `monitors[0].workspaces[2].layout`.
    pub path: String,
    /// What is wrong and how to fix it.
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        write!(f, "{level}: {}: {}", self.path, self.message)
    }
}

struct Checker {
    out: Vec<Diagnostic>,
    /// Look for the files the configuration names (see [`validate_with`]).
    check_files: bool,
}

impl Default for Checker {
    fn default() -> Self {
        Self { out: Vec::new(), check_files: true }
    }
}

impl Checker {
    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.out.push(Diagnostic { severity: Severity::Error, path: path.into(), message: message.into() });
    }

    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.out.push(Diagnostic { severity: Severity::Warning, path: path.into(), message: message.into() });
    }

    fn range_i(&mut self, path: &str, v: i64, min: i64, max: i64) {
        if v < min || v > max {
            self.error(path, format!("must be between {min} and {max} (is {v})"));
        }
    }

    fn range_f(&mut self, path: &str, v: f64, min: f64, max: f64) {
        if !v.is_finite() || v < min || v > max {
            self.error(path, format!("must be between {} and {} (is {})", number(min), number(max), number(v)));
        }
    }

    fn layout(&mut self, path: &str, layout: &Layout, cfg: &Config) {
        if let Layout::Custom(name) = layout
            && !cfg.layouts.contains_key(name)
        {
            self.error(path, format!("custom layout '{name}' is not defined (add [layouts.{name}])"));
        }
    }
}

/// A number for a message: values that come from an `f32` are shown as written (`0.1`, not
/// `0.10000000149011612`).
fn number(v: f64) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let single = v as f32;
    if f64::from(single) == v { single.to_string() } else { v.to_string() }
}

/// Validates a configuration. Errors make the configuration unusable; warnings are reported.
#[must_use]
pub fn validate(cfg: &Config) -> Vec<Diagnostic> {
    validate_with(cfg, true)
}

/// Validates a configuration like [`validate`]; `check_files` warns about image and video files
/// the configuration names that do not exist (reading a file on a network drive that is away can
/// take about 20 seconds; the start of the FX service does without).
#[must_use]
pub fn validate_with(cfg: &Config, check_files: bool) -> Vec<Diagnostic> {
    let mut c = Checker { check_files, ..Checker::default() };
    general(&mut c, cfg);
    layouts(&mut c, cfg);
    monitors(&mut c, cfg);
    rules(&mut c, cfg);
    scratchpad_settings(&mut c, cfg);
    community_rules(&mut c, cfg);
    decorations(&mut c, cfg);
    hotkeys(&mut c, cfg);
    bar(&mut c, cfg);
    fx(&mut c, cfg);
    desktop_icons(&mut c, cfg);
    update(&mut c, cfg);
    credential_conflicts(&mut c, cfg);
    c.out
}

/// `[scratchpad]`: a `monitor` name that no `[[monitors]]` entry has (like a rule's `monitor`).
fn scratchpad_settings(c: &mut Checker, cfg: &Config) {
    if let Some(MonitorRef::Name(n)) = &cfg.scratchpad.monitor
        && !cfg.monitors.iter().any(|m| m.name.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(n)))
    {
        c.warn(
            "scratchpad.monitor",
            format!(
                "no [[monitors]] entry is named '{n}' (falls back to a substring match of the monitor's model name)"
            ),
        );
    }
}

/// Fields of status tiles whose Credential Manager entries differ only in case but come from
/// different Vault fields, or that take the name of the update token's entry: an error at each
/// field (none of them is read, see [`crate::credentials::Conflict`]).
fn credential_conflicts(c: &mut Checker, cfg: &Config) {
    for conflict in crate::credentials::conflicts(cfg) {
        let message = if conflict.is_update_token() {
            format!(
                "the entry {} is the update token's; name another field in Vault",
                crate::credentials::UPDATE_TOKEN_TARGET
            )
        } else {
            format!(
                "the Windows Credential Manager does not tell entry names apart that differ only in case: {} \
                 would hold the values of {}; spell the paths the same way or choose different ones",
                conflict.target,
                conflict.sources().join(" and ")
            )
        };
        for u in &conflict.uses {
            c.error(u.path(), message.clone());
        }
    }
}

fn general(c: &mut Checker, cfg: &Config) {
    let g = &cfg.general;
    c.range_i("general.resize_delta", i64::from(g.resize_delta), 1, 2000);
    c.range_i("general.slow_start_delay_ms", g.slow_start_delay_ms as i64, 0, 10_000);
    if g.default_workspaces.is_empty() {
        c.error("general.default_workspaces", "needs at least one workspace name");
    }
    let mut seen = BTreeSet::new();
    for (i, n) in g.default_workspaces.iter().enumerate() {
        if n.trim().is_empty() {
            c.error(format!("general.default_workspaces[{i}]"), "workspace names must not be empty");
        } else if !seen.insert(n.to_lowercase()) {
            c.error(format!("general.default_workspaces[{i}]"), format!("duplicate workspace name '{n}'"));
        }
    }
    let o = g.global_work_area_offset;
    for (k, v) in [("left", o.left), ("top", o.top), ("right", o.right), ("bottom", o.bottom)] {
        c.range_i(&format!("general.global_work_area_offset.{k}"), i64::from(v), -2000, 2000);
    }
    c.range_i("daemon.log_retention_days", i64::from(cfg.daemon.log_retention_days), 1, 365);
}

fn layouts(c: &mut Checker, cfg: &Config) {
    let l = &cfg.layout;
    c.range_i("layout.container_padding", i64::from(l.container_padding), 0, 500);
    c.range_i("layout.workspace_padding", i64::from(l.workspace_padding), 0, 500);
    c.range_i("layout.scrolling_columns", l.scrolling_columns as i64, 1, 8);
    c.layout("layout.default", &l.default, cfg);
    for (i, layout) in l.cycle.iter().enumerate() {
        c.layout(&format!("layout.cycle[{i}]"), layout, cfg);
    }
    for (name, custom) in &cfg.layouts {
        if name.trim().is_empty() || name.contains(char::is_whitespace) {
            c.error(format!("layouts.{name}"), "custom layout names must not contain whitespace");
        }
        if let Err(e) = custom.validate() {
            c.error(format!("layouts.{name}"), e.to_string());
        }
    }
}

fn monitors(c: &mut Checker, cfg: &Config) {
    let mut global_names: BTreeMap<String, usize> = BTreeMap::new();
    let mut aliases = BTreeSet::new();
    for (mi, m) in cfg.monitors.iter().enumerate() {
        let base = format!("monitors[{mi}]");
        if let Some(alias) = &m.name
            && !aliases.insert(alias.to_lowercase())
        {
            c.error(format!("{base}.name"), format!("duplicate monitor name '{alias}'"));
        }
        if let Some(i) = m.matcher.index {
            c.range_i(&format!("{base}.match.index"), i as i64, 0, 31);
        }
        let mut local = BTreeSet::new();
        for (wi, ws) in m.workspaces.iter().enumerate() {
            let wbase = format!("{base}.workspaces[{wi}]");
            if ws.name.trim().is_empty() {
                c.error(format!("{wbase}.name"), "workspace names must not be empty");
                continue;
            }
            let lower = ws.name.to_lowercase();
            if !local.insert(lower.clone()) {
                c.error(format!("{wbase}.name"), format!("duplicate workspace name '{}' on this monitor", ws.name));
            }
            if let Some(prev) = global_names.insert(lower, mi)
                && prev != mi
            {
                c.warn(
                        format!("{wbase}.name"),
                        format!("workspace name '{}' is also used on monitor {prev}; named commands pick the focused monitor first", ws.name),
                    );
            }
            if let Some(layout) = &ws.layout {
                c.layout(&format!("{wbase}.layout"), layout, cfg);
            }
            for (ri, r) in ws.layout_rules.iter().enumerate() {
                c.layout(&format!("{wbase}.layout_rules[{ri}].layout"), &r.layout, cfg);
            }
            if let Some(p) = ws.container_padding {
                c.range_i(&format!("{wbase}.container_padding"), i64::from(p), 0, 500);
            }
            if let Some(p) = ws.workspace_padding {
                c.range_i(&format!("{wbase}.workspace_padding"), i64::from(p), 0, 500);
            }
        }
    }
}

fn rules(c: &mut Checker, cfg: &Config) {
    // Compile every rule and every window variant on its own so that all broken rules are
    // reported, not just the first.
    for (i, rule) in cfg.rules.iter().enumerate() {
        if !rule.apps.is_empty() && app_group(c, i, rule) {
            continue;
        }
        let mut broken: BTreeSet<String> = BTreeSet::new();
        for (w, v) in rule.windows.iter().enumerate() {
            if v.class.is_none() && v.title.is_none() && v.path.is_none() {
                let path = format!("rules[{i}].windows[{w}]");
                c.error(&path, "the window variant has no condition (set class, title or path)");
                broken.insert(path);
            }
        }
        let flats = match rule.expand() {
            Ok(flats) => flats,
            Err(TooManyAlternatives) => {
                c.error(
                    format!("rules[{i}]"),
                    format!(
                        "too many alternatives: `any` lists and `match = \"any\"` combine to more than \
                         {MAX_ALTERNATIVES} rules; split the rule"
                    ),
                );
                continue;
            }
        };
        for FlatRule { window, rule: flat } in &flats {
            let path = match window {
                Some(w) => format!("rules[{i}].windows[{w}]"),
                None => format!("rules[{i}]"),
            };
            // Alternatives of one rule or variant share its problems: reported once.
            if broken.contains(&path) {
                continue;
            }
            if let Err(e) = RuleSet::compile(std::slice::from_ref(flat)) {
                // The compiler numbers the rule within the slice it was given (always 0 here).
                let message = e.to_string();
                let message =
                    message.strip_prefix("rule 0").map_or_else(|| message.clone(), |rest| format!("rule {i}{rest}"));
                c.error(&path, message);
                broken.insert(path);
            }
        }
        // `match = "any"` needs two conditions to choose from (the rule's exe always counts).
        let count = |conditions: [bool; 3]| conditions.iter().filter(|c| **c).count();
        if rule.conditions == ConditionsMatch::Any
            && rule.apps.is_empty()
            && count([rule.class.is_some(), rule.title.is_some(), rule.path.is_some()]) < 2
        {
            c.warn(
                format!("rules[{i}].match"),
                "\"any\" combines the rule's class, title and path conditions; with fewer than two it has no effect",
            );
        }
        for (w, v) in rule.windows.iter().enumerate() {
            if v.conditions == ConditionsMatch::Any
                && count([v.class.is_some(), v.title.is_some(), v.path.is_some()]) < 2
            {
                c.warn(
                    format!("rules[{i}].windows[{w}].match"),
                    "\"any\" combines the variant's class, title and path conditions; with fewer than two it has no \
                     effect",
                );
            }
        }
        if rule.windows_match == WindowsMatch::First && rule.windows.len() < 2 {
            c.warn(
                format!("rules[{i}].windows_match"),
                "\"first\" only matters for a rule with several window variants; it has no effect",
            );
        }
    }
    let mut names: BTreeSet<String> = cfg.general.default_workspaces.iter().map(|n| n.to_lowercase()).collect();
    for m in &cfg.monitors {
        names.extend(m.workspaces.iter().map(|w| w.name.to_lowercase()));
    }
    let aliases: BTreeSet<String> =
        cfg.monitors.iter().filter_map(|m| m.name.as_ref().map(|n| n.to_lowercase())).collect();
    let members =
        cfg.rules.iter().enumerate().flat_map(|(i, r)| {
            std::iter::once((format!("rules[{i}]"), Cow::Borrowed(r), None)).chain(r.windows.iter().enumerate().map(
                move |(j, v)| (format!("rules[{i}].windows[{j}]"), Cow::Owned(own_keys(r, v)), Some(variant_keys(v))),
            ))
        });
    for (path, r, own) in members {
        let r = r.as_ref();
        let start = c.out.len();
        if let Some(WorkspaceRef::Name(n)) = &r.workspace
            && !names.contains(&n.to_lowercase())
        {
            c.warn(format!("{path}.workspace"), format!("no configured workspace is named '{n}'"));
        }
        if let Some(MonitorRef::Name(n)) = &r.monitor
            && !aliases.contains(&n.to_lowercase())
        {
            c.warn(
                format!("{path}.monitor"),
                format!(
                    "no [[monitors]] entry is named '{n}' (falls back to a substring match of the monitor's model name)"
                ),
            );
        }
        if r.geometry.is_some() && r.action == Some(tessera_core::rules::RuleAction::Tile) {
            c.warn(
                format!("{path}.geometry"),
                "geometry only applies to floating windows; it is ignored with action = \"tile\"",
            );
        }
        if let Some(hint) = r.geometry.as_ref().and_then(percent_meant) {
            c.warn(format!("{path}.geometry"), hint);
        }
        stack_group(c, &path, r);
        scratchpad(c, &path, r);
        // A variant's diagnostics name only keys it sets itself: one about a key it takes from
        // its app (e.g. the app's `action` with its `scratchpad`) is reported once, for the app.
        if let Some(keys) = &own {
            let prefix = format!("{path}.");
            let mut k = 0;
            c.out.retain(|d| {
                k += 1;
                k <= start
                    || d.path
                        .strip_prefix(&prefix)
                        .is_none_or(|key| keys.iter().any(|own| key == *own || key.starts_with(&format!("{own}."))))
            });
        }
    }
}

/// The checks of an app group (`apps`) that compiling the flat rules does not make: conditions of
/// its own besides `apps`, an app without a condition, `match` without effect. Returns `true` if
/// the group is broken (its flat rules are then not checked).
fn app_group(c: &mut Checker, i: usize, rule: &Rule) -> bool {
    let mut broken = false;
    for (key, set) in [
        ("exe", rule.exe.is_some()),
        ("class", rule.class.is_some()),
        ("title", rule.title.is_some()),
        ("path", rule.path.is_some()),
    ] {
        if set {
            c.error(
                format!("rules[{i}].{key}"),
                "an app group has `apps` instead of exe, class, title and path: put the condition into each app",
            );
            broken = true;
        }
    }
    if rule.conditions == ConditionsMatch::Any {
        c.warn(format!("rules[{i}].match"), "an app group has no conditions of its own; `match` has no effect here");
    }
    for (k, app) in rule.apps.iter().enumerate() {
        let a = app.conditions();
        let set = [a.class.is_some(), a.title.is_some(), a.path.is_some()].iter().filter(|s| **s).count();
        if a.exe.is_none() && set == 0 {
            c.error(format!("rules[{i}].apps[{k}]"), "the app has no condition (set exe, class, title or path)");
            broken = true;
        } else if a.conditions == ConditionsMatch::Any && set < 2 {
            c.warn(
                format!("rules[{i}].apps[{k}].match"),
                "\"any\" combines the app's class, title and path conditions; with fewer than two it has no effect",
            );
        }
    }
    broken
}

/// The keys a window variant sets (its conditions and name aside).
fn variant_keys(v: &WindowVariant) -> Vec<&'static str> {
    [
        ("action", v.action.is_some()),
        ("workspace", v.workspace.is_some()),
        ("monitor", v.monitor.is_some()),
        ("enforce", v.enforce.is_some()),
        ("slot", v.slot.is_some()),
        ("stack", v.stack.is_some()),
        ("geometry", v.geometry.is_some()),
        ("sticky", v.sticky.is_some()),
        ("scratchpad", v.scratchpad.is_some()),
        ("follow", v.follow.is_some()),
        ("transparency", v.transparency.is_some()),
        ("border", v.border.is_some()),
        ("titlebar", v.titlebar.is_some()),
        ("always_on_top", v.always_on_top.is_some()),
        ("options", !v.options.is_empty()),
    ]
    .into_iter()
    .filter_map(|(key, set)| set.then_some(key))
    .collect()
}

/// The keys a window variant sets, as a rule without conditions, so that the checks of a rule's
/// keys apply to them (keys the variant takes from its rule are checked with the rule). The
/// behaviour comes from the rule where the variant keeps it: the rule's action unless the variant
/// sets one (or floats its windows with a `geometry`, `sticky` or `scratchpad`), and the rule's
/// `scratchpad`. So a variant's `stack` is pointed out for an app that floats, and its `slot` for
/// an app in the scratchpad.
fn own_keys(rule: &Rule, v: &WindowVariant) -> Rule {
    // As `Rule::effective_action` decides it: `sticky = false` or `scratchpad = false` float nothing.
    let floats = v.geometry.is_some() || v.sticky == Some(true) || v.scratchpad == Some(true);
    Rule {
        action: v.action.or(if floats { None } else { rule.action }),
        workspace: v.workspace.clone(),
        monitor: v.monitor.clone(),
        enforce: v.enforce.unwrap_or_default(),
        slot: v.slot,
        stack: v.stack.clone(),
        geometry: v.geometry.clone(),
        sticky: v.sticky,
        scratchpad: v.scratchpad.or(rule.scratchpad),
        follow: v.follow,
        transparency: v.transparency,
        border: v.border,
        titlebar: v.titlebar,
        always_on_top: v.always_on_top,
        options: v.options.clone(),
        ..Rule::default()
    }
}

/// `scratchpad = true` with settings that do not apply to a window in the scratchpad: it is not
/// on a workspace (shown on the focused monitor), not sticky, and it floats.
fn scratchpad(c: &mut Checker, path: &str, r: &tessera_core::rules::Rule) {
    use tessera_core::rules::RuleAction;
    if r.scratchpad != Some(true) {
        return;
    }
    match r.action {
        Some(RuleAction::Ignore) => {
            c.warn(format!("{path}.scratchpad"), "the window is ignored; it is not sent to the scratchpad");
            return;
        }
        Some(RuleAction::Tile) => c.warn(
            format!("{path}.action"),
            "windows in the scratchpad float; action = \"tile\" has no effect with scratchpad = true",
        ),
        _ => {}
    }
    let unused = [
        ("workspace", r.workspace.is_some()),
        ("monitor", r.monitor.is_some()),
        ("slot", r.slot.is_some()),
        ("follow", r.follow.is_some()),
        ("sticky", r.sticky.is_some()),
        ("enforce", r.enforce != tessera_core::rules::Enforce::Initial),
    ];
    for (key, set) in unused {
        if set {
            c.warn(
                format!("{path}.{key}"),
                format!("the window goes to the scratchpad (shown on the focused monitor); {key} has no effect"),
            );
        }
    }
}

/// A rule geometry in pixels so small that percent was probably meant: every value at most
/// 100 px and the window under 150 × 150 px (`width = 99, height = 99` is a window of 99 × 99
/// pixels; percent is written `"99%"`). The hint names the values in percent. Pixels written
/// with their unit (`"99px"`, [`tessera_core::rules::Length::ExplicitPx`]) are meant so: no
/// warning.
fn percent_meant(g: &tessera_core::rules::Geometry) -> Option<String> {
    use tessera_core::rules::Length;
    let px = |l: Length| match l {
        Length::Px(v) => Some(v),
        Length::ExplicitPx(_) | Length::Percent(_) => None,
    };
    let (width, height) = (px(g.width)?, px(g.height)?);
    let mut values = vec![("width", width), ("height", height)];
    for (name, l) in [("x", g.x), ("y", g.y)] {
        if let Some(l) = l {
            values.push((name, px(l)?));
        }
    }
    let small = width < 150 && height < 150 && values.iter().all(|(_, v)| (0..=100).contains(v));
    small.then(|| {
        let as_percent: Vec<String> = values.iter().map(|(name, v)| format!("{name} = \"{v}%\"")).collect();
        format!(
            "the window would be {width} × {height} pixels: numbers are pixels; did you mean percent of the \
             work area ({})? If the small window is meant, write the pixels with their unit \
             (width = \"{width}px\").",
            as_percent.join(", ")
        )
    })
}

/// `stack` of a rule: a blank group name, or a group for windows that are never stacked.
fn stack_group(c: &mut Checker, path: &str, r: &tessera_core::rules::Rule) {
    use tessera_core::rules::RuleAction;
    if r.stack.is_some() && r.stack_group().is_none() {
        c.warn(format!("{path}.stack"), "the stack group name is empty; the rule sets no stack group");
        return;
    }
    if r.stack_group().is_none() {
        return;
    }
    let reason = if r.action == Some(RuleAction::Ignore) {
        Some("ignored windows")
    } else if r.scratchpad == Some(true) {
        Some("windows in the scratchpad")
    } else if r.sticky == Some(true) {
        Some("sticky windows")
    } else if r.effective_action() == Some(RuleAction::Float) {
        Some(if r.action.is_none() { "floating windows (the rule's geometry floats them)" } else { "floating windows" })
    } else {
        None
    };
    if let Some(reason) = reason {
        c.warn(format!("{path}.stack"), format!("{reason} are not stacked; the stack group has no effect"));
    }
}

fn decorations(c: &mut Checker, cfg: &Config) {
    c.range_i("border.width", i64::from(cfg.border.width), 0, 50);
    c.range_i("border.offset", i64::from(cfg.border.offset), -50, 50);
    if cfg.transparency.enabled && cfg.transparency.alpha < 30 {
        c.warn("transparency.alpha", "unfocused windows will be almost invisible");
    }
    if cfg.transparency.enabled
        && cfg.transparency.mode == TransparencyMode::Floating
        && cfg.transparency.floating_alpha < 30
    {
        c.warn("transparency.floating_alpha", "unfocused floating windows will be almost invisible");
    }
    if cfg.transparency.front_border && !cfg.transparency.enabled {
        c.warn("transparency.front_border", "only drawn with transparency.enabled = true");
    } else if cfg.transparency.front_border && !cfg.border.enabled {
        c.warn("transparency.front_border", "only drawn with border.enabled = true");
    } else if cfg.transparency.front_border && cfg.border.implementation == BorderImplementation::Overlay {
        c.warn(
            "transparency.front_border",
            "only drawn by border.implementation = \"system\" (the overlay border frames the focused window only)",
        );
    }
    c.range_i("animation.duration_ms", i64::from(cfg.animation.duration_ms), 0, 2000);
    c.range_i("animation.fps", i64::from(cfg.animation.fps), 1, 240);
    c.range_i("stackbar.height", i64::from(cfg.stackbar.height), 8, 200);
    c.range_i("stackbar.tab_width", i64::from(cfg.stackbar.tab_width), 20, 2000);
    c.range_f("stackbar.font_size", f64::from(cfg.stackbar.font_size), 4.0, 72.0);
    c.range_i("stackbar.gap", i64::from(cfg.stackbar.gap), 0, 100);
    c.range_f("stackbar.corner_radius", f64::from(cfg.stackbar.corner_radius), 0.0, 100.0);
}

/// Entries of a per-application binding that name the same application (`"Code"` and
/// `"code.exe"`): which one applies would depend on their order.
fn app_entries(c: &mut Checker, path: &str, binding: &Binding) {
    let Binding::PerApp(per_app) = binding else { return };
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for name in per_app.apps.keys() {
        let key = app_key(name);
        if key.is_empty() {
            c.error(format!("{path}.apps"), "an application name is empty");
        } else if let Some(first) = seen.insert(key, name) {
            c.error(format!("{path}.apps"), format!("\"{first}\" and \"{name}\" name the same application"));
        }
    }
}

fn hotkeys(c: &mut Checker, cfg: &Config) {
    let hk = &cfg.hotkeys;
    for (key, binding) in &hk.bindings {
        app_entries(c, &format!("hotkeys.bindings.\"{key}\""), binding);
    }
    for (name, mode) in &hk.modes {
        for (key, binding) in &mode.bindings {
            app_entries(c, &format!("hotkeys.modes.{name}.bindings.\"{key}\""), binding);
        }
    }
    let mut global: BTreeMap<Hotkey, String> = BTreeMap::new();
    for key in hk.bindings.keys() {
        match key.parse::<Hotkey>() {
            Ok(h) => {
                if h.modifiers.is_empty() && !(0x70..=0x87).contains(&h.key.vk) && !(0xAD..=0xB3).contains(&h.key.vk) {
                    c.warn(
                        format!("hotkeys.bindings.\"{key}\""),
                        "a global hotkey without modifiers blocks normal typing",
                    );
                }
                if let Some(prev) = global.insert(h, key.clone()) {
                    c.error(format!("hotkeys.bindings.\"{key}\""), format!("same key combination as \"{prev}\""));
                }
            }
            Err(e) => c.error(format!("hotkeys.bindings.\"{key}\""), e.to_string()),
        }
    }
    let mut enter_keys: BTreeMap<Hotkey, &str> = BTreeMap::new();
    for (name, mode) in &hk.modes {
        let base = format!("hotkeys.modes.{name}");
        match mode.enter.parse::<Hotkey>() {
            Ok(h) => {
                if let Some(prev) = global.get(&h) {
                    c.error(format!("{base}.enter"), format!("same key combination as the global binding \"{prev}\""));
                }
                if let Some(other) = enter_keys.insert(h, name) {
                    c.error(
                        format!("{base}.enter"),
                        format!("mode '{other}' is entered with the same key combination"),
                    );
                }
            }
            Err(e) => c.error(format!("{base}.enter"), e.to_string()),
        }
        let mut local = BTreeMap::new();
        for (i, exit) in mode.exit.iter().enumerate() {
            match exit.parse::<Hotkey>() {
                Ok(h) => {
                    local.insert(h, exit.clone());
                }
                Err(e) => c.error(format!("{base}.exit[{i}]"), e.to_string()),
            }
        }
        if mode.exit.is_empty() && !mode.oneshot {
            c.error(format!("{base}.exit"), "a mode needs at least one exit key or oneshot = true");
        }
        for key in mode.bindings.keys() {
            match key.parse::<Hotkey>() {
                Ok(h) => {
                    if let Some(prev) = local.insert(h, key.clone()) {
                        c.error(format!("{base}.bindings.\"{key}\""), format!("same key combination as \"{prev}\""));
                    }
                }
                Err(e) => c.error(format!("{base}.bindings.\"{key}\""), e.to_string()),
            }
        }
    }
}

fn bar(c: &mut Checker, cfg: &Config) {
    let b = &cfg.bar;
    c.range_i("bar.height", i64::from(b.height), 16, 200);
    c.range_f("bar.font_size", f64::from(b.font_size), 4.0, 72.0);
    c.range_f("bar.corner_radius", f64::from(b.corner_radius), 0.0, 100.0);
    c.range_f("bar.border_width", f64::from(b.border_width), 0.0, 20.0);
    c.range_f("bar.padding", f64::from(b.padding), 0.0, 200.0);
    c.range_f("bar.widget_spacing", f64::from(b.widget_spacing), 0.0, 100.0);
    c.range_f("bar.widget_padding", f64::from(b.widget_padding), 0.0, 100.0);
    floating_bar(c, cfg);
    let sections = |c: &mut Checker, base: &str, lists: [(&str, Option<&Vec<String>>); 3]| {
        for (section, list) in lists {
            for (i, name) in list.into_iter().flatten().enumerate() {
                if b.widgets.contains_key(name) {
                    // A table without a type is reported with the widget tables below.
                    continue;
                }
                if let Some((kind, _)) = b.widget(name) {
                    // A built-in kind used by name without a table: the kinds that need options.
                    let path = format!("{base}.{section}[{i}]");
                    match kind {
                        WidgetKind::Weather => c.error(
                            path,
                            format!(
                                "the weather widget needs a place: add [bar.widgets.{name}] with location = \"Berlin\" \
                                 or latitude and longitude"
                            ),
                        ),
                        WidgetKind::Custom => c.error(
                            path,
                            format!("custom widgets need a command: add [bar.widgets.{name}] with command = \"...\""),
                        ),
                        _ => {}
                    }
                    continue;
                }
                let kinds: Vec<&str> = WidgetKind::ALL.iter().map(|k| k.name()).collect();
                c.error(
                    format!("{base}.{section}[{i}]"),
                    format!(
                        "unknown widget '{name}' (define [bar.widgets.{name}] or use one of: {})",
                        kinds.join(", ")
                    ),
                );
            }
        }
    };
    sections(c, "bar", [("left", Some(&b.left)), ("center", Some(&b.center)), ("right", Some(&b.right))]);
    for (i, o) in b.overrides.iter().enumerate() {
        let base = format!("bar.overrides[{i}]");
        if let Some(h) = o.height {
            c.range_i(&format!("{base}.height"), i64::from(h), 16, 200);
        }
        if let Some(p) = o.padding {
            c.range_f(&format!("{base}.padding"), f64::from(p), 0.0, 200.0);
        }
        if matches!(&o.monitors, crate::bar::BarMonitors::List(l) if l.is_empty()) {
            c.warn(format!("{base}.monitors"), "an empty list selects no monitor; this entry has no effect");
        }
        sections(c, &base, [("left", o.left.as_ref()), ("center", o.center.as_ref()), ("right", o.right.as_ref())]);
    }
    for (name, w) in &b.widgets {
        let base = format!("bar.widgets.{name}");
        let Some(kind) = w.resolve_kind(name) else {
            c.error(format!("{base}.type"), format!("widget '{name}' needs a type"));
            continue;
        };
        if kind == WidgetKind::Custom && w.command.as_deref().is_none_or(|s| s.trim().is_empty()) {
            c.error(format!("{base}.command"), "custom widgets need a command");
        }
        if kind == WidgetKind::Clock {
            // V2-N9: the bar falls back to `%H:%M` (and only logs it) for an invalid format; a
            // warning, like the fallback, keeps the rest of the configuration usable.
            for (key, format) in [("format", &w.format), ("alt_format", &w.alt_format), ("tooltip", &w.tooltip)] {
                if let Some(message) = format.as_deref().and_then(crate::bar::clock_format_error) {
                    c.warn(format!("{base}.{key}"), message);
                }
            }
        }
        if let Some(size) = w.icon_size {
            let sizes = crate::bar::TASKBAR_ICON_SIZES;
            c.range_i(
                &format!("{base}.icon_size"),
                i64::from(size),
                i64::from(*sizes.start()),
                i64::from(*sizes.end()),
            );
        }
        if let Some(ms) = w.offset_ms {
            let (lo, hi) = crate::bar::LYRICS_OFFSET_RANGE;
            c.range_i(&format!("{base}.offset_ms"), i64::from(ms), i64::from(lo), i64::from(hi));
        }
        if w.lyrics_dir.as_deref().is_some_and(|d| d.trim().is_empty()) {
            c.error(format!("{base}.lyrics_dir"), "must not be empty (remove it to use no local lyrics)");
        }
        if let Some(ms) = w.interval_ms {
            let min = kind.min_interval_ms() as i64;
            c.range_i(&format!("{base}.interval_ms"), ms as i64, min, 86_400_000);
        }
        for (k, v) in [("warning", w.warning), ("critical", w.critical)] {
            if let Some(v) = v {
                c.range_f(&format!("{base}.{k}"), f64::from(v), 0.0, 100.0);
            }
        }
        for (k, v, max) in [
            ("font_size", w.font_size, 72.0),
            ("padding", w.padding, 100.0),
            ("margin", w.margin, 100.0),
            ("corner_radius", w.corner_radius, 100.0),
            ("border_width", w.border_width, 20.0),
        ] {
            if let Some(v) = v {
                let min = if k == "font_size" { 4.0 } else { 0.0 };
                c.range_f(&format!("{base}.{k}"), f64::from(v), min, max);
            }
        }
        for (i, item) in w.menu.iter().flatten().enumerate() {
            let crate::bar::PowerMenuItem::Entry(e) = item else { continue };
            let path = format!("{base}.menu[{i}]");
            match (&e.action, &e.command) {
                (Some(_), Some(_)) => c.error(path, "an entry has either an action or a command, not both"),
                (None, None) => c.error(path, "an entry needs an action or a command"),
                (None, Some(_)) if e.label.as_deref().is_none_or(|l| l.trim().is_empty()) => {
                    c.error(path, "an entry with a command needs a label");
                }
                _ => {}
            }
        }
        if kind == WidgetKind::Weather {
            match (w.latitude, w.longitude, w.location.as_deref().map(str::trim)) {
                (Some(lat), Some(lon), None) => {
                    c.range_f(&format!("{base}.latitude"), lat, -90.0, 90.0);
                    c.range_f(&format!("{base}.longitude"), lon, -180.0, 180.0);
                }
                (None, None, Some(l)) if !l.is_empty() => {}
                (_, _, Some(_)) if w.latitude.is_some() || w.longitude.is_some() => {
                    c.error(format!("{base}.location"), "give either location or latitude and longitude, not both")
                }
                _ => c.error(
                    base.clone(),
                    "the weather widget needs a place: location = \"Berlin\" or latitude and longitude",
                ),
            }
        }
        unused_widget_keys(c, &base, kind, w);
        if w.font_family.as_deref().is_some_and(|f| f.trim().is_empty()) {
            c.error(format!("{base}.font_family"), "must not be empty (remove it to use bar.font_family)");
        }
        if !b.referenced_widgets().any(|r| r == name) {
            c.warn(base, "widget is defined but not placed in bar.left, bar.center, bar.right or an override");
        }
    }
}

/// The keys of a bar widget that its kind does not read ([`WidgetKind::fields`]).
fn unused_widget_keys(c: &mut Checker, base: &str, kind: WidgetKind, w: &crate::bar::WidgetConfig) {
    let set = [
        ("interval_ms", w.interval_ms.is_some()),
        ("tooltip", w.tooltip.is_some()),
        ("label", w.label.is_some()),
        ("command", w.command.is_some()),
        ("warning", w.warning.is_some()),
        ("critical", w.critical.is_some()),
        ("hide_empty", w.hide_empty.is_some()),
        ("path", w.path.is_some()),
        ("interface", w.interface.is_some()),
        ("active_format", w.active_format.is_some()),
        ("populated_format", w.populated_format.is_some()),
        ("empty_format", w.empty_format.is_some()),
        ("icons", w.icons.is_some()),
        ("offline_label", w.offline_label.is_some()),
        ("week_start", w.week_start.is_some()),
        ("week_numbers", w.week_numbers.is_some()),
        ("step", w.step.is_some()),
        ("menu", w.menu.is_some()),
        ("latitude", w.latitude.is_some()),
        ("longitude", w.longitude.is_some()),
        ("location", w.location.is_some()),
        ("units", w.units.is_some()),
        ("scope", w.scope.is_some()),
        ("icon_size", w.icon_size.is_some()),
        ("offset_ms", w.offset_ms.is_some()),
        ("online", w.online.is_some()),
        ("lyrics_dir", w.lyrics_dir.is_some()),
        ("reveal", w.reveal.is_some()),
        ("fallback", w.fallback.is_some()),
    ];
    debug_assert!(set.iter().map(|(k, _)| *k).eq(crate::bar::WIDGET_KIND_KEYS), "every kind key is checked");
    for (key, _) in set.iter().filter(|(key, set)| *set && !kind.uses(key)) {
        let message = match *key {
            "menu" => "only the power widget has a menu; this option is ignored".to_owned(),
            _ => format!("{key} is not used by {} widgets; this option is ignored", kind.name()),
        };
        c.warn(format!("{base}.{key}"), message);
    }
}

/// A bar with `reserve_space = false` floats above the windows: Windows does not shrink the work
/// area for it, so only a work area offset keeps tiled windows clear of it. Checked per monitor
/// (P4v4-N2): the monitor of `[[monitors]]` entry `i` has the index `i` and the global offset
/// plus its own; the monitors without an entry have the global offset (they are looked at when
/// there are no entries, or when the bar or an override names an index beyond them). On a monitor
/// the bar is `[bar]` with the `[[bar.overrides]]` entries that select it applied in order. A
/// selection that cannot be decided without the hardware (`"primary"`, a model name) only warns
/// when every monitor it might select lacks the space. With `layout.scale_with_dpi = false` the
/// offsets are physical pixels while the bar's height is logical, so the offset must cover the
/// bar on scaled monitors, too.
fn floating_bar(c: &mut Checker, cfg: &Config) {
    let b = &cfg.bar;
    if !b.enabled || b.reserve_space {
        return;
    }
    let entries = cfg.monitors.len();
    let beyond = |sel: &BarMonitors| match sel {
        BarMonitors::List(list) => list.iter().any(|m| matches!(m, BarMonitor::Index(k) if *k >= entries)),
        BarMonitors::Keyword(_) => false,
    };
    let mut slots: Vec<BarSlot<'_>> = cfg
        .monitors
        .iter()
        .enumerate()
        .map(|(i, m)| BarSlot { entry: Some(i), alias: m.name.as_deref(), offset: Some(&m.work_area_offset) })
        .collect();
    if entries == 0 || beyond(&b.monitors) || b.overrides.iter().any(|o| beyond(&o.monitors)) {
        slots.push(BarSlot { entry: None, alias: None, offset: None });
    }
    let aliases: Vec<Option<&str>> = cfg.monitors.iter().map(|m| m.name.as_deref()).collect();
    let mut found = Found::default();
    for slot in &slots {
        let shown = slot.pick(&b.monitors, &aliases);
        if shown == Pick::No {
            continue;
        }
        // The bar itself: on a monitor of an entry with every override that selects it; on the
        // monitors without an entry with the overrides for all monitors (the others select only
        // some of them and are looked at by themselves below).
        let mut bar = b.clone();
        let mut path = "bar.reserve_space".to_owned();
        let mut applied = Vec::new();
        let mut alone = Vec::new();
        for (i, o) in b.overrides.iter().enumerate() {
            let pick = slot.pick(&o.monitors, &aliases);
            let everywhere = slot.entry.is_some() || matches!(o.monitors, BarMonitors::Keyword(BarMonitorKeyword::All));
            match pick {
                Pick::Yes if everywhere => {
                    o.apply(&mut bar);
                    applied.push(i);
                    if moves(o) {
                        path = format!("bar.overrides[{i}]");
                    }
                }
                Pick::No => {}
                Pick::Yes | Pick::Maybe => alone.push((i, pick)),
            }
        }
        let sure = shown == Pick::Yes && (slot.entry.is_some() || entries == 0 || beyond(&b.monitors));
        found.add(path, sure, floating_bar_gap(cfg, &bar, slot));
        for (i, pick) in alone {
            if !b.overrides.get(i).is_some_and(moves) {
                continue;
            }
            // In file order, as at run time: a later override that applies wins over this one
            // (P4v5-N1).
            let mut with = b.clone();
            for (j, o) in b.overrides.iter().enumerate() {
                if j == i || applied.contains(&j) {
                    o.apply(&mut with);
                }
            }
            let gap = floating_bar_gap(cfg, &with, slot).map(|g| format!("on the monitors of this entry: {g}"));
            found.add(format!("bar.overrides[{i}]"), shown == Pick::Yes && pick == Pick::Yes, gap);
        }
    }
    for (path, message) in found.warnings() {
        c.warn(path, message);
    }
}

/// Whether an override changes what the floating bar covers.
fn moves(o: &crate::bar::BarOverride) -> bool {
    o.position.is_some() || o.height.is_some() || o.margin.is_some()
}

/// Whether a selection of monitors selects the monitors of a [`BarSlot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Yes,
    No,
    /// Not known without the hardware.
    Maybe,
}

/// A monitor as far as the configuration knows it: the one of a `[[monitors]]` entry (its index
/// is the monitor index), or the monitors without an entry (`entry: None`, all with the global
/// offset).
struct BarSlot<'a> {
    entry: Option<usize>,
    alias: Option<&'a str>,
    offset: Option<&'a tessera_core::Sides>,
}

impl BarSlot<'_> {
    /// Whether `sel` selects this monitor; for the monitors without an entry, whether it
    /// selects one of them. `aliases`: the names of all entries (a name of another entry does
    /// not select this monitor).
    fn pick(&self, sel: &BarMonitors, aliases: &[Option<&str>]) -> Pick {
        let entries = aliases.len();
        let alias_of = |a: Option<&str>, name: &str| {
            a.is_some_and(|a| !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(name.trim()))
        };
        let one = |m: &BarMonitor| match (m, self.entry) {
            (BarMonitor::Index(k), Some(i)) => {
                if *k == i {
                    Pick::Yes
                } else {
                    Pick::No
                }
            }
            (BarMonitor::Index(k), None) => {
                if *k >= entries {
                    Pick::Yes
                } else {
                    Pick::No
                }
            }
            (BarMonitor::Primary, None) if entries == 0 => Pick::Yes,
            (BarMonitor::Name(name), Some(_)) if alias_of(self.alias, name) => Pick::Yes,
            (BarMonitor::Name(name), _) if aliases.iter().any(|a| alias_of(*a, name)) => Pick::No,
            (BarMonitor::Primary | BarMonitor::Name(_), _) => Pick::Maybe,
        };
        let picks: Vec<Pick> = match sel {
            BarMonitors::Keyword(BarMonitorKeyword::All) => return Pick::Yes,
            BarMonitors::Keyword(BarMonitorKeyword::Primary) => vec![one(&BarMonitor::Primary)],
            BarMonitors::List(list) => list.iter().map(one).collect(),
        };
        if picks.contains(&Pick::Yes) {
            Pick::Yes
        } else if picks.contains(&Pick::Maybe) {
            Pick::Maybe
        } else {
            Pick::No
        }
    }
}

/// The problems found: the sure ones, and for each path the possible ones with the number of
/// monitors they were looked for on.
#[derive(Default)]
struct Found {
    sure: Vec<(String, String)>,
    possible: BTreeMap<String, (usize, Vec<String>)>,
}

impl Found {
    fn add(&mut self, path: String, sure: bool, gap: Option<String>) {
        if sure {
            if let Some(message) = gap {
                self.sure.push((path, message));
            }
        } else {
            let (looked, gaps) = self.possible.entry(path).or_default();
            *looked += 1;
            gaps.extend(gap);
        }
    }

    /// The sure problems, and a possible one where every monitor it might be on lacks the space;
    /// each once.
    fn warnings(self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let possible = self.possible.into_iter().filter_map(|(path, (looked, gaps))| {
            let all = gaps.len() == looked;
            gaps.into_iter().next().filter(|_| all).map(|message| (path, message))
        });
        for warning in self.sure.into_iter().chain(possible) {
            if !out.contains(&warning) {
                out.push(warning);
            }
        }
        out
    }
}

/// What is wrong with the work area offset of `slot` for a floating bar with the options of
/// `bar`.
fn floating_bar_gap(cfg: &Config, bar: &crate::bar::BarConfig, slot: &BarSlot<'_>) -> Option<String> {
    let band = i64::from(bar.height) + i64::from(bar.margin.top.max(0)) + i64::from(bar.margin.bottom.max(0));
    let (edge, global, of): (&str, i32, fn(&tessera_core::Sides) -> i32) = match bar.position {
        crate::bar::BarPosition::Top => ("top", cfg.general.global_work_area_offset.top, |s| s.top),
        crate::bar::BarPosition::Bottom => ("bottom", cfg.general.global_work_area_offset.bottom, |s| s.bottom),
    };
    let offset = i64::from(global) + slot.offset.map_or(0, |s| i64::from(of(s)));
    let (on, fix) = match slot.entry {
        Some(i) => (
            format!("on monitor {i} ([[monitors]] entry {i}) "),
            format!(
                "the work_area_offset.{edge} of that entry to {} (it adds to the global offset)",
                band - i64::from(global)
            ),
        ),
        None if cfg.monitors.is_empty() => (
            String::new(),
            format!("general.global_work_area_offset.{edge} = {band} (or a [[monitors]] work_area_offset)"),
        ),
        None => (
            "on the monitors without a [[monitors]] entry ".to_owned(),
            format!("general.global_work_area_offset.{edge} = {band}"),
        ),
    };
    if offset < band {
        return Some(format!(
            "{on}the bar does not reserve space and floats above the {edge} {band} px of the windows, but the {edge} \
             work area offset is {offset} px: tiled windows reach under the bar. Set {fix}, or reserve_space = true"
        ));
    }
    if !cfg.layout.scale_with_dpi && offset < band * 2 {
        return Some(format!(
            "{on}the bar does not reserve space and floats above the {edge} {band} logical px of the windows, but \
             with layout.scale_with_dpi = false the {edge} work area offset of {offset} px is in physical pixels: on \
             a monitor scaled to 150 % the bar covers {} px, at 200 % {} px, and tiled windows reach under it. Set \
             layout.scale_with_dpi = true, a larger {edge} offset, or reserve_space = true",
            (band * 3 + 1) / 2,
            band * 2
        ));
    }
    None
}

fn community_rules(c: &mut Checker, cfg: &Config) {
    use crate::community::{MAX_INTERVAL_HOURS, MIN_INTERVAL_HOURS, parse_https_url};
    let r = &cfg.community_rules;
    if let Err(e) = parse_https_url(&r.url) {
        c.error("community_rules.url", e);
    }
    c.range_i(
        "community_rules.interval_hours",
        i64::from(r.interval_hours),
        i64::from(MIN_INTERVAL_HOURS),
        i64::from(MAX_INTERVAL_HOURS),
    );
    for (i, e) in r.exclude.iter().enumerate() {
        if e.trim().is_empty() {
            c.warn(format!("community_rules.exclude[{i}]"), "an empty entry excludes nothing");
        }
    }
}

fn update(c: &mut Checker, cfg: &Config) {
    use crate::update::{MAX_INTERVAL_HOURS, MIN_INTERVAL_HOURS};
    c.range_i(
        "update.interval_hours",
        i64::from(cfg.update.interval_hours),
        i64::from(MIN_INTERVAL_HOURS),
        i64::from(MAX_INTERVAL_HOURS),
    );
}

fn desktop_icons(c: &mut Checker, cfg: &Config) {
    use crate::desktop_icons::{AUTO_HIDE_DELAY_RANGE, FADE_RANGE, MIN_OPACITY};
    let d = &cfg.desktop_icons;
    if d.opacity < MIN_OPACITY || d.opacity > 100 {
        c.error(
            "desktop_icons.opacity",
            format!(
                "must be between {MIN_OPACITY} and 100 percent (is {}); to make the icons invisible, hide them \
                 (hidden = true)",
                d.opacity
            ),
        );
    }
    c.range_f("desktop_icons.auto_hide_delay", d.auto_hide_delay, AUTO_HIDE_DELAY_RANGE.0, AUTO_HIDE_DELAY_RANGE.1);
    c.range_f("desktop_icons.fade", d.fade, FADE_RANGE.0, FADE_RANGE.1);
    if d.hidden && d.auto_hide {
        c.warn("desktop_icons.auto_hide", "has no effect while the icons are hidden (hidden = true)");
    }
}

fn fx(c: &mut Checker, cfg: &Config) {
    let w = &cfg.wallpaper;
    c.range_i("wallpaper.fps", i64::from(w.fps), 1, 240);
    c.range_f("wallpaper.render_scale", f64::from(w.render_scale), 0.1, 1.0);
    if w.default.trim().is_empty() {
        c.error("wallpaper.default", "must name a wallpaper package");
    }
    if w.max_render_height != 0 {
        c.range_i("wallpaper.max_render_height", i64::from(w.max_render_height), 240, 4320);
    }
    let mut seen = BTreeSet::new();
    for (i, m) in w.monitors.iter().enumerate() {
        let base = format!("wallpaper.monitors[{i}]");
        if !seen.insert(m.monitor) {
            c.error(format!("{base}.monitor"), format!("monitor {} is assigned twice", m.monitor));
        }
        wallpaper_monitor_span(c, w, m, &base);
        let unnamed = m.wallpaper.trim().is_empty();
        if unnamed && !m.params.is_empty() {
            c.warn(
                format!("{base}.params"),
                "parameters belong to the wallpaper of the entry; without wallpaper they are ignored",
            );
        } else if unnamed && m.span.is_none() {
            c.warn(&base, "changes nothing: set wallpaper or span");
        }
    }
    wallpaper_schedule(c, w);
    wallpaper_scenes(c, w, &crate::paths::config_dir());
    wallpaper_widgets(c, w);
    let r = &cfg.rgb;
    c.range_i("rgb.fps", i64::from(r.fps), 1, 120);
    c.range_f("rgb.brightness", f64::from(r.brightness), 0.0, 1.0);
    if r.source == crate::fx::RgbSource::Wallpaper && !w.enabled && r.enabled {
        c.warn(
            "rgb.source",
            "source = \"wallpaper\" needs [wallpaper] enabled = true; the effect is rendered offscreen instead",
        );
    }
    for (i, d) in r.devices.iter().enumerate() {
        let base = format!("rgb.devices[{i}]");
        if r.devices[..i].iter().any(|o| o.name.trim() == d.name.trim()) {
            c.warn(
                format!("{base}.name"),
                format!(
                    "another RGB device is called '{}' too: `tesserac fx devices` cannot tell them apart",
                    d.name.trim()
                ),
            );
        }
        if d.backend == RgbBackend::Openrgb
            && let Some(fixed) = crate::openrgb::plain_match_of_a_copy(d)
        {
            c.warn(
                format!("{base}.match"),
                format!(
                    "binds the first free controller called '{}', not the one listed as '{fixed}' (an earlier \
                     device layout wrote it so); set match = \"{fixed}\" (see docs/rgb.md)",
                    d.matcher.as_deref().unwrap_or_default().trim()
                ),
            );
        }
        let no_host = d.host.as_deref().is_none_or(|h| h.trim().is_empty());
        match d.backend {
            RgbBackend::Wled | RgbBackend::Nanoleaf | RgbBackend::Govee if no_host => {
                c.error(format!("{base}.host"), format!("{} devices need a host", backend_name(d.backend)));
            }
            RgbBackend::Razer if d.razer_device.is_none() => {
                c.error(format!("{base}.razer_device"), "Razer devices need razer_device (keyboard, mouse, ...)");
            }
            _ => {}
        }
        if d.backend == RgbBackend::Nanoleaf && d.token.as_deref().is_none_or(|t| t.trim().is_empty()) {
            c.error(
                format!("{base}.token"),
                "Nanoleaf devices need the token of the local API (hold the power button for 5-7 s, then \
                 POST http://<host>:16021/api/v1/new; see docs/rgb.md)",
            );
        }
        unused_backend_keys(c, &base, d);
        if d.backend == RgbBackend::GigabyteFusion2 {
            fusion2_device(c, &base, d);
        }
        // A WLED zone reads its LEDs from the segment: `led_count` is not used (not checked either).
        let wled_zone = d.backend == RgbBackend::Wled && d.zone.as_deref().is_some_and(|z| !z.trim().is_empty());
        if wled_zone && d.led_count.is_some() {
            c.warn(
                format!("{base}.led_count"),
                "led_count has no effect with zone: the LEDs of a WLED segment are read from the controller",
            );
        }
        if d.start_corner != crate::fx::Corner::TopLeft && d.layout != crate::fx::LedLayout::Ring {
            c.warn(format!("{base}.start_corner"), "start_corner is only used with layout = \"ring\"");
        }
        if d.layout == crate::fx::LedLayout::Custom && d.leds.is_empty() {
            c.error(format!("{base}.leds"), "layout = \"custom\" needs the LED positions in leds = [[x, y], ...]");
        }
        if d.layout != crate::fx::LedLayout::Custom && !d.leds.is_empty() {
            c.warn(format!("{base}.leds"), "leds is only used with layout = \"custom\"");
        }
        for (j, [x, y]) in d.leds.iter().enumerate() {
            c.range_f(&format!("{base}.leds[{j}][0]"), f64::from(*x), -1.0, 2.0);
            c.range_f(&format!("{base}.leds[{j}][1]"), f64::from(*y), -1.0, 2.0);
        }
        c.range_f(&format!("{base}.rotation"), f64::from(d.rotation), -360.0, 360.0);
        rgb_device_place(c, &base, d);
        c.range_f(&format!("{base}.brightness"), f64::from(d.brightness), 0.0, 1.0);
        c.range_f(&format!("{base}.gamma"), f64::from(d.gamma), 0.1, 5.0);
        if let Some(n) = d.led_count
            && !wled_zone
        {
            c.range_i(&format!("{base}.led_count"), i64::from(n), 1, 10_000);
        }
    }
}

/// The `span` of a `[[wallpaper.monitors]]` entry.
fn wallpaper_monitor_span(
    c: &mut Checker,
    w: &crate::fx::WallpaperConfig,
    m: &crate::fx::WallpaperMonitor,
    base: &str,
) {
    use crate::fx::WallpaperSpan;
    match (m.span, w.span) {
        (Some(WallpaperSpan::Window), _) => c.error(
            format!("{base}.span"),
            "true (one window over all monitors) can only be set in [wallpaper] span; use \"desktop\" or \"monitor\"",
        ),
        (Some(_), WallpaperSpan::Window) => {
            c.warn(format!("{base}.span"), "has no effect while [wallpaper] span = true (one window over all monitors)")
        }
        _ => {}
    }
}

/// Largest desktop coordinate of an RGB device, in pixels (far beyond any monitor arrangement).
const MAX_DESKTOP_PX: f64 = 100_000.0;

/// Where an RGB device is placed: canvas coordinates (`x`, `y`, `width`, `height`), or desktop
/// pixels (`position`, `size`), and the matrix columns.
fn rgb_device_place(c: &mut Checker, base: &str, d: &crate::fx::RgbDevice) {
    match (d.position, d.size) {
        (Some(position), size) => {
            for (i, v) in position.into_iter().enumerate() {
                c.range_f(&format!("{base}.position[{i}]"), f64::from(v), -MAX_DESKTOP_PX, MAX_DESKTOP_PX);
            }
            match size {
                Some(size) => {
                    for (i, v) in size.into_iter().enumerate() {
                        c.range_f(&format!("{base}.size[{i}]"), f64::from(v), 1.0, MAX_DESKTOP_PX);
                    }
                }
                None => c.error(
                    format!("{base}.size"),
                    "position needs the size of the device in desktop pixels: size = [width, height]",
                ),
            }
        }
        (None, size) => {
            if size.is_some() {
                c.warn(format!("{base}.size"), "size is only used together with position (desktop pixels)");
            }
            for (k, v) in [("x", d.x), ("y", d.y)] {
                c.range_f(&format!("{base}.{k}"), f64::from(v), -1.0, 2.0);
            }
            for (k, v) in [("width", d.width), ("height", d.height)] {
                c.range_f(&format!("{base}.{k}"), f64::from(v), 0.0, 4.0);
            }
        }
    }
    if let Some(n) = d.columns {
        c.range_i(&format!("{base}.columns"), i64::from(n), 1, 10_000);
        if d.layout != crate::fx::LedLayout::Matrix {
            c.warn(format!("{base}.columns"), "columns is only used with layout = \"matrix\"");
        }
    }
}

const fn backend_name(backend: RgbBackend) -> &'static str {
    backend.label()
}

/// The keys of an RGB device that its backend does not read ([`RgbBackend::fields`]).
fn unused_backend_keys(c: &mut Checker, base: &str, d: &crate::fx::RgbDevice) {
    let set = [
        ("host", d.host.is_some()),
        ("port", d.port.is_some()),
        ("token", d.token.is_some()),
        ("layout_file", d.layout_file.is_some()),
        ("match", d.matcher.is_some()),
        ("zone", d.zone.is_some()),
        ("led_count", d.led_count.is_some()),
        ("razer_device", d.razer_device.is_some()),
    ];
    debug_assert!(set.iter().map(|(k, _)| *k).eq(crate::fx::RGB_BACKEND_KEYS), "every backend key is checked");
    let name = backend_name(d.backend);
    for (key, _) in set.iter().filter(|(key, set)| *set && !d.backend.uses(key)) {
        let message = match *key {
            "layout_file" => "layout_file is only used by QMK keyboards".to_owned(),
            "led_count" if d.backend.is_usb() => {
                format!("led_count is not used by {name} devices (USB; the LED count comes from the device)")
            }
            "led_count" => format!("led_count is not used by {name} devices (the LED count comes from the device)"),
            "host" | "port" if d.backend.is_usb() => format!("{key} is not used by {name} devices (USB)"),
            _ => format!("{key} is not used by {name} devices"),
        };
        c.warn(format!("{base}.{key}"), message);
    }
}

/// `zone` and `led_count` of a Gigabyte RGB Fusion 2 device.
fn fusion2_device(c: &mut Checker, base: &str, d: &crate::fx::RgbDevice) {
    use crate::fx::{FUSION2_MAX_LEDS, Fusion2Zone};
    let zone = d.zone.as_deref().map(str::trim).filter(|z| !z.is_empty());
    match zone.map(|z| (z, Fusion2Zone::parse(z))) {
        Some((z, None)) => c.error(
            format!("{base}.zone"),
            format!("unknown zone '{z}': D_LED1–D_LED4 (addressable headers) or LED1–LED8 (fixed zones)"),
        ),
        Some((_, Some(Fusion2Zone::Strip(_)))) => match d.led_count {
            Some(n) if n > FUSION2_MAX_LEDS => c.error(
                format!("{base}.led_count"),
                format!(
                    "a D_LED header drives at most {FUSION2_MAX_LEDS} LEDs (is {n}); the ITE 5702, 5711 and 8950 \
                     drive at most 256"
                ),
            ),
            Some(_) => {}
            None => c.warn(
                format!("{base}.led_count"),
                "set led_count to the number of LEDs on the strip (only some boards' layouts know it)",
            ),
        },
        _ if d.led_count.is_some() => c.warn(
            format!("{base}.led_count"),
            "led_count is only used by D_LED zones; the fixed zones of a board have one colour each",
        ),
        _ => {}
    }
}

/// Longest playlist interval (a week).
const MAX_INTERVAL_MINUTES: i64 = 7 * 24 * 60;

/// Scene names follow the package name rules (they are used in the same places).
fn valid_scene_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        && name.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// `[[wallpaper.widgets]]`.
fn wallpaper_widgets(c: &mut Checker, w: &crate::fx::WallpaperConfig) {
    use crate::widget::{
        AMPLITUDE_RANGE, DOT_SIZE_RANGE, FONT_SIZE_RANGE, MAX_WIDGETS, MAX_WIDTH_RANGE, POSITION_RANGE,
        SILENCE_TIMEOUT_RANGE, SPEED_RANGE, THICKNESS_RANGE,
    };
    if w.widgets.len() > MAX_WIDGETS {
        c.error("wallpaper.widgets", format!("at most {MAX_WIDGETS} widgets (there are {})", w.widgets.len()));
    }
    let shown = w.widgets.iter().filter(|x| x.enabled).collect::<Vec<_>>();
    if !shown.is_empty() && !w.enabled {
        c.warn("wallpaper.widgets", "widgets are drawn over the animated wallpaper; set [wallpaper] enabled = true");
    }
    if shown.iter().any(|x| x.uses_audio()) && !w.audio {
        c.warn("wallpaper.audio", "audio = false: audio widgets get no sound and stay flat");
    }
    if !w.audio && !w.audio_device.trim().is_empty() {
        c.warn("wallpaper.audio_device", "audio = false: no audio is captured, from this device or any other");
    }
    for (i, x) in w.widgets.iter().enumerate() {
        let base = format!("wallpaper.widgets[{i}]");
        let f = |v: f32| f64::from(v);
        for (axis, v) in x.position.iter().flatten().enumerate() {
            c.range_f(&format!("{base}.position[{axis}]"), f(*v), f(POSITION_RANGE.0), f(POSITION_RANGE.1));
        }
        c.range_f(&format!("{base}.speed"), f(x.speed), f(SPEED_RANGE.0), f(SPEED_RANGE.1));
        c.range_f(&format!("{base}.amplitude"), f(x.amplitude), f(AMPLITUDE_RANGE.0), f(AMPLITUDE_RANGE.1));
        let timeout = (f(SILENCE_TIMEOUT_RANGE.0), f(SILENCE_TIMEOUT_RANGE.1));
        c.range_f(&format!("{base}.silence_timeout"), f(x.silence_timeout), timeout.0, timeout.1);
        c.range_f(&format!("{base}.thickness"), f(x.thickness), f(THICKNESS_RANGE.0), f(THICKNESS_RANGE.1));
        c.range_f(&format!("{base}.dot_size"), f(x.dot_size), f(DOT_SIZE_RANGE.0), f(DOT_SIZE_RANGE.1));
        c.range_f(&format!("{base}.font_size"), f(x.font_size), f(FONT_SIZE_RANGE.0), f(FONT_SIZE_RANGE.1));
        c.range_f(&format!("{base}.max_width"), f(x.max_width), f(MAX_WIDTH_RANGE.0), f(MAX_WIDTH_RANGE.1));
        let (lo, hi) = crate::bar::LYRICS_OFFSET_RANGE;
        c.range_i(&format!("{base}.offset_ms"), i64::from(x.offset_ms), i64::from(lo), i64::from(hi));
        if !x.font_family.is_empty() && x.font_family.trim().is_empty() {
            c.error(format!("{base}.font_family"), "must not be blank (remove it to use Segoe UI)");
        }
        if !x.lyrics_dir.is_empty() && x.lyrics_dir.trim().is_empty() {
            c.error(format!("{base}.lyrics_dir"), "must not be blank (remove it to use no local lyrics)");
        }
        for key in x.unused_keys() {
            c.warn(
                format!("{base}.{key}"),
                format!("{key} is not used by {} widgets; this option is ignored", x.kind.as_str()),
            );
        }
        for (key, v) in [
            ("sensitivity", x.sensitivity),
            ("jitter", x.jitter),
            ("smoothing", x.smoothing),
            ("silence_threshold", x.silence_threshold),
            ("glow", x.glow),
            ("opacity", x.opacity),
        ] {
            c.range_f(&format!("{base}.{key}"), f(v), 0.0, 1.0);
        }
        for (j, m) in x.monitors.iter().enumerate() {
            if x.monitors[..j].contains(m) {
                c.warn(format!("{base}.monitors[{j}]"), "listed twice");
            }
        }
        // A tile without a background (colour alpha 0) still shows its text.
        if x.enabled && (x.opacity <= 0.0 || (x.color().a == 0 && !x.is_tile())) {
            c.warn(format!("{base}.opacity"), "the widget is invisible (opacity or colour alpha is 0)");
        }
        if x.is_tile() {
            status_tile(c, &base, x);
        }
    }
}

/// The message for a status tile address with a bad port or host.
const NOT_USABLE: &str = "is not a usable address: it needs a host and, if it names a port, one from 1 to 65535";

/// The keys of a status tile (`kubernetes`, `glances`, …) in `[[wallpaper.widgets]]`.
fn status_tile(c: &mut Checker, base: &str, x: &crate::widget::WallpaperWidget) {
    use crate::widget::{
        LEVEL_RANGE, REFRESH_RANGE, TILE_SCALE_RANGE, WebTarget, WidgetKind, has_userinfo, is_web_address,
    };
    let f = |v: f32| f64::from(v);
    let kind = x.kind.as_str();
    if x.url.trim().is_empty() {
        c.error(format!("{base}.url"), format!("{kind} tiles need the address of the system: url = \"https://…\""));
    } else if !is_web_address(&x.url) {
        c.error(format!("{base}.url"), "must be an http:// or https:// address");
    } else if has_userinfo(&x.url) {
        // The address shows up in the status and the log.
        c.error(format!("{base}.url"), "put credentials into username and password (or token), not into the address");
    } else if WebTarget::of(&x.url).is_none() {
        c.error(format!("{base}.url"), NOT_USABLE);
    }
    if let Some(link) = &x.link
        && !link.trim().is_empty()
    {
        if !is_web_address(link) {
            c.error(format!("{base}.link"), "must be an http:// or https:// address (or \"\" for none)");
        } else if has_userinfo(link) {
            c.error(format!("{base}.link"), "must not carry credentials (user:password@)");
        } else if WebTarget::of(link).is_none() {
            c.error(format!("{base}.link"), NOT_USABLE);
        }
    }
    let secrets =
        [("token", &x.token), ("password", &x.password), ("api_key", &x.api_key), ("api_secret", &x.api_secret)];
    for (key, secret) in secrets {
        if let Some(e) = secret.as_ref().and_then(crate::secret::SecretRef::error) {
            c.error(format!("{base}.{key}"), e.to_string());
        }
    }
    // Credentials written in the file, and the standard entries of systems that answer only with
    // them (an optional standard entry may well be missing).
    let auth = crate::credentials::tile_auth(x);
    let sends_secret = auth.credentials().iter().any(|c| !auth.may_skip(c));
    if sends_secret && x.url.trim().to_ascii_lowercase().starts_with("http://") {
        c.warn(
            format!("{base}.url"),
            "http:// sends the credentials unencrypted; use https:// where the system offers it",
        );
    }
    // A user or a password without the other: unless the kind's standard completes the pair.
    let has_standard = |key: &str| crate::credentials::field_default(x.kind, key).is_some();
    match (x.username.trim().is_empty(), x.password.is_none()) {
        (false, true) if !has_standard("password") => {
            c.warn(format!("{base}.username"), "basic authentication needs a password as well");
        }
        (true, false) if !has_standard("username") => {
            c.warn(format!("{base}.password"), "basic authentication needs a username as well");
        }
        _ => {}
    }
    if x.kind == WidgetKind::Kubernetes && x.token.is_none() && auth.credentials().is_empty() {
        let name = x.name.trim();
        let why = if name.is_empty() {
            "give the tile a name (or an address with a host name) to read the standard entry \
             apps/server/<name>/api-tessera/TOKEN"
                .to_owned()
        } else {
            format!(
                "its name '{name}' cannot be part of the standard entry apps/server/<name>/api-tessera/TOKEN (only \
                 letters, digits, '_', '.' and '-')"
            )
        };
        c.warn(
            format!("{base}.token"),
            format!(
                "{kind} answers only with a token of a read-only account: {why}, or write token = \
                 \"vault:<mount>/<path>#<FIELD>\" or \"credman:<name>\""
            ),
        );
    }
    c.range_f(&format!("{base}.refresh"), f(x.refresh), f(REFRESH_RANGE.0), f(REFRESH_RANGE.1));
    c.range_f(&format!("{base}.warn_at"), f(x.warn_at), f(LEVEL_RANGE.0), f(LEVEL_RANGE.1));
    c.range_f(&format!("{base}.critical_at"), f(x.critical_at), f(LEVEL_RANGE.0), f(LEVEL_RANGE.1));
    if x.warn_at > x.critical_at {
        c.warn(format!("{base}.warn_at"), "warn_at is above critical_at: values turn red without turning yellow first");
    }
    c.range_f(&format!("{base}.scale"), f(x.scale), f(TILE_SCALE_RANGE.0), f(TILE_SCALE_RANGE.1));
    for (j, m) in x.mounts.iter().enumerate() {
        if m.trim().is_empty() {
            c.error(format!("{base}.mounts[{j}]"), "must name a mount point like \"/\" or \"/data\"");
        } else if x.mounts[..j].iter().any(|o| o.trim() == m.trim()) {
            c.warn(format!("{base}.mounts[{j}]"), "listed twice");
        }
    }
}

/// The wallpaper package of a scene (`path` names it in messages): a package, not a scene.
fn scene_package(c: &mut Checker, w: &crate::fx::WallpaperConfig, name: &str, path: &str) {
    let name = name.trim();
    if name.is_empty() {
        c.error(path, "must name a wallpaper package");
    } else if w.scenes.contains_key(name) {
        c.error(path, format!("'{name}' is a scene; the background must be a wallpaper package"));
    }
}

/// An image or video background (`base` is its path); files relative to `config_dir`.
fn scene_media(
    c: &mut Checker,
    w: &crate::fx::WallpaperConfig,
    media: &crate::fx::MediaBackground,
    base: &str,
    config_dir: &std::path::Path,
) {
    use crate::fx::MediaKind;
    use crate::media::{IMAGE_EXTENSIONS, VIDEO_EXTENSIONS};
    let named = |p: &Option<std::path::PathBuf>| p.as_ref().is_some_and(|p| !p.as_os_str().is_empty());
    match (named(&media.image), named(&media.video)) {
        (true, true) => c.error(base, "set either image or video, not both"),
        (false, false) => c.error(base, "needs an image or a video: { image = \"…\" } or { video = \"…\" }"),
        _ => {}
    }
    if let Some((kind, path)) = media.resolve(config_dir) {
        let (key, known) = match kind {
            MediaKind::Image => ("image", IMAGE_EXTENSIONS),
            MediaKind::Video => ("video", VIDEO_EXTENSIONS),
        };
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        if !ext.as_deref().is_some_and(|e| known.contains(&e)) {
            c.warn(format!("{base}.{key}"), format!("not a known {key} type (expected .{})", known.join(", .")));
        }
        if c.check_files && !path.is_file() {
            let instead = media.fallback_package().map_or_else(|| "color".to_owned(), |f| format!("'{f}'"));
            c.warn(format!("{base}.{key}"), format!("{} does not exist; {instead} is shown instead", path.display()));
        }
    }
    if let Some(fallback) = &media.fallback {
        scene_package(c, w, fallback, &format!("{base}.fallback"));
    }
}

/// `[wallpaper.scenes.*]`; relative image paths are relative to `config_dir`.
fn wallpaper_scenes(c: &mut Checker, w: &crate::fx::WallpaperConfig, config_dir: &std::path::Path) {
    use crate::fx::MAX_SCENE_LAYERS;
    use crate::parallax::{DEPTH_RANGE, MAX_SMOOTHING, MAX_STRENGTH, SCALE_RANGE};
    for (name, scene) in &w.scenes {
        let base = format!("wallpaper.scenes.{name}");
        if !valid_scene_name(name) {
            c.error(&base, "scene names have 1-64 characters from a-z, 0-9, _ and - and start with a letter or digit");
            continue;
        }
        if crate::fx::BUILTIN_WALLPAPERS.contains(&name.as_str()) {
            c.warn(
                &base,
                format!(
                    "the scene hides the built-in wallpaper '{name}' wherever that name is used (default, monitors, \
                     schedules); give the scene another name"
                ),
            );
        }
        match &scene.background {
            crate::fx::SceneBackground::Package(background) => {
                scene_package(c, w, background, &format!("{base}.background"));
            }
            crate::fx::SceneBackground::Media(media) => {
                scene_media(c, w, media, &format!("{base}.background"), config_dir);
                if media.fallback_package().is_none() && !scene.params.is_empty() {
                    c.warn(
                        format!("{base}.params"),
                        "an image or video has no parameters; they only apply to a fallback package",
                    );
                }
            }
        }
        let p = &scene.parallax;
        c.range_f(&format!("{base}.parallax.strength"), f64::from(p.strength), 0.0, f64::from(MAX_STRENGTH));
        c.range_f(&format!("{base}.parallax.smoothing"), f64::from(p.smoothing), 0.0, f64::from(MAX_SMOOTHING));
        if scene.layers.len() > MAX_SCENE_LAYERS {
            c.error(format!("{base}.layers"), format!("a scene has at most {MAX_SCENE_LAYERS} layers"));
        }
        for (i, layer) in scene.layers.iter().enumerate() {
            let lb = format!("{base}.layers[{i}]");
            if layer.image.as_os_str().is_empty() {
                c.error(format!("{lb}.image"), "needs an image file (PNG or JPEG)");
            } else {
                let path = layer.resolve_image(config_dir);
                let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                if !matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg")) {
                    c.warn(format!("{lb}.image"), "expected a .png or .jpg file (PNG keeps transparency)");
                }
                if c.check_files && !path.is_file() {
                    c.warn(format!("{lb}.image"), format!("{} does not exist; the layer is not shown", path.display()));
                }
            }
            c.range_f(
                &format!("{lb}.depth"),
                f64::from(layer.depth),
                f64::from(DEPTH_RANGE.0),
                f64::from(DEPTH_RANGE.1),
            );
            c.range_f(&format!("{lb}.opacity"), f64::from(layer.opacity), 0.0, 1.0);
            c.range_f(
                &format!("{lb}.scale"),
                f64::from(layer.scale),
                f64::from(SCALE_RANGE.0),
                f64::from(SCALE_RANGE.1),
            );
            for (axis, v) in ["x", "y"].iter().zip(layer.offset) {
                if !v.is_finite() || !(-1.0..=1.0).contains(&v) {
                    c.error(format!("{lb}.offset"), format!("{axis} must be between -1 and 1 (is {v})"));
                }
            }
        }
    }
}

fn wallpaper_schedule(c: &mut Checker, w: &crate::fx::WallpaperConfig) {
    for (i, s) in w.schedule.iter().enumerate() {
        let base = format!("wallpaper.schedule[{i}]");
        match (&s.wallpaper, s.playlist.is_empty()) {
            (Some(_), false) => c.error(&base, "set either wallpaper or playlist, not both"),
            (None, true) => c.error(&base, "needs a wallpaper or a playlist"),
            (Some(name), true) if name.trim().is_empty() => {
                c.error(format!("{base}.wallpaper"), "must name a wallpaper package");
            }
            _ => {}
        }
        for (j, name) in s.playlist.iter().enumerate() {
            if name.trim().is_empty() {
                c.error(format!("{base}.playlist[{j}]"), "must name a wallpaper package");
            }
        }
        match (s.from, s.to) {
            (Some(_), None) | (None, Some(_)) => {
                c.error(&base, "from and to must be set together (omit both to apply all day)");
            }
            (Some(from), Some(to)) if from.minutes() % 1440 == to.minutes() % 1440 => {
                c.error(&base, format!("from and to are both {from}; omit both to apply all day"));
            }
            _ => {}
        }
        match s.interval_minutes {
            None if s.playlist.len() > 1 => {
                c.error(format!("{base}.interval_minutes"), "a playlist needs interval_minutes");
            }
            Some(m) => {
                c.range_i(&format!("{base}.interval_minutes"), i64::from(m), 1, MAX_INTERVAL_MINUTES);
                if s.playlist.len() < 2 {
                    c.warn(format!("{base}.interval_minutes"), "only used by a playlist with two or more wallpapers");
                }
            }
            None => {}
        }
        if s.shuffle && s.playlist.len() < 2 {
            c.warn(format!("{base}.shuffle"), "only used by a playlist with two or more wallpapers");
        }
        if w.span == crate::fx::WallpaperSpan::Window && s.monitor.is_some_and(|m| m != 0) {
            c.warn(format!("{base}.monitor"), "in span mode the wallpaper follows the entries for monitor 0");
        }
        // An earlier entry without a time range for the same monitors always matches first.
        if let Some(j) = w.schedule[..i]
            .iter()
            .position(|e| e.from.is_none() && e.to.is_none() && (e.monitor.is_none() || e.monitor == s.monitor))
        {
            c.warn(&base, format!("never applies: wallpaper.schedule[{j}] matches all day before it"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_str;

    fn errors(text: &str) -> Vec<String> {
        let cfg = parse_str(text, "test").unwrap();
        validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect()
    }

    fn warnings(text: &str) -> Vec<String> {
        let cfg = parse_str(text, "test").unwrap();
        validate(&cfg).into_iter().filter(|d| d.severity == Severity::Warning).map(|d| d.to_string()).collect()
    }

    #[test]
    fn defaults_are_valid() {
        assert!(validate(&Config::default()).is_empty());
    }

    #[test]
    fn desktop_icons_are_checked() {
        assert!(
            errors("[desktop_icons]\nopacity = 40\nauto_hide = true\nauto_hide_delay = 2.5\nfade = 0\n").is_empty()
        );
        let e = errors("[desktop_icons]\nopacity = 0\nauto_hide_delay = 0.5\nfade = 3\n");
        assert_eq!(e.len(), 3, "{e:?}");
        assert!(e[0].contains("desktop_icons.opacity") && e[0].contains("hidden = true"), "{e:?}");
        assert!(e[1].contains("desktop_icons.auto_hide_delay") && e[1].contains("between 1 and 3600"), "{e:?}");
        assert!(e[2].contains("desktop_icons.fade") && e[2].contains("between 0 and 2"), "{e:?}");
        assert!(errors("[desktop_icons]\nopacity = 101\n")[0].contains("between 10 and 100"));
        assert!(parse_str("[desktop_icons]\nopacity = 300\n", "test").is_err(), "not a percentage at all");
        let w = warnings("[desktop_icons]\nhidden = true\nauto_hide = true\n");
        assert!(w[0].contains("desktop_icons.auto_hide"), "{w:?}");
    }

    #[test]
    fn community_rules_are_checked() {
        let e = errors("[community_rules]\nurl = \"http://example.com/a.json\"\ninterval_hours = 0\n");
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("community_rules.url") && e[0].contains("https://"), "{e:?}");
        assert!(e[1].contains("community_rules.interval_hours"), "{e:?}");
        assert!(errors("[community_rules]\ninterval_hours = 721\n")[0].contains("between 1 and 720"));
        let w = warnings("[community_rules]\nexclude = [\"Steam\", \" \"]\n");
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("community_rules.exclude[1]"), "{w:?}");
        assert!(errors("[community_rules]\nenabled = false\nurl = \"https://mirror.example/apps.json\"\n").is_empty());
    }

    /// Every `[wallpaper]` / `[rgb]` configuration example in the wallpaper, effect and RGB
    /// documentation parses (unknown keys are errors) and has no validation errors.
    #[test]
    fn fx_docs_examples_are_valid() {
        let block = regex::Regex::new(r"(?m)^( *)```toml\n((?s:.*?))^ *```").unwrap();
        let mut checked = 0;
        for doc in ["wallpapers.md", "effects.md", "rgb.md"] {
            let path = format!("{}/../../docs/{doc}", env!("CARGO_MANIFEST_DIR"));
            let text = std::fs::read_to_string(&path).unwrap();
            for c in block.captures_iter(&text) {
                let indent = c[1].len();
                let body: String =
                    c[2].lines().map(|l| format!("{}\n", l.get(indent..).unwrap_or(l.trim_start()))).collect();
                // Package manifests (`[params.…]`, `[textures.…]`) are not configuration.
                let first = body.lines().find(|l| l.starts_with('[')).unwrap_or_default();
                if !(first.starts_with("[wallpaper") || first.starts_with("[rgb") || first.starts_with("[[wallpaper"))
                    && !first.starts_with("[[rgb")
                {
                    continue;
                }
                let cfg = parse_str(&body, doc).unwrap_or_else(|e| panic!("{doc}:\n{body}\n{e}"));
                let errors: Vec<String> = validate(&cfg)
                    .into_iter()
                    .filter(|d| d.severity == Severity::Error)
                    .map(|d| d.to_string())
                    .collect();
                assert!(errors.is_empty(), "{doc}:\n{body}\n{errors:?}");
                checked += 1;
            }
        }
        assert!(checked >= 15, "only {checked} examples found");
    }

    #[test]
    fn ranges() {
        assert_eq!(errors("[layout]\ncontainer_padding = -1").len(), 1);
        assert_eq!(errors("[general]\nresize_delta = 0").len(), 1);
        assert_eq!(errors("[bar]\nheight = 5").len(), 1);
        assert_eq!(errors("[wallpaper]\nrender_scale = 2.0").len(), 1);
    }

    #[test]
    fn custom_layout_references() {
        let e = errors("[layout]\ndefault = \"custom:missing\"");
        assert!(e[0].contains("not defined"), "{e:?}");
        let ok = "[layouts.wide]\ncolumns = [{ kind = \"secondary\" }, { kind = \"primary\", width = 50 }, { kind = \"tertiary\" }]\n[layout]\ndefault = \"custom:wide\"";
        assert!(errors(ok).is_empty());
        let bad = "[layouts.bad]\ncolumns = [{ kind = \"secondary\" }]";
        assert!(errors(bad)[0].contains("primary"));
        // Rows: the example of docs/configuration.md, and the same rules with the axes swapped.
        let tall = "[layouts.tall]\nrows = [\n  { kind = \"primary\", height = 50 },\n  \
                    { kind = \"secondary\", height = 25, capacity = 2, split = \"vertical\" },\n  \
                    { kind = \"tertiary\" },\n]\n[layout]\ndefault = \"custom:tall\"";
        assert!(errors(tall).is_empty(), "{:?}", errors(tall));
        let e = errors("[layouts.bad]\nrows = [{ kind = \"secondary\" }]");
        assert!(e[0].contains("exactly one primary row"), "{e:?}");
        let e =
            errors("[layouts.bad]\nrows = [{ kind = \"primary\", height = 80 }, { kind = \"tertiary\", height = 30 }]");
        assert!(e[0].contains("row heights add up to more than 100 percent"), "{e:?}");
        let e = errors("[layouts.bad]\nrows = [{ kind = \"primary\", height = 0 }]");
        assert!(e[0].contains("row 0 has an invalid height"), "{e:?}");
        let both = "[layouts.both]\ncolumns = [{ kind = \"primary\" }]\nrows = [{ kind = \"primary\" }]";
        assert!(errors(both)[0].contains("either columns or rows"), "{:?}", errors(both));
        let e = errors("[layouts.empty]");
        assert!(e[0].contains("at least one column or row"), "{e:?}");
        assert!(
            parse_str("[layouts.bad]\nrows = [{ kind = \"primary\", width = 50 }]", "test").is_err(),
            "width is a column key"
        );
    }

    #[test]
    fn workspace_names() {
        let e = errors("[[monitors]]\nworkspaces = [{ name = \"a\" }, { name = \"A\" }]");
        assert_eq!(e.len(), 1, "{e:?}");
        let w =
            warnings("[[monitors]]\nworkspaces = [{ name = \"a\" }]\n[[monitors]]\nworkspaces = [{ name = \"a\" }]");
        assert_eq!(w.len(), 1, "{w:?}");
    }

    #[test]
    fn rules_are_compiled() {
        let e = errors("[[rules]]\nexe = { regex = \"(\" }");
        assert!(e[0].contains("regex"), "{e:?}");
        // N9: every broken rule is reported with its own index.
        let e = errors(
            "[[rules]]\nexe = { regex = \"(\" }\n[[rules]]\nexe = \"ok.exe\"\n[[rules]]\naction = \"float\"\n[[rules]]\nname = \"x\"\ntitle = { regex = \"[\" }",
        );
        assert_eq!(e.len(), 3, "{e:?}");
        assert!(e[0].contains("rules[0]") && e[0].contains("rule 0") && e[0].contains("regex"), "{e:?}");
        assert!(e[1].contains("rules[2]") && e[1].contains("rule 2") && e[1].contains("no match condition"), "{e:?}");
        assert!(e[2].contains("rules[3]") && e[2].contains("rule 3 (x)"), "{e:?}");
        let w = warnings("[[rules]]\nexe = \"x.exe\"\nworkspace = \"nowhere\"");
        assert!(w[0].contains("nowhere"));
    }

    #[test]
    fn stack_groups_are_checked() {
        assert!(warnings("[[rules]]\nexe = \"Discord.exe\"\nstack = \"chat\"").is_empty());
        assert!(warnings("[[rules]]\nexe = \"a.exe\"\nstack = \"chat\"\naction = \"tile\"").is_empty());
        let w = warnings("[[rules]]\nexe = \"a.exe\"\nstack = \"  \"");
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("rules[0].stack") && w[0].contains("empty"), "{w:?}");
        for (setting, what) in [
            ("action = \"float\"", "floating windows are not stacked"),
            ("action = \"ignore\"", "ignored windows are not stacked"),
            ("sticky = true", "sticky windows are not stacked"),
            ("scratchpad = true", "windows in the scratchpad are not stacked"),
            ("geometry = { width = 800, height = 600 }", "geometry floats them"),
        ] {
            let w = warnings(&format!("[[rules]]\nexe = \"a.exe\"\nstack = \"chat\"\n{setting}"));
            assert_eq!(w.len(), 1, "{setting}: {w:?}");
            assert!(w[0].contains("rules[0].stack") && w[0].contains(what), "{setting}: {w:?}");
        }
    }

    #[test]
    fn scratchpad_monitor_names_are_checked() {
        let w = warnings("[scratchpad]\nmonitor = \"left\"\n");
        assert!(w.len() == 1 && w[0].contains("scratchpad.monitor") && w[0].contains("'left'"), "{w:?}");
        let named = "[[monitors]]\nname = \"Left\"\n[scratchpad]\nmonitor = \"left\"\nalways_on_top = true\n\
                     hide_on_focus_loss = true\n";
        assert!(warnings(named).is_empty(), "{:?}", warnings(named));
        assert!(warnings("[scratchpad]\nmonitor = 3\n").is_empty(), "an index is not checked");
    }

    #[test]
    fn scratchpad_rules_are_checked() {
        let rule = |extra: &str| {
            warnings(&format!(
                "[[rules]]
exe = \"term.exe\"
scratchpad = true
{extra}"
            ))
        };
        assert!(rule("").is_empty());
        assert!(rule("geometry = { width = \"60%\", height = \"50%\" }").is_empty());
        assert!(rule("action = \"manage\"").is_empty());
        let w = rule("action = \"ignore\"");
        assert!(w.len() == 1 && w[0].contains("rules[0].scratchpad") && w[0].contains("ignored"), "{w:?}");
        let w = rule("action = \"tile\"");
        assert!(w.len() == 1 && w[0].contains("rules[0].action") && w[0].contains("float"), "{w:?}");
        for key in
            ["workspace = \"1\"", "monitor = 0", "slot = 0", "follow = true", "sticky = true", "enforce = \"always\""]
        {
            let w = rule(key);
            let name = key.split(' ').next().unwrap_or_default();
            assert!(w.len() == 1 && w[0].contains(&format!("rules[0].{name}")), "{key}: {w:?}");
        }
        assert!(
            warnings(
                "[[rules]]
exe = \"a.exe\"
scratchpad = false
workspace = 0"
            )
            .is_empty()
        );
    }

    /// Window variants: broken ones are reported by their path, the checks of a rule's keys apply
    /// to the keys a variant sets, `windows_match = "first"` with one variant has no effect.
    #[test]
    fn window_variants_are_checked() {
        let e = errors(
            "[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\ntitle = \"x\"\n[[rules.windows]]\naction = \"float\"\n\
             [[rules.windows]]\ntitle = { regex = \"(\" }\n",
        );
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("rules[0].windows[1]") && e[0].contains("no condition"), "{e:?}");
        assert!(e[1].contains("rules[0].windows[2]") && e[1].contains("invalid title regex"), "{e:?}");
        let w = warnings(
            "[general]\ndefault_workspaces = [\"main\"]\n[[rules]]\nexe = \"a.exe\"\nworkspace = \"main\"\n\
             windows_match = \"first\"\n[[rules.windows]]\ntitle = \"Settings\"\nscratchpad = true\nslot = 0\n",
        );
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("rules[0].windows_match"), "{w:?}");
        assert!(
            w[1].contains("rules[0].windows[0].slot") && w[1].contains("scratchpad"),
            "the variant's own keys: {w:?}"
        );
        let w = warnings("[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\nclass = \"Popup\"\nworkspace = \"nowhere\"\n");
        assert!(w.len() == 1 && w[0].contains("rules[0].windows[0].workspace"), "{w:?}");
        // The app's behaviour counts where the variant keeps it.
        let w = warnings(
            "[[rules]]\nexe = \"a.exe\"\naction = \"float\"\n[[rules.windows]]\nclass = \"X\"\nstack = \"s\"\n",
        );
        assert!(w.len() == 1 && w[0].contains("rules[0].windows[0].stack"), "{w:?}");
        let w = warnings("[[rules]]\nexe = \"a.exe\"\nscratchpad = true\n[[rules.windows]]\nclass = \"X\"\nslot = 1\n");
        assert!(w.len() == 1 && w[0].contains("rules[0].windows[0].slot"), "{w:?}");
        // A variant's geometry floats its windows: no "ignored with tile" for an app that tiles.
        let w = warnings(
            "[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\n[[rules.windows]]\nclass = \"X\"\n\
             geometry = { width = \"50%\", height = \"50%\" }\n",
        );
        assert!(w.is_empty(), "{w:?}");
        // P15v2-N1: a warning about the app's own keys is reported once, not again per variant.
        let w = warnings(
            "[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\nscratchpad = true\n\
             [[rules.windows]]\nclass = \"X\"\nborder = false\n[[rules.windows]]\nclass = \"Y\"\nborder = false\n",
        );
        assert!(w.len() == 1 && w[0].contains("rules[0].action"), "{w:?}");
        // P15v2-N2: `scratchpad = false` floats nothing; the app's `ignore` still counts.
        let w = warnings(
            "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules.windows]]\nclass = \"X\"\nscratchpad = false\nstack = \"s\"\n",
        );
        assert!(w.len() == 1 && w[0].contains("rules[0].windows[0].stack"), "{w:?}");
    }

    /// App groups: conditions of their own besides `apps`, an app without a condition, `match`
    /// without effect; a valid group is checked like a rule (its workspace, its variants).
    #[test]
    fn app_groups_are_checked() {
        let e = errors("[[rules]]\nexe = \"x.exe\"\napps = [\"a.exe\", {}]\n");
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("rules[0].exe") && e[1].contains("rules[0].apps[1]"), "{e:?}");
        let w = warnings(
            "[[rules]]\napps = [\"a.exe\", { exe = \"b.exe\", match = \"any\", class = \"C\" }]\nmatch = \"any\"\n\
             workspace = \"nowhere\"\n[[rules.windows]]\ntitle = \"x\"\nslot = 1\nscratchpad = true\n",
        );
        assert_eq!(w.len(), 4, "{w:?}");
        assert!(w[0].contains("rules[0].match") && w[1].contains("rules[0].apps[1].match"), "{w:?}");
        assert!(w.iter().any(|m| m.contains("rules[0].workspace")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("rules[0].windows[0].slot")), "{w:?}");
        assert!(errors("[[rules]]\napps = [\"a.exe\", { class = \"Popup\" }]\naction = \"float\"\n").is_empty());
    }

    /// Alternatives: a broken alternative is reported once for its rule or variant, too many
    /// alternatives are an error, `match = "any"` with fewer than two conditions has no effect, a
    /// variant may narrow by its path alone.
    #[test]
    fn alternatives_are_checked() {
        let e = errors(
            "[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\ntitle = { any = [{ regex = \"(\" }, { regex = \"[\" }, \"ok\"] }\n",
        );
        assert!(e.len() == 1 && e[0].contains("rules[0].windows[0]") && e[0].contains("regex"), "{e:?}");
        let many: Vec<String> = (0..9).map(|i| format!("\"t{i}\"")).collect();
        let text =
            format!("[[rules]]\nexe = \"a.exe\"\ntitle = [{{ any = [{0}] }}, {{ any = [{0}] }}]\n", many.join(", "));
        let e = errors(&text);
        assert!(e.len() == 1 && e[0].contains("rules[0]") && e[0].contains("too many alternatives"), "{e:?}");
        let w = warnings(
            "[[rules]]\nexe = \"a.exe\"\nmatch = \"any\"\ntitle = \"x\"\n[[rules.windows]]\nmatch = \"any\"\nclass = \"C\"\n",
        );
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("rules[0].match") && w[1].contains("rules[0].windows[0].match"), "{w:?}");
        assert!(errors("[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\npath = { contains = \"x\" }\n").is_empty());
        let w = warnings("[[rules]]\nexe = \"a.exe\"\nmatch = \"any\"\ntitle = \"x\"\nclass = \"y\"\n");
        assert!(w.is_empty(), "{w:?}");
    }

    /// A rule geometry in pixels so small that percent was probably meant (`99` instead of
    /// `"99%"`) is pointed out with the values in percent; real pixel sizes, percentages and
    /// small offsets of a real window are not.
    #[test]
    fn a_tiny_geometry_probably_meant_percent() {
        let rule = |g: &str| format!("[[rules]]\nexe = \"chrome.exe\"\ngeometry = {{ {g} }}");
        let w = warnings(&rule("width = 99, height = 99, x = 1, y = 1"));
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("rules[0].geometry") && w[0].contains("99 × 99 pixels"), "{w:?}");
        assert!(w[0].contains(r#"width = "99%", height = "99%", x = "1%", y = "1%""#), "{w:?}");
        assert!(w[0].contains(r#"width = "99px""#), "the warning names the way out: {w:?}");
        assert_eq!(warnings(&rule("width = 50, height = 80")).len(), 1);
        for fine in [
            r#"width = "99%", height = "99%", x = "1%", y = "1%""#,
            "width = 800, height = 600, x = 10, y = 10",
            "width = 120, height = 400",
            "width = 99, height = 99, x = 1500, y = 10",
            r#"width = 99, height = "50%""#,
            // P6v11-N3: pixels written with their unit are meant so.
            r#"width = "99px", height = "99px", x = 1, y = 1"#,
            r#"width = "100px", height = "56px""#,
        ] {
            assert!(warnings(&rule(fine)).is_empty(), "{fine}: {:?}", warnings(&rule(fine)));
        }
    }

    #[test]
    fn hotkey_checks() {
        let e = errors("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\"Alt + H\" = \"focus right\"");
        assert!(e[0].contains("same key combination"), "{e:?}");
        let e = errors("[hotkeys.bindings]\n\"alt+nothing\" = \"focus left\"");
        assert!(e[0].contains("unknown key"), "{e:?}");
        let w = warnings("[hotkeys.bindings]\n\"h\" = \"focus left\"");
        assert_eq!(w.len(), 1);
        let e = errors(
            "[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\nh = \"resize-edge left increase\"",
        );
        assert!(e[0].contains("global binding"), "{e:?}");
        // N10: two modes entered with the same keys.
        let e = errors(
            "[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.move]\nenter = \"Alt + R\"\n[hotkeys.modes.other]\nenter = \"alt+o\"",
        );
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("hotkeys.modes.resize.enter") && e[0].contains("mode 'move'"), "{e:?}");
    }

    #[test]
    fn application_entries_naming_the_same_application() {
        // N3 (phase 2, attempt 2): which entry applies would depend on the sort order.
        let e = errors("[hotkeys.bindings.\"alt+h\"]\napps = { \"Code\" = \"pass\", \"code.exe\" = \"focus left\" }\n");
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(
            e[0].contains("hotkeys.bindings.\"alt+h\".apps") && e[0].contains("\"Code\" and \"code.exe\""),
            "{e:?}"
        );
        let e = errors(
            "[hotkeys.modes.m]\nenter = \"alt+m\"\n[hotkeys.modes.m.bindings.h]\napps = { \"Google Chrome\" = \"pass\", \" google chrome\" = \"retile\", \"\" = \"pass\" }\n",
        );
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e.iter().all(|e| e.contains("hotkeys.modes.m.bindings.\"h\".apps")), "{e:?}");
        assert!(
            errors("[hotkeys.bindings.\"alt+h\"]\napps = { \"Code\" = \"pass\", \"Codex\" = \"retile\" }\n").is_empty()
        );
    }

    #[test]
    fn bar_widgets() {
        let e = errors("[bar]\nleft = [\"nope\"]");
        assert!(e[0].contains("unknown widget"), "{e:?}");
        let e = errors("[bar.widgets.git]\ntype = \"custom\"\n[bar]\nleft = [\"git\"]");
        assert!(e[0].contains("command"), "{e:?}");
        let w = warnings("[bar.widgets.weather]\ntype = \"custom\"\ncommand = \"curl wttr.in\"");
        assert!(w[0].contains("not placed"), "{w:?}");
        // Widgets placed only by an override are placed; overrides are checked like [bar].
        let text = "[bar.widgets.weather]\ntype = \"custom\"\ncommand = \"curl wttr.in\"\n\
                    [[bar.overrides]]\nmonitors = [1]\nright = [\"weather\", \"nope\"]\nheight = 5\n\
                    [[bar.overrides]]\nmonitors = []";
        let e = errors(text);
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("bar.overrides[0].height") && e[1].contains("bar.overrides[0].right[1]"), "{e:?}");
        let w = warnings(text);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("bar.overrides[1].monitors"), "{w:?}");
        // Power menu entries.
        let e = errors(
            "[bar.widgets.power]\nmenu = [{ action = \"lock\", command = \"retile\" }, { label = \"x\" }, { command = \"retile\" }]",
        );
        assert_eq!(e.len(), 3, "{e:?}");
        // The weather widget needs a place and a slow interval.
        let e = errors("[bar.widgets.weather]\ninterval_ms = 1000");
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e.iter().any(|m| m.contains("needs a place")) && e.iter().any(|m| m.contains("interval_ms")), "{e:?}");
        assert!(errors("[bar.widgets.weather]\nlocation = \"Berlin\"").is_empty());
        assert!(errors("[bar.widgets.weather]\nlatitude = 52.5\nlongitude = 13.4").is_empty());
        assert_eq!(errors("[bar.widgets.weather]\nlatitude = 95.0\nlongitude = 13.4").len(), 1);
        assert_eq!(errors("[bar.widgets.weather]\nlatitude = 1.0\nlocation = \"x\"").len(), 1);
        // Style options have ranges.
        let e = errors("[bar.widgets.clock]\nfont_size = 2\nmargin = -1\nborder_width = 30\nfont_family = \" \"");
        assert_eq!(e.len(), 4, "{e:?}");
        // Options the widget's kind does not read (the kind from `type` or the name).
        let w = warnings(
            "[bar.widgets.clock]\nmenu = [\"lock\"]\ninterval_ms = 500\nweek_numbers = true\n\
             [bar.widgets.cpu2]\ntype = \"cpu\"\npath = \"D:\\\\\"\nwarning = 80.0\n[bar]\nleft = [\"cpu2\"]",
        );
        assert_eq!(w.len(), 3, "{w:?}");
        assert!(w[0].contains("bar.widgets.clock.interval_ms") && w[0].contains("not used by clock widgets"), "{w:?}");
        assert!(w[1].contains("bar.widgets.clock.menu") && w[1].contains("only the power widget"), "{w:?}");
        assert!(w[2].contains("bar.widgets.cpu2.path") && w[2].contains("not used by cpu widgets"), "{w:?}");
        // Taskbar: the icon size has a range, `scope` belongs to the taskbar only.
        let text = "[bar.widgets.taskbar]
scope = \"workspace\"
icon_size = 4
tooltip = \"x\"
                    [bar.widgets.cpu]
scope = \"monitor\"
[bar]
left = [\"taskbar\", \"cpu\"]";
        let e = errors(text);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("bar.widgets.taskbar.icon_size"), "{e:?}");
        let w = warnings(text);
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("bar.widgets.cpu.scope") && w[1].contains("bar.widgets.taskbar.tooltip"), "{w:?}");
        assert!(
            errors(
                "[bar]
left = [\"taskbar\"]
[bar.widgets.taskbar]
icon_size = 64"
            )
            .is_empty()
        );
    }

    /// V2-N5: a weather or custom widget placed by its kind's name without a table can never
    /// show anything.
    #[test]
    fn placed_widgets_that_need_a_table() {
        let e = errors("[bar]\nright = [\"weather\", \"clock\"]");
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("bar.right[0]") && e[0].contains("[bar.widgets.weather]"), "{e:?}");
        let e = errors("[bar]\nleft = [\"custom\"]\n[[bar.overrides]]\ncenter = [\"weather\"]");
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("bar.left[0]") && e[0].contains("command"), "{e:?}");
        assert!(e[1].contains("bar.overrides[0].center[0]"), "{e:?}");
        assert!(errors("[bar]\nright = [\"weather\"]\n[bar.widgets.weather]\nlocation = \"Berlin\"").is_empty());
    }

    /// V2-N9: clock formats are checked with the bar's strftime parser.
    #[test]
    fn clock_formats() {
        let w = warnings("[bar.widgets.clock]\nformat = \"%a %#d. %b\"\nalt_format = \"%H:%M\"\ntooltip = \"%Q\"");
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("bar.widgets.clock.format") && w[0].contains("%-d"), "{w:?}");
        assert!(w[1].contains("bar.widgets.clock.tooltip"), "{w:?}");
        assert!(warnings("[bar.widgets.clock]\nformat = \"{icon} %-d.%m. %H:%M:%S 100%%\"").is_empty());
        let w = warnings("[bar.widgets.date]\ntype = \"clock\"\nformat = \"%{icon}H\"\n[bar]\nleft = [\"date\"]");
        assert_eq!(w.len(), 1, "a % before {{icon}} does not continue after it: {w:?}");
        assert!(warnings("[bar.widgets.cpu]\nformat = \"%#\"").is_empty(), "only clocks use strftime");
    }

    /// V2-M2: a bar that does not reserve space needs a work area offset at its edge.
    #[test]
    fn floating_bar_and_work_area_offset() {
        let w = warnings("[bar]\nreserve_space = false\nheight = 30\nmargin = { top = 4 }");
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("bar.reserve_space") && w[0].contains("global_work_area_offset.top = 34"), "{w:?}");
        assert!(warnings("[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false").is_empty());
        assert!(warnings("[[monitors]]\nwork_area_offset = { top = 32 }\n[bar]\nreserve_space = false").is_empty());
        let w = warnings(
            "[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nposition = \"bottom\"",
        );
        assert!(w[0].contains("global_work_area_offset.bottom = 32"), "{w:?}");
        assert!(warnings("[bar]\nreserve_space = false\nenabled = false").is_empty());
    }

    /// V3-N3: the check looks at the overrides of the bar (an override that moves the bar to
    /// the other edge, makes it taller or gives it a margin) ...
    #[test]
    fn floating_bar_overrides_are_checked() {
        let base = "[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n";
        assert!(warnings(base).is_empty(), "the base case is fine");
        for (case, extra) in [
            ("bottom", "[[bar.overrides]]\nmonitors = [1]\nposition = \"bottom\"\n"),
            ("taller", "[[bar.overrides]]\nmonitors = [2]\nheight = 60\n"),
            ("margin", "[[bar.overrides]]\nmonitors = \"primary\"\nmargin = { top = 20 }\n"),
        ] {
            let w = warnings(&format!("{base}{extra}"));
            assert_eq!(w.len(), 1, "{case}: {w:?}");
            assert!(w[0].contains("bar.overrides[0]"), "{case}: {w:?}");
        }
        // An override that changes only the widgets adds nothing.
        assert!(warnings(&format!("{base}[[bar.overrides]]\nmonitors = [1]\nleft = []\n")).is_empty());
    }

    /// ... and the units: with `layout.scale_with_dpi = false` the work area offsets are physical
    /// pixels, the bar's height logical ones.
    #[test]
    fn floating_bar_with_unscaled_offsets() {
        let unscaled = "[layout]\nscale_with_dpi = false\n[bar]\nreserve_space = false\nheight = 32\n";
        let w = warnings(&format!("[general]\nglobal_work_area_offset = {{ top = 32 }}\n{unscaled}"));
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("physical pixels") && w[0].contains("150 % the bar covers 48 px"), "{w:?}");
        assert!(warnings(&format!("[general]\nglobal_work_area_offset = {{ top = 64 }}\n{unscaled}")).is_empty());
    }

    #[test]
    fn rgb_devices() {
        let e = errors("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"");
        assert!(e[0].contains("host"), "{e:?}");
        let e = errors("[[rgb.devices]]\nname = \"kb\"\nbackend = \"razer\"");
        assert!(e[0].contains("razer_device"), "{e:?}");
        assert!(errors("[[rgb.devices]]\nname = \"kb\"\nbackend = \"razer\"\nrazer_device = \"keyboard\"").is_empty());
        let e = errors("[[rgb.devices]]\nname = \"p\"\nbackend = \"nanoleaf\"");
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("Nanoleaf devices need a host") && e[1].contains("token"), "{e:?}");
        assert!(
            errors("[[rgb.devices]]\nname = \"p\"\nbackend = \"nanoleaf\"\nhost = \"10.0.0.5\"\ntoken = \"x\"")
                .is_empty()
        );
        let e = errors("[[rgb.devices]]\nname = \"g\"\nbackend = \"govee\"");
        assert!(e[0].contains("Govee devices need a host"), "{e:?}");
    }

    /// A WLED strip split into zones (segments of the controller), and the start corner of a ring.
    #[test]
    fn wled_zones_and_ring_start_corner() {
        let zone = |name: &str, zone: &str, extra: &str| {
            format!(
                "[[rgb.devices]]\nname = \"{name}\"\nbackend = \"wled\"\nhost = \"wall.example.internal\"\n\
                 zone = \"{zone}\"\nlayout = \"ring\"\n{extra}"
            )
        };
        let wall = format!(
            "{}{}",
            zone("Wall bottom", "Zone 1", "start_corner = \"top-right\"\n"),
            zone("Wall top", "1", "start_corner = \"bottom-right\"\n")
        );
        assert!(errors(&wall).is_empty() && warnings(&wall).is_empty(), "{:?}", warnings(&wall));
        // The LEDs of a zone come from its segment.
        let w = warnings(&zone("Wall", "Zone 1", "led_count = 82\n"));
        assert!(w.len() == 1 && w[0].contains(".led_count") && w[0].contains("no effect with zone"), "{w:?}");
        // A whole strip keeps its led_count.
        let strip = "[[rgb.devices]]\nname = \"s\"\nbackend = \"wled\"\nhost = \"s.example.internal\"\nled_count = 9\n";
        assert!(warnings(strip).is_empty());
        // start_corner only moves a ring.
        let w = warnings(&format!("{strip}start_corner = \"bottom-left\"\n"));
        assert!(w.len() == 1 && w[0].contains(".start_corner") && w[0].contains("only used with"), "{w:?}");
        assert!(parse_str(&format!("{strip}start_corner = \"middle\"\n"), "test").is_err());
    }

    #[test]
    fn usb_rgb_devices() {
        for backend in ["roccat", "corsair-hydro", "qmk", "hyperx-mic"] {
            let device = format!("[[rgb.devices]]\nname = \"d\"\nbackend = \"{backend}\"\n");
            assert!(errors(&device).is_empty() && warnings(&device).is_empty(), "{backend}");
            let matched = format!("{device}match = \"1e7d:2e27\"\n");
            assert!(errors(&matched).is_empty() && warnings(&matched).is_empty(), "{backend}");
            let w = warnings(&format!("{device}host = \"10.0.0.2\"\nled_count = 12\n"));
            assert_eq!(w.len(), 2, "{w:?}");
            assert!(w[0].contains(".host") && w[0].contains("not used by"), "{w:?}");
            assert!(w[1].contains(".led_count") && w[1].contains("comes from the device"), "{w:?}");
        }
        let w = warnings("[[rgb.devices]]\nname = \"m\"\nbackend = \"roccat\"\nlayout_file = \"k.json\"\n");
        assert!(w[0].contains("only used by QMK"), "{w:?}");
        let unknown = parse_str("[[rgb.devices]]\nname = \"m\"\nbackend = \"roccat-kone\"\n", "test");
        assert!(unknown.is_err(), "unknown backends are refused");
    }

    /// Every key a backend does not read is reported, for every backend ([`RgbBackend::fields`]).
    #[test]
    fn keys_other_backends_read() {
        let all = "host = \"10.0.0.2\"\nport = 1\ntoken = \"abc\"\nlayout_file = \"k.json\"\nmatch = \"x\"\n\
                   zone = \"D_LED1\"\nled_count = 12\nrazer_device = \"mouse\"\n";
        for backend in RgbBackend::ALL {
            let name = serde_json::to_value(backend).unwrap().as_str().unwrap().to_owned();
            let w = warnings(&format!("[[rgb.devices]]\nname = \"d\"\nbackend = \"{name}\"\n{all}"));
            for key in crate::fx::RGB_BACKEND_KEYS {
                let warned = w.iter().any(|m| m.contains(&format!("rgb.devices[0].{key}:")) && m.contains("used by"));
                assert_eq!(warned, !backend.uses(key), "{name}.{key}: {w:?}");
            }
        }
        let w = warnings("[[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\nled_count = 8\n");
        assert!(w[0].contains("led_count is not used by OpenRGB devices"), "{w:?}");
    }

    #[test]
    fn fusion2_rgb_devices() {
        let device = |extra: &str| format!("[[rgb.devices]]\nname = \"d\"\nbackend = \"gigabyte-fusion2\"\n{extra}");
        for ok in
            ["", "zone = \"LED4\"\n", "zone = \"D_LED1\"\nled_count = 30\n", "zone = \"d_led4\"\nled_count = 1024\n"]
        {
            let text = device(ok);
            assert!(errors(&text).is_empty() && warnings(&text).is_empty(), "{text}");
        }
        let e = errors(&device("zone = \"ARGB_1\"\n"));
        assert!(e[0].contains(".zone") && e[0].contains("unknown zone 'ARGB_1'"), "{e:?}");
        let e = errors(&device("zone = \"D_LED2\"\nled_count = 1025\n"));
        assert!(e[0].contains("at most 1024 LEDs"), "{e:?}");
        let w = warnings(&device("zone = \"D_LED2\"\n"));
        assert!(w[0].contains(".led_count") && w[0].contains("number of LEDs on the strip"), "{w:?}");
        let w = warnings(&device("zone = \"LED1\"\nled_count = 3\nport = 1\n"));
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains(".port") && w[1].contains("only used by D_LED zones"), "{w:?}");
        assert!(warnings(&device("led_count = 3\n"))[0].contains("only used by D_LED zones"));
        let twice = format!("{}{}", device(""), device("zone = \"LED1\"\n"));
        let w = warnings(&twice);
        assert!(w.len() == 1 && w[0].contains("rgb.devices[1].name") && w[0].contains("called 'd' too"), "{w:?}");
    }

    /// P12v3-N1: a device an earlier device layout wrote for "Name #2" (plain `match`) binds the
    /// first free controller; the warning names the `match` that binds the second.
    #[test]
    fn openrgb_copies_with_a_plain_match() {
        let device = |name: &str, matcher: &str| {
            format!("[[rgb.devices]]\nname = \"{name}\"\nbackend = \"openrgb\"\nmatch = \"{matcher}\"\n")
        };
        let old = device("G.Skill Trident Z Neo #2", "G.Skill Trident Z Neo");
        assert!(errors(&old).is_empty());
        let w = warnings(&old);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("rgb.devices[0].match")
                && w[0].contains("not the one listed as 'G.Skill Trident Z Neo #2'")
                && w[0].contains("set match = \"G.Skill Trident Z Neo #2\""),
            "{w:?}"
        );
        for fine in [
            device("G.Skill Trident Z Neo #2", "G.Skill Trident Z Neo #2"),
            device("G.Skill Trident Z Neo 2", "G.Skill Trident Z Neo"),
            device("Left", "G.Skill Trident Z Neo"),
        ] {
            assert!(warnings(&fine).is_empty(), "{fine}");
        }
        let wled = "[[rgb.devices]]\nname = \"Strip #2\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nmatch = \"Strip\"\n";
        assert!(warnings(wled).iter().all(|w| !w.contains("listed as")), "only OpenRGB");
        // P12v4-N1: one controller split into zones by hand ("#1", "#2") is no device of the
        // earlier layout; `match = "Desk Strip #2"` would break it.
        let split = format!(
            "{}zone = \"Left\"\n{}zone = \"Right\"\n",
            device("Desk Strip #1", "Desk Strip"),
            device("Desk Strip #2", "Desk Strip")
        );
        assert!(warnings(&split).is_empty(), "{:?}", warnings(&split));
    }

    #[test]
    fn rgb_layouts() {
        let device = "[[rgb.devices]]\nname = \"fan\"\nbackend = \"openrgb\"\n";
        let e = errors(&format!("{device}layout = \"custom\""));
        assert!(e[0].contains("needs the LED positions"), "{e:?}");
        assert!(errors(&format!("{device}layout = \"custom\"\nleds = [[0.5, 0.0], [1.0, 0.5]]")).is_empty());
        let e = errors(&format!("{device}layout = \"custom\"\nleds = [[0.5, 9.0]]\nrotation = 400"));
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("leds[0][1]") && e[1].contains("rotation"), "{e:?}");
        let w = warnings(&format!("{device}layout = \"circle\"\nleds = [[0.5, 0.5]]"));
        assert!(w[0].contains("only used with layout = \"custom\""), "{w:?}");
        assert!(errors(&format!("{device}layout = \"circle\"\nrotation = -90")).is_empty());
    }

    /// Desktop placement (`position`, `size`): pixels instead of canvas fractions, the canvas
    /// ranges no longer apply; matrix columns.
    #[test]
    fn rgb_desktop_placement() {
        let device = "[[rgb.devices]]\nname = \"kb\"\nbackend = \"qmk\"\n";
        let placed = format!("{device}position = [-1700, 1200]\nsize = [1200, 400]\nrotation = 15\nflip_x = true\n");
        assert!(errors(&placed).is_empty() && warnings(&placed).is_empty(), "{:?}", errors(&placed));
        let e = errors(&format!("{device}position = [100, 200]\n"));
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains(".size") && e[0].contains("size = [width, height]"), "{e:?}");
        let e = errors(&format!("{device}position = [200000, 0]\nsize = [0, 10]\n"));
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("position[0]") && e[1].contains("size[0]"), "{e:?}");
        let w = warnings(&format!("{device}size = [100, 20]\n"));
        assert!(w[0].contains("only used together with position"), "{w:?}");
        let matrix = format!("{device}layout = \"matrix\"\ncolumns = 16\n");
        assert!(errors(&matrix).is_empty() && warnings(&matrix).is_empty());
        assert!(errors(&format!("{device}layout = \"matrix\"\ncolumns = 0\n"))[0].contains("columns"));
        let w = warnings(&format!("{device}layout = \"point\"\ncolumns = 4\n"));
        assert!(w[0].contains("only used with layout = \"matrix\""), "{w:?}");
    }

    /// Configurations written before desktop placement existed load and validate exactly as
    /// before: canvas coordinates, layouts, rotation and reverse are read unchanged.
    #[test]
    fn rgb_canvas_coordinates_still_work() {
        let text = "[wallpaper]\nenabled = true\n\n[rgb]\nenabled = true\nsource = \"wallpaper\"\n\n[[rgb.devices]]\nname = \"Keyboard\"\n\
                    backend = \"qmk\"\nlayout_file = 'C:\\qmk\\keyboard.json'\nx = 0.15\ny = 0.55\nwidth = 0.7\n\
                    height = 0.35\n\n[[rgb.devices]]\nname = \"Fan\"\nbackend = \"openrgb\"\nmatch = \"fan 1\"\n\
                    x = 0.85\ny = 0.1\nwidth = 0.1\nheight = 0.178\nlayout = \"circle\"\nrotation = 90\nreverse = true\n";
        assert!(errors(text).is_empty() && warnings(text).is_empty(), "{:?}", warnings(text));
        let cfg = parse_str(text, "test").unwrap();
        let fan = &cfg.rgb.devices[1];
        assert_eq!((fan.x, fan.y, fan.width, fan.height, fan.rotation), (0.85, 0.1, 0.1, 0.178, 90.0));
        assert_eq!((fan.layout, fan.reverse, fan.position, fan.size), (crate::fx::LedLayout::Circle, true, None, None));
        assert!(!fan.flip_x && !fan.flip_y && fan.columns.is_none());
        let p = crate::rgb_layout::Placement::from_device(fan);
        assert!(!p.desktop);
        // Written back, such a device gets none of the new keys.
        let written = toml::to_string(fan).unwrap();
        for key in ["position", "size", "flip_x", "flip_y", "columns"] {
            assert!(!written.contains(key), "{key} in {written}");
        }
        // Out-of-range canvas coordinates are still refused.
        assert!(errors("[[rgb.devices]]\nname = \"s\"\nbackend = \"openrgb\"\nx = 3\n")[0].contains(".x"));
    }

    #[test]
    fn wallpaper_widgets_are_validated() {
        let ok = "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [0, \"primary\"]\n\
                  position = [0.8, 0.3]\ndirection = \"right\"\nspeed = 0.5\nsilence_timeout = 3\n";
        assert!(errors(ok).is_empty() && warnings(ok).is_empty(), "{:?} {:?}", errors(ok), warnings(ok));
        let bad = "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nposition = [2, 0.5]\nspeed = 0\namplitude = 0.9\n\
                   silence_timeout = 0.5\nthickness = 50\ndot_size = -1\nsensitivity = 1.5\nglow = 2\nopacity = -1\n\
                   monitors = [1, 1]\n";
        let e = errors(bad);
        for key in [
            "position[0]",
            "speed",
            "amplitude",
            "silence_timeout",
            "thickness",
            "dot_size",
            "sensitivity",
            "glow",
            "opacity",
        ] {
            assert!(
                e.iter().any(|x| x.contains(&format!("wallpaper.widgets[0].{key}: must be between"))),
                "{key}: {e:?}"
            );
        }
        assert_eq!(e.len(), 9, "{e:?}");
        let w = warnings(bad);
        assert!(w.iter().any(|x| x.contains("monitors[1]: listed twice")), "{w:?}");
        assert!(w.iter().any(|x| x.contains("invisible")), "{w:?}");
        let w = warnings("[wallpaper]\naudio = false\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n");
        assert!(w.iter().any(|x| x.starts_with("warning: wallpaper.widgets: ")), "{w:?}");
        assert!(w.iter().any(|x| x.starts_with("warning: wallpaper.audio: ")), "{w:?}");
        let many = "[[wallpaper.widgets]]\nenabled = false\n".repeat(33);
        assert!(errors(&many).iter().any(|x| x.contains("at most 32 widgets")));
        assert!(warnings(&many).is_empty(), "disabled widgets need nothing");
    }

    /// The keys of a lyrics widget: ranges, blank texts, and keys of the other kind.
    #[test]
    fn lyrics_wallpaper_widgets_are_validated() {
        let ok = "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"lyrics\"\nposition = [0.5, 0.9]\n\
                  font_family = \"Bahnschrift\"\nfont_size = 40\nalign = \"right\"\nmax_width = 1.0\noffset_ms = -10000\n\
                  online = false\nlyrics_dir = 'D:\\Lyrics'\nreveal = \"line\"\nfallback = \"hide\"\ncolor = \"#ffd700\"\n";
        assert!(errors(ok).is_empty() && warnings(ok).is_empty(), "{:?} {:?}", errors(ok), warnings(ok));
        let bad = "[[wallpaper.widgets]]\nkind = \"lyrics\"\nfont_size = 4\nmax_width = 0.05\noffset_ms = 20000\n\
                   font_family = \" \"\nlyrics_dir = \"  \"\nposition = [0.5, 2]\n";
        let e = errors(bad);
        for key in ["font_size: must be between", "max_width: must be between", "offset_ms: must be between"] {
            assert!(e.iter().any(|x| x.contains(&format!("wallpaper.widgets[0].{key}"))), "{key}: {e:?}");
        }
        assert!(e.iter().any(|x| x.contains("font_family: must not be blank")), "{e:?}");
        assert!(e.iter().any(|x| x.contains("lyrics_dir: must not be blank")), "{e:?}");
        assert!(e.iter().any(|x| x.contains("position[1]: must be between")), "{e:?}");
        assert_eq!(e.len(), 6, "{e:?}");
        // Keys of the other kind are named; lyrics need no audio capture.
        let w = warnings(
            "[wallpaper]\nenabled = true\naudio = false\n[[wallpaper.widgets]]\nkind = \"lyrics\"\nspeed = 1\n",
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("wallpaper.widgets[0].speed") && w[0].contains("not used by lyrics widgets"), "{w:?}");
        let w = warnings("[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nshadow = false\n");
        assert!(w.iter().any(|x| x.contains("shadow is not used by audio-trace widgets")), "{w:?}");
    }

    /// The keys of status tiles: the address, secrets as references, ranges.
    #[test]
    fn status_tiles_are_validated() {
        let ok = "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argo.example.internal\"\n\
                  token = \"credman:tessera/argocd\"\nrefresh = 30\nanchor = \"bottom-right\"\n\
                  [[wallpaper.widgets]]\nkind = \"glances\"\nurl = \"http://vm.example.internal:61208\"\nmounts = [\"/\", \"/data\"]\n\
                  [[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://komodo.example.internal\"\n\
                  api_key = \"credman:k\"\napi_secret = \"env:KOMODO_SECRET\"\nlink = \"\"\n";
        assert!(errors(ok).is_empty() && warnings(ok).is_empty(), "{:?} {:?}", errors(ok), warnings(ok));
        let bad = "[[wallpaper.widgets]]\nkind = \"komodo\"\napi_key = \"s3cr3t-value\"\nlink = \"ftp://x\"\n\
                   url = \"https://user:pw@komodo.example.internal\"\nrefresh = 1\nwarn_at = 0\nscale = 9\nmounts = [\" \"]\n\
                   [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"gatus.example.internal\"\n\
                   link = \"https://u:p@gatus.example.internal\"\n\
                   [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal:99999\"\n\
                   link = \"https://gatus.example.internal:abc/\"\n";
        let e = errors(bad);
        for key in [
            "[0].link: must be",
            "[0].api_key: this looks like a secret",
            "[0].url: put credentials into username and password",
            "[0].refresh: must be between",
            "[0].warn_at: must be between",
            "[0].scale: must be between",
            "[0].mounts[0]: must name",
            "[1].url: must be an http",
            "[1].link: must not carry credentials",
            // The check splits an address like the transport: a port it cannot use is an error.
            "[2].url: is not a usable address",
            "[2].link: is not a usable address",
        ] {
            assert!(e.iter().any(|x| x.contains(&format!("wallpaper.widgets{key}"))), "{key}: {e:?}");
        }
        assert_eq!(e.len(), 11, "{e:?}");
        assert!(!e.iter().any(|x| x.contains("s3cr3t")), "the secret is never quoted: {e:?}");
        let w = warnings(
            "[[wallpaper.widgets]]\nkind = \"kubernetes\"\nurl = \"http://192.0.2.10\"\nusername = \"u\"\n\
             warn_at = 99\n[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"http://g\"\ntoken = \"env:T\"\n",
        );
        for key in [
            "[0].token: kubernetes answers only",
            "[0].username: basic",
            "[0].warn_at: warn_at is above",
            "[1].url: http://",
        ] {
            assert!(w.iter().any(|x| x.contains(&format!("wallpaper.widgets{key}"))), "{key}: {w:?}");
        }
    }

    /// Credentials of status tiles: empty fields read their standard entry (Komodo needs nothing
    /// in the file any more), `vault:` references are checked, a Kubernetes tile needs a name for
    /// its standard, and entry names that differ only in case are an error at each field.
    #[test]
    fn status_tile_credentials_are_validated() {
        let ok = "[wallpaper]\nenabled = true\n\
                  [[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://komodo.example.internal\"\n\
                  [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argo.example.internal\"\n\
                  [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"k3s\"\nurl = \"https://k3s.example.internal\"\n\
                  [[wallpaper.widgets]]\nkind = \"backup-ui\"\nurl = \"https://b.example.internal\"\nusername = \"backup\"\n\
                  [[wallpaper.widgets]]\nkind = \"crontab-ui\"\nurl = \"http://c.example.internal\"\n\
                  password = \"vault:apps/server/crontab-ui/api-tessera#PASSWORD\"\n\
                  [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"http://g.example.internal\"\n";
        assert!(errors(ok).is_empty(), "{:?}", errors(ok));
        // crontab-ui sends a password written in the file over http://; gatus' optional standard
        // does not warn.
        let w = warnings(ok);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("widgets[4].url: http://"), "{w:?}");

        // Without a name, the host of the address names the standard (`k`): no warning; an IP
        // names no system.
        let w = warnings(
            "[[wallpaper.widgets]]\nkind = \"kubernetes\"\nurl = \"https://192.0.2.10:6443\"\n\
             [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"my cluster\"\nurl = \"https://k.example.internal\"\n\
             [[wallpaper.widgets]]\nkind = \"kubernetes\"\nurl = \"https://k.example.internal\"\n",
        );
        assert!(w.iter().any(|x| x.contains("widgets[0].token") && x.contains("give the tile a name")), "{w:?}");
        assert!(w.iter().any(|x| x.contains("widgets[1].token") && x.contains("'my cluster' cannot be part")), "{w:?}");
        assert!(!w.iter().any(|x| x.contains("widgets[2].token")), "{w:?}");

        let e = errors(
            "[wallpaper]\nenabled = true\n\
             [[wallpaper.widgets]]\nkind = \"glances\"\nurl = \"https://n.example.internal\"\ntoken = \"vault:apps/x#\"\n\
             [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"K3s\"\nurl = \"https://a.example.internal\"\n\
             [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"k3s\"\nurl = \"https://b.example.internal\"\n\
             [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://g.example.internal\"\ntoken = \"vault:latinum/github#releases\"\n",
        );
        for key in [
            "[0].token: vault: needs",
            "[1].token: the Windows Credential Manager",
            "[2].token: the Windows Credential Manager",
            "[3].token: the entry latinum/github/releases",
        ] {
            assert!(e.iter().any(|x| x.contains(&format!("wallpaper.widgets{key}"))), "{key}: {e:?}");
        }
        assert_eq!(e.len(), 4, "{e:?}");
        // A disabled tile is not read: no conflict.
        let e = errors(
            "[wallpaper]\nenabled = true\n\
             [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"K3s\"\nurl = \"https://a.example.internal\"\n\
             [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"k3s\"\nenabled = false\nurl = \"https://b.example.internal\"\n",
        );
        assert!(e.is_empty(), "{e:?}");
    }

    /// `band`, `smoothing` and `[wallpaper] audio_device`: a band name, 0–1, any text (empty
    /// is the default device).
    #[test]
    fn audio_trace_bands_smoothing_and_the_audio_device() {
        let ok = "[wallpaper]\nenabled = true\naudio_device = \"  Speakers \"\n[[wallpaper.widgets]]\n\
                  band = \"bass\"\nsmoothing = 0.4\n";
        assert!(errors(ok).is_empty() && warnings(ok).is_empty(), "{:?} {:?}", errors(ok), warnings(ok));
        let cfg = crate::parse_str(ok, "test").unwrap();
        assert_eq!(cfg.wallpaper.audio_device, "  Speakers ");
        assert_eq!(cfg.wallpaper.widgets[0].band, crate::widget::TraceBand::Bass);
        let e = errors("[[wallpaper.widgets]]\nsmoothing = 1.5\n");
        assert!(e.iter().any(|x| x.contains("wallpaper.widgets[0].smoothing: must be between")), "{e:?}");
        let err = crate::parse_str("[[wallpaper.widgets]]\nband = \"sub\"\n", "test").unwrap_err().to_string();
        assert!(err.contains("unknown variant `sub`"), "{err}");
        let w = warnings("[wallpaper]\naudio = false\naudio_device = \"USB\"\n");
        assert!(w.iter().any(|x| x.starts_with("warning: wallpaper.audio_device: ")), "{w:?}");
        assert!(warnings("[wallpaper]\naudio = false\naudio_device = \" \"\n").is_empty());
    }

    #[test]
    fn scenes_are_validated() {
        let dir = std::env::temp_dir().join(format!("tessera-scene-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fg.png"), b"not really a png").unwrap();
        let ok = "[wallpaper]\ndefault = \"lake\"\n[wallpaper.scenes.lake]\nbackground = \"aurora\"\n\
                  parallax = { strength = 0.05, smoothing = 0.5, invert = true, y = false }\n\
                  [[wallpaper.scenes.lake.layers]]\nimage = \"fg.png\"\ndepth = -1.5\nopacity = 0.8\n\
                  scale = 0.5\noffset = [0.1, -0.2]\n";
        let cfg = crate::parse_str(ok, "test").unwrap();
        let scene = &cfg.wallpaper.scenes["lake"];
        assert_eq!(scene.layers[0].offset, [0.1, -0.2]);
        assert!(scene.parallax.invert && !scene.parallax.y && scene.parallax.x);
        let mut c = Checker::default();
        super::wallpaper_scenes(&mut c, &cfg.wallpaper, &dir);
        assert!(c.out.is_empty(), "{:?}", c.out);
        // Relative to another directory the image is missing: a warning, not an error.
        let mut c = Checker::default();
        super::wallpaper_scenes(&mut c, &cfg.wallpaper, &dir.join("elsewhere"));
        assert_eq!(c.out.len(), 1, "{:?}", c.out);
        assert_eq!(c.out[0].severity, Severity::Warning);
        assert!(c.out[0].to_string().starts_with("warning: wallpaper.scenes.lake.layers[0].image: "), "{}", c.out[0]);
        std::fs::remove_dir_all(&dir).unwrap();

        let five = "[[wallpaper.scenes.big.layers]]\nimage = \"a.png\"\n".repeat(5);
        let bad = format!(
            "[wallpaper.scenes.big]\nbackground = \"lake\"\nparallax = {{ strength = 0.5, smoothing = -1 }}\n\
             {five}\
             [wallpaper.scenes.lake]\nbackground = \" \"\n\
             [[wallpaper.scenes.lake.layers]]\nimage = \"\"\ndepth = 3\nopacity = 2\nscale = 0\noffset = [2, 0]\n\
             [wallpaper.scenes.Bad]\nbackground = \"x\"\n"
        );
        assert_eq!(
            errors(&bad),
            [
                "error: wallpaper.scenes.Bad: scene names have 1-64 characters from a-z, 0-9, _ and - and start with a \
                 letter or digit",
                "error: wallpaper.scenes.big.background: 'lake' is a scene; the background must be a wallpaper package",
                "error: wallpaper.scenes.big.parallax.strength: must be between 0 and 0.25 (is 0.5)",
                "error: wallpaper.scenes.big.parallax.smoothing: must be between 0 and 5 (is -1)",
                "error: wallpaper.scenes.big.layers: a scene has at most 4 layers",
                "error: wallpaper.scenes.lake.background: must name a wallpaper package",
                "error: wallpaper.scenes.lake.layers[0].image: needs an image file (PNG or JPEG)",
                "error: wallpaper.scenes.lake.layers[0].depth: must be between -2 and 2 (is 3)",
                "error: wallpaper.scenes.lake.layers[0].opacity: must be between 0 and 1 (is 2)",
                "error: wallpaper.scenes.lake.layers[0].scale: must be between 0.1 and 10 (is 0)",
                "error: wallpaper.scenes.lake.layers[0].offset: x must be between -1 and 1 (is 2)",
            ]
        );
        let unknown = crate::parse_str("[wallpaper.scenes.a]\nbackground = \"b\"\nfoo = 1\n", "test");
        assert!(unknown.is_err(), "unknown keys are rejected");
        // A scene named like a built-in wallpaper hides it.
        let w = warnings("[wallpaper.scenes.aurora]\nbackground = \"plasma\"\n");
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("wallpaper.scenes.aurora: the scene hides the built-in wallpaper 'aurora'"), "{w:?}");
        assert!(warnings("[wallpaper.scenes.my-aurora]\nbackground = \"aurora\"\n").is_empty());
        // Values from f32 fields read as written.
        assert_eq!(
            (number(0.1f32.into()), number(2.5), number(0.1), number(-1.0)),
            ("0.1".into(), "2.5".into(), "0.1".into(), "-1".into())
        );
        let e = errors("[wallpaper.scenes.s]\nbackground = \"b\"\nparallax = { strength = 0.3 }\n");
        assert!(e[0].ends_with("must be between 0 and 0.25 (is 0.3)"), "{e:?}");
    }

    #[test]
    fn wallpaper_schedules() {
        let ok = "[wallpaper]\nmax_render_height = 1440\n\
                  [[wallpaper.schedule]]\nmonitor = 1\nfrom = \"07:00\"\nto = \"19:00\"\nwallpaper = \"aurora\"\n\
                  [[wallpaper.schedule]]\nplaylist = [\"plasma\", \"nebula\"]\ninterval_minutes = 30\nshuffle = true\n";
        assert!(errors(ok).is_empty() && warnings(ok).is_empty(), "{:?} {:?}", errors(ok), warnings(ok));
        let e = errors(
            "[wallpaper]\nmax_render_height = 100\n\
             [[wallpaper.schedule]]\nwallpaper = \"a\"\nplaylist = [\"b\"]\n\
             [[wallpaper.schedule]]\nfrom = \"07:00\"\n\
             [[wallpaper.schedule]]\nfrom = \"07:00\"\nto = \"07:00\"\nplaylist = [\"a\", \" \"]\n\
             [[wallpaper.schedule]]\nwallpaper = \"a\"\ninterval_minutes = 0\n",
        );
        let expected = [
            "wallpaper.max_render_height: must be between 240 and 4320",
            "wallpaper.schedule[0]: set either wallpaper or playlist",
            "wallpaper.schedule[1]: needs a wallpaper or a playlist",
            "wallpaper.schedule[1]: from and to must be set together",
            "wallpaper.schedule[2].playlist[1]: must name a wallpaper package",
            "wallpaper.schedule[2]: from and to are both 07:00",
            "wallpaper.schedule[2].interval_minutes: a playlist needs interval_minutes",
            "wallpaper.schedule[3].interval_minutes: must be between 1 and 10080",
        ];
        assert_eq!(e.len(), expected.len(), "{e:#?}");
        for (e, x) in e.iter().zip(expected) {
            assert!(e.contains(x), "{e} does not contain {x}");
        }
        let w = warnings(
            "[wallpaper]\nspan = true\n[[wallpaper.schedule]]\nwallpaper = \"a\"\nshuffle = true\n\
             [[wallpaper.schedule]]\nmonitor = 2\nfrom = \"20:00\"\nto = \"06:00\"\nwallpaper = \"b\"\n",
        );
        assert_eq!(w.len(), 3, "{w:#?}");
        assert!(w[0].contains("shuffle") && w[1].contains("span mode") && w[2].contains("never applies"), "{w:#?}");
    }

    #[test]
    fn media_backgrounds_are_validated() {
        use crate::fx::{MediaFit, SceneBackground};
        let dir = std::env::temp_dir().join(format!("tessera-media-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("lake.jpg"), b"x").unwrap();
        std::fs::write(dir.join("sea.mp4"), b"x").unwrap();
        let ok = "[wallpaper.scenes.lake]\nbackground = { image = \"lake.jpg\", fit = \"contain\", color = \"#102030\" }\n\
                  [wallpaper.scenes.sea]\nbackground = { video = \"sea.mp4\", fit = \"fill\", fallback = \"aurora\" }\n\
                  params = { speed = 2 }\n";
        let cfg = crate::parse_str(ok, "test").unwrap();
        let SceneBackground::Media(lake) = &cfg.wallpaper.scenes["lake"].background else { panic!() };
        assert_eq!((lake.fit, lake.color.to_hex()), (MediaFit::Contain, "#102030".to_owned()));
        let sea = cfg.wallpaper.scenes["sea"].background.media().unwrap();
        assert_eq!((sea.fit, sea.fallback_package()), (MediaFit::Cover, Some("aurora")), "fill is cover");
        assert_eq!(cfg.wallpaper.scenes["sea"].background.package(), Some("aurora"));
        let mut c = Checker::default();
        super::wallpaper_scenes(&mut c, &cfg.wallpaper, &dir);
        assert!(c.out.is_empty(), "{:?}", c.out);
        // Missing files are warnings: the colour or the fallback is shown.
        let mut c = Checker::default();
        super::wallpaper_scenes(&mut c, &cfg.wallpaper, &dir.join("elsewhere"));
        let w: Vec<String> = c.out.iter().map(ToString::to_string).collect();
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(
            w[0].starts_with("warning: wallpaper.scenes.lake.background.image: ")
                && w[0].ends_with("color is shown instead")
        );
        assert!(
            w[1].starts_with("warning: wallpaper.scenes.sea.background.video: ")
                && w[1].ends_with("'aurora' is shown instead")
        );
        std::fs::remove_dir_all(&dir).unwrap();

        let bad = "[wallpaper.scenes.a]\nbackground = { image = \"a.png\", video = \"a.mp4\" }\n\
                   [wallpaper.scenes.b]\nbackground = { fit = \"tile\" }\n\
                   [wallpaper.scenes.c]\nbackground = { image = \"c.png\", fallback = \"a\" }\n\
                   [wallpaper.scenes.d]\nbackground = { video = \"d.mp4\", fallback = \" \" }\n";
        let e = errors(bad);
        assert_eq!(
            e,
            [
                "error: wallpaper.scenes.a.background: set either image or video, not both",
                "error: wallpaper.scenes.b.background: needs an image or a video: { image = \"…\" } or { video = \"…\" }",
                "error: wallpaper.scenes.c.background.fallback: 'a' is a scene; the background must be a wallpaper package",
                "error: wallpaper.scenes.d.background.fallback: must name a wallpaper package",
            ]
        );
        let w = warnings("[wallpaper.scenes.s]\nbackground = { image = \"s.txt\" }\nparams = { speed = 1 }\n");
        assert!(
            w.iter().any(|x| x.contains("s.background.image: not a known image type (expected .png, .jpg")),
            "{w:?}"
        );
        assert!(w.iter().any(|x| x.contains("s.params: an image or video has no parameters")), "{w:?}");
        let w = warnings("[wallpaper.scenes.s]\nbackground = { video = \"s.gif\" }\n");
        assert!(w.iter().any(|x| x.contains("not a known video type (expected .mp4")), "{w:?}");
        // Unknown keys and values are named.
        let e =
            crate::parse_str("[wallpaper.scenes.s]\nbackground = { image = \"a.png\", zoom = 2 }\n", "t").unwrap_err();
        assert!(e.to_string().contains("zoom"), "{e}");
        let e = crate::parse_str("[wallpaper.scenes.s]\nbackground = { image = \"a.png\", fit = \"crop\" }\n", "t");
        assert!(e.unwrap_err().to_string().contains("crop"));
        let e = crate::parse_str("[wallpaper.scenes.s]\nbackground = 3\n", "t").unwrap_err().to_string();
        assert!(e.contains("the name of a wallpaper package, or a table with image or video"), "{e}");
    }

    #[test]
    fn span_modes_and_monitor_overrides() {
        // The desktop canvas with one monitor keeping its own picture; an entry may set span alone.
        let ok = "[wallpaper]\nspan = \"desktop\"\n[[wallpaper.monitors]]\nmonitor = 2\nspan = \"monitor\"\n\
                  [[wallpaper.monitors]]\nmonitor = 0\nwallpaper = \"plasma\"\nparams = { speed = 2 }\n";
        assert!(errors(ok).is_empty() && warnings(ok).is_empty(), "{:?} {:?}", errors(ok), warnings(ok));
        let cfg = parse_str(ok, "test").unwrap();
        assert_eq!(cfg.wallpaper.span, crate::fx::WallpaperSpan::Desktop);
        assert_eq!(cfg.wallpaper.monitors[0].wallpaper, "", "the wallpaper of an entry is optional");
        // Per-monitor schedules apply in the desktop canvas (every monitor has its surface).
        let desktop_schedule =
            "[wallpaper]\nspan = \"desktop\"\n[[wallpaper.schedule]]\nmonitor = 2\nwallpaper = \"a\"\n";
        assert!(warnings(desktop_schedule).is_empty());
        // `true` per monitor is refused; overrides do nothing under `span = true`.
        let e = errors("[[wallpaper.monitors]]\nmonitor = 1\nspan = true\n");
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].starts_with("error: wallpaper.monitors[0].span: true (one window over all monitors)"), "{e:?}");
        let w = warnings("[wallpaper]\nspan = true\n[[wallpaper.monitors]]\nmonitor = 1\nspan = \"monitor\"\n");
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("wallpaper.monitors[0].span: has no effect while [wallpaper] span = true"), "{w:?}");
        // Entries without a wallpaper: parameters have nothing to apply to, nothing at all changes nothing.
        let w = warnings(
            "[[wallpaper.monitors]]\nmonitor = 1\nparams = { speed = 1 }\n[[wallpaper.monitors]]\nmonitor = 2\n",
        );
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("wallpaper.monitors[0].params: parameters belong to the wallpaper"), "{w:?}");
        assert!(w[1].contains("wallpaper.monitors[1]: changes nothing"), "{w:?}");
        let e = crate::parse_str("[wallpaper]\nspan = \"everywhere\"\n", "test").unwrap_err().to_string();
        assert!(e.contains("unknown span 'everywhere'"), "{e}");
    }

    /// Without file checks (the start of the FX service) the image and video files are not
    /// looked for: no warning about a missing one, the rest is checked as usual.
    #[test]
    fn file_checks_can_be_left_out() {
        let text = "[wallpaper.scenes.sea]\nbackground = { video = 'C:/nowhere/sea.mp4' }\n\
                    [wallpaper.scenes.lake]\nbackground = \"aurora\"\nlayers = [{ image = 'C:/nowhere/lake.png' }]\n";
        let cfg = crate::parse_str(text, "test").unwrap();
        let missing = |d: &[Diagnostic]| d.iter().filter(|d| d.message.contains("does not exist")).count();
        assert_eq!(missing(&validate(&cfg)), 2, "{:?}", validate(&cfg));
        assert_eq!(missing(&validate_with(&cfg, false)), 0);
        assert_eq!(validate_with(&cfg, false).len(), validate(&cfg).len() - 2);
    }

    /// P4v9-N5: the lyrics widget's own checks.
    #[test]
    fn lyrics_widget_keys_are_checked() {
        let ok = "[bar]\nright = [\"lyrics\"]\n[bar.widgets.lyrics]\noffset_ms = -300\nlyrics_dir = 'D:\\Lyrics'\n\
                  online = false\nreveal = \"line\"\nfallback = \"title\"\n";
        assert!(errors(ok).is_empty(), "{:?}", errors(ok));
        assert!(warnings(ok).is_empty(), "{:?}", warnings(ok));
        let e = errors("[bar]\nright = [\"lyrics\"]\n[bar.widgets.lyrics]\noffset_ms = 20000\nlyrics_dir = \" \"\n");
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e.iter().any(|m| m.contains("offset_ms") && m.contains("between -10000 and 10000")), "{e:?}");
        assert!(e.iter().any(|m| m.contains("lyrics_dir") && m.contains("must not be empty")), "{e:?}");
        let w = warnings("[bar]\nright = [\"clock\"]\n[bar.widgets.clock]\nreveal = \"word\"\n");
        assert!(w.iter().any(|m| m.contains("reveal is not used by clock widgets")), "{w:?}");
    }

    #[test]
    fn transparency_modes_are_checked() {
        let ok = "[transparency]\nenabled = true\nmode = \"overlap\"\nfront_border = true\n";
        assert!(warnings(ok).is_empty(), "{:?}", warnings(ok));
        assert!(
            warnings("[transparency]\nenabled = true\nmode = \"floating\"\nfloating_alpha = 10\n")
                .iter()
                .any(|m| m.contains("transparency.floating_alpha"))
        );
        assert!(
            warnings("[transparency]\nenabled = true\nfloating_alpha = 10\n").is_empty(),
            "floating_alpha only counts in the mode floating"
        );
        let w = warnings("[transparency]\nfront_border = true\n");
        assert!(w.iter().any(|m| m.contains("transparency.front_border") && m.contains("enabled")), "{w:?}");
        let w = warnings("[border]\nenabled = false\n[transparency]\nenabled = true\nfront_border = true\n");
        assert!(w.iter().any(|m| m.contains("border.enabled")), "{w:?}");
        let w =
            warnings("[border]\nimplementation = \"overlay\"\n[transparency]\nenabled = true\nfront_border = true\n");
        assert!(w.iter().any(|m| m.contains("transparency.front_border") && m.contains("system")), "{w:?}");
        assert!(parse_str("[transparency]\nmode = \"blur\"\n", "test").is_err());
    }
}

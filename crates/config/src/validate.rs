//! Semantic validation of a parsed configuration.
//!
//! Structural problems (unknown keys, wrong types, unparsable commands) are rejected by the TOML
//! parser with line numbers. This module checks everything that needs context: value ranges,
//! references between sections, duplicate hotkeys, regular expressions and so on.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tessera_core::layout::Layout;
use tessera_core::rules::{MonitorRef, RuleSet, WorkspaceRef};

use crate::Config;
use crate::bar::WidgetKind;
use crate::fx::RgbBackend;
use crate::hotkey::Hotkey;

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

#[derive(Default)]
struct Checker {
    out: Vec<Diagnostic>,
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
            self.error(path, format!("must be between {min} and {max} (is {v})"));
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

/// Validates a configuration. Errors make the configuration unusable; warnings are reported.
#[must_use]
pub fn validate(cfg: &Config) -> Vec<Diagnostic> {
    let mut c = Checker::default();
    general(&mut c, cfg);
    layouts(&mut c, cfg);
    monitors(&mut c, cfg);
    rules(&mut c, cfg);
    decorations(&mut c, cfg);
    hotkeys(&mut c, cfg);
    bar(&mut c, cfg);
    fx(&mut c, cfg);
    c.out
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
    // Compile every rule on its own so that all broken rules are reported, not just the first.
    for (i, rule) in cfg.rules.iter().enumerate() {
        if let Err(e) = RuleSet::compile(std::slice::from_ref(rule)) {
            // The compiler numbers the rule within the slice it was given (always 0 here).
            let message = e.to_string();
            let message =
                message.strip_prefix("rule 0").map_or_else(|| message.clone(), |rest| format!("rule {i}{rest}"));
            c.error(format!("rules[{i}]"), message);
        }
    }
    let mut names: BTreeSet<String> = cfg.general.default_workspaces.iter().map(|n| n.to_lowercase()).collect();
    for m in &cfg.monitors {
        names.extend(m.workspaces.iter().map(|w| w.name.to_lowercase()));
    }
    let aliases: BTreeSet<String> =
        cfg.monitors.iter().filter_map(|m| m.name.as_ref().map(|n| n.to_lowercase())).collect();
    for (i, r) in cfg.rules.iter().enumerate() {
        let path = format!("rules[{i}]");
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
    }
}

fn decorations(c: &mut Checker, cfg: &Config) {
    c.range_i("border.width", i64::from(cfg.border.width), 0, 50);
    c.range_i("border.offset", i64::from(cfg.border.offset), -50, 50);
    if cfg.transparency.enabled && cfg.transparency.alpha < 30 {
        c.warn("transparency.alpha", "unfocused windows will be almost invisible");
    }
    c.range_i("animation.duration_ms", i64::from(cfg.animation.duration_ms), 0, 2000);
    c.range_i("animation.fps", i64::from(cfg.animation.fps), 1, 240);
    c.range_i("stackbar.height", i64::from(cfg.stackbar.height), 8, 200);
    c.range_i("stackbar.tab_width", i64::from(cfg.stackbar.tab_width), 20, 2000);
    c.range_f("stackbar.font_size", f64::from(cfg.stackbar.font_size), 4.0, 72.0);
}

fn hotkeys(c: &mut Checker, cfg: &Config) {
    let hk = &cfg.hotkeys;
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
    let sections = |c: &mut Checker, base: &str, lists: [(&str, Option<&Vec<String>>); 3]| {
        for (section, list) in lists {
            for (i, name) in list.into_iter().flatten().enumerate() {
                if b.widget(name).is_some() || b.widgets.contains_key(name) {
                    // A table without a type is reported with the widget tables below.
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
        if w.menu.is_some() && kind != WidgetKind::Power {
            c.warn(format!("{base}.menu"), "only the power widget has a menu; this option is ignored");
        }
        if w.font_family.as_deref().is_some_and(|f| f.trim().is_empty()) {
            c.error(format!("{base}.font_family"), "must not be empty (remove it to use bar.font_family)");
        }
        if !b.referenced_widgets().any(|r| r == name) {
            c.warn(base, "widget is defined but not placed in bar.left, bar.center, bar.right or an override");
        }
    }
}

fn fx(c: &mut Checker, cfg: &Config) {
    let w = &cfg.wallpaper;
    c.range_i("wallpaper.fps", i64::from(w.fps), 1, 240);
    c.range_f("wallpaper.render_scale", f64::from(w.render_scale), 0.1, 1.0);
    if w.default.trim().is_empty() {
        c.error("wallpaper.default", "must name a wallpaper package");
    }
    let mut seen = BTreeSet::new();
    for (i, m) in w.monitors.iter().enumerate() {
        if !seen.insert(m.monitor) {
            c.error(format!("wallpaper.monitors[{i}].monitor"), format!("monitor {} is assigned twice", m.monitor));
        }
    }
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
        match d.backend {
            RgbBackend::Wled if d.host.as_deref().is_none_or(|h| h.trim().is_empty()) => {
                c.error(format!("{base}.host"), "WLED devices need a host");
            }
            RgbBackend::Razer if d.razer_device.is_none() => {
                c.error(format!("{base}.razer_device"), "Razer devices need razer_device (keyboard, mouse, ...)");
            }
            _ => {}
        }
        for (k, v) in [("x", d.x), ("y", d.y)] {
            c.range_f(&format!("{base}.{k}"), f64::from(v), -1.0, 2.0);
        }
        for (k, v) in [("width", d.width), ("height", d.height)] {
            c.range_f(&format!("{base}.{k}"), f64::from(v), 0.0, 4.0);
        }
        c.range_f(&format!("{base}.brightness"), f64::from(d.brightness), 0.0, 1.0);
        c.range_f(&format!("{base}.gamma"), f64::from(d.gamma), 0.1, 5.0);
        if let Some(n) = d.led_count {
            c.range_i(&format!("{base}.led_count"), i64::from(n), 1, 10_000);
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
    }

    #[test]
    fn rgb_devices() {
        let e = errors("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"");
        assert!(e[0].contains("host"), "{e:?}");
        let e = errors("[[rgb.devices]]\nname = \"kb\"\nbackend = \"razer\"");
        assert!(e[0].contains("razer_device"), "{e:?}");
        assert!(errors("[[rgb.devices]]\nname = \"kb\"\nbackend = \"razer\"\nrazer_device = \"keyboard\"").is_empty());
    }
}

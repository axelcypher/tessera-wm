//! Migration from komorebi.
//!
//! Converts `komorebi.json` (static configuration, including custom layout files),
//! `applications.json` (application specific configuration), `whkdrc` or `komorebi.ahk`
//! (hotkeys) and `komorebi.bar.json` or a yasb bar (`config.yaml` with `styles.css`) into a
//! Tessera [`Config`]. Every decision is recorded in a
//! [`MigrationReport`] so users can see exactly what was converted, approximated or skipped:
//! every key of every JSON object is either converted or reported, and every hotkey line that
//! cannot be converted is listed. `docs/migration.md` contains the complete mapping table.

mod ahk;
mod applications;
mod bar;
mod detect;
mod komorebi;
mod neutral;
mod rules;
mod theme;
mod whkd;
mod yasb;

pub use detect::{FileKind, detect};
pub use neutral::{Wording, neutral_text, origin_phrase, source_label};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::bar::BarMonitor;
use crate::paths::home_dir;
use crate::{Config, DEFAULT_CONFIG_TEMPLATE};

/// Contents of the komorebi files to migrate.
#[derive(Debug, Clone, Default)]
pub struct MigrationInput {
    /// `komorebi.json`.
    pub komorebi_json: Option<String>,
    /// `applications.json` (the file named by `app_specific_configuration_path`).
    pub applications_json: Option<String>,
    /// Further application files, when `app_specific_configuration_path` lists several.
    pub extra_applications_json: Vec<String>,
    /// `whkdrc`.
    pub whkdrc: Option<String>,
    /// `komorebi.ahk` (ignored when `whkdrc` is given).
    pub ahk: Option<String>,
    /// `komorebi.bar.json`.
    pub bar_json: Option<String>,
    /// yasb's `config.yaml` (migrated instead of `komorebi.bar.json`).
    pub yasb_config: Option<String>,
    /// yasb's `styles.css`.
    pub yasb_styles: Option<String>,
    /// Custom layout files referenced by `komorebi.json`, keyed by the path as written there.
    pub custom_layouts: BTreeMap<String, String>,
}

/// Severity of a report entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReportLevel {
    /// Converted 1:1.
    Migrated,
    /// Converted with a behavioural difference worth knowing.
    Approximated,
    /// Not converted.
    Skipped,
}

/// One line of the migration report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportEntry {
    /// What happened.
    pub level: ReportLevel,
    /// The komorebi file the entry is about (`komorebi.json`, `whkdrc`, ...).
    pub source: &'static str,
    /// Human readable description.
    pub message: String,
}

/// What happened during a migration.
#[derive(Debug, Clone, Default)]
pub struct MigrationReport {
    /// All entries in the order they were recorded.
    pub entries: Vec<ReportEntry>,
    /// Number of bindings converted from the hotkey file (`None` if no hotkey file was given).
    /// `Some(0)` means the file yielded nothing and Tessera's default bindings were used.
    pub hotkey_bindings: Option<usize>,
    /// How the entries and [`MigrationReport::to_markdown`] name the files and programs.
    pub wording: Wording,
}

impl MigrationReport {
    pub(crate) fn migrated(&mut self, source: &'static str, message: impl Into<String>) {
        self.entries.push(ReportEntry { level: ReportLevel::Migrated, source, message: message.into() });
    }

    pub(crate) fn approximated(&mut self, source: &'static str, message: impl Into<String>) {
        self.entries.push(ReportEntry { level: ReportLevel::Approximated, source, message: message.into() });
    }

    pub(crate) fn skipped(&mut self, source: &'static str, message: impl Into<String>) {
        self.entries.push(ReportEntry { level: ReportLevel::Skipped, source, message: message.into() });
    }

    /// Number of entries with a given level.
    #[must_use]
    pub fn count(&self, level: ReportLevel) -> usize {
        self.entries.iter().filter(|e| e.level == level).count()
    }

    /// Renders the report as Markdown.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let (title, migrated, migrated_title) = match self.wording {
            Wording::Named => ("komorebi → Tessera migration report", "migrated", "Migrated"),
            Wording::Neutral => ("Imported settings", "imported", "Imported"),
        };
        let mut out = format!("# {title}\n\n");
        let _ = writeln!(
            out,
            "- {migrated}: {}\n- approximated: {}\n- skipped: {}\n",
            self.count(ReportLevel::Migrated),
            self.count(ReportLevel::Approximated),
            self.count(ReportLevel::Skipped)
        );
        for (level, title) in [
            (ReportLevel::Skipped, "Skipped (needs manual attention)"),
            (ReportLevel::Approximated, "Approximated"),
            (ReportLevel::Migrated, migrated_title),
        ] {
            let items: Vec<&ReportEntry> = self.entries.iter().filter(|e| e.level == level).collect();
            if items.is_empty() {
                continue;
            }
            let _ = writeln!(out, "## {title}\n");
            for e in items {
                let _ = writeln!(out, "- **{}**: {}", e.source, e.message);
            }
            out.push('\n');
        }
        out
    }
}

/// A JSON object whose keys are tracked: every key that was not read is reported by
/// [`Obj::finish`], so nothing is dropped silently.
pub(crate) struct Obj<'a> {
    map: &'a Map<String, Value>,
    ctx: String,
    used: BTreeSet<String>,
    /// Keys whose value has an unexpected type (reported by [`Obj::finish`]).
    invalid: Vec<String>,
}

impl<'a> Obj<'a> {
    pub(crate) fn new(map: &'a Map<String, Value>, ctx: impl Into<String>) -> Self {
        Self { map, ctx: ctx.into(), used: BTreeSet::new(), invalid: Vec::new() }
    }

    fn path(&self, key: &str) -> String {
        if self.ctx.is_empty() { key.to_owned() } else { format!("{}.{key}", self.ctx) }
    }

    /// Reads a key (and marks it as handled).
    pub(crate) fn get(&mut self, key: &str) -> Option<&'a Value> {
        self.used.insert(key.to_owned());
        self.map.get(key)
    }

    /// Reads a key and converts its value; a value of the wrong type is reported (as `expected`)
    /// instead of being dropped silently.
    pub(crate) fn typed<T>(
        &mut self,
        key: &str,
        expected: &str,
        convert: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Option<T> {
        let value = self.get(key)?;
        let converted = convert(value);
        if converted.is_none() && !value.is_null() {
            let path = self.path(key);
            self.invalid.push(format!(
                "option '{path}' has an unsupported value {value} (expected {expected}); it was not migrated"
            ));
        }
        converted
    }

    pub(crate) fn bool(&mut self, key: &str) -> Option<bool> {
        self.typed(key, "true or false", Value::as_bool)
    }

    pub(crate) fn int(&mut self, key: &str) -> Option<i64> {
        self.typed(key, "an integer", Value::as_i64)
    }

    pub(crate) fn uint(&mut self, key: &str) -> Option<u64> {
        self.typed(key, "a non-negative integer", Value::as_u64)
    }

    pub(crate) fn float(&mut self, key: &str) -> Option<f64> {
        self.typed(key, "a number", Value::as_f64)
    }

    pub(crate) fn str(&mut self, key: &str) -> Option<&'a str> {
        self.typed(key, "a string", Value::as_str)
    }

    pub(crate) fn object(&mut self, key: &str) -> Option<&'a Map<String, Value>> {
        self.typed(key, "an object", Value::as_object)
    }

    /// Marks a key as handled and returns whether it is present.
    pub(crate) fn take(&mut self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Marks every key as handled (the caller reported the object as a whole).
    pub(crate) fn mark_all(&mut self) {
        self.used.extend(self.map.keys().cloned());
    }

    /// Reports every key that was not handled and every value of an unexpected type.
    pub(crate) fn finish(self, source: &'static str, report: &mut MigrationReport) {
        for message in &self.invalid {
            report.skipped(source, message.clone());
        }
        for key in self.map.keys().filter(|k| !self.used.contains(*k)) {
            let path = self.path(key);
            report.skipped(source, format!("option '{path}' has no Tessera equivalent and was not migrated"));
        }
    }
}

/// The hotkeys of the commented default configuration (used when a hotkey file yields none).
fn template_hotkeys() -> crate::HotkeySettings {
    crate::parse_str(DEFAULT_CONFIG_TEMPLATE, "template").map(|c| c.hotkeys).unwrap_or_default()
}

/// Converts komorebi's `applications.json` into rules (named after their application) and the
/// report of what could not be converted (used for the community rules, see
/// [`crate::community`]). The rules are not compiled: the caller compiles them within the limits
/// of the community rules.
pub(crate) fn applications_rules(text: &str) -> (Vec<tessera_core::rules::Rule>, MigrationReport) {
    let mut cfg = Config::default();
    let mut report = MigrationReport::default();
    applications::migrate_with(text, &mut cfg, &mut report, rules::convert_unchecked);
    (cfg.rules, report)
}

/// The id of a komorebi `Legacy` identifier converted into a regular expression (`None` for
/// other regular expressions).
pub(crate) fn legacy_id(regex: &str) -> Option<String> {
    rules::legacy_id(regex)
}

/// Short human readable description of the conditions of a rule, e.g.
/// `exe = "steam.exe" and class starts or ends with "Chrome"`.
pub(crate) fn describe_conditions(rule: &tessera_core::rules::Rule) -> String {
    rules::describe(rule)
}

/// Converts komorebi configuration into a Tessera configuration.
#[must_use]
pub fn migrate(input: &MigrationInput) -> (Config, MigrationReport) {
    migrate_with(input, Wording::Named)
}

/// [`migrate`] with the report in the given wording: [`Wording::Neutral`] names every entry by
/// the kind of settings it is about ("Hotkeys", "Bar", ...) and words the messages without the
/// names of other programs (the settings application shows it).
#[must_use]
pub fn migrate_with(input: &MigrationInput, wording: Wording) -> (Config, MigrationReport) {
    let (cfg, mut report) = migrate_named(input);
    if wording == Wording::Neutral {
        report = neutral::reword(report);
    }
    (cfg, report)
}

fn migrate_named(input: &MigrationInput) -> (Config, MigrationReport) {
    let mut cfg = Config::default();
    let mut report = MigrationReport::default();
    let applications_given = input.applications_json.is_some() || !input.extra_applications_json.is_empty();
    let facts = input
        .komorebi_json
        .as_ref()
        .map(|text| komorebi::migrate(text, &input.custom_layouts, applications_given, &mut cfg, &mut report));
    for text in input.applications_json.iter().chain(&input.extra_applications_json) {
        applications::migrate(text, &mut cfg, &mut report);
    }
    let hotkey_source = match (&input.whkdrc, &input.ahk) {
        (Some(text), _) => {
            whkd::migrate(text, &mut cfg, &mut report);
            Some("whkdrc")
        }
        (None, Some(text)) => {
            ahk::migrate(text, &mut cfg, &mut report);
            Some("komorebi.ahk")
        }
        (None, None) => None,
    };
    if input.whkdrc.is_some() && input.ahk.is_some() {
        report.skipped("komorebi.ahk", "both whkdrc and komorebi.ahk were given; only whkdrc was migrated");
    }
    report.hotkey_bindings = hotkey_source.map(|_| cfg.hotkeys.bindings.len());
    if let Some(source) = hotkey_source
        && cfg.hotkeys.bindings.is_empty()
    {
        cfg.hotkeys = template_hotkeys();
        report.skipped(
            source,
            "no hotkey could be migrated; Tessera's default bindings are used instead (see `tesserac init`)",
        );
    }
    let (bar_migrated, bar_source) = match &input.yasb_config {
        Some(text) => {
            if input.bar_json.is_some() {
                report.skipped(
                    "komorebi.bar.json",
                    "a yasb configuration was given as well; only the yasb bar was migrated",
                );
            }
            (yasb::migrate(text, input.yasb_styles.as_deref(), &mut cfg, &mut report), yasb::SRC)
        }
        None => {
            if input.yasb_styles.is_some() {
                report.skipped("yasb styles.css", "styles.css is only migrated together with yasb's config.yaml");
            }
            (input.bar_json.as_ref().is_some_and(|text| bar::migrate(text, &mut cfg, &mut report)), "komorebi.bar.json")
        }
    };
    reconcile_bar(
        &mut cfg,
        &mut report,
        &BarFacts {
            migrated: bar_migrated,
            source: bar_source,
            top_offset: facts.is_some_and(|f| f.top_offset),
            komorebi: input.komorebi_json.is_some(),
        },
    );
    (cfg, report)
}

/// What [`reconcile_bar`] needs to know.
struct BarFacts {
    /// A bar configuration was migrated.
    migrated: bool,
    /// The file it came from (for the report).
    source: &'static str,
    /// komorebi.json reserves space at the top.
    top_offset: bool,
    /// komorebi.json was migrated.
    komorebi: bool,
}

/// Makes sure the built-in bar is not enabled silently next to another bar.
///
/// * A migrated `komorebi.bar.json` or yasb bar enables the bar. When the bar reserves its own
///   space (`reserve_space`, an AppBar: Windows shrinks the work area by the bar's band), the top
///   offsets that komorebi reserved for the old bar are reduced by that band, so that windows do
///   not keep a gap of the bar's height. A bar that does not reserve space floats above the
///   windows, exactly like the old bar did, so the offsets are kept: they are what keeps tiled
///   windows clear of it (V2-M2).
/// * Without a bar configuration but with a top work area offset another bar (yasb, komorebi-bar
///   with a separate configuration, ...) is assumed and the built-in bar is disabled.
/// * Otherwise the built-in bar keeps its default (enabled) and the report says so.
fn reconcile_bar(cfg: &mut Config, report: &mut MigrationReport, facts: &BarFacts) {
    const SRC: &str = "komorebi.bar.json";
    let &BarFacts { migrated: bar_migrated, source, top_offset, komorebi } = facts;
    if bar_migrated {
        let top = cfg.bar.position == crate::bar::BarPosition::Top;
        // The band the bar takes at its edge (logical pixels).
        let band = i32::try_from(cfg.bar.height)
            .unwrap_or(i32::MAX)
            .saturating_add(cfg.bar.margin.top.max(0))
            .saturating_add(cfg.bar.margin.bottom.max(0));
        if !cfg.bar.reserve_space {
            floating_bar_offsets(cfg, report, source, band);
        } else if top_offset && top {
            reduce_top_offsets(cfg, report, source, band);
        }
        return;
    }
    if !komorebi {
        return;
    }
    if top_offset {
        cfg.bar.enabled = false;
        report.approximated(
            SRC,
            "bar.enabled = false: komorebi.json reserves space at the top (work_area_offset), so another bar is assumed. \
             To use Tessera's bar, set [bar] enabled = true and remove the offset",
        );
    } else {
        report.approximated(
            SRC,
            "Tessera's built-in bar is enabled (its default); set [bar] enabled = false if you use another bar",
        );
    }
}

/// How a monitor of a bar selection is named in the report.
fn describe_monitor(m: &BarMonitor) -> String {
    match m {
        BarMonitor::Index(i) => format!("monitor {i}"),
        BarMonitor::Primary => "the primary monitor".to_owned(),
        BarMonitor::Name(name) => format!("monitor '{name}'"),
    }
}

/// The bar reserves its band (`reserve_space = true`): komorebi's top offsets for the old bar
/// are reduced by it on the monitors that show the bar.
fn reduce_top_offsets(cfg: &mut Config, report: &mut MigrationReport, source: &'static str, band: i32) {
    let global = &mut cfg.general.global_work_area_offset.top;
    let Some(selected) = cfg.bar.monitors.entries() else {
        // The bar is on every monitor: take its band from the global offset first.
        let from_global = (*global).clamp(0, band);
        *global -= from_global;
        let rest = band - from_global;
        for m in &mut cfg.monitors {
            m.work_area_offset.top = m.work_area_offset.top.saturating_sub(rest).max(0);
        }
        report.approximated(
            source,
            format!(
                "the top work area offsets were reduced by the bar's height ({band} px): Tessera's bar reserves its \
                 own space (reserve_space = true)"
            ),
        );
        return;
    };
    // Only some monitors show the bar: compensate on those monitors (offsets add up).
    let global = *global;
    let mut reduced = Vec::new();
    for (i, m) in cfg.monitors.iter_mut().enumerate() {
        if selected.contains(&BarMonitor::Index(i)) {
            let total = global.saturating_add(m.work_area_offset.top);
            let wanted = total.saturating_sub(band).max(0);
            m.work_area_offset.top = wanted.saturating_sub(global);
            reduced.push(i);
        }
    }
    if !reduced.is_empty() {
        let list: Vec<String> = reduced.iter().map(ToString::to_string).collect();
        report.approximated(
            source,
            format!(
                "the top work area offsets of the monitors with a bar ({}) were reduced by the bar's height ({band} px): \
                 Tessera's bar reserves its own space (reserve_space = true)",
                list.join(", ")
            ),
        );
    }
    // Monitors selected by name, as "primary", or by an index without a [[monitors]] entry.
    let unresolved: Vec<String> = selected
        .iter()
        .filter(|m| !matches!(m, BarMonitor::Index(i) if reduced.contains(i)))
        .map(describe_monitor)
        .collect();
    if !unresolved.is_empty() && global > 0 {
        report.skipped(
            source,
            format!(
                "the top work area offset of {} was not reduced (the migration cannot tell which [[monitors]] entry \
                 it is): Tessera's bar reserves its own {band} px there, so reduce that monitor's offset by hand (a \
                 [[monitors]] work_area_offset.top of -{} cancels the global offset)",
                unresolved.join(", "),
                global.min(band)
            ),
        );
    }
}

/// The bar floats above the windows (`reserve_space = false`), like a yasb bar with
/// `windows_app_bar: false`: the work area offsets are what keeps tiled windows clear of it, so
/// they are kept; the report says when they are too small for the bar.
fn floating_bar_offsets(cfg: &Config, report: &mut MigrationReport, source: &'static str, band: i32) {
    let (edge, global) = match cfg.bar.position {
        crate::bar::BarPosition::Top => ("top", cfg.general.global_work_area_offset.top),
        crate::bar::BarPosition::Bottom => ("bottom", cfg.general.global_work_area_offset.bottom),
    };
    let per_monitor = |m: &crate::MonitorSettings| match cfg.bar.position {
        crate::bar::BarPosition::Top => m.work_area_offset.top,
        crate::bar::BarPosition::Bottom => m.work_area_offset.bottom,
    };
    // The largest offset any monitor has at the bar's edge.
    let largest = cfg.monitors.iter().map(|m| global.saturating_add(per_monitor(m))).fold(global, i32::max);
    if largest >= band {
        report.approximated(
            source,
            format!(
                "the bar does not reserve space (reserve_space = false) and floats above the windows like the old \
                 bar, so the {edge} work area offsets were kept: they keep tiled windows clear of the bar"
            ),
        );
    } else {
        report.approximated(
            source,
            format!(
                "the bar does not reserve space (reserve_space = false): it floats above the {edge} {band} px of the \
                 windows, but the {edge} work area offset is only {largest} px, so the bar covers the {edge} of tiled \
                 windows (as the old bar did). Set general.global_work_area_offset.{edge} = {band} or \
                 [bar] reserve_space = true"
            ),
        );
    }
}

/// Locations of komorebi files found on this machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoveredFiles {
    /// `komorebi.json`.
    pub komorebi_json: Option<PathBuf>,
    /// `applications.json`.
    pub applications_json: Option<PathBuf>,
    /// `whkdrc`.
    pub whkdrc: Option<PathBuf>,
    /// `komorebi.ahk`.
    pub ahk: Option<PathBuf>,
    /// `komorebi.bar.json`.
    pub bar_json: Option<PathBuf>,
}

fn existing(p: PathBuf) -> Option<PathBuf> {
    p.is_file().then_some(p)
}

/// Looks for komorebi files in the standard locations (`KOMOREBI_CONFIG_HOME`,
/// `%USERPROFILE%`, `WHKD_CONFIG_HOME`, `%USERPROFILE%\.config`).
#[must_use]
pub fn discover() -> DiscoveredFiles {
    let home = home_dir();
    let komorebi_home = std::env::var_os("KOMOREBI_CONFIG_HOME").map(PathBuf::from).or_else(|| home.clone());
    let whkd_home =
        std::env::var_os("WHKD_CONFIG_HOME").map(PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".config")));
    let in_komorebi = |name: &str| komorebi_home.as_ref().and_then(|d| existing(d.join(name)));
    DiscoveredFiles {
        komorebi_json: in_komorebi("komorebi.json"),
        applications_json: in_komorebi("applications.json"),
        whkdrc: whkd_home.and_then(|d| existing(d.join("whkdrc"))),
        ahk: in_komorebi("komorebi.ahk"),
        bar_json: in_komorebi("komorebi.bar.json"),
    }
}

/// Looks for the companion files of an explicitly given `komorebi.json` in its directory.
#[must_use]
pub fn discover_near(komorebi_json: &Path) -> DiscoveredFiles {
    let dir = komorebi_json.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    DiscoveredFiles {
        komorebi_json: existing(komorebi_json.to_path_buf()),
        applications_json: existing(dir.join("applications.json")),
        whkdrc: existing(dir.join("whkdrc")),
        ahk: existing(dir.join("komorebi.ahk")),
        bar_json: existing(dir.join("komorebi.bar.json")),
    }
}

/// Resolves a path written in a komorebi file: expands `$Env:USERPROFILE`, `%USERPROFILE%`,
/// `$HOME` and `~`, and makes relative paths relative to `base` (the directory of the file).
#[must_use]
pub fn resolve_path(raw: &str, base: &Path) -> PathBuf {
    let expanded = expand_home(raw.trim());
    let path = PathBuf::from(&expanded);
    if path.is_absolute()
        || expanded.starts_with('\\')
        || expanded.get(1..3) == Some(":\\")
        || expanded.get(1..3) == Some(":/")
    {
        path
    } else {
        base.join(path)
    }
}

/// The files named by `app_specific_configuration_path` (a string or an array of strings),
/// resolved against the directory of `komorebi.json`.
#[must_use]
pub fn applications_paths(komorebi_json: &str, base: &Path) -> Vec<PathBuf> {
    let Ok(value) = serde_json::from_str::<Value>(komorebi_json) else { return Vec::new() };
    match value.get("app_specific_configuration_path") {
        Some(Value::String(s)) => vec![resolve_path(s, base)],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).map(|s| resolve_path(s, base)).collect(),
        _ => Vec::new(),
    }
}

/// Reads the custom layout files referenced by a `komorebi.json`, resolving relative paths
/// against `base` and expanding `$Env:USERPROFILE` / `%USERPROFILE%`.
#[must_use]
pub fn read_custom_layouts(komorebi_json: &str, base: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(value) = serde_json::from_str::<Value>(komorebi_json) else { return out };
    let mut paths = Vec::new();
    for m in value.get("monitors").and_then(|v| v.as_array()).into_iter().flatten() {
        for ws in m.get("workspaces").and_then(|v| v.as_array()).into_iter().flatten() {
            if let Some(p) = ws.get("custom_layout").and_then(|v| v.as_str()) {
                paths.push(p.to_owned());
            }
            if let Some(rules) = ws.get("custom_layout_rules").and_then(|v| v.as_object()) {
                paths.extend(rules.values().filter_map(|v| v.as_str()).map(str::to_owned));
            }
        }
    }
    for raw in paths {
        if let Ok(bytes) = std::fs::read(resolve_path(&raw, base))
            && let Ok(text) = crate::decode_text(&bytes)
        {
            out.insert(raw, text);
        }
    }
    out
}

fn expand_home(raw: &str) -> String {
    let home = home_dir().map(|h| h.display().to_string()).unwrap_or_default();
    let mut s = raw
        .replace("$Env:USERPROFILE", &home)
        .replace("$env:USERPROFILE", &home)
        .replace("%USERPROFILE%", &home)
        .replace("$HOME", &home);
    if let Some(rest) = s.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with(['/', '\\']))
    {
        s = format!("{home}{rest}");
    }
    s
}

#[cfg(test)]
mod tests;

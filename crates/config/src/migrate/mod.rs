//! Migration from komorebi.
//!
//! Converts `komorebi.json` (static configuration, including custom layout files),
//! `applications.json` (application specific configuration), `whkdrc` or `komorebi.ahk`
//! (hotkeys) and `komorebi.bar.json` into a Tessera [`Config`]. Every decision is recorded in a
//! [`MigrationReport`] so users can see exactly what was converted, approximated or skipped.

mod ahk;
mod applications;
mod bar;
mod komorebi;
mod rules;
mod whkd;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::Config;
use crate::paths::home_dir;

/// Contents of the komorebi files to migrate.
#[derive(Debug, Clone, Default)]
pub struct MigrationInput {
    pub komorebi_json: Option<String>,
    pub applications_json: Option<String>,
    pub whkdrc: Option<String>,
    pub ahk: Option<String>,
    pub bar_json: Option<String>,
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
    pub level: ReportLevel,
    pub source: &'static str,
    pub message: String,
}

/// What happened during a migration.
#[derive(Debug, Clone, Default)]
pub struct MigrationReport {
    pub entries: Vec<ReportEntry>,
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
        let mut out = String::from("# komorebi → Tessera migration report\n\n");
        let _ = writeln!(
            out,
            "- migrated: {}\n- approximated: {}\n- skipped: {}\n",
            self.count(ReportLevel::Migrated),
            self.count(ReportLevel::Approximated),
            self.count(ReportLevel::Skipped)
        );
        for (level, title) in [
            (ReportLevel::Skipped, "Skipped (needs manual attention)"),
            (ReportLevel::Approximated, "Approximated"),
            (ReportLevel::Migrated, "Migrated"),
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

/// Converts komorebi configuration into a Tessera configuration.
#[must_use]
pub fn migrate(input: &MigrationInput) -> (Config, MigrationReport) {
    let mut cfg = Config::default();
    let mut report = MigrationReport::default();
    if let Some(text) = &input.komorebi_json {
        komorebi::migrate(text, &input.custom_layouts, &mut cfg, &mut report);
    }
    if let Some(text) = &input.applications_json {
        applications::migrate(text, &mut cfg, &mut report);
    }
    match (&input.whkdrc, &input.ahk) {
        (Some(text), _) => whkd::migrate(text, &mut cfg, &mut report),
        (None, Some(text)) => ahk::migrate(text, &mut cfg, &mut report),
        (None, None) => {}
    }
    if input.whkdrc.is_some() && input.ahk.is_some() {
        report.skipped("komorebi.ahk", "both whkdrc and komorebi.ahk were given; only whkdrc was migrated");
    }
    if let Some(text) = &input.bar_json {
        bar::migrate(text, &mut cfg, &mut report);
    }
    (cfg, report)
}

/// Locations of komorebi files found on this machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoveredFiles {
    pub komorebi_json: Option<PathBuf>,
    pub applications_json: Option<PathBuf>,
    pub whkdrc: Option<PathBuf>,
    pub ahk: Option<PathBuf>,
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

/// Reads the custom layout files referenced by a `komorebi.json`, resolving relative paths
/// against `base` and expanding `$Env:USERPROFILE` / `%USERPROFILE%`.
#[must_use]
pub fn read_custom_layouts(komorebi_json: &str, base: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(value) = serde_json::from_str::<serde_json::Value>(komorebi_json) else { return out };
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
        let expanded = expand_home(&raw);
        let path = if Path::new(&expanded).is_absolute() { PathBuf::from(&expanded) } else { base.join(&expanded) };
        if let Ok(text) = std::fs::read_to_string(&path) {
            out.insert(raw, text);
        }
    }
    out
}

fn expand_home(raw: &str) -> String {
    let home = home_dir().map(|h| h.display().to_string()).unwrap_or_default();
    raw.replace("$Env:USERPROFILE", &home).replace("%USERPROFILE%", &home).replace("$env:USERPROFILE", &home)
}

#[cfg(test)]
mod tests;

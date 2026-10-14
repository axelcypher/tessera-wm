//! # tessera-config
//!
//! The `tessera.toml` configuration schema, loading with machine defaults and policies,
//! semantic validation, JSON schema generation, file watching and migration from komorebi.

pub mod bar;
pub mod fx;
pub mod hotkey;
mod load;
pub mod migrate;
pub mod paths;
mod validate;
#[cfg(feature = "watch")]
pub mod watch;

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tessera_core::layout::CustomLayout;
use tessera_core::rules::Rule;
use tessera_core::settings::{
    AnimationSettings, BorderSettings, GeneralSettings, LayoutSettings, MonitorSettings, ScratchpadSettings,
    StackbarSettings, TransparencySettings, WmSettings,
};

pub use bar::BarConfig;
pub use fx::{RgbConfig, WallpaperConfig};
pub use hotkey::{Actions, Hotkey, HotkeySettings};
pub use load::{ConfigError, LoadedConfig, Sources, load, load_from, merge_tables, parse_str};
pub use validate::{Diagnostic, Severity, validate};

/// The commented default configuration written by `tesserac init`.
pub const DEFAULT_CONFIG_TEMPLATE: &str = include_str!("../assets/tessera.toml");

/// Log verbosity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

/// The `[daemon]` section: process level behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct DaemonSettings {
    pub log_level: LogLevel,
    /// Number of daily log files to keep.
    pub log_retention_days: u32,
    /// Restore the window arrangement after a restart.
    pub restore_session: bool,
    /// Reload the configuration automatically when the file changes.
    pub watch_config: bool,
    /// Show an icon in the notification area.
    pub tray_icon: bool,
    /// Start and supervise `tessera-bar` (only if `[bar] enabled = true`).
    pub start_bar: bool,
    /// Start and supervise `tessera-fx` (only if wallpaper or RGB is enabled).
    pub start_fx: bool,
    /// Show desktop notifications for configuration errors.
    pub notify_errors: bool,
}

impl Default for DaemonSettings {
    fn default() -> Self {
        Self {
            log_level: LogLevel::Info,
            log_retention_days: 7,
            restore_session: true,
            watch_config: true,
            tray_icon: true,
            start_bar: true,
            start_fx: true,
            notify_errors: true,
        }
    }
}

/// The complete `tessera.toml`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub daemon: DaemonSettings,
    pub general: GeneralSettings,
    pub layout: LayoutSettings,
    /// Custom column layouts, referenced as `custom:<name>`.
    pub layouts: BTreeMap<String, CustomLayout>,
    pub border: BorderSettings,
    pub transparency: TransparencySettings,
    pub animation: AnimationSettings,
    pub stackbar: StackbarSettings,
    pub scratchpad: ScratchpadSettings,
    pub monitors: Vec<MonitorSettings>,
    pub rules: Vec<Rule>,
    pub hotkeys: HotkeySettings,
    pub bar: BarConfig,
    pub wallpaper: WallpaperConfig,
    pub rgb: RgbConfig,
}

impl Config {
    /// The settings consumed by the window manager state machine.
    #[must_use]
    pub fn wm_settings(&self) -> WmSettings {
        WmSettings {
            general: self.general.clone(),
            layout: self.layout.clone(),
            layouts: self.layouts.clone(),
            border: self.border.clone(),
            transparency: self.transparency.clone(),
            animation: self.animation.clone(),
            stackbar: self.stackbar.clone(),
            monitors: self.monitors.clone(),
            rules: self.rules.clone(),
            scratchpad: self.scratchpad.clone(),
        }
    }

    /// JSON schema of the configuration file (for editor completion via taplo / Even Better TOML).
    #[must_use]
    pub fn json_schema() -> String {
        let schema = schemars::schema_for!(Config);
        serde_json::to_string_pretty(&schema).unwrap_or_default()
    }

    /// Serializes the configuration to TOML, omitting every value that equals the default
    /// (also inside arrays of tables such as `[[monitors]]` and `[[rules]]`).
    pub fn to_minimal_toml(&self) -> Result<String, toml::ser::Error> {
        let full = toml::Table::try_from(self)?;
        let defaults = toml::Table::try_from(Self::default())?;
        let elements = element_defaults()?;
        let minimal = strip_defaults(full, &defaults, "", &elements);
        toml::to_string_pretty(&minimal)
    }

    /// Serializes the complete configuration to TOML.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}

/// Defaults of the elements of arrays of tables, keyed by their dotted path.
fn element_defaults() -> Result<Vec<(&'static str, toml::Table)>, toml::ser::Error> {
    use tessera_core::settings::{MonitorSettings, WorkspaceSettings};
    Ok(vec![
        ("monitors", toml::Table::try_from(MonitorSettings::default())?),
        ("monitors.workspaces", toml::Table::try_from(WorkspaceSettings::default())?),
        ("rules", toml::Table::try_from(Rule::default())?),
    ])
}

/// Removes every key whose value equals the corresponding default.
fn strip_defaults(
    mut table: toml::Table,
    defaults: &toml::Table,
    path: &str,
    elements: &[(&'static str, toml::Table)],
) -> toml::Table {
    let keys: Vec<String> = table.keys().cloned().collect();
    for key in keys {
        let child_path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
        // Arrays of tables: strip every element against the element default.
        if let (Some(toml::Value::Array(items)), Some((_, element_default))) =
            (table.get_mut(&key), elements.iter().find(|(p, _)| *p == child_path))
        {
            for item in items.iter_mut() {
                if let toml::Value::Table(t) = item {
                    *t = strip_defaults(std::mem::take(t), element_default, &child_path, elements);
                }
            }
        }
        let Some(default) = defaults.get(&key) else { continue };
        let remove = match (table.get_mut(&key), default) {
            (Some(toml::Value::Table(t)), toml::Value::Table(d)) => {
                let stripped = strip_defaults(std::mem::take(t), d, &child_path, elements);
                let empty = stripped.is_empty();
                *t = stripped;
                empty
            }
            (Some(v), d) => v == d,
            (None, _) => false,
        };
        if remove {
            table.remove(&key);
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_template_is_valid() {
        let cfg = parse_str(DEFAULT_CONFIG_TEMPLATE, "template").unwrap();
        let diags = validate(&cfg);
        assert!(diags.iter().all(|d| d.severity != Severity::Error), "{diags:#?}");
        assert!(!cfg.hotkeys.bindings.is_empty());
    }

    #[test]
    fn minimal_toml_roundtrip() {
        let mut cfg = Config::default();
        cfg.general.resize_delta = 77;
        cfg.bar.height = 40;
        let text = cfg.to_minimal_toml().unwrap();
        assert!(text.contains("resize_delta = 77"), "{text}");
        assert!(!text.contains("focus_follows_mouse"), "defaults are omitted: {text}");
        let back = parse_str(&text, "test").unwrap();
        assert_eq!(back, cfg);
        assert_eq!(Config::default().to_minimal_toml().unwrap().trim(), "");
    }

    #[test]
    fn full_toml_roundtrip() {
        let cfg = parse_str(DEFAULT_CONFIG_TEMPLATE, "template").unwrap();
        let text = cfg.to_toml().unwrap();
        assert_eq!(parse_str(&text, "roundtrip").unwrap(), cfg);
    }

    #[test]
    fn schema_is_generated() {
        let schema = Config::json_schema();
        assert!(schema.contains("\"hotkeys\""));
        assert!(schema.contains("\"Layout\""));
    }

    #[test]
    fn committed_schema_is_up_to_date() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/tessera.schema.json");
        if std::env::var_os("TESSERA_BLESS").is_some() {
            std::fs::write(&path, Config::json_schema() + "\n").unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(
            committed.trim(),
            Config::json_schema().trim(),
            "schema/tessera.schema.json is outdated: run `TESSERA_BLESS=1 cargo test -p tessera-config`"
        );
    }
}

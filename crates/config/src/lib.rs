//! # tessera-config
//!
//! The `tessera.toml` configuration schema, loading with machine defaults and policies,
//! semantic validation, JSON schema generation, file watching and migration from komorebi.
//!
//! * [`load`] reads the standard files (machine defaults, user file, machine policy), merges them
//!   and validates the result. See the [`load`](crate::load()) function and
//!   `docs/configuration.md` for the layering rules. [`load_with_fallback`] never fails: it
//!   leaves out what cannot be applied and keeps the machine policy enforceable (fail closed).
//! * [`policy::locked_setting_for`] tells the daemon which runtime commands would change a
//!   setting that the machine policy locks.
//! * [`migrate`] converts a komorebi configuration.
//! * [`credentials`] holds the standard entries of the status tiles' credentials and the app
//!   list for Castellan (the rule shared by the Latinum applications); [`secret`] the references
//!   to secrets.

#![warn(missing_docs)]

pub mod bar;
pub mod community;
pub mod credentials;
pub mod desktop_icons;
pub mod desktop_space;
pub mod fx;
pub mod hotkey;
mod load;
pub mod media;
pub mod migrate;
pub mod openrgb;
pub mod parallax;
pub mod paths;
pub mod policy;
pub mod rgb_layout;
pub mod secret;
pub mod trace;
pub mod trust;
pub mod update;
mod validate;
#[cfg(feature = "watch")]
pub mod watch;
pub mod widget;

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
pub use community::CommunityRulesConfig;
pub use desktop_icons::DesktopIconsConfig;
pub use fx::{RgbConfig, WallpaperConfig};
pub use hotkey::{Actions, Hotkey, HotkeySettings};
pub use load::{
    ConfigError, LoadOptions, LoadedConfig, Sources, decode_text, load, load_from, load_from_str, load_from_with,
    load_from_with_fallback, load_with_fallback, merge_tables, parse_str,
};
pub use policy::locked_setting_for;
pub use update::UpdateConfig;
pub use validate::{Diagnostic, Severity, validate, validate_with};

/// The commented default configuration written by `tesserac init`.
pub const DEFAULT_CONFIG_TEMPLATE: &str = include_str!("../assets/tessera.toml");

/// Log verbosity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LogLevel {
    /// Only errors.
    Error,
    /// Errors and warnings.
    Warn,
    /// Errors, warnings and informational messages (default).
    #[default]
    Info,
    /// Everything above plus debugging details.
    Debug,
    /// Everything, including very verbose tracing.
    Trace,
}

impl LogLevel {
    /// The level as a `tracing` filter directive (`"info"`, ...).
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
    /// Log verbosity (the `TESSERA_LOG` environment variable overrides it).
    pub log_level: LogLevel,
    /// Number of daily log files to keep.
    #[schemars(range(min = 1, max = 365))]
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
    /// `[daemon]`: process level behaviour (logging, companions, hot reload).
    pub daemon: DaemonSettings,
    /// `[general]`: focus, hiding and window placement behaviour.
    pub general: GeneralSettings,
    /// `[layout]`: default layout, gaps and layout cycling.
    pub layout: LayoutSettings,
    /// Custom layouts of columns or rows, referenced as `custom:<name>`.
    pub layouts: BTreeMap<String, CustomLayout>,
    /// `[border]`: focus borders.
    pub border: BorderSettings,
    /// `[transparency]`: transparency of unfocused windows.
    pub transparency: TransparencySettings,
    /// `[animation]`: window movement animations.
    pub animation: AnimationSettings,
    /// `[stackbar]`: tab bars of stacked containers.
    pub stackbar: StackbarSettings,
    /// `[scratchpad]`: the scratchpad window.
    pub scratchpad: ScratchpadSettings,
    /// `[[monitors]]`: per-monitor workspaces and offsets.
    pub monitors: Vec<MonitorSettings>,
    /// `[[rules]]`: window rules.
    pub rules: Vec<Rule>,
    /// `[community_rules]`: komorebi's community application rules, downloaded regularly and
    /// applied below `[[rules]]`.
    pub community_rules: CommunityRulesConfig,
    /// `[hotkeys]`: built-in hotkeys and binding modes.
    pub hotkeys: HotkeySettings,
    /// `[bar]`: the built-in status bar.
    pub bar: BarConfig,
    /// `[wallpaper]`: animated wallpapers.
    pub wallpaper: WallpaperConfig,
    /// `[desktop_icons]`: opacity, hiding and auto-hiding of the desktop icons.
    pub desktop_icons: DesktopIconsConfig,
    /// `[rgb]`: RGB device control.
    pub rgb: RgbConfig,
    /// `[update]`: automatic checks for a new version of Tessera.
    pub update: UpdateConfig,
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
    ///
    /// # Errors
    ///
    /// Fails only if a value cannot be represented in TOML.
    pub fn to_minimal_toml(&self) -> Result<String, toml::ser::Error> {
        let full = toml::Table::try_from(self)?;
        let defaults = toml::Table::try_from(Self::default())?;
        let elements = element_defaults()?;
        let minimal = strip_defaults(full, &defaults, "", &elements);
        toml::to_string_pretty(&minimal)
    }

    /// Serializes the complete configuration to TOML.
    ///
    /// # Errors
    ///
    /// Fails only if a value cannot be represented in TOML.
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
        ("bar.overrides", toml::Table::try_from(crate::bar::BarOverride::default())?),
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
        // Line endings depend on the git configuration of the checkout.
        let committed = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(
            committed.trim(),
            Config::json_schema().trim(),
            "schema/tessera.schema.json is outdated: run `TESSERA_BLESS=1 cargo test -p tessera-config`"
        );
    }
}

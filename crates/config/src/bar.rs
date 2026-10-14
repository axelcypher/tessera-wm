//! The `[bar]` section: the built-in status bar (yasb-like).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tessera_core::{Color, Sides};

use crate::hotkey::Actions;

/// Edge of the monitor the bar is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BarPosition {
    #[default]
    Top,
    Bottom,
}

/// Which monitors show a bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum BarMonitors {
    /// `"all"` or `"primary"`.
    Keyword(BarMonitorKeyword),
    /// Monitor indices.
    List(Vec<usize>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BarMonitorKeyword {
    All,
    Primary,
}

impl Default for BarMonitors {
    fn default() -> Self {
        Self::Keyword(BarMonitorKeyword::All)
    }
}

impl BarMonitors {
    /// Whether the monitor with the given index (and primary flag) gets a bar.
    #[must_use]
    pub fn includes(&self, index: usize, primary: bool) -> bool {
        match self {
            Self::Keyword(BarMonitorKeyword::All) => true,
            Self::Keyword(BarMonitorKeyword::Primary) => primary,
            Self::List(v) => v.contains(&index),
        }
    }
}

/// System backdrop material behind the bar (Windows 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Backdrop {
    #[default]
    None,
    Acrylic,
    Mica,
}

/// Built-in widget types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetKind {
    /// Workspace buttons of the monitor (click to focus, scroll to cycle).
    Workspaces,
    /// Layout of the focused workspace (click to cycle).
    Layout,
    /// Title of the focused window.
    Title,
    /// Time/date (`format` uses strftime syntax).
    Clock,
    Cpu,
    Memory,
    Disk,
    Network,
    Battery,
    Volume,
    Media,
    KeyboardLayout,
    Uptime,
    /// Output of a periodically executed command.
    Custom,
    /// Static text.
    Text,
    Separator,
    /// Lock / sleep / restart / shut down menu.
    Power,
}

impl WidgetKind {
    pub const ALL: [Self; 17] = [
        Self::Workspaces,
        Self::Layout,
        Self::Title,
        Self::Clock,
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Battery,
        Self::Volume,
        Self::Media,
        Self::KeyboardLayout,
        Self::Uptime,
        Self::Custom,
        Self::Text,
        Self::Separator,
        Self::Power,
    ];

    /// The kebab-case name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Workspaces => "workspaces",
            Self::Layout => "layout",
            Self::Title => "title",
            Self::Clock => "clock",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Battery => "battery",
            Self::Volume => "volume",
            Self::Media => "media",
            Self::KeyboardLayout => "keyboard-layout",
            Self::Uptime => "uptime",
            Self::Custom => "custom",
            Self::Text => "text",
            Self::Separator => "separator",
            Self::Power => "power",
        }
    }

    /// Looks up a kind by name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Default refresh interval in milliseconds (`None` = event driven).
    #[must_use]
    pub const fn default_interval_ms(self) -> Option<u64> {
        match self {
            Self::Clock => Some(1_000),
            Self::Cpu | Self::Memory | Self::Network => Some(2_000),
            Self::Battery | Self::Disk | Self::Uptime => Some(30_000),
            Self::Volume | Self::Media | Self::KeyboardLayout => Some(1_000),
            Self::Custom => Some(10_000),
            Self::Workspaces | Self::Layout | Self::Title | Self::Text | Self::Separator | Self::Power => None,
        }
    }
}

/// Configuration of one widget instance (`[bar.widgets.<name>]`).
///
/// A widget whose name is a built-in kind (e.g. `clock`) does not need a `type`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetConfig {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<WidgetKind>,
    /// Format string. Placeholders depend on the widget (see docs/bar.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Alternative format shown while the widget is toggled with a click.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u64>,
    /// Icon glyph (e.g. from Segoe Fluent Icons or a Nerd Font).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Text of `text` widgets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Command line of `custom` widgets (its first output line is shown).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Truncate the text after this many characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_click: Option<Actions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_right_click: Option<Actions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_middle_click: Option<Actions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_scroll_up: Option<Actions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_scroll_down: Option<Actions>,
    /// Warning threshold (percent) for cpu/memory/disk/battery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<f32>,
    /// Critical threshold (percent) for cpu/memory/disk/battery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub critical: Option<f32>,
    /// Workspaces widget: hide empty, unfocused workspaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_empty: Option<bool>,
    /// Disk widget: drive or mount path (default `C:\`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Network widget: interface name (default: all interfaces).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
}

impl WidgetConfig {
    /// The effective kind for a widget referenced as `name`.
    #[must_use]
    pub fn resolve_kind(&self, name: &str) -> Option<WidgetKind> {
        self.kind.or_else(|| WidgetKind::from_name(name))
    }
}

/// The `[bar]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BarConfig {
    pub enabled: bool,
    pub position: BarPosition,
    /// Height in logical pixels.
    pub height: u32,
    pub monitors: BarMonitors,
    /// Space around the bar (a non-zero margin gives a floating look).
    pub margin: Sides,
    /// Horizontal padding inside the bar.
    pub padding: f32,
    pub corner_radius: f32,
    pub border_width: f32,
    pub border_color: Color,
    pub background: Color,
    pub foreground: Color,
    /// Highlight colour (focused workspace, active elements).
    pub accent: Color,
    /// Colour of de-emphasized content (empty workspaces).
    pub muted: Color,
    pub warning_color: Color,
    pub critical_color: Color,
    pub backdrop: Backdrop,
    pub font_family: String,
    pub font_size: f32,
    /// Font used for icon glyphs.
    pub icon_font_family: String,
    /// Reserve screen space so that windows do not overlap the bar.
    pub reserve_space: bool,
    /// Hide the bar while a fullscreen application runs on its monitor.
    pub hide_on_fullscreen: bool,
    pub widget_spacing: f32,
    /// Horizontal padding of each widget.
    pub widget_padding: f32,
    /// Background of widget "pills" (none = transparent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widget_background: Option<Color>,
    pub widget_corner_radius: f32,
    pub left: Vec<String>,
    pub center: Vec<String>,
    pub right: Vec<String>,
    pub widgets: BTreeMap<String, WidgetConfig>,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: BarPosition::Top,
            height: 32,
            monitors: BarMonitors::default(),
            margin: Sides::default(),
            padding: 8.0,
            corner_radius: 0.0,
            border_width: 0.0,
            border_color: Color::rgb(0x45, 0x47, 0x5a),
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0xee),
            foreground: Color::rgb(0xcd, 0xd6, 0xf4),
            accent: Color::rgb(0x89, 0xb4, 0xfa),
            muted: Color::rgb(0x6c, 0x70, 0x86),
            warning_color: Color::rgb(0xf9, 0xe2, 0xaf),
            critical_color: Color::rgb(0xf3, 0x8b, 0xa8),
            backdrop: Backdrop::None,
            font_family: "Segoe UI Variable Text".into(),
            font_size: 13.0,
            icon_font_family: "Segoe Fluent Icons".into(),
            reserve_space: true,
            hide_on_fullscreen: true,
            widget_spacing: 6.0,
            widget_padding: 8.0,
            widget_background: None,
            widget_corner_radius: 6.0,
            left: vec!["workspaces".into(), "layout".into(), "title".into()],
            center: vec!["clock".into()],
            right: vec![
                "media".into(),
                "cpu".into(),
                "memory".into(),
                "network".into(),
                "volume".into(),
                "battery".into(),
                "power".into(),
            ],
            widgets: BTreeMap::new(),
        }
    }
}

impl BarConfig {
    /// All widget names referenced by the three sections.
    pub fn referenced_widgets(&self) -> impl Iterator<Item = &str> {
        self.left.iter().chain(&self.center).chain(&self.right).map(String::as_str)
    }

    /// Effective configuration of a referenced widget (default config for built-in names).
    #[must_use]
    pub fn widget(&self, name: &str) -> Option<(WidgetKind, WidgetConfig)> {
        match self.widgets.get(name) {
            Some(cfg) => cfg.resolve_kind(name).map(|k| (k, cfg.clone())),
            None => WidgetKind::from_name(name).map(|k| (k, WidgetConfig::default())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_resolution() {
        let mut bar = BarConfig::default();
        bar.widgets.insert(
            "git".into(),
            WidgetConfig { kind: Some(WidgetKind::Custom), command: Some("git status".into()), ..Default::default() },
        );
        bar.widgets.insert("clock".into(), WidgetConfig { format: Some("%H:%M".into()), ..Default::default() });
        assert_eq!(bar.widget("git").unwrap().0, WidgetKind::Custom);
        assert_eq!(bar.widget("clock").unwrap().1.format.as_deref(), Some("%H:%M"));
        assert_eq!(bar.widget("cpu").unwrap().0, WidgetKind::Cpu);
        assert!(bar.widget("unknown").is_none());
        assert!(WidgetKind::ALL.iter().all(|k| WidgetKind::from_name(k.name()) == Some(*k)));
    }

    #[test]
    fn monitor_selection() {
        assert!(BarMonitors::default().includes(3, false));
        assert!(BarMonitors::Keyword(BarMonitorKeyword::Primary).includes(0, true));
        assert!(!BarMonitors::Keyword(BarMonitorKeyword::Primary).includes(1, false));
        assert!(BarMonitors::List(vec![1]).includes(1, false));
    }
}

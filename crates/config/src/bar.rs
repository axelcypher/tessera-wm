//! The `[bar]` section: the built-in status bar (yasb-like).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tessera_core::{Color, Sides};

use tessera_core::Command;

/// Edge of the monitor the bar is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BarPosition {
    /// At the top edge.
    #[default]
    Top,
    /// At the bottom edge.
    Bottom,
}

/// A monitor in a [`BarMonitors`] list: its index, `"primary"`, or a name.
///
/// A name matches a monitor whose `[[monitors]]` entry has that `name`, whose model name (as
/// shown by `tesserac monitor-information`, e.g. `"DELL U2720Q"`) contains it, or whose device
/// id equals it; case is ignored. `"primary"` (any case) is the primary monitor, so a list can
/// combine it with names, e.g. `["primary", "DELL U2720Q"]`.
///
/// (De)serialized by hand: an index is an integer, `"primary"` and names are strings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BarMonitor {
    /// Monitor index (as in `tesserac state`).
    Index(usize),
    /// The primary monitor (`"primary"`).
    Primary,
    /// Monitor name.
    Name(String),
}

impl Serialize for BarMonitor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Index(i) => serializer.serialize_u64(*i as u64),
            Self::Primary => serializer.serialize_str("primary"),
            Self::Name(name) => serializer.serialize_str(name),
        }
    }
}

impl JsonSchema for BarMonitor {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BarMonitor".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "A monitor: its index, \"primary\" or a name (matches the [[monitors]] name, a part of the model name or the device id; case is ignored)",
            "anyOf": [
                { "description": "Monitor index (as in `tesserac state`).", "type": "integer", "format": "uint", "minimum": 0 },
                { "description": "The primary monitor.", "const": "primary" },
                { "description": "Monitor name.", "type": "string", "minLength": 1 }
            ]
        })
    }
}

impl<'de> Deserialize<'de> for BarMonitor {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = BarMonitor;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a monitor index (0, 1, ...), \"primary\" or a monitor name")
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<BarMonitor, E> {
                usize::try_from(v)
                    .map(BarMonitor::Index)
                    .map_err(|_| E::custom(format!("monitor index {v} is too large")))
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<BarMonitor, E> {
                u64::try_from(v)
                    .map_err(|_| E::custom(format!("invalid monitor index {v} (indices start at 0)")))
                    .and_then(|v| self.visit_u64(v))
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<BarMonitor, E> {
                if v.trim().is_empty() {
                    return Err(E::custom("a monitor name must not be empty"));
                }
                if v.trim().eq_ignore_ascii_case("primary") {
                    return Ok(BarMonitor::Primary);
                }
                Ok(BarMonitor::Name(v.to_owned()))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// What a bar knows about a monitor when it matches [`BarMonitors`].
#[derive(Debug, Clone, Copy, Default)]
pub struct MonitorFacts<'a> {
    /// The window manager's monitor index.
    pub index: usize,
    /// The primary monitor.
    pub primary: bool,
    /// The model name, e.g. `"DELL U2720Q"`.
    pub model: &'a str,
    /// The name given in a `[[monitors]]` entry.
    pub alias: Option<&'a str>,
    /// The device id.
    pub id: &'a str,
}

impl BarMonitor {
    /// Whether this entry selects the monitor.
    #[must_use]
    pub fn matches(&self, m: &MonitorFacts<'_>) -> bool {
        match self {
            Self::Index(i) => *i == m.index,
            Self::Primary => m.primary,
            Self::Name(name) => {
                let name = name.trim().to_lowercase();
                !name.is_empty()
                    && (m.alias.is_some_and(|a| a.to_lowercase() == name)
                        || m.model.to_lowercase().contains(&name)
                        || m.id.to_lowercase() == name)
            }
        }
    }
}

/// Which monitors show a bar (or which monitors a `[[bar.overrides]]` entry applies to).
///
/// Deserialization is implemented by hand so that a typo gets a precise message instead of
/// "data did not match any variant of untagged enum".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum BarMonitors {
    /// `"all"` or `"primary"`.
    Keyword(BarMonitorKeyword),
    /// Monitor indices, names and `"primary"`.
    List(Vec<BarMonitor>),
}

impl<'de> Deserialize<'de> for BarMonitors {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = BarMonitors;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("\"all\", \"primary\" or a list of monitor indices and names")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<BarMonitors, E> {
                match v {
                    "all" => Ok(BarMonitors::Keyword(BarMonitorKeyword::All)),
                    "primary" => Ok(BarMonitors::Keyword(BarMonitorKeyword::Primary)),
                    other => Err(E::custom(format!(
                        "unknown monitor selection \"{other}\" (expected \"all\", \"primary\" or a list of monitor indices and names such as [0, \"DELL U2720Q\"])"
                    ))),
                }
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<BarMonitors, A::Error> {
                let mut list = Vec::new();
                while let Some(m) = seq.next_element::<BarMonitor>()? {
                    list.push(m);
                }
                Ok(BarMonitors::List(list))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// Keyword values of [`BarMonitors`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BarMonitorKeyword {
    /// Every monitor.
    All,
    /// Only the primary monitor.
    Primary,
}

impl Default for BarMonitors {
    fn default() -> Self {
        Self::Keyword(BarMonitorKeyword::All)
    }
}

impl BarMonitors {
    /// A list of monitor indices.
    #[must_use]
    pub fn indices(indices: impl IntoIterator<Item = usize>) -> Self {
        Self::List(indices.into_iter().map(BarMonitor::Index).collect())
    }

    /// The entries of the selection as a list (`"primary"` becomes `["primary"]`); `None` for
    /// `"all"`.
    #[must_use]
    pub fn entries(&self) -> Option<Vec<BarMonitor>> {
        match self {
            Self::Keyword(BarMonitorKeyword::All) => None,
            Self::Keyword(BarMonitorKeyword::Primary) => Some(vec![BarMonitor::Primary]),
            Self::List(list) => Some(list.clone()),
        }
    }

    /// The monitors selected by `self` or by `other` (`"all"` if either selects every monitor;
    /// duplicate entries are dropped, the order of first appearance is kept).
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        if self == other {
            return self.clone();
        }
        let (Some(mut list), Some(more)) = (self.entries(), other.entries()) else { return Self::default() };
        for m in more {
            if !list.contains(&m) {
                list.push(m);
            }
        }
        Self::List(list)
    }

    /// Whether the monitor with the given index (and primary flag) is selected; names in the
    /// list never match (see [`BarMonitors::matches`]).
    #[must_use]
    pub fn includes(&self, index: usize, primary: bool) -> bool {
        self.matches(&MonitorFacts { index, primary, ..MonitorFacts::default() })
    }

    /// Whether the monitor is selected.
    #[must_use]
    pub fn matches(&self, m: &MonitorFacts<'_>) -> bool {
        match self {
            Self::Keyword(BarMonitorKeyword::All) => true,
            Self::Keyword(BarMonitorKeyword::Primary) => m.primary,
            Self::List(v) => v.iter().any(|e| e.matches(m)),
        }
    }
}

/// Settings of the bars on some monitors (`[[bar.overrides]]`). Every option that is given
/// replaces the `[bar]` option on the monitors selected by `monitors`; when several entries
/// select a monitor, later entries win.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BarOverride {
    /// The monitors these settings apply to (default: every monitor).
    pub monitors: BarMonitors,
    /// Monitor edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<BarPosition>,
    /// Height in logical pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 16, max = 200))]
    pub height: Option<u32>,
    /// Space around the bar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin: Option<Sides>,
    /// Horizontal padding inside the bar.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 200.0))]
    pub padding: Option<f32>,
    /// Widgets on the left side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Vec<String>>,
    /// Widgets in the centre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<Vec<String>>,
    /// Widgets on the right side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Vec<String>>,
}

impl BarOverride {
    /// Applies the given options to `bar`.
    pub fn apply(&self, bar: &mut BarConfig) {
        if let Some(v) = self.position {
            bar.position = v;
        }
        if let Some(v) = self.height {
            bar.height = v;
        }
        if let Some(v) = self.margin {
            bar.margin = v;
        }
        if let Some(v) = self.padding {
            bar.padding = v;
        }
        for (src, dst) in [(&self.left, &mut bar.left), (&self.center, &mut bar.center), (&self.right, &mut bar.right)]
        {
            if let Some(v) = src {
                dst.clone_from(v);
            }
        }
    }
}

/// Material behind the bar's (translucent) background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Backdrop {
    /// An opaque or alpha blended background colour only.
    #[default]
    None,
    /// Blur of what is behind the bar (Windows 10 and 11).
    Blur,
    /// Blurred acrylic material with noise (Windows 10 1803 and newer).
    Acrylic,
    /// Mica material (Windows 11 22H2 and newer). Windows shows mica's inactive appearance for
    /// windows that are never activated, such as the bar: see docs/bar.md.
    Mica,
}

/// A font weight: 1–1000 (400 normal, 700 bold) or a name (`thin`, `extra-light`, `light`,
/// `normal`/`regular`, `medium`, `semi-bold`, `bold`, `extra-bold`, `black`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct FontWeight(pub u16);

impl FontWeight {
    /// Normal (regular) text.
    pub const NORMAL: Self = Self(400);
    /// Bold text.
    pub const BOLD: Self = Self(700);

    /// The weight of a CSS-like name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(Self(match name.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
            "thin" | "hairline" => 100,
            "extra-light" | "ultra-light" => 200,
            "light" => 300,
            "normal" | "regular" => 400,
            "medium" => 500,
            "semi-bold" | "demi-bold" => 600,
            "bold" => 700,
            "extra-bold" | "ultra-bold" => 800,
            "black" | "heavy" => 900,
            _ => return None,
        }))
    }
}

impl<'de> Deserialize<'de> for FontWeight {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = FontWeight;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a font weight from 1 to 1000 or a name such as \"bold\"")
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<FontWeight, E> {
                u16::try_from(v)
                    .ok()
                    .filter(|w| (1..=1000).contains(w))
                    .map(FontWeight)
                    .ok_or_else(|| E::custom(format!("font weight {v} is out of range (1 to 1000)")))
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<FontWeight, E> {
                self.visit_i64(i64::try_from(v).unwrap_or(i64::MAX))
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<FontWeight, E> {
                FontWeight::from_name(v).ok_or_else(|| {
                    E::custom(format!(
                        "unknown font weight \"{v}\" (expected 1 to 1000 or thin, extra-light, light, normal, medium, semi-bold, bold, extra-bold, black)"
                    ))
                })
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl JsonSchema for FontWeight {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "FontWeight".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Font weight: 1 to 1000 (400 normal, 700 bold) or a name",
            "anyOf": [
                { "type": "integer", "minimum": 1, "maximum": 1000 },
                { "enum": ["thin", "extra-light", "light", "normal", "regular", "medium", "semi-bold", "bold", "extra-bold", "black"] }
            ]
        })
    }
}

/// A built-in action of the bar, usable in the `on_*` options of a widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarAction {
    /// Switch between `format` and `alt_format`.
    ToggleAlt,
    /// Open (or close) the widget's popup: the calendar of a clock, the slider of volume,
    /// microphone and brightness, the menu of the power widget.
    Popup,
    /// Mute or unmute (volume, microphone).
    ToggleMute,
    /// Raise the level (volume, microphone, brightness) by one step.
    Increase,
    /// Lower the level by one step.
    Decrease,
    /// Play or pause the media session.
    PlayPause,
    /// Next track.
    NextTrack,
    /// Previous track.
    PreviousTrack,
    /// Sample the widget's source now (custom commands, weather).
    Refresh,
}

impl BarAction {
    /// All actions.
    pub const ALL: [Self; 9] = [
        Self::ToggleAlt,
        Self::Popup,
        Self::ToggleMute,
        Self::Increase,
        Self::Decrease,
        Self::PlayPause,
        Self::NextTrack,
        Self::PreviousTrack,
        Self::Refresh,
    ];

    /// The name used in the configuration.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ToggleAlt => "toggle-alt",
            Self::Popup => "popup",
            Self::ToggleMute => "toggle-mute",
            Self::Increase => "increase",
            Self::Decrease => "decrease",
            Self::PlayPause => "play-pause",
            Self::NextTrack => "next-track",
            Self::PreviousTrack => "previous-track",
            Self::Refresh => "refresh",
        }
    }

    /// Looks up an action by name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name.trim())
    }

    /// What the action does, in a few words (the settings app shows it as a tooltip).
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::ToggleAlt => "Switch between format and alt_format",
            Self::Popup => "Open or close the widget's popup (calendar, slider or power menu)",
            Self::ToggleMute => "Mute or unmute",
            Self::Increase => "Raise the level by step",
            Self::Decrease => "Lower the level by step",
            Self::PlayPause => "Play or pause the media session",
            Self::NextTrack => "Skip to the next track",
            Self::PreviousTrack => "Go back to the previous track",
            Self::Refresh => "Sample the polled sources now (custom commands, weather)",
        }
    }

    /// Whether the action does something on a widget of `kind`: a popup only on the widgets
    /// that have one, muting on volume and microphone, the level on those and brightness. The
    /// alternative format, the media session and refreshing work from every widget.
    #[must_use]
    pub const fn applies_to(self, kind: WidgetKind) -> bool {
        match self {
            Self::Popup => matches!(
                kind,
                WidgetKind::Clock
                    | WidgetKind::Power
                    | WidgetKind::Volume
                    | WidgetKind::Microphone
                    | WidgetKind::Brightness
            ),
            Self::ToggleMute => matches!(kind, WidgetKind::Volume | WidgetKind::Microphone),
            Self::Increase | Self::Decrease => {
                matches!(kind, WidgetKind::Volume | WidgetKind::Microphone | WidgetKind::Brightness)
            }
            Self::ToggleAlt | Self::PlayPause | Self::NextTrack | Self::PreviousTrack | Self::Refresh => true,
        }
    }
}

/// One action of an `on_*` option: a built-in bar action or a Tessera command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WidgetAction {
    /// A built-in action ([`BarAction`]).
    Bar(BarAction),
    /// A window manager command (any `tesserac` command, including `exec`).
    Command(Command),
}

impl WidgetAction {
    /// Parses a built-in action name or a command.
    ///
    /// # Errors
    ///
    /// The command parser's message when the text is neither.
    pub fn parse(text: &str) -> Result<Self, String> {
        match BarAction::from_name(text) {
            Some(a) => Ok(Self::Bar(a)),
            None => Command::parse(text).map(Self::Command).map_err(|e| e.message),
        }
    }
}

impl std::fmt::Display for WidgetAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bar(a) => f.write_str(a.name()),
            Self::Command(c) => write!(f, "{c}"),
        }
    }
}

/// The value of an `on_*` option: one action or a list run in order.
///
/// (De)serialized by hand: strings are parsed as [`WidgetAction`]s so that the command parser's
/// error ("unknown command 'focuss' (did you mean 'focus'?)") reaches the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WidgetActions {
    /// A single action.
    One(WidgetAction),
    /// Several actions, run in order (an empty list does nothing).
    Many(Vec<WidgetAction>),
}

impl WidgetActions {
    /// The actions in order.
    #[must_use]
    pub fn actions(&self) -> &[WidgetAction] {
        match self {
            Self::One(a) => std::slice::from_ref(a),
            Self::Many(v) => v,
        }
    }
}

impl From<Command> for WidgetActions {
    fn from(c: Command) -> Self {
        Self::One(WidgetAction::Command(c))
    }
}

impl From<BarAction> for WidgetActions {
    fn from(a: BarAction) -> Self {
        Self::One(WidgetAction::Bar(a))
    }
}

impl Serialize for WidgetActions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::One(a) => serializer.serialize_str(&a.to_string()),
            Self::Many(v) => serializer.collect_seq(v.iter().map(ToString::to_string)),
        }
    }
}

impl<'de> Deserialize<'de> for WidgetActions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = WidgetActions;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an action such as \"popup\" or \"focus left\", or an array of actions")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<WidgetActions, E> {
                WidgetAction::parse(v).map(WidgetActions::One).map_err(E::custom)
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<WidgetActions, A::Error> {
                let mut actions = Vec::new();
                while let Some(text) = seq.next_element::<String>()? {
                    let action = WidgetAction::parse(&text).map_err(|e| {
                        serde::de::Error::custom(format!("action {} of the list: {e}", actions.len() + 1))
                    })?;
                    actions.push(action);
                }
                Ok(WidgetActions::Many(actions))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl JsonSchema for WidgetActions {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "WidgetActions".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let names: Vec<&str> = BarAction::ALL.iter().map(|a| a.name()).collect();
        let command = generator.subschema_for::<Command>();
        let one = schemars::json_schema!({
            "anyOf": [ { "enum": names }, command ]
        });
        schemars::json_schema!({
            "description": "A built-in bar action (toggle-alt, popup, toggle-mute, increase, decrease, play-pause, next-track, previous-track, refresh) or a Tessera command, or an array of them",
            "anyOf": [ one, { "type": "array", "items": one } ]
        })
    }
}

/// A built-in entry of the power menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PowerAction {
    /// Lock the workstation.
    Lock,
    /// Sleep (on Modern Standby devices: turn the display off, which lets Windows go to standby).
    Sleep,
    /// Hibernate.
    Hibernate,
    /// Sign out.
    SignOut,
    /// Restart (asks first by default).
    Restart,
    /// Shut down (asks first by default).
    ShutDown,
    /// Turn the display off.
    DisplayOff,
    /// A separator line.
    Separator,
}

impl PowerAction {
    /// All actions.
    pub const ALL: [Self; 8] = [
        Self::Lock,
        Self::Sleep,
        Self::Hibernate,
        Self::SignOut,
        Self::Restart,
        Self::ShutDown,
        Self::DisplayOff,
        Self::Separator,
    ];

    /// The name used in the configuration.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Sleep => "sleep",
            Self::Hibernate => "hibernate",
            Self::SignOut => "sign-out",
            Self::Restart => "restart",
            Self::ShutDown => "shut-down",
            Self::DisplayOff => "display-off",
            Self::Separator => "separator",
        }
    }
}

/// An entry of the power menu given as a table.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PowerMenuEntry {
    /// The text of the entry (default: the action's English name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A built-in action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<PowerAction>,
    /// Command(s) to run instead of a built-in action (any `tesserac` command, e.g. `exec`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<crate::hotkey::Actions>,
    /// Ask before running the entry (default: only restart and shut down ask).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirm: Option<bool>,
}

/// An entry of the power menu: a built-in action by name, or a table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum PowerMenuItem {
    /// A built-in action with its default label (`"lock"`, `"sleep"`, ...).
    Action(PowerAction),
    /// An entry with its own label, action or command.
    Entry(PowerMenuEntry),
}

impl<'de> Deserialize<'de> for PowerMenuItem {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = PowerMenuItem;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a power action such as \"lock\" or a table { label, action, command, confirm }")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<PowerMenuItem, E> {
                PowerAction::ALL.into_iter().find(|a| a.name() == v).map(PowerMenuItem::Action).ok_or_else(|| {
                    let names: Vec<&str> = PowerAction::ALL.iter().map(|a| a.name()).collect();
                    E::custom(format!("unknown power action \"{v}\" (expected one of: {})", names.join(", ")))
                })
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<PowerMenuItem, A::Error> {
                PowerMenuEntry::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(PowerMenuItem::Entry)
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// First day of the week in the calendar popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WeekStart {
    /// Monday (ISO 8601).
    #[default]
    Monday,
    /// Sunday.
    Sunday,
    /// Saturday.
    Saturday,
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
    /// CPU usage in percent.
    Cpu,
    /// Memory usage.
    Memory,
    /// Free or used disk space of a drive.
    Disk,
    /// Network throughput.
    Network,
    /// Battery level and charging state.
    Battery,
    /// Output volume (scroll to change, click to mute).
    Volume,
    /// The current media session (title, play/pause).
    Media,
    /// The active keyboard layout.
    KeyboardLayout,
    /// Time since the system started.
    Uptime,
    /// Output of a periodically executed command.
    Custom,
    /// Static text.
    Text,
    /// A vertical separator line.
    Separator,
    /// Lock / sleep / restart / shut down menu.
    Power,
    /// Input volume and mute state of the default recording device.
    Microphone,
    /// Wi-Fi network and signal quality.
    Wifi,
    /// Bluetooth radio state and connected devices.
    Bluetooth,
    /// Brightness of the built-in display.
    Brightness,
    /// GPU utilisation.
    Gpu,
    /// Current weather from Open-Meteo (opt-in, needs a location).
    Weather,
    /// A button that shows the hidden notification area icons.
    Tray,
    /// The open windows as program icons, grouped by executable (like the taskbar).
    Taskbar,
    /// The current line of the song's synchronized lyrics, built up word by word as it is sung
    /// (lyrics from local `.lrc` files or LRCLIB).
    Lyrics,
}

impl WidgetKind {
    /// All widget types, in documentation order.
    pub const ALL: [Self; 26] = [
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
        Self::Microphone,
        Self::Wifi,
        Self::Bluetooth,
        Self::Brightness,
        Self::Gpu,
        Self::Weather,
        Self::Tray,
        Self::Taskbar,
        Self::Lyrics,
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
            Self::Microphone => "microphone",
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
            Self::Brightness => "brightness",
            Self::Gpu => "gpu",
            Self::Weather => "weather",
            Self::Tray => "tray",
            Self::Taskbar => "taskbar",
            Self::Lyrics => "lyrics",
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
            Self::Volume | Self::Microphone | Self::Media | Self::KeyboardLayout => Some(1_000),
            Self::Custom | Self::Wifi | Self::Bluetooth => Some(10_000),
            Self::Brightness | Self::Gpu => Some(5_000),
            Self::Weather => Some(1_800_000),
            Self::Lyrics => Some(500),
            Self::Workspaces
            | Self::Layout
            | Self::Title
            | Self::Text
            | Self::Separator
            | Self::Power
            | Self::Tray
            | Self::Taskbar => None,
        }
    }

    /// Shortest accepted `interval_ms`.
    #[must_use]
    pub const fn min_interval_ms(self) -> u64 {
        match self {
            Self::Custom | Self::Wifi | Self::Bluetooth | Self::Brightness => 1_000,
            Self::Weather => 600_000,
            _ => 100,
        }
    }

    /// The keys of [`WIDGET_KIND_KEYS`] a widget of this kind reads, as written in the file. What
    /// `tessera-bar` takes from the widget's table (its widget model, its sources and its
    /// popups); the validation warns about the other ones, the settings app shows only these.
    ///
    /// * `interval_ms`: the polled widgets (not `clock`, which ticks with the time, nor `volume`
    ///   and `microphone`, which follow events).
    /// * `tooltip`: every widget except `workspaces` (its buttons have no tooltip).
    /// * `warning`, `critical`: `cpu`, `memory`, `disk`, `battery`, `gpu`.
    /// * `workspaces`: `hide_empty`, the three state formats, `icons`, `offline_label`;
    ///   `layout`: `icons`, `offline_label`; `title`: `offline_label`.
    /// * `clock`: `week_start`, `week_numbers` (the calendar); `power`: `menu`; `volume`,
    ///   `microphone`, `brightness`: `step`.
    /// * `disk`: `path`; `network`: `interface`; `custom`: `command`; `text`, `separator`:
    ///   `label`; `weather`: `location`, `latitude`, `longitude`, `units`.
    /// * `taskbar`: `scope`, `icon_size` (its tooltips list the window titles; it has no
    ///   `tooltip` option).
    /// * `lyrics`: `offset_ms`, `online`, `lyrics_dir`, `reveal`, `fallback`.
    #[must_use]
    pub const fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Workspaces => {
                &["hide_empty", "active_format", "populated_format", "empty_format", "icons", "offline_label"]
            }
            Self::Layout => &["tooltip", "icons", "offline_label"],
            Self::Title => &["tooltip", "offline_label"],
            Self::Clock => &["tooltip", "week_start", "week_numbers"],
            Self::Cpu | Self::Memory | Self::Battery | Self::Gpu => &["interval_ms", "tooltip", "warning", "critical"],
            Self::Disk => &["interval_ms", "tooltip", "warning", "critical", "path"],
            Self::Network => &["interval_ms", "tooltip", "interface"],
            Self::Volume | Self::Microphone => &["tooltip", "step"],
            Self::Brightness => &["interval_ms", "tooltip", "step"],
            Self::Media | Self::KeyboardLayout | Self::Uptime | Self::Wifi | Self::Bluetooth => {
                &["interval_ms", "tooltip"]
            }
            Self::Custom => &["interval_ms", "tooltip", "command"],
            Self::Text | Self::Separator => &["tooltip", "label"],
            Self::Power => &["tooltip", "menu"],
            Self::Tray => &["tooltip"],
            Self::Taskbar => &["scope", "icon_size"],
            Self::Weather => &["interval_ms", "tooltip", "location", "latitude", "longitude", "units"],
            Self::Lyrics => &["interval_ms", "tooltip", "offset_ms", "online", "lyrics_dir", "reveal", "fallback"],
        }
    }

    /// Whether a widget of this kind reads the key `key` of its table (every key that is not one
    /// of [`WIDGET_KIND_KEYS`] applies to every widget).
    #[must_use]
    pub fn uses(self, key: &str) -> bool {
        !WIDGET_KIND_KEYS.contains(&key) || self.fields().contains(&key)
    }
}

/// The keys of `[bar.widgets.<name>]` that only some widget kinds read (see
/// [`WidgetKind::fields`]); the other keys (`type`, `format`, `alt_format`, `icon`, `max_length`,
/// the colours, the font and the spacing, and the `on_*` actions) apply to every widget.
pub const WIDGET_KIND_KEYS: [&str; 29] = [
    "interval_ms",
    "tooltip",
    "label",
    "command",
    "warning",
    "critical",
    "hide_empty",
    "path",
    "interface",
    "active_format",
    "populated_format",
    "empty_format",
    "icons",
    "offline_label",
    "week_start",
    "week_numbers",
    "step",
    "menu",
    "latitude",
    "longitude",
    "location",
    "units",
    "scope",
    "icon_size",
    "offset_ms",
    "online",
    "lyrics_dir",
    "reveal",
    "fallback",
];

/// Configuration of one widget instance (`[bar.widgets.<name>]`).
///
/// A widget whose name is a built-in kind (e.g. `clock`) does not need a `type`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetConfig {
    /// Widget type; may be omitted when the widget name is a built-in type.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<WidgetKind>,
    /// Format string. Placeholders depend on the widget (see docs/bar.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Alternative format shown while the widget is toggled with a click.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_format: Option<String>,
    /// Refresh interval in milliseconds (default depends on the type).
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
    /// Text colour (default: `bar.foreground`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Color>,
    /// Background colour (default: `bar.widget_background`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    /// Tooltip text shown on hover.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Action(s) on a left click.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_click: Option<WidgetActions>,
    /// Action(s) on a right click.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_right_click: Option<WidgetActions>,
    /// Action(s) on a middle click.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_middle_click: Option<WidgetActions>,
    /// Action(s) when scrolling up over the widget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_scroll_up: Option<WidgetActions>,
    /// Action(s) when scrolling down over the widget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_scroll_down: Option<WidgetActions>,
    /// Warning threshold (percent) for cpu/memory/disk/battery.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub warning: Option<f32>,
    /// Critical threshold (percent) for cpu/memory/disk/battery.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100.0))]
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
    /// Workspaces widget: format of the focused workspace (default: `format`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_format: Option<String>,
    /// Workspaces widget: format of workspaces with windows (default: `format`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub populated_format: Option<String>,
    /// Workspaces widget: format of empty workspaces (default: `format`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty_format: Option<String>,
    /// Icons per state for `{icon}`: per layout name for `layout`, per workspace name for
    /// `workspaces`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<BTreeMap<String, String>>,
    /// Workspaces, layout and title widgets: text shown while the window manager is not running
    /// (`""` hides the widget).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offline_label: Option<String>,
    /// Text font of this widget (default: `bar.font_family`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// Text and icon size of this widget in device independent pixels (default: `bar.font_size`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 4.0, max = 72.0))]
    pub font_size: Option<f32>,
    /// Text weight of this widget (default: normal).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<FontWeight>,
    /// Horizontal padding inside the widget's cells (default: `bar.widget_padding`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub padding: Option<f32>,
    /// Extra space on both sides of the widget, outside its background.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub margin: Option<f32>,
    /// Corner radius of the widget's background (default: `bar.widget_corner_radius`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub corner_radius: Option<f32>,
    /// Width of a border around the widget's background (default: none).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 20.0))]
    pub border_width: Option<f32>,
    /// Colour of the widget's border (default: `bar.border_color`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<Color>,
    /// Background while the mouse is over the widget (default: `bar.widget_hover_background`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover_background: Option<Color>,
    /// Clock: first day of the week in the calendar popup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_start: Option<WeekStart>,
    /// Clock: show ISO week numbers in the calendar popup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_numbers: Option<bool>,
    /// Volume, microphone, brightness: percentage points per scroll step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
    /// Power widget: the entries of the menu (default: lock, sleep, sign out, restart, shut down).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu: Option<Vec<PowerMenuItem>>,
    /// Weather widget: latitude of the place in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -90.0, max = 90.0))]
    pub latitude: Option<f64>,
    /// Weather widget: longitude of the place in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -180.0, max = 180.0))]
    pub longitude: Option<f64>,
    /// Weather widget: a place name, looked up once (instead of latitude and longitude).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Weather widget: `metric` (°C, km/h) or `imperial` (°F, mph).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub units: Option<WeatherUnits>,
    /// Taskbar widget: which windows it shows (default `all`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<TaskbarScope>,
    /// Taskbar widget: size of the program icons in logical pixels (default 16).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 8, max = 64))]
    pub icon_size: Option<u32>,
    /// Lyrics widget: shifts the lyrics in time, in milliseconds (default 0). Positive values
    /// show every word later, negative values earlier (for players whose reported position is
    /// ahead of or behind what you hear).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -10000, max = 10000))]
    pub offset_ms: Option<i32>,
    /// Lyrics widget: look lyrics up on LRCLIB (lrclib.net) when no local file and no cached copy
    /// has them (default `true`). Sends the title, artist, album and length of the playing track
    /// to lrclib.net.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
    /// Lyrics widget: a folder with `.lrc` files named `Artist - Title.lrc` or `Title.lrc`; they
    /// win over the cache and LRCLIB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics_dir: Option<String>,
    /// Lyrics widget: `word` builds the line up word by word as it is sung (default), `line`
    /// shows each line whole from its start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reveal: Option<LyricsReveal>,
    /// Lyrics widget: what it shows while a track has no synchronized lyrics, while they are
    /// looked up and when they cannot be fetched: `title` (artist and title, muted; default) or
    /// `hide` (nothing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<LyricsFallback>,
}

/// How the lyrics widget shows a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LyricsReveal {
    /// Word by word as it is sung.
    #[default]
    Word,
    /// The whole line from its start.
    Line,
}

/// What the lyrics widget shows while a track has no synchronized lyrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LyricsFallback {
    /// Artist and title, muted.
    #[default]
    Title,
    /// Nothing (the widget disappears).
    Hide,
}

/// Range of `offset_ms` of the lyrics widget.
pub const LYRICS_OFFSET_RANGE: (i32, i32) = (-10_000, 10_000);

/// The windows a taskbar widget shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TaskbarScope {
    /// Every window, on every bar.
    #[default]
    All,
    /// The windows on the bar's monitor (managed windows on any of its workspaces).
    Monitor,
    /// The windows of the monitor's focused workspace, plus the monitor's unmanaged, minimized,
    /// sticky and scratchpad windows.
    Workspace,
}

/// Default size of the taskbar icons in logical pixels.
pub const DEFAULT_TASKBAR_ICON_SIZE: u32 = 16;
/// Accepted sizes of the taskbar icons.
pub const TASKBAR_ICON_SIZES: std::ops::RangeInclusive<u32> = 8..=64;

/// Units of the weather widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WeatherUnits {
    /// °C and km/h.
    #[default]
    Metric,
    /// °F and mph.
    Imperial,
}

impl WidgetConfig {
    /// The effective kind for a widget referenced as `name`.
    #[must_use]
    pub fn resolve_kind(&self, name: &str) -> Option<WidgetKind> {
        self.kind.or_else(|| WidgetKind::from_name(name))
    }
}

/// Why a clock format is invalid, or `None` when it is valid.
///
/// Clock formats are [chrono strftime](https://docs.rs/chrono/latest/chrono/format/strftime/)
/// formats that may contain `{icon}`; the bar parses them the same way and shows `%H:%M` instead
/// of an invalid one.
#[must_use]
pub fn clock_format_error(format: &str) -> Option<String> {
    use chrono::format::{Item, StrftimeItems};
    // `{icon}` separates the strftime parts (a `%` before it does not continue after it).
    let valid = format.split("{icon}").all(|part| !StrftimeItems::new(part).any(|item| matches!(item, Item::Error)));
    if valid {
        return None;
    }
    let hint = if format.contains("%#") {
        " (Windows' `%#d` for a day without leading zero is written `%-d`)"
    } else {
        " (see https://docs.rs/chrono/latest/chrono/format/strftime/; write a literal % as %%)"
    };
    Some(format!("invalid strftime format '{format}'{hint}; the bar shows %H:%M instead"))
}

/// The `[bar]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BarConfig {
    /// Show the bar (started and supervised by the daemon when `daemon.start_bar` is set).
    pub enabled: bool,
    /// Monitor edge the bar is attached to.
    pub position: BarPosition,
    /// Height in logical pixels.
    #[schemars(range(min = 16, max = 200))]
    pub height: u32,
    /// Monitors that show a bar: `"all"`, `"primary"` or a list of monitor indices, names and
    /// `"primary"`.
    pub monitors: BarMonitors,
    /// Space around the bar (a non-zero margin gives a floating look).
    pub margin: Sides,
    /// Horizontal padding inside the bar.
    #[schemars(range(min = 0.0, max = 200.0))]
    pub padding: f32,
    /// Corner radius in logical pixels.
    #[schemars(range(min = 0.0, max = 100.0))]
    pub corner_radius: f32,
    /// Border width in logical pixels (0 = no border).
    #[schemars(range(min = 0.0, max = 20.0))]
    pub border_width: f32,
    /// Border colour.
    pub border_color: Color,
    /// Background colour (the alpha channel controls transparency).
    pub background: Color,
    /// Default text colour.
    pub foreground: Color,
    /// Highlight colour (focused workspace, active elements).
    pub accent: Color,
    /// Colour of de-emphasized content (empty workspaces).
    pub muted: Color,
    /// Colour of values above a widget's warning threshold.
    pub warning_color: Color,
    /// Colour of values above a widget's critical threshold.
    pub critical_color: Color,
    /// System backdrop material behind the bar.
    pub backdrop: Backdrop,
    /// Text font family.
    pub font_family: String,
    /// Text font size in device independent pixels (1/96 inch, like `height`; 13 is about 10 pt).
    #[schemars(range(min = 4.0, max = 72.0))]
    pub font_size: f32,
    /// Font used for icon glyphs.
    pub icon_font_family: String,
    /// Reserve screen space so that windows do not overlap the bar.
    pub reserve_space: bool,
    /// Hide the bar while a fullscreen application runs on its monitor.
    pub hide_on_fullscreen: bool,
    /// Space between widgets in logical pixels.
    #[schemars(range(min = 0.0, max = 100.0))]
    pub widget_spacing: f32,
    /// Horizontal padding of each widget.
    #[schemars(range(min = 0.0, max = 100.0))]
    pub widget_padding: f32,
    /// Background of widget "pills" (none = transparent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widget_background: Option<Color>,
    /// Corner radius of widget pills.
    pub widget_corner_radius: f32,
    /// Background of a widget while the mouse is over it (none = no hover effect).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widget_hover_background: Option<Color>,
    /// Widgets on the left side, by name.
    pub left: Vec<String>,
    /// Widgets in the centre, by name.
    pub center: Vec<String>,
    /// Widgets on the right side, by name.
    pub right: Vec<String>,
    /// Widget instances (`[bar.widgets.<name>]`).
    pub widgets: BTreeMap<String, WidgetConfig>,
    /// Settings for some monitors (`[[bar.overrides]]`): own sections, position, height, ...
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<BarOverride>,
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
            widget_hover_background: None,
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
            overrides: Vec::new(),
        }
    }
}

impl BarConfig {
    /// All widget names referenced by the three sections and by the sections of the overrides.
    pub fn referenced_widgets(&self) -> impl Iterator<Item = &str> {
        let overrides = self
            .overrides
            .iter()
            .flat_map(|o| [&o.left, &o.center, &o.right].into_iter().flatten().flat_map(|v| v.iter()));
        self.left.iter().chain(&self.center).chain(&self.right).chain(overrides).map(String::as_str)
    }

    /// The effective configuration of the bar on a monitor: `[bar]` with every override that
    /// selects the monitor applied in order. The result has no overrides.
    #[must_use]
    pub fn for_monitor(&self, monitor: &MonitorFacts<'_>) -> Self {
        let mut bar = Self { overrides: Vec::new(), ..self.clone() };
        for o in self.overrides.iter().filter(|o| o.monitors.matches(monitor)) {
            o.apply(&mut bar);
        }
        bar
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
    fn monitor_selection_errors_are_precise() {
        let parse = |v: &str| toml::from_str::<BarConfig>(&format!("monitors = {v}"));
        assert_eq!(parse("\"primary\"").unwrap().monitors, BarMonitors::Keyword(BarMonitorKeyword::Primary));
        assert_eq!(parse("[0, 2]").unwrap().monitors, BarMonitors::indices([0, 2]));
        assert_eq!(
            parse("[1, \"DELL\"]").unwrap().monitors,
            BarMonitors::List(vec![BarMonitor::Index(1), BarMonitor::Name("DELL".into())])
        );
        let err = parse("\"primry\"").unwrap_err().to_string();
        assert!(err.contains("unknown monitor selection \"primry\""), "{err}");
        let err = parse("[-1]").unwrap_err().to_string();
        assert!(!err.contains("untagged") && err.contains("indices start at 0"), "{err}");
        assert!(parse("[\" \"]").unwrap_err().to_string().contains("must not be empty"));
    }

    #[test]
    fn monitor_selection() {
        assert!(BarMonitors::default().includes(3, false));
        assert!(BarMonitors::Keyword(BarMonitorKeyword::Primary).includes(0, true));
        assert!(!BarMonitors::Keyword(BarMonitorKeyword::Primary).includes(1, false));
        assert!(BarMonitors::indices([1]).includes(1, false));
        let dell = MonitorFacts { index: 2, primary: false, model: "DELL U2720Q", alias: Some("Side"), id: "DISP#1" };
        let by = |m: BarMonitor| BarMonitors::List(vec![m]).matches(&dell);
        assert!(by(BarMonitor::Name("dell".into())), "substring of the model, any case");
        assert!(by(BarMonitor::Name("side".into())), "the [[monitors]] name");
        assert!(by(BarMonitor::Name("disp#1".into())), "the device id");
        assert!(!by(BarMonitor::Name("LG".into())));
        assert!(!by(BarMonitor::Name("Sid".into())), "aliases match exactly");
        assert!(by(BarMonitor::Index(2)) && !by(BarMonitor::Index(0)));
        assert!(!BarMonitors::List(vec![BarMonitor::Name("dell".into())]).includes(2, false), "no names known");
    }

    /// V2-M1: `"primary"` can stand next to names in a list.
    #[test]
    fn primary_in_a_list() {
        let parse = |v: &str| toml::from_str::<BarConfig>(&format!("monitors = {v}")).map(|b| b.monitors);
        let list = parse("[\"primary\", \"DELL U2720Q\", 2]").unwrap();
        assert_eq!(
            list,
            BarMonitors::List(vec![BarMonitor::Primary, BarMonitor::Name("DELL U2720Q".into()), BarMonitor::Index(2)])
        );
        assert_eq!(parse("[\" Primary \"]").unwrap(), BarMonitors::List(vec![BarMonitor::Primary]), "any case");
        let laptop = MonitorFacts { index: 0, primary: true, model: "BOE 0A1B", alias: None, id: "D1" };
        let dell = MonitorFacts { index: 1, primary: false, model: "DELL U2720Q", alias: None, id: "D2" };
        let lg = MonitorFacts { index: 3, primary: false, model: "LG", alias: None, id: "D3" };
        assert!(list.matches(&laptop) && list.matches(&dell) && !list.matches(&lg));
        // Round trip through the configuration file.
        let bar = BarConfig { monitors: list.clone(), ..BarConfig::default() };
        let text = toml::to_string(&bar).unwrap();
        assert!(text.contains("monitors = [\"primary\", \"DELL U2720Q\", 2]"), "{text}");
        assert_eq!(toml::from_str::<BarConfig>(&text).unwrap().monitors, list);
    }

    #[test]
    fn monitor_selections_are_united() {
        let primary = BarMonitors::Keyword(BarMonitorKeyword::Primary);
        let dell = BarMonitors::List(vec![BarMonitor::Name("DELL".into())]);
        assert_eq!(primary.union(&dell), BarMonitors::List(vec![BarMonitor::Primary, BarMonitor::Name("DELL".into())]));
        assert_eq!(dell.union(&primary), BarMonitors::List(vec![BarMonitor::Name("DELL".into()), BarMonitor::Primary]));
        assert_eq!(primary.union(&primary), primary, "the keyword is kept");
        assert_eq!(dell.union(&BarMonitors::default()), BarMonitors::default());
        assert_eq!(dell.union(&dell), dell, "no duplicates");
    }

    #[test]
    fn widget_actions_mix_bar_actions_and_commands() {
        let parse = |v: &str| toml::from_str::<WidgetConfig>(&format!("on_click = {v}")).map(|w| w.on_click);
        assert_eq!(parse("\"popup\"").unwrap(), Some(BarAction::Popup.into()));
        assert_eq!(parse("\"retile\"").unwrap(), Some(Command::Retile.into()));
        let many = parse("[\"toggle-alt\", \"exec calc.exe\"]").unwrap().unwrap();
        assert_eq!(
            many.actions(),
            [WidgetAction::Bar(BarAction::ToggleAlt), WidgetAction::Command(Command::Exec("calc.exe".into()))]
        );
        assert_eq!(parse("[]").unwrap(), Some(WidgetActions::Many(vec![])));
        let err = parse("\"focuss left\"").unwrap_err().to_string();
        assert!(err.contains("unknown command") && !err.contains("untagged"), "{err}");
        let err = parse("[\"popup\", \"nope\"]").unwrap_err().to_string();
        assert!(err.contains("action 2 of the list"), "{err}");
        // Round trip.
        let w = WidgetConfig { on_click: Some(many), ..WidgetConfig::default() };
        let text = toml::to_string(&w).unwrap();
        assert_eq!(toml::from_str::<WidgetConfig>(&text).unwrap(), w, "{text}");
        // Built-in names never shadow a window manager command.
        for a in BarAction::ALL {
            assert!(Command::parse(a.name()).is_err(), "{} is also a command", a.name());
        }
    }

    #[test]
    fn power_menu_entries() {
        let w: WidgetConfig = toml::from_str(
            r#"menu = ["lock", { action = "sleep", label = "Energie sparen" }, "separator",
                       { label = "Firmware", command = "exec shutdown /r /fw /t 0", confirm = true }]"#,
        )
        .unwrap();
        let menu = w.menu.clone().unwrap();
        assert_eq!(menu[0], PowerMenuItem::Action(PowerAction::Lock));
        assert!(matches!(&menu[1], PowerMenuItem::Entry(e) if e.label.as_deref() == Some("Energie sparen")));
        assert!(matches!(&menu[3], PowerMenuItem::Entry(e) if e.confirm == Some(true) && e.command.is_some()));
        let err = toml::from_str::<WidgetConfig>("menu = [\"reboot\"]").unwrap_err().to_string();
        assert!(err.contains("unknown power action \"reboot\""), "{err}");
        let err = toml::from_str::<WidgetConfig>("menu = [{ lable = \"x\" }]").unwrap_err().to_string();
        assert!(err.contains("lable"), "{err}");
        let text = toml::to_string(&w).unwrap();
        assert_eq!(toml::from_str::<WidgetConfig>(&text).unwrap(), w, "{text}");
    }

    #[test]
    fn font_weights() {
        let parse = |v: &str| toml::from_str::<WidgetConfig>(&format!("font_weight = {v}")).map(|w| w.font_weight);
        assert_eq!(parse("600").unwrap(), Some(FontWeight(600)));
        assert_eq!(parse("\"Bold\"").unwrap(), Some(FontWeight::BOLD));
        assert_eq!(parse("\"semi_bold\"").unwrap(), Some(FontWeight(600)));
        assert!(parse("0").unwrap_err().to_string().contains("out of range"));
        assert!(parse("\"fat\"").unwrap_err().to_string().contains("unknown font weight"));
        let w = WidgetConfig { font_weight: Some(FontWeight(300)), ..WidgetConfig::default() };
        assert_eq!(toml::to_string(&w).unwrap().trim(), "font_weight = 300");
    }

    #[test]
    fn overrides_survive_the_minimal_toml_round_trip() {
        let mut cfg = crate::Config::default();
        cfg.bar.overrides.push(BarOverride {
            monitors: BarMonitors::List(vec![BarMonitor::Name("LG".into()), BarMonitor::Index(2)]),
            height: Some(24),
            right: Some(vec![]),
            ..BarOverride::default()
        });
        cfg.bar.overrides.push(BarOverride { position: Some(BarPosition::Bottom), ..BarOverride::default() });
        let text = cfg.to_minimal_toml().unwrap();
        assert!(text.contains("[[bar.overrides]]"), "{text}");
        assert_eq!(crate::parse_str(&text, "test").unwrap(), cfg, "{text}");
    }

    /// The keys of every widget kind are keys of `[bar.widgets.<name>]`, each one is read by some
    /// kind, and docs/bar.md lists the same keys per kind. (`tessera-bar` checks them against
    /// the widgets: `widget::tests::widget_kind_fields_match_the_widgets`.)
    #[test]
    fn widget_kind_fields() {
        let schema = serde_json::to_value(schemars::schema_for!(WidgetConfig)).unwrap();
        let keys: Vec<&str> = schema["properties"].as_object().unwrap().keys().map(String::as_str).collect();
        for key in WIDGET_KIND_KEYS {
            assert!(keys.contains(&key), "{key} is a key of [bar.widgets.<name>]");
            assert!(WidgetKind::ALL.iter().any(|k| k.fields().contains(&key)), "{key} is read by some widget");
        }
        let variants = schema["$defs"]["WidgetKind"]["oneOf"].as_array().map_or(0, Vec::len);
        assert_eq!(variants, WidgetKind::ALL.len(), "ALL lists every kind");
        for kind in WidgetKind::ALL {
            assert!(kind.fields().iter().all(|f| WIDGET_KIND_KEYS.contains(f)), "{kind:?}");
            assert!(kind.uses("format") && kind.uses("foreground") && kind.uses("on_click"), "{kind:?}");
            assert_eq!(kind.uses("warning"), kind.uses("critical"), "{kind:?}");
            assert_eq!(kind.uses("latitude"), kind.uses("location"), "{kind:?}");
            assert_eq!(kind.uses("week_start"), kind.uses("week_numbers"), "{kind:?}");
        }
        assert!(WidgetKind::Power.uses("menu") && !WidgetKind::Clock.uses("menu"));
        assert!(!WidgetKind::Workspaces.uses("tooltip") && !WidgetKind::Clock.uses("interval_ms"));
        // docs/bar.md lists the same keys per kind.
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/bar.md")).unwrap();
        for kind in WidgetKind::ALL {
            let keys: Vec<String> = kind.fields().iter().map(|k| format!("`{k}`")).collect();
            let row = format!("| `{}` | {} |", kind.name(), keys.join(", "));
            assert!(doc.contains(&row), "docs/bar.md: {row}");
        }
        // The built-in actions that mean something for a kind.
        assert!(BarAction::Popup.applies_to(WidgetKind::Clock) && !BarAction::Popup.applies_to(WidgetKind::Cpu));
        assert!(BarAction::ToggleMute.applies_to(WidgetKind::Microphone));
        assert!(!BarAction::Increase.applies_to(WidgetKind::Media) && BarAction::Refresh.applies_to(WidgetKind::Text));
        assert!(
            BarAction::ALL.iter().all(|a| a.description().ends_with(|c: char| c.is_ascii_alphanumeric() || c == ')'))
        );
    }

    #[test]
    fn overrides_apply_in_order_to_the_selected_monitors() {
        let bar: BarConfig = toml::from_str(
            r#"
            left = ["workspaces"]
            right = ["clock"]
            [[overrides]]
            monitors = [1]
            position = "bottom"
            height = 24
            right = []
            [[overrides]]
            monitors = ["LG"]
            height = 40
            "#,
        )
        .unwrap();
        let facts = |index, model| MonitorFacts { index, model, ..MonitorFacts::default() };
        let main = bar.for_monitor(&facts(0, "DELL"));
        assert_eq!((main.position, main.height, main.right.len()), (BarPosition::Top, 32, 1));
        assert!(main.overrides.is_empty());
        let second = bar.for_monitor(&facts(1, "DELL"));
        assert_eq!((second.position, second.height), (BarPosition::Bottom, 24));
        assert!(second.right.is_empty());
        assert_eq!(second.left, ["workspaces"], "options that are not given are kept");
        let lg = bar.for_monitor(&facts(1, "LG Ultrafine"));
        assert_eq!((lg.position, lg.height), (BarPosition::Bottom, 40), "the later entry wins");
        assert_eq!(
            bar.referenced_widgets().collect::<Vec<_>>(),
            ["workspaces", "clock", "clock"],
            "center keeps its default"
        );
    }
}

//! Window rules: matching windows by executable, class, title or path and deciding how they are
//! managed and where they are placed ("fixed places" for applications).

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use regex_automata::meta::Regex as MetaRegex;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::geometry::Rect;
use crate::window::{WindowInfo, is_system_window};

/// A single string condition.
///
/// In configuration files a plain string means "equals, case-insensitive"; a table selects the
/// operator, e.g. `{ contains = "Picture-in-Picture" }` or `{ regex = "^Chrome_" }`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Pattern {
    /// The value equals this string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
    /// The value contains this string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    /// The value starts with this string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts_with: Option<String>,
    /// The value ends with this string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_with: Option<String>,
    /// The value matches this regular expression.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    /// Inverts the condition.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
    /// Compare case-sensitively (default: case-insensitive).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub case_sensitive: bool,
}

/// A condition on one window property: a plain string (equals), a [`Pattern`], a list of
/// matchers that must *all* match, or `{ any = [...] }`: at least one of them must match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Matcher {
    /// The value equals the string (case-insensitive).
    Equals(String),
    /// A condition with an explicit operator.
    Pattern(Pattern),
    /// Every matcher of the list must match.
    All(Vec<Matcher>),
    /// At least one matcher of the list must match.
    Any(AnyOf),
}

/// Alternatives of a condition (`{ any = ["a", { contains = "b" }] }`): at least one must match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnyOf {
    /// The alternatives.
    pub any: Vec<Matcher>,
}

/// How the conditions of a rule or window variant on different properties combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConditionsMatch {
    /// Every condition must match.
    #[default]
    All,
    /// At least one condition must match. In a rule this concerns its `class`, `title` and
    /// `path`; its `exe` must match in any case.
    Any,
}

/// What to do with a matching window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RuleAction {
    /// Never manage the window.
    Ignore,
    /// Manage the window even if the default heuristics would not (empty title, tool window,
    /// popup, ...): tiled, or floating with a `geometry`, `sticky = true` or `scratchpad = true`.
    Manage,
    /// Tile the window if the default heuristics manage it (`manage` takes windows the
    /// heuristics ignore).
    Tile,
    /// Manage the window as a floating window if the default heuristics manage it: popups, menus,
    /// tool and no-activate windows of the application stay unmanaged (`manage` with a
    /// `geometry` takes them as floating windows).
    Float,
}

/// When a placement rule is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Enforce {
    /// Only when the window is first managed (komorebi `initial_workspace_rules`).
    #[default]
    Initial,
    /// Whenever the window is shown or its title changes (komorebi `workspace_rules`).
    Always,
}

/// Compatibility options for applications with unusual window behaviour.
///
/// Several komorebi options are not needed by Tessera because the behaviour they enable is
/// built in for every application; they are accepted so migrated configurations stay valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RuleOption {
    /// Accepted for komorebi compatibility. Tessera detects applications that hide their window
    /// to the tray for every application (a hide that Tessera did not cause unmanages the window).
    TrayAndMultiWindow,
    /// Accepted for komorebi compatibility. Tessera re-evaluates every unmanaged window when its
    /// title changes, so applications that only become eligible later are always picked up.
    ObjectNameChange,
    /// Manage the window even though it has the `WS_EX_LAYERED` style.
    Layered,
    /// The application takes long to create its final window: wait `general.slow_start_delay_ms`
    /// before managing it (activation events do not shorten the delay).
    SlowStart,
    /// Accepted for komorebi compatibility; has no effect.
    BorderOverflow,
}

/// Reference to a workspace by index (0-based) or by name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WorkspaceRef {
    /// Workspace index (0-based).
    Index(usize),
    /// Workspace name.
    Name(String),
}

/// Reference to a monitor by index (0-based) or by its configured name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MonitorRef {
    /// Monitor index (0-based).
    Index(usize),
    /// Configured monitor name.
    Name(String),
}

impl fmt::Display for WorkspaceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Index(i) => write!(f, "{i}"),
            Self::Name(n) => f.write_str(n),
        }
    }
}

impl fmt::Display for MonitorRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Index(i) => write!(f, "{i}"),
            Self::Name(n) => f.write_str(n),
        }
    }
}

/// A length in pixels or percent of the reference extent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    /// Absolute length in pixels, written as a bare number (`99`).
    Px(i32),
    /// Absolute length in pixels written with its unit (`"99px"`): the same as [`Self::Px`], but
    /// the pixels are meant explicitly (`tesserac check` does not suggest percent for a tiny
    /// geometry), and it is written back that way.
    ExplicitPx(i32),
    /// Percentage of the reference extent.
    Percent(f32),
}

impl Length {
    /// Resolves the length against a reference extent (for example the work area width).
    #[must_use]
    pub fn resolve(self, extent: i32) -> i32 {
        match self {
            Self::Px(v) | Self::ExplicitPx(v) => v,
            Self::Percent(p) => ((extent as f32) * p / 100.0).round() as i32,
        }
    }
}

impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Px(v) => write!(f, "{v}"),
            Self::ExplicitPx(v) => write!(f, "{v}px"),
            Self::Percent(p) => write!(f, "{p}%"),
        }
    }
}

impl std::str::FromStr for Length {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let t = s.trim();
        if let Some(p) = t.strip_suffix('%') {
            let v: f32 = p.trim().parse().map_err(|_| format!("invalid percentage '{s}'"))?;
            if !v.is_finite() {
                return Err(format!("invalid percentage '{s}'"));
            }
            return Ok(Self::Percent(v));
        }
        let (px, explicit) = t.strip_suffix("px").map_or((t, false), |p| (p.trim(), true));
        px.parse::<i32>()
            .map(|v| if explicit { Self::ExplicitPx(v) } else { Self::Px(v) })
            .map_err(|_| format!("invalid length '{s}' (expected pixels or a percentage like \"50%\")"))
    }
}

impl Serialize for Length {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Px(v) => serializer.serialize_i32(*v),
            Self::ExplicitPx(_) | Self::Percent(_) => serializer.serialize_str(&self.to_string()),
        }
    }
}

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Int(i64),
            Float(f64),
            Str(String),
        }
        match Repr::deserialize(deserializer)? {
            Repr::Int(v) => i32::try_from(v).map(Self::Px).map_err(serde::de::Error::custom),
            Repr::Float(v) => Ok(Self::Px(v.round() as i32)),
            Repr::Str(s) => s.parse().map_err(serde::de::Error::custom),
        }
    }
}

impl JsonSchema for Length {
    fn schema_name() -> Cow<'static, str> {
        "Length".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Pixels (integer) or a percentage of the work area (\"50%\")",
            "anyOf": [ { "type": "integer" }, { "type": "string", "pattern": "^\\s*-?[0-9.]+\\s*(%|px)?\\s*$" } ]
        })
    }
}

/// A fixed floating geometry. Missing `x`/`y` centre the window on the work area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    /// Horizontal offset from the left edge of the work area (`None` centres the window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Length>,
    /// Vertical offset from the top edge of the work area (`None` centres the window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Length>,
    /// Window width.
    pub width: Length,
    /// Window height.
    pub height: Length,
}

impl Geometry {
    /// Resolves the geometry relative to a work area. The result is clamped into the area.
    #[must_use]
    pub fn resolve(&self, area: Rect) -> Rect {
        // Saturating arithmetic: rule values come from user configuration.
        let width = self.width.resolve(area.width).max(1);
        let height = self.height.resolve(area.height).max(1);
        let x = self.x.map_or(area.x.saturating_add(area.width.saturating_sub(width) / 2), |x| {
            area.x.saturating_add(x.resolve(area.width))
        });
        let y = self.y.map_or(area.y.saturating_add(area.height.saturating_sub(height) / 2), |y| {
            area.y.saturating_add(y.resolve(area.height))
        });
        Rect::new(x, y, width, height).clamped_into(&area)
    }
}

/// A window rule as written in the configuration file.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Optional human readable name, used in logs and the settings UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Condition on the executable file name, e.g. `firefox.exe`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<Matcher>,
    /// Condition on the window class name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<Matcher>,
    /// Condition on the window title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Matcher>,
    /// Condition on the full executable path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Matcher>,
    /// How a matching window is managed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<RuleAction>,
    /// Workspace the window is placed on (name or index on the target monitor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceRef>,
    /// Monitor the window is placed on (index or configured monitor name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorRef>,
    /// When the placement (`workspace`/`monitor`) is applied.
    #[serde(default, skip_serializing_if = "is_default")]
    pub enforce: Enforce,
    /// Preferred container index within the layout (0 = main position).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    /// Stack group: a tiled window joins the stack of another window of the same group on its
    /// workspace when Tessera places it (instead of getting a tile of its own).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// Fixed geometry for floating windows (implies `action = "float"` if no action is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    /// Keep the window visible on every workspace of its monitor (floating).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<bool>,
    /// Send the window to the scratchpad when Tessera manages it (floating, hidden until
    /// `toggle-scratchpad` shows it; a `geometry` sets its size and position when shown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratchpad: Option<bool>,
    /// Switch to the target workspace when the window opens there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<bool>,
    /// Allow unfocused-window transparency for this window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency: Option<bool>,
    /// Draw focus borders for this window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<bool>,
    /// Keep the title bar (`false` removes it while the window is managed, like komorebi's
    /// `remove_titlebar_applications`; `toggle-title-bars` switches the removal on and off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titlebar: Option<bool>,
    /// Keep the window above all other windows (`true`), or take that away from it (`false`,
    /// also when its application makes it always on top itself), while Tessera manages it. Not
    /// set: left to the application. Dialogs follow their window: `false` does not apply to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_on_top: Option<bool>,
    /// Compatibility options for applications with unusual window behaviour.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<RuleOption>,
    /// Which of the window variants (`windows`) apply to a window that several of them match:
    /// all of them, in order (`"all"`), or only the first (`"first"`).
    #[serde(default, skip_serializing_if = "is_default")]
    pub windows_match: WindowsMatch,
    /// How the rule's conditions on `class`, `title` and `path` combine: all must match
    /// (`"all"`), or at least one (`"any"`). Its `exe` must match in any case.
    #[serde(rename = "match", default, skip_serializing_if = "is_default")]
    pub conditions: ConditionsMatch,
    /// Window variants: windows of the application that behave differently, narrowed down by
    /// their `title`, `class` or `path`. A variant overrides the keys of the rule that it sets;
    /// every other key comes from the rule.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<WindowVariant>,
    /// An app group: the apps the rule is for, each with conditions of its own (instead of the
    /// rule's `exe`, `class`, `title` and `path`). The rule's keys and variants apply to all of
    /// them; an app's own rule wins over its group wherever it stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<AppMatch>,
}

/// One app of an app group (`apps`): an executable name (`"Discord.exe"`, equal to it,
/// case-insensitive) or a table of conditions like those of a rule.
// A handful of groups, each read once from the configuration: the size of a variant does not
// matter, and an unboxed table keeps the type easy to build and match.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum AppMatch {
    /// The executable file name.
    Exe(String),
    /// Conditions on the window, as in a rule.
    Conditions(AppConditions),
}

/// A string is an executable, a table the conditions: read by hand (not untagged), so that an
/// error in the table names its key (`unknown field "titel"`) instead of "did not match any
/// variant".
impl<'de> Deserialize<'de> for AppMatch {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = AppMatch;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an executable name or a table of conditions (exe, class, title, path, match)")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<AppMatch, E> {
                Ok(AppMatch::Exe(v.to_owned()))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<AppMatch, A::Error> {
                AppConditions::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(AppMatch::Conditions)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// The conditions of one app of an app group.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppConditions {
    /// Condition on the executable file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<Matcher>,
    /// Condition on the window class name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<Matcher>,
    /// Condition on the window title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Matcher>,
    /// Condition on the full executable path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Matcher>,
    /// How the app's `class`, `title` and `path` conditions combine (its `exe` must match in any
    /// case).
    #[serde(rename = "match", default, skip_serializing_if = "is_default")]
    pub conditions: ConditionsMatch,
}

impl AppMatch {
    /// The app's conditions as a table of conditions.
    #[must_use]
    pub fn conditions(&self) -> AppConditions {
        match self {
            Self::Exe(e) => AppConditions { exe: Some(Matcher::Equals(e.clone())), ..AppConditions::default() },
            Self::Conditions(c) => c.clone(),
        }
    }
}

/// Which window variants of a rule apply to a window that several of them match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WindowsMatch {
    /// Every matching variant, in order: a later variant overrides an earlier one.
    #[default]
    All,
    /// Only the first matching variant.
    First,
}

/// A window variant of a rule (`[[rules.windows]]`): some windows of the rule's application,
/// narrowed down by their `title`, `class` and/or `path`, that behave differently. The variant's
/// conditions are added to the rule's; the keys it sets override the rule's, every other key
/// comes from the rule.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowVariant {
    /// Optional human readable name, used in logs and the settings UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Condition on the window class name (in addition to the rule's conditions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<Matcher>,
    /// Condition on the window title (in addition to the rule's conditions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Matcher>,
    /// Condition on the full executable path (in addition to the rule's conditions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Matcher>,
    /// How the variant's own conditions combine: all must match (`"all"`), or at least one
    /// (`"any"`). The rule's conditions must match in any case.
    #[serde(rename = "match", default, skip_serializing_if = "is_default")]
    pub conditions: ConditionsMatch,
    /// How a matching window is managed (replaces the rule's action, also an `ignore`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<RuleAction>,
    /// Workspace the window is placed on (name or index on the target monitor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceRef>,
    /// Monitor the window is placed on (index or configured monitor name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorRef>,
    /// When the placement is applied (default: the rule's `enforce`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enforce: Option<Enforce>,
    /// Preferred container index within the layout (0 = main position).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    /// Stack group (see the rule's `stack`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// Fixed geometry for floating windows (implies `action = "float"` if no action is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    /// Keep the window visible on every workspace of its monitor (floating).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<bool>,
    /// Send the window to the scratchpad when Tessera manages it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratchpad: Option<bool>,
    /// Switch to the target workspace when the window opens there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<bool>,
    /// Allow unfocused-window transparency for this window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency: Option<bool>,
    /// Draw focus borders for this window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<bool>,
    /// Keep the title bar (`false` removes it while the window is managed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titlebar: Option<bool>,
    /// Keep the window above all other windows, or take that away from it (see the rule's
    /// `always_on_top`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_on_top: Option<bool>,
    /// Compatibility options (in addition to the rule's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<RuleOption>,
}

/// Where a compiled rule comes from: the rule (`[[rules]]` entry) of its layer and, for a window
/// variant, its index in the rule's `windows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RuleOrigin {
    /// Index of the rule in its layer.
    pub rule: usize,
    /// Index of the window variant in the rule's `windows` (`None`: the rule itself).
    pub window: Option<usize>,
}

impl RuleOrigin {
    /// The key path of the origin below `prefix`, e.g. `rules[3].windows[1]`.
    #[must_use]
    pub fn path(&self, prefix: &str) -> String {
        match self.window {
            Some(w) => format!("{prefix}[{}].windows[{w}]", self.rule),
            None => format!("{prefix}[{}]", self.rule),
        }
    }
}

/// Both conditions on one property: `a` and `b` must match.
fn both(a: Option<&Matcher>, b: Option<&Matcher>) -> Option<Matcher> {
    match (a, b) {
        (Some(a), Some(b)) => Some(Matcher::All(vec![a.clone(), b.clone()])),
        (a, b) => a.or(b).cloned(),
    }
}

/// Most flat rules that one rule with its window variants expands to (see [`Rule::expand`]):
/// alternatives (`any`, `match = "any"`) multiply.
pub const MAX_ALTERNATIVES: usize = 64;

/// A rule expands to more than [`MAX_ALTERNATIVES`] flat rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyAlternatives;

/// One flat rule of [`Rule::expand`]: the rule itself or one of its window variants, with
/// conditions that must all match.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatRule {
    /// The window variant (index in `windows`) it comes from; `None`: the rule itself.
    pub window: Option<usize>,
    /// The flat rule.
    pub rule: Rule,
}

/// The conditions of a flat rule, one per property, none of them with alternatives.
#[derive(Debug, Clone, Default, PartialEq)]
struct Conditions {
    exe: Option<Matcher>,
    class: Option<Matcher>,
    title: Option<Matcher>,
    path: Option<Matcher>,
}

impl Conditions {
    /// Both sets of conditions: every condition of each must match.
    fn and(&self, other: &Self) -> Self {
        Self {
            exe: both(self.exe.as_ref(), other.exe.as_ref()),
            class: both(self.class.as_ref(), other.class.as_ref()),
            title: both(self.title.as_ref(), other.title.as_ref()),
            path: both(self.path.as_ref(), other.path.as_ref()),
        }
    }

    fn set(&mut self, field: usize, m: Matcher) {
        match field {
            0 => self.exe = Some(m),
            1 => self.class = Some(m),
            2 => self.title = Some(m),
            _ => self.path = Some(m),
        }
    }
}

/// The alternatives of a condition: conditions without `any`, one of which must match (its
/// disjunctive normal form). `None` for more than [`MAX_ALTERNATIVES`].
fn alternatives(m: &Matcher) -> Option<Vec<Matcher>> {
    match m {
        Matcher::Equals(_) | Matcher::Pattern(_) => Some(vec![m.clone()]),
        Matcher::All(list) => {
            let mut acc: Vec<Vec<Matcher>> = vec![Vec::new()];
            for child in list {
                let alts = alternatives(child)?;
                if acc.len().saturating_mul(alts.len()) > MAX_ALTERNATIVES {
                    return None;
                }
                acc = acc
                    .iter()
                    .flat_map(|a| {
                        alts.iter().map(move |b| {
                            let mut v = a.clone();
                            v.push(b.clone());
                            v
                        })
                    })
                    .collect();
            }
            Some(acc.into_iter().map(Matcher::All).collect())
        }
        // An empty list stays an empty list (an error when the rule is compiled).
        Matcher::Any(AnyOf { any }) if any.is_empty() => Some(vec![Matcher::All(Vec::new())]),
        Matcher::Any(AnyOf { any }) => {
            let mut out = Vec::new();
            for child in any {
                out.extend(alternatives(child)?);
                if out.len() > MAX_ALTERNATIVES {
                    return None;
                }
            }
            Some(out)
        }
    }
}

/// The alternatives of the conditions `fields` (exe, class, title, path): with `mode = all`
/// every combination of their alternatives; with `mode = any` each alternative of each condition
/// marked `optional` on its own, combined with every combination of the others. A property
/// without a condition adds nothing. `None` for more than [`MAX_ALTERNATIVES`].
fn combine(fields: [Option<&Matcher>; 4], optional: [bool; 4], mode: ConditionsMatch) -> Option<Vec<Conditions>> {
    let mut required: Vec<Conditions> = vec![Conditions::default()];
    let mut any: Vec<Conditions> = Vec::new();
    for (i, m) in fields.iter().enumerate() {
        let Some(m) = m else { continue };
        let alts = alternatives(m)?;
        if mode == ConditionsMatch::Any && optional[i] {
            for a in alts {
                let mut c = Conditions::default();
                c.set(i, a);
                any.push(c);
            }
        } else {
            let mut next = Vec::with_capacity(required.len().saturating_mul(alts.len()));
            for r in &required {
                for a in &alts {
                    let mut c = r.clone();
                    c.set(i, a.clone());
                    next.push(c);
                }
            }
            required = next;
        }
        if required.len().saturating_mul(any.len().max(1)) > MAX_ALTERNATIVES {
            return None;
        }
    }
    if any.is_empty() {
        return Some(required);
    }
    Some(required.iter().flat_map(|r| any.iter().map(move |a| r.and(a))).collect())
}

impl Rule {
    /// The rule as the flat rules the rule engine evaluates, each with conditions that must all
    /// match: the rule itself (without its `windows`), then its window variants with the rule's
    /// conditions and the variant's and the keys the variant sets. Alternatives (`any` lists,
    /// `match = "any"`) become one flat rule each; several of them may match one window, and
    /// they set the same keys. A variant that sets `workspace`, `monitor` or `enforce` carries
    /// the rule's other placement keys, so that `enforce` alone applies the rule's placement in
    /// the variant's way. A variant is named after the rule and itself (`Rule / Variant`,
    /// `Rule / windows[1]`).
    ///
    /// # Errors
    /// The rule expands to more than [`MAX_ALTERNATIVES`] flat rules.
    pub fn expand(&self) -> Result<Vec<FlatRule>, TooManyAlternatives> {
        let own = if self.apps.is_empty() {
            let fields = [self.exe.as_ref(), self.class.as_ref(), self.title.as_ref(), self.path.as_ref()];
            combine(fields, [false, true, true, true], self.conditions).ok_or(TooManyAlternatives)?
        } else {
            // An app group: every app is an alternative of its own (with its own conditions).
            let mut own = Vec::new();
            for app in &self.apps {
                let c = app.conditions();
                let fields = [c.exe.as_ref(), c.class.as_ref(), c.title.as_ref(), c.path.as_ref()];
                own.extend(combine(fields, [false, true, true, true], c.conditions).ok_or(TooManyAlternatives)?);
                if own.len() > MAX_ALTERNATIVES {
                    return Err(TooManyAlternatives);
                }
            }
            own
        };
        let base = Self {
            windows: Vec::new(),
            windows_match: WindowsMatch::default(),
            conditions: ConditionsMatch::default(),
            apps: Vec::new(),
            ..self.clone()
        };
        let mut out: Vec<FlatRule> = own
            .iter()
            .map(|c| FlatRule {
                window: None,
                rule: Self {
                    exe: c.exe.clone(),
                    class: c.class.clone(),
                    title: c.title.clone(),
                    path: c.path.clone(),
                    ..base.clone()
                },
            })
            .collect();
        for (j, v) in self.windows.iter().enumerate() {
            let fields = [None, v.class.as_ref(), v.title.as_ref(), v.path.as_ref()];
            let alts = combine(fields, [true; 4], v.conditions).ok_or(TooManyAlternatives)?;
            if out.len().saturating_add(own.len().saturating_mul(alts.len())) > MAX_ALTERNATIVES {
                return Err(TooManyAlternatives);
            }
            for a in &own {
                for b in &alts {
                    out.push(FlatRule { window: Some(j), rule: self.variant_rule(j, v, &a.and(b)) });
                }
            }
        }
        Ok(out)
    }

    fn variant_rule(&self, j: usize, v: &WindowVariant, c: &Conditions) -> Self {
        let name = match (&self.name, &v.name) {
            (Some(a), Some(b)) => Some(format!("{a} / {b}")),
            (Some(a), None) => Some(format!("{a} / windows[{j}]")),
            (None, b) => b.clone(),
        };
        let placement = v.workspace.is_some() || v.monitor.is_some() || v.enforce.is_some();
        Self {
            name,
            exe: c.exe.clone(),
            class: c.class.clone(),
            title: c.title.clone(),
            path: c.path.clone(),
            action: v.action,
            workspace: if placement { v.workspace.clone().or_else(|| self.workspace.clone()) } else { None },
            monitor: if placement { v.monitor.clone().or_else(|| self.monitor.clone()) } else { None },
            enforce: v.enforce.unwrap_or(self.enforce),
            slot: v.slot,
            stack: v.stack.clone(),
            geometry: v.geometry.clone(),
            sticky: v.sticky,
            scratchpad: v.scratchpad,
            follow: v.follow,
            transparency: v.transparency,
            border: v.border,
            titlebar: v.titlebar,
            always_on_top: v.always_on_top,
            options: v.options.clone(),
            windows_match: WindowsMatch::default(),
            conditions: ConditionsMatch::default(),
            windows: Vec::new(),
            apps: Vec::new(),
        }
    }

    /// Whether the rule only makes sense for a managed window: it places the window (`workspace`,
    /// `monitor`, `slot`, `stack`, `follow`), gives it a geometry, makes it sticky or sends it to the
    /// scratchpad, sets its border,
    /// transparency, title bar or always-on-top state, or sets the option `layered` or `slow-start`. Such a configured
    /// rule lifts an `ignore` of the base layer (the community rules) that it covers (see
    /// [`Rule::covers`]): the window is managed.
    #[must_use]
    pub fn implies_management(&self) -> bool {
        self.workspace.is_some()
            || self.monitor.is_some()
            || self.slot.is_some()
            || self.stack_group().is_some()
            || self.follow.is_some()
            || self.geometry.is_some()
            || self.sticky.is_some()
            || self.scratchpad.is_some()
            || self.transparency.is_some()
            || self.border.is_some()
            || self.titlebar.is_some()
            || self.always_on_top.is_some()
            || self.options.iter().any(|o| matches!(o, RuleOption::Layered | RuleOption::SlowStart))
    }

    /// The stack group of the rule (`stack`) without surrounding spaces; `None` if the rule sets
    /// none or only a blank name (the validation warns about that, Tessera ignores it).
    #[must_use]
    pub fn stack_group(&self) -> Option<&str> {
        self.stack.as_deref().map(str::trim).filter(|g| !g.is_empty())
    }

    /// Whether the action, placement or style of the rule wants the window managed: an action
    /// other than `ignore`, or one of the attributes of [`Rule::implies_management`]. Such a
    /// configured rule lifts the base layer's `ignore`s that it covers.
    #[must_use]
    pub fn wants_management(&self) -> bool {
        self.action.is_some_and(|a| a != RuleAction::Ignore) || self.implies_management()
    }

    /// The action the rule sets: its `action`, or `float` for a `geometry`, `sticky = true` or
    /// `scratchpad = true`.
    #[must_use]
    pub fn effective_action(&self) -> Option<RuleAction> {
        self.action.or_else(|| {
            (self.geometry.is_some() || self.sticky == Some(true) || self.scratchpad == Some(true))
                .then_some(RuleAction::Float)
        })
    }

    /// Whether this rule narrows down every window property `other` looks at: for each of `exe`,
    /// `class`, `title` and `path` that `other` has a condition on, this rule has a condition
    /// that narrows that property down (see below). A condition on the `path` that names the
    /// application also counts for `exe`.
    ///
    /// * `exe` and `path`: the condition has to **name the application**. A negated condition
    ///   (`exe != "x.exe"`) or one that every program satisfies (`regex = ".*"`,
    ///   `ends_with = ".exe"`, `path contains "\"`) does not. Whether every program satisfies it
    ///   is tried with two made-up programs, each installed in every usual place (`Program
    ///   Files`, `Program Files (x86)`, `WindowsApps`, `AppData\Local`, `AppData\Local\Programs`,
    ///   `AppData\Roaming`, `C:\Windows`, `System32`, the root of every drive, a network share;
    ///   the per-user places in a public profile, in the profile of the user Tessera runs for
    ///   and in every profile a path condition names, `C:\Users\<name>\…`): a condition both of
    ///   them satisfy in one place names the place, not an application (`path starts_with "D:\"`,
    ///   `path starts_with "C:\Users\me\AppData\Roaming\"`).
    /// * `class` and `title`: a condition that narrows them down counts, but not one that every
    ///   window satisfies (`regex = ".*"`, tried the same way). A negated condition
    ///   (`class != "SunAwtFrame"`) counts only in a rule that also names the application by its
    ///   `exe` or `path` (every window of the application except its main window). A negated
    ///   title also counts in a rule that narrows the class down (`class = "X"` with `title`
    ///   not containing "Y": the dialogs of an application whose windows share a class); a
    ///   narrowed title does not make a negated class count (`title contains " - "` with
    ///   `class != "Chrome_WidgetWin_1"` covers no `ignore` by class). Without such a condition
    ///   it holds for almost every window (`class != "Shell_TrayWnd"`, `title != ""`).
    ///
    /// A configured rule overrides an `ignore` of the base layer (the community rules) only if
    /// it covers that rule. An `ignore` of a whole application (`exe = "Zoom.exe"`) gives way to
    /// every rule of yours for the application. One that the community narrowed to some of the
    /// application's windows (`class = "SunAwtDialog"`: the dialogs of an IDE) gives way only to
    /// a rule of yours that looks at the class too. A rule of yours that does not name the
    /// application (only a `class` or `title`, or a broad `exe` condition) does not override an
    /// `ignore` of the application. Rules that do not compile cover nothing.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        match (compile_rule(self, 0, rule_label(self), None), compile_rule(other, 1, rule_label(other), None)) {
            (Ok((rule, ..)), Ok((other, ..))) => rule.covers(&other),
            _ => false,
        }
    }

    /// Number of conditions (every string or pattern, lists counted element by element) and how
    /// many of them are regular expressions.
    #[must_use]
    pub fn condition_counts(&self) -> (usize, usize) {
        fn count(m: &Matcher) -> (usize, usize) {
            match m {
                Matcher::Equals(_) => (1, 0),
                Matcher::Pattern(p) => (1, usize::from(p.regex.is_some())),
                Matcher::All(list) | Matcher::Any(AnyOf { any: list }) => {
                    list.iter().map(count).fold((0, 0), |(a, b), (c, d)| (a + c, b + d))
                }
            }
        }
        [&self.exe, &self.class, &self.title, &self.path]
            .into_iter()
            .flatten()
            .map(count)
            .fold((0, 0), |(a, b), (c, d)| (a + c, b + d))
    }
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Errors produced while compiling rules.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    /// The rule does not set any match condition.
    #[error("rule {index}{name}: has no match condition (set exe, class, title or path)")]
    NoCondition {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
    },
    /// A rule with its window variants expands to more than [`MAX_ALTERNATIVES`] flat rules.
    #[error(
        "rule {index}{name}: too many alternatives (`any` lists and `match = \"any\"` combine to more than \
         {MAX_ALTERNATIVES} rules)"
    )]
    TooManyAlternatives {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
    },
    /// An app group (`apps`) also has conditions of its own.
    #[error("rule {index}{name}: an app group has `apps` instead of exe, class, title and path; remove those")]
    GroupWithConditions {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
    },
    /// An app of an app group has no condition.
    #[error("rule {index}{name}: apps[{app}] has no condition (set exe, class, title or path)")]
    EmptyApp {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
        /// Index of the app in `apps`.
        app: usize,
    },
    /// A window variant does not set a condition of its own.
    #[error("rule {index}{name}: the window variant has no condition (set class, title or path)")]
    NoWindowCondition {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule and variant name formatted as ` (name), windows[1] (name)`.
        name: String,
    },
    /// A [`Pattern`] does not set exactly one operator.
    #[error("rule {index}{name}: {field} pattern must set exactly one of equals/contains/starts_with/ends_with/regex")]
    InvalidPattern {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
        /// Window property of the condition (`exe`, `class`, `title` or `path`).
        field: &'static str,
    },
    /// A regular expression failed to compile.
    #[error("rule {index}{name}: invalid {field} regex: {message}")]
    InvalidRegex {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
        /// Window property of the condition (`exe`, `class`, `title` or `path`).
        field: &'static str,
        /// Error message of the regex compiler.
        message: String,
    },
    /// A rule of an untrusted source exceeds its [`Budget`].
    #[error("rule {index}{name}: {message}")]
    OverBudget {
        /// Index of the rule in its layer.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
        /// What exceeds which limit.
        message: String,
        /// A limit of the whole layer is reached (`false`: the rule alone is too expensive).
        layer: bool,
    },
    /// A condition is an empty list of matchers.
    #[error("rule {index}{name}: empty matcher list for {field}")]
    EmptyList {
        /// Index of the rule in the configuration.
        index: usize,
        /// Rule name formatted as ` (name)`, or empty if the rule has no name.
        name: String,
        /// Window property of the condition (`exe`, `class`, `title` or `path`).
        field: &'static str,
    },
}

/// Window property a condition applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The executable file name.
    Exe,
    /// The window class name.
    Class,
    /// The window title.
    Title,
    /// The full executable path.
    Path,
}

impl Field {
    /// All properties, in the order of the configuration.
    pub const ALL: [Self; 4] = [Self::Exe, Self::Class, Self::Title, Self::Path];

    /// The key in the configuration (`exe`, `class`, `title`, `path`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exe => "exe",
            Self::Class => "class",
            Self::Title => "title",
            Self::Path => "path",
        }
    }

    /// The bit of the property in [`CompiledRule::looks_at`] and [`CompiledRule::narrows`].
    const fn bit(self) -> u8 {
        match self {
            Self::Exe => 1,
            Self::Class => 2,
            Self::Title => 4,
            Self::Path => 8,
        }
    }

    /// Values of the property for two made-up programs (`0`: "Probe", `1`: "ZZ9"), the path in
    /// every usual place of a program (see [`PROBES`]). A condition that accepts a value of both
    /// does not narrow the property down (see [`Rule::covers`]).
    fn probes(self) -> &'static [Probe] {
        let probes = PROBES.get_or_init(Probes::new);
        match self {
            Self::Exe => &probes.exe,
            Self::Class => &probes.class,
            Self::Title => &probes.title,
            Self::Path => &probes.path,
        }
    }

    fn get(self, w: &WindowInfo) -> &str {
        match self {
            Self::Exe => &w.exe,
            Self::Class => &w.class,
            Self::Title => &w.title,
            Self::Path => &w.path,
        }
    }
}

/// A value of a window property of a made-up program, for trying conditions out (see
/// [`narrows`]).
#[derive(Debug)]
struct Probe {
    /// Which of the two made-up programs (0 or 1).
    program: usize,
    value: String,
    lowered: String,
}

impl Probe {
    fn new(program: usize, value: String) -> Self {
        let lowered = value.to_lowercase();
        Self { program, value, lowered }
    }
}

/// The values of the made-up programs, per property.
#[derive(Debug)]
struct Probes {
    exe: Vec<Probe>,
    class: Vec<Probe>,
    title: Vec<Probe>,
    path: Vec<Probe>,
}

/// Built once, on first use.
static PROBES: std::sync::OnceLock<Probes> = std::sync::OnceLock::new();

/// The places of per-user programs below a user profile folder (`<name>`: the program's folder,
/// `<exe>`: its executable).
const PROFILE_PLACES: [&str; 3] =
    [r"\AppData\Local\<name>\<exe>", r"\AppData\Roaming\<name>\<exe>", r"\AppData\Local\Programs\<name>\<exe>"];

/// The two made-up programs in each of `places` (see [`Probes::new`]), one place after the
/// other.
fn place_probes(places: &[String]) -> Vec<Probe> {
    const PROGRAMS: [(&str, &str); 2] = [("Probe", "probe.exe"), ("ZZ9", "zz9.exe")];
    places
        .iter()
        .flat_map(|place| {
            PROGRAMS
                .iter()
                .enumerate()
                .map(move |(i, (name, exe))| Probe::new(i, place.replace("<name>", name).replace("<exe>", exe)))
        })
        .collect()
}

/// The profile folder that the text of a path condition names (`C:\Users\<name>`, whatever the
/// user name, as written; `C:` is added if the text starts at `\Users\` or `Users\`), if any.
fn profile_root(text: &str) -> Option<String> {
    const USERS: &str = r"\users\";
    if text.get(..USERS.len() - 1).is_some_and(|s| s.eq_ignore_ascii_case(&USERS[1..])) {
        return profile_root(&format!(r"\{text}"));
    }
    let at = text.to_ascii_lowercase().find(USERS)?;
    let name = at + USERS.len();
    let end = text.get(name..)?.find('\\').map_or(text.len(), |i| name + i);
    if end == name {
        return None;
    }
    let bytes = text.as_bytes();
    let drive = at >= 2 && bytes[at - 1] == b':' && bytes[at - 2].is_ascii_alphabetic();
    let root = text.get(if drive { at - 2 } else { at }..end)?;
    Some(if drive { root.to_owned() } else { format!("C:{root}") })
}

/// The made-up programs in the per-user places of the profiles that the path conditions
/// `patterns` name (see [`profile_root`]): a condition that both satisfy there names the profile
/// or a place in it (`C:\Users\me\AppData\Roaming\`), not an application.
fn profile_probes(patterns: &[CompiledPattern]) -> Vec<Probe> {
    let mut places: Vec<String> = Vec::new();
    for p in patterns {
        let (Op::Equals(text) | Op::Contains(text) | Op::StartsWith(text) | Op::EndsWith(text)) = &p.op else {
            continue;
        };
        let Some(root) = profile_root(text) else { continue };
        for place in PROFILE_PLACES {
            let place = format!("{root}{place}");
            if !places.iter().any(|p| p.eq_ignore_ascii_case(&place)) {
                places.push(place);
            }
        }
    }
    place_probes(&places)
}

impl Probes {
    fn new() -> Self {
        let both = |a: &str, b: &str| vec![Probe::new(0, a.to_owned()), Probe::new(1, b.to_owned())];
        // The places programs are installed in (`<name>`: the program's folder, `<exe>`: its
        // executable): a condition both programs satisfy in one of them names that place, not an
        // application. The most common first: a broad condition is usually found out after a
        // few tries; one that names an application tries them all.
        let mut places: Vec<String> = [
            r"C:\Program Files\<name>\<exe>",
            r"C:\Users\Public\AppData\Local\<name>\<exe>",
            r"C:\Program Files (x86)\<name>\<exe>",
            r"C:\Users\Public\AppData\Roaming\<name>\<exe>",
            r"C:\Users\Public\AppData\Local\Programs\<name>\<exe>",
            r"C:\Program Files\WindowsApps\<name>_1.0.0.0_x64__8wekyb3d8bbwe\<exe>",
            r"C:\Windows\<exe>",
            r"C:\Windows\System32\<exe>",
            r"\\server\share\<name>\<exe>",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        // The per-user places in the profile of the user Tessera runs for, as Windows names them
        // (also when they were moved elsewhere). The profiles a path condition names are tried
        // with that condition (`profile_probes`).
        let var = |name: &str| {
            std::env::var(name).ok().map(|v| v.trim_end_matches('\\').to_owned()).filter(|v| !v.is_empty())
        };
        let mut own: Vec<String> = Vec::new();
        if let Some(profile) = var("USERPROFILE") {
            own.extend(PROFILE_PLACES.iter().map(|place| format!("{profile}{place}")));
        }
        if let Some(roaming) = var("APPDATA") {
            own.push(format!(r"{roaming}\<name>\<exe>"));
        }
        if let Some(local) = var("LOCALAPPDATA") {
            own.push(format!(r"{local}\<name>\<exe>"));
            own.push(format!(r"{local}\Programs\<name>\<exe>"));
        }
        for place in own {
            if !places.iter().any(|p| p.eq_ignore_ascii_case(&place)) {
                places.push(place);
            }
        }
        // The root of every drive.
        places.extend((b'C'..=b'Z').map(|d| format!(r"{}:\<name>\<exe>", char::from(d))));
        let path = place_probes(&places);
        Self {
            exe: both("probe.exe", "zz9.exe"),
            class: both("ProbeWindowClass", "ZZ9"),
            title: both("Probe", "ZZ9 window"),
            path,
        }
    }
}

#[derive(Debug, Clone)]
enum Op {
    Equals(String),
    Contains(String),
    StartsWith(String),
    EndsWith(String),
    Regex(MetaRegex),
}

#[derive(Debug, Clone)]
struct CompiledPattern {
    op: Op,
    negate: bool,
    case_sensitive: bool,
}

impl CompiledPattern {
    fn matches(&self, value: &str, lowered: &str) -> bool {
        let hay = if self.case_sensitive { value } else { lowered };
        let m = match &self.op {
            Op::Equals(s) => hay == s,
            Op::Contains(s) => hay.contains(s.as_str()),
            Op::StartsWith(s) => hay.starts_with(s.as_str()),
            Op::EndsWith(s) => hay.ends_with(s.as_str()),
            Op::Regex(r) => r.is_match(value),
        };
        m != self.negate
    }

    /// [`Self::matches`] for trying a condition out (see [`narrows`]): a regular expression uses
    /// the matching cache `cache` (created on first use), not the shared one.
    fn matches_once(&self, value: &str, lowered: &str, cache: &mut Option<regex_automata::meta::Cache>) -> bool {
        match &self.op {
            Op::Regex(r) => {
                let cache = cache.get_or_insert_with(|| r.create_cache());
                let input = regex_automata::Input::new(value).earliest(true);
                r.search_with(cache, &input).is_some() != self.negate
            }
            _ => self.matches(value, lowered),
        }
    }

    /// Heap memory of a compiled regular expression (0 for the other operators).
    fn regex_memory(&self) -> usize {
        match &self.op {
            Op::Regex(r) => r.memory_usage(),
            _ => 0,
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledRule {
    conditions: Vec<(Field, Vec<CompiledPattern>)>,
    rule: Rule,
    /// The properties the rule has a condition on ([`Field::bit`]).
    looks_at: u8,
    /// The properties the rule narrows down (see [`Rule::covers`]; 0 for rules compiled within a
    /// [`Budget`], which are only used as a base layer).
    narrows: u8,
    /// The rule (and window variant) of its layer it was expanded from.
    origin: RuleOrigin,
    /// A window variant of a rule with `windows_match = "first"`.
    first_only: bool,
    /// A flat rule of an app group (`apps`): an action of a later single-app rule replaces its
    /// action, and group rules are evaluated before the single-app rules of their layer.
    group: bool,
}

impl CompiledRule {
    /// Whether `other` comes from the same rule of the same layer (the rule and its window
    /// variants).
    const fn same_rule(&self, other: &Self) -> bool {
        self.origin.rule == other.origin.rule
    }
}

impl CompiledRule {
    fn matches(&self, w: &WindowInfo, lowered: &Lowered) -> bool {
        self.conditions.iter().all(|(field, patterns)| {
            let value = field.get(w);
            let low = lowered.get(*field);
            patterns.iter().all(|p| p.matches(value, low))
        })
    }

    /// See [`Rule::covers`].
    const fn covers(&self, base: &Self) -> bool {
        // A path that names the application names its executable.
        let narrows = self.narrows | ((self.narrows & Field::Path.bit()) >> 3);
        base.looks_at & !narrows == 0
    }

    /// The properties `base` looks at that this rule does not narrow down (see [`Self::covers`]).
    fn missing(&self, base: &Self) -> Vec<Field> {
        let narrows = self.narrows | ((self.narrows & Field::Path.bit()) >> 3);
        Field::ALL.into_iter().filter(|f| base.looks_at & !narrows & f.bit() != 0).collect()
    }
}

/// Whether a condition narrows its property down (see [`Rule::covers`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Narrowing {
    Yes,
    No,
    /// A negated condition on the class or title that every made-up program satisfies
    /// (`class != "SunAwtFrame"`): it narrows the property down only in a rule that names the
    /// application (every window of it but one kind), a negated title also in one that narrows
    /// the class down; on its own it holds for almost every window (`class != "Shell_TrayWnd"`).
    IfNamed,
}

/// Whether the condition (`patterns`, all of which must match) on `field` narrows the property
/// down (see [`Rule::covers`]). Tried with the values of two made-up programs ([`Field::probes`]):
/// a condition that both satisfy (in one place, for the path) does not name an application.
fn narrows(field: Field, patterns: &[CompiledPattern]) -> Narrowing {
    // A regular expression uses a matching cache of its own that is dropped afterwards, so that
    // trying the rules of a layer does not keep a cache for every regular expression of it; one
    // per condition for all the values tried.
    let mut caches: Vec<Option<regex_automata::meta::Cache>> = patterns.iter().map(|_| None).collect();
    let mut accepted = [false; 2];
    let profiles = if field == Field::Path { profile_probes(patterns) } else { Vec::new() };
    for probe in field.probes().iter().chain(&profiles) {
        if accepted[probe.program] {
            continue;
        }
        if patterns.iter().zip(&mut caches).all(|(p, cache)| p.matches_once(&probe.value, &probe.lowered, cache)) {
            accepted[probe.program] = true;
            if accepted == [true, true] {
                break;
            }
        }
    }
    let every_program = accepted == [true, true];
    let negated = patterns.iter().any(|p| p.negate);
    match field {
        // The application is named: by a condition that is not negated, and not by one that
        // every program satisfies.
        Field::Exe | Field::Path if patterns.iter().any(|p| !p.negate) && !every_program => Narrowing::Yes,
        Field::Exe | Field::Path => Narrowing::No,
        Field::Class | Field::Title if !every_program => Narrowing::Yes,
        Field::Class | Field::Title if negated => Narrowing::IfNamed,
        Field::Class | Field::Title => Narrowing::No,
    }
}

/// The window properties in lower case (case-insensitive conditions compare against these).
struct Lowered([String; 4]);

impl Lowered {
    fn new(w: &WindowInfo) -> Self {
        Self([w.exe.to_lowercase(), w.class.to_lowercase(), w.title.to_lowercase(), w.path.to_lowercase()])
    }

    fn get(&self, f: Field) -> &str {
        match f {
            Field::Exe => &self.0[0],
            Field::Class => &self.0[1],
            Field::Title => &self.0[2],
            Field::Path => &self.0[3],
        }
    }
}

/// Size limit of a regular expression of a configured rule (its automaton).
const REGEX_SIZE_LIMIT: usize = 1 << 20;

/// Limits for rules from an untrusted source (the community rules, downloaded from the
/// internet): they bound the time and memory compiling the rules takes and the time evaluating
/// them takes for every window. Rules that exceed a limit of their own are skipped; a layer that
/// exceeds a limit of the whole layer is rejected (see [`Budget::check_layer`] and
/// [`RuleLayer::push_within`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Longest string or regular expression of a condition (bytes).
    pub pattern_len: usize,
    /// Size limit of the automaton of one regular expression (bytes).
    pub regex_size: usize,
    /// Size limit of the lazy DFA (the matching cache) of one regular expression (bytes).
    pub regex_dfa_size: usize,
    /// Most conditions of one rule.
    pub conditions_per_rule: usize,
    /// Most conditions of the layer.
    pub conditions: usize,
    /// Most regular expressions of the layer.
    pub regexes: usize,
    /// Most memory the compiled regular expressions of the layer use together (bytes).
    pub compiled_size: usize,
}

impl Budget {
    /// Checks the limits of the whole layer that can be counted without compiling (conditions
    /// and regular expressions), so that an oversized layer is rejected before any work.
    pub fn check_layer(&self, rules: &[Rule]) -> Result<(), String> {
        let (conditions, regexes) =
            rules.iter().map(Rule::condition_counts).fold((0usize, 0usize), |(c, r), (a, b)| (c + a, r + b));
        if conditions > self.conditions {
            return Err(format!("{conditions} conditions (at most {} are accepted)", self.conditions));
        }
        if regexes > self.regexes {
            return Err(format!("{regexes} regular expressions (at most {} are accepted)", self.regexes));
        }
        Ok(())
    }
}

/// Limits of the regular expressions being compiled.
#[derive(Debug, Clone, Copy)]
struct RegexLimits {
    size: usize,
    /// `None`: the engine's defaults (configured rules).
    dfa_size: Option<usize>,
    pattern_len: Option<usize>,
}

impl RegexLimits {
    const CONFIGURED: Self = Self { size: REGEX_SIZE_LIMIT, dfa_size: None, pattern_len: None };

    const fn of(budget: Option<&Budget>) -> Self {
        match budget {
            Some(b) => Self { size: b.regex_size, dfa_size: Some(b.regex_dfa_size), pattern_len: Some(b.pattern_len) },
            None => Self::CONFIGURED,
        }
    }
}

/// Compiles a regular expression like the `regex` crate does, with the given limits.
fn build_regex(pattern: &str, case_sensitive: bool, limits: RegexLimits) -> Result<MetaRegex, String> {
    let mut config = MetaRegex::config().nfa_size_limit(Some(limits.size));
    if let Some(dfa) = limits.dfa_size {
        config = config.onepass_size_limit(Some(limits.size)).hybrid_cache_capacity(dfa).dfa_size_limit(Some(dfa));
    }
    MetaRegex::builder()
        .syntax(regex_automata::util::syntax::Config::new().case_insensitive(!case_sensitive))
        .configure(config)
        .build(pattern)
        .map_err(|e| {
            if let Some(syntax) = e.syntax_error() {
                syntax.to_string()
            } else if let Some(limit) = e.size_limit() {
                format!("the compiled expression exceeds the size limit of {} KiB", limit / 1024)
            } else {
                e.to_string()
            }
        })
}

/// What compiling one rule cost.
#[derive(Debug, Clone, Copy, Default)]
struct Cost {
    conditions: usize,
    regexes: usize,
    memory: usize,
}

/// The name of a rule as errors show it after its index: ` (name)`, or empty.
fn rule_label(rule: &Rule) -> String {
    rule.name.as_ref().map(|n| format!(" ({n})")).unwrap_or_default()
}

/// The name of a window variant as errors show it after the rule's index:
/// ` (rule name), windows[1] (variant name)`.
fn variant_label(rule: &Rule, window: usize) -> String {
    let variant = rule.windows.get(window).and_then(|v| v.name.as_ref()).map(|n| format!(" ({n})")).unwrap_or_default();
    format!("{}, windows[{window}]{variant}", rule_label(rule))
}

/// Compiles one flat rule (see [`Rule::expand`]); `index` and `name` (see [`rule_label`]) go
/// into errors.
fn compile_rule(
    rule: &Rule,
    index: usize,
    name: String,
    budget: Option<&Budget>,
) -> Result<(CompiledRule, Cost, bool), RuleError> {
    if let Some(b) = budget {
        let (n, _) = rule.condition_counts();
        if n > b.conditions_per_rule {
            let message = format!("{n} conditions (at most {} per rule are accepted)", b.conditions_per_rule);
            return Err(RuleError::OverBudget { index, name, message, layer: false });
        }
    }
    let limits = RegexLimits::of(budget);
    let mut conditions = Vec::new();
    let mut title = false;
    let (mut looks_at, mut narrowed, mut if_named) = (0, 0, 0);
    for (field, matcher) in
        [(Field::Exe, &rule.exe), (Field::Class, &rule.class), (Field::Title, &rule.title), (Field::Path, &rule.path)]
    {
        let Some(m) = matcher else { continue };
        let mut patterns = Vec::new();
        flatten(m, field, index, &name, limits, &mut patterns)?;
        if patterns.is_empty() {
            return Err(RuleError::EmptyList { index, name, field: field.name() });
        }
        title |= field == Field::Title;
        looks_at |= field.bit();
        // Only configured rules cover others; the rules of an untrusted source (the community
        // rules, compiled within a budget) are a base layer and are not tried out.
        if budget.is_none() {
            match narrows(field, &patterns) {
                Narrowing::Yes => narrowed |= field.bit(),
                Narrowing::IfNamed => if_named |= field.bit(),
                Narrowing::No => {}
            }
        }
        conditions.push((field, patterns));
    }
    if conditions.is_empty() {
        return Err(RuleError::NoCondition { index, name });
    }
    // A negated condition on the class or title counts next to a condition that names the
    // application (`exe`, `path`). A negated title also counts next to a condition that narrows
    // the class down (an exact copy of an `ignore` such as `class = "Ableton Live Window Class"`
    // with the title not containing "Ableton"). Not the other way round: a title is narrowed
    // down easily (`title contains " - "`), and a style rule for such titles "except Chrome's"
    // (`class != "Chrome_WidgetWin_1"`) would cover every `ignore` by class. Next to negated or
    // catch-all conditions only it counts neither.
    if narrowed & (Field::Exe.bit() | Field::Path.bit()) != 0 {
        narrowed |= if_named;
    } else if narrowed & Field::Class.bit() != 0 {
        narrowed |= if_named & Field::Title.bit();
    }
    let patterns = conditions.iter().flat_map(|(_, p)| p);
    let cost = Cost {
        conditions: patterns.clone().count(),
        regexes: patterns.clone().filter(|p| matches!(p.op, Op::Regex(_))).count(),
        memory: patterns.map(CompiledPattern::regex_memory).sum(),
    };
    let origin = RuleOrigin { rule: index, window: None };
    let compiled = CompiledRule {
        conditions,
        rule: rule.clone(),
        looks_at,
        narrows: narrowed,
        origin,
        first_only: false,
        group: false,
    };
    Ok((compiled, cost, title))
}

/// The compiled rules of one layer.
///
/// A layer is immutable once it is shared: the community rules are compiled once, on the thread
/// that downloads them, and every [`RuleSet`] built on them (after a reload, a runtime rule, a
/// restart after an internal error) shares the compiled rules instead of compiling them again.
#[derive(Debug, Clone, Default)]
pub struct RuleLayer {
    /// The flat rules: each rule of the layer, followed by its window variants.
    rules: Vec<CompiledRule>,
    /// Number of rules of the layer (`[[rules]]` entries, without their window variants).
    entries: usize,
    has_title_conditions: bool,
    conditions: usize,
    regexes: usize,
    memory: usize,
    /// Executables (lower case, sorted) whose windows the layer does not apply to as a base
    /// layer (see [`Self::set_exempt`]).
    exempt: Vec<String>,
}

impl RuleLayer {
    /// Compiles configured rules (the limits of the configuration: 1 MiB per regular expression).
    pub fn compile(rules: &[Rule]) -> Result<Self, RuleError> {
        let mut layer = Self::default();
        // App groups first: an app's own rule wins over its group wherever the two stand, as a
        // later rule wins over an earlier one. Errors and origins keep the configured index.
        for (index, rule) in rules.iter().enumerate().filter(|(_, r)| !r.apps.is_empty()) {
            layer.push_with(rule, index, None)?;
        }
        for (index, rule) in rules.iter().enumerate().filter(|(_, r)| r.apps.is_empty()) {
            layer.push_with(rule, index, None)?;
        }
        Ok(layer)
    }

    /// Compiles one more configured rule and appends it.
    pub fn push(&mut self, rule: &Rule) -> Result<(), RuleError> {
        self.push_with(rule, self.entries, None)
    }

    /// Compiles one more rule of an untrusted source within `budget` and appends it. A rule that
    /// exceeds a limit of its own is an error with `layer: false` (the caller can skip it); an
    /// error with `layer: true` means the layer is full.
    pub fn push_within(&mut self, rule: &Rule, budget: &Budget) -> Result<(), RuleError> {
        self.push_with(rule, self.entries, Some(budget))
    }

    /// Compiles the rule `index` of its layer and appends it.
    fn push_with(&mut self, rule: &Rule, index: usize, budget: Option<&Budget>) -> Result<(), RuleError> {
        let group = !rule.apps.is_empty();
        if group && (rule.exe.is_some() || rule.class.is_some() || rule.title.is_some() || rule.path.is_some()) {
            return Err(RuleError::GroupWithConditions { index, name: rule_label(rule) });
        }
        if let Some(app) = rule.apps.iter().position(|a| {
            let c = a.conditions();
            c.exe.is_none() && c.class.is_none() && c.title.is_none() && c.path.is_none()
        }) {
            return Err(RuleError::EmptyApp { index, name: rule_label(rule), app });
        }
        // The rule and its window variants are compiled first and appended together: a rule of
        // an untrusted source that is skipped leaves nothing behind.
        let mut members = Vec::with_capacity(1 + rule.windows.len());
        let mut cost = Cost::default();
        let mut title = false;
        let first_only = rule.windows_match == WindowsMatch::First;
        if let Some(w) = rule.windows.iter().position(|v| v.class.is_none() && v.title.is_none() && v.path.is_none()) {
            return Err(RuleError::NoWindowCondition { index, name: variant_label(rule, w) });
        }
        let flats = rule
            .expand()
            .map_err(|TooManyAlternatives| RuleError::TooManyAlternatives { index, name: rule_label(rule) })?;
        for FlatRule { window, rule: flat } in &flats {
            let window = *window;
            let name = window.map_or_else(|| rule_label(rule), |w| variant_label(rule, w));
            let (mut compiled, c, t) = compile_rule(flat, index, name, budget)?;
            compiled.origin.window = window;
            compiled.first_only = window.is_some() && first_only;
            compiled.group = group;
            cost.conditions += c.conditions;
            cost.regexes += c.regexes;
            cost.memory += c.memory;
            title |= t;
            members.push(compiled);
        }
        if let Some(b) = budget {
            let full = |message: String| RuleError::OverBudget { index, name: rule_label(rule), message, layer: true };
            if self.conditions + cost.conditions > b.conditions {
                return Err(full(format!("more than {} conditions in all", b.conditions)));
            }
            if self.regexes + cost.regexes > b.regexes {
                return Err(full(format!("more than {} regular expressions in all", b.regexes)));
            }
            if self.memory + cost.memory > b.compiled_size {
                return Err(full(format!(
                    "the regular expressions need more than {} KiB in all",
                    b.compiled_size / 1024
                )));
            }
        }
        self.conditions += cost.conditions;
        self.regexes += cost.regexes;
        self.memory += cost.memory;
        self.has_title_conditions |= title;
        self.rules.extend(members);
        self.entries += 1;
        Ok(())
    }

    /// Number of flat rules (each rule and each of its window variants, see [`Rule::expand`]).
    #[must_use]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Number of rules (`[[rules]]` entries, without their window variants).
    #[must_use]
    pub const fn entries(&self) -> usize {
        self.entries
    }

    /// Returns `true` if there are no rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Where the flat rule at `index` comes from.
    #[must_use]
    pub fn origin(&self, index: usize) -> Option<RuleOrigin> {
        self.rules.get(index).map(|r| r.origin)
    }

    /// The flat rule at `index` (see [`Rule::expand`]).
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Rule> {
        self.rules.get(index).map(|r| &r.rule)
    }

    /// The flat rules, in order (see [`Rule::expand`]).
    pub fn rules(&self) -> impl ExactSizeIterator<Item = &Rule> {
        self.rules.iter().map(|r| &r.rule)
    }

    /// Whether the rule at `index` matches the window (its conditions only; see also
    /// [`Self::applies_to`]).
    #[must_use]
    pub fn matches(&self, index: usize, w: &WindowInfo) -> bool {
        self.rules.get(index).is_some_and(|r| r.matches(w, &Lowered::new(w)))
    }

    /// Exempts the windows of these executables (compared case-insensitively) from the layer:
    /// as the base layer of a [`RuleSet`], none of its rules applies to them. The community
    /// rules' `exclude` uses it, so that an excluded application is also left alone by rules of
    /// other entries that only look at the class or title.
    pub fn set_exempt<S: AsRef<str>>(&mut self, executables: impl IntoIterator<Item = S>) {
        let mut exempt: Vec<String> = executables.into_iter().map(|e| e.as_ref().trim().to_lowercase()).collect();
        exempt.retain(|e| !e.is_empty());
        exempt.sort();
        exempt.dedup();
        self.exempt = exempt;
    }

    /// The exempt executables, in lower case and sorted (see [`Self::set_exempt`]).
    #[must_use]
    pub fn exempt(&self) -> &[String] {
        &self.exempt
    }

    /// Whether the layer applies to the window: its executable is not exempt.
    #[must_use]
    pub fn applies_to(&self, w: &WindowInfo) -> bool {
        self.exempt.is_empty() || self.applies_to_lowered(&w.exe.to_lowercase())
    }

    fn applies_to_lowered(&self, exe: &str) -> bool {
        self.exempt.is_empty() || self.exempt.binary_search_by(|e| e.as_str().cmp(exe)).is_err()
    }

    /// Whether any rule looks at window titles.
    #[must_use]
    pub const fn has_title_conditions(&self) -> bool {
        self.has_title_conditions
    }

    /// Number of conditions of all rules.
    #[must_use]
    pub const fn conditions(&self) -> usize {
        self.conditions
    }

    /// Number of regular expressions of all rules.
    #[must_use]
    pub const fn regexes(&self) -> usize {
        self.regexes
    }

    /// Heap memory of the compiled regular expressions (bytes; the matching caches come on top,
    /// at most [`Budget::regex_dfa_size`] each).
    #[must_use]
    pub const fn regex_memory(&self) -> usize {
        self.memory
    }
}

/// The merged result of all rules matching a window.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleOutcome {
    /// How the window is managed (`None` uses the default heuristics).
    pub action: Option<RuleAction>,
    /// A matching rule of any layer says `action = "manage"`: the window is managed even if the
    /// heuristics would not, unless the action is `ignore`. Whether it floats or is tiled follows
    /// [`Self::action`] (see [`classify`]).
    pub forced: bool,
    /// Workspace the window is placed on.
    pub workspace: Option<WorkspaceRef>,
    /// Monitor the window is placed on.
    pub monitor: Option<MonitorRef>,
    /// When the placement is applied.
    pub enforce: Enforce,
    /// Preferred container index within the layout (0 = main position).
    pub slot: Option<usize>,
    /// Stack group of the window (see [`Rule::stack`]), without surrounding spaces.
    pub stack: Option<String>,
    /// Fixed geometry for floating windows.
    pub geometry: Option<Geometry>,
    /// Keep the window visible on every workspace of its monitor.
    pub sticky: bool,
    /// Send the window to the scratchpad when it is managed.
    pub scratchpad: bool,
    /// Switch to the target workspace when the window opens there.
    pub follow: bool,
    /// Allow unfocused-window transparency (default `true`).
    pub transparency: bool,
    /// Draw focus borders (default `true`).
    pub border: bool,
    /// Keep the title bar (default `true`).
    pub titlebar: bool,
    /// Keep the window always on top (`Some(true)`) or not (`Some(false)`); `None` leaves it to
    /// the application.
    pub always_on_top: Option<bool>,
    /// Accumulated compatibility options of all matching rules.
    pub options: Vec<RuleOption>,
    /// Indices of the rules that matched, in order.
    pub matched: Vec<usize>,
}

impl Default for RuleOutcome {
    fn default() -> Self {
        Self {
            action: None,
            forced: false,
            workspace: None,
            monitor: None,
            enforce: Enforce::Initial,
            slot: None,
            stack: None,
            geometry: None,
            sticky: false,
            scratchpad: false,
            follow: false,
            transparency: true,
            border: true,
            titlebar: true,
            always_on_top: None,
            options: Vec::new(),
            matched: Vec::new(),
        }
    }
}

impl RuleOutcome {
    /// Returns `true` if a matching rule set the option.
    #[must_use]
    pub fn has_option(&self, o: RuleOption) -> bool {
        self.options.contains(&o)
    }

    /// Whether the rule places the window somewhere specific.
    #[must_use]
    pub const fn has_placement(&self) -> bool {
        self.workspace.is_some() || self.monitor.is_some()
    }
}

/// How the action of a window was decided across the layers ([`RuleSet::decide`]). Rules are
/// named by their index as in [`RuleOutcome::matched`] (the base layer comes first).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    /// The action ([`RuleOutcome::action`]).
    pub action: Option<RuleAction>,
    /// What the base layer decides on its own.
    pub base: Option<RuleAction>,
    /// The configured rule whose action applies, or the one that lifted the base layer's
    /// `ignore` (`None`: the configured rules decide nothing).
    pub by: Option<usize>,
    /// Why the window stays ignored although configured rules want it managed: pairs of a
    /// base-layer `ignore` and a configured rule that wants the window managed but does not
    /// cover it. Empty unless the base layer's `ignore` keeps the window ignored that way.
    pub kept: Vec<(usize, usize)>,
}

/// A compiled, ready to evaluate set of rules.
///
/// A set can have a *base layer* ([`RuleSet::with_base`]): rules below the configured ones, such
/// as the community rules. Within each layer the rules merge as described at
/// [`RuleSet::evaluate`]; across layers the configured rules win: an action they set replaces the
/// base layer's action, and a configured rule that only makes sense for a managed window (see
/// [`Rule::implies_management`]) lifts the base layer's `ignore`. A base-layer `ignore` gives way
/// only to a configured rule that covers it ([`Rule::covers`]): the base layer's `ignore`s for
/// some windows of an application (its dialogs, say) stay in force when your rules place the
/// application. Once a configured rule lifted it, the actions of all matching configured rules
/// apply as usual, whatever their order. The base layer does not apply to the windows of its
/// exempt executables ([`RuleLayer::set_exempt`]).
#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    /// The base layer (shared, compiled once).
    base: Arc<RuleLayer>,
    /// The configured rules, then the runtime rules.
    upper: RuleLayer,
}

impl RuleSet {
    /// Compiles the rules, validating patterns and regular expressions.
    pub fn compile(rules: &[Rule]) -> Result<Self, RuleError> {
        Self::with_base(Arc::default(), rules)
    }

    /// Compiles a base layer (`base`, e.g. the community rules) followed by the configured
    /// `rules`, which take precedence over it. Errors name the index within the layer.
    pub fn compile_layered(base: &[Rule], rules: &[Rule]) -> Result<Self, RuleError> {
        Self::with_base(Arc::new(RuleLayer::compile(base)?), rules)
    }

    /// Compiles the configured `rules` above an already compiled base layer.
    pub fn with_base(base: Arc<RuleLayer>, rules: &[Rule]) -> Result<Self, RuleError> {
        Ok(Self { base, upper: RuleLayer::compile(rules)? })
    }

    /// The base layer.
    #[must_use]
    pub const fn base(&self) -> &Arc<RuleLayer> {
        &self.base
    }

    /// Number of rules of the base layer.
    #[must_use]
    pub fn base_len(&self) -> usize {
        self.base.len()
    }

    /// Compiles one more rule and appends it (it is evaluated after all others).
    pub fn push(&mut self, rule: &Rule) -> Result<(), RuleError> {
        self.upper.push(rule)
    }

    /// Number of rules.
    #[must_use]
    pub fn len(&self) -> usize {
        self.base.len() + self.upper.len()
    }

    /// Returns `true` if there are no rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.base.is_empty() && self.upper.is_empty()
    }

    /// The rule at `index` (the base layer comes first).
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Rule> {
        match index.checked_sub(self.base.len()) {
            None => self.base.get(index),
            Some(i) => self.upper.get(i),
        }
    }

    /// Whether any rule looks at window titles (title changes then require re-evaluation).
    #[must_use]
    pub fn has_title_conditions(&self) -> bool {
        self.base.has_title_conditions() || self.upper.has_title_conditions()
    }

    /// Splits [`RuleOutcome::matched`] by layer: indices into the base layer and indices into the
    /// configured rules (followed by the runtime rules).
    #[must_use]
    pub fn matched_by_layer(&self, matched: &[usize]) -> (Vec<usize>, Vec<usize>) {
        let base = self.base.len();
        let (lower, upper): (Vec<usize>, Vec<usize>) = matched.iter().partition(|&&i| i < base);
        (lower, upper.into_iter().map(|i| i - base).collect())
    }

    /// Evaluates all rules against a window and merges the matching ones. Later rules override
    /// earlier ones for every attribute they set, except that an `ignore` action always wins
    /// within its layer (but not over a later window variant of the same rule, see
    /// [`Self::decide`]); options are accumulated. Of the window variants of a rule with
    /// `windows_match = "first"` only the first matching one applies. Across layers, an action of a configured rule
    /// replaces the base layer's action, and a configured rule that implies management (see
    /// [`Rule::implies_management`]) lifts the base layer's `ignore`. A base-layer `ignore` is
    /// replaced or lifted only if a configured rule that wants the window managed covers every
    /// base-layer `ignore` that matched ([`Rule::covers`]); the actions of the configured rules
    /// then apply in their order, also those of rules before it. An `ignore` of the configured
    /// rules always wins. See [`Self::decide`].
    #[must_use]
    pub fn evaluate(&self, w: &WindowInfo) -> RuleOutcome {
        self.evaluate_from(w, 0, RuleOutcome::default())
    }

    /// Continues an evaluation: merges the rules from index `start` on into `out` (the outcome
    /// of the rules before `start`). Used when rules are appended.
    #[must_use]
    pub fn evaluate_from(&self, w: &WindowInfo, start: usize, mut out: RuleOutcome) -> RuleOutcome {
        if self.len() <= start {
            return out;
        }
        let base_len = self.base.len();
        let lowered = Lowered::new(w);
        // The base layer does not apply to the windows of its exempt executables.
        let start =
            if start < base_len && !self.base.applies_to_lowered(lowered.get(Field::Exe)) { base_len } else { start };
        // The rule whose window variant applied last, with `windows_match = "first"`: its other
        // variants do not apply (a rule and its variants are next to each other).
        let mut first_applied: Option<(bool, usize)> = None;
        for (i, r) in self.base.rules.iter().chain(&self.upper.rules).enumerate().skip(start) {
            let key = (i < base_len, r.origin.rule);
            if r.first_only && first_applied == Some(key) {
                continue;
            }
            if !r.matches(w, &lowered) {
                continue;
            }
            if r.first_only {
                first_applied = Some(key);
            }
            let rule = &r.rule;
            out.matched.push(i);
            if rule.workspace.is_some() {
                out.workspace.clone_from(&rule.workspace);
            }
            if rule.monitor.is_some() {
                out.monitor.clone_from(&rule.monitor);
            }
            if rule.workspace.is_some() || rule.monitor.is_some() {
                out.enforce = rule.enforce;
            }
            if rule.slot.is_some() {
                out.slot = rule.slot;
            }
            if let Some(g) = rule.stack_group() {
                out.stack = Some(g.to_owned());
            }
            if rule.geometry.is_some() {
                out.geometry.clone_from(&rule.geometry);
            }
            if let Some(s) = rule.sticky {
                out.sticky = s;
            }
            if let Some(s) = rule.scratchpad {
                out.scratchpad = s;
            }
            if let Some(f) = rule.follow {
                out.follow = f;
            }
            if let Some(t) = rule.transparency {
                out.transparency = t;
            }
            if let Some(b) = rule.border {
                out.border = b;
            }
            if let Some(t) = rule.titlebar {
                out.titlebar = t;
            }
            if rule.always_on_top.is_some() {
                out.always_on_top = rule.always_on_top;
            }
            for o in &rule.options {
                if !out.options.contains(o) {
                    out.options.push(*o);
                }
            }
        }
        // The action depends on all matching rules (whether a base `ignore` is lifted does not
        // depend on the order of the configured rules): decided from the whole list.
        out.action = self.decision(&out.matched, false).action;
        out.forced = self
            .applied_actions(&out.matched)
            .any(|(i, _)| self.compiled(i).is_some_and(|r| r.rule.action == Some(RuleAction::Manage)));
        out
    }

    /// The matched rules (indices as in [`RuleOutcome::matched`]) whose action applies, with
    /// their action (`float` for a `geometry`, `sticky` or `scratchpad`): every one that sets an
    /// action, except one that a later matched member of the same rule overrides (a window
    /// variant replaces the action of its rule and of the variants before it) and, for a rule of
    /// an app group, one that a later single-app rule overrides (an app's own rule wins over its
    /// group).
    fn applied_actions<'a>(&'a self, matched: &'a [usize]) -> impl Iterator<Item = (usize, RuleAction)> + 'a {
        let base_len = self.base.len();
        matched.iter().enumerate().filter_map(move |(k, &i)| {
            let r = self.compiled(i)?;
            let action = r.rule.effective_action()?;
            // A later member of the same rule (a window variant), or for a rule of an app group a
            // later single-app rule, that sets an action replaces this one's, also an `ignore`.
            let overridden = matched[k + 1..].iter().any(|&j| {
                (j < base_len) == (i < base_len)
                    && self.compiled(j).is_some_and(|o| {
                        (o.same_rule(r) || (r.group && !o.group)) && o.rule.effective_action().is_some()
                    })
            });
            (!overridden).then_some((i, action))
        })
    }

    /// Where the flat rule at `index` (as in [`RuleOutcome::matched`]) comes from, and whether it
    /// is a rule of the base layer.
    #[must_use]
    pub fn origin(&self, index: usize) -> Option<(bool, RuleOrigin)> {
        match index.checked_sub(self.base.len()) {
            None => self.base.origin(index).map(|o| (true, o)),
            Some(i) => self.upper.origin(i).map(|o| (false, o)),
        }
    }

    /// How the action of a window is decided, from the rules that matched it
    /// ([`RuleOutcome::matched`]):
    ///
    /// * Within a layer, a rule's action (`float` for a `geometry`, `sticky` or `scratchpad`) replaces
    ///   the actions of the rules before it, except that `ignore` always wins. Within one rule
    ///   and its window variants ([`Rule::windows`]) the last one that sets an action decides,
    ///   also over an `ignore` of the rule.
    /// * An `ignore` of the configured rules wins.
    /// * Without a base-layer `ignore`, an action of the configured rules replaces the base
    ///   layer's action.
    /// * A base-layer `ignore` is lifted if a matching configured rule that wants the window
    ///   managed ([`Rule::wants_management`]) covers every base-layer `ignore` that matched
    ///   ([`Rule::covers`]). Then the action of the configured rules applies (none: the
    ///   heuristics decide); otherwise the window stays ignored, and [`Decision::kept`] says
    ///   which configured rules wanted it managed and which `ignore`s they do not cover.
    #[must_use]
    pub fn decide(&self, matched: &[usize]) -> Decision {
        self.decision(matched, true)
    }

    /// See [`Self::decide`]; `detail`: fill [`Decision::kept`].
    fn decision(&self, matched: &[usize], detail: bool) -> Decision {
        let base_len = self.base.len();
        let mut d = Decision::default();
        let mut upper = None;
        for (i, a) in self.applied_actions(matched) {
            if i < base_len {
                if d.base != Some(RuleAction::Ignore) {
                    d.base = Some(a);
                }
            } else if upper != Some(RuleAction::Ignore) {
                upper = Some(a);
                d.by = Some(i);
            }
        }
        if upper == Some(RuleAction::Ignore) || d.base != Some(RuleAction::Ignore) {
            d.action = upper.or(d.base);
            return d;
        }
        // A base-layer `ignore` and no configured one: is it lifted?
        let mut lifting = None;
        for &u in matched.iter().filter(|&&i| i >= base_len) {
            let Some(rule) = self.compiled(u).filter(|r| r.rule.wants_management()) else { continue };
            let mut uncovered = matched
                .iter()
                .filter(|&&k| {
                    self.base.rules.get(k).is_some_and(|b| b.rule.action == Some(RuleAction::Ignore) && !rule.covers(b))
                })
                .peekable();
            if uncovered.peek().is_none() {
                lifting = Some(u);
                if !detail {
                    break;
                }
            } else if detail {
                d.kept.extend(uncovered.map(|&k| (k, u)));
            }
        }
        match lifting {
            Some(u) => {
                d.action = upper;
                d.by = d.by.or(Some(u));
                d.kept.clear();
            }
            None => {
                d.action = Some(RuleAction::Ignore);
                d.by = None;
            }
        }
        d
    }

    /// The compiled rule at `index` (the base layer comes first).
    fn compiled(&self, index: usize) -> Option<&CompiledRule> {
        match index.checked_sub(self.base.len()) {
            None => self.base.rules.get(index),
            Some(i) => self.upper.rules.get(i),
        }
    }

    /// Whether the rule at `index` (as in [`RuleOutcome::matched`]) narrows the property down,
    /// as [`Rule::covers`] counts it (for `exe` and `path`: it names the application). Always
    /// `false` for a rule of a base layer compiled within a [`Budget`] (it never covers others).
    #[must_use]
    pub fn narrows(&self, index: usize, field: Field) -> bool {
        self.compiled(index).is_some_and(|r| r.narrows & field.bit() != 0)
    }

    /// Whether the configured rule `rule` covers the base-layer rule `base` (indices as in
    /// [`RuleOutcome::matched`]; see [`Rule::covers`]). `false` if the indices are not a
    /// configured and a base-layer rule.
    #[must_use]
    pub fn covers(&self, rule: usize, base: usize) -> bool {
        rule >= self.base.len()
            && matches!((self.compiled(rule), self.base.rules.get(base)), (Some(r), Some(b)) if r.covers(b))
    }

    /// The properties the base-layer rule `base` looks at that the configured rule `rule` does
    /// not narrow down (indices as in [`RuleOutcome::matched`]; see [`Rule::covers`]). Empty
    /// if it covers it, or if the indices are not a configured and a base-layer rule.
    #[must_use]
    pub fn missing_coverage(&self, rule: usize, base: usize) -> Vec<Field> {
        if rule < self.base.len() {
            return Vec::new();
        }
        match (self.compiled(rule), self.base.rules.get(base)) {
            (Some(r), Some(b)) => r.missing(b),
            _ => Vec::new(),
        }
    }

    /// Whether the rule at `index` (the base layer comes first) matches the window (its
    /// conditions only).
    #[must_use]
    pub fn matches(&self, index: usize, w: &WindowInfo) -> bool {
        match index.checked_sub(self.base.len()) {
            None => self.base.matches(index, w),
            Some(i) => self.upper.matches(i, w),
        }
    }

    /// The same configured rules above another base layer (not compiled again: the compiled
    /// rules are shared).
    #[must_use]
    pub fn rebased(&self, base: Arc<RuleLayer>) -> Self {
        Self { base, upper: self.upper.clone() }
    }
}

fn flatten(
    m: &Matcher,
    field: Field,
    index: usize,
    name: &str,
    limits: RegexLimits,
    out: &mut Vec<CompiledPattern>,
) -> Result<(), RuleError> {
    match m {
        Matcher::Equals(s) => {
            check_len(s, field, index, name, limits)?;
            out.push(CompiledPattern { op: Op::Equals(s.to_lowercase()), negate: false, case_sensitive: false });
        }
        Matcher::Pattern(p) => out.push(compile_pattern(p, field, index, name, limits)?),
        Matcher::All(list) => {
            if list.is_empty() {
                return Err(RuleError::EmptyList { index, name: name.to_owned(), field: field.name() });
            }
            for m in list {
                flatten(m, field, index, name, limits, out)?;
            }
        }
        // Flat rules have no alternatives: `Rule::expand` turns them into rules of their own.
        // A rule compiled without expanding it (`Rule::covers`) does not compile with them.
        Matcher::Any(_) => return Err(RuleError::InvalidPattern { index, name: name.to_owned(), field: field.name() }),
    }
    Ok(())
}

/// Rules of an untrusted source: a string or regular expression longer than the budget allows
/// is an error.
fn check_len(value: &str, field: Field, index: usize, name: &str, limits: RegexLimits) -> Result<(), RuleError> {
    match limits.pattern_len {
        Some(max) if value.len() > max => Err(RuleError::OverBudget {
            index,
            name: name.to_owned(),
            message: format!("a {} condition of {} bytes (at most {max} are accepted)", field.name(), value.len()),
            layer: false,
        }),
        _ => Ok(()),
    }
}

fn compile_pattern(
    p: &Pattern,
    field: Field,
    index: usize,
    name: &str,
    limits: RegexLimits,
) -> Result<CompiledPattern, RuleError> {
    let set = [&p.equals, &p.contains, &p.starts_with, &p.ends_with, &p.regex].iter().filter(|o| o.is_some()).count();
    if set != 1 {
        return Err(RuleError::InvalidPattern { index, name: name.to_owned(), field: field.name() });
    }
    let norm = |s: &String| -> Result<String, RuleError> {
        check_len(s, field, index, name, limits)?;
        Ok(if p.case_sensitive { s.clone() } else { s.to_lowercase() })
    };
    let op = if let Some(s) = &p.equals {
        Op::Equals(norm(s)?)
    } else if let Some(s) = &p.contains {
        Op::Contains(norm(s)?)
    } else if let Some(s) = &p.starts_with {
        Op::StartsWith(norm(s)?)
    } else if let Some(s) = &p.ends_with {
        Op::EndsWith(norm(s)?)
    } else if let Some(r) = &p.regex {
        check_len(r, field, index, name, limits)?;
        let re = build_regex(r, p.case_sensitive, limits).map_err(|message| RuleError::InvalidRegex {
            index,
            name: name.to_owned(),
            field: field.name(),
            message,
        })?;
        Op::Regex(re)
    } else {
        return Err(RuleError::InvalidPattern { index, name: name.to_owned(), field: field.name() });
    };
    Ok(CompiledPattern { op, negate: p.negate, case_sensitive: p.case_sensitive })
}

/// How the window manager should treat a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eligibility {
    /// Do not manage the window; the string gives the reason (for logs).
    Ignore(&'static str),
    /// Manage the window as a tiled window.
    Tile,
    /// Manage the window as a floating window.
    Float,
}

/// Heuristic knobs used by [`classify`].
#[derive(Debug, Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct ClassifyOptions {
    /// Float every new window unless a rule says otherwise (komorebi `float_override`).
    pub float_override: bool,
    /// Float windows without a resizable frame.
    pub float_non_resizable: bool,
    /// The window manager runs elevated and can manage elevated windows.
    pub elevated: bool,
    /// The window was explicitly requested to be managed (the `manage` command).
    pub forced: bool,
}

/// Window classes of drag images, never managed: the shell's drag-image manager
/// (`CLSID_DragDropHelper`, `IDragSourceHelper`) shows the image of an OLE drag in a layered window
/// of this class. Chromium and Electron set their drag images through it
/// (`ui::OSExchangeDataProviderWin::SetDragImage`), VS Code's tab drags among them.
const DRAG_IMAGE_CLASSES: [&str; 1] = ["SysDragImage"];

/// Windows narrower or lower than this (pixels) are not managed: nothing to arrange.
const MIN_WINDOW_SIZE: i32 = 8;

/// Why a window is never managed, also not by a `manage` rule or the `manage` command: clicks go
/// through it (overlays, drag images), it is the drag image of the shell, or it is too small to
/// arrange. Tessera must not move such windows or put them into a stack (an application's drag
/// image appears and goes away many times during a drag).
#[must_use]
pub fn never_managed(w: &WindowInfo) -> Option<&'static str> {
    if w.flags.transparent {
        return Some("click-through window (WS_EX_TRANSPARENT)");
    }
    if DRAG_IMAGE_CLASSES.iter().any(|c| w.class.eq_ignore_ascii_case(c)) {
        return Some("drag image");
    }
    if w.rect != crate::geometry::Rect::default() && (w.rect.width < MIN_WINDOW_SIZE || w.rect.height < MIN_WINDOW_SIZE)
    {
        return Some("too small");
    }
    None
}

/// Decides whether and how a window is managed, combining rule results and heuristics.
#[must_use]
pub fn classify(w: &WindowInfo, outcome: &RuleOutcome, opts: ClassifyOptions) -> Eligibility {
    if outcome.action == Some(RuleAction::Ignore) {
        return Eligibility::Ignore("ignore rule");
    }
    if is_system_window(w) {
        return Eligibility::Ignore("system window");
    }
    if w.flags.child {
        return Eligibility::Ignore("child window");
    }
    if w.flags.elevated && !opts.elevated {
        return Eligibility::Ignore("elevated window (run Tessera elevated to manage it)");
    }
    if w.flags.cloaked {
        return Eligibility::Ignore("cloaked");
    }
    if !w.flags.visible && !opts.forced {
        return Eligibility::Ignore("not visible");
    }
    if w.flags.minimized && !opts.forced {
        // Managed once it is restored (a restore event re-evaluates it).
        return Eligibility::Ignore("minimized");
    }
    if let Some(reason) = never_managed(w) {
        return Eligibility::Ignore(reason);
    }
    // `float` and `tile` decide how a window is managed, not whether: popups, menus, drag images
    // and notifications of an application with an `exe`-wide rule stay with the heuristics
    // (ignored). Only a matching `manage` rule (of any layer, wherever it comes) and the `manage`
    // command take a window the heuristics would ignore; how it is managed follows the action,
    // like komorebi's `manage_rules` with `floating_applications`.
    let forced = outcome.forced || opts.forced || outcome.action == Some(RuleAction::Manage);
    // `manage` with a geometry, sticky or in the scratchpad: managed in any case, as a floating
    // window.
    let floating = match outcome.action {
        Some(RuleAction::Float) => true,
        Some(RuleAction::Manage) => outcome.geometry.is_some() || outcome.sticky || outcome.scratchpad,
        _ => false,
    };
    if !forced {
        if w.title.trim().is_empty() {
            return Eligibility::Ignore("no title");
        }
        if w.flags.tool_window && !w.flags.app_window {
            return Eligibility::Ignore("tool window");
        }
        if w.flags.no_activate {
            return Eligibility::Ignore("no-activate window");
        }
        if w.flags.owned && !w.flags.app_window {
            return Eligibility::Ignore("owned window (dialog)");
        }
        if !w.flags.caption && !w.flags.resizable {
            return Eligibility::Ignore("no caption and not resizable");
        }
        if w.flags.layered && !outcome.has_option(RuleOption::Layered) {
            return Eligibility::Ignore("layered window");
        }
        // `tile` tiles what the heuristics would float (dialogs, non-resizable windows).
        let tile = outcome.action == Some(RuleAction::Tile);
        if !tile && (w.flags.dialog_frame || w.class == "#32770") {
            return Eligibility::Float;
        }
        if !tile && opts.float_non_resizable && !w.flags.resizable {
            return Eligibility::Float;
        }
    }
    if floating {
        return Eligibility::Float;
    }
    if opts.float_override && outcome.action.is_none() {
        return Eligibility::Float;
    }
    Eligibility::Tile
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::WindowFlags;

    fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
        WindowInfo {
            exe: exe.into(),
            class: class.into(),
            title: title.into(),
            path: format!("C:\\Program Files\\{exe}"),
            flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
            ..WindowInfo::default()
        }
    }

    fn rules(toml_like: Vec<Rule>) -> RuleSet {
        RuleSet::compile(&toml_like).unwrap()
    }

    #[test]
    fn equals_is_case_insensitive() {
        let rs = rules(vec![Rule {
            exe: Some(Matcher::Equals("Spotify.exe".into())),
            workspace: Some(WorkspaceRef::Name("music".into())),
            ..Rule::default()
        }]);
        let o = rs.evaluate(&win("spotify.EXE", "Chrome_WidgetWin_1", "Spotify"));
        assert_eq!(o.workspace, Some(WorkspaceRef::Name("music".into())));
        assert_eq!(o.matched, vec![0]);
        assert!(rs.evaluate(&win("firefox.exe", "x", "y")).matched.is_empty());
    }

    #[test]
    fn patterns_and_negation() {
        let rs = rules(vec![Rule {
            title: Some(Matcher::All(vec![
                Matcher::Pattern(Pattern { contains: Some("picture".into()), ..Pattern::default() }),
                Matcher::Pattern(Pattern { starts_with: Some("Mozilla".into()), negate: true, ..Pattern::default() }),
            ])),
            action: Some(RuleAction::Float),
            ..Rule::default()
        }]);
        assert_eq!(rs.evaluate(&win("a.exe", "c", "Picture-in-Picture")).action, Some(RuleAction::Float));
        assert_eq!(rs.evaluate(&win("a.exe", "c", "Mozilla Picture")).action, None);
        assert!(rs.has_title_conditions());
    }

    #[test]
    fn regex_and_case_sensitivity() {
        let rs = rules(vec![Rule {
            class: Some(Matcher::Pattern(Pattern {
                regex: Some("^chrome_widgetwin_\\d$".into()),
                ..Pattern::default()
            })),
            action: Some(RuleAction::Tile),
            ..Rule::default()
        }]);
        assert_eq!(rs.evaluate(&win("a", "Chrome_WidgetWin_1", "t")).action, Some(RuleAction::Tile));
        let cs = rules(vec![Rule {
            title: Some(Matcher::Pattern(Pattern {
                equals: Some("ABC".into()),
                case_sensitive: true,
                ..Pattern::default()
            })),
            action: Some(RuleAction::Ignore),
            ..Rule::default()
        }]);
        assert_eq!(cs.evaluate(&win("a", "c", "abc")).action, None);
        assert_eq!(cs.evaluate(&win("a", "c", "ABC")).action, Some(RuleAction::Ignore));
    }

    #[test]
    fn later_rules_override() {
        let rs = rules(vec![
            Rule {
                exe: Some(Matcher::Equals("a.exe".into())),
                workspace: Some(WorkspaceRef::Index(1)),
                ..Rule::default()
            },
            Rule {
                exe: Some(Matcher::Equals("a.exe".into())),
                workspace: Some(WorkspaceRef::Index(3)),
                enforce: Enforce::Always,
                options: vec![RuleOption::SlowStart],
                ..Rule::default()
            },
        ]);
        let o = rs.evaluate(&win("a.exe", "c", "t"));
        assert_eq!(o.workspace, Some(WorkspaceRef::Index(3)));
        assert_eq!(o.enforce, Enforce::Always);
        assert!(o.has_option(RuleOption::SlowStart));
        assert_eq!(o.matched, vec![0, 1]);
    }

    #[test]
    fn ignore_always_wins() {
        let rs = rules(vec![
            Rule { exe: Some(Matcher::Equals("a.exe".into())), action: Some(RuleAction::Ignore), ..Rule::default() },
            Rule { exe: Some(Matcher::Equals("a.exe".into())), action: Some(RuleAction::Float), ..Rule::default() },
        ]);
        assert_eq!(rs.evaluate(&win("a.exe", "c", "t")).action, Some(RuleAction::Ignore));
    }

    #[test]
    fn geometry_implies_float() {
        let rs = rules(vec![Rule {
            exe: Some(Matcher::Equals("calc.exe".into())),
            geometry: Some(Geometry { x: None, y: None, width: Length::Percent(50.0), height: Length::Px(400) }),
            ..Rule::default()
        }]);
        let o = rs.evaluate(&win("calc.exe", "c", "t"));
        assert_eq!(o.action, Some(RuleAction::Float));
        let g = o.geometry.unwrap().resolve(Rect::new(0, 0, 1000, 1000));
        assert_eq!(g, Rect::new(250, 300, 500, 400));
    }

    #[test]
    fn invalid_rules_rejected() {
        assert!(matches!(RuleSet::compile(&[Rule::default()]), Err(RuleError::NoCondition { .. })));
        let bad = Rule { exe: Some(Matcher::Pattern(Pattern::default())), ..Rule::default() };
        assert!(matches!(RuleSet::compile(&[bad]), Err(RuleError::InvalidPattern { .. })));
        let two = Rule {
            exe: Some(Matcher::Pattern(Pattern {
                equals: Some("a".into()),
                contains: Some("b".into()),
                ..Pattern::default()
            })),
            ..Rule::default()
        };
        assert!(matches!(RuleSet::compile(&[two]), Err(RuleError::InvalidPattern { .. })));
        let re = Rule {
            exe: Some(Matcher::Pattern(Pattern { regex: Some("(".into()), ..Pattern::default() })),
            ..Rule::default()
        };
        assert!(matches!(RuleSet::compile(&[re]), Err(RuleError::InvalidRegex { .. })));
        let empty = Rule { exe: Some(Matcher::All(vec![])), ..Rule::default() };
        assert!(matches!(RuleSet::compile(&[empty]), Err(RuleError::EmptyList { .. })));
    }

    #[test]
    fn length_parsing() {
        assert_eq!("50%".parse::<Length>().unwrap(), Length::Percent(50.0));
        assert_eq!("120px".parse::<Length>().unwrap(), Length::ExplicitPx(120));
        assert_eq!(Length::ExplicitPx(120).resolve(400), 120);
        assert_eq!(Length::ExplicitPx(120).to_string(), "120px");
        assert_eq!(serde_json::to_string(&Length::ExplicitPx(120)).unwrap(), "\"120px\"");
        assert_eq!("-5".parse::<Length>().unwrap(), Length::Px(-5));
        assert!("abc".parse::<Length>().is_err());
        assert!("NaN%".parse::<Length>().is_err());
        let l: Length = serde_json::from_str("\"25%\"").unwrap();
        assert_eq!(l.resolve(400), 100);
        let l: Length = serde_json::from_str("300").unwrap();
        assert_eq!(l, Length::Px(300));
    }

    #[test]
    fn classification() {
        let o = RuleOutcome::default();
        let opts = ClassifyOptions { float_non_resizable: true, ..ClassifyOptions::default() };
        assert_eq!(classify(&win("a.exe", "App", "Title"), &o, opts), Eligibility::Tile);

        let mut tool = win("a.exe", "App", "Title");
        tool.flags.tool_window = true;
        assert!(matches!(classify(&tool, &o, opts), Eligibility::Ignore(_)));

        let mut dialog = win("a.exe", "#32770", "Save as");
        dialog.flags.resizable = false;
        assert_eq!(classify(&dialog, &o, opts), Eligibility::Float);

        let mut owned = win("a.exe", "App", "Child dialog");
        owned.flags.owned = true;
        assert!(matches!(classify(&owned, &o, opts), Eligibility::Ignore(_)));

        let untitled = win("a.exe", "App", "  ");
        assert!(matches!(classify(&untitled, &o, opts), Eligibility::Ignore(_)));

        let mut layered = win("a.exe", "App", "T");
        layered.flags.layered = true;
        assert!(matches!(classify(&layered, &o, opts), Eligibility::Ignore(_)));
        let allow = RuleOutcome { options: vec![RuleOption::Layered], ..RuleOutcome::default() };
        assert_eq!(classify(&layered, &allow, opts), Eligibility::Tile);

        let manage = RuleOutcome { action: Some(RuleAction::Manage), ..RuleOutcome::default() };
        assert_eq!(classify(&tool, &manage, opts), Eligibility::Tile);

        let ignore = RuleOutcome { action: Some(RuleAction::Ignore), ..RuleOutcome::default() };
        assert!(matches!(classify(&win("a", "b", "c"), &ignore, opts), Eligibility::Ignore(_)));

        let mut elevated = win("a.exe", "App", "Admin");
        elevated.flags.elevated = true;
        assert!(matches!(classify(&elevated, &o, opts), Eligibility::Ignore(_)));
        assert_eq!(classify(&elevated, &o, ClassifyOptions { elevated: true, ..opts }), Eligibility::Tile);

        let fo = ClassifyOptions { float_override: true, ..opts };
        assert_eq!(classify(&win("a", "b", "c"), &o, fo), Eligibility::Float);
        let tile_rule = RuleOutcome { action: Some(RuleAction::Tile), ..RuleOutcome::default() };
        assert_eq!(classify(&win("a", "b", "c"), &tile_rule, fo), Eligibility::Tile);
        // `tile` tiles a dialog the heuristics float, but takes no window they ignore.
        assert_eq!(classify(&dialog, &tile_rule, opts), Eligibility::Tile);
        assert!(matches!(classify(&tool, &tile_rule, opts), Eligibility::Ignore(_)));
        // Never managed, also not when forced: click-through windows, drag images, tiny windows.
        let forced = ClassifyOptions { forced: true, ..opts };
        let mut overlay = win("a.exe", "App", "Overlay");
        overlay.flags.transparent = true;
        let image = win("a.exe", "SysDragImage", "");
        let mut tiny = win("a.exe", "App", "Tiny");
        tiny.rect = crate::geometry::Rect::new(0, 0, 7, 300);
        for w in [&overlay, &image, &tiny] {
            assert!(matches!(classify(w, &manage, forced), Eligibility::Ignore(_)), "{w:?}");
        }
        tiny.rect = crate::geometry::Rect::new(0, 0, 8, 8);
        assert_eq!(classify(&tiny, &o, opts), Eligibility::Tile, "8 x 8 pixels are enough");

        let sys = win("explorer.exe", "Shell_TrayWnd", "");
        assert!(matches!(classify(&sys, &manage, opts), Eligibility::Ignore(_)));
    }

    #[test]
    fn rule_deserializes_from_json() {
        let r: Rule = serde_json::from_str(
            r#"{"exe": "spotify.exe", "title": {"contains": "Premium"}, "workspace": "music", "monitor": 1, "enforce": "always", "slot": 0}"#,
        )
        .unwrap();
        assert_eq!(r.exe, Some(Matcher::Equals("spotify.exe".into())));
        assert_eq!(r.workspace, Some(WorkspaceRef::Name("music".into())));
        assert_eq!(r.monitor, Some(MonitorRef::Index(1)));
        assert!(serde_json::from_str::<Rule>(r#"{"exe": "a", "bogus": 1}"#).is_err());
    }

    fn exe_rule(exe: &str, action: Option<RuleAction>) -> Rule {
        Rule { exe: Some(Matcher::Equals(exe.into())), action, ..Rule::default() }
    }

    #[test]
    fn configured_rules_override_the_base_layer_even_its_ignore() {
        let base = [
            exe_rule("steam.exe", Some(RuleAction::Ignore)),
            Rule { transparency: Some(false), options: vec![RuleOption::Layered], ..exe_rule("steam.exe", None) },
            exe_rule("calc.exe", Some(RuleAction::Float)),
        ];
        let user = [exe_rule("steam.exe", Some(RuleAction::Manage)), exe_rule("other.exe", Some(RuleAction::Ignore))];
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        assert_eq!(rs.base_len(), 3);
        let steam = rs.evaluate(&win("steam.exe", "c", "Steam"));
        assert_eq!(steam.action, Some(RuleAction::Manage), "a user rule wins over a community ignore");
        assert!(!steam.transparency, "attributes the user rule does not set stay");
        assert!(steam.has_option(RuleOption::Layered));
        assert_eq!(rs.evaluate(&win("calc.exe", "c", "Calc")).action, Some(RuleAction::Float));
        // Without the user rule the community ignore wins, as before.
        let rs = RuleSet::compile_layered(&base, &[]).unwrap();
        assert_eq!(rs.evaluate(&win("steam.exe", "c", "Steam")).action, Some(RuleAction::Ignore));
        // A user geometry (implied float) also replaces the community's ignore.
        let geometry = Geometry { x: None, y: None, width: Length::Px(10), height: Length::Px(10) };
        let user = [Rule { geometry: Some(geometry), ..exe_rule("steam.exe", None) }];
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        assert_eq!(rs.evaluate(&win("steam.exe", "c", "Steam")).action, Some(RuleAction::Float));
    }

    #[test]
    fn ignore_still_wins_within_the_configured_layer() {
        let base = [exe_rule("a.exe", Some(RuleAction::Float))];
        let user = [exe_rule("a.exe", Some(RuleAction::Ignore)), exe_rule("a.exe", Some(RuleAction::Manage))];
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        assert_eq!(rs.evaluate(&win("a.exe", "c", "t")).action, Some(RuleAction::Ignore));
        // Also when rules are appended at runtime and evaluated incrementally.
        let mut rs = RuleSet::compile_layered(&base, &user[..1]).unwrap();
        let before = rs.evaluate(&win("a.exe", "c", "t"));
        rs.push(&user[1]).unwrap();
        let after = rs.evaluate_from(&win("a.exe", "c", "t"), 2, before);
        assert_eq!(after.action, Some(RuleAction::Ignore));
        assert_eq!(after, rs.evaluate(&win("a.exe", "c", "t")));
    }

    /// P8-M1: a configured rule that places or styles a window ("implies management") lifts a
    /// community `ignore`; an explicit `ignore` of the configured rules still wins.
    #[test]
    fn configured_rules_that_imply_management_lift_a_base_ignore() {
        let base = [exe_rule("zoom.exe", Some(RuleAction::Ignore)), exe_rule("calc.exe", Some(RuleAction::Float))];
        let placed = |f: fn(&mut Rule)| {
            let mut r = exe_rule("zoom.exe", None);
            f(&mut r);
            r
        };
        let lifting = [
            placed(|r| r.workspace = Some(WorkspaceRef::Name("chat".into()))),
            placed(|r| r.monitor = Some(MonitorRef::Index(1))),
            placed(|r| r.slot = Some(0)),
            placed(|r| r.follow = Some(true)),
            placed(|r| r.border = Some(false)),
            placed(|r| r.transparency = Some(false)),
            placed(|r| r.titlebar = Some(false)),
            placed(|r| r.always_on_top = Some(true)),
            placed(|r| r.always_on_top = Some(false)),
            placed(|r| r.options = vec![RuleOption::Layered]),
        ];
        for user in lifting {
            assert!(user.implies_management(), "{user:?}");
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&user)).unwrap();
            assert_eq!(rs.evaluate(&win("Zoom.exe", "c", "Zoom")).action, None, "{user:?}");
        }
        let neutral = placed(|r| r.options = vec![RuleOption::TrayAndMultiWindow]);
        assert!(!neutral.implies_management());
        let rs = RuleSet::compile_layered(&base, &[neutral]).unwrap();
        assert_eq!(rs.evaluate(&win("zoom.exe", "c", "t")).action, Some(RuleAction::Ignore));
        // A placement does not change a community float, and a configured ignore still wins.
        let rs =
            RuleSet::compile_layered(&base, &[placed(|r| r.exe = Some(Matcher::Equals("calc.exe".into())))]).unwrap();
        assert_eq!(rs.evaluate(&win("calc.exe", "c", "t")).action, Some(RuleAction::Float));
        let user = [exe_rule("zoom.exe", Some(RuleAction::Ignore)), placed(|r| r.slot = Some(1))];
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        assert_eq!(rs.evaluate(&win("zoom.exe", "c", "t")).action, Some(RuleAction::Ignore));
        // The same within one layer: a placement rule does not lift an ignore of its own layer.
        let rs =
            RuleSet::compile(&[exe_rule("zoom.exe", Some(RuleAction::Ignore)), placed(|r| r.slot = Some(1))]).unwrap();
        assert_eq!(rs.evaluate(&win("zoom.exe", "c", "t")).action, Some(RuleAction::Ignore));
        assert_eq!(rs.matched_by_layer(&[0, 1]), (vec![], vec![0, 1]));
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        assert_eq!(rs.matched_by_layer(&[0, 2, 3]), (vec![0], vec![0, 1]));
        assert_eq!(rs.get(3), Some(&user[1]));
    }

    fn equals(v: &str) -> Option<Matcher> {
        Some(Matcher::Equals(v.into()))
    }

    fn pattern(f: impl FnOnce(&mut Pattern)) -> Option<Matcher> {
        let mut p = Pattern::default();
        f(&mut p);
        Some(Matcher::Pattern(p))
    }

    #[test]
    fn covers_compares_the_properties_rules_look_at() {
        let rule = |exe: bool, class: bool, title: bool, path: bool| Rule {
            exe: if exe { equals("a.exe") } else { None },
            class: if class { equals("c") } else { None },
            title: if title { equals("t") } else { None },
            path: if path { equals(r"C:\a.exe") } else { None },
            ..Rule::default()
        };
        let app = rule(true, false, false, false);
        let dialogs = rule(true, true, false, false);
        let class_only = rule(false, true, false, false);
        assert!(app.covers(&app) && dialogs.covers(&app) && rule(true, false, true, false).covers(&app));
        assert!(!app.covers(&dialogs) && !class_only.covers(&app) && !app.covers(&class_only));
        assert!(dialogs.covers(&class_only) && dialogs.covers(&dialogs));
        assert!(rule(false, false, false, true).covers(&app), "a path names the executable");
        assert!(!app.covers(&rule(false, false, false, true)), "an executable does not name the path");
        assert!(!rule(true, true, false, false).covers(&rule(true, false, true, false)));
        // For the class and the title any condition counts, also a negated one or a regular
        // expression ...
        let negated = Rule { class: pattern(|p| (p.equals, p.negate) = (Some("x".into()), true)), ..app.clone() };
        assert!(negated.covers(&dialogs));
        let regex = Rule { class: pattern(|p| p.regex = Some("^Sun".into())), ..app.clone() };
        assert!(regex.covers(&dialogs));
        // ... except one that every window satisfies.
        for any in [".*", "^.*$", ""] {
            let any = Rule { class: pattern(|p| p.regex = Some(any.into())), ..app.clone() };
            assert!(!any.covers(&dialogs), "{any:?}");
        }
        let titled = rule(true, false, true, false);
        let any_title = Rule { title: pattern(|p| p.contains = Some(String::new())), ..app.clone() };
        assert!(!any_title.covers(&titled) && rule(true, false, true, false).covers(&titled));
    }

    /// P8v4-N1: a negated condition on the class or title that every window satisfies (a style
    /// rule for all windows) does not cover a class or title `ignore`; together with a condition
    /// that names the application it does (every window of the IDE except its main window).
    #[test]
    fn a_negated_class_or_title_counts_only_with_the_application_named() {
        let not = |v: &str| pattern(|p| (p.equals, p.negate) = (Some(v.into()), true));
        let dialogs = Rule { exe: equals("idea64.exe"), class: equals("SunAwtDialog"), ..Rule::default() };
        let class_only = Rule { class: equals("SunAwtDialog"), ..Rule::default() };
        let titled = Rule { title: equals("Calculator"), ..Rule::default() };
        let all_windows = [
            Rule { class: not(""), border: Some(false), ..Rule::default() },
            Rule { class: not("Shell_TrayWnd"), border: Some(false), ..Rule::default() },
            Rule { class: pattern(|p| (p.regex, p.negate) = (Some("^Shell_".into()), true)), ..Rule::default() },
            Rule { title: not(""), titlebar: Some(false), ..Rule::default() },
            // A broad condition on the executable names no application either.
            Rule { exe: not("x.exe"), class: not("Shell_TrayWnd"), ..Rule::default() },
            Rule { path: pattern(|p| p.starts_with = Some(r"D:\".into())), class: not("x"), ..Rule::default() },
        ];
        for r in &all_windows {
            assert!(!r.covers(&class_only) && !r.covers(&titled) && !r.covers(&dialogs), "{r:?}");
        }
        let ide = Rule { exe: equals("idea64.exe"), class: not("SunAwtFrame"), ..Rule::default() };
        assert!(ide.covers(&dialogs) && ide.covers(&class_only));
        let by_path = Rule { path: pattern(|p| p.ends_with = Some(r"\idea64.exe".into())), ..ide.clone() };
        assert!(by_path.covers(&dialogs));
        let calc = Rule { exe: equals("ApplicationFrameHost.exe"), title: not(""), ..Rule::default() };
        assert!(calc.covers(&titled));
        // A condition that narrows the class down counts without the application.
        let starts = Rule { class: pattern(|p| p.starts_with = Some("SunAwt".into())), ..Rule::default() };
        assert!(starts.covers(&class_only));
        // In a rule set: the style rule for all windows leaves the `ignore` in force.
        let base = [Rule { action: Some(RuleAction::Ignore), ..class_only }];
        let w = win("idea64.exe", "SunAwtDialog", "Settings");
        for r in &all_windows {
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(r)).unwrap();
            assert_eq!(rs.evaluate(&w).action, Some(RuleAction::Ignore), "{r:?}");
        }
        let rs = RuleSet::compile_layered(&base, &[Rule { action: Some(RuleAction::Float), ..ide }]).unwrap();
        assert_eq!(rs.evaluate(&w).action, Some(RuleAction::Float));
    }

    /// P8v4-N2: a condition on the path that names a usual place of programs (and not an
    /// application) does not count: 32-bit programs, per-user programs, Store apps, Windows'
    /// own programs, another drive, a network share. A folder of an application in these places
    /// does.
    #[test]
    fn a_path_condition_for_a_usual_place_does_not_name_an_application() {
        let app = Rule { exe: equals("Zoom.exe"), ..Rule::default() };
        let path = |f: fn(&mut Pattern)| Rule { path: pattern(f), border: Some(false), ..Rule::default() };
        let places = [
            path(|p| p.starts_with = Some(r"C:\Program Files (x86)\".into())),
            path(|p| p.contains = Some(r"\AppData\Roaming\".into())),
            path(|p| p.contains = Some(r"\AppData\Local\Programs\".into())),
            path(|p| p.contains = Some(r"\WindowsApps\".into())),
            path(|p| p.starts_with = Some(r"C:\Windows\".into())),
            path(|p| p.contains = Some(r"\System32\".into())),
            path(|p| p.starts_with = Some(r"D:\".into())),
            path(|p| p.starts_with = Some(r"z:\".into())),
            path(|p| p.regex = Some(r"^[D-Z]:\\".into())),
            path(|p| p.starts_with = Some(r"\\".into())),
            path(|p| p.starts_with = Some(r"\\server\share\".into())),
        ];
        for r in &places {
            assert!(!r.covers(&app), "{r:?}");
        }
        let naming = [
            path(|p| p.contains = Some(r"\AppData\Roaming\Zoom\".into())),
            path(|p| p.starts_with = Some(r"D:\Zoom\".into())),
            path(|p| p.contains = Some(r"\WindowsApps\Zoom_".into())),
            path(|p| p.ends_with = Some(r"\System32\zoom.exe".into())),
            path(|p| p.regex = Some(r"^[D-Z]:\\Zoom\\".into())),
        ];
        for r in &naming {
            assert!(r.covers(&app), "{r:?}");
        }
    }

    /// P8v5-N2: a condition on a folder of a user profile names the profile, not an
    /// application, whatever the user name (programs installed per user live there); a folder of
    /// an application in a profile names it.
    #[test]
    fn a_folder_of_a_user_profile_does_not_name_an_application() {
        let app = Rule { exe: equals("Zoom.exe"), ..Rule::default() };
        let path = |p: Pattern| Rule { path: Some(Matcher::Pattern(p)), border: Some(false), ..Rule::default() };
        let starts = |v: &str| path(Pattern { starts_with: Some(v.into()), ..Pattern::default() });
        let contains = |v: &str| path(Pattern { contains: Some(v.into()), ..Pattern::default() });
        let places = [
            starts(r"C:\Users\me\"),
            starts(r"C:\Users\me"),
            starts(r"C:\Users\me\AppData\"),
            starts(r"C:\Users\me\AppData\Roaming\"),
            starts(r"c:\users\Some One\appdata\local\programs"),
            starts(r"D:\Users\me\AppData\Local\"),
            contains(r"\Users\me\AppData\"),
            contains(r"Users\me\AppData\Roaming\"),
            path(Pattern {
                starts_with: Some(r"C:\Users\Me\AppData\".into()),
                case_sensitive: true,
                ..Pattern::default()
            }),
        ];
        for r in &places {
            assert!(!r.covers(&app), "{r:?}");
        }
        let naming = [
            starts(r"C:\Users\me\AppData\Roaming\Zoom\"),
            contains(r"\Users\me\AppData\Local\Zoom\"),
            path(Pattern {
                equals: Some(r"C:\Users\me\AppData\Roaming\Zoom\bin\Zoom.exe".into()),
                ..Pattern::default()
            }),
            // A folder of your own in a profile holds programs you put there yourself.
            starts(r"C:\Users\me\Apps\"),
        ];
        for r in &naming {
            assert!(r.covers(&app), "{r:?}");
        }
        assert_eq!(profile_root(r"C:\Users\me\AppData\").as_deref(), Some(r"C:\Users\me"));
        assert_eq!(profile_root(r"\users\Some One").as_deref(), Some(r"C:\users\Some One"));
        assert_eq!(profile_root(r"e:\Users\x\y").as_deref(), Some(r"e:\Users\x"));
        assert_eq!(profile_root(r"Users\me\x").as_deref(), Some(r"C:\Users\me"));
        assert_eq!(profile_root(r"C:\Users\"), None);
        assert_eq!(profile_root(r"C:\Program Files\"), None);
    }

    /// P8v5-N1: a rule with exactly the conditions of an `ignore` that combines a class with a
    /// negated title (Ableton Live: the dialogs of the application) covers it; the negated title
    /// counts next to the narrowed class. Negated or catch-all conditions alone still do not.
    /// P8v6-N1: not the other way round; a narrowed title does not make a negated class count.
    #[test]
    fn a_negated_title_counts_next_to_a_narrowed_class() {
        let not = |v: &str| pattern(|p| (p.contains, p.negate) = (Some(v.into()), true));
        let ableton = Rule { class: equals("Ableton Live Window Class"), title: not("Ableton"), ..Rule::default() };
        let copy = Rule { action: Some(RuleAction::Float), ..ableton.clone() };
        assert!(copy.covers(&ableton));
        // The roles swapped: a narrowed title and a negated class cover no `ignore` by class (a
        // style rule "titles with ' - ', except Chrome's"), only ones by title.
        let swapped = Rule {
            title: pattern(|p| p.contains = Some(" - ".into())),
            class: pattern(|p| (p.equals, p.negate) = (Some("Chrome_WidgetWin_1".into()), true)),
            border: Some(false),
            ..Rule::default()
        };
        let by_class = Rule { class: equals("SunAwtDialog"), ..Rule::default() };
        let by_title = Rule { title: pattern(|p| p.contains = Some(" - Settings".into())), ..Rule::default() };
        assert!(!swapped.covers(&by_class) && !swapped.covers(&ableton) && swapped.covers(&by_title));
        let base = [Rule { action: Some(RuleAction::Ignore), ..by_class }];
        let idea = win("idea64.exe", "SunAwtDialog", "Settings - my-project");
        let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&swapped)).unwrap();
        assert_eq!(rs.evaluate(&idea).action, Some(RuleAction::Ignore));
        // Still broad: negations and catch-alls only.
        let differs = |v: &str| pattern(|p| (p.equals, p.negate) = (Some(v.into()), true));
        let broad = [
            Rule { class: differs(""), title: not("Ableton"), ..Rule::default() },
            Rule { class: differs("Shell_TrayWnd"), title: differs(""), ..Rule::default() },
            Rule { class: pattern(|p| p.regex = Some(".*".into())), title: not("Ableton"), ..Rule::default() },
            Rule { exe: not("x.exe"), title: not("Ableton"), ..Rule::default() },
            Rule { title: not("Ableton"), ..Rule::default() },
        ];
        for r in &broad {
            assert!(!r.covers(&ableton), "{r:?}");
        }
        let base = [Rule { action: Some(RuleAction::Ignore), ..ableton }];
        let dialog = win("Ableton Live 12 Suite.exe", "Ableton Live Window Class", "Preferences");
        let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&copy)).unwrap();
        assert_eq!(rs.evaluate(&dialog).action, Some(RuleAction::Float));
        for r in &broad {
            let r = Rule { action: Some(RuleAction::Float), ..r.clone() };
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&r)).unwrap();
            assert_eq!(rs.evaluate(&dialog).action, Some(RuleAction::Ignore), "{r:?}");
        }
    }

    /// P8v3-N3: a condition on the executable or the path counts only if it names the
    /// application: not a negated one, and not one that every program satisfies.
    #[test]
    fn only_conditions_that_name_the_application_cover_its_executable() {
        let app = Rule { exe: equals("Zoom.exe"), ..Rule::default() };
        let style =
            |exe: Option<Matcher>, path: Option<Matcher>| Rule { exe, path, titlebar: Some(false), ..Rule::default() };
        let broad = [
            style(pattern(|p| (p.equals, p.negate) = (Some("x.exe".into()), true)), None),
            style(pattern(|p| (p.regex, p.negate) = (Some("^x".into()), true)), None),
            style(pattern(|p| p.regex = Some(".*".into())), None),
            style(pattern(|p| p.regex = Some(r"\.exe$".into())), None),
            style(pattern(|p| p.ends_with = Some(".exe".into())), None),
            style(pattern(|p| p.contains = Some(".".into())), None),
            style(None, pattern(|p| p.contains = Some("\\".into()))),
            style(None, pattern(|p| p.starts_with = Some("C:\\".into()))),
            style(None, pattern(|p| p.starts_with = Some(r"C:\Program Files".into()))),
            style(None, pattern(|p| p.contains = Some(r"\AppData\".into()))),
            style(None, pattern(|p| (p.ends_with, p.negate) = (Some(r"\x.exe".into()), true))),
            // A list of conditions names nothing unless one of them does.
            style(
                Some(Matcher::All(vec![
                    Matcher::Pattern(Pattern { ends_with: Some(".exe".into()), ..Pattern::default() }),
                    Matcher::Pattern(Pattern { equals: Some("x.exe".into()), negate: true, ..Pattern::default() }),
                ])),
                None,
            ),
        ];
        for r in &broad {
            assert!(!r.covers(&app), "{r:?}");
        }
        let naming = [
            style(equals("zoom.exe"), None),
            style(pattern(|p| p.regex = Some("^zoom".into())), None),
            style(pattern(|p| p.starts_with = Some("Zoom".into())), None),
            style(None, pattern(|p| p.ends_with = Some(r"\zoom.exe".into()))),
            style(None, pattern(|p| p.contains = Some(r"\Zoom\".into()))),
            style(None, pattern(|p| p.starts_with = Some(r"C:\Program Files\Zoom".into()))),
            style(
                Some(Matcher::All(vec![
                    Matcher::Equals("zoom.exe".into()),
                    Matcher::Pattern(Pattern { equals: Some("x.exe".into()), negate: true, ..Pattern::default() }),
                ])),
                None,
            ),
        ];
        for r in &naming {
            assert!(r.covers(&app), "{r:?}");
        }
        // The same for an `ignore` of the path: an executable never names it.
        let by_path = Rule { path: pattern(|p| p.ends_with = Some(r"\zoom.exe".into())), ..Rule::default() };
        assert!(naming[3].covers(&by_path) && !naming[0].covers(&by_path) && !broad[6].covers(&by_path));
        // In a rule set: a broad style rule of yours leaves the community's `ignore` in force, a
        // rule that names the application lifts it.
        let base = [Rule { action: Some(RuleAction::Ignore), ..app }];
        let zoom = win("Zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom");
        for r in &broad {
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(r)).unwrap();
            assert_eq!(rs.evaluate(&zoom).action, Some(RuleAction::Ignore), "{r:?}");
        }
        let rs = RuleSet::compile_layered(&base, &naming[..1]).unwrap();
        assert_eq!(rs.evaluate(&zoom).action, None);
    }

    /// P8v3-N4: whether a base `ignore` is lifted does not depend on the order of your rules;
    /// once it is lifted, the actions of all your matching rules apply in their order.
    #[test]
    fn lifting_a_base_ignore_does_not_depend_on_the_order_of_your_rules() {
        let base = [Rule {
            exe: equals("Photoshop.exe"),
            class: pattern(|p| p.starts_with = Some("PSDialogBox".into())),
            action: Some(RuleAction::Ignore),
            ..Rule::default()
        }];
        let float_dialogs = Rule {
            class: pattern(|p| p.starts_with = Some("PSDialogBox".into())),
            action: Some(RuleAction::Float),
            ..Rule::default()
        };
        let place = Rule {
            exe: equals("photoshop.exe"),
            class: pattern(|p| p.starts_with = Some("PSDialogBox".into())),
            workspace: Some(WorkspaceRef::Name("art".into())),
            ..Rule::default()
        };
        let tile_all = Rule { exe: equals("photoshop.exe"), action: Some(RuleAction::Tile), ..Rule::default() };
        let dialog = win("Photoshop.exe", "PSDialogBoxSave", "Save As");
        let outcome = |user: &[Rule]| RuleSet::compile_layered(&base, user).unwrap().evaluate(&dialog);
        for user in [[float_dialogs.clone(), place.clone()], [place.clone(), float_dialogs.clone()]] {
            let o = outcome(&user);
            assert_eq!((o.action, o.workspace), (Some(RuleAction::Float), Some(WorkspaceRef::Name("art".into()))));
        }
        // The later action of yours wins, as without community rules.
        assert_eq!(outcome(&[float_dialogs.clone(), place.clone(), tile_all.clone()]).action, Some(RuleAction::Tile));
        assert_eq!(outcome(&[tile_all.clone(), place.clone(), float_dialogs.clone()]).action, Some(RuleAction::Float));
        // Not lifted: no rule of yours covers the `ignore`.
        assert_eq!(outcome(&[float_dialogs.clone(), tile_all]).action, Some(RuleAction::Ignore));
        // Appended one by one (runtime rules): the same result.
        let full = outcome(&[float_dialogs.clone(), place.clone()]);
        let mut inc = RuleSet::compile_layered(&base, std::slice::from_ref(&float_dialogs)).unwrap();
        let before = inc.evaluate(&dialog);
        assert_eq!(before.action, Some(RuleAction::Ignore));
        inc.push(&place).unwrap();
        assert_eq!(inc.evaluate_from(&dialog, 2, before), full);
    }

    /// `decide` names the rule that decides, and the `ignore`s that keep a window ignored
    /// although a rule of yours wants it managed (P8v3-N1).
    #[test]
    fn decide_explains_the_action() {
        let base = [
            Rule { class: equals("SunAwtDialog"), action: Some(RuleAction::Ignore), ..Rule::default() },
            exe_rule("idea64.exe", Some(RuleAction::Manage)),
            exe_rule("zoom.exe", Some(RuleAction::Ignore)),
        ];
        let user = [
            exe_rule("idea64.exe", Some(RuleAction::Tile)),
            Rule { workspace: Some(WorkspaceRef::Name("code".into())), ..exe_rule("idea64.exe", None) },
            Rule { workspace: Some(WorkspaceRef::Name("chat".into())), ..exe_rule("zoom.exe", None) },
        ];
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        let decide = |w: &WindowInfo| rs.decide(&rs.evaluate(w).matched);
        let dialog = decide(&win("idea64.exe", "SunAwtDialog", "Settings"));
        assert_eq!(dialog.action, Some(RuleAction::Ignore));
        assert_eq!((dialog.base, dialog.by), (Some(RuleAction::Ignore), None));
        assert_eq!(dialog.kept, [(0, 3), (0, 4)]);
        assert_eq!(rs.missing_coverage(3, 0), [Field::Class]);
        assert!(rs.missing_coverage(3, 1).is_empty() && rs.missing_coverage(0, 0).is_empty());
        let main = decide(&win("idea64.exe", "SunAwtFrame", "project"));
        assert_eq!((main.action, main.base, main.by), (Some(RuleAction::Tile), Some(RuleAction::Manage), Some(3)));
        assert!(main.kept.is_empty());
        let zoom = decide(&win("Zoom.exe", "z", "Zoom"));
        assert_eq!((zoom.action, zoom.by, zoom.kept.as_slice()), (None, Some(5), &[][..]));
        // No rule of yours wants the window managed: nothing is kept from you.
        let rs = RuleSet::compile_layered(&base, &[]).unwrap();
        let d = rs.decide(&rs.evaluate(&win("idea64.exe", "SunAwtDialog", "Settings")).matched);
        assert_eq!((d.action, d.by, d.kept.len()), (Some(RuleAction::Ignore), None, 0));
        // `evaluate` agrees with `decide` (it does not collect the details).
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        for w in [win("idea64.exe", "SunAwtDialog", "S"), win("zoom.exe", "z", "Zoom"), win("a.exe", "b", "c")] {
            let o = rs.evaluate(&w);
            assert_eq!(o.action, rs.decide(&o.matched).action);
        }
    }

    /// P8v3-N2: the base layer does not apply to the windows of its exempt executables, also not
    /// its rules that only look at the class.
    #[test]
    fn a_base_layer_leaves_its_exempt_executables_alone() {
        let base = [
            Rule { class: equals("SunAwtDialog"), action: Some(RuleAction::Ignore), ..Rule::default() },
            Rule { transparency: Some(false), ..exe_rule("idea64.exe", None) },
        ];
        let mut layer = RuleLayer::compile(&base).unwrap();
        layer.set_exempt(["IDEA64.exe ", "", "pycharm64.exe", "idea64.exe"]);
        assert_eq!(layer.exempt(), ["idea64.exe", "pycharm64.exe"]);
        let layer = Arc::new(layer);
        let placed = [Rule { workspace: Some(WorkspaceRef::Name("code".into())), ..exe_rule("idea64.exe", None) }];
        let rs = RuleSet::with_base(Arc::clone(&layer), &placed).unwrap();
        let dialog = win("Idea64.exe", "SunAwtDialog", "Settings");
        assert!(!layer.applies_to(&dialog) && layer.matches(0, &dialog));
        let o = rs.evaluate(&dialog);
        assert_eq!((o.action, o.transparency, o.matched.as_slice()), (None, true, &[2][..]));
        // Other applications still get the rules.
        let other = win("clion64.exe", "SunAwtDialog", "Settings");
        assert!(layer.applies_to(&other));
        assert_eq!(rs.evaluate(&other).action, Some(RuleAction::Ignore));
        // Also when the evaluation continues after appended rules.
        let mut inc = RuleSet::with_base(Arc::clone(&layer), &[]).unwrap();
        let before = inc.evaluate(&dialog);
        inc.push(&placed[0]).unwrap();
        assert_eq!(inc.evaluate_from(&dialog, 2, before), o);
    }

    /// P8v2-M1: a base-layer `ignore` gives way only to a configured rule that covers it. The
    /// community's `ignore`s for some windows of an application (the dialogs of an IDE) stay in
    /// force when your rules place, style or manage the whole application.
    #[test]
    fn configured_rules_lift_only_the_base_ignores_they_cover() {
        let dialogs = Rule { class: equals("SunAwtDialog"), action: Some(RuleAction::Ignore), ..Rule::default() };
        let base =
            [dialogs, exe_rule("idea64.exe", Some(RuleAction::Manage)), exe_rule("zoom.exe", Some(RuleAction::Ignore))];
        let dialog = win("idea64.exe", "SunAwtDialog", "Settings");
        let main = win("idea64.exe", "SunAwtFrame", "project");
        let code = |r: Rule| Rule { workspace: Some(WorkspaceRef::Name("code".into())), ..r };
        let geometry = Geometry { x: None, y: None, width: Length::Px(10), height: Length::Px(10) };
        // Rules for the whole application do not cover the dialogs: they stay ignored.
        for user in [
            code(exe_rule("idea64.exe", None)),
            exe_rule("idea64.exe", Some(RuleAction::Manage)),
            exe_rule("idea64.exe", Some(RuleAction::Tile)),
            exe_rule("idea64.exe", Some(RuleAction::Float)),
            Rule { geometry: Some(geometry), ..exe_rule("idea64.exe", None) },
            Rule { sticky: Some(true), ..exe_rule("idea64.exe", None) },
            Rule { title: equals("Settings"), ..code(exe_rule("idea64.exe", None)) },
        ] {
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&user)).unwrap();
            assert_eq!(rs.evaluate(&dialog).action, Some(RuleAction::Ignore), "{user:?}");
            assert_ne!(rs.evaluate(&main).action, Some(RuleAction::Ignore), "{user:?}");
        }
        let rs = RuleSet::compile_layered(&base, &[code(exe_rule("idea64.exe", None))]).unwrap();
        let o = rs.evaluate(&main);
        assert_eq!((o.action, o.workspace), (Some(RuleAction::Manage), Some(WorkspaceRef::Name("code".into()))));
        // A rule of yours that looks at the class too overrides it.
        let rs = RuleSet::compile_layered(
            &base,
            &[Rule { class: equals("SunAwtDialog"), ..code(exe_rule("idea64.exe", None)) }],
        )
        .unwrap();
        let o = rs.evaluate(&dialog);
        assert_eq!((o.action, o.workspace), (None, Some(WorkspaceRef::Name("code".into()))), "lifted and placed");
        let manage = Rule {
            class: pattern(|p| p.starts_with = Some("SunAwt".into())),
            action: Some(RuleAction::Manage),
            ..Rule::default()
        };
        let rs = RuleSet::compile_layered(&base, &[manage]).unwrap();
        assert_eq!(rs.evaluate(&dialog).action, Some(RuleAction::Manage));

        // An `ignore` of the whole application gives way to a rule of yours with more conditions
        // and to one for its path, not to one that does not name the application.
        let mut zoom = win("Zoom.exe", "ZPContentViewWndClass", "Zoom Meeting");
        zoom.path = r"C:\Program Files\Zoom\bin\Zoom.exe".into();
        let meeting = Rule { title: pattern(|p| p.contains = Some("Meeting".into())), ..code(Rule::default()) };
        for user in [
            Rule { exe: equals("zoom.exe"), ..meeting.clone() },
            Rule { path: pattern(|p| p.ends_with = Some(r"\zoom.exe".into())), ..code(Rule::default()) },
        ] {
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&user)).unwrap();
            assert_eq!(rs.evaluate(&zoom).action, None, "{user:?}");
        }
        let float_class =
            Rule { class: equals("ZPContentViewWndClass"), action: Some(RuleAction::Float), ..Rule::default() };
        for user in [meeting, float_class] {
            let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&user)).unwrap();
            assert_eq!(rs.evaluate(&zoom).action, Some(RuleAction::Ignore), "{user:?}");
        }

        // Two `ignore`s of the base layer match: a rule of yours has to cover both.
        let base = [
            exe_rule("zoom.exe", Some(RuleAction::Ignore)),
            Rule { class: equals("ZPContentViewWndClass"), action: Some(RuleAction::Ignore), ..Rule::default() },
        ];
        let rs = RuleSet::compile_layered(&base, &[code(exe_rule("zoom.exe", None))]).unwrap();
        assert_eq!(rs.evaluate(&zoom).action, Some(RuleAction::Ignore));
        assert_eq!(rs.evaluate(&win("zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom")).action, None);
        let user = [Rule { class: equals("ZPContentViewWndClass"), ..code(exe_rule("zoom.exe", None)) }];
        assert_eq!(RuleSet::compile_layered(&base, &user).unwrap().evaluate(&zoom).action, None);

        // An `ignore` of yours wins even where it does not cover the base layer's, also when the
        // rules are appended one by one.
        let user = [
            Rule { title: equals("Zoom Meeting"), action: Some(RuleAction::Ignore), ..Rule::default() },
            Rule {
                class: equals("ZPContentViewWndClass"),
                action: Some(RuleAction::Manage),
                ..exe_rule("zoom.exe", None)
            },
        ];
        let rs = RuleSet::compile_layered(&base, &user).unwrap();
        let full = rs.evaluate(&zoom);
        assert_eq!(full.action, Some(RuleAction::Ignore));
        let mut inc = RuleSet::compile_layered(&base, &user[..1]).unwrap();
        let before = inc.evaluate(&zoom);
        inc.push(&user[1]).unwrap();
        assert_eq!(inc.evaluate_from(&zoom, 3, before), full);
    }

    /// A rule of the property test: it looks at the properties of `mask` (bit 0: exe, 1: class,
    /// 2: title, 3: path), all of which the test window has. Those of `broad` it looks at with a
    /// condition that does not narrow them down (a negated executable, a catch-all regular
    /// expression for the class or title, any path with a backslash). Those of `negated` (bit 1:
    /// class, 2: title) that it narrows down it looks at with a negated condition that the test
    /// window satisfies (`!= "x"`).
    fn masked_rule(mask: u8, broad: u8, negated: u8, action: Option<RuleAction>, places: bool) -> Rule {
        let not = |v: &str| pattern(|p| (p.equals, p.negate) = (Some(v.into()), true));
        let any = || pattern(|p| p.regex = Some(".*".into()));
        let pick = |bit: u8, narrow: Option<Matcher>, wide: Option<Matcher>| match (mask & bit, broad & bit) {
            (0, _) => None,
            (_, 0) => narrow,
            _ => wide,
        };
        Rule {
            exe: pick(1, equals("a.exe"), not("x.exe")),
            class: pick(2, if negated & 2 != 0 { not("x") } else { equals("c") }, any()),
            title: pick(4, if negated & 4 != 0 { not("x") } else { equals("t") }, any()),
            path: pick(8, equals(r"C:\a.exe"), pattern(|p| p.contains = Some("\\".into()))),
            action,
            workspace: places.then_some(WorkspaceRef::Index(1)),
            ..Rule::default()
        }
    }

    /// A rule of yours in the property test: (properties, broad ones, negated ones, action,
    /// placement).
    type UpperCase = (u8, u8, u8, Option<RuleAction>, bool);

    /// The documented precedence for layers of rules that all match the window, with coverage
    /// computed from the masks as `docs/configuration.md` states it (independently of
    /// [`Rule::covers`]).
    fn layered_oracle(base: &[(u8, Option<RuleAction>)], upper: &[UpperCase]) -> Option<RuleAction> {
        if upper.iter().any(|u| u.3 == Some(RuleAction::Ignore)) {
            return Some(RuleAction::Ignore);
        }
        let ignores: Vec<u8> = base.iter().filter(|b| b.1 == Some(RuleAction::Ignore)).map(|b| b.0).collect();
        if ignores.is_empty() {
            return upper.iter().rev().find_map(|u| u.3).or_else(|| base.iter().rev().find_map(|b| b.1));
        }
        // What a rule narrows down (exe, class, title, path):
        // * a property it looks at with a condition that is neither broad nor negated;
        // * a negated class only if the rule names the application (a narrow exe or path);
        // * a negated title if the rule names the application or narrows the class down with a
        //   condition that is not negated (never because of a narrowed title or another
        //   negation);
        // * a path that names the application also names its executable.
        let covers = |u: &UpperCase, b: u8| {
            let (looks, broad, negated) = (u.0, u.1, u.2);
            let narrow = looks & !broad;
            let positive = narrow & !negated;
            let names_app = positive & 0b1001 != 0;
            let class_positive = positive & 0b0010 != 0;
            let mut covered = positive;
            if narrow & negated & 0b0010 != 0 && names_app {
                covered |= 0b0010;
            }
            if narrow & negated & 0b0100 != 0 && (names_app || class_positive) {
                covered |= 0b0100;
            }
            if covered & 0b1000 != 0 {
                covered |= 0b0001;
            }
            b & !covered == 0
        };
        // Some rule of yours that covers every base `ignore` and sets an action or a placement
        // lifts them, wherever it is; then your actions apply (none: the heuristics decide).
        if upper.iter().any(|u| (u.3.is_some() || u.4) && ignores.iter().all(|&b| covers(u, b))) {
            upper.iter().rev().find_map(|u| u.3)
        } else {
            Some(RuleAction::Ignore)
        }
    }

    fn any_action() -> impl proptest::strategy::Strategy<Value = Option<RuleAction>> {
        use proptest::prelude::*;
        prop_oneof![
            Just(None),
            Just(Some(RuleAction::Ignore)),
            Just(Some(RuleAction::Manage)),
            Just(Some(RuleAction::Tile)),
            Just(Some(RuleAction::Float)),
        ]
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig { cases: 2000, ..Default::default() })]

        /// Random layers of rules looking at random properties of the window: the merged action
        /// follows the oracle, also when the configured rules are appended one by one.
        #[test]
        fn layered_rules_with_coverage_follow_the_oracle(
            base in proptest::collection::vec((1u8..16, any_action()), 0..5),
            upper in proptest::collection::vec(
                (
                    1u8..16,
                    0u8..16,
                    0u8..16,
                    (proptest::bool::weighted(0.25), proptest::bool::weighted(0.25)),
                    any_action(),
                    proptest::bool::ANY,
                ),
                0..5,
            ),
            split in 0usize..5,
        ) {
            // About every fourth condition of yours is a broad one.
            // Negated conditions on the class or title, each in about every fourth rule.
            let upper: Vec<UpperCase> = upper
                .iter()
                .map(|&(m, b1, b2, (nc, nt), a, p)| (m, m & b1 & b2, u8::from(nc) << 1 | u8::from(nt) << 2, a, p))
                .collect();
            let b: Vec<Rule> = base.iter().map(|&(m, a)| masked_rule(m, 0, 0, a, false)).collect();
            let u: Vec<Rule> = upper.iter().map(|&(m, b, n, a, p)| masked_rule(m, b, n, a, p)).collect();
            let mut w = win("a.exe", "c", "t");
            w.path = r"C:\a.exe".into();
            let full = RuleSet::compile_layered(&b, &u).unwrap().evaluate(&w);
            proptest::prop_assert_eq!(full.action, layered_oracle(&base, &upper));
            let split = split.min(u.len());
            let mut inc = RuleSet::compile_layered(&b, &u[..split]).unwrap();
            let mut acc = inc.evaluate(&w);
            for r in &u[split..] {
                let start = inc.len();
                inc.push(r).unwrap();
                acc = inc.evaluate_from(&w, start, acc);
            }
            proptest::prop_assert_eq!(acc, full);
        }
    }

    fn regex_rule(re: &str) -> Rule {
        Rule {
            title: Some(Matcher::Pattern(Pattern { regex: Some(re.into()), ..Pattern::default() })),
            ..Rule::default()
        }
    }

    const BUDGET: Budget = Budget {
        pattern_len: 64,
        regex_size: 64 * 1024,
        regex_dfa_size: 256 * 1024,
        conditions_per_rule: 3,
        conditions: 6,
        regexes: 3,
        compiled_size: 128 * 1024,
    };

    #[test]
    fn budgets_bound_rules_of_untrusted_sources() {
        let mut layer = RuleLayer::default();
        // Per rule: too many conditions, a too long string, a too large regular expression.
        let many = Rule { exe: Some(Matcher::All(vec![Matcher::Equals("a".into()); 4])), ..Rule::default() };
        let long = exe_rule(&"x".repeat(65), None);
        let large = regex_rule(r"\w{20}");
        for rule in [many, long, large] {
            let e = layer.push_within(&rule, &BUDGET).unwrap_err();
            assert!(matches!(e, RuleError::OverBudget { layer: false, .. } | RuleError::InvalidRegex { .. }), "{e}");
        }
        assert!(layer.is_empty());
        // The configured rules have the old limits.
        assert!(RuleSet::compile(&[regex_rule(r"\w{20}")]).is_ok());
        // The whole layer: regular expressions in all and their memory.
        layer.push_within(&regex_rule(r"\w"), &BUDGET).unwrap();
        layer.push_within(&regex_rule(r"\w+"), &BUDGET).unwrap();
        assert_eq!(layer.regexes(), 2);
        assert!(layer.regex_memory() > 64 * 1024, "{}", layer.regex_memory());
        let e = layer.push_within(&regex_rule(r"\w\d"), &BUDGET).unwrap_err();
        assert!(matches!(e, RuleError::OverBudget { layer: true, .. }), "{e}");
        assert_eq!(layer.len(), 2);
        // Counting before compiling.
        assert!(BUDGET.check_layer(&[regex_rule("a"), regex_rule("b"), regex_rule("c")]).is_ok());
        let e = BUDGET.check_layer(&[regex_rule("a"), regex_rule("b"), regex_rule("c"), regex_rule("d")]).unwrap_err();
        assert!(e.contains("4 regular expressions"), "{e}");
        let e = BUDGET.check_layer(&vec![exe_rule("a", None); 7]).unwrap_err();
        assert!(e.contains("7 conditions"), "{e}");
        assert_eq!(
            Rule {
                title: Some(Matcher::All(vec![Matcher::Equals("a".into()), regex_rule("b").title.unwrap()])),
                ..Rule::default()
            }
            .condition_counts(),
            (2, 1)
        );
    }

    #[test]
    fn layered_errors_name_the_index_within_the_layer() {
        let base = [exe_rule("a.exe", None)];
        let user = [exe_rule("b.exe", None), Rule::default()];
        let e = RuleSet::compile_layered(&base, &user).unwrap_err();
        assert!(matches!(e, RuleError::NoCondition { index: 1, .. }), "{e:?}");
    }

    // Review of phase 8, attempt 8 (and phase 1, attempt 10): forced management and `float`.
    include!("rules_tests_p8v8.rs");

    // Window variants (`[[rules.windows]]`).
    include!("rules_tests_windows.rs");
}

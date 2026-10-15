//! Window rules: matching windows by executable, class, title or path and deciding how they are
//! managed and where they are placed ("fixed places" for applications).

use std::borrow::Cow;
use std::fmt;

use regex::{Regex, RegexBuilder};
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

/// A condition on one window property: a plain string (equals), a [`Pattern`], or a list of
/// matchers that must *all* match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Matcher {
    /// The value equals the string (case-insensitive).
    Equals(String),
    /// A condition with an explicit operator.
    Pattern(Pattern),
    /// Every matcher of the list must match.
    All(Vec<Matcher>),
}

/// What to do with a matching window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RuleAction {
    /// Never manage the window.
    Ignore,
    /// Manage the window even if the default heuristics would not (tiled).
    Manage,
    /// Manage the window as a tiled window.
    Tile,
    /// Manage the window as a floating window.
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
    /// Absolute length in pixels.
    Px(i32),
    /// Percentage of the reference extent.
    Percent(f32),
}

impl Length {
    /// Resolves the length against a reference extent (for example the work area width).
    #[must_use]
    pub fn resolve(self, extent: i32) -> i32 {
        match self {
            Self::Px(v) => v,
            Self::Percent(p) => ((extent as f32) * p / 100.0).round() as i32,
        }
    }
}

impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Px(v) => write!(f, "{v}"),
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
        let px = t.strip_suffix("px").unwrap_or(t).trim();
        px.parse::<i32>()
            .map(Self::Px)
            .map_err(|_| format!("invalid length '{s}' (expected pixels or a percentage like \"50%\")"))
    }
}

impl Serialize for Length {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Px(v) => serializer.serialize_i32(*v),
            Self::Percent(_) => serializer.serialize_str(&self.to_string()),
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
    /// Fixed geometry for floating windows (implies `action = "float"` if no action is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    /// Keep the window visible on every workspace of its monitor (floating).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<bool>,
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
    /// Compatibility options for applications with unusual window behaviour.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<RuleOption>,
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
    const fn name(self) -> &'static str {
        match self {
            Self::Exe => "exe",
            Self::Class => "class",
            Self::Title => "title",
            Self::Path => "path",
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

#[derive(Debug, Clone)]
enum Op {
    Equals(String),
    Contains(String),
    StartsWith(String),
    EndsWith(String),
    Regex(Regex),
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
}

#[derive(Debug, Clone)]
struct CompiledRule {
    conditions: Vec<(Field, Vec<CompiledPattern>)>,
    rule: Rule,
}

/// The merged result of all rules matching a window.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleOutcome {
    /// How the window is managed (`None` uses the default heuristics).
    pub action: Option<RuleAction>,
    /// Workspace the window is placed on.
    pub workspace: Option<WorkspaceRef>,
    /// Monitor the window is placed on.
    pub monitor: Option<MonitorRef>,
    /// When the placement is applied.
    pub enforce: Enforce,
    /// Preferred container index within the layout (0 = main position).
    pub slot: Option<usize>,
    /// Fixed geometry for floating windows.
    pub geometry: Option<Geometry>,
    /// Keep the window visible on every workspace of its monitor.
    pub sticky: bool,
    /// Switch to the target workspace when the window opens there.
    pub follow: bool,
    /// Allow unfocused-window transparency (default `true`).
    pub transparency: bool,
    /// Draw focus borders (default `true`).
    pub border: bool,
    /// Keep the title bar (default `true`).
    pub titlebar: bool,
    /// Accumulated compatibility options of all matching rules.
    pub options: Vec<RuleOption>,
    /// Indices of the rules that matched, in order.
    pub matched: Vec<usize>,
}

impl Default for RuleOutcome {
    fn default() -> Self {
        Self {
            action: None,
            workspace: None,
            monitor: None,
            enforce: Enforce::Initial,
            slot: None,
            geometry: None,
            sticky: false,
            follow: false,
            transparency: true,
            border: true,
            titlebar: true,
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

/// A compiled, ready to evaluate set of rules.
///
/// A set can have a *base layer* ([`RuleSet::compile_layered`]): rules below the configured ones,
/// such as the community rules. Within each layer the rules merge as described at
/// [`RuleSet::evaluate`]; across layers the configured rules always win: an action they set
/// replaces the base layer's action, `ignore` included.
#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    rules: Vec<CompiledRule>,
    has_title_conditions: bool,
    /// Number of rules of the base layer (they come first).
    base_len: usize,
}

impl RuleSet {
    /// Compiles the rules, validating patterns and regular expressions.
    pub fn compile(rules: &[Rule]) -> Result<Self, RuleError> {
        let mut set = Self { rules: Vec::with_capacity(rules.len()), has_title_conditions: false, base_len: 0 };
        for rule in rules {
            set.push(rule)?;
        }
        Ok(set)
    }

    /// Compiles a base layer (`base`, e.g. the community rules) followed by the configured
    /// `rules`, which take precedence over it. Errors name the index within the layer.
    pub fn compile_layered(base: &[Rule], rules: &[Rule]) -> Result<Self, RuleError> {
        let mut set = Self::compile(base)?;
        set.base_len = set.rules.len();
        set.rules.reserve(rules.len());
        for rule in rules {
            set.push(rule)?;
        }
        Ok(set)
    }

    /// Number of rules of the base layer.
    #[must_use]
    pub const fn base_len(&self) -> usize {
        self.base_len
    }

    /// Compiles one more rule and appends it (it is evaluated after all others).
    pub fn push(&mut self, rule: &Rule) -> Result<(), RuleError> {
        let index = self.rules.len() - self.base_len;
        let name = rule.name.as_ref().map(|n| format!(" ({n})")).unwrap_or_default();
        let mut conditions = Vec::new();
        let mut title = false;
        for (field, matcher) in [
            (Field::Exe, &rule.exe),
            (Field::Class, &rule.class),
            (Field::Title, &rule.title),
            (Field::Path, &rule.path),
        ] {
            let Some(m) = matcher else { continue };
            let mut patterns = Vec::new();
            flatten(m, field, index, &name, &mut patterns)?;
            if patterns.is_empty() {
                return Err(RuleError::EmptyList { index, name, field: field.name() });
            }
            title |= field == Field::Title;
            conditions.push((field, patterns));
        }
        if conditions.is_empty() {
            return Err(RuleError::NoCondition { index, name });
        }
        self.has_title_conditions |= title;
        self.rules.push(CompiledRule { conditions, rule: rule.clone() });
        Ok(())
    }

    /// Number of rules.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Returns `true` if there are no rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether any rule looks at window titles (title changes then require re-evaluation).
    #[must_use]
    pub const fn has_title_conditions(&self) -> bool {
        self.has_title_conditions
    }

    /// Evaluates all rules against a window and merges the matching ones. Later rules override
    /// earlier ones for every attribute they set, except that an `ignore` action always wins
    /// within its layer (an action of a configured rule replaces the base layer's `ignore`);
    /// options are accumulated.
    #[must_use]
    pub fn evaluate(&self, w: &WindowInfo) -> RuleOutcome {
        self.evaluate_from(w, 0, RuleOutcome::default())
    }

    /// Continues an evaluation: merges the rules from index `start` on into `out` (the outcome
    /// of the rules before `start`). Used when rules are appended.
    #[must_use]
    pub fn evaluate_from(&self, w: &WindowInfo, start: usize, mut out: RuleOutcome) -> RuleOutcome {
        if self.rules.len() <= start {
            return out;
        }
        let lowered = [w.exe.to_lowercase(), w.class.to_lowercase(), w.title.to_lowercase(), w.path.to_lowercase()];
        let lower = |f: Field| match f {
            Field::Exe => &lowered[0],
            Field::Class => &lowered[1],
            Field::Title => &lowered[2],
            Field::Path => &lowered[3],
        };
        // Whether a configured rule (above the base layer) already decided `ignore`.
        let mut upper_ignore = out.matched.iter().any(|&i| {
            i >= self.base_len && self.rules.get(i).is_some_and(|r| r.rule.action == Some(RuleAction::Ignore))
        });
        for (i, r) in self.rules.iter().enumerate().skip(start) {
            let all = r.conditions.iter().all(|(field, patterns)| {
                let value = field.get(w);
                let low = lower(*field);
                patterns.iter().all(|p| p.matches(value, low))
            });
            if !all {
                continue;
            }
            let rule = &r.rule;
            out.matched.push(i);
            // `ignore` always wins within its layer (komorebi semantics): later rules cannot
            // re-enable management. The configured rules override the base layer, though.
            let upper = i >= self.base_len;
            if out.action != Some(RuleAction::Ignore) || (upper && !upper_ignore) {
                if let Some(a) = rule.action {
                    out.action = Some(a);
                    upper_ignore |= upper && a == RuleAction::Ignore;
                } else if rule.geometry.is_some() || rule.sticky == Some(true) {
                    out.action = Some(RuleAction::Float);
                }
            }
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
            if rule.geometry.is_some() {
                out.geometry.clone_from(&rule.geometry);
            }
            if let Some(s) = rule.sticky {
                out.sticky = s;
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
            for o in &rule.options {
                if !out.options.contains(o) {
                    out.options.push(*o);
                }
            }
        }
        out
    }
}

fn flatten(
    m: &Matcher,
    field: Field,
    index: usize,
    name: &str,
    out: &mut Vec<CompiledPattern>,
) -> Result<(), RuleError> {
    match m {
        Matcher::Equals(s) => {
            out.push(CompiledPattern { op: Op::Equals(s.to_lowercase()), negate: false, case_sensitive: false });
        }
        Matcher::Pattern(p) => out.push(compile_pattern(p, field, index, name)?),
        Matcher::All(list) => {
            if list.is_empty() {
                return Err(RuleError::EmptyList { index, name: name.to_owned(), field: field.name() });
            }
            for m in list {
                flatten(m, field, index, name, out)?;
            }
        }
    }
    Ok(())
}

fn compile_pattern(p: &Pattern, field: Field, index: usize, name: &str) -> Result<CompiledPattern, RuleError> {
    let set = [&p.equals, &p.contains, &p.starts_with, &p.ends_with, &p.regex].iter().filter(|o| o.is_some()).count();
    if set != 1 {
        return Err(RuleError::InvalidPattern { index, name: name.to_owned(), field: field.name() });
    }
    let norm = |s: &String| if p.case_sensitive { s.clone() } else { s.to_lowercase() };
    let op = if let Some(s) = &p.equals {
        Op::Equals(norm(s))
    } else if let Some(s) = &p.contains {
        Op::Contains(norm(s))
    } else if let Some(s) = &p.starts_with {
        Op::StartsWith(norm(s))
    } else if let Some(s) = &p.ends_with {
        Op::EndsWith(norm(s))
    } else if let Some(r) = &p.regex {
        let re = RegexBuilder::new(r).case_insensitive(!p.case_sensitive).size_limit(1 << 20).build().map_err(|e| {
            RuleError::InvalidRegex { index, name: name.to_owned(), field: field.name(), message: e.to_string() }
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
    let forced = match outcome.action {
        Some(RuleAction::Float) => return Eligibility::Float,
        Some(RuleAction::Tile | RuleAction::Manage) => true,
        _ => opts.forced,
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
        if w.flags.dialog_frame || w.class == "#32770" {
            return Eligibility::Float;
        }
        if opts.float_non_resizable && !w.flags.resizable {
            return Eligibility::Float;
        }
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
        assert_eq!("120px".parse::<Length>().unwrap(), Length::Px(120));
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

    #[test]
    fn layered_errors_name_the_index_within_the_layer() {
        let base = [exe_rule("a.exe", None)];
        let user = [exe_rule("b.exe", None), Rule::default()];
        let e = RuleSet::compile_layered(&base, &user).unwrap_err();
        assert!(matches!(e, RuleError::NoCondition { index: 1, .. }), "{e:?}");
    }
}

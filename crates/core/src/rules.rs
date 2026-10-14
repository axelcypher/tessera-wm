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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts_with: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_with: Option<String>,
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
    Equals(String),
    Pattern(Pattern),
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RuleOption {
    /// The application hides its window to the tray instead of closing it.
    TrayAndMultiWindow,
    /// The application only becomes eligible after it changes its title.
    ObjectNameChange,
    /// Manage the window even though it has the `WS_EX_LAYERED` style.
    Layered,
    /// The application takes long to create its final window; re-check after a delay.
    SlowStart,
    /// Accepted for komorebi compatibility; has no effect.
    BorderOverflow,
}

/// Reference to a workspace by index (0-based) or by name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WorkspaceRef {
    Index(usize),
    Name(String),
}

/// Reference to a monitor by index (0-based) or by its configured name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MonitorRef {
    Index(usize),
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
    Px(i32),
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Length>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Length>,
    pub width: Length,
    pub height: Length,
}

impl Geometry {
    /// Resolves the geometry relative to a work area. The result is clamped into the area.
    #[must_use]
    pub fn resolve(&self, area: Rect) -> Rect {
        let width = self.width.resolve(area.width).max(1);
        let height = self.height.resolve(area.height).max(1);
        let x = self.x.map_or(area.x + (area.width - width) / 2, |x| area.x + x.resolve(area.width));
        let y = self.y.map_or(area.y + (area.height - height) / 2, |y| area.y + y.resolve(area.height));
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<Matcher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<Matcher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Matcher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Matcher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<RuleAction>,
    /// Workspace the window is placed on (name or index on the target monitor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceRef>,
    /// Monitor the window is placed on (index or configured monitor name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorRef>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<RuleOption>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Errors produced while compiling rules.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    #[error("rule {index}{name}: has no match condition (set exe, class, title or path)")]
    NoCondition { index: usize, name: String },
    #[error("rule {index}{name}: {field} pattern must set exactly one of equals/contains/starts_with/ends_with/regex")]
    InvalidPattern { index: usize, name: String, field: &'static str },
    #[error("rule {index}{name}: invalid {field} regex: {message}")]
    InvalidRegex { index: usize, name: String, field: &'static str, message: String },
    #[error("rule {index}{name}: empty matcher list for {field}")]
    EmptyList { index: usize, name: String, field: &'static str },
}

/// Window property a condition applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Exe,
    Class,
    Title,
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
    pub action: Option<RuleAction>,
    pub workspace: Option<WorkspaceRef>,
    pub monitor: Option<MonitorRef>,
    pub enforce: Enforce,
    pub slot: Option<usize>,
    pub geometry: Option<Geometry>,
    pub sticky: bool,
    pub follow: bool,
    pub transparency: bool,
    pub border: bool,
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
            options: Vec::new(),
            matched: Vec::new(),
        }
    }
}

impl RuleOutcome {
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
#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    rules: Vec<CompiledRule>,
    has_title_conditions: bool,
}

impl RuleSet {
    /// Compiles the rules, validating patterns and regular expressions.
    pub fn compile(rules: &[Rule]) -> Result<Self, RuleError> {
        let mut compiled = Vec::with_capacity(rules.len());
        let mut has_title_conditions = false;
        for (index, rule) in rules.iter().enumerate() {
            let name = rule.name.as_ref().map(|n| format!(" ({n})")).unwrap_or_default();
            let mut conditions = Vec::new();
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
                if field == Field::Title {
                    has_title_conditions = true;
                }
                conditions.push((field, patterns));
            }
            if conditions.is_empty() {
                return Err(RuleError::NoCondition { index, name });
            }
            compiled.push(CompiledRule { conditions, rule: rule.clone() });
        }
        Ok(Self { rules: compiled, has_title_conditions })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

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
    /// earlier ones for every attribute they set; options are accumulated.
    #[must_use]
    pub fn evaluate(&self, w: &WindowInfo) -> RuleOutcome {
        let mut out = RuleOutcome::default();
        if self.rules.is_empty() {
            return out;
        }
        let lowered = [w.exe.to_lowercase(), w.class.to_lowercase(), w.title.to_lowercase(), w.path.to_lowercase()];
        let lower = |f: Field| match f {
            Field::Exe => &lowered[0],
            Field::Class => &lowered[1],
            Field::Title => &lowered[2],
            Field::Path => &lowered[3],
        };
        for (i, r) in self.rules.iter().enumerate() {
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
            if let Some(a) = rule.action {
                out.action = Some(a);
            } else if rule.geometry.is_some() || rule.sticky == Some(true) {
                out.action = Some(RuleAction::Float);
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
    Ignore(&'static str),
    Tile,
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
}

//! Window rules ("fixed places" for applications): creating rules from the windows that are
//! currently open, the simple matcher model of the rule editor, summaries and a live preview
//! of which open windows a rule matches.

use tessera_config::community::Uncovered;
use tessera_core::rules::{Rule, RuleSet};
use tessera_core::snapshot::WindowSnapshot;
use tessera_core::{StateSnapshot, WindowInfo};
use toml::{Table, Value};

/// A window from the daemon's state with its current location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    /// Window handle (for de-duplication).
    pub id: u64,
    /// Executable file name.
    pub exe: String,
    /// Window class.
    pub class: String,
    /// Title.
    pub title: String,
    /// Where it is, e.g. `DELL U2720Q / 2 web` (empty if unknown).
    pub location: String,
    /// Monitor index, if known.
    pub monitor: Option<usize>,
    /// Workspace name, if known.
    pub workspace: Option<String>,
    /// The window floats.
    pub floating: bool,
}

/// Every window of the state snapshot (tiled, floating, sticky, scratchpad and the foreground
/// window), each once.
#[must_use]
pub fn open_windows(state: &StateSnapshot) -> Vec<OpenWindow> {
    let mut out: Vec<OpenWindow> = Vec::new();
    let mut push = |w: &WindowSnapshot, location: String, monitor: Option<usize>, workspace: Option<&str>, floating| {
        if w.exe.is_empty() && w.class.is_empty() {
            return;
        }
        if out.iter().any(|o| o.id == w.id.0) {
            return;
        }
        out.push(OpenWindow {
            id: w.id.0,
            exe: w.exe.clone(),
            class: w.class.clone(),
            title: w.title.clone(),
            location,
            monitor,
            workspace: workspace.map(str::to_owned),
            floating,
        });
    };
    for m in &state.monitors {
        let monitor_name = m.alias.clone().unwrap_or_else(|| m.name.clone());
        for ws in &m.workspaces {
            let location = format!("{} {monitor_name} / {} {}", m.index, ws.index, ws.name);
            for c in &ws.containers {
                for w in &c.windows {
                    push(w, location.clone(), Some(m.index), Some(&ws.name), false);
                }
            }
            for w in &ws.floating {
                push(w, location.clone(), Some(m.index), Some(&ws.name), true);
            }
        }
    }
    for w in &state.sticky {
        push(w, "sticky".into(), None, None, true);
    }
    for w in &state.scratchpad {
        push(w, "scratchpad".into(), None, None, true);
    }
    if let Some(w) = &state.foreground {
        push(w, "not managed".into(), None, None, false);
    }
    out
}

/// Which window properties a new rule matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchBy {
    /// The executable name (all windows of the application).
    Exe,
    /// The window class.
    Class,
    /// Executable and class.
    ExeAndClass,
    /// The executable and a part of the title.
    ExeAndTitle,
}

impl MatchBy {
    /// All choices.
    pub const ALL: [Self; 4] = [Self::Exe, Self::Class, Self::ExeAndClass, Self::ExeAndTitle];

    /// Label for the user interface.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Exe => "Application (executable)",
            Self::Class => "Window class",
            Self::ExeAndClass => "Executable and class",
            Self::ExeAndTitle => "Executable and title text",
        }
    }
}

/// The form for creating a rule from an open window.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleDraft {
    /// Optional rule name.
    pub name: String,
    /// What to match.
    pub match_by: MatchBy,
    /// Title text for [`MatchBy::ExeAndTitle`] (matched with `contains`).
    pub title: String,
    /// `float`, `ignore`, `manage`, `tile` or `None` (default heuristics).
    pub action: Option<String>,
    /// Target monitor (index or configured name).
    pub monitor: Option<Value>,
    /// Target workspace (name or index).
    pub workspace: Option<Value>,
    /// Re-apply the placement whenever the window shows up (not only the first time).
    pub enforce_always: bool,
    /// Switch to the workspace when the window opens there.
    pub follow: bool,
}

impl RuleDraft {
    /// A draft for a window: match the executable, keep it where it is now.
    #[must_use]
    pub fn for_window(w: &OpenWindow) -> Self {
        Self {
            name: String::new(),
            match_by: if w.exe.is_empty() { MatchBy::Class } else { MatchBy::Exe },
            title: w.title.chars().take(40).collect(),
            action: None,
            monitor: None,
            workspace: w.workspace.clone().map(Value::String),
            enforce_always: false,
            follow: false,
        }
    }

    /// The rule as a configuration table.
    #[must_use]
    pub fn to_table(&self, w: &OpenWindow) -> Table {
        let mut t = Table::new();
        let name = self.name.trim();
        if !name.is_empty() {
            t.insert("name".into(), Value::String(name.to_owned()));
        }
        let exe = || Value::String(w.exe.clone());
        let class = || Value::String(w.class.clone());
        match self.match_by {
            MatchBy::Exe => {
                t.insert("exe".into(), exe());
            }
            MatchBy::Class => {
                t.insert("class".into(), class());
            }
            MatchBy::ExeAndClass => {
                t.insert("exe".into(), exe());
                t.insert("class".into(), class());
            }
            MatchBy::ExeAndTitle => {
                t.insert("exe".into(), exe());
                let mut p = Table::new();
                p.insert("contains".into(), Value::String(self.title.clone()));
                t.insert("title".into(), Value::Table(p));
            }
        }
        if let Some(a) = &self.action {
            t.insert("action".into(), Value::String(a.clone()));
        }
        if let Some(m) = &self.monitor {
            t.insert("monitor".into(), m.clone());
        }
        if let Some(ws) = &self.workspace {
            t.insert("workspace".into(), ws.clone());
        }
        if self.enforce_always && (self.monitor.is_some() || self.workspace.is_some()) {
            t.insert("enforce".into(), Value::String("always".into()));
        }
        if self.follow {
            t.insert("follow".into(), Value::Boolean(true));
        }
        t
    }
}

/// Operator of a simple string condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOp {
    /// Equal (case-insensitive unless `case_sensitive`).
    Equals,
    /// Contains.
    Contains,
    /// Starts with.
    StartsWith,
    /// Ends with.
    EndsWith,
    /// Regular expression.
    Regex,
}

impl MatchOp {
    /// All operators.
    pub const ALL: [Self; 5] = [Self::Equals, Self::Contains, Self::StartsWith, Self::EndsWith, Self::Regex];

    /// The key used in the configuration file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::Contains => "contains",
            Self::StartsWith => "starts_with",
            Self::EndsWith => "ends_with",
            Self::Regex => "regex",
        }
    }

    /// Label for the user interface.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Equals => "is",
            Self::Contains => "contains",
            Self::StartsWith => "starts with",
            Self::EndsWith => "ends with",
            Self::Regex => "matches regex",
        }
    }
}

/// A condition that the simple editor can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleMatcher {
    /// Operator.
    pub op: MatchOp,
    /// Operand.
    pub text: String,
    /// Inverted.
    pub negate: bool,
    /// Case-sensitive comparison.
    pub case_sensitive: bool,
}

/// Interprets a matcher value. `None` for lists of matchers or tables with several operators
/// (those are edited as text).
#[must_use]
pub fn simple_matcher(v: &Value) -> Option<SimpleMatcher> {
    match v {
        Value::String(s) => {
            Some(SimpleMatcher { op: MatchOp::Equals, text: s.clone(), negate: false, case_sensitive: false })
        }
        Value::Table(t) => {
            let ops: Vec<(MatchOp, &str)> = MatchOp::ALL
                .iter()
                .filter_map(|op| t.get(op.key()).and_then(Value::as_str).map(|s| (*op, s)))
                .collect();
            let known = |k: &str| MatchOp::ALL.iter().any(|o| o.key() == k) || k == "negate" || k == "case_sensitive";
            if ops.len() != 1 || !t.keys().all(|k| known(k)) {
                return None;
            }
            Some(SimpleMatcher {
                op: ops[0].0,
                text: ops[0].1.to_owned(),
                negate: t.get("negate").and_then(Value::as_bool).unwrap_or(false),
                case_sensitive: t.get("case_sensitive").and_then(Value::as_bool).unwrap_or(false),
            })
        }
        _ => None,
    }
}

/// The value of a simple matcher (a plain string when possible).
#[must_use]
pub fn matcher_value(m: &SimpleMatcher) -> Value {
    if m.op == MatchOp::Equals && !m.negate && !m.case_sensitive {
        return Value::String(m.text.clone());
    }
    let mut t = Table::new();
    t.insert(m.op.key().into(), Value::String(m.text.clone()));
    if m.negate {
        t.insert("negate".into(), Value::Boolean(true));
    }
    if m.case_sensitive {
        t.insert("case_sensitive".into(), Value::Boolean(true));
    }
    Value::Table(t)
}

fn matcher_text(v: &Value) -> String {
    match simple_matcher(v) {
        Some(m) if m.op == MatchOp::Equals && !m.negate => m.text,
        Some(m) => format!("{}{} \"{}\"", if m.negate { "not " } else { "" }, m.op.label(), m.text),
        None => crate::value::display_short(v),
    }
}

/// A one line description of a rule, e.g. `firefox.exe ▶ workspace web, float`.
#[must_use]
pub fn summary(rule: &Table) -> String {
    let mut conditions = Vec::new();
    for key in ["exe", "class", "title", "path"] {
        if let Some(v) = rule.get(key) {
            conditions.push(if key == "exe" { matcher_text(v) } else { format!("{key} {}", matcher_text(v)) });
        }
    }
    let mut effects = Vec::new();
    if let Some(a) = rule.get("action").and_then(Value::as_str) {
        effects.push(a.to_owned());
    }
    if let Some(m) = rule.get("monitor") {
        effects.push(format!("monitor {}", crate::value::display_short(m)));
    }
    if let Some(w) = rule.get("workspace") {
        effects.push(format!("workspace {}", crate::value::display_short(w)));
    }
    if let Some(g) = rule.get("stack").and_then(Value::as_str).map(str::trim).filter(|g| !g.is_empty()) {
        effects.push(format!("stack {g}"));
    }
    if rule.get("geometry").is_some() {
        effects.push("fixed geometry".into());
    }
    if rule.get("sticky").and_then(Value::as_bool) == Some(true) {
        effects.push("sticky".into());
    }
    let what = if conditions.is_empty() { "(no condition)".to_owned() } else { conditions.join(" & ") };
    let summary = if effects.is_empty() { what } else { format!("{what} ▶ {}", effects.join(", ")) };
    match rule.get("name").and_then(Value::as_str).filter(|n| !n.trim().is_empty()) {
        Some(name) => format!("{name}: {summary}"),
        None => summary,
    }
}

/// Indices of the open windows a rule matches. Errors describe why the rule is invalid.
pub fn matching_windows(rule: &Table, windows: &[OpenWindow]) -> Result<Vec<usize>, String> {
    let rule: Rule = Value::Table(rule.clone()).try_into().map_err(|e: toml::de::Error| e.message().to_owned())?;
    let set = RuleSet::compile(std::slice::from_ref(&rule)).map_err(|e| e.to_string())?;
    Ok(windows
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            let info = WindowInfo {
                exe: w.exe.clone(),
                class: w.class.clone(),
                title: w.title.clone(),
                ..WindowInfo::default()
            };
            !set.evaluate(&info).matched.is_empty()
        })
        .map(|(i, _)| i)
        .collect())
}

/// The community `ignore`s that the daemon reports as still in force for some windows of this
/// rule ([`tessera_config::community::Uncovered`]: the rule is named there by its name, or by its
/// conditions).
#[must_use]
pub fn uncovered_for<'a>(rule: &Table, uncovered: &'a [Uncovered]) -> Vec<&'a Uncovered> {
    let Ok(rule) = Value::Table(rule.clone()).try_into::<Rule>() else { return Vec::new() };
    let by = rule.name.clone().unwrap_or_else(|| tessera_config::community::describe(&rule));
    uncovered.iter().filter(|u| u.by == by).collect()
}

/// Workspace names known from the configuration and the running daemon.
#[must_use]
pub fn workspace_names(effective: &Table, state: Option<&StateSnapshot>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |n: &str| {
        if !n.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(n)) {
            out.push(n.to_owned());
        }
    };
    for m in effective.get("monitors").and_then(Value::as_array).into_iter().flatten() {
        for ws in m.get("workspaces").and_then(Value::as_array).into_iter().flatten() {
            if let Some(n) = ws.get("name").and_then(Value::as_str) {
                add(n);
            }
        }
    }
    for n in effective
        .get("general")
        .and_then(|g| g.get("default_workspaces"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(n) = n.as_str() {
            add(n);
        }
    }
    if let Some(s) = state {
        for m in &s.monitors {
            for ws in &m.workspaces {
                add(&ws.name);
            }
        }
    }
    out
}

/// The stack groups the rules use (`rules[*].stack`), in the order of the rules, without
/// surrounding spaces and without repeats (group names ignore case).
#[must_use]
pub fn stack_groups(effective: &Table) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for rule in effective.get("rules").and_then(Value::as_array).into_iter().flatten() {
        let Some(g) = rule.get("stack").and_then(Value::as_str).map(str::trim).filter(|g| !g.is_empty()) else {
            continue;
        };
        if !out.iter().any(|o| o.eq_ignore_ascii_case(g)) {
            out.push(g.to_owned());
        }
    }
    out
}

/// The value the stack group field stores for its text: `None` (no group, the key is removed)
/// for an empty or blank text, which Tessera would ignore anyway.
#[must_use]
pub fn stack_value(text: &str) -> Option<Value> {
    (!text.trim().is_empty()).then(|| Value::String(text.to_owned()))
}

/// Monitor references for rules: configured names first, then indices of live monitors.
#[must_use]
pub fn monitor_choices(effective: &Table, state: Option<&StateSnapshot>) -> Vec<(Value, String)> {
    let mut out: Vec<(Value, String)> = Vec::new();
    for (i, m) in effective.get("monitors").and_then(Value::as_array).into_iter().flatten().enumerate() {
        if let Some(n) = m.get("name").and_then(Value::as_str) {
            out.push((Value::String(n.to_owned()), format!("{n} (configured monitor {i})")));
        }
    }
    match state {
        Some(s) if !s.monitors.is_empty() => {
            for m in &s.monitors {
                let label = format!("Monitor {}: {}", m.index, m.alias.as_deref().unwrap_or(&m.name));
                out.push((Value::Integer(i64::try_from(m.index).unwrap_or(0)), label));
            }
        }
        _ => {
            for i in 0..3 {
                out.push((Value::Integer(i), format!("Monitor {i}")));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_core::snapshot::{ContainerSnapshot, MonitorSnapshot, WorkspaceSnapshot};
    use tessera_core::{Layout, Rect, WindowId};

    fn window(id: u64, exe: &str, class: &str, title: &str) -> WindowSnapshot {
        WindowSnapshot { id: WindowId(id), title: title.into(), exe: exe.into(), class: class.into() }
    }

    fn state() -> StateSnapshot {
        let ws = |index, name: &str, tiled: Vec<WindowSnapshot>, floating| WorkspaceSnapshot {
            index,
            name: name.into(),
            layout: Layout::Bsp,
            monocle: false,
            tiling: true,
            focused_container: 0,
            containers: tiled.into_iter().map(|w| ContainerSnapshot { windows: vec![w], focused: 0 }).collect(),
            floating,
        };
        StateSnapshot {
            monitors: vec![MonitorSnapshot {
                index: 0,
                id: "DEL-1".into(),
                name: "DELL U2720Q".into(),
                alias: Some("main".into()),
                rect: Rect::new(0, 0, 100, 100),
                work_area: Rect::new(0, 0, 100, 100),
                dpi: 96,
                focused_workspace: 0,
                workspaces: vec![
                    ws(0, "code", vec![window(1, "Code.exe", "Chrome_WidgetWin_1", "main.rs - Code")], vec![]),
                    ws(
                        1,
                        "web",
                        vec![window(2, "firefox.exe", "MozillaWindowClass", "Mozilla Firefox")],
                        vec![window(3, "firefox.exe", "MozillaDialogClass", "Library")],
                    ),
                ],
            }],
            foreground: Some(window(2, "firefox.exe", "MozillaWindowClass", "Mozilla Firefox")),
            sticky: vec![window(4, "pip.exe", "PipClass", "Picture-in-Picture")],
            ..StateSnapshot::default()
        }
    }

    #[test]
    fn windows_from_snapshot() {
        let w = open_windows(&state());
        assert_eq!(w.len(), 4, "the foreground window is not listed twice");
        assert_eq!(w[1].location, "0 main / 1 web");
        assert_eq!(w[1].workspace.as_deref(), Some("web"));
        assert!(w[2].floating);
        assert_eq!(w[3].location, "sticky");
    }

    #[test]
    fn rule_from_window() {
        let windows = open_windows(&state());
        let firefox = &windows[1];
        let mut draft = RuleDraft::for_window(firefox);
        assert_eq!(draft.workspace, Some(Value::String("web".into())));
        draft.action = Some("float".into());
        draft.monitor = Some(Value::String("main".into()));
        draft.enforce_always = true;
        let t = draft.to_table(firefox);
        let text = toml::to_string(&t).unwrap();
        assert_eq!(
            text,
            "exe = \"firefox.exe\"\naction = \"float\"\nmonitor = \"main\"\nworkspace = \"web\"\nenforce = \"always\"\n"
        );
        // The rule is valid for the configuration and matches both Firefox windows.
        assert_eq!(matching_windows(&t, &windows).unwrap(), vec![1, 2]);
        draft.match_by = MatchBy::ExeAndClass;
        assert_eq!(matching_windows(&draft.to_table(firefox), &windows).unwrap(), vec![1]);
        draft.match_by = MatchBy::ExeAndTitle;
        draft.title = "Library".into();
        let t = draft.to_table(firefox);
        assert_eq!(t["title"]["contains"].as_str(), Some("Library"));
        assert_eq!(matching_windows(&t, &windows).unwrap(), vec![2]);
        assert!(summary(&t).starts_with("firefox.exe & title contains \"Library\" ▶ float"), "{}", summary(&t));
    }

    /// P8v3-N1: the rule editor finds the community `ignore`s the daemon reports for a rule, by
    /// the rule's name or its conditions.
    #[test]
    fn uncovered_community_ignores_of_a_rule() {
        let item = |by: &str| Uncovered {
            entry: "IntelliJ IDEA".into(),
            conditions: "class = \"SunAwtDialog\"".into(),
            by: by.into(),
            missing: vec!["class".into()],
        };
        let reported = [item("exe = \"idea64.exe\""), item("IDE"), item("other")];
        let unnamed: Table = toml::from_str("exe = \"idea64.exe\"\nworkspace = \"code\"").unwrap();
        assert_eq!(uncovered_for(&unnamed, &reported), [&reported[0]]);
        let named: Table = toml::from_str("name = \"IDE\"\nexe = \"idea64.exe\"\naction = \"tile\"").unwrap();
        assert_eq!(uncovered_for(&named, &reported), [&reported[1]]);
        let bad: Table = toml::from_str("exe = 1").unwrap();
        assert!(uncovered_for(&bad, &reported).is_empty());
    }

    #[test]
    fn invalid_rules_are_reported() {
        let windows = open_windows(&state());
        let empty = Table::new();
        assert!(matching_windows(&empty, &windows).unwrap_err().contains("no match condition"));
        let bad: Table = toml::from_str("title = { regex = \"(\" }").unwrap();
        assert!(matching_windows(&bad, &windows).is_err());
    }

    #[test]
    fn matcher_forms() {
        let plain = Value::String("x.exe".into());
        let m = simple_matcher(&plain).unwrap();
        assert_eq!(m.op, MatchOp::Equals);
        assert_eq!(matcher_value(&m), plain);
        let t: Value = toml::from_str::<Table>("m = { regex = \"^a\", negate = true }").unwrap()["m"].clone();
        let m = simple_matcher(&t).unwrap();
        assert_eq!((m.op, m.negate, m.case_sensitive), (MatchOp::Regex, true, false));
        assert_eq!(matcher_value(&m), t);
        let list: Value = toml::from_str::<Table>("m = [\"a\", { contains = \"b\" }]").unwrap()["m"].clone();
        assert!(simple_matcher(&list).is_none(), "lists are edited as text");
        let two: Value = toml::from_str::<Table>("m = { contains = \"a\", equals = \"b\" }").unwrap()["m"].clone();
        assert!(simple_matcher(&two).is_none());
    }

    #[test]
    fn names_and_monitors() {
        let effective: Table =
            toml::from_str("[general]\ndefault_workspaces = [\"1\", \"2\"]\n[[monitors]]\nname = \"side\"\nworkspaces = [{ name = \"music\" }]\n")
                .unwrap();
        let s = state();
        assert_eq!(workspace_names(&effective, Some(&s)), ["music", "1", "2", "code", "web"]);
        let choices = monitor_choices(&effective, Some(&s));
        assert_eq!(choices[0].0, Value::String("side".into()));
        assert_eq!(choices[1], (Value::Integer(0), "Monitor 0: main".into()));
        assert_eq!(monitor_choices(&Table::new(), None).len(), 3);
    }

    #[test]
    fn stack_groups_of_the_rules() {
        let effective: Table = toml::from_str(
            "[[rules]]\nexe = \"Discord.exe\"\nstack = \"chat\"\n[[rules]]\nexe = \"x.exe\"\n\
             [[rules]]\nexe = \"Spotify.exe\"\nstack = \" media \"\n[[rules]]\nexe = \"Telegram.exe\"\nstack = \"Chat\"\n\
             [[rules]]\nexe = \"y.exe\"\nstack = \"  \"\n",
        )
        .unwrap();
        assert_eq!(stack_groups(&effective), ["chat", "media"]);
        assert!(stack_groups(&Table::new()).is_empty());
        let rules = effective["rules"].as_array().unwrap();
        assert_eq!(summary(rules[0].as_table().unwrap()), "Discord.exe ▶ stack chat");
        assert_eq!(summary(rules[4].as_table().unwrap()), "y.exe", "a blank group is not shown");
        // An emptied field removes the key instead of writing a blank group.
        assert_eq!(stack_value("chat"), Some(Value::String("chat".into())));
        assert_eq!(stack_value(" "), None);
        assert_eq!(stack_value(""), None);
    }
}

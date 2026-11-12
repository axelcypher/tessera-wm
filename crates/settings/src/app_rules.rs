//! The app model of the *App rules* page: the `[[rules]]` entries grouped into applications,
//! the behaviour of an app or window variant as one choice (Tessera decides / Tile / Float /
//! Scratchpad / Ignore) and how it is read from and written to the keys of the file, which keys
//! apply to which behaviour, and "Combine into one app" (several entries of one application
//! become one entry with window variants, only when that behaves the same).
//!
//! Everything works on plain TOML values, so it is unit tested without the user interface.

use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

/// The key of the window variants of an entry.
pub const VARIANTS: &str = "windows";
/// The key that chooses which window variants apply.
pub const WINDOWS_MATCH: &str = "windows_match";

/// What happens with the windows of an app (or of a window variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Behaviour {
    /// No action: Tessera's heuristics decide.
    Auto,
    /// `action = "tile"` (or `manage` without floating keys).
    Tile,
    /// `action = "float"`, or a `geometry` / `sticky = true` without an action.
    Float,
    /// `scratchpad = true`.
    Scratchpad,
    /// `action = "ignore"`.
    Ignore,
}

impl Behaviour {
    /// Every behaviour, in the order of the choice.
    pub const ALL: [Self; 5] = [Self::Auto, Self::Tile, Self::Float, Self::Scratchpad, Self::Ignore];

    /// The label of the choice.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Tessera decides",
            Self::Tile => "Tile",
            Self::Float => "Float",
            Self::Scratchpad => "Scratchpad",
            Self::Ignore => "Ignore",
        }
    }

    /// What the choice does (its tooltip).
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Auto => "No action: Tessera tiles normal windows and floats dialogs and fixed-size windows.",
            Self::Tile => "Tile the windows (action = \"tile\").",
            Self::Float => "Let the windows float (action = \"float\"), optionally at a fixed position and size.",
            Self::Scratchpad => "Send the windows to the scratchpad; toggle-scratchpad shows them (scratchpad = true).",
            Self::Ignore => "Tessera leaves these windows alone (action = \"ignore\").",
        }
    }
}

/// The behaviour of an app or variant and whether it also takes the windows Tessera normally
/// skips (popups, tool windows: `action = "manage"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BehaviourState {
    pub behaviour: Behaviour,
    pub take_skipped: bool,
}

/// The keys that decide the behaviour; a variant without any of them behaves like its app.
pub const BEHAVIOUR_KEYS: [&str; 4] = ["action", "scratchpad", "geometry", "sticky"];

fn action(t: &Table) -> Option<&str> {
    t.get("action").and_then(Value::as_str)
}

fn is_true(t: &Table, key: &str) -> bool {
    t.get(key).and_then(Value::as_bool) == Some(true)
}

/// Whether a `geometry` or `sticky = true` makes the windows float.
fn floating_keys(t: &Table) -> bool {
    t.contains_key("geometry") || is_true(t, "sticky")
}

/// The behaviour the keys of an entry or variant describe.
#[must_use]
pub fn read_behaviour(t: &Table) -> BehaviourState {
    let manage = action(t) == Some("manage");
    let behaviour = match action(t) {
        Some("ignore") => Behaviour::Ignore,
        _ if is_true(t, "scratchpad") => Behaviour::Scratchpad,
        Some("tile") => Behaviour::Tile,
        Some("float") => Behaviour::Float,
        Some("manage") if floating_keys(t) => Behaviour::Float,
        Some("manage") => Behaviour::Tile,
        _ if floating_keys(t) => Behaviour::Float,
        _ => Behaviour::Auto,
    };
    BehaviourState { behaviour, take_skipped: manage && behaviour != Behaviour::Ignore }
}

/// The behaviour of a window variant: `None` ("Same as app") when it sets none of the
/// [`BEHAVIOUR_KEYS`].
#[must_use]
pub fn variant_behaviour(t: &Table) -> Option<BehaviourState> {
    BEHAVIOUR_KEYS.iter().any(|k| t.contains_key(*k)).then(|| read_behaviour(t))
}

/// Why "Also take windows Tessera normally skips" cannot be switched on for `behaviour` with the
/// keys of `t` (`None`: it can).
#[must_use]
pub fn take_unavailable(t: &Table, behaviour: Behaviour) -> Option<&'static str> {
    match behaviour {
        Behaviour::Tile | Behaviour::Scratchpad => None,
        Behaviour::Float if floating_keys(t) => None,
        Behaviour::Float => Some(
            "Set a fixed position and size or \"On every workspace\" first: without them, taking these windows \
             would tile them.",
        ),
        Behaviour::Auto => Some("Choose Tile, Float or Scratchpad first."),
        Behaviour::Ignore => Some("Ignored windows are not managed at all."),
    }
}

/// Writes a behaviour (`None`: "Same as app" of a variant) into `t`, keeping every other key.
///
/// * Tessera decides / Same as app: removes `action`, `scratchpad`, `geometry` and `sticky`.
/// * Tile: `action = "tile"`, or `"manage"` with `take`; removes `scratchpad`. With `take` it
///   also removes `geometry` and `sticky` (with them `manage` would float the windows).
/// * Float: `action = "float"`, or `"manage"` only with `take` and a `geometry` or
///   `sticky = true` (`manage` without them would tile); removes `scratchpad`.
/// * Scratchpad: `scratchpad = true`; removes `action`, or sets `"manage"` with `take`.
/// * Ignore: `action = "ignore"`; removes `scratchpad`.
pub fn write_behaviour(t: &mut Table, behaviour: Option<Behaviour>, take: bool) {
    let set_action = |t: &mut Table, a: &str| {
        t.insert("action".into(), Value::String(a.to_owned()));
    };
    match behaviour {
        None | Some(Behaviour::Auto) => {
            for k in BEHAVIOUR_KEYS {
                t.remove(k);
            }
        }
        Some(Behaviour::Tile) => {
            t.remove("scratchpad");
            if take {
                t.remove("geometry");
                t.remove("sticky");
            }
            set_action(t, if take { "manage" } else { "tile" });
        }
        Some(Behaviour::Float) => {
            t.remove("scratchpad");
            let manage = take && floating_keys(t);
            set_action(t, if manage { "manage" } else { "float" });
        }
        Some(Behaviour::Scratchpad) => {
            t.insert("scratchpad".into(), Value::Boolean(true));
            if take {
                set_action(t, "manage");
            } else {
                t.remove("action");
            }
        }
        Some(Behaviour::Ignore) => {
            t.remove("scratchpad");
            set_action(t, "ignore");
        }
    }
}

/// Removes `key` from `t` without changing a floating behaviour: removing the last of `geometry`
/// and `sticky = true` from `action = "manage"` would tile the windows, so the action becomes
/// `float` then.
pub fn remove_keeping_behaviour(t: &mut Table, key: &str) {
    let before = read_behaviour(t);
    t.remove(key);
    if before.behaviour == Behaviour::Float && read_behaviour(t).behaviour != Behaviour::Float {
        t.insert("action".into(), Value::String("float".into()));
    }
}

/// What decides whether a key applies to an app or variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applies {
    /// The behaviour in effect (a variant's own, or its app's for "Same as app").
    pub behaviour: Behaviour,
    /// A monitor or workspace is set (for a variant: by it or by its app).
    pub placed: bool,
    /// `sticky = true` is in effect.
    pub sticky: bool,
}

impl Applies {
    /// For an entry `t`.
    #[must_use]
    pub fn of_app(t: &Table) -> Self {
        Self { behaviour: read_behaviour(t).behaviour, placed: placed(t), sticky: is_true(t, "sticky") }
    }

    /// For the variant `v` of the entry `app`.
    #[must_use]
    pub fn of_variant(app: &Table, v: &Table) -> Self {
        let behaviour = variant_behaviour(v).map_or_else(|| read_behaviour(app).behaviour, |b| b.behaviour);
        let sticky = v.get("sticky").and_then(Value::as_bool).unwrap_or_else(|| is_true(app, "sticky"));
        Self { behaviour, placed: placed(v) || placed(app), sticky }
    }
}

/// Whether `t` sets a monitor or workspace.
#[must_use]
pub fn placed(t: &Table) -> bool {
    t.contains_key("monitor") || t.contains_key("workspace")
}

/// The keys whose effect depends on the behaviour, in the order of the editor.
pub const BEHAVIOUR_DEPENDENT: [&str; 12] = [
    "monitor",
    "workspace",
    "enforce",
    "follow",
    "slot",
    "stack",
    "geometry",
    "sticky",
    "titlebar",
    "border",
    "transparency",
    "options",
];

/// Why `key` has no effect with `a` (e.g. "no effect with Float"); `None` when it applies.
#[must_use]
pub fn no_effect(key: &str, a: Applies) -> Option<String> {
    let with = |b: Behaviour| Some(format!("no effect with {}", b.label()));
    let b = a.behaviour;
    if b == Behaviour::Ignore && BEHAVIOUR_DEPENDENT.contains(&key) {
        return with(b);
    }
    match key {
        "monitor" | "workspace" | "enforce" | "follow" if b == Behaviour::Scratchpad => with(b),
        "slot" | "stack" if matches!(b, Behaviour::Float | Behaviour::Scratchpad) => with(b),
        "geometry" if matches!(b, Behaviour::Tile | Behaviour::Auto) => with(b),
        "sticky" if !matches!(b, Behaviour::Float) => with(b),
        "workspace" | "follow" if a.sticky => Some("no effect with \"On every workspace\"".to_owned()),
        "enforce" | "follow" if !a.placed => Some("no effect without a monitor or workspace".to_owned()),
        _ => None,
    }
}

/// How many of the keys under "More options" are set: title bar, focus border, transparency,
/// compatibility options, taking skipped windows and, for an entry, its own extra conditions and
/// `windows_match`.
#[must_use]
pub fn more_options_set(t: &Table, entry: bool) -> usize {
    let mut n = ["titlebar", "border", "transparency"].iter().filter(|k| t.contains_key(**k)).count();
    n += usize::from(t.get("options").and_then(Value::as_array).is_some_and(|o| !o.is_empty()));
    n += usize::from(action(t) == Some("manage"));
    if entry {
        n += ["class", "title", "path"].iter().filter(|k| t.contains_key(**k)).count();
        n += usize::from(t.contains_key(WINDOWS_MATCH));
    }
    n
}

/// The executable of an entry when it is a plain string (`exe = "chrome.exe"`).
#[must_use]
pub fn simple_exe(t: &Table) -> Option<&str> {
    t.get("exe").and_then(Value::as_str)
}

/// How an app of the list is identified across frames.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AppKey {
    /// The entries with this plain executable (lower case).
    Exe(String),
    /// A single entry (a complex executable condition, a path, or a plain window rule).
    Rule(usize),
}

/// An app of the list: one or more `[[rules]]` entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub key: AppKey,
    /// The entries, in file order.
    pub rules: Vec<usize>,
    /// The name shown: the first entry's `name`, else the executable without `.exe`.
    pub name: String,
    /// The plain executable as written (for its icon).
    pub exe: Option<String>,
    /// An entry without `exe`/`path` (listed under "Other window rules").
    pub other: bool,
}

/// The executable without its `.exe`.
#[must_use]
pub fn exe_stem(exe: &str) -> &str {
    let n = exe.len();
    if n > 4 && exe.is_char_boundary(n - 4) && exe[n - 4..].eq_ignore_ascii_case(".exe") { &exe[..n - 4] } else { exe }
}

fn name_of(t: &Table) -> Option<&str> {
    t.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty())
}

/// The entries grouped into apps: entries with the same plain executable (ignoring case) are one
/// app; an entry with another `exe` or `path` condition is an app of its own; entries without
/// either are "other window rules". Apps are sorted by name, the other rules follow in file
/// order.
#[must_use]
pub fn apps(rules: &[Value]) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    let mut others: Vec<App> = Vec::new();
    for (i, rule) in rules.iter().enumerate() {
        let empty = Table::new();
        let t = rule.as_table().unwrap_or(&empty);
        if let Some(exe) = simple_exe(t) {
            let key = AppKey::Exe(exe.to_lowercase());
            if let Some(app) = apps.iter_mut().find(|a| a.key == key) {
                app.rules.push(i);
                if app.name == exe_stem(app.exe.as_deref().unwrap_or_default())
                    && let Some(n) = name_of(t)
                {
                    n.clone_into(&mut app.name);
                }
                continue;
            }
            let name = name_of(t).unwrap_or_else(|| exe_stem(exe)).to_owned();
            apps.push(App { key, rules: vec![i], name, exe: Some(exe.to_owned()), other: false });
        } else {
            let other = !t.contains_key("exe") && !t.contains_key("path");
            let name = name_of(t).map_or_else(|| crate::rules::conditions_text(t), str::to_owned);
            let app = App { key: AppKey::Rule(i), rules: vec![i], name, exe: None, other };
            if other { others.push(app) } else { apps.push(app) }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.extend(others);
    apps
}

/// The app that contains the entry `index`.
#[must_use]
pub fn app_of(apps: &[App], index: usize) -> Option<&App> {
    apps.iter().find(|a| a.rules.contains(&index))
}

/// `"Media / Chrome"`, `"Chrome"` or `"Media"`: where the windows go.
#[must_use]
pub fn placement_text(t: &Table) -> Option<String> {
    let short = |k: &str| t.get(k).map(crate::value::display_short);
    match (short("monitor"), short("workspace")) {
        (Some(m), Some(w)) => Some(format!("{m} / {w}")),
        (m, w) => m.or(w),
    }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The summary line of an app in the list, e.g. `Tile · Comms · 2 variants` or `Tile · 2 rules`.
#[must_use]
pub fn app_summary(rules: &[Value], app: &App) -> String {
    let empty = Table::new();
    let first = app.rules.first().and_then(|i| rules.get(*i)).and_then(Value::as_table).unwrap_or(&empty);
    let mut parts = vec![read_behaviour(first).behaviour.label().to_owned()];
    if app.rules.len() > 1 {
        parts.push(plural(app.rules.len(), "rule"));
        return parts.join(" · ");
    }
    if read_behaviour(first).behaviour != Behaviour::Ignore
        && let Some(p) = placement_text(first)
    {
        parts.push(p);
    }
    let variants = first.get(VARIANTS).and_then(Value::as_array).map_or(0, Vec::len);
    if variants > 0 {
        parts.push(plural(variants, "variant"));
    }
    parts.join(" · ")
}

/// Whether the app matches the search text (its name, executable, conditions and keys, also of
/// its variants), ignoring case.
#[must_use]
pub fn app_matches(rules: &[Value], app: &App, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let mut hay = app.name.to_lowercase();
    for t in app.rules.iter().filter_map(|i| rules.get(*i)).filter_map(Value::as_table) {
        hay.push('\n');
        hay.push_str(&crate::rules::summary(t).to_lowercase());
        for v in t.get(VARIANTS).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_table) {
            hay.push('\n');
            hay.push_str(&crate::rules::summary(v).to_lowercase());
        }
    }
    hay.contains(&q)
}

/// The result of [`combine`].
#[derive(Debug, Clone, PartialEq)]
pub struct Combined {
    /// The combined entry.
    pub table: Table,
    /// How many entries became the app's defaults.
    pub defaults: usize,
    /// How many entries became window variants.
    pub variants: usize,
}

const PLACEMENT: [&str; 3] = ["workspace", "monitor", "enforce"];
const ACTIONISH: [&str; 4] = ["action", "geometry", "sticky", "scratchpad"];
const FIELDS: [&str; 9] =
    ["slot", "stack", "geometry", "sticky", "scratchpad", "follow", "transparency", "border", "titlebar"];

/// The most entries of one app [`combine`] checks (every combination of their windows).
const MAX_VARIANTS: usize = 10;

fn label(rules: &[Value], i: usize) -> String {
    let empty = Table::new();
    let t = rules.get(i).and_then(Value::as_table).unwrap_or(&empty);
    match name_of(t) {
        Some(n) => format!("rule {} ({n})", i + 1),
        None => format!("rule {} ({})", i + 1, crate::rules::conditions_text(t)),
    }
}

/// The groups of keys whose order matters between two entries that set them.
fn key_groups(t: &Table) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    if ACTIONISH.iter().any(|k| t.contains_key(*k)) {
        out.insert("action");
    }
    if PLACEMENT.iter().any(|k| t.contains_key(*k)) {
        out.insert("placement");
    }
    for k in ["slot", "stack", "follow", "transparency", "border", "titlebar"] {
        if t.contains_key(k) {
            out.insert(k);
        }
    }
    out
}

/// The action an entry sets: its `action`, or `float` for a geometry, `sticky = true` or
/// `scratchpad = true` (as Tessera reads it).
fn effective_action(t: &Table) -> Option<String> {
    action(t).map(str::to_owned).or_else(|| (floating_keys(t) || is_true(t, "scratchpad")).then(|| "float".to_owned()))
}

/// What the matching entries give a window (the merge of the rule engine).
#[derive(Debug, Clone, Default, PartialEq)]
struct Outcome {
    action: Option<String>,
    forced: bool,
    fields: BTreeMap<&'static str, Value>,
    options: BTreeSet<String>,
}

impl Outcome {
    fn merge(&mut self, t: &Table) {
        for k in ["workspace", "monitor"] {
            if let Some(v) = t.get(k) {
                self.fields.insert(k, v.clone());
            }
        }
        if placed(t) {
            let e = t.get("enforce").cloned().unwrap_or_else(|| Value::String("initial".into()));
            self.fields.insert("enforce", e);
        }
        for k in FIELDS {
            let v = match (k, t.get(k)) {
                ("stack", Some(v)) => match v.as_str().map(str::trim).filter(|g| !g.is_empty()) {
                    Some(g) => Value::String(g.to_lowercase()),
                    None => continue,
                },
                (_, Some(v)) => v.clone(),
                (_, None) => continue,
            };
            self.fields.insert(k, v);
        }
        for o in t.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            self.options.insert(o.to_owned());
        }
    }

    fn same(&self, other: &Self) -> bool {
        let ignored = |o: &Self| o.action.as_deref() == Some("ignore");
        (ignored(self) && ignored(other)) || self == other
    }
}

/// Separate entries of one app: every matching one is a rule of its own (an `ignore` wins, the
/// last other action decides; any `manage` takes the skipped windows).
fn flat_outcome(members: &[&Table]) -> Outcome {
    let mut out = Outcome::default();
    for t in members {
        out.merge(t);
    }
    let actions: Vec<String> = members.iter().filter_map(|t| effective_action(t)).collect();
    out.forced = actions.iter().any(|a| a == "manage");
    out.action = if actions.iter().any(|a| a == "ignore") { Some("ignore".into()) } else { actions.last().cloned() };
    out
}

/// The flat rule of the variant `v` of `app` (as `tessera_core::rules::Rule::expand` builds it).
fn variant_flat(app: &Table, v: &Table) -> Table {
    let mut t = v.clone();
    let carries = placed(v) || v.contains_key("enforce");
    for k in ["workspace", "monitor"] {
        match (carries, v.get(k).or_else(|| app.get(k))) {
            (true, Some(x)) => {
                t.insert(k.into(), x.clone());
            }
            _ => {
                t.remove(k);
            }
        }
    }
    if let Some(e) = v.get("enforce").or_else(|| app.get("enforce")) {
        t.insert("enforce".into(), e.clone());
    }
    t
}

/// One entry with variants: the last matching member that sets an action decides.
fn combined_outcome(app: &Table, variants: &[&Table]) -> Outcome {
    let flats: Vec<Table> = variants.iter().map(|v| variant_flat(app, v)).collect();
    let mut out = Outcome::default();
    out.merge(app);
    for f in &flats {
        out.merge(f);
    }
    out.action = std::iter::once(app).chain(flats.iter()).filter_map(effective_action).next_back();
    out.forced = out.action.as_deref() == Some("manage");
    out
}

/// Combines the entries `members` (indices into `rules`, the entries of one app with the same
/// plain executable) into one entry: the entries without `class`/`title` become the app's
/// defaults (merged in order, later keys win, `options` united, `enforce` from the last one that
/// places the windows), the others become window variants in file order. Refused (with the
/// reason) when the result would not behave the same: an entry of another app between the
/// members could match the same windows and sets what a moved member sets; a merge changes what
/// some windows get (e.g. an `ignore` that would no longer win, a variant before a default that
/// sets the same key differently); the entries differ in `path`; or one has variants already.
pub fn combine(rules: &[Value], members: &[usize]) -> Result<Combined, String> {
    let mut members = members.to_vec();
    members.sort_unstable();
    members.dedup();
    if members.len() < 2 {
        return Err("There is only one rule.".into());
    }
    let mut tables: Vec<(usize, &Table)> = Vec::new();
    for &i in &members {
        let t = rules.get(i).and_then(Value::as_table).ok_or_else(|| format!("{} is not a table.", label(rules, i)))?;
        tables.push((i, t));
    }
    let Some(exe) = tables.first().and_then(|(_, t)| simple_exe(t)) else {
        return Err("The rules do not name one executable.".into());
    };
    let exe_key = exe.to_lowercase();
    if let Some((i, _)) = tables.iter().find(|(_, t)| simple_exe(t).map(str::to_lowercase).as_deref() != Some(&exe_key))
    {
        return Err(format!("{} names another executable.", label(rules, *i)));
    }
    if let Some((i, _)) = tables.iter().find(|(_, t)| t.contains_key(VARIANTS)) {
        return Err(format!("{} has window variants already; combine the others into it by hand.", label(rules, *i)));
    }
    let path = tables[0].1.get("path");
    if let Some((i, _)) = tables.iter().find(|(_, t)| t.get("path") != path) {
        return Err(format!("{} has another path condition, so it may match other windows.", label(rules, *i)));
    }
    // P15v3-M1: with `match = "any"` the path is one of the alternatives; in the combined entry it
    // would be the app's condition, which every variant has to meet as well.
    if path.is_some()
        && let Some((i, _)) = tables.iter().find(|(_, t)| {
            // P15v4-N1: only where the path is one of several alternatives (with a class or title).
            t.get("match").and_then(Value::as_str) == Some("any")
                && (t.contains_key("class") || t.contains_key("title"))
        })
    {
        return Err(format!(
            "{} matches any of its conditions, the path among them: in one app the path would have to match \
             always.",
            label(rules, *i)
        ));
    }
    // Entries of other apps between the members keep their place; the members move to the first.
    let first = members[0];
    for &(m, mt) in tables.iter().skip(1) {
        for x in (first + 1)..m {
            if members.contains(&x) {
                continue;
            }
            let Some(xt) = rules.get(x).and_then(Value::as_table) else { continue };
            if simple_exe(xt).is_some_and(|e| e.to_lowercase() != exe_key) {
                continue;
            }
            if let Some(k) = key_groups(xt).intersection(&key_groups(mt)).next() {
                let what = if *k == "placement" { "the placement" } else { k };
                return Err(format!(
                    "{} lies between the rules of this app, may match the same windows and sets {what} like {}: \
                     combining would move {} before it.",
                    label(rules, x),
                    label(rules, m),
                    label(rules, m)
                ));
            }
        }
    }
    let narrows = |t: &Table| t.contains_key("class") || t.contains_key("title");
    let defaults: Vec<(usize, &Table)> = tables.iter().copied().filter(|(_, t)| !narrows(t)).collect();
    let variants: Vec<(usize, &Table)> = tables.iter().copied().filter(|(_, t)| narrows(t)).collect();
    if variants.len() > MAX_VARIANTS {
        return Err(format!("More than {MAX_VARIANTS} rules with a class or title condition: combine them by hand."));
    }
    if let Some((i, _)) = variants.iter().find(|(_, t)| t.contains_key("enforce") && !placed(t)) {
        return Err(format!(
            "{} sets enforce without a monitor or workspace: as a window variant it would apply the app's placement.",
            label(rules, *i)
        ));
    }
    // The app's defaults.
    let mut app = Table::new();
    if let Some(n) = defaults.iter().find_map(|(_, t)| t.get("name")) {
        app.insert("name".into(), n.clone());
    }
    app.insert("exe".into(), Value::String(exe.to_owned()));
    if let Some(p) = path {
        app.insert("path".into(), p.clone());
    }
    let mut options: Vec<Value> = Vec::new();
    let mut enforce: Option<Value> = None;
    for (_, t) in &defaults {
        for (k, v) in *t {
            match k.as_str() {
                // `windows_match` of a rule without variants has no effect; in the combined rule
                // it would decide which of the variants apply.
                "name" | "exe" | "path" | "enforce" | "windows_match" => {}
                "options" => {
                    for o in v.as_array().into_iter().flatten() {
                        if !options.contains(o) {
                            options.push(o.clone());
                        }
                    }
                }
                _ => {
                    app.insert(k.clone(), v.clone());
                }
            }
        }
        if placed(t) {
            enforce = t.get("enforce").cloned();
        }
    }
    if let Some(e) = enforce {
        app.insert("enforce".into(), e);
    }
    if !options.is_empty() {
        app.insert("options".into(), Value::Array(options));
    }
    let app_always = app.get("enforce").and_then(Value::as_str) == Some("always");
    let mut windows: Vec<Table> = Vec::new();
    for (_, t) in &variants {
        let mut v: Table = (*t).clone();
        v.remove("exe");
        v.remove("path");
        // Not a key of a variant (and without effect in a rule without variants).
        v.remove("windows_match");
        if placed(&v) && !v.contains_key("enforce") && app_always {
            v.insert("enforce".into(), Value::String("initial".into()));
        }
        windows.push(v);
    }
    // Every combination of variants a window may match: the same outcome both ways.
    let base: Vec<(usize, &Table)> = defaults.clone();
    for mask in 0u32..(1u32 << variants.len()) {
        let chosen: Vec<usize> = (0..variants.len()).filter(|j| mask & (1 << j) != 0).collect();
        let mut flat: Vec<(usize, &Table)> = base.clone();
        flat.extend(chosen.iter().map(|j| variants[*j]));
        flat.sort_by_key(|(i, _)| *i);
        let before = flat_outcome(&flat.iter().map(|(_, t)| *t).collect::<Vec<_>>());
        let after = combined_outcome(&app, &chosen.iter().map(|j| &windows[*j]).collect::<Vec<_>>());
        if !before.same(&after) {
            return Err(difference(rules, &chosen.iter().map(|j| variants[*j].0).collect::<Vec<_>>(), &before, &after));
        }
    }
    if !windows.is_empty() {
        app.insert(VARIANTS.into(), Value::Array(windows.into_iter().map(Value::Table).collect()));
    }
    Ok(Combined { table: app, defaults: defaults.len(), variants: variants.len() })
}

/// Why combining changes the outcome for windows that match the entries `matched`.
fn difference(rules: &[Value], matched: &[usize], before: &Outcome, after: &Outcome) -> String {
    let which = if matched.is_empty() {
        "the app's windows".to_owned()
    } else {
        let names: Vec<String> = matched.iter().map(|i| label(rules, *i)).collect();
        format!("windows that match {}", names.join(" and "))
    };
    let show = |a: &Option<String>| a.clone().unwrap_or_else(|| "none".into());
    let what = if before.action != after.action {
        format!("the action would be {} instead of {}", show(&after.action), show(&before.action))
    } else if before.forced != after.forced {
        "the skipped windows (action = \"manage\") would be taken differently".to_owned()
    } else if let Some(k) =
        before.fields.keys().chain(after.fields.keys()).find(|k| before.fields.get(*k) != after.fields.get(*k))
    {
        let v = |o: &Outcome| o.fields.get(k).map_or_else(|| "not set".to_owned(), crate::value::display_short);
        format!("{k} would be {} instead of {}", v(after), v(before))
    } else {
        "the compatibility options would differ".to_owned()
    };
    format!("Combining would change what happens: for {which}, {what}.")
}

/// Replaces the members of an app by their combined entry (at the place of the first member).
#[must_use]
pub fn combined_rules(rules: &[Value], members: &[usize], combined: Table) -> Vec<Value> {
    let first = members.iter().copied().min().unwrap_or(0);
    let mut out = Vec::with_capacity(rules.len());
    for (i, r) in rules.iter().enumerate() {
        if i == first {
            out.push(Value::Table(combined.clone()));
        } else if !members.contains(&i) {
            out.push(r.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn t(text: &str) -> Table {
        toml::from_str(text).unwrap()
    }

    fn rules(text: &str) -> Vec<Value> {
        t(text)["rules"].as_array().unwrap().clone()
    }

    fn state(b: Behaviour, take: bool) -> BehaviourState {
        BehaviourState { behaviour: b, take_skipped: take }
    }

    #[test]
    fn grouping_into_apps() {
        let r = rules(
            "[[rules]]\nexe = \"chrome.exe\"\naction = \"tile\"\n\
             [[rules]]\nclass = \"OperationStatusWindow\"\naction = \"float\"\n\
             [[rules]]\nexe = \"Chrome.exe\"\ntitle = { contains = \"YouTube\" }\n\
             [[rules]]\nname = \"Notes\"\nexe = \"obsidian.exe\"\n\
             [[rules]]\nexe = { regex = \"^steam\" }\n\
             [[rules]]\npath = { starts_with = \"D:\\\\Games\" }\n",
        );
        let a = apps(&r);
        let names: Vec<&str> = a.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "chrome",
                "matches regex \"^steam\"",
                "Notes",
                "path starts with \"D:\\Games\"",
                "class OperationStatusWindow"
            ]
        );
        assert_eq!(a[0].rules, [0, 2], "the same plain executable, ignoring case");
        assert_eq!(a[0].key, AppKey::Exe("chrome.exe".into()));
        assert_eq!(a[0].exe.as_deref(), Some("chrome.exe"));
        assert!(a[4].other && !a[1].other && !a[3].other);
        assert_eq!(app_of(&a, 2).map(|a| a.rules.clone()), Some(vec![0, 2]));
        assert_eq!(app_summary(&r, &a[0]), "Tile · 2 rules");
        assert!(app_matches(&r, &a[0], "youtube"), "conditions of every entry");
        assert!(app_matches(&r, &a[2], "notes") && app_matches(&r, &a[2], "OBSIDIAN"));
        assert!(!app_matches(&r, &a[2], "chrome"));
        assert_eq!(exe_stem("Discord.EXE"), "Discord");
        assert_eq!(exe_stem("x"), "x");
        // A name of a later entry names an app whose first entry has none.
        let r =
            rules("[[rules]]\nexe = \"obs64.exe\"\n[[rules]]\nname = \"OBS\"\nexe = \"obs64.exe\"\nclass = \"x\"\n");
        assert_eq!(apps(&r)[0].name, "OBS");
        assert!(apps(&[]).is_empty());
    }

    #[test]
    fn summary_line_of_an_app() {
        let r = rules(
            "[[rules]]\nexe = \"discord.exe\"\naction = \"tile\"\nmonitor = \"Comms\"\nworkspace = \"Comms\"\n\
             [[rules.windows]]\ntitle = \"a\"\n[[rules.windows]]\nclass = \"b\"\n\
             [[rules]]\nexe = \"x.exe\"\naction = \"ignore\"\nworkspace = 2\n",
        );
        let a = apps(&r);
        assert_eq!(app_summary(&r, &a[0]), "Tile · Comms / Comms · 2 variants");
        assert_eq!(app_summary(&r, &a[1]), "Ignore", "no placement for ignored windows");
    }

    #[test]
    fn reading_the_behaviour() {
        let cases = [
            ("", state(Behaviour::Auto, false)),
            ("action = \"ignore\"\nscratchpad = true", state(Behaviour::Ignore, false)),
            ("scratchpad = true", state(Behaviour::Scratchpad, false)),
            ("scratchpad = true\naction = \"manage\"", state(Behaviour::Scratchpad, true)),
            ("action = \"tile\"", state(Behaviour::Tile, false)),
            ("action = \"float\"", state(Behaviour::Float, false)),
            ("action = \"manage\"\ngeometry = { width = 1, height = 1 }", state(Behaviour::Float, true)),
            ("action = \"manage\"\nsticky = true", state(Behaviour::Float, true)),
            ("action = \"manage\"\nsticky = false", state(Behaviour::Tile, true)),
            ("action = \"manage\"", state(Behaviour::Tile, true)),
            ("geometry = { width = 1, height = 1 }", state(Behaviour::Float, false)),
            ("sticky = true", state(Behaviour::Float, false)),
            ("sticky = false", state(Behaviour::Auto, false)),
        ];
        for (text, want) in cases {
            assert_eq!(read_behaviour(&t(text)), want, "{text}");
        }
        assert_eq!(variant_behaviour(&t("title = \"x\"\nworkspace = 1")), None, "same as app");
        assert_eq!(variant_behaviour(&t("title = \"x\"\nsticky = true")), Some(state(Behaviour::Float, false)));
    }

    #[test]
    fn writing_the_behaviour() {
        let geometry = "geometry = { width = \"50%\", height = \"50%\" }\n";
        let write = |text: &str, b: Option<Behaviour>, take: bool| {
            let mut x = t(text);
            write_behaviour(&mut x, b, take);
            x
        };
        // Every choice reads back as written.
        for start in ["", "action = \"ignore\"", "scratchpad = true\naction = \"manage\"", geometry, "sticky = true"] {
            for b in Behaviour::ALL {
                for take in [false, true] {
                    let x = write(start, Some(b), take);
                    let available = take_unavailable(&x, b).is_none();
                    let want = state(b, take && available && b != Behaviour::Auto);
                    if b == Behaviour::Float && take && !floating_keys(&t(start)) {
                        assert_eq!(read_behaviour(&x), state(b, false), "{start} {b:?}: manage would tile");
                    } else {
                        assert_eq!(read_behaviour(&x), want, "{start} {b:?} {take}");
                    }
                }
            }
        }
        let x = write(&format!("{geometry}workspace = 1\nscratchpad = true"), Some(Behaviour::Auto), false);
        assert_eq!(x, t("workspace = 1"), "Tessera decides removes the floating keys only");
        let x = write(geometry, Some(Behaviour::Tile), false);
        assert_eq!(x["action"].as_str(), Some("tile"));
        assert!(x.contains_key("geometry"), "kept (shown as having no effect)");
        let x = write(geometry, Some(Behaviour::Tile), true);
        assert_eq!(x, t("action = \"manage\""), "manage with a geometry would float");
        let x = write("action = \"tile\"", Some(Behaviour::Float), true);
        assert_eq!(x["action"].as_str(), Some("float"), "manage without floating keys would tile");
        assert!(take_unavailable(&x, Behaviour::Float).is_some());
        let x = write(geometry, Some(Behaviour::Float), true);
        assert_eq!(x["action"].as_str(), Some("manage"));
        let x = write("action = \"float\"", Some(Behaviour::Scratchpad), false);
        assert_eq!(x, t("scratchpad = true"));
        let x = write("scratchpad = true\nworkspace = 1", Some(Behaviour::Ignore), false);
        assert_eq!(x, t("workspace = 1\naction = \"ignore\""));
        let x = write("title = \"x\"\naction = \"float\"\nsticky = true\nslot = 1", None, false);
        assert_eq!(x, t("title = \"x\"\nslot = 1"), "same as app");
        // Removing the last floating key of `manage` keeps the windows floating.
        let mut x = t(&format!("action = \"manage\"\n{geometry}"));
        remove_keeping_behaviour(&mut x, "geometry");
        assert_eq!(x, t("action = \"float\""));
        let mut x = t(&format!("action = \"manage\"\nsticky = true\n{geometry}"));
        remove_keeping_behaviour(&mut x, "geometry");
        assert_eq!(read_behaviour(&x), state(Behaviour::Float, true), "sticky keeps it floating");
        let mut x = t("action = \"tile\"\nslot = 1");
        remove_keeping_behaviour(&mut x, "slot");
        assert_eq!(x, t("action = \"tile\""));
    }

    #[test]
    fn which_keys_apply() {
        let a = |b, placed, sticky| Applies { behaviour: b, placed, sticky };
        for key in BEHAVIOUR_DEPENDENT {
            assert!(no_effect(key, a(Behaviour::Ignore, true, false)).is_some(), "{key}");
        }
        let scratch = a(Behaviour::Scratchpad, true, false);
        for key in ["monitor", "workspace", "enforce", "follow", "slot", "stack", "sticky"] {
            assert_eq!(no_effect(key, scratch).as_deref(), Some("no effect with Scratchpad"), "{key}");
        }
        for key in ["geometry", "titlebar", "border", "transparency", "options"] {
            assert_eq!(no_effect(key, scratch), None, "{key}");
        }
        let float = a(Behaviour::Float, true, false);
        assert_eq!(no_effect("slot", float).as_deref(), Some("no effect with Float"));
        for key in ["monitor", "workspace", "enforce", "follow", "geometry", "sticky"] {
            assert_eq!(no_effect(key, float), None, "{key}");
        }
        let sticky = a(Behaviour::Float, true, true);
        assert!(no_effect("workspace", sticky).is_some() && no_effect("follow", sticky).is_some());
        assert!(no_effect("monitor", sticky).is_none());
        for b in [Behaviour::Tile, Behaviour::Auto] {
            for key in ["monitor", "workspace", "enforce", "follow", "slot", "stack", "titlebar"] {
                assert_eq!(no_effect(key, a(b, true, false)), None, "{b:?} {key}");
            }
            assert!(
                no_effect("geometry", a(b, true, false)).is_some() && no_effect("sticky", a(b, true, false)).is_some()
            );
        }
        let unplaced = a(Behaviour::Tile, false, false);
        assert_eq!(no_effect("enforce", unplaced).as_deref(), Some("no effect without a monitor or workspace"));
        assert!(no_effect("follow", unplaced).is_some() && no_effect("workspace", unplaced).is_none());
        // A variant: the app's behaviour for "Same as app", the app's placement and sticky.
        let app = t("exe = \"a.exe\"\naction = \"float\"\nworkspace = 1\nsticky = true");
        let v = Applies::of_variant(&app, &t("title = \"x\""));
        assert_eq!(v, a(Behaviour::Float, true, true));
        let v = Applies::of_variant(&app, &t("title = \"x\"\naction = \"tile\"\nsticky = false"));
        assert_eq!(v, a(Behaviour::Tile, true, false));
        assert_eq!(more_options_set(&t("titlebar = false\noptions = [\"layered\"]\naction = \"manage\""), false), 3);
        assert_eq!(more_options_set(&t("class = \"x\"\nwindows_match = \"first\"\noptions = []"), true), 2);
        assert_eq!(more_options_set(&t("class = \"x\""), false), 0);
    }

    fn combine_text(text: &str, members: &[usize]) -> Result<Combined, String> {
        combine(&rules(text), members)
    }

    /// P15v3-M1: with `match = "any"` a path is one of the alternatives; combining would make it a
    /// condition of the app (every variant would need it), so combining is refused. Without a
    /// path, `match = "any"` stays with the variant and combining is allowed.
    #[test]
    fn combining_keeps_a_path_among_alternatives() {
        let e = combine_text(
            "[[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\naction = \"tile\"\n\
             [[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nmatch = \"any\"\nclass = \"Dlg\"\ntitle = \"Prefs\"\naction = \"float\"\n",
            &[0, 1],
        )
        .unwrap_err();
        assert!(e.contains("matches any of its conditions"), "{e}");
        let c = combine_text(
            "[[rules]]\nexe = \"x.exe\"\naction = \"tile\"\n\
             [[rules]]\nexe = \"x.exe\"\nmatch = \"any\"\nclass = \"Dlg\"\ntitle = \"Prefs\"\naction = \"float\"\n",
            &[0, 1],
        )
        .unwrap();
        let variant = c.table["windows"][0].as_table().unwrap();
        assert_eq!(variant.get("match").and_then(Value::as_str), Some("any"));
        // P15v4-N1: `match = "any"` with the path as its only condition is not refused.
        let text = "[[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nmatch = \"any\"\naction = \"tile\"\n\
                    [[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\ntitle = \"Prefs\"\naction = \"float\"\n";
        assert!(combine_text(text, &[0, 1]).is_ok(), "{:?}", combine_text(text, &[0, 1]));
    }

    /// P15-M1, P15-N1: `windows_match` of a flat rule has no effect; it is neither taken into
    /// the combined rule (where it would apply only the first matching variant) nor kept in a
    /// variant (which does not accept the key).
    #[test]
    fn combining_drops_windows_match_of_flat_rules() {
        let c = combine_text(
            "[[rules]]\nexe = \"app.exe\"\nwindows_match = \"first\"\n\
             [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"A\" }\nborder = false\nwindows_match = \"first\"\n\
             [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"B\" }\naction = \"float\"\n",
            &[0, 1, 2],
        )
        .unwrap();
        assert!(!c.table.contains_key("windows_match"), "{:?}", c.table);
        let rule: tessera_core::rules::Rule = Value::Table(c.table.clone()).try_into().unwrap();
        assert_eq!(rule.windows_match, tessera_core::rules::WindowsMatch::All);
        // A window matching both variants gets both, as with the flat rules.
        let set = tessera_core::rules::RuleSet::compile(std::slice::from_ref(&rule)).unwrap();
        let w = tessera_core::WindowInfo { exe: "app.exe".into(), title: "A B".into(), ..Default::default() };
        let o = set.evaluate(&w);
        assert_eq!((o.border, o.action), (false, Some(tessera_core::rules::RuleAction::Float)));
    }

    #[test]
    fn combining_entries_of_one_app() {
        let text = "[[rules]]\nname = \"Obsidian\"\nexe = \"Obsidian.exe\"\naction = \"tile\"\nworkspace = \"Notes\"\nenforce = \"always\"\n\
                    options = [\"layered\"]\n\
                    [[rules]]\nexe = \"x.exe\"\naction = \"float\"\n\
                    [[rules]]\nname = \"Settings\"\nexe = \"obsidian.exe\"\ntitle = { starts_with = \"Settings\" }\naction = \"float\"\n\
                    [[rules]]\nexe = \"obsidian.exe\"\nclass = \"Dialog\"\nworkspace = \"Other\"\n\
                    [[rules]]\nexe = \"Obsidian.exe\"\noptions = [\"slow-start\", \"layered\"]\nborder = false\n";
        let c = combine_text(text, &[0, 2, 3, 4]).unwrap();
        assert_eq!((c.defaults, c.variants), (2, 2));
        let want = t("name = \"Obsidian\"\nexe = \"Obsidian.exe\"\naction = \"tile\"\nworkspace = \"Notes\"\n\
                      border = false\nenforce = \"always\"\noptions = [\"layered\", \"slow-start\"]\n\
                      [[windows]]\nname = \"Settings\"\ntitle = { starts_with = \"Settings\" }\naction = \"float\"\n\
                      [[windows]]\nclass = \"Dialog\"\nworkspace = \"Other\"\nenforce = \"initial\"\n");
        assert_eq!(c.table, want);
        // The combined entry is a valid rule.
        let rule: tessera_core::rules::Rule = Value::Table(c.table.clone()).try_into().unwrap();
        assert_eq!(rule.windows.len(), 2);
        let out = combined_rules(&rules(text), &[0, 2, 3, 4], c.table);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1]["exe"].as_str(), Some("x.exe"), "the other app stays");
        assert_eq!(out[0][VARIANTS].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn combining_is_refused_when_it_would_behave_differently() {
        let err = |text: &str, members: &[usize]| combine_text(text, members).unwrap_err();
        // An entry between the members that may match the same windows and sets the same key.
        let e = err(
            "[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\n[[rules]]\nclass = \"Dlg\"\naction = \"ignore\"\n\
             [[rules]]\nexe = \"a.exe\"\nclass = \"Dlg\"\naction = \"float\"\n",
            &[0, 2],
        );
        assert!(e.contains("rule 2") && e.contains("lies between"), "{e}");
        // ... but not when it names another executable or sets other keys.
        let ok = "[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\n[[rules]]\nexe = \"b.exe\"\naction = \"ignore\"\n\
                  [[rules]]\nclass = \"Dlg\"\nborder = false\n[[rules]]\nexe = \"a.exe\"\nclass = \"Dlg\"\naction = \"float\"\n";
        assert!(combine_text(ok, &[0, 3]).is_ok());
        // A variant before a default that sets the same key (to another value).
        let e = err(
            "[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\nworkspace = \"1\"\n[[rules]]\nexe = \"a.exe\"\nworkspace = \"2\"\n",
            &[0, 1],
        );
        assert!(e.contains("workspace would be") && e.contains("rule 1"), "{e}");
        // An ignore of the defaults would no longer win over a variant's action.
        let e = err(
            "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\naction = \"tile\"\n",
            &[0, 1],
        );
        assert!(e.contains("action would be tile instead of ignore"), "{e}");
        // An ignore of a variant and a later variant with another action.
        let e = err(
            "[[rules]]\nexe = \"a.exe\"\n[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\naction = \"ignore\"\n\
             [[rules]]\nexe = \"a.exe\"\nclass = \"y\"\naction = \"float\"\n",
            &[0, 1, 2],
        );
        assert!(e.contains("rule 2 (a.exe & title x) and rule 3"), "{e}");
        // `manage` of the defaults would no longer take the skipped windows of a variant.
        let e = err(
            "[[rules]]\nexe = \"a.exe\"\naction = \"manage\"\n[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\naction = \"tile\"\n",
            &[0, 1],
        );
        assert!(e.contains("skipped windows"), "{e}");
        // Different paths, variants already.
        let e =
            err("[[rules]]\nexe = \"a.exe\"\npath = \"C:\\\\a\"\n[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\n", &[0, 1]);
        assert!(e.contains("path"), "{e}");
        let e =
            err("[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\ntitle = \"x\"\n[[rules]]\nexe = \"a.exe\"\n", &[0, 1]);
        assert!(e.contains("window variants already"), "{e}");
        // `enforce` without placement would apply the app's placement as a variant.
        let e = err(
            "[[rules]]\nexe = \"a.exe\"\nworkspace = \"1\"\n[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\nenforce = \"always\"\n",
            &[0, 1],
        );
        assert!(e.contains("enforce"), "{e}");
        assert!(err("[[rules]]\nexe = \"a.exe\"\n", &[0]).contains("only one"));
        // The same value set by a variant before a default behaves the same.
        let same = "[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\nworkspace = \"1\"\n[[rules]]\nexe = \"a.exe\"\nworkspace = \"1\"\n";
        assert!(combine_text(same, &[0, 1]).is_ok());
    }

    #[test]
    fn several_defaults_are_merged_in_order() {
        let c = combine_text(
            "[[rules]]\nexe = \"a.exe\"\nworkspace = \"1\"\nenforce = \"always\"\nborder = true\n\
             [[rules]]\nexe = \"A.exe\"\nborder = false\nmonitor = 1\n",
            &[0, 1],
        )
        .unwrap();
        assert_eq!(c.table, t("exe = \"a.exe\"\nworkspace = \"1\"\nborder = false\nmonitor = 1\n"));
        assert_eq!((c.defaults, c.variants), (2, 0));
        // Two defaults with different actions: the merge would not decide the same.
        let e = combine_text(
            "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\n",
            &[0, 1],
        )
        .unwrap_err();
        assert!(e.contains("the app's windows"), "{e}");
    }
}

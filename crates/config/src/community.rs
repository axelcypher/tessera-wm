//! Community application rules: komorebi's community-maintained `applications.json`
//! ([LGUG2Z/komorebi-application-specific-configuration](https://github.com/LGUG2Z/komorebi-application-specific-configuration),
//! MIT licence), which the daemon downloads periodically and applies as a layer **below** the
//! configured rules (see `docs/configuration.md`, `[community_rules]`).
//!
//! This module holds what the daemon, `tesserac` and the settings application share: the
//! `[community_rules]` section, the cache file (the last good download with its metadata), the
//! conversion with the `exclude` list and the status the daemon reports.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tessera_core::WindowInfo;
use tessera_core::rules::{Budget, Matcher, Rule, RuleAction, RuleError, RuleLayer, RuleOutcome, RuleSet};

use crate::migrate::{self, ReportLevel};

/// The community file: `applications.json` on the `master` branch of
/// `LGUG2Z/komorebi-application-specific-configuration`.
pub const DEFAULT_URL: &str =
    "https://raw.githubusercontent.com/LGUG2Z/komorebi-application-specific-configuration/master/applications.json";
/// Shortest accepted `interval_hours`.
pub const MIN_INTERVAL_HOURS: u32 = 1;
/// Longest accepted `interval_hours` (30 days).
pub const MAX_INTERVAL_HOURS: u32 = 720;
/// Largest download accepted (the file has about 60 KiB).
pub const MAX_DOWNLOAD_SIZE: usize = 4 * 1024 * 1024;
/// Largest cache file read back (the download, JSON escaped, plus metadata).
const MAX_CACHE_SIZE: u64 = 16 * 1024 * 1024;
/// Most rules accepted from the file (it has a few hundred; every rule is evaluated for every
/// new window).
pub const MAX_RULES: usize = 10_000;
/// Version of the cache file format.
pub const CACHE_VERSION: u32 = 1;

/// The `[community_rules]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CommunityRulesConfig {
    /// Download komorebi's community application rules regularly and apply them below your own
    /// rules (your rules always win). Makes an HTTPS request to `url` every `interval_hours`.
    pub enabled: bool,
    /// HTTPS address of the community `applications.json`.
    pub url: String,
    /// Hours between checks for a new version (1 to 720).
    pub interval_hours: u32,
    /// Community entries that are not applied: application names as listed in the file (e.g.
    /// `"Steam"`) or executables (e.g. `"steam.exe"`, which skips the rules for that
    /// executable). Case-insensitive.
    pub exclude: Vec<String>,
}

impl Default for CommunityRulesConfig {
    fn default() -> Self {
        Self { enabled: true, url: DEFAULT_URL.to_owned(), interval_hours: 24, exclude: Vec::new() }
    }
}

impl CommunityRulesConfig {
    /// The check interval in seconds, clamped to the accepted range.
    #[must_use]
    pub fn interval_secs(&self) -> u64 {
        u64::from(self.interval_hours.clamp(MIN_INTERVAL_HOURS, MAX_INTERVAL_HOURS)) * 3600
    }
}

/// The parts of an `https://` address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsUrl {
    /// Host name.
    pub host: String,
    /// Port (443 unless given).
    pub port: u16,
    /// Path with query, starting with `/`.
    pub path: String,
}

/// Splits an `https://host[:port]/path` address. Other schemes, user names and fragments are
/// rejected.
pub fn parse_https_url(url: &str) -> Result<HttpsUrl, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("'{url}' is not an https:// address (only HTTPS downloads are allowed)"))?;
    let (authority, path) = rest.find('/').map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
    if authority.contains('@') {
        return Err("user names and passwords in the address are not supported".into());
    }
    if path.contains('#') || url.chars().any(char::is_whitespace) {
        return Err(format!("'{url}' is not a valid address"));
    }
    // An IPv6 address is written in brackets: `[::1]:8443`.
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let (h, after) = rest.split_once(']').ok_or_else(|| format!("'{url}' is not a valid address"))?;
            match after {
                "" => (h, None),
                p => (h, Some(p.strip_prefix(':').ok_or_else(|| format!("'{url}' is not a valid address"))?)),
            }
        }
        None => authority.split_once(':').map_or((authority, None), |(h, p)| (h, Some(p))),
    };
    let port = match port {
        None => 443,
        Some(p) => p.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| format!("invalid port '{p}'"))?,
    };
    if host.is_empty() {
        return Err(format!("'{url}' has no host name"));
    }
    Ok(HttpsUrl { host: host.to_owned(), port, path: path.to_owned() })
}

/// The cache file (`community-rules.json` in the data directory): the last good download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    /// Format version ([`CACHE_VERSION`]).
    pub version: u32,
    /// The address it was downloaded from.
    pub source: String,
    /// When `text` was downloaded (Unix time, seconds).
    pub fetched_at: u64,
    /// The last successful check (a download or "not modified"), Unix time in seconds.
    pub checked_at: u64,
    /// The server's `ETag` (for conditional requests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    /// The server's `Last-Modified` (for conditional requests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    /// Number of applications in the file.
    pub entries: usize,
    /// The downloaded `applications.json`.
    pub text: String,
}

impl Cache {
    /// Whether the cache was downloaded from `url`.
    #[must_use]
    pub fn is_from(&self, url: &str) -> bool {
        self.source == url
    }
}

/// Reads the cache file. A missing file is `Ok(None)`; a file that cannot be read, is too large,
/// has another format version or is not a valid cache is an error.
pub fn load_cache(path: &Path) -> Result<Option<Cache>, String> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let mut data = Vec::new();
    file.take(MAX_CACHE_SIZE + 1).read_to_end(&mut data).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if data.len() as u64 > MAX_CACHE_SIZE {
        return Err(format!("{} is too large", path.display()));
    }
    let cache: Cache =
        serde_json::from_slice(&data).map_err(|e| format!("{} is not a valid cache file: {e}", path.display()))?;
    if cache.version != CACHE_VERSION {
        return Err(format!("{} has format version {} (expected {CACHE_VERSION})", path.display(), cache.version));
    }
    Ok(Some(cache))
}

/// The limits of the community rules. The file comes from the internet (a third-party
/// repository, a configurable mirror, possibly through a TLS inspecting proxy): what its rules
/// may cost in compile time, memory and matching time per window is bounded. The file of
/// October 2026 needs a fraction of every limit (368 rules, 424 conditions, 37 regular
/// expressions of about 11 KiB each, about 0.4 MiB in all; at most 3 conditions and 43 bytes per
/// condition).
///
/// * A rule with more than 32 conditions, a condition longer than 1 KiB or a regular expression
///   whose automaton exceeds 64 KiB is skipped (and reported).
/// * A file with more than 20 000 conditions or 256 regular expressions, or whose regular
///   expressions need more than 4 MiB together, is rejected: the last good version stays.
///
/// With these limits compiling the largest possible layer takes well under a second (on the
/// updater thread) and evaluating it a few milliseconds for a window the first time (the lazy
/// DFAs of the regular expressions are built on the way, at most 256 KiB each), microseconds
/// afterwards.
pub const BUDGET: Budget = Budget {
    pattern_len: 1024,
    regex_size: 64 * 1024,
    regex_dfa_size: 256 * 1024,
    conditions_per_rule: 32,
    conditions: 20_000,
    regexes: 256,
    compiled_size: 4 * 1024 * 1024,
};

/// One application of the community file.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The application name (the key in the file).
    pub name: String,
    /// The komorebi categories of the entry (`ignore`, `floating`, ...).
    pub categories: Vec<String>,
    /// Its rules, with whether each is applied (`false`: excluded). Rules that were skipped
    /// ([`Converted::skipped`]) are not listed.
    pub rules: Vec<(Rule, bool)>,
    /// The whole entry is excluded by name.
    pub excluded: bool,
}

/// The community file converted into rules.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Converted {
    /// The rules to apply (excluded and skipped ones left out), entry by entry.
    pub rules: Vec<Rule>,
    /// Every application of the file in alphabetical order (the order in which the JSON object
    /// is read; the community file is sorted that way anyway).
    pub entries: Vec<Entry>,
    /// Rules or entries that could not be converted or exceed the [`BUDGET`].
    pub skipped: Vec<String>,
    /// Number of rules left out because of `exclude`.
    pub excluded: usize,
}

/// The community file converted and compiled: what the daemon applies.
#[derive(Debug, Clone, Default)]
pub struct Compiled {
    /// The conversion.
    pub converted: Converted,
    /// The compiled rules (shared with the rule sets built on them): `layer` rule `i` is
    /// `converted.rules[i]`.
    pub layer: Arc<RuleLayer>,
}

/// Whether `item` of an `exclude` list names an executable (`*.exe`).
fn is_exe(item: &str) -> bool {
    item.to_lowercase().ends_with(".exe")
}

/// The executables a rule is restricted to (its `exe` conditions that compare for equality).
#[must_use]
pub fn rule_executables(rule: &Rule) -> Vec<&str> {
    fn walk<'a>(m: &'a Matcher, out: &mut Vec<&'a str>) {
        match m {
            Matcher::Equals(s) => out.push(s),
            Matcher::Pattern(p) if !p.negate => out.extend(p.equals.as_deref()),
            Matcher::Pattern(_) => {}
            Matcher::All(list) => list.iter().for_each(|m| walk(m, out)),
        }
    }
    let mut out = Vec::new();
    if let Some(m) = &rule.exe {
        walk(m, &mut out);
    }
    out
}

/// Whether `exclude` leaves out the entry `name` as a whole.
#[must_use]
pub fn entry_excluded(name: &str, exclude: &[String]) -> bool {
    let name = name.to_lowercase();
    exclude.iter().any(|e| e.trim().to_lowercase() == name)
}

/// Whether `exclude` leaves out a rule of the entry `name`: the entry is excluded, or the rule is
/// restricted to an excluded executable.
#[must_use]
pub fn rule_excluded(name: &str, rule: &Rule, exclude: &[String]) -> bool {
    entry_excluded(name, exclude)
        || exclude.iter().filter(|e| is_exe(e)).any(|e| {
            let e = e.trim().to_lowercase();
            rule_executables(rule).iter().any(|x| x.to_lowercase() == e)
        })
}

/// Converts the community file, leaving out what `exclude` names, and compiles its rules within
/// the [`BUDGET`]: every rule is compiled once, here. Fails if the text is not a JSON object of
/// applications, yields no rules at all or exceeds a limit of the whole file (a broken or
/// hostile download must not replace the last good one); rules that cannot be converted or
/// exceed a limit of their own are skipped and listed in [`Converted::skipped`].
pub fn compile(text: &str, exclude: &[String]) -> Result<Compiled, String> {
    let root = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => o,
        Ok(_) => return Err("the file is not a JSON object of applications".into()),
        Err(e) => return Err(format!("the file is not valid JSON: {e}")),
    };
    let (rules, report) = migrate::applications_rules(text);
    if rules.is_empty() {
        return Err("the file contains no rules".into());
    }
    if rules.len() > MAX_RULES {
        return Err(format!("the file contains {} rules (at most {MAX_RULES} are accepted)", rules.len()));
    }
    BUDGET.check_layer(&rules).map_err(|e| format!("the file has {e}"))?;
    let mut out = Converted {
        skipped: report.entries.iter().filter(|e| e.level == ReportLevel::Skipped).map(|e| e.message.clone()).collect(),
        ..Converted::default()
    };
    let mut layer = RuleLayer::default();
    // The migration names every rule after its application and keeps the order of the entries.
    let mut rules = rules.into_iter().peekable();
    for (name, value) in root.iter().filter(|(k, _)| !k.starts_with('$')) {
        let excluded = entry_excluded(name, exclude);
        let categories = value.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        let mut entry = Entry { name: name.clone(), categories, rules: Vec::new(), excluded };
        while let Some(rule) = rules.next_if(|r| r.name.as_deref() == Some(name.as_str())) {
            if rule_excluded(name, &rule, exclude) {
                out.excluded += 1;
                entry.rules.push((rule, false));
                continue;
            }
            match layer.push_within(&rule, &BUDGET) {
                Ok(()) => {
                    out.rules.push(rule.clone());
                    entry.rules.push((rule, true));
                }
                Err(RuleError::OverBudget { layer: true, message, .. }) => {
                    return Err(format!("the file exceeds the limits of the community rules: {message}"));
                }
                Err(e) => {
                    let message = e.to_string();
                    let detail = message.split_once(": ").map_or(message.as_str(), |(_, rest)| rest);
                    out.skipped.push(format!("{name}: {} ({detail}); the rule was skipped", describe(&rule)));
                }
            }
        }
        out.entries.push(entry);
    }
    if out.rules.is_empty() && out.excluded == 0 {
        return Err("the file contains no usable rules".into());
    }
    Ok(Compiled { converted: out, layer: Arc::new(layer) })
}

/// [`compile`] without keeping the compiled rules (the settings application lists them).
pub fn convert(text: &str, exclude: &[String]) -> Result<Converted, String> {
    compile(text, exclude).map(|c| c.converted)
}

/// Number of applications in a community file (0 if it is not a JSON object).
#[must_use]
pub fn count_entries(text: &str) -> usize {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => o.keys().filter(|k| !k.starts_with('$')).count(),
        _ => 0,
    }
}

/// Short description of the conditions of a rule, e.g. `exe = "steam.exe"`.
#[must_use]
pub fn describe(rule: &Rule) -> String {
    migrate::describe_conditions(rule)
}

/// What a rule does, in a few words: `ignore`, `float, layered`, `no transparency`.
#[must_use]
pub fn effect(rule: &Rule) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(a) = rule.action {
        parts.push(action_name(a).to_owned());
    }
    for o in &rule.options {
        if let Ok(Value::String(name)) = serde_json::to_value(o) {
            parts.push(name);
        }
    }
    if rule.transparency == Some(false) {
        parts.push("no transparency".to_owned());
    }
    parts.join(", ")
}

const fn action_name(a: RuleAction) -> &'static str {
    match a {
        RuleAction::Ignore => "ignore",
        RuleAction::Manage => "manage",
        RuleAction::Tile => "tile",
        RuleAction::Float => "float",
    }
}

/// A community rule that a configured rule overrides (`tesserac rules community`, the settings
/// application).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overridden {
    /// The application (entry of the community file).
    pub entry: String,
    /// The conditions of the community rule ([`describe`]).
    pub conditions: String,
    /// What the community rule does ([`effect`]).
    pub effect: String,
    /// The configured rule that overrides it: its name, or its conditions.
    pub by: String,
    /// What applies instead: an action, or `manage` (a rule of yours that places the window
    /// lifts the community's `ignore`).
    pub instead: String,
}

/// A window that `rule` is meant for, built from its conditions: each property gets the value
/// of a condition that is satisfied by it (an equal string, the string a `contains`, `starts
/// with` or `ends with` condition looks for, the id of a komorebi `Legacy` identifier), the others
/// stay empty. `None` if a property only has other regular expressions.
#[must_use]
pub fn example_window(rule: &Rule) -> Option<WindowInfo> {
    let [exe, class, title, path] = example_values(rule);
    Some(WindowInfo {
        exe: exe.ok()?.unwrap_or_default(),
        class: class.ok()?.unwrap_or_default(),
        title: title.ok()?.unwrap_or_default(),
        path: path.ok()?.unwrap_or_default(),
        ..WindowInfo::default()
    })
}

/// The values of [`example_window`] for `exe`, `class`, `title` and `path`: `Ok(None)` without a
/// condition or with negated ones only, `Err` with other regular expressions only.
fn example_values(rule: &Rule) -> [Result<Option<String>, ()>; 4] {
    fn value(m: &Matcher) -> Result<Option<String>, ()> {
        match m {
            Matcher::Equals(s) => Ok(Some(s.clone())),
            Matcher::Pattern(p) if p.negate => Ok(None),
            Matcher::Pattern(p) => match (&p.equals, &p.contains, &p.starts_with, &p.ends_with, &p.regex) {
                (Some(s), ..) | (_, Some(s), ..) | (_, _, Some(s), ..) | (_, _, _, Some(s), _) => Ok(Some(s.clone())),
                (.., Some(r)) => migrate::legacy_id(r).map(Some).ok_or(()),
                _ => Ok(None),
            },
            Matcher::All(list) => {
                let mut found = None;
                for m in list {
                    if let Some(v) = value(m)? {
                        found.get_or_insert(v);
                    }
                }
                Ok(found)
            }
        }
    }
    [&rule.exe, &rule.class, &rule.title, &rule.path].map(|m| m.as_ref().map_or(Ok(None), value))
}

/// A window that two rules both match (`both`), built from the example values of their
/// conditions ([`example_values`]): a property only one of them looks at gets its value; a
/// property both look at gets the value of either, or both values one after the other (for
/// `contains`, `starts with` and `ends with` conditions); the others stay empty.
fn common_window(
    a: &[Option<String>; 4],
    b: &[Option<String>; 4],
    both: impl Fn(&WindowInfo) -> bool,
) -> Option<WindowInfo> {
    let candidates = |i: usize| -> Vec<String> {
        match (&a[i], &b[i]) {
            (Some(x), Some(y)) if x == y => vec![x.clone()],
            (Some(x), Some(y)) => vec![x.clone(), y.clone(), format!("{x}{y}"), format!("{y}{x}")],
            (Some(v), None) | (None, Some(v)) => vec![v.clone()],
            (None, None) => vec![String::new()],
        }
    };
    let [exes, classes, titles, paths] = [0, 1, 2, 3].map(candidates);
    for exe in &exes {
        for class in &classes {
            for title in &titles {
                for path in &paths {
                    let w = WindowInfo {
                        exe: exe.clone(),
                        class: class.clone(),
                        title: title.clone(),
                        path: path.clone(),
                        ..WindowInfo::default()
                    };
                    if both(&w) {
                        return Some(w);
                    }
                }
            }
        }
    }
    None
}

/// The configured rule of `set` (one community rule `base` below the configured rules) that
/// decided the outcome `after` over the community rule's action: the last matching one that sets
/// that action, or, where the community's `ignore` was lifted, implies management; it covers an
/// `ignore` of the community rule (as `RuleSet::evaluate` requires).
fn deciding_rule<'a>(set: &'a RuleSet, base: &Rule, after: &RuleOutcome) -> Option<&'a Rule> {
    let ignores = base.action == Some(RuleAction::Ignore);
    after.matched.iter().rev().filter(|&&k| k >= set.base_len()).filter_map(|&k| set.get(k)).find(|r| {
        let decides = match after.action {
            Some(a) => {
                r.action == Some(a)
                    || (a == RuleAction::Float
                        && r.action.is_none()
                        && (r.geometry.is_some() || r.sticky == Some(true)))
            }
            None => r.implies_management(),
        };
        decides && (!ignores || r.covers(base))
    })
}

impl Compiled {
    /// The community rules with an action that the configured rules (`user`) override, decided
    /// by the window manager's own evaluation (`RuleSet::evaluate`): for each community rule and
    /// each configured rule that sets an action or implies management, a window both match is
    /// built from their conditions (see [`example_window`]), and the community rule alone with
    /// all configured rules above it is evaluated for it. The community rule is overridden if
    /// its action no longer applies: the configured rules set another action or lift its
    /// `ignore` (only a configured rule that covers the `ignore` does, see `Rule::covers`).
    /// Rules for which no such window can be built (other regular expressions) are not checked.
    /// `user` has no base layer of its own.
    #[must_use]
    pub fn overridden_by(&self, user: &RuleSet) -> Vec<Overridden> {
        if user.is_empty() {
            return Vec::new();
        }
        // The configured rules that can override a community rule, with the values of their
        // conditions (a property with other regular expressions only gets no value).
        let deciding: Vec<(usize, [Option<String>; 4])> = (0..user.len())
            .filter_map(|j| user.get(j).map(|r| (j, r)))
            .filter(|(_, r)| r.action.is_some() || r.implies_management())
            .map(|(j, r)| (j, example_values(r).map(|v| v.ok().flatten())))
            .collect();
        let mut out = Vec::new();
        for (i, rule) in self.converted.rules.iter().enumerate() {
            let Some(action) = rule.action else { continue };
            let [Ok(exe), Ok(class), Ok(title), Ok(path)] = example_values(rule) else { continue };
            let own = [exe, class, title, path];
            // The community rule alone below the configured rules (built when first needed).
            let mut set = None;
            let mut found = None;
            for (j, values) in &deciding {
                let Some(w) = common_window(&own, values, |w| self.layer.matches(i, w) && user.matches(*j, w)) else {
                    continue;
                };
                let Some(set) = set.get_or_insert_with(|| self.layer.single(i).map(|l| user.rebased(Arc::new(l))))
                else {
                    break;
                };
                let after = set.evaluate(&w);
                // `None`: the configured rules lift the `ignore` (the window is managed).
                let instead = after.action.unwrap_or(RuleAction::Manage);
                if instead != action {
                    let by = deciding_rule(set, rule, &after).or_else(|| user.get(*j));
                    found = Some((instead, by.map(|r| r.name.clone().unwrap_or_else(|| describe(r)))));
                    break;
                }
            }
            let Some((instead, by)) = found else { continue };
            let by = by.unwrap_or_default();
            out.push(Overridden {
                entry: rule.name.clone().unwrap_or_default(),
                conditions: describe(rule),
                effect: effect(rule),
                by,
                instead: action_name(instead).to_owned(),
            });
        }
        out
    }
}

/// A Unix time as local date and time (`2026-10-15 08:30`).
#[must_use]
pub fn format_time(unix: u64) -> String {
    i64::try_from(unix)
        .ok()
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| unix.to_string())
}

/// How far `t` is from `now`: `3 h ago`, `in 20 min`, `just now`.
#[must_use]
pub fn relative_time(t: u64, now: u64) -> String {
    let (d, past) = if t <= now { (now - t, true) } else { (t - now, false) };
    let amount = match d {
        0..60 => return if past { "just now".into() } else { "in less than a minute".into() },
        60..7200 => format!("{} min", d / 60),
        7200..172_800 => format!("{} h", d / 3600),
        _ => format!("{} days", d / 86_400),
    };
    if past { format!("{amount} ago") } else { format!("in {amount}") }
}

/// What the daemon reports about the community rules (`tesserac rules community`, the settings
/// application). Times are Unix times in seconds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommunityStatus {
    /// `[community_rules] enabled`.
    pub enabled: bool,
    /// Whether the machine policy sets `[community_rules]` (or `enabled`).
    pub locked: bool,
    /// The configured address.
    pub url: String,
    /// The configured interval.
    pub interval_hours: u32,
    /// The cache file.
    pub cache_file: String,
    /// A check is running.
    pub checking: bool,
    /// Checks finished since the daemon started (successful or not).
    pub checks: u64,
    /// The last successful check (a download or "not modified").
    pub last_check: Option<u64>,
    /// When the rules in use were downloaded.
    pub downloaded_at: Option<u64>,
    /// When the next check is due (`None` while disabled).
    pub next_check: Option<u64>,
    /// Applications in the file in use.
    pub entries: usize,
    /// Rules applied.
    pub rules: usize,
    /// Rules left out because of `exclude`.
    pub excluded: usize,
    /// Rules or entries that could not be converted.
    pub skipped: Vec<String>,
    /// The last error (cleared by the next successful check).
    pub last_error: Option<String>,
    /// When it happened.
    pub last_error_at: Option<u64>,
    /// Community rules that your rules override.
    pub overridden: Vec<Overridden>,
    /// The rules are being converted for a changed configuration or a new version (the numbers
    /// above change once they are applied).
    pub preparing: bool,
}

#[cfg(test)]
mod tests {
    use tessera_core::rules::RuleAction;

    use super::*;

    // Not sorted: the entries come out in alphabetical order (P8-N4).
    const FILE: &str = r#"{
        "$schema": "https://example.invalid/schema.json",
        "Steam": {
            "ignore": [{"kind": "Class", "id": "SteamPopup", "matching_strategy": "Equals"}],
            "layered": [{"kind": "Exe", "id": "steamwebhelper.exe", "matching_strategy": "Equals"}]
        },
        "Odd": {"unknown_category": [{"kind": "Exe", "id": "odd.exe"}]},
        "Calculator": {"floating": [{"kind": "Exe", "id": "CalculatorApp.exe", "matching_strategy": "Equals"}]}
    }"#;

    #[test]
    fn converts_entries_in_alphabetical_order() {
        let c = convert(FILE, &[]).unwrap();
        let names: Vec<&str> = c.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Calculator", "Odd", "Steam"]);
        assert_eq!(c.rules.len(), 3);
        assert_eq!(c.entries[2].rules.len(), 2);
        assert_eq!(c.entries[2].categories, ["ignore", "layered"]);
        assert_eq!(c.entries[0].rules[0].0.action, Some(RuleAction::Float));
        assert!(c.entries[1].rules.is_empty());
        assert_eq!(c.skipped.len(), 1, "{:?}", c.skipped);
        assert!(c.skipped[0].contains("Odd.unknown_category"), "{:?}", c.skipped);
        assert_eq!(count_entries(FILE), 3);
        assert_eq!(describe(&c.rules[0]), "exe = \"CalculatorApp.exe\"");
    }

    #[test]
    fn exclude_by_entry_name_or_executable() {
        let c = convert(FILE, &["steam".into()]).unwrap();
        assert_eq!(c.rules.len(), 1);
        assert_eq!(c.excluded, 2);
        assert!(c.entries[2].excluded && c.entries[2].rules.iter().all(|(_, applied)| !applied));
        // An executable skips only the rules restricted to it.
        let c = convert(FILE, &["SteamWebHelper.EXE".into()]).unwrap();
        assert_eq!(c.rules.len(), 2);
        assert_eq!(c.excluded, 1);
        assert!(!c.entries[2].excluded);
        assert_eq!(c.entries[2].rules.iter().filter(|(_, applied)| *applied).count(), 1);
        // Names that match nothing change nothing.
        assert_eq!(convert(FILE, &["Firefox".into(), "  ".into()]).unwrap().rules.len(), 3);
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(convert("not json", &[]).unwrap_err().contains("not valid JSON"));
        assert!(convert("[1, 2]", &[]).unwrap_err().contains("not a JSON object"));
        assert!(convert("{}", &[]).unwrap_err().contains("no rules"));
        assert!(convert(r#"{"A": {"weird": []}}"#, &[]).unwrap_err().contains("no rules"));
        let id = r#"{"kind": "Exe", "id": "a.exe"}"#;
        let many = format!(r#"{{"A": {{"ignore": [{}]}}}}"#, vec![id; MAX_RULES + 1].join(","));
        assert!(convert(&many, &[]).unwrap_err().contains("at most 10000"));
        // Every rule skipped: nothing usable.
        let bad = r#"{"A": {"ignore": [{"kind": "Title", "id": "(", "matching_strategy": "Regex"}]}}"#;
        assert!(convert(bad, &[]).unwrap_err().contains("no usable rules"));
    }

    fn regex_file(regexes: &[&str]) -> String {
        let entries: Vec<String> = regexes
            .iter()
            .enumerate()
            .map(|(i, re)| {
                let id = serde_json::to_string(re).unwrap();
                format!(r#""App{i:05}": {{"ignore": [{{"kind": "Title", "id": {id}, "matching_strategy": "Regex"}}]}}"#)
            })
            .collect();
        format!("{{{}}}", entries.join(","))
    }

    /// P8-H1: hostile files are bounded. Rules over a limit of their own are skipped and
    /// reported; files over a limit of the whole layer are rejected before anything is compiled
    /// (counts) or as soon as the compiled regular expressions get too large.
    #[test]
    fn hostile_files_are_bounded_by_the_budget() {
        // A regular expression over the size limit, a too long string, a rule with too many
        // conditions: skipped, the rest applies.
        let long = "x".repeat(BUDGET.pattern_len + 1);
        let conditions: Vec<String> = (0..=BUDGET.conditions_per_rule)
            .map(|i| format!(r#"{{"kind": "Title", "id": "t{i}", "matching_strategy": "DoesNotContain"}}"#))
            .collect();
        let text = format!(
            r#"{{"Big": {{"ignore": [{{"kind": "Title", "id": "\\w{{20}}", "matching_strategy": "Regex"}}]}},
                "Long": {{"ignore": [{{"kind": "Exe", "id": "{long}", "matching_strategy": "Equals"}}]}},
                "Many": {{"ignore": [[{}]]}},
                "Ok": {{"floating": [{{"kind": "Exe", "id": "ok.exe", "matching_strategy": "Equals"}}]}}}}"#,
            conditions.join(",")
        );
        let c = compile(&text, &[]).unwrap();
        assert_eq!(c.converted.rules.len(), 1);
        assert_eq!(c.layer.len(), 1);
        assert_eq!(c.converted.skipped.len(), 3, "{:?}", c.converted.skipped);
        assert!(c.converted.skipped[0].starts_with("Big: title matches") && c.converted.skipped[0].contains("64 KiB"));
        assert!(c.converted.skipped[1].contains("1025 bytes"), "{:?}", c.converted.skipped);
        assert!(c.converted.skipped[2].contains("33 conditions"), "{:?}", c.converted.skipped);
        // Too many regular expressions or conditions: rejected without compiling.
        let regexes = vec!["^a$"; BUDGET.regexes + 1];
        let e = compile(&regex_file(&regexes), &[]).unwrap_err();
        assert!(e.contains("257 regular expressions"), "{e}");
        let ids = vec![r#"{"kind": "Title", "id": "t", "matching_strategy": "DoesNotContain"}"#; 32];
        let rule = format!("[{}]", ids.join(","));
        let text = format!(r#"{{"A": {{"ignore": [{}]}}}}"#, vec![rule.as_str(); BUDGET.conditions / 32 + 1].join(","));
        let e = compile(&text, &[]).unwrap_err();
        assert!(e.contains("conditions (at most 20000"), "{e}");
        // Regular expressions that are each within the limits but too large together.
        let e = compile(&regex_file(&vec![r"\w+"; 200]), &[]).unwrap_err();
        assert!(e.contains("exceeds the limits") && e.contains("4096 KiB"), "{e}");
        // An excluded entry is not compiled.
        let c = compile(&regex_file(&[r"\w{20}", "^ok$"]), &["App00000".into()]).unwrap();
        assert_eq!((c.converted.rules.len(), c.converted.excluded, c.converted.skipped.len()), (1, 1, 0));
    }

    #[test]
    fn example_windows_and_overridden_rules() {
        let text = r#"{
            "Zoom": {"ignore": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}],
                     "layered": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]},
            "Calc": {"floating": [[{"kind": "Exe", "id": "calc.exe", "matching_strategy": "Equals"},
                                   {"kind": "Title", "id": "Calculator"}]]},
            "Re": {"ignore": [{"kind": "Title", "id": "^x+$", "matching_strategy": "Regex"}]},
            "Not": {"ignore": [{"kind": "Title", "id": "Meeting", "matching_strategy": "DoesNotContain"}]}
        }"#;
        let c = compile(text, &[]).unwrap();
        let w = example_window(&c.converted.rules[0]).unwrap();
        assert_eq!((w.exe.as_str(), w.title.as_str()), ("calc.exe", "Calculator"));
        assert!(c.layer.matches(0, &w));
        assert!(example_window(&c.converted.rules[2]).is_none(), "another regular expression");
        assert_eq!(example_window(&c.converted.rules[1]).unwrap().title, "", "a negated condition");
        let user = |rules: &[Rule]| RuleSet::compile(rules).unwrap();
        let exe = |e: &str| Rule { exe: Some(Matcher::Equals(e.into())), ..Rule::default() };
        assert!(c.overridden_by(&user(&[])).is_empty());
        let placed =
            Rule { workspace: Some(tessera_core::rules::WorkspaceRef::Name("chat".into())), ..exe("zoom.exe") };
        let o = c.overridden_by(&user(std::slice::from_ref(&placed)));
        assert_eq!(o.len(), 1, "{o:?}");
        assert_eq!(
            o[0],
            Overridden {
                entry: "Zoom".into(),
                conditions: "exe = \"Zoom.exe\"".into(),
                effect: "ignore".into(),
                by: "exe = \"zoom.exe\"".into(),
                instead: "manage".into(),
            }
        );
        let tile = Rule { action: Some(RuleAction::Tile), name: Some("calc tiled".into()), ..exe("calc.exe") };
        let o = c.overridden_by(&user(&[tile]));
        assert_eq!((o[0].entry.as_str(), o[0].by.as_str(), o[0].instead.as_str()), ("Calc", "calc tiled", "tile"));
        // The same action, or a rule that changes nothing about it: not overridden.
        let same = Rule { action: Some(RuleAction::Ignore), ..exe("zoom.exe") };
        assert!(c.overridden_by(&user(&[same])).is_empty());
        assert!(c.overridden_by(&user(&[exe("zoom.exe")])).is_empty());
        // A rule with one more condition overrides the `ignore` for the windows it is written
        // for (P8v2-N1); one that does not name the application does not override it (P8v2-M1).
        let titled = Rule { title: Some(Matcher::Equals("x".into())), ..placed.clone() };
        // ("Not" only looks at the title: a rule of yours with a title condition covers it.)
        let o = c.overridden_by(&user(&[titled]));
        let entries: Vec<(&str, &str)> = o.iter().map(|o| (o.entry.as_str(), o.instead.as_str())).collect();
        assert_eq!(entries, [("Not", "manage"), ("Zoom", "manage")]);
        let generic = Rule { exe: None, title: Some(Matcher::Equals("Zoom".into())), ..placed.clone() };
        let o = c.overridden_by(&user(&[generic]));
        assert!(o.iter().all(|o| o.entry != "Zoom"), "{o:?}");
        // The rule that decides is named: a later action of yours replaces the lifted `ignore`.
        let named = |name: &str, r: Rule| Rule { name: Some(name.into()), ..r };
        let rules = [
            named("placed", placed.clone()),
            named("floated", Rule { action: Some(RuleAction::Float), ..exe("zoom.exe") }),
            named("other", Rule { action: Some(RuleAction::Tile), ..exe("other.exe") }),
        ];
        let o = c.overridden_by(&user(&rules));
        assert_eq!((o.len(), o[0].by.as_str(), o[0].instead.as_str()), (1, "floated", "float"), "{o:?}");
        // An `ignore` of yours keeps the window ignored: nothing is overridden.
        let rules = [placed, Rule { action: Some(RuleAction::Ignore), ..exe("zoom.exe") }];
        assert!(c.overridden_by(&user(&rules)).is_empty());
    }

    /// P8v2-M1, P8v2-N1: an `ignore` the community narrowed to some windows of an application
    /// (here its dialogs) is overridden only by a rule of yours that looks at the class too, and
    /// the status lists exactly the rules that the window manager lets win.
    #[test]
    fn narrow_ignores_are_overridden_only_by_rules_that_cover_them() {
        let text = r#"{
            "IntelliJ IDEA": {
                "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
                "manage": [{"kind": "Exe", "id": "idea64.exe", "matching_strategy": "Equals"}]
            },
            "Photoshop": {
                "ignore": [[{"kind": "Exe", "id": "Photoshop.exe", "matching_strategy": "Equals"},
                            {"kind": "Class", "id": "PSDialogBox", "matching_strategy": "StartsWith"}]]
            }
        }"#;
        let c = compile(text, &[]).unwrap();
        let user = |rules: &[Rule]| RuleSet::compile(rules).unwrap();
        let rule = |exe: Option<&str>, class: Option<&str>, workspace: bool| Rule {
            exe: exe.map(|e| Matcher::Equals(e.into())),
            class: class.map(|c| Matcher::Equals(c.into())),
            workspace: workspace.then(|| tessera_core::rules::WorkspaceRef::Name("code".into())),
            action: (!workspace).then_some(RuleAction::Tile),
            ..Rule::default()
        };
        // Rules for the whole application (placed, or tiled: that overrides the community's
        // `manage` of IntelliJ) leave the `ignore`s of the dialogs in force.
        for whole in [
            rule(Some("idea64.exe"), None, true),
            rule(Some("idea64.exe"), None, false),
            rule(Some("photoshop.exe"), None, true),
            rule(Some("photoshop.exe"), None, false),
        ] {
            let o = c.overridden_by(&user(std::slice::from_ref(&whole)));
            assert!(o.iter().all(|o| o.effect != "ignore"), "{whole:?}: {o:?}");
        }
        let o = c.overridden_by(&user(&[rule(Some("idea64.exe"), None, false)]));
        assert_eq!((o.len(), o[0].effect.as_str(), o[0].instead.as_str()), (1, "manage", "tile"), "{o:?}");
        let o = c.overridden_by(&user(&[rule(Some("idea64.exe"), Some("SunAwtDialog"), true)]));
        assert_eq!(o.len(), 1, "{o:?}");
        assert_eq!(
            (o[0].entry.as_str(), o[0].conditions.as_str(), o[0].instead.as_str()),
            ("IntelliJ IDEA", "class = \"SunAwtDialog\"", "manage")
        );
        // A rule of yours without the executable does not cover Photoshop's `ignore` (it does
        // override IntelliJ's `manage` for such a window).
        let o = c.overridden_by(&user(&[rule(None, Some("PSDialogBoxSave"), false)]));
        assert!(o.iter().all(|o| o.effect != "ignore"), "{o:?}");
        let o = c.overridden_by(&user(&[rule(Some("Photoshop.exe"), Some("PSDialogBoxSave"), false)]));
        assert_eq!((o.len(), o[0].entry.as_str(), o[0].instead.as_str()), (1, "Photoshop", "tile"), "{o:?}");
    }

    #[test]
    fn https_urls_are_parsed() {
        let u = parse_https_url(DEFAULT_URL).unwrap();
        assert_eq!(u.host, "raw.githubusercontent.com");
        assert_eq!(u.port, 443);
        assert!(u.path.starts_with("/LGUG2Z/") && u.path.ends_with("/applications.json"));
        assert_eq!(
            parse_https_url("https://h:8443").unwrap(),
            HttpsUrl { host: "h".into(), port: 8443, path: "/".into() }
        );
        assert_eq!(parse_https_url("https://[::1]/x?y=1").unwrap().path, "/x?y=1");
        assert_eq!(parse_https_url("https://[::1]:444/").unwrap().port, 444);
        for bad in
            ["http://h/x", "https:///x", "https://u:p@h/x", "https://h:0/", "https://h:x/", "https://h/a b", "ftp://h"]
        {
            assert!(parse_https_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn cache_roundtrip_and_errors() {
        let dir = std::env::temp_dir().join(format!("tessera-community-cache-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("community-rules.json");
        assert_eq!(load_cache(&path).unwrap(), None);
        let cache = Cache {
            version: CACHE_VERSION,
            source: DEFAULT_URL.into(),
            fetched_at: 10,
            checked_at: 20,
            etag: Some("\"abc\"".into()),
            last_modified: None,
            entries: 3,
            text: FILE.into(),
        };
        fs::write(&path, serde_json::to_vec(&cache).unwrap()).unwrap();
        assert_eq!(load_cache(&path).unwrap(), Some(cache.clone()));
        assert!(cache.is_from(DEFAULT_URL) && !cache.is_from("https://other/"));
        fs::write(&path, serde_json::to_vec(&Cache { version: 99, ..cache }).unwrap()).unwrap();
        assert!(load_cache(&path).unwrap_err().contains("format version 99"));
        fs::write(&path, b"{").unwrap();
        assert!(load_cache(&path).unwrap_err().contains("not a valid cache"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn relative_times() {
        assert_eq!(relative_time(100, 130), "just now");
        assert_eq!(relative_time(130, 100), "in less than a minute");
        assert_eq!(relative_time(0, 90 * 60), "90 min ago");
        assert_eq!(relative_time(0, 3 * 3600), "3 h ago");
        assert_eq!(relative_time(20 * 3600, 0), "in 20 h");
        assert_eq!(relative_time(0, 5 * 86_400), "5 days ago");
        assert_eq!(format_time(0).len(), "1970-01-01 00:00".len());
    }

    #[test]
    fn interval_is_clamped() {
        let mut c = CommunityRulesConfig::default();
        assert_eq!(c.interval_secs(), 24 * 3600);
        c.interval_hours = 0;
        assert_eq!(c.interval_secs(), 3600);
        c.interval_hours = 100_000;
        assert_eq!(c.interval_secs(), 720 * 3600);
    }
}

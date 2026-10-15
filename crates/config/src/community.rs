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

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tessera_core::rules::{Matcher, Rule};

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

/// One application of the community file.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The application name (the key in the file).
    pub name: String,
    /// The komorebi categories of the entry (`ignore`, `floating`, ...).
    pub categories: Vec<String>,
    /// Its rules, with whether each is applied (`false`: excluded).
    pub rules: Vec<(Rule, bool)>,
    /// The whole entry is excluded by name.
    pub excluded: bool,
}

/// The community file converted into rules.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Converted {
    /// The rules to apply, in the order of the file (excluded ones left out).
    pub rules: Vec<Rule>,
    /// Every application of the file, in the order of the file.
    pub entries: Vec<Entry>,
    /// Rules or entries that could not be converted (e.g. an unknown category).
    pub skipped: Vec<String>,
    /// Number of rules left out because of `exclude`.
    pub excluded: usize,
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

/// Converts the community file, leaving out what `exclude` names. Fails if the text is not a
/// JSON object of applications or yields no rules at all (a broken download must not replace
/// the last good one).
pub fn convert(text: &str, exclude: &[String]) -> Result<Converted, String> {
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
    let mut out = Converted {
        skipped: report.entries.iter().filter(|e| e.level == ReportLevel::Skipped).map(|e| e.message.clone()).collect(),
        ..Converted::default()
    };
    // The migration names every rule after its application and keeps the order of the file.
    let mut rules = rules.into_iter().peekable();
    for (name, value) in root.iter().filter(|(k, _)| !k.starts_with('$')) {
        let excluded = entry_excluded(name, exclude);
        let categories = value.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        let mut entry = Entry { name: name.clone(), categories, rules: Vec::new(), excluded };
        while let Some(rule) = rules.next_if(|r| r.name.as_deref() == Some(name.as_str())) {
            let applied = !rule_excluded(name, &rule, exclude);
            if applied {
                out.rules.push(rule.clone());
            } else {
                out.excluded += 1;
            }
            entry.rules.push((rule, applied));
        }
        out.entries.push(entry);
    }
    Ok(out)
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
}

#[cfg(test)]
mod tests {
    use tessera_core::rules::RuleAction;

    use super::*;

    const FILE: &str = r#"{
        "$schema": "https://example.invalid/schema.json",
        "Calculator": {"floating": [{"kind": "Exe", "id": "CalculatorApp.exe", "matching_strategy": "Equals"}]},
        "Odd": {"unknown_category": [{"kind": "Exe", "id": "odd.exe"}]},
        "Steam": {
            "ignore": [{"kind": "Class", "id": "SteamPopup", "matching_strategy": "Equals"}],
            "layered": [{"kind": "Exe", "id": "steamwebhelper.exe", "matching_strategy": "Equals"}]
        }
    }"#;

    #[test]
    fn converts_entries_in_file_order() {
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

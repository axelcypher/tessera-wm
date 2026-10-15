//! The community rules on the *App rules* page: the list read from the daemon's cache file
//! (`community-rules.json`), the search over it and the `exclude` list.
//!
//! The list is converted without exclusions; whether an entry is excluded is decided against
//! the `exclude` value being edited, so that the page follows the edits at once.

use std::path::Path;

use tessera_config::community::{self, Cache};
use tessera_core::rules::{Rule, RuleAction};

/// One rule of an entry.
#[derive(Debug, Clone, PartialEq)]
pub struct ListRule {
    /// The rule.
    pub rule: Rule,
    /// Its conditions, e.g. `exe = "steam.exe"`.
    pub conditions: String,
    /// What it does, e.g. `ignore` or `float, layered`.
    pub effect: String,
}

/// One application of the community file.
#[derive(Debug, Clone, PartialEq)]
pub struct ListEntry {
    /// The application name (the key in the file).
    pub name: String,
    /// Its rules.
    pub rules: Vec<ListRule>,
    /// Lower case text the search looks at.
    haystack: String,
}

/// The cached community file.
#[derive(Debug, Clone, PartialEq)]
pub struct CommunityList {
    /// The address it was downloaded from.
    pub source: String,
    /// When it was downloaded (Unix time).
    pub fetched_at: u64,
    /// Its applications, in the order of the file.
    pub entries: Vec<ListEntry>,
}

/// How much of an entry `exclude` leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exclusion {
    /// Applied.
    None,
    /// Some of its rules (excluded executables).
    Partly(usize),
    /// The whole entry.
    Entry,
}

/// What a rule does, in a few words.
#[must_use]
pub fn effect(rule: &Rule) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(a) = rule.action {
        parts.push(
            match a {
                RuleAction::Ignore => "ignore",
                RuleAction::Manage => "manage",
                RuleAction::Tile => "tile",
                RuleAction::Float => "float",
            }
            .to_owned(),
        );
    }
    for o in &rule.options {
        if let Ok(serde_json::Value::String(name)) = serde_json::to_value(o) {
            parts.push(name);
        }
    }
    if rule.transparency == Some(false) {
        parts.push("no transparency".to_owned());
    }
    parts.join(", ")
}

impl CommunityList {
    /// Builds the list from a cache.
    pub fn from_cache(cache: &Cache) -> Result<Self, String> {
        let converted = community::convert(&cache.text, &[])?;
        let entries = converted
            .entries
            .into_iter()
            .map(|e| {
                let rules: Vec<ListRule> = e
                    .rules
                    .into_iter()
                    .map(|(rule, _)| ListRule { conditions: community::describe(&rule), effect: effect(&rule), rule })
                    .collect();
                let mut haystack = e.name.to_lowercase();
                for r in &rules {
                    haystack.push('\n');
                    haystack.push_str(&r.conditions.to_lowercase());
                    haystack.push(' ');
                    haystack.push_str(&r.effect);
                }
                ListEntry { name: e.name, rules, haystack }
            })
            .collect();
        Ok(Self { source: cache.source.clone(), fetched_at: cache.fetched_at, entries })
    }

    /// Reads the cache file (`None` if there is none yet).
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        community::load_cache(path)?.map(|c| Self::from_cache(&c)).transpose()
    }

    /// Number of rules.
    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.entries.iter().map(|e| e.rules.len()).sum()
    }
}

impl ListEntry {
    /// Whether the entry matches the search text (name, conditions or effect; every word).
    #[must_use]
    pub fn matches(&self, filter: &str) -> bool {
        filter.to_lowercase().split_whitespace().all(|w| self.haystack.contains(w))
    }

    /// How much of the entry `exclude` leaves out.
    #[must_use]
    pub fn exclusion(&self, exclude: &[String]) -> Exclusion {
        if community::entry_excluded(&self.name, exclude) {
            return Exclusion::Entry;
        }
        match self.rules.iter().filter(|r| community::rule_excluded(&self.name, &r.rule, exclude)).count() {
            0 => Exclusion::None,
            n if n == self.rules.len() => Exclusion::Entry,
            n => Exclusion::Partly(n),
        }
    }

    /// Whether a rule of the entry is left out by `exclude`.
    #[must_use]
    pub fn rule_excluded(&self, rule: &ListRule, exclude: &[String]) -> bool {
        community::rule_excluded(&self.name, &rule.rule, exclude)
    }
}

/// The positions in `exclude` of the items that exclude the entry `name` by name.
#[must_use]
pub fn exclude_positions(exclude: &[String], name: &str) -> Vec<usize> {
    let name = name.to_lowercase();
    exclude.iter().enumerate().filter(|(_, e)| e.trim().to_lowercase() == name).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const FILE: &str = r#"{
        "Steam": {
            "ignore": [{"kind": "Class", "id": "SteamPopup", "matching_strategy": "Equals"}],
            "layered": [{"kind": "Exe", "id": "steamwebhelper.exe", "matching_strategy": "Equals"}]
        },
        "Zoom": {"floating": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}],
                 "transparency_ignore": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]}
    }"#;

    fn list() -> CommunityList {
        let cache = Cache {
            version: community::CACHE_VERSION,
            source: community::DEFAULT_URL.into(),
            fetched_at: 5,
            checked_at: 6,
            etag: None,
            last_modified: None,
            entries: 2,
            text: FILE.into(),
        };
        CommunityList::from_cache(&cache).unwrap()
    }

    #[test]
    fn entries_describe_their_rules() {
        let l = list();
        assert_eq!(l.entries.len(), 2);
        assert_eq!(l.rule_count(), 4);
        assert_eq!(l.fetched_at, 5);
        let steam = &l.entries[0];
        assert_eq!(steam.rules[0].conditions, "class = \"SteamPopup\"");
        assert_eq!(steam.rules[0].effect, "ignore");
        assert_eq!(steam.rules[1].effect, "layered");
        assert_eq!(l.entries[1].rules[1].effect, "no transparency");
    }

    #[test]
    fn search_looks_at_names_conditions_and_effects() {
        let l = list();
        let found = |q: &str| l.entries.iter().filter(|e| e.matches(q)).map(|e| e.name.as_str()).collect::<Vec<_>>();
        assert_eq!(found(""), ["Steam", "Zoom"]);
        assert_eq!(found("STEAM"), ["Steam"]);
        assert_eq!(found("webhelper"), ["Steam"]);
        assert_eq!(found("float"), ["Zoom"]);
        assert_eq!(found("zoom float"), ["Zoom"]);
        assert!(found("zoom ignore").is_empty());
    }

    #[test]
    fn exclusion_follows_the_exclude_list() {
        let l = list();
        let steam = &l.entries[0];
        assert_eq!(steam.exclusion(&[]), Exclusion::None);
        assert_eq!(steam.exclusion(&["steam".into()]), Exclusion::Entry);
        assert_eq!(steam.exclusion(&["SteamWebHelper.exe".into()]), Exclusion::Partly(1));
        assert!(steam.rule_excluded(&steam.rules[1], &["steamwebhelper.exe".into()]));
        assert!(!steam.rule_excluded(&steam.rules[0], &["steamwebhelper.exe".into()]));
        // All rules of Zoom are restricted to zoom.exe.
        assert_eq!(l.entries[1].exclusion(&["zoom.exe".into()]), Exclusion::Entry);
        assert_eq!(exclude_positions(&["a".into(), " Steam ".into(), "STEAM".into()], "steam"), [1, 2]);
    }

    #[test]
    fn a_missing_cache_is_no_list() {
        let path = std::env::temp_dir().join(format!("tessera-settings-no-cache-{}.json", std::process::id()));
        assert_eq!(CommunityList::load(&path).unwrap(), None);
    }
}

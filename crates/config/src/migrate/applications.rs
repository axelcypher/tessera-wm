//! `applications.json` (komorebi application specific configuration) → `[[rules]]`.
//!
//! | komorebi category | Tessera |
//! |---|---|
//! | `ignore` (and its old name `float`) | `action = "ignore"` |
//! | `manage` | `action = "manage"` |
//! | `floating` | `action = "float"` |
//! | `layered` | `options = ["layered"]` (no action: the other heuristics stay active) |
//! | `tray_and_multi_window` | `options = ["tray-and-multi-window"]` |
//! | `object_name_change` | `options = ["object-name-change"]` |
//! | `slow_application` | `options = ["slow-start"]` |
//! | `border_overflow` | `options = ["border-overflow"]` |
//! | `transparency_ignore` | `transparency = false` |

use std::collections::BTreeMap;

use serde_json::Value;
use tessera_core::rules::{Rule, RuleAction, RuleOption};

use super::{MigrationReport, rules};
use crate::Config;

const SRC: &str = "applications.json";

/// Applies a category of `applications.json` to a rule. Returns `false` for unknown categories.
fn apply_category(category: &str, rule: &mut Rule) -> bool {
    match category {
        // `float` is the name komorebi used for `ignore` before 0.1.29 and still accepts as an alias:
        // such windows stay unmanaged (and visible on every workspace).
        "ignore" | "float" => rule.action = Some(RuleAction::Ignore),
        "manage" => rule.action = Some(RuleAction::Manage),
        "floating" => rule.action = Some(RuleAction::Float),
        // Only lifts the exclusion of WS_EX_LAYERED windows; it must not force management, which
        // would also tile tooltips and popups of the application.
        "layered" => rule.options.push(RuleOption::Layered),
        "tray_and_multi_window" => rule.options.push(RuleOption::TrayAndMultiWindow),
        "object_name_change" => rule.options.push(RuleOption::ObjectNameChange),
        "slow_application" => rule.options.push(RuleOption::SlowStart),
        "border_overflow" => rule.options.push(RuleOption::BorderOverflow),
        "transparency_ignore" => rule.transparency = Some(false),
        _ => return false,
    }
    true
}

pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) {
    migrate_with(text, cfg, report, rules::convert);
}

/// [`migrate`] with the conversion of one rule (`rules::convert_unchecked` leaves compiling to
/// the caller).
pub(super) fn migrate_with(
    text: &str,
    cfg: &mut Config,
    report: &mut MigrationReport,
    convert: fn(&Value) -> Result<Rule, String>,
) {
    let root = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => o,
        Ok(_) => {
            report.skipped(SRC, "expected a JSON object (the YAML format is not supported; use the JSON version)");
            return;
        }
        Err(e) => {
            report.skipped(SRC, format!("cannot parse: {e} (the YAML format is not supported; use applications.json)"));
            return;
        }
    };
    let mut per_category: BTreeMap<&str, usize> = BTreeMap::new();
    let mut apps = 0usize;
    for (app, entry) in &root {
        if app.starts_with('$') {
            continue;
        }
        let Some(entry) = entry.as_object() else {
            report.skipped(SRC, format!("{app}: expected an object of categories, found {entry}"));
            continue;
        };
        apps += 1;
        for (category, list) in entry {
            if !apply_category(category, &mut Rule::default()) {
                report.skipped(SRC, format!("{app}.{category}: unknown category; the entry was not migrated"));
                continue;
            }
            let Some(items) = list.as_array() else {
                report.skipped(SRC, format!("{app}.{category}: expected an array of rules, found {list}"));
                continue;
            };
            for (i, item) in items.iter().enumerate() {
                let mut rule = match convert(item) {
                    Ok(r) => r,
                    Err(e) => {
                        report.skipped(SRC, format!("{app}.{category}[{i}]: {e}"));
                        continue;
                    }
                };
                rule.name = Some(app.clone());
                apply_category(category, &mut rule);
                cfg.rules.push(rule);
                *per_category.entry(category.as_str()).or_default() += 1;
            }
        }
    }
    let total: usize = per_category.values().sum();
    let breakdown: Vec<String> = per_category.iter().map(|(c, n)| format!("{c}: {n}")).collect();
    report.migrated(SRC, format!("{total} rule(s) from {apps} application(s) ({})", breakdown.join(", ")));
    if per_category.contains_key("float") {
        report.approximated(
            SRC,
            "the old category name 'float' means 'ignore' in komorebi; those windows are not managed \
             (use 'floating' for managed floating windows)",
        );
    }
}

#[cfg(test)]
mod tests {
    use tessera_core::WindowInfo;
    use tessera_core::rules::{ClassifyOptions, Eligibility, RuleSet, classify};
    use tessera_core::window::WindowFlags;

    use super::*;

    fn run(text: &str) -> (Config, MigrationReport) {
        let mut cfg = Config::default();
        let mut report = MigrationReport::default();
        migrate(text, &mut cfg, &mut report);
        (cfg, report)
    }

    #[test]
    fn floating_key_becomes_float() {
        let (cfg, report) = run(r#"{"Calc": {"floating": [{"kind": "Exe", "id": "calc.exe"}]}}"#);
        assert_eq!(cfg.rules.len(), 1, "{}", report.to_markdown());
        assert_eq!(cfg.rules[0].action, Some(RuleAction::Float));
    }

    #[test]
    fn float_key_means_ignore() {
        let (cfg, report) = run(r#"{"Steam": {"float": [{"kind": "Title", "id": "Friends List"}]}}"#);
        assert_eq!(cfg.rules[0].action, Some(RuleAction::Ignore));
        assert!(report.to_markdown().contains("'float' means 'ignore'"));
    }

    #[test]
    fn layered_applications_do_not_force_manage() {
        // H3: a layered rule must not bypass the other heuristics (tool windows, empty titles, ...).
        let (cfg, _) = run(r#"{"Steam": {"layered": [{"kind": "Exe", "id": "steamwebhelper.exe"}]}}"#);
        assert_eq!(cfg.rules[0].action, None);
        assert_eq!(cfg.rules[0].options, vec![RuleOption::Layered]);
        let set = RuleSet::compile(&cfg.rules).unwrap();
        let flags =
            WindowFlags { visible: true, caption: true, resizable: true, layered: true, ..WindowFlags::default() };
        let tooltip = WindowInfo {
            exe: "steamwebhelper.exe".into(),
            flags: WindowFlags { tool_window: true, ..flags },
            ..WindowInfo::default()
        };
        assert!(matches!(
            classify(&tooltip, &set.evaluate(&tooltip), ClassifyOptions::default()),
            Eligibility::Ignore(_)
        ));
        let main =
            WindowInfo { exe: "steamwebhelper.exe".into(), title: "Steam".into(), flags, ..WindowInfo::default() };
        assert_eq!(classify(&main, &set.evaluate(&main), ClassifyOptions::default()), Eligibility::Tile);
    }

    #[test]
    fn malformed_entries_are_reported() {
        let (cfg, report) = run(r#"{"A": 5, "B": {"ignore": 7, "weird": []}, "C": {"manage": [5]}}"#);
        assert!(cfg.rules.is_empty());
        let md = report.to_markdown();
        assert!(md.contains("A: expected an object"), "{md}");
        assert!(md.contains("B.ignore: expected an array"), "{md}");
        assert!(md.contains("B.weird: unknown category"), "{md}");
        assert!(md.contains("C.manage[0]"), "{md}");
    }
}

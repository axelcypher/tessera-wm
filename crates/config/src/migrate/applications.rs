//! `applications.json` (komorebi application specific configuration) → `[[rules]]`.

use serde_json::Value;
use tessera_core::rules::{RuleAction, RuleOption};

use super::{MigrationReport, rules};
use crate::Config;

const SRC: &str = "applications.json";

pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) {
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
    let mut count = 0usize;
    for (app, entry) in &root {
        if app.starts_with('$') {
            continue;
        }
        let Some(entry) = entry.as_object() else {
            report.skipped(SRC, format!("{app}: unexpected value"));
            continue;
        };
        for (key, list) in entry {
            let Some(items) = list.as_array() else { continue };
            for item in items {
                let mut rule = match rules::convert(item) {
                    Ok(r) => r,
                    Err(e) => {
                        report.skipped(SRC, format!("{app}.{key}: {e}"));
                        continue;
                    }
                };
                rule.name = Some(app.clone());
                match key.as_str() {
                    "ignore" => rule.action = Some(RuleAction::Ignore),
                    "manage" => rule.action = Some(RuleAction::Manage),
                    "float" => rule.action = Some(RuleAction::Float),
                    "layered" => {
                        rule.action = Some(RuleAction::Manage);
                        rule.options.push(RuleOption::Layered);
                    }
                    "tray_and_multi_window" => rule.options.push(RuleOption::TrayAndMultiWindow),
                    "object_name_change" => rule.options.push(RuleOption::ObjectNameChange),
                    "slow_application" => rule.options.push(RuleOption::SlowStart),
                    "border_overflow" => rule.options.push(RuleOption::BorderOverflow),
                    "transparency_ignore" => rule.transparency = Some(false),
                    other => {
                        report.skipped(SRC, format!("{app}.{other}: unknown category"));
                        continue;
                    }
                }
                cfg.rules.push(rule);
                count += 1;
            }
        }
    }
    report.migrated(SRC, format!("{count} rule(s) from {} application(s)", root.len()));
}

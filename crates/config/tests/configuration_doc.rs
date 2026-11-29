//! `docs/configuration.md` is the complete configuration reference. Its `[bar]` part is checked
//! against the schema so that it cannot drift again (V2-N1): the tables list exactly the keys of
//! `[bar]`, `[[bar.overrides]]` and `[bar.widgets.<name>]`, every value of their enumerations,
//! every built-in action, and the defaults of `[bar]` as they are.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use serde_json::Value;
use tessera_config::BarConfig;
use tessera_config::bar::{BarAction, BarOverride, PowerAction, WidgetConfig, WidgetKind};

fn doc() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/configuration.md")).unwrap()
}

/// The text from the heading `from` to the heading `to`.
fn part<'a>(doc: &'a str, from: &str, to: &str) -> &'a str {
    let start = doc.find(&format!("\n{from}\n")).unwrap_or_else(|| panic!("no heading {from}"));
    let end = start + doc[start..].find(&format!("\n{to}\n")).unwrap_or_else(|| panic!("no heading {to}"));
    &doc[start..end]
}

/// The rows of the key tables of a part: (key, type, default, description). `\|` inside a cell
/// is a literal bar.
fn rows(part: &str) -> Vec<[String; 4]> {
    part.lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| {
            let cells: Vec<String> = l
                .replace("\\|", "\u{1}")
                .trim_matches('|')
                .split('|')
                .map(|c| c.trim().replace('\u{1}', "|"))
                .collect();
            assert_eq!(cells.len(), 4, "a row needs 4 cells: {l}");
            let key = cells[0].trim_matches('`').to_owned();
            [key, cells[1].clone(), cells[2].clone(), cells[3].clone()]
        })
        .collect()
}

fn schema(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The keys of an object schema.
fn properties(schema: &Value) -> BTreeSet<String> {
    schema["properties"].as_object().unwrap().keys().cloned().collect()
}

/// Every string an enumeration of `$defs` allows (`enum` and `const` values, in any nesting).
fn enum_values(defs: &Value, name: &str) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(o) => {
                for (k, v) in o {
                    match (k.as_str(), v) {
                        ("const", Value::String(s)) => out.push(s.clone()),
                        ("enum", Value::Array(a)) => out.extend(a.iter().filter_map(Value::as_str).map(str::to_owned)),
                        _ => walk(v, out),
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&defs[name], &mut out);
    assert!(!out.is_empty(), "no values for {name}");
    out
}

#[test]
fn bar_reference_lists_exactly_the_keys_of_the_schema() {
    let doc = doc();
    let bar = schema(schemars::schema_for!(BarConfig));
    for (heading, next, keys) in [
        ("## [bar]", "### [[bar.overrides]]", properties(&bar)),
        ("### [[bar.overrides]]", "### [bar.widgets.<name>]", properties(&schema(schemars::schema_for!(BarOverride)))),
        ("### [bar.widgets.<name>]", "## [wallpaper]", properties(&schema(schemars::schema_for!(WidgetConfig)))),
    ] {
        let documented: BTreeSet<String> = rows(part(&doc, heading, next)).into_iter().map(|r| r[0].clone()).collect();
        let missing: Vec<&String> = keys.difference(&documented).collect();
        let stale: Vec<&String> = documented.difference(&keys).collect();
        assert!(missing.is_empty() && stale.is_empty(), "{heading}: missing {missing:?}, not in the schema {stale:?}");
    }
}

#[test]
fn bar_reference_lists_every_value_and_action() {
    let doc = doc();
    let section = part(&doc, "## [bar]", "## [wallpaper]");
    let defs = schema(schemars::schema_for!(BarConfig))["$defs"].clone();
    let row = |key: &str| -> String {
        rows(section).into_iter().find(|r| r[0] == key).map(|r| r.join(" | ")).unwrap_or_else(|| panic!("no row {key}"))
    };
    let mut missing = Vec::new();
    for (key, def) in [
        ("backdrop", "Backdrop"),
        ("position", "BarPosition"),
        ("type", "WidgetKind"),
        ("units", "WeatherUnits"),
        ("week_start", "WeekStart"),
        ("menu", "PowerAction"),
    ] {
        let text = row(key);
        for value in enum_values(&defs, def) {
            if !text.contains(&format!("`\"{value}\"`")) {
                missing.push(format!("{key}: \"{value}\""));
            }
        }
    }
    for kind in WidgetKind::ALL {
        assert!(row("type").contains(&format!("`\"{}\"`", kind.name())), "type {}", kind.name());
    }
    for action in PowerAction::ALL {
        assert!(row("menu").contains(&format!("`\"{}\"`", action.name())), "power action {}", action.name());
    }
    for action in BarAction::ALL {
        if !section.contains(&format!("`\"{}\"`", action.name())) {
            missing.push(format!("bar action \"{}\"", action.name()));
        }
    }
    assert!(missing.is_empty(), "docs/configuration.md [bar] misses {missing:?}");
}

#[test]
fn bar_reference_examples_are_valid() {
    let doc = doc();
    let section = part(&doc, "## [bar]", "## [wallpaper]");
    let mut examples = 0;
    for block in section.split("```toml\n").skip(1) {
        let text = block.split("```").next().unwrap();
        let cfg = tessera_config::parse_str(text, "configuration.md").unwrap_or_else(|e| panic!("{e}\n{text}"));
        let errors: Vec<_> = tessera_config::validate(&cfg)
            .into_iter()
            .filter(|d| d.severity == tessera_config::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}\n{text}");
        examples += 1;
    }
    assert!(examples > 0);
}

#[test]
fn bar_reference_shows_the_defaults() {
    let doc = doc();
    let table = rows(part(&doc, "## [bar]", "### [[bar.overrides]]"));
    let defaults = toml::Value::try_from(BarConfig::default()).unwrap();
    let mut wrong = Vec::new();
    for (key, value) in defaults.as_table().unwrap() {
        let shown = match value {
            toml::Value::Table(_) => continue,
            other => format!("`{other}`"),
        };
        let row = table.iter().find(|r| r[0] == *key).unwrap_or_else(|| panic!("no row {key}"));
        if row[2] != shown {
            wrong.push(format!("{key}: documented {}, default {shown}", row[2]));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The reference names the limit of `[[wallpaper.widgets]]` as the check applies it (P9v13-N7).
#[test]
fn wallpaper_widgets_reference_names_the_limit() {
    let doc = doc();
    let widgets = part(&doc, "### [[wallpaper.widgets]]", "### [[wallpaper.schedule]]");
    let limit = format!("(at most {})", tessera_config::widget::MAX_WIDGETS);
    assert!(widgets.contains(&limit), "the reference should say {limit}");
}

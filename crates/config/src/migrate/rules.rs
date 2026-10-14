//! Conversion of komorebi rule identifiers (`IdWithIdentifier`) into Tessera matchers.

use serde_json::Value;
use tessera_core::rules::{Matcher, Pattern, Rule};

/// Field of a komorebi identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Exe,
    Class,
    Title,
    Path,
}

fn pattern_for(kind: Kind, id: &str, strategy: &str) -> Result<Matcher, String> {
    let s = id.to_owned();
    let p = |f: fn(&mut Pattern, String), negate: bool| {
        let mut pat = Pattern { negate, ..Pattern::default() };
        f(&mut pat, s.clone());
        Matcher::Pattern(pat)
    };
    Ok(match strategy {
        "Legacy" | "" => {
            if kind == Kind::Title {
                p(|x, v| x.contains = Some(v), false)
            } else {
                Matcher::Equals(s)
            }
        }
        "Equals" => Matcher::Equals(s),
        "DoesNotEqual" => p(|x, v| x.equals = Some(v), true),
        "StartsWith" => p(|x, v| x.starts_with = Some(v), false),
        "DoesNotStartWith" => p(|x, v| x.starts_with = Some(v), true),
        "EndsWith" => p(|x, v| x.ends_with = Some(v), false),
        "DoesNotEndWith" => p(|x, v| x.ends_with = Some(v), true),
        "Contains" => p(|x, v| x.contains = Some(v), false),
        "DoesNotContain" => p(|x, v| x.contains = Some(v), true),
        "Regex" => p(|x, v| x.regex = Some(v), false),
        other => return Err(format!("unknown matching_strategy '{other}'")),
    })
}

fn add(slot: &mut Option<Matcher>, m: Matcher) {
    *slot = Some(match slot.take() {
        None => m,
        Some(Matcher::All(mut v)) => {
            v.push(m);
            Matcher::All(v)
        }
        Some(existing) => Matcher::All(vec![existing, m]),
    });
}

/// Converts one identifier object (`{"kind": "Exe", "id": "x.exe", "matching_strategy": ...}`).
fn apply_identifier(rule: &mut Rule, v: &Value) -> Result<(), String> {
    // Very old komorebi versions used `["Exe", "x.exe"]` pairs.
    if let Some(arr) = v.as_array()
        && arr.len() == 2
        && arr.iter().all(Value::is_string)
    {
        let kind = arr[0].as_str().unwrap_or_default();
        let id = arr[1].as_str().unwrap_or_default();
        return apply_parts(rule, kind, id, "Legacy");
    }
    let obj = v.as_object().ok_or_else(|| format!("expected an identifier object, found {v}"))?;
    let kind = obj.get("kind").and_then(Value::as_str).ok_or("identifier without 'kind'")?;
    let id = obj.get("id").and_then(Value::as_str).ok_or("identifier without 'id'")?;
    let strategy = obj.get("matching_strategy").and_then(Value::as_str).unwrap_or("Legacy");
    apply_parts(rule, kind, id, strategy)
}

fn apply_parts(rule: &mut Rule, kind: &str, id: &str, strategy: &str) -> Result<(), String> {
    let kind = match kind {
        "Exe" => Kind::Exe,
        "Class" => Kind::Class,
        "Title" => Kind::Title,
        "Path" => Kind::Path,
        other => return Err(format!("unknown identifier kind '{other}'")),
    };
    let m = pattern_for(kind, id, strategy)?;
    let slot = match kind {
        Kind::Exe => &mut rule.exe,
        Kind::Class => &mut rule.class,
        Kind::Title => &mut rule.title,
        Kind::Path => &mut rule.path,
    };
    add(slot, m);
    Ok(())
}

/// Converts a komorebi rule: a single identifier or an array of identifiers that must all match.
pub(super) fn convert(v: &Value) -> Result<Rule, String> {
    let mut rule = Rule::default();
    match v {
        Value::Array(items) if items.first().is_some_and(Value::is_object) || items.is_empty() => {
            if items.is_empty() {
                return Err("empty composite rule".into());
            }
            for item in items {
                apply_identifier(&mut rule, item)?;
            }
        }
        other => apply_identifier(&mut rule, other)?,
    }
    Ok(rule)
}

/// Short human readable description of a rule's conditions for the report.
pub(super) fn describe(rule: &Rule) -> String {
    let mut parts = Vec::new();
    for (name, m) in [("exe", &rule.exe), ("class", &rule.class), ("title", &rule.title), ("path", &rule.path)] {
        if let Some(m) = m {
            parts.push(format!("{name} {}", describe_matcher(m)));
        }
    }
    parts.join(" and ")
}

fn describe_matcher(m: &Matcher) -> String {
    match m {
        Matcher::Equals(s) => format!("= {s:?}"),
        Matcher::Pattern(p) => {
            let neg = if p.negate { "not " } else { "" };
            let (op, v) = if let Some(v) = &p.equals {
                ("=", v)
            } else if let Some(v) = &p.contains {
                ("contains", v)
            } else if let Some(v) = &p.starts_with {
                ("starts with", v)
            } else if let Some(v) = &p.ends_with {
                ("ends with", v)
            } else if let Some(v) = &p.regex {
                ("matches", v)
            } else {
                ("?", &String::new())
            };
            format!("{neg}{op} {v:?}")
        }
        Matcher::All(list) => list.iter().map(describe_matcher).collect::<Vec<_>>().join(" and "),
    }
}

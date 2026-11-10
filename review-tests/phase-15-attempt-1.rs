// Review phase 15, attempt 1: window variants inside a rule (`[[rules.windows]]`) and the
// app-centric App rules page ("Combine into one app").
//
// Runs as an integration test of a scratch crate outside the workspace (no product file is
// touched). Its Cargo.toml:
//
//     [package]
//     name = "p15-review"
//     version = "0.0.0"
//     edition = "2024"
//     [workspace]
//     [dependencies]
//     tessera-core = { path = "<repo>/crates/core" }
//     tessera-settings = { path = "<repo>/crates/settings" }
//     toml = { version = "1.1", features = ["preserve_order"] }
//     proptest = "1.5"
//     serde = { version = "1", features = ["derive"] }
//     [[test]]
//     name = "phase15"
//     path = "<repo>/review-tests/phase-15-attempt-1.rs"
//
// (with the repository's Cargo.lock copied next to it). Run: `cargo +1.97.0 test --test phase15`,
// the property test with `PROPTEST_CASES=20000 cargo +1.97.0 test --release --test phase15`.
//
// `p15_ok_*`: behaviour the review confirms. `p15_bug_*`: findings (fail on purpose).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;
use serde::Deserialize;
use tessera_core::rules::{Rule, RuleAction, RuleOutcome, RuleSet};
use tessera_core::window::WindowInfo;
use tessera_settings::app_rules;
use toml::{Table, Value};

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    rules: Vec<Rule>,
}

fn values(text: &str) -> Vec<Value> {
    let t: Table = toml::from_str(text).unwrap();
    t["rules"].as_array().unwrap().clone()
}

fn to_rules(v: &[Value]) -> Result<Vec<Rule>, String> {
    let mut t = Table::new();
    t.insert("rules".into(), Value::Array(v.to_vec()));
    Value::Table(t).try_into::<File>().map(|f| f.rules).map_err(|e| e.to_string())
}

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo { exe: exe.into(), class: class.into(), title: title.into(), ..WindowInfo::default() }
}

/// The outcome without the matched indices (they differ by construction); two `ignore`s are the
/// same whatever else they carry.
fn same(a: &RuleOutcome, b: &RuleOutcome) -> bool {
    if a.action == Some(RuleAction::Ignore) && b.action == Some(RuleAction::Ignore) {
        return true;
    }
    let norm = |o: &RuleOutcome| {
        let mut o = o.clone();
        o.matched.clear();
        o.options.sort_by_key(|x| format!("{x:?}"));
        o
    };
    norm(a) == norm(b)
}

const WINDOWS: [(&str, &str); 8] =
    [("", ""), ("A", ""), ("B", ""), ("AB", ""), ("", "C"), ("A", "C"), ("B", "C"), ("AB", "C")];

/// Combines `members` of `rules` and returns the first window (title, class) that the combined
/// file treats differently from the flat one, if any.
fn combined_differs(rules: &[Value], members: &[usize]) -> Option<String> {
    let Ok(c) = app_rules::combine(rules, members) else { return None };
    let after = app_rules::combined_rules(rules, members, c.table);
    let flat = RuleSet::compile(&to_rules(rules).ok()?).ok()?;
    let combined = match to_rules(&after) {
        Ok(r) => RuleSet::compile(&r).unwrap(),
        Err(e) => return Some(format!("the combined file does not load: {e}")),
    };
    for (title, class) in WINDOWS {
        let w = win("app.exe", class, title);
        let (a, b) = (flat.evaluate(&w), combined.evaluate(&w));
        if !same(&a, &b) {
            return Some(format!("title {title:?} class {class:?}: flat {a:?} vs combined {b:?}"));
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Core semantics
// ---------------------------------------------------------------------------------------------

/// A runtime rule appended after a rule with variants and evaluated incrementally gives the same
/// outcome as a full evaluation; the variant's override of the app's `ignore` holds, the runtime
/// rule is a rule of its own (an `ignore` of it wins).
#[test]
fn p15_ok_runtime_rule_after_variants_incremental_equals_full() {
    let rules = to_rules(&values(
        "[[rules]]\nexe = \"app.exe\"\naction = \"ignore\"\n\
         [[rules.windows]]\ntitle = { contains = \"A\" }\naction = \"tile\"\n\
         [[rules.windows]]\ntitle = { contains = \"B\" }\nworkspace = \"w\"\n",
    ))
    .unwrap();
    let runtime: Rule = toml::from_str("exe = \"app.exe\"\ntitle = { contains = \"B\" }\naction = \"ignore\"").unwrap();
    let mut set = RuleSet::compile(&rules).unwrap();
    let w = win("app.exe", "", "AB");
    let before = set.evaluate(&w);
    assert_eq!(before.action, Some(RuleAction::Tile), "the variant replaces the app's ignore");
    let start = set.len();
    set.push(&runtime).unwrap();
    let incremental = set.evaluate_from(&w, start, before);
    let full = set.evaluate(&w);
    assert_eq!(incremental, full);
    assert_eq!(full.action, Some(RuleAction::Ignore), "an ignore of another rule wins");
    let only_a = set.evaluate(&win("app.exe", "", "A"));
    assert_eq!(only_a.action, Some(RuleAction::Tile));
}

/// `windows_match = "first"`: a later rule (another entry) is not affected by the skip, also when
/// it follows directly.
#[test]
fn p15_ok_first_only_does_not_leak_into_the_next_rule() {
    let rules = to_rules(&values(
        "[[rules]]\nexe = \"app.exe\"\nwindows_match = \"first\"\n\
         [[rules.windows]]\ntitle = { contains = \"A\" }\nborder = false\n\
         [[rules.windows]]\ntitle = { contains = \"B\" }\naction = \"float\"\n\
         [[rules]]\nexe = \"app.exe\"\nwindows_match = \"first\"\n\
         [[rules.windows]]\ntitle = { contains = \"B\" }\ntitlebar = false\n",
    ))
    .unwrap();
    let set = RuleSet::compile(&rules).unwrap();
    let o = set.evaluate(&win("app.exe", "", "AB"));
    assert!(!o.border, "the first variant applies");
    assert_eq!(o.action, None, "the second variant of the same rule does not");
    assert!(!o.titlebar, "the variant of the next rule applies");
}

// ---------------------------------------------------------------------------------------------
// Combine into one app
// ---------------------------------------------------------------------------------------------

/// The reported Chrome case: five separate rules combine and behave the same.
#[test]
fn p15_ok_chrome_with_several_rules_combines_equivalently() {
    let r = values(
        "[[rules]]\nexe = \"app.exe\"\naction = \"tile\"\nworkspace = \"w\"\nmonitor = 1\nenforce = \"always\"\n\
         [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"A\" }\ntransparency = false\n\
         [[rules]]\nexe = \"app.exe\"\nclass = \"C\"\naction = \"float\"\n\
         [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"B\" }\nworkspace = \"x\"\n\
         [[rules]]\nexe = \"app.exe\"\nborder = false\n",
    );
    assert!(app_rules::combine(&r, &[0, 1, 2, 3, 4]).is_ok());
    assert_eq!(combined_differs(&r, &[0, 1, 2, 3, 4]), None);
}

/// Finding: a default member with `windows_match = "first"` (no effect without variants, only a
/// warning) is copied into the combined entry, where it makes only the first matching variant
/// apply. `combine` does not model `windows_match` and allows it.
#[test]
fn p15_bug_combine_copies_windows_match_of_a_default() {
    let r = values(
        "[[rules]]\nexe = \"app.exe\"\nwindows_match = \"first\"\n\
         [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"A\" }\nborder = false\n\
         [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"B\" }\naction = \"float\"\n",
    );
    assert_eq!(combined_differs(&r, &[0, 1, 2]), None);
}

/// Finding: a variant member with `windows_match` keeps the key inside the window variant, which
/// does not accept it (`deny_unknown_fields`): the combined file no longer loads.
#[test]
fn p15_bug_combine_keeps_windows_match_in_a_variant() {
    let r = values(
        "[[rules]]\nexe = \"app.exe\"\naction = \"tile\"\n\
         [[rules]]\nexe = \"app.exe\"\ntitle = { contains = \"A\" }\nwindows_match = \"first\"\naction = \"float\"\n",
    );
    assert_eq!(combined_differs(&r, &[0, 1]), None);
}

// Random groups of rules of one app (with a rule of no app between them): whenever `combine`
// allows it, the combined file must behave like the flat one for every window.

fn opt<T: Clone + std::fmt::Debug + 'static>(xs: Vec<T>) -> impl Strategy<Value = Option<T>> {
    prop_oneof![Just(None), proptest::sample::select(xs).prop_map(Some)]
}

fn entry(exe: bool) -> impl Strategy<Value = Table> {
    (
        opt(vec!["A", "B"]),
        proptest::bool::weighted(0.2),
        opt(vec!["tile", "float", "ignore", "manage"]),
        opt(vec!["w1", "w2"]),
        opt(vec![0_i64, 1]),
        opt(vec!["initial", "always"]),
        opt(vec![true, false]),
        opt(vec![true]),
        opt(vec![true, false]),
        proptest::bool::weighted(0.1),
    )
        .prop_map(move |(title, class, action, ws, mon, enforce, sticky, scratch, border, geometry)| {
            let mut t = Table::new();
            if exe {
                t.insert("exe".into(), Value::String("app.exe".into()));
            }
            if let Some(x) = title {
                let mut m = Table::new();
                m.insert("contains".into(), Value::String(x.into()));
                t.insert("title".into(), Value::Table(m));
            }
            if class || !exe {
                t.insert("class".into(), Value::String("C".into()));
            }
            let mut put = |k: &str, v: Option<Value>| {
                if let Some(v) = v {
                    t.insert(k.into(), v);
                }
            };
            put("action", action.map(|a| Value::String(a.into())));
            put("workspace", ws.map(|w| Value::String(w.into())));
            put("monitor", mon.map(Value::Integer));
            put("enforce", enforce.map(|e| Value::String(e.into())));
            put("sticky", sticky.map(Value::Boolean));
            put("scratchpad", scratch.map(Value::Boolean));
            put("border", border.map(Value::Boolean));
            if geometry {
                let g: Table = toml::from_str("x = 0\ny = 0\nwidth = 100\nheight = 100").unwrap();
                t.insert("geometry".into(), Value::Table(g));
            }
            t
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    #[test]
    fn p15_random_combine_is_equivalent_or_refused(
        members in proptest::collection::vec(entry(true), 2..=5),
        other in proptest::option::of(entry(false)),
        at in 1_usize..4,
    ) {
        let mut rules: Vec<Value> = members.into_iter().map(Value::Table).collect();
        let n = rules.len();
        let mut idx: Vec<usize> = (0..n).collect();
        if let Some(o) = other {
            let at = at.min(n - 1);
            rules.insert(at, Value::Table(o));
            idx = (0..=n).filter(|&i| i != at).collect();
        }
        let diff = combined_differs(&rules, &idx);
        prop_assert!(diff.is_none(), "{:#?}\n{}", rules, diff.unwrap_or_default());
    }
}

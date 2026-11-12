// Review phase 15, attempt 5 (Nachprüfung): P15v4-N1, "Combine into one app" refuses only where
// the path is one of several alternatives (`match = "any"` with a class or title).
//
// Runs like `phase-15-attempt-4.rs` as an integration test of a scratch crate outside the
// workspace (shares the workspace's `Cargo.lock` and target directory):
//
//     [[test]]
//     name = "phase15v5"
//     path = "<repo>/review-tests/phase-15-attempt-5.rs"
//
// P15v4-M1 (`AppIcons::update_at`) is private to `tessera-settings` and cannot be driven from here;
// the review checked it by reading the code and by the unit test in `ui/app_icons.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::parse_str;
use tessera_core::rules::{Rule, RuleOutcome, RuleSet};
use tessera_core::window::{WindowFlags, WindowInfo};
use toml::{Table, Value};

fn rules_of(text: &str) -> Vec<Value> {
    let doc: Table = toml::from_str(text).unwrap();
    doc["rules"].as_array().unwrap().clone()
}

fn compile(rules: &[Value]) -> RuleSet {
    let mut doc = Table::new();
    doc.insert("rules".into(), Value::Array(rules.to_vec()));
    let text = toml::to_string(&doc).unwrap();
    let parsed: Vec<Rule> = parse_str(&text, "test").unwrap_or_else(|e| panic!("{e}\n{text}")).rules.clone();
    RuleSet::compile(&parsed).unwrap()
}

fn outcome(o: RuleOutcome) -> String {
    format!("{:?}", RuleOutcome { matched: Vec::new(), ..o })
}

/// Every window of a small grid gets the same outcome before and after combining.
fn same_outcome(rules: &[Value], combined: &Table) {
    let before = compile(rules);
    let after = compile(&[Value::Table(combined.clone())]);
    for exe in ["x.exe", "y.exe"] {
        for class in ["Dlg", "Main"] {
            for title in ["Prefs", "t"] {
                for path in [r"C:\x\x.exe", r"D:\x.exe"] {
                    let w = WindowInfo {
                        exe: exe.into(),
                        class: class.into(),
                        title: title.into(),
                        path: path.into(),
                        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
                        ..WindowInfo::default()
                    };
                    assert_eq!(outcome(before.evaluate(&w)), outcome(after.evaluate(&w)), "{w:?}\n{combined:?}");
                }
            }
        }
    }
}

/// `match = "any"` with the path as its only condition: combined now, with the same outcome.
#[test]
fn p15v5_ok_path_as_only_alternative_is_combined() {
    for second in ["class = \"Dlg\"", "title = \"Prefs\"", "match = \"any\"\nclass = \"Dlg\""] {
        let text = format!(
            "[[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nmatch = \"any\"\naction = \"float\"\n\
             [[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\n{second}\nworkspace = \"W\"\n"
        );
        let rules = rules_of(&text);
        if second.contains("match") {
            // The second entry has a class besides the path: still refused.
            let e = tessera_settings::app_rules::combine(&rules, &[0, 1]).unwrap_err();
            assert!(e.contains("matches any of its conditions"), "{e}");
            continue;
        }
        let c = tessera_settings::app_rules::combine(&rules, &[0, 1]).unwrap_or_else(|e| panic!("{e}\n{text}"));
        same_outcome(&rules, &c.table);
    }
}

/// With a class or a title beside the path the refusal of P15v3-M1 stays.
#[test]
fn p15v5_ok_refusal_stays_with_class_or_title() {
    for extra in ["class = \"Dlg\"", "title = { any = [\"Prefs\"] }"] {
        let text = format!(
            "[[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nmatch = \"any\"\n{extra}\naction = \"float\"\n\
             [[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\naction = \"tile\"\n"
        );
        let e = tessera_settings::app_rules::combine(&rules_of(&text), &[0, 1]).unwrap_err();
        assert!(e.contains("matches any of its conditions"), "{e}");
    }
}

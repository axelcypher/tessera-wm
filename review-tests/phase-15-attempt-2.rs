// Review phase 15, attempt 2 (follow-up of P15-M1, P15-N1 to N5): "Combine into one app" with
// `windows_match`, the new variants written one per line, and `tesserac check` judging a
// variant's keys with the behaviour of its app.
//
// Runs as an integration test of a scratch crate outside the workspace (no product file is
// touched), like `phase-15-attempt-1.rs`, with `tessera-config` added to the dependencies:
//
//     tessera-config = { path = "<repo>/crates/config" }
//     [[test]]
//     name = "phase15v2"
//     path = "<repo>/review-tests/phase-15-attempt-2.rs"
//
// `p15v2_ok_*`: behaviour the review confirms. `p15v2_bug_*`: findings (fail on purpose).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::{Severity, parse_str, validate};
use tessera_core::rules::RuleSet;
use tessera_core::window::WindowInfo;
use tessera_settings::app_rules;
use tessera_settings::keypath::KeyPath;
use tessera_settings::patch::{Style, render};
use toml::{Table, Value};

fn no_hint(_: &KeyPath) -> Option<Style> {
    None
}

fn warnings(text: &str) -> Vec<String> {
    let cfg = parse_str(text, "test").unwrap();
    validate(&cfg).into_iter().filter(|d| d.severity == Severity::Warning).map(|d| d.to_string()).collect()
}

/// Combines all rules of `text` (one app) and writes the result into the file with the patcher.
fn combine_and_write(text: &str) -> String {
    let doc: Table = toml::from_str(text).unwrap();
    let rules = doc["rules"].as_array().unwrap().clone();
    let members: Vec<usize> = (0..rules.len()).collect();
    let c = app_rules::combine(&rules, &members).unwrap();
    let mut to = doc.clone();
    to.insert("rules".into(), Value::Array(app_rules::combined_rules(&rules, &members, c.table)));
    render(text, &to, &no_hint).unwrap()
}

fn same_for(before: &str, after: &str, windows: &[(&str, &str)]) {
    let a = parse_str(before, "before").unwrap();
    let b = parse_str(after, "after").unwrap();
    let (a, b) = (RuleSet::compile(&a.rules).unwrap(), RuleSet::compile(&b.rules).unwrap());
    for (class, title) in windows {
        let w = WindowInfo { exe: "chrome.exe".into(), class: (*class).into(), title: (*title).into(), ..Default::default() };
        let (mut x, mut y) = (a.evaluate(&w), b.evaluate(&w));
        x.matched.clear();
        y.matched.clear();
        assert_eq!(x, y, "{class}/{title}\n{after}");
    }
}

/// P15-N2: Combine writes the variants one per line; the file loads with the full loader and
/// behaves like before.
#[test]
fn p15v2_ok_combined_variants_are_written_one_per_line_and_load() {
    let text = "[general]\ndefault_workspaces = [\"web\"]\n\n\
                [[rules]]\nexe = \"chrome.exe\"\nworkspace = \"web\"\n\n\
                [[rules]]\nexe = \"chrome.exe\"\ntitle = { contains = \"Picture\" }\naction = \"float\"\nsticky = true\n\n\
                [[rules]]\nexe = \"chrome.exe\"\nclass = \"Chrome_WidgetWin_2\"\naction = \"ignore\"\n";
    let out = combine_and_write(text);
    assert!(out.contains("windows = [\n    { "), "{out}");
    assert_eq!(out.matches("\n    { ").count(), 2, "{out}");
    same_for(text, &out, &[("", ""), ("", "Picture"), ("Chrome_WidgetWin_2", ""), ("Chrome_WidgetWin_2", "Picture")]);
}

/// The rules written as an inline array of inline tables: the multi-line variant array then sits
/// inside an inline table. Still valid TOML that loads and behaves the same.
#[test]
fn p15v2_ok_combine_into_inline_rules_stays_valid() {
    let text = "rules = [{ exe = \"chrome.exe\", border = false }, \
                { exe = \"chrome.exe\", title = { contains = \"Picture\" }, action = \"float\" }]\n";
    let out = combine_and_write(text);
    same_for(text, &out, &[("", ""), ("", "Picture")]);
}

/// P15-N3: the app's behaviour counts for a variant's keys (stack for an app that floats, slot
/// for an app in the scratchpad, workspace for an app in the scratchpad).
#[test]
fn p15v2_ok_variant_keys_are_judged_with_the_app() {
    let w = warnings("[[rules]]\nexe = \"a.exe\"\nscratchpad = true\n[[rules.windows]]\nclass = \"X\"\nworkspace = 1\n");
    assert!(w.iter().any(|m| m.contains("rules[0].windows[0].workspace")), "{w:?}");
    let w = warnings("[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules.windows]]\nclass = \"X\"\nstack = \"s\"\n");
    assert!(w.iter().any(|m| m.contains("rules[0].windows[0].stack")), "{w:?}");
    // A variant that sets another action is judged with it.
    let w = warnings("[[rules]]\nexe = \"a.exe\"\naction = \"float\"\n[[rules.windows]]\nclass = \"X\"\naction = \"tile\"\nstack = \"s\"\n");
    assert!(w.is_empty(), "{w:?}");
}

/// Finding: a warning about the app's own keys (`scratchpad = true` with `action = "tile"`) is
/// repeated once per variant and points at a key the variant does not set.
#[test]
fn p15v2_bug_app_warning_repeated_for_each_variant() {
    let w = warnings(
        "[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\nscratchpad = true\n\
         [[rules.windows]]\nclass = \"X\"\nborder = false\n[[rules.windows]]\nclass = \"Y\"\nborder = false\n",
    );
    assert_eq!(w.len(), 1, "{w:?}");
}

/// Finding: `scratchpad = false` (or `sticky = false`) in a variant does not float its windows in
/// the engine (`effective_action` looks for `true`), but `own_keys` then drops the app's action:
/// the variant's stack under an app that ignores its windows is not pointed out.
#[test]
fn p15v2_bug_variant_false_flag_drops_app_action() {
    let w = warnings(
        "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules.windows]]\nclass = \"X\"\nscratchpad = false\nstack = \"s\"\n",
    );
    assert!(w.iter().any(|m| m.contains("rules[0].windows[0].stack")), "{w:?}");
}

//! Tests of the review of phase 8, attempt 2 (`docs/reviews/phase-8-attempt-2.md`), adopted from
//! `review-tests/phase-8-attempt-2.rs`: the parts that use the public interfaces of the
//! configuration and the rules (which community `ignore`s a rule of yours overrides, the list
//! `overridden`, the real community file, the switch of rule regexes to `regex-automata`). The
//! tests that need the simulated desktop of the manager tests are in
//! `crates/daemon/src/manager/tests_p8a2.rs`.
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed
//! commit and pass since the fixes (P8v2-M1, P8v2-N1); `measure_*` tests print numbers (run them
//! with `--release --nocapture --test-threads 1`; `REVIEW_ASC` names the real community file).
//!
//! Changes against the reviewer's version: `measure_narrow_ignores_of_the_real_file` also checks
//! that no narrow `ignore` is lifted by a placement and that the whole-application `ignore`s are
//! lifted and listed, and it counts the JetBrains IDEs and Photoshop separately.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::Instant;

use proptest::prelude::*;
use tessera_config::community::{self, BUDGET};
use tessera_core::WindowInfo;
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, RuleSet, WorkspaceRef};

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo { exe: exe.into(), class: class.into(), title: title.into(), ..WindowInfo::default() }
}

fn placed(exe: &str, workspace: &str) -> Rule {
    Rule {
        exe: Some(Matcher::Equals(exe.into())),
        workspace: Some(WorkspaceRef::Name(workspace.into())),
        ..Rule::default()
    }
}

fn real_file() -> Option<String> {
    let path = std::env::var("REVIEW_ASC").ok()?;
    Some(std::fs::read_to_string(path).unwrap())
}

// ---------------------------------------------------------------------------------------------
// "Your rules win": what a rule that implies management lifts.

/// The real file: the community `ignore` rules that concern only some windows of an application
/// (a class or title condition) stay in force when a rule of yours places the application by its
/// executable (`exe = "<exe>", workspace = "x"`); the `ignore`s of whole applications give way
/// and are listed in `overridden`.
#[test]
fn measure_narrow_ignores_of_the_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let rules = &c.converted.rules;
    let exe_of = |r: &Rule| match &r.exe {
        Some(Matcher::Equals(e)) => Some(e.clone()),
        _ => None,
    };
    let (mut narrow, mut lifted, mut listed) = (0, 0, 0);
    let (mut whole, mut whole_lifted, mut whole_listed) = (0, 0, 0);
    for (i, r) in rules.iter().enumerate() {
        if r.action != Some(RuleAction::Ignore) {
            continue;
        }
        // An executable of the same application (from this rule or a sibling rule).
        let exe = exe_of(r).or_else(|| rules.iter().filter(|o| o.name == r.name).find_map(exe_of));
        let Some(exe) = exe else { continue };
        let Some(mut w) = community::example_window(r) else { continue };
        w.exe.clone_from(&exe);
        if !c.layer.matches(i, &w) {
            continue;
        }
        let user = [placed(&exe, "x")];
        let rs = RuleSet::with_base(Arc::clone(&c.layer), &user).unwrap();
        let is_lifted = rs.evaluate(&w).action.is_none();
        let o = c.overridden_by(&RuleSet::compile(&user).unwrap());
        let is_listed = o.iter().any(|o| Some(&o.entry) == r.name.as_ref() && o.conditions == community::describe(r));
        if r.class.is_none() && r.title.is_none() && r.path.is_none() {
            whole += 1;
            whole_lifted += usize::from(is_lifted);
            whole_listed += usize::from(is_listed);
        } else {
            narrow += 1;
            lifted += usize::from(is_lifted);
            listed += usize::from(is_listed);
        }
    }
    println!("narrow ignores with an executable of the application: {narrow}; lifted: {lifted}; listed: {listed}");
    println!("ignores of whole applications: {whole}; lifted: {whole_lifted}; listed: {whole_listed}");
    assert_eq!((lifted, listed), (0, 0), "a placement lifts no narrow ignore");
    assert_eq!((whole_lifted, whole_listed), (whole, whole), "and every ignore of a whole application");

    // The JetBrains IDEs (their dialogs, `SunAwtDialog`) and Photoshop (`PSDialogBox`; the file
    // names no executable for it).
    let apps = [
        ("CLion", "clion64.exe"),
        ("GoLand", "goland64.exe"),
        ("IntelliJ IDEA", "idea64.exe"),
        ("JetBrains Client", "jetbrains_client64.exe"),
        ("PhpStorm", "phpstorm64.exe"),
        ("PyCharm", "pycharm64.exe"),
        ("Rider", "rider64.exe"),
        ("RustRover", "rustrover64.exe"),
        ("WebStorm", "webstorm64.exe"),
        ("Adobe Photoshop", "Photoshop.exe"),
    ];
    let (mut ignores, mut effective) = (0, 0);
    for (entry, exe) in apps {
        let rs = RuleSet::with_base(Arc::clone(&c.layer), &[placed(exe, "code")]).unwrap();
        for (i, r) in rules.iter().enumerate() {
            if r.name.as_deref() != Some(entry) || r.action != Some(RuleAction::Ignore) {
                continue;
            }
            let Some(mut w) = community::example_window(r) else { continue };
            w.exe = exe.into();
            if !c.layer.matches(i, &w) {
                continue;
            }
            ignores += 1;
            if rs.evaluate(&w).action == Some(RuleAction::Ignore) {
                effective += 1;
            }
        }
    }
    println!("JetBrains IDEs and Photoshop placed by exe: {ignores} narrow ignores, {effective} still in force");
    assert_eq!(effective, ignores);
}

/// `overridden` was computed with an example window that only had the community rule's values:
/// a user rule with one more condition (a title) did not match it, although it lifts the
/// `ignore` for the windows it is written for. The status lists it now.
#[test]
fn bug_overridden_misses_a_rule_with_more_conditions() {
    let text = r#"{"Zoom": {"ignore": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]}}"#;
    let c = community::compile(text, &[]).unwrap();
    let user = Rule {
        title: Some(Matcher::Pattern(Pattern { contains: Some("Meeting".into()), ..Pattern::default() })),
        ..placed("zoom.exe", "chat")
    };
    let rs = RuleSet::with_base(Arc::clone(&c.layer), std::slice::from_ref(&user)).unwrap();
    assert_eq!(rs.evaluate(&win("Zoom.exe", "ZPContentViewWndClass", "Zoom Meeting")).action, None, "lifted");
    let listed = c.overridden_by(&RuleSet::compile(&[user]).unwrap());
    assert!(!listed.is_empty(), "the rule that lifts the ignore for Zoom meetings is not listed");
}

// ---------------------------------------------------------------------------------------------
// The real file and the budget.

#[test]
fn measure_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let t = Instant::now();
    let rounds = 10;
    let mut c = None;
    for _ in 0..rounds {
        c = Some(community::compile(&text, &[]).unwrap());
    }
    let compile = t.elapsed() / rounds;
    let c = c.unwrap();
    let l = &c.layer;
    println!(
        "real file: {} entries, {} rules, {} skipped, {} conditions, {} regexes, {} KiB compiled; compile {compile:?}",
        c.converted.entries.len(),
        l.len(),
        c.converted.skipped.len(),
        l.conditions(),
        l.regexes(),
        l.regex_memory() / 1024
    );
    assert!(c.converted.skipped.is_empty(), "{:?}", c.converted.skipped);
    assert!(l.conditions() * 10 < BUDGET.conditions && l.regexes() * 2 < BUDGET.regexes);
    let rs = RuleSet::with_base(Arc::clone(&c.layer), &[]).unwrap();
    let windows = [
        win("firefox.exe", "MozillaWindowClass", "Phase 8 review - Mozilla Firefox"),
        win("Code.exe", "Chrome_WidgetWin_1", "rules.rs - windowmanager - Visual Studio Code"),
        win("explorer.exe", "CabinetWClass", "Downloads"),
    ];
    for w in &windows {
        let _ = rs.evaluate(w);
    }
    let t = Instant::now();
    let n = 10_000;
    for i in 0..n {
        let _ = rs.evaluate(&windows[i % windows.len()]);
    }
    println!("real file: {:?} per window evaluation", t.elapsed() / u32::try_from(n).unwrap());
    // `overridden` for a configuration with a hundred rules (it is computed on the updater
    // thread whenever the rules or the file change).
    let user: Vec<Rule> = (0..100)
        .map(|i| Rule {
            title: (i % 3 == 0).then(|| Matcher::Pattern(Pattern { contains: Some("x".into()), ..Pattern::default() })),
            ..placed(&format!("app{i}.exe"), "x")
        })
        .collect();
    let user = RuleSet::compile(&user).unwrap();
    let t = Instant::now();
    let o = c.overridden_by(&user);
    println!("real file: overridden for 100 rules of yours in {:?} ({} entries)", t.elapsed(), o.len());
}

// ---------------------------------------------------------------------------------------------
// The switch from `regex` to `regex-automata`: configured rules match as before.

fn title_regex(re: &str, case_sensitive: bool) -> Rule {
    Rule {
        title: Some(Matcher::Pattern(Pattern { regex: Some(re.into()), case_sensitive, ..Pattern::default() })),
        ..Rule::default()
    }
}

/// What the reviewed version did: `regex::RegexBuilder` with a size limit of 1 MiB.
fn old_regex(re: &str, case_sensitive: bool) -> Option<regex::Regex> {
    regex::RegexBuilder::new(re).case_insensitive(!case_sensitive).size_limit(1 << 20).build().ok()
}

fn compare(re: &str, case_sensitive: bool, haystack: &str) -> Result<(), String> {
    let new = RuleSet::compile(&[title_regex(re, case_sensitive)]);
    let old = old_regex(re, case_sensitive);
    match (new, old) {
        (Ok(set), Some(old)) => {
            let n = !set.evaluate(&win("a.exe", "c", haystack)).matched.is_empty();
            let o = old.is_match(haystack);
            if n == o { Ok(()) } else { Err(format!("{re:?} cs={case_sensitive} on {haystack:?}: new {n}, old {o}")) }
        }
        (Err(_), None) => Ok(()),
        (n, o) => Err(format!("{re:?}: compiles new {}, old {}", n.is_ok(), o.is_some())),
    }
}

#[test]
fn ok_regex_automata_matches_like_regex() {
    let patterns = [
        r"^Zoom Meeting$",
        r"(?i)straße",
        r"STRASSE",
        r"^σ+$",
        r"ΣΑΣ",
        r"İstanbul",
        r"\bfoo\b",
        r"\w+\.exe$",
        r"(?-i)Abc",
        r"(?m)^b$",
        r"a.c",
        r"\d{2,4}",
        r"[[:alpha:]]+",
        r"\p{Greek}+",
        r"(?s)a.b",
        r"^$",
        r"\x{1F600}",
        r"[^\x00-\x7F]",
        r"(",
        r"\w{40}",
        r"\w{80}",
    ];
    let hay = [
        "zoom meeting",
        "Zoom Meeting",
        "Straße",
        "STRASSE",
        "ΣΣς",
        "σας",
        "istanbul",
        "İSTANBUL",
        "a foo b",
        "afoo",
        "Notepad.EXE",
        "a\nb",
        "abc",
        "ABC",
        "a\u{1F600}b",
        "",
        "12345",
        "κόσμε",
        "fööbär",
    ];
    let mut errors = Vec::new();
    for p in patterns {
        for cs in [false, true] {
            for h in hay {
                if let Err(e) = compare(p, cs, h) {
                    errors.push(e);
                }
            }
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

/// The configured rules keep the old size limit: the largest repetition that compiles is the same.
#[test]
fn ok_configured_regex_size_limit_unchanged() {
    for cs in [false, true] {
        let largest =
            |compiles: &dyn Fn(&str) -> bool| (1..400).take_while(|n| compiles(&format!(r"\w{{{n}}}"))).last();
        let new = largest(&|re| RuleSet::compile(&[title_regex(re, cs)]).is_ok());
        let old = largest(&|re| old_regex(re, cs).is_some());
        println!("largest \\w{{n}} that compiles (case sensitive {cs}): new {new:?}, old {old:?}");
        assert_eq!(new, old);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 3000, ..ProptestConfig::default() })]

    /// Random small patterns and titles: the configured rules compile and match exactly as with
    /// the `regex` crate.
    #[test]
    fn ok_random_patterns_match_like_regex(
        re in r"[aAbß\u{3a3}\u{3c3}\u{130}i.^$*+?|()\[\]\\wbds{},-]{0,10}",
        hay in r"[aAbBß\u{3a3}\u{3c3}\u{3c2}\u{130}iI \n1.-]{0,12}",
        cs in any::<bool>(),
    ) {
        prop_assert_eq!(compare(&re, cs, &hay), Ok(()));
    }
}

//! Tests of the review of phase 8, attempt 2 (`docs/reviews/phase-8-attempt-2.md`): the budget of
//! the community rules, the compiled layer handed to the manager, "your rules win" (rules that
//! imply management), the re-evaluation of managed windows and the switch of rule regexes to
//! `regex-automata`.
//!
//! The file is a child module of the manager tests (it uses their simulated desktop). Run it
//! temporarily, then restore both product files:
//!
//! ```text
//! echo '#[path = "<absolute path>/review-tests/phase-8-attempt-2.rs"] mod review_p8a2;' \
//!     >> crates/daemon/src/manager/tests.rs
//! # [dev-dependencies] of crates/daemon/Cargo.toml: regex.workspace = true (for the comparison)
//! git clone --depth 1 https://github.com/LGUG2Z/komorebi-application-specific-configuration <dir>
//! REVIEW_ASC=<dir>/applications.json cargo test -p tessera-daemon --lib review_p8a2 -- --nocapture --test-threads 1
//! git checkout crates/daemon/src/manager/tests.rs crates/daemon/Cargo.toml
//! ```
//!
//! `ok_*` tests pass. `bug_*` tests describe the behaviour the review expects and fail while the
//! finding they name is open. `measure_*` tests print numbers (the report quotes release builds).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, clippy::cast_precision_loss)]

use std::time::Instant;

use proptest::prelude::*;
use tessera_config::community::{self, BUDGET};
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, RuleSet, WorkspaceRef};

use super::*;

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

/// Handles the updater's messages until none arrived for `quiet`.
fn drain(m: &mut Manager<Desktop>, rx: &crossbeam_channel::Receiver<Msg>, quiet: Duration) {
    while let Ok(msg) = rx.recv_timeout(quiet) {
        m.handle(msg);
        m.flush();
    }
}

// ---------------------------------------------------------------------------------------------
// "Your rules win": what a rule that implies management lifts.

/// A community entry that ignores only the dialogs of an application (komorebi's file does this
/// for the JetBrains IDEs with `SunAwtDialog`, Photoshop's `PSDialogBox`, Ableton's plug-in
/// windows, picture-in-picture windows and more: 105 of its `ignore` rules do not name a whole
/// executable).
const DIALOGS: &str = r#"{
    "IntelliJ IDEA": {
        "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
        "manage": [{"kind": "Exe", "id": "idea64.exe", "matching_strategy": "Equals"}]
    }
}"#;

/// The most common user rule (an application on its workspace) lifts the community's `ignore`
/// of that application's *dialogs* too: they are tiled on the workspace. The status does not
/// list this (the example window of the community rule has no executable).
/// Expected: a placement rule lifts an `ignore` that concerns the whole application (as with
/// `Zoom.exe`), not one the community narrowed to some of its windows; or it is at least listed.
#[test]
fn bug_placement_rule_lifts_a_narrow_community_ignore() {
    let c = community::compile(DIALOGS, &[]).unwrap();
    let user = [placed("idea64.exe", "code")];
    let rs = RuleSet::with_base(Arc::clone(&c.layer), &user).unwrap();
    let dialog = win("idea64.exe", "SunAwtDialog", "Settings");
    let lifted = rs.evaluate(&dialog).action.is_none();
    let listed = c.overridden_by(&RuleSet::compile(&user).unwrap());
    println!("dialog lifted: {lifted}; listed as overridden: {listed:?}");
    // In the daemon: the dialog (an unowned, resizable window with a caption, i.e. one the
    // heuristics accept) is tiled.
    let env = Env::new("review-p8a2-dialogs");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"idea64.exe\"\nworkspace = \"code\"\n"));
    write_community_cache(&env, DIALOGS);
    let mut d = Desktop::with_monitors(1);
    let main = d.add(1, "idea64.exe");
    let dlg = d.add(2, "idea64.exe");
    d.windows.get_mut(&dlg).unwrap().info.class = "SunAwtDialog".into();
    let (mut m, _rx) = community_manager(&env, d);
    m.start();
    assert_eq!(m.wm().community_rules().len(), 2);
    assert!(m.wm().is_managed(main));
    let tiled = matches!(m.wm().locate(dlg), Some(tessera_core::wm::Location::Tiled { .. }));
    println!("dialog tiled by the daemon: {tiled}");
    assert!(!lifted || !listed.is_empty(), "a narrow community ignore is lifted silently");
    assert!(!m.wm().is_managed(dlg), "the community ignores the IDE's dialogs; a placement rule tiles them");
}

/// The same with the real file: how many community `ignore` rules that concern only some windows
/// of an application are lifted by `exe = "<its executable>", workspace = "x"`, and how many of
/// them the status lists.
#[test]
fn measure_narrow_ignores_of_the_real_file() {
    let Some(text) = real_file() else { return };
    let c = community::compile(&text, &[]).unwrap();
    let rules = &c.converted.rules;
    let exe_of = |r: &Rule| match &r.exe {
        Some(Matcher::Equals(e)) => Some(e.clone()),
        _ => None,
    };
    let (mut narrow, mut lifted, mut listed) = (0, 0, 0);
    for (i, r) in rules.iter().enumerate() {
        if r.action != Some(RuleAction::Ignore) || (r.class.is_none() && r.title.is_none()) {
            continue;
        }
        // An executable of the same application (from this rule or a sibling rule).
        let exe = exe_of(r).or_else(|| rules.iter().filter(|o| o.name == r.name).find_map(exe_of));
        let Some(exe) = exe else { continue };
        let Some(mut w) = community::example_window(r) else { continue };
        if !c.layer.matches(i, &w) {
            continue;
        }
        w.exe.clone_from(&exe);
        if !c.layer.matches(i, &w) {
            continue;
        }
        narrow += 1;
        let user = [placed(&exe, "x")];
        let rs = RuleSet::with_base(Arc::clone(&c.layer), &user).unwrap();
        if rs.evaluate(&w).action.is_none() {
            lifted += 1;
            let o = c.overridden_by(&RuleSet::compile(&user).unwrap());
            if o.iter().any(|o| Some(&o.entry) == r.name.as_ref() && o.conditions == community::describe(r)) {
                listed += 1;
            }
        }
    }
    println!("narrow ignores with an executable of the application: {narrow}; lifted: {lifted}; listed: {listed}");
}

/// `overridden` is computed with an example window that only has the community rule's values.
/// A user rule with one more condition (a title) does not match it, although it lifts the
/// `ignore` for the windows it is written for. Expected: the status lists it.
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
// The layer handed to the manager.

/// `enabled = false` removes the layer at once, but the windows the community ignored stay
/// unmanaged (no rescan: `clear_community_rules` does not offer them again, and the empty layer
/// the updater sends afterwards is "unchanged"). `exclude` does offer them again.
/// Expected: as documented ("a visible window they no longer ignore ... is managed").
#[test]
fn bug_disabling_leaves_ignored_windows_unmanaged() {
    let env = Env::new("review-p8a2-disable");
    env.write_config(BASE_CONFIG);
    write_community_cache(&env, COMMUNITY);
    let mut d = Desktop::with_monitors(1);
    let ghost = d.add(1, "ghost.exe");
    let (mut m, rx) = community_manager(&env, d);
    m.start();
    assert!(!m.wm().is_managed(ghost), "community ignore");
    env.write_config(&format!("{BASE_CONFIG}[community_rules]\nenabled = false\n"));
    m.handle(Msg::ConfigChanged);
    drain(&mut m, &rx, Duration::from_millis(1500));
    assert!(m.wm().community_rules().is_empty());
    assert!(!community_status(&mut m).preparing);
    assert!(m.wm().is_managed(ghost), "the community rules are off, the visible window stays unmanaged");
}

/// A version the updater sent before it saw `enabled = false` (a download that finished while the
/// configuration was reloaded) is applied after the manager removed the rules: its generation is
/// newer than the one `clear_community_rules` keeps. The updater's next (empty) version removes
/// it again; meanwhile the windows it ignores are released and re-offered.
/// Expected: a disabled configuration does not apply a layer.
#[test]
fn bug_a_layer_in_flight_applies_after_disabling() {
    let env = Env::new("review-p8a2-inflight");
    env.write_config(BASE_CONFIG);
    write_community_cache(&env, COMMUNITY);
    let mut d = Desktop::with_monitors(1);
    let calc = d.add(1, "calc.exe");
    let (mut m, _rx) = community_manager(&env, d);
    m.start();
    let layer = Arc::clone(m.wm().community_rules());
    let generation = m.community_rules.generation;
    assert!(matches!(m.wm().locate(calc), Some(tessera_core::wm::Location::Floating { .. })));
    env.write_config(&format!("{BASE_CONFIG}[community_rules]\nenabled = false\n"));
    m.handle(Msg::ConfigChanged);
    assert!(m.wm().community_rules().is_empty());
    // The message that was on its way.
    let in_flight =
        crate::community::Prepared { generation: generation + 1, layer, source: "download", ..Default::default() };
    m.handle(Msg::CommunityRules(Arc::new(in_flight)));
    assert!(m.wm().community_rules().is_empty(), "a disabled configuration applies a layer that was in flight");
}

/// The layer is shared, not compiled again: a reload and runtime rules keep the same `Arc`.
#[test]
fn ok_reload_and_runtime_rules_reuse_the_layer() {
    let env = Env::new("review-p8a2-reuse");
    env.write_config(BASE_CONFIG);
    write_community_cache(&env, COMMUNITY);
    let mut d = Desktop::with_monitors(1);
    let _ = d.add(1, "other.exe");
    let (mut m, rx) = community_manager(&env, d);
    m.start();
    let layer = Arc::clone(m.wm().community_rules());
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"mine.exe\"\nworkspace = \"x\"\n"));
    m.handle(Msg::ConfigChanged);
    drain(&mut m, &rx, Duration::from_millis(800));
    assert!(Arc::ptr_eq(m.wm().community_rules(), &layer), "same compiled layer after a reload");
    let status = community_status(&mut m);
    assert_eq!(status.overridden.len(), 1, "{:?}", status.overridden);
    assert_eq!(status.overridden[0].instead, "manage");
}

// ---------------------------------------------------------------------------------------------
// The real file and the budget.

#[test]
fn measure_real_file() {
    let Some(text) = real_file() else { return };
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

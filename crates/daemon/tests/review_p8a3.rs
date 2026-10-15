//! Tests of the review of phase 8, attempt 3 (`docs/reviews/phase-8-attempt-3.md`), adopted from
//! `review-tests/phase-8-attempt-3.rs` (they only use the public interfaces of `tessera-config`
//! and `tessera-core`):
//!
//! ```text
//! cargo test -p tessera-daemon --test review_p8a3 -- --nocapture --test-threads 1
//! REVIEW_ASC=<applications.json> cargo test -p tessera-daemon --release --test review_p8a3 \
//!     -- --nocapture --test-threads 1
//! ```
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed commit
//! (`682d9c1`, merged in `c3edfdf`) and pass since the fixes (P8v3-N2, N4, N5); `probe_*` and
//! `measure_*` tests print numbers (the real file is named by `REVIEW_ASC`; not downloaded here).
//!
//! Changes against the reviewer's version:
//! * `ok_tile_by_exe_keeps_the_dialogs_ignored` also checks that the status names the IDE's
//!   class `ignore` as still in force for the rule (P8v3-N1).
//! * `probe_broad_rules_on_the_real_file` checks that the broad rules lift nothing (P8v3-N3).
//! * `measure_overridden_cost` uses `overrides` and also measures larger sets of rules
//!   (P8v3-N6); `measure_evaluation_cost` is new (the cost of evaluating a window).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::Instant;

use tessera_config::community::{self, Compiled};
use tessera_core::WindowInfo;
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, RuleSet, WorkspaceRef};

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo { exe: exe.into(), class: class.into(), title: title.into(), ..WindowInfo::default() }
}

fn eq(v: &str) -> Option<Matcher> {
    Some(Matcher::Equals(v.into()))
}

fn pat(f: impl FnOnce(&mut Pattern)) -> Option<Matcher> {
    let mut p = Pattern::default();
    f(&mut p);
    Some(Matcher::Pattern(p))
}

fn ws(name: &str) -> Option<WorkspaceRef> {
    Some(WorkspaceRef::Name(name.into()))
}

fn real_file() -> Option<String> {
    let path = std::env::var("REVIEW_ASC").ok()?;
    Some(std::fs::read_to_string(path).unwrap())
}

/// Community entries in the shape of komorebi's file (taken from it, shortened).
const SAMPLE: &str = r#"{
    "IntelliJ IDEA": {
        "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
        "manage": [{"kind": "Exe", "id": "idea64.exe", "matching_strategy": "Equals"}]
    },
    "Mozilla Firefox": {
        "ignore": [
            {"kind": "Class", "id": "MozillaDialogClass", "matching_strategy": "Equals"},
            [{"kind": "Title", "id": "Picture-in-Picture", "matching_strategy": "Equals"},
             {"kind": "Exe", "id": "firefox.exe", "matching_strategy": "Equals"}]
        ]
    },
    "Unity": {
        "ignore": [{"kind": "Class", "id": "UnityWndClass", "matching_strategy": "Equals"}]
    },
    "Photoshop": {
        "ignore": [[{"kind": "Exe", "id": "Photoshop.exe", "matching_strategy": "Equals"},
                    {"kind": "Class", "id": "PSDialogBox", "matching_strategy": "StartsWith"}]]
    },
    "Zoom": {
        "ignore": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]
    }
}"#;

fn sample() -> Compiled {
    community::compile(SAMPLE, &[]).unwrap()
}

fn outcome(c: &Compiled, user: &[Rule], w: &WindowInfo) -> Option<RuleAction> {
    RuleSet::with_base(Arc::clone(&c.layer), user).unwrap().evaluate(w).action
}

// ---------------------------------------------------------------------------------------------
// The behaviour change and the edge cases of `Rule::covers`.

/// The claimed behaviour change: `exe = "idea64.exe", action = "tile"` (and `"manage"`, the
/// runtime `manage-rule exe idea64.exe`) no longer tiles the IDE's `SunAwtDialog` windows; the
/// main window follows the rule. A rule with the class (also a negated one) lifts the `ignore`.
#[test]
fn ok_tile_by_exe_keeps_the_dialogs_ignored() {
    let c = sample();
    let dialog = win("idea64.exe", "SunAwtDialog", "Settings");
    let main = win("idea64.exe", "SunAwtFrame", "project – Main.kt");
    for action in [RuleAction::Tile, RuleAction::Manage, RuleAction::Float] {
        let user = [Rule { exe: eq("idea64.exe"), action: Some(action), ..Rule::default() }];
        assert_eq!(outcome(&c, &user, &dialog), Some(RuleAction::Ignore), "{action:?}");
        assert_eq!(outcome(&c, &user, &main), Some(action), "{action:?}");
        // Added in the adoption (P8v3-N1): the status says so, and what the rule lacks.
        let uncovered = c.overrides(&RuleSet::compile(&user).unwrap()).uncovered;
        let listed: Vec<(&str, &str, &[String])> =
            uncovered.iter().map(|u| (u.entry.as_str(), u.conditions.as_str(), u.missing.as_slice())).collect();
        assert_eq!(listed, [("IntelliJ IDEA", "class = \"SunAwtDialog\"", &["class".to_owned()][..])]);
    }
    // Every window of the IDE except the main window floats: the negated class covers.
    let user = [Rule {
        exe: eq("idea64.exe"),
        class: pat(|p| (p.equals, p.negate) = (Some("SunAwtFrame".into()), true)),
        action: Some(RuleAction::Float),
        ..Rule::default()
    }];
    assert_eq!(outcome(&c, &user, &dialog), Some(RuleAction::Float));
    // A class-only community `ignore` (Unity's main window class, for games) also keeps an
    // application ignored that you tile by its executable.
    let game = win("MyUnityTool.exe", "UnityWndClass", "My Unity Tool");
    let user = [Rule { exe: eq("MyUnityTool.exe"), action: Some(RuleAction::Tile), ..Rule::default() }];
    assert_eq!(outcome(&c, &user, &game), Some(RuleAction::Ignore));
    // ... and nothing tells you why: `overridden` lists nothing for it.
    let o = c.overridden_by(&RuleSet::compile(&user).unwrap());
    assert!(o.is_empty(), "{o:?}");
}

/// Coverage is per rule: two rules of yours that together cover an `ignore` (one with the
/// executable, one with the class) do not lift it. A path covers an executable.
#[test]
fn ok_coverage_is_per_rule_and_path_covers_exe() {
    let c = sample();
    let dialog = win("Photoshop.exe", "PSDialogBoxSave", "Save As");
    let split = [
        Rule { exe: eq("photoshop.exe"), workspace: ws("art"), ..Rule::default() },
        Rule {
            class: pat(|p| p.starts_with = Some("PSDialogBox".into())),
            action: Some(RuleAction::Float),
            ..Rule::default()
        },
    ];
    assert_eq!(outcome(&c, &split, &dialog), Some(RuleAction::Ignore));
    let joined = [Rule {
        exe: eq("photoshop.exe"),
        class: pat(|p| p.starts_with = Some("PSDialogBox".into())),
        action: Some(RuleAction::Float),
        ..Rule::default()
    }];
    assert_eq!(outcome(&c, &joined, &dialog), Some(RuleAction::Float));
    let mut zoom = win("Zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom");
    zoom.path = r"C:\Users\me\AppData\Roaming\Zoom\bin\Zoom.exe".into();
    let by_path =
        [Rule { path: pat(|p| p.ends_with = Some(r"\zoom.exe".into())), workspace: ws("chat"), ..Rule::default() }];
    assert_eq!(outcome(&c, &by_path, &zoom), None, "lifted by a path");
}

/// Several community `ignore`s match one window (Firefox's picture-in-picture window has the
/// class `MozillaDialogClass` as well): a rule with exe and title covers only one of them, so the
/// window stays ignored, as documented.
#[test]
fn ok_several_matching_ignores_must_all_be_covered() {
    let c = sample();
    let pip = win("firefox.exe", "MozillaDialogClass", "Picture-in-Picture");
    let titled = [Rule {
        exe: eq("firefox.exe"),
        title: eq("Picture-in-Picture"),
        action: Some(RuleAction::Float),
        sticky: Some(true),
        ..Rule::default()
    }];
    assert_eq!(outcome(&c, &titled, &pip), Some(RuleAction::Ignore));
    let full = [Rule { class: eq("MozillaDialogClass"), ..titled[0].clone() }];
    assert_eq!(outcome(&c, &full, &pip), Some(RuleAction::Float));
}

/// `overridden` evaluates each community rule alone: for the window above it lists Firefox's
/// picture-in-picture `ignore` as overridden by the rule with exe and title, although the window
/// manager keeps that window ignored (the class `ignore` matches it too).
#[test]
fn bug_overridden_lists_an_ignore_another_community_ignore_keeps() {
    let c = sample();
    let pip = win("firefox.exe", "MozillaDialogClass", "Picture-in-Picture");
    let user = [Rule {
        exe: eq("firefox.exe"),
        title: eq("Picture-in-Picture"),
        action: Some(RuleAction::Float),
        ..Rule::default()
    }];
    assert_eq!(outcome(&c, &user, &pip), Some(RuleAction::Ignore));
    let o = c.overridden_by(&RuleSet::compile(&user).unwrap());
    let listed: Vec<_> = o.iter().filter(|o| o.entry == "Mozilla Firefox").collect();
    assert!(listed.is_empty(), "listed as overridden, but the window stays ignored: {listed:?}");
}

/// A rule of yours whose extra condition is a regular expression lifts the `ignore` for the
/// windows it describes, but `overridden` does not list it (the example window has no title).
/// The documentation only mentions community rules described by regular expressions.
#[test]
fn bug_overridden_misses_a_user_rule_with_a_title_regex() {
    let c = sample();
    let user = [Rule {
        exe: eq("zoom.exe"),
        title: pat(|p| p.regex = Some(r"^Zoom Meeting( \d+)?$".into())),
        workspace: ws("chat"),
        ..Rule::default()
    }];
    assert_eq!(outcome(&c, &user, &win("Zoom.exe", "ZPContentViewWndClass", "Zoom Meeting")), None, "lifted");
    let o = c.overridden_by(&RuleSet::compile(&user).unwrap());
    assert!(o.iter().any(|o| o.entry == "Zoom"), "the rule that lifts Zoom's ignore is not listed: {o:?}");
}

// ---------------------------------------------------------------------------------------------
// Broad rules on the real file.

/// The community `ignore`s of the real file that a broad style rule of yours lifts: any condition
/// counts as coverage, a negated one or a catch-all regex too, so a rule such as "no title bars
/// except for one program" (`exe != "x.exe"`, `titlebar = false`) lifts every `ignore` of a whole
/// application, and a catch-all title rule the title-only `ignore`s.
#[test]
fn probe_broad_rules_on_the_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let broad = [
        (
            "exe != \"x.exe\", titlebar = false",
            Rule {
                exe: pat(|p| (p.equals, p.negate) = (Some("x.exe".into()), true)),
                titlebar: Some(false),
                ..Rule::default()
            },
        ),
        (
            "exe ~ \".*\", border = false",
            Rule { exe: pat(|p| p.regex = Some(".*".into())), border: Some(false), ..Rule::default() },
        ),
        (
            "path contains \"\\\\\", transparency = true",
            Rule { path: pat(|p| p.contains = Some("\\".into())), transparency: Some(true), ..Rule::default() },
        ),
        (
            "title ~ \".*\", titlebar = false",
            Rule { title: pat(|p| p.regex = Some(".*".into())), titlebar: Some(false), ..Rule::default() },
        ),
        (
            "class ~ \".*\", titlebar = false",
            Rule { class: pat(|p| p.regex = Some(".*".into())), titlebar: Some(false), ..Rule::default() },
        ),
    ];
    for (label, rule) in broad {
        let rs = RuleSet::with_base(Arc::clone(&c.layer), std::slice::from_ref(&rule)).unwrap();
        let (mut ignores, mut lifted) = (0, 0);
        let mut examples = Vec::new();
        for (i, r) in c.converted.rules.iter().enumerate() {
            if r.action != Some(RuleAction::Ignore) {
                continue;
            }
            let Some(mut w) = community::example_window(r) else { continue };
            if !w.exe.is_empty() && w.path.is_empty() {
                w.path = format!(r"C:\Program Files\App\{}", w.exe);
            }
            if !c.layer.matches(i, &w) {
                continue;
            }
            ignores += 1;
            if rs.evaluate(&w).action != Some(RuleAction::Ignore) {
                lifted += 1;
                if examples.len() < 6 {
                    examples.push(r.name.clone().unwrap_or_default());
                }
            }
        }
        println!("{label}: {lifted} of {ignores} community ignores lifted, e.g. {examples:?}");
        // Added in the adoption (P8v3-N3): none of them names an application.
        assert_eq!(lifted, 0, "{label}");
    }
}

// ---------------------------------------------------------------------------------------------
// The cost of `overridden_by`.

/// `overridden_by` on the real file with 100 placement rules (the executables of the file) and
/// with the whole file migrated as rules of yours (`app_specific_configuration_path` usually
/// names a copy of the community file, `tesserac migrate` converts it).
#[test]
fn measure_overridden_cost() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let mut exes: Vec<String> = c
        .converted
        .rules
        .iter()
        .filter_map(|r| match &r.exe {
            Some(Matcher::Equals(e)) => Some(e.clone()),
            _ => None,
        })
        .collect();
    exes.sort();
    exes.dedup();
    let placed: Vec<Rule> =
        exes.iter().take(100).map(|e| Rule { exe: eq(e), workspace: ws("x"), ..Rule::default() }).collect();
    let migrated = c.converted.rules.clone();
    let mut all = placed.clone();
    all.extend(migrated.iter().cloned());
    // Added in the adoption: how the cost grows (P8v3-N6). Every migrated rule placed (they all
    // want their windows managed then), and the migrated file two and four times.
    let migrated_placed: Vec<Rule> = migrated.iter().map(|r| Rule { workspace: ws("x"), ..r.clone() }).collect();
    let twice: Vec<Rule> = migrated.iter().chain(&migrated_placed).cloned().collect();
    let four: Vec<Rule> = twice.iter().chain(&twice).cloned().collect();
    for (label, user) in [
        ("100 placements", &placed),
        ("migrated file", &migrated),
        ("both", &all),
        ("migrated file, placed", &migrated_placed),
        ("migrated file twice", &twice),
        ("migrated file four times", &four),
    ] {
        let set = RuleSet::compile(user).unwrap();
        let t = Instant::now();
        let o = c.overrides(&set);
        let first = t.elapsed();
        let t = Instant::now();
        for _ in 0..3 {
            std::hint::black_box(c.overrides(&set));
        }
        let again = t.elapsed() / 3;
        println!(
            "{label}: {} rules of yours, {} overridden, {} uncovered, {first:?} first, {again:?} per call",
            user.len(),
            o.overridden.len(),
            o.uncovered.len()
        );
    }
}

/// What evaluating the rules costs for one window (it happens for every window event): the real
/// file alone, with 20 placements of yours, and with the whole file migrated as rules of yours;
/// for windows no rule matches, a window a placement matches and an IDE dialog the community
/// ignores below a placement.
#[test]
fn measure_evaluation_cost() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let placed: Vec<Rule> = ["idea64.exe", "Code.exe", "firefox.exe", "Spotify.exe", "Discord.exe"]
        .iter()
        .chain(["app1.exe", "app2.exe", "app3.exe", "app4.exe", "app5.exe"].iter())
        .chain(["app6.exe", "app7.exe", "app8.exe", "app9.exe", "app10.exe"].iter())
        .chain(["app11.exe", "app12.exe", "app13.exe", "app14.exe", "app15.exe"].iter())
        .map(|e| Rule { exe: eq(e), workspace: ws("x"), ..Rule::default() })
        .collect();
    let migrated = c.converted.rules.clone();
    let windows = [
        win("explorer.exe", "CabinetWClass", "Downloads"),
        win("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS", "PowerShell"),
        win("Code.exe", "Chrome_WidgetWin_1", "rules.rs - Visual Studio Code"),
        win("idea64.exe", "SunAwtDialog", "Settings"),
    ];
    for (label, user) in [("no rules of yours", &Vec::new()), ("20 placements", &placed), ("migrated file", &migrated)]
    {
        let rs = RuleSet::with_base(Arc::clone(&c.layer), user).unwrap();
        for w in &windows {
            std::hint::black_box(rs.evaluate(w));
        }
        let n = 20_000u32;
        let t = Instant::now();
        for i in 0..n {
            std::hint::black_box(rs.evaluate(std::hint::black_box(&windows[i as usize % windows.len()])));
        }
        println!("{label}: {} rules, {:?} per window evaluation", rs.len(), t.elapsed() / n);
    }
}

/// The documented way out "or add the entry to `exclude`" (docs/configuration.md, CHANGELOG):
/// on the real file, excluding "IntelliJ IDEA" (or `idea64.exe`) leaves the IDE's dialogs
/// ignored, because eight other JetBrains entries carry the same class-only `ignore`
/// (`SunAwtDialog`), which matches every Java dialog.
#[test]
fn bug_excluding_the_entry_keeps_the_jetbrains_dialogs_ignored() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let dialog = win("idea64.exe", "SunAwtDialog", "Settings");
    let placed = [Rule { exe: eq("idea64.exe"), workspace: ws("code"), ..Rule::default() }];
    for exclude in [vec!["IntelliJ IDEA".to_owned()], vec!["idea64.exe".to_owned()]] {
        let c = community::compile(&text, &exclude).unwrap();
        let carriers: Vec<_> = c
            .converted
            .rules
            .iter()
            .filter(|r| r.action == Some(RuleAction::Ignore) && r.class == eq("SunAwtDialog"))
            .filter_map(|r| r.name.clone())
            .collect();
        println!("exclude {exclude:?}: SunAwtDialog ignores left in {carriers:?}");
        assert_ne!(outcome(&c, &placed, &dialog), Some(RuleAction::Ignore), "exclude {exclude:?} does not help");
    }
}

/// The order of your rules decides whether an action of yours that does not cover the `ignore`
/// applies: before the rule that lifts it, it is dropped; after it, it applies. Within your rules
/// an earlier action otherwise stays unless a later rule sets another one (the placement sets
/// none), so the dialog is left to the heuristics (tiled) in one order and floats in the other.
#[test]
fn bug_an_earlier_action_of_yours_is_lost_when_a_later_rule_lifts_the_ignore() {
    let c = sample();
    let dialog = win("Photoshop.exe", "PSDialogBoxSave", "Save As");
    let float_dialogs = Rule {
        class: pat(|p| p.starts_with = Some("PSDialogBox".into())),
        action: Some(RuleAction::Float),
        ..Rule::default()
    };
    let place = Rule {
        exe: eq("photoshop.exe"),
        class: pat(|p| p.starts_with = Some("PSDialogBox".into())),
        workspace: ws("art"),
        ..Rule::default()
    };
    let later = outcome(&c, &[place.clone(), float_dialogs.clone()], &dialog);
    let earlier = outcome(&c, &[float_dialogs.clone(), place.clone()], &dialog);
    println!("float rule after the placement: {later:?}; before it: {earlier:?}");
    assert_eq!(later, Some(RuleAction::Float));
    // Without community rules both orders float the dialog.
    let none = RuleSet::compile(&[float_dialogs, place]).unwrap().evaluate(&dialog).action;
    assert_eq!(none, Some(RuleAction::Float));
    assert_eq!(earlier, later, "the order of your rules decides");
}

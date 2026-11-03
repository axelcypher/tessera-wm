//! Tests of the review of phase 8, attempt 4 (`docs/reviews/phase-8-attempt-4.md`), adopted from
//! `review-tests/phase-8-attempt-4.rs` (they only use the public interfaces of `tessera-config`
//! and `tessera-core`):
//!
//! ```text
//! cargo test -p tessera-daemon --test review_p8a4 -- --nocapture --test-threads 1
//! REVIEW_ASC=<applications.json> cargo test -p tessera-daemon --release --test review_p8a4 \
//!     -- --nocapture --test-threads 1
//! ```
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed commit
//! (`7d197cb`, merged in `2afe2ef`) and pass since the fixes (P8v4-N1, N3); `probe_*` and
//! `measure_*` tests print numbers (the real file is named by `REVIEW_ASC`; not downloaded here).
//!
//! Changes against the reviewer's version:
//! * `probe_broad_folders_outside_the_probe_folders` checks that no folder lifts Zoom's `ignore`
//!   (P8v4-N2).
//! * `probe_negated_catch_all_rules_on_the_real_file` checks that the broad rules lift nothing
//!   (P8v4-N1, N2).
//! * `ok_exclude_takes_the_application_out`: on the real file every entry that names an
//!   executable no other entry names and that is no shared host process exempts it when
//!   excluded; a shared host (`ApplicationFrameHost.exe`, named by two entries) is no longer
//!   exempted by excluding one entry (P8v4-N3, `bug_excluding_an_app_of_a_host_process_...`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::Instant;

use tessera_config::community::{self, Compiled};
use tessera_core::WindowInfo;
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, RuleSet, WorkspaceRef};

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo { exe: exe.into(), class: class.into(), title: title.into(), ..WindowInfo::default() }
}

fn win_at(path: &str, class: &str, title: &str) -> WindowInfo {
    let exe = path.rsplit('\\').next().unwrap_or(path);
    WindowInfo { path: path.into(), ..win(exe, class, title) }
}

fn eq(v: &str) -> Option<Matcher> {
    Some(Matcher::Equals(v.into()))
}

fn pat(f: impl FnOnce(&mut Pattern)) -> Option<Matcher> {
    let mut p = Pattern::default();
    f(&mut p);
    Some(Matcher::Pattern(p))
}

fn not(v: &str) -> Option<Matcher> {
    pat(|p| (p.equals, p.negate) = (Some(v.into()), true))
}

fn ws(name: &str) -> Option<WorkspaceRef> {
    Some(WorkspaceRef::Name(name.into()))
}

fn real_file() -> Option<String> {
    let path = std::env::var("REVIEW_ASC").ok()?;
    Some(std::fs::read_to_string(path).unwrap())
}

/// Entries in the shape of komorebi's file (taken from it, shortened).
const SAMPLE: &str = r##"{
    "ApplicationFrameHost": {
        "tray_and_multi_window": [{"kind": "Exe", "id": "ApplicationFrameHost.exe", "matching_strategy": "Equals"}]
    },
    "Calculator": {"ignore": [{"kind": "Title", "id": "Calculator", "matching_strategy": "Equals"}]},
    "CLion": {
        "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
        "tray_and_multi_window": [{"kind": "Exe", "id": "clion64.exe", "matching_strategy": "Equals"}]
    },
    "IntelliJ IDEA": {
        "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
        "tray_and_multi_window": [{"kind": "Exe", "id": "idea64.exe", "matching_strategy": "Equals"}]
    },
    "MaxxAudioPro": {
        "ignore": [[{"kind": "Exe", "id": "ApplicationFrameHost.exe", "matching_strategy": "Equals"},
                    {"kind": "Title", "id": "MaxxAudioPro", "matching_strategy": "Equals"}]]
    },
    "Microsoft Active Accessibility": {"ignore": [{"kind": "Class", "id": "#32770", "matching_strategy": "Legacy"}]},
    "Photoshop": {
        "ignore": [[{"kind": "Exe", "id": "Photoshop.exe", "matching_strategy": "Equals"},
                    {"kind": "Class", "id": "PSDialogBox", "matching_strategy": "StartsWith"}]]
    },
    "Zoom": {"ignore": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]}
}"##;

fn sample(exclude: &[&str]) -> Compiled {
    let exclude: Vec<String> = exclude.iter().map(|s| (*s).to_owned()).collect();
    community::compile(SAMPLE, &exclude).unwrap()
}

fn outcome(c: &Compiled, user: &[Rule], w: &WindowInfo) -> Option<RuleAction> {
    RuleSet::with_base(Arc::clone(&c.layer), user).unwrap().evaluate(w).action
}

/// A style rule for "every program" written with the condition `cond` on the executable or path.
fn style(exe: Option<Matcher>, path: Option<Matcher>) -> Rule {
    Rule { exe, path, border: Some(false), ..Rule::default() }
}

// ---------------------------------------------------------------------------------------------
// P8v3-N3: what counts as naming the application.

/// Broad conditions on the executable or the path, also ones the project's tests do not try
/// (`regex = "."`, a drive letter, a case-insensitive `.EXE`), do not lift the `ignore` of a whole
/// application; conditions that name it in other spellings (upper case, a folder of it) do.
#[test]
fn ok_broad_exe_and_path_conditions_do_not_name_the_application() {
    let c = sample(&[]);
    let zoom = win_at(r"C:\Program Files\Zoom\bin\Zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom");
    let broad = [
        style(pat(|p| p.regex = Some(".".into())), None),
        style(pat(|p| p.contains = Some(".".into())), None),
        style(pat(|p| p.ends_with = Some(".EXE".into())), None),
        style(pat(|p| p.regex = Some(r"^[a-z0-9]+\.exe$".into())), None),
        style(not("x.exe"), None),
        style(None, pat(|p| p.regex = Some(r"^[A-Za-z]:\\".into()))),
        style(None, pat(|p| p.contains = Some(":".into()))),
        style(None, pat(|p| p.starts_with = Some(r"c:\".into()))),
        style(None, pat(|p| p.ends_with = Some(".exe".into()))),
        style(None, not(r"C:\x.exe")),
    ];
    for r in &broad {
        assert_eq!(outcome(&c, std::slice::from_ref(r), &zoom), Some(RuleAction::Ignore), "{r:?}");
    }
    let naming = [
        style(eq("ZOOM.EXE"), None),
        style(pat(|p| p.regex = Some(r"^(zoom|teams)\.exe$".into())), None),
        style(None, pat(|p| p.ends_with = Some(r"\ZOOM.EXE".into()))),
        style(None, pat(|p| p.contains = Some(r"\zoom\bin\".into()))),
    ];
    for r in &naming {
        assert_eq!(outcome(&c, std::slice::from_ref(r), &zoom), None, "{r:?}");
    }
}

/// The probe tries the usual folders `C:\Program Files` and `AppData\Local` only. A condition
/// for every program in another common place counts as naming an application and lifts the
/// `ignore` of every whole application installed there: 32-bit programs, per-user programs in
/// `AppData\Roaming` (Zoom's default place), Store apps, another drive, a network share.
#[test]
fn probe_broad_folders_outside_the_probe_folders() {
    let c = sample(&[]);
    let cases = [
        (r"C:\Program Files (x86)\", r"C:\Program Files (x86)\Zoom\bin\Zoom.exe"),
        (r"\AppData\Roaming\", r"C:\Users\me\AppData\Roaming\Zoom\bin\Zoom.exe"),
        (r"\AppData\Local\Programs\", r"C:\Users\me\AppData\Local\Programs\Zoom\Zoom.exe"),
        (r"\WindowsApps\", r"C:\Program Files\WindowsApps\Zoom_1.0_x64\Zoom.exe"),
        (r"D:\", r"D:\Apps\Zoom\Zoom.exe"),
        (r"\\", r"\\nas\apps\Zoom\Zoom.exe"),
    ];
    let mut lifted = Vec::new();
    for (folder, path) in cases {
        let rule = style(None, pat(|p| p.contains = Some(folder.into())));
        let zoom = win_at(path, "ZPPTMainFrmWndClassEx", "Zoom");
        if outcome(&c, std::slice::from_ref(&rule), &zoom) != Some(RuleAction::Ignore) {
            lifted.push(folder);
        }
    }
    println!("broad folder conditions that lift Zoom's ignore: {lifted:?}");
    assert!(lifted.is_empty(), "{lifted:?}");
}

/// The documentation says a condition on the class or title counts "except one that every window
/// satisfies (`regex = ".*"`)". A negated condition every window satisfies (`class != ""`: every
/// window has a class; `title != ""`; `class != "Shell_TrayWnd"`) counts nevertheless, so a style
/// rule for all windows lifts every community `ignore` that only looks at the class or title:
/// the dialogs of all JetBrains IDEs, all `#32770` dialogs, the calculator.
#[test]
fn bug_a_negated_catch_all_class_or_title_lifts_class_ignores() {
    let c = sample(&[]);
    let windows = [
        win("idea64.exe", "SunAwtDialog", "Settings"),
        win("notepad.exe", "#32770", "Save As"),
        win("ApplicationFrameHost.exe", "ApplicationFrameWindow", "Calculator"),
    ];
    let broad = [
        ("class != \"\"", Rule { class: not(""), border: Some(false), ..Rule::default() }),
        ("class != \"Shell_TrayWnd\"", Rule { class: not("Shell_TrayWnd"), border: Some(false), ..Rule::default() }),
        ("title != \"\"", Rule { title: not(""), titlebar: Some(false), ..Rule::default() }),
    ];
    let mut lifted = Vec::new();
    for (label, rule) in &broad {
        for w in &windows {
            if outcome(&c, std::slice::from_ref(rule), w) != Some(RuleAction::Ignore) {
                lifted.push(format!("{label} lifts the ignore of {} ({})", w.exe, w.class));
            }
        }
    }
    assert!(lifted.is_empty(), "{lifted:#?}");
}

/// The same on the real file: how many community `ignore`s a negated catch-all style rule lifts
/// (P8v3-N3 counted 54 for `class ~ ".*"` and 18 for `title ~ ".*"`).
#[test]
fn probe_negated_catch_all_rules_on_the_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let broad = [
        ("class != \"\", border = false", Rule { class: not(""), border: Some(false), ..Rule::default() }),
        (
            "class != \"Shell_TrayWnd\", border = false",
            Rule { class: not("Shell_TrayWnd"), border: Some(false), ..Rule::default() },
        ),
        ("title != \"\", titlebar = false", Rule { title: not(""), titlebar: Some(false), ..Rule::default() }),
        ("class ~ \".*\" (fixed)", Rule { class: pat(|p| p.regex = Some(".*".into())), ..Rule::default() }),
        ("path starts_with \"D:\\\" (installed on D:)", style(None, pat(|p| p.starts_with = Some(r"D:\".into())))),
    ];
    for (label, rule) in broad {
        let rule = Rule { border: Some(false), ..rule };
        let rs = RuleSet::with_base(Arc::clone(&c.layer), std::slice::from_ref(&rule)).unwrap();
        let (mut ignores, mut lifted) = (0, 0);
        let mut examples = Vec::new();
        for (i, r) in c.converted.rules.iter().enumerate() {
            if r.action != Some(RuleAction::Ignore) {
                continue;
            }
            let Some(mut w) = community::example_window(r) else { continue };
            if w.class.is_empty() {
                w.class = "SomeClass".into();
            }
            if w.title.is_empty() {
                w.title = "Some title".into();
            }
            if w.exe.is_empty() {
                w.exe = "some.exe".into();
            }
            w.path = format!(r"D:\Apps\{}", w.exe);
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
        assert_eq!(lifted, 0, "{label}: {examples:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// P8v3-N2: `exclude`.

/// `exclude` exempts every executable an excluded entry names. An entry for one app hosted by a
/// shared process (`MaxxAudioPro`: `ApplicationFrameHost.exe` and its title) thereby exempts
/// every Store app from all community rules: the calculator's `ignore` (by title) no longer
/// applies, nor the `ApplicationFrameHost` entry. The user only wanted MaxxAudioPro managed.
#[test]
fn bug_excluding_an_app_of_a_host_process_exempts_every_app_of_it() {
    let calc = win("ApplicationFrameHost.exe", "ApplicationFrameWindow", "Calculator");
    let maxx = win("ApplicationFrameHost.exe", "ApplicationFrameWindow", "MaxxAudioPro");
    assert_eq!(outcome(&sample(&[]), &[], &calc), Some(RuleAction::Ignore));
    if let Some(text) = real_file() {
        let real = community::compile(&text, &["MaxxAudioPro".to_owned()]).unwrap();
        println!(
            "real file, exclude MaxxAudioPro: exempt {:?}; calculator {:?} (without exclude {:?})",
            real.layer.exempt(),
            outcome(&real, &[], &calc),
            outcome(&community::compile(&text, &[]).unwrap(), &[], &calc)
        );
    }
    let c = sample(&["MaxxAudioPro"]);
    println!("exempt: {:?}", c.layer.exempt());
    assert_eq!(outcome(&c, &[], &maxx), None, "MaxxAudioPro is managed, as wanted");
    assert_eq!(outcome(&c, &[], &calc), Some(RuleAction::Ignore), "the calculator is still ignored by its own entry");
}

/// `exclude` of an entry or an executable works as documented for the JetBrains IDEs, also with
/// other spellings and on the real file; other IDEs keep their rules; the exempt list is empty
/// without `exclude`.
#[test]
fn ok_exclude_takes_the_application_out() {
    let dialog = win("IDEA64.EXE", "SunAwtDialog", "Settings");
    let clion = win("clion64.exe", "SunAwtDialog", "Settings");
    for exclude in [&["IntelliJ IDEA"][..], &["  intellij idea "], &["Idea64.Exe"]] {
        let c = sample(exclude);
        assert_eq!(c.layer.exempt(), ["idea64.exe"], "{exclude:?}");
        assert_eq!(outcome(&c, &[], &dialog), None, "{exclude:?}");
        assert_eq!(outcome(&c, &[], &clion), Some(RuleAction::Ignore), "{exclude:?}");
    }
    assert!(sample(&[]).layer.exempt().is_empty());
    let Some(text) = real_file() else { return };
    let c = community::compile(&text, &["IntelliJ IDEA".to_owned()]).unwrap();
    assert_eq!(outcome(&c, &[], &dialog), None);
    assert_eq!(outcome(&c, &[], &clion), Some(RuleAction::Ignore));
    // Every entry that names an executable exempts it when excluded, unless it is a shared host
    // process (named by another entry too, or a known host).
    let all = community::compile(&text, &[]).unwrap();
    let mut by_exe: std::collections::HashMap<String, std::collections::HashSet<&str>> =
        std::collections::HashMap::new();
    for e in &all.converted.entries {
        for (r, _) in &e.rules {
            for x in community::rule_executables(r) {
                by_exe.entry(x.to_lowercase()).or_default().insert(&e.name);
            }
        }
    }
    let shared = |x: &str| by_exe[x].len() > 1 || community::HOST_PROCESSES.contains(&x);
    let (mut with_exe, mut exempting, mut hosts) = (0, 0, 0);
    for e in &all.converted.entries {
        let own: Vec<String> = e
            .rules
            .iter()
            .flat_map(|(r, _)| community::rule_executables(r))
            .map(str::to_lowercase)
            .filter(|x| !shared(x))
            .collect();
        let exempt = community::compile(&text, std::slice::from_ref(&e.name)).unwrap().layer.exempt().to_vec();
        assert!(exempt.iter().all(|x| !shared(x)), "{}: {exempt:?}", e.name);
        if e.rules.iter().any(|(r, _)| !community::rule_executables(r).is_empty()) && own.is_empty() {
            hosts += 1;
        }
        if !own.is_empty() {
            with_exe += 1;
            if !exempt.is_empty() {
                exempting += 1;
            }
        }
    }
    println!(
        "entries naming an executable of their own: {with_exe}, exempting it when excluded: {exempting}; \
         entries naming only a shared host: {hosts}"
    );
    assert_eq!(with_exe, exempting);
}

// ---------------------------------------------------------------------------------------------
// P8v3-N1: `uncovered`.

/// The status lists an uncovered `ignore` also for rules that name the application by path or
/// by a regular expression, or in upper case; not for a rule whose windows the `ignore` does not
/// describe (only the main window), and not for a rule that covers it (listed as overridden).
#[test]
fn ok_uncovered_for_other_spellings_of_the_application() {
    let c = sample(&[]);
    let user = |r: Rule| c.overrides(&RuleSet::compile(&[r]).unwrap());
    let listed = |r: Rule| -> Vec<(String, Vec<String>)> {
        user(r).uncovered.iter().map(|u| (u.entry.clone(), u.missing.clone())).collect()
    };
    let idea = vec![("IntelliJ IDEA".to_owned(), vec!["class".to_owned()])];
    let tile = |exe, path| Rule { exe, path, action: Some(RuleAction::Tile), ..Rule::default() };
    assert_eq!(listed(tile(eq("IDEA64.EXE"), None)), idea);
    assert_eq!(listed(tile(pat(|p| p.regex = Some(r"^idea64\.exe$".into())), None)), idea);
    assert_eq!(listed(tile(None, pat(|p| p.ends_with = Some(r"\idea64.exe".into())))), idea);
    // Only the main window: the dialogs' `ignore` does not describe its windows.
    let main = Rule { class: eq("SunAwtFrame"), ..tile(eq("idea64.exe"), None) };
    assert!(listed(main).is_empty());
    // Every window but the main window floats: covered, listed as overridden.
    let float = Rule { class: not("SunAwtFrame"), action: Some(RuleAction::Float), ..tile(eq("idea64.exe"), None) };
    let o = user(float);
    assert!(o.uncovered.is_empty(), "{o:?}");
    assert!(o.overridden.iter().any(|o| o.entry == "IntelliJ IDEA"), "{o:?}");
    // The status agrees with the window manager's decision.
    let rs = RuleSet::with_base(Arc::clone(&c.layer), &[tile(eq("idea64.exe"), None)]).unwrap();
    let d = rs.decide(&rs.evaluate(&win("idea64.exe", "SunAwtDialog", "S")).matched);
    assert_eq!(d.action, Some(RuleAction::Ignore));
    assert!(!d.kept.is_empty());
}

// ---------------------------------------------------------------------------------------------
// P8v3-N4: `decide`.

/// Order independence on more shapes than the project's test: for every order of the rules of
/// yours, the action is that of your rules without community rules when one of them covers
/// every matching `ignore`, else `ignore`; an `ignore` of yours always wins.
#[test]
fn ok_lifting_is_independent_of_the_order() {
    let c = sample(&[]);
    let dialog = win("Photoshop.exe", "PSDialogBoxSave", "Save As");
    let cover = Rule {
        exe: eq("photoshop.exe"),
        class: pat(|p| p.starts_with = Some("PSDialog".into())),
        workspace: ws("art"),
        ..Rule::default()
    };
    let float =
        Rule { class: pat(|p| p.contains = Some("Dialog".into())), action: Some(RuleAction::Float), ..Rule::default() };
    let tile = Rule { exe: eq("photoshop.exe"), action: Some(RuleAction::Tile), ..Rule::default() };
    let sticky = Rule { title: eq("Save As"), sticky: Some(true), ..Rule::default() };
    let ignore = Rule { title: eq("Save As"), action: Some(RuleAction::Ignore), ..Rule::default() };
    let rules = [cover, float, tile, sticky, ignore];
    // All subsets in all orders (up to 4 rules).
    let mut checked = 0;
    for mask in 1u32..(1 << rules.len()) {
        let chosen: Vec<&Rule> = (0..rules.len()).filter(|i| mask & (1 << i) != 0).map(|i| &rules[i]).collect();
        if chosen.len() > 4 {
            continue;
        }
        let mut perm: Vec<usize> = (0..chosen.len()).collect();
        loop {
            let user: Vec<Rule> = perm.iter().map(|&i| chosen[i].clone()).collect();
            let without = RuleSet::compile(&user).unwrap().evaluate(&dialog).action;
            let covered = mask & 1 != 0;
            let expected =
                if without == Some(RuleAction::Ignore) || !covered { Some(RuleAction::Ignore) } else { without };
            assert_eq!(outcome(&c, &user, &dialog), expected, "{perm:?} of mask {mask:b}");
            checked += 1;
            if !next_permutation(&mut perm) {
                break;
            }
        }
    }
    println!("{checked} orders checked");
}

fn next_permutation(p: &mut [usize]) -> bool {
    let Some(i) = (1..p.len()).rev().find(|&i| p[i - 1] < p[i]) else { return false };
    let j = (i..p.len()).rev().find(|&j| p[j] > p[i - 1]).unwrap();
    p.swap(i - 1, j);
    p[i..].reverse();
    true
}

// ---------------------------------------------------------------------------------------------
// Costs.

/// `decide` with details (the window manager calls it for every window a community `ignore`
/// keeps ignored, on every evaluation) and `overrides` on the real file at start.
#[test]
fn measure_decide_and_start() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let t = Instant::now();
    let c = community::compile(&text, &[]).unwrap();
    println!("compile the real file: {:?}", t.elapsed());
    let placed = [Rule { exe: eq("idea64.exe"), action: Some(RuleAction::Tile), ..Rule::default() }];
    let rs = RuleSet::with_base(Arc::clone(&c.layer), &placed).unwrap();
    let dialog = win("idea64.exe", "SunAwtDialog", "Settings");
    let matched = rs.evaluate(&dialog).matched;
    let n = 100_000u32;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(rs.decide(std::hint::black_box(&matched)));
    }
    println!("decide with details ({} matched): {:?}", matched.len(), t.elapsed() / n);
    let migrated = c.converted.rules.clone();
    for (label, user) in [("20 rules", migrated[..20].to_vec()), ("migrated file", migrated.clone())] {
        let t = Instant::now();
        let set = RuleSet::compile(&user).unwrap();
        let compiled = t.elapsed();
        let t = Instant::now();
        let o = c.overrides(&set);
        println!(
            "{label}: compile {compiled:?}, overrides {:?} ({} overridden, {} uncovered)",
            t.elapsed(),
            o.overridden.len(),
            o.uncovered.len()
        );
    }
}

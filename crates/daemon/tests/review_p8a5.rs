//! Tests of the review of phase 8, attempt 5 (`docs/reviews/phase-8-attempt-5.md`), adopted from
//! `review-tests/phase-8-attempt-5.rs` (they only use the public interfaces of `tessera-config`
//! and `tessera-core`):
//!
//! ```text
//! cargo test -p tessera-daemon --test review_p8a5 -- --nocapture --test-threads 1
//! REVIEW_ASC=<applications.json> cargo test -p tessera-daemon --release --test review_p8a5 \
//!     -- --nocapture --test-threads 1 --include-ignored
//! ```
//!
//! `ok_*` tests check behaviour the review relies on; `probe_*` and `measure_*` tests print
//! numbers (the real file is named by `REVIEW_ASC`; not downloaded here).
//!
//! Changes against the reviewer's version:
//! * `bug_a_copy_of_an_ignore_with_a_negated_title_and_a_class_does_not_lift_it` failed on the
//!   reviewed commit (`ee82d69`) and is now
//!   `a_copy_of_an_ignore_with_a_negated_title_and_a_class_lifts_it` (P8v5-N1: a negated
//!   condition counts next to a narrowed class or title).
//! * `probe_copies_of_the_community_ignores_on_the_real_file` checks that a copy of every
//!   community `ignore` lifts it (P8v5-N1; before, Ableton Live stayed ignored).
//! * `probe_a_folder_of_the_users_profile_counts_as_an_application` is now
//!   `a_folder_of_a_users_profile_does_not_name_an_application` and checks that no folder of a
//!   profile lifts Zoom's `ignore`, for any user name, while a folder of Zoom does (P8v5-N2).
//! * `measure_compile_and_overridden` only prints timings; it is ignored by default (slow in a
//!   debug build).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::{Duration, Instant};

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

fn ws(name: &str) -> Option<WorkspaceRef> {
    Some(WorkspaceRef::Name(name.into()))
}

fn real_file() -> Option<String> {
    let path = std::env::var("REVIEW_ASC").ok()?;
    Some(std::fs::read_to_string(path).unwrap())
}

fn outcome(c: &Compiled, user: &[Rule], w: &WindowInfo) -> Option<RuleAction> {
    RuleSet::with_base(Arc::clone(&c.layer), user).unwrap().evaluate(w).action
}

/// Entries of the real file (shortened): Ableton's `ignore` looks at the class and a negated
/// title, without the executable; Zoom is ignored as a whole application.
const SAMPLE: &str = r##"{
    "Ableton Live": {
        "ignore": [[{"kind": "Class", "id": "Ableton Live Window Class", "matching_strategy": "Equals"},
                    {"kind": "Title", "id": "Ableton", "matching_strategy": "DoesNotContain"}]]
    },
    "Zoom": {"ignore": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]}
}"##;

fn sample() -> Compiled {
    community::compile(SAMPLE, &[]).unwrap()
}

// ---------------------------------------------------------------------------------------------
// P8v4-N1 as fixed: a negated class or title counts only next to a named exe or path.

/// The fix holds for the reviewer's broad rules and for rules that combine two negations.
#[test]
fn ok_negated_catch_alls_stay_broad_also_combined() {
    let c = sample();
    let dialog = win("Ableton Live 12 Suite.exe", "Ableton Live Window Class", "Preferences");
    let broad = [
        Rule { class: pat(|p| (p.equals, p.negate) = (Some(String::new()), true)), ..Rule::default() },
        Rule {
            class: pat(|p| (p.equals, p.negate) = (Some("Shell_TrayWnd".into()), true)),
            title: pat(|p| (p.equals, p.negate) = (Some(String::new()), true)),
            ..Rule::default()
        },
        Rule {
            exe: pat(|p| (p.equals, p.negate) = (Some("x.exe".into()), true)),
            title: pat(|p| (p.contains, p.negate) = (Some("Ableton".into()), true)),
            ..Rule::default()
        },
    ];
    for r in broad {
        let r = Rule { border: Some(false), ..r };
        assert_eq!(outcome(&c, std::slice::from_ref(&r), &dialog), Some(RuleAction::Ignore), "{r:?}");
    }
}

/// A rule of yours with exactly the conditions of a community `ignore` (Ableton Live: its window
/// class and a title that does not contain "Ableton") and another action lifts it (P8v5-N1: the
/// negated title counted only next to a condition on the executable or path, although the class
/// condition already names the application). With the executable as well it lifts it too.
#[test]
fn a_copy_of_an_ignore_with_a_negated_title_and_a_class_lifts_it() {
    let c = sample();
    let dialog = win("Ableton Live 12 Suite.exe", "Ableton Live Window Class", "Preferences");
    assert_eq!(outcome(&c, &[], &dialog), Some(RuleAction::Ignore));
    let with_exe = Rule {
        exe: eq("Ableton Live 12 Suite.exe"),
        class: eq("Ableton Live Window Class"),
        title: pat(|p| (p.contains, p.negate) = (Some("Ableton".into()), true)),
        action: Some(RuleAction::Float),
        ..Rule::default()
    };
    assert_eq!(outcome(&c, std::slice::from_ref(&with_exe), &dialog), Some(RuleAction::Float), "with the exe");
    let copy = Rule { exe: None, ..with_exe };
    assert_eq!(
        outcome(&c, std::slice::from_ref(&copy), &dialog),
        Some(RuleAction::Float),
        "a rule with the same conditions as the community ignore does not lift it"
    );
}

/// On the real file: a rule of yours that copies the conditions of one community `ignore` and
/// floats instead, for each `ignore`. How many stay ignored, and which.
#[test]
fn probe_copies_of_the_community_ignores_on_the_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let (mut ignores, mut kept) = (0, Vec::new());
    for (i, r) in c.converted.rules.iter().enumerate() {
        if r.action != Some(RuleAction::Ignore) {
            continue;
        }
        let Some(mut w) = community::example_window(r) else { continue };
        if w.exe.is_empty() {
            w.exe = "some.exe".into();
        }
        w.path = format!(r"C:\Program Files\App\{}", w.exe);
        if !c.layer.matches(i, &w) {
            continue;
        }
        ignores += 1;
        let copy = Rule { name: None, action: Some(RuleAction::Float), ..r.clone() };
        if outcome(&c, std::slice::from_ref(&copy), &w) == Some(RuleAction::Ignore) {
            kept.push(format!("{} ({}, {}, {:?})", r.name.clone().unwrap_or_default(), w.exe, w.class, w.title));
        }
    }
    println!("{} of {ignores} community ignores stay in force under a copy of their conditions:", kept.len());
    for k in &kept {
        println!("  {k}");
    }
    assert!(kept.is_empty(), "a copy of their conditions does not lift these ignores: {kept:?}");
}

// ---------------------------------------------------------------------------------------------
// P8v4-N2 as fixed: the probe tries every usual place.

/// Folders the probe now knows, in other spellings (lower case, without the trailing backslash,
/// as a regular expression), do not lift Zoom's `ignore`; folders of Zoom do.
#[test]
fn ok_usual_places_in_other_spellings_do_not_name_an_application() {
    let c = sample();
    let cases = [
        (pat(|p| p.starts_with = Some(r"c:\program files (x86)".into())), r"C:\Program Files (x86)\Zoom\bin\Zoom.exe"),
        (pat(|p| p.contains = Some(r"\appdata\roaming".into())), r"C:\Users\me\AppData\Roaming\Zoom\bin\Zoom.exe"),
        (
            pat(|p| p.regex = Some(r"(?i)\\AppData\\(Local|Roaming)\\".into())),
            r"C:\Users\me\AppData\Local\Zoom\Zoom.exe",
        ),
        (pat(|p| p.regex = Some(r"^[A-Z]:\\(?:Apps|Program Files)?".into())), r"E:\Apps\Zoom\Zoom.exe"),
        (pat(|p| p.contains = Some(r"\Program Files".into())), r"C:\Program Files\WindowsApps\Zoom_1.0_x64\Zoom.exe"),
    ];
    for (path, at) in cases {
        let rule = Rule { path, border: Some(false), ..Rule::default() };
        let zoom = win_at(at, "ZPPTMainFrmWndClassEx", "Zoom");
        assert_eq!(outcome(&c, std::slice::from_ref(&rule), &zoom), Some(RuleAction::Ignore), "{rule:?}");
    }
    let naming =
        Rule { path: pat(|p| p.contains = Some(r"\Roaming\Zoom\".into())), border: Some(false), ..Rule::default() };
    let zoom = win_at(r"C:\Users\me\AppData\Roaming\Zoom\bin\Zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom");
    assert_eq!(outcome(&c, std::slice::from_ref(&naming), &zoom), None);
}

/// The probe installed its programs only for the user `Public` (P8v5-N2): a condition on the
/// profile of the real user (every program installed per user, `AppData\Local\Programs`,
/// `AppData\Roaming`) was not satisfied by them and counted as naming an application, lifting
/// Zoom's `ignore` (Zoom's default place is `AppData\Roaming`). Now no folder of a profile names
/// an application, whatever the user name; a folder of Zoom in a profile does.
#[test]
fn a_folder_of_a_users_profile_does_not_name_an_application() {
    let c = sample();
    let mut lifted = Vec::new();
    for user in ["me", "Some One", "tobia"] {
        let zoom =
            win_at(&format!(r"C:\Users\{user}\AppData\Roaming\Zoom\bin\Zoom.exe"), "ZPPTMainFrmWndClassEx", "Zoom");
        for folder in [
            format!(r"C:\Users\{user}\"),
            format!(r"C:\Users\{user}"),
            format!(r"C:\Users\{user}\AppData\"),
            format!(r"C:\Users\{user}\AppData\Roaming\"),
            format!(r"c:\users\{user}\appdata\roaming"),
        ] {
            let rule =
                Rule { path: pat(|p| p.starts_with = Some(folder.clone())), border: Some(false), ..Rule::default() };
            if outcome(&c, std::slice::from_ref(&rule), &zoom) != Some(RuleAction::Ignore) {
                lifted.push(folder);
            }
        }
        let contains = format!(r"\Users\{user}\AppData\");
        let rule = Rule { path: pat(|p| p.contains = Some(contains.clone())), border: Some(false), ..Rule::default() };
        if outcome(&c, std::slice::from_ref(&rule), &zoom) != Some(RuleAction::Ignore) {
            lifted.push(contains);
        }
        let naming = Rule {
            path: pat(|p| p.starts_with = Some(format!(r"C:\Users\{user}\AppData\Roaming\Zoom\"))),
            border: Some(false),
            ..Rule::default()
        };
        assert_eq!(outcome(&c, std::slice::from_ref(&naming), &zoom), None, "{naming:?}");
    }
    println!("folders of a user's profile that lift Zoom's ignore: {lifted:?}");
    assert!(lifted.is_empty(), "these folders of a profile lift Zoom's ignore: {lifted:?}");
}

// ---------------------------------------------------------------------------------------------
// P8v4-N3 as fixed: shared host processes.

/// On the real file: `exclude = ["MaxxAudioPro"]` keeps the calculator ignored and manages
/// MaxxAudioPro; `exclude = ["ApplicationFrameHost.exe"]` exempts every Store app.
#[test]
fn ok_excluding_maxxaudiopro_on_the_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let calc = win("ApplicationFrameHost.exe", "ApplicationFrameWindow", "Calculator");
    let maxx = win("ApplicationFrameHost.exe", "ApplicationFrameWindow", "MaxxAudioPro");
    let all = community::compile(&text, &[]).unwrap();
    let c = community::compile(&text, &["MaxxAudioPro".to_owned()]).unwrap();
    println!(
        "exclude MaxxAudioPro: exempt {:?}, calculator {:?} (without exclude {:?}), MaxxAudioPro {:?} (without {:?})",
        c.layer.exempt(),
        outcome(&c, &[], &calc),
        outcome(&all, &[], &calc),
        outcome(&c, &[], &maxx),
        outcome(&all, &[], &maxx)
    );
    assert!(c.layer.exempt().is_empty());
    assert_eq!(outcome(&c, &[], &calc), outcome(&all, &[], &calc));
    let host = community::compile(&text, &["ApplicationFrameHost.exe".to_owned()]).unwrap();
    assert_eq!(host.layer.exempt(), ["applicationframehost.exe"]);
    assert_eq!(outcome(&host, &[], &calc), None);
}

/// Two entries that both name an executable, both excluded: the executable is "shared" and not
/// exempted, so a class rule of a third entry still applies to it.
#[test]
fn probe_an_executable_named_by_two_excluded_entries() {
    let text = r##"{
        "Tool": {"tray_and_multi_window": [{"kind": "Exe", "id": "tool.exe", "matching_strategy": "Equals"}]},
        "Tool Pro": {"floating": [{"kind": "Exe", "id": "tool.exe", "matching_strategy": "Equals"}]},
        "Dialogs": {"ignore": [{"kind": "Class", "id": "#32770", "matching_strategy": "Equals"}]}
    }"##;
    let c = community::compile(text, &["Tool".to_owned(), "Tool Pro".to_owned()]).unwrap();
    let dialog = win("tool.exe", "#32770", "Options");
    println!("both entries excluded: exempt {:?}, dialog {:?}", c.layer.exempt(), outcome(&c, &[], &dialog));
}

// ---------------------------------------------------------------------------------------------
// Performance of the probe (compiling configured rules) and of `overridden_by`.

/// Median of `runs` timings of `n` calls of `f`, per call.
fn per_call(runs: usize, n: u32, mut f: impl FnMut()) -> Duration {
    let mut t: Vec<Duration> = (0..runs)
        .map(|_| {
            let s = Instant::now();
            for _ in 0..n {
                f();
            }
            s.elapsed() / n
        })
        .collect();
    t.sort();
    t[runs / 2]
}

/// Interfaces that exist before (`9b46f1c^`) and after the fix, so the same test runs on both.
#[test]
#[ignore = "prints timings; run in release with --include-ignored"]
fn measure_compile_and_overridden() {
    let paths_regex: Vec<Rule> = (0..200)
        .map(|i| Rule {
            path: pat(|p| p.regex = Some(format!(r"(?i)\\Vendor{i}\\(App|Tool)\d*\\[a-z]+\.exe$"))),
            workspace: ws("x"),
            ..Rule::default()
        })
        .collect();
    let paths_plain: Vec<Rule> = (0..200)
        .map(|i| Rule {
            path: pat(|p| p.contains = Some(format!(r"\Vendor{i}\App\"))),
            workspace: ws("x"),
            ..Rule::default()
        })
        .collect();
    let titles: Vec<Rule> = (0..200)
        .map(|i| Rule {
            exe: eq(&format!("app{i}.exe")),
            title: pat(|p| p.regex = Some(format!(r"^Project {i} - (Foo|Bar|Baz)( \[[^\]]*\])?( - \w+){{0,3}}$"))),
            workspace: ws("x"),
            ..Rule::default()
        })
        .collect();
    for (label, user) in
        [("200 path regexes", &paths_regex), ("200 path contains", &paths_plain), ("200 title regexes", &titles)]
    {
        let d = per_call(5, 3, || {
            std::hint::black_box(RuleSet::compile(user).unwrap());
        });
        println!("compile configured rules, {label}: {d:?}");
    }
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; the real file is skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let migrated = c.converted.rules.clone();
    let d = per_call(5, 3, || {
        std::hint::black_box(RuleSet::compile(&migrated).unwrap());
    });
    println!("compile configured rules, migrated file ({} rules): {d:?}", migrated.len());
    let d = per_call(5, 3, || {
        std::hint::black_box(community::compile(&text, &[]).unwrap());
    });
    println!("compile the community file: {d:?}");
    for (label, user) in [("migrated file", &migrated), ("200 path regexes", &paths_regex)] {
        let set = RuleSet::compile(user).unwrap();
        let d = per_call(3, 1, || {
            std::hint::black_box(c.overridden_by(&set));
        });
        println!("overridden_by, {label}: {d:?} ({} listed)", c.overridden_by(&set).len());
    }
    let rs = RuleSet::with_base(Arc::clone(&c.layer), &migrated).unwrap();
    for w in [
        win_at(r"C:\Program Files\JetBrains\bin\idea64.exe", "SunAwtDialog", "Settings"),
        win_at(r"C:\Windows\explorer.exe", "CabinetWClass", "Downloads"),
    ] {
        let d = per_call(7, 20_000, || {
            std::hint::black_box(rs.evaluate(std::hint::black_box(&w)));
        });
        println!("evaluate with the migrated file, {}: {d:?}", w.exe);
    }
}

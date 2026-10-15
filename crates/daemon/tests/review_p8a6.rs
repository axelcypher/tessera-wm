//! Tests of the review of phase 8, attempt 6 (`docs/reviews/phase-8-attempt-6.md`), adopted from
//! `review-tests/phase-8-attempt-6.rs` (they only use the public interfaces of `tessera-config`
//! and `tessera-core`):
//!
//! ```text
//! cargo test -p tessera-daemon --test review_p8a6 -- --nocapture --test-threads 1
//! REVIEW_ASC=<applications.json> cargo test -p tessera-daemon --release --test review_p8a6 \
//!     -- --nocapture --test-threads 1
//! ```
//!
//! `ok_*` tests check behaviour the review relies on; `probe_*` tests print numbers (the real
//! file is named by `REVIEW_ASC`; not downloaded here).
//!
//! Changes against the reviewer's version:
//! * `bug_a_narrowed_title_lets_a_negated_class_lift_ignores_by_class` failed on the reviewed
//!   commit (`9ae6702`) and is now `a_narrowed_title_does_not_let_a_negated_class_lift_ignores_by_class`
//!   (P8v6-N1: a negated class counts only next to a condition that names the application; a
//!   negated title also next to a narrowed class). The assertions are unchanged.
//! * `probe_narrowed_title_with_negated_class_on_the_real_file` checks that the exception
//!   `class != "Chrome_WidgetWin_1"` makes a rule lift no `ignore` the rule without it does not
//!   lift, and that the exception alone lifts none.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout)]

use std::sync::Arc;

use tessera_config::community::{self, Compiled};
use tessera_core::WindowInfo;
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, RuleSet};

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

fn contains(v: &str) -> Option<Matcher> {
    pat(|p| p.contains = Some(v.into()))
}

fn real_file() -> Option<String> {
    let path = std::env::var("REVIEW_ASC").ok()?;
    Some(std::fs::read_to_string(path).unwrap())
}

fn outcome(c: &Compiled, user: &[Rule], w: &WindowInfo) -> Option<RuleAction> {
    RuleSet::with_base(Arc::clone(&c.layer), user).unwrap().evaluate(w).action
}

/// Entries of the real file (shortened): IntelliJ's dialogs are ignored by class alone, the
/// standard dialog class of Microsoft Active Accessibility as well, Ableton's `ignore` looks at
/// the class and a negated title, Zoom is ignored as a whole application.
const SAMPLE: &str = r##"{
    "IntelliJ IDEA": {"ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}]},
    "Microsoft Active Accessibility": {"ignore": [{"kind": "Class", "id": "#32770", "matching_strategy": "Legacy"}]},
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
// P8v5-N1 as fixed: a negated class or title counts next to any narrowed property.

/// The fix itself: a copy of Ableton's `ignore` lifts it; negations and catch-alls alone do not
/// (P8v4-N1 stays fixed).
#[test]
fn ok_the_copy_of_ableton_lifts_and_broad_negations_stay_broad() {
    let c = sample();
    let dialog = win("Ableton Live 12 Suite.exe", "Ableton Live Window Class", "Preferences");
    let copy = Rule {
        class: eq("Ableton Live Window Class"),
        title: pat(|p| (p.contains, p.negate) = (Some("Ableton".into()), true)),
        action: Some(RuleAction::Float),
        ..Rule::default()
    };
    assert_eq!(outcome(&c, std::slice::from_ref(&copy), &dialog), Some(RuleAction::Float));
    let idea = win("idea64.exe", "SunAwtDialog", "Settings");
    for r in [
        Rule { class: not(""), border: Some(false), ..Rule::default() },
        Rule { class: not("Shell_TrayWnd"), title: not(""), border: Some(false), ..Rule::default() },
        Rule { class: not("X"), title: pat(|p| p.regex = Some(".*".into())), border: Some(false), ..Rule::default() },
        Rule { exe: not("x.exe"), class: not("Y"), border: Some(false), ..Rule::default() },
    ] {
        assert_eq!(outcome(&c, std::slice::from_ref(&r), &idea), Some(RuleAction::Ignore), "{r:?}");
    }
}

/// P8v6-N1: the fix of P8v5-N1 worked in both directions, so a narrowed **title** let a negated
/// **class** count as a narrowed class, and a style rule "windows whose title contains ` - `,
/// except Chrome's" covered every `ignore` by class alone (IntelliJ's dialogs, the standard
/// dialog class `#32770`). Now, like the same rule without the exception, it lifts none of them.
#[test]
fn a_narrowed_title_does_not_let_a_negated_class_lift_ignores_by_class() {
    let c = sample();
    let idea = win("idea64.exe", "SunAwtDialog", "Settings - my-project");
    let dialog = win("someapp.exe", "#32770", "Open - Some App");
    let title_only = Rule { title: contains(" - "), border: Some(false), ..Rule::default() };
    for w in [&idea, &dialog] {
        assert_eq!(outcome(&c, std::slice::from_ref(&title_only), w), Some(RuleAction::Ignore), "{w:?}");
    }
    let with_exception =
        Rule { title: contains(" - "), class: not("Chrome_WidgetWin_1"), border: Some(false), ..Rule::default() };
    let mut lifted = Vec::new();
    for w in [&idea, &dialog] {
        if outcome(&c, std::slice::from_ref(&with_exception), w) != Some(RuleAction::Ignore) {
            lifted.push(w.class.clone());
        }
    }
    assert!(
        lifted.is_empty(),
        "a style rule with a narrowed title and a negated class lifts the ignores by class of {lifted:?}"
    );
}

/// On the real file: how many community `ignore`s rules of these forms lift (the example window
/// of each `ignore` gets a title with ` - ` and a class if it has none).
#[test]
fn probe_narrowed_title_with_negated_class_on_the_real_file() {
    let Some(text) = real_file() else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let c = community::compile(&text, &[]).unwrap();
    let forms = [
        ("title contains \" - \"", Rule { title: contains(" - "), ..Rule::default() }),
        (
            "title contains \" - \", class != \"Chrome_WidgetWin_1\"",
            Rule { title: contains(" - "), class: not("Chrome_WidgetWin_1"), ..Rule::default() },
        ),
        (
            "title contains \"e\", class != \"Chrome_WidgetWin_1\"",
            Rule { title: contains("e"), class: not("Chrome_WidgetWin_1"), ..Rule::default() },
        ),
        ("class != \"Chrome_WidgetWin_1\"", Rule { class: not("Chrome_WidgetWin_1"), ..Rule::default() }),
        (
            "class = \"SunAwtDialog\", title != \"\"",
            Rule { class: eq("SunAwtDialog"), title: not(""), ..Rule::default() },
        ),
    ];
    let mut counts = Vec::new();
    for (label, rule) in forms {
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
            if !w.title.contains(" - ") {
                w.title = format!("{} - Some title", w.title);
            }
            if w.exe.is_empty() {
                w.exe = "some.exe".into();
            }
            w.path = format!(r"C:\Program Files\App\{}", w.exe);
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
        counts.push(lifted);
    }
    assert_eq!(counts[1], counts[0], "the exception for Chrome makes the rule lift more");
    assert!(counts[2] <= counts[0], "a title with \"e\" and the exception lifts more than one with \" - \"");
    assert_eq!(counts[3], 0, "the exception alone lifts ignores");
}

// ---------------------------------------------------------------------------------------------
// P8v5-N2 as fixed: folders of user profiles.

/// The fix holds for the forms of the report and for the folder of all profiles; a folder of
/// Zoom in a profile and a folder of one's own in a profile still name an application.
#[test]
fn ok_folders_of_profiles_do_not_name_an_application() {
    let c = sample();
    let own = std::env::var("USERNAME").unwrap_or_else(|_| "me".into());
    for user in ["me", "Some One", own.as_str()] {
        let zoom =
            win_at(&format!(r"C:\Users\{user}\AppData\Roaming\Zoom\bin\Zoom.exe"), "ZPPTMainFrmWndClassEx", "Zoom");
        for p in [
            pat(|p| p.starts_with = Some(r"C:\Users\".into())),
            pat(|p| p.contains = Some(r"\Users\".into())),
            pat(|p| p.starts_with = Some(format!(r"C:\Users\{user}\AppData\Roaming\"))),
            pat(|p| p.contains = Some(format!(r"users\{user}\appdata"))),
        ] {
            let rule = Rule { path: p, border: Some(false), ..Rule::default() };
            assert_eq!(outcome(&c, std::slice::from_ref(&rule), &zoom), Some(RuleAction::Ignore), "{rule:?}");
        }
        let naming = Rule {
            path: pat(|p| p.equals = Some(format!(r"C:\Users\{user}\AppData\Roaming\Zoom\bin\Zoom.exe"))),
            border: Some(false),
            ..Rule::default()
        };
        assert_eq!(outcome(&c, std::slice::from_ref(&naming), &zoom), None, "{naming:?}");
    }
}

/// Forms the probe does not know: a regular expression on the profile of another user, and a
/// profile folder written without `\Users\`. Printed, not asserted (the report rates them).
#[test]
fn probe_profile_folders_in_other_forms() {
    let c = sample();
    let own = std::env::var("USERNAME").unwrap_or_else(|_| "me".into());
    let cases = [
        (format!(r"(?i)^C:\\Users\\{own}\\AppData\\Roaming\\"), own.clone()),
        (r"(?i)^C:\\Users\\other\\AppData\\Roaming\\".to_owned(), "other".to_owned()),
        (r"(?i)\\Users\\[^\\]+\\AppData\\Roaming\\".to_owned(), "other".to_owned()),
    ];
    for (regex, user) in cases {
        let zoom =
            win_at(&format!(r"C:\Users\{user}\AppData\Roaming\Zoom\bin\Zoom.exe"), "ZPPTMainFrmWndClassEx", "Zoom");
        let rule = Rule { path: pat(|p| p.regex = Some(regex.clone())), border: Some(false), ..Rule::default() };
        let o = outcome(&c, std::slice::from_ref(&rule), &zoom);
        println!(
            "path regex {regex:?}: Zoom {}",
            if o == Some(RuleAction::Ignore) { "stays ignored" } else { "LIFTED" }
        );
    }
    let zoom = win_at(r"D:\Profiles\other\AppData\Roaming\Zoom\bin\Zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom");
    let rule = Rule {
        path: pat(|p| p.starts_with = Some(r"D:\Profiles\other\AppData\Roaming\".into())),
        border: Some(false),
        ..Rule::default()
    };
    let o = outcome(&c, std::slice::from_ref(&rule), &zoom);
    println!(
        "path starts_with D:\\Profiles\\other\\AppData\\Roaming\\: Zoom {}",
        if o == Some(RuleAction::Ignore) { "stays ignored" } else { "LIFTED" }
    );
}

//! Tests of the review of phase 8, attempt 2 (`docs/reviews/phase-8-attempt-2.md`), adopted from
//! `review-tests/phase-8-attempt-2.rs`: the parts that need the simulated desktop of the manager
//! tests (this is a child module of `manager::tests`). The other tests of the review are in
//! `crates/daemon/tests/review_p8a2.rs`.
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed commit
//! and pass since the fixes (P8v2-M1, P8v2-N2, P8v2-N3).
//!
//! Changes against the reviewer's version: `bug_placement_rule_lifts_a_narrow_community_ignore`
//! also checks that the rule does not lift the `ignore`; `a_rule_for_the_dialogs_overrides_the_
//! narrow_ignore` and the check of the status after a dropped version are new.

use tessera_config::community;
use tessera_core::rules::{Matcher, Rule, RuleSet, WorkspaceRef};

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

/// The most common user rule (an application on its workspace) lifted the community's `ignore`
/// of that application's *dialogs* too: they were tiled on the workspace, and the status did not
/// list it. Now a placement lifts an `ignore` that concerns the whole application (as with
/// `Zoom.exe`), not one the community narrowed to some of its windows.
#[test]
fn bug_placement_rule_lifts_a_narrow_community_ignore() {
    let c = community::compile(DIALOGS, &[]).unwrap();
    let user = [placed("idea64.exe", "code")];
    let rs = RuleSet::with_base(Arc::clone(&c.layer), &user).unwrap();
    let dialog = win("idea64.exe", "SunAwtDialog", "Settings");
    let lifted = rs.evaluate(&dialog).action.is_none();
    let listed = c.overridden_by(&RuleSet::compile(&user).unwrap());
    assert!(!lifted, "the placement lifts the community's ignore of the dialogs");
    assert!(listed.is_empty(), "{listed:?}");
    // In the daemon: the dialog (an unowned, resizable window with a caption, i.e. one the
    // heuristics accept) stays unmanaged; the IDE's main window is placed.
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
    assert!(!m.wm().is_managed(dlg), "the community ignores the IDE's dialogs; a placement rule tiles them");
}

/// A rule of yours for the dialogs themselves (it looks at the class too) overrides the narrow
/// `ignore`: the dialogs are managed, and the status says so.
#[test]
fn a_rule_for_the_dialogs_overrides_the_narrow_ignore() {
    let env = Env::new("review-p8a2-dialog-rule");
    let rules = "[[rules]]\nexe = \"idea64.exe\"\nworkspace = \"code\"\n\
                 [[rules]]\nexe = \"idea64.exe\"\nclass = \"SunAwtDialog\"\naction = \"float\"\n";
    env.write_config(&format!("{BASE_CONFIG}{rules}"));
    write_community_cache(&env, DIALOGS);
    let mut d = Desktop::with_monitors(1);
    let main = d.add(1, "idea64.exe");
    let dlg = d.add(2, "idea64.exe");
    d.windows.get_mut(&dlg).unwrap().info.class = "SunAwtDialog".into();
    let (mut m, _rx) = community_manager(&env, d);
    m.start();
    assert!(matches!(m.wm().locate(main), Some(tessera_core::wm::Location::Tiled { .. })));
    assert!(matches!(m.wm().locate(dlg), Some(tessera_core::wm::Location::Floating { .. })));
    let status = community_status(&mut m);
    let o: Vec<(&str, &str, &str)> =
        status.overridden.iter().map(|o| (o.entry.as_str(), o.conditions.as_str(), o.instead.as_str())).collect();
    // (The community's `manage` of the executable is overridden for the dialogs as well.)
    assert!(o.contains(&("IntelliJ IDEA", "class = \"SunAwtDialog\"", "float")), "{:?}", status.overridden);
}

// ---------------------------------------------------------------------------------------------
// The layer handed to the manager.

/// `enabled = false` removed the layer at once, but the windows the community ignored stayed
/// unmanaged (no rescan: `clear_community_rules` did not offer them again, and the empty layer
/// the updater sends afterwards is "unchanged"). `exclude` did offer them again.
/// Now as documented ("a visible window they no longer ignore ... is managed").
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
/// configuration was reloaded) was applied after the manager removed the rules: its generation is
/// newer than the one `clear_community_rules` keeps. Now a disabled configuration drops it, and
/// the updater's next (empty) version applies as usual.
#[test]
fn bug_a_layer_in_flight_applies_after_disabling() {
    let env = Env::new("review-p8a2-inflight");
    env.write_config(BASE_CONFIG);
    write_community_cache(&env, COMMUNITY);
    let mut d = Desktop::with_monitors(1);
    let calc = d.add(1, "calc.exe");
    let (mut m, rx) = community_manager(&env, d);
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
    assert!(m.wm().is_managed(calc));
    // The updater's own (empty) version still applies.
    drain(&mut m, &rx, Duration::from_millis(800));
    assert!(m.community_rules.generation > generation);
    let status = community_status(&mut m);
    assert_eq!((status.enabled, status.rules, status.preparing), (false, 0, false));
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

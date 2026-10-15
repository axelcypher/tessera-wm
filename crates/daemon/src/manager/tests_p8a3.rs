//! Regression tests for the findings of the review of phase 8, attempt 3
//! (`docs/reviews/phase-8-attempt-3.md`) that need the simulated desktop of the manager tests
//! (this is a child module of `manager::tests`). The reviewer's own tests are in
//! `crates/daemon/tests/review_p8a3.rs`.

use super::*;

/// Two JetBrains entries share the class rule of their dialogs (komorebi's file has nine).
const JETBRAINS: &str = r#"{
    "CLion": {
        "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
        "tray_and_multi_window": [{"kind": "Exe", "id": "clion64.exe", "matching_strategy": "Equals"}]
    },
    "IntelliJ IDEA": {
        "ignore": [{"kind": "Class", "id": "SunAwtDialog", "matching_strategy": "Equals"}],
        "tray_and_multi_window": [{"kind": "Exe", "id": "idea64.exe", "matching_strategy": "Equals"}]
    },
    "Unity": {"ignore": [{"kind": "Class", "id": "UnityWndClass", "matching_strategy": "Equals"}]}
}"#;

/// Handles the updater's messages until none arrived for `quiet`.
fn drain(m: &mut Manager<Desktop>, rx: &crossbeam_channel::Receiver<Msg>, quiet: Duration) {
    while let Ok(msg) = rx.recv_timeout(quiet) {
        m.handle(msg);
        m.flush();
    }
}

/// P8v3-N1, P8v3-N2: a rule that tiles the IDE by its executable leaves its dialogs ignored; the
/// status names the community rule and what the rule lacks. Excluding the entry (or the
/// executable) takes the IDE out of the community rules, also out of CLion's class rule: the
/// dialogs are managed then, and nothing is reported any more.
#[test]
fn the_status_names_an_uncovered_ignore_and_exclude_lifts_it() {
    let env = Env::new("p8a3-uncovered");
    let rules = "[[rules]]\nname = \"IDE\"\nexe = \"idea64.exe\"\naction = \"tile\"\n";
    env.write_config(&format!("{BASE_CONFIG}{rules}"));
    write_community_cache(&env, JETBRAINS);
    let mut d = Desktop::with_monitors(1);
    let main = d.add(1, "idea64.exe");
    let dlg = d.add(2, "idea64.exe");
    d.windows.get_mut(&dlg).unwrap().info.class = "SunAwtDialog".into();
    let (mut m, rx) = community_manager(&env, d);
    m.start();
    assert!(m.wm().is_managed(main));
    assert!(!m.wm().is_managed(dlg), "the community ignores the dialogs");
    let status = community_status(&mut m);
    let uncovered: Vec<(&str, &str, &str, &[String])> = status
        .uncovered
        .iter()
        .map(|u| (u.entry.as_str(), u.conditions.as_str(), u.by.as_str(), u.missing.as_slice()))
        .collect();
    assert_eq!(uncovered, [("IntelliJ IDEA", "class = \"SunAwtDialog\"", "IDE", &["class".to_owned()][..])]);
    for exclude in ["\"IntelliJ IDEA\"", "\"idea64.exe\""] {
        env.write_config(&format!("{BASE_CONFIG}{rules}[community_rules]\nexclude = [{exclude}]\n"));
        m.handle(Msg::ConfigChanged);
        drain(&mut m, &rx, Duration::from_millis(800));
        assert!(m.wm().is_managed(dlg), "{exclude}: the dialog is managed");
        let status = community_status(&mut m);
        assert!(status.uncovered.is_empty() && !status.preparing, "{exclude}: {:?}", status.uncovered);
        assert_eq!(m.wm().community_rules().exempt(), ["idea64.exe"]);
    }
}

/// P8v3-N2: an `exclude` that changes only the exempt executables (no community rule names the
/// program) still replaces the layer: the windows of the program are managed.
#[test]
fn an_exclude_that_only_exempts_a_program_applies() {
    let env = Env::new("p8a3-exempt");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"MyUnityTool.exe\"\naction = \"tile\"\n"));
    write_community_cache(&env, JETBRAINS);
    let mut d = Desktop::with_monitors(1);
    let tool = d.add(1, "MyUnityTool.exe");
    d.windows.get_mut(&tool).unwrap().info.class = "UnityWndClass".into();
    let (mut m, rx) = community_manager(&env, d);
    m.start();
    assert!(!m.wm().is_managed(tool), "Unity's class rule keeps it ignored");
    let rules = m.wm().community_rules().len();
    env.write_config(&format!(
        "{BASE_CONFIG}[[rules]]\nexe = \"MyUnityTool.exe\"\naction = \"tile\"\n\
         [community_rules]\nexclude = [\"MyUnityTool.exe\"]\n"
    ));
    m.handle(Msg::ConfigChanged);
    drain(&mut m, &rx, Duration::from_millis(800));
    assert_eq!(m.wm().community_rules().len(), rules, "the same rules");
    assert!(m.wm().is_managed(tool), "the program is exempt from the community rules now");
}

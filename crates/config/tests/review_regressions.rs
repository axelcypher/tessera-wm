//! Regression tests for the findings of the phase 2 review (`docs/reviews/phase-2-attempt-1.md`).
//!
//! Each test is named after the reviewer's confirmation test and uses only the public API.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tessera_config::migrate::{MigrationInput, MigrationReport, migrate};
use tessera_config::{Config, LoadOptions, Severity, Sources, load_from_with, parse_str, validate};
use tessera_core::rules::{
    ClassifyOptions, Eligibility, Matcher, RuleAction, RuleOption, RuleSet, WorkspaceRef, classify,
};
use tessera_core::{Color, MonitorInfo, Rect, WindowFlags, WindowInfo};

fn komorebi(json: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { komorebi_json: Some(json.into()), ..MigrationInput::default() })
}

fn applications(json: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { applications_json: Some(json.into()), ..MigrationInput::default() })
}

fn errors(cfg: &Config) -> Vec<String> {
    validate(cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect()
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn matches(rules: &[tessera_core::rules::Rule], w: &WindowInfo) -> Option<RuleAction> {
    RuleSet::compile(rules).unwrap().evaluate(w).action
}

#[test]
fn review_policy_location_not_user_controlled() {
    // H1: release builds ignore TESSERA_MACHINE_HOME, and %ProgramData% is never consulted (see
    // also the CLI test `policy_location_is_not_user_controlled`).
    if !cfg!(debug_assertions) {
        assert_eq!(tessera_config::paths::machine_home_override(), None);
    }
    let dir = tessera_config::paths::machine_dir().unwrap();
    if tessera_config::paths::machine_home_override().is_none() && cfg!(not(windows)) {
        assert_eq!(dir, PathBuf::from("/etc/tessera"));
    }
}

#[cfg(unix)]
#[test]
fn review_policy_files_writable_by_users_are_ignored() {
    // H1: a policy that another user could have written is not applied.
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp("writable-policy");
    let policy = dir.join("policy.toml");
    std::fs::write(&policy, "[[rules]]\nexe = \"x.exe\"\naction = \"ignore\"\n").unwrap();
    std::fs::set_permissions(&policy, std::fs::Permissions::from_mode(0o666)).unwrap();
    let sources = Sources { machine_defaults: None, user: dir.join("user.toml"), policy: Some(policy) };
    let loaded = load_from_with(&sources, &LoadOptions::default()).unwrap();
    assert!(loaded.config.rules.is_empty());
    assert!(loaded.warnings.iter().any(|w| w.message.contains("ignored because")), "{:?}", loaded.warnings);
}

#[test]
fn review_policy_locks_runtime_commands() {
    // H1: runtime commands that change a locked key are refused by the daemon.
    let locked = vec!["general.focus_follows_mouse".to_owned()];
    let cmd = tessera_core::Command::parse("focus-follows-mouse enable").unwrap();
    assert_eq!(tessera_config::locked_setting_for(&cmd, &locked).as_deref(), Some("general.focus_follows_mouse"));
}

#[test]
fn review_display_preference_with_serial_number() {
    // H2
    let (cfg, _) = komorebi(
        r#"{"display_index_preferences": {"0": "8ZXMH03"}, "monitors": [{"workspaces": [{"name": "code"}]}]}"#,
    );
    assert_eq!(cfg.monitors[0].matcher.serial.as_deref(), Some("8ZXMH03"));
    let info = MonitorInfo {
        id: "DEL4310-5&1a6c0954&0&UID209155".into(),
        name: "DELL U2720Q".into(),
        serial: "8ZXMH03".into(),
        rect: Rect::new(0, 0, 3840, 2160),
        work_area: Rect::new(0, 0, 3840, 2100),
        dpi: 144,
        primary: true,
    };
    assert_eq!(tessera_core::wm::assign_monitors(&[info], &cfg.monitors), vec![(0, Some(0))]);
}

#[test]
fn review_layered_applications_do_not_force_manage() {
    // H3
    let (cfg, _) = komorebi(r#"{"layered_applications": [{"kind": "Exe", "id": "steamwebhelper.exe"}]}"#);
    let (cfg2, _) = applications(r#"{"Steam": {"layered": [{"kind": "Exe", "id": "steamwebhelper.exe"}]}}"#);
    for rules in [&cfg.rules, &cfg2.rules] {
        assert_eq!(rules[0].action, None);
        assert_eq!(rules[0].options, vec![RuleOption::Layered]);
        let outcome = RuleSet::compile(rules).unwrap().evaluate(&WindowInfo {
            exe: "steamwebhelper.exe".into(),
            flags: WindowFlags { visible: true, layered: true, tool_window: true, ..WindowFlags::default() },
            ..WindowInfo::default()
        });
        let tool = WindowInfo {
            exe: "steamwebhelper.exe".into(),
            flags: WindowFlags { visible: true, layered: true, tool_window: true, ..WindowFlags::default() },
            ..WindowInfo::default()
        };
        assert!(matches!(classify(&tool, &outcome, ClassifyOptions::default()), Eligibility::Ignore(_)));
    }
}

#[test]
fn review_float_rules_alias_is_migrated() {
    // M1
    let (cfg, report) =
        komorebi(r#"{"float_rules": [{"kind": "Exe", "id": "Flow.Launcher.exe", "matching_strategy": "Equals"}]}"#);
    assert_eq!(cfg.rules.len(), 1);
    assert_eq!(cfg.rules[0].action, Some(RuleAction::Ignore));
    assert!(!report.to_markdown().contains("option 'float_rules'"));
}

#[test]
fn review_applications_floating_key() {
    // M2
    let (cfg, _) = applications(r#"{"Calc": {"floating": [{"kind": "Exe", "id": "calc.exe"}]}}"#);
    assert_eq!(cfg.rules[0].action, Some(RuleAction::Float));
}

#[test]
fn review_applications_float_key_means_ignore() {
    // M2
    let (cfg, _) = applications(r#"{"Steam": {"float": [{"kind": "Title", "id": "Friends List"}]}}"#);
    assert_eq!(cfg.rules[0].action, Some(RuleAction::Ignore));
}

#[test]
fn review_legacy_class_matching_is_prefix_or_suffix() {
    // M3
    let (cfg, _) = komorebi(r#"{"manage_rules": [{"kind": "Class", "id": "Chrome_WidgetWin"}]}"#);
    let w = WindowInfo { class: "Chrome_WidgetWin_1".into(), ..WindowInfo::default() };
    assert_eq!(matches(&cfg.rules, &w), Some(RuleAction::Manage));
}

#[test]
fn review_legacy_title_does_not_overmatch() {
    // M3
    let (cfg, _) = komorebi(r#"{"ignore_rules": [{"kind": "Title", "id": "Meeting"}]}"#);
    let w = WindowInfo { title: "Zoom Meeting Window".into(), ..WindowInfo::default() };
    assert_eq!(matches(&cfg.rules, &w), None);
    let w = WindowInfo { title: "Zoom Meeting".into(), ..WindowInfo::default() };
    assert_eq!(matches(&cfg.rules, &w), Some(RuleAction::Ignore));
}

#[test]
fn review_unknown_workspace_and_monitor_keys_are_reported() {
    // M4
    let (_, report) = komorebi(
        r#"{"monitors": [{"container_padding": 1, "wallpaper": {}, "workspaces": [{"name": "a",
            "layout_options": {"grid": {"rows": 2}}, "window_container_behaviour_rules": {}, "floating_layer_behaviour": "Tile",
            "work_area_offset": {"top": 5}}]}]}"#,
    );
    let md = report.to_markdown();
    for key in [
        "layout_options.grid",
        "window_container_behaviour_rules",
        "floating_layer_behaviour",
        "workspaces[0].work_area_offset",
        "monitors[0].wallpaper",
    ] {
        assert!(md.contains(key), "{key}:\n{md}");
    }
}

#[test]
fn review_bar_unknown_keys_are_reported() {
    // M4
    let (_, report) = migrate(&MigrationInput {
        bar_json: Some(r#"{"position": {}, "frame": {}, "grouping": "None", "max_label_width": 400}"#.into()),
        ..MigrationInput::default()
    });
    let md = report.to_markdown();
    for key in ["position", "frame", "grouping", "max_label_width"] {
        assert!(md.contains(&format!("option '{key}'")), "{key}:\n{md}");
    }
}

#[test]
fn review_ahk_multiline_hotkeys_are_reported() {
    // M5
    let ahk = "!h::\n{\n    Komorebic(\"focus left\")\n}\n!j::\nRun, komorebic.exe focus down, , Hide\nreturn\n!k::Focus(\"up\")\n!x::\n{\n    DoSomething()\n}\n";
    let (cfg, report) = migrate(&MigrationInput { ahk: Some(ahk.into()), ..MigrationInput::default() });
    let b = &cfg.hotkeys.bindings;
    assert_eq!(b["alt+h"].commands()[0].to_string(), "focus left");
    assert_eq!(b["alt+j"].commands()[0].to_string(), "focus down");
    assert_eq!(b["alt+k"].commands()[0].to_string(), "focus up");
    assert!(report.to_markdown().contains("DoSomething"), "{}", report.to_markdown());
    assert_eq!(report.hotkey_bindings, Some(3));
}

#[test]
fn review_unknown_command_in_binding_has_helpful_message() {
    // M6
    let err = parse_str("[hotkeys.bindings]\n\"alt+h\" = \"focuss left\"\n", "test").unwrap_err().to_string();
    assert!(err.contains("unknown command 'focuss' (did you mean 'focus'?)"), "{err}");
}

#[test]
fn review_builtin_bar_not_enabled_silently() {
    // M11
    let (cfg, report) = komorebi(r#"{"global_work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 40}}"#);
    assert!(!cfg.bar.enabled);
    assert!(report.to_markdown().contains("bar.enabled = false"));
}

#[test]
fn review_empty_workspace_name_migrates_to_a_valid_config() {
    // N1 (the library part; the CLI test `migrate_refuses_to_write_an_invalid_configuration`
    // covers refusing invalid results).
    let (cfg, _) = komorebi(r#"{"monitors": [{"workspaces": [{"name": ""}]}]}"#);
    assert!(errors(&cfg).is_empty(), "{:?}", errors(&cfg));
}

#[test]
fn review_workspace_rules_follow_renamed_workspace() {
    // N4
    let (cfg, _) = komorebi(
        r#"{"monitors": [{"workspaces": [{"name": "dev"}, {"name": "dev", "initial_workspace_rules": [{"kind": "Exe", "id": "code.exe"}]}]}]}"#,
    );
    assert_eq!(cfg.rules[0].workspace, Some(WorkspaceRef::Name("dev (2)".into())));
}

#[test]
fn review_custom_layout_name_collision() {
    // N5
    let layout = |w: u32| {
        format!(r#"[{{"column": "Primary", "column_width": {{"WidthPercentage": {w}}}}}, {{"column": "Tertiary"}}]"#)
    };
    let mut files = BTreeMap::new();
    files.insert("C:/a/wide.json".to_owned(), layout(40));
    files.insert("C:/b/wide.json".to_owned(), layout(60));
    let (cfg, _) = migrate(&MigrationInput {
        komorebi_json: Some(
            r#"{"monitors": [{"workspaces": [{"name": "a", "custom_layout": "C:/a/wide.json"}, {"name": "b", "custom_layout": "C:/b/wide.json"}]}]}"#.into(),
        ),
        custom_layouts: files,
        ..MigrationInput::default()
    });
    let names: Vec<_> =
        cfg.monitors[0].workspaces.iter().map(|w| w.layout.clone().unwrap().name().into_owned()).collect();
    assert_eq!(names, vec!["custom:wide", "custom:wide-2"]);
    assert_eq!(cfg.layouts["wide-2"].columns[0].width, Some(60.0));
}

#[test]
fn review_bar_alpha_survives_background() {
    // N6
    let (cfg, _) = migrate(&MigrationInput {
        bar_json: Some(r##"{"transparency_alpha": 200, "background": "#112233"}"##.into()),
        ..MigrationInput::default()
    });
    assert_eq!(cfg.bar.background, Color::rgba(0x11, 0x22, 0x33, 200));
}

#[test]
fn review_whkd_hash_inside_command() {
    // N7
    let (cfg, report) = migrate(&MigrationInput {
        whkdrc: Some("alt + t : komorebic focus-named-workspace \"#1\" # comment\n".into()),
        ..MigrationInput::default()
    });
    assert_eq!(
        cfg.hotkeys.bindings["alt+t"].commands()[0].to_string(),
        "focus-named-workspace #1",
        "{}",
        report.to_markdown()
    );
}

#[test]
fn review_offset_overflow() {
    // N8
    let (cfg, _) =
        komorebi(r#"{"global_work_area_offset": {"left": -2147483648, "right": 2147483647, "top": 0, "bottom": 0}}"#);
    assert_eq!(cfg.general.global_work_area_offset.right, i32::MAX);
}

#[test]
fn review_all_rule_errors_are_reported() {
    // N9
    let cfg = parse_str("[[rules]]\nexe = { regex = \"(\" }\n[[rules]]\ntitle = { regex = \"[\" }\n", "t").unwrap();
    assert_eq!(errors(&cfg).len(), 2, "{:?}", errors(&cfg));
}

#[test]
fn review_duplicate_mode_enter_keys_are_detected() {
    // N10
    let cfg = parse_str("[hotkeys.modes.a]\nenter = \"alt+r\"\n[hotkeys.modes.b]\nenter = \"alt+r\"\n", "t").unwrap();
    assert_eq!(errors(&cfg).len(), 1, "{:?}", errors(&cfg));
}

#[test]
fn review_policy_and_user_hotkey_spelling() {
    // N11
    let dir = tmp("spelling");
    std::fs::write(dir.join("user.toml"), "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n").unwrap();
    std::fs::write(dir.join("policy.toml"), "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n").unwrap();
    let sources =
        Sources { machine_defaults: None, user: dir.join("user.toml"), policy: Some(dir.join("policy.toml")) };
    let loaded = load_from_with(&sources, &LoadOptions::unverified()).unwrap();
    assert_eq!(loaded.config.hotkeys.bindings["alt+h"].commands()[0].to_string(), "focus left");
    assert!(loaded.warnings.iter().any(|w| w.message.contains("overridden by the machine policy")));
}

#[test]
fn review_watch_basic_and_missing_dir() {
    // N12
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let root = tmp("watch");
    let file = root.join("later").join("tessera.toml");
    let count = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&count);
    let _watcher = tessera_config::watch::watch_files(std::slice::from_ref(&file), move || {
        c.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    for i in 0..5 {
        std::fs::write(&file, format!("# {i}\n")).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while count.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(count.load(Ordering::SeqCst), 1, "noticed and debounced into one reload");
}

#[test]
fn review_theme_is_converted_or_reported() {
    // N15
    let (cfg, _) = komorebi(r#"{"theme": {"palette": "Catppuccin", "name": "Frappe"}}"#);
    assert_eq!(cfg.border.colors.single, Color::rgb(0x8c, 0xaa, 0xee));
    let (_, report) = komorebi(r#"{"theme": {"palette": "Base16", "name": "Ashes"}}"#);
    assert!(report.to_markdown().contains("Base16 palette 'Ashes' is not converted"));
}

#[test]
fn review_unknown_matcher_exe_stays_equals() {
    let (cfg, _) = komorebi(r#"{"ignore_rules": [{"kind": "Exe", "id": "x.exe"}]}"#);
    assert_eq!(cfg.rules[0].exe, Some(Matcher::Equals("x.exe".into())));
}

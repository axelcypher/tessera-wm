//! Regression tests for the findings of the phase 2 review, attempt 2
//! (`docs/reviews/phase-2-attempt-2.md`), taken over from the reviewer's confirmation tests
//! (`review2_finding_*`). Where a finding was fixed differently than the confirmation test
//! assumed, the test checks the fixed behaviour and says so.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use tessera_config::hotkey::{BindingAction, FocusedApp};
use tessera_config::migrate::{MigrationInput, MigrationReport, ReportLevel, migrate};
use tessera_config::{
    Config, LoadOptions, Severity, Sources, load_from_with, load_from_with_fallback, locked_setting_for, validate,
};
use tessera_core::Command;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-rv2-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn locked(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| (*k).to_owned()).collect()
}

fn whkd(text: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { whkdrc: Some(text.into()), ..MigrationInput::default() })
}

fn errors(cfg: &Config) -> Vec<String> {
    validate(cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect()
}

// ------------------------------------------------------------------------------------------------
// M1: untrusted machine files are checked before they are read
// ------------------------------------------------------------------------------------------------

/// A machine directory that ordinary users can write to (mode 0777: never trusted).
#[cfg(unix)]
fn untrusted_machine_dir(name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp(name);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    dir
}

#[cfg(unix)]
#[test]
fn review2_untrusted_policy_with_invalid_utf8_is_ignored() {
    let dir = untrusted_machine_dir("utf8");
    let policy = dir.join("policy.toml");
    std::fs::write(&policy, b"[general]\nresize_delta = \xff\xfe\n").unwrap();
    let user = dir.join("user.toml");
    std::fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
    let sources = Sources { machine_defaults: None, user, policy: Some(policy) };
    let result = load_from_with(&sources, &LoadOptions::default());
    let _ = std::fs::remove_dir_all(&dir);
    let loaded = result.unwrap_or_else(|e| panic!("an untrusted policy must be ignored, but loading failed: {e}"));
    assert_eq!(loaded.config.general.resize_delta, 42);
}

#[cfg(unix)]
#[test]
fn review2_untrusted_directory_named_like_a_machine_file_is_ignored() {
    let dir = untrusted_machine_dir("dir");
    std::fs::create_dir_all(dir.join("defaults.toml")).unwrap();
    let sources = Sources { machine_defaults: Some(dir.join("defaults.toml")), user: dir.join("u.toml"), policy: None };
    let result = load_from_with(&sources, &LoadOptions::default());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(result.is_ok(), "an untrusted machine path must be ignored: {:?}", result.err());
}

#[cfg(unix)]
#[test]
fn review2_untrusted_oversized_policy_is_ignored() {
    let dir = untrusted_machine_dir("big");
    let policy = dir.join("policy.toml");
    std::fs::write(&policy, vec![b'#'; 5 * 1024 * 1024]).unwrap();
    let sources = Sources { machine_defaults: None, user: dir.join("u.toml"), policy: Some(policy) };
    let result = load_from_with(&sources, &LoadOptions::default());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(result.is_ok(), "an untrusted machine file must be ignored: {:?}", result.err());
}

#[cfg(unix)]
#[test]
fn review2_untrusted_valid_policy_is_ignored() {
    let dir = untrusted_machine_dir("valid");
    let policy = dir.join("policy.toml");
    std::fs::write(&policy, "[general]\nresize_delta = 99\n").unwrap();
    let sources = Sources { machine_defaults: None, user: dir.join("u.toml"), policy: Some(policy) };
    let loaded = load_from_with(&sources, &LoadOptions::default()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_ne!(loaded.config.general.resize_delta, 99);
    assert!(loaded.locked_keys.is_empty());
    assert!(loaded.warnings.iter().any(|w| w.message.contains("ignored because")));
}

// ------------------------------------------------------------------------------------------------
// M2: runtime commands and locked settings
// ------------------------------------------------------------------------------------------------

#[test]
fn review2_runtime_commands_respect_locked_settings() {
    let cases: &[(&str, &str)] = &[
        ("named-workspace-container-padding dev 0", "layout.container_padding"),
        ("named-workspace-padding dev 0", "layout.workspace_padding"),
        ("global-work-area-offset 0 0 0 0", "general.global_work_area_offset"),
        ("monitor-work-area-offset 0 0 0 0 0", "monitors"),
        ("toggle-float-override", "general.float_override"),
        ("float-rule exe kiosk.exe", "rules"),
        ("workspace-rule exe kiosk.exe 0 1", "rules"),
        ("toggle-title-bars", "rules"),
        ("named-workspace-tiling dev disable", "monitors"),
    ];
    let mut bypasses = Vec::new();
    for (text, key) in cases {
        let command = Command::parse(text).unwrap_or_else(|e| panic!("{text}: {}", e.message));
        if locked_setting_for(&command, &locked(&[key])).is_none() {
            bypasses.push(format!("'{text}' is allowed although {key} is locked"));
        }
    }
    assert!(bypasses.is_empty(), "{bypasses:#?}");
    // Every command of the command table is classified: see policy::tests::every_command_is_classified.
}

#[test]
fn review2_documented_locked_commands_are_refused() {
    for (text, key) in [
        ("container-padding 0 0 0", "layout.container_padding"),
        ("focus-follows-mouse enable", "general.focus_follows_mouse"),
        ("new-workspace x", "general.default_workspaces"),
    ] {
        assert!(locked_setting_for(&Command::parse(text).unwrap(), &locked(&[key])).is_some(), "{text}");
    }
}

#[test]
fn review2_appended_policy_arrays_are_protected_at_runtime() {
    // Runtime rules are evaluated after the policy's mandatory (appended) rules and would
    // override them: they are refused as well.
    let dir = tmp("append");
    let policy = dir.join("policy.toml");
    std::fs::write(&policy, "[policy]\nappend = [\"rules\"]\n[[rules]]\nexe = \"kiosk.exe\"\naction = \"ignore\"\n")
        .unwrap();
    let loaded = load_from_with(
        &Sources { machine_defaults: None, user: dir.join("u.toml"), policy: Some(policy) },
        &LoadOptions::unverified(),
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(loaded.locked_keys.is_empty());
    let float = Command::parse("float-rule exe kiosk.exe").unwrap();
    assert_eq!(locked_setting_for(&float, &loaded.runtime_locked_keys()).as_deref(), Some("rules"));
}

// ------------------------------------------------------------------------------------------------
// N1: per-application bindings of the policy
// ------------------------------------------------------------------------------------------------

#[test]
fn review2_user_cannot_override_a_policy_app_binding() {
    let dir = tmp("policy-apps");
    let user = dir.join("user.toml");
    let policy = dir.join("policy.toml");
    std::fs::write(&user, "[hotkeys.bindings.\"alt+q\"]\napps = { \"Kiosk\" = \"close\" }\n").unwrap();
    std::fs::write(&policy, "[hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\napps = { \"kiosk.exe\" = \"pass\" }\n")
        .unwrap();
    let loaded =
        load_from_with(&Sources { machine_defaults: None, user, policy: Some(policy) }, &LoadOptions::unverified())
            .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let binding = &loaded.config.hotkeys.bindings["alt+q"];
    assert_eq!(binding.for_app(Some("kiosk.exe")), BindingAction::Pass, "locked keys: {:?}", loaded.locked_keys);
    // The binding is locked as a whole (no ambiguous dotted paths with ".exe").
    assert_eq!(loaded.locked_keys, vec!["hotkeys.bindings.alt+q"]);
}

#[test]
fn review2_user_cannot_add_a_default_to_a_policy_binding() {
    let dir = tmp("policy-default");
    let user = dir.join("user.toml");
    let policy = dir.join("policy.toml");
    std::fs::write(&user, "[hotkeys.bindings.\"alt+q\"]\ndefault = \"minimize\"\n").unwrap();
    std::fs::write(&policy, "[hotkeys.bindings.\"alt+q\"]\napps = { \"kiosk.exe\" = \"close\" }\n").unwrap();
    let loaded =
        load_from_with(&Sources { machine_defaults: None, user, policy: Some(policy) }, &LoadOptions::unverified())
            .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(loaded.config.hotkeys.bindings["alt+q"].for_app(Some("other.exe")), BindingAction::Pass);
}

// ------------------------------------------------------------------------------------------------
// N2: missing machine files are watched
// ------------------------------------------------------------------------------------------------

#[test]
fn review2_missing_machine_files_are_watched() {
    let dir = tmp("watchlist");
    let sources = Sources {
        machine_defaults: Some(dir.join("defaults.toml")),
        user: dir.join("user.toml"),
        policy: Some(dir.join("policy.toml")),
    };
    let loaded = load_from_with(&sources, &LoadOptions::unverified()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    // The daemon watches `watch_paths()` (crates/daemon/src/manager.rs).
    let watched = loaded.watch_paths();
    assert!(watched.contains(&dir.join("policy.toml")), "watched: {watched:?}");
    assert!(watched.contains(&dir.join("defaults.toml")), "watched: {watched:?}");
    assert!(watched.contains(&dir.join("user.toml")), "watched: {watched:?}");
}

// ------------------------------------------------------------------------------------------------
// M4: a broken policy fails closed
// ------------------------------------------------------------------------------------------------

/// The reviewer's case: a policy with a key that only a newer version knows. It is no longer a
/// failure at all — the key is a warning, the rest of the policy and the user file apply (the
/// daemon's `load_config` is a thin wrapper around `load_with_fallback`).
#[test]
fn review2_policy_of_a_newer_version_still_applies() {
    let dir = tmp("newer");
    let user = dir.join("tessera.toml");
    let policy = dir.join("policy.toml");
    std::fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
    std::fs::write(&policy, "[general]\nfocus_follows_mouse = false\nsetting_of_a_newer_version = true\n").unwrap();
    let sources = Sources { machine_defaults: None, user, policy: Some(policy) };
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(error, None);
    assert_eq!(loaded.config.general.resize_delta, 42, "the user file applies");
    assert_eq!(loaded.locked_keys, vec!["general.focus_follows_mouse"]);
    assert!(
        loaded.warnings.iter().any(|w| w.path.ends_with("general.setting_of_a_newer_version")),
        "{:?}",
        loaded.warnings
    );
}

#[test]
fn review2_broken_policy_fails_closed() {
    let dir = tmp("failclosed");
    let user = dir.join("tessera.toml");
    let policy = dir.join("policy.toml");
    std::fs::write(&user, "[general]\nresize_delta = 42\nfocus_follows_mouse = true\n").unwrap();
    let sources = Sources { machine_defaults: None, user: user.clone(), policy: Some(policy.clone()) };
    // Invalid values: the keys the policy sets are locked to their defaults, the rest of the
    // user file applies.
    std::fs::write(&policy, "[general]\nfocus_follows_mouse = \"off\"\n").unwrap();
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    assert!(error.is_some(), "the broken policy is reported");
    assert_eq!(loaded.config.general.resize_delta, 42);
    assert_eq!(loaded.config.general.focus_follows_mouse, Config::default().general.focus_follows_mouse);
    assert_eq!(loaded.locked_keys, vec!["general.focus_follows_mouse"]);
    assert!(locked_setting_for(&Command::ToggleFocusFollowsMouse, &loaded.runtime_locked_keys()).is_some());
    // Not even TOML: everything is locked and the user file is not used.
    std::fs::write(&policy, "[general\nfocus_follows_mouse = false\n").unwrap();
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.is_some());
    assert!(loaded.all_settings_locked());
    assert_eq!(loaded.config.general.resize_delta, Config::default().general.resize_delta);
    assert!(locked_setting_for(&Command::ResizeDelta(10), &loaded.runtime_locked_keys()).is_some());
}

// ------------------------------------------------------------------------------------------------
// N10: symlinked configuration
// ------------------------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn review2_watcher_notices_a_symlinked_config() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    let dir = tmp("symlink");
    let dotfiles = dir.join("dotfiles");
    let config = dir.join("config");
    std::fs::create_dir_all(&dotfiles).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(dotfiles.join("tessera.toml"), "").unwrap();
    std::os::unix::fs::symlink(dotfiles.join("tessera.toml"), config.join("tessera.toml")).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&count);
    let watcher = tessera_config::watch::watch_files(&[config.join("tessera.toml")], move || {
        c.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    std::fs::write(config.join("tessera.toml"), "[general]\nresize_delta = 10\n").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while count.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(800));
    let n = count.load(Ordering::SeqCst);
    drop(watcher);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(n, 1, "the change of the linked file is noticed");
}

// ------------------------------------------------------------------------------------------------
// N3: duplicate application entries
// ------------------------------------------------------------------------------------------------

#[test]
fn review2_duplicate_app_entries_are_reported() {
    let cfg: Config =
        toml::from_str("[hotkeys.bindings.\"alt+h\"]\napps = { \"Code\" = \"pass\", \"code.exe\" = \"focus left\" }\n")
            .unwrap();
    let diagnostics = validate(&cfg);
    assert!(
        diagnostics.iter().any(|d| d.path.contains("alt+h") && d.severity == Severity::Error),
        "duplicate application entries must be reported: {diagnostics:?}"
    );
}

// ------------------------------------------------------------------------------------------------
// M3, N4, N5: whkd
// ------------------------------------------------------------------------------------------------

/// The example of whkd's README (github.com/LGUG2Z/whkd).
const WHKD_README: &str = r#".shell pwsh # can be one of cmd | pwsh | powershell
.pause alt + shift + p # can be any hotkey combo to toggle all other hotkeys on and off
.pause_hook echo "you can call whatever powershell command you want here"

# Specify different behaviour depending on the app
alt + n [
    # ProcessName as shown by `Get-Process`
    Firefox       : echo "hello firefox"

    # Spaces are fine, no quotes required
    Google Chrome : echo "hello chrome"
]

alt + q [
    # Default is a keyword which will apply to all apps
    Default       : komorebic close

    # Ignore is a keyword which will skip running the hotkey for the given process
    Google Chrome : Ignore
]

# focus windows with komorebi
alt + h : komorebic focus left
alt + j : komorebic focus down
alt + k : komorebic focus up
alt + l : komorebic focus right
"#;

/// whkd compares the names of application blocks with the file description of the focused
/// executable ("Google Chrome"); Tessera's `apps` entries match the description as well, and the
/// daemon reads it from the executable's version resource.
#[test]
fn review2_whkd_app_names_match_the_file_description() {
    let (cfg, report) = whkd(WHKD_README);
    let alt_q = &cfg.hotkeys.bindings["alt+q"];
    let chrome = FocusedApp::exe("chrome.exe").with_description(Some("Google Chrome"));
    assert_eq!(alt_q.for_focused(Some(chrome)), BindingAction::Pass, "alt+q does not close Chrome");
    assert_eq!(
        alt_q.for_focused(Some(FocusedApp::exe("notepad.exe").with_description(Some("Notepad")))),
        BindingAction::Run(&[Command::Close])
    );
    let alt_n = &cfg.hotkeys.bindings["alt+n"];
    let firefox = FocusedApp::exe("firefox.exe").with_description(Some("Firefox"));
    assert!(
        matches!(alt_n.for_focused(Some(firefox)), BindingAction::Run(c) if c[0].to_string().contains("hello firefox"))
    );
    // The one real difference (whkd swallowed the keys, Tessera passes them on) is reported.
    let flagged =
        report.entries.iter().any(|e| e.level != ReportLevel::Migrated && e.message.contains("Google Chrome"));
    assert!(flagged, "{}", report.to_markdown());
}

#[test]
fn review2_whkd_pause_hook_is_a_directive() {
    let (cfg, report) = whkd(".pause alt + shift + p\n.pause_hook echo \"paused\"\nalt + h : komorebic focus left\n");
    let md = report.to_markdown();
    assert!(!md.contains("_hook"), "'.pause_hook' must be reported as a directive, not as keys:\n{md}");
    assert!(md.contains("the pause hook"), "{md}");
    assert_eq!(cfg.hotkeys.bindings["alt+shift+p"].commands().len(), 2, "toggle-pause, then the hook");
}

#[test]
fn review2_whkd_wshell_shortcuts_keep_working() {
    let (cfg, report) =
        whkd(".shell pwsh\nalt + f : if ($wshell.AppActivate('Firefox') -eq $False) { start firefox }\n");
    let exec = cfg.hotkeys.bindings["alt+f"].commands()[0].to_string();
    let flagged = report.entries.iter().any(|e| e.level != ReportLevel::Migrated && e.message.contains("wshell"));
    assert!(exec.contains("wscript.shell") && flagged, "migrated to `{exec}`, report:\n{}", report.to_markdown());
}

/// komorebi's sample whkdrc migrates without skipped lines (regression of the reviewer's suite).
#[test]
fn review2_whkd_sample_migrates_completely() {
    let sample = ".shell pwsh\n\
        alt + o : taskkill /f /im whkd.exe; Start-Process whkd -WindowStyle hidden\n\
        alt + shift + o : komorebic reload-configuration\n\
        # alt + f : if ($wshell.AppActivate('Firefox') -eq $False) { start firefox }\n\
        alt + q : komorebic close\n\
        alt + shift + oem_4 : komorebic cycle-focus previous # oem_4 is [\n\
        alt + oem_1 : komorebic unstack # oem_1 is ;\n\
        alt + shift + return : komorebic promote\n\
        alt + shift + oem_minus : komorebic resize-axis vertical decrease\n";
    let (cfg, report) = whkd(sample);
    let skipped: Vec<&str> =
        report.entries.iter().filter(|e| e.level == ReportLevel::Skipped).map(|e| e.message.as_str()).collect();
    assert!(skipped.is_empty(), "{skipped:#?}");
    let b = &cfg.hotkeys.bindings;
    assert_eq!(b.len(), 6, "{}", report.to_markdown());
    assert_eq!(b["alt+shift+bracketleft"].commands()[0].to_string(), "cycle-focus previous");
    assert_eq!(b["alt+semicolon"].commands()[0].to_string(), "unstack");
    assert_eq!(b["alt+shift+enter"].commands()[0].to_string(), "promote");
    assert_eq!(b["alt+shift+minus"].commands()[0].to_string(), "resize-axis vertical decrease");
    assert!(errors(&cfg).is_empty(), "{:?}", errors(&cfg));
    let back: Config = toml::from_str(&cfg.to_minimal_toml().unwrap()).unwrap();
    assert_eq!(back.hotkeys, cfg.hotkeys);
}

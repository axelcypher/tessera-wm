//! Regression tests for the findings of the phase 2 review, attempt 3
//! (`docs/reviews/phase-2-attempt-3.md`), taken over from the reviewer's confirmation and
//! robustness tests (`review-tests/phase-2-attempt-3.rs`). The tests of the window manager itself
//! (workspaces, hot reload) are in `crates/daemon/src/manager/policy_tests.rs`, the CLI tests in
//! `crates/cli/tests/review_p2v3.rs`.
//!
//! Where a finding was fixed differently than the confirmation test assumed, the test checks the
//! fixed behaviour and says so. Tests that need root (files owned by root, `setpriv` to run as
//! `nobody`) are skipped otherwise.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command as Process;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use tessera_config::hotkey::{BindingAction, FocusedApp};
use tessera_config::migrate::{MigrationInput, MigrationReport, ReportLevel, migrate};
use tessera_config::{
    Config, LoadOptions, LoadedConfig, Severity, Sources, load_from_with, load_from_with_fallback, locked_setting_for,
    validate,
};
use tessera_core::Command;
use tessera_core::rules::RuleAction;

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

/// A fresh directory below the temp directory (mode 0755 on Unix).
fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-rv3-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    set_mode(&dir, 0o755);
    dir
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn cmd(text: &str) -> Command {
    Command::parse(text).unwrap_or_else(|e| panic!("{text}: {}", e.message))
}

fn unverified(sources: &Sources) -> Result<LoadedConfig, tessera_config::ConfigError> {
    load_from_with(sources, &LoadOptions::unverified())
}

fn policy_sources(dir: &Path, user: &str, policy: &str) -> Sources {
    let user_path = dir.join("tessera.toml");
    let policy_path = dir.join("policy.toml");
    std::fs::write(&user_path, user).unwrap();
    std::fs::write(&policy_path, policy).unwrap();
    Sources { machine_defaults: None, user: user_path, policy: Some(policy_path) }
}

/// Number of property test cases: `REVIEW3_CASES` or the given default.
fn cases(default: u32) -> u32 {
    std::env::var("REVIEW3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn whkd(text: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { whkdrc: Some(text.into()), ..MigrationInput::default() })
}

#[cfg(unix)]
unsafe extern "C" {
    fn getuid() -> u32;
}

/// Whether the tests that need root (and `setpriv` to drop privileges) can run.
#[cfg(unix)]
fn root_with_setpriv() -> bool {
    // SAFETY: getuid has no preconditions.
    let root = unsafe { getuid() } == 0;
    if !root || !Path::new("/usr/bin/setpriv").exists() {
        eprintln!("skipped: needs root and setpriv to create root-owned files and drop privileges");
        return false;
    }
    true
}

/// Runs one `#[ignore]`d test of this binary as `nobody` in a child process and returns whether it
/// passed and its output. The binary is copied to a directory `nobody` may read first (the
/// target directory may be private).
#[cfg(unix)]
fn run_inner_as_nobody(name: &str, dir: &Path) -> (bool, String) {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    set_mode(&bin, 0o755);
    let exe = bin.join("test-binary");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    set_mode(&exe, 0o755);
    let out = Process::new("/usr/bin/setpriv")
        .args(["--reuid=65534", "--regid=65534", "--clear-groups"])
        .arg(&exe)
        .args(["--exact", name, "--ignored", "--nocapture", "--test-threads=1"])
        .env("REVIEW3_DIR", dir)
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success() && text.contains("1 passed"), text)
}

// ------------------------------------------------------------------------------------------------
// M1: per-workspace values in the user file must not bypass locked global values
// ------------------------------------------------------------------------------------------------

/// The policy locks the global layout and paddings; the user's values for workspace 1 are not
/// used (with a warning each), exactly like the runtime commands that set them are refused.
#[test]
fn review3_workspace_values_in_the_user_file_respect_global_locks() {
    let dir = tmp("ws-bypass");
    let sources = policy_sources(
        &dir,
        "[[monitors]]\n[[monitors.workspaces]]\nname = \"1\"\nlayout = \"rows\"\ncontainer_padding = 40\nworkspace_padding = 33\n\
         layout_rules = [{ min_windows = 3, layout = \"bsp\" }]\ntiling = false\n",
        "[layout]\ndefault = \"columns\"\ncontainer_padding = 0\nworkspace_padding = 0\n",
    );
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let runtime = loaded.runtime_locked_keys();
    for text in ["container-padding 0 0 40", "workspace-padding 0 0 33", "workspace-layout 0 0 rows"] {
        assert!(locked_setting_for(&cmd(text), &runtime).is_some(), "{text} is refused");
    }
    let ws = &loaded.config.monitors[0].workspaces[0];
    assert_eq!(ws.name, "1");
    assert_eq!((ws.layout.as_ref(), ws.container_padding, ws.workspace_padding), (None, None, None));
    assert!(ws.layout_rules.is_empty(), "layout rules replace the locked default layout as well");
    assert!(!ws.tiling, "values that no global key provides are kept");
    for path in ["layout", "container_padding", "workspace_padding", "layout_rules"] {
        let path = format!("monitors[0].workspaces[0].{path}");
        assert!(
            loaded.warnings.iter().any(|w| w.path == path && w.message.contains("machine policy locks")),
            "{path} is reported: {:?}",
            loaded.warnings
        );
    }
}

/// The same for `general.default_workspaces`: the workspace lists of `[[monitors]]` are not used,
/// the rest of the monitor entry is.
#[test]
fn review3_monitors_in_the_user_file_respect_locked_default_workspaces() {
    let dir = tmp("ws-names");
    let sources = policy_sources(
        &dir,
        "[[monitors]]\nname = \"left\"\nworkspaces = [{ name = \"mine\" }]\n",
        "[general]\ndefault_workspaces = [\"corp-1\", \"corp-2\"]\n",
    );
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(locked_setting_for(&cmd("workspace-name 0 0 mine"), &loaded.runtime_locked_keys()).is_some());
    let monitor = &loaded.config.monitors[0];
    assert!(monitor.workspaces.is_empty(), "the monitor uses the policy's workspaces: {:?}", monitor.workspaces);
    assert_eq!(monitor.name.as_deref(), Some("left"));
    assert!(loaded.warnings.iter().any(|w| w.path == "monitors[0].workspaces"), "{:?}", loaded.warnings);
}

/// A policy that sets `[[monitors]]` itself replaces the user's monitors anyway; its own
/// per-workspace values are the administrator's choice and apply.
#[test]
fn review3_the_policys_own_workspace_values_apply() {
    let dir = tmp("ws-policy");
    let sources = policy_sources(
        &dir,
        "",
        "[layout]\ndefault = \"columns\"\n[[monitors]]\nworkspaces = [{ name = \"a\", layout = \"grid\" }]\n",
    );
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(loaded.config.monitors[0].workspaces[0].layout.is_some());
}

/// A broken policy that names the global keys locks the workspace values as well.
#[test]
fn review3_a_broken_policy_locks_workspace_values_too() {
    let dir = tmp("ws-broken");
    let sources = policy_sources(
        &dir,
        "[general]\nresize_delta = 42\n[[monitors]]\nworkspaces = [{ name = \"1\", container_padding = 40 }]\n",
        "[layout]\ncontainer_padding = \"none\"\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.is_some());
    assert_eq!(loaded.config.general.resize_delta, 42);
    assert_eq!(loaded.config.monitors[0].workspaces[0].container_padding, None);
}

// ------------------------------------------------------------------------------------------------
// M2: a protected policy that the user cannot read fails closed
// ------------------------------------------------------------------------------------------------

/// The machine directory is owned by root with mode 0700 (protected; nobody else can even look
/// into it); the loader runs as `nobody`. The policy cannot be checked, but only an administrator
/// can have put it there: every setting is locked.
#[cfg(unix)]
#[test]
fn review3_unreadable_protected_policy_fails_closed() {
    if !root_with_setpriv() {
        return;
    }
    let base = tmp("unreadable");
    let machine = base.join("machine");
    std::fs::create_dir_all(&machine).unwrap();
    std::fs::write(machine.join("policy.toml"), "[general]\nfocus_follows_mouse = false\n").unwrap();
    set_mode(&machine.join("policy.toml"), 0o600);
    set_mode(&machine, 0o700);
    std::fs::write(base.join("tessera.toml"), "[general]\nfocus_follows_mouse = true\n").unwrap();
    set_mode(&base.join("tessera.toml"), 0o644);
    let (passed, output) = run_inner_as_nobody("review3_inner_unreadable_policy", &base);
    let _ = std::fs::remove_dir_all(&base);
    assert!(passed, "inner test (run as nobody):\n{output}");
}

#[test]
#[ignore = "helper of review3_unreadable_protected_policy_fails_closed"]
fn review3_inner_unreadable_policy() {
    let base = PathBuf::from(std::env::var_os("REVIEW3_DIR").unwrap());
    let sources = Sources {
        machine_defaults: None,
        user: base.join("tessera.toml"),
        policy: Some(base.join("machine").join("policy.toml")),
    };
    let strict = load_from_with(&sources, &LoadOptions::default());
    println!("strict: {:?}", strict.as_ref().err());
    assert!(strict.is_err(), "strict loading reports the unreadable policy");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::default());
    println!("error: {error:?}");
    println!("locked: {:?}", loaded.locked_keys);
    let error = error.unwrap();
    assert!(error.contains("protected directory") && error.contains("all settings are locked"), "{error}");
    assert!(loaded.all_settings_locked());
    assert!(!loaded.config.general.focus_follows_mouse, "the user's value is not used");
}

/// A protected policy readable by users still applies normally (the handle based check).
#[cfg(unix)]
#[test]
fn review3_protected_readable_policy_applies() {
    // SAFETY: getuid has no preconditions.
    if unsafe { getuid() } != 0 {
        eprintln!("skipped: needs root (the machine directory must be owned by root)");
        return;
    }
    let dir = tmp("readable");
    let machine = dir.join("machine");
    std::fs::create_dir_all(&machine).unwrap();
    set_mode(&machine, 0o755);
    std::fs::write(machine.join("policy.toml"), "[general]\nresize_delta = 11\n").unwrap();
    set_mode(&machine.join("policy.toml"), 0o644);
    let sources =
        Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: Some(machine.join("policy.toml")) };
    let loaded = load_from_with(&sources, &LoadOptions::default()).unwrap();
    // A FIFO in its place is refused without blocking (it is opened non-blocking).
    std::fs::remove_file(machine.join("policy.toml")).unwrap();
    let fifo = Process::new("mkfifo").arg(machine.join("policy.toml")).status();
    let fifo_result = fifo.is_ok_and(|s| s.success()).then(|| load_from_with(&sources, &LoadOptions::default()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(loaded.config.general.resize_delta, 11);
    assert_eq!(loaded.locked_keys, vec!["general.resize_delta"]);
    if let Some(result) = fifo_result {
        assert!(result.is_err(), "a FIFO is not a regular file: {:?}", result.map(|l| l.config.general.resize_delta));
    }
}

/// Same setup: a machine directory that the user cannot look into must not switch off the hot
/// reload of the user file.
#[cfg(unix)]
#[test]
fn review3_unreadable_machine_directory_keeps_hot_reload_of_the_user_file() {
    if !root_with_setpriv() {
        return;
    }
    let base = tmp("unwatchable");
    let machine = base.join("machine");
    std::fs::create_dir_all(&machine).unwrap();
    set_mode(&machine, 0o700);
    std::fs::write(base.join("tessera.toml"), "").unwrap();
    set_mode(&base.join("tessera.toml"), 0o666);
    let (passed, output) = run_inner_as_nobody("review3_inner_unwatchable_machine_dir", &base);
    let _ = std::fs::remove_dir_all(&base);
    assert!(passed, "inner test (run as nobody):\n{output}");
}

#[test]
#[ignore = "helper of review3_unreadable_machine_directory_keeps_hot_reload_of_the_user_file"]
fn review3_inner_unwatchable_machine_dir() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let base = PathBuf::from(std::env::var_os("REVIEW3_DIR").unwrap());
    let files = [base.join("tessera.toml"), base.join("machine").join("policy.toml")];
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    let watcher = tessera_config::watch::watch_files(&files, move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    println!("watch_files: {:?}", watcher.as_ref().err());
    assert!(watcher.is_ok(), "the user file is not watched either");
    std::thread::sleep(Duration::from_millis(100));
    std::fs::write(&files[0], "[general]\nresize_delta = 10\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while changes.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(changes.load(Ordering::SeqCst), 1, "the change of the user file is noticed");
}

// ------------------------------------------------------------------------------------------------
// N1: a newly deployed policy that cannot be applied must be enforced at the hot reload
// ------------------------------------------------------------------------------------------------

/// The decision the daemon and the FX service take at a hot reload whose files cannot be applied:
/// the running configuration stays only while it already locks what the policy locks now.
#[test]
fn review3_locks_beyond_the_running_configuration() {
    let dir = tmp("beyond");
    let sources = policy_sources(&dir, "[general]\nresize_delta = 42\n", "[general]\nfocus_follows_mouse = \"no\"\n");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.is_some());
    let owned = |keys: &[&str]| keys.iter().map(|k| (*k).to_owned()).collect::<Vec<String>>();
    assert_eq!(loaded.locks_beyond(&[]), owned(&["general.focus_follows_mouse"]), "a running config without locks");
    assert!(loaded.locks_beyond(&owned(&["general.focus_follows_mouse"])).is_empty());
    assert!(loaded.locks_beyond(&owned(&["general"])).is_empty(), "a locked parent table covers the key");
    assert!(loaded.locks_beyond(&owned(&["*"])).is_empty());
    assert_eq!(
        loaded.locks_beyond(&owned(&["general.focus_follows_mouse_extra"])),
        owned(&["general.focus_follows_mouse"]),
        "only whole path segments match"
    );
}

// ------------------------------------------------------------------------------------------------
// N2: a conflict between policy and user file leaves out only the conflicting entries
// ------------------------------------------------------------------------------------------------

/// The policy binds `alt+r`, the user's mode is entered with `alt+r` (as in the default template).
/// Each file is valid, together they are not: only the user's mode is left out.
#[test]
fn review3_a_conflicting_policy_leaves_out_only_the_conflict() {
    let dir = tmp("conflict");
    let sources = policy_sources(
        &dir,
        "[general]\nresize_delta = 42\n[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\
         [hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\nh = \"resize-axis horizontal decrease\"\n",
        "[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n",
    );
    assert!(unverified(&sources).is_err(), "strict loading (and therefore `tesserac check`) reports the conflict");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    let error = error.unwrap();
    assert!(error.contains("conflict") && error.contains("hotkeys.modes.resize"), "{error}");
    assert_eq!(loaded.config.general.resize_delta, 42, "the rest of the user file applies");
    assert!(loaded.config.hotkeys.bindings.contains_key("alt+h"));
    assert_eq!(loaded.config.hotkeys.bindings["alt+r"].commands()[0], Command::Retile, "the policy applies");
    assert!(!loaded.config.hotkeys.modes.contains_key("resize"), "the conflicting mode is left out");
    assert_eq!(loaded.locked_keys, vec!["hotkeys.bindings.alt+r"]);
    assert!(loaded.warnings.iter().any(|w| w.path == "hotkeys.modes.resize"), "{:?}", loaded.warnings);
}

/// A conflict whose error points at the policy's part: the user's global binding collides with
/// the policy's mode. The user's `[hotkeys]` are left out, everything else applies.
#[test]
fn review3_a_conflict_in_the_policys_part_leaves_out_the_users_section() {
    let dir = tmp("conflict-policy-mode");
    let sources = policy_sources(
        &dir,
        "[general]\nresize_delta = 42\n[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n",
        "[hotkeys.modes.admin]\nenter = \"alt+r\"\n[hotkeys.modes.admin.bindings]\nh = \"focus left\"\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.unwrap().contains("conflict"));
    assert_eq!(loaded.config.general.resize_delta, 42);
    assert!(loaded.config.hotkeys.modes.contains_key("admin"));
    assert!(!loaded.config.hotkeys.bindings.contains_key("alt+r"));
}

/// A user file that is invalid on its own is still left out as a whole.
#[test]
fn review3_a_user_file_invalid_on_its_own_is_left_out() {
    let dir = tmp("invalid-alone");
    let sources = policy_sources(&dir, "[general]\nresize_delta = 42\n[layout]\ndefault = \"custom:missing\"\n", "");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.unwrap().contains("your configuration"));
    assert_eq!(loaded.config.general.resize_delta, Config::default().general.resize_delta);
}

// ------------------------------------------------------------------------------------------------
// N3: time of check / time of use of machine files
// ------------------------------------------------------------------------------------------------

/// The trust check and the read used to open the path separately. A directory link that is
/// switched between a protected and an unprotected directory made Tessera apply a file it never
/// checked. Now the file is checked through the handle it is read from, and the directory it
/// really is in is checked too.
#[cfg(unix)]
#[test]
fn review3_machine_file_is_read_from_the_place_it_was_checked() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // SAFETY: getuid has no preconditions.
    if unsafe { getuid() } != 0 {
        eprintln!("skipped: needs root (the trusted directory must be owned by root)");
        return;
    }
    let base = tmp("toctou");
    let trusted = base.join("trusted");
    let evil = base.join("evil");
    std::fs::create_dir_all(&trusted).unwrap();
    std::fs::create_dir_all(&evil).unwrap();
    std::fs::write(trusted.join("policy.toml"), "[general]\nresize_delta = 11\n").unwrap();
    set_mode(&trusted.join("policy.toml"), 0o644);
    // Both variants of a file in a world writable directory: writable by everybody, and owned by
    // root and read-only (e.g. moved there).
    std::fs::write(evil.join("policy.toml"), "[general]\nresize_delta = 99\n").unwrap();
    set_mode(&evil, 0o777);
    let link = base.join("machine");
    std::os::unix::fs::symlink(&trusted, &link).unwrap();
    let sources =
        Sources { machine_defaults: None, user: base.join("none.toml"), policy: Some(link.join("policy.toml")) };
    for evil_mode in [0o666, 0o644] {
        set_mode(&evil.join("policy.toml"), evil_mode);
        let stop = Arc::new(AtomicBool::new(false));
        let flipper = {
            let (stop, base, trusted, evil, link) =
                (Arc::clone(&stop), base.clone(), trusted.clone(), evil.clone(), link.clone());
            std::thread::spawn(move || {
                let mut i = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let target = if i.is_multiple_of(2) { &evil } else { &trusted };
                    let tmp_link = base.join(format!("link-{i}"));
                    let _ = std::os::unix::fs::symlink(target, &tmp_link);
                    let _ = std::fs::rename(&tmp_link, &link);
                    i += 1;
                }
            })
        };
        let (mut applied_unchecked, mut applied_trusted, mut rounds) = (0, 0, 0);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && applied_unchecked == 0 {
            rounds += 1;
            if let Ok(loaded) = load_from_with(&sources, &LoadOptions::default()) {
                match loaded.config.general.resize_delta {
                    99 => applied_unchecked += 1,
                    11 => applied_trusted += 1,
                    _ => {}
                }
            }
        }
        stop.store(true, Ordering::Relaxed);
        flipper.join().unwrap();
        assert_eq!(
            applied_unchecked, 0,
            "a file in a world writable directory (mode {evil_mode:o}) was applied as a protected machine file \
             ({rounds} rounds)"
        );
        assert!(applied_trusted > 0, "the protected file still applies ({rounds} rounds)");
    }
    let _ = std::fs::remove_dir_all(&base);
}

// ------------------------------------------------------------------------------------------------
// N4: an unknown key in a policy rule must not widen the rule
// ------------------------------------------------------------------------------------------------

/// A policy written for a newer version narrows a rule with a condition this version does not
/// know. The rule is left out with a warning (without the condition it would ignore every Chrome
/// window); the other rules apply.
#[test]
fn review3_unknown_condition_in_a_policy_rule_does_not_widen_the_rule() {
    let dir = tmp("rule-widened");
    let sources = policy_sources(
        &dir,
        "",
        "[[rules]]\nexe = \"chrome.exe\"\ntitle_v2 = { equals = \"Picture-in-Picture\" }\naction = \"ignore\"\n\
         [[rules]]\nexe = \"kiosk.exe\"\naction = \"float\"\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(error, None, "only a warning: {:?}", loaded.warnings);
    let widened: Vec<_> = loaded
        .config
        .rules
        .iter()
        .filter(|r| r.action == Some(RuleAction::Ignore) && r.title.is_none() && r.class.is_none())
        .collect();
    assert!(widened.is_empty(), "the rule would ignore every chrome.exe window: {widened:?}");
    assert_eq!(loaded.config.rules.len(), 1, "the other rule applies");
    assert_eq!(loaded.locked_keys, vec!["rules"]);
    assert!(
        loaded.warnings.iter().any(|w| w.path.ends_with("rules[0]") && w.message.contains("rules[0].title_v2")),
        "{:?}",
        loaded.warnings
    );
}

/// Inside a binding or another list, the whole value is left out and the policy keeps it locked.
#[test]
fn review3_unknown_keys_in_bindings_and_lists_lock_the_value() {
    let dir = tmp("entry-withheld");
    let sources = policy_sources(
        &dir,
        "[hotkeys.bindings]\n\"alt+q\" = \"minimize\"\n\"alt+w\" = \"retile\"\n\
         [[bar.overrides]]\nmonitors = [0]\nheight = 40\n",
        "[hotkeys.bindings.\"Alt + Q\"]\ndefault = \"close\"\nenabled = false\n\
         [[bar.overrides]]\nmonitors = [1]\nheight = 20\nwhen_docked = true\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(error, None, "{:?}", loaded.warnings);
    assert!(!loaded.config.hotkeys.bindings.contains_key("alt+q"), "neither the policy's nor the user's binding");
    assert!(loaded.config.hotkeys.bindings.contains_key("alt+w"));
    assert!(loaded.config.bar.overrides.is_empty(), "{:?}", loaded.config.bar.overrides);
    for key in ["hotkeys.bindings.alt+q", "bar.overrides"] {
        assert!(loaded.locked_keys.iter().any(|k| k == key), "{key} stays locked: {:?}", loaded.locked_keys);
    }
}

/// In machine defaults the same entries are left out (nothing is locked there).
#[test]
fn review3_unknown_keys_in_machine_default_entries() {
    let dir = tmp("defaults-entry");
    let defaults = dir.join("defaults.toml");
    std::fs::write(
        &defaults,
        "[[rules]]\nexe = \"a.exe\"\nfuture = 1\naction = \"ignore\"\n[[rules]]\nexe = \"b.exe\"\naction = \"float\"\n",
    )
    .unwrap();
    let sources = Sources { machine_defaults: Some(defaults), user: dir.join("none.toml"), policy: None };
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(loaded.config.rules.len(), 1);
    assert!(loaded.locked_keys.is_empty());
}

// ------------------------------------------------------------------------------------------------
// N5, N6: whkd
// ------------------------------------------------------------------------------------------------

/// A pause hook that pauses komorebi together with whkd (`komorebic toggle-pause`) is not run a
/// second time: the pause key toggles once.
#[test]
fn review3_whkd_pause_hook_with_toggle_pause_does_not_cancel_out() {
    let (cfg, report) =
        whkd(".pause alt + shift + p\n.pause_hook komorebic toggle-pause\nalt + h : komorebic focus left\n");
    let commands = cfg.hotkeys.bindings["alt+shift+p"].commands().to_vec();
    assert_eq!(commands, vec![Command::TogglePause], "{}", report.to_markdown());
    assert!(report.to_markdown().contains("not run a second time"), "{}", report.to_markdown());
    // Other hooks still run after toggle-pause.
    let (cfg, _) = whkd(".pause alt + shift + p\n.pause_hook komorebic retile\n");
    assert_eq!(cfg.hotkeys.bindings["alt+shift+p"].commands().to_vec(), vec![Command::TogglePause, Command::Retile]);
}

/// `Default : Ignore` swallowed the keys in every other application in whkd. Tessera passes them
/// on — reported like `<App> : Ignore`.
#[test]
fn review3_whkd_default_ignore_is_reported() {
    let (cfg, report) = whkd("alt + q [\n  Default : Ignore\n  Firefox : komorebic close\n]\n");
    let q = &cfg.hotkeys.bindings["alt+q"];
    assert_eq!(q.for_focused(Some(FocusedApp::exe("notepad.exe"))), BindingAction::Pass);
    let flagged = report
        .entries
        .iter()
        .any(|e| e.level != ReportLevel::Migrated && e.message.to_ascii_lowercase().contains("default"));
    assert!(flagged, "the behaviour change for all other applications is reported:\n{}", report.to_markdown());
}

// ------------------------------------------------------------------------------------------------
// Regression and robustness checks of the reviewer
// ------------------------------------------------------------------------------------------------

/// Keys this version does not know are found exactly, wherever they are: in tables, arrays of
/// tables, inline tables inside arrays, dotted keys, hotkey bindings (hand written
/// deserializer), modes and unknown top-level tables.
///
/// Changed with N4: a setting is simply dropped, but an unknown key inside a rule leaves out the
/// rule, and one inside a binding or another list (`[[monitors]]`) leaves out the whole value,
/// which stays locked. The expected configuration is the policy without the unknown keys and
/// without the entries they make unusable; the locked keys stay those of the complete policy.
#[test]
fn review3_unknown_keys_are_removed_exactly() {
    const SLOTS: usize = 13;
    /// Slots inside `[[monitors]]` (3–6), inside the rules (7, 8) and inside the binding (9).
    const MONITORS: u32 = 0b111_1000;
    const RULE_A: u32 = 1 << 7;
    const RULE_B: u32 = 1 << 8;
    const BINDING: u32 = 1 << 9;
    let text = |unknown: u32, left_out: u32| -> String {
        let u = |slot: usize| -> String {
            if unknown & (1 << slot) == 0 {
                return String::new();
            }
            match slot {
                // `name` is a known key elsewhere (workspaces, rules), not in [layout].
                1 => "name = \"x\"".to_owned(),
                2 => "future_dotted.inner = 1".to_owned(),
                6 => ", future_inline = 1".to_owned(),
                12 => "[future_section]\nx = 1".to_owned(),
                n => format!("future_{n} = {n}"),
            }
        };
        let mut out = format!(
            "[general]\nfocus_follows_mouse = false\n{}\n[layout]\ncontainer_padding = 3\n{}\n{}\n",
            u(0),
            u(1),
            u(2)
        );
        if left_out & MONITORS == 0 {
            out.push_str(&format!(
                "[[monitors]]\n{}\n[[monitors.workspaces]]\nname = \"a\"\n{}\n[[monitors.workspaces]]\nname = \"b\"\n{}\n\
                 [[monitors]]\nworkspaces = [{{ name = \"c\"{} }}]\n",
                u(3),
                u(4),
                u(5),
                u(6)
            ));
        }
        if left_out & RULE_A == 0 {
            out.push_str(&format!("[[rules]]\nexe = \"a.exe\"\naction = \"float\"\n{}\n", u(7)));
        }
        if left_out & RULE_B == 0 {
            out.push_str(&format!("[[rules]]\nexe = \"b.exe\"\naction = \"ignore\"\n{}\n", u(8)));
        }
        if left_out & BINDING == 0 {
            out.push_str(&format!("[hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\n{}\n", u(9)));
        }
        out.push_str(&format!(
            "[hotkeys.modes.resize]\nenter = \"alt+r\"\n{}\n[bar]\nheight = 30\n{}\n{}\n",
            u(10),
            u(11),
            u(12)
        ));
        out
    };
    let dir = tmp("unknown-keys");
    let policy = dir.join("policy.toml");
    let sources = Sources { machine_defaults: None, user: dir.join("none.toml"), policy: Some(policy.clone()) };
    std::fs::write(&policy, text(0, 0)).unwrap();
    let complete = unverified(&sources).unwrap();
    let mut locked_expected = complete.locked_keys.clone();
    locked_expected.sort();
    let mut failures = Vec::new();
    // Every single slot, all slots, and a sample of combinations.
    let masks: Vec<u32> = (0..SLOTS)
        .map(|s| 1u32 << s)
        .chain([(1u32 << SLOTS) - 1, 0b1010_1010_1010, 0b0101_0101_0101, 0b1_1100_0011_1001])
        .collect();
    for mask in masks {
        std::fs::write(&policy, text(0, mask)).unwrap();
        let expected = unverified(&sources).unwrap();
        std::fs::write(&policy, text(mask, 0)).unwrap();
        match unverified(&sources) {
            Ok(loaded) => {
                let unknown = loaded.warnings.iter().filter(|w| w.message.contains("not supported")).count();
                if loaded.config != expected.config || unknown != mask.count_ones() as usize {
                    failures.push(format!("mask {mask:#b}: {unknown} warnings {:?}", loaded.warnings));
                }
                let mut locked = loaded.locked_keys.clone();
                locked.sort();
                if locked != locked_expected {
                    failures.push(format!("mask {mask:#b}: locked {locked:?}"));
                }
            }
            Err(e) => failures.push(format!("mask {mask:#b}: {e}")),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The fallback never lets a user value through for a key the policy names, and keeps the user's
/// values for everything else (random policies with valid and invalid values).
#[test]
fn review3_fail_closed_property() {
    #[derive(Debug, Clone)]
    struct Case {
        /// Per key: not in the policy, a valid policy value, or an invalid one.
        policy: [Option<(bool, i64)>; 4],
        user: [i64; 4],
    }
    let key = |i: usize| {
        [
            "general.focus_follows_mouse",
            "general.mouse_follows_focus",
            "general.resize_delta",
            "layout.container_padding",
        ][i]
    };
    let value = |i: usize, v: i64| if i < 2 { (v % 2 == 0).to_string() } else { v.to_string() };
    let effective = |c: &Config, i: usize| match i {
        0 => i64::from(c.general.focus_follows_mouse),
        1 => i64::from(c.general.mouse_follows_focus),
        2 => i64::from(c.general.resize_delta),
        _ => i64::from(c.layout.container_padding),
    };
    let as_value = |i: usize, v: i64| if i < 2 { i64::from(v % 2 == 0) } else { v };
    let toml_of = |entries: &[(usize, String)]| {
        let mut general = String::from("[general]\n");
        let mut layout = String::from("[layout]\n");
        for (i, v) in entries {
            let line = format!("{} = {v}\n", key(*i).split('.').nth(1).unwrap());
            if *i < 3 { general.push_str(&line) } else { layout.push_str(&line) }
        }
        format!("{general}{layout}")
    };
    let dir = tmp("fail-closed-prop");
    let defaults = Config::default();
    let strategy = (
        proptest::array::uniform4(proptest::option::of((any::<bool>(), 1i64..60))),
        proptest::array::uniform4(1i64..60),
    )
        .prop_map(|(policy, user)| Case { policy, user });
    let mut runner =
        proptest::test_runner::TestRunner::new(ProptestConfig { cases: cases(200), ..ProptestConfig::default() });
    let result = runner.run(&strategy, |case| {
        let user: Vec<(usize, String)> = (0..4).map(|i| (i, value(i, case.user[i]))).collect();
        let policy: Vec<(usize, String)> = case
            .policy
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|(valid, v)| (i, if valid { value(i, v) } else { "\"bad\"".to_owned() })))
            .collect();
        let sources = policy_sources(&dir, &toml_of(&user), &toml_of(&policy));
        let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
        let broken = case.policy.iter().flatten().any(|(valid, _)| !valid);
        prop_assert_eq!(error.is_some(), broken);
        for i in 0..4 {
            let got = effective(&loaded.config, i);
            let expected = match case.policy[i] {
                None => as_value(i, case.user[i]),
                Some((_, v)) if !broken => as_value(i, v),
                Some(_) => effective(&defaults, i),
            };
            prop_assert_eq!(got, expected, "key {}", key(i));
            let locked = loaded.locked_keys.iter().any(|k| k == key(i));
            prop_assert_eq!(locked, case.policy[i].is_some(), "lock of {}", key(i));
        }
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&dir);
    result.unwrap();
}

/// Fuzzing of the fallback with policies and user files assembled from valid, unknown, invalid,
/// conflicting and broken fragments: it never panics, it reports an error exactly when strict
/// loading fails, its result equals the strict result when there is one, and it never gives a key
/// the policy sets a user value.
#[test]
fn review3_fallback_fuzz() {
    const FRAGMENTS: &[&str] = &[
        "[general]\nfocus_follows_mouse = false\n",
        "[general]\nresize_delta = 7\n",
        "[general]\nresize_delta = \"x\"\n",
        "[general]\nfuture = 1\n",
        "[layout]\ndefault = \"rows\"\n",
        "[layout]\ndefault = \"custom:missing\"\n",
        "[layout]\nfuture.inner = [1, 2]\n",
        "[[rules]]\nexe = \"a.exe\"\naction = \"float\"\n",
        "[[rules]]\naction = \"float\"\n",
        "[[rules]]\nexe = \"b.exe\"\naction = \"ignore\"\nfuture = true\n",
        "[[rules]]\nexe = { regex = \"(\" }\naction = \"float\"\n",
        "[hotkeys.bindings]\n\"alt+q\" = \"close\"\n",
        "[hotkeys.bindings]\n\"Alt + Q\" = \"minimize\"\n",
        "[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n",
        "[hotkeys.bindings.\"alt+w\"]\ndefault = \"close\"\napps = { \"Code\" = \"pass\", \"code.exe\" = \"retile\" }\n",
        "[hotkeys.modes.resize]\nenter = \"alt+r\"\n",
        "[[monitors]]\nworkspaces = [{ name = \"a\", future = 1 }]\n",
        "[[monitors]]\nworkspaces = [{ name = \"b\", container_padding = 9 }]\n",
        "[policy]\nappend = [\"rules\"]\n",
        "[future_section]\nx = 1\n",
        "[general\n",
        "\u{0}",
        "",
    ];
    let dir = tmp("fallback-fuzz");
    let pick = proptest::collection::vec(0..FRAGMENTS.len(), 0..6);
    let mut runner =
        proptest::test_runner::TestRunner::new(ProptestConfig { cases: cases(300), ..ProptestConfig::default() });
    let result = runner.run(&(pick.clone(), pick), |(policy, user)| {
        let text = |ids: &[usize]| ids.iter().map(|i| FRAGMENTS[*i]).collect::<String>();
        let sources = policy_sources(&dir, &text(&user), &text(&policy));
        let strict = unverified(&sources);
        let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
        prop_assert_eq!(error.is_some(), strict.is_err(), "error {:?} / strict {:?}", error, strict.as_ref().err());
        if let Ok(strict) = strict {
            prop_assert_eq!(&strict.config, &loaded.config);
        }
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&dir);
    result.unwrap();
}

/// A policy that is not even TOML locks everything and leaves out the user file; every command of
/// the command table that changes a setting is refused.
#[test]
fn review3_lock_all_refuses_every_setting_command() {
    let dir = tmp("lock-all");
    let sources = policy_sources(&dir, "[general]\nresize_delta = 42\n", "[general\n");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.unwrap().contains("all settings are locked"));
    assert!(loaded.all_settings_locked());
    assert_eq!(loaded.config.general.resize_delta, Config::default().general.resize_delta);
    for (text, refused) in [
        ("resize-delta 5", true),
        ("toggle-float-override", true),
        ("float-rule exe a.exe", true),
        ("named-workspace-tiling 1 disable", true),
        ("monitor-work-area-offset 0 1 1 1 1", true),
        ("focus left", false),
        ("toggle-pause", false),
        ("manage", false),
        ("clear-all-workspace-rules", false),
    ] {
        assert_eq!(locked_setting_for(&cmd(text), &loaded.runtime_locked_keys()).is_some(), refused, "{text}");
    }
}

/// Application entries: the executable wins over the description, the description is matched
/// case-insensitively, and two entries for the same application are an error.
#[test]
fn review3_application_entries_precedence() {
    let cfg: Config = toml::from_str(
        "[hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\napps = { \"Visual Studio Code\" = \"pass\", \"code\" = \"retile\" }\n",
    )
    .unwrap();
    let q = &cfg.hotkeys.bindings["alt+q"];
    let vscode = FocusedApp::exe("Code.exe").with_description(Some("Visual Studio Code"));
    assert_eq!(q.for_focused(Some(vscode)), BindingAction::Run(&[Command::Retile]));
    let insiders = FocusedApp::exe("Code - Insiders.exe").with_description(Some("visual studio code"));
    assert_eq!(q.for_focused(Some(insiders)), BindingAction::Pass);
    let bad: Config =
        toml::from_str("[hotkeys.bindings.\"alt+q\"]\napps = { \"Code\" = \"pass\", \"CODE.EXE\" = \"retile\" }\n")
            .unwrap();
    assert!(validate(&bad).iter().any(|d| d.severity == Severity::Error && d.message.contains("same application")));
}

/// The three tests of the attempt-2 reviewer that fail by design: the behaviour they check changed
/// on purpose (`!+_` migrates, a newer key is a warning, the daemon watches every source).
#[test]
fn review3_changed_by_design() {
    let (cfg, report) = migrate(&MigrationInput {
        ahk: Some("!+_::Komorebic(\"resize-axis vertical decrease\")\n".into()),
        ..MigrationInput::default()
    });
    assert_eq!(cfg.hotkeys.bindings["alt+shift+minus"].commands()[0].to_string(), "resize-axis vertical decrease");
    assert!(report.entries.iter().any(|e| e.level == ReportLevel::Approximated && e.message.contains("US keyboard")));
    let dir = tmp("watch-paths");
    let sources = Sources {
        machine_defaults: Some(dir.join("defaults.toml")),
        user: dir.join("tessera.toml"),
        policy: Some(dir.join("policy.toml")),
    };
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(loaded.watch_paths().len(), 3);
}

/// Performance (release: `cargo test --release -p tessera-config --test review_p2v3 -- --ignored
/// review3_perf --nocapture`).
#[test]
#[ignore = "performance measurement"]
fn review3_perf_unknown_keys_and_fallback() {
    let dir = tmp("perf");
    // A large policy with the maximum number of unknown keys (each one costs a parse).
    let mut policy = String::from("[general]\nfocus_follows_mouse = false\n");
    for i in 0..63 {
        policy.push_str(&format!("future_{i} = {i}\n"));
    }
    for i in 0..1000 {
        policy.push_str(&format!(
            "[[rules]]\nexe = \"app{i}.exe\"\ntitle = {{ regex = \"^Window {i} .*$\" }}\naction = \"float\"\n"
        ));
    }
    let mut user = String::new();
    for i in 0..600 {
        user.push_str(&format!("[[rules]]\nclass = {{ regex = \"^Class{i}[0-9]+$\" }}\naction = \"ignore\"\n"));
    }
    let sources = policy_sources(&dir, &user, &policy);
    let start = Instant::now();
    let loaded = unverified(&sources).unwrap();
    println!(
        "strict load, 63 unknown keys + 1000 rules, user 600 rules: {:?} ({} warnings)",
        start.elapsed(),
        loaded.warnings.len()
    );
    std::fs::write(sources.policy.as_ref().unwrap(), format!("{policy}[layout]\ndefault = \"custom:missing\"\n"))
        .unwrap();
    let start = Instant::now();
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    println!("fallback with a semantically broken policy: {:?} (locked {})", start.elapsed(), loaded.locked_keys.len());
    assert!(error.is_some());
    // A conflict between policy and user file (the user's mode collides with a policy binding).
    std::fs::write(sources.policy.as_ref().unwrap(), format!("{policy}[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n"))
        .unwrap();
    std::fs::write(&sources.user, format!("{user}[hotkeys.modes.resize]\nenter = \"alt+r\"\n")).unwrap();
    let start = Instant::now();
    let (_, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    println!("fallback with a conflict: {:?}", start.elapsed());
    assert!(error.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

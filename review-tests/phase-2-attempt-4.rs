//! Review of phase 2, attempt 4 (`docs/reviews/phase-2-attempt-4.md`): confirmation and
//! robustness tests of the reviewer.
//!
//! * `review4_finding_*` tests **fail** while the finding they confirm is open.
//! * The other `review4_*` tests are regression and robustness checks that pass.
//! * `review4_inner_*` tests are `#[ignore]`d helpers that the outer tests run in a child process
//!   as `nobody` (they need root and `/usr/bin/setpriv`; otherwise they are skipped).
//!
//! The file is not part of the workspace. To run it, add temporarily to
//! `crates/config/Cargo.toml` (proptest is already a dev-dependency there):
//!
//! ```toml
//! [[test]]
//! name = "review_p2v4"
//! path = "../../review-tests/phase-2-attempt-4.rs"
//! ```
//!
//! and run `cargo test -p tessera-config --test review_p2v4` (the timing test with
//! `-- --ignored review4_timing --nocapture`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use proptest::prelude::*;
use tessera_config::{LoadOptions, LoadedConfig, Sources, load_from_with, load_from_with_fallback, locked_setting_for};
use tessera_core::Command;

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-rv4-{}-{name}", std::process::id()));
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

fn write_sources(dir: &Path, defaults: Option<&str>, user: &str, policy: &str) -> Sources {
    let user_path = dir.join("tessera.toml");
    let policy_path = dir.join("policy.toml");
    std::fs::write(&user_path, user).unwrap();
    std::fs::write(&policy_path, policy).unwrap();
    let machine_defaults = defaults.map(|text| {
        let p = dir.join("defaults.toml");
        std::fs::write(&p, text).unwrap();
        p
    });
    Sources { machine_defaults, user: user_path, policy: Some(policy_path) }
}

fn unverified(sources: &Sources) -> Result<LoadedConfig, tessera_config::ConfigError> {
    load_from_with(sources, &LoadOptions::unverified())
}

#[cfg(unix)]
unsafe extern "C" {
    fn getuid() -> u32;
}

#[cfg(unix)]
fn root_with_setpriv() -> bool {
    // SAFETY: getuid has no preconditions.
    let root = unsafe { getuid() } == 0;
    if !root || !Path::new("/usr/bin/setpriv").exists() {
        eprintln!("skipped: needs root and setpriv");
        return false;
    }
    true
}

/// Runs one ignored test of this binary as `nobody` (binary copied to a readable place).
#[cfg(unix)]
fn run_inner_as_nobody(name: &str, dir: &Path) -> (bool, String) {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    set_mode(&bin, 0o755);
    let exe = bin.join("test-binary");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    set_mode(&exe, 0o755);
    let out = std::process::Command::new("/usr/bin/setpriv")
        .args(["--reuid=65534", "--regid=65534", "--clear-groups"])
        .arg(&exe)
        .args(["--exact", name, "--ignored", "--nocapture", "--test-threads=1"])
        .env("REVIEW4_DIR", dir)
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success() && text.contains("1 passed"), text)
}

// ------------------------------------------------------------------------------------------------
// M1 (attempt 3) residual: a policy that *appends* to `monitors` keeps the user's monitors, and
// their per-workspace values are not stripped
// ------------------------------------------------------------------------------------------------

/// `strip_workspace_overrides` returns early whenever the policy's locks touch `monitors`, also
/// when the policy only appends to it (`[policy] append = ["monitors"]`). Then the user's own
/// monitor entries survive the merge and their workspace values override the locked global
/// layout and paddings, while the runtime commands for the same values are refused.
#[test]
fn review4_finding_appended_monitors_keep_user_workspace_overrides() {
    let dir = tmp("append-monitors");
    let sources = write_sources(
        &dir,
        None,
        "[[monitors]]\nname = \"mine\"\n[[monitors.workspaces]]\nname = \"1\"\nlayout = \"rows\"\ncontainer_padding = 40\n",
        "[policy]\nappend = [\"monitors\"]\n\n[layout]\ndefault = \"columns\"\ncontainer_padding = 0\n\n\
         [[monitors]]\nname = \"corp\"\n",
    );
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let runtime = loaded.runtime_locked_keys();
    assert!(locked_setting_for(&cmd("workspace-layout 0 0 rows"), &runtime).is_some(), "runtime: refused");
    assert!(locked_setting_for(&cmd("container-padding 0 0 40"), &runtime).is_some(), "runtime: refused");
    let names: Vec<_> = loaded.config.monitors.iter().map(|m| m.name.clone()).collect();
    assert_eq!(names, vec![Some("mine".to_owned()), Some("corp".to_owned())], "the user's monitor is kept");
    let ws = &loaded.config.monitors[0].workspaces[0];
    assert_eq!(
        (ws.layout.is_some(), ws.container_padding),
        (false, None),
        "the user's workspace values override the locked layout.default / layout.container_padding: {ws:?}"
    );
}

// ------------------------------------------------------------------------------------------------
// M2 (attempt 3) residual: a machine directory whose own permissions users cannot read
// ------------------------------------------------------------------------------------------------

/// The Linux analogue of the common Windows way to hide a policy: restricting the *folder*
/// `C:\ProgramData\Tessera` to Administrators and SYSTEM (removing `Users` also removes their
/// `READ_CONTROL` on the folder). Here the parent of the machine directory is root 0700, so
/// `nobody` can neither read the policy nor the directory's permissions. `open_machine_file`
/// maps "directory permissions unknown" to `Refusal::Unprotected`: the policy is ignored and the
/// user's value applies (fail-open). Documented in configuration.md ("A directory whose own
/// permissions users cannot read ... is ignored"), but the README promises that a policy users
/// may not read fails closed.
#[cfg(unix)]
#[test]
fn review4_finding_hidden_machine_directory_fails_open() {
    if !root_with_setpriv() {
        return;
    }
    let base = tmp("hidden-dir");
    let hidden = base.join("hidden");
    let machine = hidden.join("Tessera");
    std::fs::create_dir_all(&machine).unwrap();
    std::fs::write(machine.join("policy.toml"), "[general]\nfocus_follows_mouse = false\n").unwrap();
    set_mode(&machine.join("policy.toml"), 0o644);
    set_mode(&machine, 0o755);
    set_mode(&hidden, 0o700);
    std::fs::write(base.join("tessera.toml"), "[general]\nfocus_follows_mouse = true\n").unwrap();
    set_mode(&base.join("tessera.toml"), 0o644);
    let (passed, output) = run_inner_as_nobody("review4_inner_hidden_machine_directory", &base);
    let _ = std::fs::remove_dir_all(&base);
    assert!(passed, "inner test (run as nobody):\n{output}");
}

#[test]
#[ignore = "helper of review4_finding_hidden_machine_directory_fails_open"]
fn review4_inner_hidden_machine_directory() {
    let base = PathBuf::from(std::env::var_os("REVIEW4_DIR").unwrap());
    let sources = Sources {
        machine_defaults: None,
        user: base.join("tessera.toml"),
        policy: Some(base.join("hidden").join("Tessera").join("policy.toml")),
    };
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::default());
    println!("error: {error:?}");
    println!("locked: {:?}", loaded.locked_keys);
    for w in &loaded.warnings {
        println!("warning: {w}");
    }
    assert!(
        loaded.all_settings_locked() && !loaded.config.general.focus_follows_mouse,
        "a policy users may not read fails closed"
    );
}

// ------------------------------------------------------------------------------------------------
// M1 fix: robustness of stripping workspace values
// ------------------------------------------------------------------------------------------------

/// Random subsets of locked global keys (in the policy, valid or broken) against random
/// per-workspace values in the machine defaults and the user file: no workspace value below the
/// policy survives for a locked global key, every other one is kept, nothing panics.
#[test]
fn review4_workspace_override_strip_property() {
    let cases = std::env::var("REVIEW4_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64);
    let dir = tmp("strip-prop");
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig { cases, ..ProptestConfig::default() });
    let strategy = (
        proptest::collection::vec(any::<bool>(), 4),
        any::<bool>(),
        proptest::collection::vec(any::<bool>(), 3),
        proptest::collection::vec(any::<bool>(), 3),
    );
    runner
        .run(&strategy, |(locks, broken, user_vals, defaults_vals)| {
            let mut policy = String::new();
            let mut layout = Vec::new();
            if locks[0] {
                layout.push("default = \"columns\"".to_owned());
            }
            if locks[1] {
                layout.push(if broken { "container_padding = \"x\"" } else { "container_padding = 1" }.to_owned());
            }
            if locks[2] {
                layout.push("workspace_padding = 2".to_owned());
            }
            if !layout.is_empty() {
                policy.push_str(&format!("[layout]\n{}\n", layout.join("\n")));
            }
            if locks[3] {
                policy.push_str("[general]\ndefault_workspaces = [\"corp\"]\n");
            }
            let ws = |vals: &[bool], name: &str| {
                let mut s = format!("[[monitors]]\n[[monitors.workspaces]]\nname = \"{name}\"\n");
                if vals[0] {
                    s.push_str("layout = \"rows\"\n");
                }
                if vals[1] {
                    s.push_str("container_padding = 40\n");
                }
                if vals[2] {
                    s.push_str("workspace_padding = 33\n");
                }
                s
            };
            let sources = write_sources(&dir, Some(&ws(&defaults_vals, "d")), &ws(&user_vals, "u"), &policy);
            let (loaded, _error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
            let monitors = &loaded.config.monitors;
            if locks[3] {
                prop_assert!(monitors.iter().all(|m| m.workspaces.is_empty()), "{monitors:?}");
                return Ok(());
            }
            prop_assert_eq!(monitors.len(), 1);
            let w = &monitors[0].workspaces[0];
            prop_assert_eq!(w.name.as_str(), "u");
            prop_assert_eq!(w.layout.is_some(), user_vals[0] && !locks[0], "layout {:?}", w);
            prop_assert_eq!(w.container_padding.is_some(), user_vals[1] && !locks[1], "cp {:?}", w);
            prop_assert_eq!(w.workspace_padding.is_some(), user_vals[2] && !locks[2], "wp {:?}", w);
            Ok(())
        })
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------------------------------------
// N2 fix: conflict resolution never weakens the policy
// ------------------------------------------------------------------------------------------------

/// Random user files (global bindings, modes, general values) against a policy that binds keys,
/// defines a mode and locks a value. Whatever conflicts arise: no panic, the policy's values and
/// bindings always apply, its keys are locked, and a user value the policy does not touch is
/// kept whenever the user file is used at all.
#[test]
fn review4_conflict_resolution_never_weakens_the_policy() {
    let cases = std::env::var("REVIEW4_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(96);
    let dir = tmp("conflict-prop");
    let keys = ["alt+r", "alt+t", "alt+y", "alt+u"];
    let policy = "[general]\nresize_delta = 7\n[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n\
                  [hotkeys.modes.admin]\nenter = \"alt+t\"\n[hotkeys.modes.admin.bindings]\nh = \"focus left\"\n";
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig { cases, ..ProptestConfig::default() });
    let strategy =
        (proptest::collection::vec(0usize..4, 0..3), proptest::option::of(0usize..4), any::<bool>(), any::<bool>());
    runner
        .run(&strategy, |(bindings, mode_enter, set_delta, set_ffm)| {
            let mut user = String::new();
            if set_delta || set_ffm {
                user.push_str("[general]\n");
                if set_delta {
                    user.push_str("resize_delta = 42\n");
                }
                if set_ffm {
                    user.push_str("focus_follows_mouse = true\n");
                }
            }
            let mut seen = std::collections::BTreeSet::new();
            let bindings: Vec<_> = bindings.into_iter().filter(|b| seen.insert(*b)).collect();
            if !bindings.is_empty() {
                user.push_str("[hotkeys.bindings]\n");
                for b in &bindings {
                    user.push_str(&format!("\"{}\" = \"focus right\"\n", keys[*b]));
                }
            }
            if let Some(e) = mode_enter
                && !bindings.contains(&e)
            {
                user.push_str(&format!(
                    "[hotkeys.modes.resize]\nenter = \"{}\"\n[hotkeys.modes.resize.bindings]\nh = \"retile\"\n",
                    keys[e]
                ));
            }
            let sources = write_sources(&dir, None, &user, policy);
            let strict_ok = unverified(&sources).is_ok();
            let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
            prop_assert_eq!(strict_ok, error.is_none(), "{:?}", error);
            let c = &loaded.config;
            prop_assert_eq!(c.general.resize_delta, 7, "policy value applies:\n{}", user);
            prop_assert_eq!(c.hotkeys.bindings["alt+r"].commands()[0].clone(), cmd("retile"));
            prop_assert!(c.hotkeys.modes.contains_key("admin"), "the policy's mode stays:\n{}", user);
            prop_assert!(loaded.locked_keys.iter().any(|k| k == "general.resize_delta"));
            if set_ffm {
                prop_assert!(c.general.focus_follows_mouse, "untouched user value is kept:\n{}\n{:?}", user, error);
            }
            Ok(())
        })
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The coarse step of the conflict resolution: a user binding that collides with the policy's
/// mode `enter` key costs the user every hotkey (the whole `[hotkeys]` section), although only
/// one binding conflicts. Documented ("or else the section"); recorded here as the current
/// behaviour.
#[test]
fn review4_conflict_with_the_policys_mode_drops_all_user_hotkeys() {
    let dir = tmp("conflict-coarse");
    let sources = write_sources(
        &dir,
        None,
        "[hotkeys.bindings]\n\"alt+t\" = \"retile\"\n\"alt+h\" = \"focus left\"\n\"alt+l\" = \"focus right\"\n",
        "[hotkeys.modes.admin]\nenter = \"alt+t\"\n[hotkeys.modes.admin.bindings]\nh = \"focus left\"\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.unwrap().contains("hotkeys"));
    assert!(!loaded.config.hotkeys.bindings.contains_key("alt+h"), "current behaviour: whole section left out");
}

// ------------------------------------------------------------------------------------------------
// N4 fix: unknown keys inside entries
// ------------------------------------------------------------------------------------------------

/// Unknown keys at several depths of a policy: the rule with the unknown key is left out (the
/// right one, also when several rules have unknown keys), a list element locks the whole list
/// to the value below the user file, a key in a mode binding locks that binding.
#[test]
fn review4_unknown_keys_inside_entries() {
    let dir = tmp("unknown-entries");
    let sources = write_sources(
        &dir,
        None,
        "[[rules]]\nexe = \"user.exe\"\naction = \"float\"\n\
         [[monitors]]\nname = \"mine\"\n",
        "[policy]\nappend = [\"rules\"]\n\
         [[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n\
         [[rules]]\nexe = \"b.exe\"\nfuture_condition = 1\naction = \"ignore\"\n\
         [[rules]]\nexe = \"c.exe\"\naction = \"ignore\"\n\
         [[rules]]\nexe = \"d.exe\"\nfuture_condition = 2\naction = \"ignore\"\n\
         [[monitors]]\nname = \"corp\"\nfuture_monitor_key = true\n\
         [hotkeys.modes.m]\nenter = \"alt+m\"\n[hotkeys.modes.m.bindings]\nh = { command = \"focus left\", future = 1 }\n\
         l = \"focus right\"\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.is_none(), "{error:?}");
    let exes: Vec<String> = loaded.config.rules.iter().map(|r| format!("{r:?}")).collect();
    let has = |exe: &str| exes.iter().any(|r| r.contains(exe));
    assert!(has("user.exe") && has("a.exe") && has("c.exe"), "{exes:?}");
    assert!(!has("b.exe") && !has("d.exe"), "rules with unknown keys are left out: {exes:?}");
    assert!(loaded.config.monitors.is_empty(), "monitors withheld, user's left out too: {:?}", loaded.config.monitors);
    assert!(loaded.locked_keys.iter().any(|k| k == "monitors"), "{:?}", loaded.locked_keys);
    let mode = &loaded.config.hotkeys.modes["m"];
    assert!(mode.bindings.contains_key("l"), "{:?}", mode.bindings.keys());
    assert!(!mode.bindings.contains_key("h"), "{:?}", mode.bindings.keys());
}

// ------------------------------------------------------------------------------------------------
// Timing of the fallback with a conflict (debug build; an indication only)
// ------------------------------------------------------------------------------------------------

#[test]
#[ignore = "timing"]
fn review4_timing_conflict_resolution() {
    let dir = tmp("timing");
    let mut user = String::from("[hotkeys.bindings]\n\"alt+t\" = \"retile\"\n");
    for i in 0..300 {
        user.push_str(&format!("[[rules]]\ntitle = \"^win{i}-[a-z]+\\\\d*$\"\naction = \"float\"\n"));
    }
    let policy = "[hotkeys.modes.admin]\nenter = \"alt+t\"\n[hotkeys.modes.admin.bindings]\nh = \"focus left\"\n";
    let sources = write_sources(&dir, None, &user, policy);
    let t = Instant::now();
    let strict = unverified(&sources);
    let strict_time = t.elapsed();
    let t = Instant::now();
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let fallback_time = t.elapsed();
    let _ = std::fs::remove_dir_all(&dir);
    println!("strict {strict_time:?} (ok: {}), fallback with conflict {fallback_time:?}", strict.is_ok());
    println!("rules kept: {}, error: {}", loaded.config.rules.len(), error.is_some());
}

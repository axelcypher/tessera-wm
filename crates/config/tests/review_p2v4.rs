//! Regression tests for the findings of `docs/reviews/phase-2-attempt-4.md` that were fixed
//! after the review (taken over from `review-tests/phase-2-attempt-4.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::{Path, PathBuf};

use tessera_config::{LoadOptions, LoadedConfig, Sources, load_from_with, locked_setting_for};
use tessera_core::Command;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-p2v4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn cmd(text: &str) -> Command {
    Command::parse(text).unwrap_or_else(|e| panic!("{text}: {}", e.message))
}

fn write_sources(dir: &Path, user: &str, policy: &str) -> Sources {
    let user_path = dir.join("tessera.toml");
    let policy_path = dir.join("policy.toml");
    std::fs::write(&user_path, user).unwrap();
    std::fs::write(&policy_path, policy).unwrap();
    Sources { machine_defaults: None, user: user_path, policy: Some(policy_path) }
}

fn unverified(sources: &Sources) -> Result<LoadedConfig, tessera_config::ConfigError> {
    load_from_with(sources, &LoadOptions::unverified())
}

/// V4-N1: a policy that only *appends* to `monitors` keeps the user's monitors; their workspace
/// values under locked global keys are stripped like everywhere else (the runtime commands for
/// the same values are refused, too).
#[test]
fn appended_monitors_do_not_keep_user_workspace_overrides() {
    let dir = tmp("append-monitors");
    let sources = write_sources(
        &dir,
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
    assert_eq!((ws.layout.is_some(), ws.container_padding), (false, None), "{ws:?}");
    assert!(
        loaded.warnings.iter().any(|w| w.path.contains("monitors[0].workspaces[0]")),
        "the stripped values are reported: {:?}",
        loaded.warnings
    );
}

/// A policy that *replaces* `monitors` keeps deciding the workspaces' values (unchanged).
#[test]
fn replaced_monitors_keep_the_policys_workspace_values() {
    let dir = tmp("replace-monitors");
    let sources = write_sources(
        &dir,
        "[[monitors]]\nname = \"mine\"\n",
        "[layout]\ndefault = \"columns\"\n\n[[monitors]]\nname = \"corp\"\n[[monitors.workspaces]]\nname = \"1\"\n\
         layout = \"rows\"\n",
    );
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let names: Vec<_> = loaded.config.monitors.iter().map(|m| m.name.clone()).collect();
    assert_eq!(names, vec![Some("corp".to_owned())]);
    assert!(loaded.config.monitors[0].workspaces[0].layout.is_some(), "the policy's own workspace value stays");
}

/// V4-N4: the hot reload of the bar (like the daemon and the FX service) keeps the running
/// configuration when the files cannot be applied completely, unless the machine policy now
/// locks more than the running configuration: then the fallback applies (fail closed).
#[test]
fn reload_applies_the_fallback_only_when_the_policy_locks_more() {
    let dir = tmp("reload");
    let sources =
        write_sources(&dir, "[general\nfocus_follows_mouse = true\n", "[general]\nfocus_follows_mouse = false\n");
    let options = LoadOptions::unverified();
    let (loaded, error) = tessera_config::load_from_with_fallback(&sources, &options);
    assert!(error.is_some(), "the user file is broken");
    let locks = loaded.runtime_locked_keys();
    assert!(!locks.is_empty());
    // The running configuration already has the policy's locks: keep it.
    assert!(loaded.clone().into_reload(error.clone(), &locks).is_err());
    // The policy was deployed while the program ran: apply what can be applied.
    let applied = loaded.into_reload(error, &[]).unwrap();
    assert!(!applied.config.general.focus_follows_mouse);
    // A configuration that loads completely is always applied.
    std::fs::write(&sources.user, "[general]\nfocus_follows_mouse = true\n").unwrap();
    let (loaded, error) = tessera_config::load_from_with_fallback(&sources, &options);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.is_none(), "{error:?}");
    assert!(loaded.into_reload(None, &locks).is_ok());
}

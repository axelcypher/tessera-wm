//! The machine policy in the manager: locked workspace values survive a restored session.
//!
//! A minimal desktop (one monitor, no windows) is enough here; the complete simulated desktop is
//! in `tests.rs`.

use std::io;
use std::path::{Path, PathBuf};

use tessera_config::{Config, Hotkey, LoadedConfig, Sources};
use tessera_core::{Command, Effect, Layout, MonitorInfo, Point, Rect, WindowId, WindowInfo, WmSettings};
use tokio::sync::broadcast;

use super::{Manager, Options};
use crate::hotkeys::KeyBinding;
use crate::platform::{Companion, Platform, TrayStatus};

/// One monitor and no windows.
struct EmptyDesktop;

impl Platform for EmptyDesktop {
    fn now_ms(&self) -> u64 {
        0
    }
    fn window_info(&mut self, _window: WindowId) -> Option<WindowInfo> {
        None
    }
    fn is_window(&mut self, _window: WindowId) -> bool {
        false
    }
    fn is_maximized(&mut self, _window: WindowId) -> bool {
        false
    }
    fn top_level_windows(&mut self) -> Vec<WindowId> {
        Vec::new()
    }
    fn foreground_window(&mut self) -> Option<WindowId> {
        None
    }
    fn monitors(&mut self) -> Vec<MonitorInfo> {
        vec![MonitorInfo {
            id: "MON0".into(),
            name: "Monitor".into(),
            serial: String::new(),
            rect: Rect::new(0, 0, 1920, 1080),
            work_area: Rect::new(0, 0, 1920, 1040),
            dpi: 96,
            primary: true,
        }]
    }
    fn cursor_position(&mut self) -> Point {
        Point::default()
    }
    fn elevated(&self) -> bool {
        false
    }
    fn configure(&mut self, _settings: &WmSettings) {}
    fn apply(&mut self, _effect: &Effect) {}
    fn set_hotkeys(&mut self, _hotkeys: Vec<KeyBinding>) {}
    fn pass_through(&mut self, _key: Hotkey) {}
    fn set_focus_follows_mouse(&mut self, _enabled: bool) {}
    fn set_watched_processes(&mut self, _pids: Vec<u32>) {}
    fn set_tray_status(&mut self, _status: &TrayStatus) {}
    fn notify(&mut self, _title: &str, _body: &str) {}
    fn exec(&mut self, _command_line: &str) -> io::Result<()> {
        Ok(())
    }
    fn open_path(&mut self, _path: &Path) {}
    fn spawn_companion(&mut self, _name: &str, _args: &[String]) -> io::Result<Box<dyn Companion>> {
        Err(io::Error::other("no companions in this test"))
    }
    fn quit(&mut self) {}
}

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn options(dir: &Path) -> Options {
    Options {
        config_path: Some(dir.join("tessera.toml")),
        session_file: dir.join("session.json"),
        recovery_file: dir.join("recovery.json"),
        quicksave_file: dir.join("quicksave.json"),
        restore_session: true,
        companions: false,
        hidden_mirror: std::sync::Arc::default(),
        stop: crate::msg::StopSignal::default(),
        community_cache: dir.join("community-rules.json"),
        community_updates: false,
        updates: None,
        credential_list: None,
    }
}

fn loaded(dir: &Path, locked_keys: &[&str]) -> LoadedConfig {
    let mut config = Config::default();
    config.layout.default = Layout::Bsp;
    LoadedConfig {
        config,
        path: dir.join("tessera.toml"),
        user_file_exists: false,
        files: Vec::new(),
        sources: Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: None },
        locked_keys: locked_keys.iter().map(|k| (*k).to_owned()).collect(),
        appended_keys: Vec::new(),
        warnings: Vec::new(),
    }
}

fn manager(dir: &Path, locked_keys: &[&str]) -> Manager<EmptyDesktop> {
    let (tx, _) = broadcast::channel(4);
    Manager::new(EmptyDesktop, loaded(dir, locked_keys), options(dir), tx, None).unwrap()
}

fn layout_of_first_workspace(m: &Manager<EmptyDesktop>) -> Layout {
    m.wm().snapshot().monitors[0].workspaces[0].layout.clone()
}

/// Runs a manager without locks that changes the layout and saves the session.
fn save_session_with_rows(dir: &Path) {
    let mut m = manager(dir, &[]);
    m.start();
    m.run_command(&tessera_core::Command::ChangeLayout(Layout::Rows)).unwrap();
    assert_eq!(layout_of_first_workspace(&m), Layout::Rows);
    m.shutdown();
    assert!(dir.join("session.json").exists());
}

#[test]
fn a_restored_session_does_not_override_locked_workspace_values() {
    let dir = Dir(std::env::temp_dir().join(format!("tessera-manager-policy-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).unwrap();

    save_session_with_rows(&dir.0);
    // Without a lock the session's layout comes back.
    let mut m = manager(&dir.0, &[]);
    m.start();
    assert_eq!(layout_of_first_workspace(&m), Layout::Rows);
    m.shutdown();

    // The policy locks the layout: the configured one applies, and changing it is refused.
    save_session_with_rows(&dir.0);
    let mut m = manager(&dir.0, &["layout.default"]);
    m.start();
    assert_eq!(layout_of_first_workspace(&m), Layout::Bsp);
    let refused = m.run_command(&tessera_core::Command::ChangeLayout(Layout::Rows)).unwrap_err();
    assert!(refused.contains("layout.default is locked"), "{refused}");
    m.shutdown();
}

// ------------------------------------------------------------------------------------------------
// Phase 2 review, attempt 3 (`docs/reviews/phase-2-attempt-3.md`), taken over from the reviewer's
// tests in `review-tests/phase-2-attempt-3.rs`.
// ------------------------------------------------------------------------------------------------

fn temp_dir(name: &str) -> Dir {
    let dir = Dir(std::env::temp_dir().join(format!("tessera-manager-policy-{}-{name}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).unwrap();
    dir
}

/// Loads `user` and `policy` (written to `dir`) like the daemon does, without verifying the
/// machine file's permissions.
fn load(dir: &Path, user: &str, policy: &str) -> LoadedConfig {
    std::fs::write(dir.join("tessera.toml"), user).unwrap();
    std::fs::write(dir.join("policy.toml"), policy).unwrap();
    let sources =
        Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: Some(dir.join("policy.toml")) };
    tessera_config::load_from_with(&sources, &tessera_config::LoadOptions::unverified()).unwrap()
}

fn manager_with(dir: &Path, loaded: LoadedConfig) -> Manager<EmptyDesktop> {
    let (tx, _) = broadcast::channel(4);
    Manager::new(EmptyDesktop, loaded, options(dir), tx, None).unwrap()
}

fn workspace_names(m: &Manager<EmptyDesktop>) -> Vec<String> {
    m.wm().snapshot().monitors[0].workspaces.iter().map(|w| w.name.clone()).collect()
}

fn command(text: &str) -> Command {
    Command::parse(text).unwrap()
}

/// M1: the policy locks the global layout and paddings; workspace values in the user file do not
/// override them (they used to, although the equivalent runtime commands are refused).
#[test]
fn workspace_values_in_the_user_file_do_not_bypass_global_locks() {
    let dir = temp_dir("ws-bypass");
    let loaded = load(
        &dir.0,
        "[[monitors]]\n[[monitors.workspaces]]\nname = \"1\"\nlayout = \"rows\"\ncontainer_padding = 40\nworkspace_padding = 33\n",
        "[layout]\ndefault = \"columns\"\ncontainer_padding = 0\nworkspace_padding = 0\n",
    );
    let mut m = manager_with(&dir.0, loaded);
    m.start();
    assert_eq!(layout_of_first_workspace(&m), Layout::Columns);
    for text in ["container-padding 0 0 40", "workspace-padding 0 0 33", "workspace-layout 0 0 rows"] {
        assert!(m.run_command(&command(text)).is_err(), "{text} is refused");
    }
    m.shutdown();
}

/// M1: a locked `general.default_workspaces` is not replaced by `[[monitors]]` of the user file,
/// nor by a restored session that has more workspaces.
#[test]
fn locked_default_workspaces_are_kept_by_the_file_and_the_session() {
    let dir = temp_dir("ws-names");
    // A session with an additional workspace, saved without a policy.
    let mut m = manager(&dir.0, &[]);
    m.start();
    m.run_command(&command("new-workspace extra")).unwrap();
    assert!(workspace_names(&m).contains(&"extra".to_owned()));
    m.shutdown();

    let loaded = load(
        &dir.0,
        "[[monitors]]\nworkspaces = [{ name = \"mine\" }]\n",
        "[general]\ndefault_workspaces = [\"corp-1\", \"corp-2\"]\n",
    );
    let mut m = manager_with(&dir.0, loaded);
    m.start();
    assert_eq!(workspace_names(&m), vec!["corp-1", "corp-2"], "the policy's workspaces");
    assert!(m.run_command(&command("workspace-name 0 0 mine")).is_err());
    m.shutdown();
}

/// N1: a policy deployed while the user is logged on that cannot be applied (a typo) is enforced
/// by the hot reload (fail closed), not only after a restart. Runs in a child process:
/// `TESSERA_MACHINE_HOME` (debug builds) relocates the machine files. In a release build the
/// child would read the machine's real policy instead of the test's (only read, nothing is
/// written), so the test runs in debug builds only.
#[test]
#[cfg_attr(not(debug_assertions), ignore = "TESSERA_MACHINE_HOME relocates the machine files in debug builds only")]
fn a_broken_policy_deployed_at_runtime_is_enforced_by_the_hot_reload() {
    let dir = temp_dir("reload");
    std::fs::create_dir_all(dir.0.join("machine")).unwrap();
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args(["--exact", "manager::policy_tests::inner_hot_reload", "--ignored", "--nocapture", "--test-threads=1"])
        .env("TESSERA_POLICY_TEST_DIR", &dir.0)
        .env("TESSERA_MACHINE_HOME", dir.0.join("machine"))
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("1 passed"), "inner test:\n{text}");
}

#[test]
#[ignore = "helper of a_broken_policy_deployed_at_runtime_is_enforced_by_the_hot_reload"]
fn inner_hot_reload() {
    let base = PathBuf::from(std::env::var_os("TESSERA_POLICY_TEST_DIR").unwrap());
    let user = base.join("tessera.toml");
    let policy = base.join("machine").join("policy.toml");
    std::fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
    let (loaded, error) = super::load_config(Some(&user));
    assert!(error.is_none() && loaded.locked_keys.is_empty());
    let mut m = manager_with(&base, loaded);
    m.start();
    assert!(m.run_command(&command("resize-delta 30")).is_ok());

    // The administrator deploys a policy with a typo while the user is logged on.
    std::fs::write(&policy, "[general]\nfocus_follows_mouse = \"no\"\n").unwrap();
    m.handle(crate::msg::Msg::ConfigChanged);
    assert!(m.run_command(&command("focus-follows-mouse enable")).is_err(), "locked right away");
    assert!(m.run_command(&command("resize-delta 30")).is_ok(), "other settings are not locked");

    // A typo in the user file alone keeps the running configuration (and its locks).
    std::fs::write(&user, "[general]\nresize_delta = \"wide\"\n").unwrap();
    m.handle(crate::msg::Msg::ConfigChanged);
    assert!(m.run_command(&command("focus-follows-mouse enable")).is_err());
    m.shutdown();
}

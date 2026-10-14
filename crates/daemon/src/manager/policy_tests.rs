//! The machine policy in the manager: locked workspace values survive a restored session.
//!
//! A minimal desktop (one monitor, no windows) is enough here; the complete simulated desktop is
//! in `tests.rs`.

use std::io;
use std::path::{Path, PathBuf};

use tessera_config::{Config, Hotkey, LoadedConfig, Sources};
use tessera_core::{Effect, Layout, MonitorInfo, Point, Rect, WindowId, WindowInfo, WmSettings};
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

//! The desktop icons in the manager: commands, auto-hide signals, pause, Explorer restarts,
//! crash recovery and the fallback when the opacity cannot be changed, against a fake platform
//! that records the looks it is asked for.

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};

use tessera_config::{Hotkey, LoadedConfig, Sources};
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use super::*;
use crate::desktop_icons::{IconsReport, Look};
use crate::hotkeys::KeyBinding;
use crate::msg::{IpcCall, Msg, RawEvent, RawKind};
use crate::platform::{Companion, Platform, TrayStatus};

const DESKTOP: WindowId = WindowId(0x10);
const APP: WindowId = WindowId(0x20);
const GAME: WindowId = WindowId(0x30);

#[derive(Default)]
struct Fake {
    now: Cell<u64>,
    /// The looks the manager asked for, in order.
    looks: Vec<Look>,
    /// `reset_desktop_icons` calls.
    resets: usize,
    tracking: bool,
    /// Explorer does not respond: the icons stay changed after a stop.
    hung: bool,
}

fn window(id: WindowId, class: &str, exe: &str) -> WindowInfo {
    WindowInfo {
        id,
        pid: 100,
        title: String::new(),
        class: class.into(),
        exe: exe.into(),
        path: format!("C:\\Windows\\{exe}"),
        rect: Rect::new(0, 0, 1920, 1080),
        flags: WindowFlags { visible: true, fullscreen: id == GAME, ..WindowFlags::default() },
        process_started: 1,
    }
}

impl Platform for Fake {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
    fn window_info(&mut self, w: WindowId) -> Option<WindowInfo> {
        match w {
            DESKTOP => Some(window(w, "Progman", "explorer.exe")),
            APP => Some(window(w, "AppClass", "app.exe")),
            GAME => Some(window(w, "GameClass", "game.exe")),
            _ => None,
        }
    }
    fn is_window(&mut self, w: WindowId) -> bool {
        [DESKTOP, APP, GAME].contains(&w)
    }
    fn is_maximized(&mut self, _w: WindowId) -> bool {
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
            name: "Monitor 0".into(),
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
    fn set_desktop_icons(&mut self, look: Look) {
        self.looks.push(look);
    }
    fn reset_desktop_icons(&mut self) {
        self.resets += 1;
    }
    fn desktop_icons_changed(&self) -> bool {
        self.hung
    }
    fn set_desktop_tracking(&mut self, enabled: bool) {
        self.tracking = enabled;
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-icons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn options(&self) -> Options {
        Options {
            config_path: Some(self.0.join("tessera.toml")),
            session_file: self.0.join("session.json"),
            recovery_file: self.0.join("recovery.json"),
            quicksave_file: self.0.join("quicksave.json"),
            restore_session: false,
            companions: false,
            hidden_mirror: std::sync::Arc::default(),
            stop: crate::msg::StopSignal::default(),
            community_cache: self.0.join("community-rules.json"),
            community_updates: false,
        }
    }

    /// A started manager with `[desktop_icons]` set to `icons`.
    fn manager(&self, icons: &str, locked: &[&str]) -> Manager<Fake> {
        let text = format!("[daemon]\nwatch_config = false\n[desktop_icons]\n{icons}");
        let config = tessera_config::parse_str(&text, "test").unwrap();
        let loaded = LoadedConfig {
            config,
            path: self.0.join("tessera.toml"),
            user_file_exists: false,
            files: Vec::new(),
            sources: Sources { machine_defaults: None, user: self.0.join("tessera.toml"), policy: None },
            locked_keys: locked.iter().map(|k| (*k).to_owned()).collect(),
            appended_keys: Vec::new(),
            warnings: Vec::new(),
        };
        let (tx, _) = broadcast::channel(16);
        let mut m = Manager::new(Fake::default(), loaded, self.options(), tx, None).unwrap();
        m.start();
        m
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn command(m: &mut Manager<Fake>, text: &str) -> Response {
    ipc(m, Request::Command { command: text.into() })
}

fn ipc(m: &mut Manager<Fake>, request: Request) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall { request, peer: tessera_ipc::Peer::unknown(), reply }));
    rx.try_recv().unwrap()
}

fn advance(m: &mut Manager<Fake>, ms: u64) {
    let target = m.platform.now.get() + ms;
    // Step through the timers like the main loop does.
    while let Some(at) = m.timers.next_deadline().filter(|at| *at <= target) {
        m.platform.now.set(at.max(m.platform.now.get()));
        m.fire_timers();
    }
    m.platform.now.set(target);
    m.fire_timers();
}

fn focus(m: &mut Manager<Fake>, w: WindowId) {
    m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: w }));
    m.flush();
}

fn last(m: &Manager<Fake>) -> Option<Look> {
    m.platform.looks.last().copied()
}

fn recorded(m: &Manager<Fake>) -> bool {
    assert!(m.writer.flush(Duration::from_secs(10)));
    store::load_json::<RecoveryState>(&m.options.recovery_file).unwrap().unwrap_or_default().desktop_icons
}

fn status(m: &mut Manager<Fake>) -> tessera_config::desktop_icons::DesktopIconsStatus {
    let Response::Json { value } = ipc(m, Request::DesktopIcons) else { panic!("expected json") };
    serde_json::from_value(value).unwrap()
}

#[test]
fn untouched_icons_are_left_alone() {
    let dir = Dir::new("untouched");
    let mut m = dir.manager("", &[]);
    m.handle(Msg::ShellRestarted);
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 10_000);
    focus(&mut m, DESKTOP);
    m.shutdown();
    assert!(m.platform.looks.is_empty(), "{:?}", m.platform.looks);
    assert!(!m.platform.tracking);
    assert!(!recorded(&m));
}

#[test]
fn hide_and_show_fade_and_the_stop_restores_the_icons() {
    let dir = Dir::new("commands");
    let mut m = dir.manager("fade = 0.2", &[]);
    let Response::Ok { message } = command(&mut m, "hide-desktop-icons") else { panic!("refused") };
    assert_eq!(message.as_deref(), Some("desktop icons hidden"));
    assert!(m.platform.looks.is_empty() && !recorded(&m), "the fade starts from where the icons are");
    advance(&mut m, 20);
    assert_eq!(m.platform.looks.len(), 1);
    assert!(recorded(&m), "listed for crash recovery with the first change");
    advance(&mut m, 180);
    assert_eq!(m.platform.looks.len(), 10, "{:?}", m.platform.looks);
    assert!(m.platform.looks[..9].iter().all(|l| l.visible && l.alpha < 255));
    assert_eq!(last(&m), Some(Look::HIDDEN));
    assert!(status(&mut m).hidden);
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 200);
    assert_eq!(last(&m), Some(Look::NORMAL));
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 100);
    assert!(last(&m).is_some_and(|l| l.visible && l.alpha < 255), "half way out");
    m.shutdown();
    assert_eq!(last(&m), Some(Look::NORMAL), "a clean stop gives the icons back");
    assert!(!recorded(&m), "and leaves nothing for the crash recovery");
}

#[test]
fn opacity_applies_at_start_and_a_hung_explorer_stays_listed() {
    let dir = Dir::new("opacity");
    let mut m = dir.manager("opacity = 40\nfade = 0", &[]);
    assert_eq!(m.platform.looks, [Look { visible: true, alpha: 102 }]);
    assert!(recorded(&m));
    m.platform.hung = true;
    m.shutdown();
    assert_eq!(last(&m), Some(Look::NORMAL));
    assert!(recorded(&m), "Explorer did not respond: the next start restores the icons");
}

#[test]
fn the_next_start_restores_icons_a_crashed_instance_changed() {
    let dir = Dir::new("crash");
    let m = dir.manager("hidden = true\nfade = 0", &[]);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    assert!(recorded(&m));
    drop(m); // crash: no stop

    let mut m = dir.manager("", &[]);
    assert_eq!(m.platform.resets, 1, "the icons are given their normal look back");
    assert!(m.platform.looks.is_empty(), "and left alone afterwards");
    m.shutdown();
    assert_eq!(last(&m), Some(Look::NORMAL));
    assert!(!recorded(&m));
    let m = dir.manager("", &[]);
    assert_eq!(m.platform.resets, 0, "nothing left to restore");
}

#[test]
fn an_opacity_failure_falls_back_to_visible_opaque_icons() {
    let dir = Dir::new("fallback");
    let mut m = dir.manager("opacity = 40\nfade = 0.2", &[]);
    advance(&mut m, 40);
    assert!(last(&m).is_some_and(|l| l.alpha < 255));
    m.handle(Msg::DesktopIcons(IconsReport::OpacityUnsupported("refused".into())));
    assert_eq!(last(&m), Some(Look::NORMAL), "visible and opaque at once");
    let count = m.platform.looks.len();
    advance(&mut m, 1000);
    assert_eq!(m.platform.looks.len(), count, "no more fade steps");
    let s = status(&mut m);
    assert!(!s.opacity_supported);
    assert_eq!(s.problem.as_deref(), Some("refused"));
    // Hiding still works, without a fade.
    command(&mut m, "hide-desktop-icons");
    assert_eq!(last(&m), Some(Look::HIDDEN));
    command(&mut m, "show-desktop-icons");
    assert_eq!(last(&m), Some(Look::NORMAL));
}

#[test]
fn auto_hide_follows_the_desktop_focus_and_the_mouse() {
    let dir = Dir::new("auto");
    let mut m = dir.manager("auto_hide = true\nauto_hide_delay = 1\nfade = 0", &[]);
    assert!(m.platform.tracking, "the mouse is watched over the desktop");
    assert!(m.platform.looks.is_empty());
    advance(&mut m, 1000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    // Win+D or a click: the desktop gets the focus.
    focus(&mut m, DESKTOP);
    assert_eq!(last(&m), Some(Look::NORMAL));
    advance(&mut m, 10_000);
    assert_eq!(last(&m), Some(Look::NORMAL), "kept while the desktop has the focus");
    focus(&mut m, APP);
    advance(&mut m, 999);
    assert_eq!(last(&m), Some(Look::NORMAL));
    advance(&mut m, 1);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    // The mouse moves onto the desktop.
    m.handle(Msg::DesktopPointer);
    assert_eq!(last(&m), Some(Look::NORMAL));
    // A fullscreen application covers the desktop: the mouse is not watched.
    focus(&mut m, GAME);
    assert!(!m.platform.tracking);
    focus(&mut m, APP);
    assert!(m.platform.tracking);
    m.handle(Msg::SessionLocked(true));
    assert!(!m.platform.tracking);
    m.handle(Msg::SessionLocked(false));
    assert!(m.platform.tracking);
    m.shutdown();
    assert!(!m.platform.tracking);
}

#[test]
fn a_pause_shows_the_icons() {
    let dir = Dir::new("pause");
    let mut m = dir.manager("hidden = true\nauto_hide = true\nfade = 0", &[]);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    command(&mut m, "toggle-pause");
    assert_eq!(last(&m), Some(Look::NORMAL));
    assert!(status(&mut m).paused);
    command(&mut m, "toggle-pause");
    assert_eq!(last(&m), Some(Look::HIDDEN));
}

#[test]
fn explorer_restarts_get_the_look_again() {
    let dir = Dir::new("restart");
    let mut m = dir.manager("opacity = 40\nfade = 0", &[]);
    assert_eq!(m.platform.looks.len(), 1);
    m.handle(Msg::ShellRestarted);
    assert_eq!(m.platform.looks.len(), 2, "at once");
    advance(&mut m, SHELL_SETTLE_MS);
    assert_eq!(m.platform.looks.len(), 3, "and once more when the shell settled");
    assert!(m.platform.looks.iter().all(|l| *l == Look { visible: true, alpha: 102 }));
    // The icon view is missing: tried again a few times.
    m.handle(Msg::DesktopIcons(IconsReport::NotFound));
    assert!(status(&mut m).problem.is_some());
    advance(&mut m, ICON_RETRY_MS);
    assert_eq!(m.platform.looks.len(), 4);
    m.handle(Msg::DesktopIcons(IconsReport::Found));
    assert!(status(&mut m).problem.is_none());
    advance(&mut m, 60_000);
    assert_eq!(m.platform.looks.len(), 4, "no more attempts once found");
    // Explorer may show its icon view again after display or setting changes.
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 1000);
    assert_eq!(m.platform.looks.len(), 5);
}

#[test]
fn the_policy_locks_the_commands() {
    let dir = Dir::new("policy");
    let mut m = dir.manager("", &["desktop_icons.hidden"]);
    let Response::Error { message } = command(&mut m, "hide-desktop-icons") else { panic!("not refused") };
    assert!(message.contains("desktop_icons.hidden"), "{message}");
    assert!(m.platform.looks.is_empty());
    assert!(status(&mut m).locked);
}

#[test]
fn a_reload_applies_the_new_settings() {
    let dir = Dir::new("reload");
    let mut m = dir.manager("fade = 0", &[]);
    command(&mut m, "hide-desktop-icons");
    std::fs::write(
        dir.0.join("tessera.toml"),
        "[daemon]\nwatch_config = false\n[desktop_icons]\nopacity = 60\nfade = 0\n",
    )
    .unwrap();
    m.reload().unwrap();
    assert_eq!(last(&m), Some(Look::HIDDEN), "the command's hiding stays");
    command(&mut m, "show-desktop-icons");
    assert_eq!(last(&m), Some(Look { visible: true, alpha: 153 }));
}

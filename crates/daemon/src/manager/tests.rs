//! Tests of the manager against a simulated desktop.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tessera_config::{Config, Hotkey, LoadedConfig};
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use super::*;
use crate::hotkeys::KeyBinding;
use crate::msg::{IpcCall, Msg, RawEvent, RawKind, TrayCommand};
use crate::platform::{Companion, Platform, TrayStatus};

#[derive(Debug, Clone)]
struct OsWindow {
    info: WindowInfo,
}

#[derive(Default)]
struct Desktop {
    now: Cell<u64>,
    windows: BTreeMap<WindowId, OsWindow>,
    /// Topmost first.
    z: Vec<WindowId>,
    foreground: Option<WindowId>,
    monitors: Vec<MonitorInfo>,
    cursor: Point,
    applied: Vec<Effect>,
    hotkeys: Vec<KeyBinding>,
    ffm: bool,
    watched: Vec<u32>,
    notified: Vec<(String, String)>,
    execs: Vec<String>,
    opened: Vec<PathBuf>,
    spawned: Vec<(String, Vec<String>)>,
    children: Vec<Arc<Mutex<Option<i32>>>>,
    spawn_fails: bool,
    quit: bool,
    tray: TrayStatus,
    /// Makes the next `window_info` call panic (simulates an internal error).
    explode: Arc<AtomicBool>,
}

struct FakeChild(Arc<Mutex<Option<i32>>>);

impl Companion for FakeChild {
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        Ok(*self.0.lock().unwrap())
    }
    fn kill(&mut self) {
        *self.0.lock().unwrap() = Some(-1);
    }
    fn id(&self) -> u32 {
        7
    }
}

impl Desktop {
    fn with_monitors(n: usize) -> Self {
        let monitors = (0..n)
            .map(|i| MonitorInfo {
                id: format!("MON{i}"),
                name: format!("Monitor {i}"),
                serial: String::new(),
                rect: Rect::new(i as i32 * 1920, 0, 1920, 1080),
                work_area: Rect::new(i as i32 * 1920, 0, 1920, 1040),
                dpi: 96,
                primary: i == 0,
            })
            .collect();
        Self { monitors, ..Self::default() }
    }

    fn add(&mut self, id: u64, exe: &str) -> WindowId {
        let w = WindowId(id);
        let info = WindowInfo {
            id: w,
            pid: id as u32 + 1000,
            title: format!("{exe} {id}"),
            class: "AppClass".into(),
            exe: exe.into(),
            path: format!("C:\\Apps\\{exe}"),
            rect: Rect::new(100, 100, 400, 300),
            flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
            process_started: id * 10,
        };
        self.windows.insert(w, OsWindow { info });
        self.z.insert(0, w);
        self.foreground = Some(w);
        w
    }

    fn info(&self, w: WindowId) -> Option<WindowInfo> {
        self.windows.get(&w).map(|o| o.info.clone())
    }

    fn visible(&self, w: WindowId) -> bool {
        self.windows.get(&w).is_some_and(|o| o.info.flags.visible && !o.info.flags.minimized)
    }
}

impl Platform for Desktop {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
    fn window_info(&mut self, window: WindowId) -> Option<WindowInfo> {
        assert!(!self.explode.swap(false, Ordering::SeqCst), "simulated internal error");
        self.info(window)
    }
    fn is_window(&mut self, window: WindowId) -> bool {
        self.windows.contains_key(&window)
    }
    fn is_maximized(&mut self, window: WindowId) -> bool {
        self.windows.get(&window).is_some_and(|o| o.info.flags.maximized)
    }
    fn top_level_windows(&mut self) -> Vec<WindowId> {
        self.z.clone()
    }
    fn foreground_window(&mut self) -> Option<WindowId> {
        self.foreground
    }
    fn monitors(&mut self) -> Vec<MonitorInfo> {
        self.monitors.clone()
    }
    fn cursor_position(&mut self) -> Point {
        self.cursor
    }
    fn elevated(&self) -> bool {
        false
    }
    fn configure(&mut self, _settings: &WmSettings) {}
    fn apply(&mut self, effect: &Effect) {
        self.applied.push(effect.clone());
        match *effect {
            Effect::Show(w) => {
                if let Some(o) = self.windows.get_mut(&w) {
                    o.info.flags.visible = true;
                    o.info.flags.minimized = false;
                }
            }
            Effect::Hide(w) => {
                if let Some(o) = self.windows.get_mut(&w) {
                    o.info.flags.visible = false;
                }
            }
            Effect::Position { window, rect, .. } => {
                if let Some(o) = self.windows.get_mut(&window) {
                    o.info.rect = rect;
                }
            }
            Effect::Focus { window, .. } => self.foreground = Some(window),
            Effect::Minimize(w) => {
                if let Some(o) = self.windows.get_mut(&w) {
                    o.info.flags.minimized = true;
                }
            }
            _ => {}
        }
    }
    fn set_hotkeys(&mut self, hotkeys: Vec<KeyBinding>) {
        self.hotkeys = hotkeys;
    }
    fn set_focus_follows_mouse(&mut self, enabled: bool) {
        self.ffm = enabled;
    }
    fn set_watched_processes(&mut self, pids: Vec<u32>) {
        self.watched = pids;
    }
    fn set_tray_status(&mut self, status: &TrayStatus) {
        self.tray = status.clone();
    }
    fn notify(&mut self, title: &str, body: &str) {
        self.notified.push((title.into(), body.into()));
    }
    fn exec(&mut self, command_line: &str) -> io::Result<()> {
        self.execs.push(command_line.into());
        Ok(())
    }
    fn open_path(&mut self, path: &Path) {
        self.opened.push(path.to_path_buf());
    }
    fn spawn_companion(&mut self, name: &str, args: &[String]) -> io::Result<Box<dyn Companion>> {
        if self.spawn_fails {
            return Err(io::Error::new(io::ErrorKind::NotFound, "missing"));
        }
        self.spawned.push((name.into(), args.to_vec()));
        let state = Arc::new(Mutex::new(None));
        self.children.push(Arc::clone(&state));
        Ok(Box::new(FakeChild(state)))
    }
    fn quit(&mut self) {
        self.quit = true;
    }
}

struct Env {
    dir: PathBuf,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-manager-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn options(&self) -> Options {
        Options {
            config_path: Some(self.dir.join("tessera.toml")),
            session_file: self.dir.join("session.json"),
            recovery_file: self.dir.join("recovery.json"),
            quicksave_file: self.dir.join("quicksave.json"),
            restore_session: true,
            companions: false,
            hidden_mirror: Arc::default(),
            stop: StopSignal::default(),
        }
    }

    fn write_config(&self, text: &str) {
        std::fs::write(self.dir.join("tessera.toml"), text).unwrap();
    }

    fn loaded(&self) -> LoadedConfig {
        let (loaded, error) = load_config(Some(&self.dir.join("tessera.toml")));
        assert!(error.is_none(), "{error:?}");
        loaded
    }

    fn manager(&self, desktop: Desktop) -> Manager<Desktop> {
        self.manager_with(desktop, self.options())
    }

    fn manager_with(&self, desktop: Desktop, options: Options) -> Manager<Desktop> {
        let (tx, _) = broadcast::channel(16);
        Manager::new(desktop, self.loaded(), options, tx, None).unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const BASE_CONFIG: &str = "[daemon]\nwatch_config = false\n[hotkeys]\nenabled = true\n[hotkeys.bindings]\n\"alt+1\" = \"focus-workspace 0\"\n\"alt+2\" = \"focus-workspace 1\"\n\"alt+shift+2\" = \"move-to-workspace 1\"\n";

fn ipc(m: &mut Manager<Desktop>, request: Request) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall { request, reply }));
    rx.try_recv().expect("the manager answers synchronously")
}

fn command(m: &mut Manager<Desktop>, text: &str) -> Response {
    ipc(m, Request::Command { command: text.into() })
}

fn raw(m: &mut Manager<Desktop>, kind: RawKind, w: WindowId) {
    m.handle(Msg::Raw(RawEvent { kind, window: w }));
    m.flush();
}

/// The recovery file as written so far.
fn recovery(m: &Manager<Desktop>) -> RecoveryState {
    assert!(m.writer.flush(Duration::from_secs(10)));
    store::load_json(&m.options.recovery_file).unwrap().unwrap_or_default()
}

fn ids(list: &[SessionWindow]) -> Vec<WindowId> {
    list.iter().map(|w| w.id).collect()
}

fn alpha_of(d: &Desktop, w: WindowId) -> Option<Option<u8>> {
    d.applied.iter().rev().find_map(|e| match e {
        Effect::SetAlpha { window, alpha } if *window == w => Some(*alpha),
        _ => None,
    })
}

fn advance(m: &mut Manager<Desktop>, ms: u64) {
    let now = m.platform.now.get() + ms;
    m.platform.now.set(now);
    m.fire_timers();
    m.flush();
}

#[test]
fn startup_manages_existing_windows_and_registers_hotkeys() {
    let env = Env::new("startup");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(a) && m.wm().is_managed(b));
    let ra = m.platform.windows[&a].info.rect;
    let rb = m.platform.windows[&b].info.rect;
    assert!(ra.width > 800 && rb.width > 800 && ra.x + ra.width <= 1920 && rb.x + rb.width <= 1920, "{ra:?} {rb:?}");
    assert_eq!(ra.intersection_area(&rb), 0);
    assert_eq!(m.platform.hotkeys.len(), 3);
    assert_eq!(m.platform.watched, vec![1001, 1002]);
    assert!(m.platform.tray.tooltip.starts_with("Tessera"));
    assert!(m.hidden().is_empty());
    assert!(m.platform.hotkeys.iter().all(|b| !b.repeat), "workspace switches do not repeat");
}

#[test]
fn workspace_switch_hides_and_persists_hidden_windows_immediately() {
    let env = Env::new("hidden");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+2".parse().unwrap()));
    m.flush();
    assert!(!m.platform.visible(a));
    assert!(m.hidden().contains(&a));
    let saved = recovery(&m);
    assert_eq!(ids(&saved.hidden), vec![a], "the crash recovery list is written without delay");
    assert_eq!(saved.hidden[0], SessionWindow::of(&m.platform.info(a).unwrap()), "with the window's identity");
    assert!(m.options.hidden_mirror.lock().unwrap().contains(&a));

    m.handle(Msg::Hotkey("alt+1".parse().unwrap()));
    m.flush();
    assert!(m.platform.visible(a));
    assert!(recovery(&m).hidden.is_empty());
}

#[test]
fn windows_hidden_by_a_crashed_instance_are_shown_again() {
    let env = Env::new("crash");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let lost = d.add(2, "b.exe");
    d.windows.get_mut(&lost).unwrap().info.flags.visible = false;
    let gone = SessionWindow { id: WindowId(999), exe: "c.exe".into(), pid: 5, process_started: 6 };
    let state = RecoveryState {
        version: RecoveryState::VERSION,
        hidden: vec![SessionWindow::of(&d.info(lost).unwrap()), gone],
        transparent: Vec::new(),
    };
    store::save_json(&env.dir.join("recovery.json"), &state).unwrap();
    let mut m = env.manager(d);
    m.start();
    assert!(m.platform.applied.contains(&Effect::Show(lost)));
    assert!(m.platform.visible(lost));
    assert!(m.wm().is_managed(a));
    assert!(recovery(&m).hidden.is_empty(), "recovered and vanished windows are dropped from the list");
}

#[test]
fn reused_handles_from_a_crashed_instance_are_left_alone() {
    // After a reboot (or once the application restarted) the handle of a window the crashed
    // instance hid belongs to another window: an invisible window of another program must stay
    // invisible and must not be tiled.
    let env = Env::new("reuse");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let foreign = d.add(2, "helper.exe");
    d.windows.get_mut(&foreign).unwrap().info.flags.visible = false;
    let old = SessionWindow { id: foreign, exe: "editor.exe".into(), pid: 4242, process_started: 1 };
    let same_exe_new_process = SessionWindow { id: a, exe: "a.exe".into(), pid: 1001, process_started: 99 };
    let state = RecoveryState {
        version: RecoveryState::VERSION,
        hidden: vec![old.clone(), same_exe_new_process],
        transparent: vec![old.clone()],
    };
    store::save_json(&env.dir.join("recovery.json"), &state).unwrap();
    // The session file of the crashed instance names the same handle as a hidden window.
    let session = SessionState {
        version: SessionState::VERSION,
        hidden: vec![foreign],
        windows: vec![old],
        ..SessionState::default()
    };
    store::save_json(&env.dir.join("session.json"), &session).unwrap();
    let mut m = env.manager(d);
    m.start();
    assert!(!m.platform.visible(foreign), "a foreign invisible window stays invisible");
    assert!(!m.wm().is_managed(foreign));
    assert!(!m.platform.applied.contains(&Effect::Show(foreign)));
    assert!(alpha_of(&m.platform, foreign).is_none(), "its opacity is not touched");
    assert!(!m.platform.applied.contains(&Effect::Show(a)), "a window of a restarted process is not 'recovered'");
    let saved = recovery(&m);
    assert!(saved.hidden.is_empty() && saved.transparent.is_empty(), "stale entries are dropped: {saved:?}");
}

#[test]
fn transparency_left_by_a_crashed_instance_is_reset() {
    let env = Env::new("alpha");
    env.write_config(&format!("{BASE_CONFIG}[transparency]\nenabled = true\nalpha = 200\n"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    // b has the focus, a is transparent.
    assert_eq!(alpha_of(&m.platform, a), Some(Some(200)));
    assert_eq!(ids(&recovery(&m).transparent), vec![a], "transparent windows are listed with their identity");

    // The process dies without cleaning up; a new instance starts.
    let Manager { platform: mut desktop, .. } = m;
    desktop.applied.clear();
    let mut m = env.manager(desktop);
    m.start();
    let first_alpha =
        m.platform.applied.iter().position(|e| matches!(e, Effect::SetAlpha { window, .. } if *window == a));
    assert_eq!(
        first_alpha.map(|i| m.platform.applied[i].clone()),
        Some(Effect::SetAlpha { window: a, alpha: None }),
        "the old transparency is reset before anything else"
    );
    assert_eq!(alpha_of(&m.platform, a), Some(Some(200)), "and then applied again by the new instance");
    assert_eq!(b, m.platform.foreground.unwrap());
}

#[test]
fn panic_recovery_resets_decorations_of_the_old_state_machine() {
    let env = Env::new("panic-alpha");
    env.write_config(&format!("{BASE_CONFIG}[transparency]\nenabled = true\nalpha = 200\n"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let explode = Arc::clone(&d.explode);
    let mut m = env.manager(d);
    m.start();
    // Focus a: b becomes transparent.
    m.platform.foreground = Some(a);
    raw(&mut m, RawKind::Foreground, a);
    assert_eq!(alpha_of(&m.platform, b), Some(Some(200)));
    // The user focuses b, and handling that notification fails.
    m.platform.foreground = Some(b);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    explode.store(true, Ordering::SeqCst);
    let result =
        catch_unwind(AssertUnwindSafe(|| m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: b }))));
    std::panic::set_hook(previous);
    assert!(result.is_err());
    m.recover_from_panic();
    assert!(m.stopping().is_none());
    assert_eq!(alpha_of(&m.platform, b), Some(None), "the focused window is opaque again");
    assert_eq!(alpha_of(&m.platform, a), Some(Some(200)));
}

#[test]
fn hotkey_conflicts_are_reported_once() {
    let env = Env::new("hotkey-errors");
    env.write_config(&format!(
        "{BASE_CONFIG}[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\n\"h\" = \"resize-axis horizontal decrease\"\n"
    ));
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let conflict = vec![("alt+1".parse::<Hotkey>().unwrap(), "in use".to_owned())];
    for _ in 0..4 {
        // Every time the base set is registered again (leaving a mode) the conflict is reported.
        m.handle(Msg::HotkeyErrors(conflict.clone()));
    }
    assert_eq!(m.platform.notified.len(), 1, "{:?}", m.platform.notified);
    let other = vec![("alt+2".parse::<Hotkey>().unwrap(), "in use".to_owned())];
    m.handle(Msg::HotkeyErrors([conflict.clone(), other].concat()));
    assert_eq!(m.platform.notified.len(), 2);
    assert!(m.platform.notified[1].1.contains("alt+2") && !m.platform.notified[1].1.contains("alt+1"));
    // A changed configuration reports the conflicts again.
    env.write_config(&format!("{BASE_CONFIG}\"alt+3\" = \"focus-workspace 2\"\n"));
    m.handle(Msg::ConfigChanged);
    m.handle(Msg::HotkeyErrors(conflict));
    assert_eq!(m.platform.notified.len(), 3);
}

#[test]
fn a_stop_signal_overtakes_queued_messages() {
    let env = Env::new("stop-signal");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+2".parse().unwrap()));
    m.flush();
    assert!(!m.platform.visible(a));
    let (tx, rx) = crossbeam_channel::unbounded();
    for _ in 0..1_000 {
        tx.send(Msg::Raw(RawEvent { kind: RawKind::NameChanged, window: a })).unwrap();
    }
    m.options.stop.request("session end");
    tx.send(Msg::Shutdown("session end")).unwrap();
    let mirror = Arc::clone(&m.options.hidden_mirror);
    let exit = m.run(&rx);
    assert_eq!(exit, Exit::Stopped("session end"));
    assert!(rx.len() > 900, "queued notifications were skipped, {} left", rx.len());
    assert!(mirror.lock().unwrap().is_empty(), "hidden windows were restored");
}

#[test]
fn session_survives_a_restart() {
    let env = Env::new("session");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    // b goes to workspace 2, a stays on workspace 1.
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    assert!(matches!(command(&mut m, "send-to-workspace 1"), Response::Ok { .. }));
    m.flush();
    assert!(!m.platform.visible(b));
    m.stopping = Some(Exit::Stopped("test"));
    m.shutdown();
    assert!(m.platform.visible(b), "shutdown shows every hidden window");
    assert!(m.platform.quit);
    assert!(m.platform.hotkeys.is_empty());

    // A new instance restores the arrangement: b is hidden again on workspace 2.
    let Manager { platform: mut desktop, .. } = m;
    desktop.applied.clear();
    desktop.quit = false;
    let mut m = env.manager(desktop);
    m.start();
    let snapshot = m.wm().snapshot();
    let ws = &snapshot.monitors[0].workspaces;
    assert_eq!(ws[0].containers.iter().flat_map(|c| &c.windows).map(|w| w.id).collect::<Vec<_>>(), vec![a]);
    assert_eq!(ws[1].containers.iter().flat_map(|c| &c.windows).map(|w| w.id).collect::<Vec<_>>(), vec![b]);
    assert!(!m.platform.visible(b));
}

#[test]
fn clean_start_ignores_the_session() {
    let env = Env::new("clean");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    command(&mut m, "send-to-workspace 1");
    m.flush();
    m.shutdown();
    let Manager { platform: desktop, .. } = m;
    let mut options = env.options();
    options.restore_session = false;
    let mut m = env.manager_with(desktop, options);
    m.start();
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[0].workspaces[0].window_count(), 2, "{b} is tiled on the first workspace");
}

#[test]
fn raw_events_are_translated_with_current_information() {
    let env = Env::new("raw");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let a = m.platform.add(1, "a.exe");
    raw(&mut m, RawKind::Shown, a);
    assert!(m.wm().is_managed(a));

    // A stale show notification of a window that is hidden again is ignored.
    let b = m.platform.add(2, "b.exe");
    m.platform.windows.get_mut(&b).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Shown, b);
    assert!(!m.wm().is_managed(b));

    // Hide notifications of unmanaged windows are not even queried.
    m.platform.explode.store(true, Ordering::SeqCst);
    raw(&mut m, RawKind::Hidden, b);
    raw(&mut m, RawKind::Cloaked, b);
    assert!(m.platform.explode.swap(false, Ordering::SeqCst), "window_info was not called");

    // Native maximize via the title bar is noticed through location changes.
    m.platform.windows.get_mut(&a).unwrap().info.flags.maximized = true;
    raw(&mut m, RawKind::LocationChanged, a);
    assert!(m.wm().window_info(a).unwrap().flags.maximized);

    // Destroy unmanages; the watched process list follows.
    m.platform.windows.remove(&a);
    raw(&mut m, RawKind::Destroyed, a);
    assert!(!m.wm().is_managed(a));
    assert!(m.platform.watched.is_empty());
}

#[test]
fn drag_end_uses_the_cursor_position() {
    let env = Env::new("drag");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::MoveSizeStart, a);
    // Location changes during the drag are not inspected.
    m.platform.windows.get_mut(&a).unwrap().info.flags.maximized = true;
    raw(&mut m, RawKind::LocationChanged, a);
    assert!(!m.wm().window_info(a).unwrap().flags.maximized);
    m.platform.windows.get_mut(&a).unwrap().info.flags.maximized = false;
    m.platform.windows.get_mut(&a).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    raw(&mut m, RawKind::MoveSizeEnd, a);
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "dropped on the second monitor");
}

#[test]
fn ipc_commands_queries_and_errors() {
    let env = Env::new("ipc");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(ipc(&mut m, Request::Ping), Response::Pong { .. }));
    let Response::State { state } = ipc(&mut m, Request::State) else { panic!("expected state") };
    assert_eq!(state.monitors.len(), 1);
    assert!(matches!(ipc(&mut m, Request::Query { what: "focused-workspace-index".into() }), Response::Text { .. }));
    assert!(matches!(command(&mut m, "focus-workspace 9"), Response::Error { .. }));
    let Response::Error { message } = command(&mut m, "fokus left") else { panic!("expected error") };
    assert!(message.contains("focus"), "suggests the right command: {message}");
    assert!(matches!(command(&mut m, "toggle-pause"), Response::Ok { .. }));
    assert!(m.platform.tray.paused);
    command(&mut m, "toggle-pause");
    assert!(!m.platform.tray.paused);
    command(&mut m, "toggle-focus-follows-mouse");
    assert!(m.platform.ffm);
    assert!(matches!(command(&mut m, "exec notepad.exe"), Response::Ok { .. }));
    assert_eq!(m.platform.execs, vec!["notepad.exe".to_owned()]);
    assert!(matches!(command(&mut m, "stop"), Response::Ok { .. }));
    assert_eq!(m.stopping(), Some(&Exit::Stopped("stop command")));
}

#[test]
fn quick_save_and_load_roundtrip() {
    let env = Env::new("quicksave");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(command(&mut m, "quick-load"), Response::Error { .. }), "nothing saved yet");
    command(&mut m, "change-layout columns");
    assert!(matches!(command(&mut m, "quick-save"), Response::Ok { message: Some(_) }));
    command(&mut m, "change-layout rows");
    command(&mut m, "quick-load");
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[0].workspaces[0].layout, tessera_core::Layout::Columns);
    let path = env.dir.join("custom.json");
    assert!(matches!(command(&mut m, &format!("save \"{}\"", path.display())), Response::Ok { .. }));
    assert!(path.exists());
}

#[test]
fn hotkey_modes_reregister_keys() {
    let env = Env::new("modes");
    env.write_config(&format!(
        "{BASE_CONFIG}[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\n\"h\" = \"resize-axis horizontal decrease\"\n"
    ));
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    assert_eq!(m.platform.hotkeys.len(), 4);
    m.handle(Msg::Hotkey("alt+r".parse().unwrap()));
    let mut expected: Vec<KeyBinding> = [("h", true), ("enter", false), ("escape", false)]
        .iter()
        .map(|(k, repeat)| KeyBinding { key: k.parse().unwrap(), repeat: *repeat })
        .collect();
    expected.sort();
    assert_eq!(m.platform.hotkeys, expected, "resizing repeats while the key is held");
    assert!(m.platform.tray.tooltip.contains("[resize]"));
    m.handle(Msg::SessionLocked(true));
    assert_eq!(m.platform.hotkeys.len(), 4, "locking the session leaves the mode");
}

#[test]
fn reload_applies_valid_and_rejects_invalid_configuration() {
    let env = Env::new("reload");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    env.write_config(&format!("{BASE_CONFIG}\"alt+3\" = \"focus-workspace 2\"\n"));
    m.handle(Msg::ConfigChanged);
    assert_eq!(m.platform.hotkeys.len(), 4);

    env.write_config("[layout]\ncontainer_padding = \"wide\"\n");
    m.handle(Msg::ConfigChanged);
    assert_eq!(m.platform.hotkeys.len(), 4, "the previous configuration stays active");
    assert_eq!(m.platform.notified.len(), 1);
    assert!(m.platform.notified[0].0.contains("configuration"));

    m.handle(Msg::Tray(TrayCommand::Reload));
    assert_eq!(m.platform.notified.len(), 2);
    let Response::Error { .. } = command(&mut m, "reload-configuration") else { panic!("expected an error") };
}

#[test]
fn display_changes_are_debounced() {
    let env = Env::new("display");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    // Window on the second monitor.
    command(&mut m, "move-to-monitor 1");
    m.flush();
    m.platform.monitors.truncate(1);
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 200);
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 400);
    assert_eq!(m.wm().monitors().len(), 2, "still debouncing");
    advance(&mut m, 200);
    assert_eq!(m.wm().monitors().len(), 1);
    assert!(m.wm().is_managed(a), "the window moved to the remaining monitor");
}

#[test]
fn prune_removes_windows_that_vanished_silently() {
    let env = Env::new("prune");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.windows.remove(&a);
    advance(&mut m, MAINTENANCE_INTERVAL_MS);
    assert!(!m.wm().is_managed(a));
}

#[test]
fn companions_are_supervised() {
    let env = Env::new("companions");
    env.write_config(&format!(
        "{BASE_CONFIG}[bar]\nenabled = true\n[wallpaper]\nenabled = false\n[rgb]\nenabled = false\n"
    ));
    let mut options = env.options();
    options.companions = true;
    let mut m = env.manager_with(Desktop::with_monitors(1), options);
    m.start();
    assert_eq!(m.platform.spawned.len(), 1, "only the bar is wanted");
    let (name, args) = m.platform.spawned[0].clone();
    assert_eq!(name, "tessera-bar");
    assert_eq!(args[0], "--parent-pid");
    assert!(args.contains(&"--config".to_owned()));

    // Nothing polls the running companion.
    assert!(!m.timers.is_pending(&TimerKey::Companions));

    // Crash → restart after the backoff.
    *m.platform.children[0].lock().unwrap() = Some(1);
    m.handle(Msg::CompanionExited);
    assert_eq!(m.platform.spawned.len(), 1);
    advance(&mut m, 999);
    assert_eq!(m.platform.spawned.len(), 1);
    advance(&mut m, 1);
    assert_eq!(m.platform.spawned.len(), 2, "restarted");

    // Clean exit → stays stopped.
    *m.platform.children[1].lock().unwrap() = Some(0);
    m.handle(Msg::CompanionExited);
    advance(&mut m, 120_000);
    assert_eq!(m.platform.spawned.len(), 2);

    // A lost exit notification is noticed by the maintenance check.
    m.handle(Msg::Tray(TrayCommand::RestartCompanions));
    assert_eq!(m.platform.spawned.len(), 3);
    *m.platform.children[2].lock().unwrap() = Some(1);
    advance(&mut m, MAINTENANCE_INTERVAL_MS);
    advance(&mut m, 1_000);
    assert_eq!(m.platform.spawned.len(), 4, "restarted without a notification");
}

#[test]
fn tray_commands() {
    let env = Env::new("tray");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    std::fs::remove_file(env.dir.join("tessera.toml")).unwrap();
    m.handle(Msg::Tray(TrayCommand::OpenConfig));
    assert!(env.dir.join("tessera.toml").exists(), "a commented default configuration is created");
    assert_eq!(m.platform.opened, vec![env.dir.join("tessera.toml")]);
    m.handle(Msg::Tray(TrayCommand::TogglePause));
    assert!(m.platform.tray.paused);
    m.handle(Msg::Tray(TrayCommand::OpenSettings));
    assert_eq!(m.platform.spawned[0].0, "tessera-settings");
    m.handle(Msg::Tray(TrayCommand::Quit));
    assert!(m.stopping().is_some());
}

#[test]
fn notifications_carry_the_state() {
    let env = Env::new("notify");
    env.write_config(BASE_CONFIG);
    let (tx, mut rx) = broadcast::channel(16);
    let mut m = Manager::new(Desktop::with_monitors(1), env.loaded(), env.options(), tx, None).unwrap();
    m.start();
    let a = m.platform.add(1, "a.exe");
    raw(&mut m, RawKind::Shown, a);
    let mut events = Vec::new();
    while let Ok(n) = rx.try_recv() {
        assert!(n.state.is_some());
        events.push(n.event);
    }
    assert!(events.contains(&"window-managed".to_owned()) || events.contains(&"focus".to_owned()), "{events:?}");
}

#[test]
fn run_loop_recovers_from_internal_errors() {
    let env = Env::new("panic");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let explode = Arc::clone(&d.explode);
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+2".parse().unwrap()));
    m.flush();
    assert!(m.hidden().contains(&a));

    let (tx, rx) = crossbeam_channel::unbounded();
    let b = m.platform.add(2, "b.exe");
    explode.store(true, Ordering::SeqCst);
    tx.send(Msg::Raw(RawEvent { kind: RawKind::Shown, window: b })).unwrap();
    tx.send(Msg::Shutdown("test")).unwrap();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    // `run` consumes the manager; observe the outcome through the shared hidden mirror.
    let mirror = Arc::clone(&m.options.hidden_mirror);
    let exit = m.run(&rx);
    std::panic::set_hook(previous);
    assert_eq!(exit, Exit::Stopped("test"), "the daemon keeps running after one internal error");
    assert!(mirror.lock().unwrap().is_empty(), "hidden windows were restored");
}

#[test]
fn repeated_internal_errors_stop_the_daemon_with_windows_restored() {
    let env = Env::new("panics");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let explode = Arc::clone(&d.explode);
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+2".parse().unwrap()));
    m.flush();
    assert!(!m.platform.visible(a));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for _ in 0..=MAX_PANICS {
        explode.store(true, Ordering::SeqCst);
        let result =
            catch_unwind(AssertUnwindSafe(|| m.handle(Msg::Raw(RawEvent { kind: RawKind::Shown, window: a }))));
        assert!(result.is_err());
        m.recover_from_panic();
    }
    std::panic::set_hook(previous);
    assert!(matches!(m.stopping(), Some(Exit::Failed(_))));
    assert!(m.platform.visible(a), "hidden windows are shown before giving up");
}

#[test]
fn broken_user_configuration_falls_back_to_defaults() {
    let env = Env::new("fallback");
    env.write_config("this is not toml");
    let (loaded, error) = load_config(Some(&env.dir.join("tessera.toml")));
    assert!(error.is_some());
    assert_eq!(loaded.config, Config::default());
    assert!(loaded.files.contains(&env.dir.join("tessera.toml")), "the broken file is still watched");
}

//! Tests of the manager against a simulated desktop.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tessera_config::{Config, Hotkey, LoadedConfig};
use tessera_core::settings::HidingBehaviour;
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
    /// The primary mouse button is held down.
    button_down: bool,
    /// `Platform::moved_by_user` calls.
    moved_by_user: Vec<WindowId>,
    applied: Vec<Effect>,
    hotkeys: Vec<KeyBinding>,
    passed: Vec<Hotkey>,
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
    /// The daemon runs elevated.
    elevated: bool,
    /// Windows whose application does not process requests yet (Windows executes them
    /// asynchronously): effects for them are recorded but do not change them.
    stalled: BTreeSet<WindowId>,
    /// `Platform::adopt_hidden` calls.
    adopted: Vec<(WindowId, HidingBehaviour)>,
    /// Answers of the community rules downloads.
    http: Arc<Mutex<std::collections::VecDeque<Result<crate::community::HttpResponse, String>>>>,
}

/// The HTTP client of the simulated desktop: answers from `Desktop::http`.
struct ScriptedHttp(Arc<Mutex<std::collections::VecDeque<Result<crate::community::HttpResponse, String>>>>);

impl crate::community::Http for ScriptedHttp {
    fn get(&mut self, _: &crate::community::HttpRequest) -> Result<crate::community::HttpResponse, String> {
        self.0.lock().unwrap().pop_front().unwrap_or_else(|| Err("offline".into()))
    }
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
    fn primary_button_down(&mut self) -> bool {
        self.button_down
    }
    fn moved_by_user(&mut self, window: WindowId) {
        self.moved_by_user.push(window);
    }
    fn is_maximized(&mut self, window: WindowId) -> bool {
        self.windows.get(&window).is_some_and(|o| o.info.flags.maximized)
    }
    fn is_fullscreen(&mut self, window: WindowId) -> bool {
        self.windows.get(&window).is_some_and(|o| o.info.flags.fullscreen)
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
        self.elevated
    }
    fn configure(&mut self, _settings: &WmSettings) {}
    fn apply(&mut self, effect: &Effect) {
        self.applied.push(effect.clone());
        let target = match *effect {
            Effect::Show(w) | Effect::Hide(w) | Effect::Minimize(w) => Some(w),
            Effect::Position { window, .. } => Some(window),
            _ => None,
        };
        if target.is_some_and(|w| self.stalled.contains(&w)) {
            return;
        }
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
    fn pass_through(&mut self, key: Hotkey) {
        self.passed.push(key);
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
    fn adopt_hidden(&mut self, window: WindowId, how: HidingBehaviour) {
        self.adopted.push((window, how));
    }
    fn community_http(&self) -> Box<dyn crate::community::Http> {
        Box::new(ScriptedHttp(Arc::clone(&self.http)))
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
            community_cache: self.dir.join("community-rules.json"),
            community_updates: false,
            updates: None,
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
    m.handle(Msg::Ipc(IpcCall { request, peer: tessera_ipc::Peer::unknown(), reply }));
    rx.try_recv().expect("the manager answers synchronously")
}

fn ipc_from(m: &mut Manager<Desktop>, request: Request, peer: tessera_ipc::Peer) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall { request, peer, reply }));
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
    assert!(m.options.hidden_mirror.lock().unwrap().contains_key(&a));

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
        ..RecoveryState::default()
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
        captionless: vec![old.clone()],
        ..RecoveryState::default()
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
    assert!(
        !m.platform.applied.iter().any(|e| matches!(e, Effect::SetTitlebar { window, .. } if *window == foreign)),
        "nor its title bar"
    );
    assert!(!m.platform.applied.contains(&Effect::Show(a)), "a window of a restarted process is not 'recovered'");
    let saved = recovery(&m);
    assert!(
        saved.hidden.is_empty() && saved.transparent.is_empty() && saved.captionless.is_empty(),
        "stale entries are dropped: {saved:?}"
    );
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
fn title_bars_removed_by_a_crashed_instance_come_back() {
    let env = Env::new("titlebar");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"term.exe\"\ntitlebar = false\n"));
    let mut d = Desktop::with_monitors(1);
    let term = d.add(1, "term.exe");
    d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.platform.applied.contains(&Effect::SetTitlebar { window: term, visible: false }));
    assert_eq!(ids(&recovery(&m).captionless), vec![term]);

    // The process dies; the next instance gives the title bar back first, then removes it again.
    let Manager { platform: mut desktop, .. } = m;
    desktop.applied.clear();
    let mut m = env.manager(desktop);
    m.start();
    let titlebar: Vec<&Effect> =
        m.platform.applied.iter().filter(|e| matches!(e, Effect::SetTitlebar { .. })).collect();
    assert_eq!(
        titlebar,
        vec![
            &Effect::SetTitlebar { window: term, visible: true },
            &Effect::SetTitlebar { window: term, visible: false }
        ]
    );

    // A clean stop restores it and empties the list.
    m.shutdown();
    assert!(
        m.platform.applied.iter().rev().take(10).any(|e| *e == Effect::SetTitlebar { window: term, visible: true })
    );
    assert!(recovery(&m).captionless.is_empty());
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

    // So is going fullscreen (and back): the window is left alone meanwhile.
    m.platform.windows.get_mut(&a).unwrap().info.flags.maximized = false;
    raw(&mut m, RawKind::LocationChanged, a);
    m.platform.windows.get_mut(&a).unwrap().info.flags.fullscreen = true;
    raw(&mut m, RawKind::LocationChanged, a);
    assert!(m.wm().window_info(a).unwrap().flags.fullscreen);
    assert_eq!(m.wm().monitors()[0].workspaces[0].maximized, Some(a));
    m.platform.windows.get_mut(&a).unwrap().info.flags.fullscreen = false;
    raw(&mut m, RawKind::LocationChanged, a);
    assert_eq!(m.wm().monitors()[0].workspaces[0].maximized, None);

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

/// A tab torn out of a browser: the new window follows the mouse while the button is held and
/// is arranged only when the user lets go.
#[test]
fn window_shown_under_a_pressed_mouse_button_waits_for_the_release() {
    let env = Env::new("held");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(a));
    let layout_before = m.wm().snapshot();

    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    m.platform.foreground = Some(torn);
    raw(&mut m, RawKind::Foreground, torn);
    raw(&mut m, RawKind::NameChanged, torn);
    assert!(!m.wm().is_managed(torn), "not arranged while the button is held");
    // Still held after a while: still not arranged, the layout stays as it was.
    advance(&mut m, 1_000);
    assert!(!m.wm().is_managed(torn));
    assert_eq!(
        m.wm().snapshot().monitors[0].workspaces[0].window_count(),
        layout_before.monitors[0].workspaces[0].window_count()
    );

    // Dropped as a window of its own: arranged right after the release.
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn), "arranged once the button is released");
}

/// A tab dragged into another window: the temporary window goes away before the button is
/// released and is never arranged.
#[test]
fn window_that_goes_away_while_held_is_never_managed() {
    let env = Env::new("held-gone");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    advance(&mut m, 300);
    // Attached to another window: hidden first, released, destroyed later.
    m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Hidden, torn);
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(!m.wm().is_managed(torn));
    m.platform.windows.remove(&torn);
    raw(&mut m, RawKind::Destroyed, torn);
    assert!(!m.wm().is_managed(torn));
    assert!(!m.wm().is_held(torn, m.platform.now.get()));
}

/// Windows that appear without a pressed button are arranged at once, as before; a stuck button
/// reading does not keep a window out for good.
#[test]
fn held_window_is_managed_after_the_time_limit() {
    let env = Env::new("held-limit");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let plain = m.platform.add(1, "a.exe");
    raw(&mut m, RawKind::Shown, plain);
    assert!(m.wm().is_managed(plain));

    m.platform.button_down = true;
    let torn = m.platform.add(2, "b.exe");
    raw(&mut m, RawKind::Shown, torn);
    for _ in 0..299 {
        advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    }
    assert!(!m.wm().is_managed(torn));
    advance(&mut m, 2 * tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn), "managed after 30 s although the button still reads as pressed");
}

// Review phase 3, attempt 15 (taken over from review-tests/phase-3-attempt-15.rs).

/// P3v15-N1: a tab torn out on the first monitor and dropped on the second one is arranged
/// where it was dropped, like a managed window dragged there (`drag_end_uses_the_cursor_position`).
#[test]
fn torn_tab_dropped_on_the_second_monitor_lands_there() {
    let env = Env::new("held-drop");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(a));
    assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1);

    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::Foreground, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    // Dragged to the second monitor and dropped there.
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    advance(&mut m, 500);
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "where it was dropped");
    assert_eq!(snapshot.monitors[0].workspaces[0].window_count(), 1);
}

/// Without the hold (the button reads as released) the same drag ends as a drag of a managed window
/// and the drop on the second monitor decides.
#[test]
fn torn_tab_without_a_hold_the_drop_decides() {
    let env = Env::new("held-drop-before");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(a));
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::Foreground, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    advance(&mut m, 500);
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "dropped on the second monitor");
}

/// P3v15-N1, timing: Windows reports the end of the move loop only once the application has
/// processed the release. If the poll sees the release first, the window is placed where it was
/// dropped right away, and the late `MoveSizeEnd` is not taken for a second drop.
#[test]
fn torn_tab_placement_does_not_depend_on_when_the_move_end_comes() {
    let env = Env::new("held-race");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::Foreground, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    advance(&mut m, 500);
    m.platform.button_down = false;
    // The poll sees the release before the move loop of the busy application has ended.
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 1, "placed where it was dropped");
    let positions = m.platform.applied.len();
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "the late move end changes nothing");
    assert_eq!(snapshot.monitors[0].workspaces[0].window_count(), 1);
    assert_eq!(m.platform.applied.len(), positions, "no second jump");
}

/// The `manage` command takes a held window at once; the later recheck leaves it alone and
/// the hold is over.
#[test]
fn manage_command_takes_a_held_window() {
    let env = Env::new("held-manage");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::Foreground, torn);
    assert!(!m.wm().is_managed(torn));
    assert!(matches!(command(&mut m, "manage"), Response::Ok { .. }));
    assert!(m.wm().is_managed(torn));
    assert!(!m.wm().is_held(torn, m.platform.now.get()));
    advance(&mut m, 300);
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1);
}

/// The whole window dragged by its only tab (a managed window) and attached to another
/// window: the application hides it during the drag, the core forgets it and the layout
/// closes the gap while the button is still down (as before the change). Dragged out
/// again, it is held and arranged only after the release.
#[test]
fn single_tab_window_attached_and_detached_during_the_drag() {
    let env = Env::new("held-single");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "chrome.exe");
    let b = d.add(2, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(a) && m.wm().is_managed(b));

    m.platform.button_down = true;
    raw(&mut m, RawKind::MoveSizeStart, b);
    // Over the tab strip of `a`: hidden by Chrome.
    m.platform.windows.get_mut(&b).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Hidden, b);
    assert!(!m.wm().is_managed(b), "forgotten while the button is down");
    assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1, "the layout closes the gap");
    // Dragged out again: shown, held.
    m.platform.windows.get_mut(&b).unwrap().info.flags.visible = true;
    raw(&mut m, RawKind::Shown, b);
    assert!(!m.wm().is_managed(b));
    advance(&mut m, 400);
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, b);
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(b));
}

/// A click on a window Tessera ignores (a tool window) with the button down holds it for
/// a moment; after the release nothing changes, and the next window that appears without
/// a pressed button is managed at once.
#[test]
fn click_on_an_ignored_window_while_held() {
    let env = Env::new("held-ignored");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let tool = d.add(2, "tool.exe");
    d.windows.get_mut(&tool).unwrap().info.flags.tool_window = true;
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(a) && !m.wm().is_managed(tool));
    m.platform.button_down = true;
    m.platform.foreground = Some(tool);
    raw(&mut m, RawKind::Foreground, tool);
    assert!(m.wm().is_held(tool, m.platform.now.get()));
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(!m.wm().is_managed(tool));
    assert!(!m.wm().is_held(tool, m.platform.now.get()));
    let c = m.platform.add(3, "c.exe");
    raw(&mut m, RawKind::Shown, c);
    assert!(m.wm().is_managed(c), "managed at once without a pressed button");
}

/// A slow-start window that appears under a held button: the slow-start delay runs after
/// the release.
#[test]
fn held_slow_start_delay_runs_after_the_release() {
    let env = Env::new("held-slow");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n"));
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    m.platform.button_down = true;
    let s = m.platform.add(2, "slow.exe");
    raw(&mut m, RawKind::Shown, s);
    advance(&mut m, 1_000);
    assert!(!m.wm().is_managed(s));
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(!m.wm().is_managed(s), "the slow-start delay starts now");
    advance(&mut m, 400);
    assert!(m.wm().is_managed(s));
}

/// A held window that is hidden when the button is released and shown again later is
/// managed by that show (the hold is over).
#[test]
fn held_window_hidden_at_release_and_shown_later() {
    let env = Env::new("held-hidden");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Hidden, torn);
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(!m.wm().is_managed(torn));
    m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = true;
    raw(&mut m, RawKind::Shown, torn);
    assert!(m.wm().is_managed(torn));
}

// Review phase 3, attempt 16 (taken over from review-tests/phase-3-attempt-16.rs).

fn held_ids(m: &Manager<Desktop>, mi: usize) -> Vec<Vec<WindowId>> {
    m.wm().snapshot().monitors[mi].workspaces[0]
        .containers
        .iter()
        .map(|c| c.windows.iter().map(|w| w.id).collect())
        .collect()
}

/// Tears a tab out of `chrome.exe 1`, drags it to the second monitor (cursor at
/// 2600,200) and keeps the button down. Returns the new window.
fn held_tear_out(m: &mut Manager<Desktop>, id: u64, exe: &str) -> WindowId {
    m.platform.button_down = true;
    let torn = m.platform.add(id, exe);
    raw(m, RawKind::Shown, torn);
    raw(m, RawKind::Foreground, torn);
    raw(m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    advance(m, 500);
    torn
}

/// P3v16-N1: a window that merely appears while the button is pressed (no move loop: a window
/// opened by a double-click, which Windows delivers on the second press) goes where a new window
/// goes after the release (`new_window_position = "end"`), not to the tile under the cursor.
#[test]
fn window_opened_under_a_click_goes_where_new_windows_go() {
    let env = Env::new("held16-click");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert_eq!(held_ids(&m, 0), vec![vec![a], vec![b]]);
    // Double-click in the first tile; the new window shows before the button is up.
    m.platform.cursor = Point { x: 20, y: 20 };
    m.platform.button_down = true;
    let c = m.platform.add(3, "c.exe");
    raw(&mut m, RawKind::Shown, c);
    raw(&mut m, RawKind::Foreground, c);
    assert!(!m.wm().is_managed(c));
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(c));
    assert_eq!(held_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
}

/// Comparison for P3v16-N1: the same window without the pressed button goes to the end.
#[test]
fn held_window_opened_without_a_click_goes_to_the_end() {
    let env = Env::new("held16-noclick");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.cursor = Point { x: 20, y: 20 };
    let c = m.platform.add(3, "c.exe");
    raw(&mut m, RawKind::Shown, c);
    assert_eq!(held_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
}

/// P3v16-N5: a drag that lasts longer than the 30-s limit: the window is not tiled under the
/// mouse while its move loop runs; the real drop decides where it goes.
#[test]
fn drag_longer_than_the_limit_ends_where_it_is_dropped() {
    let env = Env::new("held16-long");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.cursor = Point { x: 600, y: 200 };
    advance(&mut m, 31_000);
    assert!(!m.wm().is_managed(torn), "not tiled during its move loop, also after the limit");
    // Still dragged, now onto the second monitor, and dropped there.
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 1, "the real drop decides");
    assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1);
}

/// `dropped` stays behind when the end of the move loop came first (it triggered the
/// recheck); a later real drag starts with `MoveSizeStart`, which clears it, so the
/// drag is not swallowed.
#[test]
fn held_stale_dropped_entry_does_not_swallow_a_later_drag() {
    let env = Env::new("held16-stale");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn), "placed right away at the end of the move loop");
    assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 1);
    advance(&mut m, 5_000);
    // Dragged back to the first monitor later.
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(500, 100, 400, 300);
    m.platform.cursor = Point { x: 600, y: 200 };
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 0);
    assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 2);
}

/// The end of the move loop places the window at once (timer due now), without waiting
/// for the next look at the button.
#[test]
fn held_move_end_places_without_waiting_for_the_poll() {
    let env = Env::new("held16-now");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
}

/// A torn-out window that floats by rule follows the drop to the second monitor.
#[test]
fn held_floating_rule_follows_the_drop() {
    let env = Env::new("held16-float");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"pip.exe\"\naction = \"float\"\n"));
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "pip.exe");
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[1].workspaces[0].floating.len(), 1);
    assert_eq!(snapshot.monitors[0].workspaces[0].floating.len(), 0);
}

/// A torn-out window that reports itself maximized is tiled where it was dropped.
#[test]
fn held_maximized_torn_window_tiled_where_dropped() {
    let env = Env::new("held16-max");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "chrome.exe");
    m.platform.windows.get_mut(&torn).unwrap().info.flags.maximized = true;
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held_ids(&m, 1), vec![vec![torn]]);
}

/// A workspace rule: dropped on another monitor, the drop wins over the rule (the window
/// joins the focused workspace there); the scratchpad keeps the window hidden.
#[test]
fn held_workspace_rule_is_overridden_by_a_drop_on_another_monitor() {
    let env = Env::new("held16-rule");
    env.write_config(&format!(
        "{BASE_CONFIG}[[rules]]\nexe = \"web.exe\"\nmonitor = 0\nworkspace = 1\n[[rules]]\nexe = \"pad.exe\"\nscratchpad = true\n"
    ));
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "web.exe");
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[0].workspaces[1].window_count(), 0, "not on the rule's workspace");
    assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "where it was dropped");

    let pad = held_tear_out(&mut m, 3, "pad.exe");
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(pad));
    assert!(!m.platform.visible(pad), "the scratchpad keeps it hidden");
}

/// Paused: the window is managed after the release, the layout is not touched.
#[test]
fn held_paused_release_does_not_move_anything() {
    let env = Env::new("held16-paused");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(command(&mut m, "toggle-pause"), Response::Ok { .. }));
    let before = m.platform.info(a).unwrap().rect;
    let torn = held_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert_eq!(m.platform.info(a).unwrap().rect, before);
    assert_eq!(m.platform.info(torn).unwrap().rect, Rect::new(2500, 100, 400, 300));
}

// Review phase 3, attempt 17 (taken over from review-tests/phase-3-attempt-17.rs).

fn held17_ids(m: &Manager<Desktop>, mi: usize) -> Vec<Vec<WindowId>> {
    m.wm().snapshot().monitors[mi].workspaces[0]
        .containers
        .iter()
        .map(|c| c.windows.iter().map(|w| w.id).collect())
        .collect()
}

/// P3v16-N1, other monitor: a window opened by a double-click while the cursor is on
/// the second monitor stays on the focused monitor (`new_window_monitor`), it is not
/// "dropped" where the cursor is.
#[test]
fn held_double_click_window_ignores_the_cursor_monitor() {
    let env = Env::new("held17-click2");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    assert_eq!(held17_ids(&m, 0), vec![vec![a]]);
    m.platform.cursor = Point { x: 2600, y: 200 };
    m.platform.button_down = true;
    let c = m.platform.add(3, "c.exe");
    m.platform.windows.get_mut(&c).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    raw(&mut m, RawKind::Shown, c);
    raw(&mut m, RawKind::Foreground, c);
    assert!(!m.wm().is_managed(c));
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(c));
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![c]]);
    assert!(held17_ids(&m, 1).is_empty());
}

/// A window that appears while the user drags another (managed) window is not marked
/// as dragged: the move loop belongs to the other window.
#[test]
fn held_window_shown_during_another_drag_goes_where_new_windows_go() {
    let env = Env::new("held17-other");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    m.platform.cursor = Point { x: 20, y: 20 };
    raw(&mut m, RawKind::MoveSizeStart, b);
    let c = m.platform.add(3, "c.exe");
    raw(&mut m, RawKind::Shown, c);
    // b is dropped where it was (its own tile), the button goes up.
    m.platform.cursor = Point { x: 1500, y: 500 };
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, b);
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(c));
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
}

/// A torn-out window that is destroyed during the drag leaves no mark behind: a later
/// window with the same (reused) handle, opened by a double-click, goes where new
/// windows go.
#[test]
fn held_destroyed_window_leaves_no_drag_mark_for_a_reused_handle() {
    let env = Env::new("held17-reuse");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(3, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.windows.remove(&torn);
    m.platform.z.retain(|x| *x != torn);
    raw(&mut m, RawKind::Destroyed, torn);
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    advance(&mut m, 2_000);
    // The handle is reused by a window opened with a double-click in the first tile.
    m.platform.cursor = Point { x: 20, y: 20 };
    m.platform.button_down = true;
    let c = m.platform.add(3, "c.exe");
    raw(&mut m, RawKind::Shown, c);
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(c));
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
}

/// P3v17-N1: the move loop ended while the button stayed down (Chrome: the tab is
/// docked into another window), then the 30-s limit ran out: the window is managed by
/// a plain `Recheck`, which also ends its mark in `held_drags`. When the application later hides
/// the window and shows it again under a click (no drag), it goes where new windows go.
#[test]
fn held_drag_mark_ends_with_the_recheck() {
    let env = Env::new("held17-stale");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(3, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    // The move loop ends, the button stays down.
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(!m.wm().is_managed(torn));
    advance(&mut m, 31_000);
    assert!(m.wm().is_managed(torn), "managed after the limit");
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![b], vec![torn]]);
    m.platform.button_down = false;
    advance(&mut m, 1_000);
    // Its application hides it ...
    m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Hidden, torn);
    assert!(!m.wm().is_managed(torn));
    advance(&mut m, 1_000);
    // ... and shows it again under a click in the first tile.
    m.platform.cursor = Point { x: 20, y: 20 };
    m.platform.button_down = true;
    m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = true;
    raw(&mut m, RawKind::Shown, torn);
    assert!(!m.wm().is_managed(torn));
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![b], vec![torn]], "where new windows go");
}

/// The move loop ended while the button stayed down and the limit runs out before the
/// release: managed like a new window (focused monitor), the later release does not
/// move it to the monitor under the cursor (there is no move loop left to end).
#[test]
fn held_limit_after_the_move_end_manages_like_a_new_window() {
    let env = Env::new("held17-limit");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 31_000);
    assert!(m.wm().is_managed(torn));
    m.platform.button_down = false;
    advance(&mut m, 1_000);
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![torn]]);
}

/// Order: the move loop is reported before the window counts as held (no show or
/// activation under the button before `MoveSizeStart`). The window is not marked as
/// dragged and goes where new windows go after the release.
#[test]
fn held_move_start_before_the_hold_is_not_a_drag() {
    let env = Env::new("held17-order");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::MoveSizeStart, torn);
    raw(&mut m, RawKind::Shown, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held17_ids(&m, 0), vec![vec![a], vec![torn]]);
    assert!(held17_ids(&m, 1).is_empty());
}

// Code review of PR #14 (findings fixed afterwards).

/// The late end of the move loop of a window already placed where it was dropped does not
/// cancel the position Tessera asked for.
#[test]
fn late_move_end_does_not_cancel_the_drop_placement() {
    let env = Env::new("held-cr-late");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(m.wm().is_managed(torn));
    m.platform.moved_by_user.clear();
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    assert!(!m.platform.moved_by_user.contains(&torn), "the placement is not cancelled");
    // A later drag of the user's is one again.
    raw(&mut m, RawKind::MoveSizeStart, torn);
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    assert!(m.platform.moved_by_user.contains(&torn));
}

/// With `new_window = "append"` a dropped tab gets a tile of its own; the window it was torn
/// out of stays where it is.
#[test]
fn append_drop_leaves_the_source_window_in_place() {
    let env = Env::new("held-cr-append");
    env.write_config(&format!("{BASE_CONFIG}[general]\nnew_window = \"append\"\n"));
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held_ids(&m, 0), vec![vec![a]], "the source window stays");
    assert_eq!(held_ids(&m, 1), vec![vec![torn]]);
}

/// A rule that sends the application to an inactive workspace of the same monitor: the dropped
/// tab stays visible, on the workspace under the cursor.
#[test]
fn drop_goes_to_the_visible_workspace_against_a_workspace_rule() {
    let env = Env::new("held-cr-rule");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"web.exe\"\nmonitor = 0\nworkspace = 1\n"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.button_down = true;
    let torn = m.platform.add(2, "web.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(100, 100, 400, 300);
    m.platform.cursor = Point { x: 150, y: 150 };
    advance(&mut m, 300);
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    let snapshot = m.wm().snapshot();
    assert_eq!(snapshot.monitors[0].workspaces[1].window_count(), 0, "not on the rule's hidden workspace");
    assert_eq!(snapshot.monitors[0].workspaces[0].window_count(), 2);
    assert!(held_ids(&m, 0).concat().contains(&a));
    assert!(m.platform.visible(torn));
}

/// A slow-start window keeps its drop position over the delay that starts at the release.
#[test]
fn slow_start_window_keeps_the_drop_position() {
    let env = Env::new("held-cr-slow");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n"));
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let s = held_tear_out(&mut m, 2, "slow.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, s);
    advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
    assert!(!m.wm().is_managed(s), "the slow-start delay runs");
    m.platform.cursor = Point { x: 20, y: 20 };
    advance(&mut m, 1_000);
    assert!(m.wm().is_managed(s));
    assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 1, "where it was dropped");
}

// Review phase 3, attempt 18 (taken over from review-tests/phase-3-attempt-18.rs).

fn held18_ids(m: &Manager<Desktop>, mi: usize) -> Vec<Vec<WindowId>> {
    m.wm().snapshot().monitors[mi].workspaces[0]
        .containers
        .iter()
        .map(|c| c.windows.iter().map(|w| w.id).collect())
        .collect()
}

/// Tears a window of `exe` out (shown and activated under the pressed button, move
/// loop started), drags it to the second monitor (cursor 2600,200) and keeps the
/// button down.
fn held18_tear_out(m: &mut Manager<Desktop>, id: u64, exe: &str) -> WindowId {
    m.platform.button_down = true;
    let torn = m.platform.add(id, exe);
    raw(m, RawKind::Shown, torn);
    raw(m, RawKind::Foreground, torn);
    raw(m, RawKind::MoveSizeStart, torn);
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
    m.platform.cursor = Point { x: 2600, y: 200 };
    advance(m, 500);
    torn
}

fn held18_positions(m: &Manager<Desktop>, w: WindowId) -> Vec<Rect> {
    m.platform
        .applied
        .iter()
        .filter_map(|e| match e {
            Effect::Position { window, rect, .. } if *window == w => Some(*rect),
            _ => None,
        })
        .collect()
}

/// `drop_cursor`: the cursor is read when the move loop ends. A cursor that moves on
/// before the timer looks (up to 100 ms later in the real loop) does not change where
/// the window goes.
#[test]
fn held18_drop_uses_the_cursor_of_the_move_end() {
    let env = Env::new("held18-cursor");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held18_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    // The move loop ends on the second monitor; the event is handled without a flush of
    // the timers, and the cursor is already back on the first monitor when they fire.
    m.handle(Msg::Raw(RawEvent { kind: RawKind::MoveSizeEnd, window: torn }));
    m.platform.cursor = Point { x: 200, y: 200 };
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held18_ids(&m, 1), vec![vec![torn]], "where the move loop ended");
    assert_eq!(held18_ids(&m, 0), vec![vec![a]]);
}

/// P3v16-N3 (status): monocle on the focused monitor, the tab is dropped on the second
/// monitor: `place_new` now puts it on the monitor under the cursor, so the monocle
/// workspace no longer swallows the drop.
#[test]
fn held18_monocle_on_the_focused_monitor_keeps_the_drop_on_the_other() {
    let env = Env::new("held18-monocle");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(command(&mut m, "toggle-monocle"), Response::Ok { .. }));
    let torn = held18_tear_out(&mut m, 2, "chrome.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held18_ids(&m, 1), vec![vec![torn]], "on the monitor where it was dropped");
    assert_eq!(held18_ids(&m, 0), vec![vec![a]]);
}

/// Monocle on the monitor under the cursor: the dropped window joins that workspace
/// (it stays in the monocle view, there is no tile under the cursor).
#[test]
fn held18_monocle_on_the_drop_monitor_takes_the_window() {
    let env = Env::new("held18-monocle-here");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "chrome.exe");
    let b = d.add(3, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(command(&mut m, "toggle-monocle"), Response::Ok { .. }));
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    m.platform.cursor = Point { x: 50, y: 50 };
    advance(&mut m, 300);
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    assert_eq!(held18_ids(&m, 0).concat().len(), 3);
    assert!(held18_ids(&m, 0).concat().contains(&a) && held18_ids(&m, 0).concat().contains(&b));
}

/// A `stack` group: the dropped tab gets a tile of its own, the stack of the window it
/// was torn out of stays as it is.
#[test]
fn held18_stack_group_drop_gets_a_tile_of_its_own() {
    let env = Env::new("held18-stack");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"chrome.exe\"\nstack = \"web\"\n"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "chrome.exe");
    let b = d.add(3, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert_eq!(held18_ids(&m, 0), vec![vec![a], vec![b]]);
    m.platform.button_down = true;
    let torn = m.platform.add(2, "chrome.exe");
    raw(&mut m, RawKind::Shown, torn);
    raw(&mut m, RawKind::MoveSizeStart, torn);
    // Dropped on b's tile (right half).
    m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(1200, 300, 400, 300);
    m.platform.cursor = Point { x: 1400, y: 500 };
    advance(&mut m, 300);
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    let ids = held18_ids(&m, 0);
    assert_eq!(ids.len(), 3, "a tile of its own: {ids:?}");
    assert!(ids.iter().all(|c| c.len() == 1), "no stack: {ids:?}");
}

/// Sticky rule: the dropped window stays where it was dropped (on the second monitor);
/// it is not moved to the centre of the focused monitor as before the change.
#[test]
fn held18_sticky_drop_stays_on_the_drop_monitor() {
    let env = Env::new("held18-sticky");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"pip.exe\"\naction = \"manage\"\nsticky = true\n"));
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held18_tear_out(&mut m, 2, "pip.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(m.wm().is_managed(torn));
    assert!(
        held18_positions(&m, torn).iter().all(|r| r.x >= 1920),
        "not moved off the drop monitor: {:?}",
        held18_positions(&m, torn)
    );
}

/// Floating rule: the dropped window floats on the visible workspace of the drop
/// monitor and is not moved.
#[test]
fn held18_float_drop_floats_on_the_drop_monitor() {
    let env = Env::new("held18-float");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"fl.exe\"\naction = \"float\"\n"));
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held18_tear_out(&mut m, 2, "fl.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(matches!(m.wm().locate(torn), Some(tessera_core::wm::Location::Floating { monitor: 1, .. })));
    assert!(held18_positions(&m, torn).iter().all(|r| r.x >= 1920));
}

/// Scratchpad rule: the rule wins over the drop, the window disappears into the
/// scratchpad when it is released (the documentation does not mention it).
#[test]
fn held18_scratchpad_rule_wins_over_the_drop() {
    let env = Env::new("held18-pad");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"pad.exe\"\nscratchpad = true\n"));
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held18_tear_out(&mut m, 2, "pad.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    advance(&mut m, 0);
    assert!(matches!(m.wm().locate(torn), Some(tessera_core::wm::Location::Scratchpad(_))));
    assert!(!m.platform.visible(torn));
}

/// P3v18-N2: the move loop ended while the button stayed down (docked), then the application
/// starts a new move loop for the same window (torn out again) that lasts beyond the limit: the
/// end of the first loop is forgotten, the window is not tiled during the second one.
#[test]
fn held_second_move_loop_after_the_limit_is_not_tiled() {
    let env = Env::new("held18-redrag");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    d.add(1, "chrome.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held18_tear_out(&mut m, 2, "chrome.exe");
    raw(&mut m, RawKind::MoveSizeEnd, torn); // docked, button still down
    advance(&mut m, 1_000);
    assert!(!m.wm().is_managed(torn));
    raw(&mut m, RawKind::MoveSizeStart, torn); // torn out again
    advance(&mut m, 31_000);
    assert!(!m.wm().is_managed(torn), "not tiled during the second move loop");
}

/// P3v18-N3: the delayed slow-start recheck does not manage the window (hidden meanwhile); its
/// drop position is forgotten. Shown again later under a click (no drag), it goes where new
/// windows go.
#[test]
fn held_stale_pending_drop_is_forgotten() {
    let env = Env::new("held18-pending");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n"));
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    let s = held18_tear_out(&mut m, 2, "slow.exe");
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, s);
    advance(&mut m, 0);
    assert!(!m.wm().is_managed(s), "the slow-start delay runs");
    // Hidden by its application during the delay: the delayed recheck does not manage it.
    m.platform.windows.get_mut(&s).unwrap().info.flags.visible = false;
    advance(&mut m, 2_000);
    assert!(!m.wm().is_managed(s));
    // Later shown again on the first monitor under a click, no move loop.
    m.platform.cursor = Point { x: 200, y: 200 };
    m.platform.windows.get_mut(&s).unwrap().info.rect = Rect::new(100, 100, 400, 300);
    m.platform.windows.get_mut(&s).unwrap().info.flags.visible = true;
    m.platform.button_down = true;
    raw(&mut m, RawKind::Shown, s);
    raw(&mut m, RawKind::Foreground, s);
    advance(&mut m, 200);
    m.platform.button_down = false;
    advance(&mut m, 2_000);
    assert!(m.wm().is_managed(s));
    assert_eq!(held18_ids(&m, 0), vec![vec![a], vec![s]], "where new windows go");
    assert!(held18_ids(&m, 1).is_empty());
}

/// The internal-error restart clears the drag marks: a window torn out before the
/// panic and shown later under a click is not "dropped".
#[test]
fn held18_restart_after_an_internal_error_forgets_the_drag() {
    let env = Env::new("held18-panic");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    let torn = held18_tear_out(&mut m, 2, "chrome.exe");
    assert!(m.held_drags.contains(&torn));
    m.platform.button_down = false;
    raw(&mut m, RawKind::MoveSizeEnd, torn);
    assert!(m.drop_cursor.contains_key(&torn));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    m.platform.explode.store(true, Ordering::SeqCst);
    let result =
        catch_unwind(AssertUnwindSafe(|| m.handle(Msg::Raw(RawEvent { kind: RawKind::NameChanged, window: torn }))));
    std::panic::set_hook(previous);
    assert!(result.is_err());
    m.recover_from_panic();
    assert!(m.held_drags.is_empty(), "cleared by the restart");
    assert!(m.drop_cursor.is_empty());
    let _ = a;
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

#[test]
fn policy_locked_settings_cannot_be_changed_at_runtime() {
    let env = Env::new("locked");
    env.write_config(BASE_CONFIG);
    let mut loaded = env.loaded();
    loaded.locked_keys = vec!["general.focus_follows_mouse".into(), "layout.container_padding".into()];
    let (tx, _) = broadcast::channel(16);
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let mut m = Manager::new(d, loaded, env.options(), tx, None).unwrap();
    m.start();
    for text in [
        "toggle-focus-follows-mouse",
        "focus-follows-mouse enable",
        "container-padding 0 0 30",
        "adjust-container-padding increase 5",
    ] {
        let Response::Error { message } = command(&mut m, text) else { panic!("{text} must be refused") };
        assert!(message.contains("locked by the machine policy"), "{message}");
    }
    assert!(!m.platform.ffm, "focus follows mouse stays off");
    // Hotkeys go through the same check.
    assert!(m.run_command(&Command::ToggleFocusFollowsMouse).is_err());
    // Other settings and commands still work.
    assert!(matches!(command(&mut m, "resize-delta 30"), Response::Ok { .. }));
    assert!(matches!(command(&mut m, "toggle-pause"), Response::Ok { .. }));
    // A reload without policy lifts the lock.
    m.reload().unwrap();
    assert!(matches!(command(&mut m, "toggle-focus-follows-mouse"), Response::Ok { .. }));
    assert!(m.platform.ffm);
}

#[test]
fn elevated_daemon_refuses_privileged_commands_from_unelevated_clients() {
    let env = Env::new("elevated");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    d.elevated = true;
    let mut m = env.manager(d);
    m.start();
    let medium =
        tessera_ipc::Peer { pid: Some(42), elevated: Some(false), integrity: Some(tessera_ipc::Integrity::Medium) };
    let high = tessera_ipc::Peer { pid: Some(43), elevated: Some(true), integrity: Some(tessera_ipc::Integrity::High) };
    let path = env.dir.join("layout.json").display().to_string();
    for text in ["exec notepad.exe", "reload-configuration", &format!("save \"{path}\""), &format!("load \"{path}\"")] {
        for peer in [medium, tessera_ipc::Peer::unknown()] {
            let Response::Error { message } = ipc_from(&mut m, Request::Command { command: text.into() }, peer) else {
                panic!("{text} must be refused for {peer:?}")
            };
            assert!(message.contains("elevated"), "{message}");
        }
    }
    assert!(m.platform.execs.is_empty());
    assert!(!env.dir.join("layout.json").exists());
    // Harmless commands are allowed from unelevated clients.
    assert!(matches!(
        ipc_from(&mut m, Request::Command { command: "toggle-pause".into() }, medium),
        Response::Ok { .. }
    ));
    // Elevated clients may do everything.
    assert!(matches!(
        ipc_from(&mut m, Request::Command { command: "exec notepad.exe".into() }, high),
        Response::Ok { .. }
    ));
    assert_eq!(m.platform.execs, vec!["notepad.exe".to_owned()]);
    assert!(matches!(
        ipc_from(&mut m, Request::Command { command: format!("save \"{path}\"") }, high),
        Response::Ok { .. }
    ));
    // A daemon that is not elevated does not restrict anything.
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(
        ipc_from(&mut m, Request::Command { command: "exec calc.exe".into() }, medium),
        Response::Ok { .. }
    ));
}

// ------------------------------------------------------------------------------------------------
// Regression tests contributed by review 3 (docs/reviews/phase-3-attempt-1.md)
// ------------------------------------------------------------------------------------------------

/// Runs a clean session in which `b` ends up hidden on workspace 2 and shuts down.
fn review3_session_with_hidden(env: &Env) -> Desktop {
    let mut d = Desktop::with_monitors(1);
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    assert!(matches!(command(&mut m, "send-to-workspace 1"), Response::Ok { .. }));
    assert!(!m.platform.visible(b));
    m.stopping = Some(Exit::Stopped("logoff"));
    m.shutdown();
    let Manager { platform, .. } = m;
    platform
}

/// After a reboot the handle of `b` belongs to a hidden helper window of another program.
#[test]
fn review3_reboot_reused_handle_of_other_program_is_not_shown() {
    let env = Env::new("review3-reuse-other");
    env.write_config(BASE_CONFIG);
    let _ = review3_session_with_hidden(&env);
    // "Reboot": a fresh desktop. Handle 1 is a.exe again, handle 2 is an invisible helper window.
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let helper = d.add(2, "trayapp.exe");
    {
        let info = &mut d.windows.get_mut(&helper).unwrap().info;
        info.flags = WindowFlags { visible: false, tool_window: true, ..WindowFlags::default() };
        info.class = "TrayAppMessageWindow".into();
    }
    d.foreground = Some(WindowId(1));
    let mut m = env.manager(d);
    m.start();
    assert!(
        !m.platform.applied.contains(&Effect::Show(helper)),
        "a hidden window of another program was shown because its handle was in the old session"
    );
}

/// Same, but the reused handle belongs to a hidden helper window of the *same* executable
/// (explorer.exe, browsers and Electron apps own many hidden top level windows).
#[test]
fn review3_reboot_reused_handle_of_same_program_is_not_adopted() {
    let env = Env::new("review3-reuse-same");
    env.write_config(BASE_CONFIG);
    // Session: a and b tiled on workspace 1, both visible.
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.shutdown();
    // Reboot: handle 2 is now an invisible tool window of b.exe.
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let helper = d.add(2, "b.exe");
    d.windows.get_mut(&helper).unwrap().info.flags =
        WindowFlags { visible: false, tool_window: true, ..WindowFlags::default() };
    d.foreground = Some(WindowId(1));
    let mut m = env.manager(d);
    m.start();
    assert!(!m.platform.visible(helper), "a hidden helper window was made visible");
    assert!(!m.wm().is_managed(helper), "a hidden helper window was adopted into the layout");
}

/// The crash recovery list of an instance that died long ago names a handle that now belongs to
/// a window the application hid itself (closed to the notification area).
#[test]
fn review3_stale_crash_recovery_list_shows_unrelated_window() {
    let env = Env::new("review3-stale-hidden");
    env.write_config(BASE_CONFIG);
    let old = |exe: &str, started: u64| SessionWindow {
        id: WindowId(5),
        exe: exe.into(),
        pid: 1005,
        process_started: started,
    };
    for stale in [old("editor.exe", 50), old("spotify.exe", 1)] {
        let state = RecoveryState { version: RecoveryState::VERSION, hidden: vec![stale], ..RecoveryState::default() };
        store::save_json(&env.dir.join("recovery.json"), &state).unwrap();
        let mut d = Desktop::with_monitors(1);
        d.add(1, "a.exe");
        let tray_app = d.add(5, "spotify.exe");
        // The application hid its own window into the notification area.
        d.windows.get_mut(&tray_app).unwrap().info.flags.visible = false;
        d.foreground = Some(WindowId(1));
        let mut m = env.manager(d);
        m.start();
        assert!(
            !m.platform.applied.contains(&Effect::Show(tray_app)),
            "a window the application hid itself was shown by the crash recovery"
        );
        assert!(m.writer.flush(Duration::from_secs(10)));
    }
}

/// Our own hide echo (early and after the TTL) keeps the window managed.
#[test]
fn review3_own_hide_echoes_keep_window_managed() {
    let env = Env::new("review3-echo");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+2".parse().unwrap()));
    m.flush();
    raw(&mut m, RawKind::Hidden, a);
    assert!(m.wm().is_managed(a));
    advance(&mut m, 5_000);
    raw(&mut m, RawKind::Hidden, a);
    assert!(m.wm().is_managed(a), "late echo after the TTL");
    m.handle(Msg::Hotkey("alt+1".parse().unwrap()));
    m.flush();
    assert!(m.platform.visible(a));
}

/// Quick switch away and back; both echoes arrive late (the stale hide first).
#[test]
fn review3_late_echoes_after_quick_switch_back() {
    let env = Env::new("review3-echo2");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+2".parse().unwrap()));
    m.flush();
    m.handle(Msg::Hotkey("alt+1".parse().unwrap()));
    m.flush();
    advance(&mut m, 3_000);
    raw(&mut m, RawKind::Hidden, a);
    raw(&mut m, RawKind::Shown, a);
    assert!(m.wm().is_managed(a));
    assert!(m.platform.visible(a));
}

/// A panic while a focus change is processed: after the recovery the newly focused window keeps
/// the transparency of an unfocused window (the fresh state machine believes it is opaque).
#[test]
fn review3_panic_recovery_leaves_focused_window_transparent() {
    let env = Env::new("review3-alpha");
    env.write_config(&format!("[transparency]\nenabled = true\nalpha = 200\n{BASE_CONFIG}"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let explode = Arc::clone(&d.explode);
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(a);
    raw(&mut m, RawKind::Foreground, a);
    let alpha_of = |m: &Manager<Desktop>, w: WindowId| {
        m.platform.applied.iter().rev().find_map(|e| match e {
            Effect::SetAlpha { window, alpha } if *window == w => Some(*alpha),
            _ => None,
        })
    };
    assert_eq!(alpha_of(&m, b), Some(Some(200)), "b is unfocused and transparent");
    // The user clicks b; handling the notification panics.
    m.platform.foreground = Some(b);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    explode.store(true, Ordering::SeqCst);
    let result =
        catch_unwind(AssertUnwindSafe(|| m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: b }))));
    std::panic::set_hook(previous);
    assert!(result.is_err());
    m.recover_from_panic();
    m.flush();
    assert_eq!(alpha_of(&m, b).flatten(), None, "the focused window b is still transparent");
}

/// A permanently taken base hotkey produces a new error balloon every time the base set is
/// registered again (each time a mode is left).
#[test]
fn review3_hotkey_errors_are_reported_on_every_mode_exit() {
    let env = Env::new("review3-hk");
    env.write_config(&format!(
        "{BASE_CONFIG}[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\n\"h\" = \"resize-axis horizontal decrease\"\n"
    ));
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let taken: Hotkey = "alt+1".parse().unwrap();
    // What the platform thread reports after each registration of the base set.
    m.handle(Msg::HotkeyErrors(vec![(taken, "already registered".into())]));
    for _ in 0..3 {
        m.handle(Msg::Hotkey("alt+r".parse().unwrap()));
        m.handle(Msg::Hotkey("escape".parse().unwrap()));
        m.handle(Msg::HotkeyErrors(vec![(taken, "already registered".into())]));
    }
    assert_eq!(m.platform.notified.len(), 1, "{} balloons for the same conflict", m.platform.notified.len());
}

/// Evidence for mouse-follows-focus: the focus effect that moves the cursor is emitted after the
/// (asynchronous) position effect of the same window, so the executor must not read the window's
/// current geometry from the OS (it still is the old one).
#[test]
fn review3_mouse_follows_focus_after_move_targets_the_new_rect() {
    let env = Env::new("review3-mff");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(a);
    raw(&mut m, RawKind::Foreground, a);
    let before = m.platform.windows[&a].info.rect;
    let other = m.platform.windows[&b].info.rect;
    let mark = m.platform.applied.len();
    let dir = if before.x < other.x { "right" } else { "left" };
    eprintln!("a={before:?} b={other:?} dir={dir}");
    assert!(matches!(command(&mut m, &format!("move {dir}")), Response::Ok { .. }));
    let effects = &m.platform.applied[mark..];
    let pos = effects.iter().position(|e| matches!(e, Effect::Position { window, .. } if *window == a));
    let focus = effects.iter().position(|e| matches!(e, Effect::Focus { window, move_cursor: true } if *window == a));
    eprintln!("effects after move: {effects:?}");
    assert!(pos.is_some() && focus.is_some() && pos < focus, "{effects:?}");
}

/// Rough cost per message of the manager loop for typical high-volume notifications (run with
/// `--release -- --ignored`).
#[test]
#[ignore]
fn review3_bench_event_load() {
    let env = Env::new("review3-bench");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    for i in 1..=40 {
        d.add(i, &format!("app{i}.exe"));
    }
    let mut m = env.manager(d);
    m.start();
    let (tx, rx) = crossbeam_channel::unbounded();
    let n = 200_000u64;
    for i in 0..n {
        let kind = match i % 4 {
            0 => RawKind::Destroyed,
            1 => RawKind::NameChanged,
            2 => RawKind::LocationChanged,
            _ => RawKind::Hidden,
        };
        let w = if i % 4 == 2 { WindowId(1 + i % 40) } else { WindowId(100_000 + i) };
        tx.send(Msg::Raw(RawEvent { kind, window: w })).unwrap();
    }
    tx.send(Msg::Shutdown("bench")).unwrap();
    let t = std::time::Instant::now();
    let _ = m.run(&rx);
    let el = t.elapsed();
    eprintln!("{n} messages in {el:?} = {:.2} us/msg", el.as_secs_f64() * 1e6 / n as f64);

    // Title changes of managed windows with a subscriber (the bar): snapshot per change.
    let env = Env::new("review3-bench2");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    for i in 1..=40 {
        d.add(i, &format!("app{i}.exe"));
    }
    let (ntx, mut nrx) = broadcast::channel(1024);
    let mut m = Manager::new(d, env.loaded(), env.options(), ntx, None).unwrap();
    m.start();
    let n = 20_000u64;
    let t = std::time::Instant::now();
    for i in 0..n {
        let w = WindowId(1 + i % 40);
        m.platform.windows.get_mut(&w).unwrap().info.title = format!("title {i}");
        m.handle(Msg::Raw(RawEvent { kind: RawKind::NameChanged, window: w }));
        m.flush();
        while nrx.try_recv().is_ok() {}
    }
    let el = t.elapsed();
    eprintln!("{n} managed title changes in {el:?} = {:.2} us/msg", el.as_secs_f64() * 1e6 / n as f64);
}

/// A hand-edited or version-skewed (but parseable) session file must not crash the start.
#[test]
fn review3_odd_session_file_does_not_crash_start() {
    let cases = [
        r#"{"version":1,"monitors":[{"id":"MON0","focused_workspace":99,"workspaces":[{"name":"1","layout":"bsp","monocle":true,"tiling":false,"containers":[{"windows":[1,1,2],"focused":99}],"floating":[2],"focused":42}]},{"id":"MON0","focused_workspace":0,"workspaces":[]}],"sticky":[1],"scratchpad":[2],"hidden":[1,2],"windows":[{"id":1,"exe":"a.exe"},{"id":2,"exe":"b.exe"}]}"#,
        r#"{"version":1,"monitors":[{"id":"MON0","focused_workspace":0,"workspaces":[{"name":"1","layout":"columns","container_padding":2147483647,"workspace_padding":-2147483648,"containers":[{"windows":[1]},{"windows":[2]}],"floating":[],"focused":0}]}],"windows":[{"id":1,"exe":"a.exe"},{"id":2,"exe":"b.exe"}]}"#,
        r#"{"version":1,"monitors":[{"id":"GONE","focused_workspace":5,"workspaces":[{"name":"x","layout":"custom:missing","containers":[{"windows":[1,2]}],"floating":[1],"focused":3}]}],"sticky":[2],"windows":[{"id":1,"exe":"a.exe"},{"id":2,"exe":"b.exe"}]}"#,
    ];
    for (i, text) in cases.iter().enumerate() {
        let env = Env::new(&format!("review3-odd-{i}"));
        env.write_config(BASE_CONFIG);
        let parsed: Result<tessera_core::snapshot::SessionState, _> = serde_json::from_str(text);
        let Ok(_) = parsed else {
            eprintln!("case {i} does not parse: {:?}", parsed.err());
            continue;
        };
        std::fs::write(env.dir.join("session.json"), text).unwrap();
        let mut d = Desktop::with_monitors(1);
        d.add(1, "a.exe");
        d.add(2, "b.exe");
        let mut m = env.manager(d);
        let r = catch_unwind(AssertUnwindSafe(|| m.start()));
        assert!(r.is_ok(), "case {i}: start() panicked");
        m.wm().check_invariants().unwrap_or_else(|e| panic!("case {i}: {e}"));
    }
}

/// A managed window is cloaked by the shell (moved to another virtual desktop). It stays in the
/// layout of the current desktop and keeps its tile (a hole).
#[test]
fn review3_cloaked_window_keeps_its_tile() {
    let env = Env::new("review3-cloak");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.windows.get_mut(&b).unwrap().info.flags.cloaked = true;
    raw(&mut m, RawKind::Cloaked, b);
    advance(&mut m, 1_000);
    let ra = m.platform.windows[&a].info.rect;
    eprintln!("managed b: {}, a = {ra:?}", m.wm().is_managed(b));
    assert!(!m.wm().is_managed(b) || ra.width > 1800, "the cloaked window still occupies a tile: a = {ra:?}");
}

/// Minimize-hiding with realistic echoes (the fake itself does not model this mode).
#[test]
fn review3_minimize_hiding_echoes() {
    let env = Env::new("review3-minhide");
    env.write_config(&format!("[general]\nwindow_hiding = \"minimize\"\n{BASE_CONFIG}"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    assert!(matches!(command(&mut m, "send-to-workspace 1"), Response::Ok { .. }));
    assert!(m.platform.applied.contains(&Effect::Hide(b)));
    // SW_SHOWMINNOACTIVE: visible but iconic; the echo arrives late.
    {
        let f = &mut m.platform.windows.get_mut(&b).unwrap().info.flags;
        f.visible = true;
        f.minimized = true;
    }
    advance(&mut m, 4_000);
    raw(&mut m, RawKind::MinimizeStart, b);
    assert!(m.wm().is_managed(b));
    command(&mut m, "focus-workspace 1");
    assert!(m.platform.visible(b));
    raw(&mut m, RawKind::MinimizeEnd, b);
    let snapshot = m.wm().snapshot();
    let ws1: Vec<WindowId> =
        snapshot.monitors[0].workspaces[1].containers.iter().flat_map(|c| &c.windows).map(|w| w.id).collect();
    assert_eq!(ws1, vec![b], "b is still on workspace 2");
    command(&mut m, "focus-workspace 0");
    assert!(m.wm().is_managed(a));
}

/// Monitor hot-plug through the manager: unplug, a burst of notifications, replug.
#[test]
fn review3_hotplug_roundtrip_and_resume() {
    let env = Env::new("review3-hotplug");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    command(&mut m, "move-to-monitor 1");
    let second = m.platform.monitors[1].clone();
    m.platform.monitors.truncate(1);
    for _ in 0..5 {
        m.handle(Msg::DisplayChanged);
        advance(&mut m, 100);
    }
    advance(&mut m, 600);
    assert_eq!(m.wm().monitors().len(), 1);
    assert!(m.platform.visible(b) && m.platform.windows[&b].info.rect.x < 1920, "b rescued");
    // Sleep: the monitor comes back while the machine is suspended; resume.
    m.platform.monitors.push(second);
    m.handle(Msg::Resumed);
    advance(&mut m, 600);
    assert_eq!(m.wm().monitors().len(), 2);
    let rb = m.platform.windows[&b].info.rect;
    assert!(rb.x >= 1920, "b returns to its monitor: {rb:?}");
    assert!(m.wm().is_managed(a));
}

/// A reload adds an ignore rule for a window that is hidden on another workspace.
#[test]
fn review3_reload_with_ignore_rule_for_hidden_window() {
    let env = Env::new("review3-ignore");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    command(&mut m, "send-to-workspace 1");
    assert!(!m.platform.visible(b));
    env.write_config(&format!("{BASE_CONFIG}\n[[rules]]\nexe = \"b.exe\"\naction = \"ignore\"\n"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    eprintln!("managed: {}, visible: {}", m.wm().is_managed(b), m.platform.visible(b));
    assert!(m.wm().is_managed(b) || m.platform.visible(b), "b is hidden and no longer managed");
}

/// A reload with a rule that manages an open window the heuristics ignored (a layered Electron
/// window, like Claude Desktop's) manages it at once; a window the user unmanaged stays unmanaged.
#[test]
fn reload_with_a_rule_manages_open_ignored_windows() {
    let env = Env::new("reload-layered");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let app = d.add(1, "app.exe");
    d.windows.get_mut(&app).unwrap().info.flags.layered = true;
    let other = d.add(2, "other.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(!m.wm().is_managed(app), "layered windows are ignored without the option");
    m.platform.foreground = Some(other);
    raw(&mut m, RawKind::Foreground, other);
    command(&mut m, "unmanage");
    assert!(!m.wm().is_managed(other));
    let rules =
        "[[rules]]\nexe = \"app.exe\"\noptions = [\"layered\"]\n[[rules]]\nexe = \"other.exe\"\naction = \"tile\"\n";
    env.write_config(&format!("{BASE_CONFIG}{rules}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app), "the new rule manages the open window");
    assert!(!m.wm().is_managed(other), "a window the user unmanaged stays unmanaged");
}

/// Minimize-hiding: does the core ask the platform to restore a window that Tessera currently
/// hides by minimizing it? (WinPlatform::restore checks IsWindowVisible, which is true for
/// minimized windows, and would un-minimize = show it.)
#[test]
fn review3_restore_of_window_hidden_by_minimizing() {
    let env = Env::new("review3-minrestore");
    env.write_config(&format!("[general]\nwindow_hiding = \"minimize\"\n{BASE_CONFIG}"));
    let mut d = Desktop::with_monitors(2);
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    command(&mut m, "move-to-monitor 1");
    // The user maximizes b natively.
    m.platform.windows.get_mut(&b).unwrap().info.flags.maximized = true;
    raw(&mut m, RawKind::LocationChanged, b);
    assert!(m.wm().window_info(b).unwrap().flags.maximized);
    // Switch monitor 1 to its second workspace: b is hidden by minimizing.
    m.platform.foreground = Some(b);
    raw(&mut m, RawKind::Foreground, b);
    command(&mut m, "focus-workspace 1");
    assert!(m.hidden().contains(&b), "b is hidden");
    {
        let f = &mut m.platform.windows.get_mut(&b).unwrap().info.flags;
        f.visible = true;
        f.minimized = true;
    }
    raw(&mut m, RawKind::MinimizeStart, b);
    // Monitor 1 disappears.
    let mark = m.platform.applied.len();
    m.platform.monitors.truncate(1);
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 600);
    let effects = m.platform.applied[mark..].to_vec();
    eprintln!("{effects:?}");
    let restore = effects.iter().position(|e| *e == Effect::Restore(b));
    let show = effects.iter().position(|e| *e == Effect::Show(b));
    assert!(
        restore.is_none() || show.is_some_and(|s| Some(s) < restore) || !m.hidden().contains(&b),
        "Restore(b) while b is hidden by minimizing: {effects:?}"
    );
}

/// A window that opens maximized gets Unmaximize and Position in the same flush. The executor
/// must not measure the invisible borders between the two (the window is still zoomed because
/// ShowWindowAsync has not been processed yet); `WinPlatform::measure_offsets` skips zoomed
/// windows and schedules a fix-up instead.
#[test]
fn review3_window_opening_maximized_gets_unmaximize_then_position() {
    let env = Env::new("review3-maxopen");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let a = m.platform.add(1, "a.exe");
    m.platform.windows.get_mut(&a).unwrap().info.flags.maximized = true;
    let mark = m.platform.applied.len();
    raw(&mut m, RawKind::Shown, a);
    let effects = m.platform.applied[mark..].to_vec();
    eprintln!("{effects:?}");
    let r = effects.iter().position(|e| *e == Effect::Unmaximize(a));
    let p = effects.iter().position(|e| matches!(e, Effect::Position { window, .. } if *window == a));
    assert!(r.is_some() && p.is_some() && r < p, "{effects:?}");
}

#[test]
fn application_specific_hotkeys_pass_keys_to_the_application() {
    let env = Env::new("pass-through");
    env.write_config(&format!(
        "{BASE_CONFIG}[hotkeys.bindings.\"alt+h\"]\ndefault = \"focus left\"\napps = {{ \"term.exe\" = \"pass\" }}\n"
    ));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let term = d.add(2, "term.exe");
    let mut m = env.manager(d);
    m.start();
    assert_eq!(m.platform.foreground, Some(term));
    m.handle(Msg::Hotkey("alt+h".parse().unwrap()));
    m.flush();
    assert_eq!(m.platform.passed, vec!["alt+h".parse::<Hotkey>().unwrap()], "the terminal gets the keys");
    assert_eq!(m.platform.foreground, Some(term), "no command ran");
    // In another application the binding runs its default command.
    m.platform.foreground = Some(a);
    raw(&mut m, RawKind::Foreground, a);
    m.handle(Msg::Hotkey("alt+h".parse().unwrap()));
    m.flush();
    assert_eq!(m.platform.passed.len(), 1);
}

// ------------------------------------------------------------------------------------------------
// Regression tests for the findings of the asynchronous desktop simulation (`sim.rs`). Windows
// executes requests asynchronously; `Desktop::stalled` holds them back like a busy application.
// ------------------------------------------------------------------------------------------------

/// Windows hidden while Tessera starts (a rule, the inactive workspaces of the session) stay on
/// the crash recovery list although their applications have not processed the request yet: the
/// start used to drop them again because they still looked visible.
#[test]
fn sim_windows_hidden_during_start_are_kept_for_crash_recovery() {
    let env = Env::new("sim-start-hidden");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"b.exe\"\nworkspace = \"2\"\n"));
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    d.stalled.insert(b);
    let mut m = env.manager(d);
    m.start();
    assert!(m.platform.applied.contains(&Effect::Hide(b)));
    assert!(m.platform.visible(b), "the application has not processed the request yet");
    assert_eq!(ids(&recovery(&m).hidden), vec![b], "a crash now would leave b hidden for good");
    assert!(m.options.hidden_mirror.lock().unwrap().contains_key(&b));
}

/// The recovery file of a previous instance (before a reboot) names the handle of a window that
/// this start hides, as another window. The entry kept the old identity, so the start dropped it
/// as a reused handle: a crash right afterwards left the window hidden for good.
#[test]
fn sim_window_hidden_during_start_replaces_a_stale_recovery_entry() {
    let env = Env::new("sim-start-stale-entry");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"b.exe\"\nworkspace = \"2\"\n"));
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    d.stalled.insert(b);
    let old = SessionWindow { id: b, exe: "old.exe".into(), pid: 4242, process_started: 1 };
    let state = RecoveryState { version: RecoveryState::VERSION, hidden: vec![old], ..RecoveryState::default() };
    store::save_json(&env.dir.join("recovery.json"), &state).unwrap();
    let mut m = env.manager(d);
    m.start();
    assert!(m.platform.applied.contains(&Effect::Hide(b)));
    let hidden = recovery(&m).hidden;
    assert_eq!(ids(&hidden), vec![b], "a crash now would leave b hidden for good");
    assert_eq!(hidden[0].exe, "b.exe");
}

/// A window Tessera hid, that showed itself and then closed to the notification area, is its
/// application's: it must not be shown at a stop (nor by the panic hook or after a crash). The
/// recovery list used to keep it.
#[test]
fn sim_window_hidden_by_its_application_later_is_not_shown_at_stop() {
    let env = Env::new("sim-tracked");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    command(&mut m, "send-to-workspace 1");
    raw(&mut m, RawKind::Hidden, a);
    assert!(m.hidden().contains(&a));
    // The application shows itself (Tessera follows it), then closes to the tray.
    m.platform.windows.get_mut(&a).unwrap().info.flags.visible = true;
    raw(&mut m, RawKind::Shown, a);
    assert!(m.wm().is_managed(a));
    m.platform.windows.get_mut(&a).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Hidden, a);
    assert!(!m.wm().is_managed(a));
    assert!(m.hidden().is_empty() && recovery(&m).hidden.is_empty(), "still listed as hidden by Tessera");
    assert!(m.options.hidden_mirror.lock().unwrap().is_empty());
    let mark = m.platform.applied.len();
    m.shutdown();
    assert!(!m.platform.applied[mark..].contains(&Effect::Show(a)), "the tray window was shown");
}

/// The session file is written lazily, the recovery file at once. A window the session lists as
/// hidden that the recovery file no longer lists was shown since; here the user minimized it
/// afterwards, and the next instance must leave it minimized.
#[test]
fn sim_recovery_file_overrides_the_hidden_windows_of_an_older_session() {
    let env = Env::new("sim-stale-session");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    command(&mut m, "send-to-workspace 1");
    raw(&mut m, RawKind::Hidden, b);
    m.save_session();
    command(&mut m, "focus-workspace 1");
    raw(&mut m, RawKind::Shown, b);
    assert!(m.platform.visible(b));
    assert!(!ids(&recovery(&m).hidden).contains(&b), "shown again: no longer on the recovery list");
    // The user minimizes b, and the process dies before the session is saved again.
    let Manager { platform: mut desktop, .. } = m;
    desktop.windows.get_mut(&b).unwrap().info.flags.minimized = true;
    let mut m = env.manager(desktop);
    m.start();
    m.shutdown();
    assert!(m.platform.windows[&b].info.flags.minimized, "the user's minimize was undone");
}

/// After an internal error the state machine restarts with what the process knows: the state
/// files (written by a background thread, maybe not yet) are not read again. A stale recovery
/// file used to make the restart show windows again.
#[test]
fn sim_panic_recovery_does_not_reread_the_state_files() {
    let env = Env::new("sim-panic-files");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let tray = d.add(2, "tray.exe");
    d.windows.get_mut(&tray).unwrap().info.flags.visible = false;
    d.foreground = Some(a);
    let explode = Arc::clone(&d.explode);
    let mut m = env.manager(d);
    m.start();
    // An outdated recovery file lists the window its application has hidden by now.
    let stale = RecoveryState {
        version: RecoveryState::VERSION,
        hidden: vec![SessionWindow::of(&m.platform.info(tray).unwrap())],
        ..RecoveryState::default()
    };
    assert!(m.writer.flush(Duration::from_secs(10)));
    store::save_json(&env.dir.join("recovery.json"), &stale).unwrap();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    explode.store(true, Ordering::SeqCst);
    let result = catch_unwind(AssertUnwindSafe(|| m.handle(Msg::Raw(RawEvent { kind: RawKind::Shown, window: a }))));
    std::panic::set_hook(previous);
    assert!(result.is_err());
    m.recover_from_panic();
    assert!(!m.platform.applied.contains(&Effect::Show(tray)), "a window its application hid was shown");
}

/// The recovery file records how windows were hidden and the next instance tells its executor:
/// a window hidden by minimizing is restored even if the next instance hides with `SW_HIDE`
/// (`window_hiding` changed, or the configuration is broken and the default applies).
#[test]
fn sim_recovery_file_records_how_windows_were_hidden() {
    let env = Env::new("sim-hidden-how");
    env.write_config(&format!("[general]\nwindow_hiding = \"minimize\"\n{BASE_CONFIG}"));
    let mut d = Desktop::with_monitors(1);
    d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    command(&mut m, "send-to-workspace 1");
    let saved = recovery(&m);
    assert_eq!((ids(&saved.hidden), saved.minimized), (vec![b], vec![b]));
    // Minimize-hiding: b is minimized, not invisible. Tessera crashes; hide-hiding next time.
    let Manager { platform: mut desktop, .. } = m;
    let f = &mut desktop.windows.get_mut(&b).unwrap().info.flags;
    f.visible = true;
    f.minimized = true;
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(desktop);
    m.start();
    // (Adopted again when it is shown: the executor shows windows the way they were hidden.)
    let mut adopted = m.platform.adopted.clone();
    adopted.dedup();
    assert_eq!(adopted, vec![(b, HidingBehaviour::Minimize)]);
}

/// The hidden-window mirror of the panic hook follows the recovery list once the start has dealt
/// with the windows a previous instance hid (a hide during the start mirrored them already).
#[test]
fn sim_panic_hook_mirror_drops_windows_recovered_at_start() {
    let env = Env::new("sim-mirror");
    env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"b.exe\"\nworkspace = \"2\"\n"));
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    // The crashed instance hid a; it is visible again by now.
    let state = RecoveryState {
        version: RecoveryState::VERSION,
        hidden: vec![SessionWindow::of(&d.info(a).unwrap())],
        ..RecoveryState::default()
    };
    store::save_json(&env.dir.join("recovery.json"), &state).unwrap();
    let mut m = env.manager(d);
    m.start();
    assert_eq!(m.hidden(), BTreeSet::from([b]));
    let mirrored: BTreeSet<WindowId> = m.options.hidden_mirror.lock().unwrap().keys().copied().collect();
    assert_eq!(mirrored, BTreeSet::from([b]), "the panic hook would show a");
}

/// The shell cloaks and uncloaks a window (a virtual desktop switch there and back) while
/// Tessera's hide request is still queued. The stale cloak notification used to consume the
/// expectation of the hide, the uncloak looked like the window showing itself, and Tessera's own
/// hide then looked like the application's: the window was lost.
#[test]
fn sim_stale_cloak_notification_is_not_the_echo_of_tesseras_hide() {
    let env = Env::new("sim-cloak");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let a = d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.stalled.insert(a);
    command(&mut m, "focus-workspace 1");
    assert!(m.platform.applied.contains(&Effect::Hide(a)) && m.platform.visible(a));
    raw(&mut m, RawKind::Cloaked, a);
    raw(&mut m, RawKind::Uncloaked, a);
    // The application processes the hide now.
    m.platform.stalled.clear();
    m.platform.windows.get_mut(&a).unwrap().info.flags.visible = false;
    raw(&mut m, RawKind::Hidden, a);
    assert!(m.wm().is_managed(a), "a is hidden by Tessera but no longer managed");
    assert!(m.wm().hidden_windows().any(|w| w == a));
    assert_eq!(m.wm().monitors()[0].focused_workspace, 1);
}

const COMMUNITY: &str = r#"{
    "Calculator": {"floating": [{"kind": "Exe", "id": "calc.exe", "matching_strategy": "Equals"}]},
    "Ghost": {"ignore": [{"kind": "Exe", "id": "ghost.exe", "matching_strategy": "Equals"}]},
    "Mine": {"ignore": [{"kind": "Exe", "id": "mine.exe", "matching_strategy": "Equals"}]}
}"#;

fn community_cache(text: &str) -> tessera_config::community::Cache {
    tessera_config::community::Cache {
        version: tessera_config::community::CACHE_VERSION,
        source: tessera_config::community::DEFAULT_URL.into(),
        fetched_at: 1_700_000_000,
        checked_at: 1_700_000_000,
        etag: None,
        last_modified: None,
        entries: tessera_config::community::count_entries(text),
        text: text.into(),
    }
}

fn write_community_cache(env: &Env, text: &str) {
    std::fs::write(env.dir.join("community-rules.json"), serde_json::to_vec(&community_cache(text)).unwrap()).unwrap();
}

fn community_status(m: &mut Manager<Desktop>) -> tessera_config::community::CommunityStatus {
    let Response::Json { value } = ipc(m, Request::CommunityRules) else { panic!("expected json") };
    serde_json::from_value(value).unwrap()
}

/// A manager with the community rules updater thread (its HTTP answers come from
/// `Desktop::http`) and the receiver of its messages.
fn community_manager(env: &Env, desktop: Desktop) -> (Manager<Desktop>, crossbeam_channel::Receiver<Msg>) {
    let (tx, rx) = crossbeam_channel::unbounded();
    let (notifications, _) = broadcast::channel(16);
    let options = Options { community_updates: true, ..env.options() };
    (Manager::new(desktop, env.loaded(), options, notifications, Some(tx)).unwrap(), rx)
}

/// Handles the manager's messages (from the updater thread) until `done` holds.
fn pump_until(
    m: &mut Manager<Desktop>,
    rx: &crossbeam_channel::Receiver<Msg>,
    what: &str,
    done: impl Fn(&Manager<Desktop>) -> bool,
) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done(m) {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(msg) => {
                m.handle(msg);
                m.flush();
            }
            Err(e) => panic!("{what}: {e}"),
        }
    }
}

fn http_ok(d: &Desktop, text: &str) {
    d.http.lock().unwrap().push_back(Ok(crate::community::HttpResponse {
        status: 200,
        etag: Some("\"x\"".into()),
        last_modified: None,
        body: text.as_bytes().to_vec(),
    }));
}

/// The cached community rules are compiled on the updater thread and apply from the start,
/// below the configured rules (a user rule wins over a community `ignore`); `exclude`, `enabled`
/// and new versions take effect on the managed windows too.
#[test]
fn community_rules_apply_below_the_configured_rules() {
    let env = Env::new("community");
    let user_rule = "[[rules]]\nexe = \"mine.exe\"\naction = \"manage\"\n";
    env.write_config(&format!("{BASE_CONFIG}{user_rule}"));
    write_community_cache(&env, COMMUNITY);
    let mut d = Desktop::with_monitors(1);
    let calc = d.add(1, "calc.exe");
    let ghost = d.add(2, "ghost.exe");
    let mine = d.add(3, "mine.exe");
    let (mut m, rx) = community_manager(&env, d);
    m.start();
    assert_eq!(m.wm().community_rules().len(), 3, "compiled on the updater thread, applied before the windows");
    assert!(matches!(m.wm().locate(calc), Some(tessera_core::wm::Location::Floating { .. })), "community float");
    assert!(!m.wm().is_managed(ghost), "community ignore");
    assert!(m.wm().is_managed(mine), "the user's manage rule wins over the community ignore");
    let status = community_status(&mut m);
    assert!(status.enabled && !status.locked);
    assert_eq!((status.entries, status.rules, status.excluded), (3, 3, 0));
    assert_eq!(status.last_check, Some(1_700_000_000));
    assert_eq!(status.overridden.len(), 1, "{:?}", status.overridden);
    assert_eq!((status.overridden[0].entry.as_str(), status.overridden[0].instead.as_str()), ("Mine", "manage"));

    // Excluding an entry removes its rules: the window it ignored is managed now (P8-N1).
    env.write_config(&format!("{BASE_CONFIG}{user_rule}[community_rules]\nexclude = [\"Ghost\"]\n"));
    m.handle(Msg::ConfigChanged);
    assert!(community_status(&mut m).preparing, "the updater converts the rules again");
    pump_until(&mut m, &rx, "exclude", |m| m.wm().community_rules().len() == 2);
    assert!(m.wm().is_managed(ghost), "managed once the community no longer ignores it");
    let status = community_status(&mut m);
    assert_eq!((status.rules, status.excluded, status.preparing), (2, 1, false));

    // A new version (downloaded by the updater thread) replaces the rules; a managed window it
    // ignores now is released (P8-N1).
    let v2 = COMMUNITY.replace(
        "\"Ghost\"",
        "\"Zoom\": {\"ignore\": [{\"kind\": \"Exe\", \"id\": \"zoom.exe\"}]},\n\"Calc\": {\"ignore\": [{\"kind\": \"Exe\", \"id\": \"calc.exe\"}]},\n\"Ghost\"",
    );
    http_ok(&m.platform, &v2);
    let Response::Ok { .. } = ipc(&mut m, Request::UpdateCommunityRules) else { panic!("expected ok") };
    pump_until(&mut m, &rx, "download", |m| m.wm().community_rules().len() == 4);
    assert!(!m.wm().is_managed(calc), "released: the new version ignores it");
    assert!(m.platform.visible(calc), "and it stays visible");

    // Disabled: no community rules at once, and `rules update` is refused.
    env.write_config(&format!("{BASE_CONFIG}{user_rule}[community_rules]\nenabled = false\n"));
    m.handle(Msg::ConfigChanged);
    assert!(m.wm().community_rules().is_empty());
    let Response::Error { message } = ipc(&mut m, Request::UpdateCommunityRules) else { panic!("expected an error") };
    assert!(message.contains("disabled ([community_rules] enabled = false)"), "{message}");
    let status = community_status(&mut m);
    assert!(!status.enabled && status.next_check.is_none());
    // Enabled again: the cache applies again.
    env.write_config(&format!("{BASE_CONFIG}{user_rule}"));
    m.handle(Msg::ConfigChanged);
    pump_until(&mut m, &rx, "enabled again", |m| m.wm().community_rules().len() == 5);
}

/// Without a cache Tessera runs without community rules; the first download applies to the
/// windows that are managed already (P8-N1); a configuration that cannot be loaded keeps them.
/// Without the updater thread `rules update` says so.
#[test]
fn community_rules_without_cache_or_with_broken_configuration() {
    let env = Env::new("community-none");
    env.write_config(BASE_CONFIG);
    std::fs::write(env.dir.join("community-rules.json"), b"{ broken").unwrap();
    let mut d = Desktop::with_monitors(1);
    let ghost = d.add(1, "ghost.exe");
    let calc = d.add(2, "calc.exe");
    let (mut m, rx) = community_manager(&env, d);
    m.start();
    assert!(m.wm().community_rules().is_empty());
    assert!(m.wm().is_managed(ghost));
    assert!(matches!(m.wm().locate(calc), Some(tessera_core::wm::Location::Tiled { .. })));
    let status = community_status(&mut m);
    assert_eq!((status.rules, status.last_check), (0, None));
    http_ok(&m.platform, COMMUNITY);
    let Response::Ok { .. } = ipc(&mut m, Request::UpdateCommunityRules) else { panic!("expected ok") };
    pump_until(&mut m, &rx, "download", |m| m.wm().community_rules().len() == 3);
    assert!(!m.wm().is_managed(ghost), "released");
    assert!(matches!(m.wm().locate(calc), Some(tessera_core::wm::Location::Floating { .. })), "floated");
    env.write_config("[community_rules]\ninterval_hours = 0\n");
    m.handle(Msg::ConfigChanged);
    assert_eq!(m.wm().community_rules().len(), 3, "an invalid configuration changes nothing");

    let env = Env::new("community-no-updater");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let Response::Error { message } = ipc(&mut m, Request::UpdateCommunityRules) else { panic!("expected an error") };
    assert_eq!(message, crate::community::NOT_RUNNING);
}

/// P8-N5: after an internal error the restarted window manager keeps the compiled community
/// rules (the same layer, not compiled again) and applies them to the windows it manages again.
#[test]
fn community_rules_survive_the_restart_after_an_internal_error() {
    let env = Env::new("community-panic");
    env.write_config(BASE_CONFIG);
    write_community_cache(&env, COMMUNITY);
    let mut d = Desktop::with_monitors(1);
    let calc = d.add(1, "calc.exe");
    let ghost = d.add(2, "ghost.exe");
    let other = d.add(3, "other.exe");
    let explode = Arc::clone(&d.explode);
    let (mut m, _rx) = community_manager(&env, d);
    m.start();
    let layer = Arc::clone(m.wm().community_rules());
    assert_eq!(layer.len(), 3);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    explode.store(true, Ordering::SeqCst);
    let result =
        catch_unwind(AssertUnwindSafe(|| m.handle(Msg::Raw(RawEvent { kind: RawKind::Shown, window: other }))));
    std::panic::set_hook(previous);
    assert!(result.is_err());
    m.recover_from_panic();
    assert!(Arc::ptr_eq(m.wm().community_rules(), &layer), "the compiled layer is reused");
    assert!(matches!(m.wm().locate(calc), Some(tessera_core::wm::Location::Floating { .. })));
    assert!(!m.wm().is_managed(ghost));
    assert!(m.wm().is_managed(other));
    assert_eq!(community_status(&mut m).rules, 3);
}

/// The machine policy (a real `policy.toml`) can switch the community rules off; the user file
/// cannot switch them on.
#[test]
fn community_rules_can_be_disabled_by_policy() {
    let env = Env::new("community-policy");
    env.write_config(&format!("{BASE_CONFIG}[community_rules]\nenabled = true\n"));
    std::fs::write(env.dir.join("policy.toml"), "[community_rules]\nenabled = false\n").unwrap();
    write_community_cache(&env, COMMUNITY);
    let sources = tessera_config::Sources {
        machine_defaults: None,
        user: env.dir.join("tessera.toml"),
        policy: Some(env.dir.join("policy.toml")),
    };
    let loaded = tessera_config::load_from_with(&sources, &tessera_config::LoadOptions::unverified()).unwrap();
    assert!(!loaded.config.community_rules.enabled);
    let (tx, _) = broadcast::channel(16);
    let (msg_tx, _msg_rx) = crossbeam_channel::unbounded();
    let options = Options { community_updates: true, ..env.options() };
    let mut m = Manager::new(Desktop::with_monitors(1), loaded, options, tx, Some(msg_tx)).unwrap();
    m.start();
    assert!(m.wm().community_rules().is_empty());
    let status = community_status(&mut m);
    assert!(!status.enabled && status.locked);
    let Response::Error { message } = ipc(&mut m, Request::UpdateCommunityRules) else { panic!("expected an error") };
    assert!(message.contains("disabled by the machine policy"), "{message}");
}

/// The tests of the review of phase 8, attempt 2 that use this simulated desktop.
#[path = "tests_p8a2.rs"]
mod review_p8a2;

/// Regression tests for the findings of the review of phase 8, attempt 3.
#[path = "tests_p8a3.rs"]
mod review_p8a3;

/// Tests of the review of phase 3, attempt 11 (changed rules apply to open windows).
#[path = "tests_p3v11.rs"]
mod review_p3v11;

/// The updates of Tessera in the manager (the update thread itself: `updater::tests`).
#[path = "tests_update.rs"]
mod update;

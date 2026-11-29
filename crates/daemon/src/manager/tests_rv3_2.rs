//! Tests of the phase 3 review, attempt 2 (`docs/reviews/phase-3-attempt-2.md`), taken over
//! from `review-tests/phase-3-attempt-2.rs` into the crate's tests. Run them with
//! `cargo test -p tessera-daemon review_p3v2 -- --nocapture`.
//!
//! Tests whose name ends in `_bug` failed on the reviewed commit (b7720c3) and demonstrate a
//! finding; they pass since the fixes. The other tests document behaviour that a finding relies
//! on (evidence).
//!
//! Changes to the reviewer's version, all of them mirror updates for the fixed executor (the
//! assertions are unchanged, except where noted):
//!
//! * `replay_positions` (F-1) runs the executor's own position logic
//!   (`crate::motion::plan_position` and the mover's `MoverState`) instead of a copy of the old
//!   rule; every position request now supersedes a pending fix-up.
//! * `Desk` implements `Platform::moved_by_user` (F-5): the executor forgets the frame it last
//!   requested for a window the user moves.
//! * `review_p3v2_unrelated_notifications_query_the_window` counts per notification: the hide
//!   of the foreground window is queried too now (F-2), so that `manage` never acts on a stale
//!   state.
//!
//! `Desk` is a synchronous fake desktop. Unlike `manager::tests::Desktop` it mirrors the parts of
//! the Windows executor (`win::platform::WinPlatform`) that the findings depend on: the `hidden`
//! map (platform.rs:157, set by `hide`/`adopt_hidden`, cleared by `show`/`forget_window`), the
//! deferred unmaximize and restore of hidden windows (platform.rs:357-382), the `targets` used by
//! mouse-follows-focus (platform.rs:155, 235, 393) and the hiding behaviour (`SW_HIDE` vs.
//! minimizing).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tessera_config::Hotkey;
use tessera_core::settings::HidingBehaviour;
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use super::*;
use crate::hotkeys::KeyBinding;
use crate::msg::{IpcCall, Msg, RawEvent, RawKind};
use crate::platform::{Companion, Platform, TrayStatus};

// ------------------------------------------------------------------------------------------------
// The fake desktop
// ------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Desk {
    now: Cell<u64>,
    windows: BTreeMap<WindowId, WindowInfo>,
    z: Vec<WindowId>,
    foreground: Option<WindowId>,
    monitors: Vec<MonitorInfo>,
    cursor: Point,
    hiding: HidingBehaviour,
    /// Effects with the time they were applied.
    applied: Vec<(u64, Effect)>,
    /// Hotkey and pass-through calls in order.
    calls: Vec<String>,
    /// The currently registered hotkeys.
    hotkeys: Vec<KeyBinding>,
    /// Number of `window_info` calls.
    window_info_calls: usize,
    /// `forget_window` calls.
    forgotten: Vec<WindowId>,
    /// Mirror of `WinPlatform::hidden`.
    exec_hidden: BTreeMap<WindowId, HidingBehaviour>,
    /// Mirror of `WinPlatform::deferred_unmaximize`.
    deferred_unmaximize: BTreeSet<WindowId>,
    /// Mirror of `WinPlatform::targets`.
    targets: BTreeMap<WindowId, Rect>,
    /// Mirror of `WinPlatform::deferred_restore`.
    deferred_restore: BTreeSet<WindowId>,
}

fn monitor(i: i32) -> MonitorInfo {
    MonitorInfo {
        id: format!("MON{i}"),
        name: format!("Monitor {i}"),
        serial: String::new(),
        rect: Rect::new(i * 1920, 0, 1920, 1080),
        work_area: Rect::new(i * 1920, 0, 1920, 1040),
        dpi: 96,
        primary: i == 0,
    }
}

impl Desk {
    fn new(monitors: i32) -> Self {
        Self { monitors: (0..monitors).map(monitor).collect(), ..Self::default() }
    }

    /// An ordinary application window; it becomes the foreground window.
    fn add(&mut self, id: u64, exe: &str) -> WindowId {
        let w = WindowId(id);
        let info = WindowInfo {
            id: w,
            pid: u32::try_from(id).unwrap_or(0) + 1000,
            title: format!("{exe} {id}"),
            class: "AppClass".into(),
            exe: exe.into(),
            path: format!("C:\\Apps\\{exe}"),
            rect: Rect::new(100, 100, 400, 300),
            flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
            process_started: id * 10,
        };
        self.windows.insert(w, info);
        self.z.retain(|x| *x != w);
        self.z.insert(0, w);
        self.foreground = Some(w);
        w
    }

    /// A borderless fullscreen popup (a game): not managed automatically.
    fn add_game(&mut self, id: u64) -> WindowId {
        let w = self.add(id, "game.exe");
        let info = self.windows.get_mut(&w).expect("added");
        info.flags = WindowFlags { visible: true, popup: true, fullscreen: true, ..WindowFlags::default() };
        info.rect = Rect::new(0, 0, 1920, 1080);
        w
    }

    fn flags(&mut self, w: WindowId) -> &mut WindowFlags {
        &mut self.windows.get_mut(&w).expect("window exists").flags
    }

    fn effects(&self) -> Vec<Effect> {
        self.applied.iter().map(|(_, e)| e.clone()).collect()
    }
}

impl Platform for Desk {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
    fn window_info(&mut self, window: WindowId) -> Option<WindowInfo> {
        self.window_info_calls += 1;
        self.windows.get(&window).cloned()
    }
    fn is_window(&mut self, window: WindowId) -> bool {
        self.windows.contains_key(&window)
    }
    fn is_maximized(&mut self, window: WindowId) -> bool {
        self.windows.get(&window).is_some_and(|i| i.flags.maximized)
    }
    fn is_fullscreen(&mut self, window: WindowId) -> bool {
        self.windows.get(&window).is_some_and(|i| i.flags.fullscreen)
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
    fn configure(&mut self, settings: &WmSettings) {
        self.hiding = settings.general.window_hiding;
    }
    fn apply(&mut self, effect: &Effect) {
        self.applied.push((self.now.get(), effect.clone()));
        match *effect {
            Effect::Position { window, rect, .. } => {
                if let Some(info) = self.windows.get_mut(&window) {
                    // platform.rs:235: recorded before the minimized check.
                    self.targets.insert(window, rect);
                    if !info.flags.minimized {
                        info.rect = rect;
                    }
                }
            }
            Effect::Hide(w) => {
                // platform.rs:337-355.
                self.exec_hidden.insert(w, self.hiding);
                let hiding = self.hiding;
                if let Some(info) = self.windows.get_mut(&w) {
                    match hiding {
                        HidingBehaviour::Hide => info.flags.visible = false,
                        HidingBehaviour::Minimize if info.flags.visible => info.flags.minimized = true,
                        HidingBehaviour::Minimize => {}
                    }
                }
            }
            Effect::Show(w) => {
                // platform.rs:292-335: SW_SHOWNA for SW_HIDE, SW_SHOWNOACTIVATE (restores) for a
                // window hidden by minimizing.
                let hidden_by = self.exec_hidden.remove(&w);
                let unmaximize = self.deferred_unmaximize.remove(&w);
                let restore = self.deferred_restore.remove(&w);
                if let Some(info) = self.windows.get_mut(&w) {
                    if restore {
                        // platform.rs:300-302: SW_SHOWNOACTIVATE.
                        info.flags.visible = true;
                        info.flags.minimized = false;
                        info.flags.maximized = false;
                        return;
                    }
                    match hidden_by {
                        Some(HidingBehaviour::Minimize) if info.flags.visible => info.flags.minimized = false,
                        Some(HidingBehaviour::Minimize) => {}
                        _ => info.flags.visible = true,
                    }
                    if unmaximize && info.flags.visible && !info.flags.minimized {
                        info.flags.maximized = false;
                    }
                }
            }
            Effect::Unmaximize(w) => {
                // platform.rs:357-371.
                let hidden = self.exec_hidden.contains_key(&w);
                if let Some(info) = self.windows.get_mut(&w) {
                    if hidden || !info.flags.visible {
                        self.deferred_unmaximize.insert(w);
                    } else if !info.flags.minimized {
                        info.flags.maximized = false;
                    }
                }
            }
            Effect::Focus { window, move_cursor } => {
                if !self.windows.contains_key(&window) {
                    return;
                }
                self.foreground = Some(window);
                // platform.rs:393: the last requested frame, else the current one.
                let target = self.targets.get(&window).copied().or_else(|| self.windows.get(&window).map(|i| i.rect));
                if move_cursor
                    && let Some(r) = target
                    && !r.contains(self.cursor)
                {
                    self.cursor = r.center();
                }
            }
            Effect::Minimize(w) => {
                if let Some(info) = self.windows.get_mut(&w) {
                    info.flags.minimized = true;
                }
            }
            Effect::Restore(w) => {
                // platform.rs:373-382.
                let hidden = self.exec_hidden.contains_key(&w);
                if let Some(info) = self.windows.get_mut(&w) {
                    if hidden || !info.flags.visible {
                        self.deferred_restore.insert(w);
                    } else {
                        info.flags.minimized = false;
                        info.flags.maximized = false;
                    }
                }
            }
            _ => {}
        }
    }
    fn set_hotkeys(&mut self, hotkeys: Vec<KeyBinding>) {
        self.calls.push(format!("set_hotkeys({})", hotkeys.len()));
        self.hotkeys = hotkeys;
    }
    fn pass_through(&mut self, key: Hotkey) {
        let registered = self.hotkeys.iter().any(|b| b.key == key);
        self.calls.push(format!("pass_through({key}, registered: {registered})"));
    }
    fn set_focus_follows_mouse(&mut self, _enabled: bool) {}
    fn set_watched_processes(&mut self, _pids: Vec<u32>) {}
    fn set_tray_status(&mut self, _status: &TrayStatus) {}
    fn notify(&mut self, _title: &str, _body: &str) {}
    fn exec(&mut self, _command_line: &str) -> io::Result<()> {
        Ok(())
    }
    fn open_path(&mut self, _path: &Path) {}
    fn spawn_companion(&mut self, _name: &str, _args: &[String]) -> io::Result<Box<dyn Companion>> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "no companions"))
    }
    fn quit(&mut self) {}
    fn forget_window(&mut self, window: WindowId) {
        // platform.rs:702-715.
        self.forgotten.push(window);
        self.exec_hidden.remove(&window);
        self.deferred_unmaximize.remove(&window);
        self.deferred_restore.remove(&window);
        self.targets.remove(&window);
    }
    fn adopt_hidden(&mut self, window: WindowId, how: HidingBehaviour) {
        self.exec_hidden.insert(window, how);
    }
    fn moved_by_user(&mut self, window: WindowId) {
        // `WinPlatform::moved_by_user`.
        self.targets.remove(&window);
    }
}

// ------------------------------------------------------------------------------------------------
// Harness
// ------------------------------------------------------------------------------------------------

struct Env {
    dir: PathBuf,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-review-p3v2-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temporary directory");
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
            credential_list: None,
        }
    }

    fn write_config(&self, text: &str) {
        std::fs::write(self.dir.join("tessera.toml"), text).expect("configuration");
    }

    fn manager(&self, desk: Desk) -> Manager<Desk> {
        let (loaded, error) = load_config(Some(&self.dir.join("tessera.toml")));
        assert!(error.is_none(), "{error:?}");
        let (tx, _) = broadcast::channel(16);
        Manager::new(desk, loaded, self.options(), tx, None).expect("manager")
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const BASE: &str = "[daemon]\nwatch_config = false\nnotify_errors = false\n[hotkeys]\nenabled = true\n";

fn raw(m: &mut Manager<Desk>, kind: RawKind, w: WindowId) {
    m.handle(Msg::Raw(RawEvent { kind, window: w }));
    m.flush();
}

fn command(m: &mut Manager<Desk>, text: &str) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall {
        request: Request::Command { command: text.into() },
        peer: tessera_ipc::Peer::unknown(),
        reply,
    }));
    rx.try_recv().expect("the manager answers synchronously")
}

fn at(m: &mut Manager<Desk>, ms: u64) {
    m.platform.now.set(ms);
    m.fire_timers();
    m.flush();
}

// ------------------------------------------------------------------------------------------------
// F-1: a position fix-up of a cross-monitor move overrides a later position (animations off)
// ------------------------------------------------------------------------------------------------

/// The executor's position path for a visible window whose invisible borders are known
/// (`WinPlatform::position`, which runs `crate::motion::plan_position`) and the mover thread
/// (`win::mover`, which runs `crate::motion::MoverState`): the direct moves apply the frame, a
/// cross-monitor move schedules a fix-up of that frame in 150 ms, an animation ends at the frame.
/// Returns the frame the window shows at `until`.
fn replay_positions(effects: &[(u64, Effect)], w: WindowId, animation: bool, until: u64) -> Option<Rect> {
    use crate::motion::{MoveAction, MoverState, plan_position};
    let settings = tessera_core::settings::AnimationSettings { enabled: animation, ..Default::default() };
    let ms = std::time::Duration::from_millis;
    let mut mover = MoverState::default();
    let mut frame: Option<Rect> = None;
    let apply = |actions: Vec<MoveAction<WindowId>>, frame: &mut Option<Rect>| {
        for action in actions {
            match action {
                MoveAction::SetPos(_, r) | MoveAction::Fixup(_, r) => *frame = Some(r),
            }
        }
    };
    for (t, e) in effects {
        apply(mover.due(ms(*t)), &mut frame);
        if let Effect::Position { window, rect, cross_monitor, animate } = *e
            && window == w
        {
            let from = frame.unwrap_or(rect);
            let animated = (animate && settings.enabled).then_some((from, &settings));
            let plan = plan_position(w, rect, rect, true, cross_monitor, animated);
            mover.handle(plan.mover, ms(*t));
            if plan.moves > 0 {
                frame = Some(rect);
            }
        }
    }
    apply(mover.due(ms(until)), &mut frame);
    frame
}

#[test]
fn review_p3v2_fixup_after_cross_monitor_move_reverts_a_later_position_bug() {
    let env = Env::new("fixup");
    env.write_config(BASE);
    let mut d = Desk::new(2);
    let a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.platform.monitors.len() == 2);
    let _ = a;
    // t = 1000 ms: b moves to the second monitor (alone there: the whole work area).
    at(&mut m, 1_000);
    let mark = m.platform.applied.len();
    assert!(matches!(command(&mut m, "move-to-monitor 1"), Response::Ok { .. }));
    // t = 1060 ms: a new window opens on the focused (second) monitor; b gets half of it.
    at(&mut m, 1_060);
    let c = m.platform.add(3, "c.exe");
    raw(&mut m, RawKind::Shown, c);
    raw(&mut m, RawKind::Foreground, c);
    let effects: Vec<(u64, Effect)> = m.platform.applied[mark..].to_vec();
    let positions: Vec<&(u64, Effect)> =
        effects.iter().filter(|(_, e)| matches!(e, Effect::Position { window, .. } if *window == b)).collect();
    eprintln!("positions of b: {positions:?}");
    assert!(
        positions.iter().any(|(_, e)| matches!(e, Effect::Position { cross_monitor: true, .. }))
            && positions.iter().any(|(t, e)| *t == 1_060 && matches!(e, Effect::Position { cross_monitor: false, .. })),
        "the trigger: a cross-monitor move followed within 150 ms by another position of the same window"
    );
    let Some((_, Effect::Position { rect: wanted, .. })) = positions.last().copied() else { unreachable!() };
    // With animations enabled every position cancels the pending fix-up.
    assert_eq!(replay_positions(&effects, b, true, 2_000), Some(*wanted));
    // With animations disabled (the default) the fix-up of the first move runs 90 ms after the
    // second position and moves b back to the whole monitor, over c.
    assert_eq!(
        replay_positions(&effects, b, false, 2_000),
        Some(*wanted),
        "b ends up at the frame of the cross-monitor move, the core believes it is at {wanted:?}"
    );
}

#[test]
fn review_p3v2_held_move_key_across_monitors_is_reverted_by_the_fixup_bug() {
    // The same with the default hotkey behaviour: `move` repeats while the keys are held
    // (hotkeys.rs:26-28, core `Command::is_repeatable`), typically every 30-35 ms.
    let env = Env::new("fixup-repeat");
    env.write_config(BASE);
    let mut d = Desk::new(2);
    let _c = d.add(3, "c.exe");
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    // c goes to the second monitor; b (on the first) is focused.
    assert!(matches!(command(&mut m, "focus-app c.exe"), Response::Ok { .. }));
    assert!(matches!(command(&mut m, "move-to-monitor 1"), Response::Ok { .. }));
    assert!(matches!(command(&mut m, "focus-app b.exe"), Response::Ok { .. }));
    at(&mut m, 1_000);
    let mark = m.platform.applied.len();
    // Key repeat: three presses 33 ms apart.
    for (i, t) in [1_000u64, 1_033, 1_066].into_iter().enumerate() {
        at(&mut m, t);
        let r = command(&mut m, "move right");
        eprintln!("press {i}: {r:?}");
    }
    let effects: Vec<(u64, Effect)> = m.platform.applied[mark..].to_vec();
    let positions: Vec<&(u64, Effect)> =
        effects.iter().filter(|(_, e)| matches!(e, Effect::Position { window, .. } if *window == b)).collect();
    eprintln!("positions of b: {positions:?}");
    let Some((_, Effect::Position { rect: wanted, .. })) = positions.last().copied() else {
        panic!("b was not moved: {effects:?}")
    };
    assert!(
        positions.iter().any(|(_, e)| matches!(e, Effect::Position { cross_monitor: true, .. })),
        "b crossed the monitor boundary"
    );
    assert_eq!(
        replay_positions(&effects, b, false, 2_000),
        Some(*wanted),
        "with animations off the fix-up of the monitor change moves b back over its neighbour"
    );
}

// ------------------------------------------------------------------------------------------------
// F-2: stale foreground information (minimize/hide notifications of unmanaged windows are
// dropped) lets `manage` adopt a minimized or hidden window
// ------------------------------------------------------------------------------------------------

/// The unmanaged foreground window `g` is minimized (or hidden) by the user (its application);
/// Windows activates `b`, whose application hides it before the manager processes that
/// activation (the race the desktop simulation found). The manager drops the minimize/hide
/// notification of the unmanaged `g` (manager.rs:745-747, 779-783), so the core still believes
/// `g` is a normal foreground window.
fn stale_foreground(env: &Env, hiding: &str, minimize: bool) -> (Manager<Desk>, WindowId) {
    env.write_config(&format!("[general]\nwindow_hiding = \"{hiding}\"\n{BASE}"));
    let mut d = Desk::new(1);
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let g = d.add_game(3);
    let mut m = env.manager(d);
    m.start();
    assert!(!m.wm().is_managed(g), "the fullscreen popup is not managed by itself");
    if minimize {
        m.platform.flags(g).minimized = true;
        raw(&mut m, RawKind::MinimizeStart, g);
    } else {
        m.platform.flags(g).visible = false;
        raw(&mut m, RawKind::Hidden, g);
    }
    // Windows activated b, and b's application hid it before Tessera processed the activation.
    m.platform.foreground = Some(b);
    m.platform.flags(b).visible = false;
    raw(&mut m, RawKind::Foreground, b);
    raw(&mut m, RawKind::Hidden, b);
    (m, g)
}

#[test]
fn review_p3v2_manage_adopts_a_minimized_window_bug() {
    let env = Env::new("manage-minimized");
    let (mut m, g) = stale_foreground(&env, "minimize", true);
    let response = command(&mut m, "manage");
    eprintln!("manage: {response:?}");
    assert!(
        !m.wm().is_managed(g),
        "`manage` adopted the window the user minimized (cmd_manage refuses minimized windows, but its \
         information is stale)"
    );
}

#[test]
fn review_p3v2_window_minimized_by_the_user_is_restored_at_stop_bug() {
    // The consequence with minimize-hiding (what the simulation reported).
    let env = Env::new("manage-minimized-stop");
    let (mut m, g) = stale_foreground(&env, "minimize", true);
    let _ = command(&mut m, "manage");
    let _ = command(&mut m, "send-to-workspace 1");
    m.stopping = Some(Exit::Stopped("test"));
    m.shutdown();
    assert!(m.platform.windows[&g].flags.minimized, "the stop restored the window the user minimized");
}

#[test]
fn review_p3v2_window_hidden_by_its_application_is_shown_bug() {
    // The same with hide-hiding (the default): the application hid its window to the tray.
    let env = Env::new("manage-hidden");
    let (mut m, g) = stale_foreground(&env, "hide", false);
    let _ = command(&mut m, "manage");
    let _ = command(&mut m, "focus-workspace 1");
    let _ = command(&mut m, "focus-workspace 0");
    assert!(
        !m.platform.windows[&g].flags.visible,
        "Tessera showed the window its application hid (managed: {})",
        m.wm().is_managed(g)
    );
}

// ------------------------------------------------------------------------------------------------
// F-3: the executor never forgets a window released while hidden by minimizing
// ------------------------------------------------------------------------------------------------

/// Minimize-hiding: `w` is minimized on workspace 2, its application hides it (tray), workspace 2
/// comes into view (the core releases `w` without showing it, `release_app_hidden`), and `w` is
/// destroyed. `forget_window` is only called for managed or tracked windows (manager.rs:740).
fn released_and_destroyed(env: &Env) -> (Manager<Desk>, WindowId) {
    let (mut m, w) = released(env);
    m.platform.windows.remove(&w);
    m.platform.z.retain(|x| *x != w);
    raw(&mut m, RawKind::Destroyed, w);
    (m, w)
}

/// The first part of [`released_and_destroyed`]: `w` is released while hidden by minimizing and
/// still exists (minimized and invisible).
fn released(env: &Env) -> (Manager<Desk>, WindowId) {
    env.write_config(&format!("[general]\nwindow_hiding = \"minimize\"\n{BASE}"));
    let mut d = Desk::new(1);
    let _a = d.add(1, "a.exe");
    let w = d.add(2, "w.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(command(&mut m, "send-to-workspace 1"), Response::Ok { .. }));
    assert!(m.platform.windows[&w].flags.minimized, "hidden by minimizing");
    raw(&mut m, RawKind::MinimizeStart, w);
    // The application hides the minimized window (closed to the tray).
    m.platform.flags(w).visible = false;
    raw(&mut m, RawKind::Hidden, w);
    assert!(matches!(command(&mut m, "focus-workspace 1"), Response::Ok { .. }));
    assert!(!m.wm().is_managed(w), "released when its workspace came into view");
    assert!(!m.platform.effects().contains(&Effect::Show(w)));
    (m, w)
}

#[test]
fn review_p3v2_released_window_is_not_forgotten_by_the_executor_bug() {
    let env = Env::new("forget");
    let (m, w) = released_and_destroyed(&env);
    assert!(
        m.platform.forgotten.contains(&w),
        "forget_window was not called; the executor still lists the handle as hidden: {:?}",
        m.platform.exec_hidden
    );
}

#[test]
fn review_p3v2_reused_handle_stays_maximized_bug() {
    let env = Env::new("forget-reuse");
    let (mut m, w) = released_and_destroyed(&env);
    // Much later the handle value is reused by a window of another program that opens maximized.
    let x = m.platform.add(w.0, "x.exe");
    {
        let info = m.platform.windows.get_mut(&x).expect("added");
        info.pid = 4242;
        info.process_started = 999_999;
        info.flags.maximized = true;
        info.rect = Rect::new(0, 0, 1920, 1040);
    }
    raw(&mut m, RawKind::Shown, x);
    raw(&mut m, RawKind::Foreground, x);
    assert!(m.wm().is_managed(x));
    assert!(m.platform.effects().contains(&Effect::Unmaximize(x)));
    assert!(
        !m.platform.windows[&x].flags.maximized,
        "the unmaximize was deferred because the executor still lists the old window as hidden"
    );
}

// ------------------------------------------------------------------------------------------------
// F-4: a failed write of the recovery file is never retried
// ------------------------------------------------------------------------------------------------

#[test]
fn review_p3v2_failed_recovery_write_is_not_retried_bug() {
    let env = Env::new("recovery-write");
    env.write_config(BASE);
    let mut d = Desk::new(1);
    let _a = d.add(1, "a.exe");
    let b = d.add(2, "b.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.writer.flush(Duration::from_secs(10)));
    let path = env.dir.join("recovery.json");
    let old = std::fs::read(&path).expect("recovery file written at start");
    // The replace fails (on Windows e.g. a sharing violation, a full disk): the old file stays.
    std::fs::remove_file(&path).expect("remove");
    std::fs::create_dir_all(path.join("blocker")).expect("directory in the way");
    assert!(matches!(command(&mut m, "send-to-workspace 1"), Response::Ok { .. }));
    assert!(m.hidden().contains(&b));
    assert!(m.writer.flush(Duration::from_secs(10)));
    std::fs::remove_dir_all(&path).expect("remove directory");
    std::fs::write(&path, &old).expect("old file");
    // Later activity that does not change the hidden windows.
    m.platform.windows.get_mut(&WindowId(1)).expect("a").title.push('*');
    raw(&mut m, RawKind::NameChanged, WindowId(1));
    at(&mut m, 1_000);
    assert!(m.writer.flush(Duration::from_secs(10)));
    let on_disk: RecoveryState = store::load_json(&path).expect("readable").expect("exists");
    eprintln!("recovery file lists {:?}, Tessera hides {:?}", on_disk.hidden, m.hidden());
    // The process dies now; the next start knows nothing about b.
    let Manager { platform: desk, .. } = m;
    let mut m = env.manager(desk);
    m.start();
    assert!(
        m.platform.windows[&b].flags.visible || m.wm().is_managed(b),
        "b stays hidden for good: the failed write was not retried (recovery file: {:?})",
        on_disk.hidden
    );
}

// ------------------------------------------------------------------------------------------------
// F-5: mouse-follows-focus uses the last frame Tessera requested, also for a window the user
// moved since
// ------------------------------------------------------------------------------------------------

#[test]
fn review_p3v2_mouse_follows_focus_targets_stale_frame_of_dragged_floating_window_bug() {
    let env = Env::new("mff-float");
    env.write_config(BASE);
    let mut d = Desk::new(1);
    let a = d.add(1, "a.exe");
    let f = d.add(2, "f.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(matches!(command(&mut m, "toggle-float"), Response::Ok { .. }), "f floats");
    let placed = m.platform.targets.get(&f).copied();
    eprintln!("f placed by Tessera at {placed:?}");
    assert!(placed.is_some(), "Tessera positioned the floating window");
    // The user drags f to the bottom right corner.
    raw(&mut m, RawKind::MoveSizeStart, f);
    let dropped = Rect::new(1500, 800, 400, 200);
    m.platform.windows.get_mut(&f).expect("f").rect = dropped;
    m.platform.cursor = dropped.center();
    raw(&mut m, RawKind::MoveSizeEnd, f);
    // Focus a (cursor over a), then focus f with a command.
    m.platform.foreground = Some(a);
    raw(&mut m, RawKind::Foreground, a);
    m.platform.cursor = m.platform.windows[&a].rect.center();
    let mark = m.platform.applied.len();
    let response = command(&mut m, "focus-app f.exe");
    eprintln!("focus-app: {response:?}, effects {:?}", &m.platform.applied[mark..]);
    assert!(
        m.platform.applied[mark..]
            .iter()
            .any(|(_, e)| matches!(e, Effect::Focus { window, move_cursor: true } if *window == f))
    );
    assert!(
        dropped.contains(m.platform.cursor),
        "the cursor went to {:?} (the frame Tessera last requested), f is at {dropped:?}",
        m.platform.cursor
    );
}

// ------------------------------------------------------------------------------------------------
// Evidence: per-event cost of unrelated notifications (docs/daemon.md "Resource use")
// ------------------------------------------------------------------------------------------------

#[test]
fn review_p3v2_unrelated_notifications_query_the_window() {
    let env = Env::new("cost");
    env.write_config(BASE);
    let mut d = Desk::new(1);
    d.add(1, "a.exe");
    let mut m = env.manager(d);
    m.start();
    // A tooltip-like popup of another program (never managed).
    let t = m.platform.add(50, "other.exe");
    {
        let info = m.platform.windows.get_mut(&t).expect("t");
        info.flags = WindowFlags { visible: true, popup: true, tool_window: true, ..WindowFlags::default() };
    }
    let mut cost = Vec::new();
    for kind in [RawKind::NameChanged, RawKind::Shown, RawKind::Foreground, RawKind::Hidden, RawKind::Destroyed] {
        let before = m.platform.window_info_calls;
        raw(&mut m, kind, t);
        cost.push((kind, m.platform.window_info_calls - before));
    }
    eprintln!("window_info calls per notification of an unmanaged window: {cost:?}");
    // Each `window_info` is a dozen Win32 calls on Windows (info.rs:91-153), and opens the process
    // (OpenProcess, QueryFullProcessImageNameW, OpenProcessToken, GetTokenInformation,
    // GetProcessTimes) once its 5 s cache entry expired. The hide is queried because `t` is the
    // foreground window by then (F-2: `manage` must not act on a stale state).
    assert_eq!(
        cost,
        [
            (RawKind::NameChanged, 1),
            (RawKind::Shown, 1),
            (RawKind::Foreground, 1),
            (RawKind::Hidden, 1),
            (RawKind::Destroyed, 0)
        ],
        "{cost:?}"
    );
}

// ------------------------------------------------------------------------------------------------
// F-6: an application specific `pass` binding in a oneshot mode is passed after the mode's keys
// were unregistered
// ------------------------------------------------------------------------------------------------

#[test]
fn review_p3v2_pass_through_in_a_oneshot_mode_bug() {
    let env = Env::new("oneshot-pass");
    env.write_config(&format!(
        "{BASE}[hotkeys.modes.go]\nenter = \"alt+g\"\noneshot = true\n[hotkeys.modes.go.bindings.\"1\"]\n\
         default = \"focus-workspace 0\"\napps = {{ \"term.exe\" = \"pass\" }}\n"
    ));
    let mut d = Desk::new(1);
    d.add(1, "term.exe");
    let mut m = env.manager(d);
    m.start();
    m.handle(Msg::Hotkey("alt+g".parse().expect("hotkey")));
    m.flush();
    m.platform.calls.clear();
    m.handle(Msg::Hotkey("1".parse().expect("hotkey")));
    m.flush();
    eprintln!("calls: {:?}", m.platform.calls);
    // ui.rs:456-458: `pass_through` only injects keys that are registered right now.
    assert!(
        m.platform.calls.iter().any(|c| c.starts_with("pass_through") && c.ends_with("registered: true)")),
        "the key is passed after the mode's keys were unregistered, ui.rs drops it: {:?}",
        m.platform.calls
    );
}

#[test]
fn review_p3v2_window_shown_again_by_its_application_stays_minimized_bug() {
    // docs/daemon.md ("Hiding windows"): "when the application shows it again Tessera restores
    // it and tiles it on the current workspace". The core asks for that restore
    // (core events.rs:155-163), but the executor still lists the window as hidden by itself
    // (platform.rs:157; only `show` and `forget_window` remove entries) and defers the restore
    // until a `Show` that never comes (platform.rs:376-378).
    let env = Env::new("released-shown");
    let (mut m, w) = released(&env);
    let mark = m.platform.applied.len();
    // The application shows its window again (`ShowWindow(SW_SHOW)`: it stays minimized).
    m.platform.flags(w).visible = true;
    raw(&mut m, RawKind::Shown, w);
    let effects: Vec<Effect> = m.platform.applied[mark..].iter().map(|(_, e)| e.clone()).collect();
    eprintln!("effects: {effects:?}, executor hidden: {:?}", m.platform.exec_hidden);
    assert!(effects.contains(&Effect::Restore(w)), "the core asks for the restore: {effects:?}");
    assert!(
        !m.platform.windows[&w].flags.minimized,
        "the restore was deferred: the executor still believes it hid the window ({:?})",
        m.platform.exec_hidden
    );
}

// ------------------------------------------------------------------------------------------------
// F-7: an uncloaked window whose application hid it in the meantime is shown (found by the
// property test with PROPTEST_CASES=5000, minimize mode; reproduced here in the default mode)
// ------------------------------------------------------------------------------------------------

#[test]
fn review_p3v2_uncloaked_window_hidden_by_its_application_is_shown_bug() {
    let env = Env::new("uncloak-hidden");
    env.write_config(BASE);
    let mut d = Desk::new(1);
    let _a = d.add(1, "a.exe");
    let w = d.add(2, "tray.exe");
    let mut m = env.manager(d);
    m.start();
    assert!(m.wm().is_managed(w));
    // The shell moves w to another virtual desktop.
    m.platform.flags(w).cloaked = true;
    raw(&mut m, RawKind::Cloaked, w);
    // It comes back and its application closes it to the tray before Tessera processes the
    // uncloak notification: when the notification is processed the window is invisible.
    m.platform.flags(w).cloaked = false;
    m.platform.flags(w).visible = false;
    let mark = m.platform.applied.len();
    raw(&mut m, RawKind::Uncloaked, w);
    raw(&mut m, RawKind::Hidden, w);
    let effects: Vec<Effect> = m.platform.applied[mark..].iter().map(|(_, e)| e.clone()).collect();
    eprintln!("effects: {effects:?}");
    assert!(
        !m.platform.windows[&w].flags.visible,
        "Tessera showed the window its application hid (information at processing time: invisible): {effects:?}"
    );
}

#[test]
fn review_p3v2_window_hidden_on_another_virtual_desktop_stays_hidden() {
    // Evidence for the scope of F-7: without the race (the hide notification is processed while
    // the window is still cloaked) the window stays hidden.
    let env = Env::new("cloaked-hidden");
    env.write_config(BASE);
    let mut d = Desk::new(1);
    let _a = d.add(1, "a.exe");
    let w = d.add(2, "tray.exe");
    let mut m = env.manager(d);
    m.start();
    m.platform.flags(w).cloaked = true;
    raw(&mut m, RawKind::Cloaked, w);
    m.platform.flags(w).visible = false;
    raw(&mut m, RawKind::Hidden, w);
    let mark = m.platform.applied.len();
    m.platform.flags(w).cloaked = false;
    raw(&mut m, RawKind::Uncloaked, w);
    let effects: Vec<Effect> = m.platform.applied[mark..].iter().map(|(_, e)| e.clone()).collect();
    eprintln!("effects: {effects:?}, managed: {}", m.wm().is_managed(w));
    assert!(!m.platform.windows[&w].flags.visible, "{effects:?}");
}

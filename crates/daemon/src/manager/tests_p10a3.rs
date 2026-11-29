//! Tests of the review of phase 10, attempt 3 (`docs/reviews/phase-10-attempt-3.md`), adopted from
//! `review-tests/phase-10-attempt-3.rs`: the fixes of the desktop icons after attempt 2, with the
//! portable activity logic of `desktop_icons/activity.rs` and the manager against a fake platform
//! that models the style worker as `win/icons.rs` does: a look sent while the icon view is
//! missing reports `NotFound`; the first look after a new view appeared reports `Found` and is
//! not applied.
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed commit
//! and pass since the fixes (P10v3-N1, P10v3-N2). The settings part (P10v3-N3) is not here.
//!
//! Changes against the reviewer's version:
//! * `Desk` also says whether a modifier key is held (`DesktopProbe::modifiers_down`, new with
//!   the fix of P10v3-N1); `bug_a_modifier_pressed_before_a_hotkey_counts_as_activity` holds Alt
//!   from its press until its release (120 ms after the hotkey's key), as the reviewer's input
//!   times describe. The other tests hold no modifier.
//! * `Fake::desktop_icons_look` reads only the view the worker knows, as the platform does since
//!   the fix of P10v3-N2 (`win/icons.rs`, `current_look`): `None` while a new view exists that
//!   the worker has not seen yet. The reviewer's fake read that new view too.

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};

use tessera_common::desktop::IconChanges;
use tessera_config::{DesktopIconsConfig, Hotkey, LoadedConfig, Sources};
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use super::*;
use crate::desktop_icons::activity::{ActivityWatch, DesktopProbe, HOTKEY_KEYS_MS, LOOK_MS, Under};
use crate::desktop_icons::{DesktopIcons, IconsReport, Look};
use crate::hotkeys::KeyBinding;
use crate::msg::{IpcCall, Msg};
use crate::platform::{Companion, Platform, TrayStatus};

// ------------------------------------------------------------------------------------------------
// The looks for activity (`ActivityWatch`), as the UI thread drives them
// ------------------------------------------------------------------------------------------------

/// A simulated session: the time of the last input, the cursor, what is under it and whether the
/// desktop has the focus.
#[derive(Debug, Default)]
struct Desk {
    input: u32,
    cursor: (i32, i32),
    under: Option<Under>,
    focused: bool,
    /// A modifier key is held down.
    modifier: bool,
}

impl DesktopProbe for Desk {
    fn last_input(&mut self) -> Option<u32> {
        Some(self.input)
    }
    fn cursor(&mut self) -> Option<(i32, i32)> {
        Some(self.cursor)
    }
    fn under(&mut self, _cursor: (i32, i32)) -> Under {
        self.under.unwrap_or(Under::Desktop)
    }
    fn desktop_focused(&mut self) -> bool {
        self.focused
    }
    fn modifiers_down(&mut self) -> bool {
        self.modifier
    }
}

fn started(desk: &mut Desk) -> ActivityWatch {
    let mut w = ActivityWatch::new();
    w.start(desk);
    w
}

/// Simple deterministic numbers.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// P10v3-N1 (part of P10v2-N2): Tessera's hotkeys are "no activity" only from the moment the UI
/// thread handles `WM_HOTKEY` (`ActivityWatch::hotkey` takes the time of the last input then).
/// The modifier of the combination is pressed before its key. A look in between sees input
/// without mouse movement, with the desktop focused and the cursor resting over it (an empty
/// workspace), and reports activity. A look comes every 250 ms, so with the modifier held 150 ms
/// before the key about 60 % of the presses still count.
#[test]
fn bug_a_modifier_pressed_before_a_hotkey_counts_as_activity() {
    let lead = 150u32;
    let (mut counted, mut presses) = (0, 0);
    for phase in (0..LOOK_MS).step_by(10) {
        let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() };
        let mut w = started(&mut desk);
        let modifier_down = 10_000u32;
        let key_down = modifier_down + lead;
        let mut reported = false;
        for t in 5_000u32..13_000 {
            // Input in this millisecond: Alt down, the key down (WM_HOTKEY is handled before the
            // next look: WM_TIMER comes last), the key up, Alt up.
            if t == modifier_down {
                desk.input = t;
                desk.modifier = true;
            }
            if t == key_down {
                desk.input = t;
                w.hotkey(Some(desk.input));
            }
            if t == key_down + 80 || t == key_down + 120 {
                desk.input = t;
                // Alt is released last.
                desk.modifier = t < key_down + 120;
            }
            if u64::from(t) % LOOK_MS == phase {
                reported |= w.look(&mut desk, u64::from(t));
            }
        }
        presses += 1;
        if reported {
            counted += 1;
        }
    }
    assert_eq!(
        counted, 0,
        "{counted} of {presses} presses of a Tessera hotkey (modifier held {lead} ms before the key) counted as \
         activity"
    );
}

/// P10v2-N2 as fixed: the wheel over a window on another monitor while the desktop of an empty
/// workspace has the focus is no activity. Fed into the state of the icons as the manager does,
/// the icons fade out after the delay although the wheel turns all the time.
#[test]
fn ok_the_wheel_over_another_monitor_lets_the_icons_fade() {
    let cfg = DesktopIconsConfig { auto_hide: true, auto_hide_delay: 1.0, fade: 0.2, ..DesktopIconsConfig::default() };
    let mut icons = DesktopIcons::new(&cfg, 0);
    let mut desk = Desk { focused: true, under: Some(Under::Window), ..Desk::default() };
    let mut w = started(&mut desk);
    let mut first_change = None;
    for t in 1..=10_000u64 {
        if t % 100 == 0 {
            desk.input = u32::try_from(t).unwrap();
        }
        if t % LOOK_MS == 0 && w.look(&mut desk, t) {
            icons.activity(t);
        }
        if let Some(look) = icons.poll(t) {
            first_change.get_or_insert((t, look));
        }
    }
    let (at, look) = first_change.expect("the icons faded out");
    let delay = cfg.auto_hide_delay_ms();
    // The first step of the fade (ten steps over 200 ms) comes 20 ms after the delay.
    assert!((delay..=delay + 20).contains(&at), "the icons changed at {at} ({look:?})");
}

/// P10v2-N2 and N3 as fixed, with random input: irregular ticks of the timer (230–300 ms), the
/// mouse moving over the desktop or a window, keys, the wheel, focus changes and hotkeys. Checked:
/// * a look that sees the mouse moving over the desktop is reported by that look or the next;
/// * while the mouse keeps moving over the desktop (two looks in a row), reports are at most two
///   ticks apart;
/// * a look without new input reports nothing once the one before it had no new input either.
#[test]
fn ok_random_looks_report_in_time() {
    let mut rng = Lcg(0x5eed_0010_0003);
    let mut checked = 0;
    for _case in 0..200 {
        let mut desk = Desk { input: 1, ..Desk::default() };
        let mut w = started(&mut desk);
        let mut now = 1_000u64;
        let mut x = 0;
        // A look that saw movement over the desktop and did not report it.
        let mut owed: Option<u64> = None;
        let mut last_report: Option<u64> = None;
        let mut prev_moved_over = false;
        for _ in 0..120 {
            let tick = 230 + rng.next(71);
            let what = rng.next(10);
            let input_at = u32::try_from(now + tick / 2).unwrap();
            let mut moved_over = false;
            match what {
                0..=3 => {
                    // The mouse moves.
                    x += 1;
                    desk.cursor = (x, 0);
                    desk.input = input_at;
                    desk.under = Some(if rng.next(4) == 0 { Under::Window } else { Under::Desktop });
                    moved_over = desk.under == Some(Under::Desktop);
                }
                4 | 5 => {
                    // A key, a click or the wheel without movement.
                    desk.input = input_at;
                    let under = [Under::Desktop, Under::Window, Under::Nothing];
                    desk.under = Some(under[usize::try_from(rng.next(3)).unwrap()]);
                    desk.focused = rng.next(2) == 0;
                }
                6 => {
                    // A hotkey of Tessera.
                    desk.input = input_at;
                    w.hotkey(Some(desk.input));
                }
                _ => {}
            }
            now += tick;
            let reported = w.look(&mut desk, now);
            checked += 1;
            if reported {
                if let (Some(prev), true) = (last_report, moved_over && prev_moved_over) {
                    assert!(now - prev <= 2 * 300, "{} ms between reports while the mouse kept moving", now - prev);
                }
                last_report = Some(now);
                owed = None;
            } else if let Some(at) = owed {
                panic!("movement over the desktop seen at {at} was not reported by the next look ({now})");
            }
            if moved_over && !reported {
                owed = Some(now);
            }
            prev_moved_over = moved_over;
            if what >= 7 {
                // No new input: this look reported what was found before; another one reports
                // nothing.
                assert!(!w.look(&mut desk, now + 1), "a report without input");
                assert!(owed.is_none());
            }
        }
    }
    assert!(checked > 20_000, "{checked} looks checked");
}

/// P10v2-N2 as fixed: input without movement with the cursor resting over another window never
/// counts, whatever has the focus (also with Tessera's hotkeys in between).
#[test]
fn ok_input_over_another_window_never_counts() {
    let mut rng = Lcg(0xfeed_0010_0003);
    for _case in 0..100 {
        let mut desk = Desk { input: 1, under: Some(Under::Window), ..Desk::default() };
        let mut w = started(&mut desk);
        let mut now = 1_000u64;
        for _ in 0..100 {
            desk.input = u32::try_from(now + rng.next(200)).unwrap();
            desk.focused = rng.next(2) == 0;
            if rng.next(5) == 0 {
                w.hotkey(Some(desk.input));
            }
            now += 230 + rng.next(71);
            assert!(!w.look(&mut desk, now), "input over a window counted at {now}");
        }
    }
}

/// The hotkey window ends: a key typed on the focused desktop more than `HOTKEY_KEYS_MS` after
/// a hotkey counts again, also when the hotkey came while the watch was stopped and started
/// again (`start` forgets it).
#[test]
fn ok_typing_after_the_hotkey_window_counts() {
    let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 100, ..Desk::default() };
    let mut w = started(&mut desk);
    desk.input = 1_000;
    w.hotkey(Some(1_000));
    assert!(!w.look(&mut desk, 1_100));
    desk.input = 1_000 + HOTKEY_KEYS_MS + 1;
    assert!(w.look(&mut desk, 2_250));
    // Stopped and started again: the hotkey before the start is forgotten.
    desk.input = 5_000;
    w.hotkey(Some(5_000));
    w.stop();
    w.start(&mut desk);
    desk.input = 5_100;
    assert!(w.look(&mut desk, 5_250), "a key after the start counts");
}

// ------------------------------------------------------------------------------------------------
// The manager with a fake platform
// ------------------------------------------------------------------------------------------------

const DESKTOP: WindowId = WindowId(0x10);

#[derive(Default)]
struct Fake {
    now: Cell<u64>,
    looks: Vec<(u64, Look)>,
    /// No icon view: every look reports `NotFound`.
    missing: bool,
    /// A new icon view exists that the worker has not seen yet: the next look reports `Found`
    /// and is not applied.
    unseen_view: bool,
    /// What `find_icon_view` finds now (`desktop_icons_look`, unless it is a new view the worker
    /// has not seen yet).
    view: Option<Look>,
    /// Explorer has not handled the looks yet (busy): they are applied when it catches up.
    late: Option<Look>,
    reports: Vec<IconsReport>,
}

fn window(id: WindowId, class: &str) -> WindowInfo {
    WindowInfo {
        id,
        pid: 100,
        title: String::new(),
        class: class.into(),
        exe: "x.exe".into(),
        path: "C:\\x.exe".into(),
        rect: Rect::new(0, 0, 1920, 1080),
        flags: WindowFlags { visible: true, ..WindowFlags::default() },
        process_started: 1,
    }
}

impl Platform for Fake {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
    fn window_info(&mut self, w: WindowId) -> Option<WindowInfo> {
        (w == DESKTOP).then(|| window(w, "Progman"))
    }
    fn is_window(&mut self, w: WindowId) -> bool {
        w == DESKTOP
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
        self.looks.push((self.now.get(), look));
        if self.missing {
            self.reports.push(IconsReport::NotFound);
        } else if std::mem::take(&mut self.unseen_view) {
            self.reports.push(IconsReport::Found);
        } else if self.late.is_some() {
            self.late = Some(look);
        } else {
            self.view = Some(look);
        }
    }
    fn desktop_icons_changed(&self) -> IconChanges {
        IconChanges::default()
    }
    fn desktop_icons_look(&mut self) -> Option<Look> {
        // Only the view the worker knows (not a new one it has not seen yet).
        if self.unseen_view { None } else { self.view }
    }
}

impl Fake {
    /// Explorer catches up with the looks it was sent while busy.
    fn catch_up(&mut self) {
        if let Some(look) = self.late.take() {
            self.view = Some(look);
        }
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-review-p10a3-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn manager(&self, icons: &str, fake: Fake) -> Manager<Fake> {
        let text = format!("[daemon]\nwatch_config = false\n[desktop_icons]\n{icons}");
        std::fs::write(self.0.join("tessera.toml"), &text).unwrap();
        let config = tessera_config::parse_str(&text, "test").unwrap();
        let loaded = LoadedConfig {
            config,
            path: self.0.join("tessera.toml"),
            user_file_exists: false,
            files: Vec::new(),
            sources: Sources { machine_defaults: None, user: self.0.join("tessera.toml"), policy: None },
            locked_keys: Vec::new(),
            appended_keys: Vec::new(),
            warnings: Vec::new(),
        };
        let options = Options {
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
            updates: None,
            credential_list: None,
        };
        let (tx, _) = broadcast::channel(16);
        let mut m = Manager::new(fake, loaded, options, tx, None).unwrap();
        m.start();
        pump(&mut m);
        m
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ipc(m: &mut Manager<Fake>, request: Request) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall { request, peer: tessera_ipc::Peer::unknown(), reply }));
    pump(m);
    rx.try_recv().unwrap()
}

fn command(m: &mut Manager<Fake>, text: &str) -> Response {
    ipc(m, Request::Command { command: text.into() })
}

fn status(m: &mut Manager<Fake>) -> tessera_config::desktop_icons::DesktopIconsStatus {
    let Response::Json { value } = ipc(m, Request::DesktopIcons) else { panic!("expected json") };
    serde_json::from_value(value).unwrap()
}

fn pump(m: &mut Manager<Fake>) {
    while !m.platform.reports.is_empty() {
        for r in std::mem::take(&mut m.platform.reports) {
            m.handle(Msg::DesktopIcons(r));
        }
    }
}

fn advance(m: &mut Manager<Fake>, ms: u64) {
    let target = m.platform.now.get() + ms;
    while let Some(at) = m.timers.next_deadline().filter(|at| *at <= target) {
        m.platform.now.set(at.max(m.platform.now.get()));
        m.fire_timers();
        pump(m);
    }
    m.platform.now.set(target);
    m.fire_timers();
    pump(m);
}

/// Advances `ms` while the settings tab asks for the status every two seconds (its first
/// question `phase` ms from now).
fn advance_polled(m: &mut Manager<Fake>, ms: u64, phase: u64) {
    let end = m.platform.now.get() + ms;
    let mut next = m.platform.now.get() + phase;
    while next <= end {
        let now = m.platform.now.get();
        advance(m, next - now);
        drop(status(m));
        next += 2_000;
    }
    let now = m.platform.now.get();
    advance(m, end - now);
}

fn last(m: &Manager<Fake>) -> Option<Look> {
    m.platform.looks.last().map(|(_, l)| *l)
}

/// P10v2-N1 as fixed: Explorer restarts while Tessera hides the icons (`TaskbarCreated` comes
/// first, the new view, shown, appears later) and the settings tab asks for the status every two
/// seconds all the time. Whenever the view appears within the attempts (up to about 20 s) and
/// whatever the phase of the questions, the icons end up hidden and the status says so.
#[test]
fn ok_the_settings_tab_polling_through_an_explorer_restart_keeps_the_hiding() {
    let mut cases = 0;
    for fade in ["0", "0.2"] {
        for appear in [0u64, 100, 500, 1_900, 2_100, 2_999, 3_001, 4_500, 5_100, 9_000, 15_000, 21_000] {
            for phase in [1u64, 700, 1_300, 1_999] {
                let dir = Dir::new(&format!("poll-{cases}"));
                let mut m = dir.manager(
                    &format!("hidden = true\nfade = {fade}"),
                    Fake { view: Some(Look::NORMAL), ..Fake::default() },
                );
                advance(&mut m, 10_000);
                assert_eq!(m.platform.view, Some(Look::HIDDEN));
                m.platform.missing = true;
                m.platform.view = None;
                m.handle(Msg::ShellRestarted);
                pump(&mut m);
                advance_polled(&mut m, appear, phase);
                m.platform.missing = false;
                m.platform.unseen_view = true;
                m.platform.view = Some(Look::NORMAL);
                advance_polled(&mut m, 30_000, phase);
                let s = status(&mut m);
                assert!(s.hidden && !s.visible, "view after {appear} ms, phase {phase}, fade {fade}: {s:?}");
                assert_eq!(m.platform.view, Some(Look::HIDDEN), "view after {appear} ms, phase {phase}, fade {fade}");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 96);
}

/// The fix does not switch off what `observe_icons` is for (P10-N3): after a restart the view
/// is found and hidden again; when the user then switches Windows' "Show desktop icons" on, the
/// next status takes them as shown, and one toggle hides them.
#[test]
fn ok_icons_the_shell_shows_after_a_restart_are_still_taken_as_shown() {
    let dir = Dir::new("shell-after-restart");
    let mut m = dir.manager("hidden = true\nfade = 0", Fake { view: Some(Look::NORMAL), ..Fake::default() });
    advance(&mut m, 10_000);
    m.platform.missing = true;
    m.platform.view = None;
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    advance(&mut m, 1_000);
    m.platform.missing = false;
    m.platform.unseen_view = true;
    m.platform.view = Some(Look::NORMAL);
    advance(&mut m, 10_000);
    assert_eq!(m.platform.view, Some(Look::HIDDEN));
    assert!(!m.icons.view_missing());
    // The user switches Windows' own setting on: Explorer shows the view.
    m.platform.view = Some(Look::NORMAL);
    advance(&mut m, 3_000);
    let s = status(&mut m);
    assert!(!s.hidden && s.visible, "taken as shown: {s:?}");
    command(&mut m, "toggle-desktop-icons");
    assert_eq!(last(&m), Some(Look::HIDDEN), "one toggle hides them");
}

/// P10v3-N2 (rest of P10v2-N1): `observe_icons` still reads whatever view Explorer has now. If
/// the new view of a restarted Explorer exists before Tessera handled `TaskbarCreated` (no
/// attempt is due and the worker has not reported the view missing), a status query in between
/// (the settings tab asks every two seconds) takes it for icons the user showed with Windows'
/// own setting and drops the hiding. Whether Explorer creates the view before it broadcasts
/// `TaskbarCreated` is not known (not tried on Windows).
#[test]
fn bug_a_status_query_before_taskbar_created_drops_the_hiding() {
    let dir = Dir::new("before-taskbar-created");
    let mut m = dir.manager("hidden = true\nfade = 0", Fake { view: Some(Look::NORMAL), ..Fake::default() });
    advance(&mut m, 10_000);
    assert_eq!(m.platform.view, Some(Look::HIDDEN));
    // Explorer restarts: its new view (shown) exists; TaskbarCreated has not been handled yet.
    m.platform.unseen_view = true;
    m.platform.view = Some(Look::NORMAL);
    let before = status(&mut m);
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    advance(&mut m, 10_000);
    let after = status(&mut m);
    assert!(before.hidden && after.hidden, "the hiding was dropped: {before:?} / {after:?}");
    assert_eq!(m.platform.view, Some(Look::HIDDEN), "the new view stays shown");
}

/// P10v3-N2: the same guess with a busy Explorer. Tessera hides the icons with a fade; Explorer
/// handles the posted hide (or the worker can apply it) only after 3 s. The settings tab asks
/// every two seconds: a question more than 2 s after the hide takes the still visible view for
/// icons the shell showed, and Tessera's state says "shown" while Explorer hides them a moment
/// later (the next display change or `TaskbarCreated` then shows them).
#[test]
fn bug_the_status_polling_takes_a_late_hide_for_icons_the_shell_showed() {
    let dir = Dir::new("late-hide");
    let mut m = dir.manager("fade = 0.2", Fake { view: Some(Look::NORMAL), ..Fake::default() });
    advance(&mut m, 1_000);
    // Explorer is busy from now on for 3 s.
    m.platform.late = Some(Look::NORMAL);
    command(&mut m, "hide-desktop-icons");
    advance_polled(&mut m, 3_000, 300);
    m.platform.catch_up();
    advance_polled(&mut m, 5_000, 1);
    let s = status(&mut m);
    assert_eq!(m.platform.view, Some(Look::HIDDEN), "Explorer hid the icons");
    assert!(s.hidden && !s.visible, "Tessera's state does not match the icons: {s:?}");
}

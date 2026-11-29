//! The desktop icons in the manager: commands, auto-hide signals, pause, Explorer restarts,
//! crash recovery and the fallback when the opacity cannot be changed, against a fake platform
//! that records the looks it is asked for. Includes the tests of the review of phase 10,
//! attempt 1 (`review-tests/phase-10-attempt-1.rs`).

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};

use tessera_config::{Hotkey, LoadedConfig, Sources};
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use tessera_common::desktop::IconChanges;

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
    /// The times of the looks.
    times: Vec<u64>,
    /// `reset_desktop_icons` calls, with what they were asked to undo.
    resets: Vec<IconChanges>,
    tracking: bool,
    /// Explorer does not respond: the icons stay changed after a stop.
    hung: bool,
    /// What the style worker holds after an opacity failure.
    left: IconChanges,
    /// The icon view does not exist: every look makes the style worker report `NotFound`, as
    /// `IconView::window` does.
    missing: bool,
    /// What the (fake) style worker reported, delivered by `pump`.
    reports: Vec<IconsReport>,
    /// What the icon view looks like (`desktop_icons_look`).
    view: Option<Look>,
    /// The foreground window at the start.
    foreground: Option<WindowId>,
    effects: Vec<Effect>,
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
        self.foreground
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
    fn apply(&mut self, effect: &Effect) {
        self.effects.push(effect.clone());
    }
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
        self.times.push(self.now.get());
        if self.missing {
            self.reports.push(IconsReport::NotFound);
        }
    }
    fn reset_desktop_icons(&mut self, changes: IconChanges) {
        self.resets.push(changes);
    }
    fn desktop_icons_changed(&self) -> IconChanges {
        if self.hung { IconChanges::ALL } else { self.left }
    }
    fn desktop_icons_look(&mut self) -> Option<Look> {
        self.view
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
            updates: None,
            credential_list: None,
        }
    }

    /// A started manager with `[desktop_icons]` set to `icons`.
    fn manager(&self, icons: &str, locked: &[&str]) -> Manager<Fake> {
        self.manager_with(icons, locked, Fake::default())
    }

    fn manager_with(&self, icons: &str, locked: &[&str], fake: Fake) -> Manager<Fake> {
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
        let mut m = Manager::new(fake, loaded, self.options(), tx, None).unwrap();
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

fn command(m: &mut Manager<Fake>, text: &str) -> Response {
    ipc(m, Request::Command { command: text.into() })
}

fn ipc(m: &mut Manager<Fake>, request: Request) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall { request, peer: tessera_ipc::Peer::unknown(), reply }));
    pump(m);
    rx.try_recv().unwrap()
}

/// Delivers what the (fake) style worker reported, like the main loop does.
fn pump(m: &mut Manager<Fake>) {
    while !m.platform.reports.is_empty() {
        for r in std::mem::take(&mut m.platform.reports) {
            m.handle(Msg::DesktopIcons(r));
        }
    }
}

fn advance(m: &mut Manager<Fake>, ms: u64) {
    let target = m.platform.now.get() + ms;
    // Step through the timers like the main loop does, delivering the worker's reports.
    while let Some(at) = m.timers.next_deadline().filter(|at| *at <= target) {
        m.platform.now.set(at.max(m.platform.now.get()));
        m.fire_timers();
        pump(m);
    }
    m.platform.now.set(target);
    m.fire_timers();
    pump(m);
}

fn focus(m: &mut Manager<Fake>, w: WindowId) {
    m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: w }));
    m.flush();
}

fn last(m: &Manager<Fake>) -> Option<Look> {
    m.platform.looks.last().copied()
}

/// What the recovery file lists as changed on the desktop icons.
fn listed(m: &Manager<Fake>) -> IconChanges {
    assert!(m.writer.flush(Duration::from_secs(10)));
    store::load_json::<RecoveryState>(&m.options.recovery_file).unwrap().unwrap_or_default().desktop_icons
}

fn recorded(m: &Manager<Fake>) -> bool {
    listed(m).any()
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
    assert_eq!(
        m.platform.resets,
        [IconChanges { layered: false, hidden: true }],
        "what was changed (hidden without a fade: no layering) is undone"
    );
    assert!(m.platform.looks.is_empty(), "and left alone afterwards");
    m.shutdown();
    assert_eq!(last(&m), Some(Look::NORMAL));
    assert!(!recorded(&m));
    let m = dir.manager("", &[]);
    assert!(m.platform.resets.is_empty(), "nothing left to restore");
}

/// Review P10-N4: the recovery list says what Tessera changed, and only that is undone.
#[test]
fn the_recovery_list_records_what_was_changed() {
    let dir = Dir::new("changes");
    let mut m = dir.manager("opacity = 40\nfade = 0", &[]);
    assert_eq!(listed(&m), IconChanges { layered: true, hidden: false });
    command(&mut m, "hide-desktop-icons");
    assert_eq!(listed(&m), IconChanges::ALL);
    drop(m);
    let m = dir.manager("", &[]);
    assert_eq!(m.platform.resets, [IconChanges::ALL]);
    drop(m);
    // The shell had made the view layered itself: Tessera never layered it, so a crash later
    // leaves that layering alone.
    let dir = Dir::new("shell-layered");
    let mut m = dir.manager("opacity = 40\nfade = 0", &[]);
    m.handle(Msg::DesktopIcons(IconsReport::OpacityUnsupported("the shell made the icon view layered itself".into())));
    assert_eq!(listed(&m), IconChanges::default());
    // Explorer did not let the worker remove a layering Tessera added: it stays listed.
    let dir = Dir::new("layered-left");
    let fake = Fake { left: IconChanges { layered: true, hidden: false }, ..Fake::default() };
    let mut m = dir.manager_with("opacity = 40\nfade = 0", &[], fake);
    m.handle(Msg::DesktopIcons(IconsReport::OpacityUnsupported("refused".into())));
    assert_eq!(listed(&m), IconChanges { layered: true, hidden: false });
}

#[test]
fn an_opacity_failure_falls_back_to_visible_opaque_icons() {
    let dir = Dir::new("fallback");
    let mut m = dir.manager("opacity = 40\nfade = 0.2", &[]);
    advance(&mut m, 40);
    assert!(last(&m).is_some_and(|l| l.alpha < 255));
    m.handle(Msg::DesktopIcons(IconsReport::OpacityUnsupported("refused".into())));
    let s = status(&mut m);
    assert!(s.visible && s.alpha == 255, "visible and opaque at once: {s:?}");
    // The worker made the view opaque and removed the layering: nothing left to undo, so the
    // normal look need not be sent.
    assert_eq!(listed(&m), IconChanges::default());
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
    // Win+D or a click: the desktop gets the focus. That brings the icons back, and the delay
    // runs again: the focus does not hold them.
    focus(&mut m, DESKTOP);
    assert_eq!(last(&m), Some(Look::NORMAL));
    assert!(m.platform.tracking, "watched while the desktop has the focus");
    advance(&mut m, 999);
    assert_eq!(last(&m), Some(Look::NORMAL));
    advance(&mut m, 1);
    assert_eq!(last(&m), Some(Look::HIDDEN), "hidden again while the desktop keeps the focus");
    // Activity (the mouse over the desktop, or a key typed on it) brings them back.
    m.handle(Msg::DesktopActivity);
    assert_eq!(last(&m), Some(Look::NORMAL));
    focus(&mut m, APP);
    advance(&mut m, 999);
    assert_eq!(last(&m), Some(Look::NORMAL), "another window getting the focus is no activity");
    advance(&mut m, 1);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    // The mouse moves onto the desktop.
    m.handle(Msg::DesktopActivity);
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
    // A new view appeared (it looks normal; the worker did not change it): the look is applied
    // to it.
    m.handle(Msg::DesktopIcons(IconsReport::Found));
    assert!(status(&mut m).problem.is_none());
    assert_eq!(m.platform.looks.len(), 5);
    advance(&mut m, 60_000);
    assert_eq!(m.platform.looks.len(), 5, "no more attempts once found");
    // Explorer may show its icon view again after display or setting changes.
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 1000);
    assert_eq!(m.platform.looks.len(), 6);
}

/// Review P10-N2: `TaskbarCreated` without a new icon view (a DPI change rebuilds the taskbar)
/// applies the current look again; hidden icons are not shown for a moment. A new view (a real
/// Explorer restart, reported by the worker) is faded in from its normal look.
#[test]
fn taskbar_created_does_not_show_hidden_icons() {
    let dir = Dir::new("taskbar");
    let mut m = dir.manager("hidden = true\nfade = 0.2", &[]);
    advance(&mut m, 1000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    let before = m.platform.looks.len();
    m.handle(Msg::ShellRestarted);
    advance(&mut m, SHELL_SETTLE_MS + 1000);
    let after = m.platform.looks[before..].to_vec();
    assert!(!after.is_empty() && after.iter().all(|l| !l.visible), "{after:?}");
    // A real restart: the worker found a new view and left it as it is (normal).
    m.handle(Msg::DesktopIcons(IconsReport::Found));
    advance(&mut m, 1000);
    let fade = &m.platform.looks[before + after.len()..];
    assert_eq!(fade.len(), 10, "faded out from its normal look: {fade:?}");
    assert!(fade[0].visible && fade[0].alpha < 255 && fade[9] == Look::HIDDEN);
}

/// Review P10-N1: every look sent while the icon view is missing reports it, but the attempts
/// are counted per interval: ten over 20 s, also after a fade of ten steps.
#[test]
fn a_start_up_fade_leaves_the_retries_for_a_missing_icon_view() {
    let dir = Dir::new("retries");
    let fake = Fake { missing: true, ..Fake::default() };
    let mut m = dir.manager_with("opacity = 40\nfade = 0.2", &[], fake);
    advance(&mut m, 200);
    let after_fade = m.platform.looks.len();
    assert_eq!(after_fade, 10, "the fade: {:?}", m.platform.looks);
    advance(&mut m, 25_000);
    let retries = &m.platform.times[after_fade..];
    assert_eq!(retries.len(), 10, "ten attempts: {retries:?}");
    assert!(retries.windows(2).all(|w| w[1] - w[0] == ICON_RETRY_MS), "every two seconds: {retries:?}");
    advance(&mut m, 60_000);
    assert_eq!(m.platform.looks.len(), after_fade + 10, "then it waits for Explorer");
}

/// Review P10-H1: switching to an empty workspace focuses the desktop (`FocusDesktop`); auto-hide
/// still fades the icons out after the delay without activity.
#[test]
fn auto_hide_fades_the_icons_on_an_empty_workspace() {
    let dir = Dir::new("empty-ws");
    let mut m = dir.manager("auto_hide = true\nauto_hide_delay = 2\nfade = 0", &[]);
    let Response::Ok { .. } = command(&mut m, "focus-workspace 1") else { panic!("refused") };
    assert!(
        m.platform.effects.iter().any(|e| matches!(e, Effect::FocusDesktop { .. })),
        "switching to an empty workspace focuses the desktop: {:?}",
        m.platform.effects
    );
    // Windows reports the activation of Progman.
    focus(&mut m, DESKTOP);
    advance(&mut m, 60_000);
    assert_eq!(last(&m), Some(Look::HIDDEN), "looks: {:?}", m.platform.looks);
    assert_eq!(m.platform.looks.len(), 1);
}

/// Review P10-N7: the foreground window at the start counts (here a fullscreen application:
/// the mouse is not watched until it loses the focus).
#[test]
fn the_foreground_window_at_the_start_counts() {
    let dir = Dir::new("start-fg");
    let fake = Fake { foreground: Some(GAME), ..Fake::default() };
    let mut m = dir.manager_with("auto_hide = true", &[], fake);
    assert!(!m.platform.tracking, "a fullscreen application covers the desktop");
    focus(&mut m, APP);
    assert!(m.platform.tracking);
}

/// Review P10-N3: icons Tessera hid that the shell showed again (the user switched Windows' own
/// "Show desktop icons" on) count as shown: the status says so, and one toggle hides them.
#[test]
fn icons_the_shell_showed_again_count_as_shown() {
    let dir = Dir::new("shown-by-shell");
    let mut m = dir.manager("fade = 0", &[]);
    command(&mut m, "hide-desktop-icons");
    assert_eq!(last(&m), Some(Look::HIDDEN));
    m.platform.view = Some(Look::NORMAL);
    // Right after the hide Explorer may not have handled it yet: not taken as shown.
    assert!(status(&mut m).hidden);
    // Explorer hid them; Tessera sees that a while later (P10v3-N2: a view it has not seen
    // hidden is not taken as shown by the shell).
    m.platform.view = Some(Look::HIDDEN);
    advance(&mut m, ICON_HIDE_SETTLE_MS);
    // The user switches Windows' own setting on.
    m.platform.view = Some(Look::NORMAL);
    let s = status(&mut m);
    assert!(!s.hidden && s.visible, "{s:?}");
    command(&mut m, "toggle-desktop-icons");
    assert_eq!(last(&m), Some(Look::HIDDEN), "one toggle hides them");
    assert!(status(&mut m).hidden);
}

/// Review P10v3-N2: a busy Explorer that handles the hide only after 3 s is not taken for the
/// shell showing the icons; Tessera reads the view again until it sees the hiding take effect
/// (without any status question), and afterwards the shell showing them counts as before.
#[test]
fn a_late_hide_is_seen_and_not_taken_as_shown_by_the_shell() {
    let dir = Dir::new("late-hide");
    let mut m = dir.manager("fade = 0", &[]);
    command(&mut m, "hide-desktop-icons");
    // Explorer is busy: the view stays shown for 3 s.
    m.platform.view = Some(Look::NORMAL);
    advance(&mut m, 2_500);
    let s = status(&mut m);
    assert!(s.hidden, "a view Tessera has not seen hidden yet: {s:?}");
    m.platform.view = Some(Look::HIDDEN);
    // The next read (every two seconds) sees the hiding.
    advance(&mut m, 2_000);
    m.platform.view = Some(Look::NORMAL);
    let s = status(&mut m);
    assert!(!s.hidden && s.visible, "the shell showed them: {s:?}");
    // A view never seen hidden is never taken as shown: the reads end after five tries.
    command(&mut m, "toggle-desktop-icons");
    assert_eq!(last(&m), Some(Look::HIDDEN));
    m.platform.view = Some(Look::NORMAL);
    advance(&mut m, 30_000);
    assert!(status(&mut m).hidden);
    assert!(!m.timers.is_pending(&TimerKey::DesktopIconsHideCheck), "no reads go on");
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

/// From the review: a policy that locks the whole table refuses the commands too.
#[test]
fn a_policy_on_the_whole_table_refuses_the_commands() {
    let dir = Dir::new("policy-table");
    let mut m = dir.manager("", &["desktop_icons"]);
    for c in ["hide-desktop-icons", "toggle-desktop-icons", "show-desktop-icons"] {
        let Response::Error { message } = command(&mut m, c) else { panic!("{c} not refused") };
        assert!(message.contains("desktop_icons"), "{message}");
    }
    assert!(m.platform.looks.is_empty());
}

/// From the review: with the defaults the icons are never touched, whatever happens (commands
/// that change nothing, focus changes, activity, Explorer restarts, display changes, pause).
#[test]
fn the_defaults_never_touch_the_icons() {
    let dir = Dir::new("defaults");
    let mut m = dir.manager("", &[]);
    command(&mut m, "show-desktop-icons");
    command(&mut m, "toggle-pause");
    command(&mut m, "toggle-pause");
    focus(&mut m, DESKTOP);
    m.handle(Msg::DesktopActivity);
    m.handle(Msg::ShellRestarted);
    m.handle(Msg::DesktopIcons(IconsReport::Found));
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 30_000);
    m.shutdown();
    assert!(m.platform.looks.is_empty(), "{:?}", m.platform.looks);
    assert!(m.platform.resets.is_empty());
}

/// From the review: a hide during a fade-in continues from the current alpha; the last look is
/// hidden and the stop gives the normal look back.
#[test]
fn commands_in_the_middle_of_a_fade() {
    let dir = Dir::new("race");
    let mut m = dir.manager("opacity = 60\nfade = 1", &[]);
    advance(&mut m, 450);
    command(&mut m, "hide-desktop-icons");
    advance(&mut m, 30);
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 30);
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 5_000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    let alphas: Vec<i32> = m.platform.looks.iter().map(|l| if l.visible { i32::from(l.alpha) } else { 0 }).collect();
    assert!(alphas.windows(2).all(|w| (w[0] - w[1]).abs() <= 26), "{alphas:?}");
    m.shutdown();
    assert_eq!(last(&m), Some(Look::NORMAL));
}

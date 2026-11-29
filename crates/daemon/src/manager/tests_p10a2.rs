//! Tests of the review of phase 10, attempt 2 (`docs/reviews/phase-10-attempt-2.md`), adopted from
//! `review-tests/phase-10-attempt-2.rs`: the fixes of the desktop icons after attempt 1, against a
//! fake platform that models the style worker as `win/icons.rs` does: a look sent while the icon
//! view is missing reports `NotFound`; the first look after a new view appeared reports `Found`
//! and is not applied; `desktop_icons_look` reads whatever view `find_icon_view` finds now, also
//! one the worker has not seen yet.
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed commit
//! and pass since the fixes (P10v2-N1, P10v2-N3).
//!
//! Changes against the reviewer's version: `bug_a_one_second_delay_fades_out_while_the_mouse_
//! moves_over_the_desktop` reports activity as far apart as the platform's looks do now at most
//! (`activity::REPORT_MS` + `activity::LOOK_MS`, plus a tick of the timer that comes late), not
//! 1250 ms as before the fix; `a_status_query_while_the_view_is_still_missing_keeps_the_hiding` is
//! new.

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};

use tessera_common::desktop::IconChanges;
use tessera_config::{Hotkey, LoadedConfig, Sources};
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use super::*;
use crate::desktop_icons::activity::{LOOK_MS, REPORT_MS};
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
    looks: Vec<(u64, Look)>,
    /// No icon view: every look reports `NotFound`.
    missing: bool,
    /// A new icon view exists that the worker has not seen yet: the next look reports `Found`
    /// and is not applied.
    unseen_view: bool,
    /// What `find_icon_view` finds now (`desktop_icons_look`).
    view: Option<Look>,
    /// Explorer does not respond at the stop.
    hung: bool,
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
            DESKTOP => Some(window(w, "Progman")),
            APP => Some(window(w, "AppClass")),
            GAME => Some(window(w, "GameClass")),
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
        self.looks.push((self.now.get(), look));
        if self.missing {
            self.reports.push(IconsReport::NotFound);
        } else if std::mem::take(&mut self.unseen_view) {
            // `IconView::window`: a new view is reported and left as it is.
            self.reports.push(IconsReport::Found);
        } else {
            self.view = Some(look);
        }
    }
    fn desktop_icons_changed(&self) -> IconChanges {
        if self.hung { IconChanges::ALL } else { IconChanges::default() }
    }
    fn desktop_icons_look(&mut self) -> Option<Look> {
        self.view
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-p10a2-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn manager(&self, icons: &str, fake: Fake) -> Manager<Fake> {
        std::fs::write(
            self.0.join("tessera.toml"),
            format!("[daemon]\nwatch_config = false\n[desktop_icons]\n{icons}"),
        )
        .unwrap();
        let text = format!("[daemon]\nwatch_config = false\n[desktop_icons]\n{icons}");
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

fn last(m: &Manager<Fake>) -> Option<Look> {
    m.platform.looks.last().map(|(_, l)| *l)
}

fn listed(m: &Manager<Fake>) -> IconChanges {
    assert!(m.writer.flush(Duration::from_secs(10)));
    store::load_json::<RecoveryState>(&m.options.recovery_file).unwrap().unwrap_or_default().desktop_icons
}

/// P10v2-N1: Explorer restarts while Tessera hides the icons; its new view (shown, as Explorer
/// creates it) appears after `TaskbarCreated`, before the worker looks again (the retry three
/// seconds later). A status query in between (`tesserac desktop-icons`, the settings tab) read
/// that view with `desktop_icons_look`, took it for icons the user showed with Windows' own
/// setting and dropped the hiding: the icons stayed shown although `hidden = true` is configured.
/// Fixed: no observing while an attempt is due or the view was not found.
#[test]
fn bug_a_status_query_after_an_explorer_restart_drops_the_hiding() {
    let dir = Dir::new("restart-status");
    let mut m = dir.manager("hidden = true\nfade = 0", Fake { view: Some(Look::NORMAL), ..Fake::default() });
    assert_eq!(last(&m), Some(Look::HIDDEN));
    advance(&mut m, 10_000);
    // Explorer is gone; the new one sends TaskbarCreated before its icon view exists.
    m.platform.missing = true;
    m.platform.view = None;
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    advance(&mut m, 500);
    // The new view appears (shown, opaque); the worker has not looked at it yet.
    m.platform.missing = false;
    m.platform.unseen_view = true;
    m.platform.view = Some(Look::NORMAL);
    advance(&mut m, 2_000);
    let s = status(&mut m);
    advance(&mut m, 5_000);
    assert!(s.hidden, "the status query dropped the configured hiding: {s:?}");
    assert_eq!(last(&m), Some(Look::HIDDEN), "the new view ends up shown: {:?}", m.platform.looks);
}

/// P10v2-N1, the case without a time limit: the view appears only after all attempts to find it
/// (Explorer is slow to start). Status queries do not take it for icons the shell showed; the
/// next `TaskbarCreated` gives it the look.
#[test]
fn a_status_query_while_the_view_is_still_missing_keeps_the_hiding() {
    let dir = Dir::new("missing-status");
    let mut m = dir.manager("hidden = true\nfade = 0", Fake { view: Some(Look::NORMAL), ..Fake::default() });
    advance(&mut m, 10_000);
    m.platform.missing = true;
    m.platform.view = None;
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    advance(&mut m, SHELL_SETTLE_MS + u64::from(ICON_RETRIES + 2) * ICON_RETRY_MS);
    assert!(!m.timers.is_pending(&TimerKey::DesktopIconsRetry), "all attempts made");
    m.platform.missing = false;
    m.platform.unseen_view = true;
    m.platform.view = Some(Look::NORMAL);
    for _ in 0..3 {
        advance(&mut m, 5_000);
        let s = status(&mut m);
        assert!(s.hidden && !s.visible, "{s:?}");
        assert!(s.problem.is_some(), "the view is reported missing: {s:?}");
    }
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    advance(&mut m, 1_000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    assert_eq!(m.platform.view, Some(Look::HIDDEN), "the new view got the look");
    let s = status(&mut m);
    assert!(s.hidden && s.problem.is_none(), "{s:?}");
}

/// P10v2-N3: while the mouse keeps moving over the desktop the platform reports activity at
/// least every `REPORT_MS + LOOK_MS` (every second look of its timer, at once when the mouse
/// moves onto the desktop; the reviewed version reported only every 1000 or 1250 ms). Here every
/// report comes a tick of the timer (16 ms) later still. With the smallest delay (1 s, the
/// settings slider allows it) the icons stay; with 1250 ms between reports they faded out and in
/// again while the mouse moved.
#[test]
fn bug_a_one_second_delay_fades_out_while_the_mouse_moves_over_the_desktop() {
    let dir = Dir::new("delay-1s");
    let mut m = dir.manager("auto_hide = true\nauto_hide_delay = 1\nfade = 0.2", Fake::default());
    for _ in 0..16 {
        m.handle(Msg::DesktopActivity);
        advance(&mut m, REPORT_MS + LOOK_MS + 16);
    }
    let dips: Vec<_> = m.platform.looks.iter().filter(|(_, l)| !l.visible || l.alpha < 255).collect();
    assert!(dips.is_empty(), "{} looks faded while the mouse kept moving, from {:?}", dips.len(), dips.first());
    advance(&mut m, 1_000);
    assert_eq!(last(&m), Some(Look::HIDDEN), "and fade out once the mouse rests");
}

/// The same reports with a delay of two seconds: the icons stay.
#[test]
fn ok_a_two_second_delay_holds_while_the_mouse_moves_over_the_desktop() {
    let dir = Dir::new("delay-2s");
    let mut m = dir.manager("auto_hide = true\nauto_hide_delay = 2\nfade = 0.2", Fake::default());
    for _ in 0..8 {
        m.handle(Msg::DesktopActivity);
        advance(&mut m, 1_250);
    }
    assert!(m.platform.looks.is_empty(), "{:?}", m.platform.looks);
    advance(&mut m, 2_000);
    assert_eq!(last(&m), Some(Look::HIDDEN), "and fade out once the mouse rests");
}

/// The same restart without a status query: the worker finds the new view at the retry, reports
/// it, and the hiding is applied to it (P10-N2 as fixed).
#[test]
fn ok_a_restart_without_a_query_hides_the_new_view() {
    let dir = Dir::new("restart-quiet");
    let mut m = dir.manager("hidden = true\nfade = 0.2", Fake { view: Some(Look::NORMAL), ..Fake::default() });
    advance(&mut m, 10_000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    m.platform.missing = true;
    m.platform.view = None;
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    advance(&mut m, 500);
    m.platform.missing = false;
    m.platform.unseen_view = true;
    m.platform.view = Some(Look::NORMAL);
    advance(&mut m, 10_000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    assert!(status(&mut m).hidden);
}

/// P10-N1 after `TaskbarCreated`: the attempts for a missing view are spaced by at least two
/// seconds and stop after the documented number, also while a fade sends ten looks.
#[test]
fn ok_attempts_after_taskbar_created_are_spaced() {
    let dir = Dir::new("retries");
    let mut m = dir.manager("opacity = 40\nfade = 0.2", Fake::default());
    advance(&mut m, 1_000);
    let before = m.platform.looks.len();
    m.platform.missing = true;
    m.handle(Msg::ShellRestarted);
    pump(&mut m);
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 60_000);
    let times: Vec<u64> = m.platform.looks[before..].iter().map(|(t, _)| *t).collect();
    // The resend, the fade of the command (ten looks within 200 ms), then the attempts.
    let attempts: Vec<u64> = times.iter().copied().filter(|t| *t >= 1_000 + 1_000).collect();
    assert!(attempts.windows(2).all(|w| w[1] - w[0] >= ICON_RETRY_MS), "{times:?}");
    assert!(attempts.len() <= 11, "{times:?}");
    assert!(attempts.len() >= 9, "{times:?}");
}

/// P10-N4: the record grows with what Tessera changed and only shrinks at a clean stop; a stop
/// while Explorer hangs keeps it.
#[test]
fn ok_the_record_follows_the_changes() {
    let dir = Dir::new("record");
    let mut m = dir.manager("fade = 0", Fake::default());
    assert_eq!(listed(&m), IconChanges::default(), "nothing changed, nothing listed");
    command(&mut m, "hide-desktop-icons");
    assert_eq!(listed(&m), IconChanges { layered: false, hidden: true });
    command(&mut m, "show-desktop-icons");
    assert_eq!(listed(&m), IconChanges { layered: false, hidden: true }, "listed until the stop");
    m.platform.hung = true;
    m.shutdown();
    assert_eq!(listed(&m), IconChanges { layered: false, hidden: true }, "kept: Explorer hangs");
    drop(m);
    let mut m = dir.manager("fade = 0", Fake::default());
    m.shutdown();
    assert_eq!(listed(&m), IconChanges::default(), "a clean stop clears it");
}

/// Random commands, activity, focus changes, pauses, restarts and worker reports at the manager:
/// every look handed to the platform is covered by the recovery record (recorded before the
/// change), deadlines are in the future, and a clean stop ends with the normal look and an
/// empty record.
#[test]
fn ok_random_manager_sequences_keep_the_record_ahead() {
    let mut seed = 0x0bad_5eed_u64;
    let mut next = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let mut checked = 0;
    for case in 0..60 {
        let dir = Dir::new(&format!("random-{case}"));
        let opacity = 10 + next(91);
        let cfg = format!(
            "opacity = {opacity}\nhidden = {}\nauto_hide = {}\nauto_hide_delay = {}\nfade = {}",
            next(4) == 0,
            next(2) == 0,
            1 + next(3),
            ["0", "0.2", "1"][usize::try_from(next(3)).unwrap()]
        );
        let mut m = dir.manager(&cfg, Fake::default());
        let mut opacity_failed = false;
        for _ in 0..40 {
            let seen = m.platform.looks.len();
            match next(12) {
                0 => drop(command(&mut m, "toggle-desktop-icons")),
                1 => drop(command(&mut m, "hide-desktop-icons")),
                2 => drop(command(&mut m, "show-desktop-icons")),
                3 => m.handle(Msg::DesktopActivity),
                4 => {
                    let w = [DESKTOP, APP, GAME][usize::try_from(next(3)).unwrap()];
                    m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: w }));
                    m.flush();
                }
                5 => drop(command(&mut m, "toggle-pause")),
                6 => m.handle(Msg::ShellRestarted),
                7 => m.platform.unseen_view = true,
                8 => m.handle(Msg::DisplayChanged),
                9 if next(8) == 0 => {
                    opacity_failed = true;
                    m.handle(Msg::DesktopIcons(IconsReport::OpacityUnsupported("refused".into())));
                }
                10 => drop(status(&mut m)),
                _ => {}
            }
            pump(&mut m);
            advance(&mut m, next(3_000));
            if let Some(at) = m.timers.deadline(&TimerKey::DesktopIcons) {
                assert!(at > m.platform.now.get(), "a deadline in the past");
            }
            let record = m.tracked.desktop_icons;
            for (_, look) in &m.platform.looks[seen..] {
                checked += 1;
                if !look.visible {
                    assert!(record.hidden, "{look:?} sent without being recorded ({cfg})");
                } else if look.alpha < 255 && !opacity_failed {
                    assert!(record.layered, "{look:?} sent without being recorded ({cfg})");
                }
            }
        }
        m.shutdown();
        if !m.platform.looks.is_empty() {
            assert_eq!(last(&m), Some(Look::NORMAL), "a stop gives the icons back ({cfg})");
        }
        assert_eq!(listed(&m), IconChanges::default(), "nothing left after a clean stop ({cfg})");
    }
    assert!(checked > 500, "{checked} looks checked");
}

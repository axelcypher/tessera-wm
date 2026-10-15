//! Tests of the review of phase 10, attempt 1 (`docs/reviews/phase-10-attempt-1.md`): the
//! desktop icons (opacity, hide/show commands, auto-hide).
//!
//! The file is a test module of the daemon's manager (it needs the manager's internals and the
//! portable state machine `crate::desktop_icons`):
//!
//! ```text
//! cp review-tests/phase-10-attempt-1.rs crates/daemon/src/manager/review_p10a1.rs
//! # in crates/daemon/src/manager.rs, next to `mod tests_desktop_icons;`:
//! #   #[cfg(test)] mod review_p10a1;
//! cargo test -p tessera-daemon --lib review_p10a1 -- --nocapture
//! # then remove the line and the copy again
//! ```
//!
//! `ok_*` tests check behaviour the review relies on and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};

use tessera_config::{DesktopIconsConfig, Hotkey, LoadedConfig, Sources};
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Request, Response};

use super::*;
use crate::desktop_icons::{DesktopIcons, IconsCommand, IconsReport, Look};
use crate::hotkeys::KeyBinding;
use crate::msg::{IpcCall, Msg, RawEvent, RawKind};
use crate::platform::{Companion, Platform, TrayStatus};

/// `Progman`, the window `GetShellWindow` returns (activated by `Effect::FocusDesktop`).
const DESKTOP: WindowId = WindowId(0x10);

#[derive(Default)]
struct Fake {
    now: Cell<u64>,
    looks: Vec<(u64, Look)>,
    effects: Vec<Effect>,
    /// The icon view does not exist: every look makes the style worker report `NotFound`, as
    /// `IconView::window` does.
    missing: bool,
    reports: Vec<IconsReport>,
}

impl Platform for Fake {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }
    fn window_info(&mut self, w: WindowId) -> Option<WindowInfo> {
        (w == DESKTOP).then(|| WindowInfo {
            id: w,
            pid: 100,
            title: "Program Manager".into(),
            class: "Progman".into(),
            exe: "explorer.exe".into(),
            path: "C:\\Windows\\explorer.exe".into(),
            rect: Rect::new(0, 0, 1920, 1080),
            flags: WindowFlags { visible: true, ..WindowFlags::default() },
            process_started: 1,
        })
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
        self.looks.push((self.now.get(), look));
        if self.missing {
            self.reports.push(IconsReport::NotFound);
        }
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-review-p10-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn manager(&self, icons: &str, locked: &[&str], fake: Fake) -> Manager<Fake> {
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

fn command(m: &mut Manager<Fake>, text: &str) -> Response {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    m.handle(Msg::Ipc(IpcCall {
        request: Request::Command { command: text.into() },
        peer: tessera_ipc::Peer::unknown(),
        reply,
    }));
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

/// Steps through the timers up to `ms` later, delivering the worker's reports after each one.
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

// ------------------------------------------------------------------------------------------------
// P10-H1: auto-hide never fades the icons on an empty workspace
// ------------------------------------------------------------------------------------------------

/// Tessera itself gives the focus to the desktop (`Effect::FocusDesktop`, i.e. `GetShellWindow`,
/// `Progman`) when the user switches to an empty workspace. From then on `desktop_focused`
/// disarms auto-hide: the icons stay until another window gets the focus, however long the
/// mouse rests. The owner's wish: fade out after N seconds without mouse activity over the
/// desktop.
#[test]
fn bug_auto_hide_never_fades_the_icons_on_an_empty_workspace() {
    let dir = Dir::new("empty-ws");
    let mut m = dir.manager("auto_hide = true\nauto_hide_delay = 2\nfade = 0", &[], Fake::default());
    let Response::Ok { .. } = command(&mut m, "focus-workspace 1") else { panic!("refused") };
    assert!(
        m.platform.effects.iter().any(|e| matches!(e, Effect::FocusDesktop { .. })),
        "switching to an empty workspace focuses the desktop: {:?}",
        m.platform.effects
    );
    // Windows reports the activation of Progman.
    m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: DESKTOP }));
    m.flush();
    advance(&mut m, 60_000);
    assert_eq!(
        last(&m),
        Some(Look::HIDDEN),
        "60 s on an empty workspace without moving the mouse: the icons should have faded out (looks: {:?})",
        m.platform.looks
    );
}

/// The same at the level of the state machine: a focused desktop disarms the auto-hide delay.
#[test]
fn bug_a_focused_desktop_disarms_auto_hide() {
    let cfg = DesktopIconsConfig { auto_hide: true, auto_hide_delay: 5.0, fade: 0.0, ..DesktopIconsConfig::default() };
    let mut icons = DesktopIcons::new(&cfg, 0);
    icons.foreground(true, false, 1000);
    assert_eq!(icons.poll(1000), None);
    assert!(icons.next_deadline(1000).is_some(), "the delay should run while the desktop has the focus");
}

// ------------------------------------------------------------------------------------------------
// P10-N2: the retries for a missing icon view are used up by one fade
// ------------------------------------------------------------------------------------------------

/// Every look sent while the icon view is missing makes the style worker report `NotFound`, and
/// every report counts as one of the ten retries. A start-up fade (ten steps) uses them all at
/// once: instead of ten attempts over 20 s ("every two seconds, ten times", daemon.md) there is
/// one, after 2 s. A view that appears later (Explorer still starting, taskbar already there, so
/// no `TaskbarCreated` follows) gets its opacity only with the next display change, reload,
/// pause or command.
#[test]
fn bug_a_start_up_fade_uses_up_the_retries_for_a_missing_icon_view() {
    let dir = Dir::new("retries");
    let fake = Fake { missing: true, ..Fake::default() };
    let mut m = dir.manager("opacity = 40\nfade = 0.2", &[], fake);
    advance(&mut m, 200);
    let after_fade = m.platform.looks.len();
    assert_eq!(after_fade, 10, "the fade: {:?}", m.platform.looks);
    advance(&mut m, 25_000);
    let retries = m.platform.looks.len() - after_fade;
    assert!(retries >= 10, "only {retries} attempt(s) to find the icon view in 25 s: {:?}", m.platform.looks);
}

// ------------------------------------------------------------------------------------------------
// P10-N3: TaskbarCreated shows hidden icons for a moment
// ------------------------------------------------------------------------------------------------

/// `shell_restarted` assumes a new icon view and fades from the normal look. The first look
/// handed out is "visible, opaque": the worker removes the layering and posts `SW_SHOWNA` on
/// the view Tessera hid, if the view survived (TaskbarCreated without an Explorer restart).
#[test]
fn bug_taskbar_created_hands_out_a_visible_look_while_hidden() {
    let cfg = DesktopIconsConfig { hidden: true, fade: 0.2, ..DesktopIconsConfig::default() };
    let mut icons = DesktopIcons::new(&cfg, 0);
    let mut now = 0;
    while let Some(at) = {
        icons.poll(now);
        icons.next_deadline(now)
    } {
        now = at;
    }
    assert_eq!(icons.sent(), Look::HIDDEN);
    icons.shell_restarted(now + 10);
    let first = icons.poll(now + 10).unwrap();
    assert!(!first.visible, "the icons are hidden; the re-applied look should be too: {first:?}");
}

// ------------------------------------------------------------------------------------------------
// ok: the state machine under random inputs
// ------------------------------------------------------------------------------------------------

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn expected(icons: &DesktopIcons, cfg: &DesktopIconsConfig) -> Look {
    let s = icons.status(false);
    if s.paused {
        Look::NORMAL
    } else if s.hidden || s.auto_hidden {
        Look::HIDDEN
    } else {
        Look { visible: true, alpha: if s.opacity_supported { cfg.alpha() } else { 255 } }
    }
}

/// Random commands, activity, focus changes, pauses, reloads, Explorer restarts and an opacity
/// failure, polled at every deadline like the manager does. Checked after every step:
/// * deadlines lie in the future;
/// * without opacity every visible look is opaque;
/// * with fades, consecutive looks change the alpha by at most one step (no jumps), also when a
///   command arrives in the middle of a fade; hiding happens only after fading out;
/// * once nothing is due, the look handed out last is the target of the state.
#[test]
fn ok_random_inputs_keep_the_looks_consistent() {
    let mut rng = Lcg(0x5eed_1234);
    let mut checked = 0u64;
    for _case in 0..400 {
        let mut cfg = DesktopIconsConfig {
            opacity: u8::try_from(10 + rng.below(91)).unwrap(),
            hidden: rng.below(4) == 0,
            auto_hide: rng.below(2) == 0,
            auto_hide_delay: 1.0 + rng.below(5) as f64,
            fade: [0.05, 0.2, 1.0, 2.0][usize::try_from(rng.below(4)).unwrap()],
        };
        let mut now = rng.below(1000);
        let mut icons = DesktopIcons::new(&cfg, now);
        let mut prev: Option<Look> = None;
        let mut opacity_ok = true;
        let max_step = 26; // 255 / 10, rounded up
        for _step in 0..60 {
            // An input.
            let mut jump_allowed = false;
            match rng.below(12) {
                0 => {
                    icons.command(IconsCommand::Hide, now);
                }
                1 => {
                    icons.command(IconsCommand::Show, now);
                }
                2 => {
                    icons.command(IconsCommand::Toggle, now);
                }
                3 | 4 => icons.activity(now),
                5 => icons.foreground(rng.below(2) == 0, rng.below(3) == 0, now),
                6 => icons.set_paused(rng.below(2) == 0, now),
                7 => {
                    cfg.opacity = u8::try_from(10 + rng.below(91)).unwrap();
                    cfg.auto_hide = rng.below(2) == 0;
                    icons.configure(&cfg, now);
                }
                8 => {
                    icons.shell_restarted(now);
                    jump_allowed = true;
                }
                9 if rng.below(10) == 0 => {
                    icons.opacity_failed("refused".into(), now);
                    opacity_ok = false;
                    jump_allowed = true;
                }
                _ => {}
            }
            // Poll at every deadline within a random stretch of time.
            let until = now + rng.below(3000);
            loop {
                if let Some(look) = icons.poll(now) {
                    if !opacity_ok && look.visible {
                        assert_eq!(look.alpha, 255, "translucent without opacity");
                    }
                    if let Some(p) = prev
                        && opacity_ok
                        && !jump_allowed
                    {
                        let a = if p.visible { i32::from(p.alpha) } else { 0 };
                        let b = if look.visible { i32::from(look.alpha) } else { 0 };
                        assert!((a - b).abs() <= max_step, "jump {p:?} -> {look:?} (cfg {cfg:?})");
                    }
                    jump_allowed = false;
                    prev = Some(look);
                    checked += 1;
                }
                match icons.next_deadline(now) {
                    Some(at) => {
                        assert!(at > now, "deadline {at} not after {now}");
                        if at > until {
                            now = until;
                            break;
                        }
                        now = at;
                    }
                    None => {
                        assert_eq!(icons.sent(), expected(&icons, &cfg), "settled on the wrong look (cfg {cfg:?})");
                        now = until;
                        break;
                    }
                }
            }
        }
    }
    assert!(checked > 10_000, "{checked} looks checked");
}

// ------------------------------------------------------------------------------------------------
// ok: policy, defaults, recovery
// ------------------------------------------------------------------------------------------------

/// A policy that locks the whole table refuses the commands too; the status says so.
#[test]
fn ok_a_policy_on_the_whole_table_refuses_the_commands() {
    let dir = Dir::new("policy");
    let mut m = dir.manager("", &["desktop_icons"], Fake::default());
    for c in ["hide-desktop-icons", "toggle-desktop-icons", "show-desktop-icons"] {
        let Response::Error { message } = command(&mut m, c) else { panic!("{c} not refused") };
        assert!(message.contains("desktop_icons"), "{message}");
    }
    assert!(m.platform.looks.is_empty());
}

/// With the defaults the icons are never touched, whatever happens (commands that change
/// nothing, focus changes, pointer reports, Explorer restarts, display changes, pause).
#[test]
fn ok_defaults_never_touch_the_icons() {
    let dir = Dir::new("defaults");
    let mut m = dir.manager("", &[], Fake::default());
    command(&mut m, "show-desktop-icons");
    command(&mut m, "toggle-pause");
    command(&mut m, "toggle-pause");
    m.handle(Msg::Raw(RawEvent { kind: RawKind::Foreground, window: DESKTOP }));
    m.handle(Msg::DesktopPointer);
    m.handle(Msg::ShellRestarted);
    m.handle(Msg::DisplayChanged);
    advance(&mut m, 30_000);
    m.shutdown();
    assert!(m.platform.looks.is_empty(), "{:?}", m.platform.looks);
}

/// A hide during a fade-in continues from the current alpha; the last look is hidden and the
/// stop gives the normal look back.
#[test]
fn ok_commands_in_the_middle_of_a_fade() {
    let dir = Dir::new("race");
    let mut m = dir.manager("opacity = 60\nfade = 1", &[], Fake::default());
    advance(&mut m, 450);
    command(&mut m, "hide-desktop-icons");
    advance(&mut m, 30);
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 30);
    command(&mut m, "toggle-desktop-icons");
    advance(&mut m, 5_000);
    assert_eq!(last(&m), Some(Look::HIDDEN));
    let alphas: Vec<i32> =
        m.platform.looks.iter().map(|(_, l)| if l.visible { i32::from(l.alpha) } else { 0 }).collect();
    assert!(alphas.windows(2).all(|w| (w[0] - w[1]).abs() <= 26), "{alphas:?}");
    m.shutdown();
    assert_eq!(last(&m), Some(Look::NORMAL));
}

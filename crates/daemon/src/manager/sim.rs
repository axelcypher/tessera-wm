//! Property test of the manager against an asynchronous simulated desktop.
//!
//! The `Desktop` fake of `tests.rs` applies effects immediately and never echoes them. Windows
//! does neither, and the interesting failures of a tiling window manager (windows that stay
//! hidden forever, windows of other programs that suddenly appear) come from exactly that. The
//! [`Sim`] desktop models:
//!
//! * **The effect executor** of the daemon (`win::platform::WinPlatform`): which
//!   `ShowWindowAsync` command an effect becomes in each hiding mode, the positions of minimized
//!   windows applied when they are shown or restored, restores and unmaximizes of hidden windows
//!   deferred until they are shown, the frames focus follows mouse aims at, `forget_window` and
//!   `release_window`. [`Executor`] mirrors that code; keep the two in sync. Two parts run the
//!   daemon's own code: the **mover** (`crate::motion`: how each position request is carried
//!   out, the delayed fix-ups after monitor changes, which a later request supersedes) and the
//!   **style worker** (`crate::style_queue`), which runs asynchronously, like the real worker
//!   thread: transparency and title bar changes happen when the test lets the worker run, wait
//!   while their window does not respond (a *hung* application), and are lost with the process.
//! * **Asynchronous execution**: every request is queued for the target window's thread and
//!   executed later (the property test decides when), in order per window, interleaved with the
//!   requests for other windows and with what users and applications do in the meantime.
//!   Requests posted by an instance that crashed or stopped are still executed: the messages are
//!   in the applications' queues.
//! * **Notifications**: executing a request, and every user or application action, raises the
//!   WinEvents Windows raises. They are queued in the manager's message channel together with
//!   hotkeys, IPC commands, display and configuration changes, and are processed when the test
//!   delivers them. The manager gathers window information when it processes a notification, so
//!   it often sees a newer state than the one that caused the notification.
//! * **Ground truth**: the simulator knows who made a window invisible or minimized (Tessera, the
//!   application, the user), which the manager can only infer from notifications.
//!
//! Applications open windows (ordinary ones, maximized, fullscreen, ones that rules place on
//! other workspaces, slow starters, floating ones, invisible helper windows that are never meant
//! to be shown, tool windows, ones whose title bar a rule removes), close them, hide them (closed
//! to the notification area), show them again (restoring them, or with `SW_SHOW`, which keeps a
//! minimized window minimized), go fullscreen, rename them and stop responding. The user clicks, minimizes, restores, maximizes and
//! drags windows; the shell cloaks windows (virtual desktops); monitors come and go; time jumps
//! past the expectation TTL of the core. Window handles are reused by windows of other processes.
//! On the daemon side the test sends hotkeys and IPC commands, reloads the configuration (also
//! switching the hiding mode), simulates internal errors (recovered like `Manager::run` does),
//! crashes (with and without losing the latest state file writes, with and without the panic
//! hook), stops cleanly and restarts, and reboots the machine.
//!
//! # Oracles
//!
//! * **No foreign window shown**: a request of Tessera never makes a window visible that the
//!   application hid (closed to the tray, invisible helper windows) and never restores a window
//!   the user minimized (unless the user explicitly asked, e.g. `focus-app`). Checked whenever a
//!   request executes.
//! * **No window lost**: once everything has settled, every window Tessera hid is managed and
//!   known to be hidden by the running instance (so it is shown again when its workspace becomes
//!   visible), also right after a crash and restart. Conversely, no window the running instance
//!   believes hidden is on screen (visible, not minimized, not cloaked).
//! * **No window permanently hidden**: after a clean stop (and after the applications processed
//!   the requests), no window is hidden, minimized, transparent or without its title bar because
//!   of Tessera. A window whose application does not respond may keep its transparency or lack
//!   its title bar, if the recovery file lists it (the next start makes the change).
//! * **Every window where Tessera believes it**: once everything has settled (fix-ups included),
//!   every window Tessera arranges is at the frame Tessera last asked for, unless the user or its
//!   application moved, maximized or fullscreened it since.
//! * **No other window moved**: Tessera (the manager, the executor and its mover thread) asks
//!   only windows the core manages to move, never one it gave up or never managed (e.g. when the
//!   user restores it from the taskbar). Checked after every manager call and every run of the
//!   mover.
//! * The invariants of the core hold after every step.
//!
//! # Accepted limitations
//!
//! Some situations cannot be told apart, by the daemon or by anyone looking only at what Windows
//! reports. The simulator marks the affected window state as *ambiguous* (or the window as
//! *unattributable*), which exempts it from the oracles above until the state changes again (or
//! the window is visible and quiet again). Each case below was found by this test and analysed;
//! the daemon handles everything else exactly.
//!
//! 1. **Requests in flight.** An application hides its window while show/hide requests of Tessera
//!    for it are still queued: the requests run afterwards (and may show it again), or the
//!    application's notification looks like the echo of Tessera's hide. Whatever those requests
//!    do to the window is part of the race (`Queued::tainted`). Once the core took one
//!    notification for the echo of the wrong request, it may do so again with the next one:
//!    requests for the window posted before the notifications of a tainted request were
//!    processed are part of the race as well (this also applies to the tainted requests of
//!    case 2).
//! 2. **Decisions on stale information.** Tessera hides a window whose application hid it (and
//!    maybe showed it again since), or that the user or its application showed or restored again
//!    after Tessera hid it, a moment before (the notification is still on its way): the
//!    notification is taken for the echo of
//!    Tessera's own request. With minimize-hiding the same holds for a window the user minimized
//!    a moment before, whether Tessera hides or shows it: Tessera's minimize and the user's look
//!    identical (the documented limitation of `HidingBehaviour::Minimize`). With hide-hiding, a
//!    window the user minimized a moment before Tessera hid it is told apart, also when the
//!    hiding behaviour is switched to minimizing later (the core remembers that it used
//!    `SW_HIDE`). Ambiguous is a window the user minimized a moment before Tessera minimized it on
//!    request (`minimize`). *Simplified*, not indistinguishable: with minimize-hiding, a window
//!    the user minimizes after Tessera skipped minimizing it (its application had hidden it:
//!    minimizing would have shown it) and before Tessera showed it again: the executor knows that
//!    it sent nothing, but does not tell the core, so the user's minimize is taken for the late
//!    echo of Tessera's (the window stays on its workspace instead of leaving it).
//! 3. **Undone and redone.** Tessera hid a window; its application or the user showed (restored)
//!    it and it is hidden (minimized) again before Tessera processed the first notification: the
//!    second action looks like a late echo of Tessera's own hide.
//! 4. **Recovery with information in flight.** The panic hook, a stop and the crash recovery of
//!    the next instance undo what Tessera believes it hid. Requests they post while the
//!    application's hide notification is still on its way, or while requests of the previous
//!    state machine are still queued for the window, are excused.
//! 5. **Internal errors.** A state machine restarted after an internal error knows nothing about
//!    the requests and notifications of its predecessor that are still in flight; it cannot
//!    attribute the notifications they cause (the window becomes unattributable).
//! 6. **Hung applications.** A request processed, or a notification delivered, later than the
//!    core's expectation TTL (2.5 s) after it was issued can be attributed to the wrong request
//!    (the window becomes unattributable).
//! 7. **Crashes.** What the crashed instance had not yet learned (notifications it never
//!    processed, and actions that followed such notifications) is unknown to its state files. If
//!    the latest writes of the state files were lost as well, everything that happened to a
//!    window since the last write that reached the disk is unknown, including windows Tessera hid
//!    in that interval (they stay hidden) and windows it made transparent.
//!
//! Not modelled: window handles of one process are not reused by the same process (a recovery
//! entry identifies a window by handle, executable, process id and process start time, so two
//! windows of one process with the same handle cannot be told apart; Windows hands out a handle
//! value again only long after the old window is gone), and the requests of a crashed or stopped
//! instance are processed before the next instance starts (an application hung across a restart
//! is case 6 for the next instance).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use proptest::prelude::*;
use tessera_config::Hotkey;
use tessera_core::settings::HidingBehaviour;
use tessera_core::{Effect, MonitorInfo, Point, Rect, WindowFlags, WindowId, WindowInfo, WmSettings};
use tessera_ipc::{Peer, Request};

use super::{Exit, Manager, Options, load_config};
use crate::hotkeys::KeyBinding;
use crate::motion::{EarlierTargets, MoveAction, MoverState, plan_position};

type MoveCmd = crate::motion::MoveCmd<WindowId>;
use crate::msg::{IpcCall, Msg, RawEvent, RawKind, StopSignal};
use crate::platform::{Companion, Platform, TrayStatus};
use crate::recovery::RecoveryState;
use crate::style_queue::StyleQueue;

// ------------------------------------------------------------------------------------------------
// The simulated desktop
// ------------------------------------------------------------------------------------------------

/// Number of window handles applications use (handles are reused).
const SLOTS: u8 = 8;
/// The alpha the style worker gives a window that should be opaque but does not answer yet
/// (`win::worker::OPAQUE_WAITING`).
const OPAQUE_WAITING: u8 = 254;
/// The desktop window (`Progman`, explorer.exe): activated by `FocusDesktop`.
const DESKTOP: WindowId = WindowId(1);
/// The taskbar (`Shell_TrayWnd`).
const TASKBAR: WindowId = WindowId(2);
/// How long the core expects the echo of its requests (`PENDING_TTL_MS` of the core).
const CORE_TTL_MS: u64 = 2_500;
/// Rectangle Windows reports for minimized windows.
const ICONIC: Rect = Rect::new(-32_000, -32_000, 160, 28);

fn handle(slot: u8) -> WindowId {
    WindowId(0x100 + u64::from(slot % SLOTS) * 4)
}

/// Payload of a simulated internal error (see [`Sim::explode`]).
#[derive(Debug)]
struct SimulatedError;

/// Who caused the current invisible or minimized state of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Tessera,
    App,
    User,
}

/// What an application window is like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// An ordinary application window.
    App,
    /// Opens maximized (browsers and editors remember the state).
    Maximized,
    /// A borderless fullscreen game (a captionless popup: never managed).
    Game,
    /// A video player that opens fullscreen; a rule manages it.
    Player,
    /// Closes to the notification area (hides itself on `WM_CLOSE`).
    Tray,
    /// A rule places it on workspace "2".
    Ruled,
    /// A rule places it on workspace "3" and follows it there.
    Follow,
    /// A rule delays managing it (`slow-start`).
    Slow,
    /// A rule floats it.
    Float,
    /// An invisible helper window (message windows, GDI+ and IME windows): created hidden and
    /// never meant to be shown. It would pass the management heuristics if it were visible.
    Helper,
    /// A visible tool window (palettes): never managed.
    Tool,
}

impl Kind {
    fn exe(self, variant: u8) -> String {
        match self {
            Self::App | Self::Maximized => format!("app{}.exe", variant % 3),
            Self::Game => "game.exe".into(),
            Self::Player => "player.exe".into(),
            Self::Tray => "tray.exe".into(),
            Self::Ruled => "ws2.exe".into(),
            Self::Follow => "follow.exe".into(),
            Self::Slow => "slow.exe".into(),
            Self::Float => "float.exe".into(),
            Self::Helper => "helper.exe".into(),
            Self::Tool => "tool.exe".into(),
        }
    }

    /// Whether the application ever shows the window itself.
    const fn shown_by_app(self) -> bool {
        !matches!(self, Self::Helper)
    }
}

/// A request sent to a window's thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Req {
    /// `ShowWindowAsync(SW_HIDE)`.
    Hide,
    /// `SW_SHOWNA`: shows without changing the minimized or maximized state.
    ShowNa,
    /// `SW_SHOWNOACTIVATE`: shows and restores from the minimized or maximized state.
    ShowNoActivate,
    /// `SW_SHOWMINNOACTIVE`: shows minimized.
    ShowMinNoActive,
    /// `SW_MINIMIZE`.
    Minimize,
    /// `SW_MAXIMIZE` (activates).
    Maximize,
    /// `SetWindowPos` with `SWP_ASYNCWINDOWPOS`.
    Move(Rect),
    /// `SetForegroundWindow`; the activation is processed after the requests queued before it.
    Activate,
    /// `PostMessage(WM_CLOSE)`.
    Close,
}

impl Req {
    /// Requests that change whether the window is visible or minimized.
    const fn affects_visibility(self) -> bool {
        matches!(
            self,
            Self::Hide | Self::ShowNa | Self::ShowNoActivate | Self::ShowMinNoActive | Self::Minimize | Self::Maximize
        )
    }
}

/// Why Tessera sent a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// Arranging, showing and hiding windows: must never undo what users or applications did.
    Layout,
    /// An explicit request of the user (`minimize`, `toggle-maximize`, `close`, `focus-app`
    /// restoring a minimized window).
    User,
    /// Undoing what Tessera changed: the panic hook, `restore_desktop` (stop, recovery from an
    /// internal error) and the crash recovery of a starting instance.
    Recovery,
}

#[derive(Debug, Clone, Copy)]
struct Queued {
    req: Req,
    why: Why,
    /// Posted by a recovery path while the notification of the application hiding the window
    /// was still on its way to the manager, or while requests that change the window's
    /// visibility were still queued (sent by a state machine that is gone now).
    stale: bool,
    /// When it was posted.
    posted_at: u64,
    /// The application hid the window while the request was queued (see `Sim::app_hide`), or
    /// Tessera decided on stale information (see `Sim::stale_decision`): whatever the request
    /// does to the window is part of that race. So is every later visibility request for the
    /// window posted before the notifications of this one were processed (see
    /// `OsWindow::taint_note`).
    tainted: bool,
}

/// A top level window.
#[derive(Debug, Clone)]
struct OsWindow {
    /// What `window_info` reports (`flags.maximized` is false while minimized, like `IsZoomed`).
    info: WindowInfo,
    kind: Kind,
    /// Frame of the normal (restored) state.
    normal: Rect,
    /// Restores to the maximized state (`WPF_RESTORETOMAXIMIZED`).
    restore_maximized: bool,
    /// Why the window is invisible (`None` while visible).
    hidden_by: Option<Cause>,
    /// Why the window is minimized (`None` while not minimized).
    minimized_by: Option<Cause>,
    /// The cause of the hidden state cannot be told apart from Tessera's own doing.
    hidden_ambiguous: bool,
    /// The cause of the minimized state cannot be told apart from Tessera's own doing.
    minimized_ambiguous: bool,
    /// Notification of the action that hid the window (application) and the latest notification
    /// about the window that was not processed when that happened.
    hide_note: Option<u64>,
    hide_depends: Option<u64>,
    /// Same for the user's minimize.
    min_note: Option<u64>,
    min_depends: Option<u64>,
    /// Notification of the latest action of the application or the user that undid Tessera's
    /// hiding (showed or restored the window).
    undid_tessera: Option<u64>,
    /// The latest notification caused by a tainted request (see `Queued::tainted`). Until it is
    /// processed, the core may attribute notifications to the wrong one of its requests (the
    /// count of expected echoes is off), so visibility requests posted meanwhile are tainted.
    taint_note: Option<u64>,
    /// `WS_EX_LAYERED` and the layered alpha (255 = opaque).
    layered: bool,
    alpha: u8,
    /// Transparency left by Tessera cannot be attributed (lost state file writes).
    alpha_waived: bool,
    /// Tessera removed the title bar (`info.flags.caption` is false while it is removed).
    caption_removed: bool,
    /// A title bar removed by Tessera cannot be attributed (lost state file writes).
    caption_waived: bool,
    /// An always-on-top state set by Tessera cannot be attributed (lost state file writes).
    topmost_waived: bool,
    /// The application does not respond to messages sent to it (the style worker's changes of
    /// the window wait). Requests posted to it are processed whenever the test lets them run,
    /// as for any application.
    hung: bool,
    /// With minimize-hiding the executor skipped a hide of the window because its application
    /// had hidden it: a minimize of the user looks like the echo of that hide until Tessera
    /// shows the window again (accepted limitation 2).
    minimize_skipped: bool,
    /// The user or the application moved or resized the window (dragging, maximizing,
    /// fullscreen) since Tessera last asked for a position.
    user_moved: bool,
    /// Tessera cannot attribute the notifications about the window (cleared once the window is
    /// visible and nothing about it is in flight): requests or notifications concerning it were
    /// in flight when Tessera recovered from an internal error (the restarted state machine
    /// knows nothing about them), or its application processed a request, or the manager a
    /// notification, later than the expectation TTL of the core after it was issued (a hung
    /// application or a stalled system).
    unattributable: bool,
    /// Requests queued for the window's thread.
    queue: VecDeque<Queued>,
    /// Last step in which anything about the window changed (lost writes, see `World::crash`).
    touched: usize,
}

impl OsWindow {
    fn describe(&self) -> String {
        let f = self.info.flags;
        format!(
            "{} {:?} pid {}/{} visible={} minimized={} maximized={} fullscreen={} cloaked={} hidden_by={:?}{} minimized_by={:?}{} alpha={} caption={} hung={} rect={:?}",
            self.info.exe,
            self.kind,
            self.info.pid,
            self.info.process_started,
            f.visible,
            f.minimized,
            f.maximized,
            f.fullscreen,
            f.cloaked,
            self.hidden_by,
            if self.hidden_ambiguous { " (ambiguous)" } else { "" },
            self.minimized_by,
            if self.minimized_ambiguous { " (ambiguous)" } else { "" },
            self.alpha,
            f.caption,
            self.hung,
            self.info.rect,
        )
    }

    const fn displayed(&self) -> bool {
        let f = self.info.flags;
        f.visible && !f.minimized && !f.cloaked
    }
}

/// An entry of the manager's message channel.
#[derive(Debug)]
struct Note {
    seq: u64,
    window: Option<WindowId>,
    msg: Msg,
    /// When the core started expecting it: a notification caused by a request of Tessera is
    /// expected since the request was posted (the core's expectations expire after
    /// [`CORE_TTL_MS`] from then).
    expected_since: u64,
}

/// A request for the style worker (`win::worker::StyleCmd`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StyleOp {
    Alpha(Option<u8>),
    ResetAlpha,
    Titlebar(bool),
    RestoreTitlebar,
    Forget,
    /// `StyleCmd::RestoreToNormal`: a minimized window restores to its normal state (waits while
    /// the window does not respond).
    RestoreToNormal,
}

/// Mirror of the daemon's effect executor (`win::platform::WinPlatform`), its mover thread
/// (`win::mover`, running [`MoverState`]) and its style worker (`win::worker`, running
/// [`StyleQueue`]).
#[derive(Debug, Default)]
struct Executor {
    hiding: HidingBehaviour,
    /// Windows the executor hid, with the hiding behaviour used.
    hidden: BTreeMap<WindowId, HidingBehaviour>,
    /// Positions of minimized windows, applied when they are shown (frame, moved to another
    /// monitor).
    deferred: BTreeMap<WindowId, (Rect, bool)>,
    /// The frame each window was last asked to take (`WinPlatform::targets`: focus follows
    /// mouse aims there).
    targets: BTreeMap<WindowId, Rect>,
    /// Windows whose invisible borders the executor measured (`WinPlatform::offsets`); a window
    /// moved before that gets a fix-up.
    measured: BTreeSet<WindowId>,
    /// The mover thread's animations and fix-ups (times in simulated milliseconds).
    mover: MoverState<WindowId>,
    /// Requests sent to the style worker and not yet taken by it.
    style_inbox: VecDeque<(WindowId, StyleOp)>,
    /// The style worker's commands that wait for windows that do not respond.
    style: StyleQueue<WindowId, StyleOp>,
    /// Windows whose title bar the style worker removed.
    captionless: BTreeSet<WindowId>,
    /// Hidden windows that must be restored when shown.
    deferred_restore: BTreeSet<WindowId>,
    /// Hidden windows whose maximization must end when shown.
    deferred_unmaximize: BTreeSet<WindowId>,
    /// `WinPlatform::earlier_targets`.
    earlier_targets: BTreeMap<WindowId, EarlierTargets>,
    /// Windows the style worker made layered.
    layered: BTreeSet<WindowId>,
    /// Windows hidden with `SW_HIDE` the executor asked to show again.
    unhiding: BTreeSet<WindowId>,
    /// Minimized windows the executor asked to restore.
    restoring: BTreeSet<WindowId>,
    /// `WinPlatform::minimizing`: windows the executor asked to minimize for the user.
    minimizing: BTreeSet<WindowId>,
    /// `WinPlatform::unmaximize_restored`.
    unmaximize_restored: BTreeSet<WindowId>,
    /// `WinPlatform::unechoed`.
    unechoed: Option<WindowId>,
}

/// The simulated operating system plus the daemon's effect executor.
#[derive(Debug)]
struct Sim {
    /// The core's latest position request of each window (`Effect::Position`; the geometry
    /// oracle checks that settled windows are there).
    requested: BTreeMap<WindowId, Rect>,
    now: u64,
    /// Current step of the property test (for `OsWindow::touched`).
    step: usize,
    windows: BTreeMap<WindowId, OsWindow>,
    /// Topmost first.
    z: Vec<WindowId>,
    foreground: Option<WindowId>,
    monitors: Vec<MonitorInfo>,
    cursor: Point,
    /// The manager's message channel.
    inbox: VecDeque<Note>,
    /// When the request that is running now was posted (see `Note::expected_since`).
    running: Option<u64>,
    /// The message the manager is handling and its window (it is not known to the manager until
    /// the handling completed: an internal error loses it).
    handling: Option<(u64, Option<WindowId>)>,
    next_seq: u64,
    /// The executor of the running instance (it dies with the process).
    exec: Executor,
    /// The next `window_info` call panics (a simulated internal error).
    explode: bool,
    /// Requests come from a recovery path (see [`Why::Recovery`]).
    recovering: bool,
    /// Oracle violations found while requests ran (reported after the step).
    violations: Vec<String>,
    /// The windows the core of the running instance manages, as of the latest manager call (the
    /// mover thread runs in between).
    managed: BTreeSet<WindowId>,
    /// Windows Tessera asked to move (`Why::Layout`) since the last check (see
    /// `World::check_moves`).
    moved: Vec<WindowId>,
    /// Process of the previous window of each handle (a handle is never reused by its process).
    previous_process: BTreeMap<WindowId, (u32, u64)>,
    next_process: u64,
    /// Boot counter (process start times differ after a reboot).
    boot: u64,
    trace: Vec<String>,
}

fn monitor(i: usize, width: i32) -> MonitorInfo {
    let x = i32::try_from(i).unwrap_or(0) * 1920;
    MonitorInfo {
        id: format!("MON{i}"),
        name: format!("Monitor {i}"),
        serial: String::new(),
        rect: Rect::new(x, 0, width, 1080),
        work_area: Rect::new(x, 0, width, 1040),
        dpi: 96,
        primary: i == 0,
    }
}

fn monitor_set(variant: u8) -> Vec<MonitorInfo> {
    match variant % 3 {
        0 => vec![monitor(0, 1920), monitor(1, 1920)],
        1 => vec![monitor(0, 1920)],
        _ => vec![monitor(0, 1920), monitor(1, 2560)],
    }
}

impl Sim {
    fn new() -> Self {
        let mut sim = Self {
            requested: BTreeMap::new(),
            now: 1_000,
            step: 0,
            windows: BTreeMap::new(),
            z: Vec::new(),
            foreground: None,
            monitors: monitor_set(0),
            cursor: Point::new(500, 500),
            inbox: VecDeque::new(),
            running: None,
            handling: None,
            next_seq: 0,
            exec: Executor::default(),
            explode: false,
            recovering: false,
            violations: Vec::new(),
            managed: BTreeSet::new(),
            moved: Vec::new(),
            previous_process: BTreeMap::new(),
            next_process: 0,
            boot: 1,
            trace: Vec::new(),
        };
        sim.add_shell_windows();
        sim
    }

    fn add_shell_windows(&mut self) {
        for (w, class) in [(TASKBAR, "Shell_TrayWnd"), (DESKTOP, "Progman")] {
            let info = WindowInfo {
                id: w,
                pid: 4,
                title: String::new(),
                class: class.into(),
                exe: "explorer.exe".into(),
                path: "C:\\Windows\\explorer.exe".into(),
                process_started: self.boot * 1_000_000,
                rect: Rect::new(0, 0, 1920, 1080),
                flags: WindowFlags { visible: true, ..WindowFlags::default() },
            };
            self.insert(info, Kind::Tool);
            // At the bottom of the z-order.
            self.z.retain(|x| *x != w);
            self.z.push(w);
        }
        self.foreground = Some(DESKTOP);
    }

    fn insert(&mut self, info: WindowInfo, kind: Kind) {
        let w = info.id;
        let hidden_by = (!info.flags.visible).then_some(Cause::App);
        let window = OsWindow {
            normal: info.rect,
            restore_maximized: false,
            hidden_by,
            minimized_by: None,
            hidden_ambiguous: false,
            minimized_ambiguous: false,
            hide_note: None,
            hide_depends: None,
            min_note: None,
            min_depends: None,
            undid_tessera: None,
            taint_note: None,
            layered: false,
            alpha: 255,
            alpha_waived: false,
            caption_removed: false,
            caption_waived: false,
            topmost_waived: false,
            hung: false,
            minimize_skipped: false,
            user_moved: false,
            unattributable: false,
            queue: VecDeque::new(),
            touched: self.step,
            info,
            kind,
        };
        self.windows.insert(w, window);
        self.z.insert(0, w);
    }

    fn log(&mut self, line: String) {
        if std::env::var_os("TESSERA_TRACE").is_some() {
            eprintln!("{line}");
        }
        self.trace.push(line);
    }

    fn violation(&mut self, text: String) {
        self.log(format!("  !! {text}"));
        self.violations.push(text);
    }

    fn touch(&mut self, w: WindowId) {
        let step = self.step;
        if let Some(o) = self.windows.get_mut(&w) {
            o.touched = step;
        }
    }

    // --------------------------------------------------------------------------------------
    // Notifications
    // --------------------------------------------------------------------------------------

    /// Queues a WinEvent for the manager. Returns its sequence number.
    fn emit(&mut self, kind: RawKind, w: WindowId) -> u64 {
        self.log(format!("  event {kind:?} {w}"));
        self.push(Some(w), Msg::Raw(RawEvent { kind, window: w }))
    }

    /// Queues a message for the manager.
    fn push(&mut self, window: Option<WindowId>, msg: Msg) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        let expected_since = self.running.unwrap_or(self.now);
        self.inbox.push_back(Note { seq, window, msg, expected_since });
        seq
    }

    fn pending(&self, seq: Option<u64>) -> bool {
        seq.is_some_and(|s| self.handling.is_some_and(|h| h.0 == s) || self.inbox.iter().any(|n| n.seq == s))
    }

    /// Windows with notifications that the manager has not processed yet.
    fn noted(&self) -> BTreeSet<WindowId> {
        self.inbox.iter().filter_map(|n| n.window).chain(self.handling.and_then(|h| h.1)).collect()
    }

    /// Tessera recovered from an internal error: marks the windows with requests or
    /// notifications in flight (see `OsWindow::unattributable`).
    fn mark_unattributable(&mut self) {
        let noted = self.noted();
        for (w, o) in &mut self.windows {
            if noted.contains(w) || o.queue.iter().any(|q| q.req.affects_visibility()) {
                o.unattributable = true;
            }
        }
    }

    /// Ends `OsWindow::unattributable` for windows that are visible and quiet again.
    fn clear_unattributable(&mut self) {
        let noted = self.noted();
        for (w, o) in &mut self.windows {
            if o.unattributable && o.displayed() && o.queue.is_empty() && !noted.contains(w) {
                o.unattributable = false;
            }
        }
    }

    /// The latest unprocessed notification about a window.
    fn latest_note(&self, w: WindowId) -> Option<u64> {
        self.inbox.iter().filter(|n| n.window == Some(w)).map(|n| n.seq).max()
    }

    // --------------------------------------------------------------------------------------
    // Window state changes (shared by requests, users and applications)
    // --------------------------------------------------------------------------------------

    fn monitor_of(&self, r: Rect) -> MonitorInfo {
        let c = r.center();
        self.monitors
            .iter()
            .find(|m| m.rect.contains(c))
            .or_else(|| self.monitors.first())
            .cloned()
            .unwrap_or_else(|| monitor(0, 1920))
    }

    /// Activates a window (foreground, top of the z-order).
    fn activate(&mut self, w: WindowId) {
        if !self.windows.contains_key(&w) {
            return;
        }
        self.z.retain(|x| *x != w);
        self.z.insert(0, w);
        if self.foreground != Some(w) {
            self.foreground = Some(w);
            self.emit(RawKind::Foreground, w);
        }
    }

    /// The foreground window disappeared: Windows activates the next window in z-order.
    fn lose_foreground(&mut self, w: WindowId) {
        if self.foreground != Some(w) {
            return;
        }
        let next = self
            .z
            .iter()
            .copied()
            .find(|x| {
                *x != w
                    && self
                        .windows
                        .get(x)
                        .is_some_and(|o| o.displayed() && !matches!(o.kind, Kind::Helper | Kind::Tool))
            })
            .unwrap_or(DESKTOP);
        self.foreground = None;
        self.activate(next);
    }

    /// A Tessera request makes an invisible window visible. Returns whether the window was
    /// hidden by someone else (excused as ambiguous, or reported as a violation).
    fn reveal(&mut self, w: WindowId, q: Queued) -> bool {
        let Some(o) = self.windows.get_mut(&w) else { return false };
        let foreign = o.hidden_by.is_some_and(|c| c != Cause::Tessera);
        // Undoing what Tessera believes it did, while the application's hide was still on its
        // way, cannot be told apart from undoing Tessera's own hide (accepted limitation).
        let excused = q.stale || q.tainted || o.unattributable;
        if let Some(cause) = o.hidden_by
            && cause != Cause::Tessera
            && !o.hidden_ambiguous
            && !excused
        {
            let text = format!("{:?} made {w} visible, which {cause:?} hid: {}", q.req, o.describe());
            self.violation(text);
        }
        let o = self.windows.get_mut(&w).expect("checked above");
        o.info.flags.visible = true;
        o.hidden_by = None;
        o.hidden_ambiguous = false;
        self.emit(RawKind::Shown, w);
        foreign
    }

    /// A Tessera request restores a minimized window.
    fn unminimize_by_request(&mut self, w: WindowId, q: Queued) {
        let Some(o) = self.windows.get(&w) else { return };
        let excused = (q.why == Why::Recovery && q.stale) || q.tainted || o.unattributable;
        if o.minimized_by == Some(Cause::User) && q.why != Why::User && !o.minimized_ambiguous && !excused {
            let text = format!("{:?} restored {w}, which the user minimized: {}", q.req, o.describe());
            self.violation(text);
        }
        self.unminimize(w);
    }

    /// Restores a minimized window. Returns the notification if Tessera had minimized it.
    fn unminimize(&mut self, w: WindowId) -> Option<u64> {
        let normal = self.windows.get(&w).map(|o| o.normal)?;
        let area = self.monitor_of(normal).work_area;
        let o = self.windows.get_mut(&w)?;
        let by_tessera = o.minimized_by == Some(Cause::Tessera) || o.minimized_ambiguous;
        o.info.flags.minimized = false;
        o.minimized_by = None;
        o.minimized_ambiguous = false;
        o.info.flags.maximized = o.restore_maximized;
        o.info.rect = if o.restore_maximized { area } else { o.normal };
        let note = self.emit(RawKind::MinimizeEnd, w);
        by_tessera.then_some(note)
    }

    fn minimize(&mut self, w: WindowId, cause: Cause) {
        let Some(o) = self.windows.get_mut(&w) else { return };
        if o.info.flags.minimized {
            return;
        }
        o.restore_maximized = o.info.flags.maximized;
        if !o.info.flags.maximized && !o.info.flags.fullscreen {
            o.normal = o.info.rect;
        }
        o.info.flags.minimized = true;
        o.info.flags.maximized = false;
        o.info.rect = ICONIC;
        o.minimized_by = Some(cause);
        o.minimized_ambiguous = false;
        o.min_note = None;
        o.min_depends = None;
        let note = self.emit(RawKind::MinimizeStart, w);
        if cause == Cause::User
            && let Some(o) = self.windows.get_mut(&w)
        {
            o.min_note = Some(note);
        }
        self.lose_foreground(w);
    }

    fn set_maximized(&mut self, w: WindowId, on: bool) {
        let Some(rect) = self.windows.get(&w).map(|o| o.info.rect) else { return };
        let area = self.monitor_of(rect).work_area;
        let Some(o) = self.windows.get_mut(&w) else { return };
        if o.info.flags.maximized == on || o.info.flags.minimized {
            return;
        }
        if on {
            o.normal = o.info.rect;
        }
        o.info.flags.maximized = on;
        o.info.rect = if on { area } else { o.normal };
        self.emit(RawKind::LocationChanged, w);
    }

    fn destroy(&mut self, w: WindowId) {
        let Some(o) = self.windows.remove(&w) else { return };
        self.log(format!("  destroyed {w}: {}", o.describe()));
        self.previous_process.insert(w, (o.info.pid, o.info.process_started));
        self.z.retain(|x| *x != w);
        if o.info.flags.visible {
            self.emit(RawKind::Hidden, w);
        }
        self.emit(RawKind::Destroyed, w);
        if self.foreground == Some(w) {
            self.foreground = None;
            let next = self
                .z
                .iter()
                .copied()
                .find(|x| {
                    self.windows.get(x).is_some_and(|o| o.displayed() && !matches!(o.kind, Kind::Helper | Kind::Tool))
                })
                .unwrap_or(DESKTOP);
            self.activate(next);
        }
    }

    /// The application hides its own window.
    fn app_hide(&mut self, w: WindowId) {
        let depends = self.latest_note(w);
        let undid = self.windows.get(&w).is_some_and(|o| self.pending(o.undid_tessera));
        let Some(o) = self.windows.get_mut(&w) else { return };
        if !o.info.flags.visible {
            return;
        }
        // A request of Tessera that is still queued runs after the application's hide (or the
        // hide notification looks like the echo of Tessera's queued hide).
        let queued = o.queue.iter().any(|q| q.req.affects_visibility());
        // Or the window was hidden by Tessera a moment ago, shown again by its application
        // (or restored by the user), and the notification of that is still on its way: the hide
        // looks like a late echo of Tessera's own.
        let ambiguous = queued || undid;
        if queued {
            for q in &mut o.queue {
                q.tainted = true;
            }
        }
        o.info.flags.visible = false;
        o.hidden_by = Some(Cause::App);
        o.hidden_ambiguous = ambiguous;
        o.hide_depends = depends;
        let note = self.emit(RawKind::Hidden, w);
        if let Some(o) = self.windows.get_mut(&w) {
            o.hide_note = Some(note);
        }
        self.lose_foreground(w);
    }

    // --------------------------------------------------------------------------------------
    // Requests
    // --------------------------------------------------------------------------------------

    fn post(&mut self, w: WindowId, req: Req, why: Why) {
        let why = if self.recovering { Why::Recovery } else { why };
        self.log(format!("  post {req:?} {w} ({why:?})"));
        if matches!(req, Req::Move(_)) && why == Why::Layout {
            self.moved.push(w);
        }
        self.touch(w);
        let stale = why == Why::Recovery
            && self
                .windows
                .get(&w)
                .is_some_and(|o| self.pending(o.hide_note) || o.queue.iter().any(|q| q.req.affects_visibility()));
        let tainted = req.affects_visibility()
            && self.windows.get(&w).is_some_and(|o| {
                self.pending(o.taint_note) || o.queue.iter().any(|q| q.tainted && q.req.affects_visibility())
            });
        if let Some(o) = self.windows.get_mut(&w) {
            o.queue.push_back(Queued { req, why, stale, posted_at: self.now, tainted });
        }
    }

    /// Runs the next queued request of a window.
    fn run_next(&mut self, w: WindowId) -> bool {
        let now = self.now;
        let Some(o) = self.windows.get_mut(&w) else { return false };
        let Some(q) = o.queue.pop_front() else { return false };
        if q.req.affects_visibility() && now.saturating_sub(q.posted_at) > CORE_TTL_MS {
            // The application did not process the request in time (see `unattributable`).
            o.unattributable = true;
        }
        self.log(format!("  run {:?} {w} ({:?})", q.req, q.why));
        self.touch(w);
        let first = self.next_seq;
        self.running = Some(q.posted_at);
        self.run(w, q);
        self.running = None;
        let note = self.latest_note(w).filter(|n| *n >= first);
        if q.tainted
            && let Some(o) = self.windows.get_mut(&w)
        {
            o.hidden_ambiguous |= o.hidden_by.is_some();
            o.minimized_ambiguous |= o.minimized_by.is_some();
            if note.is_some() {
                o.taint_note = note;
            }
        }
        true
    }

    /// Runs every queued request. Returns whether any ran.
    fn run_all(&mut self) -> bool {
        let mut any = self.run_styles();
        loop {
            let busy: Vec<WindowId> =
                self.windows.iter().filter(|(_, o)| !o.queue.is_empty()).map(|(w, _)| *w).collect();
            if busy.is_empty() {
                return any;
            }
            for w in busy {
                any |= self.run_next(w);
            }
        }
    }

    /// Input of the user is processed by the window's thread after the requests already queued
    /// (posted messages come before input).
    fn user_input(&mut self, w: WindowId) {
        while self.run_next(w) {}
    }

    fn run(&mut self, w: WindowId, q: Queued) {
        let Some(o) = self.windows.get(&w) else { return };
        let f = o.info.flags;
        match q.req {
            Req::Hide => {
                if f.visible {
                    let o = self.windows.get_mut(&w).expect("exists");
                    o.info.flags.visible = false;
                    o.hidden_by = Some(Cause::Tessera);
                    o.hidden_ambiguous = false;
                    o.hide_note = None;
                    o.hide_depends = None;
                    self.emit(RawKind::Hidden, w);
                    self.lose_foreground(w);
                }
            }
            Req::ShowNa => {
                if !f.visible {
                    self.reveal(w, q);
                }
            }
            Req::ShowNoActivate => {
                if !f.visible {
                    self.reveal(w, q);
                }
                if f.minimized {
                    self.unminimize_by_request(w, q);
                } else if f.maximized {
                    self.set_maximized(w, false);
                }
            }
            Req::ShowMinNoActive | Req::Minimize => {
                let foreign = !f.visible && self.reveal(w, q);
                let cause = if q.req == Req::Minimize { Cause::User } else { Cause::Tessera };
                if cause == Cause::User
                    && let Some(o) = self.windows.get_mut(&w)
                    && o.info.flags.minimized
                {
                    // Minimized already (by Tessera's hiding that ran first): it is minimized
                    // because the user asked for it now.
                    o.minimized_by = Some(Cause::User);
                    o.minimized_ambiguous = false;
                }
                self.minimize(w, cause);
                if foreign && let Some(o) = self.windows.get_mut(&w) {
                    // The application hid the window while the request was on its way (see
                    // `reveal`): the minimized window that results is just as ambiguous.
                    o.minimized_ambiguous = true;
                }
            }
            Req::Maximize => {
                if !f.visible {
                    self.reveal(w, q);
                }
                if f.minimized {
                    self.unminimize_by_request(w, q);
                }
                if !f.fullscreen {
                    self.set_maximized(w, true);
                }
                self.activate(w);
            }
            Req::Move(r) => {
                if !f.minimized {
                    let o = self.windows.get_mut(&w).expect("exists");
                    o.info.rect = r;
                    if !f.maximized && !f.fullscreen {
                        o.normal = r;
                    }
                    self.emit(RawKind::LocationChanged, w);
                }
            }
            Req::Activate => {
                if o.displayed() {
                    self.activate(w);
                }
            }
            Req::Close => match o.kind {
                Kind::Tray => self.app_hide(w),
                _ => self.destroy(w),
            },
        }
    }

    /// `win::platform::undo_hide`, used by the panic hook.
    fn undo_hide(&mut self, w: WindowId, how: HidingBehaviour) {
        let visible = self.windows.get(&w).is_some_and(|o| o.info.flags.visible);
        match how {
            HidingBehaviour::Hide => self.post(w, Req::ShowNa, Why::Layout),
            HidingBehaviour::Minimize if visible => self.post(w, Req::ShowNoActivate, Why::Layout),
            HidingBehaviour::Minimize => {}
        }
    }

    // --------------------------------------------------------------------------------------
    // The effect executor (mirrors `win::platform::WinPlatform::apply` and `win::worker`)
    // --------------------------------------------------------------------------------------

    /// Tessera decides about a window whose latest user or application action it has not yet
    /// heard of (see the module documentation for the situations accepted as ambiguous).
    ///
    /// Returns whether the hide request about to be posted is part of such a race (whatever
    /// happened to the window since): its application hid it a moment ago (the hide
    /// notification can be taken for the echo of Tessera's hide), its application or the user
    /// undid Tessera's hiding a moment ago (the show or restore notification can be taken for
    /// the echo of Tessera's own), or, with minimize-hiding, the user minimized it (Tessera's
    /// minimize and the user's look identical).
    fn stale_decision(&mut self, w: WindowId, hide: bool) -> bool {
        let mode = self.exec.hiding;
        let Some(o) = self.windows.get(&w) else { return false };
        let (hide_note, min_note, undid) = (o.hide_note, o.min_note, o.undid_tessera);
        let app_hid =
            hide && mode == HidingBehaviour::Hide && o.hidden_by == Some(Cause::App) && self.pending(hide_note);
        // With hide-hiding the core tells the user's minimize from Tessera's hide, also once
        // minimize-hiding is switched on later (it remembers that it used `SW_HIDE`).
        let user_min =
            mode == HidingBehaviour::Minimize && o.minimized_by == Some(Cause::User) && self.pending(min_note);
        let o = self.windows.get_mut(&w).expect("exists");
        if app_hid {
            o.hidden_ambiguous = true;
        }
        if user_min {
            o.minimized_ambiguous = true;
        }
        hide && (self.pending(hide_note)
            || self.pending(undid)
            || (mode == HidingBehaviour::Minimize && self.pending(min_note)))
    }

    fn exec_apply(&mut self, effect: &Effect) {
        self.log(format!("  effect {effect:?}"));
        match *effect {
            Effect::Position { window, rect, cross_monitor, .. } => {
                let Some(o) = self.windows.get_mut(&window) else { return };
                o.user_moved = false;
                let f = o.info.flags;
                self.requested.insert(window, rect);
                if let Some(old) = self.exec.targets.insert(window, rect)
                    && old != rect
                {
                    let now = self.now;
                    self.exec.earlier_targets.entry(window).or_default().replaced(old, now);
                }
                // Minimized, or being minimized by the executor, and not being restored by it.
                let minimized = if self.exec.hidden.get(&window) == Some(&HidingBehaviour::Minimize) {
                    true
                } else if f.minimized {
                    !self.exec.restoring.contains(&window)
                } else {
                    self.exec.restoring.remove(&window);
                    false
                };
                if minimized {
                    let cross = cross_monitor || self.exec.deferred.get(&window).is_some_and(|(_, c)| *c);
                    self.exec.deferred.insert(window, (rect, cross));
                    return;
                }
                self.exec.deferred.remove(&window);
                // `WinPlatform::measure_offsets`: hidden and maximized windows cannot be measured.
                if f.visible && !f.maximized {
                    self.exec.measured.insert(window);
                }
                let known = self.exec.measured.contains(&window);
                // Animations are off in the simulated configuration (the default).
                let plan = plan_position(window, rect, rect, known, cross_monitor, None);
                self.mover_cmd(plan.mover);
                for _ in 0..plan.moves {
                    self.post(window, Req::Move(rect), Why::Layout);
                }
            }
            Effect::Show(w) => {
                let _ = self.stale_decision(w, false);
                self.exec_show(w);
            }
            Effect::Hide(w) => {
                let race = self.stale_decision(w, true);
                self.exec.hidden.insert(w, self.exec.hiding);
                let iconic = self.windows.get(&w).is_some_and(|o| o.info.flags.minimized);
                self.exec.unechoed =
                    (self.exec.hiding == HidingBehaviour::Minimize && iconic && !self.exec.restoring.contains(&w))
                        .then_some(w);
                self.exec.restoring.remove(&w);
                let shown = self.exec_shown(w);
                self.mover_cmd(MoveCmd::Cancel(w));
                match self.exec.hiding {
                    HidingBehaviour::Hide => {
                        self.exec.unhiding.remove(&w);
                        self.post(w, Req::Hide, Why::Layout);
                    }
                    HidingBehaviour::Minimize if !shown => {
                        // Skipped (minimizing would show the window its application hid), but the
                        // core takes a later minimize for the (late) echo of this one.
                        if let Some(o) = self.windows.get_mut(&w) {
                            o.minimize_skipped = true;
                        }
                    }
                    HidingBehaviour::Minimize => self.post(w, Req::ShowMinNoActive, Why::Layout),
                }
                if race && let Some(q) = self.windows.get_mut(&w).and_then(|o| o.queue.back_mut()) {
                    q.tainted = true;
                }
            }
            Effect::Focus { window, move_cursor } => {
                let Some(o) = self.windows.get(&window) else { return };
                // The frame the window was last asked to take, else where it is.
                let target = self.exec.targets.get(&window).copied().unwrap_or(o.info.rect);
                if move_cursor && !target.contains(self.cursor) {
                    self.cursor = target.center();
                }
                self.post(window, Req::Activate, Why::Layout);
            }
            Effect::FocusDesktop { monitor_rect, move_cursor } => {
                if move_cursor && !monitor_rect.contains(self.cursor) {
                    self.cursor = monitor_rect.center();
                }
                self.post(DESKTOP, Req::Activate, Why::Layout);
            }
            Effect::Minimize(w) | Effect::Maximize(w) => {
                let _ = self.stale_decision(w, false);
                // The user minimized the window a moment ago (the notification is on its way): it
                // is taken for the echo of this minimize (accepted limitation 2).
                let race = matches!(effect, Effect::Minimize(_))
                    && self.windows.get(&w).is_some_and(|o| self.pending(o.min_note));
                if self.windows.get(&w).is_some_and(|o| o.info.flags.visible) {
                    let req = if matches!(effect, Effect::Minimize(_)) { Req::Minimize } else { Req::Maximize };
                    if req == Req::Minimize {
                        self.exec.minimizing.insert(w);
                    } else {
                        self.exec.minimizing.remove(&w);
                    }
                    self.post(w, req, Why::User);
                    if race && let Some(q) = self.windows.get_mut(&w).and_then(|o| o.queue.back_mut()) {
                        q.tainted = true;
                    }
                }
            }
            Effect::Restore(w) => {
                let _ = self.stale_decision(w, false);
                let visible = self.windows.get(&w).is_some_and(|o| o.info.flags.visible);
                if self.exec.hidden.contains_key(&w) || !visible {
                    self.exec.deferred_restore.insert(w);
                } else {
                    self.post(w, Req::ShowNoActivate, Why::User);
                    self.exec.restoring.insert(w);
                    self.exec.minimizing.remove(&w);
                    if self.exec.deferred_unmaximize.remove(&w) {
                        self.exec_unmaximize_now(w, true);
                    }
                }
            }
            Effect::Unmaximize(w) => self.exec_unmaximize(w),
            Effect::Close(w) => self.post(w, Req::Close, Why::User),
            Effect::SetAlpha { window, alpha } => self.submit_style(window, StyleOp::Alpha(alpha)),
            Effect::SetTitlebar { window, visible } => self.submit_style(window, StyleOp::Titlebar(visible)),
            Effect::SetTopmost { window, topmost } => {
                // `SetWindowPos` with `SWP_ASYNCWINDOWPOS`, applied at once (for an application
                // that does not respond the request waits in its queue; not modelled).
                if let Some(o) = self.windows.get_mut(&window) {
                    o.info.flags.topmost = topmost;
                }
            }
            Effect::SetBorder { .. } | Effect::Stackbars(_) => {}
            Effect::Recheck { .. } | Effect::Exec(_) | Effect::StateChanged(_) => {
                self.violation(format!("{effect:?} was passed to the platform"));
            }
        }
    }

    /// `WinPlatform::release_placement`.
    fn release_placement(&mut self, window: WindowId) {
        self.requested.remove(&window);
        self.exec.hidden.remove(&window);
        self.exec.deferred.remove(&window);
        self.exec.deferred_restore.remove(&window);
        self.exec.deferred_unmaximize.remove(&window);
        self.exec.unhiding.remove(&window);
        self.exec.restoring.remove(&window);
        if let Some(old) = self.exec.targets.remove(&window) {
            let now = self.now;
            self.exec.earlier_targets.entry(window).or_default().replaced(old, now);
        }
        self.mover_cmd(MoveCmd::Cancel(window));
    }

    /// `WinPlatform::shown`.
    fn exec_shown(&self, w: WindowId) -> bool {
        let f = self.windows.get(&w).map(|o| o.info.flags).unwrap_or_default();
        f.visible || (self.exec.unhiding.contains(&w) && !f.minimized)
    }

    fn exec_show(&mut self, w: WindowId) {
        if let Some(o) = self.windows.get_mut(&w) {
            o.minimize_skipped = false;
        }
        let shown = self.exec_shown(w);
        let hidden_by = self.exec.hidden.remove(&w);
        let unmaximize = self.exec.deferred_unmaximize.remove(&w);
        let f = self.windows.get(&w).map(|o| o.info.flags).unwrap_or_default();
        let unhide = hidden_by == Some(HidingBehaviour::Hide) || (hidden_by.is_none() && !f.visible);
        let posted = if self.exec.deferred_restore.remove(&w) {
            self.post(w, Req::ShowNoActivate, Why::User);
            self.exec.restoring.insert(w);
            self.exec.minimizing.remove(&w);
            if unmaximize {
                self.exec_unmaximize_now(w, true);
            }
            true
        } else {
            let req = match hidden_by {
                Some(HidingBehaviour::Hide) => Some(Req::ShowNa),
                Some(HidingBehaviour::Minimize) => shown.then_some(Req::ShowNoActivate),
                None => Some(Req::ShowNa),
            };
            if let Some(req) = req {
                self.post(w, req, Why::Layout);
                if req == Req::ShowNoActivate {
                    self.exec.restoring.insert(w);
                    self.exec.minimizing.remove(&w);
                }
            }
            if unmaximize {
                if req.is_some() {
                    self.exec_unmaximize_now(w, hidden_by == Some(HidingBehaviour::Minimize));
                } else {
                    self.exec.deferred_unmaximize.insert(w);
                }
            }
            req.is_some()
        };
        if posted && unhide {
            self.exec.unhiding.insert(w);
        }
        self.exec.unechoed = (!posted && hidden_by == Some(HidingBehaviour::Minimize)).then_some(w);
        if let Some((rect, cross_monitor)) = self.exec.deferred.remove(&w) {
            // Queued behind the show request.
            let known = self.exec.measured.contains(&w);
            let plan = plan_position(w, rect, rect, known, cross_monitor, None);
            self.mover_cmd(plan.mover);
            for _ in 0..plan.moves {
                self.post(w, Req::Move(rect), Why::Layout);
            }
        }
    }

    fn exec_unmaximize(&mut self, w: WindowId) {
        let f = self.windows.get(&w).map(|o| o.info.flags).unwrap_or_default();
        if self.exec.hidden.get(&w) == Some(&HidingBehaviour::Minimize) && f.minimized {
            // Minimized by Tessera: the placement changes now, on the style worker; still marked
            // (`unmaximize_now` at the show if the change has not run by then).
            self.submit_style(w, StyleOp::RestoreToNormal);
            self.exec.deferred_unmaximize.insert(w);
        } else if self.exec.hidden.contains_key(&w) || !f.visible {
            self.exec.deferred_unmaximize.insert(w);
        } else {
            self.exec_unmaximize_now(w, false);
        }
    }

    /// `WinPlatform::unmaximize_now`.
    fn exec_unmaximize_now(&mut self, w: WindowId, restoring: bool) {
        let f = self.windows.get(&w).map(|o| o.info.flags).unwrap_or_default();
        let restores_maximized = self.windows.get(&w).is_some_and(|o| o.restore_maximized);
        if f.minimized && !restoring {
            self.submit_style(w, StyleOp::RestoreToNormal);
        } else if !restoring && self.exec.minimizing.contains(&w) {
            // A minimize for the user may still be queued (see `WinPlatform::unmaximize_now`).
            self.submit_style(w, StyleOp::RestoreToNormal);
            self.exec.unmaximize_restored.insert(w);
        } else if (f.minimized && restores_maximized) || f.maximized {
            self.post(w, Req::ShowNoActivate, Why::Layout);
            if let Some(rect) = self.exec.targets.get(&w).copied() {
                let known = self.exec.measured.contains(&w);
                let plan = plan_position(w, rect, rect, known, false, None);
                self.mover_cmd(plan.mover);
                for _ in 0..plan.moves {
                    self.post(w, Req::Move(rect), Why::Layout);
                }
            }
        }
    }

    fn mover_cmd(&mut self, cmd: MoveCmd) {
        self.exec.mover.handle(cmd, Duration::from_millis(self.now));
    }

    /// The mover thread does what is due (`win::mover::run`).
    fn poll_mover(&mut self) {
        for action in self.exec.mover.due(Duration::from_millis(self.now)) {
            match action {
                MoveAction::SetPos(w, r) => self.post(w, Req::Move(r), Why::Layout),
                MoveAction::Fixup(w, frame) => {
                    // `win::mover::fixup`: measured now, corrected only if the window shows
                    // another frame (minimized windows are left alone).
                    if self.windows.get(&w).is_some_and(|o| !o.info.flags.minimized && o.info.rect != frame) {
                        self.log(format!("  fix-up {w} to {frame:?}"));
                        self.post(w, Req::Move(frame), Why::Layout);
                    }
                }
            }
        }
        // The mover thread runs between manager calls: what the core managed after the latest.
        for w in std::mem::take(&mut self.moved) {
            if !self.managed.contains(&w) {
                self.violation(format!("the mover moved {w}, which Tessera does not manage"));
            }
        }
    }

    /// When the mover has something to do next (simulated milliseconds).
    fn mover_due(&self) -> Option<u64> {
        let wait = self.exec.mover.next_wakeup(Duration::from_millis(self.now))?;
        Some(self.now + u64::try_from(wait.as_millis()).unwrap_or(u64::MAX))
    }

    fn submit_style(&mut self, w: WindowId, op: StyleOp) {
        self.touch(w);
        self.exec.style_inbox.push_back((w, op));
    }

    /// The style worker takes its requests and retries the ones that wait (`win::worker::run`).
    /// Returns whether anything was carried out.
    fn run_styles(&mut self) -> bool {
        let mut queue = std::mem::take(&mut self.exec.style);
        let mut any = false;
        while let Some((w, op)) = self.exec.style_inbox.pop_front() {
            any = true;
            if op == StyleOp::Forget {
                queue.forget(w);
                self.style_execute(w, op);
            } else {
                queue.submit(w, op, |op| self.style_execute(w, *op));
            }
        }
        queue.retry(
            |w, op| {
                let done = self.style_execute(w, *op);
                any |= done;
                done
            },
            || true,
        );
        self.exec.style = queue;
        any
    }

    /// One command of the style worker. Returns `false` if the window would have to be changed
    /// but does not respond (`win::worker`: `set_alpha`, `reset_alpha`, `set_caption`).
    fn style_execute(&mut self, w: WindowId, op: StyleOp) -> bool {
        self.touch(w);
        if op == StyleOp::RestoreToNormal {
            // `win::worker::restore_to_normal`: only a minimized window that restores to the
            // maximized state is changed (the state is read again right before the change, so a
            // window restored meanwhile is left as it is).
            let Some(o) = self.windows.get_mut(&w) else { return true };
            if !o.info.flags.minimized || !o.restore_maximized {
                return true;
            }
            if o.hung {
                return false;
            }
            o.restore_maximized = false;
            return true;
        }
        let exec = &mut self.exec;
        let mut confirm = false;
        match (self.windows.get_mut(&w), op) {
            (_, StyleOp::Forget) => {
                exec.layered.remove(&w);
                exec.captionless.remove(&w);
            }
            (None, StyleOp::Alpha(_)) => {
                exec.layered.remove(&w);
            }
            (None, StyleOp::Titlebar(true) | StyleOp::RestoreTitlebar) => confirm = true,
            (None, _) | (Some(_), StyleOp::RestoreToNormal) => {}
            (Some(o), StyleOp::Alpha(Some(a))) => {
                if !exec.layered.contains(&w) {
                    if o.layered {
                        // The application uses layering itself (as far as the worker knows).
                        return true;
                    }
                    if o.hung {
                        return false;
                    }
                    o.layered = true;
                    exec.layered.insert(w);
                }
                o.alpha = a;
            }
            (Some(o), StyleOp::Alpha(None)) => {
                if exec.layered.contains(&w) {
                    // No longer layered once the window answers; until then it looks opaque with
                    // an alpha below 255 (so that a later start still knows it as Tessera's).
                    if o.hung {
                        o.alpha = OPAQUE_WAITING;
                        return false;
                    }
                    o.alpha = 255;
                    o.alpha_waived = false;
                    o.layered = false;
                    exec.layered.remove(&w);
                }
            }
            (Some(o), StyleOp::ResetAlpha) => {
                // Only a translucent window counts as Tessera's (adopted, so that a retry
                // finishes the job); it ends opaque and no longer layered.
                if exec.layered.contains(&w) || (o.layered && o.alpha < 255) {
                    exec.layered.insert(w);
                    if o.hung {
                        o.alpha = OPAQUE_WAITING;
                        return false;
                    }
                    o.alpha = 255;
                    o.alpha_waived = false;
                    o.layered = false;
                    exec.layered.remove(&w);
                }
            }
            (Some(o), StyleOp::Titlebar(false)) => {
                if o.info.flags.caption {
                    if o.hung {
                        return false;
                    }
                    o.info.flags.caption = false;
                    o.caption_removed = true;
                    exec.captionless.insert(w);
                }
            }
            (Some(o), StyleOp::Titlebar(true) | StyleOp::RestoreTitlebar) => {
                let ours = op == StyleOp::RestoreTitlebar || exec.captionless.contains(&w);
                if ours && !o.info.flags.caption {
                    if o.hung {
                        return false;
                    }
                    o.info.flags.caption = true;
                    o.caption_removed = false;
                    o.caption_waived = false;
                }
                exec.captionless.remove(&w);
                confirm = true;
            }
        }
        if confirm {
            self.log(format!("  title bar of {w} restored"));
            self.push(None, Msg::TitlebarRestored(w));
        }
        true
    }

    /// The daemon process ended: its threads (mover, style worker) are gone with what they had
    /// not done yet.
    fn process_ended(&mut self) {
        self.exec.mover = MoverState::default();
        self.exec.style_inbox.clear();
        self.exec.style = StyleQueue::default();
    }
}

impl Platform for Sim {
    fn now_ms(&self) -> u64 {
        self.now
    }

    fn window_info(&mut self, window: WindowId) -> Option<WindowInfo> {
        if std::mem::take(&mut self.explode) {
            self.log("  internal error (simulated)".into());
            std::panic::panic_any(SimulatedError);
        }
        self.windows.get(&window).map(|o| o.info.clone())
    }

    fn is_window(&mut self, window: WindowId) -> bool {
        self.windows.contains_key(&window)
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
        false
    }

    fn configure(&mut self, settings: &WmSettings) {
        self.exec.hiding = settings.general.window_hiding;
    }

    fn apply(&mut self, effect: &Effect) {
        self.exec_apply(effect);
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
        Err(io::Error::new(io::ErrorKind::Unsupported, "no companions in the simulation"))
    }

    fn quit(&mut self) {}

    fn forget_window(&mut self, window: WindowId) {
        self.release_window(window);
        self.exec.earlier_targets.remove(&window);
        self.exec.measured.remove(&window);
        self.submit_style(window, StyleOp::Forget);
    }

    fn unechoed(&mut self, window: WindowId) -> bool {
        let unechoed = self.exec.unechoed == Some(window);
        if unechoed {
            self.exec.unechoed = None;
        }
        unechoed
    }

    fn release_window(&mut self, window: WindowId) {
        self.release_placement(window);
        // `WinPlatform::release_window`: no longer managed, no `window_restored` any more.
        self.exec.minimizing.remove(&window);
        self.exec.unmaximize_restored.remove(&window);
    }

    fn release_hidden(&mut self, window: WindowId) {
        let visible = self.windows.get(&window).is_some_and(|o| o.info.flags.visible);
        if self.exec.deferred_unmaximize.remove(&window) && visible {
            self.exec_unmaximize_now(window, false);
        }
        self.release_placement(window);
    }

    fn window_restored(&mut self, window: WindowId) {
        let Some(f) = self.windows.get(&window).map(|o| o.info.flags) else { return };
        self.exec.minimizing.remove(&window);
        if self.exec.unmaximize_restored.remove(&window) && !f.minimized && f.maximized {
            self.exec_unmaximize_now(window, false);
            return;
        }
        if f.minimized || f.maximized {
            return;
        }
        self.exec.restoring.remove(&window);
        let wanted = self.exec.deferred.remove(&window).or_else(|| self.exec.targets.get(&window).map(|r| (*r, false)));
        if let Some((rect, cross_monitor)) = wanted {
            if f.visible && !f.maximized {
                self.exec.measured.insert(window);
            }
            let known = self.exec.measured.contains(&window);
            let plan = plan_position(window, rect, rect, known, cross_monitor, None);
            self.mover_cmd(plan.mover);
            for _ in 0..plan.moves {
                self.post(window, Req::Move(rect), Why::Layout);
            }
        }
    }

    fn moved_by_user(&mut self, window: WindowId) {
        self.exec.targets.remove(&window);
        self.exec.earlier_targets.remove(&window);
        self.mover_cmd(MoveCmd::Cancel(window));
    }

    fn moved_elsewhere(&mut self, window: WindowId) {
        let Some(target) = self.exec.targets.get(&window).copied() else { return };
        let Some(o) = self.windows.get(&window) else { return };
        if o.info.flags.minimized || o.info.flags.maximized {
            return;
        }
        if o.info.rect == target {
            self.exec.earlier_targets.remove(&window);
        } else if !self.exec.earlier_targets.get(&window).is_some_and(|e| e.reports_own(o.info.rect, self.now)) {
            self.exec.targets.remove(&window);
            self.exec.earlier_targets.remove(&window);
        }
    }

    fn flush_styles(&mut self, _timeout: Duration) -> Option<Vec<WindowId>> {
        self.run_styles();
        Some(self.exec.style.waiting().collect())
    }

    fn confirms_titlebars(&self) -> bool {
        true
    }

    fn adopt_hidden(&mut self, window: WindowId, how: HidingBehaviour) {
        self.exec.hidden.insert(window, how);
    }

    fn reset_alpha(&mut self, window: WindowId) {
        self.submit_style(window, StyleOp::ResetAlpha);
    }

    fn restore_titlebar(&mut self, window: WindowId) {
        self.submit_style(window, StyleOp::RestoreTitlebar);
    }
}

// ------------------------------------------------------------------------------------------------
// The test driver
// ------------------------------------------------------------------------------------------------

/// Hiding mode, base configuration and variants used by `Reload`. The scratchpad options
/// (`always_on_top`, `hide_on_focus_loss`) are on in the start configuration (0) and in variant 4
/// and off (the default) in variants 1 to 3, so both cases and the switch between them are simulated.
fn config_text(hiding: HidingBehaviour, variant: u8) -> String {
    let hiding = match hiding {
        HidingBehaviour::Hide => "hide",
        HidingBehaviour::Minimize => "minimize",
    };
    let workspaces = if variant == 3 { "[\"1\", \"2\"]" } else { "[\"1\", \"2\", \"3\"]" };
    let transparency = variant != 1;
    let scratchpad = matches!(variant, 0 | 4);
    let mut text = format!(
        "[daemon]\nwatch_config = false\nnotify_errors = false\n\
         [general]\nwindow_hiding = \"{hiding}\"\ndefault_workspaces = {workspaces}\n\
         [layout]\ncontainer_padding = 0\nworkspace_padding = 0\n\
         [transparency]\nenabled = {transparency}\nalpha = 200\n\
         [scratchpad]\nalways_on_top = {scratchpad}\nhide_on_focus_loss = {scratchpad}\n\
         [hotkeys]\nenabled = true\n\
         [hotkeys.bindings]\n\"alt+1\" = \"focus-workspace 0\"\n\"alt+2\" = \"focus-workspace 1\"\n\
         \"alt+3\" = \"focus-workspace 2\"\n\"alt+shift+2\" = \"move-to-workspace 1\"\n\"alt+m\" = \"minimize\"\n\
         \"alt+q\" = \"close\"\n\
         [[rules]]\nexe = \"ws2.exe\"\nworkspace = \"2\"\n\
         [[rules]]\nexe = \"follow.exe\"\nworkspace = \"3\"\nfollow = true\n\
         [[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n\
         [[rules]]\nexe = \"float.exe\"\naction = \"float\"\nalways_on_top = true\n\
         [[rules]]\nexe = \"player.exe\"\naction = \"manage\"\n\
         [[rules]]\nexe = \"app2.exe\"\ntitlebar = false\n\
         [[rules]]\nexe = \"app0.exe\"\nstack = \"chat\"\n\
         [[rules]]\nexe = \"app1.exe\"\nstack = \"chat\"\n"
    );
    if variant == 2 {
        text.push_str("[[rules]]\nexe = \"app1.exe\"\naction = \"ignore\"\n");
    }
    if variant == 5 {
        text.push_str("[layout]\nbroken = \n");
    }
    text
}

const COMMANDS: &[&str] = &[
    "focus-workspace 0",
    "focus-workspace 1",
    "focus-workspace 2",
    "move-to-workspace 1",
    "send-to-workspace 2",
    "move-to-workspace 0",
    "cycle-workspace next",
    "focus-last-workspace",
    "focus-monitor 0",
    "focus-monitor 1",
    "move-to-monitor 1",
    "send-to-monitor 0",
    "move-workspace-to-monitor 1",
    "swap-workspaces-with-monitor 0",
    "focus left",
    "focus right",
    "cycle-focus next",
    "move left",
    "stack right",
    "unstack",
    "cycle-stack next",
    "toggle-monocle",
    "toggle-maximize",
    "toggle-float",
    "toggle-sticky",
    "toggle-tiling",
    "send-to-scratchpad",
    "toggle-scratchpad",
    "toggle-pause",
    "minimize",
    "close",
    "unmanage",
    "manage",
    "focus-app app1.exe",
    "focus-app tray.exe",
    "change-layout scrolling",
    "new-workspace",
    "close-workspace",
    "retile",
    "focus-monitor-at-cursor",
    "quick-save",
    "quick-load",
    "reload-configuration",
    "stop",
];

const HOTKEYS: &[&str] = &["alt+1", "alt+2", "alt+3", "alt+shift+2", "alt+m", "alt+q"];

#[derive(Debug, Clone)]
enum Step {
    /// An application opens a window (`share`: in the process of the window in that slot).
    Spawn { slot: u8, kind: Kind, variant: u8, share: Option<u8> },
    /// The user or the application closes a window.
    Destroy(u8),
    /// The application hides its window (closed to the notification area).
    AppHide(u8),
    /// The application shows (and restores and activates) its window again.
    AppShow(u8),
    /// The application shows its window again with `ShowWindow(SW_SHOW)`: a minimized window
    /// stays minimized (a taskbar button).
    AppReveal(u8),
    /// The application stops or starts responding to messages sent to it.
    Hang(u8),
    /// The style worker takes its requests (and retries the waiting ones).
    Styles,
    /// The application enters or leaves borderless fullscreen.
    Fullscreen(u8),
    /// The application changes its title.
    Title(u8),
    /// The user clicks a window.
    Click(u8),
    /// The user minimizes a window.
    Minimize(u8),
    /// The user restores a minimized window from the taskbar.
    Restore(u8),
    /// The user maximizes or restores a window through its title bar.
    Maximize(u8),
    /// The user drags a window.
    Drag(u8, i16, i16),
    /// The shell cloaks or uncloaks a window (virtual desktops).
    Cloak(u8),
    /// The monitor configuration changes.
    Monitors(u8),
    /// An IPC command.
    Command(u8),
    /// A hotkey.
    Hotkey(u8),
    /// The configuration file changes.
    Reload(u8),
    /// The next `window_info` call of the manager panics.
    Explode,
    /// A window processes its next queued request.
    Run(u8),
    /// Every window processes its queued requests.
    RunAll,
    /// The manager processes queued messages.
    Deliver(u8),
    /// The manager processes every queued message.
    DeliverAll,
    /// A notification overtakes the ones of other windows queued before it.
    Overtake(u8),
    /// Time passes.
    Wait(u16),
    /// The system stalls longer than the expectation TTL of the core.
    TimeJump,
    /// Everything settles.
    Settle,
    /// The daemon process dies. `lost_*`: how many steps of state file writes are lost.
    Crash { panic_hook: bool, lost_recovery: u8, lost_session: u8 },
    /// The daemon stops cleanly and starts again.
    Stop,
    /// The machine reboots (handles are reused by new processes) and the daemon starts again.
    Reboot(u8),
}

/// Contents of the state files at the start of a step.
#[derive(Debug, Clone)]
struct Files {
    step: usize,
    recovery: Option<Vec<u8>>,
    session: Option<Vec<u8>>,
}

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

/// Silences the simulated internal errors (other panics are reported as usual).
fn quiet_simulated_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !info.payload().is::<SimulatedError>() {
                previous(info);
            }
        }));
    });
}

struct World {
    dir: PathBuf,
    hiding: HidingBehaviour,
    m: Option<Manager<Sim>>,
    step: usize,
    /// State files at the start of recent steps (for crashes that lose writes).
    history: VecDeque<Files>,
    keep_history: bool,
}

impl Drop for World {
    fn drop(&mut self) {
        if let Some(m) = &self.m {
            let _ = m.writer.flush(Duration::from_secs(5));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    fn new(hiding: HidingBehaviour, initial: &[(u8, Kind)], steps: &[Step]) -> Self {
        quiet_simulated_panics();
        let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tessera-sim-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temporary directory");
        std::fs::write(dir.join("tessera.toml"), config_text(hiding, 0)).expect("configuration");
        let keep_history = steps
            .iter()
            .any(|s| matches!(s, Step::Crash { lost_recovery, lost_session, .. } if lost_recovery + lost_session > 0));
        let mut sim = Sim::new();
        for (slot, kind) in initial {
            sim.spawn(*slot, *kind, 0, None);
        }
        sim.inbox.clear();
        let mut world = Self { dir, hiding, m: None, step: 0, history: VecDeque::new(), keep_history };
        world.launch(sim);
        world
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

    /// [`load_config`] of the configuration file, cached by its text (parsing dominates the
    /// run time of the test in debug builds otherwise).
    fn load_config(&self) -> (tessera_config::LoadedConfig, Option<String>) {
        static CACHE: Mutex<BTreeMap<String, (tessera_config::LoadedConfig, Option<String>)>> =
            Mutex::new(BTreeMap::new());
        let path = self.dir.join("tessera.toml");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut loaded, error) = cache.entry(text).or_insert_with(|| load_config(Some(&path))).clone();
        loaded.path.clone_from(&path);
        loaded.files = vec![path];
        (loaded, error)
    }

    /// Starts a daemon instance on the desktop.
    fn launch(&mut self, mut sim: Sim) {
        sim.exec = Executor::default();
        sim.requested.clear();
        sim.explode = false;
        sim.log("  -- daemon starts".into());
        let (loaded, error) = self.load_config();
        if let Some(e) = error {
            sim.log(format!("  configuration error, using defaults: {e}"));
        }
        let (tx, _) = tokio::sync::broadcast::channel(16);
        let mut m = Manager::new(sim, loaded, self.options(), tx, None).expect("manager");
        m.platform.recovering = true;
        m.start();
        m.platform.recovering = false;
        self.m = Some(m);
        self.check_moves();
    }

    fn m(&mut self) -> &mut Manager<Sim> {
        self.m.as_mut().expect("a daemon instance is running")
    }

    fn sim(&mut self) -> &mut Sim {
        &mut self.m().platform
    }

    fn fail(&mut self, text: &str) -> ! {
        let trace = &self.sim().trace;
        let tail = trace[trace.len().saturating_sub(400)..].join("\n");
        panic!("{text}\n--- trace (latest last) ---\n{tail}");
    }

    /// Runs manager code like `Manager::run` does: internal errors are recovered from, a stop
    /// request stops the instance (and a new one is started).
    fn guarded(&mut self, f: impl FnOnce(&mut Manager<Sim>)) {
        let m = self.m.as_mut().expect("a daemon instance is running");
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| f(m))) {
            if !payload.is::<SimulatedError>() {
                std::panic::resume_unwind(payload);
            }
            // Requested by a state machine that is gone now (it managed those windows).
            m.platform.moved.clear();
            // The daemon's panic hook shows the windows of the hidden mirror (`win::restore_hidden`).
            let mirror: Vec<(WindowId, HidingBehaviour)> =
                m.options.hidden_mirror.lock().map(|s| s.iter().map(|(w, h)| (*w, *h)).collect()).unwrap_or_default();
            m.platform.recovering = true;
            for (w, how) in mirror {
                m.platform.undo_hide(w, how);
            }
            m.recover_from_panic();
            m.platform.recovering = false;
            m.platform.mark_unattributable();
        }
        self.check_moves();
        if self.m().stopping().is_some() {
            self.stop(true);
        }
    }

    /// Tessera moves only windows it manages: never one the user or its application placed after
    /// Tessera stopped managing it (also when it is restored from the taskbar).
    fn check_moves(&mut self) {
        let Some(m) = self.m.as_mut() else { return };
        for w in std::mem::take(&mut m.platform.moved) {
            if !m.wm().is_managed(w) {
                let d = m.platform.windows.get(&w).map(OsWindow::describe).unwrap_or_default();
                m.platform.violation(format!("Tessera moved {w}, which it does not manage: {d}"));
            }
        }
        m.platform.managed = m.wm().managed_windows().collect();
    }

    fn deliver(&mut self, n: usize) {
        for _ in 0..n {
            let Some(note) = self.sim().inbox.pop_front() else { break };
            let step = self.step;
            let now = self.sim().now;
            let visibility = matches!(
                note.msg,
                Msg::Raw(RawEvent {
                    kind: RawKind::Shown
                        | RawKind::Hidden
                        | RawKind::MinimizeStart
                        | RawKind::MinimizeEnd
                        | RawKind::Cloaked
                        | RawKind::Uncloaked,
                    ..
                })
            );
            if let Some(w) = note.window
                && let Some(o) = self.sim().windows.get_mut(&w)
            {
                o.touched = step;
                if visibility && now.saturating_sub(note.expected_since) > CORE_TTL_MS {
                    // Processed too late (see `OsWindow::unattributable`).
                    o.unattributable = true;
                }
            }
            let text = format!("deliver {:?}", note.msg);
            self.sim().log(text);
            self.sim().handling = Some((note.seq, note.window));
            self.guarded(move |m| {
                m.handle(note.msg);
                m.flush();
            });
            if let Some(m) = self.m.as_mut() {
                m.platform.handling = None;
            }
        }
        self.guarded(Manager::fire_timers);
    }

    /// Runs requests and delivers notifications until nothing happens any more; debounces and
    /// rechecks due within a second fire.
    fn settle(&mut self) {
        for _ in 0..500 {
            let ran = self.sim().run_all();
            let queued = !self.sim().inbox.is_empty();
            self.deliver(usize::MAX);
            // Timers fired by `deliver` may have posted requests.
            let sim = self.sim();
            let posted = !sim.exec.style_inbox.is_empty() || sim.windows.values().any(|o| !o.queue.is_empty());
            if ran || queued || posted {
                continue;
            }
            let now = self.sim().now;
            let next = [self.m().timers.next_deadline(), self.sim().mover_due()].into_iter().flatten().min();
            match next {
                Some(deadline) if deadline <= now + 1_000 => {
                    self.sim().now = deadline.max(now);
                    self.sim().poll_mover();
                    self.guarded(Manager::fire_timers);
                }
                _ => return,
            }
        }
        self.fail("the desktop does not settle");
    }

    /// Every window Tessera hid is managed and known to be hidden (it is shown again when its
    /// workspace becomes visible and when Tessera stops), and no window believed hidden is on
    /// screen.
    fn check_no_lost_windows(&mut self, context: &str) {
        let m = self.m();
        let hidden: BTreeSet<WindowId> = m.wm().hidden_windows().collect();
        let mut problems = Vec::new();
        for (w, o) in &m.platform.windows {
            let by_tessera = (o.hidden_by == Some(Cause::Tessera) && !o.hidden_ambiguous)
                || (o.hidden_by.is_none() && o.minimized_by == Some(Cause::Tessera) && !o.minimized_ambiguous);
            // A window on another virtual desktop is parked by the core and shown when it is back.
            if !by_tessera || o.unattributable || o.info.flags.cloaked {
                continue;
            }
            if !m.wm().is_managed(*w) {
                problems.push(format!("{w} is hidden by Tessera but no longer managed: {}", o.describe()));
            } else if !hidden.contains(w) {
                problems.push(format!("{w} is hidden by Tessera but believed visible: {}", o.describe()));
            }
        }
        for w in &hidden {
            if let Some(o) = m.platform.windows.get(w)
                && o.info.flags.visible
                && !o.info.flags.minimized
                && !o.info.flags.cloaked
                && !o.unattributable
            {
                problems.push(format!("{w} is believed hidden but visible: {}", o.describe()));
            }
        }
        if !problems.is_empty() {
            self.fail(&format!("{context}: lost windows:\n{}", problems.join("\n")));
        }
    }

    /// Every settled window that Tessera arranges is where Tessera last asked it to be (the core
    /// does not learn about moves it did not ask for, so a window elsewhere overlaps its
    /// neighbours until the next rearrangement). Exempt are windows that are not on screen, that
    /// are maximized or fullscreen (not positioned by Tessera), that the user moved since, and
    /// that the core does not arrange (it believes them minimized, it is paused, or tiling is off
    /// on their workspace).
    fn check_geometry(&mut self, context: &str) {
        let m = self.m();
        if m.wm().is_paused() {
            return;
        }
        let mut problems = Vec::new();
        for (w, r) in &m.platform.requested {
            let Some(o) = m.platform.windows.get(w) else { continue };
            let f = o.info.flags;
            let arranged = match m.wm().locate(*w) {
                Some(tessera_core::wm::Location::Tiled { monitor, workspace, .. }) => m
                    .wm()
                    .monitors()
                    .get(monitor)
                    .and_then(|mon| mon.workspaces.get(workspace))
                    .is_some_and(|ws| ws.tiling),
                Some(_) => true,
                None => false,
            };
            if !arranged || !o.displayed() || f.maximized || f.fullscreen || o.user_moved || o.unattributable {
                continue;
            }
            if o.info.rect != *r {
                problems.push(format!("{w} is at {:?}, Tessera last asked for {r:?}: {}", o.info.rect, o.describe()));
            }
        }
        if !problems.is_empty() {
            self.fail(&format!("{context}: misplaced windows:\n{}", problems.join("\n")));
        }
    }

    fn check_violations(&mut self) {
        if !self.sim().violations.is_empty() {
            let v = self.sim().violations.join("\n");
            self.fail(&format!("foreign window shown:\n{v}"));
        }
    }
}

/// After a stop: nothing is hidden, minimized, transparent, layered, without its title bar or always on top
/// because of Tessera. The style changes of a window that does not respond wait; the process ends without
/// them, so the window must be in the recovery list (the next start makes the changes).
fn check_restored(sim: &Sim, recovery: Option<&RecoveryState>, context: &str) {
    let listed = |entries: Option<&Vec<tessera_core::snapshot::SessionWindow>>, o: &OsWindow| {
        o.hung && entries.is_some_and(|e| e.iter().any(|i| i.matches(&o.info)))
    };
    let mut problems = Vec::new();
    for (w, o) in &sim.windows {
        if o.unattributable {
            continue;
        }
        if o.caption_removed
            && !o.info.flags.caption
            && !o.caption_waived
            && !listed(recovery.map(|r| &r.captionless), o)
        {
            problems.push(format!("{w} is still without its title bar: {}", o.describe()));
        }
        // No window of the test is always on top by itself: only Tessera makes one so
        // (`always_on_top` of float.exe, `scratchpad.always_on_top` for the windows sent to the
        // scratchpad), and `SetWindowPos` never waits for the window.
        if o.info.flags.topmost && !o.topmost_waived {
            problems.push(format!("{w} is still always on top: {}", o.describe()));
        }
        // A listed window still layered must keep an alpha below 255: at full opacity the next
        // start could not tell it from a window that uses layering itself (P3v13-N1).
        if o.layered && o.alpha == 255 && !o.alpha_waived && listed(recovery.map(|r| &r.transparent), o) {
            problems.push(format!("{w} is layered at full opacity, unknown to the next start: {}", o.describe()));
        }
        if o.alpha < 255 && !o.alpha_waived && listed(recovery.map(|r| &r.transparent), o) {
            continue;
        }
        if o.hidden_by == Some(Cause::Tessera) && !o.hidden_ambiguous {
            problems.push(format!("{w} is still hidden: {}", o.describe()));
        }
        if o.minimized_by == Some(Cause::Tessera) && !o.minimized_ambiguous && o.hidden_by.is_none() {
            problems.push(format!("{w} is still minimized: {}", o.describe()));
        }
        if o.alpha < 255 && !o.alpha_waived {
            problems.push(format!("{w} is still transparent: {}", o.describe()));
        }
        // Layered only while translucent (no window starts layered here): programs that draw
        // with OpenGL, Vulkan or DirectX flicker in a layered window, also at full opacity. A
        // window that did not respond stays translucent and listed for the next start (above).
        if o.layered && !o.alpha_waived && !listed(recovery.map(|r| &r.transparent), o) {
            problems.push(format!("{w} is still layered: {}", o.describe()));
        }
    }
    if !problems.is_empty() {
        let tail = sim.trace[sim.trace.len().saturating_sub(400)..].join("\n");
        panic!("{context}: windows left changed by Tessera:\n{}\n--- trace ---\n{tail}", problems.join("\n"));
    }
}

impl World {
    /// Stops the running instance like `Manager::run` does and starts a new one (`restart`).
    fn stop(&mut self, restart: bool) {
        let mut m = self.m.take().expect("a daemon instance is running");
        m.stopping.get_or_insert(Exit::Stopped("test"));
        m.platform.log("  -- daemon stops".into());
        m.platform.recovering = true;
        if catch_unwind(AssertUnwindSafe(|| m.shutdown())).is_err() {
            m.emergency_restore();
        }
        assert!(m.writer.flush(Duration::from_secs(10)));
        let Manager { platform: mut sim, .. } = m;
        // The process is gone: notifications are lost, and so are the changes its style worker
        // could not make (windows that do not respond); the applications still process the
        // requests already posted to them.
        sim.process_ended();
        sim.inbox.clear();
        sim.run_all();
        sim.inbox.clear();
        if !sim.violations.is_empty() {
            let v = sim.violations.join("\n");
            let tail = sim.trace[sim.trace.len().saturating_sub(400)..].join("\n");
            panic!("foreign window shown:\n{v}\n--- trace ---\n{tail}");
        }
        let recovery = crate::store::load_json::<RecoveryState>(&self.dir.join("recovery.json")).ok().flatten();
        check_restored(&sim, recovery.as_ref(), "after a stop");
        if restart {
            self.launch(sim);
        }
    }

    /// The daemon process dies between two messages.
    fn crash(&mut self, panic_hook: bool, lost_recovery: u8, lost_session: u8) {
        let m = self.m.take().expect("a daemon instance is running");
        // Writes the background writer completed before the process died (see below for
        // writes that were lost).
        assert!(m.writer.flush(Duration::from_secs(10)));
        let mirror: Vec<(WindowId, HidingBehaviour)> =
            m.options.hidden_mirror.lock().map(|s| s.iter().map(|(w, h)| (*w, *h)).collect()).unwrap_or_default();
        let Manager { platform: mut sim, .. } = m;
        sim.log(format!("  -- daemon crashes (panic hook: {panic_hook}, lost writes: {lost_recovery}/{lost_session})"));
        if panic_hook {
            // A panic on the platform thread: the hook shows the mirrored windows, the process ends.
            sim.recovering = true;
            for (w, how) in mirror {
                sim.undo_hide(w, how);
            }
            sim.recovering = false;
        }
        // What the dead instance had not yet learned about: the application hid a window (its
        // state files may still list the window as hidden by Tessera), or hid it right after
        // changes the instance had not heard of.
        let pending: BTreeSet<u64> = sim.inbox.iter().map(|n| n.seq).collect();
        for o in sim.windows.values_mut() {
            let unheard = |s: Option<u64>| s.is_some_and(|s| pending.contains(&s));
            if o.hidden_by == Some(Cause::App) && (unheard(o.hide_note) || unheard(o.hide_depends)) {
                o.hidden_ambiguous = true;
            }
            if o.minimized_by == Some(Cause::User) && o.min_depends.is_some_and(|s| pending.contains(&s)) {
                o.minimized_ambiguous = true;
            }
        }
        sim.process_ended();
        sim.inbox.clear();
        sim.run_all();
        sim.inbox.clear();
        // Writes of the latest steps never reached the disk.
        let mut since = usize::MAX;
        for (file, lost) in [("recovery.json", lost_recovery), ("session.json", lost_session)] {
            if lost == 0 {
                continue;
            }
            // The last entry is the start of this step (nothing was written since).
            let Some(old) = self.history.iter().rev().nth(usize::from(lost)).or_else(|| self.history.front()) else {
                continue;
            };
            since = since.min(old.step);
            let content = if file == "recovery.json" { &old.recovery } else { &old.session };
            let path = self.dir.join(file);
            match content {
                Some(bytes) => std::fs::write(&path, bytes).expect("state file"),
                None => {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        if since != usize::MAX {
            sim.log(format!("  state files are those of the start of step {since}"));
            for o in sim.windows.values_mut() {
                if o.touched >= since {
                    o.hidden_ambiguous = true;
                    o.minimized_ambiguous = true;
                    o.alpha_waived = true;
                    o.caption_waived = true;
                    o.topmost_waived = true;
                }
            }
        }
        self.launch(sim);
        self.settle();
        self.check_violations();
        self.check_no_lost_windows("after a crash and restart");
    }

    fn reboot(&mut self, seed: u8) {
        let m = self.m.take().expect("a daemon instance is running");
        assert!(m.writer.flush(Duration::from_secs(10)));
        let Manager { platform: mut sim, .. } = m;
        sim.log("  -- reboot".into());
        let slots: Vec<u8> = (0..SLOTS).filter(|s| sim.windows.contains_key(&handle(*s))).collect();
        sim.windows.clear();
        sim.z.clear();
        sim.inbox.clear();
        sim.boot += 1;
        sim.previous_process.clear();
        sim.add_shell_windows();
        // The same handle values come back, owned by new processes: invisible helpers, tray
        // applications that start hidden, ordinary windows.
        for (i, slot) in slots.into_iter().enumerate() {
            let pick = (usize::from(seed) + i) % 3;
            let kind = [Kind::Helper, Kind::Tray, Kind::App][pick];
            sim.spawn(slot, kind, seed, None);
            if kind == Kind::Tray {
                sim.app_hide(handle(slot));
            }
        }
        sim.inbox.clear();
        self.launch(sim);
        self.settle();
        self.check_violations();
        self.check_no_lost_windows("after a reboot");
    }

    fn snapshot_files(&mut self) {
        if !self.keep_history {
            return;
        }
        assert!(self.m().writer.flush(Duration::from_secs(10)));
        let files = Files {
            step: self.step,
            recovery: std::fs::read(self.dir.join("recovery.json")).ok(),
            session: std::fs::read(self.dir.join("session.json")).ok(),
        };
        self.history.push_back(files);
        if self.history.len() > 4 {
            self.history.pop_front();
        }
    }

    /// An application window in a slot (not a helper for actions the application never does).
    fn app_window(&mut self, slot: u8) -> Option<WindowId> {
        let w = handle(slot);
        self.sim().windows.contains_key(&w).then_some(w)
    }

    fn apply(&mut self, step: &Step) {
        match *step {
            Step::Spawn { slot, kind, variant, share } => {
                let w = handle(slot);
                if self.sim().windows.contains_key(&w) {
                    return;
                }
                // Windows hands out a handle value again only long after the previous window
                // is gone: its notifications have been processed by then.
                while self.sim().inbox.iter().any(|n| n.window == Some(w)) {
                    self.deliver(1);
                }
                // So has the style worker taken its requests for the old window.
                if self.sim().exec.style_inbox.iter().any(|(x, _)| *x == w) {
                    self.sim().run_styles();
                }
                if self.sim().windows.contains_key(&w) {
                    return;
                }
                self.sim().spawn(slot, kind, variant, share);
            }
            Step::Destroy(slot) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().destroy(w);
                }
            }
            Step::AppHide(slot) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().app_hide(w);
                }
            }
            Step::AppShow(slot) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().app_show(w);
                }
            }
            Step::AppReveal(slot) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().app_reveal(w);
                }
            }
            Step::Hang(slot) => {
                if let Some(w) = self.app_window(slot) {
                    let sim = self.sim();
                    if let Some(o) = sim.windows.get_mut(&w) {
                        o.hung = !o.hung;
                        let hung = o.hung;
                        sim.log(format!("  {w} hung: {hung}"));
                    }
                }
            }
            Step::Styles => {
                self.sim().run_styles();
            }
            Step::Fullscreen(slot) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().toggle_fullscreen(w);
                }
            }
            Step::Title(slot) => {
                if let Some(w) = self.app_window(slot) {
                    let sim = self.sim();
                    if let Some(o) = sim.windows.get_mut(&w) {
                        o.info.title.push('*');
                        sim.emit(RawKind::NameChanged, w);
                    }
                }
            }
            Step::Click(slot) => {
                if let Some(w) = self.app_window(slot) {
                    let sim = self.sim();
                    sim.user_input(w);
                    if sim.windows.get(&w).is_some_and(OsWindow::displayed) {
                        sim.activate(w);
                    }
                }
            }
            Step::Minimize(slot) => {
                if let Some(w) = self.app_window(slot) {
                    let sim = self.sim();
                    sim.user_input(w);
                    let depends = sim.latest_note(w);
                    // As for `Sim::app_hide`: right after the user or the application undid
                    // Tessera's minimize-hiding, this minimize looks like Tessera's own.
                    let undid = sim.windows.get(&w).is_some_and(|o| sim.pending(o.undid_tessera));
                    // Only windows on screen (not on another virtual desktop).
                    if sim.windows.get(&w).is_some_and(OsWindow::displayed) {
                        sim.minimize(w, Cause::User);
                        if let Some(o) = sim.windows.get_mut(&w) {
                            o.min_depends = depends;
                            o.minimized_ambiguous = undid || o.minimize_skipped;
                        }
                    }
                }
            }
            Step::Restore(slot) => {
                if let Some(w) = self.app_window(slot) {
                    let sim = self.sim();
                    sim.user_input(w);
                    if sim
                        .windows
                        .get(&w)
                        .is_some_and(|o| o.info.flags.visible && o.info.flags.minimized && !o.info.flags.cloaked)
                    {
                        let undid = sim.unminimize(w);
                        if let Some(o) = sim.windows.get_mut(&w)
                            && undid.is_some()
                        {
                            o.undid_tessera = undid;
                        }
                        sim.activate(w);
                    }
                }
            }
            Step::Maximize(slot) => {
                if let Some(w) = self.app_window(slot) {
                    let sim = self.sim();
                    sim.user_input(w);
                    if let Some(o) = sim.windows.get(&w)
                        && o.displayed()
                        && !o.info.flags.fullscreen
                    {
                        let on = !o.info.flags.maximized;
                        sim.set_maximized(w, on);
                        // The window takes a frame of its own (Tessera tiles it again, but leaves
                        // floating windows where the user puts them).
                        if let Some(o) = sim.windows.get_mut(&w) {
                            o.user_moved = true;
                        }
                    }
                }
            }
            Step::Drag(slot, dx, dy) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().drag(w, dx, dy);
                }
            }
            Step::Cloak(slot) => {
                if let Some(w) = self.app_window(slot) {
                    self.sim().toggle_cloak(w);
                }
            }
            Step::Monitors(variant) => {
                let sim = self.sim();
                sim.monitors = monitor_set(variant);
                sim.push(None, Msg::DisplayChanged);
            }
            Step::Command(i) => {
                let command = COMMANDS[usize::from(i) % COMMANDS.len()];
                let (reply, _) = tokio::sync::oneshot::channel();
                self.sim().push(
                    None,
                    Msg::Ipc(IpcCall {
                        request: Request::Command { command: command.into() },
                        peer: Peer::unknown(),
                        reply,
                    }),
                );
            }
            Step::Hotkey(i) => {
                let key: Hotkey = HOTKEYS[usize::from(i) % HOTKEYS.len()].parse().expect("hotkey");
                self.sim().push(None, Msg::Hotkey(key));
            }
            Step::Reload(variant) => {
                let hiding = if variant == 4 {
                    match self.hiding {
                        HidingBehaviour::Hide => HidingBehaviour::Minimize,
                        HidingBehaviour::Minimize => HidingBehaviour::Hide,
                    }
                } else {
                    self.hiding
                };
                std::fs::write(self.dir.join("tessera.toml"), config_text(hiding, variant)).expect("configuration");
                self.sim().push(None, Msg::ConfigChanged);
            }
            Step::Explode => self.sim().explode = true,
            Step::Run(pick) => {
                let sim = self.sim();
                let busy: Vec<WindowId> =
                    sim.windows.iter().filter(|(_, o)| !o.queue.is_empty()).map(|(w, _)| *w).collect();
                if !busy.is_empty() {
                    sim.run_next(busy[usize::from(pick) % busy.len()]);
                }
            }
            Step::RunAll => {
                self.sim().run_all();
            }
            Step::Deliver(n) => self.deliver(usize::from(n)),
            Step::DeliverAll => self.deliver(usize::MAX),
            Step::Overtake(i) => self.sim().overtake(usize::from(i)),
            Step::Wait(ms) => {
                self.sim().now += u64::from(ms);
                self.sim().poll_mover();
                self.guarded(Manager::fire_timers);
            }
            Step::TimeJump => {
                self.sim().now += 3_000;
                self.sim().poll_mover();
                self.guarded(Manager::fire_timers);
            }
            Step::Settle => {
                self.settle();
                self.check_no_lost_windows("settled");
                self.check_geometry("settled");
            }
            Step::Crash { panic_hook, lost_recovery, lost_session } => {
                self.crash(panic_hook, lost_recovery, lost_session);
            }
            Step::Stop => self.stop(true),
            Step::Reboot(seed) => self.reboot(seed),
        }
    }

    fn check_step(&mut self) {
        self.sim().clear_unattributable();
        self.check_violations();
        if let Err(e) = self.m().wm().check_invariants() {
            self.fail(&format!("invariant violated: {e}"));
        }
    }

    fn finish(&mut self) {
        self.settle();
        self.check_violations();
        self.check_no_lost_windows("end of the session");
        self.check_geometry("end of the session");
        self.stop(false);
    }
}

impl Sim {
    fn spawn(&mut self, slot: u8, kind: Kind, variant: u8, share: Option<u8>) {
        let w = handle(slot);
        if self.windows.contains_key(&w) {
            return;
        }
        let previous = self.previous_process.get(&w).copied();
        let shared = share
            .map(handle)
            .and_then(|s| self.windows.get(&s))
            .filter(|o| !matches!(o.info.exe.as_str(), "explorer.exe"))
            .map(|o| (o.info.pid, o.info.process_started, o.info.exe.clone()))
            .filter(|(pid, started, _)| previous != Some((*pid, *started)));
        let (pid, process_started, exe) = shared.unwrap_or_else(|| {
            self.next_process += 1;
            // Process ids are reused, start times are not.
            let pid = 1_000 + u32::try_from(self.next_process % 5).unwrap_or(0) * 4;
            (pid, self.boot * 1_000_000 + self.next_process, kind.exe(variant))
        });
        let area = self.monitors.first().map_or(Rect::new(0, 0, 1920, 1040), |m| m.work_area);
        let screen = self.monitors.first().map_or(Rect::new(0, 0, 1920, 1080), |m| m.rect);
        let mut flags = WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() };
        let mut rect = Rect::new(100 + i32::from(slot) * 20, 100, 600, 400);
        let mut class = "AppClass".to_owned();
        let mut title = format!("{exe} window {slot}");
        match kind {
            Kind::Maximized => {
                flags.maximized = true;
                rect = area;
            }
            Kind::Game => {
                flags = WindowFlags { visible: true, popup: true, fullscreen: true, ..WindowFlags::default() };
                rect = screen;
            }
            Kind::Player => {
                flags = WindowFlags { visible: true, fullscreen: true, ..WindowFlags::default() };
                rect = screen;
            }
            Kind::Helper => {
                flags.visible = false;
                class = "Chrome_WidgetWin_0".into();
                title = "helper".into();
            }
            Kind::Tool => flags.tool_window = true,
            Kind::App | Kind::Tray | Kind::Ruled | Kind::Follow | Kind::Slow | Kind::Float => {}
        }
        let info = WindowInfo {
            id: w,
            pid,
            title,
            class,
            path: format!("C:\\Apps\\{exe}"),
            exe,
            process_started,
            rect,
            flags,
        };
        self.log(format!("  spawn {w} {kind:?} {} pid {pid}/{process_started}", info.exe));
        self.insert(info, kind);
        if let Some(o) = self.windows.get_mut(&w) {
            o.normal = if kind == Kind::Maximized { Rect::new(200, 150, 800, 600) } else { rect };
        }
        if kind.shown_by_app() {
            self.emit(RawKind::Shown, w);
            if kind != Kind::Tool {
                self.activate(w);
            }
        }
    }

    /// The application shows its window again (from the notification area, a notification
    /// popup): shows, restores and activates it.
    fn app_show(&mut self, w: WindowId) {
        let Some(o) = self.windows.get_mut(&w) else { return };
        if !o.kind.shown_by_app() {
            return;
        }
        let mut undid = None;
        if !o.info.flags.visible {
            // Undoes Tessera's hiding, or what Tessera may take for it.
            let by_tessera = o.hidden_by == Some(Cause::Tessera) || o.hidden_ambiguous;
            o.info.flags.visible = true;
            o.hidden_by = None;
            o.hidden_ambiguous = false;
            let note = self.emit(RawKind::Shown, w);
            undid = by_tessera.then_some(note);
        }
        if self.windows.get(&w).is_some_and(|o| o.info.flags.minimized) {
            undid = self.unminimize(w).or(undid);
        }
        if let Some(o) = self.windows.get_mut(&w)
            && undid.is_some()
        {
            o.undid_tessera = undid;
        }
        if self.windows.get(&w).is_some_and(OsWindow::displayed) {
            self.activate(w);
        }
    }

    /// The application shows its window with `ShowWindow(SW_SHOW)` (from the notification area):
    /// visible again, but a minimized window stays minimized.
    fn app_reveal(&mut self, w: WindowId) {
        let Some(o) = self.windows.get_mut(&w) else { return };
        if !o.kind.shown_by_app() || o.info.flags.visible {
            return;
        }
        // Undoes Tessera's hiding, or what Tessera may take for it.
        let by_tessera = o.hidden_by == Some(Cause::Tessera) || o.hidden_ambiguous;
        o.info.flags.visible = true;
        o.hidden_by = None;
        o.hidden_ambiguous = false;
        let note = self.emit(RawKind::Shown, w);
        if let Some(o) = self.windows.get_mut(&w)
            && by_tessera
        {
            o.undid_tessera = Some(note);
        }
        if self.windows.get(&w).is_some_and(OsWindow::displayed) {
            self.activate(w);
        }
    }

    fn toggle_fullscreen(&mut self, w: WindowId) {
        let Some(o) = self.windows.get(&w) else { return };
        if !o.displayed() || o.info.flags.maximized || matches!(o.kind, Kind::Helper | Kind::Tool) {
            return;
        }
        let on = !o.info.flags.fullscreen;
        let screen = self.monitor_of(o.info.rect).rect;
        let o = self.windows.get_mut(&w).expect("exists");
        if on {
            o.normal = o.info.rect;
            o.info.rect = screen;
        } else {
            o.info.rect = o.normal;
        }
        o.info.flags.fullscreen = on;
        // As for a maximize: a frame of the application's own.
        o.user_moved = true;
        self.emit(RawKind::LocationChanged, w);
    }

    fn drag(&mut self, w: WindowId, dx: i16, dy: i16) {
        self.user_input(w);
        let Some(o) = self.windows.get(&w) else { return };
        if !o.displayed() || o.info.flags.fullscreen {
            return;
        }
        self.emit(RawKind::MoveSizeStart, w);
        let o = self.windows.get_mut(&w).expect("exists");
        let from = if o.info.flags.maximized { o.normal } else { o.info.rect };
        o.info.flags.maximized = false;
        o.user_moved = true;
        let r = Rect::new(from.x + i32::from(dx), from.y + i32::from(dy), from.width, from.height);
        o.info.rect = r;
        o.normal = r;
        self.cursor = r.center();
        self.emit(RawKind::LocationChanged, w);
        self.emit(RawKind::MoveSizeEnd, w);
    }

    fn toggle_cloak(&mut self, w: WindowId) {
        let Some(o) = self.windows.get_mut(&w) else { return };
        if o.info.flags.cloaked {
            o.info.flags.cloaked = false;
            self.emit(RawKind::Uncloaked, w);
        } else if o.info.flags.visible {
            o.info.flags.cloaked = true;
            self.emit(RawKind::Cloaked, w);
            self.lose_foreground(w);
        }
    }

    /// A notification overtakes the notifications of other windows queued before it.
    fn overtake(&mut self, i: usize) {
        if self.inbox.len() < 2 {
            return;
        }
        let i = i % self.inbox.len();
        let Some(w) = self.inbox[i].window else { return };
        // Only raw events of other windows are overtaken (each window's events stay in order,
        // and messages of the daemon's own threads are not reordered).
        let mut j = i;
        while j > 0 && self.inbox[j - 1].window.is_some_and(|x| x != w) {
            j -= 1;
        }
        if j < i
            && let Some(note) = self.inbox.remove(i)
        {
            self.inbox.insert(j, note);
        }
    }
}

/// Window kinds by weight (see [`kind_of`]).
const KINDS: &[(u8, Kind)] = &[
    (6, Kind::App),
    (1, Kind::Maximized),
    (1, Kind::Game),
    (1, Kind::Player),
    (2, Kind::Tray),
    (1, Kind::Ruled),
    (1, Kind::Follow),
    (1, Kind::Slow),
    (1, Kind::Float),
    (2, Kind::Helper),
    (1, Kind::Tool),
];

fn kind_of(b: u8) -> Kind {
    let total: u8 = KINDS.iter().map(|(w, _)| w).sum();
    let mut n = b % total;
    for (w, k) in KINDS {
        if n < *w {
            return *k;
        }
        n -= w;
    }
    Kind::App
}

/// Step kinds by weight, the simplest first (shrinking moves towards them).
const STEPS: &[(u16, &str)] = &[
    (8, "run"),
    (8, "deliver"),
    (2, "run-all"),
    (2, "deliver-all"),
    (2, "settle"),
    (2, "wait"),
    (3, "click"),
    (8, "command"),
    (3, "hotkey"),
    (6, "spawn"),
    (2, "destroy"),
    (2, "app-hide"),
    (2, "app-show"),
    (1, "app-reveal"),
    (1, "hang"),
    (2, "styles"),
    (2, "minimize"),
    (2, "restore"),
    (1, "maximize"),
    (1, "drag"),
    (1, "fullscreen"),
    (1, "title"),
    (1, "cloak"),
    (1, "monitors"),
    (1, "overtake"),
    (1, "time-jump"),
    (1, "reload"),
    (1, "explode"),
    (1, "crash"),
    (1, "stop"),
    (1, "reboot"),
];

/// Decodes a step from plain numbers. (A `prop_oneof!` over this many boxed strategies spends
/// most of the test's time seeding random generators for its lazy alternatives.)
fn decode(pick: u16, bits: u32) -> Step {
    let [b0, b1, b2, b3] = bits.to_le_bytes();
    let slot = b0 % SLOTS;
    let mut n = pick;
    let mut name = "run";
    for (w, s) in STEPS {
        if n < *w {
            name = s;
            break;
        }
        n -= w;
    }
    match name {
        "deliver" => Step::Deliver(1 + b0 % 5),
        "run-all" => Step::RunAll,
        "deliver-all" => Step::DeliverAll,
        "settle" => Step::Settle,
        "wait" => Step::Wait(u16::from_le_bytes([b0, b1]) % 1_500),
        "click" => Step::Click(slot),
        "command" => Step::Command(b0),
        "hotkey" => Step::Hotkey(b0),
        "spawn" => Step::Spawn { slot, kind: kind_of(b1), variant: b2 % 4, share: (b3 >= 180).then_some(b3 % SLOTS) },
        "destroy" => Step::Destroy(slot),
        "app-hide" => Step::AppHide(slot),
        "app-show" => Step::AppShow(slot),
        "app-reveal" => Step::AppReveal(slot),
        "hang" => Step::Hang(slot),
        "styles" => Step::Styles,
        "minimize" => Step::Minimize(slot),
        "restore" => Step::Restore(slot),
        "maximize" => Step::Maximize(slot),
        "drag" => Step::Drag(slot, i16::from(b1.cast_signed()) * 7, i16::from(b2.cast_signed()) * 4),
        "fullscreen" => Step::Fullscreen(slot),
        "title" => Step::Title(slot),
        "cloak" => Step::Cloak(slot),
        "monitors" => Step::Monitors(b0),
        "overtake" => Step::Overtake(b0),
        "time-jump" => Step::TimeJump,
        "reload" => Step::Reload(b0 % 6),
        "explode" => Step::Explode,
        "crash" => Step::Crash {
            panic_hook: b0 & 1 == 1,
            lost_recovery: if b1 >= 192 { 1 + b1 % 3 } else { 0 },
            lost_session: if b2 >= 192 { 1 + b2 % 3 } else { 0 },
        },
        "stop" => Step::Stop,
        "reboot" => Step::Reboot(b0),
        _ => Step::Run(b0),
    }
}

fn step() -> impl Strategy<Value = Step> {
    let total: u16 = STEPS.iter().map(|(w, _)| w).sum();
    (0..total, any::<u32>()).prop_map(|(pick, bits)| decode(pick, bits))
}

fn initial() -> impl Strategy<Value = Vec<(u8, Kind)>> {
    proptest::collection::vec((0..SLOTS, any::<u8>().prop_map(kind_of)), 0..4)
}

fn run_session(hiding: HidingBehaviour, initial: &[(u8, Kind)], steps: &[Step]) {
    let mut world = World::new(hiding, initial, steps);
    for (i, step) in steps.iter().enumerate() {
        world.step = i + 1;
        world.sim().step = i + 1;
        world.snapshot_files();
        world.sim().now += 7;
        world.sim().poll_mover();
        world.sim().log(format!("step {}: {step:?}", i + 1));
        world.apply(step);
        world.check_step();
    }
    world.finish();
}

fn cases() -> u32 {
    std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(256)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(),
        // Failing cases are kept (`crates/daemon/proptest-regressions/manager/sim.txt`) and
        // replayed first; the nightly run uploads the file. Add the minimal input to the
        // regression tables below once the cause is fixed.
        failure_persistence: Some(Box::new(proptest::test_runner::FileFailurePersistence::SourceParallel(
            "proptest-regressions",
        ))),
        .. ProptestConfig::default()
    })]

    #[test]
    fn random_desktop_sessions_hide(initial in initial(), steps in proptest::collection::vec(step(), 1..120)) {
        run_session(HidingBehaviour::Hide, &initial, &steps);
    }

    #[test]
    fn random_desktop_sessions_minimize(initial in initial(), steps in proptest::collection::vec(step(), 1..120)) {
        run_session(HidingBehaviour::Minimize, &initial, &steps);
    }
}

// ------------------------------------------------------------------------------------------------
// Minimal failing sessions found by the property test, kept as regression tests (the findings
// are explained by the focused tests in `tests.rs` and in the core's tests).
// ------------------------------------------------------------------------------------------------

/// Initial windows and steps of a session.
type Session<'a> = (&'a [(u8, Kind)], &'a [Step]);

#[test]
fn regressions_hide() {
    use Kind::*;
    use Step::*;
    let sessions: &[Session<'_>] = &[
        // A window hidden while Tessera started is lost by a crash right afterwards.
        (&[(0, Ruled)], &[Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 }]),
        // A maximized window hidden by Tessera, to be unmaximized, then minimized with the
        // `minimize` command: the show that makes it visible as a minimized window must not
        // restore it (`regressions_minimize` has the same session).
        (
            &[(3, Tray)],
            &[
                Command(110),
                Run(0),
                Deliver(1),
                Stop,
                Command(212),
                Command(248),
                Command(218),
                Command(3),
                Command(249),
                RunAll,
                RunAll,
            ],
        ),
        // Switched to minimize-hiding: the user's minimize was undone at the stop.
        (&[], &[Reload(4), Spawn { slot: 0, kind: App, variant: 0, share: None }, Hotkey(154)]),
        // Switched to minimize-hiding and back while a window was hidden: left minimized.
        (&[], &[Reload(4), Spawn { slot: 0, kind: App, variant: 0, share: None }, Command(133), Deliver(1), Reload(0)]),
        // `minimize` of a window its application hid a moment before showed it again.
        (&[], &[Spawn { slot: 5, kind: Player, variant: 0, share: None }, Settle, Command(205), AppHide(5)]),
        // The core's own hide was still queued when an earlier show notification arrived.
        (
            &[(5, App)],
            &[
                Reload(0),
                Spawn { slot: 0, kind: App, variant: 0, share: None },
                Command(45),
                AppHide(5),
                AppShow(5),
                Settle,
            ],
        ),
        // Cloaked and uncloaked while Tessera's hide was queued: the window was lost.
        (
            &[],
            &[Spawn { slot: 0, kind: App, variant: 3, share: None }, Command(212), Run(0), Cloak(0), Cloak(0), Run(0)],
        ),
        // The application showed and hid its window again before Tessera noticed.
        (&[(0, App)], &[Command(45), AppHide(0), Settle, Run(0), AppShow(0), AppHide(0)]),
        // Hung application: requests processed later than the expectation TTL.
        (&[(4, Tray)], &[Command(47), Command(220), Hotkey(1), Deliver(3), TimeJump, Hotkey(132), Overtake(0)]),
        // The panic hook's mirror still listed a window the start had recovered.
        (
            &[(0, App)],
            &[
                Run(0),
                Spawn { slot: 1, kind: Ruled, variant: 3, share: None },
                Command(177),
                Deliver(4),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Minimize(0),
                Crash { panic_hook: true, lost_recovery: 0, lost_session: 1 },
            ],
        ),
        // Switched to minimize-hiding: a window hidden with `SW_HIDE` was shown and hidden again
        // before its show request ran. The executor took it for a window its application hid
        // and did not minimize it.
        (
            &[],
            &[
                Spawn { slot: 0, kind: Follow, variant: 3, share: None },
                Spawn { slot: 2, kind: App, variant: 3, share: None },
                Deliver(1),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Reload(4),
                Command(93),
                Command(124),
                Deliver(3),
                Minimize(2),
            ],
        ),
        // Shown and hidden again after the switch to minimize-hiding, before the show ran, then
        // stopped: the stop's show found the window invisible and left it alone; it ended up
        // minimized.
        (
            &[(1, App), (2, App)],
            &[
                Spawn { slot: 3, kind: Ruled, variant: 1, share: Some(4) },
                Settle,
                Run(0),
                Run(0),
                Reload(4),
                Run(0),
                Hotkey(73),
                Wait(0),
                Run(0),
                Command(36),
                Run(0),
                Deliver(3),
                Stop,
            ],
        ),
        // Hidden with `SW_HIDE`, switched to minimize-hiding, crash: the next instance took the
        // windows for ones their applications hid and never showed them again.
        (
            &[(0, App), (1, App)],
            &[
                Settle,
                Command(1),
                Settle,
                Reload(4),
                Settle,
                TimeJump,
                TimeJump,
                Settle,
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Command(0),
                Settle,
            ],
        ),
        // Minimized right after being shown (both requests queued), then hidden by its application:
        // the stop took it for a window whose show request was still queued and restored it.
        (
            &[],
            &[
                Spawn { slot: 0, kind: App, variant: 2, share: None },
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Command(48),
                Reload(4),
                RunAll,
                Hotkey(14),
                Wait(0),
                Deliver(2),
                Command(124),
                Settle,
                Run(0),
                Run(0),
                Run(0),
                AppHide(0),
            ],
        ),
        // Switched to minimize-hiding and back; a slow application's minimize echo arrived after
        // its expectation expired: taken for the user's minimize.
        (
            &[(1, Slow)],
            &[
                Command(44),
                Reload(4),
                Command(0),
                Command(0),
                Command(0),
                Command(158),
                Deliver(2),
                Explode,
                Command(219),
                Click(0),
                Spawn { slot: 4, kind: Tray, variant: 2, share: None },
                Monitors(106),
                TimeJump,
                Deliver(5),
                Spawn { slot: 5, kind: Ruled, variant: 3, share: None },
                Deliver(2),
                Deliver(1),
                Run(175),
                Restore(4),
                Run(246),
                Deliver(1),
                Reload(0),
                Deliver(1),
                Deliver(1),
                Deliver(1),
                Run(243),
                Deliver(1),
                Deliver(1),
                Wait(0),
                Wait(1256),
                Deliver(1),
                Run(137),
                RunAll,
                Run(0),
                Wait(1098),
                Wait(0),
                Run(0),
            ],
        ),
        // Hidden with `SW_HIDE`, switched to minimize-hiding and shown while that hide was still
        // queued (the window still looked visible), hidden again once the `SW_HIDE` had run: the
        // executor took the window for one its application hid and did not minimize it.
        (
            &[(3, App), (1, App)],
            &[
                Spawn { slot: 4, kind: Slow, variant: 1, share: None },
                Command(212),
                Restore(3),
                Deliver(3),
                Run(234),
                Reload(4),
                DeliverAll,
                Command(167),
                Wait(351),
                Run(185),
                Deliver(1),
                Run(0),
            ],
        ),
        // Phase 3 review, attempt 2, and the sessions the extended simulation found while it was
        // fixed. A maximized window (Tessera's own request in flight) was moved and unmaximized:
        // it went back to its old frame.
        (
            &[(7, Player)],
            &[
                Hotkey(28),
                Run(0),
                Command(245),
                Run(0),
                Spawn { slot: 0, kind: App, variant: 3, share: None },
                Run(0),
                Command(66),
                Command(54),
                Hotkey(235),
                Monitors(184),
                Run(0),
            ],
        ),
        // An uncloaked window the user minimized meanwhile was restored by the executor's guess
        // that a previous instance had minimized it.
        (&[(5, Float)], &[Cloak(5), Deliver(1), Cloak(5), Minimize(5), Run(0), Run(0)]),
        // A minimize still queued swallowed a position; the user restored the window.
        (
            &[],
            &[
                Spawn { slot: 5, kind: Follow, variant: 1, share: None },
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Command(117),
                Explode,
                Spawn { slot: 0, kind: App, variant: 1, share: None },
                Deliver(2),
                Restore(5),
                Run(0),
                Deliver(4),
            ],
        ),
        // Phase 3 review, attempt 3 (R3-2a): a window in the scratchpad was shown by its
        // application and minimized by the user, and Tessera processed the show; the application
        // hid it again before Tessera processed the minimize, which was taken for the user's
        // minimize of a window Tessera hid with `SW_HIDE`: Tessera showed it.
        (
            &[],
            &[
                Spawn { slot: 7, kind: Player, variant: 1, share: Some(1) },
                Command(26),
                Settle,
                AppShow(7),
                Minimize(7),
                Deliver(1),
                AppHide(7),
                Run(0),
            ],
        ),
        // R3-1: a window the user unmanaged and dragged away was moved back to its old tile
        // when it was restored from the taskbar.
        (
            &[(0, App), (1, App)],
            &[
                Settle,
                Click(1),
                Settle,
                Command(31),
                Settle,
                Drag(1, 300, 120),
                Settle,
                Minimize(1),
                Settle,
                Restore(1),
                Settle,
            ],
        ),
        // R3-2b: a hidden window on another virtual desktop was shown and hidden again by two
        // quick workspace switches; its show notification, processed while the hide was still
        // queued, parked it and dropped it from the recovery list. It stayed hidden after the stop.
        (
            &[(3, Player)],
            &[
                Spawn { slot: 4, kind: Follow, variant: 3, share: None },
                Deliver(1),
                Cloak(3),
                Run(242),
                Deliver(3),
                Command(0),
                Hotkey(61),
                Deliver(1),
                RunAll,
                Run(0),
            ],
        ),
        // Found while R3-2 was fixed: a window Tessera hid with `SW_HIDE` was shown by its
        // application and minimized by the user, and Tessera crashed before it processed either.
        // The next start restored it from the session as hidden by Tessera (by minimizing, as the
        // window looked), and its stop showed it after its application had hidden it again.
        (
            &[(6, Ruled)],
            &[
                Wait(923),
                Wait(1042),
                Run(137),
                Overtake(63),
                TimeJump,
                AppShow(6),
                Minimize(6),
                Run(0),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                AppHide(6),
            ],
        ),
    ];
    for (initial, steps) in sessions {
        run_session(HidingBehaviour::Hide, initial, steps);
    }
}

/// The session of `regressions_minimize` (a maximized window hidden by Tessera, to be
/// unmaximized, then minimized with the `minimize` command), then the user restores the window:
/// it stays minimized until then and comes back unmaximized (`WinPlatform::unmaximize_restored`).
#[test]
fn a_window_minimized_while_its_unmaximize_waits_comes_back_unmaximized() {
    use Step::*;
    for hiding in [HidingBehaviour::Minimize, HidingBehaviour::Hide] {
        let initial = [(3, Kind::Tray)];
        let steps = [
            Command(110),
            Run(0),
            Deliver(1),
            Stop,
            Command(212),
            Command(248),
            Command(218),
            Command(3),
            Command(249),
            RunAll,
            RunAll,
            Settle,
        ];
        let mut world = World::new(hiding, &initial, &steps);
        let mut all = steps.to_vec();
        all.extend([Restore(3), Settle]);
        for (i, step) in all.iter().enumerate() {
            world.step = i + 1;
            world.sim().step = i + 1;
            world.snapshot_files();
            world.sim().now += 7;
            world.sim().poll_mover();
            world.sim().log(format!("step {}: {step:?}", i + 1));
            if i == steps.len() {
                let f = world.sim().windows[&handle(3)].info.flags;
                assert!(f.minimized, "{hiding:?}: the user's minimize was undone: {f:?}");
            }
            world.apply(step);
            world.check_step();
        }
        let f = world.sim().windows[&handle(3)].info.flags;
        assert!(!f.minimized && f.visible, "{hiding:?}: restored by the user: {f:?}");
        assert!(!f.maximized, "{hiding:?}: still maximized after the user restored it: {f:?}");
        world.finish();
    }
}

#[test]
fn regressions_minimize() {
    use Kind::*;
    use Step::*;
    let sessions: &[Session<'_>] = &[
        (&[(0, Ruled)], &[Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 }]),
        // P3v10-N3: a show skipped (the application hid the window Tessera minimized) and a
        // minimize of a minimized window were not echoed; the core took the application's
        // restore for their echo and believed the window hidden.
        (
            &[(6, App)],
            &[
                Hotkey(1),
                Deliver(1),
                Command(169),
                Command(76),
                AppHide(6),
                Spawn { slot: 0, kind: App, variant: 0, share: None },
                Deliver(1),
                Settle,
                AppShow(6),
                Run(0),
            ],
        ),
        // A maximized window hidden by Tessera (minimize still queued), to be unmaximized, then
        // minimized with the `minimize` command: the unmaximize carried out when the core let
        // go of the hidden window restored it behind the user's minimize.
        (
            &[(3, Tray)],
            &[
                Command(110),
                Run(0),
                Deliver(1),
                Stop,
                Command(212),
                Command(248),
                Command(218),
                Command(3),
                Command(249),
                RunAll,
                RunAll,
            ],
        ),
        // The show was applied before the application processed Tessera's minimize.
        (
            &[],
            &[
                Spawn { slot: 0, kind: Player, variant: 0, share: None },
                Reload(0),
                Spawn { slot: 0, kind: App, variant: 0, share: None },
                Command(1),
                DeliverAll,
                Stop,
            ],
        ),
        // Minimizing a window its application had just hidden showed it again.
        (&[(5, Player)], &[Hotkey(79), AppHide(5)]),
        // The recovery list kept a window its application hid; the stop showed it.
        (&[], &[Explode, Spawn { slot: 2, kind: App, variant: 0, share: None }, Command(133), Deliver(1), AppHide(2)]),
        // Shown (scratchpad) after its application hid it.
        (&[], &[Spawn { slot: 4, kind: App, variant: 0, share: None }, Settle, Command(246), Command(247), AppHide(4)]),
        // Broken configuration after a crash: hide-hiding by default, the window stayed minimized.
        (
            &[(0, App), (1, Ruled)],
            &[
                Reload(5),
                Run(47),
                Overtake(0),
                Spawn { slot: 0, kind: App, variant: 0, share: None },
                Spawn { slot: 0, kind: App, variant: 0, share: None },
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
            ],
        ),
        // Minimized by Tessera, hidden to the tray by its application, crash: shown again.
        (
            &[],
            &[
                Spawn { slot: 4, kind: App, variant: 0, share: None },
                Hotkey(103),
                Deliver(3),
                RunAll,
                AppHide(4),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
            ],
        ),
        // Restored by its application, minimized by the user before Tessera noticed.
        (
            &[],
            &[
                Spawn { slot: 7, kind: Float, variant: 0, share: None },
                Hotkey(7),
                Deliver(3),
                Drag(7, 0, 0),
                AppShow(7),
                Minimize(7),
            ],
        ),
        // While paused (and switched to hide-hiding) the application hid a window: shown at the stop.
        (
            &[],
            &[
                Reload(4),
                Spawn { slot: 3, kind: App, variant: 0, share: None },
                Settle,
                Command(28),
                Command(133),
                AppHide(3),
                Deliver(3),
                Stop,
            ],
        ),
        // Switched to hide-hiding: the application's hide of a window Tessera minimized was taken
        // for Tessera's own.
        (
            &[(5, App), (2, App)],
            &[
                Spawn { slot: 6, kind: App, variant: 3, share: None },
                Spawn { slot: 3, kind: Player, variant: 3, share: None },
                Spawn { slot: 7, kind: Float, variant: 3, share: None },
                Hotkey(129),
                Reload(4),
                Deliver(1),
                Deliver(4),
                AppHide(5),
                Command(0),
                Hotkey(91),
            ],
        ),
        // The user's `minimize` (while paused) ran after Tessera's own minimize.
        (
            &[(4, App)],
            &[
                Run(0),
                Run(0),
                Hotkey(67),
                Command(160),
                Run(0),
                Hotkey(18),
                Spawn { slot: 0, kind: App, variant: 0, share: None },
                Command(102),
                Hotkey(154),
                Run(0),
            ],
        ),
        // The `minimize` command released a sticky window; a stale activation managed it again.
        (
            &[(7, App), (0, App)],
            &[
                Explode,
                Hotkey(161),
                Run(0),
                Settle,
                Run(0),
                Run(0),
                Hotkey(240),
                Run(0),
                Spawn { slot: 0, kind: App, variant: 3, share: None },
                Command(68),
                Command(117),
                AppHide(0),
                Command(124),
            ],
        ),
        // Hidden a moment after its application hid it (the executor skipped the minimize) and
        // shown again by the application: on screen, but believed hidden.
        (
            &[(0, App)],
            &[
                Hotkey(216),
                Spawn { slot: 7, kind: Ruled, variant: 1, share: None },
                Command(117),
                Spawn { slot: 1, kind: Tray, variant: 1, share: Some(1) },
                Deliver(2),
                Restore(7),
                Deliver(3),
                AppHide(1),
                DeliverAll,
                AppShow(1),
            ],
        ),
        // The same with a fullscreen window.
        (
            &[],
            &[
                Spawn { slot: 2, kind: Player, variant: 2, share: None },
                Deliver(1),
                Command(80),
                AppHide(2),
                DeliverAll,
                AppShow(2),
            ],
        ),
        // The same, the application showing the window again before Tessera noticed its hide.
        (
            &[(1, App)],
            &[
                Spawn { slot: 2, kind: App, variant: 1, share: None },
                Spawn { slot: 3, kind: App, variant: 1, share: None },
                Spawn { slot: 6, kind: App, variant: 1, share: None },
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Hotkey(187),
                AppHide(6),
                Deliver(1),
                AppShow(6),
            ],
        ),
        // Shown and minimized again (both queued), then hidden by its application before
        // Tessera noticed the show: the stop took the window for one whose show was still queued.
        (
            &[],
            &[
                Reload(4),
                Spawn { slot: 7, kind: App, variant: 0, share: None },
                Command(46),
                Deliver(4),
                Reload(3),
                Hotkey(61),
                RunAll,
                Deliver(2),
                Maximize(7),
                AppHide(7),
            ],
        ),
        // Hidden with `SW_HIDE` (hide-hiding), shown after switching back to minimize-hiding:
        // Tessera expected a restore instead of a show. The stale expectation swallowed the
        // application's restore after Tessera minimized the window again.
        (
            &[],
            &[
                Reload(4),
                Run(0),
                Spawn { slot: 1, kind: Follow, variant: 3, share: None },
                Spawn { slot: 7, kind: App, variant: 2, share: None },
                Spawn { slot: 2, kind: App, variant: 2, share: None },
                Run(0),
                Command(44),
                Settle,
                Reload(0),
                AppShow(1),
                Settle,
                Command(80),
                Deliver(1),
                Run(11),
                AppShow(7),
                Run(0),
            ],
        ),
        // After a reboot the start hid a window whose handle the old recovery file named as
        // another window; the entry kept the old identity and was dropped: a crash then left
        // the window minimized for good.
        (
            &[(1, App), (2, App)],
            &[
                TimeJump,
                Spawn { slot: 5, kind: Tool, variant: 0, share: Some(0) },
                Spawn { slot: 3, kind: Game, variant: 3, share: None },
                Command(35),
                Deliver(4),
                TimeJump,
                Spawn { slot: 7, kind: Tray, variant: 3, share: None },
                Run(0),
                Run(0),
                Spawn { slot: 0, kind: Follow, variant: 1, share: Some(1) },
                Run(0),
                Run(0),
                Command(89),
                Spawn { slot: 6, kind: Maximized, variant: 2, share: None },
                DeliverAll,
                Reboot(83),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
            ],
        ),
        // Phase 3 review, attempt 2, M4: an uncloaked window its application had hidden
        // meanwhile was shown.
        (
            &[],
            &[
                Spawn { slot: 6, kind: Tray, variant: 1, share: Some(4) },
                Deliver(2),
                Cloak(6),
                Deliver(1),
                Cloak(6),
                AppHide(6),
                Deliver(2),
                Run(0),
            ],
        ),
        // The sessions the extended simulation found while the findings were fixed. A window
        // minimized by Tessera and hidden by its application, shown again (`SW_SHOW`) after a
        // restart, stayed minimized.
        (
            &[(1, Player)],
            &[
                Spawn { slot: 0, kind: Follow, variant: 0, share: None },
                Settle,
                AppHide(1),
                Crash { panic_hook: false, lost_recovery: 1, lost_session: 0 },
                AppReveal(1),
                Deliver(1),
                Run(0),
                Run(0),
                Run(0),
            ],
        ),
        // The same, shown again by its application right before a stop.
        (
            &[],
            &[
                Hotkey(104),
                Deliver(1),
                Run(0),
                Spawn { slot: 5, kind: Slow, variant: 1, share: None },
                Spawn { slot: 0, kind: Player, variant: 2, share: None },
                Settle,
                Command(176),
                Deliver(1),
                Run(56),
                AppHide(5),
                Hotkey(188),
                Run(0),
                Run(0),
                Run(0),
                Run(0),
                Deliver(3),
                AppReveal(5),
                Stop,
            ],
        ),
        // The same after a show Tessera skipped because the application had just hidden it.
        (
            &[(3, Tray)],
            &[
                Spawn { slot: 0, kind: Follow, variant: 3, share: None },
                Run(0),
                Settle,
                Run(0),
                Command(210),
                AppHide(3),
                Settle,
                AppReveal(3),
                Settle,
                Run(0),
                Run(0),
            ],
        ),
        // A position requested while Tessera's minimize was still queued was lost.
        (
            &[(1, App)],
            &[
                Spawn { slot: 4, kind: App, variant: 1, share: None },
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Command(197),
                Command(155),
                Run(0),
            ],
        ),
        // A window the previous instance minimized was taken for one the user minimized and
        // stayed minimized.
        (
            &[(1, Float)],
            &[
                Command(73),
                Deliver(1),
                Stop,
                AppShow(1),
                Run(0),
                Command(45),
                Deliver(3),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
            ],
        ),
        // A tiled window left fullscreen and kept the application's frame.
        (
            &[],
            &[
                Spawn { slot: 0, kind: App, variant: 3, share: None },
                Spawn { slot: 1, kind: Player, variant: 2, share: None },
                Wait(0),
                Fullscreen(0),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Fullscreen(0),
                Run(0),
            ],
        ),
        // A window minimized while the shell moved it to another virtual desktop was dropped
        // from the recovery list.
        (
            &[(6, App)],
            &[
                Spawn { slot: 0, kind: Slow, variant: 1, share: None },
                Spawn { slot: 7, kind: Float, variant: 0, share: None },
                Run(0),
                Reload(4),
                DeliverAll,
                Command(36),
                Deliver(1),
                Reload(0),
                Cloak(6),
                Hotkey(25),
            ],
        ),
        // The confirmation of an earlier title bar restore was taken for the latest one; a crash
        // lost the title bar.
        (
            &[],
            &[
                Spawn { slot: 4, kind: App, variant: 2, share: None },
                Run(0),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Command(0),
                Spawn { slot: 0, kind: App, variant: 1, share: None },
                Command(95),
                Click(4),
                Monitors(0),
                Command(207),
                Explode,
                Deliver(2),
                RunAll,
                Deliver(3),
                RunAll,
                Deliver(3),
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
            ],
        ),
        // A window the user restored from Tessera's minimize and that the shell cloaked was
        // kept as hidden by Tessera; the user's minimize was undone at the stop.
        (
            &[(4, Follow), (1, App)],
            &[
                Crash { panic_hook: false, lost_recovery: 0, lost_session: 0 },
                Run(0),
                Run(0),
                Restore(1),
                Hotkey(4),
                Cloak(1),
                Deliver(2),
                Deliver(1),
                Run(0),
            ],
        ),
        // An internal error while stopping: transparency was not given back.
        (
            &[],
            &[
                Spawn { slot: 1, kind: App, variant: 0, share: None },
                Spawn { slot: 2, kind: App, variant: 3, share: None },
                Stop,
                Run(0),
                Run(0),
                Run(0),
                Command(65),
                Explode,
                Styles,
                Deliver(4),
                Stop,
            ],
        ),
    ];
    for (initial, steps) in sessions {
        run_session(HidingBehaviour::Minimize, initial, steps);
    }
}

/// P3v13-N1: a translucent window stops answering, Tessera stops (the window stays translucent
/// and listed), starts again, and the window answers again: at the next stop it is no longer
/// layered (from review phase 3, attempt 13).
#[test]
fn a_window_that_did_not_answer_at_the_stop_loses_its_layering_later() {
    use Step::*;
    let steps = [
        Spawn { slot: 0, kind: Kind::App, variant: 2, share: None },
        Spawn { slot: 1, kind: Kind::App, variant: 2, share: None },
        Settle,
        Click(1),
        Settle,
        Hang(0),
        Stop,
        Hang(0),
        Settle,
        Click(0),
        Settle,
        Stop,
    ];
    run_session(HidingBehaviour::Hide, &[], &steps);
}

/// The tests of the phase 3 review, attempt 3 (they use the simulation).
#[path = "tests_rv3_3.rs"]
mod tests_rv3_3;

/// The tests of the phase 3 review, attempt 4 (they use the simulation).
#[path = "tests_p3v4.rs"]
mod tests_p3v4;

/// The tests of the phase 3 review, attempt 5 (they use the simulation).
#[path = "tests_p3v5.rs"]
mod tests_p3v5;

/// The tests of the phase 3 review, attempt 6 (they use the simulation).
#[path = "tests_p3v6.rs"]
mod tests_p3v6;

/// The tests of the phase 3 review, attempt 7 (they use the simulation).
#[path = "tests_p3v7.rs"]
mod tests_p3v7;

/// The tests of the phase 3 review, attempt 10 (they use the simulation).
#[path = "tests_p3v10.rs"]
mod tests_p3v10;

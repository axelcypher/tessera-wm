//! Scenario and property tests of the window manager against a simulated operating system.
//!
//! The simulated OS applies effects like Windows does and echoes the resulting events back,
//! optionally delayed, so the tests cover the race conditions that cause "lost windows" in
//! other tiling window managers.

use std::collections::{BTreeMap, VecDeque};

use proptest::prelude::*;

use super::*;
use crate::command::Command;
use crate::event::{Effect, Event};
use crate::geometry::{Point, Rect};
use crate::layout::Layout;
use crate::model::MonitorInfo;
use crate::rules::{Geometry, Length, Matcher, Rule, RuleAction, WorkspaceRef};
use crate::settings::{
    GeneralSettings, HidingBehaviour, LayoutSettings, MonitorSettings, WmSettings, WorkspaceSettings,
};
use crate::snapshot::SessionState;
use crate::window::{WindowFlags, WindowId, WindowInfo};

#[derive(Debug, Clone)]
struct OsWindow {
    info: WindowInfo,
    visible: bool,
    minimized: bool,
}

/// An OS notification. Like the real daemon, window information is gathered when the
/// notification is processed, not when it was raised.
#[derive(Debug, Clone, Copy)]
enum Echo {
    Shown(WindowId),
    Hidden(WindowId),
    Minimized(WindowId),
    Restored(WindowId),
    Focused(Option<WindowId>),
    Destroyed(WindowId),
    Recheck(WindowId),
    /// The maximized state changed (the daemon's `LocationChanged` with another state).
    StateChanged(WindowId),
}

impl Echo {
    const fn window(self) -> Option<WindowId> {
        match self {
            Self::Shown(w)
            | Self::Hidden(w)
            | Self::Minimized(w)
            | Self::Restored(w)
            | Self::Destroyed(w)
            | Self::Recheck(w)
            | Self::StateChanged(w)
            | Self::Focused(Some(w)) => Some(w),
            Self::Focused(None) => None,
        }
    }
}

struct Harness {
    wm: WindowManager,
    now: u64,
    os: BTreeMap<WindowId, OsWindow>,
    foreground: Option<WindowId>,
    hiding: HidingBehaviour,
    /// Echo events that have not been delivered yet.
    queue: VecDeque<Echo>,
    /// Deliver echo events immediately.
    immediate: bool,
    /// Windows the application hid itself (oracle: every other hidden window must be managed).
    app_hidden: BTreeSet<WindowId>,
    /// Windows the user minimized and has not restored (oracle: they must stay minimized).
    user_minimized: BTreeSet<WindowId>,
    /// Windows the executor hid (`Effect::Hide`) and did not show since: the daemon's list of
    /// hidden windows (`WinPlatform::hidden`, the recovery list).
    exec_hidden: BTreeSet<WindowId>,
    /// `Effect::Unmaximize` of windows that are hidden or invisible, deferred like the daemon
    /// does until Tessera shows the window, or until the window manager no longer keeps it
    /// hidden although Tessera did not show it (`Harness::release_hidden`).
    deferred_unmaximize: BTreeSet<WindowId>,
    /// Windows that entered fullscreen while maximized, with the time: they return to the
    /// maximized state when they leave fullscreen (a browser with F11).
    fullscreen_from_maximized: BTreeMap<WindowId, u64>,
    /// Windows the user minimized while notifications about them were pending (with
    /// minimize-hiding indistinguishable from Tessera's own minimize): minimized by the user, but
    /// not in `user_minimized`, whose oracle cannot hold for them. Dropped once restored.
    ambiguous_minimized: BTreeSet<WindowId>,
    /// Windows their application hid while notifications about them were still pending: until
    /// the hide notification arrives, Tessera may show the window again (it shows the next window
    /// of a stack, for example), and the daemon reads a window's state when it processes a
    /// notification, so an earlier show of the application and Tessera's own hide just before
    /// cannot be told apart from it (accepted limitation; the window is kept rather than lost).
    /// Dropped with the entry in `app_hidden`.
    ambiguous_app_hidden: BTreeSet<WindowId>,
}

/// The shortest fullscreen session of a window that returns to the maximized state (a fullscreen
/// video, a game): longer than the 400 ms guard of the window manager against stale reports.
const FULLSCREEN_MIN_MS: u64 = 1_000;

fn monitor(id: &str, x: i32, w: i32, h: i32) -> MonitorInfo {
    MonitorInfo {
        id: id.into(),
        name: format!("Monitor {id}"),
        serial: String::new(),
        rect: Rect::new(x, 0, w, h),
        work_area: Rect::new(x, 0, w, h),
        dpi: 96,
        primary: x == 0,
    }
}

fn settings() -> WmSettings {
    WmSettings {
        general: GeneralSettings { mouse_follows_focus: false, ..GeneralSettings::default() },
        layout: LayoutSettings { container_padding: 0, workspace_padding: 0, ..LayoutSettings::default() },
        ..WmSettings::default()
    }
}

fn trace(s: &str) {
    if std::env::var_os("TESSERA_TRACE").is_some() {
        eprintln!("{s}");
    }
}

fn w(n: u64) -> WindowId {
    WindowId(n)
}

impl Harness {
    fn new(settings: WmSettings, monitors: Vec<MonitorInfo>) -> Self {
        let hiding = settings.general.window_hiding;
        let mut h = Self {
            wm: WindowManager::new(settings).unwrap(),
            now: 1_000,
            os: BTreeMap::new(),
            foreground: None,
            hiding,
            queue: VecDeque::new(),
            immediate: true,
            app_hidden: BTreeSet::new(),
            user_minimized: BTreeSet::new(),
            exec_hidden: BTreeSet::new(),
            deferred_unmaximize: BTreeSet::new(),
            fullscreen_from_maximized: BTreeMap::new(),
            ambiguous_minimized: BTreeSet::new(),
            ambiguous_app_hidden: BTreeSet::new(),
        };
        h.event(Event::MonitorsChanged(monitors));
        h
    }

    fn single() -> Self {
        Self::new(settings(), vec![monitor("A", 0, 1000, 800)])
    }

    fn dual() -> Self {
        Self::new(settings(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)])
    }

    fn info(&self, id: WindowId) -> WindowInfo {
        let o = &self.os[&id];
        let mut i = o.info.clone();
        i.flags.visible = o.visible;
        i.flags.minimized = o.minimized;
        i
    }

    fn tick(&mut self) {
        self.now += 10;
    }

    fn event(&mut self, e: Event) {
        trace(&format!("event {e:?}"));
        self.tick();
        self.wm.handle_event(e, self.now);
        self.settle();
    }

    fn cmd(&mut self, c: &str) -> Result<(), CommandError> {
        trace(&format!("cmd   {c}"));
        self.tick();
        let r = self.wm.execute(&Command::parse(c).unwrap(), self.now);
        self.settle();
        r
    }

    /// Applies effects to the simulated OS and feeds the echo events back until stable.
    fn settle(&mut self) {
        for _ in 0..50 {
            let effects = self.wm.take_effects();
            for e in &effects {
                trace(&format!("  -> {e:?}"));
                self.apply(e);
            }
            self.release_hidden();
            let os = &self.os;
            self.ambiguous_minimized.retain(|id| os.get(id).is_some_and(|o| o.minimized));
            let app_hidden = &self.app_hidden;
            self.ambiguous_app_hidden.retain(|id| app_hidden.contains(id));
            self.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated: {e}"));
            if !self.immediate {
                return;
            }
            if self.queue.is_empty() && effects.iter().all(|e| matches!(e, Effect::StateChanged(_))) {
                return;
            }
            while let Some(echo) = self.queue.pop_front() {
                self.deliver(echo);
            }
        }
        panic!("window manager did not settle");
    }

    /// Delivers delayed echo events.
    fn flush(&mut self) {
        let was = self.immediate;
        self.immediate = true;
        while let Some(echo) = self.queue.pop_front() {
            self.deliver(echo);
        }
        self.settle();
        self.immediate = was;
    }

    /// Converts a queued notification into an event using the current OS state.
    fn deliver(&mut self, echo: Echo) {
        let exists = |h: &Self, id: WindowId| h.os.contains_key(&id);
        let event = match echo {
            Echo::Shown(id) if exists(self, id) => Event::WindowShown(self.info(id)),
            Echo::Restored(id) if exists(self, id) => Event::WindowRestored(self.info(id)),
            Echo::Recheck(id) if exists(self, id) => Event::Recheck(self.info(id)),
            // Only while the window is on screen and its state still differs from what the core
            // knows (the daemon compares before it reports).
            Echo::StateChanged(id) if exists(self, id) => {
                let o = &self.os[&id];
                let now = (o.info.flags.maximized, o.info.flags.fullscreen);
                let differs = self.wm.window_info(id).is_some_and(|i| (i.flags.maximized, i.flags.fullscreen) != now);
                if !o.visible || o.minimized || o.info.flags.cloaked || !differs {
                    return;
                }
                Event::WindowStateChanged(self.info(id))
            }
            Echo::Focused(Some(id)) if exists(self, id) => Event::WindowFocused(Some(self.info(id))),
            Echo::Focused(None) => Event::WindowFocused(None),
            Echo::Hidden(id) if exists(self, id) => Event::WindowHidden(self.info(id)),
            Echo::Minimized(id) if exists(self, id) => Event::WindowMinimized(self.info(id)),
            Echo::Destroyed(id) => Event::WindowDestroyed(id),
            _ => return,
        };
        self.tick();
        trace(&format!("echo  {event:?}"));
        self.wm.handle_event(event, self.now);
    }

    fn apply(&mut self, e: &Effect) {
        match e {
            Effect::Position { window, rect, .. } => {
                if let Some(o) = self.os.get_mut(window) {
                    o.info.rect = *rect;
                }
            }
            Effect::Show(id) => {
                self.exec_hidden.remove(id);
                let deferred = self.deferred_unmaximize.remove(id);
                let Some(o) = self.os.get_mut(id) else { return };
                match self.hiding {
                    HidingBehaviour::Hide => {
                        // Like the daemon: SW_SHOWNA, which keeps a minimized window minimized
                        // (only the user restores what the user minimized).
                        if !o.visible {
                            o.visible = true;
                            self.queue.push_back(Echo::Shown(*id));
                        }
                    }
                    HidingBehaviour::Minimize => {
                        if o.minimized {
                            // With minimize-hiding a user minimize is indistinguishable from our
                            // own until its notification arrives; a show requested before that
                            // restores the window (accepted race, documented in the user docs).
                            if self.queue.iter().any(|e| matches!(e, Echo::Minimized(x) if x == id)) {
                                self.user_minimized.remove(id);
                            }
                            o.minimized = false;
                            self.queue.push_back(Echo::Restored(*id));
                        }
                    }
                }
                if deferred {
                    if o.visible {
                        // Like the daemon: the deferred unmaximize runs behind the show (for a
                        // minimized window behind the restore, see `WinPlatform::unmaximize_now`).
                        o.info.flags.maximized = false;
                        self.queue.push_back(Echo::StateChanged(*id));
                    } else {
                        // Invisible (its application hid it): with minimize-hiding no show is
                        // posted, it stays deferred.
                        self.deferred_unmaximize.insert(*id);
                    }
                }
            }
            Effect::Hide(id) => {
                let Some(o) = self.os.get_mut(id) else { return };
                self.exec_hidden.insert(*id);
                match self.hiding {
                    HidingBehaviour::Hide => {
                        if o.visible {
                            o.visible = false;
                            self.queue.push_back(Echo::Hidden(*id));
                        }
                    }
                    HidingBehaviour::Minimize => {
                        if !o.minimized {
                            o.minimized = true;
                            self.queue.push_back(Echo::Minimized(*id));
                        } else if self.queue.iter().any(|e| matches!(e, Echo::Minimized(x) if x == id)) {
                            // The user minimized the window just before; with minimize-hiding the
                            // pending notification is indistinguishable from ours (accepted race).
                            self.user_minimized.remove(id);
                        }
                    }
                }
                if self.foreground == Some(*id) {
                    self.foreground = None;
                }
            }
            Effect::Focus { window, .. } => {
                if self.os.get(window).is_some_and(|o| o.visible && !o.minimized) {
                    self.foreground = Some(*window);
                    self.queue.push_back(Echo::Focused(Some(*window)));
                }
            }
            Effect::FocusDesktop { .. } => {
                self.foreground = None;
                self.queue.push_back(Echo::Focused(None));
            }
            Effect::Minimize(id) => {
                // Requested by the user through the `minimize` command.
                if self.os.contains_key(id) {
                    self.user_minimized.insert(*id);
                }
                if let Some(o) = self.os.get_mut(id)
                    && !o.minimized
                {
                    o.minimized = true;
                    self.queue.push_back(Echo::Minimized(*id));
                }
            }
            Effect::Restore(id) => {
                if self.os.get(id).is_some_and(|o| o.visible) && !self.exec_hidden.contains(id) {
                    // Carried out now, together with an unmaximize deferred while the window was
                    // invisible.
                    self.deferred_unmaximize.remove(id);
                }
                if let Some(o) = self.os.get_mut(id) {
                    o.info.flags.maximized = false;
                    if o.minimized {
                        o.minimized = false;
                        self.queue.push_back(Echo::Restored(*id));
                    }
                }
            }
            Effect::Unmaximize(id) => {
                let hidden = self.exec_hidden.contains(id);
                if let Some(o) = self.os.get_mut(id) {
                    if hidden || !o.visible {
                        // Like the daemon: restoring would show the window, the request waits
                        // until it becomes visible. Until then it still reports "maximized".
                        self.deferred_unmaximize.insert(*id);
                    } else {
                        o.info.flags.maximized = false;
                        self.queue.push_back(Echo::StateChanged(*id));
                    }
                }
            }
            Effect::Maximize(id) => {
                // SW_MAXIMIZE fills the monitor that contains (most of) the window, else the
                // primary one.
                let target = self.os.get(id).map(|o| {
                    let r = o.info.rect;
                    self.wm
                        .monitor_for_rect(&r)
                        .or_else(|| self.wm.monitors().iter().position(|m| m.info.primary))
                        .or_else(|| (!self.wm.monitors().is_empty()).then_some(0))
                        .and_then(|mi| self.wm.monitors().get(mi).map(|m| m.info.rect))
                        .unwrap_or(r)
                });
                // Like the daemon (`WinPlatform::apply`): an invisible window is left alone; a
                // minimized one (visible: minimize-hiding) is restored by `SW_MAXIMIZE`.
                if let Some(o) = self.os.get_mut(id)
                    && o.visible
                {
                    o.info.flags.maximized = true;
                    // A zoomed window is reported maximized, not fullscreen (win/info.rs).
                    o.info.flags.fullscreen = false;
                    if let Some(t) = target {
                        o.info.rect = t;
                    }
                    self.queue.push_back(Echo::StateChanged(*id));
                    if o.minimized {
                        // A minimize of the user whose notification has not arrived yet: the
                        // core still takes the window for the visible one (accepted race, as for
                        // `Effect::Show`).
                        if self.queue.iter().any(|e| matches!(e, Echo::Minimized(x) if x == id)) {
                            self.user_minimized.remove(id);
                        }
                        o.minimized = false;
                        self.queue.push_back(Echo::Restored(*id));
                    }
                }
            }
            Effect::Close(id) => {
                if self.os.remove(id).is_some() {
                    self.queue.push_back(Echo::Destroyed(*id));
                }
            }
            Effect::Recheck { window, .. } => {
                if self.os.contains_key(window) {
                    self.queue.push_back(Echo::Recheck(*window));
                }
            }
            Effect::SetAlpha { .. }
            | Effect::SetTitlebar { .. }
            | Effect::SetBorder { .. }
            | Effect::Exec(_)
            | Effect::StateChanged(_)
            | Effect::Stackbars(_) => {}
        }
    }

    /// What the daemon does after the effects of an event (`Manager::apply_effects`): windows
    /// it hid that the window manager no longer keeps hidden, although Tessera did not show
    /// them (the user restored them, their application showed or hid them), are released, and
    /// an unmaximize deferred until they are shown is carried out if they are visible. Windows
    /// parked while hidden (on another virtual desktop) stay listed.
    fn release_hidden(&mut self) {
        if self.exec_hidden.is_empty() {
            return;
        }
        let kept: BTreeSet<WindowId> = self.wm.hidden_windows().collect();
        let released: Vec<WindowId> = self.exec_hidden.iter().filter(|id| !kept.contains(id)).copied().collect();
        for id in released {
            let Some(o) = self.os.get(&id) else {
                self.exec_hidden.remove(&id);
                self.deferred_unmaximize.remove(&id);
                continue;
            };
            let parked_hidden = self.wm.is_managed(id)
                && o.info.flags.cloaked
                && match self.hiding {
                    HidingBehaviour::Hide => !o.visible,
                    HidingBehaviour::Minimize => o.minimized,
                };
            if parked_hidden {
                continue;
            }
            self.exec_hidden.remove(&id);
            if self.deferred_unmaximize.remove(&id) && o.visible {
                trace(&format!("  released {id}: deferred unmaximize"));
                if let Some(o) = self.os.get_mut(&id) {
                    o.info.flags.maximized = false;
                }
                self.queue.push_back(Echo::StateChanged(id));
            }
        }
    }

    /// A new window with the handle of a destroyed one: what the daemon and the application
    /// knew about the old one is gone (the daemon forgets destroyed windows).
    fn forget_executor_state(&mut self, id: WindowId) {
        self.ambiguous_minimized.remove(&id);
        self.exec_hidden.remove(&id);
        self.deferred_unmaximize.remove(&id);
        self.fullscreen_from_maximized.remove(&id);
    }

    /// The application enters or leaves borderless fullscreen. The daemon reports fullscreen
    /// only for windows that are not zoomed (`win/info.rs`): a maximized window leaves the
    /// maximized state first, and returns to it when it leaves fullscreen again (a browser with
    /// F11), after at least [`FULLSCREEN_MIN_MS`].
    fn toggle_fullscreen(&mut self, id: WindowId) {
        if !self.os_visible(id) {
            return;
        }
        let r = self.rect(id);
        let entering = !self.os[&id].info.flags.fullscreen;
        let back = if entering { None } else { self.fullscreen_from_maximized.remove(&id) };
        if let Some(since) = back {
            self.now = self.now.max(since + FULLSCREEN_MIN_MS);
        }
        let maximized = back.map(|_| {
            self.wm
                .monitor_for_rect(&r)
                .or_else(|| self.wm.monitors().iter().position(|m| m.info.primary))
                .or_else(|| (!self.wm.monitors().is_empty()).then_some(0))
                .and_then(|mi| self.wm.monitors().get(mi).map(|m| m.info.rect))
                .unwrap_or(r)
        });
        let now = self.now;
        let o = self.os.get_mut(&id).unwrap();
        if entering {
            if o.info.flags.maximized {
                self.fullscreen_from_maximized.insert(id, now);
            } else {
                self.fullscreen_from_maximized.remove(&id);
            }
            o.info.flags.fullscreen = true;
            o.info.flags.maximized = false;
            // Covers the monitor it is on.
            o.info.rect =
                if o.info.rect.center().x >= 1000 { Rect::new(1000, 0, 1000, 800) } else { Rect::new(0, 0, 1000, 800) };
        } else {
            o.info.flags.fullscreen = false;
            if let Some(m) = maximized {
                o.info.flags.maximized = true;
                o.info.rect = m;
            }
        }
        let info = self.info(id);
        self.event(Event::WindowStateChanged(info));
    }

    fn spawn(&mut self, id: u64, exe: &str) -> WindowId {
        self.spawn_with(id, exe, |_| {})
    }

    fn spawn_with(&mut self, id: u64, exe: &str, f: impl FnOnce(&mut WindowInfo)) -> WindowId {
        let wid = w(id);
        let mut info = WindowInfo {
            id: wid,
            pid: id as u32,
            title: format!("{exe} window {id}"),
            class: "AppClass".into(),
            exe: exe.into(),
            path: format!("C:\\Apps\\{exe}"),
            rect: Rect::new(100, 100, 400, 300),
            flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
            process_started: 0,
        };
        f(&mut info);
        // A reused handle: the notifications about the previous window (its destruction) were
        // generated before the new window existed.
        self.deliver_pending_for(wid);
        self.app_hidden.remove(&wid);
        self.user_minimized.remove(&wid);
        self.forget_executor_state(wid);
        self.os.insert(wid, OsWindow { info: info.clone(), visible: true, minimized: false });
        self.event(Event::WindowShown(self.info(wid)));
        self.foreground = Some(wid);
        self.event(Event::WindowFocused(Some(self.info(wid))));
        wid
    }

    /// Delivers the pending notifications about one window (in order).
    fn deliver_pending_for(&mut self, id: WindowId) {
        let (mine, rest): (VecDeque<Echo>, VecDeque<Echo>) =
            std::mem::take(&mut self.queue).into_iter().partition(|e| e.window() == Some(id));
        self.queue = rest;
        for echo in mine {
            self.deliver(echo);
        }
        let was = self.immediate;
        self.immediate = false;
        self.settle();
        self.immediate = was;
    }

    /// Delivers a notification caused by the user or the application. Notifications about one
    /// window arrive in the order they happened (its thread generates them), so while echoes of
    /// our own requests for the same window are still pending, this one queues behind them.
    fn notify(&mut self, echo: Echo) {
        if !self.immediate && echo.window().is_some() && self.queue.iter().any(|e| e.window() == echo.window()) {
            self.queue.push_back(echo);
            return;
        }
        self.deliver(echo);
        self.settle();
    }

    /// The user closes a window.
    fn destroy(&mut self, id: WindowId) {
        self.os.remove(&id);
        self.app_hidden.remove(&id);
        self.user_minimized.remove(&id);
        self.event(Event::WindowDestroyed(id));
    }

    /// The application hides its own window (e.g. closes to the tray).
    fn app_hide(&mut self, id: WindowId) {
        if let Some(o) = self.os.get_mut(&id) {
            o.visible = false;
        }
        if !self.immediate && self.queue.iter().any(|e| e.window() == Some(id)) {
            // The notification queues behind others of the window (see `notify`).
            self.ambiguous_app_hidden.insert(id);
        }
        self.app_hidden.insert(id);
        self.notify(Echo::Hidden(id));
    }

    /// The user clicks a window.
    fn click(&mut self, id: WindowId) {
        if self.os.get(&id).is_some_and(|o| o.visible && !o.minimized) {
            self.foreground = Some(id);
            self.notify(Echo::Focused(Some(id)));
        }
    }

    fn user_minimize(&mut self, id: WindowId) {
        if let Some(o) = self.os.get_mut(&id) {
            o.minimized = true;
        }
        // With minimize-hiding, a user minimize while notifications about the window are still
        // pending (e.g. right after restoring it from Tessera's minimize) cannot be told apart
        // from Tessera's own minimize (documented limitation; hide-hiding has no such race).
        let ambiguous = self.hiding == HidingBehaviour::Minimize && self.queue.iter().any(|e| e.window() == Some(id));
        if ambiguous {
            self.ambiguous_minimized.insert(id);
        } else {
            self.user_minimized.insert(id);
        }
        self.notify(Echo::Minimized(id));
    }

    fn user_restore(&mut self, id: WindowId) {
        if let Some(o) = self.os.get_mut(&id) {
            o.minimized = false;
        }
        self.user_minimized.remove(&id);
        self.notify(Echo::Restored(id));
        self.click(id);
    }

    fn rect(&self, id: WindowId) -> Rect {
        self.os[&id].info.rect
    }

    fn os_visible(&self, id: WindowId) -> bool {
        self.os.get(&id).is_some_and(|o| o.visible && !o.minimized)
    }

    fn focused(&self) -> Option<WindowId> {
        self.wm.focused_window()
    }

    fn workspace_of(&self, id: WindowId) -> Option<(usize, usize)> {
        self.wm.locate(id).and_then(|l| l.workspace())
    }

    /// The simulated OS matches what the window manager wants for every managed window.
    fn assert_consistent(&self) {
        for id in self.wm.managed_windows() {
            let Some(o) = self.os.get(&id) else { continue };
            if self.wm.windows.get(&id).is_some_and(|m| m.minimized.is_some() || m.parked.is_some()) {
                continue;
            }
            let desired = self.wm.is_desired_visible(id);
            let actual = o.visible && !o.minimized;
            assert_eq!(desired, actual, "visibility of {id} (desired {desired}, os {actual})");
        }
    }

    /// No window is lost: a hidden window that its application did not hide was hidden by
    /// Tessera and must still be managed (otherwise nothing would ever show it again).
    fn assert_no_lost_windows(&self) {
        for (id, o) in &self.os {
            if !o.visible && !self.app_hidden.contains(id) {
                assert!(self.wm.is_managed(*id), "window {id} is hidden but no longer managed (lost)");
                assert!(
                    self.wm.windows.get(id).is_none_or(|m| m.minimized.is_none()),
                    "window {id} is hidden but tracked as minimized by the user (unreachable)"
                );
            }
        }
    }

    /// The user's intent is respected: a window the user minimized stays minimized until the
    /// user restores it.
    fn assert_user_intent(&self) {
        for id in &self.user_minimized {
            if let Some(o) = self.os.get(id) {
                assert!(o.minimized, "the user minimized {id}, but it was restored");
            }
        }
    }
}

// --------------------------------------------------------------------------------------------
// Basic tiling
// --------------------------------------------------------------------------------------------

#[test]
fn windows_are_tiled_bsp() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 500, 800));
    assert_eq!(h.rect(b), Rect::new(500, 0, 500, 400));
    assert_eq!(h.rect(c), Rect::new(500, 400, 500, 400));
    assert_eq!(h.focused(), Some(c));
    h.assert_consistent();
}

#[test]
fn paddings_are_applied_and_scaled() {
    let mut s = settings();
    s.layout.container_padding = 5;
    s.layout.workspace_padding = 10;
    let mut m = monitor("A", 0, 1000, 800);
    m.dpi = 192;
    let mut h = Harness::new(s, vec![m]);
    let a = h.spawn(1, "a.exe");
    // workspace padding 20 (scaled), container padding 10 (scaled)
    assert_eq!(h.rect(a), Rect::new(30, 30, 940, 740));
}

#[test]
fn smart_gaps_remove_padding_for_single_window() {
    let mut s = settings();
    s.layout.container_padding = 5;
    s.layout.workspace_padding = 10;
    s.layout.smart_gaps = true;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    h.spawn(2, "b.exe");
    assert_eq!(h.rect(a), Rect::new(15, 15, 480, 770));
}

#[test]
fn ineligible_windows_are_ignored() {
    let mut h = Harness::single();
    let tool = h.spawn_with(1, "tool.exe", |i| i.flags.tool_window = true);
    let untitled = h.spawn_with(2, "x.exe", |i| i.title.clear());
    let dialog = h.spawn_with(3, "d.exe", |i| i.class = "#32770".into());
    assert!(!h.wm.is_managed(tool));
    assert!(!h.wm.is_managed(untitled));
    assert!(matches!(h.wm.locate(dialog), Some(Location::Floating { .. })));
}

#[test]
fn closing_focused_window_focuses_neighbor_on_same_workspace() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.destroy(b);
    assert_eq!(h.focused(), Some(a));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    assert_eq!(h.foreground, Some(a));
}

// --------------------------------------------------------------------------------------------
// Workspaces and the self-caused event filter
// --------------------------------------------------------------------------------------------

#[test]
fn workspace_switch_hides_and_shows() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os_visible(a));
    assert!(h.wm.is_managed(a), "our own hide must not unmanage the window");
    let b = h.spawn(2, "b.exe");
    assert_eq!(h.workspace_of(b), Some((0, 1)));
    h.cmd("focus-workspace 0").unwrap();
    assert!(h.os_visible(a));
    assert!(!h.os_visible(b));
    assert_eq!(h.foreground, Some(a));
    h.assert_consistent();
}

#[test]
fn rapid_switching_with_delayed_events_keeps_windows() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.immediate = false;
    for i in 0..10 {
        h.cmd(&format!("focus-workspace {}", i % 2)).unwrap();
    }
    h.cmd("focus-workspace 0").unwrap();
    h.flush();
    assert!(h.wm.is_managed(a) && h.wm.is_managed(b));
    assert!(h.os_visible(a) && h.os_visible(b));
    h.assert_consistent();
}

#[test]
fn delayed_events_with_minimize_hiding() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.immediate = false;
    h.cmd("focus-workspace 1").unwrap();
    h.cmd("focus-workspace 0").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    h.flush();
    assert!(h.wm.is_managed(a));
    assert!(!h.os_visible(a));
    assert_eq!(h.workspace_of(a), Some((0, 0)), "our own minimize must not be treated as a user minimize");
    h.cmd("focus-workspace 0").unwrap();
    assert!(h.os_visible(a));
    h.assert_consistent();
}

#[test]
fn app_hiding_its_window_unmanages_it() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.app_hide(b);
    assert!(!h.wm.is_managed(b));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    // The app shows the window again (restored from tray): managed again.
    h.os.get_mut(&b).unwrap().visible = true;
    let info = h.info(b);
    h.event(Event::WindowShown(info));
    assert!(h.wm.is_managed(b));
}

#[test]
fn self_activation_switches_workspace() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    // The app brings its hidden window back (e.g. a notification click).
    h.os.get_mut(&a).unwrap().visible = true;
    let info = h.info(a);
    h.event(Event::WindowShown(info));
    h.click(a);
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0);
    h.assert_consistent();
}

#[test]
fn self_activation_without_follow_rehides() {
    let mut s = settings();
    s.general.follow_activation = false;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    h.os.get_mut(&a).unwrap().visible = true;
    let info = h.info(a);
    h.event(Event::WindowShown(info));
    assert_eq!(h.wm.monitors()[0].focused_workspace, 1);
    assert!(!h.os_visible(a));
    assert!(h.wm.is_managed(a));
}

#[test]
fn move_and_send_to_workspace() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("send-to-workspace 2").unwrap();
    assert_eq!(h.workspace_of(b), Some((0, 2)));
    assert!(!h.os_visible(b));
    assert_eq!(h.focused(), Some(a));
    h.click(a);
    h.cmd("move-to-workspace 3").unwrap();
    assert_eq!(h.workspace_of(a), Some((0, 3)));
    assert_eq!(h.wm.monitors()[0].focused_workspace, 3);
    assert!(h.os_visible(a));
    h.cmd("focus-last-workspace").unwrap();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0);
    h.cmd("focus-named-workspace 3").unwrap();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 2);
    assert!(h.cmd("focus-workspace 99").is_err());
    h.assert_consistent();
}

#[test]
fn back_and_forth() {
    let mut s = settings();
    s.general.workspace_back_and_forth = true;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.cmd("focus-workspace 2").unwrap();
    h.cmd("focus-workspace 2").unwrap();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0);
}

// --------------------------------------------------------------------------------------------
// Navigation, stacks, layouts
// --------------------------------------------------------------------------------------------

#[test]
fn directional_focus_and_move() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.cmd("focus left").unwrap();
    assert_eq!(h.focused(), Some(a));
    assert_eq!(h.foreground, Some(a));
    h.cmd("focus right").unwrap();
    assert_eq!(h.focused(), Some(b), "right of a is the top-right window");
    h.cmd("focus down").unwrap();
    assert_eq!(h.focused(), Some(c));
    h.cmd("move left").unwrap();
    assert_eq!(h.rect(c), Rect::new(0, 0, 500, 800));
    assert_eq!(h.rect(a), Rect::new(500, 400, 500, 400));
    h.cmd("cycle-focus next").unwrap();
    assert_eq!(h.focused(), Some(b));
    h.cmd("promote").unwrap();
    assert_eq!(h.rect(b), Rect::new(0, 0, 500, 800));
    h.assert_consistent();
}

#[test]
fn focus_crosses_monitors() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(2, "b.exe");
    assert_eq!(h.workspace_of(b), Some((1, 0)));
    assert_eq!(h.rect(b), Rect::new(1000, 0, 1000, 800));
    h.cmd("focus left").unwrap();
    assert_eq!(h.focused(), Some(a));
    assert_eq!(h.wm.focused_monitor_index(), 0);
    h.cmd("focus right").unwrap();
    assert_eq!(h.focused(), Some(b));
}

#[test]
fn move_crosses_monitors_insert_and_swap() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    let a2 = h.spawn(2, "a2.exe");
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(3, "b.exe");
    h.click(a2);
    h.cmd("move right").unwrap();
    assert_eq!(h.workspace_of(a2), Some((1, 0)));
    assert_eq!(h.rect(a2), Rect::new(1000, 0, 500, 800), "inserted at the near edge");
    assert_eq!(h.rect(b), Rect::new(1500, 0, 500, 800));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    assert_eq!(h.focused(), Some(a2));

    h.cmd("toggle-cross-monitor-move-behaviour").unwrap();
    h.cmd("move left").unwrap();
    // a2 is the left container of monitor 1; moving left swaps it with a.
    h.cmd("move left").unwrap();
    assert_eq!(h.workspace_of(a2), Some((0, 0)));
    assert_eq!(h.workspace_of(a), Some((1, 0)));
    h.assert_consistent();
}

#[test]
fn stacks() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("stack left").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 1);
    assert!(h.os_visible(b) && !h.os_visible(a), "only the focused stack window is visible");
    assert_eq!(h.rect(b), Rect::new(0, 28, 1000, 772), "the stackbar takes the top of the container");
    h.cmd("cycle-stack next").unwrap();
    assert!(h.os_visible(a) && !h.os_visible(b));
    assert_eq!(h.focused(), Some(a));
    h.cmd("unstack").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 2);
    assert!(h.os_visible(a) && h.os_visible(b));
    h.cmd("stack-all").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 1);
    h.cmd("unstack-all").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 2);
    h.assert_consistent();
}

#[test]
fn stackbars_follow_stacks_titles_and_focus() {
    use crate::settings::StackbarMode;
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    assert!(h.wm.stackbars().is_empty(), "single windows have no stackbar in on-stack mode");
    h.cmd("stack left").unwrap();
    let bars = h.wm.stackbars().to_vec();
    assert_eq!(bars.len(), 1);
    let bar = &bars[0];
    assert_eq!(bar.tabs.iter().map(|t| t.window).collect::<Vec<_>>().len(), 2);
    assert!(bar.tabs.iter().any(|t| t.window == c));
    assert_eq!(bar.tabs[bar.focused].window, c);
    assert!(bar.active);
    assert_eq!(bar.rect.height, 28);
    assert_eq!(bar.rect.y + bar.rect.height, h.rect(c).y, "the bar sits directly above the window");

    // Title changes update the tab.
    let mut info = h.info(c);
    info.title = "renamed".into();
    h.os.get_mut(&c).unwrap().info.title = "renamed".into();
    h.event(Event::WindowTitleChanged(info));
    assert!(h.wm.stackbars()[0].tabs.iter().any(|t| t.title == "renamed"));

    // Focusing the other container deactivates the bar.
    h.cmd("cycle-focus next").unwrap();
    assert!(!h.wm.stackbars()[0].active);
    assert!(h.focused() == Some(a) || h.focused() == Some(b));

    // Pausing hides the bars, resuming brings them back.
    h.cmd("toggle-pause").unwrap();
    assert!(h.wm.stackbars().is_empty());
    h.cmd("toggle-pause").unwrap();
    assert_eq!(h.wm.stackbars().len(), 1);

    // "never" mode gives the full container to the window.
    let mut s = settings();
    s.stackbar.mode = StackbarMode::Never;
    h.wm.update_settings(s, h.now).unwrap();
    h.settle();
    assert!(h.wm.stackbars().is_empty());
    let r = h.rect(h.wm.focused_window().unwrap());
    assert_eq!(r.y, 0);

    // "always" mode draws bars on single windows too.
    let mut s = settings();
    s.stackbar.mode = StackbarMode::Always;
    h.wm.update_settings(s, h.now).unwrap();
    h.settle();
    assert_eq!(h.wm.stackbars().len(), 2);

    let effects = h.wm.shutdown_effects();
    assert!(effects.contains(&Effect::Stackbars(Vec::new())));
    assert!(h.wm.stackbars().is_empty());
    h.assert_consistent();
}

#[test]
fn activate_window_switches_workspace_and_stack() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("stack left").unwrap();
    h.cmd("send-to-workspace 1").unwrap();
    assert!(!h.os_visible(a) && !h.os_visible(b));
    h.tick();
    let now = h.now;
    h.wm.activate_window(a, now).unwrap();
    h.settle();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 1);
    assert!(h.os_visible(a) && !h.os_visible(b));
    assert_eq!(h.focused(), Some(a));
    assert!(h.wm.activate_window(WindowId(99), now).is_err());
    h.assert_consistent();
}

#[test]
fn monocle_and_layout_changes() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("toggle-monocle").unwrap();
    assert_eq!(h.rect(b), Rect::new(0, 0, 1000, 800));
    assert!(!h.os_visible(a));
    h.cmd("cycle-focus next").unwrap();
    assert!(h.os_visible(a) && !h.os_visible(b));
    h.cmd("toggle-monocle").unwrap();
    assert!(h.os_visible(a) && h.os_visible(b));
    h.cmd("change-layout rows").unwrap();
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 400));
    h.cmd("flip-layout vertical").unwrap();
    assert_eq!(h.rect(a), Rect::new(0, 400, 1000, 400));
    h.cmd("cycle-layout next").unwrap();
    assert_eq!(h.wm.query("focused-workspace-layout").unwrap(), "vertical-stack");
    assert!(h.cmd("change-layout custom:missing").is_err());
    h.assert_consistent();
}

/// Custom layouts of rows (a monitor in portrait orientation): placement, focus and move up and
/// down, resizing the row heights, monocle and stacks.
#[test]
fn custom_rows_layout() {
    let mut s = settings();
    s.layouts.insert("tall".into(), tall_layout());
    s.layout.default = Layout::Custom("tall".into());
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 1600)]);
    let a = h.spawn(1, "a.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 1600));
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    let d = h.spawn(4, "d.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800), "primary row on top");
    assert_eq!(h.rect(b), Rect::new(0, 800, 500, 400), "secondary row: side by side");
    assert_eq!(h.rect(c), Rect::new(500, 800, 500, 400));
    assert_eq!(h.rect(d), Rect::new(0, 1200, 1000, 400), "tertiary row at the bottom");

    // Focus and move up, down, left and right.
    h.click(c);
    h.cmd("focus up").unwrap();
    assert_eq!(h.focused(), Some(a));
    h.click(b);
    h.cmd("focus right").unwrap();
    assert_eq!(h.focused(), Some(c));
    h.cmd("focus down").unwrap();
    assert_eq!(h.focused(), Some(d));
    h.click(b);
    h.cmd("move right").unwrap();
    assert_eq!(h.rect(b), Rect::new(500, 800, 500, 400));
    assert_eq!(h.rect(c), Rect::new(0, 800, 500, 400));
    h.click(c);
    h.cmd("move up").unwrap();
    assert_eq!(h.rect(c), Rect::new(0, 0, 1000, 800));
    assert_eq!(h.rect(a), Rect::new(0, 800, 500, 400));

    // Resizing changes the heights of the rows and the widths inside a row.
    h.cmd("resize-edge down increase").unwrap();
    assert_eq!(h.rect(c), Rect::new(0, 0, 1000, 850));
    assert_eq!(h.rect(a), Rect::new(0, 850, 500, 350));
    assert_eq!(h.rect(d), Rect::new(0, 1200, 1000, 400), "the third row keeps its height");
    h.cmd("resize-axis vertical decrease").unwrap();
    assert_eq!(h.rect(c).height, 825, "the top edge of the work area does not move");
    h.click(a);
    h.cmd("resize-edge right increase").unwrap();
    assert_eq!(h.rect(a).width, 550);
    assert_eq!(h.rect(b), Rect::new(550, 825, 450, 375));
    h.cmd("balance").unwrap();
    assert_eq!(h.rect(c), Rect::new(0, 0, 1000, 800));
    assert_eq!(h.rect(a), Rect::new(0, 800, 500, 400));

    // Monocle and stacks.
    h.cmd("toggle-monocle").unwrap();
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 1600));
    assert!(!h.os_visible(c) && !h.os_visible(d));
    h.cmd("toggle-monocle").unwrap();
    assert!(h.os_visible(c) && h.os_visible(d));
    assert_eq!(h.rect(a), Rect::new(0, 800, 500, 400));
    h.click(d);
    h.cmd("stack up").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 3);
    h.cmd("unstack").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 4);
    h.cmd("stack-all").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 1);
    let shown = h.focused().unwrap();
    assert_eq!(h.rect(shown), Rect::new(0, 28, 1000, 1572), "one stack fills the monitor");
    h.cmd("unstack-all").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 4);
    h.assert_consistent();
}

#[test]
fn resize_commands_and_balance() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.cmd("resize-edge right increase").unwrap();
    assert_eq!(h.rect(a).width, 550);
    h.cmd("resize-axis horizontal decrease").unwrap();
    assert_eq!(h.rect(a).width, 525);
    h.cmd("balance").unwrap();
    assert_eq!(h.rect(a).width, 500);
}

#[test]
fn drag_resize_and_swap() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    // The user drags a's right edge to x = 600.
    h.event(Event::MoveResizeStarted(a));
    h.event(Event::MoveResizeEnded { window: a, rect: Rect::new(0, 0, 600, 800), cursor: Point::new(600, 400) });
    assert_eq!(h.rect(a), Rect::new(0, 0, 600, 800));
    assert_eq!(h.rect(b), Rect::new(600, 0, 400, 800));
    // The user drags b onto a.
    h.event(Event::MoveResizeEnded { window: b, rect: Rect::new(50, 20, 400, 800), cursor: Point::new(100, 100) });
    assert_eq!(h.rect(b), Rect::new(0, 0, 600, 800));
    assert_eq!(h.rect(a), Rect::new(600, 0, 400, 800));
    // A drag that ends on the same spot snaps the window back.
    h.event(Event::MoveResizeEnded { window: b, rect: Rect::new(10, 10, 600, 800), cursor: Point::new(100, 100) });
    assert_eq!(h.rect(b), Rect::new(0, 0, 600, 800));
}

#[test]
fn drag_to_other_monitor() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.event(Event::MoveResizeEnded { window: a, rect: Rect::new(1200, 100, 500, 800), cursor: Point::new(1500, 300) });
    assert_eq!(h.workspace_of(a), Some((1, 0)));
    assert_eq!(h.rect(a), Rect::new(1000, 0, 1000, 800));
}

#[test]
fn float_toggle_and_sticky() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("toggle-float").unwrap();
    assert!(matches!(h.wm.locate(b), Some(Location::Floating { .. })));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    let r = h.rect(b);
    assert_eq!(r.center(), Point::new(500, 400), "floated windows are centred");
    h.cmd("toggle-sticky").unwrap();
    assert!(matches!(h.wm.locate(b), Some(Location::Sticky(_))));
    h.cmd("focus-workspace 1").unwrap();
    assert!(h.os_visible(b), "sticky windows stay visible");
    assert!(!h.os_visible(a));
    h.cmd("focus-workspace 0").unwrap();
    h.click(b);
    h.cmd("toggle-sticky").unwrap();
    h.cmd("toggle-float").unwrap();
    assert!(matches!(h.wm.locate(b), Some(Location::Tiled { .. })));
    h.assert_consistent();
}

#[test]
fn scratchpad() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("send-to-scratchpad").unwrap();
    assert!(!h.os_visible(term));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    assert_eq!(h.rect(term), Rect::new(200, 160, 600, 480));
    assert_eq!(h.foreground, Some(term));
    h.cmd("toggle-scratchpad").unwrap();
    assert!(!h.os_visible(term));
    assert_eq!(h.foreground, Some(a));
    h.assert_consistent();
}

#[test]
fn maximize_toggle() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.tick();
    h.wm.execute(&Command::ToggleMaximize, h.now).unwrap();
    let effects = h.wm.take_effects();
    assert!(effects.contains(&Effect::Maximize(a)));
    h.cmd("toggle-maximize").unwrap();
}

#[test]
fn user_minimize_and_restore() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.user_minimize(b);
    assert!(h.wm.is_managed(b));
    assert_eq!(h.wm.locate(b), None);
    assert_eq!(h.rect(c), Rect::new(500, 0, 500, 800));
    h.cmd("focus-workspace 1").unwrap();
    h.user_restore(b);
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0, "restoring follows the window");
    assert_eq!(h.wm.locate(b), Some(Location::Tiled { monitor: 0, workspace: 0, container: 1, index: 0 }));
    assert!(h.os_visible(a) && h.os_visible(b) && h.os_visible(c));
    h.assert_consistent();
}

#[test]
fn focus_app_switches_workspace() {
    let mut h = Harness::single();
    let ff = h.spawn(1, "firefox.exe");
    h.cmd("focus-workspace 1").unwrap();
    h.spawn(2, "b.exe");
    h.cmd("focus-app firefox").unwrap();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0);
    assert_eq!(h.foreground, Some(ff));
    assert!(h.cmd("focus-app nope.exe").is_err());
}

#[test]
fn focus_window_switches_workspace_restores_and_shows_the_scratchpad() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    let c = h.spawn(3, "c.exe");
    // The second window of the same program on another workspace, by handle (hex and decimal).
    h.cmd(&format!("focus-window {b}")).unwrap();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0);
    assert_eq!(h.foreground, Some(b));
    assert!(h.os_visible(a) && h.os_visible(b) && !h.os_visible(c));
    h.cmd(&format!("focus-window {}", c.0)).unwrap();
    assert_eq!((h.wm.monitors()[0].focused_workspace, h.foreground), (1, Some(c)));
    // A minimized window is restored to its place.
    h.user_minimize(c);
    h.cmd(&format!("focus-window {c}")).unwrap();
    assert!(h.os_visible(c));
    assert_eq!(h.wm.locate(c), Some(Location::Tiled { monitor: 0, workspace: 1, container: 0, index: 0 }));
    // A window in the scratchpad is shown.
    h.cmd(&format!("focus-window {a}")).unwrap();
    h.cmd("send-to-scratchpad").unwrap();
    assert!(!h.os_visible(a));
    h.cmd(&format!("focus-window {a}")).unwrap();
    assert!(h.os_visible(a));
    assert_eq!(h.foreground, Some(a));
    assert!(h.cmd("focus-window 0x999").is_err(), "unmanaged");
    assert!(Command::parse("focus-window 0").is_err() && Command::parse("focus-window x").is_err());
    h.assert_consistent();
}

#[test]
fn unmanage_and_manage() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("unmanage").unwrap();
    assert!(!h.wm.is_managed(b));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    // Focus/show events do not re-manage it.
    h.click(b);
    assert!(!h.wm.is_managed(b));
    h.cmd("manage").unwrap();
    assert!(h.wm.is_managed(b));
    assert_eq!(h.rect(b), Rect::new(500, 0, 500, 800));
}

#[test]
fn pause_stops_layout_changes() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-pause").unwrap();
    h.spawn(2, "b.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    h.cmd("toggle-pause").unwrap();
    assert_eq!(h.rect(a), Rect::new(0, 0, 500, 800));
}

#[test]
fn transparency_and_borders() {
    let mut s = settings();
    s.transparency.enabled = true;
    s.transparency.alpha = 200;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    assert_eq!(h.wm.alpha_state.get(&a), Some(&200));
    assert_eq!(h.wm.alpha_state.get(&b), None);
    assert_eq!(h.wm.border_state.get(&b), Some(&crate::event::BorderKind::Single));
    assert_eq!(h.wm.border_state.get(&a), Some(&crate::event::BorderKind::Unfocused));
    h.click(a);
    assert_eq!(h.wm.alpha_state.get(&b), Some(&200));
    assert_eq!(h.wm.alpha_state.get(&a), None);
    let shutdown = h.wm.shutdown_effects();
    assert!(shutdown.contains(&Effect::SetAlpha { window: b, alpha: None }));
    assert!(shutdown.contains(&Effect::SetBorder { window: a, kind: None }));
}

#[test]
fn focus_follows_mouse() {
    let mut s = settings();
    s.general.focus_follows_mouse = true;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.event(Event::MouseEnteredWindow(a));
    assert_eq!(h.foreground, Some(a));
    h.cmd("toggle-focus-follows-mouse").unwrap();
    h.event(Event::MouseEnteredWindow(w(2)));
    assert_eq!(h.foreground, Some(a));
}

#[test]
fn append_behaviour_stacks_new_windows() {
    let mut s = settings();
    s.general.new_window = crate::settings::NewWindowBehaviour::Append;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 1);
}

// --------------------------------------------------------------------------------------------
// Rules ("fixed places")
// --------------------------------------------------------------------------------------------

fn rule_settings() -> WmSettings {
    let mut s = settings();
    s.monitors = vec![
        MonitorSettings {
            name: Some("main".into()),
            workspaces: vec![WorkspaceSettings::named("code"), WorkspaceSettings::named("web")],
            ..MonitorSettings::default()
        },
        MonitorSettings {
            name: Some("side".into()),
            workspaces: vec![WorkspaceSettings::named("chat"), WorkspaceSettings::named("music")],
            ..MonitorSettings::default()
        },
    ];
    s.rules = vec![
        Rule {
            exe: Some(Matcher::Equals("spotify.exe".into())),
            workspace: Some(WorkspaceRef::Name("music".into())),
            ..Rule::default()
        },
        Rule {
            exe: Some(Matcher::Equals("browser.exe".into())),
            workspace: Some(WorkspaceRef::Name("web".into())),
            slot: Some(0),
            follow: Some(true),
            ..Rule::default()
        },
        Rule {
            exe: Some(Matcher::Equals("calc.exe".into())),
            geometry: Some(Geometry {
                x: Some(Length::Px(10)),
                y: Some(Length::Px(20)),
                width: Length::Percent(50.0),
                height: Length::Px(300),
            }),
            monitor: Some(crate::rules::MonitorRef::Name("side".into())),
            ..Rule::default()
        },
        Rule { exe: Some(Matcher::Equals("ignored.exe".into())), action: Some(RuleAction::Ignore), ..Rule::default() },
    ];
    s
}

#[test]
fn rules_place_windows() {
    let mut h = Harness::new(rule_settings(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let editor = h.spawn(1, "editor.exe");
    let spotify = h.spawn(2, "Spotify.exe");
    assert_eq!(h.workspace_of(spotify), Some((1, 1)));
    assert!(!h.os_visible(spotify), "placed on an inactive workspace");
    assert_eq!(h.focused(), Some(editor), "no follow: focus stays");
    let other = h.spawn(3, "other.exe");
    h.cmd("move-to-named-workspace web").unwrap();
    assert_eq!(h.workspace_of(other), Some((0, 1)));
    h.cmd("focus-workspace 0").unwrap();
    let browser = h.spawn(4, "browser.exe");
    assert_eq!(h.workspace_of(browser), Some((0, 1)));
    assert_eq!(h.wm.monitors()[0].focused_workspace, 1, "follow = true switches workspace");
    assert_eq!(h.rect(browser), Rect::new(0, 0, 500, 800), "slot 0 = main position");
    let calc = h.spawn(5, "calc.exe");
    assert!(matches!(h.wm.locate(calc), Some(Location::Floating { monitor: 1, .. })));
    assert_eq!(h.rect(calc), Rect::new(1010, 20, 500, 300));
    let ignored = h.spawn(6, "ignored.exe");
    assert!(!h.wm.is_managed(ignored));
    h.assert_consistent();
}

#[test]
fn always_enforced_rules_follow_title_changes() {
    let mut s = rule_settings();
    s.rules.push(Rule {
        title: Some(Matcher::Pattern(crate::rules::Pattern { contains: Some("meeting".into()), ..Default::default() })),
        workspace: Some(WorkspaceRef::Name("chat".into())),
        enforce: crate::rules::Enforce::Always,
        ..Rule::default()
    });
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let teams = h.spawn(1, "teams.exe");
    assert_eq!(h.workspace_of(teams), Some((0, 0)));
    h.os.get_mut(&teams).unwrap().info.title = "Meeting with Bob".into();
    let info = h.info(teams);
    h.event(Event::WindowTitleChanged(info));
    assert_eq!(h.workspace_of(teams), Some((1, 0)));
}

#[test]
fn slow_start_rechecks() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("slow.exe".into())),
        options: vec![crate::rules::RuleOption::SlowStart],
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let slow = h.spawn(1, "slow.exe");
    assert!(h.wm.is_managed(slow));
}

// --------------------------------------------------------------------------------------------
// Monitors
// --------------------------------------------------------------------------------------------

#[test]
fn monitor_disconnect_and_reconnect_restores_windows() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.cmd("stack left").unwrap();
    h.cmd("focus-workspace 2").unwrap();
    let d = h.spawn(4, "d.exe");
    h.cmd("focus-workspace 0").unwrap();
    // Unplug monitor B.
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    assert_eq!(h.wm.monitors().len(), 1);
    for x in [a, b, c, d] {
        assert!(h.wm.is_managed(x), "{x} must survive the disconnect");
    }
    assert_eq!(h.workspace_of(b), Some((0, 0)), "workspace 0 windows go to workspace 0");
    assert_eq!(h.workspace_of(d), Some((0, 2)));
    assert!(h.os_visible(b) || h.os_visible(c), "the stack is visible on the fallback monitor");
    h.assert_consistent();
    // Plug it back in.
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    assert_eq!(h.workspace_of(b), Some((1, 0)));
    assert_eq!(h.workspace_of(c), Some((1, 0)));
    assert_eq!(h.wm.monitors()[1].workspaces[0].containers().len(), 1, "stack restored");
    assert_eq!(h.workspace_of(d), Some((1, 2)));
    assert_eq!(h.workspace_of(a), Some((0, 0)));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    h.assert_consistent();
}

#[test]
fn moved_windows_are_not_pulled_back() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(2, "b.exe");
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    h.click(b);
    h.cmd("move-to-workspace 1").unwrap();
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    assert_eq!(h.workspace_of(b), Some((0, 1)), "user moved it, so it stays");
}

#[test]
fn empty_monitor_list_is_ignored() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.event(Event::MonitorsChanged(vec![]));
    assert_eq!(h.wm.monitors().len(), 1);
    assert!(h.wm.is_managed(a));
}

#[test]
fn monitor_geometry_change_retiles() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let mut m = monitor("A", 0, 1000, 800);
    m.work_area = Rect::new(0, 40, 1000, 760);
    h.event(Event::MonitorsChanged(vec![m]));
    assert_eq!(h.rect(a), Rect::new(0, 40, 1000, 760));
}

#[test]
fn workspace_to_monitor_operations() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.cmd("move-workspace-to-monitor 1").unwrap();
    assert_eq!(h.workspace_of(a), Some((1, 5)));
    assert_eq!(h.rect(a), Rect::new(1000, 0, 1000, 800));
    // Swapping exchanges the focused workspaces of both monitors.
    h.cmd("swap-workspaces-with-monitor 0").unwrap();
    assert_eq!(h.workspace_of(a), Some((0, 0)));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    h.cmd("swap-workspaces-with-monitor 0").unwrap();
    assert_eq!(h.workspace_of(a), Some((1, 5)));
    assert!(h.cmd("swap-workspaces-with-monitor 7").is_err());
    h.assert_consistent();
}

// --------------------------------------------------------------------------------------------
// Configuration reload and sessions
// --------------------------------------------------------------------------------------------

#[test]
fn reload_keeps_windows_when_workspaces_are_removed() {
    let mut s = settings();
    s.monitors = vec![MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("a"), WorkspaceSettings::named("b"), WorkspaceSettings::named("c")],
        ..MonitorSettings::default()
    }];
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    h.cmd("focus-workspace 2").unwrap();
    let x = h.spawn(1, "x.exe");
    s.monitors[0].workspaces.truncate(1);
    s.monitors[0].workspaces[0].layout = Some(Layout::Columns);
    h.wm.update_settings(s, h.now).unwrap();
    h.settle();
    // The workspace removed from the configuration stays while it has windows (nothing moves
    // windows behind the user's back); empty ones are removed.
    let names: Vec<&str> = h.wm.monitors()[0].workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, vec!["a", "c"]);
    assert_eq!(h.wm.monitors()[0].workspaces[0].layout, Layout::Columns);
    assert_eq!(h.workspace_of(x), Some((0, 1)));
    assert!(h.os_visible(x), "the focused workspace stays focused");
    h.assert_consistent();
    // Once it is empty, the next reload removes it.
    h.destroy(x);
    let mut s = settings();
    s.monitors =
        vec![MonitorSettings { workspaces: vec![WorkspaceSettings::named("a")], ..MonitorSettings::default() }];
    h.wm.update_settings(s, h.now).unwrap();
    h.settle();
    assert_eq!(h.wm.monitors()[0].workspaces.len(), 1);
}

#[test]
fn invalid_reload_keeps_old_settings() {
    let mut h = Harness::single();
    let mut s = settings();
    s.rules = vec![Rule::default()];
    assert!(h.wm.update_settings(s, h.now).is_err());
    h.spawn(1, "a.exe");
}

#[test]
fn session_roundtrip() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("stack left").unwrap();
    h.cmd("change-layout columns").unwrap();
    h.cmd("focus-workspace 3").unwrap();
    let c = h.spawn(3, "c.exe");
    h.cmd("focus-monitor 1").unwrap();
    let d = h.spawn(4, "d.exe");
    h.cmd("send-to-scratchpad").unwrap();
    let session = h.wm.session();
    let json = serde_json::to_string(&session).unwrap();
    let session: SessionState = serde_json::from_str(&json).unwrap();
    assert!(session.hidden.contains(&a) || session.hidden.contains(&b));
    assert!(session.hidden.contains(&d));

    // Restart: a new window manager adopts the same windows.
    let mut h2 = Harness::new(settings(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    h2.os = h.os.clone();
    let alive: BTreeMap<WindowId, WindowInfo> = h2.os.keys().map(|k| (*k, h2.info(*k))).collect();
    let orphans = h2.wm.restore_session(&session, &alive);
    assert!(orphans.is_empty());
    h2.settle();
    assert_eq!(h2.workspace_of(c), Some((0, 3)));
    assert_eq!(h2.wm.monitors()[0].workspaces[0].containers().len(), 1);
    assert_eq!(h2.wm.monitors()[0].workspaces[0].layout, Layout::Columns);
    assert!(matches!(h2.wm.locate(d), Some(Location::Scratchpad(_))));
    assert_eq!(h2.wm.monitors()[0].focused_workspace, 3);
    h2.assert_consistent();
}

#[test]
fn session_ignores_reused_handles_and_reports_orphans() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    let session = h.wm.session();
    assert!(session.hidden.contains(&a));
    // The handle now belongs to a different program: it is neither adopted nor shown.
    let mut h2 = Harness::new(settings(), vec![monitor("Z", 0, 1000, 800)]);
    let mut info = h.info(a);
    info.exe = "other.exe".into();
    let alive = BTreeMap::from([(a, info)]);
    let orphans = h2.wm.restore_session(&session, &alive);
    assert!(!h2.wm.is_managed(a));
    assert!(orphans.is_empty(), "a window of another program is never shown");
    // The same window, but the new configuration ignores it: it must be shown again.
    let mut s = settings();
    s.rules =
        vec![Rule { exe: Some(Matcher::Equals("a.exe".into())), action: Some(RuleAction::Ignore), ..Rule::default() }];
    let mut h3 = Harness::new(s, vec![monitor("Z", 0, 1000, 800)]);
    let alive = BTreeMap::from([(a, h.info(a))]);
    let orphans = h3.wm.restore_session(&session, &alive);
    assert!(!h3.wm.is_managed(a));
    assert_eq!(orphans, vec![a], "a hidden window that cannot be restored must be shown again");
}

#[test]
fn session_restores_windows_of_missing_monitor_to_fallback() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(2, "b.exe");
    let session = h.wm.session();
    let mut h2 = Harness::new(settings(), vec![monitor("A", 0, 1000, 800)]);
    h2.os = h.os.clone();
    let alive: BTreeMap<WindowId, WindowInfo> = h2.os.keys().map(|k| (*k, h2.info(*k))).collect();
    h2.wm.restore_session(&session, &alive);
    h2.settle();
    assert_eq!(h2.workspace_of(b), Some((0, 0)));
    h2.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    assert_eq!(h2.workspace_of(b), Some((1, 0)));
}

#[test]
fn snapshot_and_queries() {
    let mut h = Harness::dual();
    h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    let snap = h.wm.snapshot();
    assert_eq!(snap.monitors.len(), 2);
    assert_eq!(snap.monitors[0].workspaces[0].window_count(), 2);
    assert_eq!(snap.focused_window.as_ref().map(|w| w.exe.as_str()), Some("b.exe"));
    assert_eq!(h.wm.query("monitor-count").unwrap(), "2");
    assert_eq!(h.wm.query("focused-window-exe").unwrap(), "b.exe");
    assert!(h.wm.query("bogus").is_err());
    let json = serde_json::to_string(&snap).unwrap();
    assert!(json.contains("\"b.exe\""));
}

#[test]
fn commands_without_monitors_fail_cleanly() {
    let mut wm = WindowManager::new(settings()).unwrap();
    assert_eq!(wm.execute(&Command::Focus(crate::geometry::Direction::Left), 0), Err(CommandError::NoMonitors));
    assert!(wm.execute(&Command::TogglePause, 0).is_ok());
    assert_eq!(wm.execute(&Command::Stop, 0), Err(CommandError::DaemonCommand("stop")));
    wm.handle_event(Event::WindowShown(WindowInfo { id: w(1), title: "x".into(), ..WindowInfo::default() }), 0);
    assert!(!wm.is_managed(w(1)), "windows are not managed before monitors are known");
    wm.check_invariants().unwrap();
}

// --------------------------------------------------------------------------------------------
// Property test: random sequences of user actions, app behaviour and commands never break the
// invariants, never lose a window and keep the OS consistent with the desired state.
// --------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Op {
    Spawn(u8),
    Destroy(u8),
    AppHide(u8),
    AppShow(u8),
    Click(u8),
    Minimize(u8),
    Restore(u8),
    Drag(u8, i16, i16),
    Cmd(usize),
    Monitors(u8),
    Delay(bool),
    /// The system stalls longer than the expectation TTL.
    TimeJump,
    /// The user drags the right/bottom edge of a window.
    DragResize(u8, i16, i16),
    /// The user drags a window to the other monitor and it rescales itself (DPI change).
    DpiDrag(u8),
    /// A window is shown and activated before the window manager reconciles.
    SpawnBatched(u8),
    /// The application enters or leaves fullscreen (covers its monitor without a frame).
    Fullscreen(u8),
}

const COMMANDS: &[&str] = &[
    "focus left",
    "focus right",
    "focus up",
    "focus down",
    "move left",
    "move right",
    "move up",
    "move down",
    "stack left",
    "stack right",
    "unstack",
    "stack-all",
    "unstack-all",
    "cycle-stack next",
    "cycle-focus previous",
    "cycle-move next",
    "promote",
    "resize-edge right increase",
    "resize-axis vertical decrease",
    "toggle-float",
    "toggle-monocle",
    "toggle-maximize",
    "toggle-tiling",
    "toggle-sticky",
    "focus-workspace 0",
    "focus-workspace 1",
    "focus-workspace 2",
    "move-to-workspace 1",
    "send-to-workspace 2",
    "cycle-workspace next",
    "focus-last-workspace",
    "focus-monitor 0",
    "focus-monitor 1",
    "move-to-monitor 1",
    "send-to-monitor 0",
    "cycle-monitor next",
    "move-workspace-to-monitor 1",
    "swap-workspaces-with-monitor 0",
    "change-layout grid",
    "change-layout scrolling",
    "cycle-layout next",
    "flip-layout horizontal",
    "send-to-scratchpad",
    "toggle-scratchpad",
    "toggle-pause",
    "retile",
    "balance",
    "unmanage",
    "manage",
    "focus-app app3.exe",
    "minimize",
    "close",
    "toggle-cross-monitor-move-behaviour",
    // Appended (indices above are referenced by regression tests).
    "toggle-lock",
    "toggle-workspace-layer",
    "new-workspace",
    "close-workspace",
    "move-to-last-workspace",
    "send-to-last-workspace",
    "change-layout custom:wide",
    "toggle-window-container-behaviour",
    "cycle-move-workspace-to-monitor next",
    "workspace-name 0 0 renamed",
    "container-padding 0 1 4",
    "stack up",
    "stack down",
    "focus-stack-window 0",
    "promote-focus",
    "change-layout ultrawide-vertical-stack",
    "cycle-stack-index next",
    "toggle-float-override",
    "named-workspace-layout 2 grid",
    "named-workspace-tiling 3 disable",
    "float-rule exe app5.exe",
    "workspace-rule exe app6.exe 0 2",
    "initial-named-workspace-rule exe app4.exe 3",
    "clear-all-workspace-rules",
    "global-work-area-offset 0 20 0 0",
    "monitor-work-area-offset 0 0 0 0 30",
    "change-layout custom:tall",
    "resize-edge down increase",
    "resize-edge up decrease",
];

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0u8..12).prop_map(Op::Spawn),
        1 => (0u8..12).prop_map(Op::Destroy),
        1 => (0u8..12).prop_map(Op::AppHide),
        1 => (0u8..12).prop_map(Op::AppShow),
        2 => (0u8..12).prop_map(Op::Click),
        1 => (0u8..12).prop_map(Op::Minimize),
        1 => (0u8..12).prop_map(Op::Restore),
        1 => (0u8..12, -900i16..900, -700i16..700).prop_map(|(w, x, y)| Op::Drag(w, x, y)),
        6 => (0usize..COMMANDS.len()).prop_map(Op::Cmd),
        1 => (0u8..4).prop_map(Op::Monitors),
        1 => any::<bool>().prop_map(Op::Delay),
        1 => Just(Op::TimeJump),
        1 => (0u8..12, -300i16..300, -300i16..300).prop_map(|(w, x, y)| Op::DragResize(w, x, y)),
        1 => (0u8..12).prop_map(Op::DpiDrag),
        1 => (0u8..12).prop_map(Op::SpawnBatched),
        1 => (0u8..12).prop_map(Op::Fullscreen),
    ]
}

/// A custom layout of columns: secondary (25 %), primary (50 %), tertiary.
fn wide_layout() -> crate::layout::CustomLayout {
    use crate::layout::{ColumnKind, ColumnSplit, CustomColumn, CustomLayout};
    let col = |kind, width| CustomColumn { kind, width, capacity: Some(1), split: ColumnSplit::Horizontal };
    CustomLayout::with_columns(vec![
        col(ColumnKind::Secondary, Some(25.0)),
        col(ColumnKind::Primary, Some(50.0)),
        col(ColumnKind::Tertiary, None),
    ])
}

/// A custom layout of rows (the example of the documentation): primary (50 %), a secondary row
/// of two containers side by side (25 %), tertiary.
fn tall_layout() -> crate::layout::CustomLayout {
    use crate::layout::{ColumnKind, ColumnSplit, CustomLayout, CustomRow};
    let row = |kind, height, capacity| CustomRow { kind, height, capacity, split: ColumnSplit::Vertical };
    CustomLayout::with_rows(vec![
        row(ColumnKind::Primary, Some(50.0), None),
        row(ColumnKind::Secondary, Some(25.0), Some(2)),
        row(ColumnKind::Tertiary, None, None),
    ])
}

fn property_settings(hiding: HidingBehaviour) -> WmSettings {
    let mut s = settings();
    s.general.window_hiding = hiding;
    s.general.default_workspaces = vec!["1".into(), "2".into(), "3".into()];
    s.layouts.insert("wide".into(), wide_layout());
    s.layouts.insert("tall".into(), tall_layout());
    s.rules = vec![
        Rule {
            exe: Some(Matcher::Equals("app7.exe".into())),
            workspace: Some(WorkspaceRef::Name("2".into())),
            slot: Some(0),
            ..Rule::default()
        },
        Rule {
            exe: Some(Matcher::Equals("app8.exe".into())),
            geometry: Some(Geometry { x: None, y: None, width: Length::Percent(50.0), height: Length::Px(300) }),
            ..Rule::default()
        },
        Rule {
            exe: Some(Matcher::Equals("app9.exe".into())),
            options: vec![crate::rules::RuleOption::SlowStart],
            ..Rule::default()
        },
        Rule {
            exe: Some(Matcher::Equals("app10.exe".into())),
            workspace: Some(WorkspaceRef::Index(1)),
            monitor: Some(crate::rules::MonitorRef::Index(1)),
            follow: Some(true),
            ..Rule::default()
        },
    ];
    s
}

fn run_ops(hiding: HidingBehaviour, ops: &[Op]) {
    let s = property_settings(hiding);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    for op in ops {
        match op {
            Op::Spawn(n) => {
                let id = w(u64::from(*n) + 1);
                if !h.os.contains_key(&id) {
                    h.spawn(u64::from(*n) + 1, &format!("app{n}.exe"));
                }
            }
            Op::Destroy(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.contains_key(&id) {
                    h.destroy(id);
                }
            }
            Op::AppHide(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| o.visible) {
                    h.app_hide(id);
                }
            }
            Op::AppShow(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| !o.visible) {
                    h.os.get_mut(&id).unwrap().visible = true;
                    h.app_hidden.remove(&id);
                    h.notify(Echo::Shown(id));
                }
            }
            Op::Click(n) => h.click(w(u64::from(*n) + 1)),
            Op::Minimize(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| o.visible && !o.minimized) {
                    h.user_minimize(id);
                }
            }
            Op::Restore(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| o.minimized) {
                    h.user_restore(id);
                }
            }
            Op::Drag(n, dx, dy) => {
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) {
                    let r = h.rect(id);
                    let moved = Rect::new(r.x + i32::from(*dx), r.y + i32::from(*dy), r.width, r.height);
                    h.event(Event::MoveResizeStarted(id));
                    h.event(Event::MoveResizeEnded { window: id, rect: moved, cursor: moved.center() });
                }
            }
            Op::Cmd(i) => {
                if COMMANDS[*i].starts_with("focus-app") {
                    // Explicitly brings an application back, even from the minimized state.
                    h.user_minimized.clear();
                }
                let _ = h.cmd(COMMANDS[*i]);
            }
            Op::Monitors(k) => {
                let list = match k {
                    0 => vec![monitor("A", 0, 1000, 800)],
                    1 => vec![monitor("B", 1000, 1000, 800)],
                    2 => vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)],
                    _ => {
                        vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800), monitor("C", -1280, 1280, 1024)]
                    }
                };
                h.event(Event::MonitorsChanged(list));
            }
            Op::Delay(immediate) => {
                if *immediate {
                    h.flush();
                }
                h.immediate = *immediate;
            }
            Op::TimeJump => h.now += 3_000,
            Op::DragResize(n, dw, dh) => {
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) {
                    let r = h.rect(id);
                    let resized =
                        Rect::new(r.x, r.y, (r.width + i32::from(*dw)).max(50), (r.height + i32::from(*dh)).max(50));
                    h.event(Event::MoveResizeStarted(id));
                    h.event(Event::MoveResizeEnded {
                        window: id,
                        rect: resized,
                        cursor: Point::new(resized.right(), resized.bottom()),
                    });
                }
            }
            Op::DpiDrag(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) {
                    let r = h.rect(id);
                    let target = if r.x >= 1000 { Point::new(300, 300) } else { Point::new(1300, 300) };
                    // Dropped on the other monitor, rescaled by 125%.
                    let moved = Rect::new(target.x - 100, target.y - 50, r.width * 5 / 4, r.height * 5 / 4);
                    h.event(Event::MoveResizeStarted(id));
                    h.event(Event::MoveResizeEnded { window: id, rect: moved, cursor: target });
                }
            }
            Op::Fullscreen(n) => h.toggle_fullscreen(w(u64::from(*n) + 1)),
            Op::SpawnBatched(n) => {
                let id = w(u64::from(*n) + 1);
                if !h.os.contains_key(&id) {
                    // A reused handle: the previous window's notifications come first.
                    h.deliver_pending_for(id);
                    h.app_hidden.remove(&id);
                    h.user_minimized.remove(&id);
                    h.forget_executor_state(id);
                }
                if let std::collections::btree_map::Entry::Vacant(e) = h.os.entry(id) {
                    let exe = format!("app{n}.exe");
                    let info = WindowInfo {
                        id,
                        title: format!("{exe} batched"),
                        class: "AppClass".into(),
                        exe,
                        rect: Rect::new(100, 100, 400, 300),
                        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
                        ..WindowInfo::default()
                    };
                    e.insert(OsWindow { info, visible: true, minimized: false });
                    h.foreground = Some(id);
                    h.tick();
                    let shown = h.info(id);
                    h.wm.handle_event(Event::WindowShown(shown), h.now);
                    let focused = h.info(id);
                    h.wm.handle_event(Event::WindowFocused(Some(focused)), h.now);
                    h.settle();
                }
            }
        }
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        if h.immediate {
            h.assert_no_lost_windows();
            h.assert_user_intent();
            if !h.wm.is_paused() {
                h.assert_consistent();
            }
        }
    }
    h.flush();
    // Make sure the paused state does not hide inconsistencies.
    if h.wm.is_paused() {
        let _ = h.cmd("toggle-pause");
    }
    h.flush();
    h.assert_consistent();
    h.assert_no_lost_windows();
    h.assert_user_intent();
    // No window is lost: every visible, unminimized OS window that is managed has a location.
    for (id, o) in &h.os {
        if h.wm.is_managed(*id) && !o.minimized {
            assert!(
                h.wm.locate(*id).is_some() || h.wm.windows.get(id).is_some_and(|m| m.minimized.is_some()),
                "managed window {id} has no location"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300),
        .. ProptestConfig::default()
    })]

    #[test]
    fn random_sessions_hide(ops in proptest::collection::vec(op(), 1..80)) {
        run_ops(HidingBehaviour::Hide, &ops);
    }

    #[test]
    fn random_sessions_minimize(ops in proptest::collection::vec(op(), 1..80)) {
        run_ops(HidingBehaviour::Minimize, &ops);
    }
}

#[test]
fn regression_monitor_swap_out_and_back() {
    run_ops(HidingBehaviour::Hide, &[Op::Spawn(0), Op::Monitors(1), Op::Monitors(0)]);
}

#[test]
fn regression_scrolling_new_window() {
    run_ops(HidingBehaviour::Hide, &[Op::Spawn(1), Op::Spawn(0), Op::Cmd(39), Op::Spawn(2)]);
}

#[test]
fn regression_app_hide_with_delayed_focus() {
    run_ops(
        HidingBehaviour::Hide,
        &[Op::Spawn(11), Op::Spawn(0), Op::Spawn(0), Op::Delay(false), Op::Cmd(0), Op::AppHide(11)],
    );
}

#[test]
fn regression_manage_minimized_hidden_window() {
    run_ops(
        HidingBehaviour::Hide,
        &[Op::Spawn(3), Op::Spawn(0), Op::Minimize(3), Op::Drag(0, 0, 0), Op::AppHide(3), Op::Cmd(49)],
    );
}

#[test]
fn regression_moved_workspace_and_monitor_flip() {
    run_ops(HidingBehaviour::Hide, &[Op::Spawn(0), Op::Cmd(36), Op::Spawn(0), Op::Monitors(0), Op::Monitors(1)]);
}

#[test]
fn regression_minimize_hiding_app_hide_restore() {
    run_ops(
        HidingBehaviour::Minimize,
        &[Op::Spawn(8), Op::Spawn(6), Op::Cmd(25), Op::AppHide(6), Op::Restore(6), Op::Spawn(0)],
    );
}

#[test]
fn regression_delayed_stack_and_respawn() {
    use Op::*;
    run_ops(
        HidingBehaviour::Hide,
        &[
            Spawn(0),
            Spawn(4),
            Delay(false),
            Spawn(1),
            Spawn(9),
            Restore(0),
            Spawn(0),
            Cmd(14),
            Cmd(9),
            Cmd(8),
            Destroy(9),
            Spawn(9),
            Minimize(9),
        ],
    );
}

#[test]
fn regression_delayed_stack_and_respawn_minimize() {
    use Op::*;
    run_ops(
        HidingBehaviour::Minimize,
        &[
            Spawn(0),
            Spawn(4),
            Delay(false),
            Spawn(1),
            Spawn(9),
            Restore(0),
            Spawn(0),
            Cmd(14),
            Cmd(9),
            Cmd(8),
            Destroy(9),
            Spawn(9),
            Minimize(9),
        ],
    );
}

#[test]
fn regression_minimize_command_with_monitor_flips() {
    use Op::*;
    run_ops(
        HidingBehaviour::Hide,
        &[Cmd(35), Delay(false), Cmd(25), Spawn(0), Cmd(50), Monitors(0), Monitors(1), Monitors(0)],
    );
}

#[test]
fn regression_delayed_monitor_change_and_app_show() {
    use Op::*;
    run_ops(
        HidingBehaviour::Hide,
        &[Delay(false), Spawn(1), Cmd(25), Spawn(5), Monitors(1), AppShow(5), Delay(true), AppShow(1)],
    );
}

#[test]
fn regression_delayed_minimize_monocle_app_show() {
    use Op::*;
    run_ops(HidingBehaviour::Hide, &[Delay(false), Spawn(4), Cmd(50), Spawn(0), Cmd(20), Delay(true), AppShow(4)]);
}

#[test]
fn regression_pause_with_delayed_echoes() {
    use Op::*;
    run_ops(
        HidingBehaviour::Hide,
        &[
            Delay(false),
            Spawn(0),
            Cmd(20),
            Spawn(0),
            Spawn(1),
            Destroy(0),
            Spawn(0),
            AppShow(2),
            Cmd(44),
            Spawn(0),
            AppShow(0),
            Spawn(2),
            Spawn(0),
            Spawn(0),
        ],
    );
}

// --------------------------------------------------------------------------------------------
// Regression tests for the findings of review 1 (docs/reviews/phase-1-attempt-1.md).
// --------------------------------------------------------------------------------------------

/// H1: a tiled window dragged to a monitor with a different DPI rescales itself; this is a move.
#[test]
fn review_cross_monitor_drag_with_dpi_size_change() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.click(a);
    h.event(Event::MoveResizeStarted(a));
    h.event(Event::MoveResizeEnded { window: a, rect: Rect::new(1200, 100, 625, 1000), cursor: Point::new(1500, 300) });
    assert_eq!(h.workspace_of(a), Some((1, 0)), "window moves to monitor B");
    assert_eq!(h.rect(b), Rect::new(0, 0, 1000, 800), "the remaining window is not squeezed");
    assert!(h.wm.monitors()[0].workspaces[0].params.splits.is_empty(), "no split ratio was touched");
}

/// H2: directional focus and move reach columns outside the scrolling viewport.
#[test]
fn review_scrolling_directional_focus_and_move() {
    let mut h = Harness::single();
    h.cmd("change-layout scrolling").unwrap();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.spawn(3, "c.exe");
    let d = h.spawn(4, "d.exe");
    assert_eq!(h.focused(), Some(d));
    for _ in 0..3 {
        h.cmd("focus left").unwrap();
    }
    assert_eq!(h.focused(), Some(a));
    assert!(h.os_visible(a), "the viewport scrolled to the focused column");
    h.cmd("focus right").unwrap();
    h.cmd("focus right").unwrap();
    h.cmd("focus right").unwrap();
    assert_eq!(h.focused(), Some(d));
    for _ in 0..3 {
        h.cmd("move left").unwrap();
    }
    assert_eq!(h.wm.locate(d), Some(Location::Tiled { monitor: 0, workspace: 0, container: 0, index: 0 }));
    h.assert_consistent();
}

/// M1: our own minimize notification arriving after the expectation expired.
#[test]
fn review_minimize_hiding_late_own_minimize_event() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.immediate = false;
    h.cmd("focus-workspace 1").unwrap();
    h.now += 3_000;
    h.flush();
    assert_eq!(h.workspace_of(a), Some((0, 0)), "own minimize must not detach the window");
    h.cmd("focus-workspace 0").unwrap();
    assert!(h.os_visible(a));
}

/// Hide hiding with a late own hide event.
#[test]
fn review_hide_hiding_late_own_hide_event() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.immediate = false;
    h.cmd("focus-workspace 1").unwrap();
    h.now += 3_000;
    h.flush();
    assert_eq!(h.workspace_of(a), Some((0, 0)));
    h.cmd("focus-workspace 0").unwrap();
    h.flush();
    assert!(h.os_visible(a));
}

/// M2: the activation that follows window creation must not bypass the slow-start delay.
#[test]
fn review_slow_start_not_bypassed_by_focus_event() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("slow.exe".into())),
        options: vec![crate::rules::RuleOption::SlowStart],
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.immediate = false;
    let id = w(1);
    let info = WindowInfo {
        id,
        title: "Slow".into(),
        exe: "slow.exe".into(),
        rect: Rect::new(100, 100, 400, 300),
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    h.os.insert(id, OsWindow { info: info.clone(), visible: true, minimized: false });
    h.event(Event::WindowShown(info.clone()));
    assert!(!h.wm.is_managed(id), "delayed by slow-start");
    h.event(Event::WindowFocused(Some(info)));
    assert!(!h.wm.is_managed(id), "the activation must not bypass the slow-start delay");
    h.flush();
    assert!(h.wm.is_managed(id), "managed once the recheck arrives");
}

/// M3: window commands are refused while an unmanaged dialog has the focus.
#[test]
fn review_close_does_not_target_dialog_owner() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let d = h.spawn_with(2, "a.exe", |i| i.flags.owned = true);
    assert!(!h.wm.is_managed(d));
    assert_eq!(h.foreground, Some(d));
    h.tick();
    assert_eq!(h.wm.execute(&Command::Close, h.now), Err(CommandError::UnmanagedForeground));
    let effects = h.wm.take_effects();
    assert!(!effects.contains(&Effect::Close(a)));
    // Navigation still works from the dialog.
    assert!(h.wm.execute(&Command::Focus(crate::geometry::Direction::Left), h.now).is_ok());

    let mut s = settings();
    s.general.unmanaged_window_operation = crate::settings::UnmanagedWindowOperation::Op;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn_with(2, "a.exe", |i| i.flags.owned = true);
    h.tick();
    h.wm.execute(&Command::Close, h.now).unwrap();
    assert!(h.wm.take_effects().contains(&Effect::Close(a)), "komorebi compatible behaviour on request");
}

/// M4a: dragging a maximized window un-maximizes it and re-tiles it.
#[test]
fn review_drag_of_maximized_tiled_window() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.cmd("toggle-maximize").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.os.get_mut(&a).unwrap().info.flags.maximized = false; // Windows restores it while dragging
    h.event(Event::MoveResizeStarted(a));
    // The daemon reports the state change (`LocationChanged`) during the drag, since the harness
    // echoes Tessera's maximization (the core knows the window is maximized).
    let info = h.info(a);
    h.event(Event::WindowStateChanged(info));
    h.event(Event::MoveResizeEnded { window: a, rect: Rect::new(200, 50, 500, 800), cursor: Point::new(450, 60) });
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, None);
    assert!(h.wm.monitors()[0].workspaces[0].params.splits.is_empty(), "a drag must not corrupt split ratios");
    assert_eq!(h.rect(a), Rect::new(0, 0, 500, 800), "re-tiled");
}

/// M4b: moving a natively maximized window elsewhere ends the maximization.
#[test]
fn review_transfer_maximized_window() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.cmd("toggle-maximize").unwrap();
    h.tick();
    h.wm.execute(&Command::SendToWorkspace(1), h.now).unwrap();
    let effects = h.wm.take_effects();
    assert!(effects.contains(&Effect::Unmaximize(a)), "{effects:?}");
}

/// M4c: a window maximized or restored through its title bar is tracked.
#[test]
fn native_maximize_is_tracked() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.os.get_mut(&a).unwrap().info.flags.maximized = true;
    let info = h.info(a);
    h.event(Event::WindowStateChanged(info));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.cmd("focus right").unwrap();
    assert_eq!(h.focused(), Some(b));
    h.os.get_mut(&a).unwrap().info.flags.maximized = false;
    let info = h.info(a);
    h.event(Event::WindowStateChanged(info));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, None);
    assert_eq!(h.rect(a), Rect::new(0, 0, 500, 800));
}

/// M5: invalid custom layouts are rejected; arrange falls back instead of hiding windows.
#[test]
fn review_invalid_custom_layout_is_rejected() {
    use crate::layout::{ColumnKind, ColumnSplit, CustomColumn, CustomLayout};
    let mut s = settings();
    let col = |kind| CustomColumn { kind, width: None, capacity: Some(1), split: ColumnSplit::Horizontal };
    s.layouts
        .insert("x".into(), CustomLayout::with_columns(vec![col(ColumnKind::Secondary), col(ColumnKind::Secondary)]));
    assert!(matches!(WindowManager::new(s.clone()), Err(SettingsError::CustomLayout { .. })));
    let mut wm = WindowManager::new(settings()).unwrap();
    assert!(wm.update_settings(s, 0).is_err());
}

/// M6: events may be batched before effects are taken.
#[test]
fn review_batched_events_rule_placement_does_not_switch_workspace() {
    let mut h = Harness::new(rule_settings(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let editor = h.spawn(1, "editor.exe");
    let id = w(2);
    let info = WindowInfo {
        id,
        title: "Spotify".into(),
        exe: "spotify.exe".into(),
        rect: Rect::new(100, 100, 400, 300),
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    h.os.insert(id, OsWindow { info: info.clone(), visible: true, minimized: false });
    h.tick();
    h.wm.handle_event(Event::WindowShown(info.clone()), h.now);
    h.wm.handle_event(Event::WindowFocused(Some(info)), h.now);
    h.settle();
    assert_eq!(h.wm.monitors()[1].focused_workspace, 0, "no follow");
    assert_eq!(h.focused(), Some(editor));
    assert!(!h.os_visible(id));
}

/// N1/N2 are covered in command.rs. N3: absurd configuration values do not overflow.
#[test]
fn review_extreme_offsets_do_not_panic() {
    let mut s = settings();
    s.general.global_work_area_offset = crate::geometry::Sides { left: i32::MAX, ..Default::default() };
    s.monitors = vec![MonitorSettings {
        work_area_offset: crate::geometry::Sides { left: 1, top: i32::MIN, ..Default::default() },
        ..MonitorSettings::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    h.cmd("resize-axis horizontal increase").unwrap();
}

/// N4: a minimized window returns to its workspace even after workspaces were moved.
#[test]
fn review_minimized_restore_after_workspace_moved() {
    let mut h = Harness::dual();
    h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    let b = h.spawn(2, "b.exe");
    h.cmd("focus-workspace 2").unwrap();
    let c = h.spawn(3, "c.exe");
    h.user_minimize(c);
    h.cmd("focus-workspace 1").unwrap();
    h.click(b);
    h.cmd("move-workspace-to-monitor 1").unwrap();
    h.cmd("focus-monitor 0").unwrap();
    h.user_restore(c);
    let (mi, wi) = h.workspace_of(c).unwrap();
    assert_eq!(h.wm.monitors()[mi].workspaces[wi].name, "3", "restored onto the workspace it was minimized from");
}

/// N5: sticky windows are brought back when their monitor disappears.
#[test]
fn review_sticky_on_disconnected_monitor() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let s = h.spawn(1, "s.exe");
    h.cmd("toggle-float").unwrap();
    h.cmd("toggle-sticky").unwrap();
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    assert!(Rect::new(0, 0, 1000, 800).intersection(&h.rect(s)).is_some());
}

/// N8: quick-load overrides layout rules.
#[test]
fn layout_state_roundtrip_overrides_layout_rules() {
    let mut s = settings();
    s.monitors = vec![MonitorSettings {
        workspaces: vec![WorkspaceSettings {
            name: "a".into(),
            layout_rules: vec![crate::settings::LayoutRule { min_windows: 1, layout: Layout::Rows }],
            ..WorkspaceSettings::default()
        }],
        ..MonitorSettings::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 400), "rows by layout rule");
    let mut state = h.wm.layout_state();
    state[0].layout = Layout::Columns;
    h.wm.apply_layout_state(&state);
    h.settle();
    assert_eq!(h.rect(a), Rect::new(0, 0, 500, 800));
}

#[test]
fn container_lock_command() {
    // New windows are inserted at the start: a locked container keeps its position anyway.
    let mut s = settings();
    s.general.new_window_position = crate::settings::InsertPosition::Start;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.click(a);
    h.cmd("toggle-lock").unwrap();
    let b = h.spawn(2, "b.exe");
    h.spawn(3, "c.exe");
    assert_eq!(h.wm.locate(a), Some(Location::Tiled { monitor: 0, workspace: 0, container: 0, index: 0 }));
    assert!(matches!(h.wm.locate(b), Some(Location::Tiled { container: 1 | 2, .. })));
}

#[test]
fn workspace_layer_and_dynamic_workspaces() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let f = h.spawn(2, "f.exe");
    h.cmd("toggle-float").unwrap();
    h.click(a);
    h.cmd("toggle-workspace-layer").unwrap();
    assert_eq!(h.focused(), Some(f));
    h.cmd("toggle-workspace-layer").unwrap();
    assert_eq!(h.focused(), Some(a));
    h.cmd("new-workspace web").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces.len(), 6);
    assert_eq!(h.wm.query("focused-workspace-name").unwrap(), "web");
    assert!(h.cmd("new-workspace web").is_err());
    h.cmd("focus-workspace 0").unwrap();
    h.cmd("send-to-last-workspace").unwrap();
    assert_eq!(h.workspace_of(a), Some((0, 5)));
    h.cmd("focus-workspace 5").unwrap();
    h.cmd("close-workspace").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces.len(), 5);
    assert!(h.wm.is_managed(a));
    assert!(h.workspace_of(a).is_some());
    h.cmd("workspace-name 0 0 main").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[0].name, "main");
    h.assert_consistent();
}

#[test]
fn runtime_setters() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.cmd("resize-delta 100").unwrap();
    h.cmd("resize-edge right increase").unwrap();
    assert_eq!(h.rect(a).width, 600);
    h.cmd("container-padding 0 0 10").unwrap();
    assert_eq!(h.rect(a), Rect::new(10, 10, 580, 780));
    h.cmd("toggle-window-container-behaviour").unwrap();
    h.spawn(3, "c.exe");
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 2, "appended to the focused stack");
    h.cmd("focus-follows-mouse enable").unwrap();
    assert!(h.wm.snapshot().focus_follows_mouse);
}

#[test]
fn idle_take_effects_is_cheap_and_empty() {
    let mut h = Harness::single();
    h.spawn(1, "a.exe");
    assert!(h.wm.take_effects().is_empty());
    // Title changes of unmanaged windows do not cause a reconciliation.
    let info = WindowInfo {
        id: w(99),
        title: "x".into(),
        flags: WindowFlags { tool_window: true, ..Default::default() },
        ..Default::default()
    };
    h.wm.handle_event(Event::WindowTitleChanged(info), h.now);
    assert!(!h.wm.dirty);
}

// --------------------------------------------------------------------------------------------
// Regression tests for the findings of review 2 (phase 1)
// --------------------------------------------------------------------------------------------

fn maximize_natively(h: &mut Harness, w: WindowId) {
    h.os.get_mut(&w).unwrap().info.flags.maximized = true;
    let info = h.info(w);
    h.event(Event::WindowStateChanged(info));
}

/// H-A: minimizing a natively maximized window must not restore it.
#[test]
fn review2_user_minimize_of_maximized_window_stays_minimized() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    maximize_natively(&mut h, a);
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.user_minimize(a);
    assert!(h.os[&a].minimized, "the window stays minimized");
    assert!(h.wm.windows[&a].minimized.is_some(), "tracked as minimized by the user");
    h.assert_user_intent();
    // Same with toggle-maximize.
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    h.tick();
    h.wm.handle_event(
        Event::WindowMinimized(WindowInfo { flags: WindowFlags { minimized: true, ..h.info(a).flags }, ..h.info(a) }),
        h.now,
    );
    let effects = h.wm.take_effects();
    assert!(!effects.iter().any(|e| matches!(e, Effect::Restore(_) | Effect::Unmaximize(_))), "{effects:?}");
}

/// H-A: an application hiding or destroying its maximized window gets no restore request.
#[test]
fn review2_hide_or_destroy_of_maximized_window_emits_no_restore() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.click(a);
    maximize_natively(&mut h, a);
    h.os.get_mut(&a).unwrap().visible = false;
    h.tick();
    h.wm.handle_event(Event::WindowHidden(h.info(a)), h.now);
    let effects = h.wm.take_effects();
    assert!(!effects.iter().any(|e| matches!(e, Effect::Restore(x) | Effect::Unmaximize(x) if *x == a)), "{effects:?}");
    h.click(b);
    maximize_natively(&mut h, b);
    h.os.remove(&b);
    h.tick();
    h.wm.handle_event(Event::WindowDestroyed(b), h.now);
    let effects = h.wm.take_effects();
    assert!(!effects.iter().any(|e| matches!(e, Effect::Restore(x) | Effect::Unmaximize(x) if *x == b)), "{effects:?}");
}

/// H-B: a hide echo that arrives after its expectation expired, batched with a command that
/// makes the window visible again, must not unmanage (lose) the window.
#[test]
fn review2_batched_late_hide_echo_keeps_window() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.immediate = false;
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os_visible(a));
    h.now += 3_000;
    // Batch: the command and the late echo before effects are taken.
    h.tick();
    h.wm.execute(&Command::FocusWorkspace(0), h.now).unwrap();
    h.queue.clear();
    h.wm.handle_event(Event::WindowHidden(h.info(a)), h.now);
    h.settle();
    h.flush();
    assert!(h.wm.is_managed(a), "the window is not lost");
    assert!(h.os_visible(a));
    h.assert_consistent();
    h.assert_no_lost_windows();
}

/// H-B (events only): two late echoes in one batch.
#[test]
fn review2_batched_late_echoes_without_commands() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.immediate = false;
    h.cmd("toggle-monocle").unwrap(); // hides a
    h.now += 3_000;
    h.os.get_mut(&b).unwrap().minimized = true;
    h.user_minimized.insert(b);
    h.queue.clear();
    h.tick();
    h.wm.handle_event(Event::WindowMinimized(h.info(b)), h.now);
    h.wm.handle_event(Event::WindowHidden(h.info(a)), h.now);
    h.settle();
    h.flush();
    assert!(h.wm.is_managed(a));
    assert!(h.os_visible(a), "a is shown again because b left the monocle workspace");
    h.assert_no_lost_windows();
    h.assert_user_intent();
}

/// M-A: an edge resize whose cursor overshoots onto the neighbouring monitor is a resize.
#[test]
fn review2_resize_overshooting_monitor_edge_is_not_a_move() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    assert_eq!(h.rect(b), Rect::new(500, 0, 500, 800));
    let resized = Rect::new(500, 0, 550, 800);
    h.event(Event::MoveResizeStarted(b));
    h.event(Event::MoveResizeEnded { window: b, rect: resized, cursor: Point::new(1050, 400) });
    assert_eq!(h.workspace_of(b), Some((0, 0)), "b stays on its monitor");
    assert_eq!(h.workspace_of(a), Some((0, 0)));
    // The right edge is the monitor edge: nothing to resize, the layout stays exact.
    assert_eq!(h.rect(b).right(), 1000);
}

/// M-C: with hide-hiding, a user minimize of a window that should not be visible (pause) is a
/// user minimize, and the window stays minimized after resuming.
#[test]
fn review2_user_minimize_while_paused_is_respected() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-pause").unwrap();
    h.cmd("focus-workspace 1").unwrap(); // a stays visible while paused
    assert!(h.os_visible(a));
    h.user_minimize(a);
    h.cmd("toggle-pause").unwrap();
    h.flush();
    assert!(h.os[&a].minimized, "the user's minimize is kept");
    h.assert_user_intent();
    h.user_restore(a);
    assert!(h.os_visible(a));
    h.assert_consistent();
}

/// M-D (a): windows that open maximized are tiled; reports that still say "maximized" before
/// the platform applied the restore do not mark them as natively maximized.
#[test]
fn review2_window_maximized_at_manage_time_is_tiled() {
    let mut h = Harness::single();
    let mut info = WindowInfo {
        id: w(1),
        pid: 1,
        title: "a".into(),
        class: "AppClass".into(),
        exe: "a.exe".into(),
        rect: Rect::new(0, 0, 1000, 800),
        flags: WindowFlags { visible: true, maximized: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    h.tick();
    h.wm.handle_event(Event::WindowShown(info.clone()), h.now);
    let effects = h.wm.take_effects();
    let unmax = effects.iter().position(|e| *e == Effect::Unmaximize(w(1))).expect("restore requested");
    let pos = effects.iter().position(|e| matches!(e, Effect::Position { window, .. } if *window == w(1)));
    assert!(pos.is_none_or(|p| p > unmax), "the restore comes before the position: {effects:?}");
    // The restore has not been applied yet: the activation still reports "maximized".
    h.tick();
    h.wm.handle_event(Event::WindowFocused(Some(info.clone())), h.now);
    let _ = h.wm.take_effects();
    assert!(h.wm.monitors()[0].workspaces[0].maximized.is_none(), "stale report ignored");
    // Once the platform reports the normal state, later maximizations are the user's again.
    info.flags.maximized = false;
    h.tick();
    h.wm.handle_event(Event::WindowStateChanged(info.clone()), h.now);
    info.flags.maximized = true;
    h.tick();
    h.wm.handle_event(Event::WindowStateChanged(info), h.now);
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(w(1)));
}

/// M-D (b): closing a workspace whose window is natively maximized ends the maximization.
#[test]
fn review2_close_workspace_with_maximized_window() {
    let mut h = Harness::single();
    h.cmd("focus-workspace 1").unwrap();
    let a = h.spawn(1, "a.exe");
    maximize_natively(&mut h, a);
    h.tick();
    h.wm.execute(&Command::CloseWorkspace, h.now).unwrap();
    let effects = h.wm.take_effects();
    assert!(effects.contains(&Effect::Unmaximize(a)), "{effects:?}");
}

/// N-1: a minimized window returns to its workspace (by name) even if the workspace moved to
/// another monitor.
#[test]
fn review2_minimized_restore_after_workspace_moved() {
    let mut h = Harness::dual();
    h.cmd("focus-workspace 2").unwrap();
    let a = h.spawn(1, "a.exe");
    h.user_minimize(a);
    h.cmd("move-workspace-to-monitor 1").unwrap();
    h.user_restore(a);
    let (mi, wi) = h.workspace_of(a).unwrap();
    assert_eq!(mi, 1);
    // The moved workspace (renamed to stay unique on monitor B), not B's own workspace "3".
    assert_eq!(wi, h.wm.monitors()[1].workspaces.len() - 1);
    assert_eq!(h.wm.monitors()[mi].workspaces[wi].name, "3 (2)");
}

/// N-3: workspace names stay unique per monitor when workspaces move.
#[test]
fn review2_moved_workspaces_keep_unique_names() {
    let mut h = Harness::dual();
    h.cmd("focus-workspace 1").unwrap();
    h.cmd("move-workspace-to-monitor 1").unwrap();
    let names: Vec<String> = h.wm.monitors()[1].workspaces.iter().map(|w| w.name.clone()).collect();
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(names.len(), unique.len(), "{names:?}");
    h.cmd("focus-monitor 0").unwrap();
    h.cmd("swap-workspaces-with-monitor 1").unwrap();
    for m in h.wm.monitors() {
        let mut names: Vec<&str> = m.workspaces.iter().map(|w| w.name.as_str()).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
    }
}

/// N-4: an exact monitor alias wins over a substring of another monitor's name.
#[test]
fn review2_monitor_alias_beats_name_substring() {
    use crate::settings::{MonitorMatch, MonitorSettings};
    let mut s = settings();
    s.monitors = vec![
        MonitorSettings {
            name: None,
            matcher: MonitorMatch { index: Some(0), ..MonitorMatch::default() },
            ..MonitorSettings::default()
        },
        MonitorSettings {
            name: Some("side".into()),
            matcher: MonitorMatch { index: Some(1), ..MonitorMatch::default() },
            ..MonitorSettings::default()
        },
    ];
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("a.exe".into())),
        monitor: Some(crate::rules::MonitorRef::Name("side".into())),
        ..Rule::default()
    }];
    let mut a_mon = monitor("A", 0, 1000, 800);
    a_mon.name = "Dell Inside 27".into();
    let mut h = Harness::new(s, vec![a_mon, monitor("B", 1000, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1));
}

/// N-5: a slow-start window whose recheck got lost is managed at a later event.
#[test]
fn review2_slow_start_without_recheck() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("slow.exe".into())),
        options: vec![crate::rules::RuleOption::SlowStart],
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.immediate = false;
    let a = h.spawn(1, "slow.exe");
    h.queue.clear(); // the recheck is lost
    assert!(!h.wm.is_managed(a));
    h.now += 60_000;
    h.click(a);
    assert!(h.wm.is_managed(a));
}

/// N-2: extreme user values do not overflow (debug builds panic on overflow).
#[test]
fn review2_extreme_values_do_not_overflow() {
    use crate::rules::Geometry;
    let g = Geometry {
        x: Some(Length::Px(i32::MAX)),
        y: Some(Length::Px(i32::MIN)),
        width: Length::Px(i32::MAX),
        height: Length::Px(10),
    };
    let r = g.resolve(Rect::new(i32::MAX - 10, 0, 100, 100));
    assert!(r.width >= 1);
    let mut s = settings();
    s.general.resize_delta = i32::MAX;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    h.cmd("toggle-float").unwrap();
    for _ in 0..3 {
        h.cmd("move right").unwrap();
        h.cmd("resize-edge right increase").unwrap();
    }
}

/// The 200 000-case failure of review 2 (paused ghost window).
#[test]
fn review2_paused_scratchpad_ghost() {
    use Op::*;
    run_ops(
        HidingBehaviour::Hide,
        &[Cmd(44), Spawn(9), Spawn(0), Monitors(3), Spawn(10), Minimize(9), Monitors(1), Cmd(44), Cmd(42), AppShow(9)],
    );
}

/// The lost-window case the reviewer found with a stronger oracle.
#[test]
fn review2_lost_window_after_time_jump() {
    use Op::*;
    run_ops(
        HidingBehaviour::Hide,
        &[
            Spawn(0),
            Monitors(3),
            Spawn(0),
            SpawnBatched(1),
            Spawn(0),
            Delay(false),
            Cmd(50),
            Drag(1, 0, 0),
            Monitors(0),
            Cmd(20),
            TimeJump,
        ],
    );
}

/// Cases found by the lost-window and user-intent oracles.
#[test]
fn review2_oracle_regressions() {
    use Op::*;
    let hide: &[&[Op]] = &[
        &[
            Spawn(0),
            Monitors(3),
            Spawn(1),
            Delay(false),
            Spawn(10),
            AppShow(1),
            Minimize(1),
            Monitors(1),
            Cmd(20),
            TimeJump,
        ],
        &[SpawnBatched(2), Spawn(10), Monitors(1), AppShow(2), AppHide(2)],
        &[Spawn(2), Delay(false), Spawn(3), Cmd(8), Cmd(12), Spawn(0), Minimize(2), Cmd(39), Spawn(0), Cmd(19)],
        &[Spawn(1), Delay(false), Cmd(51), Cmd(50), SpawnBatched(1), Spawn(0)],
        &[Cmd(39), Delay(false), SpawnBatched(4), Spawn(11), Spawn(0), Monitors(1), Minimize(4), Cmd(21), Monitors(2)],
        &[Spawn(8), Cmd(1), Delay(false), Cmd(35), Minimize(8), Cmd(42)],
        &[Spawn(4), AppHide(0), Cmd(60), Delay(false), Monitors(0), Cmd(51), Spawn(0), Cmd(19), Spawn(1), Spawn(4)],
        &[Cmd(35), Delay(false), Cmd(25), Spawn(0), Cmd(50), Monitors(0), Monitors(1), Monitors(0)],
    ];
    for ops in hide {
        run_ops(HidingBehaviour::Hide, ops);
    }
    let minimize: &[&[Op]] = &[
        &[Spawn(0), Delay(false), Spawn(3), Destroy(0), Spawn(8), Cmd(20), Minimize(3), Spawn(0), Spawn(0), Cmd(19)],
        &[Spawn(0), Monitors(0), Spawn(10), Cmd(44), Cmd(30), Cmd(50)],
        &[Spawn(10), Delay(false), Spawn(7), Spawn(0), Monitors(0), Restore(10), Restore(7), Minimize(10)],
        &[
            Cmd(39),
            Delay(false),
            SpawnBatched(4),
            Spawn(11),
            Spawn(5),
            Monitors(1),
            Minimize(4),
            Monitors(2),
            Delay(true),
            Drag(5, 250, 0),
        ],
    ];
    for ops in minimize {
        run_ops(HidingBehaviour::Minimize, ops);
    }
}

// --------------------------------------------------------------------------------------------
// komorebic compatibility commands added after review 2
// --------------------------------------------------------------------------------------------

#[test]
fn runtime_rules_float_ignore_and_workspace() {
    let mut h = Harness::dual();
    h.cmd("float-rule exe calc.exe").unwrap();
    let c = h.spawn(1, "calc.exe");
    assert!(matches!(h.wm.locate(c), Some(Location::Floating { .. })), "new matching windows float");
    h.cmd("ignore-rule title \"Picture in picture\"").unwrap();
    let p = h.spawn_with(2, "browser.exe", |i| i.title = "Picture in picture".into());
    assert!(!h.wm.is_managed(p));
    // An enforced workspace rule moves existing windows too.
    let code = h.spawn(3, "code.exe");
    assert_eq!(h.workspace_of(code), Some((0, 0)));
    h.cmd("workspace-rule exe code.exe 1 2").unwrap();
    assert_eq!(h.workspace_of(code), Some((1, 2)));
    // An initial rule only places new windows.
    let slack = h.spawn(4, "slack.exe");
    h.cmd("initial-workspace-rule exe slack.exe 1 1").unwrap();
    assert_eq!(h.workspace_of(slack), Some((0, 0)));
    let slack2 = h.spawn(5, "slack.exe");
    assert_eq!(h.workspace_of(slack2), Some((1, 1)));
    // Runtime rules survive a configuration reload.
    h.wm.update_settings(settings(), h.now).unwrap();
    let c2 = h.spawn(6, "calc.exe");
    assert!(matches!(h.wm.locate(c2), Some(Location::Floating { .. })));
    // Clearing removes workspace rules.
    h.cmd("clear-workspace-rules 1 1").unwrap();
    let slack3 = h.spawn(7, "slack.exe");
    assert_ne!(h.workspace_of(slack3), Some((1, 1)));
    h.cmd("clear-all-workspace-rules").unwrap();
    assert!(h.cmd("workspace-rule exe x.exe 5 0").is_err(), "unknown monitor");
    assert!(h.cmd("named-workspace-rule exe x.exe nowhere").is_err(), "unknown workspace");
    h.assert_consistent();
}

#[test]
fn legacy_class_matching_for_runtime_rules() {
    let mut h = Harness::single();
    h.cmd("float-rule class Chrome_WidgetWin").unwrap();
    let a = h.spawn_with(1, "chrome.exe", |i| i.class = "Chrome_WidgetWin_1".into());
    assert!(matches!(h.wm.locate(a), Some(Location::Floating { .. })), "prefix matches");
    let b = h.spawn_with(2, "other.exe", |i| i.class = "MyChrome_WidgetWin_Host".into());
    assert!(matches!(h.wm.locate(b), Some(Location::Tiled { .. })), "a match in the middle does not");
}

#[test]
fn named_workspace_setters() {
    let mut h = Harness::dual();
    h.cmd("named-workspace-layout 3 columns").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[2].layout, Layout::Columns);
    h.cmd("named-workspace-padding 2 20").unwrap();
    h.cmd("named-workspace-container-padding 2 4").unwrap();
    assert_eq!(h.wm.monitors()[0].workspaces[1].workspace_padding, Some(20));
    assert_eq!(h.wm.monitors()[0].workspaces[1].container_padding, Some(4));
    h.cmd("named-workspace-tiling 1 disable").unwrap();
    assert!(!h.wm.monitors()[0].workspaces[0].tiling);
    assert!(matches!(h.cmd("named-workspace-layout nope bsp"), Err(CommandError::NoSuchNamedWorkspace(_))));
}

#[test]
fn toggle_float_override() {
    let mut h = Harness::single();
    h.cmd("toggle-float-override").unwrap();
    let a = h.spawn(1, "a.exe");
    assert!(matches!(h.wm.locate(a), Some(Location::Floating { .. })));
    h.cmd("toggle-float-override").unwrap();
    let b = h.spawn(2, "b.exe");
    assert!(matches!(h.wm.locate(b), Some(Location::Tiled { .. })));
}

#[test]
fn cycle_stack_index_reorders_the_stack() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("stack left").unwrap();
    let ws = &h.wm.monitors()[0].workspaces[0];
    assert_eq!(ws.containers()[0].windows(), &[a, b]);
    h.cmd("cycle-stack-index previous").unwrap();
    let ws = &h.wm.monitors()[0].workspaces[0];
    assert_eq!(ws.containers()[0].windows(), &[b, a]);
    assert_eq!(h.focused(), Some(b), "the moved window keeps the focus");
    h.assert_consistent();
}

#[test]
fn work_area_offsets_at_runtime() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.cmd("global-work-area-offset 0 40 0 0").unwrap();
    assert_eq!(h.rect(a), Rect::new(0, 40, 1000, 760));
    h.cmd("monitor-work-area-offset 0 10 0 10 0").unwrap();
    assert_eq!(h.rect(a), Rect::new(10, 40, 980, 760));
    assert!(h.cmd("monitor-work-area-offset 7 0 0 0 0").is_err());
    // A reload restores the configured offsets.
    h.wm.update_settings(settings(), h.now).unwrap();
    h.settle();
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
}

#[test]
fn promote_window_in_direction() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    // BSP: a left, b top right, c bottom right (focused).
    h.cmd("promote-window up").unwrap();
    let ws = &h.wm.monitors()[0].workspaces[0];
    assert_eq!(ws.containers()[0].focused_window(), b);
    assert_eq!(h.focused(), Some(b));
    assert_eq!(h.rect(b), Rect::new(0, 0, 500, 800));
    assert!(h.cmd("promote-window left").is_err(), "nothing left of the main container");
    let _ = (a, c);
    h.assert_consistent();
}

/// Phase 3 review M5: a window moved to another virtual desktop is cloaked (it keeps its
/// visible style); it leaves the layout and is managed again when it comes back.
#[test]
fn cloaked_windows_leave_the_layout() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.os.get_mut(&b).unwrap().info.flags.cloaked = true;
    let info = h.info(b);
    h.event(Event::WindowHidden(info));
    assert!(h.wm.locate(b).is_none(), "b is parked outside the layout");
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800), "a takes the whole monitor");
    h.os.get_mut(&b).unwrap().info.flags.cloaked = false;
    let info = h.info(b);
    h.event(Event::WindowShown(info));
    assert!(h.wm.is_managed(b));
    h.assert_consistent();
}

/// Phase 3 review H3: session restore only takes over windows whose handle still belongs to the
/// same process, that pass the management heuristics and that were visible or hidden by Tessera.
#[test]
fn session_restore_verifies_window_identity() {
    use crate::snapshot::SessionWindow;
    let mut h = Harness::single();
    let a = h.spawn_with(1, "a.exe", |i| i.process_started = 100);
    let b = h.spawn_with(2, "b.exe", |i| i.process_started = 200);
    h.cmd("send-to-workspace 1").unwrap(); // b hidden by Tessera
    let session = h.wm.session();
    assert!(session.hidden.contains(&b));
    assert_eq!(session.identity(a), Some(&SessionWindow { id: a, exe: "a.exe".into(), pid: 1, process_started: 100 }));

    // "Reboot": handle 1 now belongs to another instance of a.exe, handle 2 to an invisible
    // helper window of b.exe started later, handle 3 does not exist.
    let mut alive = BTreeMap::new();
    let mut a_new = h.info(a);
    a_new.pid = 77;
    a_new.process_started = 900;
    alive.insert(a, a_new);
    let mut b_new = h.info(b);
    b_new.process_started = 901;
    alive.insert(b, b_new);
    let mut wm = WindowManager::new(settings()).unwrap();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), 0);
    let orphans = wm.restore_session(&session, &alive);
    assert!(wm.managed_windows().next().is_none(), "nothing from another boot is adopted");
    assert!(orphans.is_empty(), "nothing from another boot is shown");

    // Same boot: everything is restored, b stays hidden on workspace 2.
    let mut alive = BTreeMap::new();
    alive.insert(a, h.info(a));
    alive.insert(b, h.info(b));
    let mut wm = WindowManager::new(settings()).unwrap();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), 0);
    let orphans = wm.restore_session(&session, &alive);
    assert!(orphans.is_empty());
    assert_eq!(wm.locate(b).and_then(|l| l.workspace()), Some((0, 1)));

    // An invisible window that Tessera did not hide is never adopted.
    let mut alive = BTreeMap::new();
    let mut a_hidden = h.info(a);
    a_hidden.flags.visible = false;
    alive.insert(a, a_hidden);
    let mut wm = WindowManager::new(settings()).unwrap();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), 0);
    let _ = wm.restore_session(&session, &alive);
    assert!(!wm.is_managed(a));
}

// --------------------------------------------------------------------------------------------
// Fullscreen windows
// --------------------------------------------------------------------------------------------

/// Runs `step` and returns the effects it produced (applied to the simulated OS as usual).
fn effects_of(h: &mut Harness, step: impl FnOnce(&mut WindowManager, u64)) -> Vec<Effect> {
    h.tick();
    step(&mut h.wm, h.now);
    let effects = h.wm.take_effects();
    for e in &effects {
        h.apply(e);
    }
    h.settle();
    effects
}

fn set_fullscreen(h: &mut Harness, w: WindowId, on: bool) -> Vec<Effect> {
    h.os.get_mut(&w).unwrap().info.flags.fullscreen = on;
    let info = h.info(w);
    effects_of(h, |wm, now| wm.handle_event(Event::WindowStateChanged(info), now))
}

fn positions(effects: &[Effect], w: WindowId) -> usize {
    effects.iter().filter(|e| matches!(e, Effect::Position { window, .. } if *window == w)).count()
}

/// A window that goes fullscreen is left alone (no position, border or transparency) and tiled
/// again when it leaves fullscreen; nothing asks it to "unmaximize".
#[test]
fn fullscreen_windows_are_left_alone_until_they_leave_fullscreen() {
    let mut s = settings();
    s.border.enabled = true;
    s.transparency.enabled = true;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("focus left").unwrap();
    assert_eq!(h.focused(), Some(a));
    let before = h.rect(a);
    // The application makes itself fullscreen.
    h.os.get_mut(&a).unwrap().info.rect = Rect::new(0, 0, 1000, 800);
    let effects = set_fullscreen(&mut h, a, true);
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    assert_eq!(positions(&effects, a), 0, "{effects:?}");
    assert!(!effects.contains(&Effect::Unmaximize(a)), "{effects:?}");
    assert!(effects.contains(&Effect::SetBorder { window: a, kind: None }), "the border goes away: {effects:?}");
    // The user switches to b: the fullscreen window keeps its place and gets no decorations.
    let focus_b = Command::parse("focus right").unwrap();
    let effects = effects_of(&mut h, |wm, now| wm.execute(&focus_b, now).unwrap());
    assert_eq!(h.focused(), Some(b));
    assert_eq!(positions(&effects, a), 0, "{effects:?}");
    assert!(!effects.iter().any(|e| matches!(e, Effect::SetAlpha { window, alpha: Some(_) } if *window == a)));
    assert!(!effects.iter().any(|e| matches!(e, Effect::SetBorder { window, kind: Some(_) } if *window == a)));
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    // Leaving fullscreen tiles it again.
    let effects = set_fullscreen(&mut h, a, false);
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, None);
    assert_eq!(positions(&effects, a), 1, "{effects:?}");
    assert_eq!(h.rect(a), before, "tiled next to b again");
}

/// A fullscreen window that opens fullscreen (forced into management by a rule) is not resized
/// into a tile. Captionless popups such as most games are not managed at all.
#[test]
fn windows_that_open_fullscreen_keep_their_size() {
    let mut h = Harness::single();
    h.spawn(1, "a.exe");
    let mut info = WindowInfo {
        id: w(2),
        pid: 2,
        title: "game".into(),
        class: "GameClass".into(),
        exe: "game.exe".into(),
        rect: Rect::new(0, 0, 1000, 800),
        flags: WindowFlags { visible: true, fullscreen: true, popup: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    let shown = info.clone();
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(shown), now));
    assert_eq!(positions(&effects, w(2)), 0, "{effects:?}");

    // A video player without a caption that a rule manages.
    let mut s = settings();
    s.rules.push(serde_json::from_str(r#"{"exe": "player.exe", "action": "manage"}"#).unwrap());
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    info.exe = "player.exe".into();
    info.flags.popup = false;
    let shown = info.clone();
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(shown), now));
    assert!(h.wm.is_managed(w(2)), "{effects:?}");
    assert_eq!(positions(&effects, w(2)), 0, "{effects:?}");
    assert!(!effects.contains(&Effect::Unmaximize(w(2))));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(w(2)));
}

/// A natively maximized window is restored when another window of the workspace goes
/// fullscreen; a fullscreen window replaced by a maximized one is simply tiled.
#[test]
fn fullscreen_and_maximized_windows_on_one_workspace() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    maximize_natively(&mut h, a);
    let effects = set_fullscreen(&mut h, b, true);
    assert!(effects.contains(&Effect::Unmaximize(a)), "{effects:?}");
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(b));
    // The platform reports the restored state, then the user maximizes a again.
    h.os.get_mut(&a).unwrap().info.flags.maximized = false;
    let info = h.info(a);
    effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowStateChanged(info), now));
    h.os.get_mut(&a).unwrap().info.flags.maximized = true;
    let info = h.info(a);
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowStateChanged(info), now));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    assert!(!effects.contains(&Effect::Unmaximize(b)), "a fullscreen window is not unmaximized: {effects:?}");
    assert_eq!(positions(&effects, b), 1, "it is tiled instead: {effects:?}");
}

// --------------------------------------------------------------------------------------------
// Title bar removal
// --------------------------------------------------------------------------------------------

/// Rules with `titlebar = false` remove the title bar while the window is managed; it comes back
/// when the removal is toggled off, when the window is released and when Tessera stops.
#[test]
fn title_bars_are_removed_by_rule_and_always_restored() {
    let mut s = settings();
    s.rules.push(serde_json::from_str(r#"{"exe": "term.exe", "titlebar": false}"#).unwrap());
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let other = h.spawn(1, "other.exe");
    let term = w(2);
    let mut info = h_window_info(term, "term.exe");
    h.os.insert(term, OsWindow { info: info.clone(), visible: true, minimized: false });
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(info.clone()), now));
    assert!(effects.contains(&Effect::SetTitlebar { window: term, visible: false }), "{effects:?}");
    assert!(!effects.iter().any(|e| matches!(e, Effect::SetTitlebar { window, .. } if *window == other)));

    // The platform now reports the window without a caption; it stays removed (no flapping).
    info.flags.caption = false;
    h.os.get_mut(&term).unwrap().info = info.clone();
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info.clone()), now));
    assert!(!effects.iter().any(|e| matches!(e, Effect::SetTitlebar { .. })), "{effects:?}");

    let toggle = Command::parse("toggle-title-bars").unwrap();
    let effects = effects_of(&mut h, |wm, now| wm.execute(&toggle, now).unwrap());
    assert!(effects.contains(&Effect::SetTitlebar { window: term, visible: true }), "{effects:?}");
    let effects = effects_of(&mut h, |wm, now| wm.execute(&toggle, now).unwrap());
    assert!(effects.contains(&Effect::SetTitlebar { window: term, visible: false }), "{effects:?}");

    // Stopping restores it.
    let shutdown = h.wm.shutdown_effects();
    assert!(shutdown.contains(&Effect::SetTitlebar { window: term, visible: true }), "{shutdown:?}");
}

/// Releasing a window (here: `unmanage`) gives it its title bar back.
#[test]
fn released_windows_get_their_title_bar_back() {
    let mut s = settings();
    s.rules.push(serde_json::from_str(r#"{"exe": "term.exe", "titlebar": false}"#).unwrap());
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let term = h.spawn(1, "term.exe");
    assert!(h.wm.is_managed(term));
    let unmanage = Command::parse("unmanage").unwrap();
    let effects = effects_of(&mut h, |wm, now| wm.execute(&unmanage, now).unwrap());
    assert!(effects.contains(&Effect::SetTitlebar { window: term, visible: true }), "{effects:?}");
    // Windows without a title bar are never touched.
    let mut info = h_window_info(w(3), "term.exe");
    info.flags.caption = false;
    info.flags.popup = false;
    h.os.insert(w(3), OsWindow { info: info.clone(), visible: true, minimized: false });
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(info), now));
    assert!(!effects.iter().any(|e| matches!(e, Effect::SetTitlebar { .. })), "{effects:?}");
}

fn h_window_info(id: WindowId, exe: &str) -> WindowInfo {
    WindowInfo {
        id,
        pid: u32::try_from(id.0).unwrap(),
        title: exe.into(),
        class: "AppClass".into(),
        exe: exe.into(),
        rect: Rect::new(100, 100, 400, 300),
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    }
}

// ============================================================================================
// REVIEW 3 (phase 1) – confirmation tests of the reviewer (prefix rv3_). Tests that are expected
// to FAIL on d62e291 confirm a finding; the others verify fixes of review 2.
// ============================================================================================

fn rv3_maximize_natively_at(h: &mut Harness, id: WindowId, monitor_rect: Rect) {
    let o = h.os.get_mut(&id).unwrap();
    o.info.flags.maximized = true;
    o.info.rect = monitor_rect;
    let info = h.info(id);
    h.event(Event::WindowStateChanged(info));
}

fn rv3_name_of(h: &Harness, id: WindowId) -> String {
    let (mi, wi) = h.workspace_of(id).expect("window has a workspace");
    h.wm.monitors()[mi].workspaces[wi].name.clone()
}

/// Simulates a switch to another virtual desktop and back as the daemon reports it:
/// EVENT_OBJECT_CLOAKED of a managed window -> WindowHidden, EVENT_OBJECT_UNCLOAKED -> WindowShown
/// (crates/daemon/src/manager.rs on_raw). Windows hidden with SW_HIDE are left alone.
fn rv3_virtual_desktop_round_trip(h: &mut Harness) {
    let ids: Vec<WindowId> = h.os.iter().filter(|(_, o)| o.visible).map(|(id, _)| *id).collect();
    for id in &ids {
        h.os.get_mut(id).unwrap().info.flags.cloaked = true;
        if h.wm.is_managed(*id) {
            let info = h.info(*id);
            h.event(Event::WindowHidden(info));
        }
    }
    for id in &ids {
        h.os.get_mut(id).unwrap().info.flags.cloaked = false;
        let info = h.info(*id);
        h.event(Event::WindowShown(info));
    }
}

/// NEU-1 (Mittel): a natively maximized window must follow its workspace to the other monitor.
#[test]
fn rv3_move_workspace_to_monitor_with_maximized_window() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.cmd("move-workspace-to-monitor 1").unwrap();
    h.flush();
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1), "the workspace with a is on monitor B now");
    assert_eq!(
        h.wm.monitor_for_rect(&h.rect(a)),
        Some(1),
        "a must be on monitor B, but it is still maximized on monitor A: {:?}",
        h.rect(a)
    );
}

/// NEU-1 (variant): swap-workspaces-with-monitor.
#[test]
fn rv3_swap_workspaces_with_maximized_window() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(2, "b.exe");
    assert_eq!(h.workspace_of(b), Some((1, 0)));
    h.cmd("focus-monitor 0").unwrap();
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    h.cmd("swap-workspaces-with-monitor 1").unwrap();
    h.flush();
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1));
    assert_eq!(h.wm.monitor_for_rect(&h.rect(b)), Some(0), "b moved to monitor A");
    assert_eq!(h.wm.monitor_for_rect(&h.rect(a)), Some(1), "a still covers monitor A: {:?}", h.rect(a));
}

/// NEU-2 (Mittel): session restore with minimize-hiding drops every window Tessera minimized
/// to hide it (inactive workspaces): `adopt` runs `classify`, which rejects minimized windows.
#[test]
fn rv3_session_restore_with_minimize_hiding() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("send-to-workspace 1").unwrap(); // b is minimized by Tessera
    assert!(h.os[&b].minimized);
    let session = h.wm.session();
    assert!(session.hidden.contains(&b));
    let mut alive = BTreeMap::new();
    alive.insert(a, h.info(a));
    alive.insert(b, h.info(b));
    let mut wm = WindowManager::new(s).unwrap();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), 0);
    let orphans = wm.restore_session(&session, &alive);
    assert_eq!(wm.locate(a).and_then(|l| l.workspace()), Some((0, 0)));
    assert_eq!(
        wm.locate(b).and_then(|l| l.workspace()),
        Some((0, 1)),
        "b must be restored to workspace 2 (orphans: {orphans:?})"
    );
}

/// NEU-3 (Mittel): with minimize-hiding, a switch to another virtual desktop and back makes
/// Tessera forget every window it minimized; they never return to their workspace.
#[test]
fn rv3_virtual_desktop_switch_minimize_hiding() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("send-to-workspace 1").unwrap(); // b minimized by Tessera
    rv3_virtual_desktop_round_trip(&mut h);
    assert!(h.wm.is_managed(a));
    assert!(h.wm.is_managed(b), "b (on workspace 2) is no longer managed after the desktop switch");
    assert_eq!(h.workspace_of(b), Some((0, 1)));
}

/// NEU-3 (hide-hiding): the layout of the visible workspace is rebuilt from scratch after a
/// virtual desktop round trip (stacks, floating state and order are lost).
#[test]
fn rv3_virtual_desktop_switch_keeps_layout() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.cmd("stack left").unwrap(); // c joins b's container
    let f = h.spawn(4, "f.exe");
    h.cmd("toggle-float").unwrap();
    let before: Vec<Vec<WindowId>> =
        h.wm.monitors()[0].workspaces[0].containers().iter().map(|c| c.windows().to_vec()).collect();
    assert_eq!(before.len(), 2);
    rv3_virtual_desktop_round_trip(&mut h);
    let after: Vec<Vec<WindowId>> =
        h.wm.monitors()[0].workspaces[0].containers().iter().map(|c| c.windows().to_vec()).collect();
    assert!(matches!(h.wm.locate(f), Some(Location::Floating { .. })), "f is no longer floating");
    assert_eq!(after, before, "stacks and order are rebuilt");
    let _ = (a, b, c);
}

/// NEU-4 (Niedrig): a configuration reload after move-workspace-to-monitor renames workspaces
/// by index: windows end up on workspaces with other names (and rules by name follow).
#[test]
fn rv3_reload_after_move_workspace_keeps_names() {
    let mut h = Harness::dual();
    h.cmd("focus-workspace 2").unwrap();
    let b = h.spawn(2, "b.exe");
    h.cmd("focus-workspace 1").unwrap();
    let a = h.spawn(1, "a.exe");
    h.cmd("move-workspace-to-monitor 1").unwrap();
    assert_eq!(rv3_name_of(&h, b), "3");
    let a_before = rv3_name_of(&h, a);
    h.wm.update_settings(settings(), h.now).unwrap();
    h.settle();
    let (a_after, b_after) = (rv3_name_of(&h, a), rv3_name_of(&h, b));
    assert_eq!(
        (a_after.as_str(), b_after.as_str()),
        (a_before.as_str(), "3"),
        "workspaces renamed/merged by the reload"
    );
}

/// NEU-5 (Niedrig/Mittel): with minimize-hiding, shutdown_effects restores every window the
/// user minimized (Show == restore in that mode); `hidden_windows()` reports them as hidden.
#[test]
fn rv3_shutdown_keeps_user_minimized_windows_minimized() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.user_minimize(a);
    assert!(h.wm.windows[&a].minimized.is_some());
    let reported_hidden = h.wm.hidden_windows().any(|x| x == a);
    let effects = h.wm.shutdown_effects();
    assert!(
        !effects.contains(&Effect::Show(a)),
        "shutdown shows (= restores) the user-minimized window: {effects:?} (hidden_windows reports it: {reported_hidden})"
    );
}

/// NEU-6 (Niedrig): a native maximization by the user shortly (< 2.5 s) after Tessera ended
/// one is discarded as "stale" (`unmaximizing` is only cleared by a report that says "not
/// maximized", which the daemon does not send because the core already stores "false").
#[test]
fn rv3_user_maximize_shortly_after_unmaximize_is_tracked() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.cmd("toggle-maximize").unwrap();
    h.cmd("toggle-maximize").unwrap(); // Tessera ends the maximization (Unmaximize)
    assert!(!h.os[&a].info.flags.maximized);
    h.now += 500;
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a), "the user's maximization is ignored");
}

/// NEU-7 (Niedrig): a user-minimized sticky or scratchpad window loses its role.
#[test]
fn rv3_minimized_sticky_window_stays_sticky() {
    let mut h = Harness::single();
    h.spawn(1, "a.exe");
    let s = h.spawn(2, "s.exe");
    h.cmd("toggle-sticky").unwrap();
    assert!(matches!(h.wm.locate(s), Some(Location::Sticky(_))));
    h.user_minimize(s);
    h.user_restore(s);
    assert!(matches!(h.wm.locate(s), Some(Location::Sticky(_))), "now {:?}", h.wm.locate(s));
}

// --------------------------------------------------------------------------------------------
// REVIEW 3: extended property test (native maximize/restore by the user, configuration reload,
// daemon restart with session restore) with two additional oracles:
//  * a visible, natively maximized window in the tree is on the monitor of its workspace;
//  * a window that is minimized in the OS although neither the user nor the application did it
//    (Tessera minimized it) is still managed (otherwise it never returns to its workspace).
// --------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Op3 {
    Base(Op),
    NativeMaximize(u8),
    NativeRestore(u8),
    Reload,
    Restart,
    /// The user switches to another virtual desktop and back (the shell cloaks and uncloaks
    /// every visible window); the arrangement must be exactly the same afterwards.
    DesktopRoundTrip,
}

fn op3() -> impl Strategy<Value = Op3> {
    prop_oneof![
        12 => op().prop_map(Op3::Base),
        1 => (0u8..12).prop_map(Op3::NativeMaximize),
        1 => (0u8..12).prop_map(Op3::NativeRestore),
        1 => Just(Op3::Reload),
        1 => Just(Op3::Restart),
        1 => Just(Op3::DesktopRoundTrip),
    ]
}

fn rv3_monitor_rect_of(h: &Harness, r: &Rect) -> Option<Rect> {
    h.wm.monitor_for_rect(r).map(|mi| h.wm.monitors()[mi].info.rect)
}

fn rv3_assert_maximized_on_own_monitor(h: &Harness) {
    for (id, o) in &h.os {
        if !(o.visible && !o.minimized && o.info.flags.maximized) {
            continue;
        }
        if let Some(Location::Tiled { monitor: mi, workspace: wi, .. }) = h.wm.locate(*id)
            && h.wm.is_desired_visible(*id)
            && h.wm.monitors()[mi].workspaces[wi].tiling
        {
            assert_eq!(
                h.wm.monitor_for_rect(&o.info.rect),
                Some(mi),
                "maximized window {id} is shown on another monitor than its workspace ({:?})",
                o.info.rect
            );
        }
    }
}

fn rv3_assert_tessera_minimized_are_managed(h: &Harness, hiding: HidingBehaviour) {
    if hiding != HidingBehaviour::Minimize {
        return;
    }
    for (id, o) in &h.os {
        if o.minimized
            && o.visible
            && !h.user_minimized.contains(id)
            && !h.ambiguous_minimized.contains(id)
            && !h.app_hidden.contains(id)
        {
            assert!(h.wm.is_managed(*id), "window {id} was minimized by Tessera but is no longer managed");
        }
    }
}

fn rv3_restart(h: &mut Harness, hiding: HidingBehaviour, tessera_hidden: &BTreeSet<WindowId>) {
    h.flush();
    // A new daemon process: it adopts the windows the old one hid (the recovery list), but
    // knows nothing of the unmaximize requests it deferred.
    h.deferred_unmaximize.clear();
    // The daemon's recovery list: the windows the old instance hid and did not show or release
    // since (`exec_hidden`; a window Tessera hid and showed again is not on it, also when the
    // echoes were delayed), and those of the caller's list that are still on it.
    let tessera_hidden: BTreeSet<WindowId> = tessera_hidden
        .iter()
        .copied()
        .filter(|id| h.exec_hidden.contains(id))
        .chain(h.exec_hidden.iter().copied())
        .collect();
    let released: Vec<WindowId> = h.wm.released_minimized().collect();
    let session = h.wm.session();
    let alive: BTreeMap<WindowId, WindowInfo> =
        session.window_ids().into_iter().filter(|id| h.os.contains_key(id)).map(|id| (id, h.info(id))).collect();
    let monitors: Vec<MonitorInfo> = h.wm.monitors().iter().map(|m| m.info.clone()).collect();
    let mut wm = WindowManager::new(property_settings(hiding)).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(monitors), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    h.settle();
    // Initial enumeration (visible, not minimized, unmanaged).
    let ids: Vec<WindowId> = h.os.keys().copied().collect();
    for id in &ids {
        let o = &h.os[id];
        if o.visible && !o.minimized && !h.wm.is_managed(*id) {
            let info = h.info(*id);
            h.event(Event::WindowShown(info));
        }
    }
    // Crash recovery of the daemon: windows the previous instance hid and that were not taken
    // over again are shown.
    for id in &tessera_hidden {
        if let Some(o) = h.os.get(id)
            && (!o.visible || o.minimized)
            && !h.wm.is_managed(*id)
            && !h.user_minimized.contains(id)
        {
            h.apply(&Effect::Show(*id));
            h.settle();
        }
    }
    carry_over_released_minimized(h, &released);
    h.flush();
}

/// The daemon's start (`Manager::start`) for windows minimize-hiding kept minimized and whose
/// application hid them on top, which the old instance released (they stay on its recovery list):
/// the new instance restores them when their application shows them again.
fn carry_over_released_minimized(h: &mut Harness, released: &[WindowId]) {
    for id in released {
        if let Some(o) = h.os.get(id)
            && !o.visible
            && o.minimized
            && !h.wm.is_managed(*id)
        {
            let identity = crate::snapshot::SessionWindow::of(&h.info(*id));
            h.wm.adopt_released_minimized(identity);
        }
    }
}

fn run_ops3(hiding: HidingBehaviour, ops: &[Op3]) {
    let s = property_settings(hiding);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    // Windows Tessera hid or minimized (the daemon's recovery list).
    let mut tessera_hidden: BTreeSet<WindowId> = BTreeSet::new();
    for op in ops {
        match op {
            Op3::Base(Op::Delay(_) | Op::TimeJump | Op::SpawnBatched(_)) => {}
            Op3::Base(base) => run_one(&mut h, base),
            Op3::NativeMaximize(n) => {
                let id = w(u64::from(*n) + 1);
                // A fullscreen window has no title bar to maximize it with.
                if h.os_visible(id) && !h.os[&id].info.flags.maximized && !h.os[&id].info.flags.fullscreen {
                    let r = h.rect(id);
                    let m = rv3_monitor_rect_of(&h, &r)
                        .or_else(|| h.wm.monitors().iter().find(|m| m.info.primary).map(|m| m.info.rect))
                        .or_else(|| h.wm.monitors().first().map(|m| m.info.rect))
                        .unwrap_or(r);
                    let o = h.os.get_mut(&id).unwrap();
                    o.info.flags.maximized = true;
                    o.info.rect = m;
                    let info = h.info(id);
                    h.event(Event::WindowStateChanged(info));
                }
            }
            Op3::NativeRestore(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) && h.os[&id].info.flags.maximized {
                    h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                    let info = h.info(id);
                    h.event(Event::WindowStateChanged(info));
                }
            }
            Op3::Reload => {
                h.tick();
                h.wm.update_settings(property_settings(hiding), h.now).unwrap();
                h.settle();
            }
            Op3::Restart => {
                if std::env::var_os("RV3_NO_RESTART").is_none() {
                    rv3_restart(&mut h, hiding, &tessera_hidden);
                }
            }
            Op3::DesktopRoundTrip => {
                // Windows their application hid while minimize-hiding kept them minimized are
                // released when they would come into view (also transiently while the windows
                // around them are parked); they are not part of the comparison.
                if !h.wm.is_paused() && h.wm.app_hidden.is_empty() {
                    let before = arrangement(&h);
                    rv3_virtual_desktop_round_trip(&mut h);
                    assert_eq!(arrangement(&h), before, "a virtual desktop round trip changed the arrangement");
                } else {
                    rv3_virtual_desktop_round_trip(&mut h);
                }
            }
        }
        // The daemon's recovery list: windows Tessera hid (not the ones the user minimized).
        for (id, v) in &h.wm.known_visible {
            if !*v && h.wm.windows.get(id).is_some_and(|m| m.minimized.is_none()) {
                tessera_hidden.insert(*id);
            }
        }
        tessera_hidden.retain(|id| h.os.get(id).is_some_and(|o| !o.visible || o.minimized));
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        h.assert_no_lost_windows();
        h.assert_user_intent();
        rv3_assert_tessera_minimized_are_managed(&h, hiding);
        if !h.wm.is_paused() {
            h.assert_consistent();
            rv3_assert_maximized_on_own_monitor(&h);
        }
    }
}

/// One base operation (same semantics as in `run_ops`, all echoes delivered immediately).
fn run_one(h: &mut Harness, op: &Op) {
    match op {
        Op::Spawn(n) => {
            let id = w(u64::from(*n) + 1);
            if !h.os.contains_key(&id) {
                h.spawn(u64::from(*n) + 1, &format!("app{n}.exe"));
            }
        }
        Op::Destroy(n) => {
            let id = w(u64::from(*n) + 1);
            if h.os.contains_key(&id) {
                h.destroy(id);
            }
        }
        Op::AppHide(n) => {
            let id = w(u64::from(*n) + 1);
            if h.os.get(&id).is_some_and(|o| o.visible) {
                h.app_hide(id);
            }
        }
        Op::AppShow(n) => {
            let id = w(u64::from(*n) + 1);
            if h.os.get(&id).is_some_and(|o| !o.visible) {
                h.os.get_mut(&id).unwrap().visible = true;
                h.app_hidden.remove(&id);
                h.notify(Echo::Shown(id));
            }
        }
        Op::Click(n) => h.click(w(u64::from(*n) + 1)),
        Op::Minimize(n) => {
            let id = w(u64::from(*n) + 1);
            if h.os.get(&id).is_some_and(|o| o.visible && !o.minimized) {
                h.user_minimize(id);
            }
        }
        Op::Restore(n) => {
            let id = w(u64::from(*n) + 1);
            // Only windows with a taskbar button can be restored by the user (not hidden ones).
            if h.os.get(&id).is_some_and(|o| o.minimized && o.visible) {
                h.user_restore(id);
            }
        }
        Op::Drag(n, dx, dy) => {
            let id = w(u64::from(*n) + 1);
            if h.os_visible(id) {
                let r = h.rect(id);
                let moved = Rect::new(r.x + i32::from(*dx), r.y + i32::from(*dy), r.width, r.height);
                // Windows restores a maximized window when it is dragged.
                h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                h.os.get_mut(&id).unwrap().info.rect = moved;
                h.event(Event::MoveResizeStarted(id));
                h.event(Event::MoveResizeEnded { window: id, rect: moved, cursor: moved.center() });
            }
        }
        Op::Cmd(i) => {
            if COMMANDS[*i].starts_with("focus-app") && h.wm.is_managed(w(4)) {
                // Explicitly restores the (managed) app3 window.
                h.user_minimized.remove(&w(4));
            }
            let _ = h.cmd(COMMANDS[*i]);
        }
        Op::DragResize(n, dw, dh) => {
            let id = w(u64::from(*n) + 1);
            if h.os_visible(id) && !h.os[&id].info.flags.maximized {
                let r = h.rect(id);
                let resized =
                    Rect::new(r.x, r.y, (r.width + i32::from(*dw)).max(50), (r.height + i32::from(*dh)).max(50));
                h.os.get_mut(&id).unwrap().info.rect = resized;
                h.event(Event::MoveResizeStarted(id));
                h.event(Event::MoveResizeEnded {
                    window: id,
                    rect: resized,
                    cursor: Point::new(resized.right(), resized.bottom()),
                });
            }
        }
        Op::DpiDrag(n) => {
            let id = w(u64::from(*n) + 1);
            if h.os_visible(id) {
                let r = h.rect(id);
                let target = if r.x >= 1000 { Point::new(300, 300) } else { Point::new(1300, 300) };
                let moved = Rect::new(target.x - 100, target.y - 50, r.width * 5 / 4, r.height * 5 / 4);
                h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                h.os.get_mut(&id).unwrap().info.rect = moved;
                h.event(Event::MoveResizeStarted(id));
                h.event(Event::MoveResizeEnded { window: id, rect: moved, cursor: target });
            }
        }
        Op::Monitors(k) => {
            let list = match k {
                0 => vec![monitor("A", 0, 1000, 800)],
                1 => vec![monitor("B", 1000, 1000, 800)],
                2 => vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)],
                _ => vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800), monitor("C", -1280, 1280, 1024)],
            };
            h.event(Event::MonitorsChanged(list));
        }
        Op::Fullscreen(n) => h.toggle_fullscreen(w(u64::from(*n) + 1)),
        Op::Delay(_) | Op::TimeJump | Op::SpawnBatched(_) => {}
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300),
        .. ProptestConfig::default()
    })]

    #[test]
    fn rv3_random_sessions_ext_hide(ops in proptest::collection::vec(op3(), 1..60)) {
        run_ops3(HidingBehaviour::Hide, &ops);
    }

    #[test]
    fn rv3_random_sessions_ext_minimize(ops in proptest::collection::vec(op3(), 1..60)) {
        run_ops3(HidingBehaviour::Minimize, &ops);
    }
}

/// NEU-8 (Niedrig): a window that joins a workspace with tiling disabled on another monitor is
/// not moved there; it stays on the old monitor but is hidden and shown with the other monitor's
/// workspace.
#[test]
fn rv3_window_on_non_tiling_workspace_of_other_monitor() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    h.cmd("toggle-tiling").unwrap();
    h.cmd("focus-monitor 0").unwrap();
    let a = h.spawn(1, "a.exe");
    h.cmd("move-to-monitor 1").unwrap();
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1));
    assert_eq!(h.wm.monitor_for_rect(&h.rect(a)), Some(1), "a stays on monitor A: {:?}", h.rect(a));
}

/// NEU-9 (Niedrig): a minimized window whose workspace was closed (or renamed) is restored to a
/// workspace with the same name on ANOTHER monitor (default names exist on every monitor)
/// instead of its own monitor.
#[test]
fn rv3_minimized_window_restores_on_its_own_monitor() {
    let mut h = Harness::dual();
    h.cmd("focus-workspace 2").unwrap(); // "3" on monitor A
    let a = h.spawn(1, "a.exe");
    h.user_minimize(a);
    h.cmd("close-workspace").unwrap();
    h.user_restore(a);
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(0), "a jumped to monitor B: {:?}", h.workspace_of(a));
}

/// Reviewer micro benchmark (release, --ignored --nocapture): 300 windows, 3 monitors, 200 regex
/// title rules.
#[test]
#[ignore]
fn rv3_perf() {
    use std::time::Instant;
    let mut s = settings();
    s.rules = (0..200)
        .map(|i| Rule {
            title: Some(Matcher::Pattern(crate::rules::Pattern {
                regex: Some(format!("^Report {i} .* draft$")),
                ..crate::rules::Pattern::default()
            })),
            action: Some(RuleAction::Float),
            ..Rule::default()
        })
        .collect();
    let mut h = Harness::new(
        s,
        vec![monitor("A", 0, 1920, 1080), monitor("B", 1920, 1920, 1080), monitor("C", 3840, 1920, 1080)],
    );
    for i in 0..300u64 {
        let mi = (i % 3) as usize;
        let ws = ((i / 3) % 5) as usize;
        h.tick();
        h.wm.execute(&Command::FocusMonitorWorkspace(mi, ws), h.now).unwrap();
        h.settle();
        h.spawn(i + 1, &format!("app{i}.exe"));
    }
    assert_eq!(h.wm.managed_windows().count(), 300);
    let n = 2000u32;
    let bench = |h: &mut Harness, name: &str, f: &mut dyn FnMut(&mut Harness, u32)| {
        let t = Instant::now();
        for i in 0..n {
            f(h, i);
            let _ = h.wm.take_effects();
        }
        eprintln!("{name:<45} {:>8.2} µs", t.elapsed().as_secs_f64() * 1e6 / f64::from(n));
    };
    let managed = w(150);
    bench(&mut h, "title change, managed window", &mut |h, i| {
        let mut info = h.info(managed);
        info.title = format!("t{i}");
        h.now += 1;
        h.wm.handle_event(Event::WindowTitleChanged(info), h.now);
    });
    let unmanaged = WindowInfo {
        id: w(9999),
        title: "x".into(),
        exe: "tool.exe".into(),
        flags: WindowFlags { visible: true, tool_window: true, caption: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    bench(&mut h, "title change, unmanaged window", &mut |h, i| {
        let mut info = unmanaged.clone();
        info.title = format!("u{i}");
        h.now += 1;
        h.wm.handle_event(Event::WindowTitleChanged(info), h.now);
    });
    bench(&mut h, "mouse entered (no-op)", &mut |h, _| {
        h.now += 1;
        h.wm.handle_event(Event::MouseEnteredWindow(managed), h.now);
    });
    bench(&mut h, "workspace switch (focus-workspace 0/1)", &mut |h, i| {
        h.now += 1;
        let _ = h.wm.execute(&Command::FocusWorkspace((i % 2) as usize), h.now);
    });
    bench(&mut h, "focus event", &mut |h, i| {
        let id = w(u64::from(i % 300) + 1);
        let info = h.info(id);
        h.now += 1;
        h.wm.handle_event(Event::WindowFocused(Some(info)), h.now);
    });
    let n2 = 50u32;
    let t = Instant::now();
    for i in 0..n2 {
        h.now += 1;
        let _ = h.wm.execute(&Command::parse(&format!("float-rule exe rt{i}.exe")).unwrap(), h.now);
        let _ = h.wm.take_effects();
    }
    eprintln!(
        "{:<45} {:>8.2} µs",
        "add runtime rule (re-evaluates 300 windows)",
        t.elapsed().as_secs_f64() * 1e6 / f64::from(n2)
    );
    let t = Instant::now();
    for _ in 0..200 {
        std::hint::black_box(h.wm.snapshot());
    }
    eprintln!("{:<45} {:>8.2} µs", "snapshot()", t.elapsed().as_secs_f64() * 1e6 / 200.0);
    let t = Instant::now();
    for _ in 0..200 {
        std::hint::black_box(h.wm.session());
    }
    eprintln!("{:<45} {:>8.2} µs", "session()", t.elapsed().as_secs_f64() * 1e6 / 200.0);
}

/// Verification of H-A with minimize-hiding (expected to pass).
#[test]
fn rv3_verify_h_a_minimize_hiding() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    h.user_minimize(a);
    assert!(h.os[&a].minimized);
    assert!(h.wm.windows[&a].minimized.is_some());
    h.assert_user_intent();
    h.user_restore(a);
    assert!(h.os_visible(a));
    assert!(h.wm.locate(a).is_some());
    h.assert_consistent();
}

/// Verification of M-D (b) for a disconnected monitor and for workspaces removed by a reload
/// (expected to pass).
#[test]
fn rv3_verify_m_d_monitor_removal_and_reload() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let a = h.spawn(1, "a.exe");
    rv3_maximize_natively_at(&mut h, a, Rect::new(1000, 0, 1000, 800));
    h.tick();
    h.wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let effects = h.wm.take_effects();
    assert!(effects.contains(&Effect::Unmaximize(a)), "{effects:?}");

    let mut h = Harness::single();
    h.cmd("focus-workspace 4").unwrap();
    let b = h.spawn(2, "b.exe");
    rv3_maximize_natively_at(&mut h, b, Rect::new(0, 0, 1000, 800));
    let mut s = settings();
    s.general.default_workspaces = vec!["1".into(), "2".into()];
    h.tick();
    h.wm.update_settings(s, h.now).unwrap();
    let effects = h.wm.take_effects();
    // The workspace of b is no longer configured but keeps its windows (and b its maximization).
    assert!(!effects.contains(&Effect::Unmaximize(b)), "{effects:?}");
    assert_eq!(h.workspace_of(b), Some((0, 2)));
    assert_eq!(h.wm.monitors()[0].workspaces[2].name, "5");
    assert_eq!(h.wm.monitors()[0].workspaces[2].maximized, Some(b));
}

/// N-6 of review 2: with minimize-hiding, an application that hides and shows a window Tessera
/// minimized (inactive workspace) must not leave it minimized and unmanaged.
#[test]
fn rv3_n6_app_hide_show_of_tessera_minimized_window() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("send-to-workspace 1").unwrap();
    h.app_hide(b);
    h.os.get_mut(&b).unwrap().visible = true;
    h.app_hidden.remove(&b);
    h.notify(Echo::Shown(b));
    assert!(h.wm.is_managed(b), "b is minimized and no longer managed (never returns to workspace 2)");
}

/// A window dragged from a workspace without tiling onto another monitor joins that monitor's
/// workspace and stays where it was dropped (it is not put back on its old monitor).
#[test]
fn drag_from_non_tiling_workspace_to_another_monitor() {
    let mut h = Harness::dual();
    h.cmd("toggle-tiling").unwrap();
    let a = h.spawn(1, "a.exe");
    let dropped = Rect::new(1200, 100, 400, 300);
    h.event(Event::MoveResizeStarted(a));
    h.os.get_mut(&a).unwrap().info.rect = dropped;
    h.event(Event::MoveResizeEnded { window: a, rect: dropped, cursor: dropped.center() });
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1));
    assert_eq!(h.wm.monitor_for_rect(&h.rect(a)), Some(1), "monitor B tiles it: {:?}", h.rect(a));
    // Between two workspaces without tiling the window stays where it was dropped.
    let mut h = Harness::dual();
    h.cmd("toggle-tiling").unwrap();
    h.cmd("focus-monitor 1").unwrap();
    h.cmd("toggle-tiling").unwrap();
    h.cmd("focus-monitor 0").unwrap();
    let a = h.spawn(1, "a.exe");
    h.event(Event::MoveResizeStarted(a));
    h.os.get_mut(&a).unwrap().info.rect = dropped;
    h.event(Event::MoveResizeEnded { window: a, rect: dropped, cursor: dropped.center() });
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1));
    assert_eq!(h.rect(a), dropped, "left where it was dropped");
}

/// Containers, floating windows, sticky and scratchpad windows of every workspace.
fn arrangement(h: &Harness) -> Vec<String> {
    let mut out = Vec::new();
    for m in h.wm.monitors() {
        for ws in &m.workspaces {
            let containers: Vec<(Vec<WindowId>, WindowId)> =
                ws.containers().iter().map(|c| (c.windows().to_vec(), c.focused_window())).collect();
            let mut floating: Vec<WindowId> = ws.floating.iter().map(|f| f.id).collect();
            floating.sort();
            out.push(format!("{}:{containers:?}/{floating:?}", ws.name));
        }
    }
    let mut sticky = h.wm.sticky.clone();
    sticky.sort();
    let mut scratchpad = h.wm.scratchpad.clone();
    scratchpad.sort();
    out.push(format!("sticky {sticky:?} scratchpad {scratchpad:?} shown {:?}", h.wm.scratchpad_visible));
    out
}

/// Review 3 P-1: rules added at runtime are compiled one by one and evaluated incrementally;
/// the outcome is the same as a full evaluation.
#[test]
fn runtime_rules_are_appended_incrementally() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("float-rule exe a.exe").unwrap();
    h.cmd("workspace-rule exe a.exe 0 2").unwrap();
    h.cmd("float-rule title \"Picture\"").unwrap();
    let full = h.wm.rules.evaluate(&h.wm.windows[&a].info);
    assert_eq!(h.wm.windows[&a].rule, full);
    assert_eq!(full.action, Some(RuleAction::Float));
    assert_eq!(h.workspace_of(a), Some((0, 2)), "the enforced workspace rule moved it");
}

/// Community rules are the layer below the configured and runtime rules: new windows follow
/// them, managed windows are evaluated again, and a configured rule's action always wins.
#[test]
fn community_rules_are_a_base_layer() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("mine.exe".into())),
        action: Some(RuleAction::Manage),
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "calc.exe");
    let community = |exe: &str, action| Rule { exe: Some(Matcher::Equals(exe.into())), action, ..Rule::default() };
    h.wm.set_community_rules(&[
        community("calc.exe", Some(RuleAction::Float)),
        community("mine.exe", Some(RuleAction::Ignore)),
        community("ghost.exe", Some(RuleAction::Ignore)),
    ])
    .unwrap();
    assert_eq!(h.wm.windows[&a].rule.action, Some(RuleAction::Float), "managed windows are evaluated again");
    let mine = h.spawn(2, "mine.exe");
    assert!(h.wm.windows.contains_key(&mine), "the configured manage rule wins over the community ignore");
    let ghost = h.spawn(3, "ghost.exe");
    assert!(!h.wm.windows.contains_key(&ghost), "the community ignore applies");
    // Runtime rules come after both layers; the community layer survives a reload.
    h.cmd("float-rule exe mine.exe").unwrap();
    assert_eq!(h.wm.windows[&mine].rule.action, Some(RuleAction::Float));
    h.wm.update_settings(h.wm.settings().clone(), h.now).unwrap();
    assert_eq!(h.wm.community_rules().len(), 3);
    assert_eq!(h.wm.windows[&a].rule.action, Some(RuleAction::Float));
    h.wm.set_community_rules(&[]).unwrap();
    assert_eq!(h.wm.windows[&a].rule.action, None);
}

/// Review 8 P8-N1: a new version of the community rules releases managed windows it ignores
/// now and floats tiled windows it floats now; the compiled layer is shared by reloads and
/// runtime rules instead of being compiled again.
#[test]
fn a_new_community_layer_releases_and_floats_managed_windows() {
    let mut h = Harness::single();
    let ghost = h.spawn(1, "ghost.exe");
    let calc = h.spawn(2, "calc.exe");
    let other = h.spawn(3, "other.exe");
    assert!(matches!(h.wm.locate(calc), Some(Location::Tiled { .. })));
    let community = |exe: &str, action| Rule { exe: Some(Matcher::Equals(exe.into())), action, ..Rule::default() };
    let layer = Arc::new(
        RuleLayer::compile(&[
            community("ghost.exe", Some(RuleAction::Ignore)),
            community("calc.exe", Some(RuleAction::Float)),
        ])
        .unwrap(),
    );
    h.wm.set_community_layer(Arc::clone(&layer)).unwrap();
    h.settle();
    assert!(!h.wm.is_managed(ghost), "released");
    assert!(h.os_visible(ghost), "a released window stays visible");
    assert!(matches!(h.wm.locate(calc), Some(Location::Floating { .. })), "floated");
    assert!(matches!(h.wm.locate(other), Some(Location::Tiled { .. })), "unchanged");
    h.assert_consistent();
    // Reloads and runtime rules reuse the compiled layer.
    h.wm.update_settings(h.wm.settings().clone(), h.now).unwrap();
    assert!(Arc::ptr_eq(h.wm.community_rules(), &layer));
    h.cmd("float-rule exe other.exe").unwrap();
    assert!(Arc::ptr_eq(h.wm.community_rules(), &layer));
    assert!(Arc::ptr_eq(h.wm.rules.base(), &layer));
}

/// Review 8 P8-M1: a configured rule that only places an application wins over a community
/// `ignore` of it: the window is managed and placed.
#[test]
fn a_placement_rule_wins_over_a_community_ignore() {
    let mut s = settings();
    s.monitors = vec![MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("main"), WorkspaceSettings::named("chat")],
        ..MonitorSettings::default()
    }];
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("Zoom.exe".into())),
        workspace: Some(WorkspaceRef::Name("chat".into())),
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.wm.set_community_rules(&[Rule {
        exe: Some(Matcher::Equals("zoom.exe".into())),
        action: Some(RuleAction::Ignore),
        ..Rule::default()
    }])
    .unwrap();
    let zoom = h.spawn(1, "Zoom.exe");
    assert_eq!(h.workspace_of(zoom), Some((0, 1)), "managed and placed by the user's rule");
}

/// P8v3-N1: a window that a community `ignore` keeps ignored although a rule of yours wants it
/// managed (the rule names the executable, the community rule the class, as Unity's
/// `UnityWndClass`) is noted for the log once per executable and class, until the rules change.
#[test]
fn a_window_kept_ignored_by_a_community_rule_is_noted() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("MyUnityTool.exe".into())),
        action: Some(RuleAction::Tile),
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.wm.set_community_rules(&[Rule {
        name: Some("Unity".into()),
        class: Some(Matcher::Equals("UnityWndClass".into())),
        action: Some(RuleAction::Ignore),
        ..Rule::default()
    }])
    .unwrap();
    let unity = |i: &mut WindowInfo| i.class = "UnityWndClass".into();
    let tool = h.spawn_with(1, "MyUnityTool.exe", unity);
    assert!(!h.wm.is_managed(tool), "the community rule keeps it ignored");
    let noted = || ("myunitytool.exe".to_owned(), "UnityWndClass".to_owned());
    assert_eq!(h.wm.kept_noted.iter().cloned().collect::<Vec<_>>(), [noted()]);
    // A second window of the application is not noted again; other ignored windows are not
    // noted at all (no rule of yours wants them managed).
    h.spawn_with(2, "MyUnityTool.exe", unity);
    h.spawn_with(3, "game.exe", unity);
    assert_eq!(h.wm.kept_noted.len(), 1);
    // A changed configuration starts over; a rule with the class lifts the `ignore`.
    let mut s = h.wm.settings().clone();
    s.rules[0].class = Some(Matcher::Equals("UnityWndClass".into()));
    h.wm.update_settings(s, h.now).unwrap();
    assert!(h.wm.kept_noted.is_empty());
    let tiled = h.spawn_with(4, "MyUnityTool.exe", unity);
    assert!(h.wm.is_managed(tiled));
    assert!(h.wm.kept_noted.is_empty());
}

/// Review 3 R-1: clear-workspace-rules also removes rules that target the workspace by name.
#[test]
fn clear_workspace_rules_removes_named_rules_too() {
    let mut h = Harness::single();
    h.cmd("named-workspace-rule exe a.exe 3").unwrap();
    h.cmd("workspace-rule exe b.exe 0 2").unwrap();
    h.cmd("workspace-rule exe c.exe 0 1").unwrap();
    assert_eq!(h.wm.runtime_rules.len(), 3);
    h.cmd("clear-workspace-rules 0 2").unwrap();
    assert_eq!(h.wm.runtime_rules.len(), 1, "{:?}", h.wm.runtime_rules);
}

/// A locked container that moved down while its neighbour was on another virtual desktop
/// returns to its index when the neighbour comes back.
#[test]
fn desktop_round_trip_keeps_locked_container_index() {
    let s = property_settings(HidingBehaviour::Hide);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(4, "a.exe");
    let b = h.spawn(1, "b.exe");
    h.cmd("toggle-window-container-behaviour").unwrap();
    h.cmd("toggle-lock").unwrap();
    h.spawn(2, "c.exe");
    let before = arrangement(&h);
    assert!(h.wm.monitors()[0].workspaces[0].containers().iter().any(|c| c.locked && c.contains(b)));
    assert!(h.wm.is_managed(a));
    rv3_virtual_desktop_round_trip(&mut h);
    assert_eq!(arrangement(&h), before);
}

/// A natively maximized window whose rectangle lies on no connected monitor (it was left on a
/// monitor that is gone) is restored and tiled on the monitor of its workspace.
#[test]
fn maximized_window_on_no_monitor_is_released() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    // The application (not Tessera) puts it where no monitor is, still maximized.
    rv3_maximize_natively_at(&mut h, a, Rect::new(5000, 0, 1000, 800));
    h.cmd("retile").unwrap();
    h.flush();
    assert_eq!(h.wm.monitor_for_rect(&h.rect(a)), Some(0), "a is still off-screen: {:?}", h.rect(a));
}

/// N-6 (variant): the application hid a window minimize-hiding kept minimized and its workspace
/// became visible (the window is released instead of shown); when the application shows it
/// again, Tessera undoes its own minimize and manages the window.
#[test]
fn released_app_hidden_window_is_restored_when_shown_again() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("send-to-workspace 1").unwrap();
    assert!(h.os[&b].minimized, "minimize-hiding minimized b");
    h.app_hide(b);
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.wm.is_managed(b), "released instead of shown");
    assert!(!h.os[&b].visible, "the application's hide is kept");
    h.os.get_mut(&b).unwrap().visible = true;
    h.app_hidden.remove(&b);
    h.notify(Echo::Shown(b));
    assert!(!h.os[&b].minimized, "Tessera's minimize was undone");
    assert!(h.wm.is_managed(b));
}

// --------------------------------------------------------------------------------------------
// Regression tests for the findings of the daemon's asynchronous desktop simulation
// (`crates/daemon/src/manager/sim.rs`). Windows executes requests asynchronously: when a
// notification arrives, the window may still look as it did before Tessera's latest request.
// --------------------------------------------------------------------------------------------

fn hiding(mode: HidingBehaviour) -> WmSettings {
    let mut s = settings();
    s.general.window_hiding = mode;
    s
}

/// Feeds an event; the resulting requests are not applied to the simulated OS (they are still
/// queued for the applications).
fn event_queued(h: &mut Harness, e: Event) -> Vec<Effect> {
    h.tick();
    h.wm.handle_event(e, h.now);
    h.wm.take_effects()
}

/// Executes a command; the resulting requests are not applied yet.
fn cmd_queued(h: &mut Harness, c: &str) -> Vec<Effect> {
    h.tick();
    h.wm.execute(&Command::parse(c).unwrap(), h.now).unwrap();
    h.wm.take_effects()
}

/// A show (or restore) notification that arrives while Tessera's own hide request is still
/// queued, the window still looking visible, predates the request. It used to be taken for the
/// window showing itself: Tessera followed it to its workspace and believed it visible, and the
/// hide that ran afterwards left it hidden for good.
#[test]
fn sim_show_notification_before_tesseras_hide_ran_is_stale() {
    for mode in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let mut h = Harness::new(hiding(mode), vec![monitor("A", 0, 1000, 800)]);
        let a = h.spawn(1, "a.exe");
        assert!(cmd_queued(&mut h, "focus-workspace 1").contains(&Effect::Hide(a)));
        let info = h.info(a);
        let event = match mode {
            HidingBehaviour::Hide => Event::WindowShown(info),
            HidingBehaviour::Minimize => Event::WindowRestored(info),
        };
        event_queued(&mut h, event);
        assert_eq!(h.wm.monitors()[0].focused_workspace, 1, "{mode:?}: followed a stale notification");
        assert!(h.wm.hidden_windows().any(|w| w == a), "{mode:?}");
    }
}

/// While paused the tree changes without effects: a window of a workspace that became inactive
/// is still visible. When its application hides it (closed to the tray), that is not Tessera's
/// hide; it used to be recorded as one, and Tessera showed the window again later.
#[test]
fn sim_application_hiding_a_window_while_paused_is_not_tesseras_hide() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-pause").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    assert!(h.os_visible(a));
    h.app_hide(a);
    assert!(!h.wm.is_managed(a));
    h.cmd("toggle-pause").unwrap();
    h.cmd("focus-workspace 0").unwrap();
    assert!(!h.os[&a].visible, "the application's tray window was shown");
}

/// The shell cloaks a window (a switch of the virtual desktop) while Tessera's hide request for
/// it is still queued. The cloak notification must not consume the expectation of the hide (the
/// window is parked instead): the uncloak would look like the window showing itself, and the
/// hide like the application's.
#[test]
fn sim_cloak_notification_is_not_the_echo_of_tesseras_hide() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    assert!(cmd_queued(&mut h, "focus-workspace 1").contains(&Effect::Hide(a)));
    h.os.get_mut(&a).unwrap().info.flags.cloaked = true;
    let cloaked = h.info(a);
    event_queued(&mut h, Event::WindowHidden(cloaked));
    h.os.get_mut(&a).unwrap().info.flags.cloaked = false;
    let uncloaked = h.info(a);
    event_queued(&mut h, Event::WindowShown(uncloaked));
    // The application processes the hide now.
    h.os.get_mut(&a).unwrap().visible = false;
    let hidden = h.info(a);
    event_queued(&mut h, Event::WindowHidden(hidden));
    assert!(h.wm.is_managed(a), "hidden by Tessera, but no longer managed");
    assert!(h.wm.hidden_windows().any(|w| w == a));
    assert_eq!(h.wm.monitors()[0].focused_workspace, 1);
}

/// `window_hiding` changed from "minimize" to "hide" while a window was hidden by minimizing.
/// When its application then hid it (closed to the tray), the notification was taken for the
/// echo of a hide of Tessera's (hide-hiding uses `SW_HIDE`), and Tessera showed the window
/// again with its workspace. Minimizing never makes a window invisible: the window is released
/// like any window minimize-hiding keeps minimized that its application hid.
#[test]
fn sim_hide_notification_of_a_window_tessera_minimized_is_the_applications() {
    let mut h = Harness::new(hiding(HidingBehaviour::Minimize), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    assert!(h.os[&a].minimized);
    h.tick();
    h.wm.update_settings(hiding(HidingBehaviour::Hide), h.now).unwrap();
    h.hiding = HidingBehaviour::Hide;
    h.settle();
    h.app_hide(a);
    h.cmd("focus-workspace 0").unwrap();
    assert!(!h.wm.is_managed(a), "released instead of shown");
    assert!(!h.os[&a].visible, "the application's hide was taken for Tessera's");
}

/// A window hidden with `SW_HIDE` by an instance that used hide-hiding, adopted from its session
/// by an instance that uses minimize-hiding (the configuration changed before a crash or a
/// restart): it was taken for a window its application hid on top of Tessera's minimize, and
/// released instead of shown when its workspace became visible. It stayed hidden for good.
#[test]
fn sim_window_hidden_by_a_previous_hide_hiding_instance_is_shown_again() {
    let mut h = Harness::new(hiding(HidingBehaviour::Hide), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os[&a].visible);
    let session = h.wm.session();
    assert!(session.hidden.contains(&a));
    let mut h2 = Harness::new(hiding(HidingBehaviour::Minimize), vec![monitor("A", 0, 1000, 800)]);
    h2.os = h.os.clone();
    let alive: BTreeMap<WindowId, WindowInfo> = h2.os.keys().map(|k| (*k, h2.info(*k))).collect();
    h2.wm.restore_session(&session, &alive);
    h2.settle();
    // (The executor shows a window the way it is hidden; the harness only models Tessera's own.)
    let effects = cmd_queued(&mut h2, "focus-workspace 0");
    assert!(h2.wm.is_managed(a), "released");
    assert!(effects.contains(&Effect::Show(a)), "left hidden: {effects:?}");
}

/// With minimize-hiding Tessera hid a window whose application had hidden it a moment before
/// (the notification was still on its way). The executor does not minimize invisible windows,
/// so the minimize was never echoed; while it was still expected, the application showing the
/// window again looked like a stale notification, and the window stayed on screen although
/// Tessera believed it hidden. (Also when the application showed the window again before the
/// hide notification was processed.)
#[test]
fn sim_application_showing_a_window_whose_minimize_was_skipped_is_not_stale() {
    for shown_before_noticed in [false, true] {
        let mut h = Harness::new(hiding(HidingBehaviour::Minimize), vec![monitor("A", 0, 1000, 800)]);
        let a = h.spawn(1, "a.exe");
        // The application hides the window; Tessera has not heard of it yet.
        h.os.get_mut(&a).unwrap().visible = false;
        assert!(cmd_queued(&mut h, "focus-workspace 1").contains(&Effect::Hide(a)));
        if shown_before_noticed {
            h.os.get_mut(&a).unwrap().visible = true;
        }
        let hidden = h.info(a);
        event_queued(&mut h, Event::WindowHidden(hidden));
        // The application shows it again.
        h.os.get_mut(&a).unwrap().visible = true;
        let shown = h.info(a);
        let effects = event_queued(&mut h, Event::WindowShown(shown));
        let believed_hidden = h.wm.hidden_windows().any(|w| w == a);
        assert!(
            !believed_hidden || effects.contains(&Effect::Hide(a)),
            "{shown_before_noticed}: on screen but believed hidden: {effects:?}"
        );
    }
}
/// With minimize-hiding Tessera minimized a window to hide it; the hiding behaviour was switched
/// to "hide" before the (slow) application's minimize notification arrived, after its
/// expectation had expired. It was taken for the user's minimize: the window left its workspace
/// and stayed minimized when Tessera stopped.
#[test]
fn sim_late_minimize_echo_after_switching_to_hide_hiding_is_tesseras() {
    let mut h = Harness::new(hiding(HidingBehaviour::Minimize), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    assert!(cmd_queued(&mut h, "focus-workspace 1").contains(&Effect::Hide(a)));
    h.tick();
    h.wm.update_settings(hiding(HidingBehaviour::Hide), h.now).unwrap();
    assert!(!h.wm.take_effects().contains(&Effect::Show(a)));
    // The application processes the minimize late.
    h.now += 3_000;
    h.os.get_mut(&a).unwrap().minimized = true;
    let minimized = h.info(a);
    event_queued(&mut h, Event::WindowMinimized(minimized));
    assert!(h.wm.hidden_windows().any(|w| w == a), "taken for the user's minimize");
    assert!(h.wm.shutdown_effects().contains(&Effect::Show(a)), "left minimized at the stop");
}

/// A window hidden with `SW_HIDE` before the switch to minimize-hiding is shown with
/// `SW_SHOWNA`, which reports a show; Tessera expected a restore (the echo of a show with
/// minimize-hiding). The stale expectation swallowed the next genuine restore (the application
/// restoring the window after Tessera minimized it again), and the window stayed on screen
/// although Tessera believed it hidden.
#[test]
fn sim_show_of_a_window_hidden_before_switching_to_minimize_hiding_expects_its_echo() {
    let mut h = Harness::new(hiding(HidingBehaviour::Hide), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os[&a].visible);
    h.tick();
    h.wm.update_settings(hiding(HidingBehaviour::Minimize), h.now).unwrap();
    h.wm.take_effects();
    // Shown with `SW_SHOWNA`.
    assert!(cmd_queued(&mut h, "focus-workspace 0").contains(&Effect::Show(a)));
    h.os.get_mut(&a).unwrap().visible = true;
    let shown = h.info(a);
    event_queued(&mut h, Event::WindowShown(shown));
    // Hidden again by minimizing.
    assert!(cmd_queued(&mut h, "focus-workspace 1").contains(&Effect::Hide(a)));
    h.os.get_mut(&a).unwrap().minimized = true;
    let minimized = h.info(a);
    event_queued(&mut h, Event::WindowMinimized(minimized));
    // The application restores it.
    h.os.get_mut(&a).unwrap().minimized = false;
    let restored = h.info(a);
    let effects = event_queued(&mut h, Event::WindowRestored(restored));
    let believed_hidden = h.wm.hidden_windows().any(|w| w == a);
    assert!(!believed_hidden || effects.contains(&Effect::Hide(a)), "on screen but believed hidden: {effects:?}");
}
/// Review of phase 3, attempt 3 (R3-2a, minimal case of the daemon's simulation): Tessera hid a
/// window with `SW_HIDE`, its application showed it and the user minimized it; Tessera processed
/// the show notification while the window was visible and minimized. Its application then hid it
/// again (closed to the tray) before the minimize notification was processed. That minimize was
/// taken for the user minimizing a window Tessera had just hidden, and Tessera showed the window
/// again (as a taskbar button).
#[test]
fn p3v3_window_shown_minimized_after_tesseras_hide_is_not_shown_again() {
    let mut h = Harness::new(hiding(HidingBehaviour::Hide), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os[&a].visible);
    // Its application shows it, the user minimizes it.
    let o = h.os.get_mut(&a).unwrap();
    o.visible = true;
    o.minimized = true;
    let shown = h.info(a);
    let effects = event_queued(&mut h, Event::WindowShown(shown));
    assert!(!effects.contains(&Effect::Show(a)), "{effects:?}");
    // Its application hides it again.
    h.os.get_mut(&a).unwrap().visible = false;
    let hidden = h.info(a);
    let effects = event_queued(&mut h, Event::WindowMinimized(hidden.clone()));
    assert!(!effects.contains(&Effect::Show(a)), "Tessera shows a window its application hid: {effects:?}");
    event_queued(&mut h, Event::WindowHidden(hidden));
    assert!(!h.wm.is_managed(a), "its application hid it");
    assert!(!h.wm.shutdown_effects().contains(&Effect::Show(a)));
}

/// Review of phase 3, attempt 3 (R3-2b, minimal case of the daemon's simulation): a window
/// Tessera hid is on another virtual desktop (cloaked). Two quick workspace switches show it and
/// hide it again; the show notification is processed while the second hide is still queued (the
/// window looks visible and cloaked). The window was parked as one that is shown on another
/// desktop, so the core forgot that Tessera hides it: neither the stop nor a crash recovery
/// showed it again after the hide ran.
#[test]
fn p3v3_cloaked_window_shown_and_hidden_again_stays_hidden_by_tessera() {
    let mut h = Harness::new(hiding(HidingBehaviour::Hide), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    // The shell moves it to another virtual desktop (a cloaked window that is not visible is
    // reported as hidden).
    h.os.get_mut(&a).unwrap().info.flags.cloaked = true;
    let cloaked = h.info(a);
    h.event(Event::WindowHidden(cloaked));
    assert!(h.wm.hidden_windows().any(|w| w == a));
    assert!(cmd_queued(&mut h, "focus-workspace 0").contains(&Effect::Show(a)));
    assert!(cmd_queued(&mut h, "focus-workspace 1").contains(&Effect::Hide(a)));
    // The show ran, the hide is still queued.
    h.os.get_mut(&a).unwrap().visible = true;
    let shown = h.info(a);
    event_queued(&mut h, Event::WindowShown(shown));
    assert!(h.wm.hidden_windows().any(|w| w == a), "the core forgot that Tessera hides the window");
    // The hide runs.
    h.os.get_mut(&a).unwrap().visible = false;
    let hidden = h.info(a);
    event_queued(&mut h, Event::WindowHidden(hidden));
    assert!(h.wm.is_managed(a));
    assert!(h.wm.hidden_windows().any(|w| w == a), "the core forgot that Tessera hides the window");
    assert!(h.wm.shutdown_effects().contains(&Effect::Show(a)), "the stop does not show it");
}

// Review 4 (phase 1): the reviewer's tests and extended property test.
include!("tests_rv4.rs");

// Review 5 (phase 1): the reviewer's tests (RV5-1 to RV5-3) as regression tests.
include!("tests_rv5.rs");

// Review 6 (phase 1): the reviewer's tests (RV6-1, T-4) as regression tests.
include!("tests_rv6.rs");

// Review 7 (phase 1): the reviewer's checks of the harness (T-4).
include!("tests_rv7.rs");

// Stack groups of window rules: scenario and property tests.
include!("tests_stack.rs");

// Review 8 (phase 1): the reviewer's tests (P1v8-N1 to N4, T-5) as regression tests.
include!("tests_rv8.rs");

// Review of phase 13, attempt 2: the reviewer's tests (P13v2-N1 to N3) as regression tests.
include!("tests_p13v2.rs");

// Review 9 (phase 1): the reviewer's tests (P1v9-N1, N2) as regression tests.
include!("tests_rv9.rs");

// Review of phase 13, attempt 3: the reviewer's tests (P13v3-N1) as regression tests.
include!("tests_p13v3.rs");

// `action = "float"` and popups (user report of 2026-10-17).
include!("tests_float.rs");

// Review of phase 13, attempt 4: focus tests with a second window (P13v4-N1).
include!("tests_p13v4.rs");

// VS Code drag image and short-lived windows (user report of 2026-10-17).
include!("tests_drag.rs");

// Tests of the phase 1 review, attempt 11 (and the core part of phase 3, attempt 10).
include!("tests_p1v11.rs");

// Rules that send windows to the scratchpad (`scratchpad = true`).
include!("tests_scratchpad_rule.rs");

// Tests of the phase 1 review, attempt 13 (`scratchpad = true`).
include!("tests_p1v13.rs");

// Tests of the phase 1 review, attempt 14 (minimizing keeps stacks).
include!("tests_p1v14.rs");

// --------------------------------------------------------------------------------------------
// Windows that appear under a pressed mouse button (tabs torn out of a browser)
// --------------------------------------------------------------------------------------------

#[test]
fn held_window_is_managed_only_after_the_recheck() {
    let mut h = Harness::new(settings(), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "chrome.exe");
    h.immediate = false;
    let torn = w(2);
    let effects = event_queued(&mut h, Event::WindowHeld(torn));
    assert!(effects.contains(&Effect::Recheck { window: torn, delay_ms: super::HELD_RECHECK_MS }));
    // A second report while it is held schedules nothing new.
    assert!(!event_queued(&mut h, Event::WindowHeld(torn)).iter().any(|e| matches!(e, Effect::Recheck { .. })));
    h.spawn(2, "chrome.exe");
    h.queue.clear();
    assert!(!h.wm.is_managed(torn), "shown while held");
    h.click(torn);
    assert!(!h.wm.is_managed(torn), "activated while held");
    assert!(h.wm.is_held(torn, h.now));
    assert_eq!(h.workspace_of(a), Some((0, 0)));
    assert_eq!(h.wm.monitors()[0].workspaces[0].window_count(), 1, "the layout stays as it was");
    let info = h.info(torn);
    h.event(Event::Recheck(info));
    assert!(h.wm.is_managed(torn), "managed once the button is released");
    assert!(!h.wm.is_held(torn, h.now));
}

#[test]
fn held_window_is_managed_after_the_time_limit_without_a_recheck() {
    let mut h = Harness::new(settings(), vec![monitor("A", 0, 1000, 800)]);
    h.immediate = false;
    let torn = w(2);
    event_queued(&mut h, Event::WindowHeld(torn));
    h.spawn(2, "b.exe");
    h.queue.clear(); // the recheck is lost
    assert!(!h.wm.is_managed(torn));
    h.now += super::HELD_MAX_MS + 1;
    assert!(!h.wm.is_held(torn, h.now));
    h.click(torn);
    assert!(h.wm.is_managed(torn));
}

#[test]
fn held_window_that_is_destroyed_is_forgotten() {
    let mut h = Harness::new(settings(), vec![monitor("A", 0, 1000, 800)]);
    h.immediate = false;
    let torn = w(2);
    event_queued(&mut h, Event::WindowHeld(torn));
    h.event(Event::WindowDestroyed(torn));
    assert!(!h.wm.is_held(torn, h.now));
    // The handle is reused by a window that appears normally: managed at once.
    h.immediate = true;
    h.spawn(2, "b.exe");
    assert!(h.wm.is_managed(torn));
}

#[test]
fn held_slow_start_window_keeps_its_delay() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("slow.exe".into())),
        options: vec![crate::rules::RuleOption::SlowStart],
        ..Rule::default()
    }];
    let delay = s.general.slow_start_delay_ms;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.immediate = false;
    let slow = w(1);
    h.spawn(1, "slow.exe");
    h.queue.clear();
    assert!(!h.wm.is_managed(slow), "slow-start delay running");
    // The user grabs it right away: the recheck of the button replaces the slow-start one.
    event_queued(&mut h, Event::WindowHeld(slow));
    let info = h.info(slow);
    let effects = event_queued(&mut h, Event::Recheck(info));
    assert!(!h.wm.is_managed(slow), "the slow-start delay is not cut short");
    assert!(effects.contains(&Effect::Recheck { window: slow, delay_ms: delay }));
    let info = h.info(slow);
    h.event(Event::Recheck(info));
    assert!(h.wm.is_managed(slow));
}

#[test]
fn held_release_places_the_window_where_it_was_dropped_once() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "chrome.exe");
    h.immediate = false;
    let torn = w(2);
    event_queued(&mut h, Event::WindowHeld(torn));
    h.spawn(2, "chrome.exe");
    h.queue.clear();
    assert!(!h.wm.is_managed(torn));
    assert!(h.wm.was_held(torn));
    // Dropped on the second monitor (it starts at x = 1000).
    let mut info = h.info(torn);
    info.rect = Rect::new(1200, 100, 400, 300);
    h.event(Event::HeldReleased { info: info.clone(), cursor: Point { x: 1300, y: 150 } });
    assert!(h.wm.is_managed(torn));
    assert!(!h.wm.was_held(torn));
    assert_eq!(h.workspace_of(torn).map(|(m, _)| m), Some(1), "where it was dropped");
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(0));
    // The late end of the application's move loop is not a second drop.
    h.event(Event::MoveResizeEnded {
        window: torn,
        rect: Rect::new(100, 100, 400, 300),
        cursor: Point { x: 150, y: 150 },
    });
    assert_eq!(h.workspace_of(torn).map(|(m, _)| m), Some(1));
    // A later real drag is handled as usual.
    h.event(Event::MoveResizeStarted(torn));
    h.event(Event::MoveResizeEnded {
        window: torn,
        rect: Rect::new(100, 100, 400, 300),
        cursor: Point { x: 150, y: 150 },
    });
    assert_eq!(h.workspace_of(torn).map(|(m, _)| m), Some(0));
}

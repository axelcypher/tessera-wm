//! The manager thread: owns the [`WindowManager`] and drives it.
//!
//! The manager receives [`Msg`]s from the other threads, turns raw desktop notifications into
//! [`Event`]s (gathering the window information *when the event is processed*, as the core
//! requires), executes commands, applies the resulting effects through the [`Platform`] and
//! publishes state changes to subscribers. It also owns everything that needs the window
//! manager state: hotkey modes, session persistence, crash recovery and companion supervision.
//!
//! The manager never blocks except on its message channel (files are written by a background
//! [`store::Writer`]); timers (debounces, rechecks, companion restarts) are kept in a
//! [`TimerQueue`] and wake the loop exactly when due. The only periodic wakeup is a maintenance
//! check once a minute (windows that vanished without a notification, lost companion exit
//! notifications).

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_common::desktop::IconChanges;
use tessera_config::community::CommunityStatus;
use tessera_config::hotkey::FocusedApp;
use tessera_config::{Config, Hotkey, LoadedConfig};
use tessera_core::settings::HidingBehaviour;
use tessera_core::snapshot::{SessionState, SessionWindow};
use tessera_core::wm::WorkspaceLayoutState;
use tessera_core::{Command, Effect, Event, MonitorInfo, Point, WindowId, WindowManager};
use tessera_ipc::{Notification, Peer, Request, Response};
use tokio::sync::broadcast;

use crate::community;
use crate::desktop_icons::{DesktopIcons, IconsCommand, IconsReport, Look};
use crate::hotkeys::HotkeyEngine;
use crate::msg::{IpcCall, Msg, RawEvent, RawKind, StopSignal, TrayCommand};
use crate::platform::{Platform, TrayStatus};
use crate::recovery::{RecoveryState, Tracked};
use crate::store::{self, Durability};
use crate::supervisor::{Action, Supervised};
use crate::timers::TimerQueue;

/// Monitor changes are applied after the display configuration has been quiet this long
/// (connecting a monitor produces a burst of notifications).
const DISPLAY_DEBOUNCE_MS: u64 = 500;
/// How long the start waits for the cached community rules, which the updater thread compiles
/// (the file of 2026 takes about 15 ms; the limits keep any file well below a second).
const COMMUNITY_START_WAIT: Duration = Duration::from_millis(500);
/// The session file is written at most this often.
const SESSION_SAVE_DELAY_MS: u64 = 5_000;
/// Interval of the maintenance check: windows that disappeared without a destroy notification,
/// companions whose exit notification was lost.
const MAINTENANCE_INTERVAL_MS: u64 = 60_000;
/// How long a stop waits for pending file writes.
const WRITE_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a stop waits for the transparency and title bar changes that give windows back
/// their normal look (windows whose applications do not respond are skipped, see
/// [`Platform::flush_styles`]).
const STYLE_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);
/// More panics than this within [`PANIC_WINDOW_MS`] stop the daemon.
const MAX_PANICS: usize = 3;
const PANIC_WINDOW_MS: u64 = 10 * 60_000;
/// Upper bound of messages handled before timers are checked.
const MAX_BATCH: usize = 256;
/// After Explorer restarted, the look of the desktop icons is applied again after this long (the
/// shell may create or reset its icon view a little after `TaskbarCreated`).
const SHELL_SETTLE_MS: u64 = 3_000;
/// Interval and number of the attempts to find the desktop icon view when it is missing (one
/// attempt per interval, however many looks found it missing).
const ICON_RETRY_MS: u64 = 2_000;
const ICON_RETRIES: u32 = 10;
/// The icons Tessera hid count as shown by the shell (see [`DesktopIcons::shown_by_shell`]) only
/// this long after Tessera hid them: Explorer handles the posted hide a little later.
const ICON_HIDE_SETTLE_MS: u64 = 2_000;
/// How often Tessera reads the icon view after hiding it, every [`ICON_HIDE_SETTLE_MS`], until it
/// has seen the hiding take effect (a busy Explorer handles the posted hide late).
const ICON_HIDE_CHECKS: u32 = 5;

/// Name of the manager thread (the panic hook restores windows for panics on this thread).
pub const THREAD_NAME: &str = "tessera-manager";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum TimerKey {
    Recheck(WindowId),
    DisplayChange,
    SaveSession,
    Maintenance,
    Companions,
    /// The next step of the desktop icons (a fade step, the end of the auto-hide delay).
    DesktopIcons,
    /// Apply the look of the desktop icons again (Explorer restarted, the icon view was missing).
    DesktopIconsRetry,
    /// See whether the hiding of the desktop icons took effect.
    DesktopIconsHideCheck,
}

/// Static options of the manager.
#[derive(Debug, Clone)]
pub struct Options {
    /// Explicit configuration file (`--config`).
    pub config_path: Option<PathBuf>,
    /// Session file (window arrangement).
    pub session_file: PathBuf,
    /// File with the windows Tessera currently hides or made transparent (crash recovery).
    pub recovery_file: PathBuf,
    /// Quick save file.
    pub quicksave_file: PathBuf,
    /// Restore the previous session (`false` with `--clean`). The configuration can disable it too.
    pub restore_session: bool,
    /// Start the bar and the FX service.
    pub companions: bool,
    /// Windows hidden by Tessera and how, shared with the panic hook.
    pub hidden_mirror: Arc<Mutex<BTreeMap<WindowId, HidingBehaviour>>>,
    /// Stop requests that overtake queued messages (session end).
    pub stop: StopSignal,
    /// Cache of the community rules (the last good download).
    pub community_cache: PathBuf,
    /// Download the community rules in the background (needs the message channel).
    pub community_updates: bool,
    /// Where the updater keeps its files; `None` starts no updater (tests).
    pub updates: Option<crate::updater::Paths>,
}

impl Options {
    /// Options with the standard file locations.
    #[must_use]
    pub fn standard(config_path: Option<PathBuf>) -> Self {
        Self {
            config_path,
            session_file: tessera_config::paths::session_file(),
            recovery_file: tessera_config::paths::recovery_file(),
            quicksave_file: tessera_config::paths::quicksave_file(),
            restore_session: true,
            companions: true,
            hidden_mirror: Arc::default(),
            stop: StopSignal::default(),
            community_cache: tessera_config::paths::community_rules_cache(),
            community_updates: true,
            updates: Some(crate::updater::Paths::standard()),
        }
    }
}

/// Loads the configuration. Whatever cannot be applied is left out and described in the returned
/// error, and the machine policy stays enforceable: a policy that cannot be applied locks the
/// settings it names, or all settings (see [`tessera_config::load_with_fallback`]).
#[must_use]
pub fn load_config(path: Option<&Path>) -> (LoadedConfig, Option<String>) {
    let (mut loaded, error) = tessera_config::load_with_fallback(path);
    if error.is_some() && !loaded.files.contains(&loaded.path) {
        // Listed although it was not applied: it is the file the user is about to fix.
        loaded.files.push(loaded.path.clone());
    }
    (loaded, error)
}

/// Whether a window Tessera hid with `how` is minimized and was hidden by its application on top
/// (minimizing never hides a window): it was released by the core, or must be, and is restored if
/// its application shows it again.
fn released_minimized(how: HidingBehaviour, info: &tessera_core::WindowInfo) -> bool {
    how == HidingBehaviour::Minimize && !info.flags.visible && info.flags.minimized
}

/// Why the manager stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// Normal stop (command, tray, logoff).
    Stopped(&'static str),
    /// Too many internal errors.
    Failed(String),
}

/// The manager state.
pub struct Manager<P: Platform> {
    platform: P,
    wm: WindowManager,
    config: Config,
    config_files: Vec<PathBuf>,
    /// Keys set by the machine policy; commands that would change them are refused.
    locked_keys: Vec<String>,
    options: Options,
    hotkeys: HotkeyEngine,
    timers: TimerQueue<TimerKey>,
    notifications: broadcast::Sender<Notification>,
    msg_tx: Option<Sender<Msg>>,
    watcher: Option<Box<dyn std::any::Any + Send>>,
    bar: Supervised,
    fx: Supervised,
    /// Windows hidden or made transparent by Tessera (crash recovery).
    tracked: Tracked,
    /// Windows whose title bar is being given back: they stay in `tracked.captionless` until the
    /// platform confirms it (see [`Platform::confirms_titlebars`]).
    titlebar_restores: BTreeSet<WindowId>,
    /// The recovery state last handed to the writer.
    tracked_saved: RecoveryState,
    tracked_dirty: bool,
    /// `start` has dealt with the windows a previous instance hid: from now on `tracked.hidden`
    /// lists exactly the windows the core keeps hidden.
    recovered: bool,
    writer: store::Writer,
    /// Hotkeys whose registration failure was already reported.
    reported_hotkey_errors: BTreeSet<Hotkey>,
    monitors: Vec<MonitorInfo>,
    moving: Option<WindowId>,
    /// Held windows (see `Event::WindowHeld`) the user drags in a move loop (a torn out tab):
    /// placed where they are dropped. A window that merely appeared under a pressed button
    /// (opened by a double-click) is placed like any new window.
    held_drags: BTreeSet<WindowId>,
    /// Where the move loop of a held window ended (the drop), read when it ended.
    drop_cursor: BTreeMap<WindowId, Point>,
    /// Windows the executor was asked to position. When the core stops managing one (`unmanage`,
    /// its application hid it, …) the executor is told to forget where Tessera wanted it.
    positioned: BTreeSet<WindowId>,
    watched: Vec<u32>,
    ffm: bool,
    tray: TrayStatus,
    panics: Vec<u64>,
    stopping: Option<Exit>,
    /// The community rules applied (compiled on the updater thread).
    community_rules: Arc<community::Prepared>,
    /// The updater thread of the community rules.
    community: Option<community::Handle>,
    /// The update thread (new versions of Tessera).
    updater: Option<crate::updater::Handle>,
    /// The version of Tessera an update is offered for.
    update_available: Option<String>,
    /// The desktop icons (opacity, hidden, auto-hide).
    icons: DesktopIcons,
    /// Whether the platform reports activity over the desktop.
    icon_tracking: bool,
    /// Attempts to find the missing desktop icon view.
    icon_retries: u32,
    /// When a hidden look of the desktop icons was handed out last.
    icons_hidden_at: u64,
    /// Tessera has seen the icon view hidden since it handed out the hidden look (the view it
    /// knows; see [`Self::observe_icons`]).
    icons_hide_seen: bool,
    /// Reads of the view left to see the hiding take effect.
    icon_hide_checks: u32,
}

impl<P: Platform> std::fmt::Debug for Manager<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manager")
            .field("options", &self.options)
            .field("tracked", &self.tracked)
            .finish_non_exhaustive()
    }
}

impl<P: Platform> Manager<P> {
    /// Creates the manager. Nothing on the desktop changes until [`Self::start`].
    ///
    /// `msg_tx` is used to watch the configuration files (pass `None` to disable watching).
    pub fn new(
        platform: P,
        loaded: LoadedConfig,
        options: Options,
        notifications: broadcast::Sender<Notification>,
        msg_tx: Option<Sender<Msg>>,
    ) -> Result<Self, String> {
        let wm = WindowManager::new(loaded.config.wm_settings()).map_err(|e| e.to_string())?;
        let files = loaded.watch_paths();
        let locked_keys = loaded.runtime_locked_keys();
        let (hotkeys, errors) = HotkeyEngine::new(&loaded.config.hotkeys);
        for e in errors {
            tracing::warn!("{e}");
        }
        let icons = DesktopIcons::new(&loaded.config.desktop_icons, platform.now_ms());
        Ok(Self {
            platform,
            wm,
            config: loaded.config,
            config_files: files,
            locked_keys,
            options,
            hotkeys,
            timers: TimerQueue::default(),
            notifications,
            msg_tx,
            watcher: None,
            bar: Supervised::new("tessera-bar"),
            fx: Supervised::new("tessera-fx"),
            tracked: Tracked::default(),
            titlebar_restores: BTreeSet::new(),
            tracked_saved: RecoveryState::default(),
            tracked_dirty: false,
            recovered: false,
            writer: store::Writer::spawn(),
            reported_hotkey_errors: BTreeSet::new(),
            monitors: Vec::new(),
            moving: None,
            held_drags: BTreeSet::new(),
            drop_cursor: BTreeMap::new(),
            positioned: BTreeSet::new(),
            watched: Vec::new(),
            ffm: false,
            tray: TrayStatus::default(),
            panics: Vec::new(),
            stopping: None,
            community_rules: Arc::default(),
            community: None,
            updater: None,
            update_available: None,
            icons,
            icon_tracking: false,
            icon_retries: 0,
            icons_hidden_at: 0,
            icons_hide_seen: false,
            icon_hide_checks: 0,
        })
    }

    /// The window manager (for tests and diagnostics).
    #[must_use]
    pub const fn wm(&self) -> &WindowManager {
        &self.wm
    }

    /// The platform (for tests).
    pub const fn platform_mut(&mut self) -> &mut P {
        &mut self.platform
    }

    /// Windows currently hidden by Tessera.
    #[must_use]
    pub fn hidden(&self) -> BTreeSet<WindowId> {
        self.tracked.hidden.keys().copied().collect()
    }

    /// Why the manager is stopping, once it is.
    #[must_use]
    pub const fn stopping(&self) -> Option<&Exit> {
        self.stopping.as_ref()
    }

    fn now(&self) -> u64 {
        self.platform.now_ms()
    }

    // ----------------------------------------------------------------------------------------
    // Startup and shutdown
    // ----------------------------------------------------------------------------------------

    /// Takes over the desktop: restores the previous session, manages the existing windows,
    /// undoes what a crashed instance left behind (hidden or transparent windows), registers
    /// hotkeys and starts the companions.
    pub fn start(&mut self) {
        // The updater thread compiles the cached community rules; they normally arrive within
        // milliseconds and then apply to the windows managed at start. Waiting is bounded: rules
        // that arrive later apply to the managed windows then (see `apply_community_rules`).
        self.start_community_updates();
        self.start_updater();
        if let Some(prepared) = self.community.as_ref().and_then(|c| c.initial(COMMUNITY_START_WAIT)) {
            self.apply_community_rules(prepared);
        }
        self.take_over(true);
    }

    /// See [`Self::start`]. `inherit`: read what a previous instance left behind (the state
    /// files). A restart after an internal error does not: this process knows better (the
    /// files may not even be written yet).
    fn take_over(&mut self, inherit: bool) {
        self.recovered = false;
        self.wm.set_elevated(self.platform.elevated());
        self.platform.configure(self.wm.settings());

        // What a previous instance that did not stop cleanly left behind. Transparency is reset
        // before anything else so that it cannot override the opacity applied from now on.
        let mut recovery_file = false;
        if inherit {
            match store::load_json::<RecoveryState>(&self.options.recovery_file) {
                Ok(Some(state)) => {
                    recovery_file = state.version == RecoveryState::VERSION;
                    self.tracked.merge(state);
                }
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "ignoring unreadable recovery file"),
            }
        }
        let transparent: Vec<SessionWindow> = self.tracked.transparent.values().cloned().collect();
        for identity in transparent {
            if self.platform.window_info(identity.id).is_some_and(|info| identity.matches(&info)) {
                self.platform.reset_alpha(identity.id);
            } else {
                // Gone, or the handle now belongs to another window.
                self.tracked.transparent.remove(&identity.id);
            }
        }
        // Title bars are given back before the windows are measured and managed again.
        let captionless: Vec<SessionWindow> = self.tracked.captionless.values().cloned().collect();
        for identity in captionless {
            if self.platform.window_info(identity.id).is_some_and(|info| identity.matches(&info)) {
                self.platform.restore_titlebar(identity.id);
                if self.platform.confirms_titlebars() {
                    // Listed until the title bar is back (see `titlebar_restores`).
                    self.titlebar_restores.insert(identity.id);
                    continue;
                }
            }
            self.tracked.captionless.remove(&identity.id);
            self.tracked_dirty = true;
        }
        if self.tracked.desktop_icons.any() {
            // A previous instance changed the desktop icons and did not undo it. They stay listed
            // until this instance stops cleanly.
            self.platform.reset_desktop_icons(self.tracked.desktop_icons);
            self.icons.restored();
        }
        if recovery_file {
            // Windows the previous instance hid are shown the way it hid them.
            let hidden: Vec<SessionWindow> = self.tracked.hidden.values().cloned().collect();
            for identity in hidden {
                if self.platform.window_info(identity.id).is_some_and(|info| identity.matches(&info)) {
                    self.platform.adopt_hidden(identity.id, self.tracked.hiding(identity.id));
                }
            }
        }

        self.monitors = self.platform.monitors();
        let now = self.now();
        self.wm.handle_event(Event::MonitorsChanged(self.monitors.clone()), now);
        self.flush();

        let previous: Option<SessionState> = match store::load_json(&self.options.session_file) {
            Ok(s) if inherit => s,
            Ok(_) => None,
            Err(e) => {
                tracing::warn!(error = %e, "ignoring unreadable session file");
                None
            }
        };
        if let Some(mut session) = previous {
            if recovery_file {
                // The recovery file is written as soon as the hidden windows change, the
                // session file only every few seconds (and at a stop before the windows are
                // shown): the recovery file knows what the previous instance hid. A window the
                // session lists may have been shown since (and minimized by the user, or hidden
                // by its application). So may a window it lists: one it hid with `SW_HIDE` that is
                // visible now (e.g. shown by its application and minimized by the user, the
                // notifications lost with the previous instance) is no longer hidden by Tessera.
                // Taken for hidden, the core would guess that it was hidden by minimizing.
                let (tracked, platform) = (&self.tracked, &mut self.platform);
                session.hidden.retain(|w| {
                    tracked.hidden.contains_key(w)
                        && !(tracked.hiding(*w) == HidingBehaviour::Hide
                            && platform.window_info(*w).is_some_and(|i| i.flags.visible))
                });
            } else {
                // No recovery file (deleted, unreadable): windows the session hid count as
                // hidden by Tessera if they are still the same windows.
                for w in &session.hidden {
                    if let Some(identity) = session.identity(*w)
                        && !self.tracked.hidden.contains_key(w)
                    {
                        // How: Tessera hides with `SW_HIDE` (invisible) or by minimizing (visible
                        // and minimized).
                        let minimized = self
                            .platform
                            .window_info(*w)
                            .is_some_and(|info| identity.matches(&info) && info.flags.visible && info.flags.minimized);
                        let how = if minimized { HidingBehaviour::Minimize } else { HidingBehaviour::Hide };
                        self.tracked.hide(identity.clone(), how);
                    }
                }
            }
            if self.options.restore_session && self.config.daemon.restore_session {
                let alive = session
                    .windows
                    .iter()
                    .map(|w| w.id)
                    .chain(session.hidden.iter().copied())
                    .filter_map(|w| self.platform.window_info(w).map(|i| (w, i)))
                    .collect();
                let orphans = self.wm.restore_session(&session, &alive);
                self.flush();
                if self.workspace_values_locked() {
                    // The session (a file the user can edit) restores the layout, paddings,
                    // tiling and flip of every workspace; while the policy locks these, the
                    // workspaces take them from the configuration again.
                    if let Err(e) = self.wm.update_settings(self.config.wm_settings(), self.now()) {
                        tracing::warn!(error = %e, "cannot reapply the workspace settings after restoring the session");
                    }
                    self.flush();
                }
                tracing::info!(
                    restored = self.wm.managed_windows().count(),
                    orphans = orphans.len(),
                    "previous session restored"
                );
            }
        }

        let mut windows = self.platform.top_level_windows();
        // Enumerate bottom-up so that the topmost window is inserted last (and keeps focus).
        windows.reverse();
        for w in windows {
            if self.wm.is_managed(w) {
                continue;
            }
            if let Some(info) = self.platform.window_info(w)
                && info.flags.visible
                && !info.flags.minimized
                && !info.flags.cloaked
            {
                let now = self.now();
                self.wm.handle_event(Event::WindowShown(info), now);
                self.flush();
            }
        }

        // Windows hidden by a previous instance. Those taken over again by the session stay
        // hidden (on their workspace); the others are shown. Only windows whose identity still
        // matches are touched: a handle can belong to an unrelated window by now (after a reboot
        // almost certainly), which must stay as it is.
        let entries: Vec<SessionWindow> = self.tracked.hidden.values().cloned().collect();
        let kept_hidden: BTreeSet<WindowId> = self.wm.hidden_windows().collect();
        let mut recovered = 0;
        for identity in entries {
            let w = identity.id;
            let mut shown = false;
            let keep = match self.platform.window_info(w) {
                Some(info) if identity.matches(&info) => {
                    let hidden = !info.flags.visible || info.flags.minimized;
                    if self.wm.is_managed(w) {
                        // Listed while this instance keeps it hidden. Its current state says
                        // nothing: the list also contains the windows this start just hid (rules,
                        // the session's inactive workspaces), whose hide requests have not been
                        // processed by their applications yet.
                        let keep = kept_hidden.contains(&w);
                        if !keep
                            && hidden
                            && self.tracked.hidden.contains_key(&w)
                            && !released_minimized(self.tracked.hiding(w), &info)
                        {
                            // Hidden by the previous instance, not by this one, and not shown by
                            // it either (with minimize-hiding the core takes the window for one
                            // the user minimized): shown the way it was hidden.
                            self.show_tracked(w);
                            shown = true;
                            recovered += 1;
                        }
                        keep
                    } else if hidden && released_minimized(self.tracked.hiding(w), &info) {
                        // Its application hid it on top of Tessera's minimize: it stays hidden. It
                        // stays listed too, and is restored if its application shows it again.
                        self.wm.adopt_released_minimized(identity.clone());
                        true
                    } else {
                        if hidden {
                            self.show_tracked(w);
                            shown = true;
                            recovered += 1;
                        }
                        false
                    }
                }
                Some(_) => {
                    tracing::info!(window = %w, exe = %identity.exe, "not touching a reused window handle");
                    false
                }
                None => false,
            };
            if !keep {
                self.tracked.unhide(w);
                self.tracked_dirty = true;
            }
            if !shown && !kept_hidden.contains(&w) {
                // Adopted above, but not hidden by this instance: requests for it (restore,
                // unmaximize) must not wait for a show.
                self.platform.release_window(w);
            }
        }
        self.recovered = true;
        // The panic hook shows what the mirror lists: not the entries dropped above (a hide
        // during the start may have mirrored them already).
        self.mirror_hidden();
        if recovered > 0 {
            tracing::warn!(recovered, "showed windows left hidden by a previous instance");
        }

        let fg = self.platform.foreground_window().and_then(|w| self.platform.window_info(w));
        // The desktop icons hear of the foreground window too (a fullscreen application, the
        // desktop).
        self.desktop_foreground(fg.as_ref());
        let now = self.now();
        self.wm.handle_event(Event::WindowFocused(fg), now);
        self.tracked_dirty = true;
        self.flush();

        self.platform.set_hotkeys(self.hotkeys.registrations());
        self.sync_runtime_state();
        self.watch_config();
        self.update_companions();
        let now = self.now();
        self.timers.schedule(TimerKey::Maintenance, now + MAINTENANCE_INTERVAL_MS);
        tracing::info!(
            monitors = self.monitors.len(),
            managed = self.wm.managed_windows().count(),
            elevated = self.platform.elevated(),
            "window management started"
        );
    }

    /// Restores every window to a normal state and persists the session.
    pub fn shutdown(&mut self) {
        tracing::info!(reason = ?self.stopping, "stopping window management");
        self.save_session();
        self.restore_desktop();
        self.platform.set_hotkeys(Vec::new());
        self.platform.set_focus_follows_mouse(false);
        self.platform.set_desktop_tracking(false);
        self.platform.set_watched_processes(Vec::new());
        self.watcher = None;
        // Title bars and opacity are given back asynchronously; the process must not end before.
        // A window whose application does not respond keeps its entries in the recovery list,
        // so the next start gives them back.
        match self.platform.flush_styles(STYLE_FLUSH_TIMEOUT) {
            Some(outstanding) => {
                if !outstanding.is_empty() {
                    tracing::warn!(
                        windows = outstanding.len(),
                        "windows did not respond; their title bars or opacity are restored at the next start"
                    );
                }
                let done: Vec<WindowId> =
                    self.titlebar_restores.iter().filter(|w| !outstanding.contains(w)).copied().collect();
                for w in done {
                    self.titlebar_confirmed(w);
                }
                // Listed is what Explorer did not let the worker undo.
                let left = self.platform.desktop_icons_changed();
                let listed = self.tracked.desktop_icons;
                self.tracked.desktop_icons =
                    IconChanges { layered: listed.layered && left.layered, hidden: listed.hidden && left.hidden };
            }
            None => tracing::warn!("the style worker did not finish in time; the next start restores what is left"),
        }
        self.save_recovery();
        if !self.writer.flush(WRITE_FLUSH_TIMEOUT) {
            tracing::warn!("state files were not written in time");
        }
        self.platform.quit();
    }

    /// Undoes everything Tessera changed on foreign windows: shows hidden windows, removes
    /// transparency, borders and stackbars. Works even if the state machine is broken (after an
    /// internal error): what it cannot report is covered by the recovery list.
    fn restore_desktop(&mut self) {
        let effects = catch_unwind(AssertUnwindSafe(|| self.wm.shutdown_effects())).unwrap_or_default();
        for e in &effects {
            self.platform.apply(e);
        }
        for (w, identity) in std::mem::take(&mut self.tracked.hidden) {
            let how = self.tracked.hiding(w);
            self.tracked.minimized.remove(&w);
            if !effects.contains(&Effect::Show(w)) {
                self.show_tracked_as(w, how);
            }
            if how == HidingBehaviour::Minimize
                && self
                    .platform
                    .window_info(w)
                    .is_some_and(|info| identity.matches(&info) && released_minimized(how, &info))
            {
                // Minimized by Tessera and hidden by its application on top: it stays hidden, and
                // listed, so that the next start restores it if its application shows it again.
                self.tracked.hide(identity, how);
            }
        }
        let listed: BTreeSet<WindowId> = self.tracked.hidden.keys().copied().collect();
        self.tracked.minimized.retain(|w| listed.contains(w));
        for w in self.tracked.transparent.keys().copied().collect::<Vec<_>>() {
            if !effects.contains(&Effect::SetAlpha { window: w, alpha: None }) {
                self.platform.apply(&Effect::SetAlpha { window: w, alpha: None });
            }
        }
        for w in self.tracked.captionless.keys().copied().collect::<Vec<_>>() {
            if !effects.contains(&Effect::SetTitlebar { window: w, visible: true }) {
                self.platform.apply(&Effect::SetTitlebar { window: w, visible: true });
            }
            if self.platform.confirms_titlebars() {
                self.titlebar_restores.insert(w);
            } else {
                self.tracked.captionless.remove(&w);
            }
        }
        if self.tracked.desktop_icons.any() {
            self.platform.set_desktop_icons(Look::NORMAL);
        }
        self.icons.restored();
        // The windows stay listed: they are no longer layered once they answered, and resetting
        // them again after a crash does nothing; one that did not answer stays translucent, so
        // that the next start resets it. Windows whose title bar is being given back stay listed
        // until that is confirmed (`shutdown` waits for it).
        self.mirror_hidden();
        self.save_recovery();
    }

    // ----------------------------------------------------------------------------------------
    // Main loop
    // ----------------------------------------------------------------------------------------

    /// Processes messages until a stop is requested, then shuts down.
    pub fn run(mut self, rx: &Receiver<Msg>) -> Exit {
        while self.stopping.is_none() {
            if self.check_stop_signal() {
                break;
            }
            let first = match self.timers.next_deadline() {
                Some(deadline) => {
                    let wait = deadline.saturating_sub(self.now());
                    match rx.recv_timeout(Duration::from_millis(wait)) {
                        Ok(m) => Some(m),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => {
                            self.stopping = Some(Exit::Stopped("all senders closed"));
                            None
                        }
                    }
                }
                None => match rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => {
                        self.stopping = Some(Exit::Stopped("all senders closed"));
                        None
                    }
                },
            };
            // The core requires the effects of every input to be applied before the next input
            // is handled (window information is gathered when an input is processed).
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                if let Some(m) = first {
                    self.handle(m);
                    self.flush();
                }
                for _ in 0..MAX_BATCH {
                    // A stop is not delayed by the rest of the batch.
                    if self.stopping.is_some() || self.check_stop_signal() {
                        return;
                    }
                    match rx.try_recv() {
                        Ok(m) => {
                            self.handle(m);
                            self.flush();
                        }
                        Err(_) => break,
                    }
                }
                self.fire_timers();
            }));
            if outcome.is_err() {
                self.recover_from_panic();
            }
        }
        if catch_unwind(AssertUnwindSafe(|| self.shutdown())).is_err() {
            tracing::error!("internal error while stopping; showing hidden windows");
            self.emergency_restore();
        }
        self.stopping.unwrap_or(Exit::Stopped("unknown"))
    }

    /// Takes over a stop request that overtook the queued messages. Returns `true` if the
    /// manager is stopping.
    fn check_stop_signal(&mut self) -> bool {
        if let Some(reason) = self.options.stop.requested() {
            self.stopping.get_or_insert(Exit::Stopped(reason));
        }
        self.stopping.is_some()
    }

    /// Handles one message. Effects are applied by [`Self::flush`].
    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Raw(raw) => self.on_raw(raw),
            Msg::Hotkey(key) => self.on_hotkey(key),
            Msg::HotkeyErrors(errors) => self.on_hotkey_errors(&errors),
            Msg::Ipc(call) => self.on_ipc(call),
            Msg::ConfigChanged => {
                tracing::info!("configuration file changed");
                if let Err(e) = self.reload() {
                    self.report_error("Tessera: configuration not applied", &e);
                }
            }
            Msg::DisplayChanged => {
                let now = self.now();
                self.timers.schedule(TimerKey::DisplayChange, now + DISPLAY_DEBOUNCE_MS);
            }
            Msg::SessionLocked(locked) => {
                tracing::debug!(locked, "session lock state changed");
                self.icons.set_session_locked(locked);
                self.drive_icons();
                if self.hotkeys.reset() {
                    self.platform.set_hotkeys(self.hotkeys.registrations());
                }
                if !locked {
                    let now = self.now();
                    self.timers.schedule(TimerKey::DisplayChange, now + DISPLAY_DEBOUNCE_MS);
                }
            }
            Msg::Resumed => {
                let now = self.now();
                self.timers.schedule(TimerKey::DisplayChange, now + DISPLAY_DEBOUNCE_MS);
                self.timers.schedule(TimerKey::Maintenance, now + DISPLAY_DEBOUNCE_MS);
            }
            Msg::MouseEntered(w) => {
                let now = self.now();
                self.wm.handle_event(Event::MouseEnteredWindow(w), now);
            }
            Msg::Tray(cmd) => self.on_tray(cmd),
            Msg::StackbarClicked(w) => {
                let now = self.now();
                if let Err(e) = self.wm.activate_window(w, now) {
                    tracing::debug!(error = %e, "stackbar click ignored");
                }
            }
            Msg::CompanionExited => self.poll_companions(),
            Msg::TitlebarRestored(w) => self.titlebar_confirmed(w),
            Msg::CommunityRules(prepared) => {
                let rescan = !self.community_rules.layer.is_empty();
                if self.apply_community_rules(prepared) && rescan {
                    self.manage_unmanaged_windows();
                }
            }
            Msg::Update(notice) => self.update_notice(notice),
            Msg::DesktopActivity => {
                let now = self.now();
                self.icons.activity(now);
                self.drive_icons();
            }
            Msg::ShellRestarted => {
                tracing::info!("the taskbar was created (Explorer started again or rebuilt it)");
                let now = self.now();
                // The current look again: Explorer may have reset the view. A new view (a real
                // restart) is reported by the platform (`IconsReport::Found`) and faded in from its
                // normal look; the same view is not shown for a moment.
                self.icons.resend();
                self.icon_retries = 0;
                // Whatever Tessera saw belonged to the old view.
                self.icons_hide_seen = false;
                self.timers.schedule(TimerKey::DesktopIconsRetry, now + SHELL_SETTLE_MS);
                self.drive_icons();
            }
            Msg::DesktopIcons(report) => self.on_icons_report(report),
            Msg::Shutdown(reason) => self.stopping = Some(Exit::Stopped(reason)),
        }
    }

    /// Fires every due timer (applying the effects of each).
    pub fn fire_timers(&mut self) {
        let now = self.now();
        while let Some(key) = self.timers.pop_due(now) {
            self.on_timer(key);
            self.flush();
        }
    }

    /// Applies the pending effects of the window manager.
    pub fn flush(&mut self) {
        let effects = self.wm.take_effects();
        if effects.is_empty() {
            if self.tracked_dirty {
                self.save_recovery();
            }
            return;
        }
        let mut reason = None;
        let mut hidden_changed = false;
        for e in &effects {
            match e {
                Effect::Recheck { window, delay_ms } => {
                    let now = self.now();
                    self.timers.schedule(TimerKey::Recheck(*window), now + delay_ms);
                }
                Effect::Exec(command) => {
                    if let Err(err) = self.platform.exec(command) {
                        tracing::warn!(%command, error = %err, "cannot launch program");
                        self.report_error("Tessera: cannot launch program", &format!("{command}: {err}"));
                    }
                }
                Effect::StateChanged(r) => reason = Some(*r),
                Effect::Position { window, .. } => {
                    self.positioned.insert(*window);
                    self.platform.apply(e);
                }
                Effect::Hide(w) => {
                    // Recorded before the window is hidden: a crash in between must not lose it.
                    // How it is hidden too: the next instance may hide windows differently.
                    // And as the window it is now: an entry of a previous instance for the same
                    // handle may name another window (the handle was reused), which `start`
                    // drops.
                    let how = self.wm.settings().general.window_hiding;
                    let identity = self.identity(*w);
                    if self.tracked.hidden.get(w) != Some(&identity) || self.tracked.hiding(*w) != how {
                        self.tracked.hide(identity, how);
                        hidden_changed = true;
                    }
                    self.platform.apply(e);
                    if self.platform.unechoed(*w) {
                        // Minimized already: no notification follows.
                        self.wm.not_echoed(e);
                    }
                }
                Effect::Show(w) => {
                    if let Some(identity) = self.tracked.hidden.get(w).cloned() {
                        let how = self.tracked.hiding(*w);
                        // Shown the way it was hidden, also if a previous instance hid it (the
                        // executor only knows what it hid itself).
                        self.platform.adopt_hidden(*w, how);
                        if how == HidingBehaviour::Minimize
                            && self
                                .platform
                                .window_info(*w)
                                .is_some_and(|i| identity.matches(&i) && released_minimized(how, &i))
                        {
                            // Its application hid it on top of Tessera's minimize (the
                            // notification is on its way): the show is skipped, the window stays
                            // minimized and listed, and is restored when its application shows it
                            // again.
                            self.wm.adopt_released_minimized(identity);
                        } else {
                            hidden_changed |= self.tracked.unhide(*w);
                        }
                    }
                    self.platform.apply(e);
                    if self.platform.unechoed(*w) {
                        // No notification follows: a later one about the window (its
                        // application restoring it) is not the echo of this show.
                        self.wm.not_echoed(e);
                    }
                }
                Effect::SetAlpha { window, alpha: Some(_) } => {
                    if !self.tracked.transparent.contains_key(window) {
                        let identity = self.identity(*window);
                        self.tracked.transparent.insert(*window, identity);
                        self.tracked_dirty = true;
                    }
                    self.platform.apply(e);
                }
                Effect::SetTitlebar { window, visible } => {
                    if *visible {
                        if self.platform.confirms_titlebars() {
                            // Listed until the title bar is back: a crash in between must not
                            // lose it (a hung application may delay the change for long).
                            if self.tracked.captionless.contains_key(window) {
                                self.titlebar_restores.insert(*window);
                            }
                        } else {
                            self.tracked_dirty |= self.tracked.captionless.remove(window).is_some();
                        }
                    } else {
                        self.titlebar_restores.remove(window);
                        if !self.tracked.captionless.contains_key(window) {
                            let identity = self.identity(*window);
                            self.tracked.captionless.insert(*window, identity);
                            self.tracked_dirty = true;
                        }
                    }
                    self.platform.apply(e);
                }
                _ => self.platform.apply(e),
            }
        }
        // Windows the core no longer keeps hidden leave the list: they showed themselves, or the
        // core gave them up because their application hid them (closed to the tray). Showing
        // them at shutdown, from the panic hook or after a crash would bring back a window its
        // application hid. (Until `start` has dealt with the windows a previous instance hid,
        // the list also holds those.)
        if self.recovered && !self.tracked.hidden.is_empty() {
            let kept: BTreeSet<WindowId> = self.wm.hidden_windows().collect();
            let released: Vec<WindowId> = self.tracked.hidden.keys().filter(|w| !kept.contains(w)).copied().collect();
            if !released.is_empty() {
                let minimized: BTreeSet<WindowId> = self.wm.released_minimized().collect();
                for w in released {
                    let how = self.tracked.hiding(w);
                    let parked_hidden = self.wm.is_managed(w)
                        && self.platform.window_info(w).is_some_and(|i| {
                            i.flags.cloaked
                                && match how {
                                    HidingBehaviour::Hide => !i.flags.visible,
                                    HidingBehaviour::Minimize => i.flags.minimized,
                                }
                        });
                    if parked_hidden {
                        // Parked by the core: the shell moved it to another virtual desktop
                        // while Tessera kept it hidden. It stays hidden by Tessera (and listed)
                        // until it comes back, then the core shows it, or until Tessera stops.
                        continue;
                    }
                    // Not shown by Tessera: the executor must stop treating it as a window it hid
                    // (it would defer a restore until a show that never comes), and an unmaximize
                    // it deferred until that show is carried out now.
                    self.platform.release_hidden(w);
                    if minimized.contains(&w) && self.tracked.hiding(w) == HidingBehaviour::Minimize {
                        // Still minimized by Tessera, hidden by its application on top: listed
                        // until the application shows it again (then it is restored), so that a
                        // stop, the panic hook and the next start know.
                        continue;
                    }
                    self.tracked.unhide(w);
                    hidden_changed = true;
                }
            }
        }
        if hidden_changed {
            self.prune_tracked();
            self.mirror_hidden();
            self.tracked_dirty = true;
        }
        self.release_unmanaged();
        if self.tracked_dirty {
            self.save_recovery();
        }
        if let Some(r) = reason {
            self.state_changed(r);
        }
    }

    /// The executor forgets the windows the core no longer manages (`unmanage`, closed to the
    /// tray, released after an internal error): the frame Tessera last asked for no longer says
    /// where such a window belongs, and restoring it from the taskbar must not move it there.
    /// (Windows the core gave up while it kept them hidden were released above already.)
    fn release_unmanaged(&mut self) {
        let wm = &self.wm;
        let mut released = Vec::new();
        self.positioned.retain(|w| {
            let managed = wm.is_managed(*w);
            if !managed {
                released.push(*w);
            }
            managed
        });
        for w in released {
            self.platform.release_window(w);
        }
    }

    // ----------------------------------------------------------------------------------------
    // Message handlers
    // ----------------------------------------------------------------------------------------

    /// Whether the core keeps a window at a frame: tiled on a workspace with tiling. Windows of
    /// a workspace without tiling live in containers too, but keep their place like floating
    /// windows.
    fn kept_at_a_frame(&self, w: WindowId) -> bool {
        match self.wm.locate(w) {
            Some(tessera_core::wm::Location::Tiled { monitor, workspace, .. }) => {
                self.wm.monitors().get(monitor).and_then(|m| m.workspaces.get(workspace)).is_some_and(|ws| ws.tiling)
            }
            _ => false,
        }
    }

    fn on_raw(&mut self, raw: RawEvent) {
        let w = raw.window;
        let managed = self.wm.is_managed(w);
        // The window the core takes for the foreground window, also an unmanaged one: `manage`
        // acts on it, so the core must hear when it is minimized or hidden.
        let foreground = self.wm.foreground_window() == Some(w);
        if !managed
            && matches!(
                raw.kind,
                RawKind::Shown | RawKind::Uncloaked | RawKind::MinimizeEnd | RawKind::Foreground | RawKind::NameChanged
            )
            && self.platform.primary_button_down()
        {
            // Appeared (or activated, renamed) under a pressed mouse button: most likely a tab
            // the user tears out of a browser or drags between windows. Arranging it now would
            // reshuffle the layout under the drag, and the window may still be dropped into
            // another one; the core waits until the button is released.
            let now = self.now();
            self.wm.handle_event(Event::WindowHeld(w), now);
        }
        let event = match raw.kind {
            RawKind::Shown => self.platform.window_info(w).map(Event::WindowShown),
            RawKind::Uncloaked => match self.platform.window_info(w) {
                // Hidden by its application while the shell kept it cloaked (on another virtual
                // desktop), and the hide notification is still on its way: what is true now is
                // that the window is hidden, not that it is back.
                Some(info) if !info.flags.visible => (managed || foreground).then_some(Event::WindowHidden(info)),
                info => info.map(Event::WindowShown),
            },
            RawKind::MinimizeEnd => {
                if managed {
                    // Not for other windows: Tessera does not decide where they are.
                    self.platform.window_restored(w);
                }
                self.platform.window_info(w).map(Event::WindowRestored)
            }
            RawKind::Hidden | RawKind::Cloaked if managed || foreground => match self.platform.window_info(w) {
                None => Some(Event::WindowDestroyed(w)),
                // Uncloaked again (an uncloak notification follows): a hide notification of a
                // visible window would be taken for the late echo of a hide of Tessera's.
                Some(info) if raw.kind == RawKind::Cloaked && !info.flags.cloaked => None,
                Some(info) => Some(Event::WindowHidden(info)),
            },
            RawKind::Destroyed => {
                if self.moving == Some(w) {
                    self.moving = None;
                }
                self.held_drags.remove(&w);
                self.drop_cursor.remove(&w);
                if self.tracked.forget(w) {
                    self.tracked_dirty = true;
                    self.mirror_hidden();
                }
                self.titlebar_restores.remove(&w);
                self.positioned.remove(&w);
                // Also windows Tessera no longer manages: the executor may still remember them
                // (a window the core released while it was hidden), and handles are reused.
                self.platform.forget_window(w);
                Some(Event::WindowDestroyed(w))
            }
            RawKind::MinimizeStart if managed || foreground => {
                Some(self.platform.window_info(w).map_or(Event::WindowDestroyed(w), Event::WindowMinimized))
            }
            RawKind::Foreground => {
                let info = self.platform.window_info(w);
                self.desktop_foreground(info.as_ref());
                if let Some(info) = &info
                    && self.hotkeys.has_app_bindings()
                {
                    // Read before the next hotkey asks for it (it touches the disk).
                    self.platform.prefetch_file_description(&info.path);
                }
                Some(Event::WindowFocused(info))
            }
            RawKind::MoveSizeStart => {
                // Also windows Tessera does not manage (any more): where the user puts one is
                // where it is.
                self.platform.moved_by_user(w);
                if !managed && self.wm.was_held(w) {
                    // A new move loop (torn out again after it was docked): the end of the
                    // earlier one is no drop.
                    self.held_drags.insert(w);
                    self.drop_cursor.remove(&w);
                }
                managed.then(|| {
                    self.moving = Some(w);
                    Event::MoveResizeStarted(w)
                })
            }
            RawKind::MoveSizeEnd => {
                if self.moving == Some(w) {
                    self.moving = None;
                }
                // The late end of the move loop of a window Tessera already placed where it was
                // dropped: it must not cancel that placement.
                if !(managed && self.wm.just_dropped(w)) {
                    self.platform.moved_by_user(w);
                }
                if managed {
                    self.held_drags.remove(&w);
                }
                if !managed && self.wm.was_held(w) {
                    // The move loop of a held window (a torn out tab) ended: dropped, placed
                    // right away (the timer does not wait for its next look at the button).
                    self.drop_cursor.insert(w, self.platform.cursor_position());
                    let now = self.now();
                    self.timers.schedule(TimerKey::Recheck(w), now);
                }
                if managed {
                    let cursor = self.platform.cursor_position();
                    self.platform.window_info(w).map(|info| Event::MoveResizeEnded {
                        window: w,
                        rect: info.rect,
                        cursor,
                    })
                } else {
                    None
                }
            }
            RawKind::NameChanged => self.platform.window_info(w).map(Event::WindowTitleChanged),
            RawKind::LocationChanged if (managed || foreground) && self.moving != Some(w) => {
                if managed && !self.kept_at_a_frame(w) {
                    // Tessera does not keep such a window at a frame (a tiled one returns to its
                    // tile anyway).
                    self.platform.moved_elsewhere(w);
                }
                // Only state changes matter (maximized, fullscreen); moves by Tessera itself and
                // by the application are not reported to the core. Also for the foreground window
                // that Tessera does not manage: `manage` acts on what the core knows of it.
                let known = if managed { self.wm.window_info(w) } else { self.wm.foreground_info() }
                    .map(|i| (i.flags.maximized, i.flags.fullscreen));
                if known == Some((self.platform.is_maximized(w), self.platform.is_fullscreen(w))) {
                    None
                } else {
                    self.platform.window_info(w).map(Event::WindowStateChanged)
                }
            }
            RawKind::Hidden | RawKind::Cloaked | RawKind::MinimizeStart | RawKind::LocationChanged => None,
        };
        if let Some(event) = event {
            let now = self.now();
            self.wm.handle_event(event, now);
        }
    }

    fn on_hotkey(&mut self, key: Hotkey) {
        // The focused application only matters for application specific bindings, which match
        // its executable name or the file description of the executable (whkd's names).
        let app = if self.hotkeys.has_app_bindings() {
            self.platform.foreground_window().and_then(|w| self.platform.window_info(w)).map(|info| {
                let description = self.platform.file_description(&info.path);
                (info.exe, description)
            })
        } else {
            None
        };
        let focused =
            app.as_ref().map(|(exe, description)| FocusedApp::exe(exe).with_description(description.as_deref()));
        let press = self.hotkeys.press(key, focused);
        // Passed through before the keys of a mode that ends now are unregistered: only a key
        // that is registered can be passed on (it is unregistered while it is injected).
        if press.pass_through {
            self.platform.pass_through(key);
        }
        if press.mode_changed {
            self.platform.set_hotkeys(self.hotkeys.registrations());
            self.sync_tray();
        }
        for command in press.commands {
            // Each command sees the effects of the previous one.
            self.flush();
            match self.run_command(&command) {
                Ok(_) => {}
                // Commands from hotkeys commonly have nothing to act on (e.g. no window).
                Err(e) => tracing::debug!(hotkey = %key, %command, error = %e, "hotkey command not executed"),
            }
        }
    }

    fn on_hotkey_errors(&mut self, errors: &[(Hotkey, String)]) {
        // Every registration of a key set (e.g. when a mode is left) fails again for a key
        // another program holds; each conflict is reported once per configuration.
        let new: Vec<&(Hotkey, String)> =
            errors.iter().filter(|(k, _)| self.reported_hotkey_errors.insert(*k)).collect();
        if new.is_empty() {
            if !errors.is_empty() {
                tracing::debug!(count = errors.len(), "hotkey conflicts persist");
            }
            return;
        }
        let list: Vec<String> = new.iter().map(|(k, e)| format!("{k} ({e})")).collect();
        tracing::warn!(hotkeys = %list.join(", "), "some hotkeys could not be registered");
        self.report_error(
            "Tessera: hotkeys unavailable",
            &format!(
                "Already used by another program: {}",
                new.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>().join(", ")
            ),
        );
    }

    fn on_ipc(&mut self, call: IpcCall) {
        let response = match call.request {
            Request::Ping => Response::pong(),
            Request::State => Response::State { state: Box::new(self.wm.snapshot()) },
            Request::Query { what } => match self.wm.query(&what) {
                Ok(text) => Response::Text { text },
                Err(e) => Response::error(e.to_string()),
            },
            Request::Command { command } => match Command::parse(&command) {
                Ok(c) => match self.authorize(&c, &call.peer).and_then(|()| self.run_command(&c)) {
                    Ok(message) => Response::Ok { message },
                    Err(e) => Response::error(e),
                },
                Err(e) => Response::error(e.to_string()),
            },
            Request::CommunityRules => match serde_json::to_value(self.community_status()) {
                Ok(value) => Response::Json { value },
                Err(e) => Response::error(e.to_string()),
            },
            Request::UpdateCommunityRules => match self.update_community_rules() {
                Ok(message) => Response::Ok { message: Some(message) },
                Err(e) => Response::error(e),
            },
            Request::DesktopIcons => {
                self.observe_icons();
                let locked =
                    tessera_config::locked_setting_for(&Command::ToggleDesktopIcons, &self.locked_keys).is_some();
                match serde_json::to_value(self.icons.status(locked)) {
                    Ok(value) => Response::Json { value },
                    Err(e) => Response::error(e.to_string()),
                }
            }
            Request::UpdateStatus => match serde_json::to_value(self.update_status()) {
                Ok(value) => Response::Json { value },
                Err(e) => Response::error(e.to_string()),
            },
            Request::CheckForUpdate => match self.check_for_update() {
                Ok(message) => Response::Ok { message: Some(message) },
                Err(e) => Response::error(e),
            },
            Request::InstallUpdate { version } => {
                match self.authorize_update(&call.peer).and_then(|()| self.install_update(&version)) {
                    Ok(message) => Response::Ok { message: Some(message) },
                    Err(e) => Response::error(e),
                }
            }
            Request::Subscribe => Response::error("subscriptions are handled by the IPC server"),
        };
        // Apply the effects before answering so that scripts observe the new state.
        self.flush();
        let _ = call.reply.send(response);
    }

    fn on_tray(&mut self, cmd: TrayCommand) {
        match cmd {
            TrayCommand::TogglePause => {
                if let Err(e) = self.run_command(&Command::TogglePause) {
                    tracing::warn!(error = %e, "cannot toggle pause");
                }
            }
            TrayCommand::Reload => match self.reload() {
                Ok(()) => self.platform.notify("Tessera", "Configuration reloaded"),
                Err(e) => self.report_error("Tessera: configuration not applied", &e),
            },
            TrayCommand::OpenConfig => {
                let path = self.options.config_path.clone().unwrap_or_else(tessera_config::paths::config_file);
                if !path.exists() {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    if let Err(e) = std::fs::write(&path, tessera_config::DEFAULT_CONFIG_TEMPLATE) {
                        tracing::warn!(path = %path.display(), error = %e, "cannot create configuration file");
                    }
                    self.watch_config();
                }
                self.platform.open_path(&path);
            }
            TrayCommand::OpenLogs => {
                let dir = tessera_config::paths::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                self.platform.open_path(&dir);
            }
            TrayCommand::OpenSettings => {
                let mut args = Vec::new();
                if let Some(p) = &self.options.config_path {
                    args.push("--config".to_owned());
                    args.push(p.display().to_string());
                }
                if let Err(e) = self.platform.spawn_companion("tessera-settings", &args) {
                    self.report_error("Tessera: cannot open the settings", &e.to_string());
                }
            }
            TrayCommand::RestartCompanions => {
                // Companions that can be asked to exit shut down cleanly first (tessera-fx
                // switches the LEDs off and repaints the desktop); they start again once they
                // exited.
                let now = self.now();
                self.bar.restart(now);
                self.fx.restart(now);
                self.update_companions();
            }
            TrayCommand::InstallUpdate => {
                if self.updates_refused().is_none()
                    && let Some(updater) = &self.updater
                    && let Err(e) = updater.ask()
                {
                    tracing::info!(error = %e, "the update dialog was not opened");
                }
            }
            TrayCommand::Quit => self.stopping = Some(Exit::Stopped("tray menu")),
        }
    }

    fn on_timer(&mut self, key: TimerKey) {
        let now = self.now();
        match key {
            TimerKey::Recheck(w) => {
                let pressed = self.wm.was_held(w) && self.platform.is_window(w) && self.platform.primary_button_down();
                let in_move_loop = self.held_drags.contains(&w) && !self.drop_cursor.contains_key(&w);
                if pressed && (self.wm.is_held(w, now) || in_move_loop) {
                    // Still dragged (in a move loop also beyond the time limit: its end places
                    // the window): look again shortly.
                    self.timers.schedule(TimerKey::Recheck(w), now + tessera_core::wm::HELD_RECHECK_MS);
                    return;
                }
                // Not kept beyond this recheck: a later show of the window is no drop.
                let dragged = self.held_drags.remove(&w);
                let dropped_at = self.drop_cursor.remove(&w);
                let event = match self.platform.window_info(w) {
                    None => Event::WindowDestroyed(w),
                    // Dragged in a move loop and dropped: placed where it was dropped. (Not when
                    // the time limit ends the hold during the drag: the end of the move loop then
                    // places the managed window.)
                    Some(info) if dragged && self.wm.was_held(w) && !pressed => {
                        let cursor = dropped_at.unwrap_or_else(|| self.platform.cursor_position());
                        Event::HeldReleased { info, cursor }
                    }
                    Some(info) => Event::Recheck(info),
                };
                self.wm.handle_event(event, now);
            }
            TimerKey::DisplayChange => {
                let monitors = self.platform.monitors();
                if monitors != self.monitors {
                    tracing::info!(count = monitors.len(), "display configuration changed");
                    self.monitors.clone_from(&monitors);
                    self.wm.handle_event(Event::MonitorsChanged(monitors), now);
                }
                // Explorer may show or repaint its icon view after display and setting changes.
                self.icons.resend();
                self.drive_icons();
            }
            TimerKey::SaveSession => self.save_session(),
            TimerKey::Maintenance => {
                let gone: Vec<WindowId> = self.wm.managed_windows().filter(|w| !self.platform.is_window(*w)).collect();
                for w in gone {
                    tracing::debug!(window = %w, "pruning window that disappeared without notification");
                    self.wm.handle_event(Event::WindowDestroyed(w), now);
                }
                self.prune_tracked();
                self.poll_companions();
                self.timers.schedule(TimerKey::Maintenance, now + MAINTENANCE_INTERVAL_MS);
            }
            TimerKey::Companions => self.poll_companions(),
            TimerKey::DesktopIcons => self.drive_icons(),
            TimerKey::DesktopIconsRetry => {
                self.icons.resend();
                self.drive_icons();
            }
            TimerKey::DesktopIconsHideCheck => self.check_icons_hidden(),
        }
    }

    // ----------------------------------------------------------------------------------------
    // Commands
    // ----------------------------------------------------------------------------------------

    /// Checks whether an IPC client may run `command`.
    ///
    /// While the daemon runs elevated, unelevated processes of the same user can still reach its
    /// pipe (it carries a medium integrity label so that `tesserac` and the bar work). Commands that
    /// would let such a process act with the daemon's elevation are therefore refused unless the
    /// client is elevated as well: `exec` (starts a program), `reload-configuration` (applies a
    /// user writable file that can contain `exec` bindings), `load` and `save` (read and write
    /// arbitrary paths).
    pub fn authorize(&self, command: &Command, peer: &Peer) -> Result<(), String> {
        if !self.platform.elevated() || peer.is_elevated() {
            return Ok(());
        }
        let name = match command {
            Command::Exec(_) => "exec",
            Command::ReloadConfiguration => "reload-configuration",
            Command::Load(_) => "load",
            Command::Save(_) => "save",
            _ => return Ok(()),
        };
        tracing::warn!(pid = ?peer.pid, command = name, "refused a privileged command from an unelevated client");
        Err(format!(
            "'{name}' was refused: Tessera runs elevated and the request comes from a process that is not elevated \
             (run tesserac from an elevated terminal, or use the tray menu)"
        ))
    }

    /// Whether the machine policy locks values a restored session would override: the layout,
    /// paddings, tiling and flip of the workspaces and the set of workspaces (the settings
    /// `quick-load`, the padding commands and `new-workspace` change, see
    /// [`tessera_config::policy::settings_changed_by`]).
    fn workspace_values_locked(&self) -> bool {
        [
            Command::QuickLoad,
            Command::ContainerPadding(0, 0, 0),
            Command::WorkspacePadding(0, 0, 0),
            Command::NewWorkspace(String::new()),
        ]
        .iter()
        .any(|c| tessera_config::locked_setting_for(c, &self.locked_keys).is_some())
    }

    /// Executes a command (window manager or daemon level). Returns an optional message.
    ///
    /// Commands that would change a setting locked by the machine policy are refused (see
    /// [`tessera_config::locked_setting_for`]); this covers IPC requests and hotkeys alike.
    pub fn run_command(&mut self, command: &Command) -> Result<Option<String>, String> {
        if let Some(key) = tessera_config::locked_setting_for(command, &self.locked_keys) {
            return Err(format!("'{command}' was refused: the setting {key} is locked by the machine policy"));
        }
        let now = self.now();
        let result = match command {
            Command::ReloadConfiguration => self.reload().map(|()| Some("configuration reloaded".to_owned())),
            Command::Stop => {
                self.stopping = Some(Exit::Stopped("stop command"));
                Ok(None)
            }
            Command::QuickSave => self.save_layout(&self.options.quicksave_file.clone()),
            Command::QuickLoad => self.load_layout(&self.options.quicksave_file.clone()),
            Command::Save(path) => self.save_layout(Path::new(path)),
            Command::Load(path) => self.load_layout(Path::new(path)),
            Command::FocusMonitorAtCursor => {
                let cursor = self.platform.cursor_position();
                match self.wm.monitor_at(cursor) {
                    Some(i) => {
                        self.wm.execute(&Command::FocusMonitor(i), now).map(|()| None).map_err(|e| e.to_string())
                    }
                    None => Err("there is no monitor under the cursor".to_owned()),
                }
            }
            Command::ShowDesktopIcons | Command::HideDesktopIcons | Command::ToggleDesktopIcons => {
                let what = match command {
                    Command::ShowDesktopIcons => IconsCommand::Show,
                    Command::HideDesktopIcons => IconsCommand::Hide,
                    _ => IconsCommand::Toggle,
                };
                self.observe_icons();
                let message = self.icons.command(what, now);
                self.drive_icons();
                Ok(Some(message))
            }
            other => self.wm.execute(other, now).map(|()| None).map_err(|e| e.to_string()),
        };
        if matches!(
            command,
            Command::TogglePause
                | Command::ToggleFocusFollowsMouse
                | Command::FocusFollowsMouse(_)
                | Command::QuickLoad
        ) {
            self.sync_runtime_state();
        }
        result
    }

    fn save_layout(&mut self, path: &Path) -> Result<Option<String>, String> {
        let state = self.wm.layout_state();
        store::save_json(path, &state).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(Some(format!("layout saved to {}", path.display())))
    }

    fn load_layout(&mut self, path: &Path) -> Result<Option<String>, String> {
        let state: Vec<WorkspaceLayoutState> = store::load_json(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?
            .ok_or_else(|| format!("{} does not exist", path.display()))?;
        self.wm.apply_layout_state(&state);
        Ok(None)
    }

    // ----------------------------------------------------------------------------------------
    // Configuration
    // ----------------------------------------------------------------------------------------

    /// Reloads the configuration files. On error the running configuration stays active, unless
    /// the machine policy now locks settings the running configuration does not lock (e.g. a
    /// policy with a mistake was deployed): then what can be applied is applied with the policy's
    /// locks (fail closed, see [`tessera_config::load_with_fallback`]), and the error is returned
    /// as well.
    pub fn reload(&mut self) -> Result<(), String> {
        let path = self.options.config_path.clone();
        let error = match tessera_config::load(path.as_deref()) {
            Ok(loaded) => {
                for w in &loaded.warnings {
                    tracing::warn!("{w}");
                }
                return self.apply_config(loaded);
            }
            Err(e) => e.to_string(),
        };
        let (fallback, message) = load_config(path.as_deref());
        let beyond = fallback.locks_beyond(&self.locked_keys);
        if beyond.is_empty() {
            return Err(error);
        }
        tracing::warn!(locked = ?beyond, "the machine policy locks more settings: applying what can be applied");
        self.apply_config(fallback)?;
        Err(message.unwrap_or(error))
    }

    fn apply_config(&mut self, loaded: LoadedConfig) -> Result<(), String> {
        self.wm.update_settings(loaded.config.wm_settings(), self.now()).map_err(|e| e.to_string())?;
        let community_changed = loaded.config.community_rules != self.config.community_rules;
        let update_changed = loaded.config.update != self.config.update;
        let rules_changed = loaded.config.rules != self.config.rules;
        self.platform.configure(self.wm.settings());
        let (hotkeys, errors) = HotkeyEngine::new(&loaded.config.hotkeys);
        for e in errors {
            tracing::warn!("{e}");
        }
        if hotkeys != self.hotkeys {
            self.hotkeys = hotkeys;
            self.reported_hotkey_errors.clear();
            self.platform.set_hotkeys(self.hotkeys.registrations());
        }
        // Every source is watched, also machine files that do not exist yet: a policy deployed
        // later applies without a restart.
        let files = loaded.watch_paths();
        let rewatch =
            files != self.config_files || loaded.config.daemon.watch_config != self.config.daemon.watch_config;
        self.config_files = files;
        self.locked_keys = loaded.runtime_locked_keys();
        self.config = loaded.config;
        let now = self.now();
        self.icons.configure(&self.config.desktop_icons, now);
        if rewatch {
            self.watch_config();
        }
        // A changed rule may manage a window the old rules (or the heuristics) left alone, e.g. a
        // `layered` option for an open window.
        let mut rescan = rules_changed;
        if community_changed || rules_changed {
            if !self.config.community_rules.enabled {
                // Nothing to compile: off at once.
                rescan |= self.clear_community_rules();
            }
            if let Some(updater) = &self.community {
                updater.configure(self.config.community_rules.clone(), self.config.rules.clone());
            }
        }
        if update_changed && let Some(updater) = &self.updater {
            updater.configure(self.config.update.clone());
        }
        self.sync_runtime_state();
        self.update_companions();
        if rescan {
            // The windows the rules ignored are managed now (as after a new community version).
            self.manage_unmanaged_windows();
        }
        tracing::info!("configuration applied");
        Ok(())
    }

    // ----------------------------------------------------------------------------------------
    // Community rules
    // ----------------------------------------------------------------------------------------

    /// Starts the updater thread of the community rules (once).
    fn start_community_updates(&mut self) {
        if !self.options.community_updates || self.community.is_some() {
            return;
        }
        let Some(tx) = self.msg_tx.clone() else { return };
        match community::spawn_with(
            self.platform.community_http(),
            self.platform.community_clock(),
            self.options.community_cache.clone(),
            self.config.community_rules.clone(),
            self.config.rules.clone(),
            tx,
        ) {
            Ok(handle) => self.community = Some(handle),
            Err(e) => tracing::warn!(error = %e, "cannot start the community rules updater"),
        }
    }

    /// Applies community rules compiled by the updater thread (unless they are older than the
    /// ones in use): the managed windows are evaluated again (see
    /// `WindowManager::set_community_layer`). Returns whether the rules changed.
    fn apply_community_rules(&mut self, prepared: Arc<community::Prepared>) -> bool {
        if prepared.generation <= self.community_rules.generation {
            return false;
        }
        if !self.config.community_rules.enabled && !prepared.layer.is_empty() {
            // Sent before the updater learned that the rules are switched off (a download that
            // finished during the reload): the updater's next version is empty.
            tracing::debug!(
                generation = prepared.generation,
                "community rules switched off: a newer version is dropped"
            );
            return false;
        }
        let current = self.wm.community_rules();
        let changed = !Arc::ptr_eq(&prepared.layer, current) && !(prepared.layer.is_empty() && current.is_empty());
        if changed {
            if let Err(e) = self.wm.set_community_layer(Arc::clone(&prepared.layer)) {
                tracing::warn!("community rules not applied: {e}");
                return false;
            }
            let p = &prepared;
            let total = p.layer.len();
            tracing::info!(added = p.added, removed = p.removed, total, source = p.source, "community rules applied");
        }
        for o in &prepared.overridden {
            tracing::info!(
                entry = %o.entry,
                rule = %o.conditions,
                effect = %o.effect,
                by = %o.by,
                instead = %o.instead,
                "community rules: a rule of yours overrides a community rule"
            );
        }
        for u in &prepared.uncovered {
            tracing::info!(
                entry = %u.entry,
                rule = %u.conditions,
                by = %u.by,
                missing = %u.missing.join(", "),
                "community rules: a community ignore stays in force for some windows of a rule of yours, which does \
                 not look at their {} (add that condition to your rule to manage them)",
                u.missing.join(" and ")
            );
        }
        self.community_rules = prepared;
        changed
    }

    /// Removes the community rules at once (they were switched off). Returns whether rules were
    /// removed: the visible windows they ignored are to be offered again
    /// ([`Self::manage_unmanaged_windows`]).
    fn clear_community_rules(&mut self) -> bool {
        let removed = !self.wm.community_rules().is_empty();
        if let Err(e) = self.wm.set_community_layer(Arc::default()) {
            tracing::warn!("community rules not removed: {e}");
            return false;
        }
        // The updater's next version (empty as well) supersedes this one; versions with rules
        // are dropped while the rules are switched off (see `apply_community_rules`).
        let generation = self.community_rules.generation;
        self.community_rules =
            Arc::new(community::Prepared { generation, source: "configuration", ..Default::default() });
        removed
    }

    /// Offers the visible windows that are not managed to the window manager again, after the
    /// community rules or the user's rules changed (a window they ignored before may be managed
    /// now). Windows the user unmanaged stay unmanaged; the focus stays with the foreground window.
    fn manage_unmanaged_windows(&mut self) {
        let mut offered = false;
        for w in self.platform.top_level_windows() {
            if self.wm.is_managed(w) {
                continue;
            }
            if let Some(info) = self.platform.window_info(w)
                && info.flags.visible
                && !info.flags.minimized
                && !info.flags.cloaked
            {
                let now = self.now();
                self.wm.handle_event(Event::WindowShown(info), now);
                self.flush();
                offered = true;
            }
        }
        if offered {
            // A newly managed window takes the focus of its workspace, but Windows did not
            // activate it: the next command acts on the window the user works in.
            let fg = self.platform.foreground_window().and_then(|w| self.platform.window_info(w));
            let now = self.now();
            self.wm.handle_event(Event::WindowFocused(fg), now);
            self.flush();
        }
    }

    /// Whether the machine policy sets `[community_rules] enabled`.
    fn community_locked(&self) -> bool {
        self.locked_keys.iter().any(|k| {
            k == tessera_config::policy::ALL_SETTINGS || k == "community_rules" || k == "community_rules.enabled"
        })
    }

    /// The status of the community rules (`tesserac rules community`).
    fn community_status(&self) -> CommunityStatus {
        let config = &self.config.community_rules;
        let mut s = self.community.as_ref().map(community::Handle::status).unwrap_or_default();
        s.enabled = config.enabled;
        s.locked = self.community_locked();
        s.url.clone_from(&config.url);
        s.interval_hours = config.interval_hours;
        s.cache_file = self.options.community_cache.display().to_string();
        let applied = &self.community_rules;
        s.entries = applied.entries;
        s.excluded = applied.excluded;
        s.skipped.clone_from(&applied.skipped);
        s.overridden.clone_from(&applied.overridden);
        s.uncovered.clone_from(&applied.uncovered);
        s.rules = self.wm.community_rules().len();
        if !config.enabled {
            s.next_check = None;
            s.checking = false;
        }
        s
    }

    // ----------------------------------------------------------------------------------------
    // Updates of Tessera

    /// Starts the update thread (once).
    fn start_updater(&mut self) {
        let Some(paths) = self.options.updates.clone() else { return };
        if self.updater.is_some() {
            return;
        }
        let Some(tx) = self.msg_tx.clone() else { return };
        match crate::updater::spawn(
            self.platform.update_http(),
            self.platform.update_clock(),
            self.platform.update_system(),
            paths,
            self.config.update.clone(),
            env!("CARGO_PKG_VERSION"),
            Box::new(move |notice| {
                let _ = tx.send(Msg::Update(notice));
            }),
        ) {
            Ok(handle) => self.updater = Some(handle),
            Err(e) => tracing::warn!(error = %e, "cannot start the updater"),
        }
    }

    /// An elevated Tessera installs updates only on behalf of elevated clients or the tray: a
    /// process without administrator rights must not start an installation as if it had them
    /// (the installer runs with normal rights and Windows asks anyway, see
    /// [`crate::updater::System::install`]).
    fn authorize_update(&self, peer: &Peer) -> Result<(), String> {
        if !self.platform.elevated() || peer.is_elevated() {
            return Ok(());
        }
        tracing::warn!(pid = ?peer.pid, "refused install-update from an unelevated client");
        Err("'install-update' was refused: Tessera runs elevated and the request comes from a process that is not \
             elevated (run tesserac from an elevated terminal, or use the tray menu)"
            .to_owned())
    }

    /// Whether the machine policy sets `[update] enabled`.
    fn update_locked(&self) -> bool {
        self.locked_keys
            .iter()
            .any(|k| k == tessera_config::policy::ALL_SETTINGS || k == "update" || k == "update.enabled")
    }

    /// Why updates are refused: the machine policy switched them off.
    fn updates_refused(&self) -> Option<&'static str> {
        (!self.config.update.enabled && self.update_locked()).then_some("updates are disabled by the machine policy")
    }

    /// The update thread found a new version (or none is offered any more).
    fn update_notice(&mut self, notice: crate::updater::UpdateNotice) {
        self.update_available = notice.available;
        if notice.announce
            && self.updates_refused().is_none()
            && let Some(v) = &self.update_available
        {
            self.platform.notify_update(
                &format!("Tessera {v} is available"),
                "Click here or choose \u{201c}Install update\u{201d} in the tray menu to install it.",
            );
        }
        self.sync_tray();
    }

    /// The updater's status (`tesserac update status`).
    fn update_status(&self) -> tessera_config::update::UpdateStatus {
        let mut s = self.updater.as_ref().map(crate::updater::Handle::status).unwrap_or_else(|| {
            tessera_config::update::UpdateStatus {
                current: env!("CARGO_PKG_VERSION").to_owned(),
                releases_page: tessera_config::update::RELEASES_PAGE.to_owned(),
                ..Default::default()
            }
        });
        s.enabled = self.config.update.enabled;
        s.channel = self.config.update.channel;
        s.interval_hours = self.config.update.interval_hours;
        s.locked = self.update_locked();
        s.elevated = self.platform.elevated();
        s
    }

    fn check_for_update(&self) -> Result<String, String> {
        if let Some(reason) = self.updates_refused() {
            return Err(reason.to_owned());
        }
        self.updater.as_ref().ok_or("the updater is not running")?.check()?;
        Ok("looking for a new version of Tessera".to_owned())
    }

    fn install_update(&self, version: &str) -> Result<String, String> {
        if let Some(reason) = self.updates_refused() {
            return Err(reason.to_owned());
        }
        self.updater.as_ref().ok_or("the updater is not running")?.install(version)
    }

    /// `tesserac rules update`: starts a check for a new version.
    fn update_community_rules(&self) -> Result<String, String> {
        if !self.config.community_rules.enabled {
            return Err(if self.community_locked() {
                "the community rules are disabled by the machine policy".to_owned()
            } else {
                "the community rules are disabled ([community_rules] enabled = false)".to_owned()
            });
        }
        let updater = self.community.as_ref().ok_or(community::NOT_RUNNING)?;
        updater.check_now()?;
        Ok("checking for a new version of the community rules".to_owned())
    }

    fn watch_config(&mut self) {
        self.watcher = None;
        if !self.config.daemon.watch_config {
            return;
        }
        let Some(tx) = self.msg_tx.clone() else { return };
        match tessera_config::watch::watch_files(&self.config_files, move || {
            let _ = tx.send(Msg::ConfigChanged);
        }) {
            Ok(w) => self.watcher = Some(Box::new(w)),
            Err(e) => tracing::warn!(error = %e, "cannot watch the configuration files; hot reload is disabled"),
        }
    }

    // ----------------------------------------------------------------------------------------
    // State publication and persistence
    // ----------------------------------------------------------------------------------------

    fn state_changed(&mut self, reason: &'static str) {
        if reason != "title" {
            let now = self.now();
            self.timers.schedule_if_idle(TimerKey::SaveSession, now + SESSION_SAVE_DELAY_MS);
        }
        let mut pids: Vec<u32> =
            self.wm.managed_windows().filter_map(|w| self.wm.window_info(w)).map(|i| i.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        if pids != self.watched {
            self.watched.clone_from(&pids);
            self.platform.set_watched_processes(pids);
        }
        if reason == "pause" || reason == "settings" {
            self.sync_runtime_state();
        }
        if self.notifications.receiver_count() > 0 {
            let _ = self.notifications.send(Notification {
                event: reason.to_owned(),
                state: Some(self.wm.snapshot()),
                data: None,
            });
        }
    }

    /// Mirrors runtime toggles that the platform layer implements (focus follows mouse, tray).
    fn sync_runtime_state(&mut self) {
        let snapshot_ffm = self.wm.focus_follows_mouse();
        if snapshot_ffm != self.ffm {
            self.ffm = snapshot_ffm;
            self.platform.set_focus_follows_mouse(snapshot_ffm);
        }
        // A pause shows the desktop icons as Windows draws them.
        let now = self.now();
        self.icons.set_paused(self.wm.is_paused(), now);
        self.drive_icons();
        self.sync_tray();
    }

    // ----------------------------------------------------------------------------------------
    // Desktop icons
    // ----------------------------------------------------------------------------------------

    /// Applies what the desktop icons should look like now, schedules their next step and
    /// switches the reports of activity over the desktop on or off.
    fn drive_icons(&mut self) {
        let now = self.now();
        if let Some(look) = self.icons.poll(now) {
            let changes = IconChanges { layered: look.visible && look.alpha < 255, hidden: !look.visible };
            let listed = self.tracked.desktop_icons.union(changes);
            if listed != self.tracked.desktop_icons {
                // Recorded before the change: a crash in between must not leave the icons
                // changed.
                self.tracked.desktop_icons = listed;
                self.save_recovery();
            }
            // Icons Tessera never changed need not be given their normal look.
            if listed.any() {
                self.platform.set_desktop_icons(look);
                // Whether this look takes effect is seen later.
                self.icons_hide_seen = false;
                if look.visible {
                    self.timers.cancel(&TimerKey::DesktopIconsHideCheck);
                } else {
                    self.icon_hide_checks = ICON_HIDE_CHECKS;
                    self.timers.schedule(TimerKey::DesktopIconsHideCheck, now + ICON_HIDE_SETTLE_MS);
                }
            }
            if !look.visible {
                self.icons_hidden_at = now;
            }
        }
        match self.icons.next_deadline(now) {
            Some(at) => {
                // Always in the future: `fire_timers` must not run the same step again.
                let at = at.max(now + 1);
                if self.timers.deadline(&TimerKey::DesktopIcons) != Some(at) {
                    self.timers.schedule(TimerKey::DesktopIcons, at);
                }
            }
            None => self.timers.cancel(&TimerKey::DesktopIcons),
        }
        let tracking = self.icons.wants_tracking();
        if tracking != self.icon_tracking {
            self.icon_tracking = tracking;
            self.platform.set_desktop_tracking(tracking);
        }
    }

    /// The foreground window changed: the desktop got (or lost) the focus, or a fullscreen
    /// application covers it.
    fn desktop_foreground(&mut self, info: Option<&tessera_core::WindowInfo>) {
        let desktop = info.is_some_and(|i| tessera_common::desktop::is_desktop_class(&i.class));
        let fullscreen = info.is_some_and(|i| i.flags.fullscreen);
        let now = self.now();
        self.icons.foreground(desktop, fullscreen, now);
        self.drive_icons();
    }

    fn on_icons_report(&mut self, report: IconsReport) {
        let now = self.now();
        match report {
            IconsReport::NotFound => {
                self.icons.found(false);
                self.icons_hide_seen = false;
                // Every look sent while the view is missing reports it (a fade sends ten): one
                // attempt per interval, whatever made the next one.
                if !self.timers.is_pending(&TimerKey::DesktopIconsRetry) {
                    if self.icon_retries < ICON_RETRIES {
                        self.icon_retries += 1;
                        self.timers.schedule(TimerKey::DesktopIconsRetry, now + ICON_RETRY_MS);
                    } else if self.icon_retries == ICON_RETRIES {
                        self.icon_retries += 1;
                        tracing::warn!("the desktop icon view was not found; trying again when Explorer starts");
                    }
                }
            }
            IconsReport::Found => {
                self.icons.found(true);
                self.icons_hide_seen = false;
                self.icon_retries = 0;
                self.icons.new_view(now);
            }
            IconsReport::OpacityUnsupported(reason) => {
                tracing::warn!(%reason, "the desktop icons cannot be made translucent; they are only shown and hidden");
                self.icons.opacity_failed(reason, now);
                // The worker never layers the view again: if it holds no layering (the shell had
                // made the view layered itself, or the layering is gone), there is none to undo.
                if self.tracked.desktop_icons.layered && !self.platform.desktop_icons_changed().layered {
                    self.tracked.desktop_icons.layered = false;
                    self.save_recovery();
                }
            }
        }
        self.drive_icons();
    }

    /// Before a desktop icons command or status: icons Tessera hid that are shown now were shown
    /// by the shell (the user switched Windows' own "Show desktop icons" on again). Tessera takes
    /// them as shown, so the status says so and a toggle hides them with one press.
    ///
    /// Only the view Tessera hid counts, and only once Tessera has seen the hiding take effect
    /// (the view hidden after Tessera handed out the hidden look: [`Self::check_icons_hidden`]
    /// or an earlier status). A view Explorer has not hidden yet (busy) says nothing about the
    /// shell's setting, and neither does a new view, which Explorer creates shown whatever
    /// Tessera did to the old one: the platform reads only the view the style worker knows, and
    /// nothing is read while the worker has not looked at the view since Explorer restarted or
    /// the view went missing (an attempt is due, or the view was not found), nor before the
    /// worker gave a new view a look (it reports `Found` and publishes the view only with the
    /// next look, normally the one sent after `Found`, which resets `icons_hide_seen`). The
    /// attempt gives a new view the current look.
    fn observe_icons(&mut self) {
        let now = self.now();
        if !self.icons_hidden_in_place() || now < self.icons_hidden_at.saturating_add(ICON_HIDE_SETTLE_MS) {
            return;
        }
        let Some(look) = self.platform.desktop_icons_look() else { return };
        if !look.visible {
            self.icons_hide_seen = true;
        } else if self.icons_hide_seen {
            tracing::info!("the desktop icons Tessera hid were shown by the shell; taken as shown");
            self.icons.shown_by_shell(look.alpha, now);
            self.drive_icons();
        }
    }

    /// Whether the icons Tessera hid are to be hidden now and the style worker knows the view:
    /// what [`Self::observe_icons`] and [`Self::check_icons_hidden`] read.
    fn icons_hidden_in_place(&self) -> bool {
        self.tracked.desktop_icons.hidden
            && !self.icons.sent().visible
            && !self.icons.view_missing()
            && !self.timers.is_pending(&TimerKey::DesktopIconsRetry)
    }

    /// A while after Tessera hid the icons: reads the view to see the hiding take effect, again
    /// later while it has not (Explorer busy, or a new view), up to [`ICON_HIDE_CHECKS`] times.
    /// Only reads; a view that is still shown is not taken as shown by the shell here.
    fn check_icons_hidden(&mut self) {
        if !self.icons_hidden_in_place() || self.icons_hide_seen {
            return;
        }
        if self.platform.desktop_icons_look().is_some_and(|l| !l.visible) {
            self.icons_hide_seen = true;
        } else if self.icon_hide_checks > 1 {
            self.icon_hide_checks -= 1;
            let now = self.now();
            self.timers.schedule(TimerKey::DesktopIconsHideCheck, now + ICON_HIDE_SETTLE_MS);
        }
    }

    fn sync_tray(&mut self) {
        let paused = self.wm.is_paused();
        let mut tooltip = format!("Tessera {}", env!("CARGO_PKG_VERSION"));
        if paused {
            tooltip.push_str(" (paused)");
        }
        if let Some(mode) = self.hotkeys.mode() {
            tooltip.push_str(&format!(" [{mode}]"));
        }
        let update = self.update_available.clone().filter(|_| self.updates_refused().is_none());
        if let Some(v) = &update {
            tooltip.push_str(&format!("\nUpdate {v} available"));
        }
        let status = TrayStatus { paused, tooltip, update };
        if status != self.tray {
            self.platform.set_tray_status(&status);
            self.tray = status;
        }
    }

    fn save_session(&mut self) {
        self.timers.cancel(&TimerKey::SaveSession);
        let session = self.wm.session();
        self.writer.save(&self.options.session_file, &session, Durability::Durable);
    }

    /// Persists the recovery list immediately (crash recovery must not depend on the debounced
    /// session file). It only matters while this boot lasts, so it is not flushed to the disk.
    fn save_recovery(&mut self) {
        self.tracked_dirty = false;
        let state = self.tracked.to_state();
        if state == self.tracked_saved {
            return;
        }
        self.writer.save(&self.options.recovery_file, &state, Durability::Process);
        self.tracked_saved = state;
    }

    /// What [`Self::shutdown`] does, from the recovery list alone (used when `shutdown` failed):
    /// shows the windows Tessera hid, gives back opacity and title bars, and waits for the style
    /// worker and the writer. The recovery file keeps what it lists, so a change that could not
    /// be made is made by the next start.
    fn emergency_restore(&mut self) {
        for w in self.tracked.hidden.keys().copied().collect::<Vec<_>>() {
            self.show_tracked(w);
        }
        self.tracked.hidden.clear();
        self.tracked.minimized.clear();
        self.mirror_hidden();
        for w in self.tracked.transparent.keys().copied().collect::<Vec<_>>() {
            self.platform.apply(&Effect::SetAlpha { window: w, alpha: None });
        }
        for w in self.tracked.captionless.keys().copied().collect::<Vec<_>>() {
            self.platform.apply(&Effect::SetTitlebar { window: w, visible: true });
        }
        if self.tracked.desktop_icons.any() {
            self.platform.set_desktop_icons(Look::NORMAL);
        }
        if self.platform.flush_styles(STYLE_FLUSH_TIMEOUT).is_none() {
            tracing::warn!("the style worker did not finish in time; the next start restores what is left");
        }
        let _ = self.writer.flush(WRITE_FLUSH_TIMEOUT);
        self.platform.quit();
    }

    /// Shows a window that Tessera hid, the way it was hidden (the executor may have forgotten it:
    /// the core released it). A window hidden by minimizing that is invisible now was hidden by
    /// its application and stays hidden.
    fn show_tracked(&mut self, w: WindowId) {
        let how = self.tracked.hiding(w);
        self.show_tracked_as(w, how);
    }

    fn show_tracked_as(&mut self, w: WindowId, how: HidingBehaviour) {
        self.platform.adopt_hidden(w, how);
        self.platform.apply(&Effect::Show(w));
    }

    /// The platform gave a window its title bar back (or the window is gone).
    fn titlebar_confirmed(&mut self, w: WindowId) {
        // A later request may have removed the title bar again (`titlebar_restores` no longer
        // lists the window then), and the confirmation may belong to an earlier restore while
        // the latest one is still queued: only a window that has its title bar now (or is gone)
        // leaves the list.
        if !self.titlebar_restores.contains(&w) || self.platform.window_info(w).is_some_and(|i| !i.flags.caption) {
            return;
        }
        self.titlebar_restores.remove(&w);
        if self.tracked.captionless.remove(&w).is_some() {
            self.tracked_dirty = true;
        }
    }

    /// The identity of a window, recorded when Tessera changes it.
    fn identity(&mut self, w: WindowId) -> SessionWindow {
        if let Some(info) = self.wm.window_info(w) {
            return SessionWindow::of(info);
        }
        self.platform.window_info(w).map_or_else(
            // Never matches a live window: an unknown window is not touched after a crash.
            || SessionWindow { id: w, exe: String::new(), pid: 0, process_started: 0 },
            |info| SessionWindow::of(&info),
        )
    }

    fn prune_tracked(&mut self) {
        // Destroyed windows never need to be restored.
        let candidates: Vec<WindowId> = self
            .tracked
            .hidden
            .keys()
            .chain(self.tracked.transparent.keys())
            .chain(self.tracked.captionless.keys())
            .copied()
            .filter(|w| !self.wm.is_managed(*w))
            .collect();
        for w in candidates {
            if !self.platform.is_window(w) && self.tracked.forget(w) {
                self.tracked_dirty = true;
            }
        }
        self.mirror_hidden();
    }

    fn mirror_hidden(&self) {
        if let Ok(mut m) = self.options.hidden_mirror.lock() {
            *m = self.tracked.hidden.keys().map(|w| (*w, self.tracked.hiding(*w))).collect();
        }
    }

    /// Logs an error and shows it as a desktop notification (if enabled).
    pub fn report(&mut self, title: &str, body: &str) {
        self.report_error(title, body);
    }

    fn report_error(&mut self, title: &str, body: &str) {
        tracing::warn!("{title}: {body}");
        if self.config.daemon.notify_errors {
            self.platform.notify(title, body);
        }
    }

    // ----------------------------------------------------------------------------------------
    // Companions
    // ----------------------------------------------------------------------------------------

    fn companion_args(&self) -> Vec<String> {
        let mut args = vec!["--parent-pid".to_owned(), std::process::id().to_string()];
        if let Some(p) = &self.options.config_path {
            args.push("--config".to_owned());
            args.push(p.display().to_string());
        }
        args
    }

    fn update_companions(&mut self) {
        let now = self.now();
        let c = &self.config;
        let bar = self.options.companions && c.daemon.start_bar && c.bar.enabled;
        let fx = self.options.companions && c.daemon.start_fx && (c.wallpaper.enabled || c.rgb.enabled);
        let a = self.bar.set_wanted(bar, now);
        self.companion_action(true, a);
        let a = self.fx.set_wanted(fx, now);
        self.companion_action(false, a);
    }

    fn poll_companions(&mut self) {
        let now = self.now();
        let a = self.bar.poll(now);
        self.companion_action(true, a);
        let a = self.fx.poll(now);
        self.companion_action(false, a);
    }

    fn companion_action(&mut self, bar: bool, action: Action) {
        let now = self.now();
        match action {
            Action::None => {}
            Action::Start => {
                let args = self.companion_args();
                let sup = if bar { &mut self.bar } else { &mut self.fx };
                match self.platform.spawn_companion(sup.name, &args) {
                    Ok(child) => sup.started(child, now),
                    Err(e) => {
                        tracing::warn!(companion = sup.name, error = %e, "cannot start companion");
                        let _ = sup.start_failed(now);
                    }
                }
            }
            Action::RetryAt(at) => {
                // Both companions share the timer; it fires at the earlier restart time.
                let due = self.timers.deadline(&TimerKey::Companions).map_or(at, |d| d.min(at));
                self.timers.schedule(TimerKey::Companions, due.max(now));
            }
        }
    }

    // ----------------------------------------------------------------------------------------
    // Crash recovery
    // ----------------------------------------------------------------------------------------

    /// Called after a panic while handling a message: restores the desktop and starts over with
    /// a fresh state machine. Stops the daemon after repeated failures.
    fn recover_from_panic(&mut self) {
        let now = self.now();
        self.panics.retain(|t| now.saturating_sub(*t) < PANIC_WINDOW_MS);
        self.panics.push(now);
        tracing::error!(
            count = self.panics.len(),
            "internal error; restoring windows and restarting the window manager"
        );
        // Undo the decorations of the old state machine too (transparency, borders, stackbars):
        // the new one starts from a clean desktop.
        self.restore_desktop();
        if self.panics.len() > MAX_PANICS {
            self.stopping = Some(Exit::Failed(format!("{} internal errors within 10 minutes", self.panics.len())));
            return;
        }
        match WindowManager::new(self.config.wm_settings()) {
            Ok(wm) => {
                // Keep the windows that were alive; the arrangement starts from scratch.
                self.wm = wm;
                // The compiled community rules are reused, not compiled again.
                if let Err(e) = self.wm.set_community_layer(Arc::clone(&self.community_rules.layer)) {
                    tracing::warn!("community rules not applied after the restart: {e}");
                }
                self.moving = None;
                self.held_drags.clear();
                self.drop_cursor.clear();
                self.timers = TimerQueue::default();
                self.options.restore_session = false;
                let result = catch_unwind(AssertUnwindSafe(|| self.take_over(false)));
                if result.is_err() {
                    self.stopping = Some(Exit::Failed("window manager could not be restarted".into()));
                }
            }
            Err(e) => self.stopping = Some(Exit::Failed(e.to_string())),
        }
        self.report_error(
            "Tessera recovered from an internal error",
            "Windows were restored and re-arranged. Please report the log file.",
        );
    }
}

#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod sim;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_desktop_icons;
#[cfg(test)]
mod tests_p10a2;
#[cfg(test)]
mod tests_p10a3;
#[cfg(test)]
mod tests_rv3_2;

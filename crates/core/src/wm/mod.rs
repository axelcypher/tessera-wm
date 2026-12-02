//! The window manager state machine.
//!
//! The [`WindowManager`] consumes [`Event`]s from the platform layer and [`Command`]s from users
//! and produces [`Effect`]s. It never talks to the operating system itself, which makes the whole
//! window management logic deterministic and testable.
//!
//! Design principles that keep it robust:
//!
//! * **Single source of truth** – window locations live only in the monitor/workspace tree;
//!   lookups scan the tree instead of maintaining redundant indices that could drift.
//! * **Declarative reconciliation** – mutations only change the tree; [`WindowManager::take_effects`]
//!   computes the desired state (positions, visibility, focus, borders) and emits the minimal diff
//!   against what was last applied.
//! * **Self-caused event filtering** – every hide/show the window manager requests is recorded
//!   with an expiry, so the resulting OS events are not mistaken for user actions (the root cause
//!   of "disappearing windows" bugs in other tiling window managers). Events also carry the
//!   window's *current* state, so stale notifications are recognised even after the expiry.
//!
//! # Calling contract
//!
//! 1. Feed **one** event or command ([`WindowManager::handle_event`],
//!    [`WindowManager::execute`]).
//! 2. Call [`WindowManager::take_effects`] and apply the effects in the order given.
//! 3. Repeat. The window information carried by the next event must be gathered *after* the
//!    effects of the previous step were applied (see [`Event`]).
//!
//! `take_effects` is cheap when nothing changed (a dirty flag skips reconciliation), so calling
//! it after every input costs nothing. Feeding several inputs before taking effects is not
//! part of the contract: the handlers judge notifications against the state that was last
//! applied, and a command whose effects are still pending changes what "applied" means. The
//! handlers are nevertheless written to fail safe in that situation (a notification that agrees
//! with the last applied state is never mistaken for a user action), and the property tests
//! exercise batched notifications.
//!
//! # Effects
//!
//! Effects are emitted in the order they must be applied:
//!
//! 1. effects of the handled input itself: native state changes requested by commands and
//!    rules ([`Effect::Restore`], [`Effect::Unmaximize`], [`Effect::Maximize`],
//!    [`Effect::Minimize`], [`Effect::Close`]),
//!    [`Effect::Recheck`] requests and positions of floating windows;
//! 2. the reconciliation diff: positions of tiled windows, then the stackbars, then shows, then
//!    hides, then focus, then decorations (borders, title bars, transparency);
//! 3. [`Effect::StateChanged`] last.
//!
//! [`Effect::Restore`] ends the native maximized or minimized state of a window; it is only
//! emitted for explicit user requests. [`Effect::Unmaximize`] only ends a native maximization
//! and never restores a minimized window. Neither must make a hidden window visible: platforms
//! defer them until the window is shown (the Windows daemon applies them as part of the next
//! [`Effect::Show`]). When the window manager stops listing a hidden window in
//! [`WindowManager::hidden_windows`] without having shown it (the user or its application
//! brought it back), the platform carries out a deferred [`Effect::Unmaximize`] if the window
//! is visible and drops a deferred [`Effect::Restore`] (the Windows daemon's
//! `Platform::release_hidden`). A window that minimize-hiding keeps minimized may have its
//! placement changed at once instead, which does not show it (see [`Effect::Unmaximize`]).

mod commands;
mod events;
mod monitors;
mod session;
mod stack_groups;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::command::Command;
use crate::event::{BorderKind, Effect, Event, Stackbar, StackbarTab};
use crate::geometry::{Point, Rect, scale_i32};
use crate::layout::{LayoutContext, arrange, clamp_scroll_offset};
use crate::model::{Container, FloatingWindow, Monitor};
use crate::rules::{ClassifyOptions, RuleAction, RuleError, RuleLayer, RuleOutcome, RuleSet};
use crate::settings::{BorderImplementation, HidingBehaviour, TransparencyMode, WmSettings};
use crate::settings::{NewWindowBehaviour, StackbarMode};
use crate::snapshot::SessionMonitor;
use crate::window::{WindowId, WindowInfo};

pub use commands::{CommandError, QUERIES, WorkspaceLayoutState};
pub use monitors::assign_monitors;

/// How long an expected (self-caused) show/hide event is remembered.
const PENDING_TTL_MS: u64 = 2_500;
/// How long "maximized" reports after Tessera ended a native maximization count as stale. The
/// request is applied asynchronously, but within milliseconds unless the application hangs; a
/// user who maximizes the window again right afterwards must not be ignored for long.
const UNMAXIMIZE_GUARD_MS: u64 = 400;
/// A window that goes away within this time after Tessera started managing it gives the focus of
/// its stack and workspace back (see `detach`).
const SHORT_LIVED_MS: u64 = 1_500;
/// Size of the most-recently-used focus history.
const FOCUS_HISTORY: usize = 64;
/// Extra time after which a slow-start window is managed even if its recheck was lost.
const SLOW_START_GRACE_MS: u64 = 2_000;
/// Upper bound of the resize step (the configuration validator enforces the same range).
const MAX_RESIZE_DELTA: i32 = 2_000;
/// Resize deltas smaller than this (in pixels) are treated as noise when a drag ends.
const DRAG_NOISE_PX: i32 = 3;
/// An application that keeps undoing the always-on-top state of an `always_on_top` rule is
/// corrected at most this often within [`TOPMOST_BURST_MS`] (the first request does not count);
/// then Tessera waits until the period is over (no endless tug of war with an application that
/// changes it back at once).
const TOPMOST_BURST_MAX: u8 = 4;
/// See [`TOPMOST_BURST_MAX`].
const TOPMOST_BURST_MS: u64 = 10_000;
/// For this long after Tessera changed the always-on-top state of a window, reports that still
/// show the previous state are taken as stale: the window's thread carries the request out later
/// (`SWP_ASYNCWINDOWPOS`), and events read before that must not count as the application changing
/// it back.
const TOPMOST_GUARD_MS: u64 = 400;

/// Result of the layout pass of a reconciliation.
struct DesiredLayout {
    /// Windows that must be visible.
    visible: BTreeSet<WindowId>,
    /// Target frames: window, rectangle, whether it is tiled.
    positions: Vec<(WindowId, Rect, bool)>,
    /// Stackbars of the visible containers.
    bars: Vec<Stackbar>,
}

/// Where a managed window currently lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    /// In a container of a workspace.
    Tiled {
        /// Monitor index.
        monitor: usize,
        /// Workspace index on the monitor.
        workspace: usize,
        /// Container index on the workspace.
        container: usize,
        /// Position of the window in the container's stack.
        index: usize,
    },
    /// A floating window of a workspace.
    Floating {
        /// Monitor index.
        monitor: usize,
        /// Workspace index on the monitor.
        workspace: usize,
        /// Index in the workspace's floating window list.
        index: usize,
    },
    /// Visible on every workspace; index into the sticky window list.
    Sticky(usize),
    /// Hidden in the scratchpad; index into the scratchpad list.
    Scratchpad(usize),
}

impl Location {
    /// Monitor and workspace for tree locations.
    #[must_use]
    pub const fn workspace(&self) -> Option<(usize, usize)> {
        match *self {
            Self::Tiled { monitor, workspace, .. } | Self::Floating { monitor, workspace, .. } => {
                Some((monitor, workspace))
            }
            Self::Sticky(_) | Self::Scratchpad(_) => None,
        }
    }
}

/// Origin of a window that was migrated off a disconnected monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Origin {
    monitor_id: String,
}

/// Where a window was when the user minimized it (it returns there when restored).
#[derive(Debug, Clone, PartialEq, Eq)]
enum MinimizedFrom {
    /// A workspace.
    Workspace {
        /// Identity of the workspace (it may have been renamed or moved to another monitor).
        workspace_uid: u64,
        /// Monitor and index of the workspace at that time: the fallback if the workspace was
        /// closed in the meantime.
        monitor_id: String,
        workspace: usize,
        container: usize,
        floating: bool,
        /// The windows of its stack at that time, in order and with the window itself (empty for
        /// a window alone in its container): it returns into the stack of one of them.
        stack: Vec<WindowId>,
    },
    /// The sticky windows (visible on every workspace).
    Sticky,
    /// The scratchpad; `visible`: it was the visible scratchpad window.
    Scratchpad { visible: bool },
}

/// A window whose always-on-top state Tessera changed (`always_on_top` rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TopmostChange {
    /// The state the window had before Tessera changed it: given back when Tessera releases the
    /// window, when no rule asks for a state any more and when Tessera stops.
    original: bool,
    /// The state Tessera set last.
    applied: bool,
    /// When Tessera asked for it (see [`TOPMOST_GUARD_MS`]).
    requested: u64,
    /// When the current period of corrections began (see [`TOPMOST_BURST_MAX`]).
    burst_start: u64,
    /// Corrections in the current period; one more than [`TOPMOST_BURST_MAX`] once the limit was
    /// logged.
    burst: u8,
}

/// Progress of the `slow-start` delay of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlowStart {
    /// A recheck is scheduled; activation events must not shortcut it. If the recheck never
    /// arrives (lost by the platform), the window becomes eligible at `deadline_ms`.
    Waiting {
        /// When the delay is considered over even without the recheck.
        deadline_ms: u64,
    },
    /// The delay has passed; the window may be managed.
    Done,
}

/// Errors in the window manager settings.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    /// A window rule is invalid.
    #[error(transparent)]
    Rules(#[from] RuleError),
    /// A custom layout definition is invalid.
    #[error("custom layout '{name}': {message}")]
    CustomLayout {
        /// Name of the custom layout.
        name: String,
        /// Description of the problem.
        message: String,
    },
}

fn validate_settings(settings: &WmSettings) -> Result<RuleSet, SettingsError> {
    for (name, layout) in &settings.layouts {
        layout.validate().map_err(|e| SettingsError::CustomLayout { name: name.clone(), message: e.to_string() })?;
    }
    Ok(RuleSet::compile(&settings.rules)?)
}

/// Compiles the configured rules followed by the runtime rules above the community rules (the
/// base layer, compiled already and shared).
fn compile_rules(
    community: &Arc<RuleLayer>,
    configured: &[crate::rules::Rule],
    runtime: &[crate::rules::Rule],
) -> Result<RuleSet, SettingsError> {
    if runtime.is_empty() {
        return Ok(RuleSet::with_base(Arc::clone(community), configured)?);
    }
    let all: Vec<crate::rules::Rule> = configured.iter().chain(runtime).cloned().collect();
    Ok(RuleSet::with_base(Arc::clone(community), &all)?)
}

/// The tiled containers of a workspace: their windows in stack order and the window in front.
type ParkSnapshot = Vec<(Vec<WindowId>, WindowId)>;

/// Registry entry of a managed window.
#[derive(Debug, Clone)]
struct ManagedWindow {
    info: WindowInfo,
    rule: RuleOutcome,
    origin: Option<Origin>,
    minimized: Option<MinimizedFrom>,
    /// Out of the layout while the shell cloaks it (it is on another virtual desktop): where it
    /// returns when it is uncloaked.
    parked: Option<MinimizedFrom>,
}

/// Self-caused events that are still expected for a window.
#[derive(Debug, Clone, Copy, Default)]
struct Pending {
    hide: u8,
    show: u8,
    minimize: u8,
    restore: u8,
    expires_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    Hide,
    Show,
    Minimize,
    Restore,
}

/// A request to move keyboard focus during the next reconciliation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FocusRequest {
    /// Focus exactly this window instead of the focused monitor's focused window.
    window: Option<WindowId>,
    move_cursor: bool,
}

/// A disconnected monitor whose workspace layout is kept for when it comes back.
#[derive(Debug, Clone)]
struct Detached {
    blueprint: SessionMonitor,
    alias: Option<String>,
    config_index: Option<usize>,
}

/// The window manager state machine. See the module documentation.
#[derive(Debug)]
pub struct WindowManager {
    settings: WmSettings,
    rules: RuleSet,
    monitors: Vec<Monitor>,
    focused_monitor: usize,
    windows: BTreeMap<WindowId, ManagedWindow>,
    sticky: Vec<WindowId>,
    scratchpad: Vec<WindowId>,
    /// The shown window of the scratchpad; changed only through `set_scratchpad_visible`.
    scratchpad_visible: Option<WindowId>,
    /// The shown scratchpad window once it (or a window of its own, see `own_window_of`) had the
    /// focus since it was shown (`scratchpad.hide_on_focus_loss` hides it only then).
    scratchpad_focused: Option<WindowId>,
    /// Whether the monitor of `scratchpad.monitor` was missing when the scratchpad was shown last
    /// (its warning is logged once).
    scratchpad_monitor_missing: bool,
    detached: Vec<Detached>,
    /// Windows the user explicitly unmanaged; they are never managed automatically again.
    unmanaged: BTreeSet<WindowId>,
    /// Windows of slow starting applications (see [`SlowStart`]).
    slow_start: BTreeMap<WindowId, SlowStart>,
    /// Newly managed windows that were placed on an inactive workspace and have not been hidden
    /// yet; their activation events are stale.
    placed_hidden: BTreeSet<WindowId>,
    /// `general.float_override`, toggled at runtime.
    float_override: bool,
    /// Title bars of windows with `titlebar = false` rules are removed (`toggle-title-bars`).
    remove_titlebars: bool,
    /// The tiled containers of workspaces (by identity) at the moment their first window was
    /// parked, so that windows coming back from another virtual desktop get their stacks and
    /// order back.
    park_snapshots: BTreeMap<u64, ParkSnapshot>,
    /// Parked windows that held the native maximization marker of their workspace when they were
    /// parked (see `park`, `unpark`).
    parked_maximized: BTreeSet<WindowId>,
    /// When Tessera started managing each window (see `detach`: short-lived windows).
    managed_at: BTreeMap<WindowId, u64>,
    /// Order in which Tessera started managing each window (a counter: many windows are taken
    /// over within one millisecond at start-up; see `windows_in_front`).
    managed_order: BTreeMap<WindowId, u64>,
    /// The next value of `managed_order`.
    next_managed: u64,
    /// Windows reported maximized on screen while the guard of `restore_native` is on (see
    /// `update_info`, `apply_positions`).
    maximized_in_guard: BTreeSet<WindowId>,
    /// Windows that minimize-hiding keeps minimized and that their application hid on top (e.g.
    /// closed to the tray). They stay in place; when their workspace becomes visible they are
    /// released instead of being shown.
    app_hidden: BTreeSet<WindowId>,
    /// Windows released from `app_hidden` while still minimized by minimize-hiding, with their
    /// identity. When their application shows one again, Tessera undoes its minimize.
    released_minimized: BTreeMap<WindowId, crate::snapshot::SessionWindow>,
    /// Windows whose title bar Tessera changed, and whether it is currently removed (a window
    /// in this map is known to have a title bar even while the platform reports none).
    titlebar_state: BTreeMap<WindowId, bool>,
    /// Windows whose always-on-top state Tessera changed. An entry with something to give back
    /// stays while the window lives, like a removed title bar (`release`, `on_destroyed` and
    /// shutdown drop it).
    topmost_state: BTreeMap<WindowId, TopmostChange>,
    /// Rules added at runtime (`float-rule`, `workspace-rule`, …), evaluated after the
    /// configured rules. They survive configuration reloads but not restarts.
    runtime_rules: Vec<crate::rules::Rule>,
    /// The community rules: the base layer below the configured rules, compiled once (see
    /// [`Self::set_community_layer`]).
    community: Arc<RuleLayer>,
    /// Windows (executable in lower case, class) that a community `ignore` keeps ignored
    /// although a rule of yours wants them managed, logged already (see
    /// [`Self::note_kept_ignored`]; cleared when the rules change).
    kept_noted: BTreeSet<(String, String)>,
    /// Windows whose last visibility request from Tessera was a hide (independent of how long
    /// ago), with the hiding behaviour it used (it can change at runtime): a hide notification
    /// of a window hidden with `SW_HIDE` is never the application's doing.
    self_hidden: BTreeMap<WindowId, HidingBehaviour>,
    /// Windows Tessera asked to leave the native maximized state, with the expiry of the request:
    /// until then (or until a report says "not maximized"), reports that still say "maximized"
    /// are stale.
    unmaximizing: BTreeMap<WindowId, u64>,
    paused: bool,
    focus_follows_mouse: bool,
    mouse_follows_focus: bool,
    cross_monitor_move: crate::settings::CrossMonitorMove,
    new_window: NewWindowBehaviour,
    resize_delta: i32,
    elevated: bool,
    /// Set whenever state may have changed; `take_effects` skips reconciliation otherwise.
    dirty: bool,

    // Reconciliation state.
    known_visible: BTreeMap<WindowId, bool>,
    applied: BTreeMap<WindowId, Rect>,
    alpha_state: BTreeMap<WindowId, u8>,
    border_state: BTreeMap<WindowId, BorderKind>,
    force_decorations: bool,
    pending: BTreeMap<WindowId, Pending>,
    foreground: Option<WindowInfo>,
    focus_history: Vec<WindowId>,
    focus_request: Option<FocusRequest>,
    dragging: Option<WindowId>,
    state_reason: Option<&'static str>,
    /// Stackbars as last emitted.
    stackbars: Vec<Stackbar>,
    effects: Vec<Effect>,
    now_ms: u64,
}

impl WindowManager {
    /// Creates a window manager. Fails if rules or custom layouts in `settings` are invalid.
    pub fn new(settings: WmSettings) -> Result<Self, SettingsError> {
        let rules = validate_settings(&settings)?;
        Ok(Self {
            focus_follows_mouse: settings.general.focus_follows_mouse,
            mouse_follows_focus: settings.general.mouse_follows_focus,
            cross_monitor_move: settings.general.cross_monitor_move,
            new_window: settings.general.new_window,
            resize_delta: settings.general.resize_delta.clamp(1, MAX_RESIZE_DELTA),
            float_override: settings.general.float_override,
            remove_titlebars: true,
            titlebar_state: BTreeMap::new(),
            topmost_state: BTreeMap::new(),
            park_snapshots: BTreeMap::new(),
            parked_maximized: BTreeSet::new(),
            managed_at: BTreeMap::new(),
            managed_order: BTreeMap::new(),
            next_managed: 1,
            maximized_in_guard: BTreeSet::new(),
            app_hidden: BTreeSet::new(),
            released_minimized: BTreeMap::new(),
            settings,
            rules,
            monitors: Vec::new(),
            focused_monitor: 0,
            windows: BTreeMap::new(),
            sticky: Vec::new(),
            scratchpad: Vec::new(),
            scratchpad_visible: None,
            scratchpad_focused: None,
            scratchpad_monitor_missing: false,
            detached: Vec::new(),
            unmanaged: BTreeSet::new(),
            slow_start: BTreeMap::new(),
            placed_hidden: BTreeSet::new(),
            unmaximizing: BTreeMap::new(),
            self_hidden: BTreeMap::new(),
            runtime_rules: Vec::new(),
            community: Arc::default(),
            kept_noted: BTreeSet::new(),
            paused: false,
            elevated: false,
            dirty: true,
            known_visible: BTreeMap::new(),
            applied: BTreeMap::new(),
            alpha_state: BTreeMap::new(),
            border_state: BTreeMap::new(),
            force_decorations: false,
            pending: BTreeMap::new(),
            foreground: None,
            focus_history: Vec::new(),
            focus_request: None,
            dragging: None,
            state_reason: None,
            stackbars: Vec::new(),
            effects: Vec::new(),
            now_ms: 0,
        })
    }

    /// Tells the window manager whether it runs elevated (and may manage elevated windows).
    pub const fn set_elevated(&mut self, elevated: bool) {
        self.elevated = elevated;
    }

    /// The current settings.
    #[must_use]
    pub const fn settings(&self) -> &WmSettings {
        &self.settings
    }

    /// All monitors with their workspaces, in index order.
    #[must_use]
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    /// Index of the focused monitor.
    #[must_use]
    pub const fn focused_monitor_index(&self) -> usize {
        self.focused_monitor
    }

    /// Returns `true` if window management is paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Whether a window is managed (in a workspace, sticky, in the scratchpad or minimized).
    #[must_use]
    pub fn is_managed(&self, w: WindowId) -> bool {
        self.windows.contains_key(&w)
    }

    /// All managed windows.
    pub fn managed_windows(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.windows.keys().copied()
    }

    /// Windows that Tessera currently keeps hidden (not the ones the user minimized: they stay
    /// minimized when Tessera stops).
    pub fn hidden_windows(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.known_visible.iter().filter(|(w, v)| !**v && !self.user_minimized(**w)).map(|(w, _)| *w)
    }

    fn user_minimized(&self, w: WindowId) -> bool {
        self.windows.get(&w).is_some_and(|m| m.minimized.is_some())
    }

    /// Metadata of a managed window.
    #[must_use]
    pub fn window_info(&self, w: WindowId) -> Option<&WindowInfo> {
        self.windows.get(&w).map(|m| &m.info)
    }

    /// The foreground window as the window manager knows it, managed or not (the window
    /// `manage` acts on).
    #[must_use]
    pub fn foreground_window(&self) -> Option<WindowId> {
        self.foreground.as_ref().map(|f| f.id)
    }

    /// What the window manager knows about the foreground window, managed or not (the last
    /// focus or state report of it).
    #[must_use]
    pub fn foreground_info(&self) -> Option<&WindowInfo> {
        self.foreground.as_ref()
    }

    /// The managed window that currently has focus according to the window manager.
    #[must_use]
    pub fn focused_window(&self) -> Option<WindowId> {
        if let Some(fg) = &self.foreground
            && self.is_desired_visible(fg.id)
            && (self.sticky.contains(&fg.id) || self.scratchpad_visible == Some(fg.id))
        {
            return Some(fg.id);
        }
        self.monitors
            .get(self.focused_monitor)
            .and_then(Monitor::workspace)
            .and_then(crate::model::Workspace::focused_window)
    }

    /// The stackbars as last emitted by [`Self::take_effects`].
    #[must_use]
    pub fn stackbars(&self) -> &[Stackbar] {
        &self.stackbars
    }

    /// Whether focus follows mouse is enabled (it can be toggled at runtime).
    #[must_use]
    pub const fn focus_follows_mouse(&self) -> bool {
        self.focus_follows_mouse
    }

    /// Focuses a managed window wherever it is: switches its monitor to its workspace, focuses
    /// its container and brings it to the front of its stack (used for stackbar clicks).
    pub fn activate_window(&mut self, w: WindowId, now_ms: u64) -> Result<(), CommandError> {
        self.now_ms = now_ms;
        self.expire_pending();
        if self.paused {
            return Err(CommandError::Invalid("window management is paused".into()));
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) || !self.focus_location_of(w) {
            return Err(CommandError::Invalid(format!("window {w} is not on a workspace")));
        }
        self.dirty = true;
        self.request_focus(Some(w), false);
        Ok(())
    }

    /// Replaces the settings (configuration hot reload) at `now_ms`, like the other entry points:
    /// the expectations of the effects the reload causes (shows and hides) expire relative to
    /// it, not to the last event. On error the old settings stay active.
    pub fn update_settings(&mut self, settings: WmSettings, now_ms: u64) -> Result<(), SettingsError> {
        validate_settings(&settings)?;
        self.now_ms = now_ms;
        self.expire_pending();
        let rules = compile_rules(&self.community, &settings.rules, &self.runtime_rules)?;
        let decorations_changed =
            settings.border != self.settings.border || settings.transparency != self.settings.transparency;
        self.rules = rules;
        self.kept_noted.clear();
        self.focus_follows_mouse = settings.general.focus_follows_mouse;
        self.mouse_follows_focus = settings.general.mouse_follows_focus;
        self.cross_monitor_move = settings.general.cross_monitor_move;
        self.new_window = settings.general.new_window;
        self.resize_delta = settings.general.resize_delta.clamp(1, MAX_RESIZE_DELTA);
        self.float_override = settings.general.float_override;
        self.settings = settings;
        for id in self.windows.keys().copied().collect::<Vec<_>>() {
            if let Some(m) = self.windows.get_mut(&id) {
                m.rule = self.rules.evaluate(&m.info);
            }
        }
        self.reapply_monitor_config();
        self.applied.clear();
        self.force_decorations |= decorations_changed;
        self.dirty = true;
        self.changed("settings");
        Ok(())
    }

    /// Replaces the community rules, the layer below the configured rules (see
    /// [`RuleSet::with_base`] for the precedence). The layer is compiled already (on the thread
    /// that downloads it); only the configured and runtime rules are compiled again. The managed
    /// windows are evaluated again: a window the new rules ignore is released, a tiled window
    /// they float floats. On error the old rules stay active.
    pub fn set_community_layer(&mut self, layer: Arc<RuleLayer>) -> Result<(), SettingsError> {
        if Arc::ptr_eq(&layer, &self.community) || (layer.is_empty() && self.community.is_empty()) {
            return Ok(());
        }
        self.rules = compile_rules(&layer, &self.settings.rules, &self.runtime_rules)?;
        self.community = layer;
        self.kept_noted.clear();
        let mut released = false;
        for w in self.windows.keys().copied().collect::<Vec<_>>() {
            let Some(m) = self.windows.get_mut(&w) else { continue };
            let before = std::mem::replace(&mut m.rule, self.rules.evaluate(&m.info)).action;
            let after = m.rule.action;
            let window = m.info.describe();
            if after == Some(RuleAction::Ignore) && before != Some(RuleAction::Ignore) {
                tracing::debug!(%window, "the community rules ignore the window now: released");
                self.release(w);
                released = true;
            } else if after == Some(RuleAction::Float)
                && before != Some(RuleAction::Float)
                && let Some(Location::Tiled { monitor, workspace, .. }) = self.locate(w)
            {
                tracing::debug!(%window, "the community rules float the window now");
                self.float_tiled(w, monitor, workspace);
            }
        }
        if released {
            self.request_focus(None, false);
            self.changed("window-unmanaged");
        }
        self.dirty = true;
        self.changed("settings");
        Ok(())
    }

    /// Replaces the community rules with `rules`, compiled here (see
    /// [`Self::set_community_layer`]; the daemon compiles them on another thread).
    pub fn set_community_rules(&mut self, rules: &[crate::rules::Rule]) -> Result<(), SettingsError> {
        self.set_community_layer(Arc::new(RuleLayer::compile(rules)?))
    }

    /// The community rules in use (see [`Self::set_community_layer`]).
    #[must_use]
    pub fn community_rules(&self) -> &Arc<RuleLayer> {
        &self.community
    }

    /// Feeds an event. `now_ms` is a monotonic timestamp in milliseconds.
    pub fn handle_event(&mut self, event: Event, now_ms: u64) {
        self.now_ms = now_ms;
        self.expire_pending();
        if self.on_event(event) {
            self.dirty = true;
        }
    }

    /// Executes a command. Effects are collected and returned by [`Self::take_effects`].
    pub fn execute(&mut self, command: &Command, now_ms: u64) -> Result<(), CommandError> {
        self.now_ms = now_ms;
        self.expire_pending();
        self.dirty = true;
        self.run_command(command)
    }

    /// Reconciles the desired state with what was last applied and returns the effects to apply
    /// in order. Cheap when nothing changed since the last call.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        if self.dirty || self.focus_request.is_some() || self.force_decorations || self.state_reason.is_some() {
            self.reconcile();
            self.dirty = false;
        }
        std::mem::take(&mut self.effects)
    }

    /// Effects that restore every window to a normal state (used when Tessera stops).
    pub fn shutdown_effects(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        for (w, visible) in &self.known_visible {
            if !*visible && !self.user_minimized(*w) {
                out.push(Effect::Show(*w));
            }
        }
        for w in self.alpha_state.keys() {
            out.push(Effect::SetAlpha { window: *w, alpha: None });
        }
        for w in self.border_state.keys() {
            out.push(Effect::SetBorder { window: *w, kind: None });
        }
        for (w, removed) in &self.titlebar_state {
            if *removed {
                out.push(Effect::SetTitlebar { window: *w, visible: true });
            }
        }
        for (w, change) in &self.topmost_state {
            if change.applied != change.original {
                out.push(Effect::SetTopmost { window: *w, topmost: change.original });
            }
        }
        if !self.stackbars.is_empty() {
            self.stackbars.clear();
            out.push(Effect::Stackbars(Vec::new()));
        }
        self.known_visible.values_mut().for_each(|v| *v = true);
        self.self_hidden.clear();
        self.alpha_state.clear();
        self.border_state.clear();
        self.titlebar_state.clear();
        self.topmost_state.clear();
        out
    }

    // ----------------------------------------------------------------------------------------
    // Lookup helpers
    // ----------------------------------------------------------------------------------------

    /// Finds the location of a window by scanning the tree.
    #[must_use]
    pub fn locate(&self, w: WindowId) -> Option<Location> {
        for (mi, m) in self.monitors.iter().enumerate() {
            for (wi, ws) in m.workspaces.iter().enumerate() {
                for (ci, c) in ws.containers().iter().enumerate() {
                    if let Some(index) = c.position(w) {
                        return Some(Location::Tiled { monitor: mi, workspace: wi, container: ci, index });
                    }
                }
                if let Some(index) = ws.floating.iter().position(|f| f.id == w) {
                    return Some(Location::Floating { monitor: mi, workspace: wi, index });
                }
            }
        }
        if let Some(i) = self.sticky.iter().position(|x| *x == w) {
            return Some(Location::Sticky(i));
        }
        self.scratchpad.iter().position(|x| *x == w).map(Location::Scratchpad)
    }

    /// Index of the monitor containing a point.
    #[must_use]
    pub fn monitor_at(&self, p: Point) -> Option<usize> {
        self.monitors.iter().position(|m| m.info.rect.contains(p))
    }

    /// Index of the monitor that contains most of a rectangle.
    #[must_use]
    pub fn monitor_for_rect(&self, r: &Rect) -> Option<usize> {
        self.monitor_at(r.center()).or_else(|| {
            self.monitors
                .iter()
                .enumerate()
                .map(|(i, m)| (i, m.info.rect.intersection_area(r)))
                .filter(|(_, a)| *a > 0)
                .max_by_key(|(_, a)| *a)
                .map(|(i, _)| i)
        })
    }

    fn is_workspace_visible(&self, mi: usize, wi: usize) -> bool {
        self.monitors.get(mi).is_some_and(|m| m.focused_workspace == wi)
    }

    /// Whether the window should currently be visible.
    fn is_desired_visible(&self, w: WindowId) -> bool {
        match self.locate(w) {
            Some(Location::Tiled { monitor, workspace, container, .. }) => {
                let Some(ws) = self.monitors.get(monitor).and_then(|m| m.workspaces.get(workspace)) else {
                    return false;
                };
                self.is_workspace_visible(monitor, workspace)
                    && ws.containers().get(container).is_some_and(|c| c.focused_window() == w)
                    && self.container_in_view(ws, container)
            }
            Some(Location::Floating { monitor, workspace, .. }) => self.is_workspace_visible(monitor, workspace),
            Some(Location::Sticky(_)) => true,
            Some(Location::Scratchpad(_)) => self.scratchpad_visible == Some(w),
            None => false,
        }
    }

    /// Whether a container of a visible workspace is shown (monocle and the scrolling viewport
    /// hide containers).
    fn container_in_view(&self, ws: &crate::model::Workspace, ci: usize) -> bool {
        if !ws.tiling {
            return true;
        }
        if ws.monocle {
            return ws.focused_index() == ci;
        }
        if *ws.effective_layout() == crate::layout::Layout::Scrolling {
            let n = ws.containers().len();
            let columns = self.settings.layout.scrolling_columns.max(1).min(n.max(1));
            let offset = ws.params.scroll_offset.min(n.saturating_sub(columns));
            return ci >= offset && ci < offset + columns;
        }
        true
    }

    fn scale_for(&self, mi: usize) -> f32 {
        if self.settings.layout.scale_with_dpi { self.monitors.get(mi).map_or(1.0, Monitor::scale) } else { 1.0 }
    }

    /// Work area of a monitor after global and per-monitor offsets.
    fn monitor_area(&self, mi: usize) -> Rect {
        let Some(m) = self.monitors.get(mi) else { return Rect::default() };
        let scale = self.scale_for(mi);
        let offset = self.settings.general.global_work_area_offset.add(m.work_area_offset).scale(scale);
        m.info.work_area.inset(offset)
    }

    /// Workspace area and container padding (in physical pixels) of a workspace.
    fn workspace_geometry(&self, mi: usize, wi: usize) -> (Rect, i32) {
        let Some(ws) = self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)) else { return (Rect::default(), 0) };
        let scale = self.scale_for(mi);
        let single = self.settings.layout.smart_gaps && (ws.containers().len() <= 1 || ws.monocle);
        let wp = if single { 0 } else { ws.workspace_padding.unwrap_or(self.settings.layout.workspace_padding) };
        let cp = if single { 0 } else { ws.container_padding.unwrap_or(self.settings.layout.container_padding) };
        (self.monitor_area(mi).pad(scale_i32(wp.max(0), scale)), scale_i32(cp.max(0), scale))
    }

    /// Container rectangles of a workspace (padded), ignoring monocle.
    fn arrange_workspace(&self, mi: usize, wi: usize) -> Vec<Option<Rect>> {
        let Some(ws) = self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)) else { return Vec::new() };
        let (area, cp) = self.workspace_geometry(mi, wi);
        let layout = ws.effective_layout();
        let custom = match layout {
            crate::layout::Layout::Custom(name) => self.settings.layouts.get(name),
            _ => None,
        };
        let ctx = LayoutContext {
            layout,
            custom,
            area,
            count: ws.containers().len(),
            params: &ws.params,
            flip: ws.flip,
            scrolling_columns: self.settings.layout.scrolling_columns,
        };
        arrange(&ctx).into_iter().map(|r| r.map(|r| r.pad(cp))).collect()
    }

    /// Rectangle of the window at a tree location, as last applied or reported.
    fn window_rect(&self, w: WindowId) -> Option<Rect> {
        self.applied.get(&w).copied().or_else(|| self.windows.get(&w).map(|m| m.info.rect))
    }

    // ----------------------------------------------------------------------------------------
    // Mutation helpers
    // ----------------------------------------------------------------------------------------

    fn changed(&mut self, reason: &'static str) {
        if self.state_reason.is_none() {
            self.state_reason = Some(reason);
        }
    }

    fn request_focus(&mut self, window: Option<WindowId>, move_cursor: bool) {
        self.focus_request = Some(FocusRequest { window, move_cursor });
    }

    fn expect(&mut self, w: WindowId, kind: PendingKind) {
        let expires_ms = self.now_ms + PENDING_TTL_MS;
        let p = self.pending.entry(w).or_default();
        let slot = match kind {
            PendingKind::Hide => &mut p.hide,
            PendingKind::Show => &mut p.show,
            PendingKind::Minimize => &mut p.minimize,
            PendingKind::Restore => &mut p.restore,
        };
        *slot = slot.saturating_add(1);
        p.expires_ms = expires_ms;
    }

    /// Consumes an expected self-caused event. Returns `true` if the event was caused by us.
    fn consume(&mut self, w: WindowId, kind: PendingKind) -> bool {
        let Some(p) = self.pending.get_mut(&w) else { return false };
        let slot = match kind {
            PendingKind::Hide => &mut p.hide,
            PendingKind::Show => &mut p.show,
            PendingKind::Minimize => &mut p.minimize,
            PendingKind::Restore => &mut p.restore,
        };
        if *slot == 0 {
            return false;
        }
        *slot -= 1;
        if p.hide == 0 && p.show == 0 && p.minimize == 0 && p.restore == 0 {
            self.pending.remove(&w);
        }
        true
    }

    /// Whether a hide (or a minimize) Tessera requested for the window has not been echoed yet.
    /// Until it is, the window may still look visible: notifications saying so predate the
    /// request.
    fn hide_outstanding(&self, w: WindowId) -> bool {
        self.pending.get(&w).is_some_and(|p| p.hide > 0 || p.minimize > 0)
    }

    fn expire_pending(&mut self) {
        let now = self.now_ms;
        self.pending.retain(|_, p| p.expires_ms >= now);
        // The platform ends the maximization of a hidden window only when it becomes visible (a
        // restore would show it): when Tessera shows it, or when the window manager no longer
        // keeps it hidden because the user or its application brought it back (see
        // `Effect::Unmaximize`). Until then, and for a moment after, its reports still say
        // "maximized" and are stale.
        let known_visible = &self.known_visible;
        self.unmaximizing.retain(|w, expires| {
            if known_visible.get(w) == Some(&false) {
                *expires = (*expires).max(now + UNMAXIMIZE_GUARD_MS);
            }
            *expires >= now
        });
    }

    fn note_focus(&mut self, w: WindowId) {
        self.focus_history.retain(|x| *x != w);
        self.focus_history.insert(0, w);
        self.focus_history.truncate(FOCUS_HISTORY);
    }

    /// Removes a window from wherever it lives (tree, sticky list, scratchpad). The registry
    /// entry is kept. A native maximization marker is dropped without touching the window (see
    /// [`Self::detach_for_move`]).
    fn detach(&mut self, w: WindowId) -> Option<Location> {
        let loc = self.locate(w)?;
        // A window that goes away right after Tessera started managing it (a helper window of an
        // application, shown for a moment) gives the focus of its stack and of its workspace back
        // to the window that had it: appearing and going away must not reorder what is shown.
        let short_lived = self.managed_at.get(&w).is_some_and(|at| self.now_ms.saturating_sub(*at) < SHORT_LIVED_MS);
        let history = if short_lived { self.focus_history.clone() } else { Vec::new() };
        match loc {
            Location::Tiled { monitor, workspace, .. } => {
                if let Some(ws) = self.monitors.get_mut(monitor).and_then(|m| m.workspaces.get_mut(workspace)) {
                    let before = ws.container_index_of(w).map(|ci| {
                        let front = ws.containers().get(ci).is_some_and(|c| c.focused_window() == w);
                        (ci, front, ws.focused_index() == ci && ws.focused_floating.is_none())
                    });
                    // The window shown in front of the stack before (the latest one of the stack in
                    // the history), and the window that had the focus of the workspace before, a
                    // tiled or a floating one.
                    let in_stack = before.and_then(|(ci, ..)| {
                        history.iter().copied().find(|x| *x != w && ws.container_index_of(*x) == Some(ci))
                    });
                    let previous = history.iter().copied().find(|x| {
                        *x != w && (ws.container_index_of(*x).is_some() || ws.floating.iter().any(|f| f.id == *x))
                    });
                    ws.remove_window(w);
                    if let Some((_, front, focused)) = before {
                        if front
                            && let Some(p) = in_stack
                            && let Some(pi) = ws.container_index_of(p)
                            && let Some(c) = ws.container_mut(pi)
                        {
                            c.focus_window(p);
                        }
                        if focused && let Some(p) = previous {
                            if let Some(pi) = ws.container_index_of(p) {
                                ws.set_focused(pi);
                            } else if ws.floating.iter().any(|f| f.id == p) {
                                ws.focused_floating = Some(p);
                            }
                        }
                    }
                }
            }
            Location::Floating { monitor, workspace, .. } => {
                if let Some(ws) = self.monitors.get_mut(monitor).and_then(|m| m.workspaces.get_mut(workspace)) {
                    ws.remove_window(w);
                }
            }
            Location::Sticky(i) => {
                self.sticky.remove(i);
            }
            Location::Scratchpad(i) => {
                self.scratchpad.remove(i);
                if self.scratchpad_visible == Some(w) {
                    self.set_scratchpad_visible(None);
                }
            }
        }
        Some(loc)
    }

    /// Like [`Self::detach`], for windows Tessera moves somewhere else: a natively maximized
    /// window is restored first, because it would otherwise stay maximized at its new place.
    fn detach_for_move(&mut self, w: WindowId) -> Option<Location> {
        let maximized = self
            .locate(w)
            .and_then(|l| l.workspace())
            .and_then(|(mi, wi)| self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)))
            .is_some_and(|ws| ws.maximized == Some(w));
        let loc = self.detach(w);
        if maximized {
            self.restore_native(w);
        }
        loc
    }

    /// Asks the platform to end the native maximization of a window. Until the platform reports
    /// the restored state (or the expectation expires), reports that still say "maximized" are
    /// treated as stale.
    fn restore_native(&mut self, w: WindowId) {
        self.effects.push(Effect::Unmaximize(w));
        self.unmaximizing.insert(w, self.now_ms + UNMAXIMIZE_GUARD_MS);
        self.maximized_in_guard.remove(&w);
        self.applied.remove(&w);
    }

    /// A window outside the tiling layout (floating, sticky, a workspace without tiling) that
    /// Tessera moves somewhere else leaves its native maximization first: a maximized window
    /// that is moved stays maximized at its new size, and once it is tiled again, nothing would
    /// bring it back to the size of its monitor.
    fn unmaximize_before_move(&mut self, w: WindowId) {
        let now = self.now_ms;
        let maximized = self.windows.get(&w).is_some_and(|m| m.info.flags.maximized && !m.info.flags.minimized);
        if maximized && !self.unmaximizing.get(&w).is_some_and(|until| *until >= now) {
            self.restore_native(w);
        }
    }

    /// Keeps the maximize markers of the workspaces in line with the windows' native state, so
    /// that Tessera never positions a window that is still maximized (or fullscreen):
    /// * a marked window that lies on another monitor than its workspace (the workspace moved,
    ///   hot-plug, dragged away while paused) loses the marker and its maximization ends;
    /// * the front window of a container whose last known state is maximized or fullscreen
    ///   gets the marker when it is on the monitor of its workspace and the workspace has none.
    ///   This covers every way a window gets back into the tree (restored from the taskbar,
    ///   back from another virtual desktop, adopted after a restart), also while it is hidden;
    /// * a natively maximized window that cannot get the marker (another window has it, or it is
    ///   on another monitor) is asked to leave the maximized state, after which it is tiled. That
    ///   includes hidden windows (the platform ends the maximization when they become visible,
    ///   shown by Tessera or brought back by the user or their application; until then their
    ///   reports count as stale, see `expire_pending`). A fullscreen window cannot be asked; it
    ///   is tiled.
    ///
    /// Windows outside the tiling layout leave the maximized state before Tessera moves them
    /// (`unmaximize_before_move`).
    fn sync_maximized(&mut self) {
        let now = self.now_ms;
        let mut release: Vec<(usize, usize, WindowId, bool)> = Vec::new();
        let mut mark: Vec<(usize, usize, WindowId)> = Vec::new();
        let mut unmaximize: Vec<WindowId> = Vec::new();
        for (mi, m) in self.monitors.iter().enumerate() {
            for (wi, ws) in m.workspaces.iter().enumerate() {
                let on_own = |info: &WindowInfo| info.rect.is_empty() || self.monitor_for_rect(&info.rect) == Some(mi);
                let mut marked = ws.maximized;
                if let Some(w) = marked
                    && let Some(info) = self.windows.get(&w).map(|mw| &mw.info)
                    && !on_own(info)
                {
                    // A marker holder that is not fullscreen is natively maximized, also while the
                    // report of a maximization Tessera asked for has not arrived yet.
                    release.push((mi, wi, w, !info.flags.fullscreen));
                    marked = None;
                }
                if !ws.tiling {
                    continue;
                }
                for c in ws.containers() {
                    let w = c.focused_window();
                    if marked == Some(w) {
                        continue;
                    }
                    let Some(info) = self.windows.get(&w).map(|mw| &mw.info) else { continue };
                    let pending = self.unmaximizing.get(&w).is_some_and(|until| *until >= now);
                    let maximized = info.flags.maximized && !pending;
                    if !(maximized || info.flags.fullscreen) {
                        continue;
                    }
                    if marked.is_none() && on_own(info) {
                        marked = Some(w);
                        mark.push((mi, wi, w));
                    } else if maximized {
                        // Also a hidden window (the platform does it when it shows the window):
                        // it is positioned into its tile when it comes into view, and its show
                        // notification must not find it maximized.
                        unmaximize.push(w);
                    }
                }
            }
        }
        for (mi, wi, w, natively_maximized) in release {
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                ws.maximized = None;
            }
            if natively_maximized {
                self.restore_native(w);
            } else {
                // Fullscreen: positioned like any tiled window.
                self.applied.remove(&w);
            }
        }
        for (mi, wi, w) in mark {
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                ws.maximized = Some(w);
            }
        }
        for w in unmaximize {
            self.restore_native(w);
        }
    }

    /// Windows that minimize-hiding kept minimized and whose application hid them meanwhile are
    /// released when their workspace becomes visible: showing them would undo the application's
    /// hide.
    fn release_app_hidden(&mut self) {
        // Releasing a stacked window can bring the next window of its stack into view.
        loop {
            let due: Vec<WindowId> = self.app_hidden.iter().copied().filter(|w| self.is_desired_visible(*w)).collect();
            if due.is_empty() {
                return;
            }
            for w in due {
                tracing::debug!(window = %w, "window hidden by its application while out of view; no longer managed");
                if let Some(m) = self.windows.get(&w) {
                    self.released_minimized.insert(w, crate::snapshot::SessionWindow::of(&m.info));
                }
                self.forget(w);
                self.changed("window-unmanaged");
            }
        }
    }

    /// Windows that minimize-hiding kept minimized, that were released because their application
    /// hid them meanwhile, and that are restored (and managed again) if their application shows
    /// them again (see `release_app_hidden`).
    pub fn released_minimized(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.released_minimized.keys().copied()
    }

    /// The platform reports that an [`Effect::Show`] or [`Effect::Hide`] of a window Tessera hides
    /// by minimizing is not echoed: it skipped the show (its application hid the window since
    /// Tessera minimized it), or the window was minimized already when it was hidden. The
    /// restore or minimize expected for it is dropped, so a later notification (its application
    /// restoring it) is not taken for that echo.
    pub fn not_echoed(&mut self, effect: &Effect) {
        let (w, kind) = match *effect {
            Effect::Show(w) => (w, PendingKind::Restore),
            Effect::Hide(w) => (w, PendingKind::Minimize),
            _ => return,
        };
        self.consume(w, kind);
    }

    /// A window that Tessera hid by minimizing, and that its application hid on top (it is
    /// invisible and minimized; a previous instance hid it, or the platform skipped a show of it
    /// because it is invisible): if its application shows it again, it is restored and managed,
    /// like a window this instance released for the same reason (see `release_app_hidden`): the
    /// minimize was Tessera's.
    pub fn adopt_released_minimized(&mut self, identity: crate::snapshot::SessionWindow) {
        self.released_minimized.insert(identity.id, identity);
    }

    /// Drops the park snapshots no parked window refers to any more.
    pub(super) fn prune_park_snapshots(&mut self) {
        if self.park_snapshots.is_empty() {
            return;
        }
        let referenced: BTreeSet<u64> = self
            .windows
            .values()
            .filter_map(|m| match &m.parked {
                Some(MinimizedFrom::Workspace { workspace_uid, .. }) => Some(*workspace_uid),
                _ => None,
            })
            .collect();
        self.park_snapshots.retain(|uid, _| referenced.contains(uid));
    }

    /// Forgets a window that no longer exists or is no longer managed.
    fn forget(&mut self, w: WindowId) {
        self.detach(w);
        self.app_hidden.remove(&w);
        self.parked_maximized.remove(&w);
        self.maximized_in_guard.remove(&w);
        self.managed_at.remove(&w);
        self.managed_order.remove(&w);
        let parked = self.windows.remove(&w).is_some_and(|m| m.parked.is_some());
        if parked {
            self.prune_park_snapshots();
        }
        // No longer a stack mate: a new window that gets the handle must not draw a restored
        // window into its container.
        for m in self.windows.values_mut() {
            if let Some(MinimizedFrom::Workspace { stack, .. }) = m.minimized.as_mut().or(m.parked.as_mut()) {
                stack.retain(|x| *x != w);
            }
        }
        self.known_visible.remove(&w);
        self.applied.remove(&w);
        self.alpha_state.remove(&w);
        self.border_state.remove(&w);
        // A removed title bar stays recorded while the window lives (it may be managed again,
        // e.g. after its application hid and showed it: the platform then reports no caption).
        // `release` and `on_destroyed` drop the entry; shutdown restores what is left.
        if self.titlebar_state.get(&w) != Some(&true) {
            self.titlebar_state.remove(&w);
        }
        // Likewise a changed always-on-top state that is to be given back.
        if self.topmost_state.get(&w).is_some_and(|c| c.applied == c.original) {
            self.topmost_state.remove(&w);
        }
        self.pending.remove(&w);
        self.slow_start.remove(&w);
        self.placed_hidden.remove(&w);
        self.unmaximizing.remove(&w);
        self.self_hidden.remove(&w);
        self.focus_history.retain(|x| *x != w);
        for d in &mut self.detached {
            for ws in &mut d.blueprint.workspaces {
                for c in &mut ws.containers {
                    c.windows.retain(|x| *x != w);
                }
                ws.containers.retain(|c| !c.windows.is_empty());
                ws.floating.retain(|x| *x != w);
            }
        }
        if self.foreground.as_ref().is_some_and(|f| f.id == w) {
            self.foreground = None;
        }
        if self.dragging == Some(w) {
            self.dragging = None;
        }
    }

    /// Stops managing a live window: it is made visible and decorations are removed.
    fn release(&mut self, w: WindowId) {
        if self.known_visible.get(&w) == Some(&false) {
            // The window is no longer ours; its show event is handled as an unmanaged window.
            self.effects.push(Effect::Show(w));
        }
        if self.alpha_state.contains_key(&w) {
            self.effects.push(Effect::SetAlpha { window: w, alpha: None });
        }
        if self.border_state.contains_key(&w) {
            self.effects.push(Effect::SetBorder { window: w, kind: None });
        }
        if self.titlebar_state.get(&w) == Some(&true) {
            self.effects.push(Effect::SetTitlebar { window: w, visible: true });
        }
        if let Some(change) = self.topmost_state.remove(&w) {
            self.give_back_topmost(w, change);
        }
        self.forget(w);
        self.titlebar_state.remove(&w);
    }

    /// `hidden_by`: how Tessera hid the window (the hiding behaviour may have changed since).
    fn expect_show(&mut self, w: WindowId, hidden_by: Option<HidingBehaviour>) {
        // The platform shows a window the way it was hidden. A window hidden with SW_HIDE is
        // shown with SW_SHOWNA: a hidden window reports a show (a minimized one stays
        // minimized), a visible one reports nothing. A window hidden by minimizing is restored,
        // which is reported as a restore. Expecting an event that never comes would leave an
        // expectation behind that swallows a later genuine notification.
        match hidden_by.unwrap_or(self.settings.general.window_hiding) {
            HidingBehaviour::Hide => {
                let visible = self.windows.get(&w).is_some_and(|m| m.info.flags.visible);
                if !visible {
                    self.expect(w, PendingKind::Show);
                }
            }
            HidingBehaviour::Minimize => self.expect(w, PendingKind::Restore),
        }
    }

    fn expect_hide(&mut self, w: WindowId) {
        match self.settings.general.window_hiding {
            HidingBehaviour::Hide => self.expect(w, PendingKind::Hide),
            HidingBehaviour::Minimize => self.expect(w, PendingKind::Minimize),
        }
    }

    /// Focuses the location of a window (monitor, workspace, container, stack position).
    fn focus_location_of(&mut self, w: WindowId) -> bool {
        let Some(loc) = self.locate(w) else { return false };
        match loc {
            Location::Tiled { monitor, workspace, container, .. } => {
                self.switch_workspace_raw(monitor, workspace);
                self.focused_monitor = monitor;
                if let Some(ws) = self.monitors.get_mut(monitor).and_then(|m| m.workspaces.get_mut(workspace)) {
                    ws.set_focused(container);
                    if let Some(c) = ws.container_mut(container) {
                        c.focus_window(w);
                    }
                }
            }
            Location::Floating { monitor, workspace, .. } => {
                self.switch_workspace_raw(monitor, workspace);
                self.focused_monitor = monitor;
                if let Some(ws) = self.monitors.get_mut(monitor).and_then(|m| m.workspaces.get_mut(workspace)) {
                    ws.focused_floating = Some(w);
                }
            }
            Location::Sticky(_) | Location::Scratchpad(_) => {}
        }
        self.note_focus(w);
        self.changed("focus");
        true
    }

    /// Switches the focused workspace of a monitor without requesting focus.
    fn switch_workspace_raw(&mut self, mi: usize, wi: usize) {
        let Some(m) = self.monitors.get_mut(mi) else { return };
        if wi >= m.workspaces.len() || m.focused_workspace == wi {
            return;
        }
        m.last_focused_workspace = Some(m.focused_workspace);
        m.focused_workspace = wi;
        self.changed("workspace");
    }

    /// Logs that a community `ignore` keeps a window ignored although a rule of yours that wants
    /// it managed matches it, because the rule does not look at everything the community rule
    /// looks at (see [`crate::rules::RuleSet::decide`]). Logged once per executable and class
    /// until the rules change: the windows of such an application come and go.
    fn note_kept_ignored(&mut self, info: &WindowInfo, outcome: &crate::rules::RuleOutcome) {
        /// Windows remembered at most (then the list starts over).
        const MAX_NOTED: usize = 256;
        if self.community.is_empty() {
            return;
        }
        let d = self.rules.decide(&outcome.matched);
        if d.kept.is_empty() {
            return;
        }
        if self.kept_noted.len() >= MAX_NOTED {
            self.kept_noted.clear();
        }
        if !self.kept_noted.insert((info.exe.to_lowercase(), info.class.clone())) {
            return;
        }
        for &(k, u) in &d.kept {
            let community = self.rules.get(k).and_then(|r| r.name.clone()).unwrap_or_default();
            let rule = self
                .rules
                .get(u)
                .and_then(|r| r.name.clone())
                .unwrap_or_else(|| self.rules.origin(u).map(|(_, o)| o.path("rules")).unwrap_or_default());
            let missing: Vec<&str> = self.rules.missing_coverage(u, k).iter().map(|f| f.name()).collect();
            tracing::info!(
                window = %info.describe(),
                community = %community,
                rule = %rule,
                missing = %missing.join(", "),
                "a community rule keeps the window ignored: your rule wants it managed but does not look at the \
                 window's {} (add that condition to manage it)",
                missing.join(" and ")
            );
        }
    }

    /// Classifies and, if eligible, manages a window. Returns `true` if it is now managed.
    fn try_manage(&mut self, info: WindowInfo, forced: bool) -> bool {
        let w = info.id;
        if self.windows.contains_key(&w) {
            return true;
        }
        if self.monitors.is_empty() || (!forced && self.unmanaged.contains(&w)) {
            return false;
        }
        let outcome = self.rules.evaluate(&info);
        let opts = ClassifyOptions {
            float_override: self.float_override,
            float_non_resizable: self.settings.general.float_non_resizable,
            elevated: self.elevated,
            forced,
        };
        let eligibility = crate::rules::classify(&info, &outcome, opts);
        if let crate::rules::Eligibility::Ignore(reason) = eligibility {
            tracing::trace!(window = %info.describe(), reason, "not managing window");
            if outcome.action == Some(RuleAction::Ignore) {
                self.note_kept_ignored(&info, &outcome);
            }
            return false;
        }
        if !forced && outcome.has_option(crate::rules::RuleOption::SlowStart) {
            match self.slow_start.get(&w) {
                Some(SlowStart::Done) => {}
                Some(SlowStart::Waiting { deadline_ms }) if self.now_ms >= *deadline_ms => {
                    tracing::debug!(window = %info.describe(), "slow-start recheck did not arrive; managing now");
                }
                Some(SlowStart::Waiting { .. }) => return false,
                None => {
                    let delay = self.settings.general.slow_start_delay_ms;
                    let deadline_ms = self.now_ms + delay.saturating_mul(2) + SLOW_START_GRACE_MS;
                    self.slow_start.insert(w, SlowStart::Waiting { deadline_ms });
                    self.effects
                        .push(Effect::Recheck { window: w, delay_ms: self.settings.general.slow_start_delay_ms });
                    return false;
                }
            }
        }
        self.slow_start.remove(&w);
        self.unmanaged.remove(&w);
        let floating = eligibility == crate::rules::Eligibility::Float;
        let (community_rules, _) = self.rules.matched_by_layer(&outcome.matched);
        let rules: Vec<String> = outcome
            .matched
            .iter()
            .filter_map(|&i| self.rules.origin(i))
            .filter(|(base, _)| !base)
            .map(|(_, o)| o.path("rules"))
            .collect();
        tracing::debug!(window = %info.describe(), floating, ?community_rules, ?rules, "managing window");
        let visible = info.flags.visible && !info.flags.minimized;
        self.windows.insert(
            w,
            ManagedWindow { info: info.clone(), rule: outcome.clone(), origin: None, minimized: None, parked: None },
        );
        self.known_visible.insert(w, visible);
        self.managed_at.insert(w, self.now_ms);
        self.managed_order.insert(w, self.next_managed);
        self.next_managed += 1;
        self.place_new(&info, &outcome, floating);
        if (info.flags.maximized || info.flags.fullscreen) && visible {
            match self.locate(w) {
                // Tiled windows that open maximized (browsers and editors remember the state)
                // are tiled like every other window.
                Some(Location::Tiled { .. }) if !info.flags.fullscreen => self.restore_native(w),
                // Floating windows keep their state, and so do windows that start fullscreen
                // (games): tracked like a later maximization.
                _ => self.update_info(&info),
            }
        }
        self.changed("window-managed");
        true
    }

    /// The index of the monitor a rule or a setting refers to (`monitor = 1`, `monitor = "left"`);
    /// `None` when there is no such monitor.
    pub(super) fn resolve_monitor(&self, monitor: &crate::rules::MonitorRef) -> Option<usize> {
        use crate::rules::MonitorRef;
        match monitor {
            MonitorRef::Index(i) => Some(*i).filter(|i| *i < self.monitors.len()),
            // An exact alias wins over a substring of another monitor's name.
            MonitorRef::Name(n) => self
                .monitors
                .iter()
                .position(|m| m.alias.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(n)))
                .or_else(|| self.monitors.iter().position(|m| m.info.name.to_lowercase().contains(&n.to_lowercase()))),
        }
    }

    /// Resolves the target monitor/workspace of a window from its rules.
    fn rule_target(&self, info: &WindowInfo, outcome: &RuleOutcome) -> Option<(usize, usize)> {
        use crate::rules::WorkspaceRef;
        let monitor = outcome.monitor.as_ref().and_then(|m| self.resolve_monitor(m));
        if outcome.monitor.is_some() && monitor.is_none() {
            tracing::warn!(window = %info.describe(), monitor = ?outcome.monitor, "rule references an unknown monitor");
        }
        match &outcome.workspace {
            Some(WorkspaceRef::Name(name)) => {
                let found = match monitor {
                    Some(mi) => self.monitors.get(mi).and_then(|m| m.workspace_by_name(name)).map(|wi| (mi, wi)),
                    None => self
                        .monitors
                        .iter()
                        .enumerate()
                        .find_map(|(mi, m)| m.workspace_by_name(name).map(|wi| (mi, wi))),
                };
                if found.is_none() {
                    tracing::warn!(window = %info.describe(), workspace = %name, "rule references an unknown workspace");
                }
                found
            }
            Some(WorkspaceRef::Index(wi)) => {
                let mi = monitor.unwrap_or_else(|| self.default_monitor_for(info));
                let ok = self.monitors.get(mi).is_some_and(|m| *wi < m.workspaces.len());
                if !ok {
                    tracing::warn!(window = %info.describe(), workspace = wi, "rule references a workspace index that does not exist");
                }
                ok.then_some((mi, *wi))
            }
            None => monitor.and_then(|mi| self.monitors.get(mi).map(|m| (mi, m.focused_workspace))),
        }
    }

    fn default_monitor_for(&self, info: &WindowInfo) -> usize {
        match self.settings.general.new_window_monitor {
            crate::settings::NewWindowMonitor::Focused => self.focused_monitor,
            crate::settings::NewWindowMonitor::Window => {
                self.monitor_for_rect(&info.rect).unwrap_or(self.focused_monitor)
            }
        }
        .min(self.monitors.len().saturating_sub(1))
    }

    /// Inserts a newly managed window into the tree.
    fn place_new(&mut self, info: &WindowInfo, outcome: &RuleOutcome, floating: bool) {
        let w = info.id;
        let (mi, wi) = self.rule_target(info, outcome).unwrap_or_else(|| {
            let mi = self.default_monitor_for(info);
            (mi, self.monitors.get(mi).map_or(0, |m| m.focused_workspace))
        });
        if outcome.scratchpad {
            // Hidden until `toggle-scratchpad` shows it; the activation Windows queued for the new
            // window is stale, and the focus stays where it was.
            self.scratchpad.push(w);
            self.placed_hidden.insert(w);
            if self.foreground.as_ref().is_some_and(|f| f.id == w) {
                self.request_focus(None, false);
            }
            return;
        }
        if outcome.sticky {
            self.sticky.push(w);
            if let Some(r) = self.floating_target_rect(info, outcome, mi) {
                self.queue_position(w, r);
            }
            return;
        }
        if floating {
            let pending_rect = self.floating_target_rect(info, outcome, mi);
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                ws.floating.push(FloatingWindow { id: w, pending_rect });
            }
        } else {
            // A window of a stack group joins the group's stack on the workspace (before
            // `new_window` and `slot`); without one it gets a tile of its own.
            let group = outcome.stack.as_deref();
            let joined = group.and_then(|g| {
                let ws = self.monitors.get(mi).and_then(|m| m.workspaces.get(wi))?;
                self.stack_group_container(ws, g, w)
            });
            let append = self.new_window == NewWindowBehaviour::Append && group.is_none();
            let position = self.settings.general.new_window_position;
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                if let Some(ci) = joined {
                    // Like `append`: on top of the stack, with the focus of the workspace.
                    if let Some(c) = ws.container_mut(ci) {
                        c.push(w);
                    }
                    ws.set_focused(ci);
                } else if append && outcome.slot.is_none() && ws.tiling && !ws.containers().is_empty() {
                    // Not on a workspace without tiling: it draws no stackbars, so the window
                    // behind the new one would be out of reach.
                    if let Some(c) = ws.focused_container_mut() {
                        c.push(w);
                    }
                } else {
                    let len = ws.containers().len();
                    let index = outcome.slot.unwrap_or(match position {
                        crate::settings::InsertPosition::End => len,
                        crate::settings::InsertPosition::Start => 0,
                        crate::settings::InsertPosition::AfterFocused => {
                            if len == 0 {
                                0
                            } else {
                                ws.focused_index() + 1
                            }
                        }
                    });
                    let at = ws.insert_container(index, Container::new(w));
                    // New windows take focus within their workspace (Windows activates them;
                    // a stale activation must not be needed to bring them into view).
                    ws.set_focused(at);
                }
            }
        }
        if !self.is_workspace_visible(mi, wi) {
            if outcome.follow {
                self.focus_location_of(w);
                self.request_focus(Some(w), false);
            } else {
                // Activation events that Windows queued for the new window are stale.
                self.placed_hidden.insert(w);
            }
        }
        // A window that is the foreground window gets focus in the tree right away.
        if self.foreground.as_ref().is_some_and(|f| f.id == w) && self.is_workspace_visible(mi, wi) {
            self.focus_location_of(w);
        }
    }

    /// Target rectangle for a floating window: rule geometry, or the window's own rectangle moved
    /// onto the target monitor if it currently is elsewhere.
    fn floating_target_rect(&self, info: &WindowInfo, outcome: &RuleOutcome, mi: usize) -> Option<Rect> {
        let area = self.monitor_area(mi);
        if (info.flags.maximized || info.flags.fullscreen) && self.monitor_for_rect(&info.rect) == Some(mi) {
            // Opened maximized (or fullscreen) on its monitor: left alone like any maximized
            // floating window. Moving it would leave it maximized at the rule's size, also once
            // it is tiled later.
            return None;
        }
        if let Some(g) = &outcome.geometry {
            return Some(g.resolve(area));
        }
        if self.monitor_for_rect(&info.rect) == Some(mi) || info.rect.is_empty() {
            return None;
        }
        Some(area.centered(info.rect.width, info.rect.height))
    }

    /// One-shot position for a window outside the tiling layout (floating, sticky, scratchpad).
    fn queue_position(&mut self, w: WindowId, rect: Rect) {
        self.unmaximize_before_move(w);
        let cross_monitor = self.window_rect(w).and_then(|r| self.monitor_for_rect(&r)) != self.monitor_for_rect(&rect);
        self.effects.push(Effect::Position { window: w, rect, cross_monitor, animate: false });
        if let Some(m) = self.windows.get_mut(&w) {
            m.info.rect = rect;
        }
    }

    // ----------------------------------------------------------------------------------------
    // Reconciliation
    // ----------------------------------------------------------------------------------------

    fn reconcile(&mut self) {
        // Normalize the tree (defensive) and keep scrolling viewports around the focus.
        for m in &mut self.monitors {
            if m.workspaces.is_empty() {
                m.workspaces.push(crate::model::Workspace::new("1", self.settings.layout.default.clone()));
            }
            m.focused_workspace = m.focused_workspace.min(m.workspaces.len() - 1);
            for ws in &mut m.workspaces {
                ws.prune();
                if *ws.effective_layout() == crate::layout::Layout::Scrolling {
                    let n = ws.containers().len();
                    ws.params.scroll_offset = clamp_scroll_offset(
                        ws.params.scroll_offset,
                        ws.focused_index(),
                        n,
                        self.settings.layout.scrolling_columns,
                    );
                }
            }
        }
        if self.focused_monitor >= self.monitors.len() {
            self.focused_monitor = 0;
        }

        if !self.paused {
            // Releasing a window its application hid can bring the next window of its stack into
            // view: the markers are synchronised with the front windows after that.
            self.release_app_hidden();
            self.sync_maximized();
            let DesiredLayout { visible, positions, bars } = self.desired_layout();
            self.apply_positions(positions);
            self.apply_stackbars(bars);
            self.apply_visibility(&visible);
            self.apply_focus();
            self.apply_decorations(&visible);
            // From now on `known_visible` reflects the placement of new windows.
            self.placed_hidden.clear();
        } else {
            // While paused, focus requests are dropped and layouts are not touched.
            self.focus_request = None;
            self.apply_stackbars(Vec::new());
        }

        if let Some(reason) = self.state_reason.take() {
            self.effects.push(Effect::StateChanged(reason));
        }
    }

    /// Computes the visible set, the target rectangles of all visible tiled/floating windows and
    /// the stackbars of the visible containers.
    fn desired_layout(&mut self) -> DesiredLayout {
        let mut visible = BTreeSet::new();
        let mut positions: Vec<(WindowId, Rect, bool)> = Vec::new();
        let mut bars = Vec::new();
        let mode = self.settings.stackbar.mode;
        for mi in 0..self.monitors.len() {
            let wi = self.monitors[mi].focused_workspace;
            let rects = self.arrange_workspace(mi, wi);
            let (area, cp) = self.workspace_geometry(mi, wi);
            let bar_height = scale_i32(self.settings.stackbar.height.max(0), self.scale_for(mi));
            let monitor_focused = mi == self.focused_monitor;
            // Windows of a workspace without tiling keep their place, but they belong on the
            // monitor of their workspace (moved there with `move-to-monitor`, or opened on
            // another monitor's workspace).
            let elsewhere: Vec<(WindowId, Rect)> = match self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)) {
                Some(ws) if !ws.tiling => ws
                    .containers()
                    .iter()
                    .map(crate::model::Container::focused_window)
                    .filter_map(|w| self.windows.get(&w).map(|m| (w, m.info.rect)))
                    .filter(|(_, r)| !r.is_empty() && self.monitor_for_rect(r).is_some_and(|on| on != mi))
                    .map(|(w, r)| (w, self.monitor_area(mi).centered(r.width, r.height)))
                    .collect(),
                _ => Vec::new(),
            };
            positions.extend(elsewhere.into_iter().map(|(w, r)| (w, r, false)));
            let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else { continue };
            for f in &mut ws.floating {
                visible.insert(f.id);
                if let Some(r) = f.pending_rect.take() {
                    positions.push((f.id, r, false));
                }
            }
            let focused = ws.focused_index();
            // A focused floating window has the focus of the workspace, not its focused stack.
            let floating_focus = ws.focused_floating.is_some();
            for (ci, c) in ws.containers().iter().enumerate() {
                let w = c.focused_window();
                if !ws.tiling {
                    visible.insert(w);
                    continue;
                }
                let rect =
                    if ws.monocle { (ci == focused).then(|| area.pad(cp)) } else { rects.get(ci).copied().flatten() };
                let Some(mut r) = rect else { continue };
                visible.insert(w);
                if ws.maximized == Some(w) {
                    continue;
                }
                let wants_bar = match mode {
                    StackbarMode::Never => false,
                    StackbarMode::OnStack => c.len() > 1,
                    StackbarMode::Always => true,
                };
                if wants_bar && bar_height > 0 && r.height > bar_height * 3 {
                    let tabs = c
                        .windows()
                        .iter()
                        .map(|t| StackbarTab {
                            window: *t,
                            title: self.windows.get(t).map(|m| m.info.title.clone()).unwrap_or_default(),
                        })
                        .collect();
                    bars.push(Stackbar {
                        rect: Rect::new(r.x, r.y, r.width, bar_height),
                        tabs,
                        focused: c.focused_index(),
                        active: monitor_focused && !floating_focus && ci == focused,
                    });
                    r = Rect::new(r.x, r.y + bar_height, r.width, r.height - bar_height);
                }
                positions.push((w, r, true));
            }
        }
        visible.extend(self.sticky.iter().copied());
        if let Some(w) = self.scratchpad_visible {
            visible.insert(w);
        }
        DesiredLayout { visible, positions, bars }
    }

    fn apply_stackbars(&mut self, bars: Vec<Stackbar>) {
        if bars != self.stackbars {
            self.stackbars.clone_from(&bars);
            self.effects.push(Effect::Stackbars(bars));
        }
    }

    fn apply_positions(&mut self, positions: Vec<(WindowId, Rect, bool)>) {
        let animate = self.settings.animation.enabled;
        for (w, rect, tiled) in positions {
            if rect.is_empty() {
                continue;
            }
            if tiled && self.applied.get(&w) == Some(&rect) {
                continue;
            }
            if tiled
                && self.maximized_in_guard.contains(&w)
                && self.unmaximizing.get(&w).is_some_and(|until| *until >= self.now_ms)
            {
                // Reported maximized on screen after Tessera asked it to leave the maximized state:
                // the report counts as stale while the request is on its way, but the user may
                // have maximized it again meanwhile. Positioned once the report of the restore
                // arrives; still maximized after the guard, it gets the marker with the next
                // reconciliation. A maximized window is never moved into a tile.
                continue;
            }
            if !tiled {
                self.unmaximize_before_move(w);
            }
            let previous = self.window_rect(w);
            let cross_monitor = previous.and_then(|r| self.monitor_for_rect(&r)) != self.monitor_for_rect(&rect);
            self.effects.push(Effect::Position {
                window: w,
                rect,
                cross_monitor,
                animate: animate && tiled && !cross_monitor,
            });
            if tiled {
                self.applied.insert(w, rect);
            } else {
                self.applied.remove(&w);
            }
            if let Some(m) = self.windows.get_mut(&w) {
                m.info.rect = rect;
            }
        }
    }

    fn apply_visibility(&mut self, visible: &BTreeSet<WindowId>) {
        let ids: Vec<WindowId> =
            self.windows.iter().filter(|(_, m)| m.minimized.is_none() && m.parked.is_none()).map(|(w, _)| *w).collect();
        let mut hides = Vec::new();
        for w in ids {
            let desired = visible.contains(&w);
            let known = self.known_visible.get(&w).copied().unwrap_or(true);
            if desired == known {
                continue;
            }
            self.known_visible.insert(w, desired);
            if desired {
                self.effects.push(Effect::Show(w));
                let hidden_by = self.self_hidden.remove(&w);
                self.expect_show(w, hidden_by);
            } else {
                hides.push(w);
            }
        }
        for w in hides {
            self.effects.push(Effect::Hide(w));
            self.self_hidden.insert(w, self.settings.general.window_hiding);
            self.expect_hide(w);
        }
    }

    fn apply_focus(&mut self) {
        let Some(req) = self.focus_request.take() else { return };
        let move_cursor = req.move_cursor && self.mouse_follows_focus;
        let target = req.window.or_else(|| {
            self.monitors
                .get(self.focused_monitor)
                .and_then(Monitor::workspace)
                .and_then(crate::model::Workspace::focused_window)
        });
        match target {
            Some(w) if self.windows.contains_key(&w) => {
                let already = self.foreground.as_ref().is_some_and(|f| f.id == w);
                if !already || move_cursor {
                    self.effects.push(Effect::Focus { window: w, move_cursor });
                }
                self.note_focus(w);
            }
            _ => {
                if let Some(m) = self.monitors.get(self.focused_monitor) {
                    self.effects.push(Effect::FocusDesktop { monitor_rect: m.info.rect, move_cursor });
                }
            }
        }
    }

    fn apply_decorations(&mut self, visible: &BTreeSet<WindowId>) {
        // First the always-on-top state: the estimate of the windows in front reads it.
        for w in self.windows.keys().copied().collect::<Vec<_>>() {
            self.apply_topmost(w);
        }
        let focus = self.focused_window();
        let border = &self.settings.border;
        let transparency = &self.settings.transparency;
        let force = std::mem::take(&mut self.force_decorations);
        let front_border =
            transparency.enabled && transparency.front_border && border.implementation == BorderImplementation::System;
        // Which windows lie in front of another one: only computed when a setting needs it.
        let in_front = if transparency.enabled && (front_border || transparency.mode == TransparencyMode::Overlap) {
            self.windows_in_front(visible)
        } else {
            BTreeSet::new()
        };
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for w in ids {
            let Some(m) = self.windows.get(&w) else { continue };
            let is_visible = visible.contains(&w);
            let is_focused = focus == Some(w) && is_visible;

            // Borders.
            let fullscreen = m.info.flags.fullscreen;
            let desired_border = if !border.enabled || !m.rule.border || m.minimized.is_some() || fullscreen {
                None
            } else if is_focused {
                Some(self.border_kind(w))
            } else if front_border && in_front.contains(&w) {
                Some(BorderKind::Front)
            } else if border.implementation == BorderImplementation::System {
                Some(BorderKind::Unfocused)
            } else {
                None
            };
            let current_border = self.border_state.get(&w).copied();
            if desired_border != current_border || (force && desired_border.is_some()) {
                self.effects.push(Effect::SetBorder { window: w, kind: desired_border });
                match desired_border {
                    Some(k) => self.border_state.insert(w, k),
                    None => self.border_state.remove(&w),
                };
            }

            // Title bar: removed only from windows that have one (or whose one Tessera changed:
            // the platform reports no caption while it is removed).
            let known = self.titlebar_state.get(&w).copied();
            let removed = known == Some(true);
            let remove = self.remove_titlebars && !m.rule.titlebar && (m.info.flags.caption || known.is_some());
            if remove != removed || (force && remove) {
                self.effects.push(Effect::SetTitlebar { window: w, visible: !remove });
                self.titlebar_state.insert(w, remove);
            }

            // Transparency.
            let transparent = transparency.enabled
                && m.rule.transparency
                && is_visible
                && !is_focused
                && m.minimized.is_none()
                && !fullscreen;
            let desired_alpha = if transparent {
                match transparency.mode {
                    TransparencyMode::Uniform => Some(transparency.alpha),
                    TransparencyMode::Overlap => (!in_front.contains(&w)).then_some(transparency.alpha),
                    TransparencyMode::Floating if self.is_untiled(w) => {
                        (transparency.floating_alpha < u8::MAX).then_some(transparency.floating_alpha)
                    }
                    TransparencyMode::Floating => Some(transparency.alpha),
                }
            } else {
                None
            };
            let current_alpha = self.alpha_state.get(&w).copied();
            if desired_alpha != current_alpha || (force && desired_alpha.is_some()) {
                self.effects.push(Effect::SetAlpha { window: w, alpha: desired_alpha });
                match desired_alpha {
                    Some(a) => self.alpha_state.insert(w, a),
                    None => self.alpha_state.remove(&w),
                };
            }
        }
    }

    /// Always on top (`always_on_top` rules and `scratchpad.always_on_top`), for visible and
    /// hidden windows alike: sets the state the rule or the setting asks for when the window does
    /// not have it, also after its application changed it back (at most [`TOPMOST_BURST_MAX`]
    /// corrections within [`TOPMOST_BURST_MS`]), and gives the window its own state back when
    /// nothing asks for one any more (the rules or the setting changed, or the window left the
    /// scratchpad).
    ///
    /// `false` does not apply to owned windows (dialogs): Windows keeps an owned window above its
    /// owner, and taking the state from an owned window takes it from its owner too. They follow
    /// their owner.
    ///
    /// Tessera learns the state from the window's reports (when it gets the focus, changes its
    /// title, its state or its visibility); a change in between is corrected with the next
    /// report. The stored information takes the requested state at once, so that nothing asks
    /// for it again before the next report (which also tells whether the request worked; reports
    /// within [`TOPMOST_GUARD_MS`] of the request are not trusted, see `update_info`).
    fn apply_topmost(&mut self, w: WindowId) {
        let Some(m) = self.windows.get(&w) else { return };
        let actual = m.info.flags.topmost;
        // The window's rule wins over `scratchpad.always_on_top`.
        let scratchpad = self.settings.scratchpad.always_on_top && self.in_scratchpad(w);
        let wanted = m.rule.always_on_top.or(scratchpad.then_some(true));
        let Some(want) = wanted.filter(|&on| on || !m.info.flags.owned) else {
            if let Some(change) = self.topmost_state.remove(&w) {
                self.give_back_topmost(w, change);
            }
            return;
        };
        if actual == want {
            return;
        }
        let now = self.now_ms;
        let change = self.topmost_state.entry(w).or_insert(TopmostChange {
            original: actual,
            applied: actual,
            requested: now,
            burst_start: now,
            burst: 0,
        });
        if change.applied == want {
            // Tessera set the state already and the window lost it again: a correction.
            if now.saturating_sub(change.burst_start) >= TOPMOST_BURST_MS {
                change.burst_start = now;
                change.burst = 0;
            }
            if change.burst >= TOPMOST_BURST_MAX {
                if change.burst == TOPMOST_BURST_MAX {
                    change.burst += 1;
                    let window = m.info.describe();
                    tracing::debug!(%window, want, "the application keeps changing its always-on-top state; trying again later");
                }
                return;
            }
            change.burst += 1;
        }
        if change.applied == change.original {
            // Nothing to give back so far (Tessera's last request, if any, restored the state):
            // the state the window has now is its own, also if its application changed it since.
            change.original = actual;
        }
        change.applied = want;
        change.requested = now;
        self.effects.push(Effect::SetTopmost { window: w, topmost: want });
        if let Some(m) = self.windows.get_mut(&w) {
            m.info.flags.topmost = want;
        }
    }

    /// Shows `w` from the scratchpad, or hides the shown one (`None`). Whether the window had the
    /// focus starts afresh (see `scratchpad_focused`).
    pub(super) fn set_scratchpad_visible(&mut self, w: Option<WindowId>) {
        self.scratchpad_visible = w;
        self.scratchpad_focused = None;
    }

    /// The scratchpad window shown again by Windows (restored from the taskbar, back from another
    /// virtual desktop) may have reported its focus before the restore or uncloak event: then it has
    /// the focus since being shown. Not for windows Tessera shows itself, where the reported
    /// foreground can be from before.
    fn scratchpad_focus_from_foreground(&mut self) {
        if let Some(v) = self.scratchpad_visible
            && self.foreground.as_ref().is_some_and(|f| f.id == v)
        {
            self.scratchpad_focused = Some(v);
        }
    }

    /// Whether a window is in the scratchpad: shown or hidden there, or minimized or on another
    /// virtual desktop from there (it returns to the scratchpad).
    fn in_scratchpad(&self, w: WindowId) -> bool {
        let from_scratchpad = |f: &Option<MinimizedFrom>| matches!(f, Some(MinimizedFrom::Scratchpad { .. }));
        self.scratchpad.contains(&w)
            || self.windows.get(&w).is_some_and(|m| from_scratchpad(&m.minimized) || from_scratchpad(&m.parked))
    }

    /// Gives a window the always-on-top state it had before Tessera changed it (if Tessera's last
    /// request changed it).
    fn give_back_topmost(&mut self, w: WindowId, change: TopmostChange) {
        if change.applied == change.original {
            return;
        }
        self.effects.push(Effect::SetTopmost { window: w, topmost: change.original });
        if let Some(m) = self.windows.get_mut(&w) {
            m.info.flags.topmost = change.original;
        }
    }

    /// Whether a window is placed outside the tiling layout: floating, sticky, in the scratchpad,
    /// or on a workspace without tiling.
    fn is_untiled(&self, w: WindowId) -> bool {
        match self.locate(w) {
            Some(Location::Tiled { monitor, workspace, .. }) => {
                self.monitors.get(monitor).and_then(|m| m.workspaces.get(workspace)).is_some_and(|ws| !ws.tiling)
            }
            Some(_) => true,
            None => false,
        }
    }

    /// The visible windows that lie in front of (and overlap) another visible window.
    ///
    /// Tessera does not read the z-order, so it is estimated: always-on-top windows lie above all
    /// others; Windows brings a window to the front when it gets the focus, so among the rest the
    /// more recently focused window lies above; windows that never had the focus lie below, the
    /// untiled ones above the tiled ones, and among them the one Tessera began to manage later
    /// (Windows shows a new window on top). Windows of the same rank count as side by side.
    fn windows_in_front(&self, visible: &BTreeSet<WindowId>) -> BTreeSet<WindowId> {
        // Larger ranks lie above: always on top, focus recency, untiled, management order.
        type Rank = (bool, usize, bool, u64);
        let shown: Vec<(WindowId, Rect, Rank)> = visible
            .iter()
            .filter_map(|&w| {
                let m = self.windows.get(&w)?;
                if m.minimized.is_some() {
                    return None;
                }
                // A natively maximized or fullscreen window covers its monitor, not the tile
                // Tessera gave it; untiled windows are where they are (the last tile of a window
                // sent to the scratchpad can still be listed as applied).
                let untiled = self.is_untiled(w);
                let rect = if m.info.flags.maximized || m.info.flags.fullscreen || untiled {
                    Some(m.info.rect)
                } else {
                    self.window_rect(w)
                };
                let rect = rect.filter(|r| !r.is_empty())?;
                // Larger ranks lie above: position in the focus history (most recent first), then
                // for windows that never had the focus untiled before tiled, and later managed
                // before earlier managed.
                let recency = self.focus_history.iter().position(|x| *x == w).map_or(0, |i| FOCUS_HISTORY + 1 - i);
                let managed = self.managed_order.get(&w).copied().unwrap_or(0);
                Some((w, rect, (m.info.flags.topmost, recency, untiled, managed)))
            })
            .collect();
        shown
            .iter()
            .filter(|(w, rect, rank)| {
                shown
                    .iter()
                    .any(|(o, other, other_rank)| o != w && rank > other_rank && rect.intersection_area(other) > 0)
            })
            .map(|(w, ..)| *w)
            .collect()
    }

    fn border_kind(&self, w: WindowId) -> BorderKind {
        match self.locate(w) {
            Some(Location::Tiled { monitor, workspace, container, .. }) => {
                let Some(ws) = self.monitors.get(monitor).and_then(|m| m.workspaces.get(workspace)) else {
                    return BorderKind::Single;
                };
                if ws.monocle {
                    BorderKind::Monocle
                } else if ws.containers().get(container).is_some_and(|c| c.len() > 1) {
                    BorderKind::Stack
                } else {
                    BorderKind::Single
                }
            }
            _ => BorderKind::Floating,
        }
    }

    /// Verifies the internal invariants. Used by tests and debug assertions.
    pub fn check_invariants(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        let mut check = |w: WindowId, place: &str| -> Result<(), String> {
            if !seen.insert(w) {
                return Err(format!("window {w} appears more than once ({place})"));
            }
            if !self.windows.contains_key(&w) {
                return Err(format!("window {w} in {place} has no registry entry"));
            }
            Ok(())
        };
        for (mi, m) in self.monitors.iter().enumerate() {
            if m.workspaces.is_empty() {
                return Err(format!("monitor {mi} has no workspaces"));
            }
            if m.focused_workspace >= m.workspaces.len() {
                return Err(format!("monitor {mi} focused workspace out of range"));
            }
            for (wi, ws) in m.workspaces.iter().enumerate() {
                if !ws.containers().is_empty() && ws.focused_index() >= ws.containers().len() {
                    return Err(format!("workspace {mi}/{wi} focus out of range"));
                }
                for c in ws.containers() {
                    if c.is_empty() {
                        return Err(format!("workspace {mi}/{wi} has an empty container"));
                    }
                    if c.focused_index() >= c.len() {
                        return Err(format!("container focus out of range on {mi}/{wi}"));
                    }
                    for w in c.windows() {
                        check(*w, "container")?;
                    }
                }
                for f in &ws.floating {
                    check(f.id, "floating")?;
                }
            }
        }
        for w in &self.sticky {
            check(*w, "sticky")?;
        }
        for w in &self.scratchpad {
            check(*w, "scratchpad")?;
        }
        if let Some(w) = self.scratchpad_visible
            && !self.scratchpad.contains(&w)
        {
            return Err(format!("visible scratchpad window {w} is not in the scratchpad"));
        }
        for (w, m) in &self.windows {
            let located = seen.contains(w);
            match (m.minimized.is_some() || m.parked.is_some(), located) {
                (true, true) => return Err(format!("minimized or parked window {w} is still located")),
                (false, false) => return Err(format!("managed window {w} has no location")),
                _ => {}
            }
            if m.minimized.is_some() && m.parked.is_some() {
                return Err(format!("window {w} is minimized and parked"));
            }
            if self.unmanaged.contains(w) {
                return Err(format!("window {w} is managed and unmanaged"));
            }
        }
        if !self.monitors.is_empty() && self.focused_monitor >= self.monitors.len() {
            return Err("focused monitor out of range".into());
        }
        Ok(())
    }
}

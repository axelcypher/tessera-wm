//! Execution of user commands.

use crate::command::{Command, Cycle, ResizeAxis, RuleField, RuntimeRule};
use crate::event::Effect;
use crate::geometry::{Direction, Rect, scale_i32};
use crate::layout::{Layout, LayoutContext, LayoutParams, resize};
use crate::model::{Container, FloatingWindow, Workspace};
use crate::navigation::find_neighbor;
use crate::rules::{MonitorRef, WorkspaceRef};
use crate::settings::{CrossMonitorMove, NewWindowBehaviour, UnmanagedWindowOperation};
use crate::window::WindowId;

use super::{Location, PendingKind, WindowManager};

/// Errors returned by [`WindowManager::execute`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The command needs a monitor but none is connected.
    #[error("no monitors are available")]
    NoMonitors,
    /// The command needs a focused managed window but there is none.
    #[error("no managed window is focused")]
    NoFocusedWindow,
    /// The monitor index is out of range.
    #[error("monitor {0} does not exist")]
    NoSuchMonitor(usize),
    /// The workspace index is out of range on the monitor.
    #[error("workspace {workspace} does not exist on monitor {monitor}")]
    NoSuchWorkspace {
        /// Monitor index.
        monitor: usize,
        /// Workspace index.
        workspace: usize,
    },
    /// No workspace has this name.
    #[error("no workspace named '{0}'")]
    NoSuchNamedWorkspace(String),
    /// The custom layout is not defined in the settings.
    #[error("unknown custom layout '{0}' (define it under [layouts.{0}])")]
    UnknownLayout(String),
    /// No managed window belongs to this executable.
    #[error("no window of '{0}' is managed")]
    NoSuchApp(String),
    /// The window is not managed.
    #[error("window {0} is not managed")]
    NoSuchWindow(WindowId),
    /// The command must be handled by the daemon (the command name).
    #[error("'{0}' is handled by the daemon, not the window manager core")]
    DaemonCommand(&'static str),
    /// A window command was refused because an unmanaged window has the focus.
    #[error(
        "the focused window is not managed (set general.unmanaged_window_operation = \"op\" to act on the last managed window)"
    )]
    UnmanagedForeground,
    /// The command cannot be executed in the current state (the reason).
    #[error("{0}")]
    Invalid(String),
}

/// The focused item of the window manager.
#[derive(Debug, Clone, Copy)]
enum Focused {
    Tiled { mi: usize, wi: usize, ci: usize, w: WindowId },
    Floating { w: WindowId },
    Outside { w: WindowId },
}

impl Focused {
    const fn window(self) -> WindowId {
        match self {
            Self::Tiled { w, .. } | Self::Floating { w } | Self::Outside { w } => w,
        }
    }
}

/// Items that can be moved between workspaces.
enum Item {
    Container(Container),
    Floating(WindowId),
}

impl WindowManager {
    pub(super) fn run_command(&mut self, cmd: &Command) -> Result<(), CommandError> {
        use Command as C;
        if cmd.is_daemon_command() {
            return Err(CommandError::DaemonCommand(cmd.name()));
        }
        // Global toggles that work without monitors.
        match cmd {
            C::TogglePause => {
                self.paused = !self.paused;
                if !self.paused {
                    self.applied.clear();
                    self.force_decorations = true;
                }
                self.changed("pause");
                return Ok(());
            }
            C::ToggleFocusFollowsMouse => {
                self.focus_follows_mouse = !self.focus_follows_mouse;
                self.changed("settings");
                return Ok(());
            }
            C::ToggleMouseFollowsFocus => {
                self.mouse_follows_focus = !self.mouse_follows_focus;
                self.changed("settings");
                return Ok(());
            }
            C::ToggleCrossMonitorMoveBehaviour => {
                self.cross_monitor_move = match self.cross_monitor_move {
                    CrossMonitorMove::Insert => CrossMonitorMove::Swap,
                    CrossMonitorMove::Swap | CrossMonitorMove::NoOp => CrossMonitorMove::Insert,
                };
                self.changed("settings");
                return Ok(());
            }
            C::Exec(line) => {
                self.effects.push(Effect::Exec(line.clone()));
                return Ok(());
            }
            C::Retile => {
                self.applied.clear();
                self.force_decorations = true;
                self.changed("retile");
                return Ok(());
            }
            C::ResizeDelta(px) => {
                self.resize_delta = (*px).clamp(1, super::MAX_RESIZE_DELTA);
                self.changed("settings");
                return Ok(());
            }
            C::FocusFollowsMouse(on) => {
                self.focus_follows_mouse = *on;
                self.changed("settings");
                return Ok(());
            }
            C::MouseFollowsFocus(on) => {
                self.mouse_follows_focus = *on;
                self.changed("settings");
                return Ok(());
            }
            C::CrossMonitorMoveBehaviour(b) => {
                self.cross_monitor_move = *b;
                self.changed("settings");
                return Ok(());
            }
            C::ToggleFloatOverride => {
                self.float_override = !self.float_override;
                self.changed("settings");
                return Ok(());
            }
            C::ToggleTitleBars => {
                self.remove_titlebars = !self.remove_titlebars;
                if !self.remove_titlebars {
                    // Windows no longer managed (hidden by their application) get their title
                    // bar back too; managed ones are handled by the decorations.
                    let released: Vec<WindowId> = self
                        .titlebar_state
                        .iter()
                        .filter(|(w, removed)| **removed && !self.windows.contains_key(w))
                        .map(|(w, _)| *w)
                        .collect();
                    for w in released {
                        self.effects.push(Effect::SetTitlebar { window: w, visible: true });
                        self.titlebar_state.remove(&w);
                    }
                }
                self.changed("settings");
                return Ok(());
            }
            C::AddRule { rule, field, id } => return self.cmd_add_rule(rule, *field, id),
            C::ClearWorkspaceRules(m, w) => {
                let (m, w) = (*m, *w);
                // Rules that target the workspace by its index or by its name.
                let name = self.monitors.get(m).and_then(|mon| mon.workspaces.get(w)).map(|ws| ws.name.clone());
                return self.retain_runtime_rules(|r| {
                    let by_index = r.monitor == Some(MonitorRef::Index(m)) && r.workspace == Some(WorkspaceRef::Index(w));
                    let by_name = matches!((&r.workspace, &name), (Some(WorkspaceRef::Name(n)), Some(ws)) if n.eq_ignore_ascii_case(ws));
                    !(by_index || by_name)
                });
            }
            C::ClearAllWorkspaceRules => return self.retain_runtime_rules(|r| r.workspace.is_none()),
            C::GlobalWorkAreaOffset(sides) => {
                self.settings.general.global_work_area_offset = *sides;
                self.applied.clear();
                self.changed("layout");
                return Ok(());
            }
            C::ToggleWindowContainerBehaviour => {
                self.new_window = match self.new_window {
                    NewWindowBehaviour::Create => NewWindowBehaviour::Append,
                    NewWindowBehaviour::Append => NewWindowBehaviour::Create,
                };
                self.changed("settings");
                return Ok(());
            }
            _ => {}
        }
        if self.monitors.is_empty() {
            return Err(CommandError::NoMonitors);
        }
        if cmd.operates_on_window() {
            self.check_operation_target()?;
        }
        match cmd {
            C::Focus(d) => self.cmd_focus(*d),
            C::Move(d) => self.cmd_move(*d),
            C::Stack(d) => self.cmd_stack(*d),
            C::Unstack => self.cmd_unstack(),
            C::StackAll => self.cmd_stack_all(),
            C::UnstackAll => self.cmd_unstack_all(),
            C::CycleStack(c) => self.with_focused_container(|c_, _| {
                let i = c.apply(c_.focused_index(), c_.len());
                c_.focus_index(i);
            }),
            C::FocusStackWindow(i) => {
                let i = *i;
                let mut ok = true;
                self.with_focused_container(|c, _| ok = c.focus_index(i))?;
                if ok { Ok(()) } else { Err(CommandError::Invalid(format!("the focused stack has no window {i}"))) }
            }
            C::CycleFocus(c) => self.cmd_cycle_focus(*c),
            C::CycleMove(c) => self.cmd_cycle_move(*c),
            C::Promote => self.cmd_promote(),
            C::PromoteFocus => {
                let (mi, wi) = self.focused_ws_index()?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.set_focused(0);
                }
                self.request_focus(None, true);
                self.changed("focus");
                Ok(())
            }
            C::ResizeEdge(d, s) => self.cmd_resize(&[(*d, s.sign())]),
            C::ResizeAxis(axis, s) => {
                let sign = s.sign();
                match axis {
                    ResizeAxis::Horizontal => self.cmd_resize(&[(Direction::Right, sign), (Direction::Left, sign)]),
                    ResizeAxis::Vertical => self.cmd_resize(&[(Direction::Down, sign), (Direction::Up, sign)]),
                }
            }
            C::Balance => {
                let (mi, wi) = self.focused_ws_index()?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.params = LayoutParams::default();
                }
                self.changed("layout");
                Ok(())
            }
            C::ToggleFloat => self.cmd_toggle_float(),
            C::ToggleMonocle => {
                let (mi, wi) = self.focused_ws_index()?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    if ws.containers().is_empty() {
                        return Err(CommandError::NoFocusedWindow);
                    }
                    ws.monocle = !ws.monocle;
                    ws.focused_floating = None;
                }
                self.invalidate_workspace(mi, wi);
                self.request_focus(None, false);
                self.changed("layout");
                Ok(())
            }
            C::ToggleMaximize => self.cmd_toggle_maximize(),
            C::ToggleTiling => {
                let (mi, wi) = self.focused_ws_index()?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.tiling = !ws.tiling;
                }
                self.invalidate_workspace(mi, wi);
                self.changed("layout");
                Ok(())
            }
            C::ToggleSticky => self.cmd_toggle_sticky(),
            C::Manage => self.cmd_manage(),
            C::Unmanage => {
                let w = self.focused()?.window();
                self.release(w);
                self.unmanaged.insert(w);
                self.request_focus(None, false);
                self.changed("window-unmanaged");
                Ok(())
            }
            C::Close => {
                let w = self.focused()?.window();
                self.effects.push(Effect::Close(w));
                Ok(())
            }
            C::Minimize => {
                let w = self.focused()?.window();
                self.effects.push(Effect::Minimize(w));
                // The tree reflects the user's intent right away; the notification that follows
                // is our own.
                self.expect(w, PendingKind::Minimize);
                self.record_user_minimize(w);
                Ok(())
            }
            C::FocusWorkspace(i) => {
                let mi = self.focused_monitor;
                self.focus_workspace(mi, *i, false)
            }
            C::FocusWorkspaces(i) => {
                let i = *i;
                if !self.monitors.iter().any(|m| i < m.workspaces.len()) {
                    return Err(CommandError::NoSuchWorkspace { monitor: self.focused_monitor, workspace: i });
                }
                for mi in 0..self.monitors.len() {
                    if self.monitors[mi].workspaces.len() > i {
                        self.switch_workspace_raw(mi, i);
                    }
                }
                self.request_focus(None, false);
                Ok(())
            }
            C::FocusNamedWorkspace(name) => {
                let (mi, wi) = self.named_workspace(name)?;
                self.focus_workspace(mi, wi, mi != self.focused_monitor)
            }
            C::FocusLastWorkspace => {
                let mi = self.focused_monitor;
                match self.monitors[mi].last_focused_workspace {
                    Some(last) if last < self.monitors[mi].workspaces.len() => self.focus_workspace(mi, last, false),
                    _ => Ok(()),
                }
            }
            C::CycleWorkspace(c) => {
                let mi = self.focused_monitor;
                let m = &self.monitors[mi];
                let wi = c.apply(m.focused_workspace, m.workspaces.len());
                self.focus_workspace(mi, wi, false)
            }
            C::MoveToWorkspace(i) => self.transfer_focused(self.focused_monitor, *i, true),
            C::SendToWorkspace(i) => self.transfer_focused(self.focused_monitor, *i, false),
            C::MoveToNamedWorkspace(name) => {
                let (mi, wi) = self.named_workspace(name)?;
                self.transfer_focused(mi, wi, true)
            }
            C::SendToNamedWorkspace(name) => {
                let (mi, wi) = self.named_workspace(name)?;
                self.transfer_focused(mi, wi, false)
            }
            C::CycleMoveToWorkspace(c) | C::CycleSendToWorkspace(c) => {
                let mi = self.focused_monitor;
                let m = &self.monitors[mi];
                let wi = c.apply(m.focused_workspace, m.workspaces.len());
                self.transfer_focused(mi, wi, matches!(cmd, C::CycleMoveToWorkspace(_)))
            }
            C::FocusMonitor(i) => self.focus_monitor(*i),
            C::CycleMonitor(c) => {
                let i = c.apply(self.focused_monitor, self.monitors.len());
                self.focus_monitor(i)
            }
            C::MoveToMonitor(i) | C::SendToMonitor(i) => {
                let m = self.monitors.get(*i).ok_or(CommandError::NoSuchMonitor(*i))?;
                let wi = m.focused_workspace;
                self.transfer_focused(*i, wi, matches!(cmd, C::MoveToMonitor(_)))
            }
            C::CycleMoveToMonitor(c) | C::CycleSendToMonitor(c) => {
                let i = c.apply(self.focused_monitor, self.monitors.len());
                let wi = self.monitors[i].focused_workspace;
                self.transfer_focused(i, wi, matches!(cmd, C::CycleMoveToMonitor(_)))
            }
            C::FocusMonitorWorkspace(m, w) => {
                let cursor = *m != self.focused_monitor;
                self.focus_workspace(*m, *w, cursor)
            }
            C::MoveToMonitorWorkspace(m, w) => self.transfer_focused(*m, *w, true),
            C::SendToMonitorWorkspace(m, w) => self.transfer_focused(*m, *w, false),
            C::MoveWorkspaceToMonitor(i) => self.cmd_move_workspace_to_monitor(*i),
            C::CycleMoveWorkspaceToMonitor(c) => {
                let i = c.apply(self.focused_monitor, self.monitors.len());
                self.cmd_move_workspace_to_monitor(i)
            }
            C::MoveToLastWorkspace | C::SendToLastWorkspace => {
                let mi = self.focused_monitor;
                let last = self.monitors[mi]
                    .last_focused_workspace
                    .filter(|l| *l < self.monitors[mi].workspaces.len())
                    .ok_or_else(|| CommandError::Invalid("there is no previously focused workspace".into()))?;
                self.transfer_focused(mi, last, matches!(cmd, C::MoveToLastWorkspace))
            }
            C::NewWorkspace(name) => self.cmd_new_workspace(name),
            C::CloseWorkspace => self.cmd_close_workspace(),
            C::WorkspaceName(m, w, name) => {
                self.check_workspace(*m, *w)?;
                if self.monitors[*m]
                    .workspaces
                    .iter()
                    .enumerate()
                    .any(|(i, ws)| i != *w && ws.name.eq_ignore_ascii_case(name))
                {
                    return Err(CommandError::Invalid(format!("monitor {m} already has a workspace named '{name}'")));
                }
                if let Some(ws) = self.ws_mut(*m, *w) {
                    ws.name.clone_from(name);
                }
                self.changed("workspace");
                Ok(())
            }
            C::PromoteWindow(d) => self.cmd_promote_window(*d),
            C::CycleStackIndex(c) => self.with_focused_container(|container, _| container.cycle_focused_position(*c)),
            C::NamedWorkspaceLayout(name, layout) => {
                let (mi, wi) = self.named_workspace(name)?;
                self.set_layout(mi, wi, layout.clone())
            }
            C::NamedWorkspacePadding(name, px) | C::NamedWorkspaceContainerPadding(name, px) => {
                let (mi, wi) = self.named_workspace(name)?;
                let container = matches!(cmd, C::NamedWorkspaceContainerPadding(..));
                if let Some(ws) = self.ws_mut(mi, wi) {
                    let slot = if container { &mut ws.container_padding } else { &mut ws.workspace_padding };
                    *slot = Some((*px).clamp(0, 500));
                }
                self.invalidate_workspace(mi, wi);
                self.changed("layout");
                Ok(())
            }
            C::NamedWorkspaceTiling(name, on) => {
                let (mi, wi) = self.named_workspace(name)?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.tiling = *on;
                }
                self.invalidate_workspace(mi, wi);
                self.changed("layout");
                Ok(())
            }
            C::MonitorWorkAreaOffset(mi, sides) => {
                let m = self.monitors.get_mut(*mi).ok_or(CommandError::NoSuchMonitor(*mi))?;
                m.work_area_offset = *sides;
                self.applied.clear();
                self.changed("layout");
                Ok(())
            }
            C::ContainerPadding(m, w, px) | C::WorkspacePadding(m, w, px) => {
                self.check_workspace(*m, *w)?;
                let container = matches!(cmd, C::ContainerPadding(..));
                if let Some(ws) = self.ws_mut(*m, *w) {
                    let slot = if container { &mut ws.container_padding } else { &mut ws.workspace_padding };
                    *slot = Some((*px).clamp(0, 500));
                }
                self.invalidate_workspace(*m, *w);
                self.changed("layout");
                Ok(())
            }
            C::ToggleLock => {
                let Focused::Tiled { mi, wi, ci, .. } = self.focused()? else {
                    return Err(CommandError::Invalid("only tiled containers can be locked".into()));
                };
                if let Some(c) = self.ws_mut(mi, wi).and_then(|ws| ws.container_mut(ci)) {
                    c.locked = !c.locked;
                }
                self.changed("lock");
                Ok(())
            }
            C::ToggleWorkspaceLayer => {
                let (mi, wi) = self.focused_ws_index()?;
                let history = self.focus_history.clone();
                if let Some(ws) = self.ws_mut(mi, wi) {
                    if ws.focused_floating.is_some() {
                        ws.focused_floating = None;
                    } else {
                        // The most recently focused floating window, else the first one.
                        let target = history
                            .iter()
                            .copied()
                            .find(|w| ws.floating.iter().any(|f| f.id == *w))
                            .or_else(|| ws.floating.first().map(|f| f.id));
                        ws.focused_floating = target;
                    }
                }
                self.request_focus(None, true);
                self.changed("focus");
                Ok(())
            }
            C::SwapWorkspacesWithMonitor(i) => self.cmd_swap_workspaces(*i),
            C::ChangeLayout(l) => {
                let (mi, wi) = self.focused_ws_index()?;
                self.set_layout(mi, wi, l.clone())
            }
            C::CycleLayout(c) => {
                let (mi, wi) = self.focused_ws_index()?;
                let list: Vec<Layout> = if self.settings.layout.cycle.is_empty() {
                    Layout::BUILTIN.to_vec()
                } else {
                    self.settings.layout.cycle.clone()
                };
                let current = self.monitors[mi].workspaces[wi].effective_layout().clone();
                let idx = list.iter().position(|l| *l == current).map_or(0, |i| c.apply(i, list.len()));
                let next = list.get(idx).cloned().unwrap_or_default();
                self.set_layout(mi, wi, next)
            }
            C::FlipLayout(axis) => {
                let (mi, wi) = self.focused_ws_index()?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.flip.toggle(*axis);
                }
                self.changed("layout");
                Ok(())
            }
            C::WorkspaceLayout(m, w, l) => {
                self.check_workspace(*m, *w)?;
                self.set_layout(*m, *w, l.clone())
            }
            C::AdjustContainerPadding(s, px) | C::AdjustWorkspacePadding(s, px) => {
                let (mi, wi) = self.focused_ws_index()?;
                let container = matches!(cmd, C::AdjustContainerPadding(..));
                let defaults = (self.settings.layout.container_padding, self.settings.layout.workspace_padding);
                if let Some(ws) = self.ws_mut(mi, wi) {
                    let slot = if container { &mut ws.container_padding } else { &mut ws.workspace_padding };
                    let base = slot.unwrap_or(if container { defaults.0 } else { defaults.1 });
                    *slot = Some(base.saturating_add(s.sign() * px).clamp(0, 500));
                }
                self.changed("layout");
                Ok(())
            }
            C::SendToScratchpad => {
                let w = self.focused()?.window();
                self.detach_for_move(w);
                if let Some(m) = self.windows.get_mut(&w) {
                    m.origin = None;
                }
                self.scratchpad.push(w);
                self.request_focus(None, false);
                self.changed("scratchpad");
                Ok(())
            }
            C::ToggleScratchpad => {
                self.cmd_toggle_scratchpad();
                Ok(())
            }
            C::FocusApp(exe) => self.cmd_focus_app(exe),
            C::FocusWindow(w) => self.cmd_focus_window(*w),
            // Handled above.
            C::TogglePause
            | C::ToggleFloatOverride
            | C::ToggleTitleBars
            | C::AddRule { .. }
            | C::ClearWorkspaceRules(..)
            | C::ClearAllWorkspaceRules
            | C::GlobalWorkAreaOffset(_)
            | C::ToggleFocusFollowsMouse
            | C::ToggleMouseFollowsFocus
            | C::ToggleCrossMonitorMoveBehaviour
            | C::Exec(_)
            | C::Retile
            | C::ResizeDelta(_)
            | C::FocusFollowsMouse(_)
            | C::MouseFollowsFocus(_)
            | C::CrossMonitorMoveBehaviour(_)
            | C::ToggleWindowContainerBehaviour
            | C::FocusMonitorAtCursor
            | C::ReloadConfiguration
            | C::Stop
            | C::QuickSave
            | C::QuickLoad
            | C::Save(_)
            | C::Load(_)
            | C::ShowDesktopIcons
            | C::HideDesktopIcons
            | C::ToggleDesktopIcons => Ok(()),
        }
    }

    // ----------------------------------------------------------------------------------------
    // Helpers
    // ----------------------------------------------------------------------------------------

    fn ws_mut(&mut self, mi: usize, wi: usize) -> Option<&mut Workspace> {
        self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi))
    }

    fn focused_ws_index(&self) -> Result<(usize, usize), CommandError> {
        let m = self.monitors.get(self.focused_monitor).ok_or(CommandError::NoMonitors)?;
        Ok((self.focused_monitor, m.focused_workspace))
    }

    fn cmd_add_rule(&mut self, rule: &RuntimeRule, field: RuleField, id: &str) -> Result<(), CommandError> {
        use crate::rules::{Enforce, Matcher, Pattern, Rule, RuleAction, RuleOption};
        let matcher = match field {
            RuleField::Exe | RuleField::Path => Matcher::Equals(id.to_owned()),
            // komorebi's legacy matching for classes and titles: prefix or suffix.
            RuleField::Class | RuleField::Title => {
                let escaped = regex::escape(id);
                Matcher::Pattern(Pattern { regex: Some(format!("^{escaped}|{escaped}$")), ..Pattern::default() })
            }
        };
        let mut new = Rule {
            name: Some(format!("runtime: {}", Command::AddRule { rule: rule.clone(), field, id: id.to_owned() })),
            ..Rule::default()
        };
        match field {
            RuleField::Exe => new.exe = Some(matcher),
            RuleField::Class => new.class = Some(matcher),
            RuleField::Title => new.title = Some(matcher),
            RuleField::Path => new.path = Some(matcher),
        }
        match rule {
            RuntimeRule::Float => new.action = Some(RuleAction::Float),
            RuntimeRule::Manage => new.action = Some(RuleAction::Manage),
            RuntimeRule::Ignore => new.action = Some(RuleAction::Ignore),
            RuntimeRule::Layered => new.options.push(RuleOption::Layered),
            RuntimeRule::Tray => new.options.push(RuleOption::TrayAndMultiWindow),
            RuntimeRule::Workspace { monitor, workspace, initial } => {
                self.check_workspace(*monitor, *workspace)?;
                new.monitor = Some(MonitorRef::Index(*monitor));
                new.workspace = Some(WorkspaceRef::Index(*workspace));
                new.enforce = if *initial { Enforce::Initial } else { Enforce::Always };
            }
            RuntimeRule::NamedWorkspace { name, initial } => {
                self.named_workspace(name)?;
                new.workspace = Some(WorkspaceRef::Name(name.clone()));
                new.enforce = if *initial { Enforce::Initial } else { Enforce::Always };
            }
        }
        let enforce = matches!(
            rule,
            RuntimeRule::Workspace { initial: false, .. } | RuntimeRule::NamedWorkspace { initial: false, .. }
        );
        // Startup scripts add hundreds of rules one by one: only the new rule is compiled, and
        // only it is evaluated on top of each window's current outcome.
        let start = self.rules.len();
        self.rules.push(&new).map_err(|e| CommandError::Invalid(e.to_string()))?;
        self.runtime_rules.push(new);
        self.kept_noted.clear();
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for w in &ids {
            if let Some(m) = self.windows.get_mut(w) {
                let current = std::mem::take(&mut m.rule);
                m.rule = self.rules.evaluate_from(&m.info, start, current);
            }
        }
        if enforce {
            for w in ids {
                self.enforce_rules(w);
            }
        }
        self.changed("settings");
        Ok(())
    }

    fn retain_runtime_rules(&mut self, keep: impl Fn(&crate::rules::Rule) -> bool) -> Result<(), CommandError> {
        let runtime = self.runtime_rules.iter().filter(|r| keep(r)).cloned().collect();
        self.set_runtime_rules(runtime, false)
    }

    /// Replaces the runtime rules and re-evaluates managed windows. Rules decide how windows are
    /// managed when they appear; enforced workspace rules also move existing windows.
    fn set_runtime_rules(&mut self, runtime: Vec<crate::rules::Rule>, enforce: bool) -> Result<(), CommandError> {
        let rules = super::compile_rules(&self.community, &self.settings.rules, &runtime)
            .map_err(|e| CommandError::Invalid(e.to_string()))?;
        self.runtime_rules = runtime;
        self.rules = rules;
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for w in &ids {
            if let Some(m) = self.windows.get_mut(w) {
                m.rule = self.rules.evaluate(&m.info);
            }
        }
        if enforce {
            for w in ids {
                self.enforce_rules(w);
            }
        }
        self.changed("settings");
        Ok(())
    }

    fn check_workspace(&self, mi: usize, wi: usize) -> Result<(), CommandError> {
        let m = self.monitors.get(mi).ok_or(CommandError::NoSuchMonitor(mi))?;
        if wi < m.workspaces.len() { Ok(()) } else { Err(CommandError::NoSuchWorkspace { monitor: mi, workspace: wi }) }
    }

    fn named_workspace(&self, name: &str) -> Result<(usize, usize), CommandError> {
        // Prefer the focused monitor, then the others in order.
        let order = std::iter::once(self.focused_monitor)
            .chain((0..self.monitors.len()).filter(|i| *i != self.focused_monitor));
        for mi in order {
            if let Some(wi) = self.monitors.get(mi).and_then(|m| m.workspace_by_name(name)) {
                return Ok((mi, wi));
            }
        }
        Err(CommandError::NoSuchNamedWorkspace(name.to_owned()))
    }

    /// Refuses window commands while an unmanaged window (a dialog, a popup) has the focus, so
    /// that e.g. `close` cannot close the window behind a modal dialog.
    fn check_operation_target(&self) -> Result<(), CommandError> {
        if self.settings.general.unmanaged_window_operation == UnmanagedWindowOperation::Op {
            return Ok(());
        }
        match &self.foreground {
            Some(fg) if fg.flags.visible && !fg.flags.minimized && !self.windows.contains_key(&fg.id) => {
                Err(CommandError::UnmanagedForeground)
            }
            _ => Ok(()),
        }
    }

    /// Neighbouring container in a direction. In the scrolling layout left/right step through the
    /// container order (off-screen columns have no rectangle and are scrolled into view).
    fn directional_neighbor(
        &self,
        mi: usize,
        wi: usize,
        ci: Option<usize>,
        origin: Rect,
        rects: &[Option<Rect>],
        dir: Direction,
    ) -> Option<usize> {
        if let (Some(ci), Some(ws)) = (ci, self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)))
            && ws.tiling
            && !ws.monocle
            && *ws.effective_layout() == Layout::Scrolling
        {
            let n = ws.containers().len();
            return match dir.flipped(ws.flip.horizontal, ws.flip.vertical) {
                Direction::Left => ci.checked_sub(1),
                Direction::Right => (ci + 1 < n).then_some(ci + 1),
                Direction::Up | Direction::Down => None,
            };
        }
        find_neighbor(rects, origin, ci, dir)
    }

    fn focused(&self) -> Result<Focused, CommandError> {
        let w = self.focused_window().ok_or(CommandError::NoFocusedWindow)?;
        Ok(match self.locate(w) {
            Some(Location::Tiled { monitor, workspace, container, .. }) => {
                Focused::Tiled { mi: monitor, wi: workspace, ci: container, w }
            }
            Some(Location::Floating { .. }) => Focused::Floating { w },
            Some(Location::Sticky(_) | Location::Scratchpad(_)) => Focused::Outside { w },
            None => return Err(CommandError::NoFocusedWindow),
        })
    }

    fn with_focused_container(&mut self, f: impl FnOnce(&mut Container, &mut Workspace)) -> Result<(), CommandError> {
        let Focused::Tiled { mi, wi, ci, .. } = self.focused()? else { return Err(CommandError::NoFocusedWindow) };
        let ws = self.ws_mut(mi, wi).ok_or(CommandError::NoFocusedWindow)?;
        let mut container = ws.container_mut(ci).cloned().ok_or(CommandError::NoFocusedWindow)?;
        f(&mut container, ws);
        if let Some(c) = ws.container_mut(ci) {
            *c = container;
        }
        self.request_focus(None, false);
        self.changed("focus");
        Ok(())
    }

    fn set_layout(&mut self, mi: usize, wi: usize, layout: Layout) -> Result<(), CommandError> {
        if let Layout::Custom(name) = &layout
            && !self.settings.layouts.contains_key(name)
        {
            return Err(CommandError::UnknownLayout(name.clone()));
        }
        if let Some(ws) = self.ws_mut(mi, wi) {
            ws.layout = layout;
            ws.layout_overridden = true;
            ws.params.scroll_offset = 0;
        }
        self.changed("layout");
        Ok(())
    }

    fn origin_rect(&self, focused: Focused, rects: &[Option<Rect>]) -> Rect {
        match focused {
            Focused::Tiled { ci, w, .. } => {
                rects.get(ci).copied().flatten().or_else(|| self.window_rect(w)).unwrap_or_default()
            }
            Focused::Floating { w } | Focused::Outside { w } => self.window_rect(w).unwrap_or_default(),
        }
    }

    fn focus_workspace(&mut self, mi: usize, wi: usize, move_cursor: bool) -> Result<(), CommandError> {
        self.check_workspace(mi, wi)?;
        let mut target = wi;
        if self.monitors[mi].focused_workspace == wi && mi == self.focused_monitor {
            match self.monitors[mi].last_focused_workspace {
                Some(last)
                    if self.settings.general.workspace_back_and_forth && last < self.monitors[mi].workspaces.len() =>
                {
                    target = last;
                }
                _ => return Ok(()),
            }
        }
        self.switch_workspace_raw(mi, target);
        if self.focused_monitor != mi {
            self.focused_monitor = mi;
            self.changed("focus");
        }
        self.request_focus(None, move_cursor);
        Ok(())
    }

    fn focus_monitor(&mut self, i: usize) -> Result<(), CommandError> {
        if i >= self.monitors.len() {
            return Err(CommandError::NoSuchMonitor(i));
        }
        self.focused_monitor = i;
        self.request_focus(None, true);
        self.changed("focus");
        Ok(())
    }

    // ----------------------------------------------------------------------------------------
    // Focus and movement
    // ----------------------------------------------------------------------------------------

    fn cmd_focus(&mut self, dir: Direction) -> Result<(), CommandError> {
        let (mi, wi) = self.focused_ws_index()?;
        let rects = self.arrange_workspace(mi, wi);
        let focused = self.focused().ok();
        let (origin, exclude) = match focused {
            Some(f @ Focused::Tiled { ci, .. }) => (self.origin_rect(f, &rects), Some(ci)),
            Some(f) => (self.origin_rect(f, &rects), None),
            None => (self.monitor_area(mi), None),
        };
        if focused.is_some()
            && let Some(t) = self.directional_neighbor(mi, wi, exclude, origin, &rects, dir)
        {
            if let Some(ws) = self.ws_mut(mi, wi) {
                ws.set_focused(t);
            }
            self.request_focus(None, true);
            self.changed("focus");
            return Ok(());
        }
        self.focus_monitor_in_direction(mi, origin, dir);
        Ok(())
    }

    fn monitor_neighbor(&self, mi: usize, dir: Direction) -> Option<usize> {
        let rects: Vec<Option<Rect>> = self.monitors.iter().map(|m| Some(m.info.rect)).collect();
        find_neighbor(&rects, self.monitors.get(mi)?.info.rect, Some(mi), dir)
    }

    fn focus_monitor_in_direction(&mut self, mi: usize, origin: Rect, dir: Direction) {
        let Some(tm) = self.monitor_neighbor(mi, dir) else { return };
        let twi = self.monitors[tm].focused_workspace;
        let rects = self.arrange_workspace(tm, twi);
        let target = find_neighbor(&rects, origin, None, dir);
        if let Some(ws) = self.ws_mut(tm, twi) {
            match target {
                Some(t) => ws.set_focused(t),
                None => {
                    if ws.containers().is_empty() {
                        ws.focused_floating = ws.floating.first().map(|f| f.id);
                    }
                }
            }
        }
        self.focused_monitor = tm;
        self.request_focus(None, true);
        self.changed("focus");
    }

    fn cmd_move(&mut self, dir: Direction) -> Result<(), CommandError> {
        let focused = self.focused()?;
        let Focused::Tiled { mi, wi, ci, w } = focused else {
            return self.nudge_floating(focused.window(), dir);
        };
        let rects = self.arrange_workspace(mi, wi);
        let origin = self.origin_rect(focused, &rects);
        if let Some(t) = self.directional_neighbor(mi, wi, Some(ci), origin, &rects, dir) {
            if let Some(ws) = self.ws_mut(mi, wi) {
                ws.swap_containers(ci, t);
                ws.set_focused(t);
            }
            self.request_focus(Some(w), true);
            self.changed("window-moved");
            return Ok(());
        }
        let behaviour = self.cross_monitor_move;
        if behaviour == CrossMonitorMove::NoOp {
            return Ok(());
        }
        let Some(tm) = self.monitor_neighbor(mi, dir) else { return Ok(()) };
        let twi = self.monitors[tm].focused_workspace;
        let trects = self.arrange_workspace(tm, twi);
        let near = find_neighbor(&trects, origin, None, dir);
        let Some(container) = self.take_container(mi, wi, ci) else { return Ok(()) };
        self.clear_origin(&container);
        match (behaviour, near) {
            (CrossMonitorMove::Swap, Some(t)) => {
                let other = self.take_container(tm, twi, t);
                if let Some(ws) = self.ws_mut(tm, twi) {
                    let at = ws.insert_container(t, container);
                    ws.set_focused(at);
                }
                if let Some(other) = other
                    && let Some(ws) = self.ws_mut(mi, wi)
                {
                    ws.insert_container(ci, other);
                }
            }
            _ => {
                let index = match (near, dir) {
                    (Some(t), Direction::Right | Direction::Down) => t,
                    (Some(t), Direction::Left | Direction::Up) => t + 1,
                    (None, _) => trects.len(),
                };
                if let Some(ws) = self.ws_mut(tm, twi) {
                    let at = ws.insert_container(index, container);
                    ws.set_focused(at);
                }
            }
        }
        self.focused_monitor = tm;
        self.request_focus(Some(w), true);
        self.changed("window-moved");
        Ok(())
    }

    fn nudge_floating(&mut self, w: WindowId, dir: Direction) -> Result<(), CommandError> {
        let Some(rect) = self.window_rect(w) else { return Ok(()) };
        let mi = self.monitor_for_rect(&rect).unwrap_or(self.focused_monitor);
        let d = scale_i32(self.resize_delta, self.scale_for(mi));
        let moved = match dir {
            Direction::Left => Rect { x: rect.x.saturating_sub(d), ..rect },
            Direction::Right => Rect { x: rect.x.saturating_add(d), ..rect },
            Direction::Up => Rect { y: rect.y.saturating_sub(d), ..rect },
            Direction::Down => Rect { y: rect.y.saturating_add(d), ..rect },
        };
        self.queue_position(w, moved);
        Ok(())
    }

    fn clear_origin(&mut self, c: &Container) {
        for w in c.windows() {
            if let Some(m) = self.windows.get_mut(w) {
                m.origin = None;
            }
        }
    }

    fn cmd_stack(&mut self, dir: Direction) -> Result<(), CommandError> {
        let focused = self.focused()?;
        let Focused::Tiled { mi, wi, ci, w } = focused else { return Ok(()) };
        let rects = self.arrange_workspace(mi, wi);
        let origin = self.origin_rect(focused, &rects);
        let Some(mut target) = self.directional_neighbor(mi, wi, Some(ci), origin, &rects, dir) else { return Ok(()) };
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        let emptied = ws.container_mut(ci).is_some_and(|c| {
            c.remove(w);
            c.is_empty()
        });
        if emptied {
            ws.remove_container(ci);
            if ci < target {
                target -= 1;
            }
        }
        if let Some(c) = ws.container_mut(target) {
            c.push(w);
        }
        ws.set_focused(target);
        self.request_focus(Some(w), false);
        self.changed("stack");
        Ok(())
    }

    fn cmd_unstack(&mut self) -> Result<(), CommandError> {
        let Focused::Tiled { mi, wi, ci, w } = self.focused()? else { return Ok(()) };
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        if ws.containers().get(ci).is_none_or(|c| c.len() < 2) {
            return Ok(());
        }
        if let Some(c) = ws.container_mut(ci) {
            c.remove(w);
        }
        let at = ws.insert_container(ci + 1, Container::new(w));
        ws.set_focused(at);
        self.request_focus(Some(w), false);
        self.changed("stack");
        Ok(())
    }

    fn cmd_stack_all(&mut self) -> Result<(), CommandError> {
        let (mi, wi) = self.focused_ws_index()?;
        let focus = self.focused_window();
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        if ws.containers().len() < 2 {
            return Ok(());
        }
        let mut all = Vec::new();
        while let Some(mut c) = ws.remove_container(0) {
            all.extend(c.drain());
        }
        let idx = focus.and_then(|f| all.iter().position(|x| *x == f)).unwrap_or(0);
        if let Some(c) = Container::from_windows(all, idx) {
            ws.insert_container(0, c);
            ws.set_focused(0);
        }
        ws.monocle = false;
        self.request_focus(None, false);
        self.changed("stack");
        Ok(())
    }

    fn cmd_unstack_all(&mut self) -> Result<(), CommandError> {
        let Focused::Tiled { mi, wi, ci, w } = self.focused()? else { return Ok(()) };
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        let Some(mut c) = ws.remove_container(ci) else { return Ok(()) };
        let windows = c.drain();
        let mut focus_at = ci;
        for (offset, x) in windows.into_iter().enumerate() {
            let at = ws.insert_container(ci + offset, Container::new(x));
            if x == w {
                focus_at = at;
            }
        }
        ws.set_focused(focus_at);
        self.request_focus(Some(w), false);
        self.changed("stack");
        Ok(())
    }

    fn cmd_cycle_focus(&mut self, c: Cycle) -> Result<(), CommandError> {
        let (mi, wi) = self.focused_ws_index()?;
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        let n = ws.containers().len();
        if n == 0 {
            return Ok(());
        }
        let next = if ws.focused_floating.is_some() { ws.focused_index() } else { c.apply(ws.focused_index(), n) };
        ws.set_focused(next);
        self.request_focus(None, true);
        self.changed("focus");
        Ok(())
    }

    fn cmd_cycle_move(&mut self, c: Cycle) -> Result<(), CommandError> {
        let Focused::Tiled { mi, wi, ci, w } = self.focused()? else { return Ok(()) };
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        let n = ws.containers().len();
        let t = c.apply(ci, n);
        if ws.swap_containers(ci, t) {
            ws.set_focused(t);
            self.request_focus(Some(w), true);
            self.changed("window-moved");
        }
        Ok(())
    }

    fn cmd_promote(&mut self) -> Result<(), CommandError> {
        let Focused::Tiled { mi, wi, ci, w } = self.focused()? else { return Ok(()) };
        if ci == 0 {
            return Ok(());
        }
        let Some(c) = self.take_container(mi, wi, ci) else { return Ok(()) };
        if let Some(ws) = self.ws_mut(mi, wi) {
            ws.insert_container(0, c);
            ws.set_focused(0);
        }
        self.request_focus(Some(w), true);
        self.changed("window-moved");
        Ok(())
    }

    fn cmd_promote_window(&mut self, dir: Direction) -> Result<(), CommandError> {
        let focused = self.focused()?;
        let Focused::Tiled { mi, wi, ci, .. } = focused else { return Err(CommandError::NoFocusedWindow) };
        let rects = self.arrange_workspace(mi, wi);
        let origin = self.origin_rect(focused, &rects);
        let target = self
            .directional_neighbor(mi, wi, Some(ci), origin, &rects, dir)
            .ok_or_else(|| CommandError::Invalid(format!("there is no container {dir} of the focused one")))?;
        let Some(c) = self.take_container(mi, wi, target) else { return Ok(()) };
        let w = c.focused_window();
        if let Some(ws) = self.ws_mut(mi, wi) {
            ws.insert_container(0, c);
            ws.set_focused(0);
        }
        self.request_focus(Some(w), true);
        self.changed("window-moved");
        Ok(())
    }

    fn cmd_resize(&mut self, edges: &[(Direction, i32)]) -> Result<(), CommandError> {
        let focused = self.focused()?;
        let Focused::Tiled { mi, wi, ci, .. } = focused else {
            return self.resize_floating(focused.window(), edges);
        };
        let (area, _) = self.workspace_geometry(mi, wi);
        let delta = scale_i32(self.resize_delta, self.scale_for(mi));
        let custom = self.custom_layout_for(mi, wi);
        let columns = self.settings.layout.scrolling_columns;
        let per_edge = if edges.len() > 1 { (delta / 2).max(1) } else { delta };
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        if ws.monocle || !ws.tiling {
            return Ok(());
        }
        let layout = ws.effective_layout().clone();
        let mut changed = false;
        for (edge, sign) in edges {
            let snapshot = ws.params.clone();
            let ctx = LayoutContext {
                layout: &layout,
                custom: custom.as_ref(),
                area,
                count: ws.containers().len(),
                params: &snapshot,
                flip: ws.flip,
                scrolling_columns: columns,
            };
            changed |= resize(&ctx, &mut ws.params, ci, *edge, sign * per_edge);
        }
        if changed {
            self.changed("resize");
        }
        Ok(())
    }

    fn resize_floating(&mut self, w: WindowId, edges: &[(Direction, i32)]) -> Result<(), CommandError> {
        let Some(mut r) = self.window_rect(w) else { return Ok(()) };
        let mi = self.monitor_for_rect(&r).unwrap_or(self.focused_monitor);
        let d = scale_i32(self.resize_delta, self.scale_for(mi));
        let per_edge = if edges.len() > 1 { (d / 2).max(1) } else { d };
        for (edge, sign) in edges {
            let amount = sign * per_edge;
            match edge {
                Direction::Left => {
                    r.x = r.x.saturating_sub(amount);
                    r.width = r.width.saturating_add(amount);
                }
                Direction::Right => r.width = r.width.saturating_add(amount),
                Direction::Up => {
                    r.y = r.y.saturating_sub(amount);
                    r.height = r.height.saturating_add(amount);
                }
                Direction::Down => r.height = r.height.saturating_add(amount),
            }
        }
        r.width = r.width.max(100);
        r.height = r.height.max(60);
        self.queue_position(w, r);
        Ok(())
    }

    // ----------------------------------------------------------------------------------------
    // Window state
    // ----------------------------------------------------------------------------------------

    fn cmd_toggle_float(&mut self) -> Result<(), CommandError> {
        match self.focused()? {
            Focused::Tiled { mi, wi, w, .. } => {
                self.float_tiled(w, mi, wi);
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.focused_floating = Some(w);
                }
            }
            Focused::Floating { w } => {
                let Some(Location::Floating { monitor, workspace, .. }) = self.locate(w) else { return Ok(()) };
                self.detach_for_move(w);
                if let Some(ws) = self.ws_mut(monitor, workspace) {
                    let index = if ws.containers().is_empty() { 0 } else { ws.focused_index() + 1 };
                    let at = ws.insert_container(index, Container::new(w));
                    ws.set_focused(at);
                }
            }
            Focused::Outside { .. } => return Ok(()),
        }
        self.request_focus(None, false);
        self.changed("float");
        Ok(())
    }

    /// Takes a tiled window out of the layout: it floats on its workspace, centred, at its size
    /// (at least 200 × 150, at most four fifths of the work area).
    pub(super) fn float_tiled(&mut self, w: WindowId, mi: usize, wi: usize) {
        let current = self.window_rect(w).unwrap_or_default();
        let area = self.monitor_area(mi);
        let width = current.width.clamp(200, (area.width * 4 / 5).max(200));
        let height = current.height.clamp(150, (area.height * 4 / 5).max(150));
        let rect = area.centered(width, height);
        self.detach_for_move(w);
        self.applied.remove(&w);
        if let Some(ws) = self.ws_mut(mi, wi) {
            ws.floating.push(FloatingWindow { id: w, pending_rect: Some(rect) });
        }
    }

    fn cmd_toggle_maximize(&mut self) -> Result<(), CommandError> {
        let w = self.focused()?.window();
        let Some((mi, wi)) = self.locate(w).and_then(|l| l.workspace()) else { return Ok(()) };
        let Some(ws) = self.ws_mut(mi, wi) else { return Ok(()) };
        if ws.maximized == Some(w) {
            ws.maximized = None;
            self.restore_native(w);
        } else {
            let previous = ws.maximized.replace(w);
            if let Some(p) = previous {
                self.restore_native(p);
            }
            self.unmaximizing.remove(&w);
            self.effects.push(Effect::Maximize(w));
        }
        self.changed("maximize");
        Ok(())
    }

    fn cmd_toggle_sticky(&mut self) -> Result<(), CommandError> {
        let w = self.focused()?.window();
        match self.locate(w) {
            Some(Location::Sticky(i)) => {
                self.sticky.remove(i);
                let (mi, wi) = self.focused_ws_index()?;
                if let Some(ws) = self.ws_mut(mi, wi) {
                    ws.floating.push(FloatingWindow { id: w, pending_rect: None });
                    ws.focused_floating = Some(w);
                }
            }
            Some(Location::Tiled { monitor, .. }) => {
                let area = self.monitor_area(monitor);
                let current = self.window_rect(w).unwrap_or_default();
                let rect =
                    area.centered(current.width.min(area.width * 3 / 5), current.height.min(area.height * 3 / 5));
                self.detach_for_move(w);
                self.applied.remove(&w);
                self.sticky.push(w);
                self.queue_position(w, rect);
            }
            Some(Location::Floating { .. } | Location::Scratchpad(_)) => {
                self.detach_for_move(w);
                self.sticky.push(w);
            }
            None => return Err(CommandError::NoFocusedWindow),
        }
        self.request_focus(Some(w), false);
        self.changed("sticky");
        Ok(())
    }

    fn cmd_manage(&mut self) -> Result<(), CommandError> {
        let info = self.foreground.clone().ok_or(CommandError::NoFocusedWindow)?;
        let w = info.id;
        if info.flags.minimized || !info.flags.visible {
            return Err(CommandError::Invalid("the foreground window is minimized or hidden".into()));
        }
        if let Some(Location::Floating { monitor, workspace, .. }) = self.locate(w) {
            self.detach_for_move(w);
            if let Some(ws) = self.ws_mut(monitor, workspace) {
                let at = ws.insert_container(ws.containers().len(), Container::new(w));
                ws.set_focused(at);
            }
            self.changed("window-managed");
            return Ok(());
        }
        if self.windows.contains_key(&w) {
            return Ok(());
        }
        let never = crate::rules::never_managed(&info);
        if self.try_manage(info, true) {
            self.focus_location_of(w);
            Ok(())
        } else if let Some(reason) = never {
            Err(CommandError::Invalid(format!("the foreground window is never managed: {reason}")))
        } else {
            Err(CommandError::Invalid("the foreground window cannot be managed (system or elevated window)".into()))
        }
    }

    // ----------------------------------------------------------------------------------------
    // Workspaces and monitors
    // ----------------------------------------------------------------------------------------

    fn transfer_focused(&mut self, tm: usize, tw: usize, follow: bool) -> Result<(), CommandError> {
        self.check_workspace(tm, tw)?;
        let focused = self.focused()?;
        let w = focused.window();
        let source = self.locate(w).ok_or(CommandError::NoFocusedWindow)?;
        if source.workspace() == Some((tm, tw)) {
            return Ok(());
        }
        let source_monitor = source.workspace().map_or(self.focused_monitor, |(m, _)| m);
        let item = match source {
            Location::Tiled { monitor, workspace, container, .. } => {
                let c = self.take_container(monitor, workspace, container).ok_or(CommandError::NoFocusedWindow)?;
                self.clear_origin(&c);
                Item::Container(c)
            }
            Location::Floating { .. } | Location::Sticky(_) | Location::Scratchpad(_) => {
                self.detach_for_move(w);
                if let Some(m) = self.windows.get_mut(&w) {
                    m.origin = None;
                }
                Item::Floating(w)
            }
        };
        let floating_rect = if source_monitor == tm {
            None
        } else {
            let area = self.monitor_area(tm);
            self.window_rect(w).map(|r| area.centered(r.width, r.height))
        };
        let position = self.settings.general.new_window_position;
        if let Some(ws) = self.ws_mut(tm, tw) {
            match item {
                Item::Container(c) => {
                    let len = ws.containers().len();
                    let index = match position {
                        crate::settings::InsertPosition::Start => 0,
                        crate::settings::InsertPosition::AfterFocused if len > 0 => ws.focused_index() + 1,
                        _ => len,
                    };
                    let at = ws.insert_container(index, c);
                    if follow || len == 0 {
                        ws.set_focused(at);
                    }
                }
                Item::Floating(w) => {
                    ws.floating.push(FloatingWindow { id: w, pending_rect: floating_rect });
                    if follow {
                        ws.focused_floating = Some(w);
                    }
                }
            }
        }
        if follow {
            self.switch_workspace_raw(tm, tw);
            let cursor = tm != self.focused_monitor;
            self.focused_monitor = tm;
            self.request_focus(Some(w), cursor);
        } else {
            self.request_focus(None, false);
        }
        self.changed("window-moved");
        Ok(())
    }

    fn cmd_move_workspace_to_monitor(&mut self, target: usize) -> Result<(), CommandError> {
        let src = self.focused_monitor;
        if target >= self.monitors.len() {
            return Err(CommandError::NoSuchMonitor(target));
        }
        if target == src {
            return Ok(());
        }
        let default_layout = self.settings.layout.default.clone();
        let m = &mut self.monitors[src];
        let wi = m.focused_workspace;
        let mut ws = m.workspaces.remove(wi);
        if m.workspaces.is_empty() {
            let name = m.unique_workspace_name(&format!("{}", wi + 1), None);
            m.workspaces.push(Workspace::new(name, default_layout));
        }
        m.focused_workspace = wi.min(m.workspaces.len() - 1);
        m.last_focused_workspace = None;
        let t = &mut self.monitors[target];
        ws.name = t.unique_workspace_name(&ws.name, None);
        t.workspaces.push(ws);
        t.last_focused_workspace = Some(t.focused_workspace);
        t.focused_workspace = t.workspaces.len() - 1;
        self.focused_monitor = target;
        self.request_focus(None, true);
        self.changed("workspace");
        Ok(())
    }

    fn cmd_swap_workspaces(&mut self, target: usize) -> Result<(), CommandError> {
        let src = self.focused_monitor;
        if target >= self.monitors.len() {
            return Err(CommandError::NoSuchMonitor(target));
        }
        if target == src {
            return Ok(());
        }
        let (a, b) = if src < target { (src, target) } else { (target, src) };
        let (left, right) = self.monitors.split_at_mut(b);
        let (ma, mb) = (&mut left[a], &mut right[0]);
        let (wa, wb) = (ma.focused_workspace, mb.focused_workspace);
        std::mem::swap(&mut ma.workspaces[wa], &mut mb.workspaces[wb]);
        // Names stay unique per monitor.
        ma.workspaces[wa].name = ma.unique_workspace_name(&ma.workspaces[wa].name, Some(wa));
        mb.workspaces[wb].name = mb.unique_workspace_name(&mb.workspaces[wb].name, Some(wb));
        self.request_focus(None, false);
        self.changed("workspace");
        Ok(())
    }

    fn cmd_toggle_scratchpad(&mut self) {
        if let Some(v) = self.scratchpad_visible {
            let fg = self.foreground.as_ref().map(|f| f.id);
            if fg == Some(v) {
                self.set_scratchpad_visible(None);
                if let Some(i) = self.scratchpad.iter().position(|x| *x == v) {
                    let w = self.scratchpad.remove(i);
                    self.scratchpad.push(w);
                }
                self.request_focus(None, false);
            } else {
                self.request_focus(Some(v), false);
            }
            self.changed("scratchpad");
            return;
        }
        let Some(&w) = self.scratchpad.first() else { return };
        self.show_scratchpad(w);
        self.request_focus(Some(w), false);
        self.changed("scratchpad");
    }

    /// Makes a window of the scratchpad its visible window, on the monitor of
    /// `scratchpad.monitor` (the focused monitor without it, or when there is no such monitor):
    /// with the geometry of its `scratchpad = true` rule, else centred at the size of
    /// `[scratchpad]`.
    pub(super) fn show_scratchpad(&mut self, w: WindowId) {
        let pinned = self.settings.scratchpad.monitor.as_ref();
        let resolved = pinned.and_then(|m| self.resolve_monitor(m));
        // Logged once while the pinned monitor is missing, not at every toggle.
        let missing = pinned.is_some() && resolved.is_none();
        if missing && !self.scratchpad_monitor_missing {
            tracing::warn!(monitor = ?pinned, "scratchpad.monitor names no connected monitor; showing it on the focused one");
        }
        self.scratchpad_monitor_missing = missing;
        let monitor = resolved.unwrap_or(self.focused_monitor);
        let area = self.monitor_area(monitor);
        let rule = self.windows.get(&w).map(|m| &m.rule).filter(|r| r.scratchpad);
        let rect = match rule.and_then(|r| r.geometry.as_ref()) {
            Some(g) => g.resolve(area),
            None => area.centered(
                self.settings.scratchpad.width.resolve(area.width),
                self.settings.scratchpad.height.resolve(area.height),
            ),
        };
        self.set_scratchpad_visible(Some(w));
        self.queue_position(w, rect);
    }

    fn cmd_focus_app(&mut self, exe: &str) -> Result<(), CommandError> {
        let normalize = |s: &str| {
            let l = s.trim().to_lowercase();
            l.strip_suffix(".exe").map(str::to_owned).unwrap_or(l)
        };
        let wanted = normalize(exe);
        let matches = |w: &WindowId| self.windows.get(w).is_some_and(|m| normalize(&m.info.exe) == wanted);
        let target = self
            .focus_history
            .iter()
            .copied()
            .find(|w| matches(w))
            .or_else(|| self.windows.keys().copied().find(|w| matches(w)))
            .ok_or_else(|| CommandError::NoSuchApp(exe.to_owned()))?;
        self.focus_managed(target);
        Ok(())
    }

    fn cmd_focus_window(&mut self, w: WindowId) -> Result<(), CommandError> {
        if !self.windows.contains_key(&w) {
            return Err(CommandError::NoSuchWindow(w));
        }
        self.focus_managed(w);
        Ok(())
    }

    /// Brings a managed window into view and focuses it: restores it when it is minimized,
    /// shows it from the scratchpad, or switches to its workspace.
    fn focus_managed(&mut self, target: WindowId) {
        if self.windows.get(&target).is_some_and(|m| m.minimized.is_some()) {
            self.effects.push(Effect::Restore(target));
            return;
        }
        if self.scratchpad.contains(&target) && self.scratchpad_visible != Some(target) {
            self.show_scratchpad(target);
        }
        self.focus_location_of(target);
        self.request_focus(Some(target), true);
    }

    fn cmd_new_workspace(&mut self, name: &str) -> Result<(), CommandError> {
        let mi = self.focused_monitor;
        let default_layout = self.settings.layout.default.clone();
        let m = &mut self.monitors[mi];
        let name = if name.trim().is_empty() {
            (m.workspaces.len() + 1..)
                .map(|n| n.to_string())
                .find(|n| m.workspace_by_name(n).is_none())
                .unwrap_or_default()
        } else {
            name.trim().to_owned()
        };
        if m.workspace_by_name(&name).is_some() {
            return Err(CommandError::Invalid(format!("monitor {mi} already has a workspace named '{name}'")));
        }
        m.workspaces.push(Workspace::new(name, default_layout));
        let wi = m.workspaces.len() - 1;
        self.switch_workspace_raw(mi, wi);
        self.request_focus(None, false);
        Ok(())
    }

    fn cmd_close_workspace(&mut self) -> Result<(), CommandError> {
        let mi = self.focused_monitor;
        let m = &mut self.monitors[mi];
        if m.workspaces.len() < 2 {
            return Err(CommandError::Invalid("the last workspace of a monitor cannot be closed".into()));
        }
        let wi = m.focused_workspace;
        let target = m.last_focused_workspace.filter(|l| *l != wi && *l < m.workspaces.len()).unwrap_or(if wi == 0 {
            1
        } else {
            wi - 1
        });
        let mut closed = m.workspaces.remove(wi);
        let target = if target > wi { target - 1 } else { target };
        let maximized = closed.maximized.take();
        let (containers, floating) = closed.drain();
        if let Some(ws) = m.workspaces.get_mut(target) {
            for c in containers {
                let len = ws.containers().len();
                ws.insert_container(len, c);
            }
            ws.floating.extend(floating);
        }
        m.focused_workspace = target;
        m.last_focused_workspace = None;
        if let Some(w) = maximized {
            // The window joins a tiled workspace: end its native maximization.
            self.restore_native(w);
        }
        self.request_focus(None, false);
        self.changed("workspace");
        Ok(())
    }

    /// Applies quick-saved layout state (used by the daemon's quick-load).
    pub fn apply_layout_state(&mut self, state: &[WorkspaceLayoutState]) {
        for entry in state {
            if let Some(m) = self.monitors.iter_mut().find(|m| m.info.id == entry.monitor_id)
                && let Some(ws) = m.workspaces.iter_mut().find(|w| w.name == entry.workspace)
            {
                ws.params = entry.params.clone();
                ws.layout = entry.layout.clone();
                ws.layout_overridden = true;
            }
        }
        self.dirty = true;
        self.changed("layout");
    }

    /// Layout state of every workspace (used by the daemon's quick-save).
    #[must_use]
    pub fn layout_state(&self) -> Vec<WorkspaceLayoutState> {
        self.monitors
            .iter()
            .flat_map(|m| {
                m.workspaces.iter().map(|w| WorkspaceLayoutState {
                    monitor_id: m.info.id.clone(),
                    workspace: w.name.clone(),
                    params: w.params.clone(),
                    layout: w.layout.clone(),
                })
            })
            .collect()
    }

    /// Answers `tesserac query <what>`.
    pub fn query(&self, what: &str) -> Result<String, CommandError> {
        let (mi, wi) = self.focused_ws_index().unwrap_or((0, 0));
        let ws = self.monitors.get(mi).and_then(|m| m.workspaces.get(wi));
        Ok(match what {
            "focused-monitor-index" => mi.to_string(),
            "focused-workspace-index" => wi.to_string(),
            "focused-workspace-name" => ws.map(|w| w.name.clone()).unwrap_or_default(),
            "focused-workspace-layout" => ws.map(|w| w.effective_layout().to_string()).unwrap_or_default(),
            "focused-container-index" => ws.map(|w| w.focused_index().to_string()).unwrap_or_default(),
            "focused-window-index" => {
                ws.and_then(Workspace::focused_container).map(|c| c.focused_index().to_string()).unwrap_or_default()
            }
            "focused-window-title" => self
                .focused_window()
                .and_then(|w| self.windows.get(&w))
                .map(|m| m.info.title.clone())
                .unwrap_or_default(),
            "focused-window-exe" => {
                self.focused_window().and_then(|w| self.windows.get(&w)).map(|m| m.info.exe.clone()).unwrap_or_default()
            }
            "monitor-count" => self.monitors.len().to_string(),
            "workspace-count" => self.monitors.get(mi).map_or(0, |m| m.workspaces.len()).to_string(),
            "managed-window-count" => self.windows.len().to_string(),
            "paused" => self.paused.to_string(),
            other => {
                return Err(CommandError::Invalid(format!(
                    "unknown query '{other}' (expected one of: {})",
                    QUERIES.join(", ")
                )));
            }
        })
    }
}

/// Layout state of one workspace, as saved by `quick-save`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceLayoutState {
    /// Device id of the monitor.
    pub monitor_id: String,
    /// Workspace name.
    pub workspace: String,
    /// Layout proportions.
    pub params: LayoutParams,
    /// Layout.
    pub layout: Layout,
}

/// Supported `tesserac query` keys.
pub const QUERIES: &[&str] = &[
    "focused-monitor-index",
    "focused-workspace-index",
    "focused-workspace-name",
    "focused-workspace-layout",
    "focused-container-index",
    "focused-window-index",
    "focused-window-title",
    "focused-window-exe",
    "monitor-count",
    "workspace-count",
    "managed-window-count",
    "paused",
];

//! State snapshots for IPC subscribers and session persistence/restoration.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Container, FloatingWindow, Workspace};
use crate::settings::HidingBehaviour;
use crate::snapshot::{
    ContainerSnapshot, MonitorSnapshot, SessionMinimized, SessionMonitor, SessionPlace, SessionState, SessionWindow,
    StateSnapshot, WindowSnapshot, WorkspaceSnapshot,
};
use crate::window::{WindowId, WindowInfo};

use super::{Detached, ManagedWindow, MinimizedFrom, WindowManager};

impl WindowManager {
    fn window_snapshot(&self, w: WindowId) -> WindowSnapshot {
        match self.windows.get(&w) {
            Some(m) => WindowSnapshot {
                id: w,
                title: m.info.title.clone(),
                exe: m.info.exe.clone(),
                class: m.info.class.clone(),
            },
            None => WindowSnapshot { id: w, title: String::new(), exe: String::new(), class: String::new() },
        }
    }

    /// The complete observable state.
    #[must_use]
    pub fn snapshot(&self) -> StateSnapshot {
        let monitors = self
            .monitors
            .iter()
            .enumerate()
            .map(|(index, m)| MonitorSnapshot {
                index,
                id: m.info.id.clone(),
                name: m.info.name.clone(),
                alias: m.alias.clone(),
                rect: m.info.rect,
                work_area: self.monitor_area(index),
                dpi: m.info.dpi,
                focused_workspace: m.focused_workspace,
                workspaces: m
                    .workspaces
                    .iter()
                    .enumerate()
                    .map(|(wi, ws)| WorkspaceSnapshot {
                        index: wi,
                        name: ws.name.clone(),
                        layout: ws.effective_layout().clone(),
                        monocle: ws.monocle,
                        tiling: ws.tiling,
                        focused_container: ws.focused_index(),
                        containers: ws
                            .containers()
                            .iter()
                            .map(|c| ContainerSnapshot {
                                windows: c.windows().iter().map(|w| self.window_snapshot(*w)).collect(),
                                focused: c.focused_index(),
                            })
                            .collect(),
                        floating: ws.floating.iter().map(|f| self.window_snapshot(f.id)).collect(),
                    })
                    .collect(),
            })
            .collect();
        StateSnapshot {
            paused: self.paused,
            focus_follows_mouse: self.focus_follows_mouse,
            mouse_follows_focus: self.mouse_follows_focus,
            focused_monitor: self.focused_monitor,
            monitors,
            focused_window: self.focused_window().map(|w| self.window_snapshot(w)),
            foreground: self.foreground.as_ref().map(|f| WindowSnapshot {
                id: f.id,
                title: f.title.clone(),
                exe: f.exe.clone(),
                class: f.class.clone(),
            }),
            sticky: self.sticky.iter().map(|w| self.window_snapshot(*w)).collect(),
            scratchpad: self.scratchpad.iter().map(|w| self.window_snapshot(*w)).collect(),
            scratchpad_visible: self.scratchpad_visible.is_some(),
        }
    }

    /// Captures everything needed to restore the arrangement after a restart.
    #[must_use]
    pub fn session(&self) -> SessionState {
        let mut monitors: Vec<SessionMonitor> = self
            .monitors
            .iter()
            .map(|m| SessionMonitor {
                id: m.info.id.clone(),
                focused_workspace: m.focused_workspace,
                workspaces: m.workspaces.iter().map(|ws| self.blueprint_with_parked(ws)).collect(),
            })
            .collect();
        monitors.extend(self.detached.iter().map(|d| d.blueprint.clone()));
        // Windows on another virtual desktop keep their place (they are parked again when the
        // session is restored, see `restore_session`).
        let parked = |place: fn(&MinimizedFrom) -> bool| {
            self.windows.iter().filter(move |(_, m)| m.parked.as_ref().is_some_and(place)).map(|(w, _)| *w)
        };
        let mut sticky = self.sticky.clone();
        sticky.extend(parked(|p| matches!(p, MinimizedFrom::Sticky)));
        let mut scratchpad = self.scratchpad.clone();
        scratchpad.extend(parked(|p| matches!(p, MinimizedFrom::Scratchpad { .. })));
        SessionState {
            version: SessionState::VERSION,
            monitors,
            sticky,
            scratchpad,
            hidden: self.hidden_windows().collect(),
            windows: self.windows.values().map(|m| SessionWindow::of(&m.info)).collect(),
            minimized: self
                .windows
                .iter()
                .filter_map(|(w, m)| {
                    m.minimized.as_ref().map(|from| SessionMinimized { id: *w, place: self.place_of(from) })
                })
                .collect(),
            app_hidden: self.app_hidden.iter().copied().collect(),
        }
    }

    /// Where a minimized window returns to, by the current place of its workspace.
    fn place_of(&self, from: &MinimizedFrom) -> SessionPlace {
        match from {
            MinimizedFrom::Workspace { workspace_uid, monitor_id, workspace, container, floating, stack } => {
                let current = self.monitors.iter().find_map(|m| {
                    m.workspaces.iter().position(|ws| ws.uid.get() == *workspace_uid).map(|wi| (m.info.id.clone(), wi))
                });
                let (monitor_id, workspace) = current.unwrap_or_else(|| (monitor_id.clone(), *workspace));
                SessionPlace::Workspace {
                    monitor_id,
                    workspace,
                    container: *container,
                    floating: *floating,
                    stack: stack.clone(),
                }
            }
            MinimizedFrom::Sticky => SessionPlace::Sticky,
            MinimizedFrom::Scratchpad { .. } => SessionPlace::Scratchpad,
        }
    }

    /// Restores a saved session. Must be called after the first [`crate::event::Event::MonitorsChanged`]
    /// and before the initial window enumeration.
    ///
    /// `alive` contains up-to-date information about the windows of the session that still
    /// exist. A window is only taken over if its handle still belongs to the same process
    /// ([`SessionWindow::matches`]: handles are reused, after a reboot almost certainly), if it
    /// passes the normal management heuristics, and if it is visible or was hidden by the previous
    /// session. Returns the windows the previous session hid (not the ones the user minimized),
    /// that verifiably still exist and could not be restored; the caller must show them again
    /// (crash recovery).
    pub fn restore_session(&mut self, state: &SessionState, alive: &BTreeMap<WindowId, WindowInfo>) -> Vec<WindowId> {
        let same_window = |w: &WindowId| -> Option<WindowInfo> {
            let info = alive.get(w)?;
            state.identity(*w).filter(|id| id.matches(info)).map(|_| info.clone())
        };
        if state.version != SessionState::VERSION {
            tracing::warn!(version = state.version, "ignoring session file with unsupported version");
            return state.hidden.iter().copied().filter(|w| same_window(w).is_some()).collect();
        }
        let hidden_before: BTreeSet<WindowId> = state.hidden.iter().copied().collect();
        let valid = |w: &WindowId| -> Option<(WindowInfo, bool)> {
            same_window(w).map(|info| (info, hidden_before.contains(w)))
        };

        let connected: Vec<String> = self.monitors.iter().map(|m| m.info.id.clone()).collect();
        let default_layout = self.settings.layout.default.clone();

        for sm in &state.monitors {
            let Some(mi) = connected.iter().position(|id| *id == sm.id) else { continue };
            for (wi, sw) in sm.workspaces.iter().enumerate() {
                let Some(m) = self.monitors.get_mut(mi) else { continue };
                if wi >= m.workspaces.len() {
                    m.workspaces.push(Workspace::new(sw.name.clone(), default_layout.clone()));
                }
                let mut containers = Vec::new();
                for sc in &sw.containers {
                    let windows: Vec<WindowId> =
                        sc.windows.iter().copied().filter(|w| self.adopt(*w, valid(w))).collect();
                    if let Some(c) = Container::from_windows(windows, sc.focused) {
                        containers.push(c);
                    }
                }
                let floating: Vec<FloatingWindow> = sw
                    .floating
                    .iter()
                    .copied()
                    .filter(|w| self.adopt(*w, valid(w)))
                    .map(|id| FloatingWindow { id, pending_rect: None })
                    .collect();
                let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else { continue };
                if ws.name == sw.name {
                    ws.layout = sw.layout.clone();
                    ws.layout_overridden = sw.layout_overridden;
                    ws.params = sw.params.clone();
                    ws.flip = sw.flip;
                    ws.tiling = sw.tiling;
                    ws.container_padding = sw.container_padding.or(ws.container_padding);
                    ws.workspace_padding = sw.workspace_padding.or(ws.workspace_padding);
                }
                for c in containers {
                    let len = ws.containers().len();
                    ws.insert_container(len, c);
                }
                ws.floating.extend(floating);
                ws.set_focused(sw.focused);
                ws.monocle = sw.monocle && !ws.containers().is_empty();
            }
            if let Some(m) = self.monitors.get_mut(mi) {
                m.focused_workspace = sm.focused_workspace.min(m.workspaces.len() - 1);
            }
        }

        // Monitors that are not connected right now: migrate their windows like a disconnect.
        for sm in &state.monitors {
            if connected.contains(&sm.id) || self.monitors.is_empty() {
                continue;
            }
            let contents: Vec<(Vec<Container>, Vec<WindowId>)> = sm
                .workspaces
                .iter()
                .map(|sw| {
                    let containers = sw
                        .containers
                        .iter()
                        .filter_map(|sc| {
                            let windows: Vec<WindowId> =
                                sc.windows.iter().copied().filter(|w| self.adopt(*w, valid(w))).collect();
                            Container::from_windows(windows, sc.focused)
                        })
                        .collect();
                    let floating = sw.floating.iter().copied().filter(|w| self.adopt(*w, valid(w))).collect();
                    (containers, floating)
                })
                .collect();
            self.migrate_to_fallback(&sm.id, contents);
            self.detached.push(Detached { blueprint: sm.clone(), alias: None, config_index: None });
        }

        for w in &state.sticky {
            if self.adopt(*w, valid(w)) {
                self.sticky.push(*w);
            }
        }
        for w in &state.scratchpad {
            if self.adopt(*w, valid(w)) {
                self.scratchpad.push(*w);
            }
        }
        // Windows the user minimized return to their place when they are restored.
        for entry in &state.minimized {
            if let Some(info) = same_window(&entry.id) {
                self.adopt_minimized(&info, &entry.place);
            }
        }
        // Stack mates count only if they were taken over from the session: a handle that now
        // belongs to another window (managed later by the enumeration) must not draw a restored
        // window into its container.
        let adopted: BTreeSet<WindowId> = self.windows.keys().copied().collect();
        for m in self.windows.values_mut() {
            if let Some(MinimizedFrom::Workspace { stack, .. }) = &mut m.minimized {
                stack.retain(|x| adopted.contains(x));
            }
        }
        // Windows on another virtual desktop (cloaked by the shell) keep their place for when
        // they come back.
        let cloaked: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, m)| m.minimized.is_none() && m.info.flags.cloaked && m.info.flags.visible)
            .map(|(w, _)| *w)
            .collect();
        for w in cloaked {
            self.park(w);
        }
        // Windows the previous instance kept out of view by minimizing and whose application hid
        // them on top stay so: released when they would come into view, not shown (the platform
        // does not show an invisible window it hid by minimizing). Without this a window the user
        // restored meanwhile (invisible, not minimized) would be taken for one hidden with
        // `SW_HIDE`.
        for w in &state.app_hidden {
            let still_hidden = self.windows.get(w).is_some_and(|m| !m.info.flags.visible && m.minimized.is_none())
                && self.known_visible.get(w) == Some(&false);
            if still_hidden {
                self.app_hidden.insert(*w);
                self.self_hidden.insert(*w, HidingBehaviour::Minimize);
            }
        }
        // Windows the user maximized natively stay maximized (their workspace stops positioning
        // them), as they were before the restart.
        let maximized: Vec<WindowInfo> = self
            .windows
            .values()
            .filter(|m| m.info.flags.maximized && m.info.flags.visible && !m.info.flags.minimized)
            .map(|m| m.info.clone())
            .collect();
        for info in maximized {
            self.update_info(&info);
        }
        self.applied.clear();
        self.force_decorations = true;
        self.changed("session-restored");
        state.hidden.iter().copied().filter(|w| same_window(w).is_some() && !self.windows.contains_key(w)).collect()
    }

    /// Registers a window the user had minimized before the restart; it stays out of the
    /// arrangement until it is restored. A window restored meanwhile is left to the initial
    /// enumeration.
    fn adopt_minimized(&mut self, info: &WindowInfo, place: &SessionPlace) {
        let w = info.id;
        if !info.flags.minimized || self.windows.contains_key(&w) || self.unmanaged.contains(&w) {
            return;
        }
        let rule = self.rules.evaluate(info);
        let mut probe = info.clone();
        probe.flags.visible = true;
        probe.flags.minimized = false;
        // Minimized on another virtual desktop: judged as it looks when it comes back.
        probe.flags.cloaked = false;
        let opts = crate::rules::ClassifyOptions {
            float_override: self.float_override,
            float_non_resizable: self.settings.general.float_non_resizable,
            elevated: self.elevated,
            forced: false,
        };
        if let crate::rules::Eligibility::Ignore(reason) = crate::rules::classify(&probe, &rule, opts) {
            tracing::debug!(window = %info.describe(), reason, "not restoring minimized window from the session");
            return;
        }
        let from = match place {
            SessionPlace::Workspace { monitor_id, workspace, container, floating, stack } => MinimizedFrom::Workspace {
                // The workspace at that index of that monitor (0 = none: `place_back` falls back to
                // the monitor and index).
                workspace_uid: self
                    .monitors
                    .iter()
                    .find(|m| m.info.id == *monitor_id)
                    .and_then(|m| m.workspaces.get(*workspace))
                    .map_or(0, |ws| ws.uid.get()),
                monitor_id: monitor_id.clone(),
                workspace: *workspace,
                container: *container,
                floating: *floating,
                stack: stack.clone(),
            },
            SessionPlace::Sticky => MinimizedFrom::Sticky,
            SessionPlace::Scratchpad => MinimizedFrom::Scratchpad { visible: true },
        };
        let mut info = info.clone();
        // The iconic rectangle of a minimized window is not where it returns.
        info.rect = crate::geometry::Rect::default();
        self.windows.insert(w, ManagedWindow { info, rule, origin: None, minimized: Some(from), parked: None });
        self.known_visible.insert(w, false);
    }

    /// Registers a window from a restored session. Returns `false` if it cannot be adopted.
    /// `found` is the window's current information and whether the previous session hid it.
    fn adopt(&mut self, w: WindowId, found: Option<(WindowInfo, bool)>) -> bool {
        let Some((info, hidden_before)) = found else { return false };
        if self.windows.contains_key(&w) || self.unmanaged.contains(&w) {
            return false;
        }
        if !info.flags.visible && !hidden_before {
            // Invisible and not hidden by Tessera: not a window the previous session managed.
            return false;
        }
        let rule = self.rules.evaluate(&info);
        // Judge it as it looks when shown: hidden windows fail the visibility check, and with
        // minimize-hiding the previous instance hid them by minimizing.
        let mut probe = info.clone();
        probe.flags.visible = true;
        // A window on another virtual desktop is parked once the session is restored.
        probe.flags.cloaked = false;
        if hidden_before {
            probe.flags.minimized = false;
        }
        let opts = crate::rules::ClassifyOptions {
            float_override: self.float_override,
            float_non_resizable: self.settings.general.float_non_resizable,
            elevated: self.elevated,
            forced: false,
        };
        if let crate::rules::Eligibility::Ignore(reason) = crate::rules::classify(&probe, &rule, opts) {
            tracing::debug!(window = %info.describe(), reason, "not restoring window from the session");
            return false;
        }
        let visible = info.flags.visible && !info.flags.minimized;
        self.windows.insert(w, ManagedWindow { info: info.clone(), rule, origin: None, minimized: None, parked: None });
        self.known_visible.insert(w, visible);
        if hidden_before && !visible {
            // Hidden by the previous instance, with `SW_HIDE` or by minimizing: the window's state
            // tells which (the previous instance may have used another hiding behaviour).
            let how = if info.flags.minimized { HidingBehaviour::Minimize } else { HidingBehaviour::Hide };
            self.self_hidden.insert(w, how);
            if !info.flags.visible && info.flags.minimized {
                // Minimizing never hides windows: the application hid it on top.
                self.app_hidden.insert(w);
            }
        }
        true
    }
}

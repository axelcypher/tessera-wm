//! State snapshots for IPC subscribers and session persistence/restoration.

use std::collections::BTreeMap;

use crate::model::{Container, FloatingWindow, Workspace};
use crate::snapshot::{
    ContainerSnapshot, MonitorSnapshot, SessionMonitor, SessionState, SessionWindow, StateSnapshot, WindowSnapshot,
    WorkspaceSnapshot,
};
use crate::window::{WindowId, WindowInfo};

use super::{Detached, ManagedWindow, Origin, WindowManager};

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
                workspaces: m.workspaces.iter().map(Self::workspace_blueprint).collect(),
            })
            .collect();
        monitors.extend(self.detached.iter().map(|d| d.blueprint.clone()));
        SessionState {
            version: SessionState::VERSION,
            monitors,
            sticky: self.sticky.clone(),
            scratchpad: self.scratchpad.clone(),
            hidden: self.hidden_windows().collect(),
            windows: self.windows.iter().map(|(id, m)| SessionWindow { id: *id, exe: m.info.exe.clone() }).collect(),
        }
    }

    /// Restores a saved session. Must be called after the first [`crate::event::Event::MonitorsChanged`]
    /// and before the initial window enumeration.
    ///
    /// `alive` contains up-to-date information about every window of the session that still
    /// exists. Windows whose executable changed (handle reuse) are ignored. Returns the windows
    /// that were hidden by the previous session but could not be restored; the caller must show
    /// them again (crash recovery).
    pub fn restore_session(&mut self, state: &SessionState, alive: &BTreeMap<WindowId, WindowInfo>) -> Vec<WindowId> {
        if state.version != SessionState::VERSION {
            tracing::warn!(version = state.version, "ignoring session file with unsupported version");
            return state.hidden.iter().copied().filter(|w| alive.contains_key(w)).collect();
        }
        let valid = |w: &WindowId| -> Option<WindowInfo> {
            let info = alive.get(w)?;
            match state.exe_of(*w) {
                Some(exe) if !exe.eq_ignore_ascii_case(&info.exe) => None,
                _ => Some(info.clone()),
            }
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
                        sc.windows.iter().copied().filter(|w| self.adopt(*w, valid(w).as_ref())).collect();
                    if let Some(c) = Container::from_windows(windows, sc.focused) {
                        containers.push(c);
                    }
                }
                let floating: Vec<FloatingWindow> = sw
                    .floating
                    .iter()
                    .copied()
                    .filter(|w| self.adopt(*w, valid(w).as_ref()))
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
            let fb = self.monitors.iter().position(|m| m.info.primary).unwrap_or(0);
            for (wi, sw) in sm.workspaces.iter().enumerate() {
                let target_wi =
                    if self.monitors[fb].workspaces.len() > wi { wi } else { self.monitors[fb].focused_workspace };
                for sc in &sw.containers {
                    let windows: Vec<WindowId> =
                        sc.windows.iter().copied().filter(|w| self.adopt(*w, valid(w).as_ref())).collect();
                    for w in &windows {
                        if let Some(m) = self.windows.get_mut(w) {
                            m.origin = Some(Origin { monitor_id: sm.id.clone() });
                        }
                    }
                    if let (Some(c), Some(ws)) =
                        (Container::from_windows(windows, sc.focused), self.monitors[fb].workspaces.get_mut(target_wi))
                    {
                        let len = ws.containers().len();
                        ws.insert_container(len, c);
                    }
                }
                for f in &sw.floating {
                    if self.adopt(*f, valid(f).as_ref()) {
                        if let Some(m) = self.windows.get_mut(f) {
                            m.origin = Some(Origin { monitor_id: sm.id.clone() });
                        }
                        if let Some(ws) = self.monitors[fb].workspaces.get_mut(target_wi) {
                            ws.floating.push(FloatingWindow { id: *f, pending_rect: None });
                        }
                    }
                }
            }
            self.detached.push(Detached { blueprint: sm.clone(), alias: None, config_index: None });
        }

        for w in &state.sticky {
            if self.adopt(*w, valid(w).as_ref()) {
                self.sticky.push(*w);
            }
        }
        for w in &state.scratchpad {
            if self.adopt(*w, valid(w).as_ref()) {
                self.scratchpad.push(*w);
            }
        }
        self.applied.clear();
        self.force_decorations = true;
        self.changed("session-restored");
        state.hidden.iter().copied().filter(|w| alive.contains_key(w) && !self.windows.contains_key(w)).collect()
    }

    /// Registers a window from a restored session. Returns `false` if it cannot be adopted.
    fn adopt(&mut self, w: WindowId, info: Option<&WindowInfo>) -> bool {
        let Some(info) = info else { return false };
        if self.windows.contains_key(&w) || self.unmanaged.contains(&w) {
            return false;
        }
        let rule = self.rules.evaluate(info);
        if rule.action == Some(crate::rules::RuleAction::Ignore) {
            return false;
        }
        let visible = info.flags.visible && !info.flags.minimized;
        self.windows.insert(w, ManagedWindow { info: info.clone(), rule, origin: None, minimized: None });
        self.known_visible.insert(w, visible);
        true
    }
}

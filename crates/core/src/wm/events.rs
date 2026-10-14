//! Handling of platform events.
//!
//! Every handler returns whether the state may have changed (`false` lets `take_effects` skip
//! reconciliation for the frequent no-op events: our own show/hide echoes, title changes of
//! unmanaged windows, mouse movement).

use crate::event::{Effect, Event};
use crate::geometry::{Direction, Point, Rect};
use crate::layout::{LayoutContext, resize};
use crate::model::{Container, FloatingWindow};
use crate::navigation::index_at;
use crate::rules::Enforce;
use crate::settings::HidingBehaviour;
use crate::window::{WindowId, WindowInfo};

use super::{DRAG_NOISE_PX, Location, MinimizedFrom, PendingKind, SlowStart, WindowManager};

impl WindowManager {
    pub(super) fn on_event(&mut self, event: Event) -> bool {
        match event {
            Event::WindowShown(info) => self.on_shown(info),
            Event::Recheck(info) => {
                if self.windows.contains_key(&info.id) {
                    return false;
                }
                if matches!(self.slow_start.get(&info.id), Some(SlowStart::Waiting { .. })) {
                    self.slow_start.insert(info.id, SlowStart::Done);
                }
                self.try_manage(info, false)
            }
            Event::WindowHidden(info) => self.on_hidden(&info),
            Event::WindowDestroyed(w) => self.on_destroyed(w),
            Event::WindowMinimized(info) => self.on_minimized(&info),
            Event::WindowRestored(info) => self.on_restored(info),
            Event::WindowFocused(info) => self.on_focused(info),
            Event::WindowTitleChanged(info) => self.on_title_changed(info),
            Event::WindowStateChanged(info) => {
                if !self.windows.contains_key(&info.id) {
                    return false;
                }
                self.update_info(&info);
                true
            }
            Event::MoveResizeStarted(w) => {
                if self.windows.contains_key(&w) {
                    self.dragging = Some(w);
                }
                false
            }
            Event::MoveResizeEnded { window, rect, cursor } => self.on_move_resize_end(window, rect, cursor),
            Event::MonitorsChanged(infos) => {
                self.on_monitors_changed(infos);
                true
            }
            Event::MouseEnteredWindow(w) => self.on_mouse_entered(w),
        }
    }

    /// Stores fresh window information and synchronises the native maximized state.
    pub(super) fn update_info(&mut self, info: &WindowInfo) {
        let w = info.id;
        if !info.flags.maximized {
            self.unmaximizing.remove(&w);
        }
        // A restore Tessera requested has not been applied yet: the report is stale. The stored
        // information keeps the reported state, so that the platform notices (and reports) the
        // moment the window really leaves the maximized state.
        let now = self.now_ms;
        let maximized = info.flags.maximized && !self.unmaximizing.get(&w).is_some_and(|until| *until >= now);
        let Some(m) = self.windows.get_mut(&w) else { return };
        let rect = m.info.rect;
        m.info = info.clone();
        // Keep the last applied rectangle as the reference; reported rectangles of hidden
        // windows can be stale.
        if info.rect.is_empty() {
            m.info.rect = rect;
        }
        if info.flags.minimized || !info.flags.visible {
            return;
        }
        let native = maximized || info.flags.fullscreen;
        let Some((mi, wi)) = self.locate(w).and_then(|l| l.workspace()) else { return };
        let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else { return };
        match (ws.maximized == Some(w), native) {
            (true, false) => {
                // Restored via the title bar, by dragging or by leaving fullscreen: tile it again.
                ws.maximized = None;
                self.applied.remove(&w);
                self.changed("maximize");
            }
            (false, true) => {
                // Maximized natively or made fullscreen by the user or the application: stop
                // positioning it until it returns to the normal state.
                let previous = ws.maximized.replace(w);
                if let Some(previous) = previous {
                    if self.windows.get(&previous).is_some_and(|p| p.info.flags.maximized) {
                        self.restore_native(previous);
                    } else {
                        // A fullscreen window cannot be asked to leave fullscreen; it is tiled.
                        self.applied.remove(&previous);
                    }
                }
                self.changed("maximize");
            }
            _ => {}
        }
    }

    fn on_shown(&mut self, info: WindowInfo) -> bool {
        let w = info.id;
        let managed = self.windows.contains_key(&w);
        if managed && self.windows.get(&w).is_some_and(|m| m.parked.is_some()) {
            if info.flags.cloaked {
                return false;
            }
            self.unpark(w, &info);
            return true;
        }
        if managed && info.flags.visible {
            // The application showed the window again (see `on_hidden`).
            self.app_hidden.remove(&w);
        }
        // Released while minimize-hiding kept it minimized (`release_app_hidden`): the minimize
        // was Tessera's, so it is undone; the restore manages the window again.
        if !managed
            && let Some(identity) = self.released_minimized.remove(&w)
            && info.flags.visible
            && info.flags.minimized
            && identity.matches(&info)
        {
            tracing::debug!(window = %w, "application showed a window Tessera had minimized; restoring it");
            self.effects.push(Effect::Restore(w));
            return false;
        }
        // Expectations are consumed first so that a stale notification still settles the
        // bookkeeping of the show that caused it.
        if managed && self.consume(w, PendingKind::Show) {
            self.update_info(&info);
            return false;
        }
        if !info.flags.visible || info.flags.minimized {
            // Stale notification (hidden again) or shown in the minimized state; a restore
            // event follows when the window really appears.
            if managed {
                self.update_info(&info);
            }
            return false;
        }
        if managed && self.hide_outstanding(w) {
            // Stale too: the window is visible only because Tessera's hide request has not been
            // processed yet; it was shown (by its application or by Tessera) before.
            self.update_info(&info);
            return false;
        }
        if !managed {
            return self.try_manage(info, false);
        }
        self.update_info(&info);
        self.placed_hidden.remove(&w);
        // The window showed itself.
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            self.restore_minimized(w);
            return true;
        }
        self.known_visible.insert(w, true);
        self.self_hidden.remove(&w);
        self.enforce_rules(w);
        if !self.is_desired_visible(w) {
            self.on_self_activation(w);
        }
        true
    }

    /// A window on an inactive workspace made itself visible.
    fn on_self_activation(&mut self, w: WindowId) {
        if self.settings.general.follow_activation && self.locate(w).and_then(|l| l.workspace()).is_some() {
            self.focus_location_of(w);
            self.request_focus(Some(w), false);
        }
        // Otherwise reconciliation hides it again because `known_visible` is now true.
    }

    fn on_hidden(&mut self, info: &WindowInfo) -> bool {
        let w = info.id;
        if !self.windows.contains_key(&w) {
            if !info.flags.visible {
                self.slow_start.remove(&w);
                if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == w) {
                    fg.flags.visible = false;
                }
            }
            return false;
        }
        if info.flags.cloaked && info.flags.visible {
            // Tessera never cloaks windows: the shell moved it to (or left it on) another
            // virtual desktop.
            return self.park(w);
        }
        if self.consume(w, PendingKind::Hide) {
            return false;
        }
        let hidden_by = self.self_hidden.get(&w).copied();
        if hidden_by == Some(HidingBehaviour::Minimize) {
            // Minimizing never hides a window: its application hid it (and may have shown it
            // again since). The executor does not minimize invisible windows (that would show
            // them), so a minimize Tessera requested meanwhile may never be echoed; a late echo
            // is recognized anyway (see `on_minimized`). While it is expected, the application
            // showing the window would look like a stale notification.
            if let Some(p) = self.pending.get_mut(&w) {
                p.minimize = 0;
            }
        }
        if info.flags.visible && !info.flags.cloaked {
            // Stale notification: the window is visible again. (A cloaked window keeps its
            // visible style but is not shown, e.g. because it was moved to another virtual
            // desktop; Tessera never cloaks windows itself.)
            return false;
        }
        if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == w) {
            fg.flags.visible = false;
        }
        let user_minimized = self.windows.get(&w).is_some_and(|m| m.minimized.is_some());
        let hide_mode = self.settings.general.window_hiding == HidingBehaviour::Hide;
        if hidden_by == Some(HidingBehaviour::Hide) {
            // The last visibility request Tessera made for this window was a hide with `SW_HIDE`
            // (the hiding behaviour may have changed since): this is the echo of our own hide,
            // even if its expectation expired or the tree changed in the meantime (the next
            // reconciliation shows the window again if it is wanted). Minimizing never makes a
            // window invisible: a hide notification of a window Tessera minimized is the
            // application's, whatever the hiding behaviour is now.
            self.known_visible.insert(w, false);
            return false;
        }
        if (!hide_mode || hidden_by == Some(HidingBehaviour::Minimize))
            && !user_minimized
            && !info.flags.visible
            && self.known_visible.get(&w) == Some(&false)
        {
            // Minimize-hiding keeps this window minimized on an inactive workspace (or did until
            // the hiding behaviour changed) and the application hid it on top (closed to the
            // tray). It keeps its place: if the application shows it again it is still on its
            // workspace; if the workspace becomes visible first, it is released (see
            // `release_app_hidden`).
            self.app_hidden.insert(w);
            return false;
        }
        if user_minimized {
            // We never hide minimized windows, so the application hid it (minimized to tray).
            tracing::debug!(window = %w, "minimized window hid itself; no longer managed");
            self.forget(w);
            self.changed("window-unmanaged");
            return true;
        }
        // The application hid its own window (closed to tray, multi-window apps). Tessera's own
        // hides were recognized above, also late ones; this includes a window Tessera wants
        // hidden but never hid (while paused the tree changes without effects): its application
        // must show it again, Tessera must not.
        tracing::debug!(window = %w, "window hid itself; no longer managed");
        let was_focused = self.focused_window() == Some(w);
        self.forget(w);
        if was_focused {
            self.request_focus(None, false);
        }
        self.changed("window-unmanaged");
        true
    }

    fn on_destroyed(&mut self, w: WindowId) -> bool {
        self.slow_start.remove(&w);
        self.unmanaged.remove(&w);
        self.released_minimized.remove(&w);
        if !self.windows.contains_key(&w) {
            if self.foreground.as_ref().is_some_and(|f| f.id == w) {
                self.foreground = None;
                self.changed("focus");
                return true;
            }
            return false;
        }
        let was_focused = self.focused_window() == Some(w);
        let loc = self.locate(w);
        self.forget(w);
        if was_focused {
            // Keep focus on the same workspace instead of whatever Windows activates next.
            let on_focused_monitor = loc.and_then(|l| l.workspace()).is_some_and(|(m, _)| m == self.focused_monitor);
            if on_focused_monitor {
                self.request_focus(None, false);
            }
        }
        self.changed("window-destroyed");
        true
    }

    fn on_minimized(&mut self, info: &WindowInfo) -> bool {
        let w = info.id;
        let managed = self.windows.contains_key(&w);
        if managed && self.consume(w, PendingKind::Minimize) {
            return false;
        }
        if !info.flags.minimized {
            // Stale notification: the window was restored again.
            return false;
        }
        if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == w) {
            fg.flags.minimized = true;
        }
        if !managed || self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            return false;
        }
        if (self.settings.general.window_hiding == HidingBehaviour::Minimize
            || self.self_hidden.get(&w) == Some(&HidingBehaviour::Minimize))
            && self.known_visible.get(&w) == Some(&false)
        {
            // With minimize-hiding the last state Tessera applied minimizes this window: this is
            // our own (late) minimize, keep the window where it is. (Also if the hiding behaviour
            // changed since Tessera minimized it.) With hide-hiding Tessera never minimizes
            // windows, so the user did (even if the window should not be visible, e.g. while
            // paused).
            return false;
        }
        self.record_user_minimize(w);
        true
    }

    /// The user minimized a window (natively or with the `minimize` command): it leaves its
    /// workspace (or the sticky windows, or the scratchpad) and returns there when it is
    /// restored.
    pub(super) fn record_user_minimize(&mut self, w: WindowId) {
        let was_focused = self.focused_window() == Some(w);
        let Some(from) = self.minimized_from(w) else { return };
        if self.scratchpad_visible == Some(w) {
            self.scratchpad_visible = None;
        }
        self.detach(w);
        self.known_visible.insert(w, false);
        self.applied.remove(&w);
        if let Some(m) = self.windows.get_mut(&w) {
            m.minimized = Some(from);
            m.info.flags.minimized = true;
        }
        if self.self_hidden.remove(&w) == Some(HidingBehaviour::Hide) {
            // Tessera had hidden the window with `SW_HIDE` (the user minimized it just before):
            // make it visible again so that it is reachable from the taskbar. Showing a window
            // hidden that way keeps it minimized.
            self.effects.push(Effect::Show(w));
            self.expect(w, PendingKind::Show);
        }
        if was_focused {
            self.request_focus(None, false);
        }
        self.changed("window-minimized");
    }

    fn minimized_from(&self, w: WindowId) -> Option<MinimizedFrom> {
        let (monitor, workspace, container, floating) = match self.locate(w)? {
            Location::Tiled { monitor, workspace, container, .. } => (monitor, workspace, container, false),
            Location::Floating { monitor, workspace, .. } => (monitor, workspace, 0, true),
            Location::Sticky(_) => return Some(MinimizedFrom::Sticky),
            Location::Scratchpad(_) => return Some(MinimizedFrom::Scratchpad),
        };
        let m = self.monitors.get(monitor)?;
        Some(MinimizedFrom::Workspace {
            workspace_uid: m.workspaces.get(workspace).map_or(0, |ws| ws.uid.get()),
            monitor_id: m.info.id.clone(),
            workspace,
            container,
            floating,
        })
    }

    fn on_restored(&mut self, info: WindowInfo) -> bool {
        let w = info.id;
        let managed = self.windows.contains_key(&w);
        if managed && self.consume(w, PendingKind::Restore) {
            self.update_info(&info);
            return false;
        }
        if info.flags.minimized || !info.flags.visible {
            // Stale notification: the window was minimized or hidden again in the meantime.
            return false;
        }
        if managed && self.hide_outstanding(w) {
            // Stale too: Tessera's minimize (hiding) has not been processed yet.
            self.update_info(&info);
            return false;
        }
        if !managed {
            self.released_minimized.remove(&w);
            return self.try_manage(info, false);
        }
        self.update_info(&info);
        self.placed_hidden.remove(&w);
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            self.restore_minimized(w);
        } else {
            // Restored from our own minimize-hiding while on an inactive workspace.
            self.known_visible.insert(w, true);
            self.self_hidden.remove(&w);
            if !self.is_desired_visible(w) {
                self.on_self_activation(w);
            }
        }
        true
    }

    /// Puts a user-minimized window back where it was (by workspace name, then index).
    fn restore_minimized(&mut self, w: WindowId) {
        let Some(from) = self.windows.get_mut(&w).and_then(|m| m.minimized.take()) else { return };
        if !self.place_back(w, from) {
            // No monitors: drop the registry entry rather than keeping an unlocated window.
            self.windows.remove(&w);
            return;
        }
        self.known_visible.insert(w, true);
        self.self_hidden.remove(&w);
        self.focus_location_of(w);
        self.request_focus(Some(w), false);
        self.changed("window-restored");
    }

    /// Puts a window back where it was minimized or parked. Returns `false` if there is no
    /// workspace to put it on (no monitors).
    fn place_back(&mut self, w: WindowId, from: MinimizedFrom) -> bool {
        match from {
            MinimizedFrom::Sticky => self.sticky.push(w),
            MinimizedFrom::Scratchpad => {
                // Back from the taskbar or another desktop: it becomes the visible scratchpad window.
                self.scratchpad.push(w);
                self.scratchpad_visible = Some(w);
            }
            MinimizedFrom::Workspace { workspace_uid, monitor_id, workspace, container, floating } => {
                // The same workspace wherever it is now; if it was closed, the workspace at its
                // former index on its former monitor (or the focused monitor).
                let by_identity = self.monitors.iter().enumerate().find_map(|(mi, m)| {
                    m.workspaces.iter().position(|ws| ws.uid.get() == workspace_uid).map(|wi| (mi, wi))
                });
                let (mi, wi) = by_identity.unwrap_or_else(|| {
                    let mi = self.monitors.iter().position(|m| m.info.id == monitor_id).unwrap_or(self.focused_monitor);
                    let wi = self.monitors.get(mi).map_or(0, |m| workspace.min(m.workspaces.len().saturating_sub(1)));
                    (mi, wi)
                });
                let snapshot =
                    if by_identity.is_some() { self.park_snapshots.get(&workspace_uid).cloned() } else { None };
                let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else {
                    return false;
                };
                if floating {
                    ws.floating.push(FloatingWindow { id: w, pending_rect: None });
                } else if let Some(snapshot) = snapshot.filter(|s| s.iter().any(|(c, _)| c.contains(&w))) {
                    insert_by_snapshot(ws, w, &snapshot);
                } else {
                    ws.insert_container(container, Container::new(w));
                }
            }
        }
        true
    }

    /// The shell cloaked a managed window (it moved to, or stays on, another virtual desktop; a
    /// suspended app): it leaves the layout but keeps its place for when it comes back.
    fn park(&mut self, w: WindowId) -> bool {
        if self.windows.get(&w).is_none_or(|m| m.minimized.is_some() || m.parked.is_some()) {
            return false;
        }
        let Some(spot) = self.minimized_from(w) else { return false };
        if let MinimizedFrom::Workspace { workspace_uid, floating: false, .. } = &spot {
            let containers = self.monitors.iter().flat_map(|m| &m.workspaces).find(|ws| ws.uid.get() == *workspace_uid);
            if let Some(ws) = containers {
                let snapshot: super::ParkSnapshot =
                    ws.containers().iter().map(|c| (c.windows().to_vec(), c.focused_window())).collect();
                self.park_snapshots.entry(*workspace_uid).or_insert(snapshot);
            }
        }
        if self.scratchpad_visible == Some(w) {
            self.scratchpad_visible = None;
        }
        self.detach(w);
        self.applied.remove(&w);
        if let Some(m) = self.windows.get_mut(&w) {
            m.parked = Some(spot);
        }
        // No focus request: the shell activates a window of the desktop it switches to.
        tracing::debug!(window = %w, "window cloaked; parked until it is uncloaked");
        self.changed("window-parked");
        true
    }

    /// A parked window was uncloaked: it returns to its place.
    fn unpark(&mut self, w: WindowId, info: &WindowInfo) {
        let Some(from) = self.windows.get_mut(&w).and_then(|m| m.parked.take()) else { return };
        if !self.place_back(w, from) {
            self.windows.remove(&w);
            return;
        }
        self.prune_park_snapshots();
        self.update_info(info);
        tracing::debug!(window = %w, "window uncloaked; back in its place");
        self.changed("window-unparked");
    }

    fn on_focused(&mut self, info: Option<WindowInfo>) -> bool {
        let Some(info) = info else {
            if self.foreground.take().is_some() {
                self.changed("focus");
                return true;
            }
            return false;
        };
        let w = info.id;
        if !info.flags.visible || info.flags.minimized {
            // Stale activation of a window that is no longer visible.
            return false;
        }
        // The foreground window or its title changed (the bar shows it).
        let foreground_changed = self.foreground.as_ref().is_none_or(|f| f.id != w || f.title != info.title);
        self.foreground = Some(info.clone());
        if foreground_changed {
            self.changed("focus");
        }
        if !self.windows.contains_key(&w) {
            self.try_manage(info, false);
            if !self.windows.contains_key(&w) {
                return foreground_changed;
            }
        } else {
            self.update_info(&info);
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            return true;
        }
        let visible = self.is_desired_visible(w);
        if !visible && (self.known_visible.get(&w) == Some(&false) || self.placed_hidden.contains(&w)) {
            // A stale activation of a window we hid (or are about to hide) in the meantime: new
            // windows are activated by Windows before a placement rule moves them to an
            // inactive workspace. Genuine self-activations of hidden windows arrive as
            // show/restore events instead.
            self.request_focus(None, false);
            return true;
        }
        if !visible && !self.settings.general.follow_activation {
            // Do not follow; reconciliation will re-hide the window and restore focus.
            self.request_focus(None, false);
            return true;
        }
        if self.focused_window() != Some(w) || !visible {
            self.focus_location_of(w);
        }
        self.note_focus(w);
        true
    }

    fn on_title_changed(&mut self, info: WindowInfo) -> bool {
        let w = info.id;
        let mut changed = false;
        if self.foreground.as_ref().is_some_and(|f| f.id == w) {
            if let Some(fg) = self.foreground.as_mut() {
                fg.title.clone_from(&info.title);
            }
            self.changed("title");
            changed = true;
        }
        if !self.windows.contains_key(&w) {
            // Applications that only become eligible after setting their title.
            if info.flags.visible && !info.flags.minimized {
                changed |= self.try_manage(info, false);
            }
            return changed;
        }
        let title_differs = self.windows.get(&w).is_some_and(|m| m.info.title != info.title);
        self.update_info(&info);
        if title_differs {
            self.changed("title");
        }
        if self.rules.has_title_conditions() {
            let outcome = self.rules.evaluate(&info);
            if let Some(m) = self.windows.get_mut(&w) {
                m.rule = outcome;
            }
            self.enforce_rules(w);
        }
        true
    }

    /// Moves a window to its rule target if the rule is enforced permanently.
    pub(super) fn enforce_rules(&mut self, w: WindowId) {
        let Some(m) = self.windows.get(&w) else { return };
        if m.rule.enforce != Enforce::Always || !m.rule.has_placement() || m.minimized.is_some() {
            return;
        }
        let info = m.info.clone();
        let outcome = m.rule.clone();
        let Some((tm, tw)) = self.rule_target(&info, &outcome) else { return };
        let current = self.locate(w).and_then(|l| l.workspace());
        if current == Some((tm, tw)) || current.is_none() {
            return;
        }
        let loc = self.detach_for_move(w);
        if let Some(ws) = self.monitors.get_mut(tm).and_then(|m| m.workspaces.get_mut(tw)) {
            match loc {
                Some(Location::Floating { .. }) => ws.floating.push(FloatingWindow { id: w, pending_rect: None }),
                _ => {
                    let index = outcome.slot.unwrap_or(ws.containers().len());
                    ws.insert_container(index, Container::new(w));
                }
            }
        }
        self.changed("rule-enforced");
    }

    fn on_mouse_entered(&mut self, w: WindowId) -> bool {
        if !self.focus_follows_mouse || self.paused || self.dragging.is_some() {
            return false;
        }
        if !self.windows.contains_key(&w) || !self.is_desired_visible(w) || self.focused_window() == Some(w) {
            return false;
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            return false;
        }
        self.focus_location_of(w);
        self.request_focus(Some(w), false);
        true
    }

    fn on_move_resize_end(&mut self, w: WindowId, rect: Rect, cursor: Point) -> bool {
        self.dragging = None;
        let Some(loc) = self.locate(w) else { return false };
        if let Some(m) = self.windows.get_mut(&w) {
            m.info.rect = rect;
            m.origin = None;
        }
        if self.paused {
            return true;
        }
        match loc {
            Location::Floating { monitor, workspace, .. } => {
                let target = self.monitor_at(cursor).or_else(|| self.monitor_for_rect(&rect)).unwrap_or(monitor);
                if target != monitor {
                    self.detach(w);
                    if let Some(ws) = self.monitors.get_mut(target).and_then(|m| m.workspace_mut()) {
                        ws.floating.push(FloatingWindow { id: w, pending_rect: None });
                        ws.focused_floating = Some(w);
                    }
                    self.focused_monitor = target;
                    self.changed("window-moved");
                } else if !self.is_workspace_visible(monitor, workspace) {
                    self.applied.remove(&w);
                }
            }
            Location::Tiled { monitor, workspace, container, .. } => {
                self.tiled_drag_end(w, rect, cursor, monitor, workspace, container);
            }
            Location::Sticky(_) | Location::Scratchpad(_) => {}
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn tiled_drag_end(&mut self, w: WindowId, rect: Rect, cursor: Point, mi: usize, wi: usize, ci: usize) {
        let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else { return };
        // Dragging a maximized window un-maximizes it (Windows restores it), so it is tiled again.
        let was_maximized = ws.maximized == Some(w);
        if was_maximized {
            ws.maximized = None;
        }
        let tiling = ws.tiling && !ws.monocle;
        let no_tiling = !ws.tiling;
        let before = self.applied.remove(&w);
        if no_tiling {
            // Without tiling the window stays where it was dropped. Dropped on another monitor,
            // it joins that monitor's workspace (its own workspace would put it back).
            if let Some(m) = self.windows.get_mut(&w) {
                m.info.rect = rect;
            }
            let target = self.monitor_for_rect(&rect).unwrap_or(mi);
            if target != mi
                && let Some(container) = self.take_container(mi, wi, ci)
            {
                let twi = self.monitors.get(target).map_or(0, |m| m.focused_workspace);
                if let Some(ws) = self.monitors.get_mut(target).and_then(|m| m.workspaces.get_mut(twi)) {
                    let at = ws.insert_container(ws.containers().len(), container);
                    ws.set_focused(at);
                }
                self.applied.insert(w, rect);
                self.focused_monitor = target;
                self.changed("window-moved");
            }
            return;
        }
        if !tiling {
            return;
        }
        // A real resize keeps the opposite edge in place on each axis that changed, and the
        // window stays (mostly) on its monitor even if the cursor overshoots onto a neighbour.
        // A size change that moves every edge, or one after which most of the window is on
        // another monitor, is a move during which the application rescaled itself (DPI change).
        let still_here = self.monitor_for_rect(&rect).is_none_or(|m| m == mi);
        let resize_edges = match before {
            Some(before) if still_here && !was_maximized => resize_edges(before, rect),
            _ => None,
        };
        let target_monitor = self.monitor_at(cursor).unwrap_or(mi);
        if let Some(edges) = resize_edges {
            let (area, _) = self.workspace_geometry(mi, wi);
            let custom = self.custom_layout_for(mi, wi);
            let columns = self.settings.layout.scrolling_columns;
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                let layout = ws.effective_layout().clone();
                for (edge, delta) in edges {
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
                    resize(&ctx, &mut ws.params, ci, edge, delta);
                }
            }
            // Every window of the workspace may need to move.
            self.invalidate_workspace(mi, wi);
            self.changed("resize");
            return;
        }
        // Moved: drop onto another container or monitor.
        if target_monitor != mi {
            let Some(container) = self.take_container(mi, wi, ci) else { return };
            let twi = self.monitors.get(target_monitor).map_or(0, |m| m.focused_workspace);
            let rects = self.arrange_workspace(target_monitor, twi);
            let index = index_at(&rects, cursor).unwrap_or(rects.len());
            if let Some(ws) = self.monitors.get_mut(target_monitor).and_then(|m| m.workspaces.get_mut(twi)) {
                let at = ws.insert_container(index, container);
                ws.set_focused(at);
            }
            self.focused_monitor = target_monitor;
            self.request_focus(Some(w), false);
            self.changed("window-moved");
            return;
        }
        let rects = self.arrange_workspace(mi, wi);
        if let Some(target) = index_at(&rects, cursor)
            && target != ci
        {
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                ws.swap_containers(ci, target);
                ws.set_focused(target);
            }
            self.changed("window-moved");
        }
    }

    pub(super) fn custom_layout_for(&self, mi: usize, wi: usize) -> Option<crate::layout::CustomLayout> {
        let ws = self.monitors.get(mi)?.workspaces.get(wi)?;
        match ws.effective_layout() {
            crate::layout::Layout::Custom(name) => self.settings.layouts.get(name).cloned(),
            _ => None,
        }
    }

    /// Forces all windows of a workspace to be positioned again.
    pub(super) fn invalidate_workspace(&mut self, mi: usize, wi: usize) {
        let ids: Vec<WindowId> = self
            .monitors
            .get(mi)
            .and_then(|m| m.workspaces.get(wi))
            .map(|ws| ws.windows().collect())
            .unwrap_or_default();
        for w in ids {
            self.applied.remove(&w);
        }
    }

    /// Removes a container from a workspace (resetting monocle if it becomes empty and ending a
    /// native maximization of one of its windows).
    pub(super) fn take_container(&mut self, mi: usize, wi: usize, ci: usize) -> Option<Container> {
        let ws = self.monitors.get_mut(mi)?.workspaces.get_mut(wi)?;
        let c = ws.remove_container(ci)?;
        if ws.containers().is_empty() {
            ws.monocle = false;
        }
        if let Some(m) = ws.maximized.filter(|m| c.contains(*m)) {
            ws.maximized = None;
            self.restore_native(m);
        }
        Some(c)
    }
}

/// The edges that moved if `after` is a genuine resize of `before`, `None` for a move.
fn resize_edges(before: Rect, after: Rect) -> Option<Vec<(Direction, i32)>> {
    let deltas = [
        (Direction::Left, before.x - after.x),
        (Direction::Right, after.right() - before.right()),
        (Direction::Up, before.y - after.y),
        (Direction::Down, after.bottom() - before.bottom()),
    ];
    let moved = |d: i32| d.abs() > DRAG_NOISE_PX;
    let size_changed =
        (after.width - before.width).abs() > DRAG_NOISE_PX || (after.height - before.height).abs() > DRAG_NOISE_PX;
    if !size_changed {
        return None;
    }
    // On every axis at least one edge must have stayed where it was.
    let x_anchored = !moved(deltas[0].1) || !moved(deltas[1].1);
    let y_anchored = !moved(deltas[2].1) || !moved(deltas[3].1);
    if !x_anchored || !y_anchored {
        return None;
    }
    Some(deltas.into_iter().filter(|(_, d)| moved(*d)).collect())
}

/// Inserts `w` into `ws` where it was in `snapshot` (the containers of the workspace when its
/// first window was parked): into the container of a former stack mate (in front again if it was
/// in front), else as a new container before the first container that came after it.
fn insert_by_snapshot(ws: &mut crate::model::Workspace, w: WindowId, snapshot: &super::ParkSnapshot) {
    let Some((ci, si)) =
        snapshot.iter().enumerate().find_map(|(ci, (c, _))| c.iter().position(|x| *x == w).map(|si| (ci, si)))
    else {
        return;
    };
    let (mates, front) = &snapshot[ci];
    let stack = ws.containers().iter().position(|c| c.windows().iter().any(|x| mates.contains(x)));
    if let Some(k) = stack {
        let before = ws.containers().get(k).map_or(0, |c| {
            c.windows().iter().filter(|x| mates.iter().position(|m| m == *x).is_some_and(|p| p < si)).count()
        });
        if let Some(c) = ws.container_mut(k) {
            c.insert(before, w);
            if *front == w {
                c.focus_window(w);
            }
        }
        return;
    }
    let index_in_snapshot =
        |c: &Container| c.windows().iter().filter_map(|x| snapshot.iter().position(|(sc, _)| sc.contains(x))).min();
    let pos = ws
        .containers()
        .iter()
        .position(|c| index_in_snapshot(c).is_some_and(|i| i > ci))
        .unwrap_or(ws.containers().len());
    // The snapshot order already respects locked containers.
    ws.insert_container_exact(pos, Container::new(w));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_detection() {
        let before = Rect::new(0, 0, 500, 800);
        // Right edge dragged.
        assert_eq!(resize_edges(before, Rect::new(0, 0, 600, 800)), Some(vec![(Direction::Right, 100)]));
        // Corner dragged.
        assert_eq!(resize_edges(before, Rect::new(-50, 0, 550, 850)).map(|v| v.len()), Some(2));
        // Moved without size change.
        assert_eq!(resize_edges(before, Rect::new(100, 100, 500, 800)), None);
        // Moved and rescaled (DPI change): every edge moved.
        assert_eq!(resize_edges(before, Rect::new(1200, 100, 625, 1000)), None);
    }
}

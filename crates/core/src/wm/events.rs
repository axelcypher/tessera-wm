//! Handling of platform events.

use crate::event::Event;
use crate::geometry::{Direction, Point, Rect};
use crate::layout::{LayoutContext, resize};
use crate::model::{Container, FloatingWindow};
use crate::navigation::index_at;
use crate::rules::Enforce;
use crate::window::{WindowId, WindowInfo};

use super::{DRAG_NOISE_PX, Location, MinimizedFrom, PendingKind, WindowManager};

impl WindowManager {
    pub(super) fn on_event(&mut self, event: Event) {
        match event {
            Event::WindowShown(info) => self.on_shown(info),
            Event::Recheck(info) => {
                self.rechecking.remove(&info.id);
                if !self.windows.contains_key(&info.id) {
                    // Mark as already rechecked so the slow-start option does not loop.
                    self.rechecking.insert(info.id);
                    if !self.try_manage(info.clone(), false) {
                        self.rechecking.remove(&info.id);
                    }
                }
            }
            Event::WindowHidden(info) => self.on_hidden(&info),
            Event::WindowDestroyed(w) => self.on_destroyed(w),
            Event::WindowMinimized(info) => self.on_minimized(&info),
            Event::WindowRestored(info) => self.on_restored(info),
            Event::WindowFocused(info) => self.on_focused(info),
            Event::WindowTitleChanged(info) => self.on_title_changed(info),
            Event::MoveResizeStarted(w) => {
                if self.windows.contains_key(&w) {
                    self.dragging = Some(w);
                }
            }
            Event::MoveResizeEnded { window, rect, cursor } => self.on_move_resize_end(window, rect, cursor),
            Event::MonitorsChanged(infos) => self.on_monitors_changed(infos),
            Event::MouseEnteredWindow(w) => self.on_mouse_entered(w),
        }
    }

    fn update_info(&mut self, info: &WindowInfo) {
        if let Some(m) = self.windows.get_mut(&info.id) {
            let rect = m.info.rect;
            m.info = info.clone();
            // Keep the last applied rectangle as the reference; reported rectangles of hidden
            // windows can be stale.
            if info.rect.is_empty() {
                m.info.rect = rect;
            }
        }
    }

    fn on_shown(&mut self, info: WindowInfo) {
        let w = info.id;
        let managed = self.windows.contains_key(&w);
        // Expectations are consumed first so that a stale notification still settles the
        // bookkeeping of the show that caused it.
        if managed && self.consume(w, PendingKind::Show) {
            self.update_info(&info);
            return;
        }
        if !info.flags.visible || info.flags.minimized {
            // Stale notification (hidden again) or shown in the minimized state; a restore
            // event follows when the window really appears.
            if managed {
                self.update_info(&info);
            }
            return;
        }
        if !managed {
            self.try_manage(info, false);
            return;
        }
        self.update_info(&info);
        // The window showed itself.
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            self.restore_minimized(w);
            return;
        }
        self.known_visible.insert(w, true);
        self.enforce_rules(w);
        if !self.is_desired_visible(w) {
            self.on_self_activation(w);
        }
    }

    /// A window on an inactive workspace made itself visible.
    fn on_self_activation(&mut self, w: WindowId) {
        if self.settings.general.follow_activation && self.locate(w).and_then(|l| l.workspace()).is_some() {
            self.focus_location_of(w);
            self.request_focus(Some(w), false);
        }
        // Otherwise reconciliation hides it again because `known_visible` is now true.
    }

    fn on_hidden(&mut self, info: &WindowInfo) {
        let w = info.id;
        if !self.windows.contains_key(&w) {
            if !info.flags.visible {
                self.rechecking.remove(&w);
                if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == w) {
                    fg.flags.visible = false;
                }
            }
            return;
        }
        if self.consume(w, PendingKind::Hide) {
            return;
        }
        if info.flags.visible {
            // Stale notification: the window is visible again.
            return;
        }
        if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == w) {
            fg.flags.visible = false;
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            // We never hide minimized windows, so the application hid it (minimized to tray).
            tracing::debug!(window = %w, "minimized window hid itself; no longer managed");
            self.forget(w);
            self.changed("window-unmanaged");
            return;
        }
        // With minimize-hiding Tessera never hides windows itself, so any hide is the
        // application's doing. With hide-hiding a hide of a window we want hidden is most likely
        // our own (its expectation expired), so it is only recorded.
        let ours_possible = self.settings.general.window_hiding == crate::settings::HidingBehaviour::Hide;
        if self.is_desired_visible(w) || !ours_possible {
            // The application hid its own window (closed to tray, multi-window apps).
            tracing::debug!(window = %w, "window hid itself; no longer managed");
            let was_focused = self.focused_window() == Some(w);
            self.forget(w);
            if was_focused {
                self.request_focus(None, false);
            }
            self.changed("window-unmanaged");
        } else {
            self.known_visible.insert(w, false);
        }
    }

    fn on_destroyed(&mut self, w: WindowId) {
        self.rechecking.remove(&w);
        self.unmanaged.remove(&w);
        if !self.windows.contains_key(&w) {
            if self.foreground.as_ref().is_some_and(|f| f.id == w) {
                self.foreground = None;
                self.changed("focus");
            }
            return;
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
    }

    fn on_minimized(&mut self, info: &WindowInfo) {
        let w = info.id;
        let managed = self.windows.contains_key(&w);
        if managed && self.consume(w, PendingKind::Minimize) {
            return;
        }
        if !info.flags.minimized {
            // Stale notification: the window was restored again.
            return;
        }
        if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == w) {
            fg.flags.minimized = true;
        }
        if !managed {
            return;
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            return;
        }
        let was_focused = self.focused_window() == Some(w);
        let from =
            match self.locate(w) {
                Some(Location::Tiled { monitor, workspace, container, .. }) => self
                    .monitors
                    .get(monitor)
                    .map(|m| MinimizedFrom { monitor_id: m.info.id.clone(), workspace, container, floating: false }),
                Some(Location::Floating { monitor, workspace, .. }) => self
                    .monitors
                    .get(monitor)
                    .map(|m| MinimizedFrom { monitor_id: m.info.id.clone(), workspace, container: 0, floating: true }),
                Some(Location::Sticky(_) | Location::Scratchpad(_)) | None => None,
            };
        let Some(from) = from else {
            // Sticky/scratchpad windows that get minimized are released.
            self.forget(w);
            self.changed("window-unmanaged");
            return;
        };
        self.detach(w);
        self.known_visible.insert(w, false);
        self.applied.remove(&w);
        if let Some(m) = self.windows.get_mut(&w) {
            m.minimized = Some(from);
        }
        if was_focused {
            self.request_focus(None, false);
        }
        self.changed("window-minimized");
    }

    fn on_restored(&mut self, info: WindowInfo) {
        let w = info.id;
        let managed = self.windows.contains_key(&w);
        if managed && self.consume(w, PendingKind::Restore) {
            self.update_info(&info);
            return;
        }
        if info.flags.minimized || !info.flags.visible {
            // Stale notification: the window was minimized or hidden again in the meantime.
            return;
        }
        if !managed {
            self.try_manage(info, false);
            return;
        }
        self.update_info(&info);
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            self.restore_minimized(w);
        } else {
            // Restored from our own minimize-hiding while on an inactive workspace.
            self.known_visible.insert(w, true);
            if !self.is_desired_visible(w) {
                self.on_self_activation(w);
            }
        }
    }

    /// Puts a user-minimized window back where it was.
    fn restore_minimized(&mut self, w: WindowId) {
        let Some(from) = self.windows.get_mut(&w).and_then(|m| m.minimized.take()) else { return };
        let mi = self.monitors.iter().position(|m| m.info.id == from.monitor_id).unwrap_or(self.focused_monitor);
        let wi = self.monitors.get(mi).map_or(0, |m| from.workspace.min(m.workspaces.len().saturating_sub(1)));
        if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
            if from.floating {
                ws.floating.push(FloatingWindow { id: w, pending_rect: None });
            } else {
                ws.insert_container(from.container, Container::new(w));
            }
        } else {
            // No monitors: drop the registry entry rather than keeping an unlocated window.
            self.windows.remove(&w);
            return;
        }
        self.known_visible.insert(w, true);
        self.focus_location_of(w);
        self.request_focus(Some(w), false);
        self.changed("window-restored");
    }

    fn on_focused(&mut self, info: Option<WindowInfo>) {
        let Some(info) = info else {
            if self.foreground.take().is_some() {
                self.changed("focus");
            }
            return;
        };
        let w = info.id;
        if !info.flags.visible || info.flags.minimized {
            // Stale activation of a window that is no longer visible.
            return;
        }
        let title_changed = self.foreground.as_ref().is_none_or(|f| f.id != w || f.title != info.title);
        self.foreground = Some(info.clone());
        if title_changed {
            self.changed("focus");
        }
        if !self.windows.contains_key(&w) {
            self.try_manage(info, false);
            if !self.windows.contains_key(&w) {
                return;
            }
        } else {
            self.update_info(&info);
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            return;
        }
        let visible = self.is_desired_visible(w);
        if !visible && self.known_visible.get(&w) == Some(&false) {
            // A stale activation of a window we hid in the meantime (new windows are activated
            // by Windows before a placement rule moves them to an inactive workspace). Genuine
            // self-activations of hidden windows arrive as show/restore events instead.
            self.request_focus(None, false);
            return;
        }
        if !visible && !self.settings.general.follow_activation {
            // Do not follow; reconciliation will re-hide the window and restore focus.
            self.request_focus(None, false);
            return;
        }
        if self.focused_window() != Some(w) || !visible {
            self.focus_location_of(w);
        }
        self.note_focus(w);
    }

    fn on_title_changed(&mut self, info: WindowInfo) {
        let w = info.id;
        if self.foreground.as_ref().is_some_and(|f| f.id == w) {
            if let Some(fg) = self.foreground.as_mut() {
                fg.title.clone_from(&info.title);
            }
            self.changed("title");
        }
        if !self.windows.contains_key(&w) {
            // Applications that only become eligible after setting their title.
            if info.flags.visible && !info.flags.minimized {
                self.try_manage(info, false);
            }
            return;
        }
        self.update_info(&info);
        if self.rules.has_title_conditions() {
            let outcome = self.rules.evaluate(&info);
            if let Some(m) = self.windows.get_mut(&w) {
                m.rule = outcome;
            }
            self.enforce_rules(w);
        }
    }

    /// Moves a window to its rule target if the rule is enforced permanently.
    fn enforce_rules(&mut self, w: WindowId) {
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
        let loc = self.detach(w);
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

    fn on_mouse_entered(&mut self, w: WindowId) {
        if !self.focus_follows_mouse || self.paused || self.dragging.is_some() {
            return;
        }
        if !self.windows.contains_key(&w) || !self.is_desired_visible(w) || self.focused_window() == Some(w) {
            return;
        }
        if self.windows.get(&w).is_some_and(|m| m.minimized.is_some()) {
            return;
        }
        self.focus_location_of(w);
        self.request_focus(Some(w), false);
    }

    fn on_move_resize_end(&mut self, w: WindowId, rect: Rect, cursor: Point) {
        self.dragging = None;
        let Some(loc) = self.locate(w) else { return };
        if let Some(m) = self.windows.get_mut(&w) {
            m.info.rect = rect;
            m.origin = None;
        }
        if self.paused {
            return;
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
    }

    fn tiled_drag_end(&mut self, w: WindowId, rect: Rect, cursor: Point, mi: usize, wi: usize, ci: usize) {
        let tiling =
            self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)).is_some_and(|ws| ws.tiling && !ws.monocle);
        let Some(before) = self.applied.remove(&w) else { return };
        if !tiling {
            return;
        }
        let resized =
            (rect.width - before.width).abs() > DRAG_NOISE_PX || (rect.height - before.height).abs() > DRAG_NOISE_PX;
        if resized {
            let edges = [
                (Direction::Left, before.x - rect.x),
                (Direction::Right, rect.right() - before.right()),
                (Direction::Up, before.y - rect.y),
                (Direction::Down, rect.bottom() - before.bottom()),
            ];
            let (area, _) = self.workspace_geometry(mi, wi);
            let custom = self.custom_layout_for(mi, wi);
            if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                let layout = ws.effective_layout().clone();
                for (edge, delta) in edges {
                    if delta.abs() <= DRAG_NOISE_PX {
                        continue;
                    }
                    let snapshot = ws.params.clone();
                    let ctx = LayoutContext {
                        layout: &layout,
                        custom: custom.as_ref(),
                        area,
                        count: ws.containers().len(),
                        params: &snapshot,
                        flip: ws.flip,
                        focused: ci,
                        scrolling_columns: self.settings.layout.scrolling_columns,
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
        let target_monitor = self.monitor_at(cursor).unwrap_or(mi);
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
        if let Some(target) = index_at(&rects, cursor) {
            if target != ci {
                if let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) {
                    ws.swap_containers(ci, target);
                    ws.set_focused(target);
                }
                self.changed("window-moved");
            }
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

    /// Removes a container from a workspace (resetting monocle if it becomes empty).
    pub(super) fn take_container(&mut self, mi: usize, wi: usize, ci: usize) -> Option<Container> {
        let ws = self.monitors.get_mut(mi)?.workspaces.get_mut(wi)?;
        let c = ws.remove_container(ci)?;
        if ws.containers().is_empty() {
            ws.monocle = false;
        }
        if ws.maximized.is_some_and(|m| c.contains(m)) {
            ws.maximized = None;
        }
        Some(c)
    }
}

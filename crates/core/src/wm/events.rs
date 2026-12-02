//! Handling of platform events.
//!
//! Every handler returns whether the state may have changed (`false` lets `take_effects` skip
//! reconciliation for the frequent no-op events: our own show/hide echoes, title changes of
//! unmanaged windows, mouse movement).

use std::collections::BTreeSet;

use crate::event::{Effect, Event};
use crate::geometry::{Direction, Point, Rect};
use crate::layout::{LayoutContext, resize};
use crate::model::{Container, FloatingWindow};
use crate::navigation::index_at;
use crate::rules::Enforce;
use crate::settings::HidingBehaviour;
use crate::window::{WindowId, WindowInfo};

use super::{DRAG_NOISE_PX, Location, MinimizedFrom, PendingKind, SlowStart, TOPMOST_GUARD_MS, WindowManager};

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
                    // The foreground window is not managed: keep what `manage` acts on up to date
                    // (maximized by the user meanwhile, for example).
                    if let Some(fg) = self.foreground.as_mut().filter(|f| f.id == info.id) {
                        *fg = info;
                    }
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

    /// Records only the reported visibility of a window (for notifications whose rectangle and
    /// state are not trusted, such as the echo of Tessera's own hide).
    fn note_visibility(&mut self, w: WindowId, info: &WindowInfo) {
        if let Some(m) = self.windows.get_mut(&w) {
            m.info.flags.visible = info.flags.visible;
        }
    }

    /// Stores fresh window information and synchronises the native maximized state.
    pub(super) fn update_info(&mut self, info: &WindowInfo) {
        let w = info.id;
        if !info.flags.maximized {
            self.unmaximizing.remove(&w);
            self.maximized_in_guard.remove(&w);
        }
        // A restore Tessera requested has not been applied yet: the report is stale. The stored
        // information keeps the reported state, so that the platform notices (and reports) the
        // moment the window really leaves the maximized state.
        let now = self.now_ms;
        let guarded = self.unmaximizing.get(&w).is_some_and(|until| *until >= now);
        let maximized = info.flags.maximized && !guarded;
        if guarded
            && info.flags.maximized
            && info.flags.visible
            && !info.flags.minimized
            && self.windows.contains_key(&w)
        {
            // Stale, or the user maximized it again: not positioned into a tile meanwhile (see
            // `apply_positions`).
            self.maximized_in_guard.insert(w);
        }
        let Some(m) = self.windows.get_mut(&w) else { return };
        let previous = m.info.clone();
        m.info = info.clone();
        // Tessera changed the always-on-top state a moment ago and the window's thread has not
        // carried the request out yet: the report is stale, not the application changing it back.
        if let Some(change) = self.topmost_state.get(&w)
            && info.flags.topmost != change.applied
            && now.saturating_sub(change.requested) < TOPMOST_GUARD_MS
        {
            m.info.flags.topmost = change.applied;
        }
        // Keep the last applied rectangle as the reference; reported rectangles of hidden
        // windows can be stale.
        if info.rect.is_empty() {
            m.info.rect = previous.rect;
        }
        if info.flags.minimized {
            // A minimized window reports its iconic rectangle (at -32000, -32000) and is never
            // "zoomed": the state it returns to lives in its placement. Keep the last known
            // rectangle and state.
            m.info.rect = previous.rect;
            m.info.flags.maximized = previous.flags.maximized;
            m.info.flags.fullscreen = previous.flags.fullscreen;
            return;
        }
        if !info.flags.visible {
            return;
        }
        let native = maximized || info.flags.fullscreen;
        // Only tiled windows are positioned by Tessera; a maximized floating window is left alone.
        let Some(Location::Tiled { monitor: mi, workspace: wi, .. }) = self.locate(w) else { return };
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
                    if self.windows.get(&previous).is_some_and(|p| p.info.flags.fullscreen) {
                        // A fullscreen window cannot be asked to leave fullscreen; it is tiled.
                        self.applied.remove(&previous);
                    } else {
                        // Natively maximized, also if its report has not arrived yet (Tessera
                        // maximized it a moment ago with `toggle-maximize`).
                        self.restore_native(previous);
                    }
                }
                self.changed("maximize");
            }
            (false, false) if previous.flags.fullscreen || previous.flags.maximized => {
                // Left fullscreen or the maximized state while it was tiled without the marker
                // (another window of the workspace has it): the window returns to a frame of
                // its own, not to its tile. Tile it again.
                self.applied.remove(&w);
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
                if info.flags.visible {
                    // Its application showed it again while it is on another virtual desktop:
                    // an earlier hide of the application (`on_hidden`) is no longer in effect,
                    // or the window would be released when it comes back.
                    self.app_hidden.remove(&w);
                }
                return false;
            }
            self.unpark(w, &info);
            return true;
        }
        if managed && info.flags.visible && info.flags.cloaked && self.locate(w).is_some() {
            // Shown (e.g. by Tessera as the next window of a stack) while the shell keeps it on
            // another virtual desktop: it must not hold a tile and the focus here.
            self.consume(w, PendingKind::Show);
            if self.hide_outstanding(w) {
                // Stale: visible only until Tessera's hide request, issued after this show, is
                // processed. The window stays where it is, hidden by Tessera (also on another
                // virtual desktop); it is parked when a show of Tessera's makes it visible.
                self.update_info(&info);
                return false;
            }
            // It is shown now (also if Tessera had hidden it and its application showed it).
            self.known_visible.insert(w, true);
            self.self_hidden.remove(&w);
            self.app_hidden.remove(&w);
            return self.park(w);
        }
        if managed && info.flags.visible {
            // The application showed the window again (see `on_hidden`).
            self.app_hidden.remove(&w);
        }
        // Minimize-hiding kept it minimized and its application hid it on top: released
        // (`release_app_hidden`), or Tessera's show was skipped because the window was invisible
        // (see `adopt_released_minimized`). The minimize was Tessera's, so it is undone once the
        // application shows the window again (`SW_SHOW` keeps it minimized); the restore manages
        // the window (again).
        if info.flags.visible && self.released_minimized.get(&w).is_some_and(|identity| identity.matches(&info)) {
            self.released_minimized.remove(&w);
            if info.flags.minimized {
                tracing::debug!(window = %w, "application showed a window Tessera had minimized; restoring it");
                self.effects.push(Effect::Restore(w));
                return false;
            }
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
                if info.flags.visible
                    && !self.hide_outstanding(w)
                    && self.self_hidden.get(&w) == Some(&HidingBehaviour::Hide)
                {
                    // Shown in the minimized state (its application showed the window Tessera hid
                    // with `SW_HIDE`, and the user minimized it): that hide is no longer in
                    // effect. A later hide notification is the application's, and a minimize the
                    // user's; taking it for one of a window hidden with `SW_HIDE` would show the
                    // window again, also after its application hid it again. (Only if the window
                    // is visible now: a stale notification may also predate Tessera's hide.)
                    self.self_hidden.remove(&w);
                }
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
            // The echo of Tessera's own hide. The stored state must say "not visible", or the
            // next show would not be expected and would look like the window showing itself.
            self.note_visibility(w, info);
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
            self.note_visibility(w, info);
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
        self.titlebar_state.remove(&w);
        self.topmost_state.remove(&w);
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
        let parked = self.windows.get(&w).is_some_and(|m| m.parked.is_some());
        if parked
            && self.self_hidden.get(&w) == Some(&HidingBehaviour::Minimize)
            && self.known_visible.get(&w) == Some(&false)
        {
            // Minimize-hiding minimized it before the shell moved it to another virtual
            // desktop: the late echo of Tessera's own minimize (its expectation may have
            // expired), not a minimize of the user's. It stays parked.
            return false;
        }
        if let Some(m) = self.windows.get_mut(&w)
            && let Some(spot) = m.parked.take()
        {
            // Minimized while on another virtual desktop (Tessera does not touch parked
            // windows): it returns to its place when it is restored, not when it is uncloaked.
            m.minimized = Some(spot);
            self.parked_maximized.remove(&w);
            m.info.flags.minimized = true;
            self.known_visible.insert(w, false);
            self.self_hidden.remove(&w);
            self.changed("window-minimized");
            return true;
        }
        let minimized_by_tessera = match self.self_hidden.get(&w) {
            Some(HidingBehaviour::Minimize) => true,
            // Hidden with `SW_HIDE` (also if minimize-hiding was switched on since): Tessera
            // did not minimize it.
            Some(HidingBehaviour::Hide) => false,
            None => self.settings.general.window_hiding == HidingBehaviour::Minimize,
        };
        if minimized_by_tessera && self.known_visible.get(&w) == Some(&false) {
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
            self.set_scratchpad_visible(None);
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
            Location::Scratchpad(_) => {
                return Some(MinimizedFrom::Scratchpad { visible: self.scratchpad_visible == Some(w) });
            }
        };
        let m = self.monitors.get(monitor)?;
        let ws = m.workspaces.get(workspace);
        let stack = ws
            .filter(|_| !floating)
            .and_then(|ws| ws.containers().get(container))
            .map(Container::windows)
            .filter(|windows| windows.len() > 1)
            .map(<[WindowId]>::to_vec)
            .unwrap_or_default();
        Some(MinimizedFrom::Workspace {
            workspace_uid: ws.map_or(0, |ws| ws.uid.get()),
            monitor_id: m.info.id.clone(),
            workspace,
            container,
            floating,
            stack,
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
        let Some(mut from) = self.windows.get_mut(&w).and_then(|m| m.minimized.take()) else { return };
        // Hidden in the scratchpad (not shown) before: shown like `toggle-scratchpad` shows it.
        let mut show_hidden = false;
        if let MinimizedFrom::Scratchpad { visible } = &mut from {
            // Restored from the taskbar: it becomes the visible scratchpad window.
            show_hidden = !*visible;
            *visible = true;
        }
        if !self.place_back(w, from) {
            // No monitors: drop the registry entry rather than keeping an unlocated window.
            self.windows.remove(&w);
            return;
        }
        if show_hidden {
            self.show_scratchpad(w);
        }
        if self.scratchpad_visible == Some(w) {
            self.scratchpad_focus_from_foreground();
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
        if self.locate(w).is_some() {
            // Already in the tree (defensive): a second entry would break the layout.
            tracing::warn!(window = %w, "window to put back is already located");
            return true;
        }
        match from {
            MinimizedFrom::Sticky => self.sticky.push(w),
            MinimizedFrom::Scratchpad { visible } => {
                // Back from another desktop as it was (shown or hidden in the scratchpad).
                self.scratchpad.push(w);
                if visible {
                    self.set_scratchpad_visible(Some(w));
                }
            }
            MinimizedFrom::Workspace { workspace_uid, monitor_id, workspace, container, floating, stack } => {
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
                let snapshot = if by_identity.is_some() {
                    self.park_snapshots.get(&workspace_uid).filter(|s| s.iter().any(|(c, _)| c.contains(&w))).cloned()
                } else {
                    None
                };
                // The park snapshot (it also knows which window was in front) applies while a
                // stack mate of it is tiled on this workspace; otherwise the window goes back into
                // its stack, wherever the stack is now (the user may have moved it, and the
                // snapshot may be one another window of the workspace left before that).
                let mate_here = |x: &WindowId| {
                    *x != w
                        && matches!(self.locate(*x), Some(Location::Tiled { monitor, workspace, .. })
                            if monitor == mi && workspace == wi)
                };
                let snapshot_applies =
                    snapshot.as_ref().is_some_and(|s| s.iter().any(|(c, _)| c.contains(&w) && c.iter().any(mate_here)));
                if !floating && !snapshot_applies && self.join_stack(w, &stack) {
                    return true;
                }
                let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else {
                    return false;
                };
                if floating {
                    ws.floating.push(FloatingWindow { id: w, pending_rect: None });
                } else if let Some(snapshot) = snapshot {
                    insert_by_snapshot(ws, w, &snapshot);
                } else {
                    ws.insert_container(container, Container::new(w));
                }
            }
        }
        true
    }

    /// Puts `w` back into the stack it left (`stack`: the windows of that stack then, in order):
    /// into the tiled container of the first former mate that is still tiled, after the windows
    /// that came before it. `false` if no mate is tiled, or only on a workspace without tiling
    /// (it draws no stackbars: the window in front would be out of reach).
    fn join_stack(&mut self, w: WindowId, stack: &[WindowId]) -> bool {
        let Some(si) = stack.iter().position(|x| *x == w) else { return false };
        let target = stack.iter().filter(|x| **x != w).find_map(|x| match self.locate(*x) {
            Some(Location::Tiled { monitor, workspace, container, .. }) => Some((monitor, workspace, container)),
            _ => None,
        });
        let Some((mi, wi, ci)) = target else { return false };
        let Some(ws) = self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)) else { return false };
        if !ws.tiling {
            return false;
        }
        let Some(c) = ws.container_mut(ci) else { return false };
        let earlier = |x: &WindowId| stack.iter().position(|m| m == x).is_some_and(|p| p < si);
        let at = c.windows().iter().rposition(earlier).map_or(0, |i| i + 1);
        c.insert(at, w);
        true
    }

    /// The shell cloaked a managed window (it moved to, or stays on, another virtual desktop; a
    /// suspended app): it leaves the layout but keeps its place for when it comes back.
    pub(super) fn park(&mut self, w: WindowId) -> bool {
        if self.windows.get(&w).is_none_or(|m| m.minimized.is_some() || m.parked.is_some()) {
            return false;
        }
        let Some(spot) = self.minimized_from(w) else { return false };
        if let MinimizedFrom::Workspace { workspace_uid, floating: false, .. } = &spot {
            let snapshot = self.park_snapshot(*workspace_uid);
            if let Some(snapshot) = snapshot {
                self.park_snapshots.insert(*workspace_uid, snapshot);
            }
        }
        if self.scratchpad_visible == Some(w) {
            self.set_scratchpad_visible(None);
        }
        // The native maximization marker is kept for when the window comes back: a hidden
        // window (minimized by minimize-hiding) reports no maximization, so nothing would find it
        // again, and the window would be restored maximized into a tile.
        let marked = self
            .locate(w)
            .and_then(|l| l.workspace())
            .and_then(|(mi, wi)| self.monitors.get(mi).and_then(|m| m.workspaces.get(wi)))
            .is_some_and(|ws| ws.maximized == Some(w));
        if marked {
            self.parked_maximized.insert(w);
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

    /// The arrangement of a workspace for the park snapshot: its current containers plus the
    /// windows of it that are still parked, where the previous snapshot had them. Rebuilt every
    /// time a window of the workspace is parked, so it never brings back an older arrangement.
    fn park_snapshot(&self, workspace_uid: u64) -> Option<super::ParkSnapshot> {
        let ws = self.monitors.iter().flat_map(|m| &m.workspaces).find(|ws| ws.uid.get() == workspace_uid)?;
        Some(self.arrangement_with_parked(ws))
    }

    /// The containers of a workspace plus its tiled windows that are parked, at their place:
    /// where the park snapshot has them, else (no snapshot knows them, e.g. after a monitor
    /// came back) as a container of their own at their former index.
    pub(super) fn arrangement_with_parked(&self, ws: &crate::model::Workspace) -> super::ParkSnapshot {
        let workspace_uid = ws.uid.get();
        let mut out: super::ParkSnapshot =
            ws.containers().iter().map(|c| (c.windows().to_vec(), c.focused_window())).collect();
        let locked: BTreeSet<WindowId> =
            ws.containers().iter().filter(|c| c.locked).flat_map(|c| c.windows().iter().copied()).collect();
        let still_parked = |w: &WindowId| {
            self.windows.get(w).is_some_and(|m| {
                matches!(&m.parked, Some(MinimizedFrom::Workspace { workspace_uid: u, floating: false, .. }) if *u == workspace_uid)
            })
        };
        if let Some(previous) = self.park_snapshots.get(&workspace_uid) {
            for (windows, _) in previous {
                for w in windows {
                    if still_parked(w) && !out.iter().any(|(c, _)| c.contains(w)) {
                        insert_into_arrangement(&mut out, *w, previous, &locked);
                    }
                }
            }
        }
        for (w, m) in &self.windows {
            if let Some(MinimizedFrom::Workspace { workspace_uid: u, container, floating: false, .. }) = &m.parked
                && *u == workspace_uid
                && !out.iter().any(|(c, _)| c.contains(w))
            {
                out.insert((*container).min(out.len()), (vec![*w], *w));
            }
        }
        out
    }

    /// A parked window was uncloaked: it returns to its place.
    fn unpark(&mut self, w: WindowId, info: &WindowInfo) {
        let Some(from) = self.windows.get_mut(&w).and_then(|m| m.parked.take()) else { return };
        let marked = self.parked_maximized.remove(&w);
        if !self.place_back(w, from) {
            self.windows.remove(&w);
            return;
        }
        if self.scratchpad_visible == Some(w) {
            self.scratchpad_focus_from_foreground();
        }
        self.prune_park_snapshots();
        if marked {
            // It held the marker when it was parked: it gets it back if its workspace has none
            // (the window is still natively maximized); otherwise it leaves the maximized state.
            let ws = self
                .locate(w)
                .and_then(|l| match l {
                    Location::Tiled { monitor, workspace, .. } => Some((monitor, workspace)),
                    _ => None,
                })
                .and_then(|(mi, wi)| self.monitors.get_mut(mi).and_then(|m| m.workspaces.get_mut(wi)));
            match ws {
                Some(ws) if ws.maximized.is_none() => ws.maximized = Some(w),
                Some(_) => self.restore_native(w),
                None => {}
            }
        }
        self.update_info(info);
        // What is on screen now decides what the next reconciliation has to change.
        self.known_visible.insert(w, info.flags.visible && !info.flags.minimized);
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
        if self.windows.contains_key(&w) {
            self.update_info(&info);
        } else {
            self.try_manage(info.clone(), false);
        }
        // After `try_manage`: whether the window is managed tells a window of the scratchpad
        // window's own from another window of the same program.
        self.scratchpad_focus_changed(&info);
        if !self.windows.contains_key(&w) {
            return foreground_changed;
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

    /// The focus went to `new`: notes when the shown scratchpad window (or a window of its own,
    /// see [`Self::own_window_of`]) has it, and with `scratchpad.hide_on_focus_loss` hides the
    /// shown scratchpad window when it had the focus since it was shown and another window gets
    /// it. Reports that arrive before it had the focus (queued before `toggle-scratchpad` showed
    /// it, also right after it was hidden) are no loss, and a report without a window (a window of
    /// Tessera itself) changes nothing. The window keeps its place in the scratchpad, so
    /// `toggle-scratchpad` shows it again.
    fn scratchpad_focus_changed(&mut self, new: &WindowInfo) {
        let Some(v) = self.scratchpad_visible else { return };
        let Some(shown) = self.windows.get(&v).map(|m| &m.info) else { return };
        if new.id == v || self.own_window_of(shown, new) {
            self.scratchpad_focused = Some(v);
            return;
        }
        if !self.settings.scratchpad.hide_on_focus_loss || self.scratchpad_focused != Some(v) {
            return;
        }
        let window = shown.describe();
        tracing::debug!(%window, "the scratchpad window lost the focus; hiding it");
        self.set_scratchpad_visible(None);
        self.changed("scratchpad");
    }

    /// Whether `other` belongs to the window `of` for `scratchpad.hide_on_focus_loss`: a window of
    /// the same process that is owned (a dialog) or that Tessera does not manage (a popup or tool
    /// window), except the desktop and the taskbar. Another managed window of the same program
    /// (a second Terminal or browser window) is not: Windows Terminal, Explorer, browsers and
    /// Electron applications keep all their windows in one process. Limitation: a dialog of such
    /// another window also counts (`WindowInfo` does not tell which window owns it; that would
    /// need the root owner from the shell).
    fn own_window_of(&self, of: &WindowInfo, other: &WindowInfo) -> bool {
        /// Explorer's desktop and taskbar: windows of `explorer.exe` like its folder windows.
        const SHELL: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
        let same_process = other.pid == of.pid && other.process_started == of.process_started;
        let shell = SHELL.iter().any(|c| other.class.eq_ignore_ascii_case(c));
        same_process && (other.flags.owned || (!self.windows.contains_key(&other.id) && !shell))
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
        // The window the user works in, moved to a visible workspace, stays in view; moved out of
        // view, the focus stays on the workspace it leaves (like `send-to-workspace`).
        let was_focused = self.focused_window() == Some(w);
        let in_view = was_focused && self.is_workspace_visible(tm, tw);
        let loc = self.detach_for_move(w);
        // A tiled window of a stack group joins the group's stack on the target workspace.
        let joined = match (&loc, outcome.stack.as_deref()) {
            (Some(Location::Floating { .. }), _) | (_, None) => None,
            (_, Some(g)) => self
                .monitors
                .get(tm)
                .and_then(|m| m.workspaces.get(tw))
                .and_then(|ws| self.stack_group_container(ws, g, w)),
        };
        if let Some(ws) = self.monitors.get_mut(tm).and_then(|m| m.workspaces.get_mut(tw)) {
            match loc {
                Some(Location::Floating { .. }) => ws.floating.push(FloatingWindow { id: w, pending_rect: None }),
                _ => match joined.and_then(|ci| ws.container_mut(ci)) {
                    // In front if it has the focus and the stack is in view (it stays the window
                    // the user works in), else behind the window in front: what is shown, and the
                    // focus, do not change.
                    Some(c) if in_view => c.push(w),
                    Some(c) => c.insert(c.focused_index(), w),
                    None => {
                        let index = outcome.slot.unwrap_or(ws.containers().len());
                        ws.insert_container(index, Container::new(w));
                    }
                },
            }
        }
        if in_view {
            self.focus_location_of(w);
            self.request_focus(Some(w), false);
        } else if was_focused {
            self.request_focus(None, false);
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

/// Where `w` is in `snapshot`: the index of its container and its index in that container.
fn snapshot_position(snapshot: &super::ParkSnapshot, w: WindowId) -> Option<(usize, usize)> {
    snapshot.iter().enumerate().find_map(|(ci, (c, _))| c.iter().position(|x| *x == w).map(|si| (ci, si)))
}

/// The position of the first container whose snapshot rank (the lowest snapshot index of its
/// windows) comes after `ci`: a window that was in snapshot container `ci` goes before it.
fn insertion_point<'a>(
    containers: impl Iterator<Item = &'a [WindowId]>,
    ci: usize,
    snapshot: &super::ParkSnapshot,
) -> Option<usize> {
    containers
        .map(|c| c.iter().filter_map(|x| snapshot_position(snapshot, *x).map(|(i, _)| i)).min())
        .position(|rank| rank.is_some_and(|r| r > ci))
}

/// Inserts `w` into `ws` where it was in `snapshot` (the containers of the workspace, with its
/// parked windows, when a window of it was last parked): into the container of a former stack
/// mate (in front again if it was in front), else as a new container before the first
/// container that came after it. The order of the other containers is kept (the user may have
/// rearranged them meanwhile), except that locked containers return to their index of the
/// snapshot: a lock is a fixed position, and one that had to move while its neighbours were
/// away (the workspace shrank below its index) gets it back.
fn insert_by_snapshot(ws: &mut crate::model::Workspace, w: WindowId, snapshot: &super::ParkSnapshot) {
    let Some((ci, si)) = snapshot_position(snapshot, w) else { return };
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
    let pos =
        insertion_point(ws.containers().iter().map(Container::windows), ci, snapshot).unwrap_or(ws.containers().len());
    ws.insert_container_exact(pos, Container::new(w));
    restore_locked_from_snapshot(ws, snapshot);
}

/// Moves the locked containers of `ws` to their index in `snapshot`.
fn restore_locked_from_snapshot(ws: &mut crate::model::Workspace, snapshot: &super::ParkSnapshot) {
    let entries: Vec<(bool, &[WindowId])> = ws.containers().iter().map(|c| (c.locked, c.windows())).collect();
    if let Some(order) = locked_order(&entries, snapshot) {
        ws.reorder_containers(&order);
    }
}

/// The order that puts every locked container (`true`) at its index in `snapshot` (the lowest
/// snapshot container index of its windows) and keeps the others in their order; `None` if
/// there is nothing to move.
fn locked_order(containers: &[(bool, &[WindowId])], snapshot: &super::ParkSnapshot) -> Option<Vec<usize>> {
    let n = containers.len();
    let mut locked: Vec<(usize, usize)> = containers
        .iter()
        .enumerate()
        .filter(|(_, (is_locked, _))| *is_locked)
        .filter_map(|(i, (_, windows))| {
            let rank = windows.iter().filter_map(|x| snapshot_position(snapshot, *x).map(|(r, _)| r)).min()?;
            Some((rank.min(n.saturating_sub(1)), i))
        })
        .collect();
    if locked.is_empty() {
        return None;
    }
    locked.sort_unstable();
    let mut order: Vec<usize> = (0..n).filter(|i| !locked.iter().any(|(_, j)| j == i)).collect();
    for (target, i) in locked {
        order.insert(target.min(order.len()), i);
    }
    Some(order)
}

/// The same insertion on a snapshot-shaped arrangement (used to rebuild a park snapshot from
/// the current tree and the windows that are still parked). `locked` are the windows of the
/// tree's locked containers.
fn insert_into_arrangement(
    out: &mut super::ParkSnapshot,
    w: WindowId,
    snapshot: &super::ParkSnapshot,
    locked: &BTreeSet<WindowId>,
) {
    let Some((ci, si)) = snapshot_position(snapshot, w) else { return };
    let (mates, front) = &snapshot[ci];
    if let Some((windows, focused)) = out.iter_mut().find(|(c, _)| c.iter().any(|x| mates.contains(x))) {
        let before = windows.iter().filter(|x| mates.iter().position(|m| m == *x).is_some_and(|p| p < si)).count();
        windows.insert(before.min(windows.len()), w);
        if *front == w {
            *focused = w;
        }
        return;
    }
    let pos = insertion_point(out.iter().map(|(c, _)| c.as_slice()), ci, snapshot).unwrap_or(out.len());
    out.insert(pos, (vec![w], w));
    let entries: Vec<(bool, &[WindowId])> =
        out.iter().map(|(c, _)| (c.iter().any(|x| locked.contains(x)), c.as_slice())).collect();
    if let Some(order) = locked_order(&entries, snapshot) {
        let mut old: Vec<Option<(Vec<WindowId>, WindowId)>> = std::mem::take(out).into_iter().map(Some).collect();
        *out = order.iter().filter_map(|&i| old.get_mut(i).and_then(Option::take)).collect();
    }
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

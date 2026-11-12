//! Monitor topology handling: matching monitors to configuration, hot-plugging, and restoring
//! the windows of a monitor that comes back.

use crate::geometry::Rect;
use crate::model::{Container, FloatingWindow, Monitor, MonitorInfo, Workspace};
use crate::settings::{MonitorMatch, MonitorSettings};
use crate::snapshot::{SessionContainer, SessionMonitor, SessionWorkspace};
use crate::window::WindowId;

use super::{Detached, MinimizedFrom, Origin, WindowManager};

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

fn matches(info: &MonitorInfo, positional: usize, m: &MonitorMatch) -> bool {
    m.index.is_none_or(|i| i == positional)
        && m.id.as_deref().is_none_or(|id| contains_ci(&info.id, id))
        && m.name.as_deref().is_none_or(|n| contains_ci(&info.name, n))
        && m.serial.as_deref().is_none_or(|s| contains_ci(&info.serial, s))
}

/// Orders physical monitors and assigns configuration entries to them.
///
/// Monitors are first sorted by position (left to right, then top to bottom). Configuration
/// entries with explicit match criteria claim the first matching monitor; entries without
/// criteria take the remaining monitors in positional order. The result lists
/// `(index into infos, config index)` in final monitor order: configured monitors in
/// configuration order, followed by unconfigured monitors in positional order.
#[must_use]
pub fn assign_monitors(infos: &[MonitorInfo], configs: &[MonitorSettings]) -> Vec<(usize, Option<usize>)> {
    let mut positional: Vec<usize> = (0..infos.len()).collect();
    positional.sort_by_key(|i| (infos[*i].rect.x, infos[*i].rect.y, infos[*i].id.clone()));
    let pos_of = |info_idx: usize| positional.iter().position(|p| *p == info_idx).unwrap_or(usize::MAX);

    let mut assigned: Vec<Option<usize>> = vec![None; configs.len()];
    let mut taken = vec![false; infos.len()];
    for (ci, c) in configs.iter().enumerate() {
        if c.matcher.is_empty() {
            continue;
        }
        if let Some(&ii) = positional.iter().find(|ii| !taken[**ii] && matches(&infos[**ii], pos_of(**ii), &c.matcher))
        {
            taken[ii] = true;
            assigned[ci] = Some(ii);
        }
    }
    for (ci, c) in configs.iter().enumerate() {
        if !c.matcher.is_empty() {
            continue;
        }
        if let Some(&ii) = positional.iter().find(|ii| !taken[**ii]) {
            taken[ii] = true;
            assigned[ci] = Some(ii);
        }
    }
    let mut out: Vec<(usize, Option<usize>)> =
        assigned.iter().enumerate().filter_map(|(ci, ii)| ii.map(|ii| (ii, Some(ci)))).collect();
    out.extend(positional.iter().filter(|ii| !taken[**ii]).map(|ii| (*ii, None)));
    out
}

impl WindowManager {
    /// Creates the workspaces of a monitor from its configuration entry (or defaults).
    fn new_monitor(&self, info: MonitorInfo, config_index: Option<usize>) -> Monitor {
        let default_layout = &self.settings.layout.default;
        let cfg = config_index.and_then(|i| self.settings.monitors.get(i));
        let mut workspaces: Vec<Workspace> = match cfg {
            Some(c) if !c.workspaces.is_empty() => {
                c.workspaces.iter().map(|w| Workspace::from_settings(w, default_layout)).collect()
            }
            _ => self
                .settings
                .general
                .default_workspaces
                .iter()
                .map(|n| Workspace::new(n.clone(), default_layout.clone()))
                .collect(),
        };
        if workspaces.is_empty() {
            workspaces.push(Workspace::new("1", default_layout.clone()));
        }
        Monitor {
            info,
            alias: cfg.and_then(|c| c.name.clone()),
            config_index,
            work_area_offset: cfg.map(|c| c.work_area_offset).unwrap_or_default(),
            workspaces,
            focused_workspace: 0,
            last_focused_workspace: None,
        }
    }

    /// Applies the monitor section of the (possibly changed) configuration to live monitors.
    pub(super) fn reapply_monitor_config(&mut self) {
        let infos: Vec<MonitorInfo> = self.monitors.iter().map(|m| m.info.clone()).collect();
        let order = assign_monitors(&infos, &self.settings.monitors);
        let mut old: Vec<Option<Monitor>> = std::mem::take(&mut self.monitors).into_iter().map(Some).collect();
        let focused_id = infos.get(self.focused_monitor).map(|i| i.id.clone());
        let default_layout = self.settings.layout.default.clone();
        // Workspaces that minimized or parked windows return to.
        let referenced: std::collections::BTreeSet<u64> = self
            .windows
            .values()
            .filter_map(|m| match m.minimized.as_ref().or(m.parked.as_ref()) {
                Some(MinimizedFrom::Workspace { workspace_uid, .. }) => Some(*workspace_uid),
                _ => None,
            })
            .collect();
        for (ii, ci) in order {
            let Some(mut m) = old.get_mut(ii).and_then(Option::take) else { continue };
            let cfg = ci.and_then(|i| self.settings.monitors.get(i)).cloned();
            m.config_index = ci;
            m.alias = cfg.as_ref().and_then(|c| c.name.clone());
            m.work_area_offset = cfg.as_ref().map(|c| c.work_area_offset).unwrap_or_default();
            let wanted: Vec<crate::settings::WorkspaceSettings> = match &cfg {
                Some(c) if !c.workspaces.is_empty() => c.workspaces.clone(),
                _ => self
                    .settings
                    .general
                    .default_workspaces
                    .iter()
                    .map(|n| crate::settings::WorkspaceSettings::named(n.clone()))
                    .collect(),
            };
            if !wanted.is_empty() {
                reconcile_workspaces(&mut m, &wanted, &default_layout, &referenced);
            }
            m.focused_workspace = m.focused_workspace.min(m.workspaces.len() - 1);
            if m.last_focused_workspace.is_some_and(|l| l >= m.workspaces.len()) {
                m.last_focused_workspace = None;
            }
            self.monitors.push(m);
        }
        self.focused_monitor =
            focused_id.and_then(|id| self.monitors.iter().position(|m| m.info.id == id)).unwrap_or(0);
    }

    pub(super) fn on_monitors_changed(&mut self, infos: Vec<MonitorInfo>) {
        if infos.is_empty() {
            // Happens transiently while displays sleep or the GPU driver resets; keep everything.
            tracing::debug!("ignoring empty monitor list");
            return;
        }
        let order = assign_monitors(&infos, &self.settings.monitors);
        let focused_id = self.monitors.get(self.focused_monitor).map(|m| m.info.id.clone());
        let mut old: Vec<Monitor> = std::mem::take(&mut self.monitors);
        let mut new_monitors: Vec<Monitor> = Vec::with_capacity(order.len());
        let mut reattach: Vec<(usize, Detached)> = Vec::new();

        for (ii, ci) in order {
            let info = infos[ii].clone();
            if let Some(pos) = old.iter().position(|m| m.info.id == info.id) {
                let mut m = old.remove(pos);
                m.info = info;
                if m.config_index != ci {
                    let cfg = ci.and_then(|i| self.settings.monitors.get(i));
                    m.alias = cfg.and_then(|c| c.name.clone());
                    m.work_area_offset = cfg.map(|c| c.work_area_offset).unwrap_or_default();
                    m.config_index = ci;
                }
                new_monitors.push(m);
            } else if let Some(pos) = self.detached.iter().position(|d| d.blueprint.id == info.id) {
                let d = self.detached.remove(pos);
                let mut m = self.new_monitor(info, ci.or(d.config_index));
                m.alias = m.alias.or_else(|| d.alias.clone());
                reattach.push((new_monitors.len(), d));
                new_monitors.push(m);
            } else {
                tracing::info!(monitor = %info.name, id = %info.id, "monitor connected");
                new_monitors.push(self.new_monitor(info, ci));
            }
        }

        self.monitors = new_monitors;
        self.focused_monitor = focused_id
            .and_then(|id| self.monitors.iter().position(|m| m.info.id == id))
            .or_else(|| self.monitors.iter().position(|m| m.info.primary))
            .unwrap_or(0);

        // Monitors that disappeared: keep a blueprint and migrate their windows. This happens
        // before reattaching so that windows living on a vanished monitor can be pulled back to
        // a returning monitor in the same change.
        for m in old {
            tracing::info!(monitor = %m.info.name, id = %m.info.id, "monitor disconnected; migrating its windows");
            self.detach_monitor(m);
        }
        for (mi, d) in reattach {
            tracing::info!(id = %d.blueprint.id, "monitor reconnected; restoring its workspaces");
            self.reattach_monitor(mi, &d.blueprint);
        }
        self.rescue_offscreen_windows();
        self.applied.clear();
        self.force_decorations = true;
        self.changed("monitors");
    }

    /// Index of the monitor that receives windows of disconnected monitors.
    fn fallback_monitor(&self) -> usize {
        self.monitors.iter().position(|m| m.info.primary).unwrap_or(0)
    }

    /// Converts a workspace to its persisted form.
    pub(super) fn workspace_blueprint(ws: &Workspace) -> SessionWorkspace {
        SessionWorkspace {
            name: ws.name.clone(),
            layout: ws.layout.clone(),
            layout_overridden: ws.layout_overridden,
            params: ws.params.clone(),
            flip: ws.flip,
            monocle: ws.monocle,
            tiling: ws.tiling,
            container_padding: ws.container_padding,
            workspace_padding: ws.workspace_padding,
            containers: ws
                .containers()
                .iter()
                .map(|c| SessionContainer { windows: c.windows().to_vec(), focused: c.focused_index() })
                .collect(),
            focused: ws.focused_index(),
            floating: ws.floating.iter().map(|f| f.id).collect(),
        }
    }

    /// Like [`Self::workspace_blueprint`], with the windows of the workspace that are parked on
    /// another virtual desktop at their place (in their stack, or floating), so that they find
    /// it again after a restart or when their monitor comes back.
    pub(super) fn blueprint_with_parked(&self, ws: &Workspace) -> SessionWorkspace {
        let mut blueprint = Self::workspace_blueprint(ws);
        let uid = ws.uid.get();
        let parked_here = |floating: bool| {
            self.windows.iter().filter(move |(_, m)| {
                matches!(&m.parked, Some(MinimizedFrom::Workspace { workspace_uid, floating: f, .. })
                    if *workspace_uid == uid && *f == floating)
            })
        };
        if parked_here(false).next().is_some() {
            let arrangement = self.arrangement_with_parked(ws);
            let focused = ws.containers().get(ws.focused_index()).map(Container::focused_window);
            blueprint.focused = focused
                .and_then(|f| arrangement.iter().position(|(windows, _)| windows.contains(&f)))
                .unwrap_or(blueprint.focused);
            blueprint.containers = arrangement
                .into_iter()
                .map(|(windows, front)| {
                    let focused = windows.iter().position(|w| *w == front).unwrap_or(0);
                    SessionContainer { windows, focused }
                })
                .collect();
        }
        blueprint.floating.extend(parked_here(true).map(|(w, _)| *w));
        blueprint
    }

    /// Moves the windows of a disconnected monitor to the fallback monitor (same workspace
    /// index where possible) and remembers the layout for when the monitor returns.
    fn detach_monitor(&mut self, mut m: Monitor) {
        let blueprint = SessionMonitor {
            id: m.info.id.clone(),
            focused_workspace: m.focused_workspace,
            workspaces: m.workspaces.iter().map(|ws| self.blueprint_with_parked(ws)).collect(),
        };
        // Windows of the monitor that are parked on another virtual desktop return with it
        // (`reattach_monitor`), also if they come back while it is disconnected.
        let uids: std::collections::BTreeSet<u64> = m.workspaces.iter().map(|ws| ws.uid.get()).collect();
        let origin = Origin { monitor_id: m.info.id.clone() };
        for entry in self.windows.values_mut() {
            if let Some(MinimizedFrom::Workspace { workspace_uid, .. }) = &entry.parked
                && uids.contains(workspace_uid)
            {
                entry.origin.get_or_insert_with(|| origin.clone());
            }
        }
        let mut maximized = Vec::new();
        let contents: Vec<(Vec<Container>, Vec<WindowId>)> = m
            .workspaces
            .iter_mut()
            .map(|ws| {
                maximized.extend(ws.maximized.take());
                let (containers, floating) = ws.drain();
                (containers, floating.into_iter().map(|f| f.id).collect())
            })
            .collect();
        self.migrate_to_fallback(&m.info.id, contents);
        for w in maximized {
            self.restore_native(w);
        }
        // User-minimized windows keep pointing at the old monitor id; they are restored to the
        // fallback monitor if it never comes back (see `restore_minimized`).
        self.detached.retain(|d| d.blueprint.id != blueprint.id);
        self.detached.push(Detached { blueprint, alias: m.alias.clone(), config_index: m.config_index });
    }

    /// Places the windows of a vanished monitor on the fallback monitor, workspace by workspace
    /// (same index where possible, else the focused workspace), and tags them with their origin
    /// so they return when the monitor is connected again.
    pub(super) fn migrate_to_fallback(&mut self, monitor_id: &str, workspaces: Vec<(Vec<Container>, Vec<WindowId>)>) {
        if self.monitors.is_empty() {
            return;
        }
        let origin = Origin { monitor_id: monitor_id.to_owned() };
        let fb = self.fallback_monitor();
        let area = self.monitor_area(fb);
        for (wi, (containers, floating)) in workspaces.into_iter().enumerate() {
            let target_wi =
                if self.monitors[fb].workspaces.len() > wi { wi } else { self.monitors[fb].focused_workspace };
            for w in containers.iter().flat_map(|c| c.windows().iter()).chain(floating.iter()) {
                if let Some(entry) = self.windows.get_mut(w) {
                    // A window that already came from another vanished monitor keeps its home.
                    entry.origin.get_or_insert_with(|| origin.clone());
                }
            }
            let rects: Vec<Option<Rect>> = floating.iter().map(|w| self.window_rect(*w)).collect();
            let Some(target) = self.monitors[fb].workspaces.get_mut(target_wi) else { continue };
            for c in containers {
                let len = target.containers().len();
                target.insert_container(len, c);
            }
            for (id, rect) in floating.into_iter().zip(rects) {
                target
                    .floating
                    .push(FloatingWindow { id, pending_rect: rect.map(|r| area.centered(r.width, r.height)) });
            }
        }
    }

    /// Brings sticky and floating windows whose rectangle is no longer on any monitor (or no
    /// longer on their own monitor) back into view.
    pub(super) fn rescue_offscreen_windows(&mut self) {
        if self.monitors.is_empty() {
            return;
        }
        let fb = self.fallback_monitor();
        for w in self.sticky.clone() {
            if let Some(r) = self.window_rect(w)
                && self.monitors.iter().all(|m| m.info.rect.intersection_area(&r) == 0)
            {
                let target = self.monitor_area(fb).centered(r.width, r.height);
                self.queue_position(w, target);
            }
        }
        for mi in 0..self.monitors.len() {
            let monitor_rect = self.monitors[mi].info.rect;
            let area = self.monitor_area(mi);
            let rects: Vec<(usize, usize, Rect)> = self.monitors[mi]
                .workspaces
                .iter()
                .enumerate()
                .flat_map(|(wi, ws)| ws.floating.iter().enumerate().map(move |(fi, f)| (wi, fi, f.id)))
                .filter_map(|(wi, fi, id)| self.window_rect(id).map(|r| (wi, fi, r)))
                .filter(|(_, _, r)| monitor_rect.intersection_area(r) == 0)
                .collect();
            for (wi, fi, r) in rects {
                if let Some(f) = self.monitors[mi].workspaces.get_mut(wi).and_then(|ws| ws.floating.get_mut(fi))
                    && f.pending_rect.is_none()
                {
                    f.pending_rect = Some(area.centered(r.width, r.height));
                }
            }
        }
    }

    /// Restores a blueprint onto monitor `mi`, pulling back every window that still carries the
    /// monitor as its origin.
    pub(super) fn reattach_monitor(&mut self, mi: usize, blueprint: &SessionMonitor) {
        let monitor_id = blueprint.id.clone();
        let default_layout = self.settings.layout.default.clone();

        // Pass 1: pull every window that still belongs here out of the live tree (wherever it
        // is, including this monitor after a migration). Windows that are out of the tree
        // (minimized by the user, or parked on another virtual desktop) stay out; they return
        // to their workspace here when they come back (`away` below).
        let mut away: Vec<(WindowId, usize, usize, bool)> = Vec::new();
        let restored: Vec<(Vec<Container>, Vec<WindowId>)> = blueprint
            .workspaces
            .iter()
            .enumerate()
            .map(|(wi, bw)| {
                let mut containers = Vec::new();
                for sc in &bw.containers {
                    let mut windows = Vec::new();
                    for w in &sc.windows {
                        if self.away_from_origin(*w, &monitor_id) {
                            away.push((*w, wi, containers.len(), false));
                        } else if self.take_if_origin(*w, &monitor_id) {
                            windows.push(*w);
                        }
                    }
                    containers.extend(Container::from_windows(windows, sc.focused));
                }
                let mut floating = Vec::new();
                for w in &bw.floating {
                    if self.away_from_origin(*w, &monitor_id) {
                        away.push((*w, wi, 0, true));
                    } else if self.take_if_origin(*w, &monitor_id) {
                        floating.push(*w);
                    }
                }
                (containers, floating)
            })
            .collect();

        // Pass 2: rebuild the workspaces. Windows that remain in this monitor's workspaces
        // (migrated here from other vanished monitors) are kept after the restored ones.
        let Some(m) = self.monitors.get_mut(mi) else { return };
        let mut current: Vec<Workspace> = std::mem::take(&mut m.workspaces);
        let mut workspaces: Vec<Workspace> = Vec::new();
        for (wi, (bw, (containers, floating))) in blueprint.workspaces.iter().zip(restored).enumerate() {
            let mut ws = if wi < current.len() {
                std::mem::replace(&mut current[wi], Workspace::new("", default_layout.clone()))
            } else {
                let mut ws = Workspace::new(bw.name.clone(), default_layout.clone());
                ws.configured_layout = bw.layout.clone();
                ws
            };
            let kept_maximized = ws.maximized;
            let (existing_containers, existing_floating) = ws.drain();
            ws.name.clone_from(&bw.name);
            ws.layout = bw.layout.clone();
            ws.layout_overridden = bw.layout_overridden;
            ws.params = bw.params.clone();
            ws.flip = bw.flip;
            ws.tiling = bw.tiling;
            ws.container_padding = bw.container_padding;
            ws.workspace_padding = bw.workspace_padding;
            for c in containers.into_iter().chain(existing_containers) {
                let len = ws.containers().len();
                ws.insert_container(len, c);
            }
            ws.floating.extend(floating.into_iter().map(|id| FloatingWindow { id, pending_rect: None }));
            ws.floating.extend(existing_floating);
            ws.set_focused(bw.focused);
            ws.monocle = bw.monocle && !ws.containers().is_empty();
            ws.maximized = kept_maximized.filter(|w| ws.contains(*w));
            workspaces.push(ws);
        }
        // Keep extra configured workspaces that the blueprint does not know about.
        if current.len() > workspaces.len() {
            workspaces.extend(current.drain(workspaces.len()..));
        }
        if workspaces.is_empty() {
            workspaces.push(Workspace::new("1", default_layout));
        }
        m.workspaces = workspaces;
        m.focused_workspace = blueprint.focused_workspace.min(m.workspaces.len() - 1);
        m.last_focused_workspace = None;

        // Minimized and parked windows of this monitor return to its restored workspaces.
        let uids: Vec<u64> = m.workspaces.iter().map(|ws| ws.uid.get()).collect();
        for (w, wi, container, floating) in away {
            let Some(workspace_uid) = uids.get(wi).copied() else { continue };
            let Some(mw) = self.windows.get_mut(&w) else { continue };
            if mw.parked.is_some()
                && !floating
                && !self.park_snapshots.contains_key(&workspace_uid)
                && let Some(bw) = blueprint.workspaces.get(wi)
            {
                // Its place in the stack, from the blueprint (see `place_back`).
                let snapshot = bw
                    .containers
                    .iter()
                    .filter_map(|sc| {
                        let front = sc.windows.get(sc.focused).or_else(|| sc.windows.first())?;
                        Some((sc.windows.clone(), *front))
                    })
                    .collect();
                self.park_snapshots.insert(workspace_uid, snapshot);
            }
            let stack = match mw.minimized.as_ref().or(mw.parked.as_ref()) {
                Some(MinimizedFrom::Workspace { stack, .. }) => stack.clone(),
                _ => Vec::new(),
            };
            let spot = MinimizedFrom::Workspace {
                workspace_uid,
                monitor_id: monitor_id.clone(),
                workspace: wi,
                container,
                floating,
                stack,
            };
            if mw.minimized.is_some() {
                mw.minimized = Some(spot);
            } else if mw.parked.is_some() {
                mw.parked = Some(spot);
            }
            mw.origin = None;
        }
    }

    /// Whether `w` is out of the tree (minimized or parked) and its origin is `monitor_id`.
    fn away_from_origin(&self, w: WindowId, monitor_id: &str) -> bool {
        self.windows.get(&w).is_some_and(|m| {
            (m.minimized.is_some() || m.parked.is_some())
                && m.origin.as_ref().is_some_and(|o| o.monitor_id == monitor_id)
        })
    }

    /// Detaches `w` from its current location if its origin is `monitor_id`.
    fn take_if_origin(&mut self, w: WindowId, monitor_id: &str) -> bool {
        let is_origin = self.windows.get(&w).is_some_and(|m| {
            m.minimized.is_none() && m.parked.is_none() && m.origin.as_ref().is_some_and(|o| o.monitor_id == monitor_id)
        });
        if !is_origin {
            return false;
        }
        self.detach_for_move(w);
        if let Some(m) = self.windows.get_mut(&w) {
            m.origin = None;
        }
        self.applied.remove(&w);
        true
    }
}

/// Applies the configured workspaces of a monitor. Existing workspaces are matched by name (a
/// workspace moved to another monitor keeps its windows wherever it is), a workspace renamed in
/// the configuration by its position. Workspaces that are not configured (created with
/// `new-workspace`, moved here from another monitor, or removed from the configuration) stay
/// after the configured ones as long as they contain windows.
fn reconcile_workspaces(
    m: &mut Monitor,
    wanted: &[crate::settings::WorkspaceSettings],
    default_layout: &crate::layout::Layout,
    referenced: &std::collections::BTreeSet<u64>,
) {
    let mut existing: Vec<Option<Workspace>> = std::mem::take(&mut m.workspaces).into_iter().map(Some).collect();
    let uid_at = |list: &[Option<Workspace>], i: Option<usize>| {
        i.and_then(|i| list.get(i)).and_then(Option::as_ref).map(|w| w.uid.get())
    };
    let focused_uid = uid_at(&existing, Some(m.focused_workspace));
    let last_uid = uid_at(&existing, m.last_focused_workspace);
    let wanted_names: Vec<&str> = wanted.iter().map(|w| w.name.as_str()).collect();
    let mut result = Vec::with_capacity(wanted.len());
    for (i, ws_cfg) in wanted.iter().enumerate() {
        let by_name = existing.iter().position(|e| e.as_ref().is_some_and(|e| e.name == ws_cfg.name));
        let by_position = || {
            existing
                .get(i)
                .and_then(Option::as_ref)
                .filter(|e| !wanted_names.iter().any(|n| e.name.eq_ignore_ascii_case(n)))
                .map(|_| i)
        };
        let ws = match by_name.or_else(by_position).and_then(|k| existing.get_mut(k)).and_then(Option::take) {
            Some(mut ws) => {
                ws.apply_settings(ws_cfg, default_layout);
                ws
            }
            None => Workspace::from_settings(ws_cfg, default_layout),
        };
        result.push(ws);
    }
    m.workspaces = result;
    for mut ws in existing.into_iter().flatten() {
        // Kept while it has windows, also windows that are away (minimized by the user or on
        // another virtual desktop) and return to it.
        if ws.is_empty() && !referenced.contains(&ws.uid.get()) {
            continue;
        }
        ws.name = m.unique_workspace_name(&ws.name, None);
        m.workspaces.push(ws);
    }
    let index_of = |uid: Option<u64>| uid.and_then(|u| m.workspaces.iter().position(|w| w.uid.get() == u));
    m.focused_workspace = index_of(focused_uid).unwrap_or(0);
    m.last_focused_workspace = index_of(last_uid);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    fn info(id: &str, name: &str, x: i32) -> MonitorInfo {
        MonitorInfo {
            id: id.into(),
            name: name.into(),
            serial: format!("SN-{id}"),
            rect: Rect::new(x, 0, 1920, 1080),
            work_area: Rect::new(x, 0, 1920, 1040),
            dpi: 96,
            primary: x == 0,
        }
    }

    #[test]
    fn positional_order_without_config() {
        let infos = vec![info("b", "B", 1920), info("a", "A", 0), info("c", "C", -1920)];
        assert_eq!(assign_monitors(&infos, &[]), vec![(2, None), (1, None), (0, None)]);
    }

    #[test]
    fn explicit_matchers_take_priority() {
        let infos = vec![info("left", "DELL", -1920), info("main", "LG ULTRAGEAR", 0)];
        let configs = vec![
            MonitorSettings::default(),
            MonitorSettings {
                matcher: MonitorMatch { name: Some("ultragear".into()), ..MonitorMatch::default() },
                ..MonitorSettings::default()
            },
        ];
        // Config 1 explicitly claims the LG; config 0 gets the remaining monitor.
        assert_eq!(assign_monitors(&infos, &configs), vec![(0, Some(0)), (1, Some(1))]);
        let by_index = vec![MonitorSettings {
            matcher: MonitorMatch { index: Some(1), ..MonitorMatch::default() },
            ..MonitorSettings::default()
        }];
        assert_eq!(assign_monitors(&infos, &by_index), vec![(1, Some(0)), (0, None)]);
        let serial = vec![MonitorSettings {
            matcher: MonitorMatch { serial: Some("sn-LEFT".into()), ..MonitorMatch::default() },
            ..MonitorSettings::default()
        }];
        assert_eq!(assign_monitors(&infos, &serial), vec![(0, Some(0)), (1, None)]);
    }

    #[test]
    fn unmatched_config_entries_are_skipped() {
        let infos = vec![info("a", "A", 0)];
        let configs = vec![
            MonitorSettings {
                matcher: MonitorMatch { id: Some("missing".into()), ..MonitorMatch::default() },
                ..MonitorSettings::default()
            },
            MonitorSettings::default(),
        ];
        assert_eq!(assign_monitors(&infos, &configs), vec![(0, Some(1))]);
    }
}

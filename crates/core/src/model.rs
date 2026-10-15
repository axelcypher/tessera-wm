//! The window tree: monitors own workspaces, workspaces own containers and floating windows,
//! containers own a stack of windows.
//!
//! The tree is the single source of truth for window locations. The container list and all focus
//! indices are private and only changed through helpers that keep the invariants (no empty
//! containers, focus indices in range). Plain per-workspace settings (layout, paddings, flags)
//! are public fields because any value of them is valid.

use serde::{Deserialize, Serialize};

use crate::geometry::{Rect, Sides};
use crate::layout::{Flip, Layout, LayoutParams};
use crate::settings::{LayoutRule, WorkspaceSettings};
use crate::window::WindowId;

/// A stack of windows sharing one tile. Only the focused window is visible.
///
/// Invariant: `windows` is never empty and `focused < windows.len()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    windows: Vec<WindowId>,
    focused: usize,
    /// A locked container keeps its index when other containers are inserted or removed.
    #[serde(default)]
    pub locked: bool,
}

impl Container {
    /// Creates a container holding a single window.
    #[must_use]
    pub fn new(window: WindowId) -> Self {
        Self { windows: vec![window], focused: 0, locked: false }
    }

    /// Builds a container from a list of windows; returns `None` for an empty list.
    #[must_use]
    pub fn from_windows(windows: Vec<WindowId>, focused: usize) -> Option<Self> {
        if windows.is_empty() {
            return None;
        }
        let focused = focused.min(windows.len() - 1);
        Some(Self { windows, focused, locked: false })
    }

    /// The windows of the stack, bottom to top.
    #[must_use]
    pub fn windows(&self) -> &[WindowId] {
        &self.windows
    }

    /// Index of the focused (visible) window of the stack.
    #[must_use]
    pub const fn focused_index(&self) -> usize {
        self.focused
    }

    /// The focused (visible) window of the stack.
    #[must_use]
    pub fn focused_window(&self) -> WindowId {
        // The invariant guarantees the index is valid; fall back defensively anyway.
        self.windows.get(self.focused).or_else(|| self.windows.first()).copied().unwrap_or_default()
    }

    /// Number of windows in the stack.
    #[must_use]
    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// Returns `true` if the container holds no windows (only transiently, see the invariant).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Returns `true` if the window is part of the stack.
    #[must_use]
    pub fn contains(&self, w: WindowId) -> bool {
        self.windows.contains(&w)
    }

    /// Stack index of a window, `None` if it is not part of the stack.
    #[must_use]
    pub fn position(&self, w: WindowId) -> Option<usize> {
        self.windows.iter().position(|x| *x == w)
    }

    /// Adds a window on top of the stack and focuses it.
    pub fn push(&mut self, w: WindowId) {
        if !self.contains(w) {
            self.windows.push(w);
        }
        if let Some(i) = self.position(w) {
            self.focused = i;
        }
    }

    /// Inserts a window at a stack position without changing focus.
    pub fn insert(&mut self, index: usize, w: WindowId) {
        if self.contains(w) {
            return;
        }
        let index = index.min(self.windows.len());
        self.windows.insert(index, w);
        if index <= self.focused && self.windows.len() > 1 {
            self.focused += 1;
        }
        self.focused = self.focused.min(self.windows.len() - 1);
    }

    /// Removes a window. Returns `true` if it was present. The container may become empty;
    /// the owning workspace is responsible for dropping empty containers.
    pub fn remove(&mut self, w: WindowId) -> bool {
        let Some(i) = self.position(w) else { return false };
        self.windows.remove(i);
        if self.windows.is_empty() {
            self.focused = 0;
        } else if i < self.focused || self.focused >= self.windows.len() {
            self.focused = self.focused.saturating_sub(1).min(self.windows.len() - 1);
        }
        true
    }

    /// Focuses a window of the stack. Returns `false` if it is not part of the stack.
    pub fn focus_window(&mut self, w: WindowId) -> bool {
        match self.position(w) {
            Some(i) => {
                self.focused = i;
                true
            }
            None => false,
        }
    }

    /// Focuses the window at a stack index. Returns `false` if the index is out of range.
    pub fn focus_index(&mut self, i: usize) -> bool {
        if i < self.windows.len() {
            self.focused = i;
            true
        } else {
            false
        }
    }

    /// Moves the focused window one position forward/backward in the stack (wrapping); it keeps
    /// the focus.
    pub fn cycle_focused_position(&mut self, cycle: crate::command::Cycle) {
        let len = self.windows.len();
        if len < 2 {
            return;
        }
        let from = self.focused.min(len - 1);
        let to = cycle.apply(from, len);
        let w = self.windows.remove(from);
        self.windows.insert(to, w);
        self.focused = to;
    }

    /// Takes all windows out of the container.
    pub fn drain(&mut self) -> Vec<WindowId> {
        self.focused = 0;
        std::mem::take(&mut self.windows)
    }
}

/// A floating window and its remembered geometry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FloatingWindow {
    /// The floating window.
    pub id: WindowId,
    /// Geometry to apply the next time the window becomes visible (rule geometry, toggle-float
    /// centring or scratchpad placement). `None` leaves the window where the user put it.
    pub pending_rect: Option<Rect>,
}

/// Identity of a workspace for the lifetime of the process (stable when the workspace is renamed
/// or moved to another monitor). It is not part of the workspace's value: comparisons ignore it,
/// and a deserialized workspace gets a fresh identity.
#[derive(Debug, Clone, Copy)]
pub struct WorkspaceUid(u64);

impl WorkspaceUid {
    /// A new, process-wide unique identity.
    #[must_use]
    pub fn fresh() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    /// The numeric value (for comparisons by identity).
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Default for WorkspaceUid {
    fn default() -> Self {
        Self::fresh()
    }
}

impl PartialEq for WorkspaceUid {
    /// Identities never make two workspace values different (see the type documentation).
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// Workspace name (unique per monitor).
    pub name: String,
    /// Identity for references that must survive renames and moves (minimized windows).
    #[serde(skip)]
    pub uid: WorkspaceUid,
    containers: Vec<Container>,
    focused: usize,
    /// Floating windows of the workspace.
    pub floating: Vec<FloatingWindow>,
    /// The floating window that has focus, if focus is on the floating layer.
    pub focused_floating: Option<WindowId>,
    /// Current layout (may be overridden by `layout_rules`, see [`Workspace::effective_layout`]).
    pub layout: Layout,
    /// Layout configured for this workspace (restored on reload).
    pub configured_layout: Layout,
    /// Set when the layout was changed manually; disables `layout_rules`.
    pub layout_overridden: bool,
    /// Layouts that apply from a minimum number of containers, sorted by `min_windows`.
    pub layout_rules: Vec<LayoutRule>,
    /// Adjustable proportions of the layout.
    pub params: LayoutParams,
    /// Mirroring applied to the layout.
    pub flip: Flip,
    /// Only the focused container is shown, using the whole work area.
    pub monocle: bool,
    /// The window that is natively maximized (or fullscreen) on this workspace, if any. It is
    /// not positioned until it returns to the normal state.
    pub maximized: Option<WindowId>,
    /// Whether tiling is enabled; when `false` windows are left where they are.
    pub tiling: bool,
    /// Container padding override in logical pixels (`None` uses the global setting).
    pub container_padding: Option<i32>,
    /// Workspace padding override in logical pixels (`None` uses the global setting).
    pub workspace_padding: Option<i32>,
}

impl Workspace {
    /// Creates an empty workspace.
    #[must_use]
    pub fn new(name: impl Into<String>, layout: Layout) -> Self {
        Self {
            name: name.into(),
            uid: WorkspaceUid::fresh(),
            containers: Vec::new(),
            focused: 0,
            floating: Vec::new(),
            focused_floating: None,
            configured_layout: layout.clone(),
            layout,
            layout_overridden: false,
            layout_rules: Vec::new(),
            params: LayoutParams::default(),
            flip: Flip::default(),
            monocle: false,
            maximized: None,
            tiling: true,
            container_padding: None,
            workspace_padding: None,
        }
    }

    /// Creates a workspace from its configuration.
    #[must_use]
    pub fn from_settings(s: &WorkspaceSettings, default_layout: &Layout) -> Self {
        let layout = s.layout.clone().unwrap_or_else(|| default_layout.clone());
        let mut ws = Self::new(s.name.clone(), layout);
        ws.apply_settings(s, default_layout);
        ws
    }

    /// Applies configuration to an existing workspace (used by hot reload). Windows are kept.
    pub fn apply_settings(&mut self, s: &WorkspaceSettings, default_layout: &Layout) {
        let layout = s.layout.clone().unwrap_or_else(|| default_layout.clone());
        self.name.clone_from(&s.name);
        self.configured_layout = layout.clone();
        self.layout = layout;
        self.layout_overridden = false;
        self.layout_rules.clone_from(&s.layout_rules);
        self.layout_rules.sort_by_key(|r| r.min_windows);
        self.container_padding = s.container_padding;
        self.workspace_padding = s.workspace_padding;
        self.tiling = s.tiling;
        self.flip = s.flip;
    }

    /// The tiled containers in layout order.
    #[must_use]
    pub fn containers(&self) -> &[Container] {
        &self.containers
    }

    /// Index of the focused container.
    #[must_use]
    pub const fn focused_index(&self) -> usize {
        self.focused
    }

    /// The focused container, `None` if there are no containers.
    #[must_use]
    pub fn focused_container(&self) -> Option<&Container> {
        self.containers.get(self.focused)
    }

    /// Mutable access to the focused container.
    pub fn focused_container_mut(&mut self) -> Option<&mut Container> {
        self.containers.get_mut(self.focused)
    }

    /// Mutable access to the container at index `i`.
    pub fn container_mut(&mut self, i: usize) -> Option<&mut Container> {
        self.containers.get_mut(i)
    }

    /// The window that should have focus on this workspace.
    #[must_use]
    pub fn focused_window(&self) -> Option<WindowId> {
        self.focused_floating
            .filter(|w| self.floating.iter().any(|f| f.id == *w))
            .or_else(|| self.focused_container().map(Container::focused_window))
    }

    /// Returns `true` if the workspace has neither tiled nor floating windows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.containers.is_empty() && self.floating.is_empty()
    }

    /// Number of managed windows (tiled and floating).
    #[must_use]
    pub fn window_count(&self) -> usize {
        self.containers.iter().map(Container::len).sum::<usize>() + self.floating.len()
    }

    /// All windows of the workspace.
    pub fn windows(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.containers.iter().flat_map(|c| c.windows().iter().copied()).chain(self.floating.iter().map(|f| f.id))
    }

    /// Returns `true` if the window is tiled or floating on this workspace.
    #[must_use]
    pub fn contains(&self, w: WindowId) -> bool {
        self.container_index_of(w).is_some() || self.floating.iter().any(|f| f.id == w)
    }

    /// Index of the container that holds the window.
    #[must_use]
    pub fn container_index_of(&self, w: WindowId) -> Option<usize> {
        self.containers.iter().position(|c| c.contains(w))
    }

    /// Focuses the container at index `i` (clamped) and moves focus to the tiling layer.
    pub fn set_focused(&mut self, i: usize) {
        if !self.containers.is_empty() {
            self.focused = i.min(self.containers.len() - 1);
        }
        self.focused_floating = None;
    }

    /// Inserts a container at `index` (clamped) and returns the index it ended up at. Locked
    /// containers keep their indices, so the new container may end up next to `index`.
    pub fn insert_container(&mut self, index: usize, c: Container) -> usize {
        let key = c.focused_window();
        let locked = self.locked_positions();
        let index = index.min(self.containers.len());
        self.containers.insert(index, c);
        if index <= self.focused && self.containers.len() > 1 {
            self.focused += 1;
        }
        self.clamp_focus();
        self.restore_locked(&locked);
        self.containers.iter().position(|x| x.contains(key)).unwrap_or(index)
    }

    /// Inserts a container exactly at `index` (clamped); locked containers after it move up by
    /// one. For putting a container back where it was before the arrangement shrank: a locked
    /// container that moved down when its neighbours left returns to its index.
    pub fn insert_container_exact(&mut self, index: usize, c: Container) {
        let index = index.min(self.containers.len());
        self.containers.insert(index, c);
        if index <= self.focused && self.containers.len() > 1 {
            self.focused += 1;
        }
        self.clamp_focus();
    }

    /// Reorders the containers: position `i` gets the container that was at `order[i]`. The
    /// focus stays on the same container; locked containers move with the new order. `order`
    /// must be a permutation of the indices, otherwise nothing changes.
    pub fn reorder_containers(&mut self, order: &[usize]) {
        let n = self.containers.len();
        let mut seen = vec![false; n];
        if order.len() != n || order.iter().any(|&i| i >= n || std::mem::replace(&mut seen[i], true)) {
            return;
        }
        let mut old: Vec<Option<Container>> = self.containers.drain(..).map(Some).collect();
        self.containers = order.iter().filter_map(|&i| old.get_mut(i).and_then(Option::take)).collect();
        if let Some(f) = order.iter().position(|&i| i == self.focused) {
            self.focused = f;
        }
        self.clamp_focus();
    }

    /// Removes and returns the container at `index`. Locked containers keep their indices.
    pub fn remove_container(&mut self, index: usize) -> Option<Container> {
        if index >= self.containers.len() {
            return None;
        }
        let locked = self.locked_positions();
        let c = self.containers.remove(index);
        if index < self.focused {
            self.focused -= 1;
        }
        self.clamp_focus();
        self.restore_locked(&locked);
        Some(c)
    }

    /// Indices of locked containers, identified by their focused window.
    fn locked_positions(&self) -> Vec<(usize, WindowId)> {
        self.containers.iter().enumerate().filter(|(_, c)| c.locked).map(|(i, c)| (i, c.focused_window())).collect()
    }

    /// Moves locked containers back to their previous indices, keeping focus on the same container.
    fn restore_locked(&mut self, before: &[(usize, WindowId)]) {
        if before.is_empty() || self.containers.is_empty() {
            return;
        }
        let focused_key = self.containers.get(self.focused).map(Container::focused_window);
        for (old, key) in before {
            let Some(cur) = self.containers.iter().position(|c| c.locked && c.contains(*key)) else { continue };
            let target = (*old).min(self.containers.len() - 1);
            if cur != target {
                let c = self.containers.remove(cur);
                self.containers.insert(target, c);
            }
        }
        if let Some(i) = focused_key.and_then(|k| self.containers.iter().position(|c| c.contains(k))) {
            self.focused = i;
        }
    }

    /// Swaps two containers. Returns `false` if an index is out of range or both are equal.
    pub fn swap_containers(&mut self, a: usize, b: usize) -> bool {
        if a < self.containers.len() && b < self.containers.len() && a != b {
            self.containers.swap(a, b);
            true
        } else {
            false
        }
    }

    /// Removes a window from wherever it is in this workspace. Empty containers are dropped.
    /// Returns `true` if the window was found.
    pub fn remove_window(&mut self, w: WindowId) -> bool {
        if let Some(ci) = self.container_index_of(w) {
            let now_empty = self.containers.get_mut(ci).is_some_and(|c| {
                c.remove(w);
                c.is_empty()
            });
            if now_empty {
                self.remove_container(ci);
            }
            if self.maximized == Some(w) {
                self.maximized = None;
            }
            if self.containers.is_empty() {
                self.monocle = false;
            }
            return true;
        }
        if let Some(fi) = self.floating.iter().position(|f| f.id == w) {
            self.floating.remove(fi);
            if self.focused_floating == Some(w) {
                self.focused_floating = None;
            }
            if self.maximized == Some(w) {
                self.maximized = None;
            }
            return true;
        }
        false
    }

    /// Takes every window out of the workspace (containers and floating windows).
    pub fn drain(&mut self) -> (Vec<Container>, Vec<FloatingWindow>) {
        self.focused = 0;
        self.focused_floating = None;
        self.monocle = false;
        self.maximized = None;
        (std::mem::take(&mut self.containers), std::mem::take(&mut self.floating))
    }

    fn clamp_focus(&mut self) {
        self.focused = if self.containers.is_empty() { 0 } else { self.focused.min(self.containers.len() - 1) };
    }

    /// The layout that is effectively used, taking layout rules into account.
    #[must_use]
    pub fn effective_layout(&self) -> &Layout {
        if self.layout_overridden || self.layout_rules.is_empty() {
            return &self.layout;
        }
        let n = self.containers.len();
        self.layout_rules.iter().rev().find(|r| n >= r.min_windows).map_or(&self.layout, |r| &r.layout)
    }

    /// Removes containers that became empty (defensive; mutators already maintain this).
    pub fn prune(&mut self) {
        self.containers.retain(|c| !c.is_empty());
        self.clamp_focus();
        if self.focused_floating.is_some_and(|w| !self.floating.iter().any(|f| f.id == w)) {
            self.focused_floating = None;
        }
    }
}

/// A physical monitor as reported by the platform layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MonitorInfo {
    /// Stable device identifier (device instance path).
    pub id: String,
    /// Friendly name, e.g. "DELL U2720Q".
    pub name: String,
    /// Serial number if available.
    pub serial: String,
    /// Full monitor rectangle.
    pub rect: Rect,
    /// Work area (excluding the taskbar and app bars).
    pub work_area: Rect,
    /// Effective DPI (96 = 100% scaling).
    pub dpi: u32,
    /// This is the primary monitor.
    pub primary: bool,
}

/// A monitor with its workspaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    /// Information reported by the platform layer.
    pub info: MonitorInfo,
    /// Alias from the configuration (`[[monitors]] name = ...`).
    pub alias: Option<String>,
    /// Index of the configuration entry this monitor was matched with.
    pub config_index: Option<usize>,
    /// Additional work area insets in logical pixels from the configuration.
    pub work_area_offset: Sides,
    /// The workspaces of the monitor.
    pub workspaces: Vec<Workspace>,
    /// Index of the visible workspace.
    pub focused_workspace: usize,
    /// Index of the previously visible workspace (for `focus-last-workspace`).
    pub last_focused_workspace: Option<usize>,
}

impl Monitor {
    /// The visible workspace.
    #[must_use]
    pub fn workspace(&self) -> Option<&Workspace> {
        self.workspaces.get(self.focused_workspace)
    }

    /// Mutable access to the visible workspace.
    pub fn workspace_mut(&mut self) -> Option<&mut Workspace> {
        self.workspaces.get_mut(self.focused_workspace)
    }

    /// DPI scale factor (1.0 = 100%).
    #[must_use]
    pub fn scale(&self) -> f32 {
        if self.info.dpi == 0 { 1.0 } else { self.info.dpi as f32 / 96.0 }
    }

    /// Finds a workspace by name (case-insensitive).
    #[must_use]
    pub fn workspace_by_name(&self, name: &str) -> Option<usize> {
        self.workspaces.iter().position(|w| w.name.eq_ignore_ascii_case(name))
    }

    /// `name`, or `name (2)`, `name (3)`, … if another workspace of this monitor (other than
    /// the one at index `skip`) already uses it. Keeps workspace names unique per monitor when
    /// workspaces move between monitors.
    #[must_use]
    pub fn unique_workspace_name(&self, name: &str, skip: Option<usize>) -> String {
        let taken = |candidate: &str| {
            self.workspaces.iter().enumerate().any(|(i, w)| Some(i) != skip && w.name.eq_ignore_ascii_case(candidate))
        };
        if !taken(name) {
            return name.to_owned();
        }
        (2..).map(|n| format!("{name} ({n})")).find(|c| !taken(c)).unwrap_or_else(|| name.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(n: u64) -> WindowId {
        WindowId(n)
    }

    #[test]
    fn container_invariants() {
        let mut c = Container::new(w(1));
        c.push(w(2));
        c.push(w(3));
        assert_eq!(c.focused_window(), w(3));
        c.focus_window(w(2));
        assert!(c.remove(w(1)));
        assert_eq!(c.focused_window(), w(2));
        assert!(c.remove(w(3)));
        assert_eq!(c.focused_window(), w(2));
        assert!(!c.remove(w(9)));
        assert!(c.remove(w(2)));
        assert!(c.is_empty());
        let mut c = Container::new(w(1));
        c.insert(0, w(2));
        assert_eq!(c.focused_window(), w(1));
        assert_eq!(c.windows(), &[w(2), w(1)]);
        assert!(Container::from_windows(vec![], 0).is_none());
        assert_eq!(Container::from_windows(vec![w(1), w(2)], 7).unwrap().focused_window(), w(2));
    }

    #[test]
    fn workspace_focus_tracking() {
        let mut ws = Workspace::new("1", Layout::Bsp);
        ws.insert_container(0, Container::new(w(1)));
        ws.insert_container(1, Container::new(w(2)));
        ws.insert_container(2, Container::new(w(3)));
        ws.set_focused(2);
        assert_eq!(ws.focused_window(), Some(w(3)));
        ws.insert_container(0, Container::new(w(4)));
        assert_eq!(ws.focused_window(), Some(w(3)), "focus follows the container on insert");
        assert!(ws.remove_window(w(4)));
        assert_eq!(ws.focused_window(), Some(w(3)));
        assert!(ws.remove_window(w(3)));
        assert_eq!(ws.focused_window(), Some(w(2)));
        assert!(ws.remove_window(w(1)));
        assert!(ws.remove_window(w(2)));
        assert_eq!(ws.focused_window(), None);
        assert!(ws.is_empty());
        assert!(!ws.remove_window(w(2)));
    }

    #[test]
    fn locked_containers_keep_their_index() {
        let mut ws = Workspace::new("1", Layout::Bsp);
        for i in 0..3 {
            ws.insert_container(i, Container::new(w(i as u64)));
        }
        ws.container_mut(1).unwrap().locked = true;
        ws.set_focused(2);
        let at = ws.insert_container(0, Container::new(w(9)));
        assert_eq!(ws.containers()[1].focused_window(), w(1), "locked container stays at index 1");
        assert_eq!(ws.containers()[at].focused_window(), w(9));
        assert_eq!(ws.focused_window(), Some(w(2)), "focus stays on the same container");
        ws.remove_window(w(9));
        assert_eq!(ws.containers()[1].focused_window(), w(1));
        ws.remove_window(w(0));
        assert_eq!(ws.containers()[1].focused_window(), w(1), "still at 1 after a removal before it");
    }

    #[test]
    fn floating_focus() {
        let mut ws = Workspace::new("1", Layout::Bsp);
        ws.insert_container(0, Container::new(w(1)));
        ws.floating.push(FloatingWindow { id: w(5), pending_rect: None });
        ws.focused_floating = Some(w(5));
        assert_eq!(ws.focused_window(), Some(w(5)));
        ws.remove_window(w(5));
        assert_eq!(ws.focused_window(), Some(w(1)));
    }

    #[test]
    fn layout_rules_select_layout() {
        let mut ws = Workspace::new("1", Layout::Bsp);
        ws.layout_rules = vec![
            LayoutRule { min_windows: 1, layout: Layout::Columns },
            LayoutRule { min_windows: 3, layout: Layout::Grid },
        ];
        assert_eq!(ws.effective_layout(), &Layout::Bsp, "no containers -> no rule matches");
        for i in 0..3 {
            ws.insert_container(i, Container::new(w(i as u64)));
        }
        assert_eq!(ws.effective_layout(), &Layout::Grid);
        ws.remove_window(w(0));
        assert_eq!(ws.effective_layout(), &Layout::Columns);
        ws.layout_overridden = true;
        assert_eq!(ws.effective_layout(), &Layout::Bsp);
    }
}

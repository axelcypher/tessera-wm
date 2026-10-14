//! Serializable views of the window manager state, used by the IPC protocol (`tesserac state`,
//! subscriptions, the bar) and for session persistence.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::layout::{Flip, Layout, LayoutParams};
use crate::window::WindowId;

/// Information about one window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WindowSnapshot {
    pub id: WindowId,
    pub title: String,
    pub exe: String,
    pub class: String,
}

/// A container (stack) of windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ContainerSnapshot {
    pub windows: Vec<WindowSnapshot>,
    pub focused: usize,
}

/// A workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceSnapshot {
    pub index: usize,
    pub name: String,
    pub layout: Layout,
    pub monocle: bool,
    pub tiling: bool,
    pub focused_container: usize,
    pub containers: Vec<ContainerSnapshot>,
    pub floating: Vec<WindowSnapshot>,
}

impl WorkspaceSnapshot {
    #[must_use]
    pub fn window_count(&self) -> usize {
        self.containers.iter().map(|c| c.windows.len()).sum::<usize>() + self.floating.len()
    }
}

/// A monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MonitorSnapshot {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub alias: Option<String>,
    pub rect: Rect,
    pub work_area: Rect,
    pub dpi: u32,
    pub focused_workspace: usize,
    pub workspaces: Vec<WorkspaceSnapshot>,
}

/// The complete observable state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[allow(clippy::struct_excessive_bools)]
pub struct StateSnapshot {
    pub paused: bool,
    pub focus_follows_mouse: bool,
    pub mouse_follows_focus: bool,
    pub focused_monitor: usize,
    pub monitors: Vec<MonitorSnapshot>,
    /// The managed window that has focus.
    pub focused_window: Option<WindowSnapshot>,
    /// The current foreground window, managed or not.
    pub foreground: Option<WindowSnapshot>,
    pub sticky: Vec<WindowSnapshot>,
    pub scratchpad: Vec<WindowSnapshot>,
    pub scratchpad_visible: bool,
}

/// Persisted layout of one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionWorkspace {
    pub name: String,
    pub layout: Layout,
    #[serde(default)]
    pub layout_overridden: bool,
    #[serde(default)]
    pub params: LayoutParams,
    #[serde(default)]
    pub flip: Flip,
    #[serde(default)]
    pub monocle: bool,
    #[serde(default = "yes")]
    pub tiling: bool,
    #[serde(default)]
    pub container_padding: Option<i32>,
    #[serde(default)]
    pub workspace_padding: Option<i32>,
    /// Containers as lists of window ids with the focused stack index.
    #[serde(default)]
    pub containers: Vec<SessionContainer>,
    #[serde(default)]
    pub focused: usize,
    #[serde(default)]
    pub floating: Vec<WindowId>,
}

const fn yes() -> bool {
    true
}

/// Persisted container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionContainer {
    pub windows: Vec<WindowId>,
    #[serde(default)]
    pub focused: usize,
}

/// Persisted monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMonitor {
    pub id: String,
    pub focused_workspace: usize,
    pub workspaces: Vec<SessionWorkspace>,
}

/// Executable recorded for a window id, used to detect handle reuse after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWindow {
    pub id: WindowId,
    pub exe: String,
}

/// Everything needed to restore the window arrangement after a restart or crash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SessionState {
    pub version: u32,
    pub monitors: Vec<SessionMonitor>,
    #[serde(default)]
    pub sticky: Vec<WindowId>,
    #[serde(default)]
    pub scratchpad: Vec<WindowId>,
    /// Windows hidden by Tessera at the time the session was saved. After a crash these must be
    /// shown again if they cannot be restored to a workspace.
    #[serde(default)]
    pub hidden: Vec<WindowId>,
    /// Executables of all windows referenced above.
    #[serde(default)]
    pub windows: Vec<SessionWindow>,
}

impl SessionState {
    pub const VERSION: u32 = 1;

    /// Every window id referenced by the session.
    #[must_use]
    pub fn window_ids(&self) -> Vec<WindowId> {
        let mut ids: Vec<WindowId> = self.windows.iter().map(|w| w.id).collect();
        ids.extend(self.hidden.iter().copied());
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// The executable recorded for a window.
    #[must_use]
    pub fn exe_of(&self, id: WindowId) -> Option<&str> {
        self.windows.iter().find(|w| w.id == id).map(|w| w.exe.as_str())
    }
}

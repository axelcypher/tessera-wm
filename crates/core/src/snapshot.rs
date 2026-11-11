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
    /// Window handle.
    pub id: WindowId,
    /// Window title.
    pub title: String,
    /// Executable file name.
    pub exe: String,
    /// Window class name.
    pub class: String,
}

/// A container (stack) of windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ContainerSnapshot {
    /// The windows of the stack.
    pub windows: Vec<WindowSnapshot>,
    /// Index of the focused (visible) window.
    pub focused: usize,
}

/// A workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceSnapshot {
    /// Index of the workspace on its monitor.
    pub index: usize,
    /// Workspace name.
    pub name: String,
    /// Effective layout (taking layout rules into account).
    pub layout: Layout,
    /// Monocle mode is active.
    pub monocle: bool,
    /// Tiling is enabled.
    pub tiling: bool,
    /// Index of the focused container.
    pub focused_container: usize,
    /// Tiled containers in layout order.
    pub containers: Vec<ContainerSnapshot>,
    /// Floating windows.
    pub floating: Vec<WindowSnapshot>,
}

impl WorkspaceSnapshot {
    /// Number of tiled and floating windows.
    #[must_use]
    pub fn window_count(&self) -> usize {
        self.containers.iter().map(|c| c.windows.len()).sum::<usize>() + self.floating.len()
    }
}

/// A monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MonitorSnapshot {
    /// Index of the monitor.
    pub index: usize,
    /// Stable device identifier.
    pub id: String,
    /// Friendly name of the monitor.
    pub name: String,
    /// Alias from the configuration.
    pub alias: Option<String>,
    /// Full monitor rectangle in physical pixels.
    pub rect: Rect,
    /// Usable work area in physical pixels (after work area offsets).
    pub work_area: Rect,
    /// Effective DPI (96 = 100% scaling).
    pub dpi: u32,
    /// Index of the visible workspace.
    pub focused_workspace: usize,
    /// The workspaces of the monitor.
    pub workspaces: Vec<WorkspaceSnapshot>,
}

/// The complete observable state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[allow(clippy::struct_excessive_bools)]
pub struct StateSnapshot {
    /// Window management is paused.
    pub paused: bool,
    /// Focus follows mouse is enabled.
    pub focus_follows_mouse: bool,
    /// Mouse follows focus is enabled.
    pub mouse_follows_focus: bool,
    /// Index of the focused monitor.
    pub focused_monitor: usize,
    /// All monitors with their workspaces.
    pub monitors: Vec<MonitorSnapshot>,
    /// The managed window that has focus.
    pub focused_window: Option<WindowSnapshot>,
    /// The current foreground window, managed or not.
    pub foreground: Option<WindowSnapshot>,
    /// Windows that are visible on every workspace.
    pub sticky: Vec<WindowSnapshot>,
    /// Windows in the scratchpad.
    pub scratchpad: Vec<WindowSnapshot>,
    /// A scratchpad window is currently shown.
    pub scratchpad_visible: bool,
}

/// Persisted layout of one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionWorkspace {
    /// Workspace name.
    pub name: String,
    /// Layout of the workspace.
    pub layout: Layout,
    /// The layout was changed manually (layout rules are disabled).
    #[serde(default)]
    pub layout_overridden: bool,
    /// Adjusted layout proportions.
    #[serde(default)]
    pub params: LayoutParams,
    /// Mirroring applied to the layout.
    #[serde(default)]
    pub flip: Flip,
    /// Monocle mode is active.
    #[serde(default)]
    pub monocle: bool,
    /// Tiling is enabled (default `true`).
    #[serde(default = "yes")]
    pub tiling: bool,
    /// Container padding override in logical pixels.
    #[serde(default)]
    pub container_padding: Option<i32>,
    /// Workspace padding override in logical pixels.
    #[serde(default)]
    pub workspace_padding: Option<i32>,
    /// Containers as lists of window ids with the focused stack index.
    #[serde(default)]
    pub containers: Vec<SessionContainer>,
    /// Index of the focused container.
    #[serde(default)]
    pub focused: usize,
    /// Floating windows.
    #[serde(default)]
    pub floating: Vec<WindowId>,
}

const fn yes() -> bool {
    true
}

/// Persisted container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionContainer {
    /// The windows of the stack.
    pub windows: Vec<WindowId>,
    /// Index of the focused window.
    #[serde(default)]
    pub focused: usize,
}

/// Persisted monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMonitor {
    /// Device identifier used to find the monitor again.
    pub id: String,
    /// Index of the visible workspace.
    pub focused_workspace: usize,
    /// The workspaces of the monitor.
    pub workspaces: Vec<SessionWorkspace>,
}

/// Identity recorded for a window id. Window handles are reused (after a reboot almost
/// certainly), so a handle only refers to the same window if its process is the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWindow {
    /// Window handle.
    pub id: WindowId,
    /// Executable file name.
    pub exe: String,
    /// Owning process id (`0` if unknown).
    #[serde(default)]
    pub pid: u32,
    /// Creation time of the owning process (`0` if unknown).
    #[serde(default)]
    pub process_started: u64,
}

impl SessionWindow {
    /// The identity of a window as recorded now.
    #[must_use]
    pub fn of(info: &crate::window::WindowInfo) -> Self {
        Self { id: info.id, exe: info.exe.clone(), pid: info.pid, process_started: info.process_started }
    }

    /// Whether `info` describes the same window (same handle, executable and process).
    #[must_use]
    pub fn matches(&self, info: &crate::window::WindowInfo) -> bool {
        self.id == info.id
            && self.exe.eq_ignore_ascii_case(&info.exe)
            && (self.pid == 0 || self.pid == info.pid)
            && (self.process_started == 0 || info.process_started == 0 || self.process_started == info.process_started)
    }
}

/// Everything needed to restore the window arrangement after a restart or crash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SessionState {
    /// Format version, see [`SessionState::VERSION`].
    pub version: u32,
    /// Monitors with their workspaces.
    pub monitors: Vec<SessionMonitor>,
    /// Windows that are visible on every workspace.
    #[serde(default)]
    pub sticky: Vec<WindowId>,
    /// Windows in the scratchpad.
    #[serde(default)]
    pub scratchpad: Vec<WindowId>,
    /// Windows hidden by Tessera at the time the session was saved. After a crash these must be
    /// shown again if they cannot be restored to a workspace.
    #[serde(default)]
    pub hidden: Vec<WindowId>,
    /// Executables of all windows referenced above.
    #[serde(default)]
    pub windows: Vec<SessionWindow>,
    /// Windows the user minimized, with the place they return to when they are restored.
    #[serde(default)]
    pub minimized: Vec<SessionMinimized>,
    /// Windows among `hidden` that minimize-hiding kept out of view and whose application hid
    /// them on top (closed to the tray): they are released when they would come into view
    /// instead of being shown, also after a restart.
    #[serde(default)]
    pub app_hidden: Vec<WindowId>,
}

/// A window the user minimized (it is not in the arrangement while minimized).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMinimized {
    /// The window.
    pub id: WindowId,
    /// Where it returns when it is restored.
    pub place: SessionPlace,
}

/// The place a minimized window returns to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SessionPlace {
    /// A workspace, by monitor id and index.
    Workspace {
        /// Monitor of the workspace.
        monitor_id: String,
        /// Index of the workspace on that monitor.
        workspace: usize,
        /// Index of its container (tiled windows).
        container: usize,
        /// Whether it was floating.
        floating: bool,
        /// The windows of its stack, in order and with the window itself (empty for a window
        /// alone in its container).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stack: Vec<WindowId>,
    },
    /// The sticky windows.
    Sticky,
    /// The scratchpad.
    Scratchpad,
}

impl SessionState {
    /// Current format version; session files with another version are ignored.
    pub const VERSION: u32 = 2;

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

    /// The recorded identity of a window.
    #[must_use]
    pub fn identity(&self, id: WindowId) -> Option<&SessionWindow> {
        self.windows.iter().find(|w| w.id == id)
    }
}

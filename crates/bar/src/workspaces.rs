//! Window manager state as shown by the bar: workspace buttons, the layout label and the
//! focused window title of a monitor, plus the commands bound to clicks on them.
//!
//! Everything is derived from the daemon's [`StateSnapshot`]. Bars are matched to the
//! snapshot's monitors by monitor **id**; the index used in commands is the snapshot's
//! [`MonitorSnapshot::index`], which is authoritative for the window manager.

use tessera_core::command::Cycle;
use tessera_core::snapshot::{MonitorSnapshot, WindowSnapshot, WorkspaceSnapshot};
use tessera_core::{Command, Layout, StateSnapshot};

/// The monitor with the given id in the snapshot.
#[must_use]
pub fn find_monitor<'a>(state: &'a StateSnapshot, id: &str) -> Option<&'a MonitorSnapshot> {
    state.monitors.iter().find(|m| m.id == id)
}

/// One button of the workspaces widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceButton {
    /// Index of the workspace on its monitor (used in commands).
    pub index: usize,
    /// Display name (the index + 1 for unnamed workspaces).
    pub name: String,
    /// The workspace is visible on its monitor.
    pub focused: bool,
    /// Number of windows (tiled and floating).
    pub windows: usize,
}

impl WorkspaceButton {
    /// The workspace holds windows.
    #[must_use]
    pub const fn occupied(&self) -> bool {
        self.windows > 0
    }
}

/// The buttons for a monitor. With `hide_empty`, empty workspaces are left out unless they are
/// the focused one.
#[must_use]
pub fn workspace_buttons(monitor: &MonitorSnapshot, hide_empty: bool) -> Vec<WorkspaceButton> {
    monitor
        .workspaces
        .iter()
        .map(|ws| WorkspaceButton {
            index: ws.index,
            name: if ws.name.trim().is_empty() { (ws.index + 1).to_string() } else { ws.name.clone() },
            focused: ws.index == monitor.focused_workspace,
            windows: ws.window_count(),
        })
        .filter(|b| !hide_empty || b.focused || b.occupied())
        .collect()
}

/// The visible workspace of a monitor.
#[must_use]
pub fn focused_workspace(monitor: &MonitorSnapshot) -> Option<&WorkspaceSnapshot> {
    monitor
        .workspaces
        .iter()
        .find(|w| w.index == monitor.focused_workspace)
        .or_else(|| monitor.workspaces.get(monitor.focused_workspace))
}

/// Label of the layout widget: `paused`, `floating` (tiling disabled), `monocle` or the layout
/// name.
#[must_use]
pub fn layout_label(state: &StateSnapshot, workspace: &WorkspaceSnapshot) -> String {
    if state.paused {
        "paused".to_owned()
    } else if !workspace.tiling {
        "floating".to_owned()
    } else if workspace.monocle {
        "monocle".to_owned()
    } else {
        workspace.layout.name().into_owned()
    }
}

/// Window classes that are not "real" windows (desktop, taskbar and the bar itself, which
/// becomes the foreground window while its power menu is open); no title is shown for them.
const SHELL_CLASSES: [&str; 5] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "TesseraBar"];

fn is_shell_window(w: &WindowSnapshot) -> bool {
    SHELL_CLASSES.iter().any(|c| w.class.eq_ignore_ascii_case(c))
}

/// The window whose title the bar on `monitor` shows.
///
/// On the focused monitor this is the foreground window (managed or not, e.g. a dialog), then
/// the focused managed window. On other monitors it is the focused window of the visible
/// workspace. Desktop and taskbar windows yield `None`.
#[must_use]
pub fn title_window<'a>(state: &'a StateSnapshot, monitor: &'a MonitorSnapshot) -> Option<&'a WindowSnapshot> {
    let workspace_window = || {
        let ws = focused_workspace(monitor)?;
        let container = ws.containers.get(ws.focused_container)?;
        container.windows.get(container.focused).or_else(|| container.windows.first())
    };
    let window = if monitor.index == state.focused_monitor {
        state.foreground.as_ref().or(state.focused_window.as_ref()).or_else(workspace_window)
    } else {
        workspace_window()
    };
    window.filter(|w| !is_shell_window(w))
}

/// The layout after `current` in the `cycle-layout` order (all built-in layouts if `cycle` is
/// empty), mirroring the window manager's `cycle-layout` command.
#[must_use]
pub fn next_layout(cycle: &[Layout], current: &Layout, direction: Cycle) -> Layout {
    let list: &[Layout] = if cycle.is_empty() { &Layout::BUILTIN } else { cycle };
    let idx = list.iter().position(|l| l == current).map_or(0, |i| direction.apply(i, list.len()));
    list.get(idx).cloned().unwrap_or_default()
}

/// Command for a click on the workspace button `workspace` of `monitor`.
#[must_use]
pub fn workspace_click(monitor: &MonitorSnapshot, workspace: usize) -> Command {
    Command::FocusMonitorWorkspace(monitor.index, workspace)
}

/// Command for scrolling over the workspaces widget of `monitor`.
///
/// On the focused monitor the relative `cycle-workspace` is used (robust against a snapshot
/// that is a few milliseconds old when scrolling quickly). `cycle-workspace` acts on the
/// focused monitor, so for other monitors the target is computed here and focused explicitly.
#[must_use]
pub fn workspace_scroll(state: &StateSnapshot, monitor: &MonitorSnapshot, direction: Cycle) -> Option<Command> {
    if monitor.workspaces.is_empty() {
        return None;
    }
    if monitor.index == state.focused_monitor {
        return Some(Command::CycleWorkspace(direction));
    }
    let len = monitor.workspaces.len();
    let current = monitor.workspaces.iter().position(|w| w.index == monitor.focused_workspace).unwrap_or(0);
    let target = monitor.workspaces.get(direction.apply(current, len))?;
    Some(Command::FocusMonitorWorkspace(monitor.index, target.index))
}

/// Command for clicking the layout widget of `monitor`: the next (or previous) layout of its
/// visible workspace. Uses `cycle-layout` on the focused monitor and `workspace-layout` with
/// the computed layout elsewhere, because `cycle-layout` acts on the focused monitor.
#[must_use]
pub fn layout_cycle_command(
    state: &StateSnapshot,
    monitor: &MonitorSnapshot,
    cycle: &[Layout],
    direction: Cycle,
) -> Option<Command> {
    let ws = focused_workspace(monitor)?;
    if monitor.index == state.focused_monitor {
        return Some(Command::CycleLayout(direction));
    }
    Some(Command::WorkspaceLayout(monitor.index, ws.index, next_layout(cycle, &ws.layout, direction)))
}

#[cfg(test)]
pub(crate) mod tests {
    use tessera_core::Rect;
    use tessera_core::snapshot::ContainerSnapshot;
    use tessera_core::window::WindowId;

    use super::*;

    pub(crate) fn window(id: u64, title: &str) -> WindowSnapshot {
        WindowSnapshot { id: WindowId(id), title: title.into(), exe: format!("{title}.exe"), class: "App".into() }
    }

    pub(crate) fn workspace(index: usize, name: &str, windows: usize) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            index,
            name: name.into(),
            layout: Layout::Bsp,
            monocle: false,
            tiling: true,
            focused_container: 0,
            containers: (0..windows)
                .map(|i| ContainerSnapshot { windows: vec![window(100 * index as u64 + i as u64, "w")], focused: 0 })
                .collect(),
            floating: vec![],
        }
    }

    pub(crate) fn monitor(
        index: usize,
        id: &str,
        focused: usize,
        workspaces: Vec<WorkspaceSnapshot>,
    ) -> MonitorSnapshot {
        MonitorSnapshot {
            index,
            id: id.into(),
            name: id.into(),
            alias: None,
            rect: Rect::new(1920 * i32::try_from(index).unwrap(), 0, 1920, 1080),
            work_area: Rect::new(1920 * i32::try_from(index).unwrap(), 0, 1920, 1040),
            dpi: 96,
            focused_workspace: focused,
            workspaces,
        }
    }

    pub(crate) fn state() -> StateSnapshot {
        StateSnapshot {
            focused_monitor: 0,
            monitors: vec![
                monitor(0, "MON-A", 1, vec![workspace(0, "1", 2), workspace(1, "web", 1), workspace(2, "", 0)]),
                monitor(1, "MON-B", 0, vec![workspace(0, "chat", 0), workspace(1, "music", 3)]),
            ],
            ..StateSnapshot::default()
        }
    }

    #[test]
    fn buttons_from_snapshot() {
        let s = state();
        let m = find_monitor(&s, "MON-A").unwrap();
        let b = workspace_buttons(m, false);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0], WorkspaceButton { index: 0, name: "1".into(), focused: false, windows: 2 });
        assert!(b[1].focused);
        assert_eq!(b[2].name, "3", "unnamed workspaces show their number");
        assert!(!b[2].occupied());
    }

    #[test]
    fn hide_empty_keeps_the_focused_workspace() {
        let s = state();
        let a = find_monitor(&s, "MON-A").unwrap();
        let names: Vec<String> = workspace_buttons(a, true).into_iter().map(|b| b.name).collect();
        assert_eq!(names, ["1", "web"]);
        let b = find_monitor(&s, "MON-B").unwrap();
        let names: Vec<String> = workspace_buttons(b, true).into_iter().map(|b| b.name).collect();
        assert_eq!(names, ["chat", "music"], "the empty focused workspace stays visible");
    }

    #[test]
    fn missing_monitor_ids_yield_nothing() {
        let s = state();
        assert!(find_monitor(&s, "MON-C").is_none());
        assert!(find_monitor(&StateSnapshot::default(), "MON-A").is_none());
        let empty = monitor(0, "X", 0, vec![]);
        assert!(workspace_buttons(&empty, false).is_empty());
        assert!(focused_workspace(&empty).is_none());
        assert!(workspace_scroll(&s, &empty, Cycle::Next).is_none());
    }

    #[test]
    fn clicks_and_scrolling() {
        let s = state();
        let a = find_monitor(&s, "MON-A").unwrap();
        let b = find_monitor(&s, "MON-B").unwrap();
        assert_eq!(workspace_click(b, 1), Command::FocusMonitorWorkspace(1, 1));
        assert_eq!(workspace_click(b, 1).to_string(), "focus-monitor-workspace 1 1");
        assert_eq!(workspace_scroll(&s, a, Cycle::Next), Some(Command::CycleWorkspace(Cycle::Next)));
        // Monitor B is not focused: the target is computed and wraps around.
        assert_eq!(workspace_scroll(&s, b, Cycle::Previous), Some(Command::FocusMonitorWorkspace(1, 1)));
        assert_eq!(workspace_scroll(&s, b, Cycle::Next), Some(Command::FocusMonitorWorkspace(1, 1)));
    }

    #[test]
    fn layout_label_and_cycling() {
        let mut s = state();
        let ws = workspace(0, "1", 1);
        assert_eq!(layout_label(&s, &ws), "bsp");
        let mut mono = ws.clone();
        mono.monocle = true;
        assert_eq!(layout_label(&s, &mono), "monocle");
        mono.tiling = false;
        assert_eq!(layout_label(&s, &mono), "floating");
        s.paused = true;
        assert_eq!(layout_label(&s, &ws), "paused");

        assert_eq!(next_layout(&[], &Layout::Bsp, Cycle::Next), Layout::Columns);
        assert_eq!(next_layout(&[], &Layout::Bsp, Cycle::Previous), Layout::Scrolling);
        let cycle = [Layout::Bsp, Layout::Grid];
        assert_eq!(next_layout(&cycle, &Layout::Grid, Cycle::Next), Layout::Bsp);
        assert_eq!(next_layout(&cycle, &Layout::Rows, Cycle::Next), Layout::Bsp, "unknown current starts over");

        let s = state();
        let a = find_monitor(&s, "MON-A").unwrap();
        let b = find_monitor(&s, "MON-B").unwrap();
        assert_eq!(layout_cycle_command(&s, a, &cycle, Cycle::Next), Some(Command::CycleLayout(Cycle::Next)));
        assert_eq!(
            layout_cycle_command(&s, b, &cycle, Cycle::Next),
            Some(Command::WorkspaceLayout(1, 0, Layout::Grid))
        );
        assert_eq!(layout_cycle_command(&s, b, &cycle, Cycle::Next).unwrap().to_string(), "workspace-layout 1 0 grid");
    }

    #[test]
    fn titles_per_monitor() {
        let mut s = state();
        let a = s.monitors[0].clone();
        let b = s.monitors[1].clone();
        // Focused monitor without foreground information: the focused container of the
        // visible workspace.
        assert_eq!(title_window(&s, &a).map(|w| w.id), Some(WindowId(100)));
        s.focused_window = Some(window(7, "Editor"));
        assert_eq!(title_window(&s, &a).unwrap().title, "Editor");
        s.foreground = Some(window(8, "Save as"));
        assert_eq!(title_window(&s, &a).unwrap().title, "Save as", "unmanaged dialogs win");
        // Other monitors show their own focused window.
        assert_eq!(title_window(&s, &b), None, "workspace 'chat' is empty");
        s.foreground = Some(WindowSnapshot { class: "Progman".into(), ..window(9, "Program Manager") });
        assert_eq!(title_window(&s, &a), None, "the desktop has no title");
    }
}

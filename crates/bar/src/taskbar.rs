//! The taskbar widget: the open windows as program icons, one button per executable.
//!
//! The platform layer enumerates the windows a taskbar would show ([`TaskWindow`]): visible,
//! unowned application windows, plus every window the window manager manages, also the ones it
//! hides on inactive workspaces, in stacks and in the scratchpad. [`merge`] keeps their order
//! stable while windows come and go: a program's button stays where it is, a new window joins
//! the button of its program, a new program is added at the end.
//!
//! [`groups`] turns the list into the buttons of one bar ([`TaskbarScope`]), [`click`] decides
//! what a click does: a click on a program in the background brings its most recently used
//! window to the front, a click on the program in front minimizes its only window or switches
//! to its next one; the right button lists the program's windows.

use std::collections::HashMap;

use tessera_config::bar::TaskbarScope;
use tessera_core::snapshot::MonitorSnapshot;
use tessera_core::{Command, Rect, StateSnapshot, WindowId};

use crate::format::Span;
use crate::text;
use crate::widget::{Action, Cell, CellImage, Tone, WindowMenuEntry};

/// Glyph drawn while a program has no icon (yet): `AppIconDefault` of Segoe Fluent Icons and
/// Segoe MDL2 Assets.
pub const FALLBACK_ICON: &str = "\u{ECAA}";

/// Most window titles listed in a tooltip.
const TOOLTIP_TITLES: usize = 10;
/// Longest title in tooltips and menus (user-perceived characters).
const MAX_TITLE: usize = 80;

/// A window as the platform layer found it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct TaskWindow {
    /// The window handle.
    pub id: u64,
    /// The window title.
    pub title: String,
    /// Full path of the program's executable (empty when it cannot be read).
    pub exe: String,
    /// The window is minimized.
    pub minimized: bool,
    /// Where the window is, in screen pixels (its restored place while it is minimized).
    pub rect: Rect,
    /// When its process started (any monotonic unit; `0` when unknown). Orders the windows found
    /// at the same time, so the first list of a bar follows the order the programs started in.
    pub started: u64,
    /// Position in the Z order (0 is the topmost window): the window used most recently has the
    /// lowest value.
    pub z: u32,
}

impl TaskWindow {
    /// The button the window belongs to: its executable (case-insensitive), or the window
    /// itself when the executable is unknown.
    #[must_use]
    pub fn group_key(&self) -> String {
        if self.exe.is_empty() { format!("window:{:#x}", self.id) } else { self.exe.to_lowercase() }
    }
}

/// A program icon loaded for the taskbar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskIcon {
    /// [`TaskWindow::group_key`] of the program.
    pub key: String,
    /// The size it was loaded at, in physical pixels.
    pub px: u32,
    /// The icon (`None`: the program has none that can be read).
    pub image: Option<tessera_common::app_icon::IconImage>,
}

/// The size of an icon of `size` DIPs in physical pixels at `dpi`.
#[must_use]
pub fn icon_px(size: u32, dpi: u32) -> u32 {
    let px = crate::layout::scale_px(size.min(1_000) as f32, dpi);
    u32::try_from(px).unwrap_or(16).clamp(8, 256)
}

/// The windows of the taskbar in button order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskList {
    /// The windows; those of one program are next to each other.
    pub windows: Vec<TaskWindow>,
    /// The foreground window (an owned dialog stands for its owner).
    pub foreground: Option<u64>,
}

/// The order of the windows after a new enumeration: the windows that are still there keep their
/// place (with their new title and state), new windows are inserted after the last window of
/// their program or, for a new program, at the end (in the order their processes started).
#[must_use]
pub fn merge(previous: &[TaskWindow], fresh: Vec<TaskWindow>) -> Vec<TaskWindow> {
    let mut by_id: HashMap<u64, TaskWindow> = fresh.into_iter().map(|w| (w.id, w)).collect();
    let mut out: Vec<TaskWindow> = previous.iter().filter_map(|p| by_id.remove(&p.id)).collect();
    let mut added: Vec<TaskWindow> = by_id.into_values().collect();
    added.sort_by_key(|w| (w.started, w.z, w.id));
    for w in added {
        let key = w.group_key();
        match out.iter().rposition(|o| o.group_key() == key) {
            Some(i) => out.insert(i + 1, w),
            None => out.push(w),
        }
    }
    out
}

/// Where the window manager keeps a managed window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// On a workspace (tiled or floating).
    Workspace { monitor: usize, workspace: usize },
    /// Sticky or in the scratchpad: no workspace of its own.
    Elsewhere,
}

/// The managed windows of a state with their places.
fn places(state: &StateSnapshot) -> HashMap<u64, Place> {
    let mut out = HashMap::new();
    for m in &state.monitors {
        for ws in &m.workspaces {
            let place = Place::Workspace { monitor: m.index, workspace: ws.index };
            for w in ws.containers.iter().flat_map(|c| &c.windows).chain(&ws.floating) {
                out.insert(w.id.0, place);
            }
        }
    }
    for w in state.sticky.iter().chain(&state.scratchpad) {
        out.insert(w.id.0, Place::Elsewhere);
    }
    out
}

/// Every window the window manager manages and its snapshot lists (hidden ones included).
#[must_use]
pub fn managed_windows(state: &StateSnapshot) -> std::collections::HashSet<u64> {
    places(state).into_keys().collect()
}

/// The monitor nearest to the centre of `rect` (by the distance to its rectangle).
fn nearest_monitor(state: &StateSnapshot, rect: Rect) -> Option<usize> {
    let (cx, cy) = (i64::from(rect.x) + i64::from(rect.width) / 2, i64::from(rect.y) + i64::from(rect.height) / 2);
    let distance = |r: &Rect| {
        let axis = |c: i64, start: i32, len: i32| {
            let (lo, hi) = (i64::from(start), i64::from(start) + i64::from(len.max(1)) - 1);
            if c < lo {
                lo - c
            } else if c > hi {
                c - hi
            } else {
                0
            }
        };
        let (dx, dy) = (axis(cx, r.x, r.width), axis(cy, r.y, r.height));
        dx * dx + dy * dy
    };
    state.monitors.iter().min_by_key(|m| distance(&m.rect)).map(|m| m.index)
}

/// The windows of one button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<'a> {
    /// [`TaskWindow::group_key`] of its windows.
    pub key: String,
    /// Its windows, in list order.
    pub windows: Vec<&'a TaskWindow>,
}

/// The buttons of a taskbar on the bar of `monitor` (in list order). Without window manager
/// state (`state` or `monitor` is `None`) every window is shown whatever the scope.
#[must_use]
pub fn groups<'a>(
    list: &'a TaskList,
    scope: TaskbarScope,
    state: Option<&StateSnapshot>,
    monitor: Option<&MonitorSnapshot>,
) -> Vec<Group<'a>> {
    let places = state.map(places).unwrap_or_default();
    let shown = |w: &TaskWindow| {
        let (Some(state), Some(monitor)) = (state, monitor) else { return true };
        match (scope, places.get(&w.id)) {
            (TaskbarScope::All, _) => true,
            (TaskbarScope::Monitor, Some(Place::Workspace { monitor: m, .. })) => *m == monitor.index,
            (TaskbarScope::Workspace, Some(Place::Workspace { monitor: m, workspace })) => {
                *m == monitor.index && *workspace == monitor.focused_workspace
            }
            // Unmanaged, minimized, sticky and scratchpad windows belong to the monitor they are on.
            (_, Some(Place::Elsewhere) | None) => nearest_monitor(state, w.rect) == Some(monitor.index),
        }
    };
    let mut out: Vec<Group<'a>> = Vec::new();
    for w in list.windows.iter().filter(|w| shown(w)) {
        let key = w.group_key();
        match out.iter_mut().find(|g| g.key == key) {
            Some(g) => g.windows.push(w),
            None => out.push(Group { key, windows: vec![w] }),
        }
    }
    out
}

/// A window title for tooltips and menus.
fn title(w: &TaskWindow) -> String {
    let t = text::sanitize_line(&w.title, MAX_TITLE);
    if t.is_empty() {
        let exe = w.exe.rsplit(['\\', '/']).next().unwrap_or_default();
        text::sanitize_line(exe, MAX_TITLE)
    } else {
        t
    }
}

/// The tooltip of a button: the title of its window, or the number of windows and their titles.
#[must_use]
pub fn tooltip(group: &Group<'_>) -> String {
    match group.windows.as_slice() {
        [one] => title(one),
        windows => {
            let mut lines = vec![format!("{} windows", windows.len())];
            lines.extend(windows.iter().take(TOOLTIP_TITLES).map(|w| title(w)));
            if windows.len() > TOOLTIP_TITLES {
                lines.push("\u{2026}".to_owned());
            }
            lines.join("\r\n")
        }
    }
}

/// The cell of a button.
#[must_use]
pub fn cell(group: &Group<'_>, foreground: Option<u64>, icon_size: u32) -> Cell {
    let active = group.windows.iter().any(|w| Some(w.id) == foreground);
    let tone = if active {
        Tone::Active
    } else if group.windows.iter().all(|w| w.minimized) {
        Tone::Muted
    } else {
        Tone::Normal
    };
    let exe = group.windows.first().map(|w| w.exe.clone()).unwrap_or_default();
    Cell {
        spans: vec![Span::icon(FALLBACK_ICON)],
        tone,
        target: None,
        shrinkable: false,
        image: Some(CellImage {
            key: group.key.clone(),
            exe,
            window: group.windows.first().map_or(0, |w| w.id),
            size: icon_size,
            windows: u8::try_from(group.windows.len()).unwrap_or(u8::MAX),
        }),
        tooltip: tooltip(group),
    }
}

/// What activating window `w` means: managed windows are focused by the window manager (which
/// switches to their workspace), the others are restored and brought to the front by the bar.
fn activate(w: &TaskWindow, managed: &std::collections::HashSet<u64>) -> Action {
    if managed.contains(&w.id) {
        Action::Commands(vec![Command::FocusWindow(WindowId(w.id))])
    } else {
        Action::ActivateWindow(w.id)
    }
}

/// A mouse button released over a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// Left button.
    Left,
    /// Right button.
    Right,
}

/// What a click on `group` does. `managed` are the windows of the window manager state (empty
/// without one).
#[must_use]
pub fn click(
    group: &Group<'_>,
    foreground: Option<u64>,
    managed: &std::collections::HashSet<u64>,
    button: Click,
) -> Action {
    match button {
        Click::Left => {
            let front = foreground.and_then(|f| group.windows.iter().position(|w| w.id == f));
            match (front, group.windows.as_slice()) {
                (Some(_), [only]) => Action::MinimizeWindow(only.id),
                (Some(i), windows) => {
                    windows.get((i + 1) % windows.len()).map_or(Action::None, |w| activate(w, managed))
                }
                (None, windows) => windows.iter().min_by_key(|w| w.z).map_or(Action::None, |w| activate(w, managed)),
            }
        }
        Click::Right => Action::WindowMenu(
            group
                .windows
                .iter()
                .map(|w| WindowMenuEntry {
                    title: title(w),
                    checked: Some(w.id) == foreground,
                    action: activate(w, managed),
                })
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::HashSet;

    use tessera_core::Layout;
    use tessera_core::snapshot::{ContainerSnapshot, WindowSnapshot, WorkspaceSnapshot};

    use super::*;

    fn win(id: u64, exe: &str, started: u64, z: u32) -> TaskWindow {
        TaskWindow {
            id,
            title: format!("window {id}"),
            exe: if exe.is_empty() { String::new() } else { format!(r"C:\Apps\{exe}") },
            minimized: false,
            rect: Rect::new(100, 100, 800, 600),
            started,
            z,
        }
    }

    fn ids(list: &[TaskWindow]) -> Vec<u64> {
        list.iter().map(|w| w.id).collect()
    }

    fn snap(id: u64) -> WindowSnapshot {
        WindowSnapshot { id: WindowId(id), title: String::new(), exe: String::new(), class: String::new() }
    }

    fn ws(index: usize, windows: &[u64], floating: &[u64]) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            index,
            name: index.to_string(),
            layout: Layout::Bsp,
            monocle: false,
            tiling: true,
            focused_container: 0,
            containers: windows.iter().map(|w| ContainerSnapshot { windows: vec![snap(*w)], focused: 0 }).collect(),
            floating: floating.iter().map(|w| snap(*w)).collect(),
        }
    }

    fn mon(index: usize, focused: usize, workspaces: Vec<WorkspaceSnapshot>) -> MonitorSnapshot {
        let x = 1920 * i32::try_from(index).unwrap();
        MonitorSnapshot {
            index,
            id: format!("MON-{index}"),
            name: String::new(),
            alias: None,
            rect: Rect::new(x, 0, 1920, 1080),
            work_area: Rect::new(x, 0, 1920, 1040),
            dpi: 96,
            focused_workspace: focused,
            workspaces,
        }
    }

    /// Monitor 0: workspace 0 (1, 2 tiled, 3 floating), workspace 1 (4, hidden); monitor 1:
    /// workspace 0 (5). Sticky 6, scratchpad 7.
    fn state() -> StateSnapshot {
        StateSnapshot {
            monitors: vec![mon(0, 0, vec![ws(0, &[1, 2], &[3]), ws(1, &[4], &[])]), mon(1, 0, vec![ws(0, &[5], &[])])],
            sticky: vec![snap(6)],
            scratchpad: vec![snap(7)],
            ..StateSnapshot::default()
        }
    }

    #[test]
    fn the_first_list_follows_the_start_of_the_programs_and_keeps_programs_together() {
        let fresh = vec![win(1, "b.exe", 20, 0), win(2, "a.exe", 10, 1), win(3, "b.exe", 30, 2), win(4, "", 5, 3)];
        assert_eq!(ids(&merge(&[], fresh)), [4, 2, 1, 3]);
    }

    #[test]
    fn windows_keep_their_place_and_new_ones_join_their_program() {
        let before = merge(&[], vec![win(1, "a.exe", 1, 0), win(2, "b.exe", 2, 1), win(3, "c.exe", 3, 2)]);
        // A new window of a, a new program d; b changed its title and lost the focus.
        let mut b = win(2, "b.exe", 2, 3);
        b.title = "renamed".into();
        let after = merge(
            &before,
            vec![win(3, "c.exe", 3, 0), b, win(1, "a.exe", 1, 1), win(9, "A.EXE", 9, 2), win(8, "d.exe", 8, 4)],
        );
        assert_eq!(ids(&after), [1, 9, 2, 3, 8]);
        assert_eq!(after[2].title, "renamed", "the new state is taken over");
        // The first window of a closes: a keeps its place.
        let fewer = merge(&after, vec![win(9, "a.exe", 9, 0), win(2, "b.exe", 2, 1), win(3, "c.exe", 3, 2)]);
        assert_eq!(ids(&fewer), [9, 2, 3]);
        assert!(merge(&fewer, Vec::new()).is_empty());
    }

    #[test]
    fn windows_are_grouped_by_executable_and_unknown_programs_stay_alone() {
        let list = TaskList {
            windows: vec![
                win(1, "a.exe", 0, 0),
                win(2, "", 0, 1),
                win(3, "b.exe", 0, 2),
                win(4, "A.exe", 0, 3),
                win(5, "", 0, 4),
            ],
            foreground: None,
        };
        let g = groups(&list, TaskbarScope::All, None, None);
        let keys: Vec<(&str, Vec<u64>)> =
            g.iter().map(|g| (g.key.as_str(), g.windows.iter().map(|w| w.id).collect())).collect();
        assert_eq!(
            keys,
            [
                (r"c:\apps\a.exe", vec![1, 4]),
                ("window:0x2", vec![2]),
                (r"c:\apps\b.exe", vec![3]),
                ("window:0x5", vec![5])
            ]
        );
    }

    #[test]
    fn scopes_follow_the_window_manager_and_the_monitors() {
        let s = state();
        let mut windows: Vec<TaskWindow> = (1..=7).map(|id| win(id, &format!("p{id}.exe"), id, 0)).collect();
        // Unmanaged windows: 8 on monitor 1, 9 off screen left of monitor 0, 10 minimized on
        // monitor 1 (its restored place).
        windows.push(TaskWindow { rect: Rect::new(2500, 100, 400, 300), ..win(8, "p8.exe", 8, 0) });
        windows.push(TaskWindow { rect: Rect::new(-5000, 100, 400, 300), ..win(9, "p9.exe", 9, 0) });
        windows.push(TaskWindow { minimized: true, rect: Rect::new(3000, 0, 400, 300), ..win(10, "p10.exe", 10, 0) });
        // The sticky window is on monitor 1, the scratchpad window on monitor 0.
        windows[5].rect = Rect::new(2000, 10, 100, 100);
        let list = TaskList { windows, foreground: None };
        let shown = |scope, monitor: usize| -> Vec<u64> {
            groups(&list, scope, Some(&s), s.monitors.get(monitor))
                .iter()
                .flat_map(|g| g.windows.iter().map(|w| w.id))
                .collect()
        };
        assert_eq!(shown(TaskbarScope::All, 1), (1..=10).collect::<Vec<_>>());
        assert_eq!(shown(TaskbarScope::Monitor, 0), [1, 2, 3, 4, 7, 9]);
        assert_eq!(shown(TaskbarScope::Monitor, 1), [5, 6, 8, 10]);
        assert_eq!(shown(TaskbarScope::Workspace, 0), [1, 2, 3, 7, 9], "not the hidden workspace");
        assert_eq!(shown(TaskbarScope::Workspace, 1), [5, 6, 8, 10]);
        // Without the window manager every window is shown.
        assert_eq!(groups(&list, TaskbarScope::Workspace, None, None).len(), 10);
        assert_eq!(managed_windows(&s), (1..=7).collect::<HashSet<_>>());
    }

    #[test]
    fn cells_show_the_state_of_the_program() {
        let mut list = TaskList {
            windows: vec![win(1, "a.exe", 0, 0), win(2, "a.exe", 0, 1), win(3, "b.exe", 0, 2)],
            foreground: Some(2),
        };
        list.windows[2].minimized = true;
        let g = groups(&list, TaskbarScope::All, None, None);
        let a = cell(&g[0], list.foreground, 20);
        assert_eq!(a.tone, Tone::Active);
        let image = a.image.unwrap();
        assert_eq!((image.key.as_str(), image.window, image.size, image.windows), (r"c:\apps\a.exe", 1, 20, 2));
        assert_eq!(image.exe, r"C:\Apps\a.exe");
        assert_eq!(a.tooltip, "2 windows\r\nwindow 1\r\nwindow 2");
        let b = cell(&g[1], list.foreground, 20);
        assert_eq!((b.tone, b.tooltip.as_str()), (Tone::Muted, "window 3"), "only minimized windows");
        assert_eq!(cell(&g[1], None, 16).spans, [Span::icon(FALLBACK_ICON)]);
    }

    #[test]
    fn tooltips_are_sanitised_and_bounded() {
        let mut windows: Vec<TaskWindow> = (1..=12).map(|id| win(id, "a.exe", 0, 0)).collect();
        windows[0].title = "line\nbreak\u{202E}".into();
        windows[1].title = String::new();
        let list = TaskList { windows, foreground: None };
        let g = groups(&list, TaskbarScope::All, None, None);
        let lines: Vec<String> = tooltip(&g[0]).split("\r\n").map(str::to_owned).collect();
        assert_eq!(lines.len(), 1 + TOOLTIP_TITLES + 1);
        assert_eq!((lines[0].as_str(), lines[1].as_str(), lines[2].as_str()), ("12 windows", "line break", "a.exe"));
        assert_eq!(lines.last().map(String::as_str), Some("\u{2026}"));
    }

    #[test]
    fn clicks_activate_cycle_and_minimize() {
        let list = TaskList {
            windows: vec![win(1, "a.exe", 0, 5), win(2, "a.exe", 0, 2), win(3, "a.exe", 0, 9), win(4, "b.exe", 0, 0)],
            foreground: Some(4),
        };
        let g = groups(&list, TaskbarScope::All, None, None);
        let managed: HashSet<u64> = [1, 3].into_iter().collect();
        // In the background: the most recently used window of the program.
        assert_eq!(click(&g[0], Some(4), &managed, Click::Left), Action::ActivateWindow(2));
        // In front: the next window, round the list; managed windows go through the window manager.
        assert_eq!(
            click(&g[0], Some(2), &managed, Click::Left),
            Action::Commands(vec![Command::FocusWindow(WindowId(3))])
        );
        assert_eq!(
            click(&g[0], Some(3), &managed, Click::Left),
            Action::Commands(vec![Command::FocusWindow(WindowId(1))])
        );
        // The only window of the program in front is minimized.
        assert_eq!(click(&g[1], Some(4), &managed, Click::Left), Action::MinimizeWindow(4));
        assert_eq!(click(&g[1], None, &managed, Click::Left), Action::ActivateWindow(4));
        let Action::WindowMenu(entries) = click(&g[0], Some(3), &managed, Click::Right) else { panic!("a menu") };
        let summary: Vec<(&str, bool)> = entries.iter().map(|e| (e.title.as_str(), e.checked)).collect();
        assert_eq!(summary, [("window 1", false), ("window 2", false), ("window 3", true)]);
        assert_eq!(entries[1].action, Action::ActivateWindow(2));
    }
}

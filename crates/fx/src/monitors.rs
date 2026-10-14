//! Monitor ordering and the geometric checks behind the pause policy.
//!
//! Monitor indices in the configuration follow the window manager: the daemon's
//! [`StateSnapshot`] lists monitors with `index` and `id`, so monitors are matched by id. Without
//! the daemon (or while it reports a different set of monitors, e.g. during hot-plug) the same
//! order is reproduced locally: sorted by position (x, then y) and id.

use tessera_core::{MonitorInfo, Rect, StateSnapshot};

/// A monitor with its window manager index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderedMonitor {
    /// Index used in the configuration and `tesserac fx wallpaper --monitor`.
    pub index: usize,
    /// Platform information.
    pub info: MonitorInfo,
}

/// Orders monitors like the window manager.
#[must_use]
pub fn order_monitors(monitors: &[MonitorInfo], snapshot: Option<&StateSnapshot>) -> Vec<OrderedMonitor> {
    if let Some(snap) = snapshot {
        let indices: Option<Vec<usize>> =
            monitors.iter().map(|m| snap.monitors.iter().find(|s| s.id == m.id).map(|s| s.index)).collect();
        if let Some(indices) = indices {
            let mut sorted = indices.clone();
            sorted.sort_unstable();
            sorted.dedup();
            // Only trust the daemon if its indices are a permutation of 0..n for our monitors.
            if sorted.len() == monitors.len() && sorted.iter().enumerate().all(|(i, x)| i == *x) {
                let mut out: Vec<OrderedMonitor> = monitors
                    .iter()
                    .zip(indices)
                    .map(|(info, index)| OrderedMonitor { index, info: info.clone() })
                    .collect();
                out.sort_by_key(|m| m.index);
                return out;
            }
        }
    }
    let mut sorted: Vec<&MonitorInfo> = monitors.iter().collect();
    sorted.sort_by(|a, b| (a.rect.x, a.rect.y, &a.id).cmp(&(b.rect.x, b.rect.y, &b.id)));
    sorted.into_iter().enumerate().map(|(index, info)| OrderedMonitor { index, info: info.clone() }).collect()
}

/// Whether the visible workspace of the monitor `id` is filled by tiled windows according to
/// the daemon: at least one tiled container with tiling enabled, or monocle. A paused window
/// manager does not arrange windows, so nothing counts as covered then.
#[must_use]
pub fn covered_by_workspace(snapshot: &StateSnapshot, id: &str) -> bool {
    if snapshot.paused {
        return false;
    }
    let Some(monitor) = snapshot.monitors.iter().find(|m| m.id == id) else { return false };
    let Some(ws) = monitor.workspaces.get(monitor.focused_workspace) else { return false };
    !ws.containers.is_empty() && (ws.tiling || ws.monocle)
}

/// Whether `next` shows a different workspace than `prev` on any monitor (matched by id). The
/// daemon also reports renames and moved windows as `workspace` events; only an actual switch
/// should flash the RGB devices. Without a previous snapshot every event counts as a switch.
#[must_use]
pub fn workspace_switched(prev: Option<&StateSnapshot>, next: &StateSnapshot) -> bool {
    let Some(prev) = prev else { return true };
    next.monitors.iter().any(|m| {
        prev.monitors.iter().find(|p| p.id == m.id).is_some_and(|p| p.focused_workspace != m.focused_workspace)
    })
}

/// The part of `bbox` covered by `rect` in normalized coordinates (`x`, `y`, `width`,
/// `height`), clamped to `0..=1`. Used to sample one monitor of a spanned wallpaper.
#[must_use]
pub fn region_in(rect: &Rect, bbox: &Rect) -> [f32; 4] {
    if bbox.is_empty() || rect.is_empty() {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let (bw, bh) = (bbox.width as f32, bbox.height as f32);
    let x = ((rect.x - bbox.x) as f32 / bw).clamp(0.0, 1.0);
    let y = ((rect.y - bbox.y) as f32 / bh).clamp(0.0, 1.0);
    let w = (rect.width as f32 / bw).clamp(0.0, 1.0 - x);
    let h = (rect.height as f32 / bh).clamp(0.0, 1.0 - y);
    [x, y, w, h]
}

/// Index of the focused workspace on the focused monitor (used to pick the flash colour).
#[must_use]
pub fn focused_workspace_index(snapshot: &StateSnapshot) -> Option<usize> {
    snapshot.monitors.iter().find(|m| m.index == snapshot.focused_monitor).map(|m| m.focused_workspace)
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    !inner.is_empty()
        && outer.x <= inner.x
        && outer.y <= inner.y
        && outer.right() >= inner.right()
        && outer.bottom() >= inner.bottom()
}

/// Whether a foreground window covers a monitor like a fullscreen application: it covers the
/// whole monitor, or it is borderless (no caption) and covers the work area (a borderless
/// window maximized above the taskbar).
#[must_use]
pub fn fullscreen_covers(window: &Rect, has_caption: bool, monitor: &Rect, work_area: &Rect) -> bool {
    contains(window, monitor) || (!has_caption && contains(window, work_area))
}

/// Grid resolution of [`area_covered`] per axis.
const COVERAGE_GRID: i32 = 24;

/// Whether the union of `windows` covers `area` (sampled on a 24×24 grid of cell centres, which
/// tolerates the gaps between tiled windows of a few pixels but not a visible desktop region).
#[must_use]
pub fn area_covered(windows: &[Rect], area: &Rect) -> bool {
    if area.is_empty() || windows.is_empty() {
        return false;
    }
    let at = |origin: i32, extent: i32, g: i32| {
        let offset = (i64::from(2 * g + 1) * i64::from(extent)) / i64::from(2 * COVERAGE_GRID);
        i32::try_from(i64::from(origin) + offset).unwrap_or(origin)
    };
    for gy in 0..COVERAGE_GRID {
        for gx in 0..COVERAGE_GRID {
            let p = tessera_core::Point::new(at(area.x, area.width, gx), at(area.y, area.height, gy));
            if !windows.iter().any(|w| w.contains(p)) {
                return false;
            }
        }
    }
    true
}

/// The bounding box of all monitors (the area of a spanned wallpaper).
#[must_use]
pub fn bounding_box(rects: impl IntoIterator<Item = Rect>) -> Rect {
    let mut iter = rects.into_iter().filter(|r| !r.is_empty());
    let Some(first) = iter.next() else { return Rect::default() };
    let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.right(), first.bottom());
    for rect in iter {
        l = l.min(rect.x);
        t = t.min(rect.y);
        r = r.max(rect.right());
        b = b.max(rect.bottom());
    }
    Rect::from_ltrb(l, t, r, b)
}

#[cfg(test)]
mod tests {
    use tessera_core::snapshot::{ContainerSnapshot, MonitorSnapshot, WorkspaceSnapshot};

    use super::*;

    fn mon(id: &str, x: i32, y: i32) -> MonitorInfo {
        MonitorInfo {
            id: id.into(),
            name: id.into(),
            serial: String::new(),
            rect: Rect::new(x, y, 1920, 1080),
            work_area: Rect::new(x, y, 1920, 1040),
            dpi: 96,
            primary: x == 0 && y == 0,
        }
    }

    fn snap_monitor(id: &str, index: usize) -> MonitorSnapshot {
        MonitorSnapshot {
            index,
            id: id.into(),
            name: id.into(),
            alias: None,
            rect: Rect::default(),
            work_area: Rect::default(),
            dpi: 96,
            focused_workspace: 0,
            workspaces: vec![WorkspaceSnapshot {
                index: 0,
                name: "1".into(),
                layout: tessera_core::Layout::default(),
                monocle: false,
                tiling: true,
                focused_container: 0,
                containers: Vec::new(),
                floating: Vec::new(),
            }],
        }
    }

    #[test]
    fn local_order_is_by_position_then_id() {
        let monitors = vec![mon("C", 1920, 0), mon("A", -1920, 0), mon("B", 0, 0), mon("D", 0, -1080)];
        let order: Vec<(usize, String)> =
            order_monitors(&monitors, None).into_iter().map(|m| (m.index, m.info.id)).collect();
        assert_eq!(order, vec![(0, "A".into()), (1, "D".into()), (2, "B".into()), (3, "C".into())]);
    }

    #[test]
    fn daemon_order_wins_when_consistent() {
        let monitors = vec![mon("A", 0, 0), mon("B", 1920, 0)];
        let mut snap =
            StateSnapshot { monitors: vec![snap_monitor("B", 0), snap_monitor("A", 1)], ..StateSnapshot::default() };
        let order: Vec<String> = order_monitors(&monitors, Some(&snap)).into_iter().map(|m| m.info.id).collect();
        assert_eq!(order, vec!["B", "A"]);
        // The daemon does not know monitor C yet (hot-plug race): fall back to local order.
        let monitors = vec![mon("A", 0, 0), mon("B", 1920, 0), mon("C", 3840, 0)];
        let order: Vec<String> = order_monitors(&monitors, Some(&snap)).into_iter().map(|m| m.info.id).collect();
        assert_eq!(order, vec!["A", "B", "C"]);
        // Inconsistent indices (duplicates) are not trusted either.
        snap.monitors = vec![snap_monitor("A", 0), snap_monitor("B", 0)];
        let order: Vec<String> = order_monitors(&monitors[..2], Some(&snap)).into_iter().map(|m| m.info.id).collect();
        assert_eq!(order, vec!["A", "B"]);
    }

    #[test]
    fn coverage_from_workspace() {
        let mut snap = StateSnapshot { monitors: vec![snap_monitor("A", 0)], ..StateSnapshot::default() };
        assert!(!covered_by_workspace(&snap, "A"), "empty workspace");
        snap.monitors[0].workspaces[0].containers.push(ContainerSnapshot { windows: Vec::new(), focused: 0 });
        assert!(covered_by_workspace(&snap, "A"));
        assert!(!covered_by_workspace(&snap, "missing"));
        snap.monitors[0].workspaces[0].tiling = false;
        assert!(!covered_by_workspace(&snap, "A"), "floating-only workspace");
        snap.monitors[0].workspaces[0].monocle = true;
        assert!(covered_by_workspace(&snap, "A"), "monocle");
        snap.paused = true;
        assert!(!covered_by_workspace(&snap, "A"), "paused window manager");
        snap.paused = false;
        snap.monitors[0].focused_workspace = 5;
        assert!(!covered_by_workspace(&snap, "A"), "out of range workspace index");
    }

    #[test]
    fn focused_workspace() {
        let mut snap = StateSnapshot::default();
        assert_eq!(focused_workspace_index(&snap), None);
        snap.monitors = vec![snap_monitor("A", 0), snap_monitor("B", 1)];
        snap.monitors[1].focused_workspace = 3;
        snap.focused_monitor = 1;
        assert_eq!(focused_workspace_index(&snap), Some(3));
    }

    #[test]
    fn workspace_switches() {
        let a =
            StateSnapshot { monitors: vec![snap_monitor("A", 0), snap_monitor("B", 1)], ..StateSnapshot::default() };
        assert!(workspace_switched(None, &a), "nothing to compare with");
        assert!(!workspace_switched(Some(&a), &a), "a rename or layout change is not a switch");
        let mut b = a.clone();
        b.monitors[1].focused_workspace = 2;
        assert!(workspace_switched(Some(&a), &b));
        // A monitor that appeared in the meantime is not a switch by itself.
        let mut c = a.clone();
        c.monitors.push(snap_monitor("C", 2));
        assert!(!workspace_switched(Some(&a), &c));
    }

    #[test]
    fn regions() {
        let bbox = Rect::new(-1920, 0, 3840, 1080);
        assert_eq!(region_in(&Rect::new(0, 0, 1920, 1080), &bbox), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(region_in(&Rect::new(-1920, 0, 1920, 1080), &bbox), [0.0, 0.0, 0.5, 1.0]);
        assert_eq!(region_in(&Rect::new(0, 0, 10, 10), &Rect::default()), [0.0, 0.0, 1.0, 1.0]);
        let tall = Rect::new(0, 0, 1000, 2000);
        let r = region_in(&Rect::new(0, 500, 1000, 4000), &tall);
        assert!(r[1] + r[3] <= 1.0, "clamped to the bounding box: {r:?}");
    }

    #[test]
    fn fullscreen_geometry() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let work = Rect::new(0, 0, 1920, 1040);
        assert!(fullscreen_covers(&monitor, true, &monitor, &work), "exclusive/borderless fullscreen");
        assert!(fullscreen_covers(&Rect::new(-8, -8, 1936, 1096), true, &monitor, &work), "oversized window");
        assert!(fullscreen_covers(&work, false, &monitor, &work), "borderless maximized");
        assert!(!fullscreen_covers(&work, true, &monitor, &work), "normal maximized window");
        assert!(!fullscreen_covers(&Rect::new(0, 0, 1900, 1080), false, &monitor, &work));
        assert!(!fullscreen_covers(&monitor, false, &Rect::new(1920, 0, 1920, 1080), &Rect::new(1920, 0, 1920, 1040)));
    }

    #[test]
    fn coverage_grid() {
        let area = Rect::new(0, 0, 1920, 1040);
        let left = Rect::new(0, 0, 960, 1040);
        let right = Rect::new(964, 0, 956, 1040); // 4 px gap between tiles
        assert!(area_covered(&[left, right], &area));
        assert!(!area_covered(&[left], &area));
        assert!(!area_covered(&[left, Rect::new(964, 0, 956, 500)], &area));
        assert!(!area_covered(&[], &area));
        assert!(!area_covered(&[area], &Rect::default()));
    }

    #[test]
    fn bounding_boxes() {
        let r = bounding_box([Rect::new(-1920, 200, 1920, 1080), Rect::new(0, 0, 2560, 1440), Rect::default()]);
        assert_eq!(r, Rect::new(-1920, 0, 4480, 1440));
        assert_eq!(bounding_box([]), Rect::default());
    }
}

//! Which monitors get a bar, and which window manager index each monitor has.
//!
//! The window manager orders monitors by position (x, then y, then id) and then applies
//! configuration overrides, so its index is authoritative: when the daemon is connected, a
//! display is matched to the snapshot's monitor **by id** and gets that monitor's index. Without
//! the daemon (or for a display the daemon does not know yet), the index is the display's
//! position in the (x, y, id) ordering.

use tessera_config::bar::{BarMonitors, MonitorFacts};
use tessera_core::{MonitorInfo, Rect, StateSnapshot};

/// A display that may carry a bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorTarget {
    /// Stable monitor id (shared with the window manager).
    pub id: String,
    /// Monitor index as used in commands and in `bar.monitors`.
    pub index: usize,
    /// The index comes from the window manager (rather than the fallback ordering).
    pub from_wm: bool,
    /// Full monitor rectangle (physical pixels).
    pub rect: Rect,
    /// Work area (physical pixels).
    pub work_area: Rect,
    /// Effective DPI.
    pub dpi: u32,
    /// The primary monitor.
    pub primary: bool,
    /// Model name (e.g. `"DELL U2720Q"`).
    pub name: String,
    /// The name of the monitor's `[[monitors]]` entry (from the window manager).
    pub alias: Option<String>,
}

impl MonitorTarget {
    /// What `bar.monitors` and `[[bar.overrides]]` match against.
    #[must_use]
    pub fn facts(&self) -> MonitorFacts<'_> {
        MonitorFacts {
            index: self.index,
            primary: self.primary,
            model: &self.name,
            alias: self.alias.as_deref(),
            id: &self.id,
        }
    }
}

/// Display indices sorted the way the window manager orders monitors without overrides.
#[must_use]
pub fn fallback_order(displays: &[MonitorInfo]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..displays.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&displays[a], &displays[b]);
        (a.rect.x, a.rect.y, &a.id).cmp(&(b.rect.x, b.rect.y, &b.id))
    });
    order
}

/// Assigns monitor indices to the displays, ordered by index.
#[must_use]
pub fn resolve(displays: &[MonitorInfo], state: Option<&StateSnapshot>) -> Vec<MonitorTarget> {
    let order = fallback_order(displays);
    let mut targets: Vec<MonitorTarget> = order
        .iter()
        .enumerate()
        .map(|(position, &i)| {
            let d = &displays[i];
            let wm = state.and_then(|s| s.monitors.iter().find(|m| m.id == d.id));
            MonitorTarget {
                id: d.id.clone(),
                index: wm.map_or(position, |m| m.index),
                from_wm: wm.is_some(),
                rect: d.rect,
                work_area: d.work_area,
                dpi: d.dpi.max(1),
                primary: d.primary,
                name: d.name.clone(),
                alias: wm.and_then(|m| m.alias.clone()),
            }
        })
        .collect();
    targets.sort_by(|a, b| (a.index, !a.from_wm, &a.id).cmp(&(b.index, !b.from_wm, &b.id)));
    targets
}

/// Whether the snapshot `new` gives the monitors the same indices and names as `old`: what
/// [`resolve`] takes from a snapshot (id, index and alias). Window manager events that change
/// windows, focus or workspaces leave the assignment as it is, so the bars need not be
/// reconciled (V2-N19). Allocation free.
#[must_use]
pub fn same_assignment(old: Option<&StateSnapshot>, new: &StateSnapshot) -> bool {
    old.is_some_and(|old| {
        old.monitors.len() == new.monitors.len()
            && old
                .monitors
                .iter()
                .zip(&new.monitors)
                .all(|(a, b)| a.index == b.index && a.id == b.id && a.alias == b.alias)
    })
}

/// The targets selected by `bar.monitors`. Duplicate ids (which should not happen) are
/// ignored so that a monitor never gets two bars.
#[must_use]
pub fn select(targets: &[MonitorTarget], monitors: &BarMonitors) -> Vec<MonitorTarget> {
    let mut seen = std::collections::HashSet::new();
    targets
        .iter()
        .filter(|t| monitors.matches(&t.facts()))
        .filter(|t| !t.rect.is_empty() && seen.insert(t.id.clone()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use tessera_config::bar::BarMonitorKeyword;

    use super::*;
    use crate::workspaces::tests::monitor;

    fn display(id: &str, x: i32, y: i32, primary: bool) -> MonitorInfo {
        MonitorInfo {
            id: id.into(),
            name: id.into(),
            serial: String::new(),
            rect: Rect::new(x, y, 1920, 1080),
            work_area: Rect::new(x, y, 1920, 1040),
            dpi: 96,
            primary,
        }
    }

    #[test]
    fn fallback_orders_by_position_then_id() {
        let d = [
            display("C", 1920, 0, false),
            display("A", -1920, 0, false),
            display("B", 0, 0, true),
            display("A2", 0, 0, false),
        ];
        let ids: Vec<&str> = fallback_order(&d).into_iter().map(|i| d[i].id.as_str()).collect();
        assert_eq!(ids, ["A", "A2", "B", "C"]);
        let t = resolve(&d, None);
        assert_eq!(
            t.iter().map(|t| (t.id.as_str(), t.index)).collect::<Vec<_>>(),
            [("A", 0), ("A2", 1), ("B", 2), ("C", 3)]
        );
        assert!(t.iter().all(|t| !t.from_wm));
    }

    #[test]
    fn daemon_indices_win() {
        let d = [display("LEFT", -1920, 0, false), display("MAIN", 0, 0, true)];
        // The window manager config moved MAIN to index 0 and named it.
        let mut main = monitor(0, "MAIN", 0, vec![]);
        main.alias = Some("Center".into());
        let state = StateSnapshot { monitors: vec![main, monitor(1, "LEFT", 0, vec![])], ..StateSnapshot::default() };
        let t = resolve(&d, Some(&state));
        assert_eq!(
            t.iter().map(|t| (t.id.as_str(), t.index, t.from_wm)).collect::<Vec<_>>(),
            [("MAIN", 0, true), ("LEFT", 1, true)]
        );
        assert_eq!(t[0].facts().alias, Some("Center"));
        let by_alias = BarMonitors::List(vec![tessera_config::bar::BarMonitor::Name("center".into())]);
        assert_eq!(select(&t, &by_alias).len(), 1);
        // A display unknown to the daemon falls back to its position.
        let d = [display("LEFT", -1920, 0, false), display("MAIN", 0, 0, true), display("NEW", 1920, 0, false)];
        let t = resolve(&d, Some(&state));
        let new = t.iter().find(|t| t.id == "NEW").unwrap();
        assert_eq!((new.index, new.from_wm), (2, false));
    }

    /// V2-N19: only index, id and alias changes need a reconciliation.
    #[test]
    fn monitor_assignment_changes() {
        let state = StateSnapshot {
            monitors: vec![monitor(0, "MAIN", 0, vec![]), monitor(1, "SIDE", 0, vec![])],
            ..StateSnapshot::default()
        };
        assert!(!same_assignment(None, &state), "the first snapshot");
        let mut focus = state.clone();
        focus.monitors[1].focused_workspace = 1;
        focus.paused = true;
        assert!(same_assignment(Some(&state), &focus), "focus and workspaces do not matter");
        let mut named = state.clone();
        named.monitors[0].alias = Some("Center".into());
        assert!(!same_assignment(Some(&state), &named));
        let mut swapped = state.clone();
        swapped.monitors[0].index = 1;
        swapped.monitors[1].index = 0;
        assert!(!same_assignment(Some(&state), &swapped));
        let mut fewer = state.clone();
        fewer.monitors.pop();
        assert!(!same_assignment(Some(&state), &fewer));
    }

    #[test]
    fn selection() {
        let d = [display("A", 0, 0, false), display("B", 1920, 0, true), display("C", 3840, 0, false)];
        let t = resolve(&d, None);
        let ids = |m: &BarMonitors| select(&t, m).into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&BarMonitors::Keyword(BarMonitorKeyword::All)), ["A", "B", "C"]);
        assert_eq!(ids(&BarMonitors::Keyword(BarMonitorKeyword::Primary)), ["B"]);
        assert_eq!(ids(&BarMonitors::indices([2, 0, 7])), ["A", "C"]);
        assert!(ids(&BarMonitors::List(vec![])).is_empty());
        // Names match the model name (displays are named after their id in this test).
        let by_name = BarMonitors::List(vec![tessera_config::bar::BarMonitor::Name("b".into())]);
        assert_eq!(ids(&by_name), ["B"]);
        // Duplicate ids and empty rectangles never produce bars.
        let mut dup = d.to_vec();
        dup.push(display("A", 5760, 0, false));
        dup.push(MonitorInfo { rect: Rect::default(), ..display("Z", 9000, 0, false) });
        let t = resolve(&dup, None);
        assert_eq!(select(&t, &BarMonitors::default()).len(), 3);
    }
}

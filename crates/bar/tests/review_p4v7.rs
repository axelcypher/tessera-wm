//! Tests of the follow-up review of phase 4, attempt 7 (`docs/reviews/phase-4-attempt-7.md`),
//! adopted from `review-tests/phase-4-attempt-7.rs`: the taskbar's stable order, scopes, clicks,
//! handles and icon sizes.
//!
//! Changes against the reviewer's version: the imports of an integration test, and
//! `p4v7_finding_a_window_without_program_gets_a_button_of_its_own` is now an `ok_` test (the
//! pure behaviour is unchanged; P4v7-N2 was fixed in the platform layer).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use tessera_bar::taskbar::{Click, TaskList, TaskWindow, cell, click, groups, icon_px, managed_windows, merge};
use tessera_bar::widget::Action;
use tessera_config::bar::TaskbarScope;
use tessera_core::snapshot::MonitorSnapshot;
use tessera_core::{Command, Rect, StateSnapshot, WindowId};

use std::collections::HashSet;

use tessera_core::Layout;
use tessera_core::snapshot::{ContainerSnapshot, WindowSnapshot, WorkspaceSnapshot};

/// A small deterministic generator (xorshift64*), so that the cases need no extra crate.
struct P4v7Rng(u64);

impl P4v7Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// Window `id` always belongs to the same program (one of five, or an unknown one for id % 7 == 0).
fn p4v7_win(id: u64, rng: &mut P4v7Rng) -> TaskWindow {
    let exe = if id.is_multiple_of(7) { String::new() } else { format!(r"C:\Apps\p{}.exe", id % 5) };
    let x = i32::try_from(rng.below(6000)).unwrap() - 1500;
    TaskWindow {
        id,
        title: format!("w{id}"),
        exe,
        minimized: rng.below(4) == 0,
        rect: Rect::new(x, i32::try_from(rng.below(1200)).unwrap() - 60, 400, 300),
        started: rng.below(50),
        z: u32::try_from(rng.below(100)).unwrap(),
    }
}

fn p4v7_keys_contiguous(list: &[TaskWindow]) -> bool {
    let mut seen: Vec<String> = Vec::new();
    for w in list {
        let k = w.group_key();
        if seen.last() != Some(&k) {
            if seen.contains(&k) {
                return false;
            }
            seen.push(k);
        }
    }
    true
}

/// Property: after any sequence of enumerations the list is exactly the fresh windows, the
/// surviving windows keep their relative order, and the windows of a program stay together.
#[test]
fn p4v7_ok_merge_is_a_stable_permutation_that_keeps_programs_together() {
    let mut rng = P4v7Rng(0x9E37_79B9_7F4A_7C15);
    for _case in 0..3_000 {
        let mut list: Vec<TaskWindow> = Vec::new();
        for _step in 0..6 {
            let n = rng.below(25);
            let mut ids: Vec<u64> = (0..n).map(|_| 1 + rng.below(30)).collect();
            ids.sort_unstable();
            ids.dedup();
            let fresh: Vec<TaskWindow> = ids.iter().map(|id| p4v7_win(*id, &mut rng)).collect();
            let before: Vec<u64> = list.iter().map(|w| w.id).collect();
            let after = merge(&list, fresh.clone());
            let mut got: Vec<u64> = after.iter().map(|w| w.id).collect();
            // The surviving windows keep their order.
            let survivors: Vec<u64> = got.iter().copied().filter(|id| before.contains(id)).collect();
            let expected: Vec<u64> = before.iter().copied().filter(|id| ids.contains(id)).collect();
            assert_eq!(survivors, expected);
            assert!(p4v7_keys_contiguous(&after), "{after:?}");
            // The new state of every window is taken over.
            for w in &after {
                assert_eq!(Some(w), fresh.iter().find(|f| f.id == w.id));
            }
            got.sort_unstable();
            assert_eq!(got, ids, "exactly the fresh windows");
            list = after;
        }
    }
}

fn p4v7_snap(id: u64) -> WindowSnapshot {
    WindowSnapshot { id: WindowId(id), title: String::new(), exe: String::new(), class: String::new() }
}

fn p4v7_state() -> StateSnapshot {
    let ws = |index: usize, tiled: &[u64], floating: &[u64]| WorkspaceSnapshot {
        index,
        name: index.to_string(),
        layout: Layout::Bsp,
        monocle: false,
        tiling: true,
        focused_container: 0,
        // One stack of two windows per workspace, so that stacked windows are covered.
        containers: vec![ContainerSnapshot { windows: tiled.iter().map(|w| p4v7_snap(*w)).collect(), focused: 0 }],
        floating: floating.iter().map(|w| p4v7_snap(*w)).collect(),
    };
    let mon = |index: usize, focused: usize, workspaces: Vec<WorkspaceSnapshot>| MonitorSnapshot {
        index,
        id: format!("MON-{index}"),
        name: String::new(),
        alias: None,
        rect: Rect::new(1920 * i32::try_from(index).unwrap(), 0, 1920, 1080),
        work_area: Rect::new(1920 * i32::try_from(index).unwrap(), 0, 1920, 1040),
        dpi: 96,
        focused_workspace: focused,
        workspaces,
    };
    StateSnapshot {
        monitors: vec![
            mon(0, 1, vec![ws(0, &[1, 2], &[3]), ws(1, &[4, 5], &[])]),
            mon(1, 0, vec![ws(0, &[6, 8], &[]), ws(1, &[9], &[10])]),
        ],
        sticky: vec![p4v7_snap(11)],
        scratchpad: vec![p4v7_snap(12)],
        ..StateSnapshot::default()
    }
}

fn p4v7_shown(list: &TaskList, scope: TaskbarScope, s: &StateSnapshot, monitor: usize) -> Vec<u64> {
    groups(list, scope, Some(s), s.monitors.get(monitor)).iter().flat_map(|g| g.windows.iter().map(|w| w.id)).collect()
}

/// Property: with the monitor scope every window is on exactly one bar, the workspace scope shows
/// a subset of it, and `all` shows everything; managed windows follow the window manager, not
/// their rectangle.
#[test]
fn p4v7_ok_monitor_scopes_partition_the_windows() {
    let s = p4v7_state();
    let managed = managed_windows(&s);
    assert_eq!(managed, (1..=12).filter(|i| *i != 7).collect::<HashSet<_>>());
    let mut rng = P4v7Rng(0xD1B5_4A32_D192_ED03);
    for _case in 0..2_000 {
        let n = 1 + rng.below(20);
        let mut ids: Vec<u64> = (0..n).map(|_| 1 + rng.below(25)).collect();
        ids.sort_unstable();
        ids.dedup();
        let windows = merge(&[], ids.iter().map(|id| p4v7_win(*id, &mut rng)).collect());
        let list = TaskList { windows, foreground: None };
        let mut all: Vec<u64> = list.windows.iter().map(|w| w.id).collect();
        all.sort_unstable();
        let mut union = Vec::new();
        for m in 0..2 {
            let mon = p4v7_shown(&list, TaskbarScope::Monitor, &s, m);
            let ws = p4v7_shown(&list, TaskbarScope::Workspace, &s, m);
            assert!(ws.iter().all(|w| mon.contains(w)), "workspace ⊆ monitor");
            // Hidden workspaces: 1, 2, 3 (monitor 0, workspace 0) and 9, 10 (monitor 1, workspace 1).
            for hidden in [1, 2, 3, 9, 10] {
                assert!(!ws.contains(&hidden));
            }
            for managed_here in if m == 0 { [1, 2, 3, 4, 5] } else { [6, 8, 9, 10, 6] } {
                if all.contains(&managed_here) {
                    assert!(mon.contains(&managed_here), "managed {managed_here} on monitor {m}");
                }
            }
            union.extend(mon);
            let mut every = p4v7_shown(&list, TaskbarScope::All, &s, m);
            every.sort_unstable();
            assert_eq!(every, all);
        }
        union.sort_unstable();
        assert_eq!(union, all, "every window on exactly one bar");
    }
}

/// Property: left clicks on the program in front walk through all of its windows and come back
/// to the first; with a single window the click minimizes it.
#[test]
fn p4v7_ok_left_clicks_cycle_through_every_window_of_the_program() {
    let mut rng = P4v7Rng(0x1234_5678_9ABC_DEF1);
    let managed: HashSet<u64> = HashSet::new();
    for _case in 0..2_000 {
        let n = 1 + rng.below(6);
        let windows: Vec<TaskWindow> = (1..=n)
            .map(|id| TaskWindow {
                exe: r"C:\a.exe".into(),
                z: u32::try_from(rng.below(50)).unwrap(),
                ..p4v7_win(id, &mut rng)
            })
            .collect();
        let first = windows.iter().min_by_key(|w| w.z).map(|w| w.id).unwrap();
        let list = TaskList { windows, foreground: None };
        let g = groups(&list, TaskbarScope::All, None, None);
        assert_eq!(g.len(), 1);
        assert_eq!(click(&g[0], Some(999), &managed, Click::Left), Action::ActivateWindow(first));
        if n == 1 {
            assert_eq!(click(&g[0], Some(first), &managed, Click::Left), Action::MinimizeWindow(first));
            continue;
        }
        let mut seen = HashSet::new();
        let mut front = first;
        for _ in 0..n {
            seen.insert(front);
            let Action::ActivateWindow(next) = click(&g[0], Some(front), &managed, Click::Left) else {
                panic!("activates the next window")
            };
            front = next;
        }
        assert_eq!(front, first, "back at the start after one round");
        assert_eq!(seen.len(), usize::try_from(n).unwrap(), "every window once");
    }
}

/// Minimized managed windows are not in the arrangement (snapshot), so the bar restores them
/// itself; the window manager then sees the restore. A right click lists the same actions.
#[test]
fn p4v7_ok_minimized_managed_windows_are_restored_by_the_bar() {
    let s = p4v7_state();
    let managed = managed_windows(&s);
    let list = TaskList {
        windows: vec![
            TaskWindow { id: 1, exe: "a.exe".into(), z: 3, ..TaskWindow::default() },
            TaskWindow { id: 7, exe: "a.exe".into(), minimized: true, z: 1, ..TaskWindow::default() },
        ],
        foreground: None,
    };
    let g = groups(&list, TaskbarScope::All, Some(&s), s.monitors.first());
    assert_eq!(click(&g[0], None, &managed, Click::Left), Action::ActivateWindow(7));
    let Action::WindowMenu(entries) = click(&g[0], Some(1), &managed, Click::Right) else { panic!("a menu") };
    assert_eq!(entries[0].action, Action::Commands(vec![Command::FocusWindow(WindowId(1))]));
    assert!(entries[0].checked && !entries[1].checked);
    assert_eq!(entries[1].action, Action::ActivateWindow(7));
}

/// `focus-window` parses what `Display` writes, in both spellings, and rejects 0, a minus sign and
/// overflow (a leading `+` is accepted, as by `u64::from_str`; harmless).
#[test]
fn p4v7_ok_window_handles_parse_and_round_trip() {
    let mut rng = P4v7Rng(0xABCD_EF01_2345_6789);
    for _ in 0..5_000 {
        let v = 1 + rng.below(u64::MAX - 1);
        let id = WindowId(v);
        assert_eq!(id.to_string().parse::<WindowId>(), Ok(id));
        assert_eq!(v.to_string().parse::<WindowId>(), Ok(id));
        assert_eq!(Command::parse(&format!("focus-window {id}")).unwrap(), Command::FocusWindow(id));
        assert_eq!(Command::parse(&Command::FocusWindow(id).to_string()).ok(), Some(Command::FocusWindow(id)));
    }
    assert_eq!("0X1A2B".parse::<WindowId>(), Ok(WindowId(0x1a2b)));
    for bad in ["0", "0x0", "0x", "-1", "18446744073709551616", "0x1_0", "x1"] {
        assert!(bad.parse::<WindowId>().is_err(), "{bad}");
    }
    assert!(Command::parse("focus-window").is_err() && Command::parse("focus-window 1 2").is_err());
}

/// A window whose program is unknown gets a button of its own (with the placeholder glyph, as
/// its key `window:0x…` has no executable). Since P4v7-N2 the platform layer keeps the last
/// known program of a packaged app whose content window left its frame, so this only happens
/// for windows whose program was never known.
#[test]
fn p4v7_ok_a_window_without_program_gets_a_button_of_its_own() {
    let settings = r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe";
    let w =
        |id: u64, exe: &str, minimized: bool| TaskWindow { id, exe: exe.into(), minimized, ..TaskWindow::default() };
    let before = merge(&[], vec![w(1, settings, false), w(2, settings, false), w(3, "b.exe", false)]);
    assert_eq!(groups(&TaskList { windows: before.clone(), foreground: None }, TaskbarScope::All, None, None).len(), 2);
    let after = merge(&before, vec![w(1, settings, false), w(2, "", true), w(3, "b.exe", false)]);
    let list = TaskList { windows: after, foreground: None };
    let g = groups(&list, TaskbarScope::All, None, None);
    let keys: Vec<&str> = g.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(keys, [settings.to_lowercase().as_str(), "window:0x2", "b.exe"]);
    let c = cell(&g[1], None, 16);
    assert_eq!(c.image.map(|i| i.exe), Some(String::new()), "no executable to read an icon from");
}

/// Icon sizes in physical pixels stay within what the icon code accepts.
#[test]
fn p4v7_ok_icon_pixels_are_bounded() {
    for size in [0, 1, 8, 16, 64, 1_000, u32::MAX] {
        for dpi in [0, 72, 96, 144, 192, 288, 480, u32::MAX] {
            let px = icon_px(size, dpi);
            assert!((8..=256).contains(&px), "{size} {dpi} {px}");
            assert!(tessera_common::app_icon::SIZES.contains(&i32::try_from(px).unwrap()));
        }
    }
    assert_eq!(icon_px(16, 96), 16);
    assert_eq!(icon_px(16, 192), 32);
}

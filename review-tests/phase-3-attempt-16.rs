// Review phase 3, attempt 16 (re-check of P3v15-N1 to N5, commit e1ed94b on top of 952e78a).
//
// One group of tests as a macro (the tests need private items of the daemon's manager tests).
// To run it, append the line to the file named and run the command; revert afterwards.
//
// * manager: end of `crates/daemon/src/manager/tests.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-16.rs"); p3v16_manager!();`
//            `cargo test -p tessera-daemon --lib p3v16_`
//
// `bug` tests assert the current (wrong or questionable) behaviour and are meant to be inverted
// once it is fixed; `info` tests record behaviour worth knowing; `ok` tests check that something
// works.

#[allow(unused_macros)]
macro_rules! p3v16_manager {
    () => {
        fn p3v16_ids(m: &Manager<Desktop>, mi: usize) -> Vec<Vec<WindowId>> {
            m.wm().snapshot().monitors[mi].workspaces[0]
                .containers
                .iter()
                .map(|c| c.windows.iter().map(|w| w.id).collect())
                .collect()
        }

        /// Tears a tab out of `chrome.exe 1`, drags it to the second monitor (cursor at
        /// 2600,200) and keeps the button down. Returns the new window.
        fn p3v16_tear_out(m: &mut Manager<Desktop>, id: u64, exe: &str) -> WindowId {
            m.platform.button_down = true;
            let torn = m.platform.add(id, exe);
            raw(m, RawKind::Shown, torn);
            raw(m, RawKind::Foreground, torn);
            raw(m, RawKind::MoveSizeStart, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            advance(m, 500);
            torn
        }

        /// P3v16-N1: a window that merely appears while the button is pressed (no move loop:
        /// a window opened by a double-click, which Windows delivers on the second press) is
        /// "dropped" at the cursor after the release: it swaps with the tile under the cursor
        /// instead of going where a new window goes (`new_window_position = "end"`).
        #[test]
        fn p3v16_bug_window_opened_under_a_click_swaps_with_the_tile_under_the_cursor() {
            let env = Env::new("p3v16-click");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "a.exe");
            let b = d.add(2, "b.exe");
            let mut m = env.manager(d);
            m.start();
            assert_eq!(p3v16_ids(&m, 0), vec![vec![a], vec![b]]);
            // Double-click in the first tile; the new window shows before the button is up.
            m.platform.cursor = Point { x: 20, y: 20 };
            m.platform.button_down = true;
            let c = m.platform.add(3, "c.exe");
            raw(&mut m, RawKind::Shown, c);
            raw(&mut m, RawKind::Foreground, c);
            assert!(!m.wm().is_managed(c));
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(c));
            // Current behaviour: c took a's place, a went to the end.
            assert_eq!(p3v16_ids(&m, 0), vec![vec![c], vec![b], vec![a]]);
        }

        /// Comparison for N1: the same window without the pressed button goes to the end.
        #[test]
        fn p3v16_info_window_opened_without_a_click_goes_to_the_end() {
            let env = Env::new("p3v16-noclick");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "a.exe");
            let b = d.add(2, "b.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.cursor = Point { x: 20, y: 20 };
            let c = m.platform.add(3, "c.exe");
            raw(&mut m, RawKind::Shown, c);
            assert_eq!(p3v16_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
        }

        /// P3v16-N2: with `new_window = "append"` the torn-out tab joins the stack of the
        /// focused window (the source window); the drop on the second monitor then takes the
        /// whole stack, the source window included, along.
        #[test]
        fn p3v16_bug_append_drop_takes_the_source_window_along() {
            let env = Env::new("p3v16-append");
            env.write_config(&format!("{BASE_CONFIG}[general]\nnew_window = \"append\"\n"));
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(m.wm().is_managed(a));
            let torn = p3v16_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            assert_eq!(p3v16_ids(&m, 0), Vec::<Vec<WindowId>>::new(), "the source window left its monitor");
            assert_eq!(p3v16_ids(&m, 1), vec![vec![a, torn]]);
        }

        /// P3v16-N3: monocle on the focused monitor: the drop on the second monitor is ignored
        /// (`tiled_drag_end` returns before it looks at the cursor's monitor), the window stays
        /// on the focused monitor, as in P3v15-N1.
        #[test]
        fn p3v16_bug_monocle_drop_on_the_second_monitor_is_ignored() {
            let env = Env::new("p3v16-monocle");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(matches!(command(&mut m, "toggle-monocle"), Response::Ok { .. }));
            let torn = p3v16_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 0);
            assert_eq!(p3v16_ids(&m, 0).concat().len(), 2);
            assert!(p3v16_ids(&m, 0).concat().contains(&a));
        }

        /// P3v16-N4: a slow-start window torn out and dropped on the second monitor: the hold
        /// ends, the slow-start delay starts over and the later plain recheck places it like a
        /// new window on the focused monitor (the drop position is lost).
        #[test]
        fn p3v16_bug_slow_start_window_loses_the_drop_position() {
            let env = Env::new("p3v16-slow");
            env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n"));
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let s = p3v16_tear_out(&mut m, 2, "slow.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, s);
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(!m.wm().is_managed(s), "the slow-start delay runs");
            advance(&mut m, 1_000);
            assert!(m.wm().is_managed(s));
            assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 0, "not where it was dropped");
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 2);
        }

        /// P3v16-N5: a drag that lasts longer than the 30-s limit: the timer places the window
        /// at the cursor position of that moment and marks it `dropped`; the real drop later is
        /// then swallowed as the "late end of the move loop".
        #[test]
        fn p3v16_bug_drag_longer_than_the_limit_swallows_the_real_drop() {
            let env = Env::new("p3v16-long");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.cursor = Point { x: 600, y: 200 };
            advance(&mut m, 31_000);
            assert!(m.wm().is_managed(torn), "managed after the limit while still dragged");
            // Still dragged, now onto the second monitor, and dropped there.
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 0, "the real drop is ignored");
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 2);
        }

        /// `dropped` stays behind when the end of the move loop came first (it triggered the
        /// recheck); a later real drag starts with `MoveSizeStart`, which clears it, so the
        /// drag is not swallowed.
        #[test]
        fn p3v16_ok_stale_dropped_entry_does_not_swallow_a_later_drag() {
            let env = Env::new("p3v16-stale");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v16_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn), "placed right away at the end of the move loop");
            assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 1);
            advance(&mut m, 5_000);
            // Dragged back to the first monitor later.
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(500, 100, 400, 300);
            m.platform.cursor = Point { x: 600, y: 200 };
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            assert_eq!(m.wm().snapshot().monitors[1].workspaces[0].window_count(), 0);
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 2);
        }

        /// The end of the move loop places the window at once (timer due now), without waiting
        /// for the next look at the button.
        #[test]
        fn p3v16_ok_move_end_places_without_waiting_for_the_poll() {
            let env = Env::new("p3v16-now");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v16_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn));
        }

        /// A torn-out window that floats by rule follows the drop to the second monitor.
        #[test]
        fn p3v16_ok_floating_rule_follows_the_drop() {
            let env = Env::new("p3v16-float");
            env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"pip.exe\"\naction = \"float\"\n"));
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v16_tear_out(&mut m, 2, "pip.exe");
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            let snapshot = m.wm().snapshot();
            assert_eq!(snapshot.monitors[1].workspaces[0].floating.len(), 1);
            assert_eq!(snapshot.monitors[0].workspaces[0].floating.len(), 0);
        }

        /// A torn-out window that reports itself maximized is tiled where it was dropped.
        #[test]
        fn p3v16_ok_maximized_torn_window_tiled_where_dropped() {
            let env = Env::new("p3v16-max");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v16_tear_out(&mut m, 2, "chrome.exe");
            m.platform.windows.get_mut(&torn).unwrap().info.flags.maximized = true;
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            assert_eq!(p3v16_ids(&m, 1), vec![vec![torn]]);
        }

        /// A workspace rule: dropped on another monitor, the drop wins over the rule (the window
        /// joins the focused workspace there); the scratchpad keeps the window hidden.
        #[test]
        fn p3v16_info_workspace_rule_is_overridden_by_a_drop_on_another_monitor() {
            let env = Env::new("p3v16-rule");
            env.write_config(&format!(
                "{BASE_CONFIG}[[rules]]\nexe = \"web.exe\"\nmonitor = 0\nworkspace = 1\n[[rules]]\nexe = \"pad.exe\"\nscratchpad = true\n"
            ));
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v16_tear_out(&mut m, 2, "web.exe");
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            let snapshot = m.wm().snapshot();
            assert_eq!(snapshot.monitors[0].workspaces[1].window_count(), 0, "not on the rule's workspace");
            assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "where it was dropped");

            let pad = p3v16_tear_out(&mut m, 3, "pad.exe");
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(pad));
            assert!(!m.platform.visible(pad), "the scratchpad keeps it hidden");
        }

        /// Paused: the window is managed after the release, the layout is not touched.
        #[test]
        fn p3v16_ok_paused_release_does_not_move_anything() {
            let env = Env::new("p3v16-paused");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(matches!(command(&mut m, "toggle-pause"), Response::Ok { .. }));
            let before = m.platform.info(a).unwrap().rect;
            let torn = p3v16_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert_eq!(m.platform.info(a).unwrap().rect, before);
            assert_eq!(m.platform.info(torn).unwrap().rect, Rect::new(2500, 100, 400, 300));
        }
    };
}

// Review phase 3, attempt 17 (re-check of P3v16-N1, N5 to N7, commit 5578043).
//
// One group of tests as a macro (the tests need private items of the daemon's manager tests).
// To run it, append the line to the file named and run the command; revert afterwards.
//
// * manager: end of `crates/daemon/src/manager/tests.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-17.rs"); p3v17_manager!();`
//            `cargo test -p tessera-daemon --lib p3v17_`
//
// `bug` tests assert the current (wrong or questionable) behaviour and are meant to be inverted
// once it is fixed; `info` tests record behaviour worth knowing; `ok` tests check that something
// works.

#[allow(unused_macros)]
macro_rules! p3v17_manager {
    () => {
        fn p3v17_ids(m: &Manager<Desktop>, mi: usize) -> Vec<Vec<WindowId>> {
            m.wm().snapshot().monitors[mi].workspaces[0]
                .containers
                .iter()
                .map(|c| c.windows.iter().map(|w| w.id).collect())
                .collect()
        }

        /// P3v16-N1, other monitor: a window opened by a double-click while the cursor is on
        /// the second monitor stays on the focused monitor (`new_window_monitor`), it is not
        /// "dropped" where the cursor is.
        #[test]
        fn p3v17_ok_double_click_window_ignores_the_cursor_monitor() {
            let env = Env::new("p3v17-click2");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "a.exe");
            let mut m = env.manager(d);
            m.start();
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a]]);
            m.platform.cursor = Point { x: 2600, y: 200 };
            m.platform.button_down = true;
            let c = m.platform.add(3, "c.exe");
            m.platform.windows.get_mut(&c).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            raw(&mut m, RawKind::Shown, c);
            raw(&mut m, RawKind::Foreground, c);
            assert!(!m.wm().is_managed(c));
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(c));
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a], vec![c]]);
            assert!(p3v17_ids(&m, 1).is_empty());
        }

        /// A window that appears while the user drags another (managed) window is not marked
        /// as dragged: the move loop belongs to the other window.
        #[test]
        fn p3v17_ok_window_shown_during_another_drag_goes_where_new_windows_go() {
            let env = Env::new("p3v17-other");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "a.exe");
            let b = d.add(2, "b.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            m.platform.cursor = Point { x: 20, y: 20 };
            raw(&mut m, RawKind::MoveSizeStart, b);
            let c = m.platform.add(3, "c.exe");
            raw(&mut m, RawKind::Shown, c);
            // b is dropped where it was (its own tile), the button goes up.
            m.platform.cursor = Point { x: 1500, y: 500 };
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, b);
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(c));
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
        }

        /// A torn-out window that is destroyed during the drag leaves no mark behind: a later
        /// window with the same (reused) handle, opened by a double-click, goes where new
        /// windows go.
        #[test]
        fn p3v17_ok_destroyed_window_leaves_no_drag_mark_for_a_reused_handle() {
            let env = Env::new("p3v17-reuse");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "a.exe");
            let b = d.add(2, "b.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(3, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.windows.remove(&torn);
            m.platform.z.retain(|x| *x != torn);
            raw(&mut m, RawKind::Destroyed, torn);
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            advance(&mut m, 2_000);
            // The handle is reused by a window opened with a double-click in the first tile.
            m.platform.cursor = Point { x: 20, y: 20 };
            m.platform.button_down = true;
            let c = m.platform.add(3, "c.exe");
            raw(&mut m, RawKind::Shown, c);
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(c));
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a], vec![b], vec![c]]);
        }

        /// P3v17-N1: the move loop ended while the button stayed down (Chrome: the tab is
        /// docked into another window), then the 30-s limit ran out: the window is managed by
        /// a plain `Recheck`, and its entry in `held_drags` stays behind. When the application
        /// later hides the window and shows it again under a click (no drag), it is "dropped"
        /// at the cursor and swaps with the tile there, the symptom of P3v16-N1.
        #[test]
        fn p3v17_bug_stale_drag_entry_places_a_later_click_window_at_the_cursor() {
            let env = Env::new("p3v17-stale");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "a.exe");
            let b = d.add(2, "b.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(3, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            // The move loop ends, the button stays down.
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(!m.wm().is_managed(torn));
            advance(&mut m, 31_000);
            assert!(m.wm().is_managed(torn), "managed after the limit");
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a], vec![b], vec![torn]]);
            m.platform.button_down = false;
            advance(&mut m, 1_000);
            // Its application hides it ...
            m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = false;
            raw(&mut m, RawKind::Hidden, torn);
            assert!(!m.wm().is_managed(torn));
            advance(&mut m, 1_000);
            // ... and shows it again under a click in the first tile.
            m.platform.cursor = Point { x: 20, y: 20 };
            m.platform.button_down = true;
            m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = true;
            raw(&mut m, RawKind::Shown, torn);
            assert!(!m.wm().is_managed(torn));
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            // Correct would be `[[a], [b], [torn]]` (where new windows go).
            assert_eq!(p3v17_ids(&m, 0), vec![vec![torn], vec![b], vec![a]]);
        }

        /// The move loop ended while the button stayed down and the limit runs out before the
        /// release: managed like a new window (focused monitor), the later release does not
        /// move it to the monitor under the cursor (there is no move loop left to end).
        #[test]
        fn p3v17_info_limit_after_the_move_end_manages_like_a_new_window() {
            let env = Env::new("p3v17-limit");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 31_000);
            assert!(m.wm().is_managed(torn));
            m.platform.button_down = false;
            advance(&mut m, 1_000);
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a], vec![torn]]);
        }

        /// Order: the move loop is reported before the window counts as held (no show or
        /// activation under the button before `MoveSizeStart`). The window is not marked as
        /// dragged and goes where new windows go after the release.
        #[test]
        fn p3v17_info_move_start_before_the_hold_is_not_a_drag() {
            let env = Env::new("p3v17-order");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::MoveSizeStart, torn);
            raw(&mut m, RawKind::Shown, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            assert_eq!(p3v17_ids(&m, 0), vec![vec![a], vec![torn]]);
            assert!(p3v17_ids(&m, 1).is_empty());
        }
    };
}

// Review phase 3, attempt 15 (addendum: windows that appear under a held mouse button, commit
// 952e78a; phase 1 checked as well).
//
// One group of tests as a macro (the tests need private items of the daemon's manager tests).
// To run it, append the line to the file named and run the command; revert afterwards.
//
// * manager: end of `crates/daemon/src/manager/tests.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-15.rs"); p3v15_manager!();`
//            `cargo test -p tessera-daemon --lib p3v15_`

#[allow(unused_macros)]
macro_rules! p3v15_manager {
    () => {
        /// P3v15-N1: a tab torn out on the first monitor and dropped on the second one is
        /// arranged on the focused (first) monitor, not where it was dropped. A managed window
        /// dragged the same way lands under the cursor (`drag_end_uses_the_cursor_position`).
        /// Asserts the current behaviour.
        #[test]
        fn p3v15_bug_torn_tab_dropped_on_the_second_monitor_lands_on_the_focused_one() {
            let env = Env::new("p3v15-drop");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(m.wm().is_managed(a));
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1);

            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::Foreground, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            // Dragged to the second monitor and dropped there.
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            advance(&mut m, 500);
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            let snapshot = m.wm().snapshot();
            assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 0, "not where it was dropped");
            assert_eq!(snapshot.monitors[0].workspaces[0].window_count(), 2, "on the focused monitor");
        }

        /// For comparison with P3v15-N1: without the hold (the behaviour before the change, here
        /// with the button reading as released) the same drag ends as a drag of a managed window
        /// and the drop on the second monitor decides.
        #[test]
        fn p3v15_info_without_the_hold_the_drop_decides() {
            let env = Env::new("p3v15-drop-before");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(m.wm().is_managed(a));
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::Foreground, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            advance(&mut m, 500);
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            let snapshot = m.wm().snapshot();
            assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "dropped on the second monitor");
        }

        /// P3v15-N1, timing: Windows reports the end of the move loop only once the application
        /// has processed the release. If the recheck of the poll comes first, the window is
        /// managed, and the late `MoveSizeEnd` is taken for the drag end of a managed window: then
        /// the drop on the second monitor decides after all. Where the tab lands depends on the
        /// timing.
        #[test]
        fn p3v15_bug_placement_depends_on_whether_the_move_end_comes_before_the_poll() {
            let env = Env::new("p3v15-race");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::Foreground, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(2500, 100, 400, 300);
            m.platform.cursor = Point { x: 2600, y: 200 };
            advance(&mut m, 500);
            m.platform.button_down = false;
            // The poll sees the release before the move loop of the busy application has ended.
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 2);
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            let snapshot = m.wm().snapshot();
            assert_eq!(snapshot.monitors[1].workspaces[0].window_count(), 1, "now the drop decides");
            assert_eq!(snapshot.monitors[0].workspaces[0].window_count(), 1);
        }

        /// The `manage` command takes a held window at once; the later recheck leaves it alone and
        /// the hold is over.
        #[test]
        fn p3v15_ok_manage_command_takes_a_held_window() {
            let env = Env::new("p3v15-manage");
            env.write_config(BASE_CONFIG);
            let mut m = env.manager(Desktop::with_monitors(1));
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::Foreground, torn);
            assert!(!m.wm().is_managed(torn));
            assert!(matches!(command(&mut m, "manage"), Response::Ok { .. }));
            assert!(m.wm().is_managed(torn));
            assert!(!m.wm().is_held(torn, m.platform.now.get()));
            advance(&mut m, 300);
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(torn));
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1);
        }

        /// The whole window dragged by its only tab (a managed window) and attached to another
        /// window: the application hides it during the drag, the core forgets it and the layout
        /// closes the gap while the button is still down (as before the change). Dragged out
        /// again, it is held and arranged only after the release.
        #[test]
        fn p3v15_info_single_tab_window_attached_and_detached_during_the_drag() {
            let env = Env::new("p3v15-single");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "chrome.exe");
            let b = d.add(2, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(m.wm().is_managed(a) && m.wm().is_managed(b));

            m.platform.button_down = true;
            raw(&mut m, RawKind::MoveSizeStart, b);
            // Over the tab strip of `a`: hidden by Chrome.
            m.platform.windows.get_mut(&b).unwrap().info.flags.visible = false;
            raw(&mut m, RawKind::Hidden, b);
            assert!(!m.wm().is_managed(b), "forgotten while the button is down");
            assert_eq!(m.wm().snapshot().monitors[0].workspaces[0].window_count(), 1, "the layout closes the gap");
            // Dragged out again: shown, held.
            m.platform.windows.get_mut(&b).unwrap().info.flags.visible = true;
            raw(&mut m, RawKind::Shown, b);
            assert!(!m.wm().is_managed(b));
            advance(&mut m, 400);
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, b);
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(m.wm().is_managed(b));
        }

        /// A click on a window Tessera ignores (a tool window) with the button down holds it for
        /// a moment; after the release nothing changes, and the next window that appears without
        /// a pressed button is managed at once.
        #[test]
        fn p3v15_ok_click_on_an_ignored_window_while_held() {
            let env = Env::new("p3v15-ignored");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "a.exe");
            let tool = d.add(2, "tool.exe");
            d.windows.get_mut(&tool).unwrap().info.flags.tool_window = true;
            let mut m = env.manager(d);
            m.start();
            assert!(m.wm().is_managed(a) && !m.wm().is_managed(tool));
            m.platform.button_down = true;
            m.platform.foreground = Some(tool);
            raw(&mut m, RawKind::Foreground, tool);
            assert!(m.wm().is_held(tool, m.platform.now.get()));
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(!m.wm().is_managed(tool));
            assert!(!m.wm().is_held(tool, m.platform.now.get()));
            let c = m.platform.add(3, "c.exe");
            raw(&mut m, RawKind::Shown, c);
            assert!(m.wm().is_managed(c), "managed at once without a pressed button");
        }

        /// A slow-start window that appears under a held button: the slow-start delay runs after
        /// the release.
        #[test]
        fn p3v15_ok_slow_start_delay_runs_after_the_release() {
            let env = Env::new("p3v15-slow");
            env.write_config(&format!(
                "{BASE_CONFIG}[[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n"
            ));
            let mut m = env.manager(Desktop::with_monitors(1));
            m.start();
            m.platform.button_down = true;
            let s = m.platform.add(2, "slow.exe");
            raw(&mut m, RawKind::Shown, s);
            advance(&mut m, 1_000);
            assert!(!m.wm().is_managed(s));
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(!m.wm().is_managed(s), "the slow-start delay starts now");
            advance(&mut m, 400);
            assert!(m.wm().is_managed(s));
        }

        /// A held window that is hidden when the button is released and shown again later is
        /// managed by that show (the hold is over).
        #[test]
        fn p3v15_ok_hidden_at_release_and_shown_later() {
            let env = Env::new("p3v15-hidden");
            env.write_config(BASE_CONFIG);
            let mut m = env.manager(Desktop::with_monitors(1));
            m.start();
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = false;
            raw(&mut m, RawKind::Hidden, torn);
            m.platform.button_down = false;
            advance(&mut m, tessera_core::wm::HELD_RECHECK_MS);
            assert!(!m.wm().is_managed(torn));
            m.platform.windows.get_mut(&torn).unwrap().info.flags.visible = true;
            raw(&mut m, RawKind::Shown, torn);
            assert!(m.wm().is_managed(torn));
        }
    };
}

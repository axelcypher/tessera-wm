// Review phase 3, attempt 18 (addendum: P3v17-N1 to N3 and the code review of PR #14,
// commits 178ae5e and 5554498).
//
// One group of tests as a macro (the tests need private items of the daemon's manager tests).
// To run it, append the line to the file named and run the command; revert afterwards.
//
// * manager: end of `crates/daemon/src/manager/tests.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-18.rs"); p3v18_manager!();`
//            `cargo test -p tessera-daemon --lib p3v18_`
//
// `bug` tests assert the current (wrong or questionable) behaviour and are meant to be inverted
// once it is fixed; `info` tests record behaviour worth knowing; `ok` tests check that something
// works.

#[allow(unused_macros)]
macro_rules! p3v18_manager {
    () => {
        fn p3v18_ids(m: &Manager<Desktop>, mi: usize) -> Vec<Vec<WindowId>> {
            m.wm().snapshot().monitors[mi].workspaces[0]
                .containers
                .iter()
                .map(|c| c.windows.iter().map(|w| w.id).collect())
                .collect()
        }

        /// Tears a window of `exe` out (shown and activated under the pressed button, move
        /// loop started), drags it to the second monitor (cursor 2600,200) and keeps the
        /// button down.
        fn p3v18_tear_out(m: &mut Manager<Desktop>, id: u64, exe: &str) -> WindowId {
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

        fn p3v18_positions(m: &Manager<Desktop>, w: WindowId) -> Vec<Rect> {
            m.platform
                .applied
                .iter()
                .filter_map(|e| match e {
                    Effect::Position { window, rect, .. } if *window == w => Some(*rect),
                    _ => None,
                })
                .collect()
        }

        /// `drop_cursor`: the cursor is read when the move loop ends. A cursor that moves on
        /// before the timer looks (up to 100 ms later in the real loop) does not change where
        /// the window goes.
        #[test]
        fn p3v18_ok_drop_uses_the_cursor_of_the_move_end() {
            let env = Env::new("p3v18-cursor");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            // The move loop ends on the second monitor; the event is handled without a flush of
            // the timers, and the cursor is already back on the first monitor when they fire.
            m.handle(Msg::Raw(RawEvent { kind: RawKind::MoveSizeEnd, window: torn }));
            m.platform.cursor = Point { x: 200, y: 200 };
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn));
            assert_eq!(p3v18_ids(&m, 1), vec![vec![torn]], "where the move loop ended");
            assert_eq!(p3v18_ids(&m, 0), vec![vec![a]]);
        }

        /// P3v16-N3 (status): monocle on the focused monitor, the tab is dropped on the second
        /// monitor: `place_new` now puts it on the monitor under the cursor, so the monocle
        /// workspace no longer swallows the drop.
        #[test]
        fn p3v18_ok_monocle_on_the_focused_monitor_keeps_the_drop_on_the_other() {
            let env = Env::new("p3v18-monocle");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(matches!(command(&mut m, "toggle-monocle"), Response::Ok { .. }));
            let torn = p3v18_tear_out(&mut m, 2, "chrome.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn));
            assert_eq!(p3v18_ids(&m, 1), vec![vec![torn]], "on the monitor where it was dropped");
            assert_eq!(p3v18_ids(&m, 0), vec![vec![a]]);
        }

        /// Monocle on the monitor under the cursor: the dropped window joins that workspace
        /// (it stays in the monocle view, there is no tile under the cursor).
        #[test]
        fn p3v18_info_monocle_on_the_drop_monitor_takes_the_window() {
            let env = Env::new("p3v18-monocle-here");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "chrome.exe");
            let b = d.add(3, "b.exe");
            let mut m = env.manager(d);
            m.start();
            assert!(matches!(command(&mut m, "toggle-monocle"), Response::Ok { .. }));
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            m.platform.cursor = Point { x: 50, y: 50 };
            advance(&mut m, 300);
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn));
            assert_eq!(p3v18_ids(&m, 0).concat().len(), 3);
            assert!(p3v18_ids(&m, 0).concat().contains(&a) && p3v18_ids(&m, 0).concat().contains(&b));
        }

        /// A `stack` group: the dropped tab gets a tile of its own, the stack of the window it
        /// was torn out of stays as it is.
        #[test]
        fn p3v18_ok_stack_group_drop_gets_a_tile_of_its_own() {
            let env = Env::new("p3v18-stack");
            env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"chrome.exe\"\nstack = \"web\"\n"));
            let mut d = Desktop::with_monitors(1);
            let a = d.add(1, "chrome.exe");
            let b = d.add(3, "b.exe");
            let mut m = env.manager(d);
            m.start();
            assert_eq!(p3v18_ids(&m, 0), vec![vec![a], vec![b]]);
            m.platform.button_down = true;
            let torn = m.platform.add(2, "chrome.exe");
            raw(&mut m, RawKind::Shown, torn);
            raw(&mut m, RawKind::MoveSizeStart, torn);
            // Dropped on b's tile (right half).
            m.platform.windows.get_mut(&torn).unwrap().info.rect = Rect::new(1200, 300, 400, 300);
            m.platform.cursor = Point { x: 1400, y: 500 };
            advance(&mut m, 300);
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn));
            let ids = p3v18_ids(&m, 0);
            assert_eq!(ids.len(), 3, "a tile of its own: {ids:?}");
            assert!(ids.iter().all(|c| c.len() == 1), "no stack: {ids:?}");
        }

        /// Sticky rule: the dropped window stays where it was dropped (on the second monitor);
        /// it is not moved to the centre of the focused monitor as before the change.
        #[test]
        fn p3v18_ok_sticky_drop_stays_on_the_drop_monitor() {
            let env = Env::new("p3v18-sticky");
            env.write_config(&format!(
                "{BASE_CONFIG}[[rules]]\nexe = \"pip.exe\"\naction = \"manage\"\nsticky = true\n"
            ));
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "pip.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(m.wm().is_managed(torn));
            assert!(
                p3v18_positions(&m, torn).iter().all(|r| r.x >= 1920),
                "not moved off the drop monitor: {:?}",
                p3v18_positions(&m, torn)
            );
        }

        /// Floating rule: the dropped window floats on the visible workspace of the drop
        /// monitor and is not moved.
        #[test]
        fn p3v18_ok_float_drop_floats_on_the_drop_monitor() {
            let env = Env::new("p3v18-float");
            env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"fl.exe\"\naction = \"float\"\n"));
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "fl.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(matches!(
                m.wm().locate(torn),
                Some(tessera_core::wm::Location::Floating { monitor: 1, .. })
            ));
            assert!(p3v18_positions(&m, torn).iter().all(|r| r.x >= 1920));
        }

        /// Scratchpad rule: the rule wins over the drop, the window disappears into the
        /// scratchpad when it is released (the documentation does not mention it).
        #[test]
        fn p3v18_info_scratchpad_rule_wins_over_the_drop() {
            let env = Env::new("p3v18-pad");
            env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"pad.exe\"\nscratchpad = true\n"));
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "pad.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            advance(&mut m, 0);
            assert!(matches!(m.wm().locate(torn), Some(tessera_core::wm::Location::Scratchpad(_))));
            assert!(!m.platform.visible(torn));
        }

        /// The 30-s limit runs out during the move loop; the timer keeps waiting, but any other
        /// path into `try_manage` (here a title change of the page in the dragged tab) manages
        /// the window in the middle of the drag: the layout jumps under the mouse.
        #[test]
        fn p3v18_bug_title_change_after_the_limit_tiles_during_the_drag() {
            let env = Env::new("p3v18-title");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "chrome.exe");
            advance(&mut m, 31_000);
            assert!(!m.wm().is_managed(torn), "the timer does not tile it");
            m.platform.windows.get_mut(&torn).unwrap().info.title = "(1) Inbox - Chrome".into();
            raw(&mut m, RawKind::NameChanged, torn);
            assert!(m.wm().is_managed(torn), "bug: tiled during the move loop");
        }

        /// The move loop ended while the button stayed down (docked), then the application
        /// starts a new move loop for the same window (torn out again) and the drag lasts
        /// beyond the limit: the `drop_cursor` entry of the first end is still there, so
        /// `in_move_loop` is false and the window is tiled during the second move loop.
        #[test]
        fn p3v18_bug_stale_drop_cursor_tiles_a_second_move_loop_after_the_limit() {
            let env = Env::new("p3v18-redrag");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            d.add(1, "chrome.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "chrome.exe");
            raw(&mut m, RawKind::MoveSizeEnd, torn); // docked, button still down
            advance(&mut m, 1_000);
            assert!(!m.wm().is_managed(torn));
            raw(&mut m, RawKind::MoveSizeStart, torn); // torn out again
            advance(&mut m, 31_000);
            assert!(m.wm().is_managed(torn), "bug: tiled during the second move loop");
        }

        /// `pending_drop` stays behind when the delayed slow-start recheck does not manage the
        /// window (hidden meanwhile). Shown again later under a click (no drag), it is placed
        /// at the old drop position instead of where new windows go.
        #[test]
        fn p3v18_bug_stale_pending_drop_places_a_later_click_window_at_the_old_drop() {
            let env = Env::new("p3v18-pending");
            env.write_config(&format!("{BASE_CONFIG}[[rules]]\nexe = \"slow.exe\"\noptions = [\"slow-start\"]\n"));
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "a.exe");
            let mut m = env.manager(d);
            m.start();
            let s = p3v18_tear_out(&mut m, 2, "slow.exe");
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, s);
            advance(&mut m, 0);
            assert!(!m.wm().is_managed(s), "the slow-start delay runs");
            // Hidden by its application during the delay: the delayed recheck does not manage it.
            m.platform.windows.get_mut(&s).unwrap().info.flags.visible = false;
            advance(&mut m, 2_000);
            assert!(!m.wm().is_managed(s));
            // Later shown again on the first monitor under a click, no move loop.
            m.platform.cursor = Point { x: 200, y: 200 };
            m.platform.windows.get_mut(&s).unwrap().info.rect = Rect::new(100, 100, 400, 300);
            m.platform.windows.get_mut(&s).unwrap().info.flags.visible = true;
            m.platform.button_down = true;
            raw(&mut m, RawKind::Shown, s);
            raw(&mut m, RawKind::Foreground, s);
            advance(&mut m, 200);
            m.platform.button_down = false;
            advance(&mut m, 2_000);
            assert!(m.wm().is_managed(s));
            assert_eq!(p3v18_ids(&m, 0), vec![vec![a]], "bug: not where new windows go");
            assert_eq!(p3v18_ids(&m, 1), vec![vec![s]], "bug: at the old drop position");
        }

        /// The internal-error restart clears the drag marks: a window torn out before the
        /// panic and shown later under a click is not "dropped".
        #[test]
        fn p3v18_ok_restart_after_an_internal_error_forgets_the_drag() {
            let env = Env::new("p3v18-panic");
            env.write_config(BASE_CONFIG);
            let mut d = Desktop::with_monitors(2);
            let a = d.add(1, "a.exe");
            let mut m = env.manager(d);
            m.start();
            let torn = p3v18_tear_out(&mut m, 2, "chrome.exe");
            assert!(m.held_drags.contains(&torn));
            m.platform.button_down = false;
            raw(&mut m, RawKind::MoveSizeEnd, torn);
            assert!(m.drop_cursor.contains_key(&torn));
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(|_| {}));
            m.platform.explode.store(true, Ordering::SeqCst);
            let result = catch_unwind(AssertUnwindSafe(|| {
                m.handle(Msg::Raw(RawEvent { kind: RawKind::NameChanged, window: torn }))
            }));
            std::panic::set_hook(previous);
            assert!(result.is_err());
            m.recover_from_panic();
            assert!(m.held_drags.is_empty(), "cleared by the restart");
            assert!(m.drop_cursor.is_empty());
            let _ = a;
        }
    };
}

// Review phase 3, attempt 14 (re-check of P3v13-N1 to N6).
//
// Two groups of tests as macros; each group runs at its own place (the tests need private items
// of those modules). To run a group, append the two lines to the file named and run the
// command; revert afterwards.
//
// * worker:  `crates/daemon/src/win/worker.rs`, inside `mod tests` (before its closing brace):
//            `include!("../../../../review-tests/phase-3-attempt-14.rs"); p3v14_worker!();`
//            `cargo +1.97.0 test -p tessera-daemon --lib p3v14_`
// * sim:     end of `crates/daemon/src/manager/sim.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-14.rs"); p3v14_sim!();`
//            `cargo +1.97.0 test -p tessera-daemon --lib p3v14_`

#[allow(unused_macros)]
macro_rules! p3v14_worker {
    () => {
        /// A window with alpha 254 that a previous instance left counts as Tessera's and is
        /// reset: an alpha just below 255 would make a busy focused window look opaque at once
        /// and still be recognised by the next start (suggestion for P3v14-N1).
        #[test]
        fn p3v14_ok_alpha_254_left_by_an_instance_is_reset() {
            let _gui = crate::win::gdi_test_lock();
            let w = TestWindow::left_translucent(254);
            let mut layered = HashSet::new();
            assert!(reset_alpha(&mut layered, w.raw()));
            assert!(!w.layered());
            assert!(layered.is_empty());
        }

        /// P3v13-N1 end to end through the worker thread and its queue: a translucent window is
        /// busy when it gets the focus and Tessera stops (`flush` reports it, it stays
        /// translucent); a new worker (the next start) adopts it with `ResetAlpha` and, once the
        /// window answers again, the retry makes it opaque and no longer layered.
        #[test]
        fn p3v14_ok_stop_while_busy_then_next_start_through_the_worker() {
            use std::sync::mpsc::channel;
            use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

            fn pump_until(stop: &std::sync::mpsc::Receiver<()>) {
                while stop.try_recv().is_err() {
                    let mut msg = MSG::default();
                    // SAFETY: the message loop of this thread's own window.
                    unsafe {
                        while PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&raw const msg);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }

            let _gui = crate::win::gdi_test_lock();
            let (window_tx, window_rx) = channel();
            let (busy_tx, busy_rx) = channel::<()>();
            let (busy_ack_tx, busy_ack_rx) = channel::<()>();
            let (answer_tx, answer_rx) = channel::<()>();
            let (done_tx, done_rx) = channel::<()>();
            let owner = std::thread::spawn(move || {
                let w = TestWindow::new(WINDOW_EX_STYLE(0));
                window_tx.send(w.raw()).unwrap();
                pump_until(&busy_rx);
                busy_ack_tx.send(()).unwrap();
                answer_rx.recv().unwrap();
                pump_until(&done_rx);
            });
            let raw = window_rx.recv().unwrap();
            let alpha = |raw: isize| {
                let mut a = 0u8;
                // SAFETY: attribute query with a valid out pointer.
                unsafe { GetLayeredWindowAttributes(hwnd(raw), None, Some(&raw mut a), None) }.ok().map(|()| a)
            };
            // SAFETY: style query.
            let layered_now =
                |raw: isize| unsafe { GetWindowLongPtrW(hwnd(raw), GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 != 0;

            let (msg_tx, _msg_rx) = crossbeam_channel::unbounded();
            let first = StyleWorker::spawn(msg_tx.clone()).unwrap();
            first.send(StyleCmd::Alpha { hwnd: raw, alpha: Some(110) });
            assert_eq!(first.flush(Duration::from_secs(2)), Some(vec![]));
            assert_eq!(alpha(raw), Some(110));
            busy_tx.send(()).unwrap();
            busy_ack_rx.recv().unwrap();
            // The focus, then the stop.
            first.send(StyleCmd::Alpha { hwnd: raw, alpha: None });
            assert_eq!(first.flush(Duration::from_millis(900)), Some(vec![raw]));
            drop(first);
            assert_eq!(alpha(raw), Some(110), "stays translucent, so the next start knows it");
            assert!(layered_now(raw));
            // The next start.
            let second = StyleWorker::spawn(msg_tx).unwrap();
            second.send(StyleCmd::ResetAlpha { hwnd: raw });
            assert_eq!(second.flush(Duration::from_millis(900)), Some(vec![raw]));
            answer_tx.send(()).unwrap();
            assert_eq!(second.flush(Duration::from_secs(4)), Some(vec![]));
            assert!(!layered_now(raw));
            drop(second);
            done_tx.send(()).unwrap();
            owner.join().unwrap();
        }
    };
}

#[allow(unused_macros)]
macro_rules! p3v14_sim {
    () => {
        fn p3v14_two_apps_one_translucent() -> Vec<Step> {
            vec![
                Step::Spawn { slot: 0, kind: Kind::App, variant: 2, share: None },
                Step::Spawn { slot: 1, kind: Kind::App, variant: 2, share: None },
                Step::Settle,
                Step::Click(1),
                Step::Settle,
            ]
        }

        /// Focused while hung (`Alpha(None)` waits), then the process crashes; the window
        /// answers after the restart and the next stop finds it restored.
        #[test]
        fn p3v14_ok_sim_focused_while_hung_then_crash() {
            for panic_hook in [false, true] {
                let mut steps = p3v14_two_apps_one_translucent();
                steps.extend([
                    Step::Hang(0),
                    Step::Click(0),
                    Step::Settle,
                    Step::Crash { panic_hook, lost_recovery: 0, lost_session: 0 },
                    Step::Hang(0),
                    Step::Settle,
                    Step::Stop,
                ]);
                run_session(HidingBehaviour::Hide, &[], &steps);
            }
        }

        /// Focused while hung, the window answers again within the same session: no layering
        /// is left, also after the focus moves away and back.
        #[test]
        fn p3v14_ok_sim_hung_window_answers_in_the_same_session() {
            let mut steps = p3v14_two_apps_one_translucent();
            steps.extend([
                Step::Hang(0),
                Step::Click(0),
                Step::Settle,
                Step::Hang(0),
                Step::Settle,
                Step::Click(1),
                Step::Settle,
                Step::Click(0),
                Step::Settle,
                Step::Stop,
            ]);
            run_session(HidingBehaviour::Hide, &[], &steps);
        }

        /// Hung over two stops in a row, then it answers: still restored at the third stop.
        #[test]
        fn p3v14_ok_sim_hung_over_two_stops() {
            let mut steps = p3v14_two_apps_one_translucent();
            steps.extend([Step::Hang(0), Step::Stop, Step::Stop, Step::Hang(0), Step::Settle, Step::Stop]);
            run_session(HidingBehaviour::Hide, &[], &steps);
        }
    };
}

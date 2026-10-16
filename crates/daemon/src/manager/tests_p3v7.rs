//! Tests of the phase 3 review, attempt 7 (`docs/reviews/phase-3-attempt-7.md`), adopted from
//! `review-tests/phase-3-attempt-7.rs`. A child module of the desktop simulation, which since
//! this review runs `StyleCmd::RestoreToNormal` on its simulated style worker
//! (`StyleOp::RestoreToNormal`, from `review-tests/phase-3-attempt-7-sim-style-worker.patch`), so
//! that the order of the style worker and the window's own queue is the real one.
//!
//! `bug_show_behind_a_waiting_placement_change_is_lost_at_a_stop` failed on `9b1a5aa` with that
//! model (P3v7-N1: the show waited behind the placement change on the style worker and was
//! dropped at the stop). The show is posted to the window again; the test is now
//! `show_of_a_window_with_a_waiting_placement_change_runs_after_a_stop`.

use super::*;

/// Found by `random_desktop_sessions_minimize` with the patch (after 1 466 cases): a natively
/// maximized window whose application does not respond is minimized by minimize-hiding, the core
/// asks to end its maximization (`RestoreToNormal` waits on the style worker), and Tessera stops.
/// The show of the stop waits behind the placement change and is dropped with the worker: the
/// window stays minimized after Tessera has ended ("after a stop: windows left changed by
/// Tessera: 0x118 is still minimized"). Before `ea1d40a` the show was posted to the window and
/// ran once the application responded again.
#[test]
fn show_of_a_window_with_a_waiting_placement_change_runs_after_a_stop() {
    let initial = [];
    let steps = [
        Step::Spawn { slot: 3, kind: Kind::App, variant: 2, share: None },
        Step::Spawn { slot: 6, kind: Kind::Maximized, variant: 2, share: Some(7) },
        Step::Hang(6),
        Step::Maximize(3),
        Step::Hotkey(175),
        Step::RunAll,
    ];
    eprintln!("hotkey 175 = {:?}", HOTKEYS[175 % HOTKEYS.len()]);
    run_session(HidingBehaviour::Minimize, &initial, &steps);
}

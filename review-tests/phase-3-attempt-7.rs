// Review phase 3, attempt 7: the show of `WinPlatform::show` that goes through the style worker
// (P3v6-N1 fix, `StyleCmd::ShowNoActivate` behind `StyleCmd::RestoreToNormal`).
//
// The desktop simulation posts `RestoreToNormal` and `ShowNoActivate` into the window's own
// queue ("the style worker's requests and the window's own run in one queue here",
// `sim.rs:1214-1215`), although it models the style worker with its queue and hung windows for the
// other style commands (`StyleOp`, `run_styles`, `Step::Hang`, `Step::Styles`). The patch
// `phase-3-attempt-7-sim-style-worker.patch` (test code only) sends both through the simulated
// style worker when `REVIEW_STYLE_SHOW` is set, like `WinPlatform` does.
//
// Use: apply the patch, add `#[path = "../../../../review-tests/phase-3-attempt-7.rs"] mod
// tests_review_p3v7;` at the end of `crates/daemon/src/manager/sim.rs`, then
// `REVIEW_STYLE_SHOW=1 cargo test -p tessera-daemon --release --lib tests_review_p3v7 -- --nocapture`.
//
// `bug_*` is red with `REVIEW_STYLE_SHOW=1` on `9b1a5aa` (P3v7-N1) and green without it.

use super::*;

/// Found by `random_desktop_sessions_minimize` with the patch (after 1 466 cases): a natively
/// maximized window whose application does not respond is minimized by minimize-hiding, the core
/// asks to end its maximization (`RestoreToNormal` waits on the style worker), and Tessera stops.
/// The show of the stop waits behind the placement change and is dropped with the worker: the
/// window stays minimized after Tessera has ended ("after a stop: windows left changed by
/// Tessera: 0x118 is still minimized"). Before `ea1d40a` the show was posted to the window and
/// ran once the application responded again.
#[test]
fn bug_show_behind_a_waiting_placement_change_is_lost_at_a_stop() {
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

//! Review of phase 3 (Windows daemon), attempt 5: tests of the reviewer
//! (`docs/reviews/phase-3-attempt-5.md`) for `ee8907f` (RV6-1 on the daemon side:
//! `Platform::release_hidden`, `unmaximize_now(…, restoring)`, the deferred restore that no
//! longer drops a deferred unmaximize; P3v4-N1: `Manager::kept_at_a_frame`).
//!
//! Like `tests_p3v4` they are a child module of the desktop simulation (`manager/sim.rs`): its
//! executor mirrors `win::platform::WinPlatform`, the mover and the style queue are the daemon's
//! own, and every step runs all of the simulation's oracles. For the run this file was copied as
//! `crates/daemon/src/manager/review_p3v5.rs` into a copy of the workspace outside the
//! repository, with
//!
//! ```text
//! #[path = "review_p3v5.rs"]
//! mod review_p3v5;
//! ```
//!
//! at the end of `sim.rs`; `cargo test -p tessera-daemon review_p3v5 -- --nocapture`.
//! `ok_*` tests check behaviour the review relies on.

use super::*;

/// Index of an IPC command in the simulation's command list.
fn command(name: &str) -> u8 {
    u8::try_from(COMMANDS.iter().position(|c| *c == name).expect("command in the list")).expect("fits")
}

/// Runs `steps` like the property test does (with all oracles after every step).
fn steps(world: &mut World, steps: &[Step]) {
    for step in steps {
        world.step += 1;
        let n = world.step;
        world.sim().step = n;
        world.snapshot_files();
        world.sim().now += 7;
        world.sim().poll_mover();
        world.sim().log(format!("step {n}: {step:?}"));
        world.apply(step);
        world.check_step();
    }
}

/// A window maximized natively on workspace 0, hidden (workspace 1 shown), with an unmaximize
/// the executor deferred (the core asks for it after a monitor change, a restart or a stack drag).
fn hidden_maximized_window_with_deferred_unmaximize(world: &mut World) -> WindowId {
    let w = handle(1);
    steps(world, &[Step::Settle, Step::Click(1), Step::Maximize(1), Step::Settle]);
    assert!(world.sim().windows[&w].info.flags.maximized, "maximized by the user");
    steps(world, &[Step::Command(command("focus-workspace 1")), Step::Settle]);
    world.m().platform.apply(&Effect::Unmaximize(w));
    assert!(world.sim().exec.deferred_unmaximize.contains(&w), "deferred while hidden");
    w
}

/// Hide-hiding: the application shows its window again itself (no show of Tessera's). The core
/// no longer keeps it hidden, the executor carries out the deferred unmaximize.
#[test]
fn ok_hide_hidden_maximized_window_shown_by_its_application_leaves_the_maximization() {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(HidingBehaviour::Hide, &initial, &[]);
    let w = hidden_maximized_window_with_deferred_unmaximize(&mut world);
    assert!(!world.sim().windows[&w].info.flags.visible, "hidden with SW_HIDE");
    steps(&mut world, &[Step::AppShow(1), Step::Settle]);
    let f = world.sim().windows[&w].info.flags;
    eprintln!("after AppShow: {f:?}");
    assert!(f.visible && !f.minimized, "shown by its application: {f:?}");
    assert!(!f.maximized, "still maximized after its application showed it");
    assert!(!world.sim().exec.deferred_unmaximize.contains(&w), "nothing deferred any more");
    world.finish();
}

/// Minimize-hiding: a restore deferred while the window was hidden (`Effect::Restore`) and a
/// deferred unmaximize are both carried out when Tessera shows the window (before `ee8907f` the
/// deferred restore dropped the unmaximize).
#[test]
fn ok_deferred_restore_and_deferred_unmaximize_both_run_at_the_show() {
    for hiding in [HidingBehaviour::Minimize, HidingBehaviour::Hide] {
        let initial = [(0, Kind::App), (1, Kind::App)];
        let mut world = World::new(hiding, &initial, &[]);
        let w = hidden_maximized_window_with_deferred_unmaximize(&mut world);
        world.m().platform.apply(&Effect::Restore(w));
        assert!(world.sim().exec.deferred_restore.contains(&w), "{hiding:?}: restore deferred while hidden");
        steps(&mut world, &[Step::Command(command("focus-workspace 0")), Step::Settle]);
        let f = world.sim().windows[&w].info.flags;
        eprintln!("{hiding:?}: after the show: {f:?}");
        assert!(f.visible && !f.minimized, "{hiding:?}: shown: {f:?}");
        assert!(!f.maximized, "{hiding:?}: still maximized after the show");
        world.finish();
    }
}

/// Minimize-hiding: the application hides the window Tessera keeps minimized (closed to the
/// tray) while the unmaximize is deferred, and shows it again later. The executor drops the
/// deferred request at the release (the window is invisible); what the window looks like when
/// it comes back is printed, and the simulation's oracles run on every step.
#[test]
fn ok_minimize_hidden_maximized_window_hidden_and_shown_by_its_application() {
    for back in [Step::AppShow(1), Step::AppReveal(1)] {
        let initial = [(0, Kind::App), (1, Kind::App)];
        let mut world = World::new(HidingBehaviour::Minimize, &initial, &[]);
        let w = hidden_maximized_window_with_deferred_unmaximize(&mut world);
        steps(&mut world, &[Step::AppHide(1), Step::Settle]);
        let hidden = world.sim().windows[&w].info.flags;
        let deferred = world.sim().exec.deferred_unmaximize.contains(&w);
        eprintln!("{back:?}: after AppHide: {hidden:?}, deferred {deferred}");
        steps(&mut world, &[Step::Wait(5_000), back.clone(), Step::Settle]);
        let f = world.sim().windows[&w].info.flags;
        let managed = world.m().wm().is_managed(w);
        let marked = world.m().wm().monitors().iter().any(|m| m.workspaces.iter().any(|ws| ws.maximized == Some(w)));
        eprintln!("{back:?}: back: {f:?}, managed {managed}, has the marker {marked}");
        world.finish();
    }
}

/// Minimize-hiding, the user restores the window from the taskbar (RV6-1 on the daemon side):
/// how many times the window was visibly maximized after Tessera showed it, compared with the
/// user's restore. Both paths end with the window restored to its normal state.
#[test]
fn ok_minimize_hidden_maximized_window_shown_by_tessera_ends_normal() {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(HidingBehaviour::Minimize, &initial, &[]);
    let w = hidden_maximized_window_with_deferred_unmaximize(&mut world);
    // Tessera shows it; the window's queued requests run one at a time.
    steps(&mut world, &[Step::Command(command("focus-workspace 0")), Step::DeliverAll]);
    let mut seen = Vec::new();
    while !world.sim().windows[&w].queue.is_empty() {
        world.sim().run_next(w);
        let f = world.sim().windows[&w].info.flags;
        seen.push((f.minimized, f.maximized));
    }
    eprintln!("(minimized, maximized) after each request of the window: {seen:?}");
    steps(&mut world, &[Step::Settle]);
    let f = world.sim().windows[&w].info.flags;
    assert!(f.visible && !f.minimized && !f.maximized, "{f:?}");
    world.finish();
}

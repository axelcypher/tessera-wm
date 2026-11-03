//! Tests of the phase 3 review, attempt 5 (`docs/reviews/phase-3-attempt-5.md`), adopted from
//! `review-tests/phase-3-attempt-5.rs`. Like `tests_p3v4` they are a child module of the desktop
//! simulation (`manager/sim.rs`) and run all of its oracles after every step. Run them with
//! `cargo test -p tessera-daemon tests_p3v5 -- --nocapture`.
//!
//! Change against the reviewer's version: `ok_minimize_hidden_maximized_window_shown_by_tessera_ends_normal`
//! also asserts that the window is never maximized on its way back (P3v5-N1: an unmaximize of a
//! window that minimize-hiding keeps minimized changes its placement at once, so the restore
//! that shows it brings it back in its normal state; before, it came back maximized for a
//! moment and a second request ended the maximization). It is now
//! `ok_minimize_hidden_maximized_window_shown_by_tessera_comes_back_normal`.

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

/// Minimize-hiding, Tessera shows the window: the window's requests run one at a time; it is
/// never maximized on its way back and ends in its normal state (P3v5-N1). The style worker has
/// changed the placement by then (it runs at once unless the application does not respond;
/// since the review of phase 3, attempt 7 the simulation runs it on its style worker).
#[test]
fn ok_minimize_hidden_maximized_window_shown_by_tessera_comes_back_normal() {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(HidingBehaviour::Minimize, &initial, &[]);
    let w = hidden_maximized_window_with_deferred_unmaximize(&mut world);
    steps(&mut world, &[Step::Styles]);
    // Tessera shows it; the window's queued requests run one at a time.
    steps(&mut world, &[Step::Command(command("focus-workspace 0")), Step::DeliverAll]);
    let mut seen = Vec::new();
    while !world.sim().windows[&w].queue.is_empty() {
        world.sim().run_next(w);
        let f = world.sim().windows[&w].info.flags;
        seen.push((f.minimized, f.maximized));
    }
    eprintln!("(minimized, maximized) after each request of the window: {seen:?}");
    assert!(!seen.contains(&(false, true)), "visibly maximized on its way back: {seen:?}");
    steps(&mut world, &[Step::Settle]);
    let f = world.sim().windows[&w].info.flags;
    assert!(f.visible && !f.minimized && !f.maximized, "{f:?}");
    world.finish();
}

/// The same while the style worker has not changed the placement yet (it runs later, or the
/// application does not respond): the restore that shows the window brings it back maximized for
/// a moment, and the request queued behind it ends the maximization (P3v7-N1: the show is posted
/// to the window, not queued on the style worker, so that a stop cannot drop it).
#[test]
fn minimize_hidden_maximized_window_shown_before_the_placement_change_ends_normal() {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(HidingBehaviour::Minimize, &initial, &[]);
    let w = hidden_maximized_window_with_deferred_unmaximize(&mut world);
    steps(&mut world, &[Step::Command(command("focus-workspace 0")), Step::Settle]);
    let f = world.sim().windows[&w].info.flags;
    assert!(f.visible && !f.minimized && !f.maximized, "{f:?}");
    world.finish();
}

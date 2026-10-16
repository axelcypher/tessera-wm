//! Tests of the phase 3 review, attempt 6 (`docs/reviews/phase-3-attempt-6.md`).
//!
//! A child module of the desktop simulation, like `crates/daemon/src/manager/tests_p3v5.rs`. To
//! run them, copy this file to `crates/daemon/src/manager/tests_review_p3v6.rs`, add
//!
//! ```text
//! #[path = "tests_review_p3v6.rs"]
//! mod tests_review_p3v6;
//! ```
//!
//! at the end of `crates/daemon/src/manager/sim.rs` and run
//! `cargo test -p tessera-daemon --release --lib tests_review_p3v6 -- --nocapture`.
//!
//! `bug_*` tests fail on `28e2418`: they document the open case (a) of `docs/reviews/README.md`
//! (P3v6-N2 of the report).

use super::*;

/// Index of an IPC command in the simulation's command list.
fn command(name: &str) -> u8 {
    u8::try_from(COMMANDS.iter().position(|c| *c == name).expect("command in the list")).expect("fits")
}

/// The minimal input of `review-tests/open-random-desktop-sessions-hide.txt` (found on
/// 2026-10-16), replayed with all oracles of the property test. Still red on `28e2418`.
#[test]
fn bug_open_case_of_the_hide_simulation() {
    let initial = [(0, Kind::App)];
    let steps = [
        Step::Command(242),
        Step::Deliver(1),
        Step::Command(54),
        Step::Run(0),
        Step::Run(0),
        Step::Deliver(3),
        Step::Hotkey(136),
        Step::Run(0),
        Step::Wait(0),
        Step::Spawn { slot: 0, kind: Kind::Helper, variant: 1, share: None },
        Step::Explode,
        Step::Command(243),
        Step::Run(0),
        Step::Run(0),
        Step::Run(0),
        Step::Settle,
        Step::AppShow(0),
        Step::Deliver(2),
        Step::Run(0),
    ];
    eprintln!("commands: 242 = {:?}, 54 = {:?}, 243 = {:?}", COMMANDS[242 % COMMANDS.len()], COMMANDS[54 % COMMANDS.len()], COMMANDS[243 % COMMANDS.len()]);
    eprintln!("hotkey 136 = {:?}", HOTKEYS[136 % HOTKEYS.len()]);
    run_session(HidingBehaviour::Hide, &initial, &steps);
}

/// Runs `steps` like the property test does (with all oracles after every step).
fn run(world: &mut World, steps: &[Step]) {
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

/// The mechanism without an internal error: a floating window that Tessera moves twice in a
/// row (`move-to-monitor 1`, then `send-to-monitor 0`). The `LocationChanged` of the first move
/// reaches the manager after the second request; `moved_elsewhere` takes it for a move of the
/// user's or the application's (Win+Arrow) and drops the new target, although the frame it
/// reports is one Tessera asked for itself a moment ago. What a lost target costs depends on
/// what follows: in the open case the window is minimized before the second move runs and comes
/// back at the old frame (`bug_open_case_of_the_hide_simulation`); here the user minimizes and
/// the application restores the window (printed, not asserted).
#[test]
fn bug_stale_location_change_drops_the_new_target_of_a_floating_window() {
    let initial = [(0, Kind::App)];
    let mut world = World::new(HidingBehaviour::Hide, &initial, &[]);
    let w = handle(0);
    run(&mut world, &[Step::Settle, Step::Click(0), Step::Settle]);
    run(&mut world, &[Step::Command(command("toggle-float")), Step::Settle]);
    eprintln!("floating at {:?}", world.sim().windows[&w].info.rect);
    // First move (to monitor 1): requested and carried out; its notifications are queued
    // behind the second command.
    run(&mut world, &[Step::Command(command("move-to-monitor 1")), Step::Deliver(1)]);
    let first = world.sim().exec.targets.get(&w).copied();
    run(&mut world, &[Step::Command(command("send-to-monitor 0")), Step::RunAll]);
    // The second command, then the stale notifications of the first move.
    run(&mut world, &[Step::Deliver(1)]);
    let target = world.sim().exec.targets.get(&w).copied();
    let frame = world.sim().windows[&w].info.rect;
    eprintln!("first target {first:?}; target after the second move: {target:?}, frame {frame:?}");
    run(&mut world, &[Step::DeliverAll]);
    let kept = world.sim().exec.targets.get(&w).copied();
    eprintln!("target after the stale LocationChanged: {kept:?}");
    run(&mut world, &[Step::Minimize(0), Step::RunAll, Step::DeliverAll, Step::Settle]);
    run(&mut world, &[Step::AppShow(0), Step::Settle]);
    eprintln!("frame after the application restored it: {:?}", world.sim().windows[&w].info.rect);
    assert_eq!(Some(frame), first, "the stale frame is one Tessera asked for");
    assert_eq!(kept, target, "a LocationChanged reporting Tessera's own earlier frame dropped the new target");
    world.finish();
}


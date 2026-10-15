//! Tests of the phase 3 review, attempt 3 (`docs/reviews/phase-3-attempt-3.md`), taken over
//! from `review-tests/phase-3-attempt-3.rs` into the crate's tests. They are a child module of
//! the desktop simulation (`manager/sim.rs`), whose `Executor` mirrors
//! `win::platform::WinPlatform` and which runs the daemon's own mover (`crate::motion`) and style
//! queue (`crate::style_queue`), so they run with all of the simulation's oracles. Run them with
//! `cargo test -p tessera-daemon review_p3v3 -- --nocapture`.
//!
//! Tests whose name ends in `_bug` failed on the reviewed commit (3df2b8b) and demonstrate a
//! finding; they pass since the fixes. The other tests document behaviour a finding relies on
//! (evidence).
//!
//! Change to the reviewer's version: the evidence test
//! `review_p3v3_cloaked_window_hidden_again_is_in_the_recovery_list` (formerly
//! `..._is_not_in_the_recovery_list`) asserts the corrected state. On the reviewed commit neither
//! the core nor the recovery file knew that Tessera hid the window; now both do, so the stop and
//! the next start show it. All other assertions are unchanged.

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

// ------------------------------------------------------------------------------------------------
// R3-1: the executor moves a window Tessera no longer manages back to its old tile when it is
// restored (`WinPlatform::window_restored` uses `targets`, which `unmanage` does not clear, and
// drags of unmanaged windows do not reach `moved_by_user`).
// ------------------------------------------------------------------------------------------------

fn unmanaged_and_dragged(hiding: HidingBehaviour) -> (World, WindowId, Rect) {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(hiding, &initial, &[]);
    let w = handle(1);
    steps(&mut world, &[Step::Settle, Step::Click(1), Step::Settle]);
    let tile = world.sim().windows[&w].info.rect;
    steps(&mut world, &[Step::Command(command("unmanage")), Step::Settle]);
    assert!(!world.m().wm().is_managed(w), "the user unmanaged the window");
    // The user drags the window (it is no longer managed) somewhere else.
    steps(&mut world, &[Step::Drag(1, 300, 120), Step::Settle]);
    let dropped = world.sim().windows[&w].info.rect;
    assert_ne!(dropped, tile, "the drag moved the window");
    eprintln!("tile {tile:?}, dropped at {dropped:?}");
    (world, w, dropped)
}

#[test]
fn review_p3v3_restored_unmanaged_window_jumps_back_to_its_old_tile_bug() {
    let (mut world, w, dropped) = unmanaged_and_dragged(HidingBehaviour::Hide);
    steps(&mut world, &[Step::Minimize(1), Step::Settle, Step::Restore(1), Step::Settle]);
    let now = world.sim().windows[&w].info.rect;
    eprintln!("after minimize and restore: {now:?}");
    assert!(!world.m().wm().is_managed(w), "still not managed");
    assert_eq!(now, dropped, "Tessera moved a window it does not manage back to its old tile");
    world.finish();
}

/// Evidence: without a minimize, the unmanaged window stays where the user put it (the move
/// comes from `window_restored`, not from the core).
#[test]
fn review_p3v3_unmanaged_window_stays_where_the_user_put_it() {
    let (mut world, w, dropped) = unmanaged_and_dragged(HidingBehaviour::Hide);
    steps(&mut world, &[Step::Click(0), Step::Settle, Step::Click(1), Step::Settle]);
    assert_eq!(world.sim().windows[&w].info.rect, dropped);
    world.finish();
}

// ------------------------------------------------------------------------------------------------
// R3-2: the property test is not green at 10 000 cases in the default hiding mode. Minimal
// sessions found on 3df2b8b (two runs of `PROPTEST_CASES=10000`, failures after 8 916 and
// 7 488 successful cases).
// ------------------------------------------------------------------------------------------------

/// A window in the scratchpad (hidden with `SW_HIDE`) is shown by its application, the user
/// minimizes it and the application hides it again (closed to the tray) before Tessera processed
/// the minimize. Tessera saw the window visible in between (the `Shown` notification, processed
/// while it was minimized), but still takes the minimize for one of a window it hid with
/// `SW_HIDE` and shows it: a window its application hid becomes a taskbar button.
#[test]
fn review_p3v3_window_hidden_by_its_application_after_a_user_minimize_is_shown_bug() {
    run_session(
        HidingBehaviour::Hide,
        &[],
        &[
            Step::Spawn { slot: 7, kind: Kind::Player, variant: 1, share: Some(1) },
            Step::Command(26),
            Step::Settle,
            Step::AppShow(7),
            Step::Minimize(7),
            Step::Deliver(1),
            Step::AppHide(7),
            Step::Run(0),
        ],
    );
}

/// A managed window on another virtual desktop (cloaked) is shown and hidden again by two quick
/// workspace switches. The `Shown` notification of the show is processed while the second hide is
/// still queued: the core parks the window (visible and cloaked) and forgets that Tessera hides
/// it, the manager drops it from the recovery list (it is still visible at that moment), and the
/// queued `SW_HIDE` runs. A clean stop leaves the window hidden, and the next start does not know
/// it either.
#[test]
fn review_p3v3_cloaked_window_hidden_again_stays_hidden_after_a_stop_bug() {
    run_session(HidingBehaviour::Hide, &[(3, Kind::Player)], CLOAKED_SESSION);
}

const CLOAKED_SESSION: &[Step] = &[
    Step::Spawn { slot: 4, kind: Kind::Follow, variant: 3, share: None },
    Step::Deliver(1),
    Step::Cloak(3),
    Step::Run(242),
    Step::Deliver(3),
    Step::Command(0),
    Step::Hotkey(61),
    Step::Deliver(1),
    Step::RunAll,
    Step::Run(0),
];

/// Evidence for the previous test: once everything has settled, Tessera's `SW_HIDE` is in effect.
/// The core and the recovery list know that Tessera hid the window, so the stop and the next start
/// show it. (On the reviewed commit neither did.)
#[test]
fn review_p3v3_cloaked_window_hidden_again_is_in_the_recovery_list() {
    let initial = [(3, Kind::Player)];
    let mut world = World::new(HidingBehaviour::Hide, &initial, CLOAKED_SESSION);
    steps(&mut world, CLOAKED_SESSION);
    world.settle();
    let w = handle(3);
    let o = &world.sim().windows[&w];
    eprintln!("{}", o.describe());
    assert!(!o.info.flags.visible && o.hidden_by == Some(Cause::Tessera), "hidden by Tessera");
    assert!(world.m().wm().is_managed(w), "still managed");
    assert!(world.m().wm().hidden_windows().any(|h| h == w), "the core counts it as hidden by Tessera");
    assert!(world.m().tracked.hidden.contains_key(&w), "in the recovery list");
    let m = world.m();
    m.save_recovery();
    assert!(m.writer.flush(Duration::from_secs(10)));
    let recovery = crate::store::load_json::<RecoveryState>(&world.dir.join("recovery.json")).ok().flatten();
    assert!(
        recovery.is_some_and(|r| r.hidden.iter().any(|i| i.id == w)),
        "the recovery file lists it: the next start shows it"
    );
}

// ------------------------------------------------------------------------------------------------
// R3-1, case 5: a managed floating window that is moved without a move of the user's
// (`Win+Arrow`, the application itself) must not jump back to the frame Tessera last asked for
// when it is restored.
// ------------------------------------------------------------------------------------------------

#[test]
fn floating_window_moved_without_a_drag_stays_where_it_is_after_a_restore() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let initial = [(0, Kind::App), (1, Kind::App)];
        let mut world = World::new(hiding, &initial, &[]);
        let w = handle(1);
        steps(&mut world, &[Step::Settle, Step::Click(1), Step::Command(command("toggle-float")), Step::Settle]);
        assert!(
            matches!(world.m().wm().locate(w), Some(tessera_core::wm::Location::Floating { .. })),
            "{hiding:?}: the window floats"
        );
        // The application (or Win+Arrow) moves it: no MoveSizeStart/End, only a location change.
        let moved = {
            let sim = world.sim();
            let o = sim.windows.get_mut(&w).expect("exists");
            let r = o.info.rect;
            let moved = Rect::new(r.x + 150, r.y + 60, r.width, r.height);
            o.info.rect = moved;
            o.normal = moved;
            o.user_moved = true;
            sim.emit(RawKind::LocationChanged, w);
            moved
        };
        steps(&mut world, &[Step::Settle, Step::Minimize(1), Step::Settle, Step::Restore(1), Step::Settle]);
        assert!(world.m().wm().is_managed(w), "{hiding:?}: still managed");
        assert_eq!(world.sim().windows[&w].info.rect, moved, "{hiding:?}: the window jumped back");
        world.finish();
    }
}

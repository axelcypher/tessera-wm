//! Tests of the phase 3 review, attempt 4 (`docs/reviews/phase-3-attempt-4.md`), adopted from
//! `review-tests/phase-3-attempt-4.rs`. Like `tests_rv3_3` they are a child module of the desktop
//! simulation (`manager/sim.rs`): its `Executor` mirrors `win::platform::WinPlatform`, the mover
//! and the style queue are the daemon's own, and every step runs all of the simulation's
//! oracles. Run them with `cargo test -p tessera-daemon review_p3v4 -- --nocapture`.
//!
//! The reviewer's `_bug` tests failed on the reviewed commit (`ee82d69`, P3v4-N1: a window of a
//! workspace without tiling is `Location::Tiled`, so it got no `moved_elsewhere`); they are
//! renamed after the behaviour they check since the fix (`Manager::kept_at_a_frame`). The
//! assertions are unchanged.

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

/// The application moves its window (or the user with `Win+Arrow`): no MoveSizeStart/End, only a
/// location change. Returns the new frame.
fn moved_by_its_application(world: &mut World, w: WindowId) -> Rect {
    let sim = world.sim();
    let o = sim.windows.get_mut(&w).expect("exists");
    let r = o.info.rect;
    let moved = Rect::new(r.x + 150, r.y + 60, r.width, r.height);
    o.info.rect = moved;
    o.normal = moved;
    o.user_moved = true;
    sim.emit(RawKind::LocationChanged, w);
    moved
}

// ------------------------------------------------------------------------------------------------
// R3-1 case 5 as fixed: `moved_elsewhere` is called for every managed window that is not
// `Location::Tiled`. A window of a workspace without tiling is `Tiled` (it lives in a container),
// but Tessera does not keep it at a frame either: it centres it once on the monitor of its
// workspace (`desired_layout`, "Windows of a workspace without tiling keep their place").
// ------------------------------------------------------------------------------------------------

/// Evidence: the fixed case (a floating window) holds in both hiding modes after a monitor move
/// of its workspace as well.
#[test]
fn review_p3v4_floating_window_moved_by_its_application_stays_after_a_restore() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let initial = [(0, Kind::App), (1, Kind::App)];
        let mut world = World::new(hiding, &initial, &[]);
        let w = handle(1);
        steps(
            &mut world,
            &[
                Step::Settle,
                Step::Click(1),
                Step::Command(command("toggle-float")),
                Step::Settle,
                Step::Command(command("move-workspace-to-monitor 1")),
                Step::Settle,
            ],
        );
        let moved = moved_by_its_application(&mut world, w);
        steps(&mut world, &[Step::Settle, Step::Minimize(1), Step::Settle, Step::Restore(1), Step::Settle]);
        assert_eq!(world.sim().windows[&w].info.rect, moved, "{hiding:?}: the window jumped back");
        world.finish();
    }
}

/// A window of a workspace without tiling that Tessera centred on another monitor (the
/// workspace moved there) and that its application then moved stays where it was moved when it
/// is restored. (P3v4-N1: it jumped back to the centred frame: `targets` still held the frame,
/// because `moved_elsewhere` was only called for windows that are not `Location::Tiled`.)
#[test]
fn review_p3v4_window_of_a_workspace_without_tiling_stays_where_it_was_moved_after_a_restore() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let initial = [(0, Kind::App), (1, Kind::App)];
        let mut world = World::new(hiding, &initial, &[]);
        let w = handle(1);
        steps(
            &mut world,
            &[
                Step::Settle,
                Step::Click(1),
                Step::Command(command("toggle-tiling")),
                Step::Settle,
                Step::Command(command("move-workspace-to-monitor 1")),
                Step::Settle,
            ],
        );
        let tiling = {
            let m = world.m();
            match m.wm().locate(w) {
                Some(tessera_core::wm::Location::Tiled { monitor, workspace, .. }) => {
                    Some((monitor, m.wm().monitors()[monitor].workspaces[workspace].tiling))
                }
                _ => None,
            }
        };
        assert_eq!(tiling, Some((1, false)), "{hiding:?}: on monitor 1, on a workspace without tiling");
        let centred = world.sim().exec.targets.get(&w).copied();
        eprintln!("{hiding:?}: Tessera's frame {centred:?}, now at {:?}", world.sim().windows[&w].info.rect);
        assert!(centred.is_some(), "{hiding:?}: Tessera positioned the window (centred on monitor 1)");
        let moved = moved_by_its_application(&mut world, w);
        steps(&mut world, &[Step::Settle, Step::Minimize(1), Step::Settle, Step::Restore(1), Step::Settle]);
        assert!(world.m().wm().is_managed(w), "{hiding:?}: still managed");
        assert_eq!(
            world.sim().windows[&w].info.rect,
            moved,
            "{hiding:?}: the window jumped back to the frame Tessera centred it at"
        );
        world.finish();
    }
}

/// The more common way: a workspace whose tiling is switched off keeps its windows where their
/// tiles were. One of them, moved by its application (or `Win+Arrow`), stays where it was moved
/// when it is restored. (P3v4-N1: it jumped back to its old tile, which `targets` still held.)
#[test]
fn review_p3v4_window_of_a_workspace_whose_tiling_was_switched_off_stays_where_it_was_moved() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let initial = [(0, Kind::App), (1, Kind::App)];
        let mut world = World::new(hiding, &initial, &[]);
        let w = handle(1);
        steps(&mut world, &[Step::Settle, Step::Click(1), Step::Command(command("toggle-tiling")), Step::Settle]);
        let tile = world.sim().exec.targets.get(&w).copied();
        eprintln!("{hiding:?}: Tessera's frame {tile:?}, now at {:?}", world.sim().windows[&w].info.rect);
        let moved = moved_by_its_application(&mut world, w);
        steps(&mut world, &[Step::Settle, Step::Minimize(1), Step::Settle, Step::Restore(1), Step::Settle]);
        assert!(world.m().wm().is_managed(w), "{hiding:?}: still managed");
        assert_eq!(world.sim().windows[&w].info.rect, moved, "{hiding:?}: the window jumped back to its old tile");
        world.finish();
    }
}

// ------------------------------------------------------------------------------------------------
// Added with the fixes of RV6-1 (phase 1, attempt 6) and of the suspicion of this review about
// `unmaximize_now` for windows that minimize-hiding keeps minimized: the core asks a hidden,
// natively maximized window to leave the maximized state (it lost its marker while hidden); the
// executor defers that until the window becomes visible. The request is injected here, as the
// core makes it after a monitor change, a restart or a stack drag.
// ------------------------------------------------------------------------------------------------

/// A window maximized natively on workspace 0, hidden by minimize-hiding (workspace 1 shown),
/// with an unmaximize deferred by the executor. Returns the window.
fn minimized_maximized_window_with_deferred_unmaximize(world: &mut World) -> WindowId {
    let w = handle(1);
    steps(world, &[Step::Settle, Step::Click(1), Step::Maximize(1), Step::Settle]);
    assert!(world.sim().windows[&w].info.flags.maximized, "maximized by the user");
    steps(world, &[Step::Command(command("focus-workspace 1")), Step::Settle]);
    assert!(world.sim().windows[&w].info.flags.minimized, "minimized by Tessera");
    world.m().platform.apply(&Effect::Unmaximize(w));
    assert!(world.sim().exec.deferred_unmaximize.contains(&w), "deferred while hidden");
    w
}

/// Tessera shows the window: the restore that undoes the minimize brings it back maximized (its
/// placement says so), and the unmaximize, queued behind that restore, ends the maximization.
/// Before, the executor decided while the restore was still queued that the window was
/// minimized and changed its placement on the style worker instead, which did nothing once the
/// restore had run first (the window stayed maximized).
#[test]
fn review_p3v4_minimize_hidden_maximized_window_leaves_the_maximization_when_tessera_shows_it() {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(HidingBehaviour::Minimize, &initial, &[]);
    let w = minimized_maximized_window_with_deferred_unmaximize(&mut world);
    steps(&mut world, &[Step::Command(command("focus-workspace 0")), Step::Settle]);
    let f = world.sim().windows[&w].info.flags;
    assert!(!f.minimized && f.visible, "shown: {f:?}");
    assert!(!f.maximized, "the window is still maximized after Tessera showed it");
    world.finish();
}

/// RV6-1 on the daemon side: the user restores the window from the taskbar instead (no show of
/// Tessera's). The core no longer keeps it hidden, and the executor carries out the deferred
/// unmaximize (`release_hidden`); before, it waited for a show of Tessera's that did not come,
/// and the window stayed maximized.
#[test]
fn review_p3v4_minimize_hidden_maximized_window_leaves_the_maximization_when_the_user_restores_it() {
    let initial = [(0, Kind::App), (1, Kind::App)];
    let mut world = World::new(HidingBehaviour::Minimize, &initial, &[]);
    let w = minimized_maximized_window_with_deferred_unmaximize(&mut world);
    steps(&mut world, &[Step::Restore(1), Step::Settle]);
    let f = world.sim().windows[&w].info.flags;
    assert!(!f.minimized && f.visible, "restored by the user: {f:?}");
    assert!(!f.maximized, "the window is still maximized after the user restored it");
    assert!(!world.sim().exec.deferred_unmaximize.contains(&w), "nothing deferred any more");
    world.finish();
}

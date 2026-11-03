//! Review of phase 3 (daemon), attempt 4: tests of the reviewer (`docs/reviews/phase-3-attempt-4.md`)
//! for the fixes of `c8e6f7d` (R3-1 case 5, R3-3, R3-5).
//!
//! For the run this file was copied to `crates/daemon/src/manager/review_p3v4.rs` and included as
//! a child module of the desktop simulation (`manager/sim.rs`), next to `tests_rv3_3`:
//!
//! ```text
//! #[path = "review_p3v4.rs"]
//! mod review_p3v4;
//! cargo test -p tessera-daemon review_p3v4 -- --nocapture
//! ```
//!
//! It uses the simulation's executor mirror (`Executor`, which mirrors `WinPlatform`), the real
//! mover and style queue and all oracles of the simulation. Both were removed after the run.
//!
//! Tests whose name ends in `_bug` fail on the reviewed commit (`ee82d69`, `dev`); the others
//! document behaviour the review relies on.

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
/// workspace moved there) and that its application then moved jumps back to the centred frame
/// when it is restored: `targets` still holds the frame, because `moved_elsewhere` is only
/// called for windows that are not `Location::Tiled` (`manager.rs`, `LocationChanged`).
#[test]
fn review_p3v4_window_of_a_workspace_without_tiling_jumps_back_after_a_restore_bug() {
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
/// tiles were. One of them, moved by its application (or `Win+Arrow`), jumps back to its old
/// tile when it is restored: `targets` still holds the tile.
#[test]
fn review_p3v4_window_of_a_workspace_whose_tiling_was_switched_off_jumps_back_to_its_tile_bug() {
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

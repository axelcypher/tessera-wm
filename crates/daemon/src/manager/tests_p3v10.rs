//! Tests of the phase 3 review, attempt 10 (`docs/reviews/phase-3-attempt-10.md`), adopted from
//! `review-tests/phase-3-attempt-10-sim.rs`. A child module of the desktop simulation.
//!
//! `p3v10_bug_seed_8a206090_believed_hidden_but_visible` failed on `c863fe7` (P3v10-N3: the
//! executor sent nothing for a show of a window its application had hidden, and the core took a
//! later restore of the application for the echo of that show); it is now
//! `p3v10_seed_8a206090_a_show_without_a_request_expects_no_echo`.

use super::*;

/// Runs `steps` and returns the window flags of `slot` and whether the core manages it and
/// keeps it in a tile.
fn p3v10_run(hiding: HidingBehaviour, initial: &[(u8, Kind)], steps: &[Step], slot: u8) -> (WindowFlags, bool, String) {
    let mut world = World::new(hiding, initial, steps);
    for (i, step) in steps.iter().enumerate() {
        world.step = i + 1;
        world.sim().step = i + 1;
        world.snapshot_files();
        world.sim().now += 7;
        world.sim().poll_mover();
        world.sim().log(format!("step {}: {step:?}", i + 1));
        world.apply(step);
        world.check_step();
    }
    let w = handle(slot);
    let flags = world.sim().windows[&w].info.flags;
    let location = format!("{:?}", world.m().wm().locate(w));
    let tiled = location.starts_with("Some(Tiled");
    world.finish();
    (flags, tiled, location)
}

/// Check of P3v10-N2 (suspected): `minimizing` outlives a window that the core lets go of while
/// it is minimized (`release_window` keeps it, `window_restored` is only called for managed
/// windows). Tried here: the application closes the window minimized with the `minimize`
/// command to the tray and shows it again, restored to the maximized state. Green: the core
/// keeps the minimized window managed, `window_restored` clears the entry, and the session ends
/// like the same session with a minimize through the title bar (tiled, not maximized).
#[test]
fn p3v10_ok_a_window_closed_to_the_tray_after_the_minimize_command_ends_like_after_a_title_bar_minimize() {
    use Step::*;
    let mut report = Vec::new();
    let mut failed = false;
    let mut outcomes = Vec::new();
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        for via_command in [false, true] {
            let minimize = if via_command { Command(29) } else { Minimize(3) };
            assert_eq!(COMMANDS[29], "minimize");
            let steps = [
                Settle,
                Click(3),
                Settle,
                Maximize(3),
                Settle,
                minimize,
                Settle,
                AppHide(3),
                Settle,
                AppShow(3),
                Settle,
                Wait(1_000),
                Settle,
            ];
            let (f, tiled, location) = p3v10_run(hiding, &[(3, Kind::Tray)], &steps, 3);
            let line = format!(
                "{hiding:?}, minimize via {}: maximized {}, minimized {}, visible {}, core: {location}",
                if via_command { "command" } else { "title bar" },
                f.maximized,
                f.minimized,
                f.visible
            );
            report.push(line);
            outcomes.push((tiled, f.maximized));
        }
        // The same session, minimized through the title bar or with the command, ends alike.
        if outcomes[0] != outcomes[1] {
            failed = true;
        }
        outcomes.clear();
    }
    let text = report.join("\n");
    println!("{text}");
    assert!(!failed, "the minimize command leaves a different end state:\n{text}");
}

/// The minimal session `random_desktop_sessions_minimize` found in this review (seed
/// `cc 8a206090…` in `proptest-regressions/manager/sim.txt`): "0x118 is believed hidden but
/// visible" after the application showed its window again.
#[test]
fn p3v10_seed_8a206090_a_show_without_a_request_expects_no_echo() {
    use Kind::*;
    use Step::*;
    run_session(
        HidingBehaviour::Minimize,
        &[(6, App)],
        &[
            Hotkey(1),
            Deliver(1),
            Command(169),
            Command(76),
            AppHide(6),
            Spawn { slot: 0, kind: App, variant: 0, share: None },
            Deliver(1),
            Settle,
            AppShow(6),
            Run(0),
        ],
    );
}

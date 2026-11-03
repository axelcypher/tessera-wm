// Tests of the review of phase 1, attempt 8 (`docs/reviews/phase-1-attempt-8.md`), adopted from
// `review-tests/phase-1-attempt-8.rs` (included at the end of `tests.rs`, after `tests_stack.rs`,
// whose helpers they use).
//
// The reviewer's `p1v8_bug_*` tests failed on `28e2418`; they are renamed after the behaviour they
// check since the fixes (P1v8-N1: `app_hidden` is part of the session; P1v8-N2: the core keeps
// the information of an unmanaged foreground window up to date; P1v8-N3: a parked window keeps
// its maximization marker; P1v8-N4: a reload takes the time). `p1v8_t5_*` failed because of the
// test harness, which now leaves an invisible window alone on `Effect::Maximize` like the daemon
// (T-5). The assertions are unchanged.

/// Found with `RV4_DELAYS`: Tessera maximizes a window (`toggle-maximize`, command 21) and moves
/// its workspace to the other monitor (command 61) before the report of the maximization
/// arrived. The window lost its marker (another monitor) but was still known as not maximized,
/// so it was tiled while it stayed maximized; a marker holder that is not fullscreen is now
/// asked to leave the maximized state.
#[test]
fn p1v8_rv4_delays_workspace_moved_right_after_toggle_maximize() {
    assert_eq!([COMMANDS[21], COMMANDS[61]], ["toggle-maximize", "cycle-move-workspace-to-monitor next"]);
    run_ops4_delays(
        HidingBehaviour::Hide,
        &[
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::Spawn(0))),
            Op4::Ext(Op3::Base(Op::Cmd(21))),
            Op4::Ext(Op3::Base(Op::Cmd(61))),
            Op4::Ext(Op3::Base(Op::Spawn(1))),
            Op4::Ext(Op3::Base(Op::Delay(true))),
        ],
    );
}

/// The minimal case that the stack property test finds when restarts after delayed echoes are
/// allowed (no stack group involved): with minimize-hiding and delayed echoes, Tessera hides a
/// window (`send-to-scratchpad`: it minimizes it), the user restores it from the taskbar before
/// the echo arrived, and its application hides it (closes it to the tray). The old instance
/// keeps the window as one "minimize-hiding keeps minimized and its application hid"
/// (`app_hidden`) and still lists it in `hidden_windows()` (the daemon's recovery list) and the
/// session. The new instance adopts it as a window Tessera hid; `toggle-scratchpad` then wants
/// it visible, but it is invisible (the executor does not show an invisible window it hid by
/// minimizing) and Tessera waits for a window that never comes.
#[test]
fn p1v8_restart_keeps_a_window_its_application_hid_out_of_view() {
    let s = stack_property_settings(HidingBehaviour::Minimize, &[None; 12], false);
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let a = w(1);
    h.immediate = false;
    run_one(&mut h, &Op::Spawn(0));
    run_one(&mut h, &Op::Cmd(COMMANDS.iter().position(|c| *c == "send-to-scratchpad").unwrap()));
    eprintln!("after send-to-scratchpad: os minimized {}, visible {}", h.os[&a].minimized, h.os[&a].visible);
    run_one(&mut h, &Op::Restore(0));
    run_one(&mut h, &Op::AppHide(0));
    h.flush();
    let listed = h.wm.hidden_windows().any(|x| x == a);
    let in_session = h.wm.session().window_ids().contains(&a);
    eprintln!(
        "old instance: managed {}, app_hidden {}, listed as hidden {listed}, in the session {in_session}; os visible {}, minimized {}",
        h.wm.is_managed(a),
        h.wm.app_hidden.contains(&a),
        h.os[&a].visible,
        h.os[&a].minimized
    );
    stack_restart(&mut h, &s);
    eprintln!(
        "new instance: managed {}, app_hidden {}, listed as hidden {}",
        h.wm.is_managed(a),
        h.wm.app_hidden.contains(&a),
        h.wm.hidden_windows().any(|x| x == a)
    );
    run_one(&mut h, &Op::AppHide(0));
    run_one(&mut h, &Op::Cmd(COMMANDS.iter().position(|c| *c == "toggle-scratchpad").unwrap()));
    h.flush();
    eprintln!("after toggle-scratchpad: os visible {}, minimized {}", h.os[&a].visible, h.os[&a].minimized);
    h.assert_consistent();
}

/// The same without the restart: the old instance releases the window when it would come into
/// view (`release_app_hidden`) and nothing is inconsistent.
#[test]
fn p1v8_ok_without_restart_the_window_is_released() {
    let s = stack_property_settings(HidingBehaviour::Minimize, &[None; 12], false);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let a = w(1);
    h.immediate = false;
    run_one(&mut h, &Op::Spawn(0));
    run_one(&mut h, &Op::Cmd(COMMANDS.iter().position(|c| *c == "send-to-scratchpad").unwrap()));
    run_one(&mut h, &Op::Restore(0));
    run_one(&mut h, &Op::AppHide(0));
    h.flush();
    run_one(&mut h, &Op::Cmd(COMMANDS.iter().position(|c| *c == "toggle-scratchpad").unwrap()));
    h.flush();
    eprintln!("without restart: managed {}", h.wm.is_managed(a));
    h.assert_consistent();
    h.assert_no_lost_windows();
}

/// Open case (b) of `docs/reviews/README.md`: the one-off failure of `rv4_random_sessions_ext_hide`
/// ("maximized window ... was moved into a tile"), found again on 2026-10-16 after 493 502
/// successful cases (8 parallel runs of 600 000, no `RV4_DELAYS`). Minimal input as proptest
/// shrank it. Commands: 61 `cycle-move-workspace-to-monitor next`, 44 `toggle-pause`, 21
/// `toggle-maximize`, 23 `toggle-sticky`; `Monitors(1)`: only monitor B is left.
///
/// T-5: while paused, `toggle-maximize` asks to maximize app7's window, which the core holds on
/// the focused workspace but which is still hidden (`SW_HIDE`). The harness maximizes it anyway
/// (`tests.rs:346-366`); `WinPlatform::apply` ignores `Effect::Maximize` for an invisible window
/// (`win/platform.rs:681-682`). `toggle-sticky` then defers an unmaximize, the restart forgets
/// it, and the window comes back maximized at its sticky frame. With the daemon's rule in the
/// harness the case is green.
#[test]
fn p1v8_t5_open_case_b_a_hidden_window_is_not_maximized() {
    let name = |i: usize| COMMANDS[i];
    assert_eq!(
        [name(61), name(44), name(21), name(23)],
        ["cycle-move-workspace-to-monitor next", "toggle-pause", "toggle-maximize", "toggle-sticky"]
    );
    let ops = [
        Op4::Ext(Op3::Base(Op::Spawn(10))),
        Op4::Ext(Op3::Base(Op::Spawn(0))),
        Op4::Ext(Op3::Base(Op::Spawn(7))),
        Op4::Ext(Op3::Base(Op::Cmd(61))),
        Op4::Ext(Op3::Restart),
        Op4::Ext(Op3::Base(Op::Cmd(44))),
        Op4::Ext(Op3::Base(Op::Monitors(1))),
        Op4::Ext(Op3::Base(Op::Cmd(21))),
        Op4::Ext(Op3::Base(Op::Cmd(23))),
        Op4::Ext(Op3::Restart),
    ];
    run_ops4(HidingBehaviour::Hide, &ops);
}

/// P1v8-N2, found three times while hunting case (b): an unmanaged window that the user
/// maximizes and then has managed (`manage`). Commands: 47 `unmanage`, 48 `manage`. `cmd_manage`
/// uses the foreground info of the last `WindowFocused` (not maximized); the daemon reports
/// state changes only for managed windows. Tessera positions the window into a tile while it is
/// maximized: it stays maximized at the size of the tile.
#[test]
fn p1v8_managed_again_while_maximized_keeps_its_place() {
    assert_eq!([COMMANDS[47], COMMANDS[48]], ["unmanage", "manage"]);
    let ops = [
        Op4::Ext(Op3::Base(Op::Spawn(1))),
        Op4::Ext(Op3::Base(Op::Cmd(47))),
        Op4::Ext(Op3::Base(Op::Spawn(2))),
        Op4::Ext(Op3::Base(Op::Click(1))),
        Op4::Ext(Op3::NativeMaximize(1)),
        Op4::Ext(Op3::Base(Op::Cmd(48))),
    ];
    run_ops4(HidingBehaviour::Hide, &ops);
}

/// P1v8-N3, found while hunting case (b), minimize-hiding: `new_window = append` (command 60
/// `toggle-window-container-behaviour`), a maximized window goes behind a new one in its stack
/// (minimized by Tessera, still maximized), is moved to another virtual desktop and back
/// (parking drops the native maximization marker, `detach`), and `unstack` (command 10) shows it
/// in a tile of its own: restored to the maximized state, it stays maximized at the size of the
/// tile. Without the trip the marker survives (`p1v8_ok_unstack_while_maximized_without_round_trip`).
#[test]
fn p1v8_unstack_after_a_desktop_trip_while_maximized() {
    assert_eq!([COMMANDS[60], COMMANDS[10]], ["toggle-window-container-behaviour", "unstack"]);
    let ops = [
        Op4::Ext(Op3::Base(Op::Cmd(60))),
        Op4::Ext(Op3::Base(Op::Spawn(5))),
        Op4::Ext(Op3::NativeMaximize(5)),
        Op4::Ext(Op3::Base(Op::Spawn(1))),
        Op4::Cloak(5),
        Op4::Ext(Op3::DesktopRoundTrip),
        Op4::Ext(Op3::Base(Op::Spawn(2))),
        Op4::Ext(Op3::Base(Op::AppHide(1))),
        Op4::Ext(Op3::Base(Op::Cmd(10))),
    ];
    run_ops4(HidingBehaviour::Minimize, &ops);
}

/// The same without the trip to another desktop: the marker survives and nothing fails.
#[test]
fn p1v8_ok_unstack_while_maximized_without_round_trip() {
    let ops = [
        Op4::Ext(Op3::Base(Op::Cmd(60))),
        Op4::Ext(Op3::Base(Op::Spawn(5))),
        Op4::Ext(Op3::NativeMaximize(5)),
        Op4::Ext(Op3::Base(Op::Spawn(1))),
        Op4::Ext(Op3::Base(Op::Spawn(2))),
        Op4::Ext(Op3::Base(Op::AppHide(1))),
        Op4::Ext(Op3::Base(Op::Cmd(10))),
    ];
    run_ops4(HidingBehaviour::Minimize, &ops);
}

/// P1v8-N4: `update_settings` (configuration reload) took no time stamp, so the expectations of
/// the effects it causes expire relative to the last event. After more than `PENDING_TTL_MS`
/// (2.5 s) without an event (`TimeJump`), the echo of Tessera's own `Show` counts as the window
/// showing itself, and `enforce_rules` moves app11 (`enforce = "always"`) to its workspace: a
/// reload restacks. Found by the stack property test (`p13v2_bug_reload_restacks_after_a_restart`
/// in `phase-13-attempt-2.rs`); here once without the idle time (green) and once with it (red).
/// (The restart only brings app11 into the stack of app0; without it the reload shows nothing.)
/// Commands: 36 `move-workspace-to-monitor 1`, 55 `new-workspace`.
#[test]
fn p1v8_reload_after_idle_does_not_take_its_own_show_for_the_window() {
    for idle in [false, true] {
        let mut ops = vec![
            StackOp::Base(Op::SpawnBatched(0)),
            StackOp::Base(Op::Cmd(36)),
            StackOp::Base(Op::Monitors(0)),
            StackOp::Base(Op::SpawnBatched(11)),
            StackOp::Restart,
            StackOp::Base(Op::Cmd(55)),
        ];
        if idle {
            ops.push(StackOp::Base(Op::TimeJump));
        }
        ops.push(StackOp::Reload);
        eprintln!("idle={idle}");
        run_stack_ops(HidingBehaviour::Hide, &[None; 12], true, &ops);
    }
}

/// Case (b) step by step (prints the state of app7's window after every step).
#[test]
fn p1v8_obs_open_case_b_step_by_step() {
    let s = property_settings(HidingBehaviour::Hide);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let x = w(8);
    let show = |h: &Harness, label: &str| {
        let o = &h.os[&x];
        eprintln!(
            "{label}: visible {} maximized {} rect {:?}; exec_hidden {} deferred_unmaximize {}; core: hidden {} located {:?} paused {} sticky {:?}",
            o.visible,
            o.info.flags.maximized,
            o.info.rect,
            h.exec_hidden.contains(&x),
            h.deferred_unmaximize.contains(&x),
            h.wm.hidden_windows().any(|y| y == x),
            h.wm.locate(x),
            h.wm.is_paused(),
            h.wm.sticky
        );
    };
    run_one(&mut h, &Op::Spawn(10));
    run_one(&mut h, &Op::Spawn(0));
    run_one(&mut h, &Op::Spawn(7));
    show(&h, "spawned");
    eprintln!("focused {:?}", h.wm.focused_window());
    run_one(&mut h, &Op::Cmd(61));
    show(&h, "cycle-move-workspace-to-monitor next");
    let hidden: BTreeSet<WindowId> = h.wm.hidden_windows().collect();
    rv3_restart(&mut h, HidingBehaviour::Hide, &hidden);
    show(&h, "restart");
    eprintln!("focused {:?}", h.wm.focused_window());
    run_one(&mut h, &Op::Cmd(44));
    show(&h, "toggle-pause");
    run_one(&mut h, &Op::Monitors(1));
    show(&h, "monitors B");
    run_one(&mut h, &Op::Cmd(21));
    show(&h, "toggle-maximize");
    run_one(&mut h, &Op::Cmd(23));
    show(&h, "toggle-sticky");
    rv4_report_state_changes(&mut h);
    show(&h, "reported");
}

/// Found by `rv4_random_sessions_ext_minimize` while checking the fixes (no delays): a natively
/// maximized window lies behind two others in its stack (`append`) and is minimized by
/// Tessera; after a restart it has no marker (minimized windows report no maximization). The
/// application hides the front window, and parking the other one (virtual desktop round trip)
/// brings the maximized window to the front: `release_app_hidden` ran after `sync_maximized`,
/// so the window was positioned into its tile before it got the marker. Commands: 60
/// `toggle-window-container-behaviour`, 9 `stack right`.
#[test]
fn p1v8_maximized_window_brought_to_the_front_by_a_release_keeps_its_maximization() {
    assert_eq!([COMMANDS[9], COMMANDS[60]], ["stack right", "toggle-window-container-behaviour"]);
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            Op4::Ext(Op3::Base(Op::Spawn(2))),
            Op4::Ext(Op3::NativeMaximize(2)),
            Op4::Ext(Op3::Base(Op::Cmd(60))),
            Op4::Ext(Op3::Base(Op::Spawn(0))),
            Op4::Ext(Op3::Base(Op::Spawn(1))),
            Op4::Ext(Op3::Restart),
            Op4::Ext(Op3::Base(Op::Spawn(3))),
            Op4::Ext(Op3::Base(Op::AppHide(0))),
            Op4::Ext(Op3::DesktopRoundTrip),
            Op4::Ext(Op3::Base(Op::Cmd(9))),
        ],
    );
}

/// Found by `rv4_random_sessions_ext_hide` with `RV4_DELAYS`: Tessera shows a window it hid
/// (`focus-workspace 0`, command 24) and its application hides it while the echoes are still
/// pending; then Tessera restarts. The harness took the window for one on the daemon's recovery
/// list (the old instance had hidden it) and showed it; the daemon's list no longer holds a
/// window Tessera showed again (the list of the harness is `exec_hidden` now). The test switches
/// the delays on itself.
#[test]
fn p1v8_rv4_delays_window_hidden_by_its_application_after_tesseras_show_stays_hidden() {
    run_ops4_delays(
        HidingBehaviour::Hide,
        &[
            Op4::Ext(Op3::Base(Op::Monitors(0))),
            Op4::Ext(Op3::Base(Op::Spawn(9))),
            Op4::Ext(Op3::Base(Op::Spawn(10))),
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::Cmd(24))),
            Op4::Ext(Op3::Base(Op::AppHide(9))),
            Op4::Ext(Op3::Restart),
        ],
    );
}

/// Found by `rv4_random_sessions_ext_minimize` with `RV4_DELAYS`: Tessera minimizes a window
/// (`focus-workspace 1`, command 25), the shell moves it to another virtual desktop before the
/// echo arrives, and the echo comes after its expectation expired (`TimeJump`). It was taken for
/// a minimize of the user's (`on_minimized` of a parked window), and after a restart the window,
/// minimized and cloaked, was not adopted (`adopt_minimized` judged it as cloaked). The test
/// switches the delays on itself.
#[test]
fn p1v8_rv4_delays_parked_window_minimized_by_tessera_stays_managed_after_a_restart() {
    run_ops4_delays(
        HidingBehaviour::Minimize,
        &[
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::Spawn(1))),
            Op4::Ext(Op3::Base(Op::Cmd(25))),
            Op4::Cloak(1),
            Op4::Ext(Op3::Base(Op::TimeJump)),
            Op4::Ext(Op3::Base(Op::Delay(true))),
            Op4::Ext(Op3::Restart),
        ],
    );
}

/// Found while checking the fixes: with minimize-hiding a window that Tessera keeps minimized
/// (monocle, command 20 `toggle-monocle`) is hidden by its application and released on the
/// way back from another virtual desktop; then Tessera restarts. The daemon keeps such a window
/// on its recovery list and the new instance restores it when its application shows it again
/// (`adopt_released_minimized`); the harness now models that start.
#[test]
fn p1v8_released_window_is_restored_by_the_next_instance_when_its_application_shows_it() {
    run_ops3(
        HidingBehaviour::Minimize,
        &[
            Op3::Base(Op::Spawn(3)),
            Op3::Base(Op::Cmd(20)),
            Op3::Base(Op::Spawn(0)),
            Op3::Base(Op::AppHide(3)),
            Op3::DesktopRoundTrip,
            Op3::Restart,
            Op3::Base(Op::AppShow(3)),
        ],
    );
}

/// The same with `rv4`'s harness: the window is released when its monitor goes away.
#[test]
fn p1v8_released_window_is_restored_after_a_monitor_change_and_a_restart() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            Op4::Ext(Op3::Base(Op::Spawn(6))),
            Op4::Ext(Op3::Base(Op::Cmd(25))),
            Op4::Ext(Op3::Base(Op::AppHide(6))),
            Op4::Ext(Op3::Base(Op::Monitors(1))),
            Op4::Ext(Op3::Restart),
            Op4::Ext(Op3::Base(Op::AppShow(6))),
        ],
    );
}

/// Found with `RV4_DELAYS`: a minimize of the user while Tessera's echoes are pending is, with
/// minimize-hiding, indistinguishable from Tessera's own (documented limitation). The window was
/// minimized by the user; the harness no longer expects it to stay managed as one Tessera
/// minimized (`unmanage` released it). Commands: 56 `close-workspace`, 47 `unmanage`.
#[test]
fn p1v8_rv4_delays_ambiguous_minimize_of_the_user_then_unmanage() {
    assert_eq!([COMMANDS[56], COMMANDS[47]], ["close-workspace", "unmanage"]);
    run_ops4_delays(
        HidingBehaviour::Minimize,
        &[
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::Spawn(2))),
            Op4::Ext(Op3::Restart),
            Op4::Ext(Op3::Base(Op::Cmd(56))),
            Op4::Ext(Op3::Base(Op::Minimize(2))),
            Op4::Ext(Op3::Base(Op::Cmd(47))),
            Op4::Ext(Op3::Base(Op::Delay(true))),
        ],
    );
}

/// Found with `RV4_DELAYS`: Tessera ends the maximization of a window whose monitor went away,
/// and the user maximizes it again right away. The daemon reports the end of the maximization
/// (`LocationChanged`) before the user's maximization; the harness did not with delayed echoes,
/// and the core took the user's maximization for a stale report. Command 19 `toggle-float`.
#[test]
fn p1v8_rv4_delays_maximized_again_right_after_tesseras_unmaximize() {
    assert_eq!(COMMANDS[19], "toggle-float");
    run_ops4_delays(
        HidingBehaviour::Hide,
        &[
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::SpawnBatched(8))),
            Op4::Ext(Op3::Base(Op::Cmd(19))),
            Op4::Ext(Op3::NativeMaximize(8)),
            Op4::Ext(Op3::Base(Op::Monitors(1))),
            Op4::Ext(Op3::NativeMaximize(8)),
            Op4::Ext(Op3::Base(Op::Spawn(0))),
            Op4::Ext(Op3::Base(Op::Delay(true))),
        ],
    );
}

/// Found with `RV4_DELAYS`: Tessera maximizes a window (`toggle-maximize`, command 21), and the
/// user maximizes another one of the workspace before the report of the first arrived. The
/// first held the marker but was still known as not maximized, so it was tiled while it stayed
/// maximized; now it is asked to leave the maximized state (`update_info`). The harness also
/// reports the state changes of `Effect::Maximize` and `Effect::Unmaximize` in order now.
#[test]
fn p1v8_rv4_delays_two_maximizations_before_the_first_report() {
    assert_eq!(COMMANDS[21], "toggle-maximize");
    run_ops4_delays(
        HidingBehaviour::Minimize,
        &[
            Op4::Ext(Op3::Base(Op::Spawn(2))),
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::Cmd(21))),
            Op4::Ext(Op3::Base(Op::Spawn(1))),
            Op4::Ext(Op3::NativeMaximize(1)),
            Op4::Ext(Op3::Base(Op::Delay(true))),
        ],
    );
}

/// Found with `RV4_DELAYS`: a window is placed on a hidden workspace, its application shows it
/// and hides it again before the notifications arrive; both are read as "hidden", right after
/// Tessera's own hide. The core cannot tell the application's hide from the echo of Tessera's
/// and keeps the window (accepted: it is not lost); the harness marks the case as ambiguous
/// (`ambiguous_app_hidden`) instead of expecting the window to stay hidden. Command 36
/// `move-workspace-to-monitor 1`.
#[test]
fn p1v8_rv4_delays_application_shows_and_hides_a_window_before_the_notifications_arrive() {
    assert_eq!(COMMANDS[36], "move-workspace-to-monitor 1");
    run_ops4_delays(
        HidingBehaviour::Hide,
        &[
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::SpawnBatched(7))),
            Op4::Ext(Op3::Base(Op::AppShow(7))),
            Op4::Ext(Op3::Base(Op::AppHide(7))),
            Op4::Ext(Op3::Base(Op::Cmd(36))),
        ],
    );
}

/// Found with `RV4_DELAYS`: an application hides its window while notifications about it are
/// pending; before the hide notification arrives, Tessera shows the window again (the window in
/// front of its stack went away). Accepted limitation: the harness marks the case as ambiguous
/// (`ambiguous_app_hidden`). Command 60 `toggle-window-container-behaviour`.
#[test]
fn p1v8_rv4_delays_application_hides_a_window_tessera_shows_before_it_hears_of_it() {
    assert_eq!(COMMANDS[60], "toggle-window-container-behaviour");
    run_ops4_delays(
        HidingBehaviour::Hide,
        &[
            Op4::Ext(Op3::Base(Op::Spawn(9))),
            Op4::Ext(Op3::Base(Op::Delay(false))),
            Op4::Ext(Op3::Base(Op::SpawnBatched(0))),
            Op4::Ext(Op3::Base(Op::DpiDrag(9))),
            Op4::Ext(Op3::Base(Op::Cmd(60))),
            Op4::Ext(Op3::Base(Op::AppHide(9))),
            Op4::Ext(Op3::Base(Op::SpawnBatched(5))),
            Op4::Ext(Op3::Base(Op::AppHide(5))),
        ],
    );
}

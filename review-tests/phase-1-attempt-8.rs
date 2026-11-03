// Review phase 1, attempt 8: the case that `8144c6c` leaves out of the stack property test, and
// the open case (b) of `rv4_random_sessions_ext_hide` with the cases found while looking for it.
//
// Included temporarily at the end of `crates/core/src/wm/tests.rs` (after `tests_stack.rs`, whose
// helpers it uses):
//     include!("../../../../review-tests/phase-1-attempt-8.rs");
// Run: `cargo test -p tessera-core --release --lib p1v8_ -- --nocapture --test-threads=1`.
//
// `p1v8_bug_*` fail on `28e2418` (P1v8-N1 to N3 of the report); `p1v8_t5_*` fails because of
// the test harness (T-5) and passes when `Harness::apply` ignores `Effect::Maximize` for an
// invisible window like `WinPlatform::apply` (the review ran it with that change under the
// switch `REVIEW_DAEMON_MAXIMIZE`, in the test harness only); `p1v8_ok_*` pass; `p1v8_obs_*`
// print states for the report.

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
fn p1v8_bug_n1_restart_adopts_a_window_its_application_hid() {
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
fn p1v8_t5_open_case_b_harness_maximizes_a_hidden_window() {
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
fn p1v8_bug_n2_managed_again_while_maximized() {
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
fn p1v8_bug_n3_unstack_after_a_desktop_trip_while_maximized() {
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

/// P1v8-N4: `update_settings` (configuration reload) takes no time stamp, so the expectations of
/// the effects it causes expire relative to the last event. After more than `PENDING_TTL_MS`
/// (2.5 s) without an event (`TimeJump`), the echo of Tessera's own `Show` counts as the window
/// showing itself, and `enforce_rules` moves app11 (`enforce = "always"`) to its workspace: a
/// reload restacks. Found by the stack property test (`p13v2_bug_reload_restacks_after_a_restart`
/// in `phase-13-attempt-2.rs`); here once without the idle time (green) and once with it (red).
/// (The restart only brings app11 into the stack of app0; without it the reload shows nothing.)
/// Commands: 36 `move-workspace-to-monitor 1`, 55 `new-workspace`.
#[test]
fn p1v8_bug_n4_reload_after_idle_takes_its_own_show_for_the_window() {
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

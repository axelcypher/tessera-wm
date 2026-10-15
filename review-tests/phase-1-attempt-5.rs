// Review 5 (phase 1) – tessera-core: reviewer tests (prefix rv5_).
//
// Include temporarily at the end of crates/core/src/wm/tests.rs, after tests_rv4.rs (the tests
// use its private Harness, the rv3_ helpers and run_ops4):
//     include!("../../../../review-tests/phase-1-attempt-5.rs");
// Run: `cargo test -p tessera-core rv5_`.
//
// Expected to FAIL on 5afeca9 (confirmations of docs/reviews/phase-1-attempt-5.md):
//   RV5-1 (Niedrig) rv5_stacked_maximized_window_after_restart
//                   rv5_case_hide_fullscreen_restart_reload            (run_ops4 minimal case)
//                   rv5_case_minimize_stack_restart_unmanage           (run_ops4 minimal case)
//                   rv5_case_minimize_fullscreen_desktop_reload        (run_ops4 minimal case)
//   RV5-2 (Niedrig) rv5_minimize_hiding_app_show_while_on_other_desktop
//                   rv5_case_minimize_app_hide_show_while_parked       (run_ops4 minimal case)
//   RV5-3 (Niedrig) rv5_parked_window_keeps_its_place_across_restart
//                   rv5_parked_stack_window_returns_to_its_stack_after_monitor_round_trip
//                   rv5_parked_window_back_while_monitor_away_follows_its_workspace
// Harness artifact (not a finding, see T-3): rv5_artifact_zoomed_and_fullscreen_window – the
// harness lets a window be maximized and fullscreen at once, which the daemon never reports
// (crates/daemon/src/win/info.rs:126); the open case named in docs/reviews/README.md is of this
// kind.
// Expected to PASS (verifications): rv5_verify_*.

/// Whether a window that is natively maximized on screen covers a whole monitor (Tessera must
/// never move a window that is still maximized into a tile).
fn rv5_maximized_fills_monitor(h: &Harness, id: WindowId) -> bool {
    let o = &h.os[&id];
    !(o.visible && !o.minimized && o.info.flags.maximized) || h.wm.monitors().iter().any(|m| m.info.rect == o.info.rect)
}

fn rv5_op(op: Op) -> Op4 {
    Op4::Ext(Op3::Base(op))
}

// --------------------------------------------------------------------------------------------
// RV5-1 (Niedrig): a natively maximized window still ends up maximized in a tile.
// --------------------------------------------------------------------------------------------

/// ARTIFACT of the harness (expected to fail, not a finding): a window maximized with
/// `toggle-maximize` is then reported fullscreen *and* zoomed, which the daemon never reports. The user focuses a second window on the same
/// workspace and presses `toggle-maximize`. Tessera asks the first window to leave the maximized
/// state; its report (no longer zoomed, still fullscreen) makes `update_info` give the marker
/// back to it, and the previous holder — the window Tessera itself has just maximized, whose
/// report has not arrived yet — is treated as "not maximized" and positioned into a tile.
/// When its report arrives it takes the marker again: maximized at tile size, never corrected.
/// Minimal case of the project's own extended property test (`rv4_random_sessions_ext_hide`,
/// first failure after 24 762 cases).
#[test]
#[ignore = "harness artifact: zoomed and fullscreen at once"]
fn rv5_artifact_zoomed_and_fullscreen_window() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].info.flags.maximized);
    // The application enters fullscreen.
    {
        let o = h.os.get_mut(&a).unwrap();
        o.info.flags.fullscreen = true;
        o.info.rect = Rect::new(0, 0, 1000, 800);
    }
    let info = h.info(a);
    h.event(Event::WindowStateChanged(info));
    let b = h.spawn(2, "b.exe");
    h.click(b);
    h.cmd("toggle-maximize").unwrap();
    // The daemon reports the state changes it sees (LocationChanged filter).
    rv4_report_state_changes(&mut h);
    rv4_report_state_changes(&mut h);
    assert!(
        rv5_maximized_fills_monitor(&h, b),
        "b is natively maximized but sits in a tile {:?} (marker: {:?})",
        h.rect(b),
        h.wm.monitors()[0].workspaces[0].maximized
    );
}

/// Everyday variant without fullscreen: a window maximized with `toggle-maximize` is stacked
/// behind another one (it stays natively maximized while hidden). After a restart of Tessera
/// (`restore_session` marks only visible maximized windows, `sync_maximized` only front
/// windows) the user maximizes another window of the workspace and then brings the stacked one
/// to the front. `sync_maximized` cannot mark it (the workspace has a marker) and does not ask
/// it to leave the maximized state because the stored state says "hidden"; `desired_layout`
/// positions it into its tile in the same reconciliation. Its show notification then takes the
/// marker (`update_info`), ends the maximization of the other window, and the window stays
/// maximized at tile size.
#[test]
fn rv5_stacked_maximized_window_after_restart() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    rv4_report_state_changes(&mut h);
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a, c], vec![b]]);
    assert!(!h.os[&a].visible && h.os[&a].info.flags.maximized, "a is hidden and still maximized");
    rv3_restart(&mut h, HidingBehaviour::Hide, &BTreeSet::new());
    h.click(b);
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    h.click(c);
    h.cmd("cycle-stack next").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible, "a is the front window of its stack");
    assert!(
        rv5_maximized_fills_monitor(&h, a),
        "a is natively maximized but sits in a tile {:?} (marker: {:?}; b maximized: {})",
        h.rect(a),
        h.wm.monitors()[0].workspaces[0].maximized,
        h.os[&b].info.flags.maximized
    );
}

/// run_ops4 minimal case (hide-hiding, found after 447 cases): a fullscreen and a natively
/// maximized window on a workspace that is hidden during a restart; the reload shows it again.
#[test]
fn rv5_case_hide_fullscreen_restart_reload() {
    run_ops4(
        HidingBehaviour::Hide,
        &[
            rv5_op(Op::Spawn(0)),
            rv5_op(Op::Spawn(5)),
            rv5_op(Op::Fullscreen(0)),
            Op4::Ext(Op3::NativeMaximize(5)),
            rv5_op(Op::Cmd(55)), // new-workspace
            Op4::Ext(Op3::Restart),
            Op4::Ext(Op3::Reload),
        ],
    );
}

/// run_ops4 minimal case (minimize-hiding, found after 55 646 cases): a fullscreen and a
/// natively maximized window on a workspace the user leaves; a virtual desktop round trip parks
/// and returns them, the reload brings the user back to the workspace.
#[test]
fn rv5_case_minimize_fullscreen_desktop_reload() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            rv5_op(Op::Spawn(3)),
            rv5_op(Op::Spawn(2)),
            rv5_op(Op::Fullscreen(2)),
            rv5_op(Op::Spawn(0)),
            Op4::Ext(Op3::NativeMaximize(3)),
            rv5_op(Op::Cmd(55)), // new-workspace
            Op4::Ext(Op3::DesktopRoundTrip),
            Op4::Ext(Op3::Reload),
        ],
    );
}

/// run_ops4 minimal case (minimize-hiding, found after 5 284 cases): a maximized window hidden
/// in a stack across a restart, another window maximized, the front window unmanaged.
#[test]
fn rv5_case_minimize_stack_restart_unmanage() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            rv5_op(Op::Spawn(5)),
            rv5_op(Op::Spawn(9)),
            Op4::Ext(Op3::NativeMaximize(5)),
            rv5_op(Op::Spawn(0)),
            rv5_op(Op::Cmd(8)), // stack left
            Op4::Ext(Op3::Restart),
            Op4::Ext(Op3::NativeMaximize(9)),
            rv5_op(Op::Cmd(47)), // unmanage
        ],
    );
}

// --------------------------------------------------------------------------------------------
// RV5-2 (Niedrig): minimize-hiding, an application hides and shows a parked window.
// --------------------------------------------------------------------------------------------

/// Minimize-hiding: `a` is the hidden (minimized) window of a stack and is moved to another
/// virtual desktop (parked). Its application hides it (tray) and shows it again while it is
/// still cloaked. `on_hidden` records the hide in `app_hidden`; `on_shown` returns early for
/// parked, cloaked windows and never clears it. When the window comes back (uncloaked) and is
/// the front window of its container, `release_app_hidden` releases it: the window Tessera
/// minimized stays minimized and unmanaged.
#[test]
fn rv5_minimize_hiding_app_show_while_on_other_desktop() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.click(b);
    h.cmd("stack left").unwrap();
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a, b]]);
    assert!(h.os[&a].minimized, "a is the hidden window of the stack");
    // a is moved to another virtual desktop, its application hides and shows it there.
    rv4_cloak(&mut h, a);
    h.app_hide(a);
    run_one(&mut h, &Op::AppShow(0));
    assert!(h.os[&a].visible && h.os[&a].minimized);
    // b is closed and the user switches to the other desktop (a is uncloaked).
    h.destroy(b);
    rv4_uncloak(&mut h, a);
    assert!(h.wm.is_managed(a), "a (minimized by Tessera) is no longer managed; minimized: {}", h.os[&a].minimized);
}

/// run_ops4 minimal case (minimize-hiding, found after 1 155 cases).
#[test]
fn rv5_case_minimize_app_hide_show_while_parked() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            rv5_op(Op::Spawn(1)),
            rv5_op(Op::Spawn(2)),
            rv5_op(Op::Cmd(8)), // stack left
            Op4::Cloak(1),
            rv5_op(Op::AppHide(1)),
            rv5_op(Op::AppShow(1)),
            Op4::Ext(Op3::DesktopRoundTrip),
        ],
    );
}

// --------------------------------------------------------------------------------------------
// RV5-3 (Niedrig): parked windows are not part of the session.
// --------------------------------------------------------------------------------------------

/// `session()` stores the tree and (since attempt 5) the user-minimized windows, but not the
/// parked ones. After a restart of Tessera, a window on another virtual desktop is managed like
/// a new window when it comes back: it does not return to its stack.
#[test]
fn rv5_parked_window_keeps_its_place_across_restart() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a, c], vec![b]]);
    // c is moved to another virtual desktop.
    rv4_cloak(&mut h, c);
    assert!(h.wm.locate(c).is_none(), "c is parked");
    rv3_restart(&mut h, HidingBehaviour::Hide, &BTreeSet::new());
    // c is moved back.
    rv4_uncloak(&mut h, c);
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a, c], vec![b]], "c lost its place across the restart");
}

/// A parked window whose monitor is disconnected and that comes back before the monitor does
/// is placed on the focused monitor and has no origin: unlike the windows of its workspace it
/// does not return to its monitor when that is connected again.
#[test]
fn rv5_parked_window_back_while_monitor_away_follows_its_workspace() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    rv4_cloak(&mut h, b);
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    rv4_uncloak(&mut h, b);
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    h.wm.check_invariants().unwrap();
    assert_eq!(h.workspace_of(a).map(|(m, _)| m), Some(1));
    assert_eq!(h.workspace_of(b).map(|(m, _)| m), Some(1), "b stayed on the fallback monitor");
}

// --------------------------------------------------------------------------------------------
// Verifications (expected to pass).
// --------------------------------------------------------------------------------------------

/// A fullscreen window and a natively maximized window on the same workspace survive
/// workspace switches and a virtual desktop round trip in both hiding modes (only the
/// documented limitation: the fullscreen window is tiled while the other one is maximized).
#[test]
fn rv5_verify_fullscreen_and_maximized_window_survive_switches() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let mut h = Harness::new(property_settings(hiding), vec![monitor("A", 0, 1000, 800)]);
        let _a = h.spawn(1, "app0.exe");
        let b = h.spawn(2, "app1.exe");
        run_one(&mut h, &Op::Fullscreen(0));
        rv4_report_state_changes(&mut h);
        rv3_maximize_natively_at(&mut h, b, Rect::new(0, 0, 1000, 800));
        rv4_report_state_changes(&mut h);
        for step in ["focus-workspace 1", "focus-workspace 0", "focus-workspace 2", "focus-last-workspace"] {
            h.cmd(step).unwrap();
            rv4_report_state_changes(&mut h);
            assert!(rv5_maximized_fills_monitor(&h, b), "{hiding:?} after {step}: {:?}", h.rect(b));
        }
        rv3_virtual_desktop_round_trip(&mut h);
        rv4_report_state_changes(&mut h);
        assert!(rv5_maximized_fills_monitor(&h, b), "{hiding:?} after a desktop round trip: {:?}", h.rect(b));
    }
}

/// The same pair while their workspace is not shown: a virtual desktop round trip parks and
/// returns both windows; back on the workspace the maximized one must still fill its monitor.
#[test]
fn rv5_verify_fullscreen_and_maximized_window_desktop_round_trip_while_away() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let mut h = Harness::new(property_settings(hiding), vec![monitor("A", 0, 1000, 800)]);
        let _a = h.spawn(1, "app0.exe");
        let b = h.spawn(2, "app1.exe");
        run_one(&mut h, &Op::Fullscreen(0));
        rv4_report_state_changes(&mut h);
        rv3_maximize_natively_at(&mut h, b, Rect::new(0, 0, 1000, 800));
        rv4_report_state_changes(&mut h);
        h.cmd("focus-workspace 1").unwrap();
        rv4_report_state_changes(&mut h);
        rv3_virtual_desktop_round_trip(&mut h);
        rv4_report_state_changes(&mut h);
        h.cmd("focus-workspace 0").unwrap();
        rv4_report_state_changes(&mut h);
        assert!(
            rv5_maximized_fills_monitor(&h, b),
            "{hiding:?}: b is natively maximized but sits in a tile {:?} (marker: {:?})",
            h.rect(b),
            h.wm.monitors()[0].workspaces[0].maximized
        );
    }
}

/// docs/daemon.md: "a parked window that returns while its monitor was disconnected and
/// reconnected goes back to that monitor". It does (the monitor), but it loses its stack:
/// `reattach_monitor` records the index of the container being built (0 for the second window
/// of the first container) and there is no park snapshot for the restored workspace, so the
/// window comes back as a new container at index 0.
#[test]
fn rv5_parked_stack_window_returns_to_its_stack_after_monitor_round_trip() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    assert_eq!(rv4_containers(&h, 1, 0), vec![vec![a, c], vec![b]]);
    rv4_cloak(&mut h, c);
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    rv4_uncloak(&mut h, c);
    h.wm.check_invariants().unwrap();
    assert_eq!(h.workspace_of(c).map(|(m, _)| m), Some(1));
    assert_eq!(rv4_containers(&h, 1, 0), vec![vec![a, c], vec![b]]);
}

/// A user-minimized window survives a monitor round trip and a restart in between, and comes
/// back to its workspace on its monitor.
#[test]
fn rv5_verify_minimized_window_monitor_round_trip_and_restart() {
    let mut h = Harness::dual();
    h.cmd("focus-monitor 1").unwrap();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.cmd("focus-workspace 2").unwrap();
    let c = h.spawn(3, "c.exe");
    h.user_minimize(c);
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    rv3_restart(&mut h, HidingBehaviour::Hide, &BTreeSet::new());
    h.user_restore(c);
    h.wm.check_invariants().unwrap();
    assert_eq!(h.workspace_of(c), Some((1, 2)));
    assert_eq!(h.workspace_of(a), Some((1, 0)));
}

/// The common daily flow of RV4-2 with toggle-maximize instead of a native maximization, also
/// across a restart while the window is visible: it stays maximized and fills its monitor.
#[test]
fn rv5_verify_toggle_maximized_window_minimize_restore_and_restart() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    h.user_minimize(a);
    h.user_restore(a);
    rv4_report_state_changes(&mut h);
    assert!(rv5_maximized_fills_monitor(&h, a), "{:?}", h.rect(a));
    rv3_restart(&mut h, HidingBehaviour::Hide, &BTreeSet::new());
    h.cmd("focus-workspace 1").unwrap();
    h.cmd("focus-workspace 0").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(rv5_maximized_fills_monitor(&h, a), "{:?}", h.rect(a));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
}

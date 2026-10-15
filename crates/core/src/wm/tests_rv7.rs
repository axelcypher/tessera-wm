// Tests of the review of phase 1, attempt 7 (`docs/reviews/phase-1-attempt-7.md`), adopted from
// `review-tests/phase-1-attempt-7.rs` (included at the end of `tests.rs`). They check the
// harness changes of T-4 themselves. The reviewer's mutation switches (`MUT_NO_RELEASE`,
// `MUT_FS_MS`, `MUT_RESTORE_MAX`) were edits of a copy of the harness and are not adopted.

/// The harness carries out a deferred unmaximize when the window manager releases a hidden
/// window that Tessera did not show (the daemon's `release_hidden`): before the user's restore it
/// is deferred, after it the window is no longer maximized and nothing is deferred.
#[test]
fn rv7_release_runs_the_deferred_unmaximize() {
    let mut h = Harness::new(
        property_settings(HidingBehaviour::Minimize),
        vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)],
    );
    run_one(&mut h, &Op::Spawn(6));
    run_ops6_step_native_maximize(&mut h, 6);
    for op in [Op::Cmd(60), Op::Spawn(0), Op::Monitors(1)] {
        run_one(&mut h, &op);
        rv4_report_state_changes(&mut h);
    }
    let a = w(7);
    assert!(h.deferred_unmaximize.contains(&a), "deferred while hidden");
    assert!(h.exec_hidden.contains(&a), "hidden by the executor");
    h.now += 120_000;
    run_one(&mut h, &Op::Restore(6));
    rv4_report_state_changes(&mut h);
    assert!(!h.deferred_unmaximize.contains(&a), "carried out at the release");
    assert!(!h.exec_hidden.contains(&a), "released");
    assert!(!h.os[&a].info.flags.maximized, "the release ended the maximization");
}

/// Fullscreen → maximized: a window that entered fullscreen while maximized returns to the
/// maximized state when it leaves it, at least `FULLSCREEN_MIN_MS` later, covering its monitor;
/// one that entered from the normal state returns to its frame.
#[test]
fn rv7_fullscreen_returns_to_the_maximized_state() {
    let mut h = Harness::new(property_settings(HidingBehaviour::Hide), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].info.flags.maximized);
    let entered = h.now;
    h.toggle_fullscreen(a);
    assert!(h.os[&a].info.flags.fullscreen && !h.os[&a].info.flags.maximized);
    h.toggle_fullscreen(a);
    assert!(h.now >= entered + FULLSCREEN_MIN_MS, "at least FULLSCREEN_MIN_MS of fullscreen");
    assert!(!h.os[&a].info.flags.fullscreen && h.os[&a].info.flags.maximized);
    rv4_report_state_changes(&mut h);
    assert!(rv5_maximized_fills_monitor(&h, a), "maximized at {:?}", h.rect(a));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a), "the marker is back");
}

// Review of phase 1 (tessera-core), attempt 7: tests of the reviewer
// (`docs/reviews/phase-1-attempt-7.md`) for `ee8907f` (RV6-1, T-4).
//
// For the run this file was included at the end of `crates/core/src/wm/tests.rs`
// (`include!("review_p1a7.rs");`) in a copy of the workspace outside the repository (core only).
//
// Mutation runs (same copy, switched by environment variables, default behaviour unchanged):
//
// * `MUT_NO_RELEASE`: `Harness::release_hidden` drops a deferred unmaximize instead of carrying
//   it out (the daemon before `ee8907f`):
//
//   ```text
//   if self.deferred_unmaximize.remove(&id) && o.visible && std::env::var_os("MUT_NO_RELEASE").is_none() {
//   ```
//
// * `MUT_FS_MS=<ms>`: the shortest fullscreen session in `Harness::toggle_fullscreen` instead of
//   `FULLSCREEN_MIN_MS`:
//
//   ```text
//   self.now = self.now.max(since + std::env::var("MUT_FS_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(FULLSCREEN_MIN_MS));
//   ```
//
// * `MUT_RESTORE_MAX`: `Effect::Restore` of a minimized window returns it to the maximized state
//   if it was maximized (like `SW_SHOWNOACTIVATE` with `WPF_RESTORETOMAXIMIZED`), unless an
//   unmaximize deferred for it runs behind the restore:
//
//   ```text
//   Effect::Restore(id) => {
//       let mut deferred = false;
//       if self.os.get(id).is_some_and(|o| o.visible) && !self.exec_hidden.contains(id) {
//           deferred = self.deferred_unmaximize.remove(id);
//       }
//       if let Some(o) = self.os.get_mut(id) {
//           if std::env::var_os("MUT_RESTORE_MAX").is_none() || !o.minimized || deferred {
//               o.info.flags.maximized = false;
//           }
//           …
//   ```
//
// Runs (release, `PROPTEST_CASES`):
//   MUT_NO_RELEASE=1, 100 000: rv4_random_sessions_ext_{hide,minimize} red, the three RV6-1
//     minimal cases and rv6_minimize_hiding_user_restores_released_maximized_window_later red;
//   MUT_FS_MS=0, 400 000: rv4_random_sessions_ext_hide red (the 400 ms guard, as in attempt 6);
//   MUT_RESTORE_MAX=1: see the report.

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

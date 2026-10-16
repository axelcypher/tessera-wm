// Review phase 1, attempt 9: compatibility of the session file with `app_hidden` (P1v8-N1).
//
// Included temporarily at the end of `crates/core/src/wm/tests.rs` (after `tests_rv8.rs`, whose
// scenario it repeats):
//     include!("../../../../review-tests/phase-1-attempt-9.rs");
// Run: `cargo test -p tessera-core --release --lib p1v9_ -- --nocapture --test-threads=1`.
//
// Both tests pass on `9b1a5aa`.

/// The scenario of `p1v8_restart_keeps_a_window_its_application_hid_out_of_view` up to the
/// restart: the old instance keeps a window minimize-hiding minimized and its application hid
/// (`app_hidden`). Returns the harness and the window.
fn p1v9_app_hidden_session() -> (Harness, WindowId) {
    let s = stack_property_settings(HidingBehaviour::Minimize, &[None; 12], false);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let a = w(1);
    h.immediate = false;
    run_one(&mut h, &Op::Spawn(0));
    run_one(&mut h, &Op::Cmd(COMMANDS.iter().position(|c| *c == "send-to-scratchpad").unwrap()));
    run_one(&mut h, &Op::Restore(0));
    run_one(&mut h, &Op::AppHide(0));
    h.flush();
    (h, a)
}

/// A session written by an older version (no `app_hidden`) loads, with nothing app-hidden; a
/// session written by this version loads in a version that does not know the field, because
/// `SessionState` does not reject unknown fields (shown here with an extra, unknown field).
#[test]
fn p1v9_ok_session_file_is_compatible_in_both_directions() {
    let (h, a) = p1v9_app_hidden_session();
    let session = h.wm.session();
    assert_eq!(session.app_hidden, vec![a], "the new field is written");
    let mut json = serde_json::to_value(&session).unwrap();
    // Newer than the reader: an unknown field is ignored.
    json.as_object_mut().unwrap().insert("field_of_a_later_version".into(), serde_json::json!([1, 2]));
    let read: SessionState = serde_json::from_value(json.clone()).expect("unknown fields are ignored");
    assert_eq!(read.app_hidden, vec![a]);
    // Older than the reader: the field is missing.
    json.as_object_mut().unwrap().remove("app_hidden");
    let old: SessionState = serde_json::from_value(json).expect("a session without app_hidden loads");
    assert!(old.app_hidden.is_empty());
    assert_eq!(old.hidden, session.hidden, "everything else is kept");
}

/// What a new instance does with an old session of the same state (no `app_hidden`): it falls
/// back to the behaviour before the fix (the window is taken for one Tessera hid). Printed, not
/// asserted: the state an older version leaves behind cannot be better than that version.
#[test]
fn p1v9_obs_restart_from_a_session_without_app_hidden() {
    let (mut h, a) = p1v9_app_hidden_session();
    let mut session = h.wm.session();
    session.app_hidden.clear();
    let alive: BTreeMap<WindowId, WindowInfo> =
        session.window_ids().into_iter().filter(|id| h.os.contains_key(id)).map(|id| (id, h.info(id))).collect();
    let monitors: Vec<MonitorInfo> = h.wm.monitors().iter().map(|m| m.info.clone()).collect();
    let mut wm = WindowManager::new(h.wm.settings().clone()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(monitors), h.now);
    let _ = wm.take_effects();
    wm.restore_session(&session, &alive);
    eprintln!(
        "old session: managed {}, app_hidden {}, listed as hidden {}",
        wm.is_managed(a),
        wm.app_hidden.contains(&a),
        wm.hidden_windows().any(|x| x == a)
    );
}

// ---------------------------------------------------------------------------------------------
// Cases of `rv4_random_sessions_ext_*` with `RV4_DELAYS` (300 000 cases per run). Ops are written
// with these helpers; command indices are looked up in `COMMANDS`.

fn p1v9_b(op: Op) -> Op4 {
    Op4::Ext(Op3::Base(op))
}

fn p1v9_cmd(name: &str) -> Op4 {
    p1v9_b(Op::Cmd(COMMANDS.iter().position(|c| *c == name).unwrap()))
}

/// Found by `rv4_random_sessions_ext_minimize` with `RV4_DELAYS` after 209 676 cases, without any
/// review switch (no application hide, no user minimize in the case): Tessera maximizes a window
/// with `toggle-maximize`, `close-workspace` moves it (its workspace closes) while the report of
/// the maximization is still on its way, and the user maximizes it again natively. The window
/// ends up maximized at the size of a tile ("maximized window 0x4 was moved into a tile").
/// Red on `9b1a5aa` (P1v9-N1).
#[test]
fn p1v9_bug_rv4_delays_toggle_maximize_close_workspace_native_maximize() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            p1v9_b(Op::Delay(false)),
            p1v9_b(Op::SpawnBatched(3)),
            p1v9_cmd("toggle-maximize"),
            p1v9_cmd("close-workspace"),
            Op4::Ext(Op3::NativeMaximize(3)),
            p1v9_b(Op::Spawn(4)),
            p1v9_b(Op::Delay(true)),
        ],
    );
}

/// The ambiguous application hides of the harness (`ambiguous_app_hidden`), without the marking
/// (run with `REVIEW_NO_AMBIG=1`) or with a marking that only counts pending visibility
/// notifications (`REVIEW_NARROW_AMBIG=1`): the cases the property tests find then. Green with
/// the marking of `ea1d40a`. Use `TESSERA_TRACE=1` to see the sequence.
#[test]
fn p1v9_case_app_hide_then_focus_app() {
    // narrow_hide_1: the Hidden notification waits behind another notification of the window.
    run_ops4(
        HidingBehaviour::Hide,
        &[
            p1v9_b(Op::Spawn(3)),
            p1v9_cmd("cycle-move-workspace-to-monitor next"),
            p1v9_b(Op::Delay(false)),
            Op4::Ext(Op3::Restart),
            p1v9_cmd("cycle-monitor next"),
            p1v9_b(Op::AppHide(3)),
            p1v9_b(Op::Spawn(10)),
            p1v9_cmd("focus-app app3.exe"),
        ],
    );
}

#[test]
fn p1v9_case_app_hide_after_restart_then_app_show_of_another() {
    // noambig_hide_1.
    run_ops4(
        HidingBehaviour::Hide,
        &[
            p1v9_b(Op::Delay(false)),
            p1v9_cmd("focus-monitor 1"),
            p1v9_b(Op::Spawn(2)),
            Op4::Ext(Op3::Restart),
            p1v9_cmd("cycle-monitor next"),
            p1v9_b(Op::AppHide(2)),
            p1v9_b(Op::Spawn(6)),
            p1v9_b(Op::SpawnBatched(10)),
            p1v9_b(Op::AppShow(6)),
        ],
    );
}

#[test]
fn p1v9_case_app_hide_with_monitor_changes() {
    // narrow_hide_2.
    run_ops4(
        HidingBehaviour::Hide,
        &[
            p1v9_b(Op::SpawnBatched(1)),
            p1v9_b(Op::AppHide(2)),
            p1v9_b(Op::Delay(false)),
            p1v9_b(Op::Monitors(3)),
            p1v9_b(Op::Spawn(0)),
            p1v9_cmd("unmanage"),
            p1v9_b(Op::Spawn(0)),
            p1v9_b(Op::AppHide(1)),
            p1v9_b(Op::SpawnBatched(10)),
            p1v9_b(Op::Monitors(1)),
        ],
    );
}

#[test]
fn p1v9_case_app_hide_while_spawn_pending() {
    // noambig_hide_2.
    run_ops4(
        HidingBehaviour::Hide,
        &[
            p1v9_b(Op::Delay(false)),
            p1v9_b(Op::Spawn(3)),
            p1v9_b(Op::Spawn(5)),
            p1v9_b(Op::Destroy(5)),
            p1v9_b(Op::AppHide(3)),
            p1v9_cmd("focus-workspace 1"),
            p1v9_cmd("focus-app app3.exe"),
        ],
    );
}

/// The ambiguous user minimize (`ambiguous_minimized`), without the marking (run with
/// `REVIEW_NO_AMBIG_MIN=1`): the user minimizes a window whose `Shown` notification has not
/// arrived yet. Green with the marking of `ea1d40a`.
#[test]
fn p1v9_case_user_minimize_before_the_shown_notification() {
    // noambig_min_2.
    run_ops4(
        HidingBehaviour::Minimize,
        &[p1v9_b(Op::Delay(false)), p1v9_b(Op::Spawn(9)), p1v9_b(Op::Minimize(9)), p1v9_b(Op::Delay(true))],
    );
}

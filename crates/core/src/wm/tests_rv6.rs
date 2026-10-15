// Tests of the review of phase 1, attempt 6 (`docs/reviews/phase-1-attempt-6.md`), adopted from
// `review-tests/phase-1-attempt-6.rs` as regression tests (included at the end of `tests.rs`).
//
// Changes against the reviewer's version:
// * The reviewer's hook (`rv6_hook`, `Rv6Defer`) deferred `Effect::Unmaximize` of hidden windows
//   until Tessera's next `Effect::Show`, as the daemon did. The harness now does that itself, for
//   every test (`Harness::apply`), and also models the fix of RV6-1: the daemon carries a
//   deferred unmaximize out when the window manager no longer keeps the window hidden although
//   Tessera did not show it (`Harness::release_hidden`, `Platform::release_hidden`); a restart
//   drops the deferred requests (new daemon process). The tests no longer switch it on.
// * The return from fullscreen to the maximized state (`rv6_fullscreen`) is part of the
//   harness too (`Harness::toggle_fullscreen`, at least `FULLSCREEN_MIN_MS` of fullscreen).
// * So `run_ops6` became `run_ops4` with these two harness changes, and the reviewer's property
//   tests `rv6_random_sessions_*` are the same as `rv4_random_sessions_ext_*`; they are not
//   repeated here. The switches `RV6_FULLSCREEN_FAST` and `RV6_NO_SHOW_BYPASS` are gone.
// * `rv6_minimize_hiding_user_restores_released_maximized_window_later` and the three RV6-1
//   minimal cases (`rv6_case_*_deferred_unmaximize_*`) failed on the reviewed commit (`d247904`)
//   with the deferral; they pass since the fix of RV6-1. Their assertions are unchanged.

// --------------------------------------------------------------------------------------------
// Single cases
// --------------------------------------------------------------------------------------------

/// RV5-1 (Niedrig, behoben): the everyday variant from attempt 5, now with the daemon's
/// deferral: the stacked, still maximized window is asked to leave the maximization while it is
/// hidden; the request is carried out only when Tessera shows it. Until then its reports say
/// "maximized" and must count as stale (the guard lasts while it is hidden).
#[test]
fn rv6_verify_stacked_maximized_window_after_restart_with_deferred_unmaximize() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    rv4_report_state_changes(&mut h);
    rv3_restart(&mut h, HidingBehaviour::Hide, &BTreeSet::new());
    h.click(b);
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    // Let time pass while `a` is hidden (far beyond the 400 ms guard); a title change of the
    // hidden window reports the stale "maximized".
    for _ in 0..5 {
        h.now += 3_000;
        let mut info = h.info(a);
        info.title.push('*');
        h.os.get_mut(&a).unwrap().info.title.clone_from(&info.title);
        h.event(Event::WindowTitleChanged(info));
    }
    assert!(h.os[&a].info.flags.maximized, "deferred: a is still maximized while hidden");
    h.click(c);
    h.cmd("cycle-stack next").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible);
    assert!(rv5_maximized_fills_monitor(&h, a), "a is maximized in a tile {:?}", h.rect(a));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(b), "b keeps the marker");
    assert!(h.os[&b].info.flags.maximized);
}

/// The new code path `floating_target_rect`: a window that opens maximized and floats by rule
/// is left alone (no rule geometry); one that opens normal still gets it.
#[test]
fn rv6_verify_floating_window_opened_maximized_keeps_its_place() {
    let mut s = settings();
    s.rules.push(Rule {
        exe: Some(Matcher::Equals("float.exe".into())),
        geometry: Some(Geometry {
            x: Some(Length::Px(10)),
            y: Some(Length::Px(10)),
            width: Length::Px(300),
            height: Length::Px(200),
        }),
        ..Rule::default()
    });
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let f = h.spawn_with(1, "float.exe", |i| {
        i.flags.maximized = true;
        i.rect = Rect::new(0, 0, 1000, 800);
    });
    assert_eq!(h.rect(f), Rect::new(0, 0, 1000, 800), "the maximized floating window was moved");
    assert!(h.os[&f].info.flags.maximized);
    let g = h.spawn_with(2, "float.exe", |_| {});
    assert_eq!(h.rect(g), Rect::new(10, 10, 300, 200), "rule geometry for a normal window");
}

// --------------------------------------------------------------------------------------------
// Minimal cases of the reviewer's run_ops6 (run_ops4 with the harness of today)
// --------------------------------------------------------------------------------------------

fn rv6_op(op: Op) -> Op4 {
    Op4::Ext(Op3::Base(op))
}

/// RV6-1, minimize-hiding with the deferred unmaximize (after 12 749 cases): a maximized window
/// is moved and hidden (minimized) when its monitor is disconnected; the user brings it back
/// from the taskbar.
#[test]
fn rv6_case_minimize_deferred_unmaximize_monitor_gone_user_restore() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            rv6_op(Op::Spawn(6)),
            Op4::Ext(Op3::NativeMaximize(6)),
            rv6_op(Op::Cmd(60)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Monitors(1)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Restore(6)),
        ],
    );
}

/// Minimize-hiding, fullscreen → maximized (after 153 426 cases without time in between): a
/// maximized window enters fullscreen, its monitor is disconnected, then it leaves fullscreen
/// maximized again.
#[test]
fn rv6_case_minimize_fullscreen_back_after_monitor_gone() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            rv6_op(Op::Spawn(6)),
            rv6_op(Op::DpiDrag(6)),
            rv6_op(Op::Spawn(0)),
            Op4::Ext(Op3::NativeMaximize(6)),
            rv6_op(Op::Fullscreen(6)),
            rv6_op(Op::Monitors(0)),
            rv6_op(Op::Fullscreen(6)),
        ],
    );
}

/// Hide-hiding, fullscreen → maximized (after 201 574 cases without time in between).
#[test]
fn rv6_case_hide_fullscreen_back_after_monitor_gone() {
    run_ops4(
        HidingBehaviour::Hide,
        &[
            rv6_op(Op::Spawn(3)),
            rv6_op(Op::Spawn(0)),
            Op4::Ext(Op3::NativeMaximize(3)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::AppShow(0)),
            Op4::Ext(Op3::NativeMaximize(1)),
            Op4::Ext(Op3::Reload),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Fullscreen(3)),
            rv6_op(Op::Monitors(1)),
            rv6_op(Op::Fullscreen(3)),
        ],
    );
}

/// RV6-1, hide-hiding (second run, after 66 391 cases): the application shows its maximized
/// window that Tessera hid itself (`AppShow`); no `Show` of Tessera's comes, and the deferred
/// unmaximize did not run before the fix.
#[test]
fn rv6_case_hide_deferred_unmaximize_app_show() {
    run_ops4(
        HidingBehaviour::Hide,
        &[
            rv6_op(Op::Spawn(2)),
            rv6_op(Op::Spawn(1)),
            rv6_op(Op::Spawn(9)),
            Op4::Ext(Op3::NativeMaximize(1)),
            rv6_op(Op::Cmd(64)),
            rv6_op(Op::DpiDrag(9)),
            rv6_op(Op::AppShow(1)),
        ],
    );
}

/// RV6-1, minimize-hiding (second run, after 261 993 cases): a restart, then the user brings
/// the window back.
#[test]
fn rv6_case_minimize_deferred_unmaximize_restart_user_restore() {
    run_ops4(
        HidingBehaviour::Minimize,
        &[
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::DpiDrag(0)),
            rv6_op(Op::Cmd(70)),
            rv6_op(Op::Cmd(70)),
            rv6_op(Op::Spawn(9)),
            rv6_op(Op::Fullscreen(0)),
            Op4::Ext(Op3::NativeMaximize(9)),
            rv6_op(Op::Spawn(10)),
            Op4::Ext(Op3::Restart),
            rv6_op(Op::Restore(9)),
        ],
    );
}

/// RV6-1 (low; minimize-hiding): the first minimal case with realistic time. A maximized window
/// lies (minimized by Tessera) behind another one in a stack; its monitor is disconnected.
/// Tessera takes its marker and asks it to leave the maximized state; the daemon defers that
/// until the window becomes visible. Two minutes later the user brings it back from the taskbar:
/// no `Show` of Tessera's comes. Before the fix the window stayed maximized, the core took its
/// "maximized" reports for stale (the guard lasts while the window is hidden) and moved it into
/// its tile; now the daemon carries the deferred unmaximize out when the core no longer keeps
/// the window hidden.
#[test]
fn rv6_minimize_hiding_user_restores_released_maximized_window_later() {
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
    assert!(h.os[&a].minimized && h.os[&a].info.flags.maximized, "a is hidden and still maximized (deferred)");
    h.now += 120_000;
    run_one(&mut h, &Op::Restore(6));
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible && !h.os[&a].minimized);
    assert!(
        rv5_maximized_fills_monitor(&h, a),
        "a is natively maximized but sits in a tile {:?} (marker {:?})",
        h.rect(a),
        h.wm.monitors()[0].workspaces[h.wm.monitors()[0].focused_workspace].maximized,
    );
}

fn run_ops6_step_native_maximize(h: &mut Harness, n: u8) {
    let id = w(u64::from(n) + 1);
    let r = h.rect(id);
    let m = rv3_monitor_rect_of(h, &r).unwrap_or(r);
    let o = h.os.get_mut(&id).unwrap();
    o.info.flags.maximized = true;
    o.info.rect = m;
    let info = h.info(id);
    h.event(Event::WindowStateChanged(info));
}

/// Evidence: a stacked, hidden maximized window that is not in front is not asked to leave the
/// maximized state (`sync_maximized` looks only at the front windows); when the user brings it
/// back, it gets the marker.
#[test]
fn rv6_minimize_hiding_user_restores_hidden_maximized_window_later() {
    let mut h = Harness::new(property_settings(HidingBehaviour::Minimize), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].minimized && h.os[&a].info.flags.maximized, "a is hidden (minimized) and maximized");
    rv3_restart(&mut h, HidingBehaviour::Minimize, &BTreeSet::new());
    h.click(b);
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    // Minutes later the user clicks a's taskbar button.
    h.now += 120_000;
    h.user_restore(a);
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible && !h.os[&a].minimized);
    assert!(
        rv5_maximized_fills_monitor(&h, a),
        "a is natively maximized but sits in a tile {:?} (marker {:?}, a maximized {})",
        h.rect(a),
        h.wm.monitors()[0].workspaces[0].maximized,
        h.os[&a].info.flags.maximized
    );
}

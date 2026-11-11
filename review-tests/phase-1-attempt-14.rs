// Review phase 1, attempt 14 (short addendum): minimizing keeps stacks.
//
// Temporarily included at the end of crates/core/src/wm/tests_stack.rs (uses its private
// Harness and `minimize_stack_harness`):
//   include!("../../../../review-tests/phase-1-attempt-14.rs");
// Run with `cargo test -p tessera-core p1v14`.

/// The stack lies on another, inactive workspace: restoring switches there, the window is in
/// front and focused, its mate and the windows of the old workspace are hidden.
#[test]
fn p1v14_restore_into_stack_on_other_workspace_switches_and_shows_it_in_front() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.click(b);
    h.cmd("send-to-workspace 1").unwrap();
    assert_eq!(h.wm.monitors()[0].focused_workspace, 0);
    h.user_restore(c);
    h.settle();
    assert_eq!(containers(&h, 0, 1), [vec![b, c]]);
    assert_eq!(h.wm.monitors()[0].focused_workspace, 1);
    assert_eq!(h.focused(), Some(c));
    assert!(h.os_visible(c) && !h.os_visible(b) && !h.os_visible(a));
    h.assert_consistent();
}

/// The stack was sent to the other monitor: the window follows it there.
#[test]
fn p1v14_restore_into_stack_on_other_monitor() {
    let mut h = Harness::dual();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let b = h.spawn(1, "b.exe");
    let a = h.spawn(2, "a.exe");
    let c = h.spawn(3, "c.exe");
    h.cmd("stack left").unwrap();
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    h.user_minimize(c);
    h.click(b);
    h.cmd("send-to-monitor 1").unwrap();
    assert_eq!(containers(&h, 1, 0), [vec![b]]);
    h.click(a);
    h.user_restore(c);
    h.settle();
    assert_eq!(containers(&h, 1, 0), [vec![b, c]]);
    assert_eq!(h.focused(), Some(c));
    assert!(h.os_visible(c) && !h.os_visible(b) && h.os_visible(a));
    h.assert_consistent();
}

/// Minimized while parked on another virtual desktop: the park snapshot puts it back into its
/// stack.
#[test]
fn p1v14_minimized_while_parked_returns_into_its_stack() {
    let (mut h, a, b, c) = minimize_stack_harness();
    rv4_cloak(&mut h, c);
    assert!(h.wm.locate(c).is_none());
    h.user_minimize(c);
    rv4_uncloak(&mut h, c);
    h.user_restore(c);
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    assert_eq!(h.focused(), Some(c));
    assert!(h.os_visible(c) && !h.os_visible(b));
    h.assert_consistent();
}

/// Another window of the workspace is parked (its park snapshot still lists the stack), then a
/// stack window is minimized and the stack moved away: the old park snapshot wins over the
/// stack, the window does not follow it.
#[test]
fn p1v14_finding_park_snapshot_of_another_window_beats_the_moved_stack() {
    let (mut h, a, b, c) = minimize_stack_harness();
    rv4_cloak(&mut h, a);
    h.user_minimize(c);
    h.click(b);
    h.cmd("send-to-workspace 1").unwrap();
    assert_eq!(containers(&h, 0, 1), [vec![b]]);
    h.user_restore(c);
    h.settle();
    let followed = containers(&h, 0, 1) == [vec![b, c]];
    assert!(!followed, "documented: the window follows its moved stack");
    assert_eq!(h.workspace_of(c), Some((0, 0)), "it returns to its old workspace instead");
    h.assert_consistent();
}

/// Monocle on another container: the window joins its stack and the monocle shows it.
#[test]
fn p1v14_restore_into_stack_with_monocle_on_another_container() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.click(a);
    h.cmd("toggle-monocle").unwrap();
    assert!(!h.os_visible(b));
    h.user_restore(c);
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    assert_eq!(h.focused(), Some(c));
    assert!(h.os_visible(c) && !h.os_visible(b) && !h.os_visible(a));
    h.assert_consistent();
}

/// A natively maximized mate in front of the stack: the restored window comes in front.
#[test]
fn p1v14_restore_into_stack_with_natively_maximized_mate() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.os.get_mut(&c).unwrap().info.flags.maximized = true;
    let info = h.info(c);
    h.event(Event::WindowStateChanged(info));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(c));
    h.user_minimize(b);
    h.user_restore(b);
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    assert_eq!(h.focused(), Some(b));
    assert!(h.os_visible(b) && !h.os_visible(c));
    h.assert_consistent();
}

/// A locked stack takes the window back and keeps its index.
#[test]
fn p1v14_restore_into_locked_stack() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.click(b);
    h.cmd("toggle-lock").unwrap();
    h.user_restore(c);
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    assert!(h.wm.monitors()[0].workspaces[0].containers()[0].locked);
    h.assert_consistent();
}

/// Floating or sticky mates do not take the window: it gets a tile of its own.
#[test]
fn p1v14_floating_or_sticky_mate_gives_a_tile_of_its_own() {
    for cmd in ["toggle-float", "toggle-sticky"] {
        let (mut h, a, b, c) = minimize_stack_harness();
        h.user_minimize(c);
        h.click(b);
        h.cmd(cmd).unwrap();
        h.user_restore(c);
        h.settle();
        assert_eq!(containers(&h, 0, 0), [vec![c], vec![a]], "{cmd}");
        h.assert_consistent();
    }
}

/// A handle of a closed mate that a new window reuses while Tessera runs still counts as a
/// mate (only the session restore filters reused handles).
#[test]
fn p1v14_finding_reused_handle_at_runtime_draws_the_window_into_a_strangers_container() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.destroy(b);
    let stranger = h.spawn(1, "other.exe");
    assert_eq!(stranger, b);
    h.user_restore(c);
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![a], vec![stranger, c]], "joins the stranger's container");
    h.assert_consistent();
}

/// Session restore: a mate whose handle now belongs to another window is dropped from the
/// stack, the restored window gets a tile of its own.
#[test]
fn p1v14_session_drops_mates_with_reused_handles() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(b);
    h.flush();
    let session = h.wm.session();
    let mut alive: BTreeMap<WindowId, WindowInfo> =
        session.window_ids().into_iter().map(|id| (id, h.info(id))).collect();
    alive.get_mut(&c).unwrap().pid = 77;
    h.os.get_mut(&c).unwrap().info.pid = 77;
    let mut wm = WindowManager::new(stack_settings()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    let info = h.info(c);
    h.event(Event::WindowShown(info));
    h.settle();
    assert!(h.wm.is_managed(c), "the new window behind the handle is managed");
    h.user_restore(b);
    h.settle();
    assert_ne!(container_of(&h, b), container_of(&h, c), "not drawn into the stranger's container");
    assert!(container_of(&h, a).is_some());
    h.assert_consistent();
}

/// Session format: an entry without `stack` (older session file) reads as no stack; an empty
/// stack is not written.
#[test]
fn p1v14_session_place_without_stack_is_compatible() {
    use crate::snapshot::SessionPlace;
    let json = r#"{"kind":"workspace","monitor_id":"A","workspace":0,"container":1,"floating":false}"#;
    let place: SessionPlace = serde_json::from_str(json).unwrap();
    assert!(matches!(&place, SessionPlace::Workspace { stack, .. } if stack.is_empty()));
    let back = serde_json::to_string(&place).unwrap();
    assert!(!back.contains("stack"), "{back}");
    let with = SessionPlace::Workspace {
        monitor_id: "A".into(),
        workspace: 0,
        container: 0,
        floating: false,
        stack: vec![w(1), w(2)],
    };
    let text = serde_json::to_string(&with).unwrap();
    assert_eq!(serde_json::from_str::<SessionPlace>(&text).unwrap(), with);
}

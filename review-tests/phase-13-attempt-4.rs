// Tests of the phase 13 review, attempt 4 (`docs/reviews/phase-13-attempt-4.md`).
//
// For a run, include this file at the end of `crates/core/src/wm/tests.rs`:
//     include!("../../../../review-tests/phase-13-attempt-4.rs");
// (it uses the helpers of `tests_p13v2.rs`).
//
// The adopted `p13v3_*_moves_the_focus` tests check that neither the focus nor the foreground is
// Telegram afterwards. That held before the fix as well ("focused None, foreground None"), and
// `FocusDesktop` leaves the harness's foreground at `None` too: the tests cannot tell the fix
// from its absence. These tests put a second window on the workspace Telegram leaves, so that the
// focus has somewhere to go.

fn p13v4_out_of_view_with_a_neighbour(group: Option<&str>) {
    let mut s = p13v2_two_monitor_settings(group);
    s.monitors[1].workspaces.push(WorkspaceSettings::named("other"));
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("focus-monitor 1").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    h.cmd("focus-monitor 0").unwrap();
    let notepad = h.spawn(3, "notepad.exe");
    h.click(telegram);
    h.flush();
    assert_eq!(h.focused(), Some(telegram));
    assert_eq!(h.wm.locate(notepad).and_then(|l| l.workspace()), Some((0, 0)), "next to Telegram");
    p13v2_call(&mut h, telegram);
    eprintln!(
        "group {group:?}: discord {discord:?} telegram {telegram:?} notepad {notepad:?}; focused {:?}; foreground {:?}",
        h.focused(),
        h.foreground
    );
    assert!(!h.os_visible(telegram), "out of view");
    assert_eq!(h.focused(), Some(notepad), "the focus stays on the workspace Telegram left");
    assert_eq!(h.foreground, Some(notepad));
    h.assert_consistent();
}

#[test]
fn p13v4_ok_enforced_move_out_of_view_focuses_the_neighbour() {
    p13v4_out_of_view_with_a_neighbour(None);
}

#[test]
fn p13v4_ok_enforced_join_out_of_view_focuses_the_neighbour() {
    p13v4_out_of_view_with_a_neighbour(Some("chat"));
}

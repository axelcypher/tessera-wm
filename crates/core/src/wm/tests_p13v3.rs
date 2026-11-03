// Tests of the review of phase 13, attempt 3 (`docs/reviews/phase-13-attempt-3.md`), adopted from
// `review-tests/phase-13-attempt-3.rs` (included at the end of `tests.rs`, after `tests_p13v2.rs`,
// whose helpers they use).
//
// Change against the reviewer's version: the two `p13v3_obs_*` tests that printed where the focus
// goes when an enforced rule moves the focused window out of view now check it (P13v3-N1: the
// focus stays on the workspace the window leaves, as with `send-to-workspace`); they are named
// after that.

fn p13v3_maximize(h: &mut Harness, w: WindowId, monitor_rect: Rect) {
    {
        let o = h.os.get_mut(&w).unwrap();
        o.info.flags.maximized = true;
        o.info.rect = monitor_rect;
    }
    let info = h.info(w);
    h.event(Event::WindowStateChanged(info));
    h.flush();
}

/// The front window of the target stack (Discord on "side") is natively maximized: Telegram, the
/// focused window, joins in front of it, is shown at the size of the tile (not maximized), keeps
/// the focus, and Discord is hidden behind it.
#[test]
fn p13v3_ok_enforced_join_in_front_of_a_maximized_window() {
    let (mut h, discord, telegram) = p13v2_two_monitors(Some("chat"));
    p13v3_maximize(&mut h, discord, Rect::new(1000, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[1].workspaces[0].maximized, Some(discord));
    h.click(telegram);
    h.flush();
    p13v2_call(&mut h, telegram);
    assert_eq!(containers(&h, 1, 0), [vec![discord, telegram]]);
    assert!(h.os_visible(telegram) && !h.os_visible(discord));
    assert!(!h.os[&telegram].info.flags.maximized);
    assert_eq!(h.focused(), Some(telegram));
    assert_eq!(h.foreground, Some(telegram));
    eprintln!(
        "marker on side: {:?}; telegram rect {:?}",
        h.wm.monitors()[1].workspaces[0].maximized,
        h.rect(telegram)
    );
    h.assert_consistent();
}

/// Telegram itself is natively maximized on "main" when the call starts: it leaves the maximized
/// state on the way (it would stay maximized at the size of its tile otherwise), comes to the
/// front of Discord's stack and keeps the focus.
#[test]
fn p13v3_ok_enforced_join_of_a_maximized_focused_window() {
    let (mut h, discord, telegram) = p13v2_two_monitors(Some("chat"));
    p13v3_maximize(&mut h, telegram, Rect::new(0, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(telegram));
    p13v2_call(&mut h, telegram);
    assert_eq!(containers(&h, 1, 0), [vec![discord, telegram]]);
    assert!(h.os_visible(telegram) && !h.os_visible(discord));
    assert!(!h.os[&telegram].info.flags.maximized, "left the maximized state");
    assert_eq!(h.focused(), Some(telegram));
    assert_eq!(h.foreground, Some(telegram));
    h.assert_consistent();
}

/// The target workspace is not in view ("side" shows another workspace): the focused window
/// joins behind the window in front as before, and the focus stays on the workspace it leaves
/// (P13v3-N1: the core asked for no focus, and the foreground was left to Windows).
#[test]
fn p13v3_enforced_join_into_a_stack_out_of_view_moves_the_focus() {
    p13v3_out_of_view(Some("chat"));
}

/// The same without a group (a tile of its own on the workspace out of view).
#[test]
fn p13v3_enforced_move_out_of_view_without_a_group_moves_the_focus() {
    p13v3_out_of_view(None);
}

fn p13v3_out_of_view(group: Option<&str>) {
    let mut s = p13v2_two_monitor_settings(group);
    s.monitors[1].workspaces.push(WorkspaceSettings::named("other"));
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("focus-monitor 1").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    h.cmd("focus-monitor 0").unwrap();
    h.click(telegram);
    h.flush();
    assert_eq!(h.focused(), Some(telegram));
    p13v2_call(&mut h, telegram);
    eprintln!(
        "out of view (group {group:?}): containers {:?}; discord {discord:?}, telegram {telegram:?} visible {}; \
         focused {:?}; foreground {:?}",
        containers(&h, 1, 0),
        h.os_visible(telegram),
        h.focused(),
        h.foreground
    );
    if group.is_some() {
        assert_eq!(containers(&h, 1, 0), [vec![telegram, discord]], "behind the window in front");
    }
    assert!(!h.os_visible(telegram), "out of view");
    assert_ne!(h.focused(), Some(telegram));
    assert_ne!(h.foreground, Some(telegram), "the focus stays on the workspace the window left");
    h.assert_consistent();
}

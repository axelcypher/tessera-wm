// Tests of the review of phase 13, attempt 2 (`docs/reviews/phase-13-attempt-2.md`), adopted from
// `review-tests/phase-13-attempt-2.rs` (included at the end of `tests.rs`, after `tests_stack.rs`,
// whose helpers they use).
//
// Changes against the reviewer's version:
// * `p13v2_bug_enforced_join_hides_the_focused_window` is now
//   `p13v2_enforced_join_keeps_the_focused_window_in_front` (P13v2-N1): the focused window that
//   an enforced rule moves into a stack in view comes to the front and keeps the focus, so the
//   expected stack is `[discord, telegram]` with Telegram in front.
// * `p13v2_bug_reload_restacks_after_a_restart` is now
//   `p13v2_reload_after_a_restart_does_not_restack` (P1v8-N4).
// * `p13v2_obs_a_group_stack_survives_toggle_tiling_without_a_stackbar` describes the documented
//   behaviour (P13v2-N2: stacks made before tiling was switched off stay, without stackbars).

/// Two monitors: "main" on A, "side" on B. Discord is placed on "side", Telegram on "main"; a
/// call in Telegram (title) brings it to "side" for good (`enforce = "always"`).
fn p13v2_two_monitor_settings(telegram_group: Option<&str>) -> WmSettings {
    let mut s = settings();
    s.monitors = vec![
        MonitorSettings { workspaces: vec![WorkspaceSettings::named("main")], ..MonitorSettings::default() },
        MonitorSettings { workspaces: vec![WorkspaceSettings::named("side")], ..MonitorSettings::default() },
    ];
    let side = || Some(WorkspaceRef::Name("side".into()));
    let mut telegram = Rule {
        exe: Some(Matcher::Equals("Telegram.exe".into())),
        workspace: Some(WorkspaceRef::Name("main".into())),
        ..Rule::default()
    };
    telegram.stack = telegram_group.map(str::to_owned);
    s.rules = vec![
        Rule { workspace: side(), ..stack_rule("Discord.exe", "chat") },
        telegram.clone(),
        Rule {
            title: Some(Matcher::Pattern(crate::rules::Pattern { contains: Some("call".into()), ..Default::default() })),
            workspace: side(),
            enforce: crate::rules::Enforce::Always,
            ..telegram
        },
    ];
    s
}

fn p13v2_two_monitors(telegram_group: Option<&str>) -> (Harness, WindowId, WindowId) {
    let mut h =
        Harness::new(p13v2_two_monitor_settings(telegram_group), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.click(telegram);
    h.flush();
    assert_eq!(h.workspace_of(discord), Some((1, 0)));
    assert_eq!(h.workspace_of(telegram), Some((0, 0)));
    assert_eq!(h.focused(), Some(telegram));
    assert_eq!(h.foreground, Some(telegram));
    (h, discord, telegram)
}

fn p13v2_call(h: &mut Harness, telegram: WindowId) {
    h.os.get_mut(&telegram).unwrap().info.title = "Telegram call".into();
    let info = h.info(telegram);
    h.event(Event::WindowTitleChanged(info));
    h.flush();
}

/// Without a group: the enforced move gives Telegram a tile of its own on the visible "side";
/// it stays visible and keeps the foreground.
#[test]
fn p13v2_ok_enforced_move_without_a_group_keeps_the_foreground_visible() {
    let (mut h, discord, telegram) = p13v2_two_monitors(None);
    p13v2_call(&mut h, telegram);
    assert_eq!(containers(&h, 1, 0), [vec![discord], vec![telegram]]);
    assert!(h.os_visible(telegram), "visible in its own tile");
    assert_eq!(h.foreground, Some(telegram));
    h.assert_consistent();
}

/// P13v2-N1: with a group, the enforced move put the focused window behind Discord (P13-N1 fix:
/// "behind the window in front"): the window the user was working in was hidden and the
/// foreground was left to Windows. Now the window the user works in comes to the front of the
/// stack in view and keeps the focus.
#[test]
fn p13v2_enforced_join_keeps_the_focused_window_in_front() {
    let (mut h, discord, telegram) = p13v2_two_monitors(Some("chat"));
    p13v2_call(&mut h, telegram);
    assert_eq!(containers(&h, 1, 0), [vec![discord, telegram]], "joins Discord's stack, in front");
    eprintln!(
        "telegram visible: {}, discord visible: {}, focused: {:?}, foreground: {:?}",
        h.os_visible(telegram),
        h.os_visible(discord),
        h.focused(),
        h.foreground
    );
    h.assert_consistent();
    assert!(
        h.foreground.is_some_and(|f| h.os_visible(f)),
        "the foreground window ({:?}) was hidden and nothing else was activated",
        h.foreground
    );
}

/// P13-M1 as fixed: on a workspace without tiling a new window of the group gets a tile.
#[test]
fn p13v2_ok_no_join_on_a_workspace_without_tiling() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    h.cmd("toggle-tiling").unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram]]);
    h.flush();
    assert!(h.os_visible(discord) && h.os_visible(telegram));
    h.assert_consistent();
}

/// P13v2-N2 (rest of P13-M1): a group stack that exists when tiling is switched off stays a
/// stack. The window behind the front one stays hidden and has no stackbar, the case P13-M1
/// was about. The documentation says "On a workspace without tiling nothing is stacked". (The
/// same holds for stacks the user made; that part is older than stack groups.)
#[test]
fn p13v2_obs_a_group_stack_survives_toggle_tiling_without_a_stackbar() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    h.cmd("toggle-tiling").unwrap();
    h.flush();
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]], "still one stack");
    assert!(h.os_visible(telegram) && !h.os_visible(discord), "Discord stays hidden");
    assert!(h.wm.stackbars().is_empty(), "no stackbar on a workspace without tiling");
    h.assert_consistent();
}

/// Found by the stack property test (8 × 300 000 cases, `hide`, twice): no groups, but
/// `new_window = append`. After a restart and a `TimeJump`, a reload changes which windows share
/// a stack, although the documentation lists a reload among the things that do not place a
/// window. Commands: 36 `move-workspace-to-monitor 1`, 55 `new-workspace`.
#[test]
fn p13v2_reload_after_a_restart_does_not_restack() {
    assert_eq!([COMMANDS[36], COMMANDS[55]], ["move-workspace-to-monitor 1", "new-workspace"]);
    let ops = [
        StackOp::Base(Op::SpawnBatched(0)),
        StackOp::Base(Op::Cmd(36)),
        StackOp::Base(Op::Monitors(0)),
        StackOp::Base(Op::SpawnBatched(11)),
        StackOp::Restart,
        StackOp::Base(Op::Cmd(55)),
        StackOp::Base(Op::TimeJump),
        StackOp::Reload,
    ];
    run_stack_ops(HidingBehaviour::Hide, &[None; 12], true, &ops);
}

/// `8144c6c`, the case left out: with minimize-hiding, Tessera minimizes a window (workspace
/// switch) and its echo is still pending; the user restores the window from the taskbar, and
/// its application hides it (closes it to the tray). Then Tessera restarts. Printed for the
/// report: whether the old instance still lists the window as hidden by Tessera (recovery
/// list), and what the new instance does with it.
#[test]
fn p13v2_obs_restart_after_restore_and_app_hide_with_pending_echoes() {
    for delayed in [false, true] {
        let s = property_settings(HidingBehaviour::Minimize);
        let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
        let a = h.spawn(1, "app0.exe");
        let _b = h.spawn(2, "app1.exe");
        h.immediate = !delayed;
        h.cmd("focus-workspace 1").unwrap();
        h.settle();
        let minimized = h.os[&a].minimized;
        if minimized && h.os[&a].visible {
            h.user_restore(a);
        }
        h.app_hide(a);
        let listed_before_flush = h.wm.hidden_windows().any(|w| w == a);
        h.flush();
        let listed = h.wm.hidden_windows().any(|w| w == a);
        let managed = h.wm.is_managed(a);
        stack_restart(&mut h, &s);
        eprintln!(
            "delayed={delayed}: minimized by Tessera {minimized}; listed as hidden before the flush {listed_before_flush}, \
             after {listed}; managed before the restart {managed}; after the restart: managed {}, visible {}, \
             minimized {}, app_hidden {}",
            h.wm.is_managed(a),
            h.os[&a].visible,
            h.os[&a].minimized,
            h.app_hidden.contains(&a)
        );
        h.assert_no_lost_windows();
        h.assert_user_intent();
        h.assert_consistent();
    }
}

// Stack groups of window rules (`stack = "chat"`).
//
// Included by tests.rs (the tests use its private Harness). Run them with
// `cargo test -p tessera-core stack_group`; the property tests with
// `PROPTEST_CASES=100000 cargo test --release -p tessera-core stack_group_random_sessions`.

fn stack_rule(exe: &str, group: &str) -> Rule {
    Rule { exe: Some(Matcher::Equals(exe.into())), stack: Some(group.into()), ..Rule::default() }
}

/// The example of the documentation: Discord and Telegram share a stack, Spotify gets a stack of
/// its own on "music".
fn stack_settings() -> WmSettings {
    let mut s = settings();
    s.monitors = vec![MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("main"), WorkspaceSettings::named("music")],
        ..MonitorSettings::default()
    }];
    s.rules = vec![
        stack_rule("Discord.exe", "chat"),
        stack_rule("Telegram.exe", "chat"),
        Rule { workspace: Some(WorkspaceRef::Name("music".into())), ..stack_rule("Spotify.exe", "media") },
        Rule { workspace: Some(WorkspaceRef::Name("music".into())), ..stack_rule("Player.exe", "media") },
    ];
    s
}

fn container_of(h: &Harness, id: WindowId) -> Option<(usize, usize, usize)> {
    match h.wm.locate(id) {
        Some(Location::Tiled { monitor, workspace, container, .. }) => Some((monitor, workspace, container)),
        _ => None,
    }
}

fn containers(h: &Harness, mi: usize, wi: usize) -> Vec<Vec<WindowId>> {
    h.wm.monitors()[mi].workspaces[wi].containers().iter().map(|c| c.windows().to_vec()).collect()
}

#[test]
fn stack_group_windows_share_a_stack() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let editor = h.spawn(1, "editor.exe");
    let discord = h.spawn(2, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor], vec![discord]], "the first window of a group gets a tile");
    let telegram = h.spawn(3, "telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor], vec![discord, telegram]], "joins the group's stack");
    assert_eq!(h.focused(), Some(telegram), "on top of the stack and focused, like new_window = append");
    assert!(h.os_visible(telegram) && !h.os_visible(discord));
    let spotify = h.spawn(4, "Spotify.exe");
    assert_eq!(containers(&h, 0, 1), [vec![spotify]], "another group: a stack of its own");
    let player = h.spawn(5, "Player.exe");
    assert_eq!(containers(&h, 0, 1), [vec![spotify, player]]);
    // Windows without a group behave as before.
    let other = h.spawn(6, "other.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor], vec![discord, telegram], vec![other]]);
    assert_eq!(h.wm.stack_group_of(telegram), Some("chat"));
    assert_eq!(h.wm.stack_group_of(other), None);
    h.assert_consistent();
}

#[test]
fn stack_group_goes_before_new_window_and_slot() {
    let mut s = stack_settings();
    s.general.new_window = crate::settings::NewWindowBehaviour::Append;
    s.rules[1].slot = Some(0);
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let editor = h.spawn(1, "editor.exe");
    // No stack of the group yet: a tile of its own, also with new_window = append.
    let discord = h.spawn(2, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor], vec![discord]]);
    // The group's stack exists: the slot is ignored.
    let telegram = h.spawn(3, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor], vec![discord, telegram]]);
    // Windows without a group follow new_window = append.
    h.click(editor);
    let other = h.spawn(4, "other.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor, other], vec![discord, telegram]]);
    h.assert_consistent();
}

#[test]
fn stack_group_slot_applies_without_a_stack() {
    let mut s = stack_settings();
    s.rules[0].slot = Some(0);
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let editor = h.spawn(1, "editor.exe");
    let discord = h.spawn(2, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![editor]], "slot 0 places the first window of the group");
}

#[test]
fn stack_group_joins_the_most_recently_focused_stack() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    // The user takes Telegram out of the stack: two stacks of the group.
    h.cmd("unstack").unwrap();
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram]], "the user's choice is kept");
    let editor = h.spawn(3, "editor.exe");
    h.click(discord);
    h.click(editor);
    let third = h.spawn(4, "Discord.exe");
    assert_eq!(container_of(&h, third), container_of(&h, discord), "Discord was focused last");
    h.click(telegram);
    h.click(editor);
    let fourth = h.spawn(5, "Telegram.exe");
    assert_eq!(container_of(&h, fourth), container_of(&h, telegram), "now Telegram was focused last");
    assert_eq!(containers(&h, 0, 0), [vec![discord, third], vec![telegram, fourth], vec![editor]]);
    h.assert_consistent();
}

#[test]
fn stack_groups_apply_per_workspace() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    h.cmd("focus-workspace 1").unwrap();
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 1), [vec![telegram]], "the stack on another workspace does not count");
    assert_eq!(containers(&h, 0, 0), [vec![discord]]);
}

#[test]
fn group_names_ignore_case_and_spaces() {
    let mut s = stack_settings();
    s.rules[1].stack = Some(" CHAT ".into());
    // A blank group name is ignored (the validation warns about it).
    s.rules.push(stack_rule("blank.exe", "  "));
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    let blank = h.spawn(3, "blank.exe");
    assert_eq!(h.wm.stack_group_of(blank), None);
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![blank]]);
}

/// P13-N2: like workspace names, group names ignore the case of ASCII letters only (as the
/// documentation says): "ärzte" and "ÄRZTE" are different groups, "Ärzte" and "ÄRZTE" the same.
#[test]
fn group_names_ignore_the_case_of_ascii_letters_only() {
    let mut s = stack_settings();
    s.rules[0].stack = Some("ärzte".into());
    s.rules[1].stack = Some("ÄRZTE".into());
    s.rules.push(stack_rule("other.exe", "Ärzte"));
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram]]);
    let other = h.spawn(3, "other.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram, other]]);
}

#[test]
fn floating_and_sticky_windows_do_not_stack() {
    let mut s = stack_settings();
    s.rules.push(Rule { action: Some(RuleAction::Float), ..stack_rule("floaty.exe", "chat") });
    s.rules.push(Rule { sticky: Some(true), ..stack_rule("pinned.exe", "chat") });
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let floaty = h.spawn(1, "floaty.exe");
    assert!(matches!(h.wm.locate(floaty), Some(Location::Floating { .. })));
    let pinned = h.spawn(2, "pinned.exe");
    assert!(matches!(h.wm.locate(pinned), Some(Location::Sticky(_))));
    // The floating and sticky windows of the group are no stack to join.
    let discord = h.spawn(3, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord]]);
    // A window of the group that the user floats is no stack either.
    h.click(discord);
    h.cmd("toggle-float").unwrap();
    let telegram = h.spawn(4, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![telegram]]);
    h.assert_consistent();
}

#[test]
fn stack_groups_do_not_restack_on_their_own() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    let before = containers(&h, 0, 0);
    assert_eq!(before, [vec![discord], vec![telegram]]);
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    h.cmd("retile").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    h.cmd("focus-workspace 0").unwrap();
    assert_eq!(containers(&h, 0, 0), before, "reload, retile and workspace switches keep the user's arrangement");
}

#[test]
fn an_enforced_rule_brings_the_window_into_the_group_stack() {
    let mut s = stack_settings();
    s.rules.push(Rule {
        title: Some(Matcher::Pattern(crate::rules::Pattern { contains: Some("call".into()), ..Default::default() })),
        workspace: Some(WorkspaceRef::Name("music".into())),
        enforce: crate::rules::Enforce::Always,
        ..stack_rule("Telegram.exe", "media")
    });
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    h.cmd("focus-workspace 1").unwrap();
    let spotify = h.spawn(3, "Spotify.exe");
    h.cmd("focus-workspace 0").unwrap();
    h.os.get_mut(&telegram).unwrap().info.title = "Telegram call".into();
    let info = h.info(telegram);
    h.event(Event::WindowTitleChanged(info));
    assert_eq!(h.wm.stack_group_of(telegram), Some("media"), "the later rule sets the group");
    assert_eq!(containers(&h, 0, 1), [vec![telegram, spotify]], "joins the media stack on music, behind Spotify");
    assert_eq!(h.wm.monitors()[0].workspaces[1].containers()[0].focused_window(), spotify);
    assert_eq!(containers(&h, 0, 0), [vec![discord]]);
    h.assert_consistent();
}

/// P13-N1: an enforced move into the focused stack of the visible workspace changes neither the
/// window shown nor the focus: the window joins behind the window in front.
#[test]
fn an_enforced_join_into_the_focused_stack_keeps_the_focus() {
    let mut s = stack_settings();
    s.rules[1].workspace = Some(WorkspaceRef::Name("music".into()));
    s.rules.push(Rule {
        title: Some(Matcher::Pattern(crate::rules::Pattern { contains: Some("call".into()), ..Default::default() })),
        workspace: Some(WorkspaceRef::Name("main".into())),
        enforce: crate::rules::Enforce::Always,
        ..stack_rule("Telegram.exe", "chat")
    });
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(h.workspace_of(telegram), Some((0, 1)));
    h.click(discord);
    assert_eq!(h.focused(), Some(discord));
    h.os.get_mut(&telegram).unwrap().info.title = "Telegram call".into();
    let info = h.info(telegram);
    h.event(Event::WindowTitleChanged(info));
    h.flush();
    assert_eq!(containers(&h, 0, 0), [vec![telegram, discord]]);
    assert!(h.os_visible(discord) && !h.os_visible(telegram), "Discord stays in front");
    assert_eq!(h.focused(), Some(discord));
    assert_eq!(h.foreground, Some(discord), "the foreground window is not hidden");
    h.assert_consistent();
    // The stack works as usual.
    h.cmd("cycle-stack previous").unwrap();
    h.flush();
    assert!(h.os_visible(telegram) && !h.os_visible(discord));
    h.assert_consistent();
}

/// P13-M1: on a workspace without tiling (no stackbars) windows of a group do not stack, and
/// neither do new windows with `new_window = "append"`.
#[test]
fn no_stacking_on_a_workspace_without_tiling() {
    let mut s = stack_settings();
    s.general.new_window = crate::settings::NewWindowBehaviour::Append;
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    h.cmd("toggle-tiling").unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    let other = h.spawn(3, "other.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram], vec![other]]);
    h.flush();
    assert!(h.os_visible(discord) && h.os_visible(telegram) && h.os_visible(other), "every window stays reachable");
    h.assert_consistent();
    // With tiling back on, the next window of the group joins one of the stacks again.
    h.cmd("toggle-tiling").unwrap();
    let third = h.spawn(4, "Discord.exe");
    let joined = container_of(&h, third);
    assert!(joined == container_of(&h, discord) || joined == container_of(&h, telegram), "{:?}", containers(&h, 0, 0));
    h.assert_consistent();
}

/// P13-M1: an enforced move to a workspace without tiling does not stack either.
#[test]
fn an_enforced_move_to_a_workspace_without_tiling_creates_a_tile() {
    let mut s = stack_settings();
    s.rules.push(Rule {
        title: Some(Matcher::Pattern(crate::rules::Pattern { contains: Some("call".into()), ..Default::default() })),
        workspace: Some(WorkspaceRef::Name("music".into())),
        enforce: crate::rules::Enforce::Always,
        ..stack_rule("Telegram.exe", "media")
    });
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let telegram = h.spawn(1, "Telegram.exe");
    h.cmd("focus-workspace 1").unwrap();
    let spotify = h.spawn(2, "Spotify.exe");
    h.cmd("toggle-tiling").unwrap();
    h.cmd("focus-workspace 0").unwrap();
    h.os.get_mut(&telegram).unwrap().info.title = "Telegram call".into();
    let info = h.info(telegram);
    h.event(Event::WindowTitleChanged(info));
    assert_eq!(containers(&h, 0, 1), [vec![spotify], vec![telegram]]);
    h.assert_consistent();
}

#[test]
fn an_enforced_rule_without_a_group_stack_creates_a_tile() {
    let mut s = stack_settings();
    s.rules.push(Rule {
        workspace: Some(WorkspaceRef::Name("music".into())),
        enforce: crate::rules::Enforce::Always,
        ..stack_rule("Telegram.exe", "chat")
    });
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let telegram = h.spawn(1, "Telegram.exe");
    assert_eq!(containers(&h, 0, 1), [vec![telegram]]);
    // The user moves it away; the next show brings it back (enforce = "always").
    h.cmd("focus-workspace 1").unwrap();
    h.click(telegram);
    h.cmd("move-to-workspace 0").unwrap();
    assert_eq!(h.workspace_of(telegram), Some((0, 0)));
    let discord = h.spawn(2, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![telegram, discord]], "joins Telegram's stack on main");
    h.app_hide(telegram);
    h.os.get_mut(&telegram).unwrap().visible = true;
    h.app_hidden.remove(&telegram);
    h.notify(Echo::Shown(telegram));
    assert_eq!(h.workspace_of(telegram), Some((0, 1)));
    assert_eq!(containers(&h, 0, 1), [vec![telegram]]);
}

#[test]
fn restored_session_keeps_group_stacks() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    let editor = h.spawn(3, "editor.exe");
    h.flush();
    let session = h.wm.session();
    let alive: BTreeMap<WindowId, WindowInfo> = session.window_ids().into_iter().map(|id| (id, h.info(id))).collect();
    let mut wm = WindowManager::new(stack_settings()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![editor]]);
    assert_eq!(h.wm.stack_group_of(discord), Some("chat"), "the group comes from the rules again");
    let third = h.spawn(4, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram, third], vec![editor]]);
    h.assert_consistent();
}

#[test]
fn monitor_round_trip_keeps_group_stacks() {
    let mut s = stack_settings();
    s.monitors.push(MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("side")],
        ..MonitorSettings::default()
    });
    let mut h = Harness::dual();
    h.wm.update_settings(s, h.now).unwrap();
    h.cmd("focus-monitor 1").unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 1, 0), [vec![discord, telegram]]);
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    assert_eq!(container_of(&h, discord).map(|c| (c.0, c.1)), Some((0, 0)));
    assert_eq!(container_of(&h, discord), container_of(&h, telegram), "the stack moves as a whole");
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    assert_eq!(containers(&h, 1, 0), [vec![discord, telegram]], "the blueprint keeps the stack");
    h.cmd("focus-monitor 1").unwrap();
    let third = h.spawn(3, "Telegram.exe");
    assert_eq!(containers(&h, 1, 0), [vec![discord, telegram, third]]);
    h.assert_consistent();
}

#[test]
fn stack_rules_imply_management() {
    use crate::rules::RuleSet;
    let rule = stack_rule("zoom.exe", "chat");
    assert!(rule.implies_management() && rule.wants_management());
    assert!(!stack_rule("zoom.exe", " ").implies_management(), "a blank group sets nothing");
    // A rule of yours with a group lifts a community `ignore` of the application.
    let community =
        [Rule { exe: Some(Matcher::Equals("Zoom.exe".into())), action: Some(RuleAction::Ignore), ..Rule::default() }];
    let set = RuleSet::compile_layered(&community, std::slice::from_ref(&rule)).unwrap();
    let info = WindowInfo { exe: "Zoom.exe".into(), ..WindowInfo::default() };
    let outcome = set.evaluate(&info);
    assert_eq!(outcome.action, None, "the ignore is lifted");
    assert_eq!(outcome.stack.as_deref(), Some("chat"));
    // The last rule that sets a group wins, as for every attribute; blank groups set nothing.
    let set = RuleSet::compile(&[rule, stack_rule("zoom.exe", "meetings"), stack_rule("zoom.exe", "")]).unwrap();
    assert_eq!(set.evaluate(&info).stack.as_deref(), Some("meetings"));
    // A policy rule appended after the user's rules wins the same way.
    let user = [stack_rule("zoom.exe", "chat")];
    let policy = [stack_rule("zoom.exe", "policy")];
    let all: Vec<Rule> = user.iter().chain(&policy).cloned().collect();
    assert_eq!(RuleSet::compile(&all).unwrap().evaluate(&info).stack.as_deref(), Some("policy"));
}

#[test]
fn a_placed_window_with_a_group_lifts_a_community_ignore() {
    let mut s = stack_settings();
    s.rules.push(stack_rule("Zoom.exe", "chat"));
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    h.wm.set_community_rules(&[Rule {
        exe: Some(Matcher::Equals("zoom.exe".into())),
        action: Some(RuleAction::Ignore),
        ..Rule::default()
    }])
    .unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let zoom = h.spawn(2, "Zoom.exe");
    assert!(h.wm.is_managed(zoom));
    assert_eq!(containers(&h, 0, 0), [vec![discord, zoom]]);
}

// Scenarios of the review of phase 13 (attempt 1), taken over as regression tests.

/// Monocle: the group's stack is not the focused container; the new window joins it, the stack
/// comes into view and the window has the focus.
#[test]
fn stack_group_join_in_monocle_brings_the_stack_into_view() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let editor = h.spawn(2, "editor.exe");
    h.cmd("toggle-monocle").unwrap();
    h.click(editor);
    assert!(!h.os_visible(discord));
    let telegram = h.spawn(3, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![editor]]);
    assert_eq!(h.focused(), Some(telegram));
    assert!(h.os_visible(telegram) && !h.os_visible(discord) && !h.os_visible(editor));
    h.assert_consistent();
}

/// Scrolling layout: the group's stack is out of the viewport; joining scrolls to it.
#[test]
fn stack_group_join_in_scrolling_scrolls_the_stack_into_view() {
    let mut s = stack_settings();
    s.layout.scrolling_columns = 2;
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    h.cmd("change-layout scrolling").unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let a = h.spawn(2, "a.exe");
    let b = h.spawn(3, "b.exe");
    let c = h.spawn(4, "c.exe");
    assert!(!h.os_visible(discord), "discord scrolled out of view");
    let telegram = h.spawn(5, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![a], vec![b], vec![c]]);
    assert!(h.os_visible(telegram), "the joined stack is scrolled into view");
    assert_eq!(h.focused(), Some(telegram));
    h.assert_consistent();
}

/// Native maximization: the front window of the group's stack is natively maximized; the new
/// window joins the stack, the maximized one is hidden and comes back maximized.
#[test]
fn stack_group_join_a_stack_whose_front_window_is_maximized() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let editor = h.spawn(2, "editor.exe");
    h.click(discord);
    {
        let o = h.os.get_mut(&discord).unwrap();
        o.info.flags.maximized = true;
        o.info.rect = Rect::new(0, 0, 1000, 800);
    }
    let info = h.info(discord);
    h.event(Event::WindowStateChanged(info));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(discord));
    let telegram = h.spawn(3, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![editor]]);
    assert!(h.os_visible(telegram) && !h.os_visible(discord));
    assert!(!h.os[&telegram].info.flags.maximized);
    h.assert_consistent();
    h.cmd("cycle-stack next").unwrap();
    h.flush();
    assert!(h.os_visible(discord) && !h.os_visible(telegram));
    h.assert_consistent();
}

/// Fullscreen: the front window of the group's stack is fullscreen (a video in Discord); a new
/// Telegram window joins and covers it (the same as with `new_window = "append"`).
#[test]
fn stack_group_join_a_stack_whose_front_window_is_fullscreen() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    h.toggle_fullscreen(discord);
    assert!(h.os[&discord].info.flags.fullscreen);
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    assert!(h.os_visible(telegram) && !h.os_visible(discord), "the fullscreen window is hidden in the stack");
    h.assert_consistent();
}

/// A hidden workspace on another monitor: the window joins the stack there.
#[test]
fn stack_group_join_on_a_hidden_workspace_of_another_monitor() {
    let mut s = stack_settings();
    s.monitors.push(MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("side"), WorkspaceSettings::named("chat")],
        ..MonitorSettings::default()
    });
    for r in &mut s.rules[0..2] {
        r.workspace = Some(WorkspaceRef::Name("chat".into()));
    }
    let mut h = Harness::dual();
    h.wm.update_settings(s, h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    assert_eq!(h.workspace_of(discord), Some((1, 1)));
    assert!(!h.os_visible(discord));
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 1, 1), [vec![discord, telegram]]);
    assert!(!h.os_visible(telegram) && !h.os_visible(discord));
    h.cmd("focus-monitor 1").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    h.flush();
    assert!(h.os_visible(telegram) && !h.os_visible(discord), "telegram is on top of the stack");
    h.assert_consistent();
}

/// Virtual desktops: a window of the group that is parked (on another virtual desktop) is no
/// stack to join; when it comes back it returns to its own spot (two stacks of the group).
#[test]
fn a_parked_group_window_returns_to_its_own_spot() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let editor = h.spawn(2, "editor.exe");
    h.os.get_mut(&discord).unwrap().info.flags.cloaked = true;
    let info = h.info(discord);
    h.event(Event::WindowHidden(info));
    assert!(h.wm.locate(discord).is_none(), "parked: out of the layout");
    let telegram = h.spawn(3, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![editor], vec![telegram]]);
    h.os.get_mut(&discord).unwrap().info.flags.cloaked = false;
    let info = h.info(discord);
    h.event(Event::WindowShown(info));
    let cs = containers(&h, 0, 0);
    assert!(cs.contains(&vec![discord]), "back in a tile of its own: {cs:?}");
    h.assert_consistent();
}

/// Virtual desktops: a stack of the group survives a round trip unchanged.
#[test]
fn a_group_stack_survives_a_virtual_desktop_round_trip() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let editor = h.spawn(2, "editor.exe");
    let telegram = h.spawn(3, "Telegram.exe");
    h.click(editor);
    let before = arrangement(&h);
    rv3_virtual_desktop_round_trip(&mut h);
    assert_eq!(arrangement(&h), before);
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![editor]]);
    h.assert_consistent();
}

/// After a restart the focus history is gone: with two stacks of the group the new window joins
/// the stack of the focused container of the workspace.
#[test]
fn after_a_restart_the_focused_container_decides() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    let editor = h.spawn(3, "editor.exe");
    h.click(discord);
    let s = stack_settings();
    stack_restart(&mut h, &s);
    let third = h.spawn(4, "Telegram.exe");
    assert_eq!(container_of(&h, third), container_of(&h, discord));
    assert_ne!(container_of(&h, third), container_of(&h, telegram));
    assert_ne!(container_of(&h, third), container_of(&h, editor));
    h.assert_consistent();
}

/// `toggle-float` and back is no placement: the window gets a tile of its own.
#[test]
fn toggle_float_back_does_not_stack() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    h.cmd("toggle-float").unwrap();
    h.cmd("toggle-float").unwrap();
    let cs = containers(&h, 0, 0);
    assert!(cs.contains(&vec![telegram]) && cs.contains(&vec![discord]), "{cs:?}");
}

/// With `window_hiding = "hide"`, a window that its application hides (closes to the tray) is
/// released; shown again, it is managed anew and joins the group's stack again, also after the
/// user took it out of the stack.
#[test]
fn an_application_hide_and_show_stacks_again() {
    let mut h = Harness::single();
    assert_eq!(h.hiding, HidingBehaviour::Hide);
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram]]);
    h.app_hide(telegram);
    assert!(!h.wm.is_managed(telegram), "released");
    h.os.get_mut(&telegram).unwrap().visible = true;
    h.app_hidden.remove(&telegram);
    h.notify(Echo::Shown(telegram));
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    h.assert_consistent();
}

/// Restoring a minimized window is no placement: a window that had a tile of its own returns to
/// its own tile (its group's stack does not take it).
#[test]
fn restoring_a_minimized_window_does_not_stack() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    h.user_minimize(telegram);
    assert_eq!(containers(&h, 0, 0), [vec![discord]]);
    h.user_restore(telegram);
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram]]);
    h.assert_consistent();
}

/// Three windows: `b` and `c` stacked (`c` in front), `a` alone. Returns `(h, a, b, c)`.
fn minimize_stack_harness() -> (Harness, WindowId, WindowId, WindowId) {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings(), h.now).unwrap();
    let b = h.spawn(1, "b.exe");
    let a = h.spawn(2, "a.exe");
    let c = h.spawn(3, "c.exe");
    h.cmd("stack left").unwrap();
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    (h, a, b, c)
}

/// A window minimized out of a stack returns into it, at its place, in front and focused.
#[test]
fn a_minimized_window_returns_into_its_stack() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(b);
    assert_eq!(containers(&h, 0, 0), [vec![c], vec![a]]);
    h.user_restore(b);
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]], "back at its place in the stack");
    assert_eq!(h.focused(), Some(b));
    assert!(h.os_visible(b) && !h.os_visible(c), "in front of the stack");
    h.assert_consistent();
}

/// The stack was moved to another workspace while the window was minimized: the window follows
/// it.
#[test]
fn a_minimized_window_follows_its_moved_stack() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.click(b);
    h.cmd("send-to-workspace 1").unwrap();
    assert_eq!(containers(&h, 0, 1), [vec![b]]);
    h.user_restore(c);
    assert_eq!(containers(&h, 0, 0), [vec![a]]);
    assert_eq!(containers(&h, 0, 1), [vec![b, c]], "joins the stack on its new workspace");
    assert_eq!(h.workspace_of(c), Some((0, 1)));
    h.assert_consistent();
}

/// Without a former stack mate (closed meanwhile), or with the stack only on a workspace without
/// tiling (no stackbars), the window gets a tile of its own as before.
#[test]
fn a_minimized_window_without_its_stack_gets_a_tile() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.destroy(b);
    h.user_restore(c);
    assert_eq!(containers(&h, 0, 0), [vec![c], vec![a]]);
    h.assert_consistent();

    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(c);
    h.cmd("toggle-tiling").unwrap();
    h.user_restore(c);
    assert_eq!(containers(&h, 0, 0), [vec![c], vec![b], vec![a]], "a tile of its own");
    h.assert_consistent();
}

/// The stack is remembered across a restart of Tessera.
#[test]
fn a_minimized_window_returns_into_its_stack_after_a_restart() {
    let (mut h, a, b, c) = minimize_stack_harness();
    h.user_minimize(b);
    h.flush();
    let session = h.wm.session();
    let alive: BTreeMap<WindowId, WindowInfo> = session.window_ids().into_iter().map(|id| (id, h.info(id))).collect();
    let mut wm = WindowManager::new(stack_settings()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    h.settle();
    assert_eq!(containers(&h, 0, 0), [vec![c], vec![a]]);
    h.user_restore(b);
    assert_eq!(containers(&h, 0, 0), [vec![b, c], vec![a]]);
    h.assert_consistent();
}

// --------------------------------------------------------------------------------------------
// Property test: stack groups in random sessions (with the extensions of the review of phase 13:
// native maximization, fullscreen, virtual desktop round trips, delayed echoes, batched spawns,
// reload and restart).
//
// The apps get random groups (some none); app11 has an `enforce = "always"` placement on
// workspace "2". Oracles, on top of the usual ones (invariants, no lost windows, user intent,
// consistency with the OS, maximized windows on their own monitor, a desktop round trip keeps
// the arrangement):
//  * the core stores the group of the rules with every managed window;
//  * a tiled window of a group that Tessera placed on a workspace (a new window, or one an
//    enforced rule brought back) lies in the container of another window of its group there
//    if one was tiled on that workspace before; a window Tessera starts managing then is on
//    top of the stack, and a new window of a group without such a window gets a tile of its
//    own;
//  * an operation that neither places windows nor is a command of the user (reload, native
//    maximize/restore, a desktop round trip) does not change which tiled windows share a
//    container.
// --------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum StackOp {
    Base(Op),
    NativeMaximize(u8),
    NativeRestore(u8),
    Reload,
    Restart,
    DesktopRoundTrip,
}

fn stack_op() -> impl Strategy<Value = StackOp> {
    prop_oneof![
        12 => op().prop_map(StackOp::Base),
        1 => (0u8..12).prop_map(StackOp::NativeMaximize),
        1 => (0u8..12).prop_map(StackOp::NativeRestore),
        1 => Just(StackOp::Reload),
        1 => Just(StackOp::Restart),
        1 => Just(StackOp::DesktopRoundTrip),
    ]
}

/// The group of `app{n}.exe`, as the random configuration assigns it.
fn group_name(g: u8) -> String {
    format!("group{g}")
}

fn stack_property_settings(hiding: HidingBehaviour, groups: &[Option<u8>], append: bool) -> WmSettings {
    let mut s = property_settings(hiding);
    if append {
        s.general.new_window = crate::settings::NewWindowBehaviour::Append;
    }
    for (n, g) in groups.iter().enumerate() {
        if let Some(g) = g {
            s.rules.push(stack_rule(&format!("app{n}.exe"), &group_name(*g)));
        }
    }
    s.rules.push(Rule {
        exe: Some(Matcher::Equals("app11.exe".into())),
        workspace: Some(WorkspaceRef::Name("2".into())),
        enforce: crate::rules::Enforce::Always,
        ..Rule::default()
    });
    s
}

/// The tiled windows per workspace (by identity) with the container they are in.
fn tiled_by_workspace(h: &Harness) -> BTreeMap<WindowId, (u64, Vec<WindowId>)> {
    let mut out = BTreeMap::new();
    for m in h.wm.monitors() {
        for ws in &m.workspaces {
            for c in ws.containers() {
                for w in c.windows() {
                    out.insert(*w, (ws.uid.get(), c.windows().to_vec()));
                }
            }
        }
    }
    out
}

/// A restart of the daemon with session restore, as `rv3_restart` with the given settings.
fn stack_restart(h: &mut Harness, settings: &WmSettings) {
    h.flush();
    // A new daemon process knows nothing of the unmaximize requests the old one deferred.
    h.deferred_unmaximize.clear();
    let session = h.wm.session();
    let alive: BTreeMap<WindowId, WindowInfo> =
        session.window_ids().into_iter().filter(|id| h.os.contains_key(id)).map(|id| (id, h.info(id))).collect();
    let monitors: Vec<MonitorInfo> = h.wm.monitors().iter().map(|m| m.info.clone()).collect();
    // The daemon's recovery list (see `rv3_restart`).
    let tessera_hidden: Vec<WindowId> = h.exec_hidden.iter().copied().collect();
    let released: Vec<WindowId> = h.wm.released_minimized().collect();
    let mut wm = WindowManager::new(settings.clone()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(monitors), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    h.settle();
    let ids: Vec<WindowId> = h.os.keys().copied().collect();
    for id in &ids {
        let o = &h.os[id];
        if o.visible && !o.minimized && !h.wm.is_managed(*id) {
            let info = h.info(*id);
            h.event(Event::WindowShown(info));
        }
    }
    for id in tessera_hidden {
        if let Some(o) = h.os.get(&id)
            && (!o.visible || o.minimized)
            && !h.wm.is_managed(id)
            && !h.user_minimized.contains(&id)
        {
            h.apply(&Effect::Show(id));
            h.settle();
        }
    }
    carry_over_released_minimized(h, &released);
    h.flush();
}

/// The pairs of tiled windows that share a container (for "nothing was restacked").
fn stack_pairs(h: &Harness) -> BTreeSet<(WindowId, WindowId)> {
    let mut out = BTreeSet::new();
    for m in h.wm.monitors() {
        for ws in &m.workspaces {
            for c in ws.containers() {
                for a in c.windows() {
                    for b in c.windows() {
                        if a < b {
                            out.insert((*a, *b));
                        }
                    }
                }
            }
        }
    }
    out
}

/// The front window of the container that holds `id`.
fn front_of(h: &Harness, id: WindowId) -> Option<WindowId> {
    h.wm.monitors()
        .iter()
        .flat_map(|m| m.workspaces.iter())
        .flat_map(|ws| ws.containers().iter())
        .find(|c| c.contains(id))
        .map(crate::model::Container::focused_window)
}

fn run_stack_ops(hiding: HidingBehaviour, groups: &[Option<u8>], append: bool, ops: &[StackOp]) {
    let s = stack_property_settings(hiding, groups, append);
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let group_of = |id: WindowId| -> Option<String> {
        let n = usize::try_from(id.0.checked_sub(1)?).ok()?;
        groups.get(n).copied().flatten().map(group_name)
    };
    for op in ops {
        let before = tiled_by_workspace(&h);
        let pairs_before = stack_pairs(&h);
        let managed_before: BTreeSet<WindowId> = h.wm.managed_windows().collect();
        // Whether the operation may place windows (or is a command of the user).
        let mut placing = true;
        match op {
            StackOp::Base(Op::Delay(immediate)) => {
                if *immediate {
                    h.flush();
                }
                h.immediate = *immediate;
            }
            StackOp::Base(Op::TimeJump) => h.now += 3_000,
            StackOp::Base(Op::SpawnBatched(n)) => rv4_spawn_batched(&mut h, *n),
            StackOp::Base(base) => run_one(&mut h, base),
            StackOp::NativeMaximize(n) => {
                placing = false;
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) && !h.os[&id].info.flags.maximized && !h.os[&id].info.flags.fullscreen {
                    report_state_before_user_change(&mut h, id);
                    let r = h.rect(id);
                    let m = rv3_monitor_rect_of(&h, &r)
                        .or_else(|| h.wm.monitors().first().map(|m| m.info.rect))
                        .unwrap_or(r);
                    let o = h.os.get_mut(&id).unwrap();
                    o.info.flags.maximized = true;
                    o.info.rect = m;
                    let info = h.info(id);
                    h.event(Event::WindowStateChanged(info));
                }
            }
            StackOp::NativeRestore(n) => {
                placing = false;
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) && h.os[&id].info.flags.maximized {
                    report_state_before_user_change(&mut h, id);
                    h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                    let info = h.info(id);
                    h.event(Event::WindowStateChanged(info));
                }
            }
            StackOp::Reload => {
                placing = false;
                h.tick();
                h.wm.update_settings(s.clone(), h.now).unwrap();
                h.settle();
            }
            StackOp::Restart => stack_restart(&mut h, &s),
            StackOp::DesktopRoundTrip => {
                if h.immediate && !h.wm.is_paused() && h.wm.app_hidden.is_empty() {
                    placing = false;
                    let arr = arrangement(&h);
                    rv3_virtual_desktop_round_trip(&mut h);
                    assert_eq!(arrangement(&h), arr, "a virtual desktop round trip changed the arrangement");
                } else {
                    rv3_virtual_desktop_round_trip(&mut h);
                }
            }
        }
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        // The core stores the group of the rules with every managed window.
        for id in h.wm.managed_windows() {
            assert_eq!(h.wm.stack_group_of(id).map(str::to_owned), group_of(id), "group of {id}");
        }
        let after = tiled_by_workspace(&h);
        if !placing && h.immediate {
            // Windows that stay tiled keep their stack mates (windows may leave the tree, e.g.
            // released after their application hid them; that is not restacking).
            let pairs_after = stack_pairs(&h);
            for (a, b) in pairs_before.symmetric_difference(&pairs_after) {
                let tiled = |x: &WindowId| before.contains_key(x) && after.contains_key(x);
                assert!(!(tiled(a) && tiled(b)), "after {op:?}: the stack relation of {a} and {b} changed");
            }
        }
        if h.immediate {
            h.assert_no_lost_windows();
            h.assert_user_intent();
            if !h.wm.is_paused() {
                h.assert_consistent();
                rv3_assert_maximized_on_own_monitor(&h);
            }
        }
        // Placement by Tessera: a new window, or one an enforced rule brought back.
        let StackOp::Base(base @ (Op::Spawn(_) | Op::SpawnBatched(_) | Op::AppShow(_))) = op else { continue };
        for (id, (uid, container)) in &after {
            let Some(group) = group_of(*id) else { continue };
            if before.get(id).is_some_and(|(u, _)| u == uid) {
                continue;
            }
            let others = |c: &[WindowId]| c.iter().any(|x| x != id && group_of(*x).as_ref() == Some(&group));
            let existed = before.iter().any(|(x, (u, _))| {
                x != id && u == uid && group_of(*x).as_ref() == Some(&group) && after.get(x).is_some_and(|(v, _)| v == uid)
            });
            let new = !managed_before.contains(id);
            // A workspace without tiling draws no stackbars: nothing stacks there.
            let tiling = h.wm.monitors().iter().flat_map(|m| m.workspaces.iter()).any(|ws| ws.uid.get() == *uid && ws.tiling);
            if existed && tiling {
                assert!(others(container), "after {base:?}: {id} ({group}) is not in a stack of its group: {container:?}");
                if new && h.immediate && !h.wm.is_paused() {
                    assert_eq!(front_of(&h, *id), Some(*id), "after {base:?}: {id} is not on top of its stack");
                }
            } else if new && matches!(base, Op::Spawn(_) | Op::SpawnBatched(_)) {
                assert_eq!(container.as_slice(), [*id], "after {base:?}: {id} ({group}) joined another stack");
            }
        }
    }
    h.flush();
    // Make sure the paused state does not hide inconsistencies.
    if h.wm.is_paused() {
        let _ = h.cmd("toggle-pause");
    }
    h.flush();
    h.assert_consistent();
    h.assert_no_lost_windows();
    h.assert_user_intent();
}

fn stack_groups() -> impl Strategy<Value = Vec<Option<u8>>> {
    proptest::collection::vec(proptest::option::weighted(0.7, 0u8..3), 12)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300),
        .. ProptestConfig::default()
    })]

    #[test]
    fn stack_group_random_sessions_hide(
        groups in stack_groups(),
        append in any::<bool>(),
        ops in proptest::collection::vec(stack_op(), 1..80),
    ) {
        run_stack_ops(HidingBehaviour::Hide, &groups, append, &ops);
    }

    #[test]
    fn stack_group_random_sessions_minimize(
        groups in stack_groups(),
        append in any::<bool>(),
        ops in proptest::collection::vec(stack_op(), 1..80),
    ) {
        run_stack_ops(HidingBehaviour::Minimize, &groups, append, &ops);
    }
}

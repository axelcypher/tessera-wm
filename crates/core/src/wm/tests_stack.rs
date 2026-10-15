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
    h.wm.update_settings(stack_settings()).unwrap();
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
    h.wm.update_settings(s).unwrap();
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
    h.wm.update_settings(s).unwrap();
    let editor = h.spawn(1, "editor.exe");
    let discord = h.spawn(2, "Discord.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![editor]], "slot 0 places the first window of the group");
}

#[test]
fn stack_group_joins_the_most_recently_focused_stack() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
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
    h.wm.update_settings(stack_settings()).unwrap();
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
    h.wm.update_settings(s).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    let blank = h.spawn(3, "blank.exe");
    assert_eq!(h.wm.stack_group_of(blank), None);
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram], vec![blank]]);
}

#[test]
fn floating_and_sticky_windows_do_not_stack() {
    let mut s = stack_settings();
    s.rules.push(Rule { action: Some(RuleAction::Float), ..stack_rule("floaty.exe", "chat") });
    s.rules.push(Rule { sticky: Some(true), ..stack_rule("pinned.exe", "chat") });
    let mut h = Harness::single();
    h.wm.update_settings(s).unwrap();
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
    h.wm.update_settings(stack_settings()).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    let before = containers(&h, 0, 0);
    assert_eq!(before, [vec![discord], vec![telegram]]);
    h.wm.update_settings(stack_settings()).unwrap();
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
    h.wm.update_settings(s).unwrap();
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
    assert_eq!(containers(&h, 0, 1), [vec![spotify, telegram]], "joins the media stack on music");
    assert_eq!(containers(&h, 0, 0), [vec![discord]]);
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
    h.wm.update_settings(s).unwrap();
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
    h.wm.update_settings(stack_settings()).unwrap();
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
    h.wm.update_settings(s).unwrap();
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
    h.wm.update_settings(s).unwrap();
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

// --------------------------------------------------------------------------------------------
// Property test: stack groups in random sessions.
//
// The apps get random groups (some none); app11 has an `enforce = "always"` placement on
// workspace "2". Oracles, on top of the usual ones (invariants, no lost windows, user intent,
// consistency with the OS):
//  * the core stores the group of the rules with every managed window;
//  * a tiled window of a group that Tessera placed on a workspace (a new window, or one an
//    enforced rule brought back) lies in the container of another window of its group there
//    if one was tiled on that workspace before; a new window of a group without such a window
//    gets a tile of its own.
// --------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum StackOp {
    Base(Op),
    Reload,
    Restart,
}

fn stack_op() -> impl Strategy<Value = StackOp> {
    prop_oneof![
        14 => op().prop_map(StackOp::Base),
        1 => Just(StackOp::Reload),
        1 => Just(StackOp::Restart),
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
    let tessera_hidden: Vec<WindowId> = h.wm.hidden_windows().collect();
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
    h.flush();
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
        let managed_before: BTreeSet<WindowId> = h.wm.managed_windows().collect();
        match op {
            StackOp::Base(Op::Delay(_) | Op::TimeJump | Op::SpawnBatched(_)) => {}
            StackOp::Base(base) => run_one(&mut h, base),
            StackOp::Reload => {
                h.tick();
                h.wm.update_settings(s.clone()).unwrap();
                h.settle();
            }
            StackOp::Restart => stack_restart(&mut h, &s),
        }
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        h.assert_no_lost_windows();
        h.assert_user_intent();
        if !h.wm.is_paused() {
            h.assert_consistent();
        }
        // The core stores the group of the rules with every managed window.
        for id in h.wm.managed_windows() {
            assert_eq!(h.wm.stack_group_of(id).map(str::to_owned), group_of(id), "group of {id}");
        }
        // Placement by Tessera: a new window, or one an enforced rule brought back.
        let StackOp::Base(base @ (Op::Spawn(_) | Op::AppShow(_))) = op else { continue };
        let after = tiled_by_workspace(&h);
        for (id, (uid, container)) in &after {
            let Some(group) = group_of(*id) else { continue };
            if before.get(id).is_some_and(|(u, _)| u == uid) {
                continue;
            }
            let others = |c: &[WindowId]| c.iter().any(|x| x != id && group_of(*x).as_ref() == Some(&group));
            let existed = before.iter().any(|(x, (u, _))| {
                x != id && u == uid && group_of(*x).as_ref() == Some(&group) && after.get(x).is_some_and(|(v, _)| v == uid)
            });
            if existed {
                assert!(others(container), "after {base:?}: {id} ({group}) is not in a stack of its group: {container:?}");
            } else if !managed_before.contains(id) && matches!(base, Op::Spawn(_)) {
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

// Review phase 13, attempt 1: stack groups in window rules (`stack = "<group>"`).
//
// Included temporarily at the end of `crates/core/src/wm/tests.rs` (after `tests_stack.rs`, whose
// helpers it uses):
//     include!("../../../../review-tests/phase-13-attempt-1.rs");
// Run: `cargo test -p tessera-core --lib p13_`; the property tests in release with
// `PROPTEST_CASES=… cargo test --release -p tessera-core --lib p13_random`.
//
// `ok_*`-style names: behaviour the review confirms. `p13_bug_*`: findings (fail on purpose).

/// Monocle: the group's stack is not the focused container; the new window joins it, the stack
/// comes into view and the window has the focus.
#[test]
fn p13_monocle_join_brings_the_stack_into_view() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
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
fn p13_scrolling_join_scrolls_the_stack_into_view() {
    let mut s = stack_settings();
    s.layout.scrolling_columns = 2;
    let mut h = Harness::single();
    h.wm.update_settings(s).unwrap();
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
fn p13_join_a_stack_whose_front_window_is_maximized() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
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
/// Telegram window joins and covers it. Consistent, but the fullscreen window disappears behind
/// the new one (the same as with `new_window = "append"`).
#[test]
fn p13_join_a_stack_whose_front_window_is_fullscreen() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    h.toggle_fullscreen(discord);
    assert!(h.os[&discord].info.flags.fullscreen);
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    assert!(h.os_visible(telegram) && !h.os_visible(discord), "the fullscreen window is hidden in the stack");
    h.assert_consistent();
}

/// Hidden workspace on another monitor with `follow`: the window joins the stack there.
#[test]
fn p13_join_on_a_hidden_workspace_of_another_monitor() {
    let mut s = stack_settings();
    s.monitors.push(MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("side"), WorkspaceSettings::named("chat")],
        ..MonitorSettings::default()
    });
    for r in &mut s.rules[0..2] {
        r.workspace = Some(WorkspaceRef::Name("chat".into()));
    }
    let mut h = Harness::dual();
    h.wm.update_settings(s).unwrap();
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
fn p13_parked_group_window_returns_to_its_own_spot() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let editor = h.spawn(2, "editor.exe");
    // The user moves Discord to another virtual desktop.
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
fn p13_group_stack_survives_a_virtual_desktop_round_trip() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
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

/// Enforced move into the focused stack of the visible workspace. The documentation says an
/// enforced move "puts it on top of the stack without moving the focus"; the window on top of
/// the focused container is the focused window of the tree, so the focus does move to it, but
/// Tessera does not activate it: the foreground window (Discord) is hidden and nothing is
/// activated (on Windows the system activates some other window, which Tessera then follows).
#[test]
fn p13_bug_enforced_join_into_the_focused_stack_loses_the_foreground() {
    let mut s = stack_settings();
    s.rules[1].workspace = Some(WorkspaceRef::Name("music".into()));
    s.rules.push(Rule {
        title: Some(Matcher::Pattern(crate::rules::Pattern { contains: Some("call".into()), ..Default::default() })),
        workspace: Some(WorkspaceRef::Name("main".into())),
        enforce: crate::rules::Enforce::Always,
        ..stack_rule("Telegram.exe", "chat")
    });
    let mut h = Harness::single();
    h.wm.update_settings(s).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(h.workspace_of(telegram), Some((0, 1)));
    h.click(discord);
    assert_eq!(h.focused(), Some(discord));
    h.os.get_mut(&telegram).unwrap().info.title = "Telegram call".into();
    let info = h.info(telegram);
    h.event(Event::WindowTitleChanged(info));
    h.flush();
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    assert!(h.os_visible(telegram) && !h.os_visible(discord), "on top of the stack");
    h.assert_consistent();
    // Record what the focus does (see the report).
    eprintln!("p13 enforced join: tree focus {:?}, OS foreground {:?}", h.focused(), h.foreground);
    assert_eq!(h.focused(), Some(telegram), "the focused window of the workspace is the new front window");
    assert_eq!(h.foreground, Some(telegram), "the hidden foreground window leaves the focus nowhere");
}

/// A workspace with tiling turned off: Tessera stacks there, too; the joined stack hides the
/// other window of the group, and no stackbar is drawn on such a workspace.
#[test]
fn p13_join_on_a_workspace_without_tiling_hides_the_other_window() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
    h.cmd("toggle-tiling").unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]]);
    assert!(!h.os_visible(discord), "discord is hidden behind telegram on a workspace without tiling");
    h.flush();
    assert!(h.wm.stackbars().is_empty(), "no stackbar without tiling");
    h.assert_consistent();
}

/// The documentation says "Group names ignore case"; only ASCII letters are folded.
#[test]
fn p13_bug_group_names_ignore_case_only_for_ascii() {
    let mut s = stack_settings();
    s.rules[0].stack = Some("ärzte".into());
    s.rules[1].stack = Some("ÄRZTE".into());
    let mut h = Harness::single();
    h.wm.update_settings(s).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    assert_eq!(containers(&h, 0, 0), [vec![discord, telegram]], "\"ärzte\" and \"ÄRZTE\" are different groups");
}

/// Restart: the focus history is gone; with two stacks of the group the new window joins the
/// stack of the focused container of the workspace if it is one of them.
#[test]
fn p13_after_a_restart_the_focused_container_decides() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    let editor = h.spawn(3, "editor.exe");
    h.click(discord);
    let s = stack_settings();
    stack_restart(&mut h, &s);
    let third = h.spawn(4, "Telegram.exe");
    assert_eq!(container_of(&h, third), container_of(&h, discord));
    let _ = (telegram, editor);
    h.assert_consistent();
}

/// Placing by `manage` (the user manages a floating window of the group): Tessera starts
/// tiling it, but this is no new placement in the tree (it was managed) — record behaviour.
#[test]
fn p13_toggle_float_back_does_not_stack() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    h.cmd("toggle-float").unwrap();
    h.cmd("toggle-float").unwrap();
    let cs = containers(&h, 0, 0);
    assert!(cs.contains(&vec![telegram]) && cs.contains(&vec![discord]), "{cs:?}");
}

/// An application that closes to the tray and comes back is managed anew (hide-hiding) and
/// joins the group's stack again, also after the user unstacked it.
#[test]
fn p13_app_hide_and_show_restacks() {
    let mut h = Harness::single();
    h.wm.update_settings(stack_settings()).unwrap();
    let discord = h.spawn(1, "Discord.exe");
    let telegram = h.spawn(2, "Telegram.exe");
    h.cmd("unstack").unwrap();
    assert_eq!(containers(&h, 0, 0), [vec![discord], vec![telegram]]);
    h.app_hide(telegram);
    h.os.get_mut(&telegram).unwrap().visible = true;
    h.app_hidden.remove(&telegram);
    h.notify(Echo::Shown(telegram));
    eprintln!("p13 app hide/show: {:?}", containers(&h, 0, 0));
    h.assert_consistent();
}

// --------------------------------------------------------------------------------------------
// Property test: stack groups with native maximization, fullscreen, virtual desktop round
// trips, reload and restart (the project's stack property test leaves those out).
//
// Oracles (independent of `stack_group_container`):
//  * invariants, no lost windows, user intent, consistency with the OS, maximized windows on
//    their own monitor;
//  * a virtual desktop round trip keeps the arrangement;
//  * the stored group is the configured one;
//  * a new window of a group (Spawn) on a workspace where a tiled window of its group was before
//    lies in a container with a window of its group, on top of it (front window), and, on a
//    visible workspace, is shown and focused; without one it is alone in its container;
//  * no window changes its container's group composition through an operation that does not
//    place windows (reload, round trip, native maximize/restore, fullscreen, time).
// --------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum P13Op {
    Base(Op),
    NativeMaximize(u8),
    NativeRestore(u8),
    Reload,
    Restart,
    DesktopRoundTrip,
}

fn p13_op() -> impl Strategy<Value = P13Op> {
    prop_oneof![
        12 => op().prop_map(P13Op::Base),
        1 => (0u8..12).prop_map(P13Op::NativeMaximize),
        1 => (0u8..12).prop_map(P13Op::NativeRestore),
        1 => Just(P13Op::Reload),
        1 => Just(P13Op::Restart),
        1 => Just(P13Op::DesktopRoundTrip),
    ]
}

/// The pairs of tiled windows that share a container (for "nothing was restacked").
fn p13_pairs(h: &Harness) -> BTreeSet<(WindowId, WindowId)> {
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

fn p13_run(hiding: HidingBehaviour, groups: &[Option<u8>], append: bool, ops: &[P13Op]) {
    let s = stack_property_settings(hiding, groups, append);
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let group_of = |id: WindowId| -> Option<String> {
        let n = usize::try_from(id.0.checked_sub(1)?).ok()?;
        groups.get(n).copied().flatten().map(group_name)
    };
    for op in ops {
        let before = tiled_by_workspace(&h);
        let pairs_before = p13_pairs(&h);
        let managed_before: BTreeSet<WindowId> = h.wm.managed_windows().collect();
        let mut placing = false;
        match op {
            P13Op::Base(Op::Delay(_) | Op::TimeJump | Op::SpawnBatched(_)) => {}
            P13Op::Base(base) => {
                placing = true;
                run_one(&mut h, base);
            }
            P13Op::NativeMaximize(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) && !h.os[&id].info.flags.maximized && !h.os[&id].info.flags.fullscreen {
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
            P13Op::NativeRestore(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os_visible(id) && h.os[&id].info.flags.maximized {
                    h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                    let info = h.info(id);
                    h.event(Event::WindowStateChanged(info));
                }
            }
            P13Op::Reload => {
                h.tick();
                h.wm.update_settings(s.clone()).unwrap();
                h.settle();
            }
            P13Op::Restart => {
                placing = true;
                stack_restart(&mut h, &s);
            }
            P13Op::DesktopRoundTrip => {
                if !h.wm.is_paused() && h.wm.app_hidden.is_empty() {
                    let arr = arrangement(&h);
                    rv3_virtual_desktop_round_trip(&mut h);
                    assert_eq!(arrangement(&h), arr, "a virtual desktop round trip changed the arrangement");
                } else {
                    placing = true;
                    rv3_virtual_desktop_round_trip(&mut h);
                }
            }
        }
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        h.assert_no_lost_windows();
        h.assert_user_intent();
        if !h.wm.is_paused() {
            h.assert_consistent();
            rv3_assert_maximized_on_own_monitor(&h);
        }
        for id in h.wm.managed_windows() {
            assert_eq!(h.wm.stack_group_of(id).map(str::to_owned), group_of(id), "group of {id}");
        }
        if !placing {
            // Windows that stay tiled keep their stack mates (windows may leave the tree, e.g.
            // released after their application hid them; that is not restacking).
            let after_tiled = tiled_by_workspace(&h);
            let pairs_after = p13_pairs(&h);
            for (a, b) in pairs_before.symmetric_difference(&pairs_after) {
                if before.contains_key(a)
                    && before.contains_key(b)
                    && after_tiled.contains_key(a)
                    && after_tiled.contains_key(b)
                {
                    panic!("after {op:?}: the stack relation of {a} and {b} changed");
                }
            }
            continue;
        }
        let P13Op::Base(base @ Op::Spawn(n)) = op else { continue };
        let id = w(u64::from(*n) + 1);
        if managed_before.contains(&id) {
            continue;
        }
        let Some(group) = group_of(id) else { continue };
        let after = tiled_by_workspace(&h);
        let Some((uid, container)) = after.get(&id) else { continue };
        let existed = before.iter().any(|(x, (u, _))| {
            *x != id && u == uid && group_of(*x).as_ref() == Some(&group) && after.get(x).is_some_and(|(v, _)| v == uid)
        });
        if existed {
            assert!(
                container.iter().any(|x| *x != id && group_of(*x).as_ref() == Some(&group)),
                "after {base:?}: {id} ({group}) is not in a stack of its group: {container:?}"
            );
            // On top of the stack.
            let front =
                h.wm.monitors()
                    .iter()
                    .flat_map(|m| m.workspaces.iter())
                    .flat_map(|ws| ws.containers().iter())
                    .find(|c| c.contains(id))
                    .map(crate::model::Container::focused_window);
            if !h.wm.is_paused() {
                assert_eq!(front, Some(id), "after {base:?}: {id} is not on top of its stack");
            }
        } else {
            assert_eq!(container.as_slice(), [id], "after {base:?}: {id} ({group}) joined another stack");
        }
    }
    h.flush();
    if h.wm.is_paused() {
        let _ = h.cmd("toggle-pause");
    }
    h.flush();
    h.assert_consistent();
    h.assert_no_lost_windows();
    h.assert_user_intent();
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300),
        .. ProptestConfig::default()
    })]

    #[test]
    fn p13_random_stack_sessions_ext_hide(
        groups in stack_groups(),
        append in any::<bool>(),
        ops in proptest::collection::vec(p13_op(), 1..80),
    ) {
        p13_run(HidingBehaviour::Hide, &groups, append, &ops);
    }

    #[test]
    fn p13_random_stack_sessions_ext_minimize(
        groups in stack_groups(),
        append in any::<bool>(),
        ops in proptest::collection::vec(p13_op(), 1..80),
    ) {
        p13_run(HidingBehaviour::Minimize, &groups, append, &ops);
    }
}

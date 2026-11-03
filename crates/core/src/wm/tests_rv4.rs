// Review 4 (phase 1) – tessera-core: reviewer tests (prefix rv4_).
//
// Included by tests.rs (the tests use its private Harness and the rv3_ helpers). Run them with
// `cargo test -p tessera-core rv4_`; the property tests with `PROPTEST_CASES=100000 cargo test
// --release -p tessera-core rv4_random_sessions` (CI and the nightly run include them).
//
// Each of these failed on 9378d26 and confirms a finding of docs/reviews/phase-1-attempt-4.md;
// all of them pass since the fixes of attempt 5:
//   RV4-1  (Hoch)    rv4_returning_monitor_leaves_parked_window_parked
//                    rv4_returning_monitor_does_not_duplicate_parked_window
//   RV4-2  (Mittel)  rv4_restored_maximized_window_stays_maximized
//                    rv4_restart_keeps_hidden_maximized_window_maximized
//                    rv4_minimize_hiding_desktop_round_trip_keeps_maximized_window_maximized
//   RV4-3  (Mittel)  rv4_minimize_hiding_maximized_window_survives_workspace_switch
//                    rv4_minimize_hiding_maximized_window_title_change_while_minimized
//                    rv4_minimize_hiding_floating_window_keeps_its_size_after_monitor_change
//   RV4-4  (Mittel)  rv4_two_desktops_keep_the_current_order
//   RV4-5  (Niedrig) rv4_window_hidden_by_its_app_on_another_desktop_stays_hidden
//                    rv4_window_minimized_while_on_another_desktop_leaves_no_gap
//                    rv4_window_of_another_desktop_shown_by_tessera_is_parked
//                    rv4_minimize_hiding_scratchpad_stays_hidden_after_desktop_round_trip
//   RV4-6  (Niedrig) rv4_window_back_from_other_desktop_keeps_locked_neighbour
//   RV4-7  (Niedrig) rv4_own_show_of_a_hidden_window_is_expected
//                    rv4_project_property_minimal_case_ext_hide (minimal case of the project's own
//                    rv3_random_sessions_ext_hide, found after 160 196 cases)
//   RV4-8  (Niedrig) rv4_titlebar_comes_back_after_app_hide_show_cycle
//   RV4-9  (Niedrig) rv4_maximizing_a_floating_window_keeps_the_tiled_one_maximized
//   RV4-10 (Niedrig) rv4_reload_keeps_workspace_of_parked_window
//   RV4-11 (Niedrig) rv4_user_minimized_window_keeps_its_workspace_across_restart
//   rv4_random_sessions_ext_hide / _minimize (extended property test, see run_ops4; finds
//   RV4-1, RV4-2, RV4-3 and RV4-5 within a few thousand cases)
// Expected to PASS (verifications): rv4_verify_*.

fn rv4_containers(h: &Harness, mi: usize, wi: usize) -> Vec<Vec<WindowId>> {
    h.wm.monitors()[mi].workspaces[wi].containers().iter().map(|c| c.windows().to_vec()).collect()
}

/// The shell cloaks a window (it moved to, or stays on, another virtual desktop). The daemon
/// reports EVENT_OBJECT_CLOAKED of a managed window as `WindowHidden` (manager.rs on_raw).
fn rv4_cloak(h: &mut Harness, id: WindowId) {
    h.os.get_mut(&id).unwrap().info.flags.cloaked = true;
    if h.wm.is_managed(id) {
        let info = h.info(id);
        h.event(Event::WindowHidden(info));
    }
}

/// The shell uncloaks a window (EVENT_OBJECT_UNCLOAKED -> `WindowShown`).
fn rv4_uncloak(h: &mut Harness, id: WindowId) {
    h.os.get_mut(&id).unwrap().info.flags.cloaked = false;
    let info = h.info(id);
    h.event(Event::WindowShown(info));
}

/// What Windows reports for a minimized window: the iconic rectangle at (-32000, -32000)
/// (GetWindowRect / DWMWA_EXTENDED_FRAME_BOUNDS) and `IsZoomed() == FALSE` (the "restore to
/// maximized" state lives in WINDOWPLACEMENT, not in WS_MAXIMIZE).
fn rv4_iconic_info(h: &Harness, id: WindowId) -> WindowInfo {
    let mut info = h.info(id);
    assert!(info.flags.minimized, "only for minimized windows");
    info.rect = Rect::new(-32000, -32000, 160, 28);
    info.flags.maximized = false;
    info
}

// --------------------------------------------------------------------------------------------
// RV4-3 (Mittel): minimize-hiding stores the iconic rectangle of the windows it minimized.
// --------------------------------------------------------------------------------------------

/// A natively maximized window on a workspace the user leaves (minimize-hiding). Minimizing it
/// changes IsZoomed, so the daemon reports a state change with the iconic rectangle; the core
/// stores it, `release_misplaced_maximized` then finds the window "on no monitor" and drops the
/// maximization. When the user comes back, Windows restores the window maximized and Tessera
/// moves it into a tile (a maximized window at tile size).
#[test]
fn rv4_minimize_hiding_maximized_window_survives_workspace_switch() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.cmd("focus-workspace 1").unwrap();
    assert!(h.os[&a].minimized, "minimize-hiding minimized a");
    // LocationChanged of the minimize: IsZoomed went from true to false -> WindowStateChanged.
    let info = rv4_iconic_info(&h, a);
    h.event(Event::WindowStateChanged(info));
    let still_tracked = h.wm.monitors()[0].workspaces[0].maximized == Some(a);
    let back = Command::parse("focus-workspace 0").unwrap();
    let effects = effects_of(&mut h, |wm, now| wm.execute(&back, now).unwrap());
    assert!(
        still_tracked && positions(&effects, a) == 0,
        "the maximization of a was dropped while it was minimized (tracked: {still_tracked}); \
         back on its workspace it is positioned into a tile: {effects:?}"
    );
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800), "a no longer covers its monitor");
}

/// Same with a title change while minimized (browsers, chat clients, players change their titles
/// all the time); here IsZoomed is assumed to stay true: the core then even asks the platform to
/// unmaximize the window.
#[test]
fn rv4_minimize_hiding_maximized_window_title_change_while_minimized() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    h.cmd("focus-workspace 1").unwrap();
    let mut info = rv4_iconic_info(&h, a);
    info.flags.maximized = true;
    info.title = "a.exe - 1 unread message".into();
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
    assert!(!effects.contains(&Effect::Unmaximize(a)), "a title change of a minimized window unmaximizes it: {effects:?}");
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
}

/// A floating window on a workspace minimize-hiding keeps minimized. A title change stores the
/// iconic rectangle; the next monitor change (wake from sleep, taskbar or DPI change) "rescues"
/// the window from off-screen with the iconic size: it comes back as a 160x28 sliver.
#[test]
fn rv4_minimize_hiding_floating_window_keeps_its_size_after_monitor_change() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    let f = h.spawn(2, "f.exe");
    h.cmd("toggle-float").unwrap();
    let size = (h.rect(f).width, h.rect(f).height);
    h.cmd("focus-workspace 1").unwrap();
    assert!(h.os[&f].minimized);
    let mut info = rv4_iconic_info(&h, f);
    info.title = "f.exe - next song".into();
    h.event(Event::WindowTitleChanged(info));
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    h.cmd("focus-workspace 0").unwrap();
    assert_eq!((h.rect(f).width, h.rect(f).height), size, "the floating window came back with the iconic size");
}

// --------------------------------------------------------------------------------------------
// RV4-2 (Mittel): natively maximized windows are moved into a tile while still maximized.
// --------------------------------------------------------------------------------------------

/// Hide-hiding (the default): the user minimizes a natively maximized window and restores it
/// from the taskbar; Windows restores it maximized. `on_restored` runs `update_info` while the
/// window is still detached (no workspace, so no maximized marker) and only then puts it back
/// (`restore_minimized`): the window is positioned into a tile although it is still maximized,
/// and the daemon reports nothing more (the stored state already says "maximized").
/// Found by run_ops4: [Spawn, NativeMaximize, Spawn, Minimize, Restore].
#[test]
fn rv4_restored_maximized_window_stays_maximized() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    h.user_minimize(a);
    h.user_restore(a);
    let maximized = h.os[&a].info.flags.maximized;
    assert!(
        !maximized || h.rect(a) == Rect::new(0, 0, 1000, 800),
        "a is natively maximized but was moved into a tile {:?} (tracked as maximized: {})",
        h.rect(a),
        h.wm.monitors()[0].workspaces[0].maximized == Some(a)
    );
}

/// Minimize-hiding: a maximized window on an inactive workspace (minimized by Tessera) makes a
/// virtual desktop round trip; `unpark` calls `update_info`, which returns early for minimized
/// windows, so the maximized marker is gone and the window is tiled when it is shown again.
#[test]
fn rv4_minimize_hiding_desktop_round_trip_keeps_maximized_window_maximized() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    h.cmd("focus-workspace 1").unwrap();
    rv3_virtual_desktop_round_trip(&mut h);
    h.cmd("focus-workspace 0").unwrap();
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800), "the maximized window was moved into a tile");
}

/// Hide-hiding, restart after a crash (the windows of inactive workspaces are still hidden):
/// `restore_session` only re-marks *visible* maximized windows. The hidden, natively maximized
/// window is positioned into a tile when its workspace is shown (found by run_ops4 within a few
/// hundred cases: [Spawn, change-layout scrolling, Spawn, Spawn, NativeMaximize, Spawn, Restart,
/// Destroy]).
#[test]
fn rv4_restart_keeps_hidden_maximized_window_maximized() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os[&a].visible);
    // Crash and restart (the daemon's start sequence: session restore, then enumeration).
    let session = h.wm.session();
    let alive: BTreeMap<WindowId, WindowInfo> = h.os.keys().map(|id| (*id, h.info(*id))).collect();
    let mut wm = WindowManager::new(settings()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    h.settle();
    let back = Command::parse("focus-workspace 0").unwrap();
    let effects = effects_of(&mut h, |wm, now| wm.execute(&back, now).unwrap());
    assert_eq!(positions(&effects, a), 0, "the maximized window is moved into a tile: {effects:?}");
}

// --------------------------------------------------------------------------------------------
// RV4-4 (Mittel): stale park snapshots.
// --------------------------------------------------------------------------------------------

/// Two virtual desktops with windows on the same Tessera workspace (the focused workspace is
/// shared). The park snapshot of the workspace is taken when its first window is parked and kept
/// while any window of it is parked; with windows on both desktops (and the shell cloaking the
/// old desktop before uncloaking the new one, as rv3_virtual_desktop_round_trip models it) that
/// is forever. Every return to desktop 1 restores the order of the very first switch.
#[test]
fn rv4_two_desktops_keep_the_current_order() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a], vec![b], vec![c]]);
    // Desktop 1 -> 2; d is opened on desktop 2.
    for id in [a, b, c] {
        rv4_cloak(&mut h, id);
    }
    let d = h.spawn(4, "d.exe");
    // Desktop 2 -> 1.
    rv4_cloak(&mut h, d);
    for id in [a, b, c] {
        rv4_uncloak(&mut h, id);
    }
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a], vec![b], vec![c]]);
    // The user rearranges desktop 1.
    h.click(a);
    h.cmd("move right").unwrap();
    let current = rv4_containers(&h, 0, 0);
    assert_eq!(current, vec![vec![b], vec![a], vec![c]]);
    // Desktop 1 -> 2 -> 1.
    for id in [a, b, c] {
        rv4_cloak(&mut h, id);
    }
    rv4_uncloak(&mut h, d);
    rv4_cloak(&mut h, d);
    for id in [a, b, c] {
        rv4_uncloak(&mut h, id);
    }
    assert_eq!(rv4_containers(&h, 0, 0), current, "the arrangement of the first desktop switch came back");
}

// --------------------------------------------------------------------------------------------
// RV4-1 (Hoch): a returning monitor pulls parked windows back into the tree.
// --------------------------------------------------------------------------------------------

/// Applies one event and its effects without the harness's invariant check and echoes.
fn rv4_raw_event(h: &mut Harness, e: Event) {
    h.tick();
    h.wm.handle_event(e, h.now);
    let effects = h.wm.take_effects();
    for e in &effects {
        h.apply(e);
    }
    h.queue.clear();
}

fn rv4_occurrences(h: &Harness, id: WindowId) -> usize {
    h.wm.monitors().iter().flat_map(|m| &m.workspaces).flat_map(|ws| ws.windows()).filter(|x| *x == id).count()
}

/// Minimal case found by run_ops4 (all four variants of the exploration runs found it within
/// 9 to 2 162 cases): a window migrated off a disconnected monitor is parked (virtual desktop
/// switch); when the monitor comes back, `reattach_monitor` -> `take_if_origin` (which only
/// excludes minimized windows) puts the parked window back into the tree.
#[test]
fn rv4_returning_monitor_leaves_parked_window_parked() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.event(Event::MonitorsChanged(vec![monitor("B", 1000, 1000, 800)]));
    rv4_cloak(&mut h, a);
    // The harness checks the invariants after every step: "minimized or parked window is
    // still located".
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    assert!(h.wm.locate(a).is_none());
}

/// The consequence without the invariant check (the daemon never calls it): the cloaked window
/// occupies an invisible tile, is inserted a second time when it is uncloaked, and a copy stays
/// in the layout after the window was closed (an empty tile that nothing removes).
#[test]
fn rv4_returning_monitor_does_not_duplicate_parked_window() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    rv4_raw_event(&mut h, Event::MonitorsChanged(vec![monitor("B", 1000, 1000, 800)]));
    h.os.get_mut(&a).unwrap().info.flags.cloaked = true;
    let info = h.info(a);
    rv4_raw_event(&mut h, Event::WindowHidden(info));
    rv4_raw_event(&mut h, Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    let while_parked = rv4_occurrences(&h, a);
    h.os.get_mut(&a).unwrap().info.flags.cloaked = false;
    let info = h.info(a);
    rv4_raw_event(&mut h, Event::WindowShown(info));
    let after_uncloak = rv4_occurrences(&h, a);
    h.os.remove(&a);
    rv4_raw_event(&mut h, Event::WindowDestroyed(a));
    let after_close = rv4_occurrences(&h, a);
    assert_eq!(
        (while_parked, after_uncloak, after_close),
        (0, 1, 0),
        "occurrences of a in the tree (parked, uncloaked, closed); invariants: {:?}",
        h.wm.check_invariants()
    );
}

// --------------------------------------------------------------------------------------------
// RV4-5 (Niedrig): minimize-hiding + virtual desktops: hidden scratchpad windows pop up.
// --------------------------------------------------------------------------------------------

#[test]
fn rv4_minimize_hiding_scratchpad_stays_hidden_after_desktop_round_trip() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "a.exe");
    let p = h.spawn(2, "p.exe");
    h.cmd("send-to-scratchpad").unwrap();
    assert!(h.os[&p].minimized, "hidden in the scratchpad (minimized)");
    assert_eq!(h.wm.scratchpad_visible, None);
    rv3_virtual_desktop_round_trip(&mut h);
    assert_eq!(h.wm.scratchpad_visible, None, "the hidden scratchpad window became the visible one");
    assert!(h.os[&p].minimized, "the hidden scratchpad window was restored");
}

// --------------------------------------------------------------------------------------------
// RV4-5 (Niedrig): parked windows and changes while they are on another desktop.
// --------------------------------------------------------------------------------------------

/// Hide-hiding: the application hides a parked window (closes it to the tray from the tray icon,
/// which is shared by all desktops). When the shell uncloaks it, `on_shown` unparks it without
/// looking at `visible`, and the reconciliation shows it again: a ghost window.
#[test]
fn rv4_window_hidden_by_its_app_on_another_desktop_stays_hidden() {
    let mut h = Harness::single();
    h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    rv4_cloak(&mut h, b);
    assert!(h.wm.locate(b).is_none(), "parked");
    h.os.get_mut(&b).unwrap().visible = false;
    h.app_hidden.insert(b);
    let info = h.info(b);
    h.event(Event::WindowHidden(info));
    rv4_uncloak(&mut h, b);
    assert!(!h.os[&b].visible, "Tessera showed a window its application had hidden");
}

/// A parked window that is minimized while it is on the other desktop comes back into the
/// layout as a visible tile (a gap next to the other windows).
#[test]
fn rv4_window_minimized_while_on_another_desktop_leaves_no_gap() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    rv4_cloak(&mut h, b);
    h.os.get_mut(&b).unwrap().minimized = true;
    let info = h.info(b);
    h.event(Event::WindowMinimized(info));
    rv4_uncloak(&mut h, b);
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800), "a leaves room for the minimized b");
}

/// Windows Tessera hid (stacked windows, windows of other Tessera workspaces) are never parked.
/// Assuming the shell cloaks them with their desktop as well: when the visible window of a stack
/// is parked, Tessera shows the next one, which stays cloaked (it is on the old desktop) but
/// keeps a tile and the focus on the new desktop.
#[test]
fn rv4_window_of_another_desktop_shown_by_tessera_is_parked() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("stack left").unwrap();
    assert_eq!(rv4_containers(&h, 0, 0), vec![vec![a, b]]);
    for id in [a, b] {
        h.os.get_mut(&id).unwrap().info.flags.cloaked = true;
        let info = h.info(id);
        h.event(Event::WindowHidden(info));
    }
    assert!(h.os[&a].visible && h.os[&a].info.flags.cloaked, "Tessera showed a, which stays cloaked");
    assert!(h.wm.locate(a).is_none(), "a (cloaked, on the other desktop) still occupies the workspace");
}

// --------------------------------------------------------------------------------------------
// RV4-6 (Niedrig): insert_by_snapshot and locked containers.
// --------------------------------------------------------------------------------------------

/// One window moves to another desktop and back (Task View "move to"). The locked container
/// next to it stayed at its index meanwhile, so the current order is not sorted by snapshot
/// index any more and `insert_by_snapshot` inserts the returning window before the wrong one.
#[test]
fn rv4_window_back_from_other_desktop_keeps_locked_neighbour() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(b);
    h.cmd("toggle-lock").unwrap();
    let before = rv4_containers(&h, 0, 0);
    assert_eq!(before, vec![vec![a], vec![b], vec![c]]);
    rv4_cloak(&mut h, a);
    rv4_uncloak(&mut h, a);
    assert_eq!(rv4_containers(&h, 0, 0), before, "the locked container b left its index");
}

// --------------------------------------------------------------------------------------------
// RV4-7 (Niedrig): Tessera's own shows are not expected with hide-hiding.
// --------------------------------------------------------------------------------------------

/// `expect_show` only expects the show notification if the stored info says "not visible", but
/// the echo of Tessera's own hide is consumed without updating the info. The notification of
/// Tessera's show is then handled as "the window showed itself" (rule enforcement etc.).
#[test]
fn rv4_own_show_of_a_hidden_window_is_expected() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-workspace 1").unwrap();
    assert!(!h.os[&a].visible);
    h.immediate = false;
    h.cmd("focus-workspace 0").unwrap();
    assert!(
        h.wm.pending.get(&a).is_some_and(|p| p.show > 0),
        "the show of a window Tessera hid itself is not expected (stored visible flag: {})",
        h.wm.windows[&a].info.flags.visible
    );
}

/// The minimal failing case of the project's own extended property test (found after 160 196
/// successful cases of a 300 000 case run): window 7 has an `always` workspace rule and is
/// stacked behind window 1 elsewhere; the desktop round trip parks 1, Tessera shows 7, the
/// unexpected show enforces the rule and the stack is torn apart.
#[test]
fn rv4_project_property_minimal_case_ext_hide() {
    run_ops3(
        HidingBehaviour::Hide,
        &[
            Op3::Base(Op::Spawn(6)),
            Op3::Base(Op::Monitors(1)),
            Op3::Base(Op::Cmd(74)),
            Op3::Base(Op::Monitors(2)),
            Op3::Base(Op::Spawn(0)),
            Op3::Base(Op::Cmd(8)),
            Op3::Base(Op::Cmd(33)),
            Op3::DesktopRoundTrip,
        ],
    );
}

// --------------------------------------------------------------------------------------------
// RV4-8 (Niedrig): title bar state is lost when a window is forgotten and managed again.
// --------------------------------------------------------------------------------------------

#[test]
fn rv4_titlebar_comes_back_after_app_hide_show_cycle() {
    let mut s = settings();
    s.rules.push(serde_json::from_str(r#"{"exe": "term.exe", "titlebar": false}"#).unwrap());
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    h.spawn(1, "other.exe");
    let term = w(2);
    let info = h_window_info(term, "term.exe");
    h.os.insert(term, OsWindow { info: info.clone(), visible: true, minimized: false });
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(info), now));
    assert!(effects.contains(&Effect::SetTitlebar { window: term, visible: false }));
    // The platform removed WS_CAPTION.
    h.os.get_mut(&term).unwrap().info.flags.caption = false;
    // The application closes the window to the tray and opens it again.
    h.app_hide(term);
    assert!(!h.wm.is_managed(term));
    h.os.get_mut(&term).unwrap().visible = true;
    h.app_hidden.remove(&term);
    h.notify(Echo::Shown(term));
    assert!(h.wm.is_managed(term));
    // The user switches the removal off: every removed title bar must come back.
    let toggle = Command::parse("toggle-title-bars").unwrap();
    let effects = effects_of(&mut h, |wm, now| wm.execute(&toggle, now).unwrap());
    assert!(
        effects.contains(&Effect::SetTitlebar { window: term, visible: true }),
        "the title bar Tessera removed stays removed: {effects:?}"
    );
}

// --------------------------------------------------------------------------------------------
// RV4-9 (Niedrig): a floating window takes the maximized slot of the workspace.
// --------------------------------------------------------------------------------------------

#[test]
fn rv4_maximizing_a_floating_window_keeps_the_tiled_one_maximized() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let f = h.spawn(2, "f.exe");
    h.cmd("toggle-float").unwrap();
    h.click(a);
    rv3_maximize_natively_at(&mut h, a, Rect::new(0, 0, 1000, 800));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.click(f);
    rv3_maximize_natively_at(&mut h, f, Rect::new(0, 0, 1000, 800));
    assert!(h.os[&a].info.flags.maximized, "Tessera unmaximized a because a floating window was maximized");
}

// --------------------------------------------------------------------------------------------
// RV4-10 (Niedrig): a reload removes "empty" workspaces that parked/minimized windows belong to.
// --------------------------------------------------------------------------------------------

#[test]
fn rv4_reload_keeps_workspace_of_parked_window() {
    let mut h = Harness::single();
    h.spawn(1, "a.exe");
    h.cmd("new-workspace x").unwrap();
    let b = h.spawn(2, "b.exe");
    assert_eq!(rv3_name_of(&h, b), "x");
    rv4_cloak(&mut h, b);
    h.tick();
    h.wm.update_settings(settings(), h.now).unwrap();
    h.settle();
    rv4_uncloak(&mut h, b);
    assert_eq!(rv3_name_of(&h, b), "x", "the workspace of the parked window was removed by the reload");
}

// --------------------------------------------------------------------------------------------
// RV4-11 (Niedrig): user-minimized windows are not part of the session.
// --------------------------------------------------------------------------------------------

#[test]
fn rv4_user_minimized_window_keeps_its_workspace_across_restart() {
    let mut h = Harness::single();
    h.spawn(1, "a.exe");
    h.cmd("focus-workspace 2").unwrap();
    let b = h.spawn(2, "b.exe");
    h.user_minimize(b);
    h.cmd("focus-workspace 0").unwrap();
    let session = h.wm.session();
    let alive: BTreeMap<WindowId, WindowInfo> = h.os.keys().map(|id| (*id, h.info(*id))).collect();
    let mut wm = WindowManager::new(settings()).unwrap();
    h.tick();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let _ = wm.restore_session(&session, &alive);
    h.wm = wm;
    h.settle();
    h.user_restore(b);
    assert_eq!(h.workspace_of(b), Some((0, 2)), "b lost its workspace with the restart");
}

// --------------------------------------------------------------------------------------------
// Verifications (expected to pass).
// --------------------------------------------------------------------------------------------

/// Incremental rule evaluation equals a full evaluation for every window, also with title
/// rules added after title changes and configured rules without title conditions.
#[test]
fn rv4_verify_incremental_rules_match_full_evaluation() {
    let mut s = settings();
    s.rules.push(serde_json::from_str(r#"{"exe": "a.exe", "action": "float"}"#).unwrap());
    s.rules.push(serde_json::from_str(r#"{"exe": "c.exe", "transparency": false}"#).unwrap());
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let ids: Vec<WindowId> = (1..=4).map(|i| h.spawn(i, &format!("{}.exe", ["a", "b", "c", "d"][i as usize - 1]))).collect();
    // Titles change before any title rule exists.
    for id in &ids {
        let mut info = h.info(*id);
        info.title = format!("Report {}", id.0);
        h.os.get_mut(id).unwrap().info.title = info.title.clone();
        h.event(Event::WindowTitleChanged(info));
    }
    for c in [
        "float-rule title \"Report 2\"",
        "ignore-rule exe d.exe",
        "manage-rule exe a.exe",
        "workspace-rule exe c.exe 0 3",
        "float-rule class AppClass",
    ] {
        h.cmd(c).unwrap();
        for id in &ids {
            if let Some(m) = h.wm.windows.get(id) {
                assert_eq!(m.rule, h.wm.rules.evaluate(&m.info), "after {c} for {id}");
            }
        }
    }
}

/// Verification of NEU-1 for a fullscreen window and for hot-plug.
#[test]
fn rv4_verify_fullscreen_window_follows_moved_workspace() {
    let mut h = Harness::dual();
    let a = h.spawn(1, "a.exe");
    h.spawn(2, "b.exe");
    h.click(a);
    h.os.get_mut(&a).unwrap().info.rect = Rect::new(0, 0, 1000, 800);
    set_fullscreen(&mut h, a, true);
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    h.cmd("move-workspace-to-monitor 1").unwrap();
    h.flush();
    assert_eq!(h.wm.monitor_for_rect(&h.rect(a)), Some(1), "{:?}", h.rect(a));
}

/// Verification of NEU-2 / NEU-5 together: restart with minimize-hiding keeps hidden windows on
/// their workspaces and user-minimized windows minimized.
#[test]
fn rv4_verify_restart_minimize_hiding() {
    let mut s = settings();
    s.general.window_hiding = HidingBehaviour::Minimize;
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.cmd("send-to-workspace 2").unwrap(); // c
    h.user_minimize(b);
    let session = h.wm.session();
    assert!(!session.hidden.contains(&b));
    assert!(session.hidden.contains(&c));
    let shutdown = h.wm.shutdown_effects();
    assert!(!shutdown.contains(&Effect::Show(b)));
    let alive: BTreeMap<WindowId, WindowInfo> = h.os.keys().map(|id| (*id, h.info(*id))).collect();
    let mut wm = WindowManager::new(s).unwrap();
    wm.handle_event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]), h.now);
    let orphans = wm.restore_session(&session, &alive);
    assert!(orphans.is_empty(), "{orphans:?}");
    assert_eq!(wm.locate(a).and_then(|l| l.workspace()), Some((0, 0)));
    assert_eq!(wm.locate(c).and_then(|l| l.workspace()), Some((0, 2)));
}

// --------------------------------------------------------------------------------------------
// Extended property test (review 4): the project's ext harness plus single-window cloaks (a
// window moved to another virtual desktop and back), application hides of parked windows and
// the iconic reports Windows sends for minimized windows. Additional oracles:
//  * a window its application hid is never shown by Tessera;
//  * a visible floating window keeps a sane size (>= 50x50, the smallest a test op produces);
//  * a visible, natively maximized, tiled window covers a whole monitor (Tessera never moves
//    a window that is still maximized into a tile).
// --------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Op4 {
    Ext(Op3),
    /// The window is moved to another virtual desktop (the user stays).
    Cloak(u8),
    /// The window comes back (moved back, or the user visits its desktop).
    Uncloak(u8),
    /// Windows reports a minimized window (a title change): iconic rectangle, IsZoomed false.
    IconicReport(u8),
}

fn op4() -> impl Strategy<Value = Op4> {
    prop_oneof![
        16 => op3().prop_map(Op4::Ext),
        1 => (0u8..12).prop_map(Op4::Cloak),
        1 => (0u8..12).prop_map(Op4::Uncloak),
        1 => (0u8..12).prop_map(Op4::IconicReport),
    ]
}

/// Ops a user performs on a window; impossible while the window is on another desktop.
const fn rv4_user_op_target(op: &Op3) -> Option<u8> {
    match op {
        Op3::Base(
            Op::Click(n)
            | Op::Minimize(n)
            | Op::Restore(n)
            | Op::Drag(n, ..)
            | Op::DragResize(n, ..)
            | Op::DpiDrag(n)
            | Op::Fullscreen(n),
        )
        | Op3::NativeMaximize(n)
        | Op3::NativeRestore(n) => Some(*n),
        _ => None,
    }
}

fn rv4_assert_app_hidden_stay_hidden(h: &Harness) {
    for id in h.app_hidden.difference(&h.ambiguous_app_hidden) {
        if let Some(o) = h.os.get(id) {
            assert!(!o.visible, "window {id} was hidden by its application but Tessera showed it");
        }
    }
}

fn rv4_assert_floating_sizes(h: &Harness) {
    for m in h.wm.monitors() {
        for ws in &m.workspaces {
            for f in &ws.floating {
                if let Some(o) = h.os.get(&f.id)
                    && o.visible
                    && !o.minimized
                    && !o.info.flags.maximized
                    && !o.info.flags.fullscreen
                {
                    assert!(
                        o.info.rect.width >= 50 && o.info.rect.height >= 50,
                        "floating window {} has the size {:?}",
                        f.id,
                        o.info.rect
                    );
                }
            }
        }
    }
}

fn rv4_assert_maximized_fill_monitor(h: &Harness) {
    for (id, o) in &h.os {
        if !(o.visible && !o.minimized && o.info.flags.maximized && !o.info.flags.cloaked) {
            continue;
        }
        if let Some(Location::Tiled { .. }) = h.wm.locate(*id) {
            assert!(
                h.wm.monitors().iter().any(|m| m.info.rect == o.info.rect),
                "maximized window {id} was moved into a tile: {:?}",
                o.info.rect
            );
        }
    }
}

/// `Op::SpawnBatched` of the base property test (shown and activated before reconciliation).
fn rv4_spawn_batched(h: &mut Harness, n: u8) {
    let id = w(u64::from(n) + 1);
    if h.os.contains_key(&id) {
        return;
    }
    h.deliver_pending_for(id);
    h.app_hidden.remove(&id);
    h.user_minimized.remove(&id);
    h.forget_executor_state(id);
    let exe = format!("app{n}.exe");
    let info = WindowInfo {
        id,
        title: format!("{exe} batched"),
        class: "AppClass".into(),
        exe,
        rect: Rect::new(100, 100, 400, 300),
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    h.os.insert(id, OsWindow { info, visible: true, minimized: false });
    h.foreground = Some(id);
    h.tick();
    let shown = h.info(id);
    h.wm.handle_event(Event::WindowShown(shown), h.now);
    let focused = h.info(id);
    h.wm.handle_event(Event::WindowFocused(Some(focused)), h.now);
    h.settle();
}

/// The daemon reports a location change of a managed, visible window as `WindowStateChanged`
/// when its maximized/fullscreen state differs from what the core stored (manager.rs on_raw,
/// LocationChanged). The base harness applies `Effect::Maximize`/`Unmaximize` without that
/// report; this models it after every operation.
fn rv4_report_state_changes(h: &mut Harness) {
    let ids: Vec<WindowId> = h.wm.managed_windows().collect();
    for id in ids {
        let Some(o) = h.os.get(&id) else { continue };
        if !o.visible || o.minimized || o.info.flags.cloaked {
            continue;
        }
        let Some(known) = h.wm.window_info(id).map(|i| (i.flags.maximized, i.flags.fullscreen)) else { continue };
        if known != (o.info.flags.maximized, o.info.flags.fullscreen) {
            let info = h.info(id);
            h.event(Event::WindowStateChanged(info));
        }
    }
}

/// Before the user changes the state of a window (maximizes or restores it), the daemon has
/// reported the state it is in now (`LocationChanged`, see `rv4_report_state_changes`): an
/// earlier change, such as Tessera's own unmaximize, reaches the core first. With delayed
/// echoes `rv4_report_state_changes` does not run after every operation.
fn report_state_before_user_change(h: &mut Harness, id: WindowId) {
    let Some(o) = h.os.get(&id) else { return };
    if !o.visible || o.minimized || o.info.flags.cloaked {
        return;
    }
    let now = (o.info.flags.maximized, o.info.flags.fullscreen);
    if h.wm.window_info(id).is_some_and(|i| (i.flags.maximized, i.flags.fullscreen) != now) {
        let info = h.info(id);
        h.event(Event::WindowStateChanged(info));
    }
}

/// Exclusion switches to look for further failures once the known ones are confirmed:
/// RV4_NO_ICONIC (no iconic reports), RV4_NO_RESTART, RV4_NO_CLOAK (no cloak ops and no desktop
/// round trips), RV4_NO_PARKED_APPHIDE (applications do not hide parked windows),
/// RV4_NO_MAXFILL (no "maximized windows fill their monitor" oracle).
fn rv4_off(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

/// `run_ops4_with` without delayed echoes, unless `RV4_DELAYS` is set.
fn run_ops4(hiding: HidingBehaviour, ops: &[Op4]) {
    run_ops4_with(hiding, ops, rv4_off("RV4_DELAYS"));
}

/// `run_ops4_with` with delayed echoes, batched spawns and time jumps, whatever the environment
/// says (the regression tests of cases found with delays).
fn run_ops4_delays(hiding: HidingBehaviour, ops: &[Op4]) {
    run_ops4_with(hiding, ops, true);
}

/// The extended property test; `delays`: `Op::Delay`, `Op::TimeJump` and `Op::SpawnBatched`
/// take effect (otherwise they are left out).
fn run_ops4_with(hiding: HidingBehaviour, ops: &[Op4], delays: bool) {
    let s = property_settings(hiding);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let mut tessera_hidden: BTreeSet<WindowId> = BTreeSet::new();
    for op in ops {
        let skip = match op {
            Op4::IconicReport(_) => rv4_off("RV4_NO_ICONIC"),
            Op4::Ext(Op3::Restart) => rv4_off("RV4_NO_RESTART"),
            Op4::Cloak(_) | Op4::Uncloak(_) | Op4::Ext(Op3::DesktopRoundTrip) => rv4_off("RV4_NO_CLOAK"),
            Op4::Ext(Op3::Base(Op::AppHide(n))) => {
                rv4_off("RV4_NO_PARKED_APPHIDE")
                    && h.os.get(&w(u64::from(*n) + 1)).is_some_and(|o| o.info.flags.cloaked)
            }
            Op4::Ext(Op3::Base(Op::Cmd(44))) => rv4_off("RV4_NO_PAUSE"),
            Op4::Ext(Op3::Base(Op::Monitors(_))) => {
                rv4_off("RV4_NO_MONITORS_WHILE_PARKED") && h.wm.windows.values().any(|m| m.parked.is_some())
            }
            _ => false,
        };
        if skip {
            continue;
        }
        match op {
            Op4::Ext(ext) => {
                // The user can only act on windows that are on screen or in the taskbar: not on
                // windows on another desktop, nor on windows their application hid.
                if let Some(n) = rv4_user_op_target(ext)
                    && h.os.get(&w(u64::from(n) + 1)).is_some_and(|o| o.info.flags.cloaked || !o.visible)
                {
                    continue;
                }
                match ext {
                    Op3::Base(Op::Delay(immediate)) if delays => {
                        if *immediate {
                            h.flush();
                        }
                        h.immediate = *immediate;
                    }
                    Op3::Base(Op::TimeJump) if delays => h.now += 3_000,
                    Op3::Base(Op::SpawnBatched(n)) if delays => rv4_spawn_batched(&mut h, *n),
                    Op3::Base(Op::Delay(_) | Op::TimeJump | Op::SpawnBatched(_)) => {}
                    Op3::Base(base) => run_one(&mut h, base),
                    Op3::NativeMaximize(n) => {
                        let id = w(u64::from(*n) + 1);
                        // A fullscreen window has no title bar to maximize it with.
                        if h.os_visible(id) && !h.os[&id].info.flags.maximized && !h.os[&id].info.flags.fullscreen {
                            report_state_before_user_change(&mut h, id);
                            let r = h.rect(id);
                            let m = rv3_monitor_rect_of(&h, &r)
                                .or_else(|| h.wm.monitors().iter().find(|m| m.info.primary).map(|m| m.info.rect))
                                .or_else(|| h.wm.monitors().first().map(|m| m.info.rect))
                                .unwrap_or(r);
                            let o = h.os.get_mut(&id).unwrap();
                            o.info.flags.maximized = true;
                            o.info.rect = m;
                            let info = h.info(id);
                            h.event(Event::WindowStateChanged(info));
                        }
                    }
                    Op3::NativeRestore(n) => {
                        let id = w(u64::from(*n) + 1);
                        if h.os_visible(id) && h.os[&id].info.flags.maximized {
                            report_state_before_user_change(&mut h, id);
                            h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                            let info = h.info(id);
                            h.event(Event::WindowStateChanged(info));
                        }
                    }
                    Op3::Reload => {
                        h.tick();
                        h.wm.update_settings(property_settings(hiding), h.now).unwrap();
                        h.settle();
                    }
                    Op3::Restart => rv3_restart(&mut h, hiding, &tessera_hidden),
                    Op3::DesktopRoundTrip => rv3_virtual_desktop_round_trip(&mut h),
                }
            }
            Op4::Cloak(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| !o.info.flags.cloaked) {
                    rv4_cloak(&mut h, id);
                }
            }
            Op4::Uncloak(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| o.info.flags.cloaked) {
                    rv4_uncloak(&mut h, id);
                }
            }
            Op4::IconicReport(n) => {
                let id = w(u64::from(*n) + 1);
                if h.wm.is_managed(id) && h.os.get(&id).is_some_and(|o| o.minimized) {
                    let mut info = rv4_iconic_info(&h, id);
                    info.title = format!("{} *", info.title);
                    h.os.get_mut(&id).unwrap().info.title.clone_from(&info.title);
                    h.event(Event::WindowTitleChanged(info));
                }
            }
        }
        if !h.immediate {
            // Echoes are pending: only the structural invariants hold at this point.
            h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
            continue;
        }
        rv4_report_state_changes(&mut h);
        for (id, v) in &h.wm.known_visible {
            if !*v && h.wm.windows.get(id).is_some_and(|m| m.minimized.is_none()) {
                tessera_hidden.insert(*id);
            }
        }
        tessera_hidden.retain(|id| h.os.get(id).is_some_and(|o| !o.visible || o.minimized));
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        h.assert_no_lost_windows();
        h.assert_user_intent();
        rv3_assert_tessera_minimized_are_managed(&h, hiding);
        rv4_assert_app_hidden_stay_hidden(&h);
        if !h.wm.is_paused() {
            h.assert_consistent();
            rv3_assert_maximized_on_own_monitor(&h);
            rv4_assert_floating_sizes(&h);
            if !rv4_off("RV4_NO_MAXFILL") {
                rv4_assert_maximized_fill_monitor(&h);
            }
        }
    }
    // Delayed echoes are delivered and a pause ends before the final checks.
    h.flush();
    if h.wm.is_paused() {
        let _ = h.cmd("toggle-pause");
    }
    h.flush();
    h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated at the end: {e}"));
    h.assert_consistent();
    h.assert_no_lost_windows();
    h.assert_user_intent();
    rv4_assert_app_hidden_stay_hidden(&h);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300),
        failure_persistence: None,
        .. ProptestConfig::default()
    })]

    #[test]
    fn rv4_random_sessions_ext_hide(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops4(HidingBehaviour::Hide, &ops);
    }

    #[test]
    fn rv4_random_sessions_ext_minimize(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops4(HidingBehaviour::Minimize, &ops);
    }

    /// With delayed echoes, batched spawns and time jumps (what `RV4_DELAYS` switches on for the
    /// two tests above), in every run.
    #[test]
    fn rv4_random_sessions_delays_hide(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops4_delays(HidingBehaviour::Hide, &ops);
    }

    #[test]
    fn rv4_random_sessions_delays_minimize(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops4_delays(HidingBehaviour::Minimize, &ops);
    }
}

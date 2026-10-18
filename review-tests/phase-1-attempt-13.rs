// Reviewer tests of phase 1, attempt 13, on `dev` at `2f7bee9` (rule key `scratchpad = true`).
//
// How to run: append `include!("../../../../review-tests/phase-1-attempt-13.rs");` at the end of
// `crates/core/src/wm/tests.rs` (after `include!("tests_scratchpad_rule.rs")`, whose helpers
// `scratchpad_rule` and `scratchpad_rule_harness` are used), then
// `cargo test -p tessera-core --release p1v13_`. Remove the line afterwards.
//
// Tests named `*_finding_*` document the behaviour behind a finding (they pass on the reviewed
// commit and describe what happens).

fn p1v13_geometry() -> Geometry {
    Geometry {
        x: Some(Length::Percent(10.0)),
        y: Some(Length::Px(0)),
        width: Length::Percent(80.0),
        height: Length::Percent(40.0),
    }
}

/// Spawned with delayed echoes (shown and activated before Tessera reconciles), with both hiding
/// behaviours: the window ends up hidden in the scratchpad and the focus stays on the editor.
#[test]
fn p1v13_ok_batched_spawn_stays_hidden_with_both_hiding_behaviours() {
    for hiding in [HidingBehaviour::Hide, HidingBehaviour::Minimize] {
        let mut s = settings();
        s.general.window_hiding = hiding;
        s.rules = vec![scratchpad_rule("term.exe")];
        let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
        let editor = h.spawn(1, "editor.exe");
        h.immediate = false;
        let term = w(2);
        let info = WindowInfo {
            id: term,
            title: "term".into(),
            class: "AppClass".into(),
            exe: "term.exe".into(),
            rect: Rect::new(100, 100, 400, 300),
            flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
            ..WindowInfo::default()
        };
        h.os.insert(term, OsWindow { info, visible: true, minimized: false });
        h.foreground = Some(term);
        h.tick();
        let shown = h.info(term);
        h.wm.handle_event(Event::WindowShown(shown), h.now);
        let focused = h.info(term);
        h.wm.handle_event(Event::WindowFocused(Some(focused)), h.now);
        h.settle();
        h.flush();
        h.immediate = true;
        h.settle();
        assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))), "{hiding:?}");
        assert!(!h.os_visible(term), "{hiding:?}: hidden");
        assert_eq!(h.focused(), Some(editor), "{hiding:?}: focus back on the editor");
        h.assert_consistent();
        h.wm.check_invariants().unwrap();
    }
}

/// The application shows its window a second time after Tessera hid it: hidden again, the focus
/// is not taken.
#[test]
fn p1v13_ok_second_show_after_hide_is_hidden_again() {
    let mut h = scratchpad_rule_harness(vec![scratchpad_rule("term.exe")]);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.os.get_mut(&term).unwrap().visible = true;
    h.notify(Echo::Shown(term));
    h.foreground = Some(term);
    h.notify(Echo::Focused(Some(term)));
    assert!(!h.os_visible(term));
    assert_eq!(h.focused(), Some(editor));
    h.assert_consistent();
}

/// Minimize and restore while shown: back as the visible scratchpad window.
#[test]
fn p1v13_ok_minimize_restore_and_virtual_desktop() {
    let mut h = scratchpad_rule_harness(vec![Rule { geometry: Some(p1v13_geometry()), ..scratchpad_rule("term.exe") }]);
    let _editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    h.user_minimize(term);
    assert!(h.wm.windows[&term].minimized.is_some());
    h.user_restore(term);
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
    assert!(h.os_visible(term));
    h.assert_consistent();
    // Moved to another virtual desktop and back.
    h.os.get_mut(&term).unwrap().info.flags.cloaked = true;
    let info = h.info(term);
    h.event(Event::WindowHidden(info));
    h.os.get_mut(&term).unwrap().info.flags.cloaked = false;
    let info = h.info(term);
    h.event(Event::WindowShown(info));
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
    h.assert_consistent();
    h.wm.check_invariants().unwrap();
}

/// Session round trip of a window the rule put in the scratchpad (never shown).
#[test]
fn p1v13_ok_session_roundtrip() {
    let rules = vec![scratchpad_rule("term.exe")];
    let mut h = scratchpad_rule_harness(rules.clone());
    let _editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    let session = h.wm.session();
    assert!(session.hidden.contains(&term));
    let mut h2 = scratchpad_rule_harness(rules);
    h2.os = h.os.clone();
    let alive: BTreeMap<WindowId, WindowInfo> = h2.os.keys().map(|k| (*k, h2.info(*k))).collect();
    assert!(h2.wm.restore_session(&session, &alive).is_empty());
    h2.settle();
    assert!(matches!(h2.wm.locate(term), Some(Location::Scratchpad(_))));
    assert!(!h2.os_visible(term));
    h2.assert_consistent();
}

/// A reload that adds a scratchpad rule does not move an already managed window.
#[test]
fn p1v13_ok_reload_does_not_move_managed_windows() {
    let mut h = Harness::single();
    let term = h.spawn(1, "term.exe");
    let mut s = settings();
    s.rules = vec![scratchpad_rule("term.exe")];
    h.wm.update_settings(s, h.now).unwrap();
    h.settle();
    assert!(matches!(h.wm.locate(term), Some(Location::Tiled { .. })));
    assert!(h.os_visible(term));
    h.assert_consistent();
}

/// Finding N1: the rule's geometry is also used for a window that `send-to-scratchpad` put there
/// and whose (float) rule only has a geometry.
#[test]
fn p1v13_finding_geometry_of_float_rule_used_for_send_to_scratchpad() {
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("float.exe".into())),
        geometry: Some(p1v13_geometry()),
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let f = h.spawn(1, "float.exe");
    h.cmd("send-to-scratchpad").unwrap();
    h.cmd("toggle-scratchpad").unwrap();
    let area = h.wm.monitor_area(0);
    assert_eq!(h.rect(f), p1v13_geometry().resolve(area), "rule geometry, not the [scratchpad] size");
    let sp = &h.wm.settings.scratchpad;
    assert_ne!(h.rect(f), area.centered(sp.width.resolve(area.width), sp.height.resolve(area.height)));
}

/// Finding N2: `focus-app` shows a scratchpad window that was never shown where its application
/// put it (here on the other monitor), not with the rule's geometry on the focused monitor.
#[test]
fn p1v13_finding_focus_app_shows_never_positioned_window_at_its_own_rect() {
    let mut s = settings();
    s.rules = vec![Rule { geometry: Some(p1v13_geometry()), ..scratchpad_rule("term.exe") }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let _editor = h.spawn(1, "editor.exe");
    let term = h.spawn_with(2, "term.exe", |i| i.rect = Rect::new(1200, 100, 400, 300));
    h.cmd("focus-app term.exe").unwrap();
    assert!(h.os_visible(term));
    assert_eq!(h.rect(term), Rect::new(1200, 100, 400, 300), "own rect, on monitor B");
    assert_ne!(h.rect(term), p1v13_geometry().resolve(h.wm.monitor_area(0)));
    h.assert_consistent();
}

/// Finding N3: a title that matches only after the window is managed (the example of the
/// documentation uses `title`) does not send it to the scratchpad, also with `enforce = "always"`.
#[test]
fn p1v13_finding_late_title_match_does_not_send_to_scratchpad() {
    let mut h = scratchpad_rule_harness(vec![Rule {
        title: Some(Matcher::Equals("Dropdown".into())),
        enforce: crate::rules::Enforce::Always,
        ..scratchpad_rule("term.exe")
    }]);
    let term = h.spawn_with(1, "term.exe", |i| i.title = "Windows PowerShell".into());
    assert!(matches!(h.wm.locate(term), Some(Location::Tiled { .. })));
    let mut info = h.info(term);
    info.title = "Dropdown".into();
    h.os.get_mut(&term).unwrap().info.title = "Dropdown".into();
    h.event(Event::WindowTitleChanged(info));
    assert!(h.wm.windows[&term].rule.scratchpad, "the rule matches now");
    assert!(matches!(h.wm.locate(term), Some(Location::Tiled { .. })), "but the window stays tiled");
}

fn p1v13_settings(hiding: HidingBehaviour) -> WmSettings {
    let mut s = property_settings(hiding);
    s.rules.push(scratchpad_rule("app3.exe"));
    s.rules.push(Rule { geometry: Some(p1v13_geometry()), ..scratchpad_rule("app5.exe") });
    s
}

fn p1v13_run(hiding: HidingBehaviour, ops: &[Op]) {
    let mut h = Harness::new(p1v13_settings(hiding), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    for op in ops {
        let fresh = match op {
            Op::Spawn(n) | Op::SpawnBatched(n) if *n == 3 || *n == 5 => !h.os.contains_key(&w(u64::from(*n) + 1)),
            _ => false,
        };
        match op {
            Op::Delay(immediate) => {
                if *immediate {
                    h.flush();
                }
                h.immediate = *immediate;
            }
            Op::TimeJump => h.now += 3_000,
            Op::SpawnBatched(n) => rv4_spawn_batched(&mut h, *n),
            other => run_one(&mut h, other),
        }
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        if h.immediate {
            h.assert_no_lost_windows();
            h.assert_user_intent();
            if !h.wm.is_paused() {
                h.assert_consistent();
                if let (true, Op::Spawn(n) | Op::SpawnBatched(n)) = (fresh, op) {
                    let id = w(u64::from(*n) + 1);
                    if h.wm.is_managed(id) {
                        assert!(matches!(h.wm.locate(id), Some(Location::Scratchpad(_))), "{op:?}");
                        assert!(!h.os_visible(id), "{op:?}: new scratchpad window shown");
                    }
                }
            }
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
    fn p1v13_ok_random_sessions_with_scratchpad_rules_hide(ops in proptest::collection::vec(op(), 1..80)) {
        p1v13_run(HidingBehaviour::Hide, &ops);
    }

    #[test]
    fn p1v13_ok_random_sessions_with_scratchpad_rules_minimize(ops in proptest::collection::vec(op(), 1..80)) {
        p1v13_run(HidingBehaviour::Minimize, &ops);
    }
}

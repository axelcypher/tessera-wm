// Tests of the phase 16 review, attempt 1 (`always_on_top`), adopted from
// `review-tests/phase-16-attempt-1.rs`; included by tests.rs after tests_topmost.rs (they use its
// helpers). The tests of P16-N1 to N3 check the fixed behaviour.

/// A reload with a rule of the user that ignores the window now: the window stays managed (only
/// a change of the community layer releases it), but no rule sets the key any more, so it gets
/// its own state back all the same.
#[test]
fn p16v1_reload_that_ignores_the_window_gives_its_state_back() {
    let mut s = settings();
    s.rules = vec![on_top_rule("pip.exe", true)];
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    let pip = h.spawn(1, "pip.exe");
    assert!(os_topmost(&h, pip));
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("pip.exe".into())),
        action: Some(crate::rules::RuleAction::Ignore),
        ..Rule::default()
    }];
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s.clone(), now).unwrap());
    assert_eq!(topmost_requests(&effects, pip), [false], "{effects:?}");
    assert!(!os_topmost(&h, pip));
    assert!(topmost_requests(&h.wm.shutdown_effects(), pip).is_empty());
}

/// While paused nothing is changed; resuming applies the rule (like the other decorations).
#[test]
fn p16v1_pause_defers_and_resume_applies() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    h.cmd("toggle-pause").unwrap();
    let pip = h.spawn(1, "pip.exe");
    assert!(!os_topmost(&h, pip), "paused: not touched");
    h.cmd("toggle-pause").unwrap();
    assert!(os_topmost(&h, pip), "resumed: applied");
    assert_eq!(topmost_requests(&h.wm.shutdown_effects(), pip), [false]);
}

/// Sticky and scratchpad windows get the state too (also while the scratchpad is hidden).
#[test]
fn p16v1_sticky_and_scratchpad_windows() {
    let sticky = Rule {
        exe: Some(Matcher::Equals("sticky.exe".into())),
        sticky: Some(true),
        always_on_top: Some(true),
        ..Rule::default()
    };
    let scratch = Rule {
        exe: Some(Matcher::Equals("scratch.exe".into())),
        scratchpad: Some(true),
        always_on_top: Some(true),
        ..Rule::default()
    };
    let mut h = on_top_harness(vec![sticky, scratch]);
    let a = h.spawn(1, "sticky.exe");
    let b = h.spawn(2, "scratch.exe");
    assert!(h.wm.is_managed(a) && h.wm.is_managed(b));
    assert!(os_topmost(&h, a));
    assert!(os_topmost(&h, b));
    let shutdown = h.wm.shutdown_effects();
    assert_eq!(topmost_requests(&shutdown, a), [false]);
    assert_eq!(topmost_requests(&shutdown, b), [false]);
}

/// A window its application hid keeps its entry; a reload without the rule while it is hidden
/// changes nothing yet, showing it again gives the state back.
#[test]
fn p16v1_app_hidden_window_gets_its_state_back_when_shown_after_the_rule_went_away() {
    let mut s = settings();
    s.rules = vec![on_top_rule("pip.exe", true)];
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    let pip = h.spawn(1, "pip.exe");
    h.app_hide(pip);
    s.rules.clear();
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s.clone(), now).unwrap());
    assert!(topmost_requests(&effects, pip).is_empty(), "{effects:?}");
    h.os.get_mut(&pip).unwrap().visible = true;
    h.app_hidden.remove(&pip);
    let info = h.info(pip);
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(info), now));
    assert!(h.wm.is_managed(pip));
    assert_eq!(topmost_requests(&effects, pip), [false], "{effects:?}");
    assert!(topmost_requests(&h.wm.shutdown_effects(), pip).is_empty());
}

/// A reused handle starts afresh: the new window (another program, topmost by itself) is left
/// alone and nothing is given back to it.
#[test]
fn p16v1_reused_handle_starts_afresh() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    h.destroy(pip);
    let other = h.spawn_with(1, "other.exe", |i| i.flags.topmost = true);
    assert_eq!(other, pip);
    assert!(os_topmost(&h, other));
    assert!(topmost_requests(&h.wm.shutdown_effects(), other).is_empty());
}

/// `SetWindowPos` with `SWP_ASYNCWINDOWPOS` is carried out by the window's thread later. Reports
/// read before that still show the old state; they are not taken for the application changing it
/// back (P16-N1), so a real change back by the application is corrected all the same.
#[test]
fn p16v1_stale_reports_do_not_use_up_the_corrections() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    // The request is still queued: three reports (location, title, focus) read the old state.
    for _ in 0..3 {
        h.os.get_mut(&pip).unwrap().info.flags.topmost = false;
        let info = h.info(pip);
        let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
        assert!(topmost_requests(&effects, pip).is_empty(), "stale: {effects:?}");
    }
    // Now the queued requests are carried out.
    h.os.get_mut(&pip).unwrap().info.flags.topmost = true;
    // One second later the application really drops the state, again and again.
    h.now += 1_000;
    let mut corrections = 0;
    for _ in 0..usize::from(TOPMOST_BURST_MAX) {
        corrections += topmost_requests(&app_sets_topmost(&mut h, pip, false), pip).len();
    }
    assert_eq!(corrections, usize::from(TOPMOST_BURST_MAX));
    assert!(os_topmost(&h, pip));
}

/// A report after the guard that still shows the old state is believed: the request did not work
/// (or the application changed it back at once), so Tessera asks again.
#[test]
fn p16v1_a_request_that_did_not_work_is_repeated_after_the_guard() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    h.os.get_mut(&pip).unwrap().info.flags.topmost = false;
    h.now += TOPMOST_GUARD_MS;
    let info = h.info(pip);
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
    assert_eq!(topmost_requests(&effects, pip), [true], "{effects:?}");
}

/// Windows: an owned window is always above its owner. `SetWindowPos(HWND_NOTOPMOST)` on an owned
/// window also takes the state from its owner; `HWND_TOPMOST` on the owner moves its owned
/// windows into the topmost band. A variant `always_on_top = false` for a dialog of a window with
/// `always_on_top = true` would never settle; `false` does not apply to owned windows (P16-N2):
/// the dialog follows its owner.
#[test]
fn p16v1_owned_dialog_follows_its_owner() {
    let mut s = settings();
    s.rules = vec![serde_json::from_str(
        r#"{"exe": "player.exe", "always_on_top": true, "action": "float",
            "windows": [{"title": {"contains": "Settings"}, "always_on_top": false, "action": "manage"}]}"#,
    )
    .unwrap()];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let main = h.spawn(1, "player.exe");
    assert!(os_topmost(&h, main));
    let dialog = w(2);
    // What Windows does with the requests, as far as the owner relation goes.
    let owner_rules = |h: &mut Harness, effects: &[Effect]| {
        for e in effects {
            match e {
                Effect::SetTopmost { window, topmost: true } if *window == main => {
                    h.os.get_mut(&dialog).unwrap().info.flags.topmost = true;
                }
                Effect::SetTopmost { window, topmost: false } if *window == dialog => {
                    h.os.get_mut(&main).unwrap().info.flags.topmost = false;
                }
                _ => {}
            }
        }
    };
    // The dialog of a topmost window opens in the topmost band (above its owner).
    let (_, effects) = show_capturing(&mut h, 2, "player.exe", |i| {
        i.title = "Settings".into();
        i.flags.owned = true;
        i.flags.topmost = true;
    });
    assert!(h.wm.is_managed(dialog), "the variant takes the owned dialog (action = \"manage\")");
    assert!(topmost_requests(&effects, dialog).is_empty(), "{effects:?}");
    owner_rules(&mut h, &effects);
    let mut requests = 0;
    for step in 0..60 {
        h.now += 1_000;
        let target = if step % 2 == 0 { main } else { dialog };
        let info = h.info(target);
        let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
        requests += effects.iter().filter(|e| matches!(e, Effect::SetTopmost { .. })).count();
        owner_rules(&mut h, &effects);
    }
    assert_eq!(requests, 0, "{requests} requests in one minute: the two windows keep switching each other");
    assert!(os_topmost(&h, main) && os_topmost(&h, dialog));
    let shutdown = h.wm.shutdown_effects();
    assert!(topmost_requests(&shutdown, dialog).is_empty(), "{shutdown:?}");
    assert_eq!(topmost_requests(&shutdown, main), [false], "{shutdown:?}");
}

/// docs/configuration.md: "An application that changes it back is corrected then, at most four
/// times within ten seconds". The first request does not count towards the limit (P16-N3).
#[test]
fn p16v1_four_corrections_within_the_period() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    let mut corrections = 0;
    for _ in 0..10 {
        corrections += topmost_requests(&app_sets_topmost(&mut h, pip, false), pip).len();
    }
    assert_eq!(corrections, 4, "the docs promise four corrections within ten seconds");
}

// Randomised sessions with an independent oracle. Each step is 10 s apart, so the limit of
// corrections never applies. Oracle (from the simulated OS and the configuration only):
// * after every step, every managed window of `a.exe` whose rule asks for a state has it;
// * windows of `b.exe` (no rule) are never changed by Tessera;
// * after the stop, every live window the application never changed has its initial state.

#[derive(Debug, Clone)]
enum P16Op {
    /// The application changes the state of window `i` and the window reports it.
    AppSet(usize, bool),
    /// Window `i` reports something (its title).
    Report(usize),
    /// A reload: the rule of `a.exe` asks for nothing (0), `true` (1) or `false` (2).
    Reload(u8),
    Unmanage(usize),
    Manage(usize),
    AppHide(usize),
    AppShow(usize),
    /// Window `i` is closed and a new window of the other program gets its handle.
    Reuse(usize, bool),
}

fn p16v1_op() -> impl Strategy<Value = P16Op> {
    let i = 0usize..4;
    prop_oneof![
        3 => (i.clone(), any::<bool>()).prop_map(|(i, b)| P16Op::AppSet(i, b)),
        2 => i.clone().prop_map(P16Op::Report),
        2 => (0u8..3).prop_map(P16Op::Reload),
        1 => i.clone().prop_map(P16Op::Unmanage),
        1 => i.clone().prop_map(P16Op::Manage),
        1 => i.clone().prop_map(P16Op::AppHide),
        1 => i.clone().prop_map(P16Op::AppShow),
        1 => (i, any::<bool>()).prop_map(|(i, b)| P16Op::Reuse(i, b)),
    ]
}

fn p16v1_settings(rule: u8) -> WmSettings {
    let mut s = settings();
    s.rules = match rule {
        1 => vec![on_top_rule("a.exe", true)],
        2 => vec![on_top_rule("a.exe", false)],
        _ => Vec::new(),
    };
    s
}

fn p16v1_run(initial: &[bool; 4], ops: &[P16Op]) {
    let mut rule = 1u8;
    let mut h = Harness::new(p16v1_settings(rule), vec![monitor("A", 0, 1000, 800)]);
    // Per handle: program, initial state, whether the application changed it.
    let mut meta: Vec<(&str, bool, bool)> = Vec::new();
    for (k, &top) in initial.iter().enumerate() {
        let exe = if k % 2 == 0 { "a.exe" } else { "b.exe" };
        h.spawn_with(k as u64 + 1, exe, |i| i.flags.topmost = top);
        meta.push((exe, top, false));
    }
    let id = |i: usize| w(i as u64 + 1);
    for op in ops {
        h.now += 10_000;
        match *op {
            P16Op::AppSet(i, on) => {
                if h.os.contains_key(&id(i)) {
                    meta[i].2 = true;
                    let _ = app_sets_topmost(&mut h, id(i), on);
                }
            }
            P16Op::Report(i) => {
                if h.os.get(&id(i)).is_some_and(|o| o.visible) {
                    let info = h.info(id(i));
                    let _ = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
                }
            }
            P16Op::Reload(r) => {
                rule = r;
                let s = p16v1_settings(r);
                let _ = effects_of(&mut h, |wm, now| wm.update_settings(s, now).unwrap());
            }
            P16Op::Unmanage(i) => {
                if h.wm.is_managed(id(i)) && h.os.get(&id(i)).is_some_and(|o| o.visible && !o.minimized) {
                    h.click(id(i));
                    let _ = h.cmd("unmanage");
                }
            }
            P16Op::Manage(i) => {
                if !h.wm.is_managed(id(i)) && h.os.get(&id(i)).is_some_and(|o| o.visible && !o.minimized) {
                    h.click(id(i));
                    let _ = h.cmd("manage");
                }
            }
            P16Op::AppHide(i) => {
                if h.wm.is_managed(id(i)) && h.os.get(&id(i)).is_some_and(|o| o.visible && !o.minimized) {
                    h.app_hide(id(i));
                }
            }
            P16Op::AppShow(i) => {
                if h.app_hidden.contains(&id(i)) {
                    h.os.get_mut(&id(i)).unwrap().visible = true;
                    h.app_hidden.remove(&id(i));
                    let info = h.info(id(i));
                    h.event(Event::WindowShown(info));
                }
            }
            P16Op::Reuse(i, top) => {
                if h.os.contains_key(&id(i)) {
                    h.destroy(id(i));
                }
                let exe = if meta[i].0 == "a.exe" { "b.exe" } else { "a.exe" };
                h.spawn_with(i as u64 + 1, exe, |w| w.flags.topmost = top);
                meta[i] = (exe, top, false);
            }
        }
        let want = match rule {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        };
        for (i, (exe, top, touched)) in meta.iter().enumerate() {
            let Some(o) = h.os.get(&id(i)) else { continue };
            if *exe == "a.exe"
                && h.wm.is_managed(id(i))
                && let Some(v) = want
            {
                assert_eq!(o.info.flags.topmost, v, "managed a.exe window {i} after {op:?}");
            }
            if *exe == "b.exe" && !touched {
                assert_eq!(o.info.flags.topmost, *top, "b.exe window {i} was changed by Tessera after {op:?}");
            }
        }
    }
    for e in h.wm.shutdown_effects() {
        if let Effect::SetTopmost { window, topmost } = e
            && let Some(o) = h.os.get_mut(&window)
        {
            o.info.flags.topmost = topmost;
        }
    }
    for (i, (_, top, touched)) in meta.iter().enumerate() {
        if let Some(o) = h.os.get(&id(i))
            && !touched
        {
            assert_eq!(o.info.flags.topmost, *top, "window {i} after the stop");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p16v1_random_always_on_top_sessions(
        initial in proptest::array::uniform4(any::<bool>()),
        ops in proptest::collection::vec(p16v1_op(), 1..40),
    ) {
        p16v1_run(&initial, &ops);
    }
}

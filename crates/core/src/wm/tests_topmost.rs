// Always on top by rule (`always_on_top`).
//
// Included by tests.rs (the tests use its private Harness). Run them with
// `cargo test -p tessera-core always_on_top`.

fn on_top_rule(exe: &str, on: bool) -> Rule {
    Rule { exe: Some(Matcher::Equals(exe.into())), always_on_top: Some(on), ..Rule::default() }
}

fn on_top_harness(rules: Vec<Rule>) -> Harness {
    let mut s = settings();
    s.rules = rules;
    Harness::new(s, vec![monitor("A", 0, 1000, 800)])
}

/// The always-on-top states requested for `w`, in order.
fn topmost_requests(effects: &[Effect], w: WindowId) -> Vec<bool> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::SetTopmost { window, topmost } if *window == w => Some(*topmost),
            _ => None,
        })
        .collect()
}

fn os_topmost(h: &Harness, w: WindowId) -> bool {
    h.os[&w].info.flags.topmost
}

/// The application changes the always-on-top state of its window (after Tessera's last request
/// was carried out); Tessera learns it from the window's next report (here: it gets the focus).
fn app_sets_topmost(h: &mut Harness, w: WindowId, on: bool) -> Vec<Effect> {
    h.now += TOPMOST_GUARD_MS;
    h.os.get_mut(&w).unwrap().info.flags.topmost = on;
    let info = h.info(w);
    effects_of(h, |wm, now| wm.handle_event(Event::WindowFocused(Some(info)), now))
}

/// A new window, with the effects of the reconciliation right after it was shown.
fn show_capturing(h: &mut Harness, id: u64, exe: &str, f: impl FnOnce(&mut WindowInfo)) -> (WindowId, Vec<Effect>) {
    let wid = w(id);
    let mut info = h_window_info(wid, exe);
    f(&mut info);
    h.os.insert(wid, OsWindow { info: info.clone(), visible: true, minimized: false });
    let effects = effects_of(h, |wm, now| wm.handle_event(Event::WindowShown(info), now));
    (wid, effects)
}

/// `always_on_top = true` makes the window always on top while it is managed; releasing it gives
/// it its own state back. Other windows are never touched.
#[test]
fn always_on_top_rules_set_the_state_and_give_it_back_on_release() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let other = h.spawn(1, "other.exe");
    let (pip, effects) = show_capturing(&mut h, 2, "pip.exe", |_| {});
    assert_eq!(topmost_requests(&effects, pip), [true], "{effects:?}");
    assert!(topmost_requests(&effects, other).is_empty(), "{effects:?}");
    assert!(os_topmost(&h, pip));
    assert!(!os_topmost(&h, other));

    // The next report confirms the state: nothing is requested again.
    let info = h.info(pip);
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
    assert!(topmost_requests(&effects, pip).is_empty(), "{effects:?}");

    h.click(pip);
    let effects = effects_of(&mut h, |wm, now| wm.execute(&Command::parse("unmanage").unwrap(), now).unwrap());
    assert!(!h.wm.is_managed(pip));
    assert_eq!(topmost_requests(&effects, pip), [false], "released: its own state is back: {effects:?}");
    assert!(!os_topmost(&h, pip));
    assert!(topmost_requests(&h.wm.shutdown_effects(), pip).is_empty(), "nothing left to give back");
}

/// `always_on_top = false` takes the state away from a window whose application made it always
/// on top; stopping Tessera gives it back.
#[test]
fn always_on_top_false_takes_it_away_until_tessera_stops() {
    let mut h = on_top_harness(vec![on_top_rule("overlay.exe", false)]);
    let (overlay, effects) = show_capturing(&mut h, 1, "overlay.exe", |i| i.flags.topmost = true);
    assert_eq!(topmost_requests(&effects, overlay), [false], "{effects:?}");
    assert!(!os_topmost(&h, overlay));
    let shutdown = h.wm.shutdown_effects();
    assert_eq!(topmost_requests(&shutdown, overlay), [true], "{shutdown:?}");
    assert!(topmost_requests(&h.wm.shutdown_effects(), overlay).is_empty(), "given back once");
}

/// A window that is in the requested state already, and a window without such a rule, are left
/// alone (also when Tessera stops).
#[test]
fn windows_in_the_requested_state_are_left_alone() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true), on_top_rule("plain.exe", false)]);
    let (pip, effects) = show_capturing(&mut h, 1, "pip.exe", |i| i.flags.topmost = true);
    assert!(topmost_requests(&effects, pip).is_empty(), "{effects:?}");
    let (plain, effects) = show_capturing(&mut h, 2, "plain.exe", |_| {});
    assert!(topmost_requests(&effects, plain).is_empty(), "{effects:?}");
    let (free, effects) = show_capturing(&mut h, 3, "free.exe", |i| i.flags.topmost = true);
    assert!(topmost_requests(&effects, free).is_empty(), "{effects:?}");
    assert!(h.wm.is_managed(free));
    let shutdown = h.wm.shutdown_effects();
    assert!(!shutdown.iter().any(|e| matches!(e, Effect::SetTopmost { .. })), "{shutdown:?}");
}

/// An application that changes the state back is corrected with the window's next report, and
/// what Tessera gives back later is the state the window had before Tessera first changed it.
#[test]
fn an_application_that_changes_it_back_is_corrected() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    assert!(os_topmost(&h, pip));
    let effects = app_sets_topmost(&mut h, pip, false);
    assert_eq!(topmost_requests(&effects, pip), [true], "{effects:?}");
    assert!(os_topmost(&h, pip));
    assert_eq!(topmost_requests(&h.wm.shutdown_effects(), pip), [false]);
}

/// No endless tug of war: within one period Tessera corrects an application that keeps changing
/// the state back only a few times (the first request does not count); after the period it
/// corrects it again.
#[test]
fn always_on_top_corrections_are_limited() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    let mut corrections = 0;
    for _ in 0..10 {
        corrections += topmost_requests(&app_sets_topmost(&mut h, pip, false), pip).len();
    }
    assert_eq!(corrections, usize::from(TOPMOST_BURST_MAX));
    assert!(!os_topmost(&h, pip), "the application keeps its state for now");
    h.now += TOPMOST_BURST_MS;
    let info = h.info(pip);
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowTitleChanged(info), now));
    assert_eq!(topmost_requests(&effects, pip), [true], "{effects:?}");
    assert!(os_topmost(&h, pip));
}

/// A configuration without the rule gives the window its own state back; a rule that asks for
/// the other state switches it.
#[test]
fn when_the_rules_change_the_window_gets_its_own_state_back() {
    let mut s = settings();
    s.rules = vec![on_top_rule("pip.exe", true)];
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    let pip = h.spawn(1, "pip.exe");
    assert!(os_topmost(&h, pip));

    s.rules = vec![on_top_rule("pip.exe", false)];
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s.clone(), now).unwrap());
    assert_eq!(topmost_requests(&effects, pip), [false], "{effects:?}");
    s.rules = vec![on_top_rule("pip.exe", true)];
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s.clone(), now).unwrap());
    assert_eq!(topmost_requests(&effects, pip), [true], "{effects:?}");

    s.rules.clear();
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s.clone(), now).unwrap());
    assert_eq!(topmost_requests(&effects, pip), [false], "{effects:?}");
    assert!(!os_topmost(&h, pip));
    assert!(topmost_requests(&h.wm.shutdown_effects(), pip).is_empty(), "nothing left to give back");
}

/// A window variant overrides the rule's state; windows on an inactive workspace are changed too.
#[test]
fn always_on_top_in_window_variants_and_on_hidden_workspaces() {
    let mut s = settings();
    s.general.default_workspaces = vec!["1".into(), "2".into()];
    s.rules = vec![serde_json::from_str(
        r#"{"exe": "player.exe", "always_on_top": true, "workspace": "2",
            "windows": [{"title": {"contains": "Settings"}, "always_on_top": false}]}"#,
    )
    .unwrap()];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let main = h.spawn(1, "player.exe");
    let dialog = h.spawn_with(2, "player.exe", |i| {
        i.title = "Settings".into();
        i.flags.topmost = true;
    });
    assert_eq!(h.workspace_of(main), Some((0, 1)));
    assert!(!h.os_visible(main), "on the inactive workspace");
    assert!(os_topmost(&h, main));
    assert!(!os_topmost(&h, dialog));
}

/// A destroyed window is not given back; a window its application hid (no longer managed, but
/// alive) is given back when Tessera stops.
#[test]
fn hidden_windows_are_given_back_destroyed_ones_are_not() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let gone = h.spawn(1, "pip.exe");
    let tray = h.spawn(2, "pip.exe");
    assert!(os_topmost(&h, gone) && os_topmost(&h, tray));
    h.destroy(gone);
    h.app_hide(tray);
    assert!(!h.wm.is_managed(tray));
    let shutdown = h.wm.shutdown_effects();
    assert!(topmost_requests(&shutdown, gone).is_empty(), "{shutdown:?}");
    assert_eq!(topmost_requests(&shutdown, tray), [false], "{shutdown:?}");
}

/// A window its application hid and showed again is managed again with what Tessera knew: it is
/// in the requested state already (no request), and still given back when it is released.
#[test]
fn a_window_shown_again_keeps_what_is_to_be_given_back() {
    let mut h = on_top_harness(vec![on_top_rule("pip.exe", true)]);
    let pip = h.spawn(1, "pip.exe");
    h.app_hide(pip);
    h.os.get_mut(&pip).unwrap().visible = true;
    h.app_hidden.remove(&pip);
    let info = h.info(pip);
    let effects = effects_of(&mut h, |wm, now| wm.handle_event(Event::WindowShown(info), now));
    assert!(h.wm.is_managed(pip));
    assert!(topmost_requests(&effects, pip).is_empty(), "{effects:?}");
    assert_eq!(topmost_requests(&h.wm.shutdown_effects(), pip), [false]);
}

/// After the rules switched the state back to the window's own, a later change starts afresh:
/// what is given back is the state the window has before that change (the daemon's recovery
/// list records the same).
#[test]
fn a_fresh_change_gives_back_the_state_of_that_moment() {
    let mut s = settings();
    s.rules = vec![on_top_rule("app.exe", true)];
    let mut h = Harness::new(s.clone(), vec![monitor("A", 0, 1000, 800)]);
    let app = h.spawn(1, "app.exe");
    assert!(os_topmost(&h, app));
    // The rule now asks for the window's own state: nothing is left to give back.
    s.rules = vec![on_top_rule("app.exe", false)];
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s.clone(), now).unwrap());
    assert_eq!(topmost_requests(&effects, app), [false], "{effects:?}");
    // Its application puts it on top; Tessera takes that away and gives it back when it stops.
    let effects = app_sets_topmost(&mut h, app, true);
    assert_eq!(topmost_requests(&effects, app), [false], "{effects:?}");
    assert_eq!(topmost_requests(&h.wm.shutdown_effects(), app), [true]);
}

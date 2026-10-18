// Rules with `scratchpad = true` (user request of 2026-10-18). Included at the end of `tests.rs`.

fn scratchpad_rule(exe: &str) -> Rule {
    Rule { exe: Some(Matcher::Equals(exe.into())), scratchpad: Some(true), ..Rule::default() }
}

fn scratchpad_rule_harness(rules: Vec<Rule>) -> Harness {
    let mut s = settings();
    s.rules = rules;
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    h
}

#[test]
fn scratchpad_rule_sends_new_windows_to_the_scratchpad() {
    let geometry = Geometry {
        x: Some(Length::Percent(10.0)),
        y: Some(Length::Px(0)),
        width: Length::Percent(80.0),
        height: Length::Percent(45.0),
    };
    let mut h =
        scratchpad_rule_harness(vec![Rule { geometry: Some(geometry.clone()), ..scratchpad_rule("term.exe") }]);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))), "{:?}", h.wm.locate(term));
    assert!(!h.os_visible(term), "hidden until toggle-scratchpad shows it");
    assert_eq!(h.focused(), Some(editor), "the focus stays where it was");
    assert_eq!(h.wm.monitors()[0].workspaces[0].containers().len(), 1, "no tile for the scratchpad window");
    h.assert_consistent();
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    assert_eq!(h.rect(term), geometry.resolve(h.wm.monitor_area(0)), "shown with the rule's geometry");
    assert_eq!(h.foreground, Some(term));
    h.cmd("toggle-scratchpad").unwrap();
    assert!(!h.os_visible(term));
    h.assert_consistent();
}

#[test]
fn scratchpad_rule_without_geometry_uses_the_scratchpad_size() {
    let mut h = scratchpad_rule_harness(vec![scratchpad_rule("term.exe")]);
    let term = h.spawn(1, "term.exe");
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
    h.cmd("toggle-scratchpad").unwrap();
    let area = h.wm.monitor_area(0);
    let s = &h.wm.settings.scratchpad;
    let expected = area.centered(s.width.resolve(area.width), s.height.resolve(area.height));
    assert_eq!(h.rect(term), expected);
    h.assert_consistent();
}

#[test]
fn scratchpad_rule_needs_manage_for_ignored_windows_and_loses_to_ignore() {
    let tool = |i: &mut WindowInfo| i.flags.tool_window = true;
    let mut h = scratchpad_rule_harness(vec![
        scratchpad_rule("plain.exe"),
        Rule { action: Some(RuleAction::Manage), ..scratchpad_rule("forced.exe") },
        Rule { action: Some(RuleAction::Ignore), ..scratchpad_rule("never.exe") },
    ]);
    let plain = h.spawn_with(1, "plain.exe", tool);
    assert!(!h.wm.is_managed(plain), "scratchpad decides where, not whether (like float)");
    let forced = h.spawn_with(2, "forced.exe", tool);
    assert!(matches!(h.wm.locate(forced), Some(Location::Scratchpad(_))), "manage takes the tool window");
    let never = h.spawn(3, "never.exe");
    assert!(!h.wm.is_managed(never), "ignore wins");
    h.assert_consistent();
}

#[test]
fn scratchpad_rule_wins_over_placement_and_always_enforcement() {
    let mut s = settings();
    s.monitors = vec![MonitorSettings {
        workspaces: vec![WorkspaceSettings::named("main"), WorkspaceSettings::named("other")],
        ..MonitorSettings::default()
    }];
    s.rules = vec![Rule {
        workspace: Some(WorkspaceRef::Name("other".into())),
        enforce: crate::rules::Enforce::Always,
        sticky: Some(true),
        action: Some(RuleAction::Tile),
        ..scratchpad_rule("term.exe")
    }];
    let mut h = Harness::single();
    h.wm.update_settings(s, h.now).unwrap();
    let term = h.spawn(1, "term.exe");
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
    h.cmd("toggle-scratchpad").unwrap();
    let mut info = h.info(term);
    info.title = "renamed".into();
    h.os.get_mut(&term).unwrap().info.title = "renamed".into();
    h.event(Event::WindowTitleChanged(info));
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))), "enforce = always does not pull it out");
    assert!(h.os_visible(term));
    h.assert_consistent();
}

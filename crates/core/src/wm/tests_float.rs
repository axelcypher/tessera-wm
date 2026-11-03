// `action = "float"` decides how a window is managed, not whether (reported by the user on
// 2026-10-17: Chrome's download bubble was squeezed into the corner of the "Media" monitor by
// an `exe`-wide float rule with a geometry). Included at the end of `tests.rs`.

/// The user's rule: Chrome floats with a fixed geometry on the "Chrome" workspace of the
/// "Media" monitor.
fn float_chrome_settings() -> WmSettings {
    let mut s = settings();
    s.monitors = vec![
        MonitorSettings { workspaces: vec![WorkspaceSettings::named("main")], ..MonitorSettings::default() },
        MonitorSettings {
            name: Some("Media".into()),
            workspaces: vec![WorkspaceSettings::named("Chrome")],
            ..MonitorSettings::default()
        },
    ];
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("chrome.exe".into())),
        action: Some(RuleAction::Float),
        geometry: Some(Geometry {
            x: Some(Length::Px(1)),
            y: Some(Length::Px(1)),
            width: Length::Px(99),
            height: Length::Px(99),
        }),
        monitor: Some(crate::rules::MonitorRef::Name("Media".into())),
        workspace: Some(WorkspaceRef::Name("Chrome".into())),
        ..Rule::default()
    }];
    s
}

/// The popups of an application with an `exe`-wide float rule (the download bubble: owned and
/// no-activate; a menu: a tool window; a notification without a title) stay unmanaged and are
/// not moved; the main window floats with the rule's geometry on the rule's monitor.
#[test]
fn a_float_rule_leaves_the_popups_of_the_application_alone() {
    let mut h = Harness::new(float_chrome_settings(), vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let main = h.spawn(1, "chrome.exe");
    assert!(h.wm.is_managed(main));
    assert!(matches!(h.wm.locate(main), Some(Location::Floating { monitor: 1, .. })), "{:?}", h.wm.locate(main));
    assert_eq!(h.rect(main), Rect::new(1001, 1, 99, 99), "the rule's geometry on the Media monitor");
    let at = Rect::new(600, 60, 360, 120);
    type Popup = (u64, fn(&mut WindowInfo));
    let popups: [Popup; 4] = [
        (2, |i| (i.flags.owned, i.flags.no_activate) = (true, true)),
        (3, |i| i.flags.tool_window = true),
        (4, |i| i.title = String::new()),
        (5, |i| (i.flags.caption, i.flags.resizable) = (false, false)),
    ];
    for (id, f) in popups {
        let p = h.spawn_with(id, "chrome.exe", |i| {
            i.rect = at;
            f(i);
        });
        assert!(!h.wm.is_managed(p), "popup {id} is managed");
        assert_eq!(h.rect(p), at, "popup {id} was moved");
    }
    h.assert_consistent();
}

/// A window the heuristics ignore is taken with `action = "manage"`; with a `geometry` (or
/// `sticky = true`) it floats.
#[test]
fn manage_with_a_geometry_floats_a_window_the_heuristics_ignore() {
    let mut s = settings();
    s.rules = vec![Rule {
        title: Some(Matcher::Equals("Picture in picture".into())),
        action: Some(RuleAction::Manage),
        geometry: Some(Geometry { x: Some(Length::Px(10)), y: Some(Length::Px(10)), width: Length::Px(300), height: Length::Px(200) }),
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let pip = h.spawn_with(1, "chrome.exe", |i| {
        i.title = "Picture in picture".into();
        i.flags.tool_window = true;
    });
    assert!(matches!(h.wm.locate(pip), Some(Location::Floating { .. })), "{:?}", h.wm.locate(pip));
    assert_eq!(h.rect(pip), Rect::new(10, 10, 300, 200));
    // `manage` without a geometry tiles it.
    let mut s = settings();
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("tool.exe".into())),
        action: Some(RuleAction::Manage),
        ..Rule::default()
    }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let tool = h.spawn_with(2, "tool.exe", |i| i.flags.tool_window = true);
    assert!(matches!(h.wm.locate(tool), Some(Location::Tiled { .. })), "{:?}", h.wm.locate(tool));
}

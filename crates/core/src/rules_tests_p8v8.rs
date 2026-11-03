// Tests of the phase 8 review, attempt 8 (`docs/reviews/phase-8-attempt-8.md`) and of the rule
// part of the phase 1 review, attempt 10, adopted from `review-tests/phase-8-attempt-8.rs`
// (included at the end of `mod tests` of `rules.rs`, whose helpers they use).
//
// The reviewer's `p8v8_bug_*` tests failed on `03af3c6` (P8v8-N1, P1v10-N1: a float rule, or
// only a `geometry`/`sticky`, replaced the action of a `manage` rule and with it the forced
// management); since `RuleOutcome::forced` they pass and are named after what they check.

/// A window the heuristics ignore (a tool window without `WS_EX_APPWINDOW`).
fn p8v8_tool_window(exe: &str) -> WindowInfo {
    let mut w = win(exe, "ToolClass", "Tool");
    w.flags.tool_window = true;
    w
}

fn p8v8_classify(rs: &RuleSet, w: &WindowInfo) -> Eligibility {
    classify(w, &rs.evaluate(w), ClassifyOptions::default())
}

fn p8v8_geometry() -> Geometry {
    Geometry { x: None, y: None, width: Length::Px(400), height: Length::Px(300) }
}

/// The community rules `manage` a window the heuristics would ignore (komorebi's `manage` list:
/// Everything, GOG Galaxy, Tabby, WeChat, conhost, ...). A float rule of yours for the
/// application (or only a `geometry`/`sticky = true`, which implies `float`) replaced the
/// community action, and the window was no longer managed at all. In komorebi a window in both
/// `manage_rules` and `floating_applications` is managed and floats; so it does again.
#[test]
fn p8v8_a_float_rule_of_yours_floats_a_window_the_community_manages() {
    let base = [exe_rule("x.exe", Some(RuleAction::Manage))];
    let w = p8v8_tool_window("x.exe");
    let rs = RuleSet::compile_layered(&base, &[]).unwrap();
    assert_eq!(p8v8_classify(&rs, &w), Eligibility::Tile, "community manage alone: tiled");
    let users = [
        exe_rule("x.exe", Some(RuleAction::Float)),
        Rule { geometry: Some(p8v8_geometry()), ..exe_rule("x.exe", None) },
        Rule { sticky: Some(true), ..exe_rule("x.exe", None) },
    ];
    for user in users {
        let rs = RuleSet::compile_layered(&base, std::slice::from_ref(&user)).unwrap();
        let o = rs.evaluate(&w);
        eprintln!("{user:?}: action {:?} -> {:?}", o.action, p8v8_classify(&rs, &w));
        assert_eq!(p8v8_classify(&rs, &w), Eligibility::Float, "{user:?}");
    }
}

/// The same within your own rules, and so for a komorebi configuration migrated with
/// `manage_rules` and `floating_applications` for the same window: `manage` and a later rule
/// with a `geometry` (implied `float`) left the window unmanaged, the other order floated it.
/// Both orders float it now.
#[test]
fn p8v8_manage_and_a_float_rule_float_the_window_in_either_order() {
    let w = p8v8_tool_window("x.exe");
    let manage = exe_rule("x.exe", Some(RuleAction::Manage));
    let float = exe_rule("x.exe", Some(RuleAction::Float));
    let placed = Rule { geometry: Some(p8v8_geometry()), ..exe_rule("x.exe", None) };
    let first_manage = RuleSet::compile(&[manage.clone(), placed.clone()]).unwrap();
    let first_placed = RuleSet::compile(&[placed, manage.clone()]).unwrap();
    let migrated = RuleSet::compile(&[manage, float]).unwrap();
    eprintln!(
        "manage, geometry: {:?}; geometry, manage: {:?}; manage, float (migrated): {:?}",
        p8v8_classify(&first_manage, &w),
        p8v8_classify(&first_placed, &w),
        p8v8_classify(&migrated, &w)
    );
    assert_eq!(p8v8_classify(&first_placed, &w), Eligibility::Float);
    assert_eq!(p8v8_classify(&first_manage, &w), Eligibility::Float);
    assert_eq!(p8v8_classify(&migrated, &w), Eligibility::Float);
}

/// The user's rule: Chrome's main window floats, its popups (download bubble, menus) stay
/// unmanaged; the `geometry`, `monitor` and `workspace` of the rule do not change that.
#[test]
fn p8v8_ok_the_float_rule_of_the_report_leaves_popups_alone() {
    let user = [Rule {
        geometry: Some(Geometry {
            x: Some(Length::Px(1)),
            y: Some(Length::Px(1)),
            width: Length::Px(99),
            height: Length::Px(99),
        }),
        monitor: Some(MonitorRef::Name("Media".into())),
        workspace: Some(WorkspaceRef::Name("Chrome".into())),
        ..exe_rule("chrome.exe", Some(RuleAction::Float))
    }];
    let rs = RuleSet::compile(&user).unwrap();
    let main = win("chrome.exe", "Chrome_WidgetWin_1", "New Tab - Google Chrome");
    assert_eq!(p8v8_classify(&rs, &main), Eligibility::Float);
    let mut bubble = win("chrome.exe", "Chrome_WidgetWin_1", "");
    (bubble.flags.popup, bubble.flags.tool_window, bubble.flags.owned) = (true, true, true);
    (bubble.flags.caption, bubble.flags.resizable) = (false, false);
    assert!(matches!(p8v8_classify(&rs, &bubble), Eligibility::Ignore(_)));
    // A popup with a title, but no-activate (a notification) or layered: also left alone.
    let mut toast = win("chrome.exe", "Chrome_WidgetWin_1", "Notification");
    toast.flags.no_activate = true;
    assert!(matches!(p8v8_classify(&rs, &toast), Eligibility::Ignore(_)));
    let mut layered = win("chrome.exe", "Chrome_WidgetWin_1", "Layered");
    layered.flags.layered = true;
    assert!(matches!(p8v8_classify(&rs, &layered), Eligibility::Ignore(_)));
    // The `manage` command still takes it.
    let forced = ClassifyOptions { forced: true, ..ClassifyOptions::default() };
    assert_eq!(classify(&bubble, &rs.evaluate(&bubble), forced), Eligibility::Float);
}

/// A float rule of yours that lifts a community `ignore` of a main window still floats it (the
/// heuristics manage it); for a window the heuristics ignore it changes nothing, as in komorebi.
#[test]
fn p8v8_ok_a_float_rule_lifting_a_community_ignore() {
    let base = [exe_rule("zoom.exe", Some(RuleAction::Ignore))];
    let user = [exe_rule("zoom.exe", Some(RuleAction::Float))];
    let rs = RuleSet::compile_layered(&base, &user).unwrap();
    assert_eq!(p8v8_classify(&rs, &win("zoom.exe", "ZPFrame", "Zoom")), Eligibility::Float);
    assert!(matches!(p8v8_classify(&rs, &p8v8_tool_window("zoom.exe")), Eligibility::Ignore(_)));
    // `manage` with `sticky = true` takes the tool window, floating.
    let user = [Rule { sticky: Some(true), ..exe_rule("zoom.exe", Some(RuleAction::Manage)) }];
    let rs = RuleSet::compile_layered(&base, &user).unwrap();
    assert_eq!(p8v8_classify(&rs, &p8v8_tool_window("zoom.exe")), Eligibility::Float);
}

/// An `ignore` of yours still wins over a `manage` of the community, and over one of your own.
#[test]
fn p8v8_an_ignore_wins_over_manage() {
    let w = p8v8_tool_window("x.exe");
    let base = [exe_rule("x.exe", Some(RuleAction::Manage))];
    let rs = RuleSet::compile_layered(&base, &[exe_rule("x.exe", Some(RuleAction::Ignore))]).unwrap();
    assert!(matches!(p8v8_classify(&rs, &w), Eligibility::Ignore(_)));
    let rs = RuleSet::compile(&[exe_rule("x.exe", Some(RuleAction::Manage)), exe_rule("x.exe", Some(RuleAction::Ignore))])
        .unwrap();
    assert!(matches!(p8v8_classify(&rs, &w), Eligibility::Ignore(_)));
    // `tile` does not force it (since the report of 2026-10-17 on VS Code's drag image): it only
    // says how a window the heuristics take is managed; with a `manage` of the community it tiles.
    let rs = RuleSet::compile(&[exe_rule("x.exe", Some(RuleAction::Tile))]).unwrap();
    assert!(matches!(p8v8_classify(&rs, &w), Eligibility::Ignore(_)));
    let rs = RuleSet::compile_layered(&base, &[exe_rule("x.exe", Some(RuleAction::Tile))]).unwrap();
    assert_eq!(p8v8_classify(&rs, &w), Eligibility::Tile);
}

// Tests of window variants (`[[rules.windows]]`), included into `rules::tests`.

fn parse_rules(text: &str) -> Vec<Rule> {
    #[derive(serde::Deserialize)]
    struct File {
        rules: Vec<Rule>,
    }
    toml::from_str::<File>(text).unwrap().rules
}

const OBSIDIAN: &str = r#"
[[rules]]
name = "Obsidian"
exe = "Obsidian.exe"
action = "tile"
workspace = "Notes"
enforce = "always"

[[rules.windows]]
name = "Settings"
title = { starts_with = "Einstellungen - " }
action = "float"
"#;

#[test]
fn a_variant_overrides_the_rule_for_its_windows() {
    let rs = RuleSet::compile(&parse_rules(OBSIDIAN)).unwrap();
    assert_eq!(rs.len(), 2, "the rule and its variant");
    let main = rs.evaluate(&win("Obsidian.exe", "Chrome_WidgetWin_1", "Vault - Obsidian"));
    assert_eq!((main.action, main.matched.clone()), (Some(RuleAction::Tile), vec![0]));
    let settings = rs.evaluate(&win("obsidian.exe", "Chrome_WidgetWin_1", "Einstellungen - Editor"));
    assert_eq!(settings.action, Some(RuleAction::Float));
    assert_eq!(settings.matched, vec![0, 1]);
    // Keys the variant does not set come from the rule.
    assert_eq!(settings.workspace, Some(WorkspaceRef::Name("Notes".into())));
    assert_eq!(settings.enforce, Enforce::Always);
    // Another application with such a title: the variant needs the rule's conditions too.
    assert!(rs.evaluate(&win("Code.exe", "x", "Einstellungen - x")).matched.is_empty());
    assert_eq!(rs.origin(1), Some((false, RuleOrigin { rule: 0, window: Some(0) })));
    assert_eq!(rs.origin(1).unwrap().1.path("rules"), "rules[0].windows[0]");
    assert_eq!(rs.get(1).unwrap().name.as_deref(), Some("Obsidian / Settings"));
}

#[test]
fn a_flat_rule_list_and_a_rule_with_variants_behave_alike() {
    let flat = parse_rules(
        r#"
[[rules]]
exe = "chrome.exe"
action = "tile"
monitor = "Media"
workspace = "Chrome"
[[rules]]
exe = "chrome.exe"
title = { contains = "YouTube" }
transparency = false
[[rules]]
exe = "chrome.exe"
title = { contains = "Twitch" }
transparency = false
border = false
"#,
    );
    let combined = parse_rules(
        r#"
[[rules]]
exe = "chrome.exe"
action = "tile"
monitor = "Media"
workspace = "Chrome"
[[rules.windows]]
title = { contains = "YouTube" }
transparency = false
[[rules.windows]]
title = { contains = "Twitch" }
transparency = false
border = false
"#,
    );
    let (a, b) = (RuleSet::compile(&flat).unwrap(), RuleSet::compile(&combined).unwrap());
    for title in ["New Tab", "YouTube", "Twitch", "YouTube clip on Twitch"] {
        let w = win("chrome.exe", "Chrome_WidgetWin_1", title);
        let (x, y) = (a.evaluate(&w), b.evaluate(&w));
        assert_eq!((x.action, x.monitor, x.workspace), (y.action, y.monitor, y.workspace), "{title}");
        assert_eq!((x.transparency, x.border, x.matched), (y.transparency, y.border, y.matched), "{title}");
    }
}

#[test]
fn inside_one_rule_the_last_action_wins_also_over_ignore() {
    let rs = RuleSet::compile(&parse_rules(
        r#"
[[rules]]
exe = "Foo.exe"
action = "ignore"
[[rules.windows]]
class = "FooMainWindow"
action = "tile"
"#,
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("Foo.exe", "FooMainWindow", "Foo")).action, Some(RuleAction::Tile));
    assert_eq!(rs.evaluate(&win("Foo.exe", "FooPopup", "Foo")).action, Some(RuleAction::Ignore));
    // Between different rules `ignore` still wins.
    let mut rules = parse_rules("[[rules]]\nexe = \"Foo.exe\"\naction = \"ignore\"\n");
    rules.extend(parse_rules("[[rules]]\nexe = \"Foo.exe\"\nclass = \"FooMainWindow\"\naction = \"tile\"\n"));
    let flat = RuleSet::compile(&rules).unwrap();
    assert_eq!(flat.evaluate(&win("Foo.exe", "FooMainWindow", "Foo")).action, Some(RuleAction::Ignore));
    // An ignore of another rule wins over the variant.
    let mut rules = parse_rules("[[rules]]\nclass = \"FooMainWindow\"\naction = \"ignore\"\n");
    rules.extend(parse_rules(
        "[[rules]]\nexe = \"Foo.exe\"\naction = \"ignore\"\n[[rules.windows]]\nclass = \"FooMainWindow\"\naction = \"tile\"\n",
    ));
    let other = RuleSet::compile(&rules).unwrap();
    assert_eq!(other.evaluate(&win("Foo.exe", "FooMainWindow", "Foo")).action, Some(RuleAction::Ignore));
}

#[test]
fn a_variant_with_another_action_ends_the_rules_manage() {
    let rs = RuleSet::compile(&parse_rules(
        r#"
[[rules]]
exe = "Tool.exe"
action = "manage"
[[rules.windows]]
title = { contains = "Palette" }
action = "float"
[[rules.windows]]
title = { contains = "Log" }
border = false
"#,
    ))
    .unwrap();
    let main = rs.evaluate(&win("Tool.exe", "C", "Tool"));
    assert!(main.forced);
    let palette = rs.evaluate(&win("Tool.exe", "C", "Palette"));
    assert_eq!((palette.action, palette.forced), (Some(RuleAction::Float), false));
    let log = rs.evaluate(&win("Tool.exe", "C", "Log"));
    assert_eq!((log.action, log.forced, log.border), (Some(RuleAction::Manage), true, false), "no action: the rule's");
}

#[test]
fn windows_match_first_applies_only_the_first_matching_variant() {
    let text = |mode: &str| {
        format!(
            r#"
[[rules]]
exe = "app.exe"
windows_match = "{mode}"
[[rules.windows]]
title = {{ contains = "Settings" }}
action = "float"
workspace = "A"
[[rules.windows]]
title = {{ contains = "Advanced" }}
workspace = "B"
border = false
"#
        )
    };
    let w = win("app.exe", "C", "Advanced Settings");
    let all = RuleSet::compile(&parse_rules(&text("all"))).unwrap().evaluate(&w);
    assert_eq!((all.workspace, all.border, all.matched), (Some(WorkspaceRef::Name("B".into())), false, vec![0, 1, 2]));
    let first = RuleSet::compile(&parse_rules(&text("first"))).unwrap();
    let o = first.evaluate(&w);
    assert_eq!((o.action, o.workspace, o.border), (Some(RuleAction::Float), Some(WorkspaceRef::Name("A".into())), true));
    assert_eq!(o.matched, vec![0, 1]);
    // The second variant still applies where the first does not match.
    let o = first.evaluate(&win("app.exe", "C", "Advanced"));
    assert_eq!((o.workspace, o.matched), (Some(WorkspaceRef::Name("B".into())), vec![0, 2]));
    // Written back: `windows_match = "all"` is the default and not written.
    let rules = parse_rules(&text("all"));
    let back = toml::to_string(&rules[0]).unwrap();
    assert!(!back.contains("windows_match") && back.contains("[[windows]]"), "{back}");
}

#[test]
fn a_variant_placement_key_carries_the_rules_placement() {
    let rs = RuleSet::compile(&parse_rules(
        r#"
[[rules]]
exe = "Discord.exe"
monitor = "Comms"
workspace = "Comms"
[[rules.windows]]
title = { contains = "Popout" }
enforce = "always"
[[rules.windows]]
title = { contains = "Call" }
monitor = 1
"#,
    ))
    .unwrap();
    let popout = rs.evaluate(&win("Discord.exe", "C", "Popout"));
    assert_eq!(popout.enforce, Enforce::Always);
    assert_eq!(popout.workspace, Some(WorkspaceRef::Name("Comms".into())));
    let call = rs.evaluate(&win("Discord.exe", "C", "Call"));
    assert_eq!((call.monitor, call.workspace), (Some(MonitorRef::Index(1)), Some(WorkspaceRef::Name("Comms".into()))));
    assert_eq!(call.enforce, Enforce::Initial);
}

#[test]
fn variant_errors_name_the_rule_and_the_variant() {
    let e = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"a.exe\"\n[[rules]]\nname = \"B\"\nexe = \"b.exe\"\n[[rules.windows]]\nname = \"Dialogs\"\naction = \"float\"\n",
    ))
    .unwrap_err();
    assert!(matches!(e, RuleError::NoWindowCondition { index: 1, .. }), "{e:?}");
    assert_eq!(
        e.to_string(),
        "rule 1 (B), windows[0] (Dialogs): the window variant has no condition (set class or title)"
    );
    let e = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"b.exe\"\n[[rules.windows]]\ntitle = \"x\"\n[[rules.windows]]\ntitle = { regex = \"(\" }\n",
    ))
    .unwrap_err();
    assert!(e.to_string().starts_with("rule 0, windows[1]: invalid title regex"), "{e}");
    // A variant cannot name another application.
    let bad = toml::from_str::<toml::Table>("[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\nexe = \"b.exe\"\n").unwrap();
    assert!(bad["rules"].clone().try_into::<Vec<Rule>>().is_err());
}

#[test]
fn a_variant_lifts_a_community_ignore_like_a_flat_rule() {
    let community = [Rule {
        name: Some("Zoom".into()),
        exe: Some(Matcher::Equals("Zoom.exe".into())),
        action: Some(RuleAction::Ignore),
        ..Rule::default()
    }];
    let user = parse_rules(
        "[[rules]]\nexe = \"Zoom.exe\"\n[[rules.windows]]\ntitle = { contains = \"Meeting\" }\naction = \"float\"\n",
    );
    let mut rs = RuleSet::compile_layered(&community, &user).unwrap();
    assert_eq!(rs.evaluate(&win("Zoom.exe", "C", "Zoom Meeting")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("Zoom.exe", "C", "Zoom")).action, Some(RuleAction::Ignore));
    // Runtime rules are appended after the variants; they are rules of their own.
    assert_eq!(rs.len(), 3);
    rs.push(&exe_rule("Zoom.exe", Some(RuleAction::Tile))).unwrap();
    assert_eq!(rs.origin(3), Some((false, RuleOrigin { rule: 1, window: None })));
}

#[test]
fn a_skipped_untrusted_rule_with_variants_leaves_nothing_behind() {
    let budget = Budget {
        pattern_len: 8,
        regex_size: 1 << 16,
        regex_dfa_size: 1 << 16,
        conditions_per_rule: 4,
        conditions: 100,
        regexes: 10,
        compiled_size: 1 << 20,
    };
    let rules = parse_rules(
        "[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\ntitle = \"this title is too long\"\naction = \"float\"\n",
    );
    let mut layer = RuleLayer::default();
    let e = layer.push_within(&rules[0], &budget).unwrap_err();
    assert!(matches!(e, RuleError::OverBudget { layer: false, .. }), "{e:?}");
    assert_eq!((layer.len(), layer.entries()), (0, 0));
}

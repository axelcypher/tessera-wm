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
    assert_eq!(
        (o.action, o.workspace, o.border),
        (Some(RuleAction::Float), Some(WorkspaceRef::Name("A".into())), true)
    );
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
        "rule 1 (B), windows[0] (Dialogs): the window variant has no condition (set class, title or path)"
    );
    let e = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"b.exe\"\n[[rules.windows]]\ntitle = \"x\"\n[[rules.windows]]\ntitle = { regex = \"(\" }\n",
    ))
    .unwrap_err();
    assert!(e.to_string().starts_with("rule 0, windows[1]: invalid title regex"), "{e}");
    // A variant cannot name another application.
    let bad =
        toml::from_str::<toml::Table>("[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\nexe = \"b.exe\"\n").unwrap();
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

// Alternatives: `{ any = [...] }`, `match = "any"` and conditions on the path of a variant.

#[test]
fn any_of_a_condition_matches_each_alternative() {
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"chrome.exe\"\n[[rules.windows]]\nname = \"Video\"\n\
         title = { any = [{ contains = \"YouTube\" }, { contains = \"Twitch\" }, \"Netflix\"] }\ntransparency = false\n",
    ))
    .unwrap();
    assert_eq!(rs.len(), 4, "the rule and one flat rule per alternative");
    for (title, video) in [("YouTube - Song", true), ("Twitch", true), ("netflix", true), ("Netflix - Show", false)] {
        let o = rs.evaluate(&win("chrome.exe", "C", title));
        assert_eq!(!o.transparency, video, "{title}");
    }
    // Every flat rule of the variant comes from it.
    assert!((1..4).all(|i| rs.origin(i).is_some_and(|(_, o)| o.window == Some(0))));
    // An `any` of the rule's own conditions, also nested in a list of conditions.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"a.exe\"\ntitle = [{ starts_with = \"A\" }, { any = [{ ends_with = \"1\" }, { ends_with = \"2\" }] }]\n\
         action = \"float\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "C", "A 2")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("a.exe", "C", "B 2")).action, None);
    assert_eq!(rs.evaluate(&win("a.exe", "C", "A 3")).action, None);
    // Written back as it was read.
    let rules = parse_rules("[[rules]]\nexe = \"a.exe\"\ntitle = { any = [\"x\", { contains = \"y\" }] }\n");
    assert!(
        toml::to_string(&rules[0]).unwrap().contains("[title]\nany = ["),
        "{}",
        toml::to_string(&rules[0]).unwrap()
    );
}

#[test]
fn match_any_needs_one_of_the_conditions() {
    // A variant: its class or its title.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"app.exe\"\naction = \"tile\"\n[[rules.windows]]\nmatch = \"any\"\nclass = \"#32770\"\n\
         title = { starts_with = \"Preferences\" }\naction = \"float\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("app.exe", "#32770", "Save")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("app.exe", "Main", "Preferences - x")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("app.exe", "Main", "Editor")).action, Some(RuleAction::Tile));
    // Both match: the same keys twice, the same outcome.
    let o = rs.evaluate(&win("app.exe", "#32770", "Preferences"));
    assert_eq!((o.action, o.matched.len()), (Some(RuleAction::Float), 3));
    // The rule: its exe in any case, then one of its other conditions.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"app.exe\"\nmatch = \"any\"\nclass = \"Popup\"\ntitle = \"Palette\"\naction = \"float\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("app.exe", "Popup", "x")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("app.exe", "Main", "Palette")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("other.exe", "Popup", "Palette")).action, None, "the exe must match");
    assert_eq!(rs.evaluate(&win("app.exe", "Main", "x")).action, None);
    // With `windows_match = "first"`, a variant that matches by two alternatives is one variant.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"app.exe\"\nwindows_match = \"first\"\n[[rules.windows]]\nmatch = \"any\"\nclass = \"D\"\ntitle = \"T\"\n\
         workspace = \"A\"\n[[rules.windows]]\ntitle = \"T\"\nworkspace = \"B\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("app.exe", "D", "T")).workspace, Some(WorkspaceRef::Name("A".into())));
    assert_eq!(rs.evaluate(&win("app.exe", "X", "T")).workspace, Some(WorkspaceRef::Name("A".into())));
}

#[test]
fn a_variant_can_narrow_by_the_path() {
    let mut w = win("java.exe", "SunAwtFrame", "IDE");
    w.path = r"C:\Program Files\JetBrains\IDEA\jbr\bin\java.exe".into();
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"java.exe\"\naction = \"float\"\n[[rules.windows]]\npath = { contains = '\\JetBrains\\' }\n\
         action = \"tile\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&w).action, Some(RuleAction::Tile));
    w.path = r"C:\Tools\Minecraft\java.exe".into();
    assert_eq!(rs.evaluate(&w).action, Some(RuleAction::Float));
    // The path alone is a condition of a variant.
    assert!(RuleSet::compile(&parse_rules("[[rules]]\nexe = \"a.exe\"\n[[rules.windows]]\npath = \"x\"\n")).is_ok());
}

#[test]
fn too_many_alternatives_are_an_error() {
    let any = |n: usize| (0..n).map(|i| format!("\"t{i}\"")).collect::<Vec<_>>().join(", ");
    // 8 × 8 = 64 flat rules of the rule are accepted (with the rule itself: not more).
    let ok = format!("[[rules]]\nexe = \"a.exe\"\ntitle = [{{ any = [{}] }}, {{ any = [{}] }}]\n", any(8), any(8));
    assert_eq!(RuleSet::compile(&parse_rules(&ok)).unwrap().len(), 64);
    let too_many =
        format!("[[rules]]\nexe = \"a.exe\"\ntitle = [{{ any = [{}] }}, {{ any = [{}] }}]\n", any(9), any(8));
    let e = RuleSet::compile(&parse_rules(&too_many)).unwrap_err();
    assert!(matches!(e, RuleError::TooManyAlternatives { index: 0, .. }), "{e:?}");
    // A pathological nesting is refused early, without building the combinations.
    let deep = format!(
        "[[rules]]\nexe = \"a.exe\"\ntitle = [{}]\n",
        vec![format!("{{ any = [{}] }}", any(10)); 12].join(", ")
    );
    assert!(matches!(RuleSet::compile(&parse_rules(&deep)), Err(RuleError::TooManyAlternatives { .. })));
    // An empty `any` is an empty list.
    let e = RuleSet::compile(&parse_rules("[[rules]]\nexe = \"a.exe\"\ntitle = { any = [] }\n")).unwrap_err();
    assert!(matches!(e, RuleError::EmptyList { .. }), "{e:?}");
}

// App groups (`apps = [...]`).

const CHAT: &str = r#"
[[rules]]
name = "Chat"
apps = ["Discord.exe", { exe = "slack.exe", class = "Chrome_WidgetWin_1" }]
action = "tile"
workspace = "Comms"
stack = "chat"

[[rules.windows]]
title = { contains = "Call" }
action = "float"
"#;

#[test]
fn a_group_shares_its_settings_and_variants_with_its_apps() {
    let rs = RuleSet::compile(&parse_rules(CHAT)).unwrap();
    assert_eq!(rs.len(), 4, "two apps, each with the variant");
    let discord = rs.evaluate(&win("Discord.exe", "Chrome_WidgetWin_1", "Discord"));
    assert_eq!((discord.action, discord.stack.as_deref()), (Some(RuleAction::Tile), Some("chat")));
    assert_eq!(discord.workspace, Some(WorkspaceRef::Name("Comms".into())));
    let call = rs.evaluate(&win("slack.exe", "Chrome_WidgetWin_1", "Call with Pat"));
    assert_eq!(call.action, Some(RuleAction::Float));
    // Slack only with its class (the member's own condition).
    assert!(rs.evaluate(&win("slack.exe", "Other", "Slack")).matched.is_empty());
    assert!(rs.evaluate(&win("Telegram.exe", "x", "Telegram")).matched.is_empty());
    assert_eq!(rs.origin(0), Some((false, RuleOrigin { rule: 0, window: None })));
    // Written back as it was read.
    let rules = parse_rules(CHAT);
    let back = toml::to_string(&rules[0]).unwrap();
    assert!(back.contains("apps = [\"Discord.exe\", { exe = \"slack.exe\""), "{back}");
}

#[test]
fn an_apps_own_rule_wins_over_its_group_wherever_it_stands() {
    let group = "[[rules]]\napps = [\"Discord.exe\", \"Telegram.exe\"]\naction = \"ignore\"\nworkspace = \"Comms\"\nborder = false\n";
    let own = "[[rules]]\nexe = \"Discord.exe\"\naction = \"tile\"\nworkspace = \"Main\"\n";
    for text in [format!("{group}{own}"), format!("{own}{group}")] {
        let rs = RuleSet::compile(&parse_rules(&text)).unwrap();
        let d = rs.evaluate(&win("Discord.exe", "C", "Discord"));
        assert_eq!(d.action, Some(RuleAction::Tile), "the group's ignore gives way: {text}");
        assert_eq!(d.workspace, Some(WorkspaceRef::Name("Main".into())), "{text}");
        assert!(!d.border, "keys the own rule does not set come from the group: {text}");
        assert_eq!(rs.evaluate(&win("Telegram.exe", "C", "T")).action, Some(RuleAction::Ignore));
        // The origins keep the configured positions.
        let paths: Vec<String> = d.matched.iter().filter_map(|&i| rs.origin(i)).map(|(_, o)| o.path("rules")).collect();
        assert_eq!(paths.len(), 2, "{paths:?}");
    }
    // The app's own ignore wins over the group's action; a group's manage gives way as well.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\nexe = \"Discord.exe\"\naction = \"ignore\"\n[[rules]]\napps = [\"Discord.exe\"]\naction = \"manage\"\n",
    ))
    .unwrap();
    let d = rs.evaluate(&win("Discord.exe", "C", "Discord"));
    assert_eq!((d.action, d.forced), (Some(RuleAction::Ignore), false));
    // Groups among themselves: file order, and `ignore` wins between them as between rules.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\napps = [\"a.exe\"]\nworkspace = \"One\"\n[[rules]]\napps = [\"a.exe\"]\nworkspace = \"Two\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "C", "A")).workspace, Some(WorkspaceRef::Name("Two".into())));
}

#[test]
fn group_errors_name_the_rule_and_the_app() {
    let e =
        RuleSet::compile(&parse_rules("[[rules]]\nname = \"G\"\nexe = \"x.exe\"\napps = [\"a.exe\"]\n")).unwrap_err();
    assert!(matches!(e, RuleError::GroupWithConditions { index: 0, .. }), "{e:?}");
    let e =
        RuleSet::compile(&parse_rules("[[rules]]\nexe = \"y.exe\"\n[[rules]]\napps = [\"a.exe\", {}]\n")).unwrap_err();
    assert_eq!(e.to_string(), "rule 1: apps[1] has no condition (set exe, class, title or path)");
    // A group's apps count towards the limit of alternatives.
    let many: Vec<String> = (0..65).map(|i| format!("\"a{i}.exe\"")).collect();
    let e = RuleSet::compile(&parse_rules(&format!("[[rules]]\napps = [{}]\n", many.join(", ")))).unwrap_err();
    assert!(matches!(e, RuleError::TooManyAlternatives { .. }), "{e:?}");
    // An app with alternatives of its own.
    let rs = RuleSet::compile(&parse_rules(
        "[[rules]]\napps = [{ exe = \"a.exe\", match = \"any\", class = \"X\", title = \"Y\" }]\naction = \"float\"\n",
    ))
    .unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "Q", "Y")).action, Some(RuleAction::Float));
    assert_eq!(rs.evaluate(&win("a.exe", "Q", "Z")).action, None);
}

/// P15v6-N2: a wrong key in an app of a group is named in the error.
#[test]
fn a_wrong_key_in_a_group_app_is_named() {
    #[derive(Debug, serde::Deserialize)]
    struct File {
        #[allow(dead_code)]
        rules: Vec<Rule>,
    }
    let e = toml::from_str::<File>("[[rules]]\napps = [\"a.exe\", { exe = \"b.exe\", titel = \"x\" }]\n").unwrap_err();
    assert!(e.to_string().contains("titel"), "{e}");
    let e = toml::from_str::<File>("[[rules]]\napps = [1]\n").unwrap_err();
    assert!(e.to_string().contains("an executable name or a table of conditions"), "{e}");
}

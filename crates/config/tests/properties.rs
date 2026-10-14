//! Property based tests: serialization roundtrips, validation and parsing never panic, hotkey
//! parsing is canonical.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;
use tessera_config::hotkey::{Hotkey, Key};
use tessera_config::{Actions, Config, parse_str, validate};
use tessera_core::Command;
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, WorkspaceRef};
use tessera_core::settings::{MonitorMatch, MonitorSettings, WorkspaceSettings};

const COMMANDS: &[&str] = &[
    "focus left",
    "move right",
    "focus-workspace 1",
    "move-to-workspace 2",
    "toggle-float",
    "toggle-monocle",
    "retile",
    "resize-axis horizontal increase",
    "change-layout bsp",
    "focus-named-workspace \"my web\"",
    "exec \"C:\\Program Files\\app.exe\" --flag",
    "cycle-layout next",
];

fn name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9 _-]{0,10}"
}

fn matcher() -> impl Strategy<Value = Matcher> {
    prop_oneof![
        "[a-zA-Z0-9_.]{1,12}".prop_map(Matcher::Equals),
        ("[a-zA-Z0-9 ]{1,12}", any::<bool>(), any::<bool>()).prop_map(|(s, negate, case_sensitive)| Matcher::Pattern(
            Pattern { contains: Some(s), negate, case_sensitive, ..Pattern::default() }
        )),
        "[a-zA-Z0-9]{1,8}"
            .prop_map(|s| Matcher::Pattern(Pattern { regex: Some(format!("^{s}")), ..Pattern::default() })),
    ]
}

fn rule() -> impl Strategy<Value = Rule> {
    (
        prop::option::of(name()),
        prop::option::of(matcher()),
        prop::option::of(matcher()),
        prop::option::of(prop::sample::select(vec![
            RuleAction::Ignore,
            RuleAction::Manage,
            RuleAction::Float,
            RuleAction::Tile,
        ])),
        prop::option::of(prop_oneof![(0usize..5).prop_map(WorkspaceRef::Index), name().prop_map(WorkspaceRef::Name)]),
    )
        .prop_map(|(name, exe, title, action, workspace)| Rule {
            name,
            exe: exe.or(Some(Matcher::Equals("x.exe".into()))),
            title,
            action,
            workspace,
            ..Rule::default()
        })
}

fn hotkey() -> impl Strategy<Value = Hotkey> {
    let keys = Key::all_names();
    (prop::sample::select(keys), any::<[bool; 4]>()).prop_map(|(key, mods)| {
        let mut text = String::new();
        for (on, m) in mods.iter().zip(["alt", "ctrl", "shift", "win"]) {
            if *on {
                text.push_str(m);
                text.push('+');
            }
        }
        text.push_str(key);
        text.parse::<Hotkey>().unwrap()
    })
}

fn actions() -> impl Strategy<Value = Actions> {
    prop_oneof![
        prop::sample::select(COMMANDS).prop_map(|c| Actions::One(Command::parse(c).unwrap())),
        prop::collection::vec(prop::sample::select(COMMANDS), 1..4)
            .prop_map(|v| Actions::Many(v.iter().map(|c| Command::parse(c).unwrap()).collect())),
    ]
}

fn config() -> impl Strategy<Value = Config> {
    (
        (1i32..2000, any::<bool>(), any::<bool>(), prop::collection::vec(name(), 1..5)),
        (0i32..100, 0i32..100, any::<bool>()),
        prop::collection::vec(
            (prop::option::of(name()), prop::option::of("[A-Z0-9]{4,8}"), prop::collection::vec(name(), 0..4)),
            0..3,
        ),
        prop::collection::vec(rule(), 0..6),
        prop::collection::btree_map(hotkey(), actions(), 0..6),
        (16u32..100, any::<bool>(), "[a-zA-Z ]{1,20}"),
    )
        .prop_map(|(general, layout, monitors, rules, bindings, bar)| {
            let mut cfg = Config::default();
            (cfg.general.resize_delta, cfg.general.focus_follows_mouse, cfg.general.mouse_follows_focus) =
                (general.0, general.1, general.2);
            cfg.general.default_workspaces = general.3;
            (cfg.layout.container_padding, cfg.layout.workspace_padding, cfg.layout.scale_with_dpi) = layout;
            cfg.monitors = monitors
                .into_iter()
                .map(|(alias, serial, workspaces)| MonitorSettings {
                    name: alias,
                    matcher: MonitorMatch { serial, ..MonitorMatch::default() },
                    workspaces: workspaces.into_iter().map(WorkspaceSettings::named).collect(),
                    ..MonitorSettings::default()
                })
                .collect();
            cfg.rules = rules;
            cfg.hotkeys.bindings = bindings.into_iter().map(|(k, v)| (k.to_string(), v.into())).collect();
            (cfg.bar.height, cfg.bar.enabled, cfg.bar.font_family) = bar;
            cfg
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn config_roundtrips_through_minimal_and_full_toml(cfg in config()) {
        let minimal = cfg.to_minimal_toml().unwrap();
        prop_assert_eq!(&parse_str(&minimal, "minimal").unwrap(), &cfg, "{}", minimal);
        let full = cfg.to_toml().unwrap();
        prop_assert_eq!(&parse_str(&full, "full").unwrap(), &cfg);
    }

    #[test]
    fn validation_never_panics(cfg in config(), delta in any::<i32>(), padding in any::<i32>(), alpha in any::<u8>()) {
        let mut cfg = cfg;
        cfg.general.resize_delta = delta;
        cfg.layout.container_padding = padding;
        cfg.transparency.alpha = alpha;
        cfg.bar.font_size = f32::from_bits(delta as u32);
        let _ = validate(&cfg);
    }

    #[test]
    fn parsing_arbitrary_text_never_panics(text in "\\PC{0,400}") {
        if let Ok(cfg) = parse_str(&text, "fuzz") {
            let _ = validate(&cfg);
        }
    }

    #[test]
    fn parsing_toml_like_text_never_panics(
        lines in prop::collection::vec(
            prop_oneof![
                Just("[general]".to_owned()),
                Just("[layout]".to_owned()),
                Just("[[rules]]".to_owned()),
                Just("[hotkeys.bindings]".to_owned()),
                Just("[[monitors]]".to_owned()),
                ("[a-z_]{1,20}", "-?[0-9]{1,6}|\"[a-z ]{0,10}\"|true|false|\\[\\]").prop_map(|(k, v)| format!("{k} = {v}")),
            ],
            0..20,
        )
    ) {
        if let Ok(cfg) = parse_str(&lines.join("\n"), "fuzz") {
            let _ = validate(&cfg);
        }
    }

    #[test]
    fn hotkeys_are_canonical(h in hotkey(), upper in any::<bool>(), spaced in any::<bool>()) {
        let text = h.to_string();
        prop_assert_eq!(text.parse::<Hotkey>().unwrap(), h);
        let mut variant = if upper { text.to_uppercase() } else { text.clone() };
        if spaced {
            variant = variant.replace('+', " + ");
        }
        prop_assert_eq!(variant.parse::<Hotkey>().unwrap(), h, "{}", variant);
    }

    #[test]
    fn hotkey_parser_never_panics(text in "\\PC{0,40}") {
        if let Ok(h) = text.parse::<Hotkey>() {
            prop_assert_eq!(h.to_string().parse::<Hotkey>().unwrap(), h);
        }
    }
}

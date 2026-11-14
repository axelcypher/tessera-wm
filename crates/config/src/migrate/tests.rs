use std::collections::BTreeMap;

use tessera_core::layout::Layout;
use tessera_core::rules::{Matcher, RuleAction, RuleOption, WorkspaceRef};
use tessera_core::settings::{CrossMonitorMove, HidingBehaviour, NewWindowBehaviour};

use super::*;
use crate::validate::{Severity, validate};

const KOMOREBI_JSON: &str = r##"{
  "$schema": "https://raw.githubusercontent.com/LGUG2Z/komorebi/v0.1.35/schema.json",
  "app_specific_configuration_path": "$Env:USERPROFILE/applications.json",
  "window_hiding_behaviour": "Cloak",
  "cross_monitor_move_behaviour": "Insert",
  "window_container_behaviour": "Append",
  "default_workspace_padding": 20,
  "default_container_padding": 10,
  "resize_delta": 60,
  "mouse_follows_focus": false,
  "focus_follows_mouse": "Windows",
  "global_work_area_offset": { "left": 0, "top": 40, "right": 0, "bottom": 40 },
  "border": true,
  "border_width": 8,
  "border_offset": -1,
  "border_implementation": "Komorebi",
  "border_colours": {
    "single": "#42a5f5",
    "stack": { "r": 0, "g": 165, "b": 66 },
    "monocle": "#ff3399",
    "unfocused": "#808080"
  },
  "transparency": true,
  "transparency_alpha": 200,
  "animation": { "enabled": { "movement": true }, "duration": 250, "style": "EaseOutQuint", "fps": 60 },
  "stackbar": { "height": 40, "mode": "OnStack", "tabs": { "width": 300, "focused_text": "#00a542" } },
  "theme": { "palette": "Base16", "name": "Ashes" },
  "display_index_preferences": { "0": "DEL4310-5&1a6c0954&0&UID209155", "1": "GSM5B09-5&1a6c0954&0&UID209156" },
  "monitors": [
    {
      "workspaces": [
        { "name": "I", "layout": "BSP", "initial_workspace_rules": [ { "kind": "Exe", "id": "firefox.exe" } ] },
        { "name": "II", "layout": "VerticalStack", "layout_rules": { "1": "BSP", "5": "Grid" } },
        { "name": "III", "layout": "HorizontalStack", "custom_layout": "C:/layouts/wide.json" },
        { "name": "IV", "layout": "UltrawideVerticalStack", "workspace_padding": 0, "container_padding": 0 },
        { "name": "V", "layout": "Rows", "workspace_rules": [ [ { "kind": "Exe", "id": "Teams.exe" }, { "kind": "Title", "id": "Meeting", "matching_strategy": "Contains" } ] ] },
        { "name": "VI", "layout": "Scrolling", "float_override": true }
      ],
      "work_area_offset": { "left": 10, "top": 10, "right": 20, "bottom": 20 }
    },
    { "workspaces": [ { "name": "music", "layout": "RightMainVerticalStack" }, { "name": "music" } ] }
  ],
  "ignore_rules": [
    { "kind": "Exe", "id": "Flow.Launcher.exe", "matching_strategy": "Equals" },
    [ { "kind": "Exe", "id": "Code.exe" }, { "kind": "Class", "id": "Chrome_RenderWidgetHostHWND", "matching_strategy": "Legacy" } ]
  ],
  "manage_rules": [ { "kind": "Title", "id": "^Calc", "matching_strategy": "Regex" } ],
  "floating_applications": [ { "kind": "Title", "id": "Picture-in-Picture", "matching_strategy": "DoesNotContain" } ],
  "layered_applications": [ { "kind": "Exe", "id": "steam.exe" } ],
  "tray_and_multi_window_applications": [ { "kind": "Exe", "id": "Discord.exe" } ],
  "object_name_change_applications": [ { "kind": "Exe", "id": "firefox.exe" } ],
  "something_new": 42
}"##;

const WIDE_LAYOUT: &str = r#"[
  { "column": "Secondary", "column_width": { "WidthPercentage": 25 }, "column_customisation": { "Horizontal": 2 } },
  { "column": "Primary", "column_width": { "WidthPercentage": 50 } },
  { "column": "Tertiary", "column_customisation": "Horizontal" }
]"#;

const WHKDRC: &str = r#".shell pwsh

# Reload whkd configuration
alt + o                 : taskkill /f /im whkd.exe; Start-Process whkd -WindowStyle hidden
alt + shift + o         : komorebic reload-configuration

alt + q                 : komorebic close
alt + h                 : komorebic focus left
alt + shift + oem_4     : komorebic cycle-focus previous # oem_4 is [
alt + oem_plus          : komorebic resize-axis horizontal increase
alt + shift + 1         : komorebic move-to-workspace 0; komorebic focus-workspace 0
alt + return            : wt.exe
alt + n [
    Firefox       : echo "hello firefox"
    Default       : komorebic toggle-monocle
]
alt + j [
    WindowsTerminal : ignore
    Default         : komorebic focus down
]
alt + bogus             : komorebic close
alt + x                 : komorebic not-a-command
.pause alt + shift + p
"#;

const AHK: &str = r#"#Requires AutoHotkey v2.0.2
#SingleInstance Force

Komorebic(cmd) {
    RunWait(format("komorebic.exe {}", cmd), , "Hide")
}

!q::Komorebic("close")
!+h::Komorebic("move left")
#^Enter::Komorebic("toggle-monocle")
!1::Run, komorebic.exe focus-workspace 0, , Hide
!t::MsgBox("hello")
"#;

const APPLICATIONS: &str = r#"{
  "1Password": { "ignore": [ { "kind": "Exe", "id": "1Password.exe", "matching_strategy": "Equals" } ] },
  "Steam": { "layered": [ { "kind": "Exe", "id": "steamwebhelper.exe" } ], "float": [ { "kind": "Title", "id": "Friends List" } ] },
  "Zoom": { "tray_and_multi_window": [ { "kind": "Exe", "id": "Zoom.exe" } ], "weird": [ { "kind": "Exe", "id": "x" } ] }
}"#;

const BAR_JSON: &str = r#"{
  "monitor": { "index": 1 },
  "font_family": "JetBrains Mono",
  "font_size": 12.5,
  "transparency_alpha": 200,
  "left_widgets": [ { "Komorebi": { "workspaces": { "enable": true, "hide_empty_workspaces": true }, "layout": { "enable": true }, "focused_window": { "enable": true } } } ],
  "right_widgets": [
    { "Media": { "enable": true } },
    { "Storage": { "enable": false } },
    { "Memory": { "enable": true } },
    { "Date": { "enable": true, "format": "DayDateMonthYear" } },
    { "Time": { "enable": true, "format": "TwentyFourHour" } },
    { "Update": { "enable": true } }
  ]
}"#;

fn full() -> (Config, MigrationReport) {
    let mut layouts = BTreeMap::new();
    layouts.insert("C:/layouts/wide.json".to_owned(), WIDE_LAYOUT.to_owned());
    migrate(&MigrationInput {
        komorebi_json: Some(KOMOREBI_JSON.into()),
        applications_json: Some(APPLICATIONS.into()),
        whkdrc: Some(WHKDRC.into()),
        ahk: None,
        bar_json: Some(BAR_JSON.into()),
        custom_layouts: layouts,
        extra_applications_json: Vec::new(),
        yasb_config: None,
        yasb_styles: None,
    })
}

#[test]
fn migrated_config_is_valid_and_roundtrips() {
    let (cfg, report) = full();
    let errors: Vec<_> = validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:#?}\n{}", report.to_markdown());
    let text = cfg.to_minimal_toml().unwrap();
    let back = crate::parse_str(&text, "migrated").unwrap();
    assert_eq!(back, cfg, "{text}");
}

#[test]
fn general_options() {
    let (cfg, report) = full();
    assert_eq!(cfg.general.window_hiding, HidingBehaviour::Hide);
    assert_eq!(cfg.general.cross_monitor_move, CrossMonitorMove::Insert);
    assert_eq!(cfg.general.new_window, NewWindowBehaviour::Append);
    assert_eq!(cfg.general.resize_delta, 60);
    assert!(!cfg.general.mouse_follows_focus);
    assert!(cfg.general.focus_follows_mouse);
    assert_eq!(cfg.layout.workspace_padding, 20);
    assert_eq!(cfg.layout.container_padding, 10);
    assert!(!cfg.layout.scale_with_dpi);
    // komorebi {top: 40, bottom: 40} means "move down 40, shrink by 40".
    assert_eq!(cfg.general.global_work_area_offset, Sides { left: 0, top: 40, right: 0, bottom: 0 });
    assert_eq!(cfg.monitors[0].work_area_offset, Sides { left: 10, top: 10, right: 10, bottom: 10 });
    // The migrated bar (monitor 1 only) reserves its own 32 px: monitor 1 compensates the global
    // offset so that 40 - 32 = 8 px remain there.
    assert_eq!(cfg.monitors[1].work_area_offset.top, 8 - 40);
    assert_eq!(cfg.border.width, 8);
    assert_eq!(cfg.border.colors.stack, tessera_core::Color::rgb(0, 165, 66));
    assert_eq!(cfg.border.implementation, tessera_core::settings::BorderImplementation::Overlay);
    assert!(cfg.transparency.enabled);
    assert_eq!(cfg.transparency.alpha, 200);
    assert!(cfg.animation.enabled);
    assert_eq!(cfg.animation.duration_ms, 250);
    assert_eq!(cfg.stackbar.tab_width, 300);
    let md = report.to_markdown();
    assert!(md.contains("something_new"), "{md}");
    assert!(md.contains("Cloak") || md.contains("cloak"), "{md}");
}

use tessera_core::geometry::Sides;

#[test]
fn monitors_workspaces_and_layouts() {
    let (cfg, _) = full();
    assert_eq!(cfg.monitors.len(), 2);
    assert_eq!(cfg.monitors[0].matcher.id.as_deref(), Some("DEL4310-5&1a6c0954&0&UID209155"));
    let ws = &cfg.monitors[0].workspaces;
    assert_eq!(ws.len(), 6);
    assert_eq!(ws[1].layout, Some(Layout::VerticalStack));
    assert_eq!(ws[1].layout_rules.len(), 2);
    assert_eq!(ws[1].layout_rules[1].layout, Layout::Grid);
    assert_eq!(ws[2].layout, Some(Layout::Custom("wide".into())));
    assert!(cfg.layouts["wide"].validate().is_ok());
    assert_eq!(cfg.layouts["wide"].columns[0].capacity, Some(2));
    assert_eq!(ws[3].workspace_padding, Some(0));
    assert_eq!(ws[5].layout, Some(Layout::Scrolling));
    assert_eq!(cfg.monitors[1].workspaces[0].layout, Some(Layout::RightMainVerticalStack));
    assert_eq!(cfg.monitors[1].workspaces[1].name, "music (2)", "duplicate names are made unique");
}

#[test]
fn rules_are_converted() {
    let (cfg, _) = full();
    let firefox = cfg
        .rules
        .iter()
        .find(|r| r.exe == Some(Matcher::Equals("firefox.exe".into())) && r.workspace.is_some())
        .unwrap();
    assert_eq!(firefox.workspace, Some(WorkspaceRef::Name("I".into())));
    assert_eq!(firefox.enforce, tessera_core::rules::Enforce::Initial);
    let teams = cfg.rules.iter().find(|r| r.exe == Some(Matcher::Equals("Teams.exe".into()))).unwrap();
    assert_eq!(teams.enforce, tessera_core::rules::Enforce::Always);
    assert!(teams.title.is_some());
    let code = cfg.rules.iter().find(|r| r.exe == Some(Matcher::Equals("Code.exe".into()))).unwrap();
    assert_eq!(code.action, Some(RuleAction::Ignore));
    // `Legacy` matches classes that start or end with the id (komorebi semantics).
    assert!(
        matches!(&code.class, Some(Matcher::Pattern(p)) if p.regex.as_deref() == Some("^(?:Chrome_RenderWidgetHostHWND)|(?:Chrome_RenderWidgetHostHWND)$")),
        "{:?}",
        code.class
    );
    let pip = cfg.rules.iter().find(|r| r.action == Some(RuleAction::Float) && r.title.is_some()).unwrap();
    assert!(matches!(&pip.title, Some(Matcher::Pattern(p)) if p.negate && p.contains.is_some()));
    let steam = cfg.rules.iter().find(|r| r.exe == Some(Matcher::Equals("steam.exe".into()))).unwrap();
    assert_eq!(steam.options, vec![RuleOption::Layered]);
    assert_eq!(steam.action, None, "layered must not force management (H3)");
    // The compiled rule set works on real windows.
    let set = tessera_core::rules::RuleSet::compile(&cfg.rules).unwrap();
    let w = tessera_core::WindowInfo {
        exe: "code.exe".into(),
        class: "Chrome_RenderWidgetHostHWND".into(),
        ..Default::default()
    };
    assert_eq!(set.evaluate(&w).action, Some(RuleAction::Ignore));
    let w = tessera_core::WindowInfo {
        exe: "code.exe".into(),
        class: "Chrome_RenderWidgetHostHWND_2".into(),
        ..Default::default()
    };
    assert_eq!(set.evaluate(&w).action, Some(RuleAction::Ignore), "prefix match");
    let w = tessera_core::WindowInfo { title: "Calculator Picture-in-Picture".into(), ..Default::default() };
    assert_eq!(set.evaluate(&w).action, Some(RuleAction::Manage));
}

#[test]
fn remove_titlebar_applications_become_titlebar_rules() {
    let json = r#"{ "remove_titlebar_applications": [ { "kind": "Exe", "id": "WindowsTerminal.exe", "matching_strategy": "Equals" } ] }"#;
    let (cfg, report) = migrate(&MigrationInput { komorebi_json: Some(json.into()), ..MigrationInput::default() });
    let rule = cfg.rules.iter().find(|r| r.exe == Some(Matcher::Equals("WindowsTerminal.exe".into()))).unwrap();
    assert_eq!(rule.titlebar, Some(false));
    assert_eq!(rule.action, None, "only the title bar is affected");
    let text = report.to_markdown();
    assert!(text.contains("titlebar = false"), "{text}");
}

#[test]
fn applications_json() {
    let (cfg, report) = full();
    let one = cfg.rules.iter().find(|r| r.name.as_deref() == Some("1Password")).unwrap();
    assert_eq!(one.action, Some(RuleAction::Ignore));
    // `float` is komorebi's old name of `ignore` (M2).
    let friends = cfg.rules.iter().find(|r| r.name.as_deref() == Some("Steam") && r.title.is_some()).unwrap();
    assert_eq!(friends.action, Some(RuleAction::Ignore));
    let steam = cfg.rules.iter().find(|r| r.name.as_deref() == Some("Steam") && r.exe.is_some()).unwrap();
    assert_eq!((steam.action, steam.options.clone()), (None, vec![RuleOption::Layered]), "H3");
    assert!(report.to_markdown().contains("weird"));
}

#[test]
fn whkd_bindings() {
    let (cfg, report) = full();
    let b = &cfg.hotkeys.bindings;
    assert_eq!(b["alt+h"].commands()[0].to_string(), "focus left");
    assert_eq!(b["alt+shift+bracketleft"].commands()[0].to_string(), "cycle-focus previous");
    assert_eq!(b["alt+equal"].commands()[0].to_string(), "resize-axis horizontal increase");
    assert_eq!(b["alt+shift+1"].commands().len(), 2);
    assert_eq!(b["alt+enter"].commands()[0].to_string(), "exec wt.exe", "plain programs run without a shell");
    assert_eq!(b["alt+n"].commands()[0].to_string(), "toggle-monocle", "Default entry of app specific block");
    assert!(!b.contains_key("alt+o"), "whkd self management is dropped");
    assert_eq!(b["alt+shift+p"].commands()[0].to_string(), "toggle-pause", ".pause is approximated");
    let md = report.to_markdown();
    assert!(md.contains("bogus") && md.contains("not-a-command") && md.contains(".pause"), "{md}");
}

#[test]
fn ahk_bindings() {
    let (cfg, report) = migrate(&MigrationInput { ahk: Some(AHK.into()), ..MigrationInput::default() });
    let b = &cfg.hotkeys.bindings;
    assert_eq!(b["alt+q"].commands()[0].to_string(), "close");
    assert_eq!(b["alt+shift+h"].commands()[0].to_string(), "move left");
    assert_eq!(b["win+ctrl+enter"].commands()[0].to_string(), "toggle-monocle");
    assert_eq!(b["alt+1"].commands()[0].to_string(), "focus-workspace 0");
    assert_eq!(b.len(), 4);
    assert!(report.to_markdown().contains("MsgBox"));
}

#[test]
fn bar_widgets() {
    let (cfg, _) = full();
    assert_eq!(cfg.bar.left, vec!["workspaces", "layout", "title"]);
    assert_eq!(cfg.bar.right, vec!["media", "memory", "date", "clock"]);
    assert_eq!(cfg.bar.widgets["date"].format.as_deref(), Some("%A %d %B %Y"));
    assert_eq!(cfg.bar.widgets["clock"].format.as_deref(), Some("%H:%M:%S"));
    assert_eq!(cfg.bar.widgets["workspaces"].hide_empty, Some(true));
    assert_eq!(cfg.bar.font_family, "JetBrains Mono");
    assert_eq!(cfg.bar.background.a, 200);
}

#[test]
fn broken_inputs_do_not_panic() {
    for text in [
        "",
        "{",
        "[]",
        "null",
        "{\"monitors\": 5}",
        "{\"monitors\": [{\"workspaces\": [1, null]}]}",
        "{\"ignore_rules\": [5, [], {\"kind\": \"Nope\", \"id\": \"x\"}]}",
    ] {
        let (cfg, _) = migrate(&MigrationInput {
            komorebi_json: Some(text.into()),
            applications_json: Some(text.into()),
            whkdrc: Some(text.into()),
            bar_json: Some(text.into()),
            ..MigrationInput::default()
        });
        let _ = cfg.to_minimal_toml();
    }
}

#[test]
fn custom_layout_conversion_errors() {
    assert!(komorebi::convert_custom_layout("- column: Primary").is_err(), "yaml is reported");
    assert!(komorebi::convert_custom_layout("[{\"column\": \"Secondary\"}]").is_err(), "no primary column");
}

fn komorebi_only(json: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { komorebi_json: Some(json.into()), ..MigrationInput::default() })
}

fn monitor(serial: &str, id: &str, x: i32) -> tessera_core::MonitorInfo {
    tessera_core::MonitorInfo {
        id: id.into(),
        serial: serial.into(),
        name: "DELL".into(),
        rect: tessera_core::Rect::new(x, 0, 1920, 1080),
        work_area: tessera_core::Rect::new(x, 0, 1920, 1040),
        dpi: 96,
        primary: x == 0,
    }
}

#[test]
fn display_preference_with_serial_number() {
    // H2: komorebi matches preferences against the serial number or the device id.
    let (cfg, report) = komorebi_only(
        r#"{"display_index_preferences": {"0": "8ZXMH03", "1": "GSM5B09-5&1a6c0954&0&UID209156"},
            "monitors": [{"workspaces": [{"name": "a"}]}, {"workspaces": [{"name": "b"}]}]}"#,
    );
    assert_eq!(cfg.monitors[0].matcher.serial.as_deref(), Some("8ZXMH03"));
    assert_eq!(cfg.monitors[0].matcher.id, None);
    assert_eq!(cfg.monitors[1].matcher.id.as_deref(), Some("GSM5B09-5&1a6c0954&0&UID209156"));
    let md = report.to_markdown();
    assert!(md.contains("match.serial = \"8ZXMH03\"") && md.contains("match.id = \"GSM5B09"), "{md}");
    // The physical monitors are assigned as komorebi would.
    let infos = [monitor("OTHER", "GSM5B09-5&1a6c0954&0&UID209156", 0), monitor("8ZXMH03", "DEL4310-5&x&0&UID1", 1920)];
    let assigned = tessera_core::wm::assign_monitors(&infos, &cfg.monitors);
    assert_eq!(assigned, vec![(1, Some(0)), (0, Some(1))]);
}

#[test]
fn layered_applications_do_not_force_manage() {
    let (cfg, _) = komorebi_only(r#"{"layered_applications": [{"kind": "Exe", "id": "steam.exe"}]}"#);
    assert_eq!(cfg.rules[0].action, None);
    assert_eq!(cfg.rules[0].options, vec![RuleOption::Layered]);
}

#[test]
fn float_rules_alias_is_migrated() {
    // M1: `float_rules` is the old name of `ignore_rules`; both lists are merged.
    let (cfg, report) = komorebi_only(
        r#"{"float_rules": [{"kind": "Exe", "id": "Flow.Launcher.exe"}],
            "ignore_rules": [{"kind": "Exe", "id": "PowerToys.Peek.UI.exe"}]}"#,
    );
    assert_eq!(cfg.rules.len(), 2);
    assert!(cfg.rules.iter().all(|r| r.action == Some(RuleAction::Ignore)));
    let md = report.to_markdown();
    assert!(!md.contains("option 'float_rules'"), "{md}");
}

#[test]
fn unknown_workspace_and_monitor_keys_are_reported() {
    // M4: unknown keys are reported on every level.
    let (_, report) = komorebi_only(
        r#"{"monitors": [{"workspaces": [{"name": "a", "window_container_behaviour_rules": {}, "floating_layer_behaviour": "Tile",
              "work_area_offset": {"top": 1}, "brand_new_key": 1}], "wallpaper": {"path": "x"}, "monitor_new_key": true}],
            "animation": {"enabled": true, "animation_new_key": 1}, "stackbar": {"tabs": {"tabs_new_key": 1}},
            "top_new_key": 5}"#,
    );
    let md = report.to_markdown();
    for key in [
        "monitors[0].workspaces[0].window_container_behaviour_rules",
        "monitors[0].workspaces[0].floating_layer_behaviour",
        "monitors[0].workspaces[0].work_area_offset",
        "monitors[0].workspaces[0].brand_new_key",
        "monitors[0].wallpaper",
        "monitors[0].monitor_new_key",
        "animation.animation_new_key",
        "stackbar.tabs.tabs_new_key",
        "top_new_key",
    ] {
        assert!(md.contains(key), "{key} is reported:\n{md}");
    }
}

#[test]
fn monitor_paddings_apply_to_workspaces() {
    let (cfg, _) = komorebi_only(
        r#"{"monitors": [{"container_padding": 3, "workspace_padding": 4,
            "workspaces": [{"name": "a"}, {"name": "b", "container_padding": 9}]}]}"#,
    );
    let ws = &cfg.monitors[0].workspaces;
    assert_eq!((ws[0].container_padding, ws[0].workspace_padding), (Some(3), Some(4)));
    assert_eq!((ws[1].container_padding, ws[1].workspace_padding), (Some(9), Some(4)));
}

#[test]
fn layout_options_are_mapped() {
    let (cfg, report) = komorebi_only(
        r#"{"monitors": [{"workspaces": [{"name": "a", "layout": "Scrolling", "layout_options": {"scrolling": {"columns": 3}, "grid": {"rows": 2}}}]}]}"#,
    );
    assert_eq!(cfg.layout.scrolling_columns, 3);
    let md = report.to_markdown();
    assert!(md.contains("layout.scrolling_columns") && md.contains("layout_options.grid"), "{md}");
}

#[test]
fn missing_paddings_keep_komorebi_defaults() {
    let (cfg, report) = komorebi_only("{}");
    assert_eq!((cfg.layout.container_padding, cfg.layout.workspace_padding), (10, 10));
    assert!(!cfg.layout.scale_with_dpi);
    assert!(report.to_markdown().contains("komorebi's default of 10 px"));
}

#[test]
fn workspace_rules_follow_renamed_workspace() {
    // N4: rules are created after duplicate names were made unique.
    let (cfg, _) = komorebi_only(
        r#"{"monitors": [{"workspaces": [{"name": "dev"}, {"name": "dev", "workspace_rules": [{"kind": "Exe", "id": "code.exe"}]}]}]}"#,
    );
    assert_eq!(cfg.monitors[0].workspaces[1].name, "dev (2)");
    assert_eq!(cfg.rules[0].workspace, Some(WorkspaceRef::Name("dev (2)".into())));
    let errors: Vec<_> = validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn renamed_workspaces_do_not_collide_with_later_names() {
    let (cfg, _) =
        komorebi_only(r#"{"monitors": [{"workspaces": [{"name": "a"}, {"name": "a"}, {"name": "a (2)"}]}]}"#);
    let names: Vec<&str> = cfg.monitors[0].workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, vec!["a", "a (3)", "a (2)"]);
}

#[test]
fn custom_layout_name_collision() {
    // N5: two files with the same file name get distinct layouts.
    let mut layouts = BTreeMap::new();
    layouts.insert("C:/a/wide.json".to_owned(), WIDE_LAYOUT.to_owned());
    layouts.insert(
        "C:/b/wide.json".to_owned(),
        r#"[{"column": "Primary", "column_width": {"WidthPercentage": 70}}, {"column": "Tertiary"}]"#.to_owned(),
    );
    let (cfg, report) = migrate(&MigrationInput {
        komorebi_json: Some(
            r#"{"monitors": [{"workspaces": [{"name": "a", "custom_layout": "C:/a/wide.json"}, {"name": "b", "custom_layout": "C:/b/wide.json"},
                {"name": "c", "custom_layout": "C:/a/wide.json"}]}]}"#
                .into(),
        ),
        custom_layouts: layouts,
        ..MigrationInput::default()
    });
    let ws = &cfg.monitors[0].workspaces;
    assert_eq!(ws[0].layout, Some(Layout::Custom("wide".into())));
    assert_eq!(ws[1].layout, Some(Layout::Custom("wide-2".into())), "{}", report.to_markdown());
    assert_eq!(ws[2].layout, Some(Layout::Custom("wide".into())), "the same file is converted once");
    assert_eq!(cfg.layouts.len(), 2);
    assert_eq!(cfg.layouts["wide-2"].columns[0].width, Some(70.0));
}

#[test]
fn offset_overflow_saturates() {
    // N8: extreme values must not overflow (debug builds panicked).
    let (cfg, _) = komorebi_only(
        r#"{"global_work_area_offset": {"left": -2147483648, "top": -2147483648, "right": 2147483647, "bottom": 9223372036854775807}}"#,
    );
    assert_eq!(cfg.general.global_work_area_offset.right, i32::MAX);
    assert_eq!(cfg.general.global_work_area_offset.bottom, i32::MAX);
}

#[test]
fn builtin_bar_not_enabled_silently() {
    // M11: an offset for another bar disables the built-in bar.
    let (cfg, report) =
        komorebi_only(r#"{"global_work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 40}}"#);
    assert!(!cfg.bar.enabled);
    assert!(report.to_markdown().contains("bar.enabled = false"));
    let (cfg, report) = komorebi_only(r#"{"resize_delta": 10}"#);
    assert!(cfg.bar.enabled);
    assert!(report.to_markdown().contains("built-in bar is enabled"));
    // With a migrated komorebi.bar.json the bar is enabled and the offset is not reserved twice.
    let (cfg, report) = migrate(&MigrationInput {
        komorebi_json: Some(r#"{"global_work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 40}}"#.into()),
        bar_json: Some(r#"{"left_widgets": []}"#.into()),
        ..MigrationInput::default()
    });
    assert!(cfg.bar.enabled);
    assert_eq!(cfg.general.global_work_area_offset.top, 8, "{}", report.to_markdown());
}

#[test]
fn hotkey_files_without_bindings_keep_the_defaults() {
    let (cfg, report) =
        migrate(&MigrationInput { ahk: Some("!t::MsgBox(\"x\")\n".into()), ..MigrationInput::default() });
    assert!(!cfg.hotkeys.bindings.is_empty(), "Tessera's default bindings are used");
    assert_eq!(report.hotkey_bindings, Some(0));
    let md = report.to_markdown();
    assert!(md.contains("no hotkey could be migrated") && md.contains("MsgBox"), "{md}");
}

#[test]
fn empty_workspace_names_are_replaced() {
    let (cfg, report) = komorebi_only(r#"{"monitors": [{"workspaces": [{"name": ""}, {"name": "x"}]}]}"#);
    assert_eq!(cfg.monitors[0].workspaces[0].name, "1");
    assert!(report.to_markdown().contains("empty workspace name"));
    let errors: Vec<_> = validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn applications_paths_are_resolved_relative_to_komorebi_json() {
    let base = std::path::Path::new("/cfg/komorebi");
    assert_eq!(
        applications_paths(r#"{"app_specific_configuration_path": "applications.json"}"#, base),
        vec![base.join("applications.json")]
    );
    let many = applications_paths(r#"{"app_specific_configuration_path": ["a.json", "/abs/b.json"]}"#, base);
    assert_eq!(many, vec![base.join("a.json"), std::path::PathBuf::from("/abs/b.json")]);
    assert!(applications_paths("{}", base).is_empty());
    assert!(resolve_path("C:\\x\\a.json", base).ends_with("C:\\x\\a.json"));
}

mod properties {
    use proptest::prelude::*;

    use super::*;

    fn json_value() -> impl Strategy<Value = serde_json::Value> {
        let leaf = prop_oneof![
            Just(serde_json::Value::Null),
            any::<bool>().prop_map(serde_json::Value::from),
            any::<i64>().prop_map(serde_json::Value::from),
            "[a-zA-Z0-9 _&#.-]{0,12}".prop_map(serde_json::Value::from),
        ];
        leaf.prop_recursive(3, 24, 4, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4).prop_map(serde_json::Value::from),
                prop::collection::btree_map("[a-z_]{1,10}", inner, 0..4)
                    .prop_map(|m| serde_json::Value::Object(m.into_iter().collect())),
            ]
        })
    }

    /// komorebi.json-like documents built from real keys with random values.
    fn komorebi_doc() -> impl Strategy<Value = String> {
        let keys = prop::sample::subsequence(
            vec![
                "window_hiding_behaviour",
                "cross_monitor_move_behaviour",
                "resize_delta",
                "default_workspace_padding",
                "default_container_padding",
                "global_work_area_offset",
                "border_colours",
                "animation",
                "stackbar",
                "theme",
                "display_index_preferences",
                "monitors",
                "ignore_rules",
                "float_rules",
                "layered_applications",
                "transparency_alpha",
            ],
            0..10,
        );
        (keys, prop::collection::vec(json_value(), 10)).prop_map(|(keys, values)| {
            let map: serde_json::Map<String, serde_json::Value> =
                keys.into_iter().zip(values).map(|(k, v)| (k.to_owned(), v)).collect();
            serde_json::Value::Object(map).to_string()
        })
    }

    fn workspace() -> impl Strategy<Value = serde_json::Value> {
        ("[a-zA-Z ]{0,6}", prop::option::of(0i64..600), prop::sample::select(vec!["BSP", "Grid", "Columns", "Nope"]))
            .prop_map(|(name, pad, layout)| {
                serde_json::json!({"name": name, "layout": layout, "container_padding": pad,
                    "workspace_rules": [{"kind": "Exe", "id": format!("{name}.exe")}]})
            })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn migration_never_panics_and_roundtrips(doc in komorebi_doc(), whkd in ".{0,200}", ahk in ".{0,200}") {
            let (cfg, _) = migrate(&MigrationInput {
                komorebi_json: Some(doc.clone()),
                applications_json: Some(doc.clone()),
                whkdrc: Some(whkd),
                bar_json: Some(doc),
                ..MigrationInput::default()
            });
            let text = cfg.to_minimal_toml().unwrap();
            prop_assert_eq!(crate::parse_str(&text, "migrated").unwrap(), cfg);
            let (cfg, _) = migrate(&MigrationInput { ahk: Some(ahk), ..MigrationInput::default() });
            prop_assert!(!cfg.hotkeys.bindings.is_empty());
        }

        #[test]
        fn migrated_documents_are_valid(doc in komorebi_doc()) {
            let (cfg, report) = komorebi_only(&doc);
            let errors: Vec<_> = validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).collect();
            prop_assert!(errors.is_empty(), "{:?}\n{}\n{}", errors, doc, report.to_markdown());
        }

        #[test]
        fn migrated_monitors_are_valid(workspaces in prop::collection::vec(workspace(), 0..6), serial in "[A-Z0-9]{4,10}") {
            let doc = serde_json::json!({
                "display_index_preferences": {"0": serial},
                "monitors": [{"workspaces": workspaces}],
            });
            let (cfg, report) = komorebi_only(&doc.to_string());
            let errors: Vec<_> = validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).collect();
            prop_assert!(errors.is_empty(), "{:?}\n{}", errors, report.to_markdown());
        }
    }
}

#[test]
fn values_of_unexpected_types_are_reported() {
    let (cfg, report) = komorebi_only(
        r#"{"resize_delta": "fast", "border": "yes", "monitors": [{"workspaces": [{"name": 5, "tile": "no"}]}],
            "stackbar": {"tabs": {"focused_text": "not a colour"}}}"#,
    );
    assert_eq!(cfg.general.resize_delta, Config::default().general.resize_delta);
    let md = report.to_markdown();
    for key in [
        "option 'resize_delta' has an unsupported value \"fast\" (expected an integer)",
        "option 'border' has an unsupported value",
        "option 'monitors[0].workspaces[0].name' has an unsupported value 5",
        "option 'monitors[0].workspaces[0].tile'",
        "option 'stackbar.tabs.focused_text' has an unsupported value \"not a colour\" (expected a colour)",
    ] {
        assert!(md.contains(key), "{key}:\n{md}");
    }
}

#[test]
fn whkd_application_specific_blocks() {
    use crate::hotkey::BindingAction;
    let (cfg, report) = migrate(&MigrationInput { whkdrc: Some(WHKDRC.into()), ..MigrationInput::default() });
    let b = &cfg.hotkeys.bindings;
    let j = &b["alt+j"];
    assert_eq!(j.for_app(Some("WindowsTerminal.exe")), BindingAction::Pass, "ignore passes the keys on");
    assert!(matches!(j.for_app(Some("notepad.exe")), BindingAction::Run(c) if c[0].to_string() == "focus down"));
    let n = &b["alt+n"];
    assert!(matches!(n.for_app(Some("firefox.exe")), BindingAction::Run(c) if c[0].to_string().starts_with("exec")));
    assert!(matches!(n.for_app(Some("x.exe")), BindingAction::Run(c) if c[0].to_string() == "toggle-monocle"));
    let text = report.to_markdown();
    assert!(text.contains("WindowsTerminal: pass"), "{text}");
}

/// Whether `text` names komorebi, whkd or yasb (case does not matter).
fn names_a_program(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["komorebi", "whkd", "yasb"].iter().any(|n| lower.contains(n))
}

/// Every input file at once, with an AutoHotkey script and a yasb bar as well (both are reported
/// as given in addition), so that as many messages as possible are written.
fn everything() -> MigrationInput {
    let mut layouts = BTreeMap::new();
    layouts.insert("C:/layouts/wide.json".to_owned(), WIDE_LAYOUT.to_owned());
    MigrationInput {
        komorebi_json: Some(KOMOREBI_JSON.into()),
        applications_json: Some(APPLICATIONS.into()),
        whkdrc: Some(WHKDRC.into()),
        ahk: Some(AHK.into()),
        bar_json: Some(BAR_JSON.into()),
        custom_layouts: layouts,
        extra_applications_json: Vec::new(),
        yasb_config: Some(
            "bars:\n  main:\n    widgets: { left: [\"ws\", \"clock\"], right: [\"odd\"] }\nwidgets:\n  ws: { type: \
             \"komorebi.workspaces.WorkspaceWidget\" }\n  clock: { type: \"yasb.clock.ClockWidget\", options: { label: \
             \"{%H:%M}\", update_interval: 1000 } }\n  odd: { type: \"yasb.unknown.OddWidget\" }\nkomorebi: { start_command: \
             \"komorebic start\" }\n"
                .into(),
        ),
        yasb_styles: Some(".komorebi-workspaces .ws-btn.active { color: #fff; }\n.yasb-bar { background: #000; }\n".into()),
    }
}

/// The command line keeps naming the programs and their files (the default wording).
#[test]
fn named_wording_is_the_default() {
    let input = everything();
    let (_, report) = migrate(&input);
    assert_eq!(report.wording, Wording::Named);
    let md = report.to_markdown();
    assert!(md.starts_with("# komorebi → Tessera migration report"), "{md}");
    assert!(md.contains("- migrated: "), "{md}");
    assert!(report.entries.iter().any(|e| e.source == "whkdrc"));
    assert!(report.entries.iter().any(|e| e.source == "yasb config.yaml"));
    assert_eq!(origin_phrase(&input, Wording::Named), "Migrated from komorebi and yasb");
    let (_, same) = migrate_with(&input, Wording::Named);
    assert_eq!(same.to_markdown(), md);
}

/// The settings application's wording: the same conversion, but every entry is named by the kind
/// of settings it is about and no message names komorebi, whkd or yasb.
#[test]
fn neutral_wording_names_no_program() {
    let input = everything();
    let (named_cfg, named) = migrate(&input);
    let (cfg, report) = migrate_with(&input, Wording::Neutral);
    assert_eq!(cfg.to_minimal_toml().unwrap(), named_cfg.to_minimal_toml().unwrap(), "only the wording differs");
    assert_eq!(report.entries.len(), named.entries.len());
    for level in [ReportLevel::Migrated, ReportLevel::Approximated, ReportLevel::Skipped] {
        assert_eq!(report.count(level), named.count(level));
    }
    let labels = ["Window settings", "App rules", "Hotkeys", "Bar", "Bar styles"];
    for e in &report.entries {
        assert!(labels.contains(&e.source), "source {}", e.source);
        assert!(!names_a_program(&e.message), "{}: {}", e.source, e.message);
    }
    for label in labels {
        assert!(report.entries.iter().any(|e| e.source == label), "every kind of file is reported: {label}");
    }
    let md = report.to_markdown();
    assert!(!names_a_program(&md), "{md}");
    assert!(md.starts_with("# Imported settings\n\n- imported: "), "{md}");
    assert!(md.contains("## Imported"), "{md}");
    assert!(md.contains("(see docs/migration.md)"), "links stay as they are: {md}");
    assert_eq!(origin_phrase(&input, Wording::Neutral), "Imported");
    assert!(named.entries.iter().any(|e| names_a_program(&e.message)), "the input exercises the rewording");
}

#[test]
fn neutral_text_rewords_phrases_and_names() {
    assert_eq!(
        neutral_text("both whkdrc and komorebi.ahk were given; only whkdrc was migrated"),
        "a hotkey file and a hotkey script were given; only the hotkey file was imported"
    );
    assert_eq!(
        neutral_text("float_rules is komorebi's old name of ignore_rules"),
        "float_rules is the window manager's old name of ignore_rules"
    );
    assert_eq!(neutral_text("widget yasb.clock.ClockWidget"), "widget clock.ClockWidget");
    assert_eq!(neutral_text("'!q::Komorebic(\"close\")'"), "'!q::the window manager's command line(\"close\")'");
    assert_eq!(neutral_text("plain text"), "plain text");
    assert_eq!(source_label("komorebi.ahk"), "Hotkeys");
    assert_eq!(source_label("something else"), "Settings");
}

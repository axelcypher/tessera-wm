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
    assert_eq!(code.class, Some(Matcher::Equals("Chrome_RenderWidgetHostHWND".into())));
    let pip = cfg.rules.iter().find(|r| r.action == Some(RuleAction::Float) && r.title.is_some()).unwrap();
    assert!(matches!(&pip.title, Some(Matcher::Pattern(p)) if p.negate && p.contains.is_some()));
    let steam = cfg.rules.iter().find(|r| r.exe == Some(Matcher::Equals("steam.exe".into()))).unwrap();
    assert!(steam.options.contains(&RuleOption::Layered));
    // The compiled rule set works on real windows.
    let set = tessera_core::rules::RuleSet::compile(&cfg.rules).unwrap();
    let w = tessera_core::WindowInfo {
        exe: "code.exe".into(),
        class: "Chrome_RenderWidgetHostHWND".into(),
        ..Default::default()
    };
    assert_eq!(set.evaluate(&w).action, Some(RuleAction::Ignore));
    let w = tessera_core::WindowInfo { title: "Calculator Picture-in-Picture".into(), ..Default::default() };
    assert_eq!(set.evaluate(&w).action, Some(RuleAction::Manage));
}

#[test]
fn applications_json() {
    let (cfg, report) = full();
    let one = cfg.rules.iter().find(|r| r.name.as_deref() == Some("1Password")).unwrap();
    assert_eq!(one.action, Some(RuleAction::Ignore));
    assert!(cfg.rules.iter().any(|r| r.name.as_deref() == Some("Steam") && r.action == Some(RuleAction::Float)));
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
    assert!(b["alt+enter"].commands()[0].to_string().starts_with("exec pwsh"));
    assert_eq!(b["alt+n"].commands()[0].to_string(), "toggle-monocle", "Default entry of app specific block");
    assert!(!b.contains_key("alt+o"), "whkd self management is dropped");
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

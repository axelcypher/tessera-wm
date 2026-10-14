//! Review phase 4 (attempt 2): the reviewer's tests for the bar configuration and the
//! komorebi-bar and yasb migrations, kept as regression tests (V2-M1, V2-M2, V2-N1, V2-N5 to
//! V2-N11) together with the fuzz and property tests of the review.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use tessera_config::Config;
use tessera_config::bar::{BarMonitor, BarMonitors, MonitorFacts};
use tessera_config::migrate::{MigrationInput, MigrationReport, migrate};
use tessera_core::Color;

fn yasb(yaml: &str, css: Option<&str>) -> (Config, MigrationReport) {
    migrate(&MigrationInput {
        yasb_config: Some(yaml.to_owned()),
        yasb_styles: css.map(str::to_owned),
        ..MigrationInput::default()
    })
}

fn komorebi_bar(json: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { bar_json: Some(json.to_owned()), ..MigrationInput::default() })
}

const CLOCK: &str = "widgets:\n  clock: { type: 'yasb.clock.ClockWidget', options: { label: '{%H:%M}' } }\n  cpu: { type: 'yasb.cpu.CpuWidget' }\n";

// ---------------------------------------------------------------------------------------------
// yasb: bars and screens
// ---------------------------------------------------------------------------------------------

/// A main bar on the primary screen and a second bar on a named (secondary) screen: in yasb both
/// monitors show a bar. After the migration the secondary monitor must show a bar too.
#[test]
fn yasb_second_bar_on_a_named_screen_next_to_a_primary_bar_is_shown() {
    let yaml = format!(
        "bars:\n  main:\n    screens: ['primary']\n    widgets: {{ left: ['clock'] }}\n  side:\n    screens: ['DELL U2720Q']\n    widgets: {{ left: ['cpu'] }}\n{CLOCK}"
    );
    let (cfg, report) = yasb(&yaml, None);
    let md = report.to_markdown();
    let secondary = MonitorFacts { index: 1, primary: false, model: "DELL U2720Q", alias: None, id: "DISPLAY2" };
    let primary = MonitorFacts { index: 0, primary: true, model: "LG", alias: None, id: "DISPLAY1" };
    assert!(cfg.bar.monitors.matches(&primary), "the primary monitor shows the main bar");
    assert!(
        cfg.bar.monitors.matches(&secondary),
        "the second yasb bar's screen gets no bar at all: bar.monitors = {:?}\n{md}",
        cfg.bar.monitors
    );
}

/// The reverse: a main bar on a named screen and a second bar on the primary screen.
#[test]
fn yasb_second_bar_on_the_primary_screen_next_to_a_named_bar_is_shown() {
    let yaml = format!(
        "bars:\n  main:\n    screens: ['DELL U2720Q']\n    widgets: {{ left: ['clock'] }}\n  laptop:\n    screens: ['primary']\n    widgets: {{ left: ['cpu'] }}\n{CLOCK}"
    );
    let (cfg, _) = yasb(&yaml, None);
    let laptop = MonitorFacts { index: 0, primary: true, model: "BOE 0A1B", alias: None, id: "DISPLAY1" };
    assert!(cfg.bar.monitors.matches(&laptop), "bar.monitors = {:?}", cfg.bar.monitors);
}

/// `screens: ['primary', 'DELL U2720Q']`: "primary" next to a name becomes a monitor *name*
/// "primary", which matches no monitor, so the primary monitor loses its bar.
#[test]
fn yasb_primary_next_to_a_screen_name() {
    let yaml =
        format!("bars:\n  main:\n    screens: ['primary', 'DELL U2720Q']\n    widgets: {{ left: ['clock'] }}\n{CLOCK}");
    let (cfg, _) = yasb(&yaml, None);
    let laptop = MonitorFacts { index: 0, primary: true, model: "BOE 0A1B", alias: None, id: "DISPLAY1" };
    assert!(cfg.bar.monitors.matches(&laptop), "bar.monitors = {:?}", cfg.bar.monitors);
}

// ---------------------------------------------------------------------------------------------
// yasb: styles.css
// ---------------------------------------------------------------------------------------------

const ONE_BAR: &str =
    "bars:\n  b:\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n";

/// `var(--name, fallback)` with a fallback that is itself a function: the closing parenthesis of
/// `rgb(...)` is taken for the end of `var(`, so a defined variable gets a stray `)` appended.
#[test]
fn yasb_css_variable_with_a_function_fallback() {
    let css = ":root { --bg: #112233; }\n.yasb-bar { background-color: var(--bg, rgb(0, 0, 0)); }";
    let (cfg, report) = yasb(ONE_BAR, Some(css));
    assert_eq!(cfg.bar.background, Color::rgb(0x11, 0x22, 0x33), "{}", report.to_markdown());
}

/// `.widget .label { color }` is more specific than `.yasb-bar { color }` for the text of the
/// widgets, so the label colour must win (or at least not be reported as migrated when ignored).
#[test]
fn yasb_label_colour_is_not_reported_as_migrated_when_ignored() {
    let css = ".yasb-bar { color: #111111; }\n.widget .label { color: #eeeeee; }";
    let (cfg, report) = yasb(ONE_BAR, Some(css));
    let md = report.to_markdown();
    let label_reported_migrated =
        md.lines().any(|l| l.contains(".widget .label: color") && !l.contains("not migrated"));
    assert!(
        cfg.bar.foreground == Color::rgb(0xee, 0xee, 0xee) || !label_reported_migrated,
        "foreground = {:?}, yet the report says the label colour was migrated:\n{md}",
        cfg.bar.foreground
    );
}

/// yasb's class names are case sensitive in yasb and in the stylesheet; the migration lowercases
/// the selectors but not the class names from config.yaml, so the rule is not applied.
#[test]
fn yasb_bar_class_name_with_capitals() {
    let yaml = "bars:\n  b:\n    class_name: 'TopBar'\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n";
    let css = ".TopBar { background-color: #102030; }";
    let (cfg, report) = yasb(yaml, Some(css));
    assert_eq!(cfg.bar.background, Color::rgb(0x10, 0x20, 0x30), "{}", report.to_markdown());
}

// ---------------------------------------------------------------------------------------------
// yasb: labels
// ---------------------------------------------------------------------------------------------

/// Windows' strftime (used by yasb through Python) writes days without a leading zero with
/// `%#d`; chrono writes them with `%-d`. A migrated `%#d` is not a valid chrono format, so the
/// bar falls back to `%H:%M` at run time while the migration reports nothing.
#[test]
fn yasb_windows_strftime_flags_are_converted_or_reported() {
    let yaml = "bars:\n  b:\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget', options: { label: '{%a %#d. %b %#H:%M}' } }\n";
    let (cfg, report) = yasb(yaml, None);
    let md = report.to_markdown();
    let format = cfg.bar.widgets.get("clock").and_then(|w| w.format.clone()).unwrap_or_default();
    // chrono (the bar's clock) rejects `%#` (see the bar test
    // `clock_format_with_windows_no_padding_flag_is_invalid`): the bar falls back to `%H:%M`.
    let valid = !format.contains("%#");
    assert!(valid || md.contains("%#"), "format {format:?} is not a valid chrono format and not reported:\n{md}");
}

// ---------------------------------------------------------------------------------------------
// yasb: robustness of the parsers
// ---------------------------------------------------------------------------------------------

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n.max(1)
    }

    fn text(&mut self, alphabet: &[&str], len: usize) -> String {
        (0..len).map(|_| alphabet[self.below(alphabet.len())]).collect()
    }
}

/// Random stylesheets (braces, comments, variables, colours, unicode) never panic and finish
/// quickly.
#[test]
fn yasb_css_reader_survives_random_input() {
    let alphabet = [
        "{",
        "}",
        "/*",
        "*/",
        ";",
        ":",
        ",",
        " ",
        "\n",
        ".",
        "*",
        "#",
        "(",
        ")",
        "var(",
        "--a",
        "rgb(",
        "rgba(",
        "1",
        "0.5",
        "%",
        "px",
        "pt",
        "!important",
        "@media",
        ".yasb-bar",
        ".widget",
        ".label",
        ":root",
        "color",
        "background",
        "border",
        "padding",
        "margin",
        "font-size",
        "é",
        "\u{1F600}",
        "\"",
        "'",
        "\\",
    ];
    let mut rng = Lcg(42);
    let start = Instant::now();
    for _ in 0..3_000 {
        let len = rng.below(200);
        let css = rng.text(&alphabet, len);
        let _ = yasb(ONE_BAR, Some(&css));
    }
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
}

/// Random YAML documents never panic.
#[test]
fn yasb_yaml_reader_survives_random_input() {
    let alphabet = [
        "bars:",
        "widgets:",
        "\n",
        "  ",
        "    ",
        "- ",
        "[",
        "]",
        "{",
        "}",
        ":",
        ",",
        "'",
        "\"",
        "b",
        "clock",
        "type: 'yasb.clock.ClockWidget'",
        "options:",
        "label:",
        "screens:",
        "&a ",
        "*a",
        "\\ud83d",
        "\\ude00",
        "#",
        "|",
        ">",
        "? ",
        "!!str ",
        "1e999",
        "-",
        "~",
        "null",
        "true",
        "é",
        "\t",
    ];
    let mut rng = Lcg(7);
    for _ in 0..5_000 {
        let len = rng.below(80);
        let yaml = rng.text(&alphabet, len);
        let _ = yasb(&yaml, None);
    }
}

/// Structurally valid yasb configurations with every known widget type and option values of
/// random (often wrong) types: never a panic, and the result is always a configuration that
/// loads and validates without errors.
#[test]
fn yasb_widgets_with_random_option_values() {
    let types = [
        "yasb.clock.ClockWidget",
        "komorebi.workspaces.WorkspaceWidget",
        "komorebi.active_layout.ActiveLayoutWidget",
        "yasb.active_window.ActiveWindowWidget",
        "yasb.cpu.CpuWidget",
        "yasb.memory.MemoryWidget",
        "yasb.volume.VolumeWidget",
        "yasb.microphone.MicrophoneWidget",
        "yasb.media.MediaWidget",
        "yasb.battery.BatteryWidget",
        "yasb.traffic.TrafficWidget",
        "yasb.language.LanguageWidget",
        "yasb.custom.CustomWidget",
        "yasb.disk.DiskWidget",
        "yasb.gpu.GpuWidget",
        "yasb.weather.WeatherWidget",
        "yasb.power_menu.PowerMenuWidget",
        "yasb.wifi.WifiWidget",
        "yasb.bluetooth.BluetoothWidget",
        "yasb.brightness.BrightnessWidget",
        "yasb.systray.SystrayWidget",
        "yasb.home.HomeWidget",
    ];
    let keys = [
        "label",
        "label_alt",
        "update_interval",
        "callbacks",
        "class_name",
        "layouts",
        "layout_icons",
        "buttons",
        "exec_options",
        "scroll_step",
        "max_length",
        "max_field_size",
        "volume_label",
        "location",
        "units",
        "label_workspace_btn",
        "label_offline",
        "hide_if_offline",
        "calendar",
        "interface",
        "api_key",
    ];
    let values = [
        "''",
        "'{%H:%M} {x}'",
        "'<span>\\uf017</span> {level}'",
        "-1",
        "0",
        "1e400",
        "99999999999999999999",
        "true",
        "null",
        "[]",
        "{}",
        "['bsp', 'nope']",
        "{ on_left: 'exec calc', on_right: 7, on_middle: 'toggle_x_menu' }",
        "{ shutdown: ['x', 'Shut'], lock: 3, cancel: [] }",
        "{ run_cmd: 'cmd /c echo', run_interval: -5, use_shell: true }",
        "{ run_cmd: '' }",
        "{ label: 'x' }",
        "'C:'",
        "'Berlin'",
        "'imperial'",
        "{ show_week_numbers: 'yes' }",
        "[1, 2, [3]]",
        "'%'",
        "'{'",
        "'}'",
        "'{{a}}'",
    ];
    let mut rng = Lcg(2026);
    for _ in 0..4_000 {
        let n = 1 + rng.below(5);
        let mut widgets = String::new();
        let mut names = Vec::new();
        for i in 0..n {
            let name = format!("w{i}");
            let mut options = String::new();
            for _ in 0..rng.below(5) {
                options.push_str(&format!("{}: {}, ", keys[rng.below(keys.len())], values[rng.below(values.len())]));
            }
            widgets.push_str(&format!(
                "  {name}: {{ type: '{}', options: {{ {options} }} }}\n",
                types[rng.below(types.len())]
            ));
            names.push(format!("'{name}'"));
        }
        let yaml = format!(
            "bars:\n  b:\n    screens: ['*']\n    widgets: {{ left: [{}], right: [{}] }}\nwidgets:\n{widgets}",
            names.join(", "),
            names[rng.below(names.len())]
        );
        let (cfg, report) = yasb(&yaml, Some(".yasb-bar { color: red; } .widget { padding: 1px 2px; }"));
        let text = cfg.to_minimal_toml().unwrap();
        let reloaded = tessera_config::parse_str(&text, "fuzz").unwrap_or_else(|e| panic!("{e}\n{yaml}\n{text}"));
        let errors: Vec<_> = tessera_config::validate(&reloaded)
            .into_iter()
            .filter(|d| d.severity == tessera_config::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}\n{yaml}\n{text}\n{}", report.to_markdown());
    }
}

/// YAML aliases are expanded by copying the anchored node, so a few lines grow exponentially
/// ("billion laughs"). A 1 KB file must not take seconds or gigabytes.
#[test]
fn yasb_yaml_alias_expansion_is_bounded() {
    let mut yaml = String::from("a0: &a0 [x, x, x, x, x, x, x, x]\n");
    for i in 1..7 {
        let refs = vec![format!("*a{}", i - 1); 8].join(", ");
        yaml.push_str(&format!("a{i}: &a{i} [{refs}]\n"));
    }
    yaml.push_str(
        "bars:\n  b:\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n",
    );
    assert!(yaml.len() < 1_024, "{} bytes", yaml.len());
    let start = Instant::now();
    let _ = yasb(&yaml, None);
    let took = start.elapsed();
    assert!(took < Duration::from_secs(1), "a {} byte file took {took:?} (8^7 = 2 million nodes)", yaml.len());
}

/// Deeply nested flow collections: the YAML loader and the YAML → JSON conversion recurse per
/// level. Run in a child thread with the default 2 MiB stack of spawned threads.
#[test]
fn yasb_deeply_nested_flow_yaml_does_not_overflow_the_stack() {
    let depth = 50_000;
    let yaml = format!("bars: {}{}\n", "[".repeat(depth), "]".repeat(depth));
    let handle = std::thread::Builder::new().stack_size(2 << 20).spawn(move || yasb(&yaml, None).1.to_markdown());
    let md = handle.unwrap().join().unwrap();
    assert!(md.contains("cannot parse") || md.contains("bars"), "{md}");
}

/// The same with block sequences (`- - - - x`): no flow level limit applies to them.
#[test]
fn yasb_deeply_nested_block_yaml_does_not_overflow_the_stack() {
    let depth = 20_000;
    let yaml = format!("bars:\n  b: {}x\n", "- ".repeat(depth));
    let handle = std::thread::Builder::new().stack_size(2 << 20).spawn(move || yasb(&yaml, None).1.to_markdown());
    let md = handle.unwrap().join().unwrap();
    assert!(md.contains("cannot parse") || md.contains("bars"), "{md}");
}

/// Random komorebi.bar.json documents (valid JSON of unexpected shapes) never panic.
#[test]
fn komorebi_bar_migration_survives_random_json() {
    let values = [
        "null",
        "true",
        "1",
        "-5",
        "1e308",
        "\"x\"",
        "[]",
        "{}",
        "[{}]",
        "[{\"Time\": 1}]",
        "[{\"Komorebi\": []}]",
        "{\"x\": -1, \"y\": 1e300}",
        "{\"start\": {\"x\": \"a\"}}",
        "{\"index\": -1}",
        "{\"Custom\": 5}",
        "[{\"Date\": {\"format\": {\"Custom\": \"%Q\"}}}]",
        "[{\"Komorebi\": {\"workspaces\": 3}}]",
    ];
    let keys = [
        "left_widgets",
        "center_widgets",
        "right_widgets",
        "position",
        "monitor",
        "height",
        "font_size",
        "transparency_alpha",
        "background",
        "theme",
        "widget_spacing",
        "font_family",
    ];
    let mut rng = Lcg(99);
    for _ in 0..5_000 {
        let n = rng.below(6);
        let body: Vec<String> = (0..n)
            .map(|_| format!("\"{}\": {}", keys[rng.below(keys.len())], values[rng.below(values.len())]))
            .collect();
        let json = format!("{{{}}}", body.join(", "));
        let (cfg, _) = komorebi_bar(&json);
        // Whatever the input, the result is a configuration the loader accepts.
        let text = cfg.to_minimal_toml().unwrap();
        tessera_config::parse_str(&text, "fuzz").unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// komorebi-bar
// ---------------------------------------------------------------------------------------------

/// komorebi-bar positions are screen coordinates (its default is the monitor's own rectangle).
/// A bar on a secondary monitor that starts at that monitor's left edge (x = 1920) must not
/// become a 1920 px left margin, which leaves a 1 px wide bar on a 1920 px monitor.
#[test]
fn komorebi_bar_on_a_secondary_monitor_keeps_its_width() {
    let (cfg, report) = komorebi_bar(
        r#"{"monitor": {"index": 1}, "height": 30,
                "position": {"start": {"x": 1920, "y": 0}, "end": {"x": 1920, "y": 30}},
                "left_widgets": [{"Komorebi": {"workspaces": {"enable": true}}}]}"#,
    );
    assert!(
        cfg.bar.margin.left < 100,
        "margin.left = {} (the whole width of the monitor)\n{}",
        cfg.bar.margin.left,
        report.to_markdown()
    );
}

/// Overrides are merged per monitor in order, options that are not given are kept, and the
/// widget tables are shared.
#[test]
fn overrides_merge_property() {
    let cfg: Config = tessera_config::parse_str(
        r#"
            [bar]
            height = 30
            left = ["workspaces"]
            right = ["clock"]
            [[bar.overrides]]
            monitors = ["LG"]
            right = []
            [[bar.overrides]]
            monitors = [1]
            height = 24
            [[bar.overrides]]
            position = "bottom"
            "#,
        "t",
    )
    .unwrap();
    for (index, model) in [(0usize, "DELL"), (1, "DELL"), (0, "LG Ultra"), (1, "LG Ultra")] {
        let facts = MonitorFacts { index, primary: index == 0, model, alias: None, id: "id" };
        let b = cfg.bar.for_monitor(&facts);
        assert_eq!(b.position, tessera_config::bar::BarPosition::Bottom, "the last entry applies to all");
        assert_eq!(b.height, if index == 1 { 24 } else { 30 });
        assert_eq!(b.right.is_empty(), model.starts_with("LG"));
        assert_eq!(b.left, ["workspaces"]);
        assert!(b.overrides.is_empty());
        assert_eq!(b.widgets, cfg.bar.widgets);
    }
    assert!(matches!(&cfg.bar.overrides[0].monitors, BarMonitors::List(l) if l == &[BarMonitor::Name("LG".into())]));
}

// ---------------------------------------------------------------------------------------------
// Documentation
// ---------------------------------------------------------------------------------------------

/// docs/configuration.md is "the complete configuration reference" (docs/migration.md). Every
/// key of `[bar]` and of `[bar.widgets.<name>]` must be listed in its `[bar]` section, and every
/// widget type in the `type` row.
#[test]
fn configuration_md_documents_every_bar_option() {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/configuration.md")).unwrap();
    let start = doc.find("## [bar]").unwrap();
    let end = start + doc[start..].find("## [wallpaper]").unwrap();
    let section = &doc[start..end];
    let split = section.find("### [bar.widgets.<name>]").unwrap();
    let (bar_table, widget_table) = section.split_at(split);
    let mut missing = Vec::new();
    for (what, schema, section) in [
        ("bar", serde_json::to_value(schemars::schema_for!(tessera_config::BarConfig)).unwrap(), bar_table),
        (
            "widget",
            serde_json::to_value(schemars::schema_for!(tessera_config::bar::WidgetConfig)).unwrap(),
            widget_table,
        ),
    ] {
        for key in schema["properties"].as_object().unwrap().keys() {
            if !section.contains(&format!("| `{key}` |")) {
                missing.push(format!("{what}.{key}"));
            }
        }
    }
    for kind in tessera_config::bar::WidgetKind::ALL {
        if !section.contains(&format!("`\"{}\"`", kind.name())) {
            missing.push(format!("type {}", kind.name()));
        }
    }
    if !section.contains("\"blur\"") {
        missing.push("backdrop \"blur\"".to_owned());
    }
    assert!(missing.is_empty(), "docs/configuration.md [bar] misses {} entries: {missing:?}", missing.len());
}

/// A `weather` widget placed by its kind name without a `[bar.widgets.weather]` table has no
/// place: it can never show anything, yet `tesserac check` says nothing (the check only looks
/// at widget tables). docs/bar.md: "it needs a place".
#[test]
fn weather_widget_without_a_table_is_reported() {
    let cfg = tessera_config::parse_str("[bar]\nright = [\"weather\", \"clock\"]\n", "t").unwrap();
    let diagnostics = tessera_config::validate(&cfg);
    assert!(
        diagnostics.iter().any(|d| d.path.contains("weather") || d.message.contains("weather")),
        "no diagnostic for a weather widget without a place: {diagnostics:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Work area offsets
// ---------------------------------------------------------------------------------------------

/// komorebi users with yasb's `windows_app_bar: false` keep tiled windows clear of yasb with
/// komorebi's top work area offset. The migrated bar does not reserve space either
/// (`reserve_space = false`, it floats above the windows), so the offset is still needed; the
/// migration nevertheless reduces it by the bar height ("Tessera's bar reserves its own space")
/// and the bar then covers the top of every tiled window.
#[test]
fn yasb_floating_bar_keeps_the_work_area_offset() {
    let komorebi = r#"{"global_work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 0}}"#;
    let yaml = "bars:\n  b:\n    window_flags: { windows_app_bar: false }\n    dimensions: { height: 32 }\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n";
    let (cfg, report) = migrate(&MigrationInput {
        komorebi_json: Some(komorebi.into()),
        yasb_config: Some(yaml.into()),
        ..MigrationInput::default()
    });
    assert!(!cfg.bar.reserve_space);
    let top = cfg.general.global_work_area_offset.top;
    assert!(
        top >= 32,
        "the floating bar (reserve_space = false) covers {} px of the tiled windows: offset.top = {top}\n{}",
        32 - top,
        report.to_markdown()
    );
}

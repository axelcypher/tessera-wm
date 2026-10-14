use tessera_core::Color;

use super::*;
use crate::migrate::{MigrationInput, ReportLevel, migrate as migrate_all};

/// A configuration in the style of yasb's default `config.yaml` (komorebi workspaces, Nerd Font
/// icons written as surrogate pairs, callbacks, a widget that is defined but not placed).
const CONFIG: &str = r#"
watch_stylesheet: true
watch_config: true
debug: false
komorebi:
  start_command: "komorebic start --whkd"
  stop_command: "komorebic stop --whkd"
  reload_command: "komorebic stop --whkd && komorebic start --whkd"
bars:
  primary-bar:
    enabled: true
    screens: ['*']
    class_name: "yasb-bar"
    alignment:
      position: "top"
      center: false
    blur_effect:
      enabled: true
      acrylic: false
      dark_mode: false
      round_corners: false
      border_color: System
    window_flags:
      always_on_top: false
      windows_app_bar: true
    dimensions:
      width: "100%"
      height: 32
    padding:
      top: 4
      left: 4
      bottom: 4
      right: 4
    widgets:
      left: ["home", "komorebi_workspaces", "komorebi_active_layout", "active_window"]
      center: ["clock"]
      right: ["media", "cpu", "memory", "disk", "traffic", "weather", "wifi", "volume", "battery", "systray", "power_menu"]
widgets:
  home:
    type: "yasb.home.HomeWidget"
    options:
      label: "<span>\udb80\udf3a</span>"
      menu_list:
        - { title: "User Home", path: "~" }
  komorebi_workspaces:
    type: "komorebi.workspaces.WorkspaceWidget"
    options:
      label_offline: "Komorebi Offline"
      label_workspace_btn: "\udb81\udc3d"
      label_workspace_active_btn: "\udb81\udc3e"
      label_workspace_populated_btn: "\udb81\udc3d"
      label_default_name: "{index}"
      label_zero_index: false
      hide_empty_workspaces: false
      hide_if_offline: false
      animation: true
  komorebi_active_layout:
    type: "komorebi.active_layout.ActiveLayoutWidget"
    options:
      hide_if_offline: true
      label: "{icon}"
      layouts: ['bsp', 'columns', 'rows', 'grid', 'vertical_stack', 'horizontal_stack', 'ultrawide_vertical_stack', 'right_main_vertical_stack']
      layout_icons:
        bsp: "BSP"
        columns: "COLS"
        rows: "ROWS"
        grid: "GRID"
        vertical_stack: "V-STACK"
        horizontal_stack: "H-STACK"
        ultrawide_vertical_stack: "W-STACK"
        right_main_vertical_stack: "RMV-STACK"
        monocle: "MONOCLE"
        maximised: "MAX"
        floating: "FLOATING"
        paused: "PAUSED"
      callbacks:
        on_left: 'next_layout'
        on_middle: 'toggle_monocle'
        on_right: 'prev_layout'
  active_window:
    type: "yasb.active_window.ActiveWindowWidget"
    options:
      label: "{win[title]}"
      label_alt: "[class_name='{win[class_name]}' exe='{win[process][name]}' hwnd={win[hwnd]}]"
      label_no_window: ""
      label_icon: true
      label_icon_size: 14
      max_length: 56
      max_length_ellipsis: "..."
      monitor_exclusive: true
  clock:
    type: "yasb.clock.ClockWidget"
    options:
      label: "<span>\uf017</span> {%a, %d %b %H:%M}"
      label_alt: "{%A %d %B %Y, %H:%M:%S}"
      timezones: []
      calendar:
        blur: true
        round_corners: true
        alignment: "center"
        show_week_numbers: true
      callbacks:
        on_left: "toggle_calendar"
        on_right: "toggle_label"
  media:
    type: "yasb.media.MediaWidget"
    options:
      label: "{title}"
      label_alt: "{artist} - {title}"
      max_field_size:
        label: 20
        label_alt: 30
      show_thumbnail: true
      controls_only: false
      controls_left: true
      hide_empty: true
      thumbnail_alpha: 80
      thumbnail_padding: 8
      thumbnail_corner_radius: 16
      icons:
        prev_track: "\uf048"
        next_track: "\uf051"
        play: "\uf04b"
        pause: "\uf04c"
  cpu:
    type: "yasb.cpu.CpuWidget"
    options:
      label: "<span>\uf4bc</span> {info[percent][total]}%"
      label_alt: "<span>\uf437</span> {info[histograms][cpu_percent]}"
      update_interval: 2000
      histogram_icons: ['\u2581', '\u2581', '\u2582', '\u2583', '\u2584', '\u2585', '\u2586', '\u2587', '\u2588']
      histogram_num_columns: 8
      callbacks:
        on_right: "exec cmd /c Taskmgr"
  memory:
    type: "yasb.memory.MemoryWidget"
    options:
      label: "<span>\uf4bc</span> {virtual_mem_free}"
      label_alt: "<span>\uf4bc</span> {virtual_mem_percent}%"
      update_interval: 10000
      callbacks:
        on_right: "do_nothing"
  disk:
    type: "yasb.disk.DiskWidget"
    options:
      label: "{volume_label} {space[used][percent]}"
      label_alt: "{volume_label} {space[used][gb]} / {space[total][gb]}"
      volume_label: "D"
      update_interval: 60
  traffic:
    type: "yasb.traffic.TrafficWidget"
    options:
      label: "\ueb01 \ueab4 {download_speed} | \ueab7 {upload_speed}"
      label_alt: "\ueb01 \ueab4 {upload_speed} | \ueab7 {download_speed}"
      update_interval: 1000
  weather:
    type: "yasb.weather.WeatherWidget"
    options:
      label: "<span>{icon}</span> {temp}"
      label_alt: "{location}: Min {min_temp}, Max {max_temp}, Humidity {humidity}"
      api_key: "0123456789abcdef"
      update_interval: 600
      hide_decimal: true
      location: "Los Angeles, CA, USA"
      units: "imperial"
  wifi:
    type: "yasb.wifi.WifiWidget"
    options:
      label: "<span>{wifi_icon}</span>"
      label_alt: "{wifi_name} {wifi_strength}%"
      update_interval: 5000
      callbacks:
        on_left: "exec cmd.exe /c start ms-settings:network"
        on_right: "toggle_label"
  volume:
    type: "yasb.volume.VolumeWidget"
    options:
      label: "<span>{icon}</span> {level}"
      label_alt: "{volume}"
      volume_icons:
        - "\ueee8"
        - "\uf026"
        - "\uf027"
        - "\uf027"
        - "\uf028"
      callbacks:
        on_right: "exec cmd.exe /c start ms-settings:sound"
  battery:
    type: "yasb.battery.BatteryWidget"
    options:
      label: "<span>{icon}</span>{percent}%"
      label_alt: "{icon} {percent}% | time: {time_remaining}"
      charging_options:
        icon_format: "{charging_icon}"
  systray:
    type: "yasb.systray.SystrayWidget"
    options:
      class_name: "systray"
      label_collapsed: "▼"
      label_expanded: "▶"
  power_menu:
    type: "yasb.power_menu.PowerMenuWidget"
    options:
      label: "\uf011"
      uptime: True
      blur: False
      blur_background: True
      animation_duration: 250
      button_row: 3
      buttons:
        shutdown: ["\uf011", "Shut Down"]
        restart: ["\uead2", "Restart"]
        signout: ["\udb80\udf43", "Sign out"]
        hibernate: ["\uf28e", "Hibernate"]
        sleep: ["\u23fe", "Sleep"]
        cancel: ["", "Cancel"]
  github:
    type: "yasb.github.GithubWidget"
    options:
      label: "<span>\ueba1</span>"
"#;

/// A stylesheet in the style of the Catppuccin themes shared for yasb.
const STYLES: &str = r#"
/* Catppuccin Mocha */
:root {
    --dark-bg: #1e1e2e;
    --text: #cdd6f4;
    --blue: #89b4fa;
    --surface0: #313244;
    --overlay0: #6c7086;
}
* {
    font-size: 12px;
    color: var(--text);
    font-weight: 500;
    font-family: "JetBrainsMono NFP", "Segoe UI";
    margin: 0;
    padding: 0;
}
.yasb-bar {
    padding: 0 4px;
    background-color: rgba(30, 30, 46, 0.85);
}
.widget {
    padding: 0 8px;
    margin: 0 2px;
    background-color: var(--surface0);
    border-radius: 8px;
}
.widget .label {
    padding: 0px 2px;
}
.widget .label.alt {
    padding: 0 8px;
}
.komorebi-workspaces .ws-btn {
    color: var(--overlay0);
    background: transparent;
}
.komorebi-workspaces .ws-btn.active {
    color: var(--blue);
}
.komorebi-workspaces .ws-btn:hover {
    color: #b4befe;
}
.clock-widget {
    background-color: var(--blue);
    border-radius: 12px;
}
.clock-widget .label {
    color: #11111b;
    font-weight: 700;
}
.cpu-widget .icon { color: #f38ba8; }
.power-menu-widget .label { color: #f38ba8; font-size: 14px; }
.power-menu-popup .button { background-color: #313244; }
@media (max-width: 800px) { .widget { padding: 0 4px; } }
"#;

fn run(yaml: &str, css: Option<&str>) -> (Config, MigrationReport) {
    let mut cfg = Config::default();
    let mut report = MigrationReport::default();
    assert!(migrate(yaml, css, &mut cfg, &mut report), "{}", report.to_markdown());
    (cfg, report)
}

fn action(text: &str) -> Option<WidgetActions> {
    Some(WidgetActions::One(WidgetAction::parse(text).unwrap()))
}

#[test]
fn a_realistic_configuration_is_migrated() {
    let (cfg, report) = run(CONFIG, Some(STYLES));
    let md = report.to_markdown();
    let bar = &cfg.bar;
    assert_eq!(bar.left, ["komorebi_workspaces", "komorebi_active_layout", "active_window"], "{md}");
    assert_eq!(bar.center, ["clock"]);
    assert_eq!(
        bar.right,
        ["media", "cpu", "memory", "disk", "traffic", "weather", "wifi", "volume", "battery", "systray", "power_menu"]
    );
    assert_eq!((bar.height, bar.position, bar.padding), (32, BarPosition::Top, 4.0));
    assert_eq!((bar.backdrop, bar.reserve_space), (Backdrop::Blur, true));
    assert_eq!(bar.monitors, BarMonitors::default());

    let w = |name: &str| bar.widgets.get(name).unwrap_or_else(|| panic!("{name} missing: {md}"));
    let clock = w("clock");
    assert_eq!(clock.kind, None, "named after its kind");
    assert_eq!(clock.format.as_deref(), Some("\u{f017} %a, %d %b %H:%M"));
    assert_eq!(clock.alt_format.as_deref(), Some("%A %d %B %Y, %H:%M:%S"));
    assert_eq!(clock.on_click, Some(WidgetActions::from(BarAction::Popup)));
    assert_eq!(clock.on_right_click, Some(WidgetActions::from(BarAction::ToggleAlt)));
    assert_eq!(clock.week_numbers, Some(true));

    let ws = w("komorebi_workspaces");
    assert_eq!(ws.kind, Some(WidgetKind::Workspaces));
    assert_eq!(ws.format.as_deref(), Some("\u{f043d}"), "surrogate pair escapes are decoded");
    assert_eq!(ws.active_format.as_deref(), Some("\u{f043e}"));
    assert_eq!(ws.offline_label.as_deref(), Some("Komorebi Offline"));
    assert_eq!(ws.hide_empty, Some(false));

    let layout = w("komorebi_active_layout");
    let icons = layout.icons.as_ref().unwrap();
    assert_eq!(icons.get("vertical-stack").map(String::as_str), Some("V-STACK"));
    assert_eq!(icons.get("paused").map(String::as_str), Some("PAUSED"));
    assert!(!icons.contains_key("maximised"));
    assert_eq!(layout.offline_label.as_deref(), Some(""));
    assert_eq!(layout.on_click, action("cycle-layout next"));
    assert_eq!(layout.on_middle_click, action("toggle-monocle"));
    assert_eq!(cfg.layout.cycle.len(), 8);
    assert_eq!(cfg.layout.cycle[4], Layout::VerticalStack);

    let title = w("active_window");
    assert_eq!(title.format.as_deref(), Some("{title}"));
    assert_eq!(title.alt_format.as_deref(), Some("[class_name='{class}' exe='{exe}' hwnd=]"));
    assert_eq!(title.max_length, Some(56));
    assert!(md.contains("{win[hwnd]}"), "{md}");

    let cpu = w("cpu");
    assert_eq!(cpu.format.as_deref(), Some("\u{f4bc} {percent}%"));
    assert_eq!(cpu.interval_ms, Some(2_000));
    assert_eq!(cpu.on_right_click, action("exec cmd /c Taskmgr"));
    assert!(md.contains("{info[histograms][cpu_percent]}"));
    assert_eq!(w("memory").on_right_click, Some(WidgetActions::Many(Vec::new())));
    assert_eq!(w("memory").alt_format.as_deref(), Some("\u{f4bc} {percent}%"));

    let disk = w("disk");
    assert_eq!(disk.path.as_deref(), Some("D:\\"));
    assert_eq!(disk.format.as_deref(), Some("D: {percent}%"));
    assert_eq!(disk.alt_format.as_deref(), Some("D: {used:GB} / {total:GB}"));
    assert_eq!(disk.interval_ms, Some(60_000), "seconds for the disk widget");

    let traffic = w("traffic");
    assert_eq!(traffic.kind, Some(WidgetKind::Network));
    assert_eq!(traffic.format.as_deref(), Some("\u{eb01} \u{eab4} {down} | \u{eab7} {up}"));

    let weather = w("weather");
    assert_eq!(weather.location.as_deref(), Some("Los Angeles, CA, USA"));
    assert_eq!((weather.units, weather.interval_ms), (Some(WeatherUnits::Imperial), Some(600_000)));
    assert_eq!(weather.format.as_deref(), Some("{icon} {temp}{unit}"));
    assert_eq!(weather.alt_format.as_deref(), Some("{place}: Min {min}{unit}, Max {max}{unit}, Humidity {humidity}%"));
    assert!(md.contains("api_key is not needed"));

    let wifi = w("wifi");
    assert_eq!((wifi.format.as_deref(), wifi.alt_format.as_deref()), (Some("{icon}"), Some("{ssid} {signal}%")));
    assert_eq!(wifi.on_click, action("exec cmd.exe /c start ms-settings:network"));
    assert_eq!(w("volume").format.as_deref(), Some("{icon} {volume}%"));
    assert_eq!(w("battery").format.as_deref(), Some("{icon} {percent}%"));
    assert_eq!(w("battery").alt_format.as_deref(), Some("{icon} {percent}% | time: {time}"));
    assert_eq!(w("systray").kind, Some(WidgetKind::Tray));

    let power = w("power_menu");
    assert_eq!(power.kind, Some(WidgetKind::Power));
    let menu = power.menu.as_ref().unwrap();
    assert_eq!(menu.len(), 5, "cancel is dropped: {menu:?}");
    assert_eq!(
        menu[2],
        PowerMenuItem::Entry(PowerMenuEntry {
            label: Some("Sign out".into()),
            action: Some(PowerAction::SignOut),
            ..Default::default()
        })
    );

    // Widgets without an equivalent and widgets that are not placed are reported.
    assert!(md.contains("yasb.home.HomeWidget") && md.contains("widgets.github is not placed"), "{md}");

    // styles.css
    assert_eq!(bar.font_family, "JetBrainsMono NFP");
    assert_eq!(bar.font_size, 12.0);
    assert_eq!(bar.foreground, Color::rgb(0xcd, 0xd6, 0xf4));
    assert_eq!(bar.background, Color::rgba(30, 30, 46, 217));
    assert_eq!(bar.widget_background, Some(Color::rgb(0x31, 0x32, 0x44)));
    assert_eq!((bar.widget_padding, bar.widget_corner_radius, bar.widget_spacing), (8.0, 8.0, 4.0));
    assert_eq!(bar.accent, Color::rgb(0x89, 0xb4, 0xfa));
    assert_eq!(bar.muted, Color::rgb(0x6c, 0x70, 0x86));
    assert_eq!(clock.background, Some(Color::rgb(0x89, 0xb4, 0xfa)));
    assert_eq!(clock.foreground, Some(Color::rgb(0x11, 0x11, 0x1b)));
    assert_eq!((clock.corner_radius, clock.font_weight), (Some(12.0), Some(FontWeight(700))));
    assert_eq!((power.foreground, power.font_size), (Some(Color::rgb(0xf3, 0x8b, 0xa8)), Some(14.0)));
    for unmapped in [".cpu-widget .icon", ".power-menu-popup .button", ".komorebi-workspaces .ws-btn:hover"] {
        assert!(md.contains(unmapped), "{unmapped} is reported: {md}");
    }
    assert!(md.contains("font-weight: 500"), "an unsupported property of a mapped rule is reported: {md}");
    assert!(md.contains("drawn with the font 'JetBrainsMono NFP'"), "{md}");

    // The result is a valid configuration.
    let errors: Vec<_> = crate::validate(&cfg).into_iter().filter(|d| d.severity == crate::Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(report.count(ReportLevel::Migrated) > 20);
}

#[test]
fn further_bars_become_per_monitor_overrides() {
    let yaml = r#"
bars:
  main:
    screens: ['DELL U2720Q']
    widgets: { left: ["clock"], right: ["cpu"] }
  laptop:
    screens: ['BOE0A1B', 'DELL U2720Q']
    alignment: { position: "bottom" }
    dimensions: { height: 28 }
    widgets: { left: ["clock"], center: [], right: ["battery", "nowhere"] }
  off:
    enabled: false
    widgets: { left: ["cpu"] }
widgets:
  clock: { type: "yasb.clock.ClockWidget", options: { label: "{%H:%M}" } }
  cpu: { type: "yasb.cpu.CpuWidget" }
  battery: { type: "yasb.battery.BatteryWidget" }
"#;
    let (cfg, report) = run(yaml, None);
    let md = report.to_markdown();
    assert_eq!(
        cfg.bar.monitors,
        BarMonitors::List(vec![BarMonitor::Name("DELL U2720Q".into()), BarMonitor::Name("BOE0A1B".into())])
    );
    assert_eq!(cfg.bar.overrides.len(), 1);
    let o = &cfg.bar.overrides[0];
    assert_eq!((o.position, o.height), (Some(BarPosition::Bottom), Some(28)));
    assert_eq!(o.right.as_deref(), Some(&["battery".to_owned()][..]), "an undefined widget is dropped");
    assert!(md.contains("'nowhere' is not defined") && md.contains("bars.off is disabled"), "{md}");
    assert!(md.contains("no styles.css was given"));
    let errors: Vec<_> = crate::validate(&cfg).into_iter().filter(|d| d.severity == crate::Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn custom_weather_and_unknown_widgets() {
    let yaml = r#"
bars:
  bar:
    widgets: { right: ["vpn", "rain", "notes", "lang"] }
widgets:
  vpn:
    type: "yasb.custom.CustomWidget"
    options:
      label: "<span class='icon'>VPN</span> {data}"
      class_name: "vpn-widget"
      exec_options:
        run_cmd: "powershell -NoProfile -Command Get-VpnConnection"
        run_interval: 500
        return_format: "string"
        use_shell: true
  rain:
    type: "yasb.weather.WeatherWidget"
    options: { label: "{temp}", api_key: "x" }
  notes:
    type: "yasb.notes.NotesWidget"
    options: {}
  lang:
    type: "yasb.language.LanguageWidget"
    options:
      label: "{lang[language_code]}-{lang[country_code]}"
      label_alt: "{lang[full_name]}"
      update_interval: 5
"#;
    let css = ".vpn-widget .label { color: rgb(166 227 161); } .vpn-widget:hover { background: #45475a80; }";
    let (cfg, report) = run(yaml, Some(css));
    let md = report.to_markdown();
    assert_eq!(cfg.bar.right, ["vpn", "lang"], "{md}");
    let vpn = &cfg.bar.widgets["vpn"];
    assert_eq!(vpn.kind, Some(WidgetKind::Custom));
    assert_eq!(vpn.command.as_deref(), Some("cmd /c powershell -NoProfile -Command Get-VpnConnection"));
    assert_eq!(vpn.interval_ms, Some(1_000), "custom commands run at most every second");
    assert_eq!(vpn.format.as_deref(), Some("VPN {output}"));
    assert_eq!(vpn.foreground, Some(Color::rgb(166, 227, 161)));
    assert_eq!(vpn.hover_background, Some(Color::rgba(0x45, 0x47, 0x5a, 0x80)));
    let lang = &cfg.bar.widgets["lang"];
    assert_eq!((lang.format.as_deref(), lang.alt_format.as_deref()), (Some("{name}"), Some("{name}")));
    assert_eq!(lang.interval_ms, Some(5_000));
    assert!(md.contains("has no location") && md.contains("yasb.notes.NotesWidget"), "{md}");
}

#[test]
fn labels_and_clock_formats() {
    let mut notes = LabelNotes::default();
    let mut report = MigrationReport::default();
    let map = &[("{a}", "{x}")];
    assert_eq!(
        convert_label("<span class=\"i\">\u{f017}</span>  {a} &amp; {b}", &[], map, "ctx", &mut notes, &mut report),
        "\u{f017} {x} &"
    );
    assert!(notes.markup && notes.icons);
    assert!(report.to_markdown().contains("ctx: placeholder(s) {b}"));
    let mut report = MigrationReport::default();
    assert_eq!(clock_format("100% {%H:%M} {tz} {icon}", "c", &mut notes, &mut report), "100%% %H:%M {icon}");
    assert!(report.to_markdown().contains("{tz}"));
    assert_eq!(strip_markup("<b>bold</b><br/>x").0, "bold x");
}

#[test]
fn callbacks_are_translated() {
    let ok = |v: &str, k: WidgetKind| callback(v, k).unwrap();
    assert_eq!(ok("toggle_label", WidgetKind::Cpu), WidgetActions::from(BarAction::ToggleAlt));
    assert_eq!(ok("toggle_calendar", WidgetKind::Clock), WidgetActions::from(BarAction::Popup));
    assert_eq!(ok("toggle_volume_menu", WidgetKind::Volume), WidgetActions::from(BarAction::Popup));
    assert_eq!(ok("toggle_mute", WidgetKind::Volume), WidgetActions::from(BarAction::ToggleMute));
    assert_eq!(ok("do_nothing", WidgetKind::Cpu), WidgetActions::Many(Vec::new()));
    assert_eq!(ok("exec  explorer.exe ", WidgetKind::Cpu).actions()[0].to_string(), "exec explorer.exe");
    assert!(callback("toggle_calendar", WidgetKind::Cpu).is_err(), "no popup on a cpu widget");
    assert!(callback("toggle_github_menu", WidgetKind::Custom).is_err());
    assert!(callback("exec ", WidgetKind::Cpu).is_err());
}

#[test]
fn the_css_reader() {
    let rules = parse_css("/* c */ a, .b  .c { color: red !important; ; x } @media (x) { .d { y: z } } .e{}");
    assert_eq!(rules.len(), 2, "{rules:?}");
    assert_eq!(rules[0].selectors, ["a", ".b .c"]);
    assert_eq!(rules[0].declarations, [("color".to_owned(), "red".to_owned())]);
    let vars: BTreeMap<String, String> = [("--a".to_owned(), "#fff".to_owned())].into_iter().collect();
    assert_eq!(resolve_vars("1px solid var(--a)", &vars), "1px solid #fff");
    assert_eq!(resolve_vars("var(--missing, #000)", &vars), "#000");
    assert_eq!(css_color("rgba(255, 0, 0, 50%)"), Some(Color::rgba(255, 0, 0, 128)));
    assert_eq!(css_color("rgb(100% 0% 0% / 0.5)"), Some(Color::rgba(255, 0, 0, 128)));
    assert_eq!(css_color("#11223344"), Some(Color::rgba(0x11, 0x22, 0x33, 0x44)));
    assert_eq!(css_color("transparent").map(|c| c.a), Some(0));
    assert_eq!(css_color("hsl(0, 0%, 0%)"), None);
    assert_eq!(css_px("9pt"), Some(12.0));
    assert_eq!(css_px("1em"), None);
    assert_eq!(css_box("2px 6px"), Some([2.0, 6.0, 2.0, 6.0]));
    assert_eq!(css_box("1px 2px 3px 4px"), Some([1.0, 2.0, 3.0, 4.0]));
    assert_eq!(css_border("1px solid rgba(255, 255, 255, 0.1)"), Some((1.0, Some(Color::rgba(255, 255, 255, 26)))));
    assert_eq!(css_font(" 'Segoe UI Variable', sans-serif"), Some("Segoe UI Variable".into()));
    assert_eq!(css_background("linear-gradient(#000, #fff)"), None);
}

#[test]
fn broken_files_are_reported() {
    let mut cfg = Config::default();
    let mut report = MigrationReport::default();
    assert!(!migrate("bars: [unclosed", None, &mut cfg, &mut report));
    assert!(report.to_markdown().contains("cannot parse"));
    let mut report = MigrationReport::default();
    assert!(!migrate("widgets: {}\n", None, &mut cfg, &mut report));
    assert!(report.to_markdown().contains("no enabled bar"));
    assert_eq!(fix_surrogate_escapes(r#""\ud83d\ude00 \udc00""#), r#""\U0001F600 \uFFFD""#);
}

#[test]
fn yasb_replaces_komorebi_bar_and_its_offset() {
    let komorebi = r#"{"global_work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 0}}"#;
    let (cfg, report) = migrate_all(&MigrationInput {
        komorebi_json: Some(komorebi.into()),
        bar_json: Some("{}".into()),
        yasb_config: Some("bars:\n  b:\n    dimensions: { height: 30 }\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n".into()),
        ..MigrationInput::default()
    });
    let md = report.to_markdown();
    assert!(cfg.bar.enabled);
    assert_eq!(cfg.bar.left, ["clock"]);
    assert_eq!(cfg.general.global_work_area_offset.top, 10, "the bar's own height is reserved by Tessera: {md}");
    assert!(md.contains("only the yasb bar was migrated"), "{md}");
    let (_, report) = migrate_all(&MigrationInput { yasb_styles: Some("* {}".into()), ..MigrationInput::default() });
    assert!(report.to_markdown().contains("only migrated together"));
}

const ONE_CLOCK: &str = "widgets:\n  clock: { type: 'yasb.clock.ClockWidget', options: { label: '{%H:%M}' } }\n  cpu: { type: 'yasb.cpu.CpuWidget' }\n";

/// V2-M1: bars on `primary` next to bars on named screens keep every monitor.
#[test]
fn primary_and_named_screens_are_combined() {
    let bars = |main: &str, second: &str| {
        format!(
            "bars:\n  main:\n    screens: {main}\n    widgets: {{ left: ['clock'] }}\n  second:\n    screens: {second}\n    widgets: {{ left: ['cpu'] }}\n{ONE_CLOCK}"
        )
    };
    let dell = || BarMonitor::Name("DELL U2720Q".into());
    let (cfg, _) = run(&bars("['primary']", "['DELL U2720Q']"), None);
    assert_eq!(cfg.bar.monitors, BarMonitors::List(vec![BarMonitor::Primary, dell()]));
    assert_eq!(cfg.bar.overrides[0].monitors, BarMonitors::List(vec![dell()]));
    let (cfg, _) = run(&bars("['DELL U2720Q']", "['primary']"), None);
    assert_eq!(cfg.bar.monitors, BarMonitors::List(vec![dell(), BarMonitor::Primary]));
    assert_eq!(cfg.bar.overrides[0].monitors, BarMonitors::Keyword(BarMonitorKeyword::Primary));
    let one = format!(
        "bars:\n  main:\n    screens: ['primary', 'DELL U2720Q']\n    widgets: {{ left: ['clock'] }}\n{ONE_CLOCK}"
    );
    let (cfg, _) = run(&one, None);
    assert_eq!(cfg.bar.monitors, BarMonitors::List(vec![BarMonitor::Primary, dell()]));
    // A second bar on a monitor the first one already covers replaces it there (reported).
    let (cfg, report) = run(&bars("['*']", "['DELL U2720Q']"), None);
    assert_eq!(cfg.bar.monitors, BarMonitors::default());
    assert!(report.to_markdown().contains("Tessera shows one bar per monitor"), "{}", report.to_markdown());
    let (_, report) = run(&bars("['primary']", "['DELL U2720Q']"), None);
    assert!(!report.to_markdown().contains("one bar per monitor"), "no overlap");
}

/// V2-M2: a bar that does not reserve space keeps komorebi's offsets; one that does reserve
/// space reduces them, and the report says which monitors it could not reduce.
#[test]
fn work_area_offsets_follow_reserve_space() {
    let komorebi = r#"{"global_work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 0}}"#;
    let yasb = |flags: &str, screens: &str| {
        format!(
            "bars:\n  b:\n    screens: {screens}\n    window_flags: {{ windows_app_bar: {flags} }}\n    dimensions: {{ height: 32 }}\n    widgets: {{ left: ['clock'] }}\n{ONE_CLOCK}"
        )
    };
    let run_all = |yaml: String, komorebi: &str| {
        migrate_all(&MigrationInput {
            komorebi_json: Some(komorebi.into()),
            yasb_config: Some(yaml),
            ..MigrationInput::default()
        })
    };
    let (cfg, report) = run_all(yasb("false", "['*']"), komorebi);
    assert!(!cfg.bar.reserve_space);
    assert_eq!(cfg.general.global_work_area_offset.top, 40);
    assert!(report.to_markdown().contains("offsets were kept"), "{}", report.to_markdown());
    let (cfg, _) = run_all(yasb("true", "['*']"), komorebi);
    assert_eq!(cfg.general.global_work_area_offset.top, 8);
    // Floating without an offset: the report says that the bar covers the windows.
    let (cfg, report) = run_all(yasb("false", "['*']"), "{}");
    assert_eq!(cfg.general.global_work_area_offset.top, 0);
    assert!(report.to_markdown().contains("covers the top of tiled windows"), "{}", report.to_markdown());
    // Reserved, on the primary monitor only: the offset cannot be assigned to an entry.
    let (cfg, report) = run_all(yasb("true", "['primary']"), komorebi);
    assert_eq!(cfg.general.global_work_area_offset.top, 40);
    assert!(report.to_markdown().contains("of the primary monitor was not reduced"), "{}", report.to_markdown());
}

/// V2-N6, V2-N7, V2-N8: `var()` with a function as fallback, the label colour wins over the
/// bar's, class names keep their case.
#[test]
fn css_variables_text_colours_and_class_names() {
    let vars: BTreeMap<String, String> = [("--bg".to_owned(), "#112233".to_owned())].into_iter().collect();
    assert_eq!(resolve_vars("var(--bg, rgb(0, 0, 0))", &vars), "#112233");
    assert_eq!(resolve_vars("var(--none, rgb(1, 2, 3))", &vars), "rgb(1, 2, 3)");
    assert_eq!(resolve_vars("1px solid var(--none, var(--bg))", &vars), "1px solid #112233");
    assert_eq!(resolve_vars("var(--bg", &vars), "var(--bg", "unbalanced: left alone");
    let one = "bars:\n  b:\n    class_name: 'TopBar'\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget', options: { class_name: 'MyClock' } }\n";
    let css = ":root { --Accent: #abcdef; }\n.label { color: #eeeeee; }\n.TopBar { color: #111111; background: var(--Accent); }\n* { color: #222222; }\n.MyClock { color: #333333; }\n.topbar { border: 2px solid red; }";
    let (cfg, report) = run(one, Some(css));
    let md = report.to_markdown();
    assert_eq!(cfg.bar.foreground, Color::rgb(0xee, 0xee, 0xee), "{md}");
    assert_eq!(cfg.bar.background, Color::rgb(0xab, 0xcd, 0xef), "custom properties keep their case: {md}");
    assert_eq!(cfg.bar.widgets["clock"].foreground, Some(Color::rgb(0x33, 0x33, 0x33)), "{md}");
    assert_eq!(cfg.bar.border_width, 0.0, ".topbar is another class than .TopBar");
    assert!(md.contains(".TopBar: not migrated, a rule that styles the text more directly"), "{md}");
    assert!(md.contains("*: not migrated, a rule that styles the text more directly"), "{md}");
    assert!(md.contains("**yasb styles.css**: .label: color"), "{md}");
}

/// V2-N9: Windows' strftime flags become chrono's; formats chrono cannot use are reported.
#[test]
fn windows_strftime_flags() {
    assert_eq!(windows_strftime("%a %#d. %b %#H:%M").0, "%a %-d. %b %-H:%M");
    assert_eq!(windows_strftime("%#A %#x %%#d %#Q").0, "%A %x %%#d %#Q");
    assert_eq!(windows_strftime("%#A").1, ["%#A → %A"]);
    let mut notes = LabelNotes::default();
    let mut report = MigrationReport::default();
    assert_eq!(clock_format("{%a %#d. %b} {%#I:%M %p}", "c", &mut notes, &mut report), "%a %-d. %b %-I:%M %p");
    assert!(report.to_markdown().contains("%#d → %-d"), "{}", report.to_markdown());
    let mut report = MigrationReport::default();
    assert_eq!(clock_format("{%H:%Q}", "c", &mut notes, &mut report), "", "invalid: dropped");
    assert!(report.to_markdown().contains("invalid strftime format '%H:%Q'"), "{}", report.to_markdown());
}

/// V2-N10: nested aliases cannot expand to millions of values.
#[test]
fn alias_expansion_is_bounded() {
    let mut yaml = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for i in 1..6 {
        let refs = vec![format!("*a{}", i - 1); 10].join(", ");
        yaml.push_str(&format!("a{i}: &a{i} [{refs}]\n"));
    }
    let err = parse_yaml(&yaml).err().unwrap_or_default();
    assert!(err.contains("aliases") && err.contains("expand"), "{err}");
    // Ordinary anchors and aliases still work.
    let ok = "base: &base { type: 'yasb.cpu.CpuWidget' }\nbars:\n  b:\n    widgets: { left: ['cpu'] }\nwidgets:\n  cpu: *base\n";
    let (cfg, _) = run(ok, None);
    assert_eq!(cfg.bar.left, ["cpu"]);
}

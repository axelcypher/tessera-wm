//! Review phase 6, attempt 9 (settings UI polish): the new warnings of `tesserac check` about
//! keys a widget type or an RGB backend does not read, against typical configurations.
//!
//! Run: copy to `crates/config/tests/review_p6a9.rs`, then
//! `cargo +1.97.0 test -p tessera-config --locked --test review_p6a9 -- --nocapture`; remove it
//! again afterwards.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::migrate::{MigrationInput, migrate};
use tessera_config::{Config, Severity, parse_str, validate};

/// The warnings about keys that are not read (widget types, RGB backends).
fn unused_key_warnings(cfg: &Config) -> Vec<String> {
    validate(cfg)
        .into_iter()
        .filter(|d| d.severity == Severity::Warning)
        .map(|d| d.to_string())
        .filter(|m| {
            m.contains("not used by") || m.contains("only used by") || m.contains("only the power widget")
        })
        .collect()
}

/// The owner's devices and a bar as the documentation suggests it: no false alarm.
#[test]
fn a_typical_configuration_has_no_unused_key_warnings() {
    let text = r#"
[bar]
enabled = true
left = ["workspaces", "layout", "title"]
center = ["clock"]
right = ["media", "cpu", "memory", "disk", "network", "volume", "microphone", "battery", "weather", "tray", "power"]

[bar.widgets.workspaces]
hide_empty = true
offline_label = "Tessera offline"
[bar.widgets.layout]
icons = { bsp = "B", monocle = "M" }
[bar.widgets.clock]
format = "%H:%M"
alt_format = "%A, %d. %B %Y"
week_numbers = true
tooltip = "%A, %d. %B %Y"
[bar.widgets.cpu]
interval_ms = 2000
warning = 70.0
critical = 90.0
[bar.widgets.disk]
path = "D:\\"
interval_ms = 60000
[bar.widgets.network]
interface = "Ethernet"
[bar.widgets.volume]
step = 5
[bar.widgets.weather]
location = "Berlin"
units = "metric"
interval_ms = 900000
[bar.widgets.power]
menu = ["lock", "sleep", "restart", "shut-down"]

[rgb]
enabled = true

[[rgb.devices]]
name = "Desk strip"
backend = "wled"
host = "10.0.0.20"
led_count = 60

[[rgb.devices]]
name = "GMMK V2 96 ISO"
backend = "qmk"
match = "320f:505a"
layout_file = "C:\\qmk\\keyboard.json"

[[rgb.devices]]
name = "Kone Aimo"
backend = "roccat"
match = "1e7d:2e2c"

[[rgb.devices]]
name = "H115i"
backend = "corsair-hydro"
match = "1b1c:0c17"

[[rgb.devices]]
name = "QuadCast S"
backend = "hyperx-mic"
match = "03f0:028c"

[[rgb.devices]]
name = "Board"
backend = "gigabyte-fusion2"

[[rgb.devices]]
name = "Strip on D_LED1"
backend = "gigabyte-fusion2"
zone = "D_LED1"
led_count = 30

[[rgb.devices]]
name = "Logo"
backend = "gigabyte-fusion2"
zone = "LED2"

[[rgb.devices]]
name = "Trident Z Neo"
backend = "openrgb"

[[rgb.devices]]
name = "RTX 2070 SUPER"
backend = "openrgb"
match = "Gigabyte RTX2070 SUPER"
zone = "Logo"
"#;
    let cfg = parse_str(text, "review").expect("a valid configuration");
    let w = unused_key_warnings(&cfg);
    assert!(w.is_empty(), "false alarms: {w:#?}");
}

/// The TOML examples of the documentation (those that are complete configurations).
#[test]
fn documentation_examples_have_no_unused_key_warnings() {
    let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs");
    let mut found = Vec::new();
    let mut checked = 0;
    for entry in std::fs::read_dir(docs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut block: Option<String> = None;
        for line in text.lines() {
            match &mut block {
                None if line.trim_start().starts_with("```toml") => block = Some(String::new()),
                Some(b) if line.trim_start().starts_with("```") => {
                    if let Ok(cfg) = parse_str(b, "doc") {
                        checked += 1;
                        for w in unused_key_warnings(&cfg) {
                            found.push(format!("{}: {w}", path.file_name().unwrap().to_string_lossy()));
                        }
                    }
                    block = None;
                }
                Some(b) => {
                    b.push_str(line);
                    b.push('\n');
                }
                None => {}
            }
        }
    }
    eprintln!("{checked} complete examples checked");
    assert!(checked > 20, "{checked}");
    assert!(found.is_empty(), "{found:#?}");
}

/// A yasb clock with `update_interval` (as in yasb's default configuration) is migrated with
/// `interval_ms`, which the clock does not read: does `tesserac check` warn about the result of
/// `tesserac migrate`?
#[test]
fn a_migrated_yasb_clock_is_not_warned_about() {
    let yasb = r#"
bars:
  primary-bar:
    enabled: true
    screens: ['*']
    widgets:
      left: []
      center: ["clock"]
      right: ["volume"]
widgets:
  clock:
    type: "yasb.clock.ClockWidget"
    options:
      label: "{%H:%M}"
      label_alt: "{%A, %d %B %Y}"
      update_interval: 1000
  volume:
    type: "yasb.volume.VolumeWidget"
    options:
      label: "{icon} {level}"
      update_interval: 1000
"#;
    let input = MigrationInput { yasb_config: Some(yasb.to_owned()), ..MigrationInput::default() };
    let (cfg, _report) = migrate(&input);
    let w = unused_key_warnings(&cfg);
    assert!(w.is_empty(), "the migration writes keys the check then warns about: {w:#?}");
}

//! Review phase 4 (attempt 1): komorebi-bar migration (`tesserac migrate --bar`).

use tessera_config::bar::BarPosition;
use tessera_config::migrate::{MigrationInput, migrate};

fn run(json: &str) -> (tessera_config::Config, String) {
    let (cfg, report) = migrate(&MigrationInput { bar_json: Some(json.into()), ..MigrationInput::default() });
    let text = report.entries.iter().map(|e| e.message.clone()).collect::<Vec<_>>().join("\n");
    (cfg, text)
}

/// P4-N3: a komorebi-bar at the bottom of a 1080p monitor must not silently stay a top bar.
#[test]
fn bar_position_is_converted_or_reported() {
    let json = r#"{
      "monitor": { "index": 0 },
      "height": 40,
      "position": { "start": { "x": 0, "y": 1040 }, "end": { "x": 1920, "y": 40 } },
      "left_widgets": [ { "Komorebi": { "workspaces": { "enable": true } } } ],
      "right_widgets": [ { "Time": { "enable": true, "format": "TwentyFourHour" } } ]
    }"#;
    let (cfg, report) = run(json);
    assert!(
        cfg.bar.position == BarPosition::Bottom || report.contains("position"),
        "position neither converted nor reported; report:\n{report}"
    );
    assert_eq!(cfg.bar.position, BarPosition::Bottom, "report:\n{report}");
}

/// P4-N4: newer komorebi-bar versions call the focused window widget `focused_container`
/// (`focused_window` is the old name).
#[test]
fn focused_container_becomes_the_title_widget() {
    let json = r#"{
      "left_widgets": [ { "Komorebi": {
          "workspaces": { "enable": true },
          "layout": { "enable": true },
          "focused_container": { "enable": true, "show_icon": true }
      } } ]
    }"#;
    let (cfg, report) = run(json);
    assert!(cfg.bar.left.iter().any(|w| w == "title"), "left = {:?}; report:\n{report}", cfg.bar.left);
}

/// P4-M3: a komorebi-bar without `center_widgets` must not keep Tessera's default centre
/// (`["clock"]`), which together with a migrated `Time` widget would show two clocks.
#[test]
fn sections_missing_in_komorebi_bar_are_empty_after_migration() {
    let json = r#"{
      "left_widgets": [ { "Komorebi": { "workspaces": { "enable": true } } } ],
      "right_widgets": [ { "Time": { "enable": true, "format": "TwentyFourHour" } } ]
    }"#;
    let (cfg, report) = run(json);
    let clocks = cfg.bar.referenced_widgets().filter(|w| *w == "clock").count();
    assert_eq!(clocks, 1, "center = {:?}, right = {:?}; report:\n{report}", cfg.bar.center, cfg.bar.right);
}

/// Same with only `left_widgets`: the default right section must not appear.
#[test]
fn missing_right_section_does_not_add_default_widgets() {
    let json = r#"{ "left_widgets": [ { "Komorebi": { "workspaces": { "enable": true } } } ] }"#;
    let (cfg, report) = run(json);
    assert!(
        cfg.bar.right.is_empty() && cfg.bar.center.is_empty(),
        "center = {:?}, right = {:?}; report:\n{report}",
        cfg.bar.center,
        cfg.bar.right
    );
}

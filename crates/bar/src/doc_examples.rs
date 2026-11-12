//! Keeps `docs/bar.md` honest: every TOML example in it must be a valid configuration whose bar
//! builds without warnings, and every option of `[bar]` and of the widgets must be documented.

use std::path::Path;

use tessera_config::bar::{WidgetConfig, WidgetKind};
use tessera_config::{Config, Severity, parse_str, validate};

use crate::model::BarModel;
use crate::widget::{default_alt_format, default_format};

fn docs() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/bar.md");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The contents of the fenced code blocks with the given language.
fn code_blocks(markdown: &str, lang: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in markdown.lines() {
        match &mut current {
            None if line.trim() == format!("```{lang}") => current = Some(String::new()),
            Some(_) if line.trim() == "```" => blocks.extend(current.take()),
            Some(block) => {
                block.push_str(line);
                block.push('\n');
            }
            None => {}
        }
    }
    blocks
}

#[test]
fn every_toml_example_is_a_valid_configuration() {
    let docs = docs();
    let blocks = code_blocks(&docs, "toml");
    assert!(blocks.len() >= 6, "the examples were not found ({} blocks)", blocks.len());
    for (i, block) in blocks.iter().enumerate() {
        let config = parse_str(block, &format!("docs/bar.md example {i}"))
            .unwrap_or_else(|e| panic!("example {i} does not parse: {e}\n{block}"));
        let problems: Vec<_> = validate(&config).into_iter().filter(|d| d.severity == Severity::Error).collect();
        assert!(problems.is_empty(), "example {i} is invalid: {problems:#?}\n{block}");
        let (_, warnings) = BarModel::new(&config.bar);
        assert!(warnings.is_empty(), "example {i} has warnings: {warnings:?}\n{block}");
    }
}

/// The keys of the `[bar]` table of a serialised configuration.
fn bar_keys(toml: &str) -> Vec<String> {
    let mut in_bar = false;
    let mut keys = Vec::new();
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_bar = line == "[bar]";
            continue;
        }
        if in_bar && let Some((key, _)) = line.split_once(" = ") {
            keys.push(key.trim().to_owned());
        }
    }
    keys
}

#[test]
fn every_option_is_documented() {
    let docs = docs();
    let documented = |key: &str| docs.contains(&format!("`{key}`"));
    let mut config = Config::default();
    config.bar.widget_background = Some(tessera_core::Color::BLACK);
    config.bar.widget_hover_background = Some(tessera_core::Color::BLACK);
    let toml = config.to_toml().unwrap();
    let keys = bar_keys(&toml);
    assert!(keys.len() >= 25, "{keys:?}");
    for key in &keys {
        assert!(documented(key), "[bar] {key} is not documented in docs/bar.md");
    }
    // An exhaustive literal: adding a field to WidgetConfig breaks this test until it is listed
    // (and documented).
    let WidgetConfig {
        kind: _,
        format: _,
        alt_format: _,
        interval_ms: _,
        icon: _,
        label: _,
        command: _,
        max_length: _,
        foreground: _,
        background: _,
        tooltip: _,
        on_click: _,
        on_right_click: _,
        on_middle_click: _,
        on_scroll_up: _,
        on_scroll_down: _,
        warning: _,
        critical: _,
        hide_empty: _,
        path: _,
        interface: _,
        active_format: _,
        populated_format: _,
        empty_format: _,
        icons: _,
        offline_label: _,
        font_family: _,
        font_size: _,
        font_weight: _,
        padding: _,
        margin: _,
        corner_radius: _,
        border_width: _,
        border_color: _,
        hover_background: _,
        week_start: _,
        week_numbers: _,
        step: _,
        menu: _,
        latitude: _,
        longitude: _,
        location: _,
        units: _,
        scope: _,
        icon_size: _,
        offset_ms: _,
        online: _,
        lyrics_dir: _,
        reveal: _,
        fallback: _,
    } = WidgetConfig::default();
    for key in [
        "type",
        "format",
        "alt_format",
        "interval_ms",
        "icon",
        "label",
        "command",
        "max_length",
        "foreground",
        "background",
        "tooltip",
        "on_click",
        "on_right_click",
        "on_middle_click",
        "on_scroll_up",
        "on_scroll_down",
        "warning",
        "critical",
        "hide_empty",
        "path",
        "interface",
        "active_format",
        "populated_format",
        "empty_format",
        "icons",
        "offline_label",
        "font_family",
        "font_size",
        "font_weight",
        "padding",
        "margin",
        "corner_radius",
        "border_width",
        "border_color",
        "hover_background",
        "week_start",
        "week_numbers",
        "step",
        "menu",
        "latitude",
        "longitude",
        "location",
        "units",
        "scope",
        "icon_size",
        "offset_ms",
        "online",
        "lyrics_dir",
        "reveal",
        "fallback",
    ] {
        assert!(documented(key), "widget option {key} is not documented in docs/bar.md");
    }
}

#[test]
fn every_widget_kind_and_default_format_is_documented() {
    let docs = docs();
    for kind in WidgetKind::ALL {
        let heading = format!("`{}`", kind.name());
        assert!(
            docs.lines().any(|l| l.starts_with("### ") && l.contains(&heading)),
            "{kind:?} has no section in docs/bar.md"
        );
        assert!(docs.contains(default_format(kind)), "default format of {kind:?} is not documented");
        if let Some(alt) = default_alt_format(kind) {
            assert!(docs.contains(alt), "default alternative format of {kind:?} is not documented");
        }
    }
}

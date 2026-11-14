//! Tells which kind of file to import a file is, by its content (and by its name where the
//! content does not tell): the settings application lets the user choose any files and sorts
//! them into window settings, app rules, hotkeys, bar and bar styles.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

/// The kinds of file the migration reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileKind {
    /// `komorebi.json`.
    KomorebiJson,
    /// `applications.json`.
    ApplicationsJson,
    /// `whkdrc`.
    Whkdrc,
    /// `komorebi.ahk` (an AutoHotkey script).
    Ahk,
    /// `komorebi.bar.json`.
    BarJson,
    /// yasb's `config.yaml`.
    YasbConfig,
    /// yasb's `styles.css`.
    YasbStyles,
}

/// Keys only `komorebi.json` has at its top level.
const KOMOREBI_KEYS: &[&str] = &[
    "monitors",
    "default_workspace_padding",
    "default_container_padding",
    "app_specific_configuration_path",
    "window_hiding_behaviour",
    "cross_monitor_move_behaviour",
    "window_container_behaviour",
    "unmanaged_window_operation_behaviour",
    "border",
    "border_width",
    "border_offset",
    "border_colours",
    "border_style",
    "border_implementation",
    "stackbar",
    "animation",
    "focus_follows_mouse",
    "mouse_follows_focus",
    "global_work_area_offset",
    "ignore_rules",
    "manage_rules",
    "float_rules",
    "floating_applications",
    "layered_applications",
    "tray_and_multi_window_applications",
    "object_name_change_applications",
    "bar_configurations",
    "resize_delta",
    "display_index_preferences",
];

/// Keys only `komorebi.bar.json` has at its top level.
const BAR_KEYS: &[&str] =
    &["left_widgets", "center_widgets", "right_widgets", "widget_spacing", "font_family", "font_size", "position"];

/// The categories of an application in `applications.json`.
const APP_CATEGORIES: &[&str] = &[
    "ignore",
    "float",
    "manage",
    "floating",
    "layered",
    "tray_and_multi_window",
    "object_name_change",
    "slow_application",
    "border_overflow",
    "transparency_ignore",
];

/// A hotkey line of a `whkdrc` with a key combination: `alt + shift + h : command` or `alt + h [`.
static WHKD_LINE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?im)^\s*[a-z0-9_]+(\s*\+\s*[a-z0-9_]+)+\s*(:\s*\S|\[\s*$)").ok());

/// A hotkey of an AutoHotkey script: `!+h::`, `#^Enter::`.
static AHK_HOTKEY: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?m)^\s*[#!^+<>*~$]*\w+\s*::[^{\n]*$").ok());

/// A rule of a style sheet: `selector { property: value }`.
static CSS_RULE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[^{};]+\{[^{}]*:[^{}]*\}").ok());

fn matches(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    re.as_ref().is_some_and(|re| re.is_match(text))
}

/// The kind of the file named `file_name` (only its last part is used) with the content `text`,
/// or `None` when it is none of the files the migration reads.
#[must_use]
pub fn detect(file_name: &str, text: &str) -> Option<FileKind> {
    let text = text.trim_start_matches('\u{feff}');
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name).to_lowercase();
    let extension = name.rsplit_once('.').map(|(_, e)| e.to_owned()).unwrap_or_default();
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return json_kind(&value, &name);
    }
    if matches!(extension.as_str(), "yaml" | "yml") || text.contains("bars:") || text.contains("widgets:") {
        match super::yasb::parse_yaml(text) {
            Ok((_, map)) if map.contains_key("bars") || map.contains_key("widgets") => {
                return Some(FileKind::YasbConfig);
            }
            _ => {}
        }
    }
    match extension.as_str() {
        "ahk" => return Some(FileKind::Ahk),
        "css" => return Some(FileKind::YasbStyles),
        _ => {}
    }
    if text.contains("#Requires AutoHotkey") || matches(&AHK_HOTKEY, text) {
        return Some(FileKind::Ahk);
    }
    let code: String = text.lines().filter(|l| !l.trim_start().starts_with('#')).map(|l| format!("{l}\n")).collect();
    if name == "whkdrc" || text.lines().any(|l| l.trim_start().starts_with(".shell")) || matches(&WHKD_LINE, &code) {
        return Some(FileKind::Whkdrc);
    }
    if matches(&CSS_RULE, &strip_css_comments(text)) {
        return Some(FileKind::YasbStyles);
    }
    None
}

/// The kind of a JSON file: by its `$schema`, then by its keys, then by its name.
fn json_kind(value: &Value, name: &str) -> Option<FileKind> {
    let by_name = match name {
        "komorebi.json" => Some(FileKind::KomorebiJson),
        "applications.json" => Some(FileKind::ApplicationsJson),
        "komorebi.bar.json" => Some(FileKind::BarJson),
        _ => None,
    };
    let Value::Object(map) = value else {
        return by_name.filter(|k| *k == FileKind::ApplicationsJson);
    };
    if let Some(schema) = map.get("$schema").and_then(Value::as_str) {
        let schema = schema.to_lowercase();
        if schema.contains("bar") {
            return Some(FileKind::BarJson);
        }
        if schema.contains("application") {
            return Some(FileKind::ApplicationsJson);
        }
        if schema.contains("komorebi") {
            return Some(FileKind::KomorebiJson);
        }
    }
    let count = |keys: &[&str]| keys.iter().filter(|k| map.contains_key(**k)).count();
    let (komorebi, bar) = (count(KOMOREBI_KEYS), count(BAR_KEYS));
    if komorebi > bar {
        return Some(FileKind::KomorebiJson);
    }
    if bar > komorebi {
        return Some(FileKind::BarJson);
    }
    if is_applications(map) {
        return Some(FileKind::ApplicationsJson);
    }
    by_name
}

/// `applications.json`: every entry is an application with lists of categories.
fn is_applications(map: &Map<String, Value>) -> bool {
    let mut apps = map.iter().filter(|(k, _)| !k.starts_with('$')).peekable();
    apps.peek().is_some()
        && apps.all(|(_, v)| v.as_object().is_some_and(|o| o.keys().any(|c| APP_CATEGORIES.contains(&c.as_str()))))
}

/// A style sheet without its `/* … */` comments.
fn strip_css_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..].find("*/").map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_files_by_content() {
        let komorebi = r#"{"monitors": [], "default_workspace_padding": 10}"#;
        assert_eq!(detect("settings.json", komorebi), Some(FileKind::KomorebiJson));
        let bar = r#"{"left_widgets": [], "right_widgets": [], "monitor": 0}"#;
        assert_eq!(detect("x.json", bar), Some(FileKind::BarJson));
        let schema_bar = r#"{"$schema": "https://example.org/komorebi/schema.bar.json", "theme": {}}"#;
        assert_eq!(detect("x.json", schema_bar), Some(FileKind::BarJson));
        let apps = r#"{"Steam": {"layered": [{"kind": "Exe", "id": "steam.exe"}]}, "Zoom": {"ignore": []}}"#;
        assert_eq!(detect("rules.json", apps), Some(FileKind::ApplicationsJson));
        // Ambiguous content: the name decides.
        assert_eq!(detect("C:/u/komorebi.json", "{}"), Some(FileKind::KomorebiJson));
        assert_eq!(detect("C:\\u\\applications.json", "{}"), Some(FileKind::ApplicationsJson));
        assert_eq!(detect("data.json", r#"{"a": 1}"#), None);
        assert_eq!(detect("list.json", "[1, 2]"), None);
    }

    #[test]
    fn text_files_by_content() {
        let whkdrc = ".shell pwsh\n\n# comment\nalt + h : komorebic focus left\nalt + j [\n  Default : komorebic focus down\n]\n";
        assert_eq!(detect("hotkeys", whkdrc), Some(FileKind::Whkdrc));
        assert_eq!(detect("keys.txt", "alt + shift + q : komorebic close\n"), Some(FileKind::Whkdrc));
        let ahk = "#SingleInstance Force\n!q::Komorebic(\"close\")\n";
        assert_eq!(detect("script.txt", ahk), Some(FileKind::Ahk));
        let yaml = "bars:\n  main:\n    widgets: { left: [\"clock\"] }\nwidgets:\n  clock: { type: \"x\" }\n";
        assert_eq!(detect("config.yaml", yaml), Some(FileKind::YasbConfig));
        assert_eq!(detect("bar.txt", yaml), Some(FileKind::YasbConfig));
        let css = "/* the bar */\n* { font-family: \"Cascadia Code\"; font-size: 13px; }\n.clock { color: #fff }\n";
        assert_eq!(detect("look.txt", css), Some(FileKind::YasbStyles));
        assert_eq!(detect("styles.css", ""), Some(FileKind::YasbStyles));
        let qt = "QLabel::hover { color: #fff; }
.bar { background: #000; }
";
        assert_eq!(detect("look", qt), Some(FileKind::YasbStyles), "a pseudo-state is no hotkey");
        assert_eq!(detect("notes.txt", "Just some notes.\nNothing to import here.\n"), None);
        assert_eq!(detect("other.yaml", "name: value\n"), None);
    }

    #[test]
    fn byte_order_mark_is_ignored() {
        assert_eq!(detect("x", "\u{feff}{\"monitors\": []}"), Some(FileKind::KomorebiJson));
    }
}

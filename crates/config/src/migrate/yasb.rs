//! yasb (`config.yaml` and `styles.css`) → `[bar]`.
//!
//! yasb's configuration names bars (`bars`) that place widgets by name; the widgets are defined
//! in `widgets`, each with a Python class (`type`) and `options`. The first enabled bar becomes
//! `[bar]`; every further bar becomes a `[[bar.overrides]]` entry for its screens (position,
//! height, padding and widgets can differ per monitor). Only widgets placed on a bar are
//! migrated, under their yasb names.
//!
//! Labels are Python format strings with HTML markup: the markup is removed (the text and the
//! icon characters inside it are kept), and every placeholder is translated to Tessera's
//! placeholder of the same meaning or reported. Clock labels (`{%H:%M}`) become strftime
//! formats.
//!
//! `styles.css` is read with a small CSS reader (comments, `:root` variables, rules; `@media`
//! and other at-rules are skipped). Fonts, colours, paddings, margins, corner radii and borders
//! of the bar, of `.widget`, of the workspace buttons and of the widgets' own classes are
//! migrated; every other rule and property is listed in the report.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};
use tessera_core::{Color, Layout};
use yaml_rust2::parser::{MarkedEventReceiver, Parser};
use yaml_rust2::scanner::Marker;
use yaml_rust2::{Event, Yaml, YamlLoader};

use super::{MigrationReport, Obj};
use crate::Config;
use crate::bar::{
    Backdrop, BarAction, BarMonitor, BarMonitorKeyword, BarMonitors, BarOverride, BarPosition, FontWeight, PowerAction,
    PowerMenuEntry, PowerMenuItem, WeatherUnits, WidgetAction, WidgetActions, WidgetConfig, WidgetKind,
};

/// Report source of `config.yaml`.
pub(super) const SRC: &str = "yasb config.yaml";
/// Report source of `styles.css`.
const CSS_SRC: &str = "yasb styles.css";

// ---------------------------------------------------------------------------------------------
// YAML
// ---------------------------------------------------------------------------------------------

static SURROGATES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"\\u([dD][89abAB][0-9a-fA-F]{2})\\u([dD][c-fC-F][0-9a-fA-F]{2})|\\u[dD][89a-fA-F][0-9a-fA-F]{2}").ok()
});

/// Rewrites UTF-16 surrogate pair escapes (`󰍃`, which many yasb configurations use
/// for Nerd Font icons outside the BMP: Python's YAML reader accepts them, YAML 1.2 does not) as
/// `\U000F0343`; a lone surrogate becomes U+FFFD.
fn fix_surrogate_escapes(text: &str) -> Cow<'_, str> {
    let Some(re) = SURROGATES.as_ref() else { return Cow::Borrowed(text) };
    re.replace_all(text, |c: &regex::Captures<'_>| {
        let unit = |i: usize| c.get(i).and_then(|m| u32::from_str_radix(m.as_str(), 16).ok());
        match (unit(1), unit(2)) {
            (Some(high), Some(low)) => {
                let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                format!("\\U{code:08X}")
            }
            _ => "\\uFFFD".to_owned(),
        }
    })
}

/// A YAML node as JSON (so that the key tracking of [`Obj`] can be used).
fn yaml_to_json(y: &Yaml) -> Value {
    match y {
        Yaml::Real(s) => {
            s.parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or(Value::Null, Value::Number)
        }
        Yaml::Integer(i) => Value::from(*i),
        Yaml::String(s) => Value::String(s.clone()),
        Yaml::Boolean(b) => Value::Bool(*b),
        Yaml::Array(a) => Value::Array(a.iter().map(yaml_to_json).collect()),
        Yaml::Hash(h) => Value::Object(
            h.iter()
                .map(|(k, v)| {
                    let key = match k {
                        Yaml::String(s) | Yaml::Real(s) => s.clone(),
                        Yaml::Integer(i) => i.to_string(),
                        Yaml::Boolean(b) => b.to_string(),
                        other => format!("{other:?}"),
                    };
                    (key, yaml_to_json(v))
                })
                .collect(),
        ),
        Yaml::Alias(_) | Yaml::Null | Yaml::BadValue => Value::Null,
    }
}

/// Most nodes a `config.yaml` may expand to (aliases count with the size of their anchor). A
/// large yasb configuration has a few thousand.
const MAX_YAML_NODES: u64 = 100_000;

/// Counts the nodes of a YAML stream as the loader would build them: an alias is a copy of its
/// anchored node, so it counts with that node's size (V2-N10, "billion laughs").
#[derive(Default)]
struct NodeCounter {
    /// Nodes so far.
    nodes: u64,
    /// Size of every anchored node, by anchor id.
    anchors: BTreeMap<usize, u64>,
    /// Open collections: anchor id and the node count before them.
    open: Vec<(usize, u64)>,
}

impl MarkedEventReceiver for NodeCounter {
    fn on_event(&mut self, event: Event, _: Marker) {
        match event {
            Event::Scalar(_, _, anchor, _) => {
                self.nodes = self.nodes.saturating_add(1);
                if anchor > 0 {
                    self.anchors.insert(anchor, 1);
                }
            }
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                self.open.push((anchor, self.nodes));
                self.nodes = self.nodes.saturating_add(1);
            }
            Event::SequenceEnd | Event::MappingEnd => {
                if let Some((anchor, before)) = self.open.pop()
                    && anchor > 0
                {
                    self.anchors.insert(anchor, self.nodes - before);
                }
            }
            Event::Alias(id) => {
                let size = self.anchors.get(&id).copied().unwrap_or(1);
                self.nodes = self.nodes.saturating_add(size);
            }
            _ => {}
        }
    }
}

/// Parses `config.yaml`: the document (which keeps the order of mapping keys) and the same as a
/// JSON object (whose keys are sorted).
pub(super) fn parse_yaml(text: &str) -> Result<(Yaml, Map<String, Value>), String> {
    let text = fix_surrogate_escapes(text);
    // The loader copies the anchored node for every alias, so nested aliases grow exponentially:
    // count first (in time linear in the size of the file) and refuse a file that would expand
    // to more nodes than any real configuration has.
    let mut counter = NodeCounter::default();
    Parser::new_from_str(&text).load(&mut counter, true).map_err(|e| format!("cannot parse the file: {e}"))?;
    if counter.nodes > MAX_YAML_NODES {
        return Err(format!(
            "cannot read the file: its aliases (*name) expand to more than {MAX_YAML_NODES} values; \
             write the repeated parts out instead of nesting aliases"
        ));
    }
    let docs = YamlLoader::load_from_str(&text).map_err(|e| format!("cannot parse the file: {e}"))?;
    let doc = docs.into_iter().next().ok_or("the file is empty")?;
    match yaml_to_json(&doc) {
        Value::Object(o) => Ok((doc, o)),
        _ => Err("the file does not contain a YAML mapping".to_owned()),
    }
}

/// The keys of the mapping at `path`, in the order of the file (the order of the bars and of
/// the power menu buttons matters).
fn key_order(doc: &Yaml, path: &[&str]) -> Vec<String> {
    let node = path.iter().fold(doc, |node, key| &node[*key]);
    node.as_hash()
        .map(|h| {
            h.keys()
                .filter_map(|k| k.as_str().map(str::to_owned).or_else(|| k.as_i64().map(|i| i.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Labels
// ---------------------------------------------------------------------------------------------

static TAG: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"</?[A-Za-z][^<>]*>").ok());
static PLACEHOLDER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\{([^{}]*)\}").ok());

/// Removes HTML markup and collapses whitespace. Returns the text and whether markup was
/// removed.
fn strip_markup(label: &str) -> (String, bool) {
    let stripped = TAG.as_ref().map_or(Cow::Borrowed(label), |re| re.replace_all(label, " "));
    let changed = stripped != label;
    let text = stripped
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (text, changed)
}

/// Whether a character is from a private use area (Nerd Font and other icon fonts).
fn is_icon_char(c: char) -> bool {
    matches!(u32::from(c), 0xE000..=0xF8FF | 0xF0000..=0x10FFFD)
}

/// What the label conversion found.
#[derive(Default)]
struct LabelNotes {
    markup: bool,
    icons: bool,
}

/// Converts a label: markup removed, every placeholder translated by `map` (raw `pre`
/// replacements first). Unknown placeholders are removed and reported.
fn convert_label(
    label: &str,
    pre: &[(&str, &str)],
    map: &[(&str, &str)],
    ctx: &str,
    notes: &mut LabelNotes,
    report: &mut MigrationReport,
) -> String {
    let (mut text, markup) = strip_markup(label);
    notes.markup |= markup;
    notes.icons |= text.chars().any(is_icon_char);
    for (from, to) in pre {
        text = text.replace(from, to);
    }
    let Some(re) = PLACEHOLDER.as_ref() else { return text };
    let mut unknown = Vec::new();
    let out = re
        .replace_all(&text, |c: &regex::Captures<'_>| {
            let whole = c.get(0).map_or("", |m| m.as_str());
            match map.iter().find(|(from, _)| *from == whole) {
                Some((_, to)) => (*to).to_owned(),
                // Already a Tessera placeholder (inserted by `pre`).
                None if map.iter().any(|(_, to)| to.contains(whole)) => whole.to_owned(),
                None => {
                    unknown.push(whole.to_owned());
                    String::new()
                }
            }
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !unknown.is_empty() {
        report.skipped(
            SRC,
            format!("{ctx}: placeholder(s) {} have no Tessera equivalent and were removed", unknown.join(", ")),
        );
    }
    out
}

/// Translates the flags of Windows' `strftime` (yasb runs on Python for Windows, which uses it)
/// to chrono's: `%#d` (no leading zero) is `%-d`; `#` is ignored by Windows for names, `%p`,
/// `%X` and time zones; `%#c` and `%#x` (the long date) become `%c` and `%x`. Returns the
/// format and the translated specifiers.
fn windows_strftime(format: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(format.len());
    let mut translated = Vec::new();
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c != '%' {
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                out.push('%');
                chars.next();
            }
            Some('#') => {
                let mut ahead = chars.clone();
                ahead.next();
                let replacement = match ahead.next() {
                    Some(n @ ('d' | 'H' | 'I' | 'j' | 'm' | 'M' | 'S' | 'U' | 'w' | 'W' | 'y' | 'Y')) => {
                        Some(format!("-{n}"))
                    }
                    Some(n @ ('a' | 'A' | 'b' | 'B' | 'p' | 'X' | 'z' | 'Z' | 'c' | 'x' | '%')) => Some(n.to_string()),
                    _ => None,
                };
                if let Some(r) = replacement {
                    chars.next();
                    chars.next();
                    translated.push(format!("%#{} → %{r}", r.trim_start_matches('-')));
                    out.push_str(&r);
                }
            }
            _ => {}
        }
    }
    (out, translated)
}

/// Converts a clock label (`<span>…</span> {%a %d %b %H:%M}`) to a strftime format: the
/// `{%…}` parts are strftime already (Windows' flags translated, see [`windows_strftime`]), `%`
/// in the text around them is escaped. A format chrono cannot use is reported and dropped (the
/// widget keeps its default format).
fn clock_format(label: &str, ctx: &str, notes: &mut LabelNotes, report: &mut MigrationReport) -> String {
    let format = clock_format_raw(label, ctx, notes, report);
    let (format, translated) = windows_strftime(&format);
    if !translated.is_empty() {
        report.approximated(
            SRC,
            format!("{ctx}: Windows strftime flags translated for the bar's clock: {}", translated.join(", ")),
        );
    }
    match crate::bar::clock_format_error(&format) {
        Some(e) => {
            report.skipped(SRC, format!("{ctx}: {e}; the label was not migrated"));
            String::new()
        }
        None => format,
    }
}

fn clock_format_raw(label: &str, ctx: &str, notes: &mut LabelNotes, report: &mut MigrationReport) -> String {
    let (text, markup) = strip_markup(label);
    notes.markup |= markup;
    notes.icons |= text.chars().any(is_icon_char);
    let mut out = String::new();
    let mut unknown = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start].replace('%', "%%"));
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&after.replace('%', "%%"));
            rest = "";
            break;
        };
        let inner = &after[..end];
        if inner.starts_with('%') {
            out.push_str(inner);
        } else if inner == "icon" {
            out.push_str("{icon}");
        } else {
            unknown.push(format!("{{{inner}}}"));
        }
        rest = &after[end + 1..];
    }
    out.push_str(&rest.replace('%', "%%"));
    if !unknown.is_empty() {
        report.skipped(
            SRC,
            format!("{ctx}: placeholder(s) {} have no Tessera equivalent and were removed", unknown.join(", ")),
        );
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------------------------
// Widget types
// ---------------------------------------------------------------------------------------------

/// A yasb widget class Tessera has an equivalent for.
struct Kind {
    /// Tessera kind.
    kind: WidgetKind,
    /// The class yasb gives the widget's container (`class_name` option default).
    css_class: &'static str,
    /// Placeholder translations.
    map: &'static [(&'static str, &'static str)],
    /// Raw replacements done before the placeholders are translated.
    pre: &'static [(&'static str, &'static str)],
    /// `update_interval` is in seconds (else milliseconds).
    interval_seconds: bool,
}

const fn kind(
    kind: WidgetKind,
    css_class: &'static str,
    map: &'static [(&'static str, &'static str)],
    interval_seconds: bool,
) -> Kind {
    Kind { kind, css_class, map, pre: &[], interval_seconds }
}

/// The Tessera equivalent of a yasb widget class (`yasb.clock.ClockWidget`,
/// `komorebi.workspaces.WorkspaceWidget`, ...).
fn widget_kind(class: &str) -> Option<Kind> {
    let name = class.rsplit('.').next().unwrap_or(class);
    Some(match name {
        "ClockWidget" => kind(WidgetKind::Clock, "clock-widget", &[], false),
        "WorkspaceWidget" if class.starts_with("komorebi") => {
            kind(WidgetKind::Workspaces, "komorebi-workspaces", &[("{index}", "{index}"), ("{name}", "{name}")], false)
        }
        "ActiveLayoutWidget" => kind(
            WidgetKind::Layout,
            "komorebi-active-layout",
            &[("{icon}", "{icon}"), ("{layout_name}", "{layout}")],
            false,
        ),
        "ActiveWindowWidget" => kind(
            WidgetKind::Title,
            "active-window-widget",
            &[("{win[title]}", "{title}"), ("{win[class_name]}", "{class}"), ("{win[process][name]}", "{exe}")],
            false,
        ),
        "CpuWidget" => kind(WidgetKind::Cpu, "cpu-widget", &[("{info[percent][total]}", "{percent}")], false),
        "MemoryWidget" => kind(
            WidgetKind::Memory,
            "memory-widget",
            &[
                ("{virtual_mem_free}", "{free}"),
                ("{virtual_mem_percent}", "{percent}"),
                ("{virtual_mem_total}", "{total}"),
                ("{virtual_mem_avail}", "{available}"),
                ("{virtual_mem_used}", "{used}"),
                ("{virtual_mem_outof}", "{used} / {total}"),
            ],
            false,
        ),
        "VolumeWidget" => {
            kind(WidgetKind::Volume, "volume-widget", &[("{icon}", "{icon}"), ("{level}", "{volume}%")], false)
        }
        "MicrophoneWidget" => {
            kind(WidgetKind::Microphone, "microphone-widget", &[("{icon}", "{icon}"), ("{level}", "{volume}%")], false)
        }
        "MediaWidget" => kind(
            WidgetKind::Media,
            "media-widget",
            &[("{title}", "{title}"), ("{artist}", "{artist}"), ("{album}", "{album}"), ("{album_title}", "{album}")],
            false,
        ),
        "BatteryWidget" => kind(
            WidgetKind::Battery,
            "battery-widget",
            &[
                ("{icon}", "{icon}"),
                ("{percent}", "{percent}"),
                ("{time_remaining}", "{time}"),
                ("{is_charging}", "{status}"),
            ],
            false,
        ),
        "TrafficWidget" => kind(
            WidgetKind::Network,
            "traffic-widget",
            &[("{download_speed}", "{down}"), ("{upload_speed}", "{up}")],
            false,
        ),
        "LanguageWidget" => Kind {
            pre: &[("{lang[language_code]}-{lang[country_code]}", "{name}")],
            ..kind(
                WidgetKind::KeyboardLayout,
                "language-widget",
                &[
                    ("{lang[language_code]}", "{lang}"),
                    ("{lang[full_name]}", "{name}"),
                    ("{lang[language_name]}", "{name}"),
                ],
                true,
            )
        },
        "CustomWidget" => kind(WidgetKind::Custom, "custom-widget", &[("{data}", "{output}")], false),
        "DiskWidget" => kind(
            WidgetKind::Disk,
            "disk-widget",
            &[
                ("{space[used][percent]}", "{percent}%"),
                ("{space[used][gb]}", "{used:GB}"),
                ("{space[used][mb]}", "{used:MB}"),
                ("{space[used][tb]}", "{used:TB}"),
                ("{space[free][gb]}", "{free:GB}"),
                ("{space[free][mb]}", "{free:MB}"),
                ("{space[free][tb]}", "{free:TB}"),
                ("{space[total][gb]}", "{total:GB}"),
                ("{space[total][mb]}", "{total:MB}"),
                ("{space[total][tb]}", "{total:TB}"),
            ],
            true,
        ),
        "GpuWidget" => kind(
            WidgetKind::Gpu,
            "gpu-widget",
            &[("{info[utilization]}", "{percent}"), ("{info[mem_used]}", "{memory}")],
            false,
        ),
        "WeatherWidget" => kind(
            WidgetKind::Weather,
            "weather-widget",
            &[
                ("{icon}", "{icon}"),
                ("{temp}", "{temp}{unit}"),
                ("{min_temp}", "{min}{unit}"),
                ("{max_temp}", "{max}{unit}"),
                ("{location}", "{place}"),
                ("{humidity}", "{humidity}%"),
                ("{conditions}", "{condition}"),
                ("{condition_text}", "{condition}"),
                ("{wind}", "{wind} {wind_unit}"),
            ],
            true,
        ),
        "PowerMenuWidget" => kind(WidgetKind::Power, "power-menu-widget", &[], false),
        "WifiWidget" => kind(
            WidgetKind::Wifi,
            "wifi-widget",
            &[
                ("{wifi_icon}", "{icon}"),
                ("{icon}", "{icon}"),
                ("{wifi_name}", "{ssid}"),
                ("{wifi_strength}", "{signal}"),
            ],
            false,
        ),
        "BluetoothWidget" => kind(
            WidgetKind::Bluetooth,
            "bluetooth-widget",
            &[
                ("{icon}", "{icon}"),
                ("{device_name}", "{devices}"),
                ("{device_count}", "{connected}"),
                ("{status}", "{state}"),
            ],
            false,
        ),
        "BrightnessWidget" => kind(
            WidgetKind::Brightness,
            "brightness-widget",
            &[("{icon}", "{icon}"), ("{percent}", "{percent}")],
            false,
        ),
        "SystrayWidget" => kind(WidgetKind::Tray, "systray", &[], false),
        _ => return None,
    })
}

/// A yasb callback (`on_left: "toggle_label"`, `"exec cmd /c Taskmgr"`) as a Tessera action.
fn callback(value: &str, kind: WidgetKind) -> Result<WidgetActions, String> {
    let value = value.trim();
    let bar = |a: BarAction| Ok(WidgetActions::from(a));
    let command = |c: &str| WidgetAction::parse(c).map(WidgetActions::One);
    let has_popup = matches!(
        kind,
        WidgetKind::Clock | WidgetKind::Volume | WidgetKind::Microphone | WidgetKind::Brightness | WidgetKind::Power
    );
    match value {
        "do_nothing" => Ok(WidgetActions::Many(Vec::new())),
        "toggle_label" => bar(BarAction::ToggleAlt),
        "update_label" | "refresh" => bar(BarAction::Refresh),
        "toggle_mute" | "toggle_mute_mic" => bar(BarAction::ToggleMute),
        "toggle_play_pause" => bar(BarAction::PlayPause),
        "next_track" => bar(BarAction::NextTrack),
        "prev_track" => bar(BarAction::PreviousTrack),
        "next_layout" => command("cycle-layout next"),
        "prev_layout" => command("cycle-layout previous"),
        "flip_layout" => command("flip-layout horizontal"),
        "toggle_monocle" => command("toggle-monocle"),
        "toggle_tiling" => command("toggle-tiling"),
        "toggle_float" => command("toggle-float"),
        "toggle_pause" => command("toggle-pause"),
        v if has_popup && v.starts_with("toggle_") && (v.ends_with("_menu") || v == "toggle_calendar") => {
            bar(BarAction::Popup)
        }
        v => match v.strip_prefix("exec ") {
            Some(cmd) if !cmd.trim().is_empty() => command(&format!("exec {}", cmd.trim())),
            _ => Err(format!("callback '{v}' has no Tessera equivalent")),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------------------------

/// Options that only change yasb's looks or animations (reported together).
const VISUAL_OPTIONS: &[&str] = &[
    "animation",
    "label_shadow",
    "container_shadow",
    "progress_bar",
    "tooltip",
    "icons",
    "label_icon",
    "label_icon_size",
    "volume_icons",
    "mic_icons",
    "wifi_icons",
    "brightness_icons",
    "status_icons",
    "histogram_icons",
    "histogram_num_columns",
    "show_thumbnail",
    "thumbnail_alpha",
    "thumbnail_padding",
    "thumbnail_corner_radius",
    "thumbnail_edge_fade",
    "symmetric_corner_radius",
    "max_length_ellipsis",
    "hide_decimal",
    "icon_size",
    "rich_text",
];

/// A converted widget.
struct Converted {
    kind: WidgetKind,
    config: WidgetConfig,
    css_class: String,
}

/// Interval conversion: yasb uses milliseconds for most widgets and seconds for some.
fn interval_ms(value: f64, seconds: bool, kind: WidgetKind, ctx: &str, report: &mut MigrationReport) -> Option<u64> {
    // Widgets that update on events (a clock every second, the volume when it changes) have no
    // refresh interval: `interval_ms` would only be warned about.
    if !kind.uses("interval_ms") {
        report.skipped(SRC, format!("{ctx}: {} widgets have no update interval in Tessera; not migrated", kind.name()));
        return None;
    }
    if !value.is_finite() || value <= 0.0 {
        report.skipped(SRC, format!("{ctx}: invalid update interval {value}"));
        return None;
    }
    let ms = if seconds { value * 1000.0 } else { value };
    // Clamped to the valid range first; the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ms = ms.round().clamp(kind.min_interval_ms() as f64, 86_400_000.0) as u64;
    let unit = if seconds { "seconds" } else { "milliseconds" };
    report.migrated(SRC, format!("{ctx}: {value} ({unit} in yasb) → interval_ms = {ms}"));
    Some(ms)
}

/// Converts a widget definition. `None` when the widget cannot be migrated (reported).
#[allow(clippy::too_many_lines)]
fn convert_widget(
    name: &str,
    def: &Value,
    buttons_order: &[String],
    cfg: &mut Config,
    notes: &mut LabelNotes,
    report: &mut MigrationReport,
) -> Option<Converted> {
    let ctx = format!("widgets.{name}");
    let Some(def) = def.as_object() else {
        report.skipped(SRC, format!("{ctx}: expected a mapping with `type` and `options`"));
        return None;
    };
    let mut top = Obj::new(def, ctx.clone());
    let Some(class) = top.str("type") else {
        report.skipped(SRC, format!("{ctx}: the widget has no `type`; not migrated"));
        top.finish(SRC, report);
        return None;
    };
    let Some(k) = widget_kind(class) else {
        report.skipped(SRC, format!("{ctx}: widget type '{class}' has no Tessera equivalent; not migrated"));
        top.mark_all();
        top.finish(SRC, report);
        return None;
    };
    let empty = Map::new();
    let options = top.object("options").unwrap_or(&empty);
    top.finish(SRC, report);
    let octx = format!("{ctx}.options");
    let mut o = Obj::new(options, octx.clone());
    let mut w = WidgetConfig::default();
    let css_class = o.str("class_name").map_or_else(|| k.css_class.to_owned(), str::to_owned);
    let visual: Vec<&str> = VISUAL_OPTIONS.iter().copied().filter(|key| o.take(key)).collect();
    if !visual.is_empty() {
        report.approximated(SRC, format!("{octx}: visual option(s) {} are not supported", visual.join(", ")));
    }
    if o.take("container_padding") {
        report.approximated(SRC, format!("{octx}.container_padding: use `padding` (styles.css padding is migrated)"));
    }
    // The drive of a disk widget is written into its labels (`{volume_label}`).
    let volume = (k.kind == WidgetKind::Disk)
        .then(|| o.str("volume_label").unwrap_or("C").trim().trim_end_matches([':', '\\']).to_owned());
    let drive = volume.as_ref().map(|v| format!("{v}:")).unwrap_or_default();
    let mut pre: Vec<(&str, &str)> = k.pre.to_vec();
    if volume.is_some() {
        pre.push(("{volume_label}", drive.as_str()));
    }
    let label = |o: &mut Obj<'_>, key: &str, notes: &mut LabelNotes, report: &mut MigrationReport| {
        o.str(key).map(|l| {
            if k.kind == WidgetKind::Clock {
                clock_format(l, &format!("{octx}.{key}"), notes, report)
            } else {
                convert_label(l, &pre, k.map, &format!("{octx}.{key}"), notes, report)
            }
        })
    };
    if k.kind != WidgetKind::Workspaces {
        w.format = label(&mut o, "label", notes, report).filter(|f| !f.is_empty());
        w.alt_format = label(&mut o, "label_alt", notes, report).filter(|f| !f.is_empty());
    }
    if let Some(v) = o.float("update_interval") {
        w.interval_ms = interval_ms(v, k.interval_seconds, k.kind, &format!("{octx}.update_interval"), report);
    }
    if let Some(callbacks) = o.object("callbacks") {
        let mut c = Obj::new(callbacks, format!("{octx}.callbacks"));
        for (key, slot) in
            [("on_left", &mut w.on_click), ("on_middle", &mut w.on_middle_click), ("on_right", &mut w.on_right_click)]
        {
            let Some(v) = c.str(key) else { continue };
            match callback(v, k.kind) {
                Ok(actions) => {
                    report.migrated(SRC, format!("{octx}.callbacks.{key} = {v:?}"));
                    *slot = Some(actions);
                }
                Err(e) => report.skipped(SRC, format!("{octx}.callbacks.{key}: {e}")),
            }
        }
        c.finish(SRC, report);
    }
    match k.kind {
        WidgetKind::Workspaces => {
            let ws = |o: &mut Obj<'_>, key: &str, notes: &mut LabelNotes, report: &mut MigrationReport| {
                o.str(key).map(|l| convert_label(l, k.pre, k.map, &format!("{octx}.{key}"), notes, report))
            };
            w.format = ws(&mut o, "label_workspace_btn", notes, report);
            w.active_format = ws(&mut o, "label_workspace_active_btn", notes, report);
            w.populated_format = ws(&mut o, "label_workspace_populated_btn", notes, report);
            w.empty_format = ws(&mut o, "label_workspace_empty_btn", notes, report);
            if let Some(off) = o.str("label_offline") {
                w.offline_label = Some(strip_markup(off).0);
            }
            if o.bool("hide_if_offline") == Some(true) {
                w.offline_label = Some(String::new());
            }
            w.hide_empty = o.bool("hide_empty_workspaces");
            if o.str("label_default_name").is_some() {
                report.approximated(SRC, format!("{octx}.label_default_name: unnamed workspaces show their index"));
            }
            if o.bool("label_zero_index") == Some(true) {
                report.approximated(SRC, format!("{octx}.label_zero_index: Tessera's {{index}} starts at 1"));
            }
            if o.bool("enable_scroll_switching") == Some(false) {
                w.on_scroll_up = Some(WidgetActions::Many(Vec::new()));
                w.on_scroll_down = Some(WidgetActions::Many(Vec::new()));
            }
            if o.bool("reverse_scroll_direction") == Some(true) {
                report.approximated(SRC, format!("{octx}.reverse_scroll_direction is not supported"));
            }
        }
        WidgetKind::Layout => {
            if let Some(icons) = o.object("layout_icons") {
                let mut table = BTreeMap::new();
                for (layout, icon) in icons {
                    let Some(icon) = icon.as_str() else { continue };
                    let key = match layout.as_str() {
                        "maximised" | "maximized" => {
                            report.approximated(
                                SRC,
                                format!("{octx}.layout_icons.{layout}: Tessera has no maximised state"),
                            );
                            continue;
                        }
                        other => other.replace('_', "-"),
                    };
                    table.insert(key, strip_markup(icon).0);
                }
                report.migrated(SRC, format!("{octx}.layout_icons → icons ({} layouts)", table.len()));
                w.icons = Some(table);
            }
            if let Some(list) = o.typed("layouts", "a list of layout names", Value::as_array) {
                let parsed: Vec<Option<Layout>> =
                    list.iter().map(|l| l.as_str().and_then(|s| s.replace('_', "-").parse::<Layout>().ok())).collect();
                if parsed.iter().all(Option::is_some) && !parsed.is_empty() {
                    cfg.layout.cycle = parsed.into_iter().flatten().collect();
                    report.migrated(SRC, format!("{octx}.layouts → [layout] cycle"));
                } else {
                    report.skipped(
                        SRC,
                        format!("{octx}.layouts: unknown layout names in {}", Value::Array(list.clone())),
                    );
                }
            }
            if o.bool("hide_if_offline") == Some(true) {
                w.offline_label = Some(String::new());
            }
        }
        WidgetKind::Title => {
            if let Some(max) = o.uint("max_length") {
                w.max_length = usize::try_from(max).ok();
            }
            if o.str("label_no_window").is_some_and(|l| !l.trim().is_empty()) {
                report
                    .approximated(SRC, format!("{octx}.label_no_window: the title widget is hidden without a window"));
            }
            if o.bool("monitor_exclusive").is_some() {
                report
                    .approximated(SRC, format!("{octx}.monitor_exclusive: every bar shows the window of its monitor"));
            }
        }
        WidgetKind::Volume | WidgetKind::Microphone | WidgetKind::Brightness => {
            if let Some(step) = o.uint("scroll_step") {
                w.step = u8::try_from(step.clamp(1, 100)).ok();
            }
        }
        WidgetKind::Media => {
            if let Some(sizes) = o.object("max_field_size") {
                w.max_length = sizes.get("label").and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok());
                report.approximated(
                    SRC,
                    format!("{octx}.max_field_size: the whole text is truncated to max_length instead of each field"),
                );
            }
            for key in ["controls_only", "controls_left", "hide_empty", "media_menu"] {
                if o.take(key) {
                    report.approximated(
                        SRC,
                        format!("{octx}.{key}: not supported (the media widget hides without a session)"),
                    );
                }
            }
        }
        WidgetKind::Disk => {
            w.path = Some(format!("{drive}\\"));
            if o.take("decimal_display") || o.take("group_label") {
                report.approximated(SRC, format!("{octx}: decimal_display and group_label are not supported"));
            }
        }
        WidgetKind::Network => {
            if let Some(i) = o.str("interface").filter(|i| !i.eq_ignore_ascii_case("auto")) {
                w.interface = Some(i.to_owned());
            }
        }
        WidgetKind::Custom => {
            let Some(exec) = o.object("exec_options") else {
                report.skipped(SRC, format!("{octx}: a custom widget without exec_options.run_cmd is not migrated"));
                o.finish(SRC, report);
                return None;
            };
            let mut e = Obj::new(exec, format!("{octx}.exec_options"));
            let Some(cmd) = e.str("run_cmd").filter(|c| !c.trim().is_empty()) else {
                report.skipped(SRC, format!("{octx}: a custom widget without exec_options.run_cmd is not migrated"));
                e.finish(SRC, report);
                o.finish(SRC, report);
                return None;
            };
            w.command = Some(if e.bool("use_shell") == Some(true) { format!("cmd /c {cmd}") } else { cmd.to_owned() });
            if let Some(ms) = e.float("run_interval") {
                w.interval_ms =
                    interval_ms(ms, false, WidgetKind::Custom, &format!("{octx}.exec_options.run_interval"), report);
            }
            if e.str("return_format").is_some_and(|f| f.eq_ignore_ascii_case("json")) {
                report.approximated(
                    SRC,
                    format!("{octx}.exec_options.return_format = json: the widget shows the first line of the output"),
                );
            }
            e.take("hide_empty");
            e.take("encoding");
            e.finish(SRC, report);
        }
        WidgetKind::Weather => {
            if o.take("api_key") {
                report.approximated(SRC, format!("{octx}.api_key is not needed: Tessera uses Open-Meteo (no key)"));
            }
            w.location = o.str("location").map(str::to_owned).filter(|l| !l.trim().is_empty());
            w.units = match o.str("units") {
                Some(u) if u.eq_ignore_ascii_case("imperial") => Some(WeatherUnits::Imperial),
                Some(_) => Some(WeatherUnits::Metric),
                None => None,
            };
            if w.location.is_none() {
                report.skipped(SRC, format!("{octx}: the weather widget has no location; not migrated"));
                o.mark_all();
                o.finish(SRC, report);
                return None;
            }
            if w.interval_ms.is_some_and(|ms| ms < 600_000) {
                w.interval_ms = Some(600_000);
                report.approximated(SRC, format!("{octx}.update_interval: at least 10 minutes in Tessera"));
            }
            if o.take("weather_card") {
                report.approximated(
                    SRC,
                    format!("{octx}.weather_card: the forecast card is not supported (see the tooltip)"),
                );
            }
        }
        WidgetKind::Power => {
            if let Some(buttons) = o.object("buttons") {
                w.menu = Some(power_menu(buttons, buttons_order, &octx, report));
            }
            for key in ["uptime", "blur", "blur_background", "animation_duration", "button_row"] {
                if o.take(key) {
                    report.approximated(SRC, format!("{octx}.{key}: Tessera's power menu is a plain menu"));
                }
            }
        }
        WidgetKind::Tray => {
            report.approximated(
                SRC,
                format!(
                    "{ctx}: the system tray becomes the `tray` button that opens the hidden icons of the \
                     taskbar (Tessera does not draw tray icons itself)"
                ),
            );
            o.mark_all();
        }
        WidgetKind::Clock => {
            if o.take("timezones") {
                report.approximated(SRC, format!("{octx}.timezones: the clock shows the local time"));
            }
            if let Some(cal) = o.object("calendar") {
                w.week_numbers = cal.get("show_week_numbers").and_then(Value::as_bool);
                report.approximated(SRC, format!("{octx}.calendar: only show_week_numbers is migrated"));
            }
            o.take("locale");
        }
        _ => {}
    }
    o.finish(SRC, report);
    if w.format.as_deref() == Some("") {
        w.format = None;
    }
    Some(Converted { kind: k.kind, config: w, css_class })
}

/// yasb's power menu `buttons` (`shutdown: ["", "Shut Down"]`) as menu entries.
fn power_menu(
    buttons: &Map<String, Value>,
    order: &[String],
    ctx: &str,
    report: &mut MigrationReport,
) -> Vec<PowerMenuItem> {
    let mut items = Vec::new();
    for key in order {
        let Some(value) = buttons.get(key) else { continue };
        let action = match key.as_str() {
            "lock" => PowerAction::Lock,
            "signout" | "logout" | "sign_out" => PowerAction::SignOut,
            "sleep" => PowerAction::Sleep,
            "hibernate" => PowerAction::Hibernate,
            "restart" | "force_restart" => PowerAction::Restart,
            "shutdown" | "force_shutdown" => PowerAction::ShutDown,
            "cancel" => continue,
            other => {
                report.skipped(SRC, format!("{ctx}.buttons.{other} has no Tessera equivalent"));
                continue;
            }
        };
        if key.starts_with("force_") {
            report.approximated(SRC, format!("{ctx}.buttons.{key}: Tessera asks the applications to close"));
        }
        let label = value
            .as_array()
            .and_then(|a| a.get(1).or(a.first()))
            .and_then(Value::as_str)
            .map(|l| strip_markup(l).0)
            .filter(|l| !l.is_empty() && !l.chars().all(is_icon_char));
        items.push(match label {
            Some(label) => {
                PowerMenuItem::Entry(PowerMenuEntry { label: Some(label), action: Some(action), ..Default::default() })
            }
            None => PowerMenuItem::Action(action),
        });
    }
    report.migrated(SRC, format!("{ctx}.buttons → menu ({} entries)", items.len()));
    items
}

// ---------------------------------------------------------------------------------------------
// Bars
// ---------------------------------------------------------------------------------------------

/// A converted bar.
struct Bar {
    name: String,
    monitors: BarMonitors,
    position: Option<BarPosition>,
    height: Option<u32>,
    padding: Option<f32>,
    widgets: [Vec<String>; 3],
    css_class: String,
}

fn screens(value: Option<&Value>, ctx: &str, report: &mut MigrationReport) -> BarMonitors {
    let Some(list) = value.and_then(Value::as_array) else { return BarMonitors::default() };
    let names: Vec<&str> = list.iter().filter_map(Value::as_str).map(str::trim).collect();
    if names.is_empty() || names.contains(&"*") {
        return BarMonitors::default();
    }
    let is_primary = |n: &&str| n.eq_ignore_ascii_case("primary");
    if names.iter().all(is_primary) {
        return BarMonitors::Keyword(BarMonitorKeyword::Primary);
    }
    report.approximated(
        SRC,
        format!(
            "{ctx}.screens {names:?}: monitors are matched by name (model, alias or device id); \
             check them with `tesserac monitor-information`"
        ),
    );
    let mut list: Vec<BarMonitor> = Vec::new();
    for name in names {
        let m = if is_primary(&name) { BarMonitor::Primary } else { BarMonitor::Name(name.to_owned()) };
        if !list.contains(&m) {
            list.push(m);
        }
    }
    BarMonitors::List(list)
}

/// Whether two selections certainly share a monitor (`"all"`, or a common entry; a name and
/// `"primary"` may or may not be the same monitor).
fn overlap(a: &BarMonitors, b: &BarMonitors) -> bool {
    match (a.entries(), b.entries()) {
        (Some(a), Some(b)) => a.iter().any(|m| b.contains(m)),
        _ => true,
    }
}

#[allow(clippy::too_many_lines)]
fn convert_bar(
    name: &str,
    def: &Map<String, Value>,
    main: bool,
    cfg: &mut Config,
    report: &mut MigrationReport,
) -> Option<Bar> {
    let ctx = format!("bars.{name}");
    let mut b = Obj::new(def, ctx.clone());
    if b.bool("enabled") == Some(false) {
        b.mark_all();
        report.skipped(SRC, format!("{ctx} is disabled; not migrated"));
        return None;
    }
    let mut bar = Bar {
        name: name.to_owned(),
        monitors: screens(b.get("screens"), &ctx, report),
        position: None,
        height: None,
        padding: None,
        widgets: [Vec::new(), Vec::new(), Vec::new()],
        css_class: b.str("class_name").unwrap_or("yasb-bar").to_owned(),
    };
    if let Some(a) = b.object("alignment") {
        let mut a = Obj::new(a, format!("{ctx}.alignment"));
        bar.position = match a.str("position") {
            Some("bottom") => Some(BarPosition::Bottom),
            Some("top") => Some(BarPosition::Top),
            Some(other) => {
                report.skipped(SRC, format!("{ctx}.alignment.position '{other}' is not supported"));
                None
            }
            None => None,
        };
        if a.bool("center") == Some(true) {
            report.approximated(SRC, format!("{ctx}.alignment.center: Tessera's bar spans its monitor (use margin)"));
        }
        a.take("align");
        a.finish(SRC, report);
    }
    if let Some(d) = b.object("dimensions") {
        let mut d = Obj::new(d, format!("{ctx}.dimensions"));
        if let Some(h) = d.uint("height") {
            bar.height = Some(u32::try_from(h).unwrap_or(u32::MAX).clamp(16, 200));
        }
        match d.get("width") {
            Some(Value::String(s)) if s.trim() == "100%" => {}
            Some(w) => report.approximated(
                SRC,
                format!("{ctx}.dimensions.width {w}: the bar spans its monitor (set margin to make it narrower)"),
            ),
            None => {}
        }
        d.finish(SRC, report);
    }
    if let Some(p) = b.object("padding") {
        let side = |k: &str| p.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        // Clamped to the valid range; precision loss is irrelevant.
        #[allow(clippy::cast_possible_truncation)]
        let horizontal = side("left").max(side("right")).clamp(0.0, 100.0) as f32;
        bar.padding = Some(horizontal);
        if side("top") > 0.0 || side("bottom") > 0.0 {
            report
                .approximated(SRC, format!("{ctx}.padding: top and bottom padding are part of the height in Tessera"));
        }
    }
    if let Some(w) = b.object("widgets") {
        let mut w = Obj::new(w, format!("{ctx}.widgets"));
        for (i, key) in ["left", "center", "right"].into_iter().enumerate() {
            if let Some(list) = w.typed(key, "a list of widget names", Value::as_array) {
                bar.widgets[i] = list.iter().filter_map(Value::as_str).map(str::to_owned).collect();
            }
        }
        w.finish(SRC, report);
    }
    // Options that only the main bar can carry.
    if let Some(blur) = b.object("blur_effect") {
        let mut e = Obj::new(blur, format!("{ctx}.blur_effect"));
        if main && e.bool("enabled") == Some(true) {
            cfg.bar.backdrop = if e.bool("acrylic") == Some(true) { Backdrop::Acrylic } else { Backdrop::Blur };
            report.migrated(
                SRC,
                format!(
                    "{ctx}.blur_effect → backdrop = \"{}\"",
                    if cfg.bar.backdrop == Backdrop::Acrylic { "acrylic" } else { "blur" }
                ),
            );
        } else if !main && e.bool("enabled") == Some(true) {
            report.approximated(SRC, format!("{ctx}.blur_effect: the backdrop is the same on every monitor"));
        }
        if main && e.bool("round_corners") == Some(true) {
            cfg.bar.corner_radius = 8.0;
            report.approximated(SRC, format!("{ctx}.blur_effect.round_corners → corner_radius = 8"));
        }
        for key in ["dark_mode", "round_corners_type", "border_color"] {
            if e.take(key) {
                report.approximated(SRC, format!("{ctx}.blur_effect.{key} is not supported"));
            }
        }
        e.finish(SRC, report);
    }
    if let Some(flags) = b.object("window_flags") {
        let mut f = Obj::new(flags, format!("{ctx}.window_flags"));
        if let Some(v) = f.bool("windows_app_bar")
            && main
        {
            cfg.bar.reserve_space = v;
            report.migrated(SRC, format!("{ctx}.window_flags.windows_app_bar → reserve_space = {v}"));
        }
        if let Some(v) = f.bool("hide_on_fullscreen")
            && main
        {
            cfg.bar.hide_on_fullscreen = v;
            report.migrated(SRC, format!("{ctx}.window_flags.hide_on_fullscreen = {v}"));
        }
        if f.take("always_on_top") {
            report.approximated(
                SRC,
                format!("{ctx}.window_flags.always_on_top: Tessera's bar is topmost while it is visible"),
            );
        }
        if f.bool("auto_hide") == Some(true) {
            report.skipped(SRC, format!("{ctx}.window_flags.auto_hide is not supported"));
        }
        f.finish(SRC, report);
    }
    for key in ["animation", "context_menu"] {
        if b.take(key) {
            report.approximated(SRC, format!("{ctx}.{key} is not supported"));
        }
    }
    b.finish(SRC, report);
    Some(bar)
}

// ---------------------------------------------------------------------------------------------
// styles.css
// ---------------------------------------------------------------------------------------------

/// A CSS rule.
#[derive(Debug, Clone, PartialEq)]
struct Rule {
    selectors: Vec<String>,
    declarations: Vec<(String, String)>,
}

/// Parses a stylesheet into rules (at-rules such as `@media` and `@font-face` are skipped).
fn parse_css(text: &str) -> Vec<Rule> {
    // Comments.
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        clean.push_str(&rest[..start]);
        rest = rest[start + 2..].find("*/").map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    clean.push_str(rest);
    let mut rules = Vec::new();
    let mut rest = clean.as_str();
    while let Some(open) = rest.find('{') {
        let selector = rest[..open].trim();
        // The matching brace (at-rules contain nested blocks).
        let mut depth = 0usize;
        let mut close = None;
        for (i, c) in rest[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { break };
        let body = &rest[open + 1..close];
        rest = &rest[close + 1..];
        if selector.starts_with('@') {
            continue;
        }
        // Property names are case-insensitive, custom properties (`--name`) are not.
        let property = |p: &str| if p.starts_with("--") { p.to_owned() } else { p.to_ascii_lowercase() };
        let declarations = body
            .split(';')
            .filter_map(|d| d.split_once(':'))
            .map(|(p, v)| (property(p.trim()), v.trim().trim_end_matches("!important").trim().to_owned()))
            .filter(|(p, v)| !p.is_empty() && !v.is_empty())
            .collect();
        // Class names are case-sensitive (V2-N8): selectors keep their case.
        let selectors = selector
            .split(',')
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
            .collect();
        rules.push(Rule { selectors, declarations });
    }
    rules
}

/// Replaces `var(--name)` and `var(--name, fallback)` (up to a few levels deep). The fallback
/// may contain parentheses itself, e.g. `var(--bg, rgb(0, 0, 0))` (V2-N6).
fn resolve_vars(value: &str, vars: &BTreeMap<String, String>) -> String {
    let mut v = value.to_owned();
    for _ in 0..5 {
        let Some(start) = v.find("var(") else { break };
        // The matching parenthesis, and the first comma outside nested parentheses.
        let (mut depth, mut comma, mut close) = (0usize, None, None);
        for (i, c) in v[start + 4..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => {
                    close = Some(start + 4 + i);
                    break;
                }
                ')' => depth -= 1,
                ',' if depth == 0 && comma.is_none() => comma = Some(start + 4 + i),
                _ => {}
            }
        }
        let Some(close) = close else { break };
        let (name, fallback) = match comma {
            Some(comma) => (&v[start + 4..comma], Some(v[comma + 1..close].trim())),
            None => (&v[start + 4..close], None),
        };
        let replacement = vars.get(name.trim()).map(String::as_str).or(fallback).unwrap_or("").to_owned();
        v.replace_range(start..=close, &replacement);
    }
    v
}

/// A CSS colour: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `transparent` and the basic
/// named colours.
fn css_color(value: &str) -> Option<Color> {
    let v = value.trim().to_ascii_lowercase();
    if v.starts_with('#') {
        return v.parse().ok();
    }
    if let Some(args) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")) {
        let args = args.trim_end_matches(')');
        let parts: Vec<&str> = args.split([',', ' ', '/']).map(str::trim).filter(|p| !p.is_empty()).collect();
        let channel = |p: &str| -> Option<u8> {
            let n = match p.strip_suffix('%') {
                Some(pct) => pct.parse::<f64>().ok()? * 2.55,
                None => p.parse::<f64>().ok()?,
            };
            // Clamped to 0..=255; the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Some(n.round().clamp(0.0, 255.0) as u8)
        };
        let alpha = |p: &str| -> Option<u8> {
            let a = match p.strip_suffix('%') {
                Some(pct) => pct.parse::<f64>().ok()? / 100.0,
                None => p.parse::<f64>().ok()?,
            };
            // Clamped to 0..=255; the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Some((a * 255.0).round().clamp(0.0, 255.0) as u8)
        };
        return match parts.as_slice() {
            [r, g, b] => Some(Color::rgb(channel(r)?, channel(g)?, channel(b)?)),
            [r, g, b, a] => Some(Color::rgba(channel(r)?, channel(g)?, channel(b)?, alpha(a)?)),
            _ => None,
        };
    }
    Some(match v.as_str() {
        "transparent" => Color::rgba(0, 0, 0, 0),
        "white" => Color::rgb(255, 255, 255),
        "black" => Color::rgb(0, 0, 0),
        "red" => Color::rgb(255, 0, 0),
        "green" => Color::rgb(0, 128, 0),
        "blue" => Color::rgb(0, 0, 255),
        "yellow" => Color::rgb(255, 255, 0),
        "orange" => Color::rgb(255, 165, 0),
        "gray" | "grey" => Color::rgb(128, 128, 128),
        _ => return None,
    })
}

/// A length in pixels (`12px`, `9pt`, `0`).
fn css_px(value: &str) -> Option<f32> {
    let v = value.trim().to_ascii_lowercase();
    let (number, factor) = if let Some(n) = v.strip_suffix("px") {
        (n, 1.0)
    } else if let Some(n) = v.strip_suffix("pt") {
        (n, 4.0 / 3.0)
    } else if v == "0" {
        ("0", 1.0)
    } else {
        return None;
    };
    number.trim().parse::<f32>().ok().filter(|n| n.is_finite()).map(|n| n * factor)
}

/// The sides of a `padding` / `margin` shorthand: (top, right, bottom, left).
fn css_box(value: &str) -> Option<[f32; 4]> {
    let parts: Vec<f32> = value.split_whitespace().map(css_px).collect::<Option<_>>()?;
    Some(match parts.as_slice() {
        [a] => [*a; 4],
        [v, h] => [*v, *h, *v, *h],
        [t, h, b] => [*t, *h, *b, *h],
        [t, r, b, l] => [*t, *r, *b, *l],
        _ => return None,
    })
}

/// The first family of a `font-family` list.
fn css_font(value: &str) -> Option<String> {
    let first = value.split(',').next()?.trim().trim_matches(['"', '\'']).trim();
    (!first.is_empty()).then(|| first.to_owned())
}

/// The colour of a `background` shorthand (gradients and images are not supported).
fn css_background(value: &str) -> Option<Color> {
    if value.contains("gradient") || value.contains("url(") {
        return None;
    }
    css_color(value).or_else(|| value.split_whitespace().find_map(css_color))
}

/// A `border` shorthand: width and colour.
fn css_border(value: &str) -> Option<(f32, Option<Color>)> {
    if value.trim() == "none" || value.trim() == "0" {
        return Some((0.0, None));
    }
    let width = value.split_whitespace().find_map(css_px)?;
    let color = value.split_whitespace().find_map(css_color).or_else(|| {
        let start = value.find("rgb")?;
        css_color(&value[start..])
    });
    Some((width, color))
}

/// Where the declarations of a rule go.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// `*`: defaults of the bar's text.
    Global,
    /// The bar window.
    Bar,
    /// `.widget`: every widget.
    Widgets,
    /// `.widget:hover`.
    WidgetsHover,
    /// `.widget .label`: the text of every widget.
    Labels,
    /// The focused workspace button.
    ActiveWorkspace,
    /// Workspace buttons without windows.
    EmptyWorkspace,
    /// The widgets with this yasb class.
    Widget(String),
    /// The widgets with this yasb class while hovered.
    WidgetHover(String),
}

fn target(selector: &str, bar_class: &str, widget_classes: &BTreeSet<String>) -> Option<Target> {
    let bar = format!(".{bar_class}");
    let s = selector.trim();
    let s = s.strip_prefix(&format!("{bar} ")).unwrap_or(s);
    // Element names and pseudo-classes are case-insensitive; class names are not (V2-N8).
    let hover_at = s.len().checked_sub(":hover".len()).filter(|&i| s.is_char_boundary(i));
    let (s, hover) = match hover_at {
        Some(i) if s[i..].eq_ignore_ascii_case(":hover") => (&s[..i], true),
        _ => (s, false),
    };
    if !hover && ["*", "html", "body"].iter().any(|e| s.eq_ignore_ascii_case(e)) {
        return Some(Target::Global);
    }
    Some(match (s, hover) {
        (_, false) if s == bar => Target::Bar,
        (".widget" | ".widget .widget-container", false) => Target::Widgets,
        (".widget", true) => Target::WidgetsHover,
        (".widget .label" | ".label", false) => Target::Labels,
        (".komorebi-workspaces .ws-btn.active" | ".ws-btn.active", false) => Target::ActiveWorkspace,
        (
            ".komorebi-workspaces .ws-btn" | ".ws-btn" | ".komorebi-workspaces .ws-btn.empty" | ".ws-btn.empty",
            false,
        ) => Target::EmptyWorkspace,
        _ => {
            for class in widget_classes {
                let c = format!(".{class}");
                let forms = if hover {
                    vec![c.clone(), format!(".widget{c}")]
                } else {
                    vec![c.clone(), format!(".widget{c}"), format!("{c} .widget-container"), format!("{c} .label")]
                };
                if forms.iter().any(|f| f == s) {
                    return Some(if hover {
                        Target::WidgetHover(class.clone())
                    } else {
                        Target::Widget(class.clone())
                    });
                }
            }
            return None;
        }
    })
}

/// The text properties of the bar that several selectors set.
const TEXT_PROPERTIES: [&str; 3] = ["color", "font-family", "font-size"];

/// How directly a rule styles the widgets' text (V2-N7). Qt style sheets (which yasb uses) do
/// not inherit `color` and fonts from a parent widget, and in CSS a rule that matches the label
/// itself beats an inherited value: `.label` rules win over `*`, which wins over the bar's rule.
fn text_priority(t: &Target) -> Option<u8> {
    match t {
        Target::Bar => Some(1),
        Target::Global => Some(2),
        Target::Labels => Some(3),
        _ => None,
    }
}

/// Whether a value of a text property can be migrated.
fn text_value_ok(prop: &str, value: &str) -> bool {
    match prop {
        "color" => css_color(value).is_some(),
        "font-family" => css_font(value).is_some(),
        "font-size" => css_px(value).is_some(),
        _ => false,
    }
}

/// What happened to a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Migrated.
    Applied,
    /// A rule that styles the text more directly sets the same property; this one is not used.
    Overridden,
    /// No Tessera equivalent or an unsupported value.
    Unsupported,
}

/// Applies `styles.css`. `widgets` maps yasb classes to the Tessera widgets that carry them.
fn apply_css(
    text: &str,
    bar_class: &str,
    widgets: &BTreeMap<String, Vec<String>>,
    cfg: &mut Config,
    report: &mut MigrationReport,
) {
    let rules = parse_css(text);
    let is_root = |s: &&String| s.eq_ignore_ascii_case(":root");
    let mut vars = BTreeMap::new();
    for r in rules.iter().filter(|r| r.selectors.iter().any(|s| is_root(&s))) {
        for (p, v) in &r.declarations {
            if p.starts_with("--") {
                vars.insert(p.clone(), v.clone());
            }
        }
    }
    let classes: BTreeSet<String> = widgets.keys().cloned().collect();
    // The most direct rule that sets each text property with a usable value.
    let mut winners: BTreeMap<&str, u8> = BTreeMap::new();
    for rule in &rules {
        for t in rule.selectors.iter().filter(|s| !is_root(s)).filter_map(|s| target(s, bar_class, &classes)) {
            let Some(priority) = text_priority(&t) else { continue };
            for (prop, raw) in &rule.declarations {
                if let Some(p) = TEXT_PROPERTIES.iter().find(|p| **p == prop.as_str())
                    && text_value_ok(p, &resolve_vars(raw, &vars))
                {
                    let best = winners.entry(p).or_insert(priority);
                    *best = (*best).max(priority);
                }
            }
        }
    }
    let mut unmapped: Vec<String> = Vec::new();
    for rule in &rules {
        for selector in rule.selectors.iter().filter(|s| !is_root(s)) {
            let Some(t) = target(selector, bar_class, &classes) else {
                unmapped.push(selector.clone());
                continue;
            };
            let mut applied = Vec::new();
            let mut overridden = Vec::new();
            let mut ignored = Vec::new();
            for (prop, raw) in &rule.declarations {
                let value = resolve_vars(raw, &vars);
                let outranked =
                    text_priority(&t).is_some_and(|p| winners.get(prop.as_str()).is_some_and(|best| p < *best));
                let outcome =
                    if outranked { Outcome::Overridden } else { apply_declaration(&t, prop, &value, widgets, cfg) };
                match outcome {
                    Outcome::Applied => applied.push(prop.as_str()),
                    Outcome::Overridden => overridden.push(format!("{prop}: {value}")),
                    Outcome::Unsupported => ignored.push(format!("{prop}: {value}")),
                }
            }
            if !applied.is_empty() {
                report.migrated(CSS_SRC, format!("{selector}: {}", applied.join(", ")));
            }
            if !overridden.is_empty() {
                report.skipped(
                    CSS_SRC,
                    format!(
                        "{selector}: not migrated, a rule that styles the text more directly (.label, *) wins: {}",
                        overridden.join("; ")
                    ),
                );
            }
            if !ignored.is_empty() {
                report.skipped(CSS_SRC, format!("{selector}: not migrated: {}", ignored.join("; ")));
            }
        }
    }
    if !unmapped.is_empty() {
        let total = unmapped.len();
        unmapped.truncate(25);
        let more = if total > 25 { format!(" and {} more", total - 25) } else { String::new() };
        report.skipped(
            CSS_SRC,
            format!(
                "{total} selector(s) have no Tessera equivalent (hover effects, popups, icons, \
                 states): {}{more}",
                unmapped.join(", ")
            ),
        );
    }
}

/// Applies one declaration.
fn apply_declaration(
    t: &Target,
    prop: &str,
    value: &str,
    widgets: &BTreeMap<String, Vec<String>>,
    cfg: &mut Config,
) -> Outcome {
    let bar = &mut cfg.bar;
    let applied = match (t, prop) {
        (Target::Global | Target::Bar | Target::Labels, "font-family") => {
            css_font(value).map(|f| bar.font_family = f).is_some()
        }
        (Target::Global | Target::Bar | Target::Labels, "font-size") => {
            css_px(value).map(|s| bar.font_size = s.clamp(4.0, 72.0)).is_some()
        }
        (Target::Global | Target::Bar | Target::Labels, "color") => {
            css_color(value).map(|c| bar.foreground = c).is_some()
        }
        (Target::Bar, "background" | "background-color") => css_background(value).map(|c| bar.background = c).is_some(),
        (Target::Bar, "border-radius") => css_px(value).map(|r| bar.corner_radius = r.clamp(0.0, 100.0)).is_some(),
        (Target::Bar, "border") => css_border(value)
            .map(|(w, c)| {
                bar.border_width = w.clamp(0.0, 20.0);
                if let Some(c) = c {
                    bar.border_color = c;
                }
            })
            .is_some(),
        (Target::Widgets, "background" | "background-color") => {
            css_background(value).map(|c| bar.widget_background = Some(c)).is_some()
        }
        (Target::WidgetsHover, "background" | "background-color") => {
            css_background(value).map(|c| bar.widget_hover_background = Some(c)).is_some()
        }
        (Target::Widgets, "padding") => css_box(value).map(|b| bar.widget_padding = b[3].clamp(0.0, 100.0)).is_some(),
        (Target::Widgets, "border-radius") => {
            css_px(value).map(|r| bar.widget_corner_radius = r.clamp(0.0, 100.0)).is_some()
        }
        (Target::Widgets, "margin") => {
            css_box(value).map(|b| bar.widget_spacing = (b[1] + b[3]).clamp(0.0, 100.0)).is_some()
        }
        (Target::ActiveWorkspace, "background" | "background-color") => {
            css_background(value).filter(|c| c.a > 0).map(|c| bar.accent = c).is_some()
        }
        (Target::ActiveWorkspace, "color") => css_color(value).map(|c| bar.accent = c).is_some(),
        (Target::EmptyWorkspace, "color") => css_color(value).map(|c| bar.muted = c).is_some(),
        (Target::Widget(class) | Target::WidgetHover(class), _) => {
            let hover = matches!(t, Target::WidgetHover(_));
            let names = widgets.get(class).cloned().unwrap_or_default();
            let mut ok = false;
            for name in names {
                let w = bar.widgets.entry(name).or_default();
                ok = apply_widget_declaration(w, prop, value, hover);
            }
            ok
        }
        _ => false,
    };
    if applied { Outcome::Applied } else { Outcome::Unsupported }
}

fn apply_widget_declaration(w: &mut WidgetConfig, prop: &str, value: &str, hover: bool) -> bool {
    match (prop, hover) {
        ("background" | "background-color", true) => {
            css_background(value).map(|c| w.hover_background = Some(c)).is_some()
        }
        ("color", false) => css_color(value).map(|c| w.foreground = Some(c)).is_some(),
        ("background" | "background-color", false) => css_background(value).map(|c| w.background = Some(c)).is_some(),
        ("font-family", false) => css_font(value).map(|f| w.font_family = Some(f)).is_some(),
        ("font-size", false) => css_px(value).map(|s| w.font_size = Some(s.clamp(4.0, 72.0))).is_some(),
        ("font-weight", false) => {
            let weight = value.trim().parse::<u16>().ok().map(FontWeight).or_else(|| FontWeight::from_name(value));
            weight.map(|f| w.font_weight = Some(f)).is_some()
        }
        ("padding", false) => css_box(value).map(|b| w.padding = Some(b[3].clamp(0.0, 100.0))).is_some(),
        ("margin", false) => css_box(value).map(|b| w.margin = Some(b[3].clamp(0.0, 100.0))).is_some(),
        ("border-radius", false) => css_px(value).map(|r| w.corner_radius = Some(r.clamp(0.0, 100.0))).is_some(),
        ("border", false) => css_border(value)
            .map(|(width, c)| {
                w.border_width = Some(width.clamp(0.0, 20.0));
                w.border_color = c;
            })
            .is_some(),
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------------------------

/// Converts a yasb configuration (and its stylesheet). Returns whether a bar was migrated.
#[allow(clippy::too_many_lines)]
pub(super) fn migrate(yaml: &str, css: Option<&str>, cfg: &mut Config, report: &mut MigrationReport) -> bool {
    let (doc, root) = match parse_yaml(yaml) {
        Ok(parsed) => parsed,
        Err(e) => {
            report.skipped(SRC, e);
            return false;
        }
    };
    let mut top = Obj::new(&root, "");
    for key in ["watch_stylesheet", "watch_config"] {
        if top.take(key) {
            report.migrated(SRC, format!("{key}: Tessera reloads its configuration when the file changes"));
        }
    }
    for key in ["debug", "update_check", "env_file", "hide_taskbar", "show_systray"] {
        if top.take(key) {
            report.approximated(SRC, format!("{key} has no Tessera equivalent"));
        }
    }
    if top.take("komorebi") {
        report.approximated(
            SRC,
            "komorebi start/stop/reload commands are not needed: the bar is part of Tessera (tesserac start/stop/reload)",
        );
    }
    if top.take("glazewm") {
        report.skipped(SRC, "glazewm settings have no Tessera equivalent");
    }
    let empty = Map::new();
    let bars = top.object("bars").unwrap_or(&empty);
    let widget_defs = top.object("widgets").unwrap_or(&empty);
    top.finish(SRC, report);

    let mut converted: Vec<Bar> = Vec::new();
    for name in key_order(&doc, &["bars"]) {
        let Some(def) = bars.get(&name) else { continue };
        let name = name.as_str();
        let Some(def) = def.as_object() else {
            report.skipped(SRC, format!("bars.{name}: expected a mapping"));
            continue;
        };
        if let Some(bar) = convert_bar(name, def, converted.is_empty(), cfg, report) {
            converted.push(bar);
        }
    }
    if converted.is_empty() {
        report.skipped(SRC, "the configuration has no enabled bar; nothing was migrated");
        return false;
    }

    // The widgets placed on the bars, in order of appearance.
    let mut notes = LabelNotes::default();
    let mut migrated: BTreeMap<String, Option<WidgetKind>> = BTreeMap::new();
    let mut classes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for bar in &converted {
        for name in bar.widgets.iter().flatten() {
            if migrated.contains_key(name) {
                continue;
            }
            let Some(def) = widget_defs.get(name) else {
                report.skipped(SRC, format!("bars.{}: widget '{name}' is not defined in `widgets`", bar.name));
                migrated.insert(name.clone(), None);
                continue;
            };
            let buttons = key_order(&doc, &["widgets", name, "options", "buttons"]);
            let result = convert_widget(name, def, &buttons, cfg, &mut notes, report);
            migrated.insert(name.clone(), result.as_ref().map(|c| c.kind));
            let Some(c) = result else { continue };
            classes.entry(c.css_class.clone()).or_default().push(name.clone());
            let mut widget = c.config;
            if WidgetKind::from_name(name) != Some(c.kind) {
                widget.kind = Some(c.kind);
            }
            if widget != WidgetConfig::default() {
                cfg.bar.widgets.insert(name.clone(), widget);
            }
        }
    }
    for name in widget_defs.keys().filter(|n| !migrated.contains_key(*n)) {
        report.approximated(SRC, format!("widgets.{name} is not placed on any bar; not migrated"));
    }
    let keep = |list: &[String]| -> Vec<String> {
        list.iter().filter(|n| migrated.get(*n).is_some_and(Option::is_some)).cloned().collect()
    };

    // The first bar is [bar]; further bars are per-monitor overrides.
    let main = &converted[0];
    cfg.bar.enabled = true;
    cfg.bar.monitors = main.monitors.clone();
    if let Some(p) = main.position {
        cfg.bar.position = p;
    }
    if let Some(h) = main.height {
        cfg.bar.height = h;
    }
    if let Some(p) = main.padding {
        cfg.bar.padding = p;
    }
    cfg.bar.left = keep(&main.widgets[0]);
    cfg.bar.center = keep(&main.widgets[1]);
    cfg.bar.right = keep(&main.widgets[2]);
    report.migrated(
        SRC,
        format!(
            "bars.{}: left [{}], center [{}], right [{}]",
            main.name,
            cfg.bar.left.join(", "),
            cfg.bar.center.join(", "),
            cfg.bar.right.join(", ")
        ),
    );
    let mut covered = main.monitors.clone();
    for bar in &converted[1..] {
        if overlap(&covered, &bar.monitors) {
            let screens = if bar.monitors == BarMonitors::default() { "every monitor" } else { "its screens" };
            report.approximated(
                SRC,
                format!(
                    "bars.{}: Tessera shows one bar per monitor; on {screens} it replaces the widgets (and the \
                     position, height and padding it sets) of the bar migrated before it",
                    bar.name
                ),
            );
        }
        let o = BarOverride {
            monitors: bar.monitors.clone(),
            position: bar.position,
            height: bar.height,
            margin: None,
            padding: bar.padding,
            left: Some(keep(&bar.widgets[0])),
            center: Some(keep(&bar.widgets[1])),
            right: Some(keep(&bar.widgets[2])),
        };
        report.migrated(SRC, format!("bars.{} → [[bar.overrides]] for its screens", bar.name));
        // A bar on monitors the bars before it do not cover makes those monitors show a bar
        // (V2-M1: also `"primary"` next to names).
        covered = covered.union(&bar.monitors);
        cfg.bar.overrides.push(o);
    }
    cfg.bar.monitors = covered;
    if notes.markup {
        report.approximated(SRC, "HTML markup in labels (<span>, classes) was removed; text and icons are kept");
    }

    match css {
        Some(text) => apply_css(text, &main.css_class, &classes, cfg, report),
        None => report.approximated(SRC, "no styles.css was given: fonts and colours keep Tessera's defaults"),
    }
    if notes.icons {
        let font = cfg.bar.font_family.to_ascii_lowercase();
        if font.contains("nerd") || font.contains(" nf") {
            report
                .migrated(SRC, format!("icon characters in labels are drawn with the font '{}'", cfg.bar.font_family));
        } else {
            report.approximated(
                SRC,
                format!(
                    "the labels contain icon font characters (e.g. Nerd Font icons); they are kept as text and \
                     need a font that has them: set [bar] font_family to a Nerd Font (now '{}')",
                    cfg.bar.font_family
                ),
            );
        }
    }
    true
}

#[cfg(test)]
mod tests;

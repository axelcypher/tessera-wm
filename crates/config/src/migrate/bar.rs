//! `komorebi.bar.json` → `[bar]`.
//!
//! The migrated bar shows exactly the widgets of the file: the three sections start empty (a
//! section missing in the file stays empty instead of keeping Tessera's default widgets), and a
//! kind used more than once (e.g. a `Time` widget on both sides) becomes independent widgets
//! with unique names (`clock`, `clock-2`).

use std::collections::BTreeSet;

use serde_json::Value;

use super::komorebi::parse_color;
use super::{MigrationReport, Obj, theme};
use crate::Config;
use crate::bar::{BarMonitors, BarPosition, WidgetConfig, WidgetKind};

const SRC: &str = "komorebi.bar.json";

fn enabled(v: &Value) -> bool {
    v.get("enable").and_then(Value::as_bool).unwrap_or(true)
}

/// strftime equivalents of komorebi-bar's date and time formats.
fn known_format(name: &str) -> Option<&'static str> {
    Some(match name {
        "MonthDateYear" => "%m/%d/%Y",
        "YearMonthDate" => "%Y-%m-%d",
        "DateMonthYear" => "%d/%m/%Y",
        "DayDateMonthYear" => "%A %d %B %Y",
        "TwelveHour" => "%I:%M:%S %p",
        "TwelveHourWithoutSeconds" => "%I:%M %p",
        "TwentyFourHour" => "%H:%M:%S",
        "TwentyFourHourWithoutSeconds" => "%H:%M",
        _ => return None,
    })
}

/// The strftime format of a Date or Time widget. Unknown named formats (e.g. the graphical
/// `BinaryCircle` clock) are reported and replaced by `fallback`.
fn date_format(body: &Value, ctx: &str, fallback: &str, report: &mut MigrationReport) -> Option<String> {
    match body.get("format")? {
        Value::String(s) => Some(known_format(s).map_or_else(
            || {
                report
                    .approximated(SRC, format!("{ctx}: format '{s}' has no Tessera equivalent; using \"{fallback}\""));
                fallback.to_owned()
            },
            str::to_owned,
        )),
        Value::Object(o) => match o.get("Custom").and_then(Value::as_str) {
            Some(custom) => Some(custom.to_owned()),
            None => {
                report.approximated(
                    SRC,
                    format!("{ctx}: format {} is not supported; using \"{fallback}\"", Value::Object(o.clone())),
                );
                Some(fallback.to_owned())
            }
        },
        other => {
            report.skipped(SRC, format!("{ctx}: unrecognised format {other}"));
            None
        }
    }
}

/// Keys of a widget body that are converted (everything else is reported).
const WIDGET_KEYS: &[&str] = &[
    "enable",
    "format",
    "data_refresh_interval",
    "label_prefix",
    "workspaces",
    "layout",
    "focused_window",
    "focused_container",
];

/// Keys of the `Komorebi` widget's `workspaces` object that are converted.
const WORKSPACES_KEYS: &[&str] = &["enable", "hide_empty_workspaces"];

/// Names given to the widgets of one migration.
#[derive(Default)]
struct Names(BTreeSet<String>);

impl Names {
    /// `base` if it is still free, else `base-2`, `base-3`, ...
    fn unique(&mut self, base: &str) -> String {
        let mut name = base.to_owned();
        let mut n = 2;
        while self.0.contains(&name) {
            name = format!("{base}-{n}");
            n += 1;
        }
        self.0.insert(name.clone());
        name
    }
}

/// The options every widget body may have: `data_refresh_interval` (seconds) and
/// `label_prefix`.
fn common_options(body: &Value, ctx: &str, kind: WidgetKind, report: &mut MigrationReport) -> WidgetConfig {
    let mut w = WidgetConfig::default();
    if let Some(secs) = body.get("data_refresh_interval").and_then(Value::as_f64) {
        if !kind.uses("interval_ms") {
            report.skipped(
                SRC,
                format!("{ctx}: data_refresh_interval: {} widgets have no update interval in Tessera", kind.name()),
            );
        } else if secs.is_finite() && secs > 0.0 {
            let min = if kind == WidgetKind::Custom { 1_000.0 } else { 100.0 };
            // Clamped to the valid range first; the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let ms = (secs * 1000.0).round().clamp(min, 86_400_000.0) as u64;
            w.interval_ms = Some(ms);
            report.migrated(SRC, format!("{ctx}: data_refresh_interval = {secs} s → interval_ms = {ms}"));
        } else {
            report.skipped(SRC, format!("{ctx}: invalid data_refresh_interval {secs}"));
        }
    }
    match body.get("label_prefix").and_then(Value::as_str) {
        Some("None") => {
            w.icon = Some(String::new());
            report.migrated(SRC, format!("{ctx}: label_prefix = \"None\" → icon = \"\" (no icon)"));
        }
        Some("Text") => report.approximated(
            SRC,
            format!("{ctx}: label_prefix = \"Text\" is shown as an icon (write the text into `format` instead)"),
        ),
        Some("Icon" | "IconAndText") | None => {}
        Some(other) => report.skipped(SRC, format!("{ctx}: unknown label_prefix '{other}'")),
    }
    w
}

/// The keys of an object that are not in `known`.
fn unknown_keys<'a>(v: &'a Value, known: &[&str]) -> Vec<&'a str> {
    v.as_object().into_iter().flatten().map(|(k, _)| k.as_str()).filter(|k| !known.contains(k)).collect()
}

/// Converts one section. Every widget gets a unique name; a widget whose name is not its kind
/// (`clock-2`) names its `type`.
fn convert_widgets(
    list: &Value,
    cfg: &mut Config,
    names: &mut Names,
    report: &mut MigrationReport,
    section: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let Some(items) = list.as_array() else {
        report.skipped(SRC, format!("{section}: expected an array of widgets"));
        return out;
    };
    for (i, w) in items.iter().enumerate() {
        let ctx = format!("{section}[{i}]");
        let Some((kind, body)) = w.as_object().and_then(|o| o.iter().next()) else {
            report.skipped(SRC, format!("{ctx}: unrecognised widget {w}"));
            continue;
        };
        if !enabled(body) {
            continue;
        }
        let ignored = unknown_keys(body, WIDGET_KEYS);
        if !ignored.is_empty() {
            report.skipped(SRC, format!("{ctx} {kind}: option(s) {} not migrated", ignored.join(", ")));
        }
        let mut push = |base: &str, kind: WidgetKind, mut widget: WidgetConfig| {
            let name = names.unique(base);
            if WidgetKind::from_name(&name) != Some(kind) {
                widget.kind = Some(kind);
            }
            if widget != WidgetConfig::default() {
                cfg.bar.widgets.insert(name.clone(), widget);
            }
            out.push(name);
        };
        let options = |k: WidgetKind, report: &mut MigrationReport| common_options(body, &ctx, k, report);
        match kind.as_str() {
            "Komorebi" => {
                match body.get("workspaces") {
                    Some(ws) if enabled(ws) => {
                        let unknown = unknown_keys(ws, WORKSPACES_KEYS);
                        if !unknown.is_empty() {
                            report.skipped(
                                SRC,
                                format!("{ctx} Komorebi.workspaces: option(s) {} not migrated", unknown.join(", ")),
                            );
                        }
                        let hide = ws.get("hide_empty_workspaces").and_then(Value::as_bool);
                        let widget = WidgetConfig { hide_empty: hide, ..WidgetConfig::default() };
                        push("workspaces", WidgetKind::Workspaces, widget);
                    }
                    Some(_) => {}
                    None => push("workspaces", WidgetKind::Workspaces, WidgetConfig::default()),
                }
                if body.get("layout").is_some_and(enabled) {
                    push("layout", WidgetKind::Layout, WidgetConfig::default());
                }
                // `focused_container` is the current name of the widget, `focused_window` the
                // name used by older komorebi-bar versions.
                let focused = ["focused_container", "focused_window"].into_iter().find_map(|k| body.get(k));
                if focused.is_some_and(enabled) {
                    push("title", WidgetKind::Title, WidgetConfig::default());
                }
            }
            "Media" => push("media", WidgetKind::Media, options(WidgetKind::Media, report)),
            "Storage" => {
                report.approximated(
                    SRC,
                    format!(
                        "{ctx} Storage: komorebi-bar lists every drive, Tessera's disk widget shows one \
                         (C:\\ unless `path` is set); add a disk widget per drive"
                    ),
                );
                push("disk", WidgetKind::Disk, options(WidgetKind::Disk, report));
            }
            "Memory" => push("memory", WidgetKind::Memory, options(WidgetKind::Memory, report)),
            "Cpu" => push("cpu", WidgetKind::Cpu, options(WidgetKind::Cpu, report)),
            "Network" => push("network", WidgetKind::Network, options(WidgetKind::Network, report)),
            "Battery" => push("battery", WidgetKind::Battery, options(WidgetKind::Battery, report)),
            "Keyboard" => {
                push("keyboard-layout", WidgetKind::KeyboardLayout, options(WidgetKind::KeyboardLayout, report));
            }
            "Date" => {
                let mut widget = options(WidgetKind::Clock, report);
                widget.format = date_format(body, &ctx, "%d.%m.%Y", report).or_else(|| Some("%d.%m.%Y".into()));
                push("date", WidgetKind::Clock, widget);
            }
            "Time" => {
                let mut widget = options(WidgetKind::Clock, report);
                widget.format = date_format(body, &ctx, "%H:%M:%S", report);
                push("clock", WidgetKind::Clock, widget);
            }
            other => report.skipped(SRC, format!("{ctx}: widget '{other}' has no Tessera equivalent")),
        }
    }
    out
}

/// An `{ "x": .., "y": .. }` pair.
fn point(v: Option<&Value>) -> Option<(f64, f64)> {
    let v = v?;
    Some((v.get("x")?.as_f64()?, v.get("y")?.as_f64()?))
}

/// Physical heights of common monitors (landscape and portrait), to tell the bottom edge of one
/// monitor from the top edge of a monitor below it.
const COMMON_HEIGHTS: [f64; 18] = [
    720.0, 768.0, 800.0, 864.0, 900.0, 960.0, 1024.0, 1050.0, 1080.0, 1200.0, 1366.0, 1440.0, 1600.0, 1920.0, 2160.0,
    2560.0, 2880.0, 4320.0,
];

/// Largest gap between a bar and a monitor edge that counts as "at the edge".
const EDGE_GAP: f64 = 100.0;

/// The distance to the closest common monitor edge for which `gap(height)` is in `0..=EDGE_GAP`.
fn edge_distance(gap: impl Fn(f64) -> f64) -> Option<f64> {
    COMMON_HEIGHTS.iter().map(|h| gap(*h)).filter(|d| (0.0..=EDGE_GAP).contains(d)).reduce(f64::min)
}

/// Converts `position` (`start`: the top left corner of the bar, `end`: its size, both in
/// pixels). Tessera bars are attached to the top or the bottom edge of their monitor, so the
/// position is approximated: a bar that ends at the bottom of a monitor goes to the bottom, a
/// small offset from the top left corner becomes a margin.
///
/// komorebi-bar positions are *screen* coordinates (its default `start` is the top left corner of
/// the bar's monitor), so on a monitor that is not at the origin of the virtual screen `start`
/// is mostly that monitor's position (V2-N11): such values are not taken for margins, and a bar
/// that starts at the top edge of a monitor below another one stays at the top.
fn convert_position(value: &Value, cfg: &mut Config, report: &mut MigrationReport) {
    let Some((x, y)) = point(value.get("start")) else {
        report.skipped(SRC, format!("option 'position' has an unsupported value {value} (expected start {{x, y}}); the bar stays at the top edge"));
        return;
    };
    let size = point(value.get("end"));
    let height = size.map_or(f64::from(cfg.bar.height), |(_, h)| h);
    // Clamped to the margin range first; the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation)]
    let px = |v: f64| v.round().clamp(0.0, 2_000.0) as i32;
    let screen = "komorebi-bar positions are screen coordinates, so this is probably the position of a monitor \
                  that is not at the origin";
    if (0.0..=(2.0 * height).max(EDGE_GAP)).contains(&y) {
        cfg.bar.position = BarPosition::Top;
        if y > 0.0 {
            cfg.bar.margin.top = px(y);
        }
        report.approximated(
            SRC,
            format!("position: the bar starts at y = {y} px → position = \"top\", margin.top = {}", px(y)),
        );
    } else {
        // The top edge of a monitor below another one (the bar starts exactly at a common
        // monitor height), unless the bar ends exactly at the bottom of a monitor; otherwise the
        // bottom edge of its monitor (a floating bottom bar ends a few pixels above it, V3-N5).
        // A floating bottom bar that starts exactly at a common height cannot be told from a bar
        // at the top of a lower monitor (P4v4-N4): it becomes a top bar, and the report says how
        // to change that.
        let bottom = edge_distance(|h| h - (y + height));
        let at_monitor_top = COMMON_HEIGHTS.iter().any(|h| (y - h).abs() < 0.5);
        if y < 0.0 || (at_monitor_top && bottom.is_none_or(|b| b > 0.0)) {
            cfg.bar.position = BarPosition::Top;
            report.approximated(
                SRC,
                format!(
                    "position: start.y = {y} px is not taken for a margin ({screen} above or below the first one) \
                     → position = \"top\"; set margin.top by hand if the bar was inset, or position = \"bottom\" if \
                     it floated above the bottom edge of its monitor"
                ),
            );
        } else {
            cfg.bar.position = BarPosition::Bottom;
            report.approximated(
                SRC,
                format!(
                    "position: the bar starts at y = {y} px, near the bottom of its monitor → position = \"bottom\" \
                     (Tessera bars are attached to the top or the bottom edge)"
                ),
            );
        }
    }
    // A margin wider than half the bar would leave little of it: a monitor position.
    let widest_margin = size.map_or(960.0, |(w, _)| (w / 2.0).max(1.0));
    if x < 0.0 || x > widest_margin {
        report.approximated(
            SRC,
            format!(
                "position: start.x = {x} px is not taken for margin.left ({screen} beside the first one); set \
                 margin.left by hand if the bar was inset"
            ),
        );
    } else if x > 0.0 {
        cfg.bar.margin.left = px(x);
        report.approximated(SRC, format!("position: start.x = {x} px → margin.left = {}", px(x)));
    }
    if let Some((w, _)) = size {
        report.approximated(
            SRC,
            format!(
                "position: the width ({w} px) is not converted; the bar spans its monitor \
                 (set margin.right to make it narrower)"
            ),
        );
    }
}

/// Converts `komorebi.bar.json`. Returns whether a bar configuration was migrated.
pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) -> bool {
    let root = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => o,
        Ok(_) => {
            report.skipped(SRC, "the file does not contain a JSON object");
            return false;
        }
        Err(e) => {
            report.skipped(SRC, format!("cannot parse the bar configuration: {e}"));
            return false;
        }
    };
    let mut top = Obj::new(&root, "");
    top.take("$schema");
    cfg.bar.enabled = true;
    cfg.bar.left.clear();
    cfg.bar.center.clear();
    cfg.bar.right.clear();
    if let Some(m) = top.get("monitor") {
        let index = m.get("index").or(Some(m)).and_then(Value::as_u64);
        match index {
            Some(i) => {
                cfg.bar.monitors = BarMonitors::indices([usize::try_from(i).unwrap_or(0)]);
                report.approximated(
                    SRC,
                    format!("bar shown on monitor {i} only (add more indices to bar.monitors to show it elsewhere)"),
                );
            }
            None => report.skipped(SRC, format!("monitor: unrecognised value {m}")),
        }
        if m.get("work_area_offset").is_some() {
            report.approximated(
                SRC,
                "monitor.work_area_offset is not needed: Tessera's bar reserves its own space (bar.reserve_space)",
            );
        }
    }
    if let Some(f) = top.str("font_family") {
        cfg.bar.font_family = f.to_owned();
        report.migrated(SRC, format!("font_family = {f:?}"));
    }
    if let Some(s) = top.float("font_size") {
        cfg.bar.font_size = (s as f32).clamp(4.0, 72.0);
        report.migrated(SRC, format!("font_size = {s}"));
    }
    if let Some(h) = top.uint("height") {
        cfg.bar.height = u32::try_from(h).unwrap_or(u32::MAX).clamp(16, 200);
        report.migrated(SRC, format!("height = {h}"));
    }
    if let Some(p) = top.get("position") {
        convert_position(p, cfg, report);
    }
    if let Some(s) = top.float("widget_spacing") {
        cfg.bar.widget_spacing = (s as f32).clamp(0.0, 100.0);
        report.migrated(SRC, format!("widget_spacing = {s}"));
    }
    if let Some(t) = top.get("theme") {
        theme::apply_bar_theme(t, cfg, report, SRC);
    }
    if let Some(c) = top.typed("background", "a colour", parse_color) {
        cfg.bar.background = c.with_alpha(cfg.bar.background.a);
        report.migrated(SRC, "background");
    }
    // The alpha is applied after the colour so that it survives an explicit background.
    if let Some(a) = top.uint("transparency_alpha") {
        cfg.bar.background = cfg.bar.background.with_alpha(u8::try_from(a).unwrap_or(u8::MAX));
        report.migrated(SRC, format!("transparency_alpha = {a}"));
    }
    let mut names = Names::default();
    for key in ["left_widgets", "center_widgets", "right_widgets"] {
        let Some(list) = top.get(key) else { continue };
        let widgets = convert_widgets(list, cfg, &mut names, report, key);
        match key {
            "left_widgets" => cfg.bar.left = widgets,
            "center_widgets" => cfg.bar.center = widgets,
            _ => cfg.bar.right = widgets,
        }
    }
    report.migrated(
        SRC,
        format!(
            "bar widgets: left [{}], center [{}], right [{}]",
            cfg.bar.left.join(", "),
            cfg.bar.center.join(", "),
            cfg.bar.right.join(", ")
        ),
    );
    top.finish(SRC, report);
    true
}

#[cfg(test)]
mod tests {
    use tessera_core::Color;

    use super::*;

    fn run(text: &str) -> (Config, MigrationReport) {
        let mut cfg = Config::default();
        let mut report = MigrationReport::default();
        migrate(text, &mut cfg, &mut report);
        (cfg, report)
    }

    #[test]
    fn bar_alpha_survives_background() {
        // N6: the order of the keys in the file must not matter.
        let (cfg, _) = run(r##"{"transparency_alpha": 200, "background": "#102030"}"##);
        assert_eq!(cfg.bar.background, Color::rgba(0x10, 0x20, 0x30, 200));
        let (cfg, _) = run(r##"{"background": "#102030"}"##);
        assert_eq!(cfg.bar.background.a, crate::BarConfig::default().background.a);
    }

    #[test]
    fn bar_unknown_keys_are_reported() {
        let (_, report) = run(r#"{"frame": {"inner_margin": {"x": 1, "y": 1}}, "grouping": "None",
                "max_label_width": 400, "right_widgets": [{"Date": {"enable": true, "format": "BinaryCircle", "label_suffix": "x"}}]}"#);
        let md = report.to_markdown();
        for key in ["frame", "grouping", "max_label_width", "label_suffix", "BinaryCircle"] {
            assert!(md.contains(key), "{key} is reported: {md}");
        }
    }

    #[test]
    fn unknown_time_formats_fall_back() {
        let (cfg, report) = run(r#"{"right_widgets": [{"Time": {"enable": true, "format": "BinaryRectangle"}}]}"#);
        assert_eq!(cfg.bar.widgets["clock"].format.as_deref(), Some("%H:%M:%S"));
        assert!(report.to_markdown().contains("BinaryRectangle"));
    }

    #[test]
    fn repeated_kinds_get_unique_names() {
        let (cfg, _) = run(
            r#"{"left_widgets": [{"Time": {"enable": true, "format": "TwentyFourHour"}}, {"Cpu": {"enable": true}}],
                "right_widgets": [{"Time": {"enable": true, "format": "TwelveHour"}}, {"Cpu": {"enable": true}}]}"#,
        );
        assert_eq!(cfg.bar.left, ["clock", "cpu"]);
        assert_eq!(cfg.bar.right, ["clock-2", "cpu-2"]);
        assert!(cfg.bar.center.is_empty());
        assert_eq!(cfg.bar.widgets["clock"].format.as_deref(), Some("%H:%M:%S"));
        let second = &cfg.bar.widgets["clock-2"];
        assert_eq!((second.kind, second.format.as_deref()), (Some(WidgetKind::Clock), Some("%I:%M:%S %p")));
        assert_eq!(cfg.bar.widgets["cpu-2"].kind, Some(WidgetKind::Cpu));
        assert!(!cfg.bar.widgets.contains_key("cpu"), "a widget named after its kind needs no table");
        // The result is a valid configuration.
        let errors: Vec<_> =
            crate::validate(&cfg).into_iter().filter(|d| d.severity == crate::Severity::Error).collect();
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn refresh_intervals_and_label_prefixes() {
        let (cfg, report) =
            run(r#"{"right_widgets": [{"Cpu": {"enable": true, "data_refresh_interval": 5, "label_prefix": "None"}},
                                  {"Memory": {"enable": true, "label_prefix": "Text"}}]}"#);
        let cpu = &cfg.bar.widgets["cpu"];
        assert_eq!((cpu.interval_ms, cpu.icon.as_deref()), (Some(5_000), Some("")));
        assert!(!cfg.bar.widgets.contains_key("memory"));
        assert!(report.to_markdown().contains("label_prefix = \"Text\""));
    }

    #[test]
    fn positions_are_approximated() {
        let (cfg, report) =
            run(r#"{"height": 30, "position": {"start": {"x": 8, "y": 6}, "end": {"x": 1904, "y": 30}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Top);
        assert_eq!((cfg.bar.margin.top, cfg.bar.margin.left), (6, 8));
        let md = report.to_markdown();
        assert!(md.contains("margin.top = 6") && md.contains("width (1904 px) is not converted"), "{md}");
        let (cfg, _) = run(r#"{"position": {"start": {"x": 0, "y": 2120}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
        let (cfg, report) = run(r#"{"position": "somewhere"}"#);
        assert_eq!(cfg.bar.position, BarPosition::Top);
        assert!(report.to_markdown().contains("option 'position' has an unsupported value"));
    }

    /// V2-N11: positions are screen coordinates; on a monitor that is not at the origin they are
    /// mostly the position of that monitor.
    #[test]
    fn positions_on_other_monitors_are_not_margins() {
        // Right of a 1920 px monitor, at its top edge.
        let (cfg, report) = run(r#"{"monitor": {"index": 1}, "height": 30,
                "position": {"start": {"x": 1920, "y": 0}, "end": {"x": 1920, "y": 30}}}"#);
        assert_eq!((cfg.bar.position, cfg.bar.margin.left, cfg.bar.margin.top), (BarPosition::Top, 0, 0));
        assert!(report.to_markdown().contains("start.x = 1920 px is not taken for margin.left"));
        // Left of the primary monitor.
        let (cfg, _) = run(r#"{"position": {"start": {"x": -2560, "y": 4}}}"#);
        assert_eq!((cfg.bar.position, cfg.bar.margin.left, cfg.bar.margin.top), (BarPosition::Top, 0, 4));
        // At the top of a monitor below a 1080 px monitor: still a top bar.
        let (cfg, report) = run(r#"{"position": {"start": {"x": 0, "y": 1080}, "end": {"x": 1920, "y": 30}}}"#);
        assert_eq!((cfg.bar.position, cfg.bar.margin.top), (BarPosition::Top, 0), "{}", report.to_markdown());
        // At the bottom of a 1440 px monitor, and of the lower one of two stacked 1080 px monitors.
        let (cfg, _) = run(r#"{"position": {"start": {"x": 0, "y": 1404}, "end": {"x": 2560, "y": 36}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
        let (cfg, _) = run(r#"{"position": {"start": {"x": 0, "y": 2128}, "end": {"x": 1920, "y": 32}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
        // A real inset keeps its margin.
        let (cfg, _) = run(r#"{"position": {"start": {"x": 12, "y": 8}, "end": {"x": 1896, "y": 30}}}"#);
        assert_eq!((cfg.bar.margin.left, cfg.bar.margin.top), (12, 8));
    }

    /// V3-N5: a floating bottom bar on a 1080p (or 1440p) monitor ends a few pixels above the
    /// bottom edge; it starts close to, but not exactly at, the height of a smaller monitor.
    #[test]
    fn floating_bottom_bars_stay_at_the_bottom() {
        for (y, h) in [(1032, 32), (1052, 24), (1026, 50), (1030, 40), (1370, 50)] {
            let json = format!(r#"{{"position": {{"start": {{"x": 0, "y": {y}}}, "end": {{"x": 1920, "y": {h}}}}}}}"#);
            let (cfg, report) = run(&json);
            assert_eq!(cfg.bar.position, BarPosition::Bottom, "start.y = {y}, height {h}\n{}", report.to_markdown());
        }
        let (cfg, _) = run(r#"{"position": {"start": {"x": 0, "y": 1048}, "end": {"x": 1920, "y": 32}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
    }
}

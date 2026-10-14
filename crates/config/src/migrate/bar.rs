//! `komorebi.bar.json` → `[bar]`.

use serde_json::Value;

use super::komorebi::parse_color;
use super::{MigrationReport, Obj, theme};
use crate::Config;
use crate::bar::{BarMonitors, WidgetConfig, WidgetKind};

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
const WIDGET_KEYS: &[&str] = &["enable", "format", "workspaces", "layout", "focused_window"];

fn convert_widgets(list: &Value, cfg: &mut Config, report: &mut MigrationReport, section: &str) -> Vec<String> {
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
        let ignored: Vec<&str> = body
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| k.as_str())
            .filter(|k| !WIDGET_KEYS.contains(k))
            .collect();
        if !ignored.is_empty() {
            report.skipped(SRC, format!("{ctx} {kind}: option(s) {} not migrated", ignored.join(", ")));
        }
        let mut push = |name: &str, widget: Option<WidgetConfig>| {
            if let Some(widget) = widget {
                cfg.bar.widgets.insert(name.to_owned(), widget);
            }
            out.push(name.to_owned());
        };
        match kind.as_str() {
            "Komorebi" => {
                if body.get("workspaces").is_none_or(enabled) {
                    let hide =
                        body.get("workspaces").and_then(|w| w.get("hide_empty_workspaces")).and_then(Value::as_bool);
                    push("workspaces", hide.map(|h| WidgetConfig { hide_empty: Some(h), ..WidgetConfig::default() }));
                }
                if body.get("layout").is_some_and(enabled) {
                    push("layout", None);
                }
                if body.get("focused_window").is_some_and(enabled) {
                    push("title", None);
                }
            }
            "Media" => push("media", None),
            "Storage" => push("disk", None),
            "Memory" => push("memory", None),
            "Cpu" => push("cpu", None),
            "Network" => push("network", None),
            "Battery" => push("battery", None),
            "Keyboard" => push("keyboard-layout", None),
            "Date" => {
                let format = date_format(body, &ctx, "%d.%m.%Y", report).or_else(|| Some("%d.%m.%Y".into()));
                push("date", Some(WidgetConfig { kind: Some(WidgetKind::Clock), format, ..WidgetConfig::default() }));
            }
            "Time" => {
                let format = date_format(body, &ctx, "%H:%M:%S", report);
                push("clock", Some(WidgetConfig { format, ..WidgetConfig::default() }));
            }
            other => report.skipped(SRC, format!("{ctx}: widget '{other}' has no Tessera equivalent")),
        }
    }
    out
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
    if let Some(m) = top.get("monitor") {
        let index = m.get("index").or(Some(m)).and_then(Value::as_u64);
        match index {
            Some(i) => {
                cfg.bar.monitors = BarMonitors::List(vec![usize::try_from(i).unwrap_or(0)]);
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
    if let Some(f) = top.get("font_family").and_then(Value::as_str) {
        cfg.bar.font_family = f.to_owned();
        report.migrated(SRC, format!("font_family = {f:?}"));
    }
    if let Some(s) = top.get("font_size").and_then(Value::as_f64) {
        cfg.bar.font_size = (s as f32).clamp(4.0, 72.0);
        report.migrated(SRC, format!("font_size = {s}"));
    }
    if let Some(h) = top.get("height").and_then(Value::as_u64) {
        cfg.bar.height = u32::try_from(h).unwrap_or(u32::MAX).clamp(16, 200);
        report.migrated(SRC, format!("height = {h}"));
    }
    if let Some(s) = top.get("widget_spacing").and_then(Value::as_f64) {
        cfg.bar.widget_spacing = (s as f32).clamp(0.0, 100.0);
        report.migrated(SRC, format!("widget_spacing = {s}"));
    }
    if let Some(t) = top.get("theme") {
        theme::apply_bar_theme(t, cfg, report, SRC);
    }
    if let Some(c) = top.get("background").and_then(parse_color) {
        cfg.bar.background = c.with_alpha(cfg.bar.background.a);
        report.migrated(SRC, "background");
    }
    // The alpha is applied after the colour so that it survives an explicit background.
    if let Some(a) = top.get("transparency_alpha").and_then(Value::as_u64) {
        cfg.bar.background = cfg.bar.background.with_alpha(u8::try_from(a).unwrap_or(u8::MAX));
        report.migrated(SRC, format!("transparency_alpha = {a}"));
    }
    let left = top.get("left_widgets").map(|l| convert_widgets(l, cfg, report, "left_widgets"));
    let center = top.get("center_widgets").map(|l| convert_widgets(l, cfg, report, "center_widgets"));
    let right = top.get("right_widgets").map(|l| convert_widgets(l, cfg, report, "right_widgets"));
    if let Some(l) = left {
        cfg.bar.left = l;
    }
    if let Some(c) = center {
        cfg.bar.center = c;
    }
    if let Some(r) = right {
        cfg.bar.right = r;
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
        let (_, report) = run(
            r#"{"position": {"start": {"x": 0, "y": 0}}, "frame": {"inner_margin": {"x": 1, "y": 1}}, "grouping": "None",
                "max_label_width": 400, "right_widgets": [{"Date": {"enable": true, "format": "BinaryCircle", "label_prefix": "Icon"}}]}"#,
        );
        let md = report.to_markdown();
        for key in ["position", "frame", "grouping", "max_label_width", "label_prefix", "BinaryCircle"] {
            assert!(md.contains(key), "{key} is reported: {md}");
        }
    }

    #[test]
    fn unknown_time_formats_fall_back() {
        let (cfg, report) = run(r#"{"right_widgets": [{"Time": {"enable": true, "format": "BinaryRectangle"}}]}"#);
        assert_eq!(cfg.bar.widgets["clock"].format.as_deref(), Some("%H:%M:%S"));
        assert!(report.to_markdown().contains("BinaryRectangle"));
    }
}

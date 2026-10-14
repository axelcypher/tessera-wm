//! `komorebi.bar.json` → `[bar]`.

use serde_json::Value;

use super::MigrationReport;
use super::komorebi::parse_color;
use crate::Config;
use crate::bar::{BarMonitors, WidgetConfig, WidgetKind};

const SRC: &str = "komorebi.bar.json";

fn enabled(v: &Value) -> bool {
    v.get("enable").and_then(Value::as_bool).unwrap_or(true)
}

fn date_format(v: &Value) -> Option<String> {
    match v.get("format")? {
        Value::String(s) => Some(
            match s.as_str() {
                "MonthDateYear" => "%m/%d/%Y",
                "YearMonthDate" => "%Y-%m-%d",
                "DateMonthYear" => "%d/%m/%Y",
                "DayDateMonthYear" => "%A %d %B %Y",
                "TwelveHour" => "%I:%M:%S %p",
                "TwelveHourWithoutSeconds" => "%I:%M %p",
                "TwentyFourHour" => "%H:%M:%S",
                "TwentyFourHourWithoutSeconds" => "%H:%M",
                other => other,
            }
            .to_owned(),
        ),
        Value::Object(o) => o.get("Custom").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
}

fn convert_widgets(list: &Value, cfg: &mut Config, report: &mut MigrationReport, section: &str) -> Vec<String> {
    let mut out = Vec::new();
    for w in list.as_array().into_iter().flatten() {
        let Some((kind, body)) = w.as_object().and_then(|o| o.iter().next()) else { continue };
        if !enabled(body) {
            continue;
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
            "Date" => push(
                "date",
                Some(WidgetConfig {
                    kind: Some(WidgetKind::Clock),
                    format: date_format(body).or(Some("%d.%m.%Y".into())),
                    ..WidgetConfig::default()
                }),
            ),
            "Time" => push("clock", Some(WidgetConfig { format: date_format(body), ..WidgetConfig::default() })),
            other => report.skipped(SRC, format!("{section}: widget '{other}' has no Tessera equivalent")),
        }
    }
    out
}

pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) {
    let root = match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => v,
        _ => {
            report.skipped(SRC, "cannot parse the bar configuration");
            return;
        }
    };
    if let Some(i) = root.get("monitor").and_then(|m| m.get("index").or(Some(m))).and_then(Value::as_u64) {
        cfg.bar.monitors = BarMonitors::List(vec![usize::try_from(i).unwrap_or(0)]);
        report.approximated(
            SRC,
            format!("bar shown on monitor {i} only (add more indices to bar.monitors to show it elsewhere)"),
        );
    }
    if let Some(f) = root.get("font_family").and_then(Value::as_str) {
        cfg.bar.font_family = f.to_owned();
    }
    if let Some(s) = root.get("font_size").and_then(Value::as_f64) {
        cfg.bar.font_size = (s as f32).clamp(4.0, 72.0);
    }
    if let Some(h) = root.get("height").and_then(Value::as_u64) {
        cfg.bar.height = u32::try_from(h).unwrap_or(32).clamp(16, 200);
    }
    if let Some(a) = root.get("transparency_alpha").and_then(Value::as_u64) {
        cfg.bar.background = cfg.bar.background.with_alpha(u8::try_from(a).unwrap_or(255));
    }
    if let Some(c) = root.get("background").and_then(parse_color) {
        cfg.bar.background = c;
    }
    let left = root.get("left_widgets").map(|l| convert_widgets(l, cfg, report, "left_widgets"));
    let center = root.get("center_widgets").map(|l| convert_widgets(l, cfg, report, "center_widgets"));
    let right = root.get("right_widgets").map(|l| convert_widgets(l, cfg, report, "right_widgets"));
    if let Some(l) = left {
        cfg.bar.left = l;
    }
    if let Some(c) = center {
        cfg.bar.center = c;
    }
    if let Some(r) = right {
        cfg.bar.right = r;
    }
    if root.get("theme").is_some() {
        report.approximated(SRC, "bar theme not converted; adjust [bar] colours");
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
}

//! Widget format strings.
//!
//! A format string mixes literal text with placeholders in braces:
//!
//! | Syntax | Meaning |
//! |--------|---------|
//! | `{name}` | value of the placeholder `name` with its default formatting |
//! | `{name:.1}` | numbers: one decimal place |
//! | `{name:GB}` / `{name:.2MB}` | sizes and rates: fixed unit (`B`, `KB`, `MB`, `GB`, `TB`, `PB`; base 1024) |
//! | `{icon}` | the widget's icon glyph (drawn with the icon font) |
//! | `{{` / `}}` | literal braces |
//!
//! Parsing never fails: anything that is not a well-formed placeholder is kept as literal text,
//! and placeholders unknown to a widget are shown verbatim so that typos are visible.
//!
//! Clock formats ([`ClockFormat`]) use the same brace syntax for `{icon}`; the literal parts are
//! chrono `strftime` strings that are validated once when the configuration is loaded, because
//! chrono's lazy formatter panics on invalid specifiers when it is displayed.

use std::borrow::Cow;
use std::fmt::{self, Write as _};

use chrono::format::{Fixed, Item, Numeric, StrftimeItems};
use chrono::{DateTime, TimeZone};

use crate::text;

/// A run of text drawn with one font.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Span {
    /// The text.
    pub text: String,
    /// Drawn with the icon font instead of the text font.
    pub icon: bool,
}

impl Span {
    /// A span drawn with the text font.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), icon: false }
    }

    /// A span drawn with the icon font.
    #[must_use]
    pub fn icon(text: impl Into<String>) -> Self {
        Self { text: text.into(), icon: true }
    }
}

/// Concatenates the text of all spans (icons included).
#[must_use]
pub fn spans_to_string(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// Concatenates the text of all non-icon spans.
#[must_use]
pub fn plain_text(spans: &[Span]) -> String {
    spans.iter().filter(|s| !s.icon).map(|s| s.text.as_str()).collect()
}

/// Appends text to a span list, merging it into a preceding text span.
fn push_text(spans: &mut Vec<Span>, s: &str) {
    if s.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(last) if !last.icon => last.text.push_str(s),
        _ => spans.push(Span::text(s)),
    }
}

/// Trims whitespace at both ends of the whole span list and drops empty spans.
fn finish(mut spans: Vec<Span>) -> Vec<Span> {
    if let Some(first) = spans.first_mut()
        && !first.icon
    {
        let trimmed = first.text.trim_start();
        if trimmed.len() != first.text.len() {
            first.text = trimmed.to_owned();
        }
    }
    if let Some(last) = spans.last_mut()
        && !last.icon
    {
        let len = last.text.trim_end().len();
        last.text.truncate(len);
    }
    spans.retain(|s| !s.text.is_empty());
    spans
}

/// Truncates the text spans to `max` grapheme-ish clusters in total (icon spans do not count).
/// When text has to be cut, an ellipsis is appended and everything after the cut is dropped,
/// so the visible text never exceeds `max` clusters.
pub fn truncate_spans(spans: &mut Vec<Span>, max: usize) {
    let total: usize = spans.iter().filter(|s| !s.icon).map(|s| text::cluster_count(&s.text)).sum();
    if total <= max {
        return;
    }
    if max == 0 {
        spans.retain(|s| s.icon);
        return;
    }
    let mut budget = max - 1;
    for i in 0..spans.len() {
        if spans[i].icon {
            continue;
        }
        let count = text::cluster_count(&spans[i].text);
        if count <= budget {
            budget -= count;
            continue;
        }
        let cut = text::cluster_boundary(&spans[i].text, budget);
        let span = &mut spans[i];
        span.text.truncate(cut);
        let len = span.text.trim_end().len();
        span.text.truncate(len);
        span.text.push(text::ELLIPSIS);
        spans.truncate(i + 1);
        return;
    }
}

/// Size units (powers of 1024, labelled like Windows Explorer does).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ByteUnit {
    /// Bytes.
    B,
    /// 1024 bytes.
    KB,
    /// 1024² bytes.
    MB,
    /// 1024³ bytes.
    GB,
    /// 1024⁴ bytes.
    TB,
    /// 1024⁵ bytes.
    PB,
}

impl ByteUnit {
    /// All units, smallest first.
    pub const ALL: [Self; 6] = [Self::B, Self::KB, Self::MB, Self::GB, Self::TB, Self::PB];

    /// The label printed after the number.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::B => "B",
            Self::KB => "KB",
            Self::MB => "MB",
            Self::GB => "GB",
            Self::TB => "TB",
            Self::PB => "PB",
        }
    }

    /// Number of bytes in one unit.
    #[must_use]
    pub fn factor(self) -> f64 {
        let exp = Self::ALL.iter().position(|u| *u == self).unwrap_or(0);
        1024f64.powi(i32::try_from(exp).unwrap_or(0))
    }

    /// Parses a unit name (case-insensitive; `KiB`-style names are accepted as well).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.to_ascii_uppercase();
        let s = s.strip_suffix("IB").map_or(s.as_str(), |p| if p.is_empty() { "B" } else { p });
        let s = if s.len() == 1 && s != "B" { format!("{s}B") } else { s.to_owned() };
        Self::ALL.into_iter().find(|u| u.label() == s)
    }
}

/// The optional part after the colon of a placeholder: `.precision` and/or a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Spec {
    /// Decimal places.
    pub precision: Option<usize>,
    /// Fixed size unit.
    pub unit: Option<ByteUnit>,
}

/// Largest accepted precision.
const MAX_PRECISION: usize = 6;

impl Spec {
    /// Parses `""`, `".1"`, `"GB"` or `".1GB"`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let mut spec = Self::default();
        let mut rest = s;
        if let Some(r) = rest.strip_prefix('.') {
            let digits = r.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || digits > 2 {
                return None;
            }
            spec.precision = Some(r[..digits].parse::<usize>().ok()?.min(MAX_PRECISION));
            rest = &r[digits..];
        }
        if !rest.is_empty() {
            spec.unit = Some(ByteUnit::parse(rest)?);
        }
        Some(spec)
    }
}

/// A value substituted for a placeholder.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    /// Text, inserted as is.
    Text(Cow<'a, str>),
    /// A number (default: no decimal places).
    Number(f64),
    /// A size in bytes (default: automatic unit, one decimal place).
    Bytes(u64),
    /// A transfer rate in bytes per second (like [`Value::Bytes`] with a `/s` suffix).
    Rate(f64),
}

impl Value<'_> {
    /// Text value from anything string-like.
    pub fn text<'a>(s: impl Into<Cow<'a, str>>) -> Value<'a> {
        Value::Text(s.into())
    }

    fn write(&self, spec: Spec, out: &mut String) {
        match self {
            Value::Text(s) => out.push_str(s),
            Value::Number(v) => write_number(out, *v, spec.precision.unwrap_or(0)),
            Value::Bytes(b) => write_size(out, u64_to_f64(*b), spec, ""),
            Value::Rate(r) => {
                let r = if r.is_finite() && *r > 0.0 { *r } else { 0.0 };
                write_size(out, r, spec, "/s");
            }
        }
    }
}

/// Lossy conversion used for display purposes only.
#[allow(clippy::cast_precision_loss)]
fn u64_to_f64(v: u64) -> f64 {
    v as f64
}

/// Writes a number with a fixed number of decimals; never prints `-0`, prints `-` for NaN/∞.
fn write_number(out: &mut String, v: f64, precision: usize) {
    if !v.is_finite() {
        out.push('-');
        return;
    }
    let start = out.len();
    let _ = write!(out, "{v:.precision$}");
    let printed = &out[start..];
    if let Some(digits) = printed.strip_prefix('-')
        && digits.bytes().all(|b| b == b'0' || b == b'.')
    {
        out.remove(start);
    }
}

/// Formats a size (or rate when `suffix` is `/s`).
fn write_size(out: &mut String, bytes: f64, spec: Spec, suffix: &str) {
    let bytes = if bytes.is_finite() && bytes > 0.0 { bytes } else { 0.0 };
    let default_precision = |u: ByteUnit| if u == ByteUnit::B { 0 } else { 1 };
    let (value, unit, precision) = match spec.unit {
        Some(unit) => (bytes / unit.factor(), unit, spec.precision.unwrap_or_else(|| default_precision(unit))),
        None => {
            let mut idx = ByteUnit::ALL.iter().rposition(|u| bytes >= u.factor()).unwrap_or(0);
            loop {
                let unit = ByteUnit::ALL[idx];
                let precision = spec.precision.unwrap_or_else(|| default_precision(unit));
                let value = bytes / unit.factor();
                // 1023.96 KB rounds to "1024.0 KB": move to the next unit instead.
                let scale = 10f64.powi(i32::try_from(precision).unwrap_or(0));
                if (value * scale).round() / scale >= 1024.0 && idx + 1 < ByteUnit::ALL.len() {
                    idx += 1;
                    continue;
                }
                break (value, unit, precision);
            }
        }
    };
    write_number(out, value, precision);
    out.push(' ');
    out.push_str(unit.label());
    out.push_str(suffix);
}

/// Formats a size in bytes with an automatic unit (`"512 B"`, `"1.5 KB"`, `"7.8 GB"`).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    let mut s = String::new();
    write_size(&mut s, u64_to_f64(bytes), Spec::default(), "");
    s
}

/// Formats a rate in bytes per second with an automatic unit (`"0 B/s"`, `"1.2 MB/s"`).
#[must_use]
pub fn format_rate(bytes_per_second: f64) -> String {
    let mut s = String::new();
    Value::Rate(bytes_per_second).write(Spec::default(), &mut s);
    s
}

/// One parsed element of a format string.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Literal(String),
    Icon,
    Field {
        name: String,
        spec: Spec,
        /// The placeholder as written, shown when the name is unknown.
        source: String,
    },
}

/// A parsed format string, see the [module documentation](self).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Template {
    pieces: Vec<Piece>,
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

impl Template {
    /// Parses a format string. Never fails; malformed placeholders are literal text.
    #[must_use]
    pub fn parse(src: &str) -> Self {
        let mut pieces = Vec::new();
        let mut literal = String::new();
        let mut rest = src;
        while let Some(i) = rest.find(['{', '}']) {
            literal.push_str(&rest[..i]);
            let tail = &rest[i..];
            if let Some(after) = tail.strip_prefix("{{") {
                literal.push('{');
                rest = after;
                continue;
            }
            if let Some(after) = tail.strip_prefix("}}") {
                literal.push('}');
                rest = after;
                continue;
            }
            if let Some(after) = tail.strip_prefix('}') {
                literal.push('}');
                rest = after;
                continue;
            }
            // `tail` starts with `{`, which starts a placeholder if a `}` follows (before any
            // other `{`) and the body between them is valid.
            let inner = &tail[1..];
            let parsed = inner.find(['}', '{']).filter(|&end| inner.as_bytes()[end] == b'}').and_then(|end| {
                let body = &inner[..end];
                let (name, spec) = body.split_once(':').unwrap_or((body, ""));
                let valid = !name.is_empty() && name.chars().all(is_name_char);
                let spec = if valid { Spec::parse(spec) } else { None }?;
                Some((name.to_owned(), spec, end + 2))
            });
            match parsed {
                Some((name, spec, len)) => {
                    if !literal.is_empty() {
                        pieces.push(Piece::Literal(std::mem::take(&mut literal)));
                    }
                    if name == "icon" {
                        pieces.push(Piece::Icon);
                    } else {
                        pieces.push(Piece::Field { name, spec, source: tail[..len].to_owned() });
                    }
                    rest = &tail[len..];
                }
                None => {
                    literal.push('{');
                    rest = inner;
                }
            }
        }
        literal.push_str(rest);
        if !literal.is_empty() {
            pieces.push(Piece::Literal(literal));
        }
        Self { pieces }
    }

    /// Whether the template contains the placeholder `name` (`"icon"` included).
    #[must_use]
    pub fn uses(&self, name: &str) -> bool {
        self.pieces.iter().any(|p| match p {
            Piece::Icon => name == "icon",
            Piece::Field { name: n, .. } => n == name,
            Piece::Literal(_) => false,
        })
    }

    /// Whether the template produces no output at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// Expands the template. `lookup` returns the value of a placeholder, or `None` if the name
    /// is unknown (the placeholder is then shown verbatim). Whitespace at both ends of the result
    /// is trimmed, so `"{icon} {percent}%"` with an empty icon becomes `"12%"`.
    pub fn render<'v>(&self, icon: &str, mut lookup: impl FnMut(&str) -> Option<Value<'v>>) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        let mut buf = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Literal(s) => push_text(&mut spans, s),
                Piece::Icon => {
                    if !icon.is_empty() {
                        spans.push(Span::icon(icon));
                    }
                }
                Piece::Field { name, spec, source } => match lookup(name) {
                    Some(value) => {
                        buf.clear();
                        value.write(*spec, &mut buf);
                        push_text(&mut spans, &buf);
                    }
                    None => push_text(&mut spans, source),
                },
            }
        }
        finish(spans)
    }
}

/// One element of a clock format.
#[derive(Debug, Clone, PartialEq)]
enum ClockPiece {
    Icon,
    Time(Vec<Item<'static>>),
}

/// A validated strftime clock format (with optional `{icon}`).
#[derive(Debug, Clone, PartialEq)]
pub struct ClockFormat {
    pieces: Vec<ClockPiece>,
    seconds: bool,
}

/// Error returned for an invalid clock format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidClockFormat {
    /// The rejected format string.
    pub format: String,
}

impl fmt::Display for InvalidClockFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid strftime format '{}'", self.format)
    }
}

impl std::error::Error for InvalidClockFormat {}

/// Whether formatting the item needs a resolution finer than one minute.
fn item_needs_seconds(item: &Item<'_>) -> bool {
    match item {
        Item::Numeric(n, _) => matches!(n, Numeric::Second | Numeric::Nanosecond | Numeric::Timestamp),
        Item::Fixed(f) => matches!(
            f,
            Fixed::Nanosecond
                | Fixed::Nanosecond3
                | Fixed::Nanosecond6
                | Fixed::Nanosecond9
                | Fixed::RFC2822
                | Fixed::RFC3339
                // `%3f` and friends; conservatively assume sub-minute resolution.
                | Fixed::Internal(_)
        ),
        _ => false,
    }
}

impl ClockFormat {
    /// The format used when none is configured.
    pub const DEFAULT: &'static str = "%H:%M";

    /// Parses and validates a clock format.
    pub fn parse(src: &str) -> Result<Self, InvalidClockFormat> {
        let invalid = || InvalidClockFormat { format: src.to_owned() };
        let mut pieces = Vec::new();
        let mut seconds = false;
        for piece in Template::parse(src).pieces {
            let literal = match piece {
                Piece::Icon => {
                    pieces.push(ClockPiece::Icon);
                    continue;
                }
                Piece::Literal(s) => s,
                Piece::Field { source, .. } => source,
            };
            let items = StrftimeItems::new(&literal).parse_to_owned().map_err(|_| invalid())?;
            seconds |= items.iter().any(item_needs_seconds);
            pieces.push(ClockPiece::Time(items));
        }
        Ok(Self { pieces, seconds })
    }

    /// Parses `src`, falling back to [`ClockFormat::DEFAULT`] if it is invalid. The error is
    /// returned alongside so that it can be logged.
    #[must_use]
    pub fn parse_or_default(src: &str) -> (Self, Option<InvalidClockFormat>) {
        match Self::parse(src) {
            Ok(f) => (f, None),
            Err(e) => (Self::default(), Some(e)),
        }
    }

    /// Whether the format shows seconds (or finer), i.e. the clock must tick every second.
    #[must_use]
    pub const fn needs_seconds(&self) -> bool {
        self.seconds
    }

    /// Formats a point in time. Formatting errors (which validation should rule out) produce an
    /// empty text instead of a panic.
    pub fn render<Tz: TimeZone>(&self, time: &DateTime<Tz>, icon: &str) -> Vec<Span>
    where
        Tz::Offset: fmt::Display,
    {
        let mut spans = Vec::new();
        let mut buf = String::new();
        for piece in &self.pieces {
            match piece {
                ClockPiece::Icon => {
                    if !icon.is_empty() {
                        spans.push(Span::icon(icon));
                    }
                }
                ClockPiece::Time(items) => {
                    buf.clear();
                    if write!(buf, "{}", time.format_with_items(items.iter())).is_err() {
                        buf.clear();
                    }
                    push_text(&mut spans, &buf);
                }
            }
        }
        finish(spans)
    }
}

impl Default for ClockFormat {
    fn default() -> Self {
        // The default format is a valid constant; build it without the fallible path.
        let items = StrftimeItems::new(Self::DEFAULT).parse_to_owned().unwrap_or_default();
        Self { pieces: vec![ClockPiece::Time(items)], seconds: false }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, TimeZone};

    use super::*;

    fn render(t: &str, icon: &str) -> String {
        let spans = Template::parse(t).render(icon, |name| match name {
            "percent" => Some(Value::Number(12.345)),
            "used" => Some(Value::Bytes(8_376_000_000)),
            "small" => Some(Value::Bytes(512)),
            "rate" => Some(Value::Rate(1_258_291.2)),
            "title" => Some(Value::text("Firefox")),
            "empty" => Some(Value::text("")),
            "neg" => Some(Value::Number(-0.2)),
            "nan" => Some(Value::Number(f64::NAN)),
            _ => None,
        });
        spans_to_string(&spans)
    }

    #[test]
    fn placeholders_and_precision() {
        assert_eq!(render("{percent}%", ""), "12%");
        assert_eq!(render("{percent:.1}%", ""), "12.3%");
        assert_eq!(render("{percent:.2}", ""), "12.35");
        assert_eq!(render("{used}", ""), "7.8 GB");
        assert_eq!(render("{used:.2}", ""), "7.80 GB");
        assert_eq!(render("{used:MB}", ""), "7988.0 MB");
        assert_eq!(render("{used:.0GiB}", ""), "8 GB");
        assert_eq!(render("{small}", ""), "512 B");
        assert_eq!(render("{rate}", ""), "1.2 MB/s");
        assert_eq!(render("<{title}>", ""), "<Firefox>");
        assert_eq!(render("{neg}", ""), "0");
        assert_eq!(render("{nan}%", ""), "-%");
    }

    #[test]
    fn malformed_and_unknown_placeholders_stay_literal() {
        assert_eq!(render("{unknown}", ""), "{unknown}");
        assert_eq!(render("{percent:.x}", ""), "{percent:.x}");
        assert_eq!(render("{percent:.123}", ""), "{percent:.123}");
        assert_eq!(render("{percent:XB}", ""), "{percent:XB}");
        assert_eq!(render("{ percent }", ""), "{ percent }");
        assert_eq!(render("{percent", ""), "{percent");
        assert_eq!(render("a}b", ""), "a}b");
        assert_eq!(render("{{percent}}", ""), "{percent}");
        assert_eq!(render("{{{percent}}}", ""), "{12}");
        assert_eq!(render("{}", ""), "{}");
        assert_eq!(render("{{", ""), "{");
        assert_eq!(render("{a{percent}", ""), "{a12");
        assert_eq!(render("", ""), "");
    }

    #[test]
    fn icon_spans_and_trimming() {
        let spans = Template::parse("{icon} {percent}%").render("\u{E9D9}", |_| Some(Value::Number(5.0)));
        assert_eq!(spans, vec![Span::icon("\u{E9D9}"), Span::text(" 5%")]);
        let spans = Template::parse("{icon} {percent}%").render("", |_| Some(Value::Number(5.0)));
        assert_eq!(spans, vec![Span::text("5%")]);
        assert_eq!(render("  {empty}  ", ""), "");
        assert!(Template::parse("{icon}").uses("icon"));
        assert!(Template::parse("{used:.1}").uses("used"));
        assert!(!Template::parse("{{used}}").uses("used"));
    }

    #[test]
    fn parsing_random_input_never_panics() {
        const PIECES: [&str; 14] =
            ["{", "}", "{{", "}}", "percent", ":", ".", "1", "GB", "icon", "日本", "e\u{301}", "%H", " "];
        let mut seed = 42_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        let t = FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        for _ in 0..3_000 {
            let len = next() % 16;
            let src: String = (0..len).map(|_| PIECES[next() % PIECES.len()]).collect();
            let template = Template::parse(&src);
            assert_eq!(template, Template::parse(&src), "deterministic");
            // Unknown placeholders are shown verbatim and escapes shrink: never longer.
            let shown = spans_to_string(&template.render("", |_| None));
            assert!(shown.chars().count() <= src.chars().count(), "{src:?} -> {shown:?}");
            if !src.contains(['{', '}']) {
                assert_eq!(shown, src.trim(), "plain text is kept");
            }
            // Substituting every placeholder with nothing never makes the text longer either.
            let known = spans_to_string(&template.render("", |_| Some(Value::text(""))));
            assert!(known.chars().count() <= shown.chars().count(), "{src:?} -> {known:?}");
            // Clock formats either parse or fall back; rendering never panics.
            let (clock, _) = ClockFormat::parse_or_default(&src);
            let _ = clock.render(&t, "x");
        }
    }

    #[test]
    fn sizes_pick_sensible_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        // 1023.96 KB would round to 1024.0 KB.
        assert_eq!(format_bytes(1_048_535), "1.0 MB");
        assert_eq!(format_bytes(u64::MAX), "16384.0 PB");
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(-5.0), "0 B/s");
        assert_eq!(format_rate(f64::NAN), "0 B/s");
        assert_eq!(format_rate(2048.0), "2.0 KB/s");
        assert_eq!(ByteUnit::parse("kib"), Some(ByteUnit::KB));
        assert_eq!(ByteUnit::parse("g"), Some(ByteUnit::GB));
        assert_eq!(ByteUnit::parse("b"), Some(ByteUnit::B));
        assert_eq!(ByteUnit::parse("ib"), Some(ByteUnit::B));
        assert_eq!(ByteUnit::parse("xb"), None);
        assert_eq!(Spec::parse(".99"), Some(Spec { precision: Some(MAX_PRECISION), unit: None }));
    }

    #[test]
    fn truncation_keeps_icons_and_counts_text_only() {
        let mut spans = vec![Span::icon("\u{E768}"), Span::text(" Artist – A very long title")];
        truncate_spans(&mut spans, 10);
        assert_eq!(spans, vec![Span::icon("\u{E768}"), Span::text(" Artist –\u{2026}")]);
        let mut spans = vec![Span::text("short")];
        truncate_spans(&mut spans, 10);
        assert_eq!(spans, vec![Span::text("short")]);
        let mut spans = vec![Span::text("abc"), Span::icon("X"), Span::text("defgh")];
        truncate_spans(&mut spans, 5);
        assert_eq!(spans, vec![Span::text("abc"), Span::icon("X"), Span::text("d\u{2026}")]);
        let mut spans = vec![Span::icon("X"), Span::text("abc")];
        truncate_spans(&mut spans, 0);
        assert_eq!(spans, vec![Span::icon("X")]);
        let mut spans = vec![Span::text("日本語のタイトル")];
        truncate_spans(&mut spans, 4);
        assert_eq!(plain_text(&spans), "日本語\u{2026}");
    }

    #[test]
    fn clock_formats() {
        let tz = FixedOffset::east_opt(3600).unwrap();
        let t = tz.with_ymd_and_hms(2026, 10, 14, 9, 5, 7).unwrap();
        let f = ClockFormat::parse("%a %d.%m.  %H:%M").unwrap();
        assert!(!f.needs_seconds());
        assert_eq!(spans_to_string(&f.render(&t, "")), "Wed 14.10.  09:05");
        let f = ClockFormat::parse("{icon} %H:%M:%S").unwrap();
        assert!(f.needs_seconds());
        assert_eq!(f.render(&t, "\u{E917}"), vec![Span::icon("\u{E917}"), Span::text(" 09:05:07")]);
        assert!(ClockFormat::parse("%T").unwrap().needs_seconds());
        assert!(ClockFormat::parse("%c").unwrap().needs_seconds());
        assert!(ClockFormat::parse("%s").unwrap().needs_seconds());
        assert!(!ClockFormat::parse("%A, %d. %B %Y").unwrap().needs_seconds());
        assert_eq!(spans_to_string(&ClockFormat::parse("{{%H}}").unwrap().render(&t, "")), "{09}");
        assert_eq!(spans_to_string(&ClockFormat::parse("100%%").unwrap().render(&t, "")), "100%");
    }

    #[test]
    fn invalid_clock_formats_fall_back_instead_of_panicking() {
        for bad in ["%Q", "%", "%H:%", "%-Q", "abc %E"] {
            assert!(ClockFormat::parse(bad).is_err(), "{bad}");
            let (f, err) = ClockFormat::parse_or_default(bad);
            assert!(err.is_some());
            let tz = FixedOffset::east_opt(0).unwrap();
            let t = tz.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
            assert_eq!(spans_to_string(&f.render(&t, "")), "03:04");
        }
        assert_eq!(ClockFormat::default(), ClockFormat::parse(ClockFormat::DEFAULT).unwrap());
    }
}

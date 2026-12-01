//! A key's image: one column of a tile as an SVG of 144 × 144 pixels (the high-resolution key
//! image; the Stream Deck application scales it for every model), sent as a data URL.
//!
//! A key reads like a small tile of the info bar: up to two rows, each a value on the left, a grey
//! tag or a small icon on the right and a thin bar below, and at the bottom the tile's icon and
//! name. A list (Crontab) shows two entries without bars, each the time above the name. Values and
//! bars have the tones of the tile (yellow from `warn_at`, red from `critical_at`, red for what is
//! down or failed) and the colours of the wallpaper's tiles on Tessera's dark surface. A value
//! becomes smaller to leave its tag whole (down to 20 px); beyond that the tag is cut off with an
//! ellipsis, unless the value may be cut (a name or a reason): then a tag that does not fit beside
//! it moves below it, in the place of the bar. A value that does not fit even at the floor size
//! is cut off as well; a long name becomes smaller, then is cut.
//!
//! The SVG keeps to what every SVG renderer draws (rectangles, lines, polygons, circles, plain
//! text with a font family, size and weight): no CSS, filters or text measuring. Text widths are
//! estimated from the character widths of Segoe UI.

use std::fmt::Write as _;

use tessera_homelab::layout::{CRITICAL, CRITICAL_BAR, ICON_BOX, Rgba, Stroke, TEXT, WARN, WARN_BAR, icon_strokes};
use tessera_homelab::view::{Icon, Metric, TileView, Tone};

/// The side of the image in pixels.
pub const SIZE: f32 = 144.0;
/// The space at the left and right edge.
const PAD: f32 = 10.0;
/// The width between the paddings.
const WIDTH: f32 = SIZE - 2.0 * PAD;
/// Tessera's dark surface (the background of the settings application).
const BACKGROUND: Rgba = Rgba::rgb(0x16, 0x16, 0x16);
/// The font of the tiles (Windows 10 and 11).
const FONT: &str = "Segoe UI";
/// Font sizes: a value at most and at least, a value in a list, a tag and the name.
const VALUE: f32 = 26.0;
const VALUE_MIN: f32 = 16.0;
const LIST_VALUE: f32 = 19.0;
const TAG: f32 = 16.0;
const NAME: f32 = 16.0;
/// The smallest name; a longer one is cut off.
const NAME_MIN: f32 = 13.0;
/// A value becomes this small at most to leave its tag whole.
const VALUE_BESIDE: f32 = 20.0;
/// A tag below its value (in the place of the bar).
const BELOW: f32 = 14.0;
/// The explanation of a message.
const MESSAGE: f32 = 15.0;
/// The baselines of the rows and the top edges of their bars.
const ROW_BASELINE: [f32; 2] = [42.0, 88.0];
const BAR_TOP: [f32; 2] = [50.0, 96.0];
/// The height of a bar.
const BAR: f32 = 6.0;
/// The baselines of the entries of a list: the time, then the name below it.
const LIST_LINES: [[f32; 2]; 2] = [[28.0, 51.0], [76.0, 99.0]];
/// Space between a value and its tag.
const GAP: f32 = 10.0;
/// The tile's icon at the bottom left: its top edge and side; the name's baseline.
const ICON_TOP: f32 = 113.0;
const ICON: f32 = 18.0;
const NAME_BASELINE: f32 = 128.0;
/// The side of a small icon instead of a tag.
const MINI: f32 = 16.0;
/// Line widths of the icons, in units of their 24-unit box (as on the wallpaper).
const ICON_STROKE: f32 = 1.6;
const MINI_STROKE: f32 = 2.0;
/// The tag's share of the colour of the text, the track's and the bar's (as on the wallpaper).
const TAG_OPACITY: f32 = 0.6;
const TRACK_OPACITY: f32 = 0.2;
const FILL_OPACITY: f32 = 0.5;
/// The name's share of the colour of the text.
const NAME_OPACITY: f32 = 0.85;
/// The ellipsis of a text that is cut off.
const ELLIPSIS: char = '…';
/// The most characters of a text that are looked at. A key shows at most about 40 characters on a
/// line (124 pixels in the narrowest characters at the smallest size) and a message two lines;
/// the rest of a longer text (the names of 1000 endpoints that are down) is cut before any
/// measuring, so that drawing a key stays cheap whatever a system answers.
const MAX_TEXT: usize = 160;

/// The SVG of a key showing `column` (0 or 1; the first one if the tile has no such column) of
/// `view`.
#[must_use]
pub fn tile_svg(view: &TileView, column: usize) -> String {
    let view = &clipped(view);
    let mut svg = open();
    let rows: &[Metric] = view.columns.get(column).or_else(|| view.columns.first()).map_or(&[], Vec::as_slice);
    let rows = rows.iter().filter(|m| !blank(m));
    if view.list {
        // Names need the whole width: the time above each.
        for (m, [time_y, name_y]) in rows.zip(LIST_LINES) {
            let time = fit(&m.tag, TAG, false, WIDTH);
            text(&mut svg, &time, [PAD, time_y], TAG, false, TEXT.faded(TAG_OPACITY), Anchor::Start);
            let (size, name) = shrink(&m.value, LIST_VALUE, WIDTH, false);
            text(&mut svg, &name, [PAD, name_y], size, false, value_color(m.tone), Anchor::Start);
        }
    } else {
        for ((m, baseline), bar_top) in rows.zip(ROW_BASELINE).zip(BAR_TOP) {
            match m.bar {
                Some(fraction) => {
                    pair(&mut svg, m, baseline, VALUE, m.long);
                    bar(&mut svg, bar_top, fraction, m.tone);
                }
                // A text that may be cut (a reason, names) keeps the whole width when its tag
                // does not fit beside it: the tag takes the place of the bar.
                None if m.long && m.mini.is_none() && !fits_beside(m) => {
                    let (size, value) = shrink(&m.value, VALUE, WIDTH, true);
                    text(&mut svg, &value, [PAD, baseline], size, true, value_color(m.tone), Anchor::Start);
                    let tag = fit(&m.tag, BELOW, false, WIDTH);
                    text(
                        &mut svg,
                        &tag,
                        [PAD, bar_top + BELOW - 3.0],
                        BELOW,
                        false,
                        TEXT.faded(TAG_OPACITY),
                        Anchor::Start,
                    );
                }
                None => pair(&mut svg, m, baseline, VALUE, m.long),
            }
        }
    }
    icon(&mut svg, view.icon, [PAD, ICON_TOP], ICON, TEXT, ICON_STROKE);
    let x = PAD + ICON + 6.0;
    let (size, name) = shrink_to(&view.name, NAME, NAME_MIN, SIZE - PAD - x, false);
    text(&mut svg, &name, [x, NAME_BASELINE], size, false, TEXT.faded(NAME_OPACITY), Anchor::Start);
    close(svg)
}

/// The SVG of a key with a message instead of a tile: a title in `tone` and an explanation
/// below it (on up to two lines), centred.
#[must_use]
pub fn message_svg(title: &str, line: &str, tone: Tone) -> String {
    let (title, line) = (clip(title), clip(line));
    let mut svg = open();
    let lines = wrap(line, MESSAGE, WIDTH, 2);
    let title_y = match lines.len() {
        0 => 78.0,
        1 => 66.0,
        _ => 58.0,
    };
    let (size, title) = shrink(title, 18.0, WIDTH, true);
    text(&mut svg, &title, [SIZE / 2.0, title_y], size, true, value_color(tone), Anchor::Middle);
    for (line, y) in lines.iter().zip([title_y + 24.0, title_y + 42.0]) {
        text(&mut svg, line, [SIZE / 2.0, y], MESSAGE, false, TEXT.faded(TAG_OPACITY), Anchor::Middle);
    }
    close(svg)
}

/// An SVG as a data URL for `setImage`: percent-encoded like `encodeURIComponent`, so that `%`
/// in a value (`23 %`) and other characters with a meaning in URLs arrive as they are.
#[must_use]
pub fn data_url(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() * 3 / 2 + 32);
    out.push_str("data:image/svg+xml;charset=utf8,");
    for b in svg.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `s` without what lies beyond [`MAX_TEXT`] characters.
fn clip(s: &str) -> &str {
    s.char_indices().nth(MAX_TEXT).map_or(s, |(at, _)| &s[..at])
}

/// `view` with its texts clipped ([`clip`]).
fn clipped(view: &TileView) -> TileView {
    TileView {
        icon: view.icon,
        columns: view
            .columns
            .iter()
            .map(|rows| {
                rows.iter()
                    .map(|m| Metric {
                        value: clip(&m.value).to_owned(),
                        tag: clip(&m.tag).to_owned(),
                        mini: m.mini,
                        tone: m.tone,
                        bar: m.bar,
                        long: m.long,
                    })
                    .collect()
            })
            .collect(),
        list: view.list,
        name: clip(&view.name).to_owned(),
    }
}

/// A row without anything to show (the empty second row of a tile that is loading).
fn blank(m: &Metric) -> bool {
    m.value.is_empty() && m.tag.is_empty() && m.mini.is_none() && m.bar.is_none()
}

fn open() -> String {
    let mut svg = String::with_capacity(2048);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 {s} {s}"><rect width="{s}" height="{s}" fill="{bg}"/>"#,
        s = num(SIZE),
        bg = rgb(BACKGROUND),
    );
    svg
}

fn close(mut svg: String) -> String {
    svg.push_str("</svg>");
    svg
}

/// A value at the left and its tag (or small icon) at the right edge, on `baseline`.
fn pair(svg: &mut String, m: &Metric, baseline: f32, largest: f32, cut_value: bool) {
    let mini = m.mini.map(|_| MINI);
    let tag_width = mini.unwrap_or_else(|| if m.tag.is_empty() { 0.0 } else { width(&m.tag, TAG, false) });
    let has_tag = tag_width > 0.0;
    // With `cut_value` the tag stays whole (at most half the width) and the value gives way;
    // otherwise the value stays whole as long as it fits and the tag gives way.
    let (size, value) = match (has_tag, cut_value) {
        (false, _) => shrink(&m.value, largest, WIDTH, true),
        (true, true) => shrink(&m.value, largest, WIDTH - tag_width.min(WIDTH / 2.0) - GAP, true),
        // The value becomes smaller (down to `VALUE_BESIDE`) to leave the tag whole; if that is
        // not enough, it keeps that size (or less, to stay whole) and the tag is cut.
        (true, false) => {
            let beside = shrink_to(&m.value, largest, VALUE_BESIDE, WIDTH - tag_width - GAP, true);
            if beside.1 == m.value && width(&m.value, beside.0, true) + GAP + tag_width <= WIDTH {
                beside
            } else {
                let room = WIDTH - GAP - width("…", TAG, false) * 2.0;
                shrink_to(&m.value, largest.min(VALUE_BESIDE), VALUE_MIN, room, true)
            }
        }
    };
    let value_width = width(&value, size, true);
    text(svg, &value, [PAD, baseline], size, true, value_color(m.tone), Anchor::Start);
    if !has_tag {
        return;
    }
    let room = WIDTH - value_width - GAP;
    let right = SIZE - PAD;
    let tag_color = TEXT.faded(TAG_OPACITY);
    match m.mini {
        Some(mini_icon) if room >= MINI => {
            icon(svg, mini_icon, [right - MINI, baseline - MINI + 2.0], MINI, tag_color, MINI_STROKE);
        }
        Some(_) => {}
        None => {
            let tag = fit(&m.tag, TAG, false, room);
            if !tag.is_empty() {
                text(svg, &tag, [right, baseline], TAG, false, tag_color, Anchor::End);
            }
        }
    }
}

/// The largest font size from `largest` down to [`VALUE_MIN`] at which `value` fits into
/// `room`, and the value (cut off at the smallest size if it fits at none).
fn shrink(value: &str, largest: f32, room: f32, bold: bool) -> (f32, String) {
    shrink_to(value, largest, VALUE_MIN, room, bold)
}

/// Like [`shrink`] with the floor `smallest`.
fn shrink_to(value: &str, largest: f32, smallest: f32, room: f32, bold: bool) -> (f32, String) {
    let mut size = largest;
    while size > smallest && width(value, size, bold) > room {
        size -= 1.0;
    }
    let size = size.max(smallest);
    (size, fit(value, size, bold, room))
}

/// Whether a row's value fits beside its whole tag at the floor size.
fn fits_beside(m: &Metric) -> bool {
    m.tag.is_empty() || width(&m.value, VALUE_MIN, true) + GAP + width(&m.tag, TAG, false) <= WIDTH
}

/// A bar below a row: the track and the filled part, with round ends.
fn bar(svg: &mut String, top: f32, fraction: f32, tone: Tone) {
    let fraction = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    let radius = BAR / 2.0;
    rect(svg, [PAD, top, WIDTH, BAR], radius, TEXT.faded(TRACK_OPACITY));
    let filled = WIDTH * fraction;
    if filled > 0.0 {
        rect(svg, [PAD, top, filled.max(BAR), BAR], radius, bar_color(tone));
    }
}

fn value_color(tone: Tone) -> Rgba {
    match tone {
        Tone::Normal => TEXT,
        Tone::Muted => TEXT.faded(TAG_OPACITY),
        Tone::Warn => WARN,
        Tone::Critical => CRITICAL,
    }
}

fn bar_color(tone: Tone) -> Rgba {
    match tone {
        Tone::Normal | Tone::Muted => TEXT.faded(FILL_OPACITY),
        Tone::Warn => WARN_BAR,
        Tone::Critical => CRITICAL_BAR,
    }
}

#[derive(Debug, Clone, Copy)]
enum Anchor {
    Start,
    Middle,
    End,
}

fn text(svg: &mut String, content: &str, [x, y]: [f32; 2], size: f32, bold: bool, color: Rgba, anchor: Anchor) {
    if content.is_empty() {
        return;
    }
    let anchor = match anchor {
        Anchor::Start => "start",
        Anchor::Middle => "middle",
        Anchor::End => "end",
    };
    let weight = if bold { "600" } else { "400" };
    let _ = write!(
        svg,
        r#"<text x="{}" y="{}" font-family="{FONT}" font-size="{}" font-weight="{weight}" text-anchor="{anchor}" fill="{}"{}>{}</text>"#,
        num(x),
        num(y),
        num(size),
        rgb(color),
        opacity("fill-opacity", color),
        escape(content),
    );
}

fn rect(svg: &mut String, [x, y, w, h]: [f32; 4], radius: f32, color: Rgba) {
    let _ = write!(
        svg,
        r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{}"{}/>"#,
        num(x),
        num(y),
        num(w),
        num(h),
        num(radius),
        rgb(color),
        opacity("fill-opacity", color),
    );
}

/// An icon of the tiles at `[x, y]` with side `side`, drawn with lines of `stroke` units.
fn icon(svg: &mut String, which: Icon, [x, y]: [f32; 2], side: f32, color: Rgba, stroke: f32) {
    let scale = side / ICON_BOX;
    let _ = write!(
        svg,
        r#"<g transform="translate({} {}) scale({})" fill="none" stroke="{}"{} stroke-width="{}" stroke-linecap="round" stroke-linejoin="round">"#,
        num(x),
        num(y),
        num(scale),
        rgb(color),
        opacity("stroke-opacity", color),
        num(stroke),
    );
    for s in icon_strokes(which) {
        match *s {
            Stroke::Line(points) => {
                let _ = write!(svg, r#"<polyline points="{}"/>"#, points_attr(points));
            }
            Stroke::Closed(points) => {
                let _ = write!(svg, r#"<polygon points="{}"/>"#, points_attr(points));
            }
            Stroke::Fill(points) => {
                let _ = write!(
                    svg,
                    r#"<polygon points="{}" fill="{}"{} stroke="none"/>"#,
                    points_attr(points),
                    rgb(color),
                    opacity("fill-opacity", color),
                );
            }
            Stroke::Circle([cx, cy], r) => {
                let _ = write!(svg, r#"<circle cx="{}" cy="{}" r="{}"/>"#, num(cx), num(cy), num(r));
            }
            Stroke::Rect([rx, ry, w, h], corner) => {
                let _ = write!(
                    svg,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}"/>"#,
                    num(rx),
                    num(ry),
                    num(w),
                    num(h),
                    num(corner),
                );
            }
        }
    }
    svg.push_str("</g>");
}

fn points_attr(points: &[[f32; 2]]) -> String {
    points.iter().map(|[x, y]| format!("{},{}", num(*x), num(*y))).collect::<Vec<_>>().join(" ")
}

/// A number with at most two decimals and no trailing zeros.
fn num(v: f32) -> String {
    let v = if v.is_finite() { (v * 100.0).round() / 100.0 } else { 0.0 };
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_owned() } else { s.to_owned() }
}

fn rgb(c: Rgba) -> String {
    let [r, g, b, _] = c.0;
    format!("rgb({r},{g},{b})")
}

/// ` fill-opacity="0.6"` for a colour that is not opaque, nothing otherwise.
fn opacity(attribute: &str, c: Rgba) -> String {
    let a = c.0[3];
    if a == 255 { String::new() } else { format!(r#" {attribute}="{}""#, num(f32::from(a) / 255.0)) }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters and U+FFFE/U+FFFF are not allowed in XML.
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

/// `s` broken into at most `max` lines that fit into `room` at this size, word by word; the last
/// line is cut off with an ellipsis if the words do not end there.
fn wrap(s: &str, size: f32, room: f32, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut words = s.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let mut line = word.to_owned();
        while let Some(next) = words.peek() {
            let candidate = format!("{line} {next}");
            if width(&candidate, size, false) > room {
                break;
            }
            line = candidate;
            words.next();
        }
        if lines.len() + 1 == max {
            let rest: Vec<&str> = words.collect();
            if !rest.is_empty() {
                line = format!("{line} {}", rest.join(" "));
            }
            lines.push(fit(&line, size, false, room));
            break;
        }
        lines.push(fit(&line, size, false, room));
    }
    lines
}

/// `s` as it fits into `room` at this size: whole, or cut off with an ellipsis (empty if not even
/// the ellipsis fits).
fn fit(s: &str, size: f32, bold: bool, room: f32) -> String {
    if width(s, size, bold) <= room {
        return s.to_owned();
    }
    let mut cut: String = s.to_owned();
    while cut.pop().is_some() {
        let candidate = format!("{}{ELLIPSIS}", cut.trim_end());
        if width(&candidate, size, bold) <= room {
            return candidate;
        }
    }
    String::new()
}

/// The estimated width of `s` in Segoe UI at `size` pixels (semibold slightly wider).
fn width(s: &str, size: f32, bold: bool) -> f32 {
    let em: f32 = s.chars().map(char_width).sum();
    em * size * if bold { 1.06 } else { 1.0 }
}

/// The advance of a character in Segoe UI, in em (rounded; unknown characters as an average
/// lowercase letter, wide scripts as a full em).
fn char_width(c: char) -> f32 {
    match c {
        ' ' => 0.27,
        'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '!' | '\'' | '|' => 0.25,
        'f' | 't' | 'r' | 'I' | '(' | ')' | '[' | ']' | '/' | '-' => 0.36,
        '0'..='9' => 0.58,
        'm' | 'w' => 0.84,
        'M' | 'W' => 0.9,
        '%' => 0.82,
        '…' => 0.8,
        'A'..='Z' => 0.63,
        'a'..='z' | 'ä' | 'ö' | 'ü' | 'ß' => 0.53,
        'Ä' | 'Ö' | 'Ü' => 0.66,
        c if u32::from(c) >= 0x2E80 => 1.0,
        _ => 0.56,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metric(value: &str, tag: &str, tone: Tone, bar: Option<f32>) -> Metric {
        Metric { value: value.into(), tag: tag.into(), mini: None, tone, bar, long: false }
    }

    fn view(columns: Vec<Vec<Metric>>) -> TileView {
        TileView { icon: Icon::Pulse, columns, list: false, name: "Gatus".into() }
    }

    #[test]
    fn a_key_shows_two_rows_with_bars_and_the_name() {
        let v = view(vec![vec![
            metric("41/42", "up", Tone::Critical, Some(0.97)),
            metric("nextcloud", "", Tone::Critical, None),
            metric("third row", "", Tone::Normal, None),
        ]]);
        let svg = tile_svg(&v, 0);
        assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"144\" height=\"144\""));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains(">41/42</text>") && svg.contains(">up</text>") && svg.contains(">nextcloud</text>"));
        assert!(!svg.contains("third row"), "two rows at most");
        assert!(svg.contains(">Gatus</text>"));
        // The value in red, its bar in red over a track.
        assert!(svg.contains(r#"fill="rgb(248,113,113)">41/42"#), "{svg}");
        assert!(svg.contains(r#"fill="rgb(239,68,68)" fill-opacity="0.85""#));
        assert!(svg.contains(r#"fill="rgb(226,232,240)" fill-opacity="0.2""#));
    }

    #[test]
    fn the_second_column_is_shown_or_the_first_if_there_is_none() {
        let v = view(vec![
            vec![metric("23 %", "", Tone::Normal, Some(0.23))],
            vec![metric("820 GiB", "Longhorn", Tone::Warn, None)],
        ]);
        let second = tile_svg(&v, 1);
        assert!(second.contains(">820 GiB</text>") && !second.contains(">23 %</text>"));
        assert!(second.contains(r#"fill="rgb(251,191,36)">820 GiB"#));
        let single = view(vec![vec![metric("24/24", "synced", Tone::Normal, Some(1.0))]]);
        assert!(tile_svg(&single, 1).contains(">24/24</text>"));
    }

    #[test]
    fn long_values_shrink_and_are_cut_and_tags_give_way() {
        let long = "a-very-long-endpoint-name-that-never-fits";
        let v = view(vec![vec![metric(long, "down", Tone::Critical, None)]]);
        let svg = tile_svg(&v, 0);
        assert!(svg.contains(r#"font-size="16""#), "shrunk to the floor");
        assert!(svg.contains('…'), "cut off");
        assert!(!svg.contains(long));
        // A value that fits whole keeps its tag only as far as there is room.
        let v = view(vec![vec![metric("12345678", "a long tag that does not fit", Tone::Normal, None)]]);
        let svg = tile_svg(&v, 0);
        assert!(svg.contains(">12345678</text>"));
        assert!(!svg.contains("a long tag that does not fit"));
        // A value is never cut to leave room for its tag.
        let v = view(vec![vec![metric("820 GiB", "Longhorn", Tone::Normal, Some(0.3))]]);
        let svg = tile_svg(&v, 0);
        assert!(svg.contains(">820 GiB</text>"), "{svg}");
        // A value that may be cut keeps the whole width and its tag moves below it.
        let v = view(vec![vec![
            metric("–", "Error", Tone::Critical, None),
            Metric { long: true, ..metric("keine Antwort", "seit 12 min", Tone::Normal, None) },
        ]]);
        let svg = tile_svg(&v, 0);
        assert!(svg.contains(">keine Antwort</text>"), "{svg}");
        assert!(svg.contains(r#"y="107" font-family="Segoe UI" font-size="14" font-weight="400" text-anchor="start" fill="rgb(226,232,240)" fill-opacity="0.6">seit 12 min<"#), "below: {svg}");
    }

    #[test]
    fn every_text_fits_into_the_key() {
        let names = ["k3s-evangelion", "vm-docker-01", "Backups", "a name much longer than a key is wide"];
        for name in names {
            let v = TileView {
                icon: Icon::Cluster,
                columns: vec![vec![
                    metric("2,1 GiB", "RAM frei", Tone::Warn, Some(0.9)),
                    metric("Zertifikat ungültig", "seit 12 min", Tone::Normal, None),
                ]],
                list: false,
                name: name.into(),
            };
            let svg = tile_svg(&v, 0);
            // Every start-anchored text ends inside the right padding by the estimate.
            assert!(width(&fit(name, NAME, false, SIZE - PAD - (PAD + ICON + 6.0)), NAME, false) <= SIZE - 2.0 * PAD);
            assert!(svg.contains(">2,1 GiB</text>"), "{svg}");
        }
    }

    #[test]
    fn a_list_shows_three_lines_with_their_times() {
        let mut v = view(vec![vec![
            Metric { long: true, ..metric("certbot renew", "18:50", Tone::Normal, None) },
            Metric { long: true, ..metric("restic prune", "23:08", Tone::Critical, None) },
            Metric { long: true, ..metric("logrotate", "Mo", Tone::Normal, None) },
            Metric { long: true, ..metric("fourth", "Di", Tone::Normal, None) },
        ]]);
        v.list = true;
        let svg = tile_svg(&v, 0);
        for s in [">certbot renew<", ">18:50<", ">restic prune<", ">23:08<"] {
            assert!(svg.contains(s), "{s} in {svg}");
        }
        assert!(!svg.contains("logrotate"), "two entries at most");
        assert!(svg.contains(r#"fill="rgb(248,113,113)">restic prune"#), "a failed job in red");
        assert!(!svg.contains("<rect x=\"10\" y=\"50\""), "no bars in a list");
    }

    #[test]
    fn text_is_escaped_and_numbers_are_short() {
        let v = view(vec![vec![metric("<b>&\"'", "", Tone::Normal, None)]]);
        let svg = tile_svg(&v, 0);
        assert!(svg.contains("&lt;b&gt;&amp;&quot;&apos;"));
        assert!(!svg.contains("<b>"));
        assert_eq!(num(1.0), "1");
        assert_eq!(num(0.666_67), "0.67");
        assert_eq!(num(-0.001), "0");
    }

    /// A value of any length is drawn quickly (the names of 1000 endpoints that are down) and
    /// looks as if it had been cut at the end of the key.
    #[test]
    fn long_texts_are_clipped_before_they_are_fitted() {
        let names: Vec<String> = (0..20_000).map(|i| format!("endpoint-{i}")).collect();
        let long = names.join(", ");
        let v = view(vec![vec![metric(&long, "down", Tone::Critical, None), metric("41/42", "up", Tone::Warn, None)]]);
        let started = std::time::Instant::now();
        let svg = tile_svg(&TileView { name: long.clone(), ..v }, 0);
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
        assert!(svg.len() < 4096, "only what fits is in the image");
        assert!(svg.contains(">endpoint-0, "), "{svg}");
        assert_eq!(clip(&long).chars().count(), MAX_TEXT);
        assert_eq!(clip("kurz"), "kurz");
        let message = message_svg(&long, &long, Tone::Warn);
        assert!(message.len() < 4096);
    }

    #[test]
    fn noncharacters_are_left_out() {
        assert_eq!(escape("a\u{FFFE}b\u{FFFF}c\u{7}"), "abc");
    }

    #[test]
    fn a_data_url_survives_percent_signs() {
        let url = data_url("<text>23 %</text>");
        assert_eq!(url, "data:image/svg+xml;charset=utf8,%3Ctext%3E23%20%25%3C%2Ftext%3E");
        assert_eq!(data_url("ä"), "data:image/svg+xml;charset=utf8,%C3%A4");
    }

    #[test]
    fn a_message_is_centred() {
        let svg = message_svg("Kachel wählen", "in den Einstellungen", Tone::Muted);
        assert!(svg.contains(r#"text-anchor="middle""#));
        assert!(svg.contains(">Kachel wählen</text>"));
        // An explanation wider than the key takes two lines.
        assert!(svg.contains(">in den</text>") && svg.contains(">Einstellungen</text>"), "{svg}");
        let svg = message_svg("Argo CD", "nicht in tessera.toml", Tone::Warn);
        assert!(svg.contains(">nicht in</text>") || svg.contains(">nicht in tessera.toml</text>"), "{svg}");
        assert!(svg.contains("tessera.toml</text>"));
        assert_eq!(wrap("one two three four five six seven eight nine ten eleven", 15.0, 60.0, 2).len(), 2);
        assert!(wrap("one two three four five six seven eight nine ten eleven", 15.0, 60.0, 2)[1].ends_with('…'));
        assert!(wrap("", 15.0, 60.0, 2).is_empty());
    }

    #[test]
    fn icons_and_small_icons_are_drawn_with_lines() {
        let v = TileView {
            icon: Icon::Docker,
            columns: vec![vec![Metric { mini: Some(Icon::Cpu), ..metric("12 %", "", Tone::Normal, Some(0.12)) }]],
            list: false,
            name: "vm-docker-01".into(),
        };
        let svg = tile_svg(&v, 0);
        assert_eq!(svg.matches("<g transform=").count(), 2, "the tile's icon and the small one");
        assert!(svg.contains("stroke-linecap=\"round\""));
    }
}

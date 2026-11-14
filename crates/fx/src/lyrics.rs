//! The `lyrics` wallpaper widget, platform independent: which text a widget shows for the
//! latest result of the lyrics source ([`shown_text`]), where and how large it is drawn on a
//! monitor ([`TextLayout`], [`fit_font`], [`place`]) and the picture of the text with its soft
//! shadow ([`compose`]).
//!
//! The lyrics source of `tessera-lyrics` (on Windows a [`tessera_lyrics::LyricsThread`] that the
//! controller runs while a lyrics widget is visible, see [`crate::service`]) hands the render
//! thread one [`LyricsInfo`] per [`LyricsQuery`] whenever it changes: at the next word, line or
//! track. The render thread turns it into a [`ShownText`] per widget ([`crate::widgets`]); only
//! when that, the monitor's scale or the settings change is the text laid out and rasterized
//! anew (DirectWrite), so nothing is drawn or computed between words but one textured quad per
//! frame of an animated background.
//!
//! **Stable words.** With `reveal = "word"` the whole line is laid out and only its sung part is
//! drawn: every word appears where it stays, and the line does not move while it builds up.
//!
//! **Size.** A line wider than `max_width` wraps onto a second line; one that needs more than
//! two lines at the configured size is drawn smaller, down to [`MIN_SHRINK`] of it (beyond that
//! it wraps further).

use std::time::Duration;
use tessera_config::bar::{LyricsFallback, LyricsReveal};
use tessera_config::widget::{FONT_SIZE_RANGE, MAX_WIDTH_RANGE, TextAlign, WallpaperWidget};

use tessera_lyrics::{LyricsInfo, LyricsPlan, LyricsQuery, LyricsStatus, MUSIC};

use crate::plan::SurfacePlan;
use crate::widgets::WidgetPlan;

/// The most lines a line of the lyrics wraps onto before the font shrinks.
pub const MAX_LINES: usize = 2;
/// The smallest a line is drawn, as a fraction of the font size.
pub const MIN_SHRINK: f32 = 0.5;
/// Steps of the shrinking, as a fraction of the font size.
pub const SHRINK_STEP: f32 = 0.1;
/// The longest text shown, in characters (a broken player may report anything).
pub const MAX_CHARS: usize = 300;
/// The opacity of artist and title shown instead of missing lyrics (`fallback = "title"`).
pub const DIMMED: f32 = 0.65;
/// The opacity of the shadow under fully opaque text.
pub const SHADOW_ALPHA: f32 = 0.75;

/// How often the lyrics source reads the media session while a song plays (the default of the
/// bar's lyrics widget).
pub const READ_INTERVAL: Duration = Duration::from_millis(500);

/// The query of a lyrics widget's settings.
#[must_use]
pub fn query_of(w: &WallpaperWidget) -> LyricsQuery {
    LyricsQuery::new(Some(w.offset_ms), Some(&w.lyrics_dir), Some(w.online))
}

/// How the lyrics source runs: for which queries, and whether it is paused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsRun {
    /// The queries of the planned lyrics widgets and the reading interval.
    pub plan: LyricsPlan,
    /// Every surface with a lyrics widget is paused (fullscreen, lock, battery, covered, …):
    /// the source neither reads nor fetches.
    pub paused: bool,
}

/// How the lyrics source runs for these surfaces: `None` (it stops) without an enabled lyrics
/// widget on any of them, paused while every surface with one is paused.
#[must_use]
pub fn lyrics_run(surfaces: &[SurfacePlan]) -> Option<LyricsRun> {
    let mut plan = LyricsPlan { interval: READ_INTERVAL, queries: Vec::new() };
    let mut paused = true;
    for s in surfaces {
        for w in s.widgets.iter().filter(|w| w.widget.enabled && w.widget.uses_lyrics()) {
            plan.add(query_of(&w.widget));
            paused &= s.paused;
        }
    }
    (!plan.queries.is_empty()).then_some(LyricsRun { plan, paused })
}

/// What a lyrics widget shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShownText {
    /// The text laid out: the whole current line (also with `reveal = "word"`, see the module
    /// documentation), `♪` in a music break, or artist and title.
    pub text: String,
    /// How many bytes of `text` are visible (the words sung so far; all of it otherwise).
    pub visible: usize,
    /// Artist and title instead of missing lyrics: drawn at [`DIMMED`] opacity.
    pub dimmed: bool,
}

impl ShownText {
    /// Whether nothing of it is visible (a line whose first word is not sung yet).
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.text[..self.visible].trim().is_empty()
    }
}

/// Makes text from a media player safe to draw on one line: control and bidi control
/// characters are removed, whitespace runs become one space, the result is trimmed and limited
/// to [`MAX_CHARS`] characters.
#[must_use]
pub fn clean(s: &str) -> String {
    let bidi = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let mut out = String::with_capacity(s.len().min(MAX_CHARS * 4));
    let mut count = 0;
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if c.is_control() || bidi(c) {
            continue;
        }
        // The space before a word counts as well (P9v9-N4).
        let needed = if space { 2 } else { 1 };
        if count + needed > MAX_CHARS {
            break;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
        count += needed;
    }
    out
}

/// What a lyrics widget with these settings shows for `info` (`None`: nothing plays, so it is
/// hidden). Like the bar's lyrics widget: the line, word by word (`reveal`), `♪` in a music
/// break and for an instrumental track, and artist and title while a song has no synchronized
/// lyrics (unless `fallback = "hide"`). A paused song counts as nothing playing.
#[must_use]
pub fn shown_text(info: Option<&LyricsInfo>, w: &WallpaperWidget) -> Option<ShownText> {
    let info = info.filter(|i| i.playing)?;
    let whole = |text: String| {
        let visible = text.len();
        Some(ShownText { text, visible, dimmed: false })
    };
    match info.status {
        LyricsStatus::Ready { music: true, .. } | LyricsStatus::Instrumental => whole(MUSIC.to_owned()),
        LyricsStatus::Ready { .. } => {
            let line = clean(&info.line);
            if w.reveal == LyricsReveal::Line {
                return whole(line);
            }
            let sung = clean(&info.sung);
            // The sung words begin the line; text that does not (a broken file) shows as sung.
            if line.starts_with(&sung) {
                Some(ShownText { visible: sung.len(), text: line, dimmed: false })
            } else {
                whole(sung)
            }
        }
        LyricsStatus::Searching | LyricsStatus::Missing | LyricsStatus::Unavailable => {
            if w.fallback == LyricsFallback::Hide {
                return None;
            }
            let (title, artist) = (clean(&info.title), clean(&info.artist));
            let song = match (artist.is_empty(), title.is_empty()) {
                (_, true) => return None,
                (true, false) => title,
                (false, false) => format!("{artist} \u{2013} {title}"),
            };
            Some(ShownText { visible: song.len(), text: song, dimmed: true })
        }
    }
}

/// Where and how large a lyrics widget's text is laid out on one monitor, in surface pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextLayout {
    /// The anchor (`position` on the monitor).
    pub anchor: [f32; 2],
    /// The configured font size, scaled for the monitor's DPI.
    pub font_px: f32,
    /// The widest a line may be.
    pub max_width: f32,
    /// How the lines sit at the anchor.
    pub align: TextAlign,
}

impl TextLayout {
    /// The layout of a widget on a monitor whose `area` (`[x, y, width, height]` on the surface)
    /// has the DPI scale `scale`; values out of range are clamped (non-finite ones use the
    /// defaults).
    #[must_use]
    pub fn of(w: &WallpaperWidget, area: [f32; 4], scale: f32) -> Self {
        let d = WallpaperWidget::default();
        let clamp =
            |v: f32, (lo, hi): (f32, f32), fallback: f32| if v.is_finite() { v.clamp(lo, hi) } else { fallback };
        let scale = clamp(scale, (0.5, 4.0), 1.0);
        let [x, y, width, height] = area;
        let position = w.position();
        let fallback = w.kind.default_position();
        let pos = |i: usize| clamp(position[i], tessera_config::widget::POSITION_RANGE, fallback[i]);
        Self {
            anchor: [x + pos(0) * width, y + pos(1) * height],
            font_px: clamp(w.font_size, FONT_SIZE_RANGE, d.font_size) * scale,
            max_width: (clamp(w.max_width, MAX_WIDTH_RANGE, d.max_width) * width).max(1.0),
            align: w.align,
        }
    }
}

/// Everything the picture of a lyrics widget's text on one monitor depends on: it is laid out and
/// rasterized anew only when this changes.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRequest {
    /// What is shown.
    pub text: ShownText,
    /// The font family.
    pub font: String,
    /// Where and how large.
    pub layout: TextLayout,
    /// Straight RGB and the opacity (colour alpha × `opacity`, × [`DIMMED`] for artist and
    /// title).
    pub color: [f32; 4],
    /// With the soft shadow.
    pub shadow: bool,
    /// The monitor's area on the surface (`[x, y, width, height]`).
    pub area: [f32; 4],
}

impl TextRequest {
    /// The request of a lyrics widget on the monitor of its plan.
    #[must_use]
    pub fn of(plan: &WidgetPlan, text: &ShownText) -> Self {
        let w = &plan.widget;
        let mut color = w.color().to_f32();
        let opacity = if w.opacity.is_finite() { w.opacity.clamp(0.0, 1.0) } else { 1.0 };
        color[3] *= opacity * if text.dimmed { DIMMED } else { 1.0 };
        Self {
            text: text.clone(),
            font: w.font().to_owned(),
            layout: TextLayout::of(w, plan.area, plan.scale),
            color,
            shadow: w.shadow,
            area: plan.area,
        }
    }

    /// Whether nothing would be visible (transparent, or a monitor without area).
    #[must_use]
    pub fn invisible(&self) -> bool {
        self.color[3] <= 0.0 || self.area[2] < 1.0 || self.area[3] < 1.0 || self.text.is_blank()
    }
}

/// The font size a text is drawn at: `font_px`, or smaller in steps of [`SHRINK_STEP`] while it
/// needs more than [`MAX_LINES`] lines (`lines` lays it out at a size and counts them), but not
/// below [`MIN_SHRINK`] of it.
#[must_use]
pub fn fit_font(font_px: f32, mut lines: impl FnMut(f32) -> usize) -> f32 {
    let steps = ((1.0 - MIN_SHRINK) / SHRINK_STEP).round() as u32;
    for step in 0..=steps {
        let size = font_px * (1.0 - SHRINK_STEP * step as f32);
        if step == steps || lines(size) <= MAX_LINES {
            return size;
        }
    }
    font_px * MIN_SHRINK
}

/// The top-left corner of a text block of `size` (`[width, height]`) at the layout's anchor:
/// vertically centred on it, horizontally per `align`, and moved into the monitor's `area` as far
/// as it fits.
#[must_use]
pub fn place(layout: &TextLayout, size: [f32; 2], area: [f32; 4]) -> [f32; 2] {
    let [ax, ay] = layout.anchor;
    let x = match layout.align {
        TextAlign::Left => ax,
        TextAlign::Center => ax - size[0] / 2.0,
        TextAlign::Right => ax - size[0],
    };
    let y = ay - size[1] / 2.0;
    let into = |v: f32, start: f32, length: f32, extent: f32| {
        if extent >= length { start + (length - extent) / 2.0 } else { v.clamp(start, start + length - extent) }
    };
    [into(x, area[0], area[2], size[0]), into(y, area[1], area[3], size[1])]
}

/// Where a laid-out text lies in its picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PictureFrame {
    /// Where the origin of the layout box lies in the picture (whole pixels).
    pub origin: [f32; 2],
    /// The picture's size in pixels.
    pub size: [u32; 2],
    /// Where the text block (the part [`place`] positions) starts in the picture.
    pub block: [f32; 2],
}

/// The picture around a laid-out text: the text block (`[left, top, width, height]` in layout
/// coordinates) and its ink (`[left, top, right, bottom]`, which reaches beyond the block where
/// glyphs overhang: script fonts, italics, hooks, stacked accents), plus `margin` pixels on
/// every side (the shadow); at most `max_side` pixels per side.
#[must_use]
pub fn picture_frame(block: [f32; 4], ink: [f32; 4], margin: f32, max_side: f32) -> PictureFrame {
    let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let [bx, by, bw, bh] = block;
    let x0 = finite(ink[0], bx).min(bx).floor();
    let y0 = finite(ink[1], by).min(by).floor();
    let x1 = finite(ink[2], bx + bw).max(bx + bw).ceil();
    let y1 = finite(ink[3], by + bh).max(by + bh).ceil();
    let margin = margin.max(0.0).ceil();
    let side = |extent: f32| (extent + 2.0 * margin).clamp(1.0, max_side) as u32;
    let origin = [margin - x0, margin - y0];
    PictureFrame { origin, size: [side(x1 - x0), side(y1 - y0)], block: [bx + origin[0], by + origin[1]] }
}

/// The soft shadow of a text: blurred by `radius` pixels and moved by `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shadow {
    /// Blur radius in pixels.
    pub radius: u32,
    /// Offset in pixels (`x` right, `y` down).
    pub offset: [i32; 2],
}

impl Shadow {
    /// The shadow of a text drawn at `font_px`.
    #[must_use]
    pub fn for_font(font_px: f32) -> Self {
        let font = if font_px.is_finite() { font_px.max(1.0) } else { 32.0 };
        Self {
            radius: (font / 10.0).round().clamp(2.0, 24.0) as u32,
            offset: [0, (font / 24.0).round().max(1.0) as i32],
        }
    }

    /// How far it reaches beyond the text, in pixels (the margin of the picture).
    #[must_use]
    pub fn reach(self) -> u32 {
        2 * self.radius + self.offset[0].unsigned_abs().max(self.offset[1].unsigned_abs())
    }
}

/// Box blur of one channel, horizontally then vertically (one pass of each).
fn box_blur(src: &[f32], width: usize, height: usize, radius: usize, tmp: &mut Vec<f32>, out: &mut Vec<f32>) {
    let window = (2 * radius + 1) as f32;
    tmp.clear();
    tmp.resize(src.len(), 0.0);
    for y in 0..height {
        let row = &src[y * width..(y + 1) * width];
        let mut sum: f32 = row.iter().take(radius + 1).sum();
        for x in 0..width {
            tmp[y * width + x] = sum / window;
            if x + radius + 1 < width {
                sum += row[x + radius + 1];
            }
            if x >= radius {
                sum -= row[x - radius];
            }
        }
    }
    out.clear();
    out.resize(src.len(), 0.0);
    for x in 0..width {
        let mut sum: f32 = (0..=radius.min(height.saturating_sub(1))).map(|y| tmp[y * width + x]).sum();
        for y in 0..height {
            out[y * width + x] = sum / window;
            if y + radius + 1 < height {
                sum += tmp[(y + radius + 1) * width + x];
            }
            if y >= radius {
                sum -= tmp[(y - radius) * width + x];
            }
        }
    }
}

/// The picture of a text as premultiplied RGBA8: `coverage` (one byte per pixel, `width` ×
/// `height`, the text's anti-aliased glyphs) filled with `color` (straight RGB and opacity),
/// over its `shadow` (black, blurred three times, which is close to a Gaussian blur).
#[must_use]
pub fn compose(coverage: &[u8], width: usize, height: usize, color: [f32; 4], shadow: Option<Shadow>) -> Vec<u8> {
    let n = width * height;
    let mut out = vec![0u8; n * 4];
    if coverage.len() < n || n == 0 {
        return out;
    }
    let alpha = color[3].clamp(0.0, 1.0);
    let shade: Vec<f32> = match shadow {
        Some(s) if s.radius > 0 => {
            let mut moved = vec![0.0f32; n];
            let [dx, dy] = s.offset;
            for y in 0..height {
                let Some(sy) = y.checked_add_signed(-(dy as isize)).filter(|v| *v < height) else { continue };
                for x in 0..width {
                    if let Some(sx) = x.checked_add_signed(-(dx as isize)).filter(|v| *v < width) {
                        moved[y * width + x] = f32::from(coverage[sy * width + sx]) / 255.0;
                    }
                }
            }
            let (mut tmp, mut a, mut b) = (Vec::new(), Vec::new(), Vec::new());
            let r = s.radius as usize;
            let third = (r / 2).max(1);
            box_blur(&moved, width, height, third, &mut tmp, &mut a);
            box_blur(&a, width, height, third, &mut tmp, &mut b);
            box_blur(&b, width, height, third, &mut tmp, &mut a);
            // A denser halo close to the glyphs than a plain blur gives.
            a.iter().map(|v| (v * 2.0).min(1.0) * SHADOW_ALPHA * alpha).collect()
        }
        _ => vec![0.0; n],
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    for i in 0..n {
        let text = f32::from(coverage[i]) / 255.0 * alpha;
        // Text over shadow (premultiplied): the shadow is black, so it only adds alpha.
        let a = text + shade[i] * (1.0 - text);
        out[i * 4] = byte(color[0] * text);
        out[i * 4 + 1] = byte(color[1] * text);
        out[i * 4 + 2] = byte(color[2] * text);
        out[i * 4 + 3] = byte(a);
    }
    out
}

#[cfg(test)]
mod tests {
    use tessera_lyrics::LyricsSource;

    use super::*;

    fn info(status: LyricsStatus) -> LyricsInfo {
        LyricsInfo {
            title: "Song".into(),
            artist: "Band".into(),
            album: String::new(),
            playing: true,
            status,
            sung: "Hello there".into(),
            line: "Hello there world".into(),
            next: "Next line".into(),
        }
    }

    const READY: LyricsStatus = LyricsStatus::Ready { source: LyricsSource::Lrclib, estimated: false, music: false };

    fn lyrics() -> WallpaperWidget {
        WallpaperWidget { kind: tessera_config::widget::WidgetKind::Lyrics, ..WallpaperWidget::default() }
    }

    #[test]
    fn the_line_builds_up_word_by_word() {
        let w = lyrics();
        let shown = shown_text(Some(&info(READY)), &w).unwrap();
        assert_eq!(
            (shown.text.as_str(), &shown.text[..shown.visible], shown.dimmed),
            ("Hello there world", "Hello there", false)
        );
        // `reveal = "line"` shows the whole line at once.
        let line = WallpaperWidget { reveal: LyricsReveal::Line, ..lyrics() };
        let shown = shown_text(Some(&info(READY)), &line).unwrap();
        assert_eq!(shown.visible, shown.text.len());
        // Before the first word nothing is visible, but the line is laid out already.
        let start = LyricsInfo { sung: String::new(), ..info(READY) };
        let shown = shown_text(Some(&start), &w).unwrap();
        assert!(shown.is_blank() && shown.text == "Hello there world");
        // Sung words that do not begin the line are shown as they are.
        let odd = LyricsInfo { sung: "Other".into(), ..info(READY) };
        assert_eq!(shown_text(Some(&odd), &w).unwrap().text, "Other");
    }

    #[test]
    fn breaks_instrumentals_and_missing_lyrics() {
        let w = lyrics();
        let music = LyricsStatus::Ready { source: LyricsSource::File, estimated: true, music: true };
        for status in [music, LyricsStatus::Instrumental] {
            let shown = shown_text(Some(&info(status)), &w).unwrap();
            assert_eq!((shown.text.as_str(), shown.visible, shown.dimmed), (MUSIC, MUSIC.len(), false));
        }
        for status in [LyricsStatus::Searching, LyricsStatus::Missing, LyricsStatus::Unavailable] {
            let shown = shown_text(Some(&info(status)), &w).unwrap();
            assert_eq!((shown.text.as_str(), shown.dimmed), ("Band \u{2013} Song", true));
            let hide = WallpaperWidget { fallback: LyricsFallback::Hide, ..lyrics() };
            assert_eq!(shown_text(Some(&info(status)), &hide), None);
        }
        let no_artist = LyricsInfo { artist: " ".into(), ..info(LyricsStatus::Missing) };
        assert_eq!(shown_text(Some(&no_artist), &w).unwrap().text, "Song");
        let no_title = LyricsInfo { title: String::new(), ..info(LyricsStatus::Missing) };
        assert_eq!(shown_text(Some(&no_title), &w), None);
    }

    #[test]
    fn hidden_while_nothing_plays() {
        let w = lyrics();
        assert_eq!(shown_text(None, &w), None, "no media session or no track");
        let paused = LyricsInfo { playing: false, ..info(READY) };
        assert_eq!(shown_text(Some(&paused), &w), None, "paused");
    }

    #[test]
    fn player_text_is_cleaned() {
        assert_eq!(clean("  a\tb \u{7}c\u{202e}d\n "), "a b cd");
        assert_eq!(clean(&"x".repeat(400)).len(), MAX_CHARS);
        // P9v9-N4: a space that would be the character beyond the limit is left out.
        let words = clean(&"ab ".repeat(200));
        assert_eq!(words.chars().count(), MAX_CHARS - 1, "ab ab … ab (299), not one more space");
        assert!(!words.ends_with(' '));
        let odd = clean(&format!("{} c", "x".repeat(MAX_CHARS - 1)));
        assert_eq!(odd.chars().count(), MAX_CHARS - 1, "no trailing space");
        let messy = LyricsInfo { line: "Hello\u{0}  there\tworld".into(), sung: "Hello  there".into(), ..info(READY) };
        let shown = shown_text(Some(&messy), &lyrics()).unwrap();
        assert_eq!((shown.text.as_str(), &shown.text[..shown.visible]), ("Hello there world", "Hello there"));
    }

    #[test]
    fn queries_follow_the_settings() {
        let w = WallpaperWidget { offset_ms: 300, online: false, lyrics_dir: " D:/Lyrics ".into(), ..lyrics() };
        assert_eq!(query_of(&w), LyricsQuery::new(Some(300), Some("D:/Lyrics"), Some(false)));
        assert_eq!(query_of(&lyrics()), LyricsQuery::new(None, None, None));
    }

    #[test]
    fn layout_on_a_monitor() {
        // The right monitor of a span surface at 150 %.
        let area = [1920.0, 0.0, 2560.0, 1440.0];
        let l = TextLayout::of(&lyrics(), area, 1.5);
        assert_eq!(l.anchor, [1920.0 + 0.5 * 2560.0, 0.82 * 1440.0]);
        assert_eq!((l.font_px, l.max_width, l.align), (48.0, 0.6 * 2560.0, TextAlign::Center));
        let wild = WallpaperWidget {
            font_size: 1000.0,
            max_width: f32::NAN,
            position: Some([f32::INFINITY, 2.0]),
            align: TextAlign::Right,
            ..lyrics()
        };
        let l = TextLayout::of(&wild, [0.0, 0.0, 1000.0, 1000.0], 9.0);
        assert_eq!((l.font_px, l.max_width, l.anchor), (160.0 * 4.0, 600.0, [500.0, 1500.0]));
    }

    #[test]
    fn requests_carry_colour_opacity_and_dimming() {
        use std::sync::Arc;
        let w = WallpaperWidget { opacity: 0.5, color: Some(tessera_core::Color::rgba(255, 0, 0, 255)), ..lyrics() };
        let plan =
            WidgetPlan { index: 0, monitor: 1, area: [0.0, 0.0, 1920.0, 1080.0], scale: 1.25, widget: Arc::new(w) };
        let line = shown_text(Some(&info(READY)), &plan.widget).unwrap();
        let r = TextRequest::of(&plan, &line);
        assert_eq!(
            (r.color, r.font.as_str(), r.shadow, r.layout.font_px),
            ([1.0, 0.0, 0.0, 0.5], "Segoe UI", true, 40.0)
        );
        assert!(!r.invisible());
        let song = shown_text(Some(&info(LyricsStatus::Missing)), &plan.widget).unwrap();
        assert!((TextRequest::of(&plan, &song).color[3] - 0.5 * DIMMED).abs() < 1e-6);
        let clear = WidgetPlan { widget: Arc::new(WallpaperWidget { opacity: 0.0, ..lyrics() }), ..plan.clone() };
        assert!(TextRequest::of(&clear, &line).invisible());
        // Equal inputs, equal requests: nothing is rasterized again.
        assert_eq!(TextRequest::of(&plan, &line), TextRequest::of(&plan, &line.clone()));
    }

    #[test]
    fn long_lines_wrap_then_shrink() {
        // A text that needs 1 line per 100 px of font size.
        let lines = |size: f32| (size / 100.0).ceil() as usize;
        assert_eq!(fit_font(150.0, lines), 150.0, "two lines fit");
        let size = fit_font(400.0, lines);
        assert!((size - 200.0).abs() < 1e-3, "shrunk to two lines: {size}");
        assert!((fit_font(1000.0, lines) - 500.0).abs() < 1e-3, "not below half the size");
        let mut asked = Vec::new();
        let _ = fit_font(10.0, |s| {
            asked.push(s);
            1
        });
        assert_eq!(asked, [10.0], "laid out once when it fits");
    }

    #[test]
    fn text_is_placed_at_its_anchor_within_the_monitor() {
        let area = [100.0, 0.0, 1000.0, 500.0];
        let at = |align, anchor| TextLayout { anchor, font_px: 32.0, max_width: 600.0, align };
        assert_eq!(place(&at(TextAlign::Center, [600.0, 250.0]), [200.0, 40.0], area), [500.0, 230.0]);
        assert_eq!(place(&at(TextAlign::Left, [600.0, 250.0]), [200.0, 40.0], area), [600.0, 230.0]);
        assert_eq!(place(&at(TextAlign::Right, [600.0, 250.0]), [200.0, 40.0], area), [400.0, 230.0]);
        // Moved inside at the edges; centred when it is larger than the monitor.
        assert_eq!(place(&at(TextAlign::Left, [1050.0, 495.0]), [200.0, 40.0], area), [900.0, 460.0]);
        assert_eq!(place(&at(TextAlign::Right, [120.0, 0.0]), [200.0, 40.0], area), [100.0, 0.0]);
        assert_eq!(place(&at(TextAlign::Center, [600.0, 250.0]), [1200.0, 40.0], area), [0.0, 230.0]);
    }

    /// P9v9-N1: glyphs that overhang their block widen the picture on that side; the block stays
    /// where `place` puts it.
    #[test]
    fn overhanging_ink_widens_the_picture() {
        let block = [100.0, 0.0, 200.0, 40.0];
        let plain = picture_frame(block, [100.5, 2.0, 299.5, 38.0], 3.0, 8192.0);
        assert_eq!((plain.origin, plain.size, plain.block), ([-97.0, 3.0], [206, 46], [3.0, 3.0]));
        // Ink 12 px left of the block and 9 px below it.
        let script = picture_frame(block, [88.0, -1.5, 300.0, 49.0], 3.0, 8192.0);
        assert_eq!((script.origin, script.size, script.block), ([-85.0, 5.0], [218, 57], [15.0, 5.0]));
        // Broken metrics fall back to the block; the size is capped.
        let broken = picture_frame(block, [f32::NAN, f32::INFINITY, f32::NAN, f32::NEG_INFINITY], 1.0, 8192.0);
        assert_eq!(broken.size, [202, 42]);
        assert_eq!(picture_frame([0.0, 0.0, 9000.0, 10.0], block, 1.0, 8192.0).size[0], 8192);
    }

    #[test]
    fn the_picture_is_premultiplied_with_a_soft_shadow() {
        let (w, h) = (24, 24);
        let mut coverage = vec![0u8; w * h];
        for y in 10..14 {
            for x in 10..14 {
                coverage[y * w + x] = 255;
            }
        }
        let gold = [1.0, 0.8, 0.0, 0.5];
        let plain = compose(&coverage, w, h, gold, None);
        let px = |img: &[u8], x: usize, y: usize| {
            [img[(y * w + x) * 4], img[(y * w + x) * 4 + 1], img[(y * w + x) * 4 + 2], img[(y * w + x) * 4 + 3]]
        };
        assert_eq!(px(&plain, 11, 11), [128, 102, 0, 128], "colour times opacity");
        assert_eq!(px(&plain, 3, 3), [0, 0, 0, 0]);
        assert_eq!(px(&plain, 15, 11), [0, 0, 0, 0], "no shadow");
        let shadow = Shadow { radius: 3, offset: [0, 2] };
        let soft = compose(&coverage, w, h, [1.0, 1.0, 1.0, 1.0], Some(shadow));
        assert_eq!(px(&soft, 11, 11), [255, 255, 255, 255], "the text covers its shadow");
        let below = px(&soft, 11, 15);
        assert!(below[0] == 0 && below[3] > 60, "a dark halo below the text: {below:?}");
        let above = px(&soft, 11, 8);
        assert!(above[3] < below[3], "offset downwards: {above:?} {below:?}");
        assert_eq!(px(&soft, 0, 0)[3], 0, "it fades out");
        // Premultiplied: no channel above the alpha.
        assert!(soft.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        assert!(compose(&[], 2, 2, gold, None).iter().all(|b| *b == 0), "a short mask draws nothing");
        assert_eq!((Shadow::for_font(48.0).radius, Shadow::for_font(48.0).offset), (5, [0, 2]));
        assert_eq!(Shadow::for_font(48.0).reach(), 12);
    }
}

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
//!
//! **Breaking off.** With `last_word = "break-off"` the line is drawn without its last word once
//! that word has been sung ([`LyricsInfo::over`]), and the word becomes a piece of its own: a
//! picture of just that word, laid out with the whole line so that it starts where it was, which
//! tips over at the corner where it joined the line and falls away ([`break_pose`]). Only the
//! piece moves; it is drawn turned and moved by the GPU ([`moved_picture`]), so the word is
//! rasterized once, and the surface draws frames only while a piece falls.

use std::time::Duration;
use tessera_config::bar::{LyricsFallback, LyricsReveal};
use tessera_config::widget::{FONT_SIZE_RANGE, LastWord, MAX_WIDTH_RANGE, TextAlign, WallpaperWidget};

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

/// How long a word that broke off takes to fall away, in seconds.
pub const BREAK_SECONDS: f32 = 1.2;
/// The first, quick crack of a breaking word: its time and how far it tips.
const CRACK_SECONDS: f32 = 0.12;
const CRACK_DEGREES: f32 = 4.0;
/// Until then it sags around the corner where it joined the line, to this angle, faster and
/// faster; then it comes loose and falls.
const DETACH_SECONDS: f32 = 0.42;
const HINGE_DEGREES: f32 = 18.0;
/// While falling: how fast it keeps turning (degrees per second, the speed it had when it came
/// loose), its fall (font sizes per second squared) and its drift away from the line (font sizes
/// per second).
const SPIN_DEGREES: f32 = 2.0 * (HINGE_DEGREES - CRACK_DEGREES) / (DETACH_SECONDS - CRACK_SECONDS);
const GRAVITY: f32 = 7.0;
const DRIFT: f32 = 0.5;
/// The most pieces of one widget falling at the same time (lines that follow each other fast).
pub const MAX_PIECES: usize = 4;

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

/// What a lyrics widget shows, or a piece of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShownText {
    /// The text laid out: the whole current line (also with `reveal = "word"`, see the module
    /// documentation), `♪` in a music break, or artist and title.
    pub text: String,
    /// Where the visible part of `text` starts, in bytes: 0, except for the piece of a word that
    /// broke off ([`broken_piece`]), which shows only that word.
    pub from: usize,
    /// Where the visible part ends, in bytes (the words sung so far; all of it otherwise).
    pub visible: usize,
    /// Artist and title instead of missing lyrics: drawn at [`DIMMED`] opacity.
    pub dimmed: bool,
    /// The line's last word broke off (`last_word = "break-off"`): it is not visible any more.
    pub broken: bool,
    /// Tells words that broke off apart (0 for a line): the same line sung twice in a row gives
    /// two falling words of the same text, each with its own picture and age (P9v11-N2).
    pub piece: u64,
}

impl ShownText {
    /// All of `text`, visible.
    #[must_use]
    pub fn whole(text: String, dimmed: bool) -> Self {
        Self { visible: text.len(), text, from: 0, dimmed, broken: false, piece: 0 }
    }

    /// The first `visible` bytes of `text`, visible.
    #[must_use]
    pub const fn prefix(text: String, visible: usize) -> Self {
        Self { text, from: 0, visible, dimmed: false, broken: false, piece: 0 }
    }

    /// Whether nothing of it is visible (a line whose first word is not sung yet).
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.text.get(self.from..self.visible).is_none_or(|v| v.trim().is_empty())
    }

    /// Whether this is the piece of a word that broke off, not a line.
    #[must_use]
    pub const fn is_piece(&self) -> bool {
        self.from > 0
    }
}

/// Where the last word of a cleaned line starts, in bytes (after its last space); `None` for a
/// line of one word.
#[must_use]
pub fn last_word_start(line: &str) -> Option<usize> {
    let space = line.rfind(' ')?;
    let start = space + 1;
    (start < line.len() && !line[..space].trim().is_empty()).then_some(start)
}

/// The piece of a line whose last word broke off: the same text, with only that word visible,
/// told apart from other pieces by `id`.
#[must_use]
pub fn broken_piece(line: &ShownText, id: u64) -> Option<ShownText> {
    (line.broken && line.visible > 0 && line.visible < line.text.len()).then(|| ShownText {
        text: line.text.clone(),
        from: line.visible,
        visible: line.text.len(),
        dimmed: line.dimmed,
        broken: false,
        piece: id,
    })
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
    match info.status {
        LyricsStatus::Ready { music: true, .. } | LyricsStatus::Instrumental => {
            Some(ShownText::whole(MUSIC.to_owned(), false))
        }
        LyricsStatus::Ready { .. } => {
            let line = clean(&info.line);
            let mut shown = if w.reveal == LyricsReveal::Line {
                ShownText::whole(line, false)
            } else {
                let sung = clean(&info.sung);
                // The sung words begin the line; text that does not (a broken file) shows as sung.
                if line.starts_with(&sung) {
                    ShownText::prefix(line, sung.len())
                } else {
                    ShownText::whole(sung, false)
                }
            };
            // Once the last word has been sung it breaks off (a line of one word stays whole).
            if w.last_word == LastWord::BreakOff
                && info.over
                && let Some(start) = last_word_start(&shown.text)
            {
                shown.visible = start;
                shown.broken = true;
            }
            Some(shown)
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
            Some(ShownText::whole(song, true))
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

/// The part of a picture of `size` pixels kept for a piece: its box (`[left, top, right,
/// bottom]` in the picture) and `pad` pixels on every side (glyphs that reach beyond their box,
/// the shadow), within the picture: `[x, y, width, height]` in whole pixels (`None`: nothing of it
/// lies in the picture).
#[must_use]
pub fn piece_crop(size: [u32; 2], bounds: [f32; 4], pad: f32) -> Option<[u32; 4]> {
    if !(bounds.iter().all(|v| v.is_finite()) && pad.is_finite()) {
        return None;
    }
    let pad = pad.max(0.0);
    let x0 = (bounds[0] - pad).floor().max(0.0);
    let y0 = (bounds[1] - pad).floor().max(0.0);
    let x1 = (bounds[2] + pad).ceil().min(size[0] as f32);
    let y1 = (bounds[3] + pad).ceil().min(size[1] as f32);
    (x1 > x0 && y1 > y0).then_some([x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

/// The pixels of an RGBA8 picture `width` pixels wide within `crop` (`[x, y, width, height]`);
/// what lies outside the picture is transparent.
#[must_use]
pub fn crop_rgba(rgba: &[u8], width: u32, crop: [u32; 4]) -> Vec<u8> {
    let [x, y, w, h] = crop.map(|v| v as usize);
    let stride = width as usize * 4;
    let mut out = vec![0u8; w * h * 4];
    for (row, dst) in out.chunks_exact_mut(w * 4).enumerate() {
        let start = (y + row) * stride + x * 4;
        if let Some(src) = rgba.get(start..start + w * 4) {
            dst.copy_from_slice(src);
        }
    }
    out
}

/// Where a piece of text joins the rest of its line: the bottom corner of its box on the side the
/// line comes from (the left in left-to-right text), on the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PiecePivot {
    /// The corner, in surface pixels.
    pub point: [f32; 2],
    /// The piece joined the line at its right (right-to-left text): it tips the other way.
    pub rtl: bool,
}

/// How a broken-off word lies at a moment of its fall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakPose {
    /// How far it is turned around its pivot, in radians (clockwise on the screen).
    pub angle: f32,
    /// How far it moved, in pixels (`x` right, `y` down).
    pub offset: [f32; 2],
    /// Its opacity (0.0–1.0).
    pub opacity: f32,
}

/// The pose of a word `age` seconds after it broke off, at a font size of `font_px` (`None` once
/// it has fallen away, after [`BREAK_SECONDS`]): a quick crack, then it sags around the corner
/// where it joined the line, faster and faster, comes loose after [`DETACH_SECONDS`] and falls,
/// turning on and drifting away from the line while it fades out.
#[must_use]
pub fn break_pose(age: f32, font_px: f32, rtl: bool) -> Option<BreakPose> {
    let age = if age.is_finite() { age.max(0.0) } else { BREAK_SECONDS };
    if age >= BREAK_SECONDS {
        return None;
    }
    let h = if font_px.is_finite() { font_px.max(1.0) } else { 32.0 };
    let (degrees, offset, opacity) = if age < CRACK_SECONDS {
        (CRACK_DEGREES * age / CRACK_SECONDS, [0.0, 0.0], 1.0)
    } else if age < DETACH_SECONDS {
        let x = (age - CRACK_SECONDS) / (DETACH_SECONDS - CRACK_SECONDS);
        (CRACK_DEGREES + (HINGE_DEGREES - CRACK_DEGREES) * x * x, [0.0, 0.0], 1.0)
    } else {
        let t = age - DETACH_SECONDS;
        let fade = t / (BREAK_SECONDS - DETACH_SECONDS);
        (HINGE_DEGREES + SPIN_DEGREES * t, [DRIFT * h * t, 0.5 * GRAVITY * h * t * t], 1.0 - fade * fade)
    };
    let sign = if rtl { -1.0 } else { 1.0 };
    Some(BreakPose {
        angle: sign * degrees.to_radians(),
        offset: [sign * offset[0], offset[1]],
        opacity: opacity.clamp(0.0, 1.0),
    })
}

/// A picture drawn at `rect` (`[x, y, width, height]` on the surface), turned by `pose` around
/// `pivot` and moved: the transform from surface pixels back to the picture's texture
/// coordinates (two rows of `[x, y, 1]` factors) and the area the moved picture covers
/// (`[x, y, width, height]`, whole pixels).
#[must_use]
pub fn moved_picture(rect: [f32; 4], pivot: [f32; 2], pose: &BreakPose) -> ([[f32; 3]; 2], [f32; 4]) {
    let (sin, cos) = pose.angle.sin_cos();
    let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
    // Forward: p' = R(angle) (p - pivot) + pivot + offset; backward with R(-angle).
    let moved = [pivot[0] + pose.offset[0], pivot[1] + pose.offset[1]];
    let back = [
        [cos / w, sin / w, (pivot[0] - rect[0] - cos * moved[0] - sin * moved[1]) / w],
        [-sin / h, cos / h, (pivot[1] - rect[1] + sin * moved[0] - cos * moved[1]) / h],
    ];
    let corners = [[rect[0], rect[1]], [rect[0] + w, rect[1]], [rect[0], rect[1] + h], [rect[0] + w, rect[1] + h]];
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for [x, y] in corners {
        let (dx, dy) = (x - pivot[0], y - pivot[1]);
        let (px, py) = (cos * dx - sin * dy + moved[0], sin * dx + cos * dy + moved[1]);
        (x0, y0, x1, y1) = (x0.min(px), y0.min(py), x1.max(px), y1.max(py));
    }
    let (x0, y0) = (x0.floor(), y0.floor());
    (back, [x0, y0, x1.ceil() - x0, y1.ceil() - y0])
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
            over: false,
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
    fn the_last_word_breaks_off_once_it_was_sung() {
        let w = WallpaperWidget { last_word: LastWord::BreakOff, ..lyrics() };
        let sung = LyricsInfo { sung: "Hello there world".into(), ..info(READY) };
        let shown = shown_text(Some(&sung), &w).unwrap();
        assert!(!shown.broken && shown.visible == shown.text.len(), "sung, but not over yet");
        let over = LyricsInfo { sung: "Hello there world".into(), over: true, ..info(READY) };
        let line = shown_text(Some(&over), &w).unwrap();
        assert_eq!(
            (line.text.as_str(), &line.text[..line.visible], line.broken),
            ("Hello there world", "Hello there ", true)
        );
        let piece = broken_piece(&line, 7).unwrap();
        assert_eq!((piece.text.as_str(), &piece.text[piece.from..piece.visible]), ("Hello there world", "world"));
        assert!(piece.is_piece() && !line.is_piece() && !piece.is_blank() && !line.is_blank());
        assert_eq!((piece.piece, line.piece), (7, 0));
        assert_eq!(broken_piece(&shown, 1), None, "no piece of a whole line");
        // The same with `reveal = "line"`.
        let whole = WallpaperWidget { reveal: LyricsReveal::Line, ..w.clone() };
        assert_eq!(shown_text(Some(&over), &whole).unwrap(), line);
        // It stays by default; a line of one word stays whole; music breaks and artist and title
        // never break.
        assert!(!shown_text(Some(&over), &lyrics()).unwrap().broken);
        let one = LyricsInfo { sung: "Yeah".into(), line: " Yeah ".into(), over: true, ..info(READY) };
        let shown = shown_text(Some(&one), &w).unwrap();
        assert!(!shown.broken && broken_piece(&shown, 1).is_none());
        let music = LyricsStatus::Ready { source: LyricsSource::File, estimated: true, music: true };
        for status in [music, LyricsStatus::Missing] {
            let shown = shown_text(Some(&LyricsInfo { over: true, ..info(status) }), &w).unwrap();
            assert!(!shown.broken, "{status:?}");
        }
        assert_eq!(
            (last_word_start("a b"), last_word_start("word"), last_word_start("x  y")),
            (Some(2), None, Some(3))
        );
    }

    #[test]
    fn a_broken_word_tips_over_and_falls_away() {
        let start = break_pose(0.0, 40.0, false).unwrap();
        assert_eq!((start.angle, start.offset, start.opacity), (0.0, [0.0, 0.0], 1.0));
        // It tips clockwise around the corner where it joined the line, in place, faster and faster.
        let (a, b) = (break_pose(0.2, 40.0, false).unwrap(), break_pose(0.4, 40.0, false).unwrap());
        assert!(0.0 < a.angle && a.angle < b.angle && b.angle < 20f32.to_radians(), "{a:?} {b:?}");
        assert_eq!((a.offset, b.offset, b.opacity), ([0.0, 0.0], [0.0, 0.0], 1.0));
        // Coming loose does not jerk it.
        let (held, loose) =
            (break_pose(DETACH_SECONDS - 1e-4, 40.0, false).unwrap(), break_pose(DETACH_SECONDS, 40.0, false).unwrap());
        assert!((held.angle - loose.angle).abs() < 1e-3 && loose.offset == [0.0, 0.0] && loose.opacity == 1.0);
        // Then it falls, drifts away from the line, turns on and fades out.
        let late = break_pose(1.0, 40.0, false).unwrap();
        assert!(late.offset[1] > 40.0 && late.offset[0] > 0.0 && late.angle > b.angle, "{late:?}");
        assert!(late.opacity > 0.0 && late.opacity < 0.6, "{late:?}");
        // Twice the font size, twice the distance; right-to-left text tips the other way.
        let big = break_pose(1.0, 80.0, false).unwrap();
        assert!((big.offset[1] - 2.0 * late.offset[1]).abs() < 1e-3 && big.angle == late.angle);
        let rtl = break_pose(1.0, 40.0, true).unwrap();
        assert_eq!(
            (rtl.angle, rtl.offset, rtl.opacity),
            (-late.angle, [-late.offset[0], late.offset[1]], late.opacity)
        );
        // Gone after BREAK_SECONDS; broken input does not fail.
        assert_eq!((break_pose(BREAK_SECONDS, 40.0, false), break_pose(f32::NAN, 40.0, false)), (None, None));
        assert_eq!(break_pose(-1.0, f32::NAN, false), Some(start));
    }

    #[test]
    fn moved_pictures_map_back_to_their_texture() {
        let close =
            |a: [f32; 2], b: [f32; 2]| assert!((a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4, "{a:?} {b:?}");
        let back = |m: [[f32; 3]; 2], p: [f32; 2]| {
            [m[0][0] * p[0] + m[0][1] * p[1] + m[0][2], m[1][0] * p[0] + m[1][1] * p[1] + m[1][2]]
        };
        let rect = [100.0, 50.0, 80.0, 40.0];
        let pivot = [100.0, 90.0];
        // In place: the picture's own rectangle, sampled one to one.
        let still = BreakPose { angle: 0.0, offset: [0.0, 0.0], opacity: 1.0 };
        let (m, area) = moved_picture(rect, pivot, &still);
        assert_eq!(area, rect);
        close(back(m, [100.0, 50.0]), [0.0, 0.0]);
        close(back(m, [180.0, 90.0]), [1.0, 1.0]);
        // A quarter turn clockwise around the bottom-left corner: the top-right corner lands at
        // (140, 170), the top-left one at (140, 90), and moving adds to both.
        let turned = BreakPose { angle: std::f32::consts::FRAC_PI_2, offset: [0.0, 0.0], opacity: 1.0 };
        let (m, area) = moved_picture(rect, pivot, &turned);
        close(back(m, [140.0, 170.0]), [1.0, 0.0]);
        close(back(m, [140.0, 90.0]), [0.0, 0.0]);
        close(back(m, [100.0, 90.0]), [0.0, 1.0]);
        assert_eq!(area, [100.0, 90.0, 40.0, 80.0]);
        let fallen = BreakPose { offset: [5.0, 30.0], ..turned };
        let (m, area) = moved_picture(rect, pivot, &fallen);
        close(back(m, [145.0, 200.0]), [1.0, 0.0]);
        assert_eq!(area, [105.0, 120.0, 40.0, 80.0]);
    }

    #[test]
    fn pieces_are_cut_out_of_their_picture() {
        // The box of the word with 3 px around it, within a 100 × 40 picture.
        assert_eq!(piece_crop([100, 40], [60.2, 5.0, 90.0, 30.5], 3.0), Some([57, 2, 36, 32]));
        assert_eq!(piece_crop([100, 40], [80.0, 5.0, 99.0, 39.0], 6.0), Some([74, 0, 26, 40]), "within the picture");
        assert_eq!(piece_crop([100, 40], [120.0, 5.0, 130.0, 10.0], 3.0), None, "outside");
        assert_eq!(piece_crop([100, 40], [f32::NAN, 0.0, 1.0, 1.0], 3.0), None);
        // A 4 × 2 picture with numbered pixels: the middle 2 × 1 and a crop beyond its edge.
        let rgba: Vec<u8> = (0..8u8).flat_map(|i| [i, i, i, 255]).collect();
        assert_eq!(crop_rgba(&rgba, 4, [1, 1, 2, 1]), [5, 5, 5, 255, 6, 6, 6, 255]);
        assert_eq!(crop_rgba(&rgba, 4, [3, 1, 1, 2]), [7, 7, 7, 255, 0, 0, 0, 0]);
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

//! Review tests of phase 9, attempt 11 (addendum: the last word of a lyrics line breaks off).
//!
//! What they check:
//! - `lrc::show` / `Line::end_ms`: whether a line is ever "over" (its last word breaks off)
//!   before the next line starts, for estimated word times, enhanced LRC with an end stamp
//!   before the next line, and the two cases where it never is (P9v11-N1).
//! - `Widgets::piece_age` with the same line twice in a row (P9v11-N2).
//! - WARP: a piece turned by an arbitrary angle around a fractional pivot lands where the
//!   forward transform puts it (ink centroid), also when its area reaches beyond the target.
//!
//! Wired in temporarily via `#[path]` from `crates/fx/src/win/mod.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp
)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::widget::{LastWord, WallpaperWidget, WidgetKind};
use tessera_lyrics::lrc::{self, Shown};
use tessera_lyrics::{LyricsInfo, LyricsQuery, LyricsSource, LyricsStatus};

use crate::audio::AudioFrame;
use crate::lyrics::{BreakPose, ShownText, TextRequest, moved_picture, query_of};
use crate::widgets::{WidgetPlan, Widgets};
use crate::win::bench::temp_cache;
use crate::win::gpu::Gpu;
use crate::win::text::TextRasterizer;

/// The positions (ms, 1 ms steps) at which line `index` is shown and over, before `until`.
fn over_window(text: &str, index: usize, until: u64) -> usize {
    let l = lrc::parse(text).unwrap();
    let end = l.lines[index].end_ms;
    (l.lines[index].start_ms..until)
        .filter(|&pos| matches!(lrc::show(&l, pos).0, Shown::Line { index: i, .. } if i == index) && pos >= end)
        .count()
}

/// Estimated word times always leave a moment in which the line is over before the next one.
#[test]
fn estimated_lines_are_over_before_the_next_line() {
    for gap_ms in [700u64, 1_000, 2_000, 5_000, 20_000] {
        for words in ["one two", "a much longer line with quite a few syllables in it", "x y"] {
            let next = 10_000 + gap_ms;
            let text = format!(
                "[00:10.00]{words}\n[{:02}:{:02}.{:02}]next line here\n",
                next / 60_000,
                next / 1_000 % 60,
                next % 1_000 / 10
            );
            let window = over_window(&text, 0, next);
            assert!(window >= 60, "{gap_ms} ms, {words:?}: over for {window} ms only");
        }
    }
    // The last line, too.
    assert!(over_window("[00:10.00]one two three\n", 0, 30_000) > 1_000);
}

/// Enhanced LRC: with an end stamp before the next line the line is over in between.
#[test]
fn enhanced_lines_with_an_early_end_stamp_are_over() {
    let text = "[00:10.00]<00:10.00>one <00:10.50>two <00:11.00>\n[00:12.00]<00:12.00>three four\n";
    assert_eq!(over_window(text, 0, 12_000), 1_000);
}

/// P9v11-N1 (evidence): enhanced LRC without an end stamp whose next line starts less than
/// `MIN_SUNG_MS` after the last word, and an end stamp that equals the next line's start (common
/// in files that stamp every line's end with the next start): the line is never over, so its
/// last word never breaks off.
#[test]
fn enhanced_lines_ending_at_the_next_line_are_never_over() {
    let no_end = "[00:10.00]<00:10.00>one <00:10.50>two\n[00:10.90]<00:10.90>three four\n";
    assert_eq!(over_window(no_end, 0, 10_900), 0, "no end stamp, next line 400 ms after the last word");
    let end_at_next = "[00:10.00]<00:10.00>one <00:10.50>two <00:11.00>\n[00:11.00]<00:11.00>three four\n";
    assert_eq!(over_window(end_at_next, 0, 11_000), 0, "end stamp = next line start");
}

fn info(line: &str, sung: &str, over: bool) -> Option<LyricsInfo> {
    Some(LyricsInfo {
        title: "Song".into(),
        artist: "Band".into(),
        album: String::new(),
        playing: true,
        status: LyricsStatus::Ready { source: LyricsSource::Cache, estimated: false, music: false },
        sung: sung.into(),
        line: line.into(),
        over,
        next: String::new(),
    })
}

/// P9v11-N2 (evidence): the same line twice within `BREAK_SECONDS` (a repeated chorus line)
/// gives two pieces with equal `ShownText`; `piece_age` finds the first for both, so the younger
/// one is drawn at the older one's pose (on top of it) until that one is gone, then jumps back.
#[test]
fn a_repeated_line_gives_two_pieces_with_one_age() {
    let w = WallpaperWidget { kind: WidgetKind::Lyrics, last_word: LastWord::BreakOff, ..WallpaperWidget::default() };
    let q: LyricsQuery = query_of(&w);
    let plan = WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, 1920.0, 1080.0], scale: 1.0, widget: Arc::new(w) };
    let mut widgets = Widgets::default();
    widgets.sync(&[plan]);
    let mut infos = HashMap::new();
    let mut now = Instant::now();
    let mut step = |widgets: &mut Widgets, seconds: f32| {
        let frames = (seconds / 0.016).round() as u32;
        for _ in 0..frames {
            now += Duration::from_millis(16);
            widgets.update(now, &AudioFrame::default());
        }
    };
    let line = "go go go";
    for _ in 0..2 {
        infos.insert(q.clone(), info(line, "go ", false));
        widgets.set_lyrics(&infos);
        infos.insert(q.clone(), info(line, line, false));
        widgets.set_lyrics(&infos);
        infos.insert(q.clone(), info(line, line, true));
        widgets.set_lyrics(&infos);
        step(&mut widgets, 0.5);
    }
    let pieces: Vec<ShownText> = widgets.pieces().map(|(_, t)| t.clone()).collect();
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0], pieces[1], "both pieces are the same ShownText");
    // The younger piece fell for 0.5 s, the older one for 1.0 s; both are looked up as the older.
    let age = widgets.piece_age(&pieces[1]).unwrap();
    assert!((age - 1.0).abs() < 0.05, "{age}");
}

/// WARP: a piece turned by 30 degrees around a fractional pivot and moved lands where the forward
/// transform puts it (the centroid of its ink within a pixel), at the given opacity; an area
/// partly beyond the target's edges draws without error and only within the target.
#[test]
fn a_turned_piece_lands_where_the_pose_puts_it_on_warp() {
    let (cache, dir) = temp_cache("review-p9a11");
    let gpu = Gpu::warp(&cache).unwrap();
    let (width, height) = (400u32, 300u32);
    let target = gpu.render_texture(width, height).unwrap();
    let w = WallpaperWidget {
        kind: WidgetKind::Lyrics,
        position: Some([0.5, 0.3]),
        font_size: 40.0,
        shadow: false,
        ..WallpaperWidget::default()
    };
    let plan =
        WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, width as f32, height as f32], scale: 1.0, widget: Arc::new(w) };
    let text = ShownText::whole("Word".into(), false);
    let image = TextRasterizer::new().unwrap().render(&TextRequest::of(&plan, &text)).unwrap().unwrap();
    let picture = gpu.text_texture(image.width, image.height, &image.rgba).unwrap();
    let rect = [image.at[0], image.at[1], image.width as f32, image.height as f32];
    let pivot = [rect[0] + 3.3, rect[1] + rect[3] - 7.6];
    let draw = |pose: Option<BreakPose>| {
        gpu.clear(&target.rtv, [0.0, 0.0, 0.0, 1.0]);
        match pose {
            None => gpu.draw_text(&target.rtv, &picture, rect).unwrap(),
            Some(pose) => {
                let (transform, area) = moved_picture(rect, pivot, &pose);
                gpu.draw_text_moved(&target.rtv, &picture, transform, area, pose.opacity).unwrap();
            }
        }
        gpu.read_pixels(&target).unwrap()
    };
    // Centroid of the brightness (pixel centres) and its sum.
    let centroid = |pixels: &[u8]| {
        let (mut sx, mut sy, mut s) = (0.0f64, 0.0f64, 0.0f64);
        for y in 0..height {
            for x in 0..width {
                let v = f64::from(pixels[((y * width + x) * 4) as usize]);
                sx += v * (f64::from(x) + 0.5);
                sy += v * (f64::from(y) + 0.5);
                s += v;
            }
        }
        ([(sx / s) as f32, (sy / s) as f32], s)
    };
    let (c, ink) = centroid(&draw(None));
    let pose = BreakPose { angle: 30f32.to_radians(), offset: [12.5, 40.25], opacity: 0.5 };
    let (moved, moved_ink) = centroid(&draw(Some(pose)));
    let (sin, cos) = pose.angle.sin_cos();
    let (dx, dy) = (c[0] - pivot[0], c[1] - pivot[1]);
    let expected = [cos * dx - sin * dy + pivot[0] + pose.offset[0], sin * dx + cos * dy + pivot[1] + pose.offset[1]];
    assert!(
        (moved[0] - expected[0]).abs() < 1.0 && (moved[1] - expected[1]).abs() < 1.0,
        "{moved:?} vs {expected:?}"
    );
    let ratio = moved_ink / ink;
    assert!((0.45..0.55).contains(&ratio), "opacity: {ratio}");
    // Fallen far: below the bottom and partly left of the target.
    let gone = BreakPose { angle: -1.2, offset: [-rect[0] - 30.0, height as f32 - rect[1] - 20.0], opacity: 1.0 };
    let pixels = draw(Some(gone));
    let (_, area) = moved_picture(rect, pivot, &gone);
    assert!(area[0] < 0.0 && area[1] + area[3] > height as f32, "{area:?}");
    let (_, left) = centroid(&pixels);
    assert!(left.is_nan() || left < ink, "at most what was drawn in place");
    let _ = std::fs::remove_dir_all(dir);
}

/// P9v11-N3 (evidence): a single right-to-left word at the end of a left-to-right line ("Hello
/// שלום") sits at the line's right end and joined the line at its left, but its run is
/// right-to-left, so the pivot is put at its right edge (away from the line) and it tips the
/// other way.
#[test]
fn a_hebrew_word_after_latin_text_pivots_away_from_the_line() {
    let r = TextRasterizer::new().unwrap();
    let w = WallpaperWidget { kind: WidgetKind::Lyrics, shadow: false, ..WallpaperWidget::default() };
    let plan = WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, 1920.0, 1080.0], scale: 1.0, widget: Arc::new(w) };
    let line = "Hello \u{05e9}\u{05dc}\u{05d5}\u{05dd}";
    let start = crate::lyrics::last_word_start(line).unwrap();
    let rest = r.render(&TextRequest::of(&plan, &ShownText::prefix(line.into(), start))).unwrap().unwrap();
    let piece_text = ShownText { from: start, ..ShownText::whole(line.into(), false) };
    let piece = r.render(&TextRequest::of(&plan, &piece_text)).unwrap().unwrap();
    let pivot = piece.pivot.unwrap();
    // The rest of the line lies left of the word ...
    assert!(rest.at[0] < piece.at[0], "{:?} {:?}", rest.at, piece.at);
    // ... but the pivot is at the word's right half, and it tips as right-to-left text.
    assert!(pivot.rtl && pivot.point[0] > piece.at[0] + piece.width as f32 / 2.0, "{pivot:?} {piece:?}");
}

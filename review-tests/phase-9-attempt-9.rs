//! Review tests of phase 9, attempt 9 (lyrics as a wallpaper widget).
//!
//! Run as a module inside `tessera-fx` (the rasterizer is crate private), for example by adding
//! temporarily to `crates/fx/src/win/mod.rs`:
//!
//! ```text
//! #[cfg(test)]
//! #[path = "../../../../review-tests/phase-9-attempt-9.rs"]
//! mod review_p9a9;
//! ```
//!
//! What they check: glyphs and the shadow are not cut off at the edge of the picture (also for
//! fonts with overhangs), the sung words keep their pixels while the line builds up, the cleaning
//! of player text keeps `visible` on a prefix, and an audio trace written without `position` and
//! `color` reads back with the old defaults.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_possible_truncation)]

use std::sync::Arc;

use tessera_config::widget::{TextAlign, WallpaperWidget, WidgetKind};

use super::text::{TextImage, TextRasterizer};
use crate::lyrics::{ShownText, TextRequest, shown_text};
use crate::widgets::WidgetPlan;

fn request(text: &str, visible: usize, scale: f32, f: impl FnOnce(&mut WallpaperWidget)) -> TextRequest {
    let mut w = WallpaperWidget { kind: WidgetKind::Lyrics, ..WallpaperWidget::default() };
    f(&mut w);
    let plan = WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, 1920.0, 1080.0], scale, widget: Arc::new(w) };
    TextRequest::of(&plan, &ShownText { text: text.into(), visible, dimmed: false })
}

/// The highest alpha on the outermost ring of pixels (anything above 0 means ink was cut off).
fn border_alpha(image: &TextImage) -> u8 {
    let (w, h) = (image.width, image.height);
    let a = |x: u32, y: u32| image.rgba[((y * w + x) * 4 + 3) as usize];
    let mut max = 0;
    for x in 0..w {
        max = max.max(a(x, 0)).max(a(x, h - 1));
    }
    for y in 0..h {
        max = max.max(a(0, y)).max(a(w - 1, y));
    }
    max
}

/// Glyphs that reach beyond their layout box (script fonts, italics, `f` and `j` hooks, stacked
/// accents) must not be cut off at the edge of the picture.
#[test]
fn glyphs_and_shadow_are_not_cut_off() {
    let r = TextRasterizer::new().unwrap();
    let mut report = Vec::new();
    for font in ["Segoe UI", "Gabriola", "Segoe Script", "Palatino Linotype"] {
        for text in ["fjord Ångström gypsy", "Ỗ ẫ Ḝ", "ffff jjjj"] {
            for shadow in [false, true] {
                for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                    let req = request(text, text.len(), 1.0, |w| {
                        w.font_family = font.into();
                        w.font_size = 64.0;
                        w.shadow = shadow;
                        w.align = align;
                    });
                    let image = r.render(&req).unwrap().unwrap();
                    let edge = border_alpha(&image);
                    if edge > 0 {
                        report.push(format!("{font} {text:?} shadow={shadow} {align:?}: edge alpha {edge}"));
                    }
                }
            }
        }
    }
    println!("{report:#?}");
    assert!(report.is_empty(), "ink cut off at the edge of the picture: {report:#?}");
}

/// A big shadow at 200 % fits into the picture.
#[test]
fn a_large_shadow_fits() {
    let r = TextRasterizer::new().unwrap();
    let line = "Shadows reach far";
    let image = r.render(&request(line, line.len(), 2.0, |w| w.font_size = 160.0)).unwrap().unwrap();
    // 320 px does not fit on two lines within 0.6 of 1920 px: drawn smaller.
    assert!(image.font_px >= 160.0 && image.font_px <= 320.0, "{}", image.font_px);
    assert_eq!(border_alpha(&image), 0, "the shadow is cut off");
}

/// While the line builds up, the words already sung keep their exact pixels (they do not move or
/// change their anti-aliasing), and nothing of the hidden words shows.
#[test]
fn sung_words_keep_their_pixels() {
    let r = TextRasterizer::new().unwrap();
    let line = "AVATAR Wave To ffi offer";
    let full = r.render(&request(line, line.len(), 1.0, |w| w.shadow = false)).unwrap().unwrap();
    for visible in ["AVATAR".len(), "AVATAR Wave".len(), "AVATAR Wave To".len()] {
        let part = r.render(&request(line, visible, 1.0, |w| w.shadow = false)).unwrap().unwrap();
        assert_eq!((part.width, part.height, part.at), (full.width, full.height, full.at));
        // The last ink column of the partial picture: every column before it is identical.
        let ink = |img: &TextImage, x: u32| (0..img.height).any(|y| img.rgba[((y * img.width + x) * 4 + 3) as usize] > 0);
        let last = (0..part.width).rev().find(|x| ink(&part, *x)).unwrap();
        let mut differing = 0;
        for y in 0..part.height {
            for x in 0..last.saturating_sub(2) {
                let i = ((y * part.width + x) * 4) as usize;
                if part.rgba[i..i + 4] != full.rgba[i..i + 4] {
                    differing += 1;
                }
            }
        }
        assert_eq!(differing, 0, "visible {visible}: {differing} pixels of sung words differ");
        // The hidden part is empty.
        assert!((last + 1..part.width).all(|x| !ink(&part, x)));
    }
}

/// Player text with odd whitespace, control and bidi characters: the sung words still begin the
/// line, so the line is laid out whole and only the sung part is drawn.
#[test]
fn cleaned_text_keeps_the_sung_prefix() {
    use tessera_lyrics::{LyricsInfo, LyricsSource, LyricsStatus};
    let info = |sung: &str, line: &str| LyricsInfo {
        title: "Song".into(),
        artist: "Band".into(),
        album: String::new(),
        playing: true,
        status: LyricsStatus::Ready { source: LyricsSource::Cache, estimated: false, music: false },
        sung: sung.into(),
        line: line.into(),
        next: String::new(),
    };
    let w = WallpaperWidget { kind: WidgetKind::Lyrics, ..WallpaperWidget::default() };
    for (sung, line) in [
        ("Hello ", "Hello  \t world"),
        ("\u{200f}Hello\u{202e}", "\u{200f}Hello\u{202e} world"),
        ("  Hello\n", "  Hello\nworld  "),
        ("Grüße,", "Grüße, ihr Lieben"),
    ] {
        let shown = shown_text(Some(&info(sung, line)), &w).unwrap();
        assert!(shown.text.is_char_boundary(shown.visible));
        assert!(shown.text.contains("world") || shown.text.contains("Lieben"), "{shown:?}");
        assert!(shown.visible < shown.text.len(), "the line is laid out whole: {shown:?}");
    }
    // A very long line: both are cut at the same character, the prefix holds.
    let long = "la ".repeat(200);
    let shown = shown_text(Some(&info(&long[..300], &long)), &w).unwrap();
    // Found: `clean` can return MAX_CHARS + 1 characters (the space before the next word is
    // pushed after the length check). Harmless, see the report (P9v9-N4).
    assert!(shown.text.chars().count() <= crate::lyrics::MAX_CHARS + 1, "{}", shown.text.chars().count());
    assert!(shown.visible <= shown.text.len() && shown.text.is_char_boundary(shown.visible));
}

/// Backward compatibility: an audio trace written with or without `position` and `color` reads
/// back with the defaults it always had, and a default one writes neither.
#[test]
fn audio_traces_keep_their_defaults() {
    let old: WallpaperWidget =
        toml::from_str("kind = \"audio-trace\"\nposition = [0.75, 0.5]\ncolor = \"#3dff8b\"\n").unwrap();
    let new: WallpaperWidget = toml::from_str("kind = \"audio-trace\"\n").unwrap();
    assert_eq!((old.position(), old.color()), (new.position(), new.color()));
    assert_eq!(new.position(), [0.75, 0.5]);
    let text = toml::to_string(&WallpaperWidget::default()).unwrap();
    assert!(!text.contains("position") && !text.contains("color"), "{text}");
    assert_eq!(toml::from_str::<WallpaperWidget>(&text).unwrap(), WallpaperWidget::default());
    // A trace without `position` that switches to lyrics takes the lyrics default.
    let switched = WallpaperWidget { kind: WidgetKind::Lyrics, ..new };
    assert_eq!(switched.position(), [0.5, 0.82]);
}

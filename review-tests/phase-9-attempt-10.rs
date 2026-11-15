//! Review tests of phase 9, attempt 10 (re-review of P9v9-N1 to N5).
//!
//! Run as a module inside `tessera-fx` (the rasterizer is crate private), for example by adding
//! temporarily to `crates/fx/src/win/mod.rs`:
//!
//! ```text
//! #[cfg(test)]
//! #[path = "../../../../review-tests/phase-9-attempt-10.rs"]
//! mod review_p9a10;
//! ```
//!
//! What they check: no font is cut off at the edge of its picture at any size, DPI scale,
//! alignment or with the shadow (P9v9-N1); the text block still lies exactly where `place` puts
//! it, measured against the ink DirectWrite reports (independent layout in the test); `clean`
//! never exceeds `MAX_CHARS` and keeps a prefix of the normalized text (P9v9-N4).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::sync::Arc;

use tessera_config::widget::{TextAlign, WallpaperWidget, WidgetKind};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_OVERHANG_METRICS, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory,
    IDWriteFactory,
};
use windows::core::{PCWSTR, w};

use super::text::{TextImage, TextRasterizer};
use crate::lyrics::{MAX_CHARS, ShownText, TextRequest, clean, place};
use crate::widgets::WidgetPlan;

const FONTS: [&str; 4] = ["Segoe UI", "Gabriola", "Segoe Script", "Palatino Linotype"];
const ALIGNS: [TextAlign; 3] = [TextAlign::Left, TextAlign::Center, TextAlign::Right];

fn request(text: &str, scale: f32, f: impl FnOnce(&mut WallpaperWidget)) -> TextRequest {
    let mut w = WallpaperWidget { kind: WidgetKind::Lyrics, ..WallpaperWidget::default() };
    f(&mut w);
    // A monitor that does not start at the surface's origin (span mode).
    let plan = WidgetPlan { index: 0, monitor: 0, area: [1920.0, 0.0, 2560.0, 1440.0], scale, widget: Arc::new(w) };
    TextRequest::of(&plan, &ShownText { text: text.into(), visible: text.len(), dimmed: false })
}

fn alpha(image: &TextImage, x: u32, y: u32) -> u8 {
    image.rgba[((y * image.width + x) * 4 + 3) as usize]
}

/// The highest alpha on the outermost ring of pixels.
fn border_alpha(image: &TextImage) -> u8 {
    let (w, h) = (image.width, image.height);
    let mut max = 0;
    for x in 0..w {
        max = max.max(alpha(image, x, 0)).max(alpha(image, x, h - 1));
    }
    for y in 0..h {
        max = max.max(alpha(image, 0, y)).max(alpha(image, w - 1, y));
    }
    max
}

/// The pixels with any ink, `[x0, y0, x1, y1]` (exclusive end), in picture coordinates.
fn ink_box(image: &TextImage) -> [u32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..image.height {
        for x in 0..image.width {
            if alpha(image, x, y) > 0 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    [x0, y0, x1, y1]
}

/// An independent DirectWrite layout with the rasterizer's parameters.
fn metrics(text: &str, font: &str, size: f32, max_width: f32, align: TextAlign) -> (DWRITE_TEXT_METRICS, DWRITE_OVERHANG_METRICS) {
    let text: Vec<u16> = text.encode_utf16().collect();
    let family: Vec<u16> = font.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: test code; NUL-terminated strings outlive the calls.
    unsafe {
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let format = dwrite
            .CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
            .unwrap();
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).unwrap();
        format
            .SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })
            .unwrap();
        let layout = dwrite.CreateTextLayout(&text, &format, max_width, 8192.0).unwrap();
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&raw mut m).unwrap();
        (m, layout.GetOverhangMetrics().unwrap())
    }
}

/// P9v9-N1: no font, size, DPI scale or alignment cuts off glyphs or the shadow.
#[test]
fn nothing_is_cut_off_at_any_size_or_scale() {
    let r = TextRasterizer::new().unwrap();
    let text = "fjord Ångström ffj Ỗ gypsy";
    let mut report = Vec::new();
    let mut renders = 0;
    for font in FONTS {
        for size in [14.0, 40.0, 96.0] {
            for scale in [1.0, 1.75] {
                for align in ALIGNS {
                    for shadow in [false, true] {
                        let req = request(text, scale, |w| {
                            w.font_family = font.into();
                            w.font_size = size;
                            w.shadow = shadow;
                            w.align = align;
                        });
                        let image = r.render(&req).unwrap().unwrap();
                        renders += 1;
                        let edge = border_alpha(&image);
                        if edge > 0 {
                            report.push(format!("{font} {size}px x{scale} {align:?} shadow={shadow}: edge alpha {edge}"));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(renders, 144);
    assert!(report.is_empty(), "ink cut off: {report:#?}");
}

/// A wrapped two-line script text, centred and with the shadow, at 200 %.
#[test]
fn wrapped_script_text_is_not_cut_off() {
    let r = TextRasterizer::new().unwrap();
    let text = "Gently flowing fjords and jagged ridges, my joyful journey through the quiet hills of Fjordland";
    for font in ["Gabriola", "Segoe Script"] {
        let image = r
            .render(&request(text, 2.0, |w| {
                w.font_family = font.into();
                w.font_size = 72.0;
            }))
            .unwrap()
            .unwrap();
        assert!(image.lines >= 2, "{font}: {} lines", image.lines);
        assert_eq!(border_alpha(&image), 0, "{font}");
    }
}

/// The placement stays exact: the ink on the surface lies where DirectWrite says it lies
/// relative to the block that `place` positions (within anti-aliasing and vertical hinting,
/// 2 px; measured: at most 0.7 px horizontally, 1.6 px at the bottom of Segoe UI at 150 %).
#[test]
fn the_block_stays_where_place_puts_it() {
    let r = TextRasterizer::new().unwrap();
    let text = "fjord Ångström gypsy";
    let mut report = Vec::new();
    for font in FONTS {
        for scale in [1.0, 1.5, 2.0] {
            for align in ALIGNS {
                let req = request(text, scale, |w| {
                    w.font_family = font.into();
                    w.font_size = 48.0;
                    w.shadow = false;
                    w.align = align;
                });
                let image = r.render(&req).unwrap().unwrap();
                let max_width = req.layout.max_width.min(4096.0);
                let (m, ov) = metrics(text, font, image.font_px, max_width, align);
                let block = [m.width.max(1.0).ceil(), m.height.max(1.0).ceil()];
                let corner = place(&req.layout, block, req.area);
                // DirectWrite's ink box, moved so that the block starts at `corner`.
                let expected = [
                    corner[0] + (-ov.left - m.left),
                    corner[1] + (-ov.top - m.top),
                    corner[0] + (max_width + ov.right - m.left),
                    corner[1] + (8192.0 + ov.bottom - m.top),
                ];
                let ink = ink_box(&image);
                let measured = [
                    image.at[0] + ink[0] as f32,
                    image.at[1] + ink[1] as f32,
                    image.at[0] + ink[2] as f32,
                    image.at[1] + ink[3] as f32,
                ];
                let off = (0..4).map(|i| (measured[i] - expected[i]).abs()).fold(0.0_f32, f32::max);
                if off > 2.0 {
                    report.push(format!("{font} x{scale} {align:?}: ink {measured:?}, expected {expected:?}"));
                }
            }
        }
    }
    assert!(report.is_empty(), "misplaced: {report:#?}");
}

/// P9v9-N4: `clean` stays within `MAX_CHARS` around the limit and keeps a prefix of the
/// normalized text, without a trailing space.
#[test]
fn clean_respects_the_limit_near_the_boundary() {
    for word in 1..=6 {
        for gap in [" ", "  ", "\t \n"] {
            for lead in 0..=3 {
                let raw = format!("{}{}", "y".repeat(lead), format!("{}{gap}", "x".repeat(word)).repeat(400));
                let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let out = clean(&raw);
                let n = out.chars().count();
                assert!(n <= MAX_CHARS, "{word}/{lead}: {n}");
                assert!(n + 1 >= MAX_CHARS, "{word}/{lead}: cut too early ({n})");
                assert!(normalized.starts_with(&out) && !out.ends_with(' '), "{word}/{lead}");
            }
        }
    }
}

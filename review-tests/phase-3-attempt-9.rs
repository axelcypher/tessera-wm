// Review phase 3, attempt 9: the redesigned stackbar renderer (`win/stackbar_paint.rs`,
// Direct2D/DirectWrite into a 32 bit DIB for `UpdateLayeredWindow`).
//
// Everything is drawn offscreen; no window is created.
//
// Use: add
//     #[cfg(test)]
//     #[path = "../../../../review-tests/phase-3-attempt-9.rs"]
//     mod review_p3v9;
// at the end of `crates/daemon/src/win/stackbar_paint.rs`, then
//     cargo +1.97.0 test -p tessera-daemon --release --lib review_p3v9 -- --test-threads=1 --nocapture
// (one thread: the GDI/USER object counts are per process).
//
// `finding_*` tests are green on `263ed9e` and document a finding of the report.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use tessera_core::{StackbarTab, WindowId};
use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};

use super::*;
use crate::stackbar::{premultiply, tab_parts};

fn bar(titles: &[&str], focused: usize, active: bool) -> Stackbar {
    Stackbar {
        rect: tessera_core::Rect::new(0, 0, 900, 28),
        tabs: titles
            .iter()
            .enumerate()
            .map(|(i, t)| StackbarTab { window: WindowId(i as u64 + 1), title: (*t).to_owned() })
            .collect(),
        focused,
        active,
    }
}

fn gui_objects() -> (u32, u32) {
    // SAFETY: pseudo handle of the own process.
    unsafe {
        let p = GetCurrentProcess();
        (GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS))
    }
}

/// Columns of the text area of tab `i` that hold ink (alpha above the background's).
fn ink_columns(p: &Painter, span: TabSpan, height: i32, background_alpha: u8) -> Vec<i32> {
    let area = tab_parts(span, height, 96, false).text.unwrap();
    (area.x..area.x + area.width)
        .filter(|&x| (0..height).any(|y| p.pixel(x, y).unwrap()[3] > background_alpha.saturating_add(8)))
        .collect()
}

#[test]
fn review_p3v9_gdi_and_user_objects_stay_constant_over_many_paints() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings { show_icons: true, ..StackbarSettings::default() };
    let icon = IconImage { size: 24, pixels: vec![200; 24 * 24 * 4] };
    let icons = [Some(&icon), None, Some(&icon)];
    // Warm up: font, target, the largest canvas.
    p.paint(&bar(&["a", "b", "c"], 0, true), 3840, 56, 192, &s, &icons).unwrap();
    p.paint(&bar(&["a", "b", "c"], 0, true), 900, 28, 96, &s, &icons).unwrap();
    let before = gui_objects();
    for i in 0..1500u32 {
        let dpi = [96, 120, 144, 192][(i % 4) as usize];
        let width = 300 + (i as i32 * 37) % 3500;
        let height = 28 * dpi as i32 / 96;
        let title = format!("Song {i} - Artist - Player");
        let b = bar(&[&title, "Browser - Tab", "Terminal"], (i % 3) as usize, i % 2 == 0);
        p.paint(&b, width, height, dpi, &s, &icons).unwrap();
    }
    let after = gui_objects();
    println!("GDI/USER objects before {before:?}, after 1500 paints {after:?}");
    assert_eq!(before, after, "no GDI or USER objects leak while painting");
}

#[test]
fn review_p3v9_growing_canvas_keeps_one_dib() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
    p.paint(&bar(&["a"], 0, true), 100, 20, 96, &s, &[]).unwrap();
    let before = gui_objects();
    for w in (200..4000).step_by(50) {
        p.paint(&bar(&["a", "b"], 0, true), w, 28, 96, &s, &[]).unwrap();
    }
    assert_eq!(before, gui_objects(), "every grown canvas replaces the old DC and DIB");
    // Drawing smaller again after growing leaves nothing of the old picture in the used part.
    p.paint(&bar(&["a", "b"], 0, true), 300, 28, 96, &s, &[]).unwrap();
    assert_eq!(p.pixel(299, 14).unwrap()[3], 0xcc, "the second tab ends at the right edge");
}

#[test]
fn review_p3v9_text_alpha_is_kept() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings {
        show_icons: false,
        unfocused_background: Color::TRANSPARENT,
        unfocused_text: Color::rgba(255, 255, 255, 0x80),
        ..StackbarSettings::default()
    };
    let tabs = p.paint(&bar(&["Editor", "Terminal window"], 0, true), 900, 28, 96, &s, &[]).unwrap();
    let area = tab_parts(tabs[1], 28, 96, false).text.unwrap();
    let pixels: Vec<[u8; 4]> =
        (area.x..area.x + area.width).flat_map(|x| (0..28).map(move |y| (x, y))).map(|(x, y)| p.pixel(x, y).unwrap()).collect();
    let max = pixels.iter().map(|px| px[3]).max().unwrap();
    assert!((0x7e..=0x81).contains(&max), "glyph cores carry the text's alpha 0x80, got {max:#x}");
    assert!(pixels.iter().all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]), "premultiplied");
    // Opaque text over the translucent default background: full alpha at the glyph cores.
    let d = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
    let tabs = p.paint(&bar(&["Editor", "Terminal window"], 0, true), 900, 28, 96, &d, &[]).unwrap();
    let area = tab_parts(tabs[1], 28, 96, false).text.unwrap();
    let core = (area.x..area.x + area.width)
        .flat_map(|x| (0..28).map(move |y| (x, y)))
        .map(|(x, y)| p.pixel(x, y).unwrap())
        .filter(|px| px[3] == 255)
        .count();
    assert!(core > 20, "opaque glyph pixels over the 80 % background: {core}");
}

#[test]
fn review_p3v9_both_upper_corners_round_and_square_with_radius_zero() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings { show_icons: false, corner_radius: 6.0, ..StackbarSettings::default() };
    let tabs = p.paint(&bar(&["a", "b"], 0, true), 900, 28, 96, &s, &[]).unwrap();
    for t in &tabs {
        assert_eq!(p.pixel(t.x, 0).unwrap()[3], 0, "upper left corner of {t:?}");
        assert_eq!(p.pixel(t.right() - 1, 0).unwrap()[3], 0, "upper right corner of {t:?}");
        assert!(p.pixel(t.x + t.width / 2, 0).unwrap()[3] > 0, "the top edge between the corners");
        assert!(p.pixel(t.x, 27).unwrap()[3] > 0 && p.pixel(t.right() - 1, 27).unwrap()[3] > 0, "flush bottom");
    }
    let square = StackbarSettings { corner_radius: 0.0, ..s };
    let tabs = p.paint(&bar(&["a", "b"], 0, true), 900, 28, 96, &square, &[]).unwrap();
    assert_eq!(p.pixel(tabs[0].x, 0).unwrap()[3], 255);
    assert_eq!(p.pixel(tabs[1].right() - 1, 0).unwrap(), premultiply(square.unfocused_background));
}

#[test]
fn review_p3v9_long_titles_fill_the_text_area_short_ones_do_not() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
    let long = "A very long window title that never fits into a tab of a stackbar at all";
    let tabs = p.paint(&bar(&["x", long], 0, true), 400, 28, 96, &s, &[]).unwrap();
    let area = tab_parts(tabs[1], 28, 96, false).text.unwrap();
    let ink = ink_columns(&p, tabs[1], 28, 0xcc);
    let last = *ink.last().unwrap();
    assert!(last >= area.x + area.width - 12, "the trimmed title (with its ellipsis) reaches the end: {last}");
    assert!(last < area.x + area.width, "and stays inside the text area");
    let tabs = p.paint(&bar(&["x", "ab"], 0, true), 400, 28, 96, &s, &[]).unwrap();
    let short = ink_columns(&p, tabs[1], 28, 0xcc);
    assert!(*short.last().unwrap() < area.x + 40, "a short title is left aligned");
}

#[test]
fn review_p3v9_the_default_font_is_installed_here() {
    let p = Painter::new().unwrap();
    // Windows 11 (this machine): the configured default must not hit the fallback.
    assert!(p.has_family("Segoe UI Variable Text"));
    assert!(p.has_family(FALLBACK_FAMILY));
    assert!(!p.has_family("No Such Font Family 1234"));
}

/// Relative luminance (WCAG 2) of a straight colour.
fn luminance(c: [f64; 3]) -> f64 {
    let lin = |v: f64| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn over(top: Color, below: [f64; 3]) -> [f64; 3] {
    let a = f64::from(top.a) / 255.0;
    let ch = |v: u8, b: f64| f64::from(v) / 255.0 * a + b * (1.0 - a);
    [ch(top.r, below[0]), ch(top.g, below[1]), ch(top.b, below[2])]
}

fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn review_p3v9_default_text_contrast_over_light_and_dark_content() {
    let s = StackbarSettings::default();
    for (name, below) in [("white", [1.0; 3]), ("black", [0.0; 3]), ("mid grey", [0.5; 3])] {
        let unfocused = contrast(over(s.unfocused_text, over(s.unfocused_background, below)), over(s.unfocused_background, below));
        let focused = contrast(over(s.focused_text, over(s.focused_background, below)), over(s.focused_background, below));
        println!("over {name}: unfocused {unfocused:.2}:1, focused {focused:.2}:1");
        assert!(unfocused >= 4.5 && focused >= 4.5, "{name}: {unfocused:.2} / {focused:.2}");
    }
}

#[test]
fn review_p3v9_mixed_dpi_repaints_recreate_the_text_format() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
    let b = bar(&["Editor - main.rs", "Terminal", "Browser"], 1, true);
    let runs = 200u32;
    let start = std::time::Instant::now();
    for _ in 0..runs {
        p.paint(&b, 1270, 28, 96, &s, &[]).unwrap();
    }
    let same = start.elapsed() / runs;
    let start = std::time::Instant::now();
    for i in 0..runs {
        let dpi = if i % 2 == 0 { 96 } else { 144 };
        p.paint(&b, 1270, 28 * dpi as i32 / 96, dpi, &s, &[]).unwrap();
    }
    let alternating = start.elapsed() / runs;
    println!("repaint at one DPI {same:?}, alternating between 96 and 144 DPI {alternating:?}");
    assert!(alternating < std::time::Duration::from_millis(20));
}

/// Finding: the `active` flag of a bar (its container has the focus) is not used; the visible
/// tab of every stack on every monitor gets the accent colour.
#[test]
fn finding_inactive_stacks_look_like_the_active_one() {
    let mut p = Painter::new().unwrap();
    let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
    let tabs = p.paint(&bar(&["a", "b"], 0, true), 900, 28, 96, &s, &[]).unwrap();
    let active = p.pixel(tabs[0].x + 3, 20).unwrap();
    p.paint(&bar(&["a", "b"], 0, false), 900, 28, 96, &s, &[]).unwrap();
    let inactive = p.pixel(tabs[0].x + 3, 20).unwrap();
    assert_eq!(active, inactive);
    assert_eq!(active, premultiply(s.focused_background));
}

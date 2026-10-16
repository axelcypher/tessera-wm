//! The geometry and colours of stackbars (tab bars above stacked containers) as pure functions:
//! the layout of the tabs, hit testing, the parts of a tab, the titles and premultiplied pixels.
//! The Windows renderer (`win::stackbar_paint`) draws what these functions compute, so the
//! layout and the click targets are the same by construction.
//!
//! Every length here is in physical pixels; [`scale`] converts the logical pixels of the
//! settings with the monitor's DPI.

use tessera_core::Color;

/// Padding between the edge of a tab and its icon or text (logical pixels).
pub const PADDING: i32 = 8;
/// Size of the program icon (logical pixels).
pub const ICON: i32 = 16;
/// Space between the icon and the text (logical pixels).
pub const ICON_GAP: i32 = 6;
/// The title shown for a window without one.
pub const UNTITLED: &str = "untitled";

/// Converts logical pixels to physical pixels at `dpi` (rounded to the nearest pixel).
#[must_use]
pub fn scale(logical: i32, dpi: u32) -> i32 {
    let dpi = i64::from(dpi.max(1));
    let v = (i64::from(logical) * dpi + 48 * i64::from(logical.signum())) / 96;
    i32::try_from(v).unwrap_or(if logical < 0 { i32::MIN } else { i32::MAX })
}

/// Converts logical pixels to physical pixels at `dpi` (fractional; NaN and infinities are 0).
#[must_use]
pub fn scale_f(logical: f32, dpi: u32) -> f32 {
    if logical.is_finite() { logical * dpi.max(1) as f32 / 96.0 } else { 0.0 }
}

/// The horizontal extent of one tab, relative to the left edge of its bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabSpan {
    /// Left edge.
    pub x: i32,
    /// Width (at least 1).
    pub width: i32,
}

impl TabSpan {
    /// The right edge (exclusive).
    #[must_use]
    pub const fn right(self) -> i32 {
        self.x + self.width
    }
}

/// Lays out `count` tabs in a bar of `width` pixels: tabs of at most `max_width` pixels with
/// `gap` pixels between them, starting at the left edge. When they do not fit, they share the
/// width evenly and the last tab ends exactly at the right edge of the bar (the container), the
/// first tabs taking the pixels that do not divide evenly. A gap that leaves less than one pixel
/// per tab is dropped.
#[must_use]
pub fn tab_layout(width: i32, count: usize, max_width: i32, gap: i32) -> Vec<TabSpan> {
    let Ok(n) = i32::try_from(count) else { return Vec::new() };
    if n == 0 || width <= 0 {
        return Vec::new();
    }
    let mut gap = gap.max(0);
    if width - gap.saturating_mul(n - 1) < n {
        gap = 0;
    }
    let available = width - gap * (n - 1);
    let even = (available / n).max(1);
    let max_width = max_width.max(1);
    let (base, mut extra) = if max_width <= even { (max_width, 0) } else { (even, (available - even * n).max(0)) };
    let mut x = 0;
    (0..n)
        .map(|_| {
            let w = base + i32::from(extra > 0);
            extra -= 1;
            let span = TabSpan { x, width: w };
            x += w + gap;
            span
        })
        .collect()
}

/// How a tab is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabLook {
    /// The visible window of the stack that has the focus: the focused colours.
    Focused,
    /// The visible window of a stack without the focus: the colours of the other tabs with a
    /// line in the focused background colour (the accent) along its lower edge.
    Front,
    /// Any other tab.
    Other,
}

/// How tab `index` of a bar whose visible tab is `focused` looks; `active` is whether the
/// bar's container has the focus.
#[must_use]
pub fn tab_look(index: usize, focused: usize, active: bool) -> TabLook {
    match (index == focused, active) {
        (true, true) => TabLook::Focused,
        (true, false) => TabLook::Front,
        (false, _) => TabLook::Other,
    }
}

/// The height of the accent line of a [`TabLook::Front`] tab at `dpi` (2 logical pixels).
#[must_use]
pub fn accent_line(dpi: u32) -> i32 {
    scale(2, dpi).max(1)
}

/// The tab under the horizontal position `x` (relative to the bar), `None` in a gap or beside
/// the tabs.
#[must_use]
pub fn hit_test(tabs: &[TabSpan], x: i32) -> Option<usize> {
    tabs.iter().position(|t| x >= t.x && x < t.right())
}

/// A rectangle in pixels relative to the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

/// Where the icon and the title of a tab go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabParts {
    /// The square of the program icon (`None`: no icon, or the tab is too small for it).
    pub icon: Option<Area>,
    /// The text area (`None`: no room for text).
    pub text: Option<Area>,
}

/// Splits a tab of `height` pixels into its icon (when `with_icon`) and its text area, at `dpi`.
/// A narrow tab keeps its text and drops the icon first.
#[must_use]
pub fn tab_parts(span: TabSpan, height: i32, dpi: u32, with_icon: bool) -> TabParts {
    let pad = scale(PADDING, dpi).min(span.width / 4);
    let inner_right = span.right() - pad;
    let mut left = span.x + pad;
    let mut icon = None;
    if with_icon {
        let size = scale(ICON, dpi).min(height - 2 * scale(3, dpi).max(1));
        if size >= 8 && inner_right - left >= size + scale(ICON_GAP + 24, dpi) {
            icon = Some(Area { x: left, y: (height - size) / 2, width: size, height: size });
            left += size + scale(ICON_GAP, dpi);
        }
    }
    let text =
        (inner_right - left >= 4 && height > 0).then_some(Area { x: left, y: 0, width: inner_right - left, height });
    TabParts { icon, text }
}

/// The radius of the upper corners of a tab: the configured radius at `dpi`, at most half the
/// tab's width and its height.
#[must_use]
pub fn corner_radius(radius: f32, dpi: u32, span: TabSpan, height: i32) -> f32 {
    let r = scale_f(radius, dpi).max(0.0);
    r.min(span.width as f32 / 2.0).min(height.max(0) as f32)
}

/// The title as shown in a tab: control characters (line breaks, tabs) become spaces, runs of
/// white space one space; an empty title reads [`UNTITLED`]. Long titles are shortened with an
/// ellipsis by the text layout when they are drawn ([`fits`] tells whether that happens).
#[must_use]
pub fn display_title(title: &str) -> String {
    let words: Vec<&str> =
        title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() { UNTITLED.to_owned() } else { words.join(" ") }
}

/// Whether text of `text_width` pixels fits into `available` pixels without an ellipsis.
#[must_use]
pub fn fits(text_width: f32, available: i32) -> bool {
    text_width <= available.max(0) as f32 + 0.5
}

/// A colour as a premultiplied BGRA pixel, the format of layered windows.
#[must_use]
pub fn premultiply(c: Color) -> [u8; 4] {
    let a = u32::from(c.a);
    let mul = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
    [mul(c.b), mul(c.g), mul(c.r), c.a]
}

/// A premultiplied BGRA pixel back as a colour (straight alpha; transparent black for alpha 0).
#[must_use]
pub fn unpremultiply(p: [u8; 4]) -> Color {
    let a = u32::from(p[3]);
    if a == 0 {
        return Color::TRANSPARENT;
    }
    let div = |v: u8| ((u32::from(v) * 255 + a / 2) / a).min(255) as u8;
    Color::rgba(div(p[2]), div(p[1]), div(p[0]), p[3])
}

/// The premultiplied pixel of an icon from the same pixel drawn over black and over white:
/// over black a pixel is `alpha * colour`, over white `alpha * colour + (1 - alpha) * 255`, so
/// the difference gives the alpha. This works for icons with an alpha channel and for old icons
/// with a transparency mask alike.
#[must_use]
pub fn icon_pixel(on_black: [u8; 4], on_white: [u8; 4]) -> [u8; 4] {
    let diff: u32 = (0..3).map(|i| u32::from(on_white[i].saturating_sub(on_black[i]))).sum();
    let alpha = (255 - (diff + 1) / 3).min(255) as u8;
    [on_black[0].min(alpha), on_black[1].min(alpha), on_black[2].min(alpha), alpha]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn scaling_rounds_to_the_nearest_pixel() {
        assert_eq!(scale(8, 96), 8);
        assert_eq!(scale(8, 144), 12);
        assert_eq!(scale(6, 120), 8, "7.5 rounds up");
        assert_eq!(scale(-3, 144), -5, "-4.5 rounds away from zero");
        assert_eq!(scale(0, 192), 0);
        assert!((scale_f(6.0, 144) - 9.0).abs() < f32::EPSILON);
        assert!(scale_f(f32::NAN, 96).abs() < f32::EPSILON);
    }

    #[test]
    fn narrow_tabs_fill_the_bar_exactly() {
        let tabs = tab_layout(1000, 3, 500, 4);
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[0].x, 0, "the first tab starts at the left edge of the container");
        assert_eq!(tabs[2].right(), 1000, "the last tab ends at the right edge of the container");
        for pair in tabs.windows(2) {
            assert_eq!(pair[1].x - pair[0].right(), 4, "the gap between two tabs");
        }
        let widths: Vec<i32> = tabs.iter().map(|t| t.width).collect();
        assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1, "{widths:?}");
    }

    #[test]
    fn wide_bars_keep_the_maximum_tab_width() {
        let tabs = tab_layout(1920, 2, 180, 4);
        assert_eq!(tabs, vec![TabSpan { x: 0, width: 180 }, TabSpan { x: 184, width: 180 }]);
        assert_eq!(hit_test(&tabs, 500), None, "beside the tabs");
    }

    #[test]
    fn layout_handles_degenerate_sizes() {
        assert!(tab_layout(500, 0, 180, 4).is_empty());
        assert!(tab_layout(0, 3, 180, 4).is_empty());
        let tight = tab_layout(5, 3, 180, 4);
        assert_eq!(tight.iter().map(|t| t.width).sum::<i32>(), 5, "the gap is dropped: {tight:?}");
        assert_eq!(tight.last().unwrap().right(), 5);
        let many = tab_layout(10, 20, 180, 0);
        assert!(many.iter().all(|t| t.width >= 1));
        let single = tab_layout(100, 1, 180, 4);
        assert_eq!(single, vec![TabSpan { x: 0, width: 100 }]);
    }

    #[test]
    fn only_the_focused_stack_gets_the_accent() {
        assert_eq!(tab_look(1, 1, true), TabLook::Focused);
        assert_eq!(tab_look(1, 1, false), TabLook::Front);
        assert_eq!(tab_look(0, 1, true), TabLook::Other);
        assert_eq!(tab_look(0, 1, false), TabLook::Other);
        assert_eq!(accent_line(96), 2);
        assert_eq!(accent_line(144), 3);
        assert_eq!(accent_line(1), 1, "at least one pixel");
    }

    #[test]
    fn hit_test_finds_tabs_and_skips_gaps() {
        let tabs = tab_layout(304, 3, 1000, 2);
        assert_eq!(tabs[0], TabSpan { x: 0, width: 100 });
        assert_eq!(hit_test(&tabs, 0), Some(0));
        assert_eq!(hit_test(&tabs, 99), Some(0));
        assert_eq!(hit_test(&tabs, 100), None, "the gap");
        assert_eq!(hit_test(&tabs, 101), None, "the gap");
        assert_eq!(hit_test(&tabs, 102), Some(1));
        assert_eq!(hit_test(&tabs, 303), Some(2));
        assert_eq!(hit_test(&tabs, 304), None);
        assert_eq!(hit_test(&tabs, -1), None);
    }

    #[test]
    fn tab_parts_place_icon_and_text() {
        let parts = tab_parts(TabSpan { x: 200, width: 180 }, 28, 96, true);
        let icon = parts.icon.unwrap();
        assert_eq!((icon.x, icon.y, icon.width), (208, 6, 16), "centred vertically");
        let text = parts.text.unwrap();
        assert_eq!(text.x, 208 + 16 + 6);
        assert_eq!(text.x + text.width, 380 - 8);
        let scaled = tab_parts(TabSpan { x: 0, width: 270 }, 42, 144, true);
        assert_eq!(scaled.icon.unwrap().width, 24, "16 px at 150 %");
        let without = tab_parts(TabSpan { x: 0, width: 180 }, 28, 96, false);
        assert_eq!(without.icon, None);
        assert_eq!(without.text.unwrap().x, 8);
    }

    #[test]
    fn small_tabs_drop_the_icon_before_the_text() {
        let parts = tab_parts(TabSpan { x: 0, width: 30 }, 28, 96, true);
        assert_eq!(parts.icon, None, "{parts:?}");
        assert!(parts.text.is_some());
        let tiny = tab_parts(TabSpan { x: 0, width: 3 }, 28, 96, true);
        assert_eq!(tiny, TabParts { icon: None, text: None });
        let low = tab_parts(TabSpan { x: 0, width: 180 }, 10, 96, true);
        assert_eq!(low.icon, None, "no room for an icon of at least 8 pixels");
    }

    #[test]
    fn corner_radius_is_scaled_and_clamped() {
        let span = TabSpan { x: 0, width: 180 };
        assert!((corner_radius(6.0, 144, span, 42) - 9.0).abs() < f32::EPSILON);
        assert!((corner_radius(100.0, 96, span, 28) - 28.0).abs() < f32::EPSILON);
        assert!((corner_radius(100.0, 96, TabSpan { x: 0, width: 10 }, 28) - 5.0).abs() < f32::EPSILON);
        assert!(corner_radius(-4.0, 96, span, 28).abs() < f32::EPSILON);
    }

    #[test]
    fn titles_are_cleaned() {
        assert_eq!(display_title("Document - Editor"), "Document - Editor");
        assert_eq!(display_title("  two\nlines\tand\u{0}more  "), "two lines and more");
        assert_eq!(display_title(""), UNTITLED);
        assert_eq!(display_title(" \r\n "), UNTITLED);
    }

    #[test]
    fn fits_tells_when_an_ellipsis_is_needed() {
        assert!(fits(100.0, 100));
        assert!(fits(100.4, 100));
        assert!(!fits(101.0, 100));
        assert!(!fits(1.0, -5));
    }

    #[test]
    fn colours_with_alpha_are_premultiplied() {
        assert_eq!(premultiply(Color::rgb(0x10, 0x20, 0x30)), [0x30, 0x20, 0x10, 0xff], "BGRA order");
        assert_eq!(premultiply(Color::rgba(0xff, 0x80, 0x00, 0x80)), [0x00, 0x40, 0x80, 0x80]);
        assert_eq!(premultiply(Color::rgba(0xff, 0xff, 0xff, 0)), [0, 0, 0, 0], "alpha 0 is fully transparent");
        let c = Color::rgba(0x1c, 0x1c, 0x20, 0xcc);
        let back = unpremultiply(premultiply(c));
        assert!(back.r.abs_diff(c.r) <= 1 && back.b.abs_diff(c.b) <= 1 && back.a == c.a, "{back:?}");
        assert_eq!(unpremultiply([0, 0, 0, 0]), Color::TRANSPARENT);
        // Every premultiplied channel is at most the alpha.
        for a in [0u8, 1, 17, 128, 254, 255] {
            let p = premultiply(Color::rgba(255, 255, 255, a));
            assert!(p[..3].iter().all(|&v| v <= a), "{p:?}");
        }
    }

    #[test]
    fn icon_pixels_come_from_black_and_white() {
        assert_eq!(icon_pixel([0, 0, 0, 0], [255, 255, 255, 0]), [0, 0, 0, 0], "transparent");
        assert_eq!(icon_pixel([10, 20, 30, 0], [10, 20, 30, 0]), [10, 20, 30, 255], "opaque");
        // Half transparent red: 128 * red over black, plus 127 over white.
        assert_eq!(icon_pixel([0, 0, 128, 0], [127, 127, 255, 0]), [0, 0, 128, 128]);
        // Noise never yields a colour above its alpha.
        let p = icon_pixel([200, 0, 0, 0], [255, 255, 255, 0]);
        assert!(p[0] <= p[3], "{p:?}");
    }
}

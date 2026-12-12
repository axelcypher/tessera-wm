//! The Tessera app symbol "T1", drawn at runtime: three rounded frames (a tall one on the left,
//! two square ones on the right) and a dot in the upper right frame, as white lines with round
//! ends. It is the one source for the window icon of the settings, the tray icon, the icon of
//! the programs and the installer (`packaging/tessera.ico`) and the Stream Deck plugin icon
//! (`crates/streamdeck/plugin/imgs/plugin*.png`); the files are written by the test
//! `symbol_files` (`TESSERA_BLESS=1 cargo test -p tessera-common --test symbol_files`).
//!
//! Every Latinum app icon is the line symbol on a transparent background (owner's decision of
//! 12.12.2026; the dark tile of the first design is gone). The geometry comes from the design
//! (108-unit grid of adaptive icons, lines 3.2 wide, frame corners 3.6). The symbol keeps a
//! margin of a sixteenth of the size (at least one pixel) on every side, so no line touches
//! the edge of the icon. Small sizes are hinted: the line width, the gaps and the frames are
//! whole pixels, so 16 px stays sharp.

/// Which variant to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// White lines on a transparent background (the app icon; tinted in the title bar).
    Lines,
    /// Grey lines on a transparent background (the tray icon while Tessera is paused).
    PausedLines,
}
/// The colour of the lines.
pub const INK: [u8; 3] = [0xff, 0xff, 0xff];
/// The colour of the lines while paused.
pub const PAUSED_INK: [u8; 3] = [0x8a, 0x8a, 0x8a];

/// Samples per pixel along each axis (anti-aliasing).
const SAMPLES: usize = 5;

/// An axis-aligned rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Rect {
    /// Signed distance of `(x, y)` from the rectangle with corners of `radius` (negative inside).
    fn distance(&self, x: f32, y: f32, radius: f32) -> f32 {
        let (cx, cy) = ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0);
        let (hx, hy) = ((self.x1 - self.x0) / 2.0, (self.y1 - self.y0) / 2.0);
        let qx = (x - cx).abs() - hx + radius;
        let qy = (y - cy).abs() - hy + radius;
        let outside = qx.max(0.0).hypot(qy.max(0.0));
        outside + qx.max(qy).min(0.0) - radius
    }
}

/// The symbol laid out for one size, in pixels.
#[derive(Debug, Clone, PartialEq)]
struct Layout {
    /// The centre lines of the three frames: left, upper right, lower right.
    frames: [Rect; 3],
    /// The line width.
    stroke: f32,
    /// The corner radius of the centre lines.
    radius: f32,
    /// The dot: its box and corner radius (a circle from 3 px, a slightly rounded square below,
    /// so that it is white rather than grey).
    dot: (Rect, f32),
}

/// The value nearest to `ideal` with the parity of `like`, at least `min`.
fn whole(ideal: f32, like: i32, min: i32) -> i32 {
    let mut v = ideal.round() as i32;
    if (v - like).rem_euclid(2) != 0 {
        v += if ideal > v as f32 { 1 } else { -1 };
    }
    let min = if (min - like).rem_euclid(2) == 0 { min } else { min + 1 };
    v.max(min)
}

/// Lays the symbol out on a canvas of `size` pixels, `scale` pixels per design unit.
fn layout(size: usize, scale: f32) -> Layout {
    let s = scale;
    let stroke = (3.2 * s).round().max(1.0) as i32;
    let gap = (1.12 * s).round().max(1.0) as i32;
    // The outer edges: 44.96 × 42.08 units; the left frame is 22.64 wide, the right ones 21.2
    // wide and 20.48 high. The upper right frame (with the dot) gets the parity that centres the
    // dot on whole pixels; both right frames are equally high.
    let width = 44.96 * s - gap as f32;
    let (right_ideal, high_ideal) = (width * 21.2 / 43.84, (42.08 * s - gap as f32) / 2.0);
    // At least one free pixel between the dot and the frame around it: where the frame would
    // have to grow for that, the dot shrinks instead.
    let mut dot = (5.76 * s).round().max(1.0) as i32;
    while dot > 1 && (right_ideal.min(high_ideal).round() as i32) < 2 * stroke + dot + 2 {
        dot -= 1;
    }
    let min = 2 * stroke + dot + 2;
    let left = ((width * 22.64 / 43.84).round() as i32).max(2 * stroke + 1);
    let right = whole(right_ideal, dot, min);
    let high = whole(high_ideal, dot, min);
    let total_w = left + gap + right;
    let total_h = 2 * high + gap;
    let n = size as i32;
    let x0 = (n - total_w).div_euclid(2) as f32;
    let y0 = (n - total_h).div_euclid(2) as f32;
    let (left, right, high, gap) = (left as f32, right as f32, high as f32, gap as f32);
    let half = stroke as f32 / 2.0;
    let inset =
        |x0: f32, y0: f32, w: f32, h: f32| Rect { x0: x0 + half, y0: y0 + half, x1: x0 + w - half, y1: y0 + h - half };
    let rx = x0 + left + gap;
    let frames =
        [inset(x0, y0, left, 2.0 * high + gap), inset(rx, y0, right, high), inset(rx, y0 + high + gap, right, high)];
    let smallest = frames.iter().map(|f| (f.x1 - f.x0).min(f.y1 - f.y0)).fold(f32::MAX, f32::min);
    let radius = (3.6 * s).min(smallest / 2.0);
    let (cx, cy, d) = (rx + right / 2.0, y0 + high / 2.0, dot as f32);
    let dot_box = Rect { x0: cx - d / 2.0, y0: cy - d / 2.0, x1: cx + d / 2.0, y1: cy + d / 2.0 };
    let dot_radius = if dot >= 3 { d / 2.0 } else { d / 4.0 };
    Layout { frames, stroke: stroke as f32, radius, dot: (dot_box, dot_radius) }
}

/// The free margin on every side of the symbol at `size` pixels: a sixteenth, at least 1 px.
#[must_use]
pub fn margin(size: usize) -> usize {
    (size as f32 / 16.0).round().max(1.0) as usize
}

/// The outer edges of the ink of `l` (lines and dot): left, top, right, bottom.
fn ink_bounds(l: &Layout) -> (f32, f32, f32, f32) {
    let half = l.stroke / 2.0;
    let [a, b, c] = l.frames;
    (a.x0 - half, a.y0 - half, b.x1.max(c.x1) + half, a.y1.max(c.y1) + half)
}

/// The layout at `size` pixels: the largest symbol (44.96 × 42.08 units) that stays inside the
/// [`margin`] after hinting. Hinting can round the frames up by a pixel or two, so the scale
/// steps down until it fits.
fn layout_for(size: usize) -> Layout {
    let n = size as f32;
    let m = margin(size) as f32;
    let mut scale = (n - 2.0 * m) / 44.96;
    let mut l = layout(size, scale);
    for _ in 0..32 {
        let (x0, y0, x1, y1) = ink_bounds(&l);
        if x0 >= m && y0 >= m && x1 <= n - m && y1 <= n - m {
            break;
        }
        scale *= 0.97;
        l = layout(size, scale);
    }
    l
}

/// Whether the point lies on the lines or the dot.
fn on_ink(l: &Layout, x: f32, y: f32) -> bool {
    let half = l.stroke / 2.0;
    let (dot, r) = l.dot;
    l.frames.iter().any(|f| f.distance(x, y, l.radius).abs() <= half) || dot.distance(x, y, r) <= 0.0
}

/// Draws the symbol into an RGBA buffer (straight alpha) of `size × size` pixels, rows from the
/// top.
#[must_use]
pub fn rgba(size: usize, look: Look) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    if size < 8 {
        return px;
    }
    let l = layout_for(size);
    let ink = match look {
        Look::Lines => INK,
        Look::PausedLines => PAUSED_INK,
    };
    let total = (SAMPLES * SAMPLES) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut covered = 0.0f32;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let fx = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let fy = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    if on_ink(&l, fx, fy) {
                        covered += 1.0;
                    }
                }
            }
            if covered == 0.0 {
                continue;
            }
            let i = (y * size + x) * 4;
            px[i..i + 3].copy_from_slice(&ink);
            px[i + 3] = (covered / total * 255.0).round() as u8;
        }
    }
    px
}

/// Draws the symbol as 32-bit ARGB values (straight alpha, `0xAARRGGBB`), rows from the top, as
/// Windows icons take them.
#[must_use]
pub fn argb(size: usize, look: Look) -> Vec<u32> {
    rgba(size, look).chunks_exact(4).map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(px: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    #[test]
    fn buffers_have_the_size_asked_for() {
        for size in [16, 18, 20, 24, 32, 40, 48, 64, 256] {
            for look in [Look::Lines, Look::PausedLines] {
                assert_eq!(rgba(size, look).len(), size * size * 4);
                assert_eq!(argb(size, look).len(), size * size);
            }
        }
        assert!(rgba(4, Look::Lines).iter().all(|b| *b == 0), "too small to draw");
    }

    /// No size cuts the symbol off: the ink keeps the margin on every side, and the margin
    /// rows and columns stay transparent.
    #[test]
    fn the_symbol_keeps_its_margin_at_every_size() {
        for size in 14..=256 {
            let l = layout_for(size);
            let (n, m) = (size as f32, margin(size) as f32);
            let (x0, y0, x1, y1) = ink_bounds(&l);
            assert!(x0 >= m && y0 >= m && x1 <= n - m && y1 <= n - m, "{size}px: {:?}", (x0, y0, x1, y1));
            // It still fills most of the square.
            assert!(x1 - x0 >= (n - 2.0 * m) * 0.85, "{size}px: width {}", x1 - x0);
            if size > 64 && size % 64 != 0 {
                continue;
            }
            let px = rgba(size, Look::Lines);
            let m = margin(size);
            for i in 0..size {
                for (x, y) in [(i, 0), (i, size - 1), (0, i), (size - 1, i), (i, m - 1), (m - 1, i)] {
                    assert_eq!(pixel(&px, size, x, y)[3], 0, "{size}px: ({x}, {y}) in the margin");
                }
            }
        }
    }

    #[test]
    fn hinted_sizes_have_crisp_lines_and_gaps() {
        for size in [16, 18, 20, 24, 32] {
            let l = layout_for(size);
            assert!(l.stroke >= 1.0, "at least one pixel wide at {size}px");
            // The outer edges of the frames lie on whole pixels.
            for f in &l.frames {
                for v in [f.x0, f.y0, f.x1, f.y1] {
                    let edge = v - l.stroke / 2.0;
                    assert!((edge - edge.round()).abs() < 1e-4, "{v} at {size}px");
                }
            }
            // A free pixel between the left frame and the right ones, and between those two.
            let [a, b, c] = l.frames;
            assert!(b.x0 - a.x1 - l.stroke >= 1.0, "{size}px");
            assert!(c.y0 - b.y1 - l.stroke >= 1.0, "{size}px");
            let px = rgba(size, Look::Lines);
            let row = (b.y0 + b.y1) as usize / 2 + usize::from(size >= 32);
            let column = (a.x1 + l.stroke / 2.0) as usize;
            assert_eq!(pixel(&px, size, column, row)[3], 0, "the gap is clear at {size}px");
            assert_eq!(pixel(&px, size, (a.x1 - 0.5) as usize, row), [255; 4], "the line is white at {size}px");
        }
    }

    #[test]
    fn the_dot_sits_in_the_upper_right_frame() {
        for size in [16, 24, 32, 64, 256] {
            let l = layout_for(size);
            let (dot, _) = l.dot;
            let (dx, dy) = ((dot.x0 + dot.x1) / 2.0, (dot.y0 + dot.y1) / 2.0);
            let b = l.frames[1];
            assert!((dx - (b.x0 + b.x1) / 2.0).abs() < 1e-4 && (dy - (b.y0 + b.y1) / 2.0).abs() < 1e-4);
            let px = rgba(size, Look::Lines);
            let centre = pixel(&px, size, dx as usize, dy as usize);
            assert!(centre[3] >= 0xe0, "dot at {size}px: {centre:?}");
            // The lower right frame has no dot.
            let c = l.frames[2];
            let centre = pixel(&px, size, ((c.x0 + c.x1) / 2.0) as usize, ((c.y0 + c.y1) / 2.0) as usize);
            assert_eq!(centre[3], 0, "empty frame at {size}px");
        }
    }

    #[test]
    fn large_sizes_follow_the_design() {
        // At 256 px the symbol fills the square inside the margin of 16 px.
        let l = layout_for(256);
        let unit = (256.0 - 32.0) / 44.96;
        let [a, b, c] = l.frames;
        let half = l.stroke / 2.0;
        assert!((b.x1 + half - (a.x0 - half) - 44.96 * unit).abs() <= 2.0);
        assert!((c.y1 + half - (a.y0 - half) - 42.08 * unit).abs() <= 2.0);
        assert_eq!(l.stroke, (3.2 * unit).round());
    }

    #[test]
    fn lines_are_white_on_transparent() {
        for size in [16, 18, 32, 64] {
            let px = rgba(size, Look::Lines);
            assert!(px.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == INK), "straight alpha, white only");
            assert!(px.chunks_exact(4).filter(|p| p[3] == 0).count() > size * size / 2, "mostly clear ({size}px)");
            let a = layout_for(size).frames[0];
            let inside = pixel(&px, size, ((a.x0 + a.x1) / 2.0) as usize, size / 2);
            assert_eq!(inside[3], 0, "the frames are open inside ({size}px)");
        }
    }

    #[test]
    fn paused_lines_are_grey_and_argb_matches_rgba() {
        let size = 32;
        let paused = rgba(size, Look::PausedLines);
        assert!(paused.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == PAUSED_INK), "grey while paused");
        let px = rgba(size, Look::Lines);
        for (p, v) in px.chunks_exact(4).zip(argb(size, Look::Lines)) {
            assert_eq!(v, u32::from(p[3]) << 24 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]));
        }
    }
}

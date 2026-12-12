//! The Tessera app symbol "T1", drawn at runtime: three rounded frames (a tall one on the left,
//! two square ones on the right) and a dot in the upper right frame, as white lines with round
//! ends. It is the one source for the window icon of the settings, the tray icon, the icon of
//! the programs and the installer (`packaging/tessera.ico`) and the Stream Deck plugin icon
//! (`crates/streamdeck/plugin/imgs/plugin*.png`); the files are written by the test
//! `symbol_files` (`TESSERA_BLESS=1 cargo test -p tessera-common --test symbol_files`).
//!
//! The geometry comes from the design (108-unit grid of adaptive icons, the tile is the
//! 72-unit square from 18 to 90 with corners of 14 and a 16 % white edge on `#0C0C0C`, lines
//! 3.2 wide, frame corners 3.6). Small sizes are hinted: the line width, the gaps and the
//! frames are whole pixels, so 16 px stays sharp, and below 64 px the symbol grows a little
//! inside its tile.

/// Which variant to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// White lines on the dark tile (the app icon; readable on light and dark backgrounds).
    Tile,
    /// The tile with grey lines (the tray icon while Tessera is paused).
    PausedTile,
    /// White lines on a transparent background, filling the square (for tinting, e.g. in a
    /// title bar).
    Lines,
}

/// The colour of the tile.
pub const TILE: [u8; 3] = [0x0c, 0x0c, 0x0c];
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

/// The layout of `look` at `size` pixels.
fn layout_for(size: usize, look: Look) -> Layout {
    let n = size as f32;
    match look {
        // The tile shows 72 units; below 64 px the symbol grows up to 20 % for legibility.
        Look::Tile | Look::PausedTile => {
            let grow = 1.0 + ((64.0 - n) / 48.0 * 0.2).clamp(0.0, 0.2);
            layout(size, n / 72.0 * grow)
        }
        // The lines (44.96 units wide) nearly fill the square.
        Look::Lines => layout(size, n / 46.0),
    }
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
    let l = layout_for(size, look);
    let n = size as f32;
    let tile = Rect { x0: 0.0, y0: 0.0, x1: n, y1: n };
    let tile_radius = n * 14.0 / 72.0;
    let edge = (n * 0.8 / 72.0).max(1.0);
    let edge_color = TILE.map(|c| f32::from(c) + (255.0 - f32::from(c)) * 0.16);
    let (ink, tiled) = match look {
        Look::Tile => (INK, true),
        Look::PausedTile => (PAUSED_INK, true),
        Look::Lines => (INK, false),
    };
    let ink = ink.map(f32::from);
    let total = (SAMPLES * SAMPLES) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut covered = 0.0f32;
            let mut sum = [0.0f32; 3];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let fx = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let fy = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    let color = if tiled {
                        let d = tile.distance(fx, fy, tile_radius);
                        if d > 0.0 {
                            continue;
                        }
                        if on_ink(&l, fx, fy) {
                            ink
                        } else if d >= -edge {
                            edge_color
                        } else {
                            TILE.map(f32::from)
                        }
                    } else if on_ink(&l, fx, fy) {
                        ink
                    } else {
                        continue;
                    };
                    covered += 1.0;
                    for (s, c) in sum.iter_mut().zip(color) {
                        *s += c;
                    }
                }
            }
            if covered == 0.0 {
                continue;
            }
            let i = (y * size + x) * 4;
            for (out, s) in px[i..i + 3].iter_mut().zip(sum) {
                *out = (s / covered).round().clamp(0.0, 255.0) as u8;
            }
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
            for look in [Look::Tile, Look::PausedTile, Look::Lines] {
                assert_eq!(rgba(size, look).len(), size * size * 4);
                assert_eq!(argb(size, look).len(), size * size);
            }
        }
        assert!(rgba(4, Look::Tile).iter().all(|b| *b == 0), "too small to draw");
    }

    #[test]
    fn the_tile_is_dark_with_transparent_corners() {
        for size in [16, 20, 24, 32, 48, 64, 256] {
            let px = rgba(size, Look::Tile);
            assert_eq!(pixel(&px, size, 0, 0), [0; 4], "the rounded corner is clear at {size}px");
            // Halfway between the left edge and the left frame lies the tile.
            let p = pixel(&px, size, size / 10, size / 2);
            assert_eq!(p[3], 255, "the tile is opaque at {size}px");
            assert!(p[..3].iter().all(|c| *c < 0x40), "the tile is dark at {size}px: {p:?}");
        }
    }

    #[test]
    fn hinted_sizes_have_crisp_lines_and_gaps() {
        for size in [16, 20, 24, 32] {
            let l = layout_for(size, Look::Tile);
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
            let px = rgba(size, Look::Tile);
            let row = (b.y0 + b.y1) as usize / 2 + usize::from(size >= 32);
            let column = (a.x1 + l.stroke / 2.0) as usize;
            assert!(pixel(&px, size, column, row)[0] < 0x40, "the gap is dark at {size}px");
            assert_eq!(pixel(&px, size, (a.x1 - 0.5) as usize, row)[..3], [255; 3], "the line is white at {size}px");
        }
    }

    #[test]
    fn the_dot_sits_in_the_upper_right_frame() {
        for size in [16, 24, 32, 64, 256] {
            let l = layout_for(size, Look::Tile);
            let (dot, _) = l.dot;
            let (dx, dy) = ((dot.x0 + dot.x1) / 2.0, (dot.y0 + dot.y1) / 2.0);
            let b = l.frames[1];
            assert!((dx - (b.x0 + b.x1) / 2.0).abs() < 1e-4 && (dy - (b.y0 + b.y1) / 2.0).abs() < 1e-4);
            let px = rgba(size, Look::Tile);
            let centre = pixel(&px, size, dx as usize, dy as usize);
            assert!(centre[..3].iter().all(|c| *c >= 0xe0), "dot at {size}px: {centre:?}");
            // The lower right frame has no dot.
            let c = l.frames[2];
            let centre = pixel(&px, size, ((c.x0 + c.x1) / 2.0) as usize, ((c.y0 + c.y1) / 2.0) as usize);
            assert_eq!(centre[..3], TILE, "empty frame at {size}px");
        }
    }

    #[test]
    fn large_sizes_follow_the_design() {
        // At 256 px one unit is 256 / 72 pixels and the symbol keeps its size.
        let l = layout_for(256, Look::Tile);
        let unit = 256.0 / 72.0;
        let design = |u: f32| (u - 18.0) * unit;
        let [a, b, c] = l.frames;
        for (got, want) in [(a.x0, 33.12), (a.y0, 34.56), (a.y1, 73.44), (b.x1, 74.88), (c.y1, 73.44)] {
            assert!((got - design(want)).abs() <= 1.5, "{got} vs {}", design(want));
        }
        assert_eq!(l.stroke, (3.2 * unit).round());
    }

    #[test]
    fn lines_are_white_on_transparent() {
        for size in [18, 32, 64] {
            let px = rgba(size, Look::Lines);
            assert_eq!(pixel(&px, size, size / 2, 0)[3], 0, "transparent at the edge ({size}px)");
            let l = layout_for(size, Look::Lines);
            let a = l.frames[0];
            assert!(a.x0 - l.stroke / 2.0 <= 2.0, "the lines fill the square ({size}px)");
            assert!(px.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == INK), "straight alpha, white only");
            let inside = pixel(&px, size, ((a.x0 + a.x1) / 2.0) as usize, size / 2);
            assert_eq!(inside[3], 0, "the frames are open inside ({size}px)");
        }
    }

    #[test]
    fn paused_lines_are_grey_and_argb_matches_rgba() {
        let size = 32;
        let paused = rgba(size, Look::PausedTile);
        assert!(paused.chunks_exact(4).all(|p| p[..3] != INK), "no white while paused");
        let px = rgba(size, Look::Tile);
        for (p, v) in px.chunks_exact(4).zip(argb(size, Look::Tile)) {
            assert_eq!(v, u32::from(p[3]) << 24 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]));
        }
    }
}

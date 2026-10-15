//! The CPU side of the RGB canvas: a small image read back from the GPU, sampled bilinearly
//! for every LED, and the workspace flash blended on top.

use std::time::Duration;

/// Size of the offscreen canvas effects are rendered to. Device rectangles are normalized, so
/// the aspect ratio only affects how effects look; 2:1 suits keyboards and strips.
pub const CANVAS_WIDTH: u32 = 128;
/// See [`CANVAS_WIDTH`].
pub const CANVAS_HEIGHT: u32 = 64;

/// How long the workspace flash lasts.
pub const FLASH_DURATION: Duration = Duration::from_millis(600);

/// An RGB image with components in `0..=1`.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuImage {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 3]>,
}

impl CpuImage {
    /// A single colour image.
    #[must_use]
    pub fn solid(color: [f32; 3]) -> Self {
        Self { width: 1, height: 1, pixels: vec![color] }
    }

    /// Converts 8-bit RGBA rows (`row_pitch` bytes apart, as returned by `Map`) into an image.
    /// Returns `None` if the buffer is too small for the given dimensions.
    #[must_use]
    pub fn from_rgba8(width: usize, height: usize, row_pitch: usize, data: &[u8]) -> Option<Self> {
        if width == 0 || height == 0 || row_pitch < width.checked_mul(4)? {
            return None;
        }
        let needed = row_pitch.checked_mul(height - 1)?.checked_add(width * 4)?;
        if data.len() < needed {
            return None;
        }
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let row = &data[y * row_pitch..y * row_pitch + width * 4];
            pixels.extend(
                row.chunks_exact(4)
                    .map(|p| [f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0]),
            );
        }
        Some(Self { width, height, pixels })
    }

    /// Image width in pixels.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.width
    }

    /// Image height in pixels.
    #[must_use]
    pub const fn height(&self) -> usize {
        self.height
    }

    /// The pixels as 8-bit RGB, row by row from the top-left corner (for previews).
    #[must_use]
    pub fn to_rgb8(&self) -> Vec<u8> {
        let byte = |c: f32| (if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) } * 255.0).round() as u8;
        self.pixels.iter().flat_map(|p| p.map(byte)).collect()
    }

    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        self.pixels[y.min(self.height - 1) * self.width + x.min(self.width - 1)]
    }

    /// Samples at normalized coordinates (`0..=1`, origin top-left) with bilinear filtering.
    /// Coordinates outside the image are clamped to the edge; non-finite coordinates sample
    /// the top-left pixel.
    #[must_use]
    pub fn sample(&self, x: f32, y: f32) -> [f32; 3] {
        let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 };
        let y = if y.is_finite() { y.clamp(0.0, 1.0) } else { 0.0 };
        // Pixel centres are at (i + 0.5) / size.
        let fx = (x * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let fy = (y * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        let top = lerp(self.at(x0, y0), self.at(x0 + 1, y0), tx);
        let bottom = lerp(self.at(x0, y0 + 1), self.at(x0 + 1, y0 + 1), tx);
        lerp(top, bottom, ty)
    }
}

/// A workspace flash in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flash {
    /// Flash colour; alpha scales the strength.
    pub color: [f32; 4],
}

/// Strength of a flash `elapsed` after it started: 1 at the start, fading to 0 at
/// [`FLASH_DURATION`] with an ease-out curve (fast at first, then gently).
#[must_use]
pub fn flash_strength(elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / FLASH_DURATION.as_secs_f32()).clamp(0.0, 1.0);
    let k = 1.0 - t;
    k * k * k
}

/// Blends a flash over a canvas colour.
#[must_use]
pub fn blend_flash(base: [f32; 3], flash: &Flash, elapsed: Duration) -> [f32; 3] {
    let a = (flash.color[3].clamp(0.0, 1.0) * flash_strength(elapsed)).clamp(0.0, 1.0);
    [0, 1, 2].map(|i| base[i] + (flash.color[i] - base[i]) * a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    /// 2x2 image: red, green / blue, white.
    fn quad() -> CpuImage {
        let data = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        CpuImage::from_rgba8(2, 2, 8, &data).unwrap()
    }

    #[test]
    fn bilinear_sampling() {
        let img = quad();
        // Pixel centres return the pixel exactly.
        assert!(close(img.sample(0.25, 0.25), [1.0, 0.0, 0.0]));
        assert!(close(img.sample(0.75, 0.25), [0.0, 1.0, 0.0]));
        assert!(close(img.sample(0.25, 0.75), [0.0, 0.0, 1.0]));
        assert!(close(img.sample(0.75, 0.75), [1.0, 1.0, 1.0]));
        // The centre averages all four.
        assert!(close(img.sample(0.5, 0.5), [0.5, 0.5, 0.5]));
        // Halfway between red and green.
        assert!(close(img.sample(0.5, 0.25), [0.5, 0.5, 0.0]));
    }

    #[test]
    fn edges_and_clamping() {
        let img = quad();
        assert!(close(img.sample(0.0, 0.0), [1.0, 0.0, 0.0]), "edge clamps to the corner pixel");
        assert!(close(img.sample(1.0, 1.0), [1.0, 1.0, 1.0]));
        assert!(close(img.sample(-3.0, 0.25), [1.0, 0.0, 0.0]));
        assert!(close(img.sample(7.0, 0.25), [0.0, 1.0, 0.0]));
        assert!(close(img.sample(f32::NAN, f32::INFINITY), [1.0, 0.0, 0.0]));
        let one = CpuImage::solid([0.2, 0.4, 0.6]);
        assert!(close(one.sample(0.9, 0.1), [0.2, 0.4, 0.6]));
    }

    #[test]
    fn row_pitch_and_bad_buffers() {
        // 1x2 image with 8 bytes per row (padding ignored).
        let data = [10, 20, 30, 255, 9, 9, 9, 9, 40, 50, 60, 255];
        let img = CpuImage::from_rgba8(1, 2, 8, &data).unwrap();
        assert!(close(img.sample(0.5, 0.0), [10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0]));
        assert!(CpuImage::from_rgba8(1, 2, 8, &data[..11]).is_none());
        assert!(CpuImage::from_rgba8(2, 1, 4, &data).is_none(), "pitch smaller than a row");
        assert!(CpuImage::from_rgba8(0, 1, 4, &data).is_none());
        assert_eq!(img.to_rgb8(), [10, 20, 30, 40, 50, 60]);
        assert_eq!(CpuImage::solid([2.0, f32::NAN, 0.5]).to_rgb8(), [255, 0, 128]);
    }

    #[test]
    fn flash_blend_eases_out() {
        let flash = Flash { color: [1.0, 0.0, 0.0, 1.0] };
        let base = [0.0, 0.0, 1.0];
        assert!(close(blend_flash(base, &flash, Duration::ZERO), [1.0, 0.0, 0.0]));
        assert!(close(blend_flash(base, &flash, FLASH_DURATION), base));
        assert!(close(blend_flash(base, &flash, Duration::from_secs(5)), base));
        let mut last = 1.0;
        for ms in (0..=600).step_by(50) {
            let s = flash_strength(Duration::from_millis(ms));
            assert!(s <= last, "monotonic");
            last = s;
        }
        // Ease-out: more than half of the fade happens in the first third.
        assert!(flash_strength(FLASH_DURATION / 3) < 0.5);
        // Alpha scales the flash.
        let half = Flash { color: [1.0, 1.0, 1.0, 0.5] };
        assert!(close(blend_flash([0.0; 3], &half, Duration::ZERO), [0.5, 0.5, 0.5]));
    }
}

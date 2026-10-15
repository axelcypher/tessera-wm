//! The geometry of image and video backgrounds (`background = { image = … }` of a scene), shared
//! by the renderer (`tessera-fx`) and the preview of the settings app.
//!
//! A picture of `image` pixels is placed on an *area*: the monitor, or with `span = "desktop"`
//! the whole desktop canvas (see [`crate::desktop_space`]), in physical pixels. [`placement`] says
//! where the picture lies on the area for a [`MediaFit`]; a surface that shows the part of the
//! area at `offset` (`shown` pixels large) samples it with [`texture_transform`].

use crate::fx::MediaFit;

/// File extensions of images the Windows Imaging Component decodes out of the box or with the
/// usual codec extensions (WebP, HEIF, AVIF, JPEG XL).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "bmp", "dib", "gif", "tif", "tiff", "ico", "webp", "heic", "heif", "avif",
    "jxl", "jxr", "wdp",
];

/// File extensions of videos Media Foundation plays (with the codec of the stream installed).
pub const VIDEO_EXTENSIONS: &[&str] =
    &["mp4", "m4v", "mov", "wmv", "asf", "avi", "mkv", "webm", "mpg", "mpeg", "ts", "m2ts", "3gp", "3g2"];

/// Where a picture of `image` pixels lies on an area of `area` pixels: `[x, y, width, height]`
/// in area pixels. For [`MediaFit::Tile`] this is the first tile (at the top-left corner); the
/// others repeat it. An empty picture counts as the size of the area.
#[must_use]
pub fn placement(fit: MediaFit, image: [f64; 2], area: [f64; 2]) -> [f64; 4] {
    let area = [area[0].max(1.0), area[1].max(1.0)];
    let image = if image[0] >= 1.0 && image[1] >= 1.0 { image } else { area };
    let centred = |w: f64, h: f64| [(area[0] - w) / 2.0, (area[1] - h) / 2.0, w, h];
    match fit {
        MediaFit::Cover => {
            let k = (area[0] / image[0]).max(area[1] / image[1]);
            centred(image[0] * k, image[1] * k)
        }
        MediaFit::Contain => {
            let k = (area[0] / image[0]).min(area[1] / image[1]);
            centred(image[0] * k, image[1] * k)
        }
        MediaFit::Stretch => [0.0, 0.0, area[0], area[1]],
        // One image pixel on one physical pixel: whole-pixel offsets keep it sharp.
        MediaFit::Center => {
            let [x, y, w, h] = centred(image[0], image[1]);
            [x.floor(), y.floor(), w, h]
        }
        MediaFit::Tile => [0.0, 0.0, image[0], image[1]],
    }
}

/// Whether the picture repeats (the texture coordinates wrap).
#[must_use]
pub const fn tiled(fit: MediaFit) -> bool {
    matches!(fit, MediaFit::Tile)
}

/// The texture transform of a surface that shows the part of the area at `offset`, `shown`
/// pixels large, of a picture placed at `rect` (from [`placement`]): the texture coordinates are
/// `uv * [x, y] + [z, w]` for `uv` 0..1 over the surface. Inside the picture they run 0..1;
/// outside it the fill colour shows (or, tiled, the picture repeats).
#[must_use]
pub fn texture_transform(rect: [f64; 4], offset: [f64; 2], shown: [f64; 2]) -> [f32; 4] {
    let (w, h) = (rect[2].max(1e-6), rect[3].max(1e-6));
    [
        (shown[0] / w) as f32,
        (shown[1] / h) as f32,
        ((offset[0] - rect[0]) / w) as f32,
        ((offset[1] - rect[1]) / h) as f32,
    ]
}

/// The texture coordinates of the surface position `uv` under `transform`.
#[must_use]
pub fn texture_uv(transform: [f32; 4], uv: [f32; 2]) -> [f32; 2] {
    [uv[0] * transform[0] + transform[2], uv[1] * transform[1] + transform[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn close4(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| close(*x, y))
    }

    #[test]
    fn fill_modes_on_one_monitor() {
        let area = [1920.0, 1080.0];
        // A 4:3 photo on a 16:9 monitor.
        let photo = [1600.0, 1200.0];
        let cover = placement(MediaFit::Cover, photo, area);
        assert!(close4(cover, [0.0, -180.0, 1920.0, 1440.0]), "full width, cropped top and bottom: {cover:?}");
        let contain = placement(MediaFit::Contain, photo, area);
        assert!(close4(contain, [240.0, 0.0, 1440.0, 1080.0]), "full height, bars left and right: {contain:?}");
        assert!(close4(placement(MediaFit::Stretch, photo, area), [0.0, 0.0, 1920.0, 1080.0]));
        let center = placement(MediaFit::Center, [101.0, 51.0], area);
        assert_eq!(center, [909.0, 514.0, 101.0, 51.0], "whole pixels, one image pixel per screen pixel");
        assert_eq!(placement(MediaFit::Tile, [64.0, 32.0], area), [0.0, 0.0, 64.0, 32.0]);
        assert!(tiled(MediaFit::Tile) && !tiled(MediaFit::Cover));
        // A picture larger than the monitor: centred and cut at its own size.
        assert_eq!(placement(MediaFit::Center, [3840.0, 2160.0], area), [-960.0, -540.0, 3840.0, 2160.0]);
        // An unknown size counts as the area.
        assert!(close4(placement(MediaFit::Contain, [0.0, 0.0], area), [0.0, 0.0, 1920.0, 1080.0]));
    }

    /// The surface corners map to the picture's edges: cover leaves no gap, contain shows the
    /// fill colour beside the picture.
    #[test]
    fn texture_coordinates_of_the_surface() {
        let area = [1920.0, 1080.0];
        let t = texture_transform(placement(MediaFit::Cover, [1600.0, 1200.0], area), [0.0, 0.0], area);
        let top_left = texture_uv(t, [0.0, 0.0]);
        let bottom_right = texture_uv(t, [1.0, 1.0]);
        assert!(top_left[0].abs() < 1e-6 && (top_left[1] - 0.125).abs() < 1e-6, "{top_left:?}");
        assert!((bottom_right[0] - 1.0).abs() < 1e-6 && (bottom_right[1] - 0.875).abs() < 1e-6, "{bottom_right:?}");
        let t = texture_transform(placement(MediaFit::Contain, [1600.0, 1200.0], area), [0.0, 0.0], area);
        let left = texture_uv(t, [0.0, 0.5]);
        assert!(left[0] < 0.0, "outside the picture: the fill colour: {left:?}");
        assert!((texture_uv(t, [0.5, 0.5])[0] - 0.5).abs() < 1e-6, "centred");
    }

    /// Spanned over the desktop canvas: two monitors side by side show the two halves of one
    /// picture, and the edge between them is the same texture coordinate on both.
    #[test]
    fn spanning_the_canvas() {
        let canvas = [3840.0, 1080.0];
        let rect = placement(MediaFit::Cover, [5120.0, 1440.0], canvas);
        let left = texture_transform(rect, [0.0, 0.0], [1920.0, 1080.0]);
        let right = texture_transform(rect, [1920.0, 0.0], [1920.0, 1080.0]);
        for v in [0.0, 0.4, 1.0] {
            let (a, b) = (texture_uv(left, [1.0, v]), texture_uv(right, [0.0, v]));
            assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "{a:?} {b:?}");
        }
        assert!(texture_uv(left, [0.0, 0.0])[0].abs() < 1e-6 && (texture_uv(right, [1.0, 0.0])[0] - 1.0).abs() < 1e-6);
        // Tiles continue across the edge as well (the coordinates keep counting).
        let tile = placement(MediaFit::Tile, [256.0, 256.0], canvas);
        let (l, r) = (
            texture_transform(tile, [0.0, 0.0], [1920.0, 1080.0]),
            texture_transform(tile, [1920.0, 0.0], [1920.0, 1080.0]),
        );
        assert!((texture_uv(l, [1.0, 0.0])[0] - texture_uv(r, [0.0, 0.0])[0]).abs() < 1e-5);
        assert!((texture_uv(r, [0.0, 0.0])[0] - 7.5).abs() < 1e-5, "7.5 tiles to the edge");
    }

    /// A portrait (rotated) monitor beside a landscape one, both on the canvas: the portrait
    /// monitor shows the upright part of the picture that lies in its rectangle.
    #[test]
    fn rotated_monitors_on_the_canvas() {
        // Portrait monitor (1080 x 1920) at the canvas' left, a landscape one right of it, lower.
        let canvas = [3000.0, 1920.0];
        let rect = placement(MediaFit::Stretch, [3000.0, 1920.0], canvas);
        let portrait = texture_transform(rect, [0.0, 0.0], [1080.0, 1920.0]);
        let landscape = texture_transform(rect, [1080.0, 420.0], [1920.0, 1080.0]);
        let p = texture_uv(portrait, [1.0, 1.0]);
        assert!((p[0] - 0.36).abs() < 1e-6 && (p[1] - 1.0).abs() < 1e-6, "{p:?}");
        // The landscape monitor's left edge meets the portrait monitor at the same rows.
        let row = (420.0 + 540.0) / 1920.0;
        let a = texture_uv(portrait, [1.0, row as f32]);
        let b = texture_uv(landscape, [0.0, 0.5]);
        assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "{a:?} {b:?}");
        // Per monitor (no canvas) the portrait monitor is covered on its own.
        let own = placement(MediaFit::Cover, [1920.0, 1080.0], [1080.0, 1920.0]);
        assert!(close4(own, [-3500.0 / 3.0, 0.0, 10_240.0 / 3.0, 1920.0]), "{own:?}");
    }
}

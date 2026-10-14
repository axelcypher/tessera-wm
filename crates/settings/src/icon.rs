//! The Tessera icon (a 2×2 mosaic of rounded tiles, as drawn by the daemon's tray icon),
//! rendered at runtime so no resource files are needed.

/// The tile colours (blue, green, yellow, red).
const COLORS: [[u8; 3]; 4] = [[0x89, 0xb4, 0xfa], [0xa6, 0xe3, 0xa1], [0xf9, 0xe2, 0xaf], [0xf3, 0x8b, 0xa8]];

/// Draws the icon into an RGBA buffer (straight alpha) of `size × size` pixels.
#[must_use]
pub fn rgba(size: usize) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    if size < 4 {
        return px;
    }
    let gap = (size / 16).max(1);
    let tile = (size - gap) / 2;
    let radius = (tile as f32 * 0.22).max(1.0);
    for y in 0..size {
        for x in 0..size {
            let (tx, ox) = if x < tile {
                (0, x)
            } else if x >= tile + gap {
                (1, x - tile - gap)
            } else {
                continue;
            };
            let (ty, oy) = if y < tile {
                (0, y)
            } else if y >= tile + gap {
                (1, y - tile - gap)
            } else {
                continue;
            };
            if ox >= tile || oy >= tile {
                continue;
            }
            // Anti-aliased rounded corners.
            let t = tile as f32;
            let (fx, fy) = (ox as f32 + 0.5, oy as f32 + 0.5);
            let (cx, cy) = (fx.clamp(radius, t - radius), fy.clamp(radius, t - radius));
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let coverage = (radius - d + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let i = (y * size + x) * 4;
            let c = COLORS[ty * 2 + tx];
            px[i..i + 3].copy_from_slice(&c);
            px[i + 3] = (coverage * 255.0).round() as u8;
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mosaic_shape() {
        let size = 64;
        let px = rgba(size);
        assert_eq!(px.len(), size * size * 4);
        let alpha = |x: usize, y: usize| px[(y * size + x) * 4 + 3];
        assert!(alpha(0, 0) < 200, "rounded corner");
        assert_eq!(alpha(16, 16), 255, "tile centre");
        assert_eq!(alpha(48, 48), 255);
        assert_eq!(alpha(size / 2 - 1 + (size % 2), 16), 0, "gap between the tiles");
        assert_eq!(&px[(16 * size + 16) * 4..(16 * size + 16) * 4 + 3], &COLORS[0]);
        assert!(rgba(2).iter().all(|b| *b == 0));
    }
}

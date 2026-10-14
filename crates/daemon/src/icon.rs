//! The Tessera icon, drawn at runtime (no resource files are needed).

/// Draws the Tessera icon (a 2×2 mosaic of rounded tiles) into a 32-bit ARGB buffer (straight
/// alpha).
#[must_use]
pub fn icon_pixels(size: usize, paused: bool) -> Vec<u32> {
    let colors: [u32; 4] =
        if paused { [0x6c7086, 0x585b70, 0x585b70, 0x6c7086] } else { [0x89b4fa, 0xa6e3a1, 0xf9e2af, 0xf38ba8] };
    let mut px = vec![0u32; size * size];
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
            let fx = ox as f32 + 0.5;
            let fy = oy as f32 + 0.5;
            let t = tile as f32;
            let cx = fx.clamp(radius, t - radius);
            let cy = fy.clamp(radius, t - radius);
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let coverage = (radius - d + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let a = (coverage * 255.0).round() as u32;
            // Icons use straight (not premultiplied) alpha.
            px[y * size + x] = (a << 24) | (colors[ty * 2 + tx] & 0x00ff_ffff);
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_have_transparent_corners_and_gaps() {
        for size in [16, 20, 24, 32, 48] {
            let px = icon_pixels(size, false);
            assert_eq!(px.len(), size * size);
            assert!(px[0] >> 24 < 200, "the rounded corner is (partly) transparent at {size}px");
            let quarter = size / 4;
            assert_eq!(px[quarter * size + quarter] >> 24, 255, "tile centre is opaque at {size}px");
            let middle = size / 2;
            let column: Vec<u32> = (0..size).map(|y| px[y * size + middle - 1 + (size % 2)] >> 24).collect();
            assert!(column.contains(&0), "there is a gap between the tiles at {size}px");
        }
    }

    #[test]
    fn pixels_use_straight_alpha() {
        let px = icon_pixels(32, false);
        // An edge pixel with partial coverage keeps the full tile colour.
        let partial = px.iter().find(|p| (1..255).contains(&(**p >> 24))).copied().unwrap();
        assert!([0x89b4fa, 0xa6e3a1, 0xf9e2af, 0xf38ba8].contains(&(partial & 0x00ff_ffff)), "{partial:#010x}");
        assert!(px.iter().filter(|p| **p >> 24 == 0).all(|p| *p == 0), "transparent pixels are fully clear");
    }
}

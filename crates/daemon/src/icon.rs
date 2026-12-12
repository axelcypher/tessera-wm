//! The tray icon: the app symbol on its dark tile ([`tessera_common::symbol`]), readable on a
//! light and a dark notification area.

use tessera_common::symbol::{self, Look};

/// Draws the tray icon into a 32-bit ARGB buffer (straight alpha); while paused the lines are
/// grey.
#[must_use]
pub fn icon_pixels(size: usize, paused: bool) -> Vec<u32> {
    symbol::argb(size, if paused { Look::PausedTile } else { Look::Tile })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_icon_is_the_tile_with_transparent_corners() {
        for size in [16, 20, 24, 32, 40, 48] {
            let px = icon_pixels(size, false);
            assert_eq!(px.len(), size * size);
            assert_eq!(px[0], 0, "the rounded corner is clear at {size}px");
            assert_eq!(px[(size / 2) * size + size / 2] >> 24, 255, "the middle is opaque at {size}px");
            assert!(px.iter().any(|p| p & 0x00ff_ffff == 0x00ff_ffff), "white lines at {size}px");
        }
    }

    #[test]
    fn paused_differs_and_has_no_white() {
        let (on, off) = (icon_pixels(24, false), icon_pixels(24, true));
        assert_ne!(on, off);
        assert!(off.iter().all(|p| p & 0x00ff_ffff != 0x00ff_ffff));
        assert!(off.iter().filter(|p| **p >> 24 == 0).all(|p| *p == 0), "transparent pixels are fully clear");
    }
}

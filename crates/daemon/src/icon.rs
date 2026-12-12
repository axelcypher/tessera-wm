//! The tray icon: the app symbol as white lines on transparent ([`tessera_common::symbol`]),
//! like every Latinum app icon.

use tessera_common::symbol::{self, Look};

/// Draws the tray icon into a 32-bit ARGB buffer (straight alpha); while paused the lines are
/// grey.
#[must_use]
pub fn icon_pixels(size: usize, paused: bool) -> Vec<u32> {
    symbol::argb(size, if paused { Look::PausedLines } else { Look::Lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_icon_is_white_lines_on_transparent() {
        for size in [16, 20, 24, 32, 40, 48] {
            let px = icon_pixels(size, false);
            assert_eq!(px.len(), size * size);
            assert_eq!(px[0], 0, "the corner is clear at {size}px");
            assert_eq!(px[(size / 2) * size + size / 2], 0, "no tile behind the lines at {size}px");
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

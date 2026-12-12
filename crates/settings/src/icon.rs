//! The app symbol of the settings ([`tessera_common::symbol`]), drawn at runtime so no resource
//! files are needed.

use tessera_common::symbol::{self, Look};

/// The window icon: the symbol on its dark tile, RGBA (straight alpha) of `size × size` pixels.
#[must_use]
pub fn rgba(size: usize) -> Vec<u8> {
    symbol::rgba(size, Look::Tile)
}

/// The symbol for the title bar: white lines on transparent, to be tinted with the text colour
/// of the theme.
#[must_use]
pub fn lines_rgba(size: usize) -> Vec<u8> {
    symbol::rgba(size, Look::Lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_and_title_bar_symbol() {
        let size = 64;
        let tile = rgba(size);
        assert_eq!(tile.len(), size * size * 4);
        assert_eq!(tile[3], 0, "the rounded corner of the tile is clear");
        assert_eq!(tile[((size / 2) * size + 4) * 4 + 3], 255, "the tile is opaque");
        let lines = lines_rgba(18);
        assert_eq!(lines.len(), 18 * 18 * 4);
        assert!(lines.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == [255; 3]), "white for tinting");
        assert!(lines.chunks_exact(4).any(|p| p[3] == 255));
    }
}

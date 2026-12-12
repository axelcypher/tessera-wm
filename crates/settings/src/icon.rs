//! The app symbol of the settings ([`tessera_common::symbol`]), drawn at runtime so no resource
//! files are needed.

use tessera_common::symbol::{self, Look};

/// The symbol as white lines on transparent, RGBA (straight alpha) of `size × size` pixels: the
/// window icon, and in the title bar tinted with the text colour of the theme.
#[must_use]
pub fn rgba(size: usize) -> Vec<u8> {
    symbol::rgba(size, Look::Lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_and_title_bar_symbol() {
        let size = 64;
        let icon = rgba(size);
        assert_eq!(icon.len(), size * size * 4);
        assert_eq!(icon[3], 0, "the corner is clear");
        assert_eq!(icon[((size / 2) * size + size / 2) * 4 + 3], 0, "no tile behind the lines");
        let lines = rgba(18);
        assert_eq!(lines.len(), 18 * 18 * 4);
        assert!(lines.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == [255; 3]), "white for tinting");
        assert!(lines.chunks_exact(4).any(|p| p[3] == 255));
    }
}

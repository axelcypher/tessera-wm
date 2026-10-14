//! Writes the Tessera icon as a multi-resolution `.ico` file (used by the installer).
//!
//! `cargo run -p tessera-daemon --example write_icon -- packaging/tessera.ico`

use std::io::{self, Write};

use tessera_daemon::icon::icon_pixels;

const SIZES: [usize; 7] = [16, 20, 24, 32, 48, 64, 256];

/// One icon image: a 32-bit bottom-up DIB followed by an (unused, all-zero) AND mask.
fn dib(size: usize) -> Vec<u8> {
    let pixels = icon_pixels(size, false);
    let mut out = Vec::new();
    let side = u32::try_from(size).unwrap_or(256);
    // BITMAPINFOHEADER; the height covers the colour bitmap and the mask.
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&side.to_le_bytes());
    out.extend_from_slice(&(side * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            // ARGB → BGRA in memory (little endian u32).
            out.extend_from_slice(&pixels[y * size + x].to_le_bytes());
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    out.resize(out.len() + mask_row * size, 0);
    out
}

fn main() -> io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "tessera.ico".to_owned());
    let images: Vec<Vec<u8>> = SIZES.iter().map(|s| dib(*s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&u16::try_from(SIZES.len()).unwrap_or(0).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len();
    for (size, image) in SIZES.iter().zip(&images) {
        let side = u8::try_from(*size).unwrap_or(0); // 0 means 256
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&u32::try_from(image.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
        offset += image.len();
    }
    for image in &images {
        out.extend_from_slice(image);
    }
    std::fs::File::create(&path)?.write_all(&out)?;
    writeln!(io::stdout(), "wrote {path} ({} bytes)", out.len())
}

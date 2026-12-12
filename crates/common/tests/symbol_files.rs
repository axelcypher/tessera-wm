//! The icon files drawn from the app symbol ([`tessera_common::symbol`]): the program and
//! installer icon `packaging/tessera.ico` and the Stream Deck plugin icon
//! `crates/streamdeck/plugin/imgs/plugin.png` / `plugin@2x.png`.
//!
//! The test compares the pixels of the files with the symbol; `TESSERA_BLESS=1 cargo test -p
//! tessera-common --test symbol_files` writes them anew.

// Test helpers: a broken file or encoder should fail the test.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use tessera_common::symbol::{Look, rgba};

/// The sizes in `tessera.ico` (100 % to 250 % of the small icon, 48, 64 and 256 for Explorer).
const ICO_SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
/// The Stream Deck plugin icon and its double size.
const PLUGIN_PNGS: [(&str, usize); 2] = [("plugin.png", 256), ("plugin@2x.png", 512)];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ico_path() -> PathBuf {
    root().join("packaging/tessera.ico")
}

fn plugin_path(name: &str) -> PathBuf {
    root().join("crates/streamdeck/plugin/imgs").join(name)
}

fn encode_png(size: usize, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let side = u32::try_from(size).unwrap();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    out
}

/// Decodes an 8-bit RGBA PNG: its side and pixels.
fn decode_png(bytes: &[u8]) -> (usize, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Rgba, png::BitDepth::Eight));
    assert_eq!(info.width, info.height);
    buf.truncate(info.buffer_size());
    (info.width as usize, buf)
}

/// One icon image as a 32-bit bottom-up DIB with its AND mask (set where fully transparent).
fn dib(size: usize, pixels: &[u8]) -> Vec<u8> {
    let side = u32::try_from(size).unwrap();
    let mut out = Vec::new();
    // BITMAPINFOHEADER; the height covers the colour bitmap and the mask.
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&side.to_le_bytes());
    out.extend_from_slice(&(side * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for p in pixels[y * size * 4..(y + 1) * size * 4].chunks_exact(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    let row = size.div_ceil(32) * 4;
    for y in (0..size).rev() {
        let mut mask = vec![0u8; row];
        for x in 0..size {
            if pixels[(y * size + x) * 4 + 3] == 0 {
                mask[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&mask);
    }
    out
}

/// Reads the colour bitmap of a 32-bit DIB written by [`dib`] back to top-down RGBA.
fn read_dib(bytes: &[u8]) -> (usize, Vec<u8>) {
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!(word(0), 40, "BITMAPINFOHEADER");
    assert_eq!(u16::from_le_bytes([bytes[14], bytes[15]]), 32, "32 bits per pixel");
    let size = word(4) as usize;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in (0..size).rev() {
        let start = 40 + y * size * 4;
        for p in bytes[start..start + size * 4].chunks_exact(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    (size, out)
}

/// The `.ico` file: DIBs for the small sizes, a PNG for 256 px.
fn encode_ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = ICO_SIZES
        .iter()
        .map(|&size| {
            let pixels = rgba(size, Look::Lines);
            if size >= 256 { encode_png(size, &pixels) } else { dib(size, &pixels) }
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&u16::try_from(ICO_SIZES.len()).unwrap().to_le_bytes());
    let mut offset = 6 + 16 * ICO_SIZES.len();
    for (size, image) in ICO_SIZES.iter().zip(&images) {
        let side = u8::try_from(*size).unwrap_or(0); // 0 means 256
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&u32::try_from(image.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset).unwrap().to_le_bytes());
        offset += image.len();
    }
    for image in &images {
        out.extend_from_slice(image);
    }
    out
}

/// The images of an `.ico` file: side and top-down RGBA pixels.
fn decode_ico(bytes: &[u8]) -> Vec<(usize, Vec<u8>)> {
    let half = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!((half(0), half(2)), (0, 1), "an icon file");
    (0..usize::from(half(4)))
        .map(|i| {
            let entry = 6 + 16 * i;
            let (len, at) = (word(entry + 8), word(entry + 12));
            let image = &bytes[at..at + len];
            if image.starts_with(b"\x89PNG\r\n\x1a\n") { decode_png(image) } else { read_dib(image) }
        })
        .collect()
}

/// Whether two RGBA buffers agree (one step of rounding is allowed).
fn same_pixels(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 1)
}

fn blessing() -> bool {
    std::env::var_os("TESSERA_BLESS").is_some()
}

const STALE: &str = "run `TESSERA_BLESS=1 cargo test -p tessera-common --test symbol_files`";

#[test]
fn the_ico_file_shows_the_symbol() {
    if blessing() {
        std::fs::write(ico_path(), encode_ico()).unwrap();
    }
    let bytes = std::fs::read(ico_path()).unwrap();
    let images = decode_ico(&bytes);
    let sizes: Vec<usize> = images.iter().map(|(s, _)| *s).collect();
    assert_eq!(sizes, ICO_SIZES, "packaging/tessera.ico has other sizes: {STALE}");
    for (size, pixels) in &images {
        assert!(
            same_pixels(pixels, &rgba(*size, Look::Lines)),
            "{size} px in packaging/tessera.ico is outdated: {STALE}"
        );
    }
    let png = &bytes[u32::from_le_bytes(bytes[6 + 16 * 7 + 12..6 + 16 * 7 + 16].try_into().unwrap()) as usize..];
    assert!(png.starts_with(b"\x89PNG"), "the 256 px image is a PNG");
}

#[test]
fn the_stream_deck_plugin_icons_show_the_symbol() {
    for (name, size) in PLUGIN_PNGS {
        let path = plugin_path(name);
        if blessing() {
            std::fs::write(&path, encode_png(size, &rgba(size, Look::Lines))).unwrap();
        }
        let (side, pixels) = decode_png(&std::fs::read(&path).unwrap());
        assert_eq!(side, size, "{name}");
        assert!(same_pixels(&pixels, &rgba(size, Look::Lines)), "{name} is outdated: {STALE}");
    }
}

//! Program icons for the stackbar tabs, as premultiplied BGRA pixels.
//!
//! Only sources that send the window no message are used: the icon of its window class, then
//! the icon of its executable. `WM_GETICON` would ask the application itself, and a hung
//! application must never block the platform thread. Windows of packaged (UWP) apps are hosted
//! by `ApplicationFrameHost.exe`, whose icon would be wrong for all of them: they get none.

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GdiFlush, HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, HICON, LR_DEFAULTCOLOR,
    PrivateExtractIconsW,
};

use super::info::window_process_path;
use crate::stackbar::icon_pixel;

/// A square icon: `size * size` premultiplied BGRA pixels, rows top down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    /// Width and height in pixels.
    pub size: u32,
    /// The pixels.
    pub pixels: Vec<u8>,
}

/// The program icon of window `h` at `size` pixels, `None` if it has none.
pub fn window_icon(h: HWND, size: i32) -> Option<IconImage> {
    if !(8..=256).contains(&size) {
        return None;
    }
    let (first, second) = if size <= 20 { (GCLP_HICONSM, GCLP_HICON) } else { (GCLP_HICON, GCLP_HICONSM) };
    for index in [first, second] {
        // SAFETY: reads a class attribute; no message is sent to the window.
        let raw = unsafe { GetClassLongPtrW(h, index) };
        if raw != 0 {
            // The class icon is shared with every window of the class: it is not destroyed.
            if let Some(image) = icon_image(HICON(raw as *mut c_void), size) {
                return Some(image);
            }
        }
    }
    let path = window_process_path(h)?;
    if path.rsplit(['\\', '/']).next().is_some_and(|exe| exe.eq_ignore_ascii_case("ApplicationFrameHost.exe")) {
        return None;
    }
    executable_icon(&path, size)
}

/// The first icon of an executable at `size` pixels.
fn executable_icon(path: &str, size: i32) -> Option<IconImage> {
    let mut name = [0u16; 260];
    let wide: Vec<u16> = path.encode_utf16().collect();
    if wide.len() >= name.len() {
        return None;
    }
    name[..wide.len()].copy_from_slice(&wide);
    let mut icons = [HICON::default()];
    // SAFETY: NUL-terminated path in a buffer of MAX_PATH characters; room for one icon.
    let found = unsafe { PrivateExtractIconsW(&name, 0, size, size, Some(&mut icons), None, LR_DEFAULTCOLOR.0) };
    if found == 0 || found == u32::MAX || icons[0].is_invalid() {
        return None;
    }
    let image = icon_image(icons[0], size);
    // SAFETY: the icon was created by PrivateExtractIconsW for us.
    unsafe {
        let _ = DestroyIcon(icons[0]);
    }
    image
}

/// Draws `icon` over a uniform background (`0` black, `255` white) into BGRA pixels.
fn draw_over(icon: HICON, size: i32, background: u8) -> Option<Vec<u8>> {
    let len = usize::try_from(size).ok()?.pow(2) * 4;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: a memory DC and a DIB section of our own; the bits pointer is valid for `len` bytes
    // while the bitmap exists, and GdiFlush completes the drawing before the bits are read. Every
    // object is selected out and deleted before returning.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, HGDIOBJ(bitmap.0));
        let mut out = None;
        if !bits.is_null() {
            std::ptr::write_bytes(bits.cast::<u8>(), background, len);
            if DrawIconEx(dc, 0, 0, icon, size, size, 0, None, DI_NORMAL).is_ok() {
                let _ = GdiFlush();
                out = Some(std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec());
            }
        }
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(dc);
        out
    }
}

/// Converts an icon into premultiplied pixels at `size` (`None` if it is fully transparent).
pub fn icon_image(icon: HICON, size: i32) -> Option<IconImage> {
    let black = draw_over(icon, size, 0)?;
    let white = draw_over(icon, size, 255)?;
    let pixels: Vec<u8> = black
        .chunks_exact(4)
        .zip(white.chunks_exact(4))
        .flat_map(|(b, w)| icon_pixel([b[0], b[1], b[2], b[3]], [w[0], w[1], w[2], w[3]]))
        .collect();
    if pixels.chunks_exact(4).all(|p| p[3] == 0) {
        return None;
    }
    Some(IconImage { size: u32::try_from(size).ok()?, pixels })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use windows::Win32::UI::WindowsAndMessaging::{IDI_APPLICATION, LoadIconW};

    use super::*;

    #[test]
    fn a_system_icon_becomes_premultiplied_pixels() {
        // SAFETY: loads a shared system icon (not destroyed).
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap();
        let image = icon_image(icon, 32).expect("the application icon has visible pixels");
        assert_eq!(image.size, 32);
        assert_eq!(image.pixels.len(), 32 * 32 * 4);
        assert!(image.pixels.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "premultiplied");
        assert!(image.pixels.chunks_exact(4).any(|p| p[3] == 255), "opaque pixels");
    }

    #[test]
    fn sizes_out_of_range_give_no_icon() {
        assert_eq!(window_icon(HWND::default(), 4), None);
        assert_eq!(window_icon(HWND::default(), 1000), None);
    }
}

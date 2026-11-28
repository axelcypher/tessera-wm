//! Program icons as premultiplied BGRA pixels, for the stackbar tabs of the daemon and the
//! taskbar widget of the bar.
//!
//! Only sources that send the window no message are used: the icon of its window class, then
//! the icon of its executable. `WM_GETICON` would ask the application itself, and a hung
//! application must never block the caller. Windows of packaged (UWP) apps are hosted by
//! `ApplicationFrameHost.exe`, whose icon would be wrong for all of them ([`is_shared_host`]).
//!
//! The class icon is in memory (`class_icon`, Windows); reading the icon of an executable
//! (`executable_icon`, Windows) means file I/O (slow on a network drive), so callers do it on a
//! background thread.

/// A square icon: `size * size` premultiplied BGRA pixels, rows top down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    /// Width and height in pixels.
    pub size: u32,
    /// The pixels.
    pub pixels: Vec<u8>,
}

/// Icon sizes worth converting.
pub const SIZES: std::ops::RangeInclusive<i32> = 8..=256;

/// The premultiplied pixel of an icon from the same pixel drawn over black and over white:
/// over black a pixel is `alpha * colour`, over white `alpha * colour + (1 - alpha) * 255`, so
/// the difference gives the alpha. This works for icons with an alpha channel and for old icons
/// with a transparency mask alike.
#[must_use]
pub fn icon_pixel(on_black: [u8; 4], on_white: [u8; 4]) -> [u8; 4] {
    let diff: u32 = (0..3).map(|i| u32::from(on_white[i].saturating_sub(on_black[i]))).sum();
    // At most 255: the sum of three differences is at most 765.
    #[allow(clippy::cast_possible_truncation)]
    let alpha = (255 - (diff + 1) / 3).min(255) as u8;
    [on_black[0].min(alpha), on_black[1].min(alpha), on_black[2].min(alpha), alpha]
}

/// Whether the executable icon of `path` would be wrong for its windows (the host of packaged
/// apps).
#[must_use]
pub fn is_shared_host(path: &str) -> bool {
    path.rsplit(['\\', '/']).next().is_some_and(|exe| exe.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
}

#[cfg(windows)]
pub use win::{class_icon, executable_icon, icon_image};

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GdiFlush, HGDIOBJ, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DI_NORMAL, DestroyIcon, DrawIconEx, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, HICON, LR_DEFAULTCOLOR,
        PrivateExtractIconsW,
    };

    use super::{IconImage, SIZES, icon_pixel};

    /// The icon of the window class of `h` at `size` pixels (no file I/O, no message).
    pub fn class_icon(h: HWND, size: i32) -> Option<IconImage> {
        if !SIZES.contains(&size) {
            return None;
        }
        let (first, second) = if size <= 20 { (GCLP_HICONSM, GCLP_HICON) } else { (GCLP_HICON, GCLP_HICONSM) };
        [first, second].into_iter().find_map(|index| {
            // SAFETY: reads a class attribute; no message is sent to the window.
            let raw = unsafe { GetClassLongPtrW(h, index) };
            // The class icon is shared with every window of the class: it is not destroyed.
            (raw != 0).then(|| icon_image(HICON(raw as *mut c_void), size)).flatten()
        })
    }

    /// The first icon of an executable at `size` pixels (reads the file).
    pub fn executable_icon(path: &str, size: i32) -> Option<IconImage> {
        if !SIZES.contains(&size) || path.is_empty() {
            return None;
        }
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
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a memory DC and a DIB section of our own; the bits pointer is valid for `len`
        // bytes while the bitmap exists, and GdiFlush completes the drawing before the bits are
        // read. Every object is selected out and deleted before returning.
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

        use std::sync::Mutex;

        use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};
        use windows::Win32::UI::WindowsAndMessaging::{IDI_APPLICATION, LoadIconW};

        use super::*;

        /// Serialises the tests that count the GDI objects of the process.
        fn gdi_test_lock() -> std::sync::MutexGuard<'static, ()> {
            static LOCK: Mutex<()> = Mutex::new(());
            LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
        }

        fn gui_objects() -> (u32, u32) {
            // SAFETY: pseudo handle of the own process.
            unsafe {
                let p = GetCurrentProcess();
                (GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS))
            }
        }

        fn system_exe(name: &str) -> String {
            let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
            format!(r"{root}\{name}")
        }

        #[test]
        fn executable_icons_do_not_leak() {
            let _gdi = gdi_test_lock();
            let paths =
                [system_exe("explorer.exe"), system_exe(r"System32\notepad.exe"), system_exe(r"System32\cmd.exe")];
            for p in &paths {
                assert!(executable_icon(p, 16).is_some(), "{p}");
            }
            let before = gui_objects();
            for i in 0..300usize {
                let size = [16, 20, 24, 32][i % 4];
                let image = executable_icon(&paths[i % 3], size).unwrap();
                assert_eq!(image.pixels.len(), usize::try_from(size * size * 4).unwrap());
            }
            assert_eq!(before, gui_objects(), "the icons and the DIBs of the conversion are released");
        }

        #[test]
        fn missing_files_give_no_icon() {
            let _gdi = gdi_test_lock();
            assert_eq!(executable_icon(r"C:\does\not\exist\nothing.exe", 16), None);
            assert_eq!(executable_icon("", 16), None);
        }

        #[test]
        fn a_system_icon_becomes_premultiplied_pixels() {
            let _gdi = gdi_test_lock();
            // SAFETY: loads a shared system icon (not destroyed).
            let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap();
            let image = icon_image(icon, 32).expect("the application icon has visible pixels");
            assert_eq!(image.size, 32);
            assert_eq!(image.pixels.len(), 32 * 32 * 4);
            assert!(
                image.pixels.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]),
                "premultiplied"
            );
            assert!(image.pixels.chunks_exact(4).any(|p| p[3] == 255), "opaque pixels");
        }

        #[test]
        fn sizes_out_of_range_give_no_icon() {
            assert_eq!(class_icon(HWND::default(), 4), None);
            assert_eq!(executable_icon(r"C:\Windows\explorer.exe", 1000), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_hosts_are_recognised() {
        assert!(is_shared_host(r"C:\Windows\System32\ApplicationFrameHost.exe"));
        assert!(is_shared_host("applicationframehost.exe"));
        assert!(!is_shared_host(r"C:\Windows\System32\notepad.exe"));
    }

    #[test]
    fn pixels_over_black_and_white_give_the_alpha() {
        assert_eq!(icon_pixel([0, 0, 0, 0], [255, 255, 255, 0]), [0, 0, 0, 0], "transparent");
        assert_eq!(icon_pixel([10, 20, 30, 0], [10, 20, 30, 0]), [10, 20, 30, 255], "opaque");
    }
}

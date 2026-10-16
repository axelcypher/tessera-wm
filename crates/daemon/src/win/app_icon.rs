//! Program icons for the stackbar tabs, as premultiplied BGRA pixels.
//!
//! Only sources that send the window no message are used: the icon of its window class, then
//! the icon of its executable. `WM_GETICON` would ask the application itself, and a hung
//! application must never block the platform thread. Windows of packaged (UWP) apps are hosted
//! by `ApplicationFrameHost.exe`, whose icon would be wrong for all of them: they get none.
//!
//! The class icon is in memory and read on the platform thread ([`class_icon`]). Reading the
//! icon of an executable means file I/O (slow on a network drive), so it is done by a
//! background thread ([`IconLoader`]); the tab is drawn without the icon until it arrives.

use std::ffi::c_void;

use crossbeam_channel::Sender;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GdiFlush, HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, GetClassNameW, HICON,
    LR_DEFAULTCOLOR, PrivateExtractIconsW,
};

use crate::stackbar::icon_pixel;

/// A square icon: `size * size` premultiplied BGRA pixels, rows top down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    /// Width and height in pixels.
    pub size: u32,
    /// The pixels.
    pub pixels: Vec<u8>,
}

/// Icon sizes worth converting.
const SIZES: std::ops::RangeInclusive<i32> = 8..=256;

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

/// The class name of window `h` (no message is sent).
pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: valid buffer; reads window data without sending a message.
    let len = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0).min(buf.len())])
}

/// Whether the executable icon of `path` would be wrong for its windows (the host of packaged
/// apps).
#[must_use]
pub fn is_shared_host(path: &str) -> bool {
    path.rsplit(['\\', '/']).next().is_some_and(|exe| exe.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
}

/// The icon of an executable as loaded by an [`IconLoader`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedIcon {
    /// The executable.
    pub path: String,
    /// The requested size in pixels.
    pub size: i32,
    /// The icon (`None`: the file has none or cannot be read).
    pub image: Option<IconImage>,
}

/// Reads the icons of executables on a background thread and hands each result to a callback
/// (which wakes the platform thread). The thread starts with the first request and ends when the
/// loader is dropped.
pub struct IconLoader {
    deliver: Option<Box<dyn Fn(LoadedIcon) + Send>>,
    tx: Option<Sender<(String, i32)>>,
}

impl std::fmt::Debug for IconLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IconLoader").field("running", &self.tx.is_some()).finish_non_exhaustive()
    }
}

impl IconLoader {
    /// A loader that reports every icon to `deliver` (called on the background thread).
    pub fn new(deliver: impl Fn(LoadedIcon) + Send + 'static) -> Self {
        Self { deliver: Some(Box::new(deliver)), tx: None }
    }

    /// Asks for the icon of `path` at `size` pixels. Returns `false` if it cannot be loaded (the
    /// thread could not be started).
    pub fn request(&mut self, path: &str, size: i32) -> bool {
        if self.tx.is_none() {
            let Some(deliver) = self.deliver.take() else { return false };
            let (tx, rx) = crossbeam_channel::unbounded::<(String, i32)>();
            let spawned = std::thread::Builder::new().name("stackbar-icons".into()).spawn(move || {
                for (path, size) in rx {
                    let image = executable_icon(&path, size);
                    deliver(LoadedIcon { path, size, image });
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("cannot start the thread that loads program icons: {e}");
                return false;
            }
            self.tx = Some(tx);
        }
        self.tx.as_ref().is_some_and(|tx| tx.send((path.to_owned(), size)).is_ok())
    }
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

    fn system_exe(name: &str) -> String {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        format!(r"{root}\{name}")
    }

    #[test]
    fn executable_icons_do_not_leak() {
        let _gdi = crate::win::gdi_test_lock();
        let paths = [system_exe("explorer.exe"), system_exe(r"System32\notepad.exe"), system_exe(r"System32\cmd.exe")];
        for p in &paths {
            assert!(executable_icon(p, 16).is_some(), "{p}");
        }
        let before = crate::win::gui_objects();
        for i in 0..300usize {
            let size = [16, 20, 24, 32][i % 4];
            let image = executable_icon(&paths[i % 3], size).unwrap();
            assert_eq!(image.pixels.len(), usize::try_from(size * size * 4).unwrap());
        }
        assert_eq!(before, crate::win::gui_objects(), "the icons and the DIBs of the conversion are released");
    }

    #[test]
    fn missing_files_and_shared_hosts_give_no_icon() {
        let _gdi = crate::win::gdi_test_lock();
        assert_eq!(executable_icon(r"C:\does\not\exist\nothing.exe", 16), None);
        assert_eq!(executable_icon("", 16), None);
        assert!(is_shared_host(r"C:\Windows\System32\ApplicationFrameHost.exe"));
        assert!(!is_shared_host(r"C:\Windows\System32\notepad.exe"));
    }

    #[test]
    fn the_loader_reads_icons_in_the_background() {
        let _gdi = crate::win::gdi_test_lock();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut loader = IconLoader::new(move |icon| {
            let _ = tx.send((icon, std::thread::current().name().map(str::to_owned)));
        });
        let path = system_exe(r"System32\notepad.exe");
        assert!(loader.request(&path, 16));
        assert!(loader.request(r"C:\does\not\exist.exe", 16));
        let (first, thread) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!((first.path.as_str(), first.size), (path.as_str(), 16));
        assert!(first.image.is_some());
        assert_eq!(thread.as_deref(), Some("stackbar-icons"), "not on the calling thread");
        let (second, _) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(second.image, None);
    }

    #[test]
    fn a_system_icon_becomes_premultiplied_pixels() {
        let _gdi = crate::win::gdi_test_lock();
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
        assert_eq!(class_icon(HWND::default(), 4), None);
        assert_eq!(executable_icon(r"C:\Windows\explorer.exe", 1000), None);
    }
}

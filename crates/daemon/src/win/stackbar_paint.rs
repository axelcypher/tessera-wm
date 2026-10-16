//! Draws a stackbar into premultiplied BGRA pixels for a layered window.
//!
//! Direct2D (software render target bound to a 32 bit DIB section) with DirectWrite text, the
//! same text stack as the status bar: the same font (Segoe UI Variable Text, falling back to
//! Segoe UI), grayscale antialiasing (ClearType needs an opaque background), antialiased
//! rounded corners and an ellipsis for long titles. The target's DPI is 96, so one DIP is one
//! physical pixel and the geometry of [`crate::stackbar`] is used as is. The pixels are handed to
//! `UpdateLayeredWindow` by the caller ([`Painter::dc`]); nothing here needs a window, so the
//! tests draw offscreen.

use std::ffi::c_void;

use tessera_core::settings::StackbarSettings;
use tessera_core::{Color, Stackbar};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, RECT};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteFontCollection, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GdiFlush, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::core::{BOOL, PCWSTR, Result};
use windows_numerics::Vector2;

use super::app_icon::IconImage;
use crate::stackbar::{
    TabLook, TabSpan, accent_line, corner_radius, display_title, scale, tab_layout, tab_look, tab_parts,
};

/// The fallback when the configured font is not installed (Windows 10 has no Segoe UI Variable).
const FALLBACK_FAMILY: &str = "Segoe UI";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Straight-alpha colour for Direct2D (which premultiplies when drawing).
fn d2d_color(c: Color) -> D2D1_COLOR_F {
    let [r, g, b, a] = c.to_f32();
    D2D1_COLOR_F { r, g, b, a }
}

/// A 32 bit top-down DIB section selected into a memory DC.
#[derive(Debug)]
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    /// The pixels (read back by the tests).
    #[cfg_attr(not(test), allow(dead_code))]
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Canvas {
    fn new(width: i32, height: i32) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a memory DC and a DIB section of our own; on failure everything created so far
        // is deleted. The bitmap stays selected until Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bits: *mut c_void = std::ptr::null_mut();
            match CreateDIBSection(Some(dc), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0) {
                Ok(bitmap) if !bits.is_null() => {
                    let old = SelectObject(dc, HGDIOBJ(bitmap.0));
                    Some(Self { dc, bitmap, old, bits: bits.cast(), width, height })
                }
                Ok(bitmap) => {
                    let _ = DeleteObject(HGDIOBJ(bitmap.0));
                    let _ = DeleteDC(dc);
                    None
                }
                Err(_) => {
                    let _ = DeleteDC(dc);
                    None
                }
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the objects were created in `new` and are released once.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The text format for one font family and size.
#[derive(Debug)]
struct Font {
    family: String,
    size: f32,
    format: IDWriteTextFormat,
}

/// Draws stackbars (one renderer for all bars of the platform thread).
#[derive(Debug)]
pub struct Painter {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: Option<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)>,
    canvas: Option<Canvas>,
    font: Option<Font>,
    /// The missing font family last reported (reported once).
    reported_font: Option<String>,
}

impl Painter {
    /// Creates the device independent factories.
    pub fn new() -> Result<Self> {
        // SAFETY: plain factory creation without options.
        let d2d: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }?;
        // SAFETY: plain factory creation.
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
        Ok(Self { d2d, dwrite, target: None, canvas: None, font: None, reported_font: None })
    }

    fn create_target(&self) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            // Software: a few small bars are drawn faster on the CPU than copied back from a GPU,
            // and a software target is never lost with the graphics device.
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        // SAFETY: valid property struct; plain COM calls on the new target.
        unsafe {
            let target = self.d2d.CreateDCRenderTarget(&raw const props)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&d2d_color(Color::WHITE), None)?;
            Ok((target, brush))
        }
    }

    fn ensure_canvas(&mut self, width: i32, height: i32) -> Option<&Canvas> {
        let fits = self.canvas.as_ref().is_some_and(|c| c.width >= width && c.height >= height);
        if !fits {
            let (w, h) = self.canvas.as_ref().map_or((width, height), |c| (c.width.max(width), c.height.max(height)));
            self.canvas = None;
            self.canvas = Canvas::new(w, h);
        }
        self.canvas.as_ref()
    }

    fn has_family(&self, family: &str) -> bool {
        let mut collection: Option<IDWriteFontCollection> = None;
        // SAFETY: valid out pointer.
        if unsafe { self.dwrite.GetSystemFontCollection(&raw mut collection, false) }.is_err() {
            return true;
        }
        let Some(collection) = collection else { return true };
        let name = wide(family);
        let (mut index, mut exists) = (0u32, BOOL(0));
        // SAFETY: NUL-terminated name and valid out pointers.
        unsafe { collection.FindFamilyName(PCWSTR(name.as_ptr()), &raw mut index, &raw mut exists) }.is_ok()
            && exists.as_bool()
    }

    fn ensure_font(&mut self, settings: &StackbarSettings, dpi: u32) -> Result<()> {
        let points = if settings.font_size.is_finite() { settings.font_size.clamp(4.0, 72.0) } else { 10.0 };
        let size = points * dpi.max(1) as f32 / 72.0;
        if self.font.as_ref().is_some_and(|f| f.family == settings.font_family && (f.size - size).abs() < 0.01) {
            return Ok(());
        }
        let configured = settings.font_family.trim();
        let family = if !configured.is_empty() && self.has_family(configured) {
            configured.to_owned()
        } else {
            // Once per configured family, not with every new size (monitors of different DPI).
            if self.reported_font.as_deref() != Some(configured) {
                tracing::info!("stackbar font '{configured}' is not installed; using '{FALLBACK_FAMILY}'");
                self.reported_font = Some(configured.to_owned());
            }
            FALLBACK_FAMILY.to_owned()
        };
        let name = wide(&family);
        let mut locale = [0u16; 85];
        // SAFETY: writable buffer of LOCALE_NAME_MAX_LENGTH characters.
        if unsafe { GetUserDefaultLocaleName(&mut locale) } <= 0 {
            locale = [0; 85];
            for (dst, src) in locale.iter_mut().zip("en-us".encode_utf16()) {
                *dst = src;
            }
        }
        let trimming =
            DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        // SAFETY: NUL-terminated strings that outlive the calls; plain setters on the new format.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                PCWSTR(name.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale.as_ptr()),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(&raw const trimming, &sign)?;
            format
        };
        self.font = Some(Font { family: settings.font_family.clone(), size, format });
        Ok(())
    }

    /// Lays out a title for a text area of `width` x `height` pixels (shortened with an ellipsis
    /// when it does not fit). Needs a font (`paint` or `ensure_font` first).
    fn text_layout(&self, title: &str, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        let Some(font) = &self.font else { return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL)) };
        let text: Vec<u16> = display_title(title).encode_utf16().collect();
        // SAFETY: the text outlives the call.
        unsafe { self.dwrite.CreateTextLayout(&text, &font.format, width.max(1.0), height.max(1.0)) }
    }

    /// Draws `bar` at `width` x `height` pixels for a monitor of `dpi`; `icons[i]` is the icon of
    /// tab `i`. Returns the tabs as laid out (the click targets). The pixels are then in
    /// [`Self::dc`], top left `width` x `height`.
    pub fn paint(
        &mut self,
        bar: &Stackbar,
        width: i32,
        height: i32,
        dpi: u32,
        settings: &StackbarSettings,
        icons: &[Option<&IconImage>],
    ) -> Result<Vec<TabSpan>> {
        let (width, height) = (width.max(1), height.max(1));
        let fail = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
        self.ensure_font(settings, dpi)?;
        let dc = self.ensure_canvas(width, height).ok_or_else(fail)?.dc;
        if self.target.is_none() {
            self.target = Some(self.create_target()?);
        }
        let tabs = tab_layout(width, bar.tabs.len(), scale(settings.tab_width, dpi), scale(settings.gap, dpi));
        let (target, brush) = self.target.as_ref().ok_or_else(fail)?;
        let full = RECT { left: 0, top: 0, right: width, bottom: height };
        // SAFETY: the canvas DC stays valid during the draw; every pointer passed refers to a
        // local that outlives the call; clips are pushed and popped in pairs, and EndDraw always
        // follows BeginDraw.
        let result = unsafe {
            target.BindDC(dc, &raw const full)?;
            target.BeginDraw();
            target.Clear(Some(&d2d_color(Color::TRANSPARENT)));
            for (i, (tab, span)) in bar.tabs.iter().zip(&tabs).enumerate() {
                let look = tab_look(i, bar.focused, bar.active);
                let (background, text) = if look == TabLook::Focused {
                    (settings.focused_background, settings.focused_text)
                } else {
                    (settings.unfocused_background, settings.unfocused_text)
                };
                let clip =
                    D2D_RECT_F { left: span.x as f32, top: 0.0, right: span.right() as f32, bottom: height as f32 };
                target.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_ALIASED);
                if background.a > 0 {
                    brush.SetColor(&d2d_color(background));
                    let radius = corner_radius(settings.corner_radius, dpi, *span, height);
                    if radius > 0.0 {
                        // Rounded at the top, flush with the window at the bottom: the lower
                        // corners lie below the clip.
                        let shape = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { bottom: height as f32 + radius, ..clip },
                            radiusX: radius,
                            radiusY: radius,
                        };
                        target.FillRoundedRectangle(&raw const shape, brush);
                    } else {
                        target.FillRectangle(&raw const clip, brush);
                    }
                }
                if look == TabLook::Front && settings.focused_background.a > 0 {
                    // The visible tab of a stack without the focus: a line in the accent colour
                    // along its lower edge, next to its window.
                    brush.SetColor(&d2d_color(settings.focused_background));
                    let line = D2D_RECT_F { top: (height - accent_line(dpi).min(height)) as f32, ..clip };
                    target.FillRectangle(&raw const line, brush);
                }
                let icon = icons.get(i).copied().flatten().filter(|_| settings.show_icons);
                let parts = tab_parts(*span, height, dpi, icon.is_some());
                if let (Some(area), Some(image)) = (parts.icon, icon) {
                    let props = D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                    };
                    let size = D2D_SIZE_U { width: image.size, height: image.size };
                    match target.CreateBitmap(
                        size,
                        Some(image.pixels.as_ptr().cast()),
                        image.size * 4,
                        &raw const props,
                    ) {
                        Ok(bitmap) => {
                            let dest = D2D_RECT_F {
                                left: area.x as f32,
                                top: area.y as f32,
                                right: (area.x + area.width) as f32,
                                bottom: (area.y + area.height) as f32,
                            };
                            target.DrawBitmap(
                                &bitmap,
                                Some(&raw const dest),
                                1.0,
                                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            );
                        }
                        Err(e) => tracing::debug!("cannot create a stackbar icon bitmap: {e}"),
                    }
                }
                if let Some(area) = parts.text
                    && text.a > 0
                {
                    match self.text_layout(&tab.title, area.width as f32, area.height as f32) {
                        Ok(layout) => {
                            brush.SetColor(&d2d_color(text));
                            target.DrawTextLayout(
                                Vector2 { X: area.x as f32, Y: area.y as f32 },
                                &layout,
                                brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            );
                        }
                        Err(e) => tracing::debug!("cannot lay out a stackbar title: {e}"),
                    }
                }
                target.PopAxisAlignedClip();
            }
            let result = target.EndDraw(None, None);
            let _ = GdiFlush();
            result
        };
        if let Err(e) = result {
            if e.code() == D2DERR_RECREATE_TARGET {
                self.target = None;
            }
            return Err(e);
        }
        Ok(tabs)
    }

    /// The memory DC holding the pixels of the last [`Self::paint`].
    #[must_use]
    pub fn dc(&self) -> Option<HDC> {
        self.canvas.as_ref().map(|c| c.dc)
    }

    /// The premultiplied BGRA pixel at (`x`, `y`) of the last [`Self::paint`].
    #[cfg(test)]
    fn pixel(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        let c = self.canvas.as_ref()?;
        if !(0..c.width).contains(&x) || !(0..c.height).contains(&y) {
            return None;
        }
        let offset = usize::try_from((y * c.width + x) * 4).ok()?;
        // SAFETY: the DIB section holds width * height * 4 bytes and (x, y) is inside it;
        // `paint` flushed GDI.
        let p = unsafe { std::slice::from_raw_parts(c.bits.add(offset), 4) };
        Some([p[0], p[1], p[2], p[3]])
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss)]

    use tessera_core::{StackbarTab, WindowId};
    use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS;

    use super::*;
    use crate::stackbar::{fits, premultiply, tab_parts};

    fn bar(titles: &[&str], focused: usize) -> Stackbar {
        Stackbar {
            rect: tessera_core::Rect::new(0, 0, 900, 28),
            tabs: titles
                .iter()
                .enumerate()
                .map(|(i, t)| StackbarTab { window: WindowId(i as u64 + 1), title: (*t).to_owned() })
                .collect(),
            focused,
            active: true,
        }
    }

    fn settings() -> StackbarSettings {
        StackbarSettings {
            unfocused_background: Color::rgba(0x1c, 0x1c, 0x20, 0x80),
            unfocused_text: Color::rgb(0xf2, 0xf2, 0xf5),
            show_icons: false,
            ..StackbarSettings::default()
        }
    }

    /// The alpha values of the first 40 columns of the text area of tab `i`.
    fn text_alphas(p: &Painter, tabs: &[TabSpan], i: usize) -> Vec<u8> {
        let area = tab_parts(tabs[i], 28, 96, false).text.unwrap();
        (area.x..area.x + 40)
            .flat_map(|x| (0..28).map(move |y| (x, y)))
            .map(|(x, y)| p.pixel(x, y).unwrap()[3])
            .collect()
    }

    #[test]
    fn translucent_tabs_carry_opaque_antialiased_text() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = settings();
        let tabs = p.paint(&bar(&["Editor", "Terminal"], 0), 900, 28, 96, &s, &[]).unwrap();
        assert_eq!(tabs.len(), 2);
        // The unfocused tab: its background keeps its alpha of 0x80, premultiplied.
        let x = tabs[1].right() - 3;
        assert_eq!(p.pixel(x, 20).unwrap(), premultiply(s.unfocused_background), "half transparent background");
        // Its title: some pixels fully opaque (the glyph cores), some in between (smoothing).
        let alphas = text_alphas(&p, &tabs, 1);
        assert!(alphas.contains(&255), "opaque text");
        assert!(alphas.iter().any(|&a| a > 0x80 && a < 255), "antialiased edges");
        // The focused tab is opaque.
        assert_eq!(p.pixel(tabs[0].x + 2, 20).unwrap()[3], 255);
        // The gap between the tabs and the space beside them are fully transparent.
        assert_eq!(p.pixel(tabs[0].right() + 1, 14).unwrap(), [0, 0, 0, 0], "gap");
        assert_eq!(p.pixel(899, 14).unwrap(), [0, 0, 0, 0], "beside the tabs");
    }

    #[test]
    fn rounded_corners_are_antialiased_and_the_bottom_is_flush() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { corner_radius: 6.0, ..settings() };
        let tabs = p.paint(&bar(&["a", "b"], 0), 900, 28, 96, &s, &[]).unwrap();
        let left = tabs[0].x;
        assert_eq!(p.pixel(left, 0).unwrap()[3], 0, "the upper left corner is cut");
        let corner: Vec<u8> =
            (0..6).flat_map(|x| (0..6).map(move |y| (x, y))).map(|(x, y)| p.pixel(left + x, y).unwrap()[3]).collect();
        assert!(corner.iter().any(|&a| a > 0 && a < 255), "smoothed corner: {corner:?}");
        assert_eq!(p.pixel(left, 27).unwrap()[3], 255, "square lower corner, flush with the window");
        assert_eq!(p.pixel(tabs[0].right() - 1, 27).unwrap()[3], 255);
    }

    #[test]
    fn alpha_zero_makes_surfaces_invisible() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings {
            unfocused_background: Color::TRANSPARENT,
            unfocused_text: Color::rgba(255, 255, 255, 0),
            ..settings()
        };
        let tabs = p.paint(&bar(&["one", "two"], 0), 600, 28, 96, &s, &[]).unwrap();
        for x in tabs[1].x..tabs[1].right() {
            for y in 0..28 {
                assert_eq!(p.pixel(x, y).unwrap(), [0, 0, 0, 0], "({x}, {y})");
            }
        }
    }

    #[test]
    fn icons_are_drawn_with_their_alpha() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: true, ..settings() };
        let red = premultiply(Color::rgba(255, 0, 0, 0x80));
        let icon = IconImage { size: 16, pixels: red.iter().copied().cycle().take(16 * 16 * 4).collect() };
        let tabs = p.paint(&bar(&["one", "two"], 0), 900, 28, 96, &s, &[None, Some(&icon)]).unwrap();
        let area = tab_parts(tabs[1], 28, 96, true).icon.unwrap();
        let px = p.pixel(area.x + 8, area.y + 8).unwrap();
        // Half transparent red over the half transparent tab.
        assert!(px[2] > px[1] + 40, "red: {px:?}");
        assert!(px[3] > 0x80 && px[3] < 255, "{px:?}");
        // The tab without an icon starts its text at the padding.
        assert!(tab_parts(tabs[0], 28, 96, false).icon.is_none());
    }

    #[test]
    fn long_titles_end_in_an_ellipsis_inside_the_tab() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = settings();
        let long = "A very long window title that never fits into a tab of a stackbar at all";
        let tabs = p.paint(&bar(&[long, "x"], 1), 400, 28, 96, &s, &[]).unwrap();
        let area = tab_parts(tabs[0], 28, 96, false).text.unwrap();
        let layout = p.text_layout(long, area.width as f32, area.height as f32).unwrap();
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: valid out pointer.
        unsafe { layout.GetMetrics(&raw mut m) }.unwrap();
        assert!(fits(m.width, area.width), "trimmed to {} of {}", m.width, area.width);
        let free = p.text_layout(long, 10_000.0, 28.0).unwrap();
        let mut full = DWRITE_TEXT_METRICS::default();
        // SAFETY: valid out pointer.
        unsafe { free.GetMetrics(&raw mut full) }.unwrap();
        assert!(!fits(full.width, area.width), "the title is longer than the tab");
        // Nothing of the text is drawn into the padding at the right end of the tab (below the
        // rounded corner).
        for x in area.x + area.width..tabs[0].right() {
            for y in 8..28 {
                assert_eq!(p.pixel(x, y).unwrap(), premultiply(s.unfocused_background), "({x}, {y})");
            }
        }
    }

    #[test]
    fn tabs_scale_with_the_monitor() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = settings();
        let at_100 = p.paint(&bar(&["a", "b"], 0), 1200, 28, 96, &s, &[]).unwrap();
        let at_150 = p.paint(&bar(&["a", "b"], 0), 1800, 42, 144, &s, &[]).unwrap();
        assert_eq!(at_100[0].width, 180);
        assert_eq!(at_150[0].width, 270);
        assert_eq!(at_150[1].x - at_150[0].right(), 6, "the gap of 4 px at 150 %");
        assert_eq!(p.pixel(at_150[1].right() - 2, 41).unwrap(), premultiply(s.unfocused_background));
    }

    #[test]
    fn repainting_is_fast() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: true, ..settings() };
        let icon = IconImage { size: 16, pixels: vec![255; 16 * 16 * 4] };
        let icons = [Some(&icon), Some(&icon), Some(&icon), Some(&icon)];
        let b = bar(&["Editor - main.rs", "Terminal", "Browser - Documentation of something long", "Notes"], 2);
        p.paint(&b, 1270, 28, 96, &s, &icons).unwrap();
        let runs = 200;
        let start = std::time::Instant::now();
        for _ in 0..runs {
            p.paint(&b, 1270, 28, 96, &s, &icons).unwrap();
        }
        let per_paint = start.elapsed() / runs;
        println!("stackbar repaint (1270 x 28 px, 4 tabs with icons): {per_paint:?}");
        assert!(per_paint < std::time::Duration::from_millis(20), "{per_paint:?}");
    }

    // The tests below come from the review of phase 3, attempt 9 (P3v9-N1, P3v9-N3).

    fn bar_in(titles: &[&str], focused: usize, active: bool) -> Stackbar {
        Stackbar { active, ..bar(titles, focused) }
    }

    /// Columns of the text area of `span` that hold ink (alpha above the background's).
    fn ink_columns(p: &Painter, span: TabSpan, height: i32, background_alpha: u8) -> Vec<i32> {
        let area = tab_parts(span, height, 96, false).text.unwrap();
        (area.x..area.x + area.width)
            .filter(|&x| (0..height).any(|y| p.pixel(x, y).unwrap()[3] > background_alpha.saturating_add(8)))
            .collect()
    }

    #[test]
    fn gdi_and_user_objects_stay_constant_over_many_paints() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: true, ..StackbarSettings::default() };
        let icon = IconImage { size: 24, pixels: vec![200; 24 * 24 * 4] };
        let icons = [Some(&icon), None, Some(&icon)];
        // Warm up: font, target, the largest canvas.
        p.paint(&bar_in(&["a", "b", "c"], 0, true), 3840, 56, 192, &s, &icons).unwrap();
        p.paint(&bar_in(&["a", "b", "c"], 0, true), 900, 28, 96, &s, &icons).unwrap();
        let before = crate::win::gui_objects();
        for i in 0..1500usize {
            let dpi = [96, 120, 144, 192][i % 4];
            let width = 300 + i32::try_from(i * 37 % 3500).unwrap();
            let height = 28 * i32::try_from(dpi).unwrap() / 96;
            let title = format!("Song {i} - Artist - Player");
            let b = bar_in(&[&title, "Browser - Tab", "Terminal"], i % 3, i % 2 == 0);
            p.paint(&b, width, height, dpi, &s, &icons).unwrap();
        }
        assert_eq!(before, crate::win::gui_objects(), "no GDI or USER objects leak while painting");
    }

    #[test]
    fn a_growing_canvas_keeps_one_dib() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
        p.paint(&bar(&["a"], 0), 100, 20, 96, &s, &[]).unwrap();
        let before = crate::win::gui_objects();
        for w in (200..4000).step_by(50) {
            p.paint(&bar(&["a", "b"], 0), w, 28, 96, &s, &[]).unwrap();
        }
        assert_eq!(before, crate::win::gui_objects(), "every grown canvas replaces the old DC and DIB");
        // Drawing smaller again leaves nothing of the old picture in the used part.
        p.paint(&bar(&["a", "b"], 0), 300, 28, 96, &s, &[]).unwrap();
        assert_eq!(p.pixel(299, 14).unwrap()[3], 0xcc, "the second tab ends at the right edge");
    }

    #[test]
    fn text_alpha_is_kept() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings {
            show_icons: false,
            unfocused_background: Color::TRANSPARENT,
            unfocused_text: Color::rgba(255, 255, 255, 0x80),
            ..StackbarSettings::default()
        };
        let tabs = p.paint(&bar(&["Editor", "Terminal window"], 0), 900, 28, 96, &s, &[]).unwrap();
        let area = tab_parts(tabs[1], 28, 96, false).text.unwrap();
        let pixels: Vec<[u8; 4]> = (area.x..area.x + area.width)
            .flat_map(|x| (0..28).map(move |y| (x, y)))
            .map(|(x, y)| p.pixel(x, y).unwrap())
            .collect();
        let max = pixels.iter().map(|px| px[3]).max().unwrap();
        assert!((0x7e..=0x81).contains(&max), "glyph cores carry the text's alpha 0x80, got {max:#x}");
        assert!(pixels.iter().all(|px| px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]), "premultiplied");
    }

    #[test]
    fn both_upper_corners_are_round_and_square_with_radius_zero() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: false, corner_radius: 6.0, ..StackbarSettings::default() };
        let tabs = p.paint(&bar(&["a", "b"], 0), 900, 28, 96, &s, &[]).unwrap();
        for t in &tabs {
            assert_eq!(p.pixel(t.x, 0).unwrap()[3], 0, "upper left corner of {t:?}");
            assert_eq!(p.pixel(t.right() - 1, 0).unwrap()[3], 0, "upper right corner of {t:?}");
            assert!(p.pixel(t.x + t.width / 2, 0).unwrap()[3] > 0, "the top edge between the corners");
            assert!(p.pixel(t.x, 27).unwrap()[3] > 0 && p.pixel(t.right() - 1, 27).unwrap()[3] > 0, "flush bottom");
        }
        let square = StackbarSettings { corner_radius: 0.0, ..s };
        let tabs = p.paint(&bar(&["a", "b"], 0), 900, 28, 96, &square, &[]).unwrap();
        assert_eq!(p.pixel(tabs[0].x, 0).unwrap()[3], 255);
        assert_eq!(p.pixel(tabs[1].right() - 1, 0).unwrap(), premultiply(square.unfocused_background));
    }

    #[test]
    fn long_titles_are_drawn_up_to_the_ellipsis_short_ones_left_aligned() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
        let long = "A very long window title that never fits into a tab of a stackbar at all";
        let tabs = p.paint(&bar(&["x", long], 0), 400, 28, 96, &s, &[]).unwrap();
        let area = tab_parts(tabs[1], 28, 96, false).text.unwrap();
        let ink = ink_columns(&p, tabs[1], 28, 0xcc);
        let last = *ink.last().unwrap();
        assert!(last >= area.x + area.width - 12, "the trimmed title (with its ellipsis) reaches the end: {last}");
        assert!(last < area.x + area.width, "and stays inside the text area");
        let tabs = p.paint(&bar(&["x", "ab"], 0), 400, 28, 96, &s, &[]).unwrap();
        let short = ink_columns(&p, tabs[1], 28, 0xcc);
        assert!(*short.last().unwrap() < area.x + 40, "a short title is left aligned");
    }

    #[test]
    fn only_the_focused_stack_shows_the_accent() {
        let _gdi = crate::win::gdi_test_lock();
        let mut p = Painter::new().unwrap();
        let s = StackbarSettings { show_icons: false, ..StackbarSettings::default() };
        let tabs = p.paint(&bar_in(&["a", "b"], 0, true), 900, 28, 96, &s, &[]).unwrap();
        let x = tabs[0].x + 3;
        assert_eq!(p.pixel(x, 20).unwrap(), premultiply(s.focused_background), "the active stack");
        p.paint(&bar_in(&["a", "b"], 0, false), 900, 28, 96, &s, &[]).unwrap();
        assert_eq!(p.pixel(x, 20).unwrap(), premultiply(s.unfocused_background), "an inactive stack");
        let line = accent_line(96);
        assert_eq!(p.pixel(x, 27).unwrap(), premultiply(s.focused_background), "with the accent line");
        assert_eq!(p.pixel(x, 27 - line).unwrap(), premultiply(s.unfocused_background), "of {line} pixels");
        assert_eq!(
            p.pixel(tabs[1].x + 3, 27).unwrap(),
            premultiply(s.unfocused_background),
            "only below its front tab"
        );
    }

    #[test]
    fn the_fallback_font_is_installed_and_missing_fonts_are_found() {
        let _gdi = crate::win::gdi_test_lock();
        let p = Painter::new().unwrap();
        // Segoe UI Variable comes with Windows 11 only; the fallback with every version.
        assert!(p.has_family(FALLBACK_FAMILY));
        assert!(!p.has_family("No Such Font Family 1234"));
    }
}

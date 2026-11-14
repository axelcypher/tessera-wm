//! The pictures of lyrics widgets: DirectWrite lays the text out and Direct2D rasterizes it into
//! a WIC bitmap in memory (on the CPU, independent of the Direct3D device, so a lost device or
//! WARP changes nothing here); [`crate::lyrics::compose`] adds the colour and the shadow, and the
//! render thread uploads the result as a texture ([`super::gpu::Gpu::text_texture`]).
//!
//! Rasterizing happens only when a widget's [`TextRequest`] changes (a new word, line or
//! setting), a few times per second at most, and takes a fraction of a millisecond for a line.
//! The whole line is laid out and only its visible part is drawn (the rest gets a transparent
//! brush), so the words stay where they are while the line builds up.

use tessera_config::widget::TextAlign;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_OVERHANG_METRICS, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Interface, PCWSTR, w};
use windows_numerics::Vector2;

use super::util::ComGuard;
use crate::lyrics::{Shadow, TextRequest, compose, fit_font, picture_frame, place};

/// The largest picture, in pixels per side (a line at most as wide as its monitor).
const MAX_SIDE: f32 = 8192.0;

/// The picture of a lyrics widget's text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextImage {
    /// Premultiplied RGBA8, `width` × `height`.
    pub(crate) rgba: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Where its top-left corner lies on the surface (whole pixels).
    pub(crate) at: [f32; 2],
    /// The font size it was drawn at (smaller than asked for when the line did not fit).
    pub(crate) font_px: f32,
    /// The lines it was laid out on.
    pub(crate) lines: u32,
}

/// DirectWrite, Direct2D and WIC, created once on the render thread.
pub(crate) struct TextRasterizer {
    dwrite: IDWriteFactory,
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    /// WIC needs COM on this thread (kept for as long as the factories live).
    _com: ComGuard,
}

impl std::fmt::Debug for TextRasterizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextRasterizer")
    }
}

/// NUL-terminated UTF-16 copy of a string.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const fn alignment(align: TextAlign) -> DWRITE_TEXT_ALIGNMENT {
    match align {
        TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
    }
}

impl TextRasterizer {
    /// Creates the factories (joins the multithreaded COM apartment unless the thread is in one).
    pub(crate) fn new() -> Result<Self, String> {
        let com = ComGuard::mta()?;
        // SAFETY: plain factory creation.
        let dwrite: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.map_err(|e| format!("DirectWrite: {e}"))?;
        // SAFETY: plain factory creation without options.
        let d2d: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
            .map_err(|e| format!("Direct2D: {e}"))?;
        // SAFETY: COM is initialized on this thread (`com`).
        let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| format!("the Windows Imaging Component: {e}"))?;
        Ok(Self { dwrite, d2d, wic, _com: com })
    }

    /// Lays `text` out in `family` at `size` pixels, wrapped at `max_width`.
    fn layout(
        &self,
        text: &[u16],
        family: &[u16],
        size: f32,
        max_width: f32,
        align: TextAlign,
    ) -> windows::core::Result<(IDWriteTextLayout, DWRITE_TEXT_METRICS, DWRITE_OVERHANG_METRICS)> {
        // SAFETY: NUL-terminated family name and locale that outlive the calls; the text slice
        // outlives the layout's creation (DirectWrite copies it).
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            format.SetTextAlignment(alignment(align))?;
            let layout = self.dwrite.CreateTextLayout(text, &format, max_width, MAX_SIDE)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&raw mut metrics)?;
            let overhang = layout.GetOverhangMetrics()?;
            Ok((layout, metrics, overhang))
        }
    }

    /// The picture of a request (`None`: nothing visible).
    pub(crate) fn render(&self, request: &TextRequest) -> Result<Option<TextImage>, String> {
        if request.invisible() {
            return Ok(None);
        }
        let fail = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let text: Vec<u16> = request.text.text.encode_utf16().collect();
        let visible = request.text.text[..request.text.visible].encode_utf16().count();
        let family = wide(&request.font);
        let l = &request.layout;
        let max_width = l.max_width.min(MAX_SIDE / 2.0);
        let mut failure = None;
        let font_px = fit_font(l.font_px, |size| match self.layout(&text, &family, size, max_width, l.align) {
            Ok((_, m, _)) => m.lineCount as usize,
            Err(e) => {
                failure = Some(e);
                1
            }
        });
        if let Some(e) = failure {
            return Err(format!("DirectWrite layout: {e}"));
        }
        let (layout, metrics, overhang) =
            self.layout(&text, &family, font_px, max_width, l.align).map_err(fail("DirectWrite layout"))?;
        let shadow = request.shadow.then(|| Shadow::for_font(font_px));
        // Anti-aliasing and hinting reach a little beyond the overhangs DirectWrite reports.
        let bleed = (font_px / 16.0).ceil().max(2.0);
        let margin = shadow.map_or(0, Shadow::reach) as f32 + bleed;
        let block = [metrics.width.max(1.0).ceil(), metrics.height.max(1.0).ceil()];
        // The ink of glyphs that reach beyond the block (script fonts, italics, hooks, stacked
        // accents): the overhangs count from the layout box (`max_width` x `MAX_SIDE`).
        let ink = [-overhang.left, -overhang.top, max_width + overhang.right, MAX_SIDE + overhang.bottom];
        let frame = picture_frame([metrics.left, metrics.top, block[0], block[1]], ink, margin, MAX_SIDE);
        let [width, height] = frame.size;
        // The block lies where `place` puts it, whatever the ink adds around it.
        let corner = place(l, block, request.area);
        let at = [(corner[0] - frame.block[0]).round(), (corner[1] - frame.block[1]).round()];

        // SAFETY: COM objects of this thread; the bitmap, target and brushes live until the end
        // of the block; the pixel buffer has room for `height` rows of `width * 4` bytes.
        let pixels = unsafe {
            let bitmap = self
                .wic
                .CreateBitmap(width, height, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)
                .map_err(fail("CreateBitmap"))?;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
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
            let target =
                self.d2d.CreateWicBitmapRenderTarget(&bitmap, &raw const properties).map_err(fail("render target"))?;
            let white = D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
            let clear = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
            let brush: ID2D1SolidColorBrush =
                target.CreateSolidColorBrush(&raw const white, None).map_err(fail("brush"))?;
            if visible < text.len() {
                // The words not sung yet take their place but stay invisible.
                let hidden: ID2D1SolidColorBrush =
                    target.CreateSolidColorBrush(&raw const clear, None).map_err(fail("brush"))?;
                let range = DWRITE_TEXT_RANGE {
                    startPosition: u32::try_from(visible).unwrap_or(u32::MAX),
                    length: u32::try_from(text.len() - visible).unwrap_or(u32::MAX),
                };
                layout
                    .SetDrawingEffect(&hidden.cast::<windows::core::IUnknown>().map_err(fail("brush"))?, range)
                    .map_err(fail("SetDrawingEffect"))?;
            }
            target.BeginDraw();
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(Some(&raw const clear));
            let origin = Vector2 { X: frame.origin[0], Y: frame.origin[1] };
            target.DrawTextLayout(origin, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            target.EndDraw(None, None).map_err(fail("EndDraw"))?;
            let stride = width * 4;
            let mut pixels = vec![0u8; stride as usize * height as usize];
            bitmap.CopyPixels(std::ptr::null(), stride, &mut pixels).map_err(fail("CopyPixels"))?;
            pixels
        };
        // White text: the alpha of every pixel is its coverage.
        let coverage: Vec<u8> = pixels.chunks_exact(4).map(|p| p[3]).collect();
        let rgba = compose(&coverage, width as usize, height as usize, request.color, shadow);
        Ok(Some(TextImage { rgba, width, height, at, font_px, lines: metrics.lineCount }))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tessera_config::widget::{WallpaperWidget, WidgetKind};

    use super::*;
    use crate::lyrics::ShownText;
    use crate::widgets::WidgetPlan;

    fn request(text: &str, visible: usize, f: impl FnOnce(&mut WallpaperWidget)) -> TextRequest {
        let mut w = WallpaperWidget { kind: WidgetKind::Lyrics, ..WallpaperWidget::default() };
        f(&mut w);
        let plan =
            WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, 1920.0, 1080.0], scale: 1.0, widget: Arc::new(w) };
        TextRequest::of(&plan, &ShownText { text: text.into(), visible, dimmed: false })
    }

    /// The alpha of the picture's columns from `x0` to `x1` (all rows).
    fn ink(image: &TextImage, x0: u32, x1: u32) -> u32 {
        let mut sum = 0;
        for y in 0..image.height {
            for x in x0..x1.min(image.width) {
                sum += u32::from(image.rgba[((y * image.width + x) * 4 + 3) as usize]);
            }
        }
        sum
    }

    #[test]
    fn lines_are_rasterized_where_they_belong() {
        let r = TextRasterizer::new().unwrap();
        let line = "Hello there world";
        let full = r.render(&request(line, line.len(), |w| w.shadow = false)).unwrap().unwrap();
        assert_eq!((full.lines, full.font_px), (1, 32.0));
        assert!(full.height > 32 && full.height < 80, "{}", full.height);
        // Centred at [0.5, 0.82] of 1920 × 1080.
        let centre = [full.at[0] + full.width as f32 / 2.0, full.at[1] + full.height as f32 / 2.0];
        assert!((centre[0] - 960.0).abs() <= 2.0 && (centre[1] - 885.6).abs() <= 2.0, "{centre:?}");
        assert!(ink(&full, 0, full.width) > 0, "white text is drawn");
        assert!(full.rgba.chunks(4).all(|p| p[0] <= p[3]), "premultiplied");

        // Word by word: the same picture, the words not sung yet left out.
        let part = r.render(&request(line, "Hello".len(), |w| w.shadow = false)).unwrap().unwrap();
        assert_eq!((part.width, part.height, part.at), (full.width, full.height, full.at), "the line does not move");
        let half = full.width / 2;
        assert!(ink(&part, 0, half) > 0 && ink(&part, half, part.width) == 0, "only 'Hello' on the left");

        // A long line wraps onto two lines, a longer one is drawn smaller.
        let long = "word ".repeat(40);
        let two = r.render(&request(&long, long.len(), |w| w.max_width = 0.5)).unwrap().unwrap();
        assert!(two.lines <= 2 && two.font_px < 32.0, "{} lines at {}", two.lines, two.font_px);
        assert!(two.width as f32 <= 0.5 * 1920.0 + 40.0, "{}", two.width);

        // The shadow widens the picture; transparent text draws nothing.
        let shadowed = r.render(&request(line, line.len(), |_| {})).unwrap().unwrap();
        assert!(shadowed.width > full.width);
        let clear = request(line, line.len(), |w| w.opacity = 0.0);
        assert_eq!(r.render(&clear).unwrap(), None);
    }
}

/// The picture drawn on a WARP device: over a dark frame it brightens exactly its place, with
/// premultiplied blending (a half transparent text is half as bright).
#[cfg(test)]
mod warp_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::sync::Arc;

    use tessera_config::widget::{WallpaperWidget, WidgetKind};

    use super::TextRasterizer;
    use crate::lyrics::{ShownText, TextRequest};
    use crate::widgets::WidgetPlan;
    use crate::win::bench::temp_cache;
    use crate::win::gpu::Gpu;

    #[test]
    fn lyrics_are_drawn_over_the_frame_on_warp() {
        let (cache, dir) = temp_cache("lyrics");
        let gpu = Gpu::warp(&cache).unwrap();
        assert!(gpu.can_draw_text());
        let (width, height) = (320u32, 120u32);
        let target = gpu.render_texture(width, height).unwrap();
        let w = WallpaperWidget {
            kind: WidgetKind::Lyrics,
            position: Some([0.5, 0.5]),
            font_size: 40.0,
            shadow: false,
            opacity: 0.5,
            ..WallpaperWidget::default()
        };
        let area = [0.0, 0.0, width as f32, height as f32];
        let plan = WidgetPlan { index: 0, monitor: 0, area, scale: 1.0, widget: Arc::new(w) };
        let text = ShownText { text: "Hello".into(), visible: 5, dimmed: false };
        let image = TextRasterizer::new().unwrap().render(&TextRequest::of(&plan, &text)).unwrap().unwrap();
        let picture = gpu.text_texture(image.width, image.height, &image.rgba).unwrap();
        gpu.clear(&target.rtv, [0.1, 0.1, 0.1, 1.0]);
        let rect = [image.at[0], image.at[1], image.width as f32, image.height as f32];
        gpu.draw_text(&target.rtv, &picture, rect).unwrap();
        let pixels = gpu.read_pixels(&target).unwrap();
        let px = |x: u32, y: u32| &pixels[((y * width + x) * 4) as usize..((y * width + x) * 4 + 4) as usize];
        // Outside the picture the frame is untouched.
        assert_eq!(px(2, 2), [26, 26, 26, 255]);
        let inside = |x: u32, y: u32| {
            x as f32 >= rect[0]
                && (x as f32) < rect[0] + rect[2]
                && y as f32 >= rect[1]
                && (y as f32) < rect[1] + rect[3]
        };
        let mut brightest = 0u8;
        for y in 0..height {
            for x in 0..width {
                let p = px(x, y);
                if !inside(x, y) {
                    assert_eq!(p[0], 26, "drawn outside its place at {x},{y}");
                }
                brightest = brightest.max(p[0]);
            }
        }
        // White at half opacity over 10 % grey: about 0.5 + 0.05.
        assert!((130..=150).contains(&brightest), "{brightest}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

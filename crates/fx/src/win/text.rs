//! The pictures of lyrics widgets: DirectWrite lays the text out and Direct2D rasterizes it into
//! a WIC bitmap in memory (on the CPU, independent of the Direct3D device, so a lost device or
//! WARP changes nothing here); [`crate::lyrics::compose`] adds the colour and the shadow, and the
//! render thread uploads the result as a texture ([`super::gpu::Gpu::text_texture`]).
//!
//! Rasterizing happens only when a widget's [`TextRequest`] changes (a new word, line or
//! setting), a few times per second at most, and takes a fraction of a millisecond for a line.
//! The whole line is laid out and only its visible part is drawn (the rest gets a transparent
//! brush), so the words stay where they are while the line builds up. The piece of a word that
//! broke off ([`crate::lyrics::broken_piece`]) is laid out with its whole line as well, drawn
//! alone and cut out of the picture, together with the corner where it joined the line.

use tessera_config::widget::TextAlign;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_HIT_TEST_METRICS, DWRITE_OVERHANG_METRICS, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Interface, PCWSTR, w};
use windows_numerics::Vector2;

use super::util::ComGuard;
use crate::lyrics::{PiecePivot, Shadow, TextRequest, compose, crop_rgba, fit_font, picture_frame, piece_crop, place};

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
    /// For the piece of a word that broke off: where it joined its line (`None` for a line).
    pub(crate) pivot: Option<PiecePivot>,
}

/// Where a range of text lies in a laid-out picture.
struct RangeBox {
    /// Its box, `[left, top, right, bottom]`.
    bounds: [f32; 4],
    /// The box of its first part (where it starts in reading order), `[left, top, right,
    /// bottom]`.
    head: [f32; 4],
    /// Its first part runs right to left.
    rtl: bool,
}

impl RangeBox {
    /// The horizontal centre of its first part.
    fn centre(&self) -> f32 {
        (self.head[0] + self.head[2]) / 2.0
    }
}

/// Where `length` UTF-16 units from `start` lie in a layout drawn at `origin` (`None`: nowhere).
fn range_box(
    layout: &IDWriteTextLayout,
    start: u32,
    length: u32,
    origin: [f32; 2],
) -> windows::core::Result<Option<RangeBox>> {
    let mut metrics = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
    let mut count = 0u32;
    // SAFETY: the buffer outlives the call; `count` receives the number of rectangles.
    let first =
        unsafe { layout.HitTestTextRange(start, length, origin[0], origin[1], Some(&mut metrics), &raw mut count) };
    if first.is_err() && count as usize > metrics.len() {
        metrics.resize(count as usize, DWRITE_HIT_TEST_METRICS::default());
        // SAFETY: as above, with room for every rectangle.
        unsafe { layout.HitTestTextRange(start, length, origin[0], origin[1], Some(&mut metrics), &raw mut count) }?;
    } else {
        first?;
    }
    metrics.truncate(count as usize);
    let Some(first) = metrics.first() else { return Ok(None) };
    let head = [first.left, first.top, first.left + first.width, first.top + first.height];
    let rtl = first.bidiLevel % 2 == 1;
    let bounds = metrics.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, m| {
        [b[0].min(m.left), b[1].min(m.top), b[2].max(m.left + m.width), b[3].max(m.top + m.height)]
    });
    Ok(Some(RangeBox { bounds, head, rtl }))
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
        let from = request.text.text.get(..request.text.from).map_or(0, |s| s.encode_utf16().count());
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
            // The words not sung yet take their place but stay invisible, and so does the line
            // before the piece of a word that broke off.
            let hidden_ranges = [(0, from), (visible, text.len())];
            if hidden_ranges.iter().any(|(start, end)| start < end) {
                let hidden: ID2D1SolidColorBrush =
                    target.CreateSolidColorBrush(&raw const clear, None).map_err(fail("brush"))?;
                let effect = hidden.cast::<windows::core::IUnknown>().map_err(fail("brush"))?;
                for (start, end) in hidden_ranges.into_iter().filter(|(start, end)| start < end) {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: u32::try_from(start).unwrap_or(u32::MAX),
                        length: u32::try_from(end - start).unwrap_or(u32::MAX),
                    };
                    layout.SetDrawingEffect(&effect, range).map_err(fail("SetDrawingEffect"))?;
                }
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
        let lines = metrics.lineCount;
        if from == 0 {
            return Ok(Some(TextImage { rgba, width, height, at, font_px, lines, pivot: None }));
        }
        // The piece of a word that broke off: cut out around the word (with room for overhanging
        // glyphs and the shadow), with the corner where it joined the line.
        let length = u32::try_from(visible.saturating_sub(from)).unwrap_or(u32::MAX);
        let start = u32::try_from(from).unwrap_or(u32::MAX);
        let Some(word) = range_box(&layout, start, length, frame.origin).map_err(fail("HitTestTextRange"))? else {
            return Ok(None);
        };
        // It joined the line on the side the line lies on: where the space before it is, when that
        // is on the same row (P9v11-N3); a word that starts a row joined it where its reading
        // direction comes from.
        let space = range_box(&layout, start.saturating_sub(1), 1, frame.origin).map_err(fail("HitTestTextRange"))?;
        let joined_right = match space {
            Some(s) if (s.head[1] - word.head[1]).abs() < 0.5 => s.centre() > word.centre(),
            _ => word.rtl,
        };
        let [left, _, right, bottom] = word.head;
        let joint = [if joined_right { right } else { left }, bottom];
        let Some(crop) = piece_crop([width, height], word.bounds, margin + font_px / 2.0) else { return Ok(None) };
        Ok(Some(TextImage {
            rgba: crop_rgba(&rgba, width, crop),
            width: crop[2],
            height: crop[3],
            at: [at[0] + crop[0] as f32, at[1] + crop[1] as f32],
            font_px,
            lines,
            pivot: Some(PiecePivot { point: [at[0] + joint[0], at[1] + joint[1]], rtl: joined_right }),
        }))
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
        TextRequest::of(&plan, &ShownText::prefix(text.into(), visible))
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

    /// The piece of a word that broke off: just that word, cut out where it was in the line, with
    /// the bottom corner where it joined the line (on the right in right-to-left text).
    #[test]
    fn broken_off_words_are_cut_out_where_they_were() {
        let r = TextRasterizer::new().unwrap();
        let piece_of = |line: &str, shadow: bool| {
            let start = crate::lyrics::last_word_start(line).unwrap();
            let mut req = request(line, line.len(), |w| w.shadow = shadow);
            req.text = ShownText { from: start, ..ShownText::whole(line.into(), false) };
            r.render(&req).unwrap().unwrap()
        };
        let line = "Hello there world";
        let full = r.render(&request(line, line.len(), |w| w.shadow = false)).unwrap().unwrap();
        let rest = r.render(&request(line, "Hello there ".len(), |w| w.shadow = false)).unwrap().unwrap();
        assert_eq!(full.pivot.or(rest.pivot), None, "lines have no pivot");
        let piece = piece_of(line, false);
        let pivot = piece.pivot.unwrap();
        assert!(!pivot.rtl && piece.width < full.width / 2 && ink(&piece, 0, piece.width) > 0, "{piece:?}");
        // Where "world" was: right of the rest of the line, within the line's height.
        let right_of_rest = (0..rest.width).rev().find(|&x| ink(&rest, x, x + 1) > 0).unwrap();
        let rest_end = rest.at[0] + right_of_rest as f32;
        assert!(pivot.point[0] > rest_end && pivot.point[0] < rest_end + 32.0, "{pivot:?} after {rest_end}");
        assert!(
            piece.at[0] <= pivot.point[0] && piece.at[0] + piece.width as f32 >= full.at[0] + full.width as f32 - 2.0
        );
        let (top, bottom) = (full.at[1], full.at[1] + full.height as f32);
        assert!(
            pivot.point[1] > top + (bottom - top) / 2.0 && pivot.point[1] <= bottom,
            "{pivot:?} in {top}..{bottom}"
        );
        // Its pixels are those of the word in the whole line.
        let dx = (piece.at[0] - full.at[0]) as u32;
        let dy = (piece.at[1] - full.at[1]) as u32;
        for y in 0..piece.height.min(full.height - dy) {
            for x in 0..piece.width.min(full.width - dx) {
                let a = piece.rgba[((y * piece.width + x) * 4 + 3) as usize];
                let b = full.rgba[(((y + dy) * full.width + x + dx) * 4 + 3) as usize];
                let word = (piece.at[0] + x as f32) > rest_end + 1.0;
                assert!(!word || a.abs_diff(b) <= 1, "{x},{y}: {a} {b}");
            }
        }
        // With the shadow the piece takes the shadow along.
        assert!(piece_of(line, true).width > piece.width);
        // Right to left: the last word is on the left and joined the line at its right.
        let hebrew = "\u{05e9}\u{05dc}\u{05d5}\u{05dd} \u{05e2}\u{05d5}\u{05dc}\u{05dd}";
        let full = r.render(&request(hebrew, hebrew.len(), |w| w.shadow = false)).unwrap().unwrap();
        let piece = piece_of(hebrew, false);
        let pivot = piece.pivot.unwrap();
        assert!(pivot.rtl, "{pivot:?}");
        let centre = full.at[0] + full.width as f32 / 2.0;
        assert!(piece.at[0] < centre && pivot.point[0] > piece.at[0] + piece.width as f32 / 2.0, "{piece:?}");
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
        let text = ShownText::whole("Hello".into(), false);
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

    /// A word that broke off is drawn turned and moved: in place exactly like the plain picture,
    /// moved and faded where its pose puts it, and nowhere outside the area it covers.
    #[test]
    fn broken_off_words_are_drawn_turned_and_moved_on_warp() {
        use crate::lyrics::{BreakPose, moved_picture};
        let (cache, dir) = temp_cache("lyrics-moved");
        let gpu = Gpu::warp(&cache).unwrap();
        let (width, height) = (320u32, 240u32);
        let target = gpu.render_texture(width, height).unwrap();
        let w = WallpaperWidget {
            kind: WidgetKind::Lyrics,
            position: Some([0.5, 0.2]),
            font_size: 40.0,
            shadow: false,
            ..WallpaperWidget::default()
        };
        let area = [0.0, 0.0, width as f32, height as f32];
        let plan = WidgetPlan { index: 0, monitor: 0, area, scale: 1.0, widget: Arc::new(w) };
        let text = ShownText::whole("Hello".into(), false);
        let image = TextRasterizer::new().unwrap().render(&TextRequest::of(&plan, &text)).unwrap().unwrap();
        let picture = gpu.text_texture(image.width, image.height, &image.rgba).unwrap();
        let rect = [image.at[0], image.at[1], image.width as f32, image.height as f32];
        let pivot = [rect[0], rect[1] + rect[3]];
        let draw = |pose: Option<BreakPose>| {
            gpu.clear(&target.rtv, [0.1, 0.1, 0.1, 1.0]);
            match pose {
                None => gpu.draw_text(&target.rtv, &picture, rect).unwrap(),
                Some(pose) => {
                    let (transform, covered) = moved_picture(rect, pivot, &pose);
                    gpu.draw_text_moved(&target.rtv, &picture, transform, covered, pose.opacity).unwrap();
                }
            }
            gpu.read_pixels(&target).unwrap()
        };
        let brightest = |pixels: &[u8], rows: std::ops::Range<u32>| {
            rows.flat_map(|y| (0..width).map(move |x| (y * width + x) * 4))
                .map(|i| pixels[i as usize])
                .max()
                .unwrap_or(0)
        };
        let plain = draw(None);
        let still = draw(Some(BreakPose { angle: 0.0, offset: [0.0, 0.0], opacity: 1.0 }));
        assert!(plain.iter().zip(&still).all(|(a, b)| a.abs_diff(*b) <= 1), "in place it is the plain picture");
        assert!(brightest(&plain, 0..height) > 240);

        // 60 px down at half opacity: nothing left where it was, half as bright below.
        let (top, bottom) = (rect[1] as u32, (rect[1] + rect[3]).ceil() as u32);
        let fallen = draw(Some(BreakPose { angle: 0.0, offset: [0.0, 60.0], opacity: 0.5 }));
        assert_eq!(brightest(&fallen, top..top + 60), 26, "where it was");
        assert!(
            (130..=150).contains(&brightest(&fallen, top + 60..bottom + 60)),
            "{}",
            brightest(&fallen, top + 60..bottom + 60)
        );

        // A quarter turn around the bottom-left corner: only within the area it covers now.
        let turned = BreakPose { angle: std::f32::consts::FRAC_PI_2, offset: [0.0, 0.0], opacity: 1.0 };
        let (_, covered) = moved_picture(rect, pivot, &turned);
        let pixels = draw(Some(turned));
        let mut lit = 0;
        for y in 0..height {
            for x in 0..width {
                let p = pixels[((y * width + x) * 4) as usize];
                let inside = x as f32 >= covered[0]
                    && (x as f32) < covered[0] + covered[2]
                    && y as f32 >= covered[1]
                    && (y as f32) < covered[1] + covered[3];
                assert!(inside || p == 26, "drawn outside at {x},{y}");
                lit += usize::from(p > 128);
            }
        }
        assert!(lit > 50 && covered[3] > covered[2], "turned upright: {covered:?}, {lit} lit pixels");
        let _ = std::fs::remove_dir_all(dir);
    }
}

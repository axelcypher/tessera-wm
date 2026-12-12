//! The pictures of the status tiles: Direct2D draws a [`TileLayout`] (the icons, the bars, the
//! rules and the text, laid out by DirectWrite) on a transparent WIC bitmap in memory, like the
//! lyrics ([`super::text`]); the render thread uploads it as a texture and draws it until the
//! tile shows something else. There is no card: what is not drawn stays transparent.
//!
//! A tile is rasterized when what it shows changes: a new result of its system (every `refresh`
//! seconds at most), a new setting, the time it names (once a minute at most). That takes well
//! under a millisecond for a tile of 252 × 78 pixels.

use tessera_homelab::layout::{Align, ICON_BOX, Rgba, Run, Shape, Stroke, TileLayout, icon_strokes};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
    ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteFontCollection, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Interface, PCWSTR, w};
use windows_numerics::Vector2;

use super::util::ComGuard;

/// The largest picture, in pixels per side.
const MAX_SIDE: f32 = 4096.0;

/// The fonts of a tile, the first one installed: Windows 11 has Segoe UI Variable, Windows 10
/// Segoe UI.
const FAMILIES: [PCWSTR; 2] = [w!("Segoe UI Variable Text"), w!("Segoe UI")];

/// The picture of a tile: premultiplied RGBA8, `width` × `height`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TileImage {
    pub(crate) rgba: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// DirectWrite, Direct2D and WIC, created once on the render thread.
pub(crate) struct TileRasterizer {
    dwrite: IDWriteFactory,
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    /// Round caps and joins for the icons.
    round: ID2D1StrokeStyle,
    family: PCWSTR,
    /// WIC needs COM on this thread (kept for as long as the factories live).
    _com: ComGuard,
}

impl std::fmt::Debug for TileRasterizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TileRasterizer")
    }
}

const fn color(c: Rgba) -> D2D1_COLOR_F {
    let [r, g, b, a] = c.0;
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
}

const fn rect(r: [f32; 4]) -> D2D_RECT_F {
    D2D_RECT_F { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] }
}

/// The first family of [`FAMILIES`] that is installed.
fn installed_family(dwrite: &IDWriteFactory) -> PCWSTR {
    let mut collection: Option<IDWriteFontCollection> = None;
    // SAFETY: the out pointer receives the system font collection.
    if unsafe { dwrite.GetSystemFontCollection(&raw mut collection, false) }.is_err() {
        return FAMILIES[1];
    }
    let Some(collection) = collection else { return FAMILIES[1] };
    for family in FAMILIES {
        let (mut index, mut exists) = (0u32, windows::core::BOOL(0));
        // SAFETY: static NUL-terminated family name; both out pointers are valid.
        if unsafe { collection.FindFamilyName(family, &raw mut index, &raw mut exists) }.is_ok() && exists.as_bool() {
            return family;
        }
    }
    FAMILIES[1]
}

impl TileRasterizer {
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
        let properties = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        // SAFETY: the properties outlive the call; no dashes.
        let round = unsafe { d2d.CreateStrokeStyle(&raw const properties, None) }
            .map_err(|e| format!("Direct2D stroke style: {e}"))?;
        let family = installed_family(&dwrite);
        Ok(Self { dwrite, d2d, wic, round, family, _com: com })
    }

    /// The picture of a tile (`None`: nothing visible, e.g. a size below one pixel).
    pub(crate) fn render(&self, layout: &TileLayout) -> Result<Option<TileImage>, String> {
        let [w, h] = layout.size;
        if !(w >= 1.0 && h >= 1.0) {
            return Ok(None);
        }
        let (width, height) = (w.min(MAX_SIDE).ceil() as u32, h.min(MAX_SIDE).ceil() as u32);
        let fail = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        // SAFETY: COM objects of this thread; the bitmap and target live until the end of the
        // block; the pixel buffer has room for `height` rows of `width * 4` bytes.
        let mut pixels = unsafe {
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
            target.BeginDraw();
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let clear = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
            target.Clear(Some(&raw const clear));
            let drawn = layout.shapes.iter().try_for_each(|shape| self.draw(&target, shape));
            // EndDraw also after a failure (the target must not stay in a drawing state).
            let ended = target.EndDraw(None, None).map_err(fail("EndDraw"));
            drawn?;
            ended?;
            let stride = width * 4;
            let mut pixels = vec![0u8; stride as usize * height as usize];
            bitmap.CopyPixels(std::ptr::null(), stride, &mut pixels).map_err(fail("CopyPixels"))?;
            pixels
        };
        // BGRA to RGBA.
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Ok(Some(TileImage { rgba: pixels, width, height }))
    }

    fn brush(target: &ID2D1RenderTarget, c: Rgba) -> Result<ID2D1SolidColorBrush, String> {
        let c = color(c);
        // SAFETY: the colour outlives the call.
        unsafe { target.CreateSolidColorBrush(&raw const c, None) }.map_err(|e| format!("brush: {e}"))
    }

    /// Draws one shape (between `BeginDraw` and `EndDraw`).
    fn draw(&self, target: &ID2D1RenderTarget, shape: &Shape) -> Result<(), String> {
        match shape {
            Shape::Rule { rect: r, color: c } => {
                let brush = Self::brush(target, *c)?;
                let area = rect(*r);
                // SAFETY: drawing on a target between BeginDraw and EndDraw; the rectangle and
                // brush outlive the call.
                unsafe { target.FillRectangle(&raw const area, &brush) };
            }
            Shape::Bar { rect: r, fraction, track, fill } => {
                let radius = r[3] / 2.0;
                let track = Self::brush(target, *track)?;
                let whole = D2D1_ROUNDED_RECT { rect: rect(*r), radiusX: radius, radiusY: radius };
                // SAFETY: drawing on a target between BeginDraw and EndDraw; the rectangle and
                // brush outlive the call.
                unsafe { target.FillRoundedRectangle(&raw const whole, &track) };
                let filled = r[2] * fraction.clamp(0.0, 1.0);
                if filled > 0.0 {
                    let fill = Self::brush(target, *fill)?;
                    let part = D2D1_ROUNDED_RECT {
                        rect: rect([r[0], r[1], filled.max(r[3]), r[3]]),
                        radiusX: radius,
                        radiusY: radius,
                    };
                    // SAFETY: as above.
                    unsafe { target.FillRoundedRectangle(&raw const part, &fill) };
                }
            }
            Shape::Icon { rect: r, icon, color: c, stroke } => {
                self.draw_icon(target, *r, icon_strokes(*icon), *c, *stroke)?
            }
            Shape::Text { rect: r, runs, align } => {
                if let Some(layout) = self.text_layout(target, runs, [r[2], r[3]], *align, true)? {
                    Self::draw_layout(target, &layout, [r[0], r[1]], runs);
                }
            }
            Shape::Pair { rect: r, value, tag, gap, cut_value } => {
                self.draw_pair(target, *r, value, tag, *gap, *cut_value)?
            }
        }
        Ok(())
    }

    fn draw_icon(
        &self,
        target: &ID2D1RenderTarget,
        r: [f32; 4],
        strokes: &[Stroke],
        c: Rgba,
        width: f32,
    ) -> Result<(), String> {
        let brush = Self::brush(target, c)?;
        let k = r[2].min(r[3]) / ICON_BOX;
        let p = |q: [f32; 2]| Vector2 { X: r[0] + q[0] * k, Y: r[1] + q[1] * k };
        let fail = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        for stroke in strokes {
            // SAFETY: drawing on a target between BeginDraw and EndDraw; geometries, brushes and
            // the stroke style outlive the calls; a geometry sink is closed before it is drawn.
            unsafe {
                match *stroke {
                    Stroke::Circle(centre, radius) => {
                        let e = D2D1_ELLIPSE { point: p(centre), radiusX: radius * k, radiusY: radius * k };
                        target.DrawEllipse(&raw const e, &brush, width, &self.round);
                    }
                    Stroke::Rect([x, y, w, h], radius) => {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: rect([r[0] + x * k, r[1] + y * k, w * k, h * k]),
                            radiusX: radius * k,
                            radiusY: radius * k,
                        };
                        target.DrawRoundedRectangle(&raw const rr, &brush, width, &self.round);
                    }
                    Stroke::Line(points) | Stroke::Closed(points) | Stroke::Fill(points) => {
                        let Some((first, rest)) = points.split_first() else { continue };
                        let filled = matches!(stroke, Stroke::Fill(_));
                        let geometry = self.d2d.CreatePathGeometry().map_err(fail("path"))?;
                        let sink = geometry.Open().map_err(fail("path"))?;
                        sink.BeginFigure(
                            p(*first),
                            if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW },
                        );
                        for q in rest {
                            sink.AddLine(p(*q));
                        }
                        let end = if matches!(stroke, Stroke::Line(_)) {
                            D2D1_FIGURE_END_OPEN
                        } else {
                            D2D1_FIGURE_END_CLOSED
                        };
                        sink.EndFigure(end);
                        sink.Close().map_err(fail("path"))?;
                        if filled {
                            target.FillGeometry(&geometry, &brush, None);
                        } else {
                            target.DrawGeometry(&geometry, &brush, width, &self.round);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// One line of runs on a common baseline, `size` = `[width, height]`, centred vertically,
    /// cut off with an ellipsis where it is too wide when `trim` (`None`: no text).
    fn text_layout(
        &self,
        target: &ID2D1RenderTarget,
        runs: &[Run],
        size: [f32; 2],
        align: Align,
        trim: bool,
    ) -> Result<Option<IDWriteTextLayout>, String> {
        let Some(base) = runs.first() else { return Ok(None) };
        let text: Vec<u16> = runs.iter().flat_map(|run| run.text.encode_utf16()).collect();
        if text.is_empty() {
            return Ok(None);
        }
        let fail = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let weight = |bold: bool| if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        // SAFETY: static NUL-terminated family name and locale; the text slice outlives the
        // layout's creation (DirectWrite copies it); brushes outlive the drawing.
        unsafe {
            let format = self
                .dwrite
                .CreateTextFormat(
                    self.family,
                    None,
                    weight(base.bold),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    base.size.max(1.0),
                    w!(""),
                )
                .map_err(fail("text format"))?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).map_err(fail("text format"))?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER).map_err(fail("text format"))?;
            format
                .SetTextAlignment(match align {
                    Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                    Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                    Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                })
                .map_err(fail("text format"))?;
            if trim {
                let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&format).map_err(fail("ellipsis"))?;
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                format.SetTrimming(&raw const trimming, &ellipsis).map_err(fail("trimming"))?;
            }
            let layout = self
                .dwrite
                .CreateTextLayout(&text, &format, size[0].max(1.0), size[1].max(1.0))
                .map_err(fail("layout"))?;
            let mut start = 0u32;
            for run in runs {
                let length = u32::try_from(run.text.encode_utf16().count()).unwrap_or(0);
                if length == 0 {
                    continue;
                }
                let range = DWRITE_TEXT_RANGE { startPosition: start, length };
                layout.SetFontSize(run.size.max(1.0), range).map_err(fail("font size"))?;
                layout.SetFontWeight(weight(run.bold), range).map_err(fail("font weight"))?;
                let brush = Self::brush(target, run.color)?;
                let effect = brush.cast::<windows::core::IUnknown>().map_err(fail("brush"))?;
                layout.SetDrawingEffect(&effect, range).map_err(fail("drawing effect"))?;
                start += length;
            }
            Ok(Some(layout))
        }
    }

    /// The width of a laid out text, without trailing spaces (0 when it cannot be measured).
    fn text_width(layout: &IDWriteTextLayout) -> f32 {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: the out pointer is valid for the call.
        if unsafe { layout.GetMetrics(&raw mut metrics) }.is_ok() { metrics.width } else { 0.0 }
    }

    /// Draws a text laid out by [`Self::text_layout`] with its top left corner at `at`, clipped
    /// to its box.
    fn draw_layout(target: &ID2D1RenderTarget, layout: &IDWriteTextLayout, at: [f32; 2], runs: &[Run]) {
        let Some(base) = runs.first() else { return };
        let Ok(default) = Self::brush(target, base.color) else { return };
        // SAFETY: drawing on a target between BeginDraw and EndDraw; layout and brush outlive the
        // call.
        unsafe { target.DrawTextLayout(Vector2 { X: at[0], Y: at[1] }, layout, &default, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
    }

    /// A value at the left of `r` and a tag at its right edge (see [`Shape::Pair`]).
    fn draw_pair(
        &self,
        target: &ID2D1RenderTarget,
        r: [f32; 4],
        value: &Run,
        tag: &Run,
        gap: f32,
        cut_value: bool,
    ) -> Result<(), String> {
        let (value, tag) = (std::slice::from_ref(value), std::slice::from_ref(tag));
        let height = r[3];
        let right = r[0] + r[2];
        if cut_value {
            // The tag whole (at most half the width), the value cut before it.
            let tag_width = match self.text_layout(target, tag, [r[2] / 2.0, height], Align::Right, true)? {
                Some(layout) => {
                    let width = Self::text_width(&layout).min(r[2] / 2.0);
                    Self::draw_layout(target, &layout, [r[0] + r[2] / 2.0, r[1]], tag);
                    width + gap
                }
                None => 0.0,
            };
            if let Some(layout) = self.text_layout(target, value, [r[2] - tag_width, height], Align::Left, true)? {
                Self::draw_layout(target, &layout, [r[0], r[1]], value);
            }
            return Ok(());
        }
        // The value whole, the tag cut to fit after it.
        let value_width = match self.text_layout(target, value, [r[2], height], Align::Left, false)? {
            Some(layout) => {
                Self::draw_layout(target, &layout, [r[0], r[1]], value);
                Self::text_width(&layout) + gap
            }
            None => 0.0,
        };
        let room = right - (r[0] + value_width);
        if room >= 1.0
            && let Some(layout) = self.text_layout(target, tag, [room, height], Align::Right, true)?
        {
            Self::draw_layout(target, &layout, [r[0] + value_width, r[1]], tag);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use tessera_config::widget::{TileLanguage, WallpaperWidget, WidgetKind};
    use tessera_homelab::{TileResult, sample, tile_layout};

    use super::*;

    #[test]
    fn tiles_are_rasterized() {
        let r = TileRasterizer::new().unwrap();
        let now = Utc::now();
        for kind in WidgetKind::TILES {
            let w = WallpaperWidget { kind, language: TileLanguage::De, ..WallpaperWidget::default() };
            let result = TileResult { data: Ok(sample(kind, now).unwrap()), at: now, failing_since: None };
            let layout = tile_layout(&w, Some(&result), 1.25, now);
            let image = r.render(&layout).unwrap().unwrap();
            assert_eq!([image.width as f32, image.height as f32], layout.size, "{kind:?}");
            assert!(image.rgba.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "premultiplied");
            // No card: the corners and most of the tile stay transparent, the figures are drawn.
            assert_eq!(image.rgba[3], 0, "{kind:?}");
            let alpha: Vec<u8> = image.rgba.chunks(4).map(|p| p[3]).collect();
            let clear = alpha.iter().filter(|a| **a == 0).count();
            assert!(clear * 2 > alpha.len(), "{kind:?}: mostly transparent");
            assert!(alpha.iter().any(|a| *a > 200), "{kind:?}: something drawn");
        }
        assert_eq!(r.render(&TileLayout { size: [0.0, 10.0], shapes: Vec::new() }).unwrap(), None);
    }
}

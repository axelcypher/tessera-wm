//! Executes the drawing operations of a frame ([`crate::scene`]) with Direct2D.
//!
//! Coordinates are DIPs: the device context's DPI is the bar's monitor DPI, so Direct2D maps
//! them to physical pixels. Errors of individual drawing calls are reported by `EndDraw`
//! (see [`super::gfx::Surface::draw`]).

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows_numerics::Vector2;

use super::gfx::{Fonts, color};
use crate::scene::{Op, RectF};

fn d2d_rect(r: &RectF) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

fn rounded(r: &RectF, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius }
}

/// Draws `ops` onto `dc`, which must be between `BeginDraw` and `EndDraw`. `text(widget, cell)`
/// returns the cached text layout of a cell, `image(key)` the bitmap of a program icon.
pub(crate) fn execute<'a, 'b>(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    ops: &[Op],
    fonts: &Fonts,
    text: impl Fn(usize, usize) -> Option<&'a IDWriteTextLayout>,
    image: impl Fn(&str) -> Option<&'b ID2D1Bitmap1>,
) {
    let transparent = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    // SAFETY: the device context is in a BeginDraw/EndDraw pair (guaranteed by the caller);
    // every pointer passed below refers to a local that outlives the call.
    unsafe { dc.Clear(Some(&raw const transparent)) };
    for op in ops {
        match op {
            Op::Fill { rect, radius, color: c } => {
                let c = color(*c);
                // SAFETY: see above.
                unsafe {
                    brush.SetColor(&raw const c);
                    if *radius > 0.0 {
                        let r = rounded(rect, *radius);
                        dc.FillRoundedRectangle(&raw const r, brush);
                    } else {
                        let r = d2d_rect(rect);
                        dc.FillRectangle(&raw const r, brush);
                    }
                }
            }
            Op::Stroke { rect, radius, width, color: c } => {
                let c = color(*c);
                let r = rounded(rect, *radius);
                // SAFETY: see above.
                unsafe {
                    brush.SetColor(&raw const c);
                    dc.DrawRoundedRectangle(&raw const r, brush, *width, None::<&ID2D1StrokeStyle>);
                }
            }
            Op::Label { rect, text: label, color: c, size, bold, icon, align } => {
                let layout = match fonts.label(label, *size, *bold, *icon, (rect.width, rect.height), *align) {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::debug!("cannot lay out a popup label: {e}");
                        continue;
                    }
                };
                let c = color(*c);
                let clip = d2d_rect(rect);
                // SAFETY: see above; the clip is pushed and popped within this block.
                unsafe {
                    brush.SetColor(&raw const c);
                    dc.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    dc.DrawTextLayout(
                        Vector2 { X: rect.x, Y: rect.y },
                        &layout,
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                    dc.PopAxisAlignedClip();
                }
            }
            Op::Image { widget, cell, key, rect, area, opacity, color: c } => {
                let opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
                if let Some(bitmap) = image(key) {
                    let dest = d2d_rect(rect);
                    // SAFETY: see above.
                    unsafe {
                        dc.DrawBitmap(
                            bitmap,
                            Some(&raw const dest),
                            opacity,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                    }
                    continue;
                }
                // The placeholder glyph while the icon is not loaded (or the program has none).
                let Some(layout) = text(*widget, *cell) else { continue };
                let glyph = RectF::new(rect.x, area.y, area.right() - rect.x, area.height);
                if glyph.is_empty() || fonts.fit(layout, glyph.width, glyph.height, false).is_err() {
                    continue;
                }
                let mut c = color(*c);
                c.a *= opacity;
                let clip = d2d_rect(&glyph);
                // SAFETY: see above; the clip is pushed and popped within this block.
                unsafe {
                    brush.SetColor(&raw const c);
                    dc.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    dc.DrawTextLayout(
                        Vector2 { X: glyph.x, Y: glyph.y },
                        layout,
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                    dc.PopAxisAlignedClip();
                }
            }
            Op::Text { widget, cell, rect, color: c, trim } => {
                let Some(layout) = text(*widget, *cell) else { continue };
                if let Err(e) = fonts.fit(layout, rect.width, rect.height, *trim) {
                    tracing::debug!("cannot fit the text of widget {widget}: {e}");
                    continue;
                }
                let c = color(*c);
                let clip = d2d_rect(rect);
                // SAFETY: see above; the clip is pushed and popped within this block.
                unsafe {
                    brush.SetColor(&raw const c);
                    dc.PushAxisAlignedClip(&raw const clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    dc.DrawTextLayout(
                        Vector2 { X: rect.x, Y: rect.y },
                        layout,
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                    dc.PopAxisAlignedClip();
                }
            }
        }
    }
}

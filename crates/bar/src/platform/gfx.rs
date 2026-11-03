//! Rendering: Direct3D 11 → DXGI composition swap chain → DirectComposition visual, drawn with
//! a Direct2D 1.1 device context; text with DirectWrite.
//!
//! The swap chain uses premultiplied alpha, so the bar has true per-pixel transparency
//! (translucent background, rounded corners) without layered windows. Device-independent
//! objects (the Direct2D and DirectWrite factories, text formats and layouts) survive a device
//! loss; [`Device`] and every [`Surface`] are recreated after `D2DERR_RECREATE_TARGET` or
//! `DXGI_ERROR_DEVICE_REMOVED/RESET`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;

use tessera_config::BarConfig;
use tessera_core::Color;
use windows::Win32::Foundation::{
    D2DERR_RECREATE_TARGET, DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED, E_FAIL, HMODULE, HWND,
};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1Image, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_9_1, D3D_FEATURE_LEVEL_9_2,
    D3D_FEATURE_LEVEL_9_3, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_TRIMMING_GRANULARITY_NONE,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
    IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{BOOL, Interface, PCWSTR, Result};

use super::util::{from_wide, wide};
use crate::format::Span;
use crate::scene::Align;

/// Whether an error means the device (and everything created from it) must be recreated.
pub(crate) fn is_device_lost(e: &windows::core::Error) -> bool {
    let code = e.code();
    code == D2DERR_RECREATE_TARGET || code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET
}

/// Straight-alpha colour for Direct2D (which premultiplies when drawing).
pub(crate) fn color(c: Color) -> D2D1_COLOR_F {
    let [r, g, b, a] = c.to_f32();
    D2D1_COLOR_F { r, g, b, a }
}

/// Device independent factories, created once.
#[derive(Debug)]
pub(crate) struct Factories {
    pub(crate) d2d: ID2D1Factory1,
    pub(crate) dwrite: IDWriteFactory,
}

impl Factories {
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: plain factory creation without options.
        let d2d: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }?;
        // SAFETY: plain factory creation.
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
        Ok(Self { d2d, dwrite })
    }
}

const FEATURE_LEVELS: [windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL; 7] = [
    D3D_FEATURE_LEVEL_11_1,
    D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_9_3,
    D3D_FEATURE_LEVEL_9_2,
    D3D_FEATURE_LEVEL_9_1,
];

fn create_d3d(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: valid feature level slice and out pointer; no adapter, no software module.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&FEATURE_LEVELS),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            None,
        )
    }?;
    device.ok_or_else(|| windows::core::Error::from(E_FAIL))
}

/// The GPU device shared by all bars.
#[derive(Debug)]
pub(crate) struct Device {
    d3d: ID3D11Device,
    factory: IDXGIFactory2,
    d2d: ID2D1Device,
    dcomp: IDCompositionDevice,
}

impl Device {
    /// Creates the device on the default hardware adapter, falling back to WARP (software).
    pub(crate) fn new(factories: &Factories) -> Result<Self> {
        let d3d = create_d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|e| {
            tracing::warn!("no hardware Direct3D device ({e}); using the WARP software renderer");
            create_d3d(D3D_DRIVER_TYPE_WARP)
        })?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        // SAFETY: plain COM calls on valid interfaces.
        let (factory, d2d, dcomp) = unsafe {
            let adapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let d2d = factories.d2d.CreateDevice(&dxgi)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            (factory, d2d, dcomp)
        };
        Ok(Self { d3d, factory, d2d, dcomp })
    }
}

/// The render target of one bar window: a composition swap chain shown by a DirectComposition
/// visual bound to the window, and the Direct2D device context drawing into it.
#[derive(Debug)]
pub(crate) struct Surface {
    swapchain: IDXGISwapChain1,
    // The composition target and visual must stay alive while the window shows the content.
    // The target is released explicitly (before the final commit) when the surface is dropped.
    target: Option<IDCompositionTarget>,
    visual: IDCompositionVisual,
    dcomp: IDCompositionDevice,
    d3d: ID3D11Device,
    factory: IDXGIFactory2,
    dc: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    width: u32,
    height: u32,
    dpi: u32,
}

/// Creates a premultiplied-alpha composition swap chain of `width × height` pixels.
fn create_swapchain(factory: &IDXGIFactory2, d3d: &ID3D11Device, width: u32, height: u32) -> Result<IDXGISwapChain1> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width.max(1),
        Height: height.max(1),
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: BOOL(0),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        Flags: 0,
    };
    // SAFETY: valid factory, device and descriptor; the swap chain is returned owned.
    unsafe { factory.CreateSwapChainForComposition(d3d, &raw const desc, None) }
}

impl Surface {
    /// Creates a swap chain of `width × height` physical pixels and attaches it to `hwnd`.
    pub(crate) fn new(device: &Device, hwnd: HWND, width: u32, height: u32, dpi: u32) -> Result<Self> {
        let (width, height) = (width.max(1), height.max(1));
        let swapchain = create_swapchain(&device.factory, &device.d3d, width, height)?;
        // SAFETY: valid devices and window; the created objects are owned by the result.
        let (target, visual, dc, brush) = unsafe {
            // A window can be bound to one target only. Every surface releases its target and
            // commits its own device when it is dropped (also the surfaces of a lost device,
            // which are dropped before the device), so the window is free here. If it is not
            // (another device still composes it), the error is returned and the caller retries
            // later instead of drawing into a target that is not shown (P4-N8).
            let target = match device.dcomp.CreateTargetForHwnd(hwnd, true) {
                Err(e) if e.code() == DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED => {
                    tracing::debug!("the window is still composed by a previous device");
                    return Err(e);
                }
                other => other?,
            };
            let visual = device.dcomp.CreateVisual()?;
            visual.SetContent(&swapchain)?;
            target.SetRoot(&visual)?;
            device.dcomp.Commit()?;
            let dc = device.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // ClearType needs an opaque background; the target has an alpha channel.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let white = color(Color::WHITE);
            let brush = dc.CreateSolidColorBrush(&raw const white, None)?;
            (target, visual, dc, brush)
        };
        let surface = Self {
            swapchain,
            target: Some(target),
            visual,
            dcomp: device.dcomp.clone(),
            d3d: device.d3d.clone(),
            factory: device.factory.clone(),
            dc,
            brush,
            width,
            height,
            dpi,
        };
        surface.bind_target()?;
        Ok(surface)
    }

    #[allow(clippy::cast_precision_loss)]
    fn bind_target(&self) -> Result<()> {
        let dpi = self.dpi.max(1) as f32;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: ManuallyDrop::new(None),
        };
        // SAFETY: the back buffer of a live swap chain and valid bitmap properties.
        unsafe {
            let buffer: IDXGISurface = self.swapchain.GetBuffer(0)?;
            let bitmap = self.dc.CreateBitmapFromDxgiSurface(&buffer, Some(&raw const props))?;
            self.dc.SetTarget(&bitmap);
            self.dc.SetDpi(dpi, dpi);
        }
        Ok(())
    }

    /// Resizes the swap chain (physical pixels) and updates the DPI. If the buffers cannot be
    /// resized (other than by a lost device), a new swap chain is put into the same visual.
    pub(crate) fn resize(&mut self, width: u32, height: u32, dpi: u32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height, dpi) == (self.width, self.height, self.dpi) {
            return Ok(());
        }
        // SAFETY: the device context's reference to the back buffer must be released before
        // the buffers can be resized; nothing else holds one.
        let resized = unsafe {
            self.dc.SetTarget(None::<&ID2D1Image>);
            self.swapchain.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))
        };
        if let Err(e) = resized {
            if is_device_lost(&e) {
                return Err(e);
            }
            tracing::debug!("ResizeBuffers failed ({e}); creating a new swap chain");
            let swapchain = create_swapchain(&self.factory, &self.d3d, width, height)?;
            // SAFETY: plain COM calls on live objects owned by `self`.
            unsafe {
                self.visual.SetContent(&swapchain)?;
                self.dcomp.Commit()?;
            }
            self.swapchain = swapchain;
        }
        self.width = width;
        self.height = height;
        self.dpi = dpi;
        self.bind_target()
    }

    /// A bitmap of a program icon (premultiplied BGRA) for this surface's device context.
    pub(crate) fn icon_bitmap(&self, image: &tessera_common::app_icon::IconImage) -> Result<ID2D1Bitmap1> {
        let size = image.size.max(1);
        let pitch = size.checked_mul(4).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        if image.pixels.len() != usize::try_from(u64::from(pitch) * u64::from(size)).unwrap_or(usize::MAX) {
            return Err(E_FAIL.into());
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };
        // SAFETY: the pixel buffer holds `size` rows of `pitch` bytes (checked above) and
        // outlives the call, which copies it.
        unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: size, height: size },
                Some(image.pixels.as_ptr().cast()),
                pitch,
                &raw const props,
            )
        }
    }

    /// Draws a frame and presents it. Errors (including device loss) are returned; the caller
    /// must not draw again before the error is handled.
    pub(crate) fn draw(&self, paint: impl FnOnce(&ID2D1DeviceContext, &ID2D1SolidColorBrush)) -> Result<()> {
        // SAFETY: BeginDraw/EndDraw are paired on a context with a bound target.
        unsafe {
            self.dc.BeginDraw();
            paint(&self.dc, &self.brush);
            self.dc.EndDraw(None, None)?;
            self.swapchain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // Unbind the content, release the target and only then commit: the window is free for
        // a target of another device only after the release was committed on this device.
        if let Some(target) = self.target.take() {
            // SAFETY: plain COM call on a live object owned by `self`.
            if let Err(e) = unsafe { target.SetRoot(None::<&IDCompositionVisual>) } {
                tracing::debug!("detaching the composition visual failed: {e}");
            }
            drop(target);
        }
        // SAFETY: plain COM call on a live device.
        if let Err(e) = unsafe { self.dcomp.Commit() } {
            tracing::debug!("committing the released composition target failed: {e}");
        }
    }
}

/// Whether a surface error means "try again later" rather than a broken configuration.
pub(crate) fn is_retryable(e: &windows::core::Error) -> bool {
    e.code() == DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED
}

/// Font families and the text format of the bar.
#[derive(Debug)]
pub(crate) struct Fonts {
    dwrite: IDWriteFactory,
    format: IDWriteTextFormat,
    trimming_sign: IDWriteInlineObject,
    icon_family: Vec<u16>,
    /// Size of the text format.
    size: f32,
    collection: Option<IDWriteFontCollection>,
    /// Widget fonts that were looked up: the family to use (`None`: not installed, the bar's
    /// text font is used).
    families: RefCell<HashMap<String, Option<Vec<u16>>>>,
}

/// The font of a widget's text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextStyle<'a> {
    /// Text font (`None`: the bar's).
    pub(crate) family: Option<&'a str>,
    /// Size of text and icons.
    pub(crate) size: f32,
    /// Text weight (400 normal).
    pub(crate) weight: u16,
}

fn system_fonts(dwrite: &IDWriteFactory) -> Option<IDWriteFontCollection> {
    let mut collection = None;
    // SAFETY: valid out pointer.
    unsafe { dwrite.GetSystemFontCollection(&raw mut collection, false) }.ok()?;
    collection
}

fn has_family(collection: Option<&IDWriteFontCollection>, family: &str) -> bool {
    let Some(collection) = collection else { return true };
    let name = wide(family);
    let (mut index, mut exists) = (0u32, BOOL(0));
    // SAFETY: NUL-terminated name and valid out pointers.
    unsafe { collection.FindFamilyName(PCWSTR(name.as_ptr()), &raw mut index, &raw mut exists) }.is_ok()
        && exists.as_bool()
}

/// The first installed family of `preferred` followed by `fallbacks`.
fn pick_family(collection: Option<&IDWriteFontCollection>, preferred: &str, fallbacks: &[&str]) -> Option<String> {
    let preferred = preferred.trim();
    if !preferred.is_empty() && has_family(collection, preferred) {
        return Some(preferred.to_owned());
    }
    let found = fallbacks.iter().find(|f| has_family(collection, f)).map(|f| (*f).to_owned());
    // Expected for the default fonts on Windows 10 (no "Segoe UI Variable", no "Segoe Fluent
    // Icons"), so this is not a warning.
    tracing::info!(
        "font '{preferred}' is not installed; using {}",
        found.as_deref().map_or_else(|| "the system default".to_owned(), |f| format!("'{f}'"))
    );
    found
}

fn user_locale() -> Vec<u16> {
    let mut buf = [0u16; 85];
    // SAFETY: writable buffer of LOCALE_NAME_MAX_LENGTH characters.
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len <= 0 {
        return wide("en-us");
    }
    wide(&from_wide(&buf))
}

impl Fonts {
    /// Creates the text format for the configuration, falling back to installed families.
    pub(crate) fn new(dwrite: &IDWriteFactory, cfg: &BarConfig) -> Result<Self> {
        let collection = system_fonts(dwrite);
        let text_family = pick_family(collection.as_ref(), &cfg.font_family, &["Segoe UI Variable Text", "Segoe UI"])
            .unwrap_or_else(|| "Segoe UI".to_owned());
        let icon_family =
            pick_family(collection.as_ref(), &cfg.icon_font_family, &["Segoe Fluent Icons", "Segoe MDL2 Assets"])
                .unwrap_or_else(|| text_family.clone());
        let size = if cfg.font_size.is_finite() { cfg.font_size.clamp(4.0, 72.0) } else { 13.0 };
        let family = wide(&text_family);
        let locale = user_locale();
        // SAFETY: NUL-terminated strings that outlive the calls.
        let (format, trimming_sign) = unsafe {
            let format = dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale.as_ptr()),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let trimming_sign = dwrite.CreateEllipsisTrimmingSign(&format)?;
            (format, trimming_sign)
        };
        Ok(Self {
            dwrite: dwrite.clone(),
            format,
            trimming_sign,
            icon_family: wide(&icon_family),
            size,
            collection,
            families: RefCell::new(HashMap::new()),
        })
    }

    /// The family name to use for a widget font (checked once whether it is installed).
    fn family(&self, name: &str) -> Option<Vec<u16>> {
        let mut families = self.families.borrow_mut();
        families
            .entry(name.to_owned())
            .or_insert_with(|| {
                let installed = has_family(self.collection.as_ref(), name.trim());
                if !installed {
                    tracing::info!("font '{name}' of a widget is not installed; using the bar's font");
                }
                installed.then(|| wide(name.trim()))
            })
            .clone()
    }

    /// Lays out a cell's spans (icon spans in the icon font) and returns the layout with its
    /// natural width in DIPs.
    pub(crate) fn layout(
        &self,
        spans: &[Span],
        height: f32,
        style: &TextStyle<'_>,
    ) -> Result<(IDWriteTextLayout, f32)> {
        let mut text: Vec<u16> = Vec::new();
        let (mut icon_ranges, mut text_ranges) = (Vec::new(), Vec::new());
        for span in spans {
            let start = text.len();
            text.extend(span.text.encode_utf16());
            if text.len() > start {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: u32::try_from(start).unwrap_or(u32::MAX),
                    length: u32::try_from(text.len() - start).unwrap_or(0),
                };
                if span.icon { icon_ranges.push(range) } else { text_ranges.push(range) }
            }
        }
        let family = style.family.and_then(|f| self.family(f));
        let size = if style.size.is_finite() { style.size.clamp(4.0, 72.0) } else { self.size };
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: u32::try_from(text.len()).unwrap_or(u32::MAX) };
        // SAFETY: `text` and the family names outlive the calls; the ranges lie within `text`.
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&text, &self.format, 100_000.0, height.max(1.0))?;
            for range in icon_ranges {
                layout.SetFontFamilyName(PCWSTR(self.icon_family.as_ptr()), range)?;
            }
            if (size - self.size).abs() > f32::EPSILON {
                layout.SetFontSize(size, all)?;
            }
            for range in text_ranges {
                if let Some(family) = &family {
                    layout.SetFontFamilyName(PCWSTR(family.as_ptr()), range)?;
                }
                if style.weight != 400 {
                    layout.SetFontWeight(DWRITE_FONT_WEIGHT(i32::from(style.weight.clamp(1, 999))), range)?;
                }
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&raw mut metrics)?;
            let width = metrics.widthIncludingTrailingWhitespace;
            Ok((layout, if width.is_finite() { width.max(0.0).ceil() } else { 0.0 }))
        }
    }

    /// Lays out a popup label in a box of `width × height` DIPs (vertically centred).
    pub(crate) fn label(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        icon: bool,
        (width, height): (f32, f32),
        align: Align,
    ) -> Result<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: u32::try_from(wide.len()).unwrap_or(u32::MAX) };
        let size = if size.is_finite() { size.clamp(4.0, 72.0) } else { self.size };
        let alignment = match align {
            Align::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        // SAFETY: `wide` and the family name outlive the calls; the range covers `wide`.
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&wide, &self.format, width.max(1.0), height.max(1.0))?;
            layout.SetFontSize(size, all)?;
            if icon {
                layout.SetFontFamilyName(PCWSTR(self.icon_family.as_ptr()), all)?;
            }
            if bold {
                layout.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, all)?;
            }
            layout.SetTextAlignment(alignment)?;
            Ok(layout)
        }
    }

    /// Restricts a layout to `width` DIPs, trimming with an ellipsis when `trim` is set.
    pub(crate) fn fit(&self, layout: &IDWriteTextLayout, width: f32, height: f32, trim: bool) -> Result<()> {
        let none = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_NONE, delimiter: 0, delimiterCount: 0 };
        let chars =
            DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        // SAFETY: plain setters on a valid layout; the trimming sign outlives the layout's use.
        unsafe {
            layout.SetMaxWidth(width.max(1.0))?;
            layout.SetMaxHeight(height.max(1.0))?;
            if trim {
                layout.SetTrimming(&raw const chars, &self.trimming_sign)?;
            } else {
                layout.SetTrimming(&raw const none, None::<&IDWriteInlineObject>)?;
            }
        }
        Ok(())
    }
}

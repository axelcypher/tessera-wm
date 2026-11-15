//! Direct3D 11 objects used by the render thread: the device, render textures, swap chains and
//! the fullscreen-triangle draw calls. Everything here lives on the render thread.

use std::collections::VecDeque;
use std::time::Duration;

use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::{HMODULE, HWND, S_FALSE, S_OK, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_ASYNC_GETDATA_DONOTFLUSH, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_FLAG,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FLOAT32_MAX, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_QUERY, D3D11_QUERY_DATA_TIMESTAMP_DISJOINT,
    D3D11_QUERY_DESC, D3D11_QUERY_EVENT, D3D11_QUERY_TIMESTAMP, D3D11_QUERY_TIMESTAMP_DISJOINT,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_TEXTURE_ADDRESS_MODE, D3D11_TEXTURE_ADDRESS_WRAP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, D3D11_VIEWPORT, D3D11CreateDevice, ID3D11Buffer, ID3D11DepthStencilView,
    ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11Query, ID3D11RenderTargetView, ID3D11Resource,
    ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_VERTEX_BUFFER, D3D11_BLEND, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP, D3D11_BLEND_OP_ADD, D3D11_BLEND_OP_MAX, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CULL_NONE,
    D3D11_FEATURE_D3D11_OPTIONS, D3D11_FEATURE_DATA_D3D11_OPTIONS, D3D11_FILL_SOLID, D3D11_INPUT_ELEMENT_DESC,
    D3D11_INPUT_PER_INSTANCE_DATA, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, ID3D11BlendState,
    ID3D11DeviceContext1, ID3D11InputLayout, ID3D11RasterizerState,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SUBRESOURCE_DATA, D3D11_USAGE_IMMUTABLE, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED,
    DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_WAS_STILL_DRAWING,
    DXGI_MWA_NO_ALT_ENTER, DXGI_MWA_NO_WINDOW_CHANGES, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIDevice1,
    IDXGIFactory1, IDXGIFactory2, IDXGIOutput, IDXGISwapChain1, IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::{HRESULT, Interface, s};

use super::compile::{CompileError, ShaderCache};
use super::util::{OwnedHandle, from_wide};
use crate::canvas::CpuImage;
use crate::gpu_guard::LossCause;
use crate::shader::{
    BLIT_PS, COMPOSITE_PS, DOWNSAMPLE_PS, DownsampleConstants, FULLSCREEN_VS, FrameConstants, LayerConstants,
    MAX_LAYERS, MEDIA_PS, MediaConstants, PIXEL_TARGET, TEXT_MOVED_PS, TEXT_PS, TRACE_COMPOSITE_PS, TRACE_PS, TRACE_VS,
    TextMovedConstants, TraceConstants, VERTEX_TARGET,
};
use crate::widgets::{Capsule, WidgetDraw};

/// A GPU error: the device is gone (recreate everything) or a single operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GpuError {
    /// `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET`.
    Lost(String),
    /// Anything else.
    Failed(String),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lost(m) => write!(f, "GPU device lost: {m}"),
            Self::Failed(m) => f.write_str(m),
        }
    }
}

/// Whether an HRESULT means the device must be recreated.
pub(crate) fn is_device_lost(code: HRESULT) -> bool {
    [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DRIVER_INTERNAL_ERROR]
        .contains(&code)
}

/// Classifies the reason `GetDeviceRemovedReason` reports.
pub(crate) fn loss_cause(reason: HRESULT) -> LossCause {
    if reason == DXGI_ERROR_DEVICE_HUNG {
        LossCause::Hung
    } else if reason == DXGI_ERROR_DEVICE_RESET {
        LossCause::Reset
    } else if reason == DXGI_ERROR_DEVICE_REMOVED {
        LossCause::Removed
    } else {
        LossCause::Other
    }
}

/// PCI vendor and device id of the "Microsoft Basic Render Driver" (WARP behind a hardware
/// device: no GPU driver is installed).
const BASIC_RENDER_DRIVER: (u32, u32) = (0x1414, 0x008c);

/// The locally unique id of an adapter (`LUID`: low part, high part). A driver update or
/// reinstallation gives the adapter a new one.
pub(crate) type AdapterId = (u32, i32);

/// The ids of the hardware adapters (not WARP, not the Basic Render Driver), sorted, from a
/// fresh DXGI factory (an existing factory keeps listing the adapters it saw at creation).
pub(crate) fn hardware_adapters() -> Result<Vec<AdapterId>, String> {
    // SAFETY: creating a factory has no preconditions.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
    let mut ids = Vec::new();
    for index in 0.. {
        // SAFETY: enumerating the factory's adapters; an index past the last one fails with
        // DXGI_ERROR_NOT_FOUND.
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(format!("EnumAdapters1: {e}")),
        };
        // SAFETY: plain getter on a live adapter.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        let software = desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0
            || (desc.VendorId, desc.DeviceId) == BASIC_RENDER_DRIVER;
        if !software {
            ids.push((desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart));
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

/// Classifies an API error with context.
pub(crate) fn gpu_error(what: &str, e: &windows::core::Error) -> GpuError {
    let message = format!("{what}: {e}");
    if is_device_lost(e.code()) { GpuError::Lost(message) } else { GpuError::Failed(message) }
}

/// A texture that can be rendered to and sampled.
#[derive(Debug, Clone)]
pub(crate) struct RenderTexture {
    pub(crate) texture: ID3D11Texture2D,
    pub(crate) rtv: ID3D11RenderTargetView,
    pub(crate) srv: ID3D11ShaderResourceView,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// A swap chain bound to a wallpaper window.
#[derive(Debug)]
pub(crate) struct SwapTarget {
    swap: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    /// Frame latency waitable object (flip model only).
    waitable: Option<OwnedHandle>,
    flags: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Flip model (`false` = the bitblt fallback).
    pub(crate) flip: bool,
}

impl SwapTarget {
    /// The back buffer's render target view.
    pub(crate) fn rtv(&self) -> Option<&ID3D11RenderTargetView> {
        self.rtv.as_ref()
    }

    /// Whether the swap chain can accept a new frame now (always true without a waitable
    /// object). Consumes one "frame slot" when it returns true; the caller must present.
    pub(crate) fn ready(&self) -> bool {
        match &self.waitable {
            // SAFETY: the waitable object is owned by `self` and valid.
            Some(h) => unsafe { WaitForSingleObject(h.raw(), 0) == WAIT_OBJECT_0 },
            None => true,
        }
    }

    /// Presents with vsync. Occlusion is not an error.
    pub(crate) fn present(&self) -> Result<(), GpuError> {
        // SAFETY: presenting a swap chain owned by this thread.
        let hr = unsafe { self.swap.Present(1, DXGI_PRESENT(0)) };
        if hr.is_ok() {
            return Ok(());
        }
        let e = windows::core::Error::from_hresult(hr);
        Err(gpu_error("Present", &e))
    }

    /// Resizes the buffers (the back buffer view is recreated).
    pub(crate) fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<(), GpuError> {
        self.rtv = None;
        // ResizeBuffers requires that no view of the back buffer is alive or bound.
        // SAFETY: context calls on the render thread.
        unsafe {
            gpu.context.OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            gpu.context.ClearState();
            gpu.context.Flush();
        }
        // SAFETY: no outstanding back buffer references (see above); same flags as at creation.
        unsafe {
            self.swap.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(self.flags as i32))
        }
        .map_err(|e| gpu_error("ResizeBuffers", &e))?;
        self.width = width;
        self.height = height;
        self.rtv = Some(back_buffer_view(&gpu.device, &self.swap)?);
        Ok(())
    }
}

fn back_buffer_view(device: &ID3D11Device, swap: &IDXGISwapChain1) -> Result<ID3D11RenderTargetView, GpuError> {
    // SAFETY: buffer 0 is the current back buffer of a D3D11 swap chain.
    let buffer: ID3D11Texture2D = unsafe { swap.GetBuffer(0) }.map_err(|e| gpu_error("GetBuffer", &e))?;
    let mut rtv = None;
    // SAFETY: creating a view of a live texture; `rtv` receives the result.
    unsafe { device.CreateRenderTargetView(&buffer, None, Some(&raw mut rtv)) }
        .map_err(|e| gpu_error("CreateRenderTargetView", &e))?;
    rtv.ok_or_else(|| GpuError::Failed("CreateRenderTargetView returned nothing".into()))
}

/// Ring of staging textures for reading the RGB canvas back without stalling: a copy is
/// mapped only once the GPU finished it (`D3D11_MAP_FLAG_DO_NOT_WAIT`).
#[derive(Debug)]
pub(crate) struct Readback {
    slots: Vec<ID3D11Texture2D>,
    /// Sequence number of the copy in each slot (0 = empty or already read).
    seq: Vec<u64>,
    next_seq: u64,
    write: usize,
    width: u32,
    height: u32,
}

/// Number of staging textures (a copy is typically readable one or two frames later).
pub(crate) const READBACK_SLOTS: usize = 3;

impl Readback {
    /// Queues a copy of `source` (same size and format).
    pub(crate) fn copy_from(&mut self, gpu: &Gpu, source: &ID3D11Texture2D) {
        let Some(slot) = self.slots.get(self.write) else { return };
        // SAFETY: both textures belong to this device and have the same description.
        unsafe { gpu.context.CopyResource(slot, source) };
        self.next_seq += 1;
        self.seq[self.write] = self.next_seq;
        self.write = (self.write + 1) % self.slots.len();
    }

    /// Maps the newest finished copy and converts it; `None` if nothing new is ready.
    pub(crate) fn read(&mut self, gpu: &Gpu) -> Result<Option<CpuImage>, GpuError> {
        let mut order: Vec<usize> = (0..self.slots.len()).filter(|i| self.seq[*i] != 0).collect();
        order.sort_by_key(|i| std::cmp::Reverse(self.seq[*i]));
        for i in order {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: mapping a staging texture of this device for reading, without waiting.
            let result = unsafe {
                gpu.context.Map(
                    &self.slots[i],
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                    Some(&raw mut mapped),
                )
            };
            match result {
                Ok(()) => {
                    let (w, h) = (self.width as usize, self.height as usize);
                    let pitch = mapped.RowPitch as usize;
                    let len = pitch.saturating_mul(h.saturating_sub(1)).saturating_add(w * 4);
                    let image = if mapped.pData.is_null() || pitch < w * 4 {
                        None
                    } else {
                        // SAFETY: a mapped 2D staging texture provides `RowPitch` bytes per row
                        // for `height` rows; `len` stays within that.
                        let data = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len) };
                        CpuImage::from_rgba8(w, h, pitch, data)
                    };
                    // SAFETY: unmapping the subresource mapped above.
                    unsafe { gpu.context.Unmap(&self.slots[i], 0) };
                    // This copy and every older one are consumed.
                    let seq = self.seq[i];
                    for s in &mut self.seq {
                        if *s <= seq {
                            *s = 0;
                        }
                    }
                    return Ok(image);
                }
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => {}
                Err(e) => return Err(gpu_error("Map (readback)", &e)),
            }
        }
        Ok(None)
    }
}

/// The device and the objects shared by all surfaces.
#[derive(Debug)]
pub(crate) struct Gpu {
    pub(crate) device: ID3D11Device,
    pub(crate) context: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    /// Adapter description.
    pub(crate) adapter: String,
    /// The adapter's id.
    pub(crate) adapter_id: AdapterId,
    /// WARP (software) is used.
    pub(crate) software: bool,
    vs: ID3D11VertexShader,
    blit_ps: ID3D11PixelShader,
    downsample_ps: ID3D11PixelShader,
    /// `None` if it could not be created: scenes then show their background alone (the
    /// wallpapers themselves must not depend on it).
    composite_ps: Option<ID3D11PixelShader>,
    /// `None` if it could not be created: no widgets then.
    trace: Option<TracePipeline>,
    /// `None` if it could not be created: image and video backgrounds show their fallback.
    media_ps: Option<ID3D11PixelShader>,
    /// `None` if it could not be created: no lyrics widgets then.
    text: Option<TextPipeline>,
    wrap: ID3D11SamplerState,
    clamp: ID3D11SamplerState,
    frame_cb: ID3D11Buffer,
    downsample_cb: ID3D11Buffer,
    layers_cb: ID3D11Buffer,
    media_cb: ID3D11Buffer,
    /// The device was created with Direct3D video support (hardware video decoding).
    video_support: bool,
    /// The device is multithread protected (Media Foundation uses it from its threads).
    video_protected: std::cell::Cell<bool>,
}

/// The textures of a composite: the background frame and the scene layers.
pub(crate) type CompositeTextures = [Option<ID3D11ShaderResourceView>; 1 + MAX_LAYERS];

/// The objects that draw widgets ([`crate::widgets`]): capsules into a coverage target with
/// `max` blending, then the coloured coverage over the frame, both scissored to what the widget
/// covers.
#[derive(Debug)]
struct TracePipeline {
    vs: ID3D11VertexShader,
    layout: ID3D11InputLayout,
    ps: ID3D11PixelShader,
    composite_ps: ID3D11PixelShader,
    max_blend: ID3D11BlendState,
    over_blend: ID3D11BlendState,
    /// No culling, scissor test on.
    raster: ID3D11RasterizerState,
    constants: ID3D11Buffer,
    /// The Direct3D 11.1 context, for clearing a part of the coverage target (`ClearView`);
    /// without it the whole target is cleared.
    context1: Option<ID3D11DeviceContext1>,
}

/// The objects that draw the pictures of lyrics widgets: [`TEXT_PS`] with premultiplied "over"
/// blending, and [`TEXT_MOVED_PS`] with its constants for words that broke off.
#[derive(Debug)]
struct TextPipeline {
    ps: ID3D11PixelShader,
    moved_ps: ID3D11PixelShader,
    moved_cb: ID3D11Buffer,
    over_blend: ID3D11BlendState,
}

impl TextPipeline {
    fn new(cache: &ShaderCache, device: &ID3D11Device) -> Result<Self, GpuError> {
        Ok(Self {
            ps: internal_shader(cache, TEXT_PS, PIXEL_TARGET, |b| create_pixel_shader(device, b))?,
            moved_ps: internal_shader(cache, TEXT_MOVED_PS, PIXEL_TARGET, |b| create_pixel_shader(device, b))?,
            moved_cb: constant_buffer(device, std::mem::size_of::<TextMovedConstants>())?,
            over_blend: blend_state(device, D3D11_BLEND_OP_ADD, D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA)?,
        })
    }
}

/// Restores the blend and rasterizer states and unbinds the shader input of the widget passes
/// when dropped, also when drawing the widgets fails half way.
struct RestoreStates<'a>(&'a ID3D11DeviceContext);

impl Drop for RestoreStates<'_> {
    fn drop(&mut self) {
        let unbind: [Option<ID3D11ShaderResourceView>; 1] = [None];
        // SAFETY: restores the default states the other draws of this context expect; the
        // array outlives the call.
        unsafe {
            self.0.OMSetBlendState(None, None, u32::MAX);
            self.0.RSSetState(None);
            self.0.PSSetShaderResources(0, Some(&unbind));
        }
    }
}

fn create_input_layout(device: &ID3D11Device, bytecode: &[u8]) -> Result<ID3D11InputLayout, GpuError> {
    let element = |index: u32, format, offset: u32| D3D11_INPUT_ELEMENT_DESC {
        SemanticName: s!("TEXCOORD"),
        SemanticIndex: index,
        Format: format,
        InputSlot: 0,
        AlignedByteOffset: offset,
        InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
        InstanceDataStepRate: 1,
    };
    // One capsule per instance: both ends (float4), then radius and opacity (float2).
    let elements = [element(0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0), element(1, DXGI_FORMAT_R32G32_FLOAT, 16)];
    let mut layout = None;
    // SAFETY: the descriptions use a static semantic name; the bytecode is the vertex shader
    // whose input signature they describe; `layout` receives the result.
    unsafe { device.CreateInputLayout(&elements, bytecode, Some(&raw mut layout)) }
        .map_err(|e| gpu_error("CreateInputLayout", &e))?;
    layout.ok_or_else(|| GpuError::Failed("CreateInputLayout returned nothing".into()))
}

fn blend_state(
    device: &ID3D11Device,
    op: D3D11_BLEND_OP,
    src: D3D11_BLEND,
    dest: D3D11_BLEND,
) -> Result<ID3D11BlendState, GpuError> {
    let target = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: src,
        DestBlend: dest,
        BlendOp: op,
        SrcBlendAlpha: src,
        DestBlendAlpha: dest,
        BlendOpAlpha: op,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let desc = D3D11_BLEND_DESC {
        AlphaToCoverageEnable: false.into(),
        IndependentBlendEnable: false.into(),
        RenderTarget: [target; 8],
    };
    let mut state = None;
    // SAFETY: `desc` is fully initialized; `state` receives the result.
    unsafe { device.CreateBlendState(&raw const desc, Some(&raw mut state)) }
        .map_err(|e| gpu_error("CreateBlendState", &e))?;
    state.ok_or_else(|| GpuError::Failed("CreateBlendState returned nothing".into()))
}

fn rasterizer_state(device: &ID3D11Device) -> Result<ID3D11RasterizerState, GpuError> {
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        FrontCounterClockwise: false.into(),
        DepthBias: 0,
        DepthBiasClamp: 0.0,
        SlopeScaledDepthBias: 0.0,
        DepthClipEnable: true.into(),
        ScissorEnable: true.into(),
        MultisampleEnable: false.into(),
        AntialiasedLineEnable: false.into(),
    };
    let mut state = None;
    // SAFETY: `desc` is fully initialized; `state` receives the result.
    unsafe { device.CreateRasterizerState(&raw const desc, Some(&raw mut state)) }
        .map_err(|e| gpu_error("CreateRasterizerState", &e))?;
    state.ok_or_else(|| GpuError::Failed("CreateRasterizerState returned nothing".into()))
}

impl TracePipeline {
    fn new(cache: &ShaderCache, device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<Self, GpuError> {
        let (vs, layout) = internal_shader(cache, TRACE_VS, VERTEX_TARGET, |b| {
            Ok((create_vertex_shader(device, b)?, create_input_layout(device, b)?))
        })?;
        Ok(Self {
            vs,
            layout,
            ps: internal_shader(cache, TRACE_PS, PIXEL_TARGET, |b| create_pixel_shader(device, b))?,
            composite_ps: internal_shader(cache, TRACE_COMPOSITE_PS, PIXEL_TARGET, |b| create_pixel_shader(device, b))?,
            max_blend: blend_state(device, D3D11_BLEND_OP_MAX, D3D11_BLEND_ONE, D3D11_BLEND_ONE)?,
            over_blend: blend_state(device, D3D11_BLEND_OP_ADD, D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA)?,
            raster: rasterizer_state(device)?,
            constants: constant_buffer(device, std::mem::size_of::<TraceConstants>())?,
            context1: clear_view_context(device, context),
        })
    }
}

/// The Direct3D 11.1 context if the driver supports `ClearView`.
fn clear_view_context(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Option<ID3D11DeviceContext1> {
    let mut options = D3D11_FEATURE_DATA_D3D11_OPTIONS::default();
    // SAFETY: `options` is the structure of this feature and outlives the call; its size is
    // passed along.
    let supported = unsafe {
        device.CheckFeatureSupport(
            D3D11_FEATURE_D3D11_OPTIONS,
            (&raw mut options).cast(),
            std::mem::size_of::<D3D11_FEATURE_DATA_D3D11_OPTIONS>() as u32,
        )
    }
    .is_ok_and(|()| options.ClearView.as_bool());
    supported.then(|| context.cast::<ID3D11DeviceContext1>().ok()).flatten()
}

fn create_device_with(
    adapter: Option<&IDXGIAdapter>,
    driver: D3D_DRIVER_TYPE,
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut device = None;
    let mut context = None;
    let mut level = D3D_FEATURE_LEVEL::default();
    // SAFETY: valid feature level array and out pointers that outlive the call; an explicit
    // adapter requires D3D_DRIVER_TYPE_UNKNOWN (the caller passes it).
    unsafe {
        D3D11CreateDevice(
            adapter,
            driver,
            HMODULE::default(),
            flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            Some(&raw mut level),
            Some(&raw mut context),
        )?;
    }
    match (device, context) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)),
    }
}

fn create_device(
    adapter: Option<&IDXGIAdapter>,
    driver: D3D_DRIVER_TYPE,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    create_device_with(adapter, driver, D3D11_CREATE_DEVICE_FLAG(0))
}

/// Creates the render device with Direct3D video support (hardware decoding of video
/// backgrounds) where the driver offers it, without it otherwise. Returns whether it has it.
fn create_render_device(driver: D3D_DRIVER_TYPE) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, bool)> {
    match create_device_with(None, driver, D3D11_CREATE_DEVICE_VIDEO_SUPPORT) {
        Ok((d, c)) => Ok((d, c, true)),
        Err(e) => {
            tracing::debug!("no Direct3D video support ({e}); videos are decoded in software");
            create_device(None, driver).map(|(d, c)| (d, c, false))
        }
    }
}

fn sampler(device: &ID3D11Device, address: D3D11_TEXTURE_ADDRESS_MODE) -> Result<ID3D11SamplerState, GpuError> {
    let desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: address,
        AddressV: address,
        AddressW: address,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        BorderColor: [0.0; 4],
        MinLOD: 0.0,
        MaxLOD: D3D11_FLOAT32_MAX,
    };
    let mut state = None;
    // SAFETY: `desc` is fully initialized; `state` receives the result.
    unsafe { device.CreateSamplerState(&raw const desc, Some(&raw mut state)) }
        .map_err(|e| gpu_error("CreateSamplerState", &e))?;
    state.ok_or_else(|| GpuError::Failed("CreateSamplerState returned nothing".into()))
}

fn constant_buffer(device: &ID3D11Device, size: usize) -> Result<ID3D11Buffer, GpuError> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: u32::try_from(size).map_err(|_| GpuError::Failed("constant buffer too large".into()))?,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buffer = None;
    // SAFETY: `desc` is fully initialized (size is a multiple of 16); no initial data.
    unsafe { device.CreateBuffer(&raw const desc, None, Some(&raw mut buffer)) }
        .map_err(|e| gpu_error("CreateBuffer", &e))?;
    buffer.ok_or_else(|| GpuError::Failed("CreateBuffer returned nothing".into()))
}

/// Compiles a built-in shader (through the cache) and creates it with `create`. A cache entry
/// the runtime rejects is deleted and the shader compiled again, so a damaged cache cannot keep
/// the device from being created.
fn internal_shader<T>(
    cache: &ShaderCache,
    source: &str,
    target: &str,
    create: impl Fn(&[u8]) -> Result<T, GpuError>,
) -> Result<T, GpuError> {
    let compile = || {
        cache.compile(source, target, None, false).map_err(|e| match e {
            CompileError::Shader(m) | CompileError::Other(m) => GpuError::Failed(format!("built-in shader: {m}")),
        })
    };
    let compiled = compile()?;
    match (create(&compiled.bytecode), &compiled.from_cache) {
        (Err(GpuError::Failed(e)), Some(path)) => {
            tracing::warn!("cached built-in shader rejected ({e}); recompiling");
            ShaderCache::invalidate(path);
            create(&compile()?.bytecode)
        }
        (result, _) => result,
    }
}

fn create_vertex_shader(device: &ID3D11Device, bytecode: &[u8]) -> Result<ID3D11VertexShader, GpuError> {
    let mut vs = None;
    // SAFETY: the runtime validates the bytecode; `vs` receives the result.
    unsafe { device.CreateVertexShader(bytecode, None, Some(&raw mut vs)) }
        .map_err(|e| gpu_error("CreateVertexShader", &e))?;
    vs.ok_or_else(|| GpuError::Failed("CreateVertexShader returned nothing".into()))
}

impl Gpu {
    /// Creates a hardware device (feature level 11.0+), falling back to WARP.
    pub(crate) fn new(cache: &ShaderCache) -> Result<Self, GpuError> {
        let (device, context, warp, video) = match create_render_device(D3D_DRIVER_TYPE_HARDWARE) {
            Ok((d, c, video)) => (d, c, false, video),
            Err(hw) => {
                tracing::warn!("no hardware Direct3D 11 device ({hw}); using the WARP software rasterizer");
                let (d, c) =
                    create_device(None, D3D_DRIVER_TYPE_WARP).map_err(|e| gpu_error("D3D11CreateDevice (WARP)", &e))?;
                (d, c, true, false)
            }
        };
        let mut gpu = Self::finish(cache, device, context, warp)?;
        gpu.video_support = video;
        Ok(gpu)
    }

    /// Creates a WARP device (offscreen tests and measurements).
    #[cfg(test)]
    pub(crate) fn warp(cache: &ShaderCache) -> Result<Self, GpuError> {
        let (device, context) =
            create_device(None, D3D_DRIVER_TYPE_WARP).map_err(|e| gpu_error("D3D11CreateDevice (WARP)", &e))?;
        Self::finish(cache, device, context, true)
    }

    /// The pixels of an RGBA8 render texture (tests; waits for the GPU).
    #[cfg(test)]
    pub(crate) fn read_pixels(&self, source: &RenderTexture) -> Result<Vec<u8>, GpuError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: source.width,
            Height: source.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let staging = self.texture(&desc)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures belong to this device and have the same size and format; the
        // staging texture is mapped for reading (waiting for the copy) and unmapped below.
        unsafe {
            self.context.CopyResource(&staging, &source.texture);
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
                .map_err(|e| gpu_error("Map", &e))?;
        }
        let (w, h) = (source.width as usize * 4, source.height as usize);
        let pitch = mapped.RowPitch as usize;
        let mut out = Vec::with_capacity(w * h);
        if !mapped.pData.is_null() && pitch >= w {
            // SAFETY: a mapped staging texture provides `RowPitch` bytes for each of its rows.
            let data = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * (h - 1) + w) };
            for row in 0..h {
                out.extend_from_slice(&data[row * pitch..row * pitch + w]);
            }
        }
        // SAFETY: unmapping the subresource mapped above.
        unsafe { self.context.Unmap(&staging, 0) };
        Ok(out)
    }

    /// Creates a device on a specific adapter (screen capture needs the adapter that drives
    /// the captured monitor).
    pub(crate) fn on_adapter(cache: &ShaderCache, adapter: &IDXGIAdapter) -> Result<Self, GpuError> {
        let (device, context) = create_device(Some(adapter), D3D_DRIVER_TYPE_UNKNOWN)
            .map_err(|e| gpu_error("D3D11CreateDevice (capture adapter)", &e))?;
        Self::finish(cache, device, context, false)
    }

    fn finish(
        cache: &ShaderCache,
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        warp: bool,
    ) -> Result<Self, GpuError> {
        let dxgi: IDXGIDevice = device.cast().map_err(|e| gpu_error("IDXGIDevice", &e))?;
        // Bounds queued frames of bitblt swap chains (flip swap chains use their own setting).
        if let Ok(d1) = dxgi.cast::<IDXGIDevice1>() {
            // SAFETY: plain setter on a live device.
            let _ = unsafe { d1.SetMaximumFrameLatency(1) };
        }
        // SAFETY: plain getters on a live device.
        let adapter = unsafe { dxgi.GetAdapter() }.map_err(|e| gpu_error("GetAdapter", &e))?;
        // SAFETY: as above.
        let desc = unsafe { adapter.GetDesc() }.unwrap_or_default();
        let description = from_wide(&desc.Description);
        // A "hardware" device on the Microsoft Basic Render Driver is WARP as well (no timeout
        // detection either).
        let software = warp || (desc.VendorId, desc.DeviceId) == BASIC_RENDER_DRIVER;
        // SAFETY: the adapter's parent is the factory that created it.
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }.map_err(|e| gpu_error("IDXGIFactory2", &e))?;

        let vs = internal_shader(cache, FULLSCREEN_VS, VERTEX_TARGET, |b| create_vertex_shader(&device, b))?;
        let blit_ps = internal_shader(cache, BLIT_PS, PIXEL_TARGET, |b| create_pixel_shader(&device, b))?;
        let downsample_ps = internal_shader(cache, DOWNSAMPLE_PS, PIXEL_TARGET, |b| create_pixel_shader(&device, b))?;
        let composite_ps = match internal_shader(cache, COMPOSITE_PS, PIXEL_TARGET, |b| create_pixel_shader(&device, b))
        {
            Ok(ps) => Some(ps),
            Err(GpuError::Failed(e)) => {
                tracing::error!("scene layers are unavailable: {e}");
                None
            }
            Err(lost) => return Err(lost),
        };
        let trace = match TracePipeline::new(cache, &device, &context) {
            Ok(pipeline) => Some(pipeline),
            Err(GpuError::Failed(e)) => {
                tracing::error!("wallpaper widgets are unavailable: {e}");
                None
            }
            Err(lost) => return Err(lost),
        };
        let media_ps = match internal_shader(cache, MEDIA_PS, PIXEL_TARGET, |b| create_pixel_shader(&device, b)) {
            Ok(ps) => Some(ps),
            Err(GpuError::Failed(e)) => {
                tracing::error!("image and video backgrounds are unavailable: {e}");
                None
            }
            Err(lost) => return Err(lost),
        };
        let text = match TextPipeline::new(cache, &device) {
            Ok(pipeline) => Some(pipeline),
            Err(GpuError::Failed(e)) => {
                tracing::error!("lyrics widgets are unavailable: {e}");
                None
            }
            Err(lost) => return Err(lost),
        };
        let gpu = Self {
            text,
            wrap: sampler(&device, D3D11_TEXTURE_ADDRESS_WRAP)?,
            clamp: sampler(&device, D3D11_TEXTURE_ADDRESS_CLAMP)?,
            frame_cb: constant_buffer(&device, std::mem::size_of::<FrameConstants>())?,
            downsample_cb: constant_buffer(&device, std::mem::size_of::<DownsampleConstants>())?,
            layers_cb: constant_buffer(&device, std::mem::size_of::<LayerConstants>())?,
            media_cb: constant_buffer(&device, std::mem::size_of::<MediaConstants>())?,
            media_ps,
            video_support: false,
            video_protected: std::cell::Cell::new(false),
            device,
            context,
            factory,
            adapter: description,
            adapter_id: (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart),
            software,
            vs,
            blit_ps,
            downsample_ps,
            composite_ps,
            trace,
        };
        tracing::info!(adapter = %gpu.adapter, software = gpu.software, "Direct3D 11 device created");
        Ok(gpu)
    }

    /// The reason the device was removed, if it was, with its classification.
    pub(crate) fn removed_reason(&self) -> Option<(String, LossCause)> {
        // SAFETY: plain query on a live device object.
        unsafe { self.device.GetDeviceRemovedReason() }.err().map(|e| (e.to_string(), loss_cause(e.code())))
    }

    /// Whether the hardware adapter of this device is gone (`Some(true)`: a driver update or
    /// reinstallation, which gives the adapter a new id, or the adapter was removed). `None`
    /// for a software device, or when the adapters cannot be listed.
    pub(crate) fn adapter_gone(&self) -> Option<bool> {
        if self.software {
            return None;
        }
        hardware_adapters().ok().map(|ids| !ids.contains(&self.adapter_id))
    }

    fn query(&self, kind: D3D11_QUERY) -> Result<ID3D11Query, GpuError> {
        let desc = D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 };
        let mut query = None;
        // SAFETY: `desc` is fully initialized; `query` receives the result.
        unsafe { self.device.CreateQuery(&raw const desc, Some(&raw mut query)) }
            .map_err(|e| gpu_error("CreateQuery", &e))?;
        query.ok_or_else(|| GpuError::Failed("CreateQuery returned nothing".into()))
    }

    /// Reads the result of a query without flushing or waiting: `None` while the GPU has not
    /// reached it yet.
    fn poll<T: Copy + Default>(&self, query: &ID3D11Query) -> Result<Option<T>, GpuError> {
        let mut data = T::default();
        let size = u32::try_from(std::mem::size_of::<T>()).unwrap_or(0);
        // SAFETY: the vtable function is called directly because the wrapper maps S_FALSE ("not
        // ready") to success. `query` is an ID3D11Query, which starts with the
        // ID3D11Asynchronous interface the function expects (COM single inheritance); `data`
        // is a writable `T` of exactly `size` bytes, the size of the query's result type
        // (BOOL, u64 or D3D11_QUERY_DATA_TIMESTAMP_DISJOINT, see the callers).
        let hr = unsafe {
            (Interface::vtable(&self.context).GetData)(
                Interface::as_raw(&self.context),
                Interface::as_raw(query),
                (&raw mut data).cast(),
                size,
                D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32,
            )
        };
        if hr == S_OK {
            Ok(Some(data))
        } else if hr == S_FALSE {
            Ok(None)
        } else {
            Err(gpu_error("GetData", &windows::core::Error::from_hresult(hr)))
        }
    }

    /// Submits queued commands to the GPU (without waiting).
    pub(crate) fn submit(&self) {
        // SAFETY: context call on the render thread.
        unsafe { self.context.Flush() };
    }

    /// Creates a pixel shader from a built-in source (through the cache).
    pub(crate) fn internal_pixel_shader(
        &self,
        cache: &ShaderCache,
        source: &str,
    ) -> Result<ID3D11PixelShader, GpuError> {
        internal_shader(cache, source, PIXEL_TARGET, |b| create_pixel_shader(&self.device, b))
    }

    /// A dynamic constant buffer of `size` bytes.
    pub(crate) fn constant_buffer(&self, size: usize) -> Result<ID3D11Buffer, GpuError> {
        constant_buffer(&self.device, size)
    }

    /// A shader resource view of a texture (e.g. a duplicated desktop image).
    pub(crate) fn shader_view(&self, texture: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView, GpuError> {
        let mut srv = None;
        // SAFETY: view of a live texture of this device.
        unsafe { self.device.CreateShaderResourceView(texture, None, Some(&raw mut srv)) }
            .map_err(|e| gpu_error("CreateShaderResourceView", &e))?;
        srv.ok_or_else(|| GpuError::Failed("CreateShaderResourceView returned nothing".into()))
    }

    /// Draws the fullscreen triangle with `ps` into `target`, with constants uploaded to `cb`
    /// and linear clamped sampling of `source`.
    pub(crate) fn filter<T: Copy>(
        &self,
        target: &RenderTexture,
        ps: &ID3D11PixelShader,
        cb: &ID3D11Buffer,
        constants: &T,
        source: &ID3D11ShaderResourceView,
    ) -> Result<(), GpuError> {
        self.upload(cb, constants)?;
        let textures = [Some(source.clone()), None, None, None];
        self.draw(&target.rtv, (target.width, target.height), ps, cb, &self.clamp, &textures);
        Ok(())
    }

    /// Creates a pixel shader from bytecode.
    pub(crate) fn pixel_shader(&self, bytecode: &[u8]) -> Result<ID3D11PixelShader, GpuError> {
        create_pixel_shader(&self.device, bytecode)
    }

    fn texture(&self, desc: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D, GpuError> {
        let mut texture = None;
        // SAFETY: `desc` is fully initialized; no initial data.
        unsafe { self.device.CreateTexture2D(desc, None, Some(&raw mut texture)) }
            .map_err(|e| gpu_error("CreateTexture2D", &e))?;
        texture.ok_or_else(|| GpuError::Failed("CreateTexture2D returned nothing".into()))
    }

    fn views(&self, texture: &ID3D11Texture2D) -> Result<(ID3D11RenderTargetView, ID3D11ShaderResourceView), GpuError> {
        let mut rtv = None;
        let mut srv = None;
        // SAFETY: views of a live texture created with both bind flags.
        unsafe {
            self.device
                .CreateRenderTargetView(texture, None, Some(&raw mut rtv))
                .map_err(|e| gpu_error("CreateRenderTargetView", &e))?;
            self.device
                .CreateShaderResourceView(texture, None, Some(&raw mut srv))
                .map_err(|e| gpu_error("CreateShaderResourceView", &e))?;
        }
        match (rtv, srv) {
            (Some(r), Some(s)) => Ok((r, s)),
            _ => Err(GpuError::Failed("view creation returned nothing".into())),
        }
    }

    /// A render texture (`R8G8B8A8_UNORM`).
    pub(crate) fn render_texture(&self, width: u32, height: u32) -> Result<RenderTexture, GpuError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width.max(1),
            Height: height.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let texture = self.texture(&desc)?;
        let (rtv, srv) = self.views(&texture)?;
        Ok(RenderTexture { texture, rtv, srv, width: desc.Width, height: desc.Height })
    }

    /// A ring of staging textures for reading back a `width` x `height` RGBA texture.
    pub(crate) fn readback(&self, width: u32, height: u32) -> Result<Readback, GpuError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let slots = (0..READBACK_SLOTS).map(|_| self.texture(&desc)).collect::<Result<Vec<_>, _>>()?;
        Ok(Readback { seq: vec![0; slots.len()], slots, next_seq: 0, write: 0, width, height })
    }

    /// An immutable-content texture with a full mip chain from RGBA8 pixels.
    pub(crate) fn image_texture(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<ID3D11ShaderResourceView, GpuError> {
        let pitch = width as usize * 4;
        if width == 0 || height == 0 || rgba.len() < pitch * height as usize {
            return Err(GpuError::Failed("texture data does not match its size".into()));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 0,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            // GenerateMips needs the render target binding.
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let texture = self.texture(&desc)?;
        let resource: ID3D11Resource = texture.cast().map_err(|e| gpu_error("ID3D11Resource", &e))?;
        // SAFETY: `rgba` holds `height` rows of `pitch` bytes (checked above) for mip 0.
        unsafe {
            self.context.UpdateSubresource(
                &resource,
                0,
                None,
                rgba.as_ptr().cast(),
                u32::try_from(pitch).unwrap_or(u32::MAX),
                0,
            );
        }
        let mut srv = None;
        // SAFETY: view of a live texture created with the shader resource binding.
        unsafe { self.device.CreateShaderResourceView(&texture, None, Some(&raw mut srv)) }
            .map_err(|e| gpu_error("CreateShaderResourceView", &e))?;
        let srv = srv.ok_or_else(|| GpuError::Failed("CreateShaderResourceView returned nothing".into()))?;
        // SAFETY: the view covers a texture created with GENERATE_MIPS.
        unsafe { self.context.GenerateMips(&srv) };
        Ok(srv)
    }

    /// Creates a swap chain for a window: flip model with a frame latency waitable object and
    /// a maximum latency of one frame, or (if the system refuses flip model for this window) a
    /// bitblt swap chain.
    pub(crate) fn swap_chain(&self, hwnd: HWND, width: u32, height: u32) -> Result<SwapTarget, GpuError> {
        let flip_flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32;
        let mut desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: flip_flags,
        };
        // SAFETY: `hwnd` is a live window of this process (owned by the UI thread, which keeps it
        // alive until we release the swap chain); `desc` is fully initialized.
        let (swap, flip) = match unsafe {
            self.factory.CreateSwapChainForHwnd(&self.device, hwnd, &raw const desc, None, None::<&IDXGIOutput>)
        } {
            Ok(s) => (s, true),
            Err(e) if is_device_lost(e.code()) => return Err(gpu_error("CreateSwapChainForHwnd", &e)),
            Err(e) => {
                tracing::warn!("flip model swap chain refused ({e}); using a bitblt swap chain");
                desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
                desc.BufferCount = 1;
                desc.Flags = 0;
                // SAFETY: as above.
                let s = unsafe {
                    self.factory.CreateSwapChainForHwnd(&self.device, hwnd, &raw const desc, None, None::<&IDXGIOutput>)
                }
                .map_err(|e| gpu_error("CreateSwapChainForHwnd", &e))?;
                (s, false)
            }
        };
        // We never go fullscreen; keep DXGI away from the window's messages.
        let flags = DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES;
        // SAFETY: plain call for a live window.
        if let Err(e) = unsafe { self.factory.MakeWindowAssociation(hwnd, flags) } {
            tracing::debug!("MakeWindowAssociation: {e}");
        }
        let mut waitable = None;
        if flip {
            let swap2: IDXGISwapChain2 = swap.cast().map_err(|e| gpu_error("IDXGISwapChain2", &e))?;
            // SAFETY: the swap chain was created with the waitable flag.
            unsafe { swap2.SetMaximumFrameLatency(1) }.map_err(|e| gpu_error("SetMaximumFrameLatency", &e))?;
            // SAFETY: as above; the returned handle is owned by the caller and closed on drop.
            waitable = OwnedHandle::new(unsafe { swap2.GetFrameLatencyWaitableObject() });
        }
        let rtv = back_buffer_view(&self.device, &swap)?;
        Ok(SwapTarget {
            swap,
            rtv: Some(rtv),
            waitable,
            flags: desc.Flags,
            width: desc.Width,
            height: desc.Height,
            flip,
        })
    }

    fn upload<T: Copy>(&self, buffer: &ID3D11Buffer, value: &T) -> Result<(), GpuError> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: dynamic buffer of this device mapped for writing.
        unsafe { self.context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped)) }
            .map_err(|e| gpu_error("Map (constants)", &e))?;
        if mapped.pData.is_null() {
            // SAFETY: balances the successful Map.
            unsafe { self.context.Unmap(buffer, 0) };
            return Err(GpuError::Failed("Map returned no data".into()));
        }
        // SAFETY: the buffer was created with exactly `size_of::<T>()` bytes (callers pass the
        // matching type); `T` is a `#[repr(C)]` plain-old-data struct.
        unsafe {
            std::ptr::copy_nonoverlapping(
                std::ptr::from_ref(value).cast::<u8>(),
                mapped.pData.cast::<u8>(),
                std::mem::size_of::<T>(),
            );
            self.context.Unmap(buffer, 0);
        }
        Ok(())
    }

    /// Binds a target and draws the fullscreen triangle with `ps`.
    fn draw(
        &self,
        target: &ID3D11RenderTargetView,
        (width, height): (u32, u32),
        ps: &ID3D11PixelShader,
        constants: &ID3D11Buffer,
        sampler: &ID3D11SamplerState,
        textures: &[Option<ID3D11ShaderResourceView>],
    ) {
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: width as f32,
            Height: height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let unbind: [Option<ID3D11ShaderResourceView>; 8] = Default::default();
        // SAFETY: all objects belong to this device and are used on the render thread; the
        // vertex shader generates the triangle from SV_VertexID, so no input layout is needed.
        unsafe {
            let ctx = &self.context;
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None::<&ID3D11DepthStencilView>);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(constants.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(textures));
            ctx.Draw(3, 0);
            // A texture bound as input must not stay bound when it becomes a render target.
            ctx.PSSetShaderResources(0, Some(&unbind));
        }
    }

    /// Draws a package shader.
    pub(crate) fn draw_program(
        &self,
        target: &ID3D11RenderTargetView,
        width: u32,
        height: u32,
        ps: &ID3D11PixelShader,
        textures: &[Option<ID3D11ShaderResourceView>; 4],
        constants: &FrameConstants,
    ) -> Result<(), GpuError> {
        self.upload(&self.frame_cb, constants)?;
        self.draw(target, (width, height), ps, &self.frame_cb, &self.wrap, textures);
        Ok(())
    }

    /// Copies `source` into `target` with bilinear filtering (render scale upscaling).
    pub(crate) fn blit(&self, source: &RenderTexture, target: &ID3D11RenderTargetView, width: u32, height: u32) {
        let textures = [Some(source.srv.clone()), None, None, None];
        self.draw(target, (width, height), &self.blit_ps, &self.frame_cb, &self.clamp, &textures);
    }

    /// Whether scene layers can be drawn ([`Self::composite`]).
    pub(crate) const fn can_composite(&self) -> bool {
        self.composite_ps.is_some()
    }

    /// Draws the layers of a scene over its background frame (`textures[0]`) into `target`.
    pub(crate) fn composite(
        &self,
        target: &ID3D11RenderTargetView,
        width: u32,
        height: u32,
        textures: &CompositeTextures,
        constants: &LayerConstants,
    ) -> Result<(), GpuError> {
        let Some(ps) = self.composite_ps.as_ref() else {
            return Err(GpuError::Failed("scene layers are unavailable".into()));
        };
        self.upload(&self.layers_cb, constants)?;
        self.draw(target, (width, height), ps, &self.layers_cb, &self.clamp, textures);
        Ok(())
    }

    /// Whether image and video backgrounds can be drawn ([`Self::draw_media`]).
    pub(crate) const fn can_draw_media(&self) -> bool {
        self.media_ps.is_some()
    }

    /// Draws an image or video background (`picture`) into `target` ([`MEDIA_PS`]); a tiled
    /// picture is sampled with wrapping texture coordinates.
    pub(crate) fn draw_media(
        &self,
        target: &ID3D11RenderTargetView,
        (width, height): (u32, u32),
        picture: &ID3D11ShaderResourceView,
        constants: &MediaConstants,
    ) -> Result<(), GpuError> {
        let Some(ps) = self.media_ps.as_ref() else {
            return Err(GpuError::Failed("image and video backgrounds are unavailable".into()));
        };
        self.upload(&self.media_cb, constants)?;
        let sampler = if constants.flags[0] > 0.5 { &self.wrap } else { &self.clamp };
        let textures = [Some(picture.clone())];
        self.draw(target, (width, height), ps, &self.media_cb, sampler, &textures);
        Ok(())
    }

    /// A 2D texture of this device.
    pub(crate) fn texture_2d(&self, desc: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D, GpuError> {
        self.texture(desc)
    }

    /// Copies `region` of subresource `subresource` of `source` to the top-left corner of
    /// `dest` (both resources of this device, of the same format), on the GPU.
    pub(crate) fn copy_region(
        &self,
        dest: &ID3D11Resource,
        source: &ID3D11Resource,
        subresource: u32,
        region: &D3D11_BOX,
    ) {
        // SAFETY: both resources belong to this device; the box lies within the source (the
        // caller clamps it to the source's size) and the destination is at least as large.
        unsafe { self.context.CopySubresourceRegion(dest, 0, 0, 0, 0, source, subresource, Some(region)) };
    }

    /// Replaces the pixels of `texture` (mip 0) with `pixels`, `pitch` bytes per row.
    pub(crate) fn update_texture(&self, texture: &ID3D11Texture2D, pixels: &[u8], pitch: usize) {
        let Ok(resource) = texture.cast::<ID3D11Resource>() else { return };
        // SAFETY: the caller checked that `pixels` holds a row of `pitch` bytes for every row of
        // the texture.
        unsafe {
            self.context.UpdateSubresource(
                &resource,
                0,
                None,
                pixels.as_ptr().cast(),
                u32::try_from(pitch).unwrap_or(u32::MAX),
                0,
            );
        }
    }

    /// Lends the device to Media Foundation (hardware video decoding): only with Direct3D video
    /// support, and after the device was made multithread protected (Media Foundation uses its
    /// context from its own threads). Returns whether the device can be lent.
    pub(crate) fn protect_for_video(&self) -> bool {
        if !self.video_support {
            return false;
        }
        if !self.video_protected.get() {
            match self.context.cast::<ID3D11Multithread>() {
                Ok(mt) => {
                    // SAFETY: plain setter on the immediate context's multithread interface; from
                    // now on every context call takes its lock.
                    let _ = unsafe { mt.SetMultithreadProtected(true) };
                    self.video_protected.set(true);
                }
                Err(e) => {
                    tracing::debug!("no multithread protection ({e}); videos are decoded in software");
                    return false;
                }
            }
        }
        true
    }

    /// Box-filters a region of `source` into `target` (the RGB canvas).
    pub(crate) fn downsample(
        &self,
        source: &RenderTexture,
        target: &RenderTexture,
        region: [f32; 4],
    ) -> Result<(), GpuError> {
        let constants = DownsampleConstants::new(region, target.width, target.height);
        self.upload(&self.downsample_cb, &constants)?;
        let textures = [Some(source.srv.clone()), None, None, None];
        self.draw(
            &target.rtv,
            (target.width, target.height),
            &self.downsample_ps,
            &self.downsample_cb,
            &self.clamp,
            &textures,
        );
        Ok(())
    }

    /// Whether widgets can be drawn ([`Self::draw_widgets`]).
    pub(crate) const fn can_draw_widgets(&self) -> bool {
        self.trace.is_some()
    }

    /// The coverage target of widgets (`R8G8_UNORM`: line and glow).
    pub(crate) fn coverage_texture(&self, width: u32, height: u32) -> Result<RenderTexture, GpuError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width.max(1),
            Height: height.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let texture = self.texture(&desc)?;
        let (rtv, srv) = self.views(&texture)?;
        Ok(RenderTexture { texture, rtv, srv, width: desc.Width, height: desc.Height })
    }

    /// A dynamic vertex buffer for `capacity` capsules (one per instance).
    pub(crate) fn instance_buffer(&self, capacity: usize) -> Result<ID3D11Buffer, GpuError> {
        let bytes = capacity.max(1).saturating_mul(std::mem::size_of::<Capsule>());
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: u32::try_from(bytes).map_err(|_| GpuError::Failed("too many widget segments".into()))?,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut buffer = None;
        // SAFETY: `desc` is fully initialized; no initial data.
        unsafe { self.device.CreateBuffer(&raw const desc, None, Some(&raw mut buffer)) }
            .map_err(|e| gpu_error("CreateBuffer (instances)", &e))?;
        buffer.ok_or_else(|| GpuError::Failed("CreateBuffer returned nothing".into()))
    }

    /// Draws widgets over `target` (the finished frame): `capsules` go into `instances` (created
    /// for at least `capsules.len()` capsules), then for every draw the coverage of its
    /// capsules is drawn into `coverage` (at least as large as the draw's area) and blended over
    /// the frame in colour, only inside the draw's bounds.
    pub(crate) fn draw_widgets(
        &self,
        target: &ID3D11RenderTargetView,
        coverage: &RenderTexture,
        instances: &ID3D11Buffer,
        capsules: &[Capsule],
        draws: &[WidgetDraw],
    ) -> Result<(), GpuError> {
        let Some(t) = self.trace.as_ref() else {
            return Err(GpuError::Failed("wallpaper widgets are unavailable".into()));
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: dynamic buffer of this device mapped for writing.
        unsafe { self.context.Map(instances, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped)) }
            .map_err(|e| gpu_error("Map (instances)", &e))?;
        if mapped.pData.is_null() {
            // SAFETY: balances the successful Map.
            unsafe { self.context.Unmap(instances, 0) };
            return Err(GpuError::Failed("Map returned no data".into()));
        }
        // SAFETY: the caller created the buffer for at least `capsules.len()` capsules;
        // `Capsule` is a `#[repr(C)]` struct of floats.
        unsafe {
            std::ptr::copy_nonoverlapping(
                capsules.as_ptr().cast::<u8>(),
                mapped.pData.cast::<u8>(),
                std::mem::size_of_val(capsules),
            );
            self.context.Unmap(instances, 0);
        }
        let viewport = |x: f32, y: f32, w: f32, h: f32| D3D11_VIEWPORT {
            TopLeftX: x,
            TopLeftY: y,
            Width: w.max(1.0),
            Height: h.max(1.0),
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let unbind: [Option<ID3D11ShaderResourceView>; 1] = [None];
        let stride = [std::mem::size_of::<Capsule>() as u32];
        let offset = [0u32];
        let buffers = [Some(instances.clone())];
        let constants = [Some(t.constants.clone())];
        // The states are restored however the loop ends.
        let _restore = RestoreStates(&self.context);
        for d in draws {
            let (Ok(first), Ok(count)) = (u32::try_from(d.capsules.start), u32::try_from(d.capsules.len())) else {
                continue;
            };
            if count == 0 || d.capsules.end > capsules.len() {
                continue;
            }
            self.upload(
                &t.constants,
                &TraceConstants {
                    target: [d.area[2].max(1.0), d.area[3].max(1.0)],
                    glow_radius: d.glow_radius,
                    glow: d.glow,
                    color: d.color,
                    origin: [d.area[0], d.area[1]],
                    _pad: [0.0; 2],
                },
            )?;
            let b = [d.bounds[0].floor(), d.bounds[1].floor(), d.bounds[2].ceil(), d.bounds[3].ceil()];
            // What the widget covers, on the surface and in the coverage target (which starts at
            // the area's origin).
            let rect = |x: f32, y: f32| RECT {
                left: (b[0] - x).max(0.0) as i32,
                top: (b[1] - y).max(0.0) as i32,
                right: (b[2] - x).max(0.0) as i32,
                bottom: (b[3] - y).max(0.0) as i32,
            };
            let on_surface = [rect(0.0, 0.0)];
            let in_coverage = [rect(d.area[0], d.area[1])];
            // SAFETY: all objects belong to this device and are used on the render thread; the
            // coverage target is unbound as a shader input before it becomes a render target
            // again, and the buffer and rectangle arrays outlive the calls.
            unsafe {
                let ctx = &self.context;
                // Only the part the widget covers is cleared, drawn and read.
                match t.context1.as_ref() {
                    Some(ctx1) => ctx1.ClearView(&coverage.rtv, &[0.0; 4], Some(&in_coverage)),
                    None => ctx.ClearRenderTargetView(&coverage.rtv, &[0.0; 4]),
                }
                ctx.OMSetRenderTargets(Some(&[Some(coverage.rtv.clone())]), None::<&ID3D11DepthStencilView>);
                ctx.OMSetBlendState(&t.max_blend, None, u32::MAX);
                ctx.RSSetState(&t.raster);
                ctx.RSSetViewports(Some(&[viewport(0.0, 0.0, d.area[2], d.area[3])]));
                ctx.RSSetScissorRects(Some(&in_coverage));
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                ctx.IASetInputLayout(&t.layout);
                ctx.IASetVertexBuffers(0, 1, Some(buffers.as_ptr()), Some(stride.as_ptr()), Some(offset.as_ptr()));
                ctx.VSSetShader(&t.vs, None);
                ctx.VSSetConstantBuffers(0, Some(&constants));
                ctx.PSSetShader(&t.ps, None);
                ctx.PSSetConstantBuffers(0, Some(&constants));
                ctx.DrawInstanced(4, count, 0, first);

                ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None::<&ID3D11DepthStencilView>);
                ctx.OMSetBlendState(&t.over_blend, None, u32::MAX);
                ctx.RSSetViewports(Some(&[viewport(b[0], b[1], b[2] - b[0], b[3] - b[1])]));
                ctx.RSSetScissorRects(Some(&on_surface));
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                ctx.IASetInputLayout(None);
                ctx.VSSetShader(&self.vs, None);
                ctx.PSSetShader(&t.composite_ps, None);
                ctx.PSSetShaderResources(0, Some(&[Some(coverage.srv.clone())]));
                ctx.Draw(3, 0);
                ctx.PSSetShaderResources(0, Some(&unbind));
            }
        }
        Ok(())
    }

    /// Whether the pictures of lyrics widgets can be drawn ([`Self::draw_text`]).
    pub(crate) const fn can_draw_text(&self) -> bool {
        self.text.is_some()
    }

    /// An immutable texture with the picture of a lyrics widget's text (premultiplied RGBA8,
    /// `width` × `height`).
    pub(crate) fn text_texture(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<ID3D11ShaderResourceView, GpuError> {
        let pitch = width as usize * 4;
        if width == 0 || height == 0 || rgba.len() < pitch * height as usize {
            return Err(GpuError::Failed("texture data does not match its size".into()));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: rgba.as_ptr().cast(),
            SysMemPitch: u32::try_from(pitch).unwrap_or(u32::MAX),
            SysMemSlicePitch: 0,
        };
        let mut texture = None;
        // SAFETY: `desc` is fully initialized; `data` points to `height` rows of `pitch` bytes
        // (checked above) that outlive the call; `texture` receives the result.
        unsafe { self.device.CreateTexture2D(&raw const desc, Some(&raw const data), Some(&raw mut texture)) }
            .map_err(|e| gpu_error("CreateTexture2D (text)", &e))?;
        let texture = texture.ok_or_else(|| GpuError::Failed("CreateTexture2D returned nothing".into()))?;
        self.shader_view(&texture)
    }

    /// Draws the picture of a lyrics widget's text over `target` at `rect` (`[x, y, width,
    /// height]` in pixels, the picture's own size, so it is sampled one to one).
    pub(crate) fn draw_text(
        &self,
        target: &ID3D11RenderTargetView,
        picture: &ID3D11ShaderResourceView,
        rect: [f32; 4],
    ) -> Result<(), GpuError> {
        let Some(t) = self.text.as_ref() else {
            return Err(GpuError::Failed("lyrics widgets are unavailable".into()));
        };
        let viewport = D3D11_VIEWPORT {
            TopLeftX: rect[0],
            TopLeftY: rect[1],
            Width: rect[2].max(1.0),
            Height: rect[3].max(1.0),
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        // The blend state and the shader input are restored however this ends.
        let _restore = RestoreStates(&self.context);
        // SAFETY: all objects belong to this device and are used on the render thread; the
        // vertex shader generates the triangle from SV_VertexID, so no input layout is needed.
        unsafe {
            let ctx = &self.context;
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None::<&ID3D11DepthStencilView>);
            ctx.OMSetBlendState(&t.over_blend, None, u32::MAX);
            ctx.RSSetState(None);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&t.ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.clamp.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(picture.clone())]));
            ctx.Draw(3, 0);
        }
        Ok(())
    }

    /// Draws the picture of a lyrics widget's text turned and moved (a word that broke off):
    /// `transform` maps the pixels of `area` (`[x, y, width, height]`, the area the moved
    /// picture covers) back to the picture's texture coordinates, at `opacity` (see
    /// [`crate::lyrics::moved_picture`]).
    pub(crate) fn draw_text_moved(
        &self,
        target: &ID3D11RenderTargetView,
        picture: &ID3D11ShaderResourceView,
        transform: [[f32; 3]; 2],
        area: [f32; 4],
        opacity: f32,
    ) -> Result<(), GpuError> {
        let Some(t) = self.text.as_ref() else {
            return Err(GpuError::Failed("lyrics widgets are unavailable".into()));
        };
        if opacity <= 0.0 || area[2] < 1.0 || area[3] < 1.0 {
            return Ok(());
        }
        self.upload(&t.moved_cb, &TextMovedConstants::new(transform, opacity))?;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: area[0],
            TopLeftY: area[1],
            Width: area[2],
            Height: area[3],
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        // The blend state and the shader input are restored however this ends.
        let _restore = RestoreStates(&self.context);
        // SAFETY: all objects belong to this device and are used on the render thread; the
        // vertex shader generates the triangle from SV_VertexID, so no input layout is needed.
        unsafe {
            let ctx = &self.context;
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None::<&ID3D11DepthStencilView>);
            ctx.OMSetBlendState(&t.over_blend, None, u32::MAX);
            ctx.RSSetState(None);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&t.moved_ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(t.moved_cb.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.clamp.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(picture.clone())]));
            ctx.Draw(3, 0);
        }
        Ok(())
    }

    /// Fills a target with a colour.
    pub(crate) fn clear(&self, target: &ID3D11RenderTargetView, color: [f32; 4]) {
        // SAFETY: clearing a view of this device.
        unsafe { self.context.ClearRenderTargetView(target, &color) };
    }

    /// Unbinds everything and submits pending work (before releasing swap chains).
    pub(crate) fn flush(&self) {
        // SAFETY: context calls on the render thread.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

/// One timestamp measurement: a disjoint query around two timestamps.
#[derive(Debug)]
struct TimerSet {
    disjoint: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
}

/// Number of measurements in flight per timer (results arrive one to three frames later).
const TIMER_SETS: usize = 4;

/// Measures the GPU time of a consumer's frames with timestamp queries, without ever waiting:
/// results are collected a few frames later; a frame is not measured while every query set is
/// still in flight. The time includes whatever the GPU did for other applications between the
/// two timestamps.
#[derive(Debug)]
pub(crate) struct GpuTimer {
    sets: Vec<TimerSet>,
    in_flight: VecDeque<usize>,
    free: Vec<usize>,
}

impl GpuTimer {
    pub(crate) fn new(gpu: &Gpu) -> Result<Self, GpuError> {
        let sets = (0..TIMER_SETS)
            .map(|_| {
                Ok(TimerSet {
                    disjoint: gpu.query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
                    start: gpu.query(D3D11_QUERY_TIMESTAMP)?,
                    end: gpu.query(D3D11_QUERY_TIMESTAMP)?,
                })
            })
            .collect::<Result<Vec<_>, GpuError>>()?;
        Ok(Self { sets, in_flight: VecDeque::new(), free: (0..TIMER_SETS).rev().collect() })
    }

    /// Starts a measurement; pass the result to [`Self::end`] after the frame's commands.
    pub(crate) fn begin(&mut self, gpu: &Gpu) -> Option<usize> {
        let i = self.free.pop()?;
        let set = &self.sets[i];
        // SAFETY: queries of this device, used on the render thread.
        unsafe {
            gpu.context.Begin(&*set.disjoint);
            gpu.context.End(&*set.start);
        }
        Some(i)
    }

    /// Ends the measurement started by [`Self::begin`].
    pub(crate) fn end(&mut self, gpu: &Gpu, i: usize) {
        let Some(set) = self.sets.get(i) else { return };
        // SAFETY: as in `begin`.
        unsafe {
            gpu.context.End(&*set.end);
            gpu.context.End(&*set.disjoint);
        }
        self.in_flight.push_back(i);
    }

    /// Whether measurements are still in flight.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> bool {
        !self.in_flight.is_empty()
    }

    /// Hands every finished measurement (milliseconds, oldest first) to `record`.
    pub(crate) fn collect(&mut self, gpu: &Gpu, mut record: impl FnMut(f64)) -> Result<(), GpuError> {
        while let Some(&i) = self.in_flight.front() {
            let set = &self.sets[i];
            let Some(disjoint) = gpu.poll::<D3D11_QUERY_DATA_TIMESTAMP_DISJOINT>(&set.disjoint)? else { break };
            // The timestamps are done when the disjoint query (ended after them) is.
            let start = gpu.poll::<u64>(&set.start)?;
            let end = gpu.poll::<u64>(&set.end)?;
            self.in_flight.pop_front();
            self.free.push(i);
            if let (Some(start), Some(end)) = (start, end)
                && !disjoint.Disjoint.as_bool()
                && disjoint.Frequency > 0
                && end >= start
            {
                record((end - start) as f64 * 1000.0 / disjoint.Frequency as f64);
            }
        }
        Ok(())
    }
}

/// A probe frame of a new program on probation (see [`crate::gpu_guard`]): its commands are
/// followed by an event query that tells when the GPU finished them.
#[derive(Debug)]
pub(crate) struct Probe {
    timer: TimerSet,
    done: ID3D11Query,
}

impl Gpu {
    /// Renders one frame of `ps` into `target` (a tiny probe target), measured, and submits it.
    pub(crate) fn start_probe(
        &self,
        target: &RenderTexture,
        ps: &ID3D11PixelShader,
        textures: &[Option<ID3D11ShaderResourceView>; 4],
        constants: &FrameConstants,
    ) -> Result<Probe, GpuError> {
        let timer = TimerSet {
            disjoint: self.query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            start: self.query(D3D11_QUERY_TIMESTAMP)?,
            end: self.query(D3D11_QUERY_TIMESTAMP)?,
        };
        let done = self.query(D3D11_QUERY_EVENT)?;
        // SAFETY: queries of this device, used on the render thread.
        unsafe {
            self.context.Begin(&*timer.disjoint);
            self.context.End(&*timer.start);
        }
        self.draw_program(&target.rtv, target.width, target.height, ps, textures, constants)?;
        // SAFETY: as above.
        unsafe {
            self.context.End(&*timer.end);
            self.context.End(&*timer.disjoint);
            self.context.End(&*done);
            // Make sure the probe reaches the GPU now, not with the next frame.
            self.context.Flush();
        }
        Ok(Probe { timer, done })
    }

    /// Whether the probe finished (`None` = not yet) and how much GPU time it took (`None`
    /// inside when the GPU could not time it).
    pub(crate) fn poll_probe(&self, probe: &Probe) -> Result<Option<Option<Duration>>, GpuError> {
        let Some(done) = self.poll::<windows::core::BOOL>(&probe.done)? else { return Ok(None) };
        if !done.as_bool() {
            return Ok(None);
        }
        let disjoint = self.poll::<D3D11_QUERY_DATA_TIMESTAMP_DISJOINT>(&probe.timer.disjoint)?;
        let start = self.poll::<u64>(&probe.timer.start)?;
        let end = self.poll::<u64>(&probe.timer.end)?;
        let time = match (disjoint, start, end) {
            (Some(d), Some(s), Some(e)) if !d.Disjoint.as_bool() && d.Frequency > 0 && e >= s => {
                Some(Duration::from_secs_f64((e - s) as f64 / d.Frequency as f64))
            }
            _ => None,
        };
        Ok(Some(time))
    }
}

fn create_pixel_shader(device: &ID3D11Device, bytecode: &[u8]) -> Result<ID3D11PixelShader, GpuError> {
    let mut ps = None;
    // SAFETY: the runtime validates the bytecode; `ps` receives the result.
    unsafe { device.CreatePixelShader(bytecode, None, Some(&raw mut ps)) }
        .map_err(|e| gpu_error("CreatePixelShader", &e))?;
    ps.ok_or_else(|| GpuError::Failed("CreatePixelShader returned nothing".into()))
}

/// How long a surface may wait for its swap chain before the swap chain is recreated.
pub(crate) const STALLED_SWAP_CHAIN: Duration = Duration::from_secs(3);

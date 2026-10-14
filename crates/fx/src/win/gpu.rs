//! Direct3D 11 objects used by the render thread: the device, render textures, swap chains and
//! the fullscreen-triangle draw calls. Everything here lives on the render thread.

use std::time::Duration;

use windows::Win32::Foundation::{HMODULE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_FLAG,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FLOAT32_MAX, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE_ADDRESS_MODE, D3D11_TEXTURE_ADDRESS_WRAP,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
    D3D11CreateDevice, ID3D11Buffer, ID3D11DepthStencilView, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11Resource, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_UNKNOWN,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_WAS_STILL_DRAWING, DXGI_MWA_NO_ALT_ENTER,
    DXGI_MWA_NO_WINDOW_CHANGES, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_DISCARD, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIDevice1, IDXGIFactory2, IDXGIOutput,
    IDXGISwapChain1, IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::{HRESULT, Interface};

use super::compile::{CompileError, ShaderCache};
use super::util::{OwnedHandle, from_wide};
use crate::canvas::CpuImage;
use crate::shader::{
    BLIT_PS, DOWNSAMPLE_PS, DownsampleConstants, FULLSCREEN_VS, FrameConstants, PIXEL_TARGET, VERTEX_TARGET,
};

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
    code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET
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
    /// WARP (software) is used.
    pub(crate) software: bool,
    vs: ID3D11VertexShader,
    blit_ps: ID3D11PixelShader,
    downsample_ps: ID3D11PixelShader,
    wrap: ID3D11SamplerState,
    clamp: ID3D11SamplerState,
    frame_cb: ID3D11Buffer,
    downsample_cb: ID3D11Buffer,
}

fn create_device(driver: D3D_DRIVER_TYPE) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut device = None;
    let mut context = None;
    let mut level = D3D_FEATURE_LEVEL::default();
    // SAFETY: valid feature level array and out pointers that outlive the call.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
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
        cache.compile(source, target, None).map_err(|e| match e {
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
        let (device, context, software) = match create_device(D3D_DRIVER_TYPE_HARDWARE) {
            Ok((d, c)) => (d, c, false),
            Err(hw) => {
                tracing::warn!("no hardware Direct3D 11 device ({hw}); using the WARP software rasterizer");
                let (d, c) =
                    create_device(D3D_DRIVER_TYPE_WARP).map_err(|e| gpu_error("D3D11CreateDevice (WARP)", &e))?;
                (d, c, true)
            }
        };
        let dxgi: IDXGIDevice = device.cast().map_err(|e| gpu_error("IDXGIDevice", &e))?;
        // Bounds queued frames of bitblt swap chains (flip swap chains use their own setting).
        if let Ok(d1) = dxgi.cast::<IDXGIDevice1>() {
            // SAFETY: plain setter on a live device.
            let _ = unsafe { d1.SetMaximumFrameLatency(1) };
        }
        // SAFETY: plain getters on a live device.
        let adapter = unsafe { dxgi.GetAdapter() }.map_err(|e| gpu_error("GetAdapter", &e))?;
        // SAFETY: as above.
        let description = unsafe { adapter.GetDesc() }.map(|d| from_wide(&d.Description)).unwrap_or_default();
        // SAFETY: the adapter's parent is the factory that created it.
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }.map_err(|e| gpu_error("IDXGIFactory2", &e))?;

        let vs = internal_shader(cache, FULLSCREEN_VS, VERTEX_TARGET, |b| create_vertex_shader(&device, b))?;
        let blit_ps = internal_shader(cache, BLIT_PS, PIXEL_TARGET, |b| create_pixel_shader(&device, b))?;
        let downsample_ps = internal_shader(cache, DOWNSAMPLE_PS, PIXEL_TARGET, |b| create_pixel_shader(&device, b))?;
        let gpu = Self {
            wrap: sampler(&device, D3D11_TEXTURE_ADDRESS_WRAP)?,
            clamp: sampler(&device, D3D11_TEXTURE_ADDRESS_CLAMP)?,
            frame_cb: constant_buffer(&device, std::mem::size_of::<FrameConstants>())?,
            downsample_cb: constant_buffer(&device, std::mem::size_of::<DownsampleConstants>())?,
            device,
            context,
            factory,
            adapter: description,
            software,
            vs,
            blit_ps,
            downsample_ps,
        };
        tracing::info!(adapter = %gpu.adapter, software = gpu.software, "Direct3D 11 device created");
        Ok(gpu)
    }

    /// The reason the device was removed, if it was.
    pub(crate) fn removed_reason(&self) -> Option<String> {
        // SAFETY: plain query on a live device object.
        unsafe { self.device.GetDeviceRemovedReason() }.err().map(|e| e.to_string())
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
        let unbind: [Option<ID3D11ShaderResourceView>; 4] = Default::default();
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

fn create_pixel_shader(device: &ID3D11Device, bytecode: &[u8]) -> Result<ID3D11PixelShader, GpuError> {
    let mut ps = None;
    // SAFETY: the runtime validates the bytecode; `ps` receives the result.
    unsafe { device.CreatePixelShader(bytecode, None, Some(&raw mut ps)) }
        .map_err(|e| gpu_error("CreatePixelShader", &e))?;
    ps.ok_or_else(|| GpuError::Failed("CreatePixelShader returned nothing".into()))
}

/// How long a surface may wait for its swap chain before the swap chain is recreated.
pub(crate) const STALLED_SWAP_CHAIN: Duration = Duration::from_secs(3);

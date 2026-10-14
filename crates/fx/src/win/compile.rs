//! Shader compilation with `D3DCompile` and the bytecode cache, texture decoding with WIC, and
//! the worker thread that prepares programs off the render thread (compiling a large shader can
//! take a noticeable fraction of a second; decoding a 4K PNG too).
//!
//! The cache lives in `<data dir>/cache/shaders/<fnv1a64>.cso`; the key covers the assembled
//! source, the target profile, the entry point, the compiler flags and the cache format
//! version, so every edit of a package (and every preamble change) gets a new entry. Entries are
//! written atomically (temporary file + rename) and pruned to the newest ones.

use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::{ID3DBlob, ID3DInclude};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, PCSTR};

use super::render::{RenderCommand, RenderSender};
use super::util::ComGuard;
use crate::package::files::{MAX_TEXTURE_SIZE, read_limited};
use crate::package::{PackageKind, Program};
use crate::shader::{
    AssembledSource, CacheEntry, ENTRY_POINT, PIXEL_TARGET, PREAMBLE_SOURCE_NAME, cache_file_name, cache_key,
    files_to_prune, rewrite_compile_errors,
};

/// Compiler flags for every shader.
pub(crate) const COMPILE_FLAGS: u32 = D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_ENABLE_STRICTNESS;
/// Cache size limits (hot reload creates an entry per saved edit).
const CACHE_MAX_FILES: usize = 256;
const CACHE_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Largest accepted cache file (shader bytecode is a few KiB).
const MAX_BYTECODE: u64 = 4 * 1024 * 1024;
/// Largest texture edge (keeps a texture below 64 MiB plus mips).
pub(crate) const MAX_TEXTURE_EDGE: u32 = 4096;

/// Why a shader cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CompileError {
    /// The compiler rejected the source (message mapped to the author's file).
    Shader(String),
    /// Anything else (I/O, API failure).
    Other(String),
}

impl CompileError {
    pub(crate) fn message(&self) -> &str {
        match self {
            Self::Shader(m) | Self::Other(m) => m,
        }
    }
}

/// Compiled bytecode and where it came from.
#[derive(Debug, Clone)]
pub(crate) struct Compiled {
    pub(crate) bytecode: Vec<u8>,
    /// The cache file the bytecode was read from (`None` if freshly compiled).
    pub(crate) from_cache: Option<PathBuf>,
}

/// The bytecode cache.
#[derive(Debug, Clone)]
pub(crate) struct ShaderCache {
    dir: PathBuf,
}

impl Default for ShaderCache {
    fn default() -> Self {
        Self { dir: tessera_config::paths::data_dir().join("cache").join("shaders") }
    }
}

fn blob_bytes(blob: &ID3DBlob) -> Vec<u8> {
    // SAFETY: a blob owns `GetBufferSize` bytes at `GetBufferPointer` while it is alive.
    unsafe {
        let ptr = blob.GetBufferPointer().cast::<u8>();
        let len = blob.GetBufferSize();
        if ptr.is_null() || len == 0 { Vec::new() } else { std::slice::from_raw_parts(ptr, len).to_vec() }
    }
}

fn blob_text(blob: &ID3DBlob) -> String {
    let bytes = blob_bytes(blob);
    String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_owned()
}

impl ShaderCache {
    /// Compiles `source` for `target` (`ps_5_0`, `vs_5_0`) with entry point `main`, using the
    /// cache. `assembled` maps error positions back to the author's file.
    pub(crate) fn compile(
        &self,
        source: &str,
        target: &str,
        assembled: Option<&AssembledSource>,
    ) -> Result<Compiled, CompileError> {
        let key = cache_key(source, target, ENTRY_POINT, COMPILE_FLAGS);
        let path = self.dir.join(cache_file_name(key));
        if let Ok(bytes) = read_limited(&path, MAX_BYTECODE)
            && !bytes.is_empty()
        {
            return Ok(Compiled { bytecode: bytes, from_cache: Some(path) });
        }
        let bytecode = d3d_compile(source, target, assembled)?;
        self.store(&path, &bytecode);
        Ok(Compiled { bytecode, from_cache: None })
    }

    /// Removes a cache entry that turned out to be unusable.
    pub(crate) fn invalidate(path: &Path) {
        if let Err(e) = std::fs::remove_file(path) {
            tracing::debug!(path = %path.display(), "cannot remove cache entry: {e}");
        }
    }

    fn store(&self, path: &Path, bytecode: &[u8]) {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            let tmp = path.with_extension(format!("tmp{}", std::process::id()));
            std::fs::write(&tmp, bytecode)?;
            std::fs::rename(&tmp, path).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
        };
        if let Err(e) = write() {
            tracing::debug!(path = %path.display(), "cannot write the shader cache: {e}");
            return;
        }
        self.prune();
    }

    fn prune(&self) {
        let Ok(read) = std::fs::read_dir(&self.dir) else { return };
        let entries: Vec<CacheEntry> = read
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "cso"))
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                Some(CacheEntry { path: e.path(), modified: meta.modified().ok()?, size: meta.len() })
            })
            .collect();
        for path in files_to_prune(entries, CACHE_MAX_FILES, CACHE_MAX_BYTES) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Calls `D3DCompile`. No include handler is passed, so `#include` is rejected (a package is a
/// single shader file).
fn d3d_compile(source: &str, target: &str, assembled: Option<&AssembledSource>) -> Result<Vec<u8>, CompileError> {
    let name = CString::new(PREAMBLE_SOURCE_NAME).map_err(|e| CompileError::Other(e.to_string()))?;
    let entry = CString::new(ENTRY_POINT).map_err(|e| CompileError::Other(e.to_string()))?;
    let target_c = CString::new(target).map_err(|e| CompileError::Other(e.to_string()))?;
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: `source` is valid for `source.len()` bytes; the C strings outlive the call; the
    // out pointers receive owned blobs.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR(name.as_ptr().cast()),
            None,
            None::<&ID3DInclude>,
            PCSTR(entry.as_ptr().cast()),
            PCSTR(target_c.as_ptr().cast()),
            COMPILE_FLAGS,
            0,
            &raw mut code,
            Some(&raw mut errors),
        )
    };
    let messages = errors.as_ref().map(blob_text).unwrap_or_default();
    let rewrite = |raw: &str| match assembled {
        Some(a) => rewrite_compile_errors(raw, a),
        None => raw.trim().to_owned(),
    };
    match (result, code) {
        (Ok(()), Some(code)) => {
            if !messages.trim().is_empty() {
                tracing::debug!("shader compiler warnings:\n{}", rewrite(&messages));
            }
            let bytes = blob_bytes(&code);
            if bytes.is_empty() {
                Err(CompileError::Other("D3DCompile produced no bytecode".into()))
            } else {
                Ok(bytes)
            }
        }
        (Ok(()), None) => Err(CompileError::Other("D3DCompile produced no bytecode".into())),
        (Err(e), _) if messages.trim().is_empty() => Err(CompileError::Other(format!("D3DCompile failed: {e}"))),
        (Err(_), _) => Err(CompileError::Shader(rewrite(&messages))),
    }
}

/// An RGBA8 image.
#[derive(Debug, Clone)]
pub(crate) struct DecodedImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// Decodes a PNG or JPEG into RGBA8 (straight alpha; values are used as stored, i.e. sRGB
/// encoded, like the swap chain).
fn decode_image(factory: &IWICImagingFactory, path: &Path) -> Result<DecodedImage, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > MAX_TEXTURE_SIZE {
        return Err(format!("{} is larger than {} MiB", path.display(), MAX_TEXTURE_SIZE / (1024 * 1024)));
    }
    let wide = HSTRING::from(path);
    let fail = |what: &str, e: windows::core::Error| format!("{}: {what}: {e}", path.display());
    // SAFETY: WIC calls on a factory created on this (MTA) thread; out pointers outlive the
    // calls; `buf` is exactly `stride * height` bytes.
    unsafe {
        let decoder = factory
            .CreateDecoderFromFilename(&wide, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| fail("cannot decode", e))?;
        let frame = decoder.GetFrame(0).map_err(|e| fail("no image frame", e))?;
        let (mut width, mut height) = (0u32, 0u32);
        frame.GetSize(&raw mut width, &raw mut height).map_err(|e| fail("GetSize", e))?;
        if width == 0 || height == 0 || width > MAX_TEXTURE_EDGE || height > MAX_TEXTURE_EDGE {
            return Err(format!(
                "{}: {width}x{height} is outside 1..={MAX_TEXTURE_EDGE} pixels per side",
                path.display()
            ));
        }
        let converter = factory.CreateFormatConverter().map_err(|e| fail("CreateFormatConverter", e))?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| fail("cannot convert to RGBA", e))?;
        let stride = width * 4;
        let mut rgba = vec![0u8; stride as usize * height as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut rgba).map_err(|e| fail("CopyPixels", e))?;
        Ok(DecodedImage { width, height, rgba })
    }
}

/// A program to prepare.
#[derive(Debug, Clone)]
pub(crate) struct PrepareJob {
    pub(crate) program: Arc<Program>,
    /// Ignore the cache (its entry was rejected by the runtime).
    pub(crate) skip_cache: bool,
}

/// A prepared program, ready for GPU object creation.
#[derive(Debug)]
pub(crate) struct PreparedProgram {
    pub(crate) bytecode: Vec<u8>,
    pub(crate) from_cache: Option<PathBuf>,
    /// Decoded textures by slot.
    pub(crate) textures: Vec<(u32, DecodedImage)>,
}

/// The result of a job.
#[derive(Debug)]
pub(crate) struct Prepared {
    pub(crate) kind: PackageKind,
    pub(crate) name: String,
    pub(crate) hash: u64,
    pub(crate) result: Result<PreparedProgram, String>,
}

fn prepare(job: &PrepareJob, cache: &ShaderCache, wic: Option<&IWICImagingFactory>) -> Result<PreparedProgram, String> {
    let program = &job.program;
    let source = program.source.as_ref().map_err(Clone::clone)?;
    let compiled = if job.skip_cache {
        d3d_compile(&source.text, PIXEL_TARGET, Some(source)).map(|b| {
            let key = cache_key(&source.text, PIXEL_TARGET, ENTRY_POINT, COMPILE_FLAGS);
            cache.store(&cache.dir.join(cache_file_name(key)), &b);
            Compiled { bytecode: b, from_cache: None }
        })
    } else {
        cache.compile(&source.text, PIXEL_TARGET, Some(source))
    }
    .map_err(|e| e.message().to_owned())?;
    let mut textures = Vec::with_capacity(program.textures.len());
    for t in &program.textures {
        let wic = wic.ok_or("the Windows Imaging Component is not available")?;
        textures.push((t.slot, decode_image(wic, &t.path).map_err(|e| format!("textures.t{}: {e}", t.slot))?));
    }
    Ok(PreparedProgram { bytecode: compiled.bytecode, from_cache: compiled.from_cache, textures })
}

/// Starts the worker; it ends when the returned sender is dropped.
pub(crate) fn spawn_worker(render: RenderSender) -> std::io::Result<(Sender<PrepareJob>, JoinHandle<()>)> {
    let (tx, rx) = crossbeam_channel::unbounded::<PrepareJob>();
    let handle = std::thread::Builder::new().name("fx-shaders".into()).spawn(move || worker(&rx, &render))?;
    Ok((tx, handle))
}

fn worker(rx: &Receiver<PrepareJob>, render: &RenderSender) {
    let _com = ComGuard::mta().inspect_err(|e| tracing::warn!("textures are unavailable: {e}")).ok();
    // SAFETY: creating the in-process WIC factory on this MTA thread.
    let wic: Option<IWICImagingFactory> =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .inspect_err(|e| tracing::warn!("cannot create the WIC factory (textures unavailable): {e}"))
            .ok();
    let cache = ShaderCache::default();
    while let Ok(first) = rx.recv() {
        // Hot reload can queue several versions of the same package; only the newest matters.
        let mut jobs = vec![first];
        jobs.extend(rx.try_iter());
        let mut latest: Vec<PrepareJob> = Vec::with_capacity(jobs.len());
        for job in jobs {
            let same = |j: &PrepareJob| j.program.kind == job.program.kind && j.program.name == job.program.name;
            match latest.iter_mut().find(|j| same(j)) {
                Some(slot) => *slot = job,
                None => latest.push(job),
            }
        }
        for job in latest {
            let started = std::time::Instant::now();
            let result = prepare(&job, &cache, wic.as_ref());
            tracing::debug!(name = %job.program.name, ok = result.is_ok(), elapsed = ?started.elapsed(), "program prepared");
            let prepared =
                Prepared { kind: job.program.kind, name: job.program.name.clone(), hash: job.program.hash, result };
            if !render.send(RenderCommand::Prepared(Box::new(prepared))) {
                return;
            }
        }
    }
}

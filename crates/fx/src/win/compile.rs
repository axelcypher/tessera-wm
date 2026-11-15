//! Shader compilation with `D3DCompile` and the bytecode cache, texture decoding with WIC, and
//! the worker thread that prepares programs off the render thread (compiling a large shader can
//! take a noticeable fraction of a second; decoding a 4K PNG too).
//!
//! The cache lives in `<data dir>/cache/shaders/<fnv1a64>.cso`; the key covers the assembled
//! source, the target profile, the entry point, the compiler flags and the cache format
//! version, so every edit of a package (and every preamble change) gets a new entry. Entries are
//! written atomically (temporary file + rename) and pruned to the newest ones.
//!
//! Shaders of user and machine packages are compiled in a child process (`tessera-fx
//! --compile-shader <target>`, source on stdin, result on stdout) inside a job object that
//! limits its memory to [`ISOLATED_MEMORY`] and is terminated after [`ISOLATED_TIME`]: an
//! `[unroll]` over tens of thousands of iterations can keep the compiler busy for minutes and
//! gigabytes, which must neither block the worker for long nor grow the service. Built-in
//! shaders (known, small) compile in-process. Failures are remembered per source
//! ([`FailureCache`]), so a version that ran into the limits is not compiled again.

use std::ffi::CString;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::{GENERIC_READ, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::{ID3DBlob, ID3DInclude};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, WaitForSingleObject};
use windows::core::{HSTRING, PCSTR, PCWSTR};

use super::render::{RenderCommand, RenderSender};
use super::util::{ComGuard, OwnedHandle};
use crate::cli::COMPILE_FLAG;
use crate::layers::premultiply;
use crate::package::files::{MAX_SHADER_SIZE, MAX_TEXTURE_SIZE, read_limited};
use crate::package::{Origin, PackageKind, Program};
use crate::plan::ImageKey;
use crate::shader::{
    AssembledSource, CacheEntry, ENTRY_POINT, FailureCache, PIXEL_TARGET, PREAMBLE_SOURCE_NAME, cache_file_name,
    cache_key, files_to_prune, rewrite_compile_errors,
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
/// Largest edge of a scene layer image (a span over several 4K monitors fits).
pub(crate) const MAX_LAYER_EDGE: u32 = 8192;
/// Largest scene layer image file.
const MAX_LAYER_FILE: u64 = 128 * 1024 * 1024;
/// An isolated compilation is stopped after this long.
pub(crate) const ISOLATED_TIME: Duration = Duration::from_secs(30);
/// Memory limit of the compiler process.
pub(crate) const ISOLATED_MEMORY: usize = 1 << 30;
/// Largest accepted source (the package limit plus the generated preamble).
const MAX_COMPILE_INPUT: u64 = MAX_SHADER_SIZE + 64 * 1024;
/// Largest accepted output of the compiler process (bytecode or messages).
const MAX_COMPILE_OUTPUT: u64 = 16 * 1024 * 1024;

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
    /// A cache in `dir` (tests keep the user's cache untouched).
    #[cfg(test)]
    pub(crate) const fn in_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Compiles `source` for `target` (`ps_5_0`, `vs_5_0`) with entry point `main`, using the
    /// cache. `assembled` maps error positions back to the author's file; `isolated` compiles
    /// in a child process with a time and memory limit.
    pub(crate) fn compile(
        &self,
        source: &str,
        target: &str,
        assembled: Option<&AssembledSource>,
        isolated: bool,
    ) -> Result<Compiled, CompileError> {
        let key = cache_key(source, target, ENTRY_POINT, COMPILE_FLAGS);
        let path = self.dir.join(cache_file_name(key));
        if let Ok(bytes) = read_limited(&path, MAX_BYTECODE)
            && !bytes.is_empty()
        {
            return Ok(Compiled { bytecode: bytes, from_cache: Some(path) });
        }
        let bytecode = compile_with(source, target, assembled, isolated)?;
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

fn compile_with(
    source: &str,
    target: &str,
    assembled: Option<&AssembledSource>,
    isolated: bool,
) -> Result<Vec<u8>, CompileError> {
    if !isolated {
        return d3d_compile(source, target, assembled);
    }
    match compile_isolated(source, target, assembled) {
        Err(Isolation::Unavailable(e)) => {
            tracing::warn!("cannot compile in a separate process ({e}); compiling without limits");
            d3d_compile(source, target, assembled)
        }
        Err(Isolation::Failed(e)) => Err(e),
        Ok(bytecode) => Ok(bytecode),
    }
}

/// Why an isolated compilation did not produce bytecode.
enum Isolation {
    /// The child process could not be used (fall back to compiling in-process).
    Unavailable(String),
    /// The compiler rejected the source, ran out of time or memory.
    Failed(CompileError),
}

/// A job object that kills its processes when closed (and limits their memory).
struct Job(OwnedHandle);

impl Job {
    fn new(memory: usize) -> Result<Self, String> {
        // SAFETY: an anonymous job object with default security; the handle is owned below.
        let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|e| format!("CreateJobObjectW: {e}"))?;
        let job = OwnedHandle::new(handle).map(Self).ok_or("CreateJobObjectW returned no handle")?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        limits.ProcessMemoryLimit = memory;
        // SAFETY: `limits` is a fully initialized JOBOBJECT_EXTENDED_LIMIT_INFORMATION of the
        // size passed, valid during the call.
        unsafe {
            SetInformationJobObject(
                job.0.raw(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).unwrap_or(0),
            )
        }
        .map_err(|e| format!("SetInformationJobObject: {e}"))?;
        Ok(job)
    }

    fn assign(&self, process: HANDLE) -> Result<(), String> {
        // SAFETY: both handles are valid: the job is owned by `self`, the process handle by the
        // caller's `Child`.
        unsafe { AssignProcessToJobObject(self.0.raw(), process) }.map_err(|e| format!("AssignProcessToJobObject: {e}"))
    }

    fn terminate(&self) {
        // SAFETY: the job handle is owned by `self`.
        if let Err(e) = unsafe { TerminateJobObject(self.0.raw(), 1) } {
            tracing::debug!("TerminateJobObject: {e}");
        }
    }
}

/// Status bytes of the compiler process' output.
const OUT_BYTECODE: u8 = b'O';
const OUT_SHADER_ERROR: u8 = b'E';
const OUT_FAILURE: u8 = b'F';

/// Compiles in a child process inside a job object (see the module documentation).
fn compile_isolated(source: &str, target: &str, assembled: Option<&AssembledSource>) -> Result<Vec<u8>, Isolation> {
    let unavailable = Isolation::Unavailable;
    let exe = std::env::current_exe().map_err(|e| unavailable(format!("current_exe: {e}")))?;
    let job = Job::new(ISOLATED_MEMORY).map_err(unavailable)?;
    let mut child = std::process::Command::new(exe)
        .arg(COMPILE_FLAG)
        .arg(target)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|e| unavailable(format!("cannot start the compiler process: {e}")))?;
    // The child waits for its input, so it is inside the job before it compiles anything.
    let process = HANDLE(child.as_raw_handle());
    if let Err(e) = job.assign(process) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(unavailable(e));
    }
    let input = child.stdin.take();
    let output = child.stdout.take();
    // Read the output on another thread so a full pipe cannot block the child.
    let reader = std::thread::Builder::new().name("fx-compile-out".into()).spawn(move || {
        let mut data = Vec::new();
        if let Some(out) = output {
            let _ = out.take(MAX_COMPILE_OUTPUT).read_to_end(&mut data);
        }
        data
    });
    let written = input.map(|mut stdin| stdin.write_all(source.as_bytes()));
    let ms = u32::try_from(ISOLATED_TIME.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: waiting on the child's process handle, which `child` keeps open.
    let finished = unsafe { WaitForSingleObject(process, ms) } == WAIT_OBJECT_0;
    if !finished {
        job.terminate();
    }
    let status = child.wait();
    let data = match reader {
        Ok(handle) => handle.join().unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    if !finished {
        return Err(Isolation::Failed(CompileError::Shader(format!(
            "compiling the shader took longer than {} s and was stopped (an [unroll] with very many iterations?)",
            ISOLATED_TIME.as_secs()
        ))));
    }
    if let Some(Err(e)) = written {
        tracing::debug!("writing the source to the compiler process: {e}");
    }
    match data.split_first() {
        Some((&OUT_BYTECODE, bytecode)) if !bytecode.is_empty() => Ok(bytecode.to_vec()),
        Some((&OUT_SHADER_ERROR, messages)) => {
            let raw = String::from_utf8_lossy(messages);
            Err(Isolation::Failed(CompileError::Shader(match assembled {
                Some(a) => rewrite_compile_errors(&raw, a),
                None => raw.trim().to_owned(),
            })))
        }
        Some((&OUT_FAILURE, message)) => {
            Err(Isolation::Failed(CompileError::Other(String::from_utf8_lossy(message).into_owned())))
        }
        _ => Err(Isolation::Failed(CompileError::Shader(format!(
            "the shader compiler stopped without a result ({}); it most likely needed more than {} MiB of memory",
            status.map_or_else(|e| e.to_string(), |s| s.to_string()),
            ISOLATED_MEMORY >> 20
        )))),
    }
}

/// The compiler process (`tessera-fx --compile-shader <target>`): compiles the source on stdin
/// and writes a status byte and the bytecode or the compiler messages to stdout.
pub(crate) fn compile_child(target: &str) -> ExitCode {
    let mut source = Vec::new();
    if std::io::stdin().lock().take(MAX_COMPILE_INPUT).read_to_end(&mut source).is_err() {
        return ExitCode::FAILURE;
    }
    let source = String::from_utf8_lossy(&source);
    let (status, payload) = match d3d_compile(&source, target, None) {
        Ok(bytecode) => (OUT_BYTECODE, bytecode),
        Err(CompileError::Shader(m)) => (OUT_SHADER_ERROR, m.into_bytes()),
        Err(CompileError::Other(m)) => (OUT_FAILURE, m.into_bytes()),
    };
    let mut out = std::io::stdout().lock();
    if out.write_all(&[status]).and_then(|()| out.write_all(&payload)).and_then(|()| out.flush()).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// An RGBA8 image.
#[derive(Debug, Clone)]
pub(crate) struct DecodedImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// Decodes a PNG or JPEG of at most `max_bytes` and `max_edge` pixels per side into RGBA8
/// (straight alpha; values are used as stored, i.e. sRGB encoded, like the swap chain).
pub(crate) fn decode_image(
    factory: &IWICImagingFactory,
    path: &Path,
    max_bytes: u64,
    max_edge: u32,
) -> Result<DecodedImage, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > max_bytes {
        return Err(format!("{} is larger than {} MiB", path.display(), max_bytes / (1024 * 1024)));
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
        if width == 0 || height == 0 || width > max_edge || height > max_edge {
            return Err(format!("{}: {width}x{height} is outside 1..={max_edge} pixels per side", path.display()));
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

/// A job for the worker.
#[derive(Debug, Clone)]
pub(crate) enum WorkerJob {
    /// Compile a program and decode its textures.
    Program(PrepareJob),
    /// Decode the image of a scene layer.
    Image(ImageKey),
}

/// A decoded scene layer image (premultiplied alpha), or why it cannot be shown.
#[derive(Debug)]
pub(crate) struct LoadedImage {
    pub(crate) key: ImageKey,
    pub(crate) result: Result<DecodedImage, String>,
}

/// A program to prepare.
#[derive(Debug, Clone)]
pub(crate) struct PrepareJob {
    pub(crate) program: Arc<Program>,
    /// Ignore the cache: its entry was rejected by the runtime and is removed (here, on the
    /// worker, not on the render thread).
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

fn prepare(
    job: &PrepareJob,
    cache: &ShaderCache,
    failures: &mut FailureCache,
    wic: Option<&IWICImagingFactory>,
) -> Result<PreparedProgram, String> {
    let program = &job.program;
    let source = program.source.as_ref().map_err(Clone::clone)?;
    let key = cache_key(&source.text, PIXEL_TARGET, ENTRY_POINT, COMPILE_FLAGS);
    // A version that failed once (possibly after half a minute) fails again.
    if let Some(message) = failures.get(key) {
        tracing::debug!(name = %program.name, "not compiled again: this version of the shader failed before");
        return Err(message.to_owned());
    }
    // Only built-in packages are known to compile quickly.
    let isolated = program.origin != Some(Origin::Builtin);
    let compiled = if job.skip_cache {
        // The entry the runtime rejected goes first (also if compiling fails now).
        ShaderCache::invalidate(&cache.dir.join(cache_file_name(key)));
        compile_with(&source.text, PIXEL_TARGET, Some(source), isolated).map(|b| {
            cache.store(&cache.dir.join(cache_file_name(key)), &b);
            Compiled { bytecode: b, from_cache: None }
        })
    } else {
        cache.compile(&source.text, PIXEL_TARGET, Some(source), isolated)
    }
    .map_err(|e| {
        // Compiler errors and exceeded limits depend only on the source; I/O and API failures
        // may go away.
        if let CompileError::Shader(message) = &e {
            failures.insert(key, message.clone());
        }
        e.message().to_owned()
    })?;
    let mut textures = Vec::with_capacity(program.textures.len());
    for t in &program.textures {
        let wic = wic.ok_or("the Windows Imaging Component is not available")?;
        let image = decode_image(wic, &t.path, MAX_TEXTURE_SIZE, MAX_TEXTURE_EDGE);
        textures.push((t.slot, image.map_err(|e| format!("textures.t{}: {e}", t.slot))?));
    }
    Ok(PreparedProgram { bytecode: compiled.bytecode, from_cache: compiled.from_cache, textures })
}

/// Starts the worker; it ends when the returned sender is dropped.
pub(crate) fn spawn_worker(render: RenderSender) -> std::io::Result<(Sender<WorkerJob>, JoinHandle<()>)> {
    let (tx, rx) = crossbeam_channel::unbounded::<WorkerJob>();
    let handle = std::thread::Builder::new().name("fx-shaders".into()).spawn(move || worker(&rx, &render))?;
    Ok((tx, handle))
}

fn worker(rx: &Receiver<WorkerJob>, render: &RenderSender) {
    let _com = ComGuard::mta().inspect_err(|e| tracing::warn!("textures are unavailable: {e}")).ok();
    // SAFETY: creating the in-process WIC factory on this MTA thread.
    let wic: Option<IWICImagingFactory> =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .inspect_err(|e| tracing::warn!("cannot create the WIC factory (textures unavailable): {e}"))
            .ok();
    let cache = ShaderCache::default();
    let mut failures = FailureCache::default();
    while let Ok(first) = rx.recv() {
        // Hot reload can queue several versions of the same package; only the newest matters.
        let mut jobs = vec![first];
        jobs.extend(rx.try_iter());
        let mut latest: Vec<PrepareJob> = Vec::with_capacity(jobs.len());
        let mut images: Vec<ImageKey> = Vec::new();
        for job in jobs {
            let job = match job {
                WorkerJob::Program(job) => job,
                WorkerJob::Image(key) => {
                    if !images.contains(&key) {
                        images.push(key);
                    }
                    continue;
                }
            };
            let same = |j: &PrepareJob| j.program.kind == job.program.kind && j.program.name == job.program.name;
            match latest.iter_mut().find(|j| same(j)) {
                Some(slot) => *slot = job,
                None => latest.push(job),
            }
        }
        for job in latest {
            let started = std::time::Instant::now();
            let result = prepare(&job, &cache, &mut failures, wic.as_ref());
            tracing::debug!(name = %job.program.name, ok = result.is_ok(), elapsed = ?started.elapsed(), "program prepared");
            let prepared =
                Prepared { kind: job.program.kind, name: job.program.name.clone(), hash: job.program.hash, result };
            if !render.send(RenderCommand::Prepared(Box::new(prepared))) {
                return;
            }
        }
        for key in images {
            let started = std::time::Instant::now();
            let result = wic
                .as_ref()
                .ok_or_else(|| "the Windows Imaging Component is not available".to_owned())
                .and_then(|wic| decode_image(wic, &key.0, MAX_LAYER_FILE, MAX_LAYER_EDGE))
                .map(|mut image| {
                    premultiply(&mut image.rgba);
                    image
                });
            tracing::debug!(path = %key.0.display(), ok = result.is_ok(), elapsed = ?started.elapsed(), "layer image decoded");
            if !render.send(RenderCommand::Image(Box::new(LoadedImage { key, result }))) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Package;
    use crate::package::builtin::{EFFECTS, WALLPAPERS};
    use crate::shader::{
        BLIT_PS, CAPTURE_PS, COMPOSITE_PS, DOWNSAMPLE_PS, FULLSCREEN_VS, MEDIA_PS, TEXT_MOVED_PS, TEXT_PS,
        TRACE_COMPOSITE_PS, TRACE_PS, TRACE_VS, VERTEX_TARGET,
    };

    /// Every built-in package and internal shader compiles with `D3DCompile` for shader model 5
    /// (the targets used at runtime); DXC (shader model 6) is checked outside the test suite
    /// (`TESSERA_FX_DUMP_SHADERS`, see `package::builtin`).
    #[test]
    fn builtin_and_internal_shaders_compile_for_shader_model_5() {
        for b in WALLPAPERS.iter().chain(EFFECTS) {
            let program = Package::load_builtin(b).program();
            let source = program.source.unwrap();
            let bytecode = d3d_compile(&source.text, PIXEL_TARGET, Some(&source));
            assert!(bytecode.as_ref().is_ok_and(|b| !b.is_empty()), "{} {}: {bytecode:?}", b.kind.as_str(), b.name);
        }
        for (name, source, target) in [
            ("fullscreen", FULLSCREEN_VS, VERTEX_TARGET),
            ("blit", BLIT_PS, PIXEL_TARGET),
            ("downsample", DOWNSAMPLE_PS, PIXEL_TARGET),
            ("capture", CAPTURE_PS, PIXEL_TARGET),
            ("composite", COMPOSITE_PS, PIXEL_TARGET),
            ("media", MEDIA_PS, PIXEL_TARGET),
            ("trace-vs", TRACE_VS, VERTEX_TARGET),
            ("trace", TRACE_PS, PIXEL_TARGET),
            ("trace-composite", TRACE_COMPOSITE_PS, PIXEL_TARGET),
            ("text", TEXT_PS, PIXEL_TARGET),
            ("text-moved", TEXT_MOVED_PS, PIXEL_TARGET),
        ] {
            let bytecode = d3d_compile(source, target, None);
            assert!(bytecode.as_ref().is_ok_and(|b| !b.is_empty()), "{name}: {bytecode:?}");
        }
    }

    #[test]
    fn compile_errors_name_the_identifier() {
        let text = "float4 main(float4 pos : SV_Position) : SV_Target\n{\n    return colour;\n}\n";
        let source = AssembledSource { text: text.into(), preamble_lines: 0, file_name: "shader.hlsl".into() };
        match d3d_compile(&source.text, PIXEL_TARGET, Some(&source)) {
            Err(CompileError::Shader(message)) => assert!(message.contains("colour"), "{message}"),
            other => panic!("{other:?}"),
        }
    }
}

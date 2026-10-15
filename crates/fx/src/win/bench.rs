//! Offscreen measurements of the render path: the GPU and CPU time of the built-in wallpapers,
//! rendered into a texture (no window, no swap chain), on the hardware device and on WARP.
//!
//! The tests are `#[ignore]`: they measure this machine and print a table instead of asserting
//! timings. Run them in a release build:
//!
//! ```text
//! cargo test -p tessera-fx --release bench_ -- --ignored --nocapture --test-threads 1
//! ```
//!
//! GPU time comes from timestamp queries around a batch of frames (divided by the batch size),
//! CPU time is the render thread's time to build the constants and record the draw call of a
//! frame. Nothing is written outside the temporary directory (the shader cache lives there).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::compile::ShaderCache;
use super::gpu::{Gpu, GpuTimer, RenderTexture};
use crate::package::builtin::WALLPAPERS;
use crate::package::{Package, params};
use crate::shader::{FrameConstants, PIXEL_TARGET};

/// Frames per timed batch.
const BATCH: u32 = 20;
/// Timed batches per wallpaper (after one warm-up batch).
const BATCHES: u32 = 5;

/// A shader cache in a fresh temporary directory (the user's cache stays untouched).
pub(crate) fn temp_cache(tag: &str) -> (ShaderCache, PathBuf) {
    let dir = std::env::temp_dir().join(format!("tessera-fx-bench-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (ShaderCache::in_dir(dir.clone()), dir)
}

/// Waits until every measurement of `timer` arrived and returns their sum in milliseconds.
pub(crate) fn wait_gpu(gpu: &Gpu, timer: &mut GpuTimer) -> f64 {
    gpu.submit();
    let mut total = 0.0;
    let deadline = Instant::now() + Duration::from_secs(30);
    while timer.pending() && Instant::now() < deadline {
        timer.collect(gpu, |ms| total += ms).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    total
}

/// The measurement of one wallpaper.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Measured {
    /// GPU time per frame in milliseconds.
    pub(crate) gpu_ms: f64,
    /// CPU time per frame (constants and draw call) in microseconds.
    pub(crate) cpu_us: f64,
}

/// Renders `frames` frames with `draw` into a timed batch and returns the times per frame.
pub(crate) fn measure(gpu: &Gpu, mut draw: impl FnMut(u32)) -> Measured {
    let mut timer = GpuTimer::new(gpu).unwrap();
    // Warm-up: shader creation, first use of the target.
    for i in 0..BATCH {
        draw(i);
    }
    wait_gpu(gpu, &mut timer);
    let (mut gpu_ms, mut cpu) = (0.0, Duration::ZERO);
    for b in 0..BATCHES {
        let m = timer.begin(gpu).unwrap();
        for i in 0..BATCH {
            let started = Instant::now();
            draw(BATCH * (b + 1) + i);
            cpu += started.elapsed();
        }
        timer.end(gpu, m);
        gpu_ms += wait_gpu(gpu, &mut timer);
    }
    let frames = f64::from(BATCH * BATCHES);
    Measured { gpu_ms: gpu_ms / frames, cpu_us: cpu.as_secs_f64() * 1e6 / frames }
}

/// The constants of frame `i` of a wallpaper rendered at `size` (30 fps), on its own canvas or
/// in the part `view` of the desktop canvas.
pub(crate) fn constants(
    i: u32,
    size: (u32, u32),
    params: &params::PackedParams,
    view: Option<&tessera_core::CanvasView>,
) -> FrameConstants {
    let mut c = FrameConstants {
        time: i as f32 / 30.0,
        delta: 1.0 / 30.0,
        frame: i,
        resolution: [size.0 as f32, size.1 as f32],
        aspect: size.0 as f32 / size.1 as f32,
        workspace_count: 1,
        local_time: 43_200.0,
        date: [2026, 10, 15, 3],
        params: *params,
        ..FrameConstants::default()
    };
    c.set_canvas(view);
    c
}

/// Renders every built-in wallpaper at `size` on `gpu` and prints the times: on its own canvas
/// (as with `span = false`), and as the right monitor of a desktop canvas of two such monitors
/// (`span = "desktop"`).
fn bench_wallpapers(gpu: &Gpu, cache: &ShaderCache, size: (u32, u32)) {
    let target: RenderTexture = gpu.render_texture(size.0, size.1).unwrap();
    let (w, h) = (i32::try_from(size.0).unwrap(), i32::try_from(size.1).unwrap());
    let right = tessera_core::Rect::new(0, 0, w, h);
    let canvas = tessera_core::DesktopCanvas::bounding([tessera_core::Rect::new(-w, 0, w, h), right]);
    let view = canvas.view(right);
    println!("\n{} ({}x{}, software: {})", gpu.adapter, size.0, size.1, gpu.software);
    println!("{:<10} {:>10} {:>10} {:>14} {:>14}", "wallpaper", "gpu ms", "cpu us", "desktop gpu ms", "desktop cpu us");
    for b in WALLPAPERS {
        let package = Package::load_builtin(b);
        let program = package.program();
        let source = program.source.as_ref().unwrap();
        let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(source), false).unwrap();
        let ps = gpu.pixel_shader(&compiled.bytecode).unwrap();
        let specs = package.manifest.as_ref().map(|m| m.params.clone()).unwrap_or_default();
        let packed = params::resolve(&specs, &[]).packed();
        let textures = Default::default();
        let m = measure(gpu, |i| {
            let c = constants(i, size, &packed, None);
            gpu.draw_program(&target.rtv, size.0, size.1, &ps, &textures, &c).unwrap();
        });
        let d = measure(gpu, |i| {
            let c = constants(i, size, &packed, Some(&view));
            gpu.draw_program(&target.rtv, size.0, size.1, &ps, &textures, &c).unwrap();
        });
        println!("{:<10} {:>10.3} {:>10.1} {:>14.3} {:>14.1}", b.name, m.gpu_ms, m.cpu_us, d.gpu_ms, d.cpu_us);
    }
}

#[test]
#[ignore = "measures this machine's GPU; run with --release -- --ignored --nocapture"]
fn bench_builtin_wallpapers_hardware() {
    let (cache, dir) = temp_cache("hw");
    let gpu = Gpu::new(&cache).unwrap();
    bench_wallpapers(&gpu, &cache, (1920, 1080));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "measures this machine's CPU through WARP; run with --release -- --ignored --nocapture"]
fn bench_builtin_wallpapers_warp() {
    let (cache, dir) = temp_cache("warp");
    let gpu = Gpu::warp(&cache).unwrap();
    // The size WARP renders wallpapers at (`gpu_guard::SOFTWARE_RENDER_HEIGHT`).
    bench_wallpapers(&gpu, &cache, (960, 540));
    let _ = std::fs::remove_dir_all(dir);
}

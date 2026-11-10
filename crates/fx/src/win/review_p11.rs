//! Desktop canvas, image and video backgrounds: the tests of the review of phase 11 (attempt 1),
//! taken over into the regular suite, and the regression tests of its findings.
//!
//! Everything runs offscreen: Direct3D 11 render textures on WARP or on the hardware device,
//! WIC and Media Foundation decode files the tests write themselves into the temporary
//! directory. No window, no swap chain, no pipe. The `#[ignore]`d tests need the H.264 encoder
//! of Media Foundation or measure this machine: `cargo test -p tessera-fx --release --lib
//! review_p11 -- --include-ignored --nocapture --test-threads 1`. The comparison with the
//! built-ins before the canvas reads their shaders from git (`adf924c`); without git (or in a
//! shallow clone) it is skipped.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::desktop_space::{CanvasView, DesktopCanvas};
use tessera_core::Rect;
use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;

use super::bench::{constants, temp_cache};
use super::compile::ShaderCache;
use super::gpu::Gpu;
use super::media_tests::write_video;
use super::util::Event;
use super::video::{VideoPlayer, VideoStatus};
use crate::package::builtin::{BuiltinPackage, WALLPAPERS};
use crate::package::manifest::parse_manifest;
use crate::package::{Package, params};
use crate::shader::{MediaConstants, PIXEL_TARGET, assemble};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// A compiled wallpaper with its default parameters.
struct Compiled {
    name: &'static str,
    ps: ID3D11PixelShader,
    params: params::PackedParams,
}

fn compile_package(gpu: &Gpu, cache: &ShaderCache, b: &'static BuiltinPackage) -> Compiled {
    let package = Package::load_builtin(b);
    let program = package.program();
    let source = program.source.as_ref().unwrap();
    let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(source), false).unwrap();
    let specs = package.manifest.as_ref().map(|m| m.params.clone()).unwrap_or_default();
    Compiled {
        name: b.name,
        ps: gpu.pixel_shader(&compiled.bytecode).unwrap(),
        params: params::resolve(&specs, &[]).packed(),
    }
}

/// The shader of built-in `name` before the desktop canvas (`adf924c`), from git; `None`
/// without git or without that commit.
fn old_shader(name: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["show", &format!("adf924c:crates/fx/assets/wallpapers/{name}/shader.hlsl")])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A built-in package with another shader (leaked: packages want `'static` text).
fn with_shader(b: &BuiltinPackage, shader: String) -> &'static BuiltinPackage {
    let shader: &'static str = Box::leak(shader.into_boxed_str());
    let files: &'static [(&'static str, &'static str)] = Box::leak(Box::new([("shader.hlsl", shader)]));
    Box::leak(Box::new(BuiltinPackage { kind: b.kind, name: b.name, manifest: b.manifest, files }))
}

/// The built-in wallpaper `name`.
fn builtin(name: &str) -> &'static BuiltinPackage {
    WALLPAPERS.iter().find(|b| b.name == name).unwrap()
}

/// The shader text of built-in `b`.
fn shader_text(b: &BuiltinPackage) -> &'static str {
    b.files.iter().find(|(file, _)| *file == "shader.hlsl").map(|(_, text)| *text).unwrap()
}

/// Frame `frame` of `w` at `size`, on its own canvas or in `view`; RGBA8 rows.
fn render(gpu: &Gpu, w: &Compiled, size: (u32, u32), frame: u32, view: Option<&CanvasView>) -> Vec<u8> {
    let target = gpu.render_texture(size.0, size.1).unwrap();
    let c = constants(frame, size, &w.params, view);
    gpu.draw_program(&target.rtv, size.0, size.1, &w.ps, &Default::default(), &c).unwrap();
    gpu.read_pixels(&target).unwrap()
}

/// The largest difference of a colour channel.
fn max_difference(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .flat_map(|(p, q)| (0..3).map(move |i| p[i].abs_diff(q[i])))
        .max()
        .unwrap_or(0)
}

/// The share of colour channels that differ by more than 2 levels.
fn share_above_2(a: &[u8], b: &[u8]) -> f64 {
    let (mut n, mut above) = (0usize, 0usize);
    for (p, q) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for i in 0..3 {
            n += 1;
            above += usize::from(p[i].abs_diff(q[i]) > 2);
        }
    }
    above as f64 / n.max(1) as f64
}

/// The rectangle `x..x + w`, `y..y + h` of a picture `width` pixels wide.
fn crop(pixels: &[u8], width: usize, x: usize, y: usize, w: usize, h: usize) -> Vec<u8> {
    (y..y + h).flat_map(|r| pixels[(r * width + x) * 4..(r * width + x + w) * 4].to_vec()).collect()
}

/// RGBA of pixel `(x, y)`.
fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// A fresh temporary directory.
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-fx-p11-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `PROCESS_MEMORY_COUNTERS_EX` (declared here: the crate does not enable `ProcessStatus`).
#[repr(C)]
#[derive(Default)]
struct MemoryCounters {
    cb: u32,
    page_faults: u32,
    peak_working_set: usize,
    working_set: usize,
    quota_peak_paged: usize,
    quota_paged: usize,
    quota_peak_non_paged: usize,
    quota_non_paged: usize,
    pagefile: usize,
    peak_pagefile: usize,
    private: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(process: isize, counters: *mut MemoryCounters, cb: u32) -> i32;
    fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
    fn GetProcessTimes(process: isize, c: *mut u64, e: *mut u64, k: *mut u64, u: *mut u64) -> i32;
}

/// Private bytes of this process.
fn private_bytes() -> usize {
    let mut c = MemoryCounters { cb: size_of::<MemoryCounters>() as u32, ..MemoryCounters::default() };
    // SAFETY: the pseudo handle of this process and a correctly sized output structure.
    unsafe { K32GetProcessMemoryInfo(-1, &raw mut c, c.cb) };
    c.private
}

/// Open handles of this process.
fn handles() -> u32 {
    let mut n = 0;
    // SAFETY: the pseudo handle of this process and a valid output location.
    unsafe { GetProcessHandleCount(-1, &raw mut n) };
    n
}

/// CPU time of this process (kernel and user).
fn process_cpu() -> Duration {
    let (mut c, mut e, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
    // SAFETY: the pseudo handle of this process and four valid output locations (FILETIME is
    // two u32 in little-endian order, i.e. one u64).
    unsafe { GetProcessTimes(-1, &raw mut c, &raw mut e, &raw mut k, &raw mut u) };
    Duration::from_nanos((k + u) * 100)
}

/// Pumps `player` until it is no longer loading.
fn wait_ready(player: &mut VideoPlayer, gpu: &Gpu) -> VideoStatus {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        player.advance(gpu, Instant::now(), true).unwrap();
        let status = player.status();
        if !matches!(status, VideoStatus::Loading) || Instant::now() > deadline {
            return status;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The colour of the shown video frame at `(x, y)` of a `size` target it is stretched into.
fn video_pixel(gpu: &Gpu, player: &VideoPlayer, size: (u32, u32), x: u32, y: u32) -> [u8; 4] {
    let VideoStatus::Ready { srv, .. } = player.status() else { panic!("no frame") };
    let c = MediaConstants { transform: [1.0, 1.0, 0.0, 0.0], fill: [0.0, 1.0, 0.0, 1.0], flags: [0.0, 1.0, 0.0, 0.0] };
    let target = gpu.render_texture(size.0, size.1).unwrap();
    gpu.draw_media(&target.rtv, size, &srv, &c).unwrap();
    pixel(&gpu.read_pixels(&target).unwrap(), size.0, x, y)
}

/// The devices the video tests run on: the hardware device (GPU decoding) and WARP (software).
fn devices(cache: &ShaderCache) -> Vec<(&'static str, Gpu)> {
    let mut list = Vec::new();
    match Gpu::new(cache) {
        Ok(gpu) if !gpu.software => list.push(("hardware", gpu)),
        _ => println!("no hardware device: only WARP"),
    }
    list.push(("warp", Gpu::warp(cache).unwrap()));
    list
}

// ---------------------------------------------------------------------------------------------
// Compatibility: the built-ins without the desktop canvas
// ---------------------------------------------------------------------------------------------

/// Without the desktop canvas the built-ins look as before it: rendered with the shaders of
/// `adf924c` and of today, at several sizes (also portrait, also odd sizes) and times, on WARP.
#[test]
fn builtins_without_canvas_look_as_before() {
    if old_shader("aurora").is_none() {
        println!("git or adf924c not available: skipped");
        return;
    }
    let (cache, dir) = temp_cache("p11-compat");
    let gpu = Gpu::warp(&cache).unwrap();
    // Tiny surfaces (below 200 rows) and realistic ones (540 rows and more: WARP renders
    // wallpapers at 540 rows, hardware at up to 1080).
    println!("{:<10} {:>16} {:>18} {:>16}", "wallpaper", "tiny: max diff", "tiny: share > 2", "real: max diff");
    let mut failures = Vec::new();
    for b in WALLPAPERS {
        let new = compile_package(&gpu, &cache, b);
        let old = compile_package(&gpu, &cache, with_shader(b, old_shader(b.name).unwrap()));
        let (mut tiny, mut share, mut real) = (0u8, 0.0f64, 0u8);
        // `nebula` moves differently since its brightness became steady (its clouds swirl in
        // place instead of drifting, `brightness_tests`): only its picture at time 0 is the same.
        let frames: &[u32] = if b.name == "nebula" { &[0] } else { &[0, 45, 1234] };
        for size in [(192, 108), (108, 192), (250, 97), (64, 64), (960, 540), (540, 960), (1100, 619)] {
            for &frame in frames {
                let a = render(&gpu, &old, size, frame, None);
                let n = render(&gpu, &new, size, frame, None);
                if size.1 >= 540 {
                    real = real.max(max_difference(&a, &n));
                } else {
                    tiny = tiny.max(max_difference(&a, &n));
                    share = share.max(share_above_2(&a, &n));
                }
            }
        }
        println!("{:<10} {:>16} {:>17.4}% {:>16}", b.name, tiny, share * 100.0, real);
        if real > 2 {
            failures.push(format!("{}: {real} levels at 540 rows or more", b.name));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    let _ = std::fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------------------------------------
// Seams
// ---------------------------------------------------------------------------------------------

/// Four monitors in an L shape with a gap, a portrait monitor, a monitor above the primary one
/// and one left of it (negative origins): every monitor's part of the canvas is the matching
/// crop of the whole canvas rendered as one surface, for every built-in.
#[test]
fn seams_in_irregular_arrangements() {
    let (cache, dir) = temp_cache("p11-seams");
    let gpu = Gpu::warp(&cache).unwrap();
    let monitors = [
        Rect::new(-48, 8, 48, 27),  // left of the primary monitor, lower
        Rect::new(0, 0, 64, 36),    // primary
        Rect::new(70, -30, 27, 48), // portrait, 6 px gap, above the top edge
        Rect::new(8, -27, 48, 27),  // above the primary monitor
    ];
    let canvas = DesktopCanvas::bounding(monitors);
    let (cw, ch) = (canvas.rect.width as u32, canvas.rect.height as u32);
    for b in WALLPAPERS {
        let w = compile_package(&gpu, &cache, b);
        let whole = render(&gpu, &w, (cw, ch), 45, None);
        for m in monitors {
            let view = canvas.view(m);
            let part = render(&gpu, &w, (m.width as u32, m.height as u32), 45, Some(&view));
            let reference = crop(
                &whole,
                cw as usize,
                view.offset[0] as usize,
                view.offset[1] as usize,
                m.width as usize,
                m.height as usize,
            );
            let d = max_difference(&part, &reference);
            assert!(d <= 2, "{} on {m:?}: {d} levels from the whole canvas", w.name);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The stars of `aurora` and `nebula` lie on one grid of canvas pixels: a monitor rendered at a
/// third of its resolution (a large or portrait monitor limited by `max_render_height`, next to
/// one rendered at full resolution) shows the same stars at the same canvas points as the whole
/// canvas at full resolution. Before, the cells were 3 *render* pixels, so the grids of such
/// neighbours differed and the stars did not continue (the check at the end shows that this
/// test sees that).
#[test]
fn stars_continue_at_mixed_render_scales() {
    let (cache, dir) = temp_cache("p11-stars");
    let gpu = Gpu::warp(&cache).unwrap();
    // A portrait monitor and, right of it, a landscape monitor rendered at a third of its
    // size; the landscape one covers the upper part of the canvas (the sky, above the ridge).
    let left = Rect::new(0, 0, 108, 192);
    let right = Rect::new(108, 0, 192, 108);
    let canvas = DesktopCanvas::bounding([left, right]);
    let (cw, ch) = (canvas.rect.width as u32, canvas.rect.height as u32);
    let view = canvas.view(right);
    let small = (64u32, 36u32);
    let compare = |w: &Compiled| {
        let whole = render(&gpu, w, (cw, ch), 45, None);
        let part = render(&gpu, w, small, 45, Some(&view));
        // The centre of render pixel (i, j) is the centre of canvas pixel (108 + 3i + 1, 3j + 1).
        let mut worst = 0u8;
        for j in 0..small.1 {
            for i in 0..small.0 {
                let a = pixel(&part, small.0, i, j);
                let b = pixel(&whole, cw, 108 + 3 * i + 1, 3 * j + 1);
                worst = worst.max((0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0));
            }
        }
        worst
    };
    for name in ["aurora", "nebula"] {
        let b = builtin(name);
        let d = compare(&compile_package(&gpu, &cache, b));
        println!("{name}: {d} levels between the reduced monitor and the whole canvas");
        assert!(d <= 2, "{name}: the stars do not continue ({d} levels)");
        // Cells of 3 render pixels (the state before) do not line up.
        let before = shader_text(b).replace(
            "floor(canvas_pos(uv) / 3.0)",
            "floor(canvas_pos(uv) / (3.0 * canvas_rect.w / max(resolution.y, 1.0)))",
        );
        assert_ne!(before, shader_text(b), "{name}: the star cells moved");
        let d = compare(&compile_package(&gpu, &cache, with_shader(b, before)));
        assert!(d > 10, "{name}: render pixel cells should show other stars ({d} levels)");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// P11v2-N3: a render pixel larger than a star cell (more than 3 canvas pixels: 4K on WARP,
/// a very low `render_scale`) shows the stars of every cell starting in it, so a monitor shows
/// as many stars as at full resolution. Counted against the same canvas at full resolution: a
/// star there is a cell of 3 × 3 pixels. Without the rule (cells sampled at the pixel centre
/// only) 56 % of the cells show at 4 canvas pixels per render pixel and 14 % at 8; the check at
/// the end shows that this test sees that.
#[test]
fn stars_keep_their_density_at_coarse_render_scales() {
    let (cache, dir) = temp_cache("p11-star-density");
    let gpu = Gpu::warp(&cache).unwrap();
    let monitor = Rect::new(0, 0, 960, 540);
    let view = DesktopCanvas::bounding([monitor]).view(monitor);
    // Pixels that differ from the picture without stars.
    let stars = |w: &Compiled, none: &Compiled, size: (u32, u32)| {
        let a = render(&gpu, w, size, 45, Some(&view));
        let b = render(&gpu, none, size, 45, Some(&view));
        a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > 3)).count()
    };
    for name in ["aurora", "nebula"] {
        let b = builtin(name);
        let text = shader_text(b);
        let w = compile_package(&gpu, &cache, b);
        // The same picture without the stars.
        let without = text.replace("    col += star *", "    col += 0.0 * star *");
        assert_ne!(without, text, "{name}: the stars are no longer added like this");
        let none = compile_package(&gpu, &cache, with_shader(b, without));
        let full = stars(&w, &none, (960, 540)) as f64 / 9.0;
        assert!(full > 100.0, "{name}: only {full} stars at full resolution");
        let centre_only = text.replace("max(texel2.x, texel2.y) <= 3.0", "true");
        assert_ne!(centre_only, text, "{name}: the coarse rule moved");
        let old = compile_package(&gpu, &cache, with_shader(b, centre_only));
        for (texel, size) in [(4.0, (240u32, 135u32)), (8.0, (120, 68))] {
            let shown = stars(&w, &none, size) as f64 / full;
            let before = stars(&old, &none, size) as f64 / full;
            println!(
                "{name}: {texel} canvas px per render px: {:.0} % of the stars (before: {:.0} %)",
                shown * 100.0,
                before * 100.0
            );
            assert!((0.85..=1.15).contains(&shown), "{name} at {texel}: {:.0} % of the stars", shown * 100.0);
            assert!(before < 0.7, "{name} at {texel}: the centre-only rule should skip stars ({before})");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------------------------------------
// Compatibility: own shader packages
// ---------------------------------------------------------------------------------------------

/// Shaders written before the canvas inputs that use their names for their own helpers,
/// globals, locals or macros compile as before (they do not get the short names); shaders that
/// use the short names, or the long ones next to their own, compile too, and so does a package
/// with a parameter of such a name.
#[test]
fn own_shaders_with_the_canvas_names_compile() {
    let (cache, dir) = temp_cache("p11-names");
    let main = "float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target";
    let users = [
        (
            "helper canvas_uv",
            format!(
                "float2 canvas_uv(float2 uv) {{ return uv * 2.0; }}\n{main} {{ return float4(canvas_uv(uv), 0, 1); }}\n"
            ),
        ),
        (
            "global canvas_size",
            format!(
                "static const float2 canvas_size = float2(4.0, 3.0);\n{main} {{ return float4(uv / canvas_size, 0, 1); }}\n"
            ),
        ),
        ("local canvas_rect", format!("{main} {{ float4 canvas_rect = 1; return canvas_rect * uv.x; }}\n")),
        (
            "macro canvas_pos",
            format!("#define canvas_pos(p) ((p) * 3.0)\n{main} {{ return float4(canvas_pos(uv), 0, 1); }}\n"),
        ),
        (
            "the short names",
            format!(
                "{main} {{ float2 c = canvas_uv(uv) + canvas_pos(uv) / canvas_size + canvas_rect.xy; return float4(c, 0, 1); }}\n"
            ),
        ),
        (
            "the long name next to an own helper",
            format!(
                "float2 canvas_uv(float2 uv) {{ return uv; }}\n{main} {{ return float4(canvas_uv(uv) + tessera_canvas_uv(uv), 0, 1); }}\n"
            ),
        ),
    ];
    for (what, user) in &users {
        let source = assemble(&[], "shader.hlsl", user);
        let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(&source), false);
        assert!(compiled.is_ok(), "{what}: {compiled:?}");
    }
    let m = parse_manifest("[params.canvas_size]\ntype = \"float\"\ndefault = 2", "demo").unwrap();
    let user = format!("{main} {{ return float4(canvas_size * tessera_canvas_uv(uv), 0, 1); }}\n");
    let source = assemble(&m.params, "shader.hlsl", &user);
    let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(&source), false);
    assert!(compiled.is_ok(), "a parameter named canvas_size: {compiled:?}");
    let _ = std::fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------------------------------------
// Videos: cropping, loops, pause, teardown
// ---------------------------------------------------------------------------------------------

/// A video whose size is not a multiple of the decoder's block size (130 x 74, decoded into 144
/// x 80 or similar): only the visible part is shown, so the bottom-right corner is the video's
/// colour and not padding, on the GPU and in software.
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation"]
fn padded_videos_are_cropped() {
    let dir = temp_dir("crop");
    let path = dir.join("odd.mp4");
    write_video(&path, 130, 74, 10, 10).unwrap();
    let (cache, cache_dir) = temp_cache("p11-crop");
    for (name, gpu) in devices(&cache) {
        let mut player = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
        let status = wait_ready(&mut player, &gpu);
        assert!(
            matches!(status, VideoStatus::Ready { size: [130, 74], .. }),
            "{name}: {status:?} {:?}",
            player.error()
        );
        let info = player.info().unwrap();
        println!("{name}: decoded on the GPU: {}, coded {:?}, offset {:?}", info.hardware, info.coded, info.offset);
        // Stretched 1:1 into 130 x 74: the last row and column are red (the first frames).
        for (x, y) in [(0, 0), (129, 0), (0, 73), (129, 73), (65, 37)] {
            let p = video_pixel(&gpu, &player, (130, 74), x, y);
            assert!(p[0] > 180 && p[1] < 80 && p[2] < 80, "{name}: pixel ({x}, {y}) is {p:?}, not the video's red");
        }
        drop(player);
    }
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// A short video looped a few hundred times: private bytes and handles of the process stay
/// flat (no leak per loop or per frame), on the GPU and in software.
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation"]
fn video_loops_do_not_leak() {
    let dir = temp_dir("loops");
    let path = dir.join("short.mp4");
    // 0.2 s at 30 fps.
    write_video(&path, 160, 90, 30, 6).unwrap();
    let (cache, cache_dir) = temp_cache("p11-loops");
    for (name, gpu) in devices(&cache) {
        let mut player = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
        assert!(matches!(wait_ready(&mut player, &gpu), VideoStatus::Ready { .. }), "{name}: {:?}", player.error());
        // The playback clock follows `now`: steps of one frame, with a short real pause for the
        // decoder.
        let mut now = Instant::now();
        let mut play = |player: &mut VideoPlayer, seconds: f64| {
            let start = player.shown_pts().unwrap_or(0.0);
            let deadline = Instant::now() + Duration::from_secs(120);
            while player.shown_pts().unwrap_or(0.0) < start + seconds && Instant::now() < deadline {
                now += Duration::from_millis(33);
                player.advance(&gpu, now, true).unwrap();
                std::thread::sleep(Duration::from_millis(1));
            }
            player.shown_pts().unwrap_or(0.0) - start
        };
        // Warm-up: 20 loops.
        play(&mut player, 4.0);
        let (mem0, handles0, started) = (private_bytes(), handles(), Instant::now());
        // 300 loops.
        let played = play(&mut player, 60.0);
        let (mem1, handles1) = (private_bytes(), handles());
        println!(
            "{name}: {:.0} s of video ({:.0} loops) in {:.1} s: private bytes {:+.2} MB, handles {:+}",
            played,
            played / 0.2,
            started.elapsed().as_secs_f64(),
            (mem1 as f64 - mem0 as f64) / 1e6,
            i64::from(handles1) - i64::from(handles0)
        );
        assert!(played >= 59.0, "{name}: the video did not keep looping ({played} s)");
        assert!(mem1 < mem0 + 8_000_000, "{name}: private bytes grew by {} bytes in 300 loops", mem1 - mem0);
        assert!(handles1 < handles0 + 20, "{name}: {} more handles after 300 loops", handles1 - handles0);
        assert!(player.error().is_none());
        drop(player);
    }
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// Opening and dropping players (plan changes, hot-plug, device loss) releases their decoder
/// threads and handles, and a drop does not block the render thread, also while the decoder is
/// still opening the file (it was up to 216 ms on a hardware device).
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation"]
fn players_are_released() {
    let dir = temp_dir("drop");
    let path = dir.join("drop.mp4");
    write_video(&path, 320, 180, 30, 30).unwrap();
    let (cache, cache_dir) = temp_cache("p11-drop");
    for (name, gpu) in devices(&cache) {
        // Warm-up (Media Foundation loads its DLLs once).
        let mut p = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
        wait_ready(&mut p, &gpu);
        drop(p);
        let (mem0, handles0) = (private_bytes(), handles());
        let mut slowest = Duration::ZERO;
        for i in 0..30 {
            let mut p = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
            // Half of them are dropped while still opening.
            if i % 2 == 0 {
                assert!(matches!(wait_ready(&mut p, &gpu), VideoStatus::Ready { .. }), "{name}");
            }
            let t = Instant::now();
            drop(p);
            slowest = slowest.max(t.elapsed());
        }
        // Decoders that were still opening stop once that returns, and threads that exit
        // release their handles a little later.
        std::thread::sleep(Duration::from_millis(1000));
        let (mem1, handles1) = (private_bytes(), handles());
        println!(
            "{name}: 30 players: private bytes {:+.2} MB, handles {:+}, slowest drop {:.1} ms",
            (mem1 as f64 - mem0 as f64) / 1e6,
            i64::from(handles1) - i64::from(handles0),
            slowest.as_secs_f64() * 1e3
        );
        assert!(handles1 < handles0 + 30, "{name}: handles grew by {}", handles1 - handles0);
        assert!(mem1 < mem0 + 30_000_000, "{name}: private bytes grew by {}", mem1 - mem0);
        assert!(slowest < Duration::from_millis(50), "{name}: a drop blocked for {slowest:?}");
    }
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// A paused video (no monitor shows it) costs no CPU: the decoder sleeps with a full queue.
/// A playing 1080p30 video for comparison.
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation"]
fn paused_videos_cost_nothing() {
    let dir = temp_dir("pause");
    let path = dir.join("pause.mp4");
    write_video(&path, 1920, 1080, 30, 60).unwrap();
    let (cache, cache_dir) = temp_cache("p11-pause");
    for (name, gpu) in devices(&cache) {
        let mut player = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
        assert!(matches!(wait_ready(&mut player, &gpu), VideoStatus::Ready { .. }), "{name}");
        // Playing for 3 s at 30 advances per second (like the render thread). The CPU time is
        // the process': first a moment for the threads of earlier tests to finish.
        let measure = |player: &mut VideoPlayer, playing: bool| {
            std::thread::sleep(Duration::from_millis(500));
            let (cpu0, wall0) = (process_cpu(), Instant::now());
            let mut next = Instant::now();
            while wall0.elapsed() < Duration::from_secs(3) {
                player.advance(&gpu, Instant::now(), playing).unwrap();
                next += Duration::from_millis(33);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            (process_cpu() - cpu0).as_secs_f64() * 100.0 / wall0.elapsed().as_secs_f64()
        };
        let playing = measure(&mut player, true);
        let serial = match player.status() {
            VideoStatus::Ready { serial, .. } => serial,
            _ => 0,
        };
        // Paused: the render thread would not even call `advance`; here it does, without playing.
        let paused = measure(&mut player, false);
        let still = matches!(player.status(), VideoStatus::Ready { serial: s, .. } if s == serial);
        println!("{name}: CPU while playing {playing:.1} % of a core, paused {paused:.2} %, frame kept: {still}");
        assert!(still, "{name}: frames changed while paused");
        assert!(paused < 1.0, "{name}: a paused video costs {paused:.2} % of a core");
        drop(player);
    }
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// The loop has no gap: the first frame of a loop follows the last one of the previous loop
/// after one frame (the duration is the picture's here, no longer soundtrack).
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation"]
fn loops_have_no_gap() {
    let dir = temp_dir("gap");
    let path = dir.join("gap.mp4");
    write_video(&path, 64, 36, 10, 10).unwrap();
    let (cache, cache_dir) = temp_cache("p11-gap");
    let gpu = Gpu::warp(&cache).unwrap();
    let mut player = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
    wait_ready(&mut player, &gpu);
    let mut now = Instant::now();
    let mut pts = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    while pts.len() < 35 && Instant::now() < deadline {
        now += Duration::from_millis(10);
        player.advance(&gpu, now, true).unwrap();
        if let Some(p) = player.shown_pts()
            && pts.last() != Some(&p)
        {
            pts.push(p);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let steps: Vec<f64> = pts.windows(2).map(|w| w[1] - w[0]).collect();
    let largest = steps.iter().copied().fold(0.0, f64::max);
    println!("frame steps over three loops: largest {largest:.3} s ({} frames)", pts.len());
    assert!(largest < 0.15, "a gap of {largest} s at the loop");
    drop(player);
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------------------------------------
// Performance
// ---------------------------------------------------------------------------------------------

/// GPU time of the built-ins before the canvas (`adf924c`) and now, without and with the
/// desktop canvas, at 1920 x 1080 on the hardware device (the claim "no performance loss").
#[test]
#[ignore = "measures this machine's GPU; run in release"]
fn info_old_and_new_builtins_cost_the_same() {
    if old_shader("aurora").is_none() {
        println!("git or adf924c not available: skipped");
        return;
    }
    let (cache, dir) = temp_cache("p11-cost");
    let gpu = Gpu::new(&cache).unwrap();
    let size = (1920u32, 1080u32);
    let target = gpu.render_texture(size.0, size.1).unwrap();
    let canvas = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), Rect::new(0, 0, 1920, 1080)]);
    let view = canvas.view(Rect::new(0, 0, 1920, 1080));
    println!("{} (software: {})", gpu.adapter, gpu.software);
    println!("{:<10} {:>10} {:>10} {:>12}", "wallpaper", "old ms", "new ms", "desktop ms");
    for b in WALLPAPERS {
        let new = compile_package(&gpu, &cache, b);
        let old = compile_package(&gpu, &cache, with_shader(b, old_shader(b.name).unwrap()));
        let run = |w: &Compiled, v: Option<&CanvasView>| {
            // Three runs, the fastest (the live wallpaper of the machine shares the GPU).
            (0..3)
                .map(|_| {
                    super::bench::measure(&gpu, |i| {
                        let c = constants(i, size, &w.params, v);
                        gpu.draw_program(&target.rtv, size.0, size.1, &w.ps, &Default::default(), &c).unwrap();
                    })
                    .gpu_ms
                })
                .fold(f64::INFINITY, f64::min)
        };
        let (o, n, d) = (run(&old, None), run(&new, None), run(&new, Some(&view)));
        println!("{:<10} {:>10.3} {:>10.3} {:>12.3}", b.name, o, n, d);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// What the GPU time per video frame of the benchmark consists of: the copy of the decoded
/// frame and the draw, measured separately on the hardware device.
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation; measures this machine"]
fn info_video_gpu_time_split() {
    use super::gpu::GpuTimer;
    let dir = temp_dir("split");
    let path = dir.join("split.mp4");
    write_video(&path, 1920, 1080, 30, 90).unwrap();
    let (cache, cache_dir) = temp_cache("p11-split");
    let gpu = Gpu::new(&cache).unwrap();
    let mut player = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
    wait_ready(&mut player, &gpu);
    let target = gpu.render_texture(1920, 1080).unwrap();
    let c = MediaConstants { transform: [1.0, 1.0, 0.0, 0.0], fill: [0.0; 4], flags: [0.0, 1.0, 0.0, 0.0] };
    let mut timer = GpuTimer::new(&gpu).unwrap();
    let (mut copy_ms, mut draw_ms, mut frames) = (0.0, 0.0, 0u32);
    let mut last = 0;
    let start = Instant::now();
    let mut next = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let m = timer.begin(&gpu).unwrap();
        player.advance(&gpu, Instant::now(), true).unwrap();
        timer.end(&gpu, m);
        copy_ms += super::bench::wait_gpu(&gpu, &mut timer);
        if let VideoStatus::Ready { srv, serial, .. } = player.status()
            && serial != last
        {
            last = serial;
            frames += 1;
            let m = timer.begin(&gpu).unwrap();
            gpu.draw_media(&target.rtv, (1920, 1080), &srv, &c).unwrap();
            timer.end(&gpu, m);
            draw_ms += super::bench::wait_gpu(&gpu, &mut timer);
        }
        next += Duration::from_millis(33);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    let info = player.info().unwrap();
    println!(
        "decoded on the GPU: {}; {frames} frames: advance/copy {:.3} ms, draw {:.3} ms per frame",
        info.hardware,
        copy_ms / f64::from(frames.max(1)),
        draw_ms / f64::from(frames.max(1))
    );
    drop(player);
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

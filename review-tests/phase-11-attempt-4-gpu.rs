//! Review phase 11, attempt 4 (`docs/reviews/phase-11-attempt-4.md`), offscreen GPU part: the
//! cheaper star rule of `aurora` and `nebula` (P11v3-N3, `b7e1ab3`). Mounted temporarily in
//! `crates/fx/src/win/mod.rs`:
//!
//! ```text
//! #[cfg(test)]
//! #[path = "../../../../review-tests/phase-11-attempt-4-gpu.rs"]
//! mod review_p11a4_gpu;
//! ```
//!
//! ```text
//! cargo +1.97.0 test -p tessera-fx --release --lib review_p11a4_gpu -- --include-ignored --nocapture --test-threads 1
//! ```
//!
//! Own D3D11 devices (hardware and WARP), render textures only. The shaders before the rule
//! (`580798a^`) and its first version (`9d532cd`) are read from git.

#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use tessera_config::desktop_space::{CanvasView, DesktopCanvas};
use tessera_core::Rect;
use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;

use super::bench::{constants, measure, temp_cache};
use super::compile::ShaderCache;
use super::gpu::Gpu;
use crate::package::builtin::{BuiltinPackage, WALLPAPERS};
use crate::package::{Package, params};
use crate::shader::PIXEL_TARGET;

const BEFORE: &str = "580798a^";
const FIRST_RULE: &str = "9d532cd";

fn git_shader(rev: &str, name: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["show", &format!("{rev}:crates/fx/assets/wallpapers/{name}/shader.hlsl")])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn builtin(name: &str) -> &'static BuiltinPackage {
    WALLPAPERS.iter().find(|b| b.name == name).unwrap()
}

fn shader_text(b: &BuiltinPackage) -> &'static str {
    b.files.iter().find(|(n, _)| *n == "shader.hlsl").map(|(_, t)| *t).unwrap()
}

fn with_shader(b: &BuiltinPackage, shader: String) -> &'static BuiltinPackage {
    let shader: &'static str = Box::leak(shader.into_boxed_str());
    let files: &'static [(&'static str, &'static str)] = Box::leak(Box::new([("shader.hlsl", shader)]));
    Box::leak(Box::new(BuiltinPackage { kind: b.kind, name: b.name, manifest: b.manifest, files }))
}

fn compile(gpu: &Gpu, cache: &ShaderCache, b: &'static BuiltinPackage) -> (ID3D11PixelShader, params::PackedParams) {
    let package = Package::load_builtin(b);
    let program = package.program();
    let source = program.source.as_ref().unwrap();
    let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(source), false).unwrap();
    let specs = package.manifest.as_ref().map(|m| m.params.clone()).unwrap_or_default();
    (gpu.pixel_shader(&compiled.bytecode).unwrap(), params::resolve(&specs, &[]).packed())
}

fn render(
    gpu: &Gpu,
    ps: &ID3D11PixelShader,
    p: &params::PackedParams,
    size: (u32, u32),
    view: Option<&CanvasView>,
    frame: u32,
) -> Vec<u8> {
    let target = gpu.render_texture(size.0, size.1).unwrap();
    let c = constants(frame, size, p, view);
    gpu.draw_program(&target.rtv, size.0, size.1, ps, &Default::default(), &c).unwrap();
    gpu.read_pixels(&target).unwrap()
}

fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| x != y).count()
}

/// At full size, up to exactly 3 canvas pixels per render pixel, the new shaders draw what the
/// shaders before the rule drew, bit for bit, on WARP and on the hardware device (the adopted
/// test renders at half size on WARP only). Several frames, so the twinkle is covered.
#[test]
fn ok_p11a4_bit_identical_at_normal_scales_full_size() {
    if git_shader(BEFORE, "aurora").is_none() {
        println!("git not available: skipped");
        return;
    }
    let hd = Rect::new(0, 0, 1920, 1080);
    let two = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), hd]);
    let uhd = Rect::new(0, 0, 3840, 2160);
    let uhd_canvas = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), uhd]);
    let cases: Vec<(&str, (u32, u32), Option<CanvasView>)> = vec![
        ("1080p own canvas", (1920, 1080), None),
        ("1080p desktop", (1920, 1080), Some(two.view(hd))),
        ("4K at 1080 rows (2 px)", (1920, 1080), Some(uhd_canvas.view(uhd))),
        ("4K at 720 rows (3 px)", (1280, 720), Some(uhd_canvas.view(uhd))),
    ];
    let (cache, dir) = temp_cache("p11a4-same");
    for (device, gpu) in [("warp", Gpu::warp(&cache).unwrap()), ("hardware", Gpu::new(&cache).unwrap())] {
        for name in ["aurora", "nebula"] {
            let b = builtin(name);
            let (new, p) = compile(&gpu, &cache, b);
            let (old, _) = compile(&gpu, &cache, with_shader(b, git_shader(BEFORE, name).unwrap()));
            for (label, size, view) in &cases {
                for frame in [0, 45, 300] {
                    let d = differing(
                        &render(&gpu, &new, &p, *size, view.as_ref(), frame),
                        &render(&gpu, &old, &p, *size, view.as_ref(), frame),
                    );
                    if frame == 45 {
                        println!("{device} {name}, {label}: {d} pixels differ");
                    }
                    assert_eq!(d, 0, "{device} {name}, {label}, frame {frame}");
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Star density at the edges of the new rule: 5, 6 (the last unrolled case), 7 (the loop),
/// 12 (the documented limit of 4 x 4 cells) and 16 canvas pixels per render pixel, against full
/// resolution; the first rule (`9d532cd`, up to 8 x 8 cells) for comparison. Counted as in
/// `stars_keep_their_density_at_coarse_render_scales`.
#[test]
fn ok_p11a4_density_at_the_edges_of_the_rule() {
    let (cache, dir) = temp_cache("p11a4-density");
    let gpu = Gpu::warp(&cache).unwrap();
    let monitor = Rect::new(0, 0, 960, 540);
    let view = DesktopCanvas::bounding([monitor]).view(monitor);
    let stars = |ps: &ID3D11PixelShader, none: &ID3D11PixelShader, p: &params::PackedParams, size: (u32, u32)| {
        let a = render(&gpu, ps, p, size, Some(&view), 45);
        let b = render(&gpu, none, p, size, Some(&view), 45);
        a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| (0..3).any(|i| x[i].abs_diff(y[i]) > 3)).count()
    };
    for name in ["aurora", "nebula"] {
        let b = builtin(name);
        let text = shader_text(b);
        let (new, p) = compile(&gpu, &cache, b);
        let without = text.replace("    col += star *", "    col += 0.0 * star *");
        assert_ne!(without, text);
        let (none, _) = compile(&gpu, &cache, with_shader(b, without));
        let first = git_shader(FIRST_RULE, name).map(|s| compile(&gpu, &cache, with_shader(b, s)).0);
        let full = stars(&new, &none, &p, (960, 540)) as f64 / 9.0;
        for (texel, size) in
            [(5.0, (192u32, 108u32)), (6.0, (160, 90)), (7.0, (137, 77)), (12.0, (80, 45)), (16.0, (60, 34))]
        {
            let shown = stars(&new, &none, &p, size) as f64 / full;
            let first_shown = first.as_ref().map(|f| stars(f, &none, &p, size) as f64 / full);
            println!(
                "{name}: {texel} canvas px per render px: {:.0} % of the stars (first rule: {})",
                shown * 100.0,
                first_shown.map_or("-".into(), |f| format!("{:.0} %", f * 100.0))
            );
            if texel <= 12.0 {
                assert!((0.85..=1.15).contains(&shown), "{name} at {texel}: {:.0} %", shown * 100.0);
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// At 4 canvas pixels per render pixel the new rule differs from the first one only where a
/// render pixel holds a star: how many pixels differ, and how many show a star in one and not in
/// the other (should be none: both show a star where one of the cells has one).
#[test]
fn ok_p11a4_same_stars_as_the_first_rule() {
    if git_shader(FIRST_RULE, "aurora").is_none() {
        println!("git not available: skipped");
        return;
    }
    let (cache, dir) = temp_cache("p11a4-first");
    let gpu = Gpu::warp(&cache).unwrap();
    let uhd = Rect::new(0, 0, 3840, 2160);
    let canvas = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), uhd]);
    let view = canvas.view(uhd);
    for name in ["aurora", "nebula"] {
        let b = builtin(name);
        let text = shader_text(b);
        let (new, p) = compile(&gpu, &cache, b);
        let (first, _) = compile(&gpu, &cache, with_shader(b, git_shader(FIRST_RULE, name).unwrap()));
        let (none, _) =
            compile(&gpu, &cache, with_shader(b, text.replace("    col += star *", "    col += 0.0 * star *")));
        for size in [(960u32, 540u32), (480, 270)] {
            let a = render(&gpu, &new, &p, size, Some(&view), 45);
            let f = render(&gpu, &first, &p, size, Some(&view), 45);
            let n = render(&gpu, &none, &p, size, Some(&view), 45);
            let star = |x: &[u8], y: &[u8]| (0..3).any(|i| x[i].abs_diff(y[i]) > 3);
            let (mut only_new, mut only_first, mut both) = (0, 0, 0);
            for ((pa, pf), pn) in a.chunks_exact(4).zip(f.chunks_exact(4)).zip(n.chunks_exact(4)) {
                match (star(pa, pn), star(pf, pn)) {
                    (true, false) => only_new += 1,
                    (false, true) => only_first += 1,
                    (true, true) => both += 1,
                    _ => {}
                }
            }
            println!(
                "{name} {size:?}: {} pixels differ; stars in both {both}, only new {only_new}, only first {only_first}",
                differing(&a, &f)
            );
            assert_eq!((only_new, only_first), (0, 0), "{name} {size:?}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Cost on WARP and the hardware device at the edges of the rule (4K monitor in the desktop
/// canvas): 540 rows (4 px), 360 rows (6 px, the last unrolled case), 300 rows (7.2 px, the
/// loop), 270 rows (8 px); before the rule, the first rule and now; best of five, interleaved.
#[test]
#[ignore = "measures this machine; run in release"]
fn info_p11a4_cost_at_the_edges() {
    let (cache, dir) = temp_cache("p11a4-cost");
    let uhd = Rect::new(0, 0, 3840, 2160);
    let canvas = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), uhd]);
    let view = canvas.view(uhd);
    for gpu in [Gpu::warp(&cache).unwrap(), Gpu::new(&cache).unwrap()] {
        println!("{} (software: {})", gpu.adapter, gpu.software);
        for name in ["aurora", "nebula"] {
            let b = builtin(name);
            let (new, p) = compile(&gpu, &cache, b);
            let (old, _) = compile(&gpu, &cache, with_shader(b, git_shader(BEFORE, name).unwrap()));
            let (first, _) = compile(&gpu, &cache, with_shader(b, git_shader(FIRST_RULE, name).unwrap()));
            for size in [(960u32, 540u32), (640, 360), (533, 300), (480, 270)] {
                let target = gpu.render_texture(size.0, size.1).unwrap();
                let run = |ps: &ID3D11PixelShader| {
                    measure(&gpu, |i| {
                        let c = constants(i, size, &p, Some(&view));
                        gpu.draw_program(&target.rtv, size.0, size.1, ps, &Default::default(), &c).unwrap();
                    })
                    .gpu_ms
                };
                let (mut o, mut f, mut n) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
                for _ in 0..5 {
                    o = o.min(run(&old));
                    f = f.min(run(&first));
                    n = n.min(run(&new));
                }
                println!(
                    "{name:<7} {size:?}: before {o:.3} ms, first rule {f:.3} ms, now {n:.3} ms ({:+.0} % against before)",
                    (n / o - 1.0) * 100.0
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

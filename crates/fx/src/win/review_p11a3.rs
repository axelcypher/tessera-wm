//! Tests of the review of phase 11, attempt 3 (`docs/reviews/phase-11-attempt-3.md`), offscreen
//! GPU part, taken over from `review-tests/phase-11-attempt-3-gpu.rs`: the star rule of `aurora`
//! and `nebula` for render pixels larger than a star cell (P11v2-N3, made cheaper for P11v3-N3)
//! against the shaders before it (`580798a^`) and its first version (`9d532cd`, a loop over up
//! to 8 x 8 cells), read from git (skipped without git). Run the measurements with
//!
//! ```text
//! cargo +1.97.0 test -p tessera-fx --release --lib review_p11a3 -- --include-ignored --nocapture --test-threads 1
//! ```
//!
//! Own D3D11 devices (hardware and WARP), render textures only: no window, no swap chain.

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
/// The first version of the star rule (a loop over up to 8 x 8 cells, P11v3-N3).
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

/// The cases: a render size and the part of the desktop canvas it shows (`None`: own canvas).
fn cases() -> Vec<(&'static str, (u32, u32), Option<CanvasView>)> {
    let hd = Rect::new(0, 0, 1920, 1080);
    let two = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), hd]);
    let uhd = Rect::new(0, 0, 3840, 2160);
    let uhd_canvas = DesktopCanvas::bounding([Rect::new(-1920, 0, 1920, 1080), uhd]);
    vec![
        ("1080p, own canvas", (1920, 1080), None),
        ("1080p, desktop", (1920, 1080), Some(two.view(hd))),
        ("4K at 1080 rows, desktop (2 px)", (1920, 1080), Some(uhd_canvas.view(uhd))),
        ("4K at 540 rows, desktop (4 px)", (960, 540), Some(uhd_canvas.view(uhd))),
        ("4K at 270 rows, desktop (8 px)", (480, 270), Some(uhd_canvas.view(uhd))),
    ]
}

fn render(
    gpu: &Gpu,
    ps: &ID3D11PixelShader,
    p: &params::PackedParams,
    (size, frame): ((u32, u32), u32),
    view: Option<&CanvasView>,
) -> Vec<u8> {
    let target = gpu.render_texture(size.0, size.1).unwrap();
    let c = constants(frame, size, p, view);
    gpu.draw_program(&target.rtv, size.0, size.1, ps, &Default::default(), &c).unwrap();
    gpu.read_pixels(&target).unwrap()
}

/// Up to 3 canvas pixels per render pixel the new shaders draw exactly what the old ones drew
/// (the new rule only takes over above that).
#[test]
fn ok_p11a3_stars_unchanged_up_to_three_canvas_pixels() {
    if git_shader(BEFORE, "aurora").is_none() {
        println!("git not available: skipped");
        return;
    }
    let (cache, dir) = temp_cache("p11a3-same");
    let gpu = Gpu::warp(&cache).unwrap();
    for name in ["aurora", "nebula"] {
        let b = builtin(name);
        let (new, p) = compile(&gpu, &cache, b);
        let (old, _) = compile(&gpu, &cache, with_shader(b, git_shader(BEFORE, name).unwrap()));
        // `nebula`'s clouds move differently since its brightness became steady
        // (`brightness_tests`); at time 0 its picture is the old one.
        let frame = if name == "nebula" { 0 } else { 45 };
        for (label, size, view) in cases().into_iter().take(3) {
            // Smaller renders of the same views keep the run short on WARP.
            let size = (size.0 / 2, size.1 / 2);
            let view = view.as_ref();
            let a = render(&gpu, &new, &p, (size, frame), view);
            let o = render(&gpu, &old, &p, (size, frame), view);
            let differ = a.chunks_exact(4).zip(o.chunks_exact(4)).filter(|(x, y)| x != y).count();
            println!("{name}, {label} (half size): {differ} pixels differ");
            // Halving the render size doubles the canvas pixels per render pixel: at 4 the new
            // rule may (and should) differ.
            if !label.contains("(2 px)") {
                assert_eq!(differ, 0, "{name}, {label}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// GPU time of `aurora` and `nebula` before `580798a` and now, without and with the desktop
/// canvas and at coarse render scales; interleaved, best of five.
#[test]
#[ignore = "measures this machine's GPU; run in release"]
fn info_p11a3_star_rule_cost() {
    let (cache, dir) = temp_cache("p11a3-cost");
    let gpu = Gpu::new(&cache).unwrap();
    star_rule_cost(&gpu, &cache, 5);
    let _ = std::fs::remove_dir_all(dir);
}

/// The same on WARP, where a 4K monitor renders at most 540 rows (4 canvas pixels per render
/// pixel): the case in which the new rule takes over. The software rasterizer runs on the CPU.
#[test]
#[ignore = "measures this machine's CPU; run in release"]
fn info_p11a3_star_rule_cost_on_warp() {
    let (cache, dir) = temp_cache("p11a3-cost-warp");
    let gpu = Gpu::warp(&cache).unwrap();
    star_rule_cost(&gpu, &cache, 5);
    let _ = std::fs::remove_dir_all(dir);
}

fn star_rule_cost(gpu: &Gpu, cache: &ShaderCache, runs: usize) {
    if git_shader(BEFORE, "aurora").is_none() {
        println!("git not available: skipped");
        return;
    }
    println!("{} (software: {})", gpu.adapter, gpu.software);
    println!("{:<8} {:<34} {:>10} {:>10} {:>10} {:>8}", "name", "case", "before ms", "1st rule", "now ms", "ratio");
    for name in ["aurora", "nebula"] {
        let b = builtin(name);
        let (new, p) = compile(gpu, cache, b);
        let (old, _) = compile(gpu, cache, with_shader(b, git_shader(BEFORE, name).unwrap()));
        let first = git_shader(FIRST_RULE, name).map(|s| compile(gpu, cache, with_shader(b, s)).0);
        for (label, size, view) in cases() {
            let target = gpu.render_texture(size.0, size.1).unwrap();
            let run = |ps: &ID3D11PixelShader| {
                measure(gpu, |i| {
                    let c = constants(i, size, &p, view.as_ref());
                    gpu.draw_program(&target.rtv, size.0, size.1, ps, &Default::default(), &c).unwrap();
                })
                .gpu_ms
            };
            let (mut o, mut f, mut n) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
            for _ in 0..runs {
                o = o.min(run(&old));
                if let Some(first) = &first {
                    f = f.min(run(first));
                }
                n = n.min(run(&new));
            }
            println!("{name:<8} {label:<34} {o:>10.3} {f:>10.3} {n:>10.3} {:>8.2}", n / o);
        }
    }
}

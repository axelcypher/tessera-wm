//! The brightness of the built-in wallpapers over time, rendered offscreen on WARP: an animated
//! wallpaper changes its picture, not the brightness of the whole screen.
//!
//! `nebula` used to drift through its noise, and the brightness of the whole picture followed
//! the structures that came into view: by a factor of 4.4 within ten minutes with `scale = 1.5`
//! (2.9 with the default 2.5). Its clouds now swirl in place.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, clippy::cast_precision_loss)]

use std::collections::BTreeMap;

use tessera_config::fx::ParamValue;

use super::bench::{constants, temp_cache};
use super::compile::ShaderCache;
use super::gpu::Gpu;
use crate::package::builtin::{BuiltinPackage, WALLPAPERS};
use crate::package::{Package, params};
use crate::shader::PIXEL_TARGET;

/// Relative luminance of an sRGB channel value.
fn linear(v: u8) -> f64 {
    let c = f64::from(v) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// The mean relative luminance of RGBA8 rows (what the monitor emits, averaged).
fn mean_luminance(pixels: &[u8]) -> f64 {
    let sum: f64 =
        pixels.chunks_exact(4).map(|p| 0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2])).sum();
    sum / (pixels.len() / 4) as f64
}

/// The mean difference of the colour channels of two pictures, in levels.
fn mean_change(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .flat_map(|(p, q)| (0..3).map(move |i| u64::from(p[i].abs_diff(q[i]))))
        .sum();
    sum as f64 / (a.len() / 4 * 3) as f64
}

/// What one wallpaper does over ten minutes.
struct Course {
    /// Brightest over darkest mean luminance.
    ratio: f64,
    /// Standard deviation of the mean luminance, relative to its mean.
    spread: f64,
    /// Mean change of the picture within one second, in levels.
    motion: f64,
}

/// The built-in wallpaper `name`.
fn builtin(name: &str) -> &'static BuiltinPackage {
    WALLPAPERS.iter().find(|b| b.name == name).unwrap()
}

/// Built-in `b` with another shader (leaked: packages want `'static` text).
fn with_shader(b: &BuiltinPackage, shader: String) -> &'static BuiltinPackage {
    let shader: &'static str = Box::leak(shader.into_boxed_str());
    let files: &'static [(&'static str, &'static str)] = Box::leak(Box::new([("shader.hlsl", shader)]));
    Box::leak(Box::new(BuiltinPackage { kind: b.kind, name: b.name, manifest: b.manifest, files }))
}

/// Renders `b` with `overrides` at `size` every 5 s for ten minutes from `start` (and one second
/// later, for the motion).
fn course(
    gpu: &Gpu,
    cache: &ShaderCache,
    b: &'static BuiltinPackage,
    overrides: &[(&str, f64)],
    size: (u32, u32),
    start: f32,
) -> Course {
    let package = Package::load_builtin(b);
    let program = package.program();
    let source = program.source.as_ref().unwrap();
    let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(source), false).unwrap();
    let ps = gpu.pixel_shader(&compiled.bytecode).unwrap();
    let specs = package.manifest.as_ref().map(|m| m.params.clone()).unwrap_or_default();
    let layer: BTreeMap<String, ParamValue> =
        overrides.iter().map(|(k, v)| ((*k).to_owned(), ParamValue::Number(*v))).collect();
    let packed = params::resolve(&specs, &[("test", &layer)]).packed();
    let target = gpu.render_texture(size.0, size.1).unwrap();
    let frame = |seconds: f32| {
        let mut c = constants(0, size, &packed, None);
        c.time = seconds;
        gpu.draw_program(&target.rtv, size.0, size.1, &ps, &Default::default(), &c).unwrap();
        gpu.read_pixels(&target).unwrap()
    };
    let (mut means, mut changes) = (Vec::new(), Vec::new());
    for step in 0..=120u16 {
        let seconds = start + f32::from(step) * 5.0;
        let now = frame(seconds);
        means.push(mean_luminance(&now));
        changes.push(mean_change(&now, &frame(seconds + 1.0)));
    }
    let mean = means.iter().sum::<f64>() / means.len() as f64;
    let max = means.iter().copied().fold(f64::MIN, f64::max);
    let min = means.iter().copied().fold(f64::MAX, f64::min);
    let variance = means.iter().map(|m| (m - mean).powi(2)).sum::<f64>() / means.len() as f64;
    Course {
        ratio: max / min,
        spread: variance.sqrt() / mean,
        motion: changes.iter().sum::<f64>() / changes.len() as f64,
    }
}

/// A case of [`nebula_keeps_its_brightness`]: label, parameter overrides, size, start time.
type Case = (&'static str, &'static [(&'static str, f64)], (u32, u32), f32);

/// Brightest over darkest at most, spread at most: what [`nebula_keeps_its_brightness`] allows.
const MAX_RATIO: f64 = 1.4;
const MAX_SPREAD: f64 = 0.07;
/// The least change of the picture per second, in levels (the slowest case moves 1.37).
const MIN_MOTION: f64 = 0.5;

/// `nebula` keeps its brightness over the range of its parameters: large clouds (`scale = 1.5`,
/// an ultrawide and a 16:9 monitor), the default scale, the largest and the smallest clouds,
/// fast and slow, and late in the 4 h cycle of `time` (precision). Measured with `scale = 1.5`
/// on the ultrawide: brightest over darkest 1.29 (before: 4.37), spread 5 % (before: 30 %); the
/// picture changes about 80 % as much per second as before.
#[test]
fn nebula_keeps_its_brightness() {
    let (cache, dir) = temp_cache("nebula-brightness");
    let gpu = Gpu::warp(&cache).unwrap();
    let b = builtin("nebula");
    let mut failures = Vec::new();
    let cases: [Case; 9] = [
        ("scale 1.5, ultrawide", &[("scale", 1.5)], (258, 108), 0.0),
        ("scale 1.5, 16:9", &[("scale", 1.5)], (192, 108), 0.0),
        ("scale 2.5 (default)", &[("scale", 2.5)], (258, 108), 0.0),
        ("scale 1.0", &[("scale", 1.0)], (258, 108), 0.0),
        ("scale 0.5 (largest clouds)", &[("scale", 0.5)], (258, 108), 0.0),
        ("scale 8 (smallest clouds)", &[("scale", 8.0)], (258, 108), 0.0),
        ("speed 5, scale 1.5", &[("speed", 5.0), ("scale", 1.5)], (258, 108), 0.0),
        ("speed 0.25, scale 1.5", &[("speed", 0.25), ("scale", 1.5)], (258, 108), 0.0),
        ("scale 1.5, late in the 4 h cycle", &[("scale", 1.5)], (258, 108), 13_700.0),
    ];
    for (label, overrides, size, start) in cases {
        let c = course(&gpu, &cache, b, overrides, size, start);
        println!("{label}: ratio {:.2}, spread {:.1} %, motion {:.2} levels/s", c.ratio, c.spread * 100.0, c.motion);
        if c.ratio > MAX_RATIO || c.spread > MAX_SPREAD {
            failures.push(format!("{label}: brightness changes by {:.2}x (spread {:.1} %)", c.ratio, c.spread * 100.0));
        }
        if c.motion < MIN_MOTION {
            failures.push(format!("{label}: the picture hardly moves ({:.2} levels/s)", c.motion));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The guard has teeth: the shader before the fix (`c6b8807`, from git) fails its limits with
/// `scale = 1.5` (from review phase 3, attempt 13). Skipped without git or that commit.
#[test]
fn the_drifting_nebula_fails_the_guard() {
    let out = std::process::Command::new("git")
        .args(["show", "c6b8807:crates/fx/assets/wallpapers/nebula/shader.hlsl"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output();
    let Some(old) = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    else {
        println!("git or c6b8807 not available: skipped");
        return;
    };
    let (cache, dir) = temp_cache("nebula-drifting");
    let gpu = Gpu::warp(&cache).unwrap();
    let c = course(&gpu, &cache, with_shader(builtin("nebula"), old), &[("scale", 1.5)], (258, 108), 0.0);
    println!("before the fix, scale 1.5: ratio {:.2}, spread {:.1} %", c.ratio, c.spread * 100.0);
    assert!(c.ratio > MAX_RATIO && c.spread > MAX_SPREAD);
    let _ = std::fs::remove_dir_all(dir);
}

/// Prints the course of every built-in wallpaper (its default parameters, no audio).
#[test]
#[ignore = "measurement: prints the brightness course of every built-in"]
fn print_brightness_courses() {
    let (cache, dir) = temp_cache("brightness-courses");
    let gpu = Gpu::warp(&cache).unwrap();
    for b in WALLPAPERS {
        let c = course(&gpu, &cache, b, &[], (258, 108), 0.0);
        println!(
            "{:<10} ratio {:.2}, spread {:.1} %, motion {:.2} levels/s",
            b.name,
            c.ratio,
            c.spread * 100.0,
            c.motion
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

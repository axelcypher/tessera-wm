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
use crate::package::builtin::WALLPAPERS;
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

/// Renders built-in `name` with `overrides` at `size` every 5 s for ten minutes (and one second
/// later, for the motion).
fn course(gpu: &Gpu, cache: &ShaderCache, name: &str, overrides: &[(&str, f64)], size: (u32, u32)) -> Course {
    let b = WALLPAPERS.iter().find(|b| b.name == name).unwrap();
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
        let seconds = f32::from(step) * 5.0;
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

/// `nebula` keeps its brightness: with large clouds (`scale = 1.5`, an ultrawide and a 16:9
/// monitor) and with the default scale. Measured with `scale = 1.5` on the ultrawide: brightest
/// over darkest 1.29 (before: 4.37), spread 5 % (before: 30 %); the picture changes about 80 %
/// as much per second as before.
#[test]
fn nebula_keeps_its_brightness() {
    let (cache, dir) = temp_cache("nebula-brightness");
    let gpu = Gpu::warp(&cache).unwrap();
    let mut failures = Vec::new();
    for (scale, size) in [(1.5, (258, 108)), (1.5, (192, 108)), (2.5, (258, 108))] {
        let c = course(&gpu, &cache, "nebula", &[("scale", scale)], size);
        println!(
            "scale {scale} {size:?}: ratio {:.2}, spread {:.1} %, motion {:.2} levels/s",
            c.ratio,
            c.spread * 100.0,
            c.motion
        );
        if c.ratio > 1.6 || c.spread > 0.09 {
            failures.push(format!(
                "scale {scale} {size:?}: brightness changes by {:.2}x (spread {:.1} %)",
                c.ratio,
                c.spread * 100.0
            ));
        }
        if c.motion < 0.3 {
            failures.push(format!("scale {scale} {size:?}: the picture hardly moves ({:.2} levels/s)", c.motion));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Prints the course of every built-in wallpaper (its default parameters, no audio).
#[test]
#[ignore = "measurement: prints the brightness course of every built-in"]
fn print_brightness_courses() {
    let (cache, dir) = temp_cache("brightness-courses");
    let gpu = Gpu::warp(&cache).unwrap();
    for b in WALLPAPERS {
        let c = course(&gpu, &cache, b.name, &[], (258, 108));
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

//! Offscreen checks of the desktop canvas on WARP: the built-in wallpapers rendered for two
//! neighbouring monitors put together are the picture of the whole canvas, so nothing restarts
//! at the edge between them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::desktop_space::{CanvasView, DesktopCanvas};
use tessera_core::Rect;

use super::bench::{constants, temp_cache};
use super::compile::ShaderCache;
use super::gpu::Gpu;
use crate::package::builtin::WALLPAPERS;
use crate::package::{Package, params};
use crate::shader::PIXEL_TARGET;
use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;

/// A compiled built-in wallpaper with its default parameters.
struct Wallpaper {
    name: &'static str,
    ps: ID3D11PixelShader,
    params: params::PackedParams,
}

fn wallpapers(gpu: &Gpu, cache: &ShaderCache) -> Vec<Wallpaper> {
    WALLPAPERS
        .iter()
        .map(|b| {
            let package = Package::load_builtin(b);
            let program = package.program();
            let source = program.source.as_ref().unwrap();
            let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(source), false).unwrap();
            let specs = package.manifest.as_ref().map(|m| m.params.clone()).unwrap_or_default();
            Wallpaper {
                name: b.name,
                ps: gpu.pixel_shader(&compiled.bytecode).unwrap(),
                params: params::resolve(&specs, &[]).packed(),
            }
        })
        .collect()
}

/// Frame 45 (1.5 s) of `w` rendered at `size`, on its own canvas or in `view`; RGBA8 rows.
fn render(gpu: &Gpu, w: &Wallpaper, size: (u32, u32), view: Option<&CanvasView>) -> Vec<u8> {
    let target = gpu.render_texture(size.0, size.1).unwrap();
    let c = constants(45, size, &w.params, view);
    gpu.draw_program(&target.rtv, size.0, size.1, &w.ps, &Default::default(), &c).unwrap();
    gpu.read_pixels(&target).unwrap()
}

/// The largest difference of a colour channel between two pictures.
fn max_difference(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    let (pa, pb) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    pa.iter().zip(pb).flat_map(|(p, q)| (0..3).map(move |i| p[i].abs_diff(q[i]))).max().unwrap_or(0)
}

/// Columns `from..to` of a picture `width` pixels wide.
fn columns(pixels: &[u8], width: usize, from: usize, to: usize) -> Vec<u8> {
    let rows = pixels.len() / (width * 4);
    (0..rows).flat_map(|r| pixels[(r * width + from) * 4..(r * width + to) * 4].to_vec()).collect()
}

/// Two monitors side by side (the left one left of the primary monitor, at negative
/// coordinates): their parts of the canvas are the two halves of the canvas rendered as one
/// surface, up to the dithering noise (which follows the render target's pixel grid).
#[test]
fn builtin_wallpapers_continue_across_monitors() {
    let (cache, dir) = temp_cache("seam");
    let gpu = Gpu::warp(&cache).unwrap();
    let (left, right) = (Rect::new(-64, 0, 64, 36), Rect::new(0, 0, 64, 36));
    let canvas = DesktopCanvas::bounding([left, right]);
    for w in wallpapers(&gpu, &cache) {
        let whole = render(&gpu, &w, (128, 36), None);
        let l = render(&gpu, &w, (64, 36), Some(&canvas.view(left)));
        let r = render(&gpu, &w, (64, 36), Some(&canvas.view(right)));
        let dl = max_difference(&l, &columns(&whole, 128, 0, 64));
        let dr = max_difference(&r, &columns(&whole, 128, 64, 128));
        assert!(dl <= 2 && dr <= 2, "{}: the halves differ from the whole canvas by {dl} and {dr}", w.name);
        // The canvas inputs matter: alone, the right monitor shows a picture of its own.
        if w.name != "spectrum" {
            let own = render(&gpu, &w, (64, 36), None);
            assert!(max_difference(&own, &r) > 8, "{}: the canvas changes nothing", w.name);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A monitor that renders below its size (`render_scale`, `max_render_height`) still shows its
/// part of the canvas: at half the resolution it is the whole canvas' picture scaled down.
#[test]
fn scaled_monitors_show_the_same_part_of_the_canvas() {
    let (cache, dir) = temp_cache("scaled");
    let gpu = Gpu::warp(&cache).unwrap();
    let (left, right) = (Rect::new(0, 0, 128, 72), Rect::new(128, 0, 128, 72));
    let canvas = DesktopCanvas::bounding([left, right]);
    let w = wallpapers(&gpu, &cache).into_iter().find(|w| w.name == "gradient").unwrap();
    // The right monitor at half its resolution, the canvas at half its resolution as reference.
    let half = render(&gpu, &w, (64, 36), Some(&canvas.view(right)));
    let whole = render(&gpu, &w, (128, 36), None);
    let d = max_difference(&half, &columns(&whole, 128, 64, 128));
    assert!(d <= 2, "gradient: {d}");
    let _ = std::fs::remove_dir_all(dir);
}

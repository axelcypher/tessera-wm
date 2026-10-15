//! Review phase 11, attempt 1: tests of the reviewer (tessera-config, public API, any OS).
//!
//! Desktop coordinates of the canvas, the fit geometry of image and video backgrounds, and the
//! compatibility of existing configuration files.
//!
//! To run, copy temporarily to `crates/config/tests/review_p11.rs` and run
//! `cargo test -p tessera-config --test review_p11 -- --nocapture`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

use tessera_config::Severity;
use tessera_config::desktop_space::DesktopCanvas;
use tessera_config::fx::{MediaBackground, MediaFit, SceneBackground, WallpaperConfig, WallpaperSpan};
use tessera_config::media::{placement, texture_transform, texture_uv};
use tessera_core::Rect;

/// A small deterministic generator (xorshift), so the cases are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % u64::from((hi - lo + 1) as u32)) as i32
    }
}

/// Common monitor sizes, landscape and portrait.
const SIZES: [(i32, i32); 7] =
    [(1920, 1080), (2560, 1440), (3840, 2160), (1080, 1920), (1440, 2560), (3440, 1440), (1280, 1024)];

/// A monitor and how it was attached: (parent index, side, gap).
type Placed = (Rect, Option<(usize, char, i32)>);

/// A random arrangement: a primary monitor at the origin, then monitors attached to the left,
/// right, top or bottom edge of a previous one with a random offset along the edge (sometimes
/// with a gap), so negative origins, offsets and portrait monitors all occur.
fn arrangement(rng: &mut Rng) -> Vec<Placed> {
    let count = rng.range(2, 5) as usize;
    let mut out: Vec<Placed> = Vec::new();
    let (w, h) = SIZES[rng.range(0, 6) as usize];
    out.push((Rect::new(0, 0, w, h), None));
    while out.len() < count {
        let parent = rng.range(0, out.len() as i32 - 1) as usize;
        let p = out[parent].0;
        let (w, h) = SIZES[rng.range(0, 6) as usize];
        let gap = if rng.range(0, 3) == 0 { rng.range(1, 200) } else { 0 };
        let side = ['l', 'r', 't', 'b'][rng.range(0, 3) as usize];
        let r = match side {
            'l' => Rect::new(p.x - w - gap, p.y + rng.range(-h / 2, p.height / 2), w, h),
            'r' => Rect::new(p.right() + gap, p.y + rng.range(-h / 2, p.height / 2), w, h),
            't' => Rect::new(p.x + rng.range(-w / 2, p.width / 2), p.y - h - gap, w, h),
            _ => Rect::new(p.x + rng.range(-w / 2, p.width / 2), p.bottom() + gap, w, h),
        };
        // Monitors never overlap in Windows' arrangement.
        let overlaps =
            out.iter().any(|(o, _)| r.x < o.right() && o.x < r.right() && r.y < o.bottom() && o.y < r.bottom());
        if !overlaps {
            out.push((r, Some((parent, side, gap))));
        }
    }
    out
}

/// For 20 000 random arrangements: every monitor maps the canvas point of a desktop pixel to
/// the same canvas pixel, whichever monitor shows it; across every shared edge (and across gaps)
/// the canvas coordinates continue with the distance of the desktop pixels; and the texture
/// coordinates of every fit agree on both sides of the edge.
#[test]
fn ok_canvas_and_fits_are_continuous_in_random_arrangements() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let fits = [MediaFit::Cover, MediaFit::Contain, MediaFit::Stretch, MediaFit::Center, MediaFit::Tile];
    let mut edges = 0usize;
    let mut worst_px = 0.0f64;
    let mut worst_tex = 0.0f64;
    for _ in 0..20_000 {
        let monitors = arrangement(&mut rng);
        let canvas = DesktopCanvas::bounding(monitors.iter().map(|(r, _)| *r));
        assert!(canvas.rect.x <= 0 && canvas.rect.y <= 0, "the canvas contains the primary monitor's origin");
        let image = [f64::from(rng.range(16, 8192)), f64::from(rng.range(16, 8192))];
        for (child, link) in &monitors {
            let Some((parent, side, gap)) = link else { continue };
            let parent = monitors[*parent].0;
            let (vc, vp) = (canvas.view(*child), canvas.view(parent));
            // A desktop row (or column) both monitors share, if any.
            let (lo, hi) = match side {
                'l' | 'r' => (child.y.max(parent.y), child.bottom().min(parent.bottom())),
                _ => (child.x.max(parent.x), child.right().min(parent.right())),
            };
            if lo >= hi {
                continue;
            }
            edges += 1;
            let t = f64::from(rng.range(lo, hi - 1)) + 0.5;
            // The edge pixels of both monitors as surface uv (pixel centres).
            let uv = |m: &Rect, desktop: [f64; 2]| {
                [
                    (desktop[0] - f64::from(m.x)) / f64::from(m.width),
                    (desktop[1] - f64::from(m.y)) / f64::from(m.height),
                ]
            };
            let g = f64::from(*gap);
            let (dc, dp) = match side {
                'l' => ([f64::from(child.right()) - 0.5, t], [f64::from(parent.x) + 0.5, t]),
                'r' => ([f64::from(child.x) + 0.5, t], [f64::from(parent.right()) - 0.5, t]),
                't' => ([t, f64::from(child.bottom()) - 0.5], [t, f64::from(parent.y) + 0.5]),
                _ => ([t, f64::from(child.y) + 0.5], [t, f64::from(parent.bottom()) - 0.5]),
            };
            let (pc, pp) = (vc.point(uv(child, dc)), vp.point(uv(&parent, dp)));
            let expected = [dc[0] - dp[0], dc[1] - dp[1]];
            let got = [pc[0] - pp[0], pc[1] - pp[1]];
            let err = (got[0] - expected[0]).abs().max((got[1] - expected[1]).abs());
            worst_px = worst_px.max(err);
            assert!(err < 1e-6, "{monitors:?}: edge {side} gap {g}: {got:?} vs {expected:?}");
            // Every fit: the texture coordinates at the common edge (exactly between the two
            // pixels, without a gap) agree.
            if *gap == 0 {
                let edge = match side {
                    'l' => [f64::from(child.right()), t],
                    'r' => [f64::from(child.x), t],
                    't' => [t, f64::from(child.bottom())],
                    _ => [t, f64::from(child.y)],
                };
                for fit in fits {
                    let rect = placement(fit, image, canvas.size());
                    let tc = texture_transform(rect, vc.offset, vc.size);
                    let tp = texture_transform(rect, vp.offset, vp.size);
                    let (uc, up) = (uv(child, edge), uv(&parent, edge));
                    let a = texture_uv(tc, [uc[0] as f32, uc[1] as f32]);
                    let b = texture_uv(tp, [up[0] as f32, up[1] as f32]);
                    // In canvas pixels (f32 texture coordinates, like the shader).
                    let e = f64::from((a[0] - b[0]).abs()) * rect[2] + f64::from((a[1] - b[1]).abs()) * rect[3];
                    worst_tex = worst_tex.max(e);
                    assert!(e < 0.25, "{fit:?} {monitors:?}: {a:?} vs {b:?} ({e} canvas px)");
                }
            }
        }
    }
    println!("{edges} shared edges: canvas error {worst_px:e} px, texture error {worst_tex:.5} canvas px");
    assert!(edges > 10_000);
}

/// The fits keep their promises for random pictures and areas: cover covers the area, contain
/// lies inside it and touches two opposite edges, center keeps the picture size on whole
/// pixels, stretch is the area.
#[test]
fn ok_fit_geometry_properties() {
    let mut rng = Rng(42);
    for _ in 0..50_000 {
        let image = [f64::from(rng.range(1, 9000)), f64::from(rng.range(1, 9000))];
        let area = [f64::from(rng.range(1, 16_000)), f64::from(rng.range(1, 9000))];
        let eps = 1e-6 * area[0].max(area[1]);
        let c = placement(MediaFit::Cover, image, area);
        assert!(c[0] <= eps && c[1] <= eps && c[0] + c[2] >= area[0] - eps && c[1] + c[3] >= area[1] - eps, "{c:?}");
        assert!(((c[2] / c[3]) - image[0] / image[1]).abs() < 1e-6 * (image[0] / image[1]).max(1.0));
        let k = placement(MediaFit::Contain, image, area);
        assert!(k[0] >= -eps && k[1] >= -eps && k[0] + k[2] <= area[0] + eps && k[1] + k[3] <= area[1] + eps);
        assert!((k[2] - area[0]).abs() < eps || (k[3] - area[1]).abs() < eps, "touches two edges: {k:?} {area:?}");
        let n = placement(MediaFit::Center, image, area);
        assert!(n[0].fract() == 0.0 && n[1].fract() == 0.0 && n[2] == image[0] && n[3] == image[1]);
        assert_eq!(placement(MediaFit::Stretch, image, area), [0.0, 0.0, area[0], area[1]]);
    }
}

/// Tiles on a very wide canvas (four 4K monitors side by side, 15 360 pixels) with a small
/// tile: the texture coordinates are `f32`; the seam in the middle stays well below a pixel.
#[test]
fn ok_tiles_stay_precise_on_wide_canvases() {
    let monitors: Vec<Rect> = (0..4).map(|i| Rect::new(i * 3840 - 7680, 0, 3840, 2160)).collect();
    let canvas = DesktopCanvas::bounding(monitors.iter().copied());
    for tile in [7.0, 64.0, 300.0] {
        let rect = placement(MediaFit::Tile, [tile, tile], canvas.size());
        let mut worst = 0.0f32;
        for pair in monitors.windows(2) {
            let (a, b) = (canvas.view(pair[0]), canvas.view(pair[1]));
            let (ta, tb) = (texture_transform(rect, a.offset, a.size), texture_transform(rect, b.offset, b.size));
            let (ea, eb) = (texture_uv(ta, [1.0, 0.5]), texture_uv(tb, [0.0, 0.5]));
            worst = worst.max((ea[0] - eb[0]).abs() * tile as f32);
        }
        println!("tile {tile} px: seam error {worst:.5} px");
        assert!(worst < 0.05, "tile {tile}: {worst} px at a seam");
    }
}

/// Existing configuration files read as before: `span = true/false`, entries with a wallpaper,
/// a scene with a package as background; and they are written back the way they were. The new
/// values survive TOML and JSON round trips.
#[test]
fn ok_existing_files_read_and_write_as_before() {
    let old = "[wallpaper]\nenabled = true\nspan = true\ndefault = \"lake\"\n\
               [[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"plasma\"\n\
               [wallpaper.scenes.lake]\nbackground = \"aurora\"\n\
               [[wallpaper.scenes.lake.layers]]\nimage = \"fg.png\"\n";
    let cfg = tessera_config::parse_str(old, "old").unwrap();
    let w = &cfg.wallpaper;
    assert_eq!(w.span, WallpaperSpan::Window);
    assert_eq!((w.monitor_span(0), w.monitor_span(1)), (WallpaperSpan::Window, WallpaperSpan::Window));
    assert_eq!(w.monitors[0].span, None);
    assert_eq!(w.scenes["lake"].background, SceneBackground::Package("aurora".into()));
    let written = toml::to_string(w).unwrap();
    assert!(written.contains("span = true\n") && written.contains("background = \"aurora\""), "{written}");
    assert!(written.contains("wallpaper = \"plasma\""), "{written}");
    let back: WallpaperConfig = toml::from_str(&written).unwrap();
    assert_eq!(&back, w);
    // span = false stays false, also written.
    let off: WallpaperConfig = toml::from_str("span = false").unwrap();
    assert!(toml::to_string(&off).unwrap().contains("span = false\n"));
    // New values: TOML and JSON round trips (the JSON form is what tools and the schema see).
    let mut new = WallpaperConfig { span: WallpaperSpan::Desktop, ..WallpaperConfig::default() };
    let mut media = MediaBackground::video("v.mp4");
    media.fit = MediaFit::Tile;
    media.fallback = Some("waves".into());
    new.scenes.insert(
        "sea".into(),
        toml::from_str::<tessera_config::fx::WallpaperScene>("background = \"x\"")
            .map(|mut s| {
                s.background = SceneBackground::Media(media.clone());
                s
            })
            .unwrap(),
    );
    let t: WallpaperConfig = toml::from_str(&toml::to_string(&new).unwrap()).unwrap();
    assert_eq!(t, new);
    let j: WallpaperConfig = serde_json::from_value(serde_json::to_value(&new).unwrap()).unwrap();
    assert_eq!(j, new);
}

/// The settings editor switches a background to an image or video by writing `image = ""`
/// (`switched_background`): until a file is chosen the configuration has an error, so a save in
/// between leaves the running Tessera on the previous configuration.
#[test]
fn info_an_empty_file_is_an_error() {
    let cfg =
        tessera_config::parse_str("[wallpaper.scenes.s]\nbackground = { image = \"\", fallback = \"plasma\" }\n", "t")
            .unwrap();
    let errors: Vec<String> = tessera_config::validate(&cfg)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.to_string())
        .collect();
    println!("{errors:?}");
    assert!(errors.iter().any(|e| e.contains("needs an image or a video")), "{errors:?}");
}

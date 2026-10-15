//! Image and video backgrounds, offscreen: decoding (WIC, Media Foundation) of files the tests
//! write themselves (nothing binary is checked in), drawing with the fill modes on WARP, and the
//! error cases.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::desktop_space::DesktopCanvas;
use tessera_config::fx::MediaFit;
use tessera_core::Rect;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatBmp, GUID_ContainerFormatGif, GUID_ContainerFormatJpeg,
    GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::Media::MediaFoundation::{
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_VERSION, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Video, MFSTARTUP_LITE, MFShutdown, MFStartup, MFVideoFormat_H264,
    MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{GUID, HSTRING};

use super::bench::temp_cache;
use super::compile::decode_image;
use super::gpu::Gpu;
use super::util::{ComGuard, Event};
use super::video::{VideoPlayer, VideoStatus};
use crate::layers::premultiply;
use crate::plan::{CanvasPlacement, MediaPlan};
use crate::shader::MediaConstants;

/// A fresh temporary directory.
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-fx-media-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wic() -> IWICImagingFactory {
    // SAFETY: creating the in-process WIC factory on a thread with COM initialized.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap()
}

/// Writes `w` × `h` BGRA pixels as an image file of `format` with WIC.
fn write_image(factory: &IWICImagingFactory, path: &Path, format: GUID, w: u32, h: u32, bgra: &[u8]) {
    // SAFETY: WIC calls on live objects; the pixel buffer outlives the bitmap that copies it.
    unsafe {
        let bitmap = factory.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, bgra).unwrap();
        let stream = factory.CreateStream().unwrap();
        stream.InitializeFromFilename(&HSTRING::from(path), windows::Win32::Foundation::GENERIC_WRITE.0).unwrap();
        let encoder = factory.CreateEncoder(&format, std::ptr::null()).unwrap();
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
        let mut frame = None;
        let mut options = None;
        encoder.CreateNewFrame(&raw mut frame, &raw mut options).unwrap();
        let frame = frame.unwrap();
        frame.Initialize(options.as_ref()).unwrap();
        frame.SetSize(w, h).unwrap();
        frame.WriteSource(&bitmap, std::ptr::null()).unwrap();
        frame.Commit().unwrap();
        encoder.Commit().unwrap();
    }
}

/// PNG, BMP and GIF keep the pixels; JPEG keeps them roughly; all come out as RGBA8.
#[test]
fn image_backgrounds_decode_png_jpeg_bmp_and_gif() {
    let _com = ComGuard::mta().unwrap();
    let factory = wic();
    let dir = temp_dir("decode");
    // 16 x 16 pixels: the left half green, the right half red (blocks large enough for JPEG).
    let pixels: Vec<u8> =
        (0..16 * 16).flat_map(|i| if i % 16 < 8 { [0u8, 255, 0, 255] } else { [0, 0, 255, 255] }).collect();
    for (name, format, exact) in [
        ("a.png", GUID_ContainerFormatPng, true),
        ("a.bmp", GUID_ContainerFormatBmp, true),
        ("a.gif", GUID_ContainerFormatGif, true),
        ("a.jpg", GUID_ContainerFormatJpeg, false),
    ] {
        let path = dir.join(name);
        write_image(&factory, &path, format, 16, 16, &pixels);
        let image = decode_image(&factory, &path, 1 << 20, 8192).unwrap();
        assert_eq!((image.width, image.height, image.rgba.len()), (16, 16, 1024), "{name}");
        let tolerance = if exact { 0 } else { 40 };
        let at = |x: usize, y: usize| &image.rgba[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4];
        let (green, red) = (at(2, 8), at(13, 8));
        assert!(green[0] <= tolerance && green[1] >= 255 - tolerance && green[2] <= tolerance, "{name}: {green:?}");
        assert!(red[0] >= 255 - tolerance && red[1] <= tolerance && red[2] <= tolerance, "{name}: {red:?}");
        assert_eq!((green[3], red[3]), (255, 255), "{name}: opaque");
    }
    // Missing and damaged files are errors with the file name, not panics.
    let missing = decode_image(&factory, &dir.join("gone.png"), 1 << 20, 8192).unwrap_err();
    assert!(missing.contains("gone.png"), "{missing}");
    std::fs::write(dir.join("broken.png"), b"not an image").unwrap();
    let broken = decode_image(&factory, &dir.join("broken.png"), 1 << 20, 8192).unwrap_err();
    assert!(broken.contains("broken.png") && broken.contains("cannot decode"), "{broken}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The constants of a background over `area` with `fit`, for the surface `view` of it.
fn constants(fit: MediaFit, image: [u32; 2], surface: [u32; 2], canvas: Option<&CanvasPlacement>) -> MediaConstants {
    let plan = MediaPlan {
        kind: tessera_config::fx::MediaKind::Image,
        key: (PathBuf::from("x.png"), None),
        fit,
        color: [0.0, 0.0, 1.0, 1.0],
    };
    super::render::media_constants(&plan, image, surface, canvas, false)
}

/// RGBA of pixel `(x, y)` of a picture `width` pixels wide.
fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// Draws the four-colour picture (4 × 1: red, green, blue, white) on WARP and checks where it
/// lands: contain leaves the fill colour around it, cover and stretch fill the surface, tile
/// repeats it, and two monitors of a canvas show its halves.
#[test]
fn media_backgrounds_are_drawn_with_their_fit() {
    let (cache, dir) = temp_cache("media-draw");
    let gpu = Gpu::warp(&cache).unwrap();
    let mut rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
    premultiply(&mut rgba);
    let srv = gpu.image_texture(4, 1, &rgba).unwrap();
    let draw = |c: &MediaConstants, size: (u32, u32)| {
        let target = gpu.render_texture(size.0, size.1).unwrap();
        gpu.draw_media(&target.rtv, size, &srv, c).unwrap();
        gpu.read_pixels(&target).unwrap()
    };
    let near = |a: [u8; 4], b: [u8; 3]| (0..3).all(|i| a[i].abs_diff(b[i]) <= 40);
    let (red, green, blue, white) = ([255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]);
    // Contain on a 16 x 16 surface: the picture is 16 x 4 in the middle, the fill colour (blue)
    // above and below it.
    let p = draw(&constants(MediaFit::Contain, [4, 1], [16, 16], None), (16, 16));
    assert!(near(pixel(&p, 16, 1, 1), blue) && near(pixel(&p, 16, 1, 14), blue), "fill colour around");
    assert!(near(pixel(&p, 16, 1, 7), red) && near(pixel(&p, 16, 14, 7), white), "{:?}", pixel(&p, 16, 1, 7));
    // Stretch: the four colours side by side over the whole height.
    let p = draw(&constants(MediaFit::Stretch, [4, 1], [16, 16], None), (16, 16));
    assert!(near(pixel(&p, 16, 1, 0), red) && near(pixel(&p, 16, 6, 15), green) && near(pixel(&p, 16, 14, 8), white));
    // Cover on a square: only the middle two colours remain.
    let p = draw(&constants(MediaFit::Cover, [4, 1], [16, 16], None), (16, 16));
    assert!(near(pixel(&p, 16, 1, 1), green) && near(pixel(&p, 16, 14, 14), blue), "{:?}", pixel(&p, 16, 1, 1));
    // Tile: the 4 x 1 picture repeats every 4 pixels, in both directions.
    let p = draw(&constants(MediaFit::Tile, [4, 1], [16, 16], None), (16, 16));
    for (x, color) in [(0, red), (5, green), (10, blue), (15, white)] {
        assert!(near(pixel(&p, 16, x, 9), color), "tile at {x}: {:?}", pixel(&p, 16, x, 9));
    }
    // Center: one image pixel on one screen pixel, the fill colour around.
    let p = draw(&constants(MediaFit::Center, [4, 1], [16, 16], None), (16, 16));
    assert!(near(pixel(&p, 16, 6, 7), red) && near(pixel(&p, 16, 9, 7), white) && near(pixel(&p, 16, 6, 6), blue));
    // Spanned over a canvas of two 8 x 8 monitors (the left one at negative coordinates):
    // stretched over 16 x 8, the left monitor shows red and green, the right one blue and white.
    let (left, right) = (Rect::new(-8, 0, 8, 8), Rect::new(0, 0, 8, 8));
    let canvas = DesktopCanvas::bounding([left, right]);
    let (pl, pr) = (CanvasPlacement::new(canvas, left), CanvasPlacement::new(canvas, right));
    let l = draw(&constants(MediaFit::Stretch, [4, 1], [8, 8], Some(&pl)), (8, 8));
    let r = draw(&constants(MediaFit::Stretch, [4, 1], [8, 8], Some(&pr)), (8, 8));
    assert!(near(pixel(&l, 8, 1, 4), red) && near(pixel(&l, 8, 6, 4), green));
    assert!(near(pixel(&r, 8, 1, 4), blue) && near(pixel(&r, 8, 6, 4), white));
    let _ = std::fs::remove_dir_all(dir);
}

/// The visible part of a padded frame and non-square pixels.
#[test]
fn video_apertures_and_pixel_aspect() {
    use super::video::{display_size, visible_area};
    // 1080p decoded into 1088 rows: the aperture says 1080.
    assert_eq!(visible_area([0, 0], [1920, 1080], [1920, 1088]), ([0, 0], [1920, 1080]));
    // Offsets and oversized apertures are clamped into the frame; an empty one is the frame.
    assert_eq!(visible_area([8, 4], [5000, 5000], [1920, 1088]), ([8, 4], [1912, 1084]));
    assert_eq!(visible_area([-3, 0], [0, 0], [640, 480]), ([0, 0], [640, 480]));
    // Anamorphic 720 x 576 with 16:11 pixels is shown 1047 pixels wide; square pixels unchanged.
    assert_eq!(display_size([720, 576], (16, 11)), [1047, 576]);
    assert_eq!(display_size([1920, 1080], (1, 1)), [1920, 1080]);
    assert_eq!(display_size([1920, 1080], (0, 0)), [1920, 1080]);
}

/// Waits (pumping `advance`) until `player` is no longer loading.
fn wait_for(player: &mut VideoPlayer, gpu: &Gpu, start: Instant) -> VideoStatus {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut now = start;
    loop {
        now += Duration::from_millis(10);
        player.advance(gpu, now, true).unwrap();
        let status = player.status();
        if !matches!(status, VideoStatus::Loading) || Instant::now() > deadline {
            return status;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A missing file and a damaged one fail with a message, and nothing panics or hangs.
#[test]
fn missing_and_damaged_videos_fail_clearly() {
    let (cache, dir) = temp_cache("video-errors");
    let gpu = Gpu::warp(&cache).unwrap();
    let wake = Arc::new(Event::new().unwrap());
    // The decoder thread finds out that the file is missing (not the caller).
    let mut missing = VideoPlayer::open(&gpu, &dir.join("gone.mp4"), Arc::clone(&wake));
    let status = wait_for(&mut missing, &gpu, Instant::now());
    assert!(matches!(status, VideoStatus::Failed), "{status:?}");
    assert!(missing.error().unwrap().ends_with("does not exist"));
    assert!(wake.wait(Some(Duration::ZERO)), "the render thread is woken for the error");
    missing.advance(&gpu, Instant::now(), true).unwrap();
    let broken = dir.join("broken.mp4");
    std::fs::write(&broken, vec![0x5au8; 4096]).unwrap();
    let mut player = VideoPlayer::open(&gpu, &broken, Arc::clone(&wake));
    let status = wait_for(&mut player, &gpu, Instant::now());
    assert!(matches!(status, VideoStatus::Failed), "{status:?}");
    let error = player.error().unwrap();
    println!("damaged video: {error}");
    assert!(!error.is_empty());
    assert!(wake.wait(Some(Duration::ZERO)), "the render thread is woken for the error");
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

/// Writes an H.264 MP4 of `frames` frames (`w` × `h`, `fps`): the first half red, the second
/// half blue. Fails where Windows has no H.264 encoder (Windows N without the Media Feature
/// Pack, Windows Server without Media Foundation).
pub(crate) fn write_video(path: &Path, w: u32, h: u32, fps: u32, frames: u32) -> windows::core::Result<()> {
    let _com = ComGuard::mta().map_err(|_| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    // SAFETY: Media Foundation calls on live objects; the buffer is locked only while written.
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let result = (|| -> windows::core::Result<()> {
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None)?;
            let size = (u64::from(w) << 32) | u64::from(h);
            let rate = (u64::from(fps) << 32) | 1;
            let out = MFCreateMediaType()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, 500_000)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            out.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
            let stream = writer.AddStream(&out)?;
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            input.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
            writer.SetInputMediaType(stream, &input, None)?;
            writer.BeginWriting()?;
            let bytes = w * h * 4;
            let duration = 10_000_000 / i64::from(fps);
            for i in 0..frames {
                let buffer = MFCreateMemoryBuffer(bytes)?;
                let mut data = std::ptr::null_mut();
                buffer.Lock(&raw mut data, None, None)?;
                let pixels = std::slice::from_raw_parts_mut(data, bytes as usize);
                let bgra: [u8; 4] = if i < frames / 2 { [0, 0, 255, 255] } else { [255, 0, 0, 255] };
                for px in pixels.as_chunks_mut::<4>().0 {
                    *px = bgra;
                }
                buffer.Unlock()?;
                buffer.SetCurrentLength(bytes)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(i64::from(i) * duration)?;
                sample.SetSampleDuration(duration)?;
                writer.WriteSample(stream, &sample)?;
            }
            writer.Finalize()
        })();
        let _ = MFShutdown();
        result
    }
}

/// The colour of the shown video frame (drawn stretched into a small target).
fn video_color(gpu: &Gpu, player: &VideoPlayer) -> [u8; 4] {
    let VideoStatus::Ready { srv, .. } = player.status() else { panic!("no frame") };
    let c = MediaConstants { transform: [1.0, 1.0, 0.0, 0.0], fill: [0.0; 4], flags: [0.0, 1.0, 0.0, 0.0] };
    let target = gpu.render_texture(4, 4).unwrap();
    gpu.draw_media(&target.rtv, (4, 4), &srv, &c).unwrap();
    pixel(&gpu.read_pixels(&target).unwrap(), 4, 1, 1)
}

/// Plays a generated video: the frames come at the video's rate (never faster), in order, the
/// video loops, a paused player decodes nothing, and the colours are right. On the hardware
/// device (GPU decoding with a DXGI device manager, frames copied on the GPU) and on WARP
/// (software decoding, frames uploaded).
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation to write the test video (missing on Windows N \
            and Server); run with --ignored"]
fn videos_play_loop_and_pause() {
    let dir = temp_dir("video");
    let path = dir.join("test.mp4");
    // 1 s at 10 fps: half a second red, half a second blue.
    write_video(&path, 128, 72, 10, 10).unwrap();
    for hardware in [true, false] {
        let (cache, cache_dir) = temp_cache(if hardware { "video-hw" } else { "video-warp" });
        let gpu = if hardware { Gpu::new(&cache).unwrap() } else { Gpu::warp(&cache).unwrap() };
        let wake = Arc::new(Event::new().unwrap());
        let mut player = VideoPlayer::open(&gpu, &path, wake);
        let start = Instant::now();
        let status = wait_for(&mut player, &gpu, start);
        assert!(matches!(status, VideoStatus::Ready { size: [128, 72], .. }), "{status:?} {:?}", player.error());
        let info = player.info().unwrap();
        println!("hardware device: {hardware}, decoded on the GPU: {}, {} fps", info.hardware, info.fps);
        assert!((info.fps - 10.0).abs() < 0.01);
        let first = video_color(&gpu, &player);
        assert!(first[0] > 200 && first[2] < 60, "the first frame is red: {first:?}");
        // Two and a half seconds of playback in 10 ms steps: 10 frames a second at most.
        let mut now = start;
        let (mut shown, mut last_serial, mut saw_blue, mut colours_after_loop) = (0, 0, false, 0);
        let mut pts_max: f64 = 0.0;
        for step in 0..250 {
            now += Duration::from_millis(10);
            player.advance(&gpu, now, true).unwrap();
            if let VideoStatus::Ready { serial, .. } = player.status()
                && serial != last_serial
            {
                last_serial = serial;
                shown += 1;
                let c = video_color(&gpu, &player);
                saw_blue |= c[2] > 200 && c[0] < 60;
                if step > 120 && c[0] > 200 {
                    colours_after_loop += 1;
                }
            }
            pts_max = pts_max.max(player.shown_pts().unwrap_or(0.0));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(saw_blue, "the second half is blue");
        assert!(shown <= 27, "{shown} frames in 2.5 s: not faster than the video");
        assert!(shown >= 15, "{shown} frames in 2.5 s");
        assert!(pts_max > 1.5, "the video looped: {pts_max}");
        assert!(colours_after_loop > 0, "red again after the loop");
        // Paused: no new frames however long.
        let serial = last_serial;
        for _ in 0..50 {
            now += Duration::from_millis(50);
            player.advance(&gpu, now, false).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(matches!(player.status(), VideoStatus::Ready { serial: s, .. } if s == serial), "paused");
        assert!(player.queued() <= super::video::QUEUE, "the decoder stopped with a full queue");
        drop(player);
        let _ = std::fs::remove_dir_all(cache_dir);
    }
    let _ = std::fs::remove_dir_all(dir);
}

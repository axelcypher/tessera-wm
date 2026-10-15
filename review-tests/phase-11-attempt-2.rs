//! Review phase 11, attempt 2: tests of the reviewer (tessera-fx, crate-internal, Windows).
//!
//! The fixes of P11-N1 to N7 (`fc6b4c4`, `8ae1c69`). Everything runs offscreen: Direct3D 11 on
//! WARP or the hardware device, Media Foundation decodes a video the test writes itself into
//! the temporary directory. No window, no swap chain, no pipe.
//!
//! To run, hook the file temporarily into `crates/fx/src/win/mod.rs`:
//!
//! ```text
//! #[cfg(test)]
//! #[path = "../../../../review-tests/phase-11-attempt-2.rs"]
//! mod review_p11a2;
//! ```
//!
//! and run `cargo test -p tessera-fx --release --lib review_p11a2 -- --include-ignored
//! --nocapture --test-threads 1`.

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

use super::bench::temp_cache;
use super::gpu::Gpu;
use super::media_tests::write_video;
use super::util::Event;
use super::video::{VideoPlayer, VideoStatus};

/// `THREADENTRY32` (declared here: the crate does not enable `Diagnostics_ToolHelp`).
#[repr(C)]
#[derive(Default)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    thread: u32,
    owner: u32,
    base_priority: i32,
    delta_priority: i32,
    flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> isize;
    fn Thread32First(snapshot: isize, entry: *mut ThreadEntry) -> i32;
    fn Thread32Next(snapshot: isize, entry: *mut ThreadEntry) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
}

/// Threads of this process.
fn threads() -> usize {
    const TH32CS_SNAPTHREAD: u32 = 0x4;
    let pid = std::process::id();
    // SAFETY: a snapshot of all threads; closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == -1 {
        return 0;
    }
    let mut entry = ThreadEntry { size: size_of::<ThreadEntry>() as u32, ..ThreadEntry::default() };
    let mut n = 0;
    // SAFETY: a live snapshot and a correctly sized entry.
    let mut more = unsafe { Thread32First(snapshot, &raw mut entry) } != 0;
    while more {
        if entry.owner == pid {
            n += 1;
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: the snapshot handle from above.
    unsafe { CloseHandle(snapshot) };
    n
}

fn handles() -> u32 {
    let mut n = 0;
    // SAFETY: the pseudo handle of this process and a valid output location.
    unsafe { GetProcessHandleCount(-1, &raw mut n) };
    n
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-p11a2-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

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

/// P11-N2: many players dropped right after `open` (while their decoders still open the file,
/// as on rapid plan changes) block the caller for no time, and every decoder and helper thread
/// ends: the thread and handle counts return to where they were. Prints the peak of threads.
#[test]
#[ignore = "needs the H.264 encoder of Media Foundation"]
fn ok_rapid_drops_leave_no_threads() {
    let dir = temp_dir("rapid");
    let path = dir.join("rapid.mp4");
    write_video(&path, 640, 360, 30, 30).unwrap();
    let (cache, cache_dir) = temp_cache("p11a2-rapid");
    let mut devices = Vec::new();
    match Gpu::new(&cache) {
        Ok(gpu) if !gpu.software => devices.push(("hardware", gpu)),
        _ => println!("no hardware device: only WARP"),
    }
    devices.push(("warp", Gpu::warp(&cache).unwrap()));
    for (name, gpu) in devices {
        let mut p = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
        wait_ready(&mut p, &gpu);
        drop(p);
        std::thread::sleep(Duration::from_millis(1500));
        let (threads0, handles0) = (threads(), handles());
        let mut slowest = Duration::ZERO;
        let mut peak = threads0;
        for round in 0..3 {
            for i in 0..20 {
                let p = VideoPlayer::open(&gpu, &path, Arc::new(Event::new().unwrap()));
                // Some right away, some a moment into opening.
                if i % 3 == 1 {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let t = Instant::now();
                drop(p);
                slowest = slowest.max(t.elapsed());
            }
            peak = peak.max(threads());
            println!("{name}: round {round}: {} threads right after 20 drops", threads());
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut settled = Duration::ZERO;
        let start = Instant::now();
        while threads() > threads0 + 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            settled = start.elapsed();
        }
        std::thread::sleep(Duration::from_millis(500));
        let (threads1, handles1) = (threads(), handles());
        println!(
            "{name}: 60 drops while opening: slowest drop {:.3} ms, threads {threads0} -> peak {peak} -> {threads1} \
             (settled after {:.2} s), handles {:+}",
            slowest.as_secs_f64() * 1e3,
            settled.as_secs_f64(),
            i64::from(handles1) - i64::from(handles0)
        );
        assert!(slowest < Duration::from_millis(20), "{name}: a drop blocked for {slowest:?}");
        assert!(threads1 <= threads0 + 2, "{name}: {} threads left behind", threads1 - threads0);
        assert!(handles1 < handles0 + 40, "{name}: handles grew by {}", handles1 - handles0);
    }
    let _ = std::fs::remove_dir_all(cache_dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// P11-N1: the stars of `aurora` and `nebula` lie in cells of 3 canvas pixels. A render pixel
/// samples one cell; when a render pixel is larger than 3 canvas pixels some cells are never
/// sampled. Prints the share of cells a monitor shows at several canvas pixels per render pixel
/// (1080p at full size, 1440p and 4K limited to 1080 rows, 4K on WARP at 540 rows, 4K with
/// render_scale 0.25).
#[test]
fn info_star_cells_shown_at_coarse_render_scales() {
    for (what, s) in [
        ("1080p, full", 1.0f64),
        ("1440p at 1080 rows", 1440.0 / 1080.0),
        ("4K at 1080 rows", 2.0),
        ("4K at 720 rows", 3.0),
        ("4K on WARP (540 rows)", 4.0),
        ("4K, render_scale 0.25", 8.0),
    ] {
        // One axis: render pixel centres at (i + 0.5) * s; cells [3k, 3k + 3).
        let n = 3000;
        let mut seen = vec![false; n];
        let mut i = 0;
        loop {
            let x = (f64::from(i) + 0.5) * s;
            let cell = (x / 3.0).floor() as usize;
            if cell >= n {
                break;
            }
            seen[cell] = true;
            i += 1;
        }
        let share = seen.iter().filter(|s| **s).count() as f64 / n as f64;
        println!("{what}: {s:.2} canvas px per render px: {:.0} % of the star cells shown", share * share * 100.0);
        if s <= 3.0 {
            assert!((share - 1.0).abs() < 1e-9);
        }
    }
}

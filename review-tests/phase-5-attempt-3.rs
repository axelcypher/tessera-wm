//! Tests of the follow-up review of phase 5 (`docs/reviews/phase-5-attempt-3.md`): QMK raw HID,
//! Roccat Kone Aimo, Corsair Hydro Platinum and the parallax math of wallpaper scenes.
//!
//! The file has two parts, separated by the marker line `// ==== PART B ====`:
//!
//! * **Part A** uses the public API of `tessera-config` (parallax math, with proptest):
//!
//!   ```text
//!   sed '/^\/\/ ==== PART B ====/,$d' review-tests/phase-5-attempt-3.rs > crates/config/tests/review_p5a3.rs
//!   cargo test -p tessera-config --test review_p5a3
//!   rm crates/config/tests/review_p5a3.rs
//!   ```
//!
//! * **Part B** uses the internals of `tessera-rgb` (simulated HID devices of its test support):
//!
//!   ```text
//!   sed -n '/^\/\/ ==== PART B ====/,$p' review-tests/phase-5-attempt-3.rs > crates/rgb/src/tests/review_p5a3.rs
//!   echo 'mod review_p5a3;' >> crates/rgb/src/tests/mod.rs
//!   cargo test -p tessera-rgb review_p5a3
//!   rm crates/rgb/src/tests/review_p5a3.rs; git checkout crates/rgb/src/tests/mod.rs
//!   ```
//!
//! `ok_*` tests check behaviour the review relies on and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss, clippy::float_cmp)]

use proptest::prelude::*;
use tessera_config::fx::{Parallax, WallpaperLayer};
use tessera_config::parallax::{self, MAX_SMOOTHING, MAX_STRENGTH, Smoothed};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// Scale 1 and no offset: the layer covers the whole surface at every cursor position, for
    /// every valid strength and depth and any image and surface size (the overscan formula).
    #[test]
    fn ok_layers_at_scale_1_never_uncover_the_surface(
        strength in 0.0f32..=MAX_STRENGTH,
        depth in -2.0f32..=2.0,
        px in -1.0f32..=1.0,
        py in -1.0f32..=1.0,
        iw in 1u32..=8192,
        ih in 1u32..=8192,
        sw in 16u32..=11520,
        sh in 16u32..=4320,
        invert in any::<bool>(),
        x in any::<bool>(),
        y in any::<bool>(),
    ) {
        let p = Parallax { strength, invert, x, y, ..Parallax::default() };
        let layer = WallpaperLayer { depth, ..WallpaperLayer::new("a.png") };
        let size = [sw as f32, sh as f32];
        let r = parallax::layer_rect(&p, &layer, [iw as f32, ih as f32], size, [px, py]);
        let eps = 0.01 + 2e-6 * size[0].max(size[1]) * (1.0 + depth.abs());
        prop_assert!(r[0] <= eps && r[1] <= eps, "left/top edge visible: {r:?} on {size:?}");
        prop_assert!(r[0] + r[2] >= size[0] - eps && r[1] + r[3] >= size[1] - eps, "right/bottom edge visible: {r:?} on {size:?}");
        // The texture transform maps the surface corners onto the layer rectangle.
        let t = parallax::uv_transform(r, size);
        let u0 = t[2];
        let u1 = t[0] + t[2];
        prop_assert!((u0 - (-r[0] / r[2])).abs() < 1e-4 && (u1 - (size[0] - r[0]) / r[2]).abs() < 1e-3, "{t:?} {r:?}");
        prop_assert!(u0 >= -1e-4 && u1 <= 1.0 + 1e-3, "uv outside the image: {u0} {u1}");
    }

    /// The smoothing settles (nothing left to draw) within the expected number of frames for
    /// the shifts of a single monitor up to 4K, at every valid smoothing and frame rate.
    #[test]
    fn ok_smoothing_settles_on_a_single_monitor(
        smoothing in 0.01f32..=MAX_SMOOTHING,
        fps in prop::sample::select(vec![15u32, 20, 30, 60, 144]),
        strength in 0.0f32..=MAX_STRENGTH,
        depth in 0.0f32..=2.0,
        target in -1.0f32..=1.0,
    ) {
        let max = strength * depth * 3840.0;
        let dt = 1.0 / fps as f32;
        let mut s = Smoothed::default();
        // The exact count (f64), with room for f32 rounding.
        let exact = f64::from(smoothing) / f64::from(dt) * (f64::from(max.max(0.05)) / 0.05).ln();
        let bound = (exact * 1.1).ceil() as usize + 10;
        let mut steps = 0;
        while s.step([target, target], dt, smoothing, max) {
            steps += 1;
            prop_assert!(steps <= bound, "not settled after {steps} frames (bound {bound})");
        }
        prop_assert_eq!(s.position, [target, target]);
    }
}

/// The largest valid shift (strength 0.25, depth 2) on a span of three 4K monitors with the
/// longest smoothing: the f32 position stops changing before it counts as settled, so the
/// layers "move" forever (the renderer keeps ticking at the layer rate, the preview repaints).
#[test]
fn bug_smoothing_settles_at_the_largest_valid_shift() {
    let max = MAX_STRENGTH * 2.0 * 11_520.0;
    let mut s = Smoothed::default();
    let mut frames = 0;
    while s.step([1.0, 1.0], 1.0 / 60.0, MAX_SMOOTHING, max) {
        frames += 1;
        assert!(frames < 100_000, "still moving after {frames} frames at {:?}", s.position);
    }
}

// ==== PART B ====
//! Part B of the tests of the follow-up review of phase 5: internals of `tessera-rgb` (see the
//! header of `review-tests/phase-5-attempt-3.rs`).

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::hid::{BusHandle, HidDevice};
use crate::qmk::{REPORT_LEN, layout_points};

/// A small deterministic random generator (xorshift).
struct Rnd(u64);

impl Rnd {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Random `keyboard.json` texts with comments (also inside lines), trailing commas, strings that
/// contain comment and comma characters, and nested objects: the LED positions are read exactly.
#[test]
fn ok_random_lenient_layout_files_are_read_exactly() {
    let mut rnd = Rnd(0x5EED_1234_ABCD_0001);
    for round in 0..2_000 {
        let n = 1 + rnd.below(40);
        let points: Vec<[f32; 2]> =
            (0..n).map(|_| [rnd.below(225) as f32 + if rnd.below(2) == 0 { 0.5 } else { 0.0 }, rnd.below(65) as f32]).collect();
        let junk = |rnd: &mut Rnd| -> String {
            match rnd.below(6) {
                0 => " // a comment, with ] and } and \"quotes\n".into(),
                1 => " /* block, ] */ ".into(),
                2 => "\n\t ".into(),
                3 => " /* multi\n line // inner */ ".into(),
                _ => " ".into(),
            }
        };
        let mut text = String::from("{");
        text += &junk(&mut rnd);
        text += "\"keyboard_name\": \"Board // not a comment /* nor this */, ],\",";
        text += &junk(&mut rnd);
        text += "\"rgb_matrix\": {";
        text += &junk(&mut rnd);
        text += "\"driver\": \"ws2812\", \"layout\": [";
        for (i, p) in points.iter().enumerate() {
            text += &junk(&mut rnd);
            text += &format!("{{\"matrix\": [0, {i}], \"x\": {}, \"y\": {}, \"flags\": 4", p[0], p[1]);
            if rnd.below(3) == 0 {
                text += ",";
            }
            text += &junk(&mut rnd);
            text += "}";
            if i + 1 < n || rnd.below(2) == 0 {
                text += ",";
            }
        }
        text += &junk(&mut rnd);
        text += "],";
        text += &junk(&mut rnd);
        text += "\"escaped\": \"a \\\" // b\" }";
        if rnd.below(2) == 0 {
            text += ",";
        }
        text += &junk(&mut rnd);
        text += "}";
        text += &junk(&mut rnd);
        assert_eq!(layout_points(&text), Ok(points), "round {round}:\n{text}");
    }
}

// ---------------------------------------------------------------------------------------------
// Roccat: two configured devices that both select the same mouse.

#[derive(Default)]
struct Mouse {
    /// Host-control reports received (one per session that took the mouse over).
    takeovers: usize,
    led_reports: usize,
}

impl SimDevice for Mouse {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        match data[0] {
            0x0E if data[3] == 1 => self.takeovers += 1,
            0x0D => self.led_reports += 1,
            _ => {}
        }
        Ok(())
    }
}

fn remastered() -> HidDevice {
    HidDevice {
        vid: 0x1E7D,
        pid: 0x2E2C,
        usage_page: 0x0B,
        interface: Some(0),
        product: "ROCCAT Kone AIMO 16K".into(),
        feature_len: 47,
        path: "hid#1e7d&2e2c&mi_00".into(),
        ..HidDevice::default()
    }
}

/// `Mouse` (the first Kone Aimo found) and `Remastered` (`match = "1e7d:2e2c"`) with only a
/// Remastered connected: both workers open it and drive the one mouse at the same time. The
/// review expects the second device to be reported (like two devices without `match`).
#[test]
fn bug_two_devices_never_drive_the_same_mouse() {
    let mouse = Arc::new(Mutex::new(Mouse::default()));
    let bus = SimBus { hid: vec![(remastered(), mouse.clone())], usb: Vec::new() };
    let cfg = config(json!({
        "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [
            { "name": "Mouse", "backend": "roccat", "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 },
            { "name": "Remastered", "backend": "roccat", "match": "1e7d:2e2c",
              "x": 0.5, "y": 0.0, "width": 0.5, "height": 1.0 }
        ]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(bus));
    let mut m = crate::DeviceManager::with_timing(&cfg, timing);
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let both = status(&m, "Mouse").state == ConnectionState::Connected
        && status(&m, "Remastered").state == ConnectionState::Connected;
    let takeovers = mouse.lock().unwrap().takeovers;
    m.shutdown();
    assert!(!both && takeovers == 1, "two connections drive one mouse ({takeovers} takeovers)");
}

// ---------------------------------------------------------------------------------------------
// QMK keyboards with VIA: VIA answers every report it does not know with 0xFF + the report.

/// A keyboard with VIA and (optionally) SignalRGB's module behind `via_command_kb`.
#[derive(Default)]
struct ViaKeyboard {
    signalrgb: bool,
    leds: u8,
    replies: VecDeque<Vec<u8>>,
    srgb_mode: bool,
    streams: usize,
}

impl SimDevice for ViaKeyboard {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_eq!(data.len(), REPORT_LEN + 1);
        let r = &data[1..];
        let mut reply = vec![0u8; REPORT_LEN + 1];
        match r[0] {
            0x22 if self.signalrgb => reply[1..5].copy_from_slice(&[0x22, 1, 0, 6]),
            0x27 if self.signalrgb => reply[1..3].copy_from_slice(&[0x27, self.leds]),
            0x25 if self.signalrgb => {
                self.srgb_mode = true;
                return Ok(());
            }
            0x26 if self.signalrgb => {
                self.srgb_mode = false;
                return Ok(());
            }
            0x24 if self.signalrgb => {
                self.streams += 1;
                return Ok(());
            }
            // VIA: id_unhandled, the rest of the report echoed.
            _ => {
                reply[1..].copy_from_slice(r);
                reply[1] = 0xFF;
            }
        }
        self.replies.push_back(reply);
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.replies.pop_front()
    }
}

fn raw_hid(pid: u16) -> HidDevice {
    HidDevice {
        vid: 0xFEED,
        pid,
        usage_page: 0xFF60,
        usage: 0x61,
        manufacturer: "Keebs".into(),
        product: "Board".into(),
        input_len: 33,
        output_len: 33,
        path: format!("hid#feed&{pid:04x}"),
        ..HidDevice::default()
    }
}

/// VIA's echo of the hello (0xFF …) is skipped; SignalRGB's module behind VIA is found.
#[test]
fn ok_signalrgb_behind_via_is_found_and_a_plain_via_keyboard_is_reported() {
    let kb = Arc::new(Mutex::new(ViaKeyboard { signalrgb: true, leds: 30, ..ViaKeyboard::default() }));
    let mut m = hid_manager(SimBus { hid: vec![(raw_hid(1), kb.clone())], usb: Vec::new() }, "qmk", json!({}));
    wait_for("the keyboard to show a frame", Duration::from_secs(5), || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        (kb.lock().unwrap().streams > 0).then_some(())
    });
    assert_eq!(status(&m, "Device").led_count, Some(30));
    m.shutdown();
    assert!(!kb.lock().unwrap().srgb_mode, "the mode is switched off on exit");

    let plain = Arc::new(Mutex::new(ViaKeyboard::default()));
    let started = Instant::now();
    let m = hid_manager(SimBus { hid: vec![(raw_hid(2), plain)], usb: Vec::new() }, "qmk", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(error.contains("neither Tessera's nor SignalRGB's RGB module"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

/// A keyboard with Tessera's module (`firmware/qmk/tessera_rgb.c`), including its timeout: it
/// shows the host's colours only while the last `E2` report is younger than 2.5 s.
#[derive(Default)]
struct TesseraKeyboard {
    leds: u16,
    replies: VecDeque<Vec<u8>>,
    /// When each `E2` report arrived.
    sets: Vec<Instant>,
}

impl SimDevice for TesseraKeyboard {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        let r = &data[1..];
        let mut reply = vec![0u8; REPORT_LEN + 1];
        match r[0] {
            0xE0 => {
                let [lo, hi] = self.leds.to_le_bytes();
                reply[1..9].copy_from_slice(&[0xE0, b'T', b'S', b'R', 1, lo, hi, 9]);
            }
            0xE1 => {
                let start = u16::from_le_bytes([r[1], r[2]]);
                let n = self.leds.saturating_sub(start).min(9);
                reply[1..5].copy_from_slice(&[0xE1, r[1], r[2], u8::try_from(n).unwrap()]);
                for i in 0..usize::from(n) {
                    reply[5 + i * 3] = u8::try_from((usize::from(start) + i) * 7 % 225).unwrap();
                }
            }
            0xE2 => {
                self.sets.push(Instant::now());
                return Ok(());
            }
            _ => return Ok(()),
        }
        self.replies.push_back(reply);
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.replies.pop_front()
    }
}

/// Content that does not change (a paused wallpaper, a still screen with `source = "screen"`, a
/// static effect): fx keeps handing the devices the same frame twice a second
/// (`RGB_KEEPALIVE_FPS`). Every unchanged frame moves the QMK keepalive further out, so the
/// keyboard gets no report at all and its firmware takes the LEDs back after 2.5 s.
#[test]
fn bug_tessera_keyboards_keep_the_colours_while_the_frame_repeats() {
    let kb = Arc::new(Mutex::new(TesseraKeyboard { leds: 30, ..TesseraKeyboard::default() }));
    let mut m = hid_manager(SimBus { hid: vec![(raw_hid(3), kb.clone())], usb: Vec::new() }, "qmk", json!({}));
    let solid = |_: f32, _: f32| [0.2, 0.4, 0.6];
    wait_for("the first frame", Duration::from_secs(5), || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        (!kb.lock().unwrap().sets.is_empty()).then_some(())
    });
    // The same frame twice a second for 4 s, as fx sends it while the content cannot change.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(500));
    }
    let sets = kb.lock().unwrap().sets.clone();
    m.shutdown();
    let mut last = sets[0];
    let mut longest = Duration::ZERO;
    for t in sets.iter().copied().chain([Instant::now()]) {
        longest = longest.max(t.saturating_duration_since(last));
        last = t;
    }
    assert!(
        longest < Duration::from_millis(2500),
        "no report for {longest:?}: the firmware's 2.5 s timeout gives the LEDs back to the keyboard"
    );
}

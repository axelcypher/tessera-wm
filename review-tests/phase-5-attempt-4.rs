//! Tests of the follow-up review of phase 5, attempt 4 (`docs/reviews/phase-5-attempt-4.md`):
//! the fixes of P5v3-M1, M2 (CoolIT coolers), N1 and N4–N5.
//!
//! The file has two parts, separated by the marker line `// ==== PART B ====`:
//!
//! * **Part A** uses the public API of `tessera-config` (parallax smoothing, validation):
//!
//!   ```text
//!   sed '/^\/\/ ==== PART B ====/,$d' review-tests/phase-5-attempt-4.rs > crates/config/tests/review_p5a4.rs
//!   cargo test -p tessera-config --test review_p5a4
//!   rm crates/config/tests/review_p5a4.rs
//!   ```
//!
//! * **Part B** uses the internals of `tessera-rgb` (simulated HID devices of its test support):
//!
//!   ```text
//!   sed -n '/^\/\/ ==== PART B ====/,$p' review-tests/phase-5-attempt-4.rs > crates/rgb/src/tests/review_p5a4.rs
//!   echo 'mod review_p5a4;' >> crates/rgb/src/tests/mod.rs
//!   cargo test -p tessera-rgb review_p5a4
//!   rm crates/rgb/src/tests/review_p5a4.rs; git checkout crates/rgb/src/tests/mod.rs
//!   ```
//!
//! `ok_*` tests check behaviour the review relies on and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss, clippy::float_cmp)]

use proptest::prelude::*;
use tessera_config::parallax::{self, MAX_SMOOTHING, MAX_STRENGTH, SETTLE_PX, STALL_PX, Smoothed};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5_000))]

    /// P5v3-N4: from any start to any target, at every valid frame rate (1–240), smoothing and
    /// shift up to the widest surface a texture allows (16 384 px), the motion ends within twice
    /// the exact number of frames (f32 steps of a few ulps round, so the tail can be slower than
    /// the exact exponential), and the final snap moves the layers by less than STALL_PX.
    #[test]
    fn ok_smoothing_settles_on_every_surface(
        smoothing in 0.01f32..=MAX_SMOOTHING,
        fps in 1u32..=240,
        strength in 0.0f32..=MAX_STRENGTH,
        depth in 0.0f32..=2.0,
        width in 16u32..=16_384,
        sx in -1.0f32..=1.0,
        sy in -1.0f32..=1.0,
        tx in -1.0f32..=1.0,
        ty in -1.0f32..=1.0,
    ) {
        let max = strength * depth * width as f32;
        let dt = 1.0 / fps as f32;
        let target = [tx, ty];
        let mut s = Smoothed { position: [sx, sy], target };
        let dist = f64::from(((sx - tx).abs().max((sy - ty).abs()) * max).max(SETTLE_PX));
        let exact = f64::from(smoothing) / f64::from(dt) * (dist / f64::from(SETTLE_PX)).ln().max(0.0);
        let bound = (exact * 2.0).ceil() as usize + 10;
        let mut steps = 0;
        loop {
            let expected = parallax::smooth(s.position, target, dt, smoothing);
            if !s.step(target, dt, smoothing, max) {
                let jump = (expected[0] - tx).abs().max((expected[1] - ty).abs()) * max;
                prop_assert!(jump < STALL_PX + 1e-3, "the snap moved the layers by {jump} px");
                break;
            }
            steps += 1;
            prop_assert!(steps <= bound, "not settled after {steps} frames (bound {bound})");
        }
        prop_assert_eq!(s.position, target);
    }
}

/// P5v3-N5: range messages show f32 values as written, and a scene named like a built-in
/// wallpaper is warned about.
#[test]
fn ok_scene_messages_read_as_written() {
    let text = "[wallpaper.scenes.aurora]\nbackground = \"plasma\"\n\
                parallax = { strength = 0.3, smoothing = 5.5 }\n\
                layers = [{ image = \"a.png\", scale = 0.05, depth = 2.5 }]\n";
    let cfg = tessera_config::parse_str(text, "test").unwrap();
    let all: Vec<String> = tessera_config::validate(&cfg).iter().map(ToString::to_string).collect();
    for wanted in [
        "must be between 0 and 0.25 (is 0.3)",
        "must be between 0 and 5 (is 5.5)",
        "must be between 0.1 and 10 (is 0.05)",
        "must be between -2 and 2 (is 2.5)",
        "warning: wallpaper.scenes.aurora: the scene hides the built-in wallpaper 'aurora'",
    ] {
        assert!(all.iter().any(|m| m.contains(wanted)), "missing '{wanted}' in {all:#?}");
    }
    assert!(!all.iter().any(|m| m.contains("0000000")), "f32 artefact in {all:#?}");
}

// ==== PART B ====
//! Part B of the tests of the follow-up review of phase 5, attempt 4: internals of
//! `tessera-rgb` (see the header of `review-tests/phase-5-attempt-4.rs`).

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::hid::{BusHandle, HidDevice};

const T: Duration = Duration::from_secs(5);

/// A CoolIT cooler (or Corsair Link hub) that parses requests like the firmware: `len (id op
/// register data…)…`. Any write outside the LED registers 04/06/0B fails the test.
#[derive(Debug, Default)]
struct Cooler {
    device_id: u8,
    /// Per LED: mode, cycle colours.
    leds: Vec<(u8, [u8; 12])>,
    selected: usize,
    replies: VecDeque<Vec<u8>>,
    /// Write operations received (any register).
    writes: usize,
    /// The next this many requests that write are lost: no effect, no reply.
    lose: usize,
}

impl Cooler {
    fn new(device_id: u8, leds: usize) -> Arc<Mutex<Self>> {
        let leds = vec![(0x47, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]); leds];
        Arc::new(Mutex::new(Self { device_id, leds, ..Self::default() }))
    }

    /// The static colour LED `i` shows (static mode, four equal cycle colours).
    fn shown(&self, i: usize) -> Option<[u8; 3]> {
        let (mode, c) = self.leds[i];
        let first = [c[0], c[1], c[2]];
        (mode == 0 && c.chunks(3).all(|x| x == first)).then_some(first)
    }
}

impl SimDevice for Cooler {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_eq!((data.len(), data[0]), (65, 0));
        let r = &data[1..];
        let end = 1 + usize::from(r[0]);
        let writes = end > 1 && (r[2] == 0x06 || r[2] == 0x0A);
        if writes && self.lose > 0 {
            self.lose -= 1;
            return Ok(());
        }
        let mut at = 1;
        let mut reply = vec![0u8];
        while at < end {
            let (id, op, reg) = (r[at], r[at + 1], r[at + 2]);
            at += 3;
            reply.extend_from_slice(&[id, op]);
            match op {
                0x06 => {
                    self.writes += 1;
                    let v = r[at];
                    at += 1;
                    match reg {
                        0x04 => {
                            assert!(usize::from(v) < self.leds.len().min(4), "LED {v} selected");
                            self.selected = usize::from(v);
                        }
                        0x06 => self.leds[self.selected].0 = v,
                        _ => panic!("register {reg:#04x} written"),
                    }
                }
                0x0A => {
                    self.writes += 1;
                    let n = usize::from(r[at]);
                    assert_eq!((reg, n), (0x0B, 12), "block write outside the cycle colours");
                    self.leds[self.selected].1.copy_from_slice(&r[at + 1..at + 13]);
                    at += 1 + n;
                }
                0x07 => reply.push(match reg {
                    0x00 => self.device_id,
                    0x05 => u8::try_from(self.leds.len()).unwrap(),
                    0x06 => self.leds[self.selected].0,
                    _ => panic!("read of {reg:#04x}"),
                }),
                0x09 => reply.extend_from_slice(&[0x05, 0x12]),
                0x0B => {
                    at += 1;
                    reply.push(12);
                    reply.extend_from_slice(&self.leds[self.selected].1);
                }
                _ => panic!("operation {op:#04x}"),
            }
        }
        reply.resize(65, 0);
        self.replies.push_back(reply);
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.replies.pop_front()
    }

    fn flush(&mut self) {
        self.replies.clear();
    }
}

fn link_device(path: &str) -> HidDevice {
    HidDevice {
        vid: 0x1B1C,
        pid: 0x0C04,
        usage_page: 0xFF00,
        usage: 0x01,
        product: "Corsair Link TM USB Dongle".into(),
        input_len: 65,
        output_len: 65,
        path: path.into(),
        ..HidDevice::default()
    }
}

fn cooler_manager(hid: Vec<(HidDevice, Arc<Mutex<Cooler>>)>) -> crate::DeviceManager {
    let hid = hid.into_iter().map(|(d, c)| (d, c as SimHandle)).collect();
    hid_manager(SimBus { hid, usb: Vec::new() }, "corsair-hydro", json!({}))
}

/// A Corsair Link hub enumerated before the cooler: the hub only gets reads, the cooler is
/// driven; a cooler that reports six LEDs gets four.
#[test]
fn ok_a_hub_next_to_the_cooler_is_left_alone() {
    let hub = Cooler::new(0x3D, 1);
    let cooler = Cooler::new(0x42, 6);
    let mut m = cooler_manager(vec![(link_device("hid#a-hub"), hub.clone()), (link_device("hid#b-cooler"), cooler.clone())]);
    let solid = |_: f32, _: f32| [0.0, 0.0, 1.0];
    wait_for("the cooler to show blue", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (cooler.lock().unwrap().shown(0) == Some([0, 0, 255])).then_some(())
    });
    let s = status(&m, "Device");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(4)));
    m.shutdown();
    assert_eq!(hub.lock().unwrap().writes, 0, "the hub was written to");
    let c = cooler.lock().unwrap();
    assert!(c.leds.iter().all(|l| *l == (0x47, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])), "{:?}", c.leds);
}

/// A colour request that got no reply (lost on the way, or the cooler was busy) is booked as
/// shown: with a still picture it is never sent again, and the pump keeps the old colour
/// although Tessera reports the device as connected. The review expects the colour to be
/// repeated (as for a failed send) until a request with that colour is answered.
#[test]
fn bug_a_colour_without_reply_is_sent_again() {
    let cooler = Cooler::new(0x42, 1);
    let mut m = cooler_manager(vec![(link_device("hid#cooler"), cooler.clone())]);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("red", T, || {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (cooler.lock().unwrap().shown(0) == Some([255, 0, 0])).then_some(())
    });
    cooler.lock().unwrap().lose = 1;
    // The still picture keeps coming, as fx sends it (at least twice a second).
    let blue = |_: f32, _: f32| [0.0, 0.0, 1.0];
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        m.render(&blue, 1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    let shown = cooler.lock().unwrap().shown(0);
    let state = status(&m, "Device").state;
    m.shutdown();
    assert_eq!((shown, state), (Some([0, 0, 255]), ConnectionState::Connected), "the pump kept the lost colour's predecessor");
}

/// A Roccat mouse that counts host-control reports.
#[derive(Default)]
struct Mouse {
    takeovers: usize,
}

impl SimDevice for Mouse {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if data[0] == 0x0E && data[3] == 1 {
            self.takeovers += 1;
        }
        Ok(())
    }

    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        Ok(vec![id, 1, 0])
    }
}

/// The claim registry tells configured devices apart by name, but names need not be unique:
/// two devices both named `Mouse` whose `match` texts both select the one Remastered drive it
/// at the same time. The review expects the second one to be reported.
#[test]
fn bug_two_devices_of_the_same_name_never_drive_one_mouse() {
    let mouse = Arc::new(Mutex::new(Mouse::default()));
    let device = HidDevice {
        vid: 0x1E7D,
        pid: 0x2E2C,
        usage_page: 0x0B,
        interface: Some(0),
        product: "ROCCAT Kone AIMO 16K".into(),
        feature_len: 47,
        path: "hid#1e7d&2e2c&mi_00".into(),
        ..HidDevice::default()
    };
    let bus = SimBus { hid: vec![(device, mouse.clone() as SimHandle)], usb: Vec::new() };
    let cfg = config(json!({
        "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [
            { "name": "Mouse", "backend": "roccat", "match": "1e7d:2e2c", "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 },
            { "name": "Mouse", "backend": "roccat", "match": "kone aimo", "x": 0.5, "y": 0.0, "width": 0.5, "height": 1.0 }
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
    m.shutdown();
    let takeovers = mouse.lock().unwrap().takeovers;
    assert_eq!(takeovers, 1, "two connections drive one mouse");
}

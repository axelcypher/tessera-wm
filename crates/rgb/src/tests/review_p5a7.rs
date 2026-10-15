//! Review phase 5, attempt 7 (`docs/reviews/phase-5-attempt-7.md`): the hand-back of Fusion 2
//! after failed reports (P5v7-N1, fixed in `fusion2.rs`, `Session::restore` and `write_fixed`) and
//! the owner's PC with OpenRGB next to the native devices (P5v6-N2), adopted from
//! `review-tests/phase-5-attempt-7.rs`.
//!
//! Every USB worker runs on a simulated HID bus and the OpenRGB server is the mock on 127.0.0.1:
//! nothing reaches a real device.
//!
//! Changed against the original: the former `bug_fusion2_hand_back_…` test checks the fixed
//! behaviour; the former `obs_…` tests are `p5v7_n1_…` tests of the fixed behaviour (one black
//! report that fails is sent again, a zone whose black fails twice is not applied, random sessions
//! never apply a zone without a colour; the last one is long and ignored).

#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::color::Rgb;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, UsbDevice};
use crate::openrgb::protocol::testing::TestController;
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;
const BLUE: Rgb = [0, 0, 255];

// ================================================================================================
// Gigabyte RGB Fusion 2: a simulated ITE controller (as in attempts 5 and 6, reduced to what these
// tests need) with a counter of reports that fail ("the device stalled") before they reach it.
// ================================================================================================

#[derive(Debug)]
struct Ite {
    /// Effect registers of the fixed zones and what each zone shows.
    effects: [Option<Rgb>; 8],
    shown: [Option<Rgb>; 8],
    /// Effect registers the host wrote (in any session).
    host_written: [bool; 8],
    mode: u8,
    counts: [u8; 3],
    reply: Option<[u8; 64]>,
    /// Reports that fail before they reach the controller (counted down).
    fail: usize,
    /// Every accepted report.
    commands: Vec<Vec<u8>>,
    violations: Vec<String>,
}

impl Ite {
    fn new() -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            effects: [Some(BLUE); 8],
            shown: [Some(BLUE); 8],
            host_written: [false; 8],
            mode: 0,
            counts: [0; 3],
            reply: None,
            fail: 0,
            commands: Vec::new(),
            violations: Vec::new(),
        }))
    }

    fn info(&self) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0xCC;
        r[1] = 0x01;
        r[4..8].copy_from_slice(&[1, 0, 2, 3]);
        r[8..11].copy_from_slice(&self.counts);
        let name = b"IT8297BX-GBX570";
        r[12..12 + name.len()].copy_from_slice(name);
        r[44..48].copy_from_slice(&[2, 0, 1, 0]);
        r[48..52].copy_from_slice(&[2, 0, 1, 0]);
        r[56..60].copy_from_slice(&0x0130_005F_u32.to_le_bytes());
        r
    }
}

impl SimDevice for Ite {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if self.fail > 0 {
            self.fail -= 1;
            return Err(io::Error::other("the device stalled"));
        }
        let zeros = |from: usize| data[from..].iter().all(|b| *b == 0);
        let command = data[1];
        let ok = data.len() == 64
            && data[0] == 0xCC
            && match command {
                0x60 => {
                    self.reply = Some(self.info());
                    zeros(2)
                }
                0x20..=0x27 => {
                    let z = usize::from(command - 0x20);
                    self.effects[z] = Some([data[16], data[15], data[14]]);
                    self.host_written[z] = true;
                    true
                }
                0x28 => {
                    let mask = u32::from_le_bytes([data[2], data[3], data[4], data[5]]);
                    for z in (0..8).filter(|z| mask & (1 << z) != 0) {
                        if !self.host_written[z] {
                            self.violations.push(format!("zone {z} applied without a colour"));
                        }
                        self.shown[z] = self.effects[z];
                    }
                    mask != 0 && mask <= 0xFF
                }
                0x32 => {
                    self.mode = data[2];
                    true
                }
                0x34 => {
                    self.counts.copy_from_slice(&data[2..5]);
                    true
                }
                0x58 | 0x59 => true,
                _ => false,
            };
        if !ok {
            self.violations.push(format!("refused: {:02x?}", &data[..data.len().min(8)]));
            return Err(io::Error::other("refused"));
        }
        self.commands.push(data.to_vec());
        Ok(())
    }

    fn get_feature(&mut self, _id: u8) -> io::Result<Vec<u8>> {
        self.reply.take().map(|r| r.to_vec()).ok_or_else(|| io::Error::other("nothing requested"))
    }
}

/// The owner's board: X570 AORUS ELITE (fixed zones LED1, LED2, LED4, LED5).
struct EliteBus(SimBus);

impl HidBus for EliteBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        self.0.devices(filter)
    }

    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        self.0.usb_devices()
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        self.0.open(device)
    }

    fn mainboard(&self) -> Option<String> {
        Some("X570 AORUS ELITE".into())
    }
}

fn elite_manager(c: &Arc<Mutex<Ite>>) -> DeviceManager {
    let collection = HidDevice {
        vid: 0x048D,
        pid: 0x8297,
        usage_page: 0xFF89,
        usage: 0xCC,
        product: "ITE Device(8595)".into(),
        feature_len: 64,
        path: r"\\?\hid#vid_048d&pid_8297&col02#6&2b3c4d5e&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}".into(),
        ..HidDevice::default()
    };
    let sim = SimBus { hid: vec![(collection, c.clone())], usb: Vec::new() };
    let cfg = config(json!({
        "enabled": true, "fps": 60, "openrgb": { "enabled": false },
        "devices": [{ "name": "Mainboard", "backend": "gigabyte-fusion2", "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(EliteBus(sim)));
    DeviceManager::with_timing(&cfg, timing)
}

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const FIXED: [usize; 4] = [0, 1, 3, 4];

/// P5v7-N1 (seen in a test run, scenario 12 of the random sessions: "zone 0 applied without a
/// colour"): `Session::restore` sent `apply(fixed_touched)` even when the black `static_color` of
/// a zone failed, and `write_fixed` marked a zone as touched *before* its colour report was sent.
/// A controller whose first colour reports for LED1 all fail (three in a row end the session) and
/// whose black report at the hand-back fails as well got an apply for LED1, whose effect register
/// the host never wrote. Deterministic here: the next four reports fail once the session is
/// connected. Now LED1 is not touched (no colour was sent) and gets no apply.
#[test]
fn p5v7_n1_the_hand_back_applies_no_zone_whose_black_was_refused() {
    let c = Ite::new();
    let mut m = elite_manager(&c);
    wait_state(&m, "Mainboard", ConnectionState::Connected);
    // Three colour reports for LED1 fail (MAX_FAILED ends the session), then the black of the
    // hand-back for LED1; the apply that follows reaches the controller.
    c.lock().unwrap().fail = 4;
    wait_for("the reconnect and red on every fixed zone", T, || {
        m.render(&|_, _| RED, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let s = c.lock().unwrap();
        (s.fail == 0 && FIXED.iter().all(|&z| s.shown[z] == Some([255, 0, 0]))).then_some(())
    });
    m.shutdown();
    let s = c.lock().unwrap();
    eprintln!("violations: {:?}", s.violations);
    assert!(s.violations.is_empty(), "{:?}", s.violations);
    assert!(FIXED.iter().all(|&z| s.shown[z] == Some([0, 0, 0])), "{:?}", s.shown);
}

/// The consequence at shutdown: the hand-back promises dark fixed zones ("the fixed zones Tessera
/// drove go dark"). A black report that fails once is sent again, so every zone goes dark.
#[test]
fn p5v7_n1_one_failed_black_report_at_shutdown_is_sent_again() {
    let c = Ite::new();
    let mut m = elite_manager(&c);
    wait_for("red on every fixed zone", T, || {
        m.render(&|_, _| RED, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let s = c.lock().unwrap();
        FIXED.iter().all(|&z| s.shown[z] == Some([255, 0, 0])).then_some(())
    });
    c.lock().unwrap().fail = 1;
    m.shutdown();
    let s = c.lock().unwrap();
    let shown: Vec<Option<Rgb>> = FIXED.iter().map(|&z| s.shown[z]).collect();
    eprintln!("after the hand-back: {shown:?}");
    assert_eq!(shown, [Some([0, 0, 0]); 4]);
    assert_eq!(s.mode, 0);
    assert!(s.violations.is_empty(), "{:?}", s.violations);
}

/// A black report that fails twice: that zone is left out of the apply (it keeps Tessera's last
/// colour, as `docs/rgb.md` says), the others go dark, and nothing but lighting commands is sent.
#[test]
fn p5v7_n1_a_zone_whose_black_fails_twice_is_not_applied() {
    let c = Ite::new();
    let mut m = elite_manager(&c);
    wait_for("red on every fixed zone", T, || {
        m.render(&|_, _| RED, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let s = c.lock().unwrap();
        FIXED.iter().all(|&z| s.shown[z] == Some([255, 0, 0])).then_some(())
    });
    let before = {
        let mut s = c.lock().unwrap();
        s.fail = 2;
        s.commands.len()
    };
    m.shutdown();
    let s = c.lock().unwrap();
    let shown: Vec<Option<Rgb>> = FIXED.iter().map(|&z| s.shown[z]).collect();
    eprintln!("after the hand-back: {shown:?}");
    assert_eq!(shown, [Some([255, 0, 0]), Some([0, 0, 0]), Some([0, 0, 0]), Some([0, 0, 0])]);
    assert_eq!(s.mode, 0);
    assert!(s.violations.is_empty(), "{:?}", s.violations);
    // The hand-back: black for LED2, LED4 and LED5 and one apply without LED1 (no D_LED header is
    // driven, so the mode is not sent).
    let sent: Vec<u8> = s.commands[before..].iter().map(|c| c[1]).collect();
    assert_eq!(sent, [0x21, 0x23, 0x24, 0x28], "{:02x?}", s.commands[before..].to_vec());
    assert_eq!(s.commands[before + 3][2], 0b1_1010, "LED1 is not applied");
}

/// The random sessions of attempt 5 with many more seeds than the regular test
/// (`review_p5a5`): no violation at all, in particular no apply of a zone without a colour after
/// a failed black (P5v7-N1). Ignored: takes about a minute. Run with `--ignored`.
#[test]
#[ignore = "long: about a minute"]
fn p5v7_n1_random_sessions_never_apply_a_zone_without_a_colour() {
    let mut seen = Vec::new();
    for seed in 0..120u64 {
        let c = Ite::new();
        let mut m = elite_manager(&c);
        let mut rng = 0x9E37_79B9_7F4A_7C15_u64 ^ (seed << 17);
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(250) {
            match next() % 12 {
                0 => m.all_off(),
                1 => c.lock().unwrap().fail = 1 + (next() % 4) as usize,
                _ => {
                    let k = next();
                    let v = f32::from((k & 0xFF) as u8) / 255.0;
                    m.render(&move |x, _| [v, x, 0.2], 1.0);
                }
            }
            std::thread::sleep(Duration::from_millis(2 + next() % 8));
        }
        c.lock().unwrap().fail = 0;
        m.shutdown();
        let s = c.lock().unwrap();
        if !s.violations.is_empty() {
            seen.push((seed, s.violations.clone()));
        }
    }
    assert!(seen.is_empty(), "seeds with violations: {seen:?}");
}

// ================================================================================================
// P5v6-N2: the owner's PC with OpenRGB for RAM and graphics card and the native devices
// ================================================================================================

/// A simulated device that answers nothing.
struct Silent;

impl SimDevice for Silent {}

fn interface(vid: u16, pid: u16, manufacturer: &str, product: &str, usage: (u16, u16), mi: u8) -> HidDevice {
    HidDevice {
        vid,
        pid,
        usage_page: usage.0,
        usage: usage.1,
        interface: Some(mi),
        manufacturer: manufacturer.into(),
        product: product.into(),
        path: format!(
            r"\\?\hid#vid_{vid:04x}&pid_{pid:04x}&mi_{mi:02x}#7&1&0&0000#{{4d1e55b2-f16f-11cf-88cb-001111000030}}"
        ),
        ..HidDevice::default()
    }
}

/// Records which ids the HID bus was asked for (only the simulated bus is asked).
struct RecordingBus {
    sim: SimBus,
    asked: Arc<Mutex<Vec<HidFilter>>>,
}

impl HidBus for RecordingBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        self.asked.lock().unwrap().push(filter.clone());
        self.sim.devices(filter)
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        self.sim.open(device)
    }
}

/// The owner's set-up (as far as OpenRGB may list it with its detectors left on): two identical
/// Trident Z Neo sticks and the RTX 2070 SUPER over I2C, the QuadCast S (`028c` and `0294`), the
/// Fusion 2 controller, the H115i Platinum and the Kone Aimo 16K over HID. Natively configured:
/// microphone, mainboard, cooler and mouse without `match`, the keyboard with `match = "gmmk"`.
/// Only RAM and graphics card are added; every HID controller is left out (disabled, warned), and
/// the bus was only asked for the HID ids OpenRGB names (no I2C device).
#[test]
fn ok_owners_pc_keeps_ram_and_gpu_and_leaves_out_the_native_devices() {
    let guid = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let hid = |name: &str, vid: u16, pid: u16, mi: u8| TestController {
        location: format!(r"HID: \\?\hid#vid_{vid:04x}&pid_{pid:04x}&mi_{mi:02x}#7&1&0&0000#{guid}"),
        ..TestController::new(name, &[("Z", 2)])
    };
    let i2c = |name: &str, at: &str, leds: u32| TestController {
        location: format!("I2C: {at}"),
        ..TestController::new(name, &[("Z", leds)])
    };
    let server = MockOpenRgb::start(
        vec![
            i2c("G.Skill Trident Z Neo", "PIIX4 SMBus at 0x0B00, address 0x58", 4),
            i2c("G.Skill Trident Z Neo", "PIIX4 SMBus at 0x0B00, address 0x59", 5),
            i2c("Gigabyte RTX 2070 SUPER", "NVidia NvAPI I2C on GPU: 0, address 0x47", 6),
            hid("HyperX Quadcast S", 0x03f0, 0x028c, 0),
            hid("HyperX Quadcast S", 0x03f0, 0x0294, 0),
            TestController {
                location: format!(r"HID: \\?\hid#vid_048d&pid_8297&col02#6&2b3c4d5e&0&0001#{guid}"),
                ..TestController::new("X570 AORUS ELITE", &[("Z", 2)])
            },
            hid("Corsair Hydro H115i Platinum", 0x1b1c, 0x0c17, 0),
            hid("ROCCAT Kone Aimo 16K", 0x1e7d, 0x2e2c, 0),
        ],
        Some(4),
    );
    let silent: SimHandle = Arc::new(Mutex::new(Silent));
    let bus = SimBus {
        hid: vec![
            (interface(0x03f0, 0x028c, "HP, Inc", "HyperX QuadCast S", (0xff90, 0xff00), 0), silent.clone()),
            (interface(0x03f0, 0x0294, "HP, Inc", "HyperX QuadCast S", (0x000c, 0x0001), 0), silent.clone()),
            (interface(0x048d, 0x8297, "", "ITE Device(8595)", (0xff89, 0x00cc), 0), silent.clone()),
            (interface(0x1b1c, 0x0c17, "Corsair", "H115i Platinum", (0xff00, 0x0001), 0), silent.clone()),
            (interface(0x1e7d, 0x2e2c, "ROCCAT", "Kone Aimo 16K", (0xff00, 0x0001), 0), silent.clone()),
            (interface(0x320f, 0x505a, "Glorious", "GMMK V2 96 ISO", (0xff60, 0x0061), 1), silent),
        ],
        usb: Vec::new(),
    };
    let asked = Arc::new(Mutex::new(Vec::new()));
    let cfg = config(json!({
        "enabled": true,
        "fps": 60,
        "openrgb": { "host": "localhost", "port": server.port(), "auto_add": true },
        "devices": [
            { "name": "Mic", "backend": "hyperx-mic" },
            { "name": "Board", "backend": "gigabyte-fusion2" },
            { "name": "Cooler", "backend": "corsair-hydro" },
            { "name": "Mouse", "backend": "roccat" },
            { "name": "Keys", "backend": "qmk", "match": "gmmk" },
        ]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(RecordingBus { sim: bus, asked: asked.clone() }));
    let mut m = DeviceManager::with_timing(&cfg, timing);
    let seen = wait_for("the OpenRGB entries", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let list: Vec<(String, ConnectionState, Option<u32>)> = m
            .devices()
            .into_iter()
            .filter(|d| d.backend == tessera_config::fx::RgbBackend::Openrgb)
            .map(|d| (d.name, d.state, d.led_count))
            .collect();
        let settled = list.iter().all(|(_, s, _)| matches!(s, ConnectionState::Connected | ConnectionState::Disabled));
        (list.len() == 8 && settled).then_some(list)
    });
    m.shutdown();
    eprintln!("{seen:?}");
    let added: Vec<(&str, Option<u32>)> =
        seen.iter().filter(|(_, s, _)| *s == ConnectionState::Connected).map(|(n, _, l)| (n.as_str(), *l)).collect();
    assert_eq!(
        added,
        [
            ("G.Skill Trident Z Neo", Some(4)),
            ("G.Skill Trident Z Neo #2", Some(5)),
            ("Gigabyte RTX 2070 SUPER", Some(6))
        ]
    );
    assert_eq!(seen.iter().filter(|(_, s, _)| *s == ConnectionState::Disabled).count(), 5);
    // The OpenRGB worker asks once per vendor for exactly the product ids its controllers name
    // (the native backends ask with a usage page or for a vendor without product ids).
    let ids: Vec<(Option<u16>, Vec<u16>)> = asked
        .lock()
        .unwrap()
        .iter()
        .filter(|f| f.usage_page.is_none() && f.usage.is_none() && f.interface.is_none() && !f.pids.is_empty())
        .map(|f| (f.vid, f.pids.clone()))
        .collect();
    eprintln!("asked for product ids: {ids:04x?}");
    assert_eq!(
        ids,
        [
            (Some(0x03f0), vec![0x028c, 0x0294]),
            (Some(0x048d), vec![0x8297]),
            (Some(0x1b1c), vec![0x0c17]),
            (Some(0x1e7d), vec![0x2e2c])
        ]
    );
}

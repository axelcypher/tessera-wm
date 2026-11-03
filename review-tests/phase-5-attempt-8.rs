//! Review phase 5, attempt 8 (`docs/reviews/phase-5-attempt-8.md`): the hand-back of Gigabyte
//! RGB Fusion 2 after `7fade73` (P5v7-N1) when the *apply* report fails, alone or together with
//! a black report, on the owner's board (X570 AORUS ELITE, ITE 048d:8297, fixed zones LED1, LED2,
//! LED4, LED5).
//!
//! Crate-internal, on a simulated HID bus (nothing reaches a real device). To run:
//!
//! ```text
//! cp review-tests/phase-5-attempt-8.rs crates/rgb/src/tests/review_p5a8.rs
//! echo 'mod review_p5a8;' >> crates/rgb/src/tests/mod.rs
//! cargo +1.97.0 test -p tessera-rgb review_p5a8 -- --nocapture
//! rm crates/rgb/src/tests/review_p5a8.rs; git checkout crates/rgb/src/tests/mod.rs
//! ```

#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::DeviceManager;
use crate::color::Rgb;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, UsbDevice};

const BLUE: Rgb = [0, 0, 255];
const RED: [f32; 3] = [1.0, 0.0, 0.0];
const FIXED: [usize; 4] = [0, 1, 3, 4];

/// The ITE controller of `review_p5a7`, failing selected reports: `fail` holds command bytes;
/// the next report with the command at its front fails (before it reaches the controller).
#[derive(Debug)]
struct Ite {
    effects: [Option<Rgb>; 8],
    shown: [Option<Rgb>; 8],
    host_written: [bool; 8],
    mode: u8,
    counts: [u8; 3],
    reply: Option<[u8; 64]>,
    fail: VecDeque<u8>,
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
            fail: VecDeque::new(),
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
        if self.fail.front() == Some(&data[1]) {
            self.fail.pop_front();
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

fn red_everywhere(c: &Arc<Mutex<Ite>>) -> DeviceManager {
    let mut m = elite_manager(c);
    wait_for("red on every fixed zone", WAIT, || {
        m.render(&|_, _| RED, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let s = c.lock().unwrap();
        FIXED.iter().all(|&z| s.shown[z] == Some([255, 0, 0])).then_some(())
    });
    m
}

/// The hand-back after `failures` (command bytes, in order): what the fixed zones show, the
/// commands sent from the start of the hand-back, and the violations of the simulation.
fn hand_back(failures: &[u8]) -> (Vec<Option<Rgb>>, Vec<u8>, Vec<String>) {
    let c = Ite::new();
    let m = red_everywhere(&c);
    let before = {
        let mut s = c.lock().unwrap();
        s.fail = failures.iter().copied().collect();
        s.commands.len()
    };
    m.shutdown();
    let s = c.lock().unwrap();
    let shown = FIXED.iter().map(|&z| s.shown[z]).collect();
    let sent = s.commands[before..].iter().map(|c| c[1]).collect();
    (shown, sent, s.violations.clone())
}

/// The apply of the hand-back fails once: it is sent again, every fixed zone goes dark.
#[test]
fn ok_p5a8_a_failed_apply_at_the_hand_back_is_sent_again() {
    let (shown, sent, violations) = hand_back(&[0x28]);
    eprintln!("apply fails once: {shown:?}, sent {sent:02x?}");
    assert_eq!(shown, [Some([0, 0, 0]); 4]);
    assert_eq!(sent, [0x20, 0x21, 0x23, 0x24, 0x28]);
    assert!(violations.is_empty(), "{violations:?}");
}

/// A black report and then the apply fail once each: both are sent again, every zone goes dark.
#[test]
fn ok_p5a8_a_failed_black_and_a_failed_apply_are_both_sent_again() {
    let (shown, sent, violations) = hand_back(&[0x21, 0x28]);
    eprintln!("black of LED2 and the apply fail once: {shown:?}, sent {sent:02x?}");
    assert_eq!(shown, [Some([0, 0, 0]); 4]);
    assert!(violations.is_empty(), "{violations:?}");
}

/// The apply fails twice: the zones keep Tessera's last colour (their registers hold black but
/// were not switched); only lighting commands were sent. Pinned behaviour: the docs name the
/// case of a black refused twice, not that of the apply.
#[test]
fn obs_p5a8_an_apply_refused_twice_keeps_the_last_colours() {
    let (shown, sent, violations) = hand_back(&[0x28, 0x28]);
    eprintln!("apply fails twice: {shown:?}, sent {sent:02x?}");
    assert_eq!(shown, [Some([255, 0, 0]); 4]);
    assert_eq!(sent, [0x20, 0x21, 0x23, 0x24]);
    assert!(violations.is_empty(), "{violations:?}");
}

/// The first colour report of LED2 fails during an ordinary frame (LED1 went out before it): the
/// frame is sent again with the next update, and the hand-back darkens all four zones without an
/// apply of a zone the host never wrote.
#[test]
fn ok_p5a8_a_colour_report_failing_mid_frame_is_harmless() {
    let c = Ite::new();
    c.lock().unwrap().fail = VecDeque::from([0x21]);
    let m = red_everywhere(&c);
    m.shutdown();
    let s = c.lock().unwrap();
    let shown: Vec<Option<Rgb>> = FIXED.iter().map(|&z| s.shown[z]).collect();
    assert_eq!(shown, [Some([0, 0, 0]); 4]);
    assert!(s.violations.is_empty(), "{:?}", s.violations);
}

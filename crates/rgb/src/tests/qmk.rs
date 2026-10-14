//! The QMK backend against simulated keyboards that behave like the firmware module
//! (`firmware/qmk/tessera_rgb.c`).

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::support::*;
use crate::color::Rgb;
use crate::qmk::{BusHandle, HidBus, HidDevice, HidLink, PER_PACKET, REPORT_LEN, Report};
use crate::{ConnectionState, DeviceManager};

const T: Duration = Duration::from_secs(5);

/// The state of a simulated keyboard.
#[derive(Debug, Default)]
struct Keyboard {
    /// LED positions (QMK units).
    points: Vec<(u8, u8)>,
    /// Whether it has the module in its firmware.
    module: bool,
    colors: Vec<Rgb>,
    /// Showing the received colours (direct mode).
    direct: bool,
    releases: usize,
    set_reports: usize,
    replies: VecDeque<Report>,
}

impl Keyboard {
    fn new(leds: usize) -> Arc<Mutex<Self>> {
        // Two rows across the full QMK width.
        let points = (0..leds)
            .map(|i| {
                let row = i % 2;
                let col = i / 2;
                let cols = leds.div_ceil(2).max(2) - 1;
                (u8::try_from(col * 224 / cols).unwrap(), u8::try_from(row * 64).unwrap())
            })
            .collect();
        Arc::new(Mutex::new(Self { points, module: true, colors: vec![[0; 3]; leds], ..Self::default() }))
    }

    /// The firmware module's reaction to a report.
    fn receive(&mut self, r: &Report) {
        if !self.module {
            return;
        }
        let count = u16::try_from(self.points.len()).unwrap();
        match r[0] {
            0xE0 if r[1..4] == *b"TSR" => {
                let mut reply = [0; REPORT_LEN];
                reply[..8].copy_from_slice(&[
                    0xE0,
                    b'T',
                    b'S',
                    b'R',
                    1,
                    count.to_le_bytes()[0],
                    count.to_le_bytes()[1],
                    9,
                ]);
                self.replies.push_back(reply);
            }
            0xE1 => {
                let start = usize::from(u16::from_le_bytes([r[1], r[2]]));
                let mut reply = [0; REPORT_LEN];
                reply[..3].copy_from_slice(&r[..3]);
                let mut n = 0;
                while n < PER_PACKET && start + n < self.points.len() {
                    let (x, y) = self.points[start + n];
                    reply[4 + n * 3..7 + n * 3].copy_from_slice(&[x, y, 4]);
                    n += 1;
                }
                reply[3] = u8::try_from(n).unwrap();
                self.replies.push_back(reply);
            }
            0xE2 => {
                let start = usize::from(u16::from_le_bytes([r[1], r[2]]));
                for i in 0..usize::from(r[3]).min(PER_PACKET) {
                    if let Some(c) = self.colors.get_mut(start + i) {
                        c.copy_from_slice(&r[4 + i * 3..7 + i * 3]);
                    }
                }
                self.direct = true;
                self.set_reports += 1;
            }
            0xE3 => {
                self.direct = false;
                self.releases += 1;
            }
            _ => {}
        }
    }
}

struct Link(Arc<Mutex<Keyboard>>);

impl HidLink for Link {
    fn write(&mut self, report: &Report) -> io::Result<()> {
        self.0.lock().unwrap().receive(report);
        Ok(())
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<Report>> {
        if let Some(r) = self.0.lock().unwrap().replies.pop_front() {
            return Ok(Some(r));
        }
        std::thread::sleep(timeout.min(Duration::from_millis(5)));
        Ok(None)
    }
}

/// Simulated HID devices: (device, keyboard).
struct Bus(Vec<(HidDevice, Arc<Mutex<Keyboard>>)>);

impl HidBus for Bus {
    fn devices(&self) -> io::Result<Vec<HidDevice>> {
        Ok(self.0.iter().map(|(d, _)| d.clone()).collect())
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        let (_, k) = self.0.iter().find(|(d, _)| d == device).ok_or_else(|| io::Error::other("gone"))?;
        Ok(Box::new(Link(k.clone())))
    }
}

fn device(pid: u16, product: &str) -> HidDevice {
    HidDevice { path: format!("hid#{pid}"), vid: 0xFEED, pid, manufacturer: "Keebs".into(), product: product.into() }
}

fn qmk_manager(bus: Bus, extra: Value) -> DeviceManager {
    let mut d = json!({
        "name": "Keyboard", "backend": "qmk",
        "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
    });
    for (k, v) in extra.as_object().unwrap() {
        d[k] = v.clone();
    }
    let cfg = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [d] }));
    let mut timing = fast_timing();
    timing.qmk_bus = BusHandle(Arc::new(bus));
    DeviceManager::with_timing(&cfg, timing)
}

#[test]
fn every_key_gets_the_colour_at_its_position() {
    let kb = Keyboard::new(20);
    let mut m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), kb.clone())]), json!({}));
    wait_for("the keyboard to show a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        let k = kb.lock().unwrap();
        (k.direct && k.colors.iter().any(|c| *c != [0; 3])).then_some(())
    });
    let s = status(&m, "Keyboard");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(20)));
    let colors = kb.lock().unwrap().colors.clone();
    // Red follows x: the left keys (LEDs 0/1) are less red than the right ones (18/19).
    assert!(colors[0][0] < colors[18][0], "{colors:?}");
    // Green follows y: the lower row (odd LEDs) is greener than the upper one.
    assert!(colors[1][1] > colors[0][1], "{colors:?}");
    // The keyboard shows its own effect again when Tessera stops.
    m.shutdown();
    let k = kb.lock().unwrap();
    assert!(!k.direct && k.releases >= 1, "the LEDs were not given back");
}

#[test]
fn unchanged_frames_send_nothing_until_the_keepalive() {
    let kb = Keyboard::new(30);
    let mut m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), kb.clone())]), json!({}));
    let solid = |_: f32, _: f32| [0.2, 0.4, 0.6];
    wait_for("the first frame", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        kb.lock().unwrap().direct.then_some(())
    });
    std::thread::sleep(Duration::from_millis(100));
    let before = kb.lock().unwrap().set_reports;
    for _ in 0..20 {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(kb.lock().unwrap().set_reports, before, "identical frames were sent again");
    // The keepalive (well below the firmware's 2.5 s timeout) repeats the whole frame.
    wait_for("the keepalive", Duration::from_millis(1600), || {
        (kb.lock().unwrap().set_reports >= before + 30usize.div_ceil(PER_PACKET)).then_some(())
    });
}

#[test]
fn match_selects_a_keyboard_by_id_or_name() {
    let corne = Keyboard::new(10);
    let planck = Keyboard::new(12);
    let bus = || Bus(vec![(device(0x6060, "Corne"), corne.clone()), (device(0x6061, "Planck"), planck.clone())]);
    for matcher in ["feed:6061", "planck"] {
        let mut m = qmk_manager(bus(), json!({ "match": matcher }));
        wait_for("the Planck", T, || {
            m.render(&gradient, 1.0);
            std::thread::sleep(Duration::from_millis(2));
            planck.lock().unwrap().direct.then_some(())
        });
        assert_eq!(status(&m, "Keyboard").led_count, Some(12));
        assert!(!corne.lock().unwrap().direct, "the Corne was driven too");
        m.shutdown();
    }
}

#[test]
fn a_keyboard_without_the_module_is_reported() {
    let plain = Keyboard::new(10);
    plain.lock().unwrap().module = false;
    let m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), plain)]), json!({}));
    let error = wait_for("the failure", T, || {
        let s = status(&m, "Keyboard");
        (s.state == ConnectionState::Failed).then_some(s.error)
    });
    let error = error.unwrap_or_default();
    assert!(error.contains("module"), "{error}");

    let none = qmk_manager(Bus(Vec::new()), json!({ "match": "corne" }));
    let error = wait_for("the failure", T, || {
        let s = status(&none, "Keyboard");
        (s.state == ConnectionState::Failed).then_some(s.error)
    });
    assert!(error.unwrap_or_default().contains("no QMK keyboard matching 'corne'"));
}

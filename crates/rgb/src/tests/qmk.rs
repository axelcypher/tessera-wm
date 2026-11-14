//! The QMK backend against simulated keyboards that behave like the firmware module
//! (`firmware/qmk/tessera_rgb.c`).

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::*;
use crate::color::Rgb;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink};
use crate::qmk::{KEEPALIVE, PER_PACKET, REPORT_LEN, Report};
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;

/// The state of a simulated keyboard.
#[derive(Debug, Default)]
struct Keyboard {
    /// LED positions (QMK units).
    points: Vec<(u8, u8)>,
    /// Whether it has the module in its firmware.
    module: bool,
    /// It has SignalRGB's module instead of Tessera's.
    signalrgb: bool,
    /// SignalRGB: its mode is on.
    srgb_mode: bool,
    /// SignalRGB: the mode was switched off (the saved effect reloaded).
    srgb_disables: usize,
    colors: Vec<Rgb>,
    /// Showing the received colours (direct mode).
    direct: bool,
    releases: usize,
    set_reports: usize,
    /// When the last colour report came.
    last_report: Option<Instant>,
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
        if self.signalrgb {
            self.receive_signalrgb(r);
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
                self.last_report = Some(Instant::now());
            }
            0xE3 => {
                self.direct = false;
                self.releases += 1;
            }
            _ => {}
        }
    }

    /// SignalRGB's module (SRGBmods/QMK_Community_Module, protocol 1.0.6).
    fn receive_signalrgb(&mut self, r: &Report) {
        let mut reply = [0; REPORT_LEN];
        match r[0] {
            0x22 => {
                reply[..4].copy_from_slice(&[0x22, 1, 0, 6]);
                self.replies.push_back(reply);
            }
            0x27 => {
                reply[..2].copy_from_slice(&[0x27, u8::try_from(self.colors.len()).unwrap()]);
                self.replies.push_back(reply);
            }
            0x25 => self.srgb_mode = true,
            0x26 => {
                self.srgb_mode = false;
                self.srgb_disables += 1;
            }
            0x24 => {
                let (index, n) = (usize::from(r[1]), usize::from(r[2]));
                assert!(n < 10 && index + n <= self.colors.len(), "the module would refuse {index}+{n}");
                assert!(self.srgb_mode, "colours streamed before the SignalRGB mode was switched on");
                for i in 0..n {
                    self.colors[index + i].copy_from_slice(&r[3 + i * 3..6 + i * 3]);
                }
                self.direct = true;
                self.set_reports += 1;
            }
            _ => {}
        }
    }
}

struct Link(Arc<Mutex<Keyboard>>);

impl HidLink for Link {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_eq!((data.len(), data[0]), (REPORT_LEN + 1, 0), "report id 0, then the 32-byte report");
        self.0.lock().unwrap().receive(&data[1..].try_into().unwrap());
        Ok(())
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if let Some(r) = self.0.lock().unwrap().replies.pop_front() {
            let mut report = vec![0];
            report.extend_from_slice(&r);
            return Ok(Some(report));
        }
        std::thread::sleep(timeout.min(Duration::from_millis(5)));
        Ok(None)
    }
}

/// Simulated HID devices: (device, keyboard).
struct Bus(Vec<(HidDevice, Arc<Mutex<Keyboard>>)>);

impl HidBus for Bus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        Ok(self.0.iter().map(|(d, _)| d.clone()).filter(|d| filter.accepts(d)).collect())
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        let (_, k) = self.0.iter().find(|(d, _)| d == device).ok_or_else(|| io::Error::other("gone"))?;
        Ok(Box::new(Link(k.clone())))
    }
}

fn device(pid: u16, product: &str) -> HidDevice {
    HidDevice {
        path: format!("hid#{pid}"),
        vid: 0xFEED,
        pid,
        usage_page: 0xFF60,
        usage: 0x61,
        interface: Some(1),
        manufacturer: "Keebs".into(),
        product: product.into(),
        input_len: 33,
        output_len: 33,
        ..HidDevice::default()
    }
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
    timing.hid_bus = BusHandle(Arc::new(bus));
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
    let (before, last) = {
        let k = kb.lock().unwrap();
        (k.set_reports, k.last_report)
    };
    for _ in 0..20 {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let added = kb.lock().unwrap().set_reports - before;
    // The worker restarts the keepalive after its last report went out, so none is due before
    // KEEPALIVE after the keyboard got that report. On a loaded machine the loop above may take
    // longer: then only whole frames, at most one per KEEPALIVE since, may have come.
    let since = last.map_or(Duration::ZERO, |t| t.elapsed());
    if since < KEEPALIVE {
        assert_eq!(added, 0, "identical frames were sent again");
    } else {
        let frame = 30usize.div_ceil(PER_PACKET);
        let most = frame * (since.as_millis() / KEEPALIVE.as_millis()) as usize;
        assert!(
            added.is_multiple_of(frame) && added <= most,
            "{added} reports in {since:?}: identical frames were sent again"
        );
    }
    // The keepalive (well below the firmware's 2.5 s timeout) repeats the whole frame, also
    // while the same frame keeps arriving (a still screen, a paused source: P5v3-M1).
    wait_for("the keepalive", Duration::from_millis(1600), || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(20));
        (kb.lock().unwrap().set_reports >= before + 30usize.div_ceil(PER_PACKET)).then_some(())
    });
}

#[test]
fn signalrgb_keyboards_get_no_keepalive() {
    let kb = signalrgb_keyboard(12);
    let mut m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), kb.clone())]), json!({}));
    let solid = |_: f32, _: f32| [0.2, 0.4, 0.6];
    wait_for("the first frame", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        kb.lock().unwrap().direct.then_some(())
    });
    std::thread::sleep(Duration::from_millis(50));
    let before = kb.lock().unwrap().set_reports;
    // SignalRGB's module has no timeout: nothing is repeated, neither with nor without frames.
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(kb.lock().unwrap().set_reports, before, "SignalRGB's module got a keepalive");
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
fn only_the_raw_hid_interface_is_used() {
    let kb = Keyboard::new(10);
    let typing = Keyboard::new(10);
    // The keyboard collection of the same keyboard comes first; it must not be written to.
    let keys = HidDevice { usage_page: 0x01, usage: 0x06, interface: Some(0), ..device(0x6060, "Corne") };
    let mut m = qmk_manager(Bus(vec![(keys, typing.clone()), (device(0x6060, "Corne"), kb.clone())]), json!({}));
    wait_for("the keyboard to show a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        kb.lock().unwrap().direct.then_some(())
    });
    let t = typing.lock().unwrap();
    assert!(!t.direct && t.replies.is_empty() && t.set_reports == 0, "the keyboard collection was used");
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

fn signalrgb_keyboard(leds: usize) -> Arc<Mutex<Keyboard>> {
    let kb = Keyboard::new(leds);
    kb.lock().unwrap().signalrgb = true;
    kb
}

#[test]
fn a_keyboard_with_signalrgbs_module_is_driven_without_new_firmware() {
    let kb = signalrgb_keyboard(12);
    let mut m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), kb.clone())]), json!({}));
    wait_for("the keyboard to show a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        let k = kb.lock().unwrap();
        (k.direct && k.colors.iter().any(|c| *c != [0; 3])).then_some(())
    });
    assert_eq!(status(&m, "Keyboard").led_count, Some(12));
    // Without a layout file the LEDs form a row: red grows along it.
    let colors = kb.lock().unwrap().colors.clone();
    assert!(colors[0][0] < colors[11][0], "{colors:?}");
    // Stopping switches SignalRGB's mode off (the module has no timeout of its own).
    m.shutdown();
    let k = kb.lock().unwrap();
    assert!(!k.srgb_mode && k.srgb_disables >= 1, "the SignalRGB mode stayed on");
}

#[test]
fn the_layout_file_places_the_leds_of_a_signalrgb_keyboard() {
    let dir = std::env::temp_dir().join(format!("tessera-qmk-layout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("keyboard.json");
    // LED 0 sits on the right, LED 3 on the left (QMK's leniency: comments, trailing commas).
    std::fs::write(
        &file,
        r#"{
            // a split keyboard, "//" inside strings stays
            "keyboard_name": "test // board",
            "rgb_matrix": {
                "layout": [
                    {"matrix": [0, 3], "x": 224, "y": 32, "flags": 4},
                    {"matrix": [0, 2], "x": 150, "y": 32, "flags": 4},
                    {"matrix": [0, 1], "x": 75, "y": 32, "flags": 4}, /* thumb */
                    {"matrix": [0, 0], "x": 0, "y": 32, "flags": 4},
                ],
            },
        }"#,
    )
    .unwrap();
    let kb = signalrgb_keyboard(4);
    let path = file.to_string_lossy().into_owned();
    let mut m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), kb.clone())]), json!({ "layout_file": path }));
    wait_for("the keyboard to show a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        kb.lock().unwrap().direct.then_some(())
    });
    let colors = kb.lock().unwrap().colors.clone();
    assert!(colors[0][0] > colors[3][0], "LED 0 is on the right and must be redder: {colors:?}");
    m.shutdown();

    // A file of another keyboard (other LED count) is refused with a clear message.
    let other = signalrgb_keyboard(10);
    let m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), other)]), json!({ "layout_file": file.to_string_lossy() }));
    let failed = wait_for("the failure", T, || {
        let s = status(&m, "Keyboard");
        (s.state == ConnectionState::Failed).then_some(s)
    });
    assert!(failed.error.unwrap_or_default().contains("lists 4 LEDs, but the keyboard has 10"));
    // P5v12-M1: the file is the configuration's fault, not the keyboard's.
    assert_eq!(failed.problem, Some(crate::Problem::Config));
    // So is a file that is not there.
    let missing = dir.join("missing.json");
    let kb = signalrgb_keyboard(4);
    let m = qmk_manager(Bus(vec![(device(0x6060, "Corne"), kb)]), json!({ "layout_file": missing.to_string_lossy() }));
    let failed = wait_for("the failure", T, || {
        let s = status(&m, "Keyboard");
        (s.state == ConnectionState::Failed).then_some(s)
    });
    assert!(failed.error.unwrap_or_default().starts_with("layout_file '"), "{:?}", failed.problem);
    assert_eq!(failed.problem.map(crate::Problem::cause), Some(crate::Cause::Configuration));
    let _ = std::fs::remove_dir_all(&dir);
}

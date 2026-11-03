//! The Gigabyte RGB Fusion 2 backend against simulated controllers: every feature report is
//! checked byte by byte like the controller's firmware would read it, and every command outside
//! the lighting commands Tessera may use (no calibration, no flash write, no mode switches of
//! the firmware) is recorded as a violation that fails the test.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::*;
use crate::color::Rgb;
use crate::fusion2::{MIN_INTERVAL, REPORT_LEN};
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, UsbDevice};
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;
/// The colour reports of D_LED1–D_LED4.
const STRIPS: [u8; 4] = [0x58, 0x59, 0x62, 0x63];
/// Colour orders as (red, green, blue) positions: D_LED1 is GRB, D_LED2 RGB (see `info`).
const GRB: [usize; 3] = [1, 0, 2];
const RGB: [usize; 3] = [0, 1, 2];
const BGR: [usize; 3] = [2, 1, 0];

/// A simulated controller.
#[derive(Debug)]
struct Controller {
    pid: u16,
    /// The reply to the info request (its LED count classes are the current ones).
    info: [u8; REPORT_LEN],
    /// The reply to the 5711's colour order request.
    calibration: [u8; REPORT_LEN],
    reply: Option<[u8; REPORT_LEN]>,
    /// Static colours written per fixed zone, and those applied (shown).
    written: [Option<Rgb>; 8],
    shown: [Option<Rgb>; 8],
    applies: Vec<(Instant, u8)>,
    /// Which D_LED headers show the host's colours, and every value written.
    mode: u8,
    modes: Vec<u8>,
    counts: [u8; 3],
    count_writes: Vec<[u8; 3]>,
    /// The bytes received per D_LED header.
    strips: [Vec<u8>; 4],
    /// Every accepted report: command and, for colour reports, the byte offset.
    reports: Vec<(u8, u16)>,
    /// Reports the controller must never get.
    violations: Vec<String>,
    /// The next reports that fail.
    fail: usize,
    /// Commands whose next report fails (once each).
    fail_once: Vec<u8>,
    /// Every report fails (unplugged).
    dead: bool,
    /// Feature reports cannot be read.
    silent: bool,
}

/// An info reply: firmware 1.0.2.3, D_LED1 in GRB, D_LED2 in RGB order.
fn info(name: &str, counts: [u8; 3]) -> [u8; REPORT_LEN] {
    let mut r = [0u8; REPORT_LEN];
    // Byte 0 stays 0, as some 8297s answer.
    r[1] = 0x01;
    r[4..8].copy_from_slice(&[1, 0, 2, 3]);
    r[8..11].copy_from_slice(&counts);
    r[12..12 + name.len()].copy_from_slice(name.as_bytes());
    r[44..48].copy_from_slice(&[2, 0, 1, 0]);
    r[48..52].copy_from_slice(&[2, 1, 0, 0]);
    r
}

impl Controller {
    fn new(pid: u16) -> Arc<Mutex<Self>> {
        let mut calibration = [0u8; REPORT_LEN];
        calibration[0] = 0xCC;
        calibration[4..8].copy_from_slice(&[0, 1, 2, 0]); // D_LED3: BGR
        calibration[8..12].copy_from_slice(&[2, 0, 1, 0]); // D_LED4: GRB
        Arc::new(Mutex::new(Self {
            pid,
            info: info("IT8297BX-GBX570", [0; 3]),
            calibration,
            reply: None,
            written: [None; 8],
            shown: [None; 8],
            applies: Vec::new(),
            mode: 0,
            modes: Vec::new(),
            counts: [0; 3],
            count_writes: Vec::new(),
            strips: Default::default(),
            reports: Vec::new(),
            violations: Vec::new(),
            fail: 0,
            fail_once: Vec::new(),
            dead: false,
            silent: false,
        }))
    }

    /// The colours of D_LED header `strip` in colour `order`.
    fn strip(&self, strip: usize, order: [usize; 3]) -> Vec<Rgb> {
        let (leds, _) = self.strips[strip].as_chunks::<3>();
        leds.iter().map(|c| [c[order[0]], c[order[1]], c[order[2]]]).collect()
    }

    fn commands(&self) -> Vec<u8> {
        self.reports.iter().map(|(c, _)| *c).collect()
    }
}

impl SimDevice for Controller {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if self.dead {
            return Err(io::Error::other("the device is gone"));
        }
        if self.fail > 0 {
            self.fail -= 1;
            return Err(io::Error::other("the device stalled"));
        }
        if let Some(i) = self.fail_once.iter().position(|c| data.get(1) == Some(c)) {
            self.fail_once.remove(i);
            return Err(io::Error::other("the device stalled"));
        }
        if data.len() != REPORT_LEN || data[0] != 0xCC {
            self.violations.push(format!("a report of {} bytes starting {:02x?}", data.len(), &data[..2]));
            return Err(io::Error::other("bad report"));
        }
        let zeros = |from: usize| data[from..].iter().all(|b| *b == 0);
        let command = data[1];
        let mut offset = 0;
        let ok = match command {
            0x60 => {
                let mut reply = self.info;
                reply[8..11].copy_from_slice(&self.counts);
                self.reply = Some(reply);
                zeros(2)
            }
            0x61 => {
                self.reply = Some(self.calibration);
                self.pid == 0x5711 && zeros(2)
            }
            0x20..=0x27 => {
                let zone = usize::from(command - 0x20);
                self.written[zone] = Some([data[16], data[15], data[14]]);
                data[2..6] == (1u32 << zone).to_le_bytes()
                    && data[6..11].iter().all(|b| *b == 0)
                    && (data[11], data[12], data[13], data[17]) == (0x01, 0xFF, 0x00, 0x00)
                    && zeros(18)
            }
            0x28 => {
                let mask = u32::from_le_bytes([data[2], data[3], data[4], data[5]]);
                for zone in (0..8).filter(|z| mask & (1 << z) != 0) {
                    match self.written[zone] {
                        Some(c) => self.shown[zone] = Some(c),
                        None => self.violations.push(format!("zone {zone} applied without an effect")),
                    }
                }
                self.applies.push((Instant::now(), u8::try_from(mask).unwrap_or(0)));
                mask != 0 && mask <= 0xFF && zeros(6)
            }
            0x32 => {
                self.mode = data[2];
                self.modes.push(data[2]);
                zeros(3)
            }
            0x34 => {
                self.counts.copy_from_slice(&data[2..5]);
                self.count_writes.push(self.counts);
                zeros(5)
            }
            0x58 | 0x59 | 0x62 | 0x63 => {
                let strip = STRIPS.iter().position(|c| *c == command).unwrap();
                offset = u16::from_le_bytes([data[2], data[3]]);
                let n = usize::from(data[4]);
                let at = usize::from(offset);
                let bytes = &mut self.strips[strip];
                if bytes.len() < at + n {
                    bytes.resize(at + n, 0);
                }
                bytes[at..at + n].copy_from_slice(&data[5..5 + n]);
                (strip < 2 || self.pid == 0x5711)
                    && n > 0
                    && n <= 57
                    && n.is_multiple_of(3)
                    && at.is_multiple_of(3)
                    && zeros(5 + n)
            }
            _ => false,
        };
        if !ok {
            self.violations.push(format!("command {command:#04x}: {data:02x?}"));
            return Err(io::Error::other("refused"));
        }
        self.reports.push((command, offset));
        Ok(())
    }

    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        if id != 0xCC {
            self.violations.push(format!("read of report {id:#04x}"));
        }
        if self.dead || self.silent {
            return Err(io::Error::other("no reply"));
        }
        self.reply.take().map(|r| r.to_vec()).ok_or_else(|| io::Error::other("nothing requested"))
    }
}

/// Another collection of the controller, which must not be touched.
#[derive(Debug, Default)]
struct Untouched(usize);

impl SimDevice for Untouched {
    fn set_feature(&mut self, _data: &[u8]) -> io::Result<()> {
        self.0 += 1;
        Err(io::Error::other("not this collection"))
    }

    fn get_feature(&mut self, _id: u8) -> io::Result<Vec<u8>> {
        self.0 += 1;
        Err(io::Error::other("not this collection"))
    }
}

/// The simulated devices and the board's name.
struct Bus {
    sim: SimBus,
    board: Option<String>,
}

impl HidBus for Bus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        self.sim.devices(filter)
    }

    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        self.sim.usb_devices()
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        self.sim.open(device)
    }

    fn mainboard(&self) -> Option<String> {
        self.board.clone()
    }
}

fn collection(pid: u16, usage: u16, feature_len: u16) -> HidDevice {
    HidDevice {
        vid: 0x048D,
        pid,
        usage_page: 0xFF89,
        usage,
        product: "ITE Device(8595)".into(),
        feature_len,
        path: format!("hid#vid_048d&pid_{pid:04x}&usage_{usage:02x}"),
        ..HidDevice::default()
    }
}

fn manager_on(sim: SimBus, board: Option<&str>, devices: Value) -> DeviceManager {
    let cfg = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(Bus { sim, board: board.map(str::to_owned) }));
    DeviceManager::with_timing(&cfg, timing)
}

fn manager(controller: &Arc<Mutex<Controller>>, board: Option<&str>, devices: Value) -> DeviceManager {
    let pid = controller.lock().unwrap().pid;
    let sim = SimBus { hid: vec![(collection(pid, 0xCC, 64), controller.clone())], usb: Vec::new() };
    manager_on(sim, board, devices)
}

/// A device row on the canvas.
fn device(name: &str, zone: Option<&str>, led_count: Option<u32>, y: f32) -> Value {
    let mut d = json!({ "name": name, "backend": "gigabyte-fusion2", "x": 0.0, "y": y, "width": 1.0, "height": 0.1 });
    if let Some(zone) = zone {
        d["zone"] = json!(zone);
    }
    if let Some(n) = led_count {
        d["led_count"] = json!(n);
    }
    d
}

/// The gradient colour at the centre of LED `i` of `n` in a row at height `y` (row centre).
fn at(i: usize, n: usize, y: f32) -> Rgb {
    let x = (i as f32 + 0.5) / n as f32;
    [byte(x), byte(y), byte(0.4)]
}

/// Renders `sample` until `done` holds for the controller.
fn render_until(
    m: &mut DeviceManager,
    c: &Arc<Mutex<Controller>>,
    sample: &dyn Fn(f32, f32) -> [f32; 3],
    what: &str,
    done: impl Fn(&Controller) -> bool,
) {
    wait_for(what, T, || {
        m.render(sample, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        done(&c.lock().unwrap()).then_some(())
    });
}

#[test]
fn a_known_board_shows_every_zone_and_gets_it_back() {
    let c = Controller::new(0x8297);
    let devices = json!([
        device("Board", None, None, 0.0),
        device("Front", Some("D_LED1"), Some(30), 0.5),
        device("Top", Some("d_led2"), Some(40), 0.8),
    ]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    render_until(&mut m, &c, &gradient, "every zone", |c| {
        c.shown.iter().filter(|s| s.is_some()).count() == 4 && c.strips[0].len() == 90 && c.strips[1].len() == 120
    });
    let led_counts: Vec<Option<u32>> = ["Board", "Front", "Top"].iter().map(|n| status(&m, n).led_count).collect();
    assert_eq!(led_counts, [Some(4), Some(30), Some(40)]);
    assert!(m.devices().iter().all(|d| d.state == ConnectionState::Connected && d.error.is_none()));
    {
        let c = c.lock().unwrap();
        // The board's own zones: I/O cover, LED_CPU, PCIe accent, LED_C1/C2, left to right.
        let expected: Vec<Option<Rgb>> = vec![
            Some(at(0, 4, 0.05)),
            Some(at(1, 4, 0.05)),
            None,
            Some(at(2, 4, 0.05)),
            Some(at(3, 4, 0.05)),
            None,
            None,
            None,
        ];
        assert_eq!(c.shown.to_vec(), expected);
        assert_eq!(c.strip(0, GRB), (0..30).map(|i| at(i, 30, 0.55)).collect::<Vec<_>>());
        assert_eq!(c.strip(1, RGB), (0..40).map(|i| at(i, 40, 0.85)).collect::<Vec<_>>());
        // 40 LEDs need the 64-LED class on D_LED2; then both headers take the host's colours.
        assert_eq!(c.count_writes, [[0x10, 0, 0]]);
        assert_eq!(c.modes, [0x03]);
        let commands = c.commands();
        let first = |cmd: u8| commands.iter().position(|x| *x == cmd).unwrap();
        assert!(first(0x60) < first(0x34) && first(0x34) < first(0x32) && first(0x32) < first(0x58), "{commands:02x?}");
    }
    m.shutdown();
    let c = c.lock().unwrap();
    assert!(c.violations.is_empty(), "{:?}", c.violations);
    // The fixed zones go dark, the headers return to their own effect, the classes come back.
    assert_eq!(c.shown.iter().filter(|s| **s == Some([0; 3])).count(), 4, "{:?}", c.shown);
    assert_eq!((c.mode, c.counts), (0x00, [0; 3]));
    assert_eq!(c.applies.last().map(|a| a.1), Some(0b1_1011));
}

#[test]
fn unknown_boards_get_the_generic_layout() {
    for board in [None, Some("B650 SOMETHING NEW")] {
        let c = Controller::new(0x8297);
        let devices = json!([device("Board", None, None, 0.0), device("Seven", Some("LED7"), None, 0.5)]);
        let mut m = manager(&c, board, devices);
        render_until(&mut m, &c, &gradient, "the fixed zones", |c| c.shown.iter().flatten().count() == 6);
        assert_eq!(status(&m, "Board").led_count, Some(6));
        let error = wait_failure(&m, "Seven");
        assert!(error.contains("has no zone LED7") && error.contains("LED8"), "{error}");
        let c = c.lock().unwrap();
        assert_eq!(
            c.shown.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, true, true, true, true, false, false, true]
        );
        assert!(c.modes.is_empty() && c.count_writes.is_empty(), "no D_LED header is driven");
        assert!(c.violations.is_empty(), "{:?}", c.violations);
    }
}

#[test]
fn zones_that_cannot_be_driven_are_reported() {
    let c = Controller::new(0x8297);
    let devices = json!([
        device("Cover", Some("LED1"), None, 0.0),
        device("Three", Some("LED3"), None, 0.1),
        device("Strip", Some("D_LED1"), None, 0.2),
        device("Again", Some("led1"), None, 0.3),
        device("Bad", Some("ARGB1"), None, 0.4),
        device("Rest", None, None, 0.5),
    ]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    render_until(&mut m, &c, &gradient, "the I/O cover", |c| c.shown[0].is_some() && c.shown[4].is_some());
    assert_eq!(status(&m, "Cover").led_count, Some(1));
    assert_eq!(status(&m, "Rest").led_count, Some(3), "LED2, LED4 and LED5: LED1 has its own device");
    let error = |name: &str| status(&m, name).error.unwrap_or_default();
    assert!(error("Three").contains("has no zone LED3 on the X570 AORUS ELITE"), "{}", error("Three"));
    assert!(error("Three").contains("LED4 (PCIe accent)"), "{}", error("Three"));
    assert!(error("Strip").contains("D_LED1 needs led_count"), "{}", error("Strip"));
    assert_eq!(error("Again"), "zone LED1 of the Gigabyte Fusion 2 controller is already driven by device 'Cover'");
    assert!(error("Bad").starts_with("unknown zone 'ARGB1'"), "{}", error("Bad"));
    assert!(c.lock().unwrap().violations.is_empty());
}

#[test]
fn unchanged_colours_are_not_sent_and_updates_are_limited() {
    let c = Controller::new(0x8297);
    let devices = json!([device("Board", None, None, 0.0), device("Strip", Some("D_LED1"), Some(40), 0.5)]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    render_until(&mut m, &c, &red, "red", |c| c.shown[4] == Some([255, 0, 0]) && c.strip(0, GRB).len() == 40);
    std::thread::sleep(MIN_INTERVAL * 2);
    let before = c.lock().unwrap().reports.len();
    for _ in 0..20 {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(c.lock().unwrap().reports.len(), before, "the same colours were sent again");

    // Only the end of the strip changes: one colour report (LEDs 38 and 39), no fixed zone.
    let tip = |x: f32, _: f32| if x > 0.95 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    render_until(&mut m, &c, &tip, "the blue tip", |c| c.strip(0, GRB)[39] == [0, 0, 255]);
    std::thread::sleep(MIN_INTERVAL * 2);
    assert_eq!(c.lock().unwrap().reports[before..], [(0x58, 38 * 3)]);

    // Changing colours at 120 fps: at most one update per MIN_INTERVAL, and the last one
    // arrives although no frame follows it. The times are taken in the simulation; when two of
    // them came late on a loaded machine (`spaced` forgives one), the burst is sent again, up to
    // three times in all (a limit that lets updates through too soon fails every time).
    let mut late = Vec::new();
    for attempt in 1..=3u8 {
        let blue = f32::from(attempt) / 10.0;
        let applied = c.lock().unwrap().applies.len();
        let started = Instant::now();
        for i in 0..40u8 {
            let level = f32::from(i) / 40.0;
            m.render(&move |_: f32, _: f32| [level, 0.0, blue], 1.0);
            std::thread::sleep(Duration::from_millis(8));
        }
        // About 0.32 s, longer on a loaded machine (or with a coarse system timer).
        let took = started.elapsed();
        let last = [byte(0.975), 0, byte(blue)];
        wait_for("the last colour", T, || {
            let c = c.lock().unwrap();
            (c.shown[0] == Some(last) && c.strip(0, GRB)[0] == last).then_some(())
        });
        let c = c.lock().unwrap();
        let times: Vec<Instant> = c.applies[applied..].iter().map(|a| a.0).collect();
        // One update per interval while the frames came, and the last one after them.
        let most = (took.as_millis() / MIN_INTERVAL.as_millis()) as usize + 2;
        assert!(times.len() <= most, "{} updates for 40 frames in {took:?}", times.len());
        assert!(c.violations.is_empty(), "{:?}", c.violations);
        match spaced(&times, MIN_INTERVAL, Duration::from_millis(5)) {
            Ok(()) => break,
            Err(e) => late.push(e),
        }
        assert!(late.len() < 3, "{late:?}");
    }
}

#[test]
fn off_is_dark_and_quiet() {
    let c = Controller::new(0x8297);
    let devices = json!([device("Board", None, None, 0.0), device("Strip", Some("D_LED2"), Some(10), 0.5)]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    render_until(&mut m, &c, &gradient, "colours", |c| c.shown[0].is_some() && c.strips[1].len() == 30);
    m.all_off();
    wait_for("black", T, || {
        let c = c.lock().unwrap();
        (c.shown.iter().flatten().all(|s| *s == [0; 3]) && c.strips[1].iter().all(|b| *b == 0)).then_some(())
    });
    std::thread::sleep(Duration::from_millis(100));
    let reports = c.lock().unwrap().reports.len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(c.lock().unwrap().reports.len(), reports, "nothing is sent while the LEDs are off");
}

#[test]
fn a_controller_without_an_answer_is_reported() {
    let c = Controller::new(0x8297);
    c.lock().unwrap().silent = true;
    let m = manager(&c, None, json!([device("Board", None, None, 0.0)]));
    let error = wait_failure(&m, "Board");
    assert!(error.contains("Gigabyte RGB Fusion 2 (048d:8297): no reply"), "{error}");
    assert!(error.contains("to the info request (is RGB Fusion, Gigabyte Control Center"), "{error}");
    drop(m);
    let c = c.lock().unwrap();
    assert!(c.commands().iter().all(|cmd| *cmd == 0x60), "only info requests: {:02x?}", c.commands());
}

#[test]
fn a_failed_report_is_sent_again() {
    let c = Controller::new(0x8297);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), json!([device("Board", None, None, 0.0)]));
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    render_until(&mut m, &c, &red, "red", |c| c.shown[0] == Some([255, 0, 0]));
    std::thread::sleep(MIN_INTERVAL * 2);
    c.lock().unwrap().fail = 1;
    // One frame, then nothing: the retry must not wait for another frame.
    m.render(&|_: f32, _: f32| [0.0, 0.0, 1.0], 1.0);
    wait_for("blue", T, || (c.lock().unwrap().shown.iter().flatten().all(|s| *s == [0, 0, 255])).then_some(()));
    assert_eq!(status(&m, "Board").state, ConnectionState::Connected);
}

#[test]
fn failed_mode_and_count_reports_are_sent_again() {
    let c = Controller::new(0x8297);
    c.lock().unwrap().fail_once = vec![0x34, 0x32];
    let mut m = manager(&c, None, json!([device("Strip", Some("D_LED1"), Some(50), 0.0)]));
    render_until(&mut m, &c, &gradient, "the strip", |c| c.strips[0].len() == 150);
    {
        let c = c.lock().unwrap();
        assert_eq!((c.count_writes.clone(), c.modes.clone()), (vec![[0x01, 0, 0]], vec![0x01]), "after a retry each");
        assert_eq!(c.strip(0, GRB), (0..50).map(|i| at(i, 50, 0.05)).collect::<Vec<_>>());
    }
    assert_eq!(status(&m, "Strip").state, ConnectionState::Connected);
    m.shutdown();
    let c = c.lock().unwrap();
    assert_eq!((c.counts, c.mode), ([0; 3], 0));
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

#[test]
fn a_controller_that_stops_answering_is_reconnected_and_handed_back() {
    let c = Controller::new(0x8297);
    let devices = json!([device("Strip", Some("D_LED2"), Some(100), 0.0)]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    render_until(&mut m, &c, &gradient, "the strip", |c| c.strips[1].len() == 300);
    assert_eq!(c.lock().unwrap().counts, [0x20, 0, 0], "100 LEDs: the 256-LED class");
    c.lock().unwrap().dead = true;
    let mut level = 0.0;
    wait_for("the failure", T, || {
        level = (level + 0.1) % 1.0;
        let l = level;
        m.render(&move |_: f32, _: f32| [l, l, l], 1.0);
        std::thread::sleep(Duration::from_millis(20));
        (status(&m, "Strip").state == ConnectionState::Failed).then_some(())
    });
    // Three failed updates end the session; the reconnects fail until it answers again.
    let error = status(&m, "Strip").error.unwrap_or_default();
    assert!(error.contains("stopped accepting reports") || error.contains("cannot talk to it"), "{error}");
    c.lock().unwrap().dead = false;
    wait_state(&m, "Strip", ConnectionState::Connected);
    render_until(&mut m, &c, &gradient, "the strip again", |c| c.modes.len() >= 2);
    // The second session found Tessera's class; on exit the class from before comes back.
    m.shutdown();
    let c = c.lock().unwrap();
    assert_eq!((c.counts, c.mode), ([0; 3], 0));
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

#[test]
fn a_5711_drives_four_headers() {
    let c = Controller::new(0x5711);
    let devices = json!([
        device("Three", Some("D_LED3"), Some(10), 0.0),
        device("Four", Some("D_LED4"), Some(20), 0.5),
        device("Big", Some("D_LED1"), Some(300), 0.8),
    ]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    render_until(&mut m, &c, &gradient, "D_LED3 and D_LED4", |c| c.strips[2].len() == 30 && c.strips[3].len() == 60);
    assert!(status(&m, "Big").error.unwrap_or_default().contains("drives 1–256 LEDs"));
    let c = c.lock().unwrap();
    assert_eq!(c.strip(2, BGR), (0..10).map(|i| at(i, 10, 0.05)).collect::<Vec<_>>(), "the order of the 0x61 reply");
    assert_eq!(c.strip(3, GRB), (0..20).map(|i| at(i, 20, 0.55)).collect::<Vec<_>>());
    assert_eq!(c.modes, [0x18]);
    assert!(c.commands().contains(&0x61));
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

#[test]
fn other_collections_and_short_reports_are_left_alone() {
    let other = Arc::new(Mutex::new(Untouched::default()));
    let short = Arc::new(Mutex::new(Untouched::default()));
    let sim = SimBus {
        hid: vec![(collection(0x8297, 0x10, 64), other.clone()), (collection(0x8297, 0xCC, 32), short.clone())],
        usb: Vec::new(),
    };
    let m = manager_on(sim, None, json!([device("Board", None, None, 0.0)]));
    let error = wait_failure(&m, "Board");
    assert!(error.contains("its feature reports have 32 bytes, not 64"), "{error}");
    drop(m);
    assert_eq!((other.lock().unwrap().0, short.lock().unwrap().0), (0, 0));
    let m = manager_on(SimBus::default(), None, json!([device("Board", None, None, 0.0)]));
    let error = wait_failure(&m, "Board");
    assert!(error.starts_with("no Gigabyte RGB Fusion 2 controller found"), "{error}");
    assert!(error.contains("older boards without the USB controller"), "{error}");
}

/// What liquidctl describes for a wake from sleep: the controller is reset, the D_LED headers
/// show their own effect again, the fixed zones a blue of their own and the count classes are
/// those from the power-on.
fn reset(c: &mut Controller) {
    c.mode = 0;
    c.counts = [0; 3];
    c.written = [Some([0, 0, 255]); 8];
    c.shown = [Some([0, 0, 255]); 8];
    c.strips = Default::default();
}

/// P5v5-M2: when the PC wakes up (`resumed`), the controller is opened and set up anew right
/// away – D_LED mode, raised count class, every colour – with an unchanged picture and without
/// handing it back in between.
#[test]
fn a_reset_controller_is_set_up_again_when_the_pc_wakes_up() {
    let c = Controller::new(0x8297);
    let devices = json!([device("Board", None, None, 0.0), device("Strip", Some("D_LED1"), Some(40), 0.5)]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    let all_red = |c: &Controller| {
        c.mode == 0x01
            && c.counts == [0x01, 0, 0]
            && c.shown.iter().filter(|s| **s == Some([255, 0, 0])).count() == 4
            && c.strip(0, GRB) == vec![[255, 0, 0]; 40]
    };
    render_until(&mut m, &c, &red, "red", all_red);
    reset(&mut c.lock().unwrap());
    let start = Instant::now();
    m.resumed();
    render_until(&mut m, &c, &red, "red after the reset", all_red);
    assert!(start.elapsed() < crate::fusion2::REFRESH, "not the refresh: {:?}", start.elapsed());
    let c = c.lock().unwrap();
    assert_eq!(c.modes, [0x01, 0x01], "the headers were not handed back in between");
    assert_eq!(c.count_writes, [[0x01, 0, 0], [0x01, 0, 0]]);
    assert_eq!(c.commands().iter().filter(|cmd| **cmd == 0x60).count(), 2, "the info was read again");
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

/// P5v5-M2: another program (OpenRGB starting) resets the controller and nothing tells Tessera:
/// while frames come, everything is sent again every REFRESH; that is a few reports.
#[test]
fn everything_is_sent_again_after_a_while() {
    let c = Controller::new(0x8297);
    let devices = json!([device("Board", None, None, 0.0), device("Strip", Some("D_LED1"), Some(40), 0.5)]);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), devices);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    render_until(&mut m, &c, &red, "red", |c| c.mode == 0x01 && c.shown[0] == Some([255, 0, 0]));
    std::thread::sleep(MIN_INTERVAL * 2);
    let before = c.lock().unwrap().reports.len();
    reset(&mut c.lock().unwrap());
    let start = Instant::now();
    while start.elapsed() < crate::fusion2::REFRESH + Duration::from_millis(500) {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(16));
    }
    let c = c.lock().unwrap();
    assert_eq!((c.mode, c.counts), (0x01, [0x01, 0, 0]), "{:02x?}", c.modes);
    assert_eq!(c.shown.iter().filter(|s| **s == Some([255, 0, 0])).count(), 4, "{:?}", c.shown);
    assert_eq!(c.strip(0, GRB), vec![[255, 0, 0]; 40]);
    // Count classes, mode, three colour reports of the strip, four zones and the apply: once
    // (twice if the refresh came twice).
    let sent = c.reports.len() - before;
    assert!(sent == 10 || sent == 20, "{sent} reports in {:?}", start.elapsed());
    assert!(c.violations.is_empty(), "{:?}", c.violations);
}

/// P5v5-N1: "off" is confirmed (`wait_off`) only once the black went out, also right after an
/// update (the black does not wait for the next round of the worker).
#[test]
fn off_is_confirmed_after_the_black_was_sent() {
    let c = Controller::new(0x8297);
    let mut m = manager(&c, Some("X570 AORUS ELITE"), json!([device("Board", None, None, 0.0)]));
    for round in 0..5u8 {
        let level = f32::from(round + 1) / 5.0;
        let colour = move |_: f32, _: f32| [level, 0.5, 0.5];
        render_until(&mut m, &c, &colour, "colours", |c| c.shown[0] == Some([byte(level), byte(0.5), byte(0.5)]));
        m.all_off();
        assert!(m.wait_off(Duration::from_secs(1)));
        let shown = c.lock().unwrap().shown;
        assert!(shown.iter().flatten().all(|s| *s == [0; 3]), "round {round}: {shown:?}");
    }
    assert!(c.lock().unwrap().violations.is_empty());
}

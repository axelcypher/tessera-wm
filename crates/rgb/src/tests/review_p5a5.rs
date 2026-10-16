//! Tests of the follow-up review of phase 5, attempt 5 (`docs/reviews/phase-5-attempt-5.md`): the
//! native drivers for HyperX microphones (`backend = "hyperx-mic"`, `0f93b2a`) and Gigabyte RGB
//! Fusion 2 (`backend = "gigabyte-fusion2"`, `1ba9b33`). The original file is
//! `review-tests/phase-5-attempt-5.rs`.
//!
//! The tests use the internals of `tessera-rgb` (the simulated HID bus of its test support). No
//! test touches real hardware: every USB backend runs on a simulated bus, and the OpenRGB server
//! is the mock of the test support on 127.0.0.1.
//!
//! `ok_*` tests check behaviour the review relies on (some print measured rates). The `bug_*`
//! tests described the findings P5v5-M1, M2, N1, N2 and P5v4-N2; they pass since the fixes and
//! guard them. Changes against the original:
//!
//! * `ok_fusion2_sends_only_lighting_commands_in_random_sessions` forbade writing LED7 on every
//!   board, but LED7 is the effect register of D_LED2 only where the board has that header: the
//!   Z390 AORUS XTREME (OpenRGB's table) has its chipset accent there and no D_LED2. The test now
//!   forbids the effect registers of the headers the board's layout has.
//! * The two tests of a controller reset render for [`fusion2::REFRESH`] plus one second instead
//!   of two seconds: without a resume event (another program reset the controller), Tessera
//!   notices nothing and sends everything again every `REFRESH` (two seconds).
//!
//! The simulated controllers are written for this review from the public sources (OpenRGB's
//! `GigabyteRGBFusion2USBController` and `HyperXMicrophone*Controller`, liquidctl's
//! `rgb_fusion2`, quadcastrgb's `devio.c`); they do not reuse the simulations of the project's
//! own tests.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::*;
use crate::color::{Calibration, Rgb};
use crate::fusion2::{self, Chip, Found as FusionFound};
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, UsbDevice};
use crate::hyperx::matrix_cell;
use crate::mapping::{Placement, Rect};
use crate::openrgb::protocol::testing::TestController;
use crate::spec::DeviceSpec;
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;

/// A small deterministic random generator (xorshift64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// A collection that must never be used: every report counts and fails.
#[derive(Debug, Default)]
struct Untouched(usize);

impl SimDevice for Untouched {
    fn write(&mut self, _data: &[u8]) -> io::Result<()> {
        self.0 += 1;
        Err(io::Error::other("not this collection"))
    }

    fn set_feature(&mut self, _data: &[u8]) -> io::Result<()> {
        self.0 += 1;
        Err(io::Error::other("not this collection"))
    }

    fn get_feature(&mut self, _id: u8) -> io::Result<Vec<u8>> {
        self.0 += 1;
        Err(io::Error::other("not this collection"))
    }
}

// ================================================================================================
// Gigabyte RGB Fusion 2
// ================================================================================================

const BLUE: Rgb = [0, 0, 255];
/// LEDs per count class (OpenRGB `LEDCount`: 32, 64, 256, 512, 1024).
const CAPACITY: [usize; 5] = [32, 64, 256, 512, 1024];
/// D_LED1–D_LED4 colour commands and their bits in the `32` mode report (OpenRGB).
const STRIP_COMMANDS: [u8; 4] = [0x58, 0x59, 0x62, 0x63];
const STRIP_BITS: [u8; 4] = [0x01, 0x02, 0x08, 0x10];

/// A simulated ITE controller of RGB Fusion 2 that keeps what the review checks: the static
/// colour written to each effect register and the one applied (shown), which D_LED headers show
/// the host's colours, the LED count classes, every accepted report and every violation of the
/// report layouts of OpenRGB's `GigabyteRGBFusion2USBController.h`.
#[derive(Debug)]
struct Ite {
    pid: u16,
    device_num: u8,
    counts: [u8; 3],
    power_on_counts: [u8; 3],
    mode: u8,
    effects: [Option<Rgb>; 8],
    /// Effect registers the host wrote since the last reset.
    host_written: [bool; 8],
    shown: [Option<Rgb>; 8],
    strips: [Vec<u8>; 4],
    reply: Option<[u8; 64]>,
    commands: Vec<Vec<u8>>,
    applies: Vec<Instant>,
    violations: Vec<String>,
    fail: usize,
}

impl Ite {
    fn new(pid: u16, device_num: u8, counts: [u8; 3]) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            pid,
            device_num,
            counts,
            power_on_counts: counts,
            mode: 0,
            effects: [Some(BLUE); 8],
            host_written: [false; 8],
            shown: [Some(BLUE); 8],
            strips: Default::default(),
            reply: None,
            commands: Vec::new(),
            applies: Vec::new(),
            violations: Vec::new(),
            fail: 0,
        }))
    }

    fn class(&self, strip: usize) -> u8 {
        let b = self.counts[strip / 2];
        if strip.is_multiple_of(2) { b & 0x0F } else { b >> 4 }
    }

    /// The colours D_LED header `strip` shows, if it shows the host's colours (GRB order).
    fn visible_strip(&self, strip: usize) -> Option<Vec<Rgb>> {
        (self.mode & STRIP_BITS[strip] != 0).then(|| self.strips[strip].chunks(3).map(|c| [c[1], c[0], c[2]]).collect())
    }

    /// What liquidctl describes for a wake from sleep: "the ITE controller will be reset and all
    /// color modes will revert to fixed blue" (the D_LED headers back on their own effect).
    fn reset(&mut self) {
        self.mode = 0;
        self.counts = self.power_on_counts;
        self.effects = [Some(BLUE); 8];
        self.host_written = [false; 8];
        self.shown = [Some(BLUE); 8];
    }

    fn info(&self) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0xCC;
        r[1] = 0x01;
        r[2] = self.device_num;
        r[4..8].copy_from_slice(&[1, 0, 2, 3]);
        r[8..11].copy_from_slice(&self.counts);
        let name = b"IT8297BX-GBX570";
        r[12..12 + name.len()].copy_from_slice(name);
        r[44..48].copy_from_slice(&[2, 0, 1, 0]); // GRB
        r[48..52].copy_from_slice(&[2, 0, 1, 0]);
        r[56..60].copy_from_slice(&0x0130_005F_u32.to_le_bytes());
        r
    }

    fn commands_with(&self, command: u8) -> usize {
        self.commands.iter().filter(|r| r[1] == command).count()
    }
}

impl SimDevice for Ite {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if self.fail > 0 {
            self.fail -= 1;
            return Err(io::Error::other("the device stalled"));
        }
        if data.len() != 64 || data[0] != 0xCC {
            self.violations.push(format!("a report of {} bytes: {:02x?}", data.len(), &data[..data.len().min(4)]));
            return Err(io::Error::other("bad report"));
        }
        let zeros = |from: usize| data[from..].iter().all(|b| *b == 0);
        let five = self.pid == 0x5711;
        let command = data[1];
        let ok = match command {
            0x60 => {
                self.reply = Some(self.info());
                zeros(2)
            }
            0x61 => {
                let mut r = [0u8; 64];
                r[0] = 0xCC;
                r[4..8].copy_from_slice(&[2, 0, 1, 0]);
                r[8..12].copy_from_slice(&[2, 0, 1, 0]);
                self.reply = Some(r);
                five && zeros(2)
            }
            0x20..=0x27 => {
                let z = usize::from(command - 0x20);
                let good = data[2..6] == (1u32 << z).to_le_bytes()
                    && data[6..11].iter().all(|b| *b == 0)
                    && (data[11], data[12], data[13], data[17]) == (0x01, 0xFF, 0x00, 0x00)
                    && zeros(18);
                if good {
                    self.effects[z] = Some([data[16], data[15], data[14]]);
                    self.host_written[z] = true;
                }
                good
            }
            0x28 => {
                let mask = u32::from_le_bytes([data[2], data[3], data[4], data[5]]);
                let good = mask != 0 && mask <= 0xFF && zeros(6);
                if good {
                    for z in (0..8).filter(|z| mask & (1 << z) != 0) {
                        if !self.host_written[z] {
                            self.violations.push(format!("zone {z} applied without a colour"));
                        }
                        self.shown[z] = self.effects[z];
                    }
                    self.applies.push(Instant::now());
                }
                good
            }
            0x32 => {
                let allowed = if five { 0x1B } else { 0x03 };
                let good = data[2] & !allowed == 0 && zeros(3);
                if good {
                    self.mode = data[2];
                }
                good
            }
            0x34 => {
                let good = zeros(5) && data[2..5].iter().all(|b| (b & 0x0F) <= 4 && (b >> 4) <= 4);
                if good {
                    self.counts.copy_from_slice(&data[2..5]);
                }
                good
            }
            0x58 | 0x59 | 0x62 | 0x63 => {
                let strip = STRIP_COMMANDS.iter().position(|c| *c == command).unwrap_or(0);
                let offset = usize::from(u16::from_le_bytes([data[2], data[3]]));
                let n = usize::from(data[4]);
                let good = (strip < 2 || five)
                    && n > 0
                    && n <= 57
                    && n.is_multiple_of(3)
                    && offset.is_multiple_of(3)
                    && zeros(5 + n);
                if good {
                    if (offset + n) / 3 > CAPACITY[usize::from(self.class(strip))] {
                        self.violations.push(format!(
                            "D_LED{}: LEDs up to {} beyond the class {}",
                            strip + 1,
                            (offset + n) / 3,
                            self.class(strip)
                        ));
                    }
                    let bytes = &mut self.strips[strip];
                    if bytes.len() < offset + n {
                        bytes.resize(offset + n, 0);
                    }
                    bytes[offset..offset + n].copy_from_slice(&data[5..5 + n]);
                }
                good
            }
            _ => false,
        };
        if !ok {
            self.violations.push(format!("refused: {data:02x?}"));
            return Err(io::Error::other("refused"));
        }
        self.commands.push(data.to_vec());
        Ok(())
    }

    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        if id != 0xCC {
            self.violations.push(format!("read of report {id:#04x}"));
        }
        self.reply.take().map(|r| r.to_vec()).ok_or_else(|| io::Error::other("nothing requested"))
    }
}

/// The simulated bus and the board name Windows would report.
struct IteBus {
    sim: SimBus,
    board: Option<String>,
}

impl HidBus for IteBus {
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

/// A collection of the controller as Windows lists it on the owner's PC (`Col01` = `ff89:0010`,
/// `Col02` = `ff89:00cc`).
fn ite_collection(pid: u16, usage: u16, col: u8) -> HidDevice {
    HidDevice {
        vid: 0x048D,
        pid,
        usage_page: 0xFF89,
        usage,
        product: "ITE Device(8595)".into(),
        feature_len: 64,
        path: format!(
            r"\\?\hid#vid_048d&pid_{pid:04x}&col{col:02}#6&2b3c4d5e&0&{:04}#{{4d1e55b2-f16f-11cf-88cb-001111000030}}",
            col - 1
        ),
        ..HidDevice::default()
    }
}

fn fusion_device(name: &str, zone: Option<&str>, led_count: Option<u32>, y: f32, h: f32) -> Value {
    let mut d = json!({ "name": name, "backend": "gigabyte-fusion2", "x": 0.0, "y": y, "width": 1.0, "height": h });
    if let Some(zone) = zone {
        d["zone"] = json!(zone);
    }
    if let Some(n) = led_count {
        d["led_count"] = json!(n);
    }
    d
}

fn ite_manager(
    c: &Arc<Mutex<Ite>>,
    board: Option<&str>,
    devices: Value,
    fps: u32,
    idle: Option<Duration>,
) -> (DeviceManager, Arc<Mutex<Untouched>>) {
    let pid = c.lock().unwrap().pid;
    let other = Arc::new(Mutex::new(Untouched::default()));
    let sim = SimBus {
        hid: vec![(ite_collection(pid, 0x10, 1), other.clone()), (ite_collection(pid, 0xCC, 2), c.clone())],
        usb: Vec::new(),
    };
    let cfg = config(json!({ "enabled": true, "fps": fps, "openrgb": { "enabled": false }, "devices": devices }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(IteBus { sim, board: board.map(str::to_owned) }));
    if let Some(idle) = idle {
        timing.idle_tick = idle;
    }
    (DeviceManager::with_timing(&cfg, timing), other)
}

fn render_for(m: &mut DeviceManager, duration: Duration, every: Duration, sample: &dyn Fn(f32, f32, f32) -> [f32; 3]) {
    let start = Instant::now();
    while start.elapsed() < duration {
        let t = start.elapsed().as_secs_f32();
        m.render(&|x, y| sample(x, y, t), 1.0);
        std::thread::sleep(every);
    }
}

fn nibbles(counts: [u8; 3]) -> [u8; 6] {
    [counts[0] & 0x0F, counts[0] >> 4, counts[1] & 0x0F, counts[1] >> 4, counts[2] & 0x0F, counts[2] >> 4]
}

/// Safety: random configurations (chips, controller numbers, known and unknown boards, valid
/// and invalid zones and LED counts), random frames, "off", failing reports and the reconnects
/// they cause. Every report is a lighting report of the documented layout, fixed-zone and D_LED
/// reports only go to zones of the board's layout (never to the effect registers of the D_LED
/// headers, LED6/LED7 of controller 0), count classes are only raised and handed back, and after
/// the end the headers are on their own effect again with the classes from before.
#[test]
fn ok_fusion2_sends_only_lighting_commands_in_random_sessions() {
    let mut rng = Rng(0x5EED_F00D_1234_5678);
    let pids = [0x8297u16, 0x8297, 0x8297, 0x5702, 0x5711, 0x8950];
    let boards = [
        Some("X570 AORUS ELITE"),
        Some("X570 AORUS MASTER"),
        Some("TRX40 AORUS XTREME"),
        Some("Z390 AORUS XTREME"),
        Some("B650 AORUS UNKNOWN"),
        None,
    ];
    let zones = [
        "", "", "LED1", "LED2", "LED3", "LED4", "LED5", "LED6", "LED7", "LED8", "D_LED1", "D_LED2", "D_LED3", "D_LED4",
        "ARGB", "led 5", "dled2",
    ];
    let led_counts =
        [None, Some(0), Some(1), Some(19), Some(20), Some(33), Some(64), Some(65), Some(300), Some(1024), Some(1025)];
    let (mut total, mut strip_reports, mut fixed_reports, mut raises) = (0, 0, 0, 0);
    // 24 random scenarios, then a fixed one that reaches every path counted at the end (a D_LED
    // header beyond its count class and a fixed zone), so that the coverage does not depend on
    // how fast the machine is. The random ones keep their configurations whatever the timing.
    for scenario in 0..25 {
        let mut pid = *rng.pick(&pids);
        let mut device_num = u8::from(rng.below(4) == 0);
        let mut board = *rng.pick(&boards);
        let byte = |rng: &mut Rng| u8::try_from(rng.below(5) | (rng.below(5) << 4)).unwrap();
        let mut initial = [byte(&mut rng), byte(&mut rng), byte(&mut rng)];
        let n = 1 + rng.below(5);
        let mut devices: Vec<Value> = (0..n)
            .map(|i| {
                let z = *rng.pick(&zones);
                let count = *rng.pick(&led_counts);
                fusion_device(
                    &format!("d{i}"),
                    (!z.is_empty()).then_some(z),
                    count,
                    i as f32 / n as f32,
                    1.0 / n as f32,
                )
            })
            .collect();
        if scenario == 24 {
            (pid, device_num, board, initial) = (0x8297, 0, Some("X570 AORUS ELITE"), [0, 0, 0]);
            devices = vec![
                fusion_device("strip", Some("D_LED1"), Some(40), 0.0, 0.5),
                fusion_device("cover", Some("LED1"), None, 0.5, 0.5),
            ];
        }
        let c = Ite::new(pid, device_num, initial);
        let description =
            format!("scenario {scenario}: {pid:04x} #{device_num} on {board:?}, counts {initial:02x?}, {devices:?}");
        let (mut m, other) = ite_manager(&c, board, json!(devices), 120, None);
        // The actions get their own generator: how many fit into the 400 ms depends on the
        // machine, and the scenarios that follow must not (they did, so that on a loaded machine
        // no scenario raised a count class now and then).
        let mut actions = Rng(0x0A11_CE5E_ED00_0000 | scenario);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(400) {
            match actions.below(16) {
                0 => m.all_off(),
                1 => c.lock().unwrap().fail = 1 + actions.below(3),
                _ => {
                    let k = actions.next();
                    let (a, b) = (f32::from((k & 0xFF) as u8) / 255.0, f32::from(((k >> 8) & 0xFF) as u8) / 255.0);
                    m.render(&move |x: f32, y: f32| [(a + x) % 1.0, y, b], 1.0);
                }
            }
            std::thread::sleep(Duration::from_millis(3 + actions.below(10) as u64));
        }
        c.lock().unwrap().fail = 0;
        // Time for a reconnect (backoff at most 0.2 s here), then the hand-back. On a loaded
        // machine connecting may take longer: wait until no device is still connecting.
        render_for(&mut m, Duration::from_millis(600), Duration::from_millis(5), &|x, y, _| [x, y, 0.4]);
        wait_for("the devices to connect", T, || {
            m.render(&|x, y| [x, y, 0.4], 1.0);
            std::thread::sleep(Duration::from_millis(5));
            m.devices().iter().all(|d| d.state != ConnectionState::Connecting).then_some(())
        });
        m.shutdown();

        let s = c.lock().unwrap();
        assert!(s.violations.is_empty(), "{description}: {:?}", s.violations);
        assert_eq!(other.lock().unwrap().0, 0, "{description}: the other collection was used");
        let chip = Chip::from_ids(0x048D, pid).unwrap();
        let layout = fusion2::layout(chip, device_num, board);
        let strips: Vec<u8> = layout.strips.iter().map(|z| z.index).collect();
        let fixed: Vec<u8> = layout.fixed.iter().map(|z| z.index).collect();
        for r in &s.commands {
            match r[1] {
                0x20..=0x27 => {
                    fixed_reports += 1;
                    assert!(
                        fixed.contains(&(r[1] - 0x20)),
                        "{description}: LED{} is not a zone of {layout:?}",
                        r[1] - 0x1F
                    );
                }
                0x58 | 0x59 | 0x62 | 0x63 => {
                    strip_reports += 1;
                    let i = u8::try_from(STRIP_COMMANDS.iter().position(|c| *c == r[1]).unwrap()).unwrap();
                    assert!(strips.contains(&i), "{description}: D_LED{} is not a header of {layout:?}", i + 1);
                }
                0x61 => assert_eq!(pid, 0x5711, "{description}: 61 sent to a {pid:04x}"),
                0x34 => {
                    let written = [r[2], r[3], r[4]];
                    raises += usize::from(written != initial);
                    assert!(
                        nibbles(written).iter().zip(nibbles(initial)).all(|(w, i)| *w >= i),
                        "{description}: a count class was lowered: {written:02x?}"
                    );
                }
                _ => {}
            }
        }
        if device_num == 0 && matches!(chip, Chip::It8297 | Chip::It5702) {
            // LED6 and LED7 are the effect registers of D_LED1 and D_LED2 where the board has them.
            let registers: Vec<u8> = strips.iter().map(|i| 0x25 + i).collect();
            assert!(
                !s.commands.iter().any(|r| registers.contains(&r[1])),
                "{description}: an effect register of a D_LED header was written"
            );
        }
        assert_eq!(s.counts, initial, "{description}: the count classes were not handed back");
        assert_eq!(s.mode, 0, "{description}: a D_LED header was not handed back");
        total += s.commands.len();
    }
    eprintln!(
        "random sessions: {total} reports accepted, {strip_reports} D_LED colour reports, {fixed_reports} static \
         colours, {raises} raised count classes"
    );
    assert!(strip_reports > 0 && fixed_reports > 0 && raises > 0, "the scenarios did not reach every path");
}

/// The owner's board (X570 AORUS ELITE) with the configuration of docs/rgb.md: rate and wakeups.
#[test]
fn ok_fusion2_rate_and_idle_on_the_owner_s_board() {
    let c = Ite::new(0x8297, 0, [0; 3]);
    let devices = json!([
        fusion_device("Mainboard", None, None, 0.0, 0.3),
        fusion_device("Front strip", Some("D_LED1"), Some(30), 0.4, 0.2),
        fusion_device("Top fans", Some("D_LED2"), Some(24), 0.7, 0.2),
    ]);
    let (mut m, _) = ite_manager(&c, Some("X570 AORUS ELITE"), devices, 60, Some(Duration::from_millis(500)));
    let shared = m.shared_states();
    wait_for("the zones", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(16));
        let s = c.lock().unwrap();
        (s.visible_strip(0).is_some_and(|v| v.len() == 30) && s.visible_strip(1).is_some_and(|v| v.len() == 24))
            .then_some(())
    });
    let count = |c: &Arc<Mutex<Ite>>| {
        let s = c.lock().unwrap();
        (s.commands.len(), s.applies.len())
    };
    let loops = || shared.iter().map(|s| s.loops()).sum::<u64>();

    // One second of a moving effect at 60 frames per second.
    let (r0, a0) = count(&c);
    render_for(&mut m, Duration::from_secs(1), Duration::from_millis(16), &|x, _, t| {
        [(x + t) % 1.0, 1.0 - (x + t) % 1.0, 0.5]
    });
    let (r1, a1) = count(&c);
    eprintln!("moving effect at 60 fps: {} updates, {} feature reports in 1 s", a1 - a0, r1 - r0);
    assert!(a1 - a0 <= 31, "{} updates in one second", a1 - a0);

    // One second of an unchanged picture, then one without frames, then "off".
    std::thread::sleep(Duration::from_millis(100));
    let (r1, _) = count(&c);
    render_for(&mut m, Duration::from_secs(1), Duration::from_millis(16), &|_, _, _| [0.3, 0.6, 0.9]);
    std::thread::sleep(Duration::from_millis(100));
    let (r2, _) = count(&c);
    let l2 = loops();
    std::thread::sleep(Duration::from_secs(1));
    let (r3, _) = count(&c);
    let l3 = loops();
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(1)));
    std::thread::sleep(Duration::from_millis(200));
    let (r4, _) = count(&c);
    let l4 = loops();
    std::thread::sleep(Duration::from_secs(1));
    let (r5, _) = count(&c);
    let l5 = loops();
    eprintln!(
        "unchanged picture: {} reports for the new colour; no frames: {} reports, {} wakeups in 1 s; off: {} \
         reports, {} wakeups in 1 s",
        r2 - r1,
        r3 - r2,
        l3 - l2,
        r5 - r4,
        l5 - l4
    );
    assert!(r3 == r2 && r5 == r4, "reports without a change");
    assert!(l3 - l2 <= 4 && l5 - l4 <= 2, "wakeups: {} without frames, {} while off", l3 - l2, l5 - l4);
    m.shutdown();
    assert!(c.lock().unwrap().violations.is_empty());
}

/// P5v5 (new, Mittel): liquidctl's guide: "On wake-from-sleep, the ITE controller will be reset
/// and all color modes will revert to fixed blue." Tessera keeps its session (it never fails), so
/// it never switches the D_LED headers back to the host's colours: the strip keeps the
/// controller's own effect although frames come again.
#[test]
fn bug_fusion2_d_led_headers_are_taken_back_after_a_controller_reset() {
    let c = Ite::new(0x8297, 0, [0; 3]);
    let devices = json!([
        fusion_device("Mainboard", None, None, 0.0, 0.4),
        fusion_device("Front", Some("D_LED1"), Some(30), 0.5, 0.4)
    ]);
    let (mut m, _) = ite_manager(&c, Some("X570 AORUS ELITE"), devices, 60, None);
    wait_for("the strip", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(16));
        c.lock().unwrap().visible_strip(0).is_some_and(|v| v.len() == 30).then_some(())
    });
    // The PC suspends (off_when_idle): black. It wakes up: the controller was reset.
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(1)));
    std::thread::sleep(Duration::from_millis(100));
    c.lock().unwrap().reset();
    // Frames come again (a moving effect) for a refresh period and a second.
    render_for(&mut m, fusion2::REFRESH + Duration::from_secs(1), Duration::from_millis(16), &|x, _, t| {
        [(x + t) % 1.0, 0.2, 0.7]
    });
    let state = status(&m, "Front").state;
    let (shown, visible, modes, colours) = {
        let s = c.lock().unwrap();
        (s.shown, s.visible_strip(0).is_some(), s.commands_with(0x32), s.commands_with(0x58))
    };
    m.shutdown();
    assert!(shown.iter().filter(|z| **z == Some(BLUE)).count() <= 4, "the fixed zones came back: {shown:?}");
    assert!(
        visible,
        "3 s after the reset D_LED1 still shows the controller's own effect: `32` was not sent again ({modes} mode \
         reports in total, {colours} D_LED1 colour reports, status {state:?})"
    );
}

/// The same reset with an unchanged picture (a static effect, `off_when_idle = false`, or any
/// other program that touched the controller): Tessera thinks its colours are shown and never
/// sends them again; the fixed zones stay on the controller's blue.
#[test]
fn bug_fusion2_unchanged_colours_are_shown_again_after_a_controller_reset() {
    let c = Ite::new(0x8297, 0, [0; 3]);
    let (mut m, _) =
        ite_manager(&c, Some("X570 AORUS ELITE"), json!([fusion_device("Mainboard", None, None, 0.0, 1.0)]), 60, None);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("red", T, || {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(16));
        (c.lock().unwrap().shown.iter().filter(|z| **z == Some([255, 0, 0])).count() == 4).then_some(())
    });
    c.lock().unwrap().reset();
    render_for(&mut m, fusion2::REFRESH + Duration::from_secs(1), Duration::from_millis(16), &|_, _, _| {
        [1.0, 0.0, 0.0]
    });
    let shown = c.lock().unwrap().shown;
    m.shutdown();
    let red_zones = shown.iter().filter(|z| **z == Some([255, 0, 0])).count();
    assert_eq!(red_zones, 4, "3 s after the reset the fixed zones show {shown:?}");
}

/// P5v5 (new, Niedrig): `wait_off` promises that every connected device "has been sent the
/// black"; fx relies on it right before the PC suspends. The Fusion 2 worker confirms "off"
/// while the black still waits for MIN_INTERVAL.
#[test]
fn bug_fusion2_off_is_confirmed_only_after_the_black_was_sent() {
    let c = Ite::new(0x8297, 0, [0; 3]);
    let (mut m, _) =
        ite_manager(&c, Some("X570 AORUS ELITE"), json!([fusion_device("Mainboard", None, None, 0.0, 1.0)]), 120, None);
    let mut early = Vec::new();
    for round in 0..5 {
        render_for(&mut m, Duration::from_millis(150), Duration::from_millis(5), &|x, _, t| {
            [(x + t * 7.0) % 1.0, 0.5, 0.5]
        });
        m.all_off();
        assert!(m.wait_off(Duration::from_secs(1)));
        let shown = c.lock().unwrap().shown;
        if shown.iter().flatten().any(|z| *z != [0; 3] && *z != BLUE) {
            early.push((round, shown));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    m.shutdown();
    assert!(early.is_empty(), "wait_off returned before the black was shown in {} of 5 rounds: {early:?}", early.len());
}

fn spec(zone: &str, led_count: u32) -> DeviceSpec {
    DeviceSpec {
        index: 0,
        name: "Strip".into(),
        placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), Default::default(), false),
        calibration: Calibration::NEUTRAL,
        matcher: String::new(),
        zone: Some(zone.into()),
        led_count: Some(led_count),
        razer: None,
        token: None,
        hid_match: None,
        layout_file: None,
    }
}

/// P5v5 (new, Niedrig): OpenRGB, `GigabyteRGBFusion2USBController.h`: "IT57xx only supports 256
/// LED strings" (`RGBFUSION2_57XX_LEDS_MAX`, used by every ARGB_V2 zone of the 5702 boards).
/// Tessera limits the 5711 and the 8950 to 256, but lets the 5702 take 1024 and writes count
/// classes 3 and 4 to it.
#[test]
fn bug_fusion2_the_5702_drives_at_most_256_leds_per_header() {
    let found = |chip: Chip| FusionFound { label: "c".into(), chip, layout: fusion2::layout(chip, 0, None) };
    let strip = spec("D_LED1", 300);
    let five_eleven = fusion2::assign(std::slice::from_ref(&strip), &found(Chip::It5711));
    assert!(five_eleven[0].as_ref().is_err_and(|e| e.contains("1–256")), "{five_eleven:?}");
    let five_o_two = fusion2::assign(std::slice::from_ref(&strip), &found(Chip::It5702));
    assert!(five_o_two[0].is_err(), "the 5702 takes 300 LEDs on a header: {five_o_two:?}");
}

// ================================================================================================
// HyperX microphones
// ================================================================================================

/// The display header of quadcastrgb (`devio.c`: `HEADER_CODE, DISPLAY_CODE, 0 × 6, PACKET_CNT`).
fn quadcastrgb_header() -> [u8; 64] {
    let mut h = [0u8; 64];
    h[0] = 0x04;
    h[1] = 0xF2;
    h[8] = 0x01;
    h
}

/// A simulated QuadCast S LED controller: accepts only the display header and the colour report
/// of OpenRGB's `SendDirect` (`81 R G B 81 R G B`), and records when each frame was complete.
#[derive(Debug, Default)]
struct QuadCastS {
    armed: bool,
    upper: Rgb,
    lower: Rgb,
    frames: Vec<Instant>,
    reports: usize,
    violations: Vec<String>,
}

impl SimDevice for QuadCastS {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        self.reports += 1;
        if data.len() != 65 || data[0] != 0 {
            self.violations.push(format!(
                "{} bytes, report id {:#04x}",
                data.len(),
                data.first().copied().unwrap_or(0)
            ));
            return Err(io::Error::other("bad report"));
        }
        let r = &data[1..];
        if r == quadcastrgb_header() {
            if self.armed {
                self.violations.push("two headers in a row".into());
            }
            self.armed = true;
            return Ok(());
        }
        if r[0] == 0x81 && r[4] == 0x81 && r[8..].iter().all(|b| *b == 0) {
            if !self.armed {
                self.violations.push("colours without a header".into());
            }
            self.armed = false;
            self.upper.copy_from_slice(&r[1..4]);
            self.lower.copy_from_slice(&r[5..8]);
            self.frames.push(Instant::now());
            return Ok(());
        }
        self.violations.push(format!("unexpected report {r:02x?}"));
        Err(io::Error::other("refused"))
    }
}

/// The simulated bus, recording which paths were opened.
#[derive(Clone)]
struct RecBus {
    inner: Arc<SimBus>,
    opened: Arc<Mutex<Vec<String>>>,
}

impl RecBus {
    fn new(sim: SimBus) -> Self {
        Self { inner: Arc::new(sim), opened: Arc::default() }
    }

    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }
}

impl HidBus for RecBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        self.inner.devices(filter)
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        self.opened.lock().unwrap().push(device.path.clone());
        self.inner.open(device)
    }
}

/// A HyperX collection with a Windows-like path (`col`: `""` or `"&col01"`).
#[allow(clippy::too_many_arguments)]
fn hx(pid: u16, page: u16, usage: u16, interface: u8, input: u16, output: u16, feature: u16, col: &str) -> HidDevice {
    HidDevice {
        vid: 0x03F0,
        pid,
        usage_page: page,
        usage,
        interface: Some(interface),
        manufacturer: "HP, Inc".into(),
        product: "HyperX QuadCast S".into(),
        input_len: input,
        output_len: output,
        feature_len: feature,
        path: format!(
            r"\\?\hid#vid_03f0&pid_{pid:04x}&mi_{interface:02x}{col}#7&1a2b3c4d&0&{:04}#{{4d1e55b2-f16f-11cf-88cb-001111000030}}",
            if col.is_empty() { 0 } else { 1 }
        ),
    }
}

/// The collections of the owner's QuadCast S as Windows lists them (read on 15.10.2026), plus a
/// decoy: a vendor collection with feature reports on interface 0 of the audio device (OpenRGB
/// lists `03f0:0294` as an LED controller).
fn owners_quadcast_s(
    sim: &mut SimBus,
    mic: &Arc<Mutex<QuadCastS>>,
    other: &Arc<Mutex<Untouched>>,
    with_controller: bool,
) {
    sim.hid.push((hx(0x0294, 0xFF90, 0xFF00, 0, 0, 0, 65, ""), other.clone()));
    sim.hid.push((hx(0x0294, 0x000C, 0x0001, 3, 16, 16, 0, ""), other.clone()));
    if with_controller {
        sim.hid.push((hx(0x028C, 0x000C, 0x0001, 1, 3, 0, 0, "&col01"), other.clone()));
        sim.hid.push((hx(0x028C, 0xFFFF, 0x0001, 1, 8, 0, 0, "&col02"), other.clone()));
        sim.hid.push((hx(0x028C, 0xFF90, 0xFF00, 0, 0, 0, 65, ""), mic.clone()));
    }
}

fn mic_device(name: &str, matcher: Option<&str>) -> Value {
    let mut d = json!({ "name": name, "backend": "hyperx-mic", "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 });
    if let Some(m) = matcher {
        d["match"] = json!(m);
    }
    d
}

fn mic_manager(bus: &RecBus, rgb: Value, idle: Option<Duration>) -> DeviceManager {
    let cfg = config(rgb);
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(bus.clone()));
    if let Some(idle) = idle {
        timing.idle_tick = idle;
    }
    DeviceManager::with_timing(&cfg, timing)
}

fn mics(devices: Value) -> Value {
    json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices })
}

/// Only the `ff90` collection on interface 0 of the LED controller is opened; the audio device is
/// never opened, not even when it has a vendor collection of its own.
#[test]
fn ok_hyperx_opens_only_the_lighting_collection_of_the_led_controller() {
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let other = Arc::new(Mutex::new(Untouched::default()));
    let mut sim = SimBus::default();
    owners_quadcast_s(&mut sim, &mic, &other, true);
    let bus = RecBus::new(sim);
    let mut m = mic_manager(&bus, mics(json!([mic_device("Mic", None)])), None);
    wait_for("frames", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (mic.lock().unwrap().frames.len() > 3).then_some(())
    });
    m.shutdown();
    let opened = bus.opened();
    assert!(opened.iter().all(|p| p.contains("pid_028c&mi_00#")), "{opened:?}");
    assert_eq!(other.lock().unwrap().0, 0);
    assert!(mic.lock().unwrap().violations.is_empty(), "{:?}", mic.lock().unwrap().violations);

    // Only the audio device present: nothing is opened, the message names it.
    let other = Arc::new(Mutex::new(Untouched::default()));
    let mut sim = SimBus::default();
    owners_quadcast_s(&mut sim, &mic, &other, false);
    let bus = RecBus::new(sim);
    let m = mic_manager(&bus, mics(json!([mic_device("Mic", None)])), None);
    let error = wait_failure(&m, "Mic");
    assert!(error.contains("audio device (03f0:0294)"), "{error}");
    drop(m);
    assert!(bus.opened().is_empty(), "{:?}", bus.opened());
    assert_eq!(other.lock().unwrap().0, 0);
}

/// QuadCast S: the keepalive rate and the worker's wakeups with the production idle tick, also
/// while the LEDs are off.
#[test]
fn ok_hyperx_keepalive_rate_and_wakeups() {
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let other = Arc::new(Mutex::new(Untouched::default()));
    let mut sim = SimBus::default();
    owners_quadcast_s(&mut sim, &mic, &other, true);
    let bus = RecBus::new(sim);
    let mut m = mic_manager(&bus, mics(json!([mic_device("Mic", None)])), Some(Duration::from_millis(500)));
    let shared = m.shared_states();
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (!mic.lock().unwrap().frames.is_empty()).then_some(())
    });
    // The upper limits (no more keepalives and wakeups than the interval allows) hold in every
    // measurement. The lower ones (frames often enough, no long gap) need the worker to get the
    // processor: on a machine with every core busy it may not, so a measurement that misses
    // them is made again, up to five times (a keepalive that is not sent fails all).
    let measure = |what: &str| {
        let mut missed = Vec::new();
        loop {
            let (f0, r0, l0) = {
                let s = mic.lock().unwrap();
                (s.frames.len(), s.reports, shared[0].loops())
            };
            std::thread::sleep(Duration::from_secs(2));
            let s = mic.lock().unwrap();
            let frames = &s.frames[f0..];
            let max_gap = frames.windows(2).map(|w| w[1] - w[0]).max().unwrap_or_default();
            let (n, reports, loops) = (frames.len(), s.reports - r0, shared[0].loops() - l0);
            eprintln!("{what}: {n} frames, {reports} feature reports, {loops} wakeups in 2 s; longest gap {max_gap:?}");
            assert!(n <= 68, "{what}: {n} frames in 2 s");
            assert!(loops <= 2 * n as u64 + 10, "{what}: {loops} wakeups for {n} frames");
            // Usually about 42 ms; once (of 8 runs on the owner's busy PC) one gap of 88 ms, a
            // scheduling hiccup of the worker thread that did not repeat.
            if n >= 30 && max_gap < Duration::from_millis(150) {
                return;
            }
            missed.push(format!("{n} frames in 2 s, a gap of {max_gap:?}"));
            assert!(missed.len() < 5, "{what}: {missed:?}");
        }
    };
    measure("unchanged colours, no frames");
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(1)));
    let zones = {
        let s = mic.lock().unwrap();
        (s.upper, s.lower)
    };
    assert_eq!(zones, ([0; 3], [0; 3]));
    measure("off");
    m.shutdown();
    assert!(mic.lock().unwrap().violations.is_empty(), "{:?}", mic.lock().unwrap().violations);
}

/// QuadCast 2 S: Tessera's LED positions against OpenRGB's `led_mapping` (rows top to bottom,
/// columns 0–5 front, 6–11 back): the first and the last row and the first column, as samples.
#[test]
fn ok_quadcast_2s_cells_follow_openrgbs_map() {
    let top = [26, 27, 44, 45, 62, 63, 80, 81, 98, 99, 8, 9];
    let bottom = [18, 35, 36, 53, 54, 71, 72, 89, 90, 107, 0, 17];
    let first_column = [26, 25, 24, 23, 22, 21, 20, 19, 18];
    for (column, led) in top.iter().enumerate() {
        assert_eq!(matrix_cell(*led), (column, 0), "LED {led}");
    }
    for (column, led) in bottom.iter().enumerate() {
        assert_eq!(matrix_cell(*led), (column, 8), "LED {led}");
    }
    for (row, led) in first_column.iter().enumerate() {
        assert_eq!(matrix_cell(*led), (0, row), "LED {led}");
    }
}

/// P5v4-N2 (open) reaches the new backend: two configured devices of the same name with
/// different `match` texts open and stream to one microphone at the same time.
#[test]
fn bug_two_microphone_devices_of_the_same_name_never_drive_one_microphone() {
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let other = Arc::new(Mutex::new(Untouched::default()));
    let mut sim = SimBus::default();
    owners_quadcast_s(&mut sim, &mic, &other, true);
    let bus = RecBus::new(sim);
    let devices = json!([mic_device("Mic", Some("03f0:028c")), mic_device("Mic", Some("quadcast"))]);
    let mut m = mic_manager(&bus, mics(devices), None);
    render_for(&mut m, Duration::from_secs(1), Duration::from_millis(5), &|x, y, _| [x, y, 0.4]);
    let opened = bus.opened();
    let violations = mic.lock().unwrap().violations.len();
    m.shutdown();
    assert!(
        opened.len() <= 1,
        "the microphone was opened {} times at once ({violations} interleaved reports): {opened:?}",
        opened.len()
    );
}

/// P5v5 (new, Mittel): with the owner's planned setup (RAM and graphics card through OpenRGB,
/// `auto_add = true` as by default) OpenRGB also lists the microphone it detects ("HyperX
/// Quadcast S", location `HID: <path of 03f0:028c, interface 0>`), and Tessera adds it a second
/// time: the microphone gets OpenRGB's frames next to the native ones.
#[test]
fn bug_a_natively_driven_microphone_is_not_driven_again_through_openrgb() {
    let location = r"HID: \\?\hid#vid_03f0&pid_028c&mi_00#7&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let quadcast =
        TestController { location: location.into(), ..TestController::new("HyperX Quadcast S", &[("Microphone", 2)]) };
    let ram = TestController::new("Trident Z Neo", &[("RAM", 8)]);
    let server = MockOpenRgb::start(vec![ram, quadcast], Some(4));
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let other = Arc::new(Mutex::new(Untouched::default()));
    let mut sim = SimBus::default();
    owners_quadcast_s(&mut sim, &mic, &other, true);
    let bus = RecBus::new(sim);
    let rgb = json!({
        "enabled": true, "fps": 120,
        "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": true },
        "devices": [mic_device("Mic", None)]
    });
    let mut m = mic_manager(&bus, rgb, None);
    wait_for("both connections", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (!mic.lock().unwrap().frames.is_empty() && server.last_update(0).is_some()).then_some(())
    });
    render_for(&mut m, Duration::from_millis(500), Duration::from_millis(5), &|x, y, t| [(x + t) % 1.0, y, 0.4]);
    let names: Vec<(String, ConnectionState)> = m.devices().into_iter().map(|d| (d.name, d.state)).collect();
    let updates = server.updates(1).len();
    m.shutdown();
    assert_eq!(
        updates, 0,
        "OpenRGB got {updates} colour updates for the microphone that hyperx-mic drives natively; devices: {names:?}"
    );
}

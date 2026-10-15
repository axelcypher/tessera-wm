//! Review phase 5, attempt 6 (`docs/reviews/phase-5-attempt-6.md`): the fixes of `833aea5` for
//! P5v5-M1 (native drivers next to OpenRGB), P5v5-M2 (set-up after standby, Fusion 2 refresh),
//! P5v5-N1/N2 and P5v4-N1/N2, taken over from `review-tests/phase-5-attempt-6.rs`. The former
//! `bug_reopen_…` test is P5v6-N1 (the backoff after reopening), fixed in `worker.rs`.
//!
//! Every test that starts USB workers replaces the system HID bus with a simulated one; nothing
//! talks to real devices, and the OpenRGB side is either `openrgb::derive` itself or the mock
//! server of the test support on 127.0.0.1.
//!
//! `ok_*` tests check behaviour the review relies on (some print measured numbers). `obs_*` tests
//! pin down current behaviour the report discusses.
//!
//! The ITE and QuadCast S simulations are those of `review-tests/phase-5-attempt-5.rs` (written
//! from OpenRGB's, quadcastrgb's and liquidctl's sources), with a history of the `32` mode values
//! and of the count classes added.

#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tessera_config::fx::RgbBackend;

use super::support::*;
use crate::color::Rgb;
use crate::fusion2;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, Selector, UsbDevice};
use crate::openrgb::protocol::testing::TestController;
use crate::spec::{NativeDevice, Settings, WorkerKey};
use crate::worker::{Discovered, Link, StatusKey, Timing};
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;

// ================================================================================================
// P5v5-M1: OpenRGB controllers of natively driven devices
// ================================================================================================

fn controller(name: &str, location: &str) -> crate::openrgb::Controller {
    let t = TestController { location: location.into(), ..TestController::new(name, &[("Z", 2)]) };
    crate::openrgb::Controller::new(crate::openrgb::protocol::parse_controller_data(&t.encode(3), 3).unwrap())
}

fn native(name: &str, backend: RgbBackend, matcher: Option<&str>) -> NativeDevice {
    NativeDevice { name: name.into(), backend, matcher: matcher.map(str::to_owned) }
}

/// What `auto_add` adds and what it reports as natively driven, for the controllers `cs`.
fn split(cs: Vec<crate::openrgb::Controller>, natives: Vec<NativeDevice>) -> (Vec<String>, Vec<String>) {
    let settings = Settings { auto_add: true, native: natives.into(), ..Settings::default() };
    let link = Link { state: ConnectionState::Connected, error: None };
    let d = crate::openrgb::derive("127.0.0.1:6742", &[], &settings, &link, &Discovered::OpenRgb(cs.into()));
    let added = d.targets.iter().map(|t| t.name.clone()).collect();
    let left_out = d
        .statuses
        .iter()
        .filter(|e| matches!(e.key, StatusKey::Native(_)))
        .map(|e| {
            assert_eq!(e.status.state, ConnectionState::Disabled);
            assert!(e.status.error.as_deref().is_some_and(|w| w.contains("Supported Devices")));
            e.status.name.clone()
        })
        .collect();
    (added, left_out)
}

/// Windows device paths as OpenRGB reports them (`HID: ` + hidapi's path; upper or lower case),
/// SMBus/I2C locations of RAM and graphics cards (also with "Fusion" in the name: Gigabyte's GPU
/// and SMBus controllers are not the USB controller), Bluetooth HID paths (`_VID&0002…`) and
/// libusb locations: only the devices the native backends drive are left out.
#[test]
fn ok_native_detection_location_formats() {
    let guid = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let cs = vec![
        controller("HyperX Quadcast S", &format!(r"HID: \\?\HID#VID_03F0&PID_028C&MI_00#7&1A2B3C4D&0&0000#{guid}")),
        // OpenRGB also lists the audio device's id as a QuadCast S LED controller.
        controller("HyperX Quadcast S", &format!(r"HID: \\?\hid#vid_03f0&pid_0294&mi_00#7&2b&0&0000#{guid}")),
        controller("X570 AORUS ELITE", &format!(r"HID: \\?\HID#VID_048D&PID_8297&Col02#6&2B3C4D5E&0&0001#{guid}")),
        controller("Corsair Hydro H115i Platinum", &format!(r"HID: \\?\hid#vid_1b1c&pid_0c17#7&3c&0&0000#{guid}")),
        controller("ROCCAT Kone Aimo 16K", &format!(r"HID: \\?\hid#vid_1e7d&pid_2e2c&mi_00#7&4d&0&0000#{guid}")),
        controller("Gigabyte RTX2070S Gaming OC", "I2C: NVIDIA NvAPI I2C on GPU: 0, address 0x47"),
        controller("Gigabyte RGB Fusion 2 GPU", "I2C: NVIDIA NvAPI I2C on GPU: 0, address 0x48"),
        controller("Gigabyte RGB Fusion 2 SMBus", "I2C: PIIX4 SMBus at 0x0B00, address 0x68"),
        controller("G.Skill Trident Z Neo", "I2C: PIIX4 SMBus at 0x0B00, address 0x08"),
        controller(
            "Logitech G915",
            &format!(
                r"HID: \\?\HID#{{00001124-0000-1000-8000-00805f9b34fb}}_VID&0002046d_PID&b35f&Col01#8&1&0&0000#{guid}"
            ),
        ),
        controller("Corsair K70 RGB Platinum", &format!(r"HID: \\?\hid#vid_1b1c&pid_1b2d&mi_01#7&5e&0&0000#{guid}")),
        controller("Some Strip", "USB: 1-4"),
    ];
    let natives = vec![
        native("Mic", RgbBackend::HyperxMic, None),
        native("Board", RgbBackend::GigabyteFusion2, None),
        native("AIO", RgbBackend::CorsairHydro, Some("1b1c:0c17")),
        native("Mouse", RgbBackend::Roccat, None),
    ];
    let (added, left_out) = split(cs, natives);
    eprintln!("added: {added:?}\nleft out: {left_out:?}");
    assert_eq!(
        left_out,
        [
            "HyperX Quadcast S",
            "HyperX Quadcast S",
            "X570 AORUS ELITE",
            "Corsair Hydro H115i Platinum",
            "ROCCAT Kone Aimo 16K"
        ]
    );
    assert_eq!(
        added,
        [
            "Gigabyte RTX2070S Gaming OC",
            "Gigabyte RGB Fusion 2 GPU",
            "Gigabyte RGB Fusion 2 SMBus",
            "G.Skill Trident Z Neo",
            "Logitech G915",
            "Corsair K70 RGB Platinum",
            "Some Strip"
        ]
    );
}

/// A HID interface of `vid:pid` as this PC lists it.
fn interface(vid: u16, pid: u16, manufacturer: &str, product: &str, usage: (u16, u16)) -> HidDevice {
    HidDevice {
        vid,
        pid,
        usage_page: usage.0,
        usage: usage.1,
        manufacturer: manufacturer.into(),
        product: product.into(),
        ..HidDevice::default()
    }
}

/// `controller` with the HID interfaces of its ids listed (as the OpenRGB worker does for a
/// server on this PC with natively driven devices).
fn listed(mut c: crate::openrgb::Controller, interfaces: Vec<HidDevice>) -> crate::openrgb::Controller {
    c.interfaces = Some(interfaces.into());
    c
}

const RAW_HID: (u16, u16) = (crate::qmk::USAGE_PAGE, crate::qmk::USAGE);
const KEYBOARD: (u16, u16) = (0x01, 0x06);

/// P5v6-N2 (was `obs_native_detection_gaps`, which pinned the gaps): a QMK keyboard is recognised
/// without a `vid:pid` `match` too, and a text `match` leaves out only the devices whose
/// manufacturer and product name contain it, as the native backend picks its device.
/// * QMK: by its raw HID interface (usage page `ff60`, usage `61`; without `match` any keyboard
///   with one, the backend takes the first), a text `match` against its strings; without the
///   listed interfaces by the controller's name.
/// * HyperX `match = "duocast"`: only the DuoCast; without the listed interfaces every HyperX
///   microphone (the safe side, as before).
#[test]
fn p5v6_n2_native_detection_with_text_matches_and_qmk() {
    let guid = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let keyboard =
        || controller("GMMK V2 96 ISO", &format!(r"HID: \\?\hid#vid_320f&pid_505a&mi_01#7&6f&0&0000#{guid}"));
    let gmmk = |usage| {
        vec![
            interface(0x320f, 0x505a, "Glorious", "GMMK V2 96 ISO", KEYBOARD),
            interface(0x320f, 0x505a, "Glorious", "GMMK V2 96 ISO", usage),
        ]
    };
    let qmk = |m: Option<&str>| vec![native("Keys", RgbBackend::Qmk, m)];
    // Without the listed interfaces: by the controller's name.
    let (added, left_out) = split(vec![keyboard()], qmk(Some("gmmk")));
    assert_eq!((added, left_out), (Vec::<String>::new(), vec!["GMMK V2 96 ISO".to_owned()]));
    assert_eq!(split(vec![keyboard()], qmk(Some("keychron"))).0, ["GMMK V2 96 ISO"]);
    assert_eq!(split(vec![keyboard()], qmk(None)).0, ["GMMK V2 96 ISO"], "nothing to tell it is QMK");
    // With them: a raw HID interface whose strings contain the text, or any one without `match`.
    assert_eq!(split(vec![listed(keyboard(), gmmk(RAW_HID))], qmk(Some("gmmk"))).1, ["GMMK V2 96 ISO"]);
    assert_eq!(split(vec![listed(keyboard(), gmmk(RAW_HID))], qmk(Some("glorious gmmk"))).1, ["GMMK V2 96 ISO"]);
    assert_eq!(split(vec![listed(keyboard(), gmmk(RAW_HID))], qmk(None)).1, ["GMMK V2 96 ISO"]);
    assert_eq!(split(vec![listed(keyboard(), gmmk(RAW_HID))], qmk(Some("keychron"))).0, ["GMMK V2 96 ISO"]);
    assert_eq!(split(vec![listed(keyboard(), gmmk((0xff1c, 0x92)))], qmk(None)).0, ["GMMK V2 96 ISO"], "no QMK");
    assert_eq!(split(vec![listed(keyboard(), gmmk((0xff1c, 0x92)))], qmk(Some("gmmk"))).0, ["GMMK V2 96 ISO"]);
    // `vid:pid` as before.
    assert_eq!(split(vec![keyboard()], qmk(Some("320f:505a"))).1, ["GMMK V2 96 ISO"]);

    let quadcast =
        || controller("HyperX Quadcast S", &format!(r"HID: \\?\hid#vid_03f0&pid_028c&mi_00#7&1&0&0000#{guid}"));
    let duocast = || controller("HyperX DuoCast", &format!(r"HID: \\?\hid#vid_03f0&pid_098c&mi_00#7&2&0&0000#{guid}"));
    let mic = |m: &str| vec![native("Mic", RgbBackend::HyperxMic, Some(m))];
    let mics = || {
        vec![
            listed(quadcast(), vec![interface(0x03f0, 0x028c, "HP, Inc", "HyperX QuadCast S", (0xff90, 0xff00))]),
            listed(duocast(), vec![interface(0x03f0, 0x098c, "HP, Inc", "HyperX DuoCast", (0xff90, 0xff00))]),
        ]
    };
    assert_eq!(
        split(mics(), mic("duocast")),
        (vec!["HyperX Quadcast S".to_owned()], vec!["HyperX DuoCast".to_owned()])
    );
    assert_eq!(split(mics(), mic("hyperx")).1, ["HyperX Quadcast S", "HyperX DuoCast"], "both fit the text");
    assert_eq!(split(mics(), mic("hp, inc hyperx quadcast")).1, ["HyperX Quadcast S"]);
    // Without the listed interfaces: every HyperX microphone, as before.
    assert_eq!(split(vec![quadcast(), duocast()], mic("duocast")).1, ["HyperX Quadcast S", "HyperX DuoCast"]);
    // A listed device without interfaces (gone since OpenRGB found it) is not driven natively.
    assert_eq!(split(vec![listed(quadcast(), Vec::new())], mic("quadcast")).0, ["HyperX Quadcast S"]);
}

/// A simulated device that answers nothing.
struct Silent;

impl SimDevice for Silent {}

/// P5v6-N2 end to end: the OpenRGB worker of a server on this PC lists the HID interfaces of the
/// controllers' USB ids (on the simulated bus) and leaves out only the microphone the native
/// backend's text `match` selects; the other one is added automatically. Nothing touches a real
/// device: the HID bus is simulated, the OpenRGB server is the mock on 127.0.0.1.
#[test]
fn p5v6_n2_the_openrgb_worker_lists_the_interfaces_of_native_devices() {
    let guid = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let at = |name: &str, location: String| TestController { location, ..TestController::new(name, &[("Z", 2)]) };
    let server = MockOpenRgb::start(
        vec![
            at("HyperX Quadcast S", format!(r"HID: \\?\hid#vid_03f0&pid_028c&mi_00#7&1&0&0000#{guid}")),
            at("HyperX DuoCast", format!(r"HID: \\?\hid#vid_03f0&pid_098c&mi_00#7&2&0&0000#{guid}")),
            at("G.Skill Trident Z Neo", "I2C: PIIX4 SMBus at 0x0B00, address 0x08".into()),
        ],
        Some(4),
    );
    let silent: SimHandle = Arc::new(Mutex::new(Silent));
    let bus = SimBus {
        hid: vec![
            (interface(0x03f0, 0x028c, "HP, Inc", "HyperX QuadCast S", (0xff90, 0xff00)), silent.clone()),
            (interface(0x03f0, 0x098c, "HP, Inc", "HyperX DuoCast", (0xff90, 0xff00)), silent),
        ],
        usb: Vec::new(),
    };
    let cfg = config(json!({
        "enabled": true,
        "fps": 60,
        "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": true },
        "devices": [{ "name": "Mic", "backend": "hyperx-mic", "match": "DuoCast" }]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(bus));
    let mut m = DeviceManager::with_timing(&cfg, timing);
    let seen = wait_for("the OpenRGB entries", T, || {
        m.render(&gradient, 1.0);
        let list = m.devices();
        let openrgb: Vec<(String, ConnectionState)> =
            list.iter().filter(|d| d.backend == RgbBackend::Openrgb).map(|d| (d.name.clone(), d.state)).collect();
        let settled = openrgb.iter().all(|(_, s)| matches!(s, ConnectionState::Connected | ConnectionState::Disabled));
        (openrgb.len() == 3 && settled).then_some(openrgb)
    });
    assert_eq!(
        seen,
        [
            ("HyperX Quadcast S".to_owned(), ConnectionState::Connected),
            ("G.Skill Trident Z Neo".to_owned(), ConnectionState::Connected),
            ("HyperX DuoCast".to_owned(), ConnectionState::Disabled),
        ]
    );
}

/// The list of native devices only goes to OpenRGB workers of a server on this PC.
#[test]
fn ok_native_list_only_for_local_servers() {
    let natives_for = |host: &str| {
        let cfg = config(json!({
            "enabled": true,
            "openrgb": { "host": host, "auto_add": true },
            "devices": [{ "name": "Mic", "backend": "hyperx-mic" }]
        }));
        let plan = crate::spec::plan(&cfg);
        let w = plan.workers.iter().find(|w| matches!(w.key, WorkerKey::OpenRgb { .. })).unwrap();
        w.settings.native.len()
    };
    // P5v6-N2: also the long form of ::1 (and this PC's own addresses and name, see
    // `this_pc.rs`).
    for host in ["127.0.0.1", "localhost", " LocalHost ", "127.0.0.2", "::1", "[::1]", "0:0:0:0:0:0:0:1"] {
        assert_eq!(natives_for(host), 1, "{host}");
    }
    // Changed against the original: "192.168.1.10" may be this PC's own address now; an address
    // of the documentation range (TEST-NET-1) never is.
    for host in ["192.0.2.10", "nas.local"] {
        assert_eq!(natives_for(host), 0, "{host}");
    }
}

/// Waiting for stopping workers: USB workers wait for every stopping worker of their own
/// backend, never for another backend; network workers for the same peer only.
#[test]
fn ok_waits_for_only_the_same_backend_or_peer() {
    let sel = |m: Option<&str>| Selector { matcher: m.map(str::to_owned), exclude: Vec::new() };
    let mouse_a = WorkerKey::Roccat { select: sel(None) };
    let mouse_b = WorkerKey::Roccat { select: sel(Some("1e7d:2e2c")) };
    let mic = WorkerKey::HyperxMic { select: sel(None) };
    let board = WorkerKey::GigabyteFusion2 { select: sel(None), zones: Vec::new() };
    let openrgb = WorkerKey::OpenRgb { host: "127.0.0.1".into(), port: 6742 };
    let other_openrgb = WorkerKey::OpenRgb { host: "127.0.0.1".into(), port: 6743 };
    assert!(mouse_b.waits_for(&mouse_a) && mouse_a.waits_for(&mouse_b));
    assert!(!mic.waits_for(&mouse_a) && !board.waits_for(&mic) && !mouse_a.waits_for(&board));
    assert!(!openrgb.waits_for(&mouse_a) && !mouse_a.waits_for(&openrgb));
    assert!(openrgb.waits_for(&openrgb.clone()) && !openrgb.waits_for(&other_openrgb));
}

// ================================================================================================
// Gigabyte RGB Fusion 2 (simulation of review-tests/phase-5-attempt-5.rs, with histories)
// ================================================================================================

const BLUE: Rgb = [0, 0, 255];
const RED: Rgb = [255, 0, 0];
const CAPACITY: [usize; 5] = [32, 64, 256, 512, 1024];
const STRIP_BITS: [u8; 4] = [0x01, 0x02, 0x08, 0x10];

#[derive(Debug)]
struct Ite {
    pid: u16,
    counts: [u8; 3],
    power_on_counts: [u8; 3],
    mode: u8,
    /// Every `32` value written, with the time.
    modes: Vec<(Instant, u8)>,
    /// Every `34` value written.
    count_writes: Vec<[u8; 3]>,
    effects: [Option<Rgb>; 8],
    host_written: [bool; 8],
    shown: [Option<Rgb>; 8],
    strips: [Vec<u8>; 4],
    reply: Option<[u8; 64]>,
    /// Every accepted report, with the time.
    commands: Vec<(Instant, Vec<u8>)>,
    violations: Vec<String>,
}

impl Ite {
    fn new(pid: u16, counts: [u8; 3]) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            pid,
            counts,
            power_on_counts: counts,
            mode: 0,
            modes: Vec::new(),
            count_writes: Vec::new(),
            effects: [Some(BLUE); 8],
            host_written: [false; 8],
            shown: [Some(BLUE); 8],
            strips: Default::default(),
            reply: None,
            commands: Vec::new(),
            violations: Vec::new(),
        }))
    }

    fn class(&self, strip: usize) -> u8 {
        let b = self.counts[strip / 2];
        if strip.is_multiple_of(2) { b & 0x0F } else { b >> 4 }
    }

    /// The colours of D_LED header `strip` if it shows the host's colours (GRB order).
    fn visible_strip(&self, strip: usize) -> Option<Vec<Rgb>> {
        (self.mode & STRIP_BITS[strip] != 0).then(|| self.strips[strip].chunks(3).map(|c| [c[1], c[0], c[2]]).collect())
    }

    /// liquidctl: on wake from sleep "the ITE controller will be reset and all color modes will
    /// revert to fixed blue".
    fn reset(&mut self) {
        self.mode = 0;
        self.counts = self.power_on_counts;
        self.effects = [Some(BLUE); 8];
        self.host_written = [false; 8];
        self.shown = [Some(BLUE); 8];
        self.strips = Default::default();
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

    fn since(&self, t: Instant) -> Vec<Vec<u8>> {
        self.commands.iter().filter(|(at, _)| *at >= t).map(|(_, r)| r.clone()).collect()
    }
}

impl SimDevice for Ite {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if data.len() != 64 || data[0] != 0xCC {
            self.violations.push(format!("a report of {} bytes", data.len()));
            return Err(io::Error::other("bad report"));
        }
        let zeros = |from: usize| data[from..].iter().all(|b| *b == 0);
        let command = data[1];
        let ok = match command {
            0x60 => {
                self.reply = Some(self.info());
                zeros(2)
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
                }
                good
            }
            0x32 => {
                let good = data[2] & !0x03 == 0 && zeros(3);
                if good {
                    self.mode = data[2];
                    self.modes.push((Instant::now(), data[2]));
                }
                good
            }
            0x34 => {
                let good = zeros(5) && data[2..5].iter().all(|b| (b & 0x0F) <= 4 && (b >> 4) <= 4);
                if good {
                    self.counts.copy_from_slice(&data[2..5]);
                    self.count_writes.push(self.counts);
                }
                good
            }
            0x58 | 0x59 => {
                let strip = usize::from(command - 0x58);
                let offset = usize::from(u16::from_le_bytes([data[2], data[3]]));
                let n = usize::from(data[4]);
                let good = n > 0 && n <= 57 && n.is_multiple_of(3) && offset.is_multiple_of(3) && zeros(5 + n);
                if good {
                    if (offset + n) / 3 > CAPACITY[usize::from(self.class(strip))] {
                        self.violations.push(format!("D_LED{}: beyond the count class", strip + 1));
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
        self.commands.push((Instant::now(), data.to_vec()));
        Ok(())
    }

    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        if id != 0xCC {
            self.violations.push(format!("read of report {id:#04x}"));
        }
        self.reply.take().map(|r| r.to_vec()).ok_or_else(|| io::Error::other("nothing requested"))
    }
}

struct IteBus {
    sim: SimBus,
    opened: Arc<Mutex<usize>>,
}

impl HidBus for IteBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        self.sim.devices(filter)
    }

    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        self.sim.usb_devices()
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        *self.opened.lock().unwrap() += 1;
        self.sim.open(device)
    }

    fn mainboard(&self) -> Option<String> {
        Some("X570 AORUS ELITE".into())
    }
}

fn ite_collection(pid: u16) -> HidDevice {
    HidDevice {
        vid: 0x048D,
        pid,
        usage_page: 0xFF89,
        usage: 0xCC,
        product: "ITE Device(8595)".into(),
        feature_len: 64,
        path: format!(
            r"\\?\hid#vid_048d&pid_{pid:04x}&col02#6&2b3c4d5e&0&0001#{{4d1e55b2-f16f-11cf-88cb-001111000030}}"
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

fn rgb(devices: Value, fps: u32) -> tessera_config::RgbConfig {
    config(json!({ "enabled": true, "fps": fps, "openrgb": { "enabled": false }, "devices": devices }))
}

fn ite_manager(c: &Arc<Mutex<Ite>>, devices: Value, fps: u32, idle: Duration) -> (DeviceManager, Arc<Mutex<usize>>) {
    let pid = c.lock().unwrap().pid;
    let opened = Arc::new(Mutex::new(0));
    let sim = SimBus { hid: vec![(ite_collection(pid), c.clone())], usb: Vec::new() };
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(IteBus { sim, opened: opened.clone() }));
    timing.idle_tick = idle;
    (DeviceManager::with_timing(&rgb(devices, fps), timing), opened)
}

fn render_for(m: &mut DeviceManager, duration: Duration, every: Duration, sample: &dyn Fn(f32, f32, f32) -> [f32; 3]) {
    let start = Instant::now();
    while start.elapsed() < duration {
        let t = start.elapsed().as_secs_f32();
        m.render(&|x, y| sample(x, y, t), 1.0);
        std::thread::sleep(every);
    }
}

fn owners_board() -> Value {
    json!([
        fusion_device("Mainboard", None, None, 0.0, 0.3),
        fusion_device("Front strip", Some("D_LED1"), Some(30), 0.4, 0.2),
        fusion_device("Top fans", Some("D_LED2"), Some(24), 0.7, 0.2),
    ])
}

fn all_red(s: &Ite, leds: (usize, usize)) -> bool {
    s.shown.iter().filter(|z| **z == Some(RED)).count() == 4
        && s.visible_strip(0).is_some_and(|v| v.len() == leds.0 && v.iter().all(|c| *c == RED))
        && s.visible_strip(1).is_some_and(|v| v.len() == leds.1 && v.iter().all(|c| *c == RED))
}

/// The refresh on the owner's board (fixed zones, D_LED1 with 30 and D_LED2 with 24 LEDs): how
/// many reports it costs with a still picture (fx sends 2 frames per second then), with a moving
/// effect and while off, and that it never hands a header back in between (`32 00`, which would
/// flash the controller's own effect) nor sends anything but lighting reports.
#[test]
fn ok_fusion2_refresh_load_and_safety_on_the_owner_s_board() {
    let c = Ite::new(0x8297, [0; 3]);
    let (mut m, opened) = ite_manager(&c, owners_board(), 30, Duration::from_millis(500));
    let red = |_: f32, _: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("red", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        std::thread::sleep(Duration::from_millis(16));
        all_red(&c.lock().unwrap(), (30, 24)).then_some(())
    });
    std::thread::sleep(Duration::from_millis(100));

    // A still picture at 2 frames per second (RGB_KEEPALIVE_FPS) for 8.2 s.
    let t0 = Instant::now();
    render_for(&mut m, Duration::from_millis(8200), Duration::from_millis(500), &red);
    let still = c.lock().unwrap().since(t0);
    let refreshes = still.iter().filter(|r| r[1] == 0x32).count();
    let mut kinds: Vec<u8> = still.iter().map(|r| r[1]).collect();
    kinds.dedup();
    eprintln!(
        "still picture, 8.2 s at 2 fps: {} reports, {refreshes} refreshes ({:.1} reports per refresh)",
        still.len(),
        still.len() as f32 / refreshes.max(1) as f32
    );
    assert!((3..=5).contains(&refreshes), "{refreshes} refreshes in 8.2 s");
    assert!(still.len() <= 11 * refreshes, "{} reports", still.len());

    // A moving effect at 30 updates per second for 4.2 s: the refresh adds a few reports.
    let t1 = Instant::now();
    render_for(&mut m, Duration::from_millis(4200), Duration::from_millis(16), &|x, _, t| {
        [(x + t) % 1.0, 1.0 - (x + t) % 1.0, 0.5]
    });
    let moving = c.lock().unwrap().since(t1);
    let modes = moving.iter().filter(|r| r[1] == 0x32).count();
    eprintln!("moving effect, 4.2 s: {} reports, {modes} mode reports", moving.len());
    assert!((1..=3).contains(&modes), "{modes} mode reports while moving");

    // Off for 3 s without frames: nothing.
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(1)));
    std::thread::sleep(Duration::from_millis(100));
    let t2 = Instant::now();
    std::thread::sleep(Duration::from_secs(3));
    let off = c.lock().unwrap().since(t2).len();
    eprintln!("off, 3 s: {off} reports");
    assert_eq!(off, 0);

    m.shutdown();
    let s = c.lock().unwrap();
    assert!(s.violations.is_empty(), "{:?}", s.violations);
    // `32 00` only once, at the very end (the hand-back).
    let zeros: Vec<usize> = s.modes.iter().enumerate().filter(|(_, (_, v))| *v == 0).map(|(i, _)| i).collect();
    assert_eq!(zeros, [s.modes.len() - 1], "a header was handed back while running: {:?}", s.modes);
    assert_eq!(*opened.lock().unwrap(), 1, "the controller was opened again");
}

/// With a raised count class (a strip of 40 LEDs needs class 1), the refresh writes the raised
/// class again – never a lowered one – and the class from before is written back on exit.
#[test]
fn ok_fusion2_refresh_keeps_the_raised_count_class() {
    let c = Ite::new(0x8297, [0; 3]);
    let devices = json!([fusion_device("Strip", Some("D_LED1"), Some(40), 0.0, 1.0)]);
    let (mut m, _) = ite_manager(&c, devices, 30, Duration::from_millis(500));
    render_for(&mut m, fusion2::REFRESH * 3 + Duration::from_millis(300), Duration::from_millis(100), &|_, _, _| {
        [1.0, 0.0, 0.0]
    });
    // A reset in between: the refresh brings the raised class back.
    c.lock().unwrap().reset();
    render_for(&mut m, fusion2::REFRESH + Duration::from_millis(500), Duration::from_millis(100), &|_, _, _| {
        [1.0, 0.0, 0.0]
    });
    let visible = c.lock().unwrap().visible_strip(0);
    m.shutdown();
    let s = c.lock().unwrap();
    eprintln!("count writes: {:02x?}", s.count_writes);
    assert!(visible.is_some_and(|v| v.len() == 40 && v.iter().all(|c| *c == RED)), "strip after the reset");
    let (last, running) = s.count_writes.split_last().unwrap();
    assert!(running.len() >= 3, "the refresh did not resend the class: {:02x?}", s.count_writes);
    assert!(running.iter().all(|w| *w == [0x01, 0, 0]), "{:02x?}", s.count_writes);
    assert_eq!(*last, [0, 0, 0], "not handed back");
    assert!(s.violations.is_empty(), "{:?}", s.violations);
}

/// Resume while the LEDs are off (the usual case: `off_when_idle` turned them off for the
/// suspend): the controller is opened anew and gets black only, never the last frame.
#[test]
fn ok_fusion2_resume_while_off_sends_only_black() {
    let c = Ite::new(0x8297, [0; 3]);
    let (mut m, opened) = ite_manager(&c, owners_board(), 30, Duration::from_millis(500));
    wait_for("red", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        std::thread::sleep(Duration::from_millis(16));
        all_red(&c.lock().unwrap(), (30, 24)).then_some(())
    });
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(1)));
    std::thread::sleep(Duration::from_millis(100));
    c.lock().unwrap().reset();
    let t = Instant::now();
    m.resumed();
    m.resumed();
    std::thread::sleep(Duration::from_millis(600));
    let s = c.lock().unwrap();
    let after = s.since(t);
    eprintln!("after the resume while off: {} reports, opened {} times", after.len(), *opened.lock().unwrap());
    assert!(*opened.lock().unwrap() >= 2, "not opened anew");
    for r in &after {
        match r[1] {
            0x20..=0x27 => assert_eq!(&r[14..17], &[0, 0, 0], "a colour while off: {r:02x?}"),
            0x58 | 0x59 => assert!(r[5..5 + usize::from(r[4])].iter().all(|b| *b == 0), "a colour while off"),
            _ => {}
        }
    }
    // The fixed zones of the X570 AORUS ELITE (LED1, LED2, LED4, LED5) are black, the D_LED
    // headers show the host's black; the other registers were never touched.
    assert!([0, 1, 3, 4].iter().all(|z| s.shown[*z] == Some([0; 3])), "{:?}", s.shown);
    assert!([2, 5, 6, 7].iter().all(|z| s.shown[*z] == Some(BLUE)), "{:?}", s.shown);
    for strip in 0..2 {
        assert!(s.visible_strip(strip).is_some_and(|v| v.iter().all(|c| *c == [0; 3])), "D_LED{}", strip + 1);
    }
    assert!(s.violations.is_empty(), "{:?}", s.violations);
}

/// Several resume events, one during a configuration change that replaces the worker (another
/// LED count: the new worker waits for the retiring one): no deadlock, no second session at the
/// same time, the new picture comes within a second or two.
#[test]
fn ok_fusion2_resumes_and_a_replacement_do_not_block() {
    let c = Ite::new(0x8297, [0; 3]);
    let (mut m, _) = ite_manager(&c, owners_board(), 30, Duration::from_millis(500));
    render_for(&mut m, Duration::from_millis(300), Duration::from_millis(16), &|x, y, _| [x, y, 0.4]);
    let start = Instant::now();
    for _ in 0..3 {
        m.resumed();
        render_for(&mut m, Duration::from_millis(40), Duration::from_millis(16), &|x, y, _| [x, y, 0.4]);
    }
    let devices = json!([
        fusion_device("Mainboard", None, None, 0.0, 0.3),
        fusion_device("Front strip", Some("D_LED1"), Some(32), 0.4, 0.2),
        fusion_device("Top fans", Some("D_LED2"), Some(24), 0.7, 0.2),
    ]);
    m.update_config(&rgb(devices, 30));
    m.resumed();
    m.resumed();
    wait_for("red with the new LED count", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        std::thread::sleep(Duration::from_millis(16));
        all_red(&c.lock().unwrap(), (32, 24)).then_some(())
    });
    let took = start.elapsed();
    let states: Vec<(String, ConnectionState)> = m.devices().into_iter().map(|d| (d.name, d.state)).collect();
    let t = Instant::now();
    m.shutdown();
    eprintln!("red after {took:?}; shutdown {:?}; {states:?}", t.elapsed());
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert!(states.iter().all(|(_, s)| *s == ConnectionState::Connected), "{states:?}");
    assert!(c.lock().unwrap().violations.is_empty(), "{:?}", c.lock().unwrap().violations);
}

// ================================================================================================
// HyperX QuadCast S (simulation of review-tests/phase-5-attempt-5.rs)
// ================================================================================================

fn quadcastrgb_header() -> [u8; 64] {
    let mut h = [0u8; 64];
    h[0] = 0x04;
    h[1] = 0xF2;
    h[8] = 0x01;
    h
}

#[derive(Debug, Default)]
struct QuadCastS {
    armed: bool,
    upper: Rgb,
    frames: Vec<Instant>,
    violations: Vec<String>,
}

impl SimDevice for QuadCastS {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if data.len() != 65 || data[0] != 0 {
            self.violations.push(format!("{} bytes", data.len()));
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
            self.frames.push(Instant::now());
            return Ok(());
        }
        self.violations.push(format!("unexpected report {r:02x?}"));
        Err(io::Error::other("refused"))
    }
}

/// A bus whose microphone can vanish (as during a re-enumeration after the wake-up).
#[derive(Clone)]
struct MicBus {
    inner: Arc<SimBus>,
    present: Arc<AtomicBool>,
    opened: Arc<Mutex<Vec<Instant>>>,
}

impl HidBus for MicBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        if self.present.load(Ordering::SeqCst) { self.inner.devices(filter) } else { Ok(Vec::new()) }
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        self.opened.lock().unwrap().push(Instant::now());
        self.inner.open(device)
    }
}

fn mic_bus(mic: &Arc<Mutex<QuadCastS>>) -> MicBus {
    let device = HidDevice {
        vid: 0x03F0,
        pid: 0x028C,
        usage_page: 0xFF90,
        usage: 0xFF00,
        interface: Some(0),
        manufacturer: "HP, Inc".into(),
        product: "HyperX QuadCast S".into(),
        feature_len: 65,
        path: r"\\?\hid#vid_03f0&pid_028c&mi_00#7&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}".into(),
        ..HidDevice::default()
    };
    let handle: SimHandle = mic.clone();
    MicBus {
        inner: Arc::new(SimBus { hid: vec![(device, handle)], usb: Vec::new() }),
        present: Arc::new(AtomicBool::new(true)),
        opened: Arc::default(),
    }
}

fn mic_manager(bus: &MicBus) -> DeviceManager {
    mic_manager_with(bus, fast_timing())
}

fn mic_manager_with(bus: &MicBus, mut timing: Timing) -> DeviceManager {
    let devices = json!([{ "name": "Mic", "backend": "hyperx-mic", "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }]);
    timing.hid_bus = BusHandle(Arc::new(bus.clone()));
    DeviceManager::with_timing(&rgb(devices, 120), timing)
}

/// Many resume events while frames come: every reopen starts with a whole frame (header, then
/// colours), never a broken one, and the frames go on.
#[test]
fn ok_hyperx_reopens_without_broken_frames() {
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let bus = mic_bus(&mic);
    let mut m = mic_manager(&bus);
    render_for(&mut m, Duration::from_millis(300), Duration::from_millis(5), &|x, y, t| [(x + t) % 1.0, y, 0.4]);
    for _ in 0..20 {
        m.resumed();
        render_for(&mut m, Duration::from_millis(25), Duration::from_millis(5), &|x, y, t| [(x + t) % 1.0, y, 0.4]);
    }
    let frames = mic.lock().unwrap().frames.len();
    render_for(&mut m, Duration::from_millis(300), Duration::from_millis(5), &|_, _, _| [0.0, 1.0, 0.0]);
    let opened = bus.opened.lock().unwrap().len();
    m.shutdown();
    let s = mic.lock().unwrap();
    eprintln!("opened {opened} times, {} frames", s.frames.len());
    assert!(opened >= 10, "opened {opened} times");
    assert!(s.frames.len() > frames, "frames stopped");
    assert_eq!(s.upper, [0, 255, 0]);
    assert!(s.violations.is_empty(), "{:?}", s.violations);
}

/// P5v6-N1 (Niedrig): after a stable session, a reopen whose first attempt finds no device (the
/// microphone is still re-enumerating after the wake-up) waited with the backoff that grew at
/// start-up (30 s in production, 2 s here) instead of starting from the shortest one (1 s, 20 ms
/// here): the failure path reset the backoff after a stable session, the reopen did not.
///
/// The cap is raised from `fast_timing`'s 200 ms to 2 s, so that the grown backoff (2 s) stays far
/// above the bound of 500 ms on a loaded machine, and the shortest one (20 ms) far below it.
#[test]
fn p5v6_n1_reopen_after_a_stable_session_starts_with_the_shortest_backoff() {
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let bus = mic_bus(&mic);
    // Not there at start-up for a while: the backoff grows to its cap (attempts after 20, 40, …,
    // 1280 ms; the one after 2.5 s finds the microphone and leaves the next wait at 2 s).
    bus.present.store(false, Ordering::SeqCst);
    let mut timing = fast_timing();
    timing.backoff_max = Duration::from_secs(2);
    let mut m = mic_manager_with(&bus, timing);
    render_for(&mut m, Duration::from_millis(1500), Duration::from_millis(5), &|x, y, _| [x, y, 0.4]);
    bus.present.store(true, Ordering::SeqCst);
    wait_for("frames", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (!mic.lock().unwrap().frames.is_empty()).then_some(())
    });
    // A long, stable session (stable_after is 10 s with fast_timing).
    render_for(&mut m, Duration::from_millis(10_500), Duration::from_millis(20), &|x, y, _| [x, y, 0.4]);
    // The PC wakes up; the microphone is briefly gone.
    bus.present.store(false, Ordering::SeqCst);
    m.resumed();
    render_for(&mut m, Duration::from_millis(30), Duration::from_millis(5), &|x, y, _| [x, y, 0.4]);
    bus.present.store(true, Ordering::SeqCst);
    let back = Instant::now();
    let frames = mic.lock().unwrap().frames.len();
    wait_for("frames again", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        (mic.lock().unwrap().frames.len() > frames).then_some(())
    });
    let took = back.elapsed();
    m.shutdown();
    eprintln!("frames again {took:?} after the microphone came back");
    assert!(took < Duration::from_millis(500), "the reopen waited {took:?} (backoff from start-up)");
}

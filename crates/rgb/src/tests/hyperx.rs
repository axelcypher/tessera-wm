//! The HyperX microphone backend against simulated LED controllers: a QuadCast S with HP ids
//! (its audio device next to it, as on the owner's PC) that takes the display header and the
//! colours as feature reports and returns to its own lighting without them, and a QuadCast 2 S
//! that answers every output report. Any other report fails the test: nothing but lighting is
//! ever sent, and only the lighting collection is ever opened.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::color::Rgb;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink};
use crate::hyperx::{MATRIX_KEEPALIVE, MATRIX_LEDS, MIN_INTERVAL, ZONES_KEEPALIVE, matrix_cell};
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;
/// How long the simulated QuadCast S keeps the host's colours without a frame (the real one: not
/// known; the sources repeat the frame every 50–55 ms). Generous, so that a busy test machine
/// does not fail the keepalive test.
const FALLBACK: Duration = Duration::from_millis(250);

/// A simulated QuadCast S LED controller.
#[derive(Debug, Default)]
struct QuadCastS {
    /// A display header came, and its colour report is due.
    armed: bool,
    upper: Rgb,
    lower: Rgb,
    /// When each frame (a header and its colours) was complete.
    frames: Vec<Instant>,
    /// Unplugged: every report fails.
    gone: bool,
}

impl QuadCastS {
    /// Whether it shows the host's colours at `now` (a frame came recently), not its own lighting.
    fn host(&self, now: Instant) -> bool {
        self.frames.last().is_some_and(|t| now.duration_since(*t) < FALLBACK)
    }
}

impl SimDevice for QuadCastS {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if self.gone {
            return Err(io::Error::new(io::ErrorKind::NotConnected, "the device is not connected"));
        }
        assert_eq!((data.len(), data[0]), (65, 0), "report id 0, then 64 bytes: {data:?}");
        let r = &data[1..];
        match (r[0], r[1]) {
            (0x04, 0xF2) => {
                assert_eq!(&r[2..8], &[0; 6], "{r:?}");
                assert_eq!(r[8], 1, "one colour report follows");
                assert!(r[9..].iter().all(|b| *b == 0), "{r:?}");
                assert!(!self.armed, "two headers without colours in between");
                self.armed = true;
            }
            (0x81, _) => {
                assert_eq!(r[4], 0x81, "{r:?}");
                assert!(r[8..].iter().all(|b| *b == 0), "{r:?}");
                assert!(self.armed, "colours without the display header");
                self.armed = false;
                self.upper.copy_from_slice(&r[1..4]);
                self.lower.copy_from_slice(&r[5..8]);
                self.frames.push(Instant::now());
            }
            _ => panic!("unexpected report {r:?}: only the display header and colours may be sent"),
        }
        Ok(())
    }
}

/// A simulated QuadCast 2 S LED controller.
#[derive(Debug)]
struct QuadCast2S {
    leds: Vec<Rgb>,
    /// The colour report due next after a header.
    due: Option<u8>,
    /// When each frame (the header and six colour reports) was complete.
    frames: Vec<Instant>,
    replies: VecDeque<Vec<u8>>,
    /// Answers nothing.
    silent: bool,
    /// The next replies that get lost.
    drop_replies: usize,
    /// Another input report (a button) comes before every reply.
    noise: bool,
}

impl QuadCast2S {
    fn new() -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            leds: vec![[0; 3]; MATRIX_LEDS],
            due: None,
            frames: Vec::new(),
            replies: VecDeque::new(),
            silent: false,
            drop_replies: 0,
            noise: true,
        }))
    }
}

impl SimDevice for QuadCast2S {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_eq!((data.len(), data[0]), (64, 0x44), "{data:?}");
        match (data[1], data[2]) {
            (0x01, 0x06) => {
                assert!(data[3..].iter().all(|b| *b == 0), "{data:?}");
                self.due = Some(0);
            }
            (0x02, n) => {
                assert_eq!(self.due, Some(n), "colour report {n} out of order");
                assert_eq!(data[3], 0);
                let first = usize::from(n) * 20;
                let count = 20.min(MATRIX_LEDS - first);
                for i in 0..count {
                    self.leds[first + i].copy_from_slice(&data[4 + 3 * i..7 + 3 * i]);
                }
                assert!(data[4 + 3 * count..].iter().all(|b| *b == 0), "{data:?}");
                self.due = if n == 5 {
                    self.frames.push(Instant::now());
                    None
                } else {
                    Some(n + 1)
                };
            }
            _ => panic!("unexpected report {data:?}: only the direct header and colours may be sent"),
        }
        if self.noise {
            let mut button = vec![0u8; 64];
            button[0] = 0xFF;
            button[14] = 0x55;
            self.replies.push_back(button);
        }
        if self.drop_replies > 0 {
            self.drop_replies -= 1;
        } else if !self.silent {
            let mut reply = vec![0u8; 64];
            reply[0] = 0xFF;
            reply[14] = data[0];
            reply[15] = data[1];
            self.replies.push_back(reply);
        }
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.replies.pop_front()
    }

    fn flush(&mut self) {
        self.replies.clear();
    }
}

/// A collection that must never be used.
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
}

/// The simulated devices, which can be unplugged, and the paths that were opened.
#[derive(Clone)]
struct Bus {
    inner: Arc<SimBus>,
    plugged: Arc<AtomicBool>,
    opened: Arc<Mutex<Vec<String>>>,
}

impl Bus {
    fn new(sim: SimBus) -> Self {
        Self { inner: Arc::new(sim), plugged: Arc::new(AtomicBool::new(true)), opened: Arc::default() }
    }

    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }
}

impl HidBus for Bus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        if !self.plugged.load(Ordering::SeqCst) {
            return Ok(Vec::new());
        }
        self.inner.devices(filter)
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        if !self.plugged.load(Ordering::SeqCst) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the device is not connected"));
        }
        self.opened.lock().unwrap().push(device.path.clone());
        self.inner.open(device)
    }
}

#[allow(clippy::too_many_arguments)]
fn collection(
    vid: u16,
    pid: u16,
    page: u16,
    usage: u16,
    interface: u8,
    input: u16,
    output: u16,
    feature: u16,
) -> HidDevice {
    let product = match pid {
        0x02B5 => "HyperX QuadCast 2 S Controller",
        0x16DF => "HyperX QuadCast",
        _ => "HyperX QuadCast S",
    };
    HidDevice {
        vid,
        pid,
        usage_page: page,
        usage,
        interface: Some(interface),
        manufacturer: if vid == 0x03F0 { "HP, Inc" } else { "Kingston" }.into(),
        product: product.into(),
        input_len: input,
        output_len: output,
        feature_len: feature,
        path: format!(r"\\?\hid#vid_{vid:04x}&pid_{pid:04x}&mi_{interface:02x}&{page:04x}#7&1&0&0000#{{guid}}"),
    }
}

/// A QuadCast S with HP ids as Windows lists it: the audio device `03f0:0294` (its mute button
/// collection) and the LED controller `03f0:028c` (two collections on interface 1, the lighting
/// collection on interface 0).
fn hp_quadcast_s(sim: &mut SimBus) -> (Arc<Mutex<QuadCastS>>, Arc<Mutex<Untouched>>) {
    let mic = Arc::new(Mutex::new(QuadCastS::default()));
    let other = Arc::new(Mutex::new(Untouched::default()));
    sim.hid.push((collection(0x03F0, 0x0294, 0x000C, 0x0001, 3, 16, 16, 0), other.clone()));
    sim.hid.push((collection(0x03F0, 0x028C, 0x000C, 0x0001, 1, 3, 0, 0), other.clone()));
    sim.hid.push((collection(0x03F0, 0x028C, 0xFFFF, 0x0001, 1, 8, 0, 0), other.clone()));
    sim.hid.push((collection(0x03F0, 0x028C, 0xFF90, 0xFF00, 0, 65, 65, 65), mic.clone()));
    (mic, other)
}

/// The lighting collection of a QuadCast 2 S LED controller, next to its other collection.
fn quadcast_2s(sim: &mut SimBus) -> Arc<Mutex<QuadCast2S>> {
    let mic = QuadCast2S::new();
    sim.hid
        .push((collection(0x03F0, 0x02B5, 0xFF13, 0x0001, 0, 64, 64, 0), Arc::new(Mutex::new(Untouched::default()))));
    sim.hid.push((collection(0x03F0, 0x02B5, 0xFF13, 0xFF00, 1, 64, 64, 0), mic.clone()));
    mic
}

/// A manager for one microphone called "Mic" over the whole canvas (plus the keys of `extra`).
fn manager(bus: &Bus, extra: serde_json::Value) -> DeviceManager {
    let mut device = json!({
        "name": "Mic", "backend": "hyperx-mic", "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
    });
    for (k, v) in extra.as_object().unwrap() {
        device[k] = v.clone();
    }
    let cfg = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [device] }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(bus.clone()));
    DeviceManager::with_timing(&cfg, timing)
}

/// Renders `sample` until `done` holds.
fn render_until(m: &mut DeviceManager, sample: &dyn Fn(f32, f32) -> [f32; 3], what: &str, done: impl Fn() -> bool) {
    wait_for(what, T, || {
        m.render(sample, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        done().then_some(())
    });
}

/// Upper half red, lower half blue.
fn halves(_: f32, y: f32) -> [f32; 3] {
    if y < 0.5 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }
}

#[test]
fn the_quadcast_s_shows_both_zones_and_gets_its_own_lighting_back() {
    let mut sim = SimBus::default();
    let (mic, other) = hp_quadcast_s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    render_until(&mut m, &halves, "both zones", || {
        let s = mic.lock().unwrap();
        s.upper == [255, 0, 0] && s.lower == [0, 0, 255]
    });
    let s = status(&m, "Mic");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(2)));
    // Only the lighting collection was opened: not the audio device, not the other collections.
    let opened = bus.opened();
    assert!(!opened.is_empty() && opened.iter().all(|p| p.contains("pid_028c&mi_00&ff90")), "{opened:?}");
    assert_eq!(other.lock().unwrap().0, 0);
    // The zones are LED groups like any other: the upper one above the lower one.
    let leds = m.led_positions();
    let mic_leds = leds.iter().find(|d| d.name == "Mic").unwrap();
    assert_eq!(mic_leds.backend, tessera_config::fx::RgbBackend::HyperxMic);
    let positions = &mic_leds.positions;
    assert_eq!(positions.len(), 2);
    assert!(positions[0][1] < positions[1][1], "{positions:?}");

    m.shutdown();
    let frames = mic.lock().unwrap().frames.len();
    std::thread::sleep(FALLBACK + Duration::from_millis(50));
    let s = mic.lock().unwrap();
    assert_eq!(s.frames.len(), frames, "nothing is sent after the end");
    assert!(!s.armed, "the last frame was complete");
    assert!(!s.host(Instant::now()), "the microphone shows its own lighting again");
}

#[test]
fn unchanged_colours_are_kept_alive_and_changes_are_limited() {
    let mut sim = SimBus::default();
    let (mic, _) = hp_quadcast_s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    let solid = |_: f32, _: f32| [0.2, 0.4, 0.6];
    render_until(&mut m, &solid, "the first frame", || !mic.lock().unwrap().frames.is_empty());

    // Nothing rendered (a paused source): the keepalive keeps the colours on the microphone.
    let start = Instant::now();
    let before = mic.lock().unwrap().frames.len();
    while start.elapsed() < Duration::from_millis(600) {
        assert!(mic.lock().unwrap().host(Instant::now()), "the microphone fell back to its own lighting");
        std::thread::sleep(Duration::from_millis(5));
    }
    let kept: Vec<Instant> = mic.lock().unwrap().frames[before..].to_vec();
    let most = 600 / MIN_INTERVAL.as_millis() as usize + 1;
    assert!((6..=most).contains(&kept.len()), "{} keepalive frames in 600 ms", kept.len());
    let gaps: Vec<Duration> = kept.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| *g >= ZONES_KEEPALIVE - Duration::from_millis(5)), "{gaps:?}");

    // The same frame at 120 fps: still only the keepalive, not a report pair per frame.
    let before = mic.lock().unwrap().frames.len();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(8));
    }
    let sent = mic.lock().unwrap().frames.len() - before;
    assert!(sent <= 300 / ZONES_KEEPALIVE.as_millis() as usize + 2, "{sent} frames for an unchanged picture");

    // Changing colours at 120 fps: at most one frame per MIN_INTERVAL, and the last colour
    // arrives although no frame follows it.
    let before = mic.lock().unwrap().frames.len();
    for i in 0..40u8 {
        let level = f32::from(i) / 40.0;
        m.render(&move |_: f32, _: f32| [level, 0.0, 0.0], 1.0);
        std::thread::sleep(Duration::from_millis(8));
    }
    wait_for("the last colour", T, || (mic.lock().unwrap().upper == [byte(0.975), 0, 0]).then_some(()));
    let s = mic.lock().unwrap();
    let gaps: Vec<Duration> = s.frames[before..].windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| *g >= MIN_INTERVAL - Duration::from_millis(5)), "{gaps:?}");
}

#[test]
fn off_is_black_and_stays_black() {
    let mut sim = SimBus::default();
    let (mic, _) = hp_quadcast_s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    render_until(&mut m, &gradient, "a frame", || mic.lock().unwrap().lower != [0; 3]);
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(1)), "the black was not sent");
    {
        let s = mic.lock().unwrap();
        assert_eq!((s.upper, s.lower), ([0; 3], [0; 3]));
    }
    // Without frames the black is kept alive; the microphone does not return to its lighting.
    std::thread::sleep(Duration::from_millis(300));
    let s = mic.lock().unwrap();
    assert!(s.host(Instant::now()) && s.upper == [0; 3], "{s:?}");
}

#[test]
fn an_unplugged_microphone_is_reported_and_comes_back() {
    let mut sim = SimBus::default();
    let (mic, _) = hp_quadcast_s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    render_until(&mut m, &gradient, "a frame", || !mic.lock().unwrap().frames.is_empty());
    // Unplugged: the next report fails, and the microphone is no longer listed.
    bus.plugged.store(false, Ordering::SeqCst);
    mic.lock().unwrap().gone = true;
    let error = wait_failure(&m, "Mic");
    assert!(
        error.contains("cannot send to HyperX QuadCast S (03f0:028c): the device is not connected")
            || error.starts_with("no HyperX QuadCast S, DuoCast or QuadCast 2 S found"),
        "{error}"
    );
    wait_for("the 'not found' message", T, || {
        status(&m, "Mic").error.filter(|e| e.contains("found – is it connected?")).map(|_| ())
    });
    assert_eq!(status(&m, "Mic").problem, Some(crate::Problem::NotFound));
    // Plugged in again: Tessera finds it and shows the colours.
    mic.lock().unwrap().gone = false;
    bus.plugged.store(true, Ordering::SeqCst);
    let frames = mic.lock().unwrap().frames.len();
    render_until(&mut m, &gradient, "frames again", || mic.lock().unwrap().frames.len() > frames);
    assert_eq!(status(&m, "Mic").state, ConnectionState::Connected);
}

#[test]
fn devices_without_controllable_lights_are_named() {
    let mut sim = SimBus::default();
    let other = Arc::new(Mutex::new(Untouched::default()));
    sim.hid.push((collection(0x03F0, 0x0294, 0x000C, 0x0001, 3, 16, 16, 0), other.clone()));
    sim.hid.push((collection(0x0951, 0x16DF, 0x000C, 0x0001, 3, 2, 0, 0), other.clone()));
    // An LED controller whose lighting collection did not show up.
    sim.hid.push((collection(0x03F0, 0x048C, 0x000C, 0x0001, 1, 3, 0, 0), other.clone()));
    let bus = Bus::new(sim);
    let m = manager(&bus, json!({}));
    let error = wait_failure(&m, "Mic");
    assert!(error.starts_with("no HyperX QuadCast S, DuoCast or QuadCast 2 S found (found: "), "{error}");
    assert!(error.contains("HyperX QuadCast S, audio device (03f0:0294): no lights here"), "{error}");
    assert!(error.contains("HyperX QuadCast (0951:16df): not controllable"), "{error}");
    assert!(error.contains("HyperX QuadCast S (03f0:048c) without its lighting collection"), "{error}");
    assert!(error.ends_with("`tesserac fx usb-devices` lists the USB devices"), "{error}");
    assert!(bus.opened().is_empty(), "{:?}", bus.opened());
    assert_eq!(other.lock().unwrap().0, 0);
}

#[test]
fn the_quadcast_2s_shows_every_led_at_its_place() {
    let mut sim = SimBus::default();
    let mic = quadcast_2s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    render_until(&mut m, &gradient, "the LEDs", || mic.lock().unwrap().leds.iter().any(|c| *c != [0; 3]));
    let s = status(&m, "Mic");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(108)));
    assert_eq!(bus.opened().len(), 1);
    assert!(bus.opened()[0].contains("pid_02b5&mi_01&ff13"), "{:?}", bus.opened());
    // Red follows x (the column), green follows y (the row).
    let leds = mic.lock().unwrap().leds.clone();
    for i in 0..MATRIX_LEDS {
        for j in 0..MATRIX_LEDS {
            let ((ci, ri), (cj, rj)) = (matrix_cell(i), matrix_cell(j));
            if ci < cj {
                assert!(leds[i][0] < leds[j][0], "LED {i} (column {ci}) vs {j} (column {cj}): {leds:?}");
            }
            if ri < rj {
                assert!(leds[i][1] < leds[j][1], "LED {i} (row {ri}) vs {j} (row {rj}): {leds:?}");
            }
        }
    }
}

#[test]
fn the_quadcast_2s_is_kept_alive_once_a_second_and_unanswered_frames_are_repeated() {
    let mut sim = SimBus::default();
    let mic = quadcast_2s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    let solid = |_: f32, _: f32| [0.0, 0.5, 1.0];
    render_until(&mut m, &solid, "the first frame", || !mic.lock().unwrap().frames.is_empty());
    let before = mic.lock().unwrap().frames.len();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(500) {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(mic.lock().unwrap().frames.len(), before, "an unchanged frame was sent again early");
    wait_for("the keepalive", MATRIX_KEEPALIVE + Duration::from_millis(600), || {
        (mic.lock().unwrap().frames.len() > before).then_some(())
    });

    // A lost reply: the frame is sent again soon, not only with the next keepalive.
    let before = mic.lock().unwrap().frames.len();
    mic.lock().unwrap().drop_replies = 1;
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    m.render(&red, 1.0);
    wait_for("the repeated frame", Duration::from_millis(500), || {
        (mic.lock().unwrap().frames.len() >= before + 2).then_some(())
    });
    assert!(mic.lock().unwrap().leds.iter().all(|c| *c == [255, 0, 0]));
    assert_eq!(status(&m, "Mic").state, ConnectionState::Connected);
}

#[test]
fn a_silent_quadcast_2s_is_reported() {
    let mut sim = SimBus::default();
    let mic = quadcast_2s(&mut sim);
    mic.lock().unwrap().silent = true;
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({}));
    let error = wait_for("the failure", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let s = status(&m, "Mic");
        (s.state == ConnectionState::Failed).then_some(s.error.unwrap_or_default())
    });
    assert!(error.contains("HyperX QuadCast 2 S (03f0:02b5) stopped replying"), "{error}");
}

#[test]
fn match_picks_one_of_two_microphones() {
    let mut sim = SimBus::default();
    let (qs, _) = hp_quadcast_s(&mut sim);
    let two_s = quadcast_2s(&mut sim);
    let bus = Bus::new(sim);
    let mut m = manager(&bus, json!({ "match": "03f0:02b5" }));
    render_until(&mut m, &gradient, "the QuadCast 2 S", || !two_s.lock().unwrap().frames.is_empty());
    assert!(qs.lock().unwrap().frames.is_empty(), "the other microphone was driven");
    m.shutdown();
    let mut m = manager(&bus, json!({ "match": "quadcast s" }));
    render_until(&mut m, &gradient, "the QuadCast S", || !qs.lock().unwrap().frames.is_empty());
    assert_eq!(status(&m, "Mic").led_count, Some(2));
}

#[test]
fn one_microphone_per_configured_device() {
    let cfg = config(json!({
        "enabled": true, "openrgb": { "enabled": false }, "devices": [
            { "name": "Mic", "backend": "hyperx-mic" },
            { "name": "Mic 2", "backend": "hyperx-mic" },
            { "name": "Other", "backend": "hyperx-mic", "match": "03f0:02b5" }
        ]
    }));
    let plan = crate::spec::plan(&cfg);
    let labels: Vec<String> = plan.workers.iter().map(|w| w.key.label()).collect();
    assert_eq!(labels, ["HyperX microphone", "HyperX microphone '03f0:02b5'"]);
    assert_eq!(plan.workers[0].key.thread_name(), "rgb-hyperx-mic");
    let error = plan.statuses[0].1.error.clone().unwrap_or_default();
    assert_eq!(error, "HyperX microphone is already driven by device 'Mic'");
}

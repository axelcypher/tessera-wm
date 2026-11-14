//! The Roccat backend against simulated Kone Aimo mice: one HID device with several
//! collections, of which only the vendor collection (usage page 0x0B) takes the lighting reports.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::color::Rgb;
use crate::hid::HidDevice;
use crate::roccat::{KEEPALIVE, LED_COUNT};

const T: Duration = WAIT;

/// The lighting state of a simulated mouse.
#[derive(Debug, Default)]
struct Mouse {
    /// The LEDs show the host's colours.
    host: bool,
    colors: [Rgb; LED_COUNT],
    /// Control reports received (`true`: host control).
    controls: Vec<bool>,
    led_reports: usize,
    /// When the last LED report came.
    last_report: Option<Instant>,
    /// LED reports received while the mouse showed its own effect.
    ignored: usize,
    /// Refuses every report (another program holds the mouse).
    reject: bool,
    /// The next LED reports that fail (a transient error).
    fail_leds: usize,
    /// Status reports read (`04 01 00`, ready).
    status_reads: usize,
    /// The status was read before the first control report.
    status_before_control: bool,
}

impl SimDevice for Mouse {
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        if self.reject {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        match data[0] {
            0x0E => {
                assert_eq!(data.len(), 6, "{data:?}");
                assert_eq!((data[1], data[2], data[4], data[5]), (6, 1, 0, 0xFF), "{data:?}");
                self.host = data[3] == 1;
                self.controls.push(self.host);
            }
            0x0D => {
                assert_eq!((data.len(), data[1]), (46, 0x2E));
                if self.fail_leds > 0 {
                    self.fail_leds -= 1;
                    return Err(io::Error::other("the device stalled"));
                }
                if !self.host {
                    self.ignored += 1;
                    return Ok(());
                }
                for (i, c) in self.colors.iter_mut().enumerate() {
                    c.copy_from_slice(&data[2 + i * 4..5 + i * 4]);
                    assert_eq!(data[5 + i * 4], 0);
                }
                self.led_reports += 1;
                self.last_report = Some(Instant::now());
            }
            id => panic!("unexpected feature report {id:#04x}"),
        }
        Ok(())
    }

    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        assert_eq!(id, 0x04, "only the status report is read");
        self.status_reads += 1;
        if self.controls.is_empty() {
            self.status_before_control = true;
        }
        let mut report = vec![0; 47];
        report[..3].copy_from_slice(&[0x04, 0x01, 0x00]);
        Ok(report)
    }
}

/// Another collection of the mouse, which must not be used.
#[derive(Debug, Default)]
struct Untouched(usize);

impl SimDevice for Untouched {
    fn set_feature(&mut self, _data: &[u8]) -> io::Result<()> {
        self.0 += 1;
        Err(io::Error::other("the report id is not in this collection"))
    }
}

fn collection(pid: u16, usage_page: u16, usage: u16, interface: u8, feature_len: u16) -> HidDevice {
    HidDevice {
        vid: 0x1E7D,
        pid,
        usage_page,
        usage,
        interface: Some(interface),
        manufacturer: "ROCCAT".into(),
        product: if pid == 0x2E2C { "ROCCAT Kone AIMO 16K" } else { "ROCCAT Kone AIMO" }.into(),
        feature_len,
        path: format!("hid#{pid:04x}&mi_{interface:02}&{usage_page:04x}"),
        ..HidDevice::default()
    }
}

/// A mouse with its pointer collection (no feature reports), a consumer collection (listed
/// first) and the vendor collection.
fn mouse_on(bus: &mut SimBus, pid: u16) -> (Arc<Mutex<Mouse>>, Arc<Mutex<Untouched>>) {
    let mouse = Arc::new(Mutex::new(Mouse::default()));
    let other = Arc::new(Mutex::new(Untouched::default()));
    bus.hid.push((collection(pid, 0x0C, 0x01, 1, 64), other.clone()));
    bus.hid.push((collection(pid, 0x01, 0x02, 0, 0), other.clone()));
    bus.hid.push((collection(pid, 0x0B, 0x00, 0, 47), mouse.clone()));
    (mouse, other)
}

fn show_frames(m: &mut crate::DeviceManager, mouse: &Arc<Mutex<Mouse>>) {
    wait_for("the mouse to show a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        let s = mouse.lock().unwrap();
        (s.host && s.colors.iter().any(|c| *c != [0; 3])).then_some(())
    });
}

#[test]
fn the_mouse_shows_the_colours_at_its_led_positions() {
    let mut bus = SimBus::default();
    let (mouse, other) = mouse_on(&mut bus, 0x2E27);
    let mut m = hid_manager(bus, "roccat", json!({}));
    show_frames(&mut m, &mouse);
    let s = status(&m, "Device");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(11)));
    let c = mouse.lock().unwrap().colors;
    // Red follows x: the left strip (LEDs 1–4) is less red than the right strip (5–8).
    assert!((1..5).all(|l| (5..9).all(|r| c[l][0] < c[r][0])), "{c:?}");
    // Green follows y: the scroll wheel at the front is less green than the rear LEDs.
    assert!(c[0][1] < c[9][1] && c[0][1] < c[10][1], "{c:?}");
    assert_eq!(other.lock().unwrap().0, 0, "another collection was used");
    // Stopping gives the LEDs back to the mouse's own effect.
    m.shutdown();
    let mouse = mouse.lock().unwrap();
    assert_eq!(mouse.controls.first(), Some(&true));
    assert_eq!(mouse.controls.last(), Some(&false), "the LEDs were not given back");
    assert_eq!(mouse.ignored, 0);
    // The status is read like Roccat's software does: before taking control and after every
    // LED report.
    assert!(mouse.status_before_control);
    assert!(mouse.status_reads > mouse.led_reports, "{} reads, {} reports", mouse.status_reads, mouse.led_reports);
}

#[test]
fn unchanged_frames_wait_for_the_keepalive() {
    let mut bus = SimBus::default();
    let (mouse, _) = mouse_on(&mut bus, 0x2E27);
    let mut m = hid_manager(bus, "roccat", json!({}));
    let solid = |_: f32, _: f32| [0.2, 0.4, 0.6];
    wait_for("the first frame", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        (mouse.lock().unwrap().led_reports > 0).then_some(())
    });
    std::thread::sleep(Duration::from_millis(50));
    let (before, last) = {
        let s = mouse.lock().unwrap();
        (s.led_reports, s.last_report)
    };
    for _ in 0..20 {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let added = mouse.lock().unwrap().led_reports - before;
    // The worker restarts the keepalive after its last report went out, so none is due before
    // KEEPALIVE after the mouse got that report. On a loaded machine the loop above may take
    // longer: then at most one report per KEEPALIVE since may have come (as for QMK).
    let since = last.map_or(Duration::ZERO, |t| t.elapsed());
    if since < KEEPALIVE {
        assert_eq!(added, 0, "identical frames were sent again");
    } else {
        let most = (since.as_millis() / KEEPALIVE.as_millis()) as usize;
        assert!(added <= most, "{added} reports in {since:?}: identical frames were sent again");
    }
    let before = before + added;
    wait_for("the keepalive", Duration::from_millis(1600), || {
        (mouse.lock().unwrap().led_reports > before).then_some(())
    });
    // Off: black.
    m.all_off();
    wait_for("black", T, || (mouse.lock().unwrap().colors == [[0; 3]; LED_COUNT]).then_some(()));
}

#[test]
fn match_selects_the_remastered() {
    let mut bus = SimBus::default();
    let (aimo, _) = mouse_on(&mut bus, 0x2E27);
    let (remastered, _) = mouse_on(&mut bus, 0x2E2C);
    for matcher in ["1e7d:2e2c", "16k"] {
        let mut m =
            hid_manager(SimBus { hid: bus.hid.clone(), usb: Vec::new() }, "roccat", json!({ "match": matcher }));
        show_frames(&mut m, &remastered);
        assert_eq!(status(&m, "Device").led_count, Some(11));
        m.shutdown();
    }
    assert!(aimo.lock().unwrap().controls.is_empty(), "the other mouse was used");
}

#[test]
fn a_mouse_in_use_is_reported() {
    let mut bus = SimBus::default();
    let (mouse, _) = mouse_on(&mut bus, 0x2E27);
    mouse.lock().unwrap().reject = true;
    let m = hid_manager(bus, "roccat", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(error.contains("did not accept host control") && error.contains("Roccat Kone Aimo (1e7d:2e27)"), "{error}");
}

#[test]
fn a_failed_report_gives_the_leds_back_and_reconnects() {
    let mut bus = SimBus::default();
    let (mouse, _) = mouse_on(&mut bus, 0x2E27);
    mouse.lock().unwrap().fail_leds = 1;
    let mut m = hid_manager(bus, "roccat", json!({}));
    show_frames(&mut m, &mouse);
    let controls = mouse.lock().unwrap().controls.clone();
    assert_eq!(&controls[..3], &[true, false, true], "{controls:?}");
    assert_eq!(status(&m, "Device").state, ConnectionState::Connected);
}

#[test]
fn other_roccat_devices_are_named() {
    let mut bus = SimBus::default();
    let pure = HidDevice {
        vid: 0x1E7D,
        pid: 0x2DBE,
        manufacturer: "ROCCAT".into(),
        product: "Kone Pure".into(),
        feature_len: 64,
        ..HidDevice::default()
    };
    bus.hid.push((pure, Arc::new(Mutex::new(Untouched::default()))));
    let m = hid_manager(bus, "roccat", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(error.contains("no Roccat Kone Aimo found"), "{error}");
    assert!(error.contains("ROCCAT Kone Pure (1e7d:2dbe)") && error.contains("usb-devices"), "{error}");
    let none = hid_manager(SimBus::default(), "roccat", json!({ "match": "aimo" }));
    assert!(wait_failure(&none, "Device").starts_with("no Roccat Kone Aimo matching 'aimo' found – is it connected?"));
    assert_eq!(status(&none, "Device").problem, Some(crate::Problem::NotFound));
    assert_eq!(status(&m, "Device").problem, Some(crate::Problem::NotFound));
}

/// A manager for the configured mice `Mouse` and `Remastered` with these `match` texts.
fn two_mice(bus: &SimBus, first: Option<&str>, second: Option<&str>) -> crate::DeviceManager {
    let device = |name: &str, x: f32, matcher: Option<&str>| {
        let mut d = json!({ "name": name, "backend": "roccat", "x": x, "y": 0.0, "width": 0.5, "height": 1.0 });
        if let Some(m) = matcher {
            d["match"] = json!(m);
        }
        d
    };
    let cfg = config(json!({
        "enabled": true, "fps": 120, "openrgb": { "enabled": false },
        "devices": [device("Mouse", 0.0, first), device("Remastered", 0.5, second)]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = crate::hid::BusHandle(Arc::new(SimBus { hid: bus.hid.clone(), usb: Vec::new() }));
    crate::DeviceManager::with_timing(&cfg, timing)
}

#[test]
fn a_device_without_match_takes_another_mouse_than_the_matched_one() {
    let mut bus = SimBus::default();
    let (remastered, _) = mouse_on(&mut bus, 0x2E2C);
    let (aimo, _) = mouse_on(&mut bus, 0x2E27);
    // The Remastered is listed first: the device without `match` leaves it alone all the same.
    let mut m = two_mice(&bus, None, Some("1e7d:2e2c"));
    show_frames(&mut m, &aimo);
    show_frames(&mut m, &remastered);
    assert_eq!(status(&m, "Mouse").state, ConnectionState::Connected);
    assert_eq!(status(&m, "Remastered").state, ConnectionState::Connected);
    m.shutdown();
    assert_eq!(aimo.lock().unwrap().controls.iter().filter(|c| **c).count(), 1);
    assert_eq!(remastered.lock().unwrap().controls.iter().filter(|c| **c).count(), 1);
}

#[test]
fn a_mouse_is_driven_by_one_device_only() {
    // Only the Remastered: the device without `match` says why it does not take it.
    let mut bus = SimBus::default();
    let (remastered, _) = mouse_on(&mut bus, 0x2E2C);
    let mut m = two_mice(&bus, None, Some("1e7d:2e2c"));
    show_frames(&mut m, &remastered);
    let error = wait_failure(&m, "Mouse");
    assert!(
        error.starts_with(
            "no other Roccat Kone Aimo found: Roccat Kone Aimo Remastered (1e7d:2e2c) is left to the device with \
             match = \"1e7d:2e2c\""
        ),
        "{error}"
    );
    m.shutdown();

    // Two `match` texts that select the same mouse: whichever device comes second names the
    // first.
    let mut m = two_mice(&bus, Some("aimo"), Some("16k"));
    show_frames(&mut m, &remastered);
    let failed = wait_for("one failure", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        ["Mouse", "Remastered"].into_iter().map(|n| status(&m, n)).find(|s| s.state == ConnectionState::Failed)
    });
    let error = failed.error.unwrap_or_default();
    assert!(error.contains("is already driven by device '"), "{error}");
    m.shutdown();
}

/// P5v4-N2: a mouse is owned by the session that opened it (told apart by its device path), not
/// by the name of a configured device: two devices of the same name whose `match` texts both
/// select it do not both drive it, and a device whose `match` changes takes the mouse over only
/// after its old worker handed it back.
#[test]
fn one_mouse_is_driven_by_one_session() {
    let place = |name: &str, matcher: Option<&str>, x: f32| {
        let mut d = json!({ "name": name, "backend": "roccat", "x": x, "y": 0.0, "width": 0.5, "height": 1.0 });
        if let Some(m) = matcher {
            d["match"] = json!(m);
        }
        d
    };
    let rgb = |devices: serde_json::Value| {
        config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }))
    };
    let manager = |bus: SimBus, devices: serde_json::Value| {
        let mut timing = fast_timing();
        timing.hid_bus = crate::hid::BusHandle(Arc::new(bus));
        crate::DeviceManager::with_timing(&rgb(devices), timing)
    };

    // Two devices called "Mouse".
    let mut bus = SimBus::default();
    let (mouse, _other) = mouse_on(&mut bus, 0x2E2C);
    let mut m = manager(bus, json!([place("Mouse", Some("1e7d:2e2c"), 0.0), place("Mouse", Some("kone aimo"), 0.5)]));
    show_frames(&mut m, &mouse);
    let failed = wait_for("the second device to fail", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        m.devices().into_iter().find(|d| d.state == ConnectionState::Failed)
    });
    assert!(failed.error.unwrap_or_default().contains("is already driven by device 'Mouse'"));
    m.shutdown();
    assert_eq!(mouse.lock().unwrap().controls, [true, false], "two sessions drove the mouse");

    // A `match` added while running.
    let mut bus = SimBus::default();
    let (mouse, _other) = mouse_on(&mut bus, 0x2E2C);
    let mut m = manager(bus, json!([place("Mouse", None, 0.0)]));
    show_frames(&mut m, &mouse);
    m.update_config(&rgb(json!([place("Mouse", Some("1e7d:2e2c"), 0.0)])));
    wait_for("the new session", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (mouse.lock().unwrap().controls.len() == 3).then_some(())
    });
    m.shutdown();
    let controls = mouse.lock().unwrap().controls.clone();
    assert_eq!(controls, [true, false, true, false], "handed back before it was taken over again");
}

/// P5v5-M2: when the PC wakes up, the mouse may have been reset to its own effect (it powers
/// down in standby): the worker opens it anew, takes host control again and sends the last
/// frame, also while the picture does not change. It is not handed back in between.
#[test]
fn the_mouse_is_taken_over_again_when_the_pc_wakes_up() {
    let mut bus = SimBus::default();
    let (mouse, _other) = mouse_on(&mut bus, 0x2E2C);
    let mut m = hid_manager(bus, "roccat", json!({}));
    show_frames(&mut m, &mouse);
    // Standby: the mouse loses host control.
    let reports = {
        let mut s = mouse.lock().unwrap();
        s.host = false;
        s.colors = [[0; 3]; LED_COUNT];
        s.led_reports
    };
    m.resumed();
    wait_for("the frame again", T, || {
        let s = mouse.lock().unwrap();
        (s.host && s.led_reports > reports && s.colors.iter().any(|c| *c != [0; 3])).then_some(())
    });
    assert_eq!(mouse.lock().unwrap().controls, [true, true], "taken over again, not handed back in between");
    assert_eq!(status(&m, "Device").state, ConnectionState::Connected);
    m.shutdown();
    assert_eq!(mouse.lock().unwrap().ignored, 0);
}

/// P5v12-N2: a mouse that opens but fails with every LED report (connected, then not
/// responding, again and again) is one row of failures: the attempts add up and the status keeps
/// the time the row began, so it turns from "Reconnecting" to the problem after a minute.
#[test]
fn a_flapping_connection_is_one_row_of_failures() {
    let mut bus = SimBus::default();
    let (mouse, _) = mouse_on(&mut bus, 0x2E27);
    mouse.lock().unwrap().fail_leds = usize::MAX;
    let mut m = hid_manager(bus, "roccat", json!({}));
    let start = std::time::Instant::now();
    let mut first_since = None;
    let s = wait_for("a few failed attempts", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(3));
        let s = status(&m, "Device");
        if s.state == ConnectionState::Failed && first_since.is_none() {
            first_since = s.activity.since;
        }
        (s.state == ConnectionState::Failed && s.activity.attempts >= 4).then_some(s)
    });
    assert_eq!(s.activity.since, first_since, "the row keeps its start: {:?}", s.activity);
    assert_eq!(s.problem, Some(crate::Problem::NoReply));
    // A minute into the row it is shown as the problem, not as a short interruption.
    let later = crate::now_ms() + crate::RECONNECTING_FOR_MS + 1000;
    assert_eq!(s.summary(later).level, crate::Level::Error, "{:?} after {:?}", s.summary(later), start.elapsed());
}

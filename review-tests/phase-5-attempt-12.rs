//! Review phase 5, attempt 12 (device status). Runs as `crates/rgb/src/tests/review_p5a12.rs`
//! (with `mod review_p5a12;` in `tests/mod.rs`): it uses the crate's test support.
//!
//! `bug_*` tests document findings (red against b27f66c), `ok_*` tests confirm behaviour.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::worker::{ProbeTiming, Timing};
use crate::{Cause, ConnectionState, DeviceManager, Problem, now_ms};

const T: Duration = WAIT;

fn strip(port: u16, extra: serde_json::Value) -> tessera_config::RgbConfig {
    let mut device = json!({
        "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": port,
        "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
    });
    for (k, v) in extra.as_object().unwrap() {
        device[k] = v.clone();
    }
    config(json!({ "enabled": true, "fps": 60, "openrgb": { "enabled": false }, "devices": [device] }))
}

/// P5v12-M1: a QMK `layout_file` that does not exist is a configuration problem, but it is
/// reported as a protocol error of the device ("the device or its settings – not Tessera").
#[test]
fn bug_p5a12_a_missing_layout_file_is_blamed_on_the_device() {
    let m = hid_manager(
        SimBus::default(),
        "qmk",
        json!({ "layout_file": "C:/does/not/exist/keyboard.json" }),
    );
    let s = wait_state(&m, "Device", ConnectionState::Failed);
    eprintln!("{:?} {:?} -> {:?}", s.problem, s.error, s.summary(now_ms()));
    assert_eq!(s.problem.map(Problem::cause), Some(Cause::Configuration), "{s:?}");
}

// P5v12-N2 (flapping connection): see `phase-5-attempt-12-roccat.rs`; WLED cannot show it
// (a UDP send to a closed port on 127.0.0.1 does not fail on Windows).

/// P5v12-N1: a WLED "Not answering" warning stays while the LEDs are off, although no check
/// runs and Tessera sends nothing then.
#[test]
fn bug_p5a12_not_answering_stays_while_off() {
    let udp = UdpMock::new();
    let mode = Arc::new(AtomicU8::new(0));
    let mode2 = mode.clone();
    let http = HttpMock::start(move |_| {
        if mode2.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(900));
        }
        (200, r#"{"leds":{"count":3},"live":true,"lip":"127.0.0.1"}"#.into())
    });
    let timing = Timing {
        wled_http_port: http.port(),
        wled_http: Duration::from_millis(300),
        wled_probe: Some(ProbeTiming {
            first: Duration::from_millis(30),
            interval: Duration::from_millis(60),
            retry_min: Duration::from_millis(30),
            retry_max: Duration::from_millis(120),
            grace: Duration::from_millis(200),
        }),
        ..fast_timing()
    };
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), timing);
    wait_for("not answering", T, || {
        m.render(&gradient, 1.0);
        let s = status(&m, "Strip");
        (s.problem == Some(Problem::Unreachable)).then_some(())
    });
    m.all_off();
    assert!(m.wait_off(T));
    std::thread::sleep(Duration::from_millis(1500));
    let s = status(&m, "Strip");
    eprintln!("while off: {:?} {:?}", s.problem, s.summary(now_ms()).title);
    assert_eq!(s.problem, None, "a stale 'Not answering' while nothing is sent or checked");
}

/// P5v12-N3: "Retry now" for a device without a worker (configuration problem) asks nobody,
/// while the FX service answers "'No host' tries to connect again now" and the settings app
/// offers the button for every failed device.
#[test]
fn ok_p5a12_retry_of_a_misconfigured_device_asks_nobody() {
    let m = manager(&config(json!({
        "enabled": true, "openrgb": { "enabled": false },
        "devices": [ { "name": "No host", "backend": "wled" } ]
    })));
    let s = status(&m, "No host");
    assert_eq!((s.state, s.problem), (ConnectionState::Failed, Some(Problem::Config)));
    assert_eq!(m.retry(Some("No host")), 0);
}

/// The status generation does not change with frames.
#[test]
fn ok_p5a12_frames_do_not_bump_the_status_generation() {
    let udp = UdpMock::new();
    let mut timing = fast_timing();
    timing.wled_probe = None;
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), timing);
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    std::thread::sleep(Duration::from_millis(100));
    let before = m.status_generation();
    for _ in 0..50 {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(udp.recv(Duration::from_millis(100)).is_some());
    assert_eq!(m.status_generation(), before);
    assert!(status(&m, "Strip").activity.last_frame.is_some_and(|t| now_ms().saturating_sub(t) < 2000));
}

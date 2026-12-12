//! Review phase 12, attempt 6 (`docs/reviews/phase-12-attempt-6.md`): runtime edge cases of
//! WLED zones (segments), taken over from `review-tests/phase-12-attempt-6-rgb.rs`. P12v6-M1:
//! a controller that loses every zone hands the strip back instead of repeating its last frame,
//! and "all off" still reaches it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::DeviceManager;

const T: Duration = WAIT;

fn segmented(segments: Arc<Mutex<serde_json::Value>>, count: Arc<Mutex<u32>>) -> HttpMock {
    HttpMock::start(move |r| match r.path.as_str() {
        "/json/si" => {
            let seg = lock(&segments).clone();
            let n = *lock(&count);
            (200, json!({ "state": { "seg": seg }, "info": { "leds": { "count": n }, "live": true } }).to_string())
        }
        "/json/info" => {
            let n = *lock(&count);
            (200, json!({ "leds": { "count": n }, "live": true }).to_string())
        }
        _ => (404, String::new()),
    })
}

fn probing(http: &HttpMock) -> crate::worker::Timing {
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    timing.wled_probe = Some(crate::worker::ProbeTiming {
        first: Duration::from_millis(30),
        interval: Duration::from_millis(60),
        retry_min: Duration::from_millis(30),
        retry_max: Duration::from_millis(120),
        grace: Duration::from_secs(60),
    });
    timing
}

fn zone(port: u16, name: &str, zone: &str, x: f32) -> serde_json::Value {
    json!({ "name": name, "backend": "wled", "host": "127.0.0.1", "port": port, "zone": zone,
            "x": x, "y": 0.0, "width": 0.5, "height": 1.0, "layout": "horizontal" })
}

fn rgb(devices: serde_json::Value) -> tessera_config::RgbConfig {
    config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }))
}

/// Every zone of a controller loses its segment at runtime (segments renamed in WLED). The
/// strip must not keep showing Tessera's last frame: either black or handed back.
#[test]
fn review_all_zones_lost_at_runtime_do_not_freeze_the_last_frame() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([
        { "id": 0, "start": 0, "stop": 2, "n": "A" }, { "id": 1, "start": 2, "stop": 4, "n": "B" }
    ])));
    let http = segmented(segments.clone(), Arc::new(Mutex::new(4)));
    let config = rgb(json!([zone(udp.port(), "A", "A", 0.0), zone(udp.port(), "B", "B", 0.5)]));
    let mut m = DeviceManager::with_timing(&config, probing(&http));
    wait_for("a red frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[255, 0, 0]; 4].concat())
    });
    // The segments are renamed in WLED.
    *lock(&segments) = json!([
        { "id": 0, "start": 0, "stop": 2, "n": "Links" }, { "id": 1, "start": 2, "stop": 4, "n": "Rechts" }
    ]);
    wait_for("both zones failed", T, || {
        m.render(&|_, _| [0.0, 1.0, 0.0], 1.0);
        Some(()).filter(|()| ["A", "B"].iter().all(|n| status(&m, n).state == ConnectionState::Failed))
    });
    std::thread::sleep(Duration::from_millis(100));
    udp.drain();
    // Keepalives are 150 ms apart in the tests: within 600 ms at least three packets go out if
    // the worker still repeats its last frame (the green rendered before the zones were lost).
    let mut lit = 0;
    for _ in 0..40 {
        m.render(&|_, _| [0.0, 1.0, 0.0], 1.0);
        if udp.recv(Duration::from_millis(15)).is_some_and(|p| p[2..].iter().any(|&b| b != 0)) {
            lit += 1;
        }
    }
    assert_eq!(lit, 0, "the last frame of the lost zones is kept alive ({lit} keepalives with it)");
}

/// The same, then "all off": the strip must go dark (black with timeout 255).
#[test]
fn review_all_off_reaches_a_controller_whose_zones_are_all_lost() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([{ "id": 0, "start": 0, "stop": 4, "n": "A" }])));
    let http = segmented(segments.clone(), Arc::new(Mutex::new(4)));
    let config = rgb(json!([zone(udp.port(), "A", "A", 0.0)]));
    let mut m = DeviceManager::with_timing(&config, probing(&http));
    wait_for("a red frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[255, 0, 0]; 4].concat())
    });
    *lock(&segments) = json!([{ "id": 0, "start": 0, "stop": 4, "n": "Other" }]);
    wait_for("the zone failed", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        Some(()).filter(|()| status(&m, "A").state == ConnectionState::Failed)
    });
    m.all_off();
    let dark = poll(Duration::from_secs(2), || {
        udp.recv(Duration::from_millis(5)).filter(|p| p[1] == 255 && p[2..].iter().all(|&b| b == 0))
    });
    assert!(dark.is_some(), "all off does not reach the strip once every zone is lost");
}

/// A segment that shrinks in WLED: the zone follows, and the frame keeps the strip length.
#[test]
fn review_a_shrinking_segment_is_followed() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([{ "id": 0, "start": 0, "stop": 6, "n": "A" }])));
    let http = segmented(segments.clone(), Arc::new(Mutex::new(8)));
    let config = rgb(json!([zone(udp.port(), "A", "A", 0.0)]));
    let mut m = DeviceManager::with_timing(&config, probing(&http));
    let p = wait_for("a frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5))
    });
    assert_eq!(p, [vec![2, 2], [[255, 0, 0]; 6].concat(), vec![0; 6]].concat());
    *lock(&segments) = json!([{ "id": 0, "start": 2, "stop": 4, "n": "A" }]);
    wait_for("the smaller zone", T, || {
        m.render(&|_, _| [0.0, 0.0, 1.0], 1.0);
        udp.recv(Duration::from_millis(5))
            .filter(|p| *p == [vec![2, 2], vec![0; 6], [[0, 0, 255]; 2].concat(), vec![0; 12]].concat())
    });
    assert_eq!(status(&m, "A").led_count, Some(2));
}

/// Whole strip -> zones -> whole strip on one running controller (the settings app edits the
/// file while the FX service runs).
#[test]
fn review_switching_between_whole_strip_and_zones() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([
        { "id": 0, "start": 0, "stop": 2, "n": "A" }, { "id": 1, "start": 2, "stop": 4, "n": "B" }
    ])));
    let http = segmented(segments.clone(), Arc::new(Mutex::new(4)));
    let whole = rgb(json!([{ "name": "Whole", "backend": "wled", "host": "127.0.0.1", "port": udp.port(),
                             "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0, "layout": "horizontal" }]));
    let mut m = DeviceManager::with_timing(&whole, probing(&http));
    wait_for("a frame of the whole strip", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p.len() == 2 + 12)
    });
    assert_eq!(status(&m, "Whole").led_count, Some(4));
    // Split into zones: B red, A blue (placed on their halves).
    let zones = rgb(json!([zone(udp.port(), "A", "A", 0.0), zone(udp.port(), "B", "1", 0.5)]));
    m.update_config(&zones);
    let sample = |x: f32, _y: f32| if x < 0.5 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    wait_for("a frame of the zones", T, || {
        m.render(&sample, 1.0);
        udp.recv(Duration::from_millis(5))
            .filter(|p| p[2..] == [[0, 0, 255], [0, 0, 255], [255, 0, 0], [255, 0, 0]].concat())
    });
    assert!(!http.find("GET", "/json/si").is_empty());
    // Back to the whole strip, without led_count.
    m.update_config(&whole);
    wait_for("the whole strip again", T, || {
        m.render(&|_, _| [0.0, 1.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[0, 255, 0]; 4].concat())
    });
    assert_eq!(status(&m, "Whole").state, ConnectionState::Connected);
}

/// A controller that does not answer HTTP: zones fail with a clear message (they need the
/// segments), the whole strip with `led_count` still works.
#[test]
fn review_zones_without_http_say_why() {
    let udp = UdpMock::new();
    let http = HttpMock::start(|_| (404, String::new()));
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    let config = rgb(json!([zone(udp.port(), "A", "A", 0.0)]));
    let m = DeviceManager::with_timing(&config, timing);
    let s = wait_state(&m, "A", ConnectionState::Failed);
    let e = s.error.unwrap_or_default();
    assert!(e.contains("404"), "{e}");
}

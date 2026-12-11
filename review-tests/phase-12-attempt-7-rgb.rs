//! Review phase 12, attempt 7 (WLED strip handed back when every zone is lost, the extra wakeup
//! at the end of "all off" in the shared worker loop, zone names).
//!
//! To run: copy to `crates/rgb/src/tests/review_p12a7.rs` and add `mod review_p12a7;` to
//! `crates/rgb/src/tests/mod.rs`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::DeviceManager;
use crate::openrgb::protocol::testing::TestController;
use crate::wled::{Segment, Strip, same_zone, zone_leds};

const T: Duration = WAIT;

fn segmented(segments: Arc<Mutex<serde_json::Value>>) -> HttpMock {
    HttpMock::start(move |r| match r.path.as_str() {
        "/json/si" => {
            let seg = lock(&segments).clone();
            (200, json!({ "state": { "seg": seg }, "info": { "leds": { "count": 4 }, "live": true } }).to_string())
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

fn released(p: &[u8]) -> bool {
    p[..2] == [2, 1] && p[2..].iter().all(|&b| b == 0)
}

/// Every packet until `quiet` passes without one.
fn collect(udp: &UdpMock, quiet: Duration) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| udp.recv(quiet)).collect()
}

fn loops(m: &DeviceManager) -> u64 {
    m.shared_states().iter().map(|s| s.loops()).sum()
}

/// A strip handed back to WLED, then "all off": the worker sleeps while off (no busy loop from
/// the new wake condition), the end of "all off" hands the strip back exactly once (one packet
/// plus the two copies), and after that the worker wakes no more often than an idle one.
#[test]
fn review_released_strip_sleeps_while_off_and_is_handed_back_once() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([{ "id": 0, "start": 0, "stop": 4, "n": "A" }])));
    let http = segmented(segments.clone());
    let mut m = DeviceManager::with_timing(&rgb(json!([zone(udp.port(), "A", "A", 0.0)])), probing(&http));
    wait_for("a red frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[255, 0, 0]; 4].concat())
    });
    *lock(&segments) = json!([{ "id": 0, "start": 0, "stop": 4, "n": "Other" }]);
    wait_for("the hand-back", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| released(p))
    });
    // The copies of the hand-back go out, then nothing (no keepalive of black).
    std::thread::sleep(Duration::from_millis(400));
    udp.drain();
    assert!(udp.recv(Duration::from_millis(500)).is_none(), "nothing after the hand-back");
    // Released and idle: the worker ticks like any idle worker (20 ms housekeeping + checks).
    let l0 = loops(&m);
    std::thread::sleep(Duration::from_millis(500));
    let idle = loops(&m) - l0;
    assert!(idle < 150, "{idle} wakeups in 500 ms while handed back");

    m.all_off();
    assert!(m.wait_off(Duration::from_secs(5)), "the black of all off is confirmed");
    let dark = collect(&udp, Duration::from_millis(300));
    assert!(!dark.is_empty() && dark.iter().all(|p| p[1] == 255 && p[2..].iter().all(|&b| b == 0)), "{dark:?}");
    assert!(dark.len() <= 3, "{} packets of black", dark.len());
    let l1 = loops(&m);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(loops(&m), l1, "the worker slept while the LEDs were off");

    // "Off" ends (one render, no frame for this worker): handed back once, three packets.
    m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
    let back = collect(&udp, Duration::from_millis(400));
    assert_eq!(back.len(), 3, "{back:?}");
    assert!(back.iter().all(|p| released(p)), "{back:?}");
    let l2 = loops(&m);
    std::thread::sleep(Duration::from_millis(500));
    let after = loops(&m) - l2;
    assert!(after < 150, "{after} wakeups in 500 ms after the end of all off");
    assert!(udp.recv(Duration::from_millis(200)).is_none());
}

/// A worker of another backend that has no target (an OpenRGB device whose controller is not
/// there): the end of "all off" wakes it once, it does not spin afterwards, and it sleeps while
/// off as before.
#[test]
fn review_a_worker_without_targets_does_not_spin_after_all_off() {
    let server = MockOpenRgb::start(vec![TestController::new("ASUS Motherboard", &[("Header 1", 2)])], Some(3));
    let cfg = config(json!({
        "enabled": true, "fps": 120,
        "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": false },
        "devices": [{ "name": "Ghost", "backend": "openrgb", "match": "nothing" }]
    }));
    let mut m = manager(&cfg);
    wait_for("the ghost failed", T, || {
        m.render(&gradient, 1.0);
        Some(()).filter(|()| status(&m, "Ghost").state == ConnectionState::Failed)
    });
    std::thread::sleep(Duration::from_millis(200));
    let l0 = loops(&m);
    std::thread::sleep(Duration::from_millis(500));
    let before = loops(&m) - l0;
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(5)));
    std::thread::sleep(Duration::from_millis(200));
    let l1 = loops(&m);
    std::thread::sleep(Duration::from_millis(500));
    let off = loops(&m) - l1;
    m.render(&gradient, 1.0);
    let l2 = loops(&m);
    std::thread::sleep(Duration::from_millis(500));
    let after = loops(&m) - l2;
    eprintln!("wakeups in 500 ms: before {before}, while off {off}, after {after}");
    assert!(after <= before + 10 && after < 150, "before {before}, after {after}");
}

/// Two zones: one lost keeps the strip active (its LEDs black), both lost hand it back, one
/// back takes it again with only its own LEDs lit.
#[test]
fn review_partial_loss_keeps_the_strip_and_one_zone_takes_it_back() {
    let udp = UdpMock::new();
    let both = json!([{ "id": 0, "start": 0, "stop": 2, "n": "A" }, { "id": 1, "start": 2, "stop": 4, "n": "B" }]);
    let segments = Arc::new(Mutex::new(both));
    let http = segmented(segments.clone());
    let devices = json!([zone(udp.port(), "A", "A", 0.0), zone(udp.port(), "B", "B", 0.5)]);
    let mut m = DeviceManager::with_timing(&rgb(devices), probing(&http));
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("both zones red", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[255, 0, 0]; 4].concat())
    });
    *lock(&segments) =
        json!([{ "id": 0, "start": 0, "stop": 2, "n": "X" }, { "id": 1, "start": 2, "stop": 4, "n": "B" }]);
    wait_for("only B red", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5))
            .filter(|p| p[..2] == [2, 2] && p[2..] == [[0, 0, 0], [0, 0, 0], [255, 0, 0], [255, 0, 0]].concat())
    });
    // Still active: keepalives with B lit, no hand-back.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) {
        m.render(&red, 1.0);
        if let Some(p) = udp.recv(Duration::from_millis(10)) {
            assert!(!released(&p), "handed back with a zone left");
        }
    }
    *lock(&segments) =
        json!([{ "id": 0, "start": 0, "stop": 2, "n": "X" }, { "id": 1, "start": 2, "stop": 4, "n": "Y" }]);
    wait_for("the hand-back", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| released(p))
    });
    *lock(&segments) =
        json!([{ "id": 0, "start": 0, "stop": 2, "n": "A" }, { "id": 1, "start": 2, "stop": 4, "n": "Y" }]);
    wait_for("only A red, active again", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5))
            .filter(|p| p[..2] == [2, 2] && p[2..] == [[255, 0, 0], [255, 0, 0], [0, 0, 0], [0, 0, 0]].concat())
    });
    assert_eq!(status(&m, "A").state, ConnectionState::Connected);
    assert_eq!(status(&m, "B").state, ConnectionState::Failed);
}

/// A zone whose segment is missing from the start: nothing is ever sent, also not for
/// "all off" (the strip was never Tessera's), and `wait_off` does not hang.
#[test]
fn review_a_zone_never_found_sends_nothing_also_not_for_all_off() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([{ "id": 0, "start": 0, "stop": 4, "n": "Other" }])));
    let http = segmented(segments);
    let mut m = DeviceManager::with_timing(&rgb(json!([zone(udp.port(), "A", "A", 0.0)])), probing(&http));
    wait_for("the zone failed", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        Some(()).filter(|()| status(&m, "A").state == ConnectionState::Failed)
    });
    m.all_off();
    assert!(m.wait_off(Duration::from_secs(5)));
    assert!(udp.recv(Duration::from_millis(300)).is_none(), "a never-driven strip gets no black");
    m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
    assert!(udp.recv(Duration::from_millis(300)).is_none(), "nor a hand-back");
}

/// Zone names: `Segment <n>`, case beyond ASCII, odd spellings never panic.
#[test]
fn review_zone_names_and_numbers() {
    let seg = |id: u32, name: Option<&str>, start: u32, stop: u32| Segment {
        id,
        name: name.map(str::to_owned),
        start,
        stop,
        matrix: false,
    };
    let strip = Strip {
        count: 12,
        segments: Some(
            vec![seg(0, Some("Ärmel"), 0, 3), seg(1, None, 3, 6), seg(2, Some("Segment 1"), 6, 9), seg(3, None, 9, 12)]
                .into(),
        ),
        matrix: false,
    };
    assert_eq!(zone_leds("ÄRMEL", &strip), Ok(0..3));
    assert_eq!(zone_leds("  ärmel ", &strip), Ok(0..3));
    // A real name "Segment 1" wins over the number 1.
    assert_eq!(zone_leds("Segment 1", &strip), Ok(6..9));
    assert_eq!(zone_leds("SEGMENT 3", &strip), Ok(9..12));
    assert_eq!(zone_leds("segment 03", &strip), Ok(9..12));
    for odd in ["Segmentü1", "Ségment 1", "Segment", "Segment -1", "Segment 99", "", " ", "Seg 1", "€€€€€€€€€"]
    {
        assert!(zone_leds(odd, &strip).is_err(), "{odd}");
    }
    assert!(same_zone("ZONE Ü", "zone ü"));
    assert!(same_zone(" a ", "A"));
    assert!(!same_zone("Zone 1", "Zone 2"));
}

/// A strip already handed back to WLED: shutting Tessera down sends black with the 1 s timeout
/// again (WLED's own effect goes dark for about a second). Records the behaviour.
#[test]
fn review_shutdown_of_a_released_strip() {
    let udp = UdpMock::new();
    let segments = Arc::new(Mutex::new(json!([{ "id": 0, "start": 0, "stop": 4, "n": "A" }])));
    let http = segmented(segments.clone());
    let mut m = DeviceManager::with_timing(&rgb(json!([zone(udp.port(), "A", "A", 0.0)])), probing(&http));
    wait_for("a red frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[255, 0, 0]; 4].concat())
    });
    *lock(&segments) = json!([{ "id": 0, "start": 0, "stop": 4, "n": "Other" }]);
    wait_for("the hand-back", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| released(p))
    });
    std::thread::sleep(Duration::from_millis(400));
    udp.drain();
    drop(m);
    let at_exit = collect(&udp, Duration::from_millis(400));
    eprintln!("packets at shutdown of a released strip: {}", at_exit.len());
    assert!(at_exit.iter().all(|p| released(p)), "{at_exit:?}");
}

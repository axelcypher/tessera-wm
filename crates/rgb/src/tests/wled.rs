//! The WLED backend against a UDP receiver and a mock `/json/info` endpoint.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;

fn wled_config(port: u16, extra: serde_json::Value) -> tessera_config::RgbConfig {
    let mut device = json!({
        "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": port,
        "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
    });
    for (k, v) in extra.as_object().unwrap() {
        device[k] = v.clone();
    }
    config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [device] }))
}

#[test]
fn drgb_frames_keepalive_and_release() {
    let udp = UdpMock::new();
    let mut m = manager(&wled_config(udp.port(), json!({ "led_count": 4 })));
    let mut expected = vec![2u8, 2];
    for x in [0.125, 0.375, 0.625, 0.875] {
        expected.extend([byte(x), byte(0.5), byte(0.4)]);
    }
    let first = wait_for("a DRGB packet", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    assert_eq!(first, expected);
    let s = status(&m, "Strip");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(4)));

    // No new frames: the last one is repeated as keepalive (every 150 ms in the tests), with
    // the active 2 s timeout.
    udp.drain();
    let a = udp.recv(T).unwrap();
    let at = Instant::now();
    let b = udp.recv(T).unwrap();
    let gap = at.elapsed();
    assert_eq!((a, b.clone()), (expected.clone(), expected));
    assert!(gap >= Duration::from_millis(100), "keepalive after {gap:?}");

    // Shutdown hands the strip back: black with a 1 s timeout.
    drop(m);
    let last = wait_for("the final frame", T, || udp.recv(Duration::from_millis(5)).filter(|p| p[1] == 1));
    assert_eq!(last, [vec![2, 1], vec![0; 12]].concat());
}

#[test]
fn long_strips_are_split_into_dnrgb_packets() {
    let udp = UdpMock::new();
    let mut m = manager(&wled_config(udp.port(), json!({ "led_count": 1000 })));
    let mut packets = BTreeMap::new();
    wait_for("three DNRGB packets", T, || {
        m.render(&|_, _| [1.0, 0.6, 0.0], 1.0);
        while let Some(p) = udp.recv(Duration::from_millis(5)) {
            assert_eq!(p[..2], [4, 2], "DNRGB with a 2 s timeout");
            packets.insert(u16::from_be_bytes([p[2], p[3]]), p);
        }
        (packets.len() == 3).then_some(())
    });
    let sizes: Vec<(u16, usize)> = packets.iter().map(|(start, p)| (*start, (p.len() - 4) / 3)).collect();
    assert_eq!(sizes, [(0, 489), (489, 489), (978, 22)]);
    assert!(packets.values().all(|p| p[4..].chunks(3).all(|c| c == [255, 153, 0])));
}

#[test]
fn led_count_is_read_from_json_info_with_retries() {
    let udp = UdpMock::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let http = HttpMock::start(move |r| match r.path.as_str() {
        // The first request fails; the worker retries after its backoff.
        "/json/info" if c.fetch_add(1, Ordering::SeqCst) == 0 => (500, "oops".into()),
        "/json/info" => (200, r#"{"ver":"0.15.0","leds":{"count":5,"fps":0},"name":"Desk"}"#.into()),
        _ => (404, String::new()),
    });
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    let mut m = DeviceManager::with_timing(&wled_config(udp.port(), json!({})), timing);
    let packet = wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    assert_eq!(packet.len(), 2 + 3 * 5);
    let s = status(&m, "Strip");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(5)));
    let requests = http.find("GET", "/json/info");
    assert_eq!(requests.len(), 2);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn invalid_json_info_is_reported() {
    let udp = UdpMock::new();
    let http = HttpMock::start(|_| (200, r#"{"leds":{"count":0}}"#.into()));
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    let m = DeviceManager::with_timing(&wled_config(udp.port(), json!({})), timing);
    let expected = format!("unexpected answer from http://127.0.0.1:{}/json/info: WLED reports 0 LEDs", http.port());
    wait_error(&m, "Strip", &expected);
    assert_eq!(status(&m, "Strip").led_count, None);
    assert!(udp.recv(Duration::from_millis(50)).is_none());
}

#[test]
fn all_off_keeps_the_strip_black_until_the_next_render() {
    let udp = UdpMock::new();
    let mut m = manager(&wled_config(udp.port(), json!({ "led_count": 2 })));
    wait_for("a frame", T, || {
        m.render(&|_, _| [1.0, 1.0, 1.0], 1.0);
        udp.recv(Duration::from_millis(5))
    });
    m.all_off();
    assert!(m.wait_off(T), "the black was delivered");
    // Black with "no timeout", sent three times in case UDP drops one, then nothing: the
    // keepalive (every 150 ms in the tests) does not run while off.
    let black = [vec![2, 255], vec![0; 6]].concat();
    let mut copies = 0;
    while let Some(p) = udp.recv(Duration::from_millis(600)) {
        if p == black {
            copies += 1;
        } else {
            assert_eq!(p[1], 2, "only frames from before the off request may precede it: {p:?}");
        }
    }
    assert_eq!(copies, 3, "one packet and two redundant copies");
    wait_for("white again", T, || {
        m.render(&|_, _| [1.0, 1.0, 1.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [255; 6])
    });
    // Back to the active timeout, with keepalives.
    udp.drain();
    assert_eq!(udp.recv(T).map(|p| p[1]), Some(2));
}

#[test]
fn an_idle_worker_does_not_wake_up_while_off() {
    let udp = UdpMock::new();
    let mut m = manager(&wled_config(udp.port(), json!({ "led_count": 2 })));
    wait_for("a frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5))
    });
    m.all_off();
    assert!(m.wait_off(T));
    // Let the redundant copies go out.
    std::thread::sleep(Duration::from_millis(400));
    udp.drain();
    let shared = m.shared_states();
    let before: u64 = shared.iter().map(|s| s.loops()).sum();
    // The housekeeping tick is 20 ms in the tests: an awake worker would loop ~25 times.
    std::thread::sleep(Duration::from_millis(500));
    let after: u64 = shared.iter().map(|s| s.loops()).sum();
    assert_eq!(after, before, "the worker slept while the LEDs were off");
    assert!(udp.recv(Duration::from_millis(10)).is_none());
}

/// REVIEW P5-M3: `all_off` (session locked, displays off, PC suspending with
/// `off_when_idle = true`) sends black with the active 2 s realtime timeout and relies on
/// keepalives. When the PC suspends, the keepalives stop and WLED returns to its own effect
/// after 2 s, i.e. the strip lights up while the PC sleeps. WLED's timeout byte 255 keeps
/// realtime mode (black) without further packets.
#[test]
fn review_all_off_keeps_wled_dark_without_keepalives() {
    let udp = UdpMock::new();
    let mut m = manager(&wled_config(udp.port(), json!({ "led_count": 2 })));
    wait_for("a frame", T, || {
        m.render(&|_, _| [1.0, 1.0, 1.0], 1.0);
        udp.recv(Duration::from_millis(5))
    });
    m.all_off();
    let black = wait_for("black", T, || udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [0; 6]));
    assert_eq!(black[1], 255, "black is only held for {} s after the last packet", black[1]);
}

/// A controller whose strip of 12 LEDs has the segments `segments` (shared, so a test can change
/// them), answering `/json/si`.
fn segmented(segments: Arc<std::sync::Mutex<serde_json::Value>>) -> HttpMock {
    HttpMock::start(move |r| match r.path.as_str() {
        "/json/si" => {
            let seg = lock(&segments).clone();
            (200, json!({ "state": { "seg": seg }, "info": { "leds": { "count": 12 }, "live": true } }).to_string())
        }
        _ => (404, String::new()),
    })
}

/// Two devices on one controller, each a zone (segment): one frame of the whole strip, each
/// zone's colours at its segment, black between them; the zones are placed on their own.
#[test]
fn zones_fill_their_segments_of_one_strip() {
    let udp = UdpMock::new();
    let segments = Arc::new(std::sync::Mutex::new(json!([
        { "id": 0, "start": 2, "stop": 6, "n": "Left" },
        { "id": 1, "start": 8, "stop": 12, "n": "Right" }
    ])));
    let http = segmented(segments.clone());
    let zone = |name: &str, zone: &str, x: f32, reverse: bool| {
        json!({
            "name": name, "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "zone": zone,
            "x": x, "y": 0.0, "width": 0.5, "height": 1.0, "layout": "horizontal", "reverse": reverse
        })
    };
    let devices = json!([zone("Right half", "Right", 0.5, true), zone("Left half", "0", 0.0, false)]);
    let config = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }));
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    let mut m = DeviceManager::with_timing(&config, timing);
    let packet = wait_for("a frame of the whole strip", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    let mut expected = vec![2u8, 2];
    let led = |x: f32| [byte(x), byte(0.5), byte(0.4)];
    expected.extend([[0; 3]; 2].concat());
    for x in [0.0625, 0.1875, 0.3125, 0.4375] {
        expected.extend(led(x)); // LEDs 2–5: the left half, left to right
    }
    expected.extend([[0; 3]; 2].concat());
    for x in [0.9375, 0.8125, 0.6875, 0.5625] {
        expected.extend(led(x)); // LEDs 8–11: the right half, reversed
    }
    assert_eq!(packet, expected);
    for name in ["Left half", "Right half"] {
        let s = status(&m, name);
        assert_eq!((s.state, s.led_count, s.error), (ConnectionState::Connected, Some(4), None), "{name}");
    }
    assert_eq!(http.find("GET", "/json/si").len(), 1);
    assert!(http.find("GET", "/json/info").is_empty());
    let positions = m.led_positions();
    assert_eq!(
        positions.iter().map(|d| (d.name.as_str(), d.positions.len())).collect::<Vec<_>>(),
        [("Right half", 4), ("Left half", 4)]
    );
}

/// A zone whose segment the controller does not have fails on its own; the reachability check
/// follows segments changed in WLED.
#[test]
fn zones_follow_the_segments_of_the_controller() {
    let udp = UdpMock::new();
    let segments = Arc::new(std::sync::Mutex::new(json!([{ "id": 0, "start": 0, "stop": 6, "n": "A" }])));
    let http = segmented(segments.clone());
    let zone = |name: &str, zone: &str| {
        json!({ "name": name, "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "zone": zone,
                "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 })
    };
    let devices = json!([zone("A", "a"), zone("B", "B")]);
    let config = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }));
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    timing.wled_probe = Some(crate::worker::ProbeTiming {
        first: Duration::from_millis(30),
        interval: Duration::from_millis(60),
        retry_min: Duration::from_millis(30),
        retry_max: Duration::from_millis(120),
        grace: Duration::from_secs(60),
    });
    let mut m = DeviceManager::with_timing(&config, timing);
    let packet = wait_for("a frame", T, || {
        m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5))
    });
    assert_eq!(packet, [vec![2, 2], [[255, 0, 0]; 6].concat(), vec![0; 18]].concat());
    let b = status(&m, "B");
    assert_eq!(b.state, ConnectionState::Failed);
    assert_eq!(b.error.as_deref(), Some(r#"WLED has no segment 'B' (segments: 0 "A")"#));
    // Segment B is added in WLED: the next check picks it up.
    *lock(&segments) =
        json!([{ "id": 0, "start": 0, "stop": 6, "n": "A" }, { "id": 1, "start": 6, "stop": 12, "n": "B" }]);
    wait_for("zone B", T, || {
        m.render(&|_, _| [0.0, 1.0, 0.0], 1.0);
        Some(status(&m, "B")).filter(|s| s.state == ConnectionState::Connected && s.led_count == Some(6))
    });
    wait_for("a frame with both zones", T, || {
        m.render(&|_, _| [0.0, 1.0, 0.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[0, 255, 0]; 12].concat())
    });
    assert!(http.find("GET", "/json/info").is_empty(), "zones ask /json/si only");
}

/// Every zone of a controller lost at runtime: the strip goes back to WLED (black with the 1 s
/// timeout, then nothing), "all off" darkens it, the end of "all off" hands it back again without
/// a frame, and a zone that returns takes it again.
#[test]
fn a_strip_without_zones_goes_back_to_wled_until_a_zone_returns() {
    let udp = UdpMock::new();
    let segments = Arc::new(std::sync::Mutex::new(json!([{ "id": 0, "start": 0, "stop": 12, "n": "A" }])));
    let http = segmented(segments.clone());
    let devices = json!([{ "name": "A", "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "zone": "A",
                           "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }]);
    let config = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }));
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    timing.wled_probe = Some(crate::worker::ProbeTiming {
        first: Duration::from_millis(30),
        interval: Duration::from_millis(60),
        retry_min: Duration::from_millis(30),
        retry_max: Duration::from_millis(120),
        grace: Duration::from_secs(60),
    });
    let mut m = DeviceManager::with_timing(&config, timing);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("a red frame", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [[255, 0, 0]; 12].concat())
    });
    let released = |p: &Vec<u8>| p[..2] == [2, 1] && p[2..].iter().all(|&b| b == 0);
    // The segment is renamed in WLED: the strip is handed back.
    *lock(&segments) = json!([{ "id": 0, "start": 0, "stop": 12, "n": "Other" }]);
    wait_for("the hand-back", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5)).filter(released)
    });
    std::thread::sleep(Duration::from_millis(400));
    udp.drain();
    std::thread::sleep(Duration::from_millis(400));
    assert!(udp.recv(Duration::from_millis(5)).is_none(), "nothing is sent after the hand-back");
    // "All off" darkens the strip; its end hands it back again although no frame comes.
    m.all_off();
    wait_for("black with no timeout", T, || udp.recv(Duration::from_millis(5)).filter(|p| p[1] == 255));
    std::thread::sleep(Duration::from_millis(400));
    udp.drain();
    m.render(&red, 1.0);
    wait_for("the hand-back after all off", T, || udp.recv(Duration::from_millis(5)).filter(released));
    // The segment returns: the check finds it and the frames come back.
    *lock(&segments) = json!([{ "id": 0, "start": 0, "stop": 12, "n": "A" }]);
    wait_for("red again", T, || {
        m.render(&red, 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[..2] == [2, 2] && p[2..] == [[255, 0, 0]; 12].concat())
    });
}

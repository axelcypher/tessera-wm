//! The WLED backend against a UDP receiver and a mock `/json/info` endpoint.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::{ConnectionState, DeviceManager};

const T: Duration = Duration::from_secs(5);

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
    let s = wait_state(&m, "Strip", ConnectionState::Failed);
    assert_eq!(
        s.error.as_deref(),
        Some(
            format!("unexpected answer from http://127.0.0.1:{}/json/info: WLED reports 0 LEDs", http.port()).as_str()
        )
    );
    assert_eq!(s.led_count, None);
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
    let black = [vec![2, 2], vec![0; 6]].concat();
    wait_for("black", T, || udp.recv(Duration::from_millis(5)).filter(|p| *p == black));
    // Keepalives repeat black while off.
    udp.drain();
    assert_eq!(udp.recv(T), Some(black));
    wait_for("white again", T, || {
        m.render(&|_, _| [1.0, 1.0, 1.0], 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] == [255; 6])
    });
}

//! The Nanoleaf backend against a mock OpenAPI (HTTP) and a UDP receiver for the stream.

use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;
const TOKEN: &str = "s3cretToken42";

/// Three panels in a row and a Shapes controller (no LEDs); panel 3 is the rightmost.
const LAYOUT: &str = r#"{"numPanels":4,"sideLength":100,"positionData":[
    {"panelId":11,"x":0,"y":0,"o":0,"shapeType":7},
    {"panelId":0,"x":0,"y":-50,"o":0,"shapeType":12},
    {"panelId":22,"x":100,"y":0,"o":0,"shapeType":7},
    {"panelId":3,"x":200,"y":0,"o":0,"shapeType":7}]}"#;

fn nanoleaf_config(port: u16, token: &str) -> tessera_config::RgbConfig {
    config(json!({
        "enabled": true,
        "fps": 120,
        "openrgb": { "enabled": false },
        "devices": [{
            "name": "Panels", "backend": "nanoleaf", "host": "127.0.0.1", "port": port, "token": token,
            "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
        }]
    }))
}

fn api() -> HttpMock {
    HttpMock::start(|r| match (r.method.as_str(), r.path.as_str()) {
        ("GET", p) if p == format!("/api/v1/{TOKEN}/panelLayout/layout") => (200, LAYOUT.into()),
        ("GET", p) if p == format!("/api/v1/{TOKEN}/effects/select") => (200, "\"Northern Lights\"".into()),
        ("PUT", p) if p == format!("/api/v1/{TOKEN}/effects") => (204, String::new()),
        ("GET" | "PUT", _) => (401, String::new()),
        _ => (404, String::new()),
    })
}

/// `(panel id, r, g, b)` of a v2 frame.
fn decode(packet: &[u8]) -> Vec<(u16, [u8; 3])> {
    let n = u16::from_be_bytes([packet[0], packet[1]]) as usize;
    assert_eq!(packet.len(), 2 + 8 * n, "{packet:?}");
    packet[2..]
        .chunks_exact(8)
        .map(|c| {
            assert_eq!((c[5], u16::from_be_bytes([c[6], c[7]])), (0, 1), "white channel 0, transition 100 ms");
            (u16::from_be_bytes([c[0], c[1]]), [c[2], c[3], c[4]])
        })
        .collect()
}

#[test]
fn panels_stream_at_their_layout_positions_and_the_effect_is_restored() {
    let http = api();
    let udp = UdpMock::new();
    let mut timing = fast_timing();
    timing.nanoleaf_stream_port = udp.port();
    let mut m = DeviceManager::with_timing(&nanoleaf_config(http.port(), TOKEN), timing);
    let frame = wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    // The row of panels is fitted into the square rectangle on a 16:9 canvas: full width,
    // vertically centred. Red follows x.
    let panels = decode(&frame);
    assert_eq!(panels.iter().map(|p| p.0).collect::<Vec<_>>(), [11, 22, 3], "the controller is skipped");
    assert_eq!(panels.iter().map(|p| p.1[0]).collect::<Vec<_>>(), [0, byte(0.5), 255]);
    assert!(panels.iter().all(|p| p.1[1] == byte(0.5) && p.1[2] == byte(0.4)), "{panels:?}");
    let s = status(&m, "Panels");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(3)));
    assert!(http.find("PUT", &format!("/api/v1/{TOKEN}/effects"))[0].body.contains("extControl"));

    // Unchanged frames are not sent again; there is no keepalive.
    udp.drain();
    for _ in 0..20 {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(udp.recv(Duration::from_millis(100)).is_none());

    // "All off" sends black once.
    m.all_off();
    assert!(m.wait_off(T));
    let black = udp.recv(T).unwrap();
    assert!(decode(&black).iter().all(|p| p.1 == [0, 0, 0]));
    assert!(udp.recv(Duration::from_millis(100)).is_none());

    // Shutdown selects the previous effect again, once. (On a loaded machine a request may have
    // failed and the stream been set up again meanwhile: another `extControl` before it.)
    drop(m);
    let restore = http.find("PUT", &format!("/api/v1/{TOKEN}/effects"));
    let bodies: Vec<serde_json::Value> = restore.iter().map(|r| serde_json::from_str(&r.body).unwrap()).collect();
    let select = json!({ "select": "Northern Lights" });
    assert_eq!(bodies.last(), Some(&select), "{bodies:?}");
    assert_eq!(bodies.iter().filter(|b| **b == select).count(), 1, "{bodies:?}");
    assert!(restore[..restore.len() - 1].iter().all(|r| r.body.contains("extControl")), "{bodies:?}");
}

#[test]
fn a_rejected_token_is_reported_without_revealing_it() {
    let http = api();
    let m = DeviceManager::with_timing(&nanoleaf_config(http.port(), "wrongToken"), fast_timing());
    // The rejection, not a failed connection on a loaded machine before it.
    let error = wait_for("the rejection", T, || {
        let s = status(&m, "Panels");
        s.error.filter(|e| s.state == ConnectionState::Failed && e.contains("rejected the token"))
    });
    assert!(error.contains("pair again"), "{error}");
    assert!(!error.contains("wrongToken"), "{error}");
    let workers = format!("{:?}", m.shared_states());
    assert!(workers.contains("<token>") && !workers.contains("wrongToken"), "the token is not in debug output");
}

#[test]
fn connection_errors_do_not_reveal_the_token() {
    // Nothing listens on this port.
    let closed = crate::net::ClosedPort::new();
    let port = closed.port();
    let m = DeviceManager::with_timing(&nanoleaf_config(port, TOKEN), fast_timing());
    let s = wait_state(&m, "Panels", ConnectionState::Failed);
    let error = s.error.unwrap();
    assert!(error.contains("Nanoleaf controller online"), "{error}");
    assert!(!error.contains(TOKEN), "{error}");
}

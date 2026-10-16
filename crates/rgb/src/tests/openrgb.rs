//! The OpenRGB client against a mock SDK server.

use std::io::Write;
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::color::Rgb;
use crate::openrgb::protocol::testing::{TestController, packet};

const T: Duration = WAIT;

fn auto_config(port: u16) -> tessera_config::RgbConfig {
    config(json!({ "enabled": true, "fps": 120, "openrgb": { "host": "127.0.0.1", "port": port } }))
}

#[test]
fn auto_added_controllers_show_the_canvas_and_follow_device_list_updates() {
    let server = MockOpenRgb::start(vec![TestController::new("Strip", &[("A", 4)])], Some(4));
    // The test timing waits long for answers: the handshake and the single connection below are
    // what is checked, not a reply that came late on a loaded machine.
    let mut m = manager(&auto_config(server.port()));
    let strip =
        |y: f32| -> Vec<Rgb> { [0.125, 0.375, 0.625, 0.875].iter().map(|&x| [byte(x), byte(y), byte(0.4)]).collect() };

    // One controller fills the whole canvas: LED centres on the horizontal middle line.
    let first = poll(T, || {
        m.render(&gradient, 1.0);
        server.last_update(0)
    })
    .unwrap_or_else(|| panic!("timed out waiting for colours for the strip: {}", explain(&server, &m)));
    assert_eq!(first, strip(0.5));
    // Handshake: version 3 announced, min(3, 4) used, the controller switched to Direct mode
    // before the first colours.
    assert_eq!(
        server.events()[..6],
        [
            Event::Version(3),
            Event::Name("Tessera".into()),
            Event::Count,
            Event::Data { index: 0, version: Some(3) },
            Event::CustomMode(0),
            Event::Update(0, strip(0.5)),
        ]
    );
    let s = status(&m, "Strip");
    assert_eq!((s.state, s.led_count, s.error), (ConnectionState::Connected, Some(4), None));

    // An unknown unsolicited packet is skipped; DEVICE_LIST_UPDATED re-enumerates and the two
    // controllers now share the canvas in two rows.
    server.state().push.push(packet(0, 9999, &[7; 100]));
    server.set_controllers(vec![TestController::new("Strip", &[("A", 4)]), TestController::new("Fan", &[("F", 2)])]);
    let fan = poll(T, || {
        m.render(&gradient, 1.0);
        server.last_update(1)
    })
    .unwrap_or_else(|| panic!("timed out waiting for colours for the new controller: {}", explain(&server, &m)));
    assert_eq!(fan, [[byte(0.25), byte(0.75), byte(0.4)], [byte(0.75), byte(0.75), byte(0.4)]]);
    wait_for("the strip in the top row", T, || {
        m.render(&gradient, 1.0);
        (server.last_update(0) == Some(strip(0.25))).then_some(())
    });
    let names: Vec<String> = m.devices().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["Strip", "Fan"]);
    let events = server.events();
    assert_eq!(events.iter().filter(|e| **e == Event::CustomMode(0)).count(), 2, "{events:?}");
    assert_eq!(events.iter().filter(|e| **e == Event::CustomMode(1)).count(), 1);
    assert!(events.contains(&Event::Data { index: 1, version: Some(3) }));
    assert_eq!(server.connections(), 1, "re-enumeration must not reconnect");
}

#[test]
fn zone_devices_update_only_their_zones() {
    let board = || TestController::new("ASUS Motherboard", &[("Header 1", 2), ("Header 2", 4), ("Header 3", 1)]);
    let server = MockOpenRgb::start(vec![board()], Some(3));
    let port = server.port();
    let device = |name: &str, zone: &str, x: f32| {
        json!({
            "name": name, "backend": "openrgb", "match": "motherboard", "zone": zone,
            "x": x, "y": 0.0, "width": 1.0, "height": 1.0, "layout": "horizontal", "white_point": "#ff8000"
        })
    };
    let cfg = |devices: serde_json::Value| {
        config(json!({
            "enabled": true,
            "fps": 120,
            "brightness": 0.5,
            "openrgb": { "host": "127.0.0.1", "port": port, "auto_add": false },
            "devices": devices
        }))
    };
    let mut m = manager(&cfg(
        json!([device("Fans", "header 2", 0.0), { "name": "Ghost", "backend": "openrgb", "match": "nothing" }]),
    ));
    let sample = |x: f32, _: f32| [x, 0.8, 1.0];
    let got = wait_for("colours for the zone", T, || {
        m.render(&sample, 1.0);
        server.zone_updates(0, 1).pop()
    });
    // Brightness 0.5, white point (255, 128, 0): r = x * 0.5, g = 0.8 * 0.5 * 128/255 = 0.2008
    // -> 51, b = 0. Header 1 and 3 are not touched at all.
    assert_eq!(got, [[16, 51, 0], [48, 51, 0], [80, 51, 0], [112, 51, 0]]);
    assert!(server.updates(0).is_empty(), "no whole-controller update for a zone device");
    assert!(server.zone_updates(0, 0).is_empty() && server.zone_updates(0, 2).is_empty());
    let fans = status(&m, "Fans");
    assert_eq!((fans.state, fans.led_count), (ConnectionState::Connected, Some(4)));
    let ghost = status(&m, "Ghost");
    assert_eq!(ghost.state, ConnectionState::Failed);
    assert_eq!(
        ghost.error.as_deref(),
        Some(
            format!("no controller on 127.0.0.1:{port} matches \"nothing\" (controllers: \"ASUS Motherboard\")")
                .as_str()
        )
    );

    // A second device on another zone of the same controller: one SETCUSTOMMODE in total,
    // each zone gets its own updates.
    m.update_config(&cfg(json!([device("Fans", "header 2", 0.0), device("Pump", "Header 3", 0.0)])));
    let pump = wait_for("colours for the second zone", T, || {
        m.render(&sample, 1.0);
        server.zone_updates(0, 2).pop()
    });
    assert_eq!(pump, [[64, 51, 0]]);
    assert_eq!(server.events().iter().filter(|e| matches!(e, Event::CustomMode(_))).count(), 1);

    // Unchanged zones are not resent: only the moved device's zone is updated.
    let fans_before = server.zone_updates(0, 1).len();
    m.update_config(&cfg(json!([device("Fans", "header 2", 0.0), device("Pump", "Header 3", -0.25)])));
    wait_for("the moved device", T, || {
        m.render(&sample, 1.0);
        (server.zone_updates(0, 2).last() == Some(&vec![[32, 51, 0]])).then_some(())
    });
    assert_eq!(server.zone_updates(0, 1).len(), fans_before);

    // Removing a device turns its zone off once; the other zone keeps streaming.
    m.update_config(&cfg(json!([device("Fans", "header 2", 0.0)])));
    wait_for("the released zone", T, || {
        m.render(&sample, 1.0);
        (server.zone_updates(0, 2).last() == Some(&vec![[0, 0, 0]])).then_some(())
    });
    // Shutdown turns the remaining zone off with a zone update as well. (On a loaded machine the
    // mock may read it only after the client gave up waiting for it, `LINGER`.)
    drop(m);
    wait_for("the end of the connection", T, || (server.events().last() == Some(&Event::Disconnected)).then_some(()));
    assert_eq!(server.zone_updates(0, 1).last(), Some(&vec![[0, 0, 0]; 4]));
    assert!(server.updates(0).is_empty());
}

#[test]
fn protocol_zero_servers_are_detected_by_timeout() {
    let server = MockOpenRgb::start(vec![TestController::new("Old", &[("A", 2)])], None);
    // The version reply that never comes is waited for 1 s.
    let timing = crate::worker::Timing { version_reply: Duration::from_secs(1), ..fast_timing() };
    let mut m = crate::DeviceManager::with_timing(&auto_config(server.port()), timing);
    let got = wait_for("colours", T, || {
        m.render(&gradient, 1.0);
        server.last_update(0)
    });
    assert_eq!(got, [[byte(0.25), byte(0.5), byte(0.4)], [byte(0.75), byte(0.5), byte(0.4)]]);
    // The controller data request carries no version body for protocol 0.
    assert!(server.events().contains(&Event::Data { index: 0, version: None }));
    assert_eq!(status(&m, "Old").state, ConnectionState::Connected);
}

#[test]
fn reconnects_after_the_server_restarts() {
    let server = MockOpenRgb::start(vec![TestController::new("Strip", &[("A", 3)])], Some(3));
    let port = server.port();
    let mut m = manager(&auto_config(port));
    wait_for("colours", T, || {
        m.render(&gradient, 1.0);
        server.last_update(0)
    });
    // The server stops (it keeps its port, see `go_down`).
    server.go_down();
    let lost = wait_for("the connection loss", T, || {
        m.render(&gradient, 1.0);
        Some(status(&m, "Strip")).filter(|s| s.state == ConnectionState::Failed)
    });
    assert!(lost.error.unwrap().contains(&format!("127.0.0.1:{port}")));
    // The last enumeration is kept while disconnected.
    assert_eq!(lost.led_count, Some(3));

    server.come_back();
    let got = wait_for("colours after the restart", T, || {
        m.render(&gradient, 1.0);
        server.last_update(0)
    });
    assert_eq!(got.len(), 3);
    assert_eq!(server.events()[..2], [Event::Version(3), Event::Name("Tessera".into())]);
    let s = status(&m, "Strip");
    assert_eq!((s.state, s.error), (ConnectionState::Connected, None));
}

#[test]
fn unchanged_frames_are_not_resent_and_off_and_shutdown_send_black() {
    let server = MockOpenRgb::start(vec![TestController::new("Strip", &[("A", 3)])], Some(3));
    let mut m = manager(&auto_config(server.port()));
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("colours", T, || {
        m.render(&red, 1.0);
        server.last_update(0)
    });
    for _ in 0..30 {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(server.updates(0), [vec![[255, 0, 0]; 3]]);

    m.all_off();
    wait_for("black", T, || (server.last_update(0) == Some(vec![[0, 0, 0]; 3])).then_some(()));
    // Rendering ends the "off" state.
    wait_for("red again", T, || {
        m.render(&red, 1.0);
        (server.last_update(0) == Some(vec![[255, 0, 0]; 3])).then_some(())
    });
    let before = server.updates(0).len();
    drop(m);
    // The client closed the connection after the server processed the final frame. (On a loaded
    // machine the mock may read both only after the client gave up waiting for it, `LINGER`.)
    wait_for("the end of the connection", T, || (server.events().last() == Some(&Event::Disconnected)).then_some(()));
    let updates = server.updates(0);
    assert_eq!(updates.len(), before + 1);
    assert_eq!(updates.last(), Some(&vec![[0, 0, 0]; 3]));
}

#[test]
fn garbage_from_the_server_fails_the_connection_without_panicking() {
    let mut huge = Vec::new();
    crate::openrgb::protocol::Header { dev_idx: 0, id: 40, size: u32::MAX }.encode(&mut huge);
    for (garbage, expected) in
        [(b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec(), "bad packet magic"), (huge, "exceeds the limit")]
    {
        let server = RawServer::start(move |mut stream, stop| {
            stream.write_all(&garbage).unwrap();
            hold(stream, stop);
        });
        let cfg = config(json!({
            "enabled": true,
            "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": false },
            "devices": [{ "name": "Ram", "backend": "openrgb" }]
        }));
        let m = manager(&cfg);
        let error = wait_for("the protocol error", T, || status(&m, "Ram").error.filter(|e| e.contains(expected)));
        assert!(
            error.starts_with(&format!("unexpected data from OpenRGB server 127.0.0.1:{}", server.port())),
            "{error}"
        );
        assert_eq!(status(&m, "Ram").state, ConnectionState::Failed);
    }
}

#[test]
fn refused_connections_explain_what_to_check() {
    let closed = crate::net::ClosedPort::new();
    let port = closed.port();
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": port, "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    let m = manager(&cfg);
    let s = wait_state(&m, "Ram", ConnectionState::Failed);
    assert_eq!(
        s.error.as_deref(),
        Some(format!("connection refused by 127.0.0.1:{port} – is the OpenRGB SDK server enabled?").as_str())
    );
}

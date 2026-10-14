//! The Govee backend against a UDP receiver standing in for a light's LAN API.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::*;
use crate::govee::MIN_INTERVAL;
use crate::{ConnectionState, DeviceManager};

const T: Duration = Duration::from_secs(5);

fn govee_config(port: u16, extra: Value) -> tessera_config::RgbConfig {
    let mut device = json!({
        "name": "Lamp", "backend": "govee", "host": "127.0.0.1", "port": port,
        "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0, "layout": "horizontal"
    });
    for (k, v) in extra.as_object().unwrap() {
        device[k] = v.clone();
    }
    config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [device] }))
}

/// The next command (`cmd`, `data`).
fn next(udp: &UdpMock, timeout: Duration) -> Option<(String, Value)> {
    let packet = udp.recv(timeout)?;
    let v: Value = serde_json::from_slice(&packet).unwrap();
    Some((v["msg"]["cmd"].as_str().unwrap().to_owned(), v["msg"]["data"].clone()))
}

fn color(data: &Value) -> [u64; 3] {
    let c = &data["color"];
    [c["r"].as_u64().unwrap(), c["g"].as_u64().unwrap(), c["b"].as_u64().unwrap()]
}

#[test]
fn a_light_shows_the_average_of_its_sample_points() {
    let udp = UdpMock::new();
    let mut m = manager(&govee_config(udp.port(), json!({ "led_count": 4 })));
    let first = wait_for("the first command", T, || {
        m.render(&gradient, 1.0);
        next(&udp, Duration::from_millis(5))
    });
    // On, own brightness 100 %, then the colour: red averages the four points along x.
    assert_eq!(first, ("turn".into(), json!({ "value": 1 })));
    assert_eq!(next(&udp, T), Some(("brightness".into(), json!({ "value": 100 }))));
    let (cmd, data) = next(&udp, T).unwrap();
    assert_eq!(cmd, "colorwc");
    assert_eq!(data["colorTemInKelvin"], 0);
    let average =
        (u64::from(byte(0.125)) + u64::from(byte(0.375)) + u64::from(byte(0.625)) + u64::from(byte(0.875)) + 2) / 4;
    assert_eq!(color(&data), [average, u64::from(byte(0.5)), u64::from(byte(0.4))]);
    assert_eq!(status(&m, "Lamp").state, ConnectionState::Connected);
    assert_eq!(status(&m, "Lamp").led_count, Some(1), "one colour, whatever the sample count");

    // The same colour is not sent again.
    for _ in 0..10 {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(next(&udp, Duration::from_millis(150)).is_none());

    // Off switches the light off; the next frame switches it on again with the colour.
    m.all_off();
    assert!(m.wait_off(T));
    assert_eq!(next(&udp, T), Some(("turn".into(), json!({ "value": 0 }))));
    assert!(next(&udp, Duration::from_millis(150)).is_none(), "nothing while off");
    m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
    assert_eq!(next(&udp, T), Some(("turn".into(), json!({ "value": 1 }))));
    let (cmd, data) = next(&udp, T).unwrap();
    assert_eq!((cmd.as_str(), color(&data)), ("colorwc", [255, 0, 0]), "the brightness is set once per session");

    // Shutdown switches it off.
    drop(m);
    assert_eq!(next(&udp, T), Some(("turn".into(), json!({ "value": 0 }))));
}

#[test]
fn colour_changes_are_rate_limited() {
    let udp = UdpMock::new();
    let mut m = manager(&govee_config(udp.port(), json!({})));
    wait_for("a colour", T, || {
        m.render(&|_, _| [0.5, 0.0, 0.0], 1.0);
        next(&udp, Duration::from_millis(5)).filter(|(cmd, _)| cmd == "colorwc")
    });
    // Commands are received on another thread, so the render loop never waits for the socket
    // (whose timeouts are coarse on Windows).
    let window = Duration::from_millis(600);
    let start = Instant::now();
    let receiver = std::thread::spawn(move || {
        let mut colours = Vec::new();
        while start.elapsed() < window {
            if let Some((cmd, data)) = next(&udp, Duration::from_millis(20)) {
                assert_eq!(cmd, "colorwc");
                colours.push((Instant::now(), color(&data)));
            }
        }
        (udp, colours)
    });
    let mut frame = 0u32;
    while start.elapsed() < window {
        frame += 1;
        let v = (frame % 200) as f32 / 255.0;
        m.render(&move |_, _| [v, 0.0, 0.0], 1.0);
        std::thread::yield_now();
    }
    let (udp, colours) = receiver.join().unwrap();
    assert!(frame > 100, "{frame} frames");
    // At most one colour per 100 ms (6 in 600 ms; allow one for the edges).
    assert!((3..=7).contains(&colours.len()), "{} colours in 600 ms", colours.len());
    for pair in colours.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= MIN_INTERVAL - Duration::from_millis(20), "{colours:?}");
    }
    // The last colour is delivered even when the canvas stops changing.
    m.render(&|_, _| [0.0, 0.0, 1.0], 1.0);
    let last = wait_for("the final colour", T, || next(&udp, Duration::from_millis(5)));
    assert_eq!(color(&last.1), [0, 0, 255]);
}

#[test]
fn hosts_are_required_and_duplicates_refused() {
    let m = DeviceManager::with_timing(
        &config(json!({
            "enabled": true,
            "openrgb": { "enabled": false },
            "devices": [
                { "name": "No host", "backend": "govee" },
                { "name": "A", "backend": "govee", "host": "127.0.0.1", "port": 9 },
                { "name": "B", "backend": "govee", "host": "127.0.0.1", "port": 9 },
                { "name": "Nano", "backend": "nanoleaf", "host": "127.0.0.1" },
                { "name": "Bad", "backend": "nanoleaf", "host": "127.0.0.1", "token": "a/../b" }
            ]
        })),
        fast_timing(),
    );
    let errors: Vec<(String, Option<String>)> = m.devices().into_iter().map(|d| (d.name, d.error)).collect();
    assert_eq!(errors[0].1.as_deref(), Some("Govee devices need a host"));
    assert!(errors[2].1.as_deref().unwrap().contains("already driven by device 'A'"), "{errors:?}");
    assert!(errors[3].1.as_deref().unwrap().contains("need the token"), "{errors:?}");
    assert!(errors[4].1.as_deref().unwrap().contains("letters and digits"), "{errors:?}");
}

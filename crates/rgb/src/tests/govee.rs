//! The Govee backend against a UDP receiver standing in for a light's LAN API.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::*;
use crate::govee::{MIN_INTERVAL, POWER_REPEAT_INTERVAL};
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;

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

/// Every command until `quiet` passes without one.
fn drain(udp: &UdpMock, quiet: Duration) -> Vec<(String, Value)> {
    std::iter::from_fn(|| next(udp, quiet)).collect()
}

fn turn(on: bool) -> (String, Value) {
    ("turn".into(), json!({ "value": u8::from(on) }))
}

/// The first command that is not a copy of `turn(skip)` (copies of a `turn` command follow it
/// within [`POWER_REPEAT_INTERVAL`]s).
fn next_skipping(udp: &UdpMock, skip: bool) -> Option<(String, Value)> {
    std::iter::from_fn(|| next(udp, T)).find(|c| *c != turn(skip))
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
    assert_eq!(first, turn(true));
    assert_eq!(next(&udp, T), Some(("brightness".into(), json!({ "value": 100 }))));
    let (cmd, data) = next(&udp, T).unwrap();
    assert_eq!(cmd, "colorwc");
    assert_eq!(data["colorTemInKelvin"], 0);
    let average =
        (u64::from(byte(0.125)) + u64::from(byte(0.375)) + u64::from(byte(0.625)) + u64::from(byte(0.875)) + 2) / 4;
    assert_eq!(color(&data), [average, u64::from(byte(0.5)), u64::from(byte(0.4))]);
    assert_eq!(status(&m, "Lamp").state, ConnectionState::Connected);
    assert_eq!(status(&m, "Lamp").led_count, Some(1), "one colour, whatever the sample count");

    // The same colour is not sent again; "on" is repeated twice in case UDP lost it.
    for _ in 0..10 {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(drain(&udp, Duration::from_millis(250)), [turn(true), turn(true)]);

    // Off switches the light off (three times, then nothing); the next frame switches it on
    // again with the colour.
    m.all_off();
    assert!(m.wait_off(T));
    let started = Instant::now();
    assert_eq!(next(&udp, T), Some(turn(false)));
    assert_eq!(drain(&udp, Duration::from_millis(250)), [turn(false), turn(false)], "nothing else while off");
    assert!(started.elapsed() >= POWER_REPEAT_INTERVAL * 2, "the copies are spread out");
    m.render(&|_, _| [1.0, 0.0, 0.0], 1.0);
    assert_eq!(next(&udp, T), Some(turn(true)));
    let (cmd, data) = next_skipping(&udp, true).unwrap();
    assert_eq!((cmd.as_str(), color(&data)), ("colorwc", [255, 0, 0]), "the brightness is set once per session");

    // Shutdown switches it off, three times as well.
    drop(m);
    assert_eq!(next_skipping(&udp, true), Some(turn(false)));
    assert_eq!(drain(&udp, Duration::from_millis(250)), [turn(false), turn(false)]);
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
    // (whose timeouts are coarse on Windows). A window counts only if both loops ran throughout
    // (on a loaded machine a thread may stand still for seconds); otherwise only the measurement
    // is made again. The limit itself is checked in every window.
    let window = Duration::from_millis(600);
    let mut udp = udp;
    // An undisturbed window whose colours came too few or too close (a thread that stood still
    // briefly after all) is measured again, up to five times; a broken limit fails all.
    let mut failed = Vec::new();
    for attempt in 1.. {
        udp.drain();
        let start = Instant::now();
        let receiver = std::thread::spawn(move || {
            // From the start of the window: a receiver that started late counts as disturbed
            // (the commands waiting meanwhile come back to back).
            let (mut colours, mut longest, mut last) = (Vec::new(), Duration::ZERO, start);
            while start.elapsed() < window {
                match next(&udp, Duration::from_millis(20)) {
                    // The copies of the "on" command that preceded the first colour.
                    Some((cmd, data)) if cmd == "turn" => assert_eq!(data, json!({ "value": 1 })),
                    Some((cmd, data)) => {
                        assert_eq!(cmd, "colorwc");
                        colours.push((Instant::now(), color(&data)));
                    }
                    None => {}
                }
                longest = longest.max(last.elapsed());
                last = Instant::now();
            }
            (udp, colours, longest)
        });
        let (mut frame, mut longest, mut last) = (0u32, Duration::ZERO, start);
        while start.elapsed() < window {
            frame += 1;
            let v = (frame % 200) as f32 / 255.0;
            m.render(&move |_, _| [v, 0.0, 0.0], 1.0);
            longest = longest.max(last.elapsed());
            last = Instant::now();
            std::thread::yield_now();
        }
        let (back, colours, receiver_longest) = receiver.join().unwrap();
        udp = back;
        // At most one colour per 100 ms (6 in 600 ms; allow one for the edges).
        assert!(colours.len() <= 7, "{} colours in 600 ms", colours.len());
        let undisturbed =
            frame > 100 && longest < Duration::from_millis(40) && receiver_longest < Duration::from_millis(80);
        if undisturbed {
            // The times are taken on arrival, so they are judged only when the receiver ran
            // throughout.
            let times: Vec<Instant> = colours.iter().map(|c| c.0).collect();
            let judged = spaced(&times, MIN_INTERVAL, Duration::from_millis(20)).and_then(|()| {
                (colours.len() >= 3)
                    .then_some(())
                    .ok_or(format!("{} colours in 600 ms ({frame} frames)", colours.len()))
            });
            match judged {
                Ok(()) => break,
                Err(e) => failed.push(e),
            }
            assert!(failed.len() < 5, "{failed:?}");
        }
        eprintln!(
            "attempt {attempt}: disturbed ({frame} frames, render gap {longest:?}, receiver gap {receiver_longest:?})"
        );
        assert!(attempt < 50, "no undisturbed window of 600 ms in {attempt} attempts");
    }
    // The last colour is delivered even when the canvas stops changing (after a colour of the
    // window above that was still waiting for its interval, on a loaded machine).
    m.render(&|_, _| [0.0, 0.0, 1.0], 1.0);
    wait_for("the final colour", T, || {
        next(&udp, Duration::from_millis(5)).filter(|c| c.0 != "turn" && color(&c.1) == [0, 0, 255])
    });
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

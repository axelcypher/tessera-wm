//! Review phase 12, attempt 2 (`docs/reviews/phase-12-attempt-2.md`), part C: what `tessera-rgb`
//! reports about OpenRGB controllers for the list "Found by OpenRGB" of the device layout editor
//! (P12-M1, `DeviceStatus.controller`), taken over from `review-tests/phase-12-attempt-2-rgb.rs`.
//!
//! Everything runs against the mock OpenRGB server of the test support on 127.0.0.1; no USB
//! backend is configured, no real device is touched.
//!
//! Changed against the original: the former `bug_the_device_made_from_the_second_stick_…` test
//! (P12v2-N2) configures the table the editor writes now for "… #2" (`match = "… #2"`, which
//! binds the second identical controller); the table of the reviewed editor (`match = "…"`) is
//! checked as well and still binds the first free stick, as documented for a plain `match`.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::openrgb::protocol::testing::TestController;

const T: Duration = Duration::from_secs(5);
const RAM: &str = "G.Skill Trident Z Neo";

fn cfg(port: u16, devices: serde_json::Value) -> tessera_config::RgbConfig {
    config(json!({
        "enabled": true,
        "fps": 120,
        "openrgb": { "host": "127.0.0.1", "port": port, "auto_add": true },
        "devices": devices
    }))
}

/// Two identical sticks (4 and 5 LEDs, to tell them apart).
fn two_sticks() -> MockOpenRgb {
    MockOpenRgb::start(
        vec![TestController::new(RAM, &[("Stick", 4)]), TestController::new(RAM, &[("Stick", 5)])],
        Some(4),
    )
}

/// `(name, controller, led_count)` of every entry once `count` entries are connected.
fn entries(m: &mut crate::DeviceManager, count: usize) -> Vec<(String, Option<String>, Option<u32>)> {
    wait_for("the entries", T, || {
        m.render(&gradient, 1.0);
        (m.devices().len() == count && m.devices().iter().all(|d| d.state == ConnectionState::Connected)).then_some(())
    });
    m.devices().iter().map(|d| (d.name.clone(), d.controller.clone(), d.led_count)).collect()
}

/// The chain the editor relies on: configured devices are reported without `controller` (also
/// in the JSON of `list-devices`/`rgb-preview`, where the key is left out), auto-added ones with
/// the controller's name, identical controllers as "Name", "Name #2".
#[test]
fn ok_auto_added_entries_carry_their_controller() {
    // Two identical sticks and a graphics card.
    let server = MockOpenRgb::start(
        vec![
            TestController::new(RAM, &[("Stick", 4)]),
            TestController::new(RAM, &[("Stick", 5)]),
            TestController::new("Gigabyte RTX2070S Gaming OC", &[("GPU", 3)]),
        ],
        Some(4),
    );
    let mut m = manager(&cfg(server.port(), json!([{ "name": "GPU", "backend": "openrgb", "match": "rtx" }])));
    let seen = entries(&mut m, 3);
    assert_eq!(
        seen,
        [
            ("GPU".to_owned(), None, Some(3)),
            (RAM.to_owned(), Some(RAM.to_owned()), Some(4)),
            (format!("{RAM} #2"), Some(RAM.to_owned()), Some(5)),
        ]
    );
    let text = serde_json::to_value(m.devices()).unwrap();
    assert!(text[0].get("controller").is_none(), "{text}");
    assert_eq!(text[2]["controller"], RAM);
}

/// P12v2-N2: the table the editor writes when "… #2" (the second stick, 5 LEDs) is dragged onto
/// the canvas first, `name = "… #2"`, `match = "… #2"`, drives the second stick; the first stick
/// stays added automatically under the plain name, which the editor offers next.
#[test]
fn p12v2_n2_the_device_made_from_the_second_stick_drives_the_second_stick() {
    let server = two_sticks();
    let second = format!("{RAM} #2");
    let mut m = manager(&cfg(
        server.port(),
        json!([{ "name": second, "backend": "openrgb", "match": second, "position": [0.0, 1200.0], "size": [100.0, 20.0] }]),
    ));
    let seen = entries(&mut m, 2);
    assert_eq!(seen, [(second.clone(), None, Some(5)), (RAM.to_owned(), Some(RAM.to_owned()), Some(4))]);
    // Then the first stick is dragged too (`match` = its listed name): each drives its own stick,
    // in whichever order they are in the file.
    let both = json!([
        { "name": second, "backend": "openrgb", "match": second },
        { "name": RAM, "backend": "openrgb", "match": RAM },
    ]);
    m.update_config(&cfg(server.port(), both));
    let seen = wait_for("both configured", T, || {
        m.render(&gradient, 1.0);
        let list = m.devices();
        // Applied once no entry is added automatically any more.
        (list.len() == 2 && list.iter().all(|d| d.controller.is_none() && d.led_count.is_some()))
            .then(|| list.iter().map(|d| (d.name.clone(), d.led_count)).collect::<Vec<_>>())
    });
    assert_eq!(seen, [(second.clone(), Some(5)), (RAM.to_owned(), Some(4))]);
    // The table of the reviewed editor (a plain `match`) takes the first free stick, as a plain
    // `match` always did; the second stick is added automatically again.
    let old = json!([{ "name": second, "backend": "openrgb", "match": RAM }]);
    m.update_config(&cfg(server.port(), old));
    let seen = wait_for("the old table", T, || {
        m.render(&gradient, 1.0);
        let list = m.devices();
        (list.len() == 2 && list[1].controller.is_some())
            .then(|| list.iter().map(|d| (d.name.clone(), d.controller.is_some(), d.led_count)).collect::<Vec<_>>())
    });
    assert_eq!(seen, [(second.clone(), false, Some(4)), (second, true, Some(5))]);
}

//! Review phase 12, attempt 2 (`docs/reviews/phase-12-attempt-2.md`), part C: what `tessera-rgb`
//! reports about OpenRGB controllers for the list "Found by OpenRGB" of the device layout editor
//! (P12-M1, `DeviceStatus.controller`, reviewed commit `6981f5c`).
//!
//! The tests use the internals of `tessera-rgb` (the mock OpenRGB server of its test support on
//! 127.0.0.1; no USB backend is configured, no real device is touched). To run them:
//!
//! ```text
//! cp review-tests/phase-12-attempt-2-rgb.rs crates/rgb/src/tests/review_p12a2.rs
//! echo 'mod review_p12a2;' >> crates/rgb/src/tests/mod.rs
//! cargo test -p tessera-rgb review_p12a2 -- --nocapture
//! rm crates/rgb/src/tests/review_p12a2.rs; git checkout crates/rgb/src/tests/mod.rs
//! ```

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

/// The chain the editor relies on: configured devices are reported without `controller` (also
/// in the JSON of `list-devices`/`rgb-preview`, where the key is left out), auto-added ones with
/// the controller's name, identical controllers as "Name", "Name #2".
#[test]
fn ok_auto_added_entries_carry_their_controller() {
    // Two identical sticks (4 and 5 LEDs, to tell them apart) and a graphics card.
    let server = MockOpenRgb::start(
        vec![
            TestController::new(RAM, &[("Stick", 4)]),
            TestController::new(RAM, &[("Stick", 5)]),
            TestController::new("Gigabyte RTX2070S Gaming OC", &[("GPU", 3)]),
        ],
        Some(4),
    );
    let mut m = manager(&cfg(server.port(), json!([{ "name": "GPU", "backend": "openrgb", "match": "rtx" }])));
    wait_for("three entries", T, || {
        m.render(&gradient, 1.0);
        (m.devices().len() == 3 && m.devices().iter().all(|d| d.state == ConnectionState::Connected)).then_some(())
    });
    let list = m.devices();
    let seen: Vec<(String, Option<String>, Option<u32>)> =
        list.iter().map(|d| (d.name.clone(), d.controller.clone(), d.led_count)).collect();
    println!("{seen:?}");
    assert_eq!(
        seen,
        [
            ("GPU".to_owned(), None, Some(3)),
            (RAM.to_owned(), Some(RAM.to_owned()), Some(4)),
            (format!("{RAM} #2"), Some(RAM.to_owned()), Some(5)),
        ]
    );
    let text = serde_json::to_value(&list).unwrap();
    assert!(text[0].get("controller").is_none(), "{text}");
    assert_eq!(text[2]["controller"], RAM);
}

/// The table the editor writes when "… #2" (the second stick, 5 LEDs) is dragged onto the canvas
/// first: `name = "… #2"`, `match = "G.Skill Trident Z Neo"`. It binds the first free stick in
/// the server's order, the one with 4 LEDs; the stick with 5 LEDs stays added automatically,
/// now listed as plain "G.Skill Trident Z Neo".
#[test]
fn bug_the_device_made_from_the_second_stick_drives_the_second_stick() {
    let server = MockOpenRgb::start(
        vec![TestController::new(RAM, &[("Stick", 4)]), TestController::new(RAM, &[("Stick", 5)])],
        Some(4),
    );
    let second = format!("{RAM} #2");
    let mut m = manager(&cfg(
        server.port(),
        json!([{ "name": second, "backend": "openrgb", "match": RAM, "position": [0.0, 1200.0], "size": [100.0, 20.0] }]),
    ));
    wait_for("two entries", T, || {
        m.render(&gradient, 1.0);
        (m.devices().len() == 2 && m.devices().iter().all(|d| d.state == ConnectionState::Connected)).then_some(())
    });
    let seen: Vec<(String, Option<String>, Option<u32>)> =
        m.devices().iter().map(|d| (d.name.clone(), d.controller.clone(), d.led_count)).collect();
    println!("{seen:?}");
    let placed = status(&m, &second);
    assert_eq!(placed.led_count, Some(5), "the device made from \"… #2\" drives the first stick (4 LEDs) instead");
}

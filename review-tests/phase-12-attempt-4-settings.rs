//! Review phase 12, attempt 4 (`docs/reviews/phase-12-attempt-4.md`), settings part: "Found by
//! OpenRGB" follows the shared rule of `tessera_config::openrgb` (`7fade73`, P12v3-N2) for the
//! owner's PC (two G.Skill Trident Z Neo sticks, RTX 2070 SUPER): a blank `match`, a device of the
//! earlier layout (plain `match`) and a pending "… #2". Public API only, no named pipe. To run:
//!
//! ```text
//! cp review-tests/phase-12-attempt-4-settings.rs crates/settings/tests/review_p12a4.rs
//! cargo +1.97.0 test -p tessera-settings --test review_p12a4 -- --nocapture
//! rm crates/settings/tests/review_p12a4.rs
//! ```

#![allow(clippy::unwrap_used)]

use tessera_config::fx::RgbBackend;
use tessera_settings::device_layout::{LiveData, LiveDevice, found_controllers, items};
use toml::Value;

const RAM: &str = "G.Skill Trident Z Neo";
const GPU: &str = "Gigabyte RTX 2070 SUPER";

fn live(name: &str, controller: Option<&str>) -> LiveDevice {
    LiveDevice {
        name: name.into(),
        backend: RgbBackend::Openrgb,
        state: "connected".into(),
        led_count: Some(8),
        geometry: None,
        error: None,
        controller: controller.map(str::to_owned),
    }
}

fn device(name: &str, matcher: Option<&str>) -> Value {
    let mut text = format!("name = {name:?}\nbackend = \"openrgb\"\n");
    if let Some(m) = matcher {
        text.push_str(&format!("match = {m:?}\n"));
    }
    Value::Table(toml::from_str(&text).unwrap())
}

/// What the list offers for a pending device (not applied by the FX service yet), with the
/// sticks and the graphics card added automatically as `tessera-rgb` names them.
fn offered(pending: Value) -> Vec<String> {
    let data = LiveData {
        devices: vec![live(RAM, Some(RAM)), live(GPU, Some(GPU)), live(&format!("{RAM} #2"), Some(RAM))],
        ..LiveData::default()
    };
    found_controllers(&data, &items(&[pending])).iter().map(|d| d.name.clone()).collect()
}

/// The pending device takes the stick `tessera-rgb` would bind (see
/// `review-tests/phase-12-attempt-4-rgb.rs`): the list offers the others.
#[test]
fn ok_found_by_openrgb_follows_the_shared_rule() {
    let copy = format!("{RAM} #2");
    // A blank match means the name: "… #2" takes the second stick.
    assert_eq!(offered(device(&copy, Some("  "))), [RAM, GPU]);
    // The current layout's device for "… #2".
    assert_eq!(offered(device(&copy, Some(&copy))), [RAM, GPU]);
    // The earlier layout's device ("… #2" with a plain match) takes the first free stick.
    assert_eq!(offered(device(&copy, Some(RAM))), [GPU, copy.as_str()]);
    // Without a match: the name.
    assert_eq!(offered(device(RAM, None)), [GPU, copy.as_str()]);
}

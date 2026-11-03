//! Review phase 12, attempt 4 (`docs/reviews/phase-12-attempt-4.md`), rgb part: the shared rule
//! for identical OpenRGB controllers (`tessera_config::openrgb`, `7fade73`, P12v3-N2), the warning
//! for devices of the earlier device layout (P12v3-N1) on the owner's PC (two G.Skill Trident Z Neo
//! sticks and the RTX 2070 SUPER over OpenRGB), and the new meaning of a blank `match`.
//!
//! Pure: `spec::plan`, `openrgb::derive` and `tessera_config::validate`; no thread, no socket, no
//! device. To run:
//!
//! ```text
//! cp review-tests/phase-12-attempt-4-rgb.rs crates/rgb/src/tests/review_p12a4.rs
//! echo 'mod review_p12a4;' >> crates/rgb/src/tests/mod.rs
//! cargo +1.97.0 test -p tessera-rgb review_p12a4 -- --nocapture
//! rm crates/rgb/src/tests/review_p12a4.rs; git checkout crates/rgb/src/tests/mod.rs
//! ```

#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::support::*;
use crate::ConnectionState;
use crate::openrgb::Controller;
use crate::openrgb::protocol::testing::TestController;
use crate::spec::{DeviceSpec, Settings, WorkerKey};
use crate::worker::{Discovered, Link, Sink, StatusKey};

const RAM: &str = "G.Skill Trident Z Neo";
const GPU: &str = "Gigabyte RTX 2070 SUPER";

fn controller(name: &str, leds: u32) -> Controller {
    let t = TestController::new(name, &[("Z", leds)]);
    Controller::new(crate::openrgb::protocol::parse_controller_data(&t.encode(3), 3).unwrap())
}

fn rgb_json(devices: &[Value]) -> Value {
    json!({ "enabled": true, "openrgb": { "host": "192.0.2.1", "port": 6742, "auto_add": true }, "devices": devices })
}

fn specs(devices: &[Value]) -> Vec<DeviceSpec> {
    let plan = crate::spec::plan(&config(rgb_json(devices)));
    plan.workers.into_iter().find(|w| matches!(w.key, WorkerKey::OpenRgb { .. })).map(|w| w.specs).unwrap_or_default()
}

/// `(name, controller index, auto-added)` of every target and the errors.
fn derive(devices: &[Value], cs: &[Controller]) -> (Vec<(String, usize, bool)>, Vec<String>) {
    let settings = Settings { auto_add: true, ..Settings::default() };
    let link = Link { state: ConnectionState::Connected, error: None };
    let d = crate::openrgb::derive("h:1", &specs(devices), &settings, &link, &Discovered::OpenRgb(cs.to_vec().into()));
    let auto: Vec<String> =
        d.statuses.iter().filter(|e| matches!(e.key, StatusKey::Auto(_))).map(|e| e.status.name.clone()).collect();
    let targets = d
        .targets
        .iter()
        .map(|t| match t.sink {
            Sink::OpenRgb { controller, .. } => (t.name.clone(), controller, auto.contains(&t.name)),
            _ => unreachable!(),
        })
        .collect();
    (targets, d.statuses.iter().filter_map(|e| e.status.error.clone()).collect())
}

/// The warnings `tesserac check` shows for the `[rgb]` devices.
fn warnings(devices: &[Value]) -> Vec<String> {
    let cfg = tessera_config::Config { rgb: config(rgb_json(devices)), ..tessera_config::Config::default() };
    tessera_config::validate(&cfg)
        .into_iter()
        .filter(|d| d.severity == tessera_config::Severity::Warning && d.path.contains("match"))
        .map(|d| d.to_string())
        .collect()
}

/// The owner's PC (sticks at SMBus addresses in server order, graphics card between them):
/// the earlier layout's device for "… #2" (plain `match`) drives the first stick and is warned
/// about; with the `match` the warning proposes it drives the second one and the warning is gone.
#[test]
fn ok_owner_old_layout_is_warned_and_the_proposed_fix_binds_the_second_stick() {
    let cs = [controller(RAM, 4), controller(GPU, 9), controller(RAM, 5)];
    let old = [json!({ "name": format!("{RAM} #2"), "backend": "openrgb", "match": RAM })];
    let (targets, errors) = derive(&old, &cs);
    assert!(errors.is_empty(), "{errors:?}");
    // The configured device and the free second stick both carry the name "… #2" (P12v3-N1).
    let copy = format!("{RAM} #2");
    let named: Vec<usize> = targets.iter().filter(|t| t.0 == copy).map(|t| t.1).collect();
    assert_eq!(named, [0, 2], "the old device drives the first stick: {targets:?}");
    let w = warnings(&old);
    eprintln!("{w:?}");
    assert_eq!(w.len(), 1, "{w:?}");
    let proposal = format!("{RAM} #2");
    assert!(w[0].contains(&format!("set match = \"{proposal}\"")), "{w:?}");
    let fixed = [json!({ "name": format!("{RAM} #2"), "backend": "openrgb", "match": proposal })];
    let (targets, errors) = derive(&fixed, &cs);
    assert!(errors.is_empty(), "{errors:?}");
    let named: Vec<usize> = targets.iter().filter(|t| t.0 == copy).map(|t| t.1).collect();
    assert_eq!(named, [2], "{targets:?}");
    assert!(warnings(&fixed).is_empty());
    // The free first stick and the graphics card are still added automatically under their names.
    let auto: Vec<&str> = targets.iter().filter(|t| t.2).map(|t| t.0.as_str()).collect();
    assert_eq!(auto, [RAM, GPU]);
}

/// A blank `match` means the device name (it meant "any controller" before `7fade73`): a device
/// "G.Skill Trident Z Neo #2" with `match = ""` drives the second stick.
#[test]
fn ok_a_blank_match_means_the_name() {
    let cs = [controller(GPU, 9), controller(RAM, 4), controller(RAM, 5)];
    let devices = [json!({ "name": format!("{RAM} #2"), "backend": "openrgb", "match": "  " })];
    let (targets, errors) = derive(&devices, &cs);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(targets.iter().find(|t| !t.2).unwrap().1, 2, "{targets:?}");
    let unrelated = [json!({ "name": "Desk", "backend": "openrgb", "match": "" })];
    let (targets, errors) = derive(&unrelated, &cs);
    eprintln!("blank match for 'Desk': {targets:?} {errors:?}");
    assert!(targets.iter().all(|t| t.2), "'Desk' with a blank match binds no controller now: {targets:?}");
    assert_eq!(errors.len(), 1, "{errors:?}");
}

/// The warning also fires for a hand-written device that splits one controller into zones and
/// numbers them "… #2": following its proposal breaks that device (there is only one controller of
/// that name). Pinned: a false positive of the new warning (P12v4-N1).
#[test]
fn obs_the_warning_for_a_zone_split_misleads() {
    let strip = TestController::new("Desk Strip", &[("Left", 10), ("Right", 10)]);
    let cs = [Controller::new(crate::openrgb::protocol::parse_controller_data(&strip.encode(3), 3).unwrap())];
    let devices = [
        json!({ "name": "Desk Strip #1", "backend": "openrgb", "match": "Desk Strip", "zone": "Left" }),
        json!({ "name": "Desk Strip #2", "backend": "openrgb", "match": "Desk Strip", "zone": "Right" }),
    ];
    let (targets, errors) = derive(&devices, &cs);
    assert!(errors.is_empty(), "the zone split works: {errors:?}");
    assert_eq!(targets.len(), 2, "{targets:?}");
    let w = warnings(&devices);
    eprintln!("zone split: {w:?}");
    assert_eq!(w.len(), 1, "{w:?}");
    // Following the proposal: the device asks for a second "Desk Strip" that does not exist.
    let followed = [
        devices[0].clone(),
        json!({ "name": "Desk Strip #2", "backend": "openrgb", "match": "Desk Strip #2", "zone": "Right" }),
    ];
    let (_, errors) = derive(&followed, &cs);
    eprintln!("after following the warning: {errors:?}");
    assert!(errors.iter().any(|e| e.contains("asks for controller #2")), "{errors:?}");
}

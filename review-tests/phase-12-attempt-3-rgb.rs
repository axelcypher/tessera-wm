//! Review phase 12, attempt 3 (`docs/reviews/phase-12-attempt-3.md`), rgb part: the binding of
//! identical OpenRGB controllers by "Name #k" (`90ab258`, P12v2-N2), checked with the rule the
//! settings app's device layout follows when a found controller is dropped (`new_device`: the
//! listed name, made unique with " 2", " 3" …; `match` = the listed name when it carries a copy
//! number or the device name differs).
//!
//! Pure: `spec::plan` and `openrgb::derive`, no thread, no socket, no device. To run:
//!
//! ```text
//! cp review-tests/phase-12-attempt-3-rgb.rs crates/rgb/src/tests/review_p12a3.rs
//! echo 'mod review_p12a3;' >> crates/rgb/src/tests/mod.rs
//! cargo +1.97.0 test -p tessera-rgb review_p12a3 -- --nocapture
//! rm crates/rgb/src/tests/review_p12a3.rs; git checkout crates/rgb/src/tests/mod.rs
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

fn controller(name: &str, leds: u32) -> Controller {
    let t = TestController::new(name, &[("Z", leds)]);
    Controller::new(crate::openrgb::protocol::parse_controller_data(&t.encode(3), 3).unwrap())
}

/// The specs of the configured OpenRGB devices, as the manager plans them.
fn specs(devices: &[Value]) -> Vec<DeviceSpec> {
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "192.0.2.1", "port": 6742, "auto_add": true },
        "devices": devices
    }));
    let plan = crate::spec::plan(&cfg);
    plan.workers.into_iter().find(|w| matches!(w.key, WorkerKey::OpenRgb { .. })).map(|w| w.specs).unwrap_or_default()
}

/// `(name, controller index, auto-added)` of every target, and the errors of the statuses.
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
    let errors = d.statuses.iter().filter_map(|e| e.status.error.clone()).collect();
    (targets, errors)
}

/// What the device layout writes when the found entry `listed` is dropped (`new_device`).
fn dropped(listed: &str, devices: &[Value]) -> Value {
    let taken = |n: &str| devices.iter().any(|d| d["name"] == n);
    let name =
        if taken(listed) { (2..).map(|k| format!("{listed} {k}")).find(|n| !taken(n)).unwrap() } else { listed.into() };
    let copy = listed.rsplit_once(" #").is_some_and(|(b, n)| !b.is_empty() && n.bytes().all(|c| c.is_ascii_digit()));
    let mut d = json!({ "name": name, "backend": "openrgb" });
    if name != listed || copy {
        d["match"] = json!(listed);
    }
    d
}

fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for (i, &first) in items.iter().enumerate() {
        let mut rest = items.to_vec();
        rest.remove(i);
        for mut p in permutations(&rest) {
            p.insert(0, first);
            out.push(p);
        }
    }
    out
}

/// Three identical sticks with a graphics card between them in the server's order, every order of
/// dropping them, starting from no device or from a device the reviewed editor wrote (`name = "…
/// 2"`, plain `match`, bound to the first free stick). After every drop each configured device
/// drives the stick it was made from, the earlier ones keep theirs, and the entries still offered
/// keep the names they had (the numbers follow the place among all sticks).
#[test]
fn ok_dropping_identical_controllers_in_any_order_binds_each_its_own() {
    let cs = [controller(RAM, 4), controller("Gigabyte RTX 2070 SUPER", 9), controller(RAM, 5), controller(RAM, 6)];
    let sticks = [0usize, 2, 3];
    let old = json!({ "name": format!("{RAM} 2"), "backend": "openrgb", "match": RAM });
    for start in [Vec::new(), vec![old]] {
        let (initial, errors) = derive(&start, &cs);
        assert!(errors.is_empty(), "{errors:?}");
        let listed: Vec<(String, usize)> = initial.iter().filter(|t| t.2).map(|t| (t.0.clone(), t.1)).collect();
        let free: Vec<usize> = sticks.iter().copied().filter(|s| listed.iter().any(|l| l.1 == *s)).collect();
        for order in permutations(&free) {
            let mut devices = start.clone();
            // device name -> the stick it was made from
            let mut made: Vec<(String, usize)> = initial.iter().filter(|t| !t.2).map(|t| (t.0.clone(), t.1)).collect();
            for &stick in &order {
                let (now, errors) = derive(&devices, &cs);
                assert!(errors.is_empty(), "{errors:?}");
                let entry = now.iter().find(|t| t.2 && t.1 == stick).unwrap().0.clone();
                // The entries still offered keep their names.
                let before = listed.iter().find(|l| l.1 == stick).unwrap();
                assert_eq!(entry, before.0, "order {order:?}, start {start:?}: the entry of stick {stick} was renamed");
                let device = dropped(&entry, &devices);
                made.push((device["name"].as_str().unwrap().to_owned(), stick));
                devices.push(device);
                let (after, errors) = derive(&devices, &cs);
                assert!(errors.is_empty(), "{errors:?}");
                for (name, stick) in &made {
                    let bound = after.iter().find(|t| !t.2 && &t.0 == name).map(|t| t.1);
                    assert_eq!(bound, Some(*stick), "order {order:?}, start {start:?}, devices {devices:?}: {name}");
                }
            }
        }
    }
}

/// A device for the second stick made while OpenRGB lists only one stick (the other not detected,
/// e.g. after a rescan): it fails with a clear message instead of taking the first stick, and the
/// first stick stays added automatically under its plain name.
#[test]
fn ok_a_missing_stick_is_reported_and_not_replaced() {
    let devices = [json!({ "name": format!("{RAM} #2"), "backend": "openrgb", "match": format!("{RAM} #2") })];
    let (targets, errors) = derive(&devices, &[controller(RAM, 4)]);
    assert_eq!(targets, [(RAM.to_owned(), 0, true)]);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("asks for controller #2") && errors[0].contains("has 1"), "{errors:?}");
}

/// Names compared without regard to case on both sides ("Name #k" and the numbering).
#[test]
fn ok_copy_numbers_ignore_case() {
    let cs = [controller(RAM, 4), controller(&RAM.to_uppercase(), 5)];
    let (targets, _) = derive(&[], &cs);
    let names: Vec<&str> = targets.iter().map(|t| t.0.as_str()).collect();
    assert_eq!(names, [RAM.to_owned(), format!("{} #2", RAM.to_uppercase())]);
    let (targets, errors) = derive(&[dropped(&format!("{} #2", RAM.to_uppercase()), &[])], &cs);
    assert!(errors.is_empty());
    assert_eq!(targets[0].1, 1);
}

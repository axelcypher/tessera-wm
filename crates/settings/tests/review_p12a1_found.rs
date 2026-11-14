//! Review phase 12, attempt 1 (`docs/reviews/phase-12-attempt-1.md`): the tests of finding P12-M1
//! (the list "Found by OpenRGB" of the device layout editor), taken over from
//! `review-tests/phase-12-attempt-1-settings.rs`. They failed on the reviewed commit and pass
//! since the fix.
//!
//! Changed against the original: the FX service now tells which entries it added automatically
//! (`controller`, the controller's name), so the live entries of the tests carry it as
//! `tessera-rgb` reports them; configured devices have none. Since P12v2-N2 (review of phase 12,
//! attempt 2), "Name #k" binds the k-th controller called "Name": `binds` knows that rule, and
//! the device made from "… #2" no longer leaves "… #2" offered (the last assertion said so).

#![allow(clippy::unwrap_used)]

use tessera_config::desktop_space::DesktopRect;
use tessera_config::fx::RgbBackend;
use tessera_settings::device_layout::{LiveData, LiveDevice, found_controllers, items, new_device};
use toml::{Table, Value};

fn table(text: &str) -> Table {
    toml::from_str(text).unwrap()
}

/// A configured device as the FX service lists it.
fn live(name: &str) -> LiveDevice {
    LiveDevice {
        name: name.into(),
        backend: RgbBackend::Openrgb,
        state: "connected".into(),
        led_count: Some(10),
        geometry: None,
        error: None,
        controller: None,
        problem: None,
        activity: tessera_rgb::Activity::default(),
    }
}

/// A controller the FX service added automatically, listed as `name`.
fn auto(name: &str, controller: &str) -> LiveDevice {
    LiveDevice { controller: Some(controller.into()), ..live(name) }
}

/// The controller name a device binds to, by the rule of `tessera-rgb` (`openrgb/mod.rs`,
/// `bind`): the first controller whose lower-case name contains `match` (default: `name`),
/// trimmed and lower-cased (`spec.rs`); if none does, a `match` "Name #k" picks a controller
/// called "Name" (the k-th, P12v2-N2).
fn binds(device: &Table, controller: &str) -> bool {
    let name = device["name"].as_str().unwrap();
    let matcher = device.get("match").and_then(Value::as_str).unwrap_or(name).trim().to_lowercase();
    let lower = controller.to_lowercase();
    lower.contains(&matcher)
        || matcher.rsplit_once(" #").is_some_and(|(base, k)| base == lower && k.parse::<usize>().is_ok())
}

/// The documented way to configure OpenRGB devices (`docs/rgb.md`: `name = "Keyboard"`, `match =
/// "huntsman"`; `name = "Front fans"`, `match = "motherboard"`, `zone = …`). The FX service lists
/// a configured device under its own name; it must not be offered again as "Found by OpenRGB and
/// added automatically" (dropping it would add a copy that matches its *name*, which no
/// controller contains).
#[test]
fn a_configured_openrgb_device_is_not_offered_as_found() {
    let configured = items(&[
        Value::Table(table("name = \"Keyboard\"\nbackend = \"openrgb\"\nmatch = \"huntsman\"\n")),
        Value::Table(table(
            "name = \"Front fans\"\nbackend = \"openrgb\"\nmatch = \"motherboard\"\nzone = \"ARGB Header 1\"\n",
        )),
    ]);
    let live_data = LiveData { devices: vec![live("Keyboard"), live("Front fans")], ..LiveData::default() };
    let found: Vec<&str> = found_controllers(&live_data, &configured).iter().map(|d| d.name.as_str()).collect();
    let copy = new_device("Keyboard", RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &configured);
    assert!(!binds(&copy, "Razer Huntsman Elite"), "the copy would bind nothing anyway");
    assert!(found.is_empty(), "configured devices are offered as found controllers: {found:?}");
}

/// Two identical RAM sticks that no device of the file uses yet: `tessera-rgb` adds them as
/// "G.Skill Trident Z Neo" and "G.Skill Trident Z Neo #2". Both are offered, and dropping
/// either gives a device that binds such a stick.
#[test]
fn identical_controllers_found_by_openrgb_get_a_match_that_binds() {
    const RAM: &str = "G.Skill Trident Z Neo";
    let live_data = LiveData { devices: vec![auto(RAM, RAM), auto(&format!("{RAM} #2"), RAM)], ..LiveData::default() };
    let found: Vec<String> = found_controllers(&live_data, &[]).iter().map(|d| d.name.clone()).collect();
    assert_eq!(found, [RAM.to_owned(), format!("{RAM} #2")], "both sticks are offered");
    let rect = DesktopRect::new(0.0, 0.0, 10.0, 10.0);
    for name in &found {
        let device = new_device(name, RgbBackend::Openrgb, &rect, &[]);
        assert!(binds(&device, RAM), "dropping {name:?} gives {device:?}, which binds no controller named {RAM:?}");
    }
    // Once one is dropped (not applied by the FX service yet), only the other one is offered: the
    // device made from "… #2" takes the second stick (P12v2-N2; before, it took the first free
    // one and "… #2" was offered again).
    let placed = items(&[Value::Table(new_device(&found[1], RgbBackend::Openrgb, &rect, &[]))]);
    let left: Vec<&str> = found_controllers(&live_data, &placed).iter().map(|d| d.name.as_str()).collect();
    assert_eq!(left, [RAM], "the placed device takes its own stick");
    let placed = items(&[Value::Table(new_device(&found[0], RgbBackend::Openrgb, &rect, &[]))]);
    let left: Vec<&str> = found_controllers(&live_data, &placed).iter().map(|d| d.name.as_str()).collect();
    assert_eq!(left, [format!("{RAM} #2")]);
}

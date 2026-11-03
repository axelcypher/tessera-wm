//! Review phase 12, attempt 1 (`docs/reviews/phase-12-attempt-1.md`), part B: the logic of the
//! device layout editor (`tessera_settings::device_layout`) and its undo steps (reviewed commit
//! `cab45d8`).
//!
//! How to run: copy this file temporarily to `crates/settings/tests/review_p12a1.rs` and run
//! `cargo test -p tessera-settings --test review_p12a1`. It only uses the public API and opens no
//! named pipe (no `Fetched::fetch`, no IPC).
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests fail on the reviewed commit and
//! document a finding. The UI sequences (drag, arrow keys) are modelled with the calls
//! `crates/settings/src/ui/device_layout.rs` makes: `Ctx::set` = `Document::set`, `end_edit` where
//! the UI calls it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::sync::Arc;

use tessera_config::desktop_space::DesktopRect;
use tessera_config::fx::RgbBackend;
use tessera_config::rgb_layout::{self, AutoGeometry};
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::device_layout::{
    self as layout, CanvasImage, Item, LiveData, LiveDevice, found_controllers, items, led_points, new_device,
    placed_table,
};
use tessera_settings::document::Document;
use tessera_settings::keypath::KeyPath;
use tessera_settings::schema::Schema;
use tessera_settings::storage::{DiskState, Fingerprint};
use toml::{Table, Value};

fn doc(text: &str) -> Document {
    let disk = DiskState {
        path: "tessera.toml".into(),
        text: text.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    };
    Document::open(disk, Arc::new(Schema::new(adapter::schema_json())), Arc::new(Layers::builtin_only()))
}

fn disk(text: &str) -> DiskState {
    DiskState { path: "tessera.toml".into(), text: text.to_owned(), bom: false, fingerprint: Fingerprint::of(text.as_bytes()) }
}

fn table(text: &str) -> Table {
    toml::from_str(text).unwrap()
}

fn live(name: &str) -> LiveDevice {
    LiveDevice {
        name: name.into(),
        backend: RgbBackend::Openrgb,
        state: "connected".into(),
        led_count: Some(10),
        geometry: None,
        error: None,
    }
}

/// The controller name a device binds to, by the rule of `tessera-rgb` (`openrgb/mod.rs`,
/// `bind`): the first controller whose lower-case name contains `match` (default: `name`),
/// trimmed and lower-cased (`spec.rs:64`).
fn binds(device: &Table, controller: &str) -> bool {
    let name = device["name"].as_str().unwrap();
    let matcher = device.get("match").and_then(Value::as_str).unwrap_or(name).trim().to_lowercase();
    controller.to_lowercase().contains(&matcher)
}

/// The documented way to configure OpenRGB devices (`docs/rgb.md`: `name = "Keyboard"`, `match =
/// "huntsman"`; `name = "Front fans"`, `match = "motherboard"`, `zone = …`). The FX service lists
/// a configured device under its own name, so the device layout offers it again as "Found by
/// OpenRGB and added automatically"; dropping it adds a copy that matches its *name*, which no
/// controller contains.
#[test]
fn bug_a_configured_openrgb_device_is_not_offered_as_found() {
    let configured = items(&[
        Value::Table(table("name = \"Keyboard\"\nbackend = \"openrgb\"\nmatch = \"huntsman\"\n")),
        Value::Table(table(
            "name = \"Front fans\"\nbackend = \"openrgb\"\nmatch = \"motherboard\"\nzone = \"ARGB Header 1\"\n",
        )),
    ]);
    // What `list-devices` / `rgb-preview` report: the two configured devices (bound to "Razer
    // Huntsman Elite" and to a zone of "ASUS ROG STRIX motherboard"), nothing added automatically
    // (a controller with a claimed zone is not added, `openrgb/mod.rs:281-283`).
    let live_data = LiveData { devices: vec![live("Keyboard"), live("Front fans")], ..LiveData::default() };
    let found: Vec<&str> = found_controllers(&live_data, &configured).iter().map(|d| d.name.as_str()).collect();
    // Dropping such an entry gives a device that binds nothing.
    let copy = new_device("Keyboard", RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &configured);
    println!("offered: {found:?}; a dropped copy: {copy:?}");
    assert!(!binds(&copy, "Razer Huntsman Elite"), "the copy would bind nothing anyway");
    assert!(found.is_empty(), "configured devices are offered as found controllers: {found:?}");
}

/// Two identical RAM sticks that no device of the file uses yet: `tessera-rgb` adds them as
/// "G.Skill Trident Z Neo" and "G.Skill Trident Z Neo #2" (`openrgb/mod.rs:288-290`). Both are
/// offered; dropping the second one gives a device named "… #2" without `match`, which no
/// controller name contains ("no controller matches"). The editor's own test assumes both have
/// the same name (`device_layout.rs:921`).
#[test]
fn bug_identical_controllers_found_by_openrgb_get_a_match_that_binds() {
    const RAM: &str = "G.Skill Trident Z Neo";
    let live_data = LiveData { devices: vec![live(RAM), live(&format!("{RAM} #2"))], ..LiveData::default() };
    let found: Vec<String> = found_controllers(&live_data, &[]).iter().map(|d| d.name.clone()).collect();
    assert_eq!(found, [RAM.to_owned(), format!("{RAM} #2")], "both sticks are offered");
    let rect = DesktopRect::new(0.0, 0.0, 10.0, 10.0);
    for name in &found {
        let device = new_device(name, RgbBackend::Openrgb, &rect, &[]);
        assert!(binds(&device, RAM), "dropping {name:?} gives {device:?}, which binds no controller named {RAM:?}");
    }
}

/// `docs/settings.md`: "Every drag, every Place and every value is one undo step (… a series of
/// arrow-key moves is one step as well)". Arrow keys call `Ctx::set` on `rgb.devices[i]` without
/// `end_edit` (`ui/device_layout.rs:614-621`), a drag sets the same path (`:516`), so a drag
/// right after nudging joins the nudges' undo step: one Undo takes back both.
#[test]
fn bug_nudging_then_dragging_is_two_undo_steps() {
    let text = "[[rgb.devices]]\nname = \"Mouse\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n";
    let mut d = doc(text);
    let list = KeyPath::parse("rgb.devices");
    let path = list.index(0);
    let item = items(&d.own_items(&list)).remove(0);
    let legacy = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
    let start = item.rect(&legacy);
    // Two arrow-key presses (one step).
    for dx in [1.0, 2.0] {
        let r = DesktopRect::new(start.x + dx, start.y, start.width, start.height);
        d.set(&path, Value::Table(placed_table(&item.table, &r, 0.0))).unwrap();
    }
    let after_nudges = d.render().unwrap();
    assert!(after_nudges.contains("position = [2702, 1500]"), "{after_nudges}");
    // Then a drag of the same device (pointer moves, release = end_edit).
    let item = items(&d.own_items(&list)).remove(0);
    let grabbed = item.rect(&legacy);
    for step in 1..=5 {
        let r = DesktopRect::new(grabbed.x, grabbed.y + 40.0 * step as f32, grabbed.width, grabbed.height);
        d.set(&path, Value::Table(placed_table(&item.table, &r, 0.0))).unwrap();
    }
    d.end_edit();
    assert!(d.render().unwrap().contains("position = [2702, 1700]"));
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), after_nudges, "Undo should take back only the drag");
}

/// A drag keeps the index and the table of the device it started on (`Drag::Move { index, table }`,
/// `ui/device_layout.rs:47`) and writes `rgb.devices[index]` on every pointer move. When the
/// document is clean during the drag (the device is back where it started) another program's
/// change is reloaded automatically (`ui/mod.rs:495-507`); the next pointer move then writes the
/// stale table at the old index: here it replaces another device.
#[test]
fn bug_a_drag_across_an_automatic_reload_replaces_another_device() {
    let text = "[[rgb.devices]]\nname = \"Strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nposition = [0, 1200]\nsize = [1000, 20]\n\n\
                [[rgb.devices]]\nname = \"Mouse\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n";
    let mut d = doc(text);
    let list = KeyPath::parse("rgb.devices");
    let legacy = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
    // Drag the mouse (index 1) away and back to where it was: nothing to save.
    let mouse = items(&d.own_items(&list)).remove(1);
    let start = mouse.rect(&legacy);
    let moved = DesktopRect::new(start.x + 100.0, start.y, start.width, start.height);
    d.set(&list.index(1), Value::Table(placed_table(&mouse.table, &moved, 0.0))).unwrap();
    d.set(&list.index(1), Value::Table(placed_table(&mouse.table, &start, 0.0))).unwrap();
    assert!(!d.is_dirty(), "back at the start the document is clean");
    // Another program inserts a device at the top; the settings reload it automatically.
    let theirs = format!("[[rgb.devices]]\nname = \"Lamp\"\nbackend = \"wled\"\nhost = \"10.0.0.9\"\n\n{text}");
    d.reload(disk(&theirs));
    // The drag goes on with its index and table.
    let further = DesktopRect::new(start.x + 200.0, start.y, start.width, start.height);
    d.set(&list.index(1), Value::Table(placed_table(&mouse.table, &further, 0.0))).unwrap();
    d.end_edit();
    let names: Vec<String> = items(&d.own_items(&list)).iter().map(|i| i.device.name.clone()).collect();
    assert_eq!(names, ["Lamp", "Strip", "Mouse"], "the drag replaced another device");
}

/// "Place" puts a device with canvas coordinates on the desktop "where it samples now": the LEDs
/// keep their desktop positions for lines, rings, matrices and key layouts, also turned.
#[test]
fn ok_place_keeps_the_leds_where_they_sample() {
    let legacy = DesktopRect::new(-1920.0, 300.0, 1920.0, 1080.0);
    let keys = AutoGeometry::points(&[[0.0, 0.0], [19.0, 0.0], [19.0, 6.0], [3.0, 5.5], [9.0, 3.0]]);
    for (layout, geometry, rotation) in [
        ("horizontal", AutoGeometry::Line, 0.0),
        ("horizontal", AutoGeometry::Line, 33.0),
        ("ring", AutoGeometry::Line, 90.0),
        ("auto", keys.clone(), -12.5),
        ("auto", AutoGeometry::grid(6, 21), 180.0),
    ] {
        let t = table(&format!(
            "name = \"d\"\nbackend = \"qmk\"\nx = 0.1\ny = 0.55\nwidth = 0.7\nheight = 0.3\nlayout = \"{layout}\"\nrotation = {rotation}\n"
        ));
        let item = Item::new(0, &Value::Table(t)).unwrap();
        let live_device = LiveDevice {
            name: "d".into(),
            backend: RgbBackend::Qmk,
            state: "connected".into(),
            led_count: Some(30),
            geometry: Some(geometry.clone()),
            error: None,
        };
        let before = led_points(&item, Some(&live_device), &legacy);
        let placed = placed_table(&item.table, &item.rect(&legacy), item.rotation());
        let after = led_points(&Item::new(0, &Value::Table(placed)).unwrap(), Some(&live_device), &legacy);
        for (a, b) in before.iter().zip(&after) {
            // Whole pixels are written: up to half a pixel per coordinate.
            assert!((a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0, "{layout} {rotation}: {a:?} vs {b:?}");
        }
    }
}

/// The answer of `rgb-preview` is untrusted input: odd shapes are refused or ignored, never a
/// panic, and the colour lookup stays inside the image.
#[test]
fn ok_live_data_tolerates_odd_answers() {
    let odd = serde_json::json!({
        "monitors": [{ "index": 0, "rect": [0, 0, 1920, 1080] },
                     { "index": -1, "rect": [0, 0, 1, 1] },
                     { "index": 2, "rect": [9_999_999_999i64, 0, 1, 1] }],
        "frame": { "area": { "x": 0.0, "y": 0.0, "width": 1e39, "height": 0.0 }, "legacy": { "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }, "visible": [] },
        "image": { "width": 1_000_000, "height": 1_000_000, "rgb": "ff" },
        "devices": [{ "name": "x", "backend": "wled", "led_count": u64::MAX, "geometry": { "zones": [{ "leds": 3, "matrix": { "width": 2, "height": 2, "map": [0] } }] } }]
    });
    let live_data = LiveData::from_json(&odd).unwrap();
    assert_eq!(live_data.monitors.len(), 1);
    assert!(live_data.image.is_none(), "the size does not match the pixels");
    assert_eq!(live_data.devices[0].geometry, None, "an inconsistent matrix is refused");
    let item = Item::new(0, &Value::Table(table("name = \"x\"\nbackend = \"wled\"\nposition = [0, 0]\nsize = [10, 10]\n"))).unwrap();
    assert!(led_points(&item, live_data.device("x", RgbBackend::Wled), &DesktopRect::new(0.0, 0.0, 1.0, 1.0)).len() <= 10_000);
    // A tiny image and positions far outside.
    let image = CanvasImage::from_hex(1, 1, "102030").unwrap();
    for u in [[-5.0, 7.0], [f32::NAN, 0.5], [f32::INFINITY, -f32::INFINITY]] {
        assert_eq!(image.sample(u), [16, 32, 48]);
    }
    let with_frame = LiveData {
        image: Some(image),
        frame: serde_json::from_value(odd["frame"].clone()).ok(),
        ..LiveData::default()
    };
    let _ = with_frame.color_at([1e30, -1e30]);
}

/// The rectangle a dropped device gets: by the nearest monitor's short side, for the backends of
/// the owner's devices.
#[test]
fn ok_default_shapes_for_the_owners_devices() {
    let monitors = layout::order_monitors(vec![
        ("A".into(), "Primary".into(), tessera_core::Rect::new(0, 0, 2560, 1440), true),
        ("B".into(), "Portrait".into(), tessera_core::Rect::new(2560, -560, 1440, 2560), false),
    ]);
    for backend in [
        RgbBackend::Qmk,
        RgbBackend::Roccat,
        RgbBackend::CorsairHydro,
        RgbBackend::HyperxMic,
        RgbBackend::GigabyteFusion2,
        RgbBackend::Wled,
        RgbBackend::Openrgb,
    ] {
        let r = layout::default_rect(backend, None, [1280.0, 1700.0], &monitors);
        let [fw, fh] = rgb_layout::default_size(backend, None);
        assert!((r.width - (fw * 1440.0).round()).abs() < 1.0 && (r.height - (fh * 1440.0).round().max(4.0)).abs() < 1.0, "{backend:?}: {r:?}");
        assert!(r.contains([1280.0, 1700.0]), "centred on the drop point: {backend:?} {r:?}");
    }
}

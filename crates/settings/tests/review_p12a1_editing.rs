//! Regression tests for the editor findings of the review of phase 12, attempt 1
//! (`docs/reviews/phase-12-attempt-1.md`, tests from `review-tests/phase-12-attempt-1-settings.rs`):
//! the logic of the device layout editor (`tessera_settings::device_layout`).
//!
//! * P12-M2: the editor draws the monitors of the FX service's last answer, not an old snapshot
//!   of the window manager.
//! * P12-N1: a drag after arrow-key moves of the same device is an undo step of its own.
//! * P12-N2: a drag across an automatic reload never writes another device.
//!
//! The drags are modelled with the calls `crates/settings/src/ui/device_layout.rs` makes
//! (`DeviceEdit::begin` when the drag starts, `DeviceEdit::write` on every pointer move,
//! `end_edit` when the button is released; arrow keys call `Document::set`). No named pipe is
//! opened (no `Fetched::fetch`, no IPC).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::sync::Arc;

use tessera_config::desktop_space::DesktopRect;
use tessera_config::fx::RgbBackend;
use tessera_config::rgb_layout::{self, AutoGeometry};
use tessera_core::snapshot::MonitorSnapshot;
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::device_layout::{
    self as layout, CanvasImage, DeviceEdit, Fetched, Item, LiveData, LiveDevice, Monitor, editor_monitors, items,
    led_points, placed_table, same_arrangement, snapshot_monitors,
};
use tessera_settings::document::Document;
use tessera_settings::keypath::KeyPath;
use tessera_settings::schema::Schema;
use tessera_settings::storage::{DiskState, Fingerprint};
use toml::{Table, Value};

fn doc(text: &str) -> Document {
    Document::open(disk(text), Arc::new(Schema::new(adapter::schema_json())), Arc::new(Layers::builtin_only()))
}

fn disk(text: &str) -> DiskState {
    DiskState {
        path: "tessera.toml".into(),
        text: text.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    }
}

fn table(text: &str) -> Table {
    toml::from_str(text).unwrap()
}

fn names(d: &Document) -> Vec<String> {
    items(&d.own_items(&KeyPath::parse("rgb.devices"))).iter().map(|i| i.device.name.clone()).collect()
}

fn monitor(index: usize, name: &str, [x, y, w, h]: [i32; 4], primary: bool) -> Monitor {
    // Without an id (the monitors are matched by number and rectangle, as before ids were read).
    Monitor {
        index,
        id: String::new(),
        name: name.into(),
        rect: DesktopRect::from_rect(&tessera_core::Rect::new(x, y, w, h)),
        primary,
    }
}

fn rects(list: &[Monitor]) -> Vec<DesktopRect> {
    list.iter().map(|m| m.rect).collect()
}

/// P12-M2: the monitors drawn come from the FX service's last answer (it follows every change of
/// the arrangement), named like the window manager names them; an old snapshot of the window
/// manager no longer wins.
#[test]
fn the_editor_shows_the_monitors_of_the_last_answer() {
    // The window manager's snapshot from when the settings were opened: the primary monitor
    // (alias "Main") and a portrait monitor on its right.
    let snapshot =
        vec![monitor(0, "Main", [0, 0, 2560, 1440], true), monitor(1, "Portrait", [2560, -560, 1440, 2560], false)];
    // Meanwhile the portrait monitor was moved to the left of the primary one in Windows.
    let moved = vec![
        monitor(0, "DELL U2719D", [0, 0, 2560, 1440], true),
        monitor(1, "LG 27UL850", [-1440, -560, 1440, 2560], false),
    ];
    let answer =
        Fetched { live: Ok(LiveData { monitors: moved.clone(), ..LiveData::default() }), local_monitors: Vec::new() };
    let shown = editor_monitors(&snapshot, Some(&answer));
    assert_eq!(rects(&shown), rects(&moved), "the new arrangement is drawn");
    let named: Vec<&str> = shown.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(named, ["Main", "LG 27UL850"], "an unchanged monitor keeps its alias");
    assert!(shown[0].primary);
    // A monitor plugged out: only the remaining one.
    let one = Fetched {
        live: Ok(LiveData {
            monitors: vec![monitor(0, "DELL U2719D", [0, 0, 2560, 1440], true)],
            ..LiveData::default()
        }),
        local_monitors: Vec::new(),
    };
    assert_eq!(rects(&editor_monitors(&snapshot, Some(&one))), [snapshot[0].rect]);
    // Before the first answer: the snapshot.
    assert_eq!(editor_monitors(&snapshot, None), snapshot);
    assert!(editor_monitors(&[], None).is_empty());
}

/// P12-M2 without the FX service: the monitors the settings app finds itself show whether the
/// window manager's snapshot is out of date.
#[test]
fn without_the_fx_service_an_outdated_snapshot_is_not_drawn() {
    let snapshot =
        vec![monitor(0, "Main", [0, 0, 2560, 1440], true), monitor(1, "Portrait", [2560, -560, 1440, 2560], false)];
    let found =
        |list: Vec<Monitor>| Fetched { live: Err("the FX service is not running".into()), local_monitors: list };
    // The same arrangement (found in another order): the window manager's order and names.
    let same = found(vec![
        monitor(0, "LG 27UL850", [2560, -560, 1440, 2560], false),
        monitor(1, "DELL U2719D", [0, 0, 2560, 1440], true),
    ]);
    assert!(same_arrangement(&snapshot, &same.local_monitors));
    assert_eq!(editor_monitors(&snapshot, Some(&same)), snapshot);
    // Another arrangement: what Windows reports now.
    let other = found(vec![
        monitor(0, "LG 27UL850", [-1440, -560, 1440, 2560], false),
        monitor(1, "DELL U2719D", [0, 0, 2560, 1440], true),
    ]);
    assert!(!same_arrangement(&snapshot, &other.local_monitors));
    assert_eq!(editor_monitors(&snapshot, Some(&other)), other.local_monitors);
    // No snapshot (the window manager does not run either).
    assert_eq!(editor_monitors(&[], Some(&other)), other.local_monitors);
    // An answer without monitors does not hide the snapshot.
    let empty = Fetched { live: Ok(LiveData::default()), local_monitors: Vec::new() };
    assert_eq!(editor_monitors(&snapshot, Some(&empty)), snapshot);
}

/// The window manager's monitors are named by their alias and in its order.
#[test]
fn snapshot_monitors_carry_the_alias() {
    let snap = |index: usize, alias: Option<&str>, rect: tessera_core::Rect| MonitorSnapshot {
        index,
        id: format!("DISPLAY{index}"),
        name: format!("Model {index}"),
        alias: alias.map(str::to_owned),
        rect,
        work_area: rect,
        dpi: 96,
        focused_workspace: 0,
        workspaces: Vec::new(),
    };
    let list = snapshot_monitors(&[
        snap(0, Some("Main"), tessera_core::Rect::new(0, 0, 1920, 1080)),
        snap(1, None, tessera_core::Rect::new(-1920, 200, 1920, 1080)),
    ]);
    // They carry the id of the monitor as well (P12v2-N1: aliases follow the monitor).
    let expected = [
        ("DISPLAY0", monitor(0, "Main", [0, 0, 1920, 1080], true)),
        ("DISPLAY1", monitor(1, "Model 1", [-1920, 200, 1920, 1080], false)),
    ]
    .map(|(id, m)| Monitor { id: id.into(), ..m });
    assert_eq!(list, expected);
}

/// P12-N1: `docs/settings.md`: "Every drag … is one undo step (… a series of arrow-key moves is
/// one step as well)". Arrow keys set `rgb.devices[i]` without ending the step; a drag of the same
/// device right after them starts a step of its own, so one Undo takes back only the drag.
#[test]
fn nudging_then_dragging_is_two_undo_steps() {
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
    let mut edit = DeviceEdit::begin(&mut d, 0, item.table.clone());
    for step in 1..=5 {
        let r = DesktopRect::new(grabbed.x, grabbed.y + 40.0 * step as f32, grabbed.width, grabbed.height);
        let table = placed_table(&edit.start, &r, 0.0);
        assert!(edit.write(&mut d, &list, table).unwrap());
    }
    d.end_edit();
    assert!(d.render().unwrap().contains("position = [2702, 1700]"));
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), after_nudges, "Undo takes back only the drag");
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), text, "the arrow-key moves are one step");
    assert!(!d.undo());
}

/// P12-N2: a drag keeps the index and the table of the device it started on. When the document
/// is clean during the drag (the device is back where it started), another program's change is
/// reloaded automatically; the next pointer move must not write the old table at the old index
/// (here it would replace another device): the drag is over.
#[test]
fn a_drag_across_an_automatic_reload_does_not_replace_another_device() {
    let text = "[[rgb.devices]]\nname = \"Strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nposition = [0, 1200]\nsize = [1000, 20]\n\n\
                [[rgb.devices]]\nname = \"Mouse\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n";
    let mut d = doc(text);
    let list = KeyPath::parse("rgb.devices");
    let legacy = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
    // Drag the mouse (index 1) away and back to where it was: nothing to save.
    let mouse = items(&d.own_items(&list)).remove(1);
    let start = mouse.rect(&legacy);
    let mut edit = DeviceEdit::begin(&mut d, 1, mouse.table.clone());
    let moved = DesktopRect::new(start.x + 100.0, start.y, start.width, start.height);
    assert!(edit.write(&mut d, &list, placed_table(&edit.start, &moved, 0.0)).unwrap());
    assert!(edit.write(&mut d, &list, placed_table(&edit.start, &start, 0.0)).unwrap());
    assert!(!d.is_dirty(), "back at the start the document is clean");
    // Another program inserts a device at the top; the settings reload it automatically.
    let theirs = format!("[[rgb.devices]]\nname = \"Lamp\"\nbackend = \"wled\"\nhost = \"10.0.0.9\"\n\n{text}");
    d.reload(disk(&theirs));
    // The drag goes on: nothing is written, the drag is over.
    assert!(!edit.is_current(&d, &list));
    let further = DesktopRect::new(start.x + 200.0, start.y, start.width, start.height);
    assert!(!edit.write(&mut d, &list, placed_table(&edit.start, &further, 0.0)).unwrap());
    d.end_edit();
    assert_eq!(names(&d), ["Lamp", "Strip", "Mouse"], "no device was replaced");
    assert_eq!(d.render().unwrap(), theirs);
    assert!(!d.is_dirty());
}

/// A reload that leaves the dragged device where and as it was (another program appended a
/// device) does not end the drag; a reload that changed the dragged device itself does.
#[test]
fn a_drag_goes_on_only_while_its_device_is_unchanged() {
    let text = "[[rgb.devices]]\nname = \"Mouse\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n";
    let list = KeyPath::parse("rgb.devices");
    let legacy = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
    let mut d = doc(text);
    let mouse = items(&d.own_items(&list)).remove(0);
    let start = mouse.rect(&legacy);
    let mut edit = DeviceEdit::begin(&mut d, 0, mouse.table.clone());
    let appended = format!("{text}\n[[rgb.devices]]\nname = \"Lamp\"\nbackend = \"wled\"\nhost = \"10.0.0.9\"\n");
    d.reload(disk(&appended));
    let further = DesktopRect::new(start.x + 50.0, start.y, start.width, start.height);
    assert!(edit.write(&mut d, &list, placed_table(&edit.start, &further, 0.0)).unwrap());
    d.end_edit();
    assert!(d.render().unwrap().contains("position = [2750, 1500]"));
    assert_eq!(names(&d), ["Mouse", "Lamp"]);
    // Another program moved the mouse itself while the drag was back at its start.
    let mut d = doc(text);
    let mut edit = DeviceEdit::begin(&mut d, 0, mouse.table.clone());
    let elsewhere = text.replace("[2700, 1500]", "[100, 100]");
    d.reload(disk(&elsewhere));
    assert!(!edit.write(&mut d, &list, placed_table(&edit.start, &further, 0.0)).unwrap());
    assert_eq!(d.render().unwrap(), elsewhere, "the other program's change is kept");
    // A device that is gone ends the drag as well.
    let mut d = doc(text);
    let mut edit = DeviceEdit::begin(&mut d, 0, mouse.table.clone());
    d.reload(disk(""));
    assert!(!edit.write(&mut d, &list, placed_table(&edit.start, &further, 0.0)).unwrap());
    assert!(names(&d).is_empty());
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
            controller: None,
            problem: None,
            activity: tessera_rgb::Activity::default(),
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
    let item =
        Item::new(0, &Value::Table(table("name = \"x\"\nbackend = \"wled\"\nposition = [0, 0]\nsize = [10, 10]\n")))
            .unwrap();
    assert!(
        led_points(&item, live_data.device("x", RgbBackend::Wled), &DesktopRect::new(0.0, 0.0, 1.0, 1.0)).len()
            <= 10_000
    );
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
        assert!(
            (r.width - (fw * 1440.0).round()).abs() < 1.0 && (r.height - (fh * 1440.0).round().max(4.0)).abs() < 1.0,
            "{backend:?}: {r:?}"
        );
        assert!(r.contains([1280.0, 1700.0]), "centred on the drop point: {backend:?} {r:?}");
    }
}

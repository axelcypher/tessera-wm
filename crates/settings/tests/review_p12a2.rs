//! Review phase 12, attempt 2 (`docs/reviews/phase-12-attempt-2.md`), part A: the corrections of
//! the device layout editor (`tessera_settings::device_layout`) for P12-M1, P12-M2, P12-N1 and
//! P12-N2 (reviewed commit `6981f5c`), taken over from `review-tests/phase-12-attempt-2-settings.rs`.
//! It only uses the public API and opens no named pipe (no `Fetched::fetch`, no IPC).
//!
//! `ok_*` tests check behaviour the review relies on. The former `bug_*` tests are the findings
//! P12v2-N1 (aliases by monitor id) and P12v2-N2 (the device made from "… #2" binds the second
//! identical controller), fixed since; they are named after them now. Changed against the
//! original: `Monitor` has an `id` (P12v2-N1), and the binding rule modelled by `bind` knows
//! that a `match` "Name #k" picks the k-th controller called "Name" and is bound first, as
//! `tessera-rgb` does now (P12v2-N2). The UI sequences
//! are modelled with the calls `crates/settings/src/ui/device_layout.rs` makes: `DeviceEdit::begin`
//! when a drag starts, `DeviceEdit::write` on every pointer move, `end_edit` on release, `set`
//! without `end_edit` for arrow keys, `end_edit` + `set` + `end_edit` for Place and the menu, the
//! rotation field with `end_edit` on `drag_started`/`gained_focus` and `drag_stopped`/`lost_focus`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::sync::Arc;

use tessera_config::desktop_space::DesktopRect;
use tessera_config::fx::RgbBackend;
use tessera_core::snapshot::MonitorSnapshot;
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::device_layout::{
    DeviceEdit, Fetched, LiveData, LiveDevice, Monitor, editor_monitors, found_controllers, items, new_device,
    placed_table, same_arrangement, snapshot_monitors, snapshot_outdated,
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

fn names(d: &Document) -> Vec<String> {
    items(&d.own_items(&KeyPath::parse("rgb.devices"))).iter().map(|i| i.device.name.clone()).collect()
}

fn snap(index: usize, id: &str, model: &str, alias: Option<&str>, [x, y, w, h]: [i32; 4]) -> MonitorSnapshot {
    let rect = tessera_core::Rect::new(x, y, w, h);
    MonitorSnapshot {
        index,
        id: id.into(),
        name: model.into(),
        alias: alias.map(str::to_owned),
        rect,
        work_area: rect,
        dpi: 96,
        focused_workspace: 0,
        workspaces: Vec::new(),
    }
}

/// The answer of `rgb-preview` as `tessera-fx` writes it (`service.rs`, `rgb_preview`): every
/// monitor with `index`, `id`, `name`, `primary` and `rect`.
fn answer(monitors: &[(usize, &str, &str, [i32; 4])]) -> Fetched {
    let list: Vec<serde_json::Value> = monitors
        .iter()
        .map(|(index, id, name, rect)| {
            serde_json::json!({
                "index": index, "id": id, "name": name, "primary": rect[0] == 0 && rect[1] == 0, "rect": rect
            })
        })
        .collect();
    let v = serde_json::json!({ "enabled": true, "monitors": list, "devices": [] });
    Fetched { live: LiveData::from_json(&v), local_monitors: Vec::new() }
}

fn shown_names(list: &[Monitor]) -> Vec<String> {
    list.iter().map(|m| m.name.clone()).collect()
}

// ---- P12-M2: the monitors --------------------------------------------------------------------

/// Hotplug while the tab is open: a third monitor is plugged in, then one is plugged out. The
/// editor takes every arrangement from the last answer of the FX service; the aliases of the
/// unchanged monitors stay, the new one is named by the FX service; `same_arrangement` notices
/// every change (so the window manager is asked again and the view is fitted).
#[test]
fn ok_hotplug_follows_the_last_answer_and_keeps_the_aliases() {
    let snapshot = snapshot_monitors(&[
        snap(0, "\\\\?\\DISPLAY#DEL1", "DELL U2719D", Some("Main"), [0, 0, 2560, 1440]),
        snap(1, "\\\\?\\DISPLAY#GSM1", "LG 27UL850", Some("Portrait"), [2560, -560, 1440, 2560]),
    ]);
    let before = editor_monitors(&snapshot, None);
    assert_eq!(shown_names(&before), ["Main", "Portrait"]);
    // Plugged in: a monitor left of the primary one.
    let three = answer(&[
        (0, "\\\\?\\DISPLAY#DEL1", "DELL U2719D", [0, 0, 2560, 1440]),
        (1, "\\\\?\\DISPLAY#GSM1", "LG 27UL850", [2560, -560, 1440, 2560]),
        (2, "\\\\?\\DISPLAY#SAM1", "Samsung C24", [-1920, 200, 1920, 1080]),
    ]);
    let shown = editor_monitors(&snapshot, Some(&three));
    assert_eq!(shown_names(&shown), ["Main", "Portrait", "Samsung C24"]);
    assert!(!same_arrangement(&before, &shown), "a new arrangement is noticed");
    // Plugged out again (the portrait one).
    let one = answer(&[(0, "\\\\?\\DISPLAY#DEL1", "DELL U2719D", [0, 0, 2560, 1440])]);
    let shown = editor_monitors(&snapshot, Some(&one));
    assert_eq!(shown_names(&shown), ["Main"]);
    assert!(shown[0].primary);
    // The order of the lists does not matter, the number of monitors does.
    let mut reversed = before.clone();
    reversed.reverse();
    assert!(same_arrangement(&before, &reversed));
    let doubled = [before.clone(), vec![before[0].clone()]].concat();
    assert!(!same_arrangement(&before, &doubled));
}

/// The FX service does not run (its answer is an error) and the window manager does not run
/// either (no snapshot): the monitors Windows reports. With an old snapshot and no monitors from
/// Windows (enumeration failed): the snapshot, as the best there is.
#[test]
fn ok_without_fx_and_daemon_the_monitors_windows_reports() {
    let local = vec![
        Monitor {
            index: 0,
            id: "A".into(),
            name: "A".into(),
            rect: DesktopRect::new(0.0, 0.0, 1920.0, 1080.0),
            primary: true,
        },
        Monitor {
            index: 1,
            id: "B".into(),
            name: "B".into(),
            rect: DesktopRect::new(1920.0, 0.0, 1920.0, 1080.0),
            primary: false,
        },
    ];
    let down = Fetched { live: Err("the FX service is not running".into()), local_monitors: local.clone() };
    assert_eq!(editor_monitors(&[], Some(&down)), local);
    let snapshot = snapshot_monitors(&[snap(0, "x", "Old", Some("Alias"), [0, 0, 1280, 1024])]);
    let nothing = Fetched { live: Err("down".into()), local_monitors: Vec::new() };
    assert_eq!(shown_names(&editor_monitors(&snapshot, Some(&nothing))), ["Alias"]);
    // An answer whose monitors are all malformed counts as "no monitors": the snapshot.
    let odd = serde_json::json!({ "monitors": [{ "index": 0, "rect": [0, 0] }], "devices": [] });
    let odd = Fetched { live: LiveData::from_json(&odd), local_monitors: Vec::new() };
    assert_eq!(shown_names(&editor_monitors(&snapshot, Some(&odd))), ["Alias"]);
}

/// Two monitors of the same size; the user makes the other one the primary monitor in Windows
/// while the settings are open. The rectangles are the same as before ((0, 0) and (1920, 0)),
/// only the monitors on them changed places, and the window manager numbers them by position.
///
/// The FX service reports the new monitors with their ids; `editor_monitors` took the aliases of
/// the old snapshot by index and rectangle, so the monitor now at (0, 0) got the alias of the
/// one that was there (P12v2-N1). The alias belongs to the monitor (its id), not to its place.
/// `same_arrangement` sees no change (same rectangles: the view stays), but `snapshot_outdated`
/// does, so the window manager is asked again for its order.
#[test]
fn p12v2_n1_aliases_follow_the_monitor_not_its_place() {
    let left = "\\\\?\\DISPLAY#DEL1";
    let right = "\\\\?\\DISPLAY#DEL2";
    let snapshot = snapshot_monitors(&[
        snap(0, left, "DELL P2419H", Some("Desk"), [0, 0, 1920, 1080]),
        snap(1, right, "DELL P2419H", Some("Wall"), [1920, 0, 1920, 1080]),
    ]);
    // After the change: "Wall" is the primary monitor at (0, 0), "Desk" is right of it.
    let swapped =
        answer(&[(0, right, "DELL P2419H", [0, 0, 1920, 1080]), (1, left, "DELL P2419H", [1920, 0, 1920, 1080])]);
    let shown = editor_monitors(&snapshot, Some(&swapped));
    assert!(same_arrangement(&snapshot, &shown), "same rectangles: the view is not fitted again");
    assert_eq!(shown_names(&shown), ["Wall", "Desk"], "the alias belongs to the monitor (its id), not to its place");
    let live = swapped.live.as_ref().unwrap();
    assert!(snapshot_outdated(&snapshot, &live.monitors), "the window manager is asked again");
    // Once it answered (it numbers by position as well), the snapshot fits.
    let fresh = snapshot_monitors(&[
        snap(0, right, "DELL P2419H", Some("Wall"), [0, 0, 1920, 1080]),
        snap(1, left, "DELL P2419H", Some("Desk"), [1920, 0, 1920, 1080]),
    ]);
    assert!(!snapshot_outdated(&fresh, &live.monitors));
    assert_eq!(shown_names(&editor_monitors(&fresh, Some(&swapped))), ["Wall", "Desk"]);
    // A monitor the snapshot does not know yet (plugged in, the window manager not asked since).
    let three = answer(&[
        (0, right, "DELL P2419H", [0, 0, 1920, 1080]),
        (1, left, "DELL P2419H", [1920, 0, 1920, 1080]),
        (2, "\\\\?\\DISPLAY#SAM1", "Samsung C24", [3840, 0, 1920, 1080]),
    ]);
    let three_live = three.live.as_ref().unwrap();
    assert!(snapshot_outdated(&fresh, &three_live.monitors));
    assert_eq!(shown_names(&editor_monitors(&fresh, Some(&three))), ["Wall", "Desk", "Samsung C24"]);
}

// ---- P12-N1: undo steps ------------------------------------------------------------------------

const MOUSE: &str =
    "[[rgb.devices]]\nname = \"Mouse\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n";

fn legacy() -> DesktopRect {
    DesktopRect::new(0.0, 0.0, 2560.0, 1440.0)
}

/// Arrow keys right after the rotation field (dragged with the mouse, then released) and right
/// after Place are steps of their own: every undo takes back exactly one of them.
#[test]
fn ok_rotation_field_place_and_arrow_keys_are_separate_steps() {
    let mut d = doc(MOUSE);
    let list = KeyPath::parse("rgb.devices");
    let path = list.index(0);
    let item = items(&d.own_items(&list)).remove(0);
    let rect = item.rect(&legacy());
    // Rotation field: drag_started -> end_edit, changed -> set (several times), drag_stopped -> end_edit.
    d.end_edit();
    for v in [5.0, 10.0, 15.0] {
        d.set(&path, Value::Table(placed_table(&item.table, &rect, v))).unwrap();
    }
    d.end_edit();
    let turned = d.render().unwrap();
    // Arrow keys.
    let item = items(&d.own_items(&list)).remove(0);
    for dx in [1.0, 2.0, 3.0] {
        let r = DesktopRect::new(rect.x + dx, rect.y, rect.width, rect.height);
        d.set(&path, Value::Table(placed_table(&item.table, &r, item.rotation()))).unwrap();
    }
    let nudged = d.render().unwrap();
    // "Turn back upright" from the menu (replace_device: end_edit, set, end_edit).
    let item = items(&d.own_items(&list)).remove(0);
    d.end_edit();
    d.set(&path, Value::Table(placed_table(&item.table, &item.rect(&legacy()), 0.0))).unwrap();
    d.end_edit();
    // Arrow keys again.
    let item = items(&d.own_items(&list)).remove(0);
    let r = item.rect(&legacy());
    d.set(&path, Value::Table(placed_table(&item.table, &DesktopRect::new(r.x, r.y + 1.0, r.width, r.height), 0.0)))
        .unwrap();
    let upright = d.render().unwrap();
    assert!(upright.contains("position = [2703, 1501]"), "{upright}");
    assert!(d.undo());
    assert!(d.render().unwrap().contains("position = [2703, 1500]") && !d.render().unwrap().contains("rotation"));
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), nudged);
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), turned);
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), MOUSE);
    assert!(!d.undo());
}

/// Two drags of the same device one after the other are two steps; Undo during a drag takes the
/// drag back and the drag goes on from where it started (the device is its start table again).
#[test]
fn ok_two_drags_are_two_steps_and_undo_during_a_drag_is_harmless() {
    let mut d = doc(MOUSE);
    let list = KeyPath::parse("rgb.devices");
    for dy in [100.0, 200.0] {
        let item = items(&d.own_items(&list)).remove(0);
        let r = item.rect(&legacy());
        let mut edit = DeviceEdit::begin(&mut d, 0, item.table.clone());
        let table = placed_table(&edit.start, &DesktopRect::new(r.x, r.y + dy, r.width, r.height), 0.0);
        assert!(edit.write(&mut d, &list, table).unwrap());
        d.end_edit();
    }
    assert!(d.render().unwrap().contains("position = [2700, 1800]"));
    assert!(d.undo());
    assert!(d.render().unwrap().contains("position = [2700, 1600]"));
    assert!(d.redo());
    // Undo (Ctrl+Z) while a drag is in progress.
    let item = items(&d.own_items(&list)).remove(0);
    let r = item.rect(&legacy());
    let mut edit = DeviceEdit::begin(&mut d, 0, item.table.clone());
    let at = |dx: f32| placed_table(&item.table, &DesktopRect::new(r.x + dx, r.y, r.width, r.height), 0.0);
    assert!(edit.write(&mut d, &list, at(10.0)).unwrap());
    assert!(d.undo());
    assert!(edit.is_current(&d, &list), "back at its start table");
    assert!(edit.write(&mut d, &list, at(20.0)).unwrap());
    d.end_edit();
    assert!(d.render().unwrap().contains("position = [2720, 1800]"));
}

// ---- P12-N2: drags across reloads ----------------------------------------------------------------

/// Several automatic reloads in quick succession while a drag is back at its start (the
/// document is clean after each of them): a reload that leaves the device alone keeps the drag;
/// the first reload that moves another device to its index ends it, and later reloads that put
/// the device back at its index do not revive it.
#[test]
fn ok_several_quick_reloads_never_write_another_device() {
    let strip = "[[rgb.devices]]\nname = \"Strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n\n";
    let lamp = "[[rgb.devices]]\nname = \"Lamp\"\nbackend = \"wled\"\nhost = \"10.0.0.9\"\n\n";
    let text = format!("{strip}{MOUSE}");
    let list = KeyPath::parse("rgb.devices");
    let mut d = doc(&text);
    let mouse = items(&d.own_items(&list)).remove(1);
    let start = mouse.rect(&legacy());
    let mut edit = DeviceEdit::begin(&mut d, 1, mouse.table.clone());
    let at =
        |dx: f32| placed_table(&mouse.table, &DesktopRect::new(start.x + dx, start.y, start.width, start.height), 0.0);
    assert!(edit.write(&mut d, &list, at(50.0)).unwrap());
    assert!(edit.write(&mut d, &list, at(0.0)).unwrap());
    assert!(!d.is_dirty());
    // Reload 1: a comment and a device appended; the mouse stays at index 1.
    let one = format!("# changed by a script\n{text}\n{lamp}");
    d.reload(disk(&one));
    assert!(edit.write(&mut d, &list, at(0.0)).unwrap(), "the drag goes on");
    assert!(!d.is_dirty(), "the same table again: still clean, so the next reload is automatic too");
    // Reload 2: the strip removed; the lamp is at index 1 now.
    let two = format!("{MOUSE}\n{lamp}");
    d.reload(disk(&two));
    assert!(!edit.write(&mut d, &list, at(30.0)).unwrap(), "another device at its index: over");
    // Reload 3: the original file again; the UI has dropped the drag already (`ed.drag = None`),
    // and even a kept `DeviceEdit` would write the mouse only.
    d.reload(disk(&text));
    assert!(edit.write(&mut d, &list, at(40.0)).unwrap());
    assert_eq!(names(&d), ["Strip", "Mouse"]);
    assert!(d.render().unwrap().contains("position = [2740, 1500]"));
}

/// `same_table` tells `2700` from `2700.0`: a reload in which another program wrote the dragged
/// device's numbers as floats (same place) ends the drag. That errs on the safe side: nothing is
/// written, the other program's file stays as it is.
#[test]
fn ok_a_device_rewritten_with_floats_ends_the_drag_safely() {
    let ints: Table =
        toml::from_str("name = \"M\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n").unwrap();
    let floats: Table =
        toml::from_str("name = \"M\"\nbackend = \"roccat\"\nposition = [2700.0, 1500.0]\nsize = [250.0, 430.0]\n")
            .unwrap();
    assert!(!tessera_settings::value::same_table(&ints, &floats));
    let list = KeyPath::parse("rgb.devices");
    let mut d = doc(MOUSE);
    let mouse = items(&d.own_items(&list)).remove(0);
    let r = mouse.rect(&legacy());
    let mut edit = DeviceEdit::begin(&mut d, 0, mouse.table.clone());
    let floats_file = MOUSE.replace("[2700, 1500]", "[2700.0, 1500.0]");
    d.reload(disk(&floats_file));
    let moved = placed_table(&edit.start, &DesktopRect::new(r.x + 5.0, r.y, r.width, r.height), 0.0);
    assert!(!edit.write(&mut d, &list, moved).unwrap());
    assert_eq!(d.render().unwrap(), floats_file);
}

// ---- P12-M1: found controllers --------------------------------------------------------------------

fn live(name: &str, controller: Option<&str>) -> LiveDevice {
    LiveDevice {
        name: name.into(),
        backend: RgbBackend::Openrgb,
        state: "connected".into(),
        led_count: Some(8),
        geometry: None,
        error: None,
        controller: controller.map(str::to_owned),
        problem: None,
        activity: tessera_rgb::Activity::default(),
    }
}

/// The `rgb-preview` entries as `tessera-rgb` reports them (part C of this review checks that
/// against the mock OpenRGB server): configured devices without `controller`, auto-added ones
/// with it. A configured device named like the controller (no `match`) and a second identical
/// stick added automatically under the same name: only the stick is offered, and dropping it
/// gives a device that binds the second stick (its `match` is the controller name).
#[test]
fn ok_a_configured_device_named_like_the_controller() {
    const RAM: &str = "G.Skill Trident Z Neo";
    let configured =
        items(&[Value::Table(toml::from_str(&format!("name = \"{RAM}\"\nbackend = \"openrgb\"\n")).unwrap())]);
    let data = LiveData { devices: vec![live(RAM, None), live(RAM, Some(RAM))], ..LiveData::default() };
    let found = found_controllers(&data, &configured);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].controller.as_deref(), Some(RAM));
    let t = new_device(&found[0].name, RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &configured);
    assert_eq!(t["name"].as_str(), Some(format!("{RAM} 2").as_str()));
    assert_eq!(t["match"].as_str(), Some(RAM));
    // A configured device that failed to bind is listed under its name without a controller: it
    // is applied (not pending), so it does not hide an auto-added controller.
    let ghost = items(&[Value::Table(
        toml::from_str("name = \"Ghost\"\nbackend = \"openrgb\"\nmatch = \"G.Skill\"\n").unwrap(),
    )]);
    let data = LiveData { devices: vec![live("Ghost", None), live(RAM, Some(RAM))], ..LiveData::default() };
    assert_eq!(found_controllers(&data, &ghost).len(), 1);
}

/// The binding rule of `tessera-rgb` (`openrgb/mod.rs`, `derive`/`bind`): every device takes the
/// first free controller (in server order) whose lower-case name contains its `match` (default:
/// its name). If no controller's name contains it and it is "Name #k", the device takes the k-th
/// controller called "Name"; such devices are bound first, the others then in file order.
fn bind(devices: &[Table], controllers: &[&str]) -> Vec<Option<usize>> {
    let lower: Vec<String> = controllers.iter().map(|c| c.to_lowercase()).collect();
    let matchers: Vec<String> = devices
        .iter()
        .map(|d| d.get("match").or_else(|| d.get("name")).and_then(Value::as_str).unwrap().trim().to_lowercase())
        .collect();
    let pick = |m: &str| -> Option<Option<usize>> {
        if lower.iter().any(|c| c.contains(m)) {
            return None;
        }
        let (base, k) = m.rsplit_once(" #")?;
        let k: usize = k.parse().ok()?;
        Some((0..lower.len()).filter(|&i| lower[i] == base).nth(k.checked_sub(1)?))
    };
    let mut used = vec![false; controllers.len()];
    let mut out = vec![None; devices.len()];
    for (i, m) in matchers.iter().enumerate() {
        if let Some(Some(c)) = pick(m)
            && !used[c]
        {
            used[c] = true;
            out[i] = Some(c);
        }
    }
    for (i, m) in matchers.iter().enumerate() {
        if pick(m).is_none()
            && let Some(c) = (0..lower.len()).find(|&c| !used[c] && lower[c].contains(m.as_str()))
        {
            used[c] = true;
            out[i] = Some(c);
        }
    }
    out
}

/// Two identical RAM sticks, offered as "G.Skill Trident Z Neo" (the first stick, server order)
/// and "… #2" (the second). The user drags "… #2" first, onto the place of the second stick, and
/// then "G.Skill Trident Z Neo" onto the place of the first. The device made from "… #2" came
/// first in the file and therefore bound the *first* stick, the other one the second: the two
/// sticks showed each other's colours (P12v2-N2). Now each drives its own stick, in either order.
#[test]
fn p12v2_n2_dragging_the_second_identical_controller_first_binds_the_second() {
    const RAM: &str = "G.Skill Trident Z Neo";
    let controllers = [RAM, RAM];
    let rect = DesktopRect::new(0.0, 0.0, 10.0, 10.0);
    let data =
        LiveData { devices: vec![live(RAM, Some(RAM)), live(&format!("{RAM} #2"), Some(RAM))], ..LiveData::default() };
    let offered: Vec<String> = found_controllers(&data, &[]).iter().map(|d| d.name.clone()).collect();
    assert_eq!(offered, [RAM.to_owned(), format!("{RAM} #2")]);
    // Dragged first: "… #2" (stick 2).
    let second = new_device(&offered[1], RgbBackend::Openrgb, &rect, &[]);
    let placed = items(&[Value::Table(second.clone())]);
    // The editor offers the entry it thinks is left; the user drags it next.
    let left: Vec<&LiveDevice> = found_controllers(&data, &placed);
    assert_eq!(left.len(), 1);
    // The new device takes the second stick: the first one is offered.
    assert_eq!(left[0].name, RAM, "after dropping \"… #2\" the first stick is left");
    let first = new_device(&left[0].name, RgbBackend::Openrgb, &rect, &placed);
    let file = [second.clone(), first.clone()];
    let bound = bind(&file, &controllers);
    assert_eq!(bound, [Some(1), Some(0)], "the device made from \"… #2\" should drive the second stick");
    // In the other order as well.
    assert_eq!(bind(&[first, second], &controllers), [Some(0), Some(1)]);
}

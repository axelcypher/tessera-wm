//! Review phase 12, attempt 3 (`docs/reviews/phase-12-attempt-3.md`), settings part: "Found by
//! OpenRGB" after dropping identical controllers in any order (P12v2-N2) and the monitor aliases by
//! id with the fall-backs for answers or snapshots without ids (P12v2-N1). Public API only, no
//! named pipe. To run:
//!
//! ```text
//! cp review-tests/phase-12-attempt-3-settings.rs crates/settings/tests/review_p12a3.rs
//! cargo +1.97.0 test -p tessera-settings --test review_p12a3 -- --nocapture
//! rm crates/settings/tests/review_p12a3.rs
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::desktop_space::DesktopRect;
use tessera_config::fx::RgbBackend;
use tessera_core::snapshot::MonitorSnapshot;
use tessera_settings::device_layout::{
    Fetched, LiveData, LiveDevice, editor_monitors, found_controllers, items, new_device, snapshot_monitors,
    snapshot_outdated,
};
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

/// Three identical sticks and a graphics card, every order of dropping the sticks. After each
/// drop the list offers exactly the sticks not placed yet (under the names they had), both before
/// the FX service applied the file (the new devices are pending) and after it (configured devices
/// listed under their names, the free sticks under their unchanged "Name #k").
#[test]
fn ok_found_controllers_follow_every_drop_order() {
    let listed = [RAM.to_owned(), format!("{RAM} #2"), format!("{RAM} #3")];
    let rect = DesktopRect::new(0.0, 0.0, 10.0, 10.0);
    for order in permutations(&[0, 1, 2]) {
        let mut tables: Vec<Value> = Vec::new();
        let mut placed: Vec<usize> = Vec::new();
        for &stick in &order {
            let free = |placed: &[usize]| -> Vec<LiveDevice> {
                let mut devices = vec![live(GPU, Some(GPU))];
                devices.extend((0..3).filter(|s| !placed.contains(s)).map(|s| live(&listed[s], Some(RAM))));
                devices
            };
            let stale = LiveData { devices: free(&[]), ..LiveData::default() };
            let mut applied_devices: Vec<LiveDevice> = tables
                .iter()
                .map(|t| live(t.get("name").and_then(Value::as_str).unwrap(), None))
                .collect();
            applied_devices.extend(free(&placed));
            let applied = LiveData { devices: applied_devices, ..LiveData::default() };
            let all = items(&tables);
            for (what, data) in [("pending", &stale), ("applied", &applied)] {
                let offered: Vec<String> = found_controllers(data, &all).iter().map(|d| d.name.clone()).collect();
                let mut expected = vec![GPU.to_owned()];
                expected.extend((0..3).filter(|s| !placed.contains(s)).map(|s| listed[s].clone()));
                assert_eq!(offered, expected, "order {order:?}, placed {placed:?}, {what}");
            }
            tables.push(Value::Table(new_device(&listed[stick], RgbBackend::Openrgb, &rect, &all)));
            placed.push(stick);
        }
        let all = items(&tables);
        let stale = LiveData {
            devices: std::iter::once(live(GPU, Some(GPU))).chain(listed.iter().map(|n| live(n, Some(RAM)))).collect(),
            ..LiveData::default()
        };
        assert_eq!(
            found_controllers(&stale, &all).iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            [GPU],
            "order {order:?}: {tables:?}"
        );
    }
}

fn snap(index: usize, id: &str, alias: &str, x: i32) -> MonitorSnapshot {
    let rect = tessera_core::Rect::new(x, 0, 1920, 1080);
    MonitorSnapshot {
        index,
        id: id.into(),
        name: "DELL P2419H".into(),
        alias: Some(alias.into()),
        rect,
        work_area: rect,
        dpi: 96,
        focused_workspace: 0,
        workspaces: Vec::new(),
    }
}

fn answer(monitors: &[(usize, Option<&str>, i32)]) -> Fetched {
    let list: Vec<serde_json::Value> = monitors
        .iter()
        .map(|(index, id, x)| {
            let mut m = serde_json::json!({
                "index": index, "name": "DELL P2419H", "primary": *x == 0, "rect": [x, 0, 1920, 1080]
            });
            if let Some(id) = id {
                m["id"] = serde_json::json!(id);
            }
            m
        })
        .collect();
    let v = serde_json::json!({ "enabled": true, "monitors": list, "devices": [] });
    Fetched { live: LiveData::from_json(&v), local_monitors: Vec::new() }
}

fn names(f: &Fetched, snapshot: &[MonitorSnapshot]) -> Vec<String> {
    editor_monitors(&snapshot_monitors(snapshot), Some(f)).into_iter().map(|m| m.name).collect()
}

/// Aliases by id; an answer without ids (an older FX service) or a snapshot without ids (an older
/// window manager) falls back to number and rectangle; a monitor the snapshot does not know keeps
/// the FX service's name and the snapshot counts as out of date.
#[test]
fn ok_aliases_by_id_and_the_fall_backs() {
    let snapshot = [snap(0, "A", "Desk", 0), snap(1, "B", "Wall", 1920)];
    // Swapped places, same rectangles: by id.
    assert_eq!(names(&answer(&[(0, Some("B"), 0), (1, Some("A"), 1920)]), &snapshot), ["Wall", "Desk"]);
    // No ids in the answer: by number and rectangle.
    assert_eq!(names(&answer(&[(0, None, 0), (1, None, 1920)]), &snapshot), ["Desk", "Wall"]);
    // No ids in the snapshot: by number and rectangle.
    let anonymous = [snap(0, "", "Desk", 0), snap(1, "", "Wall", 1920)];
    assert_eq!(names(&answer(&[(0, Some("A"), 0), (1, Some("B"), 1920)]), &anonymous), ["Desk", "Wall"]);
    // A new monitor: its own name, and the window manager is asked again.
    let three = answer(&[(0, Some("A"), 0), (1, Some("B"), 1920), (2, Some("C"), 3840)]);
    assert_eq!(names(&three, &snapshot), ["Desk", "Wall", "DELL P2419H"]);
    let live = three.live.as_ref().unwrap();
    assert!(snapshot_outdated(&snapshot_monitors(&snapshot), &live.monitors));
    // Without a snapshot (window manager not running) every answer counts as out of date; the
    // editor only asks while the window manager runs (`poll`).
    assert!(snapshot_outdated(&[], &live.monitors));
}

//! Tests of the review of phase 6, attempt 9 (settings UI polish, `docs/reviews/phase-6-attempt-9.md`),
//! headless: ranges reported once, the spelling of a zone (P6v9-N2), an unset rotation (N1),
//! switching backends and widget types, every page without the services, a reload while
//! typing, and the costs of a frame with many fields (printed with `--nocapture`).

#![allow(clippy::unwrap_used)]

use std::time::Instant;

use toml::Value;

use super::test_support::{doc, render, shows, shows_part};
use super::widgets::{Ctx, Live, UiState};
use super::{bar, device_layout, fx, generic, hotkeys_page, monitors, pages, rules_page, widget_editor};
use crate::keypath::KeyPath;
use crate::strings as s;

fn open_at(p: &str) -> UiState {
    UiState { highlight: Some(KeyPath::parse(p)), ..UiState::default() }
}

fn text_at(d: &crate::document::Document, p: &str) -> Option<String> {
    d.user_value(&KeyPath::parse(p)).and_then(|v| v.as_str().map(str::to_owned))
}

/// A number outside the range of its field is reported once: the structural check of the
/// schema and the validation both find it, with the same message.
#[test]
fn a_value_out_of_range_is_reported_once() {
    let mut d = doc("[general]\nresize_delta = 0\n[wallpaper]\nfps = 0\n[bar]\nheight = 8\n\
         [[rgb.devices]]\nname = \"s\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nled_count = 0\n");
    d.refresh();
    for p in ["general.resize_delta", "wallpaper.fps", "bar.height", "rgb.devices[0].led_count"] {
        let kp = KeyPath::parse(p);
        let found: Vec<String> = d.problems().at(&kp).map(|p| p.message.clone()).collect();
        assert_eq!(found.len(), 1, "{p}: {found:?}");
    }
}

/// P6v9-N2: a Fusion 2 zone in another valid spelling (`d_led1`, which Tessera reads as `D_LED1`)
/// is shown as the zone it is, not as a value that is not in the list; the file keeps its spelling.
#[test]
fn a_zone_in_another_spelling_is_shown_as_its_zone() {
    let text = "[[rgb.devices]]\nname = \"board\"\nbackend = \"gigabyte-fusion2\"\nzone = \"d_led1\"\nled_count = 30\n";
    let mut d = doc(text);
    let texts = render(
        &mut d,
        &mut UiState { sub: Some(pages::Sub::item("device", "0")), ..open_at("rgb.devices[0].zone") },
        &Live::default(),
        fx::devices,
    );
    assert!(shows(&texts, "D_LED1"), "{texts:?}");
    assert!(!d.is_dirty());
    assert!(!shows_part(&texts, s::NOT_LISTED), "a valid zone is called unlisted: {texts:?}");
    assert_eq!(text_at(&d, "rgb.devices[0].zone").as_deref(), Some("d_led1"));
}

/// P6v9-N1: an unset rotation is 0°, not the lower end of its new range (-360°): the generic
/// editor of the Lighting tab shows the value a device has.
#[test]
fn an_unset_rotation_is_shown_as_zero() {
    let mut d = doc("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n");
    let texts = render(
        &mut d,
        &mut UiState { sub: Some(pages::Sub::item("device", "0")), ..open_at("rgb.devices[0].rotation") },
        &Live::default(),
        fx::devices,
    );
    assert!(shows(&texts, "Rotation"), "{texts:?}");
    assert!(!d.is_dirty());
    assert!(!shows(&texts, "-360.0"), "an unset rotation is shown as -360°: {texts:?}");
}

/// Switching the backend keeps the keys of the old one (listed as not used, with Remove);
/// undo brings the old backend back, redo the new one.
#[test]
fn switching_the_backend_keeps_the_other_keys() {
    let mut d = doc("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nled_count = 60\n");
    let live = Live::default();
    let mut state = UiState { sub: Some(pages::Sub::item("device", "0")), ..open_at("rgb.devices[0].backend") };
    {
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        ctx.set(&KeyPath::parse("rgb.devices[0].backend"), Value::String("corsair-hydro".into()));
        ctx.doc.end_edit();
    }
    let texts = render(&mut d, &mut state, &live, fx::devices);
    assert!(shows(&texts, s::NOT_USED), "{texts:?}");
    assert_eq!(text_at(&d, "rgb.devices[0].host").as_deref(), Some("10.0.0.2"));
    assert!(d.user_value(&KeyPath::parse("rgb.devices[0].led_count")).is_some());
    assert!(shows_part(&texts, "Not used by Corsair Hydro devices"), "{texts:?}");
    assert!(d.undo());
    assert_eq!(text_at(&d, "rgb.devices[0].backend").as_deref(), Some("wled"));
    assert!(d.redo());
    assert_eq!(text_at(&d, "rgb.devices[0].backend").as_deref(), Some("corsair-hydro"));
}

/// Changing a widget's type keeps the options of the old type (listed as not used).
#[test]
fn changing_a_widget_type_keeps_its_options() {
    let mut d =
        doc("[bar.widgets.data]\ntype = \"disk\"\npath = \"D:\\\\\"\nwarning = 80.0\n[bar]\nright = [\"data\"]\n");
    let live = Live::default();
    let sub = Some(super::pages::Sub::of("widgets"));
    let mut state = UiState { bar_widget: Some("data".into()), sub, ..UiState::default() };
    {
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        ctx.set(&KeyPath::parse("bar.widgets.data.type"), Value::String("clock".into()));
        ctx.doc.end_edit();
    }
    let texts = render(&mut d, &mut state, &live, bar::page);
    assert!(shows(&texts, s::NOT_USED) && shows_part(&texts, "Not used by clock widgets"), "{texts:?}");
    assert_eq!(text_at(&d, "bar.widgets.data.path").as_deref(), Some("D:\\"));
}

const RICH: &str = "[[monitors]]\nname = \"left\"\nworkspaces = [{ name = \"1\" }]\n\
    [bar]\nenabled = true\nmonitors = [0, \"left\", \"primary\"]\nright = [\"clock\", \"disk\"]\n\
    [bar.widgets.disk]\npath = \"D:\\\\\"\n\
    [[bar.overrides]]\nmonitors = [1]\nheight = 24\n\
    [[rules]]\nexe = \"code.exe\"\nmonitor = 1\nworkspace = \"web\"\n\
    [hotkeys.bindings.\"alt+p\"]\ndefault = \"retile\"\napps = { \"code.exe\" = \"pass\" }\n\
    [wallpaper]\nenabled = true\n[[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"aurora\"\n\
    [[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [1]\n\
    [rgb]\nenabled = true\nsample_monitor = 1\n\
    [[rgb.devices]]\nname = \"cooler\"\nbackend = \"corsair-hydro\"\nmatch = \"1b1c:0c17\"\n\
    [[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\n";

/// Without Tessera and the FX service: every page renders, changes nothing, makes up no
/// monitors and shows the values of the file.
#[test]
fn every_page_without_the_services() {
    let mut d = doc(RICH);
    let live = Live::default();
    type Page = fn(&mut eframe::egui::Ui, &mut Ctx<'_>);
    let pages: [(&str, Page); 9] = [
        ("bar", bar::page),
        ("wallpaper", fx::wallpaper),
        ("rgb", fx::rgb),
        ("layout", device_layout::editor),
        ("rules", rules_page::page),
        ("hotkeys", hotkeys_page::page),
        ("monitors", monitors::page),
        ("all", pages::all),
        ("widgets", widget_editor::editor),
    ];
    for (name, page) in pages {
        let texts = render(&mut d, &mut UiState::default(), &live, page);
        for made_up in ["Monitor 2", "monitor 2", "2: Monitor"] {
            assert!(!shows_part(&texts, made_up), "{name}: {made_up} in {texts:?}");
        }
    }
    assert!(!d.is_dirty(), "rendering changes nothing");
}

/// A reload of the file (another program saved it) while "Other value…" is open: the text
/// field stays bound to the path, also when the list below it changed.
#[test]
fn a_reload_while_typing_another_value() {
    let mut d = doc("[[rules]]\nexe = \"a.exe\"\nmonitor = 3\n[[rules]]\nexe = \"b.exe\"\n");
    let live = Live::default();
    let mut state = open_at("rules[0].monitor");
    state.custom_values.insert(KeyPath::parse("rules[0].monitor"));
    render(&mut d, &mut state, &live, rules_page::page);
    // Another program removes the first rule.
    let text = "[[rules]]\nexe = \"b.exe\"\n";
    let disk = crate::storage::DiskState {
        path: "tessera.toml".into(),
        text: text.to_owned(),
        bom: false,
        fingerprint: crate::storage::Fingerprint::of(text.as_bytes()),
    };
    d.reload(disk);
    render(&mut d, &mut state, &live, rules_page::page);
    assert!(!d.is_dirty(), "the reload is the file; drawing it changes nothing");
    assert!(d.user_value(&KeyPath::parse("rules[0].monitor")).is_none());
}

/// The costs of a frame with many devices and widgets (debug build: relative numbers).
#[test]
fn frame_costs_with_many_fields() {
    let mut text = String::from("[rgb]\nenabled = true\n");
    for i in 0..40 {
        let backend = ["wled", "openrgb", "qmk", "gigabyte-fusion2", "corsair-hydro"][i % 5];
        text.push_str(&format!("[[rgb.devices]]\nname = \"d{i}\"\nbackend = \"{backend}\"\nhost = \"10.0.0.{i}\"\n"));
    }
    text.push_str("[bar]\nright = [");
    for i in 0..24 {
        text.push_str(&format!("\"w{i}\", "));
    }
    text.push_str("]\n");
    for i in 0..24 {
        let kind = ["cpu", "clock", "disk", "custom", "weather", "workspaces"][i % 6];
        text.push_str(&format!("[bar.widgets.w{i}]\ntype = \"{kind}\"\ninterval_ms = 1000\n"));
    }
    let mut d = doc(&text);
    let live = Live::default();
    let mut state = UiState::default();
    let devices = KeyPath::parse("rgb.devices");
    // One context for all frames (creating one loads the fonts), the first frame not counted.
    let egui_ctx = eframe::egui::Context::default();
    let frame_ms = |d: &mut crate::document::Document,
                    state: &mut UiState,
                    body: &dyn Fn(&mut eframe::egui::Ui, &mut Ctx<'_>)|
     -> f64 {
        let frames = 10;
        let mut total = 0.0;
        for n in 0..=frames {
            let input = eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(1600.0, 20000.0),
                )),
                ..eframe::egui::RawInput::default()
            };
            let started = Instant::now();
            let _ = egui_ctx.run(input, |c| {
                eframe::egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                    body(ui, &mut ctx);
                });
            });
            if n > 0 {
                total += started.elapsed().as_secs_f64() * 1000.0;
            }
        }
        total / f64::from(frames)
    };
    let devices_ms = frame_ms(&mut d, &mut state, &|ui, ctx| {
        for i in 0..40 {
            generic::section(ui, ctx, &devices.index(i), &[]);
        }
    });
    let widgets_ms = frame_ms(&mut d, &mut state, &|ui, ctx| {
        for i in 0..24 {
            generic::section(ui, ctx, &KeyPath::parse(&format!("bar.widgets.w{i}")), &[]);
        }
    });
    let all_ms = frame_ms(&mut d, &mut state, &|ui, ctx| pages::all(ui, ctx));
    let known = {
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let started = Instant::now();
        for i in 0..1000 {
            let p = devices.index(i % 40).key("match");
            let _ = crate::choices::choices(crate::choices::Source::RgbMatch, &p, &ctx.known());
            let _ = crate::choices::choices(crate::choices::Source::Wallpapers, &p, &ctx.known());
        }
        started.elapsed().as_secs_f64() * 1000.0 / 2000.0
    };
    // What a field costs besides drawing: its label (the SETTINGS lookups), the schema node, the
    // filter of its table.
    let schema = d.schema_arc();
    let fields = ["name", "backend", "host", "port", "match", "zone", "led_count", "rotation", "gamma", "x"];
    let started = Instant::now();
    for i in 0..1000 {
        let p = devices.index(i % 40).key(fields[i % fields.len()]);
        let _ = generic::label_of(&p);
        let _ = schema.node_at(&p, Some(d.user()));
        let _ = crate::choices::unused_fields(&devices.index(i % 40), d.effective_value(&devices.index(i % 40)));
    }
    // 1000 fields: the total in ms is the cost of one field in µs.
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    for i in 0..1000 {
        let _ = generic::label_of(&devices.index(i % 40).key(fields[i % fields.len()]));
    }
    let label_ms = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "label + node + filter: {total_ms:.1} ms for 1000 fields ({total_ms:.1} µs per field), of it the label: \
         {label_ms:.1} µs"
    );
    eprintln!(
        "frame with 40 devices: {devices_ms:.1} ms, with 24 widgets: {widgets_ms:.1} ms, All settings (folded): \
         {all_ms:.1} ms, one option list: {known:.3} ms"
    );
    assert!(!d.is_dirty());
}

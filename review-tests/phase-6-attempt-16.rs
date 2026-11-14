//! Review phase 6, attempt 16 (follow-up: findings of attempt 15, merged RGB device status).
//! Runs as `crates/settings/src/ui/review_p6a16.rs` with `#[cfg(test)] mod review_p6a16;` in
//! `ui/mod.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eframe::egui;

use crate::keypath::KeyPath;
use crate::ui::pages::{Page, Sub};
use crate::ui::test_support::{doc, render, shows, shows_part};
use crate::ui::widgets::{Ctx, Live, UiState};

/// Sets `path` to `value` the way a page does (`Ctx::set`).
fn set(d: &mut crate::document::Document, path: &str, value: toml::Value) {
    let path = KeyPath::parse(path);
    let _ = render(d, &mut UiState::default(), &Live::default(), |_, ctx| ctx.set(&path, value.clone()));
}

/// The subpages whose chip counts a change.
fn chips(d: &mut crate::document::Document, page: Page) -> Vec<&'static str> {
    let mut state = UiState::default();
    let live = Live::default();
    let ctx = Ctx { doc: d, state: &mut state, live: &live };
    page.subpages()
        .iter()
        .filter(|s| !super::kit::changed(&ctx, page, Some(&s.sub())).is_empty())
        .map(|s| s.id)
        .collect()
}

/// P6v15-M1, third consequence: the layout quick choice in a file without `[layout]` must not
/// put "1 changed" on "More options" (`doc.changes()` reports the new table `layout`).
#[test]
fn layout_quick_choice_in_a_new_table_marks_no_subpage() {
    // With the table in the file, the change is the key itself and lands nowhere.
    let mut d = doc("[layout]\ncycle = [\"bsp\"]\n");
    set(&mut d, "layout.default", toml::Value::String("columns".into()));
    assert_eq!(chips(&mut d, Page::Layout), Vec::<&str>::new());
    let mut d = doc("");
    set(&mut d, "layout.default", toml::Value::String("columns".into()));
    assert_eq!(chips(&mut d, Page::Layout), Vec::<&str>::new(), "new table [layout]");
}

/// A setting of a group of General, changed in a file without `[general]`, marks its subpage.
#[test]
fn general_change_in_a_new_table_marks_its_subpage() {
    let mut d = doc("[general]\nresize_delta = 40\n");
    set(&mut d, "general.focus_follows_mouse", toml::Value::Boolean(true));
    assert_eq!(chips(&mut d, Page::General), vec!["focus"]);
    let mut d = doc("");
    set(&mut d, "general.focus_follows_mouse", toml::Value::Boolean(true));
    assert_eq!(chips(&mut d, Page::General), vec!["focus"], "new table [general]");
}

/// `locate_group`: nested paths and list elements of a group key go to the group, unknown keys
/// to "More options", the table itself to the page.
#[test]
fn groups_locate_nested_paths() {
    let d = doc("");
    let general = |k: &str| Page::General.locate(&KeyPath::parse(k), &d).map(|s| s.id);
    assert_eq!(general("general"), None);
    assert_eq!(general("general.float_override"), Some("floating"));
    assert_eq!(general("general.float_override[0]"), Some("floating"));
    assert_eq!(general("general.focus_follows_mouse"), Some("focus"));
    assert_eq!(general("general.new_setting"), Some("more"));
    let daemon = |k: &str| Page::Daemon.locate(&KeyPath::parse(k), &d).map(|s| s.id);
    assert_eq!(daemon("daemon"), None);
    assert_eq!(daemon("daemon.tray_icon"), Some("tray"));
    // A key that only starts like a group key is not in the group.
    assert_eq!(general("general.focus_follows_mouse_extra"), Some("more"));
    assert_eq!(Page::Layout.locate(&KeyPath::parse("layout.default"), &d), None);
    assert_eq!(Page::Layout.locate(&KeyPath::parse("layout.cycle"), &d).map(|s| s.id), Some("cycle"));
}

/// The merged device status: the subpage shows the error itself, the cause and "Retry now"; a
/// device the FX service does not report has "No status", the explanation and no retry; the
/// tile has the mark and the status in words, "no status" for the unreported one.
#[test]
fn merged_device_status_on_subpage_and_tile() {
    use crate::device_layout::{Fetched, LiveData, LiveDevice};
    use crate::ui::rgb_status::text;
    use tessera_config::fx::RgbBackend;
    use tessera_rgb::{Activity, Problem};

    let gone = LiveDevice {
        name: "Cooler".into(),
        backend: RgbBackend::CorsairHydro,
        state: "failed".into(),
        led_count: Some(31),
        geometry: None,
        error: Some("no Corsair cooler found".into()),
        controller: None,
        problem: Some(Problem::NotFound),
        activity: Activity { since: Some(1), ..Activity::default() },
    };
    let live = Live {
        rgb: Some(Fetched {
            live: Ok(LiveData { devices: vec![gone], ..LiveData::default() }),
            local_monitors: Vec::new(),
        }),
        ..Live::default()
    };
    let text_toml = "[[rgb.devices]]\nname = \"Cooler\"\nbackend = \"corsair-hydro\"\n\
                     [[rgb.devices]]\nname = \"Strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n";
    let mut d = doc(text_toml);
    let devices = super::fx::devices;
    let open = |i: &str| UiState { sub: Some(Sub::item("device", i)), ..UiState::default() };

    let texts = render(&mut d, &mut open("0"), &live, devices);
    assert!(shows(&texts, "no Corsair cooler found"), "the error itself: {texts:?}");
    assert!(shows(&texts, "Not found") && shows(&texts, text::RETRY), "{texts:?}");
    assert!(shows_part(&texts, "the device or its settings – not Tessera"), "{texts:?}");

    let texts = render(&mut d, &mut open("1"), &live, devices);
    assert!(shows(&texts, text::UNKNOWN), "{texts:?}");
    assert!(shows(&texts, text::UNKNOWN_DETAILS), "{texts:?}");
    assert!(!shows(&texts, text::RETRY), "nothing to retry: {texts:?}");

    let texts = render(&mut d, &mut UiState::default(), &live, devices);
    assert!(shows_part(&texts, "Not found"), "{texts:?}");
    assert!(shows_part(&texts, "●"), "the mark on the tile: {texts:?}");
    assert!(shows_part(&texts, "no status"), "{texts:?}");
    assert!(!d.is_dirty());
}

/// P6v15-N3: the maximize button reacts to a click (the keyboard and accessibility path; the
/// mouse goes through the non-client messages on Windows) and the Enter key once focused.
#[test]
fn maximize_button_toggles_by_click_and_keyboard() {
    use std::sync::Arc;

    use tessera_common::autostart::{MemoryRunKey, Target};

    use super::chrome::FrameState;
    use crate::backend::config::{Layers, schema_json};
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};

    let ctx = super::test_support::themed(egui::Theme::Dark);
    let path = std::env::temp_dir().join(format!("tessera-settings-review-p6a16-{}.toml", std::process::id()));
    let disk = DiskState { path: path.clone(), text: String::new(), bom: false, fingerprint: Fingerprint::of(b"") };
    let document = Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()));
    let target = Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    };
    let autostart = crate::autostart::Autostart::new(Box::new(MemoryRunKey::default()), target);
    let startup = crate::ui::Startup { path, config_arg: None, document, load_error: None, page: None };
    let mut app = crate::ui::App::create(&ctx, startup, autostart);

    let mut run = |frame: FrameState, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
            events,
            ..egui::RawInput::default()
        };
        let mut max = None;
        let out = ctx.run(input, |c| {
            super::theme::follow(c);
            max = egui::TopBottomPanel::top("title-bar")
                .exact_height(super::theme::TITLE_BAR_HEIGHT)
                .show(c, |ui| app.title_bar(ui, frame))
                .inner
                .max_button;
            egui::CentralPanel::default().show(c, |_| {});
        });
        let maximized: Vec<bool> = out
            .viewport_output
            .values()
            .flat_map(|v| v.commands.iter())
            .filter_map(|c| match c {
                egui::ViewportCommand::Maximized(m) => Some(*m),
                _ => None,
            })
            .collect();
        (max.expect("the maximize button"), maximized)
    };
    let normal = FrameState { custom: true, maximized: false, max_hovered: false, max_pressed: false };
    let (max, _) = run(normal, Vec::new());
    let (_, _) = run(normal, Vec::new());
    let [press, release] = super::test_support::click(max.center());
    let _ = run(normal, press);
    let (_, cmds) = run(normal, release);
    assert_eq!(cmds, vec![true], "a click maximizes");
    let maximized = FrameState { maximized: true, ..normal };
    let [press, release] = super::test_support::click(max.center());
    let _ = run(maximized, press);
    let (_, cmds) = run(maximized, release);
    assert_eq!(cmds, vec![false], "a click restores");

    // Keyboard: Tab until the maximize button has the focus, then Enter.
    let key = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let mut focused = false;
    for _ in 0..40 {
        let _ = run(normal, vec![key(egui::Key::Tab, true), key(egui::Key::Tab, false)]);
        let rect = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).map(|r| r.rect);
        if rect == Some(max) {
            focused = true;
            break;
        }
    }
    assert!(focused, "the maximize button takes the keyboard focus");
    let (_, cmds) = run(normal, vec![key(egui::Key::Enter, true), key(egui::Key::Enter, false)]);
    assert_eq!(cmds, vec![true], "Enter maximizes");
}

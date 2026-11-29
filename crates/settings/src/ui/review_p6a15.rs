//! Review phase 6, attempt 15 (redesign: tiles and subpages, custom title bar, neutral import),
//! adopted from `review-tests/phase-6-attempt-15.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eframe::egui::Ui;

use crate::keypath::KeyPath;
use crate::ui::pages::{Page, Sub};
use crate::ui::test_support::{doc, render};
use crate::ui::widgets::{Ctx, Live, UiState};

fn autostart() -> crate::autostart::Autostart {
    use tessera_common::autostart::{MemoryRunKey, Target};
    let target = Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    };
    crate::autostart::Autostart::new(Box::new(MemoryRunKey::default()), target)
}

/// Draws `page` like `App::central` does (pages with a renderer of their own only).
fn draw(page: Page, ui: &mut Ui, ctx: &mut Ctx<'_>, autostart: &crate::autostart::Autostart) {
    use crate::ui::{bar, fx, hotkeys_page, monitors, pages, rules_page, updates};
    match page {
        Page::General => pages::general(ui, ctx),
        Page::Layout => pages::layout(ui, ctx),
        Page::Monitors => monitors::page(ui, ctx),
        Page::Rules => rules_page::page(ui, ctx),
        Page::Hotkeys => hotkeys_page::page(ui, ctx),
        Page::Appearance => pages::appearance(ui, ctx),
        Page::Bar => bar::page(ui, ctx),
        Page::Wallpaper => fx::wallpaper(ui, ctx),
        Page::Rgb => fx::rgb(ui, ctx),
        Page::Devices => fx::devices(ui, ctx),
        Page::DeviceLayout => fx::device_layout(ui, ctx),
        Page::Daemon => pages::daemon(ui, ctx, None, autostart),
        Page::Updates => updates::page(ui, ctx),
        Page::Credentials => crate::ui::credentials_page::page(ui, ctx),
        Page::Other => pages::other(ui, ctx),
        Page::All => pages::all(ui, ctx),
        Page::Advanced => {}
    }
}

/// Every setting the search finds: opening its page on the subpage `Page::locate` returns shows
/// the setting (the highlight is taken), as the search and the problem list do (`App::jump`).
#[test]
fn every_search_target_is_shown_where_locate_points() {
    let index = crate::ui::search::index(&crate::schema::Schema::new(crate::backend::config::schema_json()));
    let autostart = autostart();
    let mut missed = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for e in &index {
        if e.key.is_empty() || matches!(e.page, Page::Advanced | Page::All | Page::Other) {
            continue;
        }
        if !seen.insert((e.page, e.target.to_string())) {
            continue;
        }
        let mut d = doc("");
        let sub = e.page.locate(&e.target, &d);
        let mut state = UiState { sub: sub.clone(), highlight: Some(e.target.clone()), ..UiState::default() };
        let _ = render(&mut d, &mut state, &Live::default(), |ui, ctx| draw(e.page, ui, ctx, &autostart));
        assert!(!d.is_dirty(), "{}: drawing changed the document", e.target);
        // A whole section or table (`scratchpad`, `layouts`, `bar.widgets`) that is a subpage of
        // its own has no row to mark: landing on that subpage is right.
        let target = e.target.to_string();
        let own_subpage = e.page.subpages().iter().any(|d| d.keys.contains(&target.as_str()) && Some(d.sub()) == sub);
        if state.highlight.is_some() && !own_subpage && e.target.len() > 1 {
            missed.push(format!("{} -> {:?} / {:?}", e.target, e.page, sub.map(|s| s.id)));
        }
    }
    assert!(missed.is_empty(), "{} targets not shown where locate points: {}", missed.len(), missed.join(" | "));
}

/// The default layout is the quick choice on the page itself; `locate` must not send it to
/// "More options", which leaves it out (`LAYOUT_SHOWN`).
#[test]
fn the_default_layout_is_located_on_the_page() {
    let d = doc("");
    assert_eq!(Page::Layout.locate(&KeyPath::parse("layout.default"), &d), None);
}

/// Every static subpage of every page draws without changing the document, with values unset
/// and with some set.
#[test]
fn every_subpage_draws_without_changes() {
    let autostart = autostart();
    let texts = [
        "",
        "[layout]\ndefault = \"rows\"\n[border]\nenabled = true\nwidth = 3\n[bar]\nenabled = true\nposition = \"top\"\n\
         [wallpaper]\nenabled = true\n[rgb]\nenabled = true\n[[rgb.devices]]\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n\
         [[monitors]]\nname = \"A\"\n[[rules]]\nexe = \"x.exe\"\nfloat = true\n[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n",
    ];
    for text in texts {
        for page in Page::ALL {
            if page == Page::Advanced {
                continue;
            }
            let subs = std::iter::once(None).chain(page.subpages().iter().map(|s| Some(s.sub())));
            for sub in subs {
                let mut d = doc(text);
                let mut state = UiState { sub: sub.clone(), ..UiState::default() };
                let drawn = render(&mut d, &mut state, &Live::default(), |ui, ctx| draw(page, ui, ctx, &autostart));
                assert!(!d.is_dirty(), "{page:?} {sub:?} with {text:?}: drawing changed the document");
                for t in &drawn {
                    assert!(!crate::strings::names_other_programs(t), "{page:?} {sub:?}: {t:?}");
                }
            }
        }
    }
}

/// A quick choice writes its key once (one undo step brings the old state back) and a switch on
/// a tile writes only its own key.
#[test]
fn quick_choice_and_switch_tile_write_one_key_in_one_step() {
    use crate::ui::test_support as t;
    use eframe::egui;
    let ctx = t::themed(egui::Theme::Dark);
    let mut d = doc("");
    let mut state = UiState::default();
    let live = Live::default();
    let frame = |events: Vec<egui::Event>, d: &mut crate::document::Document, state: &mut UiState| {
        t::frame(&ctx, events, |ui| {
            let mut c = Ctx { doc: &mut *d, state: &mut *state, live: &live };
            crate::ui::pages::layout(ui, &mut c);
        })
    };
    let out = frame(Vec::new(), &mut d, &mut state);
    let _ = out;
    let out = frame(Vec::new(), &mut d, &mut state);
    let texts = t::drawn_texts(&out);
    let (_, _, rect) = texts.iter().find(|(s, _, _)| s == "Columns").expect("the Columns tile");
    let [press, release] = t::click(rect.center());
    let _ = frame(press, &mut d, &mut state);
    let _ = frame(release, &mut d, &mut state);
    assert_eq!(
        d.user_value(&KeyPath::parse("layout.default")).and_then(|v| v.as_str().map(str::to_owned)).as_deref(),
        Some("columns")
    );
    assert_eq!(
        d.user_value(&KeyPath::parse("layout")).and_then(|v| v.as_table().map(toml::Table::len)),
        Some(1),
        "only the layout"
    );
    d.undo();
    assert!(!d.is_dirty(), "one undo step");
    let _ = Sub::of("x");
}

/// Leaf paths of `v` below `at` (tables and tables in arrays; not the scalars of arrays).
fn leaves(v: &toml::Value, at: &KeyPath, out: &mut Vec<KeyPath>) {
    match v {
        toml::Value::Table(t) => {
            for (k, v) in t {
                leaves(v, &at.key(k), out);
            }
        }
        toml::Value::Array(a) if a.iter().all(toml::Value::is_table) && !a.is_empty() => {
            for (i, v) in a.iter().enumerate() {
                leaves(v, &at.index(i), out);
            }
        }
        _ => out.push(at.clone()),
    }
}

/// A jump from the problem list to a concrete setting (with list indexes and table names) opens
/// the page and subpage that show it.
#[test]
fn problem_jumps_to_concrete_settings_land_on_them() {
    let text = r#"
[general]
resize_delta = 30
slow_start_delay_ms = 5
[layout]
default = "rows"
container_padding = 4
[border]
width = 3
[bar]
enabled = true
position = "top"
height = 30
[wallpaper]
enabled = true
fps = 30
[rgb]
enabled = true
brightness = 0.5
[[rgb.devices]]
backend = "wled"
host = "10.0.0.2"
[[monitors]]
name = "A"
[[rules]]
exe = "x.exe"
action = "float"
[hotkeys.modes.resize]
enter = "alt+r"
[daemon]
log_level = "debug"
[update]
channel = "prerelease"
[scratchpad]
width = 0.5
"#;
    let autostart = autostart();
    let mut paths = Vec::new();
    leaves(&toml::Value::Table(toml::from_str(text).unwrap()), &KeyPath::root(), &mut paths);
    let mut missed = Vec::new();
    for path in paths {
        let mut d = doc(text);
        let page = Page::for_path(&path);
        let sub = page.locate(&path, &d);
        let mut state = UiState { sub: sub.clone(), highlight: Some(path.clone()), ..UiState::default() };
        let _ = render(&mut d, &mut state, &Live::default(), |ui, ctx| draw(page, ui, ctx, &autostart));
        assert!(!d.is_dirty(), "{path}: drawing changed the document");
        if state.highlight.is_some() {
            missed.push(format!("{path} -> {page:?} / {:?}", sub.map(|s| (s.id, s.item))));
        }
    }
    assert!(missed.is_empty(), "{} not shown: {}", missed.len(), missed.join(" | "));
}

/// The Updates quick choice that changes two keys is one undo step, like the other quick choices
/// (`bar::set_placement`, `fx::set_wallpaper_cover` and the RGB choice join their edits).
#[test]
fn update_choice_is_one_undo_step() {
    use crate::ui::updates::{Offer, choose};
    let live = Live::default();
    let mut d = doc("[update]\nenabled = false\n");
    let mut state = UiState::default();
    {
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        choose(&mut ctx, Offer::Prereleases);
    }
    assert_eq!(d.user_value(&KeyPath::parse("update.channel")).and_then(|v| v.as_str()), Some("prerelease"));
    assert_eq!(d.user_value(&KeyPath::parse("update.enabled")), None);
    d.undo();
    assert_eq!(d.user_value(&KeyPath::parse("update.enabled")), Some(&toml::Value::Boolean(false)), "one step back");
    assert_eq!(
        d.user_value(&KeyPath::parse("update.channel")),
        None,
        "one step back: {:?}",
        d.user_value(&KeyPath::parse("update"))
    );
}

/// The Bar quick choice: Bottom writes only `position` (the bar is on by default), Off only
/// `enabled`; each is one undo step.
#[test]
fn bar_choice_writes_only_what_differs() {
    use crate::ui::bar::{Placement, set_placement};
    let live = Live::default();
    let mut d = doc("");
    let mut state = UiState::default();
    {
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_placement(&mut ctx, Placement::Bottom);
    }
    assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")), None);
    assert_eq!(d.user_value(&KeyPath::parse("bar.position")).and_then(|v| v.as_str()), Some("bottom"));
    {
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_placement(&mut ctx, Placement::Off);
    }
    assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")), Some(&toml::Value::Boolean(false)));
    d.undo();
    assert_eq!(d.user_value(&KeyPath::parse("bar.enabled")), None);
    d.undo();
    assert!(!d.is_dirty());
}

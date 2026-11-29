//! Review phase 6, attempt 10 (`docs/reviews/phase-6-attempt-10.md`), taken over from
//! `review-tests/phase-6-attempt-10-pages.rs`: every page is drawn for one rich configuration,
//! and drawing changes nothing in the document. With `TESSERA_REVIEW_DUMP` set to a folder (and
//! `TESSERA_REVIEW_LABEL` to a name for the version) the texts of every page are also written
//! there, to compare two versions: a control that a page lost would be missing afterwards.
//! Headless: no service, no window, nothing is written but the dump files.

#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;

use super::test_support::{doc, render};
use super::widgets::{Ctx, Live, UiState};
use super::{bar, desktop_icons, device_layout, fx, hotkeys_page, monitors, pages, rules_page, widget_editor};
use crate::keypath::KeyPath;

const RICH: &str = "[general]\nresize_delta = 40\n\
    [[monitors]]\nname = \"left\"\nworkspaces = [{ name = \"1\" }, { name = \"web\" }]\n\
    [bar]\nenabled = true\nmonitors = [0, \"left\", \"primary\"]\nleft = [\"workspaces\"]\nright = [\"clock\", \"disk\"]\n\
    [bar.widgets.disk]\ntype = \"disk\"\npath = \"D:\\\\\"\n\
    [[bar.overrides]]\nmonitors = [1]\nheight = 24\n\
    [[rules]]\nexe = \"code.exe\"\nmonitor = 1\nworkspace = \"web\"\n\
    [[rules]]\nclass = \"Chrome_WidgetWin_1\"\naction = \"float\"\n\
    [hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\
    [hotkeys.bindings.\"alt+p\"]\ndefault = \"retile\"\napps = { \"code.exe\" = \"pass\" }\n\
    [hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\nh = \"resize left\"\n\
    [wallpaper]\nenabled = true\n[[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"aurora\"\n\
    [[wallpaper.schedule]]\nfrom = \"08:00\"\nto = \"18:00\"\nplaylist = [\"aurora\", \"plasma\"]\ninterval_minutes = 10\n\
    [wallpaper.scenes.lake]\nbackground = \"aurora\"\n\
    [[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [1]\n\
    [desktop_icons]\nopacity = 0.8\n\
    [rgb]\nenabled = true\nsample_monitor = 1\n\
    [[rgb.devices]]\nname = \"cooler\"\nbackend = \"corsair-hydro\"\nmatch = \"1b1c:0c17\"\n\
    [[rgb.devices]]\nname = \"board\"\nbackend = \"gigabyte-fusion2\"\nzone = \"d_led1\"\nled_count = 30\n\
    [[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nled_count = 60\n\
    [[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\n";

type PageFn = fn(&mut eframe::egui::Ui, &mut Ctx<'_>);
/// A page view: its name, the page's drawing, the page, a setting to open (the subpage that
/// shows it opens, as a jump from the search or the problem list does), a subpage to open (its
/// id).
type Case = (&'static str, PageFn, pages::Page, Option<&'static str>, Option<&'static str>);

fn state(doc: &crate::document::Document, page: pages::Page, open: Option<&str>, sub: Option<&'static str>) -> UiState {
    let highlight = open.map(KeyPath::parse);
    let located = highlight.as_ref().and_then(|h| page.locate(h, doc));
    UiState { highlight, sub: sub.map(pages::Sub::of).or(located), ..UiState::default() }
}

/// The drawing of the pages that need nothing but the page context.
fn draw_of(page: pages::Page) -> Option<PageFn> {
    use pages::Page as P;
    Some(match page {
        P::General => pages::general,
        P::Layout => pages::layout,
        P::Monitors => monitors::page,
        P::Rules => rules_page::page,
        P::Hotkeys => hotkeys_page::page,
        P::Appearance => pages::appearance,
        P::Bar => bar::page,
        P::Wallpaper => fx::wallpaper,
        P::Rgb => fx::rgb,
        P::Devices => fx::devices,
        P::DeviceLayout => fx::device_layout,
        P::Updates => super::updates::page,
        P::Credentials => super::credentials_page::page,
        P::All => pages::all,
        P::Other => pages::other,
        P::Daemon | P::Advanced => return None,
    })
}

/// Every page and every subpage of which there is only one draws something and changes
/// nothing, with an empty file and with a rich one.
#[test]
fn every_subpage_renders_without_changes() {
    let live = Live::default();
    for text in ["", RICH] {
        for page in pages::Page::ALL {
            let Some(draw) = draw_of(page) else { continue };
            let subs = std::iter::once(None).chain(page.subpages().iter().map(|d| Some(d.sub())));
            for sub in subs {
                let mut d = doc(text);
                let mut st = UiState { sub: sub.clone(), ..UiState::default() };
                let texts = render(&mut d, &mut st, &live, draw);
                assert!(!d.is_dirty(), "{page:?} {sub:?}: rendering changes nothing");
                assert!(!texts.is_empty(), "{page:?} {sub:?}: the page shows something");
                let named: Vec<&String> = texts.iter().filter(|t| crate::strings::names_other_programs(t)).collect();
                assert!(named.is_empty(), "{page:?} {sub:?}: names another program: {named:?}");
                if let Some(sub) = &sub {
                    let title = page.sub_title(sub, &d);
                    assert!(texts.contains(&title), "{page:?} {sub:?}: the title {title:?} is shown: {texts:?}");
                }
            }
        }
    }
}

#[test]
fn every_page_renders_without_changes() {
    let dump = std::env::var("TESSERA_REVIEW_DUMP").ok();
    let label = std::env::var("TESSERA_REVIEW_LABEL").unwrap_or_else(|_| "now".into());
    let live = Live::default();
    use pages::Page as P;
    let cases: Vec<Case> = vec![
        ("general", pages::general, P::General, None, None),
        ("general-more", pages::general, P::General, Some("general.slow_start_delay_ms"), None),
        ("general-focus", pages::general, P::General, Some("general.mouse_follows_focus"), None),
        ("layout", pages::layout, P::Layout, None, None),
        ("layout-gaps", pages::layout, P::Layout, Some("layout.container_padding"), None),
        ("layout-custom", pages::layout, P::Layout, Some("layouts"), None),
        ("appearance", pages::appearance, P::Appearance, None, None),
        ("monitors", monitors::page, P::Monitors, Some("monitors[0].name"), None),
        ("rules", rules_page::page, P::Rules, Some("rules[0].exe"), None),
        ("rules-1", rules_page::page, P::Rules, Some("rules[1].class"), None),
        ("hotkeys", hotkeys_page::page, P::Hotkeys, None, None),
        ("hotkeys-mode", hotkeys_page::page, P::Hotkeys, Some("hotkeys.modes.resize.enter"), None),
        ("bar", bar::page, P::Bar, None, None),
        ("bar-override", bar::page, P::Bar, Some("bar.overrides[0].height"), None),
        ("wallpaper", fx::wallpaper, P::Wallpaper, None, None),
        ("wallpaper-scenes", fx::wallpaper, P::Wallpaper, None, Some("scenes")),
        ("wallpaper-widgets", fx::wallpaper, P::Wallpaper, None, Some("widgets")),
        ("wallpaper-options", fx::wallpaper, P::Wallpaper, Some("wallpaper.schedule[0].from"), Some("options")),
        ("wallpaper-icons", fx::wallpaper, P::Wallpaper, None, Some(fx::WALLPAPER_ICONS)),
        ("widgets", widget_editor::editor, P::Wallpaper, None, None),
        ("desktop-icons", desktop_icons::editor, P::Wallpaper, None, None),
        ("rgb", fx::rgb, P::Rgb, None, None),
        ("rgb-cooler", fx::devices, P::Devices, Some("rgb.devices[0].match"), None),
        ("rgb-board", fx::devices, P::Devices, Some("rgb.devices[1].zone"), None),
        ("rgb-strip", fx::devices, P::Devices, Some("rgb.devices[2].host"), None),
        ("rgb-layout", fx::device_layout, P::DeviceLayout, None, None),
        ("layout-editor", device_layout::editor, P::DeviceLayout, None, None),
        ("updates", super::updates::page, P::Updates, None, None),
        ("all", pages::all, P::All, None, None),
        ("all-rgb", pages::all, P::All, Some("rgb.devices[2].led_count"), None),
        ("other", pages::other, P::Other, None, None),
    ];
    for (name, draw, page, open, tab) in cases {
        let mut d = doc(RICH);
        let mut st = state(&d, page, open, tab);
        let page = draw;
        let texts = render(&mut d, &mut st, &live, page);
        assert!(!d.is_dirty(), "{name}: rendering changes nothing");
        assert!(!texts.is_empty(), "{name}: the page shows something");
        let named: Vec<&String> = texts.iter().filter(|t| crate::strings::names_other_programs(t)).collect();
        assert!(named.is_empty(), "{name}: names another program: {named:?}");
        let Some(dir) = &dump else { continue };
        let mut out = String::new();
        for t in &texts {
            let _ = writeln!(out, "{}", t.replace('\n', "\\n"));
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("{label}-{name}.txt")), out).unwrap();
    }
}

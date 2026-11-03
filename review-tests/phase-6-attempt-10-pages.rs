//! Review phase 6, attempt 10 (`docs/reviews/phase-6-attempt-10.md`): the texts every page shows
//! for one rich configuration, written to files, to compare the pages before and after the Scry
//! look (`383b8dc` against `96ef94a`): a control that a page lost would be missing afterwards.
//!
//! The file compiles against both versions. To run: copy to
//! `crates/settings/src/ui/review_p6a10_pages.rs`, add `#[cfg(test)] mod review_p6a10_pages;`
//! next to `mod review_p6a9;` in `crates/settings/src/ui/mod.rs`, set `TESSERA_REVIEW_DUMP` to a
//! folder and `TESSERA_REVIEW_LABEL` to a name for the version, then
//! `cargo +1.97.0 test -p tessera-settings --lib ui::review_p6a10_pages`. Remove both afterwards.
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

fn state(open: Option<&str>, tab: Option<fx::WallpaperTab>, rgb: Option<fx::RgbTab>) -> UiState {
    let mut s = UiState { highlight: open.map(KeyPath::parse), ..UiState::default() };
    if let Some(t) = tab {
        s.wallpaper_tab = t;
    }
    if let Some(t) = rgb {
        s.rgb_tab = t;
    }
    s
}

#[test]
fn dump_the_texts_of_every_page() {
    let Ok(dir) = std::env::var("TESSERA_REVIEW_DUMP") else { return };
    let label = std::env::var("TESSERA_REVIEW_LABEL").unwrap_or_else(|_| "now".into());
    let live = Live::default();
    let cases: Vec<(&str, PageFn, Option<&str>, Option<fx::WallpaperTab>, Option<fx::RgbTab>)> = vec![
        ("general", pages::general, None, None, None),
        ("general-more", pages::general, Some("general.mouse_follows_focus"), None, None),
        ("layout", pages::layout, None, None, None),
        ("appearance", pages::appearance, None, None, None),
        ("monitors", monitors::page, Some("monitors[0].name"), None, None),
        ("rules", rules_page::page, Some("rules[0].exe"), None, None),
        ("rules-1", rules_page::page, Some("rules[1].class"), None, None),
        ("hotkeys", hotkeys_page::page, None, None, None),
        ("hotkeys-mode", hotkeys_page::page, Some("hotkeys.modes.resize.enter"), None, None),
        ("bar", bar::page, None, None, None),
        ("bar-override", bar::page, Some("bar.overrides[0].height"), None, None),
        ("wallpaper", fx::wallpaper, None, None, None),
        ("wallpaper-scenes", fx::wallpaper, None, Some(fx::WallpaperTab::Scenes), None),
        ("wallpaper-widgets", fx::wallpaper, None, Some(fx::WallpaperTab::Widgets), None),
        ("wallpaper-options", fx::wallpaper, Some("wallpaper.schedule[0].from"), Some(fx::WallpaperTab::Options), None),
        ("wallpaper-icons", fx::wallpaper, None, Some(fx::WallpaperTab::DesktopIcons), None),
        ("widgets", widget_editor::editor, None, None, None),
        ("desktop-icons", desktop_icons::editor, None, None, None),
        ("rgb", fx::rgb, None, None, None),
        ("rgb-cooler", fx::rgb, Some("rgb.devices[0].match"), None, None),
        ("rgb-board", fx::rgb, Some("rgb.devices[1].zone"), None, None),
        ("rgb-strip", fx::rgb, Some("rgb.devices[2].host"), None, None),
        ("rgb-layout", fx::rgb, None, None, Some(fx::RgbTab::Layout)),
        ("layout-editor", device_layout::editor, None, None, None),
        ("all", pages::all, None, None, None),
        ("all-rgb", pages::all, Some("rgb.devices[2].led_count"), None, None),
        ("other", pages::other, None, None, None),
    ];
    for (name, page, open, tab, rgb) in cases {
        let mut d = doc(RICH);
        let mut st = state(open, tab, rgb);
        let texts = render(&mut d, &mut st, &live, page);
        assert!(!d.is_dirty(), "{name}: rendering changes nothing");
        let mut out = String::new();
        for t in &texts {
            let _ = writeln!(out, "{}", t.replace('\n', "\\n"));
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("{label}-{name}.txt")), out).unwrap();
    }
}

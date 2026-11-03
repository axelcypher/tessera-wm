//! The picture-in-picture example of `docs/configuration.md` (P8v8-N2 of the phase 8 review,
//! attempt 8): read from the documentation itself and evaluated together with the community
//! rules of the browsers (copied from komorebi's `applications.json` of 2026-10-15), it floats the
//! picture-in-picture windows of Chrome, Edge and Firefox, also when the browser makes them tool
//! windows, and leaves their other windows alone.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use tessera_config::community;
use tessera_core::WindowInfo;
use tessera_core::rules::{ClassifyOptions, Eligibility, Rule, RuleSet, classify};

/// The community entries of the browsers, as in the community file.
const BROWSERS: &str = r##"{
    "Google Chrome": {"tray_and_multi_window": [{"kind": "Exe", "id": "chrome.exe", "matching_strategy": "Equals"}]},
    "Microsoft Edge": {"ignore": [[{"kind": "Exe", "id": "msedge.exe", "matching_strategy": "Equals"},
                                   {"kind": "Class", "id": "Chrome_WidgetWin_2", "matching_strategy": "Equals"}]]},
    "Mozilla Firefox": {
        "ignore": [{"kind": "Class", "id": "MozillaDialogClass", "matching_strategy": "Equals"},
                   {"kind": "Class", "id": "MozillaTaskbarPreviewClass", "matching_strategy": "Legacy"},
                   [{"kind": "Title", "id": "Picture-in-Picture", "matching_strategy": "Equals"},
                    {"kind": "Exe", "id": "firefox.exe", "matching_strategy": "Equals"}]],
        "tray_and_multi_window": [{"kind": "Exe", "id": "firefox.exe", "matching_strategy": "Equals"}]
    }
}"##;

/// The rules of the example (the TOML block of `docs/configuration.md` with the
/// picture-in-picture rules).
fn example_rules() -> Vec<Rule> {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/configuration.md")).unwrap();
    let block = doc
        .split("```toml")
        .skip(1)
        .filter_map(|b| b.split("```").next())
        .find(|b| b.contains("Picture in picture"))
        .expect("the example in docs/configuration.md");
    let config = tessera_config::parse_str(block, "example").unwrap();
    let rules = config.rules;
    assert_eq!(rules.len(), 3, "the two picture-in-picture rules and the Teams rule");
    rules
}

fn window(exe: &str, class: &str, title: &str) -> WindowInfo {
    let mut w = WindowInfo { exe: exe.into(), class: class.into(), title: title.into(), ..WindowInfo::default() };
    (w.flags.visible, w.flags.caption, w.flags.resizable) = (true, true, true);
    w
}

/// A picture-in-picture window: no caption, a popup, and maybe a tool window.
fn pip(exe: &str, class: &str, title: &str) -> WindowInfo {
    let mut w = window(exe, class, title);
    (w.flags.caption, w.flags.popup, w.flags.tool_window, w.flags.topmost) = (false, true, true, true);
    w
}

#[test]
fn the_picture_in_picture_example_floats_the_windows_of_chrome_edge_and_firefox() {
    let community = community::compile(BROWSERS, &[]).unwrap();
    let rules = example_rules();
    let rs = RuleSet::with_base(Arc::clone(&community.layer), &rules).unwrap();
    let floats = |w: &WindowInfo| {
        let o = rs.evaluate(w);
        (classify(w, &o, ClassifyOptions::default()), o.sticky, o.geometry.is_some())
    };
    for w in [
        pip("chrome.exe", "Chrome_WidgetWin_1", "Picture in picture"),
        pip("msedge.exe", "Chrome_WidgetWin_1", "Picture in picture"),
        pip("firefox.exe", "MozillaDialogClass", "Picture-in-Picture"),
    ] {
        assert_eq!(floats(&w), (Eligibility::Float, true, true), "{} {:?}", w.exe, w.title);
    }
    // Without the class (the rule only by title, as in the earlier example), Firefox's window
    // stays ignored by the community's class `ignore`.
    let by_title = [Rule { exe: None, class: None, ..rules[1].clone() }];
    let rs_title = RuleSet::with_base(Arc::clone(&community.layer), &by_title).unwrap();
    let firefox = pip("firefox.exe", "MozillaDialogClass", "Picture-in-Picture");
    assert!(matches!(
        classify(&firefox, &rs_title.evaluate(&firefox), ClassifyOptions::default()),
        Eligibility::Ignore(_)
    ));
    // The browsers' other windows: main windows are tiled, Firefox's dialogs stay ignored.
    for w in [
        window("chrome.exe", "Chrome_WidgetWin_1", "New Tab - Google Chrome"),
        window("firefox.exe", "MozillaWindowClass", "Mozilla Firefox"),
    ] {
        assert_eq!(floats(&w).0, Eligibility::Tile, "{}", w.exe);
    }
    let dialog = window("firefox.exe", "MozillaDialogClass", "Library");
    assert!(matches!(floats(&dialog).0, Eligibility::Ignore(_)));
}

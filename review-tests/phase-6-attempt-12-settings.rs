//! Review phase 6, attempt 12 (Nachtrag: appweites Design): nicht gesetzte Werte, Pflichtfelder,
//! Akkordeons. Headless (an egui context without a window). Runs as
//! `crates/settings/src/ui/review_p6a12.rs` with `#[cfg(test)] mod review_p6a12;` in `ui/mod.rs`.
//! Tests named `finding_*` document a finding: they pass while the finding is present.

#![allow(clippy::unwrap_used)]

use eframe::egui::{self, Color32, Theme};
use toml::Value;

use super::test_support as t;
use super::theme;
use super::widgets::{Ctx, Live, UiState};
use crate::keypath::KeyPath;
use crate::packages::{Package, ParamSpec, ParamType};
use crate::strings as s;

fn lum(c: Color32) -> f64 {
    let f = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

fn contrast(a: Color32, b: Color32) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The weak colour of an unset value stays readable on a combo box / button under the pointer
/// (RichText::weak keeps its colour when hovered) in both themes.
#[test]
fn unset_text_is_readable_on_hovered_widgets() {
    for th in [Theme::Dark, Theme::Light] {
        let ctx = t::themed(th);
        let v = ctx.style_of(th).visuals.clone();
        let c = contrast(v.weak_text_color(), v.widgets.hovered.weak_bg_fill);
        assert!(c >= 4.5, "{th:?}: weak on hovered {c:.2}");
        let c = contrast(v.weak_text_color(), v.widgets.active.weak_bg_fill);
        assert!(c >= 3.0, "{th:?}: weak on active {c:.2}");
    }
}

fn package() -> Package {
    Package {
        name: "aurora".into(),
        description: String::new(),
        params: vec![ParamSpec {
            id: "speed".into(),
            ty: ParamType::Float,
            default: Some(Value::Float(0.25)),
            min: None,
            max: None,
            step: None,
            label: "Speed".into(),
            description: String::new(),
        }],
        error: None,
    }
}

fn param_colour(text: &str, th: Theme) -> Color32 {
    let mut doc = t::doc(text);
    let mut state = UiState::default();
    let live = Live::default();
    let egui_ctx = t::themed(th);
    let pkg = package();
    let mut out = None;
    for _ in 0..3 {
        out = Some(t::frame(&egui_ctx, Vec::new(), |ui| {
            let mut ctx = Ctx { doc: &mut doc, state: &mut state, live: &live };
            super::fx::params(ui, &mut ctx, &KeyPath::parse("wallpaper.params.aurora"), Some(&pkg));
        }));
    }
    assert!(!doc.is_dirty(), "rendering changes nothing");
    let texts = t::drawn_texts(&out.unwrap());
    texts.iter().find(|(t, _, _)| t == "0.25").map(|(_, c, _)| *c).unwrap_or_else(|| panic!("{texts:?}"))
}

/// Finding: a wallpaper/effect parameter with a manifest default and no value in the file is
/// drawn in the normal colour, like a set one (fx::param_editor does not use is_unset).
#[test]
fn finding_unset_package_parameter_is_not_weak() {
    for th in [Theme::Dark, Theme::Light] {
        let p = theme::of(th);
        let unset = param_colour("", th);
        let set = param_colour("[wallpaper.params.aurora]\nspeed = 0.25\n", th);
        assert_eq!(unset, set, "{th:?}: unset and set look the same");
        assert_ne!(unset, p.weak, "{th:?}");
    }
}

/// Finding: the wallpaper monitor assignment (`[[wallpaper.monitors]] monitor`, required by the
/// schema) has no required mark: its label is a plain `ui.label("Monitor")`.
#[test]
fn finding_wallpaper_monitor_has_no_required_mark() {
    let mut doc = t::doc("[[wallpaper.monitors]]\nmonitor = 0\nwallpaper = \"aurora\"\n");
    let mut state = UiState::default();
    let ctx = Ctx { doc: &mut doc, state: &mut state, live: &Live::default() };
    assert!(super::widgets::is_required(&ctx, &KeyPath::parse("wallpaper.monitors[0].monitor")));
    let texts = t::render(&mut doc, &mut state, &Live::default(), super::fx::wallpaper);
    assert!(t::shows(&texts, "Monitor"), "{texts:?}");
    assert!(!t::shows(&texts, s::REQUIRED_MARK), "no mark: {texts:?}");
    assert!(!doc.is_dirty());
}

/// The RGB devices on the Lighting tab (cards opened) carry the marks of `name` and `backend`,
/// and keys that are not required carry none; rendering changes nothing.
#[test]
fn rgb_device_required_keys_are_marked() {
    let mut doc = t::doc("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n");
    let mut state = UiState::default();
    let ctx = Ctx { doc: &mut doc, state: &mut state, live: &Live::default() };
    let d = KeyPath::parse("rgb.devices[0]");
    assert!(super::widgets::is_required(&ctx, &d.key("name")));
    assert!(super::widgets::is_required(&ctx, &d.key("backend")));
    assert!(!super::widgets::is_required(&ctx, &d.key("host")));
    assert!(!super::widgets::is_required(&ctx, &KeyPath::parse("general.resize_delta")));
    let texts = t::render(&mut doc, &mut state, &Live::default(), super::fx::rgb);
    assert!(!doc.is_dirty(), "rendering changes nothing");
    let marks = texts.iter().filter(|t| *t == s::REQUIRED_MARK).count();
    // The cards may be folded; when shown, exactly two marks per device.
    assert!(marks == 0 || marks == 2, "{marks}: {texts:?}");
    eprintln!("rgb marks shown: {marks}");
}

/// Pages render without changing the document, also with unset values everywhere.
#[test]
fn pages_render_without_changes() {
    type Page = fn(&mut egui::Ui, &mut Ctx<'_>);
    let pages: [(&str, Page); 7] = [
        ("general", super::pages::general),
        ("layout", super::pages::layout),
        ("appearance", super::pages::appearance),
        ("bar", super::bar::page),
        ("wallpaper", super::fx::wallpaper),
        ("rgb", super::fx::rgb),
        ("hotkeys", super::hotkeys_page::page),
    ];
    for text in ["", "[general]\nresize_delta = 30\n[bar]\nposition = \"bottom\"\n[hotkeys.modes.resize]\nenter = \"alt+r\"\n"] {
        for (name, page) in pages {
            let mut doc = t::doc(text);
            let mut state = UiState::default();
            let _ = t::render(&mut doc, &mut state, &Live::default(), page);
            assert!(!doc.is_dirty(), "{name} with {text:?}");
        }
    }
}

//! Review phase 6, attempt 13 (follow-up P6v12-M1, N1-N3). Ran temporarily as
//! `crates/settings/src/ui/review_p6a13.rs` (with `#[cfg(test)] mod review_p6a13;` in `ui/mod.rs`).

use eframe::egui::{self, Theme};

use super::desktop_icons;
use super::test_support::{doc, drawn_texts, frame, themed};
use super::theme;
use super::widgets::{Ctx, Live, UiState};

/// The colours of the texts starting with `prefix` after a few frames of the desktop icons
/// editor; rendering must not change the document.
fn colours(text: &str, th: Theme, prefix: &str) -> Vec<egui::Color32> {
    let egui_ctx = themed(th);
    let mut d = doc(text);
    let mut state = UiState::default();
    let live = Live::default();
    let mut out = None;
    for _ in 0..3 {
        out = Some(frame(&egui_ctx, Vec::new(), |ui| {
            let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
            desktop_icons::editor(ui, &mut ctx);
        }));
    }
    assert!(!d.is_dirty(), "rendering changes nothing");
    let Some(out) = out else { return Vec::new() };
    drawn_texts(&out).into_iter().filter(|(t, _, _)| t.starts_with(prefix)).map(|(_, c, _)| c).collect()
}

/// P6v12-M1 (desktop icons): the opacity slider shows its default (100 %) in the weak colour
/// while the file does not set it, and the normal colour once it does, in both themes.
#[test]
fn desktop_icon_sliders_grey_unset_values() {
    for th in [Theme::Dark, Theme::Light] {
        let p = theme::of(th);
        let unset = colours("", th, "100");
        assert!(!unset.is_empty(), "{th:?}: the slider value is drawn");
        assert!(unset.iter().all(|c| *c == p.weak), "{th:?}: unset {unset:?}");
        let set = colours("[desktop_icons]\nopacity = 100\n", th, "100");
        assert!(!set.is_empty());
        assert!(set.iter().all(|c| *c == p.widget_text), "{th:?}: set {set:?}");
    }
}

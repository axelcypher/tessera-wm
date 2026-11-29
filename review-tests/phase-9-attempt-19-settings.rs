//! Review tests of phase 9 (addendum "credentials from standard paths"), attempt 19: the masked
//! field of "Store value…" (P9v18-N5).
//!
//! Written by the independent reviewer against commit `d534e8a`; product code unchanged.
//! Adoption: as `crates/settings/src/ui/review_p9a19_ui.rs`, hooked into `credentials_page.rs`
//! with `#[cfg(test)] #[path = "review_p9a19_ui.rs"] mod review_p9a19_ui;` (it uses the private
//! `page` and `value_id`).

#![allow(clippy::unwrap_used)]

use super::*;
use crate::document::Document;
use crate::ui::test_support::{doc, frame, themed};
use crate::ui::widgets::{Live, UiState};

fn draw(egui_ctx: &egui::Context, d: &mut Document, state: &mut UiState, events: Vec<egui::Event>) {
    let live = Live::default();
    let _ = frame(egui_ctx, events, |ui| {
        let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
        page(ui, &mut ctx);
    });
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

fn open(target: &str) -> UiState {
    UiState {
        credential_input: Some(CredentialInput {
            target: target.into(),
            purpose: "Updates".into(),
            value: SecretValue::default(),
        }),
        ..UiState::default()
    }
}

/// While typing, no earlier state of the value is kept (several edits, a backspace).
///
/// Finding P9v19-N1: Enter does not store. The field gives up the focus on Enter, the dialog asks
/// for it again at once (`focused().is_none()` → `request_focus`), and only then checks
/// `field.lost_focus()`, which is false by then. The test asserts the current behaviour; it
/// changes when the finding is fixed (then Enter must close the dialog with
/// `Action::StoreCredential` and remove the field's state).
#[test]
fn finding_enter_does_not_store() {
    let target = "latinum/github/releases";
    let egui_ctx = themed(egui::Theme::Dark);
    let mut d = doc("");
    let mut state = open(target);
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    for part in ["s3", "cr", "et!"] {
        draw(&egui_ctx, &mut d, &mut state, vec![egui::Event::Text(part.into())]);
        let undoer = egui::TextEdit::load_state(&egui_ctx, value_id(target)).unwrap().undoer();
        assert!(!undoer.is_in_flux());
        assert_eq!(format!("{undoer:?}"), "Undoer { undo count: 0, redo count: 0 }");
    }
    draw(&egui_ctx, &mut d, &mut state, vec![key(egui::Key::Backspace)]);
    let expected: Vec<u8> = "s3cret".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(state.credential_input.as_ref().unwrap().value.utf16le(), expected);
    assert!(!format!("{state:?}").contains("s3cret"));
    for _ in 0..3 {
        draw(&egui_ctx, &mut d, &mut state, vec![key(egui::Key::Enter)]);
    }
    assert!(state.credential_input.is_some(), "Enter leaves the dialog open (finding P9v19-N1)");
    assert!(
        !state.actions.iter().any(|a| matches!(a, Action::StoreCredential { .. })),
        "nothing stored with Enter (finding P9v19-N1)"
    );
    assert_eq!(egui_ctx.memory(egui::Memory::focused), Some(value_id(target)), "the focus came back");
}

/// A dialog for another entry gets its own field, without history either.
#[test]
fn a_second_dialog_starts_clean() {
    let egui_ctx = themed(egui::Theme::Dark);
    let mut d = doc("");
    let mut state = open("a/b/C");
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    draw(&egui_ctx, &mut d, &mut state, vec![egui::Event::Text("one".into())]);
    draw(&egui_ctx, &mut d, &mut state, vec![key(egui::Key::Escape)]);
    assert!(state.credential_input.is_none());
    assert!(egui::TextEdit::load_state(&egui_ctx, value_id("a/b/C")).is_none());
    let mut state = open("a/b/D");
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    let undoer = egui::TextEdit::load_state(&egui_ctx, value_id("a/b/D")).unwrap().undoer();
    assert_eq!(format!("{undoer:?}"), "Undoer { undo count: 0, redo count: 0 }");
}

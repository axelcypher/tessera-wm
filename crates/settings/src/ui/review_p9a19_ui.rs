//! Review tests of phase 9 (addendum "credentials from standard paths"), attempt 19: the masked
//! field of "Store value…" (P9v18-N5).
//!
//! Written by the independent reviewer against commit `d534e8a`; adopted with the fix of
//! P9v19-N1 (the Enter test now asserts the fixed behaviour). Original: `review-tests/`.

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
/// Finding P9v19-N1 (fixed): Enter stores. The dialog reads Enter before it asks for the focus
/// again, so Enter closes the dialog with `Action::StoreCredential` and removes the field's state.
/// (The reviewer's original test, which asserted the old behaviour, is in `review-tests/`.)
#[test]
fn enter_stores() {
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
    draw(&egui_ctx, &mut d, &mut state, vec![key(egui::Key::Enter)]);
    assert!(state.credential_input.is_none(), "Enter closes the dialog");
    let stored: Vec<_> = state
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::StoreCredential { target, value } => Some((target.clone(), value.utf16le())),
            _ => None,
        })
        .collect();
    assert_eq!(stored, vec![(target.to_owned(), expected)], "Enter stores the typed value once");
    assert!(egui::TextEdit::load_state(&egui_ctx, value_id(target)).is_none(), "field state removed");
}

/// Enter on an empty field stores nothing and keeps the dialog open.
#[test]
fn enter_on_blank_stores_nothing() {
    let target = "latinum/github/releases";
    let egui_ctx = themed(egui::Theme::Dark);
    let mut d = doc("");
    let mut state = open(target);
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
    for _ in 0..3 {
        draw(&egui_ctx, &mut d, &mut state, vec![key(egui::Key::Enter)]);
    }
    assert!(state.credential_input.is_some());
    assert!(!state.actions.iter().any(|a| matches!(a, Action::StoreCredential { .. })));
    draw(&egui_ctx, &mut d, &mut state, Vec::new());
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

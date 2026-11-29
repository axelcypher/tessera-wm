//! System › Credentials: the entries of the Windows Credential Manager that Tessera reads (its
//! app list for Castellan, see [`crate::credentials`]), whether each one is there, and "Store
//! value…" for one of them. Values are never shown; the dialog's field is masked.
//!
//! The states are read when the page is opened, with "Check again", after a value was stored and
//! after the configuration was saved (the list follows the saved file).
//!
//! The masked field keeps no undo history ([`without_undo`]), so egui holds no earlier states of
//! the value, and its state is removed when the dialog closes; see
//! [`crate::credentials::SecretValue`] for what wiping covers.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use super::kit;
use super::pages::Page;
use super::theme;
use super::widgets::{self, Action, Ctx};
use crate::credentials::{EntryState, Row, SecretValue};

/// The introduction of the page (the text all Latinum applications use).
pub(crate) const INTRO: &str = "Tessera needs these entries in the Windows Credential Manager. Castellan creates them \
                                from Vault when its automatic sync is on. Without Castellan you can store a value \
                                here by hand.";

/// The label of an entry that exists.
pub(crate) const PRESENT: &str = "Present";
/// The label of an entry that does not exist.
pub(crate) const MISSING: &str = "Missing";
/// The button of a row.
pub(crate) const STORE: &str = "Store value…";
/// The button that reads the states again.
pub(crate) const CHECK_AGAIN: &str = "Check again";

/// The dialog "Store value…": the entry and the value typed so far (masked, wiped when the
/// dialog closes).
#[derive(Debug, Clone)]
pub(crate) struct CredentialInput {
    pub target: String,
    pub purpose: String,
    pub value: SecretValue,
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    kit::page_header(ui, ctx, Page::Credentials, INTRO);
    let pending = ctx.live.credentials_pending;
    ui.horizontal(|ui| {
        let check = ui
            .add_enabled(!pending, egui::Button::new(CHECK_AGAIN))
            .on_hover_text("Look up every entry in the Credential Manager again.");
        if check.clicked() {
            ctx.act(Action::CheckCredentials);
        }
        if pending {
            ui.spinner();
        }
    });
    let rows = ctx.live.credentials.clone();
    kit::section_title(
        ui,
        None,
        "Entries",
        Some(
            "One per credential of the enabled status tiles, and the token for the updates. The list follows the \
             saved configuration.",
        ),
    );
    kit::card(ui, |ui| match &rows {
        None => {
            ui.label(RichText::new("Looking up the entries…").color(theme::palette().weak));
        }
        Some(rows) => {
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                entry(ui, ctx, row);
            }
        }
    });
    dialog(ui, ctx);
}

/// One entry: its purpose, its name (monospace), its field in Vault (dimmed), its state and
/// "Store value…".
fn entry(ui: &mut Ui, ctx: &mut Ctx<'_>, row: &Row) {
    let p = theme::palette();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(&row.purpose).strong());
            ui.label(RichText::new(&row.target).monospace());
            ui.label(RichText::new(format!("Vault: {}", row.source)).size(theme::SMALL_SIZE).color(p.weak));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(STORE).on_hover_text("Type the value and store it in the Credential Manager.").clicked() {
                ctx.state.credential_input = Some(CredentialInput {
                    target: row.target.clone(),
                    purpose: row.purpose.clone(),
                    value: SecretValue::default(),
                });
            }
            match &row.state {
                EntryState::Present => {
                    kit::chip(ui, PRESENT, p.accent_fg);
                }
                EntryState::Missing => {
                    kit::chip(ui, MISSING, p.warning);
                }
                EntryState::Unknown(error) => {
                    kit::chip(ui, "Unknown", p.warning).on_hover_text(format!("This entry cannot be checked: {error}"));
                }
            }
        });
    });
}

/// The id of the masked field of the dialog for `target`.
fn value_id(target: &str) -> egui::Id {
    egui::Id::new(("credential-value", target))
}

/// Gives the text field `id` an undo history that keeps nothing: egui's default one keeps copies
/// of the typed value (up to 100 earlier states, and the one being typed) with the field's state
/// until the program ends. Without it, Ctrl+Z does nothing in this field.
fn without_undo(ctx: &egui::Context, id: egui::Id) {
    use egui::util::undoer::{Settings, Undoer};
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.set_undoer(Undoer::with_settings(Settings { max_undos: 0, ..Settings::default() }));
    egui::TextEdit::store_state(ctx, id, state);
}

/// The dialog "Store value…" while one is open.
fn dialog(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let Some(mut input) = ctx.state.credential_input.take() else { return };
    let mut close = false;
    let mut store = false;
    let id = value_id(&input.target);
    egui::Modal::new(egui::Id::new("credential-store")).show(ui.ctx(), |ui| {
        ui.set_max_width(520.0);
        ui.heading("Store value");
        ui.label(&input.purpose);
        ui.label(RichText::new(&input.target).monospace());
        ui.add_space(theme::GAP_S);
        without_undo(ui.ctx(), id);
        let field = ui.add(
            widgets::field(input.value.text_mut())
                .password(true)
                .hint_text("Value")
                .desired_width(f32::INFINITY)
                .id(id),
        );
        // Read Enter before asking for the focus again: once the field has it back,
        // `lost_focus()` is false and Enter would do nothing.
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !entered && ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        widgets::hint(
            ui,
            "The value goes into the Windows Credential Manager (user latinum) and is not shown again. Castellan \
             overwrites it with the value from Vault when its sync is on.",
        );
        ui.horizontal(|ui| {
            let ready = !input.value.is_blank();
            if widgets::primary_button(ui, ready, "Store").clicked() || (entered && ready) {
                store = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    });
    if store || close {
        // Nothing of the field stays with egui once the dialog is gone.
        ui.ctx().data_mut(|d| d.remove::<egui::text_edit::TextEditState>(id));
    }
    if store {
        let value = std::mem::take(&mut input.value);
        ctx.act(Action::StoreCredential { target: input.target.clone(), value });
    } else if !close {
        ctx.state.credential_input = Some(input);
    }
}

#[cfg(test)]
#[path = "review_p9a19_ui.rs"]
mod review_p9a19_ui;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::document::Document;
    use crate::ui::test_support::{doc, frame, render, shows, shows_part, themed};
    use crate::ui::widgets::{Live, UiState};

    fn row(target: &str, state: EntryState) -> Row {
        Row {
            target: target.to_owned(),
            source: target.rsplit_once('/').map(|(p, f)| format!("{p}#{f}")).unwrap(),
            purpose: format!("Purpose of {target}"),
            state,
        }
    }

    /// Every entry shows its purpose, its name, its Vault field and its state; no value.
    #[test]
    fn the_page_lists_the_entries() {
        let live = Live {
            credentials: Some(vec![
                row("apps/server/argocd/api-tessera/TOKEN", EntryState::Present),
                row("latinum/github/releases", EntryState::Missing),
            ]),
            ..Live::default()
        };
        let mut d = doc("");
        let mut state = UiState::default();
        let texts = render(&mut d, &mut state, &live, page);
        for text in [
            "Credentials",
            INTRO,
            CHECK_AGAIN,
            "apps/server/argocd/api-tessera/TOKEN",
            "Vault: apps/server/argocd/api-tessera#TOKEN",
            "Purpose of latinum/github/releases",
            PRESENT,
            MISSING,
        ] {
            assert!(shows(&texts, text), "{text}: {texts:?}");
        }
        assert_eq!(texts.iter().filter(|t| *t == STORE).count(), 2);
        assert!(!d.is_dirty());

        let texts = render(&mut d, &mut UiState::default(), &Live::default(), page);
        assert!(shows_part(&texts, "Looking up the entries"));
    }

    /// The dialog masks the value and keeps it out of the texts it draws.
    #[test]
    fn the_dialog_never_shows_the_value() {
        let mut d = doc("");
        let mut state = UiState {
            credential_input: Some(CredentialInput {
                target: "latinum/github/releases".into(),
                purpose: "Updates".into(),
                value: SecretValue::new("hunter2".into()),
            }),
            ..UiState::default()
        };
        let texts = render(&mut d, &mut state, &Live::default(), page);
        assert!(shows(&texts, "Store value"), "{texts:?}");
        assert!(!shows_part(&texts, "hunter2"), "{texts:?}");
        assert!(state.credential_input.is_some(), "the dialog stays open");
        assert!(!format!("{state:?}").contains("hunter2"));
    }

    /// One frame of the page in `egui_ctx` with `events` as its input.
    fn draw(egui_ctx: &egui::Context, d: &mut Document, state: &mut UiState, events: Vec<egui::Event>) {
        let live = Live::default();
        let _ = frame(egui_ctx, events, |ui| {
            let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
            page(ui, &mut ctx);
        });
    }

    /// Finding P9v18-N5: egui's undo history of the masked field keeps no copy of the typed
    /// value (neither an earlier state nor the one being typed), Ctrl+Z does nothing there, and
    /// the field's state is gone once the dialog closes.
    #[test]
    fn the_field_keeps_no_undo_history() {
        let target = "latinum/github/releases";
        let egui_ctx = themed(egui::Theme::Dark);
        let mut d = doc("");
        let mut state = UiState {
            credential_input: Some(CredentialInput {
                target: target.into(),
                purpose: "Updates".into(),
                value: SecretValue::default(),
            }),
            ..UiState::default()
        };
        // The field takes the focus, then the value is typed in two steps.
        draw(&egui_ctx, &mut d, &mut state, Vec::new());
        draw(&egui_ctx, &mut d, &mut state, Vec::new());
        draw(&egui_ctx, &mut d, &mut state, vec![egui::Event::Text("hunt".into())]);
        draw(&egui_ctx, &mut d, &mut state, vec![egui::Event::Text("er2".into())]);
        let typed = |state: &mut UiState| state.credential_input.as_mut().unwrap().value.text_mut().clone();
        assert_eq!(typed(&mut state), "hunter2", "the value was typed");
        let undoer = egui::TextEdit::load_state(&egui_ctx, value_id(target)).unwrap().undoer();
        assert!(!undoer.is_in_flux(), "the value being typed is not kept");
        assert_eq!(format!("{undoer:?}"), "Undoer { undo count: 0, redo count: 0 }");

        let undo = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        draw(&egui_ctx, &mut d, &mut state, vec![undo]);
        assert_eq!(typed(&mut state), "hunter2", "nothing to undo");

        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&egui_ctx, &mut d, &mut state, vec![escape]);
        assert!(state.credential_input.is_none(), "closed");
        assert!(egui::TextEdit::load_state(&egui_ctx, value_id(target)).is_none(), "the field's state is removed");
    }
}

//! System › Credentials: the entries of the Windows Credential Manager that Tessera reads (its
//! app list for Castellan, see [`crate::credentials`]), whether each one is there, and "Store
//! value…" for one of them. Values are never shown; the dialog's field is masked.
//!
//! The states are read when the page is opened, with "Check again", after a value was stored and
//! after the configuration was saved (the list follows the saved file).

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
                    kit::chip(ui, "Unknown", p.warning)
                        .on_hover_text(format!("The Credential Manager cannot be asked: {error}"));
                }
            }
        });
    });
}

/// The dialog "Store value…" while one is open.
fn dialog(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let Some(mut input) = ctx.state.credential_input.take() else { return };
    let mut close = false;
    let mut store = false;
    egui::Modal::new(egui::Id::new("credential-store")).show(ui.ctx(), |ui| {
        ui.set_max_width(520.0);
        ui.heading("Store value");
        ui.label(&input.purpose);
        ui.label(RichText::new(&input.target).monospace());
        ui.add_space(theme::GAP_S);
        let field = ui.add(
            widgets::field(input.value.text_mut())
                .password(true)
                .hint_text("Value")
                .desired_width(f32::INFINITY)
                .id(egui::Id::new(("credential-value", &input.target))),
        );
        if ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        widgets::hint(
            ui,
            "The value goes into the Windows Credential Manager (user latinum) and is not shown again. Castellan \
             overwrites it with the value from Vault when its sync is on.",
        );
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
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
    if store {
        let value = std::mem::take(&mut input.value);
        ctx.act(Action::StoreCredential { target: input.target.clone(), value });
    } else if !close {
        ctx.state.credential_input = Some(input);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ui::test_support::{doc, render, shows, shows_part};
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
}

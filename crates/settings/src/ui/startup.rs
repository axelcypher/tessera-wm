//! The Startup group of the Daemon page: the "Start Tessera when I sign in" switch, its status
//! and "Fix" for an entry that starts another installation or another configuration file. The
//! switch acts at once (see [`crate::autostart`]); it never changes the document.

use eframe::egui::{self, Response, RichText, Ui};

use crate::autostart::{Autostart, Request, State};
use crate::strings as s;

use super::widgets::{self, Action, Ctx};

/// The controls of the group (the tests click them).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Controls {
    /// The switch.
    pub toggle: Response,
    /// "Fix" (shown for an entry that starts something else).
    pub fix: Option<Response>,
}

pub(crate) fn section(ui: &mut Ui, ctx: &mut Ctx<'_>, autostart: &Autostart) -> Controls {
    widgets::section_title(ui, s::STARTUP, None);
    let state = autostart.state();
    let available = !matches!(state, State::Unavailable);
    let mut on = state.is_on();
    let toggle = ui.add_enabled(available, egui::Checkbox::new(&mut on, s::AUTOSTART));
    if toggle.changed() {
        ctx.act(Action::Autostart(if on { Request::Enable } else { Request::Disable }));
    }
    if !available {
        widgets::hint(ui, &autostart.status_text());
        return Controls { toggle, fix: None };
    }
    widgets::hint(ui, s::AUTOSTART_HELP);
    if let Some(config) = autostart.config() {
        widgets::hint(
            ui,
            &format!("Tessera is started with --config {}, the file these settings edit.", config.display()),
        );
    }
    let mut fix = None;
    match state {
        State::Different { .. } => {
            ui.label(RichText::new(format!("⚠ {}", autostart.status_text())).color(widgets::WARNING));
            let button = ui.button(s::AUTOSTART_FIX).on_hover_text(s::AUTOSTART_FIX_HINT);
            if button.clicked() {
                ctx.act(Action::Autostart(Request::Fix));
            }
            fix = Some(button);
        }
        State::Unreadable(_) => {
            ui.label(RichText::new(format!("⚠ {}", autostart.status_text())).color(widgets::WARNING));
        }
        State::Off | State::On(_) | State::Unavailable => {
            ui.label(RichText::new(autostart.status_text()).weak());
        }
    }
    Controls { toggle, fix }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use tessera_common::autostart::{MemoryRunKey, RunKey, Target, VALUE_NAME};

    use super::*;
    use crate::backend::config::{Layers, schema_json};
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};
    use crate::ui::widgets::{Live, UiState};

    fn doc() -> Document {
        let text = "[daemon]\nlog_level = \"info\"\n";
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
    }

    fn target(config: Option<&str>) -> Target {
        Target {
            exe: PathBuf::from(r"C:\Program Files\Tessera\tessera.exe"),
            config: config.map(PathBuf::from),
            default_config: PathBuf::from(r"C:\Users\me\.config\tessera\tessera.toml"),
        }
    }

    /// One frame of the group with `events`; the areas of the switch and of "Fix".
    fn frame(
        c: &egui::Context,
        events: Vec<egui::Event>,
        d: &mut Document,
        state: &mut UiState,
        a: &Autostart,
    ) -> (egui::Rect, Option<egui::Rect>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events,
            ..egui::RawInput::default()
        };
        let mut rects = (egui::Rect::NOTHING, None);
        let _ = c.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let live = Live::default();
                let mut ctx = Ctx { doc: d, state, live: &live };
                let controls = section(ui, &mut ctx, a);
                rects = (controls.toggle.rect, controls.fix.map(|f| f.rect));
            });
        });
        rects
    }

    fn click(c: &egui::Context, at: egui::Pos2, d: &mut Document, state: &mut UiState, a: &Autostart) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        frame(c, vec![egui::Event::PointerMoved(at)], d, state, a);
        frame(c, vec![button(true)], d, state, a);
        frame(c, vec![button(false)], d, state, a);
    }

    /// What the application does with the actions of the frame.
    fn process(state: &mut UiState, a: &mut Autostart) -> Vec<crate::autostart::Outcome> {
        std::mem::take(&mut state.actions)
            .into_iter()
            .filter_map(|action| match action {
                Action::Autostart(request) => Some(a.apply(request)),
                _ => None,
            })
            .collect()
    }

    /// The group renders in every state without changing the document or asking for anything.
    #[test]
    fn the_group_renders() {
        let failing = MemoryRunKey::default();
        failing.fail(Some("Access is denied."));
        let keys = [
            (MemoryRunKey::unavailable(), None),
            (MemoryRunKey::default(), None),
            (MemoryRunKey::with(VALUE_NAME, r#""C:\Program Files\Tessera\tessera.exe""#), None),
            (MemoryRunKey::with(VALUE_NAME, r#""C:\Old\tessera.exe" --config E:\x.toml"#), Some(r"D:\t.toml")),
            (failing, None),
        ];
        for (key, config) in keys {
            let a = Autostart::new(Box::new(key), target(config));
            let mut d = doc();
            let mut state = UiState::default();
            let c = egui::Context::default();
            let (_, fix) = frame(&c, Vec::new(), &mut d, &mut state, &a);
            assert_eq!(fix.is_some(), matches!(a.state(), State::Different { .. }), "{:?}", a.state());
            assert!(state.actions.is_empty(), "rendering asks for nothing");
            assert!(!d.is_dirty(), "rendering changes nothing");
        }
    }

    /// Switching on and off writes and removes the entry at once, with a notice, and never marks
    /// the document as changed; "Fix" rewrites a stale entry.
    #[test]
    fn the_switch_and_fix_act_at_once() {
        let key = MemoryRunKey::default();
        let mut a = Autostart::new(Box::new(key.clone()), target(Some(r"D:\My Files\tessera.toml")));
        let mut d = doc();
        let mut state = UiState::default();
        let c = egui::Context::default();

        let (toggle, _) = frame(&c, Vec::new(), &mut d, &mut state, &a);
        click(&c, toggle.center(), &mut d, &mut state, &a);
        let outcomes = process(&mut state, &mut a);
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].ok);
        assert_eq!(outcomes[0].text, r"Tessera starts when you sign in, with D:\My Files\tessera.toml.");
        assert_eq!(
            key.value(VALUE_NAME).as_deref(),
            Some(r#""C:\Program Files\Tessera\tessera.exe" --config "D:\My Files\tessera.toml""#)
        );
        assert!(a.state().is_on());
        assert!(!d.is_dirty());

        click(&c, toggle.center(), &mut d, &mut state, &a);
        let outcomes = process(&mut state, &mut a);
        assert_eq!(outcomes[0].text, "Tessera no longer starts when you sign in.");
        assert_eq!(key.value(VALUE_NAME), None);

        // An entry of an old install location, written by another tool without quotes.
        key.set(VALUE_NAME, r"C:\Old Place\tessera.exe").ok();
        a.refresh();
        let (_, fix) = frame(&c, Vec::new(), &mut d, &mut state, &a);
        let fix = fix.unwrap_or(egui::Rect::NOTHING);
        assert!(fix.is_positive(), "Fix is shown");
        click(&c, fix.center(), &mut d, &mut state, &a);
        let outcomes = process(&mut state, &mut a);
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].text, r"The sign-in entry now starts this installation, with D:\My Files\tessera.toml.");
        assert!(matches!(a.state(), State::On(_)));
        let (_, fix) = frame(&c, Vec::new(), &mut d, &mut state, &a);
        assert!(fix.is_none(), "nothing left to fix");

        // A registry failure is reported.
        key.fail(Some("Access is denied."));
        click(&c, toggle.center(), &mut d, &mut state, &a);
        let outcomes = process(&mut state, &mut a);
        assert!(!outcomes[0].ok);
        assert_eq!(outcomes[0].text, "Cannot remove the sign-in entry: Access is denied.");
        assert!(!d.is_dirty());
    }
}

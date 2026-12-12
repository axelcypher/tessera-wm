//! The Startup group of the Daemon page: the "Start Tessera when I sign in" switch, its status,
//! "Fix" for an entry that starts another installation or another configuration file, and a
//! note when a scheduled task starts Tessera elevated. The switch acts at once (see
//! [`crate::autostart`]); it never changes the document.

use eframe::egui::{Response, RichText, Ui};

use crate::autostart::{Autostart, Request, State};
use crate::strings as s;

use super::icons::{self, Symbol};
use super::widgets::{self, Action, Ctx};

/// The controls of the group (the tests click them).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Controls {
    /// The switch.
    pub toggle: Response,
    /// "Fix" (shown for an entry that starts something else).
    pub fix: Option<Response>,
    /// The note about the elevated scheduled task (shown when there is one).
    pub task: Option<Response>,
}

/// A warning sign with `text` in the warning colour.
fn warning_label(ui: &mut Ui, text: impl Into<String>) -> Response {
    icons::label(ui, Symbol::TriangleAlert, widgets::warning(), RichText::new(text).color(widgets::warning()))
}

pub(crate) fn section(ui: &mut Ui, ctx: &mut Ctx<'_>, autostart: &Autostart) -> Controls {
    let state = autostart.state();
    let available = !matches!(state, State::Unavailable);
    let mut on = state.is_on();
    let toggle = ui
        .add_enabled_ui(available, |ui| {
            ui.horizontal(|ui| {
                let toggle = super::kit::switch(ui, &mut on);
                ui.label(s::AUTOSTART);
                toggle
            })
            .inner
        })
        .inner;
    if toggle.changed() {
        ctx.act(Action::Autostart(if on { Request::Enable } else { Request::Disable }));
    }
    if !available {
        widgets::hint(ui, &autostart.status_text());
        return Controls { toggle, fix: None, task: None };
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
            warning_label(ui, autostart.status_text());
            let button = ui.button(s::AUTOSTART_FIX).on_hover_text(s::AUTOSTART_FIX_HINT);
            if button.clicked() {
                ctx.act(Action::Autostart(Request::Fix));
            }
            fix = Some(button);
        }
        State::Unreadable(_) => {
            warning_label(ui, autostart.status_text());
        }
        State::Off | State::On(_) | State::Unavailable => {
            ui.label(RichText::new(autostart.status_text()).weak());
        }
    }
    // Found by the worker thread when the page was opened; nothing is looked up here.
    let task = autostart
        .task_text()
        .map(|text| if state.is_on() { warning_label(ui, text) } else { ui.label(RichText::new(text).weak()) });
    Controls { toggle, fix, task }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use eframe::egui;
    use tessera_common::autostart::{MemoryRunKey, RunKey, ScheduledTask, Target, TaskSearch, VALUE_NAME};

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

    /// One frame of the group with `events`; the areas of the switch, of "Fix" and of the note
    /// about the elevated scheduled task.
    fn frame(
        c: &egui::Context,
        events: Vec<egui::Event>,
        d: &mut Document,
        state: &mut UiState,
        a: &Autostart,
    ) -> (egui::Rect, Option<egui::Rect>, Option<egui::Rect>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events,
            ..egui::RawInput::default()
        };
        let mut rects = (egui::Rect::NOTHING, None, None);
        let _ = c.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let live = Live::default();
                let mut ctx = Ctx { doc: d, state, live: &live };
                let controls = section(ui, &mut ctx, a);
                rects = (controls.toggle.rect, controls.fix.map(|f| f.rect), controls.task.map(|t| t.rect));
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
            for task in [None, Some(r"\Tessera")] {
                let mut a = Autostart::new(Box::new(key.clone()), target(config));
                let elevated = task.map(|path| ScheduledTask { path: path.into(), ..ScheduledTask::default() });
                a.set_task_search(&TaskSearch { elevated, unreadable: Vec::new() });
                let mut d = doc();
                let mut state = UiState::default();
                let c = egui::Context::default();
                let (_, fix, note) = frame(&c, Vec::new(), &mut d, &mut state, &a);
                assert_eq!(fix.is_some(), matches!(a.state(), State::Different { .. }), "{:?}", a.state());
                let available = !matches!(a.state(), State::Unavailable);
                assert_eq!(note.is_some(), task.is_some() && available, "{:?} {task:?}", a.state());
                assert!(state.actions.is_empty(), "rendering asks for nothing");
                assert!(!d.is_dirty(), "rendering changes nothing");
            }
        }
    }

    /// P6v5-N2: the note about the elevated scheduled task is shown below the status, also while
    /// the switch is on; the switch keeps working.
    #[test]
    fn the_elevated_task_is_pointed_out() {
        let key = MemoryRunKey::default();
        let mut a = Autostart::new(Box::new(key.clone()), target(None));
        let task = ScheduledTask { path: r"\Tessera".into(), ..ScheduledTask::default() };
        a.set_task_search(&TaskSearch { elevated: Some(task), unreadable: Vec::new() });
        let mut d = doc();
        let mut state = UiState::default();
        let c = egui::Context::default();
        let (toggle, _, note) = frame(&c, Vec::new(), &mut d, &mut state, &a);
        let note = note.unwrap_or(egui::Rect::NOTHING);
        assert!(note.is_positive() && note.top() > toggle.bottom(), "{note:?} below {toggle:?}");

        click(&c, toggle.center(), &mut d, &mut state, &a);
        let outcomes = process(&mut state, &mut a);
        assert!(outcomes[0].ok);
        assert_eq!(key.value(VALUE_NAME).as_deref(), Some(r#""C:\Program Files\Tessera\tessera.exe""#));
        let (_, _, note) = frame(&c, Vec::new(), &mut d, &mut state, &a);
        assert!(note.is_some_and(|n| n.is_positive()), "still shown while the switch is on");
        assert!(a.task_text().is_some_and(|t| t.contains("turn this switch off")));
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

        let (toggle, _, _) = frame(&c, Vec::new(), &mut d, &mut state, &a);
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
        let (_, fix, _) = frame(&c, Vec::new(), &mut d, &mut state, &a);
        let fix = fix.unwrap_or(egui::Rect::NOTHING);
        assert!(fix.is_positive(), "Fix is shown");
        click(&c, fix.center(), &mut d, &mut state, &a);
        let outcomes = process(&mut state, &mut a);
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].text, r"The sign-in entry now starts this installation, with D:\My Files\tessera.toml.");
        assert!(matches!(a.state(), State::On(_)));
        let (_, fix, _) = frame(&c, Vec::new(), &mut d, &mut state, &a);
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

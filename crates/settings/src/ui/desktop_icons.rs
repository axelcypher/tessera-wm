//! The subpage "Desktop icons" of the Wallpaper page: `[desktop_icons]`, the opacity, hiding and
//! auto-hiding of the icons on the desktop, with buttons that try it out on the running Tessera
//! and a status line that follows what it does ([`StatusRefresh`]).

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};
use tessera_config::desktop_icons::DesktopIconsStatus;
use toml::Value;

use crate::keypath::KeyPath;
use crate::value;
use crate::worker::{CommandReason, Job};

use super::widgets::{self, Action, Ctx};

/// The section edited here.
pub(crate) const SECTION: &str = "desktop_icons";

/// How often the status line is asked for again while the tab is shown: what Tessera does with
/// the icons changes without the settings application (auto-hide, hotkeys, `tesserac`).
pub(crate) const STATUS_REFRESH: Duration = Duration::from_secs(2);

/// What to do about the status line now (see [`StatusRefresh::poll`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refresh {
    /// Ask the running Tessera now.
    Ask,
    /// Look again after this long.
    After(Duration),
    /// Nothing until the tab is shown or an answer arrives.
    Idle,
}

/// Keeps the status line current while the tab is shown and Tessera runs: it asks at once when
/// the tab is shown, after saving and after the buttons, then every [`STATUS_REFRESH`], one
/// question at a time. Nothing is asked while the tab is not shown.
#[derive(Debug, Default)]
pub(crate) struct StatusRefresh {
    /// When the last question was sent (`None`: ask at once).
    asked: Option<Instant>,
    /// A question is on its way.
    waiting: bool,
}

impl StatusRefresh {
    /// Asks again as soon as possible (after an answer on its way, which may be older than the
    /// change): the configuration was saved, a button was used.
    pub(crate) const fn soon(&mut self) {
        self.asked = None;
    }

    /// The answer (or an error) arrived.
    pub(crate) const fn answered(&mut self) {
        self.waiting = false;
    }

    /// `shown`: the tab is shown and Tessera runs.
    pub(crate) fn poll(&mut self, shown: bool, now: Instant) -> Refresh {
        if !shown {
            self.asked = None;
            return Refresh::Idle;
        }
        if self.waiting {
            return Refresh::Idle;
        }
        match self.asked {
            Some(at) if now < at + STATUS_REFRESH => Refresh::After(at + STATUS_REFRESH - now),
            _ => {
                self.asked = Some(now);
                self.waiting = true;
                Refresh::Ask
            }
        }
    }
}

/// A number of the section (its effective value, or `default`).
fn number(ctx: &Ctx<'_>, path: &KeyPath, default: f64) -> f64 {
    ctx.value(path).as_ref().and_then(value::as_f64).unwrap_or(default)
}

fn flag(ctx: &Ctx<'_>, path: &KeyPath) -> bool {
    ctx.value(path).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Ends the undo step of a slider once it is let go (one undo step per drag).
fn end_edit(ctx: &mut Ctx<'_>, resp: &egui::Response) {
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// The description of the subpage "Desktop icons" of the Wallpaper page.
pub(crate) const DESCRIPTION: &str = "Translucent icons, hidden on request, or faded out while the desktop is not \
     used. Windows' own \"Show desktop icons\" setting stays as it is; Tessera gives the icons back when it stops.";

/// The rows of `[desktop_icons]` and the buttons that try them out (the subpage "Desktop icons" of
/// the Wallpaper page).
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let section = KeyPath::parse(SECTION);
    super::kit::section_at(ui, ctx, &section, "Look and hiding", None, |ui, ctx| rows(ui, ctx, &section));
    super::kit::section(ui, "Try it now", Some("On the running Tessera, without saving."), |ui| {
        now(ui, ctx);
    });
}

/// The settings of the icons.
fn rows(ui: &mut Ui, ctx: &mut Ctx<'_>, section: &KeyPath) {
    widgets::grid(ui, "desktop-icons", |ui| {
        let p = section.key("opacity");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Opacity",
            Some("How visible the icons are."),
            Some("10–100 %; 100 % leaves them as Windows draws them. To make them invisible, hide them."),
            |ui, ctx| {
                let mut v = number(ctx, &p, 100.0).clamp(10.0, 100.0);
                let s = egui::Slider::new(&mut v, 10.0..=100.0).integer().suffix(" %");
                let resp = widgets::add_value(ui, widgets::is_unset(ctx, &p), s);
                if resp.changed() {
                    ctx.set(&p, Value::Integer(v.round() as i64));
                }
                end_edit(ctx, &resp);
            },
        );
        let p = section.key("hidden");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Hide the icons",
            Some("While Tessera runs."),
            Some("The command toggle-desktop-icons (e.g. on a hotkey) shows them again."),
            |ui, ctx| {
                let current = flag(ctx, &p);
                widgets::edit_bool(ui, ctx, &p, current);
            },
        );
        let p = section.key("auto_hide");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Auto-hide",
            Some("Fade out when the desktop is not used."),
            Some(
                "They come back when the mouse moves over the desktop, the desktop is clicked or shown (Win+D), \
                 or you type or scroll on the focused desktop with the mouse on it.",
            ),
            |ui, ctx| {
                let current = flag(ctx, &p);
                widgets::edit_bool(ui, ctx, &p, current);
            },
        );
        let auto = flag(ctx, &section.key("auto_hide"));
        let p = section.key("auto_hide_delay");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Auto-hide after",
            Some("Seconds without activity over the desktop."),
            Some("1–3600 seconds."),
            |ui, ctx| {
                ui.add_enabled_ui(auto, |ui| {
                    let mut v = number(ctx, &p, 5.0).clamp(1.0, 3600.0);
                    let s = egui::Slider::new(&mut v, 1.0..=3600.0).logarithmic(true).max_decimals(1).suffix(" s");
                    let resp = widgets::add_value(ui, widgets::is_unset(ctx, &p), s);
                    if resp.changed() {
                        ctx.set(&p, Value::Float((v * 10.0).round() / 10.0));
                    }
                    end_edit(ctx, &resp);
                });
            },
        );
        let p = section.key("fade");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Fade",
            Some("Duration of the fades."),
            Some("0–2 seconds; 0 switches at once."),
            |ui, ctx| {
                let mut v = number(ctx, &p, 0.2).clamp(0.0, 2.0);
                let s = egui::Slider::new(&mut v, 0.0..=2.0).max_decimals(2).suffix(" s");
                let resp = widgets::add_value(ui, widgets::is_unset(ctx, &p), s);
                if resp.changed() {
                    ctx.set(&p, Value::Float((v * 100.0).round() / 100.0));
                }
                end_edit(ctx, &resp);
            },
        );
    });
}

/// The buttons that hide or show the icons now, and what the running Tessera does with them.
fn now(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let running = ctx.live.running();
    let status = ctx.live.desktop_icons.clone().filter(|_| running);
    let locked = status.as_ref().is_some_and(|s| s.locked);
    ui.horizontal(|ui| {
        let reason = if !running {
            Some("Tessera is not running.")
        } else if locked {
            Some("The machine policy locks desktop_icons.hidden.")
        } else {
            None
        };
        for (label, command, hint) in [
            ("Hide / show now", "toggle-desktop-icons", "Runs toggle-desktop-icons on the running Tessera."),
            ("Show now", "show-desktop-icons", "Runs show-desktop-icons on the running Tessera."),
        ] {
            let button = ui
                .add_enabled(reason.is_none(), egui::Button::new(label))
                .on_hover_text(hint)
                .on_disabled_hover_text(reason.unwrap_or_default());
            if button.clicked() {
                ctx.act(Action::Job(Job::Command { command: command.into(), reason: CommandReason::User }));
            }
        }
    });
    let line = match (&status, &ctx.live.desktop_icons_error) {
        _ if !running => "Tessera is not running.".to_owned(),
        (Some(s), _) => status_text(s),
        (None, Some(e)) => format!("Status unknown: {e}"),
        (None, None) => "Asking Tessera…".to_owned(),
    };
    ui.label(line);
    if let Some(problem) = status.as_ref().and_then(|s| s.problem.as_deref()) {
        ui.label(RichText::new(problem).color(widgets::error()));
    }
    widgets::hint(
        ui,
        "Bind toggle-desktop-icons to a hotkey on the Hotkeys page. If the icons do not look right with an opacity \
         below 100 %, set it to 100 %: hiding and auto-hide work without it. `tesserac stop` gives the icons back.",
    );
}

/// One line about what the running Tessera does with the desktop icons.
fn status_text(s: &DesktopIconsStatus) -> String {
    let state = if s.paused {
        "As Windows draws them (Tessera is paused)".to_owned()
    } else if s.hidden {
        "Hidden".to_owned()
    } else if s.auto_hidden {
        "Faded out by auto-hide".to_owned()
    } else if s.opacity < 100 && s.opacity_supported {
        format!("Shown at {} %", s.opacity)
    } else {
        "Shown".to_owned()
    };
    let mut parts = vec![state];
    if !s.opacity_supported {
        parts.push("the opacity is not available on this system (only shown and hidden)".to_owned());
    }
    if s.locked {
        parts.push("the commands are locked by the machine policy".to_owned());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::backend::config::{Layers, schema_json};
    use crate::backend::ipc::DaemonStatus;
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};
    use crate::ui::widgets::{Live, UiState};

    fn doc(text: &str) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
    }

    /// The tab renders in every state: not running, asking, a status with a problem, a policy
    /// lock, an error.
    #[test]
    fn the_tab_renders() {
        let status = DesktopIconsStatus {
            opacity: 40,
            auto_hide: true,
            auto_hide_delay_ms: 5000,
            visible: true,
            alpha: 102,
            opacity_supported: false,
            problem: Some("Windows does not allow a layered icon view on this system".into()),
            ..DesktopIconsStatus::default()
        };
        let running = Some(DaemonStatus::Running { version: "1".into() });
        let states = [
            (Some(DaemonStatus::NotRunning), None, None),
            (running.clone(), None, None),
            (running.clone(), Some(status.clone()), None),
            (running.clone(), Some(DesktopIconsStatus { locked: true, ..status }), None),
            (running, None, Some("timed out".to_owned())),
        ];
        for (daemon, icons, error) in states {
            let mut d = doc("[desktop_icons]\nopacity = 40\nauto_hide = true\n");
            let mut state = UiState::default();
            let live = Live { status: daemon, desktop_icons: icons, desktop_icons_error: error, ..Live::default() };
            let egui_ctx = egui::Context::default();
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    editor(ui, &mut ctx);
                });
            });
            assert!(!d.is_dirty(), "rendering changes nothing");
        }
    }

    /// Review P10v2-N4: the status line follows the running Tessera while the tab is shown (it
    /// is no snapshot of the moment the page was opened), one question at a time, and nothing is
    /// asked while the tab is not shown.
    #[test]
    fn the_status_line_is_asked_for_again_while_the_tab_is_shown() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut r = StatusRefresh::default();
        assert_eq!(r.poll(false, at(0)), Refresh::Idle, "tab not shown");
        assert_eq!(r.poll(true, at(10)), Refresh::Ask, "shown: at once");
        assert_eq!(r.poll(true, at(20)), Refresh::Idle, "the answer is on its way");
        assert_eq!(r.poll(true, at(3000)), Refresh::Idle, "one question at a time");
        r.answered();
        assert_eq!(r.poll(true, at(1010)), Refresh::After(Duration::from_millis(1000)));
        assert_eq!(r.poll(true, at(2010)), Refresh::Ask, "again after the interval");
        r.answered();
        // Saved, or a button used, while an answer is on its way: asked again after it.
        assert_eq!(r.poll(true, at(2500)), Refresh::After(Duration::from_millis(1510)));
        assert_eq!(r.poll(true, at(4010)), Refresh::Ask);
        r.soon();
        assert_eq!(r.poll(true, at(4020)), Refresh::Idle);
        r.answered();
        assert_eq!(r.poll(true, at(4030)), Refresh::Ask, "at once");
        r.answered();
        // Another tab or page, then back: at once.
        assert_eq!(r.poll(false, at(4100)), Refresh::Idle);
        assert_eq!(r.poll(false, at(9000)), Refresh::Idle, "nothing asked meanwhile");
        assert_eq!(r.poll(true, at(9010)), Refresh::Ask);
    }

    #[test]
    fn status_line() {
        let s = DesktopIconsStatus { opacity: 40, opacity_supported: true, ..DesktopIconsStatus::default() };
        assert_eq!(status_text(&s), "Shown at 40 %");
        let s = DesktopIconsStatus { auto_hidden: true, ..s };
        assert_eq!(status_text(&s), "Faded out by auto-hide");
        let s = DesktopIconsStatus { hidden: true, opacity_supported: false, locked: true, ..s };
        assert_eq!(
            status_text(&s),
            "Hidden · the opacity is not available on this system (only shown and hidden) · the commands are \
             locked by the machine policy"
        );
    }
}

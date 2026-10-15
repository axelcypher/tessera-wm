//! The "Desktop icons" tab of the Wallpaper page: `[desktop_icons]`, the opacity, hiding and
//! auto-hiding of the icons on the desktop, with buttons that try it out on the running Tessera.

use eframe::egui::{self, RichText, Ui};
use tessera_config::desktop_icons::DesktopIconsStatus;
use toml::Value;

use crate::keypath::KeyPath;
use crate::value;
use crate::worker::{CommandReason, Job};

use super::widgets::{self, Action, Ctx};

/// The section edited here.
pub(crate) const SECTION: &str = "desktop_icons";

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

pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let section = KeyPath::parse(SECTION);
    widgets::section_title_at(
        ui,
        Some((ctx, &section)),
        "Desktop icons",
        Some(
            "Translucent icons, hidden on request, or faded out while the mouse is elsewhere. Windows' own \
             \"Show desktop icons\" setting stays as it is; Tessera gives the icons back when it stops.",
        ),
    );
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
                let resp = ui.add(s);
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
                "They come back when the mouse moves onto the desktop, the desktop is clicked or shown (Win+D), \
                 or has the keyboard focus.",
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
                    let resp = ui.add(s);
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
                let resp = ui.add(s);
                if resp.changed() {
                    ctx.set(&p, Value::Float((v * 100.0).round() / 100.0));
                }
                end_edit(ctx, &resp);
            },
        );
    });
    ui.add_space(8.0);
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
        ui.label(RichText::new(problem).color(widgets::ERROR));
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

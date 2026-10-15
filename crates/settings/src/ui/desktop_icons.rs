//! The "Desktop icons" tab of the Wallpaper page: `[desktop_icons]`, the opacity, hiding and
//! auto-hiding of the icons on the desktop, with buttons that try it out on the running Tessera.

use eframe::egui::{self, Ui};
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
    ui.horizontal(|ui| {
        for (label, command, hint) in [
            ("Hide / show now", "toggle-desktop-icons", "Runs toggle-desktop-icons on the running Tessera."),
            ("Show now", "show-desktop-icons", "Runs show-desktop-icons on the running Tessera."),
        ] {
            if ui.add_enabled(running, egui::Button::new(label)).on_hover_text(hint).clicked() {
                ctx.act(Action::Job(Job::Command { command: command.into(), reason: CommandReason::User }));
            }
        }
    });
    widgets::hint(
        ui,
        "Bind toggle-desktop-icons to a hotkey on the Hotkeys page. `tesserac desktop-icons` shows what Tessera \
         does with the icons, and why if the opacity is not available on this system (then they are only shown \
         and hidden).",
    );
}

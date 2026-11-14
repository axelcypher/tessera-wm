//! The status of an RGB device on the RGB page, as the running FX service reports it: a
//! coloured dot, the status in a few words with where the cause lies ("Unreachable · network or
//! device – not Tessera"), the details on demand (the error, what to check, the timing) and
//! "Retry now". The words come from `tessera-rgb` ([`tessera_rgb::DeviceStatus::summary`]), so
//! the settings app and `tesserac fx rgb-status` say the same.
//!
//! Only the theme's status colours and secondary text are used; the layout is the caller's (the
//! tiles of the Devices page show the dot and the words, a device's subpage the whole panel).

use eframe::egui::{self, Color32, RichText, Stroke, Ui};
use tessera_config::fx::RgbBackend;
use tessera_rgb::{Level, Summary};

use super::theme;
use super::widgets::{self, Action, Ctx};
use crate::device_layout::LiveDevice;
use crate::worker::Job;

/// The colour of a level (`None`: weak text).
fn color(level: Level) -> Option<Color32> {
    match level {
        Level::Ok => Some(widgets::ok()),
        Level::Warning => Some(widgets::warning()),
        Level::Error => Some(widgets::error()),
        Level::Pending | Level::Off => None,
    }
}

/// The sign of a level: a filled dot while the device runs or has a problem, a ring while it
/// connects, a dash while it is disabled.
const fn sign(level: Level) -> &'static str {
    match level {
        Level::Ok | Level::Warning | Level::Error => "●",
        Level::Pending => "○",
        Level::Off => "–",
    }
}

fn styled(text: impl Into<String>, level: Level) -> RichText {
    let text = RichText::new(text);
    match color(level) {
        Some(c) => text.color(c),
        None => text.weak(),
    }
}

/// The coloured dot of a device (blank while the FX service does not report it).
pub(crate) fn dot(live: Option<&LiveDevice>, now: u64) -> RichText {
    match live {
        Some(l) => {
            let level = l.summary(now).level;
            styled(sign(level), level)
        }
        None => RichText::new(" ").weak(),
    }
}

/// The status in a few words: "Connected", "Unreachable · network or device – not Tessera".
pub(crate) fn headline(summary: &Summary) -> String {
    match summary.cause {
        Some(cause) => format!("{} · {}", summary.title, cause.label()),
        None => summary.title.to_owned(),
    }
}

/// The details of a status as lines: the error, what to check, the timing and the LED count.
pub(crate) fn details(live: &LiveDevice, now: u64) -> Vec<String> {
    let status = live.status();
    let summary = status.summary(now);
    let mut lines = Vec::new();
    if let Some(e) = &status.error {
        lines.push(e.clone());
    }
    if summary.cause.is_some() && !summary.advice.is_empty() {
        lines.push(summary.advice.to_owned());
    }
    let mut timing = status.timing(now);
    if let Some(n) = status.led_count {
        timing.push(format!("{n} LEDs"));
    }
    if !timing.is_empty() {
        lines.push(timing.join(", "));
    }
    lines
}

/// The tooltip of a device in a list: its name and backend, the status and its details.
pub(crate) fn tooltip(name: &str, backend: RgbBackend, live: Option<&LiveDevice>, now: u64) -> String {
    let mut text = format!("{name} ({})", backend.label());
    match live {
        Some(l) => {
            text.push('\n');
            text.push_str(&headline(&l.summary(now)));
            for line in details(l, now) {
                text.push('\n');
                text.push_str(&line);
            }
        }
        None => text.push_str("\nNot reported by the FX service (not running, or RGB is disabled)."),
    }
    text
}

/// What a device without a reported status says.
pub(crate) const NO_STATUS: &str = "No status: the FX service does not run, or RGB is disabled";

/// The sign and colour of a device's status for the summary on its tile (the secondary colour
/// while it connects or is disabled).
pub(crate) fn mark(live: &LiveDevice, now: u64) -> (&'static str, Color32) {
    let level = live.summary(now).level;
    (sign(level), color(level).unwrap_or_else(|| theme::palette().weak))
}

/// The status of a device on its subpage: the dot and the status in words with where the cause
/// lies, "Retry now" while the device has a problem, and the details below it (the error in
/// normal text, what to check and the timing in the secondary colour).
pub(crate) fn panel(ui: &mut Ui, ctx: &mut Ctx<'_>, live: Option<&LiveDevice>, now: u64) {
    let weak = theme::palette().weak;
    let Some(live) = live else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(sign(Level::Pending)).color(weak));
            ui.label(RichText::new(NO_STATUS).color(weak));
        });
        return;
    };
    let summary = live.summary(now);
    ui.horizontal(|ui| {
        ui.label(styled(sign(summary.level), summary.level));
        ui.label(styled(summary.title, summary.level).strong());
        if let Some(cause) = summary.cause {
            ui.label(RichText::new(format!("· {}", cause.label())).color(weak));
        }
        if live.can_retry() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let retry = ui.button("Retry now").on_hover_text(
                    "Try to connect again at once instead of waiting for the next attempt (a working connection is \
                     opened anew)",
                );
                if retry.clicked() {
                    ctx.act(Action::Job(Job::RgbRetry { device: Some(live.name.clone()) }));
                }
            });
        }
    });
    for (i, line) in details(live, now).into_iter().enumerate() {
        // The error itself in normal text, the rest in the secondary colour.
        let text = if i == 0 && live.error.is_some() { RichText::new(line) } else { RichText::new(line).color(weak) };
        ui.add(egui::Label::new(text).wrap());
    }
}

/// A small dot in the colour of the device's status at `centre` on the canvas (nothing while
/// the FX service does not report it, nor for a working device: only problems stand out).
pub(crate) fn canvas_dot(painter: &egui::Painter, centre: egui::Pos2, live: Option<&LiveDevice>, now: u64) {
    let Some(level) = live.map(|l| l.summary(now).level) else { return };
    if let Some(c) = color(level).filter(|_| level != Level::Ok) {
        // Ringed in the page colour, so that it stands out on the live colours.
        painter.circle(centre, 4.0, c, Stroke::new(1.5_f32, theme::palette().bg));
    }
}

#[cfg(test)]
mod tests {
    use tessera_rgb::{Activity, Problem};

    use super::*;

    fn device(state: &str, problem: Option<Problem>, error: Option<&str>) -> LiveDevice {
        LiveDevice {
            name: "Regal".into(),
            backend: RgbBackend::Wled,
            state: state.into(),
            led_count: Some(31),
            geometry: None,
            error: error.map(str::to_owned),
            controller: None,
            problem,
            activity: Activity::default(),
        }
    }

    #[test]
    fn words_and_details() {
        let now = 10_000_000;
        let mut silent = device(
            "connected",
            Some(Problem::Unreachable),
            Some("Tessera sends its frames, but WLED 10.3.0.253:21324 does not answer"),
        );
        silent.activity = Activity { since: Some(now - 60_000), last_frame: Some(now), ..Activity::default() };
        assert_eq!(headline(&silent.summary(now)), "Not answering · network or device – not Tessera");
        let lines = details(&silent, now);
        assert_eq!(lines[0], "Tessera sends its frames, but WLED 10.3.0.253:21324 does not answer");
        assert!(lines[1].starts_with("Tessera keeps sending"), "{lines:?}");
        assert_eq!(lines[2], "since 1 min, last frame now, 31 LEDs");
        assert!(silent.can_retry());

        let fine = device("connected", None, None);
        assert_eq!(headline(&fine.summary(now)), "Connected");
        assert!(!fine.can_retry());
        assert!(!device("disabled", None, None).can_retry());
        let mut gone = device("failed", Some(Problem::NotFound), Some("no cooler found"));
        gone.activity.since = Some(now);
        assert!(gone.can_retry());
        // Left out for its configuration (no connection, so no time): nothing to retry.
        assert!(!device("failed", Some(Problem::Config), Some("WLED devices need a host")).can_retry());
        let text = tooltip("Regal", RgbBackend::Wled, Some(&silent), now);
        assert!(text.starts_with("Regal (WLED)\nNot answering · network or device – not Tessera\n"), "{text}");
        assert!(tooltip("Regal", RgbBackend::Wled, None, now).contains("Not reported by the FX service"));
    }

    /// A device's subpage shows its status with the details and "Retry now", which asks the FX
    /// service to try that device again; a device the FX service does not report says so.
    #[test]
    fn the_device_subpage_shows_the_status_and_retries() {
        use crate::device_layout::{Fetched, LiveData};
        use crate::ui::test_support::{click, doc, frame, render, shapes, shows, shows_part};
        use crate::ui::widgets::{Live, UiState};

        let mut gone = device("failed", Some(Problem::NotFound), Some("no Corsair cooler found"));
        gone.activity.since = Some(1);
        gone.name = "Cooler".into();
        gone.backend = RgbBackend::CorsairHydro;
        let live = Live {
            rgb: Some(Fetched {
                live: Ok(LiveData { devices: vec![gone], ..LiveData::default() }),
                local_monitors: Vec::new(),
            }),
            ..Live::default()
        };
        let text = "[[rgb.devices]]\nname = \"Cooler\"\nbackend = \"corsair-hydro\"\n\
                    [[rgb.devices]]\nname = \"Strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n";
        let mut d = doc(text);
        let open = |i: usize| UiState {
            sub: Some(crate::ui::pages::Sub::item("device", i.to_string())),
            ..UiState::default()
        };
        let texts = render(&mut d, &mut open(0), &live, super::super::fx::devices);
        assert!(shows(&texts, "Not found") && shows(&texts, "Retry now"), "{texts:?}");
        assert!(shows_part(&texts, "the device or its settings – not Tessera"), "{texts:?}");
        assert!(shows(&texts, "no Corsair cooler found"), "the error itself: {texts:?}");
        // The FX service does not report the second one (yet).
        let texts = render(&mut d, &mut open(1), &live, super::super::fx::devices);
        assert!(shows(&texts, NO_STATUS) && !shows(&texts, "Retry now"), "{texts:?}");

        // A click on "Retry now" queues the retry of that device.
        let egui_ctx = egui::Context::default();
        let mut state = UiState::default();
        let mut draw = |events| {
            frame(&egui_ctx, events, |ui| {
                let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                let device = match &live.rgb {
                    Some(Fetched { live: Ok(l), .. }) => l.devices.first(),
                    _ => None,
                };
                panel(ui, &mut ctx, device, 0);
            })
        };
        let output = draw(Vec::new());
        let button = shapes(&output)
            .into_iter()
            .find_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == "Retry now" => Some(t.pos + t.galley.size() / 2.0),
                _ => None,
            })
            .expect("the button");
        let [press, release] = click(button);
        draw(press);
        draw(release);
        assert!(
            state.actions.iter().any(|a| matches!(a, Action::Job(Job::RgbRetry { device: Some(n) }) if n == "Cooler")),
            "{:?}",
            state.actions
        );
    }
}

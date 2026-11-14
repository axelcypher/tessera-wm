//! The status of an RGB device on the Devices page, as the running FX service reports it: a
//! coloured dot, the status in a few words with where the cause lies ("Unreachable · network or
//! device – not Tessera"), the details on demand (the error, what to check, the timing) and
//! "Retry now".
//!
//! [`view`] is the status without any drawing (level, short reason, details, whether it can be
//! retried); the widgets below only draw it. The status words come from `tessera-rgb`
//! ([`tessera_rgb::DeviceStatus::summary`]), so the settings app and `tesserac fx rgb-status`
//! say the same; the texts of the widgets themselves are in [`text`]. Only the theme's status
//! colours and weak text are used; the layout is the caller's.

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, Vec2};
use tessera_config::fx::RgbBackend;
use tessera_rgb::{Level, Summary};

use super::theme;
use super::widgets::{self, Action, Ctx};
use crate::device_layout::LiveDevice;
use crate::worker::Job;

/// The texts of the status widgets.
pub(crate) mod text {
    /// The button that tries again at once.
    pub(crate) const RETRY: &str = "Retry now";
    /// Its tooltip.
    pub(crate) const RETRY_HINT: &str =
        "Try to connect again at once instead of waiting for the next attempt (a working connection is opened anew)";
    /// The reason while the FX service does not report the device.
    pub(crate) const UNKNOWN: &str = "No status";
    /// The details while the FX service does not report the device.
    pub(crate) const UNKNOWN_DETAILS: &str = "Not reported by the FX service (not running, or RGB is disabled).";
    /// Between the status and where the cause lies.
    pub(crate) const CAUSE_SEPARATOR: &str = " · ";
}

/// Diameter of the status dot as a share of the height of a line of text.
const DOT_SIZE: f32 = 0.55;
/// Radius of the status dot on the device layout canvas, in points.
const CANVAS_DOT_RADIUS: f32 = 4.0;

/// A device's status without any drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct View {
    /// The colour of its dot; `None` while the FX service does not report the device.
    pub level: Option<Level>,
    /// The status in a few words ("Connected", "Unreachable").
    pub title: &'static str,
    /// Where the cause lies ("network or device – not Tessera"), while there is a problem.
    pub cause: Option<&'static str>,
    /// The details: the error, what to check, the timing.
    pub details: Vec<String>,
    /// Whether "Retry now" makes sense.
    pub can_retry: bool,
}

impl View {
    /// The status in one line: "Connected", "Unreachable · network or device – not Tessera".
    pub(crate) fn reason(&self) -> String {
        match self.cause {
            Some(cause) => format!("{}{}{cause}", self.title, text::CAUSE_SEPARATOR),
            None => self.title.to_owned(),
        }
    }
}

/// The status of a device at `now` (ms since the Unix epoch), `None`: not reported.
pub(crate) fn view(live: Option<&LiveDevice>, now: u64) -> View {
    let Some(live) = live else {
        return View {
            level: None,
            title: text::UNKNOWN,
            cause: None,
            details: vec![text::UNKNOWN_DETAILS.to_owned()],
            can_retry: false,
        };
    };
    let summary = live.summary(now);
    View {
        level: Some(summary.level),
        title: summary.title,
        cause: summary.cause.map(tessera_rgb::Cause::label),
        details: details(live, &summary, now),
        can_retry: live.can_retry(),
    }
}

/// The details of a status as lines: the error, what to check, the timing and the LED count.
fn details(live: &LiveDevice, summary: &Summary, now: u64) -> Vec<String> {
    let status = live.status();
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

/// The colour of a level (`None`: weak text).
fn color(level: Level) -> Option<Color32> {
    match level {
        Level::Ok => Some(widgets::ok()),
        Level::Warning => Some(widgets::warning()),
        Level::Error => Some(widgets::error()),
        Level::Pending | Level::Off => None,
    }
}

/// Text in the colour of a level.
fn styled(text: impl Into<String>, level: Option<Level>) -> RichText {
    let text = RichText::new(text);
    match level.and_then(color) {
        Some(c) => text.color(c),
        None => text.weak(),
    }
}

/// The status dot, as high as a line of text: filled in the status colour while the device runs
/// or has a problem, a ring while it connects, a short dash while it is disabled, nothing while
/// the FX service does not report it.
pub(crate) fn dot(ui: &mut Ui, level: Option<Level>) -> egui::Response {
    let height = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(height), Sense::hover());
    let radius = height * DOT_SIZE / 2.0;
    let weak = ui.visuals().weak_text_color();
    let painter = ui.painter();
    match level {
        Some(level @ (Level::Ok | Level::Warning | Level::Error)) => {
            painter.circle_filled(rect.center(), radius, color(level).unwrap_or(weak));
        }
        Some(Level::Pending) => {
            painter.circle_stroke(rect.center(), radius, Stroke::new(1.2_f32, weak));
        }
        Some(Level::Off) => {
            let half = Vec2::new(radius, 0.0);
            painter.line_segment([rect.center() - half, rect.center() + half], Stroke::new(1.5_f32, weak));
        }
        None => {}
    }
    response
}

/// The tooltip of a device in a list: its name and backend, the status and its details.
pub(crate) fn tooltip(name: &str, backend: RgbBackend, live: Option<&LiveDevice>, now: u64) -> String {
    let v = view(live, now);
    let mut tip = format!("{name} ({})", backend.label());
    if v.level.is_some() {
        tip.push('\n');
        tip.push_str(&v.reason());
    }
    for line in &v.details {
        tip.push('\n');
        tip.push_str(line);
    }
    tip
}

/// The sign and colour of a reported status for the one-line summary on a device's tile: a
/// filled dot in the status colour, a ring while it connects, a dash while it is disabled (both
/// in the secondary colour).
pub(crate) fn mark(level: Level) -> (&'static str, Color32) {
    let sign = match level {
        Level::Pending => "○",
        Level::Off => "–",
        Level::Ok | Level::Warning | Level::Error => "●",
    };
    (sign, color(level).unwrap_or_else(|| theme::palette().weak))
}

/// The status of a device on its subpage: the dot and the status in words with where the cause
/// lies, "Retry now" at the right while the device has a problem, and the details below (the
/// error in normal text, what to check and the timing in the secondary colour).
pub(crate) fn panel(ui: &mut Ui, ctx: &mut Ctx<'_>, live: Option<&LiveDevice>, now: u64) {
    let v = view(live, now);
    ui.horizontal(|ui| {
        dot(ui, v.level);
        ui.label(styled(v.title, v.level).strong());
        if let Some(cause) = v.cause {
            ui.label(RichText::new(format!("{}{cause}", text::CAUSE_SEPARATOR.trim_start())).weak());
        }
        if v.can_retry
            && let Some(live) = live
        {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(text::RETRY).on_hover_text(text::RETRY_HINT).clicked() {
                    ctx.act(Action::Job(Job::RgbRetry { device: Some(live.name.clone()) }));
                }
            });
        }
    });
    for (i, line) in v.details.iter().enumerate() {
        // The error itself in normal text, the rest weak.
        let first_is_error = i == 0 && live.is_some_and(|l| l.error.is_some());
        let line = if first_is_error { RichText::new(line) } else { RichText::new(line).weak() };
        ui.add(egui::Label::new(line).wrap());
    }
}

/// A small dot in the colour of the device's status at `centre` on the canvas (nothing while
/// the FX service does not report it, nor for a working device: only problems stand out).
pub(crate) fn canvas_dot(painter: &egui::Painter, centre: egui::Pos2, live: Option<&LiveDevice>, now: u64) {
    let Some(level) = view(live, now).level else { return };
    if let Some(c) = color(level).filter(|_| level != Level::Ok) {
        // Ringed in the page colour, so that it stands out on the live colours.
        painter.circle(centre, CANVAS_DOT_RADIUS, c, Stroke::new(1.5_f32, theme::palette().bg));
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
        let v = view(Some(&silent), now);
        assert_eq!(v.level, Some(Level::Warning));
        assert_eq!(v.reason(), "Not answering · network or device – not Tessera");
        let lines = &v.details;
        assert_eq!(lines[0], "Tessera sends its frames, but WLED 10.3.0.253:21324 does not answer");
        assert!(lines[1].starts_with("Tessera keeps sending"), "{lines:?}");
        assert_eq!(lines[2], "since 1 min, last frame now, 31 LEDs");
        assert!(silent.can_retry());

        let fine = device("connected", None, None);
        assert_eq!(view(Some(&fine), now).reason(), "Connected");
        let unknown = view(None, now);
        assert_eq!((unknown.level, unknown.title, unknown.can_retry), (None, text::UNKNOWN, false));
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

    /// A device's subpage shows its status, and "Retry now" asks the FX service to try again;
    /// the tile summary has the mark and the status in words.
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
        let devices = super::super::fx::devices;
        let device = |i: &str| UiState { sub: Some(super::super::pages::Sub::item("device", i)), ..UiState::default() };
        let texts = render(&mut d, &mut device("0"), &live, devices);
        assert!(shows(&texts, "Not found") && shows(&texts, "Retry now"), "{texts:?}");
        assert!(shows_part(&texts, "the device or its settings – not Tessera"), "{texts:?}");
        assert!(shows(&texts, "no Corsair cooler found"), "the error itself: {texts:?}");
        // The FX service does not report the second one (yet): nothing to retry.
        let texts = render(&mut d, &mut device("1"), &live, devices);
        assert!(shows(&texts, text::UNKNOWN) && !shows(&texts, text::RETRY), "{texts:?}");
        // The tiles: the status in words.
        let texts = render(&mut d, &mut UiState::default(), &live, devices);
        assert!(shows_part(&texts, "Not found"), "{texts:?}");
        let v = view(None, 0);
        assert_eq!((v.level, v.title, v.can_retry), (None, text::UNKNOWN, false));
        assert_eq!(mark(Level::Error), ("●", widgets::error()));
        assert_eq!(mark(Level::Pending).0, "○");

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
                egui::Shape::Text(t) if t.galley.text() == text::RETRY => Some(t.pos + t.galley.size() / 2.0),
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

    /// The dot is painted (not a glyph), in the status colour, as high as a line of text.
    #[test]
    fn the_dot_is_painted_in_the_status_colour() {
        use crate::ui::test_support::{frame, shapes, themed};
        let egui_ctx = themed(egui::Theme::Dark);
        let circles = |level| {
            let output = frame(&egui_ctx, Vec::new(), |ui| {
                dot(ui, level);
            });
            shapes(&output)
                .into_iter()
                .filter_map(|s| match s {
                    egui::Shape::Circle(c) => Some(c),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let error = circles(Some(Level::Error));
        assert_eq!(error.len(), 1);
        assert_eq!(error[0].fill, widgets::error());
        let height = egui_ctx.style().text_styles[&egui::TextStyle::Body].size;
        assert!(error[0].radius > 1.0 && error[0].radius <= height, "{}", error[0].radius);
        assert_eq!(circles(Some(Level::Ok))[0].fill, widgets::ok());
        // Connecting: a ring; disabled and not reported: no filled dot.
        assert_eq!(circles(Some(Level::Pending))[0].fill, Color32::TRANSPARENT);
        assert!(circles(Some(Level::Off)).is_empty() && circles(None).is_empty());
    }
}

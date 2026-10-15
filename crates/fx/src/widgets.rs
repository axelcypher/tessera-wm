//! Wallpaper widgets (`[[wallpaper.widgets]]`), platform independent.
//!
//! The service decides which widget is drawn on which monitor ([`WidgetPlan`], part of a
//! surface's plan). The render thread keeps a [`Widgets`] per surface: it runs the simulation of
//! every widget (the audio trace of [`tessera_config::trace`]) once per frame with the latest
//! audio analysis and turns it into a draw list of [`Capsule`]s (line segments with round ends,
//! and the dot) per widget, which the GPU draws over the composed wallpaper.
//!
//! A surface with widgets composites like a scene ([`overlay_layers`] when it has no image
//! layers), so the widgets animate at `[wallpaper] fps` while the background program keeps its
//! own rate. While no widget animates (an idle trace), the surface falls back to the rate of its
//! background; nothing is drawn for a widget that shows nothing.

use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tessera_config::fx::Parallax;
use tessera_config::trace::{AudioInput, Trace, TraceSettings, TraceState};
use tessera_config::widget::{DOT_SIZE_RANGE, THICKNESS_RANGE, WallpaperWidget, WidgetKind};

use crate::audio::AudioFrame;
use crate::plan::LayerPlan;

/// One widget on one monitor of a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetPlan {
    /// Position in `[[wallpaper.widgets]]`.
    pub index: usize,
    /// The monitor (index) it is drawn on.
    pub monitor: usize,
    /// The monitor's area on the surface in pixels: `[x, y, width, height]` (the whole surface
    /// for a per-monitor surface, a part of it in span mode).
    pub area: [f32; 4],
    /// Pixels per pixel at 100 % scaling (the monitor's DPI / 96).
    pub scale: f32,
    /// The settings.
    pub widget: Arc<WallpaperWidget>,
}

/// The layer plan of a surface with widgets but no scene: no image layers and no parallax, at
/// the widgets' frame rate.
#[must_use]
pub fn overlay_layers(fps: u32) -> LayerPlan {
    LayerPlan {
        scene: String::new(),
        parallax: Parallax { strength: 0.0, ..Parallax::default() },
        layers: Vec::new(),
        modified: Vec::new(),
        fps: fps.max(1),
    }
}

/// A line segment with round ends (or, with `a == b`, a disc) for the GPU, in surface pixels.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Capsule {
    /// One end.
    pub a: [f32; 2],
    /// The other end.
    pub b: [f32; 2],
    /// Half the line width (the radius of the dot).
    pub radius: f32,
    /// Opacity (the fading dot).
    pub alpha: f32,
}

/// How one widget is drawn in a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetDraw {
    /// The monitor's area on the surface (`[x, y, width, height]`, pixels); nothing is drawn
    /// outside it.
    pub area: [f32; 4],
    /// Straight RGB and the opacity (the colour's alpha times `opacity`).
    pub color: [f32; 4],
    /// Strength of the glow (0..1).
    pub glow: f32,
    /// How far the glow reaches beyond the line, in pixels.
    pub glow_radius: f32,
    /// The widget's capsules in the frame's list.
    pub capsules: Range<usize>,
    /// What the capsules cover, glow included: `[left, top, right, bottom]` in surface pixels,
    /// within `area`.
    pub bounds: [f32; 4],
}

/// The state of one widget for `tesserac fx status`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WidgetTelemetry {
    /// Position in `[[wallpaper.widgets]]`.
    pub index: usize,
    /// The monitor it is drawn on.
    pub monitor: usize,
    /// `drawing`, `silent`, `stopped` or `idle` (see [`TraceState`]).
    pub state: TraceState,
    /// Points of the line.
    pub samples: usize,
}

#[derive(Debug, Clone)]
struct Running {
    plan: WidgetPlan,
    trace: Trace,
}

/// The widgets of one surface.
#[derive(Debug, Default)]
pub struct Widgets {
    running: Vec<Running>,
    last: Option<Instant>,
    was_animating: bool,
}

impl Widgets {
    /// Follows the plan: widgets that stay keep their state (with new settings), new ones start
    /// idle, the others go.
    pub fn sync(&mut self, plans: &[WidgetPlan]) {
        let same = self.running.len() == plans.len() && self.running.iter().zip(plans).all(|(r, p)| r.plan == *p);
        if same {
            return;
        }
        let mut old = std::mem::take(&mut self.running);
        for plan in plans {
            let settings = TraceSettings::from_widget(&plan.widget);
            let kept = old.iter().position(|r| {
                (r.plan.index, r.plan.monitor, r.plan.widget.kind) == (plan.index, plan.monitor, plan.widget.kind)
            });
            let trace = match kept {
                Some(i) => {
                    let mut trace = old.swap_remove(i).trace;
                    trace.set_settings(settings);
                    trace
                }
                None => Trace::new(settings),
            };
            self.running.push(Running { plan: plan.clone(), trace });
        }
    }

    /// Whether the surface has no widgets.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    /// Advances every widget to `now` with the latest audio analysis.
    pub fn update(&mut self, now: Instant, audio: &AudioFrame) {
        let dt = self.last.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        self.last = Some(now);
        let input = AudioInput { level: audio.level, raw_level: audio.raw_level, beats: audio.beats, beat: audio.beat };
        for r in &mut self.running {
            let size = [r.plan.area[2], r.plan.area[3]];
            r.trace.step(dt, &input, size);
        }
    }

    /// The surface paused: the next update continues where it stopped (no jump for the time
    /// spent paused).
    pub const fn pause(&mut self) {
        self.last = None;
    }

    /// Whether any widget changes from frame to frame (the surface needs frames at the widget
    /// rate).
    #[must_use]
    pub fn animating(&self) -> bool {
        self.running.iter().any(|r| r.plan.widget.enabled && r.trace.animating())
    }

    /// Whether a widget waits for audio (the surface keeps looking at the audio analysis now
    /// and then, even while nothing moves).
    #[must_use]
    pub fn listening(&self) -> bool {
        self.running.iter().any(|r| r.plan.widget.enabled && r.plan.widget.uses_audio())
    }

    /// Whether the widgets just stopped animating (once): one more frame removes what they
    /// drew last.
    pub fn settled(&mut self) -> bool {
        let animating = self.animating();
        let settled = self.was_animating && !animating;
        self.was_animating = animating;
        settled
    }

    /// The draw list of this frame: the capsules of every widget that shows anything are
    /// appended to `capsules`, one [`WidgetDraw`] per such widget to `draws`.
    pub fn draw(&self, capsules: &mut Vec<Capsule>, draws: &mut Vec<WidgetDraw>) {
        let mut segments = Vec::new();
        for r in self.running.iter().filter(|r| r.plan.widget.enabled) {
            let w = &r.plan.widget;
            let [x, y, width, height] = r.plan.area;
            let color = w.color.to_f32();
            let alpha = color[3] * if w.opacity.is_finite() { w.opacity.clamp(0.0, 1.0) } else { 1.0 };
            if alpha <= 0.0 || width < 1.0 || height < 1.0 {
                continue;
            }
            let scale = if r.plan.scale.is_finite() { r.plan.scale.clamp(0.5, 4.0) } else { 1.0 };
            let clamp = |v: f32, (lo, hi): (f32, f32), d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
            let half = clamp(w.thickness, THICKNESS_RANGE, 2.5) * scale / 2.0;
            let glow = clamp(w.glow, (0.0, 1.0), 0.0);
            let glow_radius = if glow > 0.0 { (8.0 + 2.0 * half) * scale } else { 0.0 };
            let start = capsules.len();
            let size = [width, height];
            match w.kind {
                WidgetKind::AudioTrace => {
                    segments.clear();
                    r.trace.segments(size, &mut segments);
                    capsules.extend(segments.iter().map(|s| Capsule {
                        a: [x + s[0], y + s[1]],
                        b: [x + s[2], y + s[3]],
                        radius: half,
                        alpha: 1.0,
                    }));
                    let dot = clamp(w.dot_size, DOT_SIZE_RANGE, 0.0) * scale / 2.0;
                    if dot > 0.0
                        && let Some((p, a)) = r.trace.dot(size)
                    {
                        let p = [x + p[0], y + p[1]];
                        capsules.push(Capsule { a: p, b: p, radius: dot, alpha: a });
                    }
                }
            }
            let mine = &capsules[start..];
            if mine.is_empty() {
                continue;
            }
            let reach = |c: &Capsule| c.radius + glow_radius + 1.0;
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for c in mine {
                let e = reach(c);
                b = [
                    b[0].min(c.a[0].min(c.b[0]) - e),
                    b[1].min(c.a[1].min(c.b[1]) - e),
                    b[2].max(c.a[0].max(c.b[0]) + e),
                    b[3].max(c.a[1].max(c.b[1]) + e),
                ];
            }
            let bounds = [b[0].max(x), b[1].max(y), b[2].min(x + width), b[3].min(y + height)];
            if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
                capsules.truncate(start);
                continue;
            }
            draws.push(WidgetDraw {
                area: r.plan.area,
                color: [color[0], color[1], color[2], alpha],
                glow,
                glow_radius,
                capsules: start..capsules.len(),
                bounds,
            });
        }
    }

    /// The state of every widget.
    #[must_use]
    pub fn telemetry(&self) -> Vec<WidgetTelemetry> {
        self.running
            .iter()
            .map(|r| WidgetTelemetry {
                index: r.plan.index,
                monitor: r.plan.monitor,
                state: r.trace.state(),
                samples: r.trace.len(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tessera_config::widget::DotAfterSilence;

    use super::*;

    fn plan(index: usize, monitor: usize, area: [f32; 4], f: impl FnOnce(&mut WallpaperWidget)) -> WidgetPlan {
        let mut w = WallpaperWidget { silence_timeout: 1.0, ..WallpaperWidget::default() };
        f(&mut w);
        WidgetPlan { index, monitor, area, scale: 1.0, widget: Arc::new(w) }
    }

    fn music(beats: u32) -> AudioFrame {
        AudioFrame { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioFrame::default() }
    }

    /// Runs `seconds` at 60 frames per second from `*now`.
    fn run(widgets: &mut Widgets, now: &mut Instant, seconds: f32, audio: &AudioFrame) {
        for _ in 0..(seconds * 60.0) as usize {
            *now += Duration::from_micros(16_667);
            widgets.update(*now, audio);
        }
    }

    fn drawn(widgets: &Widgets) -> (Vec<Capsule>, Vec<WidgetDraw>) {
        let (mut capsules, mut draws) = (Vec::new(), Vec::new());
        widgets.draw(&mut capsules, &mut draws);
        (capsules, draws)
    }

    #[test]
    fn nothing_is_drawn_when_idle() {
        let mut widgets = Widgets::default();
        widgets.sync(&[plan(0, 0, [0.0, 0.0, 1920.0, 1080.0], |w| w.dot_after_silence = DotAfterSilence::Fade)]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &AudioFrame::default());
        assert!(!widgets.animating() && widgets.listening());
        assert_eq!(drawn(&widgets), (Vec::new(), Vec::new()), "no audio yet: nothing at all");
        assert!(!widgets.settled());

        run(&mut widgets, &mut now, 1.0, &music(0));
        assert!(widgets.animating());
        let (capsules, draws) = drawn(&widgets);
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].capsules, 0..capsules.len());
        assert!(capsules.len() > 100);
        assert!(!widgets.settled(), "still animating");
        assert_eq!(widgets.telemetry()[0].state, TraceState::Drawing);

        run(&mut widgets, &mut now, 8.0, &AudioFrame::default());
        assert_eq!(widgets.telemetry()[0].state, TraceState::Idle);
        assert!(!widgets.animating());
        assert!(widgets.settled(), "one more frame clears the last picture");
        assert!(!widgets.settled());
        assert_eq!(drawn(&widgets), (Vec::new(), Vec::new()));
    }

    #[test]
    fn widgets_draw_in_their_monitor_area() {
        let mut widgets = Widgets::default();
        let right = [1920.0, 0.0, 2560.0, 1440.0];
        widgets.sync(&[plan(0, 1, right, |w| {
            w.glow = 0.0;
            w.thickness = 3.0;
        })]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.2, &music(0));
        run(&mut widgets, &mut now, 0.5, &music(1));
        let (capsules, draws) = drawn(&widgets);
        let draw = &draws[0];
        assert_eq!((draw.area, draw.glow_radius), (right, 0.0));
        let dot = capsules.last().unwrap();
        assert_eq!(dot.a, dot.b);
        assert!((dot.a[0] - (1920.0 + 0.75 * 2560.0)).abs() < 1e-3, "{dot:?}");
        assert_eq!((dot.radius, dot.alpha), (4.0, 1.0));
        assert!(capsules[..capsules.len() - 1].iter().all(|c| c.radius == 1.5 && c.a[0] >= 1920.0));
        assert!(draw.bounds[0] >= 1920.0 && draw.bounds[2] <= 1920.0 + 2560.0, "{:?}", draw.bounds);
        assert!(draw.bounds[1] < 720.0 - 0.75 * 0.12 * 1440.0, "the spike is inside: {:?}", draw.bounds);
    }

    #[test]
    fn plans_keep_the_running_state() {
        let mut widgets = Widgets::default();
        let area = [0.0, 0.0, 1920.0, 1080.0];
        widgets.sync(&[plan(0, 0, area, |_| {}), plan(1, 0, area, |w| w.enabled = false)]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &music(0));
        let samples = widgets.telemetry()[0].samples;
        assert!(samples > 0);
        assert_eq!(drawn(&widgets).1.len(), 1, "disabled widgets are not drawn");
        // New settings keep the line; a removed widget goes.
        widgets.sync(&[plan(0, 0, area, |w| w.color = tessera_core::Color::rgb(255, 0, 0))]);
        let t = widgets.telemetry();
        assert_eq!((t.len(), t[0].samples), (1, samples));
        assert_eq!(drawn(&widgets).1[0].color, [1.0, 0.0, 0.0, 1.0]);
        // Paused for a minute: the line continues where it was.
        widgets.pause();
        now += Duration::from_secs(60);
        widgets.update(now, &music(0));
        assert_eq!(widgets.telemetry()[0].samples, samples, "no time passed for the widget");
        assert_eq!(widgets.telemetry()[0].state, TraceState::Drawing);
    }

    #[test]
    fn invisible_widgets_are_skipped() {
        let mut widgets = Widgets::default();
        let area = [0.0, 0.0, 1920.0, 1080.0];
        widgets.sync(&[
            plan(0, 0, area, |w| w.opacity = 0.0),
            plan(1, 0, area, |w| w.color = tessera_core::Color::TRANSPARENT),
            plan(2, 0, [0.0; 4], |_| {}),
        ]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &music(0));
        assert_eq!(drawn(&widgets), (Vec::new(), Vec::new()));
    }
}

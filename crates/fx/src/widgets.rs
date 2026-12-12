//! Wallpaper widgets (`[[wallpaper.widgets]]`), platform independent.
//!
//! The service decides which widget is drawn on which monitor ([`WidgetPlan`], part of a
//! surface's plan). The render thread keeps a [`Widgets`] per surface: it runs the simulation of
//! every audio trace ([`tessera_config::trace`]) once per frame with the latest audio analysis
//! and turns it into a draw list of [`Capsule`]s (line segments with round ends, and the dot)
//! per widget, which the GPU draws over the composed wallpaper. Lyrics widgets take the latest
//! result of the lyrics source instead ([`Widgets::set_lyrics`]) and are drawn as text
//! ([`Widgets::texts`], [`crate::lyrics`]); they change only at word times and animate only while
//! a word that broke off falls away ([`Widgets::pieces`]). Status tiles take the latest result of
//! the tile source ([`Widgets::set_tiles`]) for the status; what they show is a
//! [`crate::homelab::TileRequest`], drawn from a texture.
//!
//! While a widget animates, a surface without image layers composites like a scene
//! ([`overlay_layers`]), so the widgets animate at `[wallpaper] fps` while the background
//! program keeps its own rate ([`Widgets::wants_overlay`]). Idle widgets (nothing to draw, or a
//! dot that stands still) are drawn over the background's own frames without the extra
//! composite; nothing is drawn for a widget that shows nothing.
//!
//! The line is drawn as capsules; runs of segments that stay within [`MERGE_TOLERANCE`] of one
//! straight capsule are merged into it (flat stretches become a few long capsules), which keeps
//! the overdraw of the coverage pass low.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tessera_config::fx::Parallax;
use tessera_config::trace::{AudioInput, Trace, TraceSettings, TraceState, glow_radius};
use tessera_config::widget::{DOT_SIZE_RANGE, THICKNESS_RANGE, WallpaperWidget, WidgetKind};

use tessera_lyrics::{LyricsInfo, LyricsQuery};

use crate::audio::AudioFrame;
use crate::homelab::TileResults;
use crate::layers::IDLE_POLL_FPS;
use crate::lyrics::{BREAK_SECONDS, MAX_PIECES, ShownText, broken_piece, query_of, shown_text};
use crate::plan::LayerPlan;

/// How far a merged capsule may stray from the points of the line it replaces, in pixels.
pub const MERGE_TOLERANCE: f32 = 0.25;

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
    /// `drawing`, `silent`, `stopped` or `idle` (see [`TraceState`]); a lyrics widget is
    /// `drawing` while it shows text, else `idle`; a status tile is `idle` until the first answer
    /// of its system, then `drawing`.
    pub state: TraceState,
    /// Points of the line.
    pub samples: usize,
    /// Why a lyrics widget or a status tile cannot be drawn (no rasterizer or shader, a failed
    /// picture); the status then says `unavailable`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// Why the system of a status tile gives no figures (the tile shows `Error`); no secrets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_error: Option<String>,
}

/// What a status tile shows, for the status.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum TileShown {
    /// No answer yet.
    #[default]
    Loading,
    /// The figures of the last answer.
    Figures,
    /// `Error`, for this reason.
    Failing(String),
}

#[derive(Debug, Clone)]
struct Running {
    plan: WidgetPlan,
    trace: Trace,
    /// What a lyrics widget shows (`None`: nothing).
    text: Option<ShownText>,
    /// The words of a lyrics widget that broke off and fall away, oldest first.
    pieces: Vec<Piece>,
    /// What a status tile shows.
    tile: TileShown,
}

/// A word that broke off a line and falls away.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    /// The word ([`broken_piece`]).
    text: ShownText,
    /// Seconds since it broke off; `None` until the first update after that (so that the time
    /// since the last frame, which can be long over a still background, does not count).
    age: Option<f32>,
}

impl Running {
    fn is_trace(&self) -> bool {
        self.plan.widget.kind == WidgetKind::AudioTrace
    }

    fn is_lyrics(&self) -> bool {
        self.plan.widget.enabled && self.plan.widget.uses_lyrics()
    }

    fn is_tile(&self) -> bool {
        self.plan.widget.enabled && self.plan.widget.is_tile()
    }
}

/// Appends the capsules of a line given as segments (`[x0, y0, x1, y1]`, consecutive segments
/// joined end to start), moved by `offset`. A run of joined segments becomes one capsule while
/// every point of the run stays within [`MERGE_TOLERANCE`] of it (the cone intersection of
/// Zhao and Saalfeld: one pass, one `atan2` and `asin` per point).
fn push_merged(segments: &[[f32; 4]], offset: [f32; 2], radius: f32, out: &mut Vec<Capsule>) {
    let wrap = |a: f32| {
        if a > PI {
            a - 2.0 * PI
        } else if a < -PI {
            a + 2.0 * PI
        } else {
            a
        }
    };
    let mut i = 0;
    while i < segments.len() {
        let a = [segments[i][0], segments[i][1]];
        let mut end = [segments[i][2], segments[i][3]];
        // Directions from `a` (relative to `base`) a capsule may take to pass every point so far.
        let mut base: Option<f32> = None;
        let (mut lo, mut hi) = (-PI, PI);
        let mut farthest = 0.0f32;
        let mut j = i;
        loop {
            let p = [segments[j][2], segments[j][3]];
            let d = [p[0] - a[0], p[1] - a[1]];
            let r = d[0].hypot(d[1]);
            if j > i {
                // The capsule must end beyond the earlier points and point past all of them.
                if r < farthest {
                    break;
                }
                if r > MERGE_TOLERANCE
                    && let Some(b) = base
                {
                    let angle = wrap(d[1].atan2(d[0]) - b);
                    if angle < lo || angle > hi {
                        break;
                    }
                }
            }
            if r > MERGE_TOLERANCE {
                let b = *base.get_or_insert_with(|| d[1].atan2(d[0]));
                let angle = wrap(d[1].atan2(d[0]) - b);
                let w = (MERGE_TOLERANCE / r).asin();
                lo = lo.max(angle - w);
                hi = hi.min(angle + w);
            }
            farthest = farthest.max(r);
            end = p;
            j += 1;
            if j >= segments.len() || [segments[j][0], segments[j][1]] != end {
                break;
            }
        }
        out.push(Capsule {
            a: [offset[0] + a[0], offset[1] + a[1]],
            b: [offset[0] + end[0], offset[1] + end[1]],
            radius,
            alpha: 1.0,
        });
        i = j;
    }
}

/// The widgets of one surface.
#[derive(Debug)]
pub struct Widgets {
    running: Vec<Running>,
    last: Option<Instant>,
    was_animating: bool,
    /// Audio capture is on (`[wallpaper] audio`): audio widgets wait for it.
    audio: bool,
    /// The segments of a line (kept for its allocation).
    segments: Vec<[f32; 4]>,
    /// Why lyrics cannot be drawn on this surface (see [`Self::set_text_problem`]).
    text_problem: Option<String>,
    /// The id of the last word that broke off ([`ShownText::piece`]).
    pieces_made: u64,
    /// Why status tiles cannot be drawn on this surface (see [`Self::set_tile_problem`]).
    tile_problem: Option<String>,
}

impl Default for Widgets {
    fn default() -> Self {
        Self {
            running: Vec::new(),
            last: None,
            was_animating: false,
            audio: true,
            segments: Vec::new(),
            text_problem: None,
            pieces_made: 0,
            tile_problem: None,
        }
    }
}

impl Widgets {
    /// Whether audio capture is on (`[wallpaper] audio`, on by default). Without it audio widgets
    /// do not wait for audio ([`Self::listening`]).
    pub const fn set_audio(&mut self, on: bool) {
        self.audio = on;
    }

    /// Follows the plan: widgets that stay keep their state (with new settings), new ones start
    /// idle, the others go. Returns whether anything changed.
    pub fn sync(&mut self, plans: &[WidgetPlan]) -> bool {
        let same = self.running.len() == plans.len() && self.running.iter().zip(plans).all(|(r, p)| r.plan == *p);
        if same {
            return false;
        }
        let mut old = std::mem::take(&mut self.running);
        for plan in plans {
            let settings = TraceSettings::from_widget(&plan.widget);
            let kept = old.iter().position(|r| {
                (r.plan.index, r.plan.monitor, r.plan.widget.kind) == (plan.index, plan.monitor, plan.widget.kind)
            });
            let (trace, text, pieces, tile) = match kept {
                Some(i) => {
                    let Running { mut trace, text, pieces, plan: before, tile } = old.swap_remove(i);
                    trace.set_settings(settings);
                    // Falling words keep falling while nothing changed for them.
                    let pieces = if before == *plan { pieces } else { Vec::new() };
                    (trace, text, pieces, tile)
                }
                None => (Trace::new(settings), None, Vec::new(), TileShown::Loading),
            };
            self.running.push(Running { plan: plan.clone(), trace, text, pieces, tile });
        }
        true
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
        let input = AudioInput {
            level: audio.level,
            bass: audio.bass,
            mid: audio.mid,
            treble: audio.treble,
            raw_level: audio.raw_level,
            beats: audio.beats,
            beat: audio.beat,
            band_beats: audio.band_beats,
            band_beat: audio.band_beat,
        };
        for r in &mut self.running {
            if r.is_trace() {
                let size = [r.plan.area[2], r.plan.area[3]];
                r.trace.step(dt, &input, size);
            }
            for piece in &mut r.pieces {
                piece.age = Some(piece.age.map_or(0.0, |age| age + dt));
            }
            r.pieces.retain(|p| p.age.is_none_or(|age| age < BREAK_SECONDS));
        }
    }

    /// The surface paused: the next update continues where it stopped (no jump for the time
    /// spent paused). Words that were falling are gone when it resumes.
    pub fn pause(&mut self) {
        self.last = None;
        for r in &mut self.running {
            r.pieces.clear();
        }
    }

    /// Whether any widget changes from frame to frame (the surface needs frames at the widget
    /// rate): an audio trace that moves, or a lyrics widget with a word falling away.
    #[must_use]
    pub fn animating(&self) -> bool {
        self.running.iter().any(|r| {
            r.plan.widget.enabled && ((r.is_trace() && r.trace.animating()) || (r.is_lyrics() && !r.pieces.is_empty()))
        })
    }

    /// Takes the latest results of the lyrics source (per query; a query without a result shows
    /// nothing). Returns whether the text of any lyrics widget changed (it must be drawn anew).
    /// When the last word of the line a widget shows breaks off, that word starts to fall away
    /// ([`Self::pieces`]); a line seen for the first time with its last word gone (after a
    /// pause or a new plan) shows without it, nothing falls.
    pub fn set_lyrics(&mut self, infos: &HashMap<LyricsQuery, Option<LyricsInfo>>) -> bool {
        let mut changed = false;
        for r in &mut self.running {
            let text = if r.is_lyrics() {
                let info = infos.get(&query_of(&r.plan.widget)).and_then(Option::as_ref);
                shown_text(info, &r.plan.widget)
            } else {
                None
            };
            if r.text != text {
                let breaks = match (&r.text, &text) {
                    (Some(old), Some(new)) => new.broken && !old.broken && old.text == new.text,
                    _ => false,
                };
                let id = self.pieces_made.wrapping_add(1).max(1);
                if let Some(piece) = text.as_ref().filter(|_| breaks).and_then(|t| broken_piece(t, id)) {
                    self.pieces_made = id;
                    if r.pieces.len() >= MAX_PIECES {
                        r.pieces.remove(0);
                    }
                    r.pieces.push(Piece { text: piece, age: None });
                }
                r.text = text;
                changed = true;
            }
        }
        changed
    }

    /// Takes the latest results of the tile source for the status (a tile without a result is
    /// loading).
    pub fn set_tiles(&mut self, results: &TileResults) {
        for r in self.running.iter_mut().filter(|r| r.plan.widget.is_tile()) {
            let result = tessera_homelab::TileQuery::of(&r.plan.widget).and_then(|q| results.get(&q));
            r.tile = match result.map(|x| &x.data) {
                None => TileShown::Loading,
                Some(Ok(_)) => TileShown::Figures,
                Some(Err(e)) => TileShown::Failing(e.detail.clone()),
            };
        }
    }

    /// Why status tiles cannot be drawn on this surface (`None`: they can); the telemetry
    /// reports it for every status tile.
    pub fn set_tile_problem(&mut self, problem: Option<String>) {
        self.tile_problem = problem;
    }

    /// Whether the surface has an enabled status tile.
    #[must_use]
    pub fn has_tiles(&self) -> bool {
        self.running.iter().any(Running::is_tile)
    }

    /// The plans of the widgets (for the status tiles' [`crate::homelab::TileRequest`]s).
    pub fn plans(&self) -> impl Iterator<Item = &WidgetPlan> {
        self.running.iter().map(|r| &r.plan)
    }

    /// Why the text of lyrics widgets cannot be drawn on this surface (`None`: it can); the
    /// telemetry reports it for every lyrics widget.
    pub fn set_text_problem(&mut self, problem: Option<String>) {
        self.text_problem = problem;
    }

    /// Whether the surface has an enabled lyrics widget.
    #[must_use]
    pub fn has_lyrics(&self) -> bool {
        self.running.iter().any(Running::is_lyrics)
    }

    /// The lyrics widgets that show anything, with their text.
    pub fn texts(&self) -> impl Iterator<Item = (&WidgetPlan, &ShownText)> {
        self.running
            .iter()
            .filter(|r| r.is_lyrics())
            .filter_map(|r| r.text.as_ref().filter(|t| !t.is_blank()).map(|t| (&r.plan, t)))
    }

    /// The words that broke off and fall away, with their widgets (drawn turned and moved by
    /// [`crate::lyrics::break_pose`] at their [`Self::piece_age`]).
    pub fn pieces(&self) -> impl Iterator<Item = (&WidgetPlan, &ShownText)> {
        self.running.iter().filter(|r| r.is_lyrics()).flat_map(|r| r.pieces.iter().map(move |p| (&r.plan, &p.text)))
    }

    /// Seconds since `piece` broke off (`None`: it is not falling, or not since the last
    /// update).
    #[must_use]
    pub fn piece_age(&self, piece: &ShownText) -> Option<f32> {
        self.running.iter().filter(|r| r.is_lyrics()).flat_map(|r| &r.pieces).find(|p| p.text == *piece)?.age
    }

    /// Whether a widget waits for audio (the surface keeps looking at the audio analysis now
    /// and then, even while nothing moves). Never while audio capture is off.
    #[must_use]
    pub fn listening(&self) -> bool {
        self.audio && self.running.iter().any(|r| r.plan.widget.enabled && r.plan.widget.uses_audio())
    }

    /// Whether a surface without image layers needs the composite of a scene for its widgets
    /// ([`overlay_layers`]): while a widget animates (at `[wallpaper] fps`, whatever the rate of
    /// the background), and while a widget waits for audio over a background that is drawn less
    /// often than [`IDLE_POLL_FPS`] (`background_fps`, `None` for a still one), which would
    /// notice the audio late or never. Otherwise the widgets are drawn over the background's
    /// own frames.
    #[must_use]
    pub fn wants_overlay(&self, background_fps: Option<u32>) -> bool {
        !self.running.is_empty()
            && (self.animating() || (self.listening() && background_fps.is_none_or(|fps| fps < IDLE_POLL_FPS)))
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
    pub fn draw(&mut self, capsules: &mut Vec<Capsule>, draws: &mut Vec<WidgetDraw>) {
        let segments = &mut self.segments;
        for r in self.running.iter().filter(|r| r.plan.widget.enabled) {
            let w = &r.plan.widget;
            let [x, y, width, height] = r.plan.area;
            let color = w.color().to_f32();
            let alpha = color[3] * if w.opacity.is_finite() { w.opacity.clamp(0.0, 1.0) } else { 1.0 };
            if alpha <= 0.0 || width < 1.0 || height < 1.0 {
                continue;
            }
            let scale = if r.plan.scale.is_finite() { r.plan.scale.clamp(0.5, 4.0) } else { 1.0 };
            let clamp = |v: f32, (lo, hi): (f32, f32), d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
            let thickness = clamp(w.thickness, THICKNESS_RANGE, 2.5);
            let half = thickness * scale / 2.0;
            let glow = clamp(w.glow, (0.0, 1.0), 0.0);
            let glow_radius = glow_radius(thickness, glow, scale);
            let start = capsules.len();
            let size = [width, height];
            match w.kind {
                WidgetKind::AudioTrace => {
                    segments.clear();
                    r.trace.segments(size, segments);
                    push_merged(segments, [x, y], half, capsules);
                    let dot = clamp(w.dot_size, DOT_SIZE_RANGE, 0.0) * scale / 2.0;
                    if dot > 0.0
                        && let Some((p, a)) = r.trace.dot(size)
                    {
                        let p = [x + p[0], y + p[1]];
                        capsules.push(Capsule { a: p, b: p, radius: dot, alpha: a });
                    }
                }
                // Lyrics are text and status tiles pictures, drawn from textures of their own.
                WidgetKind::Lyrics
                | WidgetKind::Kubernetes
                | WidgetKind::Glances
                | WidgetKind::CrontabUi
                | WidgetKind::BackupUi
                | WidgetKind::Gatus
                | WidgetKind::ArgoCd
                | WidgetKind::Komodo => continue,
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
                state: match (r.plan.widget.kind, &r.text) {
                    (WidgetKind::AudioTrace, _) => r.trace.state(),
                    (WidgetKind::Lyrics, Some(t)) if !t.is_blank() => TraceState::Drawing,
                    (WidgetKind::Lyrics, _) => TraceState::Idle,
                    _ if r.tile == TileShown::Loading || crate::homelab::hidden(&r.plan.widget) => TraceState::Idle,
                    _ => TraceState::Drawing,
                },
                samples: if r.is_trace() { r.trace.len() } else { 0 },
                problem: if r.is_lyrics() {
                    self.text_problem.clone()
                } else if r.is_tile() {
                    if tessera_homelab::TileQuery::of(&r.plan.widget).is_none() {
                        // Not drawn and never fetched; the configuration check says why.
                        Some("the tile has no usable url".to_owned())
                    } else if crate::homelab::hidden(&r.plan.widget) {
                        Some("opacity is 0: the tile is hidden and not asked".to_owned())
                    } else {
                        self.tile_problem.clone()
                    }
                } else {
                    None
                },
                source_error: match &r.tile {
                    TileShown::Failing(e) if r.is_tile() => Some(e.clone()),
                    _ => None,
                },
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

    fn drawn(widgets: &mut Widgets) -> (Vec<Capsule>, Vec<WidgetDraw>) {
        let (mut capsules, mut draws) = (Vec::new(), Vec::new());
        widgets.draw(&mut capsules, &mut draws);
        (capsules, draws)
    }

    /// A failing tile reports why in `source_error` (the path and the reason, never the
    /// address); a tile without a usable url reports that as its problem.
    #[test]
    fn tiles_report_their_source() {
        use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};
        use tessera_homelab::{Fetch, Secrets, TileQuery, TileResult, fetch_tile};

        struct Down;
        impl Fetch for Down {
            fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
                Err(FetchError::Unreachable(format!("{}: the operation timed out", request.url)))
            }
        }
        struct NoSecrets;
        impl Secrets for NoSecrets {
            fn read(&self, _: &tessera_config::secret::SecretRef) -> Result<String, tessera_homelab::SecretError> {
                Err(tessera_homelab::SecretError::Missing("none".into()))
            }
        }
        let area = [0.0, 0.0, 1920.0, 1080.0];
        let gatus = plan(0, 0, area, |w| {
            w.kind = WidgetKind::Gatus;
            w.url = "https://gatus.example.internal".into();
        });
        let broken = plan(1, 0, area, |w| {
            w.kind = WidgetKind::Gatus;
            w.url = "https://gatus.example.internal:99999".into();
        });
        let q = TileQuery::of(&gatus.widget).unwrap();
        let e = fetch_tile(&q, &Down, &NoSecrets).unwrap_err();
        let mut results = TileResults::new();
        let now = chrono::Utc::now();
        results.insert(q, TileResult { data: Err(e), at: now, failing_since: Some(now) });
        let mut widgets = Widgets::default();
        widgets.sync(&[gatus, broken]);
        widgets.set_tiles(&results);
        let t = widgets.telemetry();
        let source_error = t[0].source_error.clone().unwrap();
        assert!(!source_error.contains("example.internal"), "{source_error}");
        assert!(source_error.starts_with("/api/v1/endpoints/statuses") && source_error.contains("timed out"));
        assert_eq!((t[0].problem.as_deref(), t[1].source_error.as_deref()), (None, None));
        assert_eq!(t[1].problem.as_deref(), Some("the tile has no usable url"));
    }

    #[test]
    fn nothing_is_drawn_when_idle() {
        let mut widgets = Widgets::default();
        widgets.sync(&[plan(0, 0, [0.0, 0.0, 1920.0, 1080.0], |w| w.dot_after_silence = DotAfterSilence::Fade)]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &AudioFrame::default());
        assert!(!widgets.animating() && widgets.listening());
        assert_eq!(drawn(&mut widgets), (Vec::new(), Vec::new()), "no audio yet: nothing at all");
        assert!(!widgets.settled());

        run(&mut widgets, &mut now, 1.0, &music(0));
        assert!(widgets.animating());
        let (capsules, draws) = drawn(&mut widgets);
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].capsules, 0..capsules.len());
        assert!(capsules.len() > 10, "{}", capsules.len());
        assert!(!widgets.settled(), "still animating");
        assert_eq!(widgets.telemetry()[0].state, TraceState::Drawing);

        run(&mut widgets, &mut now, 8.0, &AudioFrame::default());
        assert_eq!(widgets.telemetry()[0].state, TraceState::Idle);
        assert!(!widgets.animating());
        assert!(widgets.settled(), "one more frame clears the last picture");
        assert!(!widgets.settled());
        assert_eq!(drawn(&mut widgets), (Vec::new(), Vec::new()));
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
        let (capsules, draws) = drawn(&mut widgets);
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
        assert_eq!(drawn(&mut widgets).1.len(), 1, "disabled widgets are not drawn");
        // New settings keep the line; a removed widget goes.
        widgets.sync(&[plan(0, 0, area, |w| w.color = Some(tessera_core::Color::rgb(255, 0, 0)))]);
        let t = widgets.telemetry();
        assert_eq!((t.len(), t[0].samples), (1, samples));
        assert_eq!(drawn(&mut widgets).1[0].color, [1.0, 0.0, 0.0, 1.0]);
        // Paused for a minute: the line continues where it was.
        widgets.pause();
        now += Duration::from_secs(60);
        widgets.update(now, &music(0));
        assert_eq!(widgets.telemetry()[0].samples, samples, "no time passed for the widget");
        assert_eq!(widgets.telemetry()[0].state, TraceState::Drawing);
    }

    /// Distance of `p` from the capsule axis `a`–`b`.
    fn distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
        let ab = [b[0] - a[0], b[1] - a[1]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1];
        let t = if len2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
        (p[0] - a[0] - ab[0] * t).hypot(p[1] - a[1] - ab[1] * t)
    }

    /// Merged capsules follow the line within the tolerance, keep its gaps and ends, and turn the
    /// flat stretches into a few long capsules.
    #[test]
    fn segments_are_merged_within_the_tolerance() {
        for (speed, jitter, direction) in
            [(0.2, 0.1, 0.0), (0.2, 1.0, 30.0), (0.02, 0.1, 270.0), (1.0, 0.0, 180.0), (0.01, 1.0, 135.0)]
        {
            let w = WallpaperWidget {
                speed,
                jitter,
                silence_timeout: 1.0,
                direction: tessera_config::widget::TraceDirection::Degrees(direction),
                ..WallpaperWidget::default()
            };
            let mut trace = Trace::new(TraceSettings::from_widget(&w));
            let size = [1920.0, 1080.0];
            let mut beats = 0;
            for frame in 0..480 {
                if frame % 30 == 3 {
                    beats += 1;
                }
                // Music, a pause that stops the line, and music again (a gap).
                let audio = if (250..400).contains(&frame) {
                    AudioInput { beats, ..AudioInput::default() }
                } else {
                    AudioInput { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioInput::default() }
                };
                trace.step(1.0 / 60.0, &audio, size);
            }
            let mut segments = Vec::new();
            trace.segments(size, &mut segments);
            let mut capsules = Vec::new();
            push_merged(&segments, [0.0, 0.0], 1.5, &mut capsules);
            assert!(
                jitter > 0.1 || capsules.len() * 3 < segments.len(),
                "{speed}: {} of {}",
                capsules.len(),
                segments.len()
            );
            for s in &segments {
                for p in [[s[0], s[1]], [s[2], s[3]]] {
                    let near = capsules.iter().map(|c| distance(p, c.a, c.b)).fold(f32::MAX, f32::min);
                    assert!(near <= MERGE_TOLERANCE + 1e-3, "{speed} {direction}: {p:?} is {near} px off");
                }
            }
            // The capsules join like the segments: the line starts at the dot, ends where it
            // ended, and the gap stays open.
            assert_eq!(capsules[0].a, [segments[0][0], segments[0][1]]);
            let last = segments[segments.len() - 1];
            assert_eq!(capsules[capsules.len() - 1].b, [last[2], last[3]]);
            let segment_gaps = segments.windows(2).filter(|w| w[0][2..] != w[1][..2]).count();
            let capsule_gaps = capsules.windows(2).filter(|w| w[0].b != w[1].a).count();
            assert_eq!(capsule_gaps, segment_gaps, "{speed} {direction}");
            assert!(speed > 0.02 || segment_gaps == 1, "{speed} {direction}: the old rest is still visible");
            assert!(capsules.iter().all(|c| c.radius == 1.5 && c.alpha == 1.0));
        }
        // The offset moves every capsule.
        let mut moved = Vec::new();
        push_merged(&[[0.0, 0.0, 4.0, 0.0], [4.0, 0.0, 8.0, 0.1]], [10.0, 20.0], 1.0, &mut moved);
        assert_eq!(moved, [Capsule { a: [10.0, 20.0], b: [18.0, 20.1], radius: 1.0, alpha: 1.0 }]);
    }

    /// Without audio capture, audio widgets do not wait for audio; idle widgets need the scene
    /// composite only over a background drawn too rarely to notice the audio.
    #[test]
    fn idle_widgets_need_no_overlay() {
        let mut widgets = Widgets::default();
        assert!(!widgets.wants_overlay(None), "no widgets");
        widgets.sync(&[plan(0, 0, [0.0, 0.0, 1920.0, 1080.0], |_| {})]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &AudioFrame::default());
        assert!(widgets.listening() && !widgets.animating());
        assert!(widgets.wants_overlay(None), "a still background: the overlay polls for audio");
        assert!(widgets.wants_overlay(Some(10)), "a slow background");
        assert!(!widgets.wants_overlay(Some(IDLE_POLL_FPS)), "the background's frames look often enough");
        widgets.set_audio(false);
        assert!(!widgets.listening() && !widgets.wants_overlay(None), "no audio, nothing to wait for");
        widgets.set_audio(true);
        run(&mut widgets, &mut now, 0.5, &music(0));
        assert!(widgets.wants_overlay(Some(60)), "an animating widget always");
        run(&mut widgets, &mut now, 8.0, &AudioFrame::default());
        assert!(!widgets.animating() && !widgets.wants_overlay(Some(30)));
    }

    /// The renderer hands the band levels to the trace: `band = "bass"` follows the bass.
    #[test]
    fn widgets_follow_their_band() {
        let mut widgets = Widgets::default();
        widgets.sync(&[plan(0, 0, [0.0, 0.0, 1920.0, 1080.0], |w| {
            w.mode = tessera_config::widget::TraceMode::Level;
            w.band = tessera_config::widget::TraceBand::Bass;
            w.jitter = 0.0;
        })]);
        let mut now = Instant::now();
        let audio =
            AudioFrame { level: 0.2, bass: 0.8, mid: 0.1, treble: 0.1, raw_level: 0.6, ..AudioFrame::default() };
        run(&mut widgets, &mut now, 0.5, &audio);
        let (capsules, _) = drawn(&mut widgets);
        let dot = capsules.last().unwrap();
        assert!((dot.a[1] - (540.0 - 0.8 * 0.12 * 1080.0)).abs() < 0.5, "{dot:?}");
    }

    fn lyrics_plan(index: usize, monitor: usize, f: impl FnOnce(&mut WallpaperWidget)) -> WidgetPlan {
        plan(index, monitor, [0.0, 0.0, 1920.0, 1080.0], |w| {
            w.kind = WidgetKind::Lyrics;
            f(w);
        })
    }

    fn sung(words: &str) -> Option<LyricsInfo> {
        Some(LyricsInfo {
            title: "Song".into(),
            artist: "Band".into(),
            album: String::new(),
            playing: true,
            status: tessera_lyrics::LyricsStatus::Ready {
                source: tessera_lyrics::LyricsSource::Cache,
                estimated: false,
                music: false,
            },
            sung: words.into(),
            line: "Hello there world".into(),
            over: false,
            next: String::new(),
        })
    }

    /// Lyrics widgets show the result of their query, change only with it, never animate and
    /// draw no capsules.
    #[test]
    fn lyrics_widgets_follow_the_lyrics_source() {
        let mut widgets = Widgets::default();
        widgets.sync(&[
            lyrics_plan(0, 0, |_| {}),
            lyrics_plan(1, 0, |w| w.offset_ms = 500),
            lyrics_plan(2, 0, |w| w.enabled = false),
            plan(3, 0, [0.0, 0.0, 1920.0, 1080.0], |_| {}),
        ]);
        assert!(widgets.has_lyrics());
        let mut infos = HashMap::new();
        assert!(!widgets.set_lyrics(&infos), "nothing plays: nothing shown, nothing changed");
        assert_eq!(widgets.texts().count(), 0);
        infos.insert(LyricsQuery::new(None, None, None), sung("Hello"));
        infos.insert(LyricsQuery::new(Some(500), None, None), sung(""));
        assert!(widgets.set_lyrics(&infos));
        let texts: Vec<_> = widgets.texts().map(|(p, t)| (p.index, t.text[..t.visible].to_owned())).collect();
        assert_eq!(texts, [(0, "Hello".to_owned())], "the other one has no sung word yet, the third is off");
        assert!(!widgets.set_lyrics(&infos), "the same result changes nothing");
        infos.insert(LyricsQuery::new(None, None, None), sung("Hello there"));
        assert!(widgets.set_lyrics(&infos));
        // Lyrics never animate, do not listen for audio and draw no capsules.
        widgets.sync(&[lyrics_plan(0, 0, |_| {})]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &AudioFrame::default());
        assert!(!widgets.animating() && !widgets.listening() && !widgets.wants_overlay(None));
        assert_eq!(drawn(&mut widgets), (Vec::new(), Vec::new()));
        assert_eq!(widgets.texts().count(), 1, "new settings keep the text");
        let t = widgets.telemetry();
        assert_eq!((t[0].state, t[0].samples), (TraceState::Drawing, 0));
        // The source stopped: hidden.
        assert!(widgets.set_lyrics(&HashMap::new()));
        assert_eq!(widgets.telemetry()[0].state, TraceState::Idle);
        // P9v9-N3: a surface that cannot draw text says why, for its lyrics widgets only.
        widgets.sync(&[lyrics_plan(0, 0, |_| {}), plan(1, 0, [0.0, 0.0, 1920.0, 1080.0], |_| {})]);
        widgets.set_text_problem(Some("no rasterizer".into()));
        let t = widgets.telemetry();
        assert_eq!((t[0].problem.as_deref(), t[1].problem.as_deref()), (Some("no rasterizer"), None));
        widgets.set_text_problem(None);
        assert_eq!(widgets.telemetry()[0].problem, None);
    }

    /// `last_word = "break-off"`: once the last word was sung the line loses it and the word falls
    /// for `BREAK_SECONDS`, counted from the first frame after that; meanwhile the widget
    /// animates, then it settles. Seen first with the word gone, nothing falls.
    #[test]
    fn a_broken_off_word_falls_then_the_widget_settles() {
        let breaking = |w: &mut WallpaperWidget| w.last_word = tessera_config::widget::LastWord::BreakOff;
        let over = |words: &str| sung(words).map(|i| LyricsInfo { over: true, ..i });
        let mut widgets = Widgets::default();
        widgets.sync(&[lyrics_plan(0, 0, breaking)]);
        let q = LyricsQuery::new(None, None, None);
        let mut infos = HashMap::new();
        infos.insert(q.clone(), sung("Hello there world"));
        widgets.set_lyrics(&infos);
        let mut now = Instant::now();
        widgets.update(now, &AudioFrame::default());
        assert!(widgets.pieces().next().is_none() && !widgets.animating());

        infos.insert(q.clone(), over("Hello there world"));
        assert!(widgets.set_lyrics(&infos));
        let line: Vec<_> = widgets.texts().map(|(_, t)| t.text[..t.visible].to_owned()).collect();
        assert_eq!(line, ["Hello there "]);
        let pieces: Vec<_> = widgets.pieces().map(|(p, t)| (p.index, t.text[t.from..t.visible].to_owned())).collect();
        assert_eq!(pieces, [(0, "world".to_owned())]);
        assert!(widgets.animating() && widgets.wants_overlay(None), "frames while it falls");
        assert!(!widgets.settled());
        let piece = widgets.pieces().next().map(|(_, t)| t.clone()).unwrap();
        assert_eq!(widgets.piece_age(&piece), None, "not before the next update");
        // Seconds since the last frame (a still background) do not count.
        now += Duration::from_secs(5);
        widgets.update(now, &AudioFrame::default());
        assert_eq!(widgets.piece_age(&piece), Some(0.0));
        run(&mut widgets, &mut now, 0.5, &AudioFrame::default());
        assert!(widgets.piece_age(&piece).is_some_and(|a| (a - 0.5).abs() < 0.02));
        // The next line comes while it falls: it keeps falling.
        infos.insert(q.clone(), sung("Second"));
        assert!(widgets.set_lyrics(&infos));
        assert_eq!(widgets.pieces().count(), 1);
        run(&mut widgets, &mut now, BREAK_SECONDS, &AudioFrame::default());
        assert!(widgets.pieces().next().is_none() && !widgets.animating());
        assert!(widgets.settled(), "one more frame removes what it drew last");

        // A line seen first with its last word gone (after a pause, a new plan): nothing falls.
        widgets.sync(&[lyrics_plan(0, 0, |w| {
            breaking(w);
            w.font_size = 40.0;
        })]);
        infos.insert(q.clone(), over("Hello there world"));
        widgets.set_lyrics(&infos);
        assert!(widgets.pieces().next().is_none());
        // A pause drops falling words; the default keeps the word in the line.
        infos.insert(q.clone(), sung("Hello there world"));
        widgets.set_lyrics(&infos);
        infos.insert(q.clone(), over("Hello there world"));
        widgets.set_lyrics(&infos);
        assert_eq!(widgets.pieces().count(), 1);
        widgets.pause();
        assert!(widgets.pieces().next().is_none());
        widgets.sync(&[lyrics_plan(0, 0, |_| {})]);
        widgets.set_lyrics(&infos);
        assert!(widgets.pieces().next().is_none());
        assert_eq!(widgets.texts().map(|(_, t)| t.visible).collect::<Vec<_>>(), ["Hello there world".len()]);
    }

    #[test]
    fn invisible_widgets_are_skipped() {
        let mut widgets = Widgets::default();
        let area = [0.0, 0.0, 1920.0, 1080.0];
        widgets.sync(&[
            plan(0, 0, area, |w| w.opacity = 0.0),
            plan(1, 0, area, |w| w.color = Some(tessera_core::Color::TRANSPARENT)),
            plan(2, 0, [0.0; 4], |_| {}),
        ]);
        let mut now = Instant::now();
        run(&mut widgets, &mut now, 0.5, &music(0));
        assert_eq!(drawn(&mut widgets), (Vec::new(), Vec::new()));
    }
}

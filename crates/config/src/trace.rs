//! The audio trace widget ("heart monitor") as a pure simulation, shared by the renderer
//! (`tessera-fx`) and the live preview of the settings app, so that both draw the same line.
//!
//! A dot sits at its anchor (`position`). While audio plays it emits *samples* of its
//! displacement at a fixed rate; a sample's age gives its distance from the dot along the travel
//! direction (`age × speed`), so the trail scrolls away and leaves the monitor, where it is
//! dropped. The displacement is perpendicular to the travel direction ([`normal`]): in
//! [`TraceMode::Beat`] every beat starts a heart beat [`pulse`] (dip, spike, overshoot, back to
//! the baseline) scaled by its strength, with a little loudness jitter in between; in
//! [`TraceMode::Level`] the dot follows the loudness.
//!
//! `band` chooses the part of the spectrum: with [`TraceBand::All`] the level is the overall
//! loudness and the beats come from the beat detection of the audio analysis. With a band
//! (bass, mid, treble) the level is that band's level and the beats are the onsets the analysis
//! finds in that band ([`AudioInput::band_beats`]: every clear rise of the band, without the
//! rules for the beat). Either way a beat needs the strength `(1 − sensitivity) / 2`.
//! `smoothing` adds an exponential smoothing of the level that the level mode and the jitter
//! follow (frame rate independent); the beats are not smoothed.
//!
//! Silence (loudness below `silence_threshold`) brings the dot back to the baseline, so the line
//! goes flat. After `silence_timeout` seconds of silence no samples are added any more and the
//! rest of the line travels out ([`TraceState`]: drawing → silent → stopped → idle). Only audio
//! starts a new line, at the dot.
//!
//! The sample rate follows the speed (about 1000 samples per monitor width, 100 to 480 per
//! second), but it never exceeds what [`MAX_SAMPLES`] can hold for the whole way from the dot
//! past the farthest edge. Slow lines on large or tall monitors are therefore sampled more
//! coarsely instead of being cut off. Every corner of a pulse (dip, spike, overshoot, end) gets
//! a sample of its own in place of the next regular one, so the spikes keep their height at any
//! sampling. The corner samples run at most a few intervals ahead of the regular ones
//! (`CORNER_LEAD`), so the ring budget holds at any beat rate; only when the corners come
//! more often than the sampling allows do some dips, overshoots or ends go without a sample of
//! their own (the spikes come first).
//!
//! Everything is a function of the time passed to [`Trace::step`], which makes the behaviour
//! testable with an injected clock.

use std::collections::VecDeque;
use std::f32::consts::PI;

use serde::Serialize;

use crate::widget::{
    AMPLITUDE_RANGE, DotAfterSilence, POSITION_RANGE, SILENCE_TIMEOUT_RANGE, SPEED_RANGE, TraceBand, TraceMode,
    WallpaperWidget,
};

/// Duration of one heart beat pulse in seconds.
pub const PULSE_SECONDS: f32 = 0.36;
/// The longest step [`Trace::step`] simulates: longer than a frame at the lowest
/// `[wallpaper] fps` of 1, so that a stalled renderer does not make the trail jump far.
pub const MAX_STEP: f32 = 2.0;
/// Longer steps are simulated in sub-steps of at most this length. The silence timing, the gate
/// and the culling then stay as exact as at a high frame rate.
const SUB_STEP: f32 = 0.05;
/// How long the dot fades with [`DotAfterSilence::Fade`], in seconds.
pub const FADE_SECONDS: f32 = 1.0;
/// Distance between two samples in monitor widths (about 2 px on a 1920 px wide monitor).
const SAMPLE_SPACING: f32 = 0.001;
/// Shortest and longest time between two samples in seconds. For slow lines, the ring budget
/// ([`MAX_SAMPLES`]) stretches the longest one.
const SAMPLE_INTERVAL: (f32, f32) = (1.0 / 480.0, 1.0 / 100.0);
/// The most samples kept (the oldest go first). The sample interval is chosen so that the whole
/// trail fits (`TraceSettings::interval`). A visible sample is only dropped for a moment after
/// the settings or the monitor size changed.
pub const MAX_SAMPLES: usize = 8192;
/// Samples of the ring budget kept in reserve: the corner samples run up to `CORNER_LEAD + 2`
/// intervals ahead of the regular ones (see `CORNER_LEAD`), the oldest sample stays while its
/// neighbour is visible, and the division rounds.
const SAMPLE_RESERVE: usize = 16;
/// How far the corner samples of the pulses may run ahead of the regular samples, in sample
/// intervals: a corner takes the place of the next regular sample only while that one is at
/// most this many intervals later (the spike, the most important corner, one more). Then the
/// samples never come more often than the regular interval allows over the lifetime of a
/// sample, whatever the beat rate. Three suffice for all four corners of a pulse at the
/// coarsest sampling (about 70 ms) as long as the pulses do not overlap.
const CORNER_LEAD: f64 = 3.0;
/// Time constants of the gate that brings the dot to the baseline in silence and back.
const GATE_OPEN_SECONDS: f32 = 0.03;
const GATE_CLOSE_SECONDS: f32 = 0.12;
/// Displacement of the jitter at full loudness and `jitter = 1`, relative to the amplitude.
const JITTER_SCALE: f32 = 0.15;
/// Pulses that may overlap at most.
const MAX_PULSES: usize = 8;
/// The longest silence counted. A new trace starts with it: it has heard nothing.
const SILENT_MAX: f32 = 1.0e6;
/// The time constant of `smoothing = 1`, in seconds (it is linear in `smoothing`).
pub const SMOOTHING_SECONDS: f32 = 0.5;

fn finite_clamp(v: f32, lo: f32, hi: f32, default: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { default }
}

/// The corners of [`pulse`] (fraction of the pulse, displacement): start, dip, spike (the R
/// peak), overshoot, back on the baseline. In between it is linear.
const PULSE_KEYS: [(f32, f32); 5] = [(0.0, 0.0), (0.06, -0.12), (0.14, 1.0), (0.22, -0.3), (0.30, 0.0)];
/// The spike among the [`PULSE_KEYS`].
const SPIKE: usize = 2;

/// The heart beat shape over one pulse, `p` = 0..1 (0 outside): a small dip, a tall spike to 1,
/// an overshoot below the baseline, back to the baseline and a low, round T wave.
#[must_use]
pub fn pulse(p: f32) -> f32 {
    if !(0.0..1.0).contains(&p) {
        return 0.0;
    }
    if p < PULSE_KEYS[PULSE_KEYS.len() - 1].0 {
        for w in PULSE_KEYS.windows(2) {
            let ((p0, v0), (p1, v1)) = (w[0], w[1]);
            if p < p1 {
                return v0 + (v1 - v0) * (p - p0) / (p1 - p0);
            }
        }
    }
    if (0.45..0.85).contains(&p) { 0.18 * (PI * (p - 0.45) / 0.4).sin() } else { 0.0 }
}

/// A smooth, deterministic unrest in -1..1 (three incommensurate sines).
fn noise(t: f64) -> f32 {
    let t = (t % 1000.0) as f32;
    ((2.0 * PI * 7.3 * t).sin() + (2.0 * PI * 11.9 * t + 1.3).sin() + (2.0 * PI * 17.7 * t + 2.1).sin()) / 3.0
}

/// The direction of a positive displacement for travel direction `u` (a unit vector in screen
/// coordinates, `y` down): perpendicular to it and pointing up, or left on a vertical line.
#[must_use]
pub fn normal(u: [f32; 2]) -> [f32; 2] {
    let n = [u[1], -u[0]];
    if n[1] > 1e-6 {
        [-n[0], -n[1]]
    } else if n[1].abs() <= 1e-6 {
        [-1.0, 0.0]
    } else {
        n
    }
}

/// The settings of a trace, clamped to their ranges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceSettings {
    /// Anchor of the dot, fractions of the monitor.
    pub position: [f32; 2],
    /// Travel direction (unit vector, screen coordinates).
    pub direction: [f32; 2],
    /// Monitor widths per second.
    pub speed: f32,
    /// Largest displacement, fraction of the monitor height.
    pub amplitude: f32,
    /// What moves the dot.
    pub mode: TraceMode,
    /// The part of the spectrum that drives the dot.
    pub band: TraceBand,
    /// 0..1.
    pub sensitivity: f32,
    /// 0..1.
    pub jitter: f32,
    /// 0..1 (times [`SMOOTHING_SECONDS`] is the time constant).
    pub smoothing: f32,
    /// Loudness (0..1) below which it counts as silence.
    pub silence_threshold: f32,
    /// Seconds of silence until the line stops.
    pub silence_timeout: f32,
    /// What the dot does after the timeout.
    pub dot_after_silence: DotAfterSilence,
}

impl Default for TraceSettings {
    fn default() -> Self {
        Self::from_widget(&WallpaperWidget::default())
    }
}

impl TraceSettings {
    /// The trace settings of a widget, clamped to their ranges (non-finite values use the
    /// defaults).
    #[must_use]
    pub fn from_widget(w: &WallpaperWidget) -> Self {
        let d = WallpaperWidget::default();
        let (position, fallback) = (w.position(), w.kind.default_position());
        let pos = |i: usize| finite_clamp(position[i], POSITION_RANGE.0, POSITION_RANGE.1, fallback[i]);
        Self {
            position: [pos(0), pos(1)],
            direction: w.direction.vector(),
            speed: finite_clamp(w.speed, SPEED_RANGE.0, SPEED_RANGE.1, d.speed),
            amplitude: finite_clamp(w.amplitude, AMPLITUDE_RANGE.0, AMPLITUDE_RANGE.1, d.amplitude),
            mode: w.mode,
            band: w.band,
            sensitivity: finite_clamp(w.sensitivity, 0.0, 1.0, d.sensitivity),
            jitter: finite_clamp(w.jitter, 0.0, 1.0, d.jitter),
            smoothing: finite_clamp(w.smoothing, 0.0, 1.0, d.smoothing),
            silence_threshold: finite_clamp(w.silence_threshold, 0.0, 1.0, d.silence_threshold),
            silence_timeout: finite_clamp(
                w.silence_timeout,
                SILENCE_TIMEOUT_RANGE.0,
                SILENCE_TIMEOUT_RANGE.1,
                d.silence_timeout,
            ),
            dot_after_silence: w.dot_after_silence,
        }
    }

    /// Time between two samples of a trail whose samples live `max_age` seconds: about 1000 per
    /// monitor width, 100 to 480 per second, and never more than [`MAX_SAMPLES`] (less a small
    /// reserve) over the whole lifetime.
    fn interval(&self, max_age: f64) -> f64 {
        let base = (SAMPLE_SPACING / self.speed.max(SPEED_RANGE.0)).clamp(SAMPLE_INTERVAL.0, SAMPLE_INTERVAL.1);
        let budget = (MAX_SAMPLES - SAMPLE_RESERVE) as f64;
        f64::from(base).max(max_age / budget)
    }

    /// The weakest beat (strength 0..1) that makes a pulse.
    fn min_beat(&self) -> f32 {
        0.5 * (1.0 - self.sensitivity)
    }

    /// The height of the pulse of a beat of `strength` (0..1), relative to the amplitude.
    fn pulse_height(&self, strength: f32) -> f32 {
        ((0.3 + 0.7 * strength.clamp(0.0, 1.0)) * (0.5 + self.sensitivity)).min(1.0)
    }
}

/// What the trace gets from the audio analysis once per frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AudioInput {
    /// Smoothed, normalized loudness (0..1), for the level mode and the jitter.
    pub level: f32,
    /// Smoothed, normalized level of the bass (0..1, 40–260 Hz).
    pub bass: f32,
    /// Smoothed, normalized level of the mids (0..1, 260 Hz–3.6 kHz).
    pub mid: f32,
    /// Smoothed, normalized level of the treble (0..1, 3.6–16 kHz).
    pub treble: f32,
    /// Momentary loudness without normalization (0..1 over -60..0 dBFS), for the silence
    /// detection.
    pub raw_level: f32,
    /// Number of beats detected so far (a change means a new beat).
    pub beats: u32,
    /// Strength of the latest beat (0..1).
    pub beat: f32,
    /// Number of onsets detected so far in the bass, the mids and the treble (a change means a
    /// new one), for `band`.
    pub band_beats: [u32; 3],
    /// Strength of the latest onset of the bass, the mids and the treble (0..1).
    pub band_beat: [f32; 3],
}

impl AudioInput {
    /// The level of `band` (`level` for [`TraceBand::All`]).
    #[must_use]
    pub const fn band_level(&self, band: TraceBand) -> f32 {
        match band {
            TraceBand::All => self.level,
            TraceBand::Bass => self.bass,
            TraceBand::Mid => self.mid,
            TraceBand::Treble => self.treble,
        }
    }

    /// The beat counter and the strength of the latest beat of `band` (`beats` and `beat` for
    /// [`TraceBand::All`]).
    #[must_use]
    pub const fn band_onsets(&self, band: TraceBand) -> (u32, f32) {
        match band {
            TraceBand::All => (self.beats, self.beat),
            TraceBand::Bass => (self.band_beats[0], self.band_beat[0]),
            TraceBand::Mid => (self.band_beats[1], self.band_beat[1]),
            TraceBand::Treble => (self.band_beats[2], self.band_beat[2]),
        }
    }
}

/// The phase of a trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TraceState {
    /// Audio plays: the dot draws.
    Drawing,
    /// Silence for less than `silence_timeout`: the dot rests on the baseline and draws a flat
    /// line.
    Silent,
    /// Silence for longer: no new line; the rest travels out.
    Stopped,
    /// Nothing left on the screen (only the dot with `dot_after_silence = "keep"`).
    Idle,
}

impl TraceState {
    /// The name shown in the status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drawing => "drawing",
            Self::Silent => "silent",
            Self::Stopped => "stopped",
            Self::Idle => "idle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    /// Emission time.
    t: f64,
    /// Displacement (-1..1, relative to the amplitude).
    d: f32,
    /// The line starts anew here: no segment to the older sample.
    gap: bool,
}

/// How far the glow of a line reaches beyond it, in pixels: `(8 + thickness) × scale` for a
/// line `thickness` pixels wide at 100 % scaling, linear in `scale` (the monitor's DPI scale,
/// or the zoom of a preview); 0 without glow. The renderer and the preview of the settings app
/// share it.
#[must_use]
pub fn glow_radius(thickness: f32, glow: f32, scale: f32) -> f32 {
    if glow > 0.0 && thickness.is_finite() && scale.is_finite() {
        (8.0 + thickness.max(0.0)) * scale.max(0.0)
    } else {
        0.0
    }
}

/// The state of one trace on one monitor.
#[derive(Debug, Clone)]
pub struct Trace {
    settings: TraceSettings,
    time: f64,
    samples: VecDeque<Sample>,
    next_sample: f64,
    pulses: Vec<(f64, f32)>,
    last_beats: Option<u32>,
    /// Pulses started so far.
    pulse_count: u64,
    /// The level of the band at the end of the last step (before the smoothing).
    drive: f32,
    /// The level the level mode and the jitter follow (after the smoothing).
    level: f32,
    gate: f32,
    silent_for: f32,
    /// Seconds since the line stopped (for the fading dot).
    stopped_for: f32,
    emitting: bool,
    displacement: f32,
}

impl Trace {
    /// A trace that has seen no audio yet (idle).
    #[must_use]
    pub fn new(settings: TraceSettings) -> Self {
        Self {
            settings,
            time: 0.0,
            samples: VecDeque::new(),
            next_sample: 0.0,
            pulses: Vec::new(),
            last_beats: None,
            pulse_count: 0,
            drive: 0.0,
            level: 0.0,
            gate: 0.0,
            silent_for: SILENT_MAX,
            stopped_for: FADE_SECONDS,
            emitting: false,
            displacement: 0.0,
        }
    }

    /// The settings.
    #[must_use]
    pub const fn settings(&self) -> &TraceSettings {
        &self.settings
    }

    /// Changes the settings and keeps the line. A stopped line does not start again without
    /// audio, not even when `silence_timeout` grows beyond the silence so far.
    pub fn set_settings(&mut self, settings: TraceSettings) {
        if settings.band != self.settings.band {
            // Another counter: its next change is a beat, not the change of counter.
            self.last_beats = None;
        }
        self.settings = settings;
    }

    /// The simulated time in seconds.
    #[must_use]
    pub const fn time(&self) -> f64 {
        self.time
    }

    /// Number of samples of the line.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether no line is left.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Seconds of silence so far (0 while audio plays).
    #[must_use]
    pub const fn silent_for(&self) -> f32 {
        self.silent_for
    }

    /// The number of pulses started so far (beat mode).
    #[must_use]
    pub const fn pulse_count(&self) -> u64 {
        self.pulse_count
    }

    /// The current displacement of the dot (-1..1, relative to the amplitude).
    #[must_use]
    pub const fn displacement(&self) -> f32 {
        self.displacement
    }

    /// The phase.
    #[must_use]
    pub fn state(&self) -> TraceState {
        if self.silent_for <= 0.0 {
            TraceState::Drawing
        } else if self.emitting {
            TraceState::Silent
        } else if !self.samples.is_empty() {
            TraceState::Stopped
        } else {
            TraceState::Idle
        }
    }

    /// The opacity of the dot (0..1).
    #[must_use]
    pub fn dot_alpha(&self) -> f32 {
        if self.emitting {
            return 1.0;
        }
        match self.settings.dot_after_silence {
            DotAfterSilence::Keep => 1.0,
            DotAfterSilence::Hide => 0.0,
            DotAfterSilence::Fade => 1.0 - (self.stopped_for / FADE_SECONDS).clamp(0.0, 1.0),
        }
    }

    /// Whether the picture changes from frame to frame (the line moves or the dot fades): the
    /// widget then needs frames at the wallpaper rate. An idle trace is still.
    #[must_use]
    pub fn animating(&self) -> bool {
        self.emitting || !self.samples.is_empty() || (self.dot_alpha() > 0.0 && self.dot_alpha() < 1.0)
    }

    /// Advances the simulation by `dt` seconds (at most [`MAX_STEP`], in sub-steps of at most
    /// `SUB_STEP`) with the audio of this frame, on a monitor of `size` pixels. The level of the
    /// band changes linearly from the previous frame's over the step.
    pub fn step(&mut self, dt: f32, input: &AudioInput, size: [f32; 2]) {
        let dt = finite_clamp(dt, 0.0, MAX_STEP, 0.0);
        let start = self.time;
        let drive0 = self.drive;
        let drive1 = finite_clamp(input.band_level(self.settings.band), 0.0, 1.0, 0.0);
        // At least one (possibly empty) sub-step, so that a beat is noticed at once.
        let n = (dt / SUB_STEP).ceil().max(1.0) as u32;
        for k in 1..=n {
            let f = k as f32 / n as f32;
            let drive = drive0 + (drive1 - drive0) * f;
            self.advance(start + f64::from(dt) * f64::from(k) / f64::from(n), input, drive, size);
        }
    }

    /// One sub-step, to the time `t1`, with the band level `drive` at its end.
    fn advance(&mut self, t1: f64, input: &AudioInput, drive: f32, size: [f32; 2]) {
        let s = self.settings;
        let t0 = self.time;
        let dt = ((t1 - t0) as f32).max(0.0);
        let raw = finite_clamp(input.raw_level, 0.0, 1.0, 0.0);
        let loud = raw > 0.0 && raw >= s.silence_threshold;
        self.silent_for = if loud { 0.0 } else { (self.silent_for + dt).min(SILENT_MAX) };

        // A new beat starts a pulse (only while audio plays): a beat of the analysis for the
        // whole spectrum, an onset of the band otherwise.
        let (beats, strength) = input.band_onsets(s.band);
        let new_beat = self.last_beats.is_some_and(|b| b != beats);
        self.last_beats = Some(beats);
        let strength = finite_clamp(strength, 0.0, 1.0, 0.0);
        if s.mode == TraceMode::Beat && loud && new_beat && strength >= s.min_beat() {
            if self.pulses.len() >= MAX_PULSES {
                self.pulses.remove(0);
            }
            self.pulses.push((t0, s.pulse_height(strength)));
            self.pulse_count += 1;
        }
        self.pulses.retain(|(start, _)| t0 - start < f64::from(PULSE_SECONDS));

        // The level, smoothed with the time constant of `smoothing` (none at 0).
        let level0 = self.level;
        let level1 = if s.smoothing > 0.0 {
            level0 + (drive - level0) * (1.0 - (-dt / (s.smoothing * SMOOTHING_SECONDS)).exp())
        } else {
            drive
        };
        // The gate eases the dot to the baseline in silence and back when audio returns.
        let tau = if loud { GATE_OPEN_SECONDS } else { GATE_CLOSE_SECONDS };
        let gate0 = self.gate;
        let gate1 = gate0 + (f32::from(u8::from(loud)) - gate0) * (1.0 - (-dt / tau).exp());
        let at = |t: f64| {
            let k = if dt > 0.0 { ((t - t0) / f64::from(dt)).clamp(0.0, 1.0) as f32 } else { 1.0 };
            (level0 + (level1 - level0) * k, gate0 + (gate1 - gate0) * k)
        };

        // Only audio starts a line; silence ends it after the timeout.
        let emitting = loud || (self.emitting && self.silent_for < s.silence_timeout);
        if emitting {
            let interval = s.interval(self.max_age(size));
            let mut gap = false;
            if !self.emitting {
                // A new line starts at the dot.
                self.next_sample = t0;
                gap = true;
            }
            // Samples at the regular interval, and one on every corner of a pulse (dip, spike,
            // overshoot, end), so that a coarse sampling does not cut the spikes. A corner takes
            // the place of the next regular sample, at most `CORNER_LEAD` ahead: the ring budget
            // holds.
            let mut after = t0;
            loop {
                let corner = self.next_corner(after, t1, interval);
                let t = corner.map_or(self.next_sample, |c| c.min(self.next_sample));
                if t > t1 {
                    break;
                }
                let (level, gate) = at(t);
                let d = self.displacement_at(t, level, gate);
                if self.samples.len() >= MAX_SAMPLES {
                    self.samples.pop_front();
                }
                self.samples.push_back(Sample { t, d, gap });
                gap = false;
                after = t;
                self.next_sample += interval;
            }
            self.stopped_for = 0.0;
        } else if self.emitting {
            // The line stopped within this sub-step.
            self.stopped_for = (self.silent_for - s.silence_timeout).clamp(0.0, dt);
        } else {
            self.stopped_for = (self.stopped_for + dt).min(SILENT_MAX);
        }
        self.emitting = emitting;
        self.time = t1;
        self.drive = drive;
        self.level = level1;
        self.gate = gate1;
        self.displacement = if emitting { self.displacement_at(t1, level1, gate1) } else { 0.0 };
        self.cull(size);
    }

    /// The earliest corner of a pulse ([`PULSE_KEYS`] but the start) after `after` and not after
    /// `until` that may take the place of the next regular sample (at most `CORNER_LEAD`
    /// sample intervals before it, the spike one more).
    fn next_corner(&self, after: f64, until: f64, interval: f64) -> Option<f64> {
        self.pulses
            .iter()
            .flat_map(|(start, _)| {
                PULSE_KEYS.iter().enumerate().skip(1).map(move |(k, (p, _))| (k, start + f64::from(p * PULSE_SECONDS)))
            })
            .filter(|&(k, t)| {
                let lead = if k == SPIKE { CORNER_LEAD + 1.0 } else { CORNER_LEAD };
                t > after && t <= until && self.next_sample - t <= lead * interval
            })
            .map(|(_, t)| t)
            .min_by(f64::total_cmp)
    }

    fn displacement_at(&self, t: f64, level: f32, gate: f32) -> f32 {
        let s = &self.settings;
        let jitter = s.jitter * level * JITTER_SCALE * noise(t);
        let d = match s.mode {
            TraceMode::Beat => {
                let pulses: f32 =
                    self.pulses.iter().map(|(start, h)| h * pulse(((t - start) as f32) / PULSE_SECONDS)).sum();
                pulses + jitter
            }
            TraceMode::Level => level * (0.5 + s.sensitivity) + jitter,
        };
        (d * gate).clamp(-1.0, 1.0)
    }

    /// The age in seconds after which a sample is off the monitor whatever its displacement.
    fn max_age(&self, size: [f32; 2]) -> f64 {
        let s = &self.settings;
        let (w, h) = (size[0].max(1.0), size[1].max(1.0));
        let margin = 0.05 * w.max(h) + 4.0;
        let anchor = [s.position[0] * w, s.position[1] * h];
        let u = s.direction;
        // The farthest any point of the (enlarged) monitor reaches along the direction.
        let reach = [[-margin, -margin], [w + margin, -margin], [-margin, h + margin], [w + margin, h + margin]]
            .iter()
            .map(|c| (c[0] - anchor[0]) * u[0] + (c[1] - anchor[1]) * u[1])
            .fold(f32::MIN, f32::max);
        f64::from(reach.max(0.0) / (s.speed * w))
    }

    /// Drops the samples that left the monitor (the oldest one stays while its younger
    /// neighbour is visible, so that the line runs out over the edge).
    fn cull(&mut self, size: [f32; 2]) {
        let max_age = self.max_age(size);
        let gone = |s: &Sample| self.time - s.t > max_age;
        while let Some(front) = self.samples.front() {
            let next_gone = self.samples.get(1).is_none_or(|n| gone(n) || n.gap);
            if gone(front) && next_gone {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    fn point(&self, age: f64, d: f32, size: [f32; 2]) -> [f32; 2] {
        let s = &self.settings;
        let n = normal(s.direction);
        let along = age as f32 * s.speed * size[0];
        let across = d * s.amplitude * size[1];
        [
            s.position[0] * size[0] + s.direction[0] * along + n[0] * across,
            s.position[1] * size[1] + s.direction[1] * along + n[1] * across,
        ]
    }

    /// The dot: its position in pixels on a monitor of `size` pixels and its opacity; `None`
    /// when it is not shown.
    #[must_use]
    pub fn dot(&self, size: [f32; 2]) -> Option<([f32; 2], f32)> {
        let alpha = self.dot_alpha();
        (alpha > 0.0).then(|| (self.point(0.0, self.displacement, size), alpha))
    }

    /// The segments of the line in pixels on a monitor of `size` pixels, newest first, as
    /// `[x0, y0, x1, y1]` appended to `out`.
    pub fn segments(&self, size: [f32; 2], out: &mut Vec<[f32; 4]>) {
        let mut younger: Option<([f32; 2], bool)> =
            self.emitting.then(|| (self.point(0.0, self.displacement, size), false));
        for s in self.samples.iter().rev() {
            let p = self.point(self.time - s.t, s.d, size);
            if let Some((q, gap)) = younger
                && !gap
            {
                out.push([q[0], q[1], p[0], p[1]]);
            }
            younger = Some((p, s.gap));
        }
    }
}

/// A made-up audio signal for previews: 112 beats per minute of varying strength for 9 seconds,
/// then 9 seconds of silence (which stops the line), and again. The bands have instruments of
/// their own (levels and onsets), so that every `band` draws: a kick drum on every beat in the
/// bass, a snare drum on every second beat in the mids and a hi-hat between the beats in the
/// treble.
#[must_use]
pub fn simulated_input(t: f64) -> AudioInput {
    const PERIOD: f64 = 18.0;
    const MUSIC: f64 = 9.0;
    const BEAT: f64 = 60.0 / 112.0;
    let t = t.max(0.0);
    let cycle = (t / PERIOD).floor();
    let local = t - cycle * PERIOD;
    // Per cycle: 17 beats (kicks), 8 snares (every second beat) and 17 hi-hats (between them).
    let per_cycle = (MUSIC / BEAT).ceil();
    let snares_per_cycle = (per_cycle / 2.0).floor();
    if local >= MUSIC {
        let kicks = ((cycle + 1.0) * per_cycle) as u32;
        let snares = ((cycle + 1.0) * snares_per_cycle) as u32;
        return AudioInput { beats: kicks, band_beats: [kicks, snares, kicks], ..AudioInput::default() };
    }
    let n = (local / BEAT).floor();
    let beats = (cycle * per_cycle + n) as u32 + 1;
    // Accents on the first of four beats, a weaker off beat now and then.
    let strength = match n as u32 % 4 {
        0 => 1.0,
        2 => 0.7,
        _ => 0.45,
    };
    let swell = (2.0 * std::f64::consts::PI * local / 4.0).sin() as f32;
    let level = 0.55 + 0.25 * swell;
    // A hit: up within 20 ms, then an exponential decay with the time constant `decay`.
    let hit = |since: f64, decay: f64| -> f32 {
        if since < 0.0 {
            0.0
        } else if since < 0.02 {
            (since / 0.02) as f32
        } else {
            (-(since - 0.02) / decay).exp() as f32
        }
    };
    let since = local - n * BEAT;
    let bass = 0.25 + 0.65 * strength * hit(since, 0.15);
    let snare = if n as u32 % 2 == 1 { hit(since, 0.1) } else { 0.0 };
    let mid = 0.4 + 0.1 * swell + 0.4 * snare;
    let treble = 0.2 + 0.5 * hit(since - BEAT / 2.0, 0.05);
    let snares = (cycle * snares_per_cycle + ((n + 1.0) / 2.0).floor()) as u32;
    let hats = (cycle * per_cycle + n) as u32 + u32::from(since >= BEAT / 2.0);
    AudioInput {
        level,
        bass,
        mid,
        treble,
        raw_level: 0.6,
        beats,
        beat: strength,
        band_beats: [beats, snares, hats],
        band_beat: [strength, 0.8, 0.6],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::TraceDirection;

    const SIZE: [f32; 2] = [1920.0, 1080.0];
    const FRAME: f32 = 1.0 / 60.0;

    fn music(beats: u32) -> AudioInput {
        AudioInput { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioInput::default() }
    }

    fn silence(beats: u32) -> AudioInput {
        AudioInput { beats, ..AudioInput::default() }
    }

    fn settings(f: impl FnOnce(&mut WallpaperWidget)) -> TraceSettings {
        let mut w = WallpaperWidget::default();
        f(&mut w);
        TraceSettings::from_widget(&w)
    }

    /// Runs `seconds` of frames with `input`; returns the states seen with their first time.
    fn run(trace: &mut Trace, seconds: f32, input: AudioInput) -> Vec<(TraceState, f64)> {
        let mut seen: Vec<(TraceState, f64)> = Vec::new();
        for _ in 0..(seconds / FRAME).round() as usize {
            trace.step(FRAME, &input, SIZE);
            if seen.last().is_none_or(|(s, _)| *s != trace.state()) {
                seen.push((trace.state(), trace.time()));
            }
        }
        seen
    }

    #[test]
    fn pulse_shape() {
        assert_eq!(pulse(0.0), 0.0);
        assert!(pulse(0.06) < -0.1, "a small dip first");
        assert_eq!(pulse(0.14), 1.0, "then the tall spike");
        assert!(pulse(0.22) < -0.25, "an overshoot below the baseline");
        assert_eq!(pulse(0.30), 0.0, "back to the baseline");
        assert!(pulse(0.65) > 0.15 && pulse(0.65) < 0.2, "a low T wave");
        assert_eq!(pulse(0.9), 0.0);
        assert_eq!(pulse(1.0), 0.0);
        assert_eq!(pulse(-0.1), 0.0);
        let peak = (0..1000).map(|i| pulse(i as f32 / 1000.0)).fold(f32::MIN, f32::max);
        assert!((peak - 1.0).abs() < 1e-6);
    }

    #[test]
    fn displacement_is_perpendicular_to_the_direction() {
        let cases: [(TraceDirection, [f32; 2]); 6] = [
            (TraceDirection::Left, [0.0, -1.0]),
            (TraceDirection::Right, [0.0, -1.0]),
            (TraceDirection::Up, [-1.0, 0.0]),
            (TraceDirection::Down, [-1.0, 0.0]),
            (TraceDirection::Degrees(45.0), [-std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2]),
            (TraceDirection::Degrees(210.0), [-0.5, -0.866_025_4]),
        ];
        for (direction, expected) in cases {
            let u = direction.vector();
            let n = normal(u);
            assert!((n[0] * u[0] + n[1] * u[1]).abs() < 1e-6, "{direction:?}: perpendicular");
            assert!((n[0] - expected[0]).abs() < 1e-5 && (n[1] - expected[1]).abs() < 1e-5, "{direction:?}: {n:?}");

            // A beat moves the dot along the normal only; its position along the line stays.
            let s = settings(|w| {
                w.direction = direction;
                w.position = Some([0.5, 0.5]);
            });
            let mut trace = Trace::new(s);
            run(&mut trace, 0.3, music(0));
            trace.step(FRAME, &music(1), SIZE);
            let mut highest = 0.0f32;
            for _ in 0..20 {
                trace.step(0.005, &music(1), SIZE);
                let (dot, _) = trace.dot(SIZE).unwrap();
                let rel = [dot[0] - 960.0, dot[1] - 540.0];
                let along = rel[0] * u[0] + rel[1] * u[1];
                let across = rel[0] * n[0] + rel[1] * n[1];
                assert!(along.abs() < 1e-3, "{direction:?}: the dot stays on its anchor line ({along})");
                highest = highest.max(across);
            }
            let amplitude_px = 0.12 * 1080.0;
            assert!(highest > 0.9 * amplitude_px, "{direction:?}: the spike reaches the amplitude ({highest})");
        }
    }

    #[test]
    fn beats_draw_heart_beats_and_the_trail_scrolls_in_the_direction() {
        let mut trace = Trace::new(TraceSettings::default());
        assert_eq!(trace.state(), TraceState::Idle, "nothing before audio");
        let mut beats = 0;
        for frame in 0..180 {
            if frame % 40 == 5 {
                beats += 1;
            }
            trace.step(FRAME, &music(beats), SIZE);
        }
        assert_eq!(trace.state(), TraceState::Drawing);
        let mut segments = Vec::new();
        trace.segments(SIZE, &mut segments);
        assert!(segments.len() > 300, "{}", segments.len());
        // Newest first: the line starts at the dot and runs to the left.
        let (dot, _) = trace.dot(SIZE).unwrap();
        assert_eq!([segments[0][0], segments[0][1]], dot);
        assert!(segments.windows(2).all(|w| w[1][0] <= w[0][0] + 1e-3), "x decreases along the line");
        let left_end = segments.last().map(|s| s[2]).unwrap();
        // 3 s at 0.2 widths per second: 0.6 × 1920 px left of the dot at x = 1440.
        assert!((left_end - (1440.0 - 1152.0)).abs() < 5.0, "{left_end}");
        // Five spikes reached at least 75 % of the amplitude above the baseline (y = 540).
        let peaks = segments.iter().filter(|s| s[1] < 540.0 - 0.75 * 0.12 * 1080.0).count();
        assert!(peaks >= 5, "{peaks}");
        // Between the beats the line is nearly flat (jitter only).
        let quiet = segments.iter().filter(|s| (s[1] - 540.0).abs() < 3.0).count();
        assert!(quiet > segments.len() / 3, "{quiet} of {}", segments.len());
    }

    #[test]
    fn weak_beats_need_sensitivity() {
        let weak = |sensitivity: f32| {
            let mut trace = Trace::new(settings(|w| w.sensitivity = sensitivity));
            trace.step(FRAME, &music(0), SIZE);
            let input = AudioInput { beat: 0.2, ..music(1) };
            let mut highest = 0.0f32;
            for _ in 0..30 {
                trace.step(0.01, &input, SIZE);
                highest = highest.max(trace.displacement());
            }
            highest
        };
        assert!(weak(0.2) < 0.05, "a weak beat is ignored at low sensitivity");
        assert!(weak(0.9) > 0.4, "and drawn at high sensitivity");
    }

    #[test]
    fn level_mode_follows_the_loudness() {
        let mut trace = Trace::new(settings(|w| {
            w.mode = TraceMode::Level;
            w.jitter = 0.0;
        }));
        for level in [0.2, 0.8] {
            let input = AudioInput { level, raw_level: 0.5, beats: 0, beat: 0.0, ..AudioInput::default() };
            run(&mut trace, 0.5, input);
            assert!((trace.displacement() - level).abs() < 1e-3, "{level}: {}", trace.displacement());
        }
    }

    /// The silence state machine: drawing, silent (flat) for `silence_timeout`, stopped while
    /// the rest of the line travels out, then idle.
    #[test]
    fn silence_stops_the_line_after_the_timeout() {
        for timeout in [3.0, 4.0, 5.0] {
            let mut trace = Trace::new(settings(|w| w.silence_timeout = timeout));
            run(&mut trace, 2.0, music(0));
            let start = trace.time();
            let seen = run(&mut trace, 12.0, silence(0));
            let states: Vec<TraceState> = seen.iter().map(|(s, _)| *s).collect();
            assert_eq!(states, [TraceState::Silent, TraceState::Stopped, TraceState::Idle], "{timeout}");
            let stopped = seen[1].1 - start;
            assert!(
                (stopped - f64::from(timeout)).abs() <= f64::from(FRAME) * 1.5,
                "{timeout}: stopped after {stopped}"
            );
            // The rest leaves within the time it takes to cross the monitor: 0.75 widths at 0.2
            // widths per second plus the margin.
            let idle = seen[2].1 - seen[1].1;
            assert!(idle > 3.5 && idle < 4.5, "{timeout}: idle {idle} s after stopping");
            assert!(trace.is_empty() && !trace.animating());
        }
    }

    #[test]
    fn silent_lines_are_flat_and_the_dot_rests_on_the_baseline() {
        let mut trace = Trace::new(TraceSettings::default());
        trace.step(FRAME, &music(0), SIZE);
        trace.step(FRAME, &music(1), SIZE);
        run(&mut trace, 0.03, music(1));
        assert!(trace.displacement() > 0.3, "mid pulse");
        run(&mut trace, 1.0, silence(1));
        assert_eq!(trace.state(), TraceState::Silent);
        assert!(trace.displacement().abs() < 1e-3);
        // Beats during silence do not move the dot.
        run(&mut trace, 0.5, silence(2));
        let mut segments = Vec::new();
        trace.segments(SIZE, &mut segments);
        let recent = &segments[..((1.0 / 0.005) as usize)];
        assert!(recent.iter().all(|s| (s[1] - 540.0).abs() < 0.5 && (s[3] - 540.0).abs() < 0.5), "flat");
    }

    #[test]
    fn the_trail_leaves_the_screen_and_the_buffer_empties() {
        for direction in
            [TraceDirection::Left, TraceDirection::Right, TraceDirection::Up, TraceDirection::Degrees(30.0)]
        {
            let mut trace = Trace::new(settings(|w| {
                w.direction = direction;
                w.silence_timeout = 1.0;
            }));
            run(&mut trace, 3.0, music(0));
            let most = trace.len();
            assert!(most > 0);
            run(&mut trace, 30.0, silence(0));
            assert_eq!(trace.state(), TraceState::Idle, "{direction:?}");
            assert!(trace.is_empty(), "{direction:?}");
            // While drawing, the number of samples is bounded by the time to cross the screen.
            let mut long = Trace::new(settings(|w| w.direction = direction));
            run(&mut long, 60.0, music(0));
            let lifetime = 1.6 / 0.2; // at most the diagonal of a 16:9 monitor plus margins
            assert!(long.len() < (lifetime / 0.005) as usize, "{direction:?}: {}", long.len());
            if direction.name().is_some() {
                let mut segments = Vec::new();
                long.segments(SIZE, &mut segments);
                // Every segment but the last one touches the (enlarged) monitor.
                let margin = 0.05 * 1920.0 + 4.0 + 1.0;
                let inside = |x: f32, y: f32| x > -margin && x < 1920.0 + margin && y > -margin && y < 1080.0 + margin;
                for s in &segments[..segments.len() - 1] {
                    assert!(inside(s[0], s[1]) || inside(s[2], s[3]), "{direction:?}: {s:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_is_drawn_when_idle() {
        for (dot, shown) in
            [(DotAfterSilence::Hide, false), (DotAfterSilence::Fade, false), (DotAfterSilence::Keep, true)]
        {
            let mut trace = Trace::new(settings(|w| {
                w.dot_after_silence = dot;
                w.silence_timeout = 1.0;
            }));
            run(&mut trace, 1.0, music(0));
            assert!(trace.dot(SIZE).is_some());
            run(&mut trace, 10.0, silence(0));
            assert_eq!(trace.state(), TraceState::Idle);
            let mut segments = Vec::new();
            trace.segments(SIZE, &mut segments);
            assert!(segments.is_empty(), "{dot:?}");
            assert_eq!(trace.dot(SIZE).is_some(), shown, "{dot:?}");
            assert!(!trace.animating(), "{dot:?}: an idle trace needs no frames");
            // A fresh trace is idle as well.
            let fresh = Trace::new(*trace.settings());
            assert_eq!((fresh.state(), fresh.animating(), fresh.dot(SIZE).is_some()), (TraceState::Idle, false, shown));
        }
    }

    #[test]
    fn the_dot_fades_after_the_timeout() {
        let mut trace = Trace::new(settings(|w| {
            w.dot_after_silence = DotAfterSilence::Fade;
            w.silence_timeout = 3.0;
        }));
        run(&mut trace, 1.0, music(0));
        run(&mut trace, 3.5, silence(0));
        let alpha = trace.dot_alpha();
        assert!(alpha > 0.3 && alpha < 0.7, "half way: {alpha}");
        assert!(trace.animating());
        run(&mut trace, 1.0, silence(0));
        assert_eq!(trace.dot_alpha(), 0.0);
    }

    #[test]
    fn returning_audio_starts_a_new_line_at_the_dot() {
        let mut trace = Trace::new(settings(|w| w.silence_timeout = 1.0));
        run(&mut trace, 1.0, music(0));
        run(&mut trace, 1.5, silence(0));
        assert_eq!(trace.state(), TraceState::Stopped);
        let mut before = Vec::new();
        trace.segments(SIZE, &mut before);
        run(&mut trace, 0.5, music(0));
        assert_eq!(trace.state(), TraceState::Drawing);
        let mut after = Vec::new();
        trace.segments(SIZE, &mut after);
        // The new line and the old rest are not connected across the gap.
        let (dot, _) = trace.dot(SIZE).unwrap();
        assert_eq!([after[0][0], after[0][1]], dot);
        let longest = after.iter().map(|s| (s[2] - s[0]).hypot(s[3] - s[1])).fold(0.0, f32::max);
        assert!(longest < 5.0, "no segment bridges the gap ({longest} px)");
        assert!(after.len() > before.len());
    }

    /// Slow lines on tall monitors keep their whole trail: the sampling gets coarser instead of
    /// the ring dropping visible points.
    #[test]
    fn slow_lines_reach_the_edge_within_the_ring() {
        let portrait = [1080.0, 1920.0];
        for (size, direction, position, speed) in [
            (portrait, TraceDirection::Down, [0.5, 0.0], 0.02),
            (portrait, TraceDirection::Up, [0.5, 1.5], 0.01),
            (SIZE, TraceDirection::Left, [1.0, 0.5], 0.01),
            (SIZE, TraceDirection::Degrees(150.0), [1.5, 1.5], 0.01),
        ] {
            let mut trace = Trace::new(settings(|w| {
                w.direction = direction;
                w.position = Some(position);
                w.speed = speed;
            }));
            let mut beats = 0;
            for frame in 0..(400.0 / FRAME) as usize {
                if frame % 30 == 3 {
                    beats += 1;
                }
                trace.step(FRAME, &music(beats), size);
            }
            assert!(trace.len() <= MAX_SAMPLES);
            let mut segments = Vec::new();
            trace.segments(size, &mut segments);
            let end = segments.last().map(|s| [s[2], s[3]]).unwrap();
            let outside = end[0] < 0.0 || end[0] > size[0] || end[1] < 0.0 || end[1] > size[1];
            assert!(outside, "{direction:?} {speed}: the line ends at {end:?}");
        }
        // At the usual speeds the rate is unchanged: 1000 samples per monitor width.
        let s = TraceSettings::default();
        assert!((s.interval(5.0) - 0.005).abs() < 1e-9);
    }

    /// Every corner of a pulse gets a sample of its own, so a slow, coarsely sampled line keeps
    /// the full height of its spikes, dips and overshoots (before: spikes down to 31 %), with no
    /// more samples than the regular interval gives.
    #[test]
    fn coarse_sampling_keeps_the_spikes() {
        let portrait = [1080.0, 1920.0];
        let mut trace = Trace::new(settings(|w| {
            w.direction = TraceDirection::Degrees(120.0);
            w.position = Some([1.5, 1.5]);
            w.speed = 0.01;
            w.jitter = 0.0;
            w.sensitivity = 0.5;
        }));
        // Beats 31 to 37 frames apart, so that the phase of the sampling varies.
        let (mut beats, mut next) = (0u32, 10usize);
        for frame in 0..(60.0 / FRAME) as usize {
            if frame == next {
                beats += 1;
                next += 31 + (beats as usize * 5) % 7;
            }
            trace.step(FRAME, &music(beats), portrait);
        }
        let interval = trace.settings.interval(trace.max_age(portrait));
        assert!(interval > 0.035, "coarse sampling: {interval}");
        assert!(trace.len() as f64 <= trace.time() / interval + 2.0, "{} samples", trace.len());
        let d: Vec<f32> = trace.samples.iter().map(|s| s.d).collect();
        let tops: Vec<f32> = d.windows(3).filter(|w| w[1] > 0.3 && w[1] >= w[0] && w[1] > w[2]).map(|w| w[1]).collect();
        assert_eq!(tops.len(), beats as usize, "one spike per beat");
        assert!(tops.iter().all(|t| *t > 0.99), "{tops:?}");
        let lows: Vec<f32> =
            d.windows(3).filter(|w| w[1] < -0.05 && w[1] <= w[0] && w[1] < w[2]).map(|w| w[1]).collect();
        assert_eq!(lows.len(), 2 * beats as usize, "a dip and an overshoot per beat");
        assert!(lows.iter().all(|l| (l + 0.12).abs() < 0.01 || (l + 0.3).abs() < 0.01), "{lows:?}");
    }

    /// The corner samples run at most a few intervals ahead of the regular ones, so the ring
    /// budget holds at any beat rate: on a rotated 32:9 monitor with the dot outside it and the
    /// lowest speed (a sample every 70 ms), four beats a second used to overflow the ring and cut
    /// the line on the monitor. Now the line runs out over the edge, also with a beat every
    /// frame, and at four beats a second every spike keeps its full height.
    #[test]
    fn corner_samples_keep_the_ring_budget_at_any_beat_rate() {
        let size = [1440.0, 5120.0];
        for every in [0.25f32, 0.05] {
            let mut trace = Trace::new(settings(|w| {
                w.direction = TraceDirection::Degrees(107.0);
                w.position = Some([1.5, 1.5]);
                w.speed = 0.01;
                w.jitter = 0.0;
                w.sensitivity = 0.5;
            }));
            let life = trace.max_age(size) as f32;
            assert!(trace.settings.interval(f64::from(life)) > 0.065, "coarse sampling");
            let (mut beats, mut next, mut most, mut t) = (0u32, 0.2f32, 0usize, 0.0f32);
            while t < life + 5.0 {
                t += 0.05;
                if t >= next {
                    beats += 1;
                    next += every;
                }
                trace.step(0.05, &music(beats), size);
                most = most.max(trace.len());
            }
            assert!(most < MAX_SAMPLES, "a beat every {every} s: {most} samples");
            let mut segments = Vec::new();
            trace.segments(size, &mut segments);
            let end = segments.last().map(|s| [s[2], s[3]]).unwrap();
            let outside = end[0] < 0.0 || end[0] > size[0] || end[1] < 0.0 || end[1] > size[1];
            assert!(outside, "a beat every {every} s: the line ends at {end:?}");
            if every > 0.2 {
                let d: Vec<f32> = trace.samples.iter().map(|s| s.d).collect();
                let tops: Vec<f32> =
                    d.windows(3).filter(|w| w[1] > 0.3 && w[1] >= w[0] && w[1] > w[2]).map(|w| w[1]).collect();
                assert!(tops.len() > 1000 && tops.iter().all(|t| *t > 0.99), "{} spikes", tops.len());
            }
        }
    }

    /// A stopped line starts again only with audio: neither a longer timeout nor the passing
    /// time revives it, and the dot of "fade" stays faded.
    #[test]
    fn only_audio_starts_a_line() {
        let mut trace = Trace::new(settings(|w| {
            w.silence_timeout = 3.0;
            w.dot_after_silence = DotAfterSilence::Fade;
        }));
        run(&mut trace, 2.0, silence(0));
        assert_eq!((trace.state(), trace.dot_alpha()), (TraceState::Idle, 0.0));
        trace.set_settings(settings(|w| {
            w.silence_timeout = 30.0;
            w.dot_after_silence = DotAfterSilence::Fade;
        }));
        run(&mut trace, 2.0, silence(0));
        assert_eq!((trace.state(), trace.len(), trace.dot_alpha()), (TraceState::Idle, 0, 0.0));
        // After a line: stopped after 3 s, a longer timeout does not bring it back.
        trace.set_settings(settings(|w| w.silence_timeout = 3.0));
        run(&mut trace, 1.0, music(0));
        run(&mut trace, 3.5, silence(0));
        assert_eq!(trace.state(), TraceState::Stopped);
        trace.set_settings(settings(|w| w.silence_timeout = 30.0));
        run(&mut trace, 0.5, silence(0));
        assert_eq!(trace.state(), TraceState::Stopped);
        run(&mut trace, 0.1, music(0));
        assert_eq!(trace.state(), TraceState::Drawing);
    }

    /// Long frames are simulated in sub-steps: one frame per second keeps real time.
    #[test]
    fn low_frame_rates_keep_real_time() {
        let mut slow = Trace::new(settings(|w| w.silence_timeout = 2.5));
        let mut fast = Trace::new(settings(|w| w.silence_timeout = 2.5));
        for _ in 0..2 {
            slow.step(1.0, &music(0), SIZE);
        }
        run(&mut fast, 2.0, music(0));
        let (mut a, mut b) = (Vec::new(), Vec::new());
        slow.segments(SIZE, &mut a);
        fast.segments(SIZE, &mut b);
        let end = |s: &[[f32; 4]]| s.last().map(|s| s[2]).unwrap();
        assert!((end(&a) - end(&b)).abs() < 3.0, "{} {}", end(&a), end(&b));
        let mut seconds = 0;
        while slow.state() != TraceState::Stopped {
            slow.step(1.0, &silence(0), SIZE);
            seconds += 1;
        }
        assert_eq!(seconds, 3);
    }

    #[test]
    fn the_glow_grows_linearly_with_the_scale() {
        assert_eq!(glow_radius(2.5, 0.6, 1.0), 10.5);
        assert_eq!(glow_radius(10.0, 1.0, 2.0), 2.0 * glow_radius(10.0, 1.0, 1.0));
        assert_eq!(glow_radius(10.0, 0.0, 2.0), 0.0);
        assert_eq!(glow_radius(f32::NAN, 1.0, 2.0), 0.0);
    }

    #[test]
    fn steps_are_bounded() {
        let mut trace = Trace::new(TraceSettings::default());
        trace.step(10.0, &music(0), SIZE);
        assert!((trace.time() - f64::from(MAX_STEP)).abs() < 1e-9);
        trace.step(f32::NAN, &music(0), SIZE);
        trace.step(-1.0, &music(0), SIZE);
        assert!((trace.time() - f64::from(MAX_STEP)).abs() < 1e-9);
        let garbage =
            AudioInput { level: f32::NAN, raw_level: f32::INFINITY, beats: 3, beat: f32::NAN, ..AudioInput::default() };
        trace.step(FRAME, &garbage, [0.0, 0.0]);
        assert!(trace.displacement().is_finite());
        let wild = settings(|w| {
            w.speed = f32::NAN;
            w.amplitude = 9.0;
            w.silence_timeout = 0.0;
            w.position = Some([f32::INFINITY, -7.0]);
        });
        assert_eq!((wild.speed, wild.amplitude, wild.silence_timeout, wild.position), (0.2, 0.5, 1.0, [0.75, -0.5]));
    }

    #[test]
    fn the_simulated_signal_has_beats_and_pauses() {
        let mut beats = std::collections::BTreeSet::new();
        for i in 0..1800 {
            let t = f64::from(i) * 0.01;
            let input = simulated_input(t);
            assert_eq!(input.raw_level > 0.0, t < 9.0, "{t}");
            beats.insert(input.beats);
        }
        assert_eq!(beats.len(), 17, "112 beats per minute for 9 s: {beats:?}");
        assert_eq!(simulated_input(10.0).raw_level, 0.0, "then silence");
        assert!(simulated_input(18.5).raw_level > 0.0, "and music again");
        assert!(simulated_input(18.5).beats > simulated_input(10.0).beats);
        // Driving a trace with it goes through every state.
        let mut trace = Trace::new(TraceSettings::default());
        let mut states = Vec::new();
        for i in 0..(20.0 / FRAME) as usize {
            trace.step(FRAME, &simulated_input(f64::from(i as u32) * f64::from(FRAME)), SIZE);
            if states.last() != Some(&trace.state()) {
                states.push(trace.state());
            }
        }
        assert_eq!(
            states,
            [TraceState::Drawing, TraceState::Silent, TraceState::Stopped, TraceState::Idle, TraceState::Drawing]
        );
    }

    /// Music with these band levels; no beat counter changes.
    fn bands(bass: f32, mid: f32, treble: f32) -> AudioInput {
        AudioInput { level: 0.6, bass, mid, treble, raw_level: 0.6, ..AudioInput::default() }
    }

    /// Runs `seconds` of frames at `fps` with the input at each frame's time; returns the pulses
    /// begun (start, height).
    fn pulses_of(trace: &mut Trace, seconds: f32, fps: f32, input: impl Fn(f64) -> AudioInput) -> Vec<(f64, f32)> {
        let mut seen: Vec<(f64, f32)> = Vec::new();
        for _ in 0..(seconds * fps).round() as usize {
            let t = trace.time() + f64::from(1.0 / fps);
            trace.step(1.0 / fps, &input(t), SIZE);
            for p in &trace.pulses {
                if !seen.iter().any(|(start, _)| *start == p.0) {
                    seen.push(*p);
                }
            }
        }
        seen
    }

    /// Kick drums every 0.5 s (the bass onsets and the beats of the analysis), snares every
    /// second kick (the mid onsets), hi-hats in between (the treble onsets).
    fn drums(t: f64) -> AudioInput {
        let kicks = (t / 0.5).floor() as u32;
        let snares = ((t + 0.5) / 1.0).floor() as u32;
        let hats = ((t + 0.25) / 0.5).floor() as u32;
        AudioInput {
            beats: kicks,
            beat: 1.0,
            band_beats: [kicks, snares, hats],
            band_beat: [1.0, 0.8, 0.6],
            ..bands(0.5, 0.4, 0.3)
        }
    }

    /// Every band pulses on the onsets of its own part of the spectrum, `"all"` on the beats of
    /// the analysis; the counter of another band does not count.
    #[test]
    fn a_band_pulses_on_its_onsets() {
        let near = |p: &[(f64, f32)], period: f64, offset: f64| {
            p.iter().all(|(s, _)| {
                let r = (s - offset).rem_euclid(period);
                r.min(period - r) < 0.03
            })
        };
        for (band, count, period, offset) in [
            (TraceBand::All, 8, 0.5, 0.0),
            (TraceBand::Bass, 8, 0.5, 0.0),
            (TraceBand::Mid, 4, 1.0, 0.5),
            (TraceBand::Treble, 8, 0.5, 0.25),
        ] {
            let mut trace = Trace::new(settings(|w| w.band = band));
            let p = pulses_of(&mut trace, 4.2, 60.0, drums);
            // The first onset comes with the first frame (nothing to compare with).
            assert!((count..=count + 1).contains(&p.len()), "{band:?}: {p:?}");
            assert!(near(&p, period, offset), "{band:?}: {p:?}");
            assert_eq!(trace.pulse_count(), p.len() as u64, "{band:?}");
        }
        // Only the bass counter moves: only "bass" pulses.
        let bass_only =
            |t: f64| AudioInput { band_beats: [(t / 0.5) as u32, 0, 0], band_beat: [1.0; 3], ..bands(0.5, 0.4, 0.3) };
        for (band, pulses) in
            [(TraceBand::All, false), (TraceBand::Bass, true), (TraceBand::Mid, false), (TraceBand::Treble, false)]
        {
            let mut trace = Trace::new(settings(|w| w.band = band));
            assert_eq!(!pulses_of(&mut trace, 2.0, 60.0, bass_only).is_empty(), pulses, "{band:?}");
        }
    }

    /// Band onsets need the strength of beats: weak ones only count at a high sensitivity, and
    /// they make lower pulses.
    #[test]
    fn band_onsets_need_strength() {
        let weak = |t: f64| AudioInput {
            band_beats: [0, 0, (t / 0.5) as u32],
            band_beat: [0.0, 0.0, 0.2],
            ..bands(0.3, 0.3, 0.3)
        };
        let count = |sensitivity: f32| {
            let mut trace = Trace::new(settings(|w| {
                w.band = TraceBand::Treble;
                w.sensitivity = sensitivity;
            }));
            pulses_of(&mut trace, 2.2, 60.0, weak)
        };
        assert!(count(0.5).is_empty(), "0.2 is weaker than (1 - 0.5) / 2");
        let p = count(0.9);
        assert_eq!(p.len(), 4, "{p:?}");
        assert!(p.iter().all(|(_, h)| (h - (0.3 + 0.7 * 0.2) * 1.4).abs() < 1e-5), "{p:?}");
    }

    /// Switching the band does not take the other counter's value for a beat.
    #[test]
    fn switching_the_band_makes_no_pulse() {
        let input =
            AudioInput { beats: 3, band_beats: [40, 7, 900], band_beat: [1.0; 3], beat: 1.0, ..bands(0.5, 0.5, 0.5) };
        let mut trace = Trace::new(TraceSettings::default());
        run(&mut trace, 0.5, input);
        for band in [TraceBand::Bass, TraceBand::Treble, TraceBand::Mid, TraceBand::All] {
            trace.set_settings(settings(|w| w.band = band));
            run(&mut trace, 0.5, input);
        }
        assert_eq!(trace.pulse_count(), 0);
    }

    /// The level mode and the jitter follow the level of the band.
    #[test]
    fn level_mode_follows_the_band_level() {
        for (band, expected) in
            [(TraceBand::All, 0.2), (TraceBand::Bass, 0.8), (TraceBand::Mid, 0.5), (TraceBand::Treble, 0.3)]
        {
            let mut trace = Trace::new(settings(|w| {
                w.mode = TraceMode::Level;
                w.band = band;
                w.jitter = 0.0;
            }));
            run(&mut trace, 0.5, AudioInput { level: 0.2, ..bands(0.8, 0.5, 0.3) });
            assert!((trace.displacement() - expected).abs() < 1e-3, "{band:?}: {}", trace.displacement());
        }
    }

    /// `smoothing` follows a jump of the level with its time constant (`smoothing` × 0.5 s), the
    /// same at every frame rate; without it the level is there at once.
    #[test]
    fn smoothing_has_its_time_constant_at_any_frame_rate() {
        let quiet = AudioInput { raw_level: 0.5, ..AudioInput::default() };
        let loud = AudioInput { level: 0.8, ..quiet };
        let after = |smoothing: f32, fps: f32, seconds: f32| {
            let mut trace = Trace::new(settings(|w| {
                w.mode = TraceMode::Level;
                w.jitter = 0.0;
                w.smoothing = smoothing;
            }));
            for _ in 0..(0.5 * fps) as usize {
                trace.step(1.0 / fps, &quiet, SIZE);
            }
            for _ in 0..(seconds * fps).round() as usize {
                trace.step(1.0 / fps, &loud, SIZE);
            }
            trace.displacement()
        };
        // A time constant of 0.2 s: 63 % after 0.2 s, 95 % after 0.6 s.
        for fps in [30.0, 60.0, 144.0, 240.0] {
            let one = after(0.4, fps, 0.2);
            assert!((one - 0.8 * (1.0 - (-1.0f32).exp())).abs() < 0.035, "{fps}: {one}");
            let three = after(0.4, fps, 0.6);
            assert!((three - 0.8 * (1.0 - (-3.0f32).exp())).abs() < 0.02, "{fps}: {three}");
            assert!((after(0.4, fps, 0.2) - after(0.4, 60.0, 0.2)).abs() < 0.03, "{fps}");
        }
        assert!((after(0.0, 60.0, 1.0 / 60.0) - 0.8).abs() < 1e-3, "no smoothing");
        assert!(after(1.0, 60.0, 0.2) < after(0.4, 60.0, 0.2), "more smoothing is slower");
    }

    /// The made-up signal of the preview has instruments in every band, so the preview pulses
    /// with every `band`: a kick on every beat, a snare on every second one, a hi-hat between.
    #[test]
    fn the_simulated_signal_drives_every_band() {
        for (band, beats) in [
            (TraceBand::All, 16..=17),
            (TraceBand::Bass, 16..=17),
            (TraceBand::Mid, 8..=8),
            (TraceBand::Treble, 16..=17),
        ] {
            let mut trace = Trace::new(settings(|w| w.band = band));
            let pulses = pulses_of(&mut trace, 9.0, 30.0, simulated_input);
            assert!(beats.contains(&pulses.len()), "{band:?}: {} pulses", pulses.len());
        }
        let input = simulated_input(10.0);
        assert_eq!((input.bass, input.mid, input.treble), (0.0, 0.0, 0.0), "silence in every band");
        // The counters keep counting over the cycles (no beat at the start of the next one).
        let (end, next) = (simulated_input(17.99), simulated_input(18.01));
        assert!(next.band_beats.iter().zip(end.band_beats).all(|(n, e)| *n == e + 1 || *n == e), "{end:?} {next:?}");
        assert!(simulated_input(26.9).band_beats.iter().zip(simulated_input(8.9).band_beats).all(|(a, b)| *a > b));
    }
}

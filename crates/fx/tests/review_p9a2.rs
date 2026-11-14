//! Tests of the review of phase 9, attempt 2 (`docs/reviews/phase-9-attempt-2.md`): wallpaper
//! widgets and the audio trace, adopted from `review-tests/phase-9-attempt-2.rs` as an
//! integration test of `tessera-fx` against its public API and the public trace simulation of
//! `tessera-config`.
//!
//! `ok_*` tests check behaviour the review relies on. `info_*` tests print the measurements
//! quoted in the report (`-- --nocapture`, best with `--release`): the spike heights of slow
//! lines, the cost of the coverage pass and the beat detection on synthetic music in several
//! styles, speech and quiet passages.
//!
//! Added after the review: `p9v2_n1_*` (the beat detection by style, P9v2-N1) and
//! `p9v2_n2_spikes_keep_their_height` (the spike heights of slow lines, P9v2-N2) turn the
//! measurements of the fixed findings into assertions.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::print_stdout
)]

use std::f32::consts::PI;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::trace::{AudioInput, MAX_SAMPLES, Trace, TraceSettings, TraceState, normal};
use tessera_config::widget::{DotAfterSilence, TraceDirection, TraceMode, WallpaperWidget};
use tessera_fx::audio::{Analyzer, AudioFrame};
use tessera_fx::widgets::{Capsule, MERGE_TOLERANCE, WidgetDraw, WidgetPlan, Widgets};

const LANDSCAPE: [f32; 2] = [1920.0, 1080.0];
const PORTRAIT: [f32; 2] = [1080.0, 1920.0];

fn music(beats: u32) -> AudioInput {
    AudioInput { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioInput::default() }
}

fn silence(beats: u32) -> AudioInput {
    AudioInput { beats, ..AudioInput::default() }
}

fn anchor(s: &TraceSettings, size: [f32; 2]) -> [f32; 2] {
    [s.position[0] * size[0], s.position[1] * size[1]]
}

fn inside(p: [f32; 2], size: [f32; 2]) -> bool {
    p[0] >= 0.0 && p[0] <= size[0] && p[1] >= 0.0 && p[1] <= size[1]
}

/// The farthest any corner of the monitor lies from the anchor along `u`, in pixels (0 when the
/// line never crosses the monitor).
fn reach(anchor: [f32; 2], u: [f32; 2], size: [f32; 2]) -> f32 {
    [[0.0, 0.0], [size[0], 0.0], [0.0, size[1]], size]
        .iter()
        .map(|c| (c[0] - anchor[0]) * u[0] + (c[1] - anchor[1]) * u[1])
        .fold(0.0, f32::max)
}

/// [`reach`] of the monitor enlarged by `margin` on every side (where the trace culls).
fn reach_beyond(anchor: [f32; 2], u: [f32; 2], size: [f32; 2], margin: f32) -> f32 {
    let (lo, hi) = (-margin, margin);
    [[lo, lo], [size[0] + hi, lo], [lo, size[1] + hi], [size[0] + hi, size[1] + hi]]
        .iter()
        .map(|c| (c[0] - anchor[0]) * u[0] + (c[1] - anchor[1]) * u[1])
        .fold(0.0, f32::max)
}

/// The oldest point of the line, if any.
fn oldest(trace: &Trace, size: [f32; 2]) -> Option<[f32; 2]> {
    let mut segments = Vec::new();
    trace.segments(size, &mut segments);
    segments.last().map(|s| [s[2], s[3]])
}

// ---------------------------------------------------------------------------------------------
// The trace: sampling, exit over the edge, timing with sub-steps
// ---------------------------------------------------------------------------------------------

/// With the stretched sampling the line runs out over the edge for every direction, speed,
/// monitor shape and dot position (also outside the monitor), the ring never overflows, the line
/// stops after the timeout, its end never retreats into view while it runs out, and it is gone
/// once its newest point has crossed the monitor (plus the culling margin).
#[test]
fn ok_the_trail_runs_out_for_every_direction_speed_and_monitor() {
    const DT: f32 = 0.1;
    let angles = [0.0, 30.0, 60.0, 89.9, 90.0, 135.0, 180.0, 210.0, 270.0, 300.0, 330.0];
    let sizes = [LANDSCAPE, PORTRAIT, [3440.0, 1440.0]];
    let positions = [[0.5, 0.5], [1.0, 0.0], [-0.5, 1.5], [1.5, 1.5]];
    let speeds = [0.01, 0.02, 0.2, 2.0];
    let mut combos = 0;
    let mut slowest_interval = 0.0f32;
    for &speed in &speeds {
        for &size in &sizes {
            for &position in &positions {
                for &angle in &angles {
                    combos += 1;
                    let w = WallpaperWidget {
                        speed,
                        position: Some(position),
                        direction: TraceDirection::Degrees(angle),
                        ..WallpaperWidget::default()
                    };
                    let mut trace = Trace::new(TraceSettings::from_widget(&w));
                    let s = *trace.settings();
                    let a = anchor(&s, size);
                    let px_per_s = speed * size[0];
                    let r = reach(a, s.direction, size);
                    let travel = r / px_per_s;
                    let margin = 0.05 * size[0].max(size[1]) + 4.0;
                    let label = format!("{size:?} {position:?} {angle}° speed {speed}");
                    // Music until the line is complete.
                    let mut beats = 0;
                    let frames = ((travel + 1.5).max(2.0) / DT) as usize;
                    for frame in 0..frames {
                        if frame % 5 == 0 {
                            beats += 1;
                        }
                        trace.step(DT, &music(beats), size);
                    }
                    assert!(trace.len() <= MAX_SAMPLES, "{label}: {} samples", trace.len());
                    if r > 1.0 {
                        let end = oldest(&trace, size).unwrap();
                        assert!(!inside(end, size), "{label}: the line ends at {end:?}, inside");
                        let interval = reach_beyond(a, s.direction, size, margin) / px_per_s / trace.len() as f32;
                        slowest_interval = slowest_interval.max(interval);
                    }
                    // Silence: stopped after the 4 s timeout, then the rest runs out.
                    let silent_from = trace.time();
                    let mut stopped_at = None;
                    let mut steps = 0usize;
                    while trace.state() != TraceState::Idle {
                        trace.step(DT, &silence(beats), size);
                        steps += 1;
                        if stopped_at.is_none() && trace.state() == TraceState::Stopped {
                            stopped_at = Some(trace.time());
                        }
                        if steps.is_multiple_of(200)
                            && trace.state() == TraceState::Stopped
                            && let Some(end) = oldest(&trace, size)
                        {
                            assert!(!inside(end, size), "{label}: while running out the line ends at {end:?}");
                        }
                        assert!(steps < 20_000, "{label}: never idle");
                    }
                    let gone = trace.time();
                    if let Some(stop) = stopped_at {
                        let after = (stop - silent_from) as f32;
                        assert!((4.0..=4.0 + DT + 1e-3).contains(&after), "{label}: stopped after {after} s");
                        // The culling margin lies around the monitor: along a diagonal it adds
                        // up to `margin × (|ux| + |uy|)`; the oldest point stays one interval
                        // longer.
                        let out = (gone - stop) as f32;
                        let latest = reach_beyond(a, s.direction, size, margin) / px_per_s + 0.05 + DT;
                        assert!(
                            out >= travel - 0.1 - DT && out <= latest,
                            "{label}: gone {out} s after the stop, expected {travel}..{latest}"
                        );
                    } else {
                        // Only a rest that is gone within the same frame skips the stopped phase.
                        let beyond = reach_beyond(a, s.direction, size, margin);
                        let after = (gone - silent_from) as f32;
                        assert!(
                            beyond / px_per_s < DT + 0.05 && (4.0..=4.0 + DT + 1e-3).contains(&after),
                            "{label}: idle without stopping, {after} s after the silence began"
                        );
                    }
                }
            }
        }
    }
    println!("{combos} combinations; longest sample interval {:.1} ms", slowest_interval * 1000.0);
}

/// The line stops exactly after `silence_timeout` at every frame rate (sub-steps of 50 ms): the
/// time of its newest point, read off its distance from the dot, is the start of the silence plus
/// the timeout, at most one sub-step and one sample interval earlier.
#[test]
fn ok_the_stop_is_exact_at_every_frame_rate() {
    for fps in [1.0f32, 2.0, 3.0, 7.0, 24.0, 60.0, 144.0, 240.0] {
        for timeout in [1.0f32, 4.0, 4.5, 30.0] {
            let w = WallpaperWidget {
                silence_timeout: timeout,
                position: Some([1.0, 0.5]),
                direction: TraceDirection::Left,
                jitter: 0.0,
                ..WallpaperWidget::default()
            };
            let mut trace = Trace::new(TraceSettings::from_widget(&w));
            let dt = 1.0 / fps;
            let s = *trace.settings();
            for _ in 0..(3.0 * fps) as usize {
                trace.step(dt, &music(0), LANDSCAPE);
            }
            let silent_from = trace.time();
            while trace.state() != TraceState::Stopped {
                trace.step(dt, &silence(0), LANDSCAPE);
                assert!(trace.time() - silent_from < f64::from(timeout) + 2.0, "{fps} fps: never stopped");
            }
            let seen = (trace.time() - silent_from) as f32;
            assert!(seen >= timeout - 1e-3 && seen <= timeout + dt + 0.01, "{fps} fps, {timeout} s: seen after {seen}");
            let mut segments = Vec::new();
            trace.segments(LANDSCAPE, &mut segments);
            let newest = segments[0][0];
            let age = (anchor(&s, LANDSCAPE)[0] - newest) / (s.speed * LANDSCAPE[0]);
            let last = (trace.time() - silent_from) as f32 - age;
            let sub = (dt / (dt / 0.05).ceil()).min(dt);
            assert!(
                last <= timeout + 0.01 && last >= timeout - sub - 0.006 - 0.01,
                "{fps} fps, {timeout} s: the last point was drawn {last} s into the silence"
            );
        }
    }
}

/// The local maxima of the displacement (relative to the amplitude) along the line: the sampled
/// tops of the spikes.
fn spike_tops(trace: &Trace, size: [f32; 2]) -> Vec<f32> {
    let s = trace.settings();
    let a = anchor(s, size);
    let n = normal(s.direction);
    let mut segments = Vec::new();
    trace.segments(size, &mut segments);
    let d: Vec<f32> =
        segments.iter().map(|g| ((g[2] - a[0]) * n[0] + (g[3] - a[1]) * n[1]) / (s.amplitude * size[1])).collect();
    d.windows(3).filter(|w| w[1] > 0.3 && w[1] >= w[0] && w[1] > w[2]).map(|w| w[1]).collect()
}

/// The cases of the spike heights: label, monitor, direction, dot, speed.
const SPIKE_CASES: [(&str, [f32; 2], f32, [f32; 2], f32); 6] = [
    ("landscape, left, speed 0.2 (default)", LANDSCAPE, 180.0, [1.0, 0.5], 0.2),
    ("landscape, left, speed 0.02", LANDSCAPE, 180.0, [1.0, 0.5], 0.02),
    ("landscape, left, speed 0.01, dot at x = 1.5", LANDSCAPE, 180.0, [1.5, 0.5], 0.01),
    ("portrait, down, speed 0.02, dot at the top (slider minimum)", PORTRAIT, 270.0, [0.5, 0.0], 0.02),
    ("portrait, up, speed 0.01, dot at y = 1.5", PORTRAIT, 90.0, [0.5, 1.5], 0.01),
    ("portrait, 120°, speed 0.01, dot at (1.5, 1.5)", PORTRAIT, 120.0, [1.5, 1.5], 0.01),
];

/// P9v2-N2: every corner of a pulse gets a sample, so the spikes of full-strength beats keep
/// their planned height (1.0) at every sampling interval (before: down to 0.31).
#[test]
fn p9v2_n2_spikes_keep_their_height() {
    for (label, size, angle, position, speed) in SPIKE_CASES {
        let w = WallpaperWidget {
            speed,
            position: Some(position),
            direction: TraceDirection::Degrees(angle),
            jitter: 0.0,
            sensitivity: 0.5,
            ..WallpaperWidget::default()
        };
        let mut trace = Trace::new(TraceSettings::from_widget(&w));
        let (mut beats, mut next) = (0u32, 10usize);
        for k in 0..(60.0 * 60.0) as usize {
            if k == next {
                beats += 1;
                next += 31 + (beats as usize * 5) % 7;
            }
            trace.step(1.0 / 60.0, &music(beats), size);
        }
        let tops = spike_tops(&trace, size);
        assert!(tops.len() >= 9, "{label}: {} spikes", tops.len());
        assert!(tops.iter().all(|t| (t - 1.0).abs() < 0.01), "{label}: {tops:?}");
    }
}

/// How high the spikes of full-strength beats are drawn (1.0 = the planned height) at slow
/// speeds, where the sampling is coarse, compared with the default speed.
#[test]
fn info_spike_heights_of_slow_lines() {
    for (label, size, angle, position, speed) in SPIKE_CASES {
        let w = WallpaperWidget {
            speed,
            position: Some(position),
            direction: TraceDirection::Degrees(angle),
            jitter: 0.0,
            sensitivity: 0.5,
            ..WallpaperWidget::default()
        };
        let mut trace = Trace::new(TraceSettings::from_widget(&w));
        let frame = 1.0 / 60.0;
        let mut beats: u32 = 0;
        // Beats at irregular frames (31 to 37 frames apart), so that the sampling phase varies.
        let mut next: usize = 10;
        let seconds = 60.0;
        for k in 0..(seconds / frame) as usize {
            if k == next {
                beats += 1;
                next += 31 + (beats as usize * 5) % 7;
            }
            trace.step(frame, &music(beats), size);
        }
        let tops = spike_tops(&trace, size);
        let min = tops.iter().copied().fold(f32::MAX, f32::min);
        let max = tops.iter().copied().fold(0.0, f32::max);
        let mean = tops.iter().sum::<f32>() / tops.len().max(1) as f32;
        let s = trace.settings();
        let margin = 0.05 * size[0].max(size[1]) + 4.0;
        let lifetime = reach_beyond(anchor(s, size), s.direction, size, margin) / (speed * size[0]);
        // The line covers its lifetime, or the run so far while it is not complete yet.
        let interval = lifetime.min(seconds) / trace.len().max(1) as f32;
        println!(
            "{label}: {} samples (about every {:.1} ms), {} spikes: top {min:.2} to {max:.2}, mean {mean:.2}",
            trace.len(),
            interval * 1000.0,
            tops.len()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Capsule merging, bounds and glow (through `Widgets::draw`, compared with the trace itself)
// ---------------------------------------------------------------------------------------------

fn distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - ab[0] * t).hypot(p[1] - a[1] - ab[1] * t)
}

/// Runs a widget and, alongside, a trace with the same settings, time steps and input (what
/// `Widgets::update` does); returns the widget's draw list and the trace's segments on the
/// surface.
fn widget_and_line(
    area: [f32; 4],
    scale: f32,
    widget: &WallpaperWidget,
    seconds: f32,
) -> (Vec<Capsule>, Vec<WidgetDraw>, Vec<[f32; 4]>) {
    let mut widgets = Widgets::default();
    widgets.sync(&[WidgetPlan { index: 0, monitor: 0, area, scale, widget: Arc::new(widget.clone()) }]);
    let mut trace = Trace::new(TraceSettings::from_widget(widget));
    let size = [area[2], area[3]];
    let start = Instant::now();
    let mut last: Option<Instant> = None;
    let mut beats = 0;
    let frames = (seconds * 60.0) as u64;
    for frame in 0..frames {
        let now = start + Duration::from_micros(16_667 * frame);
        if frame % 29 == 5 {
            beats += 1;
        }
        // Music, a pause that stops the line (timeout 1 s), and music again: a gap in the line.
        let t = frame as f32 / 60.0;
        let audio = if (0.62 * seconds..0.72 * seconds).contains(&t) {
            AudioFrame { beats, ..AudioFrame::default() }
        } else {
            AudioFrame {
                level: 0.7,
                raw_level: 0.6,
                beats,
                beat: 0.4 + 0.6 * ((beats % 3) as f32 / 2.0),
                ..AudioFrame::default()
            }
        };
        widgets.update(now, &audio);
        let dt = last.map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32());
        last = Some(now);
        let input = AudioInput {
            level: audio.level,
            raw_level: audio.raw_level,
            beats: audio.beats,
            beat: audio.beat,
            ..AudioInput::default()
        };
        trace.step(dt, &input, size);
    }
    let (mut capsules, mut draws) = (Vec::new(), Vec::new());
    widgets.draw(&mut capsules, &mut draws);
    let mut segments = Vec::new();
    trace.segments(size, &mut segments);
    for s in &mut segments {
        *s = [s[0] + area[0], s[1] + area[1], s[2] + area[0], s[3] + area[1]];
    }
    (capsules, draws, segments)
}

/// The merged capsules partition the line exactly (every capsule starts and ends on points of
/// the line, runs in order, gaps stay open), every point of a run lies within the tolerance of
/// its capsule and every point of a capsule within the tolerance of its run (both ways); radius,
/// glow and bounds follow the DPI scale and the span offset; the scissor rectangle stays within
/// the coverage target.
#[test]
fn ok_merged_capsules_match_the_line_with_span_offsets_and_dpi() {
    let cases: [(&str, [f32; 4], f32, WallpaperWidget); 6] = [
        ("defaults, 1080p", [0.0, 0.0, 1920.0, 1080.0], 1.0, WallpaperWidget::default()),
        (
            "span, portrait right of 1440p, 150 %, down, glow 1, thickness 10",
            [2560.0, 0.0, 1080.0, 1920.0],
            1.5,
            WallpaperWidget {
                direction: TraceDirection::Down,
                position: Some([0.5, 0.0]),
                glow: 1.0,
                thickness: 10.0,
                ..WallpaperWidget::default()
            },
        ),
        (
            "span, 4K at (3840, 360), 200 %, 30°, thickness 20, jitter 1",
            [3840.0, 360.0, 3840.0, 2160.0],
            2.0,
            WallpaperWidget {
                direction: TraceDirection::Degrees(30.0),
                position: Some([0.3, 0.7]),
                thickness: 20.0,
                glow: 1.0,
                jitter: 1.0,
                ..WallpaperWidget::default()
            },
        ),
        (
            "below, 125 %, level mode, 135°, speed 1",
            [0.0, 1080.0, 1920.0, 1080.0],
            1.25,
            WallpaperWidget {
                mode: TraceMode::Level,
                direction: TraceDirection::Degrees(135.0),
                speed: 1.0,
                ..WallpaperWidget::default()
            },
        ),
        (
            "slow 0.01, 270°, dot at the top",
            [0.0, 0.0, 1920.0, 1080.0],
            1.0,
            WallpaperWidget {
                direction: TraceDirection::Degrees(270.0),
                position: Some([0.5, 0.0]),
                speed: 0.01,
                ..WallpaperWidget::default()
            },
        ),
        (
            "near the edge, 89.9°, amplitude 0.5, sensitivity 1",
            [1920.0, 0.0, 1920.0, 1080.0],
            1.0,
            WallpaperWidget {
                direction: TraceDirection::Degrees(89.9),
                position: Some([0.02, 1.0]),
                amplitude: 0.5,
                sensitivity: 1.0,
                speed: 0.5,
                ..WallpaperWidget::default()
            },
        ),
    ];
    for (label, area, scale, widget) in cases {
        let widget = WallpaperWidget { silence_timeout: 1.0, dot_size: 0.0, ..widget };
        let (capsules, draws, segments) = widget_and_line(area, scale, &widget, 12.0);
        assert_eq!(draws.len(), 1, "{label}");
        let draw = &draws[0];
        assert_eq!(draw.capsules, 0..capsules.len(), "{label}");
        let thickness = widget.thickness;
        let radius = thickness * scale / 2.0;
        let glow = if widget.glow > 0.0 { (8.0 + thickness) * scale } else { 0.0 };
        assert!(capsules.iter().all(|c| c.radius == radius && c.alpha == 1.0), "{label}");
        assert_eq!(draw.glow_radius, glow, "{label}: glow radius");

        // The capsules partition the segments.
        let mut c = 0;
        let mut run: Vec<[f32; 4]> = Vec::new();
        let mut worst = 0.0f32;
        let mut worst_back = 0.0f32;
        for s in &segments {
            assert!(c < capsules.len(), "{label}: more line than capsules");
            let cap = &capsules[c];
            if run.is_empty() {
                assert_eq!(cap.a, [s[0], s[1]], "{label}: capsule {c} does not start on the line");
            }
            run.push(*s);
            for p in [[s[0], s[1]], [s[2], s[3]]] {
                worst = worst.max(distance(p, cap.a, cap.b));
            }
            if cap.b == [s[2], s[3]] {
                // Every point of the capsule axis is near the run (sampled every 0.5 px).
                let len = (cap.b[0] - cap.a[0]).hypot(cap.b[1] - cap.a[1]);
                let n = (len / 0.5).ceil().max(1.0) as usize;
                for k in 0..=n {
                    let f = k as f32 / n as f32;
                    let p = [cap.a[0] + (cap.b[0] - cap.a[0]) * f, cap.a[1] + (cap.b[1] - cap.a[1]) * f];
                    let near = run.iter().map(|g| distance(p, [g[0], g[1]], [g[2], g[3]])).fold(f32::MAX, f32::min);
                    worst_back = worst_back.max(near);
                }
                run.clear();
                c += 1;
            }
        }
        assert!(run.is_empty() && c == capsules.len(), "{label}: capsules and line end differently");
        assert!(worst <= MERGE_TOLERANCE + 2e-3, "{label}: a point lies {worst} px off its capsule");
        assert!(worst_back <= MERGE_TOLERANCE + 2e-3, "{label}: a capsule strays {worst_back} px off its run");
        let gaps = |n: usize, joined: &dyn Fn(usize) -> bool| (1..n).filter(|&i| !joined(i)).count();
        let segment_gaps = gaps(segments.len(), &|i| segments[i - 1][2..] == segments[i][..2]);
        let capsule_gaps = gaps(capsules.len(), &|i| capsules[i - 1].b == capsules[i].a);
        assert_eq!(segment_gaps, capsule_gaps, "{label}: gaps");
        assert!(segment_gaps >= 1 || widget.speed > 0.2, "{label}: the pause should leave a gap");

        // The bounds hold every capsule with its glow, clipped to the area, and nothing more.
        let e = radius + glow + 1.0;
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for cap in &capsules {
            b = [
                b[0].min(cap.a[0].min(cap.b[0]) - e),
                b[1].min(cap.a[1].min(cap.b[1]) - e),
                b[2].max(cap.a[0].max(cap.b[0]) + e),
                b[3].max(cap.a[1].max(cap.b[1]) + e),
            ];
        }
        let expected = [b[0].max(area[0]), b[1].max(area[1]), b[2].min(area[0] + area[2]), b[3].min(area[1] + area[3])];
        assert_eq!(draw.bounds, expected, "{label}: bounds");
        // The scissor and clear rectangle in the coverage target (as `Gpu::draw_widgets` builds
        // it) lies within the area, also with the span offset.
        let r = [
            draw.bounds[0].floor() - area[0],
            draw.bounds[1].floor() - area[1],
            draw.bounds[2].ceil() - area[0],
            draw.bounds[3].ceil() - area[1],
        ];
        assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= area[2] && r[3] <= area[3], "{label}: {r:?}");
        assert!(r[0] < r[2] && r[1] < r[3], "{label}: empty rectangle {r:?}");

        // Fill of the coverage pass, merged and unmerged.
        let quad = |a: [f32; 2], b: [f32; 2]| f64::from(((b[0] - a[0]).hypot(b[1] - a[1]) + 2.0 * e) * 2.0 * e);
        let merged: f64 = capsules.iter().map(|c| quad(c.a, c.b)).sum();
        let unmerged: f64 = segments.iter().map(|s| quad([s[0], s[1]], [s[2], s[3]])).sum();
        println!(
            "{label}: {} segments -> {} capsules ({segment_gaps} gaps), coverage fill {:.2} -> {:.2} Mpx, bounds \
             {:.0}x{:.0}",
            segments.len(),
            capsules.len(),
            unmerged / 1e6,
            merged / 1e6,
            draw.bounds[2] - draw.bounds[0],
            draw.bounds[3] - draw.bounds[1],
        );
    }
}

/// The coverage pass per frame after 10 s of music (sum of the capsule quads) and the cleared
/// area, for the cases of attempt 1 and the worst case for merging (jitter 1).
#[test]
fn info_coverage_cost_per_frame() {
    let cases: [(&str, [f32; 2], f32, f32, f32, f32, usize); 7] = [
        ("defaults, 1920x1080, 100 %", LANDSCAPE, 1.0, 2.5, 0.6, 0.1, 1),
        ("defaults, 3840x2160, 200 %", [3840.0, 2160.0], 2.0, 2.5, 0.6, 0.1, 1),
        ("thickness 10 (slider max), 200 %", [3840.0, 2160.0], 2.0, 10.0, 1.0, 0.1, 1),
        ("thickness 20 (config max), 200 %", [3840.0, 2160.0], 2.0, 20.0, 1.0, 0.1, 1),
        ("16 default widgets, 200 %", [3840.0, 2160.0], 2.0, 2.5, 0.6, 0.1, 16),
        ("jitter 1, 1080p", LANDSCAPE, 1.0, 2.5, 0.6, 1.0, 1),
        ("jitter 1, thickness 20, 200 %", [3840.0, 2160.0], 2.0, 20.0, 1.0, 1.0, 1),
    ];
    for (label, size, scale, thickness, glow, jitter, count) in cases {
        let w = WallpaperWidget { thickness, glow, jitter, ..WallpaperWidget::default() };
        let plans: Vec<WidgetPlan> = (0..count)
            .map(|index| WidgetPlan {
                index,
                monitor: 0,
                area: [0.0, 0.0, size[0], size[1]],
                scale,
                widget: Arc::new(w.clone()),
            })
            .collect();
        let mut widgets = Widgets::default();
        widgets.sync(&plans);
        let mut now = Instant::now();
        let mut beats = 0;
        for frame in 0..600 {
            if frame % 30 == 0 {
                beats += 1;
            }
            now += Duration::from_micros(16_667);
            widgets.update(now, &AudioFrame { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioFrame::default() });
        }
        let (mut capsules, mut draws) = (Vec::new(), Vec::new());
        widgets.draw(&mut capsules, &mut draws);
        let (mut fill, mut cleared) = (0.0f64, 0.0f64);
        for d in &draws {
            for c in &capsules[d.capsules.clone()] {
                let e = c.radius + d.glow_radius + 1.0;
                fill += f64::from(((c.b[0] - c.a[0]).hypot(c.b[1] - c.a[1]) + 2.0 * e) * 2.0 * e);
            }
            cleared += f64::from((d.bounds[2] - d.bounds[0]) * (d.bounds[3] - d.bounds[1]));
        }
        println!(
            "{label}: {} capsules, coverage pass {:.2} Mpx/frame, cleared and blended {:.2} Mpx/frame",
            capsules.len(),
            fill / 1e6,
            cleared / 1e6
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The idle path
// ---------------------------------------------------------------------------------------------

fn run_widgets(widgets: &mut Widgets, now: &mut Instant, seconds: f32, frame: impl Fn(u32) -> AudioFrame) {
    let mut beats = 0;
    for k in 0..(seconds * 60.0) as u32 {
        if k % 30 == 0 {
            beats += 1;
        }
        *now += Duration::from_micros(16_667);
        widgets.update(*now, &frame(beats));
    }
}

/// The scene composite is used only while a widget animates, or to poll for audio over a
/// background that is drawn too rarely; a kept dot is drawn over the background's own frames; a
/// fading dot keeps the composite until it is gone; with audio capture switched off during a
/// line, the line still runs out and then nothing polls.
#[test]
fn ok_the_overlay_follows_the_widget_state() {
    let loud = |beats| AudioFrame { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioFrame::default() };
    let quiet = |beats| AudioFrame { beats, ..AudioFrame::default() };
    for dot in [DotAfterSilence::Keep, DotAfterSilence::Fade, DotAfterSilence::Hide] {
        let w = WallpaperWidget { silence_timeout: 1.0, dot_after_silence: dot, ..WallpaperWidget::default() };
        let mut widgets = Widgets::default();
        widgets.sync(&[WidgetPlan {
            index: 0,
            monitor: 0,
            area: [0.0, 0.0, 1920.0, 1080.0],
            scale: 1.0,
            widget: Arc::new(w),
        }]);
        let mut now = Instant::now();
        run_widgets(&mut widgets, &mut now, 0.5, quiet);
        assert!(!widgets.animating(), "{dot:?}: idle at the start");
        assert!(widgets.wants_overlay(None) && widgets.wants_overlay(Some(14)), "{dot:?}");
        assert!(!widgets.wants_overlay(Some(15)) && !widgets.wants_overlay(Some(60)), "{dot:?}");
        run_widgets(&mut widgets, &mut now, 1.0, loud);
        assert!(widgets.animating() && widgets.wants_overlay(Some(60)), "{dot:?}: drawing");
        // 1 s timeout, then the rest runs out (0.2 widths per second from the right edge: 5 s).
        run_widgets(&mut widgets, &mut now, 0.5, quiet);
        assert!(widgets.wants_overlay(Some(60)), "{dot:?}: the line still runs out");
        let mut t = 0.0;
        while widgets.animating() {
            run_widgets(&mut widgets, &mut now, 0.1, quiet);
            t += 0.1;
            assert!(t < 10.0, "{dot:?}: never idle");
        }
        assert!(!widgets.wants_overlay(Some(30)), "{dot:?}: idle over a 30 fps background");
        let (mut capsules, mut draws) = (Vec::new(), Vec::new());
        widgets.draw(&mut capsules, &mut draws);
        let dot_drawn = !draws.is_empty();
        assert_eq!(dot_drawn, dot == DotAfterSilence::Keep, "{dot:?}: what an idle widget draws");
        println!("{dot:?}: idle {t:.1} s after the stop phase began");
    }

    // Audio capture switched off during a line: the line runs out with the overlay, then the
    // widget neither animates nor polls.
    let mut widgets = Widgets::default();
    let w = WallpaperWidget { silence_timeout: 1.0, ..WallpaperWidget::default() };
    widgets.sync(&[WidgetPlan {
        index: 0,
        monitor: 0,
        area: [0.0, 0.0, 1920.0, 1080.0],
        scale: 1.0,
        widget: Arc::new(w),
    }]);
    let mut now = Instant::now();
    run_widgets(&mut widgets, &mut now, 1.0, loud);
    widgets.set_audio(false);
    assert!(!widgets.listening() && widgets.wants_overlay(None), "the line still animates");
    run_widgets(&mut widgets, &mut now, 8.0, quiet);
    assert!(!widgets.animating() && !widgets.wants_overlay(None), "nothing to wait for");
}

// ---------------------------------------------------------------------------------------------
// Beat detection by music style
// ---------------------------------------------------------------------------------------------

const RATE: u32 = 48_000;
const TAU: f32 = 2.0 * PI;

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// White noise and its first difference (a high-passed noise for hi-hats and claps).
struct Noise {
    rng: Rng,
    prev: f32,
}

impl Noise {
    fn new(seed: u32) -> Self {
        Self { rng: Rng(seed), prev: 0.0 }
    }

    fn white(&mut self) -> f32 {
        self.rng.next()
    }

    fn high(&mut self) -> f32 {
        let w = self.rng.next();
        let d = w - self.prev;
        self.prev = w;
        d * 0.5
    }
}

/// A kick drum `t` seconds after the hit: a sine falling from about 120 to 50 Hz.
fn kick(t: f32, decay: f32) -> f32 {
    if !(0.0..=6.0 * decay).contains(&t) {
        return 0.0;
    }
    let phase = TAU * (50.0 * t + 70.0 * 0.03 * (1.0 - (-t / 0.03).exp()));
    phase.sin() * (-t / decay).exp()
}

/// A snare: a 190 Hz body and a noise burst.
fn snare(t: f32, white: f32) -> f32 {
    if !(0.0..=0.5).contains(&t) {
        return 0.0;
    }
    0.6 * (TAU * 190.0 * t).sin() * (-t / 0.05).exp() + 0.5 * white * (-t / 0.09).exp()
}

/// A clap: three quick bursts of high noise and a short tail, no low part.
fn clap(t: f32, high: f32) -> f32 {
    if !(0.0..=0.4).contains(&t) {
        return 0.0;
    }
    let burst = |o: f32| if t >= o { (-(t - o) / 0.006).exp() } else { 0.0 };
    let tail = if t >= 0.022 { 0.6 * (-(t - 0.022) / 0.07).exp() } else { 0.0 };
    high * 2.0 * (burst(0.0) + burst(0.011) + burst(0.022) + tail)
}

fn hat(t: f32, high: f32, decay: f32) -> f32 {
    if (0.0..=8.0 * decay).contains(&t) { high * (-t / decay).exp() } else { 0.0 }
}

/// A plucked bass note (bass guitar, synth pluck).
fn pluck(t: f32, f: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let attack = (t / 0.005).min(1.0);
    attack
        * (-t / decay).exp()
        * ((TAU * f * t).sin() + 0.5 * (TAU * 2.0 * f * t).sin() + 0.25 * (TAU * 3.0 * f * t).sin())
}

/// An 808: a sine gliding from twice its pitch down within 40 ms, long decay, a little drive.
fn tr808(t: f32, f: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let phase = TAU * (f * t + f * 0.04 * (1.0 - (-t / 0.04).exp()));
    let attack = (t / 0.002).min(1.0);
    (1.8 * phase.sin()).tanh() / 1.8f32.tanh() * (-t / decay).exp() * attack
}

/// A held bass note with its octave.
fn held_bass(t: f32, f: f32) -> f32 {
    (TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin()
}

/// A pad chord (A minor).
fn pad(t: f32) -> f32 {
    [220.0, 261.6, 329.6, 440.0].iter().map(|f| (TAU * f * t).sin()).sum::<f32>() / 4.0
}

/// A distorted power chord on `f`, struck `since` seconds ago.
fn power_chord(t: f32, since: f32, f: f32) -> f32 {
    let x = (TAU * f * t).sin() + (TAU * 1.5 * f * t).sin() + 0.5 * (TAU * 2.0 * f * t).sin();
    let env = (since / 0.01).min(1.0) * (0.6 + 0.4 * (-since / 0.3).exp());
    (3.0 * x).tanh() * env
}

/// A synthetic track: the samples, the hits the line should pulse on (kick, snare, 808) and
/// other hits reported separately (claps without a low part).
struct Track {
    samples: Vec<f32>,
    main: Vec<f32>,
    other: Vec<f32>,
}

/// Time since the latest of `times` (sorted) at or before `t`.
fn since_last(times: &[f32], t: f32) -> f32 {
    let i = times.partition_point(|x| *x <= t);
    if i == 0 { -1.0 } else { t - times[i - 1] }
}

fn grid(secs: f32, period: f32, offsets: &[f32]) -> Vec<f32> {
    let mut v: Vec<f32> = (0..(secs / period).ceil() as usize)
        .flat_map(|bar| offsets.iter().map(move |o| bar as f32 * period + o))
        .filter(|t| *t < secs)
        .collect();
    v.sort_by(f32::total_cmp);
    v
}

/// House at 128 BPM: four on the floor, claps on 2 and 4, open hats on the off-beats, a held sub
/// bass (sidechained to the kick, or not) and a pad. `kick_to_bass_db` sets the kick's level
/// against the bass.
fn house(secs: f32, kick_to_bass_db: f32, sidechain: bool, gain: f32) -> Track {
    let p = 60.0 / 128.0;
    let kicks = grid(secs, p, &[0.0]);
    let claps = grid(secs, 4.0 * p, &[p, 3.0 * p]);
    let hats = grid(secs, p, &[p / 2.0]);
    let bass_amp = 0.3;
    let kick_amp = bass_amp * 10f32.powf(kick_to_bass_db / 20.0);
    let mut noise = Noise::new(0x1357_9bdf);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let high = noise.high();
            let k = since_last(&kicks, t);
            let duck = if sidechain && k >= 0.0 { 1.0 - 0.85 * (-k / 0.09).exp() } else { 1.0 };
            let root = [55.0, 55.0, 43.65, 49.0][((t / (4.0 * p)) as usize) % 4];
            gain * (kick_amp * kick(k, 0.15)
                + 0.25 * clap(since_last(&claps, t), high)
                + 0.08 * hat(since_last(&hats, t), high, 0.08)
                + bass_amp * duck * held_bass(t, root)
                + 0.05 * pad(t))
        })
        .collect();
    Track { samples, main: kicks, other: claps }
}

/// Trance or house with the bass on the off-beats (plucked, between the kicks), `bass` = its
/// amplitude (the kick has 0.55).
fn offbeat_bass(secs: f32, bass_amp: f32) -> Track {
    let p = 60.0 / 138.0;
    let kicks = grid(secs, p, &[0.0]);
    let bass = grid(secs, p, &[p / 2.0]);
    let mut noise = Noise::new(0x2468_ace0);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let high = noise.high();
            0.55 * kick(since_last(&kicks, t), 0.13)
                + bass_amp * pluck(since_last(&bass, t), 55.0, 0.12)
                + 0.06 * hat(since_last(&bass, t), high, 0.05)
                + 0.06 * pad(t)
        })
        .collect();
    Track { samples, main: kicks, other: bass }
}

/// Drum and bass at 174 BPM: a two-step break (kick 1, snare 2, kick on the "and" of 3, snare 4)
/// over a loud held reese bass.
fn drum_and_bass(secs: f32) -> Track {
    let p = 60.0 / 174.0;
    let kicks = grid(secs, 4.0 * p, &[0.0, 2.5 * p]);
    let snares = grid(secs, 4.0 * p, &[p, 3.0 * p]);
    let hats = grid(secs, p / 2.0, &[0.0]);
    let mut noise = Noise::new(0x0f0f_1234);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (white, high) = (noise.white(), noise.high());
            let reese = ((TAU * 55.0 * t).sin() + (TAU * 55.7 * t).sin() + 0.5 * (TAU * 110.3 * t).sin()) / 2.0;
            0.5 * kick(since_last(&kicks, t), 0.1)
                + 0.45 * snare(since_last(&snares, t), white)
                + 0.05 * hat(since_last(&hats, t), high, 0.03)
                + 0.3 * (1.5 * reese).tanh()
        })
        .collect();
    let mut main = [kicks, snares].concat();
    main.sort_by(f32::total_cmp);
    Track { samples, main, other: Vec::new() }
}

/// Rock at 120 BPM: kick on 1 and 3 (and the "and" of 3), snare on 2 and 4, closed hats on the
/// eighths, a bass guitar on the eighths and distorted power chords struck every half bar.
fn rock(secs: f32) -> Track {
    let p = 0.5;
    let kicks = grid(secs, 4.0 * p, &[0.0, 2.0 * p, 2.5 * p]);
    let snares = grid(secs, 4.0 * p, &[p, 3.0 * p]);
    let eighths = grid(secs, p / 2.0, &[0.0]);
    let strums = grid(secs, 2.0 * p, &[0.0]);
    let mut noise = Noise::new(0xbeef_cafe);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (white, high) = (noise.white(), noise.high());
            let root = [41.2, 41.2, 55.0, 49.0][((t / (4.0 * p)) as usize) % 4];
            0.5 * kick(since_last(&kicks, t), 0.1)
                + 0.45 * snare(since_last(&snares, t), white)
                + 0.06 * hat(since_last(&eighths, t), high, 0.03)
                + 0.22 * pluck(since_last(&eighths, t), root, 0.25)
                + 0.12 * power_chord(t, since_last(&strums, t), root * 2.0)
        })
        .collect();
    let mut main = [kicks, snares].concat();
    main.sort_by(f32::total_cmp);
    Track { samples, main, other: Vec::new() }
}

/// Boom bap at 90 BPM: kicks on 1, the "and" of 2 and 3, snares on 2 and 4, swung hats, a held
/// sampled bass line.
fn boom_bap(secs: f32) -> Track {
    let p = 60.0 / 90.0;
    let kicks = grid(secs, 4.0 * p, &[0.0, 1.5 * p, 2.5 * p]);
    let snares = grid(secs, 4.0 * p, &[p, 3.0 * p]);
    let hats = grid(secs, p, &[0.0, 0.62 * p]);
    let mut noise = Noise::new(0x7777_1111);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (white, high) = (noise.white(), noise.high());
            let root = [49.0, 49.0, 41.2, 46.25][((t / (4.0 * p)) as usize) % 4];
            0.55 * kick(since_last(&kicks, t), 0.14)
                + 0.4 * snare(since_last(&snares, t), white)
                + 0.05 * hat(since_last(&hats, t), high, 0.04)
                + 0.18 * held_bass(t, root)
                + 0.05 * pad(t)
        })
        .collect();
    let mut main = [kicks, snares].concat();
    main.sort_by(f32::total_cmp);
    Track { samples, main, other: Vec::new() }
}

/// Trap at 140 BPM (half time): long 808s with a short kick on 1, the "and" of 2 and 3.5, a clap
/// on 3, hats in sixteenths with a triplet roll at the end of the bar.
fn trap(secs: f32) -> Track {
    let p = 60.0 / 140.0;
    let hits = grid(secs, 4.0 * p, &[0.0, 1.5 * p, 3.5 * p]);
    let claps = grid(secs, 4.0 * p, &[2.0 * p]);
    let mut hat_offsets: Vec<f32> = (0..12).map(|k| k as f32 * p / 4.0).collect();
    hat_offsets.extend((0..6).map(|k| 3.0 * p + k as f32 * p / 6.0));
    let hats = grid(secs, 4.0 * p, &hat_offsets);
    let mut noise = Noise::new(0x5151_7272);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let high = noise.high();
            let root = [43.65, 43.65, 49.0, 38.9][((t / (4.0 * p)) as usize) % 4];
            let h = since_last(&hits, t);
            0.55 * tr808(h, root, 0.7)
                + 0.25 * kick(h, 0.05)
                + 0.3 * clap(since_last(&claps, t), high)
                + 0.05 * hat(since_last(&hats, t), high, 0.02)
                + 0.04 * pad(t)
        })
        .collect();
    Track { samples, main: hits, other: claps }
}

/// A quiet breakdown: a pad and soft piano-like chords every two beats (a low note with the
/// chord), no drums.
fn breakdown(secs: f32) -> Track {
    let p = 0.5;
    let chords = grid(secs, 2.0 * p, &[0.0]);
    let n = (secs * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let c = since_last(&chords, t);
            let notes = 0.5 * pluck(c, 110.0, 0.6)
                + 0.3 * pluck(c, 220.0, 0.5)
                + 0.3 * pluck(c, 261.6, 0.5)
                + 0.3 * pluck(c, 329.6, 0.5);
            0.15 * notes + 0.06 * pad(t)
        })
        .collect();
    Track { samples, main: chords, other: Vec::new() }
}

/// Speech-like audio (as in attempt 1, with the voice's pitch `f0`): voiced syllables of
/// 120–260 ms with formants, 40–160 ms pauses, now and then a fricative.
fn speech(secs: f32, amp: f32, f0: f32, seed: u32) -> Vec<f32> {
    let mut rng = Rng(seed);
    let n = (secs * RATE as f32) as usize;
    let mut out = vec![0.0; n];
    let mut t = 0.1f32;
    let at = |s: f32| (s * RATE as f32) as usize;
    while t < secs - 0.3 {
        let len = 0.12 + 0.14 * (rng.next() * 0.5 + 0.5);
        let f1 = 300.0 + 500.0 * (rng.next() * 0.5 + 0.5);
        let f2 = 900.0 + 1500.0 * (rng.next() * 0.5 + 0.5);
        let loud = 0.5 + 0.5 * (rng.next() * 0.5 + 0.5);
        let (start, end) = (at(t), at(t + len).min(n));
        for (j, v) in out[start..end].iter_mut().enumerate() {
            let tt = j as f32 / RATE as f32;
            let env = (tt / 0.02).min(1.0) * ((len - tt) / 0.04).clamp(0.0, 1.0);
            let f = f0 * (1.0 + 0.05 * (6.0 * tt).sin());
            let mut s = 0.0;
            for h in 1..30 {
                let fh = f * h as f32;
                let w = (-((fh - f1) / 150.0).powi(2)).exp() + 0.6 * (-((fh - f2) / 250.0).powi(2)).exp() + 0.05;
                s += w * (TAU * fh * tt).sin();
            }
            *v += amp * loud * env * s / 3.0;
        }
        if rng.next() > 0.3 {
            let fe = (end + at(0.08)).min(n);
            let mut prev = 0.0;
            for v in &mut out[end..fe] {
                let w = rng.next();
                *v += amp * 0.3 * (w - prev);
                prev = w;
            }
        }
        t += len + 0.04 + 0.12 * (rng.next() * 0.5 + 0.5);
    }
    out
}

/// Feeds `samples` in 10 ms packets; returns the beats with their strength.
fn detect(samples: &[f32]) -> Vec<(f32, f32)> {
    let mut a = Analyzer::new(RATE);
    let mut count = a.frame().beats;
    let mut out = Vec::new();
    for (i, block) in samples.chunks(480).enumerate() {
        a.push(block);
        if a.frame().beats != count {
            count = a.frame().beats;
            out.push(((i + 1) as f32 * 0.01, a.frame().beat));
        }
    }
    out
}

/// Of the hits after `from`: the share found (a beat 0–100 ms after the hit), the share drawn as
/// a pulse at the default sensitivity (strength at least 0.25), the beats matching no hit of
/// `main` (extra) per 10 s, and the beats per second.
fn score(beats: &[(f32, f32)], main: &[f32], from: f32, to: f32) -> (f32, f32, f32, f32) {
    let hits: Vec<f32> = main.iter().copied().filter(|t| *t >= from && *t < to - 0.2).collect();
    let late: Vec<(f32, f32)> = beats.iter().copied().filter(|(t, _)| *t >= from && *t < to).collect();
    let near = |h: f32, b: f32| b >= h && b <= h + 0.1;
    let found = hits.iter().filter(|h| late.iter().any(|(b, _)| near(**h, *b))).count();
    let drawn = hits.iter().filter(|h| late.iter().any(|(b, s)| near(**h, *b) && *s >= 0.25)).count();
    let extra = late.iter().filter(|(b, _)| !main.iter().any(|h| near(*h, *b))).count();
    let n = hits.len().max(1) as f32;
    let span = to - from;
    (found as f32 / n, drawn as f32 / n, extra as f32 * 10.0 / span, late.len() as f32 / span)
}

fn report(label: &str, track: &Track) {
    const FROM: f32 = 2.0;
    let secs = track.samples.len() as f32 / RATE as f32;
    let beats = detect(&track.samples);
    let (found, drawn, extra, rate) = score(&beats, &track.main, FROM, secs);
    let mut line = format!(
        "{label}: {:.0} % of hits found, {:.0} % drawn, {extra:.1} extra per 10 s, {rate:.2} beats/s",
        found * 100.0,
        drawn * 100.0
    );
    let missed: Vec<String> = track
        .main
        .iter()
        .filter(|h| **h >= FROM && **h < secs - 0.2 && !beats.iter().any(|(b, _)| *b >= **h && *b <= **h + 0.1))
        .take(6)
        .map(|h| format!("{h:.2}"))
        .collect();
    if !missed.is_empty() {
        line.push_str(&format!(" [missed at {}]", missed.join(", ")));
    }
    if !track.other.is_empty() {
        let (other, _, _, _) = score(&beats, &track.other, FROM, secs);
        line.push_str(&format!(" (other hits found: {:.0} %)", other * 100.0));
    }
    println!("{line}");
}

/// Of the main hits after the first 2 s of a 16 s track: the share found, the extra beats per
/// 10 s and the beats per second.
fn measure(track: &Track) -> (f32, f32, f32) {
    let secs = track.samples.len() as f32 / RATE as f32;
    let (found, _, extra, rate) = score(&detect(&track.samples), &track.main, 2.0, secs);
    (found, extra, rate)
}

/// P9v2-N1: a kick drum under a held bass hardly raises the low bands. On the confirmed beat
/// grid it makes a beat anyway (before: 41–69 % found without a sidechain, 52 % with one at
/// -6 dB), still without extra beats.
#[test]
fn p9v2_n1_kicks_under_a_held_bass_pulse_on_the_grid() {
    for (db, sidechain, least) in [(0.0, false, 0.75), (-6.0, false, 0.65), (-12.0, false, 0.55), (-6.0, true, 0.75)] {
        let (found, extra, _) = measure(&house(16.0, db, sidechain, 1.0));
        assert!(found >= least && extra == 0.0, "kick {db} dB, sidechain {sidechain}: {found} found, {extra} extra");
    }
}

/// P9v2-N1: two onsets an eighth apart no longer lock the beat to twice the tempo (an off-beat
/// bass 9 dB under the kick at 138 BPM: before 3.2 beats per second and 38 % of the kicks).
#[test]
fn p9v2_n1_eighth_notes_do_not_double_the_tempo() {
    let (found, _, rate) = measure(&offbeat_bass(16.0, 0.2));
    assert!(found >= 0.5 && rate < 2.3, "{found} found, {rate} beats/s");
}

/// P9v2-N1: the clear patterns keep one pulse per beat without extra beats, speech and held
/// sounds do not pulse more.
#[test]
fn p9v2_n1_clear_patterns_speech_and_held_sounds_stay() {
    for (label, track, least) in
        [("drum and bass", drum_and_bass(16.0), 0.95), ("boom bap", boom_bap(16.0), 1.0), ("rock", rock(16.0), 0.75)]
    {
        let (found, extra, _) = measure(&track);
        assert!(found >= least && extra == 0.0, "{label}: {found} found, {extra} extra");
    }
    let (found, extra, _) = measure(&house(16.0, 6.0, true, 0.1));
    assert!(found >= 0.8 && extra == 0.0, "house at -20 dB: {found} found, {extra} extra");
    for (f0, seed) in [(100.0, 0x2545_f491), (210.0, 0x1234_4321)] {
        let late = detect(&speech(16.0, 0.3, f0, seed)).iter().filter(|(t, _)| *t >= 2.0).count();
        assert!(late as f32 / 14.0 < 2.4, "speech at {f0} Hz: {late} beats in 14 s");
    }
    let n = (16.0 * RATE as f32) as usize;
    let mut noise = Noise::new(0x7654_3210);
    let held: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            0.3 * held_bass(t, [55.0, 43.65][((t / 2.0) as usize) % 2]) + 0.08 * pad(t) + 0.02 * noise.white()
        })
        .collect();
    let late = detect(&held).iter().filter(|(t, _)| *t >= 2.0).count();
    assert!(late <= 3, "a held bass changing every 2 s and a pad: {late} beats in 14 s");
}

/// Beat detection on synthetic tracks in common styles (printed; quoted in the report).
#[test]
fn info_beat_detection_by_style() {
    const SECS: f32 = 16.0;
    println!("--- electronic ---");
    report("house 128, sidechained bass, kick +6 dB to the bass", &house(SECS, 6.0, true, 1.0));
    for db in [6.0, 0.0, -3.0, -6.0, -9.0, -12.0] {
        report(
            &format!("house 128, held bass (no sidechain), kick {db:+} dB to the bass"),
            &house(SECS, db, false, 1.0),
        );
    }
    report("house 128, sidechained, kick -6 dB to the bass", &house(SECS, -6.0, true, 1.0));
    report("trance 138, bass on the off-beats, -4 dB to the kick (other = bass)", &offbeat_bass(SECS, 0.35));
    report("trance 138, bass on the off-beats, -9 dB to the kick (other = bass)", &offbeat_bass(SECS, 0.2));
    report("drum and bass 174, two-step over a reese bass", &drum_and_bass(SECS));
    println!("--- rock and hip-hop ---");
    report("rock 120, bass guitar in eighths, power chords", &rock(SECS));
    report("boom bap 90, held bass", &boom_bap(SECS));
    report("trap 140 half time, 808s (other = claps)", &trap(SECS));
    println!("--- quiet passages ---");
    report("house sidechained at -20 dB", &house(SECS, 6.0, true, 0.1));
    report("house sidechained at -25 dB", &house(SECS, 6.0, true, 0.0562));
    report("house sidechained at -30 dB", &house(SECS, 6.0, true, 0.0316));
    report("house sidechained at -35 dB", &house(SECS, 6.0, true, 0.0178));
    report("breakdown: pad and soft chords every 2 beats (hits = chords)", &breakdown(SECS));
    println!("--- no beats ---");
    let n = (SECS * RATE as f32) as usize;
    let mut noise = Noise::new(0x7654_3210);
    let held: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let root = [55.0, 43.65][((t / 2.0) as usize) % 2];
            0.3 * held_bass(t, root) + 0.08 * pad(t) + 0.02 * noise.white()
        })
        .collect();
    let late = detect(&held).iter().filter(|(t, _)| *t >= 2.0).count();
    println!("held bass changing every 2 s, pad, quiet noise: {:.2} beats/s", late as f32 / (SECS - 2.0));
    println!("--- speech ---");
    for (label, amp, f0, seed) in [
        ("speech, low voice (100 Hz)", 0.3, 100.0, 0x2545_f491),
        ("speech, high voice (210 Hz)", 0.3, 210.0, 0x1234_4321),
    ] {
        let samples = speech(SECS, amp, f0, seed);
        let beats = detect(&samples);
        let late = beats.iter().filter(|(t, _)| *t >= 2.0).count();
        let drawn = beats.iter().filter(|(t, s)| *t >= 2.0 && *s >= 0.25).count();
        println!("{label}: {:.2} beats/s ({:.2} drawn)", late as f32 / (SECS - 2.0), drawn as f32 / (SECS - 2.0));
    }
    // A podcast: a low voice over quiet house (-18 dB).
    let voice = speech(SECS, 0.3, 110.0, 0x0bad_cafe);
    let bed = house(SECS, 6.0, true, 0.125);
    let mixed: Vec<f32> = voice.iter().zip(&bed.samples).map(|(v, m)| v + m).collect();
    report(
        "podcast: voice over house at -18 dB (hits = kicks)",
        &Track { samples: mixed, main: bed.main, other: Vec::new() },
    );
}

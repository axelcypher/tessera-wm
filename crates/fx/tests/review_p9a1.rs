//! Tests of the review of phase 9, attempt 1 (`docs/reviews/phase-9-attempt-1.md`): wallpaper
//! widgets and the audio trace ("heart monitor"), adopted from `review-tests/phase-9-attempt-1.rs`
//! as an integration test of `tessera-fx` against its public API and the public trace simulation
//! of `tessera-config`.
//!
//! `ok_*` tests check behaviour the review relies on. The `p9_n*` tests were the review's `bug_*`
//! tests (and new regression tests) of the findings, which are fixed now. `info_*` tests print
//! measurements (beat detection on synthetic signals, GPU fill; `-- --nocapture`).
//!
//! Changed against the review's file: `ok_the_ring_is_capped` filled the ring within 150 s
//! because the line was cut off (P9-N1); now the sampling stretches so that the whole trail fits,
//! and the test checks the cap and the edge in the steady state. `info_coverage_fill_per_frame`
//! counts the cleared area of the bounds (P9-N3).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::trace::{AudioInput, FADE_SECONDS, MAX_SAMPLES, PULSE_SECONDS, Trace, TraceSettings, TraceState};
use tessera_config::widget::{DotAfterSilence, TraceDirection, TraceMode, WallpaperWidget};
use tessera_fx::audio::{Analyzer, AudioFrame};
use tessera_fx::layers::{IDLE_POLL_FPS, TickInputs, plan_tick};
use tessera_fx::widgets::{Capsule, WidgetDraw, WidgetPlan, Widgets};

const FRAME: f32 = 1.0 / 60.0;
const LANDSCAPE: [f32; 2] = [1920.0, 1080.0];
const PORTRAIT: [f32; 2] = [1080.0, 1920.0];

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

/// Runs `seconds` of 60 Hz frames with `input`; returns the state changes with their time.
fn run(trace: &mut Trace, seconds: f32, input: AudioInput, size: [f32; 2]) -> Vec<(TraceState, f64)> {
    let mut seen: Vec<(TraceState, f64)> = Vec::new();
    for _ in 0..(seconds / FRAME).round() as usize {
        trace.step(FRAME, &input, size);
        if seen.last().is_none_or(|(s, _)| *s != trace.state()) {
            seen.push((trace.state(), trace.time()));
        }
    }
    seen
}

/// Music with a beat every 0.5 s for `seconds`.
fn beating(trace: &mut Trace, seconds: f32, size: [f32; 2]) {
    let mut beats = 0;
    for frame in 0..(seconds / FRAME).round() as usize {
        if frame % 30 == 3 {
            beats += 1;
        }
        trace.step(FRAME, &music(beats), size);
    }
}

fn inside(p: [f32; 2], size: [f32; 2]) -> bool {
    p[0] >= 0.0 && p[0] <= size[0] && p[1] >= 0.0 && p[1] <= size[1]
}

/// The farthest any corner of the monitor lies from the anchor along `u`, in pixels.
fn reach(anchor: [f32; 2], u: [f32; 2], size: [f32; 2]) -> f32 {
    [[0.0, 0.0], [size[0], 0.0], [0.0, size[1]], size]
        .iter()
        .map(|c| (c[0] - anchor[0]) * u[0] + (c[1] - anchor[1]) * u[1])
        .fold(0.0, f32::max)
}

const ANGLES: [f32; 14] = [0.0, 15.0, 30.0, 45.0, 60.0, 89.9, 90.0, 135.0, 180.0, 225.0, 270.0, 300.0, -45.0, 765.0];

// ---------------------------------------------------------------------------------------------
// The silence state machine and the geometry
// ---------------------------------------------------------------------------------------------

/// Drawing → silent at once, stopped after exactly `silence_timeout`, idle once the rest has
/// crossed the monitor, for named and diagonal directions, landscape and portrait monitors and
/// timeouts at the ends of the range.
#[test]
fn ok_state_machine_timings_for_every_direction() {
    for size in [LANDSCAPE, PORTRAIT] {
        for angle in ANGLES {
            for timeout in [1.0, 3.0, 4.5, 30.0] {
                let s = settings(|w| {
                    w.direction = TraceDirection::Degrees(angle);
                    w.silence_timeout = timeout;
                    w.position = Some([0.3, 0.7]);
                });
                let mut trace = Trace::new(s);
                assert_eq!(trace.state(), TraceState::Idle);
                beating(&mut trace, 2.0, size);
                assert_eq!(trace.state(), TraceState::Drawing);
                let start = trace.time();
                let seen = run(&mut trace, timeout + 30.0, silence(4), size);
                let states: Vec<TraceState> = seen.iter().map(|(s, _)| *s).collect();
                assert_eq!(states, [TraceState::Silent, TraceState::Stopped, TraceState::Idle], "{angle} {timeout}");
                let stopped = seen[1].1 - start;
                assert!(
                    (stopped - f64::from(timeout)).abs() <= f64::from(FRAME) * 1.01,
                    "{angle} {timeout}: {stopped}"
                );
                // The rest needs the time to cross from the dot to the farthest corner (plus the
                // project's margin of 5 % of the longer side).
                let u = TraceDirection::Degrees(angle).vector();
                let anchor = [0.3 * size[0], 0.7 * size[1]];
                let px_per_s = 0.2 * size[0];
                let lo = f64::from(reach(anchor, u, size) / px_per_s);
                // The margin of the enlarged monitor projects onto the direction by |ux| + |uy|.
                let margin = (0.05 * size[0].max(size[1]) + 4.0) * (u[0].abs() + u[1].abs());
                let hi = f64::from((reach(anchor, u, size) + margin + 2.0) / px_per_s);
                let gone = seen[2].1 - seen[1].1;
                assert!(
                    gone >= lo && gone <= hi + f64::from(FRAME),
                    "{angle} {timeout} {size:?}: {lo} <= {gone} <= {hi}"
                );
            }
        }
    }
}

/// The dot moves at a right angle to the travel direction, the trail scrolls along it, and
/// the pulse is back on the baseline 0.36 s after the beat.
#[test]
fn ok_displacement_is_perpendicular_and_the_trail_scrolls_for_diagonals() {
    for angle in ANGLES {
        let u = TraceDirection::Degrees(angle).vector();
        let s = settings(|w| {
            w.direction = TraceDirection::Degrees(angle);
            w.position = Some([0.5, 0.5]);
            w.jitter = 0.0;
        });
        let n = tessera_config::trace::normal(u);
        assert!((n[0] * u[0] + n[1] * u[1]).abs() < 1e-5);
        let mut trace = Trace::new(s);
        run(&mut trace, 0.5, music(0), LANDSCAPE);
        trace.step(FRAME, &music(1), LANDSCAPE);
        let mut highest = 0.0f32;
        let mut t = 0.0;
        while t < PULSE_SECONDS + 0.05 {
            trace.step(0.002, &music(1), LANDSCAPE);
            t += 0.002;
            let (dot, _) = trace.dot(LANDSCAPE).unwrap();
            let rel = [dot[0] - 960.0, dot[1] - 540.0];
            assert!((rel[0] * u[0] + rel[1] * u[1]).abs() < 1e-2, "{angle}: along");
            highest = highest.max(rel[0] * n[0] + rel[1] * n[1]);
        }
        assert!(highest > 0.9 * 0.12 * 1080.0, "{angle}: {highest}");
        assert!(trace.displacement().abs() < 1e-4, "{angle}: back on the baseline after the pulse");
        // Along the line the points get farther from the dot with their age.
        let mut segments = Vec::new();
        trace.segments(LANDSCAPE, &mut segments);
        let along = |x: f32, y: f32| (x - 960.0) * u[0] + (y - 540.0) * u[1];
        assert!(segments.windows(2).all(|w| along(w[1][2], w[1][3]) >= along(w[0][2], w[0][3]) - 1e-3), "{angle}");
    }
}

/// While music plays for a long time, the line runs from the dot out over the edge: its oldest
/// point lies outside the monitor (default speed, any direction and anchor, both orientations).
#[test]
fn ok_the_line_reaches_the_edge_at_the_default_speed() {
    for size in [LANDSCAPE, PORTRAIT] {
        for angle in ANGLES {
            for position in [[0.0, 0.0], [0.5, 0.5], [1.0, 1.0], [0.25, 0.9], [0.9, 0.1]] {
                let s = settings(|w| {
                    w.direction = TraceDirection::Degrees(angle);
                    w.position = Some(position);
                });
                let mut trace = Trace::new(s);
                beating(&mut trace, 40.0, size);
                let mut segments = Vec::new();
                trace.segments(size, &mut segments);
                // A line that leaves the monitor right at the dot (an anchor on the edge, pointing
                // away) may have no visible segment at all.
                let Some(last) = segments.last() else {
                    assert!(position.contains(&0.0) || position.contains(&1.0), "{angle} {position:?}");
                    continue;
                };
                assert!(!inside([last[2], last[3]], size), "{angle} {position:?} {size:?}: {last:?}");
                assert!(trace.len() <= MAX_SAMPLES);
            }
        }
    }
}

/// P9-N1: at slow speeds the sample ring (8192 points at 100 per second) was shorter than the
/// time the line needs to leave the monitor, so the line ended in the middle of the monitor.
/// Now the sampling stretches to fit the ring: slow lines run out over the edge, also with the
/// settings slider's 0.02 on a portrait monitor and with `speed` 0.01 on a landscape one.
#[test]
fn p9_n1_slow_lines_reach_the_edge() {
    let cases = [
        (PORTRAIT, TraceDirection::Down, [0.5, 0.0], 0.02),
        (PORTRAIT, TraceDirection::Down, [0.5, 0.1], 0.015),
        (LANDSCAPE, TraceDirection::Left, [1.0, 0.5], 0.01),
    ];
    let mut cut = Vec::new();
    for (size, direction, position, speed) in cases {
        let mut trace = Trace::new(settings(|w| {
            w.direction = direction;
            w.position = Some(position);
            w.speed = speed;
        }));
        beating(&mut trace, 200.0, size);
        let mut segments = Vec::new();
        trace.segments(size, &mut segments);
        let last = segments.last().unwrap();
        if inside([last[2], last[3]], size) {
            cut.push(format!("{size:?} {direction:?} speed {speed}: the line ends at {:?}", [last[2], last[3]]));
        }
    }
    assert!(cut.is_empty(), "{cut:#?}");
}

/// Extreme but valid values: every coordinate is finite, the draw list is bounded and the
/// bounds stay inside the monitor area.
#[test]
fn ok_extreme_values_stay_bounded() {
    let area = [2560.0, 0.0, 3840.0, 2160.0];
    let extremes = [
        |w: &mut WallpaperWidget| {
            w.speed = 2.0;
            w.amplitude = 0.5;
            w.thickness = 20.0;
            w.glow = 1.0;
            w.dot_size = 40.0;
            w.sensitivity = 1.0;
            w.jitter = 1.0;
            w.position = Some([1.5, 1.5]);
            w.direction = TraceDirection::Degrees(135.0);
        },
        |w: &mut WallpaperWidget| {
            w.speed = 0.01;
            w.amplitude = 0.0;
            w.thickness = 0.5;
            w.glow = 0.0;
            w.dot_size = 0.0;
            w.position = Some([-0.5, -0.5]);
            w.silence_threshold = 0.85;
            w.direction = TraceDirection::Degrees(315.0);
        },
        |w: &mut WallpaperWidget| {
            w.mode = TraceMode::Level;
            w.sensitivity = 1.0;
            w.jitter = 1.0;
            w.amplitude = 0.5;
            w.silence_threshold = 0.0;
            w.direction = TraceDirection::Degrees(1.0e9);
            w.position = Some([0.2, 0.2]);
        },
    ];
    for (k, f) in extremes.iter().enumerate() {
        let plans: Vec<WidgetPlan> = (0..16)
            .map(|index| {
                let mut w = WallpaperWidget::default();
                f(&mut w);
                WidgetPlan { index, monitor: 1, area, scale: 4.0, widget: Arc::new(w) }
            })
            .collect();
        let mut widgets = Widgets::default();
        widgets.sync(&plans);
        let mut now = Instant::now();
        let mut beats = 0;
        for frame in 0..(120 * 60) {
            if frame % 9 == 0 {
                beats += 1;
            }
            now += Duration::from_micros(16_667);
            widgets.update(now, &AudioFrame { level: 1.0, raw_level: 0.9, beats, beat: 1.0, ..AudioFrame::default() });
        }
        let (mut capsules, mut draws): (Vec<Capsule>, Vec<WidgetDraw>) = (Vec::new(), Vec::new());
        widgets.draw(&mut capsules, &mut draws);
        assert!(capsules.len() <= 16 * (MAX_SAMPLES + 1), "{k}: {}", capsules.len());
        assert!(capsules.iter().all(|c| c.a.iter().chain(&c.b).all(|v| v.is_finite()) && c.radius.is_finite()));
        for d in &draws {
            assert!(d.bounds[0] >= area[0] && d.bounds[2] <= area[0] + area[2], "{k}: {:?}", d.bounds);
            assert!(d.bounds[1] >= area[1] && d.bounds[3] <= area[1] + area[3], "{k}: {:?}", d.bounds);
            assert!(d.capsules.end <= capsules.len());
        }
        println!(
            "extreme {k}: {} capsules in {} draws, {:?}",
            capsules.len(),
            draws.len(),
            widgets.telemetry().first()
        );
    }
}

/// The ring buffer cap at its worst: the slowest speed on a portrait monitor, with the dot below
/// the monitor, uses most of it once the line is complete, never grows beyond `MAX_SAMPLES`,
/// and the line still runs out over the far edge.
#[test]
fn ok_the_ring_is_capped() {
    let mut trace = Trace::new(settings(|w| {
        w.speed = 0.01;
        w.direction = TraceDirection::Up;
        w.position = Some([0.5, 1.5]);
    }));
    beating(&mut trace, 150.0, PORTRAIT);
    assert!(trace.len() <= MAX_SAMPLES);
    beating(&mut trace, 200.0, PORTRAIT);
    assert!(trace.len() <= MAX_SAMPLES && trace.len() > MAX_SAMPLES * 9 / 10, "{}", trace.len());
    let mut segments = Vec::new();
    trace.segments(PORTRAIT, &mut segments);
    let last = segments.last().unwrap();
    assert!(last[3] < 0.0, "the line ends at {last:?}");
}

/// "fade": the dot fades within a second after the timeout; nothing is drawn afterwards.
#[test]
fn ok_dot_after_silence() {
    let mut trace = Trace::new(settings(|w| {
        w.dot_after_silence = DotAfterSilence::Fade;
        w.silence_timeout = 3.0;
    }));
    beating(&mut trace, 1.0, LANDSCAPE);
    run(&mut trace, 3.0 + FADE_SECONDS + 0.05, silence(2), LANDSCAPE);
    assert_eq!(trace.dot(LANDSCAPE), None);
}

/// Beats in silence and beats while the gate opens do not jump; the beat of the very first
/// frame (counter seen for the first time) is not a beat.
#[test]
fn ok_no_pulse_without_sound_or_on_the_first_counter() {
    let mut trace = Trace::new(settings(|w| w.jitter = 0.0));
    trace.step(FRAME, &music(77), LANDSCAPE);
    run(&mut trace, 0.5, music(77), LANDSCAPE);
    assert!(trace.displacement().abs() < 1e-6, "the first counter value is no beat");
    run(&mut trace, 0.5, silence(78), LANDSCAPE);
    run(&mut trace, 0.5, music(78), LANDSCAPE);
    assert!(trace.displacement().abs() < 1e-6, "a beat counted in silence makes no pulse later");
}

/// P9-N5: an idle trace that never heard audio started a flat line when `silence_timeout` was
/// raised above the silence so far (a configuration change or the "Stop after" slider). Now
/// only audio starts a line.
#[test]
fn p9_n5_raising_the_timeout_does_not_revive_a_line() {
    let mut trace = Trace::new(settings(|w| w.silence_timeout = 4.0));
    run(&mut trace, 2.0, silence(0), LANDSCAPE);
    assert_eq!(trace.state(), TraceState::Idle);
    trace.set_settings(settings(|w| w.silence_timeout = 30.0));
    run(&mut trace, 2.0, silence(0), LANDSCAPE);
    assert_eq!((trace.state(), trace.len()), (TraceState::Idle, 0), "a line appeared without audio");
}

/// P9-N5: at `[wallpaper] fps` below 4 every tick advanced the trace by at most 0.25 s, so the
/// trace ran in slow motion. Now long ticks are simulated in sub-steps: at 2 fps the 4 s timeout
/// takes 4 s.
#[test]
fn p9_n5_low_frame_rates_keep_real_time() {
    let mut widgets = Widgets::default();
    widgets.sync(&[WidgetPlan {
        index: 0,
        monitor: 0,
        area: [0.0, 0.0, 1920.0, 1080.0],
        scale: 1.0,
        widget: Arc::new(WallpaperWidget::default()),
    }]);
    let mut now = Instant::now();
    let loud = AudioFrame { level: 0.5, raw_level: 0.5, ..AudioFrame::default() };
    for _ in 0..4 {
        now += Duration::from_millis(500);
        widgets.update(now, &loud);
    }
    let mut real = 0.0;
    while widgets.telemetry()[0].state != TraceState::Stopped && real < 20.0 {
        now += Duration::from_millis(500);
        real += 0.5;
        widgets.update(now, &AudioFrame::default());
    }
    assert!((real - 4.0f32).abs() <= 0.5, "the 4 s timeout took {real} s at 2 fps");
}

// ---------------------------------------------------------------------------------------------
// Rendering plan
// ---------------------------------------------------------------------------------------------

/// P9-N2: the glow reached `(8 + thickness × scale) × scale` pixels, growing with the square of
/// the DPI scale. Now renderer and preview share `(8 + thickness) × scale`: twice the scale,
/// twice the glow.
#[test]
fn p9_n2_glow_radius_scales_once_with_dpi() {
    let glow = |scale: f32| {
        let mut widgets = Widgets::default();
        widgets.sync(&[WidgetPlan {
            index: 0,
            monitor: 0,
            area: [0.0, 0.0, 3840.0, 2160.0],
            scale,
            widget: Arc::new(WallpaperWidget { thickness: 10.0, ..WallpaperWidget::default() }),
        }]);
        let mut now = Instant::now();
        for _ in 0..30 {
            now += Duration::from_micros(16_667);
            widgets.update(now, &AudioFrame { level: 0.5, raw_level: 0.5, ..AudioFrame::default() });
        }
        let (mut c, mut d) = (Vec::new(), Vec::new());
        widgets.draw(&mut c, &mut d);
        d[0].glow_radius
    };
    let (one, two) = (glow(1.0), glow(2.0));
    assert!((two / one - 2.0).abs() < 0.01, "scale 1: {one} px, scale 2: {two} px");
}

/// The coverage pass of `count` widgets after 10 s of music: pixel shader invocations per frame
/// (sum of the capsule quads, as the vertex shader builds them), the cleared area (the bounds of
/// every widget), the capsules and the glow radius.
fn coverage_fill(size: [f32; 2], scale: f32, thickness: f32, glow: f32, count: usize) -> (f64, f64, usize, f32) {
    let plans: Vec<WidgetPlan> = (0..count)
        .map(|index| WidgetPlan {
            index,
            monitor: 0,
            area: [0.0, 0.0, size[0], size[1]],
            scale,
            widget: Arc::new(WallpaperWidget { thickness, glow, ..WallpaperWidget::default() }),
        })
        .collect();
    let mut widgets = Widgets::default();
    widgets.sync(&plans);
    let mut now = Instant::now();
    let mut beats = 0;
    for frame in 0..(10 * 60) {
        if frame % 30 == 0 {
            beats += 1;
        }
        now += Duration::from_micros(16_667);
        widgets.update(now, &AudioFrame { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioFrame::default() });
    }
    let (mut capsules, mut draws) = (Vec::new(), Vec::new());
    widgets.draw(&mut capsules, &mut draws);
    let mut fill = 0.0f64;
    let mut cleared = 0.0f64;
    for d in &draws {
        for c in &capsules[d.capsules.clone()] {
            let e = c.radius + d.glow_radius + 1.0;
            let len = (c.b[0] - c.a[0]).hypot(c.b[1] - c.a[1]);
            fill += f64::from((len + 2.0 * e) * 2.0 * e);
        }
        cleared += f64::from((d.bounds[2] - d.bounds[0]) * (d.bounds[3] - d.bounds[1]));
    }
    (fill, cleared, capsules.len(), draws.first().map_or(0.0, |d| d.glow_radius))
}

/// P9-N3: merged capsules and clearing only the bounds cut the cost of the coverage pass (the
/// review measured 0.6 and 52.6 Mpx per frame and cleared 2.1 and 133 Mpx per frame).
#[test]
fn p9_n3_the_coverage_pass_is_cheaper() {
    let (fill, cleared, _, _) = coverage_fill([1920.0, 1080.0], 1.0, 2.5, 0.6, 1);
    assert!(fill < 0.35e6 && cleared < 1.0e6, "{fill} {cleared}");
    let (fill, cleared, _, _) = coverage_fill([3840.0, 2160.0], 2.0, 2.5, 0.6, 16);
    assert!(fill < 26.0e6 && cleared < 70.0e6, "{fill} {cleared}");
}

/// Pixel shader invocations of the coverage pass per frame and the area of the coverage target
/// that is cleared.
#[test]
fn info_coverage_fill_per_frame() {
    for (label, scale, thickness, glow, count) in [
        ("defaults, 1920x1080, 100 %", 1.0, 2.5, 0.6, 1),
        ("defaults, 3840x2160, 200 %", 2.0, 2.5, 0.6, 1),
        ("thickness 10 (slider max), 200 %", 2.0, 10.0, 1.0, 1),
        ("thickness 20 (config max), 200 %", 2.0, 20.0, 1.0, 1),
        ("16 default widgets, 200 %", 2.0, 2.5, 0.6, 16),
    ] {
        let size = if scale > 1.0 { [3840.0, 2160.0] } else { [1920.0, 1080.0] };
        let (fill, cleared, capsules, glow_radius) = coverage_fill(size, scale, thickness, glow, count);
        println!(
            "{label}: {} capsules, glow radius {:.0} px, coverage pass {:.1} Mpx/frame ({:.0} Mpx/s at 30 fps), \
             clears {:.1} Mpx/frame",
            capsules,
            glow_radius,
            fill / 1e6,
            fill * 30.0 / 1e6,
            cleared / 1e6
        );
    }
}

/// Idle widgets that wait for audio poll at 15 Hz without drawing; animating ones draw every
/// tick at the layer rate; with nothing else to do a surface without widgets sleeps.
#[test]
fn ok_tick_plan_of_widget_surfaces() {
    let base = TickInputs {
        needs_frame: false,
        needs_background: false,
        animated: false,
        background_due: false,
        moved: false,
        moving: false,
        background_fps: 30,
        layer_fps: 30,
        can_move: false,
        overlay_animating: false,
        overlay_listening: false,
    };
    let idle = plan_tick(&TickInputs { overlay_listening: true, ..base });
    assert!(!idle.composite && !idle.background && idle.fps == IDLE_POLL_FPS);
    let drawing = plan_tick(&TickInputs { overlay_listening: true, overlay_animating: true, ..base });
    assert!(drawing.composite && !drawing.background && drawing.fps == 30);
    assert_eq!(plan_tick(&base).fps, tessera_fx::layers::STILL_FPS);
}

// ---------------------------------------------------------------------------------------------
// Audio: silence and beat detection on synthetic signals
// ---------------------------------------------------------------------------------------------

const RATE: u32 = 48_000;

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Feeds `samples` in 10 ms packets; returns the beat times.
fn beat_times(samples: &[f32]) -> Vec<f32> {
    beats_with_strength(samples).into_iter().map(|(t, _)| t).collect()
}

/// Feeds `samples` in 10 ms packets; returns the beat times and strengths.
fn beats_with_strength(samples: &[f32]) -> Vec<(f32, f32)> {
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

/// Of the beats after `from`: the share of the extra ones (matching no kick) that the trace
/// draws at the default sensitivity (strength at least 0.25), and the mean strength of kick and
/// extra beats.
fn drawn_extras(beats: &[(f32, f32)], kicks: &[f32], from: f32) -> (usize, usize, f32, f32) {
    let near = |b: f32| kicks.iter().any(|k| b >= *k && b <= *k + 0.08);
    let late: Vec<(f32, f32)> = beats.iter().copied().filter(|(t, _)| *t >= from).collect();
    let on: Vec<f32> = late.iter().filter(|(t, _)| near(*t)).map(|(_, s)| *s).collect();
    let off: Vec<f32> = late.iter().filter(|(t, _)| !near(*t)).map(|(_, s)| *s).collect();
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    (off.iter().filter(|s| **s >= 0.25).count(), off.len(), mean(&on), mean(&off))
}

fn seconds(s: f32) -> usize {
    (s * RATE as f32) as usize
}

/// A kick drum: a sine falling from 120 to 50 Hz with a fast decay.
fn kick(t: f32) -> f32 {
    if !(0.0..=0.4).contains(&t) {
        return 0.0;
    }
    let phase = 2.0 * std::f32::consts::PI * (50.0 * t + 70.0 * 0.03 * (1.0 - (-t / 0.03).exp()));
    phase.sin() * (-t / 0.12).exp()
}

/// A mix at 120 BPM for `secs`: kick on every beat, a sustained bass line, a pad chord and
/// hi-hats on the eighths, with the given levels (`compressed` raises the bass between kicks).
fn mix(secs: f32, kick_amp: f32, bass_amp: f32, hat_amp: f32, pad_amp: f32) -> (Vec<f32>, Vec<f32>) {
    mix_with_wash(secs, kick_amp, bass_amp, hat_amp, pad_amp, 0.0)
}

/// [`mix`] with a continuous high frequency wash (a cymbal or reverb floor) of amplitude `wash`.
fn mix_with_wash(
    secs: f32,
    kick_amp: f32,
    bass_amp: f32,
    hat_amp: f32,
    pad_amp: f32,
    wash: f32,
) -> (Vec<f32>, Vec<f32>) {
    let mut rng = Rng(0x9e37_79b9);
    let mut floor = Rng(0x0123_4567);
    let mut floor_prev = 0.0f32;
    let n = seconds(secs);
    let mut prev = 0.0f32;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let beat = (t / 0.5).floor();
        let in_beat = t - beat * 0.5;
        let eighth = t - (t / 0.25).floor() * 0.25;
        let bass_f = [55.0, 55.0, 65.4, 49.0][(beat as usize / 2) % 4];
        let bass =
            (2.0 * std::f32::consts::PI * bass_f * t).sin() + 0.4 * (4.0 * std::f32::consts::PI * bass_f * t).sin();
        let pad: f32 = [220.0, 277.2, 329.6, 440.0].iter().map(|f| (2.0 * std::f32::consts::PI * f * t).sin()).sum();
        let white = rng.next();
        let hat = (white - prev) * (-eighth / 0.03).exp();
        prev = white;
        let f = floor.next();
        let washed = wash * (f - floor_prev);
        floor_prev = f;
        out.push(kick_amp * kick(in_beat) + bass_amp * bass + hat_amp * hat + pad_amp * pad / 4.0 + washed);
    }
    let kicks = (0..(secs / 0.5) as usize).map(|k| k as f32 * 0.5).collect();
    (out, kicks)
}

/// Fraction of kicks with a beat within 80 ms after them, and the beats that match no kick.
fn score(beats: &[f32], kicks: &[f32], from: f32) -> (f32, usize) {
    let kicks: Vec<f32> = kicks.iter().copied().filter(|k| *k >= from).collect();
    let beats: Vec<f32> = beats.iter().copied().filter(|b| *b >= from).collect();
    let hit = kicks.iter().filter(|k| beats.iter().any(|b| *b >= **k && *b <= **k + 0.08)).count();
    let extra = beats.iter().filter(|b| !kicks.iter().any(|k| **b >= *k && **b <= *k + 0.08)).count();
    (hit as f32 / kicks.len().max(1) as f32, extra)
}

/// Speech-like audio: syllables of a voiced sound (120 Hz with harmonics shaped by changing
/// formants) of 120–260 ms with 40–160 ms pauses, about four per second, with short fricatives.
fn speech(secs: f32, amp: f32) -> Vec<f32> {
    let mut rng = Rng(0x2545_f491);
    let n = seconds(secs);
    let mut out = vec![0.0; n];
    let mut t = 0.1f32;
    while t < secs - 0.3 {
        let len = 0.12 + 0.14 * (rng.next() * 0.5 + 0.5);
        let f1 = 300.0 + 500.0 * (rng.next() * 0.5 + 0.5);
        let f2 = 900.0 + 1500.0 * (rng.next() * 0.5 + 0.5);
        let loud = 0.5 + 0.5 * (rng.next() * 0.5 + 0.5);
        let start = seconds(t);
        let end = seconds(t + len).min(n);
        for (j, v) in out[start..end].iter_mut().enumerate() {
            let tt = j as f32 / RATE as f32;
            let env = (tt / 0.02).min(1.0) * ((len - tt) / 0.04).clamp(0.0, 1.0);
            let f0 = 120.0 * (1.0 + 0.05 * (6.0 * tt).sin());
            let mut s = 0.0;
            for h in 1..30 {
                let f = f0 * h as f32;
                let w = (-((f - f1) / 150.0).powi(2)).exp() + 0.6 * (-((f - f2) / 250.0).powi(2)).exp() + 0.05;
                s += w * (2.0 * std::f32::consts::PI * f * tt).sin();
            }
            *v += amp * loud * env * s / 3.0;
        }
        // Now and then a fricative after the syllable.
        if rng.next() > 0.3 {
            let fs = end;
            let fe = (end + seconds(0.08)).min(n);
            let mut prev = 0.0;
            for v in &mut out[fs..fe] {
                let w = rng.next();
                *v += amp * 0.3 * (w - prev);
                prev = w;
            }
        }
        t += len + 0.04 + 0.12 * (rng.next() * 0.5 + 0.5);
    }
    out
}

/// Prints how the detector does on synthetic music, speech and noise (quoted in the report).
#[test]
fn info_beat_detection_on_synthetic_signals() {
    let cases: [(&str, f32, f32, f32, f32); 5] = [
        ("kick only", 0.8, 0.0, 0.0, 0.0),
        ("kick + bass + pad + hats (balanced)", 0.6, 0.15, 0.05, 0.05),
        ("loud hats (hats -14 dB to the kick)", 0.6, 0.15, 0.12, 0.05),
        ("dense mix (bass at -6 dB to the kick)", 0.5, 0.25, 0.06, 0.1),
        ("quiet kick (-12 dB to the bass)", 0.12, 0.3, 0.04, 0.1),
    ];
    for (label, k, b, h, p) in cases {
        let (samples, kicks) = mix(12.0, k, b, h, p);
        let with = beats_with_strength(&samples);
        let beats: Vec<f32> = with.iter().map(|(t, _)| *t).collect();
        let (hit, extra) = score(&beats, &kicks, 1.0);
        let (drawn, _, on, off) = drawn_extras(&with, &kicks, 1.0);
        println!(
            "{label}: {:.0} % of kicks found, {extra} extra beats in 11 s ({drawn} strong enough for a pulse at \
             sensitivity 0.5); mean strength kick {on:.2}, extra {off:.2}",
            hit * 100.0
        );
    }
    for (label, wash) in
        [("balanced + treble wash -12 dB to the hats", 0.0125), ("balanced + treble wash -6 dB to the hats", 0.025)]
    {
        let (samples, kicks) = mix_with_wash(12.0, 0.6, 0.15, 0.05, 0.05, wash);
        let with = beats_with_strength(&samples);
        let beats: Vec<f32> = with.iter().map(|(t, _)| *t).collect();
        let (hit, extra) = score(&beats, &kicks, 1.0);
        let (drawn, _, on, off) = drawn_extras(&with, &kicks, 1.0);
        println!(
            "{label}: {:.0} % of kicks found, {extra} extra beats in 11 s ({drawn} strong enough for a pulse); \
             mean strength kick {on:.2}, extra {off:.2}",
            hit * 100.0
        );
    }
    for amp in [0.05, 0.3] {
        let beats = beat_times(&speech(12.0, amp));
        let late = beats.iter().filter(|t| **t >= 1.0).count();
        println!("speech (amplitude {amp}): {late} beats in 11 s ({:.1} per second)", late as f32 / 11.0);
    }
    // Noise whose loudness swells slowly (wind, rain, a fan that changes speed): ±6 dB at 0.5 Hz.
    let mut rng = Rng(7);
    let swell: Vec<f32> = (0..seconds(12.0))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            0.2 * 2f32.powf((2.0 * std::f32::consts::PI * 0.5 * t).sin()) * rng.next()
        })
        .collect();
    let late = beat_times(&swell).iter().filter(|t| **t >= 1.0).count();
    println!("noise swelling by ±6 dB at 0.5 Hz: {late} beats in 11 s");
    // Noise with a fast tremolo (4 Hz, ±10 dB): like a rhythmic texture without attacks.
    let mut rng = Rng(11);
    let tremolo: Vec<f32> = (0..seconds(12.0))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            0.2 * 3.16f32.powf((2.0 * std::f32::consts::PI * 4.0 * t).sin()) * rng.next()
        })
        .collect();
    let late = beat_times(&tremolo).iter().filter(|t| **t >= 1.0).count();
    println!("noise with a 4 Hz tremolo of ±10 dB: {late} beats in 11 s");
}

/// Steady and slowly swelling noise are no beats (the project tests only steady white noise).
#[test]
fn ok_slow_swells_make_no_beats() {
    let mut rng = Rng(7);
    let swell: Vec<f32> = (0..seconds(12.0))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            0.2 * 2f32.powf((2.0 * std::f32::consts::PI * 0.5 * t).sin()) * rng.next()
        })
        .collect();
    let late = beat_times(&swell).iter().filter(|t| **t >= 1.0).count();
    assert!(late <= 1, "{late}");
}

/// A balanced mix: every kick is found.
#[test]
fn ok_kicks_in_a_balanced_mix_are_found() {
    let (samples, kicks) = mix(12.0, 0.6, 0.15, 0.05, 0.05);
    let (hit, _) = score(&beat_times(&samples), &kicks, 1.0);
    assert!(hit >= 0.95, "{hit}");
}

/// P9-N7: dry off-beat hi-hats made a second pulse per beat, and speech pulsed on nearly every
/// syllable (3.1–3.5 per second). Now the low bands must rise, and soon after a beat only a
/// clearly stronger onset counts: the mixes keep their kicks without extra beats, speech pulses
/// less.
#[test]
fn p9_n7_beats_need_the_bass() {
    for (k, b, h, p) in [(0.6, 0.15, 0.05, 0.05), (0.6, 0.15, 0.12, 0.05), (0.5, 0.25, 0.06, 0.1)] {
        let (samples, kicks) = mix(12.0, k, b, h, p);
        let (hit, extra) = score(&beat_times(&samples), &kicks, 1.0);
        assert!(hit >= 0.95 && extra == 0, "kick {k}, bass {b}, hats {h}: {hit} found, {extra} extra");
    }
    for amp in [0.05, 0.3] {
        let late = beat_times(&speech(12.0, amp)).iter().filter(|t| **t >= 1.0).count();
        assert!((late as f32) / 11.0 < 2.5, "speech at {amp}: {late} beats in 11 s");
    }
}

/// Silence after music: the momentary loudness is 0 within a few hops of digital silence, and
/// quiet hiss above the threshold is no silence.
#[test]
fn ok_silence_is_seen_at_once() {
    let (samples, _) = mix(2.0, 0.6, 0.15, 0.05, 0.05);
    let mut a = Analyzer::new(RATE);
    a.push(&samples);
    assert!(a.frame().raw_level > 0.5);
    a.push(&vec![0.0; seconds(0.05)]);
    assert!(a.frame().raw_level < 0.08, "{}", a.frame().raw_level);
    // Hiss at -50 dBFS RMS stays above the default threshold (about -55 dBFS).
    let mut rng = Rng(3);
    let hiss: Vec<f32> = (0..seconds(1.0)).map(|_| 0.0032 * 1.732 * rng.next()).collect();
    a.push(&hiss);
    assert!(a.frame().raw_level >= 0.08, "{}", a.frame().raw_level);
}

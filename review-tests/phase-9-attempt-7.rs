// Review tests, phase 9, attempt 7 (Nachtrag): `band`, `smoothing` and `[wallpaper]
// audio_device` of the audio trace.
//
// The band onsets are measured end to end: synthetic music runs through the real `Analyzer`
// (48 kHz, frames at the render rate) into the real `Trace`. A copy of `BandOnsets` (and of the
// beat rule of `band = "all"`) rebuilds the displacement of the product from `pulse()`; that the
// copy matches the product is checked in every run (`max_err`), so the pulse times taken from
// the copy are the product's.
//
// To run: include this file in a test target of `tessera-fx`, e.g. a temporary
// `crates/fx/tests/review_p9a7.rs` with `include!("../../../review-tests/phase-9-attempt-7.rs");`.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use tessera_config::trace::{AudioInput, PULSE_SECONDS, Trace, TraceSettings, pulse};
use tessera_config::widget::{TraceBand, TraceMode, WallpaperWidget};
use tessera_fx::audio::{Analyzer, pick_device};

const RATE: u32 = 48_000;
const SIZE: [f32; 2] = [1920.0, 1080.0];

// --- copy of `BandOnsets` (crates/config/src/trace.rs) ---------------------------------------
const ONSET_WINDOW: f64 = 0.1;
const ONSET_REFRACTORY: f64 = 0.18;
const ONSET_PEAK_WAIT: f64 = 0.06;
const ONSET_FULL_RISE: f32 = 0.6;
const ONSET_HISTORY: usize = 64;

#[derive(Default)]
struct Onsets {
    history: VecDeque<(f64, f32)>,
    rising: Option<(f64, f32)>,
    last: Option<f64>,
}

impl Onsets {
    fn push(&mut self, t: f64, level: f32, threshold: f32) -> Option<f32> {
        while self.history.front().is_some_and(|(s, _)| t - s > ONSET_WINDOW) || self.history.len() >= ONSET_HISTORY {
            self.history.pop_front();
        }
        let low = self.history.iter().map(|(_, l)| *l).fold(level, f32::min);
        self.history.push_back((t, level));
        let rise = level - low;
        if let Some((since, most)) = self.rising {
            if rise > most && t - since < ONSET_PEAK_WAIT {
                self.rising = Some((since, rise));
                return None;
            }
            self.rising = None;
            self.last = Some(t);
            return Some((most.max(rise) / ONSET_FULL_RISE).clamp(0.0, 1.0));
        }
        if rise >= threshold.max(1e-3) && self.last.is_none_or(|l| t - l >= ONSET_REFRACTORY) {
            self.rising = Some((t, rise));
        }
        None
    }
}

// --- synthetic music ---------------------------------------------------------------------------
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn kick(t: f32) -> f32 {
    if !(0.0..=0.9).contains(&t) {
        return 0.0;
    }
    let phase = TAU * (50.0 * t + 70.0 * 0.03 * (1.0 - (-t / 0.03).exp()));
    phase.sin() * (-t / 0.15).exp()
}

fn since_last(hits: &[f32], t: f32) -> f32 {
    let i = hits.partition_point(|h| *h <= t);
    if i == 0 { -1.0 } else { t - hits[i - 1] }
}

#[derive(Clone, Copy)]
struct Style {
    bpm: f32,
    gain: f32,
    held_bass: bool,
    snare: bool,
    /// Hi-hats per beat (0 = none, 2 = eighths, 4 = sixteenths).
    hats: u32,
    /// Amplitude of the hi-hats.
    hat: f32,
}

struct Song {
    samples: Vec<f32>,
    kicks: Vec<f32>,
    snares: Vec<f32>,
    hats: Vec<f32>,
    seconds: f32,
}

fn song(style: Style, seconds: f32) -> Song {
    let beat = 60.0 / style.bpm;
    let n = (seconds / beat) as usize;
    let kicks: Vec<f32> = (0..n).map(|i| 0.5 + i as f32 * beat).collect();
    let snares: Vec<f32> = if style.snare { kicks.iter().skip(1).step_by(2).copied().collect() } else { Vec::new() };
    let hats: Vec<f32> = if style.hats == 0 {
        Vec::new()
    } else {
        (0..n * style.hats as usize).map(|i| 0.5 + i as f32 * beat / style.hats as f32).collect()
    };
    let mut rng = Rng(0x1234_5678);
    let mut prev = 0.0f32;
    let samples = (0..(seconds * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let w = rng.next();
            let high = (w - prev) * 0.5;
            prev = w;
            let sk = since_last(&kicks, t);
            let ss = since_last(&snares, t);
            let sh = since_last(&hats, t);
            let mut s = 0.9 * kick(sk);
            if style.snare && (0.0..0.5).contains(&ss) {
                s += 0.3 * (TAU * 190.0 * ss).sin() * (-ss / 0.05).exp() + 0.3 * w * (-ss / 0.09).exp();
            }
            if (0.0..0.4).contains(&sh) {
                s += style.hat * high * (-sh / 0.04).exp();
            }
            if style.held_bass {
                s += 0.35 * ((TAU * 55.0 * t).sin() + 0.4 * (TAU * 110.0 * t).sin());
            }
            s * style.gain
        })
        .collect();
    Song { samples, kicks, snares, hats, seconds }
}

// --- the pipeline ------------------------------------------------------------------------------
struct Run {
    /// Pulse starts (the copy's, checked against the product).
    pulses: Vec<f64>,
    /// Largest difference between the rebuilt and the product's displacement (after 0.5 s).
    max_err: f32,
}

fn run(song: &Song, fps: f32, band: TraceBand, sensitivity: f32) -> Run {
    let widget = WallpaperWidget { band, sensitivity, jitter: 0.0, mode: TraceMode::Beat, ..WallpaperWidget::default() };
    let settings = TraceSettings::from_widget(&widget);
    let mut trace = Trace::new(settings);
    let mut analyzer = Analyzer::new(RATE);
    let dt = 1.0 / fps;
    let frames = (song.seconds * fps) as usize;
    let mut cursor = 0;
    // The copy's state.
    let mut onsets = Onsets::default();
    let mut pulses: Vec<(f64, f32)> = Vec::new();
    let mut starts = Vec::new();
    let (mut time, mut drive, mut gate) = (0.0f64, 0.0f32, 0.0f32);
    let mut last_beats: Option<u32> = None;
    let mut max_err = 0.0f32;
    let min_beat = 0.5 * (1.0 - sensitivity);
    let rise = 0.35 - 0.3 * sensitivity;
    let height = |strength: f32| ((0.3 + 0.7 * strength.clamp(0.0, 1.0)) * (0.5 + sensitivity)).min(1.0);
    for frame in 0..frames {
        let end = (((frame + 1) as f64 * f64::from(RATE) / f64::from(fps)).round() as usize).min(song.samples.len());
        analyzer.push(&song.samples[cursor..end]);
        cursor = end;
        let f = analyzer.frame();
        let input = AudioInput {
            level: f.level,
            bass: f.bass,
            mid: f.mid,
            treble: f.treble,
            raw_level: f.raw_level,
            beats: f.beats,
            beat: f.beat,
        };
        trace.step(dt, &input, SIZE);

        // The copy (one sub-step per frame: dt <= 50 ms).
        let t0 = time;
        let t1 = t0 + f64::from(dt) * f64::from(1u32) / f64::from(1u32);
        let step = ((t1 - t0) as f32).max(0.0);
        let drive1 = input.band_level(band).clamp(0.0, 1.0);
        let d = drive + (drive1 - drive) * 1.0;
        let loud = input.raw_level > 0.0 && input.raw_level >= settings.silence_threshold;
        let new_beat = last_beats.is_some_and(|b| b != input.beats);
        last_beats = Some(input.beats);
        let (beat, strength) = if band == TraceBand::All {
            (new_beat && input.beat >= min_beat, input.beat)
        } else {
            onsets.push(t1, d, rise).map_or((false, 0.0), |s| (true, s))
        };
        if loud && beat {
            if pulses.len() >= 8 {
                pulses.remove(0);
            }
            pulses.push((t0, height(strength)));
            starts.push(t0);
        }
        pulses.retain(|(s, _)| t0 - s < f64::from(PULSE_SECONDS));
        let tau = if loud { 0.03 } else { 0.12 };
        gate += (f32::from(u8::from(loud)) - gate) * (1.0 - (-step / tau).exp());
        time = t1;
        drive = d;
        let sum: f32 = pulses.iter().map(|(s, h)| h * pulse(((t1 - s) as f32) / PULSE_SECONDS)).sum();
        let rebuilt = (sum * gate).clamp(-1.0, 1.0);
        if t1 > 0.5 {
            max_err = max_err.max((rebuilt - trace.displacement()).abs());
        }
    }
    Run { pulses: starts, max_err }
}

#[derive(Debug, Clone, Copy)]
struct Score {
    found: f32,
    extra: f32,
    latency_ms: f32,
}

/// Hits from 1 s on: found (a pulse 0–150 ms after the hit), extra pulses per 10 s (not near any
/// of `hits`), mean latency of the found ones.
fn score(pulses: &[f64], hits: &[f32], seconds: f32) -> Score {
    let near = |h: f32, p: f64| p >= f64::from(h) - 0.02 && p <= f64::from(h) + 0.15;
    let counted: Vec<f32> = hits.iter().copied().filter(|h| *h >= 1.0 && *h < seconds - 0.3).collect();
    let mut lat = Vec::new();
    for h in &counted {
        if let Some(p) = pulses.iter().find(|p| near(*h, **p)) {
            lat.push((*p - f64::from(*h)) as f32 * 1000.0);
        }
    }
    let late: Vec<f64> = pulses.iter().copied().filter(|p| *p >= 1.0 && *p < f64::from(seconds) - 0.3).collect();
    let extra = late.iter().filter(|p| !hits.iter().any(|h| near(*h, **p))).count();
    Score {
        found: lat.len() as f32 / counted.len().max(1) as f32,
        extra: extra as f32 * 10.0 / (seconds - 1.3),
        latency_ms: lat.iter().sum::<f32>() / lat.len().max(1) as f32,
    }
}

const PLAIN: Style = Style { bpm: 120.0, gain: 0.5, held_bass: false, snare: true, hats: 2, hat: 0.35 };

/// The copy matches the product in every band and at several frame rates, so the measurements
/// below are the product's pulses. With the default `band = "all"` the rebuild uses the old rule
/// (a new beat of the analysis with strength >= 0.5 × (1 − sensitivity)): the default path is
/// unchanged.
#[test]
fn p9a7_the_copy_matches_the_product() {
    let s = song(PLAIN, 6.0);
    for band in TraceBand::ALL {
        for fps in [30.0, 60.0, 144.0] {
            let r = run(&s, fps, band, 0.5);
            assert!(r.max_err < 1e-4, "{band:?} {fps}: {}", r.max_err);
            assert!(!r.pulses.is_empty(), "{band:?} {fps}: pulses");
        }
    }
}

/// End to end through the analyzer: `band = "bass"` pulses on the kicks, `"treble"` on the
/// hi-hats, `"mid"` on the snares, at every frame rate, also in quiet music (-20 dB). Prints the
/// measurement table.
#[test]
fn p9a7_bands_pulse_on_their_instruments() {
    let quiet = Style { gain: 0.05, ..PLAIN };
    let held = Style { held_bass: true, ..PLAIN };
    let sixteenths = Style { hats: 4, ..PLAIN };
    let kick_only = Style { snare: false, hats: 0, ..PLAIN };
    let seconds = 12.0;
    println!("case                     band    fps  found  extra/10s  latency");
    let mut table = Vec::new();
    for (name, style) in
        [("plain 120", PLAIN), ("quiet -20 dB", quiet), ("held bass", held), ("16th hats", sixteenths), ("kick only", kick_only)]
    {
        let s = song(style, seconds);
        for (band, hits) in [
            (TraceBand::All, &s.kicks),
            (TraceBand::Bass, &s.kicks),
            (TraceBand::Mid, &s.snares),
            (TraceBand::Treble, &s.hats),
        ] {
            for fps in [30.0, 60.0, 144.0] {
                let r = run(&s, fps, band, 0.5);
                let sc = score(&r.pulses, hits, seconds);
                println!(
                    "{name:<24} {:<7} {fps:>3.0}  {:>4.0} %  {:>8.1}  {:>5.0} ms",
                    band.as_str(),
                    sc.found * 100.0,
                    sc.extra,
                    sc.latency_ms
                );
                table.push((name, band, fps, sc));
            }
        }
    }
    let get = |name: &str, band: TraceBand, fps: f32| {
        table.iter().find(|(n, b, f, _)| *n == name && *b == band && *f == fps).map(|x| x.3)
    };
    for fps in [30.0, 60.0, 144.0] {
        for name in ["plain 120", "quiet -20 dB"] {
            let bass = get(name, TraceBand::Bass, fps).unwrap();
            assert!(bass.found >= 0.9 && bass.extra <= 1.0, "{name} bass {fps}: {bass:?}");
        }
        let kick_only_treble = get("kick only", TraceBand::Treble, fps).unwrap();
        assert!(kick_only_treble.extra <= 1.0, "kicks do not pulse the treble: {kick_only_treble:?}");
    }
}

/// `pick_device`: case folding beyond ASCII, inner spaces count, a part of the id is no match.
#[test]
fn p9a7_pick_device_edges() {
    let list: Vec<(String, String)> = [
        ("{0.0.0.00000000}.{aaaa}", "Kopfhörer (Realtek)"),
        ("{0.0.0.00000000}.{bbbb}", "Lautsprecher"),
    ]
    .iter()
    .map(|(i, n)| ((*i).to_owned(), (*n).to_owned()))
    .collect();
    assert_eq!(pick_device("KOPFHÖRER", &list), Some(0));
    assert_eq!(pick_device("kopfhörer(realtek)", &list), None, "inner spaces count");
    assert_eq!(pick_device("{aaaa}", &list), None, "a part of an id does not match");
    assert_eq!(pick_device("\tlautsprecher\n", &list), Some(1));
}

/// Measurement (prints only): what sensitivity and louder hi-hats do for the two weak cases,
/// `"bass"` over a held bass and `"treble"` on eighth hi-hats.
#[test]
fn p9a7_info_weak_cases() {
    let seconds = 12.0;
    println!("case                       sens  found  extra/10s");
    for (name, style, band) in [
        ("held bass, bass", Style { held_bass: true, ..PLAIN }, TraceBand::Bass),
        ("8th hats, treble", PLAIN, TraceBand::Treble),
        ("8th hats x2, treble", Style { hat: 0.7, ..PLAIN }, TraceBand::Treble),
        ("8th hats x4, treble", Style { hat: 1.4, ..PLAIN }, TraceBand::Treble),
        ("16th hats x4, treble", Style { hat: 1.4, hats: 4, ..PLAIN }, TraceBand::Treble),
        ("quiet, mid", Style { gain: 0.05, ..PLAIN }, TraceBand::Mid),
    ] {
        let s = song(style, seconds);
        let hits = match band {
            TraceBand::Bass => &s.kicks,
            TraceBand::Mid => &s.snares,
            _ => &s.hats,
        };
        for sens in [0.5, 0.8, 1.0] {
            let r = run(&s, 60.0, band, sens);
            let sc = score(&r.pulses, hits, seconds);
            println!("{name:<26} {sens:.1}  {:>4.0} %  {:>8.1}", sc.found * 100.0, sc.extra);
        }
    }
}

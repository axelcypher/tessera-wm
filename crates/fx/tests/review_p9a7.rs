//! Review tests of phase 9, attempt 7 (taken over from `review-tests/phase-9-attempt-7.rs`
//! and extended): `band` of the audio trace end to end. Synthetic music runs through the real
//! [`Analyzer`] (48 kHz, frames at the render rate) into the real [`Trace`]; the pulses are read
//! from [`Trace::pulse_count`]. With `band = "all"` a rebuild with the old beat rule checks that
//! the default path is unchanged. Hit rates are asserted for kicks (also under a held bass),
//! snares (also in quiet music), eighth and sixteenth hi-hats, and false beats on steady sounds.

use std::f32::consts::TAU;

use tessera_config::trace::{AudioInput, PULSE_SECONDS, Trace, TraceSettings, pulse};
use tessera_config::widget::{TraceBand, TraceMode, WallpaperWidget};
use tessera_fx::audio::{Analyzer, pick_device};

const RATE: u32 = 48_000;
const SIZE: [f32; 2] = [1920.0, 1080.0];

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
    kick: bool,
    held_bass: bool,
    snare: bool,
    /// Hi-hats per beat (0 = none, 2 = eighths, 4 = sixteenths).
    hats: u32,
    /// Amplitude of the hi-hats.
    hat: f32,
    /// Amplitude of steady white noise.
    noise: f32,
    /// Amplitude of a steady chord (A minor over a low A).
    chord: f32,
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
    let beats: Vec<f32> = (0..n).map(|i| 0.5 + i as f32 * beat).collect();
    let kicks: Vec<f32> = if style.kick { beats.clone() } else { Vec::new() };
    let snares: Vec<f32> = if style.snare { beats.iter().skip(1).step_by(2).copied().collect() } else { Vec::new() };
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
            if (0.0..0.5).contains(&ss) {
                s += 0.3 * (TAU * 190.0 * ss).sin() * (-ss / 0.05).exp() + 0.3 * w * (-ss / 0.09).exp();
            }
            if (0.0..0.4).contains(&sh) {
                s += style.hat * high * (-sh / 0.04).exp();
            }
            if style.held_bass {
                s += 0.35 * ((TAU * 55.0 * t).sin() + 0.4 * (TAU * 110.0 * t).sin());
            }
            if style.chord > 0.0 {
                s += style.chord * [110.0, 220.0, 261.6, 329.6, 440.0].iter().map(|f| (TAU * f * t).sin()).sum::<f32>();
            }
            s += style.noise * w;
            s * style.gain
        })
        .collect();
    Song { samples, kicks, snares, hats, seconds }
}

const PLAIN: Style = Style {
    bpm: 120.0,
    gain: 0.5,
    kick: true,
    held_bass: false,
    snare: true,
    hats: 2,
    hat: 0.35,
    noise: 0.0,
    chord: 0.0,
};
const SILENT: Style = Style { kick: false, snare: false, hats: 0, ..PLAIN };

// --- the pipeline ------------------------------------------------------------------------------

struct Run {
    /// Pulse starts.
    pulses: Vec<f64>,
    /// With `band = "all"`: the largest difference between the product and a rebuild with the
    /// beat rule from before `band` (after 0.5 s).
    max_err: f32,
}

fn run(song: &Song, fps: f32, band: TraceBand, sensitivity: f32) -> Run {
    let widget =
        WallpaperWidget { band, sensitivity, jitter: 0.0, mode: TraceMode::Beat, ..WallpaperWidget::default() };
    let settings = TraceSettings::from_widget(&widget);
    let mut trace = Trace::new(settings);
    let mut analyzer = Analyzer::new(RATE);
    let dt = 1.0 / fps;
    let frames = (song.seconds * fps) as usize;
    let mut cursor = 0;
    let mut starts = Vec::new();
    // The rebuild of the old rule (one sub-step per frame: dt <= 50 ms).
    let mut pulses: Vec<(f64, f32)> = Vec::new();
    let (mut time, mut gate) = (0.0f64, 0.0f32);
    let mut last_beats: Option<u32> = None;
    let mut max_err = 0.0f32;
    let min_beat = 0.5 * (1.0 - sensitivity);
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
            band_beats: f.band_beats,
            band_beat: f.band_beat,
        };
        let before = trace.pulse_count();
        let t0 = trace.time();
        trace.step(dt, &input, SIZE);
        if trace.pulse_count() > before {
            starts.push(t0);
        }

        let t1 = time + f64::from(dt);
        let loud = input.raw_level > 0.0 && input.raw_level >= settings.silence_threshold;
        let new_beat = last_beats.is_some_and(|b| b != input.beats);
        last_beats = Some(input.beats);
        if loud && new_beat && input.beat >= min_beat {
            if pulses.len() >= 8 {
                pulses.remove(0);
            }
            pulses.push((time, height(input.beat)));
        }
        pulses.retain(|(s, _)| time - s < f64::from(PULSE_SECONDS));
        let tau = if loud { 0.03 } else { 0.12 };
        gate += (f32::from(u8::from(loud)) - gate) * (1.0 - (-dt / tau).exp());
        time = t1;
        let sum: f32 = pulses.iter().map(|(s, h)| h * pulse(((t1 - s) as f32) / PULSE_SECONDS)).sum();
        let rebuilt = (sum * gate).clamp(-1.0, 1.0);
        if band == TraceBand::All && t1 > 0.5 {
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

/// Hits from 1 s on: found (a pulse from 20 ms before to 150 ms after one of `hits`), extra
/// pulses per 10 s (not near any of `hits` or `allowed`), mean latency of the found ones.
fn score(pulses: &[f64], hits: &[f32], allowed: &[f32], seconds: f32) -> Score {
    let near = |h: f32, p: f64| p >= f64::from(h) - 0.02 && p <= f64::from(h) + 0.15;
    let counted: Vec<f32> = hits.iter().copied().filter(|h| *h >= 1.0 && *h < seconds - 0.3).collect();
    let mut lat = Vec::new();
    for h in &counted {
        if let Some(p) = pulses.iter().find(|p| near(*h, **p)) {
            lat.push((*p - f64::from(*h)) as f32 * 1000.0);
        }
    }
    let late: Vec<f64> = pulses.iter().copied().filter(|p| *p >= 1.0 && *p < f64::from(seconds) - 0.3).collect();
    let extra = late.iter().filter(|p| !hits.iter().chain(allowed).any(|h| near(*h, **p))).count();
    Score {
        found: lat.len() as f32 / counted.len().max(1) as f32,
        extra: extra as f32 * 10.0 / (seconds - 1.3),
        latency_ms: lat.iter().sum::<f32>() / lat.len().max(1) as f32,
    }
}

/// The instruments of a band: kicks in the bass, snares in the mids, hi-hats in the treble.
fn targets(s: &Song, band: TraceBand) -> &[f32] {
    match band {
        TraceBand::All | TraceBand::Bass => &s.kicks,
        TraceBand::Mid => &s.snares,
        TraceBand::Treble => &s.hats,
    }
}

/// The other instruments whose onsets may make a band pulse: the snare (it comes with a kick
/// here) has a body in the bass and noise in the treble; in the mids every instrument has a
/// part (the click of the kick, the hi-hats are broadband noise).
fn allowed(s: &Song, band: TraceBand) -> Vec<f32> {
    match band {
        TraceBand::All | TraceBand::Bass | TraceBand::Treble => s.snares.clone(),
        TraceBand::Mid => s.kicks.iter().chain(&s.hats).copied().collect(),
    }
}

/// The music cases with the bands they are checked in.
fn cases() -> Vec<(&'static str, Style)> {
    vec![
        ("plain 120", PLAIN),
        ("quiet -20 dB", Style { gain: 0.05, ..PLAIN }),
        ("held bass", Style { held_bass: true, ..PLAIN }),
        ("16th hats", Style { hats: 4, ..PLAIN }),
        ("kick only", Style { snare: false, hats: 0, ..PLAIN }),
        ("over noise", Style { noise: 0.05, ..PLAIN }),
        ("90 bpm", Style { bpm: 90.0, ..PLAIN }),
        ("150 bpm 16th", Style { bpm: 150.0, hats: 4, ..PLAIN }),
    ]
}

/// With the default `band = "all"` the trace pulses exactly as before `band` existed (a rebuild
/// with the old rule), at several frame rates; every band pulses on the plain track.
#[test]
fn p9a7_the_default_path_is_unchanged() {
    let s = song(PLAIN, 6.0);
    for fps in [30.0, 60.0, 144.0] {
        let r = run(&s, fps, TraceBand::All, 0.5);
        assert!(r.max_err < 1e-4, "{fps}: {}", r.max_err);
        for band in TraceBand::ALL {
            assert!(!run(&s, fps, band, 0.5).pulses.is_empty(), "{band:?} {fps}: pulses");
        }
    }
}

/// End to end through the analyzer at the default sensitivity: `"bass"` pulses on the kicks
/// (also under a held bass), `"mid"` on the snares (also 20 dB quieter), `"treble"` on eighth
/// and sixteenth hi-hats, at every frame rate, with hardly any pulse between. Prints the table.
#[test]
fn p9a7_bands_pulse_on_their_instruments() {
    let seconds = 12.0;
    println!("case             band    fps  found  extra/10s  latency");
    let mut table = Vec::new();
    for (name, style) in cases() {
        let s = song(style, seconds);
        for band in TraceBand::ALL {
            for fps in [30.0, 60.0, 144.0] {
                let r = run(&s, fps, band, 0.5);
                let sc = score(&r.pulses, targets(&s, band), &allowed(&s, band), seconds);
                println!(
                    "{name:<16} {:<7} {fps:>3.0}  {:>4.0} %  {:>8.1}  {:>5.0} ms",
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
        for (name, band) in [
            ("plain 120", TraceBand::Bass),
            ("quiet -20 dB", TraceBand::Bass),
            ("held bass", TraceBand::Bass),
            ("16th hats", TraceBand::Bass),
            ("kick only", TraceBand::Bass),
            ("over noise", TraceBand::Bass),
            ("90 bpm", TraceBand::Bass),
            ("plain 120", TraceBand::Mid),
            ("quiet -20 dB", TraceBand::Mid),
            ("held bass", TraceBand::Mid),
            ("90 bpm", TraceBand::Mid),
            ("plain 120", TraceBand::Treble),
            ("quiet -20 dB", TraceBand::Treble),
            ("held bass", TraceBand::Treble),
            ("16th hats", TraceBand::Treble),
            ("90 bpm", TraceBand::Treble),
        ] {
            let sc = get(name, band, fps).unwrap();
            assert!(sc.found >= 0.8 && sc.extra <= 1.0, "{name} {band:?} {fps}: {sc:?}");
        }
        let kick_only_treble = get("kick only", TraceBand::Treble, fps).unwrap();
        assert!(kick_only_treble.extra <= 1.0, "kicks do not pulse the treble: {kick_only_treble:?}");
    }
}

/// Steady sounds make (almost) no pulses in any band, at the default and at the highest
/// sensitivity: white noise, loud and quiet, a held bass note, a chord, silence.
#[test]
fn p9a7_steady_sounds_make_no_beats() {
    let seconds = 12.0;
    for (name, style) in [
        ("noise", Style { noise: 0.3, ..SILENT }),
        ("quiet noise", Style { noise: 0.3, gain: 0.05, ..SILENT }),
        ("loud noise", Style { noise: 1.5, ..SILENT }),
        ("held bass", Style { held_bass: true, ..SILENT }),
        ("chord", Style { chord: 0.1, ..SILENT }),
        ("chord over noise", Style { chord: 0.1, noise: 0.05, ..SILENT }),
    ] {
        let s = song(style, seconds);
        for band in TraceBand::ALL {
            for sensitivity in [0.5, 1.0] {
                let r = run(&s, 60.0, band, sensitivity);
                let sc = score(&r.pulses, &[], &[], seconds);
                println!("{name:<18} {:<7} {sensitivity:.1}  extra/10s {:.1}", band.as_str(), sc.extra);
                assert!(sc.extra <= 1.0, "{name} {band:?} {sensitivity}: {sc:?}");
            }
        }
    }
}

/// `pick_device`: case folding beyond ASCII, inner spaces count, a part of the id is no match.
#[test]
fn p9a7_pick_device_edges() {
    let list: Vec<(String, String)> =
        [("{0.0.0.00000000}.{aaaa}", "Kopfhörer (Realtek)"), ("{0.0.0.00000000}.{bbbb}", "Lautsprecher")]
            .iter()
            .map(|(i, n)| ((*i).to_owned(), (*n).to_owned()))
            .collect();
    assert_eq!(pick_device("KOPFHÖRER", &list), Some(0));
    assert_eq!(pick_device("kopfhörer(realtek)", &list), None, "inner spaces count");
    assert_eq!(pick_device("{aaaa}", &list), None, "a part of an id does not match");
    assert_eq!(pick_device("\tlautsprecher\n", &list), Some(1));
}

/// Measurement (prints only): what the sensitivity does in the weaker cases.
#[test]
fn p9a7_info_sensitivity() {
    let seconds = 12.0;
    println!("case                       sens  found  extra/10s");
    for (name, style, band) in [
        ("held bass, bass", Style { held_bass: true, ..PLAIN }, TraceBand::Bass),
        ("8th hats, treble", PLAIN, TraceBand::Treble),
        ("16th hats, treble", Style { hats: 4, ..PLAIN }, TraceBand::Treble),
        ("quiet, mid", Style { gain: 0.05, ..PLAIN }, TraceBand::Mid),
        ("quiet, treble", Style { gain: 0.05, ..PLAIN }, TraceBand::Treble),
    ] {
        let s = song(style, seconds);
        for sens in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let r = run(&s, 60.0, band, sens);
            let sc = score(&r.pulses, targets(&s, band), &allowed(&s, band), seconds);
            println!("{name:<26} {sens:.1}  {:>4.0} %  {:>8.1}", sc.found * 100.0, sc.extra);
        }
    }
    // How often the mids pulse on a kick without a snare (its click) and on a hi-hat alone.
    let s = song(PLAIN, seconds);
    let kicks: Vec<f32> = s.kicks.iter().copied().filter(|k| !s.snares.contains(k)).collect();
    let hats: Vec<f32> = s.hats.iter().copied().filter(|h| !s.kicks.contains(h)).collect();
    for sens in [0.0, 0.3, 0.5, 0.8, 1.0] {
        let r = run(&s, 60.0, TraceBand::Mid, sens);
        let on_kicks = score(&r.pulses, &kicks, &[], seconds).found;
        let on_hats = score(&r.pulses, &hats, &[], seconds).found;
        println!(
            "mid on kicks alone {sens:.1}  {:>4.0} %, on hi-hats alone {:>4.0} %",
            on_kicks * 100.0,
            on_hats * 100.0
        );
    }
}

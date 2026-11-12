//! Review tests of phase 9, attempt 8 (taken over from `review-tests/phase-9-attempt-8.rs`):
//! `band` of the audio trace with a humanized kit (a kick with a pitch drop and varying
//! velocity, timing jitter of ±10 ms, a snare with a 180 Hz body, bright hi-hats, an off-beat
//! plucked bass line, open hi-hats, a pad) through the real analyzer into the real trace, and
//! probes for false beats: tones with vibrato at band edges, a gliding bass, a crescendo, pink
//! noise.

use std::f32::consts::TAU;

use tessera_config::trace::{AudioInput, Trace, TraceSettings};
use tessera_config::widget::{TraceBand, TraceMode, WallpaperWidget};
use tessera_fx::audio::{Analyzer, AudioFrame};

const RATE: u32 = 48_000;
const SIZE: [f32; 2] = [1920.0, 1080.0];

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    fn unit(&mut self) -> f32 {
        0.5 + 0.5 * self.next()
    }
}

#[derive(Clone, Copy)]
struct Kit {
    bpm: f32,
    gain: f32,
    kick: bool,
    snare: bool,
    /// Hi-hats per beat (closed); 0 = none.
    hats: u32,
    /// Open hi-hats on the off beats instead of closed ones.
    open: bool,
    /// A snare with white noise (full mids) instead of the bright one.
    white_snare: bool,
    /// An off-beat plucked bass line.
    bass_line: bool,
    /// Amplitude of a pad (a minor chord, changing every bar, 40 ms attack).
    pad: f32,
}

const KIT: Kit = Kit {
    bpm: 128.0,
    gain: 0.5,
    kick: true,
    snare: true,
    hats: 2,
    open: false,
    white_snare: false,
    bass_line: false,
    pad: 0.0,
};

struct Song {
    samples: Vec<f32>,
    kicks: Vec<f32>,
    snares: Vec<f32>,
    hats: Vec<f32>,
    bass: Vec<f32>,
    seconds: f32,
}

/// Hits as (time, velocity), with timing jitter of ±10 ms and velocities `lo..=1`.
fn hits(rng: &mut Rng, times: impl Iterator<Item = f32>, lo: f32) -> Vec<(f32, f32)> {
    times.map(|t| (t + 0.01 * rng.next(), lo + (1.0 - lo) * rng.unit())).collect()
}

fn last(hits: &[(f32, f32)], t: f32) -> Option<(f32, f32)> {
    let i = hits.partition_point(|h| h.0 <= t);
    (i > 0).then(|| (t - hits[i - 1].0, hits[i - 1].1))
}

fn song(k: Kit, seconds: f32) -> Song {
    let beat = 60.0 / k.bpm;
    let n = (seconds / beat) as usize;
    let mut rng = Rng(0x9e37_79b9);
    let grid =
        |every: f32, offset: f32| (0..).map(move |i| 0.5 + offset + i as f32 * every).take_while(move |t| *t < seconds);
    let kicks = if k.kick { hits(&mut rng, grid(beat, 0.0), 0.6) } else { Vec::new() };
    let snares = if k.snare { hits(&mut rng, grid(2.0 * beat, beat), 0.7) } else { Vec::new() };
    let hats = if k.open {
        hits(&mut rng, grid(beat, beat / 2.0), 0.5)
    } else if k.hats > 0 {
        hits(&mut rng, grid(beat / k.hats as f32, 0.0), 0.5)
    } else {
        Vec::new()
    };
    let bass = if k.bass_line { hits(&mut rng, grid(beat, beat / 2.0), 0.8) } else { Vec::new() };
    let notes = [55.0f32, 65.41, 73.42, 82.41];
    let chords = [[220.0f32, 261.6, 329.6], [174.6, 220.0, 261.6], [196.0, 246.9, 293.7], [164.8, 207.7, 246.9]];
    let (mut w1, mut w2) = (0.0f32, 0.0f32);
    let mut noise = Rng(0x2545_f491);
    let mut bass_phase = 0.0f32;
    let samples = (0..(seconds * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let w = noise.next();
            let bright = (w - 2.0 * w1 + w2) * 0.25;
            let mid_noise = (w - w1) * 0.5;
            (w2, w1) = (w1, w);
            let mut s = 0.0;
            if let Some((d, v)) = last(&kicks, t)
                && d < 0.8
            {
                let phase = TAU * (55.0 * d + 95.0 * 0.025 * (1.0 - (-d / 0.025).exp()));
                s += 0.9 * v * phase.sin() * (-d / 0.2).exp();
            }
            if let Some((d, v)) = last(&snares, t)
                && d < 0.5
            {
                s += v
                    * (0.3 * (TAU * 180.0 * d).sin() * (-d / 0.06).exp()
                        + 0.35 * (if k.white_snare { w } else { mid_noise }) * (-d / 0.12).exp());
            }
            if let Some((d, v)) = last(&hats, t) {
                let decay = if k.open { 0.25 } else { 0.03 };
                if d < 6.0 * decay {
                    s += 0.4 * v * bright * (-d / decay).exp();
                }
            }
            if let Some((d, v)) = last(&bass, t)
                && d < 1.0
            {
                let idx = bass.partition_point(|h| h.0 <= t) - 1;
                bass_phase += TAU * notes[idx % 4] / RATE as f32;
                s += 0.4 * v * (bass_phase.sin() + 0.3 * (2.0 * bass_phase).sin()) * (-d / 0.25).exp();
            }
            if k.pad > 0.0 {
                let bar = ((t / (4.0 * beat)) as usize) % 4;
                let in_bar = t % (4.0 * beat);
                let env = (in_bar / 0.04).min(1.0);
                s += k.pad * env * chords[bar].iter().map(|f| (TAU * f * t).sin()).sum::<f32>();
            }
            s * k.gain
        })
        .collect();
    let _ = n;
    let t = |h: &[(f32, f32)]| h.iter().map(|x| x.0).collect::<Vec<f32>>();
    Song { kicks: t(&kicks), snares: t(&snares), hats: t(&hats), bass: t(&bass), samples, seconds }
}

fn input(f: &AudioFrame) -> AudioInput {
    AudioInput {
        level: f.level,
        bass: f.bass,
        mid: f.mid,
        treble: f.treble,
        raw_level: f.raw_level,
        beats: f.beats,
        beat: f.beat,
        band_beats: f.band_beats,
        band_beat: f.band_beat,
    }
}

/// Runs `samples` through the analyzer into a trace of `widget` at `fps`; returns the pulse
/// starts and the displacement of every frame.
fn run(samples: &[f32], seconds: f32, fps: f32, widget: &WallpaperWidget, strip: bool) -> (Vec<f64>, Vec<f32>) {
    let mut trace = Trace::new(TraceSettings::from_widget(widget));
    let mut analyzer = Analyzer::new(RATE);
    let mut cursor = 0;
    let (mut starts, mut shown) = (Vec::new(), Vec::new());
    for frame in 0..(seconds * fps) as usize {
        let end = (((frame + 1) as f64 * f64::from(RATE) / f64::from(fps)).round() as usize).min(samples.len());
        analyzer.push(&samples[cursor..end]);
        cursor = end;
        let mut i = input(&analyzer.frame());
        if strip {
            // What the trace got before `band` existed: no band levels, no band onsets.
            i = AudioInput {
                level: i.level,
                raw_level: i.raw_level,
                beats: i.beats,
                beat: i.beat,
                ..AudioInput::default()
            };
        }
        let (before, t0) = (trace.pulse_count(), trace.time());
        trace.step(1.0 / fps, &i, SIZE);
        if trace.pulse_count() > before {
            starts.push(t0);
        }
        shown.push(trace.displacement());
    }
    (starts, shown)
}

/// Share of `targets` (from 1 s on) with a pulse from 20 ms before to 150 ms after, and pulses
/// per 10 s near none of `targets` and `allowed`.
fn score(pulses: &[f64], targets: &[f32], allowed: &[f32], seconds: f32) -> (f32, f32) {
    let near = |h: f32, p: f64| p >= f64::from(h) - 0.02 && p <= f64::from(h) + 0.15;
    let counted: Vec<f32> = targets.iter().copied().filter(|h| *h >= 1.0 && *h < seconds - 0.3).collect();
    let found = counted.iter().filter(|h| pulses.iter().any(|p| near(**h, *p))).count();
    let late: Vec<f64> = pulses.iter().copied().filter(|p| *p >= 1.0 && *p < f64::from(seconds) - 0.3).collect();
    let extra = late.iter().filter(|p| !targets.iter().chain(allowed).any(|h| near(*h, **p))).count();
    (found as f32 / counted.len().max(1) as f32, extra as f32 * 10.0 / (seconds - 1.3))
}

fn widget(band: TraceBand, sensitivity: f32) -> WallpaperWidget {
    WallpaperWidget { band, sensitivity, jitter: 0.0, mode: TraceMode::Beat, ..WallpaperWidget::default() }
}

/// The default widget (`band = "all"`, `smoothing = 0`) draws bit for bit the same with and
/// without the new band fields of the input, in beat and level mode, at 30/60/144 fps.
#[test]
fn p9a8_defaults_ignore_the_band_fields() {
    let s = song(Kit { bass_line: true, pad: 0.05, ..KIT }, 6.0);
    for fps in [30.0, 60.0, 144.0] {
        for mode in [TraceMode::Beat, TraceMode::Level] {
            let w = WallpaperWidget { mode, ..WallpaperWidget::default() };
            assert_eq!(w.band, TraceBand::All);
            assert_eq!(w.smoothing, 0.0);
            let (pa, da) = run(&s.samples, s.seconds, fps, &w, false);
            let (pb, db) = run(&s.samples, s.seconds, fps, &w, true);
            assert_eq!(pa, pb, "{fps} {mode:?}");
            assert!(da.iter().zip(&db).all(|(a, b)| a.to_bits() == b.to_bits()), "{fps} {mode:?}");
        }
    }
}

/// Hit rates of a humanized kit through the analyzer (prints the table). Asserts the floors that
/// the documentation implies at the default sensitivity, and few pulses between the hits.
#[test]
fn p9a8_humanized_kit_hit_rates() {
    let seconds = 12.0;
    let cases: Vec<(&str, Kit)> = vec![
        ("kit 128", KIT),
        ("kit + pad", Kit { pad: 0.04, ..KIT }),
        ("kit -26 dB", Kit { gain: 0.025, ..KIT }),
        ("off-beat bass", Kit { bass_line: true, ..KIT }),
        ("open hats", Kit { open: true, ..KIT }),
        ("16th 120", Kit { bpm: 120.0, hats: 4, ..KIT }),
        ("16th 150", Kit { bpm: 150.0, hats: 4, ..KIT }),
        ("kick + hats", Kit { snare: false, ..KIT }),
    ];
    println!("case            band    fps  sens  found  extra/10s");
    let mut fails = Vec::new();
    for (name, k) in cases {
        let s = song(k, seconds);
        let bass_hits: Vec<f32> = s.kicks.iter().chain(&s.bass).copied().collect();
        for (band, targets, allowed) in [
            (TraceBand::Bass, bass_hits.clone(), s.snares.clone()),
            (TraceBand::Mid, s.snares.clone(), s.kicks.iter().chain(&s.hats).chain(&s.bass).copied().collect()),
            (TraceBand::Treble, s.hats.clone(), s.snares.clone()),
        ] {
            if targets.is_empty() {
                continue;
            }
            for fps in [30.0, 60.0, 144.0] {
                for sens in [0.5, 0.8] {
                    let (p, _) = run(&s.samples, seconds, fps, &widget(band, sens), false);
                    let (found, extra) = score(&p, &targets, &allowed, seconds);
                    println!(
                        "{name:<15} {:<7} {fps:>3.0}  {sens:.1}  {:>4.0} %  {extra:>6.1}",
                        band.as_str(),
                        found * 100.0
                    );
                    // Not asserted: the bright snare of this kit has few mids (quiet: 0 % in
                    // the mids), and the off-beat bass line (P9v8-N3, documented). The treble
                    // misses weak hi-hats at the default sensitivity (P9v8-N1, documented with
                    // the advice of 0.8): floors 0.6 / 0.8.
                    let floor = match (name, band, sens) {
                        ("kit -26 dB", ..) | ("off-beat bass", TraceBand::Bass, _) => 0.0,
                        (_, TraceBand::Treble, s) if s < 0.6 => 0.6,
                        (_, TraceBand::Treble, _) => 0.8,
                        _ => 0.9,
                    };
                    if found < floor || extra > 1.0 {
                        fails.push(format!("{name} {band:?} {fps}: {found:.2} {extra:.1}"));
                    }
                }
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Probes for false beats: sounds that glide across the band edges, a slow crescendo and pink
/// noise. Prints pulses per 10 s per band at the default and the highest sensitivity; asserts at
/// most 1 per 10 s at the default sensitivity.
#[test]
fn p9a8_gliding_and_swelling_sounds_make_no_beats() {
    let seconds = 10.0;
    let n = (seconds * RATE as f32) as usize;
    let mut rng = Rng(0x0bad_cafe);
    let tone = |f0: f32, depth: f32, rate: f32, amp: f32| {
        let mut phase = 0.0f32;
        (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                phase += TAU * f0 * (1.0 + depth * (TAU * rate * t).sin()) / RATE as f32;
                amp * phase.sin()
            })
            .collect::<Vec<f32>>()
    };
    // Pink-ish noise (Paul Kellet's economy filter).
    let (mut b0, mut b1, mut b2) = (0.0f32, 0.0f32, 0.0f32);
    let pink: Vec<f32> = (0..n)
        .map(|_| {
            let w = rng.next();
            b0 = 0.99765 * b0 + w * 0.0990460;
            b1 = 0.96300 * b1 + w * 0.2965164;
            b2 = 0.57000 * b2 + w * 1.0526913;
            0.15 * (b0 + b1 + b2 + w * 0.1848)
        })
        .collect();
    let crescendo: Vec<f32> = (0..n).map(|i| 0.002 * 300f32.powf(i as f32 / n as f32) * rng.next()).collect();
    let cases: Vec<(&str, Vec<f32>)> = vec![
        // A voice-like vibrato across the mid/treble edge (3.6 kHz) and inside the mids.
        ("edge vibrato 3.6k", tone(3600.0, 0.03, 5.5, 0.2)),
        ("vibrato 1k", tone(1000.0, 0.03, 5.5, 0.3)),
        ("edge vibrato 1164", tone(1164.0, 0.03, 5.5, 0.2)),
        // A sub bass gliding slowly across the narrow bass bands (an 808 slide).
        ("bass glide", tone(60.0, 0.4, 0.5, 0.5)),
        ("crescendo", crescendo),
        ("pink noise", pink),
    ];
    let mut fails = Vec::new();
    for (name, samples) in &cases {
        for band in [TraceBand::Bass, TraceBand::Mid, TraceBand::Treble] {
            for sens in [0.5, 1.0] {
                let (p, _) = run(samples, seconds, 60.0, &widget(band, sens), false);
                let (_, extra) = score(&p, &[], &[], seconds);
                println!("{name:<13} {:<7} {sens:.1}  extra/10s {extra:.1}", band.as_str());
                // Energy moving between two bands of a part is netted out (P9v8-N2): a pure
                // tone with vibrato at a band edge makes no pulses either.
                if sens == 0.5 && extra > 1.0 {
                    fails.push(format!("{name} {band:?}: {extra:.1}"));
                }
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Measurements (prints only): a sung note with vibrato (alone and over the kit), vibrato at an
/// edge inside the mids, quieter mixes, and which hi-hats the treble misses.
#[test]
fn p9a8_info_details() {
    let seconds = 10.0;
    let n = (seconds * RATE as f32) as usize;
    let voice = |f0: f32, depth: f32, harmonics: usize, amp: f32| {
        let mut phase = 0.0f32;
        (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                phase += TAU * f0 * (1.0 + depth * (TAU * 5.5 * t).sin()) / RATE as f32;
                amp * (1..=harmonics).map(|h| (h as f32 * phase).sin() / h as f32).sum::<f32>()
            })
            .collect::<Vec<f32>>()
    };
    let kit = song(KIT, seconds);
    let sung = voice(220.0, 0.015, 12, 0.15);
    let mixed: Vec<f32> = kit.samples.iter().zip(&sung).map(|(a, b)| a + b).collect();
    for (name, samples) in [
        ("vibrato 1164 Hz", voice(1164.0, 0.03, 1, 0.2)),
        ("sung A3, 12 harm., +-1.5 %", sung.clone()),
        ("sung A3, +-0.5 %", voice(220.0, 0.005, 12, 0.15)),
        ("kit + sung A3", mixed),
        ("kit + sine lead 1164 Hz", kit.samples.iter().zip(voice(1164.0, 0.03, 1, 0.1)).map(|(a, b)| a + b).collect()),
    ] {
        for band in TraceBand::ALL {
            let (p, _) = run(&samples, seconds, 60.0, &widget(band, 0.5), false);
            let allowed: Vec<f32> = if name.starts_with("kit") {
                kit.kicks.iter().chain(&kit.snares).chain(&kit.hats).copied().collect()
            } else {
                Vec::new()
            };
            let (_, extra) = score(&p, &[], &allowed, seconds);
            println!("{name:<28} {:<7} pulses {:>3}  extra/10s {extra:.1}", band.as_str(), p.len());
        }
    }
    for gain in [0.5, 0.15, 0.05, 0.025] {
        for white_snare in [false, true] {
            let s = song(Kit { gain, white_snare, ..KIT }, seconds);
            for (band, targets) in [
                (TraceBand::All, &s.kicks),
                (TraceBand::Bass, &s.kicks),
                (TraceBand::Mid, &s.snares),
                (TraceBand::Treble, &s.hats),
            ] {
                let (p, _) = run(&s.samples, seconds, 60.0, &widget(band, 0.5), false);
                let (found, _) = score(&p, targets, &[], seconds);
                println!(
                    "gain {gain:<5} white snare {white_snare:<5} {:<7} found {:>4.0} %",
                    band.as_str(),
                    found * 100.0
                );
            }
        }
    }
    let s = song(KIT, seconds);
    let beat = 60.0 / KIT.bpm;
    let (on, off): (Vec<f32>, Vec<f32>) =
        s.hats.iter().partition(|h| (((*h - 0.5) / beat).round() * beat + 0.5 - **h).abs() < 0.05);
    for sens in [0.5, 0.8] {
        let (p, _) = run(&s.samples, seconds, 60.0, &widget(TraceBand::Treble, sens), false);
        let snare_hats: Vec<f32> =
            on.iter().copied().filter(|h| s.snares.iter().any(|x| (x - h).abs() < 0.05)).collect();
        let kick_hats: Vec<f32> = on.iter().copied().filter(|h| !snare_hats.contains(h)).collect();
        println!(
            "treble {sens}: off-beat hats {:.0} %, with kick only {:.0} %, with snare {:.0} %",
            score(&p, &off, &[], seconds).0 * 100.0,
            score(&p, &kick_hats, &[], seconds).0 * 100.0,
            score(&p, &snare_hats, &[], seconds).0 * 100.0
        );
    }
    let s = song(Kit { bass_line: true, ..KIT }, seconds);
    for sens in [0.5, 0.8, 1.0] {
        let (p, _) = run(&s.samples, seconds, 60.0, &widget(TraceBand::Bass, sens), false);
        println!(
            "bass {sens}: kicks {:.0} %, bass notes {:.0} %",
            score(&p, &s.kicks, &[], seconds).0 * 100.0,
            score(&p, &s.bass, &[], seconds).0 * 100.0
        );
    }
}

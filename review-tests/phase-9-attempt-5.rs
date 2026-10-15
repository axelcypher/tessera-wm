//! Tests of the review of phase 9, attempt 4 (`docs/reviews/phase-9-attempt-4.md`): the fixes
//! of P9v3-N1 (beat grid: an early beat sets no period, `GRID_SNAP`) and P9v3-N2 (corner samples
//! within the ring budget).
//!
//! The file is an integration test of `tessera-fx` against its public API and the public trace
//! simulation of `tessera-config` (adopted from `review-tests/phase-9-attempt-4.rs`). The
//! measurements are ignored by default; they take minutes without `--release`:
//!
//! ```text
//! cargo test --release -p tessera-fx --test review_p9a4 -- --ignored --nocapture --test-threads 1
//! ```
//!
//! `ok_*` tests check behaviour the review relies on and pass. `limit_*` tests pin a documented
//! limit (they fail if it grows). `info_*` tests print the measurements quoted in the report;
//! `Proto` (a copy of the onset rule with switches) measures variants without touching the
//! product.
//!
//! The instruments, the pieces and the score are those of attempt 3 (`review_p9a3.rs`): the
//! share of the main hits with a beat 0–100 ms after them, beats on no acceptable hit (extra)
//! and two beats less than 0.2 s apart (bursts), both per 10 s, measured from second 2 of 20.
//! New are the tempo sweeps (pop 70–130 BPM in small steps, several hat levels and noise seeds),
//! further patterns (swung boom bap, slow four on the floor, half-time hip-hop, trap at other
//! tempos and with a triplet roll), more tempo cuts, the cost per audio block and the ring budget
//! at higher and irregular beat rates.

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
use std::time::Instant;

use tessera_config::trace::{AudioInput, MAX_SAMPLES, Trace, TraceSettings, normal};
use tessera_config::widget::{TraceDirection, WallpaperWidget};
use tessera_fx::audio::Analyzer;
use tessera_fx::audio::analysis::{BANDS, FFT_SIZE, band_edge};
use tessera_fx::audio::fft::Fft;
use tessera_fx::audio::onset::OnsetDetector;

const RATE: u32 = 48_000;
const TAU: f32 = 2.0 * PI;

// ---------------------------------------------------------------------------------------------
// Synthetic music (the instruments of attempts 2 and 3)
// ---------------------------------------------------------------------------------------------

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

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

fn kick(t: f32, decay: f32) -> f32 {
    if !(0.0..=6.0 * decay).contains(&t) {
        return 0.0;
    }
    let phase = TAU * (50.0 * t + 70.0 * 0.03 * (1.0 - (-t / 0.03).exp()));
    phase.sin() * (-t / decay).exp()
}

fn snare(t: f32, white: f32) -> f32 {
    if !(0.0..=0.5).contains(&t) {
        return 0.0;
    }
    0.6 * (TAU * 190.0 * t).sin() * (-t / 0.05).exp() + 0.5 * white * (-t / 0.09).exp()
}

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

fn tr808(t: f32, f: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let phase = TAU * (f * t + f * 0.04 * (1.0 - (-t / 0.04).exp()));
    let attack = (t / 0.002).min(1.0);
    (1.8 * phase.sin()).tanh() / 1.8f32.tanh() * (-t / decay).exp() * attack
}

fn pluck(t: f32, f: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let attack = (t / 0.005).min(1.0);
    attack
        * (-t / decay).exp()
        * ((TAU * f * t).sin() + 0.5 * (TAU * 2.0 * f * t).sin() + 0.25 * (TAU * 3.0 * f * t).sin())
}

fn held_bass(t: f32, f: f32) -> f32 {
    (TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin()
}

fn pad(t: f32) -> f32 {
    [220.0, 261.6, 329.6, 440.0].iter().map(|f| (TAU * f * t).sin()).sum::<f32>() / 4.0
}

fn since_last(times: &[f32], t: f32) -> f32 {
    let i = times.partition_point(|x| *x <= t);
    if i == 0 { -1.0 } else { t - times[i - 1] }
}

/// Hits at `offsets` within every `period` from `from` up to `to`.
fn grid(from: f32, to: f32, period: f32, offsets: &[f32]) -> Vec<f32> {
    let mut v: Vec<f32> = (0..((to - from) / period).ceil() as usize + 1)
        .flat_map(|bar| offsets.iter().map(move |o| from + bar as f32 * period + o))
        .filter(|t| *t >= from && *t < to)
        .collect();
    v.sort_by(f32::total_cmp);
    v
}

fn join(parts: &[Vec<f32>]) -> Vec<f32> {
    let mut v = parts.concat();
    v.sort_by(f32::total_cmp);
    v
}

#[derive(Default, Clone)]
struct Hits {
    kicks: Vec<f32>,
    snares: Vec<f32>,
    claps: Vec<f32>,
    hats: Vec<f32>,
    b808: Vec<f32>,
    bars: Vec<f32>,
    plucks: Vec<f32>,
}

fn sorted(mut hits: Hits) -> Hits {
    for v in [
        &mut hits.kicks,
        &mut hits.snares,
        &mut hits.claps,
        &mut hits.hats,
        &mut hits.b808,
        &mut hits.bars,
        &mut hits.plucks,
    ] {
        v.sort_by(f32::total_cmp);
    }
    hits
}

/// Renders `hits` over a held bass (0.3, a new note every bar, not sidechained) or plucks, with
/// the kick `kick_db` against the bass, hats at `hat_amp` and a quiet pad (as in attempt 3).
fn render(secs: f32, hits: &Hits, kick_db: f32, hat_amp: f32, seed: u32) -> Vec<f32> {
    let kick_amp = 0.3 * 10f32.powf(kick_db / 20.0);
    let mut noise = Noise::new(seed);
    let n = (secs * RATE as f32) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (white, high) = (noise.white(), noise.high());
            let bar = hits.bars.partition_point(|b| *b <= t);
            let root = [55.0, 55.0, 43.65, 49.0][bar % 4];
            kick_amp * kick(since_last(&hits.kicks, t), 0.15)
                + 0.45 * snare(since_last(&hits.snares, t), white)
                + 0.25 * clap(since_last(&hits.claps, t), high)
                + hat_amp * hat(since_last(&hits.hats, t), high, 0.05)
                + 0.5 * tr808(since_last(&hits.b808, t), 43.65, 0.6)
                + if hits.plucks.is_empty() {
                    0.3 * held_bass(t, root)
                } else {
                    0.22 * pluck(since_last(&hits.plucks, t), root, 0.25)
                }
                + 0.05 * pad(t)
        })
        .collect()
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

#[derive(Debug, Clone, Copy)]
struct Score {
    found: f32,
    extra: f32,
    bursts: f32,
    rate: f32,
}

fn score(beats: &[(f32, f32)], main: &[f32], ok: &[f32], from: f32, to: f32) -> Score {
    let near = |h: f32, b: f32| b >= h && b <= h + 0.1;
    let hits: Vec<f32> = main.iter().copied().filter(|t| *t >= from && *t < to - 0.2).collect();
    let late: Vec<f32> = beats.iter().map(|b| b.0).filter(|t| *t >= from && *t < to).collect();
    let found = hits.iter().filter(|h| late.iter().any(|b| near(**h, *b))).count();
    let extra = late.iter().filter(|b| !main.iter().chain(ok).any(|h| near(*h, **b))).count();
    let bursts = late.windows(2).filter(|w| w[1] - w[0] < 0.2).count();
    let span = to - from;
    Score {
        found: found as f32 / hits.len().max(1) as f32,
        extra: extra as f32 * 10.0 / span,
        bursts: bursts as f32 * 10.0 / span,
        rate: late.len() as f32 / span,
    }
}

fn line(s: Score) -> String {
    format!("{:>3.0} % {:>4.1} x {:>4.1} b {:.2}/s", s.found * 100.0, s.extra, s.bursts, s.rate)
}

// ---------------------------------------------------------------------------------------------
// The pieces
// ---------------------------------------------------------------------------------------------

/// Pop at `bpm` (attempt 3): kicks on 1, 3 and the "and" of 3, snares on 2 and 4, hats on every
/// eighth, held bass or a plucked bass on the eighths.
fn pop_hits(bpm: f32, eighth_bass: bool) -> Hits {
    let p = 60.0 / bpm;
    let eighths = grid(0.0, 20.0, p / 2.0, &[0.0]);
    Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0, 2.0 * p, 2.5 * p]),
        snares: grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]),
        hats: eighths.clone(),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        plucks: if eighth_bass { eighths } else { Vec::new() },
        ..Hits::default()
    }
}

fn pop(bpm: f32, db: f32, eighth_bass: bool, hat_amp: f32, seed: u32) -> (Vec<f32>, Vec<f32>) {
    let hits = pop_hits(bpm, eighth_bass);
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, db, hat_amp, seed), main)
}

/// Pop with kicks only on 1 and 3 (no kick on the "and"), hats on the eighths, held bass.
fn pop_straight(bpm: f32, db: f32) -> (Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let hits = Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0, 2.0 * p]),
        snares: grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]),
        hats: grid(0.0, 20.0, p / 2.0, &[0.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, db, 0.08, 0x2545_f491), main)
}

/// Boom bap at `bpm` with swung hats (the off-beat at 0.62 of the beat), kicks on 1, the "and"
/// of 2 and 3, snares on 2 and 4, held bass.
fn boom_bap(bpm: f32, db: f32) -> (Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let hits = Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 2.0 * p]),
        snares: grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]),
        hats: grid(0.0, 20.0, p, &[0.0, 0.62 * p]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, db, 0.08, 0x7777_1111), main)
}

/// Four on the floor at `bpm` (downtempo, slow house), claps on 2 and 4 or not, off-beat hats,
/// held bass.
fn four(bpm: f32, db: f32, claps: bool) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let hits = Hits {
        kicks: grid(0.0, 20.0, p, &[0.0]),
        claps: if claps { grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]) } else { Vec::new() },
        hats: grid(0.0, 20.0, p, &[p / 2.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    let kicks = hits.kicks.clone();
    let claps = hits.claps.clone();
    (render(20.0, &hits, db, 0.08, 0x3141_5926), kicks, claps)
}

/// Half-time hip-hop at `bpm` (counted in the fast tempo): kick on 1, snare on 3, sixteenth
/// hats, held bass. The beat period is two beats.
fn half_time_hiphop(bpm: f32, db: f32) -> (Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let hits = Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        snares: grid(0.0, 20.0, 4.0 * p, &[2.0 * p]),
        hats: grid(0.0, 20.0, p / 4.0, &[0.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, db, 0.06, 0x0bad_f00d), main)
}

/// Trap at `bpm` half time (attempt 3), optionally with a triplet roll at the end of the bar
/// and louder hats.
fn trap(bpm: f32, hat_amp: f32, roll: bool) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let mut hat_offsets: Vec<f32> = (0..if roll { 12 } else { 16 }).map(|k| k as f32 * p / 4.0).collect();
    if roll {
        hat_offsets.extend((0..6).map(|k| 3.0 * p + k as f32 * p / 6.0));
    }
    let b808 = grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 3.5 * p]);
    let claps = grid(0.0, 20.0, 4.0 * p, &[2.0 * p]);
    let hats = grid(0.0, 20.0, 4.0 * p, &hat_offsets);
    let mut noise = Noise::new(0x5151_7272);
    let n = (20.0 * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let high = noise.high();
            let h = since_last(&b808, t);
            0.55 * tr808(h, 43.65, 0.7)
                + 0.25 * kick(h, 0.05)
                + 0.3 * clap(since_last(&claps, t), high)
                + hat_amp * hat(since_last(&hats, t), high, 0.02)
                + 0.04 * pad(t)
        })
        .collect();
    (samples, b808, claps)
}

/// Dembow at `bpm` (attempt 3).
fn dembow(bpm: f32, db: f32) -> (Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let hits = Hits {
        kicks: grid(0.0, 20.0, p, &[0.0]),
        snares: grid(0.0, 20.0, 2.0 * p, &[0.75 * p, 1.5 * p]),
        hats: grid(0.0, 20.0, p / 4.0, &[0.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, db, 0.08, 0x7777_1111), main)
}

/// Breakbeat at `bpm` (attempt 3): kicks on 1, the "a" of 1 and the "and" of 3, snares on 2 and
/// 4, loud sixteenth hats.
fn breakbeat(bpm: f32, db: f32) -> (Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let hits = Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0, 0.75 * p, 2.5 * p]),
        snares: grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]),
        hats: grid(0.0, 20.0, p / 4.0, &[0.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, db, 0.12, 0xbeef_cafe), main)
}

/// A DJ cut at 10 s from `a` to `b` BPM, four on the floor with claps and off-beat hats, held
/// bass (attempt 3).
fn tempo_change(a: f32, b: f32, db: f32) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let mut hits = Hits::default();
    for (from, to, bpm) in [(0.0, 10.0, a), (10.0, 20.0, b)] {
        let p = 60.0 / bpm;
        hits.kicks.extend(grid(from, to, p, &[0.0]));
        hits.claps.extend(grid(from, to, 4.0 * p, &[p, 3.0 * p]));
        hits.hats.extend(grid(from, to, p, &[p / 2.0]));
        hits.bars.extend(grid(from, to, 4.0 * p, &[0.0]));
    }
    let hits = sorted(hits);
    (render(20.0, &hits, db, 0.08, 0x1357_9bdf), hits.kicks.clone(), hits.claps)
}

/// A pop cut at 10 s from `a` to `b` BPM (the pop pattern of attempt 3 on both sides).
fn pop_cut(a: f32, b: f32) -> (Vec<f32>, Vec<f32>) {
    let mut hits = Hits::default();
    for (from, to, bpm) in [(0.0, 10.0, a), (10.0, 20.0, b)] {
        let p = 60.0 / bpm;
        hits.kicks.extend(grid(from, to, 4.0 * p, &[0.0, 2.0 * p, 2.5 * p]));
        hits.snares.extend(grid(from, to, 4.0 * p, &[p, 3.0 * p]));
        hits.hats.extend(grid(from, to, p / 2.0, &[0.0]));
        hits.bars.extend(grid(from, to, 4.0 * p, &[0.0]));
    }
    let hits = sorted(hits);
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    (render(20.0, &hits, 0.0, 0.08, 0x2545_f491), main)
}

const SEEDS: [u32; 4] = [0x2545_f491, 0x1357_9bdf, 0xdead_beef, 0x0bad_cafe];

// ---------------------------------------------------------------------------------------------
// P9v3-N1: the beat grid
// ---------------------------------------------------------------------------------------------

/// Pop from 70 to 130 BPM in small steps (the pattern of attempt 3): held bass at 0 and -6 dB,
/// bass in eighths, hats at 0.08 (attempt 3), and the mean and worst of four noise seeds and
/// three hat levels (0.05, 0.08, 0.12) for the held bass at 0 dB. Printed as found / extra /
/// bursts per 10 s.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_pop_tempo_sweep() {
    let tempos = [
        70.0, 75.0, 80.0, 85.0, 88.0, 90.0, 92.0, 94.0, 95.0, 96.0, 97.0, 98.0, 99.0, 100.0, 101.0, 102.0, 103.0,
        104.0, 105.0, 106.0, 108.0, 110.0, 112.0, 115.0, 120.0, 126.0, 130.0,
    ];
    println!(
        "bpm | held 0 dB | held -6 dB | eighth bass | seeds x hat levels (held 0 dB): mean extra, worst extra, mean found"
    );
    for bpm in tempos {
        let mut cells = Vec::new();
        for (db, eighth) in [(0.0, false), (-6.0, false), (0.0, true)] {
            let (samples, main) = pop(bpm, db, eighth, 0.08, 0x2545_f491);
            cells.push(line(score(&detect(&samples), &main, &[], 2.0, 20.0)));
        }
        let (mut sum, mut worst, mut found, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for seed in SEEDS {
            for hat_amp in [0.05, 0.08, 0.12] {
                let (samples, main) = pop(bpm, 0.0, false, hat_amp, seed);
                let s = score(&detect(&samples), &main, &[], 2.0, 20.0);
                sum += s.extra;
                worst = worst.max(s.extra);
                found += s.found;
                n += 1.0;
            }
        }
        println!(
            "{bpm:>5} | {} | {} | {} | {:.1} / {:.1} / {:.0} %",
            cells[0],
            cells[1],
            cells[2],
            sum / n,
            worst,
            found / n * 100.0
        );
    }
}

/// Further patterns: swung boom bap, pop without the kick on the "and", slow four on the floor
/// with and without claps (where `GRID_SNAP` is narrower than the tolerance), half-time hip-hop
/// (a beat period of two beats), trap at other tempos, with louder hats and a triplet roll,
/// dembow and breakbeats at other tempos.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_other_patterns() {
    for db in [0.0, -6.0] {
        println!("--- kick {db:+} dB ---");
        for bpm in [80.0, 85.0, 90.0, 95.0, 100.0] {
            let (samples, main) = boom_bap(bpm, db);
            println!("boom bap {bpm} swung hats: {}", line(score(&detect(&samples), &main, &[], 2.0, 20.0)));
        }
        for bpm in [85.0, 90.0, 100.0, 108.0] {
            let (samples, main) = pop_straight(bpm, db);
            println!("pop {bpm}, kicks on 1 and 3 only: {}", line(score(&detect(&samples), &main, &[], 2.0, 20.0)));
        }
        for bpm in [70.0, 80.0, 85.0, 90.0, 95.0, 100.0, 120.0] {
            for claps in [true, false] {
                let (samples, kicks, ok) = four(bpm, db, claps);
                println!(
                    "four on the floor {bpm}, claps {claps}: {}",
                    line(score(&detect(&samples), &kicks, &ok, 2.0, 20.0))
                );
            }
        }
        for bpm in [130.0, 140.0, 150.0, 160.0] {
            let (samples, main) = half_time_hiphop(bpm, db);
            println!(
                "half-time hip-hop {bpm} (kick 1, snare 3): {}",
                line(score(&detect(&samples), &main, &[], 2.0, 20.0))
            );
        }
        for bpm in [88.0, 92.0, 95.0, 100.0] {
            let (samples, main) = dembow(bpm, db);
            println!("dembow {bpm}: {}", line(score(&detect(&samples), &main, &[], 2.0, 20.0)));
        }
        for bpm in [120.0, 128.0, 135.0] {
            let (samples, main) = breakbeat(bpm, db);
            println!("breakbeat {bpm}: {}", line(score(&detect(&samples), &main, &[], 2.0, 20.0)));
        }
    }
    for bpm in [130.0, 140.0, 150.0] {
        for (hat_amp, roll) in [(0.05, false), (0.1, false), (0.05, true), (0.1, true)] {
            let (samples, b808, claps) = trap(bpm, hat_amp, roll);
            let beats = detect(&samples);
            println!(
                "trap {bpm}, hats {hat_amp}, roll {roll}: 808 {} | claps found {:.0} %",
                line(score(&beats, &b808, &claps, 2.0, 20.0)),
                score(&beats, &claps, &b808, 2.0, 20.0).found * 100.0
            );
        }
    }
}

/// Trap from 120 to 160 BPM with sixteenth hats at four levels, with and without a triplet roll
/// on beat 4 (a hat every sixth of a beat, the last one a sixth before the downbeat): extra beats
/// and bursts on the 808s. The triplet hat before the downbeat comes 62–83 ms before it, about
/// the width of `GRID_SNAP` (75 ms).
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_trap_rolls() {
    println!("bpm | roll | hats 0.05 | hats 0.08 | hats 0.1 | hats 0.12");
    for bpm in [120.0, 125.0, 130.0, 135.0, 140.0, 145.0, 150.0, 155.0, 160.0] {
        for roll in [false, true] {
            let cells: Vec<String> = [0.05, 0.08, 0.1, 0.12]
                .iter()
                .map(|hat_amp| {
                    let (samples, b808, claps) = trap(bpm, *hat_amp, roll);
                    line(score(&detect(&samples), &b808, &claps, 2.0, 20.0))
                })
                .collect();
            println!("{bpm:>5} | {roll:>5} | {}", cells.join(" | "));
        }
    }
}

/// What the trace draws: a beat makes a pulse only with a strength of at least
/// `0.5 × (1 − sensitivity)` (0.25 at the default 0.5). For slow pop, the eighth bass and dembow,
/// the extra beats and the main hits drawn at the sensitivities 0.5, 0.3 and 0.2 (minimum
/// strength 0.25, 0.35, 0.4): whether a lower sensitivity helps where the doc says it does not.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_what_the_sensitivity_filters() {
    let drawn = |beats: &[(f32, f32)], main: &[f32], least: f32| {
        let near = |h: f32, b: f32| b >= h && b <= h + 0.1;
        let late: Vec<(f32, f32)> = beats.iter().copied().filter(|b| b.0 >= 2.0 && b.1 >= least).collect();
        let hits: Vec<f32> = main.iter().copied().filter(|t| *t >= 2.0 && *t < 19.8).collect();
        let found = hits.iter().filter(|h| late.iter().any(|b| near(**h, b.0))).count() as f32 / hits.len() as f32;
        let extra = late.iter().filter(|b| !main.iter().any(|h| near(*h, b.0))).count() as f32 * 10.0 / 18.0;
        format!("{:>3.0} % {:>4.1} x", found * 100.0, extra)
    };
    println!("track | all beats | sensitivity 0.5 | 0.3 | 0.2");
    let mut cases: Vec<(String, Vec<f32>, Vec<f32>)> = Vec::new();
    for bpm in [75.0, 80.0, 85.0, 90.0, 95.0, 98.0, 100.0, 120.0] {
        let (samples, main) = pop(bpm, 0.0, false, 0.08, 0x2545_f491);
        cases.push((format!("pop {bpm}, held bass"), samples, main));
    }
    for bpm in [80.0, 90.0, 100.0] {
        let (samples, main) = pop(bpm, 0.0, true, 0.08, 0x2545_f491);
        cases.push((format!("pop {bpm}, bass in eighths"), samples, main));
    }
    let (samples, main) = dembow(95.0, 0.0);
    cases.push(("dembow 95".to_owned(), samples, main));
    for (label, samples, main) in &cases {
        let beats = detect(samples);
        println!(
            "{label} | {} | {} | {} | {}",
            drawn(&beats, main, 0.0),
            drawn(&beats, main, 0.25),
            drawn(&beats, main, 0.35),
            drawn(&beats, main, 0.4)
        );
    }
}

/// P9v4-N1: in trap with a triplet hi-hat roll on beat 4 the last hat of the roll comes a sixth
/// of a beat before the downbeat (77 ms at 130 BPM). Its beat lies about 60 ms before the grid,
/// inside `GRID_SNAP` (75 ms), and pulses right before the 808 (130 BPM, hats at 0.08 or louder:
/// 1.7 extra beats and as many double pulses per 10 s; before `f1296bb` the same). The review
/// expected no beat on a hat before the 808, as for the sixteenth hats.
///
/// Kept as a documented limit (docs/wallpapers.md, CHANGELOG): `GRID_SNAP` = 60 ms would remove
/// these pulses, but with human timing it misses kicks at slow tempos
/// (`info_human_timing_with_snap_60`: four on the floor 80 BPM ±20 ms −6 dB 54 → 47 %, boom bap
/// 90 BPM ±20 ms −6 dB 78 → 74 %), so it stays at 75 ms. This test fails if the limit grows:
/// another tempo or more than 1.7 extra beats per 10 s.
#[test]
fn limit_p9v4_n1_a_triplet_roll_pulses_before_the_808_only_at_130_bpm() {
    for bpm in [120.0, 125.0, 130.0, 135.0, 140.0, 145.0, 150.0] {
        for hat_amp in [0.05, 0.08, 0.1, 0.12] {
            let (samples, b808, claps) = trap(bpm, hat_amp, true);
            let s = score(&detect(&samples), &b808, &claps, 2.0, 20.0);
            let most = if bpm == 130.0 && hat_amp >= 0.08 { 1.7 } else { 0.0 };
            assert!(s.extra <= most + 0.05, "trap {bpm} with a triplet roll, hats {hat_amp}: {s:?}");
        }
    }
}

/// P9v4-N1, the alternative measured before deciding: `GRID_SNAP` 75 ms (now) and 60 ms with
/// human timing (every hit up to ±10 or ±20 ms off the grid, mean of three seeds), the cases of
/// `info_humanized_slow_tempos` and `info_pop_with_human_timing`. 60 ms finds fewer kicks at
/// ±20 ms (up to 7 points) and no fewer extra beats.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_human_timing_with_snap_60() {
    let variants = [NOW, Variant { snap: 0.06, ..NOW }];
    let cell = |hits: &Hits, main: &[f32], ok: &[f32], db: f32, seed: u32, v: Variant| {
        let samples = render(20.0, hits, db, 0.08, seed);
        score(&detect_with(&raw_bands(&samples), v), main, ok, 2.0, 20.0)
    };
    println!("track | now (75 ms) | 60 ms");
    for ms in [10.0, 20.0] {
        for bpm in [70.0, 80.0, 90.0, 95.0, 120.0] {
            for db in [0.0, -6.0] {
                let cells: Vec<String> = variants
                    .iter()
                    .map(|v| {
                        let (mut found, mut extra) = (0.0, 0.0);
                        for seed in [11u32, 22, 33] {
                            let p = 60.0 / bpm;
                            let hits = Hits {
                                kicks: humanize(&grid(0.0, 20.0, p, &[0.0]), ms, seed),
                                claps: humanize(&grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]), ms, seed + 1),
                                hats: humanize(&grid(0.0, 20.0, p, &[p / 2.0]), ms, seed + 2),
                                bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
                                ..Hits::default()
                            };
                            let s = cell(&hits, &hits.kicks, &hits.claps, db, 0x3141_5926, *v);
                            found += s.found / 3.0;
                            extra += s.extra / 3.0;
                        }
                        format!("{:>3.0} % {:>4.1} x", found * 100.0, extra)
                    })
                    .collect();
                println!("four {bpm} ±{ms} ms {db:+} | {}", cells.join(" | "));
            }
        }
        for bpm in [85.0, 90.0] {
            for db in [0.0, -6.0] {
                let cells: Vec<String> = variants
                    .iter()
                    .map(|v| {
                        let (mut found, mut extra) = (0.0, 0.0);
                        for seed in [11u32, 22, 33] {
                            let p = 60.0 / bpm;
                            let hits = Hits {
                                kicks: humanize(&grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 2.0 * p]), ms, seed),
                                snares: humanize(&grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]), ms, seed + 1),
                                hats: humanize(&grid(0.0, 20.0, p, &[0.0, 0.62 * p]), ms, seed + 2),
                                bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
                                ..Hits::default()
                            };
                            let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
                            let s = cell(&hits, &main, &[], db, 0x7777_1111, *v);
                            found += s.found / 3.0;
                            extra += s.extra / 3.0;
                        }
                        format!("{:>3.0} % {:>4.1} x", found * 100.0, extra)
                    })
                    .collect();
                println!("boom bap {bpm} ±{ms} ms {db:+} | {}", cells.join(" | "));
            }
        }
    }
}

/// Tempo cuts in both directions, also between slow tempos and from pop to pop: extra beats in
/// the first two seconds after the cut and afterwards.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_tempo_cuts() {
    for db in [0.0, -6.0] {
        for (a, b) in [
            (128.0, 100.0),
            (100.0, 128.0),
            (128.0, 174.0),
            (128.0, 64.0),
            (120.0, 90.0),
            (90.0, 120.0),
            (140.0, 70.0),
            (110.0, 95.0),
            (124.0, 104.0),
        ] {
            let (samples, kicks, claps) = tempo_change(a, b, db);
            let beats = detect(&samples);
            println!(
                "four {a} -> {b}, kick {db:+} dB: before {} | first 2 s {} | then {}",
                line(score(&beats, &kicks, &claps, 2.0, 10.0)),
                line(score(&beats, &kicks, &claps, 10.0, 12.0)),
                line(score(&beats, &kicks, &claps, 12.0, 20.0))
            );
        }
    }
    for (a, b) in [(120.0, 100.0), (128.0, 104.0), (100.0, 120.0), (108.0, 100.0)] {
        let (samples, main) = pop_cut(a, b);
        let beats = detect(&samples);
        println!(
            "pop {a} -> {b}: before {} | first 2 s {} | then {}",
            line(score(&beats, &main, &[], 2.0, 10.0)),
            line(score(&beats, &main, &[], 10.0, 12.0)),
            line(score(&beats, &main, &[], 12.0, 20.0))
        );
    }
}

/// The documented claims of `docs/wallpapers.md` for the fixed cases hold beyond the single
/// noise seed and hat level of the suite: pop at 100–130 BPM with a held bass makes no extra
/// pulses for four noise seeds and three hat levels, trap at 130–150 BPM neither (with and
/// without a triplet roll), and after a cut between four-on-the-floor tempos at most one extra
/// beat comes in the first two seconds and none afterwards.
#[test]
fn ok_the_fixed_cases_hold_for_other_seeds_and_hat_levels() {
    for bpm in [100.0, 104.0, 108.0, 112.0, 120.0, 130.0] {
        for seed in SEEDS {
            for hat_amp in [0.05, 0.08, 0.12] {
                let (samples, main) = pop(bpm, 0.0, false, hat_amp, seed);
                let s = score(&detect(&samples), &main, &[], 2.0, 20.0);
                assert!(s.extra == 0.0 && s.bursts == 0.0, "pop {bpm}, seed {seed:x}, hats {hat_amp}: {s:?}");
            }
        }
    }
    // At 150 BPM the 808 on 3.5 and the one on the next downbeat are 0.2 s apart: two beats
    // closer than 0.2 s there are both on hits, so only the extra beats count.
    for bpm in [130.0, 140.0, 150.0] {
        for (hat_amp, roll) in [(0.05, false), (0.05, true)] {
            let (samples, b808, claps) = trap(bpm, hat_amp, roll);
            let s = score(&detect(&samples), &b808, &claps, 2.0, 20.0);
            assert!(s.extra == 0.0, "trap {bpm}, roll {roll}: {s:?}");
        }
    }
    for (a, b) in [(128.0, 100.0), (100.0, 128.0), (128.0, 174.0), (120.0, 90.0), (90.0, 120.0)] {
        let (samples, kicks, claps) = tempo_change(a, b, 0.0);
        let beats = detect(&samples);
        let first = score(&beats, &kicks, &claps, 10.0, 12.0);
        let then = score(&beats, &kicks, &claps, 12.0, 20.0);
        assert!(first.extra <= 5.0 && then.extra == 0.0, "four {a} -> {b}: {first:?} {then:?}");
    }
}

/// Where the remaining extra beats fall: the beat times off the main hits and the nearest hit of
/// every kind before them (printed; quoted in the report).
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_where_the_extra_beats_fall() {
    fn explain(label: &str, beats: &[(f32, f32)], main: &[f32], kinds: &[(&str, &[f32])], from: f32, to: f32) {
        let near = |h: f32, b: f32| b >= h && b <= h + 0.1;
        let mut out = Vec::new();
        for (b, s) in beats.iter().filter(|b| b.0 >= from && b.0 < to) {
            if main.iter().any(|h| near(*h, *b)) {
                continue;
            }
            let what: Vec<String> = kinds
                .iter()
                .filter_map(|(k, list)| {
                    let d = since_last(list, *b);
                    (0.0..=0.1).contains(&d).then(|| format!("{k} {:.0} ms before", d * 1000.0))
                })
                .collect();
            let prev = beats.iter().rev().find(|x| x.0 < *b).map_or(0.0, |x| b - x.0);
            let next = beats.iter().find(|x| x.0 > *b).map_or(0.0, |x| x.0 - b);
            out.push(format!("{b:.2} s ({s:.2}; {}; prev beat -{prev:.2} s, next +{next:.2} s)", what.join(", ")));
        }
        println!("{label}: {}", if out.is_empty() { "none".to_owned() } else { out.join(" | ") });
    }
    let bursts = |beats: &[(f32, f32)]| -> String {
        beats
            .windows(2)
            .filter(|w| w[1].0 - w[0].0 < 0.2 && w[0].0 >= 2.0)
            .map(|w| format!("{:.2}/{:.2}", w[0].0, w[1].0))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for (bpm, hat_amp, roll) in [(130.0, 0.1, true), (130.0, 0.05, true), (150.0, 0.05, false)] {
        let (samples, b808, claps) = trap(bpm, hat_amp, roll);
        let p = 60.0 / bpm;
        let mut offsets: Vec<f32> = (0..if roll { 12 } else { 16 }).map(|k| k as f32 * p / 4.0).collect();
        if roll {
            offsets.extend((0..6).map(|k| 3.0 * p + k as f32 * p / 6.0));
        }
        let hats = grid(0.0, 20.0, 4.0 * p, &offsets);
        let beats = detect(&samples);
        let label = format!("trap {bpm}, hats {hat_amp}, roll {roll}");
        explain(&label, &beats, &b808, &[("hat", &hats), ("clap", &claps)], 2.0, 20.0);
        println!("  bursts: {}", bursts(&beats));
    }
    for bpm in [80.0, 90.0, 98.0] {
        let hits = pop_hits(bpm, false);
        let samples = render(20.0, &hits, 0.0, 0.08, 0x2545_f491);
        let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
        explain(&format!("pop {bpm}"), &detect(&samples), &main, &[("hat", &hits.hats)], 2.0, 20.0);
    }
    for (a, b, db) in [(128.0, 174.0, -6.0), (128.0, 100.0, 0.0), (100.0, 128.0, 0.0), (90.0, 120.0, -6.0)] {
        let mut hats = Vec::new();
        for (from, to, bpm) in [(0.0, 10.0, a), (10.0, 20.0, b)] {
            let p = 60.0 / bpm;
            hats.extend(grid(from, to, p, &[p / 2.0]));
        }
        let (samples, kicks, claps) = tempo_change(a, b, db);
        let beats = detect(&samples);
        explain(&format!("four {a} -> {b}, {db:+} dB"), &beats, &kicks, &[("hat", &hats), ("clap", &claps)], 9.5, 14.0);
        println!("  bursts: {}", bursts(&beats));
    }
}

/// The cost of the detector per audio block: the whole analysis per 10 ms packet (480 samples,
/// which runs an FFT every 1024 samples) and the onset detector alone per hop.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_cost_per_block() {
    let (samples, _) = pop(100.0, 0.0, false, 0.08, 0x2545_f491);
    // Warm up, then the best of three runs.
    let _ = detect(&samples);
    let mut best = f64::MAX;
    for _ in 0..3 {
        let start = Instant::now();
        let beats = detect(&samples);
        std::hint::black_box(beats);
        best = best.min(start.elapsed().as_secs_f64());
    }
    let blocks = samples.len().div_ceil(480) as f64;
    println!("analysis: {:.2} us per 10 ms packet ({blocks} packets)", best / blocks * 1e6);
    let mut rng = Rng(0x1234_5678);
    let bands: Vec<[f32; BANDS]> = (0..20_000)
        .map(|k| {
            let mut b = [0.0; BANDS];
            let hit = k % 23 == 0;
            for v in &mut b {
                *v = (0.4 + 0.05 * rng.next() + if hit { 0.3 } else { 0.0 }).clamp(0.0, 1.0);
            }
            b
        })
        .collect();
    let mut best = f64::MAX;
    for _ in 0..5 {
        let mut d = OnsetDetector::default();
        let start = Instant::now();
        let mut n = 0u32;
        for b in &bands {
            if d.push(std::hint::black_box(b), 1024.0 / 48_000.0).is_some() {
                n += 1;
            }
        }
        std::hint::black_box(n);
        best = best.min(start.elapsed().as_secs_f64());
    }
    println!("onset detector: {:.1} ns per hop", best / bands.len() as f64 * 1e9);
}

// ---------------------------------------------------------------------------------------------
// P9v3-N2: the ring budget with the corner samples
// ---------------------------------------------------------------------------------------------

const MONITORS: [(&str, [f32; 2]); 6] = [
    ("1920x1080", [1920.0, 1080.0]),
    ("1080x1920", [1080.0, 1920.0]),
    ("3440x1440", [3440.0, 1440.0]),
    ("1440x3440", [1440.0, 3440.0]),
    ("5120x1440", [5120.0, 1440.0]),
    ("1440x5120", [1440.0, 5120.0]),
];

/// The lifetime of a sample (the trace's `max_age`) and the regular interval (`interval`, with
/// the reserve of 16 samples).
fn lifetime_and_interval(s: &TraceSettings, size: [f32; 2]) -> (f32, f32) {
    let (w, h) = (size[0], size[1]);
    let m = 0.05 * w.max(h) + 4.0;
    let a = [s.position[0] * w, s.position[1] * h];
    let u = s.direction;
    let reach = [[-m, -m], [w + m, -m], [-m, h + m], [w + m, h + m]]
        .iter()
        .map(|c| (c[0] - a[0]) * u[0] + (c[1] - a[1]) * u[1])
        .fold(f32::MIN, f32::max)
        .max(0.0);
    let max_age = reach / (s.speed * w);
    let base = (0.001 / s.speed).clamp(1.0 / 480.0, 1.0 / 100.0);
    (max_age, base.max(max_age / (MAX_SAMPLES - 16) as f32))
}

struct Run {
    most: usize,
    cut: bool,
    tops: Vec<f32>,
    widest: f32,
}

/// Runs a trace with full-strength beats at the times `beat_at(k)` (k = 1, 2, ...) in frames of
/// `dt` for a whole lifetime and a little more.
fn run(
    size: [f32; 2],
    speed: f32,
    angle: f32,
    position: [f32; 2],
    dt: f32,
    beat_at: &dyn Fn(u32) -> f32,
) -> Option<Run> {
    let w = WallpaperWidget {
        speed,
        position,
        direction: TraceDirection::Degrees(angle),
        jitter: 0.0,
        sensitivity: 0.5,
        ..WallpaperWidget::default()
    };
    let settings = TraceSettings::from_widget(&w);
    let (max_age, interval) = lifetime_and_interval(&settings, size);
    let a = [settings.position[0] * size[0], settings.position[1] * size[1]];
    let crosses = (0..=200).any(|k| {
        let d = k as f32 / 200.0 * max_age * speed * size[0];
        let p = [a[0] + settings.direction[0] * d, a[1] + settings.direction[1] * d];
        p[0] >= 0.0 && p[0] <= size[0] && p[1] >= 0.0 && p[1] <= size[1]
    });
    if !crosses || max_age > 900.0 {
        return None;
    }
    let mut trace = Trace::new(settings);
    let (mut beats, mut most) = (0u32, 0usize);
    let secs = max_age * 1.05 + 2.0;
    let mut t = 0.0f32;
    while t < secs {
        t += dt;
        while beat_at(beats + 1) <= t {
            beats += 1;
        }
        trace.step(dt, &AudioInput { level: 0.7, raw_level: 0.6, beats, beat: 1.0 }, size);
        most = most.max(trace.len());
    }
    let mut segments = Vec::new();
    trace.segments(size, &mut segments);
    let oldest = segments.last().map(|s| [s[2], s[3]]);
    let cut = oldest.is_some_and(|p| p[0] > 0.0 && p[0] < size[0] && p[1] > 0.0 && p[1] < size[1]);
    let u = settings.direction;
    let n = normal(u);
    let along: Vec<f32> = segments.iter().map(|g| (g[2] - a[0]) * u[0] + (g[3] - a[1]) * u[1]).collect();
    let spacing = interval * speed * size[0];
    let widest = along.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) / spacing;
    let d: Vec<f32> = segments
        .iter()
        .map(|g| ((g[2] - a[0]) * n[0] + (g[3] - a[1]) * n[1]) / (settings.amplitude * size[1]))
        .collect();
    let tops = d.windows(3).filter(|w| w[1] > 0.3 && w[1] >= w[0] && w[1] > w[2]).map(|w| w[1]).collect();
    Some(Run { most, cut, tops, widest })
}

const ANGLES: [f32; 5] = [0.0, 90.0, 107.0, 253.0, 315.0];
const POSITIONS: [[f32; 2]; 4] = [[0.5, 0.5], [0.5, 1.5], [1.5, 1.5], [1.5, -0.5]];

/// The ring budget for every monitor shape at the lowest speed and at 0.05, five directions,
/// four dot positions, beats every 0.5 / 0.27 / 0.2 / 0.15 / 0.1 / 0.05 s, irregular beats
/// (bursts of two 0.12 s apart, a random spacing of 0.1–0.6 s) and frame times of 1/240 s to
/// 50 ms: the most samples, cut lines, the spike heights and the widest gap (printed per monitor
/// and beat pattern).
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_ring_budget_at_higher_and_irregular_beat_rates() {
    let patterns: Vec<(&str, Box<dyn Fn(u32) -> f32>)> = vec![
        ("every 0.5 s", Box::new(|k| 0.2 + 0.5 * (k - 1) as f32)),
        ("every 0.27 s", Box::new(|k| 0.2 + 0.27 * (k - 1) as f32)),
        ("every 0.2 s", Box::new(|k| 0.2 + 0.2 * (k - 1) as f32)),
        ("every 0.15 s", Box::new(|k| 0.2 + 0.15 * (k - 1) as f32)),
        ("every 0.1 s", Box::new(|k| 0.2 + 0.1 * (k - 1) as f32)),
        ("every 0.05 s", Box::new(|k| 0.2 + 0.05 * (k - 1) as f32)),
        (
            "pairs 0.12 s apart every 0.5 s",
            Box::new(|k| 0.2 + 0.5 * ((k - 1) / 2) as f32 + 0.12 * ((k - 1) % 2) as f32),
        ),
        (
            "random 0.1-0.6 s",
            Box::new(|k| {
                let mut rng = Rng(0x9e37_79b9);
                let mut t = 0.2;
                for _ in 1..k {
                    t += 0.35 + 0.25 * rng.next();
                }
                t
            }),
        ),
    ];
    for (name, size) in MONITORS {
        for (label, beat_at) in &patterns {
            let (mut n, mut most, mut cut, mut widest) = (0, 0, 0, 0.0f32);
            let (mut low, mut high, mut spikes) = (f32::MAX, 0.0f32, 0usize);
            for speed in [0.01f32, 0.05] {
                for dt in [1.0 / 240.0, 1.0 / 60.0, 0.05] {
                    if label.starts_with("random") && dt != 0.05 {
                        continue;
                    }
                    for angle in ANGLES {
                        for position in POSITIONS {
                            let Some(r) = run(size, speed, angle, position, dt, beat_at.as_ref()) else { continue };
                            n += 1;
                            most = most.max(r.most);
                            cut += usize::from(r.cut);
                            widest = widest.max(r.widest);
                            spikes += r.tops.len();
                            for t in &r.tops {
                                low = low.min(*t);
                                high = high.max(*t);
                            }
                        }
                    }
                }
            }
            println!(
                "{name}, beats {label}: {n} lines, most {most} samples, {cut} cut, {spikes} spikes {low:.3}-{high:.3}, \
                 widest gap {widest:.2} spacings"
            );
        }
    }
}

/// The ring never overflows and no line is cut on the monitor, at any beat rate from 0.5 s down
/// to a beat every 50 ms (faster than the detector can report), for every monitor shape, both
/// slow speeds and every frame time; up to 4 beats a second the spikes keep their full height.
#[test]
fn ok_the_ring_budget_holds_at_every_beat_rate() {
    for (name, size) in MONITORS {
        for every in [0.5f32, 0.27, 0.2, 0.15, 0.1, 0.05] {
            for speed in [0.01f32, 0.05] {
                for dt in [1.0 / 240.0, 0.05] {
                    for angle in ANGLES {
                        for position in POSITIONS {
                            let beat_at = move |k: u32| 0.2 + every * (k - 1) as f32;
                            let Some(r) = run(size, speed, angle, position, dt, &beat_at) else { continue };
                            let label =
                                format!("{name}, every {every} s, speed {speed}, dt {dt}, {angle}°, {position:?}");
                            assert!(r.most < MAX_SAMPLES && !r.cut, "{label}: {} samples, cut {}", r.most, r.cut);
                            if every >= 0.25 {
                                assert!(r.tops.iter().all(|t| (t - 1.0).abs() < 0.005), "{label}: {:?}", r.tops);
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Variants of the onset detector, without touching the product code
// ---------------------------------------------------------------------------------------------
//
// The raw band levels the analysis hands to the onset detector are recomputed here exactly as
// `Analyzer` does (Hann window, the public FFT, the same bins and dB scale); `Proto` is a copy of
// `OnsetDetector::push` with two switches: whether an early beat (only 1.5 times stronger within
// the refractory time) sets the beat period, and the width of `GRID_SNAP`. `OLD` is the state
// before `f1296bb`, `FIX_A` the review's correction (a) alone, `NOW` the state of `f1296bb`.
// `ok_the_copy_matches_the_product` checks that `NOW` reports exactly the beats of the product.

const HOP: usize = FFT_SIZE / 2;

/// The raw band levels of every hop and the time `detect` reports a beat found at that hop.
fn raw_bands(samples: &[f32]) -> Vec<(f32, [f32; BANDS])> {
    let rate = RATE as f32;
    let window: Vec<f32> = (0..FFT_SIZE).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / FFT_SIZE as f32).cos()).collect();
    let nyquist_bin = FFT_SIZE / 2;
    let bin_of = |f: f32| (f * FFT_SIZE as f32 / rate).ceil() as usize;
    let mut bins = [(0usize, 0usize); BANDS];
    for (k, b) in bins.iter_mut().enumerate() {
        let lo = bin_of(band_edge(k)).max(1);
        let hi = bin_of(band_edge(k + 1)).min(nyquist_bin);
        *b = if lo < hi {
            (lo, hi)
        } else {
            let centre = ((band_edge(k) * band_edge(k + 1)).sqrt() * FFT_SIZE as f32 / rate).round() as usize;
            if centre >= 1 && centre < nyquist_bin { (centre, centre + 1) } else { (0, 0) }
        };
    }
    let fft = Fft::new(FFT_SIZE);
    let (mut re, mut im) = (vec![0.0f32; FFT_SIZE], vec![0.0f32; FFT_SIZE]);
    let to_unit = |amplitude: f32| {
        let db = 20.0 * amplitude.max(1.0e-9).log10();
        ((db - -60.0) / 60.0).clamp(0.0, 1.0)
    };
    let scale = 4.0 / FFT_SIZE as f32;
    let mut out = Vec::new();
    let mut end = HOP;
    while end <= samples.len() {
        for i in 0..FFT_SIZE {
            let j = end as isize - FFT_SIZE as isize + i as isize;
            let s = if j >= 0 { samples[j as usize].clamp(-4.0, 4.0) } else { 0.0 };
            re[i] = s * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        let mut raw = [0.0f32; BANDS];
        for (k, &(lo, hi)) in bins.iter().enumerate() {
            let power: f32 = (lo..hi).map(|i| (re[i] * re[i] + im[i] * im[i]) * scale * scale).sum();
            raw[k] = to_unit(power.sqrt());
        }
        out.push((((end - 1) / 480 + 1) as f32 * 0.01, raw));
        end += HOP;
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct Variant {
    /// An early beat sets no beat period (correction (a)).
    early_sets_no_period: bool,
    /// `GRID_SNAP` in seconds (infinite: only the tolerance of 12 %).
    snap: f32,
}

const OLD: Variant = Variant { early_sets_no_period: false, snap: f32::INFINITY };
const FIX_A: Variant = Variant { early_sets_no_period: true, snap: f32::INFINITY };
const NOW: Variant = Variant { early_sets_no_period: true, snap: 0.075 };

struct Proto {
    v: Variant,
    prev: [[f32; BANDS]; 2],
    mean: f32,
    deviation: f32,
    peak: f32,
    candidate: Option<f32>,
    since: f32,
    last: f32,
    period: f32,
    steady: bool,
}

impl Proto {
    fn new(v: Variant) -> Self {
        Self {
            v,
            prev: [[0.0; BANDS]; 2],
            mean: 0.0,
            deviation: 0.0,
            peak: 1.0,
            candidate: None,
            since: 0.15,
            last: 0.0,
            period: 0.0,
            steady: false,
        }
    }

    /// `OnsetDetector::push` of `onset.rs` (constants copied) with the switches of `Variant`.
    fn push(&mut self, bands: &[f32; BANDS], dt: f32) -> Option<f32> {
        const MIN_INTERVAL: f32 = 0.15;
        const DEADZONE: f32 = 0.08;
        const LOW_BANDS: usize = 5;
        const MIN_LOW_RISE: f32 = 0.05;
        const REFRACTORY: f32 = 0.32;
        const TOLERANCE: f32 = 0.12;
        const MIN_BEAT_PERIOD: f32 = 0.27;
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.since = (self.since + dt).min(60.0);
        let silent = bands.iter().sum::<f32>() < 0.05;
        let rise = |k: usize| (bands[k] - self.prev[0][k].max(self.prev[1][k]) - DEADZONE).max(0.0);
        let (low, high): (f32, f32) =
            if silent { (0.0, 0.0) } else { ((0..LOW_BANDS).map(rise).sum(), (LOW_BANDS..BANDS).map(rise).sum()) };
        let flux = 2.0 * low + high;
        self.prev = [*bands, self.prev[0]];
        self.peak = (self.peak * (-dt / 4.0).exp()).max(1.0);
        let mut found = None;
        if let Some(c) = self.candidate {
            if flux > c {
                self.candidate = Some(flux);
            } else {
                self.candidate = None;
                self.peak = self.peak.max(c);
                self.last = c;
                found = Some((c / self.peak).clamp(0.0, 1.0));
            }
        }
        let threshold = self.mean + (3.0 * self.deviation).max(0.5);
        let beat_period = self.period >= MIN_BEAT_PERIOD && self.since >= MIN_INTERVAL;
        let within = |m: f32, tolerance: f32| beat_period && (self.since - m * self.period).abs() <= tolerance;
        let near = |m: f32| within(m, TOLERANCE * self.period);
        let on_tempo = near(1.0);
        let skipped = near(2.0) || near(3.0) || near(4.0);
        let on_grid = on_tempo || skipped;
        let snap = (TOLERANCE * self.period).min(self.v.snap);
        let snapped = within(1.0, snap) || within(2.0, snap) || within(3.0, snap) || within(4.0, snap);
        let early = self.since < REFRACTORY && !on_tempo;
        let free = !early || flux >= 1.5 * self.last;
        let onset = found.is_none() && self.candidate.is_none() && flux > threshold;
        if onset && (low >= MIN_LOW_RISE || (snapped && self.steady)) && free {
            self.candidate = Some(flux);
            self.steady = on_grid;
            if !skipped {
                let sets = !(early && self.v.early_sets_no_period);
                self.period = if self.since < 2.0 && sets { self.since } else { 0.0 };
            }
            self.since = 0.0;
        } else if onset && low >= MIN_LOW_RISE && self.since >= MIN_INTERVAL && flux > self.last {
            self.since = 0.0;
            self.last = flux;
            self.steady = false;
        } else if onset && on_grid {
            self.steady = true;
        }
        let k = 1.0 - (-dt / 1.0).exp();
        let sample = flux.min(threshold);
        self.mean += (sample - self.mean) * k;
        self.deviation += ((sample - self.mean).abs() - self.deviation) * k;
        found
    }
}

fn detect_with(raw: &[(f32, [f32; BANDS])], v: Variant) -> Vec<(f32, f32)> {
    let mut p = Proto::new(v);
    let dt = HOP as f32 / RATE as f32;
    raw.iter().filter_map(|(t, b)| p.push(b, dt).map(|s| (*t, s))).collect()
}

fn detect_product_from_raw(raw: &[(f32, [f32; BANDS])]) -> Vec<(f32, f32)> {
    let mut d = OnsetDetector::default();
    let dt = HOP as f32 / RATE as f32;
    raw.iter().filter_map(|(t, b)| d.push(b, dt).map(|s| (*t, s))).collect()
}

/// The copy `NOW` and the product detector fed with the recomputed band levels report exactly
/// the beats (times and strengths) of the product's `Analyzer`, so the variants measure the
/// product.
#[test]
fn ok_the_copy_matches_the_product() {
    let tracks = [
        pop(90.0, 0.0, false, 0.08, 0x2545_f491).0,
        pop(104.0, -6.0, true, 0.08, 0x1357_9bdf).0,
        trap(130.0, 0.1, true).0,
        tempo_change(128.0, 100.0, -6.0).0,
        dembow(95.0, 0.0).0,
    ];
    for (k, samples) in tracks.iter().enumerate() {
        let product = detect(samples);
        let raw = raw_bands(samples);
        assert!(product.len() > 20, "track {k}: {} beats", product.len());
        assert_eq!(detect_product_from_raw(&raw), product, "track {k}: band levels differ");
        assert_eq!(detect_with(&raw, NOW), product, "track {k}: the copy differs");
    }
}

/// Humanized timing: every hit shifted by a random offset of up to `ms` milliseconds.
fn humanize(v: &[f32], ms: f32, seed: u32) -> Vec<f32> {
    let mut rng = Rng(seed);
    let mut out: Vec<f32> = v.iter().map(|t| (t + ms / 1000.0 * rng.next()).max(0.0)).collect();
    out.sort_by(f32::total_cmp);
    out
}

/// The variants on the cases of this review: what correction (a) and `GRID_SNAP` each do, and a
/// tighter `GRID_SNAP` (60 and 65 ms) against the triplet roll in trap at 130 BPM.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_variants() {
    let variants = [
        ("old", OLD),
        ("(a)", FIX_A),
        ("now", NOW),
        ("snap 65", Variant { snap: 0.065, ..NOW }),
        ("snap 60", Variant { snap: 0.06, ..NOW }),
    ];
    println!("track | {}", variants.iter().map(|v| v.0).collect::<Vec<_>>().join(" | "));
    let mut cases: Vec<(String, Vec<f32>, Vec<f32>, Vec<f32>)> = Vec::new();
    for bpm in [90.0, 100.0, 104.0, 108.0, 120.0] {
        for db in [0.0, -6.0] {
            let (samples, main) = pop(bpm, db, false, 0.08, 0x2545_f491);
            cases.push((format!("pop {bpm} {db:+}"), samples, main, Vec::new()));
        }
    }
    for (bpm, hat_amp, roll) in [(130.0, 0.05, false), (130.0, 0.1, true), (140.0, 0.05, false), (140.0, 0.1, true)] {
        let (samples, b808, claps) = trap(bpm, hat_amp, roll);
        cases.push((format!("trap {bpm} hats {hat_amp} roll {roll}"), samples, b808, claps));
    }
    for db in [0.0, -6.0, -12.0] {
        let (samples, kicks, claps) = four(128.0, db, true);
        cases.push((format!("house 128 held bass {db:+}"), samples, kicks, claps));
    }
    for (bpm, db) in [(80.0, 0.0), (80.0, -6.0), (90.0, -6.0), (95.0, -6.0)] {
        let (samples, kicks, claps) = four(bpm, db, true);
        cases.push((format!("four {bpm} claps {db:+}"), samples, kicks, claps));
    }
    let (samples, main) = boom_bap(90.0, -6.0);
    cases.push(("boom bap 90 -6".to_owned(), samples, main, Vec::new()));
    let (samples, main) = half_time_hiphop(150.0, -6.0);
    cases.push(("half-time 150 -6".to_owned(), samples, main, Vec::new()));
    let (samples, main) = dembow(95.0, 0.0);
    cases.push(("dembow 95".to_owned(), samples, main, Vec::new()));
    let (samples, main) = breakbeat(128.0, 0.0);
    cases.push(("breakbeat 128".to_owned(), samples, main, Vec::new()));
    for (a, b, db) in [(128.0, 100.0, 0.0), (128.0, 174.0, -6.0), (128.0, 64.0, -6.0)] {
        let (samples, kicks, claps) = tempo_change(a, b, db);
        cases.push((format!("cut {a}->{b} {db:+} (2-20 s)"), samples, kicks, claps));
    }
    for (label, samples, main, ok) in &cases {
        let raw = raw_bands(samples);
        let cells: Vec<String> =
            variants.iter().map(|(_, v)| line(score(&detect_with(&raw, *v), main, ok, 2.0, 20.0))).collect();
        println!("{label} | {}", cells.join(" | "));
    }
}

/// Humanized drums (every hit up to ±10 or ±20 ms off the grid) at slow tempos, where
/// `GRID_SNAP` (75 ms) is narrower than the tolerance of 12 % of the period: four on the floor
/// with claps over a held bass at 70–120 BPM and swung boom bap, kick 0 and -6 dB, old / (a) /
/// now, the mean of three seeds.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_humanized_slow_tempos() {
    println!("track | old | (a) | now");
    for ms in [10.0, 20.0] {
        for bpm in [70.0, 80.0, 90.0, 95.0, 120.0] {
            for db in [0.0, -6.0] {
                let mut cells = Vec::new();
                for v in [OLD, FIX_A, NOW] {
                    let (mut found, mut extra) = (0.0, 0.0);
                    for seed in [11u32, 22, 33] {
                        let p = 60.0 / bpm;
                        let hits = Hits {
                            kicks: humanize(&grid(0.0, 20.0, p, &[0.0]), ms, seed),
                            claps: humanize(&grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]), ms, seed + 1),
                            hats: humanize(&grid(0.0, 20.0, p, &[p / 2.0]), ms, seed + 2),
                            bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
                            ..Hits::default()
                        };
                        let samples = render(20.0, &hits, db, 0.08, 0x3141_5926);
                        let s = score(&detect_with(&raw_bands(&samples), v), &hits.kicks, &hits.claps, 2.0, 20.0);
                        found += s.found / 3.0;
                        extra += s.extra / 3.0;
                    }
                    cells.push(format!("{:>3.0} % {:>4.1} x", found * 100.0, extra));
                }
                println!("four {bpm} ±{ms} ms {db:+} | {}", cells.join(" | "));
            }
        }
        for bpm in [85.0, 90.0] {
            for db in [0.0, -6.0] {
                let mut cells = Vec::new();
                for v in [OLD, FIX_A, NOW] {
                    let (mut found, mut extra) = (0.0, 0.0);
                    for seed in [11u32, 22, 33] {
                        let p = 60.0 / bpm;
                        let hits = Hits {
                            kicks: humanize(&grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 2.0 * p]), ms, seed),
                            snares: humanize(&grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]), ms, seed + 1),
                            hats: humanize(&grid(0.0, 20.0, p, &[0.0, 0.62 * p]), ms, seed + 2),
                            bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
                            ..Hits::default()
                        };
                        let samples = render(20.0, &hits, db, 0.08, 0x7777_1111);
                        let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
                        let s = score(&detect_with(&raw_bands(&samples), v), &main, &[], 2.0, 20.0);
                        found += s.found / 3.0;
                        extra += s.extra / 3.0;
                    }
                    cells.push(format!("{:>3.0} % {:>4.1} x", found * 100.0, extra));
                }
                println!("boom bap {bpm} ±{ms} ms {db:+} | {}", cells.join(" | "));
            }
        }
    }
}

/// Pop at 100–112 BPM, where the fix holds on the exact grid, with human timing: the snare laid
/// back by 15 or 30 ms (common in pop and hip-hop), or every hit up to ±10 / ±20 ms off. The
/// kick on the "and" of 3 and the snare on 4 then come more than 0.32 s apart now and then, and
/// the eighth note can become the period again. Old / (a) / now, held bass 0 dB, three seeds.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_pop_with_human_timing() {
    println!("track | old | (a) | now");
    for bpm in [100.0, 104.0, 108.0, 112.0] {
        for (label, late, ms) in [
            ("exact", 0.0, 0.0),
            ("snare +15 ms", 0.015, 0.0),
            ("snare +30 ms", 0.03, 0.0),
            ("±10 ms", 0.0, 10.0),
            ("±20 ms", 0.0, 20.0),
        ] {
            let mut cells = Vec::new();
            for v in [OLD, FIX_A, NOW] {
                let (mut found, mut extra) = (0.0, 0.0);
                for seed in [11u32, 22, 33] {
                    let mut hits = pop_hits(bpm, false);
                    hits.snares = hits.snares.iter().map(|t| t + late).collect();
                    if ms > 0.0 {
                        hits.kicks = humanize(&hits.kicks, ms, seed);
                        hits.snares = humanize(&hits.snares, ms, seed + 1);
                        hits.hats = humanize(&hits.hats, ms, seed + 2);
                    }
                    let samples = render(20.0, &hits, 0.0, 0.08, 0x2545_f491);
                    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
                    let s = score(&detect_with(&raw_bands(&samples), v), &main, &[], 2.0, 20.0);
                    found += s.found / 3.0;
                    extra += s.extra / 3.0;
                }
                cells.push(format!("{:>3.0} % {:>4.1} x", found * 100.0, extra));
            }
            println!("pop {bpm} {label} | {}", cells.join(" | "));
        }
    }
}

/// The cost per hop of the old and the new rules, in the same build: the copy with `OLD` and
/// `NOW` and the product detector, fed with the band levels of a pop track.
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn info_cost_old_and_new() {
    let (samples, _) = pop(100.0, 0.0, false, 0.08, 0x2545_f491);
    let raw = raw_bands(&samples);
    let dt = HOP as f32 / RATE as f32;
    let time = |f: &mut dyn FnMut() -> usize| {
        let mut best = f64::MAX;
        for _ in 0..20 {
            let start = Instant::now();
            std::hint::black_box(f());
            best = best.min(start.elapsed().as_secs_f64());
        }
        best / raw.len() as f64 * 1e9
    };
    for (label, v) in [("copy, old", OLD), ("copy, now", NOW)] {
        let ns = time(&mut || {
            let mut p = Proto::new(v);
            raw.iter().filter(|(_, b)| p.push(std::hint::black_box(b), dt).is_some()).count()
        });
        println!("{label}: {ns:.1} ns per hop");
    }
    let ns = time(&mut || {
        let mut d = OnsetDetector::default();
        raw.iter().filter(|(_, b)| d.push(std::hint::black_box(b), dt).is_some()).count()
    });
    println!("product: {ns:.1} ns per hop ({} hops of 21.3 ms)", raw.len());
}

// =============================================================================================
// Review phase 9, attempt 5 (docs/reviews/phase-9-attempt-5.md): the decision to keep
// `GRID_SNAP` at 75 ms and the corrected numbers of 44915bc. Everything above is
// `crates/fx/tests/review_p9a4.rs` unchanged. Run:
//
//   cp review-tests/phase-9-attempt-5.rs crates/fx/tests/review_p9a5.rs
//   cargo test --release -p tessera-fx --test review_p9a5 p9a5 -- --include-ignored --nocapture --test-threads 1
//   rm crates/fx/tests/review_p9a5.rs
// =============================================================================================

const SNAPS: [(&str, f32); 4] = [("75 (now)", 0.075), ("68", 0.068), ("65", 0.065), ("60", 0.06)];

fn snap_variant(snap: f32) -> Variant {
    Variant { snap, ..NOW }
}

/// Trap as `trap`, with every 808, clap and hat shifted by up to ±`ms` (seeded).
fn trap_human(bpm: f32, hat_amp: f32, roll: bool, ms: f32, seed: u32) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let p = 60.0 / bpm;
    let mut hat_offsets: Vec<f32> = (0..if roll { 12 } else { 16 }).map(|k| k as f32 * p / 4.0).collect();
    if roll {
        hat_offsets.extend((0..6).map(|k| 3.0 * p + k as f32 * p / 6.0));
    }
    let b808 = humanize(&grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 3.5 * p]), ms, seed);
    let claps = humanize(&grid(0.0, 20.0, 4.0 * p, &[2.0 * p]), ms, seed + 1);
    let hats = humanize(&grid(0.0, 20.0, 4.0 * p, &hat_offsets), ms, seed + 2);
    let mut noise = Noise::new(0x5151_7272);
    let n = (20.0 * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let high = noise.high();
            let h = since_last(&b808, t);
            0.55 * tr808(h, 43.65, 0.7)
                + 0.25 * kick(h, 0.05)
                + 0.3 * clap(since_last(&claps, t), high)
                + hat_amp * hat(since_last(&hats, t), high, 0.02)
                + 0.04 * pad(t)
        })
        .collect();
    (samples, b808, claps)
}

fn mean3(f: &dyn Fn(u32) -> Score) -> String {
    let (mut found, mut extra, mut bursts) = (0.0, 0.0, 0.0);
    for seed in [11u32, 22, 33] {
        let s = f(seed);
        found += s.found / 3.0;
        extra += s.extra / 3.0;
        bursts += s.bursts / 3.0;
    }
    format!("{:>3.0} % {:>4.1} x {:>4.1} b", found * 100.0, extra, bursts)
}

/// 1) The commit's own measurement (four on the floor, boom bap with human timing) for 75, 68,
/// 65 and 60 ms. 2) What the commit did not measure: pop 96–112 BPM with human timing (where
/// the hats must not pulse) and trap with and without the triplet roll with human timing (does
/// 60 ms still remove the roll, does 75 ms pulse at other tempos once the timing is loose?).
#[test]
#[ignore = "a measurement"]
fn info_p9a5_snap_variants_with_human_timing() {
    println!("track | {}", SNAPS.iter().map(|s| s.0).collect::<Vec<_>>().join(" | "));
    for ms in [0.0, 10.0, 20.0] {
        for bpm in [70.0, 80.0, 90.0, 95.0, 120.0] {
            for db in [0.0, -6.0] {
                let cells: Vec<String> = SNAPS
                    .iter()
                    .map(|(_, snap)| {
                        mean3(&|seed| {
                            let p = 60.0 / bpm;
                            let hits = Hits {
                                kicks: humanize(&grid(0.0, 20.0, p, &[0.0]), ms, seed),
                                claps: humanize(&grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]), ms, seed + 1),
                                hats: humanize(&grid(0.0, 20.0, p, &[p / 2.0]), ms, seed + 2),
                                bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
                                ..Hits::default()
                            };
                            let samples = render(20.0, &hits, db, 0.08, 0x3141_5926);
                            score(&detect_with(&raw_bands(&samples), snap_variant(*snap)), &hits.kicks, &hits.claps, 2.0, 20.0)
                        })
                    })
                    .collect();
                println!("four {bpm} ±{ms} {db:+} | {}", cells.join(" | "));
            }
        }
        for bpm in [85.0, 90.0] {
            for db in [0.0, -6.0] {
                let cells: Vec<String> = SNAPS
                    .iter()
                    .map(|(_, snap)| {
                        mean3(&|seed| {
                            let p = 60.0 / bpm;
                            let hits = Hits {
                                kicks: humanize(&grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 2.0 * p]), ms, seed),
                                snares: humanize(&grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]), ms, seed + 1),
                                hats: humanize(&grid(0.0, 20.0, p, &[0.0, 0.62 * p]), ms, seed + 2),
                                bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
                                ..Hits::default()
                            };
                            let samples = render(20.0, &hits, db, 0.08, 0x7777_1111);
                            let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
                            score(&detect_with(&raw_bands(&samples), snap_variant(*snap)), &main, &[], 2.0, 20.0)
                        })
                    })
                    .collect();
                println!("boom bap {bpm} ±{ms} {db:+} | {}", cells.join(" | "));
            }
        }
        for bpm in [96.0, 100.0, 104.0, 108.0, 112.0] {
            for db in [0.0, -6.0] {
                let cells: Vec<String> = SNAPS
                    .iter()
                    .map(|(_, snap)| {
                        mean3(&|seed| {
                            let mut hits = pop_hits(bpm, false);
                            if ms > 0.0 {
                                hits.kicks = humanize(&hits.kicks, ms, seed);
                                hits.snares = humanize(&hits.snares, ms, seed + 1);
                                hits.hats = humanize(&hits.hats, ms, seed + 2);
                            }
                            let samples = render(20.0, &hits, db, 0.08, 0x2545_f491);
                            let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
                            score(&detect_with(&raw_bands(&samples), snap_variant(*snap)), &main, &[], 2.0, 20.0)
                        })
                    })
                    .collect();
                println!("pop {bpm} ±{ms} {db:+} | {}", cells.join(" | "));
            }
        }
        for bpm in [120.0, 125.0, 130.0, 135.0, 140.0, 150.0, 160.0] {
            for roll in [false, true] {
                let cells: Vec<String> = SNAPS
                    .iter()
                    .map(|(_, snap)| {
                        mean3(&|seed| {
                            let (samples, b808, claps) = trap_human(bpm, 0.1, roll, ms, seed);
                            score(&detect_with(&raw_bands(&samples), snap_variant(*snap)), &b808, &claps, 2.0, 20.0)
                        })
                    })
                    .collect();
                println!("trap {bpm} roll {roll} ±{ms} | {}", cells.join(" | "));
            }
        }
    }
}

/// The corrected slow-pop numbers over the 12 variants (4 seeds x 3 hat levels) at 70-95 BPM:
/// all extra beats, those drawn at the default sensitivity (strength >= 0.25) and at 0.3
/// (>= 0.35), and the hits lost going from 0.5 to 0.3.
#[test]
#[ignore = "a measurement"]
fn info_p9a5_slow_pop_numbers_over_variants() {
    let drawn = |beats: &[(f32, f32)], main: &[f32], least: f32| {
        let near = |h: f32, b: f32| b >= h && b <= h + 0.1;
        let late: Vec<(f32, f32)> = beats.iter().copied().filter(|b| b.0 >= 2.0 && b.1 >= least).collect();
        let hits: Vec<f32> = main.iter().copied().filter(|t| *t >= 2.0 && *t < 19.8).collect();
        let found = hits.iter().filter(|h| late.iter().any(|b| near(**h, b.0))).count() as f32 / hits.len() as f32;
        let extra = late.iter().filter(|b| !main.iter().any(|h| near(*h, b.0))).count() as f32 * 10.0 / 18.0;
        (found, extra)
    };
    println!("track | extra all min/mean/max | drawn 0.5 min/mean/max | drawn 0.3 min/mean/max | hits lost 0.5 -> 0.3 (points) min/max");
    for eighth in [false, true] {
        for bpm in [70.0, 75.0, 80.0, 85.0, 90.0, 95.0, 98.0, 100.0, 120.0] {
            let mut rows = Vec::new();
            for seed in SEEDS {
                for hat_amp in [0.05, 0.08, 0.12] {
                    let (samples, main) = pop(bpm, 0.0, eighth, hat_amp, seed);
                    let beats = detect(&samples);
                    let (_, all) = drawn(&beats, &main, 0.0);
                    let (f5, e5) = drawn(&beats, &main, 0.25);
                    let (f3, e3) = drawn(&beats, &main, 0.35);
                    rows.push([all, e5, e3, (f5 - f3) * 100.0]);
                }
            }
            let stat = |k: usize| {
                let v: Vec<f32> = rows.iter().map(|r| r[k]).collect();
                let min = v.iter().copied().fold(f32::MAX, f32::min);
                let max = v.iter().copied().fold(f32::MIN, f32::max);
                (min, v.iter().sum::<f32>() / v.len() as f32, max)
            };
            let (a, b, c, d) = (stat(0), stat(1), stat(2), stat(3));
            println!(
                "pop {bpm} eighth bass {eighth} | {:.1}/{:.1}/{:.1} | {:.1}/{:.1}/{:.1} | {:.1}/{:.1}/{:.1} | {:.0}/{:.0}",
                a.0, a.1, a.2, b.0, b.1, b.2, c.0, c.1, c.2, d.0, d.2
            );
        }
    }
}

/// Teeth of `limit_p9v4_n1_*`: the same criteria applied to the copy with a wider `GRID_SNAP`
/// (85, 100 ms) and without it. Prints which cells would make the limit test fail.
#[test]
#[ignore = "a measurement"]
fn info_p9a5_the_limit_test_catches_a_wider_snap() {
    for (label, v) in [
        ("75 (now)", NOW),
        ("85", snap_variant(0.085)),
        ("100", snap_variant(0.1)),
        ("none (only (a))", FIX_A),
    ] {
        let mut fails = Vec::new();
        for bpm in [120.0, 125.0, 130.0, 135.0, 140.0, 145.0, 150.0] {
            for hat_amp in [0.05, 0.08, 0.1, 0.12] {
                let (samples, b808, claps) = trap(bpm, hat_amp, true);
                let s = score(&detect_with(&raw_bands(&samples), v), &b808, &claps, 2.0, 20.0);
                let most = if bpm == 130.0 && hat_amp >= 0.08 { 1.7 } else { 0.0 };
                if s.extra > most + 0.05 {
                    fails.push(format!("{bpm}/{hat_amp}: {:.1}", s.extra));
                }
            }
        }
        println!("snap {label}: {} failing cells {fails:?}", fails.len());
    }
}

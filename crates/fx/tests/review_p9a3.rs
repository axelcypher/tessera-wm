//! Tests of the review of phase 9, attempt 3 (`docs/reviews/phase-9-attempt-3.md`): the beat
//! grid of the onset detector (P9v2-N1) and the corner samples of the trace (P9v2-N2), adopted
//! from `review-tests/phase-9-attempt-3.rs` as an integration test of `tessera-fx` against its
//! public API and the public trace simulation of `tessera-config`
//! (`cargo test -p tessera-fx --test review_p9a3 -- --nocapture`, best with `--release`).
//!
//! `ok_*` tests check behaviour the review relies on. `info_*` tests print the measurements
//! quoted in the report.
//!
//! Added after the review: the review's `bug_*` tests became `p9v3_n1_*` and `p9v3_n2_*` once
//! the findings were fixed. `p9v3_n1_hats_do_not_pulse_on_the_grid` keeps the review's cases
//! that the fix reaches (pop at 100 and 108 BPM, the cut to 100 BPM after its first two seconds,
//! trap); `p9v3_n1_known_limits` bounds what is left (pop at 90 BPM, the first two seconds after
//! a cut).
//!
//! * The beat grid: tempo changes, breaks, fills, syncopated patterns with loud sixteenth hats,
//!   a tempo ramp and a long run (drift), each with a held bass so that the grid has work to do.
//!   Measured: the share of the main hits found, beats on no acceptable hit, bursts (two beats
//!   less than 0.2 s apart) and the beat rate.
//! * The trace: the ring budget with the corner samples for six monitor shapes (also rotated
//!   21:9 and 32:9), four speeds, seven directions, four dot positions and two beat rates; the
//!   spike heights and the largest gap between two points relative to the regular spacing.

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

use tessera_config::trace::{AudioInput, MAX_SAMPLES, Trace, TraceSettings, normal};
use tessera_config::widget::{TraceDirection, WallpaperWidget};
use tessera_fx::audio::Analyzer;

const RATE: u32 = 48_000;
const TAU: f32 = 2.0 * PI;

// ---------------------------------------------------------------------------------------------
// Synthetic music (the instruments of attempt 2)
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

/// The hits of a piece: kicks (with the low part), snares (with a 190 Hz body), claps and hats
/// (no low part), 808s.
#[derive(Default)]
struct Hits {
    kicks: Vec<f32>,
    snares: Vec<f32>,
    claps: Vec<f32>,
    hats: Vec<f32>,
    b808: Vec<f32>,
    /// Where the held bass changes its note (the bars).
    bars: Vec<f32>,
    /// A plucked bass on these hits instead of the held bass.
    plucks: Vec<f32>,
}

/// Renders `hits` over a held bass (0.3, a new note every bar, sidechained to the kicks or not),
/// with the kick `kick_db` against the bass, hats at `hat_amp` and a quiet pad.
fn render(secs: f32, hits: &Hits, kick_db: f32, sidechain: bool, hat_amp: f32, seed: u32) -> Vec<f32> {
    let kick_amp = 0.3 * 10f32.powf(kick_db / 20.0);
    let mut noise = Noise::new(seed);
    let n = (secs * RATE as f32) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (white, high) = (noise.white(), noise.high());
            let k = since_last(&hits.kicks, t);
            let duck = if sidechain && k >= 0.0 { 1.0 - 0.85 * (-k / 0.09).exp() } else { 1.0 };
            let bar = hits.bars.partition_point(|b| *b <= t);
            let root = [55.0, 55.0, 43.65, 49.0][bar % 4];
            kick_amp * kick(k, 0.15)
                + 0.45 * snare(since_last(&hits.snares, t), white)
                + 0.25 * clap(since_last(&hits.claps, t), high)
                + hat_amp * hat(since_last(&hits.hats, t), high, 0.05)
                + 0.5 * tr808(since_last(&hits.b808, t), 43.65, 0.6)
                + if hits.plucks.is_empty() {
                    0.3 * duck * held_bass(t, root)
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

/// The score of the beats between `from` and `to`.
#[derive(Debug, Clone, Copy)]
struct Score {
    /// Share of the main hits with a beat 0–100 ms after them.
    found: f32,
    /// Beats 0–100 ms after no acceptable hit (the main ones and `ok`), per 10 s.
    extra: f32,
    /// Two beats less than 0.2 s apart, per 10 s.
    bursts: f32,
    /// Beats per second.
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

fn show(label: &str, s: Score) {
    println!(
        "{label}: {:.0} % found, {:.1} extra / 10 s, {:.1} bursts / 10 s, {:.2} beats/s",
        s.found * 100.0,
        s.extra,
        s.bursts,
        s.rate
    );
}

// ---------------------------------------------------------------------------------------------
// The pieces
// ---------------------------------------------------------------------------------------------

/// Four on the floor at `bpm` from `from` to `to`: kicks, claps on 2 and 4, hats on the
/// off-beats.
fn four_on_the_floor(hits: &mut Hits, from: f32, to: f32, bpm: f32) {
    let p = 60.0 / bpm;
    hits.kicks.extend(grid(from, to, p, &[0.0]));
    hits.claps.extend(grid(from, to, 4.0 * p, &[p, 3.0 * p]));
    hits.hats.extend(grid(from, to, p, &[p / 2.0]));
    hits.bars.extend(grid(from, to, 4.0 * p, &[0.0]));
}

fn sorted(mut hits: Hits) -> Hits {
    for v in [&mut hits.kicks, &mut hits.snares, &mut hits.claps, &mut hits.hats, &mut hits.b808, &mut hits.bars] {
        v.sort_by(f32::total_cmp);
    }
    hits
}

/// A tempo change at 10 s from `a` to `b` BPM (a DJ cut), held bass, kick `db` to the bass.
fn tempo_change(a: f32, b: f32, db: f32) -> (Vec<f32>, Hits) {
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 10.0, a);
    four_on_the_floor(&mut hits, 10.0, 20.0, b);
    let hits = sorted(hits);
    (render(20.0, &hits, db, false, 0.08, 0x1357_9bdf), hits)
}

/// House at 128 with a break from 8 to 12 s: no kicks, but the claps on 2 and 4 and the
/// off-beat hats go on, over the held bass.
fn house_break(db: f32) -> (Vec<f32>, Hits) {
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 20.0, 128.0);
    hits.kicks.retain(|t| !(8.0..12.0).contains(t));
    let hits = sorted(hits);
    (render(20.0, &hits, db, false, 0.08, 0x2468_ace0), hits)
}

/// House at 128 with a snare fill in sixteenths over the last beat of every second bar and a
/// kick on every beat.
fn house_fills(db: f32) -> (Vec<f32>, Hits) {
    let p = 60.0 / 128.0;
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 20.0, 128.0);
    hits.snares = grid(0.0, 20.0, 8.0 * p, &[7.0 * p, 7.25 * p, 7.5 * p, 7.75 * p]);
    let hits = sorted(hits);
    (render(20.0, &hits, db, false, 0.08, 0x0f0f_1234), hits)
}

/// A breakbeat at 128: kicks on 1, the "a" of 1 (a dotted eighth later) and the "and" of 3,
/// snares on 2 and 4, loud closed hats in sixteenths.
fn breakbeat(db: f32) -> (Vec<f32>, Hits) {
    let p = 60.0 / 128.0;
    let hits = Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0, 0.75 * p, 2.5 * p]),
        snares: grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]),
        hats: grid(0.0, 20.0, p / 4.0, &[0.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    (render(20.0, &hits, db, false, 0.12, 0xbeef_cafe), hits)
}

/// Reggaeton (dembow) at 95: a kick on every beat, snares on the "a" of every beat and the
/// "and" of 2 and 4 (3-3-2), hats in sixteenths.
fn dembow(db: f32) -> (Vec<f32>, Hits) {
    let p = 60.0 / 95.0;
    let hits = Hits {
        kicks: grid(0.0, 20.0, p, &[0.0]),
        snares: grid(0.0, 20.0, 2.0 * p, &[0.75 * p, 1.5 * p]),
        hats: grid(0.0, 20.0, p / 4.0, &[0.0]),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        ..Hits::default()
    };
    (render(20.0, &hits, db, false, 0.08, 0x7777_1111), hits)
}

/// House at 128 whose held bass changes its note an eighth before the bar (a pushed bass), with
/// the kick `db` to the bass.
fn pushed_bass(db: f32) -> (Vec<f32>, Hits) {
    let p = 60.0 / 128.0;
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 20.0, 128.0);
    hits.bars = grid(0.0, 20.0, 4.0 * p, &[3.5 * p]);
    let hits = sorted(hits);
    (render(20.0, &hits, db, false, 0.08, 0x3141_5926), hits)
}

/// Pop or rock at `bpm`: kicks on 1, 3 and the "and" of 3, snares on 2 and 4, closed hats on
/// every eighth, and a held bass or (`eighth_bass`) a plucked bass on every eighth.
fn pop(bpm: f32, db: f32, eighth_bass: bool) -> (Vec<f32>, Hits) {
    let p = 60.0 / bpm;
    let eighths = grid(0.0, 20.0, p / 2.0, &[0.0]);
    let hits = Hits {
        kicks: grid(0.0, 20.0, 4.0 * p, &[0.0, 2.0 * p, 2.5 * p]),
        snares: grid(0.0, 20.0, 4.0 * p, &[p, 3.0 * p]),
        hats: eighths.clone(),
        bars: grid(0.0, 20.0, 4.0 * p, &[0.0]),
        plucks: if eighth_bass { eighths } else { Vec::new() },
        ..Hits::default()
    };
    (render(20.0, &hits, db, false, 0.08, 0x2545_f491), hits)
}

/// A tempo ramp (a DJ pitching up) from 120 to 132 BPM over 30 s, held bass.
fn ramp(db: f32) -> (Vec<f32>, Hits) {
    let mut kicks = Vec::new();
    let mut t = 0.0f32;
    while t < 30.0 {
        kicks.push(t);
        t += 60.0 / (120.0 + 12.0 * t / 30.0);
    }
    let hats = kicks.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect();
    let bars = kicks.iter().step_by(4).copied().collect();
    let hits = Hits { kicks, hats, bars, ..Hits::default() };
    (render(30.0, &hits, db, false, 0.08, 0x5151_7272), hits)
}

/// Four on the floor, then 10 s of half time (kicks on 1 and 3 only), then four on the floor.
fn half_time(db: f32) -> (Vec<f32>, Hits) {
    let p = 60.0 / 128.0;
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 30.0, 128.0);
    hits.kicks.retain(|t| !(10.0..20.0).contains(t) || ((t / p).round() as i64) % 2 == 0);
    let hits = sorted(hits);
    (render(30.0, &hits, db, false, 0.08, 0x0bad_cafe), hits)
}

/// Trap at 140 half time: 808s on 1, the "and" of 2 and 3.5, a clap without low part on 3,
/// sixteenth hats (as in attempt 2, without the triplet roll).
fn trap() -> (Vec<f32>, Hits) {
    let p = 60.0 / 140.0;
    let hits = Hits {
        b808: grid(0.0, 20.0, 4.0 * p, &[0.0, 1.5 * p, 3.5 * p]),
        claps: grid(0.0, 20.0, 4.0 * p, &[2.0 * p]),
        hats: grid(0.0, 20.0, p / 4.0, &[0.0]),
        ..Hits::default()
    };
    // No held bass in trap: the 808 is the bass.
    let mut noise = Noise::new(0x5151_7272);
    let n = (20.0 * RATE as f32) as usize;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let high = noise.high();
            let h = since_last(&hits.b808, t);
            0.55 * tr808(h, 43.65, 0.7)
                + 0.25 * kick(h, 0.05)
                + 0.3 * clap(since_last(&hits.claps, t), high)
                + 0.05 * hat(since_last(&hits.hats, t), high, 0.02)
                + 0.04 * pad(t)
        })
        .collect();
    (samples, hits)
}

// ---------------------------------------------------------------------------------------------
// The beat grid
// ---------------------------------------------------------------------------------------------

/// The beat grid after tempo changes, in breaks, with fills, syncopation and loud sixteenth
/// hats, a tempo ramp and a long run (printed; quoted in the report).
#[test]
fn info_the_beat_grid_in_hard_cases() {
    for db in [0.0, -6.0] {
        println!("--- kick {db:+} dB to the held bass ---");
        for (a, b) in [(128.0, 100.0), (100.0, 128.0), (128.0, 174.0), (128.0, 64.0)] {
            let (samples, hits) = tempo_change(a, b, db);
            let beats = detect(&samples);
            let ok = hits.claps.clone();
            show(&format!("tempo {a} -> {b}, before the cut (2-10 s)"), score(&beats, &hits.kicks, &ok, 2.0, 10.0));
            show(&format!("tempo {a} -> {b}, first 2 s after it"), score(&beats, &hits.kicks, &ok, 10.0, 12.0));
            show(&format!("tempo {a} -> {b}, then (12-20 s)"), score(&beats, &hits.kicks, &ok, 12.0, 20.0));
        }
        let (samples, hits) = house_break(db);
        let beats = detect(&samples);
        let in_break: Vec<String> =
            beats.iter().filter(|b| (8.0..12.0).contains(&b.0)).map(|b| format!("{:.2}", b.0)).collect();
        let on_hats = beats
            .iter()
            .filter(|b| (8.0..12.0).contains(&b.0) && hits.hats.iter().any(|h| b.0 >= *h && b.0 <= h + 0.1))
            .count();
        println!(
            "break 8-12 s (claps on 2 and 4, off-beat hats, held bass): beats at [{}], {on_hats} on hats",
            in_break.join(", ")
        );
        show("break: before (2-8 s)", score(&beats, &hits.kicks, &hits.claps, 2.0, 8.0));
        show("break: after it (12-20 s)", score(&beats, &hits.kicks, &hits.claps, 12.0, 20.0));
        let (samples, hits) = house_fills(db);
        let beats = detect(&samples);
        show("fills: sixteenth snares every 2 bars (ok = snares)", score(&beats, &hits.kicks, &hits.snares, 2.0, 20.0));
        let (samples, hits) = breakbeat(db);
        let beats = detect(&samples);
        let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
        show("breakbeat 128, dotted kick, loud sixteenth hats", score(&beats, &main, &[], 2.0, 20.0));
        let (samples, hits) = dembow(db);
        let beats = detect(&samples);
        let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
        show(
            "dembow 95 (3-3-2 snares), sixteenth hats (main = kicks and snares)",
            score(&beats, &main, &[], 2.0, 20.0),
        );
        show("dembow 95, kicks only", score(&beats, &hits.kicks, &hits.snares, 2.0, 20.0));
        let (samples, hits) = pushed_bass(db);
        let beats = detect(&samples);
        show(
            "house 128, bass note pushed an eighth before the bar (ok = bass)",
            score(&beats, &hits.kicks, &hits.bars, 2.0, 20.0),
        );
        show("house 128, the same, bass changes found", score(&beats, &hits.bars, &hits.kicks, 2.0, 20.0));
        let mut plain = Hits::default();
        four_on_the_floor(&mut plain, 0.0, 20.0, 128.0);
        let plain = sorted(plain);
        let beats = detect(&render(20.0, &plain, db, false, 0.08, 0x3141_5926));
        show("house 128, bass note on the bar (reference)", score(&beats, &plain.kicks, &plain.claps, 2.0, 20.0));
        let (samples, hits) = ramp(db);
        let beats = detect(&samples);
        show("ramp 120 -> 132 BPM over 30 s, 2-15 s", score(&beats, &hits.kicks, &[], 2.0, 15.0));
        show("ramp 120 -> 132 BPM over 30 s, 15-30 s", score(&beats, &hits.kicks, &[], 15.0, 30.0));
        let (samples, hits) = half_time(db);
        let beats = detect(&samples);
        show("half time 10-20 s: before", score(&beats, &hits.kicks, &hits.claps, 2.0, 10.0));
        show("half time 10-20 s: during", score(&beats, &hits.kicks, &hits.claps, 10.0, 20.0));
        show("half time 10-20 s: after", score(&beats, &hits.kicks, &hits.claps, 20.0, 30.0));
    }
    // Drift: 60 s of house with a held bass, kick -6 dB; the found share and the delay of the
    // beat after the kick early and late.
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 60.0, 128.0);
    let hits = sorted(hits);
    let beats = detect(&render(60.0, &hits, -6.0, false, 0.08, 0x2545_f491));
    for (from, to) in [(2.0, 20.0), (20.0, 40.0), (40.0, 60.0)] {
        let s = score(&beats, &hits.kicks, &hits.claps, from, to);
        let delays: Vec<f32> = beats
            .iter()
            .filter(|b| b.0 >= from && b.0 < to)
            .filter_map(|b| hits.kicks.iter().find(|k| b.0 >= **k && b.0 <= *k + 0.1).map(|k| b.0 - k))
            .collect();
        let mean = delays.iter().sum::<f32>() / delays.len().max(1) as f32;
        show(&format!("60 s house, held bass, kick -6 dB, {from}-{to} s (delay {:.0} ms)", mean * 1000.0), s);
    }
    let (samples, hits) = trap();
    let beats = detect(&samples);
    show("trap 140 (808s)", score(&beats, &hits.b808, &hits.claps, 2.0, 20.0));
    show("trap 140 (claps)", score(&beats, &hits.claps, &hits.b808, 2.0, 20.0));
}

/// Below about 111 BPM an eighth note lasts at least 0.27 s and counts as a beat period: once two
/// beats an eighth apart set it, the grid admits the off-beat hats (printed; quoted in the
/// report). Main hits are kicks and snares; hats and bass notes off them count as extra.
#[test]
fn info_eighth_note_grid_at_slow_tempos() {
    for bpm in [90.0, 100.0, 108.0, 120.0] {
        for (label, eighth_bass) in [("held bass", false), ("bass in eighths", true)] {
            let (samples, hits) = pop(bpm, 0.0, eighth_bass);
            let beats = detect(&samples);
            let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
            let s = score(&beats, &main, &[], 2.0, 20.0);
            let near = |list: &[f32], b: f32| list.iter().any(|h| b >= *h && b <= h + 0.1);
            let on_hats = beats
                .iter()
                .filter(|b| b.0 >= 2.0 && !near(&main, b.0) && near(&hits.hats, b.0))
                .map(|b| format!("{:.2}", b.0))
                .collect::<Vec<_>>();
            show(
                &format!("pop {bpm} BPM, hats on the eighths, {label} (extras on hats at [{}])", on_hats.join(", ")),
                s,
            );
        }
    }
}

/// The grid makes no bursts and no beats on nothing in a break (the claps on 2 and 4 pulse), with
/// fills and in half time, and no bursts after tempo changes (kick 0 dB to the held bass). It
/// does not drift: over 60 s the share found and the delay after the kick stay the same.
#[test]
fn ok_the_grid_survives_breaks_fills_half_time_and_tempo_changes() {
    // In the break the claps and the bass notes on the downbeat may pulse.
    let (samples, hits) = house_break(0.0);
    let ok = join(&[hits.claps.clone(), hits.bars.clone()]);
    let s = score(&detect(&samples), &hits.kicks, &ok, 2.0, 20.0);
    assert!(s.bursts == 0.0 && s.extra == 0.0 && s.found >= 0.75, "break: {s:?}");
    let (samples, hits) = house_fills(0.0);
    let s = score(&detect(&samples), &hits.kicks, &hits.snares, 2.0, 20.0);
    assert!(s.bursts == 0.0 && s.extra == 0.0 && s.found >= 0.7, "fills: {s:?}");
    let (samples, hits) = half_time(0.0);
    let s = score(&detect(&samples), &hits.kicks, &hits.claps, 2.0, 30.0);
    assert!(s.bursts == 0.0 && s.extra == 0.0 && s.found >= 0.7, "half time: {s:?}");
    for (a, b) in [(128.0, 100.0), (100.0, 128.0), (128.0, 174.0), (128.0, 64.0)] {
        let (samples, hits) = tempo_change(a, b, 0.0);
        let s = score(&detect(&samples), &hits.kicks, &hits.claps, 2.0, 20.0);
        assert!(s.bursts == 0.0, "tempo {a} -> {b}: {s:?}");
    }
    let mut hits = Hits::default();
    four_on_the_floor(&mut hits, 0.0, 60.0, 128.0);
    let hits = sorted(hits);
    let beats = detect(&render(60.0, &hits, -6.0, false, 0.08, 0x2545_f491));
    let early = score(&beats, &hits.kicks, &hits.claps, 2.0, 20.0);
    let late = score(&beats, &hits.kicks, &hits.claps, 40.0, 60.0);
    assert!((early.found - late.found).abs() < 0.1 && late.extra == 0.0, "{early:?} {late:?}");
}

/// P9v3-N1: at 100 and 108 BPM a kick on the "and", taken for being 1.5 times stronger, made the
/// eighth note the beat period, and the off-beat hats on that grid pulsed about once a bar
/// (2.8 and 1.1 per 10 s); after a cut from 128 to 100 BPM they did too (2.5 per 10 s from the
/// third second on). In trap a hat a sixteenth before the 808 counted as on the grid and pulsed
/// right before it (1.7 extra beats and bursts per 10 s). Now such a beat sets no period, and an
/// onset without a bass part must be within 75 ms of the grid: no extra beats, and still more
/// hits found than before the grid (`bf53964^`: pop 72 and 75 %, the cut 54 %, trap 68 %).
#[test]
fn p9v3_n1_hats_do_not_pulse_on_the_grid() {
    for bpm in [100.0, 108.0] {
        for db in [0.0, -6.0] {
            let (samples, hits) = pop(bpm, db, false);
            let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
            let s = score(&detect(&samples), &main, &[], 2.0, 20.0);
            let least = if db == 0.0 { 0.75 } else { 0.65 };
            assert!(s.extra == 0.0 && s.found >= least, "pop {bpm} BPM, kick {db} dB: {s:?}");
        }
    }
    let (samples, hits) = tempo_change(128.0, 100.0, 0.0);
    let s = score(&detect(&samples), &hits.kicks, &hits.claps, 12.0, 20.0);
    assert!(s.extra == 0.0 && s.found >= 0.6, "tempo 128 -> 100: {s:?}");
    let (samples, hits) = trap();
    let s = score(&detect(&samples), &hits.b808, &hits.claps, 2.0, 20.0);
    assert!(s.extra == 0.0 && s.bursts == 0.0 && s.found >= 0.65, "trap: {s:?}");
}

/// P9v3-N1, what is left: below about 100 BPM two hits an eighth apart (the kick on the "and" of
/// 3 and the snare on 4) are further apart than the refractory time and make the eighth note the
/// period; an off-beat hat then pulses about once a bar (pop at 90 BPM: 3.3 per 10 s, as before
/// the fix). In the first two seconds after a cut one beat may land on a hat of the new tempo.
/// Both stay bounded.
#[test]
fn p9v3_n1_known_limits_stay_bounded() {
    let (samples, hits) = pop(90.0, 0.0, false);
    let main = join(&[hits.kicks.clone(), hits.snares.clone()]);
    let s = score(&detect(&samples), &main, &[], 2.0, 20.0);
    assert!(s.extra <= 4.0 && s.bursts == 0.0 && s.found >= 0.9, "pop 90 BPM: {s:?}");
    for (a, b) in [(128.0, 100.0), (100.0, 128.0)] {
        let (samples, hits) = tempo_change(a, b, 0.0);
        let s = score(&detect(&samples), &hits.kicks, &hits.claps, 10.0, 12.0);
        // 5 per 10 s in these two seconds: one beat.
        assert!(s.extra <= 5.0 && s.bursts == 0.0, "tempo {a} -> {b}: {s:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// The trace: corner samples and the ring budget
// ---------------------------------------------------------------------------------------------

const MONITORS: [(&str, [f32; 2]); 6] = [
    ("1920x1080", [1920.0, 1080.0]),
    ("1080x1920", [1080.0, 1920.0]),
    ("3440x1440", [3440.0, 1440.0]),
    ("1440x3440", [1440.0, 3440.0]),
    ("5120x1440", [5120.0, 1440.0]),
    ("1440x5120", [1440.0, 5120.0]),
];

/// The lifetime of a sample (the trace's `max_age`) and the regular interval (`interval`).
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
    // The trace keeps 16 samples of the budget in reserve (8 before P9v3-N2).
    (max_age, base.max(max_age / (MAX_SAMPLES - 16) as f32))
}

struct Run {
    /// The most samples at any time.
    most: usize,
    /// The oldest point of the line lies on the monitor after a whole lifetime of music.
    cut: bool,
    /// The spike tops (relative to the amplitude), newest first.
    tops: Vec<f32>,
    /// The largest distance of two neighbouring points along the line, in regular spacings.
    widest: f32,
}

/// Runs a trace with full-strength beats every `beat` seconds (in frames of 50 ms, the longest
/// sub-step) for a whole lifetime and a little more.
fn run(size: [f32; 2], speed: f32, angle: f32, position: [f32; 2], beat: f32) -> Option<Run> {
    let w = WallpaperWidget {
        speed,
        position: Some(position),
        direction: TraceDirection::Degrees(angle),
        jitter: 0.0,
        sensitivity: 0.5,
        ..WallpaperWidget::default()
    };
    let settings = TraceSettings::from_widget(&w);
    let (max_age, interval) = lifetime_and_interval(&settings, size);
    let a = [settings.position[0] * size[0], settings.position[1] * size[1]];
    // Lines that never cross the monitor are of no interest.
    let crosses = (0..=200).any(|k| {
        let d = k as f32 / 200.0 * max_age * speed * size[0];
        let p = [a[0] + settings.direction[0] * d, a[1] + settings.direction[1] * d];
        p[0] >= 0.0 && p[0] <= size[0] && p[1] >= 0.0 && p[1] <= size[1]
    });
    if !crosses || max_age > 900.0 {
        return None;
    }
    let mut trace = Trace::new(settings);
    let dt = 0.05f32;
    let (mut beats, mut next) = (0u32, 0.2f32);
    let mut most = 0;
    let secs = max_age * 1.05 + 2.0;
    let mut t = 0.0f32;
    while t < secs {
        t += dt;
        if t >= next {
            beats += 1;
            next += beat;
        }
        trace.step(dt, &AudioInput { level: 0.7, raw_level: 0.6, beats, beat: 1.0, ..AudioInput::default() }, size);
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

const ANGLES: [f32; 7] = [0.0, 45.0, 90.0, 120.0, 180.0, 270.0, 315.0];
const POSITIONS: [[f32; 2]; 4] = [[0.5, 0.5], [1.0, 0.5], [1.5, 1.5], [-0.5, -0.5]];

/// The ring budget with the corner samples: for every monitor shape, speed, direction and dot
/// position, at 2 and 4 beats per second (the most the detector keeps up: a beat period of at
/// least 0.27 s, less 12 %), the most samples, whether the line is cut on the monitor, the spike
/// heights and the widest gap between two points (printed per monitor and speed).
#[test]
fn info_ring_budget_with_corner_samples() {
    for beat in [0.5f32, 0.25] {
        println!("--- a beat every {beat} s ---");
        for (name, size) in MONITORS {
            for speed in [0.01f32, 0.05, 0.2, 2.0] {
                let (mut n, mut most, mut cut, mut widest) = (0, 0, 0, 0.0f32);
                let (mut low, mut high) = (f32::MAX, 0.0f32);
                let mut longest = 0.0f32;
                for angle in ANGLES {
                    for position in POSITIONS {
                        let Some(r) = run(size, speed, angle, position, beat) else { continue };
                        n += 1;
                        most = most.max(r.most);
                        cut += usize::from(r.cut);
                        widest = widest.max(r.widest);
                        for t in &r.tops {
                            low = low.min(*t);
                            high = high.max(*t);
                        }
                        let w = WallpaperWidget {
                            speed,
                            position: Some(position),
                            direction: TraceDirection::Degrees(angle),
                            ..WallpaperWidget::default()
                        };
                        longest = longest.max(lifetime_and_interval(&TraceSettings::from_widget(&w), size).1);
                    }
                }
                println!(
                    "{name}, speed {speed}: {n} lines, interval up to {:.1} ms, most {most} samples, {cut} cut, \
                     spikes {low:.3}-{high:.3}, widest gap {widest:.2} spacings",
                    longest * 1000.0
                );
            }
        }
    }
}

/// With the corner samples the ring holds and the line runs out over the edge for every monitor
/// up to a rotated 21:9 one at two beats per second, the spikes have their full height, and no
/// gap between two points is wider than four regular spacings.
#[test]
fn ok_the_corner_samples_keep_the_budget_and_the_spikes() {
    for (name, size) in &MONITORS[..4] {
        for speed in [0.01f32, 0.2, 2.0] {
            for angle in ANGLES {
                for position in POSITIONS {
                    let Some(r) = run(*size, speed, angle, position, 0.5) else { continue };
                    let w = WallpaperWidget {
                        speed,
                        position: Some(position),
                        direction: TraceDirection::Degrees(angle),
                        ..WallpaperWidget::default()
                    };
                    let short = lifetime_and_interval(&TraceSettings::from_widget(&w), *size).0 < 1.0;
                    let label = format!("{name}, speed {speed}, {angle}°, {position:?}");
                    assert!(r.most <= MAX_SAMPLES && !r.cut, "{label}: {} samples, cut {}", r.most, r.cut);
                    assert!(short || !r.tops.is_empty(), "{label}: no spikes");
                    assert!(r.tops.iter().all(|t| (t - 1.0).abs() < 0.005), "{label}: {:?}", r.tops);
                    assert!(r.widest < 4.0, "{label}: gap of {} spacings", r.widest);
                }
            }
        }
    }
}

/// P9v3-N2: on a rotated 32:9 monitor with the dot outside it and the lowest speed, four beats a
/// second made more corner samples than regular ones: the ring overflowed and the line ended on
/// the monitor. The corner samples now run at most a few intervals ahead of the regular ones:
/// the line runs out over the edge as with fewer beats, also at 6.7 beats a second (one per
/// 0.15 s, the shortest interval between beats of similar strength), and the spikes keep their
/// full height.
#[test]
fn p9v3_n2_corner_samples_keep_the_ring_budget() {
    let size = [1440.0, 5120.0];
    for (angle, position) in [(107.0f32, [1.5f32, 1.5f32]), (90.0, [0.5, 1.5])] {
        for beat in [0.25f32, 0.15] {
            let r = run(size, 0.01, angle, position, beat).expect("the line crosses the monitor");
            let label = format!("{angle}°, {position:?}, a beat every {beat} s");
            assert!(r.most < MAX_SAMPLES && !r.cut, "{label}: {} samples, cut {}", r.most, r.cut);
            assert!(!r.tops.is_empty() && r.tops.iter().all(|t| (t - 1.0).abs() < 0.005), "{label}: {:?}", r.tops);
            assert!(r.widest < 4.0, "{label}: gap of {} spacings", r.widest);
        }
    }
}

/// Where the budget did not hold (P9v3-N2): a rotated 32:9 monitor, the dot far outside, the
/// lowest speed, the line towards the far corner. The regular interval is about 70 ms, so four
/// corners per beat at four beats per second (16 per second) outnumber the regular samples (14
/// per second); every corner pushed the next regular sample back by a whole interval, the ring
/// filled up and the oldest visible points were dropped: the line ended on the monitor. Now a
/// corner takes a sample only while it runs at most a few intervals ahead.
#[test]
fn info_corners_outnumber_the_regular_samples() {
    for (name, size) in [MONITORS[1], MONITORS[3], MONITORS[5]] {
        for (angle, position) in [(107.0f32, [1.5f32, 1.5f32]), (253.0, [1.5, -0.5]), (90.0, [0.5, 1.5])] {
            for beat in [0.5f32, 0.33, 0.27, 0.25] {
                let Some(r) = run(size, 0.01, angle, position, beat) else { continue };
                let w = WallpaperWidget {
                    speed: 0.01,
                    position: Some(position),
                    direction: TraceDirection::Degrees(angle),
                    ..WallpaperWidget::default()
                };
                let (life, interval) = lifetime_and_interval(&TraceSettings::from_widget(&w), size);
                println!(
                    "{name}, {angle}°, dot {position:?}, beat every {beat} s: lifetime {life:.0} s, interval \
                     {:.1} ms, most {} samples, cut {}",
                    interval * 1000.0,
                    r.most,
                    r.cut
                );
            }
        }
    }
}

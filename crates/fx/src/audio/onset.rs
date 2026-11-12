//! Beat (onset) detection on the band levels of the analysis: a log spectral flux with an
//! adaptive threshold, peak picking and two cheap rules that favour the beat over other onsets.
//!
//! Per analysis hop the rise of every band level (in the dB scale of the analysis, before the
//! auto gain) over the higher of its two previous levels is summed, the low bands (40–260 Hz)
//! counting twice: a beat makes many bands jump at once, while the random ups and downs of a
//! steady sound are small and rarely beat both previous hops (rises of about 5 dB or less are
//! ignored). An onset is a peak of this flux above the running mean of the flux plus a multiple
//! of its running deviation (and an absolute minimum). It is reported one hop late, at its
//! peak. The strength of an onset is its flux relative to the strongest of the last seconds.
//!
//! To be a beat rather than any onset:
//!
//! * The low bands must rise by themselves (`MIN_LOW_RISE`): a kick drum or a bass note
//!   counts; a hi-hat, a clap or a hiss alone does not. Exception: on a confirmed beat grid
//!   (one to four beat periods after the last beat, where an onset has come before, and at most
//!   `GRID_SNAP` off it) any onset counts, so that a kick drum under a held bass is not lost.
//! * After an onset, the next one within `REFRACTORY` (0.32 s) needs 1.5 times its flux,
//!   unless it comes one beat period (at least `MIN_BEAT_PERIOD`) after it. Onsets closer
//!   than [`MIN_INTERVAL`] need the same. Such a beat is a hit between two beats (a kick drum on
//!   the "and"): it sets no beat period.
//! * A stronger onset with a bass part soon after a beat makes no beat but moves the beat
//!   phase to itself.
//!
//! This is still an onset detector, not a tempo tracker. Speech with a voiced, low-pitched
//! sound makes pulses on some syllables (about 0.5 to 2.5 per second instead of 3 to 3.5). A
//! kick drum under a held bass line is missed now and then (in synthetic tests 10 to 40 %),
//! because it hardly raises the levels of the low bands. An off-beat bass as strong as the kick
//! can take the beat, and a hit shortly before the downbeat takes its place. Below about
//! 100 BPM two hits an eighth note apart (a kick drum on the "and" of 3 and the snare on 4) are
//! further apart than `REFRACTORY` and make the eighth note the beat period: an off-beat
//! hi-hat on that grid then pulses now and then (in synthetic pop at 70–95 BPM about 2 to 9
//! times in 10 s, depending on the hi-hats; these beats are weak).

use super::analysis::BANDS;

/// Shortest time between two onsets of similar strength, in seconds (a 16th note at 100 BPM).
pub const MIN_INTERVAL: f32 = 0.15;
/// Time constant of the running mean and deviation of the flux.
const STATS_SECONDS: f32 = 1.0;
/// How many deviations above the mean an onset needs.
const DEVIATIONS: f32 = 3.0;
/// The least flux above the mean an onset needs (a sum of band rises; 1.0 = one band rising by
/// the whole 60 dB range).
const MIN_RISE: f32 = 0.5;
/// Release time constant of the strongest flux.
const PEAK_RELEASE_SECONDS: f32 = 4.0;
/// The strongest flux never falls below this (quiet music does not make every onset strong).
const MIN_PEAK: f32 = 1.0;
/// Rises up to this much per band (about 5 dB) are ignored: the levels of a steady sound jitter
/// by that much from hop to hop.
const DEADZONE: f32 = 0.08;
/// Bands below this sum count as silence.
const SILENT_SUM: f32 = 0.05;
/// Number of low bands (40–260 Hz: kick drums, bass notes) that count more.
const LOW_BANDS: usize = 5;
/// Weight of the low bands.
const LOW_WEIGHT: f32 = 2.0;
/// The least rise of the low bands an onset needs (their unweighted sum beyond the dead zone,
/// 0.05 = 3 dB): a beat moves the bass; a hi-hat, a clap or a hiss alone does not (but on a
/// confirmed beat grid).
const MIN_LOW_RISE: f32 = 0.05;
/// After an onset, the next one within this time needs [`REFRACTORY_GAIN`] times its flux,
/// unless it comes on the beat period seen before ([`TEMPO_TOLERANCE`], [`MIN_BEAT_PERIOD`]).
/// Off-beat hi-hats and most syllables of speech come sooner than this after the previous
/// onset.
const REFRACTORY: f32 = 0.32;
/// See [`REFRACTORY`].
const REFRACTORY_GAIN: f32 = 1.5;
/// An interval within this fraction of the last beat period counts as on the beat.
const TEMPO_TOLERANCE: f32 = 0.12;
/// An onset without a bass part counts as on the beat grid only this close to it, in seconds
/// (and within [`TEMPO_TOLERANCE`]). With a long beat period the tolerance alone reaches a
/// hi-hat a sixteenth before the beat (trap at 140 BPM: 107 ms, 85 ms after the hop
/// rounding); a kick drum under a held bass comes within 65 ms in synthetic tests. Distances
/// are whole hops (21.3 ms at 48 kHz), so every value from 64 to 85 ms acts alike at 48 kHz.
/// 60 ms would be a trade-off, measured in `tests/review_p9a4.rs`
/// (`info_human_timing_snap_variants`): it excludes the last hat of a triplet roll before the
/// downbeat (130 BPM: 3 hops early, 1.7 extra beats per 10 s) and halves the few extra beats of
/// trap with human timing (0–0.9 per 10 s), but misses kicks with loose (±20 ms) timing at slow
/// tempos (up to 7 percentage points). Kept at 75 ms for the kicks; pinned by
/// `limit_grid_snap_lies_between_75_and_80_ms`.
const GRID_SNAP: f32 = 0.075;
/// The shortest interval that counts as a beat period for [`REFRACTORY`] and the beat grid, in
/// seconds (about 220 BPM). It excludes eighth notes only above about 110 BPM.
const MIN_BEAT_PERIOD: f32 = 0.27;

/// Streaming onset detector, fed once per analysis hop.
#[derive(Debug, Clone)]
pub struct OnsetDetector {
    prev: [[f32; BANDS]; 2],
    mean: f32,
    deviation: f32,
    peak: f32,
    /// The flux of an onset that may still grow at the next hop.
    candidate: Option<f32>,
    since: f32,
    /// The flux of the last onset.
    last: f32,
    /// The interval between the last two onsets (the beat period, roughly).
    period: f32,
    /// The beat grid is confirmed: the last beat, or an onset after it, came a whole number of
    /// beat periods after the beat before.
    steady: bool,
}

impl Default for OnsetDetector {
    fn default() -> Self {
        Self {
            prev: [[0.0; BANDS]; 2],
            mean: 0.0,
            deviation: 0.0,
            peak: MIN_PEAK,
            candidate: None,
            since: MIN_INTERVAL,
            last: 0.0,
            period: 0.0,
            steady: false,
        }
    }
}

impl OnsetDetector {
    /// Feeds the band levels of one hop (`0..=1` over the dB range of the analysis, before the
    /// auto gain), `dt` seconds after the previous hop. Returns the strength (`0..=1`) of an
    /// onset that peaked at the previous hop.
    pub fn push(&mut self, bands: &[f32; BANDS], dt: f32) -> Option<f32> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.since = (self.since + dt).min(60.0);
        let silent = bands.iter().sum::<f32>() < SILENT_SUM;
        let rise = |k: usize| (bands[k] - self.prev[0][k].max(self.prev[1][k]) - DEADZONE).max(0.0);
        let (low, high): (f32, f32) =
            if silent { (0.0, 0.0) } else { ((0..LOW_BANDS).map(rise).sum(), (LOW_BANDS..BANDS).map(rise).sum()) };
        let flux = LOW_WEIGHT * low + high;
        self.prev = [*bands, self.prev[0]];
        self.peak = (self.peak * (-dt / PEAK_RELEASE_SECONDS).exp()).max(MIN_PEAK);

        // An onset that stopped growing is reported.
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
        let threshold = self.mean + (DEVIATIONS * self.deviation).max(MIN_RISE);
        // Whether the last beat was `m` beat periods ago, within the tolerance. Only a beat
        // period counts, not the interval of eighth notes: two onsets an eighth apart would
        // otherwise lock the beat to twice the tempo.
        let beat_period = self.period >= MIN_BEAT_PERIOD && self.since >= MIN_INTERVAL;
        let within = |m: f32, tolerance: f32| beat_period && (self.since - m * self.period).abs() <= tolerance;
        let near = |m: f32| within(m, TEMPO_TOLERANCE * self.period);
        // Soon after an onset only a clearly stronger one counts, or one on the beat period.
        let on_tempo = near(1.0);
        // On the beat grid, also after up to three missed beats.
        let skipped = near(2.0) || near(3.0) || near(4.0);
        let on_grid = on_tempo || skipped;
        let snap = (TEMPO_TOLERANCE * self.period).min(GRID_SNAP);
        let snapped = within(1.0, snap) || within(2.0, snap) || within(3.0, snap) || within(4.0, snap);
        // Within the refractory time only for being clearly stronger.
        let early = self.since < REFRACTORY && !on_tempo;
        let free = !early || flux >= REFRACTORY_GAIN * self.last;
        let onset = found.is_none() && self.candidate.is_none() && flux > threshold;
        // On a confirmed beat grid the low bands need not rise: a kick drum under a held bass
        // hardly moves them.
        if onset && (low >= MIN_LOW_RISE || (snapped && self.steady)) && free {
            self.candidate = Some(flux);
            self.steady = on_grid;
            // Missed beats in between keep the period. An early beat sets none: it is a hit
            // between two beats (a kick drum on the "and"), and its interval would make the
            // eighth note the period, with the off-beat hi-hats on the grid.
            if !skipped {
                self.period = if self.since < 2.0 && !early { self.since } else { 0.0 };
            }
            self.since = 0.0;
        } else if onset && low >= MIN_LOW_RISE && self.since >= MIN_INTERVAL && flux > self.last {
            // A stronger onset soon after the last beat makes no pulse, but the beat moves here:
            // the line does not stay on an off-beat bass once the kick drum is the stronger one.
            self.since = 0.0;
            self.last = flux;
            self.steady = false;
        } else if onset && on_grid {
            // Any onset on the grid confirms it (a kick drum under a held bass, a clap).
            self.steady = true;
        }
        // Onsets themselves do not raise the threshold much.
        let k = 1.0 - (-dt / STATS_SECONDS).exp();
        let sample = flux.min(threshold);
        self.mean += (sample - self.mean) * k;
        self.deviation += ((sample - self.mean).abs() - self.deviation) * k;
        found
    }

    /// Nothing but silence for `dt` seconds (the analysis skips silent hops): the next sound
    /// rises from nothing.
    pub fn silence(&mut self, dt: f32) {
        let silent = [0.0; BANDS];
        let _ = self.push(&silent, dt);
    }
}

/// The parts of the spectrum that [`BandOnsets`] watches, as ranges of the 16 bands: bass
/// (40–260 Hz), mid (260 Hz–3.6 kHz) and treble (3.6–16 kHz), like the summaries of the
/// analysis.
pub const BAND_GROUPS: [std::ops::Range<usize>; 3] = [0..5, 5..12, 12..16];
/// Shortest time between two onsets of a part, in seconds. Counted in whole hops, that is 4 hops
/// (85 ms at 48 kHz): sixteenth notes up to about 175 BPM.
pub const BAND_MIN_INTERVAL: f32 = 0.07;
/// The dead zone of a band is this divided by the square root of its number of FFT bins, at
/// least [`BAND_MIN_DEADZONE`]. The level of a band of few bins jitters a lot from hop to hop
/// in a steady noise (one bin: about ±5 dB), of a wide band hardly: a narrow bass band of a
/// noise must rise by about 12 dB to count, a treble band by about 1.2 dB.
const BAND_NOISE: f32 = 0.2;
/// Bands this far below the loudest band of the hop (30 dB) do not count: what rises there is
/// the leakage of a loud sound in another part of the spectrum (the window of the FFT spreads
/// every hit a little over all bands), not an instrument of its own.
const BAND_RANGE: f32 = 0.5;
/// The least dead zone of a band (about 1.2 dB).
const BAND_MIN_DEADZONE: f32 = 0.02;
/// How many deviations above the mean an onset of a part needs.
const BAND_DEVIATIONS: f32 = 3.0;
/// The least flux above the mean an onset of a part needs (the mean rise of its bands beyond
/// their dead zones; 0.02 = 1.2 dB).
const BAND_MIN_RISE: f32 = 0.02;
/// The strongest flux of a part never falls below this.
const BAND_MIN_PEAK: f32 = 0.08;

/// The power of a band level (`0..=1` over -60..0 dB), relative to full scale.
fn power(level: f32) -> f32 {
    10f32.powf(6.0 * (level.clamp(0.0, 1.0) - 1.0))
}

/// The band level of a power ([`power`] reversed).
fn unit(power: f32) -> f32 {
    (power.max(1.0e-6).log10() / 6.0 + 1.0).clamp(0.0, 1.0)
}

/// The state of one part of the spectrum in [`BandOnsets`].
#[derive(Debug, Clone)]
struct Part {
    mean: f32,
    deviation: f32,
    peak: f32,
    candidate: Option<f32>,
    since: f32,
}

impl Default for Part {
    fn default() -> Self {
        Self { mean: 0.0, deviation: 0.0, peak: BAND_MIN_PEAK, candidate: None, since: BAND_MIN_INTERVAL }
    }
}

impl Part {
    /// One hop with the flux `flux`, `dt` seconds after the previous one; the strength of an
    /// onset that peaked at the previous hop.
    fn push(&mut self, flux: f32, dt: f32) -> Option<f32> {
        self.since = (self.since + dt).min(60.0);
        self.peak = (self.peak * (-dt / PEAK_RELEASE_SECONDS).exp()).max(BAND_MIN_PEAK);
        let mut found = None;
        if let Some(c) = self.candidate {
            if flux > c {
                self.candidate = Some(flux);
            } else {
                self.candidate = None;
                self.peak = self.peak.max(c);
                found = Some((c / self.peak).clamp(0.0, 1.0));
            }
        }
        let threshold = self.mean + (BAND_DEVIATIONS * self.deviation).max(BAND_MIN_RISE);
        if found.is_none() && self.candidate.is_none() && flux > threshold && self.since >= BAND_MIN_INTERVAL {
            self.candidate = Some(flux);
            self.since = 0.0;
        }
        // Onsets themselves do not raise the threshold much.
        let k = 1.0 - (-dt / STATS_SECONDS).exp();
        let sample = flux.min(threshold);
        self.mean += (sample - self.mean) * k;
        self.deviation += ((sample - self.mean).abs() - self.deviation) * k;
        found
    }
}

/// Onset detection in the bass, the mids and the treble, for the `band` of the audio trace
/// widget. The flux of a part is the mean rise of its bands (in the dB scale of the analysis,
/// before the smoothing and the auto gain) over the higher of their two previous levels. A band
/// counts only the power it gained beyond what its two neighbours lost (energy that moves to
/// the next band, a tone with vibrato at a band edge or a gliding bass, is no onset), beyond a
/// dead zone that grows for narrow bands ([`BAND_NOISE`], so that the jitter of a steady noise
/// does not count); bands far below the loudest one ([`BAND_RANGE`]) do not count. An onset is
/// a peak of this flux above its running mean plus [`BAND_DEVIATIONS`] running deviations (and
/// at least [`BAND_MIN_RISE`]), at most one per [`BAND_MIN_INTERVAL`]; it is reported one hop
/// late, at its peak, with its flux relative to the strongest of the part in the last seconds
/// as strength.
///
/// Unlike [`OnsetDetector`] there are no rules for the beat: every clear rise of the part
/// counts. In the bass that is a kick drum (also under a held bass note) or a bass note that
/// rises clearly; in the mids a snare drum, a clap, a syllable, but also the click of a kick
/// drum or a hi-hat that reaches down into the mids; in the treble the hi-hats (and the noise of
/// a snare drum). The strength is relative to the strongest onset of the part, which a snare
/// drum together with a hi-hat often sets: soft hi-hats then come out weak and need a higher
/// `sensitivity` of the widget. Working on the levels before the smoothing, it is not blinded
/// by the slow decay of the band levels (a hi-hat right after a snare drum).
#[derive(Debug, Clone)]
pub struct BandOnsets {
    /// The dead zone of every band.
    deadzone: [f32; BANDS],
    prev: [[f32; BANDS]; 2],
    parts: [Part; 3],
}

impl BandOnsets {
    /// A detector for bands of `bins[k]` FFT bins each.
    #[must_use]
    pub fn new(bins: [usize; BANDS]) -> Self {
        let deadzone = bins.map(|n| (BAND_NOISE / (n.max(1) as f32).sqrt()).max(BAND_MIN_DEADZONE));
        Self { deadzone, prev: [[0.0; BANDS]; 2], parts: Default::default() }
    }

    /// Feeds the band levels of one hop (`0..=1` over the dB range of the analysis, before the
    /// auto gain), `dt` seconds after the previous hop. Returns per part (bass, mid, treble) the
    /// strength (`0..=1`) of an onset that peaked at the previous hop.
    pub fn push(&mut self, bands: &[f32; BANDS], dt: f32) -> [Option<f32>; 3] {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let floor = bands.iter().copied().fold(0.0f32, f32::max) - BAND_RANGE;
        // The rise of every band over the higher of its two previous levels, counting only the
        // power it gained beyond what its neighbours lost: energy that merely moves to the next
        // band (a tone with vibrato at a band edge, a gliding bass) is no onset.
        let reference: [f32; BANDS] = std::array::from_fn(|k| self.prev[0][k].max(self.prev[1][k]));
        let lost: [f32; BANDS] = std::array::from_fn(|k| (power(reference[k]) - power(bands[k])).max(0.0));
        let rise: [f32; BANDS] = std::array::from_fn(|k| {
            let neighbours = if k > 0 { lost[k - 1] } else { 0.0 } + if k + 1 < BANDS { lost[k + 1] } else { 0.0 };
            let gained = (power(bands[k]) - power(reference[k]) - neighbours).max(0.0);
            (unit(power(reference[k]) + gained) - reference[k] - self.deadzone[k]).max(0.0)
        });
        let flux = BAND_GROUPS.map(|group| {
            let n = group.len().max(1) as f32;
            if group.clone().map(|k| bands[k]).sum::<f32>() < SILENT_SUM {
                return 0.0;
            }
            group.filter(|&k| bands[k] >= floor).map(|k| rise[k]).sum::<f32>() / n
        });
        self.prev = [*bands, self.prev[0]];
        let [bass, mid, treble] = &mut self.parts;
        [bass.push(flux[0], dt), mid.push(flux[1], dt), treble.push(flux[2], dt)]
    }

    /// Nothing but silence for `dt` seconds: the next sound rises from nothing.
    pub fn silence(&mut self, dt: f32) {
        let silent = [0.0; BANDS];
        let _ = self.push(&silent, dt);
    }
}

#[cfg(test)]
mod tests {
    use crate::audio::Analyzer;

    const RATE: u32 = 48_000;

    /// A deterministic white noise source (xorshift).
    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 as f32 / u32::MAX as f32) - 0.5
        }
    }

    /// Feeds `samples` in blocks of 480 (10 ms, like loopback packets) and returns the time of
    /// every beat with its strength.
    fn beats(samples: &[f32]) -> Vec<(f32, f32)> {
        let mut a = Analyzer::new(RATE);
        let mut out = Vec::new();
        let mut count = a.frame().beats;
        for (i, block) in samples.chunks(480).enumerate() {
            a.push(block);
            let f = a.frame();
            if f.beats != count {
                count = f.beats;
                out.push((i as f32 * 0.01, f.beat));
            }
        }
        out
    }

    /// Simple drum hits every `period` seconds, alternating between `loud` and `quiet`
    /// amplitude, over a `floor` of noise: a short decaying noise burst (the attack) with a
    /// decaying 60 Hz body (beats must move the low bands).
    fn clicks(seconds: f32, period: f32, loud: f32, quiet: f32, floor: f32) -> Vec<f32> {
        let mut noise = Noise(0x1234_5678);
        let n = (seconds * RATE as f32) as usize;
        let every = (period * RATE as f32) as usize;
        (0..n)
            .map(|i| {
                let k = i % every;
                let amp = if (i / every).is_multiple_of(2) { loud } else { quiet };
                let t = k as f32 / RATE as f32;
                let click = if k < 2400 { amp * (-(k as f32) / 300.0).exp() * noise.next() * 2.0 } else { 0.0 };
                let body = if k < 9600 {
                    amp * (2.0 * std::f32::consts::PI * 60.0 * t).sin() * (-t / 0.05).exp()
                } else {
                    0.0
                };
                click + body + floor * noise.next()
            })
            .collect()
    }

    /// A kick drum on the beats and dry hi-hats on the eighths (no other treble): the hi-hats
    /// alone move no low band and make no beats.
    #[test]
    fn hi_hats_between_the_kicks_are_no_beats() {
        let mut noise = Noise(0x9e37_79b9);
        let mut prev = 0.0;
        let samples: Vec<f32> = (0..RATE * 8)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let in_beat = t % 0.5;
                let eighth = t % 0.25;
                let kick = if in_beat < 0.3 {
                    (2.0 * std::f32::consts::PI * (50.0 * in_beat + 2.1 * (1.0 - (-in_beat / 0.03).exp()))).sin()
                        * (-in_beat / 0.08).exp()
                } else {
                    0.0
                };
                let white = noise.next();
                let hat = (white - prev) * (-eighth / 0.03).exp();
                prev = white;
                0.6 * kick + 0.1 * hat
            })
            .collect();
        let late: Vec<(f32, f32)> = beats(&samples).into_iter().filter(|(t, _)| *t >= 1.0).collect();
        // One beat per kick (every half second), reported within 80 ms.
        assert_eq!(late.len(), 14, "{late:?}");
        assert!(late.iter().all(|(t, _)| t % 0.5 < 0.08), "{late:?}");
    }

    #[test]
    fn clicks_at_120_bpm_are_beats_every_half_second() {
        let found = beats(&clicks(6.0, 0.5, 0.8, 0.8, 0.0));
        assert!((11..=12).contains(&found.len()), "{found:?}");
        for w in found.windows(2) {
            let interval = w[1].0 - w[0].0;
            assert!((interval - 0.5).abs() < 0.035, "{found:?}");
        }
        assert!(found.iter().all(|(_, s)| *s > 0.5), "{found:?}");
    }

    #[test]
    fn clicks_over_noise_are_found() {
        let found = beats(&clicks(6.0, 0.5, 0.8, 0.8, 0.02));
        // Settling: the first second may miss a beat.
        let late: Vec<_> = found.iter().filter(|(t, _)| *t >= 1.0).collect();
        assert!((9..=10).contains(&late.len()), "{found:?}");
    }

    #[test]
    fn clicks_over_a_chord_are_found() {
        let mut samples = clicks(6.0, 0.5, 0.6, 0.6, 0.01);
        for (i, v) in samples.iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            *v += [110.0, 220.0, 277.0, 330.0]
                .iter()
                .map(|f| 0.08 * (2.0 * std::f32::consts::PI * f * t).sin())
                .sum::<f32>();
        }
        let found = beats(&samples);
        let late: Vec<_> = found.iter().filter(|(t, _)| *t >= 1.0).collect();
        assert!((9..=10).contains(&late.len()), "{found:?}");
    }

    #[test]
    fn louder_beats_are_stronger() {
        let found = beats(&clicks(8.0, 0.5, 0.8, 0.05, 0.0));
        let late: Vec<_> = found.iter().filter(|(t, _)| *t >= 2.0).collect();
        assert!(late.len() >= 10, "{found:?}");
        let loud = late.iter().map(|(_, s)| *s).fold(0.0, f32::max);
        let quiet = late.iter().map(|(_, s)| *s).fold(1.0, f32::min);
        assert!(loud > 0.8 && quiet < 0.8 * loud, "{found:?}");
    }

    #[test]
    fn steady_noise_and_silence_make_no_beats() {
        for (seed, amplitude) in [(0xdead_beef, 0.3), (0x0bad_f00d, 0.02), (42, 1.0)] {
            let mut noise = Noise(seed);
            let samples: Vec<f32> = (0..RATE * 8).map(|_| amplitude * noise.next()).collect();
            let found = beats(&samples);
            // The start of the noise may count as one.
            assert!(found.iter().filter(|(t, _)| *t >= 0.5).count() <= 1, "{amplitude}: {found:?}");
        }
        assert!(beats(&vec![0.0; RATE as usize * 4]).is_empty());
        // A steady tone neither.
        let tone: Vec<f32> =
            (0..RATE * 4).map(|i| 0.5 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / RATE as f32).sin()).collect();
        assert!(beats(&tone).iter().filter(|(t, _)| *t >= 0.5).count() == 0, "{:?}", beats(&tone));
    }

    #[test]
    fn beats_after_silence_are_found() {
        let mut a = Analyzer::new(RATE);
        a.push(&clicks(1.0, 0.5, 0.8, 0.8, 0.0));
        let before = a.frame().beats;
        for _ in 0..40 {
            a.push_silence(std::time::Duration::from_millis(100));
        }
        assert_eq!(a.frame().beats, before);
        assert_eq!(a.frame().raw_level, 0.0);
        a.push(&clicks(1.0, 0.5, 0.8, 0.8, 0.0));
        assert!(a.frame().beats >= before + 2, "{} {before}", a.frame().beats);
        assert!(a.frame().raw_level > 0.0 || a.frame().level > 0.0);
    }

    /// Feeds `samples` in blocks of 480 and returns, per part (bass, mid, treble), the times of
    /// its onsets from 1 s on.
    fn band_onsets(samples: &[f32]) -> [Vec<f32>; 3] {
        let mut a = Analyzer::new(RATE);
        let mut out: [Vec<f32>; 3] = Default::default();
        let mut counts = a.frame().band_beats;
        for (i, block) in samples.chunks(480).enumerate() {
            a.push(block);
            let f = a.frame();
            for g in 0..3 {
                if f.band_beats[g] != counts[g] && i as f32 * 0.01 >= 1.0 {
                    out[g].push(i as f32 * 0.01);
                }
            }
            counts = f.band_beats;
        }
        out
    }

    /// Kick drums under a held bass note are onsets of the bass; hi-hats between them are onsets
    /// of the treble and not of the bass or the mids (they are high-passed). The click of the
    /// kick may reach the mids.
    #[test]
    fn band_onsets_find_kicks_under_a_held_bass_and_hi_hats() {
        let mut noise = Noise(0x2545_f491);
        let (mut prev, mut prev2) = (0.0, 0.0);
        let samples: Vec<f32> = (0..RATE * 6)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let in_beat = t % 0.5;
                let kick = (2.0 * std::f32::consts::PI * (50.0 * in_beat + 2.1 * (1.0 - (-in_beat / 0.03).exp())))
                    .sin()
                    * (-in_beat / 0.15).exp();
                let held = (2.0 * std::f32::consts::PI * 55.0 * t).sin();
                let white = noise.next();
                // Second difference: mostly above 5 kHz.
                let hat = (white - 2.0 * prev + prev2) * (-((t + 0.25) % 0.5) / 0.03).exp();
                (prev2, prev) = (prev, white);
                0.4 * kick + 0.2 * held + 0.3 * hat
            })
            .collect();
        let [bass, mid, treble] = band_onsets(&samples);
        let on = |times: &[f32], offset: f32| times.iter().all(|t| ((t - offset).rem_euclid(0.5)) < 0.08);
        assert!((9..=10).contains(&bass.len()), "one per kick: {bass:?}");
        assert!(on(&bass, 0.0), "{bass:?}");
        assert_eq!(treble.len(), 10, "one per hi-hat: {treble:?}");
        assert!(on(&treble, 0.25), "{treble:?}");
        assert!(on(&mid, 0.0), "the mids hear the click of a kick, not the hi-hats: {mid:?}");
    }

    /// Steady noise, a steady chord and silence make no band onsets.
    #[test]
    fn steady_sounds_make_no_band_onsets() {
        for (seed, amplitude) in [(0xdead_beef, 0.3), (0x0bad_f00d, 0.02), (42, 1.0)] {
            let mut noise = Noise(seed);
            let samples: Vec<f32> = (0..RATE * 8).map(|_| amplitude * noise.next()).collect();
            let found = band_onsets(&samples);
            assert!(found.iter().all(|f| f.len() <= 1), "{amplitude}: {found:?}");
        }
        let chord: Vec<f32> = (0..RATE * 4)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                [55.0, 220.0, 277.0, 330.0, 4400.0]
                    .iter()
                    .map(|f| 0.1 * (2.0 * std::f32::consts::PI * f * t).sin())
                    .sum()
            })
            .collect();
        assert!(band_onsets(&chord).iter().all(Vec::is_empty), "{:?}", band_onsets(&chord));
        assert!(band_onsets(&vec![0.0; RATE as usize * 3]).iter().all(Vec::is_empty));
        // A pure tone with vibrato (5.5 Hz, 3 %) at a band edge moves its energy between two
        // bands, inside a part (1164 Hz) and across parts (3.6 kHz): no onsets.
        for f0 in [1164.0, 3600.0] {
            let mut phase = 0.0f32;
            let tone: Vec<f32> = (0..RATE * 6)
                .map(|i| {
                    let t = i as f32 / RATE as f32;
                    phase +=
                        2.0 * std::f32::consts::PI * f0 * (1.0 + 0.03 * (2.0 * std::f32::consts::PI * 5.5 * t).sin())
                            / RATE as f32;
                    0.2 * phase.sin()
                })
                .collect();
            assert!(band_onsets(&tone).iter().all(Vec::is_empty), "{f0} Hz: {:?}", band_onsets(&tone));
        }
    }
}

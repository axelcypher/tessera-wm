//! Beat (onset) detection on the band levels of the analysis: a log spectral flux with an
//! adaptive threshold and peak picking.
//!
//! Per analysis hop the rise of every band level (in the dB scale of the analysis, before the
//! auto gain) over the higher of its two previous levels is summed, the bass bands counting
//! more: a beat makes many bands jump at once, while the random ups and downs of a steady sound
//! are small and rarely beat both previous hops (rises of a few dB are ignored). An onset is a peak of this flux above the running mean of
//! the flux plus a multiple of its running deviation (and an absolute minimum), at least
//! [`MIN_INTERVAL`] after the previous one. It is reported one hop late, at its peak. The
//! strength of an onset is its flux relative to the strongest of the last seconds.

use super::analysis::BANDS;

/// Shortest time between two onsets in seconds (a 16th note at 100 BPM).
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
/// Number of bass bands that count more.
const BASS_BANDS: usize = 5;
/// Weight of the bass bands.
const BASS_WEIGHT: f32 = 1.5;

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
        let flux: f32 = if silent {
            0.0
        } else {
            (0..BANDS)
                .map(|k| {
                    let rise = (bands[k] - self.prev[0][k].max(self.prev[1][k]) - DEADZONE).max(0.0);
                    rise * if k < BASS_BANDS { BASS_WEIGHT } else { 1.0 }
                })
                .sum()
        };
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
                found = Some((c / self.peak).clamp(0.0, 1.0));
            }
        }
        let threshold = self.mean + (DEVIATIONS * self.deviation).max(MIN_RISE);
        if found.is_none() && self.candidate.is_none() && flux > threshold && self.since >= MIN_INTERVAL {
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

    /// Nothing but silence for `dt` seconds (the analysis skips silent hops): the next sound
    /// rises from nothing.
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

    /// Short decaying noise bursts ("clicks", like a kick drum attack) every `period` seconds,
    /// alternating between `loud` and `quiet` amplitude, over a `floor` of noise.
    fn clicks(seconds: f32, period: f32, loud: f32, quiet: f32, floor: f32) -> Vec<f32> {
        let mut noise = Noise(0x1234_5678);
        let n = (seconds * RATE as f32) as usize;
        let every = (period * RATE as f32) as usize;
        (0..n)
            .map(|i| {
                let k = i % every;
                let amp = if (i / every).is_multiple_of(2) { loud } else { quiet };
                let click = if k < 2400 { amp * (-(k as f32) / 300.0).exp() * noise.next() * 2.0 } else { 0.0 };
                click + floor * noise.next()
            })
            .collect()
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
}

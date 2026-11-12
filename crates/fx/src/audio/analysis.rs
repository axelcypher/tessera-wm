//! Spectrum analysis of the captured audio: a Hann windowed 2048-point FFT every 1024 samples,
//! folded into 16 logarithmically spaced bands (40 Hz – 16 kHz), mapped to a 60 dB range,
//! normalized by a slowly releasing peak (auto gain) and smoothed with a fast attack and a
//! slower decay. Beats (onsets) are detected on the band levels before the auto gain
//! ([`super::onset`]), for the whole spectrum and, for the `band` of the audio trace widget,
//! separately in the bass, the mids and the treble.

use std::time::Duration;

use serde::Serialize;

use super::fft::Fft;
use super::onset::{BandOnsets, OnsetDetector};

/// FFT size (2048 points: 23 Hz resolution at 48 kHz, enough to separate the bass bands).
pub const FFT_SIZE: usize = 2048;
/// Number of bands.
pub const BANDS: usize = 16;
/// Lower edge of the first band.
pub const MIN_FREQ: f32 = 40.0;
/// Upper edge of the last band.
pub const MAX_FREQ: f32 = 16_000.0;
/// Samples between two analyses (~21 ms at 48 kHz).
const HOP: usize = FFT_SIZE / 2;
/// Level mapped to 0.
const FLOOR_DB: f32 = -60.0;
/// Rise time constant.
const ATTACK_SECONDS: f32 = 0.025;
/// Fall time constant.
const DECAY_SECONDS: f32 = 0.30;
/// Release time constant of the auto gain peak.
const PEAK_RELEASE_SECONDS: f32 = 4.0;
/// The auto gain never amplifies by more than 1 / MIN_PEAK.
const MIN_PEAK: f32 = 0.35;
/// Values below this are reported as exactly 0 so silence ends at 0.
const ZERO_SNAP: f32 = 1.0e-3;
/// At most this much silence is synthesized per call (more changes nothing).
const MAX_SILENCE: Duration = Duration::from_secs(2);

/// Bands of the bass, mid and treble summaries.
const BASS: std::ops::Range<usize> = 0..5; // 40–260 Hz
const MID: std::ops::Range<usize> = 5..12; // 260–3600 Hz
const TREBLE: std::ops::Range<usize> = 12..16; // 3.6–16 kHz

/// The analysis result handed to shaders (all values in `0..=1`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct AudioFrame {
    /// Overall loudness.
    pub level: f32,
    /// Average of the bass bands.
    pub bass: f32,
    /// Average of the mid bands.
    pub mid: f32,
    /// Average of the treble bands.
    pub treble: f32,
    /// The 16 bands from low to high.
    pub bands: [f32; BANDS],
    /// Momentary loudness of the last ~21 ms without auto gain or smoothing (`0..=1` over
    /// -60..0 dBFS), for silence detection.
    pub raw_level: f32,
    /// Number of beats (onsets) detected so far, wrapping; a change means a new beat.
    pub beats: u32,
    /// Strength of the latest beat (`0..=1`, relative to the strongest of the last seconds).
    pub beat: f32,
    /// Number of onsets of the bass, the mids and the treble so far, wrapping (every clear rise
    /// of that part of the spectrum, without the rules of `beats`; for the `band` of the audio
    /// trace widget).
    pub band_beats: [u32; 3],
    /// Strength of the latest onset of the bass, the mids and the treble (`0..=1`, relative to
    /// the strongest of that band in the last seconds).
    pub band_beat: [f32; 3],
}

impl AudioFrame {
    /// Whether every value is zero.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.level == 0.0 && self.bands.iter().all(|b| *b == 0.0)
    }

    /// The bands packed into four `float4` for the constant buffer.
    #[must_use]
    pub fn packed_bands(&self) -> [[f32; 4]; 4] {
        let b = &self.bands;
        [[b[0], b[1], b[2], b[3]], [b[4], b[5], b[6], b[7]], [b[8], b[9], b[10], b[11]], [b[12], b[13], b[14], b[15]]]
    }
}

/// Edges of band `k` (`0..=BANDS`) in Hz.
#[must_use]
pub fn band_edge(k: usize) -> f32 {
    MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(k as f32 / BANDS as f32)
}

/// Streaming analyzer for mono samples at a fixed sample rate.
#[derive(Debug, Clone)]
pub struct Analyzer {
    sample_rate: f32,
    fft: Fft,
    window: Vec<f32>,
    history: Vec<f32>,
    pos: usize,
    pending: usize,
    since_nonzero: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    bins: [(usize, usize); BANDS],
    smoothed: [f32; BANDS],
    level: f32,
    peak: f32,
    level_peak: f32,
    onset: OnsetDetector,
    beats: u32,
    beat: f32,
    band_onsets: BandOnsets,
    band_beats: [u32; 3],
    band_beat: [f32; 3],
    frame: AudioFrame,
}

impl Analyzer {
    /// An analyzer for `sample_rate` Hz (clamped to 8 kHz – 384 kHz).
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.clamp(8_000, 384_000) as f32;
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        let nyquist_bin = FFT_SIZE / 2;
        let bin_of = |f: f32| (f * FFT_SIZE as f32 / sample_rate).ceil() as usize;
        let mut bins = [(0usize, 0usize); BANDS];
        for (k, b) in bins.iter_mut().enumerate() {
            let lo = bin_of(band_edge(k)).max(1);
            let hi = bin_of(band_edge(k + 1)).min(nyquist_bin);
            *b = if lo < hi {
                (lo, hi)
            } else {
                // Narrow band (fewer than one bin wide): use the bin nearest to its centre.
                let centre =
                    ((band_edge(k) * band_edge(k + 1)).sqrt() * FFT_SIZE as f32 / sample_rate).round() as usize;
                if centre >= 1 && centre < nyquist_bin { (centre, centre + 1) } else { (0, 0) }
            };
        }
        Self {
            sample_rate,
            fft: Fft::new(FFT_SIZE),
            window,
            history: vec![0.0; FFT_SIZE],
            pos: 0,
            pending: 0,
            since_nonzero: FFT_SIZE,
            re: vec![0.0; FFT_SIZE],
            im: vec![0.0; FFT_SIZE],
            bins,
            smoothed: [0.0; BANDS],
            level: 0.0,
            peak: MIN_PEAK,
            level_peak: MIN_PEAK,
            onset: OnsetDetector::default(),
            beats: 0,
            beat: 0.0,
            band_onsets: BandOnsets::new(bins.map(|(lo, hi)| hi.saturating_sub(lo))),
            band_beats: [0; 3],
            band_beat: [0.0; 3],
            frame: AudioFrame::default(),
        }
    }

    /// The sample rate the analyzer was created for.
    #[must_use]
    pub const fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// The latest analysis.
    #[must_use]
    pub const fn frame(&self) -> AudioFrame {
        self.frame
    }

    /// Feeds mono samples (nominally -1..1; non-finite values count as silence).
    pub fn push(&mut self, samples: &[f32]) {
        for &s in samples {
            let s = if s.is_finite() { s.clamp(-4.0, 4.0) } else { 0.0 };
            self.push_one(s);
        }
    }

    /// Feeds `duration` of silence. Loopback capture delivers no packets while nothing plays,
    /// so the capture thread calls this on timeouts to let the bands decay to zero.
    pub fn push_silence(&mut self, duration: Duration) {
        let n = (duration.min(MAX_SILENCE).as_secs_f32() * self.sample_rate) as usize;
        for _ in 0..n {
            self.push_one(0.0);
        }
    }

    fn push_one(&mut self, s: f32) {
        self.history[self.pos] = s;
        self.pos = (self.pos + 1) % FFT_SIZE;
        self.since_nonzero = if s == 0.0 { self.since_nonzero.saturating_add(1) } else { 0 };
        self.pending += 1;
        if self.pending >= HOP {
            self.pending = 0;
            self.analyze();
        }
    }

    fn analyze(&mut self) {
        let dt = HOP as f32 / self.sample_rate;
        // Fully decayed and nothing but zeros in the window: the result cannot change.
        if self.since_nonzero >= FFT_SIZE && self.frame.is_silent() {
            self.onset.silence(dt);
            self.band_onsets.silence(dt);
            return;
        }
        for i in 0..FFT_SIZE {
            let s = self.history[(self.pos + i) % FFT_SIZE];
            self.re[i] = s * self.window[i];
            self.im[i] = 0.0;
        }
        self.fft.forward(&mut self.re, &mut self.im);

        // A sine of amplitude A at a bin centre yields |X| = A * N / 4 with a Hann window.
        let scale = 4.0 / FFT_SIZE as f32;
        let mut raw = [0.0f32; BANDS];
        for (k, &(lo, hi)) in self.bins.iter().enumerate() {
            let power: f32 =
                (lo..hi).map(|i| (self.re[i] * self.re[i] + self.im[i] * self.im[i]) * scale * scale).sum();
            raw[k] = to_unit(power.sqrt());
        }
        let rms = {
            let sum: f32 = (0..HOP).map(|i| self.history[(self.pos + FFT_SIZE - HOP + i) % FFT_SIZE].powi(2)).sum();
            // sqrt(2) so that a full scale sine reads 0 dB like the bands.
            (sum / HOP as f32).sqrt() * std::f32::consts::SQRT_2
        };
        let level_raw = to_unit(rms);
        if let Some(strength) = self.onset.push(&raw, dt) {
            self.beats = self.beats.wrapping_add(1);
            self.beat = strength;
        }
        for (g, onset) in self.band_onsets.push(&raw, dt).into_iter().enumerate() {
            if let Some(strength) = onset {
                self.band_beats[g] = self.band_beats[g].wrapping_add(1);
                self.band_beat[g] = strength;
            }
        }

        let release = (-dt / PEAK_RELEASE_SECONDS).exp();
        let loudest = raw.iter().copied().fold(0.0f32, f32::max);
        self.peak = (self.peak * release).max(loudest).max(MIN_PEAK);
        self.level_peak = (self.level_peak * release).max(level_raw).max(MIN_PEAK);

        let attack = 1.0 - (-dt / ATTACK_SECONDS).exp();
        let decay = 1.0 - (-dt / DECAY_SECONDS).exp();
        let follow = |current: f32, target: f32| {
            let k = if target > current { attack } else { decay };
            let v = current + (target - current) * k;
            if v < ZERO_SNAP { 0.0 } else { v.min(1.0) }
        };
        for (s, r) in self.smoothed.iter_mut().zip(raw) {
            *s = follow(*s, r / self.peak);
        }
        self.level = follow(self.level, level_raw / self.level_peak);

        let mean = |range: std::ops::Range<usize>| {
            let n = range.len() as f32;
            self.smoothed[range].iter().sum::<f32>() / n
        };
        self.frame = AudioFrame {
            level: self.level,
            bass: mean(BASS),
            mid: mean(MID),
            treble: mean(TREBLE),
            bands: self.smoothed,
            raw_level: level_raw,
            beats: self.beats,
            beat: self.beat,
            band_beats: self.band_beats,
            band_beat: self.band_beat,
        };
    }
}

/// Maps a linear amplitude to `0..=1` over [`FLOOR_DB`]..0 dB.
fn to_unit(amplitude: f32) -> f32 {
    let db = 20.0 * amplitude.max(1.0e-9).log10();
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, amplitude: f32, rate: u32, seconds: f32) -> Vec<f32> {
        let n = (rate as f32 * seconds) as usize;
        (0..n).map(|i| amplitude * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin()).collect()
    }

    fn band_of(freq: f32) -> usize {
        (0..BANDS).find(|&k| freq >= band_edge(k) && freq < band_edge(k + 1)).unwrap()
    }

    fn loudest(frame: &AudioFrame) -> usize {
        (0..BANDS).max_by(|a, b| frame.bands[*a].total_cmp(&frame.bands[*b])).unwrap()
    }

    #[test]
    fn band_edges_are_log_spaced() {
        assert!((band_edge(0) - 40.0).abs() < 1e-3);
        assert!((band_edge(8) - 800.0).abs() < 0.1);
        assert!((band_edge(16) - 16_000.0).abs() < 1.0);
    }

    #[test]
    fn sine_lands_in_its_band() {
        for (freq, rate) in [(1000.0, 48_000), (100.0, 48_000), (5000.0, 44_100), (60.0, 44_100), (12_000.0, 48_000)] {
            let mut a = Analyzer::new(rate);
            a.push(&sine(freq, 0.5, rate, 1.0));
            let f = a.frame();
            let expected = band_of(freq);
            assert_eq!(loudest(&f), expected, "{freq} Hz at {rate}: {:?}", f.bands);
            assert!(f.bands[expected] > 0.9, "{freq} Hz: {:?}", f.bands);
            // Bands two octaves away stay quiet.
            for k in 0..BANDS {
                if (k as i32 - expected as i32).abs() >= 5 {
                    assert!(f.bands[k] < 0.35, "{freq} Hz leaks into band {k}: {:?}", f.bands);
                }
            }
            assert!(f.level > 0.9, "{freq} Hz level {}", f.level);
        }
    }

    #[test]
    fn summaries_follow_the_bands() {
        let mut a = Analyzer::new(48_000);
        a.push(&sine(80.0, 0.5, 48_000, 0.5));
        let f = a.frame();
        assert!(f.bass > f.mid && f.bass > f.treble, "{f:?}");
        let mut a = Analyzer::new(48_000);
        a.push(&sine(8000.0, 0.5, 48_000, 0.5));
        let f = a.frame();
        assert!(f.treble > f.mid && f.treble > f.bass, "{f:?}");
    }

    #[test]
    fn silence_decays_to_zero() {
        let mut a = Analyzer::new(48_000);
        a.push(&sine(440.0, 0.8, 48_000, 0.5));
        assert!(!a.frame().is_silent());
        a.push_silence(Duration::from_millis(100));
        let partly = a.frame();
        assert!(!partly.is_silent(), "decay is gradual");
        for _ in 0..30 {
            a.push_silence(Duration::from_millis(100));
        }
        assert!(a.frame().is_silent(), "{:?}", a.frame());
        // Everything but the beat counters (the start of the tone was a beat) is back at zero.
        let counters = AudioFrame { beats: 0, beat: 0.0, band_beats: [0; 3], band_beat: [0.0; 3], ..a.frame() };
        assert_eq!(counters, AudioFrame::default());
        // Pure silence from the start never produces anything.
        let mut b = Analyzer::new(48_000);
        b.push(&vec![0.0; 48_000]);
        assert!(b.frame().is_silent());
    }

    #[test]
    fn quiet_signals_are_normalized() {
        let mut a = Analyzer::new(48_000);
        a.push(&sine(1000.0, 0.01, 48_000, 2.0)); // -40 dB
        let f = a.frame();
        assert!(f.bands[band_of(1000.0)] > 0.9, "auto gain lifts quiet music: {f:?}");
        let mut b = Analyzer::new(48_000);
        b.push(&sine(1000.0, 0.0001, 48_000, 2.0)); // -80 dB: below the floor
        assert!(b.frame().bands.iter().all(|v| *v < 0.05), "{:?}", b.frame());
    }

    #[test]
    fn garbage_input_is_tolerated() {
        let mut a = Analyzer::new(0);
        assert_eq!(a.sample_rate(), 8_000.0);
        a.push(&[f32::NAN, f32::INFINITY, 1.0e30, -1.0e30]);
        a.push(&sine(3000.0, 1.0, 8_000, 0.5));
        let f = a.frame();
        assert!(
            f.bands
                .iter()
                .chain([&f.level, &f.bass, &f.mid, &f.treble])
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        );
        // Bands above the Nyquist frequency (4 kHz) stay at zero.
        assert_eq!(f.bands[15], 0.0);
    }

    #[test]
    fn packed_bands_layout() {
        let mut f = AudioFrame::default();
        for (i, b) in f.bands.iter_mut().enumerate() {
            *b = i as f32;
        }
        let p = f.packed_bands();
        assert_eq!(p[0], [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(p[3], [12.0, 13.0, 14.0, 15.0]);
    }
}

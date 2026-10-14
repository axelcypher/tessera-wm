//! Decisions of the screen capture behind `[rgb] source = "screen"` (pure; the Windows layer
//! in `win::capture` does the DXGI desktop duplication).
//!
//! The capture duplicates one monitor's output (`IDXGIOutputDuplication`) on its own Direct3D
//! device on the adapter that drives the monitor, scales each new desktop image down to the
//! RGB canvas on the GPU (a few hundred kilobytes of reads per frame) and reads the 128×64
//! result back. It runs at the RGB frame rate, only when the desktop changed, and not at all
//! while nothing can be seen (session locked, displays off). Duplication is interrupted by
//! desktop switches (UAC prompts, the lock screen), mode changes and exclusive fullscreen
//! applications; those are retried after [`retry_delay`], counted by [`Attempts`]. Protected
//! content (DRM video) is blacked out by Windows and reported, not treated as an error.

use std::time::{Duration, Instant};

/// Why capturing failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureFailure {
    /// `DXGI_ERROR_ACCESS_LOST`: desktop switch, mode change, exclusive fullscreen; recreate the
    /// duplication.
    AccessLost,
    /// `E_ACCESSDENIED`: the secure desktop is shown (UAC prompt, Ctrl+Alt+Del, lock screen).
    AccessDenied,
    /// `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`: too many applications duplicate this output.
    Busy,
    /// `DXGI_ERROR_SESSION_DISCONNECTED`: a remote session without a console display.
    Disconnected,
    /// The monitor has no output on any adapter (unplugged, or a display configuration change
    /// in progress).
    NoOutput,
    /// The capture device was lost (driver update, reset).
    DeviceLost,
    /// `DXGI_ERROR_UNSUPPORTED` or anything else that will not go away soon.
    Unsupported,
}

impl CaptureFailure {
    /// Whether this is a normal, temporary interruption (`waiting`) rather than an error.
    #[must_use]
    pub const fn temporary(self) -> bool {
        matches!(self, Self::AccessLost | Self::AccessDenied | Self::Busy | Self::Disconnected | Self::DeviceLost)
    }
}

/// How long to wait before the `attempt`-th consecutive retry (0-based) after `failure`.
/// Interruptions that end by themselves within moments are retried quickly; the delay doubles
/// with every failed attempt up to a limit, so a permanently failing capture costs a wakeup
/// every half minute at most.
#[must_use]
pub fn retry_delay(failure: CaptureFailure, attempt: u32) -> Duration {
    let (first, max) = match failure {
        CaptureFailure::AccessLost => (Duration::from_millis(100), Duration::from_secs(2)),
        CaptureFailure::AccessDenied | CaptureFailure::DeviceLost => {
            (Duration::from_millis(500), Duration::from_secs(5))
        }
        CaptureFailure::Busy | CaptureFailure::Disconnected | CaptureFailure::NoOutput => {
            (Duration::from_secs(2), Duration::from_secs(15))
        }
        CaptureFailure::Unsupported => (Duration::from_secs(5), Duration::from_secs(30)),
    };
    first.saturating_mul(1 << attempt.min(16)).min(max)
}

/// How long a duplication must stay open before its failures count from the start again.
pub const STABLE_AFTER: Duration = Duration::from_secs(10);

/// Consecutive failed attempts of the capture, for [`retry_delay`]. Opening the duplication
/// is not enough to start counting afresh: it must also stay open for [`STABLE_AFTER`].
/// Otherwise a duplication that opens fine but is lost again right away (a mode change in
/// progress, an exclusive fullscreen game with some drivers) would be recreated, with its
/// device and shaders, every 100 ms for as long as that lasts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attempts {
    failures: u32,
    opened: Option<Instant>,
}

impl Attempts {
    /// The duplication was opened at `now`.
    pub fn opened(&mut self, now: Instant) {
        self.opened = Some(now);
    }

    /// Capturing failed at `now`: returns the delay before the next attempt.
    pub fn failed(&mut self, failure: CaptureFailure, now: Instant) -> Duration {
        if self.opened.take().is_some_and(|t| now.saturating_duration_since(t) >= STABLE_AFTER) {
            self.failures = 0;
        }
        let delay = retry_delay(failure, self.failures);
        self.failures = self.failures.saturating_add(1);
        delay
    }

    /// Starts counting afresh (the capture was paused and resumed).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The rotation of a monitor (`DXGI_MODE_ROTATION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    /// Landscape as built.
    #[default]
    Identity,
    /// Rotated by 90°.
    Rotate90,
    /// Rotated by 180°.
    Rotate180,
    /// Rotated by 270°.
    Rotate270,
}

/// Maps coordinates of the displayed picture (`u` right, `v` down, 0..1) to coordinates of the
/// duplicated desktop image, which is in the monitor's unrotated orientation: the texture
/// coordinate is `(m[0][0] u + m[0][1] v + m[0][2], m[1][0] u + m[1][1] v + m[1][2])`.
#[must_use]
pub const fn rotation_transform(rotation: Rotation) -> [[f32; 3]; 2] {
    match rotation {
        Rotation::Identity => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        // (u, v) -> (v, 1 - u)
        Rotation::Rotate90 => [[0.0, 1.0, 0.0], [-1.0, 0.0, 1.0]],
        // (u, v) -> (1 - u, 1 - v)
        Rotation::Rotate180 => [[-1.0, 0.0, 1.0], [0.0, -1.0, 1.0]],
        // (u, v) -> (1 - v, u)
        Rotation::Rotate270 => [[0.0, -1.0, 1.0], [1.0, 0.0, 0.0]],
    }
}

/// Size of the intermediate image the desktop is first reduced to (4x the canvas in each
/// direction), before the final box filter into the canvas.
pub const INTERMEDIATE: (u32, u32) = (512, 256);

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(m: [[f32; 3]; 2], u: f32, v: f32) -> (f32, f32) {
        (m[0][0] * u + m[0][1] * v + m[0][2], m[1][0] * u + m[1][1] * v + m[1][2])
    }

    #[test]
    fn rotations_map_the_corners_of_the_picture() {
        // (top-left, top-right, bottom-left) of the displayed picture.
        let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
        let expected = [
            (Rotation::Identity, [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]),
            (Rotation::Rotate90, [(0.0, 1.0), (0.0, 0.0), (1.0, 1.0)]),
            (Rotation::Rotate180, [(1.0, 1.0), (0.0, 1.0), (1.0, 0.0)]),
            (Rotation::Rotate270, [(1.0, 0.0), (1.0, 1.0), (0.0, 0.0)]),
        ];
        for (rotation, want) in expected {
            let got: Vec<(f32, f32)> =
                corners.iter().map(|&(u, v)| apply(rotation_transform(rotation), u, v)).collect();
            assert_eq!(got, want, "{rotation:?}");
        }
        // Rotating by 90° twice is the same as 180°.
        let r90 = rotation_transform(Rotation::Rotate90);
        let twice = |u, v| {
            let (a, b) = apply(r90, u, v);
            apply(r90, a, b)
        };
        for (u, v) in [(0.2, 0.7), (0.9, 0.1)] {
            let (a, b) = twice(u, v);
            let (c, d) = apply(rotation_transform(Rotation::Rotate180), u, v);
            assert!((a - c).abs() < 1e-6 && (b - d).abs() < 1e-6);
        }
    }

    #[test]
    fn retries_back_off_by_kind() {
        assert_eq!(retry_delay(CaptureFailure::AccessLost, 0), Duration::from_millis(100));
        assert_eq!(retry_delay(CaptureFailure::AccessLost, 3), Duration::from_millis(800));
        assert_eq!(retry_delay(CaptureFailure::AccessLost, 30), Duration::from_secs(2));
        assert_eq!(retry_delay(CaptureFailure::AccessDenied, 0), Duration::from_millis(500));
        assert_eq!(retry_delay(CaptureFailure::Busy, 10), Duration::from_secs(15));
        assert_eq!(retry_delay(CaptureFailure::Unsupported, 0), Duration::from_secs(5));
        assert_eq!(retry_delay(CaptureFailure::Unsupported, 99), Duration::from_secs(30));
        assert!(CaptureFailure::AccessDenied.temporary() && !CaptureFailure::Unsupported.temporary());
        assert!(!CaptureFailure::NoOutput.temporary());
    }

    /// A duplication that opens but is lost again right away keeps backing off; only one that
    /// stayed open for a while starts the count afresh.
    #[test]
    fn the_backoff_restarts_only_after_a_stable_capture() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut a = Attempts::default();
        let mut now = t0;
        let mut delays = Vec::new();
        for _ in 0..6 {
            a.opened(now);
            now += ms(5);
            let delay = a.failed(CaptureFailure::AccessLost, now);
            delays.push(delay);
            now += delay;
        }
        assert_eq!(delays, [ms(100), ms(200), ms(400), ms(800), ms(1600), ms(2000)]);
        // Failures without opening in between back off as well.
        assert_eq!(a.failed(CaptureFailure::AccessLost, now), ms(2000));
        // Ten seconds of capturing: the next interruption is retried quickly again.
        a.opened(now);
        now += STABLE_AFTER;
        assert_eq!(a.failed(CaptureFailure::AccessLost, now), ms(100));
        assert_eq!(a.failed(CaptureFailure::AccessLost, now), ms(200));
        a.reset();
        assert_eq!(a.failed(CaptureFailure::AccessDenied, now), ms(500));
    }
}

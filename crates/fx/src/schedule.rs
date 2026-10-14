//! Frame pacing and shader clocks (pure; the render thread supplies the current time).

use std::time::{Duration, Instant};

use crate::shader::TIME_WRAP_SECONDS;

/// Largest `delta` reported to shaders. Longer gaps (pauses, hitches, a suspended machine) are
/// clamped so that animations continue smoothly instead of jumping.
pub const MAX_DELTA: Duration = Duration::from_millis(100);

/// Decides when the next frame of one consumer (a monitor surface or the RGB canvas) is due.
///
/// Frames are scheduled on a fixed grid (`last deadline + interval`) so the long-term rate is
/// exact, but a consumer that fell behind (e.g. after a pause) restarts from now instead of
/// rendering a burst of catch-up frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pacer {
    interval: Duration,
    next: Option<Instant>,
}

impl Pacer {
    /// A pacer for `fps` frames per second (clamped to 1..=240).
    #[must_use]
    pub fn new(fps: u32) -> Self {
        Self { interval: Self::interval_for(fps), next: None }
    }

    fn interval_for(fps: u32) -> Duration {
        Duration::from_nanos(1_000_000_000 / u64::from(fps.clamp(1, 240)))
    }

    /// Changes the rate; the next frame keeps its deadline unless it would now be too late.
    pub fn set_fps(&mut self, fps: u32) {
        let interval = Self::interval_for(fps);
        if interval != self.interval {
            self.interval = interval;
            self.next = None;
        }
    }

    /// The frame interval.
    #[must_use]
    pub const fn interval(&self) -> Duration {
        self.interval
    }

    /// Whether a frame is due at `now` (always true before the first frame).
    #[must_use]
    pub fn is_due(&self, now: Instant) -> bool {
        self.next.is_none_or(|n| now >= n)
    }

    /// The deadline of the next frame (`None` = immediately).
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.next
    }

    /// Records that a frame was produced at `now` and schedules the next one.
    pub fn frame_done(&mut self, now: Instant) {
        let next = self.next.map_or(now + self.interval, |n| n + self.interval);
        // Fell behind by more than a frame: restart the grid instead of bursting.
        self.next = Some(if next <= now { now + self.interval } else { next });
    }

    /// Forgets the schedule (the next frame is due immediately).
    pub fn reset(&mut self) {
        self.next = None;
    }
}

/// The `time`, `delta` and `frame` inputs of one shader instance. Time only advances while
/// frames are rendered, so a paused wallpaper resumes where it stopped.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderClock {
    seconds: f64,
    frame: u32,
    last: Option<Instant>,
}

/// Values for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// Seconds since start, wrapped to [`TIME_WRAP_SECONDS`].
    pub time: f32,
    /// Seconds since the previous frame (at most [`MAX_DELTA`]).
    pub delta: f32,
    /// Frame counter.
    pub frame: u32,
}

impl ShaderClock {
    /// Advances the clock to `now` and returns the frame inputs.
    pub fn tick(&mut self, now: Instant) -> Tick {
        let delta = self.last.map_or(Duration::ZERO, |l| now.saturating_duration_since(l)).min(MAX_DELTA);
        self.last = Some(now);
        self.seconds = (self.seconds + delta.as_secs_f64()) % TIME_WRAP_SECONDS;
        let tick = Tick { time: self.seconds as f32, delta: delta.as_secs_f32(), frame: self.frame };
        self.frame = self.frame.wrapping_add(1);
        tick
    }

    /// Stops the clock until the next [`Self::tick`] (the gap does not count as `delta`).
    pub fn pause(&mut self) {
        self.last = None;
    }

    /// Restarts from zero (used when a different package is shown).
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

/// Measured frame rate and CPU frame time, smoothed over about a second.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameStats {
    window_start: Option<Instant>,
    frames_in_window: u32,
    busy_in_window: Duration,
    /// Frames per second over the last full window.
    pub fps: f32,
    /// Average CPU time to record and present a frame, in milliseconds.
    pub frame_ms: f32,
    /// Total frames rendered.
    pub frames: u64,
}

impl FrameStats {
    /// Records one frame that took `busy` CPU time and ended at `now`.
    pub fn record(&mut self, now: Instant, busy: Duration) {
        self.frames += 1;
        // The first frame only opens the measurement window: N frames after it in T seconds
        // are N / T frames per second.
        let Some(start) = self.window_start else {
            self.window_start = Some(now);
            return;
        };
        self.frames_in_window += 1;
        self.busy_in_window += busy;
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= Duration::from_secs(1) {
            self.fps = self.frames_in_window as f32 / elapsed.as_secs_f32();
            self.frame_ms = self.busy_in_window.as_secs_f32() * 1000.0 / self.frames_in_window as f32;
            self.window_start = Some(now);
            self.frames_in_window = 0;
            self.busy_in_window = Duration::ZERO;
        }
    }

    /// Marks the consumer as idle (fps 0) without losing the last frame time.
    pub fn idle(&mut self) {
        self.fps = 0.0;
        self.window_start = None;
        self.frames_in_window = 0;
        self.busy_in_window = Duration::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacer_keeps_a_fixed_grid() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Pacer::new(10);
        assert!(p.is_due(t0));
        p.frame_done(t0);
        assert_eq!(p.deadline(), Some(t0 + ms(100)));
        assert!(!p.is_due(t0 + ms(99)));
        assert!(p.is_due(t0 + ms(100)));
        // Waking up 5 ms late does not shift the grid.
        p.frame_done(t0 + ms(105));
        assert_eq!(p.deadline(), Some(t0 + ms(200)));
        // A long stall restarts the grid instead of bursting.
        p.frame_done(t0 + ms(1000));
        assert_eq!(p.deadline(), Some(t0 + ms(1100)));
        p.reset();
        assert!(p.is_due(t0));
    }

    #[test]
    fn pacer_rates_are_clamped() {
        assert_eq!(Pacer::new(0).interval(), Duration::from_secs(1));
        assert_eq!(Pacer::new(30).interval(), Duration::from_nanos(33_333_333));
        assert_eq!(Pacer::new(10_000).interval(), Pacer::new(240).interval());
        let mut p = Pacer::new(30);
        p.frame_done(Instant::now());
        p.set_fps(30);
        assert!(p.deadline().is_some(), "same rate keeps the schedule");
        p.set_fps(60);
        assert!(p.deadline().is_none(), "a new rate takes effect immediately");
    }

    #[test]
    fn clock_freezes_while_paused_and_clamps_gaps() {
        let t0 = Instant::now();
        let mut c = ShaderClock::default();
        let a = c.tick(t0);
        assert_eq!((a.time, a.delta, a.frame), (0.0, 0.0, 0));
        let b = c.tick(t0 + Duration::from_millis(50));
        assert!((b.time - 0.05).abs() < 1e-6 && (b.delta - 0.05).abs() < 1e-6 && b.frame == 1);
        // A 10 s hitch counts as at most MAX_DELTA.
        let d = c.tick(t0 + Duration::from_secs(10));
        assert!((d.delta - 0.1).abs() < 1e-6);
        c.pause();
        let e = c.tick(t0 + Duration::from_secs(100));
        assert_eq!(e.delta, 0.0, "time does not advance across a pause");
        assert!((e.time - 0.15).abs() < 1e-5);
        c.restart();
        assert_eq!(c.tick(t0).frame, 0);
    }

    #[test]
    fn clock_wraps() {
        let mut c = ShaderClock { seconds: TIME_WRAP_SECONDS - 0.05, frame: u32::MAX, last: None };
        let t0 = Instant::now();
        c.tick(t0);
        let t = c.tick(t0 + Duration::from_millis(100));
        assert!(t.time < 0.06, "{}", t.time);
        assert_eq!(t.frame, 0, "frame counter wraps");
    }

    #[test]
    fn stats_average_over_a_second() {
        let t0 = Instant::now();
        let mut s = FrameStats::default();
        for i in 0..=30 {
            s.record(t0 + Duration::from_millis(i * 1000 / 30), Duration::from_millis(2));
        }
        assert!((s.fps - 30.0).abs() < 0.01, "{}", s.fps);
        assert!((s.frame_ms - 2.0).abs() < 0.01);
        assert_eq!(s.frames, 31);
        s.idle();
        assert_eq!(s.fps, 0.0);
    }
}

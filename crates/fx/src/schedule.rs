//! Frame pacing, shader clocks and the render thread's scheduling decisions (pure; the render
//! thread supplies the current time and its observations).
//!
//! * [`Pacer`] — when the next frame of one consumer is due (a fixed grid at its frame rate).
//! * [`ShaderClock`] — the `time`, `delta` and `frame` inputs of one shader instance.
//! * [`SurfaceFrame`] — whether a wallpaper surface renders now and when it next needs the
//!   thread; [`frame_slot`] — the swap chain's frame latency slot; [`next_deadline`] — when the
//!   render thread wakes up next (`None` = only for a command).
//! * [`Retry`] — backoff (and one warning) for GPU objects that cannot be created.
//! * [`FrameStats`] — measured frame rate, CPU and GPU frame times.

use std::time::{Duration, Instant};

use crate::shader::TIME_WRAP_SECONDS;

/// Smallest bound for the gap between two frames that counts as real time (see
/// [`ShaderClock::set_interval`]).
pub const MAX_DELTA: Duration = Duration::from_millis(100);

/// Bound of a clock whose frame interval is unknown: twice the longest frame interval (1 fps).
pub const DEFAULT_MAX_GAP: Duration = Duration::from_secs(2);

/// Decides when the next frame of one consumer (a monitor surface or the RGB canvas) is due.
///
/// Frames are scheduled on a fixed grid (`last deadline + interval`) so the long-term rate is
/// exact, but a consumer that fell behind (e.g. after a pause) restarts from now instead of
/// rendering a burst of catch-up frames.
///
/// An *anchored* pacer ([`Self::set_anchor`]) puts its frames on the grid `anchor + k ×
/// interval` instead: every pacer with the same anchor and rate is due at the same moments, so
/// the surfaces of the desktop canvas render their frames together, with the same `time`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pacer {
    interval: Duration,
    next: Option<Instant>,
    anchor: Option<Instant>,
}

impl Pacer {
    /// A pacer for `fps` frames per second (clamped to 1..=240).
    #[must_use]
    pub fn new(fps: u32) -> Self {
        Self { interval: Self::interval_for(fps), next: None, anchor: None }
    }

    /// Puts the frames on the grid `anchor + k × interval` (`None`: a grid of its own, from the
    /// first frame). A new anchor takes effect with the next frame.
    pub fn set_anchor(&mut self, anchor: Option<Instant>) {
        if self.anchor != anchor {
            self.anchor = anchor;
            self.next = None;
        }
    }

    fn interval_for(fps: u32) -> Duration {
        Duration::from_nanos(1_000_000_000 / u64::from(fps.clamp(1, 240)))
    }

    /// Changes the rate. A different rate takes effect immediately: the schedule is reset, so
    /// the next frame is due right away and the grid restarts from it.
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
        if let Some(anchor) = self.anchor {
            // The first grid point after `now`: late frames do not shift the grid, and a pacer
            // that fell behind skips to the next point instead of bursting.
            let step = self.interval.as_nanos().max(1);
            let since = now.saturating_duration_since(anchor).as_nanos();
            let k = u64::try_from(since / step + 1).unwrap_or(u64::MAX);
            let offset = Duration::from_nanos(u64::try_from(step).unwrap_or(u64::MAX).saturating_mul(k));
            self.next = Some(anchor.checked_add(offset).unwrap_or(now + self.interval));
            return;
        }
        let next = self.next.map_or(now + self.interval, |n| n + self.interval);
        // Fell behind by more than a frame: restart the grid instead of bursting.
        self.next = Some(if next <= now { now + self.interval } else { next });
    }

    /// Forgets the schedule (the next frame is due immediately).
    pub fn reset(&mut self) {
        self.next = None;
    }
}

/// The `time`, `delta` and `frame` inputs of one shader instance.
///
/// Time follows the wall clock while frames are rendered, at any frame rate. It only advances
/// while frames are rendered, so a paused wallpaper resumes where it stopped
/// ([`Self::pause`]). A gap between two frames that is much longer than the frame interval (a
/// hitch, the render thread waiting for a device reset) is not animation time: it counts as at
/// most `max(MAX_DELTA, 2 × interval)` (see [`Self::set_interval`]; [`DEFAULT_MAX_GAP`] until the
/// interval is known), so animations continue smoothly instead of jumping.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderClock {
    seconds: f64,
    frame: u32,
    last: Option<Instant>,
    max_gap: Duration,
}

impl Default for ShaderClock {
    fn default() -> Self {
        Self { seconds: 0.0, frame: 0, last: None, max_gap: DEFAULT_MAX_GAP }
    }
}

/// Values for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// Seconds since start, wrapped to [`TIME_WRAP_SECONDS`].
    pub time: f32,
    /// Seconds since the previous frame (real time; gaps are bounded as described at
    /// [`ShaderClock`]).
    pub delta: f32,
    /// Frame counter.
    pub frame: u32,
}

impl ShaderClock {
    /// Tells the clock the frame interval of its consumer: gaps up to
    /// `max(MAX_DELTA, 2 × interval)` count in full.
    pub fn set_interval(&mut self, interval: Duration) {
        self.max_gap = MAX_DELTA.max(interval.saturating_mul(2));
    }

    /// The largest gap between two frames that counts in full.
    #[must_use]
    pub const fn max_gap(&self) -> Duration {
        self.max_gap
    }

    /// Advances the clock to `now` and returns the frame inputs.
    pub fn tick(&mut self, now: Instant) -> Tick {
        let delta = self.last.map_or(Duration::ZERO, |l| now.saturating_duration_since(l)).min(self.max_gap);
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

    /// Restarts from zero (used when a different package is shown); keeps the interval.
    pub fn restart(&mut self) {
        *self = Self { max_gap: self.max_gap, ..Self::default() };
    }

    /// Continues the animation of another clock (time and frame counter) from its last frame;
    /// keeps the own interval. Used when another consumer takes over the same animation, e.g.
    /// the RGB canvas from a wallpaper that became covered, and back.
    pub fn continue_from(&mut self, other: &Self) {
        self.seconds = other.seconds;
        self.frame = other.frame;
        self.last = None;
    }

    /// Like [`Self::tick`], but `time` comes from `shared`, the time base this consumer shares
    /// with others (advanced to `now` if no other consumer did that already); `delta` and
    /// `frame` stay the consumer's own.
    pub fn tick_shared(&mut self, now: Instant, shared: &mut SharedClock) -> Tick {
        let mut tick = self.tick(now);
        let seconds = shared.advance(now, self.max_gap);
        self.seconds = seconds;
        tick.time = seconds as f32;
        tick
    }
}

/// The time base of the surfaces of the desktop canvas that show the same program, so that its
/// animation continues seamlessly from one monitor to the next.
///
/// It runs with the wall clock while any of them renders: each frame advances it to the frame's
/// moment (the first consumer per moment advances it, the others read the same value). When all
/// of them pause it stops, and the gap counts like a hitch of a [`ShaderClock`] (at most the
/// consumer's `max_gap`). A monitor that resumes while others kept rendering jumps to their time,
/// so the edge between them stays continuous.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedClock {
    seconds: f64,
    last: Option<Instant>,
}

impl SharedClock {
    /// Advances to `now` (never backwards; gaps count as at most `max_gap`) and returns the
    /// time, wrapped to [`TIME_WRAP_SECONDS`].
    pub fn advance(&mut self, now: Instant, max_gap: Duration) -> f64 {
        let delta = self.last.map_or(Duration::ZERO, |l| now.saturating_duration_since(l)).min(max_gap);
        if self.last.is_none_or(|l| now > l) {
            self.last = Some(now);
        }
        self.seconds = (self.seconds + delta.as_secs_f64()) % TIME_WRAP_SECONDS;
        self.seconds
    }

    /// The current time in seconds.
    #[must_use]
    pub const fn seconds(&self) -> f64 {
        self.seconds
    }

    /// Continues from a consumer's clock (the RGB canvas that rendered the program alone).
    pub fn continue_from(&mut self, clock: &ShaderClock) {
        self.seconds = clock.seconds;
        self.last = None;
    }
}

/// What a consumer currently shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    /// Nothing yet (its first program is still being prepared).
    Nothing,
    /// A program, or a video: it changes by itself.
    Program,
    /// The fallback colour (the program cannot run).
    Fallback,
    /// A picture that does not change by itself: an image background (or the colour of one that
    /// cannot be shown). Drawn when needed, like the fallback colour.
    Still,
}

/// The scheduling state of one wallpaper surface, as observed by the render thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct SurfaceFrame {
    /// What the surface shows.
    pub showing: Showing,
    /// The plan pauses the surface (it keeps its last frame).
    pub paused: bool,
    /// One frame must be produced even while paused or static (new or resized swap chain, a
    /// new program, the switch to the fallback colour).
    pub needs_frame: bool,
    /// The swap chain exists.
    pub has_swap_chain: bool,
    /// When a failed swap chain creation is retried.
    pub swap_retry: Option<Instant>,
    /// The pacer's next deadline (`None` = due now).
    pub deadline: Option<Instant>,
    /// The surface draws image layers that follow the mouse: it keeps ticking over the static
    /// fallback colour too (to look at the cursor; see [`crate::layers`]).
    pub layered: bool,
}

impl SurfaceFrame {
    /// Whether the surface should produce a frame at `now`. A program renders at its frame
    /// rate while not paused; the fallback colour is static and is drawn once (only when
    /// `needs_frame`), so a broken package costs nothing per frame; nothing is drawn before the
    /// first program is ready.
    #[must_use]
    pub fn due(&self, now: Instant) -> bool {
        match self.showing {
            Showing::Nothing => false,
            Showing::Fallback | Showing::Still if !self.layered => self.needs_frame,
            Showing::Fallback | Showing::Still | Showing::Program => {
                self.needs_frame || (!self.paused && self.deadline.is_none_or(|d| now >= d))
            }
        }
    }

    /// When the surface next needs the render thread (`None` = not until something changes).
    #[must_use]
    pub fn next_due(&self, now: Instant) -> Option<Instant> {
        let still = matches!(self.showing, Showing::Fallback | Showing::Still);
        let ticking = self.showing == Showing::Program || (self.layered && still);
        let animating = ticking && !self.paused;
        if self.showing == Showing::Nothing || !(self.needs_frame || animating) {
            return None;
        }
        if !self.has_swap_chain {
            return Some(self.swap_retry.unwrap_or(now));
        }
        // A frame skipped for back pressure reschedules the pacer, so a pending `needs_frame`
        // waits for the next slot instead of spinning.
        Some(self.deadline.unwrap_or(now))
    }
}

/// The outcome of [`frame_slot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Render and present now (the present uses the slot up).
    Render,
    /// The swap chain has no free frame yet: skip this frame (the pacer moves on).
    Skip {
        /// Since when the swap chain has not been ready.
        since: Instant,
    },
    /// The swap chain has not been ready for longer than the limit: recreate it.
    Recreate,
}

/// The frame latency decision of a flip model swap chain, which must never queue more than one
/// frame. `holding` is a slot taken earlier but not used yet (waited for, not presented);
/// `ready` whether the latency waitable object is signalled now; `not_ready_since` when the
/// swap chain was first seen not ready (consecutively).
#[must_use]
pub fn frame_slot(holding: bool, ready: bool, not_ready_since: Option<Instant>, now: Instant, limit: Duration) -> Slot {
    if holding || ready {
        return Slot::Render;
    }
    let since = not_ready_since.unwrap_or(now);
    if now.saturating_duration_since(since) > limit { Slot::Recreate } else { Slot::Skip { since } }
}

/// The GPU device as far as scheduling is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    /// A device exists.
    Ready,
    /// No device; one is (re)created at the given time (`None` = not planned: nothing needs
    /// it, or GPU work is disabled).
    Missing(Option<Instant>),
}

/// Everything [`next_deadline`] considers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wakeups {
    /// The render device.
    pub device: DeviceState,
    /// Wallpaper surfaces.
    pub surfaces: Vec<SurfaceFrame>,
    /// A shader rendered into the RGB canvas (an effect, or a wallpaper while its surface is
    /// paused): its pacer deadline (`Some(None)` = due now).
    pub canvas: Option<Option<Instant>>,
    /// Programs on probation and suspects on trial (see [`crate::gpu_guard`]): when a test
    /// frame is checked next or a trial ends.
    pub probes: Option<Instant>,
    /// Objects of the render device that could not be created (the RGB canvas target): when
    /// they are tried again (see [`Retry`]).
    pub retry: Option<Instant>,
    /// GPU work stopped or on the software rasterizer (independent of the device): when the
    /// lockout ends or the next look for a hardware GPU is due.
    pub guard: Option<Instant>,
    /// Screen capture for the RGB canvas (it uses its own device): its pacer deadline.
    pub capture: Option<Option<Instant>>,
    /// RGB device updates: their pacer deadline.
    pub devices: Option<Option<Instant>>,
}

/// When the render thread must wake up next (`None` = sleep until a command arrives). Consumers
/// of the render device count only while it exists; without it, only its re-creation does.
#[must_use]
pub fn next_deadline(w: &Wakeups, now: Instant) -> Option<Instant> {
    let mut next: Option<Instant> = None;
    let mut consider = |t: Instant| next = Some(next.map_or(t, |n: Instant| n.min(t)));
    match w.device {
        DeviceState::Missing(retry) => {
            if let Some(t) = retry {
                consider(t);
            }
        }
        DeviceState::Ready => {
            for s in &w.surfaces {
                if let Some(t) = s.next_due(now) {
                    consider(t);
                }
            }
            if let Some(d) = w.canvas {
                consider(d.unwrap_or(now));
            }
            for t in [w.probes, w.retry].into_iter().flatten() {
                consider(t);
            }
        }
    }
    if let Some(t) = w.guard {
        consider(t);
    }
    if let Some(d) = w.capture {
        consider(d.unwrap_or(now));
    }
    if let Some(d) = w.devices {
        consider(d.unwrap_or(now));
    }
    next
}

/// Retries of something that keeps failing (a GPU object that cannot be created): the delay
/// starts at `min` and doubles with every failure in a row up to `max`, and only the first
/// failure of a series is worth a warning, so a lasting failure neither keeps the render thread
/// busy nor fills the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retry {
    min: Duration,
    max: Duration,
    failures: u32,
    next: Option<Instant>,
}

impl Retry {
    /// A retry schedule starting at `min`, doubling up to `max`.
    #[must_use]
    pub const fn new(min: Duration, max: Duration) -> Self {
        Self { min, max, failures: 0, next: None }
    }

    /// Whether an attempt may be made at `now`.
    #[must_use]
    pub fn ready(&self, now: Instant) -> bool {
        self.next.is_none_or(|t| now >= t)
    }

    /// When the next attempt may be made (`None` = now, nothing failed).
    #[must_use]
    pub const fn next(&self) -> Option<Instant> {
        self.next
    }

    /// Records a failed attempt at `now` and returns the delay until the next one, and whether
    /// this is the first failure in a row (log it as a warning; the others are repeats).
    pub fn failed(&mut self, now: Instant) -> (Duration, bool) {
        let first = self.failures == 0;
        let delay = self.min.saturating_mul(1 << self.failures.min(16)).min(self.max);
        self.failures = self.failures.saturating_add(1);
        self.next = Some(now + delay);
        (delay, first)
    }

    /// Records a successful attempt: the next failure starts a new series.
    pub fn succeeded(&mut self) {
        self.failures = 0;
        self.next = None;
    }
}

/// Measured frame rate, CPU and GPU frame time, averaged over about a second.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameStats {
    window_start: Option<Instant>,
    frames_in_window: u32,
    busy_in_window: Duration,
    gpu_sum: f64,
    gpu_samples: u32,
    /// Frames per second over the last full window.
    pub fps: f32,
    /// Average CPU time to record and present a frame, in milliseconds.
    pub frame_ms: f32,
    /// Average GPU time of a frame in milliseconds (from timestamp queries), if measured.
    pub gpu_ms: Option<f32>,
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
            if self.gpu_samples > 0 {
                self.gpu_ms = Some((self.gpu_sum / f64::from(self.gpu_samples)) as f32);
            }
            self.window_start = Some(now);
            self.frames_in_window = 0;
            self.busy_in_window = Duration::ZERO;
            self.gpu_sum = 0.0;
            self.gpu_samples = 0;
        }
    }

    /// Records the GPU time of a frame (measurements arrive a few frames late).
    pub fn record_gpu(&mut self, ms: f64) {
        if ms.is_finite() && ms >= 0.0 {
            self.gpu_sum += ms;
            self.gpu_samples += 1;
        }
    }

    /// Marks the consumer as idle (fps 0) without losing the last frame times.
    pub fn idle(&mut self) {
        self.fps = 0.0;
        self.window_start = None;
        self.frames_in_window = 0;
        self.busy_in_window = Duration::ZERO;
        self.gpu_sum = 0.0;
        self.gpu_samples = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn pacer_keeps_a_fixed_grid() {
        let t0 = Instant::now();
        let mut p = Pacer::new(10);
        assert!(p.is_due(t0));
        p.frame_done(t0);
        assert_eq!(p.deadline(), Some(t0 + MS(100)));
        assert!(!p.is_due(t0 + MS(99)));
        assert!(p.is_due(t0 + MS(100)));
        // Waking up 5 ms late does not shift the grid.
        p.frame_done(t0 + MS(105));
        assert_eq!(p.deadline(), Some(t0 + MS(200)));
        // A long stall restarts the grid instead of bursting.
        p.frame_done(t0 + MS(1000));
        assert_eq!(p.deadline(), Some(t0 + MS(1100)));
        p.reset();
        assert!(p.is_due(t0));
    }

    /// Anchored pacers with the same rate are due at the same moments, however they started,
    /// late frames do not shift their grid, and a pacer that fell behind skips ahead.
    #[test]
    fn anchored_pacers_share_a_grid() {
        let epoch = Instant::now();
        let mut a = Pacer::new(20);
        let mut b = Pacer::new(20);
        a.set_anchor(Some(epoch));
        b.set_anchor(Some(epoch));
        assert!(a.is_due(epoch + MS(7)), "the first frame is due at once");
        a.frame_done(epoch + MS(7));
        b.frame_done(epoch + MS(31));
        assert_eq!(a.deadline(), Some(epoch + MS(50)));
        assert_eq!(b.deadline(), Some(epoch + MS(50)), "both on the same grid point");
        a.frame_done(epoch + MS(53));
        assert_eq!(a.deadline(), Some(epoch + MS(100)), "a late frame keeps the grid");
        b.frame_done(epoch + MS(1234));
        assert_eq!(b.deadline(), Some(epoch + MS(1250)), "no catch-up burst");
        // A different rate on the same anchor: every other point coincides.
        let mut c = Pacer::new(40);
        c.set_anchor(Some(epoch));
        c.frame_done(epoch + MS(60));
        assert_eq!(c.deadline(), Some(epoch + MS(75)));
        // Leaving the grid: the next frame is due at once, then a grid of its own.
        c.set_anchor(None);
        assert!(c.is_due(epoch + MS(61)));
        c.frame_done(epoch + MS(61));
        assert_eq!(c.deadline(), Some(epoch + MS(86)));
    }

    /// The surfaces of the desktop canvas share one time: the first frame of a moment advances
    /// it, every other surface reads the same value; it stops while all of them pause, and a
    /// monitor that resumes takes the others' time.
    #[test]
    fn shared_clocks_give_every_monitor_the_same_time() {
        let t0 = Instant::now();
        let mut shared = SharedClock::default();
        let (mut left, mut right) = (ShaderClock::default(), ShaderClock::default());
        for c in [&mut left, &mut right] {
            c.set_interval(MS(50));
        }
        let a = left.tick_shared(t0, &mut shared);
        let b = right.tick_shared(t0, &mut shared);
        assert_eq!((a.time, b.time), (0.0, 0.0));
        for i in 1..=40 {
            let now = t0 + MS(50 * i);
            let (a, b) = (left.tick_shared(now, &mut shared), right.tick_shared(now, &mut shared));
            assert_eq!(a.time, b.time, "frame {i}: the same moment shows the same time");
            assert_eq!((a.frame, b.frame), (i as u32, i as u32));
            assert!((a.delta - 0.05).abs() < 1e-6 && (b.delta - 0.05).abs() < 1e-6);
        }
        assert!((shared.seconds() - 2.0).abs() < 1e-9);
        // The right monitor is covered for 10 s while the left one keeps rendering.
        right.pause();
        for i in 41..=240 {
            left.tick_shared(t0 + MS(50 * i), &mut shared);
        }
        let back = t0 + MS(50 * 241);
        let (a, b) = (left.tick_shared(back, &mut shared), right.tick_shared(back, &mut shared));
        assert_eq!(a.time, b.time, "the resumed monitor continues at the others' time");
        assert!((a.time - 12.05).abs() < 1e-3, "{}", a.time);
        assert_eq!(b.delta, 0.0, "its own delta does not count the pause");
        // Both paused for a minute: the shared time stops (the gap counts as at most max_gap).
        let later = back + Duration::from_secs(60);
        left.pause();
        right.pause();
        let a = left.tick_shared(later, &mut shared);
        assert!((a.time - 12.15).abs() < 1e-3, "{}", a.time);
        assert_eq!(right.tick_shared(later, &mut shared).time, a.time);
        // An earlier moment never moves it back.
        assert_eq!(shared.advance(back, MS(100)), shared.seconds());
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
    fn clock_freezes_while_paused_and_bounds_hitches() {
        let t0 = Instant::now();
        let mut c = ShaderClock::default();
        c.set_interval(Pacer::new(30).interval());
        assert_eq!(c.max_gap(), MAX_DELTA, "two frames at 30 fps are less than the minimum bound");
        let a = c.tick(t0);
        assert_eq!((a.time, a.delta, a.frame), (0.0, 0.0, 0));
        let b = c.tick(t0 + MS(50));
        assert!((b.time - 0.05).abs() < 1e-6 && (b.delta - 0.05).abs() < 1e-6 && b.frame == 1);
        // A 10 s hitch counts as at most the bound.
        let d = c.tick(t0 + Duration::from_secs(10));
        assert!((d.delta - 0.1).abs() < 1e-6);
        c.pause();
        let e = c.tick(t0 + Duration::from_secs(100));
        assert_eq!(e.delta, 0.0, "time does not advance across a pause");
        assert!((e.time - 0.15).abs() < 1e-5);
        c.restart();
        assert_eq!(c.tick(t0).frame, 0);
        assert_eq!(c.max_gap(), MAX_DELTA, "a restart keeps the interval");
    }

    #[test]
    fn low_frame_rates_count_every_frame_gap_in_full() {
        for fps in [1, 2, 5, 10, 30, 60] {
            let mut pacer = Pacer::new(fps);
            let mut clock = ShaderClock::default();
            clock.set_interval(pacer.interval());
            let t0 = Instant::now();
            clock.tick(t0);
            pacer.frame_done(t0);
            let mut last = None;
            // Ten seconds of frames, one of them 20 % late.
            for i in 0..fps * 10 {
                let mut at = pacer.deadline().unwrap();
                if i == 3 {
                    at += pacer.interval() / 5;
                }
                last = Some(clock.tick(at));
                pacer.frame_done(at);
            }
            let t = last.unwrap().time;
            assert!((t - 10.0).abs() < 0.25, "{fps} fps: time = {t} after 10 s");
        }
        // Without a known interval, gaps of up to two seconds count.
        let mut c = ShaderClock::default();
        let t0 = Instant::now();
        c.tick(t0);
        assert!((c.tick(t0 + Duration::from_secs(1)).delta - 1.0).abs() < 1e-6);
        assert!((c.tick(t0 + Duration::from_secs(9)).delta - 2.0).abs() < 1e-6);
    }

    #[test]
    fn clock_wraps_and_continues_from_another_clock() {
        let mut c = ShaderClock { seconds: TIME_WRAP_SECONDS - 0.05, frame: u32::MAX, ..ShaderClock::default() };
        let t0 = Instant::now();
        c.tick(t0);
        let t = c.tick(t0 + MS(100));
        assert!(t.time < 0.06, "{}", t.time);
        assert_eq!(t.frame, 0, "frame counter wraps");

        let mut source = ShaderClock::default();
        source.tick(t0);
        source.tick(t0 + MS(1500));
        let mut follower = ShaderClock::default();
        follower.set_interval(MS(500));
        follower.tick(t0);
        follower.continue_from(&source);
        // The gap until the follower's next frame is not counted: it continues at 1.5 s.
        let f = follower.tick(t0 + Duration::from_secs(60));
        assert!((f.time - 1.5).abs() < 1e-5 && f.delta == 0.0 && f.frame == 2, "{f:?}");
        assert_eq!(follower.max_gap(), Duration::from_secs(1), "keeps its own interval");
    }

    fn surface(showing: Showing, paused: bool, needs_frame: bool) -> SurfaceFrame {
        SurfaceFrame {
            showing,
            paused,
            needs_frame,
            has_swap_chain: true,
            swap_retry: None,
            deadline: None,
            layered: false,
        }
    }

    #[test]
    fn surfaces_render_at_their_rate_and_the_fallback_once() {
        let t0 = Instant::now();
        let later = t0 + MS(33);
        let mut s = surface(Showing::Program, false, false);
        s.deadline = Some(later);
        assert!(!s.due(t0));
        assert!(s.due(later));
        assert_eq!(s.next_due(t0), Some(later));

        // Paused: nothing to do, unless a frame is needed (e.g. a resized swap chain).
        s.paused = true;
        assert!(!s.due(later));
        assert_eq!(s.next_due(t0), None, "a paused surface sleeps");
        s.needs_frame = true;
        assert!(s.due(t0));
        assert_eq!(s.next_due(t0), Some(later), "the needed frame waits for its slot");

        // The fallback colour is drawn once and then costs nothing (P5-N2).
        let mut f = surface(Showing::Fallback, false, true);
        assert!(f.due(t0));
        assert_eq!(f.next_due(t0), Some(t0));
        f.needs_frame = false;
        f.deadline = Some(later);
        assert!(!f.due(later + MS(1000)), "no frames at the package's rate");
        assert_eq!(f.next_due(t0), None);
        // With image layers it keeps ticking (to follow the cursor), but not while paused.
        f.layered = true;
        assert!(!f.due(t0) && f.due(later));
        assert_eq!(f.next_due(t0), Some(later));
        f.paused = true;
        assert!(!f.due(later));
        assert_eq!(f.next_due(t0), None, "paused layers do not look at the cursor");

        // Nothing to show yet: wait for the program (its arrival wakes the thread).
        let n = surface(Showing::Nothing, false, true);
        assert!(!n.due(t0));
        assert_eq!(n.next_due(t0), None);

        // Without a swap chain the retry time counts.
        let mut r = surface(Showing::Program, false, false);
        r.has_swap_chain = false;
        r.swap_retry = Some(t0 + MS(2000));
        assert_eq!(r.next_due(t0), Some(t0 + MS(2000)));
        r.swap_retry = None;
        assert_eq!(r.next_due(t0), Some(t0));
    }

    /// A still image is drawn once and then costs nothing; with layers (or widgets) over it the
    /// surface keeps ticking, but not while paused.
    #[test]
    fn still_images_are_drawn_when_needed_only() {
        let t0 = Instant::now();
        let later = t0 + MS(33);
        let mut s = surface(Showing::Still, false, true);
        assert!(s.due(t0) && s.next_due(t0) == Some(t0), "the first frame");
        s.needs_frame = false;
        s.deadline = Some(later);
        assert!(!s.due(later + MS(10_000)), "nothing more without layers");
        assert_eq!(s.next_due(t0), None, "no timer at all");
        s.layered = true;
        assert!(s.due(later) && s.next_due(t0) == Some(later), "layers look at the cursor");
        s.paused = true;
        assert!(!s.due(later) && s.next_due(t0).is_none(), "paused: nothing");
    }

    #[test]
    fn frame_slots_never_queue_more_than_one_frame() {
        let t0 = Instant::now();
        let limit = Duration::from_secs(3);
        assert_eq!(frame_slot(true, false, None, t0, limit), Slot::Render, "a held slot is used");
        assert_eq!(frame_slot(false, true, Some(t0), t0 + MS(10), limit), Slot::Render);
        assert_eq!(frame_slot(false, false, None, t0, limit), Slot::Skip { since: t0 });
        assert_eq!(frame_slot(false, false, Some(t0), t0 + MS(2999), limit), Slot::Skip { since: t0 });
        assert_eq!(frame_slot(false, false, Some(t0), t0 + MS(3001), limit), Slot::Recreate);
    }

    #[test]
    fn next_deadline_takes_the_earliest_consumer() {
        let t0 = Instant::now();
        let at = |ms| t0 + MS(ms);
        let mut s = surface(Showing::Program, false, false);
        s.deadline = Some(at(33));
        let mut w = Wakeups {
            device: DeviceState::Ready,
            surfaces: vec![s, surface(Showing::Program, true, false)],
            canvas: Some(Some(at(20))),
            probes: None,
            retry: None,
            guard: None,
            capture: None,
            devices: Some(Some(at(50))),
        };
        assert_eq!(next_deadline(&w, t0), Some(at(20)));
        w.canvas = Some(None);
        assert_eq!(next_deadline(&w, t0), Some(t0), "a canvas frame is due now");
        w.canvas = None;
        w.probes = Some(at(5));
        assert_eq!(next_deadline(&w, t0), Some(at(5)), "a probe is checked soon");
        w.retry = Some(at(3));
        assert_eq!(next_deadline(&w, t0), Some(at(3)), "a failed canvas target is retried");
        w.probes = None;
        w.retry = None;

        // Without a device only its re-creation (and the device-free consumers) count.
        w.device = DeviceState::Missing(Some(at(1000)));
        w.probes = Some(at(5));
        w.retry = Some(at(3));
        assert_eq!(next_deadline(&w, t0), Some(at(50)));
        w.devices = None;
        assert_eq!(next_deadline(&w, t0), Some(at(1000)));
        w.capture = Some(Some(at(100)));
        assert_eq!(next_deadline(&w, t0), Some(at(100)), "capture has its own device");
        w.capture = None;
        w.device = DeviceState::Missing(None);
        assert_eq!(next_deadline(&w, t0), None, "nothing to do: sleep until a command arrives");
        w.guard = Some(at(600_000));
        assert_eq!(next_deadline(&w, t0), Some(at(600_000)), "the end of a GPU lockout");

        // Everything paused: no timer at all.
        let idle = Wakeups {
            device: DeviceState::Ready,
            surfaces: vec![surface(Showing::Program, true, false), surface(Showing::Fallback, false, false)],
            canvas: None,
            probes: None,
            retry: None,
            guard: None,
            capture: None,
            devices: None,
        };
        assert_eq!(next_deadline(&idle, t0), None);
    }

    #[test]
    fn retries_back_off_and_warn_once() {
        let t0 = Instant::now();
        let mut r = Retry::new(MS(1000), MS(30_000));
        assert!(r.ready(t0) && r.next().is_none());
        assert_eq!(r.failed(t0), (MS(1000), true));
        assert!(!r.ready(t0 + MS(999)) && r.ready(t0 + MS(1000)));
        assert_eq!(r.next(), Some(t0 + MS(1000)));
        let delays: Vec<(Duration, bool)> = (0..6).map(|_| r.failed(t0)).collect();
        assert_eq!(
            delays,
            [
                (MS(2000), false),
                (MS(4000), false),
                (MS(8000), false),
                (MS(16_000), false),
                (MS(30_000), false),
                (MS(30_000), false)
            ]
        );
        r.succeeded();
        assert!(r.ready(t0) && r.next().is_none());
        assert_eq!(r.failed(t0), (MS(1000), true), "a new series warns again");
    }

    #[test]
    fn stats_average_over_a_second() {
        let t0 = Instant::now();
        let mut s = FrameStats::default();
        for i in 0..=30 {
            s.record(t0 + Duration::from_millis(i * 1000 / 30), Duration::from_millis(2));
            if i > 0 {
                s.record_gpu(if i % 2 == 0 { 3.0 } else { 5.0 });
            }
        }
        assert!((s.fps - 30.0).abs() < 0.01, "{}", s.fps);
        assert!((s.frame_ms - 2.0).abs() < 0.01);
        assert!((s.gpu_ms.unwrap() - 4.0).abs() < 0.2, "{:?}", s.gpu_ms);
        assert_eq!(s.frames, 31);
        s.record_gpu(f64::NAN);
        s.idle();
        assert_eq!(s.fps, 0.0);
        assert!(s.gpu_ms.is_some(), "the last measurement is kept");
    }
}

#[cfg(test)]
mod review_p5 {
    use super::*;

    /// REVIEW P5-M1: a package with `fps = 5` (or `[wallpaper] fps = 5`, `[rgb] fps = 5`)
    /// renders every 200 ms, but `ShaderClock::tick` clamps every delta to MAX_DELTA (100 ms),
    /// so `time` advances at half the wall clock speed (at 1 fps: a tenth).
    #[test]
    fn review_low_frame_rates_keep_real_time() {
        let t0 = Instant::now();
        let mut pacer = Pacer::new(5);
        let mut clock = ShaderClock::default();
        let mut last = clock.tick(t0);
        pacer.frame_done(t0);
        for _ in 0..10 {
            let now = pacer.deadline().unwrap();
            last = clock.tick(now);
            pacer.frame_done(now);
        }
        assert!((last.time - 2.0).abs() < 0.01, "time = {} after 2 s of rendering at 5 fps", last.time);
    }
}

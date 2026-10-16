//! How the effect executor moves windows: the decision for each position request and the state
//! of the mover thread (animations and delayed position fix-ups).
//!
//! Portable, so that the desktop simulation of the manager tests runs exactly this logic; the
//! Windows executor (`win::platform`) and the mover thread (`win::mover`) only add the Win32
//! calls.
//!
//! The rule that keeps windows where the window manager believes them: **every position request
//! supersedes whatever the mover still has planned for the window.** A direct move cancels a
//! running animation and a pending fix-up (or replaces the fix-up with its own), and an animation
//! replaces both. A fix-up of an earlier frame that ran after a later move would put the window
//! back over its neighbour.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

use tessera_core::Rect;
use tessera_core::settings::{AnimationSettings, Easing};

/// Delay of the position fix-up after a move to another monitor (or a move of a window whose
/// invisible borders are not known yet).
pub const FIXUP_DELAY: Duration = Duration::from_millis(150);

/// How long a frame Tessera asked a window to take before its current target counts as one of
/// its own when a location change reports it (see [`EarlierTargets`]).
pub const STALE_FRAME_MS: u64 = 1_000;

/// The frames Tessera asked a window to take before its current target, the latest few with the
/// time (milliseconds). A location change that reports one of them shortly after is the late
/// notification of Tessera's own earlier move, not a move of the user or the application
/// (`Win+Arrow` lands on a frame Tessera did not ask for).
#[derive(Debug, Clone, Default)]
pub struct EarlierTargets(Vec<(Rect, u64)>);

impl EarlierTargets {
    /// How many earlier frames are kept.
    const KEPT: usize = 3;

    /// The target `old` was replaced at `now`.
    pub fn replaced(&mut self, old: Rect, now: u64) {
        self.0.retain(|(r, _)| *r != old);
        self.0.push((old, now));
        if self.0.len() > Self::KEPT {
            self.0.remove(0);
        }
    }

    /// Whether `frame`, reported at `now`, is an earlier target of the last [`STALE_FRAME_MS`].
    #[must_use]
    pub fn reports_own(&self, frame: Rect, now: u64) -> bool {
        self.0.iter().any(|(r, at)| *r == frame && now.saturating_sub(*at) < STALE_FRAME_MS)
    }
}

/// Requests for the mover. `K` identifies a window (the raw handle value on Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveCmd<K> {
    /// Animate from `from` to `to` (window rectangles, invisible borders included). Replaces a
    /// pending fix-up; a running animation continues from where it is.
    Animate {
        /// The window.
        window: K,
        /// Start rectangle.
        from: Rect,
        /// Target rectangle.
        to: Rect,
        /// Duration.
        duration: Duration,
        /// Easing curve.
        easing: Easing,
        /// Frames per second.
        fps: u32,
    },
    /// The window was moved directly (or is about to be hidden, moved by the user or is gone):
    /// stop animating it and drop its pending fix-up.
    Cancel(K),
    /// The window was moved directly: stop animating it, and check its position after `delay`
    /// and correct it to show the visible frame `frame`. Replaces a pending fix-up.
    Fixup {
        /// The window.
        window: K,
        /// Desired visible frame.
        frame: Rect,
        /// Delay.
        delay: Duration,
    },
}

/// What the executor does for a position request of a window that is not minimized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionPlan<K> {
    /// Sent to the mover before the window is moved.
    pub mover: MoveCmd<K>,
    /// Number of direct (asynchronous) `SetWindowPos` calls with the window rectangle: none
    /// when the move is animated, two for a move to another monitor (the first one changes the
    /// window's DPI and the application resizes itself; the second one, queued behind the DPI
    /// change, and the fix-up restore the exact frame).
    pub moves: u8,
}

/// Decides how a window is moved to the visible frame `frame` (`target` is the window rectangle
/// that shows it). `borders_known`: the invisible borders of the window could be measured (or are
/// known from earlier); otherwise the position is corrected once they can be. `animation`: the
/// request asks for an animation, animations are enabled and the window is visible, with the
/// current window rectangle.
#[must_use]
pub fn plan_position<K: Copy>(
    window: K,
    frame: Rect,
    target: Rect,
    borders_known: bool,
    cross_monitor: bool,
    animation: Option<(Rect, &AnimationSettings)>,
) -> PositionPlan<K> {
    if let Some((from, settings)) = animation
        && borders_known
        && !cross_monitor
    {
        let mover = MoveCmd::Animate {
            window,
            from,
            to: target,
            duration: Duration::from_millis(u64::from(settings.duration_ms)),
            easing: settings.easing,
            fps: settings.fps,
        };
        return PositionPlan { mover, moves: 0 };
    }
    if cross_monitor || !borders_known {
        let mover = MoveCmd::Fixup { window, frame, delay: FIXUP_DELAY };
        return PositionPlan { mover, moves: if cross_monitor { 2 } else { 1 } };
    }
    PositionPlan { mover: MoveCmd::Cancel(window), moves: 1 }
}

/// What the mover has to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveAction<K> {
    /// Move the window to this window rectangle (an animation frame).
    SetPos(K, Rect),
    /// Correct the window to show this visible frame (if it does not already).
    Fixup(K, Rect),
}

#[derive(Debug, Clone, Copy)]
struct Animation {
    from: Rect,
    to: Rect,
    start: Duration,
    duration: Duration,
    easing: Easing,
    frame: Duration,
    last: Rect,
}

impl Animation {
    fn at(&self, now: Duration) -> (Rect, bool) {
        let elapsed = now.saturating_sub(self.start);
        if elapsed >= self.duration || self.duration.is_zero() {
            return (self.to, true);
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        (interpolate(self.from, self.to, self.easing.apply(t)), false)
    }
}

fn lerp(a: i32, b: i32, t: f32) -> i32 {
    (a as f32 + (b as f32 - a as f32) * t).round() as i32
}

/// Interpolates between two rectangles.
#[must_use]
pub fn interpolate(from: Rect, to: Rect, t: f32) -> Rect {
    Rect::new(
        lerp(from.x, to.x, t),
        lerp(from.y, to.y, t),
        lerp(from.width, to.width, t),
        lerp(from.height, to.height, t),
    )
}

/// The mover's animations and pending fix-ups. Times are durations since an arbitrary epoch
/// (the start of the mover thread, the simulated clock).
#[derive(Debug)]
pub struct MoverState<K> {
    animations: HashMap<K, Animation>,
    fixups: HashMap<K, (Rect, Duration)>,
}

impl<K> Default for MoverState<K> {
    fn default() -> Self {
        Self { animations: HashMap::new(), fixups: HashMap::new() }
    }
}

impl<K: Copy + Eq + Hash> MoverState<K> {
    /// Takes a request.
    pub fn handle(&mut self, cmd: MoveCmd<K>, now: Duration) {
        match cmd {
            MoveCmd::Animate { window, from, to, duration, easing, fps } => {
                // Continue from the current animated position when re-targeted mid-flight.
                let from = self.animations.get(&window).map_or(from, |a| a.last);
                let frame = Duration::from_millis(1000 / u64::from(fps.clamp(10, 240)));
                self.animations.insert(window, Animation { from, to, start: now, duration, easing, frame, last: from });
                self.fixups.remove(&window);
            }
            MoveCmd::Cancel(window) => {
                self.animations.remove(&window);
                self.fixups.remove(&window);
            }
            MoveCmd::Fixup { window, frame, delay } => {
                self.animations.remove(&window);
                self.fixups.insert(window, (frame, now + delay));
            }
        }
    }

    /// How long the mover may sleep (`None`: until the next request).
    #[must_use]
    pub fn next_wakeup(&self, now: Duration) -> Option<Duration> {
        let next_frame = self.animations.values().map(|a| a.frame).min();
        let next_fixup = self.fixups.values().map(|(_, at)| at.saturating_sub(now)).min();
        match (next_frame, next_fixup) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Whether nothing is planned.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.animations.is_empty() && self.fixups.is_empty()
    }

    /// Advances the animations and takes the due fix-ups.
    pub fn due(&mut self, now: Duration) -> Vec<MoveAction<K>> {
        let mut actions = Vec::new();
        self.animations.retain(|w, a| {
            let (rect, done) = a.at(now);
            if rect != a.last || done {
                actions.push(MoveAction::SetPos(*w, rect));
                a.last = rect;
            }
            !done
        });
        let due: Vec<K> = self.fixups.iter().filter(|(_, (_, at))| *at <= now).map(|(w, _)| *w).collect();
        for w in due {
            if let Some((frame, _)) = self.fixups.remove(&w) {
                actions.push(MoveAction::Fixup(w, frame));
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn interpolation_endpoints() {
        let a = Rect::new(0, 0, 100, 100);
        let b = Rect::new(100, 50, 300, 200);
        assert_eq!(interpolate(a, b, 0.0), a);
        assert_eq!(interpolate(a, b, 1.0), b);
        assert_eq!(interpolate(a, b, 0.5), Rect::new(50, 25, 200, 150));
    }

    /// Replays position requests (frame = window rectangle) and returns where the window ends up.
    fn replay(requests: &[(u64, Rect, bool)], animation: Option<&AnimationSettings>, until: u64) -> Rect {
        let mut mover = MoverState::default();
        let mut at = Rect::default();
        let apply = |actions: Vec<MoveAction<u8>>, at: &mut Rect| {
            for a in actions {
                match a {
                    MoveAction::SetPos(_, r) | MoveAction::Fixup(_, r) => *at = r,
                }
            }
        };
        for &(t, rect, cross) in requests {
            apply(mover.due(ms(t)), &mut at);
            let plan = plan_position(0u8, rect, rect, true, cross, animation.map(|s| (at, s)));
            mover.handle(plan.mover, ms(t));
            if plan.moves > 0 {
                at = rect;
            }
        }
        apply(mover.due(ms(until)), &mut at);
        at
    }

    #[test]
    fn a_later_move_supersedes_the_fixup_of_a_monitor_change() {
        let first = Rect::new(1920, 0, 1920, 1040);
        let second = Rect::new(2880, 0, 960, 1040);
        let requests = [(1_000, first, true), (1_033, second, false)];
        assert_eq!(replay(&requests, None, 2_000), second, "animations off");
        let on = AnimationSettings { enabled: true, ..AnimationSettings::default() };
        assert_eq!(replay(&requests, Some(&on), 2_000), second, "animations on");
        // Without a later move the fix-up restores the frame of the monitor change.
        assert_eq!(replay(&requests[..1], None, 2_000), first);
    }

    #[test]
    fn a_monitor_change_supersedes_a_running_animation() {
        let on = AnimationSettings { enabled: true, duration_ms: 500, ..AnimationSettings::default() };
        let a = Rect::new(0, 0, 960, 1040);
        let b = Rect::new(1920, 0, 960, 1040);
        assert_eq!(
            replay(&[(0, a, false), (1, Rect::new(500, 0, 960, 1040), false), (100, b, true)], Some(&on), 2_000),
            b
        );
    }

    #[test]
    fn unknown_borders_are_corrected_and_never_animated() {
        let on = AnimationSettings { enabled: true, ..AnimationSettings::default() };
        let r = Rect::new(10, 10, 100, 100);
        let plan = plan_position(1u8, r, r, false, false, Some((Rect::default(), &on)));
        assert_eq!(plan, PositionPlan { mover: MoveCmd::Fixup { window: 1, frame: r, delay: FIXUP_DELAY }, moves: 1 });
        let plan = plan_position(1u8, r, r, true, false, None);
        assert_eq!(plan, PositionPlan { mover: MoveCmd::Cancel(1), moves: 1 });
    }
}

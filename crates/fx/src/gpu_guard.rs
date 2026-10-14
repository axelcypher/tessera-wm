//! Protection against shaders that hang the GPU (pure decision logic).
//!
//! A pixel shader with an endless (or extremely long) loop keeps the GPU busy until Windows'
//! timeout detection and recovery (TDR) resets it, about two seconds later: the whole desktop
//! freezes, every application loses its GPU device, and repeated resets within a minute can
//! crash the system. Recreating the device and running the same program again would repeat
//! that forever. [`GpuGuard`] decides, from what the render thread observes, which programs
//! are to blame and when to stop using the GPU for a while:
//!
//! 1. **Probation.** A new program first renders one frame into a 16×16 target and the render
//!    thread waits for the GPU to finish it (an event query) before the program is shown at
//!    full size. A probe that does not finish within [`PROBE_TIMEOUT`] or takes longer than
//!    [`PROBE_SLOW`] of GPU time fails the program ([`GpuGuard::probe_failed`]).
//! 2. **Blame.** When the device is lost ([`GpuGuard::device_lost`]), a program is a candidate
//!    if it was on probation (its test frame had not finished), if it started rendering at
//!    full size within [`RECENT_START`] before a loss the driver attributes to us
//!    (`DXGI_ERROR_DEVICE_HUNG`), or if it was running at two losses within [`HISTORY`] that
//!    may be ours (a hang that depends on time or parameters). Built-in programs are never
//!    candidates (they are known to finish quickly; repeated losses while they run lead to the
//!    lockout instead), and a loss that comes with a driver update or an adapter change
//!    ([`LossCause::Removed`]) blames nobody.
//!    * A single candidate is **quarantined**: it shows the fallback colour with the error
//!      "GPU timeout" and is only tried again when its source changes (a new
//!      [`crate::package::Program::hash`]) or the user asks for it ([`GpuGuard::reset`]).
//!    * Several candidates of one loss (a wallpaper and an effect that started together) are
//!      **suspects**: they are started again one at a time ([`GpuGuard::admit`]); the others
//!      wait meanwhile. A suspect that renders for [`RECENT_START`] without a loss is cleared
//!      ([`GpuGuard::check_trial`]); a suspect that is a candidate again is quarantined. So
//!      the innocent program runs again and the culprit is still caught.
//! 3. **Lockout.** [`MAX_LOSSES`] losses within [`HISTORY`] that may be ours (hung, reset or
//!    unknown; not a removed device) stop GPU work for [`LOCKOUT_MIN`]: no device is created
//!    (the service reports it in its status and with a `gpu-disabled` notification). The
//!    lockout ends by itself ([`GpuGuard::expire`]), earlier when the GPUs of the PC change
//!    ([`GpuGuard::adapters_changed`]: a driver update gives the adapter a new id) or when the
//!    user asks for it ([`GpuGuard::reset`]). For [`HISTORY`] after a lockout ended a single loss
//!    that may be ours locks out again, each time for twice as long (up to [`LOCKOUT_MAX`]): a
//!    real hang loop costs one more reset per lockout, at growing intervals, while a burst of
//!    losses from a driver installation or another application passes by itself.
//! 4. **No untrusted code without TDR.** The software rasterizer (WARP) has no timeout: an
//!    endless loop would block the render thread and a CPU core forever. On a software device
//!    only built-in packages run ([`may_run`]), throttled hard ([`wallpaper_limits`],
//!    [`canvas_limits`]), and the render thread looks for a hardware GPU again
//!    ([`HardwareRecheck`]).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// How long a probe frame may take to finish before its program fails.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// GPU time above which a 16×16 probe frame fails its program. A full-size frame needs about
/// 8000 times as long at 1080p (one second of GPU time per 0.1 ms here).
pub const PROBE_SLOW: Duration = Duration::from_millis(100);
/// Side length of the probe target.
pub const PROBE_SIZE: u32 = 16;
/// A hang this soon after a program started rendering at full size is blamed on it; a suspect
/// that renders this long without a loss is cleared.
pub const RECENT_START: Duration = Duration::from_secs(15);
/// Window for counting device losses.
pub const HISTORY: Duration = Duration::from_secs(600);
/// Device losses within [`HISTORY`] that stop GPU work.
pub const MAX_LOSSES: usize = 3;
/// Duration of the first lockout.
pub const LOCKOUT_MIN: Duration = Duration::from_secs(600);
/// Longest lockout (after repeated lockouts).
pub const LOCKOUT_MAX: Duration = Duration::from_secs(4 * 3600);

/// Why the device was lost (`ID3D11Device::GetDeviceRemovedReason`, and whether the adapter
/// still exists).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossCause {
    /// `DXGI_ERROR_DEVICE_HUNG`: our own commands took too long (a TDR caused by us).
    Hung,
    /// `DXGI_ERROR_DEVICE_RESET`: the GPU was reset, possibly because of another application.
    Reset,
    /// `DXGI_ERROR_DEVICE_REMOVED` (a driver update, the adapter was removed or disabled), or
    /// the adapter the device was created on is gone (a new driver gives it a new id).
    Removed,
    /// `DXGI_ERROR_DRIVER_INTERNAL_ERROR` or anything else.
    Other,
}

impl LossCause {
    /// Whether the loss may have been caused by our commands (the driver says so, or cannot
    /// tell): only such losses blame programs (besides failed probes) and count towards the
    /// lockout.
    #[must_use]
    pub const fn maybe_ours(self) -> bool {
        matches!(self, Self::Hung | Self::Reset | Self::Other)
    }
}

/// A program the render thread knows at the time of a device loss (or of a trial check).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramRun {
    /// [`crate::package::Program::hash`].
    pub hash: u64,
    /// Its probe frame was submitted but not finished.
    pub probing: bool,
    /// When it rendered its first full-size frame (`None` = it does not run at full size yet).
    pub since: Option<Instant>,
    /// A built-in package (never blamed for a loss).
    pub builtin: bool,
}

/// What to do after a device loss.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Verdict {
    /// Programs to quarantine, with the reason shown to the user.
    pub quarantine: Vec<(u64, String)>,
    /// Programs that became suspects: they start again one at a time.
    pub suspects: Vec<u64>,
    /// GPU work is now stopped, with the reason.
    pub disable: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Loss {
    at: Instant,
    cause: LossCause,
    /// Programs that were running at full size.
    running: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lockout {
    reason: String,
    until: Instant,
}

/// Remembers device losses, quarantined and suspected programs and the lockout. See the
/// module documentation.
#[derive(Debug, Clone, Default)]
pub struct GpuGuard {
    losses: VecDeque<Loss>,
    quarantined: HashMap<u64, String>,
    /// Suspects in the order they were blamed.
    suspects: Vec<u64>,
    /// The suspect that was admitted and has not been cleared yet.
    trial: Option<u64>,
    lockout: Option<Lockout>,
    /// Lockouts in a row (each following within [`HISTORY`] of the end of the previous one).
    strikes: u32,
    /// After a lockout ended: until then a single loss that may be ours locks out again.
    probation: Option<Instant>,
}

/// The message of a program that hung the GPU.
fn timeout_message(detail: &str) -> String {
    format!(
        "GPU timeout: {detail}. The program is not run again until its files change (or `tesserac fx resume`); \
         check loops whose end depends on parameters, time or audio"
    )
}

/// How long the `strike`-th lockout in a row lasts (1-based).
fn lockout_duration(strike: u32) -> Duration {
    LOCKOUT_MIN.saturating_mul(1 << strike.saturating_sub(1).min(16)).min(LOCKOUT_MAX)
}

/// A duration in words ("10 minutes", "4 hours").
fn describe(d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    if minutes >= 120 && minutes.is_multiple_of(60) {
        format!("{} hours", minutes / 60)
    } else {
        format!("{minutes} minutes")
    }
}

impl GpuGuard {
    /// Why `hash` is quarantined, if it is.
    #[must_use]
    pub fn quarantined(&self, hash: u64) -> Option<&str> {
        self.quarantined.get(&hash).map(String::as_str)
    }

    /// Whether `hash` is a suspect (it waits for its turn to start, see [`Self::admit`]).
    #[must_use]
    pub fn is_suspect(&self, hash: u64) -> bool {
        self.suspects.contains(&hash)
    }

    /// Why GPU work is stopped, if it is.
    #[must_use]
    pub fn disabled(&self) -> Option<&str> {
        self.lockout.as_ref().map(|l| l.reason.as_str())
    }

    /// When the current lockout ends by itself.
    #[must_use]
    pub fn lockout_ends(&self) -> Option<Instant> {
        self.lockout.as_ref().map(|l| l.until)
    }

    /// Quarantines a program whose probe frame did not finish within [`PROBE_TIMEOUT`]
    /// (`gpu_time` = `None`) or took longer than [`PROBE_SLOW`]. Returns the message.
    pub fn probe_failed(&mut self, hash: u64, gpu_time: Option<Duration>) -> String {
        let message = timeout_message(&match gpu_time {
            None => format!(
                "a {PROBE_SIZE}x{PROBE_SIZE} pixel test frame did not finish within {} s",
                PROBE_TIMEOUT.as_secs()
            ),
            Some(t) => format!(
                "a {PROBE_SIZE}x{PROBE_SIZE} pixel test frame took {} ms of GPU time (a full-size frame would \
                 take thousands of times as long)",
                t.as_millis()
            ),
        });
        self.suspects.retain(|s| *s != hash);
        self.quarantined.insert(hash, message.clone());
        message
    }

    /// Whether a finished probe frame passes (`gpu_time` = `None` when the GPU could not time
    /// it; the frame finished, so the program does not hang).
    #[must_use]
    pub fn probe_passes(gpu_time: Option<Duration>) -> bool {
        gpu_time.is_none_or(|t| t <= PROBE_SLOW)
    }

    /// Records a device loss and decides which programs are to blame and whether GPU work
    /// stops. `programs` are the programs the render thread knew at the time.
    pub fn device_lost(&mut self, now: Instant, cause: LossCause, programs: &[ProgramRun]) -> Verdict {
        while self.losses.front().is_some_and(|l| now.saturating_duration_since(l.at) > HISTORY) {
            self.losses.pop_front();
        }
        if self.probation.is_some_and(|t| now >= t) {
            // The GPU ran cleanly since the last lockout ended: start counting afresh.
            self.probation = None;
            self.strikes = 0;
        }
        let mut verdict = Verdict::default();
        let candidates: Vec<(u64, String)> = programs
            .iter()
            .filter(|p| !p.builtin && !self.quarantined.contains_key(&p.hash))
            .filter_map(|p| {
                let detail = if p.probing && cause != LossCause::Removed {
                    format!("the GPU stopped responding while it ran a {PROBE_SIZE}x{PROBE_SIZE} pixel test frame")
                } else if cause == LossCause::Hung
                    && p.since.is_some_and(|s| now.saturating_duration_since(s) <= RECENT_START)
                {
                    "the GPU stopped responding (TDR) right after the program started".to_owned()
                } else if cause.maybe_ours()
                    && p.since.is_some()
                    && self.losses.iter().any(|l| l.cause.maybe_ours() && l.running.contains(&p.hash))
                {
                    "the GPU was reset twice while the program was running".to_owned()
                } else {
                    return None;
                };
                Some((p.hash, detail))
            })
            .collect();
        let ambiguous = candidates.len() > 1;
        for (hash, detail) in candidates {
            if ambiguous && !self.suspects.contains(&hash) {
                self.suspects.push(hash);
                verdict.suspects.push(hash);
            } else {
                let message = timeout_message(&detail);
                self.suspects.retain(|s| *s != hash);
                self.quarantined.insert(hash, message.clone());
                verdict.quarantine.push((hash, message));
            }
        }
        // Every program starts again after a loss; the next suspect is admitted afresh.
        self.trial = None;
        self.losses.push_back(Loss {
            at: now,
            cause,
            running: programs.iter().filter(|p| p.since.is_some()).map(|p| p.hash).collect(),
        });
        if self.lockout.is_none() && cause.maybe_ours() {
            let counted = self.losses.iter().filter(|l| l.cause.maybe_ours()).count();
            let again = self.probation.is_some();
            if counted >= MAX_LOSSES || again {
                self.strikes = self.strikes.saturating_add(1);
                let duration = lockout_duration(self.strikes);
                let what = if again {
                    format!(
                        "the GPU device was lost again within {} minutes after GPU work was resumed",
                        HISTORY.as_secs() / 60
                    )
                } else {
                    format!("the GPU device was lost {counted} times within {} minutes", HISTORY.as_secs() / 60)
                };
                let reason = format!(
                    "{what}; animated wallpapers and RGB effects are paused for {} (or until `tesserac fx resume`)",
                    describe(duration)
                );
                self.lockout = Some(Lockout { reason: reason.clone(), until: now + duration });
                self.probation = None;
                verdict.disable = Some(reason);
            }
        }
        verdict
    }

    /// Ends a lockout whose time is up. Returns `true` if GPU work may resume now.
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.lockout.as_ref().is_some_and(|l| now >= l.until) {
            self.lift(now);
            return true;
        }
        false
    }

    /// The GPUs of the PC changed (a driver was installed or updated, an adapter was added or
    /// removed): a lockout ends now. Returns `true` if GPU work may resume now.
    pub fn adapters_changed(&mut self, now: Instant) -> bool {
        if self.lockout.is_none() {
            return false;
        }
        self.lift(now);
        true
    }

    fn lift(&mut self, now: Instant) {
        self.lockout = None;
        self.probation = Some(now + HISTORY);
    }

    /// Whether `hash` may start now. A suspect waits while another suspect is on trial; the
    /// one admitted stays on trial until [`Self::check_trial`] clears it or a loss ends the
    /// trial.
    pub fn admit(&mut self, hash: u64) -> bool {
        if !self.suspects.contains(&hash) {
            return true;
        }
        match self.trial {
            None => {
                self.trial = Some(hash);
                true
            }
            Some(t) => t == hash,
        }
    }

    /// The suspect on trial, if any.
    #[must_use]
    pub const fn trial(&self) -> Option<u64> {
        self.trial
    }

    /// Clears the suspect on trial once it rendered at full size for [`RECENT_START`] without
    /// a loss, and returns it. A suspect that is no longer among `programs` (the programs the
    /// render thread prepares or runs: it failed, or is not wanted any more) ends its trial
    /// and stays a suspect.
    pub fn check_trial(&mut self, now: Instant, programs: &[ProgramRun]) -> Option<u64> {
        let hash = self.trial?;
        match programs.iter().find(|p| p.hash == hash) {
            None => {
                self.trial = None;
                None
            }
            Some(p) if p.since.is_some_and(|s| now.saturating_duration_since(s) >= RECENT_START) => {
                self.trial = None;
                self.suspects.retain(|s| *s != hash);
                Some(hash)
            }
            Some(_) => None,
        }
    }

    /// When the suspect on trial will have rendered long enough to be cleared (`None` while it
    /// does not render at full size yet, or without a trial).
    #[must_use]
    pub fn trial_ends(&self, programs: &[ProgramRun]) -> Option<Instant> {
        let hash = self.trial?;
        programs.iter().find(|p| p.hash == hash)?.since.map(|s| s + RECENT_START)
    }

    /// Lifts the lockout, the quarantine and every suspicion (the user asked to try again).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Whether a program may run on the device: everything on a hardware device; on the software
/// rasterizer (no timeout detection) only built-in packages.
#[must_use]
pub const fn may_run(software_device: bool, builtin: bool) -> bool {
    !software_device || builtin
}

/// The error shown for a package that is not run on the software rasterizer.
pub const SOFTWARE_REFUSED: &str = "not run on the software renderer (WARP: no GPU, or the GPU driver is not available): \
     without a GPU timeout an endless loop in a package's shader would block tessera-fx; only built-in packages run there";

/// Frame rate cap of wallpapers on the software rasterizer.
pub const SOFTWARE_WALLPAPER_FPS: u32 = 5;
/// Render height cap of wallpapers on the software rasterizer (pixels; scaled up to the
/// monitor).
pub const SOFTWARE_RENDER_HEIGHT: u32 = 540;
/// Frame rate cap of the RGB canvas shader (an effect, or a covered wallpaper rendered for the
/// LEDs) on the software rasterizer.
pub const SOFTWARE_CANVAS_FPS: u32 = 15;
/// Largest side of a covered wallpaper rendered for the LEDs on the software rasterizer.
pub const SOFTWARE_PROXY_SIZE: u32 = 256;

/// The frame rate and render height limit (`0` = none) a wallpaper renders with: as planned on
/// a GPU; on the software rasterizer at most [`SOFTWARE_WALLPAPER_FPS`] and
/// [`SOFTWARE_RENDER_HEIGHT`], which cuts the CPU time of a 1080p wallpaper at 20–30 fps to a
/// sixteenth or less.
#[must_use]
pub fn wallpaper_limits(software: bool, fps: u32, max_render_height: u32) -> (u32, u32) {
    if !software {
        return (fps, max_render_height);
    }
    let height = match max_render_height {
        0 => SOFTWARE_RENDER_HEIGHT,
        h => h.min(SOFTWARE_RENDER_HEIGHT),
    };
    (fps.clamp(1, SOFTWARE_WALLPAPER_FPS), height)
}

/// The frame rate and the largest proxy side the RGB canvas shader renders with: as planned on
/// a GPU; on the software rasterizer at most [`SOFTWARE_CANVAS_FPS`] and
/// [`SOFTWARE_PROXY_SIZE`].
#[must_use]
pub fn canvas_limits(software: bool, fps: u32, proxy_max: u32) -> (u32, u32) {
    if software { (fps.clamp(1, SOFTWARE_CANVAS_FPS), proxy_max.min(SOFTWARE_PROXY_SIZE)) } else { (fps, proxy_max) }
}

/// First interval between two looks for a hardware GPU while rendering in software.
pub const HARDWARE_RECHECK: Duration = Duration::from_secs(60);
/// Longest interval between two looks for a hardware GPU.
pub const HARDWARE_RECHECK_MAX: Duration = Duration::from_secs(30 * 60);

/// When to look for a hardware GPU again while the render device is the software rasterizer
/// (the hardware device could not be created, e.g. during a driver installation). A look only
/// lists the adapters; when it finds a hardware adapter the device is recreated, and if that
/// ends on the software rasterizer again the next look waits twice as long. A display change
/// also triggers a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareRecheck {
    interval: Duration,
    next: Option<Instant>,
}

impl Default for HardwareRecheck {
    fn default() -> Self {
        Self { interval: HARDWARE_RECHECK, next: None }
    }
}

impl HardwareRecheck {
    /// A device was created (`software`: on the software rasterizer).
    pub fn device_created(&mut self, now: Instant, software: bool) {
        if software {
            self.next = Some(now + self.interval);
        } else {
            *self = Self::default();
        }
    }

    /// The device was released (no look is needed without one).
    pub fn device_released(&mut self) {
        self.next = None;
    }

    /// When the next look is due (`None` = no look planned).
    #[must_use]
    pub const fn next(&self) -> Option<Instant> {
        self.next
    }

    /// Whether a look is due.
    #[must_use]
    pub fn due(&self, now: Instant) -> bool {
        self.next.is_some_and(|t| now >= t)
    }

    /// A look found no hardware adapter: look again after the current interval.
    pub fn none_found(&mut self, now: Instant) {
        self.next = Some(now + self.interval);
    }

    /// A look found a hardware adapter: the device is recreated. Should it be the software
    /// rasterizer again, the next look waits twice as long.
    pub fn switching(&mut self) {
        self.interval = self.interval.saturating_mul(2).min(HARDWARE_RECHECK_MAX);
        self.next = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(hash: u64, probing: bool, since: Option<Instant>) -> ProgramRun {
        ProgramRun { hash, probing, since, builtin: false }
    }

    fn builtin(hash: u64, since: Option<Instant>) -> ProgramRun {
        ProgramRun { hash, probing: false, since, builtin: true }
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn a_program_on_probation_is_blamed_for_a_loss() {
        let old = Instant::now();
        let t0 = old + secs(3600);
        let mut g = GpuGuard::default();
        let v = g.device_lost(t0, LossCause::Reset, &[run(1, true, None), run(2, false, Some(old))]);
        assert_eq!(v.quarantine.len(), 1);
        assert_eq!(v.quarantine[0].0, 1);
        assert!(v.quarantine[0].1.starts_with("GPU timeout"), "{v:?}");
        assert!(g.quarantined(1).is_some_and(|m| m.contains("test frame")));
        assert!(g.quarantined(2).is_none(), "a long running program is not blamed for one reset");
        assert!(v.disable.is_none() && v.suspects.is_empty());
        // A driver update during the probe is not the program's fault.
        let mut g = GpuGuard::default();
        assert!(g.device_lost(t0, LossCause::Removed, &[run(1, true, None)]).quarantine.is_empty());
    }

    #[test]
    fn a_hang_right_after_a_start_is_blamed_on_the_new_program() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let new = t0 + secs(100);
        let lost = new + secs(3);
        let v = g.device_lost(lost, LossCause::Hung, &[run(1, false, Some(t0)), run(2, false, Some(new))]);
        assert_eq!(v.quarantine.iter().map(|q| q.0).collect::<Vec<_>>(), [2]);
        // The same timing with a loss the driver does not attribute to us blames nobody.
        let mut g = GpuGuard::default();
        assert!(g.device_lost(lost, LossCause::Removed, &[run(2, false, Some(new))]).quarantine.is_empty());
        assert!(g.device_lost(lost, LossCause::Reset, &[run(3, false, Some(new))]).quarantine.is_empty());
    }

    #[test]
    fn a_program_running_during_two_resets_is_blamed() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let long_ago = Some(t0);
        let first = t0 + secs(120);
        assert!(g.device_lost(first, LossCause::Reset, &[run(7, false, long_ago)]).quarantine.is_empty());
        // After the device was recreated, the program runs again for a while.
        let restarted = Some(first + secs(1));
        let second = first + secs(60);
        let v = g.device_lost(second, LossCause::Reset, &[run(7, false, restarted)]);
        assert_eq!(v.quarantine.iter().map(|q| q.0).collect::<Vec<_>>(), [7]);
        assert!(g.quarantined(7).unwrap().contains("twice"));
        // Losses older than the history window are forgotten.
        let mut g = GpuGuard::default();
        let lost = first;
        assert!(g.device_lost(lost, LossCause::Hung, &[run(9, false, long_ago)]).quarantine.is_empty());
        let much_later = lost + HISTORY + secs(1);
        assert!(g.device_lost(much_later, LossCause::Hung, &[run(9, false, long_ago)]).quarantine.is_empty());
        assert!(g.quarantined(9).is_none());
    }

    #[test]
    fn built_in_programs_are_never_blamed() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        // Another application resets the GPU twice while a built-in wallpaper runs.
        assert!(g.device_lost(t0, LossCause::Reset, &[builtin(1, Some(t0))]).quarantine.is_empty());
        let v = g.device_lost(t0 + secs(60), LossCause::Reset, &[builtin(1, Some(t0 + secs(2)))]);
        assert!(v.quarantine.is_empty() && v.suspects.is_empty(), "{v:?}");
        // A hang right after a built-in and a package started together blames the package.
        let mut g = GpuGuard::default();
        let v = g.device_lost(t0 + secs(5), LossCause::Hung, &[builtin(1, Some(t0)), run(2, false, Some(t0))]);
        assert_eq!(v.quarantine.iter().map(|q| q.0).collect::<Vec<_>>(), [2]);
    }

    /// The wallpaper hangs right after it started, next to an effect that started a second
    /// later: both are suspects, start again one at a time, and only the wallpaper (which hangs
    /// again on its own) ends up in quarantine.
    #[test]
    fn suspects_restart_one_at_a_time_and_the_innocent_one_is_cleared() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let (wallpaper, effect) = (10, 20);
        let v = g.device_lost(
            t0 + secs(8),
            LossCause::Hung,
            &[run(wallpaper, false, Some(t0)), run(effect, false, Some(t0 + secs(1)))],
        );
        assert!(v.quarantine.is_empty(), "{v:?}");
        assert_eq!(v.suspects, [wallpaper, effect]);
        assert!(g.is_suspect(wallpaper) && g.is_suspect(effect));

        // The device is back: the effect is requested first and admitted, the wallpaper waits.
        let back = t0 + secs(10);
        assert!(g.admit(effect));
        assert!(!g.admit(wallpaper), "one suspect at a time");
        assert!(g.admit(effect), "admitting the one on trial again is fine");
        assert!(g.admit(99), "other programs are not held");
        // Compiling and probing: the trial goes on.
        assert_eq!(g.check_trial(back, &[run(effect, false, None)]), None);
        assert_eq!(g.check_trial(back, &[run(effect, true, None)]), None);
        assert_eq!(g.trial_ends(&[run(effect, true, None)]), None);
        let shown = back + secs(1);
        let effect_runs = [run(effect, false, Some(shown))];
        assert_eq!(g.trial_ends(&effect_runs), Some(shown + RECENT_START));
        assert_eq!(g.check_trial(shown + secs(14), &effect_runs), None);
        assert!(!g.admit(wallpaper));
        // Fifteen clean seconds clear the effect; now the wallpaper gets its trial.
        assert_eq!(g.check_trial(shown + RECENT_START, &effect_runs), Some(effect));
        assert!(!g.is_suspect(effect));
        assert!(g.admit(wallpaper));
        // It hangs again: now it is quarantined, and only it.
        let started = shown + secs(20);
        let v = g.device_lost(
            started + secs(3),
            LossCause::Hung,
            &[run(effect, false, Some(shown)), run(wallpaper, false, Some(started))],
        );
        assert_eq!(v.quarantine.iter().map(|q| q.0).collect::<Vec<_>>(), [wallpaper], "{v:?}");
        assert!(g.quarantined(effect).is_none() && !g.is_suspect(wallpaper));
    }

    #[test]
    fn a_suspect_that_stops_running_ends_its_trial() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let v = g.device_lost(t0 + secs(2), LossCause::Hung, &[run(1, false, Some(t0)), run(2, false, Some(t0))]);
        assert_eq!(v.suspects, [1, 2]);
        assert!(g.admit(1) && !g.admit(2));
        // Program 1 is not wanted any more (the playlist moved on): program 2 gets its turn,
        // program 1 stays a suspect for when it comes back.
        assert_eq!(g.check_trial(t0 + secs(5), &[]), None);
        assert!(g.admit(2));
        assert!(g.is_suspect(1));
        // A suspect whose probe fails is quarantined like any other program.
        g.probe_failed(2, None);
        assert!(!g.is_suspect(2) && g.quarantined(2).is_some());
        // A loss ends the trial; everything is admitted afresh afterwards.
        let mut g = GpuGuard::default();
        let _ = g.device_lost(t0 + secs(2), LossCause::Hung, &[run(1, false, Some(t0)), run(2, false, Some(t0))]);
        assert!(g.admit(1));
        let _ = g.device_lost(t0 + secs(4), LossCause::Removed, &[run(1, true, None)]);
        assert!(g.admit(2), "the trial of 1 ended with the loss");
        g.reset();
        assert!(!g.is_suspect(1) && !g.is_suspect(2));
    }

    #[test]
    fn repeated_losses_stop_gpu_work_for_a_while() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        for i in 0..MAX_LOSSES as u64 - 1 {
            let v = g.device_lost(t0 + secs(i * 60), LossCause::Reset, &[]);
            assert!(v.disable.is_none());
        }
        let lost = t0 + secs(300);
        let v = g.device_lost(lost, LossCause::Hung, &[]);
        let reason = v.disable.unwrap();
        assert!(reason.contains("3 times within 10 minutes") && reason.contains("for 10 minutes"), "{reason}");
        assert_eq!(g.disabled(), Some(reason.as_str()));
        assert_eq!(g.lockout_ends(), Some(lost + LOCKOUT_MIN));
        // Reported once.
        assert!(g.device_lost(lost + secs(1), LossCause::Hung, &[]).disable.is_none());
        // It ends by itself.
        assert!(!g.expire(lost + LOCKOUT_MIN - secs(1)));
        assert!(g.disabled().is_some());
        assert!(g.expire(lost + LOCKOUT_MIN));
        assert!(g.disabled().is_none() && g.lockout_ends().is_none());
        assert!(!g.expire(lost + LOCKOUT_MIN + secs(1)), "reported once");
        // Losses spread wider than the window never stop it.
        let mut g = GpuGuard::default();
        for i in 0..10u32 {
            let at = t0 + (HISTORY / 2 + secs(1)) * i;
            assert!(g.device_lost(at, LossCause::Hung, &[]).disable.is_none(), "loss {i}");
        }
        // `reset` (tesserac fx resume) lifts everything.
        let mut g = GpuGuard::default();
        for i in 0..MAX_LOSSES as u64 {
            let _ = g.device_lost(t0 + secs(i), LossCause::Other, &[]);
        }
        g.probe_failed(42, None);
        assert!(g.disabled().is_some());
        g.reset();
        assert!(g.disabled().is_none() && g.quarantined(42).is_none());
    }

    /// Driver updates and adapter changes report `DXGI_ERROR_DEVICE_REMOVED` (or take the
    /// adapter away): they never stop GPU work, however many there are.
    #[test]
    fn driver_updates_and_adapter_changes_do_not_stop_gpu_work() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let wallpaper = run(1, false, Some(t0));
        for i in 0..10u64 {
            let v = g.device_lost(t0 + secs(2 * i), LossCause::Removed, &[wallpaper]);
            assert!(v.disable.is_none() && v.quarantine.is_empty() && v.suspects.is_empty(), "loss {i}: {v:?}");
        }
        assert!(g.disabled().is_none());
        // They do not count towards the lockout either: two hangs afterwards are not enough.
        let _ = g.device_lost(t0 + secs(30), LossCause::Hung, &[]);
        assert!(g.device_lost(t0 + secs(40), LossCause::Hung, &[]).disable.is_none());
        assert!(g.device_lost(t0 + secs(50), LossCause::Hung, &[]).disable.is_some());
        // A changed set of GPUs ends a lockout right away.
        assert!(g.adapters_changed(t0 + secs(60)));
        assert!(g.disabled().is_none());
        assert!(!g.adapters_changed(t0 + secs(61)), "nothing to lift");
    }

    /// A real hang loop after the lockout ended: one more loss locks out again, for twice as
    /// long each time up to the maximum; a clean period starts counting afresh.
    #[test]
    fn a_hang_loop_after_a_lockout_backs_off() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let mut now = t0;
        for i in 0..MAX_LOSSES as u64 {
            let _ = g.device_lost(now + secs(i), LossCause::Hung, &[]);
        }
        now += secs(2);
        let mut expected = LOCKOUT_MIN;
        for strike in 1..=8 {
            assert_eq!(g.lockout_ends(), Some(now + expected), "lockout {strike}");
            now += expected;
            assert!(g.expire(now));
            // A single loss soon after locks out again, for twice as long.
            now += secs(30);
            let v = g.device_lost(now, LossCause::Reset, &[]);
            let reason = v.disable.unwrap_or_else(|| panic!("lockout {}", strike + 1));
            assert!(reason.contains("lost again"), "{reason}");
            expected = (expected * 2).min(LOCKOUT_MAX);
        }
        assert_eq!(g.lockout_ends(), Some(now + LOCKOUT_MAX));
        assert!(g.disabled().unwrap().contains("for 4 hours"), "{:?}", g.disabled());
        // After the lockout, the GPU runs cleanly for longer than the probation: a single loss
        // is just a loss again, and the next lockout is a short one.
        now += LOCKOUT_MAX;
        assert!(g.expire(now));
        now += HISTORY + secs(1);
        assert!(g.device_lost(now, LossCause::Hung, &[]).disable.is_none());
        let _ = g.device_lost(now + secs(1), LossCause::Hung, &[]);
        let v = g.device_lost(now + secs(2), LossCause::Hung, &[]);
        assert!(v.disable.unwrap().contains("for 10 minutes"));
        // A removed device during probation does not lock out.
        let mut g = GpuGuard::default();
        for i in 0..MAX_LOSSES as u64 {
            let _ = g.device_lost(t0 + secs(i), LossCause::Hung, &[]);
        }
        assert!(g.expire(t0 + secs(2) + LOCKOUT_MIN));
        assert!(g.device_lost(t0 + secs(3) + LOCKOUT_MIN, LossCause::Removed, &[]).disable.is_none());
    }

    #[test]
    fn probes() {
        let mut g = GpuGuard::default();
        assert!(GpuGuard::probe_passes(None));
        assert!(GpuGuard::probe_passes(Some(Duration::from_millis(2))));
        assert!(!GpuGuard::probe_passes(Some(PROBE_SLOW + Duration::from_millis(1))));
        let m = g.probe_failed(5, Some(Duration::from_millis(250)));
        assert!(m.contains("250 ms") && m.starts_with("GPU timeout"), "{m}");
        let m = g.probe_failed(6, None);
        assert!(m.contains("did not finish within 3 s"), "{m}");
        assert_eq!(g.quarantined(6), Some(m.as_str()));
        // A quarantined program is not blamed (or reported) again.
        assert!(g.device_lost(Instant::now(), LossCause::Hung, &[run(6, true, None)]).quarantine.is_empty());
    }

    #[test]
    fn software_devices_run_built_in_packages_only_and_slowly() {
        assert!(may_run(false, false));
        assert!(may_run(false, true));
        assert!(may_run(true, true));
        assert!(!may_run(true, false));
        assert!(SOFTWARE_REFUSED.contains("WARP"));
        assert_eq!(wallpaper_limits(false, 30, 1080), (30, 1080));
        assert_eq!(wallpaper_limits(false, 60, 0), (60, 0));
        assert_eq!(wallpaper_limits(true, 30, 1080), (SOFTWARE_WALLPAPER_FPS, SOFTWARE_RENDER_HEIGHT));
        assert_eq!(wallpaper_limits(true, 30, 0), (SOFTWARE_WALLPAPER_FPS, SOFTWARE_RENDER_HEIGHT), "no limit");
        assert_eq!(wallpaper_limits(true, 2, 360), (2, 360), "lower settings stay");
        assert_eq!(canvas_limits(false, 60, 1024), (60, 1024));
        assert_eq!(canvas_limits(true, 60, 1024), (SOFTWARE_CANVAS_FPS, SOFTWARE_PROXY_SIZE));
        assert_eq!(canvas_limits(true, 10, 128), (10, 128));
    }

    #[test]
    fn the_hardware_is_looked_for_again_while_rendering_in_software() {
        let t0 = Instant::now();
        let mut r = HardwareRecheck::default();
        assert_eq!(r.next(), None);
        r.device_created(t0, false);
        assert_eq!(r.next(), None, "nothing to look for on a GPU");
        r.device_created(t0, true);
        assert_eq!(r.next(), Some(t0 + HARDWARE_RECHECK));
        assert!(!r.due(t0 + secs(59)) && r.due(t0 + secs(60)));
        // Nothing found: the same interval again (listing adapters is cheap).
        r.none_found(t0 + secs(60));
        assert_eq!(r.next(), Some(t0 + secs(120)));
        // Found one, but the new device is software again: twice the interval, up to the cap.
        let mut now = t0 + secs(120);
        let mut interval = HARDWARE_RECHECK;
        for _ in 0..10 {
            r.switching();
            assert_eq!(r.next(), None);
            r.device_created(now, true);
            interval = (interval * 2).min(HARDWARE_RECHECK_MAX);
            assert_eq!(r.next(), Some(now + interval));
            now += interval;
        }
        assert_eq!(interval, HARDWARE_RECHECK_MAX);
        // A hardware device resets it; releasing the device stops looking.
        r.device_created(now, false);
        r.device_created(now, true);
        assert_eq!(r.next(), Some(now + HARDWARE_RECHECK));
        r.device_released();
        assert_eq!(r.next(), None);
    }
}

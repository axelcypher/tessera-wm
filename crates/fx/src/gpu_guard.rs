//! Protection against shaders that hang the GPU (pure decision logic).
//!
//! A pixel shader with an endless (or extremely long) loop keeps the GPU busy until Windows'
//! timeout detection and recovery (TDR) resets it, about two seconds later: the whole desktop
//! freezes, every application loses its GPU device, and repeated resets within a minute can
//! crash the system. Recreating the device and running the same program again would repeat
//! that forever. [`GpuGuard`] decides, from what the render thread observes, which programs
//! are to blame and when to stop using the GPU altogether:
//!
//! 1. **Probation.** A new program first renders one frame into a 16×16 target and the render
//!    thread waits for the GPU to finish it (an event query) before the program is shown at
//!    full size. A probe that does not finish within [`PROBE_TIMEOUT`] or takes longer than
//!    [`PROBE_SLOW`] of GPU time fails the program ([`GpuGuard::probe_failed`]).
//! 2. **Quarantine.** When the device is lost ([`GpuGuard::device_lost`]), the programs that
//!    were on probation are to blame (certain), and so are programs that started rendering
//!    within [`RECENT_START`] before a loss the driver attributes to us (`DXGI_ERROR_DEVICE_HUNG`).
//!    A program that was running at two losses within [`HISTORY`] is to blame as well (a hang
//!    that depends on time or parameters). Quarantined programs show the fallback colour with
//!    the error "GPU timeout" and are only tried again when their source changes (a new
//!    [`crate::package::Program::hash`]) or the user asks for it ([`GpuGuard::reset`]).
//! 3. **Lockout.** [`MAX_LOSSES`] device losses within [`HISTORY`] disable GPU work entirely:
//!    no device is created until [`GpuGuard::reset`] (the service reports it in its status and
//!    with a `gpu-disabled` notification).
//! 4. **No untrusted code without TDR.** The software rasterizer (WARP) has no timeout: an
//!    endless loop would block the render thread and a CPU core forever. On a software device
//!    only built-in packages run ([`may_run`]).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// How long a probe frame may take to finish before its program fails.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// GPU time above which a 16×16 probe frame fails its program. A full-size frame needs about
/// 8000 times as long at 1080p (one second of GPU time per 0.1 ms here).
pub const PROBE_SLOW: Duration = Duration::from_millis(100);
/// Side length of the probe target.
pub const PROBE_SIZE: u32 = 16;
/// A hang this soon after a program started rendering at full size is blamed on it.
pub const RECENT_START: Duration = Duration::from_secs(15);
/// Window for counting device losses.
pub const HISTORY: Duration = Duration::from_secs(600);
/// Device losses within [`HISTORY`] that disable GPU work.
pub const MAX_LOSSES: usize = 3;

/// Why the device was lost (`ID3D11Device::GetDeviceRemovedReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossCause {
    /// `DXGI_ERROR_DEVICE_HUNG`: our own commands took too long (a TDR caused by us).
    Hung,
    /// `DXGI_ERROR_DEVICE_RESET`: the GPU was reset, possibly because of another application.
    Reset,
    /// `DXGI_ERROR_DEVICE_REMOVED`: driver update, adapter removed or disabled.
    Removed,
    /// `DXGI_ERROR_DRIVER_INTERNAL_ERROR` or anything else.
    Other,
}

impl LossCause {
    /// Whether the driver attributes the loss to our commands (or cannot tell).
    #[must_use]
    pub const fn maybe_ours(self) -> bool {
        matches!(self, Self::Hung | Self::Reset | Self::Other)
    }
}

/// A program the render thread knows at the time of a device loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramRun {
    /// [`crate::package::Program::hash`].
    pub hash: u64,
    /// Its probe frame was submitted but not finished.
    pub probing: bool,
    /// When it rendered its first full-size frame (`None` = it does not run at full size).
    pub since: Option<Instant>,
}

/// What to do after a device loss.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Verdict {
    /// Programs to quarantine, with the reason shown to the user.
    pub quarantine: Vec<(u64, String)>,
    /// GPU work is now disabled, with the reason.
    pub disable: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Loss {
    at: Instant,
    cause: LossCause,
    /// Programs that were running at full size.
    running: Vec<u64>,
}

/// Remembers device losses and quarantined programs. See the module documentation.
#[derive(Debug, Clone, Default)]
pub struct GpuGuard {
    losses: VecDeque<Loss>,
    quarantined: HashMap<u64, String>,
    disabled: Option<String>,
}

/// The message of a program that hung the GPU.
fn timeout_message(detail: &str) -> String {
    format!(
        "GPU timeout: {detail}. The program is not run again until its files change (or `tesserac fx resume`); \
         check loops whose end depends on parameters, time or audio"
    )
}

impl GpuGuard {
    /// Why `hash` is quarantined, if it is.
    #[must_use]
    pub fn quarantined(&self, hash: u64) -> Option<&str> {
        self.quarantined.get(&hash).map(String::as_str)
    }

    /// Why GPU work is disabled, if it is.
    #[must_use]
    pub fn disabled(&self) -> Option<&str> {
        self.disabled.as_deref()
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
        self.quarantined.insert(hash, message.clone());
        message
    }

    /// Whether a finished probe frame passes (`gpu_time` = `None` when the GPU could not time
    /// it; the frame finished, so the program does not hang).
    #[must_use]
    pub fn probe_passes(gpu_time: Option<Duration>) -> bool {
        gpu_time.is_none_or(|t| t <= PROBE_SLOW)
    }

    /// Records a device loss and decides which programs are to blame and whether GPU work is
    /// disabled. `programs` are the programs the render thread knew at the time.
    pub fn device_lost(&mut self, now: Instant, cause: LossCause, programs: &[ProgramRun]) -> Verdict {
        while self.losses.front().is_some_and(|l| now.saturating_duration_since(l.at) > HISTORY) {
            self.losses.pop_front();
        }
        let mut verdict = Verdict::default();
        for p in programs {
            if self.quarantined.contains_key(&p.hash) {
                continue;
            }
            let detail = if p.probing && cause != LossCause::Removed {
                Some(format!("the GPU stopped responding while it ran a {PROBE_SIZE}x{PROBE_SIZE} pixel test frame"))
            } else if cause == LossCause::Hung
                && p.since.is_some_and(|s| now.saturating_duration_since(s) <= RECENT_START)
            {
                Some("the GPU stopped responding (TDR) right after the program started".to_owned())
            } else if cause.maybe_ours()
                && p.since.is_some()
                && self.losses.iter().any(|l| l.cause.maybe_ours() && l.running.contains(&p.hash))
            {
                Some("the GPU was reset twice while the program was running".to_owned())
            } else {
                None
            };
            if let Some(detail) = detail {
                let message = timeout_message(&detail);
                self.quarantined.insert(p.hash, message.clone());
                verdict.quarantine.push((p.hash, message));
            }
        }
        self.losses.push_back(Loss {
            at: now,
            cause,
            running: programs.iter().filter(|p| p.since.is_some()).map(|p| p.hash).collect(),
        });
        if self.disabled.is_none() && self.losses.len() >= MAX_LOSSES {
            let reason = format!(
                "the GPU device was lost {} times within {} minutes; animated wallpapers and RGB effects are \
                 disabled until `tesserac fx resume` or a restart of tessera-fx",
                self.losses.len(),
                HISTORY.as_secs() / 60
            );
            self.disabled = Some(reason.clone());
            verdict.disable = Some(reason);
        }
        verdict
    }

    /// Lifts the lockout and the quarantine (the user asked to try again).
    pub fn reset(&mut self) {
        self.losses.clear();
        self.quarantined.clear();
        self.disabled = None;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn run(hash: u64, probing: bool, since: Option<Instant>) -> ProgramRun {
        ProgramRun { hash, probing, since }
    }

    #[test]
    fn a_program_on_probation_is_blamed_for_a_loss() {
        let old = Instant::now();
        let t0 = old + Duration::from_secs(3600);
        let mut g = GpuGuard::default();
        let v = g.device_lost(t0, LossCause::Reset, &[run(1, true, None), run(2, false, Some(old))]);
        assert_eq!(v.quarantine.len(), 1);
        assert_eq!(v.quarantine[0].0, 1);
        assert!(v.quarantine[0].1.starts_with("GPU timeout"), "{v:?}");
        assert!(g.quarantined(1).is_some_and(|m| m.contains("test frame")));
        assert!(g.quarantined(2).is_none(), "a long running program is not blamed for one reset");
        assert!(v.disable.is_none());
        // A driver update during the probe is not the program's fault.
        let mut g = GpuGuard::default();
        assert!(g.device_lost(t0, LossCause::Removed, &[run(1, true, None)]).quarantine.is_empty());
    }

    #[test]
    fn a_hang_right_after_a_start_is_blamed_on_the_new_program() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        let new = t0 + Duration::from_secs(100);
        let lost = new + Duration::from_secs(3);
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
        let first = t0 + Duration::from_secs(120);
        assert!(g.device_lost(first, LossCause::Reset, &[run(7, false, long_ago)]).quarantine.is_empty());
        // After the device was recreated, the program runs again for a while.
        let restarted = Some(first + Duration::from_secs(1));
        let second = first + Duration::from_secs(60);
        let v = g.device_lost(second, LossCause::Reset, &[run(7, false, restarted), run(8, true, None)]);
        let blamed: Vec<u64> = v.quarantine.iter().map(|q| q.0).collect();
        assert_eq!(blamed, [7, 8]);
        assert!(g.quarantined(7).unwrap().contains("twice"));
        // Losses older than the history window are forgotten.
        let mut g = GpuGuard::default();
        let lost = first;
        assert!(g.device_lost(lost, LossCause::Hung, &[run(9, false, long_ago)]).quarantine.is_empty());
        let much_later = lost + HISTORY + Duration::from_secs(1);
        assert!(g.device_lost(much_later, LossCause::Hung, &[run(9, false, long_ago)]).quarantine.is_empty());
        assert!(g.quarantined(9).is_none());
    }

    #[test]
    fn repeated_losses_disable_gpu_work_until_reset() {
        let t0 = Instant::now();
        let mut g = GpuGuard::default();
        for i in 0..MAX_LOSSES as u64 - 1 {
            let v = g.device_lost(t0 + Duration::from_secs(i * 60), LossCause::Removed, &[]);
            assert!(v.disable.is_none());
        }
        let v = g.device_lost(t0 + Duration::from_secs(300), LossCause::Removed, &[]);
        assert!(v.disable.as_deref().unwrap().contains("3 times within 10 minutes"), "{v:?}");
        assert!(g.disabled().is_some());
        // Reported once.
        assert!(g.device_lost(t0 + Duration::from_secs(301), LossCause::Removed, &[]).disable.is_none());
        g.probe_failed(42, None);
        g.reset();
        assert!(g.disabled().is_none() && g.quarantined(42).is_none());
        // Losses spread wider than the window never disable.
        let mut g = GpuGuard::default();
        for i in 0..10u64 {
            let at = t0 + (HISTORY / 2 + Duration::from_secs(1)) * u32::try_from(i).unwrap();
            assert!(g.device_lost(at, LossCause::Removed, &[]).disable.is_none(), "loss {i}");
        }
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
    fn software_devices_run_built_in_packages_only() {
        assert!(may_run(false, false));
        assert!(may_run(false, true));
        assert!(may_run(true, true));
        assert!(!may_run(true, false));
        assert!(SOFTWARE_REFUSED.contains("WARP"));
    }
}

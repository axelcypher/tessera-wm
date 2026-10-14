//! The pause policy as a pure function of its inputs.
//!
//! The Windows layer gathers the inputs (power source, session lock, display state, the shell's
//! notification state, the foreground window, coverage by tiled windows); [`decide`] turns them
//! into a per-monitor decision and whether RGB devices should be switched off. A paused monitor
//! does not render or present and keeps showing its last frame.

use serde::Serialize;
use tessera_config::{RgbConfig, WallpaperConfig};

/// Why a monitor is paused (or RGB is off). Variants are listed by priority: when several
/// apply, the first one is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PauseReason {
    /// The system is suspending.
    Suspended,
    /// The session is locked.
    Locked,
    /// The displays are off.
    DisplayOff,
    /// Paused with `tesserac fx pause`.
    Manual,
    /// Running on battery.
    Battery,
    /// A fullscreen (or borderless maximized) application covers the monitor, or the shell
    /// reports presentation mode.
    Fullscreen,
    /// The visible workspace is filled by tiled windows.
    Covered,
}

impl PauseReason {
    /// Name as shown in the status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Suspended => "suspended",
            Self::Locked => "locked",
            Self::DisplayOff => "display-off",
            Self::Manual => "manual",
            Self::Battery => "battery",
            Self::Fullscreen => "fullscreen",
            Self::Covered => "covered",
        }
    }
}

/// The configured policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct PausePolicy {
    /// `wallpaper.pause_on_fullscreen`.
    pub on_fullscreen: bool,
    /// `wallpaper.pause_on_battery`.
    pub on_battery: bool,
    /// `wallpaper.pause_when_covered`.
    pub when_covered: bool,
    /// `wallpaper.pause_on_lock` (also covers display off and suspend).
    pub on_lock: bool,
    /// `rgb.off_when_idle`.
    pub rgb_off_when_idle: bool,
}

impl PausePolicy {
    /// The policy of a configuration.
    #[must_use]
    pub const fn from_config(wallpaper: &WallpaperConfig, rgb: &RgbConfig) -> Self {
        Self {
            on_fullscreen: wallpaper.pause_on_fullscreen,
            on_battery: wallpaper.pause_on_battery,
            when_covered: wallpaper.pause_when_covered,
            on_lock: wallpaper.pause_on_lock,
            rgb_off_when_idle: rgb.off_when_idle,
        }
    }
}

/// Machine wide state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct SystemState {
    /// Running on battery (DC power).
    pub on_battery: bool,
    /// The session is locked.
    pub session_locked: bool,
    /// The console display is off.
    pub display_off: bool,
    /// The system is suspending (until it resumes).
    pub suspended: bool,
}

/// The shell's user notification state (`SHQueryUserNotificationState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationState {
    /// Nothing special.
    #[default]
    Normal,
    /// A fullscreen application (`QUNS_BUSY`) or exclusive fullscreen Direct3D application
    /// (`QUNS_RUNNING_D3D_FULL_SCREEN`) is running, on the foreground window's monitor.
    FullscreenApp,
    /// Presentation mode (`QUNS_PRESENTATION_MODE`): applies to every monitor.
    Presentation,
}

/// Per monitor inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonitorInputs {
    /// The foreground window covers this monitor like a fullscreen application.
    pub fullscreen_window: bool,
    /// Tiled windows fill the monitor's visible workspace.
    pub covered: bool,
    /// The foreground window is on this monitor.
    pub foreground: bool,
}

/// Everything the decision depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseInputs<'a> {
    /// The configured policy.
    pub policy: PausePolicy,
    /// `tesserac fx pause` is active.
    pub manual: bool,
    /// Machine wide state.
    pub system: SystemState,
    /// The shell's notification state.
    pub notification: NotificationState,
    /// One entry per monitor (in monitor index order).
    pub monitors: &'a [MonitorInputs],
}

/// The result of [`decide`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PauseDecision {
    /// Per monitor: `Some(reason)` if the monitor is paused.
    pub monitors: Vec<Option<PauseReason>>,
    /// `Some(reason)` if RGB devices must be switched off.
    pub rgb_off: Option<PauseReason>,
}

impl PauseDecision {
    /// The decision for a single surface spanning all monitors: it is paused only if every
    /// monitor is paused (otherwise part of it is visible), with the most important reason.
    #[must_use]
    pub fn span(&self) -> Option<PauseReason> {
        if self.monitors.is_empty() {
            return None;
        }
        let mut reasons = self.monitors.iter().copied().collect::<Option<Vec<_>>>()?;
        reasons.sort();
        reasons.first().copied()
    }

    /// Whether every monitor is paused (and there is at least one).
    #[must_use]
    pub fn all_paused(&self) -> bool {
        !self.monitors.is_empty() && self.monitors.iter().all(Option::is_some)
    }
}

/// Decides which monitors pause and whether RGB turns off.
///
/// Manual pause applies to wallpapers only: RGB lighting is controlled by `[rgb]` and keeps
/// running (RGB is switched off only by `rgb.off_when_idle` while the session is idle).
#[must_use]
pub fn decide(inputs: &PauseInputs<'_>) -> PauseDecision {
    let p = inputs.policy;
    let s = inputs.system;
    let global = if p.on_lock && s.suspended {
        Some(PauseReason::Suspended)
    } else if p.on_lock && s.session_locked {
        Some(PauseReason::Locked)
    } else if p.on_lock && s.display_off {
        Some(PauseReason::DisplayOff)
    } else if inputs.manual {
        Some(PauseReason::Manual)
    } else if p.on_battery && s.on_battery {
        Some(PauseReason::Battery)
    } else if p.on_fullscreen && inputs.notification == NotificationState::Presentation {
        Some(PauseReason::Fullscreen)
    } else {
        None
    };
    let monitors = inputs
        .monitors
        .iter()
        .map(|m| {
            global.or_else(|| {
                let shell_fullscreen = inputs.notification == NotificationState::FullscreenApp
                    && (m.foreground || !inputs.monitors.iter().any(|x| x.foreground));
                if p.on_fullscreen && (m.fullscreen_window || shell_fullscreen) {
                    Some(PauseReason::Fullscreen)
                } else if p.when_covered && m.covered {
                    Some(PauseReason::Covered)
                } else {
                    None
                }
            })
        })
        .collect();
    let rgb_off = if !p.rgb_off_when_idle {
        None
    } else if s.suspended {
        Some(PauseReason::Suspended)
    } else if s.session_locked {
        Some(PauseReason::Locked)
    } else if s.display_off {
        Some(PauseReason::DisplayOff)
    } else {
        None
    };
    PauseDecision { monitors, rgb_off }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PauseReason::*;

    const ALL: PausePolicy = PausePolicy {
        on_fullscreen: true,
        on_battery: true,
        when_covered: true,
        on_lock: true,
        rgb_off_when_idle: true,
    };
    const NONE: PausePolicy = PausePolicy {
        on_fullscreen: false,
        on_battery: false,
        when_covered: false,
        on_lock: false,
        rgb_off_when_idle: false,
    };

    fn run(
        policy: PausePolicy,
        manual: bool,
        system: SystemState,
        notification: NotificationState,
        monitors: &[MonitorInputs],
    ) -> PauseDecision {
        decide(&PauseInputs { policy, manual, system, notification, monitors })
    }

    const M: MonitorInputs = MonitorInputs { fullscreen_window: false, covered: false, foreground: false };

    #[test]
    fn decision_table() {
        let sys = SystemState::default();
        let locked = SystemState { session_locked: true, ..sys };
        let battery = SystemState { on_battery: true, ..sys };
        let display_off = SystemState { display_off: true, ..sys };
        let suspended = SystemState { suspended: true, on_battery: true, session_locked: true, ..sys };
        let fs = MonitorInputs { fullscreen_window: true, foreground: true, ..M };
        let cov = MonitorInputs { covered: true, ..M };
        let both = MonitorInputs { fullscreen_window: true, covered: true, foreground: true };
        use NotificationState::{FullscreenApp, Normal, Presentation};

        // (policy, manual, system, notification, monitors, expected per monitor, expected rgb)
        #[allow(clippy::type_complexity)]
        let table: Vec<(
            PausePolicy,
            bool,
            SystemState,
            NotificationState,
            Vec<MonitorInputs>,
            Vec<Option<PauseReason>>,
            Option<PauseReason>,
        )> = vec![
            (ALL, false, sys, Normal, vec![M, M], vec![None, None], None),
            (ALL, true, sys, Normal, vec![M, M], vec![Some(Manual), Some(Manual)], None),
            (ALL, false, locked, Normal, vec![M], vec![Some(Locked)], Some(Locked)),
            (ALL, true, locked, Normal, vec![M], vec![Some(Locked)], Some(Locked)),
            (ALL, false, display_off, Normal, vec![M], vec![Some(DisplayOff)], Some(DisplayOff)),
            (ALL, false, suspended, Normal, vec![M], vec![Some(Suspended)], Some(Suspended)),
            (ALL, false, battery, Normal, vec![M, cov], vec![Some(Battery), Some(Battery)], None),
            (ALL, false, sys, Normal, vec![fs, M], vec![Some(Fullscreen), None], None),
            (ALL, false, sys, Normal, vec![cov, M], vec![Some(Covered), None], None),
            (ALL, false, sys, Normal, vec![both], vec![Some(Fullscreen)], None),
            // QUNS fullscreen applies to the foreground monitor only...
            (
                ALL,
                false,
                sys,
                FullscreenApp,
                vec![MonitorInputs { foreground: true, ..M }, M],
                vec![Some(Fullscreen), None],
                None,
            ),
            // ...or to every monitor if the foreground monitor is unknown.
            (ALL, false, sys, FullscreenApp, vec![M, M], vec![Some(Fullscreen), Some(Fullscreen)], None),
            (ALL, false, sys, Presentation, vec![M, M], vec![Some(Fullscreen), Some(Fullscreen)], None),
            // Disabled policies never pause, except the manual switch.
            (NONE, false, suspended, Presentation, vec![both, cov], vec![None, None], None),
            (NONE, true, suspended, Normal, vec![M], vec![Some(Manual)], None),
            (NONE, false, battery, FullscreenApp, vec![fs], vec![None], None),
            // RGB idle switch is independent of the wallpaper lock policy.
            (PausePolicy { rgb_off_when_idle: true, ..NONE }, false, locked, Normal, vec![M], vec![None], Some(Locked)),
            (PausePolicy { rgb_off_when_idle: false, ..ALL }, false, locked, Normal, vec![M], vec![Some(Locked)], None),
            (ALL, false, sys, Normal, vec![], vec![], None),
        ];
        for (i, (policy, manual, system, notification, monitors, expected, rgb)) in table.into_iter().enumerate() {
            let d = run(policy, manual, system, notification, &monitors);
            assert_eq!(d.monitors, expected, "row {i}");
            assert_eq!(d.rgb_off, rgb, "row {i} (rgb)");
        }
    }

    #[test]
    fn span_needs_every_monitor_paused() {
        let d = PauseDecision { monitors: vec![Some(Fullscreen), None], rgb_off: None };
        assert_eq!(d.span(), None);
        assert!(!d.all_paused());
        let d = PauseDecision { monitors: vec![Some(Covered), Some(Fullscreen)], rgb_off: None };
        assert_eq!(d.span(), Some(Fullscreen), "the most important reason is reported");
        assert!(d.all_paused());
        assert_eq!(PauseDecision::default().span(), None);
        assert!(!PauseDecision::default().all_paused());
    }

    #[test]
    fn reason_names() {
        assert_eq!(serde_json::to_value(DisplayOff).unwrap(), "display-off");
        assert_eq!(DisplayOff.as_str(), "display-off");
    }
}

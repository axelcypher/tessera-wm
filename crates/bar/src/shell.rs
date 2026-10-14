//! Decisions of the shell integration that do not need Windows: whether a bar must be topmost,
//! when an `ABN_POSCHANGED` re-query has to move a bar, when a bar hides for a fullscreen
//! application, when polling pauses because nobody can see the bar, and which focused taskbar
//! element the `tray` button may press Enter on.

use tessera_core::Rect;

use crate::layout::usable_band;

/// Whether a bar window must be topmost.
///
/// A bar that reserves its band (an AppBar with `ABM_SETPOS`) is not topmost: windows cannot be
/// moved over the reserved band. A bar that does not reserve space, or whose AppBar
/// registration failed (no Explorer, e.g. with another shell), floats over the work area and
/// must stay above the windows there (P4-N9).
#[must_use]
pub const fn wants_topmost(reserve_space: bool, registered: bool) -> bool {
    !reserve_space || !registered
}

/// Whether a re-query after `ABN_POSCHANGED` has to place the bar again: only when the band the
/// shell would grant now differs from the band it granted before. Requesting an unchanged band
/// again would make the shell broadcast another position change, and two AppBars on the same
/// edge would notify each other forever.
#[must_use]
pub fn requery_moves(requested: Rect, granted: Option<Rect>, answer: Rect, monitor: Rect) -> bool {
    Some(usable_band(requested, answer, monitor)) != granted
}

/// Visibility of a bar with `hide_on_fullscreen`.
///
/// The shell announces fullscreen applications with `ABN_FULLSCREENAPP` (opening / closing),
/// but the fullscreen window is not always the foreground window yet when the notice arrives,
/// and the closing notice can be missed (the application crashed). While an opening notice is
/// active, every re-check decides both ways (P4-N7): the bar hides while the foreground window
/// covers the monitor and shows again while it does not (the user switched to another window).
/// Without an active notice a re-check can only show a hidden bar, never hide it, because a
/// window covering the monitor is not necessarily fullscreen in the shell's sense.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fullscreen {
    notice: bool,
    hidden: bool,
}

impl Fullscreen {
    /// Handles `ABN_FULLSCREENAPP`. `covered`: the foreground window covers the bar's monitor
    /// right now. Returns the new visibility (`Some(hidden)`) if it changed.
    pub fn notice(&mut self, opening: bool, covered: bool) -> Option<bool> {
        self.notice = opening;
        self.set(opening && covered)
    }

    /// Re-checks the visibility with the current coverage. Returns `Some(hidden)` if it changed.
    pub fn recheck(&mut self, covered: bool) -> Option<bool> {
        if self.notice {
            self.set(covered)
        } else if self.hidden && !covered {
            self.set(false)
        } else {
            None
        }
    }

    /// Forgets the notice and shows the bar (the bar was registered again, e.g. after Explorer
    /// restarted, so the shell's state is unknown). Returns `Some(false)` if it was hidden.
    pub fn reset(&mut self) -> Option<bool> {
        self.notice = false;
        self.set(false)
    }

    /// Whether the bar is hidden.
    #[must_use]
    pub const fn hidden(&self) -> bool {
        self.hidden
    }

    /// Whether re-checks are useful (a notice is active or the bar is hidden).
    #[must_use]
    pub const fn needs_rechecks(&self) -> bool {
        self.notice || self.hidden
    }

    fn set(&mut self, hidden: bool) -> Option<bool> {
        (self.hidden != hidden).then(|| {
            self.hidden = hidden;
            hidden
        })
    }
}

/// What UI Automation tells about the element that has the keyboard focus (for the `tray`
/// button).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FocusedElement<'a> {
    /// The element belongs to the process of the taskbar (`Shell_TrayWnd`).
    pub in_taskbar_process: bool,
    /// Its UI Automation id.
    pub automation_id: &'a str,
    /// The class of its own window (Win32 controls; empty for XAML elements).
    pub window_class: &'a str,
    /// The class of that window's parent.
    pub parent_class: &'a str,
}

/// Whether the focused element is the overflow button of the notification area ("show hidden
/// icons"), the only element the `tray` button may press Enter on (V2-N15): Enter on any other
/// element of the taskbar would start something else (the Start menu, a tray icon's action).
///
/// * Windows 11 22H2 and newer (XAML taskbar): the button with the automation id
///   `SystemTrayIcon` (the tray icons themselves are `NotifyItemIcon`).
/// * Windows 10 and the first Windows 11 release: the `Button` window inside `TrayNotifyWnd` (the
///   other buttons there have their own classes, e.g. `TrayButton`).
#[must_use]
pub fn is_overflow_button(e: &FocusedElement<'_>) -> bool {
    e.in_taskbar_process
        && (e.automation_id == "SystemTrayIcon"
            || (e.window_class.eq_ignore_ascii_case("Button") && e.parent_class.eq_ignore_ascii_case("TrayNotifyWnd")))
}

/// Delays of the re-checks after an `ABN_FULLSCREENAPP` notice: the fullscreen window may
/// become the foreground window (or cover the monitor) only shortly after the notice.
pub const FULLSCREEN_RECHECKS_MS: [u64; 3] = [250, 1_000, 3_000];

/// Whether anybody can see the bars: the session is not locked and the display is on. While
/// nobody can, polling pauses (P4-N14).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    locked: bool,
    display_off: bool,
}

impl Activity {
    /// The session was locked or unlocked. Returns `Some(active)` if activity changed.
    pub fn set_locked(&mut self, locked: bool) -> Option<bool> {
        let before = self.active();
        self.locked = locked;
        self.change(before)
    }

    /// The display was turned off or on (dimmed counts as on). Returns `Some(active)` if
    /// activity changed.
    pub fn set_display_on(&mut self, on: bool) -> Option<bool> {
        let before = self.active();
        self.display_off = !on;
        self.change(before)
    }

    /// Whether the bars are visible to the user.
    #[must_use]
    pub const fn active(&self) -> bool {
        !self.locked && !self.display_off
    }

    fn change(&self, before: bool) -> Option<bool> {
        let now = self.active();
        (now != before).then_some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topmost_when_the_band_is_not_reserved() {
        assert!(!wants_topmost(true, true), "a registered AppBar keeps its band free");
        assert!(wants_topmost(true, false), "registration failed: float above the windows");
        assert!(wants_topmost(false, true));
        assert!(wants_topmost(false, false));
    }

    /// A shell with a 40 px taskbar at the top grants bands below it.
    fn shell(requested: Rect) -> Rect {
        Rect::new(requested.x, requested.y.max(40), requested.width, requested.height)
    }

    #[test]
    fn requeries_converge() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let requested = Rect::new(0, 0, 1920, 32);
        // First placement: granted below the taskbar.
        let granted = usable_band(requested, shell(requested), monitor);
        assert_eq!(granted, Rect::new(0, 40, 1920, 32));
        // The shell notifies the bar about its own change: nothing to do.
        assert!(!requery_moves(requested, Some(granted), shell(requested), monitor));
        // The taskbar went away: the band moves up.
        assert!(requery_moves(requested, Some(granted), requested, monitor));
        // Never placed yet: place.
        assert!(requery_moves(requested, None, requested, monitor));
        // An unusable answer maps to the requested band; if that is what was granted, keep it.
        assert!(!requery_moves(requested, Some(requested), Rect::new(0, 2000, 1920, 32), monitor));
    }

    #[test]
    fn fullscreen_hides_and_shows_symmetrically_while_a_notice_is_active() {
        let mut f = Fullscreen::default();
        // The notice arrives before the game covers the monitor: still visible.
        assert_eq!(f.notice(true, false), None);
        assert!(f.needs_rechecks());
        // A re-check shortly after finds the game covering the monitor: hide (P4-N7).
        assert_eq!(f.recheck(true), Some(true));
        assert_eq!(f.recheck(true), None);
        // The user switches to a normal window: show; and back: hide again.
        assert_eq!(f.recheck(false), Some(false));
        assert_eq!(f.recheck(true), Some(true));
        // The closing notice shows the bar and ends the re-checks.
        assert_eq!(f.notice(false, true), Some(false));
        assert!(!f.needs_rechecks());
        // Without a notice a covering window (a maximised borderless window) does not hide it.
        assert_eq!(f.recheck(true), None);
    }

    #[test]
    fn a_missed_closing_notice_is_repaired_by_a_recheck() {
        let mut f = Fullscreen::default();
        assert_eq!(f.notice(true, true), Some(true));
        assert!(f.hidden());
        assert_eq!(f.reset(), Some(false), "re-registration shows the bar");
        assert_eq!(f.notice(true, true), Some(true));
        assert_eq!(f.recheck(false), Some(false));
    }

    /// V2-N15: Enter only goes to the overflow button.
    #[test]
    fn only_the_overflow_button_gets_enter() {
        let win11 = FocusedElement { in_taskbar_process: true, automation_id: "SystemTrayIcon", ..Default::default() };
        assert!(is_overflow_button(&win11));
        let win10 = FocusedElement {
            in_taskbar_process: true,
            automation_id: "1502",
            window_class: "Button",
            parent_class: "TrayNotifyWnd",
        };
        assert!(is_overflow_button(&win10));
        for other in [
            FocusedElement { automation_id: "StartButton", ..win11 },
            FocusedElement { automation_id: "NotifyItemIcon", ..win11 },
            FocusedElement { window_class: "TrayButton", ..win10 },
            FocusedElement { parent_class: "Shell_TrayWnd", ..win10 },
            FocusedElement { in_taskbar_process: false, ..win11 },
            FocusedElement { in_taskbar_process: false, ..win10 },
            FocusedElement::default(),
        ] {
            assert!(!is_overflow_button(&other), "{other:?}");
        }
    }

    #[test]
    fn activity_follows_lock_and_display_state() {
        let mut a = Activity::default();
        assert!(a.active());
        assert_eq!(a.set_locked(true), Some(false));
        assert_eq!(a.set_display_on(false), None, "still inactive");
        assert_eq!(a.set_locked(false), None, "the display is still off");
        assert_eq!(a.set_display_on(true), Some(true));
        assert_eq!(a.set_display_on(true), None);
    }
}

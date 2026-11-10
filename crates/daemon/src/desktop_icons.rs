//! The desktop icons: opacity, hiding by command and auto-hiding (the portable logic).
//!
//! [`DesktopIcons`] decides what the icon view of the desktop should look like ([`Look`]: shown
//! or hidden, and its opacity) from the configuration (`[desktop_icons]`), the commands
//! (`hide-desktop-icons`, ...), the pause of Tessera and the activity over the desktop, and
//! animates the changes (fades). It is driven with an injected clock: every input takes the
//! current time, [`DesktopIcons::poll`] returns the look to apply now and
//! [`DesktopIcons::next_deadline`] when to poll next (the next fade step, or the end of the
//! auto-hide delay). The manager applies the looks through the platform, whose style worker
//! changes Explorer's window off the manager thread.
//!
//! * **Opacity** below 100 % makes the icon view a layered window with that alpha (on the raised
//!   desktop of Windows 11 24H2 and later: gives the layered window the shell composes the icons
//!   on that alpha, see `win::icons`). If Windows refuses ([`DesktopIcons::opacity_failed`]), the
//!   icons are only shown and hidden from then on, without fades, and the status says why.
//! * **Hiding** (a command or `hidden = true`) fades the icons out and then hides the view; the
//!   shell's own "Show desktop icons" setting is never changed.
//! * **Auto-hide** fades the icons out after the delay without activity over the desktop. Activity
//!   brings them back and starts the delay again; nothing holds them: mouse movement over the
//!   visible desktop and keys, clicks or the wheel while the desktop has the focus and the cursor
//!   rests over it (found by the platform's looks, see [`activity`] and
//!   [`DesktopIcons::wants_tracking`]), and the desktop getting the focus (a click on it, Win+D,
//!   Tessera focusing it on an empty workspace).
//! * **Pause**: while Tessera is paused the icons look as Windows draws them.
//! * **Explorer restarts**: the look is applied again ([`DesktopIcons::resend`]); a new icon view
//!   looks normal, and the platform says so ([`DesktopIcons::new_view`]).

pub mod activity;

use tessera_config::DesktopIconsConfig;
use tessera_config::desktop_icons::DesktopIconsStatus;

/// Number of alpha steps of a fade.
pub const FADE_STEPS: u64 = 10;

/// What the icon view should look like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The view is shown.
    pub visible: bool,
    /// Its opacity (255 = opaque; ignored while hidden).
    pub alpha: u8,
}

impl Look {
    /// As Windows draws the icons: shown and opaque (Tessera's layering removed).
    pub const NORMAL: Self = Self { visible: true, alpha: 255 };
    /// Hidden (faded out first).
    pub const HIDDEN: Self = Self { visible: false, alpha: 0 };

    /// Whether this is the normal look.
    #[must_use]
    pub const fn is_normal(self) -> bool {
        self.visible && self.alpha == 255
    }
}

/// What the platform reports about the icon view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconsReport {
    /// The icon view was not found (Explorer does not run, or is starting).
    NotFound,
    /// A new icon view was found (Explorer restarted, or the view appeared after
    /// [`IconsReport::NotFound`]). It looks normal; the look that found it was not applied.
    Found,
    /// The opacity cannot be changed on this system (the reason): the icons were made opaque
    /// again and are only shown and hidden from now on.
    OpacityUnsupported(String),
}

/// What a command did with the icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconsCommand {
    /// Show them.
    Show,
    /// Hide them.
    Hide,
    /// Hide them if they are shown, show them otherwise.
    Toggle,
}

/// A running fade of the alpha value. The view is shown during the fade; at its end it takes
/// the look the fade leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fade {
    from: u8,
    to: Look,
    start: u64,
    duration: u64,
}

impl Fade {
    /// The steps done at `now` (0..=FADE_STEPS).
    fn step(&self, now: u64) -> u64 {
        if self.duration == 0 {
            return FADE_STEPS;
        }
        (now.saturating_sub(self.start) * FADE_STEPS / self.duration).min(FADE_STEPS)
    }

    fn look(&self, now: u64) -> Look {
        let k = self.step(now);
        if k >= FADE_STEPS {
            return self.to;
        }
        let (from, to) = (i64::from(self.from), i64::from(self.to.alpha));
        let alpha = from + (to - from) * i64::try_from(k).unwrap_or(0) / i64::try_from(FADE_STEPS).unwrap_or(1);
        Look { visible: true, alpha: u8::try_from(alpha.clamp(0, 255)).unwrap_or(u8::MAX) }
    }

    /// When the next step is due, always after `now` (`None` once the fade is complete).
    fn next_step(&self, now: u64) -> Option<u64> {
        let k = self.step(now);
        (k < FADE_STEPS).then(|| self.start + ((k + 1) * self.duration).div_ceil(FADE_STEPS))
    }
}

/// The state of the desktop icons.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct DesktopIcons {
    config: DesktopIconsConfig,
    /// Hidden by a command or the configuration.
    hidden: bool,
    paused: bool,
    session_locked: bool,
    /// A fullscreen application has the focus: the desktop is covered, the mouse is not watched.
    covered: bool,
    /// Faded out by auto-hide.
    auto_hidden: bool,
    /// The last activity over the desktop (auto-hide counts from here).
    idle_since: u64,
    /// The opacity can be changed (until the platform reports otherwise).
    opacity_ok: bool,
    /// The platform did not find the icon view, and has not found one since.
    view_missing: bool,
    problem: Option<String>,
    /// The look last handed out by [`Self::poll`].
    sent: Look,
    fade: Option<Fade>,
    /// Hand out the current look again even if it did not change.
    resend: bool,
}

impl DesktopIcons {
    /// The state for a configuration, at `now`. Nothing is handed out before the first poll.
    #[must_use]
    pub fn new(config: &DesktopIconsConfig, now: u64) -> Self {
        let mut s = Self {
            config: config.clone(),
            hidden: config.hidden,
            paused: false,
            session_locked: false,
            covered: false,
            auto_hidden: false,
            idle_since: now,
            opacity_ok: true,
            view_missing: false,
            problem: None,
            sent: Look::NORMAL,
            fade: None,
            resend: false,
        };
        s.retarget(now);
        s
    }

    /// Applies a new configuration. The hiding toggled by commands is reset only when `hidden`
    /// itself changed.
    pub fn configure(&mut self, config: &DesktopIconsConfig, now: u64) {
        if config.hidden != self.config.hidden {
            self.hidden = config.hidden;
        }
        if config.auto_hide != self.config.auto_hide {
            self.auto_hidden = false;
            self.idle_since = now;
        }
        self.config = config.clone();
        self.retarget(now);
    }

    /// Executes a command; returns a message for the caller.
    pub fn command(&mut self, command: IconsCommand, now: u64) -> String {
        let hide = match command {
            IconsCommand::Show => false,
            IconsCommand::Hide => true,
            IconsCommand::Toggle => !(self.hidden || self.auto_hidden),
        };
        self.hidden = hide;
        if !hide {
            self.auto_hidden = false;
            self.idle_since = now;
        }
        self.retarget(now);
        let mut message = if hide { "desktop icons hidden" } else { "desktop icons shown" }.to_owned();
        if self.paused {
            message.push_str(" (Tessera is paused: they look as Windows draws them until it resumes)");
        }
        message
    }

    /// Activity over the desktop: the mouse moved over it, or a key was typed while it has the
    /// focus. Shows auto-hidden icons and starts the delay again.
    pub fn activity(&mut self, now: u64) {
        self.idle_since = now;
        if self.auto_hidden {
            self.auto_hidden = false;
            self.retarget(now);
        }
    }

    /// The foreground window changed: `desktop` is whether it is the desktop (clicked, shown with
    /// Win+D, or focused by Tessera on an empty workspace), `fullscreen` whether it is a fullscreen
    /// application covering the desktop. The desktop getting the focus counts as activity once;
    /// it does not hold the icons.
    pub fn foreground(&mut self, desktop: bool, fullscreen: bool, now: u64) {
        self.covered = fullscreen && !desktop;
        if desktop {
            self.activity(now);
        }
    }

    /// Tessera was paused or resumed. Resuming counts as activity.
    pub fn set_paused(&mut self, paused: bool, now: u64) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        self.auto_hidden = false;
        self.idle_since = now;
        self.retarget(now);
    }

    /// The session was locked or unlocked (the mouse is not watched while it is locked).
    pub const fn set_session_locked(&mut self, locked: bool) {
        self.session_locked = locked;
    }

    /// The platform found a new icon view (Explorer restarted, or the view appeared after it was
    /// missing): it looks normal, and the look that found it was not applied. The current look is
    /// faded in from there.
    pub fn new_view(&mut self, now: u64) {
        self.fade = None;
        self.sent = Look::NORMAL;
        self.retarget(now);
    }

    /// The icon view is shown although Tessera hid it, with this alpha (`alpha`; 255 without
    /// layering): the shell showed it (the user switched Windows' own "Show desktop icons" on
    /// again). Tessera takes that as a show: the status says so, and a toggle hides them again.
    /// Ignored unless the icons are hidden and at rest.
    pub fn shown_by_shell(&mut self, alpha: u8, now: u64) {
        if self.sent.visible || self.fade.is_some() || self.paused {
            return;
        }
        self.hidden = false;
        self.auto_hidden = false;
        self.idle_since = now;
        self.sent = Look { visible: true, alpha };
        self.retarget(now);
    }

    /// The platform could not find the icon view, or found it again.
    pub fn found(&mut self, found: bool) {
        const NOT_FOUND: &str = "the desktop icon view was not found (is Explorer running?)";
        self.view_missing = !found;
        if found {
            if self.problem.as_deref() == Some(NOT_FOUND) {
                self.problem = None;
            }
        } else if self.opacity_ok {
            self.problem = Some(NOT_FOUND.to_owned());
        }
    }

    /// Hands out the current look again with the next poll: the platform could not apply it, or
    /// Explorer may have changed the view (`TaskbarCreated`, display and setting changes).
    pub const fn resend(&mut self) {
        self.resend = true;
    }

    /// The opacity cannot be changed: the icons are only shown and hidden from now on.
    pub fn opacity_failed(&mut self, reason: String, now: u64) {
        self.opacity_ok = false;
        self.problem = Some(reason);
        self.fade = None;
        self.retarget(now);
        self.resend = true;
    }

    /// Everything Tessera changed was undone (Tessera stops, or restarts after an internal
    /// error): the next poll applies the look from scratch.
    pub const fn restored(&mut self) {
        self.fade = None;
        self.sent = Look::NORMAL;
    }

    /// The look to apply now, if it differs from the last one handed out.
    pub fn poll(&mut self, now: u64) -> Option<Look> {
        if self.auto_hide_due(now) {
            self.auto_hidden = true;
            self.retarget(now);
        }
        let look = match self.fade {
            Some(f) => {
                let look = f.look(now);
                if f.step(now) >= FADE_STEPS {
                    self.fade = None;
                }
                look
            }
            None => self.target(),
        };
        if look == self.sent && !std::mem::take(&mut self.resend) {
            return None;
        }
        self.resend = false;
        self.sent = look;
        Some(look)
    }

    /// When [`Self::poll`] must run next: the next fade step or the end of the auto-hide delay.
    #[must_use]
    pub fn next_deadline(&self, now: u64) -> Option<u64> {
        let fade = self.fade.and_then(|f| f.next_step(now));
        let idle = self.auto_hide_armed().then(|| self.idle_since + self.config.auto_hide_delay_ms());
        match (fade, idle) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Whether the platform should report activity over the desktop: only while auto-hide
    /// decides about the icons, and not while a fullscreen application covers the desktop or the
    /// session is locked.
    #[must_use]
    pub const fn wants_tracking(&self) -> bool {
        self.config.auto_hide && !self.paused && !self.hidden && !self.covered && !self.session_locked
    }

    /// The look last handed out.
    #[must_use]
    pub const fn sent(&self) -> Look {
        self.sent
    }

    /// The platform reported the icon view missing and has not found one since: a view that
    /// exists now is one the platform has not looked at yet (Explorer is starting).
    #[must_use]
    pub const fn view_missing(&self) -> bool {
        self.view_missing
    }

    /// The status for `tesserac desktop-icons`; `locked`: the policy locks the commands.
    #[must_use]
    pub fn status(&self, locked: bool) -> DesktopIconsStatus {
        DesktopIconsStatus {
            opacity: self.config.opacity,
            hidden: self.hidden,
            auto_hide: self.config.auto_hide,
            auto_hide_delay_ms: self.config.auto_hide_delay_ms(),
            auto_hidden: self.auto_hidden,
            paused: self.paused,
            visible: self.sent.visible,
            alpha: self.sent.alpha,
            opacity_supported: self.opacity_ok,
            problem: self.problem.clone(),
            locked,
        }
    }

    /// Auto-hide may fade the icons out once the delay has passed.
    const fn auto_hide_armed(&self) -> bool {
        self.config.auto_hide && !self.auto_hidden && !self.hidden && !self.paused
    }

    fn auto_hide_due(&self, now: u64) -> bool {
        self.auto_hide_armed() && now >= self.idle_since + self.config.auto_hide_delay_ms()
    }

    /// The look the icons should end up with.
    fn target(&self) -> Look {
        if self.paused {
            Look::NORMAL
        } else if self.hidden || self.auto_hidden {
            Look::HIDDEN
        } else {
            Look { visible: true, alpha: if self.opacity_ok { self.config.alpha() } else { 255 } }
        }
    }

    /// Starts the change towards the target: a fade from where the icons are now, or a jump
    /// (no fades without opacity, or with `fade = 0`).
    fn retarget(&mut self, now: u64) {
        let target = self.target();
        let current = self.fade.map_or(self.sent, |f| f.look(now));
        if self.fade.is_some_and(|f| f.to == target) {
            return;
        }
        let from = if current.visible { current.alpha } else { 0 };
        let duration = self.config.fade_ms();
        // Without a fade the next poll jumps to the target (if it differs from the last look).
        self.fade = (self.opacity_ok && duration > 0 && from != target.alpha).then_some(Fade {
            from,
            to: target,
            start: now,
            duration,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> DesktopIconsConfig {
        let cfg = tessera_config::parse_str(&format!("[desktop_icons]\n{text}"), "test").unwrap();
        cfg.desktop_icons
    }

    /// Polls at every deadline until `until`; returns the looks handed out with their times.
    fn run(icons: &mut DesktopIcons, from: u64, until: u64) -> Vec<(u64, Look)> {
        let mut out = Vec::new();
        let mut now = from;
        loop {
            if let Some(look) = icons.poll(now) {
                out.push((now, look));
            }
            match icons.next_deadline(now) {
                Some(at) if at <= until => now = at.max(now + 1),
                _ => return out,
            }
        }
    }

    fn last(looks: &[(u64, Look)]) -> Look {
        looks.last().map(|(_, l)| *l).unwrap()
    }

    #[test]
    fn default_configuration_leaves_the_icons_alone() {
        let mut icons = DesktopIcons::new(&DesktopIconsConfig::default(), 0);
        assert_eq!(icons.poll(0), None);
        assert_eq!(icons.next_deadline(0), None);
        assert!(!icons.wants_tracking());
    }

    #[test]
    fn opacity_fades_in_ten_steps() {
        let mut icons = DesktopIcons::new(&config("opacity = 40\nfade = 0.2"), 0);
        let looks = run(&mut icons, 0, 1000);
        assert_eq!(looks.len(), 10, "{looks:?}");
        assert_eq!(looks[0], (20, Look { visible: true, alpha: 240 }));
        assert_eq!(looks[9], (200, Look { visible: true, alpha: 102 }));
        assert!(looks.windows(2).all(|w| w[0].1.alpha > w[1].1.alpha), "monotonic: {looks:?}");
        assert_eq!(icons.next_deadline(200), None);
    }

    #[test]
    fn hide_fades_out_then_hides_and_show_fades_in_from_zero() {
        let mut icons = DesktopIcons::new(&config("opacity = 50\nfade = 0"), 0);
        assert_eq!(icons.poll(0), Some(Look { visible: true, alpha: 128 }), "no fade: at once");
        icons.config.fade = 0.1;
        assert_eq!(icons.command(IconsCommand::Hide, 1000), "desktop icons hidden");
        let looks = run(&mut icons, 1000, 5000);
        assert!(looks[..looks.len() - 1].iter().all(|(_, l)| l.visible), "shown while fading: {looks:?}");
        assert_eq!(looks.last(), Some(&(1100, Look::HIDDEN)));
        icons.command(IconsCommand::Toggle, 2000);
        let looks = run(&mut icons, 2000, 5000);
        assert_eq!(looks[0], (2000, Look { visible: true, alpha: 0 }), "shown at once");
        assert_eq!(looks[1], (2010, Look { visible: true, alpha: 12 }), "then faded in");
        assert_eq!(last(&looks), Look { visible: true, alpha: 128 });
    }

    #[test]
    fn a_change_during_a_fade_continues_from_the_current_alpha() {
        let mut icons = DesktopIcons::new(&config("hidden = true\nfade = 0.2"), 0);
        let looks = run(&mut icons, 0, 100);
        assert_eq!(last(&looks), Look { visible: true, alpha: 128 }, "half way");
        icons.command(IconsCommand::Show, 100);
        let looks = run(&mut icons, 100, 1000);
        assert_eq!(looks[0].1, Look { visible: true, alpha: 140 }, "back up from 128: {looks:?}");
        assert_eq!(last(&looks), Look::NORMAL);
    }

    #[test]
    fn auto_hide_fades_out_after_the_delay_and_activity_brings_them_back() {
        let mut icons = DesktopIcons::new(&config("auto_hide = true\nauto_hide_delay = 5\nfade = 0.2"), 0);
        assert!(icons.wants_tracking());
        assert_eq!(icons.poll(0), None);
        assert_eq!(icons.next_deadline(0), Some(5000));
        icons.activity(3000);
        assert_eq!(icons.next_deadline(3000), Some(8000), "activity restarts the delay");
        let looks = run(&mut icons, 3000, 9000);
        assert_eq!(looks[0].0, 8020);
        assert_eq!(last(&looks), Look::HIDDEN);
        assert!(icons.status(false).auto_hidden);
        assert_eq!(icons.next_deadline(9000), None, "nothing to do while hidden");
        assert!(icons.wants_tracking(), "the mouse brings them back");
        icons.activity(20_000);
        let looks = run(&mut icons, 20_000, 20_300);
        assert_eq!(last(&looks), Look::NORMAL);
        assert_eq!(icons.next_deadline(20_300), Some(25_000));
    }

    #[test]
    fn the_desktop_getting_the_focus_is_activity_and_does_not_hold_the_icons() {
        let mut icons = DesktopIcons::new(&config("auto_hide = true\nauto_hide_delay = 2\nfade = 0"), 0);
        assert_eq!(run(&mut icons, 0, 2500).last().map(|x| x.1), Some(Look::HIDDEN));
        // Win+D, a click on the desktop, or Tessera focusing it on an empty workspace.
        icons.foreground(true, false, 3000);
        assert_eq!(icons.poll(3000), Some(Look::NORMAL));
        assert_eq!(icons.next_deadline(3000), Some(5000), "the delay runs while the desktop has the focus");
        assert!(icons.wants_tracking());
        assert_eq!(icons.poll(5000), Some(Look::HIDDEN));
        // Switching between other windows is no activity over the desktop.
        icons.activity(6000);
        assert_eq!(icons.poll(6000), Some(Look::NORMAL));
        icons.foreground(false, false, 7000);
        assert_eq!(icons.next_deadline(7000), Some(8000));
        assert_eq!(icons.poll(8000), Some(Look::HIDDEN));
    }

    /// Review P10-H1: a focused desktop does not disarm the auto-hide delay.
    #[test]
    fn a_focused_desktop_keeps_the_delay_running() {
        let cfg =
            DesktopIconsConfig { auto_hide: true, auto_hide_delay: 5.0, fade: 0.0, ..DesktopIconsConfig::default() };
        let mut icons = DesktopIcons::new(&cfg, 0);
        icons.foreground(true, false, 1000);
        assert_eq!(icons.poll(1000), None);
        assert_eq!(icons.next_deadline(1000), Some(6000), "the delay runs while the desktop has the focus");
    }

    #[test]
    fn a_fullscreen_application_stops_the_tracking() {
        let mut icons = DesktopIcons::new(&config("auto_hide = true"), 0);
        icons.foreground(false, true, 10);
        assert!(!icons.wants_tracking());
        icons.foreground(false, false, 20);
        assert!(icons.wants_tracking());
        icons.set_session_locked(true);
        assert!(!icons.wants_tracking());
        icons.set_session_locked(false);
        icons.command(IconsCommand::Hide, 30);
        assert!(!icons.wants_tracking(), "hidden by command: auto-hide does not decide");
    }

    #[test]
    fn pause_shows_the_icons_as_windows_draws_them() {
        let mut icons = DesktopIcons::new(&config("opacity = 40\nhidden = true\nfade = 0"), 0);
        assert_eq!(icons.poll(0), Some(Look::HIDDEN));
        icons.set_paused(true, 100);
        assert_eq!(icons.poll(100), Some(Look::NORMAL));
        assert!(!icons.wants_tracking());
        assert!(icons.command(IconsCommand::Show, 150).contains("paused"));
        assert_eq!(icons.poll(150), None, "still normal while paused");
        icons.set_paused(false, 200);
        assert_eq!(icons.poll(200), Some(Look { visible: true, alpha: 102 }));
    }

    #[test]
    fn pause_resets_auto_hide() {
        let mut icons = DesktopIcons::new(&config("auto_hide = true\nauto_hide_delay = 1\nfade = 0"), 0);
        assert_eq!(icons.poll(1000), Some(Look::HIDDEN));
        icons.set_paused(true, 2000);
        assert_eq!(icons.poll(2000), Some(Look::NORMAL));
        assert_eq!(icons.next_deadline(2000), None, "no auto-hide while paused");
        icons.set_paused(false, 9000);
        assert_eq!(icons.poll(9000), None);
        assert_eq!(icons.next_deadline(9000), Some(10_000), "resuming counts as activity");
    }

    #[test]
    fn a_new_icon_view_fades_in_from_normal() {
        let mut icons = DesktopIcons::new(&config("opacity = 40\nfade = 0.2"), 0);
        run(&mut icons, 0, 50);
        icons.new_view(60);
        let looks = run(&mut icons, 60, 1000);
        assert_eq!(looks[0], (80, Look { visible: true, alpha: 240 }), "faded from normal: {looks:?}");
        assert_eq!(last(&looks), Look { visible: true, alpha: 102 });
        // A view that looks as wanted already: nothing to do.
        let mut normal = DesktopIcons::new(&config("fade = 0.2"), 0);
        normal.new_view(10);
        assert_eq!(normal.poll(10), None);
        let mut hidden = DesktopIcons::new(&config("hidden = true\nfade = 0"), 0);
        assert_eq!(hidden.poll(0), Some(Look::HIDDEN));
        hidden.new_view(10);
        assert_eq!(hidden.poll(10), Some(Look::HIDDEN), "hidden at once");
    }

    /// Review P10-N2: `TaskbarCreated` without a new icon view only applies the current look
    /// again; hidden icons are not shown for a moment.
    #[test]
    fn taskbar_created_applies_the_current_look_again() {
        let cfg = DesktopIconsConfig { hidden: true, fade: 0.2, ..DesktopIconsConfig::default() };
        let mut icons = DesktopIcons::new(&cfg, 0);
        let looks = run(&mut icons, 0, 1000);
        assert_eq!(last(&looks), Look::HIDDEN);
        icons.resend();
        assert_eq!(icons.poll(1010), Some(Look::HIDDEN), "the current look, at once");
        assert_eq!(icons.poll(1011), None);
        assert_eq!(icons.next_deadline(1011), None);
    }

    #[test]
    fn icons_the_shell_showed_count_as_shown() {
        let mut icons = DesktopIcons::new(&config("opacity = 40\nfade = 0.2"), 0);
        icons.command(IconsCommand::Hide, 0);
        assert_eq!(last(&run(&mut icons, 0, 1000)), Look::HIDDEN);
        // The user switched Windows' "Show desktop icons" on again: the view is shown (with the
        // alpha of the last fade step).
        icons.shown_by_shell(26, 2000);
        let status = icons.status(false);
        assert!(!status.hidden && status.visible, "{status:?}");
        let looks = run(&mut icons, 2000, 3000);
        assert_eq!(last(&looks), Look { visible: true, alpha: 102 }, "and get the configured opacity");
        // One toggle hides them.
        icons.command(IconsCommand::Toggle, 4000);
        assert_eq!(last(&run(&mut icons, 4000, 5000)), Look::HIDDEN);
        // Ignored while they are shown or a fade runs.
        icons.command(IconsCommand::Show, 6000);
        icons.shown_by_shell(255, 6010);
        assert_eq!(last(&run(&mut icons, 6010, 7000)), Look { visible: true, alpha: 102 });
        icons.shown_by_shell(255, 7000);
        assert_eq!(icons.poll(7000), None);
    }

    #[test]
    fn opacity_failure_falls_back_to_show_and_hide() {
        let mut icons = DesktopIcons::new(&config("opacity = 40\nauto_hide = true\nauto_hide_delay = 1"), 0);
        assert!(icons.poll(20).is_some());
        icons.opacity_failed("refused".into(), 30);
        assert_eq!(icons.poll(30), Some(Look::NORMAL), "opaque at once");
        assert_eq!(icons.next_deadline(30), Some(1000), "no more fade steps");
        assert_eq!(icons.poll(1000), Some(Look::HIDDEN), "auto-hide jumps");
        icons.activity(1500);
        assert_eq!(icons.poll(1500), Some(Look::NORMAL));
        let status = icons.status(true);
        assert!(!status.opacity_supported && status.locked);
        assert_eq!(status.problem.as_deref(), Some("refused"));
    }

    #[test]
    fn reload_keeps_the_toggle_unless_hidden_changed() {
        let mut icons = DesktopIcons::new(&config("fade = 0"), 0);
        icons.command(IconsCommand::Hide, 10);
        assert_eq!(icons.poll(10), Some(Look::HIDDEN));
        icons.configure(&config("fade = 0\nopacity = 80"), 20);
        assert_eq!(icons.poll(20), None, "still hidden");
        icons.configure(&config("fade = 0\nopacity = 80\nhidden = true"), 30);
        icons.configure(&config("fade = 0\nopacity = 80\nhidden = false"), 40);
        assert_eq!(icons.poll(40), Some(Look { visible: true, alpha: 204 }), "the configuration changed");
    }

    #[test]
    fn fade_steps_are_always_in_the_future() {
        let f = Fade { from: 0, to: Look::NORMAL, start: 100, duration: 15 };
        let mut now = 100;
        let mut steps = 0;
        while let Some(at) = f.next_step(now) {
            assert!(at > now, "{at} after {now}");
            assert!(f.step(at) > f.step(now));
            now = at;
            steps += 1;
        }
        assert_eq!((steps, f.look(now)), (10, Look::NORMAL));
    }

    #[test]
    fn not_found_is_reported_until_found() {
        let mut icons = DesktopIcons::new(&DesktopIconsConfig::default(), 0);
        assert!(!icons.view_missing());
        icons.found(false);
        assert!(icons.status(false).problem.is_some());
        assert!(icons.view_missing());
        icons.found(true);
        assert!(icons.status(false).problem.is_none());
        assert!(!icons.view_missing());
        icons.resend();
        assert_eq!(icons.poll(5), Some(Look::NORMAL));
        // Review P10v2-N1: known also when the problem shown is another one (the opacity).
        icons.opacity_failed("refused".into(), 10);
        icons.found(false);
        assert!(icons.view_missing());
        assert_eq!(icons.status(false).problem.as_deref(), Some("refused"));
    }

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn expected(icons: &DesktopIcons, cfg: &DesktopIconsConfig) -> Look {
        let s = icons.status(false);
        if s.paused {
            Look::NORMAL
        } else if s.hidden || s.auto_hidden {
            Look::HIDDEN
        } else {
            Look { visible: true, alpha: if s.opacity_supported { cfg.alpha() } else { 255 } }
        }
    }

    /// From the review of phase 10: random commands, activity, focus changes, pauses, reloads,
    /// re-applied looks, new icon views, views the shell showed and an opacity failure, polled at
    /// every deadline like the manager does. Checked after every step:
    /// * deadlines lie in the future;
    /// * without opacity every visible look is opaque;
    /// * with fades, consecutive looks change the alpha by at most one step (no jumps), also when a
    ///   command arrives in the middle of a fade; hiding happens only after fading out (the first
    ///   look after a new view, a view the shell showed or an opacity failure may jump);
    /// * once nothing is due, the look handed out last is the target of the state.
    #[test]
    fn random_inputs_keep_the_looks_consistent() {
        let mut rng = Lcg(0x5eed_1234);
        let mut checked = 0u64;
        for _case in 0..400 {
            let mut cfg = DesktopIconsConfig {
                opacity: u8::try_from(10 + rng.below(91)).unwrap(),
                hidden: rng.below(4) == 0,
                auto_hide: rng.below(2) == 0,
                auto_hide_delay: 1.0 + rng.below(5) as f64,
                fade: [0.05, 0.2, 1.0, 2.0][usize::try_from(rng.below(4)).unwrap()],
            };
            let mut now = rng.below(1000);
            let mut icons = DesktopIcons::new(&cfg, now);
            let mut prev: Option<Look> = None;
            let mut opacity_ok = true;
            let max_step = 26; // 255 / 10, rounded up
            // The next look may jump (the view's look changed outside the fades).
            let mut jump_allowed = false;
            for _step in 0..60 {
                // An input.
                match rng.below(13) {
                    0 => {
                        icons.command(IconsCommand::Hide, now);
                    }
                    1 => {
                        icons.command(IconsCommand::Show, now);
                    }
                    2 => {
                        icons.command(IconsCommand::Toggle, now);
                    }
                    3 | 4 => icons.activity(now),
                    5 => icons.foreground(rng.below(2) == 0, rng.below(3) == 0, now),
                    6 => icons.set_paused(rng.below(2) == 0, now),
                    7 => {
                        cfg.opacity = u8::try_from(10 + rng.below(91)).unwrap();
                        cfg.auto_hide = rng.below(2) == 0;
                        icons.configure(&cfg, now);
                    }
                    8 => {
                        if rng.below(2) == 0 {
                            icons.resend();
                        } else {
                            icons.new_view(now);
                            jump_allowed = true;
                        }
                    }
                    9 if rng.below(10) == 0 => {
                        icons.opacity_failed("refused".into(), now);
                        opacity_ok = false;
                        jump_allowed = true;
                    }
                    10 => {
                        let alpha = if opacity_ok { u8::try_from(rng.below(256)).unwrap() } else { 255 };
                        icons.shown_by_shell(alpha, now);
                        jump_allowed = true;
                    }
                    _ => {}
                }
                // Poll at every deadline within a random stretch of time.
                let until = now + rng.below(3000);
                loop {
                    if let Some(look) = icons.poll(now) {
                        if !opacity_ok && look.visible {
                            assert_eq!(look.alpha, 255, "translucent without opacity");
                        }
                        if let Some(p) = prev
                            && opacity_ok
                            && !jump_allowed
                        {
                            let a = if p.visible { i32::from(p.alpha) } else { 0 };
                            let b = if look.visible { i32::from(look.alpha) } else { 0 };
                            assert!((a - b).abs() <= max_step, "jump {p:?} -> {look:?} (cfg {cfg:?})");
                        }
                        jump_allowed = false;
                        prev = Some(look);
                        checked += 1;
                    }
                    match icons.next_deadline(now) {
                        Some(at) => {
                            assert!(at > now, "deadline {at} not after {now}");
                            if at > until {
                                now = until;
                                break;
                            }
                            now = at;
                        }
                        None => {
                            assert_eq!(icons.sent(), expected(&icons, &cfg), "settled on the wrong look (cfg {cfg:?})");
                            now = until;
                            break;
                        }
                    }
                }
            }
        }
        assert!(checked > 10_000, "{checked} looks checked");
    }
}

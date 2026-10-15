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
//! * **Opacity** below 100 % makes the icon view a layered window with that alpha. If Windows
//!   refuses ([`DesktopIcons::opacity_failed`]), the icons are only shown and hidden from then on,
//!   without fades, and the status says why.
//! * **Hiding** (a command or `hidden = true`) fades the icons out and then hides the view; the
//!   shell's own "Show desktop icons" setting is never changed.
//! * **Auto-hide** fades the icons out after the delay without activity over the desktop:
//!   mouse movement over the visible desktop (reported by the platform, see
//!   [`DesktopIcons::wants_tracking`]), the desktop getting the focus (clicked, Win+D) and every
//!   moment while it has the keyboard focus count as activity, and the icons fade in again.
//! * **Pause**: while Tessera is paused the icons look as Windows draws them.
//! * **Explorer restart**: the new icon view looks normal; [`DesktopIcons::shell_restarted`]
//!   makes the next poll apply the current look again.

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
    /// The icon view was found again after [`IconsReport::NotFound`].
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
    /// The desktop has the keyboard focus (the icons stay shown).
    desktop_focused: bool,
    /// A fullscreen application has the focus: the desktop is covered, the mouse is not watched.
    covered: bool,
    /// Faded out by auto-hide.
    auto_hidden: bool,
    /// The last activity over the desktop (auto-hide counts from here).
    idle_since: u64,
    /// The opacity can be changed (until the platform reports otherwise).
    opacity_ok: bool,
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
            desktop_focused: false,
            covered: false,
            auto_hidden: false,
            idle_since: now,
            opacity_ok: true,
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

    /// Activity over the desktop: the mouse moved over it.
    pub fn activity(&mut self, now: u64) {
        self.idle_since = now;
        if self.auto_hidden {
            self.auto_hidden = false;
            self.retarget(now);
        }
    }

    /// The foreground window changed: `desktop` is whether it is the desktop (clicked, or shown
    /// with Win+D), `fullscreen` whether it is a fullscreen application covering the desktop.
    pub fn foreground(&mut self, desktop: bool, fullscreen: bool, now: u64) {
        self.covered = fullscreen && !desktop;
        // Getting the focus shows the icons; losing it starts the delay.
        if desktop || self.desktop_focused {
            self.desktop_focused = desktop;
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

    /// Explorer started again: its new icon view looks normal. The current look (the end of a
    /// running fade) is handed out again by the next poll.
    pub fn shell_restarted(&mut self, now: u64) {
        self.fade = None;
        self.sent = Look::NORMAL;
        self.retarget(now);
        self.resend = true;
    }

    /// The platform could not find the icon view, or found it again.
    pub fn found(&mut self, found: bool) {
        const NOT_FOUND: &str = "the desktop icon view was not found (is Explorer running?)";
        if found {
            if self.problem.as_deref() == Some(NOT_FOUND) {
                self.problem = None;
            }
        } else if self.opacity_ok {
            self.problem = Some(NOT_FOUND.to_owned());
        }
    }

    /// Hands out the current look again with the next poll (after the platform could not apply
    /// it).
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

    /// Whether the platform should report mouse movement over the desktop: only while auto-hide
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
        self.config.auto_hide && !self.auto_hidden && !self.hidden && !self.paused && !self.desktop_focused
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
    fn the_focused_desktop_keeps_the_icons_and_leaving_it_starts_the_delay() {
        let mut icons = DesktopIcons::new(&config("auto_hide = true\nauto_hide_delay = 2\nfade = 0"), 0);
        assert_eq!(run(&mut icons, 0, 2500).last().map(|x| x.1), Some(Look::HIDDEN));
        // Win+D or a click on the desktop: the desktop gets the focus.
        icons.foreground(true, false, 3000);
        assert_eq!(icons.poll(3000), Some(Look::NORMAL));
        assert_eq!(icons.next_deadline(3000), None, "no auto-hide while the desktop has the focus");
        assert_eq!(icons.poll(60_000), None);
        // Switching between other windows is no activity over the desktop.
        icons.foreground(false, false, 60_000);
        assert_eq!(icons.next_deadline(60_000), Some(62_000));
        icons.foreground(false, false, 61_000);
        assert_eq!(icons.next_deadline(61_000), Some(62_000));
        assert_eq!(icons.poll(62_000), Some(Look::HIDDEN));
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
    fn explorer_restart_applies_the_current_look_again() {
        let mut icons = DesktopIcons::new(&config("opacity = 40\nfade = 0.2"), 0);
        run(&mut icons, 0, 50);
        icons.shell_restarted(60);
        let looks = run(&mut icons, 60, 1000);
        assert_eq!(looks[0].0, 60, "at once");
        assert_eq!(last(&looks), Look { visible: true, alpha: 102 });
        // Nothing running: the same look is handed out again.
        icons.shell_restarted(2000);
        assert_eq!(icons.poll(2000), Some(Look { visible: true, alpha: 255 }), "fades from normal again");
        let mut hidden = DesktopIcons::new(&config("hidden = true\nfade = 0"), 0);
        assert_eq!(hidden.poll(0), Some(Look::HIDDEN));
        hidden.shell_restarted(10);
        assert_eq!(hidden.poll(10), Some(Look::HIDDEN), "a jump is handed out although unchanged");
        assert_eq!(hidden.poll(11), None);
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
        icons.found(false);
        assert!(icons.status(false).problem.is_some());
        icons.found(true);
        assert!(icons.status(false).problem.is_none());
        icons.resend();
        assert_eq!(icons.poll(5), Some(Look::NORMAL));
    }
}

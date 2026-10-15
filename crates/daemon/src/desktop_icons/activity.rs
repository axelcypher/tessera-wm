//! Activity over the desktop, for auto-hiding the desktop icons: what the platform's looks mean
//! (the portable logic; the platform only reads Windows' state).
//!
//! While auto-hide watches ([`super::DesktopIcons::wants_tracking`]), the platform's UI thread
//! looks every [`LOOK_MS`] whether there was input since the last look
//! ([`DesktopProbe::last_input`], one call). Only after input it reads the cursor, the window
//! under it and, for input without mouse movement, whether the desktop has the focus.
//! [`ActivityWatch::look`] decides whether that was activity over the desktop:
//!
//! * The cursor moved: activity if it is over the visible desktop now.
//! * Other input (a key, a click, the wheel): activity if the desktop has the focus **and** the
//!   cursor rests over it (or over no window), so typing to select an icon and a click or the
//!   wheel on the desktop count. The wheel over a window on another monitor (Windows scrolls the
//!   window under the cursor), a click on Tessera's bar and keys typed while the cursor rests on
//!   another window do not. Tessera's own hotkeys do not count either ([`ActivityWatch::hotkey`]).
//!   Programs that inject keys (keep-awake tools) count while the desktop has the focus and the
//!   cursor rests over it: their keys cannot be told from typing.
//!
//! The manager hears of activity at once when the mouse moves onto the desktop, then at most
//! every [`REPORT_MS`] while it goes on; activity a look found but did not report yet is
//! reported by the next look. So while the mouse keeps moving over the desktop the reports are
//! less than [`REPORT_MS`] + [`LOOK_MS`] apart, well below the smallest auto-hide delay (the
//! icons do not fade out in between), and the last activity reaches the manager at most one look
//! late (the delay never runs out early).

/// Interval of the platform's looks for activity (a timer of its UI thread, only while auto-hide
/// watches).
pub const LOOK_MS: u64 = 250;
/// While activity goes on, the manager hears of it at most this often: a little less than two
/// looks, so that it is every second look also when a tick of the timer comes a little early
/// (about twice per second).
pub const REPORT_MS: u64 = 400;
/// Input up to this long after a hotkey of Tessera was pressed is taken as releasing its keys
/// (no activity).
pub const HOTKEY_KEYS_MS: u32 = 1_000;

/// What is under the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Under {
    /// The desktop (the top level window under the cursor is the desktop window).
    Desktop,
    /// Another top level window: an application, the taskbar, Tessera's bar.
    Window,
    /// No window.
    Nothing,
}

/// What the platform reads for a look. [`ActivityWatch::look`] asks for each value only when it
/// needs it.
pub trait DesktopProbe {
    /// When the last input in the session happened (keyboard or mouse, also injected input), as
    /// a millisecond tick count that wraps around (`GetLastInputInfo`).
    fn last_input(&mut self) -> Option<u32>;
    /// The cursor position.
    fn cursor(&mut self) -> Option<(i32, i32)>;
    /// What is under the cursor at `cursor`.
    fn under(&mut self, cursor: (i32, i32)) -> Under;
    /// Whether the desktop has the focus.
    fn desktop_focused(&mut self) -> bool;
}

/// Decides from the platform's looks whether there was activity over the desktop and when the
/// manager hears of it (see the module documentation).
#[derive(Debug, Clone, Default)]
pub struct ActivityWatch {
    /// The time of the last input seen.
    input: u32,
    /// The cursor position at the last look with input.
    cursor: (i32, i32),
    /// The cursor was over the desktop at the last look with input.
    over: bool,
    /// When the manager heard of activity last.
    reported: Option<u64>,
    /// A look found activity that the manager has not heard of yet.
    pending: bool,
    /// The time of the input of Tessera's last hotkey.
    hotkey: Option<u32>,
}

impl ActivityWatch {
    /// A watch that has not started.
    #[must_use]
    pub const fn new() -> Self {
        Self { input: 0, cursor: (0, 0), over: false, reported: None, pending: false, hotkey: None }
    }

    /// Starts watching: input before now is no activity.
    pub fn start(&mut self, probe: &mut impl DesktopProbe) {
        self.input = probe.last_input().unwrap_or(0);
        self.cursor = probe.cursor().unwrap_or_default();
        self.over = false;
        self.pending = false;
        self.hotkey = None;
    }

    /// Stops watching; activity the manager has not heard of yet is dropped.
    pub const fn stop(&mut self) {
        self.over = false;
        self.pending = false;
    }

    /// A hotkey of Tessera was pressed; `input` is the time of the last input now (its key).
    /// That input, and releasing the keys within [`HOTKEY_KEYS_MS`], is no activity.
    pub const fn hotkey(&mut self, input: Option<u32>) {
        if input.is_some() {
            self.hotkey = input;
        }
    }

    /// One look at `now` (milliseconds): whether the manager hears of activity now.
    pub fn look(&mut self, probe: &mut impl DesktopProbe, now: u64) -> bool {
        let Some(input) = probe.last_input() else { return self.flush(now) };
        if std::mem::replace(&mut self.input, input) == input {
            // No input since the last look.
            return self.flush(now);
        }
        let Some(cursor) = probe.cursor() else { return self.flush(now) };
        let moved = std::mem::replace(&mut self.cursor, cursor) != cursor;
        let under = probe.under(cursor);
        let over = under == Under::Desktop;
        let was_over = std::mem::replace(&mut self.over, over);
        let active =
            if moved { over } else { under != Under::Window && !self.hotkey_keys(input) && probe.desktop_focused() };
        if !active {
            return self.flush(now);
        }
        let entered = moved && over && !was_over;
        if entered || self.reported.is_none_or(|at| now >= at.saturating_add(REPORT_MS)) {
            self.report(now)
        } else {
            self.pending = true;
            false
        }
    }

    /// Whether input at `input` belongs to Tessera's last hotkey.
    fn hotkey_keys(&mut self, input: u32) -> bool {
        match self.hotkey {
            Some(at) if input.wrapping_sub(at) <= HOTKEY_KEYS_MS => true,
            Some(_) => {
                self.hotkey = None;
                false
            }
            None => false,
        }
    }

    /// Reports activity a look found before, if any.
    fn flush(&mut self, now: u64) -> bool {
        self.pending && self.report(now)
    }

    fn report(&mut self, now: u64) -> bool {
        self.pending = false;
        self.reported = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use tessera_config::DesktopIconsConfig;
    use tessera_config::desktop_icons::AUTO_HIDE_DELAY_RANGE;

    use super::super::{DesktopIcons, Look};
    use super::*;

    /// A simulated desktop: the input time, the cursor, what is under it and the focus, with the
    /// number of reads (a look without input must read only the input time).
    #[derive(Debug, Default)]
    struct Desk {
        input: u32,
        cursor: (i32, i32),
        under: Option<Under>,
        focused: bool,
        reads: u32,
    }

    impl DesktopProbe for Desk {
        fn last_input(&mut self) -> Option<u32> {
            Some(self.input)
        }
        fn cursor(&mut self) -> Option<(i32, i32)> {
            self.reads += 1;
            Some(self.cursor)
        }
        fn under(&mut self, _cursor: (i32, i32)) -> Under {
            self.reads += 1;
            self.under.unwrap_or(Under::Desktop)
        }
        fn desktop_focused(&mut self) -> bool {
            self.reads += 1;
            self.focused
        }
    }

    impl Desk {
        /// Input at `at` (a key, a click, the wheel) without moving the mouse.
        fn key(&mut self, at: u32) {
            self.input = at;
        }
        /// The mouse moves to `x` at `at`.
        fn mouse(&mut self, at: u32, x: i32) {
            self.input = at;
            self.cursor = (x, 0);
        }
    }

    fn started(desk: &mut Desk) -> ActivityWatch {
        let mut w = ActivityWatch::new();
        w.start(desk);
        w
    }

    #[test]
    fn a_look_without_input_reads_nothing_else() {
        let mut desk = Desk { input: 5, ..Desk::default() };
        let mut w = started(&mut desk);
        desk.reads = 0;
        for i in 1..=8 {
            assert!(!w.look(&mut desk, i * LOOK_MS));
        }
        assert_eq!(desk.reads, 0, "only the input time is read while nothing happens");
    }

    #[test]
    fn the_mouse_moving_onto_the_desktop_is_reported_at_once() {
        let mut desk = Desk { under: Some(Under::Window), ..Desk::default() };
        let mut w = started(&mut desk);
        desk.mouse(100, 10);
        assert!(!w.look(&mut desk, 250), "over a window: no activity");
        desk.under = Some(Under::Desktop);
        desk.mouse(300, 20);
        assert!(w.look(&mut desk, 500), "onto the desktop: at once");
        desk.under = Some(Under::Window);
        desk.mouse(550, 30);
        assert!(!w.look(&mut desk, 600));
        desk.under = Some(Under::Desktop);
        desk.mouse(650, 40);
        assert!(w.look(&mut desk, 700), "onto the desktop again: at once, also within the report interval");
    }

    /// Review P10v2-N2: input without mouse movement counts only while the desktop has the focus
    /// and the cursor rests over it (or over no window).
    #[test]
    fn input_without_movement_counts_only_with_the_cursor_on_the_focused_desktop() {
        let mut desk = Desk { focused: true, under: Some(Under::Window), ..Desk::default() };
        let mut w = started(&mut desk);
        // The wheel over a window on another monitor (Windows scrolls it), a click on the bar.
        let mut now = 0;
        for at in [100, 400, 700, 1000, 1300] {
            desk.key(at);
            now += 2 * LOOK_MS;
            assert!(!w.look(&mut desk, now), "input over another window at {at}");
        }
        // Typing to select an icon, a click or the wheel on the desktop.
        desk.under = Some(Under::Desktop);
        desk.key(2000);
        assert!(w.look(&mut desk, 3000));
        // Over no window.
        desk.under = Some(Under::Nothing);
        desk.key(3500);
        assert!(w.look(&mut desk, 4000));
        // The cursor on the desktop, but another window has the focus.
        desk.under = Some(Under::Desktop);
        desk.focused = false;
        desk.key(4500);
        assert!(!w.look(&mut desk, 5000), "keys typed into another window");
    }

    /// Review P10v2-N2: Tessera's hotkeys (and releasing their keys) are no activity, also with
    /// the cursor on the focused desktop of an empty workspace; typing later is.
    #[test]
    fn tesseras_hotkeys_are_no_activity() {
        let mut desk = Desk { focused: true, ..Desk::default() };
        let mut w = started(&mut desk);
        desk.key(1000);
        w.hotkey(desk.last_input());
        assert!(!w.look(&mut desk, 1100), "the hotkey's key");
        desk.key(1000 + HOTKEY_KEYS_MS);
        assert!(!w.look(&mut desk, 2100), "releasing its keys");
        desk.key(1001 + HOTKEY_KEYS_MS);
        assert!(w.look(&mut desk, 2350), "a key typed afterwards");
        // A hotkey with the mouse moving over the desktop: the movement counts.
        desk.key(5000);
        w.hotkey(desk.last_input());
        desk.mouse(5010, 50);
        assert!(w.look(&mut desk, 5250));
        // The tick count wraps around.
        desk.key(u32::MAX - 10);
        w.hotkey(desk.last_input());
        desk.key(20);
        assert!(!w.look(&mut desk, 9000), "released after the wrap");
    }

    /// Review P10v2-N3: while the mouse keeps moving over the desktop the manager hears of it
    /// about twice per second, also with irregular ticks of the timer, never more than
    /// `REPORT_MS + LOOK_MS` apart; the end of the movement reaches it at most one look late.
    #[test]
    fn continuing_activity_is_reported_often_enough_and_the_end_at_most_one_look_late() {
        let mut desk = Desk::default();
        let mut w = started(&mut desk);
        let ticks = [250u64, 235, 266, 250, 249, 251, 240, 260];
        let (mut now, mut reports, mut last_move) = (0u64, Vec::new(), 0u64);
        for i in 0..80 {
            let step = ticks[i % ticks.len()];
            // The mouse moves all the time between the looks until 15 s.
            if now < 15_000 {
                last_move = now + step - 10;
                desk.mouse(u32::try_from(last_move).unwrap(), i32::try_from(i + 1).unwrap());
            }
            now += step;
            if w.look(&mut desk, now) {
                reports.push(now);
            }
        }
        let gaps: Vec<u64> = reports.windows(2).map(|p| p[1] - p[0]).collect();
        let moving = &gaps[..gaps.len() - 1];
        assert!(moving.iter().all(|g| *g >= REPORT_MS && *g < REPORT_MS + 266 + 1), "{gaps:?}");
        assert!(moving.len() >= 25, "about twice per second for 15 s: {gaps:?}");
        let end = *reports.last().unwrap();
        assert!(end > last_move && end - last_move <= 2 * 266, "the end, {} ms after it", end - last_move);
    }

    /// Review P10v2-N3, the looks feeding the state of the icons as the manager does: with the
    /// smallest auto-hide delay the icons stay while the mouse keeps moving over the desktop
    /// (irregular ticks, the manager a little late), and they fade out no earlier than the delay
    /// after it stopped.
    #[test]
    fn the_smallest_delay_holds_the_icons_while_the_mouse_moves_over_the_desktop() {
        let cfg = DesktopIconsConfig {
            auto_hide: true,
            auto_hide_delay: AUTO_HIDE_DELAY_RANGE.0,
            fade: 0.2,
            ..DesktopIconsConfig::default()
        };
        let delay = cfg.auto_hide_delay_ms();
        let mut icons = DesktopIcons::new(&cfg, 0);
        let mut desk = Desk::default();
        let mut w = started(&mut desk);
        let ticks = [250u64, 266, 235, 250, 251, 249, 266, 234];
        let stop = 10_000;
        let (mut next_look, mut k, mut x, mut last_move) = (ticks[0], 0, 0, 0);
        let mut heard = std::collections::VecDeque::new();
        let mut looks = Vec::new();
        for t in 0..stop + 3_000 {
            if t == next_look {
                if t < stop {
                    x += 1;
                    last_move = t - 5;
                    desk.mouse(u32::try_from(last_move).unwrap(), x);
                }
                if w.look(&mut desk, t) {
                    // Handled by the manager a little later.
                    heard.push_back(t + 3);
                }
                k += 1;
                next_look += ticks[k % ticks.len()];
            }
            if heard.front() == Some(&t) {
                heard.pop_front();
                icons.activity(t);
            }
            if let Some(look) = icons.poll(t) {
                looks.push((t, look));
            }
        }
        let first = looks.first().copied();
        assert!(
            first.is_some_and(|(at, _)| at >= last_move + delay),
            "the icons changed at {first:?}; the mouse moved until {last_move}"
        );
        assert_eq!(looks.last().map(|l| l.1), Some(Look::HIDDEN), "and faded out once it rested");
    }

    #[test]
    fn a_found_activity_is_reported_by_the_next_look_when_the_mouse_leaves() {
        let mut desk = Desk::default();
        let mut w = started(&mut desk);
        desk.mouse(100, 1);
        assert!(w.look(&mut desk, 250));
        desk.mouse(300, 2);
        assert!(!w.look(&mut desk, 500), "too soon");
        // Onto a window: no activity, but the one found before is reported now.
        desk.under = Some(Under::Window);
        desk.mouse(600, 3);
        assert!(w.look(&mut desk, 750));
        assert!(!w.look(&mut desk, 1000), "reported once");
        // A stop drops it.
        desk.under = Some(Under::Desktop);
        desk.mouse(1100, 4);
        assert!(w.look(&mut desk, 1250), "onto the desktop");
        desk.mouse(1300, 5);
        assert!(!w.look(&mut desk, 1500));
        w.stop();
        assert!(!w.look(&mut desk, 1750));
    }
}

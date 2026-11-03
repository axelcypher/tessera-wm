//! Review of phase 10 (desktop icons), attempt 4: tests of the reviewer
//! (`docs/reviews/phase-10-attempt-4.md`) for the fix of P10v3-N1 in `ae5ef05` (input held back
//! while a modifier key is down).
//!
//! For the run this file was copied to `crates/daemon/src/desktop_icons/review_p10a4.rs` and
//! included at the end of `desktop_icons/activity.rs`:
//!
//! ```text
//! #[cfg(test)]
//! #[path = "review_p10a4.rs"]
//! mod review_p10a4;
//! cargo test -p tessera-daemon review_p10a4 -- --nocapture
//! ```
//!
//! Both were removed after the run. `ok_*` tests check behaviour the review relies on; `bug_*`
//! tests fail on the reviewed commit (`ee82d69`, `dev`).

use super::*;

/// A simulated desktop: the input time, the cursor, what is under it, the focus and the
/// modifier keys.
#[derive(Debug, Default)]
struct Desk {
    input: u32,
    cursor: (i32, i32),
    under: Option<Under>,
    focused: bool,
    modifier: bool,
}

impl DesktopProbe for Desk {
    fn last_input(&mut self) -> Option<u32> {
        Some(self.input)
    }
    fn cursor(&mut self) -> Option<(i32, i32)> {
        Some(self.cursor)
    }
    fn under(&mut self, _cursor: (i32, i32)) -> Under {
        self.under.unwrap_or(Under::Desktop)
    }
    fn desktop_focused(&mut self) -> bool {
        self.focused
    }
    fn modifiers_down(&mut self) -> bool {
        self.modifier
    }
}

fn started(desk: &mut Desk) -> ActivityWatch {
    let mut w = ActivityWatch::new();
    w.start(desk);
    w
}

/// Looks every `LOOK_MS` from `from` to `to`; returns the times of the reports.
fn looks(
    w: &mut ActivityWatch,
    desk: &mut Desk,
    from: u64,
    to: u64,
    mut input: impl FnMut(&mut Desk, u64),
) -> Vec<u64> {
    let mut reports = Vec::new();
    let mut t = from;
    while t < to {
        input(desk, t);
        if w.look(desk, t) {
            reports.push(t);
        }
        t += LOOK_MS;
    }
    reports
}

/// Ctrl+A on the desktop (no hotkey of Tessera): counts when Ctrl is released, as documented.
#[test]
fn ok_a_combination_on_the_desktop_counts_when_the_modifier_is_released() {
    let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() };
    let mut w = started(&mut desk);
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100));
    desk.input = 10_150;
    assert!(!w.look(&mut desk, 10_350));
    desk.modifier = false;
    desk.input = 10_400;
    assert!(w.look(&mut desk, 10_600));
}

/// The user presses Win on an empty workspace (the desktop has the focus, the cursor rests on
/// it): the Start menu opens and takes the focus, the user starts a program and types in it for
/// ten seconds. Nothing of this is activity over the desktop after the Win key (before the fix,
/// the look after the Win key counted at once). The held-back Win key is reported only at the
/// first look without new input, ten seconds later, while the user works in another program: the
/// held input is not dropped when later input does not count, and the expiry does not look at
/// the focus or the cursor again.
#[test]
fn bug_held_input_is_reported_much_later_after_input_elsewhere() {
    let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() };
    let mut w = started(&mut desk);
    // Win down at 10 000, seen by the look at 10 100 (held back).
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100), "the Win key is held back");
    // Win up at 10 150: the Start menu has the focus. Typing in the Start menu and then in the
    // program it started, every 100 ms until 20 000.
    let reports = looks(&mut w, &mut desk, 10_350, 23_000, |desk, t| {
        desk.modifier = false;
        desk.focused = false;
        if t < 20_000 {
            desk.input = u32::try_from(t).unwrap_or(u32::MAX) - 50;
        }
    });
    eprintln!("reports after the Win key: {reports:?}");
    assert!(
        reports.is_empty(),
        "the held-back Win key was reported at {reports:?}, while another program has the focus and long after \
         the key was released"
    );
}

/// The same with the mouse: Shift held on the desktop, then the mouse moves over a window and
/// keeps moving there for five seconds. The held Shift counts when the mouse rests, over the
/// window.
#[test]
fn bug_held_input_is_reported_after_the_mouse_moved_to_a_window() {
    let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() };
    let mut w = started(&mut desk);
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100));
    let mut x = 0;
    let reports = looks(&mut w, &mut desk, 10_350, 17_000, |desk, t| {
        desk.under = Some(Under::Window);
        if t < 15_000 {
            x += 10;
            desk.cursor = (x, 0);
            desk.input = u32::try_from(t).unwrap_or(u32::MAX) - 20;
        } else if desk.modifier {
            // Shift released (key up: input), the mouse rests over the window.
            desk.modifier = false;
            desk.input = u32::try_from(t).unwrap_or(u32::MAX) - 20;
        }
    });
    eprintln!("reports: {reports:?}");
    assert!(reports.is_empty(), "the held Shift was reported at {reports:?} with the cursor over a window");
}

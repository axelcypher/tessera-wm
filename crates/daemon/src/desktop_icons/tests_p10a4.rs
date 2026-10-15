//! Tests of the review of phase 10, attempt 4 (`docs/reviews/phase-10-attempt-4.md`), adopted from
//! `review-tests/phase-10-attempt-4.rs`: input held back while a modifier key is down (the fix
//! of P10v3-N1) and what happens to it when the input that follows is no activity (P10v4-N1).
//!
//! The reviewer's `bug_*` tests failed on the reviewed commit; they are renamed after the
//! behaviour they check since the fix of P10v4-N1 (held input is dropped when later input does
//! not count, and is reported after the expiry only if the desktop still has the focus and the
//! cursor rests over it). One test is added for the expiry without further input.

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
fn a_combination_on_the_desktop_counts_when_the_modifier_is_released() {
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
/// ten seconds. Nothing of this is activity over the desktop after the Win key (before the fix
/// of P10v3-N1, the look after the Win key counted at once). Review P10v4-N1: the held-back Win
/// key was reported at the first look without new input, ten seconds later, while the user
/// worked in another program; the input that does not count now drops it.
#[test]
fn held_input_is_dropped_after_input_elsewhere() {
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
/// keeps moving there for five seconds. Review P10v4-N1: the held Shift counted when the mouse
/// rested, over the window; the movement over the window now drops it.
#[test]
fn held_input_is_dropped_after_the_mouse_moved_to_a_window() {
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

/// Added with the fix of P10v4-N1: a modifier held down on the desktop, then the focus goes to
/// another window without further input (an application activates itself). When the held input
/// expires the focus and the cursor are read again: it does not count.
#[test]
fn held_input_does_not_count_at_its_expiry_once_the_desktop_lost_the_focus() {
    let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() };
    let mut w = started(&mut desk);
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100), "held back");
    desk.focused = false;
    let reports = looks(&mut w, &mut desk, 10_350, 13_000, |_, _| {});
    assert!(reports.is_empty(), "reported at {reports:?} although another window has the focus");
    // With the focus kept, the same input counts after a second.
    let mut desk = Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() };
    let mut w = started(&mut desk);
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100));
    let reports = looks(&mut w, &mut desk, 10_350, 13_000, |_, _| {});
    assert_eq!(reports.len(), 1, "counted once after a second: {reports:?}");
}

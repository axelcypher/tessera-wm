//! Review of phase 10 (desktop icons), attempt 5: tests of the reviewer
//! (`docs/reviews/phase-10-attempt-5.md`) for the fix of P10v4-N1 in `ee8907f` (held input is
//! dropped when the following input does not count, and re-checked at its expiry).
//!
//! For the run this file was copied as `crates/daemon/src/desktop_icons/review_p10a5.rs` into a
//! copy of the workspace outside the repository, with
//!
//! ```text
//! #[cfg(test)]
//! #[path = "review_p10a5.rs"]
//! mod review_p10a5;
//! ```
//!
//! at the end of `desktop_icons/activity.rs`; `cargo test -p tessera-daemon review_p10a5 --
//! --nocapture`. `ok_*` tests check behaviour the review relies on.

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

fn on_the_desktop() -> Desk {
    Desk { focused: true, under: Some(Under::Desktop), input: 1, ..Desk::default() }
}

fn started(desk: &mut Desk) -> ActivityWatch {
    let mut w = ActivityWatch::new();
    w.start(desk);
    w
}

/// Shift held on the desktop, then the mouse moves over the desktop: counts at once (movement
/// over the desktop is activity, with or without a modifier).
#[test]
fn ok_held_input_counts_with_movement_over_the_desktop() {
    let mut desk = on_the_desktop();
    let mut w = started(&mut desk);
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100), "held back");
    desk.cursor = (5, 5);
    desk.input = 10_200;
    assert!(w.look(&mut desk, 10_350), "movement over the desktop counts");
}

/// Ctrl held on the desktop, then another window takes the focus without input (an application
/// activates itself), then Ctrl is released: the release is input that does not count, it
/// drops what was held back; nothing is reported later either.
#[test]
fn ok_modifier_released_after_the_focus_went_elsewhere_counts_never() {
    let mut desk = on_the_desktop();
    let mut w = started(&mut desk);
    desk.modifier = true;
    desk.input = 10_000;
    assert!(!w.look(&mut desk, 10_100));
    desk.focused = false;
    assert!(!w.look(&mut desk, 10_350), "no input: held, not yet expired");
    desk.modifier = false;
    desk.input = 10_500;
    let mut reports = Vec::new();
    let mut t = 10_600;
    while t < 14_000 {
        if w.look(&mut desk, t) {
            reports.push(t);
        }
        t += LOOK_MS;
    }
    assert!(reports.is_empty(), "reported at {reports:?}");
}

/// Shift held on the desktop while typing capitals for two seconds (input on every look, the
/// modifier stays down): the hold ends after a second and the typing counts then, once.
#[test]
fn ok_typing_with_a_held_modifier_counts_after_a_second() {
    let mut desk = on_the_desktop();
    let mut w = started(&mut desk);
    desk.modifier = true;
    let mut reports = Vec::new();
    let mut t = 10_000;
    while t < 12_000 {
        desk.input = u32::try_from(t).unwrap_or(u32::MAX) - 10;
        if w.look(&mut desk, t) {
            reports.push(t);
        }
        t += LOOK_MS;
    }
    eprintln!("reports while typing with Shift held: {reports:?}");
    assert!(!reports.is_empty(), "typing on the focused desktop with Shift held never counted");
    assert!(reports[0] >= 11_000, "counted before the hold ended: {reports:?}");
}

/// The Win key on the desktop: whether it counts depends on what the look after the key-up
/// sees. If the Start menu already has the focus, it does not; if the look comes between the
/// key-up and the focus change (milliseconds), it does. Printed: the window of time is the
/// look interval against the time Explorer needs to open the menu.
#[test]
fn ok_win_key_counts_only_if_the_desktop_still_has_the_focus_at_the_next_look() {
    for start_menu_first in [true, false] {
        let mut desk = on_the_desktop();
        let mut w = started(&mut desk);
        desk.modifier = true;
        desk.input = 10_000;
        assert!(!w.look(&mut desk, 10_100));
        desk.modifier = false;
        desk.input = 10_150;
        desk.focused = !start_menu_first;
        let counted = w.look(&mut desk, 10_350);
        eprintln!("Start menu has the focus at the look: {start_menu_first}; counted: {counted}");
        assert_eq!(counted, !start_menu_first);
    }
}

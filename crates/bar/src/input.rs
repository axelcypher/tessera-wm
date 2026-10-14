//! Mouse input state of one bar: matching button presses with releases, and turning wheel
//! deltas (including the small deltas of high-resolution wheels and touchpads) into steps.

use crate::widget::Gesture;

/// Matches button releases with the preceding press, so that a click only counts when the
/// button was pressed and released over the same cell (dragging from one cell to another, or
/// releasing a button that was pressed elsewhere, does nothing).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClickTracker {
    pressed: Option<(Gesture, usize, usize)>,
}

impl ClickTracker {
    /// Records a press of `gesture`'s button over `hit` (`(widget, cell)`, `None`: no cell).
    pub fn press(&mut self, gesture: Gesture, hit: Option<(usize, usize)>) {
        self.pressed = hit.map(|(w, c)| (gesture, w, c));
    }

    /// Records a release over `hit`; returns the clicked `(widget, cell)` if the release
    /// completes a click.
    pub fn release(&mut self, gesture: Gesture, hit: Option<(usize, usize)>) -> Option<(usize, usize)> {
        let pressed = self.pressed.take()?;
        let (w, c) = hit?;
        (pressed == (gesture, w, c)).then_some((w, c))
    }

    /// Forgets a pending press (the layout changed under the cursor).
    pub fn reset(&mut self) {
        self.pressed = None;
    }
}

/// Accumulates wheel deltas per widget and yields whole steps of [`WheelAccumulator::NOTCH`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WheelAccumulator {
    widget: Option<usize>,
    accumulated: i32,
}

impl WheelAccumulator {
    /// Wheel delta of one notch (`WHEEL_DELTA`).
    pub const NOTCH: i32 = 120;
    /// Most steps produced by one wheel message (protects against absurd deltas).
    pub const MAX_STEPS: i32 = 10;

    /// Adds `delta` (positive: away from the user) over `widget` and returns the number of
    /// whole steps to perform (positive: scroll up). Moving to another widget or reversing the
    /// direction discards the remainder.
    pub fn add(&mut self, widget: Option<usize>, delta: i32) -> i32 {
        if widget != self.widget || (self.accumulated != 0 && self.accumulated.signum() != delta.signum()) {
            self.accumulated = 0;
        }
        self.widget = widget;
        if widget.is_none() {
            return 0;
        }
        self.accumulated = self.accumulated.saturating_add(delta);
        let steps = self.accumulated / Self::NOTCH;
        self.accumulated -= steps * Self::NOTCH;
        steps.clamp(-Self::MAX_STEPS, Self::MAX_STEPS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_need_press_and_release_on_the_same_cell() {
        let mut t = ClickTracker::default();
        assert_eq!(t.release(Gesture::Left, Some((0, 0))), None, "no press");
        t.press(Gesture::Left, Some((1, 2)));
        assert_eq!(t.release(Gesture::Left, Some((1, 2))), Some((1, 2)));
        assert_eq!(t.release(Gesture::Left, Some((1, 2))), None, "a press counts once");
        t.press(Gesture::Left, Some((1, 2)));
        assert_eq!(t.release(Gesture::Left, Some((1, 3))), None, "dragged to another cell");
        t.press(Gesture::Right, Some((1, 2)));
        assert_eq!(t.release(Gesture::Left, Some((1, 2))), None, "another button");
        t.press(Gesture::Middle, None);
        assert_eq!(t.release(Gesture::Middle, None), None, "pressed outside every cell");
        t.press(Gesture::Left, Some((0, 0)));
        t.reset();
        assert_eq!(t.release(Gesture::Left, Some((0, 0))), None);
    }

    #[test]
    fn wheel_steps() {
        let mut w = WheelAccumulator::default();
        assert_eq!(w.add(Some(0), 120), 1);
        assert_eq!(w.add(Some(0), -240), -2);
        // High-resolution wheel: 40 units per event.
        assert_eq!(w.add(Some(0), 40), 0);
        assert_eq!(w.add(Some(0), 40), 0);
        assert_eq!(w.add(Some(0), 40), 1);
        // A remainder is dropped when the direction reverses.
        assert_eq!(w.add(Some(0), 100), 0);
        assert_eq!(w.add(Some(0), -120), -1);
        // ... or when the cursor moves to another widget.
        assert_eq!(w.add(Some(0), 100), 0);
        assert_eq!(w.add(Some(1), 40), 0);
        assert_eq!(w.add(None, 1_000), 0, "not over a widget");
        assert_eq!(w.add(Some(2), i32::MAX), WheelAccumulator::MAX_STEPS, "clamped");
        assert_eq!(w.add(Some(2), i32::MIN), -WheelAccumulator::MAX_STEPS);
    }
}

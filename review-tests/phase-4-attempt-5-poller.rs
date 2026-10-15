//! Review phase 4, attempt 5 (`docs/reviews/phase-4-attempt-5.md`): the read-back of the
//! brightness poller (P4v4-N1 fix, `crates/bar/src/platform/poller.rs`, `poll`).
//!
//! To run (Windows only, the module is part of `platform`): copy to
//! `crates/bar/src/platform/review_p4v5_poller.rs` and add at the end of `poller.rs`
//! `#[cfg(test)] #[path = "review_p4v5_poller.rs"] mod review_p4v5_poller;`, then
//! `cargo +1.97.0 test -p tessera-bar --lib review_p4v5_poller`. Remove both afterwards.

use std::time::Duration;

use crossbeam_channel::Sender;

use super::{PollerMsg, Probe, Reading, poll};
use crate::sources::{PollJob, PollKind, SourceUpdate};

/// A display where the user keeps turning the wheel: every read-back sees a new level arrive.
struct Wheel {
    level: u8,
    reads: usize,
    /// Levels sent during the read-backs 2, 3, … (one each); the sender is dropped after the last.
    during: Vec<u8>,
    tx: Option<Sender<PollerMsg>>,
}

impl Probe for Wheel {
    fn read(&mut self, interval: Duration) -> Reading {
        self.reads += 1;
        let level = self.level;
        if self.reads >= 2 && !self.during.is_empty() {
            let next = self.during.remove(0);
            if let Some(tx) = &self.tx {
                tx.send(PollerMsg::SetLevel(next)).expect("the poller listens");
            }
            if self.during.is_empty() {
                self.tx = None;
            }
        }
        Reading::new(Some(SourceUpdate::Brightness(Some(level))), interval)
    }

    fn set_level(&mut self, percent: u8) {
        self.level = percent;
    }
}

/// Every read-back is overtaken by a newer level: none of the older readings is shown, the last
/// level is read back once the wheel stops, and no reading is lost for good.
#[test]
fn ok_a_wheel_turned_during_every_read_back() {
    let (tx, rx) = crossbeam_channel::unbounded();
    tx.send(PollerMsg::SetLevel(55)).expect("the poller listens");
    let mut display = Wheel { level: 50, reads: 0, during: vec![60, 65, 70], tx: Some(tx) };
    let mut posted = Vec::new();
    let job = PollJob { kind: PollKind::Brightness, interval: Duration::from_secs(5) };
    poll(&rx, &mut display, job, false, |update| posted.push(update));
    assert_eq!(display.level, 70);
    assert_eq!(posted, vec![SourceUpdate::Brightness(Some(50)), SourceUpdate::Brightness(Some(70))]);
    assert_eq!(display.reads, 5, "first reading, three dropped read-backs, the read-back of 70");
}

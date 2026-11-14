//! Review phase 5, attempt 12: a flapping connection. Runs as a child module of
//! `crates/rgb/src/tests/roccat.rs` (append `#[path = "review_p5a12_flap.rs"] mod review_p5a12_flap;`),
//! because it needs the simulated Roccat mouse.

use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::now_ms;

/// P5v12-N2: a device that opens but fails with every LED report (connected, then "not
/// responding", again and again) resets `since` and `attempts` with each cycle: after seconds of
/// failing, the status says it began a moment ago, with at most one failed attempt, and it shows
/// "Reconnecting" (yellow) instead of the problem (red) for as long as it keeps flapping.
#[test]
fn bug_p5a12_a_flapping_connection_stays_reconnecting() {
    let mut bus = SimBus::default();
    let (mouse, _) = mouse_on(&mut bus, 0x2E27);
    mouse.lock().unwrap().fail_leds = usize::MAX;
    let mut m = hid_manager(bus, "roccat", json!({}));
    let start = Instant::now();
    let (mut failed, mut connected, mut max_attempts) = (0, 0, 0);
    let mut oldest_since = u64::MAX;
    let mut last = None;
    while start.elapsed() < Duration::from_secs(4) {
        m.render(&gradient, 1.0);
        let s = status(&m, "Device");
        match s.state {
            ConnectionState::Failed => {
                failed += 1;
                max_attempts = max_attempts.max(s.activity.attempts);
                if start.elapsed() > Duration::from_secs(3) {
                    oldest_since = oldest_since.min(s.activity.since.unwrap_or(u64::MAX));
                }
                last = Some(s);
            }
            ConnectionState::Connected => connected += 1,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    let last = last.expect("never failed");
    let now = now_ms();
    eprintln!(
        "failed {failed}x, connected {connected}x, max attempts {max_attempts}, oldest since in the last second {} ms ago, last {:?} -> {:?}",
        now.saturating_sub(oldest_since),
        last.activity,
        last.summary(now)
    );
    assert!(max_attempts >= 2, "attempts reset with every short-lived connection: {max_attempts}");
}

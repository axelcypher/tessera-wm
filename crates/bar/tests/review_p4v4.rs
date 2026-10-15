//! Tests of the follow-up review of phase 4, attempt 4 (`docs/reviews/phase-4-attempt-4.md`),
//! adopted from `review-tests/phase-4-attempt-4.rs` (part `bar_part`): when the weather source
//! asks again after a refresh. The part `poller_part` is a unit test of
//! `platform::poller` (`a_level_requested_during_the_read_back_is_not_undone`).
//!
//! Changes against the reviewer's version: `a_refresh_during_a_long_backoff_asks_when_a_refresh_may`
//! (was `a_refresh_during_a_long_backoff_keeps_the_next_retry`, finding P4v4-N3) checks the
//! behaviour by design (V2-N4: after a failure a refresh may request five minutes after it); the
//! sentence in docs/bar.md that promised more was corrected.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use tessera_bar::weather::{FetchPolicy, MIN_REFETCH};

/// V3-N2, verified with the real `FetchPolicy::deferred`: a refresh one minute after a forecast
/// keeps the regular next request (29 min later).
#[test]
fn a_refresh_shortly_after_a_forecast_keeps_the_regular_request() {
    let interval = Duration::from_secs(30 * 60);
    let t0 = Instant::now();
    let mut p = FetchPolicy::default();
    p.succeeded(t0);
    let t = t0 + Duration::from_secs(60);
    assert_eq!(p.deferred(t, interval), Some(Duration::from_secs(29 * 60)));
    // Also with a longer interval and a refresh just before five minutes.
    let t = t0 + MIN_REFETCH - Duration::from_secs(1);
    assert_eq!(p.deferred(t, Duration::from_secs(3600)), Some(Duration::from_secs(3600) - (t - t0)));
}

/// P4v4-N3: during a long backoff (third failure: 8 min) a refresh one minute after the failure
/// makes the next request five minutes after the failure, when a refresh may request (V2-N4),
/// not eight; docs/bar.md says so.
#[test]
fn a_refresh_during_a_long_backoff_asks_when_a_refresh_may() {
    let interval = Duration::from_secs(30 * 60);
    let t0 = Instant::now();
    let mut p = FetchPolicy::default();
    p.succeeded(t0);
    let mut t = t0 + interval;
    let mut after = Duration::ZERO;
    for _ in 0..3 {
        after = p.failed(t, interval).after;
        t += after;
    }
    let failed_at = t - after;
    assert_eq!(after, Duration::from_secs(8 * 60), "third failure: 8 minutes");
    let refresh = failed_at + Duration::from_secs(60);
    assert_eq!(p.deferred(refresh, interval), Some(MIN_REFETCH - Duration::from_secs(60)));
    // During a short backoff (first failure: 2 min) the retry stays where it was.
    let mut p = FetchPolicy::default();
    p.succeeded(t0);
    let failed_at = t0 + interval;
    assert_eq!(p.failed(failed_at, interval).after, Duration::from_secs(2 * 60));
    assert_eq!(p.deferred(failed_at + Duration::from_secs(60), interval), Some(Duration::from_secs(60)));
}

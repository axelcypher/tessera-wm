//! Tests of the review of phase 10, attempt 3 (`docs/reviews/phase-10-attempt-3.md`), settings
//! part: the status line of the *Desktop icons* tab is asked for every two seconds
//! (`ui/desktop_icons.rs`, `STATUS_REFRESH`), and the daemon thread of the worker checks whether
//! Tessera runs only when no job arrived for `PING_INTERVAL` (4 s).
//!
//! The file is a test module of `worker.rs` (it needs the private `run` loop):
//!
//! ```text
//! mkdir crates/settings/src/worker
//! cp review-tests/phase-10-attempt-3-settings.rs crates/settings/src/worker/review_p10a3.rs
//! # at the end of crates/settings/src/worker.rs:
//! #   #[cfg(test)] mod review_p10a3;
//! cargo test -p tessera-settings --lib review_p10a3 -- --nocapture
//! # then remove the line and the copy again
//! ```
//!
//! The jobs sent here do no IPC (`CommunityList` of a file that does not exist). A status check
//! that does take place pings the daemon of the session (`Request::Ping`, read only), as the
//! existing test `backend::ipc::tests::not_running_is_detected_quickly` does. Do not run it on a
//! machine where Tessera runs (it would connect to the pipe of that daemon).
//!
//! `ok_*` tests check behaviour the review relies on and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::*;

/// Runs the daemon thread's loop with `ping` as its interval and sends a job without IPC every
/// `every` (none with `None`) for `during`; returns the number of status checks reported.
fn status_checks(ping: Duration, every: Option<Duration>, during: Duration) -> usize {
    let (jobs, job_rx) = mpsc::channel::<Job>();
    let (tx, events) = mpsc::channel::<Event>();
    let wake: Waker = Arc::new(|| {});
    let thread = std::thread::spawn(move || run(&job_rx, &tx, &wake, Some(ping)));
    let cache = std::env::temp_dir().join(format!("tessera-review-p10a3-no-cache-{}.json", std::process::id()));
    let start = Instant::now();
    while start.elapsed() < during {
        match every {
            Some(every) => {
                jobs.send(Job::CommunityList { cache: cache.clone() }).unwrap();
                std::thread::sleep(every);
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    drop(jobs);
    thread.join().unwrap();
    events.try_iter().filter(|e| matches!(e, Event::Status(_))).count()
}

/// Without jobs the loop checks the status after the ping interval (the first check always
/// reports, the status starts as `Unknown`).
#[test]
fn ok_an_idle_worker_checks_the_status() {
    assert!(status_checks(Duration::from_millis(300), None, Duration::from_millis(1_500)) >= 1);
}

/// P10v3-N3: `recv_timeout(PING_INTERVAL)` starts again with every job, so jobs that come more
/// often than the ping interval stop the status checks. The tab sends one every two seconds
/// (`STATUS_REFRESH`) while it is shown, the interval is four seconds: while the *Desktop icons*
/// tab is shown the settings application does not notice that Tessera stopped (or crashed). The
/// header keeps "running", *Start* stays disabled, the tab keeps asking a daemon that is gone.
/// Scaled here: a ping interval of 400 ms and a job every 200 ms, for three seconds.
#[test]
fn bug_jobs_more_often_than_the_ping_interval_stop_the_status_checks() {
    assert_eq!(PING_INTERVAL, Duration::from_secs(4), "the interval this test scales");
    let checks = status_checks(Duration::from_millis(400), Some(Duration::from_millis(200)), Duration::from_secs(3));
    assert!(checks >= 1, "no status check in 3 s (7 intervals) while a job came every half interval");
}

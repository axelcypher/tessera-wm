//! Reviewer tests, phase 7, attempt 4 (follow-up review of P7v3-N1 and P7v3-N5:
//! `b68402c`). Run as an integration test of `tessera-settings`:
//!
//! ```text
//! copy review-tests/phase-7-attempt-4-settings.rs crates/settings/tests/review_p7a4.rs
//! cargo +1.97.0 test -p tessera-settings --test review_p7a4 -- --nocapture
//! ```
//!
//! `rm_probe_late` (ignored) is driven by `review-tests/phase-7-attempt-4-rm.ps1` with the real
//! Restart Manager against this test process only. Nothing here opens a settings window, talks
//! to Tessera or sends messages to windows of other processes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, missing_docs)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use tessera_common::end_session::{EndSession, RESTART_MAX_CMD_LINE, restart_command_line, restart_line_fits};
use tessera_settings::session_end::{SessionEnd, restart_arguments};

/// The installer agreed (nothing unsaved after frame N-1), the UI thread then finds input it had
/// not reported yet and keeps the window open (`close_requests`: `CancelClose` and the notice).
/// That path does not tell `SessionEnd`: the 10 s grace exit, started at `WM_ENDSESSION`, still
/// runs and only re-reads the reported state. Once the user saves (or discards) within those
/// 10 s, it ends the process although the window refused to close. Nothing is lost (the reported
/// state is clean), but the window disappears without the user closing it.
#[test]
fn obs_grace_exit_after_the_ui_refused() {
    let session = SessionEnd::new(|| {});
    session.set_state(false, false);
    assert!(session.query(EndSession::CloseApp));
    assert!(session.end(EndSession::CloseApp), "WM_ENDSESSION: close, grace exit armed");
    assert!(session.take_close(), "frame N+1: the reported state is clean, the close is sent");
    // Frame N+2, `close_requests`: `ask_before_closing` stores the typed keys, the document is
    // dirty, the close is cancelled; the end of the frame reports it.
    session.set_state(true, false);
    assert!(!session.may_exit_now(), "the grace exit does not fire while something is unsaved");
    // The user follows the notice and saves (a save in progress blocks it, too).
    session.set_state(false, true);
    assert!(!session.may_exit_now());
    session.set_state(false, false);
    assert!(session.may_exit_now(), "after saving, the grace exit (if still pending) ends the process");
}

/// The hidden window's thread and the UI thread race: whatever interleaving, a close is only
/// taken by the UI thread when the reported state at that moment was clean, and every refusal is
/// reported once.
#[test]
fn ok_query_end_and_frames_race_without_a_close_over_unsaved_state() {
    let session = SessionEnd::new(|| {});
    let stop = Arc::new(AtomicBool::new(false));
    let bad = Arc::new(AtomicUsize::new(0));
    // UI thread: reports alternating states, takes closes and checks them.
    let ui = {
        let (session, stop, bad) = (Arc::clone(&session), Arc::clone(&stop), Arc::clone(&bad));
        std::thread::spawn(move || {
            let mut i = 0u64;
            let mut closes = 0u64;
            while !stop.load(Ordering::SeqCst) {
                let unsaved = i.is_multiple_of(3);
                session.set_state(unsaved, false);
                if session.take_close() {
                    closes += 1;
                    // Only this thread writes the state: it is the reported one.
                    if unsaved {
                        bad.fetch_add(1, Ordering::SeqCst);
                    }
                }
                let _ = session.take_refused();
                i += 1;
            }
            closes
        })
    };
    let mut agreed = 0;
    for _ in 0..200_000 {
        if session.query(EndSession::CloseApp) && session.end(EndSession::CloseApp) {
            agreed += 1;
        }
    }
    stop.store(true, Ordering::SeqCst);
    let closes = ui.join().unwrap();
    println!("agreed {agreed}, closes taken {closes}");
    assert_eq!(bad.load(Ordering::SeqCst), 0, "a close was taken while unsaved state was reported");
}

/// P7v3-N5: the restart line of a long `--config` path; the limit counts UTF-16 units with the
/// NUL. A path of exactly the longest allowed length still fits.
#[test]
fn ok_restart_line_limit() {
    let base = restart_command_line(&restart_arguments(Some(std::path::Path::new(r"C:\x.toml"))));
    let fixed = base.encode_utf16().count() - r"C:\x.toml".len();
    let room = RESTART_MAX_CMD_LINE - 1 - fixed;
    let path = format!(r"C:\{}.toml", "y".repeat(room - r"C:\.toml".len()));
    let line = restart_command_line(&restart_arguments(Some(std::path::Path::new(&path))));
    assert_eq!(line.encode_utf16().count(), RESTART_MAX_CMD_LINE - 1, "{line}");
    assert!(restart_line_fits(&line));
    let longer = format!(r"C:\{}.toml", "y".repeat(room - r"C:\.toml".len() + 1));
    let line = restart_command_line(&restart_arguments(Some(std::path::Path::new(&longer))));
    assert!(!restart_line_fits(&line));
}

/// Probe for `review-tests/phase-7-attempt-4-rm.ps1`: the real Restart Manager asks this
/// process (hidden window of `session_end::watch`). Nothing is unsaved when it asks; when the
/// close is taken, the probe acts like the UI thread that found unreported input and refused
/// (`close_requests`). `REVIEW_RM_MODE=late`: stays unsaved; `late-save`: the user saves 3 s
/// later. Writes markers into `REVIEW_RM_DIR`. Ignored in normal runs.
#[cfg(windows)]
#[test]
#[ignore = "driven by review-tests/phase-7-attempt-4-rm.ps1"]
fn rm_probe_late() {
    let Ok(dir) = std::env::var("REVIEW_RM_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    let mode = std::env::var("REVIEW_RM_MODE").unwrap_or_default();
    let _held = std::fs::File::create(dir.join("held.bin")).unwrap();
    let session = SessionEnd::new(|| {});
    session.set_state(false, false);
    tessera_settings::session_end::watch(&session);
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(dir.join("ready"), std::process::id().to_string()).unwrap();
    let start = std::time::Instant::now();
    let mut save_at = None;
    while start.elapsed() < Duration::from_secs(90) {
        if session.take_close() {
            // The UI thread refuses: the document is dirty by now.
            session.set_state(true, false);
            std::fs::write(dir.join("ui-refused"), format!("{:?}", start.elapsed())).unwrap();
            if mode == "late-save" {
                save_at = Some(start.elapsed() + Duration::from_secs(3));
            }
        }
        if save_at.is_some_and(|at| start.elapsed() >= at) {
            save_at = None;
            session.set_state(false, false);
            std::fs::write(dir.join("saved"), format!("{:?}", start.elapsed())).unwrap();
        }
        if session.take_refused() {
            std::fs::write(dir.join("refused"), format!("{:?}", start.elapsed())).unwrap();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::write(dir.join("timeout"), "").unwrap();
}

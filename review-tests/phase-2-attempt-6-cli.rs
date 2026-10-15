//! Review phase 2, attempt 6 (`docs/reviews/phase-2-attempt-6.md`): the messages that name the
//! IPC namespace (P2v5-N1 fix).
//!
//! To run: copy to `crates/cli/tests/review_p2v6.rs`, then
//! `cargo +1.97.0 test -p tessera-cli --test review_p2v6`. Remove it afterwards.
//!
//! The failed `tesserac start` in a namespace cannot be run in a test without starting
//! `tessera.exe` (the reviewer may not start Tessera programs), so its text is checked in the
//! source. `bug_` tests fail while the finding is open.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

/// P2v6-N1: the message of a failed `tesserac start` in a namespace has a run of spaces in the
/// middle of a sentence ("(only              one runs per user)"): a string literal that was
/// wrapped without a `\` continuation.
#[test]
fn bug_the_start_message_has_no_run_of_spaces() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs")).unwrap();
    let line = source
        .lines()
        .find(|l| l.contains("one started without the variable may be running already"))
        .expect("the message of a failed start in a namespace");
    let text = line.trim();
    assert!(!text.contains("  "), "a run of spaces inside the message: {text}");
}

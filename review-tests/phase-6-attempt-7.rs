//! Reviewer tests, phase 6, attempt 7 (follow-up review of P6v6-N1 and P6v6-N2:
//! `0a1d506`, `79b109a`). Run as an integration test of `tessera-settings`:
//!
//! ```text
//! copy review-tests/phase-6-attempt-7.rs crates/settings/tests/review_p6a7.rs
//! cargo +1.97.0 test -p tessera-settings --test review_p6a7 -- --nocapture
//! ```
//!
//! Only reads the Task Scheduler (root folder, as the product does); writes nothing.
//!
//! The registry stress test of P6v6-N1 is not a file: the unit test binary of `tessera-common` is
//! run in a loop (`tessera_common-*.exe autostart::tests::registry`), twice in parallel, see the
//! report.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, missing_docs)]

use tessera_common::autostart::{MemoryRunKey, ScheduledTask, TaskSearch, Target, find_elevated_task};
use tessera_settings::autostart::Autostart;

fn target() -> Target {
    Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    }
}

/// The search against the real Task Scheduler of this machine (not elevated): no task starts
/// Tessera elevated, and every task of the root folder is readable here, so there is no note.
#[test]
fn ok_real_task_search_on_this_machine() {
    let started = std::time::Instant::now();
    let search = find_elevated_task().expect("the Task Scheduler answers");
    println!("{search:?} in {:?}", started.elapsed());
    if cfg!(windows) {
        assert_eq!(search.elevated, None, "no Tessera task on the reviewer's machine");
        assert!(search.unreadable.is_empty(), "all root tasks are readable here: {:?}", search.unreadable);
        assert!(search.unknown().is_empty());
    }
}

/// The switch: unreadable tasks only matter without a readable elevated one; the elevated task
/// takes precedence, and an empty search clears both.
#[test]
fn ok_task_texts_follow_the_search() {
    let mut a = Autostart::new(Box::new(MemoryRunKey::default()), target());
    a.set_task_search(&TaskSearch { elevated: None, unreadable: vec![r"\A".into(), "number 3 of the root folder".into()] });
    let text = a.task_text().unwrap_or_default();
    assert!(text.contains(r"\A, number 3 of the root folder"), "{text}");
    let task = ScheduledTask { path: r"\Tessera".into(), ..ScheduledTask::default() };
    a.set_task_search(&TaskSearch { elevated: Some(task), unreadable: vec![r"\A".into()] });
    let text = a.task_text().unwrap_or_default();
    assert!(text.starts_with(r"The scheduled task \Tessera starts Tessera elevated"), "{text}");
    assert!(!text.contains(r"\A"), "{text}");
    a.set_task_search(&TaskSearch::default());
    assert_eq!(a.task_text(), None);
}

/// Observation (code quality): the old setter `set_elevated_task`, now only used by tests,
/// leaves the list of unreadable tasks as it was, so `set_elevated_task(None)` does not clear
/// the note. No product path calls it.
#[test]
fn obs_set_elevated_task_keeps_the_unreadable_tasks() {
    let mut a = Autostart::new(Box::new(MemoryRunKey::default()), target());
    a.set_task_search(&TaskSearch { elevated: None, unreadable: vec![r"\A".into()] });
    a.set_elevated_task(None);
    assert!(a.task_text().is_some(), "the note about unreadable tasks stays");
}

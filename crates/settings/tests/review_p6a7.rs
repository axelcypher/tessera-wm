//! Tests of the follow-up review of phase 6, attempt 7 (`docs/reviews/phase-6-attempt-7.md`),
//! adopted from `review-tests/phase-6-attempt-7.rs`: the switch's note about the elevated
//! scheduled task. Only reads the Task Scheduler (root folder, as the product does); writes
//! nothing.
//!
//! Changes against the reviewer's version:
//! * `real_task_search_answers` (was `ok_real_task_search_on_this_machine`) no longer expects
//!   the reviewer's machine (no Tessera task, every task readable); it checks that the search
//!   answers and that its result is consistent.
//! * `an_empty_search_clears_the_note` (was `obs_set_elevated_task_keeps_the_unreadable_tasks`,
//!   finding P6v7-N1): the old setter `set_elevated_task`, which left the unreadable tasks as
//!   they were, is gone; the search result replaces both.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, missing_docs)]

use tessera_common::autostart::{MemoryRunKey, ScheduledTask, Target, TaskSearch, find_elevated_task};
use tessera_settings::autostart::Autostart;

fn target() -> Target {
    Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    }
}

/// The search against the real Task Scheduler of this machine (not elevated) answers; an
/// elevated task found hides the unreadable ones, and the note follows the result.
#[test]
fn real_task_search_answers() {
    let started = std::time::Instant::now();
    let search = find_elevated_task().expect("the Task Scheduler answers");
    println!("{search:?} in {:?}", started.elapsed());
    if !cfg!(windows) {
        assert_eq!(search, TaskSearch::default(), "no tasks off Windows");
    }
    if search.elevated.is_some() {
        assert!(search.unknown().is_empty());
    } else {
        assert_eq!(search.unknown(), &search.unreadable[..]);
    }
    let mut a = Autostart::new(Box::new(MemoryRunKey::default()), target());
    a.set_task_search(&search);
    assert_eq!(a.task_text().is_some(), search.elevated.is_some() || !search.unreadable.is_empty());
}

/// The switch: unreadable tasks only matter without a readable elevated one; the elevated task
/// takes precedence, and an empty search clears both.
#[test]
fn task_texts_follow_the_search() {
    let mut a = Autostart::new(Box::new(MemoryRunKey::default()), target());
    a.set_task_search(&TaskSearch {
        elevated: None,
        unreadable: vec![r"\A".into(), "number 3 of the root folder".into()],
    });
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

/// P6v7-N1: a search that finds nothing clears the note about unreadable tasks as well.
#[test]
fn an_empty_search_clears_the_note() {
    let mut a = Autostart::new(Box::new(MemoryRunKey::default()), target());
    a.set_task_search(&TaskSearch { elevated: None, unreadable: vec![r"\A".into()] });
    assert!(a.task_text().is_some());
    a.set_task_search(&TaskSearch::default());
    assert_eq!(a.task_text(), None, "the note about unreadable tasks is gone");
    assert_eq!(a.elevated_task(), None);
}

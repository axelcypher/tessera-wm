//! Adopted from the review of phase 4, attempt 5 (`docs/reviews/phase-4-attempt-5.md`,
//! `review-tests/phase-4-attempt-5-config.rs`): the check of floating bars per monitor
//! (P4v4-N2 fix, `crates/config/src/validate.rs`, `floating_bar`).
//!
//! `ok_` tests confirm the fix; `obs_` tests document behaviour the report describes (they fail
//! once it changes). The reviewer's `obs_an_earlier_override_is_checked_after_a_later_one`
//! (P4v5-N1) checks the fixed order now.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use tessera_config::Severity;

fn warnings(text: &str) -> Vec<String> {
    let cfg = tessera_config::parse_str(text, "test").unwrap();
    tessera_config::validate(&cfg)
        .into_iter()
        .filter(|d| d.severity == Severity::Warning)
        .map(|d| d.to_string())
        .collect()
}

const TWO: &str = "[[monitors]]\nwork_area_offset = { top = 40 }\n[[monitors]]\nwork_area_offset = { top = 0 }\n";

/// The case of P4v4-N2 and its neighbours: a bar only on the monitor with the space is fine; a
/// bar only on the other one warns; the global offset adds to the entry's.
#[test]
fn ok_per_monitor_cases() {
    let bar = "[bar]\nreserve_space = false\nheight = 32\n";
    assert_eq!(warnings(&format!("{TWO}{bar}")).len(), 1);
    assert!(warnings(&format!("{TWO}{bar}monitors = [0]\n")).is_empty());
    let w = warnings(&format!("{TWO}{bar}monitors = [1]\n"));
    assert!(w.len() == 1 && w[0].contains("monitor 1"), "{w:?}");
    let global = "[general]\nglobal_work_area_offset = { top = 32 }\n";
    assert!(warnings(&format!("{global}{TWO}{bar}")).is_empty(), "32 global + 0 on monitor 1 covers 32");
}

/// An override that moves the bar to the bottom on monitor 1 is checked against entry 1 only;
/// one by alias as well.
#[test]
fn ok_overrides_by_index_and_alias() {
    let text = "[[monitors]]\nname = \"left\"\nwork_area_offset = { top = 40, bottom = 40 }\n\
                [[monitors]]\nname = \"right\"\nwork_area_offset = { top = 40 }\n\
                [bar]\nreserve_space = false\nheight = 32\n";
    assert!(warnings(text).is_empty());
    let w = warnings(&format!("{text}[[bar.overrides]]\nmonitors = [0]\nposition = \"bottom\"\n"));
    assert!(w.is_empty(), "monitor 0 has 40 px at the bottom: {w:?}");
    let w = warnings(&format!("{text}[[bar.overrides]]\nmonitors = [\"right\"]\nposition = \"bottom\"\n"));
    assert!(w.len() == 1 && w[0].contains("bar.overrides[0]") && w[0].contains("monitor 1"), "{w:?}");
}

/// Monitors without an entry are only looked at when an index names one; with one entry and a
/// bar on "all", a second (unconfigured) monitor is not warned about. Documented in the doc
/// comment of `floating_bar` (not in configuration.md).
#[test]
fn obs_a_monitor_without_an_entry_is_assumed_away() {
    let text = "[[monitors]]\nwork_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n";
    assert!(warnings(text).is_empty());
    let w = warnings(&format!("{text}monitors = [0, 1]\n"));
    assert!(w.len() == 1 && w[0].contains("without a [[monitors]] entry"), "{w:?}");
}

/// P4v5-N1: later overrides win at run time (`BarOverride` doc: "later entries win"). An earlier
/// override for "primary" that makes the bar taller is overridden on every monitor by a later one
/// for "all"; the check no longer applies the earlier one on top of the later one.
#[test]
fn ok_an_earlier_override_is_checked_before_a_later_one() {
    let text = "[general]\nglobal_work_area_offset = { top = 30 }\n\
                [bar]\nreserve_space = false\nheight = 40\n\
                [[bar.overrides]]\nmonitors = \"primary\"\nheight = 40\n\
                [[bar.overrides]]\nmonitors = \"all\"\nheight = 20\n";
    let w = warnings(text);
    assert!(
        !w.iter().any(|w| w.contains("bar.overrides[0]")),
        "overrides[1] sets 20 px on every monitor after overrides[0]: {w:?}"
    );
    // A later override that leaves the height alone keeps the earlier one's 40 px: still warned.
    let text = "[general]\nglobal_work_area_offset = { top = 30 }\n\
                [bar]\nreserve_space = false\nheight = 20\n\
                [[bar.overrides]]\nmonitors = \"primary\"\nheight = 40\n\
                [[bar.overrides]]\nmonitors = \"all\"\nposition = \"top\"\n";
    let w = warnings(text);
    assert!(w.iter().any(|w| w.contains("bar.overrides[0]")), "40 px on the primary monitor, 30 px offset: {w:?}");
}

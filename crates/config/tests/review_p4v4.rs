//! Tests of the follow-up review of phase 4, attempt 4 (`docs/reviews/phase-4-attempt-4.md`),
//! adopted from `review-tests/phase-4-attempt-4.rs` (part `config_part`): the check of floating
//! bars and the position of migrated komorebi-bar bars.
//!
//! Changes against the reviewer's version:
//! * `one_monitor_with_an_offset_hides_the_others` (finding P4v4-N2) passes: the check looks at
//!   every monitor; more cases per monitor were added.
//! * `floating_bottom_bar_starting_at_a_common_height_is_a_documented_limit` (was
//!   `floating_bottom_bar_starting_at_a_common_height_stays_at_the_bottom`, finding P4v4-N4,
//!   migration): such a bar cannot be told from one at the top of a monitor below another one
//!   (a 30 px bar at y = 1080 must stay a top bar). It stays a top bar, and the report says how
//!   to change that; docs/migration.md names the limit.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use tessera_config::bar::BarPosition;
use tessera_config::migrate::{MigrationInput, MigrationReport, migrate};
use tessera_config::{Config, Severity};

fn warnings(text: &str) -> Vec<String> {
    let cfg = tessera_config::parse_str(text, "test").unwrap();
    tessera_config::validate(&cfg)
        .into_iter()
        .filter(|d| d.severity == Severity::Warning)
        .map(|d| d.to_string())
        .collect()
}

fn komorebi_bar(json: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { bar_json: Some(json.to_owned()), ..MigrationInput::default() })
}

/// V3-N3, verified: overrides and unscaled offsets are checked.
#[test]
fn unscaled_offsets_and_overrides_are_checked() {
    let base = "[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n";
    assert!(warnings(base).is_empty());
    let w = warnings(&format!("{base}[[bar.overrides]]\nmonitors = [1]\nposition = \"bottom\"\n"));
    assert!(w.iter().any(|w| w.contains("bar.overrides[0]")), "{w:?}");
    let w = warnings(
        "[layout]\nscale_with_dpi = false\n[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n",
    );
    assert!(w.iter().any(|w| w.contains("physical pixels")), "{w:?}");
}

/// P4v4-N2: one monitor with enough space no longer hides the warning for the others. Here the
/// bar floats on both monitors; only the first keeps 40 px free, the second 0 px.
#[test]
fn one_monitor_with_an_offset_hides_the_others() {
    let text = "[[monitors]]\nwork_area_offset = { top = 40 }\n[[monitors]]\nwork_area_offset = { top = 0 }\n\
                [bar]\nreserve_space = false\nheight = 32\n";
    let w = warnings(text);
    assert_eq!(w.len(), 1, "the bar covers the top 32 px of the tiled windows on the second monitor: {w:?}");
    assert!(w[0].contains("on monitor 1 ([[monitors]] entry 1)") && w[0].contains("offset is 0 px"), "{w:?}");
}

/// P4v4-N2: what decides per monitor: the bar's own monitors, overrides by index against the
/// entry with that index, and a selection that needs the hardware ("primary") only when no
/// monitor it might select has the space.
#[test]
fn the_bar_is_checked_on_each_monitor() {
    let two = "[[monitors]]\nwork_area_offset = { top = 40 }\n[[monitors]]\nwork_area_offset = { bottom = 40 }\n";
    let bar = "[bar]\nreserve_space = false\nheight = 32\n";
    // The bar only on monitor 0: fine.
    assert!(warnings(&format!("{two}{bar}monitors = [0]\n")).is_empty());
    // An override puts it at the bottom of monitor 1, where there is space: fine.
    let moved = format!("{two}{bar}[[bar.overrides]]\nmonitors = [1]\nposition = \"bottom\"\n");
    assert!(warnings(&moved).is_empty(), "{:?}", warnings(&moved));
    // The same override for monitor 0 leaves monitor 1 without space at the top, and puts the
    // bar where monitor 0 has none at the bottom.
    let w = warnings(&format!("{two}{bar}[[bar.overrides]]\nmonitors = [0]\nposition = \"bottom\"\n"));
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w.iter().any(|w| w.contains("bar.reserve_space") && w.contains("on monitor 1")), "{w:?}");
    assert!(w.iter().any(|w| w.contains("bar.overrides[0]") && w.contains("on monitor 0")), "{w:?}");
    // Only on the primary monitor: one of the two has the space, which one is not known.
    assert!(warnings(&format!("{two}{bar}monitors = \"primary\"\n")).is_empty());
    let none = "[[monitors]]\nwork_area_offset = { top = 0 }\n[[monitors]]\nwork_area_offset = { top = 10 }\n";
    let w = warnings(&format!("{none}{bar}monitors = \"primary\"\n"));
    assert_eq!(w.len(), 1, "neither monitor has the space: {w:?}");
    // A name given to an entry selects it.
    let named = "[[monitors]]\nname = \"left\"\nwork_area_offset = { top = 40 }\n[[monitors]]\nname = \"right\"\n";
    assert!(warnings(&format!("{named}{bar}monitors = [\"left\"]\n")).is_empty());
    let w = warnings(&format!("{named}{bar}monitors = [\"right\"]\n"));
    assert_eq!(w.len(), 1, "{w:?}");
    // An index beyond the entries: a monitor with the global offset only.
    let w = warnings(&format!("{two}{bar}monitors = [2]\n"));
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("without a [[monitors]] entry"), "{w:?}");
}

/// V3-N5, verified: the cases of attempt 3 stay at the bottom.
#[test]
fn floating_bottom_bars_of_attempt_3_stay_at_the_bottom() {
    for (y, h) in [(1032, 32), (1052, 24), (1026, 50), (1030, 40), (1370, 50)] {
        let json = format!(r#"{{"position": {{"start": {{"x": 0, "y": {y}}}, "end": {{"x": 1920, "y": {h}}}}}}}"#);
        assert_eq!(komorebi_bar(&json).0.bar.position, BarPosition::Bottom, "y = {y}, height {h}");
    }
    let (cfg, _) = komorebi_bar(r#"{"position": {"start": {"x": 0, "y": 1080}, "end": {"x": 1920, "y": 30}}}"#);
    assert_eq!(cfg.bar.position, BarPosition::Top, "the top edge of a monitor below a 1080p one");
}

/// P4v4-N4 (migration, documented limit): a floating bottom bar whose start happens to be a
/// common monitor height, e.g. a 24 px bar 6 px above the bottom of a 1080p monitor (y = 1050),
/// looks like a bar at the top of a monitor below a 1050 px one. It becomes a top bar, and the
/// report says to set `position = "bottom"` if it floated above the bottom edge.
#[test]
fn floating_bottom_bar_starting_at_a_common_height_is_a_documented_limit() {
    for (y, h) in [(1050, 24), (1024, 40), (1200, 24)] {
        let json = format!(r#"{{"position": {{"start": {{"x": 0, "y": {y}}}, "end": {{"x": 1920, "y": {h}}}}}}}"#);
        let (cfg, report) = komorebi_bar(&json);
        assert_eq!(cfg.bar.position, BarPosition::Top, "y = {y}, height {h}");
        let text = report.to_markdown();
        assert!(text.contains("position = \"bottom\" if it floated above the bottom edge"), "{text}");
    }
}

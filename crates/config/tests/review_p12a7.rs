//! Review phase 12, attempt 7 (`docs/reviews/phase-12-attempt-7.md`, P12v7-N1, test from
//! `review-tests/phase-12-attempt-7-config.rs`): `tesserac check` and the plan agree on
//! `led_count` of a WLED device with a zone (neither looks at it). Public API of
//! `tessera-config` only.

#![allow(clippy::unwrap_used)]

use tessera_config::{Severity, parse_str, validate};

fn diagnostics(text: &str) -> Vec<(Severity, String)> {
    validate(&parse_str(text, "test").unwrap())
        .into_iter()
        .map(|d| (d.severity, format!("{}: {}", d.path, d.message)))
        .collect()
}

/// With a zone, `led_count` is ignored at runtime (any value); the check says "no effect". An
/// out-of-range value is still an error there, although the device works.
#[test]
fn review_led_count_with_a_zone_is_only_a_warning() {
    let base = "[[rgb.devices]]\nname = \"w\"\nbackend = \"wled\"\nhost = \"w.example.internal\"\nzone = \"Zone 1\"\n";
    let d = diagnostics(&format!("{base}led_count = 82\n"));
    assert!(d.iter().all(|(s, _)| *s == Severity::Warning), "{d:?}");
    let d = diagnostics(&format!("{base}led_count = 0\n"));
    let errors: Vec<_> = d.iter().filter(|(s, _)| *s == Severity::Error).collect();
    assert!(errors.is_empty(), "the plan accepts it, the check refuses it: {errors:?}");
}

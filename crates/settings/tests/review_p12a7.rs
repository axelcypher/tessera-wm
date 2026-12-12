//! Review phase 12, attempt 7 (`docs/reviews/phase-12-attempt-7.md`, tests from
//! `review-tests/phase-12-attempt-7-settings.rs`): the search help of the zone field names WLED,
//! and `start_corner` has an entry.

#![allow(clippy::unwrap_used)]

use tessera_settings::choices::{Known, Source, choices};
use tessera_settings::keypath::KeyPath;
use tessera_settings::strings::SETTINGS;
use toml::Table;

#[test]
fn review_search_help_knows_wled_zones_and_the_start_corner() {
    let entry = |key: &str| SETTINGS.iter().find(|(k, _, _)| *k == key).map(|(_, label, help)| (*label, *help));
    let (_, zone) = entry("rgb.devices[].zone").unwrap();
    assert!(zone.contains("WLED") && zone.contains("segment"), "{zone}");
    let (label, corner) = entry("rgb.devices[].start_corner").unwrap();
    assert_eq!(label, "Start corner");
    assert!(corner.contains("Ring") || corner.contains("ring"), "{corner}");
}

/// The WLED hint names segments and the whole strip; OpenRGB and Fusion 2 keep their own.
#[test]
fn review_zone_hints_per_backend() {
    let note = |backend: &str| {
        let text = format!("[[rgb.devices]]\nname = \"d\"\nbackend = \"{backend}\"\nhost = \"d.example.internal\"\n");
        let config: Table = toml::from_str(&text).unwrap();
        choices(Source::RgbZone, &KeyPath::parse("rgb.devices[0].zone"), &Known::config(&config))
            .note
            .unwrap_or_default()
    };
    let wled = note("wled");
    assert!(wled.contains("segment") && wled.contains("whole strip") && !wled.contains("OpenRGB"), "{wled}");
    assert!(note("openrgb").contains("OpenRGB"));
}

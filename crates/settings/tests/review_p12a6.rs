//! Review phase 12, attempt 6 (`docs/reviews/phase-12-attempt-6.md`, P12v6-N2, test from
//! `review-tests/phase-12-attempt-6-settings.rs`): the zone field of a WLED device does not
//! explain itself in OpenRGB's words.

#![allow(clippy::unwrap_used)]

use tessera_settings::choices::{Known, Source, choices};
use tessera_settings::keypath::KeyPath;
use toml::Table;

#[test]
fn review_wled_zone_hint_does_not_talk_about_openrgb() {
    let config: Table = toml::from_str(
        "[[rgb.devices]]\nname = \"Wall\"\nbackend = \"wled\"\nhost = \"wall.example.internal\"\nzone = \"Zone 1\"\n",
    )
    .unwrap();
    let c = choices(Source::RgbZone, &KeyPath::parse("rgb.devices[0].zone"), &Known::config(&config));
    let note = c.note.unwrap_or_default();
    assert!(!note.contains("OpenRGB"), "the zone hint of a WLED device: {note}");
}

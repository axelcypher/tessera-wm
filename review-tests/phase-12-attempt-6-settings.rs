//! Review phase 12, attempt 6 (WLED zones), settings part: the zone field of a WLED device must
//! not explain itself in OpenRGB's words.
//!
//! To run: copy to `crates/settings/tests/review_p12a6.rs`.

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

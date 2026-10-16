//! Review phase 12, attempt 5 (`docs/reviews/phase-12-attempt-5.md`): the warning for devices of
//! the earlier device layout ("Name #k" with a plain `match`) leaves zone splits alone
//! (P12v4-N1, `eca2219`), and still finds the devices it is meant for. Public API of
//! `tessera-config` only. Run as `crates/config/tests/review_p12a5.rs`:
//!
//! ```text
//! cargo +1.97.0 test -p tessera-config --test review_p12a5 -- --nocapture
//! ```

#![allow(clippy::unwrap_used, clippy::print_stdout)]

use tessera_config::{Severity, parse_str, validate};

fn device(name: &str, matcher: &str, zone: Option<&str>) -> String {
    let mut s = format!("[[rgb.devices]]\nname = {name:?}\nbackend = \"openrgb\"\nmatch = {matcher:?}\n");
    if let Some(z) = zone {
        s.push_str(&format!("zone = {z:?}\n"));
    }
    s
}

/// The warnings about copy numbers, by device path.
fn copy_warnings(text: &str) -> Vec<String> {
    let cfg = parse_str(text, "test").unwrap();
    validate(&cfg)
        .into_iter()
        .filter(|d| d.severity == Severity::Warning && d.message.contains("listed as"))
        .map(|d| format!("{}: {}", d.path, d.message))
        .collect()
}

/// A zone split of three parts, a mixed file (one zone device, one device of the earlier layout
/// for a second stick), a blank and a whitespace zone, and the owner's case.
#[test]
fn ok_p12a5_zone_splits_are_left_alone_and_old_devices_still_warned() {
    // Three zones of one controller, written by hand: no warning.
    let split = [
        device("Desk Strip #1", "Desk Strip", Some("Left")),
        device("Desk Strip #2", "Desk Strip", Some("Middle")),
        device("Desk Strip #3", "Desk Strip", Some("Right")),
    ]
    .concat();
    assert!(copy_warnings(&split).is_empty(), "{:?}", copy_warnings(&split));

    // A zone device next to a device of the earlier layout: only the latter is warned about.
    let mixed = [
        device("Desk Strip #2", "Desk Strip", Some("Right")),
        device("G.Skill Trident Z Neo #2", "G.Skill Trident Z Neo", None),
    ]
    .concat();
    let w = copy_warnings(&mixed);
    println!("{w:?}");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("rgb.devices[1]") && w[0].contains("G.Skill Trident Z Neo #2"), "{w:?}");

    // An empty or blank zone is no zone: still warned.
    for zone in ["", "   "] {
        let t = device("G.Skill Trident Z Neo #2", "G.Skill Trident Z Neo", Some(zone));
        assert_eq!(copy_warnings(&t).len(), 1, "zone {zone:?}: {:?}", copy_warnings(&t));
    }

    // The owner's PC: the earlier layout's device for the second stick is still found.
    let owner = device("G.Skill Trident Z Neo #2", "G.Skill Trident Z Neo", None);
    let w = copy_warnings(&owner);
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("match = \"G.Skill Trident Z Neo #2\""), "{w:?}");
}

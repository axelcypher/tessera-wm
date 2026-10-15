//! Review phase 12, attempt 2 (`docs/reviews/phase-12-attempt-2.md`), part B: the aspect ratio
//! of effects with devices placed on the desktop (P12-N4, `tessera_fx::rgb_frame`, reviewed
//! commit `6981f5c`).
//!
//! How to run: copy this file temporarily to `crates/fx/tests/review_p12a2.rs` and run
//! `cargo test -p tessera-fx --test review_p12a2`. Pure functions only (no GPU, no pipe).

#![allow(clippy::unwrap_used)]

use tessera_config::RgbConfig;
use tessera_config::desktop_space::DesktopRect;
use tessera_fx::rgb_frame::{Shows, canvas_frame, effect_aspect, effect_view};

fn config(json: serde_json::Value) -> RgbConfig {
    serde_json::from_value(json).unwrap()
}

/// Extreme areas: a tall stack (two portrait monitors above each other and a device below) and
/// a device placed far right of one monitor (positions may reach 100000 px). `aspect` stays
/// within 0.1..=10 as documented (`effects.md`); `canvas_size` (the effect view) keeps the real
/// size of the area, so a shader that computes the ratio from `canvas_size` gets the real one.
#[test]
fn ok_extreme_areas_are_clamped_as_documented() {
    let tall_monitors = [DesktopRect::new(0.0, 0.0, 1080.0, 1920.0), DesktopRect::new(0.0, 1920.0, 1080.0, 1920.0)];
    let below = config(serde_json::json!({ "enabled": true, "devices": [
        { "name": "Pedal", "backend": "wled", "host": "h", "position": [400.0, 30000.0], "size": [200.0, 100.0] }
    ] }));
    let frame = canvas_frame(&below, &tall_monitors, Some(tall_monitors[0]), Shows::Effect).unwrap();
    assert_eq!(frame.area, DesktopRect::new(0.0, 0.0, 1080.0, 30100.0));
    assert!((effect_aspect(Some(&frame)) - 0.1).abs() < 1e-6, "{}", effect_aspect(Some(&frame)));
    let view = effect_view(Some(&frame)).unwrap();
    assert_eq!(view.canvas, [1080.0, 30100.0]);

    let one = [DesktopRect::new(0.0, 0.0, 1920.0, 1080.0)];
    let far = config(serde_json::json!({ "enabled": true, "devices": [
        { "name": "Far", "backend": "wled", "host": "h", "position": [99000.0, 0.0], "size": [1000.0, 50.0] }
    ] }));
    let frame = canvas_frame(&far, &one, Some(one[0]), Shows::Effect).unwrap();
    assert_eq!(effect_aspect(Some(&frame)), 10.0);
    let ratio = effect_view(Some(&frame)).map(|v| v.canvas[0] / v.canvas[1]).unwrap();
    println!("area {:?}: aspect 10, canvas_size ratio {ratio:.1}", frame.area);
    assert!(ratio > 90.0);
}

/// Only the effect gets the area's aspect ratio: wallpapers spanning the monitors and the
/// picture of one monitor have frames as well, but `render.rs` passes the frame to
/// `effect_aspect` only on the effect path; for a disabled desktop device nothing changes (2:1).
#[test]
fn ok_disabled_desktop_devices_leave_the_effect_at_two_to_one() {
    let one = [DesktopRect::new(0.0, 0.0, 1920.0, 1080.0)];
    let off = config(serde_json::json!({ "enabled": true, "devices": [
        { "name": "Off", "backend": "wled", "host": "h", "enabled": false, "position": [0.0, 2000.0], "size": [10.0, 10.0] },
        { "name": "Old", "backend": "wled", "host": "h2" }
    ] }));
    let frame = canvas_frame(&off, &one, Some(one[0]), Shows::Effect);
    assert_eq!(frame, None);
    assert_eq!(effect_aspect(frame.as_ref()), 2.0);
    assert_eq!(effect_view(frame.as_ref()), None);
}

//! Review phase 12, attempt 6 (`docs/reviews/phase-12-attempt-6.md`, tests from
//! `review-tests/phase-12-attempt-6-config.rs`): ring positions stay as they were without
//! `start_corner`, every corner keeps the LEDs on the edge (also with `reverse`, flips and other
//! aspect ratios), the pegboard example of `docs/rgb.md` behaves as described, and the checks of
//! `tesserac check`. Public API of `tessera-config` only.

#![allow(clippy::unwrap_used)]

use tessera_config::fx::{Corner, RgbDevice};
use tessera_config::rgb_layout::{AutoGeometry, Placement, positions};
use tessera_config::{Severity, parse_str, validate};

fn device(extra: serde_json::Value) -> RgbDevice {
    let mut d = serde_json::json!({ "name": "d", "backend": "wled", "layout": "ring",
                                    "x": 0.1, "y": 0.2, "width": 0.5, "height": 0.3 });
    for (k, v) in extra.as_object().unwrap() {
        d[k] = v.clone();
    }
    serde_json::from_value(d).unwrap()
}

/// The ring of the code before `start_corner` (`6241ff8`), for the bitwise comparison.
fn old_ring(x: f32, y: f32, w: f32, h: f32, n: usize, aspect: f32) -> Vec<[f32; 2]> {
    let top = w * aspect;
    let side = h;
    let perimeter = 2.0 * (top + side);
    (0..n)
        .map(|i| {
            let d = (i as f32 + 0.5) / n as f32 * perimeter;
            if d < top {
                [x + d / aspect, y]
            } else if d < top + side {
                [x + w, y + (d - top)]
            } else if d < 2.0 * top + side {
                [x + w - (d - top - side) / aspect, y + h]
            } else {
                [x, y + h - (d - 2.0 * top - side)]
            }
        })
        .collect()
}

#[test]
fn review_ring_without_start_corner_is_unchanged_bit_for_bit() {
    for (n, aspect) in [(1, 1.0), (7, 1.0), (50, 16.0 / 9.0), (164, 21.0 / 9.0), (3, 0.5)] {
        let p = Placement::from_device(&device(serde_json::json!({})));
        assert_eq!(p.start_corner, Corner::TopLeft);
        let now = positions(&p, n, &AutoGeometry::Line, aspect);
        let before = old_ring(0.1, 0.2, 0.5, 0.3, n, aspect);
        assert_eq!(now, before, "n = {n}, aspect = {aspect}");
    }
}

#[test]
fn review_every_corner_keeps_the_leds_on_the_edge() {
    for (n, aspect) in [(8, 1.0), (50, 16.0 / 9.0), (82, 760.0 / 560.0), (13, 2.3)] {
        for reverse in [false, true] {
            for (flip_x, flip_y) in [(false, false), (true, false), (false, true)] {
                let base = |corner: &str| {
                    let p = Placement::from_device(&device(serde_json::json!({
                        "start_corner": corner, "reverse": reverse, "flip_x": flip_x, "flip_y": flip_y
                    })));
                    let mut all = positions(&p, n, &AutoGeometry::Line, aspect);
                    all.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
                    all
                };
                // Every LED stays on the edge of the rectangle, for every corner, also reversed
                // and mirrored.
                for corner in ["top-left", "top-right", "bottom-right", "bottom-left"] {
                    let pts = base(corner);
                    assert_eq!(pts.len(), n);
                    for p in &pts {
                        assert!(p[0] >= 0.1 - 1e-5 && p[0] <= 0.6 + 1e-5 && p[1] >= 0.2 - 1e-5 && p[1] <= 0.5 + 1e-5);
                        let on_edge = (p[0] - 0.1).abs() < 1e-5
                            || (p[0] - 0.6).abs() < 1e-5
                            || (p[1] - 0.2).abs() < 1e-5
                            || (p[1] - 0.5).abs() < 1e-5;
                        assert!(on_edge, "{corner} {p:?} not on the edge");
                    }
                }
            }
        }
    }
}

/// The pegboard example: the lower panel starts at its top-right corner and runs down the
/// right edge; the upper one starts at its bottom-right corner and runs left along the bottom.
#[test]
fn review_pegboard_example_runs_as_described() {
    let unit = |corner: &str| {
        let d: RgbDevice = serde_json::from_value(serde_json::json!({
            "name": "p", "backend": "wled", "layout": "ring", "start_corner": corner,
            "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
        }))
        .unwrap();
        positions(&Placement::from_device(&d), 82, &AutoGeometry::Line, 1.0)
    };
    let bottom = unit("top-right");
    assert!((bottom[0][0] - 1.0).abs() < 1e-6 && bottom[0][1] < 0.05, "{:?}", bottom[0]);
    assert!(bottom[1][1] > bottom[0][1], "down the right edge");
    assert!(bottom[81][1] < 1e-6 && bottom[81][0] > 0.95, "ends on the top edge near the corner");
    let top = unit("bottom-right");
    assert!((top[0][1] - 1.0).abs() < 1e-6 && top[0][0] > 0.95, "{:?}", top[0]);
    assert!(top[1][0] < top[0][0], "left along the bottom");
}

#[test]
fn review_checks_of_zones_and_corners() {
    let warn = |text: &str| -> Vec<String> {
        validate(&parse_str(text, "test").unwrap())
            .into_iter()
            .filter(|d| d.severity == Severity::Warning)
            .map(|d| format!("{}: {}", d.path, d.message))
            .collect()
    };
    let base = "[[rgb.devices]]\nname = \"w\"\nbackend = \"wled\"\nhost = \"w.example.internal\"\n";
    // A blank zone is the whole strip: led_count applies, no warning.
    assert!(warn(&format!("{base}zone = \"  \"\nled_count = 30\n")).is_empty());
    // start_corner on a ring: fine; on a circle: warned.
    assert!(warn(&format!("{base}layout = \"ring\"\nstart_corner = \"bottom-left\"\n")).is_empty());
    assert_eq!(warn(&format!("{base}layout = \"circle\"\nstart_corner = \"top-right\"\n")).len(), 1);
    // The default corner written out is no warning on any layout.
    assert!(warn(&format!("{base}start_corner = \"top-left\"\n")).is_empty());
    // Serialized without the default corner.
    let d = device(serde_json::json!({ "start_corner": "top-left" }));
    assert!(!toml::to_string(&d).unwrap().contains("start_corner"));
    let d = device(serde_json::json!({ "start_corner": "bottom-right" }));
    assert!(toml::to_string(&d).unwrap().contains("start_corner = \"bottom-right\""));
}

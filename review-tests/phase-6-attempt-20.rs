//! Review tests of phase 6, attempt 20 (Latinum Glas, line symbols, app symbol T1).
//!
//! Temporarily included in `crates/settings/src/ui/icons.rs` as
//! `#[cfg(test)] #[path = "../../../../review-tests/phase-6-attempt-20.rs"] mod review_p6a20;`.

#![allow(clippy::unwrap_used)]

use super::*;

/// A small deterministic generator (no extra crate).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

/// The parser never panics and never yields non-finite points, whatever the input.
#[test]
fn the_parser_survives_garbage() {
    const ALPHABET: &[u8] = b"MmLlHhVvCcSsQqTtAaZz0123456789.-+eE ,\t\n01XNa\xff";
    let mut rng = Lcg(0x5eed);
    for _ in 0..50_000 {
        let len = (rng.next() % 40) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| ALPHABET[(rng.next() as usize) % ALPHABET.len()]).collect();
        let text = String::from_utf8_lossy(&bytes);
        if let Ok(subpaths) = parse(&text) {
            for p in subpaths.iter().flat_map(|s| &s.points) {
                assert!(p.x.is_finite() && p.y.is_finite(), "{text:?}: {p:?}");
            }
        }
    }
}

/// Edge cases of arcs and numbers.
#[test]
fn arcs_and_numbers_at_the_edges() {
    for d in [
        "M0 0A1e30 1e30 0 1 1 1e-30 0",
        "M0 0A0 0 0 0 0 5 5",
        "M0 0A1 1 0 0 0 0 0",
        "M0 0A-3 -3 45 1 0 6 0",
        "M1e38 1e38L-1e38 -1e38",
        "M0 0A1e38 1e-38 90 1 1 1e38 -1e38",
        "M0 0C1e38 1e38 -1e38 -1e38 1 1",
        "M0,0,1,1,2,2",
        "m.1.2.3.4",
        "M0 0zL1 1",
        "M0 0Z m1 1 2 2",
        "M1 1h.01",
    ] {
        if let Ok(subpaths) = parse(d) {
            for sp in &subpaths {
                assert!(sp.points.len() <= 2_000, "{d}: {} points", sp.points.len());
            }
        }
    }
    for d in ["Mnan 0", "Minf 0", "M1e 2", "M- 1", "M0 0Z5", "M0 0A1 1 0 2 1 3 3", "\u{00e4}"] {
        assert!(parse(d).is_err(), "{d}");
    }
}

/// `paint` with empty, negative and huge rectangles does not panic.
#[test]
fn painting_odd_rects() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for rect in [
                Rect::NOTHING,
                Rect::from_min_size(pos2(5.0, 5.0), vec2(0.0, 10.0)),
                Rect::from_min_size(pos2(5.0, 5.0), vec2(-4.0, -4.0)),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(1e6, 1e6)),
                Rect::EVERYTHING,
            ] {
                for s in Symbol::ALL {
                    paint(ui.painter(), rect, s, Color32::WHITE);
                }
            }
        });
    });
}

/// Every symbol stays inside its rectangle at both sizes (stroke and round ends included).
#[test]
fn symbols_stay_inside_their_square() {
    for size in [SIZE, SIZE_SMALL] {
        for s in Symbol::ALL {
            let half = STROKE * size / VIEW_BOX / 2.0;
            for p in geometry(s).iter().flat_map(|sp| &sp.points) {
                let q = p.to_vec2() * (size / VIEW_BOX);
                assert!(q.x >= -half - 0.01 && q.y >= -half - 0.01, "{s:?}");
                assert!(q.x <= size + half + 0.01 && q.y <= size + half + 0.01, "{s:?}");
            }
        }
    }
}

/// The app symbol draws every size without panicking and with straight alpha.
#[test]
fn the_app_symbol_at_every_size() {
    use tessera_common::symbol::{Look, rgba};
    for size in 0..=130 {
        for look in [Look::Tile, Look::PausedTile, Look::Lines] {
            let px = rgba(size, look);
            assert_eq!(px.len(), size * size * 4);
            assert!(px.chunks_exact(4).all(|p| p[3] != 0 || p[..3] == [0, 0, 0]), "{size} {look:?}");
        }
    }
}

//! Review phase 6, attempt 18 (re-check of P6v17-M1 and P6v17-N1).
//!
//! To run: add `#[cfg(test)] #[path = "../../../../review-tests/phase-6-attempt-18.rs"] mod
//! review_p6a18;` to `crates/settings/src/ui/mod.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eframe::egui;

use crate::ui::kit::{self, Choice};
use crate::ui::test_support::{click, doc, drawn_texts, themed};
use crate::ui::theme;
use crate::ui::widgets::{Ctx, Live, UiState};

type Texts = Vec<(String, egui::Color32, egui::Rect)>;

fn frame_of(
    egui_ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<egui::Event>,
    mut body: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..egui::RawInput::default()
    };
    // Every pass draws (a click may ask egui to discard the first pass of a frame).
    egui_ctx.run(input, |c| {
        egui::CentralPanel::default().show(c, |ui| body(ui));
    })
}

/// P6v17-M1, finer: 2, 3 and 4 tiles, at the scale factors 100 %, 125 %, 150 %, 175 % and 200 %
/// and at available widths in odd steps (0.37 pt) from the narrowest row that fits up to past the
/// widest tiles. The row never wraps when it fits, no tile reaches past the row, and the tiles
/// fill the row up to a few points (they are not shrunk more than the fix needs).
#[test]
fn quick_choice_rows_fit_at_fractional_widths_and_scales() {
    let all = [
        Choice { value: 0, title: "Off", description: "No bar." },
        Choice { value: 1, title: "Top", description: "At the top edge of every monitor with a bar." },
        Choice { value: 2, title: "Bottom", description: "At the bottom edge." },
        Choice { value: 3, title: "Both", description: "One at each edge." },
    ];
    let mut problems = Vec::new();
    for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        let egui_ctx = themed(egui::Theme::Dark);
        egui_ctx.set_pixels_per_point(ppp);
        for n in [2_usize, 3, 4] {
            let choices = &all[..n];
            let gaps = (n as f32 - 1.0) * theme::TILE_GAP;
            let low = n as f32 * theme::CHOICE_WIDTH + gaps;
            let high = n as f32 * theme::CHOICE_MAX_WIDTH + gaps + 10.0;
            let mut w = low;
            while w < high {
                let mut avail = 0.0_f32;
                let mut right = 0.0_f32;
                let mut out = None;
                for _ in 0..2 {
                    out = Some(frame_of(&egui_ctx, egui::vec2(1800.0, 700.0), Vec::new(), |ui| {
                        ui.scope(|ui| {
                            ui.set_max_width(w);
                            avail = ui.available_width();
                            right = ui.max_rect().right();
                            let _ = kit::quick_choice(ui, choices, Some(&1));
                        });
                    }));
                }
                let texts = out.map(|o| drawn_texts(&o)).unwrap_or_default();
                let rects: Vec<egui::Rect> = choices
                    .iter()
                    .filter_map(|c| texts.iter().find(|(t, _, _)| t == c.title).map(|(_, _, r)| *r))
                    .collect();
                if rects.len() != n {
                    problems.push(format!("{ppp} x{n} at {w:.2}: titles missing"));
                } else {
                    let fits = low <= avail;
                    let one_row = rects.iter().all(|r| (r.top() - rects[0].top()).abs() < 0.5);
                    if fits && !one_row {
                        problems.push(format!("{ppp} x{n} at {w:.2} (avail {avail:.2}): wraps"));
                    }
                    // The left edge of the last title plus a tile width minus padding: the tile's
                    // right edge. Estimate it from the first title's left (tile left + padding).
                    let tile_left = rects[0].left() - theme::TILE_PADDING.x;
                    let n_f = n as f32;
                    let shared = (avail - gaps) / n_f;
                    let width = shared.clamp(theme::CHOICE_WIDTH, theme::CHOICE_MAX_WIDTH);
                    let last_left = rects[n - 1].left() - theme::TILE_PADDING.x;
                    let tile_w = (last_left - tile_left - gaps) / (n_f - 1.0);
                    let row_right = last_left + tile_w;
                    if one_row && row_right > right + 0.5 {
                        problems.push(format!("{ppp} x{n} at {w:.2}: row ends at {row_right} past {right}"));
                    }
                    if one_row && width - tile_w > 2.0 {
                        problems.push(format!("{ppp} x{n} at {w:.2}: tiles {tile_w} wide, could be {width}"));
                    }
                }
                w += 0.37;
            }
        }
    }
    assert!(problems.is_empty(), "{} problems: {:#?}", problems.len(), &problems[..problems.len().min(30)]);
}

fn rules_frame(
    egui_ctx: &egui::Context,
    d: &mut crate::document::Document,
    state: &mut UiState,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> Texts {
    let live = Live::default();
    let out = frame_of(egui_ctx, size, events, |ui| {
        let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
        crate::ui::rules_page::page(ui, &mut ctx);
    });
    drawn_texts(&out)
}

fn many_apps(n: usize, variants: usize) -> String {
    let mut text = String::new();
    for i in 0..n {
        text.push_str(&format!("[[rules]]\nname = \"App {i:02}\"\nexe = \"app{i:02}.exe\"\nworkspace = \"{i}\"\n"));
    }
    for v in 0..variants {
        text.push_str(&format!("[[rules.windows]]\nname = \"Variant {v}\"\nclass = \"C{v}\"\naction = \"float\"\n"));
    }
    text
}

fn detail_top(texts: &Texts, name: &str) -> Option<f32> {
    texts.iter().filter(|(t, _, r)| t == name && r.left() > 280.0).map(|(_, _, r)| r.top()).reduce(f32::min)
}

fn list_row(texts: &Texts, name: &str) -> Option<egui::Pos2> {
    texts.iter().find(|(t, _, r)| t == name && r.left() < 280.0).map(|(_, _, r)| r.center())
}

/// P6v17-N1, the other half: once a long app is scrolled down, a newly chosen app (never shown
/// before) starts at its top in every frame, also in the very frame of the click, and two long
/// apps keep their own places independently.
#[test]
fn a_new_app_starts_at_the_top_and_long_apps_keep_their_own_places() {
    let size = egui::vec2(1100.0, 520.0);
    // App 00, App 01 long (8 variants each), App 02 short.
    let mut text = String::new();
    for i in 0..2 {
        text.push_str(&format!("[[rules]]\nname = \"App {i:02}\"\nexe = \"app{i:02}.exe\"\n"));
        for v in 0..8 {
            text.push_str(&format!("[[rules.windows]]\nname = \"V{i}{v}\"\nclass = \"C{v}\"\naction = \"float\"\n"));
        }
    }
    text.push_str("[[rules]]\nname = \"App 02\"\nexe = \"app02.exe\"\n");
    let _ = many_apps;
    let mut d = doc(&text);
    let mut state = UiState::default();
    let egui_ctx = themed(egui::Theme::Dark);
    let mut texts = Vec::new();
    for _ in 0..3 {
        texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
    }
    let mark = "Where they go";
    let pick = |texts: &Texts, name: &str| list_row(texts, name).unwrap_or_else(|| panic!("{name} in the list"));
    let choose = |texts: &mut Texts, d: &mut crate::document::Document, state: &mut UiState, name: &str| {
        let at = pick(texts, name);
        // From the release on (the press frame still shows the app before).
        let mut tops = Vec::new();
        for events in click(at) {
            *texts = rules_frame(&egui_ctx, d, state, size, events);
            tops.push(detail_top(texts, mark));
        }
        for _ in 0..3 {
            *texts = rules_frame(&egui_ctx, d, state, size, Vec::new());
            tops.push(detail_top(texts, mark));
        }
        tops.split_off(1)
    };
    let scroll = |texts: &mut Texts, d: &mut crate::document::Document, state: &mut UiState, dy: f32| {
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -dy),
            modifiers: egui::Modifiers::NONE,
        };
        *texts = rules_frame(&egui_ctx, d, state, size, vec![egui::Event::PointerMoved(egui::pos2(800.0, 400.0)), wheel]);
        for _ in 0..40 {
            *texts = rules_frame(&egui_ctx, d, state, size, Vec::new());
        }
        detail_top(texts, mark).unwrap_or(f32::NEG_INFINITY)
    };
    let _ = choose(&mut texts, &mut d, &mut state, "App 00");
    let top = detail_top(&texts, mark).unwrap_or_else(|| panic!("first block: {texts:?}"));
    let s0 = scroll(&mut texts, &mut d, &mut state, 200.0);
    assert!(s0 < top - 100.0, "App 00 scrolled: {top} -> {s0}");
    // App 01 is new: at its top in every frame from the click on.
    let tops = choose(&mut texts, &mut d, &mut state, "App 01");
    for t in tops.iter().flatten() {
        assert!((t - top).abs() < 1.0, "App 01 starts at the top in every frame: {tops:?} (top {top})");
    }
    let s1 = scroll(&mut texts, &mut d, &mut state, 100.0);
    assert!(s1 < top - 50.0 && (s1 - s0).abs() > 50.0, "App 01 scrolled less: {s1} vs {s0}");
    // The short app, then both long apps again.
    let _ = choose(&mut texts, &mut d, &mut state, "App 02");
    let back0 = choose(&mut texts, &mut d, &mut state, "App 00");
    assert!(back0.iter().flatten().all(|t| (t - s0).abs() < 1.0), "App 00 kept its place {s0}: {back0:?}");
    let back1 = choose(&mut texts, &mut d, &mut state, "App 01");
    assert!(back1.iter().flatten().all(|t| (t - s1).abs() < 1.0), "App 01 kept its place {s1}: {back1:?}");
    assert!(!d.is_dirty(), "drawing and choosing change nothing");
}

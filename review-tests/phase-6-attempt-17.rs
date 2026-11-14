//! Review phase 6, attempt 17 (follow-up, short: device layout page, quick-choice tiles, app
//! rules scrolling on their own). Runs as `crates/settings/src/ui/review_p6a17.rs` (or with
//! `#[cfg(test)] #[path = "../../../../review-tests/phase-6-attempt-17.rs"] mod review_p6a17;` in
//! `ui/mod.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eframe::egui;

use crate::keypath::KeyPath;
use crate::ui::kit::{self, Choice};
use crate::ui::test_support::{click, doc, drawn_texts, themed};
use crate::ui::theme;
use crate::ui::widgets::{Ctx, Live, UiState};

type Texts = Vec<(String, egui::Color32, egui::Rect)>;

/// One frame of `body` in a central panel `size` large with `events`.
fn frame_of(
    egui_ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<egui::Event>,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..egui::RawInput::default()
    };
    let mut body = Some(body);
    egui_ctx.run(input, |c| {
        egui::CentralPanel::default().show(c, |ui| {
            if let Some(b) = body.take() {
                b(ui);
            }
        });
    })
}

/// One frame of the app rules page.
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

/// `n` apps; the last one with `variants` window variants named "Variant 0", ….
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

/// A jump (search, problems list) to the last variant of the last of 40 apps, in a low window:
/// the app is selected, and the variant's name field scrolls into view inside the app's own
/// scroll area (the page no longer is in the generic page scroll area).
#[test]
fn a_jump_scrolls_inside_the_app_scroll_area() {
    let size = egui::vec2(1100.0, 520.0);
    let mut d = doc(&many_apps(40, 8));
    let mut state = UiState { highlight: Some(KeyPath::parse("rules[39].windows[7].name")), ..UiState::default() };
    let egui_ctx = themed(egui::Theme::Dark);
    let mut texts = Vec::new();
    // Enough frames for the scroll animation (1/60 s each).
    for _ in 0..90 {
        texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
    }
    assert!(state.highlight.is_none(), "the jump was taken");
    let Some((_, _, rect)) = texts.iter().find(|(t, _, _)| t == "Variant 7") else {
        panic!("the variant's name is drawn: {texts:?}")
    };
    assert!(rect.top() >= 0.0 && rect.bottom() <= size.y, "in view: {rect:?}");
    assert!(!d.is_dirty(), "drawing changes nothing");
}

/// Neither the list nor the app reaches below the window, also in the lowest window the
/// application allows (760 × 480, minus the sidebar and the title bar).
#[test]
fn the_split_stays_inside_a_low_window() {
    let size = egui::vec2(560.0, 420.0);
    let mut d = doc(&many_apps(40, 8));
    let mut state = UiState::default();
    let egui_ctx = themed(egui::Theme::Dark);
    let live = Live::default();
    let mut bottom = 0.0_f32;
    for _ in 0..3 {
        let out = frame_of(&egui_ctx, size, Vec::new(), |ui| {
            let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
            crate::ui::rules_page::page(ui, &mut ctx);
            bottom = ui.min_rect().bottom();
        });
        let _ = out;
    }
    assert!(bottom <= size.y + 0.5, "the page ends inside the window: {bottom}");
}

/// The top of `name` in the detail (right of the list).
fn detail_top(texts: &Texts, name: &str) -> Option<f32> {
    texts.iter().filter(|(t, _, r)| t == name && r.left() > 280.0).map(|(_, _, r)| r.top()).reduce(f32::min)
}

/// The list row of `name` (left of the split).
fn list_row(texts: &Texts, name: &str) -> Option<egui::Pos2> {
    texts.iter().find(|(t, _, r)| t == name && r.left() < 280.0).map(|(_, _, r)| r.center())
}

/// "Every app keeps its own place": scroll a long app down, choose a short app in the list, then
/// the long one again; it is still scrolled down.
#[test]
fn every_app_keeps_its_own_place() {
    let size = egui::vec2(1100.0, 520.0);
    // App 00 short, App 01 long (8 variants).
    let text =
        "[[rules]]\nname = \"App 00\"\nexe = \"app00.exe\"\n".to_owned() + &many_apps(2, 8).replace("App 00", "App 0x");
    let mut d = doc(&text);
    let mut state = UiState::default();
    let egui_ctx = themed(egui::Theme::Dark);
    let mut texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
    for _ in 0..2 {
        texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
    }
    // Choose the long app.
    let pick = |texts: &Texts, name: &str| list_row(texts, name).unwrap_or_else(|| panic!("{name} in the list"));
    let at = pick(&texts, "App 01");
    for events in click(at) {
        texts = rules_frame(&egui_ctx, &mut d, &mut state, size, events);
    }
    for _ in 0..2 {
        texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
    }
    let mark = "Where they go";
    let top = detail_top(&texts, mark).unwrap_or_else(|| panic!("the first block of the long app: {texts:?}"));
    // Scroll it down with the wheel over the detail.
    let over = egui::pos2(800.0, 400.0);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -200.0),
        modifiers: egui::Modifiers::NONE,
    };
    texts = rules_frame(&egui_ctx, &mut d, &mut state, size, vec![egui::Event::PointerMoved(over), wheel]);
    for _ in 0..40 {
        texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
    }
    let scrolled = detail_top(&texts, mark).unwrap_or(f32::NEG_INFINITY);
    assert!(scrolled < top - 100.0 && scrolled > 0.0, "scrolled down: {top} -> {scrolled}");
    // The short app, then the long one again.
    for name in ["App 00", "App 01"] {
        let at = pick(&texts, name);
        for events in click(at) {
            texts = rules_frame(&egui_ctx, &mut d, &mut state, size, events);
        }
        for _ in 0..3 {
            texts = rules_frame(&egui_ctx, &mut d, &mut state, size, Vec::new());
        }
    }
    let back = detail_top(&texts, mark).unwrap_or(f32::NEG_INFINITY);
    assert!((back - scrolled).abs() < 1.0, "kept its place: {scrolled} -> {back}");
}

/// The tiles of a row of quick choices stay in one row whenever they fit at their smallest
/// width, also at widths where the shared width is not a round number (no tile wraps because of
/// rounding). Three and four choices, window widths in steps of 37.3 points.
#[test]
fn quick_choice_rows_do_not_wrap_by_rounding() {
    let all = [
        Choice { value: 0, title: "Off", description: "No bar." },
        Choice { value: 1, title: "Top", description: "At the top edge of every monitor with a bar." },
        Choice { value: 2, title: "Bottom", description: "At the bottom edge." },
        Choice { value: 3, title: "Both", description: "One at each edge." },
    ];
    let egui_ctx = themed(egui::Theme::Dark);
    let mut wrapped = Vec::new();
    for n in [3_usize, 4] {
        let choices = &all[..n];
        // 896: a non-wide page in a wide window (available 880, `CONTENT_MAX_WIDTH`).
        let mut widths = vec![896.0_f32];
        let mut w = 640.0_f32;
        while w < 1500.0 {
            widths.push(w);
            w += 37.3;
        }
        for width in widths {
            let mut avail = 0.0;
            let mut out = None;
            for _ in 0..2 {
                out = Some(frame_of(&egui_ctx, egui::vec2(width, 600.0), Vec::new(), |ui| {
                    avail = ui.available_width();
                    let _ = kit::quick_choice(ui, choices, Some(&1));
                }));
            }
            let texts = out.map(|o| drawn_texts(&o)).unwrap_or_default();
            let tops: Vec<f32> = choices
                .iter()
                .filter_map(|c| texts.iter().find(|(t, _, _)| t == c.title).map(|(_, _, r)| r.top()))
                .collect();
            assert_eq!(tops.len(), n, "{width}: every title drawn");
            let fits = n as f32 * theme::CHOICE_WIDTH + (n as f32 - 1.0) * theme::TILE_GAP <= avail;
            let one_row = tops.iter().all(|t| (t - tops[0]).abs() < 0.5);
            if fits && !one_row {
                wrapped.push(format!("{n} tiles at {width:.1} (available {avail:.2})"));
            }
        }
    }
    assert!(wrapped.is_empty(), "the last tile wraps although the row fits: {wrapped:#?}");
}

/// The device layout page opens fitted to the canvas (not at a few per cent), follows a wider
/// window, and keeps the view once it was panned by dragging the empty canvas.
#[test]
fn device_layout_view_fits_follows_and_keeps_a_pan() {
    let device = |name: &str, x: i32| {
        format!("[[rgb.devices]]\nname = \"{name}\"\nbackend = \"wled\"\nposition = [{x}, 1200]\nsize = [3000, 300]\n")
    };
    let mut d = doc(&format!("{}{}", device("first", 0), device("second", 3200)));
    let mut state = UiState::default();
    let live = Live::default();
    let egui_ctx = themed(egui::Theme::Dark);
    let run = |d: &mut crate::document::Document, state: &mut UiState, width: f32, events: Vec<egui::Event>| {
        let out = frame_of(&egui_ctx, egui::vec2(width, 900.0), events, |ui| {
            let mut ctx = Ctx { doc: d, state, live: &live };
            crate::ui::device_layout::editor(ui, &mut ctx);
        });
        drawn_texts(&out)
    };
    let zoom = |texts: &Texts| {
        texts
            .iter()
            .find_map(|(t, _, _)| t.strip_suffix(" %").and_then(|n| n.trim().parse::<f32>().ok()))
            .unwrap_or_else(|| panic!("the zoom is shown: {texts:?}"))
    };
    let mut texts = Vec::new();
    for _ in 0..3 {
        texts = run(&mut d, &mut state, 1000.0, Vec::new());
    }
    let narrow = zoom(&texts);
    assert!(narrow >= 5.0, "opens fitted, not at a few per cent: {narrow} %");
    for _ in 0..2 {
        texts = run(&mut d, &mut state, 1600.0, Vec::new());
    }
    let wide = zoom(&texts);
    assert!(wide > narrow, "follows the wider window: {narrow} -> {wide}");
    // Pan: drag the empty canvas near its bottom right corner a bit to the left (the canvas
    // starts at the top of the device list, 460 points high).
    let top = texts
        .iter()
        .find(|(t, _, _)| t == "On the canvas")
        .map(|(_, _, r)| r.top())
        .unwrap_or_else(|| panic!("the list title: {texts:?}"));
    let from = egui::pos2(1500.0, top + 380.0);
    let to = egui::pos2(1400.0, top + 380.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = run(&mut d, &mut state, 1600.0, vec![egui::Event::PointerMoved(from), button(from, true)]);
    for i in 1..=5 {
        let p = from + (to - from) * (i as f32 / 5.0);
        let _ = run(&mut d, &mut state, 1600.0, vec![egui::Event::PointerMoved(p)]);
    }
    let _ = run(&mut d, &mut state, 1600.0, vec![button(to, false)]);
    assert!(!d.is_dirty(), "the pan moved no device");
    // A narrower window: the panned view is kept (same zoom), not fitted again.
    for _ in 0..2 {
        texts = run(&mut d, &mut state, 1000.0, Vec::new());
    }
    let kept = zoom(&texts);
    assert!((kept - wide).abs() < 0.5, "the panned view is kept: {wide} -> {kept}");
}

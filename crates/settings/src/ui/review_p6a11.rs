//! Review phase 6, attempt 11: lengths with a unit (`widgets::edit_length`) and the font check
//! at the start (`theme::install_fonts`). Headless (an egui context without a window). Taken
//! over from `review-tests/phase-6-attempt-11-settings.rs`; the tests that found P6v11-N1 and N2
//! check the corrected behaviour. Costs are printed with `-- --nocapture`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, Theme};
use toml::Value;

use super::test_support as t;
use super::theme;
use super::widgets::{self, Ctx, LengthUnit, Live, UiState};
use crate::document::Document;
use crate::keypath::KeyPath;

/// Draws [`widgets::edit_length`] for `path`; the texts with their centres.
fn draw(
    egui_ctx: &egui::Context,
    doc: &mut Document,
    state: &mut UiState,
    path: &KeyPath,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Pos2)> {
    let live = Live::default();
    let out = t::frame(egui_ctx, events, |ui| {
        let current = doc.effective_value(path).cloned();
        let mut ctx = Ctx { doc: &mut *doc, state: &mut *state, live: &live };
        ui.horizontal(|ui| widgets::edit_length(ui, &mut ctx, path, current.as_ref()));
    });
    t::shapes(&out)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos + text.galley.size() / 2.0)),
            _ => None,
        })
        .collect()
}

fn at(texts: &[(String, egui::Pos2)], text: &str) -> egui::Pos2 {
    texts.iter().rev().find(|(t, _)| t == text).map(|(_, p)| *p).unwrap_or_else(|| panic!("{text}: {texts:?}"))
}

/// Opens the unit choice (showing `from`) and picks `to`.
fn switch(egui_ctx: &egui::Context, doc: &mut Document, state: &mut UiState, path: &KeyPath, from: &str, to: &str) {
    let _ = draw(egui_ctx, doc, state, path, Vec::new());
    let texts = draw(egui_ctx, doc, state, path, Vec::new());
    let [press, release] = t::click(at(&texts, from));
    let _ = draw(egui_ctx, doc, state, path, press);
    let _ = draw(egui_ctx, doc, state, path, release);
    let texts = draw(egui_ctx, doc, state, path, Vec::new());
    let [press, release] = t::click(at(&texts, to));
    let _ = draw(egui_ctx, doc, state, path, press);
    let _ = draw(egui_ctx, doc, state, path, release);
}

/// A percentage with a fraction (`"33.3%"`, a third of the work area) is shown as it is
/// written. `split_length` goes through `Length::Percent(f32)`, so the field shows the f32 value
/// widened to f64.
#[test]
fn p6a11_a_fraction_of_a_percent_is_shown_as_written() {
    let mut doc = t::doc("[[rules]]\nexe = \"a.exe\"\ngeometry = { width = \"33.3%\", height = \"50%\" }\n");
    let mut state = UiState::default();
    let path = KeyPath::parse("rules[0].geometry.width");
    let egui_ctx = t::themed(Theme::Dark);
    let _ = draw(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
    let texts = draw(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
    let shown: Vec<&String> = texts.iter().map(|(t, _)| t).collect();
    eprintln!("\"33.3%\" is shown as {shown:?}");
    assert!(texts.iter().any(|(t, _)| t == "33.3"), "{shown:?}");
}

/// P6v11-N1: switching the unit and back (a click on the wrong unit, corrected at once) keeps
/// the number of a length; a deliberate switch to pixels writes them with their unit
/// (P6v11-N3), and a fraction rounded on the way through pixels comes back.
#[test]
fn p6a11_switching_the_unit_there_and_back_keeps_the_number() {
    let path = KeyPath::parse("rules[0].geometry.width");
    let egui_ctx = t::themed(Theme::Dark);
    // Whole numbers: kept (the case of the user's report).
    let mut doc = t::doc("[[rules]]\nexe = \"a.exe\"\ngeometry = { width = 99, height = 99 }\n");
    let mut state = UiState::default();
    switch(&egui_ctx, &mut doc, &mut state, &path, "px", "%");
    assert_eq!(doc.effective_value(&path), Some(&Value::String("99%".into())));
    switch(&egui_ctx, &mut doc, &mut state, &path, "%", "px");
    assert_eq!(doc.effective_value(&path), Some(&Value::String("99px".into())));
    // A fraction of a percent: rounded in pixels (and said so), restored on the way back.
    let mut doc = t::doc("[[rules]]\nexe = \"a.exe\"\ngeometry = { width = \"12.5%\", height = \"50%\" }\n");
    let mut state = UiState::default();
    switch(&egui_ctx, &mut doc, &mut state, &path, "%", "px");
    let between = doc.effective_value(&path).cloned();
    assert_eq!(between, Some(Value::String("13px".into())), "pixels are whole");
    let texts = draw(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
    assert!(texts.iter().any(|(t, _)| t == "rounded from 12.5"), "the rounding is shown: {texts:?}");
    switch(&egui_ctx, &mut doc, &mut state, &path, "px", "%");
    let after = doc.effective_value(&path).cloned();
    eprintln!("\"12.5%\" -> {between:?} -> {after:?}");
    assert_eq!(after, Some(Value::String("12.5%".into())), "via {between:?}");
}

/// The number field accepts what `f64::from_str` accepts: `inf` with the unit % is written as
/// `"inf%"`, which the configuration rejects.
#[test]
fn p6a11_a_number_that_is_no_length_is_not_written() {
    let path = KeyPath::parse("rules[0].geometry.width");
    let egui_ctx = t::themed(Theme::Dark);
    let mut written = Vec::new();
    for (unit, typed) in [(LengthUnit::Percent, "inf"), (LengthUnit::Percent, "NaN"), (LengthUnit::Px, "1e12")] {
        let mut doc = t::doc("[[rules]]\nexe = \"a.exe\"\ngeometry = { height = \"50%\" }\n");
        let mut state = UiState::default();
        state.length_units.insert(path.clone(), unit);
        let _ = draw(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
        let _ = draw(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
        // The empty number field is the first widget of the panel.
        let [press, release] = t::click(egui::pos2(20.0, 20.0));
        let _ = draw(&egui_ctx, &mut doc, &mut state, &path, press);
        let _ = draw(&egui_ctx, &mut doc, &mut state, &path, release);
        let _ = draw(&egui_ctx, &mut doc, &mut state, &path, vec![egui::Event::Text(typed.into())]);
        let _ = draw(&egui_ctx, &mut doc, &mut state, &path, Vec::new());
        let value = doc.effective_value(&path).cloned();
        eprintln!("{typed} with {unit:?}: {value:?}");
        if let Some(v) = value {
            written.push(format!("{typed} ({unit:?}) -> {v}"));
        }
    }
    assert!(written.is_empty(), "written although no valid length: {written:?}");
}

/// What the font check costs at the start: `install_fonts` (reading, ab_glyph, the trial frame
/// on a context of its own, `set_fonts`) against reading and `set_fonts` alone (printed, five
/// runs each, the files warm).
#[test]
fn p6a11_the_font_check_at_the_start() {
    let dir = theme::windows_font_dir();
    if !dir.join("segoeui.ttf").exists() {
        return;
    }
    let mut with_check = Vec::new();
    let mut without = Vec::new();
    for _ in 0..5 {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let started = Instant::now();
        assert!(theme::install_fonts(&ctx, &dir));
        with_check.push(started.elapsed().as_secs_f64() * 1000.0);
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let started = Instant::now();
        ctx.set_fonts(theme::font_definitions(theme::UiFonts::read(&dir)));
        without.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    with_check.sort_by(f64::total_cmp);
    without.sort_by(f64::total_cmp);
    eprintln!("install_fonts: {with_check:.1?} ms; reading and set_fonts alone: {without:.1?} ms");
}

/// The pattern of `theme::draws` (a frame on a context of its own under `catch_unwind`) with a
/// font egui cannot read: the panic is caught, the window's context keeps working, a second
/// trial works, and the panic hook runs (the settings' hook logs it as an error).
#[test]
fn p6a11_a_caught_panic_of_the_trial_leaves_nothing_behind() {
    static HOOK: AtomicUsize = AtomicUsize::new(0);
    let window = egui::Context::default();
    theme::install(&window);
    let frame = |ctx: &egui::Context| {
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _ = ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    ui.label("Tessera");
                    ui.label(egui::RichText::new("mono").monospace());
                });
            });
        }))
        .is_ok()
    };
    assert!(frame(&window));
    let mut junk = FontDefinitions::default();
    junk.font_data.insert("junk".into(), Arc::new(FontData::from_owned(b"junk".to_vec())));
    junk.families.entry(FontFamily::Proportional).or_default().insert(0, "junk".into());
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {
        HOOK.fetch_add(1, Ordering::SeqCst);
    }));
    let trial = egui::Context::default();
    trial.set_fonts(junk);
    let caught = !frame(&trial);
    drop(trial);
    std::panic::set_hook(previous);
    assert!(caught, "the junk font made egui stop");
    eprintln!("panic hook calls for the caught panic: {}", HOOK.load(Ordering::SeqCst));
    // At least once: tests on other threads may panic on purpose meanwhile (the hook is global).
    assert!(HOOK.load(Ordering::SeqCst) >= 1);
    // Nothing shared: the window's context and a new trial still draw.
    assert!(frame(&window));
    let again = egui::Context::default();
    again.set_fonts(FontDefinitions::default());
    assert!(frame(&again));
}

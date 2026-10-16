//! Tests of the review of phase 6, attempt 10 (`docs/reviews/phase-6-attempt-10.md`): the look
//! of Scry, compact. Headless (an egui context without a window): the fonts from the Windows
//! font folder with a damaged or a locked file, what reading them costs at the start, contrast
//! in states the theme test does not cover, the keyboard focus of the new widgets, the density
//! of real pages, the toolbar (Save and Discard only with changes) and the cost of a frame.
//!
//! Taken over from `review-tests/phase-6-attempt-10-settings.rs`; the tests that found P6v10-N1
//! to N6 check the corrected behaviour. Font files are copied only into a temporary folder and
//! removed again; the IPC of the application test stays in the namespace of the test process
//! (`backend::ipc`). The costs are printed with `-- --nocapture` (measured in the release build).

#![allow(clippy::unwrap_used)]

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use eframe::egui::{self, Color32, Shape, Theme};
use tessera_common::autostart::{MemoryRunKey, Target};

use super::test_support::{self as t, doc};
use super::theme::{self, contrast};
use super::widgets::{self, Ctx, Live, UiState};
use super::{App, Startup, pages, startup};
use crate::autostart::Autostart;
use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::keypath::KeyPath;
use crate::schema::Schema;
use crate::storage::{DiskState, Fingerprint};
use crate::strings as s;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-p6a10-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Draws one frame with text in every font family (egui loads the fonts lazily); `Err` when
/// egui panicked.
fn draw_text(ctx: &egui::Context) -> std::thread::Result<()> {
    std::panic::catch_unwind(AssertUnwindSafe(|| {
        let _ = ctx.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                widgets::page_title(ui, "General", Some("Tessera"));
                ui.label("Tessera");
                ui.label(egui::RichText::new("focus left").monospace());
            });
        });
    }))
}

/// The table record `tag` of a TrueType file: (offset, length).
fn table(bytes: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
    let n = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    (0..n).find_map(|i| {
        let r = 12 + 16 * i;
        let be = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        (&bytes[r..r + 4] == tag).then(|| (be(r + 8), be(r + 12)))
    })
}

/// A font file whose table directory is intact but whose `head` table is damaged (zeros, as
/// after a bad sector) passes the check of `theme::read_font`; egui then cannot read it and
/// stops the program. The font of text must be skipped like a file that is no font.
#[test]
fn a_font_with_a_damaged_table_does_not_stop_the_app() {
    let windows = theme::windows_font_dir();
    let Ok(mut bytes) = std::fs::read(windows.join("segoeui.ttf")) else { return };
    let dir = temp_dir("damaged");
    let (offset, len) = table(&bytes, b"head").unwrap();
    bytes[offset..offset + len].fill(0);
    std::fs::write(dir.join(theme::UI_FONT_FILES[0]), &bytes).unwrap();
    let taken = theme::read_ui_font(&dir).map(|(name, _)| name);
    let ctx = egui::Context::default();
    theme::install(&ctx);
    theme::install_fonts(&ctx, &dir);
    let drawn = draw_text(&ctx);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(drawn.is_ok(), "the check took {taken:?} with a damaged head table, and egui stopped at the first frame");
}

/// The same with a minimal file: the three tables the check looks for, too short for egui.
#[test]
fn a_font_with_too_short_tables_does_not_stop_the_app() {
    let dir = temp_dir("short");
    let mut font = vec![0, 1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0];
    for tag in [b"cmap", b"head", b"hhea"] {
        font.extend_from_slice(tag);
        font.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4]);
    }
    std::fs::write(dir.join(theme::UI_FONT_FILES[0]), &font).unwrap();
    let ctx = egui::Context::default();
    theme::install(&ctx);
    theme::install_fonts(&ctx, &dir);
    let drawn = draw_text(&ctx);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(drawn.is_ok(), "egui stopped at the first frame with a font the check let through");
}

/// A font file another program holds without sharing it is skipped; the next one is used.
#[cfg(windows)]
#[test]
fn a_locked_font_file_is_skipped() {
    use std::os::windows::fs::OpenOptionsExt;
    let windows = theme::windows_font_dir();
    if !windows.join("segoeui.ttf").exists() {
        return;
    }
    let dir = temp_dir("locked");
    std::fs::copy(windows.join("segoeui.ttf"), dir.join(theme::UI_FONT_FILES[0])).unwrap();
    std::fs::copy(windows.join("segoeui.ttf"), dir.join(theme::UI_FONT_FILES[1])).unwrap();
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join(theme::UI_FONT_FILES[0])).unwrap();
    let found = theme::read_ui_font(&dir).map(|(name, _)| name);
    let ctx = egui::Context::default();
    theme::install(&ctx);
    assert!(theme::install_fonts(&ctx, &dir));
    assert!(draw_text(&ctx).is_ok());
    drop(lock);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, Some(theme::UI_FONT_FILES[1]));
}

/// What the Windows fonts cost at the start: reading the files and the first frame with them,
/// against the first frame with egui's fonts (printed).
#[test]
fn the_fonts_at_the_start() {
    let dir = theme::windows_font_dir();
    let started = Instant::now();
    let fonts = theme::UiFonts::read(&dir);
    let read_ms = started.elapsed().as_secs_f64() * 1000.0;
    let sizes: Vec<(&str, usize)> = [&fonts.text, &fonts.monospace, &fonts.semibold]
        .iter()
        .filter_map(|f| f.as_ref().map(|(n, b)| (*n, b.len())))
        .collect();
    let first_frame = |with: Option<theme::UiFonts>| {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let started = Instant::now();
        if let Some(f) = with {
            ctx.set_fonts(theme::font_definitions(f));
        }
        assert!(draw_text(&ctx).is_ok());
        started.elapsed().as_secs_f64() * 1000.0
    };
    let windows_ms = first_frame(Some(fonts));
    let builtin_ms = first_frame(None);
    eprintln!(
        "fonts: reading {read_ms:.1} ms ({sizes:?}), first frame with them {windows_ms:.1} ms, with egui's fonts \
         {builtin_ms:.1} ms"
    );
}

fn style_of(th: Theme) -> egui::Style {
    let visuals = if th == Theme::Dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    theme::styled(egui::Style { visuals, ..egui::Style::default() }, th)
}

/// P6v10-N6: a page with errors is drawn in the colour of errors, but under the pointer (on
/// `surface_hover`, where that colour has 4.3:1 in the light theme) in normal text; the pill
/// keeps the colour. Every text of the entry has 4.5:1 on its background.
#[test]
fn a_page_with_errors_under_the_pointer_has_normal_text() {
    for th in [Theme::Dark, Theme::Light] {
        let p = theme::of(th);
        let ctx = t::themed(th);
        let mut rect = egui::Rect::NOTHING;
        let draw = |ui: &mut egui::Ui, rect: &mut egui::Rect| {
            ui.set_width(200.0);
            *rect = widgets::nav_item(ui, false, "Rules", Some(p.error), Some(("2", p.error)), None).rect;
        };
        let color_of_title = |out: &egui::FullOutput| {
            t::shapes(out)
                .iter()
                .find_map(|s| match s {
                    Shape::Text(text) if text.galley.text() == "Rules" => {
                        text.galley.job.sections.first().map(|s| s.format.color)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let _ = t::frame(&ctx, Vec::new(), |ui| draw(ui, &mut rect));
        let away = color_of_title(&t::frame(&ctx, Vec::new(), |ui| draw(ui, &mut rect)));
        assert_eq!(away, p.error, "{th:?}");
        let hover = vec![egui::Event::PointerMoved(rect.center())];
        let _ = t::frame(&ctx, hover.clone(), |ui| draw(ui, &mut rect));
        let under = color_of_title(&t::frame(&ctx, hover, |ui| draw(ui, &mut rect)));
        assert_eq!(under, p.text, "{th:?}");
        let c = contrast(under, p.surface_hover);
        assert!(c >= 4.5, "{th:?}: an entry with errors under the pointer: {c:.2}:1");
    }
}

/// Scry's own (translucent) colours of the light theme on its card would miss 4.5:1; the
/// shades of the palette meet it (the rationale of the table in docs/settings.md).
#[test]
fn the_light_shades_are_needed() {
    let card = theme::LIGHT.surface;
    let scry = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    for (what, original, used) in [
        ("ok", scry(0x16a34a), theme::LIGHT.ok),
        ("error", scry(0xdc2626), theme::LIGHT.error),
        ("warning", scry(0xb45309), theme::LIGHT.warning),
    ] {
        assert!(contrast(original, card) < 4.5, "{what}: Scry's colour would do");
        assert!(contrast(used, card) >= 4.5, "{what}: the shade does not do");
    }
    assert!(contrast(Color32::WHITE, theme::ACCENT) < 4.5, "Scry's accent with white text would do");
    assert!(contrast(theme::DARK.on_accent, theme::DARK.primary) >= 4.5);
}

/// P6v10-N4: an empty radio button (the monitor lists: every, primary, these; `widgets::radio`)
/// stands out from the page like an empty check box (3:1, WCAG 1.4.11).
#[test]
fn an_empty_radio_button_stands_out() {
    for th in [Theme::Dark, Theme::Light] {
        let ctx = t::themed(th);
        let mut out = None;
        for _ in 0..2 {
            out = Some(t::frame(&ctx, Vec::new(), |ui| {
                let _ = widgets::radio(ui, false, "every monitor");
            }));
        }
        let shapes = t::shapes(&out.unwrap());
        let page = style_of(th).visuals.panel_fill;
        let circle = shapes
            .iter()
            .find_map(|s| match s {
                Shape::Circle(c) => Some(*c),
                _ => None,
            })
            .unwrap();
        let c = contrast(circle.fill, page).max(contrast(circle.stroke.color, page));
        assert!(c >= 3.0, "{th:?}: an empty radio button on the page: {c:.2}:1");
    }
}

/// The rectangles of `shapes` drawn with an edge of `color`.
fn edges_of(shapes: &[Shape], color: Color32) -> usize {
    shapes.iter().filter(|s| matches!(s, Shape::Rect(r) if r.stroke.color == color && r.stroke.width > 0.0)).count()
}

/// Keyboard focus is visible: on a plain button (control), on **Save** and on a navigation
/// entry (Scry: a 2 px accent outline on `:focus-visible`).
#[test]
fn keyboard_focus_is_visible() {
    type Draw = fn(&mut egui::Ui) -> egui::Response;
    let cases: [(&str, Draw); 3] = [
        ("a button", |ui| ui.button("Remove")),
        ("Save", |ui| widgets::primary_button(ui, true, "Save")),
        ("a navigation entry", |ui| widgets::nav_item(ui, false, "General", None, None, None)),
    ];
    let mut missing = Vec::new();
    for th in [Theme::Dark, Theme::Light] {
        let focus = theme::of(th).accent_fg;
        for (what, draw) in cases {
            let ctx = t::themed(th);
            let mut id = None;
            let _ = t::frame(&ctx, Vec::new(), |ui| id = Some(draw(ui).id));
            ctx.memory_mut(|m| m.request_focus(id.unwrap()));
            let mut focused = false;
            let out = t::frame(&ctx, Vec::new(), |ui| focused = draw(ui).has_focus());
            assert!(focused, "{what} takes the focus");
            let shapes = t::shapes(&out);
            if edges_of(&shapes, focus) == 0 {
                missing.push(format!("{th:?}: {what}"));
            }
        }
    }
    assert!(missing.is_empty(), "no focus outline: {missing:?}");
}

/// The sign-in check box (Daemon page) is drawn like the other check boxes of true/false
/// settings: an 18 px box (Scry's `input.toggle`), not egui's own.
#[test]
fn the_autostart_check_box_is_the_accent_check_box() {
    let target = Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    };
    let autostart = Autostart::new(Box::new(MemoryRunKey::default()), target);
    let ctx = t::themed(Theme::Dark);
    let mut d = doc("");
    let mut state = UiState::default();
    let live = Live::default();
    let mut out = None;
    for _ in 0..2 {
        out = Some(t::frame(&ctx, Vec::new(), |ui| {
            let mut c = Ctx { doc: &mut d, state: &mut state, live: &live };
            let _ = startup::section(ui, &mut c, &autostart);
        }));
    }
    let boxes: Vec<egui::Rect> = t::shapes(&out.unwrap())
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) if (r.rect.width() - r.rect.height()).abs() < 0.5 && r.rect.width() < 24.0 => Some(r.rect),
            _ => None,
        })
        .collect();
    assert!(
        boxes.iter().any(|r| (r.width() - theme::CHECKBOX_SIZE).abs() < 0.5),
        "the check box is {boxes:?}, the others {} px",
        theme::CHECKBOX_SIZE
    );
}

/// What a page draws: the lines between the rows of its grids of fields (y positions), the y
/// positions of titles (text larger than body text: page, section and "More options" titles)
/// and every text with its position and size, with the Windows fonts when `windows` (and they
/// are there).
struct Drawn {
    lines: Vec<f32>,
    titles: Vec<f32>,
    texts: Vec<(f32, f32, String)>,
    /// The tops of the filled rectangles (fields, buttons).
    boxes: Vec<f32>,
}

fn draw_page(page: impl Fn(&mut egui::Ui, &mut Ctx<'_>), file: &str, state: &mut UiState, windows: bool) -> Drawn {
    let mut d = doc(file);
    let live = Live::default();
    let ctx = egui::Context::default();
    theme::install(&ctx);
    if windows {
        theme::install_fonts(&ctx, &theme::windows_font_dir());
    }
    let border = theme::of(Theme::Dark).border;
    let mut drawn = Drawn { lines: Vec::new(), titles: Vec::new(), texts: Vec::new(), boxes: Vec::new() };
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 6000.0))),
            ..egui::RawInput::default()
        };
        let out = ctx.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut x = Ctx { doc: &mut d, state: &mut *state, live: &live };
                page(ui, &mut x);
            });
        });
        let shapes = t::shapes(&out);
        drawn.lines = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::LineSegment { points, stroke }
                    if stroke.color == border
                        && (points[0].y - points[1].y).abs() < 0.1
                        && points[1].x - points[0].x > 400.0 =>
                {
                    Some(points[0].y)
                }
                _ => None,
            })
            .collect();
        drawn.texts = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => {
                    let size = t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size);
                    Some((t.pos.y, size, t.galley.text().to_owned()))
                }
                _ => None,
            })
            .collect();
        drawn.titles = drawn.texts.iter().filter(|(_, size, _)| *size > theme::BODY_SIZE + 0.5).map(|t| t.0).collect();
        drawn.boxes = t::filled_rects(&shapes).iter().map(|(r, _)| r.top()).collect();
    }
    drawn.lines.sort_by(f32::total_cmp);
    drawn
}

/// P6v10-N2: help lines below the fields stay on one line (they may be wider than the editor
/// column, up to `theme::HELP_MAX_WIDTH`, and end in "…" beyond); before, all twelve of the
/// General page wrapped into the narrow editor column.
#[test]
fn help_lines_do_not_wrap() {
    for windows in [false, true] {
        let mut state = UiState::default();
        let drawn = draw_page(pages::general, "", &mut state, windows);
        let help: Vec<_> = drawn.texts.iter().filter(|(_, size, _)| (*size - theme::SMALL_SIZE).abs() < 0.1).collect();
        assert!(help.len() >= 8, "{help:?}");
        let wrapped: Vec<_> = help.iter().filter(|(_, _, text)| text.contains('\n')).collect();
        assert!(wrapped.is_empty(), "{wrapped:?}");
    }
}

/// The file the density of pages is measured with: a device of each kind, a rule, a monitor.
const DENSE: &str = "[[monitors]]\nname = \"left\"\n\
    [[rules]]\nexe = \"code.exe\"\nworkspace = 2\n\
    [[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n";

/// P6v10-N2: the density of real pages, measured between the lines of successive rows of a grid
/// (no title between them), with egui's and with the Windows fonts: a row is 32 px (30–32.5 for
/// a row of check boxes or labels), a row with a help line at most 48 px. Rows whose editor has
/// more than one line of widgets (a list of monitors, a list of values) are higher by those
/// lines and are left out: they have more than one input row inside (printed).
#[test]
fn rows_of_real_pages_are_compact() {
    type PageFn = fn(&mut egui::Ui, &mut Ctx<'_>);
    let cases: [(&str, PageFn, Option<&str>); 9] = [
        ("General", pages::general, None),
        ("General, more options", pages::general, Some("general.mouse_follows_focus")),
        ("Layout", pages::layout, None),
        ("Appearance", pages::appearance, None),
        ("Bar", super::bar::page, None),
        ("Monitors", super::monitors::page, Some("monitors[0].name")),
        ("Rules", super::rules_page::page, Some("rules[0].exe")),
        ("RGB device", super::fx::rgb, Some("rgb.devices[0].host")),
        ("All settings", pages::all, Some("general.resize_delta")),
    ];
    let mut measured = 0;
    let mut too_high = Vec::new();
    let mut heights = Vec::new();
    for windows in [false, true] {
        for (name, page, open) in cases {
            let mut state = UiState { highlight: open.map(KeyPath::parse), ..UiState::default() };
            let drawn = draw_page(page, DENSE, &mut state, windows);
            for w in drawn.lines.windows(2) {
                let (top, bottom) = (w[0], w[1]);
                if drawn.titles.iter().any(|t| *t > top && *t < bottom) {
                    continue;
                }
                let inside: Vec<&(f32, f32, String)> =
                    drawn.texts.iter().filter(|(y, _, _)| *y > top && *y < bottom).collect();
                let help = inside.iter().any(|(_, size, _)| (*size - theme::SMALL_SIZE).abs() < 0.1);
                // Body texts at different heights: more than one line of widgets in the row.
                let mut rows: Vec<i32> = inside
                    .iter()
                    .filter(|(_, size, _)| (*size - theme::SMALL_SIZE).abs() >= 0.1)
                    .map(|(y, _, _)| (*y / 10.0).round() as i32)
                    .collect();
                rows.sort_unstable();
                rows.dedup();
                // The first row of a grid that follows another grid starts lower by the space
                // between the two grids (`ITEM_SPACING.y`): that space is not part of the row.
                let first = drawn
                    .boxes
                    .iter()
                    .chain(inside.iter().map(|(y, _, _)| y))
                    .filter(|y| **y > top && **y < bottom)
                    .fold(bottom, |a, b| a.min(*b));
                let lead = (first - top - theme::ROW_GAP / 2.0).max(0.0);
                let gap = bottom - top - lead;
                if rows.len() > 1 && gap > 48.5 {
                    eprintln!("{name}: a row of {} lines, {gap:.0} px: {inside:?}", rows.len());
                    continue;
                }
                measured += 1;
                heights.push((help, gap.round() as i32));
                let most = if help { 48.5 } else { 32.5 };
                if gap > most {
                    too_high.push(format!("{name} (help: {help}): {gap:.1} px {inside:?}"));
                }
            }
        }
    }
    for help in [false, true] {
        let mut h: Vec<i32> = heights.iter().filter(|(with, _)| *with == help).map(|(_, h)| *h).collect();
        h.sort_unstable();
        eprintln!("rows {} a help line: {} rows, {:?} px", if help { "with" } else { "without" }, h.len(), h);
    }
    assert!(measured > 80, "{measured} rows");
    assert!(too_high.is_empty(), "{too_high:#?}");
}

const FILE: &str = "[general]\nresize_delta = 40\n";

fn app(ctx: &egui::Context) -> App {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    // Never written: the save is not waited for, the file name is unique to the test.
    let path = std::env::temp_dir().join(format!("tessera-settings-p6a10-{}-{n}.toml", std::process::id()));
    let disk = DiskState {
        path: path.clone(),
        text: FILE.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(FILE.as_bytes()),
    };
    let document = Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()));
    let target = Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    };
    let autostart = Autostart::new(Box::new(MemoryRunKey::default()), target);
    let startup = Startup { path, config_arg: None, document, load_error: None, page: None };
    App::create(ctx, startup, autostart)
}

fn app_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<String> {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
        events,
        ..egui::RawInput::default()
    };
    let mut frame = eframe::Frame::_new_kittest();
    let out = ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut frame));
    let mut texts = Vec::new();
    for s in t::shapes(&out) {
        if let Shape::Text(t) = s {
            texts.push(t.galley.text().to_owned());
        }
    }
    texts
}

/// Save and Discard are shown only while there is something to save; Undo takes the change
/// back and they disappear again; the page keeps its content meanwhile.
#[test]
fn save_and_discard_only_with_changes() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let _ = app_frame(&mut app, &ctx, Vec::new());
    let texts = app_frame(&mut app, &ctx, Vec::new());
    assert!(!t::shows(&texts, s::SAVE) && !t::shows(&texts, s::DISCARD), "{texts:?}");
    assert!(t::shows(&texts, s::UNDO));
    app.doc.set(&KeyPath::parse("general.resize_delta"), toml::Value::Integer(60)).unwrap();
    app.doc.end_edit();
    let texts = app_frame(&mut app, &ctx, Vec::new());
    assert!(t::shows(&texts, s::SAVE) && t::shows(&texts, s::DISCARD), "{texts:?}");
    assert!(app.doc.undo());
    let _ = app_frame(&mut app, &ctx, Vec::new());
    let texts = app_frame(&mut app, &ctx, Vec::new());
    assert!(!t::shows(&texts, s::SAVE), "{texts:?}");
}

/// The cost of a frame of real pages after the new look, measured as in N6 (one context, ten
/// frames after a warm-up frame; printed).
#[test]
fn frame_costs_after_the_new_look() {
    let mut text = String::from("[rgb]\nenabled = true\n");
    for i in 0..40 {
        let backend = ["wled", "openrgb", "qmk", "gigabyte-fusion2", "corsair-hydro"][i % 5];
        text.push_str(&format!("[[rgb.devices]]\nname = \"d{i}\"\nbackend = \"{backend}\"\nhost = \"10.0.0.{i}\"\n"));
    }
    let mut d = doc(&text);
    let live = Live::default();
    let mut state = UiState::default();
    let devices = KeyPath::parse("rgb.devices");
    let ctx = egui::Context::default();
    theme::install(&ctx);
    if Path::new(&theme::windows_font_dir()).exists() {
        theme::install_fonts(&ctx, &theme::windows_font_dir());
    }
    let mut ms = |body: &dyn Fn(&mut egui::Ui, &mut Ctx<'_>)| {
        let mut total = 0.0;
        for n in 0..=10 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 20000.0))),
                ..egui::RawInput::default()
            };
            let started = Instant::now();
            let _ = ctx.run(input, |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut x = Ctx { doc: &mut d, state: &mut state, live: &live };
                    body(ui, &mut x);
                });
            });
            if n > 0 {
                total += started.elapsed().as_secs_f64() * 1000.0;
            }
        }
        total / 10.0
    };
    let open = ms(&|ui, ctx| {
        for i in 0..40 {
            super::generic::section(ui, ctx, &devices.index(i), &[]);
        }
    });
    let general = ms(&|ui, ctx| pages::general(ui, ctx));
    let appearance = ms(&|ui, ctx| pages::appearance(ui, ctx));
    let all = ms(&|ui, ctx| pages::all(ui, ctx));
    eprintln!(
        "frame: 40 open devices {open:.1} ms, General {general:.1} ms, Appearance {appearance:.1} ms, All settings \
         {all:.1} ms"
    );
}

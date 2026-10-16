//! Tests of the review of phase 6, attempt 10 (`docs/reviews/phase-6-attempt-10.md`): the look
//! of Scry, compact. Headless (an egui context without a window): the fonts from the Windows
//! font folder with a damaged or a locked file, what reading them costs at the start, contrast
//! in states the theme test does not cover, the keyboard focus of the new widgets, the density
//! of real pages, the toolbar (Save and Discard only with changes) and the cost of a frame.
//!
//! To run: copy to `crates/settings/src/ui/review_p6a10.rs`, add `#[cfg(test)] mod review_p6a10;`
//! next to `mod review_p6a9;` in `crates/settings/src/ui/mod.rs`, then
//! `cargo +1.97.0 test -p tessera-settings --lib ui::review_p6a10 -- --nocapture`. Remove both
//! afterwards. Font files are copied only into a temporary folder and removed again; the IPC of
//! the application test stays in the namespace of the test process (`backend::ipc`).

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
    assert!(
        drawn.is_ok(),
        "the check took {taken:?} with a damaged head table, and egui stopped at the first frame"
    );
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

/// A page with errors keeps the colour of errors in the navigation, also under the pointer
/// (on `surface_hover`).
#[test]
fn a_page_with_errors_under_the_pointer() {
    for th in [Theme::Dark, Theme::Light] {
        let p = theme::of(th);
        let c = contrast(p.error, p.surface_hover);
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

/// An empty radio button (the monitor lists: every, primary, these) stands out from the page
/// like an empty check box (3:1, WCAG 1.4.11).
#[test]
fn an_empty_radio_button_stands_out() {
    for th in [Theme::Dark, Theme::Light] {
        let ctx = t::themed(th);
        let mut out = None;
        for _ in 0..2 {
            out = Some(t::frame(&ctx, Vec::new(), |ui| {
                let _ = ui.radio(false, "every monitor");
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

/// The lines between the rows of a grid of fields on `page` (y positions), and the y positions
/// of titles (text larger than body text: page, section and "More options" titles), with the
/// Windows fonts when `windows` (and they are there).
fn row_lines(page: impl Fn(&mut egui::Ui, &mut Ctx<'_>), state: &mut UiState, windows: bool) -> (Vec<f32>, Vec<f32>) {
    let mut d = doc("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n");
    let live = Live::default();
    let ctx = egui::Context::default();
    theme::install(&ctx);
    if windows {
        theme::install_fonts(&ctx, &theme::windows_font_dir());
    }
    let border = theme::of(Theme::Dark).border;
    let (mut ys, mut titles) = (Vec::new(), Vec::new());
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
        ys = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::LineSegment { points, stroke }
                    if stroke.color == border && (points[0].y - points[1].y).abs() < 0.1 && points[1].x - points[0].x > 400.0 =>
                {
                    Some(points[0].y)
                }
                _ => None,
            })
            .collect();
        titles = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => {
                    let size = t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size);
                    (size > theme::BODY_SIZE + 0.5).then_some(t.pos.y)
                }
                _ => None,
            })
            .collect();
    }
    ys.sort_by(f32::total_cmp);
    (ys, titles)
}

/// Help lines below the fields of the General page wrap into the width of the editor column
/// (printed: the texts drawn in more than one row, with their width).
#[test]
fn wrapped_help_lines() {
    let mut d = doc("");
    let live = Live::default();
    let ctx = egui::Context::default();
    theme::install(&ctx);
    theme::install_fonts(&ctx, &theme::windows_font_dir());
    let mut state = UiState::default();
    let mut wrapped = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 6000.0))),
            ..egui::RawInput::default()
        };
        let out = ctx.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut x = Ctx { doc: &mut d, state: &mut state, live: &live };
                pages::general(ui, &mut x);
            });
        });
        wrapped = t::shapes(&out)
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) if t.galley.rows.len() > 1 => {
                    Some((t.galley.rows.len(), t.galley.size().x.round(), t.galley.text().to_owned()))
                }
                _ => None,
            })
            .collect();
    }
    for w in &wrapped {
        eprintln!("{w:?}");
    }
    let small = wrapped.iter().filter(|(rows, width, _)| *rows > 1 && *width < 400.0).count();
    assert_eq!(small, 0, "{} help lines wrap into a narrow column", small);
}

/// The density of real pages: the distance between the lines of successive rows of one grid
/// (no title between them; printed: rows without a help line should be 30–36 px as asked).
#[test]
fn the_rows_of_real_pages() {
    let mut medians = Vec::new();
    for windows in [false, true] {
        let mut all = Vec::new();
        for (name, page, open) in [
            ("General", pages::general as fn(&mut egui::Ui, &mut Ctx<'_>), None),
            ("Layout", pages::layout, None),
            ("Appearance", pages::appearance, None),
            ("Bar", super::bar::page, None),
            ("RGB device", super::fx::rgb, Some("rgb.devices[0].host")),
        ] {
            let mut state = UiState { highlight: open.map(KeyPath::parse), ..UiState::default() };
            let (ys, titles) = row_lines(page, &mut state, windows);
            let mut gaps: Vec<f32> = ys
                .windows(2)
                .filter(|w| !titles.iter().any(|t| *t > w[0] && *t < w[1]))
                .map(|w| w[1] - w[0])
                .filter(|g| *g > 20.0)
                .collect();
            gaps.sort_by(f32::total_cmp);
            let compact = gaps.iter().filter(|g| (30.0..=36.5).contains(*g)).count();
            let median = gaps.get(gaps.len() / 2).copied().unwrap_or_default();
            eprintln!(
                "{} {name}: {} rows, median {median:.1} px, {compact} within 30–36 px, all {:?}",
                if windows { "Windows fonts" } else { "egui fonts" },
                gaps.len(),
                gaps.iter().map(|g| g.round() as i32).collect::<Vec<_>>()
            );
            all.extend(gaps);
        }
        all.sort_by(f32::total_cmp);
        medians.push(all[all.len() / 2]);
    }
    assert!(medians.iter().all(|m| (30.0..=40.0).contains(m)), "median rows {medians:?} px");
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

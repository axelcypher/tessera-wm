//! The building blocks of the page layout the client chose ("B + C", 14.11.2026):
//!
//! * a **header** per page: the title, one line of description, a chip with the number of
//!   changed values and one with the problems ([`page_header`]); subpages have a breadcrumb
//!   above their title ([`sub_header`]);
//! * the page's main decision as large **quick-choice tiles** ([`quick_choice`]);
//! * the rest as **tiles** that open subpages, with a one-line summary of the current values
//!   ([`open_tile`]), or with a switch for a plain on/off setting ([`switch_tile`]);
//! * on subpages the rows of settings in **cards** below strong section titles ([`section`]);
//! * **links** that look like links (underlined, with an arrow; [`link`]).
//!
//! Titles, labels, secondary text, values that are not set and links are told apart by size,
//! weight, colour and italics (see [`super::theme`]).

use std::sync::Arc;

use eframe::egui::{self, Color32, RichText, Sense, Ui, Vec2, pos2, vec2};
use toml::Value;

use crate::keypath::KeyPath;
use crate::strings as s;
use crate::validation::Severity;

use super::icons::{self, Symbol};
use super::pages::{Page, Sub};
use super::theme;
use super::widgets::{self, Action, Ctx};

/// The small pictures of tiles: one line symbol each ([`Symbol`]), drawn in the secondary text
/// colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Mouse,
    Window,
    Float,
    Move,
    Layout,
    Gaps,
    Cycle,
    Scroll,
    Note,
    Monitor,
    Keyboard,
    Rules,
    Border,
    Transparency,
    Animation,
    Stack,
    Bar,
    Image,
    Scene,
    Widget,
    Speed,
    Desktop,
    Light,
    Device,
    Power,
    Startup,
    Log,
    Session,
    Bell,
    Gear,
    Lock,
    More,
    Palette,
}

impl Icon {
    /// Every icon (the test checks that their symbols have valid path data).
    #[cfg(test)]
    pub(crate) const ALL: [Self; 33] = [
        Self::Mouse,
        Self::Window,
        Self::Float,
        Self::Move,
        Self::Layout,
        Self::Gaps,
        Self::Cycle,
        Self::Scroll,
        Self::Note,
        Self::Monitor,
        Self::Keyboard,
        Self::Rules,
        Self::Border,
        Self::Transparency,
        Self::Animation,
        Self::Stack,
        Self::Bar,
        Self::Image,
        Self::Scene,
        Self::Widget,
        Self::Speed,
        Self::Desktop,
        Self::Light,
        Self::Device,
        Self::Power,
        Self::Startup,
        Self::Log,
        Self::Session,
        Self::Bell,
        Self::Gear,
        Self::Lock,
        Self::More,
        Self::Palette,
    ];

    /// The line symbol of the icon.
    pub(crate) const fn symbol(self) -> Symbol {
        match self {
            Self::Mouse => Symbol::MousePointer,
            Self::Window => Symbol::AppWindow,
            Self::Float => Symbol::PictureInPicture2,
            Self::Move => Symbol::Move,
            Self::Layout => Symbol::LayoutGrid,
            Self::Gaps => Symbol::Columns2,
            Self::Cycle => Symbol::Repeat,
            Self::Scroll => Symbol::GalleryHorizontal,
            Self::Note => Symbol::StickyNote,
            Self::Monitor => Symbol::Monitor,
            Self::Keyboard => Symbol::Keyboard,
            Self::Rules => Symbol::ListChecks,
            Self::Border => Symbol::SquareDashed,
            Self::Transparency => Symbol::Blend,
            Self::Animation => Symbol::Film,
            Self::Stack => Symbol::Layers,
            Self::Bar => Symbol::PanelTop,
            Self::Image => Symbol::Image,
            Self::Scene => Symbol::Mountain,
            Self::Widget => Symbol::LayoutDashboard,
            Self::Speed => Symbol::Gauge,
            Self::Desktop => Symbol::Folder,
            Self::Light => Symbol::Lightbulb,
            Self::Device => Symbol::Plug,
            Self::Power => Symbol::Power,
            Self::Startup => Symbol::LogIn,
            Self::Log => Symbol::FileText,
            Self::Session => Symbol::Save,
            Self::Bell => Symbol::Bell,
            Self::Gear => Symbol::Settings,
            Self::Lock => Symbol::Lock,
            Self::More => Symbol::Ellipsis,
            Self::Palette => Symbol::Palette,
        }
    }
}

/// One part of the summary on a tile: a value that is set, or one that is not (grey, italic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub text: String,
    pub unset: bool,
    /// A sign before the text in a colour of its own (the status of a device: a coloured dot).
    pub sign: Option<(&'static str, Color32)>,
}

impl Part {
    pub(crate) fn set(text: impl Into<String>) -> Self {
        Self { text: text.into(), unset: false, sign: None }
    }

    pub(crate) fn unset(text: impl Into<String>) -> Self {
        Self { text: text.into(), unset: true, sign: None }
    }

    /// A status: `sign` (a dot) in `color`, then `text` like a value that is set.
    pub(crate) fn status(sign: &'static str, color: Color32, text: impl Into<String>) -> Self {
        Self { text: text.into(), unset: false, sign: Some((sign, color)) }
    }

    /// The value at `path` for a summary: `set` formats the effective value; when the file does
    /// not set it, the default is shown the same way but grey and italic, and without any value
    /// `unset` (e.g. "edge not set").
    pub(crate) fn of(ctx: &Ctx<'_>, path: &KeyPath, set: impl Fn(&Value) -> String, unset: &str) -> Self {
        match ctx.doc.effective_value(path) {
            Some(v) if !widgets::is_unset(ctx, path) => Self::set(set(v)),
            Some(v) => Self::unset(set(v)),
            None => Self::unset(unset),
        }
    }
}

/// The paths of the values that differ from the saved file and are shown on `page` (and, with
/// `sub`, on that subpage).
pub(crate) fn changed(ctx: &Ctx<'_>, page: Page, sub: Option<&Sub>) -> Vec<KeyPath> {
    let mut paths = Vec::new();
    for p in ctx.doc.changes() {
        // A table that is new in the file is one change of the document, but its settings may be
        // on different subpages.
        match ctx.doc.user_value(&p) {
            Some(v @ Value::Table(_)) => leaves(v, &p, &mut paths),
            _ => paths.push(p),
        }
    }
    paths
        .into_iter()
        .filter(|p| Page::for_path(p) == page && (sub.is_none() || page.locate(p, ctx.doc).as_ref() == sub))
        .collect()
}

/// The settings inside `value` (at `at`): the values that are not tables, and empty tables.
fn leaves(value: &Value, at: &KeyPath, out: &mut Vec<KeyPath>) {
    match value {
        Value::Table(t) if !t.is_empty() => {
            for (k, v) in t {
                leaves(v, &at.key(k.as_str()), out);
            }
        }
        _ => out.push(at.clone()),
    }
}

/// The number of errors and warnings of `page` (with `sub`: of that subpage).
pub(crate) fn problems(ctx: &Ctx<'_>, page: Page, sub: Option<&Sub>) -> (usize, usize) {
    let mut counts = (0, 0);
    for p in ctx.doc.problems().all() {
        if Page::for_path(&p.path) == page && (sub.is_none() || page.locate(&p.path, ctx.doc).as_ref() == sub) {
            if p.severity == Severity::Error {
                counts.0 += 1;
            } else {
                counts.1 += 1;
            }
        }
    }
    counts
}

/// The header of a page: its title, the chips (changed values, problems) and one line of
/// description.
pub(crate) fn page_header(ui: &mut Ui, ctx: &mut Ctx<'_>, page: Page, description: &str) {
    let changed = changed(ctx, page, None);
    let problems = problems(ctx, page, None);
    title_line(ui, page.title(), &changed, problems);
    description_line(ui, description);
}

/// The header of a subpage: the breadcrumb (area › page ›, both links), the title of the
/// subpage with its chips, and one line of description.
pub(crate) fn sub_header(ui: &mut Ui, ctx: &mut Ctx<'_>, page: Page, sub: &Sub, description: Option<&str>) {
    let title = page.sub_title(sub, ctx.doc);
    breadcrumb(ui, ctx, page);
    let changed = changed(ctx, page, Some(sub));
    let problems = problems(ctx, page, Some(sub));
    title_line(ui, &title, &changed, problems);
    if let Some(d) = description {
        description_line(ui, d);
    } else {
        ui.add_space(theme::GAP_L);
    }
}

/// "Windows › Layout & gaps ›": the area opens its first page, the page closes the subpage.
fn breadcrumb(ui: &mut Ui, ctx: &mut Ctx<'_>, page: Page) {
    let area = page.area();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_S;
        if icons::icon_button(ui, true, Symbol::ArrowLeft, s::BACK_HINT, icons::SIZE_SMALL, false).clicked() {
            ctx.state.sub = None;
        }
        if crumb(ui, area.title()).clicked()
            && let Some(first) = area.pages().first()
        {
            ctx.act(Action::Open(*first, None));
        }
        crumb_separator(ui);
        if crumb(ui, page.title()).on_hover_text(s::BACK_HINT).clicked() {
            ctx.state.sub = None;
        }
        crumb_separator(ui);
    });
}

/// The chevron between the parts of the breadcrumb.
fn crumb_separator(ui: &mut Ui) {
    icons::show(ui, Symbol::ChevronRight, icons::SIZE_SMALL, theme::palette().weak);
}

/// One part of the breadcrumb: secondary text, underlined under the pointer.
fn crumb(ui: &mut Ui, text: &str) -> egui::Response {
    let p = theme::palette();
    let resp = ui.add(
        egui::Label::new(RichText::new(text).size(theme::SMALL_SIZE).color(p.weak))
            .sense(Sense::click())
            .selectable(false),
    );
    if resp.hovered() {
        let r = resp.rect;
        ui.painter().hline(r.x_range(), r.bottom() - 1.0, egui::Stroke::new(1.0_f32, p.weak));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The title (large, semibold) with the chips after it.
fn title_line(ui: &mut Ui, title: &str, changed: &[KeyPath], (errors, warnings): (usize, usize)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_L;
        ui.label(RichText::new(title).size(theme::HEADING_SIZE).family(theme::title_family(ui)).strong());
        if !changed.is_empty() {
            let text =
                if changed.len() == 1 { s::ONE_CHANGED.to_owned() } else { format!("{} changed", changed.len()) };
            let list: Vec<String> = changed.iter().take(12).map(ToString::to_string).collect();
            let more = if changed.len() > 12 { "\n…" } else { "" };
            chip(ui, &text, theme::palette().weak).on_hover_text(format!(
                "{}\n{}{more}",
                s::CHANGED_HINT,
                list.join("\n")
            ));
        }
        if errors > 0 {
            let text = if errors == 1 { "1 error".to_owned() } else { format!("{errors} errors") };
            chip(ui, &text, widgets::error());
        } else if warnings > 0 {
            let text = if warnings == 1 { "1 warning".to_owned() } else { format!("{warnings} warnings") };
            chip(ui, &text, widgets::warning());
        }
    });
}

fn description_line(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::palette().weak));
    ui.add_space(theme::GAP_XL);
}

/// A chip: small text in `color` in a rounded outline of the same colour.
pub(crate) fn chip(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    let font = egui::FontId::proportional(theme::SMALL_SIZE);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = galley.size() + 2.0 * theme::CHIP_PADDING;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(u8::MAX),
            egui::Stroke::new(1.0_f32, color),
            egui::StrokeKind::Inside,
        );
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    resp
}

/// One option of [`quick_choice`].
#[derive(Debug, Clone)]
pub(crate) struct Choice<'a, T> {
    pub value: T,
    pub title: &'a str,
    pub description: &'a str,
}

/// The main decision of a page as large tiles side by side (they wrap on a narrow window): the
/// chosen one has a light outline. Returns the option clicked when it is not the chosen one.
/// `current` is `None` when none of them applies (e.g. a value only the text editor can set).
pub(crate) fn quick_choice<T: PartialEq + Clone>(
    ui: &mut Ui,
    choices: &[Choice<'_, T>],
    current: Option<&T>,
) -> Option<T> {
    quick_choice_with(ui, choices, current).0
}

/// [`quick_choice`] that a jump to one of `paths` (the settings it writes; search, problems)
/// scrolls to and highlights.
pub(crate) fn quick_choice_at<T: PartialEq + Clone>(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    paths: &[KeyPath],
    choices: &[Choice<'_, T>],
    current: Option<&T>,
) -> Option<T> {
    let (picked, resp) = quick_choice_with(ui, choices, current);
    for path in paths {
        ctx.take_highlight(path, &resp);
    }
    picked
}

/// [`quick_choice`] and the response of the whole row of tiles.
fn quick_choice_with<T: PartialEq + Clone>(
    ui: &mut Ui,
    choices: &[Choice<'_, T>],
    current: Option<&T>,
) -> (Option<T>, egui::Response) {
    let mut picked = None;
    let size = choice_size(ui, choices);
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(theme::TILE_GAP, theme::TILE_GAP);
        for c in choices {
            let selected = current == Some(&c.value);
            if choice_tile(ui, size, c.title, c.description, selected).clicked() && !selected {
                picked = Some(c.value.clone());
            }
        }
    });
    ui.add_space(theme::GAP_XL);
    (picked, row.response)
}

/// The size of every tile of a row of quick choices: the available width shared out (between
/// [`theme::CHOICE_WIDTH`] and [`theme::CHOICE_MAX_WIDTH`] per tile; narrower rows wrap) and
/// high enough for the tallest title and description, so that no description is cut off.
fn choice_size<T>(ui: &Ui, choices: &[Choice<'_, T>]) -> Vec2 {
    let n = choices.len().max(1) as f32;
    let shared = (ui.available_width() - theme::TILE_GAP * (n - 1.0)) / n;
    // Whole points with a little room: egui rounds the tiles to the pixel grid, and tiles that
    // fill the row exactly would push the last one onto a row of its own (P6v17-M1).
    let width = (shared - 0.5).floor().clamp(theme::CHOICE_WIDTH, theme::CHOICE_MAX_WIDTH);
    let inner = width - 2.0 * theme::TILE_PADDING.x;
    let text = choices
        .iter()
        .map(|c| {
            let (title, description) = choice_text(ui, c.title, c.description, inner);
            title.size().y + theme::GAP_S + description.size().y
        })
        .fold(0.0_f32, f32::max);
    vec2(width, (text + 2.0 * theme::TILE_PADDING.y).ceil().max(theme::CHOICE_HEIGHT))
}

/// The title and the description of a quick-choice tile, laid out `width` wide.
fn choice_text(ui: &Ui, title: &str, description: &str, width: f32) -> (Arc<egui::Galley>, Arc<egui::Galley>) {
    let p = theme::palette();
    let painter = ui.painter();
    let title_font = egui::FontId::new(theme::BODY_SIZE, theme::title_family(ui));
    let title = painter.layout(title.to_owned(), title_font, p.text, width);
    let description =
        painter.layout(description.to_owned(), egui::FontId::proportional(theme::SMALL_SIZE), p.weak, width);
    (title, description)
}

/// One tile of [`quick_choice`], `size` large (see [`choice_size`]).
fn choice_tile(ui: &mut Ui, size: Vec2, title: &str, description: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, selected, title));
    if ui.is_rect_visible(rect) {
        let theme = theme::theme_of(ui.visuals());
        let (p, f) = (theme::of(theme), theme::form_of(theme));
        let hovered = resp.hovered() && enabled;
        // Latinum Glas: a card of white at 4 %, the chosen one a step lighter with a 2 px white
        // outline.
        let fill = if selected {
            p.selected
        } else if hovered {
            p.surface_hover
        } else {
            p.surface
        };
        let edge = if selected {
            egui::Stroke::new(theme::SELECTED_WIDTH, p.accent_fg)
        } else if hovered {
            egui::Stroke::new(1.0_f32, f.border)
        } else {
            egui::Stroke::new(1.0_f32, p.border)
        };
        let painter = ui.painter();
        painter.rect(rect, theme::RADIUS_CARD, fill, edge, egui::StrokeKind::Inside);
        let inner = rect.shrink2(theme::TILE_PADDING);
        let (title, description) = choice_text(ui, title, description, inner.width());
        let title_height = title.size().y;
        painter.galley(inner.left_top(), title, p.text);
        painter.galley(pos2(inner.left(), inner.top() + title_height + theme::GAP_S), description, p.weak);
        focus_ring(ui, &resp);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tile that opens the subpage `sub` of `page`: its icon, title, the summary of its values
/// and, when the subpage has problems, their number. Returns the response of the tile.
pub(crate) fn open_tile(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    page: Page,
    sub: Sub,
    icon: Icon,
    title: &str,
    summary: &[Part],
) -> egui::Response {
    let marker = problem_marker(ctx, page, &sub);
    let resp = tile(ui, icon, title, summary, marker, None).0;
    if resp.clicked() {
        ctx.state.sub = Some(sub);
    }
    resp
}

/// A tile for an on/off setting at `path`: the switch at its right end. With `sub`, the tile
/// also opens that subpage (the switch switches, the rest of the tile opens); without, a click
/// anywhere switches.
#[allow(clippy::too_many_arguments)]
pub(crate) fn switch_tile(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    page: Page,
    path: &KeyPath,
    sub: Option<Sub>,
    icon: Icon,
    title: &str,
    summary: &[Part],
) -> egui::Response {
    let on = ctx.doc.effective_value(path).and_then(Value::as_bool).unwrap_or(false);
    let locked = ctx.locked(path);
    let marker = sub.as_ref().and_then(|s| problem_marker(ctx, page, s));
    let switch = Some(SwitchSpec { on, enabled: !locked, opens: sub.is_some() });
    let (resp, switched) = tile(ui, icon, title, summary, marker, switch);
    ctx.take_highlight(path, &resp);
    if switched || (sub.is_none() && resp.clicked() && !locked) {
        ctx.set(path, Value::Boolean(!on));
    } else if resp.clicked()
        && let Some(sub) = sub
    {
        ctx.state.sub = Some(sub);
    }
    resp
}

/// The worst problem of a subpage and how many there are.
fn problem_marker(ctx: &Ctx<'_>, page: Page, sub: &Sub) -> Option<(Severity, usize)> {
    match problems(ctx, page, Some(sub)) {
        (0, 0) => None,
        (0, w) => Some((Severity::Warning, w)),
        (e, _) => Some((Severity::Error, e)),
    }
}

/// The switch of a [`tile`].
#[derive(Debug, Clone, Copy)]
struct SwitchSpec {
    on: bool,
    enabled: bool,
    /// The tile opens a subpage as well (it keeps its chevron).
    opens: bool,
}

/// A tile: a full-width row with an icon, the title, the summary below it and a chevron (or a
/// switch). Returns the response of the tile and whether the switch was clicked.
fn tile(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    summary: &[Part],
    marker: Option<(Severity, usize)>,
    switch: Option<SwitchSpec>,
) -> (egui::Response, bool) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, theme::TILE_HEIGHT), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, title));
    let mut switched = false;
    // The switch sits on top of the tile (added after it, it gets the click).
    let switch_rect = switch.map(|_| {
        let right = rect.right() - theme::TILE_PADDING.x - if switch.is_some_and(|s| s.opens) { 22.0 } else { 0.0 };
        egui::Rect::from_min_size(
            pos2(right - theme::SWITCH_SIZE.x, rect.center().y - theme::SWITCH_SIZE.y / 2.0),
            theme::SWITCH_SIZE,
        )
    });
    let switch_resp = switch_rect.zip(switch).map(|(r, spec)| {
        let id = resp.id.with("switch");
        let sense = if spec.enabled { Sense::click() } else { Sense::hover() };
        let sr = ui.interact(r, id, sense);
        sr.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, spec.enabled, spec.on, title));
        if sr.clicked() {
            switched = true;
        }
        (sr, spec)
    });
    if ui.is_rect_visible(rect) {
        let p = theme::palette();
        let hovered = enabled && (resp.hovered() || switch_resp.as_ref().is_some_and(|(r, _)| r.hovered()));
        let painter = ui.painter();
        // Latinum Glas: white at 4 % with an edge of 10 %, a step lighter under the pointer.
        let fill = if hovered { p.surface_hover } else { p.surface };
        let edge_color = if hovered { theme::form_of(theme::theme_of(ui.visuals())).border } else { p.border };
        painter.rect(rect, theme::RADIUS_CARD, fill, egui::Stroke::new(1.0_f32, edge_color), egui::StrokeKind::Inside);
        // The icon in a square of its own.
        let icon_rect = egui::Rect::from_min_size(
            pos2(rect.left() + theme::TILE_PADDING.x, rect.center().y - theme::TILE_ICON / 2.0),
            vec2(theme::TILE_ICON, theme::TILE_ICON),
        );
        painter.rect_filled(icon_rect, theme::RADIUS_CARD, p.raised);
        let symbol_rect = egui::Rect::from_center_size(icon_rect.center(), Vec2::splat(theme::TILE_ICON_SIZE));
        icons::paint(painter, symbol_rect, icon.symbol(), p.weak);
        let text_left = icon_rect.right() + theme::TILE_PADDING.x;
        let mut right = rect.right() - theme::TILE_PADDING.x;
        let opens = switch.is_none_or(|s| s.opens);
        if opens {
            paint_chevron_right(painter, pos2(right - 4.0, rect.center().y), if hovered { p.text } else { p.weak });
            right -= 22.0;
        }
        if let Some((sr, spec)) = &switch_resp {
            paint_switch(ui, sr, sr.rect, spec.on, spec.enabled);
            right = sr.rect.left() - theme::GAP_L;
        }
        if let Some((severity, n)) = marker {
            let color = widgets::severity_color(severity);
            let galley = painter.layout_no_wrap(n.to_string(), egui::FontId::proportional(theme::SMALL_SIZE), color);
            let pos = pos2(right - galley.size().x, rect.center().y - galley.size().y / 2.0);
            let sign = egui::Rect::from_center_size(
                pos2(pos.x - theme::GAP_XS - icons::SIZE_SMALL / 2.0, rect.center().y),
                Vec2::splat(icons::SIZE_SMALL),
            );
            icons::paint(painter, sign, icons::severity_symbol(severity), color);
            right = sign.left() - theme::GAP_L;
            painter.galley(pos, galley, color);
        }
        let text_width = (right - text_left).max(40.0);
        let title_font = egui::FontId::proportional(theme::TILE_TITLE_SIZE);
        let mut title_job = egui::text::LayoutJob::simple_singleline(title.to_owned(), title_font, p.text);
        title_job.wrap.max_width = text_width;
        title_job.wrap.max_rows = 1;
        title_job.wrap.overflow_character = Some('…');
        let title_galley = painter.layout_job(title_job);
        let summary_galley = (!summary.is_empty()).then(|| painter.layout_job(summary_job(summary, text_width)));
        let total = title_galley.size().y + summary_galley.as_ref().map_or(0.0, |g| g.size().y + theme::GAP_XS);
        let top = rect.center().y - total / 2.0;
        let title_height = title_galley.size().y;
        painter.galley(pos2(text_left, top), title_galley, p.text);
        if let Some(g) = summary_galley {
            painter.galley(pos2(text_left, top + title_height + theme::GAP_XS), g, p.weak);
        }
        focus_ring(ui, &resp);
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    (resp, switched)
}

/// The summary of a tile in one line: the parts joined by " · ", parts that are not set in grey
/// italics, cut with "…" at `width`.
fn summary_job(parts: &[Part], width: f32) -> egui::text::LayoutJob {
    let p = theme::palette();
    let font = egui::FontId::proportional(theme::SMALL_SIZE);
    let mut job = egui::text::LayoutJob::default();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            job.append(s::SUMMARY_SEPARATOR, 0.0, egui::TextFormat::simple(font.clone(), p.weak));
        }
        if let Some((sign, color)) = part.sign {
            job.append(&format!("{sign} "), 0.0, egui::TextFormat::simple(font.clone(), color));
        }
        let format = if part.unset {
            egui::TextFormat { font_id: font.clone(), color: p.unset, italics: true, ..Default::default() }
        } else {
            egui::TextFormat::simple(font.clone(), p.weak)
        };
        job.append(&part.text, 0.0, format);
    }
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    job
}

/// A chevron that points right (the tile opens a subpage).
fn paint_chevron_right(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let rect = egui::Rect::from_center_size(center, Vec2::splat(icons::SIZE));
    icons::paint(painter, rect, Symbol::ChevronRight, color);
}

/// A switch for an on/off value; the response is changed when it was switched.
pub(crate) fn switch(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(theme::SWITCH_SIZE.x, theme::INPUT_HEIGHT), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (value, enabled) = (*on, ui.is_enabled());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, value, ""));
    if ui.is_rect_visible(rect) {
        let track = egui::Rect::from_center_size(rect.center(), theme::SWITCH_SIZE);
        paint_switch(ui, &resp, track, value, enabled);
    }
    resp
}

/// Draws a switch into `rect` (the pointer and focus state from `resp`): on, a white track
/// with a dark knob of 12 px at the right; off, a track outlined in the strong line colour with
/// a grey knob of 10 px at the left (Latinum Glas).
fn paint_switch(ui: &Ui, resp: &egui::Response, rect: egui::Rect, on: bool, enabled: bool) {
    let p = theme::palette();
    let how_on = ui.ctx().animate_bool_responsive(resp.id.with("on"), on);
    let radius = rect.height() / 2.0;
    let painter = ui.painter();
    let hovered = resp.hovered() && enabled;
    let alpha = if enabled { 1.0 } else { 0.5 };
    if on {
        painter.rect_filled(rect, egui::CornerRadius::same(u8::MAX), p.accent.gamma_multiply(alpha));
    } else {
        let edge = if hovered { p.weak } else { p.border_strong };
        painter.rect(
            rect,
            egui::CornerRadius::same(u8::MAX),
            Color32::TRANSPARENT,
            egui::Stroke::new(1.0_f32, edge.gamma_multiply(alpha)),
            egui::StrokeKind::Inside,
        );
    }
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
    let knob = if on { p.on_accent } else { p.weak };
    let knob_radius = egui::lerp((radius - 4.0)..=(radius - 3.0), how_on);
    painter.circle_filled(pos2(x, rect.center().y), knob_radius, knob.gamma_multiply(alpha));
    if resp.has_focus() {
        let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
        painter.rect_stroke(
            rect.expand(theme::FOCUS_GAP),
            egui::CornerRadius::same(u8::MAX),
            stroke,
            egui::StrokeKind::Outside,
        );
    }
}

/// The keyboard focus outline around a tile.
fn focus_ring(ui: &Ui, resp: &egui::Response) {
    if resp.has_focus() {
        let p = theme::palette();
        let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
        ui.painter().rect_stroke(
            resp.rect.expand(theme::FOCUS_GAP),
            theme::RADIUS_CARD + 1,
            stroke,
            egui::StrokeKind::Outside,
        );
    }
}

/// A list of tiles with the gap between them.
pub(crate) fn tiles<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = theme::TILE_GAP;
            body(ui)
        })
        .inner;
    ui.add_space(theme::GAP_XL);
    r
}

/// A section of a subpage: a strong title, an optional line of explanation and the rows in a
/// card below it.
pub(crate) fn section<R>(ui: &mut Ui, title: &str, intro: Option<&str>, body: impl FnOnce(&mut Ui) -> R) -> R {
    section_title(ui, None, title, intro);
    card(ui, body)
}

/// [`section`] that a jump to `path` (search, problems) scrolls to.
pub(crate) fn section_at<R>(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    title: &str,
    intro: Option<&str>,
    body: impl FnOnce(&mut Ui, &mut Ctx<'_>) -> R,
) -> R {
    section_title(ui, Some((ctx, path)), title, intro);
    card(ui, |ui| body(ui, ctx))
}

/// The title of a section: semibold in the section size, with an optional explanation below.
pub(crate) fn section_title(ui: &mut Ui, at: Option<(&mut Ctx<'_>, &KeyPath)>, title: &str, intro: Option<&str>) {
    ui.add_space(theme::GROUP_GAP);
    let resp = ui.label(RichText::new(title).strong().size(theme::SECTION_SIZE).family(theme::title_family(ui)));
    if let Some((ctx, path)) = at {
        ctx.take_highlight(path, &resp);
    }
    if let Some(t) = intro {
        ui.label(RichText::new(t).size(theme::SMALL_SIZE).color(theme::palette().weak));
    }
    ui.add_space(theme::GAP_S);
}

/// A card: the rows of a section on white at 4 % with a fine edge (8 %) and corners of 8 px.
pub(crate) fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let p = theme::palette();
    egui::Frame::new()
        .fill(p.surface)
        .stroke(egui::Stroke::new(1.0_f32, p.border_fine))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(theme::SECTION_MARGIN)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Cut at the card's inner edge (P9v22-N3): the help lines of the rows reach up to the
            // clip rect, so in a clipped column (the widgets tab) the card would otherwise grow
            // by its margin past the column.
            let mut clip = ui.clip_rect();
            clip.max.x = clip.max.x.min(ui.max_rect().right());
            ui.set_clip_rect(clip);
            body(ui)
        })
        .inner
}

/// A link: underlined, in the link colour, with an arrow after it. Returns its response.
pub(crate) fn link(ui: &mut Ui, text: &str) -> egui::Response {
    let p = theme::palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_XS;
        let label =
            egui::Label::new(RichText::new(text).color(p.link).underline()).sense(Sense::click()).selectable(false);
        let text_resp = ui.add(label);
        // The arrow after the text belongs to the link.
        let (arrow_rect, arrow) = ui.allocate_exact_size(Vec2::splat(icons::SIZE_SMALL), Sense::click());
        let resp = text_resp.union(arrow);
        let hovered = resp.hovered();
        if hovered {
            let r = text_resp.rect;
            ui.painter().hline(r.x_range(), r.bottom() - 1.0, egui::Stroke::new(1.0_f32, p.text));
        }
        if ui.is_rect_visible(arrow_rect) {
            icons::paint(ui.painter(), arrow_rect, Symbol::ArrowRight, if hovered { p.text } else { p.link });
        }
        resp
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The tile "More options" at the end of a page: opens the subpage with the rarely changed
/// settings.
pub(crate) fn more_tile(ui: &mut Ui, ctx: &mut Ctx<'_>, page: Page, sub: Sub, summary: &str) -> egui::Response {
    open_tile(ui, ctx, page, sub, Icon::More, s::MORE_OPTIONS, &[Part::set(summary)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_support::{drawn_texts, filled_rects, shapes, themed};

    /// A frame `width` points wide.
    fn wide_frame(egui_ctx: &egui::Context, width: f32, body: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let mut body = body;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 800.0))),
            ..egui::RawInput::default()
        };
        egui_ctx.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| body(ui));
        })
    }

    /// The quick-choice tiles share a wide row (up to their largest width) and keep their
    /// smallest width on a narrow one, and every description is shown whole: the tiles grow in
    /// height instead of cutting it off.
    #[test]
    fn quick_choices_share_the_row_and_show_whole_descriptions() {
        let long = "Every monitor renders its part of one picture: the scene continues across the bezels and the \
                    parallax follows the whole desktop, also on monitors of other sizes.";
        let choices = [
            Choice { value: 0, title: "Off", description: "No animated wallpaper." },
            Choice { value: 1, title: "One per monitor", description: "Every monitor shows a complete picture." },
            Choice { value: 2, title: "One canvas over the desktop", description: long },
            Choice { value: 3, title: "One window over all monitors", description: "The original span mode." },
        ];
        let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let egui_ctx = themed(egui::Theme::Dark);
        for (width, expected) in [(2000.0, theme::CHOICE_MAX_WIDTH), (420.0, theme::CHOICE_WIDTH)] {
            let mut size = Vec2::ZERO;
            let mut out = wide_frame(&egui_ctx, width, |ui| size = choice_size(ui, &choices));
            assert!((size.x - expected).abs() < 0.01, "{width}: {size:?}");
            assert!(size.y >= theme::CHOICE_HEIGHT, "{width}: {size:?}");
            for _ in 0..2 {
                out = wide_frame(&egui_ctx, width, |ui| {
                    let _ = quick_choice_with(ui, &choices, Some(&1));
                });
            }
            let texts = drawn_texts(&out);
            let shown = texts.iter().find(|(t, _, _)| words(t) == words(long));
            let Some((_, _, rect)) = shown else { panic!("{width}: the whole description is drawn: {texts:?}") };
            assert!(!texts.iter().any(|(t, _, _)| t.contains('\u{2026}')), "{width}: nothing is cut off");
            // The description ends inside its tile.
            let tiles: Vec<egui::Rect> = filled_rects(&shapes(&out))
                .into_iter()
                .map(|(r, _)| r)
                .filter(|r| (r.width() - size.x).abs() < 0.5)
                .collect();
            assert!(tiles.iter().any(|t| t.expand(0.5).contains_rect(*rect)), "{width}: {rect:?} in one of {tiles:?}");
        }
    }

    /// Every icon has a symbol whose path data is valid: it parses and stays inside the 24-unit
    /// grid, so that no tile shows an empty or broken picture.
    #[test]
    fn icons_have_valid_paths() {
        for icon in Icon::ALL {
            let strokes = icons::strokes(icon.symbol()).unwrap_or_else(|e| panic!("{icon:?}: {e}"));
            assert!(!strokes.is_empty(), "{icon:?} draws something");
            for p in strokes.iter().flat_map(|s| &s.points) {
                assert!((0.0..=24.0).contains(&p.x) && (0.0..=24.0).contains(&p.y), "{icon:?}: {p:?}");
            }
        }
    }

    #[test]
    fn summary_marks_unset_parts() {
        let job = summary_job(&[Part::set("8 px between windows"), Part::unset("edge not set")], 400.0);
        assert_eq!(job.text, "8 px between windows · edge not set");
        assert!(job.sections.iter().any(|s| s.format.italics), "unset parts are italic");
        assert_eq!(job.sections.iter().filter(|s| s.format.italics).count(), 1);
        let job = summary_job(&[Part::set("WLED"), Part::status("●", Color32::RED, "Not found")], 400.0);
        assert_eq!(job.text, "WLED · ● Not found");
        assert!(job.sections.iter().any(|s| s.format.color == Color32::RED), "the sign in its colour");
    }
}

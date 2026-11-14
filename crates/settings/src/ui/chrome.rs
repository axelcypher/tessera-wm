//! The window around the pages: the title bar (app icon, the areas as tabs, the search, the
//! running status and, with the custom title bar, the window buttons), the row of page tabs with
//! Undo, Redo, Save and the ⋯ menu, and the status line of problems at the bottom.
//!
//! On Windows the title bar replaces the caption of the window ([`crate::platform::titlebar`]):
//! every frame it tells the window where its interactive parts and the maximize button are, so
//! that the empty parts drag the window and the maximize button shows the snap layouts. Without
//! it (other systems, or when subclassing failed) the window keeps its normal title bar and the
//! row shows no window buttons.

use eframe::egui::{self, Color32, RichText, Sense, Ui, pos2, vec2};

use crate::document::Origin;
use crate::raw_text::PendingText;
use crate::strings as s;
use crate::validation::Severity;
use crate::worker::{Job, ReadReason};

use super::pages::{Area, Page};
use super::widgets::{self, Action};
use super::{App, Dialog, search, theme};

/// What the window buttons of the title bar need from the custom title bar.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FrameState {
    /// The custom title bar is active (otherwise Windows draws its own title bar).
    pub custom: bool,
    pub maximized: bool,
    /// The pointer is on the maximize button (Windows tells the custom title bar).
    pub max_hovered: bool,
    pub max_pressed: bool,
}

/// The parts of the title bar measured in this frame, in points.
#[derive(Debug, Clone, Default)]
pub(crate) struct TitleBarRects {
    pub height: f32,
    pub max_button: Option<egui::Rect>,
    pub interactive: Vec<egui::Rect>,
}

/// The custom title bar for the window of `cc` (Windows only; `None` when the window handle is
/// not a Win32 one or subclassing failed: the window then keeps its Windows title bar).
#[cfg(windows)]
pub(super) fn install_title_bar(cc: &eframe::CreationContext<'_>) -> Option<crate::platform::titlebar::TitleBar> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = cc.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else { return None };
    let ctx = cc.egui_ctx.clone();
    crate::platform::titlebar::TitleBar::install(win32.hwnd.get(), std::sync::Arc::new(move || ctx.request_repaint()))
}

/// The parts of the title bar in physical pixels relative to the client area (egui's points
/// times the scale of the monitor the window is on).
pub(crate) fn title_bar_layout(rects: &TitleBarRects, pixels_per_point: f32) -> crate::platform::titlebar::Layout {
    use crate::platform::titlebar::{Layout, PxRect};
    #[allow(clippy::cast_possible_truncation)]
    let px = |v: f32| (v * pixels_per_point).round() as i32;
    let rect = |r: &egui::Rect| PxRect::new(px(r.left()), px(r.top()), px(r.right()), px(r.bottom()));
    Layout {
        height: px(rects.height),
        max_button: rects.max_button.as_ref().map(rect).unwrap_or_default(),
        interactive: rects.interactive.iter().map(rect).collect(),
    }
}

/// A window button of the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

impl App {
    /// The state of the custom title bar (without one, the window keeps the Windows title bar).
    pub(super) fn frame_state(&self) -> FrameState {
        #[cfg(windows)]
        if let Some(t) = &self.titlebar {
            let button = t.max_button();
            return FrameState {
                custom: true,
                maximized: t.is_maximized(),
                max_hovered: button.hovered,
                max_pressed: button.pressed,
            };
        }
        FrameState::default()
    }

    /// Tells the custom title bar where its parts are, in physical pixels: the empty parts drag
    /// the window, the maximize button shows the snap layouts.
    pub(super) fn report_title_bar(&self, ctx: &egui::Context, rects: &TitleBarRects) {
        #[cfg(windows)]
        if let Some(t) = &self.titlebar {
            t.set_layout(title_bar_layout(rects, ctx.pixels_per_point()));
        }
        #[cfg(not(windows))]
        let _ = (ctx, rects);
    }

    /// The title bar: icon, area tabs, then (from the right) window buttons, status and search.
    pub(super) fn title_bar(&mut self, ui: &mut Ui, frame: FrameState) -> TitleBarRects {
        let mut rects = TitleBarRects { height: ui.max_rect().height(), ..TitleBarRects::default() };
        let full = ui.max_rect();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_XS;
            ui.add_space(theme::GAP_XL);
            self.app_icon(ui);
            ui.add_space(theme::GAP_XL);
            let current = self.page.area();
            for area in Area::ALL {
                let marker = self.area_marker(area);
                let resp = area_tab(ui, area.title(), area == current, marker);
                rects.interactive.push(resp.rect);
                if resp.clicked() && area != current {
                    let target = self.last_page_of(area);
                    self.jump(target, None);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if frame.custom {
                    let close = window_button(ui, WindowButton::Close, frame);
                    rects.interactive.push(close.rect);
                    if close.clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    let max = window_button(ui, WindowButton::Maximize, frame);
                    rects.max_button = Some(max.rect);
                    let min = window_button(ui, WindowButton::Minimize, frame);
                    rects.interactive.push(min.rect);
                    if min.clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    ui.add_space(theme::GAP_L);
                } else {
                    ui.add_space(theme::GAP_XL);
                }
                ui.spacing_mut().item_spacing.x = theme::GAP_L;
                let status = self.status_button(ui);
                rects.interactive.push(status.rect);
                let search = self.search_field(ui);
                rects.interactive.push(search);
            });
        });
        // A faint line below the title bar.
        let p = theme::palette();
        ui.painter().hline(full.x_range(), full.bottom() - 0.5, egui::Stroke::new(1.0_f32, p.border));
        rects
    }

    /// The application icon at the left of the title bar (part of the draggable area).
    fn app_icon(&mut self, ui: &mut Ui) {
        let texture = self.icon_texture.get_or_insert_with(|| {
            let size = 32;
            let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &crate::icon::rgba(size));
            ui.ctx().load_texture("app-icon", image, egui::TextureOptions::LINEAR)
        });
        let size = vec2(18.0, 18.0);
        ui.add(egui::Image::new((texture.id(), size)).sense(Sense::hover()));
    }

    /// The page last shown of `area` (its first page the first time).
    fn last_page_of(&self, area: Area) -> Page {
        self.last_pages
            .iter()
            .copied()
            .find(|p| p.area() == area)
            .or_else(|| area.pages().first().copied())
            .unwrap_or(Page::General)
    }

    /// The worst finding on the pages of `area`.
    fn area_marker(&self, area: Area) -> Option<Color32> {
        let mut worst = None;
        for p in self.doc.problems().all() {
            if Page::for_path(&p.path).area() == area {
                if p.severity == Severity::Error {
                    return Some(widgets::error());
                }
                worst = Some(widgets::warning());
            }
        }
        worst
    }

    /// The search field and, while it has text, the matches in a list below it.
    fn search_field(&mut self, ui: &mut Ui) -> egui::Rect {
        let doc = &self.doc;
        let crumb = |e: &search::Entry| {
            let mut parts = vec![e.page.area().title().to_owned(), e.page.tab().to_owned()];
            if !e.target.is_root()
                && let Some(sub) = e.page.locate(&e.target, doc)
            {
                parts.push(e.page.sub_title(&sub, doc));
            }
            parts.join(" › ")
        };
        let (rect, chosen) = search::title_bar(ui, &mut self.state, &self.search_index, crumb);
        if let Some(found) = chosen {
            let target = (!found.target.is_root()).then_some(found.target);
            self.jump(found.page, target);
        }
        rect
    }

    /// Whether Tessera runs, as a small button: a menu with Start, Stop and the log folder.
    fn status_button(&mut self, ui: &mut Ui) -> egui::Response {
        let p = theme::palette();
        let running = self.live.running();
        let (dot, text, hint) = match &self.live.status {
            Some(crate::backend::ipc::DaemonStatus::Running { version }) => {
                (widgets::ok(), format!("{} {version}", s::STATUS_RUNNING), s::DAEMON_RUNNING.to_owned())
            }
            Some(crate::backend::ipc::DaemonStatus::NotRunning) => {
                let namespace = crate::backend::ipc::namespace_note();
                (p.weak, s::STATUS_STOPPED.to_owned(), format!("{}{namespace}", s::DAEMON_NOT_RUNNING))
            }
            Some(crate::backend::ipc::DaemonStatus::Unreachable(e)) => {
                (widgets::warning(), s::STATUS_UNREACHABLE.to_owned(), format!("{}: {e}", s::DAEMON_UNREACHABLE))
            }
            Some(crate::backend::ipc::DaemonStatus::Unknown) | None => {
                (p.weak, s::STATUS_CHECKING.to_owned(), s::DAEMON_UNKNOWN.to_owned())
            }
        };
        let font = egui::FontId::proportional(theme::SMALL_SIZE + 0.5);
        let galley = ui.painter().layout_no_wrap(text, font, p.text);
        let size = vec2(galley.size().x + 30.0, 26.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
            if resp.hovered() || open {
                painter.rect_filled(rect, theme::RADIUS, p.surface_hover);
            }
            painter.rect_stroke(rect, theme::RADIUS, egui::Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
            painter.circle_filled(pos2(rect.left() + 12.0, rect.center().y), 4.0, dot);
            painter.galley(pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
        }
        let resp = resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(theme::MENU_MIN_WIDTH);
            if ui.add_enabled(!running, egui::Button::new(s::START)).on_hover_text(s::START_HINT).clicked() {
                self.worker.send(Job::StartDaemon { config: self.config_arg.clone() });
                ui.close();
            }
            if ui.add_enabled(running, egui::Button::new(s::STOP)).on_hover_text(s::STOP_HINT).clicked() {
                self.worker.send(Job::StopDaemon);
                ui.close();
            }
            ui.separator();
            if ui.button(s::OPEN_LOGS).clicked() {
                self.state.actions.push(Action::OpenPath(crate::backend::config::log_dir()));
                ui.close();
            }
        });
        resp
    }

    /// The row of page tabs of the open area, and at its right Undo, Redo, the unsaved changes,
    /// Discard, Save and the ⋯ menu.
    pub(super) fn tab_row(&mut self, ui: &mut Ui, has_other: bool) {
        let full = ui.max_rect();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_XS;
            ui.add_space(theme::GAP_XL - theme::GAP_S);
            for &page in self.page.area().pages() {
                if page == Page::Other && !has_other {
                    continue;
                }
                let (errors, warnings) = self.page_counts(page);
                let count = match (errors, warnings) {
                    (0, 0) => None,
                    (0, w) => Some((w, widgets::warning())),
                    (e, _) => Some((e, widgets::error())),
                };
                let raw = page == Page::Advanced && self.raw.has_unapplied();
                let resp = page_tab(ui, page.tab(), page == self.page, count, raw);
                let resp = if raw { resp.on_hover_text(s::RAW_UNAPPLIED) } else { resp };
                if resp.clicked() {
                    if page == self.page {
                        self.state.sub = None;
                    } else {
                        self.jump(page, None);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(theme::GAP_XL - theme::GAP_S);
                self.more_menu(ui);
                self.save_controls(ui);
            });
        });
        let p = theme::palette();
        ui.painter().hline(full.x_range(), full.bottom() - 0.5, egui::Stroke::new(1.0_f32, p.border));
    }

    /// Save, Discard, the unsaved changes, Undo and Redo (from the right).
    fn save_controls(&mut self, ui: &mut Ui) {
        let typed = self.raw.has_unapplied();
        let dirty = self.doc.is_dirty();
        let errors = self.doc.problems().has_errors();
        let pending = typed || dirty || self.doc.origin() != Origin::Disk;
        ui.spacing_mut().item_spacing.x = theme::GAP_M;
        if pending || self.saving {
            // Typed text of the text editor is checked when saving (it may also fix the errors).
            let can_save = !self.saving && self.load_error.is_none() && (typed || (!errors && pending));
            let save = widgets::primary_button(ui, can_save, s::SAVE);
            let save =
                if errors { save.on_disabled_hover_text(s::SAVE_BLOCKED) } else { save.on_hover_text(s::SAVE_HINT) };
            if save.clicked() {
                let ctx = ui.ctx().clone();
                self.save(&ctx, PendingText::Include);
            }
            if self.saving {
                ui.spinner();
            }
            if (dirty || typed) && widgets::ghost_button(ui, s::DISCARD).on_hover_text(s::DISCARD_HINT).clicked() {
                self.worker.send(Job::Read { path: self.path.clone(), reason: ReadReason::Reload });
            }
        }
        if !self.doc.disk().exists() {
            ui.label(widgets::unset_text(s::NEW_FILE));
        } else if typed && !dirty {
            ui.label(RichText::new(s::UNSAVED).color(widgets::warning())).on_hover_text(s::RAW_UNAPPLIED);
        } else if dirty {
            let n = self.doc.changes().len();
            let text = if n == 1 { s::ONE_UNSAVED.to_owned() } else { format!("{n} unsaved") };
            ui.label(RichText::new(text).color(widgets::warning())).on_hover_text(format!("{n} changed value(s)"));
        }
        ui.add_space(theme::GAP_S);
        let (undo, redo) = self.doc.history();
        if ui.add_enabled(redo, egui::Button::new(s::REDO).frame(false)).on_hover_text(s::REDO_HINT).clicked() {
            self.doc.redo();
        }
        if ui.add_enabled(undo, egui::Button::new(s::UNDO).frame(false)).on_hover_text(s::UNDO_HINT).clicked() {
            self.doc.undo();
        }
    }

    /// The ⋯ menu: the configuration file, the folders, importing settings, reloading and quitting.
    fn more_menu(&mut self, ui: &mut Ui) {
        let resp = ui.add(egui::Button::new(RichText::new(s::MORE_MENU).size(theme::BODY_SIZE + 2.0)).frame(false));
        let resp = resp.on_hover_text(s::MORE_MENU_HINT);
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(theme::MENU_MIN_WIDTH + 40.0);
            let name = self
                .path
                .file_name()
                .map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned());
            ui.label(RichText::new(name).color(theme::palette().weak)).on_hover_text(format!(
                "{}\n{}",
                s::EDITED_FILE,
                self.path.display()
            ));
            ui.separator();
            if ui.button(s::OPEN_CONFIG_FOLDER).clicked() {
                let dir =
                    self.path.parent().map_or_else(crate::backend::config::config_dir, std::path::Path::to_path_buf);
                self.state.actions.push(Action::OpenPath(dir));
                ui.close();
            }
            if ui.button(s::OPEN_LOGS).clicked() {
                self.state.actions.push(Action::OpenPath(crate::backend::config::log_dir()));
                ui.close();
            }
            if ui.button(s::IMPORT_SETTINGS).on_hover_text(s::IMPORT_SETTINGS_HINT).clicked() {
                self.state.actions.push(Action::OpenImport);
                ui.close();
            }
            if ui.button(s::RELOAD_FROM_DISK).on_hover_text(s::RELOAD_FROM_DISK_HINT).clicked() {
                if self.doc.is_dirty() || self.raw.has_unapplied() {
                    self.dialog = Some(Dialog::ConfirmReload);
                } else {
                    self.reload_from_disk();
                }
                ui.close();
            }
            ui.separator();
            if ui.button(s::QUIT).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                ui.close();
            }
        });
    }
}

/// A tab of the title bar: the open area on a slightly lighter background, the others in
/// secondary text; a dot in the colour of the worst finding of the area.
fn area_tab(ui: &mut Ui, text: &str, open: bool, marker: Option<Color32>) -> egui::Response {
    let p = theme::palette();
    let font = egui::FontId::new(
        theme::BODY_SIZE,
        if open { theme::title_family(ui) } else { egui::FontFamily::Proportional },
    );
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, p.text);
    let size = vec2(galley.size().x + 24.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, open, text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if open || resp.hovered() {
            painter.rect_filled(rect, theme::RADIUS, p.surface_hover);
        }
        let color = if open || resp.hovered() { p.text } else { p.weak };
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        if let Some(c) = marker {
            painter.circle_filled(pos2(rect.right() - 7.0, rect.top() + 7.0), 3.0, c);
        }
        if resp.has_focus() {
            let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
            painter.rect_stroke(rect, theme::RADIUS, stroke, egui::StrokeKind::Inside);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tab of the page row: the open page in normal text, underlined in the accent colour; the
/// others in secondary text. `count` is the number of findings of the page in their colour.
fn page_tab(ui: &mut Ui, text: &str, open: bool, count: Option<(usize, Color32)>, mark: bool) -> egui::Response {
    let p = theme::palette();
    let font = egui::FontId::proportional(theme::BODY_SIZE);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), p.text);
    let badge = count.map(|(n, c)| {
        ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(theme::BADGE_SIZE), theme::text_on(c))
    });
    let badge_width =
        badge.as_ref().map_or(0.0, |g| g.size().x.max(g.size().y) + 2.0 * theme::PILL_PADDING.x - 4.0 + theme::GAP_S);
    let mark_width = if mark { 12.0 } else { 0.0 };
    let size = vec2(galley.size().x + badge_width + mark_width + 20.0, ui.max_rect().height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, open, text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let color = if open || resp.hovered() { p.text } else { p.weak };
        let text_pos = pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
        let text_right = text_pos.x + galley.size().x;
        painter.galley(text_pos, galley, color);
        let mut x = text_right + theme::GAP_S;
        if let (Some(g), Some((_, fill))) = (badge, count) {
            let size = g.size() + vec2(2.0 * theme::PILL_PADDING.x - 4.0, 2.0);
            let size = vec2(size.x.max(size.y), size.y);
            let pill = egui::Rect::from_min_size(pos2(x, rect.center().y - size.y / 2.0), size);
            painter.rect_filled(pill, egui::CornerRadius::same(u8::MAX), fill);
            painter.galley(pill.center() - g.size() / 2.0, g, theme::text_on(fill));
            x = pill.right() + theme::GAP_S;
        }
        if mark {
            painter.circle_filled(pos2(x + 3.0, rect.center().y), 3.0, widgets::warning());
        }
        if open {
            let y = rect.bottom() - theme::TAB_UNDERLINE / 2.0 - 0.5;
            let x_range = egui::Rangef::new(rect.left() + 6.0, rect.right() - 6.0);
            painter.hline(x_range, y, egui::Stroke::new(theme::TAB_UNDERLINE, p.accent_fg));
        } else if resp.hovered() {
            let y = rect.bottom() - theme::TAB_UNDERLINE / 2.0 - 0.5;
            let x_range = egui::Rangef::new(rect.left() + 6.0, rect.right() - 6.0);
            painter.hline(x_range, y, egui::Stroke::new(theme::TAB_UNDERLINE, p.border_strong));
        }
        if resp.has_focus() {
            let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
            painter.rect_stroke(rect.shrink(3.0), theme::RADIUS, stroke, egui::StrokeKind::Inside);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A window button (minimize, maximize/restore, close) as Windows 11 draws them: a thin glyph,
/// a light background under the pointer, red for close. The maximize button's pointer state
/// comes from Windows (it is part of the non-client area so that the snap layouts show).
fn window_button(ui: &mut Ui, button: WindowButton, frame: FrameState) -> egui::Response {
    let p = theme::palette();
    let size = vec2(theme::WINDOW_BUTTON_WIDTH, ui.max_rect().height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let label = match button {
        WindowButton::Minimize => s::WINDOW_MINIMIZE,
        WindowButton::Maximize if frame.maximized => s::WINDOW_RESTORE,
        WindowButton::Maximize => s::WINDOW_MAXIMIZE,
        WindowButton::Close => s::WINDOW_CLOSE,
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if ui.is_rect_visible(rect) {
        let (hovered, pressed) = match button {
            WindowButton::Maximize => (frame.max_hovered, frame.max_pressed),
            _ => (resp.hovered(), resp.is_pointer_button_down_on()),
        };
        let painter = ui.painter();
        let close = button == WindowButton::Close;
        let fill = match (close, hovered, pressed) {
            (true, true, false) => CLOSE_HOVER,
            (true, _, true) => CLOSE_PRESSED,
            (false, true, false) => p.surface_hover,
            (false, _, true) => p.border_strong,
            _ => Color32::TRANSPARENT,
        };
        painter.rect_filled(rect, 0, fill);
        let fg = if close && (hovered || pressed) { Color32::WHITE } else { p.text };
        let stroke = egui::Stroke::new(1.0_f32, fg);
        let c = rect.center();
        let h = 5.0;
        match button {
            WindowButton::Minimize => {
                painter.hline((c.x - h)..=(c.x + h), c.y, stroke);
            }
            WindowButton::Maximize if frame.maximized => {
                let back = egui::Rect::from_min_max(pos2(c.x - h + 2.0, c.y - h), pos2(c.x + h, c.y + h - 2.0));
                let front = egui::Rect::from_min_max(pos2(c.x - h, c.y - h + 2.0), pos2(c.x + h - 2.0, c.y + h));
                painter.rect_stroke(back, 1, stroke, egui::StrokeKind::Middle);
                painter.rect_filled(front, 1, if fill == Color32::TRANSPARENT { p.bg } else { fill });
                painter.rect_stroke(front, 1, stroke, egui::StrokeKind::Middle);
            }
            WindowButton::Maximize => {
                let r = egui::Rect::from_center_size(c, vec2(2.0 * h, 2.0 * h));
                painter.rect_stroke(r, 1, stroke, egui::StrokeKind::Middle);
            }
            WindowButton::Close => {
                painter.line_segment([pos2(c.x - h, c.y - h), pos2(c.x + h, c.y + h)], stroke);
                painter.line_segment([pos2(c.x - h, c.y + h), pos2(c.x + h, c.y - h)], stroke);
            }
        }
    }
    resp.on_hover_text(label)
}

/// The close button under the pointer and pressed (the colours Windows uses).
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);
const CLOSE_PRESSED: Color32 = Color32::from_rgb(0xb2, 0x27, 0x1a);

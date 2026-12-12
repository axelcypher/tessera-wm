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

use super::icons::{self, Symbol};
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

/// Gives the window of `cc` the acrylic backdrop where Windows allows it
/// ([`crate::platform::backdrop`]) and tells the theme whether the page is painted as a veil
/// over it ([`theme::set_glass`]). Returns whether the window has glass.
#[cfg(windows)]
pub(super) fn install_glass(cc: &eframe::CreationContext<'_>) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let hwnd = cc.window_handle().ok().and_then(|h| match h.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    });
    let glass = hwnd.is_some_and(crate::platform::backdrop::enable);
    theme::set_glass(&cc.egui_ctx, glass);
    glass
}

/// The parts of the title bar in physical pixels relative to the client area (egui's points
/// times the scale of the monitor the window is on).
#[cfg_attr(not(windows), allow(dead_code))]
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
            ui.spacing_mut().item_spacing.x = theme::GAP_XL;
            // The first widget gets no item spacing before it: the icon starts at the edge of
            // the page content.
            ui.add_space(theme::EDGE);
            self.app_icon(ui);
            ui.add_space(theme::GAP_XS);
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
                    if max.clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!frame.maximized));
                    }
                    let min = window_button(ui, WindowButton::Minimize, frame);
                    rects.interactive.push(min.rect);
                    if min.clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    ui.add_space(theme::GAP_L);
                } else {
                    ui.add_space(theme::EDGE);
                }
                ui.spacing_mut().item_spacing.x = theme::GAP_L;
                let status = self.status_button(ui);
                rects.interactive.push(status.rect);
                let search = self.search_field(ui);
                rects.interactive.push(search);
            });
        });
        // A fine line below the title bar.
        let p = theme::palette();
        ui.painter().hline(full.x_range(), full.bottom() - 0.5, egui::Stroke::new(1.0_f32, p.border_fine));
        rects
    }

    /// The application icon at the left of the title bar (part of the draggable area).
    fn app_icon(&mut self, ui: &mut Ui) {
        // The white lines in physical pixels (sharp at the scale of the first frame), tinted
        // with the text colour of the theme.
        let texture = self.icon_texture.get_or_insert_with(|| {
            let size = (theme::APP_ICON_SIZE * ui.ctx().pixels_per_point()).round().max(theme::APP_ICON_SIZE) as usize;
            let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &crate::icon::rgba(size));
            ui.ctx().load_texture("app-icon", image, egui::TextureOptions::LINEAR)
        });
        let size = vec2(theme::APP_ICON_SIZE, theme::APP_ICON_SIZE);
        ui.add(egui::Image::new((texture.id(), size)).tint(theme::palette().text).sense(Sense::hover()));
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
        let font = egui::FontId::proportional(theme::BODY_SIZE);
        let galley = ui.painter().layout_no_wrap(text, font, p.text);
        // The chevron after the text says that the button opens a menu.
        let size = vec2(galley.size().x + 30.0 + icons::SIZE_SMALL, theme::INPUT_HEIGHT);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            // A button without a fill (Latinum Glas: `btn g`), white at 12 % under the pointer.
            let painter = ui.painter();
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
            if resp.hovered() || open {
                painter.rect_filled(rect, theme::RADIUS, p.surface_hover);
            }
            painter.circle_filled(pos2(rect.left() + 12.0, rect.center().y), 4.0, dot);
            let chevron = egui::Rect::from_center_size(
                pos2(rect.right() - 8.0 - icons::SIZE_SMALL / 2.0, rect.center().y),
                egui::Vec2::splat(icons::SIZE_SMALL),
            );
            icons::paint(painter, chevron, Symbol::ChevronDown, p.weak);
            painter.galley(pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
        }
        let resp = resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(theme::MENU_MIN_WIDTH);
            if icons::button(ui, !running, Symbol::Play, s::START, false).on_hover_text(s::START_HINT).clicked() {
                self.worker.send(Job::StartDaemon { config: self.config_arg.clone() });
                ui.close();
            }
            if icons::button(ui, running, Symbol::Square, s::STOP, false).on_hover_text(s::STOP_HINT).clicked() {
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
            ui.add_space(theme::EDGE - theme::GAP_S);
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
                ui.add_space(theme::EDGE - theme::GAP_S);
                self.more_menu(ui);
                self.save_controls(ui);
            });
        });
        let p = theme::palette();
        ui.painter().hline(full.x_range(), full.bottom() - 0.5, egui::Stroke::new(1.0_f32, p.border_fine));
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
        if icons::icon_button(ui, redo, Symbol::Redo2, s::REDO_HINT, icons::SIZE, false).clicked() {
            self.doc.redo();
        }
        if icons::icon_button(ui, undo, Symbol::Undo2, s::UNDO_HINT, icons::SIZE, false).clicked() {
            self.doc.undo();
        }
    }

    /// The ⋯ menu: the configuration file, the folders, importing settings, reloading and quitting.
    fn more_menu(&mut self, ui: &mut Ui) {
        let resp = icons::icon_button(ui, true, Symbol::Ellipsis, s::MORE_MENU_HINT, icons::SIZE, false);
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

/// A tab of the title bar (Latinum Glas): the open area semibold in normal text, underlined in
/// the accent colour over the whole height of the bar; the others in secondary text, underlined
/// in the strong line colour under the pointer; a dot in the colour of the worst finding of the
/// area.
fn area_tab(ui: &mut Ui, text: &str, open: bool, marker: Option<Color32>) -> egui::Response {
    let p = theme::palette();
    let font = egui::FontId::new(
        theme::BODY_SIZE,
        if open { theme::title_family(ui) } else { egui::FontFamily::Proportional },
    );
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, p.text);
    let marker_width = if marker.is_some() { 8.0 } else { 0.0 };
    let size = vec2(galley.size().x + 4.0 + marker_width, ui.max_rect().height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, open, text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let color = if open || resp.hovered() { p.text } else { p.weak };
        let text_pos = pos2(rect.left() + 2.0, rect.center().y - galley.size().y / 2.0);
        let text_right = text_pos.x + galley.size().x;
        painter.galley(text_pos, galley, color);
        if let Some(c) = marker {
            painter.circle_filled(pos2(text_right + 5.0, rect.center().y - 5.0), 3.0, c);
        }
        let underline = if open { Some(p.accent_fg) } else { resp.hovered().then_some(p.border_strong) };
        if let Some(c) = underline {
            let y = rect.bottom() - theme::TAB_UNDERLINE / 2.0;
            painter.hline(rect.x_range(), y, egui::Stroke::new(theme::TAB_UNDERLINE, c));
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
    let font = egui::FontId::new(
        theme::BODY_SIZE,
        if open { theme::title_family(ui) } else { egui::FontFamily::Proportional },
    );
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
            let x_range = egui::Rangef::new(rect.left() + 10.0, rect.right() - 10.0);
            painter.hline(x_range, y, egui::Stroke::new(theme::TAB_UNDERLINE, p.accent_fg));
        } else if resp.hovered() {
            let y = rect.bottom() - theme::TAB_UNDERLINE / 2.0 - 0.5;
            let x_range = egui::Rangef::new(rect.left() + 10.0, rect.right() - 10.0);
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
            (false, _, true) => p.pressed,
            _ => Color32::TRANSPARENT,
        };
        painter.rect_filled(rect, 0, fill);
        let fg = if close && (hovered || pressed) {
            Color32::WHITE
        } else if hovered || pressed {
            p.text
        } else {
            p.weak
        };
        let symbol = match button {
            WindowButton::Minimize => Symbol::Minus,
            WindowButton::Maximize if frame.maximized => Symbol::Copy,
            WindowButton::Maximize => Symbol::Square,
            WindowButton::Close => Symbol::X,
        };
        icons::paint(painter, egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(icons::SIZE)), symbol, fg);
    }
    resp.on_hover_text(label)
}

/// The close button under the pointer and pressed (the colours Windows uses).
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);
const CLOSE_PRESSED: Color32 = Color32::from_rgb(0xb2, 0x27, 0x1a);

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use eframe::egui;
    use tessera_common::autostart::{MemoryRunKey, Target};

    use super::*;
    use crate::autostart::Autostart;
    use crate::backend::config::{Layers, schema_json};
    use crate::document::Document;
    use crate::platform::titlebar::{Hit, hit_test};
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};
    use crate::ui::Startup;
    use crate::ui::pages::Sub;
    use crate::ui::test_support as t;

    fn app(ctx: &egui::Context, text: &str) -> App {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        // Never written: nothing is saved, the file name is unique to the test.
        let path = std::env::temp_dir().join(format!("tessera-settings-chrome-{}-{n}.toml", std::process::id()));
        let disk = DiskState {
            path: path.clone(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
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

    /// One frame of the title bar and the page row (as `App::update` lays them out); the parts of
    /// the title bar and the texts drawn.
    fn chrome(
        app: &mut App,
        ctx: &egui::Context,
        frame: FrameState,
        events: Vec<egui::Event>,
    ) -> (TitleBarRects, Vec<String>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
            events,
            ..egui::RawInput::default()
        };
        let mut rects = TitleBarRects::default();
        let out = ctx.run(input, |c| {
            theme::follow(c);
            let bar = egui::Frame::new().fill(theme::page_fill());
            rects = egui::TopBottomPanel::top("title-bar")
                .frame(bar)
                .exact_height(theme::TITLE_BAR_HEIGHT)
                .show_separator_line(false)
                .show(c, |ui| app.title_bar(ui, frame))
                .inner;
            egui::TopBottomPanel::top("page-tabs")
                .frame(bar)
                .exact_height(theme::TAB_ROW_HEIGHT)
                .show_separator_line(false)
                .show(c, |ui| app.tab_row(ui, false));
            egui::CentralPanel::default().show(c, |_| {});
        });
        app.process_actions(ctx);
        let texts = t::drawn_texts(&out).into_iter().map(|(s, _, _)| s).collect();
        (rects, texts)
    }

    const CUSTOM: FrameState = FrameState { custom: true, maximized: false, max_hovered: false, max_pressed: false };

    /// With the custom title bar, the title bar reports its maximize button and its interactive
    /// parts (five areas, search, status, minimize, close), all inside the bar and none on the
    /// maximize button; Windows then finds the parts with them.
    #[test]
    fn the_title_bar_reports_its_parts() {
        let ctx = t::themed(egui::Theme::Dark);
        let mut app = app(&ctx, "");
        let _ = chrome(&mut app, &ctx, CUSTOM, Vec::new());
        let (rects, texts) = chrome(&mut app, &ctx, CUSTOM, Vec::new());
        assert!((rects.height - theme::TITLE_BAR_HEIGHT).abs() < 0.5, "{}", rects.height);
        let max = rects.max_button.unwrap();
        assert_eq!(rects.interactive.len(), 9, "{:?}", rects.interactive);
        for r in &rects.interactive {
            assert!(r.top() >= 0.0 && r.bottom() <= rects.height + 0.5, "{r:?} inside the bar");
            assert!(!r.intersects(max.shrink(0.5)), "{r:?} is not on the maximize button {max:?}");
        }
        for area in Area::ALL {
            assert!(texts.iter().any(|t| t == area.title()), "{} in {texts:?}", area.title());
        }
        // What Windows asks the subclass: physical pixels at 150 %.
        let scale = 1.5;
        let layout = title_bar_layout(&rects, scale);
        let px = |p: egui::Pos2| ((p.x * scale).round() as i32, (p.y * scale).round() as i32);
        let width = (1400.0 * scale) as i32;
        let border = 8;
        let hit = |p: egui::Pos2| {
            let (x, y) = px(p);
            hit_test(x, y, width, border, false, &layout)
        };
        assert_eq!(hit(max.center()), Hit::MaxButton);
        let first_area = rects.interactive[0];
        assert_eq!(hit(first_area.center()), Hit::Client, "the area tabs are egui's");
        // Between the last area tab and the search field: the window moves.
        let last_area = rects.interactive[4];
        let gap = egui::pos2(last_area.right() + 120.0, rects.height / 2.0);
        assert_eq!(hit(gap), Hit::Caption);
        assert_eq!(hit(egui::pos2(700.0, rects.height + 20.0)), Hit::Client, "below the title bar");
        assert_eq!(hit(egui::pos2(700.0, 1.0)), Hit::Top, "the top edge resizes");
    }

    /// The app icon sits whole in the title bar: in line with the page content ([`theme::EDGE`]
    /// from the left), centred in the height, at its full size.
    #[test]
    fn the_app_icon_keeps_its_distance_from_the_edge() {
        let ctx = t::themed(egui::Theme::Dark);
        let mut app = app(&ctx, "");
        let mut rects = TitleBarRects::default();
        let mut run = || {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
                ..egui::RawInput::default()
            };
            ctx.run(input, |c| {
                theme::follow(c);
                rects = egui::TopBottomPanel::top("title-bar")
                    .frame(egui::Frame::new())
                    .exact_height(theme::TITLE_BAR_HEIGHT)
                    .show_separator_line(false)
                    .show(c, |ui| app.title_bar(ui, CUSTOM))
                    .inner;
            })
        };
        let _ = run();
        let out = run();
        let icon = t::shapes(&out)
            .iter()
            .find_map(|s| match s {
                egui::Shape::Rect(r) if r.brush.is_some() => Some(r.rect),
                _ => None,
            })
            .expect("the app icon is drawn");
        assert!((icon.left() - theme::EDGE).abs() < 0.5, "{icon:?}");
        assert!((icon.width() - theme::APP_ICON_SIZE).abs() < 0.5, "{icon:?}");
        assert!((icon.center().y - rects.height / 2.0).abs() < 0.5, "{icon:?}");
        assert!(icon.right() < rects.interactive[0].left(), "left of the first area tab");
    }

    /// Without the custom title bar (other systems, or subclassing failed) there are no window
    /// buttons: Windows draws its own title bar.
    #[test]
    fn without_the_custom_title_bar_there_are_no_window_buttons() {
        let ctx = t::themed(egui::Theme::Dark);
        let mut app = app(&ctx, "");
        let frame = FrameState::default();
        let _ = chrome(&mut app, &ctx, frame, Vec::new());
        let (rects, _) = chrome(&mut app, &ctx, frame, Vec::new());
        assert!(rects.max_button.is_none());
        assert_eq!(rects.interactive.len(), 7, "areas, search and status: {:?}", rects.interactive);
    }

    /// An area's tab opens the page of it shown last (its first page the first time); the tab of
    /// the open page goes back from a subpage.
    #[test]
    fn tabs_open_areas_and_pages() {
        let ctx = t::themed(egui::Theme::Dark);
        let mut app = app(&ctx, "");
        let _ = chrome(&mut app, &ctx, CUSTOM, Vec::new());
        let (rects, _) = chrome(&mut app, &ctx, CUSTOM, Vec::new());
        assert_eq!(app.page, Page::General);
        let look = rects.interactive[1];
        let [press, release] = t::click(look.center());
        let _ = chrome(&mut app, &ctx, CUSTOM, press);
        let _ = chrome(&mut app, &ctx, CUSTOM, release);
        assert_eq!(app.page, Page::Appearance, "the first page of Look");
        app.jump(Page::Bar, None);
        app.jump(Page::Layout, None);
        let (rects, _) = chrome(&mut app, &ctx, CUSTOM, Vec::new());
        let [press, release] = t::click(rects.interactive[1].center());
        let _ = chrome(&mut app, &ctx, CUSTOM, press);
        let _ = chrome(&mut app, &ctx, CUSTOM, release);
        assert_eq!(app.page, Page::Bar, "the page of Look shown last");
        // A jump to a setting opens its subpage; the open page's tab goes back from it.
        app.jump(Page::General, Some(crate::keypath::KeyPath::parse("general.resize_delta")));
        assert_eq!(app.state.sub, Some(Sub::of("moving")));
        let (_, texts) = chrome(&mut app, &ctx, CUSTOM, Vec::new());
        assert!(texts.iter().any(|t| t == Page::General.tab()), "{texts:?}");
    }

    /// The parts are converted to physical pixels with the scale of the monitor.
    #[test]
    fn the_layout_is_in_physical_pixels() {
        let rects = TitleBarRects {
            height: 40.0,
            max_button: Some(egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(146.0, 40.0))),
            interactive: vec![egui::Rect::from_min_max(egui::pos2(10.5, 6.0), egui::pos2(60.0, 34.0))],
        };
        let layout = title_bar_layout(&rects, 2.0);
        assert_eq!(layout.height, 80);
        assert_eq!((layout.max_button.left, layout.max_button.right, layout.max_button.bottom), (200, 292, 80));
        assert_eq!((layout.interactive[0].left, layout.interactive[0].top), (21, 12));
        let none = title_bar_layout(&TitleBarRects::default(), 1.25);
        assert_eq!(none.max_button, crate::platform::titlebar::PxRect::default());
    }
}

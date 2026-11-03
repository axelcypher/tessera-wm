//! One bar window: its monitor, geometry and AppBar band, its widgets, the render surface with
//! the per-cell text layout cache, and its tooltips.
//!
//! A `Bar` owns its window. Dropping it removes the AppBar registration (restoring the work
//! area) *before* the window is destroyed, releases the composition surface and destroys the
//! tooltip control.

use std::collections::HashMap;

use tessera_config::BarConfig;
use tessera_config::bar::{BarPosition, WidgetKind};
use tessera_core::Rect;
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_NOTOPMOST, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
};

use super::gfx::{Device, Fonts, Surface, TextStyle};
use super::tasks::IconCache;
use super::tooltip::{Tool, Tooltip};
use super::{appbar, render, system, window};
use crate::format::Span;
use crate::input::{ClickTracker, WheelAccumulator};
use crate::layout::{
    self, CellBox, LayoutParams, arrange, bar_height_px, bar_rect, dpi_scale, margin_px, reserved_band, usable_band,
    window_in_band,
};
use crate::model::BarModel;
use crate::monitors::MonitorTarget;
use crate::scene;
use crate::shell::{Fullscreen, requery_moves, wants_topmost};
use crate::taskbar;

/// A laid out cell text.
#[derive(Debug)]
struct CachedText {
    /// The spans the layout was built from.
    spans: Vec<Span>,
    /// Layout box height (DIPs) the layout was built for.
    height: f32,
    layout: IDWriteTextLayout,
    /// Natural width of the text (DIPs).
    width: f32,
}

/// One bar window.
#[derive(Debug)]
pub(crate) struct Bar {
    pub(crate) hwnd: HWND,
    pub(crate) target: MonitorTarget,
    /// The effective configuration on this monitor (`[bar]` with its overrides applied).
    pub(crate) cfg: BarConfig,
    pub(crate) model: BarModel,
    /// The view changed since the last frame.
    pub(crate) dirty: bool,
    pub(crate) clicks: ClickTracker,
    pub(crate) wheel: WheelAccumulator,
    /// Window rectangle (physical pixels).
    rect: Rect,
    /// The window was positioned at least once.
    placed: bool,
    /// The bar reserves its band as an AppBar.
    reserve: bool,
    topmost: bool,
    /// The band last requested from the shell and the band it granted.
    requested_band: Option<Rect>,
    granted_band: Option<Rect>,
    surface: Option<Surface>,
    /// Text layouts per widget and cell.
    texts: Vec<Vec<Option<CachedText>>>,
    /// Bitmaps of the program icons of the taskbar buttons, by program, with their size in
    /// physical pixels (they belong to the surface's device).
    bitmaps: HashMap<String, (u32, ID2D1Bitmap1)>,
    /// Cell boxes of the last frame (DIPs).
    boxes: Vec<CellBox>,
    tooltip: Option<Tooltip>,
    /// Hidden while a fullscreen application covers the monitor.
    fullscreen: Fullscreen,
    /// The widget under the mouse.
    hovered: Option<usize>,
    /// `WM_MOUSELEAVE` was requested for the current visit of the mouse.
    tracking: bool,
}

impl Bar {
    /// Creates the window of a bar on `target`, registers it with the shell and shows it.
    pub(crate) fn create(
        instance: HINSTANCE,
        target: MonitorTarget,
        cfg: BarConfig,
        model: BarModel,
    ) -> windows::core::Result<Self> {
        let reserve = cfg.reserve_space;
        let topmost = wants_topmost(reserve, true);
        let dpi = target.dpi;
        let height = bar_height_px(cfg.height, dpi);
        let initial = bar_rect(target.rect, cfg.position, height, margin_px(cfg.margin, dpi));
        let hwnd = window::create_bar_window(instance, initial, topmost)?;
        // From here on `Drop` cleans up whatever happens.
        let mut bar = Self {
            hwnd,
            target,
            cfg,
            model,
            dirty: true,
            clicks: ClickTracker::default(),
            wheel: WheelAccumulator::default(),
            rect: initial,
            placed: false,
            reserve,
            topmost,
            requested_band: None,
            granted_band: None,
            surface: None,
            texts: Vec::new(),
            bitmaps: HashMap::new(),
            boxes: Vec::new(),
            tooltip: None,
            fullscreen: Fullscreen::default(),
            hovered: None,
            tracking: false,
        };
        bar.register();
        let c = &bar.cfg;
        system::apply_backdrop(hwnd, c.backdrop, scene::is_dark(c.background), c.corner_radius > 0.0);
        match Tooltip::new(hwnd, instance, dpi) {
            Ok(t) => bar.tooltip = Some(t),
            Err(e) => tracing::debug!("tooltips are unavailable: {e}"),
        }
        bar.place(true);
        // SAFETY: our own window; shown without activation.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        tracing::info!(monitor = %bar.target.id, index = bar.target.index, rect = ?bar.rect, "bar created");
        Ok(bar)
    }

    /// Registers the window as an AppBar if it reserves space or wants fullscreen notifications.
    /// A bar whose band cannot be reserved (no Explorer, e.g. with another shell) becomes topmost
    /// so that windows do not cover it (P4-N9); a later successful registration (Explorer
    /// started and broadcast `TaskbarCreated`) makes it a normal AppBar again.
    fn register(&mut self) {
        let wanted = self.cfg.reserve_space || self.cfg.hide_on_fullscreen;
        let registered = wanted && appbar::register(self.hwnd);
        if wanted && !registered {
            tracing::warn!(
                monitor = %self.target.id,
                "the shell refused the AppBar registration (is Explorer running?); the bar does not reserve space \
                 and stays above other windows"
            );
        }
        self.set_topmost(wants_topmost(self.reserve, registered));
    }

    /// Changes the z-order band of the window.
    fn set_topmost(&mut self, topmost: bool) {
        if topmost == self.topmost {
            return;
        }
        self.topmost = topmost;
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // SAFETY: our own window; only the z-order changes.
        if let Err(e) = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, flags) } {
            tracing::debug!("cannot change the z-order of the bar: {e}");
        }
    }

    /// Whether the bar is shown (not hidden for a fullscreen application).
    pub(crate) const fn visible(&self) -> bool {
        !self.fullscreen.hidden()
    }

    /// Physical pixels per DIP.
    fn scale(&self) -> f32 {
        dpi_scale(self.target.dpi)
    }

    /// Positions the window on its monitor. With `force`, the band is requested from the shell
    /// again even if it did not change. Returns whether the window moved or resized.
    pub(crate) fn place(&mut self, force: bool) -> bool {
        let dpi = self.target.dpi;
        let position = self.cfg.position;
        let height = bar_height_px(self.cfg.height, dpi);
        let margin = margin_px(self.cfg.margin, dpi);
        let rect = if self.reserve && appbar::is_registered(self.hwnd) {
            let band = reserved_band(self.target.rect, position, height, margin);
            let granted = match self.granted_band {
                // Requesting the same band again would make the shell broadcast a work area
                // change, which would come back here: skip it.
                Some(granted) if !force && self.requested_band == Some(band) => granted,
                _ => {
                    let answer = appbar::set_pos(self.hwnd, position, band);
                    let granted = usable_band(band, answer, self.target.rect);
                    if granted != answer {
                        tracing::warn!(?answer, ?band, "the shell granted an unusable band; using the requested one");
                    }
                    self.requested_band = Some(band);
                    self.granted_band = Some(granted);
                    granted
                }
            };
            window_in_band(granted, position, height, margin)
        } else {
            let area = if self.target.work_area.is_empty() { self.target.rect } else { self.target.work_area };
            bar_rect(area, position, height, margin)
        };
        self.move_to(rect)
    }

    fn move_to(&mut self, rect: Rect) -> bool {
        if self.placed && rect == self.rect {
            return false;
        }
        let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if !self.topmost {
            flags |= SWP_NOZORDER;
        }
        let after = self.topmost.then_some(HWND_TOPMOST);
        // SAFETY: our own window. WM_WINDOWPOSCHANGED (and possibly WM_DPICHANGED) is sent
        // synchronously; the window procedure defers what needs the application state.
        if let Err(e) = unsafe { SetWindowPos(self.hwnd, after, rect.x, rect.y, rect.width, rect.height, flags) } {
            tracing::warn!("cannot move the bar window: {e}");
            return false;
        }
        self.rect = rect;
        self.placed = true;
        self.resize_surface();
        self.dirty = true;
        true
    }

    fn surface_size(&self) -> (u32, u32) {
        (u32::try_from(self.rect.width).unwrap_or(1).max(1), u32::try_from(self.rect.height).unwrap_or(1).max(1))
    }

    fn resize_surface(&mut self) {
        let (width, height) = self.surface_size();
        let dpi = self.target.dpi;
        if let Some(surface) = &mut self.surface
            && let Err(e) = surface.resize(width, height, dpi)
        {
            // Recreated on the next frame (a lost device is detected there).
            tracing::debug!("resizing the swap chain failed ({e}); recreating it");
            self.surface = None;
        }
    }

    /// Re-queries the shell after `ABN_POSCHANGED`. Only when the granted band changed is the
    /// band set again, so that AppBars notifying each other converge instead of ping-ponging.
    pub(crate) fn requery(&mut self) -> bool {
        if !self.reserve || !appbar::is_registered(self.hwnd) {
            return false;
        }
        let Some(band) = self.requested_band else { return self.place(true) };
        let answer = appbar::query_pos(self.hwnd, self.cfg.position, band);
        if !requery_moves(band, self.granted_band, answer, self.target.rect) {
            return false;
        }
        self.place(true)
    }

    /// Registers again after `TaskbarCreated`. Explorer sends it after a restart (its AppBar
    /// list is gone) but also when it only recreated the taskbar (the registration survived and
    /// a second `ABM_NEW` would fail), so the old registration is removed first.
    pub(crate) fn reregister(&mut self) {
        appbar::unregister(self.hwnd);
        self.requested_band = None;
        self.granted_band = None;
        self.register();
        // The shell's fullscreen state is unknown after a restart.
        if let Some(hidden) = self.fullscreen.reset() {
            self.show(hidden);
        }
        self.place(true);
    }

    /// Whether a bar for `new` needs a new window (settings baked into the window: style,
    /// AppBar registration, backdrop).
    pub(crate) fn needs_new_window(&self, new: &BarConfig) -> bool {
        let old = &self.cfg;
        old.position != new.position
            || old.reserve_space != new.reserve_space
            || old.hide_on_fullscreen != new.hide_on_fullscreen
            || old.backdrop != new.backdrop
            || (old.corner_radius > 0.0) != (new.corner_radius > 0.0)
    }

    /// Applies a changed effective configuration that does not need a new window (see
    /// [`Bar::needs_new_window`]): new widgets and a new position. Returns whether anything
    /// changed (the new widgets must then be refreshed).
    pub(crate) fn set_config(&mut self, cfg: BarConfig) -> bool {
        if cfg == self.cfg {
            return false;
        }
        let (model, _) = BarModel::new(&cfg);
        self.cfg = cfg;
        self.set_model(model);
        self.place(false);
        true
    }

    /// Moves the bar to a (possibly changed) monitor. Returns whether anything changed.
    pub(crate) fn retarget(&mut self, target: MonitorTarget) -> bool {
        if target == self.target {
            return false;
        }
        let dpi_changed = target.dpi != self.target.dpi;
        self.target = target;
        if dpi_changed && let Some(tooltip) = &mut self.tooltip {
            tooltip.set_dpi(self.target.dpi);
        }
        self.place(false);
        if dpi_changed {
            self.resize_surface();
        }
        self.dirty = true;
        true
    }

    /// Replaces the widgets (configuration change) and forgets the cached text layouts.
    pub(crate) fn set_model(&mut self, model: BarModel) {
        self.model = model;
        self.hovered = None;
        self.texts.clear();
        self.boxes.clear();
        self.clicks.reset();
        self.dirty = true;
    }

    /// Releases the render surface (device loss); it is recreated on the next frame.
    pub(crate) fn release_surface(&mut self) {
        self.bitmaps.clear();
        self.surface = None;
        self.dirty = true;
    }

    /// Whether the bar shows a taskbar.
    pub(crate) fn has_taskbar(&self) -> bool {
        self.model.widgets().iter().any(|w| w.kind() == WidgetKind::Taskbar)
    }

    /// The program icons the taskbar buttons of this bar show: `(key, exe, window, px)`.
    pub(crate) fn wanted_icons(&self) -> Vec<(&str, &str, u64, u32)> {
        let dpi = self.target.dpi;
        self.model
            .widgets()
            .iter()
            .flat_map(|w| &w.view().cells)
            .filter_map(|c| c.image.as_ref())
            .map(|i| (i.key.as_str(), i.exe.as_str(), i.window, taskbar::icon_px(i.size, dpi)))
            .collect()
    }

    /// Creates the bitmaps of loaded icons that the buttons show and drops the others.
    fn update_bitmaps(&mut self, icons: &IconCache) {
        let Some(surface) = &self.surface else { return };
        let wanted: HashMap<String, u32> =
            self.wanted_icons().into_iter().map(|(key, _, _, px)| (key.to_owned(), px)).collect();
        self.bitmaps.retain(|key, (px, _)| wanted.get(key) == Some(px));
        for (key, px) in wanted {
            if self.bitmaps.contains_key(&key) {
                continue;
            }
            let Some(Some(image)) = icons.get(&(key.clone(), px)) else { continue };
            match surface.icon_bitmap(image) {
                Ok(bitmap) => {
                    self.bitmaps.insert(key, (px, bitmap));
                }
                Err(e) => tracing::debug!("cannot create the bitmap of a program icon: {e}"),
            }
        }
    }

    /// Hides or shows the window for a fullscreen application.
    fn show(&mut self, hidden: bool) {
        tracing::debug!(monitor = %self.target.id, hidden, "fullscreen application");
        // SAFETY: our own window, never activated.
        unsafe {
            let _ = ShowWindow(self.hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
            if !hidden && self.topmost {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                if let Err(e) = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) {
                    tracing::debug!("cannot restore the z-order of the bar: {e}");
                }
            }
        }
        if !hidden {
            // Changes that arrived while the bar was hidden were not drawn.
            self.dirty = true;
        }
    }

    /// Handles `ABN_FULLSCREENAPP` (see [`Fullscreen`]).
    pub(crate) fn fullscreen_notice(&mut self, opening: bool) {
        let covered = opening && system::foreground_is_fullscreen_on(self.hwnd);
        if let Some(hidden) = self.fullscreen.notice(opening, covered) {
            self.show(hidden);
        }
    }

    /// Re-checks the fullscreen visibility: while a fullscreen notice is active in both
    /// directions, otherwise only to show a bar whose closing notice was missed (P4-N7). Only
    /// does work while a notice is active or the bar is hidden.
    pub(crate) fn recheck_fullscreen(&mut self) {
        if !self.fullscreen.needs_rechecks() {
            return;
        }
        let covered = system::foreground_is_fullscreen_on(self.hwnd);
        if let Some(hidden) = self.fullscreen.recheck(covered) {
            self.show(hidden);
        }
    }

    /// Whether the fullscreen state needs further re-checks.
    pub(crate) const fn fullscreen_pending(&self) -> bool {
        self.fullscreen.needs_rechecks()
    }

    /// The mouse moved to the physical client x coordinate (`WM_MOUSEMOVE`). Returns whether
    /// the bar must be redrawn (a widget with a hover colour was entered or left).
    pub(crate) fn hover(&mut self, x: i32) -> bool {
        if !self.tracking {
            let mut track = TRACKMOUSEEVENT {
                // The structure is 24 bytes; the cast cannot truncate.
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: a valid structure for our own window.
            self.tracking = unsafe { TrackMouseEvent(&raw mut track) }.is_ok();
        }
        let widget = self.widget_at(x);
        self.set_hovered(widget)
    }

    /// The mouse left the window (`WM_MOUSELEAVE`).
    pub(crate) fn hover_leave(&mut self) -> bool {
        self.tracking = false;
        self.set_hovered(None)
    }

    fn set_hovered(&mut self, widget: Option<usize>) -> bool {
        if widget == self.hovered {
            return false;
        }
        let has_hover = |w: Option<usize>, bar: &Self| {
            w.and_then(|w| bar.model.widgets().get(w))
                .is_some_and(|w| scene::widget_style(&bar.cfg, w.config()).hover_background.is_some())
        };
        let redraw = has_hover(self.hovered, self) || has_hover(widget, self);
        self.hovered = widget;
        if redraw {
            self.dirty = true;
        }
        redraw
    }

    /// The `(widget, cell)` under the physical client x coordinate.
    pub(crate) fn cell_at(&self, x: i32) -> Option<(usize, usize)> {
        layout::hit_test(&self.boxes, layout::px_to_dip(x, self.target.dpi)).map(|b| (b.widget, b.cell))
    }

    /// The widget whose span contains the physical client x coordinate.
    pub(crate) fn widget_at(&self, x: i32) -> Option<usize> {
        layout::hit_test_widget(&self.boxes, layout::px_to_dip(x, self.target.dpi))
    }

    /// The window rectangle (screen pixels).
    pub(crate) const fn screen_rect(&self) -> Rect {
        self.rect
    }

    /// The screen rectangle of a widget's cells (the full height of the bar).
    pub(crate) fn widget_screen_rect(&self, widget: usize) -> Option<Rect> {
        let scale = self.scale();
        let mut cells = self.boxes.iter().filter(|b| b.widget == widget);
        let first = cells.next()?;
        let (left, right) = cells.fold((first.x, first.right()), |(l, r), b| (l.min(b.x), r.max(b.right())));
        // Bounded by the window width; the casts cannot overflow.
        #[allow(clippy::cast_possible_truncation)]
        let px = |v: f32| (v * scale).round() as i32;
        Some(Rect::new(self.rect.x + px(left), self.rect.y, (px(right) - px(left)).max(1), self.rect.height))
    }

    /// The screen point a menu of `widget` is anchored at: below (top bar) or above (bottom
    /// bar) the widget's cell `cell`, or its first cell.
    pub(crate) fn menu_anchor(&self, widget: usize, cell: Option<usize>, position: BarPosition) -> POINT {
        let scale = self.scale();
        let left = self
            .boxes
            .iter()
            .filter(|b| b.widget == widget && cell.is_none_or(|c| b.cell == c))
            .map(|b| b.x)
            .fold(f32::INFINITY, f32::min);
        let left = if left.is_finite() { left } else { 0.0 };
        // Bounded by the window width; the cast cannot overflow.
        #[allow(clippy::cast_possible_truncation)]
        let x = self.rect.x + (left * scale).round() as i32;
        let y = match position {
            BarPosition::Top => self.rect.bottom(),
            BarPosition::Bottom => self.rect.y,
        };
        POINT { x, y }
    }

    /// Lays out the text of every cell whose spans changed since the last frame.
    fn update_texts(&mut self, fonts: &Fonts, height: f32) -> windows::core::Result<()> {
        let widgets = self.model.widgets();
        self.texts.resize_with(widgets.len(), Vec::new);
        for (slot, widget) in self.texts.iter_mut().zip(widgets) {
            let cells = &widget.view().cells;
            slot.truncate(cells.len());
            slot.resize_with(cells.len(), || None);
            // The style is fixed for a model (a configuration change replaces the model and
            // clears the cache), so the spans and the height identify a layout.
            let c = widget.config();
            let style = TextStyle {
                family: c.font_family.as_deref(),
                size: c.font_size.unwrap_or(self.cfg.font_size),
                weight: c.font_weight.map_or(400, |w| w.0),
            };
            for (cached, cell) in slot.iter_mut().zip(cells) {
                let fresh = cached.as_ref().is_some_and(|t| t.spans == cell.spans && t.height == height);
                if !fresh {
                    let (layout, width) = fonts.layout(&cell.spans, height, &style)?;
                    *cached = Some(CachedText { spans: cell.spans.clone(), height, layout, width });
                }
            }
        }
        Ok(())
    }

    /// Draws the bar if it is dirty and visible. Device loss is returned to the caller, which
    /// recreates the device for all bars.
    pub(crate) fn render(&mut self, device: &Device, fonts: &Fonts, icons: &IconCache) -> windows::core::Result<()> {
        if !self.dirty || self.fullscreen.hidden() {
            return Ok(());
        }
        let scale = self.scale();
        #[allow(clippy::cast_precision_loss)]
        let (width, height) = (self.rect.width as f32 / scale, self.rect.height as f32 / scale);
        if self.surface.is_none() {
            let (w, h) = self.surface_size();
            self.surface = Some(Surface::new(device, self.hwnd, w, h, self.target.dpi)?);
            self.bitmaps.clear();
        }
        self.update_texts(fonts, height)?;
        self.update_bitmaps(icons);

        let (texts, model, cfg) = (&self.texts, &self.model, &self.cfg);
        let text_width = |wi: usize, ci: usize| {
            texts.get(wi).and_then(|cells| cells.get(ci)).and_then(Option::as_ref).map_or(0.0, |t| t.width)
        };
        let cell = |wi: usize, ci: usize| model.widgets().get(wi).and_then(|w| w.view().cells.get(ci));
        let shrinkable = |wi: usize, ci: usize| cell(wi, ci).is_some_and(|c| c.shrinkable);
        // Image cells are as wide as their icon (and its stack), not as their placeholder glyph.
        let content_width = |wi: usize, ci: usize| match cell(wi, ci).and_then(|c| c.image.as_ref()) {
            Some(image) => scene::image_width(image),
            None => text_width(wi, ci),
        };
        let styles: Vec<scene::WidgetStyle> =
            model.widgets().iter().map(|w| scene::widget_style(cfg, w.config())).collect();
        let items = model.layout_items(|wi, ci| {
            let (padding, size) =
                styles.get(wi).map_or((cfg.widget_padding, cfg.font_size), |s| (s.padding, s.font_size));
            scene::cell_widths(content_width(wi, ci), padding, size, shrinkable(wi, ci))
        });
        let boxes = arrange(&items, &LayoutParams { width, padding: cfg.padding, spacing: cfg.widget_spacing });
        let ops = scene::build(cfg, model, &boxes, width, height, scale, self.hovered);
        let layout_of =
            |wi: usize, ci: usize| texts.get(wi).and_then(|c| c.get(ci)).and_then(Option::as_ref).map(|t| &t.layout);
        let bitmaps = &self.bitmaps;
        let image_of = |key: &str| bitmaps.get(key).map(|(_, b)| b);
        if let Some(surface) = &self.surface {
            surface.draw(|dc, brush| render::execute(dc, brush, &ops, fonts, layout_of, image_of))?;
        }
        if boxes != self.boxes {
            self.clicks.reset();
            self.boxes = boxes;
        }
        self.update_tooltips(scale);
        self.dirty = false;
        Ok(())
    }

    fn update_tooltips(&mut self, scale: f32) {
        let Some(tooltip) = &mut self.tooltip else { return };
        let widgets = self.model.widgets();
        let height = self.rect.height;
        // Bounded by the window width; the casts cannot overflow.
        #[allow(clippy::cast_possible_truncation)]
        let px = |v: f32| (v * scale).round() as i32;
        let tools: Vec<Tool> = self
            .boxes
            .iter()
            .filter_map(|b| {
                let view = widgets.get(b.widget)?.view();
                // A cell's own tooltip (a taskbar button's windows) wins over the widget's.
                let text =
                    view.cells.get(b.cell).map(|c| &c.tooltip).filter(|t| !t.is_empty()).unwrap_or(&view.tooltip);
                (!text.is_empty())
                    .then(|| (RECT { left: px(b.x), top: 0, right: px(b.right()), bottom: height }, text.clone()))
            })
            .collect();
        tooltip.update(tools);
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        // Restore the work area first: the window manager re-tiles into the freed space.
        appbar::unregister(self.hwnd);
        self.tooltip = None;
        // Release the composition target before its window goes away.
        self.surface = None;
        // SAFETY: the window was created by this struct on this (UI) thread and is destroyed
        // exactly once. Messages sent during the destruction find the application borrowed
        // and fall back to default processing.
        if let Err(e) = unsafe { DestroyWindow(self.hwnd) } {
            tracing::debug!("DestroyWindow failed: {e}");
        }
        tracing::info!(monitor = %self.target.id, "bar removed");
    }
}

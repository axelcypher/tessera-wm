//! The RGB › Device layout page: the monitors in their real arrangement and the RGB
//! devices on and around them, placed with the mouse. The logic (zoom, hit tests, snapping, the
//! tables written to the file, the live data) is [`crate::device_layout`]; this module draws
//! it and turns pointer input into its edits. The editor of one device on its subpage of the
//! Devices page ([`device_editor`]) and the "New device" row ([`new_device`]) are here as well:
//! they share the backend fields, the QMK file dialog and the status polling with the canvas.
//!
//! Every drag is one undo step of its own ([`layout::DeviceEdit`]): the open step ends when it
//! starts, while it lasts the device's table in `rgb.devices` is replaced (consecutive edits of
//! one value form one step) and the step ends when the button is released. A drag never writes
//! another device than the one it started on, also when the file is reloaded meanwhile.
//! The canvas draws only on input and, while the window has the focus, when the FX service is
//! asked again: once a second while the live colours are shown, otherwise every few seconds (the
//! monitors are updated with every answer).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2};
use tessera_config::desktop_space::DesktopRect;
use tessera_config::fx::{Corner, LedLayout, RgbBackend};
use toml::{Table, Value};

use crate::device_layout::{
    self as layout, DeviceEdit, Fetched, Guide, Item, LiveData, LiveDevice, Monitor, SnapTargets, View,
};
use crate::keypath::KeyPath;
use crate::worker::Job;

use super::generic;
use super::icons::{self, Symbol};
use super::kit;
use super::rgb_status;
use super::theme;
use super::widgets::{self, Action, Ctx};

/// Height of the canvas in points.
const CANVAS_HEIGHT: f32 = 460.0;
/// Width of the device list beside the canvas.
const LIST_WIDTH: f32 = 230.0;
/// What the card of the device list takes of the canvas height (its margins and edge), so that
/// the list is as high as the canvas.
const LIST_INSET: f32 = 2.0 * 6.0 + 2.0;
/// The title above the inspector of the selected device.
const SELECTED_TITLE: &str = "Selected device";
/// Margin around the content when the view is fitted.
const FIT_MARGIN: f32 = 28.0;
/// Radius of the handles in points.
const HANDLE: f32 = 5.0;
/// Distance of the rotation handle above the top edge, in points.
const ROTATE_DISTANCE: f32 = 26.0;
/// Snapping distance in points.
const SNAP_POINTS: f32 = 8.0;
/// How often the live colours are asked for.
const LIVE_POLL: Duration = Duration::from_secs(1);
/// How often the FX service is asked while no live colours are shown (it does not run, RGB is
/// off, or the live colours are unticked: the monitors are still followed). Also the shortest
/// time between two requests for the window manager's monitors while its snapshot does not fit
/// the FX service's monitors.
const IDLE_POLL: Duration = Duration::from_secs(5);
/// How often the Devices page asks the FX service for the device status (while the window has
/// the focus).
const STATUS_POLL: Duration = Duration::from_secs(3);
/// The grid sizes to choose from, in desktop pixels.
const GRIDS: [f32; 5] = [5.0, 10.0, 20.0, 50.0, 100.0];

/// A drag on the canvas in progress.
#[derive(Debug, Clone)]
enum Drag {
    /// Moving a device; `grab` is where the pointer took it (desktop pixels).
    Move { edit: DeviceEdit, start: DesktopRect, rotation: f32, grab: [f32; 2] },
    /// Resizing a device at one of its corners.
    Resize { edit: DeviceEdit, corner: usize, start: DesktopRect, rotation: f32 },
    /// Turning a device with its rotation handle.
    Rotate { edit: DeviceEdit, start: DesktopRect },
    /// Moving the picture.
    Pan,
}

/// What is dragged from the device list onto the canvas.
#[derive(Debug, Clone)]
enum Payload {
    /// A device of the file: its index in `rgb.devices` and its table when the drag started (it
    /// is only placed if it is still there, see [`DeviceEdit`]).
    Device(usize, Table),
    /// A controller the FX service found by itself.
    Found { name: String, backend: RgbBackend },
}

/// State of the device layout tab (not part of the configuration).
pub(crate) struct DeviceLayoutEditor {
    view: Option<View>,
    /// Fit the view to the content on the next frame.
    fit: bool,
    /// Fit the view as soon as no drag is in progress (the arrangement changed during one).
    fit_after_drag: bool,
    /// The canvas size the view was last fitted to, while nobody zoomed or panned since: the
    /// view is fitted again when the canvas gets another size (the window was resized, or the
    /// first frames laid the page out narrower).
    fitted: Option<[f32; 2]>,
    selected: Option<usize>,
    drag: Option<Drag>,
    guides: Vec<Guide>,
    snap_grid: bool,
    grid: f32,
    snap_edges: bool,
    live_colors: bool,
    /// When the FX service was last asked.
    polled: Option<Instant>,
    /// Ask the window manager for its monitors (names, order) on the next frame: the tab was
    /// opened, Refresh was pressed or the arrangement changed.
    refresh_monitors: bool,
    /// When the window manager was last asked for its monitors.
    monitors_asked: Option<Instant>,
    /// The pass of the user interface the tab was last shown in (to notice that it is opened).
    shown_pass: Option<u64>,
    /// The monitors drawn last (to notice that the arrangement changed).
    arrangement: Vec<Monitor>,
    /// The canvas image as a texture, and the answer it belongs to.
    texture: Option<(egui::TextureHandle, u64)>,
    /// A file dialog for a QMK layout file that is open: the key it fills in and where its
    /// answer arrives.
    picking: Option<(KeyPath, PickedFile)>,
    /// The backend chosen in the "New device" row of the Devices page.
    new_backend: RgbBackend,
    /// The name typed into the "New device" row.
    new_name: String,
}

/// Where the answer of a file dialog arrives (see [`crate::platform::pick_file`]).
type PickedFile = Receiver<Result<Option<PathBuf>, String>>;

impl Default for DeviceLayoutEditor {
    fn default() -> Self {
        Self {
            view: None,
            fit: true,
            fit_after_drag: false,
            fitted: None,
            selected: None,
            drag: None,
            guides: Vec::new(),
            snap_grid: true,
            grid: 10.0,
            snap_edges: true,
            live_colors: true,
            polled: None,
            refresh_monitors: false,
            monitors_asked: None,
            shown_pass: None,
            arrangement: Vec::new(),
            texture: None,
            picking: None,
            new_backend: RgbBackend::Openrgb,
            new_name: String::new(),
        }
    }
}

impl DeviceLayoutEditor {
    /// Asks the FX service and the window manager again (the tab was opened, or Refresh).
    fn refresh(&mut self) {
        self.polled = None;
        self.refresh_monitors = true;
    }

    /// Asks the FX service again on the next frame (after "Retry now").
    pub(crate) fn ask_soon(&mut self) {
        self.polled = None;
    }

    /// Selects the device `index` of `rgb.devices` (a device's subpage opens the canvas with it).
    pub(crate) fn select(&mut self, index: usize) {
        self.selected = Some(index);
    }
}

impl std::fmt::Debug for DeviceLayoutEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceLayoutEditor")
            .field("view", &self.view)
            .field("selected", &self.selected)
            .field("drag", &self.drag)
            .field("snap_grid", &self.snap_grid)
            .field("grid", &self.grid)
            .field("snap_edges", &self.snap_edges)
            .field("live_colors", &self.live_colors)
            .finish_non_exhaustive()
    }
}

/// Everything one frame of the editor works with.
struct Scene<'a> {
    list: KeyPath,
    items: Vec<Item>,
    monitors: Vec<Monitor>,
    legacy: DesktopRect,
    sample_monitor: usize,
    live: Option<&'a LiveData>,
    /// The whole list is locked by the machine policy.
    locked: bool,
}

impl Scene<'_> {
    fn live_device(&self, item: &Item) -> Option<&LiveDevice> {
        self.live.and_then(|l| l.device(&item.device.name, item.device.backend))
    }

    fn item(&self, index: usize) -> Option<&Item> {
        self.items.iter().find(|i| i.index == index)
    }

    fn editable(&self, ctx: &Ctx<'_>, index: usize) -> bool {
        let path = self.list.index(index);
        !self.locked && !ctx.locked(&path) && ctx.doc.lock_inside(&path).is_none()
    }
}

/// The monitors ([`layout::editor_monitors`]): those of the FX service's last answer, named by
/// the window manager; without the FX service the window manager's, or those the settings app
/// finds itself. Also whether the window manager's snapshot is out of date for the FX service's
/// monitors ([`layout::snapshot_outdated`]).
fn monitors(ctx: &Ctx<'_>, fetched: Option<&Fetched>) -> (Vec<Monitor>, bool) {
    let snapshot = ctx.live.snapshot.as_ref().map(|s| layout::snapshot_monitors(&s.monitors)).unwrap_or_default();
    let outdated = match fetched {
        Some(Fetched { live: Ok(live), .. }) => layout::snapshot_outdated(&snapshot, &live.monitors),
        _ => false,
    };
    (layout::editor_monitors(&snapshot, fetched), outdated)
}

/// Asks the FX service when the tab is opened (or Refresh is pressed), and again while the
/// window has the focus: once a second while it shows the live colours, every few seconds
/// otherwise (it does not run, RGB is off, the live colours are unticked), so that the preview
/// starts when it does and the monitors follow changes of the arrangement. Asks the window
/// manager for its monitors when the tab is opened, on Refresh, when the arrangement changed and
/// while its snapshot does not fit (see [`follow_arrangement`]).
fn poll(ui: &Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor) {
    // Not shown in the previous pass: the tab (or the page) was opened again.
    let pass = ui.ctx().cumulative_pass_nr();
    if ed.shown_pass.is_none_or(|p| pass > p.saturating_add(1)) {
        ed.refresh();
    }
    ed.shown_pass = Some(pass);
    let now = Instant::now();
    if std::mem::take(&mut ed.refresh_monitors) && ctx.live.running() {
        ed.monitors_asked = Some(now);
        ctx.act(Action::Job(Job::FetchState));
    }
    let focused = ui.input(|i| i.focused);
    let showing = matches!(&ctx.live.rgb, Some(Fetched { live: Ok(l), .. }) if l.image.is_some());
    let interval = if showing && ed.live_colors { LIVE_POLL } else { IDLE_POLL };
    let due = match ed.polled {
        None => true,
        Some(at) => focused && now >= at + interval,
    };
    if due && !ctx.live.rgb_pending {
        ed.polled = Some(now);
        ctx.act(Action::Job(Job::RgbPreview));
    }
    if focused {
        let next = ed.polled.map_or(interval, |at| (at + interval).saturating_duration_since(now));
        ui.ctx().request_repaint_after(next.max(Duration::from_millis(100)));
    }
}

/// Notices a new arrangement of the monitors (moved in Windows, another primary monitor, one
/// plugged in or out): the view is fitted to it (after the drag, if one is in progress) and the
/// window manager is asked for its monitors (their names and order) again. It is also asked
/// again, at most every [`IDLE_POLL`], while its snapshot does not fit the FX service's
/// monitors (`outdated`, see [`layout::snapshot_outdated`]): two monitors of the same size that
/// changed places, or an answer about a monitor plugged in that came before the window manager
/// knew it.
fn follow_arrangement(ed: &mut DeviceLayoutEditor, monitors: &[Monitor], outdated: bool, now: Instant) {
    if !ed.arrangement.is_empty() && !monitors.is_empty() && !layout::same_arrangement(&ed.arrangement, monitors) {
        ed.fit_after_drag = true;
        ed.refresh_monitors = true;
    } else if outdated && ed.monitors_asked.is_none_or(|at| now >= at + IDLE_POLL) {
        ed.refresh_monitors = true;
    }
    if ed.fit_after_drag && ed.drag.is_none() {
        ed.fit_after_drag = false;
        ed.fit = true;
    }
    if !monitors.is_empty() {
        ed.arrangement = monitors.to_vec();
    }
}

/// The device layout tab of the RGB page.
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let mut ed = std::mem::take(&mut ctx.state.device_layout);
    body(ui, ctx, &mut ed);
    ctx.state.device_layout = ed;
}

fn body(ui: &mut Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor) {
    poll(ui, ctx, ed);
    take_picked_file(ui, ctx, &mut ed.picking);
    let fetched = ctx.live.rgb.clone();
    let list = KeyPath::parse("rgb.devices");
    let items = layout::items(&ctx.doc.own_items(&list));
    let (monitors, outdated) = monitors(ctx, fetched.as_ref());
    follow_arrangement(ed, &monitors, outdated, Instant::now());
    let sample_monitor = ctx
        .value(&KeyPath::parse("rgb.sample_monitor"))
        .and_then(|v| v.as_integer())
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0);
    let legacy = layout::legacy_rect(&monitors, sample_monitor);
    let live = fetched.as_ref().and_then(|f| f.live.as_ref().ok());
    let locked = ctx.locked(&list);
    let scene = Scene { list, items, monitors, legacy, sample_monitor, live, locked };
    if ed.selected.is_some_and(|i| scene.item(i).is_none()) {
        ed.selected = None;
    }

    widgets::help_line(
        ui,
        "Place your devices where they are in front of you: on, beside or below the monitors. Every LED takes \
         the colour the effect or the wallpaper has at its place, so that the lighting continues the picture \
         beyond the screens.",
    );
    ui.add_space(theme::GAP_L);
    toolbar(ui, ed, &scene, fetched.as_ref());
    ui.add_space(theme::GAP_S);
    ui.horizontal_top(|ui| {
        // Top-down inside the row: the list is a column beside the canvas, not a second row.
        let column = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(Vec2::new(LIST_WIDTH, CANVAS_HEIGHT), column, |ui| {
            ui.set_width(LIST_WIDTH);
            kit::card(ui, |ui| device_list(ui, ctx, ed, &scene));
        });
        canvas(ui, ctx, ed, &scene);
    });
    kit::section_title(ui, None, SELECTED_TITLE, None);
    match ed.selected.and_then(|i| scene.item(i)) {
        Some(item) => kit::card(ui, |ui| inspector(ui, ctx, &scene, item, &mut ed.picking)),
        None => {
            widgets::hint(ui, "Select a device (in the list or on the canvas) to set its exact place, size and shape.")
        }
    }
    let appended = ctx.doc.appended_items(&scene.list).len();
    if appended > 0 {
        widgets::hint(ui, &format!("{appended} device(s) added by your administrator are not shown here."));
    }
}

/// The grip in front of a device that can be dragged onto the canvas.
fn drag_handle(ui: &mut Ui) {
    icons::show(ui, Symbol::GripVertical, icons::SIZE_SMALL, ui.visuals().weak_text_color());
}

fn toolbar(ui: &mut Ui, ed: &mut DeviceLayoutEditor, scene: &Scene<'_>, fetched: Option<&Fetched>) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Fit").on_hover_text("Show all monitors and devices").clicked() {
            ed.fit = true;
        }
        let zoom = ed.view.map_or(0.0, |v| v.scale * 100.0);
        let zoom_out = "Zoom out (or Ctrl + mouse wheel over the canvas)";
        if icons::icon_button(ui, true, Symbol::Minus, zoom_out, icons::SIZE_SMALL, true).clicked()
            && let Some(v) = ed.view.as_mut()
        {
            v.scale = (v.scale / 1.25).max(layout::MIN_SCALE);
            ed.fitted = None;
        }
        ui.label(RichText::new(format!("{zoom:.0} %")).weak())
            .on_hover_text("Points on the screen per 100 desktop pixels");
        let zoom_in = "Zoom in (or Ctrl + mouse wheel over the canvas)";
        if icons::icon_button(ui, true, Symbol::Plus, zoom_in, icons::SIZE_SMALL, true).clicked()
            && let Some(v) = ed.view.as_mut()
        {
            v.scale = (v.scale * 1.25).min(layout::MAX_SCALE);
            ed.fitted = None;
        }
        ui.separator();
        widgets::checkbox(ui, &mut ed.snap_grid, "Snap to grid");
        widgets::combo("device-layout-grid").width(70.0).selected_text(format!("{} px", ed.grid)).show_ui(ui, |ui| {
            for g in GRIDS {
                ui.selectable_value(&mut ed.grid, g, format!("{g} px"));
            }
        });
        widgets::checkbox(ui, &mut ed.snap_edges, "Snap to edges").on_hover_text(
            "Edges and centres snap to the edges of monitors and other devices. Hold Alt to place freely.",
        );
        ui.separator();
        widgets::checkbox(ui, &mut ed.live_colors, "Live colours").on_hover_text(
            "Show each LED in the colour the running FX service gives it (asked for once a second while this \
             window has the focus).",
        );
        if icons::button(ui, true, Symbol::RefreshCw, crate::strings::REFRESH, true)
            .on_hover_text("Ask the FX service and the window manager again (colours, devices and monitors)")
            .clicked()
        {
            // Asked on the next frame.
            ed.refresh();
            ui.ctx().request_repaint();
        }
        let status = match fetched.map(|f| &f.live) {
            None => RichText::new("asking the FX service…").weak(),
            Some(Ok(live)) if live.image.is_some() && ed.live_colors => RichText::new("● live").color(widgets::ok()),
            Some(Ok(_)) if !ed.live_colors => RichText::new("static preview").weak(),
            Some(Ok(_)) => RichText::new("static preview: the LEDs are off or RGB is disabled").weak(),
            Some(Err(_)) => RichText::new("static preview: the FX service is not running").weak(),
        };
        let resp = ui.label(status);
        if let Some(Err(e)) = fetched.map(|f| &f.live) {
            resp.on_hover_text(e);
        }
        if scene.monitors.is_empty() {
            let text = RichText::new("no monitors known yet").color(widgets::warning());
            icons::label(ui, Symbol::TriangleAlert, widgets::warning(), text);
        }
    });
}

/// The state of a device as a coloured dot.
fn state_sign(ui: &mut Ui, live: Option<&LiveDevice>) {
    rgb_status::dot(ui, rgb_status::view(live, tessera_rgb::now_ms()).level);
}

fn device_tooltip(item: &Item, live: Option<&LiveDevice>) -> String {
    rgb_status::tooltip(&item.device.name, item.device.backend, live, tessera_rgb::now_ms())
}

fn device_list(ui: &mut Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor, scene: &Scene<'_>) {
    ui.set_min_height(CANVAS_HEIGHT - LIST_INSET);
    egui::ScrollArea::vertical().id_salt("device-layout-list").max_height(CANVAS_HEIGHT - LIST_INSET).show(ui, |ui| {
        ui.label(RichText::new("On the canvas").strong());
        let placed: Vec<&Item> = scene.items.iter().filter(|i| i.on_desktop()).collect();
        if placed.is_empty() {
            widgets::hint(ui, "None yet: drag a device from below onto the canvas.");
        }
        for item in placed {
            ui.horizontal(|ui| {
                let live = scene.live_device(item);
                state_sign(ui, live);
                let selected = ed.selected == Some(item.index);
                if ui.selectable_label(selected, &item.device.name).on_hover_text(device_tooltip(item, live)).clicked()
                {
                    ed.selected = Some(item.index);
                }
            });
        }
        ui.add_space(theme::GAP_L);
        ui.label(RichText::new("Not placed yet").strong()).on_hover_text(
            "Devices with canvas coordinates (x, y, width, height) or without a place. They are drawn dashed where \
             they sample now (on the sampled monitor). Drag one onto the canvas or press Place.",
        );
        let unplaced: Vec<&Item> = scene.items.iter().filter(|i| !i.on_desktop()).collect();
        let found = scene.live.map(|l| layout::found_controllers(l, &scene.items)).unwrap_or_default();
        if unplaced.is_empty() && found.is_empty() {
            widgets::hint(ui, "Every device is placed.");
        }
        for item in unplaced {
            let editable = scene.editable(ctx, item.index);
            ui.horizontal(|ui| {
                state_sign(ui, scene.live_device(item));
                let id = egui::Id::new(("device-layout-drag", item.index));
                let label = |ui: &mut Ui| {
                    let selected = ed.selected == Some(item.index);
                    ui.horizontal(|ui| {
                        drag_handle(ui);
                        ui.selectable_label(selected, &item.device.name)
                    })
                    .inner
                };
                let resp = if editable {
                    ui.dnd_drag_source(id, Payload::Device(item.index, item.table.clone()), label).response
                } else {
                    label(ui)
                };
                if resp.on_hover_text(device_tooltip(item, scene.live_device(item))).clicked() {
                    ed.selected = Some(item.index);
                }
                if ui
                    .add_enabled(editable, egui::Button::new("Place").small())
                    .on_hover_text("Put it on the desktop canvas where it samples now")
                    .clicked()
                {
                    let rect = item.rect(&scene.legacy);
                    let table = layout::placed_table(&item.table, &rect, item.rotation());
                    replace_device(ctx, &scene.list.index(item.index), table);
                    ed.selected = Some(item.index);
                }
            });
        }
        for (k, device) in found.into_iter().enumerate() {
            ui.horizontal(|ui| {
                state_sign(ui, Some(device));
                // Identical controllers have the same name.
                let id = egui::Id::new(("device-layout-found", k, &device.name));
                let payload = Payload::Found { name: device.name.clone(), backend: device.backend };
                let resp = if scene.locked {
                    ui.horizontal(|ui| {
                        drag_handle(ui);
                        ui.label(&device.name)
                    })
                    .inner
                } else {
                    let label = |ui: &mut Ui| {
                        drag_handle(ui);
                        ui.label(&device.name)
                    };
                    ui.dnd_drag_source(id, payload, |ui| ui.horizontal(label)).response
                };
                resp.on_hover_text(
                    "Found by OpenRGB and added automatically. Drag it onto the canvas to place it: that adds it to \
                     the devices of your file.",
                );
            });
        }
    });
}

/// The screen position of desktop point `p`.
fn screen(view: &View, origin: Pos2, p: [f32; 2]) -> Pos2 {
    let [x, y] = view.to_screen([origin.x, origin.y], p);
    Pos2::new(x, y)
}

/// The topmost device under `p` (the selected one is drawn on top).
fn device_at(scene: &Scene<'_>, selected: Option<usize>, p: [f32; 2], tolerance: f32) -> Option<usize> {
    let hit = |i: &&Item| layout::contains(&i.rect(&scene.legacy), i.rotation(), p, tolerance);
    if let Some(item) = selected.and_then(|s| scene.item(s)).filter(hit) {
        return Some(item.index);
    }
    scene.items.iter().rev().find(hit).map(|i| i.index)
}

/// Snapping for this drag: the edges of the monitors and of the devices that do not move, and
/// the grid (Alt turns both off).
fn snapping(ed: &DeviceLayoutEditor, scene: &Scene<'_>, moving: usize, alt: bool) -> (SnapTargets, Option<f32>) {
    if alt {
        return (SnapTargets::default(), None);
    }
    let targets = if ed.snap_edges {
        let others = scene
            .items
            .iter()
            .filter(|i| i.index != moving && i.on_desktop())
            .map(|i| i.rect(&scene.legacy).rotated_bounds(i.rotation()));
        SnapTargets::edges(scene.monitors.iter().map(|m| m.rect).chain(others))
    } else {
        SnapTargets::default()
    };
    (targets, ed.snap_grid.then_some(ed.grid))
}

/// Replaces the table of a device in one step of its own (Place, a menu entry): not joined to
/// the arrow-key moves or values just before.
fn replace_device(ctx: &mut Ctx<'_>, path: &KeyPath, table: Table) {
    ctx.doc.end_edit();
    ctx.set(path, Value::Table(table));
    ctx.doc.end_edit();
}

/// Starts a drag at desktop point `p`: a handle of the selected device, a device, or the
/// picture. Dragging a device starts an undo step of its own ([`DeviceEdit::begin`]).
fn start_drag(ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor, scene: &Scene<'_>, view: &View, p: [f32; 2]) -> Drag {
    let tolerance = view.px(HANDLE + 2.0);
    if let Some(item) = ed.selected.and_then(|s| scene.item(s)).filter(|i| scene.editable(ctx, i.index)) {
        let rect = item.rect(&scene.legacy);
        let handle = layout::rotation_handle(&rect, item.rotation(), view.px(ROTATE_DISTANCE));
        if (handle[0] - p[0]).hypot(handle[1] - p[1]) <= tolerance {
            let edit = DeviceEdit::begin(ctx.doc, item.index, item.table.clone());
            return Drag::Rotate { edit, start: rect };
        }
        if let Some(corner) = layout::corner_at(&rect, item.rotation(), p, tolerance) {
            let edit = DeviceEdit::begin(ctx.doc, item.index, item.table.clone());
            return Drag::Resize { edit, corner, start: rect, rotation: item.rotation() };
        }
    }
    match device_at(scene, ed.selected, p, view.px(2.0)) {
        Some(index) => {
            ed.selected = Some(index);
            match scene.item(index).filter(|_| scene.editable(ctx, index)) {
                Some(item) => Drag::Move {
                    edit: DeviceEdit::begin(ctx.doc, index, item.table.clone()),
                    start: item.rect(&scene.legacy),
                    rotation: item.rotation(),
                    grab: p,
                },
                None => Drag::Pan,
            }
        }
        None => Drag::Pan,
    }
}

/// Applies a drag to desktop point `p`: the new table of the device. The drag ends when the
/// device is no longer where it started (the file was reloaded meanwhile).
fn drag_to(
    ctx: &mut Ctx<'_>,
    ed: &mut DeviceLayoutEditor,
    scene: &Scene<'_>,
    view: &View,
    p: [f32; 2],
    mods: egui::Modifiers,
) {
    let threshold = view.px(SNAP_POINTS);
    let Some(mut drag) = ed.drag.take() else { return };
    let (edit, table) = match &mut drag {
        Drag::Move { edit, start, rotation, grab } => {
            let (targets, grid) = snapping(ed, scene, edit.index, mods.alt);
            let (rect, guides) =
                layout::moved(start, *rotation, [p[0] - grab[0], p[1] - grab[1]], &targets, threshold, grid);
            ed.guides = guides;
            let table = layout::placed_table(&edit.start, &rect, *rotation);
            (edit, table)
        }
        Drag::Resize { edit, corner, start, rotation } => {
            let (targets, grid) = snapping(ed, scene, edit.index, mods.alt);
            // The dragged corner snaps to edges while the device is not turned.
            let mut p = p;
            ed.guides.clear();
            if *rotation == 0.0 {
                let point = DesktopRect::new(p[0], p[1], 0.0, 0.0);
                let ([dx, dy], guides) = layout::snap_move(&point, &targets, threshold, None);
                p = [p[0] + dx, p[1] + dy];
                ed.guides = guides;
            }
            let rect = layout::resized(start, *rotation, *corner, p, mods.shift, grid);
            let table = layout::placed_table(&edit.start, &rect, *rotation);
            (edit, table)
        }
        Drag::Rotate { edit, start } => {
            let rotation = layout::rotation_towards(start.center(), p, !mods.alt);
            ed.guides.clear();
            let table = layout::placed_table(&edit.start, start, rotation);
            (edit, table)
        }
        Drag::Pan => {
            ed.drag = Some(drag);
            return;
        }
    };
    match edit.write(ctx.doc, &scene.list, table) {
        Ok(true) => ed.drag = Some(drag),
        // Another device (or a changed one) is at its place now: the drag is over.
        Ok(false) => ed.guides.clear(),
        Err(e) => {
            ctx.error(e.to_string());
            ed.drag = Some(drag);
        }
    }
}

/// Places a device dropped from the list at desktop point `p`.
fn drop_at(ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor, scene: &Scene<'_>, payload: &Payload, p: [f32; 2]) {
    ctx.doc.end_edit();
    match payload {
        Payload::Device(index, table) => {
            // Only if it is still the device that was taken (the file may have been reloaded).
            let Some(item) = scene.item(*index).filter(|i| crate::value::same_table(&i.table, table)) else { return };
            let rect = layout::default_rect(item.device.backend, item.device.razer_device, p, &scene.monitors);
            ctx.set(&scene.list.index(*index), Value::Table(layout::placed_table(&item.table, &rect, item.rotation())));
            ed.selected = Some(*index);
        }
        Payload::Found { name, backend } => {
            let rect = layout::default_rect(*backend, None, p, &scene.monitors);
            let len = ctx.doc.own_items(&scene.list).len();
            ctx.insert(&scene.list, len, Value::Table(layout::new_device(name, *backend, &rect, &scene.items)));
            ed.selected = Some(len);
        }
    }
    ctx.doc.end_edit();
}

#[allow(clippy::too_many_lines)]
fn canvas(ui: &mut Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor, scene: &Scene<'_>) {
    let width = ui.available_width().max(240.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CANVAS_HEIGHT), Sense::click_and_drag());
    let origin = rect.min;
    let size = [rect.width(), rect.height()];
    let resized = ed.fitted.is_some_and(|f| (f[0] - size[0]).abs() > 0.5 || (f[1] - size[1]).abs() > 0.5);
    if ed.fit || ed.view.is_none() || resized {
        let rects: Vec<(DesktopRect, f32)> =
            scene.items.iter().map(|i| (i.rect(&scene.legacy), i.rotation())).collect();
        ed.view = Some(View::fit(layout::content_bounds(&scene.monitors, &rects), size, FIT_MARGIN));
        ed.fit = false;
        ed.fitted = Some(size);
    }
    let mut view = ed.view.unwrap_or_default();
    let to_desktop = |view: &View, s: Pos2| view.to_desktop([origin.x, origin.y], [s.x, s.y]);

    // Zoom with Ctrl + wheel (or a pinch) around the pointer.
    if let Some(at) = resp.hover_pos() {
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 {
            view.zoom_at([origin.x, origin.y], [at.x, at.y], zoom);
            ed.fitted = None;
        }
    }
    let mods = ui.input(|i| i.modifiers);
    if resp.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
        ed.drag = Some(match press {
            Some(p) if !resp.dragged_by(egui::PointerButton::Middle) => {
                start_drag(ctx, ed, scene, &view, to_desktop(&view, p))
            }
            _ => Drag::Pan,
        });
    }
    if resp.dragged() {
        match ed.drag {
            Some(Drag::Pan) => {
                let d = resp.drag_delta();
                view.pan([d.x, d.y]);
                ed.fitted = None;
            }
            Some(_) => {
                if let Some(p) = resp.interact_pointer_pos() {
                    drag_to(ctx, ed, scene, &view, to_desktop(&view, p), mods);
                }
            }
            None => {}
        }
    }
    if resp.drag_stopped() {
        ctx.doc.end_edit();
        ed.drag = None;
        ed.guides.clear();
    }
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        ed.selected = device_at(scene, ed.selected, to_desktop(&view, p), view.px(2.0));
    }
    // Arrow keys move the selected device by a pixel (with Shift by the grid step).
    if resp.hovered()
        && ed.drag.is_none()
        && ui.ctx().memory(|m| m.focused().is_none())
        && let Some(item) = ed.selected.and_then(|s| scene.item(s)).filter(|i| scene.editable(ctx, i.index))
    {
        let step = if mods.shift { ed.grid } else { 1.0 };
        let mut delta = [0.0, 0.0];
        ui.input_mut(|i| {
            for (key, d) in [
                (egui::Key::ArrowLeft, [-step, 0.0]),
                (egui::Key::ArrowRight, [step, 0.0]),
                (egui::Key::ArrowUp, [0.0, -step]),
                (egui::Key::ArrowDown, [0.0, step]),
            ] {
                if i.consume_key(mods, key) {
                    delta = [delta[0] + d[0], delta[1] + d[1]];
                }
            }
        });
        if delta != [0.0, 0.0] {
            let r = item.rect(&scene.legacy);
            let moved = DesktopRect::new(r.x + delta[0], r.y + delta[1], r.width, r.height);
            ctx.set(
                &scene.list.index(item.index),
                Value::Table(layout::placed_table(&item.table, &moved, item.rotation())),
            );
        }
    }
    // While something is dragged from the list the canvas is not "hovered": take the pointer.
    let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|p| rect.contains(*p));
    let hover_payload = resp.dnd_hover_payload::<Payload>();
    if let Some(payload) = resp.dnd_release_payload::<Payload>()
        && let Some(p) = pointer
    {
        drop_at(ctx, ed, scene, &payload, to_desktop(&view, p));
    }
    ed.view = Some(view);

    // ---- drawing ----------------------------------------------------------------------------
    // The monochrome palette: the canvas like a card, the monitors in the page colour with a
    // light edge, the devices and their names in the text colour, the selection in the accent.
    let painter = ui.painter_at(rect);
    let p = theme::palette();
    painter.rect(rect, theme::RADIUS, p.surface, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
    draw_grid(&painter, ed, &view, rect);
    let (text, weak, accent) = (p.text, p.weak, p.accent_fg);
    for m in &scene.monitors {
        let r = Rect::from_min_max(
            screen(&view, origin, [m.rect.x, m.rect.y]),
            screen(&view, origin, [m.rect.right(), m.rect.bottom()]),
        );
        painter.rect(r, 2.0, p.bg, Stroke::new(1.5_f32, weak), egui::StrokeKind::Inside);
        let mut label = format!("{}  {}\n{} × {}", m.index, m.name, m.rect.width, m.rect.height);
        if m.primary {
            label.push_str("  · primary");
        }
        if m.index == scene.sample_monitor {
            label.push_str("  · sampled");
        }
        painter.text(r.left_top() + Vec2::new(6.0, 4.0), Align2::LEFT_TOP, label, FontId::proportional(11.0), weak);
    }
    draw_canvas_image(ui, &painter, ed, &view, origin, ctx.live.rgb_seq, scene.live);
    for item in
        scene.items.iter().filter(|i| ed.selected != Some(i.index)).chain(ed.selected.and_then(|s| scene.item(s)))
    {
        draw_device(&painter, ed, scene, &view, origin, item, text, accent);
    }
    if let Some(item) = ed.selected.and_then(|s| scene.item(s)).filter(|i| scene.editable(ctx, i.index)) {
        draw_handles(&painter, &view, origin, item, &scene.legacy, accent);
    }
    for guide in &ed.guides {
        let stroke = Stroke::new(1.0_f32, accent);
        match *guide {
            Guide::Vertical(x) => {
                let s = screen(&view, origin, [x, 0.0]).x;
                painter.vline(s, rect.y_range(), stroke);
            }
            Guide::Horizontal(y) => {
                let s = screen(&view, origin, [0.0, y]).y;
                painter.hline(rect.x_range(), s, stroke);
            }
        }
    }
    if let (Some(payload), Some(p)) = (hover_payload, pointer) {
        let at = to_desktop(&view, p);
        let r = match &*payload {
            Payload::Device(index, _) => scene
                .item(*index)
                .map(|i| layout::default_rect(i.device.backend, i.device.razer_device, at, &scene.monitors)),
            Payload::Found { backend, .. } => Some(layout::default_rect(*backend, None, at, &scene.monitors)),
        };
        if let Some(r) = r {
            let s =
                Rect::from_min_max(screen(&view, origin, [r.x, r.y]), screen(&view, origin, [r.right(), r.bottom()]));
            painter.rect_stroke(s, 2.0, Stroke::new(1.5_f32, accent), egui::StrokeKind::Middle);
        }
    }
    painter.text(
        rect.left_bottom() + Vec2::new(8.0, -6.0),
        Align2::LEFT_BOTTOM,
        "Drag devices to move them · corners resize · the round handle turns · Ctrl + wheel zooms · drag the \
         background to pan · arrow keys nudge",
        FontId::proportional(11.0),
        weak,
    );
}

/// The grid of the snapping, where its lines are at least a few points apart.
fn draw_grid(painter: &egui::Painter, ed: &DeviceLayoutEditor, view: &View, rect: Rect) {
    if !ed.snap_grid || view.scale <= 0.0 {
        return;
    }
    let mut step = ed.grid;
    while step * view.scale < 16.0 {
        step *= 5.0;
        if step > 1.0e6 {
            return;
        }
    }
    let stroke = Stroke::new(1.0_f32, theme::palette().border);
    let top_left = view.to_desktop([rect.min.x, rect.min.y], [rect.min.x, rect.min.y]);
    let bottom_right = view.to_desktop([rect.min.x, rect.min.y], [rect.max.x, rect.max.y]);
    let mut x = (top_left[0] / step).floor() * step;
    while x <= bottom_right[0] {
        painter.vline(rect.min.x + (x - view.offset[0]) * view.scale, rect.y_range(), stroke);
        x += step;
    }
    let mut y = (top_left[1] / step).floor() * step;
    while y <= bottom_right[1] {
        painter.hline(rect.x_range(), rect.min.y + (y - view.offset[1]) * view.scale, stroke);
        y += step;
    }
}

/// The last canvas image of the FX service, faintly where it lies on the desktop.
fn draw_canvas_image(
    ui: &Ui,
    painter: &egui::Painter,
    ed: &mut DeviceLayoutEditor,
    view: &View,
    origin: Pos2,
    seq: u64,
    live: Option<&LiveData>,
) {
    let (Some(live), true) = (live, ed.live_colors) else { return };
    let (Some(image), Some(frame)) = (&live.image, &live.frame) else { return };
    // A new texture only for a new answer of the FX service.
    if !matches!(&ed.texture, Some((_, at)) if *at == seq) {
        let color = egui::ColorImage::from_rgb(image.size(), &image.rgb_bytes());
        match &mut ed.texture {
            Some((texture, at)) => {
                texture.set(color, egui::TextureOptions::LINEAR);
                *at = seq;
            }
            None => ed.texture = Some((ui.ctx().load_texture("rgb-canvas", color, egui::TextureOptions::LINEAR), seq)),
        }
    }
    if let Some((texture, _)) = &ed.texture {
        let a = frame.area;
        let r = Rect::from_min_max(screen(view, origin, [a.x, a.y]), screen(view, origin, [a.right(), a.bottom()]));
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(texture.id(), r, uv, Color32::from_white_alpha(70));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_device(
    painter: &egui::Painter,
    ed: &DeviceLayoutEditor,
    scene: &Scene<'_>,
    view: &View,
    origin: Pos2,
    item: &Item,
    text: Color32,
    accent: Color32,
) {
    let rect = item.rect(&scene.legacy);
    let corners: Vec<Pos2> = rect.rotated_corners(item.rotation()).iter().map(|c| screen(view, origin, *c)).collect();
    let selected = ed.selected == Some(item.index);
    let outline = if selected { accent } else { text.gamma_multiply(0.7) };
    let stroke = Stroke::new(if selected { 2.0_f32 } else { 1.2 }, outline);
    if item.on_desktop() {
        painter.add(Shape::convex_polygon(corners.clone(), accent.gamma_multiply(0.12), stroke));
    } else {
        // Canvas coordinates: dashed, where it samples now.
        let mut closed = corners.clone();
        closed.push(corners[0]);
        painter.extend(Shape::dashed_line(&closed, stroke, 6.0, 4.0));
    }
    // The LEDs, in the colour the FX service gives them (if it is known).
    let live = scene.live_device(item);
    let points = layout::led_points(item, live, &scene.legacy);
    let spacing = rect.width.min(rect.height).max(1.0) * view.scale / (points.len() as f32).sqrt().max(1.0);
    let radius = (spacing * 0.35).clamp(1.5, 5.0);
    let colors = scene.live.filter(|_| ed.live_colors);
    for (i, p) in points.iter().enumerate() {
        let s = screen(view, origin, *p);
        let fill = colors
            .and_then(|l| l.color_at(*p))
            .map_or_else(|| text.gamma_multiply(0.55), |[r, g, b]| Color32::from_rgb(r, g, b));
        painter.circle_filled(s, radius, fill);
        if i == 0 {
            // The first LED is ringed, so the direction shows.
            painter.circle_stroke(s, radius + 2.0, Stroke::new(1.0_f32, outline));
        }
    }
    let top_left =
        corners.iter().fold(Pos2::new(f32::INFINITY, f32::INFINITY), |a, c| Pos2::new(a.x.min(c.x), a.y.min(c.y)));
    // The name on a plate in the page colour, readable over the live colours and the monitors.
    let galley = painter.layout_no_wrap(item.device.name.clone(), FontId::proportional(12.0), text);
    let at = top_left + Vec2::new(0.0, -2.0 - galley.size().y);
    let plate = Rect::from_min_size(at, galley.size()).expand2(Vec2::new(3.0, 1.0));
    painter.rect_filled(plate, 3.0, theme::palette().bg.gamma_multiply(0.85));
    painter.galley(at, galley, text);
    // A device with a problem shows it on the canvas too (details in the list's tooltip).
    rgb_status::canvas_dot(painter, top_left + Vec2::new(-10.0, -9.0), live, tessera_rgb::now_ms());
}

fn draw_handles(
    painter: &egui::Painter,
    view: &View,
    origin: Pos2,
    item: &Item,
    legacy: &DesktopRect,
    accent: Color32,
) {
    let rect = item.rect(legacy);
    let stroke = Stroke::new(1.5_f32, accent);
    // Handles in the page colour with an edge in the accent (light on dark, dark on light).
    let fill = theme::palette().bg;
    for c in rect.rotated_corners(item.rotation()) {
        let s = screen(view, origin, c);
        painter.rect(Rect::from_center_size(s, Vec2::splat(HANDLE * 2.0)), 1.0, fill, stroke, egui::StrokeKind::Middle);
    }
    let center = rect.center();
    let top = tessera_config::desktop_space::rotate_point([center[0], rect.y], center, item.rotation());
    let handle = layout::rotation_handle(&rect, item.rotation(), view.px(ROTATE_DISTANCE));
    let (a, b) = (screen(view, origin, top), screen(view, origin, handle));
    painter.line_segment([a, b], stroke);
    painter.circle(b, HANDLE + 1.0, fill, stroke);
}

/// One labelled row of the inspector.
fn row(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    label: &str,
    help: &str,
    editor: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) {
    widgets::row(ui, ctx, path, label, Some(help), editor);
}

/// Two numbers stored as `[a, b]` (whole pixels).
fn pair(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: [f32; 2], labels: [&str; 2], min: f64) {
    let mut v = current.map(f64::from);
    let mut changed = false;
    let mut stopped = false;
    let unset = widgets::is_unset(ctx, path);
    ui.horizontal(|ui| {
        for (value, label) in v.iter_mut().zip(labels) {
            let before = *value;
            // A value outside the range stays as it is until it is edited.
            let resp = widgets::add_value(
                ui,
                unset,
                egui::DragValue::new(value)
                    .speed(1.0)
                    .range(min..=100_000.0)
                    .clamp_existing_to_range(false)
                    .max_decimals(0)
                    .prefix(format!("{label} "))
                    .suffix(" px"),
            );
            changed |= resp.changed() && value.to_bits() != before.to_bits();
            stopped |= resp.drag_stopped() || resp.lost_focus();
        }
    });
    if changed {
        ctx.set(path, Value::Array(v.iter().map(|x| Value::Integer(x.round() as i64)).collect()));
    }
    if stopped {
        ctx.doc.end_edit();
    }
}

/// Whether a device is (or can be) one zone of a controller, so that zones are placed one by one:
/// the devices whose backend reads `zone` (OpenRGB, Gigabyte Fusion 2, WLED), also without a zone
/// yet.
fn zoned(item: &Item) -> bool {
    item.device.backend.uses("zone")
}

/// The LED shapes with their names in the editor.
const SHAPES: [(LedLayout, &str, &str); 8] = [
    (
        LedLayout::Auto,
        "As on the device",
        "The device's own geometry (keys of a keyboard, LEDs of a mouse or cooler); a line without one",
    ),
    (LedLayout::Horizontal, "Line, left to right", "A strip through the middle of the rectangle"),
    (LedLayout::Vertical, "Line, top to bottom", "A strip through the middle of the rectangle"),
    (
        LedLayout::Ring,
        "Around the edge",
        "Clockwise from a corner (the top-left one unless another is set), e.g. a monitor backlight",
    ),
    (LedLayout::Circle, "Circle", "Clockwise from the top, e.g. a fan"),
    (LedLayout::Matrix, "Matrix", "Rows of LEDs (set the columns)"),
    (LedLayout::Point, "One point", "Every LED at the centre: one colour, e.g. a lamp or a microphone"),
    (
        LedLayout::Custom,
        "Custom positions",
        "The positions listed in leds = [[x, y], …] (edit them on the device's page under Devices)",
    ),
];

/// The name of a ring's start corner in the editor.
const fn corner_name(corner: Corner) -> &'static str {
    match corner {
        Corner::TopLeft => "Top left",
        Corner::TopRight => "Top right",
        Corner::BottomRight => "Bottom right",
        Corner::BottomLeft => "Bottom left",
    }
}

fn layout_name(layout: LedLayout) -> &'static str {
    SHAPES.iter().find(|(l, _, _)| *l == layout).map_or("", |(_, name, _)| *name)
}

fn layout_value(layout: LedLayout) -> Value {
    Value::String(serde_json::to_value(layout).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default())
}

#[allow(clippy::too_many_lines)]
fn inspector(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    scene: &Scene<'_>,
    item: &Item,
    picking: &mut Option<(KeyPath, PickedFile)>,
) {
    let path = scene.list.index(item.index);
    let editable = scene.editable(ctx, item.index);
    let live = scene.live_device(item);
    ui.horizontal(|ui| {
        state_sign(ui, live);
        ui.label(RichText::new(&item.device.name).strong().size(widgets::SECTION_SIZE))
            .on_hover_text(device_tooltip(item, live));
        if let Some(n) = live.and_then(|l| l.led_count) {
            ui.label(RichText::new(format!("{n} LEDs")).weak());
        }
        widgets::problem_icon(ui, ctx, &path);
        if !editable {
            ui.label(
                RichText::new(format!("{} locked by your administrator", crate::strings::LOCKED))
                    .color(widgets::warning()),
            );
        }
        let mut items = vec![
            widgets::MenuItem::new(0, "Remove from the canvas")
                .hint("It uses canvas coordinates (x, y, width, height) on the sampled monitor again")
                .disabled_if((!item.on_desktop()).then_some("It is not on the canvas.")),
            widgets::MenuItem::new(1, "Turn back upright")
                .disabled_if((item.rotation() == 0.0).then_some("It is not turned.")),
        ];
        if zoned(item) {
            items.push(
                widgets::MenuItem::new(2, "Duplicate for another zone")
                    .hint(
                        "A copy with its own name for the same controller: give it another zone (or, with OpenRGB, \
                         use it for a second identical controller) and place it on its own",
                    )
                    .separated(),
            );
        }
        if editable && let Some(choice) = widgets::menu(ui, &items) {
            match choice {
                2 => {
                    let copy = layout::duplicate(item, &scene.items, &scene.legacy);
                    ctx.insert(&scene.list, item.index + 1, Value::Table(copy));
                    ctx.doc.end_edit();
                }
                0 => replace_device(ctx, &path, layout::unplaced_table(&item.table)),
                _ => replace_device(ctx, &path, layout::placed_table(&item.table, &item.rect(&scene.legacy), 0.0)),
            }
        }
    });
    // Placed devices: where they are, their size, rotation and LED shape. Every device: the fields
    // of its backend, like its subpage on the Devices page shows them.
    let placed = item.on_desktop().then(|| item.rect(&scene.legacy));
    match placed {
        None => {
            ui.horizontal(|ui| {
                widgets::hint(
                    ui,
                    &format!(
                        "Uses canvas coordinates on monitor {} (drawn dashed). Put it on the desktop to place it \
                         freely.",
                        scene.sample_monitor
                    ),
                );
                if ui.add_enabled(editable, egui::Button::new("Place on the desktop")).clicked() {
                    let table = layout::placed_table(&item.table, &item.rect(&scene.legacy), item.rotation());
                    replace_device(ctx, &path, table);
                }
            });
        }
        Some(rect) => {
            if let Some((monitor, offset)) = layout::monitor_of(&scene.monitors, &rect) {
                widgets::hint(
                    ui,
                    &format!(
                        "Near monitor {} ({}): {:.0} px right and {:.0} px below its top-left corner.",
                        monitor.index, monitor.name, offset[0], offset[1]
                    ),
                );
            }
        }
    }
    ui.add_enabled_ui(editable, |ui| {
        widgets::grid(ui, (&path, "device-layout"), |ui| {
            if let Some(rect) = placed {
                geometry_rows(ui, ctx, &path, item, rect);
            }
            device_rows(ui, ctx, &path, (item.device.backend, &device_fields(item)), picking);
        });
        // Keys of another backend (or LED layout) that are set: why they do nothing, and Remove.
        generic::unused_set_fields(ui, ctx, &path);
    });
}

/// The rows of a placed device: position, size, rotation, mirroring, LED shape and order.
fn geometry_rows(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, item: &Item, rect: DesktopRect) {
    let p = path.key("position");
    row(ui, ctx, &p, "Position", "Top-left corner in desktop pixels (before the rotation).", |ui, ctx| {
        pair(ui, ctx, &p, [rect.x, rect.y], ["x", "y"], -100_000.0);
    });
    let p = path.key("size");
    row(ui, ctx, &p, "Size", "Width and height in desktop pixels.", |ui, ctx| {
        pair(ui, ctx, &p, [rect.width, rect.height], ["w", "h"], 1.0);
    });
    let p = path.key("rotation");
    row(ui, ctx, &p, "Rotation", "Clockwise, in degrees, around the centre.", |ui, ctx| {
        let before = f64::from(item.rotation());
        let mut v = before;
        let resp = widgets::add_value(
            ui,
            widgets::is_unset(ctx, &p),
            egui::DragValue::new(&mut v)
                .speed(0.5)
                .range(-360.0..=360.0)
                .clamp_existing_to_range(false)
                .max_decimals(1)
                .suffix(" °"),
        );
        // The rotation replaces the whole table, like the arrow keys: a step of its own.
        if resp.drag_started() || resp.gained_focus() {
            ctx.doc.end_edit();
        }
        if resp.changed() && v.to_bits() != before.to_bits() {
            let table = layout::placed_table(&item.table, &rect, v as f32);
            ctx.set(path, Value::Table(table));
        }
        if resp.drag_stopped() || resp.lost_focus() {
            ctx.doc.end_edit();
        }
    });
    let p = path.key("flip_x");
    row(
        ui,
        ctx,
        &p,
        "Mirror",
        "Mirror the LED positions inside the rectangle (e.g. a device seen from behind).",
        |ui, ctx| {
            ui.horizontal(|ui| {
                for (key, label, current) in
                    [("flip_x", "left ↔ right", item.device.flip_x), ("flip_y", "top ↕ bottom", item.device.flip_y)]
                {
                    let mut v = current;
                    if widgets::checkbox(ui, &mut v, label).changed() {
                        let k = path.key(key);
                        if v { ctx.set(&k, Value::Boolean(true)) } else { ctx.reset(&k) }
                    }
                }
            });
        },
    );
    let p = path.key("layout");
    row(ui, ctx, &p, "LED shape", "How the LEDs are spread over the rectangle.", |ui, ctx| {
        let current = item.device.layout;
        let shown = widgets::value_text(layout_name(current), widgets::is_unset(ctx, &p));
        widgets::combo(&p).width(200.0).selected_text(shown).show_ui(ui, |ui| {
            for (shape, name, help) in SHAPES {
                let disabled = shape == LedLayout::Custom && item.device.leds.is_empty() && current != shape;
                let resp = ui.add_enabled(!disabled, egui::Button::selectable(current == shape, name));
                if resp.on_hover_text(help).clicked() && current != shape {
                    ctx.set(&p, layout_value(shape));
                }
            }
        });
    });
    if item.device.layout == LedLayout::Ring {
        let p = path.key("start_corner");
        row(
            ui,
            ctx,
            &p,
            "Start corner",
            "The corner where the first LED sits; the LEDs run clockwise from it (Reverse order: counter-clockwise).",
            |ui, ctx| {
                let current = item.device.start_corner;
                let shown = widgets::value_text(corner_name(current), widgets::is_unset(ctx, &p));
                widgets::combo(&p).width(200.0).selected_text(shown).show_ui(ui, |ui| {
                    for corner in Corner::ALL {
                        if ui.add(egui::Button::selectable(current == corner, corner_name(corner))).clicked()
                            && current != corner
                        {
                            // The default (top-left) is not written.
                            if corner == Corner::TopLeft {
                                ctx.reset(&p);
                            } else {
                                ctx.set(&p, Value::String(corner.name().to_owned()));
                            }
                        }
                    }
                });
            },
        );
    }
    if item.device.layout == LedLayout::Matrix {
        let p = path.key("columns");
        row(ui, ctx, &p, "Columns", "LEDs per row of the matrix.", |ui, ctx| {
            let current = i64::from(item.device.columns.unwrap_or(0));
            widgets::edit_int(ui, ctx, &p, current, Some(1), Some(10_000));
        });
    }
    let p = path.key("reverse");
    row(ui, ctx, &p, "Reverse order", "The last LED first (a strip that runs the other way).", |ui, ctx| {
        widgets::edit_bool(ui, ctx, &p, item.device.reverse);
    });
}

/// The keys of [`tessera_config::fx::RGB_BACKEND_KEYS`] the inspector shows for a device: those its
/// backend reads and that apply to it ([`crate::choices::rgb_device_fields`]: no LED count for a
/// fixed zone of a Fusion 2 board), in the backend's order. A device's subpage on the Devices
/// page shows the same ones.
fn device_fields(item: &Item) -> Vec<&'static str> {
    backend_keys(item.device.backend, &item.table)
}

/// The keys of [`tessera_config::fx::RGB_BACKEND_KEYS`] that `backend` reads and that apply to
/// the device `table`, in the backend's order (see [`device_fields`]).
fn backend_keys(backend: RgbBackend, table: &Table) -> Vec<&'static str> {
    let unused = crate::choices::rgb_device_fields(table);
    backend.fields().iter().copied().filter(|k| !unused.iter().any(|u| u.key == *k)).collect()
}

/// The label and the help line of a backend key in the inspector, in the words of the backend.
fn field_text(backend: RgbBackend, key: &str) -> (&'static str, &'static str) {
    match (key, backend) {
        ("match", RgbBackend::Openrgb) => (
            "Controller",
            "The controller in OpenRGB: a part of its name, \"Name #2\" the second of several (not set: the device's \
             name).",
        ),
        ("match", _) => (
            "USB device",
            "vid:pid or a part of the product name of the device on this PC (not set: the first suitable device).",
        ),
        ("zone", RgbBackend::Openrgb) => {
            ("Zone", "One zone of the controller as OpenRGB names it, e.g. Logo (not set: the whole controller).")
        }
        ("zone", RgbBackend::Wled) => (
            "Zone",
            "A segment of the WLED controller, by its name or number (not set: the whole strip). Duplicate the device \
             for the other segments and place each on its own.",
        ),
        ("zone", _) => (
            "Zone",
            "An addressable header D_LED1–D_LED4 (an LED strip) or a fixed zone LED1–LED8 of the board (not set: \
             the board's fixed zones together).",
        ),
        ("led_count", RgbBackend::Govee) => {
            ("Sampled points", "Points averaged into the light's one colour (default 1).")
        }
        ("led_count", RgbBackend::GigabyteFusion2) => ("LED count", "The number of LEDs on the strip of this header."),
        ("led_count", RgbBackend::Wled) => {
            ("LED count", "The number of LEDs of the whole strip (not set: asked from the controller).")
        }
        ("led_count", _) => ("LED count", "The number of LEDs (not set: asked from the controller)."),
        ("host", RgbBackend::Openrgb) => ("Server", "The OpenRGB server of this device (not set: [rgb.openrgb])."),
        ("host", _) => ("Address", "The device's host name or IP address in the network."),
        ("port", _) => ("Port", "Not set: the backend's standard port."),
        ("token", _) => ("API token", "The token of the Nanoleaf OpenAPI (see docs/rgb.md for pairing)."),
        ("razer_device", _) => ("Razer device", "Which kind of Razer Chroma device it is."),
        ("layout_file", _) => (
            "Layout file",
            "keyboard.json of the keyboard in the QMK sources: the key positions for SignalRGB's firmware module.",
        ),
        _ => ("", ""),
    }
}

/// The rows of the backend keys of a device ([`device_fields`]), with the choices of the generic
/// editor (the OpenRGB controllers, the recognised USB devices, the Fusion 2 zones, …).
fn device_rows(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    (backend, keys): (RgbBackend, &[&'static str]),
    picking: &mut Option<(KeyPath, PickedFile)>,
) {
    let schema = ctx.doc.schema_arc();
    for &key in keys {
        let p = path.key(key);
        let (label, help) = field_text(backend, key);
        row(ui, ctx, &p, label, help, |ui, ctx| {
            if key == "layout_file" {
                layout_file_editor(ui, ctx, &p, picking);
            } else if let Some(node) = schema.node_at(&p, Some(ctx.doc.user())) {
                generic::simple_editor(ui, ctx, &p, node);
            }
        });
    }
}

/// The file kinds of the QMK layout file dialog.
const JSON_FILES: &[&str] = &["json"];

/// The QMK layout file of a device (`layout_file`): its path (removed from the file when the
/// field is emptied) and **Browse…** for the Windows file dialog.
fn layout_file_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, picking: &mut Option<(KeyPath, PickedFile)>) {
    let current = ctx.value(path).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let mut text = current.clone();
    let field = widgets::field(&mut text)
        .hint_text("C:\\Users\\me\\qmk_firmware\\keyboards\\…\\keyboard.json")
        .desired_width(260.0);
    let resp = ui.add(field);
    if resp.changed() && text != current {
        if text.trim().is_empty() { ctx.reset(path) } else { ctx.set(path, Value::String(text)) }
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
    let open = picking.is_some();
    if ui
        .add_enabled(!open, egui::Button::new("Browse…"))
        .on_hover_text("Choose the keyboard.json (or info.json) of the keyboard in the QMK sources")
        .clicked()
    {
        let dialog = crate::platform::pick_file("Choose the QMK layout file of the keyboard", "JSON files", JSON_FILES);
        *picking = Some((path.clone(), dialog));
    }
}

/// Takes the answer of an open file dialog: the chosen file goes to the key it was opened for.
fn take_picked_file(ui: &Ui, ctx: &mut Ctx<'_>, picking: &mut Option<(KeyPath, PickedFile)>) {
    let Some((key, rx)) = picking.as_ref() else { return };
    let (key, answer) = (key.clone(), rx.try_recv());
    match answer {
        Ok(Ok(Some(file))) => {
            ctx.doc.end_edit();
            ctx.set(&key, Value::String(file.display().to_string()));
            ctx.doc.end_edit();
            *picking = None;
        }
        Ok(Ok(None)) | Err(TryRecvError::Disconnected) => *picking = None,
        Ok(Err(e)) => {
            ctx.error(e);
            *picking = None;
        }
        // The dialog is still open: look again in a moment.
        Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(Duration::from_millis(150)),
    }
}

/// What a backend is for (the "New device" row, the description of a device's subpage).
pub(crate) const fn backend_hint(backend: RgbBackend) -> &'static str {
    match backend {
        RgbBackend::Openrgb => "A device of an OpenRGB server: RAM, graphics cards and hundreds of others",
        RgbBackend::Wled => "A WLED controller in the network (LED strips)",
        RgbBackend::Razer => "A Razer device through Razer Synapse on this PC",
        RgbBackend::Nanoleaf => "Nanoleaf panels in the network",
        RgbBackend::Govee => "A Govee light with LAN control",
        RgbBackend::Qmk => "A QMK keyboard with Tessera's or SignalRGB's RGB module (USB)",
        RgbBackend::Roccat => "A Roccat Kone Aimo mouse (USB)",
        RgbBackend::CorsairHydro => "A Corsair Hydro cooler with Corsair Link (USB)",
        RgbBackend::HyperxMic => "A HyperX QuadCast microphone (USB)",
        RgbBackend::GigabyteFusion2 => {
            "The RGB Fusion 2 controller of a Gigabyte mainboard: its headers and zones (USB)"
        }
    }
}

/// Asks the FX service for the device status while the Devices page is shown (`devices`: the
/// file has RGB devices) and the window has the focus: when nothing was asked yet, then every
/// [`STATUS_POLL`] (the Device layout page asks on its own schedule; both share the time asked).
fn poll_status(ui: &Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor, devices: bool) {
    if !devices {
        return;
    }
    let now = Instant::now();
    let focused = ui.input(|i| i.focused);
    let due = ed.polled.is_none_or(|at| focused && now >= at + STATUS_POLL);
    let queued = ctx.state.actions.iter().any(|a| matches!(a, Action::Job(Job::RgbPreview)));
    if due && !ctx.live.rgb_pending {
        ed.polled = Some(now);
        if !queued {
            ctx.act(Action::Job(Job::RgbPreview));
        }
    }
    if focused {
        let next = ed.polled.map_or(STATUS_POLL, |at| (at + STATUS_POLL).saturating_duration_since(now));
        ui.ctx().request_repaint_after(next.max(Duration::from_millis(100)));
    }
}

/// What the Devices page (and each device's subpage) does every frame: it takes the answer of
/// an open file dialog (the QMK layout file) and asks the FX service for the device status.
pub(crate) fn poll_devices(ui: &Ui, ctx: &mut Ctx<'_>) {
    let mut ed = std::mem::take(&mut ctx.state.device_layout);
    take_picked_file(ui, ctx, &mut ed.picking);
    let devices = !ctx.doc.own_items(&KeyPath::parse("rgb.devices")).is_empty();
    poll_status(ui, ctx, &mut ed, devices);
    ctx.state.device_layout = ed;
}

/// The keys of a device every backend reads, in the card "Device" of its subpage.
const DEVICE_KEYS: [&str; 3] = ["name", "backend", "enabled"];
/// The colour calibration of a device, in the card "Colour".
const COLOUR_KEYS: [&str; 3] = ["brightness", "gamma", "white_point"];

/// The status a device of the file has in the FX service's last answer (`None`: not reported,
/// or the FX service does not run).
pub(crate) fn live_device(ctx: &Ctx<'_>, device: &Value) -> Option<LiveDevice> {
    let name = device.get("name").and_then(Value::as_str).unwrap_or_default();
    let backend = device.get("backend").and_then(Value::as_str).and_then(RgbBackend::from_name)?;
    match &ctx.live.rgb {
        Some(Fetched { live: Ok(l), .. }) => l.device(name, backend).cloned(),
        _ => None,
    }
}

/// The editor of the device `index` of `rgb.devices` on its subpage of the Devices page: its
/// status (with "Retry now"), its name and backend, the fields of its backend (with the choices
/// of the OpenRGB controllers and the USB devices, and **Browse…** for a QMK layout file), the
/// LED layout and placement, the colour calibration and the keys that are set but not used.
pub(crate) fn device_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, index: usize) {
    let mut ed = std::mem::take(&mut ctx.state.device_layout);
    device_editor_body(ui, ctx, &mut ed, index);
    ctx.state.device_layout = ed;
}

fn device_editor_body(ui: &mut Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor, index: usize) {
    let list = KeyPath::parse("rgb.devices");
    let path = list.index(index);
    let Some(element) = ctx.doc.own_items(&list).get(index).cloned() else { return };
    let table = element.as_table().cloned().unwrap_or_default();
    let backend = table.get("backend").and_then(Value::as_str).and_then(RgbBackend::from_name);
    let live = live_device(ctx, &element);
    kit::section(ui, "Status", None, |ui| rgb_status::panel(ui, ctx, live.as_ref(), tessera_rgb::now_ms()));
    let locked = ctx.locked(&list);
    ui.add_enabled_ui(!locked, |ui| {
        kit::section_at(ui, ctx, &path, "Device", None, |ui, ctx| generic::fields(ui, ctx, &path, &DEVICE_KEYS));
        kit::section(ui, "Connection", Some("How Tessera finds the device and talks to it."), |ui| match backend {
            Some(b) => {
                let keys = backend_keys(b, &table);
                if keys.is_empty() {
                    widgets::hint(ui, "This device needs nothing else.");
                } else {
                    widgets::grid(ui, (&path, "connection"), |ui| {
                        device_rows(ui, ctx, &path, (b, &keys), &mut ed.picking);
                    });
                }
            }
            None => widgets::hint(ui, "Choose the backend above: it decides what is asked here."),
        });
        let mut skip: Vec<&str> = DEVICE_KEYS.to_vec();
        skip.extend(tessera_config::fx::RGB_BACKEND_KEYS);
        skip.extend(COLOUR_KEYS);
        let keys = generic::section_keys(ctx, &path, &skip);
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        kit::section(
            ui,
            "LEDs and placement",
            Some("How the LEDs are spread over the device and where it is. Placing it is easier on the canvas."),
            |ui| {
                generic::fields(ui, ctx, &path, &keys);
                ui.add_space(theme::GAP_S);
                if kit::link(ui, "Place it on the Device layout page").clicked() {
                    ed.select(index);
                    ctx.act(Action::Open(super::pages::Page::DeviceLayout, None));
                }
            },
        );
        kit::section(ui, "Colour", None, |ui| generic::fields(ui, ctx, &path, &COLOUR_KEYS));
        // Keys of another backend (or LED layout) that are set: why they do nothing, and Remove.
        generic::unused_set_fields(ui, ctx, &path);
    });
}

/// The "New device" row of the Devices page: the backend first (with what it is for), then a
/// name, then **Add device**. Returns the index of the device added.
pub(crate) fn new_device(ui: &mut Ui, ctx: &mut Ctx<'_>) -> Option<usize> {
    let mut ed = std::mem::take(&mut ctx.state.device_layout);
    let added = new_device_row(ui, ctx, &mut ed);
    ctx.state.device_layout = ed;
    added
}

fn new_device_row(ui: &mut Ui, ctx: &mut Ctx<'_>, ed: &mut DeviceLayoutEditor) -> Option<usize> {
    let list = KeyPath::parse("rgb.devices");
    let own = ctx.doc.own_items(&list);
    let len = own.len();
    let mut added = None;
    ui.add_enabled_ui(!ctx.locked(&list), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Backend");
            widgets::combo("rgb-new-device-backend").selected_text(ed.new_backend.label()).width(170.0).show_ui(
                ui,
                |ui| {
                    for b in RgbBackend::ALL {
                        ui.selectable_value(&mut ed.new_backend, b, b.label()).on_hover_text(backend_hint(b));
                    }
                },
            );
            ui.label("Name");
            let field = widgets::field(&mut ed.new_name).hint_text(ed.new_backend.label()).desired_width(160.0);
            ui.add(field).on_hover_text("The device's name (shown on its tile and in the status)");
            let add = ui.button("Add device").on_hover_text("Adds the device and opens it, to set its fields.");
            if add.clicked() {
                let table = layout::configured_device(&ed.new_name, ed.new_backend, &layout::items(&own));
                ctx.doc.end_edit();
                ctx.insert(&list, len, Value::Table(table));
                ctx.doc.end_edit();
                ed.new_name.clear();
                added = Some(len);
            }
        });
        widgets::help_line(ui, backend_hint(ed.new_backend));
    });
    added
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tessera_config::fx::RGB_BACKEND_KEYS;

    use super::*;
    use crate::choices::UsbChoice;
    use crate::ui::test_support::{doc, render, shows};
    use crate::ui::widgets::{Live, UiState};

    /// The inspector of the device `index` of `text`, drawn with `live`: its texts.
    fn inspect(text: &str, index: usize, live: &Live) -> (Vec<String>, crate::document::Document) {
        let mut d = doc(text);
        let mut state = UiState::default();
        state.device_layout.selected = Some(index);
        let texts = render(&mut d, &mut state, live, editor);
        (texts, d)
    }

    fn placed(name: &str, backend: RgbBackend, extra: &str) -> String {
        format!(
            "[[rgb.devices]]\nname = \"{name}\"\nbackend = \"{}\"\nposition = [0, 1200]\nsize = [400, 100]\n{extra}",
            backend.name()
        )
    }

    /// The inspector shows the fields of the device's backend and no others, like the generic
    /// device's subpage (and the Fusion 2 LED count only for an LED strip header).
    #[test]
    fn the_inspector_shows_only_the_fields_of_the_backend() {
        let live = Live::default();
        for backend in RgbBackend::ALL {
            let zone = if backend == RgbBackend::GigabyteFusion2 { "zone = \"D_LED1\"\n" } else { "" };
            let text = placed("dev", backend, zone);
            let item = Item::new(0, &toml::from_str::<Table>(&text).unwrap()["rgb"]["devices"][0]);
            let item = item.unwrap();
            assert_eq!(device_fields(&item), backend.fields(), "{backend:?}");
            let (texts, d) = inspect(&text, 0, &live);
            assert!(shows(&texts, "Position"), "{backend:?}: {texts:?}");
            for key in RGB_BACKEND_KEYS {
                let (label, _) = field_text(backend, key);
                if backend.uses(key) {
                    assert!(shows(&texts, label), "{backend:?} shows {key} ({label}): {texts:?}");
                } else if !backend.fields().iter().any(|k| field_text(backend, k).0 == label) {
                    assert!(!shows(&texts, label), "{backend:?} hides {key} ({label}): {texts:?}");
                }
            }
            assert!(!d.is_dirty(), "{backend:?}: showing changes nothing");
        }
        // A fixed zone of a Fusion 2 board has no LED count.
        let board = placed("board", RgbBackend::GigabyteFusion2, "zone = \"LED2\"\n");
        let item = Item::new(0, &toml::from_str::<Table>(&board).unwrap()["rgb"]["devices"][0]);
        assert_eq!(device_fields(&item.unwrap()), ["match", "zone"]);
        let (texts, _) = inspect(&board, 0, &live);
        assert!(!shows(&texts, "LED count"), "{texts:?}");
        // A key of another backend that is set: shown as not used, with its reason; kept.
        let cooler = placed("cooler", RgbBackend::CorsairHydro, "host = \"10.0.0.2\"\n");
        let (texts, d) = inspect(&cooler, 0, &live);
        assert!(shows(&texts, crate::strings::NOT_USED) && shows(&texts, "Not used by Corsair Hydro devices"));
        assert!(!d.is_dirty() && d.user_value(&KeyPath::parse("rgb.devices[0].host")).is_some());
    }

    /// C1/C2/C3: the zone of a Fusion 2 device is a choice (also before a zone is set), the
    /// `match` of a USB device offers the recognised devices of its backend.
    #[test]
    fn zones_and_usb_devices_are_choices() {
        let board = placed("board", RgbBackend::GigabyteFusion2, "");
        let (texts, _) = inspect(&board, 0, &Live::default());
        assert!(shows(&texts, "Zone") && shows(&texts, crate::strings::NOT_SET), "{texts:?}");
        let board = placed("board", RgbBackend::GigabyteFusion2, "zone = \"D_LED2\"\nled_count = 30\n");
        let (texts, _) = inspect(&board, 0, &Live::default());
        assert!(shows(&texts, "D_LED2") && shows(&texts, "LED count"), "{texts:?}");
        let usb = vec![
            UsbChoice {
                id: "1b1c:0c17".into(),
                name: "Corsair Hydro H115i Platinum".into(),
                backend: Some(RgbBackend::CorsairHydro),
            },
            UsbChoice { id: "1e7d:2e2c".into(), name: "Roccat Kone Aimo".into(), backend: Some(RgbBackend::Roccat) },
        ];
        let live = Live { usb_devices: Some(usb), ..Live::default() };
        let cooler = placed("cooler", RgbBackend::CorsairHydro, "match = \"1b1c:0c17\"\n");
        let (texts, d) = inspect(&cooler, 0, &live);
        assert!(shows(&texts, "USB device") && shows(&texts, "1b1c:0c17 (Corsair Hydro H115i Platinum)"), "{texts:?}");
        assert!(!d.is_dirty());
        let ram = placed("ram", RgbBackend::Openrgb, "match = \"Trident Z Neo\"\n");
        let (texts, _) = inspect(&ram, 0, &live);
        assert!(shows(&texts, "Controller") && shows(&texts, "Trident Z Neo"), "{texts:?}");
        // Devices that are not on the canvas show their fields too.
        let (texts, _) = inspect("[[rgb.devices]]\nname = \"kbd\"\nbackend = \"qmk\"\n", 0, &live);
        assert!(shows(&texts, "Place on the desktop") && shows(&texts, "Layout file"), "{texts:?}");
        assert!(shows(&texts, "Browse…"));
    }

    /// A WLED device can be one zone (segment) of its controller, without an LED count then; a
    /// ring shows its start corner, other shapes do not.
    #[test]
    fn a_wled_zone_and_the_start_corner_of_a_ring() {
        let wall = placed(
            "Wall",
            RgbBackend::Wled,
            "host = \"wall.example.internal\"\nzone = \"Zone 1\"\nlayout = \"ring\"\nstart_corner = \"top-right\"\n",
        );
        let item = Item::new(0, &toml::from_str::<Table>(&wall).unwrap()["rgb"]["devices"][0]).unwrap();
        assert_eq!(device_fields(&item), ["host", "port", "zone"]);
        assert!(zoned(&item), "it can be duplicated for another zone");
        let (texts, d) = inspect(&wall, 0, &Live::default());
        assert!(shows(&texts, "Zone") && shows(&texts, "Zone 1") && !shows(&texts, "LED count"), "{texts:?}");
        assert!(shows(&texts, "Start corner") && shows(&texts, "Top right"), "{texts:?}");
        assert!(!d.is_dirty());
        let strip = placed("Strip", RgbBackend::Wled, "host = \"strip.example.internal\"\nlayout = \"vertical\"\n");
        let (texts, _) = inspect(&strip, 0, &Live::default());
        assert!(!shows(&texts, "Start corner") && shows(&texts, "LED count"), "{texts:?}");
        // A ring without a start corner starts at the top-left one.
        let ring = placed("Ring", RgbBackend::Wled, "host = \"ring.example.internal\"\nlayout = \"ring\"\n");
        let (texts, _) = inspect(&ring, 0, &Live::default());
        assert!(shows(&texts, "Start corner") && shows(&texts, "Top left"), "{texts:?}");
    }

    /// C6: a position, size or rotation outside the range of its field stays as it is.
    #[test]
    fn values_out_of_range_are_kept_by_the_inspector() {
        let text = "[[rgb.devices]]\nname = \"far\"\nbackend = \"wled\"\nposition = [-200000, 50]\nsize = [400, 100]\n\
                    rotation = 500\n";
        let (texts, d) = inspect(text, 0, &Live::default());
        assert!(shows(&texts, "Rotation"), "{texts:?}");
        assert!(!d.is_dirty());
        assert_eq!(d.user_value(&KeyPath::parse("rgb.devices[0].rotation")).and_then(Value::as_integer), Some(500));
    }

    /// C17: the file chosen in the dialog becomes the layout file of the device it was opened for.
    #[test]
    fn a_chosen_layout_file_is_stored() {
        let mut d = doc("[[rgb.devices]]\nname = \"kbd\"\nbackend = \"qmk\"\n");
        let key = KeyPath::parse("rgb.devices[0].layout_file");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(Some(PathBuf::from("C:\\qmk\\keyboard.json")))).unwrap();
        let picking = std::cell::RefCell::new(Some((key.clone(), rx)));
        render(&mut d, &mut UiState::default(), &Live::default(), |ui, ctx| {
            take_picked_file(ui, ctx, &mut picking.borrow_mut());
        });
        assert!(picking.borrow().is_none());
        assert_eq!(d.user_value(&key).and_then(Value::as_str), Some("C:\\qmk\\keyboard.json"));
        // The device's subpage shows the layout file with Browse…; the "New device" row asks for
        // the backend first.
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), |ui, ctx| device_editor(ui, ctx, 0));
        assert!(shows(&texts, "Layout file") && shows(&texts, "Browse…"), "{texts:?}");
        assert!(shows(&texts, "C:\\qmk\\keyboard.json"), "{texts:?}");
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), |ui, ctx| {
            let _ = new_device(ui, ctx);
        });
        assert!(shows(&texts, "Backend") && shows(&texts, "Add device"), "{texts:?}");
    }

    fn monitor(id: &str, x: f32) -> Monitor {
        Monitor {
            index: 0,
            id: id.into(),
            name: id.into(),
            rect: DesktopRect::new(x, 0.0, 1920.0, 1080.0),
            primary: false,
        }
    }

    /// P12v2-N3: an arrangement that changes during a drag fits the view once the drag ends; the
    /// window manager is asked again right away.
    #[test]
    fn a_new_arrangement_during_a_drag_fits_the_view_after_it() {
        let now = Instant::now();
        let two = [monitor("A", 0.0), monitor("B", 1920.0)];
        let mut ed = DeviceLayoutEditor::default();
        follow_arrangement(&mut ed, &[monitor("A", 0.0)], false, now);
        ed.fit = false;
        ed.drag = Some(Drag::Pan);
        follow_arrangement(&mut ed, &two, false, now);
        assert!(!ed.fit, "not while the drag lasts");
        assert!(ed.refresh_monitors);
        // Later frames of the drag see the new arrangement as the current one.
        follow_arrangement(&mut ed, &two, false, now);
        assert!(!ed.fit);
        ed.drag = None;
        follow_arrangement(&mut ed, &two, false, now);
        assert!(ed.fit, "fitted once the drag ended");
        ed.fit = false;
        follow_arrangement(&mut ed, &two, false, now);
        assert!(!ed.fit, "only once");
        // Without a drag: fitted at once.
        follow_arrangement(&mut ed, &[monitor("A", 0.0)], false, now);
        assert!(ed.fit);
    }

    /// Draws the editor `frames` times in a window `width` points wide; the texts of the last
    /// frame with where they are.
    fn editor_frames(
        egui_ctx: &egui::Context,
        d: &mut crate::document::Document,
        state: &mut UiState,
        width: f32,
        frames: usize,
    ) -> Vec<(String, egui::Color32, egui::Rect)> {
        let live = Live::default();
        let mut out = None;
        for _ in 0..frames {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 900.0))),
                ..egui::RawInput::default()
            };
            out = Some(egui_ctx.run(input, |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                    editor(ui, &mut ctx);
                });
            }));
        }
        out.map(|o| crate::ui::test_support::drawn_texts(&o)).unwrap_or_default()
    }

    /// The device list is a column beside the canvas (one device below the other, not a row
    /// across half the page), and the view is fitted again when the canvas gets another size,
    /// until somebody zooms or pans.
    #[test]
    fn the_list_is_a_column_and_the_view_follows_the_canvas() {
        let device = |name: &str, x: i32| {
            format!(
                "[[rgb.devices]]\nname = \"{name}\"\nbackend = \"wled\"\nposition = [{x}, 1200]\nsize = [3000, 300]\n"
            )
        };
        let mut d = doc(&format!("{}{}", device("first", 0), device("second", 3200)));
        let mut state = UiState::default();
        let egui_ctx = crate::ui::test_support::themed(egui::Theme::Dark);
        let texts = editor_frames(&egui_ctx, &mut d, &mut state, 1000.0, 3);
        let in_list =
            |name: &str| texts.iter().find(|(t, _, r)| t == name && r.left() < LIST_WIDTH + 40.0).map(|(_, _, r)| *r);
        let (Some(title), Some(first), Some(second), Some(unplaced)) =
            (in_list("On the canvas"), in_list("first"), in_list("second"), in_list("Not placed yet"))
        else {
            panic!("the list shows its titles and devices: {texts:?}");
        };
        assert!(first.top() >= title.bottom() - 0.5, "{title:?} {first:?}");
        assert!(second.top() >= first.bottom() - 0.5, "one below the other: {first:?} {second:?}");
        assert!(unplaced.top() >= second.bottom() - 0.5, "{second:?} {unplaced:?}");
        assert!((first.left() - second.left()).abs() < 1.0, "in one column: {first:?} {second:?}");
        // A wider window: fitted again (the content is limited by the width here).
        let narrow = state.device_layout.view.map(|v| v.scale).unwrap_or_default();
        editor_frames(&egui_ctx, &mut d, &mut state, 1600.0, 2);
        let wide = state.device_layout.view.map(|v| v.scale).unwrap_or_default();
        assert!(wide > narrow * 1.2, "{narrow} -> {wide}");
        // After a zoom the view stays when the window changes.
        state.device_layout.fitted = None;
        editor_frames(&egui_ctx, &mut d, &mut state, 1000.0, 2);
        let kept = state.device_layout.view.map(|v| v.scale).unwrap_or_default();
        assert!((kept - wide).abs() < f32::EPSILON, "{wide} -> {kept}");
        assert!(!d.is_dirty(), "drawing changes nothing");
    }

    /// P12v2-N1: while the window manager's snapshot does not fit the FX service's monitors (two
    /// monitors of the same size changed places: same rectangles), it is asked again, at most
    /// every `IDLE_POLL`; the view stays.
    #[test]
    fn an_outdated_snapshot_is_fetched_again_now_and_then() {
        let now = Instant::now();
        let mut ed = DeviceLayoutEditor::default();
        let swapped = [monitor("B", 0.0), monitor("A", 1920.0)];
        ed.arrangement = vec![monitor("A", 0.0), monitor("B", 1920.0)];
        ed.fit = false;
        follow_arrangement(&mut ed, &swapped, true, now);
        assert!(ed.refresh_monitors && !ed.fit, "same rectangles: asked again, the view stays");
        ed.refresh_monitors = false;
        ed.monitors_asked = Some(now);
        follow_arrangement(&mut ed, &swapped, true, now + Duration::from_secs(1));
        assert!(!ed.refresh_monitors, "not again at once");
        follow_arrangement(&mut ed, &swapped, true, now + IDLE_POLL);
        assert!(ed.refresh_monitors);
        ed.refresh_monitors = false;
        follow_arrangement(&mut ed, &swapped, false, now + IDLE_POLL * 3);
        assert!(!ed.refresh_monitors, "nothing to do once the snapshot fits");
    }
}

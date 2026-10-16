//! The widgets tab of the wallpaper page (`[[wallpaper.widgets]]`): the list of widgets with
//! their "⋯" menus, the "New widget" row and the editor of the selected widget with a live
//! preview. The preview runs the same simulation as the renderer (`tessera_config::trace`),
//! driven by a made-up beat ([`tessera_config::trace::simulated_input`]).

use std::fmt;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, RichText, Sense, Shape, Stroke, Ui, Vec2};
use serde::de::DeserializeOwned;
use tessera_config::bar::BarMonitor;
use tessera_config::trace::{Trace, TraceSettings, TraceState, glow_radius, simulated_input};
use tessera_config::widget::{
    AMPLITUDE_RANGE, DOT_SIZE_RANGE, DotAfterSilence, MAX_WIDGETS, POSITION_RANGE, SILENCE_TIMEOUT_RANGE, SPEED_RANGE,
    THICKNESS_RANGE, TraceDirection, TraceMode, WallpaperWidget, WidgetKind,
};
use tessera_core::snapshot::MonitorSnapshot;
use toml::{Table, Value};

use crate::keypath::{KeyPath, Seg};

use crate::choices::Source;

use super::widgets::{self, Ctx, ElementOp, MenuItem};

/// Width of the preview in points (at most).
const PREVIEW_WIDTH: f32 = 640.0;
/// Frame interval of the preview animation.
const PREVIEW_FRAME: Duration = Duration::from_millis(33);
/// The monitor the preview stands for when the window manager does not report one.
const PREVIEW_MONITOR: [f32; 2] = [1920.0, 1080.0];

/// The preview of one widget.
struct Preview {
    /// The widget shown (its position in the list).
    index: usize,
    trace: Trace,
    /// Simulated time in seconds.
    time: f64,
}

/// State of the widgets tab (not part of the configuration).
#[derive(Default)]
pub(crate) struct WidgetEditor {
    /// The widget being edited.
    pub selected: Option<usize>,
    /// The kind chosen in the "New widget" row.
    new_kind: WidgetKind,
    /// The monitor chosen in the "New widget" row (`None` = every monitor).
    new_monitor: Option<usize>,
    preview: Option<Preview>,
}

impl fmt::Debug for WidgetEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WidgetEditor")
            .field("selected", &self.selected)
            .field("new_kind", &self.new_kind)
            .field("new_monitor", &self.new_monitor)
            .finish_non_exhaustive()
    }
}

/// A field of a widget table, `None` when it is missing or unusable.
fn field<T: DeserializeOwned>(table: &Value, key: &str) -> Option<T> {
    table.get(key).and_then(|v| v.clone().try_into().ok())
}

/// The widget of a `[[wallpaper.widgets]]` table, with defaults for missing or unusable values.
pub(crate) fn widget_of(table: &Value) -> WallpaperWidget {
    let d = WallpaperWidget::default();
    WallpaperWidget {
        kind: field(table, "kind").unwrap_or(d.kind),
        name: field(table, "name").unwrap_or(d.name),
        enabled: field(table, "enabled").unwrap_or(d.enabled),
        monitors: field(table, "monitors").unwrap_or(d.monitors),
        position: field(table, "position").unwrap_or(d.position),
        direction: field(table, "direction").unwrap_or(d.direction),
        speed: field(table, "speed").unwrap_or(d.speed),
        amplitude: field(table, "amplitude").unwrap_or(d.amplitude),
        mode: field(table, "mode").unwrap_or(d.mode),
        sensitivity: field(table, "sensitivity").unwrap_or(d.sensitivity),
        jitter: field(table, "jitter").unwrap_or(d.jitter),
        silence_threshold: field(table, "silence_threshold").unwrap_or(d.silence_threshold),
        silence_timeout: field(table, "silence_timeout").unwrap_or(d.silence_timeout),
        color: field(table, "color").unwrap_or(d.color),
        thickness: field(table, "thickness").unwrap_or(d.thickness),
        glow: field(table, "glow").unwrap_or(d.glow),
        dot_size: field(table, "dot_size").unwrap_or(d.dot_size),
        dot_after_silence: field(table, "dot_after_silence").unwrap_or(d.dot_after_silence),
        opacity: field(table, "opacity").unwrap_or(d.opacity),
    }
}

/// The table a new widget starts with: its kind and, when chosen, its monitor.
pub(crate) fn new_widget_table(kind: WidgetKind, monitor: Option<usize>) -> Value {
    let mut t = Table::new();
    t.insert("kind".into(), Value::String(kind.as_str().into()));
    if let Some(m) = monitor {
        t.insert("monitors".into(), Value::Array(vec![Value::Integer(i64::try_from(m).unwrap_or(0))]));
    }
    Value::Table(t)
}

/// A name for the kind in the user interface.
const fn kind_label(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::AudioTrace => "Audio trace (heart monitor)",
    }
}

/// The monitors as a short text: "all monitors", "monitor 1", "monitors 0, primary".
fn monitors_text(monitors: &[BarMonitor]) -> String {
    let one = |m: &BarMonitor| match m {
        BarMonitor::Index(i) => i.to_string(),
        BarMonitor::Primary => "primary".to_owned(),
        BarMonitor::Name(n) => format!("\"{n}\""),
    };
    match monitors {
        [] => "all monitors".to_owned(),
        [m] => format!("monitor {}", one(m)),
        many => format!("monitors {}", many.iter().map(one).collect::<Vec<_>>().join(", ")),
    }
}

/// A slider value as written to the file: rounded to `decimals`.
fn rounded(v: f32, decimals: i32) -> Value {
    let k = 10f64.powi(decimals);
    Value::Float((f64::from(v) * k).round() / k)
}

/// A slider over a range of [`tessera_config::widget`] (the one the configuration allows) that
/// stores its value at `path` (one undo step per drag). A value outside the range is shown as it
/// is and only changed when the slider is used (the problems list reports it).
fn slider(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: f32, range: (f32, f32), suffix: &str) {
    let mut v = current;
    // Ranges over orders of magnitude (speed 0.01–2, thickness 0.5–20) are logarithmic.
    let logarithmic = range.0 > 0.0 && range.1 / range.0 >= 20.0;
    let slider = egui::Slider::new(&mut v, range.0..=range.1)
        .clamping(egui::SliderClamping::Edits)
        .logarithmic(logarithmic)
        .max_decimals(2)
        .suffix(suffix);
    let resp = ui.add(slider);
    if resp.changed() && v.to_bits() != current.to_bits() {
        ctx.set(path, rounded(v, 3));
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// The range of the values from 0 to 1 (glow, opacity, sensitivity, jitter, silence threshold).
const UNIT: (f32, f32) = (0.0, 1.0);

/// A combo box of fixed choices stored as text.
fn choice(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: &str, options: &[(&str, &str)]) {
    let shown = options.iter().find(|(v, _)| *v == current).map_or(current, |(_, label)| *label);
    egui::ComboBox::from_id_salt(path).selected_text(shown).width(200.0).show_ui(ui, |ui| {
        for (value, label) in options {
            if ui.selectable_label(*value == current, *label).clicked() && *value != current {
                ctx.set(path, Value::String((*value).to_owned()));
            }
        }
    });
}

/// A monitor the monitor list of a widget offers, with its label and hint.
#[derive(Debug, Clone, PartialEq)]
struct MonitorOption {
    monitor: BarMonitor,
    label: String,
    hint: Option<String>,
}

/// The monitors a widget can be shown on ([`Source::Monitors`]: the names of the `[[monitors]]`
/// entries and the connected monitors, from the window manager or else the FX service), then
/// `"primary"` and the entries of `current` that are none of them; and the note of the source
/// when it knows no connected monitor.
fn monitor_options(ctx: &Ctx<'_>, path: &KeyPath, current: &[BarMonitor]) -> (Vec<MonitorOption>, Option<String>) {
    let found = crate::choices::choices(Source::Monitors, &path.index(0), &ctx.known());
    let mut out: Vec<MonitorOption> = Vec::new();
    for c in &found.items {
        let monitor = match &c.value {
            Value::Integer(i) => usize::try_from(*i).ok().map(BarMonitor::Index),
            Value::String(n) => Some(BarMonitor::Name(n.clone())),
            _ => None,
        };
        if let Some(monitor) = monitor {
            out.push(MonitorOption { monitor, label: c.label.clone(), hint: c.hint.clone() });
        }
    }
    out.push(MonitorOption {
        monitor: BarMonitor::Primary,
        label: "primary".into(),
        hint: Some("The primary monitor, whichever it is".into()),
    });
    for m in current {
        if !out.iter().any(|o| o.monitor == *m) {
            let label = monitors_text(std::slice::from_ref(m)).trim_start_matches("monitor ").to_owned();
            out.push(MonitorOption { monitor: m.clone(), label, hint: Some("Listed in the file".into()) });
        }
    }
    let live = found.items.iter().any(|c| c.value.is_integer());
    (out, (!live).then(|| found.note.unwrap_or_else(|| crate::strings::NEEDS_DAEMON.to_owned())))
}

/// A monitor typed into the "other monitor" field: an index, `primary` or a name.
fn parse_monitor(text: &str) -> Option<BarMonitor> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    Some(match t.parse::<usize>() {
        Ok(i) => BarMonitor::Index(i),
        Err(_) if t.eq_ignore_ascii_case("primary") => BarMonitor::Primary,
        Err(_) => BarMonitor::Name(t.to_owned()),
    })
}

/// The size of a monitor in pixels and its DPI scale (1.0 = 96 DPI, clamped like the renderer
/// does): the monitor `index`, else the first one reported, else 1920×1080 at 100 %.
fn monitor_geometry(monitors: &[MonitorSnapshot], index: Option<usize>) -> ([f32; 2], f32) {
    index
        .and_then(|i| monitors.iter().find(|m| m.index == i))
        .or_else(|| monitors.first())
        .filter(|m| m.rect.width > 0 && m.rect.height > 0)
        .map_or((PREVIEW_MONITOR, 1.0), |m| {
            let scale = if m.dpi > 0 { (m.dpi as f32 / 96.0).clamp(0.5, 4.0) } else { 1.0 };
            ([m.rect.width as f32, m.rect.height as f32], scale)
        })
}

/// What a "⋯" menu of a widget does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetOp {
    Duplicate,
    Element(ElementOp),
}

fn widget_menu(ui: &mut Ui, index: usize, len: usize) -> Option<WidgetOp> {
    let full = (len >= MAX_WIDGETS).then_some("There are already as many widgets as possible.");
    let mut items = vec![MenuItem::new(WidgetOp::Duplicate, "Duplicate").disabled_if(full)];
    items.extend(widgets::element_items(index, len, "Remove widget").into_iter().map(|i| MenuItem {
        action: WidgetOp::Element(i.action),
        label: i.label,
        disabled: i.disabled,
        hint: i.hint,
        separator: i.separator,
    }));
    widgets::menu(ui, &items)
}

/// The widgets tab (a tab of the wallpaper page).
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let mut editor = std::mem::take(&mut ctx.state.widget_editor);
    editor_body(ui, ctx, &mut editor);
    ctx.state.widget_editor = editor;
}

fn editor_body(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut WidgetEditor) {
    let wp = KeyPath::parse("wallpaper");
    let list = wp.key("widgets");
    widgets::hint(
        ui,
        "Widgets are drawn over the wallpaper on the monitors you choose. The audio trace is a dot that draws a \
         line with the music, like a heart monitor: it jumps with the beat, goes flat in silence and stops after a \
         few seconds.",
    );
    let items: Vec<Value> = ctx.value(&list).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let len = items.len();
    let locked = ctx.locked(&list);
    // A problem picked from the list selects its widget.
    if let Some(target) = ctx.state.highlight.as_ref().filter(|h| h.starts_with(&list))
        && let Some(Seg::Index(i)) = target.segments().get(2)
    {
        editor.selected = Some(*i);
    }
    if editor.selected.is_none_or(|i| i >= len) {
        editor.selected = (len > 0).then_some(0);
    }

    ui.add_enabled_ui(!locked, |ui| {
        for (i, item) in items.iter().enumerate() {
            let p = list.index(i);
            let w = widget_of(item);
            ui.horizontal(|ui| {
                let mut text = format!("{}. {} — {}", i + 1, w.label(i), monitors_text(&w.monitors));
                if !w.enabled {
                    text.push_str(" (off)");
                }
                if ui.selectable_label(editor.selected == Some(i), RichText::new(text).strong()).clicked() {
                    editor.selected = Some(i);
                }
                widgets::problem_icon(ui, ctx, &p);
                match widget_menu(ui, i, len) {
                    Some(WidgetOp::Duplicate) => {
                        ctx.insert(&list, i + 1, item.clone());
                        editor.selected = Some(i + 1);
                    }
                    Some(WidgetOp::Element(op)) => {
                        widgets::apply_element_op(ctx, &list, i, op);
                        editor.selected = match op {
                            ElementOp::Up => Some(i - 1),
                            ElementOp::Down => Some(i + 1),
                            ElementOp::Remove => i.checked_sub(1).or((len > 1).then_some(0)),
                        };
                        editor.preview = None;
                    }
                    None => {}
                }
            });
        }
        new_widget_row(ui, ctx, editor, &list, len);
    });
    widgets::appended_note(ui, ctx, &list, |v| {
        let w = widget_of(v);
        format!("{} — {}", w.label(0), monitors_text(&w.monitors))
    });

    let Some(index) = editor.selected.filter(|i| *i < len) else {
        editor.preview = None;
        return;
    };
    let path = list.index(index);
    let widget = widget_of(&items[index]);
    ui.separator();
    if !ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false) {
        ui.label(
            RichText::new(
                "Wallpapers are off ([wallpaper] enabled = false): widgets are drawn over them, so they do not show.",
            )
            .color(widgets::WARNING),
        );
    }
    if widget.uses_audio() && !ctx.value(&wp.key("audio")).and_then(|v| v.as_bool()).unwrap_or(true) {
        ui.label(
            RichText::new(
                "Audio capture is off ([wallpaper] audio = false): this widget never draws a line and does not \
                 look for audio.",
            )
            .color(widgets::WARNING),
        );
    }
    let monitors = ctx.live.snapshot.as_ref().map(|s| s.monitors.as_slice()).unwrap_or_default();
    let monitor = monitor_geometry(
        monitors,
        widget.monitors.iter().find_map(|m| match m {
            BarMonitor::Index(i) => Some(*i),
            _ => None,
        }),
    );
    preview(ui, ctx, editor, index, &widget, &path, monitor);
    ui.add_enabled_ui(!ctx.locked(&path), |ui| settings(ui, ctx, &path, &widget));
}

/// The "New widget" row: a kind, a monitor and **Add widget**.
fn new_widget_row(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut WidgetEditor, list: &KeyPath, len: usize) {
    // The connected monitors (from the window manager, else the FX service); none are made up.
    let found = crate::choices::choices(Source::MonitorIndex, &list.index(len).key("monitors"), &ctx.known());
    let monitors: Vec<(usize, String)> = found
        .items
        .iter()
        .filter_map(|c| c.value.as_integer().and_then(|i| usize::try_from(i).ok()).map(|i| (i, c.label.clone())))
        .collect();
    let mut add = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("New widget:");
            egui::ComboBox::from_id_salt("new-widget-kind").selected_text(kind_label(editor.new_kind)).show_ui(
                ui,
                |ui| {
                    for kind in WidgetKind::ALL {
                        ui.selectable_value(&mut editor.new_kind, kind, kind_label(kind));
                    }
                },
            );
            ui.label("on");
            let shown = match editor.new_monitor {
                None => "all monitors".to_owned(),
                Some(i) => monitors
                    .iter()
                    .find(|(m, _)| *m == i)
                    .map_or_else(|| format!("monitor {i}"), |(_, label)| format!("monitor {label}")),
            };
            let combo = egui::ComboBox::from_id_salt("new-widget-monitor").selected_text(shown).width(220.0);
            let resp = combo.show_ui(ui, |ui| {
                ui.selectable_value(&mut editor.new_monitor, None, "all monitors");
                for (i, label) in &monitors {
                    ui.selectable_value(&mut editor.new_monitor, Some(*i), format!("monitor {label}"));
                }
            });
            if monitors.is_empty() {
                // Single monitors are chosen below once the widget is added.
                resp.response.on_hover_text(found.note.as_deref().unwrap_or(crate::strings::NEEDS_DAEMON));
            }
            let full = len >= MAX_WIDGETS;
            let button = ui.add_enabled(!full, egui::Button::new("Add widget"));
            let button = if full {
                button.on_disabled_hover_text(format!("At most {MAX_WIDGETS} widgets."))
            } else {
                button.on_hover_text("Adds the widget with default settings; change them below. Save to apply.")
            };
            add = button.clicked();
        });
        ui.add(
            egui::Label::new(
                RichText::new("Choose what to show and where, then Add widget. Its settings appear below.").weak(),
            )
            .truncate(),
        );
    });
    if add {
        ctx.insert(list, len, new_widget_table(editor.new_kind, editor.new_monitor));
        editor.selected = Some(len);
        editor.preview = None;
    }
}

fn color32(c: [f32; 4], alpha: f32) -> Color32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(byte(c[0]), byte(c[1]), byte(c[2]), byte(c[3] * alpha))
}

/// The polylines of a trace: segments that continue each other form one line.
pub(crate) fn polylines(segments: &[[f32; 4]]) -> Vec<Vec<[f32; 2]>> {
    let mut lines: Vec<Vec<[f32; 2]>> = Vec::new();
    for s in segments {
        let (a, b) = ([s[0], s[1]], [s[2], s[3]]);
        match lines.last_mut() {
            Some(line) if line.last() == Some(&a) => line.push(b),
            _ => lines.push(vec![a, b]),
        }
    }
    lines
}

/// The live preview: a stand-in monitor with the widget, driven by a made-up beat. A click or a
/// drag on it moves the dot.
fn preview(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    editor: &mut WidgetEditor,
    index: usize,
    widget: &WallpaperWidget,
    path: &KeyPath,
    (monitor, dpi_scale): ([f32; 2], f32),
) {
    let width = ui.available_width().clamp(160.0, PREVIEW_WIDTH);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, width * monitor[1] / monitor[0]), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut mesh = Mesh::default();
    let (top, bottom) = (Color32::from_rgb(0x1b, 0x23, 0x3a), Color32::from_rgb(0x0b, 0x0d, 0x14));
    for (pos, color) in
        [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)]
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));

    let settings = TraceSettings::from_widget(widget);
    let preview = match editor.preview.take() {
        Some(p) if p.index == index => p,
        _ => Preview { index, trace: Trace::new(settings), time: 0.0 },
    };
    let mut preview = preview;
    preview.trace.set_settings(settings);
    // It animates while it is on screen and the window has the focus (the settings app has no
    // animation loop otherwise).
    let running = ui.is_rect_visible(rect) && ui.input(|i| i.focused);
    let dt = if running { ui.input(|i| i.stable_dt).clamp(0.0, 0.1) } else { 0.0 };
    preview.time += f64::from(dt);
    preview.trace.step(dt, &simulated_input(preview.time), monitor);

    // Geometry in monitor pixels, scaled into the preview. The sizes given in pixels at 100 %
    // (thickness, glow, dot) grow with the monitor's DPI scale as on the wallpaper, then shrink
    // with the zoom of the preview.
    let k = rect.width() / monitor[0];
    let scale = k * dpi_scale;
    let at = |p: [f32; 2]| Pos2::new(rect.left() + p[0] * k, rect.top() + p[1] * k);
    let color = widget.color.to_f32();
    let opacity = widget.opacity.clamp(0.0, 1.0);
    let thickness = widget.thickness.clamp(THICKNESS_RANGE.0, THICKNESS_RANGE.1);
    let half = (thickness * scale / 2.0).max(0.5);
    let glow = widget.glow.clamp(0.0, 1.0);
    // The renderer's formula, at the scale of the preview.
    let glow_radius = glow_radius(thickness, glow, scale);
    if widget.enabled && opacity > 0.0 {
        let mut segments = Vec::new();
        preview.trace.segments(monitor, &mut segments);
        let lines = polylines(&segments);
        for line in &lines {
            let points: Vec<Pos2> = line.iter().map(|p| at(*p)).collect();
            if glow > 0.0 {
                for (extra, alpha) in [(glow_radius, 0.12), (glow_radius * 0.5, 0.22)] {
                    let stroke = Stroke::new(2.0 * (half + extra), color32(color, alpha * glow * opacity));
                    painter.add(Shape::line(points.clone(), stroke));
                }
            }
            painter.add(Shape::line(points, Stroke::new(2.0 * half, color32(color, opacity))));
        }
        let dot = widget.dot_size.clamp(DOT_SIZE_RANGE.0, DOT_SIZE_RANGE.1) * scale / 2.0;
        if dot > 0.0
            && let Some((p, alpha)) = preview.trace.dot(monitor)
        {
            if glow > 0.0 {
                painter.circle_filled(at(p), dot + glow_radius * 0.5, color32(color, 0.2 * glow * alpha * opacity));
            }
            painter.circle_filled(at(p), dot.max(1.0), color32(color, alpha * opacity));
        }
    }
    let state = preview.trace.state();
    let text = match state {
        TraceState::Drawing => "drawing (music plays)",
        TraceState::Silent => "silent: the line goes flat",
        TraceState::Stopped => "stopped: the rest runs out",
        TraceState::Idle => "idle: nothing to draw",
    };
    painter.text(
        rect.left_top() + Vec2::new(8.0, 6.0),
        Align2::LEFT_TOP,
        text,
        FontId::proportional(12.0),
        Color32::from_white_alpha(200),
    );
    painter.text(
        rect.left_bottom() + Vec2::new(8.0, -6.0),
        Align2::LEFT_BOTTOM,
        "Preview with a made-up beat: 9 s of music, then 9 s of silence. Click to place the dot.",
        FontId::proportional(12.0),
        Color32::from_white_alpha(170),
    );
    // Placing the dot.
    if !ctx.locked(&path.key("position"))
        && (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let x = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let y = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        ctx.set(&path.key("position"), Value::Array(vec![rounded(x, 3), rounded(y, 3)]));
    }
    if response.drag_stopped() {
        ctx.doc.end_edit();
    }
    editor.preview = Some(preview);
    if running {
        ui.ctx().request_repaint_after(PREVIEW_FRAME);
    }
}

/// The editor of the monitors a widget is shown on: every monitor, or the ticked ones of
/// [`monitor_options`]; another index or name can be typed (also while no monitor is known).
fn monitors_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: &[BarMonitor]) {
    let (options, note) = monitor_options(ctx, path, current);
    let store = |ctx: &mut Ctx<'_>, list: &[BarMonitor]| {
        if list.is_empty() {
            ctx.reset(path);
        } else {
            let values = list
                .iter()
                .map(|m| match m {
                    BarMonitor::Index(i) => Value::Integer(i64::try_from(*i).unwrap_or(0)),
                    BarMonitor::Primary => Value::String("primary".into()),
                    BarMonitor::Name(n) => Value::String(n.clone()),
                })
                .collect();
            ctx.set(path, Value::Array(values));
        }
    };
    ui.vertical(|ui| {
        let mut all = current.is_empty();
        if ui.checkbox(&mut all, "every monitor").changed() {
            if all {
                store(ctx, &[]);
            } else {
                // The first connected monitor, else the primary one.
                let first = options
                    .iter()
                    .find(|o| matches!(o.monitor, BarMonitor::Index(_)))
                    .map_or(BarMonitor::Primary, |o| o.monitor.clone());
                store(ctx, &[first]);
            }
        }
        if all {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for option in &options {
                let mut on = current.contains(&option.monitor);
                let resp = ui.checkbox(&mut on, &option.label);
                let resp = match &option.hint {
                    Some(h) => resp.on_hover_text(h),
                    None => resp,
                };
                if resp.changed() {
                    let mut list: Vec<BarMonitor> = current.iter().filter(|m| **m != option.monitor).cloned().collect();
                    if on {
                        list.push(option.monitor.clone());
                    }
                    // The last monitor stays (an empty list would mean every monitor).
                    if !list.is_empty() {
                        store(ctx, &list);
                    }
                }
            }
            if let Some(note) = &note {
                ui.label(RichText::new("ⓘ").weak()).on_hover_text(note);
            }
        });
        // Another monitor: an index or a `[[monitors]]` name.
        ui.horizontal(|ui| {
            let buffer = path.key("new monitor");
            let mut text = ctx.state.buffers.get(&buffer).cloned().unwrap_or_default();
            ui.add(egui::TextEdit::singleline(&mut text).hint_text("index or name").desired_width(110.0));
            let parsed = parse_monitor(&text).filter(|m| !current.contains(m));
            if ui.add_enabled(parsed.is_some(), egui::Button::new("Add").small()).clicked()
                && let Some(m) = parsed
            {
                let mut list = current.to_vec();
                list.push(m);
                store(ctx, &list);
                text.clear();
            }
            if text.is_empty() {
                ctx.state.buffers.remove(&buffer);
            } else {
                ctx.state.buffers.insert(buffer, text);
            }
        });
    });
}

/// The settings of a widget.
#[allow(clippy::too_many_lines)]
fn settings(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    ui.add_space(4.0);
    widgets::grid(ui, (path, "widget"), |ui| {
        let p = path.key("name");
        widgets::row(
            ui,
            ctx,
            &p,
            "Name",
            Some("Shown in the list and in `tesserac fx status` (optional)."),
            |ui, ctx| {
                widgets::edit_string(ui, ctx, &p, &w.name, "e.g. Pulse");
            },
        );
        let p = path.key("enabled");
        widgets::row(ui, ctx, &p, "Show", None, |ui, ctx| widgets::edit_bool(ui, ctx, &p, w.enabled));
        let p = path.key("monitors");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Monitors",
            Some("Where the widget is drawn."),
            Some("Monitor indices as in `tesserac state`; the file also takes \"primary\" and monitor names."),
            |ui, ctx| monitors_editor(ui, ctx, &p, &w.monitors),
        );
    });

    ui.add_space(8.0);
    ui.label(RichText::new("Line").strong());
    widgets::grid(ui, (path, "line"), |ui| {
        let p = path.key("position");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Dot position",
            Some("Where the dot sits; click the preview to place it."),
            Some("Fractions of the monitor: x from the left, y from the top."),
            |ui, ctx| {
                let mut pos = w.position;
                let mut changed = false;
                let mut stopped = false;
                ui.horizontal(|ui| {
                    for (v, axis) in pos.iter_mut().zip(["x", "y"]) {
                        let before = *v;
                        // Outside 0–1 is off the monitor; a value outside the range stays until edited.
                        let resp = ui.add(
                            egui::DragValue::new(v)
                                .range(POSITION_RANGE.0..=POSITION_RANGE.1)
                                .clamp_existing_to_range(false)
                                .speed(0.005)
                                .max_decimals(3)
                                .prefix(format!("{axis} ")),
                        );
                        changed |= resp.changed() && v.to_bits() != before.to_bits();
                        stopped |= resp.drag_stopped() || resp.lost_focus();
                    }
                });
                if changed {
                    ctx.set(&p, Value::Array(pos.iter().map(|v| rounded(*v, 3)).collect()));
                }
                if stopped {
                    ctx.doc.end_edit();
                }
            },
        );
        let p = path.key("direction");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Direction",
            Some("Where the line travels; it leaves the screen on that side."),
            Some("An angle counts counterclockwise from right: 0 = right, 90 = up, 180 = left."),
            |ui, ctx| {
                let named = w.direction.name();
                let shown = named.map_or_else(|| format!("{}°", w.direction.degrees()), str::to_owned);
                egui::ComboBox::from_id_salt((path, "direction")).selected_text(shown).show_ui(ui, |ui| {
                    for name in ["left", "right", "up", "down"] {
                        if ui.selectable_label(named == Some(name), name).clicked() && named != Some(name) {
                            ctx.set(&p, Value::String(name.to_owned()));
                        }
                    }
                    if ui.selectable_label(named.is_none(), "angle").clicked() && named.is_some() {
                        ctx.set(&p, Value::Float(f64::from(w.direction.degrees())));
                    }
                });
                if let TraceDirection::Degrees(_) = w.direction {
                    let before = w.direction.degrees();
                    let mut deg = before;
                    let resp = ui.add(
                        egui::DragValue::new(&mut deg)
                            .range(0.0..=359.9)
                            .clamp_existing_to_range(false)
                            .speed(1.0)
                            .suffix("°"),
                    );
                    if resp.changed() && deg.to_bits() != before.to_bits() {
                        ctx.set(&p, rounded(deg, 1));
                    }
                    if resp.drag_stopped() || resp.lost_focus() {
                        ctx.doc.end_edit();
                    }
                }
            },
        );
        let p = path.key("speed");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Speed",
            Some("Monitor widths per second: 0.2 crosses the screen in 5 seconds."),
            None,
            |ui, ctx| slider(ui, ctx, &p, w.speed, SPEED_RANGE, " widths/s"),
        );
        let p = path.key("amplitude");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Height",
            Some("How far the dot jumps at most, as a fraction of the monitor height."),
            None,
            |ui, ctx| slider(ui, ctx, &p, w.amplitude, AMPLITUDE_RANGE, ""),
        );
        let p = path.key("color");
        let current = ctx.value(&p).or_else(|| Some(Value::String(w.color.to_hex())));
        widgets::row(ui, ctx, &p, "Colour", None, |ui, ctx| widgets::edit_color(ui, ctx, &p, current.as_ref()));
        let p = path.key("thickness");
        widgets::row(ui, ctx, &p, "Thickness", Some("Pixels at 100 % scaling."), |ui, ctx| {
            slider(ui, ctx, &p, w.thickness, THICKNESS_RANGE, " px");
        });
        let p = path.key("glow");
        widgets::row(ui, ctx, &p, "Glow", Some("0 = no glow."), |ui, ctx| slider(ui, ctx, &p, w.glow, UNIT, ""));
        let p = path.key("dot_size");
        widgets::row(ui, ctx, &p, "Dot size", Some("Diameter in pixels at 100 % scaling; 0 = no dot."), |ui, ctx| {
            slider(ui, ctx, &p, w.dot_size, DOT_SIZE_RANGE, " px");
        });
        let p = path.key("opacity");
        widgets::row(ui, ctx, &p, "Opacity", None, |ui, ctx| slider(ui, ctx, &p, w.opacity, UNIT, ""));
    });

    ui.add_space(8.0);
    ui.label(RichText::new("Music").strong());
    widgets::grid(ui, (path, "music"), |ui| {
        let p = path.key("mode");
        let mode = match w.mode {
            TraceMode::Beat => "beat",
            TraceMode::Level => "level",
        };
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Reacts to",
            Some(
                "Beat: a heart beat pulse per beat. Loudness: the dot follows the loudness; better for music whose \
                 pulses do not match the beat (trap, trance with an off-beat bass).",
            ),
            None,
            |ui, ctx| choice(ui, ctx, &p, mode, &[("beat", "the beat (heart beats)"), ("level", "the loudness")]),
        );
        let p = path.key("sensitivity");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Sensitivity",
            Some("Higher: weaker beats count and the pulses get taller."),
            None,
            |ui, ctx| slider(ui, ctx, &p, w.sensitivity, UNIT, ""),
        );
        let p = path.key("jitter");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Jitter",
            Some("A little unrest of the line with the loudness between beats; 0 = flat."),
            None,
            |ui, ctx| slider(ui, ctx, &p, w.jitter, UNIT, ""),
        );
        let p = path.key("silence_threshold");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Silence below",
            Some("Loudness under which it counts as silence (0.08 ≈ -55 dB)."),
            None,
            |ui, ctx| slider(ui, ctx, &p, w.silence_threshold, UNIT, ""),
        );
        let p = path.key("silence_timeout");
        widgets::row_with_help(
            ui,
            ctx,
            &p,
            "Stop after",
            Some("Seconds of silence until no new line is drawn; the rest runs out. 3–5 s look best."),
            None,
            |ui, ctx| slider(ui, ctx, &p, w.silence_timeout, SILENCE_TIMEOUT_RANGE, " s"),
        );
        // Only with a dot (dot size above 0), unless it is set anyway.
        let p = path.key("dot_after_silence");
        if w.dot_size <= 0.0 && ctx.value(&p).is_none() {
            return;
        }
        let dot = match w.dot_after_silence {
            DotAfterSilence::Keep => "keep",
            DotAfterSilence::Fade => "fade",
            DotAfterSilence::Hide => "hide",
        };
        widgets::row(ui, ctx, &p, "Dot after silence", Some("What the dot does once the line stopped."), |ui, ctx| {
            choice(ui, ctx, &p, dot, &[("keep", "stays"), ("fade", "fades out"), ("hide", "disappears")]);
        });
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ui::test_support::{doc, render, shows, snapshot};
    use crate::ui::widgets::{Live, UiState};

    /// C6/C12: the sliders cover the ranges the configuration allows and nothing is clamped by
    /// showing it: allowed values beyond the old slider ends (speed 1.5, thickness 15, dot size
    /// 30, timeout 20, threshold 0.8, position 1.4) and values outside the ranges stay.
    #[test]
    fn widget_values_are_kept_by_showing_them() {
        for text in [
            "speed = 1.5\nthickness = 15.0\ndot_size = 30.0\nsilence_timeout = 20.0\nsilence_threshold = 0.8\n\
             position = [1.4, -0.3]\ndirection = 359.5\n",
            "speed = 5.0\nthickness = 50.0\ndot_size = -1.0\nopacity = 2.0\nposition = [3.0, 0.5]\ndirection = 720.0\n",
        ] {
            let mut d =
                doc(&format!("[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n{text}"));
            let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
            assert!(shows(&texts, "Speed") && shows(&texts, "Dot position"), "{texts:?}");
            assert!(!d.is_dirty(), "{text}");
        }
    }

    /// C18: the monitors of a widget come from the option source: the `[[monitors]]` names and
    /// the connected monitors, "primary" and the entries of the file; none are made up.
    #[test]
    fn widget_monitors_come_from_the_known_monitors() {
        let mut d = doc("[[monitors]]\nname = \"left\"\n");
        let live = Live { snapshot: Some(snapshot(&["DELL", "LG"])), ..Live::default() };
        let mut state = UiState::default();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let path = KeyPath::parse("wallpaper.widgets[0].monitors");
        let current = [BarMonitor::Name("tv".into())];
        let (options, note) = monitor_options(&ctx, &path, &current);
        let monitors: Vec<BarMonitor> = options.iter().map(|o| o.monitor.clone()).collect();
        assert_eq!(
            monitors,
            [
                BarMonitor::Name("left".into()),
                BarMonitor::Index(0),
                BarMonitor::Index(1),
                BarMonitor::Primary,
                BarMonitor::Name("tv".into())
            ]
        );
        assert_eq!(options[2].label, "1: LG");
        assert!(note.is_none());
        let live = Live::default();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let (options, note) = monitor_options(&ctx, &path, &[]);
        assert_eq!(options.len(), 2, "the configured name and primary, no made-up indices");
        assert!(note.is_some());
        assert_eq!(parse_monitor(" 2 "), Some(BarMonitor::Index(2)));
        assert_eq!(parse_monitor("Primary"), Some(BarMonitor::Primary));
        assert_eq!(parse_monitor("tv"), Some(BarMonitor::Name("tv".into())));
        assert_eq!(parse_monitor("  "), None);
        let mut d = doc("[[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [1, \"primary\"]\n");
        let live = Live { snapshot: Some(snapshot(&["DELL", "LG"])), ..Live::default() };
        let texts = render(&mut d, &mut UiState::default(), &live, editor);
        assert!(shows(&texts, "0: DELL") && shows(&texts, "1: LG") && shows(&texts, "primary"), "{texts:?}");
        assert!(!d.is_dirty());
    }

    /// What the dot does after the silence is only asked with a dot.
    #[test]
    fn the_dot_options_need_a_dot() {
        let texts = |extra: &str| {
            let mut d = doc(&format!("[[wallpaper.widgets]]\nkind = \"audio-trace\"\n{extra}"));
            render(&mut d, &mut UiState::default(), &Live::default(), editor)
        };
        assert!(shows(&texts(""), "Dot after silence"));
        assert!(!shows(&texts("dot_size = 0.0\n"), "Dot after silence"));
        assert!(shows(&texts("dot_size = 0.0\ndot_after_silence = \"hide\"\n"), "Dot after silence"), "set anyway");
    }

    #[test]
    fn widget_tables_are_read_with_defaults() {
        let table: Value = toml::from_str::<Table>(
            "kind = \"audio-trace\"\nname = \"Pulse\"\nmonitors = [1, \"primary\"]\ndirection = 30\nspeed = 1\n\
             color = \"#ff0000\"\nglow = \"bright\"\ndot_after_silence = \"fade\"\n",
        )
        .map(Value::Table)
        .unwrap();
        let w = widget_of(&table);
        assert_eq!(w.name, "Pulse");
        assert_eq!(w.monitors, [BarMonitor::Index(1), BarMonitor::Primary]);
        assert_eq!((w.direction, w.speed), (TraceDirection::Degrees(30.0), 1.0), "integers are read as numbers");
        assert_eq!(w.color, tessera_core::Color::rgb(255, 0, 0));
        assert_eq!(w.glow, WallpaperWidget::default().glow, "unusable values fall back to the default");
        assert_eq!(w.dot_after_silence, DotAfterSilence::Fade);
        assert_eq!(widget_of(&Value::Table(Table::new())), WallpaperWidget::default());
        assert_eq!(monitors_text(&w.monitors), "monitors 1, primary");
        assert_eq!(monitors_text(&[]), "all monitors");
    }

    #[test]
    fn new_widgets() {
        let t = new_widget_table(WidgetKind::AudioTrace, Some(2));
        assert_eq!(toml::to_string(&t).unwrap(), "kind = \"audio-trace\"\nmonitors = [2]\n");
        let t = new_widget_table(WidgetKind::AudioTrace, None);
        assert_eq!(widget_of(&t), WallpaperWidget::default());
    }

    #[test]
    fn segments_form_polylines() {
        let segments = [[0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 2.0, 1.0], [5.0, 5.0, 6.0, 5.0]];
        assert_eq!(polylines(&segments), [vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0]], vec![[5.0, 5.0], [6.0, 5.0]]]);
        assert!(polylines(&[]).is_empty());
    }

    /// The preview stands for the widget's monitor with its DPI scale (clamped like the
    /// renderer's), so that line, glow and dot keep their size relative to the monitor.
    #[test]
    fn the_preview_uses_the_monitor_size_and_dpi() {
        let monitor = |index: usize, width: i32, height: i32, dpi: u32| MonitorSnapshot {
            index,
            id: format!("M{index}"),
            name: format!("Monitor {index}"),
            alias: None,
            rect: tessera_core::Rect::new(0, 0, width, height),
            work_area: tessera_core::Rect::new(0, 0, width, height),
            dpi,
            focused_workspace: 0,
            workspaces: Vec::new(),
        };
        let monitors = [monitor(0, 2560, 1440, 120), monitor(1, 3840, 2160, 192), monitor(2, 800, 600, 0)];
        assert_eq!(monitor_geometry(&monitors, Some(1)), ([3840.0, 2160.0], 2.0));
        assert_eq!(monitor_geometry(&monitors, Some(7)), ([2560.0, 1440.0], 1.25), "the first one");
        assert_eq!(monitor_geometry(&monitors, None), ([2560.0, 1440.0], 1.25));
        assert_eq!(monitor_geometry(&monitors, Some(2)), ([800.0, 600.0], 1.0), "no DPI reported");
        assert_eq!(monitor_geometry(&[monitor(0, 1920, 1080, 960)], None).1, 4.0, "clamped");
        assert_eq!(monitor_geometry(&[], Some(0)), (PREVIEW_MONITOR, 1.0), "no window manager");
        // At 200 % the line of a 3840 px wide monitor in a 640 px wide preview: 2.5 px × 2 / 6.
        let (size, dpi_scale) = monitor_geometry(&monitors, Some(1));
        let scale = 640.0 / size[0] * dpi_scale;
        assert!((2.5 * scale - 2.5 * 2.0 / 6.0).abs() < 1e-6);
        assert!((glow_radius(2.5, 1.0, scale) - glow_radius(2.5, 1.0, 2.0) / 6.0).abs() < 1e-5);
    }

    /// The preview runs the renderer's simulation: with the made-up beat it draws a line.
    #[test]
    fn the_preview_draws_with_the_simulated_beat() {
        let mut trace = Trace::new(TraceSettings::default());
        let mut t = 0.0;
        for _ in 0..90 {
            t += 1.0 / 30.0;
            trace.step(1.0 / 30.0, &simulated_input(t), PREVIEW_MONITOR);
        }
        let mut segments = Vec::new();
        trace.segments(PREVIEW_MONITOR, &mut segments);
        assert_eq!(trace.state(), TraceState::Drawing);
        assert_eq!(polylines(&segments).len(), 1, "one connected line");
    }
}

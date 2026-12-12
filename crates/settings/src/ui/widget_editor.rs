//! The widgets tab of the wallpaper page (`[[wallpaper.widgets]]`): the list of widgets with
//! their "⋯" menus, the "New widget" row, the settings of the selected widget and its preview.
//! The preview shows the selected widget on its monitor with every other widget there (dimmed),
//! outlines the area each takes and marks in red where two overlap ([`crate::widget_area`]); a
//! click selects another widget, a drag moves one, and the rows that place the selected widget
//! sit right below it. On a wide window the preview has a column of its own that stays in view
//! while the settings scroll. The preview of an audio trace runs the same simulation as the
//! renderer (`tessera_config::trace`), driven by a made-up beat
//! ([`tessera_config::trace::simulated_input`]); that of a lyrics widget is a still made-up line
//! in the widget's font size, colour, alignment and width.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Galley, Mesh, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2,
};
use serde::de::DeserializeOwned;
use tessera_config::bar::BarMonitor;
use tessera_config::trace::{Trace, TraceSettings, TraceState, glow_radius, simulated_input};
use tessera_config::widget::{
    AMPLITUDE_RANGE, DEFAULT_LYRICS_FONT, DOT_SIZE_RANGE, DotAfterSilence, FONT_SIZE_RANGE, MAX_WIDGETS,
    MAX_WIDTH_RANGE, POSITION_RANGE, SILENCE_TIMEOUT_RANGE, SPEED_RANGE, THICKNESS_RANGE, TextAlign, TraceDirection,
    TraceMode, WallpaperWidget, WidgetKind,
};
use tessera_core::snapshot::MonitorSnapshot;
use tessera_homelab::layout::TileLayout;
use toml::{Table, Value};

use crate::choices::Source;
use crate::keypath::{KeyPath, Seg};
use crate::widget_area::{self, Footprint, Monitor, Overlap, Point, PreviewMonitor};

use super::icons::{self, Symbol};
use super::widgets::{self, Ctx, ElementOp, MenuItem};
use super::{monitor_list, theme};

mod tile_editor;

/// Width of the preview in points (at most) in one column with the settings.
const PREVIEW_WIDTH: f32 = 640.0;
/// Frame interval of the preview animation.
const PREVIEW_FRAME: Duration = Duration::from_millis(33);
/// The share of the page the column of the preview takes at most beside the settings.
const PANE_SHARE: f32 = 0.5;
/// The narrowest column of the preview beside the settings.
const PANE_MIN_WIDTH: f32 = 400.0;
/// The widest column of the preview beside the settings.
const PANE_MAX_WIDTH: f32 = 960.0;
/// The narrowest the list and the settings get beside the preview (their widest row, "Opens" of
/// a tile, needs about this much); on a narrower page the preview is in their column.
const SETTINGS_MIN_WIDTH: f32 = 650.0;
/// Between the columns, with a line in the middle.
const SPLIT_GAP: f32 = 2.0 * theme::GAP_L + 1.0;
/// The lowest the columns get (a page that gives no height: inside another scroll area).
const SPLIT_MIN_HEIGHT: f32 = 320.0;
/// What the column of the preview needs below the monitor: the monitor stays so low that the
/// help, the overlap line and the rows that place the widget fit below it.
const PANE_BELOW_CANVAS: f32 = 190.0;
/// The lowest the monitor of the preview gets.
const CANVAS_MIN_HEIGHT: f32 = 140.0;
/// The opacity of the other widgets on the preview.
const OTHERS_OPACITY: f32 = 0.5;
/// How far around a widget's area a click on the preview still takes it, in points.
const GRIP_SLACK: f32 = 3.0;
/// The smallest area a click takes a widget by (a small dot), in points.
const GRIP_MIN: f32 = 16.0;
/// The label column of the rows below the preview (narrower than the settings').
const PLACEMENT_LABEL_WIDTH: f32 = 100.0;
/// The sign of an overlap, in the list and below the preview.
const OVERLAP_SIGN: Symbol = Symbol::TriangleAlert;
/// The second half of the help below the preview.
const OTHERS_HELP: &str = "Click or drag to place it; click a dimmed widget to edit it, drag one to move it. Red \
     marks overlaps.";

/// The preview of one widget.
struct Preview {
    /// The widget shown (its position in the list).
    index: usize,
    trace: Trace,
    /// Simulated time in seconds.
    time: f64,
}

/// A widget being dragged on the preview.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    /// The widget (its position in the list).
    index: usize,
    /// From the pointer to the widget's position, in monitor pixels; `None`: the position
    /// follows the pointer (a drag that did not start on a widget).
    grab: Option<Point>,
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
    /// The monitor the preview shows (its index) when the widget is on several.
    preview_monitor: Option<usize>,
    /// The drag on the preview.
    drag: Option<Drag>,
}

impl fmt::Debug for WidgetEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WidgetEditor")
            .field("selected", &self.selected)
            .field("new_kind", &self.new_kind)
            .field("new_monitor", &self.new_monitor)
            .field("preview_monitor", &self.preview_monitor)
            .field("drag", &self.drag)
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
        position: field(table, "position").or(d.position),
        direction: field(table, "direction").unwrap_or(d.direction),
        speed: field(table, "speed").unwrap_or(d.speed),
        amplitude: field(table, "amplitude").unwrap_or(d.amplitude),
        mode: field(table, "mode").unwrap_or(d.mode),
        band: field(table, "band").unwrap_or(d.band),
        sensitivity: field(table, "sensitivity").unwrap_or(d.sensitivity),
        jitter: field(table, "jitter").unwrap_or(d.jitter),
        smoothing: field(table, "smoothing").unwrap_or(d.smoothing),
        silence_threshold: field(table, "silence_threshold").unwrap_or(d.silence_threshold),
        silence_timeout: field(table, "silence_timeout").unwrap_or(d.silence_timeout),
        color: field(table, "color").or(d.color),
        thickness: field(table, "thickness").unwrap_or(d.thickness),
        glow: field(table, "glow").unwrap_or(d.glow),
        dot_size: field(table, "dot_size").unwrap_or(d.dot_size),
        dot_after_silence: field(table, "dot_after_silence").unwrap_or(d.dot_after_silence),
        opacity: field(table, "opacity").unwrap_or(d.opacity),
        font_family: field(table, "font_family").unwrap_or(d.font_family),
        font_size: field(table, "font_size").unwrap_or(d.font_size),
        align: field(table, "align").unwrap_or(d.align),
        max_width: field(table, "max_width").unwrap_or(d.max_width),
        shadow: field(table, "shadow").unwrap_or(d.shadow),
        last_word: field(table, "last_word").unwrap_or(d.last_word),
        offset_ms: field(table, "offset_ms").unwrap_or(d.offset_ms),
        online: field(table, "online").unwrap_or(d.online),
        lyrics_dir: field(table, "lyrics_dir").unwrap_or(d.lyrics_dir),
        reveal: field(table, "reveal").unwrap_or(d.reveal),
        fallback: field(table, "fallback").unwrap_or(d.fallback),
        url: field(table, "url").unwrap_or(d.url),
        link: field(table, "link").or(d.link),
        token: field(table, "token").or(d.token),
        username: field(table, "username").unwrap_or(d.username),
        password: field(table, "password").or(d.password),
        api_key: field(table, "api_key").or(d.api_key),
        api_secret: field(table, "api_secret").or(d.api_secret),
        refresh: field(table, "refresh").unwrap_or(d.refresh),
        warn_at: field(table, "warn_at").unwrap_or(d.warn_at),
        critical_at: field(table, "critical_at").unwrap_or(d.critical_at),
        anchor: field(table, "anchor").unwrap_or(d.anchor),
        scale: field(table, "scale").unwrap_or(d.scale),
        language: field(table, "language").unwrap_or(d.language),
        longhorn: field(table, "longhorn").unwrap_or(d.longhorn),
        mounts: field(table, "mounts").unwrap_or(d.mounts),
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
        WidgetKind::Lyrics => "Lyrics",
        WidgetKind::Kubernetes => "Kubernetes cluster",
        WidgetKind::Glances => "Host (Glances)",
        WidgetKind::CrontabUi => "Cron jobs (crontab-ui)",
        WidgetKind::BackupUi => "Backups (backup-ui)",
        WidgetKind::Gatus => "Uptime (Gatus)",
        WidgetKind::ArgoCd => "Argo CD",
        WidgetKind::Komodo => "Komodo",
    }
}

/// The heading of the status tiles in the list of kinds.
const TILES_HEADING: &str = "Status tiles: a homelab system at a glance, a click opens it";

/// What a widget of the kind shows, in a few words (the "New widget" row and the editor).
const fn kind_summary(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::AudioTrace => "a dot that draws a line with the music, like a heart monitor",
        WidgetKind::Lyrics => "the sung line of the playing song, word by word as it is sung",
        WidgetKind::Kubernetes => {
            "a status tile with CPU, memory and Longhorn storage of a cluster and its ready nodes"
        }
        WidgetKind::Glances => "a status tile with CPU, memory and the disks of a host",
        WidgetKind::CrontabUi => "a status tile with the next cron jobs, red when one failed",
        WidgetKind::BackupUi => "a status tile with the backup jobs on schedule, overdue jobs and the fullest target",
        WidgetKind::Gatus => "a status tile with the endpoints up and the names of those down",
        WidgetKind::ArgoCd => "a status tile with the applications synced and healthy",
        WidgetKind::Komodo => "a status tile with the stacks running, unhealthy and stopped",
    }
}

/// The monitors as a short text, as every monitor list shows it ([`monitor_list::summary`]):
/// "all monitors", "monitor 1", "monitor 0, the primary monitor".
fn monitors_text(monitors: &[BarMonitor]) -> String {
    let values = monitors
        .iter()
        .map(|m| match m {
            BarMonitor::Index(i) => Value::Integer(i64::try_from(*i).unwrap_or(i64::MAX)),
            BarMonitor::Primary => Value::String("primary".into()),
            BarMonitor::Name(n) => Value::String(n.clone()),
        })
        .collect();
    monitor_list::summary(monitor_list::Form::List, Some(&Value::Array(values)))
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
    let resp = widgets::add_value(ui, widgets::is_unset(ctx, path), slider);
    if resp.changed() && v.to_bits() != current.to_bits() {
        ctx.set(path, rounded(v, 3));
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// The range of the values from 0 to 1 (glow, opacity, sensitivity, jitter, smoothing, silence
/// threshold).
const UNIT: (f32, f32) = (0.0, 1.0);

/// The choices of `band`: value and label.
const BAND_CHOICES: &[(&str, &str)] =
    &[("all", "the whole spectrum"), ("bass", "the bass"), ("mid", "the mids"), ("treble", "the treble")];

/// The choices of `align`: value and label.
const ALIGN_CHOICES: &[(&str, &str)] =
    &[("left", "left: the lines start there"), ("center", "centred on it"), ("right", "right: the lines end there")];

/// The choices of `last_word` with their labels.
const LAST_WORD_CHOICES: &[(&str, &str)] = &[("stay", "stays in the line"), ("break-off", "breaks off and falls away")];

/// A made-up line of a song, for the preview of a lyrics widget.
const SAMPLE_LINE: &str = "Paint the evening silver while the city hums along";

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

/// The description of the subpage "Widgets" of the Wallpaper page.
pub(crate) const DESCRIPTION: &str = "Widgets are drawn over the wallpaper on the monitors you choose. The audio \
     trace is a dot that draws a line with the music, like a heart monitor: it jumps with the beat, goes flat in \
     silence and stops after a few seconds. Lyrics show the current line of the playing song, built up word by word \
     as it is sung, and hide while nothing plays. Status tiles show a homelab system (a cluster, a host, cron jobs, \
     backups, uptime, Argo CD or Komodo), each a tile of its own that you place freely; a click on a tile opens the \
     system in the browser.";

/// The widget editor (the subpage "Widgets" of the Wallpaper page). On a wide enough window the
/// preview of the selected widget has a column of its own beside the list and the settings, with
/// the rows that place the widget right below it, so that it stays in view while the settings
/// scroll; on a narrow one everything is one column with the preview right below the list. Both
/// columns scroll on their own: the subpage is not inside the scroll area of the other pages
/// (see `fx::wallpaper_scrolls_itself`).
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let mut editor = std::mem::take(&mut ctx.state.widget_editor);
    editor_body(ui, ctx, &mut editor);
    ctx.state.widget_editor = editor;
}

/// Whether the preview has a column of its own beside the list and the settings at `width`.
fn side_by_side(width: f32) -> bool {
    width >= SETTINGS_MIN_WIDTH + SPLIT_GAP + PANE_MIN_WIDTH
}

fn editor_body(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut WidgetEditor) {
    let list = KeyPath::parse("wallpaper.widgets");
    let len = ctx.value(&list).and_then(|v| v.as_array().map(Vec::len)).unwrap_or(0);
    // A problem picked from the list selects its widget.
    if let Some(target) = ctx.state.highlight.as_ref().filter(|h| h.starts_with(&list))
        && let Some(Seg::Index(i)) = target.segments().get(2)
    {
        editor.selected = Some(*i);
    }
    if editor.selected.is_none_or(|i| i >= len) {
        editor.selected = (len > 0).then_some(0);
    }
    let width = ui.available_width();
    let height = ui.available_height();
    // Inside another scroll area the height has no end: then everything is one column.
    if !side_by_side(width) || !height.is_finite() {
        egui::ScrollArea::vertical().id_salt("widget-editor").auto_shrink([false, false]).show(ui, |ui| {
            main_column(ui, ctx, editor, true);
            ui.add_space(theme::PAGE_END);
        });
        return;
    }
    // The settings get what they need, the preview the rest (at most half the page). Each column
    // is cut to its rectangle, so that a wide row never pushes the other one aside.
    let height = height.max(SPLIT_MIN_HEIGHT);
    let pane = (width - SETTINGS_MIN_WIDTH - SPLIT_GAP).min(width * PANE_SHARE).clamp(PANE_MIN_WIDTH, PANE_MAX_WIDTH);
    let whole = Rect::from_min_size(ui.cursor().min, Vec2::new(width, height));
    let left = Rect::from_min_size(whole.min, Vec2::new(width - pane - SPLIT_GAP, height));
    let right = Rect::from_min_max(Pos2::new(whole.right() - pane, whole.top()), whole.max);
    let column = |ui: &mut Ui, rect: Rect| {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child
    };
    let mut settings_column = column(ui, left);
    egui::ScrollArea::vertical().id_salt("widget-editor-settings").auto_shrink([false, false]).show(
        &mut settings_column,
        |ui| {
            main_column(ui, ctx, editor, false);
            ui.add_space(theme::PAGE_END);
        },
    );
    let mut preview_column = column(ui, right);
    egui::ScrollArea::vertical().id_salt("widget-editor-preview").auto_shrink([false, false]).show(
        &mut preview_column,
        |ui| {
            preview_pane(ui, ctx, editor, Vec2::new(PANE_MAX_WIDTH, height - PANE_BELOW_CANVAS));
            ui.add_space(theme::PAGE_END);
        },
    );
    // A line between the columns.
    let border = theme::of(theme::theme_of(ui.visuals())).border;
    ui.painter().vline(left.right() + SPLIT_GAP / 2.0, whole.y_range(), Stroke::new(1.0_f32, border));
    ui.advance_cursor_after_rect(whole);
}

/// "Overlaps Gatus and Argo CD." for the overlaps of a widget (`(other, monitor index)`), with
/// the monitors when there are several.
fn overlap_note(widgets: &[WallpaperWidget], found: &[(usize, usize)], several_monitors: bool) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    let mut others: Vec<usize> = found.iter().map(|(o, _)| *o).collect();
    others.sort_unstable();
    others.dedup();
    let names: Vec<String> = others.iter().filter_map(|o| widgets.get(*o).map(|w| w.label(*o))).collect();
    let mut text = format!("Overlaps {}", joined(&names));
    if several_monitors {
        let mut on: Vec<usize> = found.iter().map(|(_, m)| *m).collect();
        on.sort_unstable();
        on.dedup();
        let on: Vec<String> = on.iter().map(ToString::to_string).collect();
        text.push_str(&format!(" on monitor {}", on.join(", ")));
    }
    text.push('.');
    Some(text)
}

/// "a", "a and b", "a, b and c".
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The list (a warning sign marks a widget that overlaps another), the "New widget" row, the warnings and
/// the settings of the selected widget; with `preview` (one column) its preview between the
/// warnings and the settings.
fn main_column(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut WidgetEditor, preview: bool) {
    let wp = KeyPath::parse("wallpaper");
    let list = wp.key("widgets");
    super::kit::section_title(ui, Some((ctx, &list)), "Widgets on the wallpaper", None);
    let items: Vec<Value> = ctx.value(&list).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let len = items.len();
    let locked = ctx.locked(&list);
    let all: Vec<WallpaperWidget> = items.iter().map(widget_of).collect();
    let known = widget_area::monitors(live_monitors(ctx), &all);
    let several = known.len() > 1;
    let overlaps = widget_area::overlaps_by_widget(&all, &known, Utc::now());

    ui.add_enabled_ui(!locked, |ui| {
        for (i, item) in items.iter().enumerate() {
            let p = list.index(i);
            let w = &all[i];
            ui.horizontal(|ui| {
                let mut text = format!("{}. {} — {}", i + 1, w.label(i), monitors_text(&w.monitors));
                if !w.enabled {
                    text.push_str(" (off)");
                }
                if ui.selectable_label(editor.selected == Some(i), RichText::new(text).strong()).clicked() {
                    editor.selected = Some(i);
                }
                widgets::problem_icon(ui, ctx, &p);
                if let Some(note) = overlaps.get(i).and_then(|found| overlap_note(&all, found, several)) {
                    icons::show(ui, OVERLAP_SIGN, icons::SIZE_SMALL, widgets::warning()).on_hover_text(note);
                }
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
    let widget = &all[index];
    ui.separator();
    if !ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false) {
        ui.label(
            RichText::new(
                "Wallpapers are off ([wallpaper] enabled = false): widgets are drawn over them, so they do not show.",
            )
            .color(widgets::warning()),
        );
    }
    if widget.uses_audio() && !ctx.value(&wp.key("audio")).and_then(|v| v.as_bool()).unwrap_or(true) {
        ui.label(
            RichText::new(
                "Audio capture is off ([wallpaper] audio = false): this widget never draws a line and does not \
                 look for audio.",
            )
            .color(widgets::warning()),
        );
    }
    if preview {
        preview_pane(ui, ctx, editor, Vec2::new(PREVIEW_WIDTH, f32::INFINITY));
        ui.add_space(theme::GAP_L);
    }
    ui.add_enabled_ui(!ctx.locked(&path), |ui| settings(ui, ctx, &path, widget));
}

/// The monitors the window manager reports (none without it).
fn live_monitors<'a>(ctx: &'a Ctx<'_>) -> &'a [MonitorSnapshot] {
    ctx.live.snapshot.as_ref().map(|s| s.monitors.as_slice()).unwrap_or_default()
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
    widgets::card(ui, |ui| {
        // Wraps on a narrow window (or a zoomed one), so that Add widget stays in view (P6v19-N1).
        ui.horizontal_wrapped(|ui| {
            ui.label("New widget:");
            widgets::combo("new-widget-kind")
                .selected_text(kind_label(editor.new_kind))
                .width(220.0)
                .height(380.0)
                .show_ui(ui, |ui| {
                    // The music widgets with a line on what they show; the status tiles under a
                    // heading of their own, their line as the tooltip (the list fits without
                    // scrolling).
                    for kind in WidgetKind::ALL.into_iter().filter(|k| !k.is_tile()) {
                        ui.selectable_value(&mut editor.new_kind, kind, kind_label(kind))
                            .on_hover_text(kind_summary(kind));
                        ui.label(RichText::new(kind_summary(kind)).small().weak());
                    }
                    ui.separator();
                    ui.label(RichText::new(TILES_HEADING).small().weak());
                    for kind in WidgetKind::TILES {
                        ui.selectable_value(&mut editor.new_kind, kind, kind_label(kind))
                            .on_hover_text(kind_summary(kind));
                    }
                });
            ui.label("on");
            let shown = match editor.new_monitor {
                None => "all monitors".to_owned(),
                Some(i) => monitors
                    .iter()
                    .find(|(m, _)| *m == i)
                    .map_or_else(|| format!("monitor {i}"), |(_, label)| format!("monitor {label}")),
            };
            let combo = widgets::combo("new-widget-monitor").selected_text(shown).width(220.0);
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
        let line = format!(
            "{}: {}. Choose where, then Add widget; its settings appear below.",
            kind_label(editor.new_kind),
            kind_summary(editor.new_kind)
        );
        ui.add(egui::Label::new(RichText::new(line).weak()).truncate());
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

/// The stand-in monitor of a preview: its rectangle (as wide as there is room and at most `max`
/// wide and high, in the monitor's aspect ratio, but not lower than [`CANVAS_MIN_HEIGHT`]) with a
/// dark gradient, the response to clicks and drags on it and a painter clipped to it.
fn preview_canvas(ui: &mut Ui, monitor: [f32; 2], max: Vec2) -> (Rect, egui::Response, Painter) {
    let ratio = monitor[1] / monitor[0];
    let mut width = ui.available_width().min(max.x).max(160.0);
    let max_height = max.y.max(CANVAS_MIN_HEIGHT);
    if width * ratio > max_height {
        width = (max_height / ratio).max(160.0);
    }
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width * ratio), Sense::click_and_drag());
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
    (rect, response, painter)
}

/// A line of explanation in the top left corner of a preview.
fn preview_caption(painter: &Painter, rect: Rect, text: &str, color: Color32) {
    painter.text(rect.left_top() + Vec2::new(8.0, 6.0), Align2::LEFT_TOP, text, FontId::proportional(12.0), color);
}

/// A widget on the preview.
struct Item {
    /// Its position in the list.
    index: usize,
    widget: WallpaperWidget,
    /// The area it takes on the monitor.
    area: Footprint,
    /// The layout of a status tile with the example figures of its kind.
    tile: Option<TileLayout>,
}

/// What the preview shows: the monitor, the enabled widgets on it (the selected one also when it
/// is on none of the monitors) and where they overlap.
struct Scene {
    monitor: Monitor,
    /// The selected widget (its position in the list), drawn also when the monitor does not
    /// show it (a widget that is off is not drawn).
    selected: usize,
    widget: WallpaperWidget,
    items: Vec<Item>,
    overlaps: Vec<Overlap>,
}

impl Scene {
    fn new(widgets: &[WallpaperWidget], selected: usize, on: &PreviewMonitor, now: chrono::DateTime<Utc>) -> Self {
        let monitor = on.monitor;
        let items: Vec<Item> = widgets
            .iter()
            .enumerate()
            .filter(|(i, w)| w.enabled && (*i == selected || on.shows(w)))
            .map(|(index, w)| {
                let tile = w.is_tile().then(|| widget_area::example_tile(w, monitor.scale, now));
                let area = match &tile {
                    Some(t) => widget_area::tile_footprint(w, &monitor, t.size),
                    None => widget_area::footprint(w, &monitor, now),
                };
                Item { index, widget: w.clone(), area, tile }
            })
            .collect();
        let areas: Vec<(usize, &Footprint)> = items.iter().map(|i| (i.index, &i.area)).collect();
        let overlaps = widget_area::overlaps(&areas);
        let widget = widgets.get(selected).cloned().unwrap_or_default();
        Self { monitor, selected, widget, items, overlaps }
    }

    fn item(&self, index: usize) -> Option<&Item> {
        self.items.iter().find(|i| i.index == index)
    }

    /// The widgets `index` overlaps.
    fn partners(&self, index: usize) -> Vec<usize> {
        self.overlaps
            .iter()
            .filter_map(|o| match o.pair {
                (a, b) if a == index => Some(b),
                (a, b) if b == index => Some(a),
                _ => None,
            })
            .collect()
    }

    /// The widget a click at `p` (monitor pixels) takes, within `slack` pixels of its grip and
    /// on a grip at least `min` pixels wide and high: the selected one first (it is drawn on
    /// top), then the others from the top.
    fn hit(&self, p: Point, slack: f32, min: f32) -> Option<usize> {
        let takes = |item: &Item| {
            let [x, y, w, h] = item.area.grip;
            let (ex, ey) = (slack.max((min - w) / 2.0), slack.max((min - h) / 2.0));
            p[0] >= x - ex && p[0] <= x + w + ex && p[1] >= y - ey && p[1] <= y + h + ey
        };
        self.item(self.selected)
            .filter(|i| takes(i))
            .or_else(|| self.items.iter().rev().filter(|i| i.index != self.selected).find(|i| takes(i)))
            .map(|i| i.index)
    }

    /// A widget's name.
    fn name(&self, index: usize) -> String {
        self.item(index).map_or_else(|| self.widget.label(index), |i| i.widget.label(index))
    }
}

/// The preview of the selected widget with the other widgets on its monitor, how they overlap
/// and the rows that place it. The monitor is drawn at most `max` points wide and high.
fn preview_pane(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut WidgetEditor, max: Vec2) {
    let list = KeyPath::parse("wallpaper.widgets");
    let all: Vec<WallpaperWidget> =
        ctx.value(&list).and_then(|v| v.as_array().map(|a| a.iter().map(widget_of).collect())).unwrap_or_default();
    super::kit::section_title(ui, None, "Preview", None);
    let Some(index) = editor.selected.filter(|i| *i < all.len()) else {
        editor.preview = None;
        widgets::hint(ui, "Add a widget: the preview shows it with the other widgets on its monitor.");
        return;
    };
    let path = list.index(index);
    let widget = all[index].clone();
    let known = widget_area::monitors(live_monitors(ctx), &all);
    let on: Vec<&PreviewMonitor> = known.iter().filter(|m| m.shows(&widget)).collect();
    let choices: Vec<&PreviewMonitor> = if on.is_empty() { known.iter().collect() } else { on.clone() };
    let Some(monitor) = editor
        .preview_monitor
        .and_then(|i| choices.iter().find(|m| m.index == i))
        .or_else(|| choices.first())
        .map(|m| (*m).clone())
    else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("On").weak());
        if choices.len() > 1 {
            widgets::combo((&path, "preview-monitor")).selected_text(monitor.label()).show_ui(ui, |ui| {
                for m in &choices {
                    if ui.selectable_label(m.index == monitor.index, m.label()).clicked() {
                        editor.preview_monitor = Some(m.index);
                    }
                }
            });
        } else {
            let resp = ui.label(RichText::new(monitor.label()).weak());
            if monitor.stand_in {
                resp.on_hover_text(
                    "The window manager reports no monitors: the preview stands for a 1920 × 1080 monitor at 100 %.",
                );
            }
        }
    });
    if on.is_empty() {
        ui.label(
            RichText::new("This widget is on none of these monitors; the preview shows it here anyway.")
                .color(widgets::warning()),
        );
    }
    let scene = Scene::new(&all, index, &monitor, Utc::now());
    scene_canvas(ui, ctx, editor, &scene, &list, max);
    let what = match widget.kind {
        WidgetKind::AudioTrace => "A made-up beat: 9 s of music, then 9 s of silence.",
        WidgetKind::Lyrics => "A made-up line, fully sung; the ring marks the position.",
        _ => "Example figures; the ring marks the position.",
    };
    ui.add(egui::Label::new(RichText::new(format!("{what} {OTHERS_HELP}")).size(theme::SMALL_SIZE).weak()).wrap());
    overlap_line(ui, &scene);
    ui.add_space(theme::GAP_S);
    ui.add_enabled_ui(!ctx.locked(&path), |ui| {
        widgets::grid_with(ui, (&path, "placement"), PLACEMENT_LABEL_WIDTH, |ui| match widget.kind {
            WidgetKind::AudioTrace => trace_placement(ui, ctx, &path, &widget),
            WidgetKind::Lyrics => lyrics_placement(ui, ctx, &path, &widget),
            WidgetKind::Kubernetes
            | WidgetKind::Glances
            | WidgetKind::CrontabUi
            | WidgetKind::BackupUi
            | WidgetKind::Gatus
            | WidgetKind::ArgoCd
            | WidgetKind::Komodo => tile_editor::tile_placement(ui, ctx, &path, &widget),
        });
    });
    if widget.is_tile() && widget.enabled {
        tile_editor::real_size(ui, &widget);
    }
}

/// The line below the preview: whether the selected widget overlaps others on this monitor
/// (red), only others overlap (yellow) or nothing does.
fn overlap_line(ui: &mut Ui, scene: &Scene) {
    if !scene.widget.enabled {
        ui.label(RichText::new("This widget is off (Show): it is not drawn.").weak());
        return;
    }
    let mine = scene.partners(scene.selected);
    let names = |list: &[usize]| joined(&list.iter().map(|i| scene.name(*i)).collect::<Vec<_>>());
    if !mine.is_empty() {
        let text = format!("Overlaps {} on this monitor.", names(&mine));
        icons::label(ui, OVERLAP_SIGN, widgets::error(), RichText::new(text).color(widgets::error()));
        return;
    }
    let (text, color) = if scene.overlaps.is_empty() {
        ("No overlaps on this monitor.".to_owned(), widgets::ok())
    } else {
        let pairs: Vec<String> =
            scene.overlaps.iter().map(|o| format!("{} and {}", scene.name(o.pair.0), scene.name(o.pair.1))).collect();
        (format!("No overlap for this widget; these overlap: {}.", pairs.join("; ")), widgets::warning())
    };
    ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
}

/// The outline of an area: solid for a tile, dashed for the space lyrics or a trace may take.
fn outline(painter: &Painter, points: Vec<Pos2>, stroke: Stroke, dashed: bool) {
    if points.len() < 3 {
        return;
    }
    if dashed {
        let mut closed = points;
        closed.push(closed[0]);
        painter.add(Shape::dashed_line(&closed, stroke, 5.0, 3.0));
    } else {
        painter.add(Shape::closed_line(points, stroke));
    }
}

/// The monitor of the preview with every widget on it: the others dimmed, the selected one on top
/// (an audio trace runs its simulation), each area outlined (the selected one in the accent
/// colour, overlapping ones in red) and the parts two widgets share filled red. Clicks and drags
/// on it go to [`canvas_input`].
fn scene_canvas(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut WidgetEditor, scene: &Scene, list: &KeyPath, max: Vec2) {
    let m = scene.monitor;
    let (rect, response, painter) = preview_canvas(ui, m.size, max);
    let k = rect.width() / m.size[0];
    let at = |p: Point| Pos2::new(rect.left() + p[0] * k, rect.top() + p[1] * k);
    let dark = scene.widget.is_tile() && tile_editor::dark_figures(&scene.widget);
    if dark {
        painter.rect_filled(rect, 0.0, tile_editor::LIGHT_GROUND);
    }
    let ink = if dark { Color32::from_black_alpha(170) } else { Color32::from_white_alpha(170) };
    let mut others = painter.clone();
    others.multiply_opacity(OTHERS_OPACITY);
    for item in scene.items.iter().filter(|i| i.index != scene.selected) {
        paint_item(&others, rect, &m, item);
    }
    let mut running = false;
    match scene.item(scene.selected) {
        Some(item) if item.widget.kind == WidgetKind::AudioTrace => {
            running = paint_live_trace(ui, &painter, editor, item, rect, &m);
        }
        Some(item) => {
            editor.preview = None;
            paint_item(&painter, rect, &m, item);
        }
        None => editor.preview = None,
    }
    let red = widgets::error();
    for o in &scene.overlaps {
        let region: Vec<Pos2> = o.region.iter().map(|p| at(*p)).collect();
        painter.add(Shape::convex_polygon(region, red.gamma_multiply(0.35), Stroke::NONE));
    }
    for item in &scene.items {
        let stroke = if !scene.partners(item.index).is_empty() {
            Stroke::new(1.5_f32, red)
        } else if item.index == scene.selected {
            Stroke::new(1.5_f32, theme::palette().accent_fg)
        } else {
            Stroke::new(1.0_f32, ink.gamma_multiply(0.5))
        };
        outline(&painter, item.area.outline.iter().map(|p| at(*p)).collect(), stroke, !item.widget.is_tile());
    }
    // The ring at the position of lyrics and tiles (a trace has its dot).
    if scene.widget.kind != WidgetKind::AudioTrace {
        let [x, y] = scene.widget.position();
        let anchor = Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
        painter.circle_stroke(anchor, 3.0, Stroke::new(1.0_f32, ink));
    }
    canvas_input(ui, ctx, editor, scene, &response, rect, list);
    if running {
        ui.ctx().request_repaint_after(PREVIEW_FRAME);
    }
}

/// Clicks and drags on the preview. A click on another widget selects it, a click on the free
/// area places the selected widget there (a click on the selected widget leaves it). A drag that
/// starts on a widget selects it and moves it with the pointer, keeping the offset to where its
/// position lies as drawn ([`Footprint::at`], also when the widget was moved into the monitor);
/// one that starts elsewhere moves the selected widget's position with the pointer. A drag is
/// one undo step; a locked position does not move.
fn canvas_input(
    ui: &Ui,
    ctx: &mut Ctx<'_>,
    editor: &mut WidgetEditor,
    scene: &Scene,
    response: &egui::Response,
    rect: Rect,
    list: &KeyPath,
) {
    let size = scene.monitor.size;
    let k = rect.width() / size[0];
    let to_px = |p: Pos2| [(p.x - rect.left()) / k, (p.y - rect.top()) / k];
    let (slack, min) = (GRIP_SLACK / k, GRIP_MIN / k);
    let place = |ctx: &mut Ctx<'_>, index: usize, p: Point| {
        let path = list.index(index).key("position");
        let (x, y) = (p[0] / size[0], p[1] / size[1]);
        if !ctx.locked(&path) && x.is_finite() && y.is_finite() {
            ctx.set(&path, Value::Array(vec![rounded(x.clamp(0.0, 1.0), 3), rounded(y.clamp(0.0, 1.0), 3)]));
        }
    };
    let select = |editor: &mut WidgetEditor, index: usize| {
        if editor.selected != Some(index) {
            editor.selected = Some(index);
            editor.preview = None;
            ui.ctx().request_repaint();
        }
    };
    if response.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).or_else(|| response.interact_pointer_pos());
        editor.drag = origin.map(|origin| {
            let p = to_px(origin);
            match scene.hit(p, slack, min) {
                Some(index) => {
                    select(editor, index);
                    let grab = scene.item(index).map(|i| [i.area.at[0] - p[0], i.area.at[1] - p[1]]);
                    Drag { index, grab }
                }
                None => Drag { index: scene.selected, grab: None },
            }
        });
    }
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let drag = *editor.drag.get_or_insert(Drag { index: scene.selected, grab: None });
        let p = to_px(pos);
        place(ctx, drag.index, drag.grab.map_or(p, |g| [p[0] + g[0], p[1] + g[1]]));
    }
    if response.drag_stopped() {
        editor.drag = None;
        ctx.doc.end_edit();
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let p = to_px(pos);
        match scene.hit(p, slack, min) {
            Some(index) if index != scene.selected => select(editor, index),
            Some(_) => {}
            None => {
                place(ctx, scene.selected, p);
                ctx.doc.end_edit();
            }
        }
    }
    if editor.drag.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if let Some(pos) = response.hover_pos() {
        match scene.hit(to_px(pos), slack, min) {
            Some(index) if index != scene.selected => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                response
                    .clone()
                    .on_hover_text_at_pointer(format!("{}: click to edit it, drag to move it", scene.name(index)));
            }
            Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
            None => {}
        }
    }
}

/// A widget as the preview draws it (the selected trace is drawn by [`paint_live_trace`]).
fn paint_item(painter: &Painter, rect: Rect, m: &Monitor, item: &Item) {
    let k = rect.width() / m.size[0];
    match (&item.tile, item.widget.kind) {
        (Some(tile), _) => {
            let origin = rect.min + Vec2::new(item.area.grip[0] * k, item.area.grip[1] * k);
            tile_editor::paint_tile(painter, origin, k, tile);
        }
        (None, WidgetKind::Lyrics) => paint_lyrics(painter, rect, m, &item.widget),
        (None, _) => paint_still_trace(painter, rect, m, &item.widget),
    }
}

/// An audio trace that is not selected: its dot and a flat line to the edge (it does not move).
fn paint_still_trace(painter: &Painter, rect: Rect, m: &Monitor, widget: &WallpaperWidget) {
    let opacity = widget.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let k = rect.width() / m.size[0];
    let at = |p: Point| Pos2::new(rect.left() + p[0] * k, rect.top() + p[1] * k);
    let color = color32(widget.color().to_f32(), opacity);
    let (dot, _) = widget_area::trace_dot(widget, m);
    let d = TraceSettings::from_widget(widget).direction;
    let length = 2.0 * (m.size[0] + m.size[1]);
    let end = [dot[0] + d[0] * length, dot[1] + d[1] * length];
    let thickness = widget.thickness.clamp(THICKNESS_RANGE.0, THICKNESS_RANGE.1) * m.scale * k;
    painter.line_segment([at(dot), at(end)], Stroke::new(thickness.max(1.0), color));
    let radius = widget.dot_size.clamp(DOT_SIZE_RANGE.0, DOT_SIZE_RANGE.1) * m.scale * k / 2.0;
    if radius > 0.0 {
        painter.circle_filled(at(dot), radius.max(1.0), color);
    }
}

/// The selected audio trace, driven by a made-up beat, with its phase in the top left corner;
/// whether it animates (while it is on screen and the window has the focus: the settings app has
/// no animation loop otherwise).
fn paint_live_trace(
    ui: &Ui,
    painter: &Painter,
    editor: &mut WidgetEditor,
    item: &Item,
    rect: Rect,
    m: &Monitor,
) -> bool {
    let (widget, index, monitor, dpi_scale) = (&item.widget, item.index, m.size, m.scale);
    let settings = TraceSettings::from_widget(widget);
    let mut preview = match editor.preview.take() {
        Some(p) if p.index == index => p,
        _ => Preview { index, trace: Trace::new(settings), time: 0.0 },
    };
    preview.trace.set_settings(settings);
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
    let color = widget.color().to_f32();
    let opacity = widget.opacity.clamp(0.0, 1.0);
    let thickness = widget.thickness.clamp(THICKNESS_RANGE.0, THICKNESS_RANGE.1);
    let half = (thickness * scale / 2.0).max(0.5);
    let glow = widget.glow.clamp(0.0, 1.0);
    // The renderer's formula, at the scale of the preview.
    let glow_radius = glow_radius(thickness, glow, scale);
    if opacity > 0.0 {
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
    let text = match preview.trace.state() {
        TraceState::Drawing => "drawing (music plays)",
        TraceState::Silent => "silent: the line goes flat",
        TraceState::Stopped => "stopped: the rest runs out",
        TraceState::Idle => "idle: nothing to draw",
    };
    preview_caption(painter, rect, text, Color32::from_white_alpha(200));
    editor.preview = Some(preview);
    running
}

/// The text of a lyrics widget laid out like on the wallpaper: lines at most `max_width` wide,
/// aligned per `align` around the galley's origin; a text that does not fit on two lines is laid
/// out smaller (down to half the size).
fn lyrics_galley(
    painter: &Painter,
    text: &str,
    size: f32,
    max_width: f32,
    align: TextAlign,
    color: Color32,
) -> Arc<Galley> {
    let layout = |size: f32| {
        let mut job = LayoutJob::single_section(
            text.to_owned(),
            TextFormat { font_id: FontId::proportional(size), color, ..TextFormat::default() },
        );
        job.wrap.max_width = max_width;
        job.halign = match align {
            TextAlign::Left => Align::LEFT,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::RIGHT,
        };
        painter.layout_job(job)
    };
    let mut size = size.max(1.0);
    let floor = size / 2.0;
    let mut galley = layout(size);
    while galley.rows.len() > 2 && size > floor {
        size = (size * 0.9).max(floor);
        galley = layout(size);
    }
    galley
}

/// A lyrics widget: a made-up line in the widget's size (grown with the monitor's DPI scale and
/// shrunk with the preview, like a trace), colour, opacity, alignment, width and shadow, anchored
/// at its position. It does not animate.
fn paint_lyrics(painter: &Painter, rect: Rect, m: &Monitor, widget: &WallpaperWidget) {
    let opacity = widget.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let k = rect.width() / m.size[0];
    let scale = k * m.scale;
    // Where the renderer puts the lines: the block moved into the monitor.
    let block = widget_area::lyrics_block(widget, m);
    let [x, y] = widget_area::lyrics_anchor(widget, block);
    let anchor = rect.min + Vec2::new(x * k, y * k);
    let size = widget.font_size.clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1) * scale;
    let max_width = block[2] * k;
    let color = color32(widget.color().to_f32(), opacity);
    let galley = lyrics_galley(painter, SAMPLE_LINE, size, max_width, widget.align, color);
    // The anchor is the vertical centre of the lines.
    let pos = anchor - Vec2::new(0.0, galley.size().y / 2.0);
    if widget.shadow {
        // A soft dark shadow: two offset copies, the outer one fainter.
        let step = (1.5 * scale).max(1.0);
        for (offset, alpha) in [(2.0 * step, 0.25), (step, 0.45)] {
            let shade = Color32::from_black_alpha((alpha * opacity * 255.0).round() as u8);
            painter.galley_with_override_text_color(pos + Vec2::splat(offset), galley.clone(), shade);
        }
    }
    painter.galley(pos, galley, color);
}

/// The intro of the groups whose placing rows sit below the preview.
const PLACED_WITH_PREVIEW: &str = "Where the widget sits and how much room it takes are set with the preview.";

/// The settings of a widget: those every kind shares, then those of its kind (the keys of the
/// other kind are not shown; the problems list names those that are set).
fn settings(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    let intro = format!("{}: {}.", kind_label(w.kind), kind_summary(w.kind));
    super::kit::section(ui, "Widget", Some(&intro), |ui| {
        widgets::grid(ui, (path, "widget"), |ui| {
            let p = path.key("name");
            let example = match w.kind {
                WidgetKind::AudioTrace => "e.g. Pulse",
                WidgetKind::Lyrics => "e.g. Sing-along",
                WidgetKind::Kubernetes => "e.g. k3s",
                WidgetKind::Glances => "e.g. vm-docker-01",
                WidgetKind::CrontabUi => "e.g. Crontab",
                WidgetKind::BackupUi => "e.g. Backups",
                WidgetKind::Gatus => "e.g. Gatus",
                WidgetKind::ArgoCd => "e.g. Argo CD",
                WidgetKind::Komodo => "e.g. Komodo",
            };
            widgets::row(
                ui,
                ctx,
                &p,
                "Name",
                Some("Shown in the list and in `tesserac fx status` (optional)."),
                |ui, ctx| {
                    widgets::edit_string(ui, ctx, &p, &w.name, example);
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
                |ui, ctx| monitor_list::editor(ui, ctx, &p, monitor_list::Form::List),
            );
        });
    });
    match w.kind {
        WidgetKind::AudioTrace => trace_settings(ui, ctx, path, w),
        WidgetKind::Lyrics => lyrics_settings(ui, ctx, path, w),
        WidgetKind::Kubernetes
        | WidgetKind::Glances
        | WidgetKind::CrontabUi
        | WidgetKind::BackupUi
        | WidgetKind::Gatus
        | WidgetKind::ArgoCd
        | WidgetKind::Komodo => tile_editor::tile_settings(ui, ctx, path, w),
    }
}

/// The x and y of `position` (at `p`) as two drag values; unset, they show the kind's default
/// in the weak colour.
fn position_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, w: &WallpaperWidget) {
    let mut pos = w.position();
    let mut changed = false;
    let mut stopped = false;
    let unset = widgets::is_unset(ctx, p);
    ui.horizontal(|ui| {
        for (v, axis) in pos.iter_mut().zip(["x", "y"]) {
            let before = *v;
            // Outside 0–1 is off the monitor; a value outside the range stays until edited.
            let resp = widgets::add_value(
                ui,
                unset,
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
        ctx.set(p, Value::Array(pos.iter().map(|v| rounded(*v, 3)).collect()));
    }
    if stopped {
        ctx.doc.end_edit();
    }
}

/// The row of the shared `color`: unset, it shows the kind's default.
fn color_row(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    let p = path.key("color");
    let current = ctx.value(&p).or_else(|| Some(Value::String(w.color().to_hex())));
    widgets::row(ui, ctx, &p, "Colour", None, |ui, ctx| widgets::edit_color(ui, ctx, &p, current.as_ref()));
}

/// The rows that place a lyrics widget, below the preview: the position, the alignment and the
/// max width (the block its text may take).
fn lyrics_placement(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    let p = path.key("position");
    widgets::row_with_help(
        ui,
        ctx,
        &p,
        "Position",
        Some("Where the text sits; click the preview to place it."),
        Some(
            "Fractions of the monitor: x from the left, y from the top. The lines are centred on y; x is where they \
             start, their centre or where they end (see Alignment).",
        ),
        |ui, ctx| position_editor(ui, ctx, &p, w),
    );
    let p = path.key("align");
    widgets::row(ui, ctx, &p, "Alignment", Some("How the lines sit at the position."), |ui, ctx| {
        widgets::edit_choice(ui, ctx, &p, w.align.as_str(), ALIGN_CHOICES);
    });
    let p = path.key("max_width");
    widgets::row_with_help(
        ui,
        ctx,
        &p,
        "Max width",
        Some("Of the monitor width; a longer line wraps onto a second line, then gets smaller."),
        None,
        |ui, ctx| slider(ui, ctx, &p, w.max_width, MAX_WIDTH_RANGE, ""),
    );
}

/// The settings of a lyrics widget: the look of the text and where the lyrics come from.
fn lyrics_settings(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    super::kit::section(ui, "Text", Some(PLACED_WITH_PREVIEW), |ui| {
        widgets::grid(ui, (path, "text"), |ui| {
            let p = path.key("font_family");
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Font",
                Some("A font family installed on this PC; empty: Segoe UI."),
                None,
                |ui, ctx| {
                    widgets::edit_string(ui, ctx, &p, &w.font_family, DEFAULT_LYRICS_FONT);
                    let fonts = crate::choices::choices(Source::Fonts, &p, &ctx.known());
                    if let Some(Value::String(font)) = widgets::suggestions(ui, (&p, "fonts"), &fonts) {
                        ctx.set(&p, Value::String(font));
                    }
                },
            );
            let p = path.key("font_size");
            widgets::row(ui, ctx, &p, "Size", Some("Pixels at 100 % scaling."), |ui, ctx| {
                slider(ui, ctx, &p, w.font_size, FONT_SIZE_RANGE, " px");
            });
            color_row(ui, ctx, path, w);
            let p = path.key("shadow");
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Shadow",
                Some("A soft dark shadow keeps the text readable on bright wallpapers."),
                None,
                |ui, ctx| widgets::edit_bool(ui, ctx, &p, w.shadow),
            );
            let p = path.key("last_word");
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Last word",
                Some("Once it has been sung, the last word of each line can break off, tip over and fall away."),
                Some("A line of one word stays whole."),
                |ui, ctx| widgets::edit_choice(ui, ctx, &p, w.last_word.as_str(), LAST_WORD_CHOICES),
            );
            let p = path.key("opacity");
            widgets::row(ui, ctx, &p, "Opacity", None, |ui, ctx| slider(ui, ctx, &p, w.opacity, UNIT, ""));
        });
    });
    super::kit::section(
        ui,
        "Lyrics",
        Some(
            "Shows the current line while a song with synchronized lyrics plays, word by word as it is sung; for \
             other songs artist and title (see Without lyrics). Hidden while nothing plays or the song is paused.",
        ),
        |ui| super::bar::lyrics_rows(ui, ctx, path),
    );
}

/// The rows that place an audio trace, below the preview: the dot, the direction and the height
/// (the band its line sweeps).
fn trace_placement(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    let p = path.key("position");
    widgets::row_with_help(
        ui,
        ctx,
        &p,
        "Dot position",
        Some("Where the dot sits; click the preview to place it."),
        Some("Fractions of the monitor: x from the left, y from the top."),
        |ui, ctx| position_editor(ui, ctx, &p, w),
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
            let unset = widgets::is_unset(ctx, &p);
            widgets::combo((path, "direction")).selected_text(widgets::value_text(shown, unset)).show_ui(ui, |ui| {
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
                let resp = widgets::add_value(
                    ui,
                    unset,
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
}

/// The settings of an audio trace: the look of the line and how it follows the music.
#[allow(clippy::too_many_lines)]
fn trace_settings(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    super::kit::section(ui, "Line", Some(PLACED_WITH_PREVIEW), |ui| {
        widgets::grid(ui, (path, "line"), |ui| {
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
            color_row(ui, ctx, path, w);
            let p = path.key("thickness");
            widgets::row(ui, ctx, &p, "Thickness", Some("Pixels at 100 % scaling."), |ui, ctx| {
                slider(ui, ctx, &p, w.thickness, THICKNESS_RANGE, " px");
            });
            let p = path.key("glow");
            widgets::row(ui, ctx, &p, "Glow", Some("0 = no glow."), |ui, ctx| slider(ui, ctx, &p, w.glow, UNIT, ""));
            let p = path.key("dot_size");
            widgets::row(
                ui,
                ctx,
                &p,
                "Dot size",
                Some("Diameter in pixels at 100 % scaling; 0 = no dot."),
                |ui, ctx| {
                    slider(ui, ctx, &p, w.dot_size, DOT_SIZE_RANGE, " px");
                },
            );
            let p = path.key("opacity");
            widgets::row(ui, ctx, &p, "Opacity", None, |ui, ctx| slider(ui, ctx, &p, w.opacity, UNIT, ""));
        });
    });

    super::kit::section(ui, "Music", None, |ui| {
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
                |ui, ctx| {
                    widgets::edit_choice(
                        ui,
                        ctx,
                        &p,
                        mode,
                        &[("beat", "the beat (heart beats)"), ("level", "the loudness")],
                    )
                },
            );
            let p = path.key("band");
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Listens to",
                Some(
                    "Which part of the sound drives the line. A band pulses on every clear rise in it: bass on kick \
                 drums, mids on snares and claps (and the click of a kick), treble on hi-hats. The whole spectrum \
                 uses the beat detection of the analysis.",
                ),
                Some(
                    "Bass is 40–260 Hz, mids 260 Hz–3.6 kHz, treble 3.6–16 kHz. For the treble a sensitivity of 0.7–0.8 \
                 is recommended (soft hi-hats come out weak); a bass line of its own pulses only in part.",
                ),
                |ui, ctx| widgets::edit_choice(ui, ctx, &p, w.band.as_str(), BAND_CHOICES),
            );
            // The rows of the mode; values the mode hides stay in the file (see `music_rows`).
            for row in music_rows(w.mode, w.jitter, ctx.value(&path.key("smoothing")).is_some()) {
                let p = path.key(row.key());
                let (label, help, value) = match row {
                    MusicRow::Sensitivity => ("Sensitivity", row.help(w.mode), w.sensitivity),
                    MusicRow::Jitter => ("Jitter", row.help(w.mode), w.jitter),
                    MusicRow::Smoothing => ("Smoothing", row.help(w.mode), w.smoothing),
                };
                widgets::row_with_help(ui, ctx, &p, label, Some(help), None, |ui, ctx| {
                    slider(ui, ctx, &p, value, UNIT, "");
                });
            }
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
            if w.dot_size > 0.0 || ctx.value(&p).is_some() {
                let dot = match w.dot_after_silence {
                    DotAfterSilence::Keep => "keep",
                    DotAfterSilence::Fade => "fade",
                    DotAfterSilence::Hide => "hide",
                };
                widgets::row(
                    ui,
                    ctx,
                    &p,
                    "Dot after silence",
                    Some("What the dot does once the line stopped."),
                    |ui, ctx| {
                        widgets::edit_choice(
                            ui,
                            ctx,
                            &p,
                            dot,
                            &[("keep", "stays"), ("fade", "fades out"), ("hide", "disappears")],
                        );
                    },
                );
            }
            output_device_row(ui, ctx);
        });
    });
}

/// The output device whose sound is captured (`[wallpaper] audio_device`): one setting for every
/// audio reactive wallpaper and widget, also on the Options tab.
fn output_device_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = KeyPath::parse("wallpaper.audio_device");
    widgets::row_with_help(
        ui,
        ctx,
        &p,
        "Output device",
        Some(
            "For every audio reactive wallpaper and widget. Part of the device name; `tesserac fx status` lists them.",
        ),
        Some(
            "Empty: the default output device. Case does not matter; an endpoint id works as well. Without a \
             match the default device is captured.",
        ),
        |ui, ctx| {
            let current = ctx.value(&p).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            widgets::edit_string(ui, ctx, &p, &current, "Default device");
        },
    );
}

/// A slider of the music settings whose use depends on the mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MusicRow {
    Sensitivity,
    Jitter,
    Smoothing,
}

impl MusicRow {
    const fn key(self) -> &'static str {
        match self {
            Self::Sensitivity => "sensitivity",
            Self::Jitter => "jitter",
            Self::Smoothing => "smoothing",
        }
    }

    /// The help line in `mode`.
    const fn help(self, mode: TraceMode) -> &'static str {
        match (self, mode) {
            (Self::Sensitivity, TraceMode::Beat) => {
                "Which beats count and how tall they get: higher, weaker beats count."
            }
            (Self::Sensitivity, TraceMode::Level) => "The gain: higher, the dot jumps higher at the same loudness.",
            (Self::Jitter, TraceMode::Beat) => "A little unrest of the line with the loudness between beats; 0 = flat.",
            (Self::Jitter, TraceMode::Level) => "A little unrest on top of the loudness; 0 = none.",
            (Self::Smoothing, TraceMode::Beat) => {
                "Calms the jitter; 0 = none, 1 = half a second. Beats are not delayed."
            }
            (Self::Smoothing, TraceMode::Level) => "Calms the loudness the dot follows; 0 = none, 1 = half a second.",
        }
    }
}

/// The sliders of the music settings in `mode`, in their order: the beat mode has sensitivity,
/// jitter and, only when there is jitter (or it is set), smoothing; the loudness mode has
/// sensitivity (the gain), smoothing and jitter. A hidden value stays in the file.
pub(crate) fn music_rows(mode: TraceMode, jitter: f32, smoothing_set: bool) -> Vec<MusicRow> {
    match mode {
        TraceMode::Beat if jitter > 0.0 || smoothing_set => {
            vec![MusicRow::Sensitivity, MusicRow::Jitter, MusicRow::Smoothing]
        }
        TraceMode::Beat => vec![MusicRow::Sensitivity, MusicRow::Jitter],
        TraceMode::Level => vec![MusicRow::Sensitivity, MusicRow::Smoothing, MusicRow::Jitter],
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ui::test_support::{doc, render, shows, shows_part, snapshot};
    use crate::ui::widgets::{Live, UiState};
    use tessera_config::widget::TraceBand;

    /// The monitor the preview stands for without the window manager.
    const PREVIEW_MONITOR: [f32; 2] = widget_area::STAND_IN;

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

    /// C18, P6v9-N4: the monitors of a widget are the one monitor list editor: the `[[monitors]]`
    /// names and the connected monitors, "primary" and the entries of the file; none are made up.
    #[test]
    fn widget_monitors_come_from_the_known_monitors() {
        let text = "[[monitors]]\nname = \"left\"\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n\
                    monitors = [1, \"primary\", \"tv\"]\n";
        let mut d = doc(text);
        let live = Live { snapshot: Some(snapshot(&["DELL", "LG"])), ..Live::default() };
        let texts = render(&mut d, &mut UiState::default(), &live, editor);
        for shown in ["left", "0: DELL", "1: LG", "the primary monitor", "\"tv\"", "these:"] {
            assert!(shows(&texts, shown), "{shown}: {texts:?}");
        }
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
        assert!(!shows(&texts, "0: DELL") && !shows(&texts, "1: Monitor"), "no made-up indices: {texts:?}");
        assert!(shows(&texts, "left") && shows(&texts, "monitor 1"), "{texts:?}");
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
        assert_eq!(w.color(), tessera_core::Color::rgb(255, 0, 0));
        assert_eq!(w.glow, WallpaperWidget::default().glow, "unusable values fall back to the default");
        assert_eq!(w.dot_after_silence, DotAfterSilence::Fade);
        assert_eq!(widget_of(&Value::Table(Table::new())), WallpaperWidget::default());
        assert_eq!(monitors_text(&w.monitors), "monitor 1, the primary monitor");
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
            rect: tessera_core::Rect::new(i32::try_from(index).unwrap() * 4000, 0, width, height),
            work_area: tessera_core::Rect::new(0, 0, width, height),
            dpi,
            focused_workspace: 0,
            workspaces: Vec::new(),
        };
        let snapshot = [monitor(0, 2560, 1440, 120), monitor(1, 3840, 2160, 192), monitor(2, 800, 600, 0)];
        let known = widget_area::monitors(&snapshot, &[]);
        let geometry: Vec<([f32; 2], f32)> = known.iter().map(|m| (m.monitor.size, m.monitor.scale)).collect();
        assert_eq!(geometry, [([2560.0, 1440.0], 1.25), ([3840.0, 2160.0], 2.0), ([800.0, 600.0], 1.0)]);
        assert_eq!(widget_area::Monitor::new([1920.0, 1080.0], 960).scale, 4.0, "clamped");
        let stand_in = widget_area::monitors(&[], &[]);
        assert_eq!((stand_in[0].monitor.size, stand_in[0].monitor.scale), (PREVIEW_MONITOR, 1.0), "no window manager");
        // At 200 % the line of a 3840 px wide monitor in a 640 px wide preview: 2.5 px × 2 / 6.
        let (size, dpi_scale) = geometry[1];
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

    /// The music settings follow the mode: "Listens to" right below "Reacts to"; the beat mode
    /// shows smoothing only with jitter (or when it is set), the loudness mode shows the
    /// sensitivity as the gain. Showing them changes nothing, so hidden values stay.
    #[test]
    fn the_music_settings_follow_the_mode() {
        use MusicRow::{Jitter, Sensitivity, Smoothing};
        assert_eq!(music_rows(TraceMode::Beat, 0.0, false), [Sensitivity, Jitter]);
        assert_eq!(music_rows(TraceMode::Beat, 0.1, false), [Sensitivity, Jitter, Smoothing]);
        assert_eq!(music_rows(TraceMode::Beat, 0.0, true), [Sensitivity, Jitter, Smoothing]);
        assert_eq!(music_rows(TraceMode::Level, 0.0, false), [Sensitivity, Smoothing, Jitter]);

        let texts = |extra: &str| {
            let mut d = doc(&format!("[[wallpaper.widgets]]\nkind = \"audio-trace\"\n{extra}"));
            let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
            assert!(!d.is_dirty(), "{extra}");
            texts
        };
        let at = |texts: &[String], text: &str| texts.iter().position(|t| t == text).unwrap();
        let flat = texts("jitter = 0.0\n");
        assert!(at(&flat, "Reacts to") < at(&flat, "Listens to") && at(&flat, "Listens to") < at(&flat, "Sensitivity"));
        assert!(shows(&flat, Sensitivity.help(TraceMode::Beat)) && shows(&flat, "Jitter"), "{flat:?}");
        assert!(!shows(&flat, "Smoothing"), "no jitter, nothing to smooth: {flat:?}");
        assert!(shows(&texts(""), "Smoothing"), "the default jitter");
        assert!(shows(&texts("jitter = 0.0\nsmoothing = 0.4\n"), "Smoothing"), "set anyway");
        let level = texts("mode = \"level\"\njitter = 0.0\n");
        for shown in ["Smoothing", "Jitter", Sensitivity.help(TraceMode::Level), Smoothing.help(TraceMode::Level)] {
            assert!(shows(&level, shown), "{shown}: {level:?}");
        }
        assert!(!shows(&level, Sensitivity.help(TraceMode::Beat)));
    }

    /// A frame of the widgets tab with `events`: the drawn texts with their rectangles.
    fn tab_frame(
        c: &egui::Context,
        events: Vec<egui::Event>,
        d: &mut crate::document::Document,
        state: &mut UiState,
    ) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 4000.0))),
            events,
            ..egui::RawInput::default()
        };
        let live = Live::default();
        let out = c.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                editor(ui, &mut ctx);
            });
        });
        crate::ui::test_support::drawn_texts(&out).into_iter().map(|(t, _, r)| (t, r)).collect()
    }

    /// The music settings edit the output device of `[wallpaper] audio_device`, the one setting
    /// for every audio reactive wallpaper and widget.
    #[test]
    fn the_output_device_is_the_global_one() {
        let mut d = doc("[wallpaper]\naudio_device = \"QuadCast\"\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n");
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
        assert!(shows(&texts, "Output device") && shows(&texts, "QuadCast"), "{texts:?}");

        let mut d = doc("[[wallpaper.widgets]]\nkind = \"audio-trace\"\n");
        let mut state = UiState::default();
        let c = egui::Context::default();
        crate::ui::theme::install(&c);
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = tab_frame(&c, Vec::new(), &mut d, &mut state);
        }
        let field = texts.iter().find(|(t, _)| t == "Default device").map(|(_, r)| r.center()).unwrap();
        for events in crate::ui::test_support::click(field) {
            tab_frame(&c, events, &mut d, &mut state);
        }
        tab_frame(&c, vec![egui::Event::Text("USB".into())], &mut d, &mut state);
        let device = d.user_value(&KeyPath::parse("wallpaper.audio_device")).cloned();
        assert_eq!(device, Some(Value::String("USB".into())));
        assert!(d.user_value(&KeyPath::parse("wallpaper.widgets[0].audio_device")).is_none());
    }

    /// Review P6v14: set values stay visible (smoothing with jitter 0 in beat mode), the loudness
    /// mode shows every slider, and band and output device show with it.
    #[test]
    fn music_rows_keep_set_values_visible() {
        assert!(music_rows(TraceMode::Beat, 0.0, true).contains(&MusicRow::Smoothing));
        assert_eq!(music_rows(TraceMode::Level, 0.0, false).len(), 3);
        let mut d = doc(
            "[[wallpaper.widgets]]\nkind = \"audio-trace\"\nmode = \"level\"\nband = \"treble\"\nsensitivity = 0.7\n",
        );
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
        assert!(shows(&texts, "the treble") && shows(&texts, "Output device"), "{texts:?}");
        assert!(!d.is_dirty());
    }

    /// `band` and `smoothing` are read from the table, edited in the music settings and used by
    /// the preview: with every band the made-up beat makes the line jump.
    #[test]
    fn band_and_smoothing_are_edited_and_previewed() {
        let table: Value = toml::from_str::<Table>("band = \"treble\"\nsmoothing = 0.3\n").map(Value::Table).unwrap();
        let w = widget_of(&table);
        assert_eq!((w.band, w.smoothing), (TraceBand::Treble, 0.3));
        let bad: Value = toml::from_str::<Table>("band = \"sub\"\n").map(Value::Table).unwrap();
        assert_eq!(widget_of(&bad).band, TraceBand::All, "an unknown band falls back to the default");
        assert!(TraceBand::ALL.iter().all(|b| BAND_CHOICES.iter().any(|(v, _)| *v == b.as_str())), "every band");

        let mut d = doc("[[wallpaper.widgets]]\nkind = \"audio-trace\"\nband = \"bass\"\n");
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
        for shown in ["Listens to", "the bass", "Smoothing"] {
            assert!(shows(&texts, shown), "{shown}: {texts:?}");
        }
        assert!(!d.is_dirty());

        for band in TraceBand::ALL {
            let widget = WallpaperWidget { band, smoothing: 0.5, ..WallpaperWidget::default() };
            let mut trace = Trace::new(TraceSettings::from_widget(&widget));
            let mut t = 0.0;
            for _ in 0..120 {
                t += 1.0 / 30.0;
                trace.step(1.0 / 30.0, &simulated_input(t), PREVIEW_MONITOR);
            }
            // The highest point of the line (the baseline is at y = 540, the amplitude 0.12).
            let mut segments = Vec::new();
            trace.segments(PREVIEW_MONITOR, &mut segments);
            let top = segments.iter().map(|s| s[1].min(s[3])).fold(f32::MAX, f32::min);
            let highest = (540.0 - top) / (0.12 * 1080.0);
            assert!(highest > 0.5, "{band:?}: the line jumps ({highest})");
        }
    }

    /// The options of a lyrics widget: a text section and the lyrics section of the bar's lyrics
    /// widget; none of the trace's (nor its audio warning). Showing them changes nothing.
    #[test]
    fn lyrics_widgets_show_their_own_settings() {
        let mut d = doc(
            "[wallpaper]\nenabled = true\naudio = false\n[[wallpaper.widgets]]\nkind = \"lyrics\"\noffset_ms = 250\n",
        );
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
        for shown in [
            "Text",
            "Position",
            "Alignment",
            "centred on it",
            "Font",
            "Segoe UI",
            "Size",
            "Colour",
            "Max width",
            "Shadow",
            "Last word",
            "stays in the line",
            "Opacity",
            "Lyrics",
            "Offset",
            "Look up online (LRCLIB)",
            "Sends the title, artist, album and length of the playing track to lrclib.net.",
            "Lyrics folder",
            "Reveal",
            "word by word as it is sung",
            "Without lyrics",
            "artist and title, muted",
            SAMPLE_LINE,
        ] {
            assert!(shows(&texts, shown), "{shown}: {texts:?}");
        }
        assert!(shows_part(&texts, "Lyrics: the sung line of the playing song"), "the kind: {texts:?}");
        for hidden in ["Line", "Music", "Dot position", "Speed", "Glow", "Reacts to", "Output device"] {
            assert!(!shows(&texts, hidden), "{hidden}: {texts:?}");
        }
        assert!(!shows_part(&texts, "Audio capture is off"), "{texts:?}");
        assert!(!d.is_dirty(), "rendering changes nothing");
        // Every alignment and every choice of the last word has a label.
        assert!(TextAlign::ALL.iter().all(|a| ALIGN_CHOICES.iter().any(|(v, _)| *v == a.as_str())));
        assert!(
            [tessera_config::widget::LastWord::Stay, tessera_config::widget::LastWord::BreakOff]
                .iter()
                .all(|l| LAST_WORD_CHOICES.iter().any(|(v, _)| *v == l.as_str()))
        );
    }

    /// A trace shows none of the lyrics options and keeps its audio warning.
    #[test]
    fn traces_do_not_show_the_lyrics_settings() {
        let mut d = doc("[wallpaper]\naudio = false\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n");
        let texts = render(&mut d, &mut UiState::default(), &Live::default(), editor);
        assert!(shows(&texts, "Dot position") && shows(&texts, "Music"), "{texts:?}");
        assert!(shows_part(&texts, "Audio capture is off"), "{texts:?}");
        for hidden in
            ["Text", "Alignment", "Max width", "Shadow", "Last word", "Look up online (LRCLIB)", "Reveal", SAMPLE_LINE]
        {
            assert!(!shows(&texts, hidden), "{hidden}: {texts:?}");
        }
        assert!(!d.is_dirty());
    }

    #[test]
    fn lyrics_tables_are_read() {
        let table: Value = toml::from_str::<Table>(
            "kind = \"lyrics\"\nfont_family = \"Bahnschrift\"\nfont_size = 48\nalign = \"left\"\nmax_width = 0.4\n\
             shadow = false\noffset_ms = -250\nonline = false\nlyrics_dir = 'D:\\Lyrics'\nreveal = \"line\"\n\
             fallback = \"hide\"\nlast_word = \"break-off\"\n",
        )
        .map(Value::Table)
        .unwrap();
        let w = widget_of(&table);
        assert_eq!(
            (w.kind, w.font(), w.font_size, w.align),
            (WidgetKind::Lyrics, "Bahnschrift", 48.0, TextAlign::Left)
        );
        assert_eq!((w.max_width, w.shadow, w.offset_ms, w.online), (0.4, false, -250, false));
        assert_eq!(w.lyrics_dir, "D:\\Lyrics");
        assert_eq!(
            (w.reveal, w.fallback, w.last_word),
            (
                tessera_config::bar::LyricsReveal::Line,
                tessera_config::bar::LyricsFallback::Hide,
                tessera_config::widget::LastWord::BreakOff
            )
        );
        // Unset position and colour are the kind's defaults.
        assert_eq!(
            (w.position(), w.color()),
            (WidgetKind::Lyrics.default_position(), WidgetKind::Lyrics.default_color())
        );
        let t = new_widget_table(WidgetKind::Lyrics, None);
        assert_eq!(toml::to_string(&t).unwrap(), "kind = \"lyrics\"\n");
        assert!(widget_of(&t).unused_keys().is_empty());
    }

    /// The text of a lyrics widget wraps at its width onto at most two lines; longer text is
    /// laid out smaller.
    #[test]
    fn lyrics_wrap_then_shrink() {
        let c = egui::Context::default();
        let mut rows = (0, 0);
        let _ = c.run(egui::RawInput::default(), |c| {
            let painter = c.layer_painter(egui::LayerId::background());
            let one = lyrics_galley(&painter, SAMPLE_LINE, 14.0, 2000.0, TextAlign::Center, Color32::WHITE);
            let narrow = lyrics_galley(&painter, SAMPLE_LINE, 14.0, 120.0, TextAlign::Center, Color32::WHITE);
            rows = (one.rows.len(), narrow.rows.len());
        });
        assert_eq!(rows.0, 1);
        assert!(rows.1 <= 2, "{rows:?}");
    }

    /// The "New widget" row offers both kinds with what they show; adding a lyrics widget writes
    /// only its kind, and a click on its preview places it.
    #[test]
    fn a_lyrics_widget_is_added_and_placed() {
        let mut d = doc("[wallpaper]\nenabled = true\n");
        let mut state = UiState::default();
        let c = egui::Context::default();
        crate::ui::theme::install(&c);
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = tab_frame(&c, Vec::new(), &mut d, &mut state);
        }
        let at = |texts: &[(String, egui::Rect)], text: &str| {
            texts
                .iter()
                .find(|(t, _)| t == text)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{text}: {texts:?}"))
        };
        let mut click = |texts: &[(String, egui::Rect)], text: &str, d: &mut crate::document::Document| {
            for events in crate::ui::test_support::click(at(texts, text)) {
                tab_frame(&c, events, d, &mut state);
            }
            let mut texts = Vec::new();
            for _ in 0..2 {
                texts = tab_frame(&c, Vec::new(), d, &mut state);
            }
            texts
        };
        let open = click(&texts, kind_label(WidgetKind::AudioTrace), &mut d);
        for kind in WidgetKind::ALL {
            assert!(open.iter().any(|(t, _)| t == kind_label(kind)), "{kind:?}: {open:?}");
            // The status tiles name what they show in their tooltip, under a heading.
            let summary = open.iter().any(|(t, _)| t == kind_summary(kind));
            assert_eq!(summary, !kind.is_tile(), "{kind:?}: {open:?}");
        }
        assert!(open.iter().any(|(t, _)| t == TILES_HEADING), "{open:?}");
        let chosen = click(&open, kind_label(WidgetKind::Lyrics), &mut d);
        let added = click(&chosen, "Add widget", &mut d);
        let widget = d.user_value(&KeyPath::parse("wallpaper.widgets[0]")).cloned();
        assert_eq!(widget.map(|w| toml::to_string(&w).unwrap()).as_deref(), Some("kind = \"lyrics\"\n"));
        assert!(added.iter().any(|(t, _)| t == SAMPLE_LINE), "{added:?}");

        // A click on the selected widget leaves it; one on the free area above puts it there.
        click(&added, SAMPLE_LINE, &mut d);
        assert_eq!(d.user_value(&KeyPath::parse("wallpaper.widgets[0].position")), None);
        let text = at(&added, SAMPLE_LINE);
        for events in crate::ui::test_support::click(text - Vec2::new(0.0, 60.0)) {
            tab_frame(&c, events, &mut d, &mut state);
        }
        let position = d.user_value(&KeyPath::parse("wallpaper.widgets[0].position")).cloned();
        let position = position.and_then(|p| p.as_array().cloned()).unwrap();
        assert_eq!(position.len(), 2);
        let (x, y) = (position[0].as_float().unwrap(), position[1].as_float().unwrap());
        assert!((0.2..0.8).contains(&x) && (0.3..0.75).contains(&y), "above the text: {x} {y}");
    }

    /// One frame of the widgets tab `width` points wide (4000 high).
    fn sized_frame(
        c: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
        d: &mut crate::document::Document,
        state: &mut UiState,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 4000.0))),
            events,
            ..egui::RawInput::default()
        };
        let live = Live::default();
        c.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                editor(ui, &mut ctx);
            });
        })
    }

    /// A few frames, so that the layout settles.
    fn settled(
        c: &egui::Context,
        width: f32,
        d: &mut crate::document::Document,
        state: &mut UiState,
    ) -> egui::FullOutput {
        let mut out = sized_frame(c, width, Vec::new(), d, state);
        for _ in 0..3 {
            out = sized_frame(c, width, Vec::new(), d, state);
        }
        out
    }

    fn context() -> egui::Context {
        let c = egui::Context::default();
        crate::ui::theme::install(&c);
        c
    }

    /// Where `text` is drawn (the first time).
    fn text_at(out: &egui::FullOutput, text: &str) -> egui::Rect {
        let all = crate::ui::test_support::drawn_texts(out);
        all.iter()
            .find(|(t, ..)| t == text)
            .map(|(_, _, r)| *r)
            .unwrap_or_else(|| panic!("{text}: {:?}", all.iter().map(|t| &t.0).collect::<Vec<_>>()))
    }

    /// The monitor of the preview: the mesh with its dark gradient.
    fn canvas_at(out: &egui::FullOutput) -> egui::Rect {
        let top = Color32::from_rgb(0x1b, 0x23, 0x3a);
        crate::ui::test_support::shapes(out)
            .iter()
            .find_map(|s| match s {
                Shape::Mesh(m) if m.vertices.len() == 4 && m.vertices[0].color == top => {
                    Some(egui::Rect::from_two_pos(m.vertices[0].pos, m.vertices[2].pos))
                }
                _ => None,
            })
            .unwrap()
    }

    /// The centre of a widget's grip on the preview of the stand-in monitor.
    fn grip_centre(canvas: egui::Rect, w: &WallpaperWidget) -> egui::Pos2 {
        let monitor = Monitor::new(widget_area::STAND_IN, 0);
        let [x, y, width, height] = widget_area::footprint(w, &monitor, Utc::now()).grip;
        let k = canvas.width() / widget_area::STAND_IN[0];
        canvas.min + Vec2::new((x + width / 2.0) * k, (y + height / 2.0) * k)
    }

    const TWO_TILES: &str = "[wallpaper]\nenabled = true\n\
        [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\"\nposition = [0.1, 0.1]\n\
        [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argocd.example.internal\"\nposition = [0.6, 0.6]\n";

    /// On a wide page the preview has a column of its own beside the list and the settings, with
    /// the rows that place the widget right below it (and only there); no row of the settings
    /// reaches into it. On a narrow page it sits in the one column, between the list and the
    /// settings.
    #[test]
    fn the_preview_stays_beside_the_settings_on_a_wide_page() {
        for width in [1100.0, 1600.0] {
            let c = context();
            let mut d = doc(TWO_TILES);
            let mut state = UiState::default();
            let out = settled(&c, width, &mut d, &mut state);
            let (list, preview) = (text_at(&out, "Widgets on the wallpaper"), text_at(&out, "Preview"));
            assert!((list.top() - preview.top()).abs() < 2.0, "{width}: side by side {list:?} {preview:?}");
            let canvas = canvas_at(&out);
            for placing in ["Position", "Anchor", "Size"] {
                let r = text_at(&out, placing);
                assert!(r.left() >= canvas.left() && r.top() > canvas.bottom(), "{width}: {placing} at {r:?}");
            }
            let texts = crate::ui::test_support::drawn_texts(&out);
            assert_eq!(texts.iter().filter(|t| t.0 == "Position").count(), 1, "{width}: once");
            for setting in ["Name", "Address", "Open nothing", "Colour"] {
                let r = text_at(&out, setting);
                assert!(r.right() <= canvas.left(), "{width}: {setting} at {r:?} reaches the preview at {canvas:?}");
            }
            assert!(!d.is_dirty());
        }
        let c = context();
        let mut d = doc(TWO_TILES);
        let out = settled(&c, 900.0, &mut d, &mut UiState::default());
        let canvas = canvas_at(&out);
        assert!(text_at(&out, "Add widget").bottom() < canvas.top(), "below the list");
        assert!(text_at(&out, "Position").top() > canvas.bottom());
        assert!(text_at(&out, "Name").top() > text_at(&out, "Size").bottom(), "the settings below the placing rows");
    }

    /// How many warning signs (the triangle of [`OVERLAP_SIGN`]) are drawn in `color`: the
    /// triangle is the one long stroke of the symbol.
    fn overlap_signs(out: &egui::FullOutput, color: Color32) -> usize {
        crate::ui::test_support::shapes(out)
            .iter()
            .filter(|s| {
                matches!(s, Shape::Path(p) if p.points.len() > 8
                    && p.stroke.color == egui::epaint::ColorMode::Solid(color))
            })
            .count()
    }

    /// The preview shows the other widgets of the monitor and marks overlaps: the line below it
    /// names the widgets the selected one overlaps, or those that overlap each other, and the list
    /// marks every widget that overlaps another.
    #[test]
    fn overlaps_are_named_below_the_preview_and_marked_in_the_list() {
        let text = "[wallpaper]\nenabled = true\n\
            [[wallpaper.widgets]]\nkind = \"backup-ui\"\nposition = [0.1, 0.1]\n\
            [[wallpaper.widgets]]\nkind = \"gatus\"\nposition = [0.12, 0.1]\n\
            [[wallpaper.widgets]]\nkind = \"komodo\"\nposition = [0.7, 0.7]\n";
        let c = context();
        let mut d = doc(text);
        let mut state = UiState::default();
        state.widget_editor.selected = Some(1);
        let out = settled(&c, 1600.0, &mut d, &mut state);
        let texts: Vec<String> = crate::ui::test_support::drawn_texts(&out).into_iter().map(|t| t.0).collect();
        assert!(shows(&texts, "Overlaps backup-ui #1 on this monitor."), "{texts:?}");
        assert_eq!(overlap_signs(&out, widgets::warning()), 2, "both overlapping widgets");
        assert_eq!(overlap_signs(&out, widgets::error()), 1, "the sign of the line below the preview");
        // The other widgets are drawn: the example figures of Komodo's tile.
        assert!(shows(&texts, "17/18"), "{texts:?}");

        state.widget_editor.selected = Some(2);
        let out = settled(&c, 1600.0, &mut d, &mut state);
        let texts: Vec<String> = crate::ui::test_support::drawn_texts(&out).into_iter().map(|t| t.0).collect();
        assert!(shows(&texts, "No overlap for this widget; these overlap: backup-ui #1 and gatus #2."), "{texts:?}");
        assert!(!d.is_dirty());

        let mut d = doc(TWO_TILES);
        let out = settled(&c, 1600.0, &mut d, &mut UiState::default());
        let texts: Vec<String> = crate::ui::test_support::drawn_texts(&out).into_iter().map(|t| t.0).collect();
        assert!(shows(&texts, "No overlaps on this monitor."), "{texts:?}");
        assert_eq!(overlap_signs(&out, widgets::warning()) + overlap_signs(&out, widgets::error()), 0);
    }

    /// A click on another widget in the preview selects it and writes nothing; a drag that starts
    /// on a widget selects it and moves it by as much as the pointer moves (not its corner to
    /// the pointer), in one undo step, and leaves the others alone.
    #[test]
    fn the_preview_selects_and_moves_the_widget_under_the_pointer() {
        let c = context();
        let mut d = doc(TWO_TILES);
        let mut state = UiState::default();
        state.widget_editor.selected = Some(0);
        let out = settled(&c, 1600.0, &mut d, &mut state);
        let canvas = canvas_at(&out);
        let argo = widget_of(&d.user_value(&KeyPath::parse("wallpaper.widgets[1]")).cloned().unwrap());
        let at = grip_centre(canvas, &argo);
        for events in crate::ui::test_support::click(at) {
            sized_frame(&c, 1600.0, events, &mut d, &mut state);
        }
        assert_eq!(state.widget_editor.selected, Some(1));
        assert!(!d.is_dirty(), "selecting writes nothing");

        state.widget_editor.selected = Some(0);
        settled(&c, 1600.0, &mut d, &mut state);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let shift = Vec2::new(48.0, 27.0);
        sized_frame(&c, 1600.0, vec![egui::Event::PointerMoved(at), button(at, true)], &mut d, &mut state);
        for step in 1..=6 {
            let p = at + shift * (step as f32 / 6.0);
            sized_frame(&c, 1600.0, vec![egui::Event::PointerMoved(p)], &mut d, &mut state);
        }
        sized_frame(&c, 1600.0, vec![button(at + shift, false)], &mut d, &mut state);
        settled(&c, 1600.0, &mut d, &mut state);
        assert_eq!(state.widget_editor.selected, Some(1), "the dragged widget is selected");
        let k = canvas.width() / widget_area::STAND_IN[0];
        let moved = d.user_value(&KeyPath::parse("wallpaper.widgets[1].position")).and_then(Value::as_array).cloned();
        let moved: Vec<f64> = moved.unwrap().iter().map(|v| v.as_float().unwrap()).collect();
        let expected = [0.6 + f64::from(shift.x / k / 1920.0), 0.6 + f64::from(shift.y / k / 1080.0)];
        assert!(
            (moved[0] - expected[0]).abs() < 0.005 && (moved[1] - expected[1]).abs() < 0.005,
            "{moved:?} {expected:?}"
        );
        let gatus = d.user_value(&KeyPath::parse("wallpaper.widgets[0].position")).cloned();
        assert_eq!(gatus, Some(Value::Array(vec![Value::Float(0.1), Value::Float(0.1)])), "the other stays");
        assert!(d.undo());
        let back = d.user_value(&KeyPath::parse("wallpaper.widgets[1].position")).cloned();
        assert_eq!(back, Some(Value::Array(vec![Value::Float(0.6), Value::Float(0.6)])), "one undo step");
    }
}

#[cfg(test)]
mod review_p9a22_ui;

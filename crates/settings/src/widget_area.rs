//! Where the wallpaper widgets lie on a monitor, for the preview of the widgets tab
//! (`ui::widget_editor`): the area each widget takes as a convex polygon in monitor pixels
//! ([`Footprint`]), where two of them overlap ([`overlaps`]) and the monitors the preview can
//! stand for ([`monitors`]).
//!
//! The areas follow the renderers. A status tile is its rectangle where the wallpaper places it
//! ([`tessera_homelab::layout::place`]), laid out with the example figures of its kind, so its
//! size is the size of the example (a real tile can be taller: a host with three disks, a long
//! list of jobs). A lyrics widget is the block its text may take: `max_width`
//! wide and two lines of its font size high, placed like the FX service places the text
//! (vertically centred on the position, horizontally per `align`, moved into the monitor). An
//! audio trace is the band its line sweeps: from the dot to the edge of the monitor in its
//! direction, as wide as the dot jumps (`amplitude` of the monitor height to both sides) plus the
//! dot or the line with its glow, whichever is wider. Every area is cut to the monitor.

use chrono::{DateTime, Utc};
use tessera_config::bar::{BarMonitor, MonitorFacts};
use tessera_config::trace::{TraceSettings, glow_radius};
use tessera_config::widget::{
    DOT_SIZE_RANGE, FONT_SIZE_RANGE, MAX_WIDTH_RANGE, POSITION_RANGE, THICKNESS_RANGE, TextAlign, WallpaperWidget,
    WidgetKind,
};
use tessera_core::snapshot::MonitorSnapshot;
use tessera_homelab::layout::{TileLayout, place};
use tessera_homelab::{TileResult, sample, tile_layout};

/// A point in monitor pixels (`x` right, `y` down).
pub type Point = [f32; 2];

/// The monitor the preview stands for when the window manager does not report one.
pub const STAND_IN: [f32; 2] = [1920.0, 1080.0];

/// The lines a lyrics widget takes at most (`tessera_fx::lyrics::MAX_LINES`).
const LYRICS_LINES: f32 = 2.0;
/// The height of a line of lyrics relative to the font size (about what DirectWrite gives Segoe
/// UI).
const LINE_HEIGHT: f32 = 1.3;
/// The smallest overlap that counts, in square pixels: tiles side by side share an edge without
/// overlapping.
const MIN_OVERLAP: f32 = 1.0;

/// A monitor as the widgets see it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// Width and height in pixels.
    pub size: [f32; 2],
    /// DPI scale (1.0 = 96 DPI), clamped to 0.5–4 like the renderers.
    pub scale: f32,
}

impl Monitor {
    /// A monitor of `size` pixels at `dpi` (0: unknown, 100 %).
    #[must_use]
    pub fn new(size: [f32; 2], dpi: u32) -> Self {
        let scale = if dpi > 0 { (dpi as f32 / 96.0).clamp(0.5, 4.0) } else { 1.0 };
        Self { size, scale }
    }

    /// The monitor as a rectangle, `[x, y, width, height]`.
    #[must_use]
    pub const fn area(&self) -> [f32; 4] {
        [0.0, 0.0, self.size[0], self.size[1]]
    }
}

/// The area a widget takes on a monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Footprint {
    /// The area: a convex polygon inside the monitor (empty when the widget lies outside it).
    pub outline: Vec<Point>,
    /// Where a click takes the widget, `[x, y, width, height]`: the tile, the text block, the
    /// dot of a trace.
    pub grip: [f32; 4],
    /// Where its `position` lies as drawn, after the widget was moved into the monitor: the
    /// anchor of a tile, the point the lyrics align to, the dot of a trace. A drag keeps the
    /// pointer's offset to it.
    pub at: Point,
}

impl Footprint {
    /// Whether the click at `p` takes the widget.
    #[must_use]
    pub fn grips(&self, p: Point) -> bool {
        let [x, y, w, h] = self.grip;
        p[0] >= x && p[0] <= x + w && p[1] >= y && p[1] <= y + h
    }
}

/// The corners of a rectangle `[x, y, width, height]`, clockwise on the screen.
fn corners(r: [f32; 4]) -> Vec<Point> {
    let [x, y, w, h] = r;
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

/// A rectangle cut to the monitor, as a polygon.
fn inside(monitor: &Monitor, r: [f32; 4]) -> Vec<Point> {
    intersection(&corners(r), &corners(monitor.area()))
}

/// The status tile of `w` laid out with the example figures of its kind at the DPI scale
/// `scale`, as the previews show it. The examples of all kinds are equally tall (two rows), so
/// the tallest body the tiles of a wallpaper share is theirs too.
#[must_use]
pub fn example_tile(w: &WallpaperWidget, scale: f32, now: DateTime<Utc>) -> TileLayout {
    let result = sample(w.kind, now).map(|data| TileResult { data: Ok(data), at: now, failing_since: None });
    tile_layout(w, result.as_ref(), scale, now)
}

/// The top left corner of the status tile of `w` of `size` pixels on `monitor`.
#[must_use]
pub fn tile_origin(w: &WallpaperWidget, monitor: &Monitor, size: [f32; 2]) -> Point {
    place(monitor.area(), w.position(), w.anchor.fraction(), size)
}

/// The area of a status tile of `size` pixels.
#[must_use]
pub fn tile_footprint(w: &WallpaperWidget, monitor: &Monitor, size: [f32; 2]) -> Footprint {
    let [x, y] = tile_origin(w, monitor, size);
    let grip = [x, y, size[0], size[1]];
    let [fx, fy] = w.anchor.fraction();
    Footprint { outline: inside(monitor, grip), grip, at: [x + fx * size[0], y + fy * size[1]] }
}

/// The block a lyrics widget's text may take, `[x, y, width, height]`.
#[must_use]
pub fn lyrics_block(w: &WallpaperWidget, monitor: &Monitor) -> [f32; 4] {
    let d = WallpaperWidget::default();
    let clamp = |v: f32, (lo, hi): (f32, f32), fallback: f32| if v.is_finite() { v.clamp(lo, hi) } else { fallback };
    let [mw, mh] = monitor.size;
    let fallback = w.kind.default_position();
    let position = w.position();
    let anchor =
        [clamp(position[0], POSITION_RANGE, fallback[0]) * mw, clamp(position[1], POSITION_RANGE, fallback[1]) * mh];
    let font = clamp(w.font_size, FONT_SIZE_RANGE, d.font_size) * monitor.scale;
    let size = [(clamp(w.max_width, MAX_WIDTH_RANGE, d.max_width) * mw).max(1.0), LYRICS_LINES * LINE_HEIGHT * font];
    let x = match w.align {
        TextAlign::Left => anchor[0],
        TextAlign::Center => anchor[0] - size[0] / 2.0,
        TextAlign::Right => anchor[0] - size[0],
    };
    let y = anchor[1] - size[1] / 2.0;
    // Moved into the monitor as far as it fits, centred when it is larger.
    let into = |v: f32, length: f32, extent: f32| {
        if extent >= length { (length - extent) / 2.0 } else { v.clamp(0.0, length - extent) }
    };
    [into(x, mw, size[0]), into(y, mh, size[1]), size[0], size[1]]
}

/// The area of a lyrics widget: the block its text may take.
#[must_use]
pub fn lyrics_footprint(w: &WallpaperWidget, monitor: &Monitor) -> Footprint {
    let grip = lyrics_block(w, monitor);
    Footprint { outline: inside(monitor, grip), grip, at: lyrics_anchor(w, grip) }
}

/// The point the lines of a lyrics widget align to in its `block` (see [`lyrics_block`]): the
/// left end, the centre or the right end per `align`, in the vertical middle.
#[must_use]
pub fn lyrics_anchor(w: &WallpaperWidget, block: [f32; 4]) -> Point {
    let [x, y, width, height] = block;
    let ax = match w.align {
        TextAlign::Left => x,
        TextAlign::Center => x + width / 2.0,
        TextAlign::Right => x + width,
    };
    [ax, y + height / 2.0]
}

/// The dot of an audio trace in pixels and its radius (at least half the line).
#[must_use]
pub fn trace_dot(w: &WallpaperWidget, monitor: &Monitor) -> (Point, f32) {
    let s = TraceSettings::from_widget(w);
    let [mw, mh] = monitor.size;
    let dot = w.dot_size.clamp(DOT_SIZE_RANGE.0, DOT_SIZE_RANGE.1).max(0.0) * monitor.scale / 2.0;
    ([s.position[0] * mw, s.position[1] * mh], dot.max(trace_line(w, monitor)))
}

/// Half the width of the line of an audio trace in pixels.
fn trace_line(w: &WallpaperWidget, monitor: &Monitor) -> f32 {
    w.thickness.clamp(THICKNESS_RANGE.0, THICKNESS_RANGE.1) * monitor.scale / 2.0
}

/// The area of an audio trace: the band its line sweeps from the dot to the edge.
#[must_use]
pub fn trace_footprint(w: &WallpaperWidget, monitor: &Monitor) -> Footprint {
    let s = TraceSettings::from_widget(w);
    let (p, radius) = trace_dot(w, monitor);
    let [mw, mh] = monitor.size;
    let d = s.direction;
    let n = [-d[1], d[0]];
    // The glow reaches beyond the line like in the renderer.
    let thickness = w.thickness.clamp(THICKNESS_RANGE.0, THICKNESS_RANGE.1);
    let glow = trace_line(w, monitor) + glow_radius(thickness, w.glow, monitor.scale);
    let half = s.amplitude * mh + radius.max(glow);
    // Far enough to leave the monitor from any dot.
    let length = 2.0 * (mw + mh);
    let start = [p[0] - d[0] * radius, p[1] - d[1] * radius];
    let end = [p[0] + d[0] * length, p[1] + d[1] * length];
    let band = vec![
        [start[0] - n[0] * half, start[1] - n[1] * half],
        [end[0] - n[0] * half, end[1] - n[1] * half],
        [end[0] + n[0] * half, end[1] + n[1] * half],
        [start[0] + n[0] * half, start[1] + n[1] * half],
    ];
    let grip = [p[0] - radius, p[1] - radius, 2.0 * radius, 2.0 * radius];
    Footprint { outline: intersection(&band, &corners(monitor.area())), grip, at: p }
}

/// The area of a widget on a monitor; a status tile is laid out with its example figures.
#[must_use]
pub fn footprint(w: &WallpaperWidget, monitor: &Monitor, now: DateTime<Utc>) -> Footprint {
    match w.kind {
        WidgetKind::AudioTrace => trace_footprint(w, monitor),
        WidgetKind::Lyrics => lyrics_footprint(w, monitor),
        WidgetKind::Kubernetes
        | WidgetKind::Glances
        | WidgetKind::CrontabUi
        | WidgetKind::BackupUi
        | WidgetKind::Gatus
        | WidgetKind::ArgoCd
        | WidgetKind::Komodo => tile_footprint(w, monitor, example_tile(w, monitor.scale, now).size),
    }
}

/// Twice the signed area of a polygon (positive for one orientation, negative for the other).
fn double_area(poly: &[Point]) -> f32 {
    (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// The area of a polygon in square pixels.
#[must_use]
pub fn area(poly: &[Point]) -> f32 {
    double_area(poly).abs() / 2.0
}

/// Which side of the line from `a` to `b` the point `p` lies on (the sign) and how far.
fn side(a: Point, b: Point, p: Point) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// The part two convex polygons have in common (empty when they do not overlap), cut out of
/// `subject` edge by edge of `clip` (Sutherland–Hodgman).
#[must_use]
pub fn intersection(subject: &[Point], clip: &[Point]) -> Vec<Point> {
    if subject.len() < 3 || clip.len() < 3 {
        return Vec::new();
    }
    let orientation = double_area(clip).signum();
    let mut out = subject.to_vec();
    for i in 0..clip.len() {
        let (a, b) = (clip[i], clip[(i + 1) % clip.len()]);
        let input = std::mem::take(&mut out);
        let within = |p: Point| orientation * side(a, b, p) >= 0.0;
        for j in 0..input.len() {
            let (prev, cur) = (input[(j + input.len() - 1) % input.len()], input[j]);
            let cross = || {
                let (s, t) = (side(a, b, prev), side(a, b, cur));
                let k = s / (s - t);
                [prev[0] + (cur[0] - prev[0]) * k, prev[1] + (cur[1] - prev[1]) * k]
            };
            match (within(prev), within(cur)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cross()),
                (false, true) => {
                    out.push(cross());
                    out.push(cur);
                }
                (false, false) => {}
            }
        }
        if out.len() < 3 {
            return Vec::new();
        }
    }
    out
}

/// Two widgets that overlap and the part they share.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlap {
    /// The positions of the two widgets in the list, the first one smaller.
    pub pair: (usize, usize),
    /// The part both take.
    pub region: Vec<Point>,
}

/// Every pair of the areas (with the widgets' positions in the list) that overlaps by more than a
/// pixel.
#[must_use]
pub fn overlaps(areas: &[(usize, &Footprint)]) -> Vec<Overlap> {
    let mut out = Vec::new();
    for (i, (a, fa)) in areas.iter().enumerate() {
        for (b, fb) in &areas[i + 1..] {
            let region = intersection(&fa.outline, &fb.outline);
            if area(&region) > MIN_OVERLAP {
                out.push(Overlap { pair: ((*a).min(*b), (*a).max(*b)), region });
            }
        }
    }
    out
}

/// A monitor the preview can stand for.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewMonitor {
    /// The window manager's monitor index.
    pub index: usize,
    /// Its size and scale.
    pub monitor: Monitor,
    /// The primary monitor.
    pub primary: bool,
    /// The model name.
    pub model: String,
    /// The name given in a `[[monitors]]` entry.
    pub alias: Option<String>,
    /// The device id.
    pub id: String,
    /// Made up: the window manager reports no monitors.
    pub stand_in: bool,
}

impl PreviewMonitor {
    /// Whether the monitor shows `w` (enabled or not). On a stand-in, monitor names cannot be
    /// checked: a widget for a named monitor counts as shown.
    #[must_use]
    pub fn shows(&self, w: &WallpaperWidget) -> bool {
        if self.stand_in {
            return w.monitors.is_empty()
                || w.monitors.iter().any(|m| match m {
                    BarMonitor::Index(i) => *i == self.index,
                    BarMonitor::Primary => self.primary,
                    BarMonitor::Name(_) => true,
                });
        }
        let facts = MonitorFacts {
            index: self.index,
            primary: self.primary,
            model: &self.model,
            alias: self.alias.as_deref(),
            id: &self.id,
        };
        w.shown_on(&facts)
    }

    /// The monitor for a choice: "1: DELL U2720Q (2560 × 1440)", or "1: stand-in (1920 × 1080)".
    #[must_use]
    pub fn label(&self) -> String {
        let [w, h] = self.monitor.size;
        if self.stand_in {
            return format!("{}: stand-in ({w:.0} × {h:.0})", self.index);
        }
        let name = self.alias.as_deref().filter(|a| !a.trim().is_empty()).unwrap_or(&self.model);
        format!("{}: {name} ({w:.0} × {h:.0})", self.index)
    }
}

/// The monitors the preview can stand for: those the window manager reports (the primary one
/// at 0, 0 like the FX service sees it), or else stand-ins of [`STAND_IN`] pixels at 100 %: one
/// for monitor 0 and one for every other monitor index a widget names.
#[must_use]
pub fn monitors(snapshot: &[MonitorSnapshot], widgets: &[WallpaperWidget]) -> Vec<PreviewMonitor> {
    let known: Vec<PreviewMonitor> = snapshot
        .iter()
        .filter(|m| m.rect.width > 0 && m.rect.height > 0)
        .map(|m| PreviewMonitor {
            index: m.index,
            monitor: Monitor::new([m.rect.width as f32, m.rect.height as f32], m.dpi),
            primary: m.rect.x == 0 && m.rect.y == 0,
            model: m.name.clone(),
            alias: m.alias.clone(),
            id: m.id.clone(),
            stand_in: false,
        })
        .collect();
    if !known.is_empty() {
        return known;
    }
    let mut indices: Vec<usize> = std::iter::once(0)
        .chain(widgets.iter().flat_map(|w| {
            w.monitors.iter().filter_map(|m| match m {
                BarMonitor::Index(i) => Some(*i),
                _ => None,
            })
        }))
        .collect();
    indices.sort_unstable();
    indices.dedup();
    indices
        .into_iter()
        .map(|index| PreviewMonitor {
            index,
            monitor: Monitor::new(STAND_IN, 0),
            primary: index == 0,
            model: String::new(),
            alias: None,
            id: String::new(),
            stand_in: true,
        })
        .collect()
}

/// The other widgets each widget overlaps, with the monitor where: for every monitor the
/// enabled widgets it shows (`overlaps[i]` lists `(other, monitor index)` of widget `i`).
#[must_use]
pub fn overlaps_by_widget(
    widgets: &[WallpaperWidget],
    monitors: &[PreviewMonitor],
    now: DateTime<Utc>,
) -> Vec<Vec<(usize, usize)>> {
    let mut out = vec![Vec::new(); widgets.len()];
    for m in monitors {
        let areas: Vec<(usize, Footprint)> = widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| w.enabled && m.shows(w))
            .map(|(i, w)| (i, footprint(w, &m.monitor, now)))
            .collect();
        let refs: Vec<(usize, &Footprint)> = areas.iter().map(|(i, f)| (*i, f)).collect();
        for o in overlaps(&refs) {
            let (a, b) = o.pair;
            out[a].push((b, m.index));
            out[b].push((a, m.index));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tessera_config::widget::{TileAnchor, TraceDirection};

    use super::*;

    const FULL_HD: Monitor = Monitor { size: [1920.0, 1080.0], scale: 1.0 };

    fn tile(kind: WidgetKind, position: [f32; 2]) -> WallpaperWidget {
        WallpaperWidget { kind, position: Some(position), ..WallpaperWidget::default() }
    }

    fn rect_area(f: &Footprint) -> f32 {
        area(&f.outline)
    }

    #[test]
    fn intersections_of_convex_polygons() {
        let a = corners([0.0, 0.0, 10.0, 10.0]);
        let b = corners([5.0, 5.0, 10.0, 10.0]);
        assert!((area(&intersection(&a, &b)) - 25.0).abs() < 1e-3);
        // The orientation of either polygon does not matter.
        let reversed: Vec<Point> = b.iter().rev().copied().collect();
        assert!((area(&intersection(&a, &reversed)) - 25.0).abs() < 1e-3);
        // Side by side: they share an edge, nothing else.
        let c = corners([10.0, 0.0, 10.0, 10.0]);
        assert!(area(&intersection(&a, &c)) < 1e-3);
        assert!(intersection(&a, &corners([20.0, 20.0, 5.0, 5.0])).is_empty());
        let diamond = vec![[5.0, -5.0], [15.0, 5.0], [5.0, 15.0], [-5.0, 5.0]];
        assert!((area(&intersection(&diamond, &a)) - 100.0).abs() < 1e-3, "the square lies inside");
        assert!(intersection(&a, &[[0.0, 0.0], [1.0, 1.0]]).is_empty());
    }

    /// A tile is its rectangle where the wallpaper places it: inside the monitor, at its anchor.
    #[test]
    fn tiles_are_their_rectangle() {
        let now = Utc::now();
        let w = tile(WidgetKind::Gatus, [0.5, 0.5]);
        let size = example_tile(&w, 1.0, now).size;
        let f = footprint(&w, &FULL_HD, now);
        assert_eq!(f.grip, [960.0, 540.0, size[0], size[1]], "top left at the position");
        assert!((rect_area(&f) - size[0] * size[1]).abs() < 1.0);
        let centred = WallpaperWidget { anchor: TileAnchor::Center, ..w.clone() };
        let f = footprint(&centred, &FULL_HD, now);
        assert!((f.grip[0] + size[0] / 2.0 - 960.0).abs() <= 0.5, "{f:?}");
        assert!((f.at[0] - 960.0).abs() <= 0.5 && (f.at[1] - 540.0).abs() <= 0.5, "the anchor: {f:?}");
        // At the right edge it stays inside the monitor; its anchor is where it is drawn.
        let edge = tile(WidgetKind::Gatus, [1.0, 1.0]);
        let f = footprint(&edge, &FULL_HD, now);
        assert_eq!([f.grip[0] + f.grip[2], f.grip[1] + f.grip[3]], [1920.0, 1080.0]);
        assert_eq!(f.at, [f.grip[0], f.grip[1]], "the top left corner, moved in");
        // Twice the scale, twice the size.
        let big = footprint(&w, &Monitor { scale: 2.0, ..FULL_HD }, now);
        assert!(big.grip[2] > 1.9 * size[0], "{big:?}");
    }

    /// Lyrics take their width and two lines, centred on the position per alignment.
    #[test]
    fn lyrics_take_two_lines_of_their_width() {
        let w = WallpaperWidget { kind: WidgetKind::Lyrics, ..WallpaperWidget::default() };
        let [x, y, width, height] = lyrics_block(&w, &FULL_HD);
        assert!((width - 0.6 * 1920.0).abs() < 1e-3);
        assert!((height - 2.0 * LINE_HEIGHT * 32.0).abs() < 1e-3);
        assert!((x + width / 2.0 - 960.0).abs() < 1e-3, "centred on x");
        assert!((y + height / 2.0 - 0.82 * 1080.0).abs() < 1e-3, "centred on y");
        let left = WallpaperWidget { align: TextAlign::Left, position: Some([0.1, 0.5]), ..w.clone() };
        assert!((lyrics_block(&left, &FULL_HD)[0] - 192.0).abs() < 1e-3);
        let right = WallpaperWidget { align: TextAlign::Right, position: Some([0.1, 0.5]), ..w };
        assert!(lyrics_block(&right, &FULL_HD)[0].abs() < 1e-3, "moved into the monitor");
        // The lines align to the right end of the moved block, not to the position.
        let f = lyrics_footprint(&right, &FULL_HD);
        assert!((f.at[0] - f.grip[2]).abs() < 1e-3 && (f.at[1] - 540.0).abs() < 1e-3, "{f:?}");
    }

    /// A trace is the band from the dot to the edge in its direction, as high as it jumps plus
    /// the line with its glow (or the dot, when that is larger).
    #[test]
    fn traces_sweep_a_band_to_the_edge() {
        let w =
            WallpaperWidget { kind: WidgetKind::AudioTrace, position: Some([0.5, 0.5]), ..WallpaperWidget::default() };
        let left = WallpaperWidget { direction: TraceDirection::Left, ..w.clone() };
        let f = footprint(&left, &FULL_HD, Utc::now());
        let xs: Vec<f32> = f.outline.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = f.outline.iter().map(|p| p[1]).collect();
        let (min_x, max_x) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
        let (min_y, max_y) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
        let (_, radius) = trace_dot(&left, &FULL_HD);
        assert!(min_x.abs() < 1e-3 && (max_x - (960.0 + radius)).abs() < 1e-3, "{min_x} {max_x}");
        let glow = w.thickness / 2.0 + glow_radius(w.thickness, w.glow, 1.0);
        assert!(glow > radius, "the default glow reaches beyond the dot: {glow} {radius}");
        let half = w.amplitude * 1080.0 + glow;
        assert!((min_y - (540.0 - half)).abs() < 1e-2 && (max_y - (540.0 + half)).abs() < 1e-2, "{min_y} {max_y}");
        assert!(f.grips([960.0, 540.0]) && !f.grips([100.0, 540.0]), "only the dot takes a click");
        assert_eq!(f.at, [960.0, 540.0], "a drag holds on to the dot");
        // Without glow the dot sets the width.
        let plain = WallpaperWidget { glow: 0.0, ..left.clone() };
        let ys: Vec<f32> = footprint(&plain, &FULL_HD, Utc::now()).outline.iter().map(|p| p[1]).collect();
        let min_y = ys.iter().copied().fold(f32::MAX, f32::min);
        assert!((min_y - (540.0 - w.amplitude * 1080.0 - radius)).abs() < 1e-2, "{min_y}");
        // A diagonal band stays a convex polygon inside the monitor.
        let diagonal = WallpaperWidget { direction: TraceDirection::Degrees(45.0), ..w };
        let f = footprint(&diagonal, &FULL_HD, Utc::now());
        assert!(f.outline.iter().all(|p| p[0] >= -1e-3 && p[0] <= 1920.001 && p[1] >= -1e-3 && p[1] <= 1080.001));
        assert!(area(&f.outline) > 0.0);
    }

    /// Two tiles at the same place overlap, side by side they do not; a trace through a tile
    /// overlaps it. Every pair is named once, with the smaller index first.
    #[test]
    fn overlapping_widgets_are_found() {
        let now = Utc::now();
        let a = tile(WidgetKind::Gatus, [0.1, 0.1]);
        let size = example_tile(&a, 1.0, now).size;
        let b = tile(WidgetKind::ArgoCd, [0.1 + 0.5 * size[0] / 1920.0, 0.1]);
        let c = tile(WidgetKind::Komodo, [0.1 + 2.0 * size[0] / 1920.0, 0.1]);
        let (fa, fb, fc) = (footprint(&a, &FULL_HD, now), footprint(&b, &FULL_HD, now), footprint(&c, &FULL_HD, now));
        let found = overlaps(&[(4, &fb), (2, &fa), (7, &fc)]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].pair, (2, 4));
        assert!(area(&found[0].region) > 0.25 * size[0] * size[1]);

        let trace = WallpaperWidget {
            kind: WidgetKind::AudioTrace,
            position: Some([0.9, 0.1 + 0.5 * size[1] / 1080.0]),
            direction: TraceDirection::Left,
            ..WallpaperWidget::default()
        };
        let ft = footprint(&trace, &FULL_HD, now);
        let found = overlaps(&[(0, &fa), (1, &ft)]);
        assert_eq!(found.iter().map(|o| o.pair).collect::<Vec<_>>(), [(0, 1)]);
    }

    fn snapshot_monitor(index: usize, x: i32, width: i32, dpi: u32) -> MonitorSnapshot {
        MonitorSnapshot {
            index,
            id: format!("M{index}"),
            name: format!("Model {index}"),
            alias: None,
            rect: tessera_core::Rect::new(x, 0, width, 1080),
            work_area: tessera_core::Rect::new(x, 0, width, 1080),
            dpi,
            focused_workspace: 0,
            workspaces: Vec::new(),
        }
    }

    /// The monitors come from the window manager; without it one stand-in, for the monitor the
    /// widget names. Overlaps are found per monitor, only for widgets shown there.
    #[test]
    fn monitors_and_overlaps_per_monitor() {
        let now = Utc::now();
        let snapshot = [snapshot_monitor(0, 0, 1920, 96), snapshot_monitor(1, 1920, 2560, 120)];
        let known = monitors(&snapshot, &[]);
        assert_eq!(known.len(), 2);
        assert!(known[0].primary && !known[1].primary);
        assert_eq!(known[1].monitor, Monitor { size: [2560.0, 1080.0], scale: 1.25 });
        assert_eq!(known[1].label(), "1: Model 1 (2560 × 1080)");

        let on =
            |m: usize| WallpaperWidget { monitors: vec![BarMonitor::Index(m)], ..tile(WidgetKind::Gatus, [0.2, 0.2]) };
        let everywhere = tile(WidgetKind::ArgoCd, [0.2, 0.2]);
        let off = WallpaperWidget { enabled: false, ..tile(WidgetKind::Komodo, [0.2, 0.2]) };
        let widgets = [on(1), everywhere.clone(), off, on(0)];
        let found = overlaps_by_widget(&widgets, &known, now);
        assert_eq!(found[0], [(1, 1)]);
        assert_eq!(found[1], [(3, 0), (0, 1)]);
        assert!(found[2].is_empty(), "a widget that is off overlaps nothing");
        assert_eq!(found[3], [(1, 0)]);

        let stand_ins = monitors(&[], &widgets);
        assert_eq!(stand_ins.iter().map(|m| m.index).collect::<Vec<_>>(), [0, 1], "0 and the indices named");
        assert!(stand_ins.iter().all(|m| m.stand_in && m.monitor == Monitor { size: STAND_IN, scale: 1.0 }));
        assert!(stand_ins[0].primary && !stand_ins[1].primary);
        assert!(stand_ins[1].shows(&on(1)) && !stand_ins[1].shows(&on(0)));
        let named = WallpaperWidget { monitors: vec![BarMonitor::Name("tv".into())], ..everywhere.clone() };
        assert!(stand_ins[1].shows(&named) && stand_ins[1].shows(&everywhere));
        assert_eq!(stand_ins[1].label(), "1: stand-in (1920 × 1080)");
        assert_eq!(monitors(&[], &[]).len(), 1);
        // Without the window manager the overlaps are those on the stand-ins.
        let found = overlaps_by_widget(&widgets, &stand_ins, now);
        assert_eq!(found[0], [(1, 1)]);
    }
}

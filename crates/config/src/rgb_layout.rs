//! Where the LEDs of an RGB device sit. Shared by the device layer (`tessera-rgb`) and the
//! device layout editor of the settings app, so that both place every LED exactly alike.
//!
//! A device occupies a rectangle and its LEDs are distributed inside it according to its
//! [`LedLayout`]. The rectangle is given in one of two spaces:
//!
//! * **Canvas coordinates** (`x`, `y`, `width`, `height` of `[[rgb.devices]]`): fractions of the
//!   RGB canvas, `0..=1` from its top-left corner. The canvas is the picture of
//!   `rgb.sample_monitor` (wallpaper and screen sources) or the 2:1 effect canvas. This is the
//!   original model; configurations that use it keep working unchanged.
//! * **Desktop coordinates** (`position`, `size`): pixels of the virtual desktop, the space of
//!   the monitors ([`crate::desktop_space`]). Devices can lie anywhere, also beside or below the
//!   monitors.
//!
//! Positions are LED *centres*: `n` LEDs on a line of length `l` sit at `(i + 0.5) / n * l`.
//! `reverse` inverts the order, `flip_x`/`flip_y` mirror the positions inside the rectangle and
//! `rotation` turns them clockwise around its centre, in this order. In canvas coordinates the
//! rotation happens in physical units of the canvas (its aspect ratio), and a `circle` moves its
//! first LED instead; in desktop coordinates (square pixels) the whole device turns.
//!
//! As soon as one device uses desktop coordinates, the RGB canvas is described by a
//! [`CanvasFrame`]: the desktop rectangle it shows, the rectangle canvas coordinates refer to,
//! and where it shows a picture at all. [`sample_positions`] maps every LED onto the canvas
//! through it. Positions are computed only when the layout, the LED count or the frame
//! changes, never per frame.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::desktop_space::{DesktopRect, nearest_point};
use crate::fx::{Corner, LedLayout, RazerDevice, RgbBackend, RgbDevice};

/// Canvas aspect ratio (width / height) assumed until the caller sets the real one. Only some
/// layouts depend on it: a `ring` spreads its LEDs evenly along the *physical* perimeter, so a
/// 16:9 monitor gets more LEDs on its top edge than on its sides.
pub const DEFAULT_ASPECT: f32 = 16.0 / 9.0;

/// Matrix cell without an LED (OpenRGB uses `0xFFFFFFFF`).
pub const NO_LED: u32 = u32::MAX;

/// Size `[width, height]` in desktop pixels of a device with `position` but without a usable
/// `size` (the validation reports the missing size).
pub const DEFAULT_DESKTOP_SIZE: [f32; 2] = [480.0, 120.0];

/// Clamps to `0..=1`; NaN becomes 0.
fn unit(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

fn finite_or(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

/// The rectangle of a device: on the normalized canvas, or in desktop pixels (see
/// [`Placement::desktop`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// A canvas rectangle, replacing non-finite values by the configuration defaults and
    /// negative sizes by zero.
    #[must_use]
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x: finite_or(x, 0.0),
            y: finite_or(y, 0.0),
            w: finite_or(w, 1.0).max(0.0),
            h: finite_or(h, 0.1).max(0.0),
        }
    }

    /// A desktop rectangle, replacing a non-finite corner by 0 and an unusable size by
    /// [`DEFAULT_DESKTOP_SIZE`].
    #[must_use]
    pub fn desktop(position: [f32; 2], size: Option<[f32; 2]>) -> Self {
        let [w, h] = size.unwrap_or(DEFAULT_DESKTOP_SIZE);
        let side = |v: f32, default: f32| if v.is_finite() && v >= 0.0 { v } else { default };
        Self {
            x: finite_or(position[0], 0.0),
            y: finite_or(position[1], 0.0),
            w: side(w, DEFAULT_DESKTOP_SIZE[0]),
            h: side(h, DEFAULT_DESKTOP_SIZE[1]),
        }
    }

    /// The centre.
    #[must_use]
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }
}

/// Where and how a device is placed.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// The device rectangle.
    pub rect: Rect,
    /// `rect` is in desktop pixels (`position`/`size`), not in canvas coordinates.
    pub desktop: bool,
    /// How the LEDs are laid out inside the rectangle.
    pub layout: LedLayout,
    /// Invert the LED order.
    pub reverse: bool,
    /// Mirror left to right inside the rectangle.
    pub flip_x: bool,
    /// Mirror top to bottom inside the rectangle.
    pub flip_y: bool,
    /// Clockwise rotation in degrees.
    pub rotation: f32,
    /// `layout = "custom"`: LED positions relative to the rectangle.
    pub leds: Arc<[[f32; 2]]>,
    /// `layout = "matrix"`: LEDs per row (0 = about square).
    pub columns: u32,
    /// `layout = "ring"`: the corner the first LED sits at.
    pub start_corner: Corner,
}

impl Placement {
    /// A placement on the canvas without rotation, mirroring or custom positions.
    #[must_use]
    pub fn new(rect: Rect, layout: LedLayout, reverse: bool) -> Self {
        Self {
            rect,
            desktop: false,
            layout,
            reverse,
            flip_x: false,
            flip_y: false,
            rotation: 0.0,
            leds: Arc::new([]),
            columns: 0,
            start_corner: Corner::TopLeft,
        }
    }

    /// The placement of a configured device (non-finite values are replaced by defaults).
    #[must_use]
    pub fn from_device(d: &RgbDevice) -> Self {
        let rotation = if d.rotation.is_finite() { d.rotation % 360.0 } else { 0.0 };
        let (rect, desktop) = match d.position {
            Some(position) => (Rect::desktop(position, d.size), true),
            None => (Rect::new(d.x, d.y, d.width, d.height), false),
        };
        Self {
            rect,
            desktop,
            layout: d.layout,
            reverse: d.reverse,
            flip_x: d.flip_x,
            flip_y: d.flip_y,
            rotation,
            leds: d.leds.iter().map(|&[x, y]| [finite_or(x, 0.5), finite_or(y, 0.5)]).collect(),
            columns: d.columns.unwrap_or(0),
            start_corner: d.start_corner,
        }
    }

    /// The device rectangle in desktop pixels, before the rotation: its own for a desktop
    /// placement, otherwise its canvas rectangle mapped onto `legacy` (the desktop rectangle
    /// canvas coordinates cover).
    #[must_use]
    pub fn desktop_rect(&self, legacy: &DesktopRect) -> DesktopRect {
        let r = self.rect;
        if self.desktop {
            return DesktopRect::new(r.x, r.y, r.w, r.h);
        }
        let [x, y] = legacy.from_unit([r.x, r.y]);
        DesktopRect::new(x, y, r.w * legacy.width, r.h * legacy.height)
    }
}

/// A rectangular LED map (OpenRGB matrix zone, Razer grid).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "MatrixData", into = "MatrixData")]
pub struct Matrix {
    width: usize,
    height: usize,
    /// Row-major cells holding zone-relative LED indices or [`NO_LED`].
    map: Vec<u32>,
}

/// The serialized form of a [`Matrix`] (checked when it is read).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct MatrixData {
    width: usize,
    height: usize,
    map: Vec<u32>,
}

impl TryFrom<MatrixData> for Matrix {
    type Error = String;

    fn try_from(d: MatrixData) -> Result<Self, String> {
        Self::new(d.width, d.height, d.map).ok_or_else(|| "matrix size does not match its map".to_owned())
    }
}

impl From<Matrix> for MatrixData {
    fn from(m: Matrix) -> Self {
        Self { width: m.width, height: m.height, map: m.map }
    }
}

impl Matrix {
    /// Returns `None` for empty or inconsistent maps.
    #[must_use]
    pub fn new(width: usize, height: usize, map: Vec<u32>) -> Option<Self> {
        (width > 0 && height > 0 && width.checked_mul(height) == Some(map.len())).then_some(Self { width, height, map })
    }

    /// A full grid whose LEDs are numbered row by row.
    #[must_use]
    pub fn grid(rows: usize, cols: usize) -> Option<Self> {
        let cells = u32::try_from(rows.checked_mul(cols)?).ok()?;
        Self::new(cols, rows, (0..cells).collect())
    }
}

/// One zone of a device, in LED order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneGeometry {
    /// Number of LEDs of the zone.
    pub leds: usize,
    /// Where they sit, if the zone is a matrix.
    pub matrix: Option<Matrix>,
}

/// The geometry a device reports for itself, used by [`LedLayout::Auto`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AutoGeometry {
    /// No geometry: the LEDs form a horizontal line.
    #[default]
    Line,
    /// The zones of the device in LED order. If at least one has a matrix, every non-empty zone
    /// gets its own horizontal band (top to bottom, matrix zones as tall as their row count,
    /// other zones one row) and matrix LEDs sit at their cell centres. Otherwise this is a line.
    Zones(Vec<ZoneGeometry>),
    /// Free positions in LED order (Nanoleaf panel centres, the keys of a keyboard, the LEDs of
    /// a mouse), normalized to their bounding box (`0..=1` in both axes; `aspect` = width /
    /// height of the box in physical units). They are fitted into the device rectangle without
    /// distortion, centred.
    Points {
        /// Normalized positions.
        points: Vec<[f32; 2]>,
        /// Width / height of the bounding box (1 for a single point; infinite for a horizontal
        /// line, written as `null`).
        #[serde(with = "aspect_serde")]
        aspect: f32,
    },
}

/// JSON has no infinity: an infinite aspect ratio (a horizontal line of points) is `null`.
mod aspect_serde {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
        if v.is_finite() { s.serialize_some(v) } else { s.serialize_none() }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
        Ok(Option::<f32>::deserialize(d)?.unwrap_or(f32::INFINITY))
    }
}

impl AutoGeometry {
    /// Normalizes raw positions (any unit, y down) into [`Self::Points`].
    #[must_use]
    pub fn points(raw: &[[f32; 2]]) -> Self {
        let finite: Vec<[f32; 2]> = raw.iter().map(|&[x, y]| [finite_or(x, 0.0), finite_or(y, 0.0)]).collect();
        let (mut min, mut max) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for p in &finite {
            for a in 0..2 {
                min[a] = min[a].min(p[a]);
                max[a] = max[a].max(p[a]);
            }
        }
        let size = [max[0] - min[0], max[1] - min[1]];
        let norm = |v: f32, a: usize| if size[a] > 0.0 { (v - min[a]) / size[a] } else { 0.5 };
        let aspect = match (size[0] > 0.0, size[1] > 0.0) {
            (true, true) => size[0] / size[1],
            (true, false) => f32::INFINITY,
            (false, true) => 0.0,
            (false, false) => 1.0,
        };
        Self::Points { points: finite.iter().map(|p| [norm(p[0], 0), norm(p[1], 1)]).collect(), aspect }
    }

    /// A single full grid (`rows × cols`, row-major).
    #[must_use]
    pub fn grid(rows: usize, cols: usize) -> Self {
        Self::Zones(vec![ZoneGeometry { leds: rows * cols, matrix: Matrix::grid(rows, cols) }])
    }

    fn has_matrix(&self) -> bool {
        matches!(self, Self::Zones(z) if z.iter().any(|z| z.leds > 0 && z.matrix.is_some()))
    }
}

/// How the RGB canvas lies on the desktop, once a device is placed in desktop coordinates.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CanvasFrame {
    /// The desktop rectangle the canvas shows (`[0, 0]` of the canvas is its top-left corner).
    pub area: DesktopRect,
    /// The desktop rectangle that canvas coordinates (`x`, `y`, `width`, `height` of devices
    /// without `position`) cover: the sampled monitor.
    pub legacy: DesktopRect,
    /// Where the canvas shows a picture (the monitors, for the wallpaper and screen sources):
    /// an LED outside all of them samples the nearest point of the nearest one. Empty: the
    /// whole canvas is a picture (effects), and LEDs outside `area` sample its nearest edge.
    pub visible: Vec<DesktopRect>,
}

impl CanvasFrame {
    /// The canvas position (`0..=1`) the device layer samples for an LED at desktop position
    /// `p`.
    #[must_use]
    pub fn sample_point(&self, p: [f32; 2]) -> [f32; 2] {
        let p = nearest_point(&self.visible, p);
        let u = self.area.to_unit(p);
        [unit(u[0]), unit(u[1])]
    }
}

/// The canvas position (`0..=1`, clamped, so LEDs outside sample the canvas edge) of each of
/// `count` LEDs of a device placed in canvas coordinates; `aspect` is the canvas aspect ratio.
/// A device placed in desktop coordinates has no place on a canvas without a [`CanvasFrame`]:
/// its LEDs sample the centre (see [`sample_positions`]).
#[must_use]
pub fn positions(placement: &Placement, count: usize, auto: &AutoGeometry, aspect: f32) -> Vec<[f32; 2]> {
    if placement.desktop {
        return vec![[0.5, 0.5]; count];
    }
    let mut out = layout_points(placement, count, auto, aspect);
    for p in &mut out {
        *p = [unit(p[0]), unit(p[1])];
    }
    out
}

/// The desktop position (pixels) of each of `count` LEDs: a desktop placement directly, a
/// canvas placement through `legacy` (the desktop rectangle canvas coordinates cover, whose
/// aspect ratio is the canvas aspect ratio then). Not clamped to anything.
#[must_use]
pub fn desktop_positions(
    placement: &Placement,
    count: usize,
    auto: &AutoGeometry,
    legacy: &DesktopRect,
) -> Vec<[f32; 2]> {
    if placement.desktop {
        return layout_points(placement, count, auto, 1.0);
    }
    layout_points(placement, count, auto, legacy.aspect()).into_iter().map(|p| legacy.from_unit(p)).collect()
}

/// The canvas positions the device layer samples for `count` LEDs: [`positions`] while no
/// frame is set (every device uses canvas coordinates), otherwise the
/// [`desktop_positions`] mapped onto the canvas by `frame`.
#[must_use]
pub fn sample_positions(
    placement: &Placement,
    count: usize,
    auto: &AutoGeometry,
    aspect: f32,
    frame: Option<&CanvasFrame>,
) -> Vec<[f32; 2]> {
    match frame {
        None => positions(placement, count, auto, aspect),
        Some(frame) => desktop_positions(placement, count, auto, &frame.legacy)
            .into_iter()
            .map(|p| frame.sample_point(p))
            .collect(),
    }
}

/// The LED positions in the space of the rectangle (canvas units or desktop pixels), not
/// clamped. `aspect` is the width / height of one unit of that space (1 for pixels).
fn layout_points(placement: &Placement, count: usize, auto: &AutoGeometry, aspect: f32) -> Vec<[f32; 2]> {
    let r = placement.rect;
    let aspect = if placement.desktop { 1.0 } else { sane_aspect(aspect) };
    // In desktop pixels the whole device turns (below); on the canvas a circle's rotation moves
    // its first LED along the ellipse instead.
    let circle_start = if placement.desktop { 0.0 } else { placement.rotation };
    let mut out = match placement.layout {
        LedLayout::Horizontal => horizontal(r, count),
        LedLayout::Vertical => vertical(r, count),
        LedLayout::Ring => ring(r, count, aspect, placement.start_corner),
        LedLayout::Circle => circle(r, count, circle_start),
        LedLayout::Custom => custom(r, count, &placement.leds),
        LedLayout::Matrix => matrix(r, count, placement.columns),
        LedLayout::Point => vec![r.center(); count],
        LedLayout::Auto => match auto {
            AutoGeometry::Zones(zones) if auto.has_matrix() => banded(r, count, zones),
            AutoGeometry::Points { points, aspect: box_aspect } => fitted(r, count, points, *box_aspect, aspect),
            _ => horizontal(r, count),
        },
    };
    if placement.reverse {
        out.reverse();
    }
    if placement.flip_x || placement.flip_y {
        let [cx, cy] = r.center();
        for p in &mut out {
            if placement.flip_x {
                p[0] = 2.0 * cx - p[0];
            }
            if placement.flip_y {
                p[1] = 2.0 * cy - p[1];
            }
        }
    }
    if placement.rotation != 0.0 && (placement.desktop || placement.layout != LedLayout::Circle) {
        rotate(&mut out, r.center(), placement.rotation, aspect);
    }
    out
}

fn sane_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.0 { aspect.clamp(0.1, 10.0) } else { DEFAULT_ASPECT }
}

/// Rotates positions clockwise by `degrees` around `center`, in physical units (one unit of x
/// is `aspect` times as long as one unit of y).
///
/// This is, operation for operation, the rotation of the device layer before desktop
/// placement existed, so that devices with canvas coordinates keep exactly (bit for bit) the
/// positions they had.
fn rotate(points: &mut [[f32; 2]], center: [f32; 2], degrees: f32, aspect: f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    for p in points {
        let dx = (p[0] - center[0]) * aspect;
        let dy = p[1] - center[1];
        let (rx, ry) = (dx * cos - dy * sin, dx * sin + dy * cos);
        *p = [center[0] + rx / aspect, center[1] + ry];
    }
}

/// On the ellipse inscribed in the rectangle, clockwise; LED 0 at the top (12 o'clock), moved
/// clockwise by `degrees`.
fn circle(r: Rect, n: usize, degrees: f32) -> Vec<[f32; 2]> {
    let [cx, cy] = r.center();
    (0..n)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / n as f32 + degrees.to_radians();
            [cx + r.w / 2.0 * angle.sin(), cy - r.h / 2.0 * angle.cos()]
        })
        .collect()
}

/// The configured positions (relative to the rectangle); LEDs beyond the list sample the centre.
fn custom(r: Rect, n: usize, leds: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let center = r.center();
    (0..n).map(|i| leds.get(i).map_or(center, |&[x, y]| [r.x + x * r.w, r.y + y * r.h])).collect()
}

/// Rows of `columns` LEDs (0: about square), row by row from the top-left corner.
fn matrix(r: Rect, n: usize, columns: u32) -> Vec<[f32; 2]> {
    if n == 0 {
        return Vec::new();
    }
    let cols = if columns > 0 { columns as usize } else { (n as f64).sqrt().ceil() as usize }.max(1);
    let rows = n.div_ceil(cols);
    (0..n).map(|i| [r.x + along(i % cols, cols, r.w), r.y + along(i / cols, rows, r.h)]).collect()
}

/// Free positions fitted into the rectangle without distortion; see [`AutoGeometry::Points`].
fn fitted(r: Rect, n: usize, points: &[[f32; 2]], box_aspect: f32, aspect: f32) -> Vec<[f32; 2]> {
    // Work in physical units: the rectangle is `r.w * aspect` wide and `r.h` high.
    let (rw, rh) = (r.w * aspect, r.h);
    let (w, h) = if rh <= 0.0 || box_aspect >= rw / rh { (rw, rw / box_aspect) } else { (rh * box_aspect, rh) };
    let (w, h) = (if w.is_finite() { w } else { 0.0 }, if h.is_finite() { h } else { 0.0 });
    let [cx, cy] = r.center();
    let center = [cx, cy];
    (0..n)
        .map(|i| points.get(i).map_or(center, |&[px, py]| [cx + (px - 0.5) * w / aspect, cy + (py - 0.5) * h]))
        .collect()
}

/// Centre of LED `i` of `n` on a line of length `len`.
fn along(i: usize, n: usize, len: f32) -> f32 {
    (i as f32 + 0.5) / n as f32 * len
}

fn horizontal(r: Rect, n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|i| [r.x + along(i, n, r.w), r.y + r.h / 2.0]).collect()
}

fn vertical(r: Rect, n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|i| [r.x + r.w / 2.0, r.y + along(i, n, r.h)]).collect()
}

/// Clockwise around the rectangle edge, starting at `start` (the top-left corner by default),
/// evenly spaced along the physical perimeter.
fn ring(r: Rect, n: usize, aspect: f32, start: Corner) -> Vec<[f32; 2]> {
    let aspect = sane_aspect(aspect);
    // Edge lengths in units of the y axis.
    let top = r.w * aspect;
    let side = r.h;
    let perimeter = 2.0 * (top + side);
    if perimeter <= 0.0 {
        return vec![[r.x, r.y]; n];
    }
    // How far along the perimeter (clockwise from the top-left corner) the start corner lies.
    let offset = match start {
        Corner::TopLeft => 0.0,
        Corner::TopRight => top,
        Corner::BottomRight => top + side,
        Corner::BottomLeft => 2.0 * top + side,
    };
    (0..n)
        .map(|i| {
            let mut d = along(i, n, perimeter) + offset;
            if d >= perimeter {
                d -= perimeter;
            }
            if d < top {
                [r.x + d / aspect, r.y]
            } else if d < top + side {
                [r.x + r.w, r.y + (d - top)]
            } else if d < 2.0 * top + side {
                [r.x + r.w - (d - top - side) / aspect, r.y + r.h]
            } else {
                [r.x, r.y + r.h - (d - 2.0 * top - side)]
            }
        })
        .collect()
}

/// Zones stacked as horizontal bands; see [`AutoGeometry::Zones`].
fn banded(r: Rect, n: usize, zones: &[ZoneGeometry]) -> Vec<[f32; 2]> {
    let weight = |z: &ZoneGeometry| z.matrix.as_ref().map_or(1, |m| m.height) as f32;
    let total: f32 = zones.iter().filter(|z| z.leds > 0).map(weight).sum();
    let mut out = vec![[f32::NAN; 2]; n];
    let mut end = 0usize;
    let mut y = r.y;
    for zone in zones {
        let start = end;
        end = end.saturating_add(zone.leds);
        if zone.leds == 0 {
            continue;
        }
        let band = Rect { x: r.x, y, w: r.w, h: r.h * weight(zone) / total };
        y += band.h;
        // The zone's LEDs that exist on the device (defensive against inconsistent counts).
        let leds = start.min(n)..end.min(n);
        match &zone.matrix {
            Some(m) => {
                for (cell, &index) in m.map.iter().enumerate() {
                    if index == NO_LED {
                        continue;
                    }
                    let index = index as usize;
                    if index >= zone.leds || start + index >= leds.end {
                        continue; // an index outside the zone
                    }
                    let p = &mut out[start + index];
                    if p[0].is_nan() {
                        let (row, col) = (cell / m.width, cell % m.width);
                        *p = [band.x + along(col, m.width, band.w), band.y + along(row, m.height, band.h)];
                    }
                }
            }
            None => {
                let k = leds.len();
                for (j, p) in out[leds].iter_mut().enumerate() {
                    *p = [band.x + along(j, k, band.w), band.y + band.h / 2.0];
                }
            }
        }
    }
    // LEDs missing from their matrix (or not covered by any zone) sample the centre.
    let center = r.center();
    for p in &mut out {
        if p[0].is_nan() {
            *p = center;
        }
    }
    out
}

/// The size `[width, height]` a device gets when it is placed on the desktop without one, in
/// units of the height of the monitor it is placed on, so that it is about as large relative
/// to the monitor as the real device. These default shapes are the only difference between
/// backends; a backend without its own entry is a small bar.
#[must_use]
pub fn default_size(backend: RgbBackend, razer: Option<RazerDevice>) -> [f32; 2] {
    const KEYBOARD: [f32; 2] = [1.2, 0.4];
    const MOUSE: [f32; 2] = [0.23, 0.4];
    match (backend, razer) {
        (RgbBackend::Qmk, _) | (RgbBackend::Razer, Some(RazerDevice::Keyboard)) => KEYBOARD,
        (RgbBackend::Roccat, _) | (RgbBackend::Razer, Some(RazerDevice::Mouse)) => MOUSE,
        // A microphone standing upright.
        (RgbBackend::HyperxMic, _) => [0.15, 0.4],
        (RgbBackend::Razer, Some(RazerDevice::Mousepad)) => [0.9, 0.35],
        (RgbBackend::Razer, Some(RazerDevice::Headset | RazerDevice::Keypad)) => [0.35, 0.3],
        // A pump head with the fans beside it.
        (RgbBackend::CorsairHydro, _) => [0.6, 0.2],
        // A strip along the bottom edge of a monitor.
        (RgbBackend::Wled, _) => [1.0, 0.04],
        (RgbBackend::Nanoleaf, _) => [0.6, 0.6],
        (RgbBackend::Govee, _) => [0.2, 0.2],
        _ => [0.4, 0.12],
    }
}

/// The number of LEDs the device layout editor shows for a device whose LED count is not known
/// (it is not connected): the configured count, the custom positions, or a handful.
#[must_use]
pub fn preview_led_count(d: &RgbDevice) -> usize {
    const UNKNOWN: usize = 8;
    match (d.led_count, d.layout) {
        (Some(n), _) => usize::try_from(n).unwrap_or(UNKNOWN).clamp(1, 10_000),
        (None, LedLayout::Custom) if !d.leds.is_empty() => d.leds.len(),
        (None, LedLayout::Point) => 1,
        _ => UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: f32, y: f32, w: f32, h: f32, layout: LedLayout, reverse: bool) -> Placement {
        Placement::new(Rect::new(x, y, w, h), layout, reverse)
    }

    fn device(json: serde_json::Value) -> RgbDevice {
        let mut base = serde_json::json!({ "name": "d", "backend": "wled" });
        if let (Some(b), Some(extra)) = (base.as_object_mut(), json.as_object()) {
            b.extend(extra.clone());
        }
        serde_json::from_value(base).unwrap()
    }

    fn assert_close(actual: &[[f32; 2]], expected: &[[f32; 2]]) {
        assert_eq!(actual.len(), expected.len(), "{actual:?}");
        // f32 has about seven digits: allow more for desktop pixels than for canvas fractions.
        let near = |a: f32, e: f32| (a - e).abs() <= 1e-5 + e.abs() * 4e-6;
        for (a, e) in actual.iter().zip(expected) {
            assert!(near(a[0], e[0]) && near(a[1], e[1]), "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn circle_runs_clockwise_from_the_top_and_rotation_moves_the_start() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Circle, false);
        let top_right_bottom_left = [[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]];
        assert_close(&positions(&p, 4, &AutoGeometry::Line, 1.0), &top_right_bottom_left);
        // The canvas aspect does not distort the inscribed ellipse of the rectangle.
        assert_close(&positions(&p, 4, &AutoGeometry::Line, 2.0), &top_right_bottom_left);
        let mut rotated = p.clone();
        rotated.rotation = 90.0;
        assert_close(
            &positions(&rotated, 4, &AutoGeometry::Line, 1.0),
            &[[1.0, 0.5], [0.5, 1.0], [0.0, 0.5], [0.5, 0.0]],
        );
        // A fan in the corner of the canvas: a quarter of the way the LEDs sit at the right.
        let fan = place(0.6, 0.0, 0.2, 0.4, LedLayout::Circle, false);
        let pos = positions(&fan, 12, &AutoGeometry::Line, 1.0);
        assert_close(&pos[..1], &[[0.7, 0.0]]);
        assert_close(&pos[3..4], &[[0.8, 0.2]]);
    }

    #[test]
    fn custom_positions_are_relative_to_the_rectangle() {
        let mut p = place(0.5, 0.0, 0.5, 0.5, LedLayout::Custom, false);
        p.leds = Arc::new([[0.0, 0.0], [1.0, 1.0]]);
        // The third LED has no position and samples the centre.
        assert_close(&positions(&p, 3, &AutoGeometry::Line, 1.0), &[[0.5, 0.0], [1.0, 0.5], [0.75, 0.25]]);
        assert_close(&positions(&p, 1, &AutoGeometry::Line, 1.0), &[[0.5, 0.0]]);
        p.reverse = true;
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[1.0, 0.5], [0.5, 0.0]]);
    }

    #[test]
    fn rotation_turns_positions_on_the_physical_canvas() {
        let mut p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Horizontal, false);
        p.rotation = 90.0;
        // A horizontal strip turned clockwise by 90 degrees runs from top to bottom.
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.5, 0.25], [0.5, 0.75]]);
        // On a 2:1 canvas physical distances are kept: the LEDs are half a canvas height (a
        // quarter canvas width) from the centre, so turned upright they reach the edges.
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 2.0), &[[0.5, 0.0], [0.5, 1.0]]);
        let mut small = place(0.4, 0.4, 0.2, 0.2, LedLayout::Horizontal, false);
        small.rotation = 90.0;
        assert_close(&positions(&small, 2, &AutoGeometry::Line, 2.0), &[[0.5, 0.4], [0.5, 0.6]]);
        // 180 degrees reverses the direction.
        p.rotation = 180.0;
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.75, 0.5], [0.25, 0.5]]);
        // Rotation from the configuration is taken modulo 360; garbage is ignored.
        let mut d = device(serde_json::json!({ "rotation": 450.0 }));
        assert_eq!(Placement::from_device(&d).rotation, 90.0);
        d.rotation = f32::NAN;
        d.leds = vec![[f32::NAN, 0.25]];
        let p = Placement::from_device(&d);
        assert_eq!((p.rotation, &p.leds[..]), (0.0, &[[0.5, 0.25]][..]));
    }

    #[test]
    fn free_points_are_fitted_without_distortion() {
        // Three panels in a row (x 0..200), one panel lower: a box twice as wide as high.
        let geometry = AutoGeometry::points(&[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [100.0, 100.0]]);
        let AutoGeometry::Points { points, aspect } = &geometry else { panic!("{geometry:?}") };
        assert_eq!(*aspect, 2.0);
        assert_close(points, &[[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [0.5, 1.0]]);
        // A square rectangle on a square canvas: full width, half height, centred.
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        assert_close(
            &positions(&p, 5, &geometry, 1.0),
            &[[0.0, 0.25], [0.5, 0.25], [1.0, 0.25], [0.5, 0.75], [0.5, 0.5]],
        );
        // The same rectangle on a 4:1 canvas is physically 4 wide and 1 high: full height.
        assert_close(&positions(&p, 4, &geometry, 4.0), &[[0.25, 0.0], [0.5, 0.0], [0.75, 0.0], [0.5, 1.0]]);
        // Degenerate layouts: a single point sits in the centre, a line spreads over the width.
        assert_close(&positions(&p, 1, &AutoGeometry::points(&[[7.0, 7.0]]), 1.0), &[[0.5, 0.5]]);
        let line = AutoGeometry::points(&[[0.0, 5.0], [10.0, 5.0]]);
        assert_close(&positions(&p, 2, &line, 1.0), &[[0.0, 0.5], [1.0, 0.5]]);
    }

    #[test]
    fn horizontal_and_vertical_use_led_centres() {
        let p = place(0.0, 0.5, 1.0, 0.2, LedLayout::Horizontal, false);
        assert_close(
            &positions(&p, 4, &AutoGeometry::Line, 1.0),
            &[[0.125, 0.6], [0.375, 0.6], [0.625, 0.6], [0.875, 0.6]],
        );
        let p = place(0.2, 0.0, 0.4, 1.0, LedLayout::Vertical, false);
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.4, 0.25], [0.4, 0.75]]);
        // A single LED sits in the middle; zero LEDs give no positions.
        assert_close(&positions(&p, 1, &AutoGeometry::Line, 1.0), &[[0.4, 0.5]]);
        assert!(positions(&p, 0, &AutoGeometry::Line, 1.0).is_empty());
    }

    #[test]
    fn reverse_inverts_the_order() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Horizontal, true);
        assert_close(
            &positions(&p, 4, &AutoGeometry::Line, 1.0),
            &[[0.875, 0.5], [0.625, 0.5], [0.375, 0.5], [0.125, 0.5]],
        );
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, true);
        let forward = positions(&place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false), 8, &AutoGeometry::Line, 1.0);
        let mut backward = positions(&p, 8, &AutoGeometry::Line, 1.0);
        backward.reverse();
        assert_close(&backward, &forward);
    }

    #[test]
    fn ring_runs_clockwise_from_the_top_left_corner() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false);
        assert_close(
            &positions(&p, 8, &AutoGeometry::Line, 1.0),
            &[
                [0.25, 0.0], // top, left to right
                [0.75, 0.0],
                [1.0, 0.25], // right, top to bottom
                [1.0, 0.75],
                [0.75, 1.0], // bottom, right to left
                [0.25, 1.0],
                [0.0, 0.75], // left, bottom to top
                [0.0, 0.25],
            ],
        );
    }

    /// A ring can start at any corner; it keeps running clockwise, and `reverse` makes it run
    /// counter-clockwise from the same corner.
    #[test]
    fn ring_starts_at_its_start_corner() {
        let ring = |corner: Corner, reverse: bool| {
            let mut p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, reverse);
            p.start_corner = corner;
            positions(&p, 8, &AutoGeometry::Line, 1.0)
        };
        let top_left = ring(Corner::TopLeft, false);
        // The default is the top-left corner, as before.
        assert_close(&ring(Corner::default(), false), &top_left);
        // Each corner further clockwise moves the first LED by one edge (two LEDs here).
        for (k, corner) in Corner::ALL.into_iter().enumerate() {
            let mut expected = top_left.clone();
            expected.rotate_left(2 * k);
            assert_close(&ring(corner, false), &expected);
            assert_eq!(usize::from(corner.clockwise_edges()), k);
        }
        // Top-right: down the right edge first.
        assert_close(&ring(Corner::TopRight, false)[..2], &[[1.0, 0.25], [1.0, 0.75]]);
        // Reversed from the top-right corner: along the top edge to the left first, then down
        // the left edge.
        assert_close(&ring(Corner::TopRight, true)[..4], &[[0.75, 0.0], [0.25, 0.0], [0.0, 0.25], [0.0, 0.75]]);
        // On a wide canvas the corners lie at the physical edge lengths: 16 + 9 LEDs before the
        // bottom-right corner.
        let mut wide = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false);
        let all = positions(&wide, 50, &AutoGeometry::Line, 16.0 / 9.0);
        wide.start_corner = Corner::BottomRight;
        let from_bottom_right = positions(&wide, 50, &AutoGeometry::Line, 16.0 / 9.0);
        assert_close(&from_bottom_right[..25], &all[25..]);
        assert_close(&from_bottom_right[25..], &all[..25]);
        // The configured corner reaches the placement.
        let d = device(serde_json::json!({ "layout": "ring", "start_corner": "bottom-left" }));
        assert_eq!(Placement::from_device(&d).start_corner, Corner::BottomLeft);
        assert_eq!(Corner::BottomLeft.name(), "bottom-left");
    }

    #[test]
    fn ring_spreads_leds_along_the_physical_perimeter() {
        // A 16:9 monitor backlight with 50 LEDs: 16 + 9 + 16 + 9.
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Ring, false);
        let pos = positions(&p, 50, &AutoGeometry::Line, 16.0 / 9.0);
        let count = |f: &dyn Fn(&[f32; 2]) -> bool| pos.iter().filter(|p| f(p)).count();
        assert_eq!(count(&|p| p[1] == 0.0), 16);
        assert_eq!(count(&|p| p[0] == 1.0), 9);
        assert_eq!(count(&|p| p[1] == 1.0), 16);
        assert_eq!(count(&|p| p[0] == 0.0), 9);
        // Neighbouring LEDs are equally far apart in physical units (except around corners).
        let dx = (pos[1][0] - pos[0][0]) * 16.0 / 9.0;
        let dy = pos[17][1] - pos[16][1];
        assert!((dx - dy).abs() < 1e-4, "{dx} vs {dy}");
        // An invalid aspect falls back to 16:9.
        assert_close(&positions(&p, 50, &AutoGeometry::Line, f32::NAN), &pos);
    }

    #[test]
    fn auto_without_a_matrix_is_a_horizontal_line() {
        let p = place(0.0, 0.0, 1.0, 0.5, LedLayout::Auto, false);
        let line = positions(&place(0.0, 0.0, 1.0, 0.5, LedLayout::Horizontal, false), 3, &AutoGeometry::Line, 1.0);
        assert_close(&positions(&p, 3, &AutoGeometry::Line, 1.0), &line);
        let zones =
            AutoGeometry::Zones(vec![ZoneGeometry { leds: 1, matrix: None }, ZoneGeometry { leds: 2, matrix: None }]);
        assert_close(&positions(&p, 3, &zones, 1.0), &line);
    }

    #[test]
    fn auto_lays_out_matrix_zones_in_bands() {
        // Zone 0: 2 rows x 3 columns, 5 LEDs with a gap at row 1 col 1 and a stray index.
        // Zone 1: a linear zone with 2 LEDs.
        let map = vec![0, 1, 2, 3, NO_LED, 4];
        let zones = AutoGeometry::Zones(vec![
            ZoneGeometry { leds: 5, matrix: Matrix::new(3, 2, map) },
            ZoneGeometry { leds: 0, matrix: None },
            ZoneGeometry { leds: 2, matrix: None },
        ]);
        let p = place(0.0, 0.0, 1.0, 0.3, LedLayout::Auto, false);
        // Bands: the matrix gets 2/3 of the height (0.0..0.2), the line 1/3 (0.2..0.3).
        let third = 1.0 / 3.0;
        assert_close(
            &positions(&p, 7, &zones, 1.0),
            &[
                [third / 2.0, 0.05],
                [0.5, 0.05],
                [1.0 - third / 2.0, 0.05],
                [third / 2.0, 0.15],
                [1.0 - third / 2.0, 0.15],
                [0.25, 0.25],
                [0.75, 0.25],
            ],
        );
    }

    #[test]
    fn auto_matrix_leds_missing_from_the_map_sample_the_centre() {
        let zones = AutoGeometry::Zones(vec![ZoneGeometry { leds: 3, matrix: Matrix::new(2, 1, vec![1, 99]) }]);
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        assert_close(&positions(&p, 3, &zones, 1.0), &[[0.5, 0.5], [0.25, 0.5], [0.5, 0.5]]);
        // An explicit layout ignores the device geometry.
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Vertical, false);
        assert_close(&positions(&p, 3, &zones, 1.0), &[[0.5, 1.0 / 6.0], [0.5, 0.5], [0.5, 5.0 / 6.0]]);
    }

    #[test]
    fn grid_is_row_major() {
        let p = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        let pos = positions(&p, 6, &AutoGeometry::grid(2, 3), 1.0);
        assert_close(&pos[..4], &[[1.0 / 6.0, 0.25], [0.5, 0.25], [5.0 / 6.0, 0.25], [1.0 / 6.0, 0.75]]);
        assert!(Matrix::new(0, 3, vec![]).is_none());
        assert!(Matrix::new(2, 2, vec![0; 3]).is_none());
    }

    #[test]
    fn positions_are_clamped_and_rects_sanitized() {
        let p = place(-0.5, 0.95, 2.0, 0.1, LedLayout::Horizontal, false);
        let pos = positions(&p, 4, &AutoGeometry::Line, 1.0);
        assert_close(&pos, &[[0.0, 1.0], [0.25, 1.0], [0.75, 1.0], [1.0, 1.0]]);
        let r = Rect::new(f32::NAN, f32::INFINITY, -1.0, f32::NAN);
        assert_eq!(r, Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.1 });
        // A degenerate ring collapses to a point instead of dividing by zero.
        let p = Placement::new(Rect::new(0.3, 0.3, 0.0, 0.0), LedLayout::Ring, false);
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.3, 0.3], [0.3, 0.3]]);
        let r = Rect::desktop([f32::NAN, -50.0], Some([-3.0, f32::INFINITY]));
        assert_eq!(r, Rect { x: 0.0, y: -50.0, w: DEFAULT_DESKTOP_SIZE[0], h: DEFAULT_DESKTOP_SIZE[1] });
        assert_eq!(Rect::desktop([1.0, 2.0], None).w, DEFAULT_DESKTOP_SIZE[0]);
    }

    #[test]
    fn point_and_matrix_layouts() {
        let p = place(0.0, 0.0, 1.0, 0.5, LedLayout::Point, false);
        assert_close(&positions(&p, 3, &AutoGeometry::Line, 1.0), &[[0.5, 0.25]; 3]);
        // Five LEDs, three per row: two rows, the second one half filled.
        let mut m = place(0.0, 0.0, 0.6, 0.4, LedLayout::Matrix, false);
        m.columns = 3;
        assert_close(
            &positions(&m, 5, &AutoGeometry::Line, 1.0),
            &[[0.1, 0.1], [0.3, 0.1], [0.5, 0.1], [0.1, 0.3], [0.3, 0.3]],
        );
        // Without columns the matrix is about square: 4 LEDs in 2 x 2.
        m.columns = 0;
        assert_close(
            &positions(&m, 4, &AutoGeometry::Line, 1.0),
            &[[0.15, 0.1], [0.45, 0.1], [0.15, 0.3], [0.45, 0.3]],
        );
        assert!(positions(&m, 0, &AutoGeometry::Line, 1.0).is_empty());
    }

    #[test]
    fn flips_mirror_inside_the_rectangle_before_the_rotation() {
        let mut p = place(0.0, 0.0, 1.0, 0.5, LedLayout::Horizontal, false);
        p.flip_x = true;
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 1.0), &[[0.75, 0.25], [0.25, 0.25]]);
        // A keyboard matrix flipped top to bottom: the first row is at the bottom.
        let mut k = place(0.0, 0.0, 1.0, 1.0, LedLayout::Auto, false);
        k.flip_y = true;
        let pos = positions(&k, 6, &AutoGeometry::grid(2, 3), 1.0);
        assert_close(&pos[..1], &[[1.0 / 6.0, 0.75]]);
        // Flip then rotate: a strip mirrored and turned by 90 degrees runs bottom to top.
        p.rotation = 90.0;
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 2.0), &[[0.5, 0.75], [0.5, -0.25].map(unit)]);
        let d = device(serde_json::json!({ "flip_x": true, "flip_y": true, "layout": "matrix", "columns": 4 }));
        let placement = Placement::from_device(&d);
        assert!(placement.flip_x && placement.flip_y && placement.columns == 4 && !placement.desktop);
    }

    #[test]
    fn desktop_placements_use_square_pixels() {
        // A strip of 4 LEDs below a monitor, 400 x 20 px at (100, 1100).
        let d =
            device(serde_json::json!({ "position": [100.0, 1100.0], "size": [400.0, 20.0], "layout": "horizontal" }));
        let p = Placement::from_device(&d);
        assert!(p.desktop);
        let legacy = DesktopRect::new(0.0, 0.0, 1920.0, 1080.0);
        let pos = desktop_positions(&p, 4, &AutoGeometry::Line, &legacy);
        assert_close(&pos, &[[150.0, 1110.0], [250.0, 1110.0], [350.0, 1110.0], [450.0, 1110.0]]);
        // Turned by 90 degrees around its centre (300, 1110): a vertical strip, top to bottom.
        let mut turned = p.clone();
        turned.rotation = 90.0;
        let pos = desktop_positions(&turned, 4, &AutoGeometry::Line, &legacy);
        assert_close(&pos, &[[300.0, 960.0], [300.0, 1060.0], [300.0, 1160.0], [300.0, 1260.0]]);
        // A circle turns as a whole: in a 200 x 100 ellipse turned by 90 degrees the first LED
        // (12 o'clock) is at 3 o'clock, half the width from the centre.
        let mut fan = Placement::from_device(&device(
            serde_json::json!({ "position": [0.0, 0.0], "size": [200.0, 100.0], "layout": "circle", "rotation": 90.0 }),
        ));
        let pos = desktop_positions(&fan, 4, &AutoGeometry::Line, &legacy);
        assert_close(&pos[..2], &[[150.0, 50.0], [100.0, 150.0]]);
        // Negative coordinates (a monitor left of the primary one).
        fan.rect = Rect::desktop([-1000.0, -300.0], Some([100.0, 100.0]));
        fan.rotation = 0.0;
        assert_close(&desktop_positions(&fan, 1, &AutoGeometry::Line, &legacy), &[[-950.0, -300.0]]);
        // Without a frame a desktop placement has no canvas position.
        assert_close(&positions(&p, 2, &AutoGeometry::Line, 2.0), &[[0.5, 0.5], [0.5, 0.5]]);
    }

    #[test]
    fn canvas_placements_map_onto_the_legacy_rectangle() {
        // A strip on the bottom fifth of a monitor right of the primary one.
        let p = place(0.0, 0.8, 1.0, 0.2, LedLayout::Horizontal, false);
        let legacy = DesktopRect::new(1920.0, 0.0, 2560.0, 1440.0);
        let pos = desktop_positions(&p, 2, &AutoGeometry::Line, &legacy);
        assert_close(&pos, &[[1920.0 + 640.0, 1296.0], [1920.0 + 1920.0, 1296.0]]);
        let r = p.desktop_rect(&legacy);
        assert_close(&[[r.x, r.y], [r.width, r.height]], &[[1920.0, 1152.0], [2560.0, 288.0]]);
        // A frame whose canvas is exactly the legacy rectangle samples where the canvas
        // coordinates always did (also with rotation, which uses the monitor's aspect ratio).
        let frame = CanvasFrame { area: legacy, legacy, visible: vec![legacy] };
        let mut ring = place(0.1, 0.1, 0.5, 0.5, LedLayout::Ring, false);
        ring.rotation = 30.0;
        let aspect = legacy.aspect();
        assert_close(
            &sample_positions(&ring, 12, &AutoGeometry::Line, aspect, Some(&frame)),
            &positions(&ring, 12, &AutoGeometry::Line, aspect),
        );
        assert_close(
            &sample_positions(&ring, 12, &AutoGeometry::Line, aspect, None),
            &positions(&ring, 12, &AutoGeometry::Line, aspect),
        );
    }

    /// The frame of a wallpaper spanning two monitors, the right one turned to portrait and the
    /// left one at negative coordinates: LEDs on a monitor sample that monitor, LEDs beside the
    /// monitors sample the nearest monitor edge, never the empty corners of the bounding box.
    #[test]
    fn frames_sample_the_nearest_monitor() {
        let left = DesktopRect::new(-1920.0, 0.0, 1920.0, 1080.0);
        let portrait = DesktopRect::new(0.0, -740.0, 1440.0, 2560.0);
        let area = DesktopRect::bounding_box([left, portrait]).unwrap();
        assert_eq!(area, DesktopRect::new(-1920.0, -740.0, 3360.0, 2560.0));
        let frame = CanvasFrame { area, legacy: left, visible: vec![left, portrait] };
        // The centre of the portrait monitor.
        let u = frame.sample_point([720.0, 540.0]);
        assert_close(&[u], &[[(720.0 + 1920.0) / 3360.0, (540.0 + 740.0) / 2560.0]]);
        // Below the left monitor (a keyboard): its bottom edge, not the empty corner below it.
        let u = frame.sample_point([-960.0, 1500.0]);
        assert_close(&[u], &[[960.0 / 3360.0, (1080.0 + 740.0) / 2560.0]]);
        // Left of everything (a microphone): the left edge of the canvas.
        let u = frame.sample_point([-2500.0, 500.0]);
        assert_close(&[u], &[[0.0, (500.0 + 740.0) / 2560.0]]);
        // An effect frame shows a picture everywhere: positions beyond it sample its edge.
        let effect = CanvasFrame { area, legacy: left, visible: Vec::new() };
        assert_close(&[effect.sample_point([-960.0, 3000.0])], &[[960.0 / 3360.0, 1.0]]);
        // A keyboard placed below the left monitor, with the device layer's full mapping.
        let kb = Placement::from_device(&device(
            serde_json::json!({ "position": [-1700.0, 1200.0], "size": [1200.0, 400.0], "layout": "matrix", "columns": 2 }),
        ));
        let pos = sample_positions(&kb, 4, &AutoGeometry::Line, 2.0, Some(&frame));
        let bottom = (1080.0 + 740.0) / 2560.0;
        let (a, b) = (520.0 / 3360.0, 1120.0 / 3360.0);
        assert_close(&pos, &[[a, bottom], [b, bottom], [a, bottom], [b, bottom]]);
    }

    #[test]
    fn geometry_travels_as_json() {
        for g in [
            AutoGeometry::Line,
            AutoGeometry::grid(2, 3),
            AutoGeometry::points(&[[0.0, 0.0], [4.0, 0.0]]),
            AutoGeometry::points(&[[0.0, 0.0], [4.0, 2.0]]),
            AutoGeometry::Zones(vec![ZoneGeometry { leds: 2, matrix: None }]),
        ] {
            let json = serde_json::to_string(&g).unwrap();
            assert_eq!(serde_json::from_str::<AutoGeometry>(&json).unwrap(), g, "{json}");
        }
        // A horizontal line of points has an infinite aspect ratio, written as null.
        let json = serde_json::to_string(&AutoGeometry::points(&[[0.0, 0.0], [4.0, 0.0]])).unwrap();
        assert!(json.contains("\"aspect\":null"), "{json}");
        let bad = r#"{"zones":[{"leds":2,"matrix":{"width":2,"height":2,"map":[0]}}]}"#;
        assert!(serde_json::from_str::<AutoGeometry>(bad).is_err());
        let frame = CanvasFrame { area: DesktopRect::new(-10.0, 0.0, 20.0, 10.0), ..CanvasFrame::default() };
        assert_eq!(serde_json::from_str::<CanvasFrame>(&serde_json::to_string(&frame).unwrap()).unwrap(), frame);
    }

    #[test]
    fn default_shapes_cover_every_backend() {
        assert_eq!(default_size(RgbBackend::Qmk, None), default_size(RgbBackend::Razer, Some(RazerDevice::Keyboard)));
        let mouse = default_size(RgbBackend::Roccat, None);
        assert!(mouse[1] > mouse[0], "a mouse is taller than wide");
        let mic = default_size(RgbBackend::HyperxMic, None);
        assert!(mic[1] > mic[0], "a microphone stands upright");
        let strip = default_size(RgbBackend::Wled, None);
        assert!(strip[0] > 10.0 * strip[1], "a strip is long and thin");
        assert_eq!(default_size(RgbBackend::Openrgb, None), [0.4, 0.12]);
        assert_eq!(preview_led_count(&device(serde_json::json!({ "led_count": 30 }))), 30);
        assert_eq!(preview_led_count(&device(serde_json::json!({ "layout": "custom", "leds": [[0, 0], [1, 1]] }))), 2);
        assert_eq!(preview_led_count(&device(serde_json::json!({ "layout": "point" }))), 1);
        assert_eq!(preview_led_count(&device(serde_json::json!({}))), 8);
    }
}

//! The device layout of the RGB page: RGB devices placed on a canvas of the monitors, in the
//! desktop coordinates the FX service uses (`tessera_config::desktop_space`). This module is
//! the logic of the editor, without any drawing, so that it is tested without a window:
//!
//! * [`Item`]: a device of `rgb.devices` with its rectangle on the desktop;
//! * [`View`]: zoom and pan (desktop pixels ↔ points on the screen);
//! * hit tests of devices and their handles, and the edits a drag makes: [`moved`] with
//!   snapping ([`snap_move`]), [`resized`], [`rotation_towards`];
//! * the tables written to the file ([`placed_table`], [`unplaced_table`], [`new_device`]);
//! * the live data of the FX service ([`LiveData`]): monitors, the canvas frame and image, and
//!   the geometry of the connected devices, so that every LED is shown where and in the colour
//!   the FX service would give it.
//!
//! LED positions come from the same code as in the FX service (`tessera_config::rgb_layout`).

use std::cmp::Ordering;

use tessera_config::desktop_space::{DesktopRect, rotate_point};
use tessera_config::fx::{RazerDevice, RgbBackend, RgbDevice};
use tessera_config::openrgb as openrgb_names;
use tessera_config::rgb_layout::{self, AutoGeometry, CanvasFrame, Placement};
use tessera_rgb::{Activity, ConnectionState, DeviceStatus, Problem, Summary};
use toml::{Table, Value};

use crate::document::{Document, EditError};
use crate::keypath::KeyPath;

/// Canvas coordinates refer to this rectangle when no monitor is known.
const FALLBACK_MONITOR: DesktopRect = DesktopRect::new(0.0, 0.0, 1920.0, 1080.0);
/// The smallest side of a device rectangle the editor makes, in desktop pixels.
pub const MIN_SIDE: f32 = 4.0;
/// Rotation snaps to multiples of this many degrees ...
pub const ROTATION_STEP: f32 = 15.0;
/// ... when it is this close to one.
pub const ROTATION_SNAP: f32 = 3.0;

/// A monitor on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// Index in the window manager's order.
    pub index: usize,
    /// The monitor's id (its device path; empty if unknown). The same monitor has the same id in
    /// the window manager's snapshot and in the FX service's answer, wherever it is placed.
    pub id: String,
    /// Its name (alias or model).
    pub name: String,
    /// Where it is, in desktop pixels.
    pub rect: DesktopRect,
    /// The primary monitor (its top-left corner is the origin).
    pub primary: bool,
}

/// Orders monitors found by the settings app itself like the window manager does without a
/// configuration: by position (left to right, then top to bottom).
#[must_use]
pub fn order_monitors(mut list: Vec<(String, String, tessera_core::Rect, bool)>) -> Vec<Monitor> {
    list.sort_by(|a, b| (a.2.x, a.2.y, &a.0).cmp(&(b.2.x, b.2.y, &b.0)));
    list.into_iter()
        .enumerate()
        .map(|(index, (id, name, rect, primary))| Monitor {
            index,
            id,
            name,
            rect: DesktopRect::from_rect(&rect),
            primary,
        })
        .collect()
}

/// The desktop rectangle canvas coordinates (`x`, `y`, `width`, `height`) refer to: the sampled
/// monitor, or the first one if it does not exist (as the FX service does).
#[must_use]
pub fn legacy_rect(monitors: &[Monitor], sample_monitor: usize) -> DesktopRect {
    monitors
        .iter()
        .find(|m| m.index == sample_monitor)
        .or_else(|| monitors.first())
        .map_or(FALLBACK_MONITOR, |m| m.rect)
}

/// The monitors of a state snapshot of the window manager, in its order, named by their alias
/// (else their model name).
#[must_use]
pub fn snapshot_monitors(monitors: &[tessera_core::snapshot::MonitorSnapshot]) -> Vec<Monitor> {
    monitors
        .iter()
        .map(|m| Monitor {
            index: m.index,
            id: m.id.clone(),
            name: m.alias.clone().unwrap_or_else(|| m.name.clone()),
            rect: DesktopRect::from_rect(&m.rect),
            primary: m.rect.x == 0 && m.rect.y == 0,
        })
        .collect()
}

/// Whether two lists of monitors cover the same rectangles (in any order).
#[must_use]
pub fn same_arrangement(a: &[Monitor], b: &[Monitor]) -> bool {
    let sorted = |list: &[Monitor]| {
        let mut r: Vec<[f32; 4]> = list.iter().map(|m| [m.rect.x, m.rect.y, m.rect.width, m.rect.height]).collect();
        r.sort_by(|a, b| a.iter().zip(b).map(|(x, y)| x.total_cmp(y)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal));
        r
    };
    sorted(a) == sorted(b)
}

/// The monitor of `snapshot` that `m` (a monitor of the FX service's answer) is: the one with
/// its id, wherever it is now (two monitors of the same size may have changed places). Only if
/// the ids are unknown, the one with the same number and rectangle.
fn snapshot_entry<'a>(snapshot: &'a [Monitor], m: &Monitor) -> Option<&'a Monitor> {
    if !m.id.is_empty() && snapshot.iter().any(|s| !s.id.is_empty()) {
        return snapshot.iter().find(|s| s.id == m.id);
    }
    snapshot.iter().find(|s| s.index == m.index && s.rect == m.rect)
}

/// Whether the window manager's `snapshot` is out of date for the monitors of the FX service's
/// answer (`live`): a monitor there is missing from it (by id) or placed elsewhere, also when
/// only two monitors of the same size changed places. The editor then asks the window manager
/// again, so that the names and the order of the monitors are current.
#[must_use]
pub fn snapshot_outdated(snapshot: &[Monitor], live: &[Monitor]) -> bool {
    live.iter().any(|m| snapshot_entry(snapshot, m).is_none_or(|s| s.rect != m.rect))
}

/// The monitors the editor draws.
///
/// * The monitors of the FX service's last answer (`fetched`), when it reported some: its canvas
///   frame is made of exactly these, and it follows every change of the arrangement in Windows
///   (moved monitors, another primary one, a monitor plugged in or out), so they are as current
///   as the last answer. They are named like in `snapshot` (the window manager's monitors, with
///   their aliases): every monitor by its id, wherever it is now (by its number and rectangle
///   only if the ids are unknown).
/// * Otherwise (the FX service does not run) the window manager's `snapshot`, in its order and
///   with its names, unless the monitors the settings app found itself show that the snapshot is
///   out of date (another arrangement): then those.
/// * Otherwise the monitors the settings app found itself.
#[must_use]
pub fn editor_monitors(snapshot: &[Monitor], fetched: Option<&Fetched>) -> Vec<Monitor> {
    if let Some(Fetched { live: Ok(live), .. }) = fetched
        && !live.monitors.is_empty()
    {
        let mut list = live.monitors.clone();
        for m in &mut list {
            if let Some(s) = snapshot_entry(snapshot, m) {
                m.name.clone_from(&s.name);
            }
        }
        return list;
    }
    let local = fetched.map_or(&[][..], |f| &f.local_monitors[..]);
    if !snapshot.is_empty() && (local.is_empty() || same_arrangement(snapshot, local)) {
        return snapshot.to_vec();
    }
    local.to_vec()
}

/// A device of the user's `rgb.devices`.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Index in the user's `rgb.devices`.
    pub index: usize,
    /// Its table as written in the file.
    pub table: Table,
    /// The device with the defaults of missing values.
    pub device: RgbDevice,
    /// How it is placed.
    pub placement: Placement,
}

impl Item {
    /// The device `index` of the user's list (`None` if the table is not a valid device; the
    /// problems list reports it).
    #[must_use]
    pub fn new(index: usize, value: &Value) -> Option<Self> {
        let table = value.as_table()?.clone();
        let device: RgbDevice = Value::Table(table.clone()).try_into().ok()?;
        let placement = Placement::from_device(&device);
        Some(Self { index, table, device, placement })
    }

    /// Placed on the desktop canvas (`position`), not in canvas coordinates.
    #[must_use]
    pub fn on_desktop(&self) -> bool {
        self.placement.desktop
    }

    /// The rectangle in desktop pixels (before the rotation); canvas coordinates map onto
    /// `legacy`.
    #[must_use]
    pub fn rect(&self, legacy: &DesktopRect) -> DesktopRect {
        self.placement.desktop_rect(legacy)
    }

    /// Clockwise rotation in degrees.
    #[must_use]
    pub fn rotation(&self) -> f32 {
        self.placement.rotation
    }
}

/// The devices of the user's list that parse.
#[must_use]
pub fn items(own: &[Value]) -> Vec<Item> {
    own.iter().enumerate().filter_map(|(i, v)| Item::new(i, v)).collect()
}

/// A device as the running FX service reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveDevice {
    /// Its name.
    pub name: String,
    /// Its backend.
    pub backend: RgbBackend,
    /// `connected`, `connecting`, `failed` or `disabled`.
    pub state: String,
    /// The LED count, once known.
    pub led_count: Option<usize>,
    /// The geometry the device reports (`layout = "auto"`), once connected.
    pub geometry: Option<AutoGeometry>,
    /// The last error.
    pub error: Option<String>,
    /// An OpenRGB controller added automatically: the controller's name as OpenRGB reports it
    /// (`name` adds ` #2`, ` #3` … for identical controllers). `None` for configured devices.
    pub controller: Option<String>,
    /// The kind of problem `error` describes (and so where its cause lies).
    pub problem: Option<Problem>,
    /// Since when the state holds, the last frame, the attempts and the next one.
    pub activity: Activity,
}

impl LiveDevice {
    /// The status as `tessera-rgb` reports it (for [`DeviceStatus::summary`]).
    #[must_use]
    pub fn status(&self) -> DeviceStatus {
        DeviceStatus {
            name: self.name.clone(),
            backend: self.backend,
            state: serde_json::from_value(serde_json::Value::String(self.state.clone()))
                .unwrap_or(ConnectionState::Connecting),
            led_count: self.led_count.and_then(|n| u32::try_from(n).ok()),
            error: self.error.clone(),
            controller: self.controller.clone(),
            problem: self.problem,
            activity: self.activity,
        }
    }

    /// The status in words at `now` (ms since the Unix epoch).
    #[must_use]
    pub fn summary(&self, now: u64) -> Summary {
        self.status().summary(now)
    }

    /// Whether "Retry now" makes sense: the device has a connection (its status has a time,
    /// unlike a device left out for its configuration) that failed or has a problem.
    #[must_use]
    pub fn can_retry(&self) -> bool {
        self.activity.since.is_some()
            && match self.state.as_str() {
                "failed" => true,
                "connected" => self.problem.is_some() || self.error.is_some(),
                _ => false,
            }
    }
}

/// The canvas image of the FX service (8-bit RGB, row by row).
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasImage {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
}

impl CanvasImage {
    /// An image from hexadecimal RGB text (`None` if it does not match the size).
    #[must_use]
    pub fn from_hex(width: usize, height: usize, hex: &str) -> Option<Self> {
        let digit = |c: u8| char::from(c).to_digit(16);
        let bytes: Option<Vec<u8>> =
            hex.as_bytes().chunks(2).map(|p| u8::try_from(digit(p[0])? * 16 + digit(*p.get(1)?)?).ok()).collect();
        let bytes = bytes?;
        if width == 0 || height == 0 || bytes.len() != width.checked_mul(height)?.checked_mul(3)? {
            return None;
        }
        Some(Self { width, height, pixels: bytes.chunks(3).map(|c| [c[0], c[1], c[2]]).collect() })
    }

    /// Width and height in pixels.
    #[must_use]
    pub const fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }

    /// The pixels as 8-bit RGB bytes, row by row.
    #[must_use]
    pub fn rgb_bytes(&self) -> Vec<u8> {
        self.pixels.iter().flatten().copied().collect()
    }

    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let p = self.pixels[y.min(self.height - 1) * self.width + x.min(self.width - 1)];
        p.map(f32::from)
    }

    /// The colour at canvas position `u` (`0..=1`), filtered bilinearly like the FX service
    /// samples it.
    #[must_use]
    pub fn sample(&self, u: [f32; 2]) -> [u8; 3] {
        let unit = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let fx = (unit(u[0]) * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let fy = (unit(u[1]) * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        let top = lerp(self.at(x0, y0), self.at(x0 + 1, y0), tx);
        let bottom = lerp(self.at(x0, y0 + 1), self.at(x0 + 1, y0 + 1), tx);
        lerp(top, bottom, ty).map(|c| c.round().clamp(0.0, 255.0) as u8)
    }
}

/// What the running FX service tells the editor (`rgb-preview`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveData {
    /// The monitors in the window manager's order.
    pub monitors: Vec<Monitor>,
    /// The monitor whose wallpaper or picture is sampled.
    pub sample_monitor: Option<usize>,
    /// Where the canvas lies on the desktop.
    pub frame: Option<CanvasFrame>,
    /// The last canvas image (`None` while the LEDs are off or RGB is disabled).
    pub image: Option<CanvasImage>,
    /// The devices, configured ones first.
    pub devices: Vec<LiveDevice>,
}

impl LiveData {
    /// Reads the answer of `rgb-preview`.
    ///
    /// # Errors
    ///
    /// If the answer has not the expected shape.
    pub fn from_json(v: &serde_json::Value) -> Result<Self, String> {
        let monitors = v["monitors"]
            .as_array()
            .ok_or("the answer has no monitor list")?
            .iter()
            .filter_map(|m| {
                let r: Vec<i32> = m["rect"]
                    .as_array()?
                    .iter()
                    .filter_map(|x| x.as_i64().and_then(|x| i32::try_from(x).ok()))
                    .collect();
                let [x, y, w, h] = r[..] else { return None };
                Some(Monitor {
                    index: usize::try_from(m["index"].as_u64()?).ok()?,
                    id: m["id"].as_str().unwrap_or_default().to_owned(),
                    name: m["name"].as_str().unwrap_or_default().to_owned(),
                    rect: DesktopRect::from_rect(&tessera_core::Rect::new(x, y, w, h)),
                    primary: m["primary"].as_bool().unwrap_or(false),
                })
            })
            .collect();
        let frame = serde_json::from_value(v["frame"].clone()).ok();
        let image = v["image"].as_object().and_then(|i| {
            let size = |k: &str| i.get(k).and_then(serde_json::Value::as_u64).and_then(|n| usize::try_from(n).ok());
            CanvasImage::from_hex(size("width")?, size("height")?, i.get("rgb")?.as_str()?)
        });
        let devices = v["devices"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|d| {
                        Some(LiveDevice {
                            name: d["name"].as_str()?.to_owned(),
                            backend: serde_json::from_value(d["backend"].clone()).ok()?,
                            state: d["state"].as_str().unwrap_or_default().to_owned(),
                            led_count: d["led_count"].as_u64().and_then(|n| usize::try_from(n).ok()),
                            geometry: serde_json::from_value(d["geometry"].clone()).ok(),
                            error: d["error"].as_str().map(str::to_owned),
                            controller: d["controller"].as_str().map(str::to_owned),
                            problem: serde_json::from_value(d["problem"].clone()).unwrap_or(None),
                            activity: serde_json::from_value(d.clone()).unwrap_or_default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let sample_monitor = v["sample_monitor"].as_u64().and_then(|n| usize::try_from(n).ok());
        Ok(Self { monitors, sample_monitor, frame, image, devices })
    }

    /// What the FX service reports about a configured device (matched by name and backend, as
    /// `tesserac fx devices` does).
    #[must_use]
    pub fn device(&self, name: &str, backend: RgbBackend) -> Option<&LiveDevice> {
        self.devices.iter().find(|d| d.name == name && d.backend == backend)
    }

    /// The colour the FX service would give an LED at desktop position `p` (`None` without an
    /// image).
    #[must_use]
    pub fn color_at(&self, p: [f32; 2]) -> Option<[u8; 3]> {
        Some(self.image.as_ref()?.sample(self.frame.as_ref()?.sample_point(p)))
    }
}

/// The result of asking the FX service (on the worker thread).
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched {
    /// What the FX service reported, or why it could not be asked.
    pub live: Result<LiveData, String>,
    /// The monitors as the settings app finds them itself, when the FX service did not report
    /// any.
    pub local_monitors: Vec<Monitor>,
}

impl Fetched {
    /// Asks the FX service; without an answer the monitors are enumerated here. Blocks (worker
    /// thread only).
    #[must_use]
    pub fn fetch() -> Self {
        let live = crate::backend::ipc::rgb_preview().map_err(|e| e.to_string()).and_then(|v| LiveData::from_json(&v));
        let local_monitors = if live.as_ref().is_ok_and(|l| !l.monitors.is_empty()) {
            Vec::new()
        } else {
            order_monitors(
                tessera_common::display::monitors().into_iter().map(|m| (m.id, m.name, m.rect, m.primary)).collect(),
            )
        };
        Self { live, local_monitors }
    }
}

/// The controllers the FX service found by itself (OpenRGB controllers added automatically)
/// that no device of the file describes: they can be placed as new devices.
///
/// Only entries the FX service reports as added automatically (with their `controller`) are
/// offered: never a configured device (listed under its own name, whatever its `match`), nor a
/// controller left out because a native backend drives the device. A device of the file the FX
/// service has not applied yet (not listed under its name) takes a controller as `tessera-rgb`
/// binds them, so that entry is not offered: with a `match` "Name #k" (made from the entry
/// listed so) exactly that one, otherwise the first free one whose name contains its `match`
/// (or its name), after the devices with "Name #k".
#[must_use]
pub fn found_controllers<'a>(live: &'a LiveData, items: &[Item]) -> Vec<&'a LiveDevice> {
    let applied = |name: &str| {
        live.devices.iter().any(|d| d.backend == RgbBackend::Openrgb && d.controller.is_none() && d.name == name)
    };
    let pending: Vec<String> = items
        .iter()
        .filter(|i| i.device.backend == RgbBackend::Openrgb && i.device.enabled && !applied(&i.device.name))
        .map(|i| openrgb_names::device_matcher(&i.device))
        .filter(|m| !m.is_empty())
        .collect();
    // The entries added automatically: the controller's name (compared trimmed, in lower case)
    // and the entry's place among the controllers of that name ("Name #2" is the second).
    let entries: Vec<(&LiveDevice, String, usize)> = live
        .devices
        .iter()
        .filter(|d| d.backend == RgbBackend::Openrgb)
        .filter_map(|d| {
            let controller = d.controller.as_deref()?;
            Some((d, openrgb_names::name_key(controller), openrgb_names::listed_copy(&d.name, controller)))
        })
        .collect();
    let mut taken = vec![false; entries.len()];
    let mut plain = Vec::new();
    for m in &pending {
        // The rule of `tessera-rgb` ("Name #k" picks the k-th "Name" only if no controller's name
        // contains the whole text), applied to the controllers known here: the ones added
        // automatically (the controllers of configured devices are not reported by name).
        match openrgb_names::picked_copy(m, entries.iter().map(|e| e.1.as_str())) {
            Some((base, k)) => {
                if let Some(i) = entries.iter().position(|e| e.1 == base && e.2 == k) {
                    taken[i] = true;
                }
            }
            None => plain.push(m),
        }
    }
    for m in plain {
        if let Some(i) = (0..entries.len()).find(|&i| !taken[i] && entries[i].1.contains(m.as_str())) {
            taken[i] = true;
        }
    }
    entries.iter().zip(taken).filter(|(_, t)| !t).map(|(e, _)| e.0).collect()
}

/// `name`, or with a number appended if a device of `items` is already called that.
#[must_use]
pub fn unique_name(name: &str, items: &[Item]) -> String {
    let taken = |n: &str| items.iter().any(|i| i.device.name == n);
    if !taken(name) {
        return name.to_owned();
    }
    (2..).map(|k| format!("{name} {k}")).find(|n| !taken(n)).unwrap_or_else(|| name.to_owned())
}

/// The monitor a device is on (the one containing its centre, or else the nearest one), and
/// the offset of the device's top-left corner from that monitor's top-left corner.
#[must_use]
pub fn monitor_of<'a>(monitors: &'a [Monitor], rect: &DesktopRect) -> Option<(&'a Monitor, [f32; 2])> {
    let c = rect.center();
    let m = monitors
        .iter()
        .find(|m| m.rect.contains(c))
        .or_else(|| monitors.iter().min_by(|a, b| a.rect.distance_squared(c).total_cmp(&b.rect.distance_squared(c))))?;
    Some((m, [rect.x - m.rect.x, rect.y - m.rect.y]))
}

/// The LED positions of a device in desktop pixels: the LED count and geometry the device
/// reports when it is connected, otherwise its configured count (or a few LEDs) along its
/// layout.
#[must_use]
pub fn led_points(item: &Item, live: Option<&LiveDevice>, legacy: &DesktopRect) -> Vec<[f32; 2]> {
    let count = live.and_then(|l| l.led_count).unwrap_or_else(|| rgb_layout::preview_led_count(&item.device));
    let geometry = live.and_then(|l| l.geometry.clone()).unwrap_or_default();
    rgb_layout::desktop_positions(&item.placement, count.min(10_000), &geometry, legacy)
}

/// Zoom and pan of the canvas: a desktop point `p` is drawn at
/// `origin + (p - offset) * scale` (in points of the window).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The desktop point at the top-left corner of the canvas.
    pub offset: [f32; 2],
    /// Points per desktop pixel.
    pub scale: f32,
}

/// Zoom limits (points per desktop pixel).
pub const MIN_SCALE: f32 = 0.005;
/// See [`MIN_SCALE`].
pub const MAX_SCALE: f32 = 4.0;

impl Default for View {
    fn default() -> Self {
        Self { offset: [0.0, 0.0], scale: 0.1 }
    }
}

impl View {
    /// The view that shows all of `bounds` in a canvas of `size` points with `margin` points
    /// around it, centred.
    #[must_use]
    pub fn fit(bounds: DesktopRect, size: [f32; 2], margin: f32) -> Self {
        if bounds.is_empty() || size[0] <= 2.0 * margin || size[1] <= 2.0 * margin {
            return Self::default();
        }
        let scale = ((size[0] - 2.0 * margin) / bounds.width)
            .min((size[1] - 2.0 * margin) / bounds.height)
            .clamp(MIN_SCALE, MAX_SCALE);
        let [cx, cy] = bounds.center();
        Self { offset: [cx - size[0] / 2.0 / scale, cy - size[1] / 2.0 / scale], scale }
    }

    /// Where desktop point `p` is drawn, for a canvas whose top-left corner is at `origin`.
    #[must_use]
    pub fn to_screen(&self, origin: [f32; 2], p: [f32; 2]) -> [f32; 2] {
        [origin[0] + (p[0] - self.offset[0]) * self.scale, origin[1] + (p[1] - self.offset[1]) * self.scale]
    }

    /// The desktop point drawn at screen point `s`.
    #[must_use]
    pub fn to_desktop(&self, origin: [f32; 2], s: [f32; 2]) -> [f32; 2] {
        [self.offset[0] + (s[0] - origin[0]) / self.scale, self.offset[1] + (s[1] - origin[1]) / self.scale]
    }

    /// Zooms by `factor`, keeping the desktop point under screen point `at` in place.
    pub fn zoom_at(&mut self, origin: [f32; 2], at: [f32; 2], factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let anchor = self.to_desktop(origin, at);
        self.scale = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        self.offset = [anchor[0] - (at[0] - origin[0]) / self.scale, anchor[1] - (at[1] - origin[1]) / self.scale];
    }

    /// Moves the picture by `delta` screen points.
    pub fn pan(&mut self, delta: [f32; 2]) {
        self.offset = [self.offset[0] - delta[0] / self.scale, self.offset[1] - delta[1] / self.scale];
    }

    /// A length of `points` on the screen in desktop pixels.
    #[must_use]
    pub fn px(&self, points: f32) -> f32 {
        points / self.scale
    }
}

/// Everything the canvas should show at least: the monitors and the devices.
#[must_use]
pub fn content_bounds(monitors: &[Monitor], rects: &[(DesktopRect, f32)]) -> DesktopRect {
    let all = monitors.iter().map(|m| m.rect).chain(rects.iter().map(|(r, rot)| r.rotated_bounds(*rot)));
    DesktopRect::bounding_box(all).unwrap_or(FALLBACK_MONITOR)
}

/// The local axes of a rectangle turned by `rotation` degrees: its "right" and "down".
fn axes(rotation: f32) -> ([f32; 2], [f32; 2]) {
    let (sin, cos) = rotation.to_radians().sin_cos();
    ([cos, sin], [-sin, cos])
}

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

/// `p` in the frame of `rect` turned by `rotation` around its centre: offsets along its own
/// axes from its centre.
#[must_use]
pub fn local(rect: &DesktopRect, rotation: f32, p: [f32; 2]) -> [f32; 2] {
    let (u, v) = axes(rotation);
    let c = rect.center();
    let d = [p[0] - c[0], p[1] - c[1]];
    [dot(d, u), dot(d, v)]
}

/// Whether `p` lies on `rect` turned by `rotation` (with `tolerance` pixels around it).
#[must_use]
pub fn contains(rect: &DesktopRect, rotation: f32, p: [f32; 2], tolerance: f32) -> bool {
    let [x, y] = local(rect, rotation, p);
    x.abs() <= rect.width / 2.0 + tolerance && y.abs() <= rect.height / 2.0 + tolerance
}

/// Where the rotation handle of `rect` is: `distance` pixels above the middle of its top edge
/// (in its own frame).
#[must_use]
pub fn rotation_handle(rect: &DesktopRect, rotation: f32, distance: f32) -> [f32; 2] {
    let c = rect.center();
    rotate_point([c[0], rect.y - distance], c, rotation)
}

/// The corner of `rect` turned by `rotation` that is within `tolerance` pixels of `p` (0
/// top-left, 1 top-right, 2 bottom-right, 3 bottom-left of the unturned rectangle).
#[must_use]
pub fn corner_at(rect: &DesktopRect, rotation: f32, p: [f32; 2], tolerance: f32) -> Option<usize> {
    rect.rotated_corners(rotation).iter().position(|c| (c[0] - p[0]).hypot(c[1] - p[1]) <= tolerance)
}

/// The rectangle after dragging corner `corner` of `rect` (turned by `rotation`) to `p`: the
/// opposite corner stays where it is, the rotation is kept, and no side gets shorter than
/// [`MIN_SIDE`]. With `aspect` the proportions of `rect` are kept. With `grid` the sides are
/// rounded to multiples of it.
#[must_use]
pub fn resized(
    rect: &DesktopRect,
    rotation: f32,
    corner: usize,
    p: [f32; 2],
    aspect: bool,
    grid: Option<f32>,
) -> DesktopRect {
    let corners = rect.rotated_corners(rotation);
    let fixed = corners[(corner + 2) % 4];
    // From the fixed corner towards the dragged one, along the rectangle's own axes.
    let (sx, sy) = match corner % 4 {
        0 => (-1.0, -1.0),
        1 => (1.0, -1.0),
        2 => (1.0, 1.0),
        _ => (-1.0, 1.0),
    };
    let (u, v) = axes(rotation);
    let d = [p[0] - fixed[0], p[1] - fixed[1]];
    let mut w = (dot(d, u) * sx).max(MIN_SIDE);
    let mut h = (dot(d, v) * sy).max(MIN_SIDE);
    if aspect && rect.width > 0.0 && rect.height > 0.0 {
        let ratio = rect.width / rect.height;
        if w / ratio > h { h = w / ratio } else { w = h * ratio }
    }
    if let Some(g) = grid.filter(|g| *g > 0.0) {
        w = ((w / g).round() * g).max(MIN_SIDE);
        h = ((h / g).round() * g).max(MIN_SIDE);
    }
    let center = [fixed[0] + (u[0] * sx * w + v[0] * sy * h) / 2.0, fixed[1] + (u[1] * sx * w + v[1] * sy * h) / 2.0];
    DesktopRect::new(center[0] - w / 2.0, center[1] - h / 2.0, w, h)
}

/// The rotation (degrees, `-180..180`) that turns the top of a device at `center` towards `p`,
/// rounded to 0.1°. With `snap` it sticks to multiples of [`ROTATION_STEP`] within
/// [`ROTATION_SNAP`] degrees.
#[must_use]
pub fn rotation_towards(center: [f32; 2], p: [f32; 2], snap: bool) -> f32 {
    let (dx, dy) = (p[0] - center[0], p[1] - center[1]);
    if dx == 0.0 && dy == 0.0 {
        return 0.0;
    }
    // Clockwise from "up" (y points down).
    let mut deg = dx.atan2(-dy).to_degrees();
    if snap {
        let nearest = (deg / ROTATION_STEP).round() * ROTATION_STEP;
        if (deg - nearest).abs() <= ROTATION_SNAP {
            deg = nearest;
        }
    }
    let deg = (deg * 10.0).round() / 10.0;
    if deg <= -180.0 { deg + 360.0 } else { deg }
}

/// A line the canvas shows while something snaps to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// A vertical line at this x.
    Vertical(f32),
    /// A horizontal line at this y.
    Horizontal(f32),
}

/// What moving devices snap to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapTargets {
    /// Vertical lines (x): the left and right edges of monitors and other devices.
    pub xs: Vec<f32>,
    /// Horizontal lines (y): their top and bottom edges.
    pub ys: Vec<f32>,
}

impl SnapTargets {
    /// The edges of `rects` (the monitors and the devices that do not move).
    #[must_use]
    pub fn edges(rects: impl IntoIterator<Item = DesktopRect>) -> Self {
        let mut t = Self::default();
        for r in rects.into_iter().filter(|r| !r.is_empty()) {
            t.xs.extend([r.x, r.right()]);
            t.ys.extend([r.y, r.bottom()]);
        }
        t
    }
}

/// How far `bounds` (the bounding box of what moves) has to move to snap: an edge or the
/// centre within `threshold` pixels of a target line snaps to it (the nearest one wins);
/// otherwise, with `grid`, the top-left corner snaps to the grid. Per axis. Returns the shift and
/// the lines that were snapped to.
#[must_use]
pub fn snap_move(
    bounds: &DesktopRect,
    targets: &SnapTargets,
    threshold: f32,
    grid: Option<f32>,
) -> ([f32; 2], Vec<Guide>) {
    let axis = |lo: f32, hi: f32, lines: &[f32]| -> Option<(f32, f32)> {
        let mid = (lo + hi) / 2.0;
        lines
            .iter()
            .flat_map(|&t| [lo, mid, hi].map(|edge| (t - edge, t)))
            .filter(|(d, _)| d.abs() <= threshold)
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
    };
    let on_grid = |v: f32| grid.filter(|g| *g > 0.0).map_or(0.0, |g| (v / g).round() * g - v);
    let mut guides = Vec::new();
    let dx = match axis(bounds.x, bounds.right(), &targets.xs) {
        Some((d, line)) => {
            guides.push(Guide::Vertical(line));
            d
        }
        None => on_grid(bounds.x),
    };
    let dy = match axis(bounds.y, bounds.bottom(), &targets.ys) {
        Some((d, line)) => {
            guides.push(Guide::Horizontal(line));
            d
        }
        None => on_grid(bounds.y),
    };
    ([dx, dy], guides)
}

/// `rect` moved by `delta`, with snapping (see [`snap_move`]; the bounding box of the rectangle
/// turned by `rotation` snaps).
#[must_use]
pub fn moved(
    rect: &DesktopRect,
    rotation: f32,
    delta: [f32; 2],
    targets: &SnapTargets,
    threshold: f32,
    grid: Option<f32>,
) -> (DesktopRect, Vec<Guide>) {
    let shifted = DesktopRect::new(rect.x + delta[0], rect.y + delta[1], rect.width, rect.height);
    let ([sx, sy], guides) = snap_move(&shifted.rotated_bounds(rotation), targets, threshold, grid);
    (DesktopRect::new(shifted.x + sx, shifted.y + sy, shifted.width, shifted.height), guides)
}

/// One continuous edit of a device's table on the canvas (a drag: moving, resizing or turning
/// it). Every move of the pointer replaces the whole table of the device, `rgb.devices[index]`.
///
/// * It is an undo step of its own: [`DeviceEdit::begin`] ends the step that is still open, so
///   that arrow-key moves or a rotation typed in the inspector just before are not undone with
///   it (consecutive edits of the same value form one step).
/// * It only ever writes the device it started on: the settings app reloads the file by itself
///   when another program changed it while nothing is unsaved, which can happen during a drag
///   (the device back where it started). Then another device, or a changed one, may be at
///   `index`; [`DeviceEdit::write`] writes nothing and the edit is over.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceEdit {
    /// Index of the device in the user's `rgb.devices`.
    pub index: usize,
    /// Its table when the edit started; every new table is made from it.
    pub start: Table,
    /// The table this edit wrote last.
    written: Option<Table>,
}

impl DeviceEdit {
    /// Starts editing device `index` of the user's list, whose table is `start`; ends the open
    /// undo step of `doc`.
    #[must_use]
    pub fn begin(doc: &mut Document, index: usize, start: Table) -> Self {
        doc.end_edit();
        Self { index, start, written: None }
    }

    /// Whether device `index` of `list` in `doc` is still the device this edit started on: its
    /// table is the one at the start or the one this edit wrote last.
    #[must_use]
    pub fn is_current(&self, doc: &Document, list: &KeyPath) -> bool {
        let own = doc.own_items(list);
        let Some(Value::Table(now)) = own.get(self.index) else { return false };
        let same = |t: &Table| crate::value::same_table(t, now);
        same(&self.start) || self.written.as_ref().is_some_and(same)
    }

    /// Writes `table` as the device's table. Returns `Ok(false)` and writes nothing when the
    /// device at its index is no longer the one this edit started on (see
    /// [`is_current`](Self::is_current)): the edit is over.
    ///
    /// # Errors
    ///
    /// If `doc` refuses the value (a locked key).
    pub fn write(&mut self, doc: &mut Document, list: &KeyPath, table: Table) -> Result<bool, EditError> {
        if !self.is_current(doc, list) {
            return Ok(false);
        }
        doc.set(&list.index(self.index), Value::Table(table.clone()))?;
        self.written = Some(table);
        Ok(true)
    }
}

/// A desktop coordinate or size as written to the file: whole pixels.
fn pixels(v: f32) -> Value {
    Value::Integer(v.round() as i64)
}

/// An angle as written to the file: tenths of a degree, without `.0` for whole degrees.
fn degrees(v: f32) -> Value {
    let v = f64::from((v * 10.0).round()) / 10.0;
    if v.fract() == 0.0 { Value::Integer(v as i64) } else { Value::Float(v) }
}

/// The table of a device placed on the desktop at `rect` (desktop pixels) turned by
/// `rotation`: `position` and `size` set, canvas coordinates removed (they no longer apply),
/// everything else kept.
#[must_use]
pub fn placed_table(table: &Table, rect: &DesktopRect, rotation: f32) -> Table {
    let mut t = table.clone();
    for key in ["x", "y", "width", "height"] {
        t.remove(key);
    }
    t.insert("position".into(), Value::Array(vec![pixels(rect.x), pixels(rect.y)]));
    t.insert("size".into(), Value::Array(vec![pixels(rect.width.max(1.0)), pixels(rect.height.max(1.0))]));
    if (rotation * 10.0).round() == 0.0 {
        t.remove("rotation");
    } else {
        t.insert("rotation".into(), degrees(rotation));
    }
    t
}

/// The table of a device taken off the desktop canvas: without `position` and `size`, so it
/// uses canvas coordinates again.
#[must_use]
pub fn unplaced_table(table: &Table) -> Table {
    let mut t = table.clone();
    t.remove("position");
    t.remove("size");
    t
}

/// The rectangle a device gets when it is placed with its centre at `center`: its default shape
/// ([`rgb_layout::default_size`]), as large relative to the monitor nearest to `center` as the
/// real device is to a monitor.
#[must_use]
pub fn default_rect(
    backend: RgbBackend,
    razer: Option<RazerDevice>,
    center: [f32; 2],
    monitors: &[Monitor],
) -> DesktopRect {
    let height = monitors
        .iter()
        .min_by(|a, b| a.rect.distance_squared(center).total_cmp(&b.rect.distance_squared(center)))
        .map_or(FALLBACK_MONITOR.height, |m| m.rect.height.min(m.rect.width));
    let [w, h] = rgb_layout::default_size(backend, razer).map(|f| (f * height).round().max(MIN_SIDE));
    DesktopRect::new((center[0] - w / 2.0).round(), (center[1] - h / 2.0).round(), w, h)
}

/// A new device for a controller the FX service found by itself (an OpenRGB controller that no
/// device of the file uses, listed as `name`), placed at `rect`. If a device already has its
/// name (a second identical RAM stick), the new one gets a number. Whenever the new name is not
/// the listed one, and always for "Name #k" (how the FX service lists the k-th of several
/// identical controllers), the device gets `match = name`: "Name #k" binds exactly the k-th
/// controller called "Name", whichever identical controller is placed first.
#[must_use]
pub fn new_device(name: &str, backend: RgbBackend, rect: &DesktopRect, items: &[Item]) -> Table {
    let mut t = Table::new();
    let unique = unique_name(name, items);
    t.insert("name".into(), Value::String(unique.clone()));
    let copy = backend == RgbBackend::Openrgb && openrgb_names::copy_number(name).is_some();
    let backend = serde_json::to_value(backend).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    t.insert("backend".into(), Value::String(backend));
    if unique != name || copy {
        t.insert("match".into(), Value::String(name.to_owned()));
    }
    placed_table(&t, rect, 0.0)
}

/// A device added on the Lighting tab ("Add device"): `name` (the backend's name when it is
/// empty, with a number if a device already has it) and `backend`; its other fields keep their
/// defaults until they are set, and it is not on the desktop canvas yet.
#[must_use]
pub fn configured_device(name: &str, backend: RgbBackend, items: &[Item]) -> Table {
    let name = name.trim();
    let name = if name.is_empty() { backend.label() } else { name };
    let mut t = Table::new();
    t.insert("name".into(), Value::String(unique_name(name, items)));
    t.insert("backend".into(), Value::String(backend.name().to_owned()));
    t
}

/// A copy of a device for another zone of the same controller (or, with OpenRGB, another
/// identical controller): a new name, placed a little lower if it is on the desktop. An OpenRGB
/// device keeps matching the same controller (its old name becomes its `match`, which defaults
/// to the name); the keys of other backends stay as they are.
#[must_use]
pub fn duplicate(item: &Item, items: &[Item], legacy: &DesktopRect) -> Table {
    let mut t = item.table.clone();
    t.insert("name".into(), Value::String(unique_name(&item.device.name, items)));
    if item.device.backend == RgbBackend::Openrgb && !t.contains_key("match") {
        t.insert("match".into(), Value::String(item.device.name.clone()));
    }
    if item.on_desktop() {
        let r = item.rect(legacy);
        let shifted = DesktopRect::new(r.x, r.y + r.height.max(MIN_SIDE) + 20.0, r.width, r.height);
        t = placed_table(&t, &shifted, item.rotation());
    }
    t
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::document::Document;
    use crate::keypath::KeyPath;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    fn rect_close(a: &DesktopRect, b: &DesktopRect) -> bool {
        close([a.x, a.y], [b.x, b.y]) && close([a.width, a.height], [b.width, b.height])
    }

    fn table(text: &str) -> Table {
        toml::from_str(text).unwrap()
    }

    fn monitors() -> Vec<Monitor> {
        order_monitors(vec![
            ("B".into(), "Portrait".into(), tessera_core::Rect::new(2560, -560, 1440, 2560), false),
            ("A".into(), "Primary".into(), tessera_core::Rect::new(0, 0, 2560, 1440), true),
            ("C".into(), "Left".into(), tessera_core::Rect::new(-1920, 300, 1920, 1080), false),
        ])
    }

    #[test]
    fn monitors_are_ordered_by_position_and_frame_canvas_coordinates() {
        let m = monitors();
        let names: Vec<&str> = m.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Left", "Primary", "Portrait"]);
        assert_eq!(m[0].rect, DesktopRect::new(-1920.0, 300.0, 1920.0, 1080.0), "negative coordinates");
        assert_eq!(legacy_rect(&m, 1), m[1].rect);
        assert_eq!(legacy_rect(&m, 9), m[0].rect, "a missing sampled monitor: the first one");
        assert_eq!(legacy_rect(&[], 0), FALLBACK_MONITOR);
    }

    #[test]
    fn views_map_both_ways_and_zoom_around_the_pointer() {
        let bounds = content_bounds(&monitors(), &[]);
        assert_eq!(bounds, DesktopRect::new(-1920.0, -560.0, 5920.0, 2560.0));
        let view = View::fit(bounds, [800.0, 400.0], 20.0);
        // The whole arrangement fits: its corners are inside the canvas.
        let origin = [100.0, 50.0];
        let tl = view.to_screen(origin, [bounds.x, bounds.y]);
        let br = view.to_screen(origin, [bounds.right(), bounds.bottom()]);
        assert!(tl[0] >= 119.9 && tl[1] >= 69.9 && br[0] <= 880.1 && br[1] <= 430.1, "{tl:?} {br:?}");
        assert!(close(view.to_desktop(origin, view.to_screen(origin, [-300.0, 700.0])), [-300.0, 700.0]));
        // Zooming keeps the point under the pointer in place.
        let mut zoomed = view;
        let at = [400.0, 200.0];
        let before = zoomed.to_desktop(origin, at);
        zoomed.zoom_at(origin, at, 2.0);
        assert!((zoomed.scale - 2.0 * view.scale).abs() < 1e-6);
        assert!(close(zoomed.to_desktop(origin, at), before));
        zoomed.zoom_at(origin, at, 1e9);
        assert_eq!(zoomed.scale, MAX_SCALE);
        // Panning moves the picture with the pointer.
        let mut panned = view;
        panned.pan([10.0, -20.0]);
        assert!(close(panned.to_screen(origin, [0.0, 0.0]), {
            let s = view.to_screen(origin, [0.0, 0.0]);
            [s[0] + 10.0, s[1] - 20.0]
        }));
        assert_eq!(View::fit(DesktopRect::default(), [800.0, 400.0], 20.0), View::default());
    }

    #[test]
    fn hit_tests_follow_the_rotation() {
        let r = DesktopRect::new(0.0, 0.0, 200.0, 20.0);
        assert!(contains(&r, 0.0, [150.0, 10.0], 0.0));
        assert!(!contains(&r, 0.0, [100.0, 60.0], 0.0));
        // Turned upright, the strip covers x 90..110, y -90..110.
        assert!(contains(&r, 90.0, [100.0, 60.0], 0.0));
        assert!(!contains(&r, 90.0, [150.0, 10.0], 0.0));
        assert!(contains(&r, 90.0, [112.0, 60.0], 3.0), "tolerance");
        assert_eq!(corner_at(&r, 0.0, [199.0, 21.0], 3.0), Some(2));
        assert_eq!(corner_at(&r, 90.0, [110.0, -90.0], 3.0), Some(0), "the top-left corner turned to the top right");
        assert_eq!(corner_at(&r, 0.0, [100.0, 10.0], 3.0), None);
        let handle = rotation_handle(&r, 90.0, 30.0);
        assert!(close(handle, [140.0, 10.0]), "{handle:?}");
    }

    #[test]
    fn resizing_keeps_the_opposite_corner() {
        let r = DesktopRect::new(100.0, 100.0, 200.0, 100.0);
        // Dragging the bottom-right corner.
        assert!(rect_close(
            &resized(&r, 0.0, 2, [350.0, 260.0], false, None),
            &DesktopRect::new(100.0, 100.0, 250.0, 160.0)
        ));
        // The top-left corner past the opposite one: the sides do not get shorter than the minimum.
        let tiny = resized(&r, 0.0, 0, [500.0, 500.0], false, None);
        assert!(rect_close(&tiny, &DesktopRect::new(300.0 - MIN_SIDE, 200.0 - MIN_SIDE, MIN_SIDE, MIN_SIDE)));
        // Proportions and the grid.
        assert!(rect_close(
            &resized(&r, 0.0, 2, [500.0, 150.0], true, None),
            &DesktopRect::new(100.0, 100.0, 400.0, 200.0)
        ));
        assert!(rect_close(
            &resized(&r, 0.0, 2, [333.0, 191.0], false, Some(20.0)),
            &DesktopRect::new(100.0, 100.0, 240.0, 100.0)
        ));
        // A rectangle turned by 90 degrees: its bottom-right corner is at the bottom left on
        // screen; the top-left corner (now top right, at 250, 50) stays.
        let turned = resized(&r, 90.0, 2, [150.0, 350.0], false, None);
        let fixed_before = r.rotated_corners(90.0)[0];
        let fixed_after = turned.rotated_corners(90.0)[0];
        assert!(close(fixed_before, fixed_after), "{fixed_before:?} {fixed_after:?}");
        assert!(close([turned.width, turned.height], [300.0, 100.0]), "{turned:?}");
    }

    #[test]
    fn rotation_follows_the_handle_and_snaps() {
        let c = [0.0, 0.0];
        assert_eq!(rotation_towards(c, [0.0, -10.0], false), 0.0, "up");
        assert_eq!(rotation_towards(c, [10.0, 0.0], false), 90.0, "right: clockwise");
        assert_eq!(rotation_towards(c, [0.0, 10.0], false), 180.0);
        assert_eq!(rotation_towards(c, [-10.0, 0.0], false), -90.0);
        let near_45 = [10.0, -10.5];
        assert!((rotation_towards(c, near_45, false) - 43.6).abs() < 0.05);
        assert_eq!(rotation_towards(c, near_45, true), 45.0, "snaps within 3 degrees");
        assert!((rotation_towards(c, [10.0, -14.0], true) - 35.5).abs() < 0.05, "free between the steps");
        assert_eq!(rotation_towards(c, c, true), 0.0);
    }

    #[test]
    fn moving_snaps_to_monitor_edges_then_to_the_grid() {
        let m = monitors();
        let targets = SnapTargets::edges(m.iter().map(|m| m.rect));
        // A keyboard dragged to 7 px right of the primary monitor's left edge snaps onto it.
        let kb = DesktopRect::new(500.0, 1700.0, 1200.0, 400.0);
        let (r, guides) = moved(&kb, 0.0, [-493.0, 3.0], &targets, 10.0, Some(20.0));
        assert_eq!((r.x, r.y), (0.0, 1700.0), "x snaps to the edge, y to the grid");
        assert_eq!(guides, [Guide::Vertical(0.0)]);
        // Its centre snaps too: it lines up with the edge between two monitors.
        let (r, guides) = moved(&kb, 0.0, [1464.0, 0.0], &targets, 10.0, None);
        assert_eq!(r.x + r.width / 2.0, 2560.0);
        assert_eq!(guides, [Guide::Vertical(2560.0)]);
        // Without targets nearby and without a grid nothing changes.
        let (r, guides) = moved(&kb, 0.0, [33.3, 44.4], &SnapTargets::default(), 10.0, None);
        assert!(rect_close(&r, &DesktopRect::new(533.3, 1744.4, 1200.0, 400.0)) && guides.is_empty());
        // A rotated device snaps with its bounding box: a 200 x 20 strip turned upright covers
        // y 10..210; moved so that its top is 6 px below the primary monitor's top, it snaps.
        let strip = DesktopRect::new(0.0, 100.0, 200.0, 20.0);
        let (r, _) = moved(&strip, 90.0, [50.0, -4.0], &targets, 10.0, None);
        assert!((r.rotated_bounds(90.0).y - 0.0).abs() < 0.01, "{:?}", r.rotated_bounds(90.0));
    }

    #[test]
    fn tables_switch_between_canvas_and_desktop_coordinates() {
        let t = table(
            "name = \"Strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nx = 0.1\ny = 0.9\nwidth = 0.8\nheight = 0.05\nrotation = 0\nreverse = true\n",
        );
        let placed = placed_table(&t, &DesktopRect::new(-12.4, 1500.6, 1999.6, 30.2), 0.04);
        assert!(["x", "y", "width", "height", "rotation"].iter().all(|k| !placed.contains_key(*k)), "{placed:?}");
        assert_eq!(placed["position"], Value::Array(vec![Value::Integer(-12), Value::Integer(1501)]));
        assert_eq!(placed["size"], Value::Array(vec![Value::Integer(2000), Value::Integer(30)]));
        assert_eq!(placed["reverse"], Value::Boolean(true), "everything else is kept");
        let turned = placed_table(&t, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), 22.53);
        assert_eq!(turned["rotation"], Value::Float(22.5));
        assert_eq!(placed_table(&t, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), -90.0)["rotation"], Value::Integer(-90));
        // The placed table is a valid device placed on the desktop.
        let item = Item::new(0, &Value::Table(placed.clone())).unwrap();
        assert!(item.on_desktop());
        assert_eq!(item.rect(&FALLBACK_MONITOR), DesktopRect::new(-12.0, 1501.0, 2000.0, 30.0));
        let back = unplaced_table(&placed);
        assert!(!back.contains_key("position") && !back.contains_key("size"));
        assert!(!Item::new(0, &Value::Table(back)).unwrap().on_desktop());
        // A controller found by the FX service becomes a new device.
        let new = new_device("Corsair H115i", RgbBackend::Openrgb, &DesktopRect::new(1.0, 2.0, 3.0, 4.0), &[]);
        assert_eq!(new["backend"], Value::String("openrgb".into()));
        assert_eq!(new["name"], Value::String("Corsair H115i".into()));
        assert!(!new.contains_key("match"));
        assert!(Item::new(0, &Value::Table(new)).is_some());
    }

    /// OpenRGB serves several devices per connection, and one controller can be split into its
    /// zones: each becomes a device of its own that is placed on its own.
    #[test]
    fn openrgb_controllers_and_zones_are_placed_one_by_one() {
        // A configured device (`controller` = None) or one added automatically, as `tessera-rgb`
        // lists them.
        let device = |name: &str, controller: Option<&str>| LiveDevice {
            name: name.into(),
            backend: RgbBackend::Openrgb,
            state: "connected".into(),
            led_count: Some(10),
            geometry: None,
            error: None,
            controller: controller.map(str::to_owned),
            problem: None,
            activity: tessera_rgb::Activity::default(),
        };
        // Two identical RAM sticks: the first is configured, the second is still added
        // automatically, listed as "… #2" (its place among the controllers of that name).
        let ram = "G.Skill Trident Z Neo";
        let ram2 = format!("{ram} #2");
        let gpu = "Gigabyte RTX 2070 SUPER";
        let live = LiveData {
            devices: vec![device(ram, None), device(gpu, Some(gpu)), device(&ram2, Some(ram))],
            ..LiveData::default()
        };
        let configured = items(&[Value::Table(table(&format!("name = \"{ram}\"\nbackend = \"openrgb\"\n")))]);
        let found: Vec<&str> = found_controllers(&live, &configured).iter().map(|d| d.name.as_str()).collect();
        assert_eq!(found, ["Gigabyte RTX 2070 SUPER", ram2.as_str()], "the second stick is offered as well");
        // Placing it gives a device that picks exactly that stick (P12v2-N2).
        let second = new_device(&ram2, RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &configured);
        assert_eq!(second["name"], Value::String(ram2.clone()));
        assert_eq!(second["match"], Value::String(ram2.clone()));
        let mut all = configured.clone();
        all.push(Item::new(1, &Value::Table(second)).unwrap());
        assert_eq!(
            found_controllers(&live, &all).iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            [gpu],
            "both sticks are configured now"
        );
        assert_eq!(unique_name(ram, &all), format!("{ram} 2"));
        // A name that is taken gets a number; `match` stays the listed name.
        let again = new_device(&ram2, RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &all);
        assert_eq!((again["name"].as_str(), again["match"].as_str()), (Some(&*format!("{ram2} 2")), Some(&*ram2)));
        let first = new_device(ram, RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &configured);
        assert_eq!((first["name"].as_str(), first["match"].as_str()), (Some(&*format!("{ram} 2")), Some(ram)));
        // Only "Name #k" gets a `match` for its number.
        for (listed, copy) in
            [("Strip #12", true), ("Strip #a", false), ("#2", false), (" #3", false), ("Strip #0", false)]
        {
            let made = new_device(listed, RgbBackend::Openrgb, &DesktopRect::new(0.0, 0.0, 10.0, 10.0), &[]);
            assert_eq!(made.get("match").and_then(Value::as_str), copy.then_some(listed), "{listed:?}");
        }
        // The graphics card split into two zones: a copy with another name and the same match.
        let gpu = Item::new(
            0,
            &Value::Table(table(
                "name = \"GPU\"\nbackend = \"openrgb\"\nmatch = \"rtx 2070\"\nzone = \"Logo\"\nposition = [100, 200]\nsize = [300, 40]\n",
            )),
        )
        .unwrap();
        let copy = duplicate(&gpu, std::slice::from_ref(&gpu), &FALLBACK_MONITOR);
        assert_eq!(copy["name"], Value::String("GPU 2".into()));
        assert_eq!((copy["match"].as_str(), copy["zone"].as_str()), (Some("rtx 2070"), Some("Logo")));
        assert_eq!(
            copy["position"],
            Value::Array(vec![Value::Integer(100), Value::Integer(260)]),
            "placed below the original"
        );
        let plain = Item::new(0, &Value::Table(table("name = \"Ram\"\nbackend = \"openrgb\"\n"))).unwrap();
        let copy = duplicate(&plain, std::slice::from_ref(&plain), &FALLBACK_MONITOR);
        assert_eq!((copy["name"].as_str(), copy["match"].as_str()), (Some("Ram 2"), Some("Ram")));
        assert!(!copy.contains_key("position"));
        // A zone of a mainboard driven natively: the copy gets a new name and nothing else.
        let header = Item::new(
            0,
            &Value::Table(table(
                "name = \"Board\"\nbackend = \"gigabyte-fusion2\"\nzone = \"D_LED1\"\nled_count = 30\n\
                 position = [0, 0]\nsize = [600, 20]\n",
            )),
        )
        .unwrap();
        let copy = duplicate(&header, std::slice::from_ref(&header), &FALLBACK_MONITOR);
        assert_eq!((copy["name"].as_str(), copy["zone"].as_str()), (Some("Board 2"), Some("D_LED1")));
        assert!(!copy.contains_key("match"), "only OpenRGB matches controllers by name");
    }

    #[test]
    fn canvas_coordinates_are_shown_on_the_sampled_monitor() {
        let m = monitors();
        let item = Item::new(
            0,
            &Value::Table(table("name = \"s\"\nbackend = \"wled\"\nx = 0.5\ny = 0.5\nwidth = 0.25\nheight = 0.5\n")),
        )
        .unwrap();
        assert!(!item.on_desktop());
        let legacy = legacy_rect(&m, 1);
        assert_eq!(item.rect(&legacy), DesktopRect::new(1280.0, 720.0, 640.0, 720.0));
        // Not connected: eight LEDs along the default layout (a line through the middle).
        let leds = led_points(&item, None, &legacy);
        assert_eq!(leds.len(), 8);
        assert!(close(leds[0], [1280.0 + 40.0, 1080.0]));
        // Connected: the count and geometry the device reports.
        let live = LiveDevice {
            name: "s".into(),
            backend: RgbBackend::Wled,
            state: "connected".into(),
            led_count: Some(4),
            geometry: Some(AutoGeometry::grid(2, 2)),
            error: None,
            controller: None,
            problem: None,
            activity: tessera_rgb::Activity::default(),
        };
        let leds = led_points(&item, Some(&live), &legacy);
        assert_eq!(leds.len(), 4);
        assert!(close(leds[3], [1280.0 + 480.0, 720.0 + 540.0]), "{leds:?}");
        // Invalid tables are left out.
        assert!(Item::new(0, &Value::String("x".into())).is_none());
        assert!(Item::new(0, &Value::Table(table("name = \"s\"\nbackend = \"nope\"\n"))).is_none());
        assert_eq!(items(&[Value::Integer(1), Value::Table(table("name = \"a\"\nbackend = \"qmk\"\n"))]).len(), 1);
    }

    #[test]
    fn default_shapes_are_sized_by_the_nearest_monitor() {
        let m = monitors();
        // A keyboard dropped below the primary (1440 px high) monitor: 1.2 x 0.4 monitor heights.
        let kb = default_rect(RgbBackend::Qmk, None, [1280.0, 1800.0], &m);
        assert_eq!(kb, DesktopRect::new(1280.0 - 864.0, 1800.0 - 288.0, 1728.0, 576.0));
        // The same keyboard next to the portrait monitor (1440 wide): sized by its short side.
        let kb2 = default_rect(RgbBackend::Qmk, None, [4500.0, 0.0], &m);
        assert_eq!(kb2.width, 1728.0);
        let mouse = default_rect(RgbBackend::Roccat, None, [0.0, 0.0], &[]);
        assert!(mouse.height > mouse.width && mouse.height == (0.4f32 * 1080.0).round());
    }

    #[test]
    fn live_data_is_read_and_colours_are_sampled_like_the_service() {
        let json = serde_json::json!({
            "enabled": true,
            "sample_monitor": 0,
            "monitors": [{ "index": 0, "id": "A", "name": "Primary", "primary": true, "rect": [0, 0, 200, 100] },
                         { "index": 1, "name": "Broken", "rect": [1, 2] }],
            "frame": { "area": { "x": 0.0, "y": 0.0, "width": 200.0, "height": 100.0 },
                       "legacy": { "x": 0.0, "y": 0.0, "width": 200.0, "height": 100.0 },
                       "visible": [{ "x": 0.0, "y": 0.0, "width": 200.0, "height": 100.0 }] },
            "image": { "width": 2, "height": 1, "rgb": "ff000000ff00" },
            "devices": [{ "name": "Strip", "backend": "wled", "state": "connected", "led_count": 30,
                          "geometry": "line" },
                        { "name": "Bad", "backend": "unknown-backend" }]
        });
        let live = LiveData::from_json(&json).unwrap();
        assert_eq!(live.monitors.len(), 1, "a monitor without a usable rectangle is left out");
        assert_eq!(live.sample_monitor, Some(0));
        assert_eq!(live.devices.len(), 1);
        let strip = live.device("Strip", RgbBackend::Wled).unwrap();
        assert_eq!((strip.led_count, strip.geometry.clone()), (Some(30), Some(AutoGeometry::Line)));
        assert!(live.device("Strip", RgbBackend::Qmk).is_none());
        // Left half red, right half green; below the monitor the bottom edge is sampled.
        assert_eq!(live.color_at([10.0, 50.0]), Some([255, 0, 0]));
        assert_eq!(live.color_at([190.0, 500.0]), Some([0, 255, 0]));
        assert_eq!(live.color_at([100.0, 50.0]), Some([128, 128, 0]), "bilinear between the pixels");
        assert!(LiveData::from_json(&serde_json::json!({})).is_err());
        assert_eq!(LiveData::default().color_at([0.0, 0.0]), None);
        assert!(CanvasImage::from_hex(2, 1, "ff00").is_none(), "too short");
        assert!(CanvasImage::from_hex(1, 1, "zz0000").is_none(), "not hexadecimal");
        assert!(CanvasImage::from_hex(1, 1, "ff00f").is_none(), "an odd number of digits");
        let image = CanvasImage::from_hex(2, 1, "ff000000ff00").unwrap();
        assert_eq!((image.size(), image.rgb_bytes()), ([2, 1], vec![255, 0, 0, 0, 255, 0]));
    }

    #[test]
    fn found_controllers_and_monitor_readout() {
        let device = |name: &str, backend, controller: Option<&str>| LiveDevice {
            name: name.into(),
            backend,
            state: "connected".into(),
            led_count: Some(3),
            geometry: None,
            error: None,
            controller: controller.map(str::to_owned),
            problem: None,
            activity: tessera_rgb::Activity::default(),
        };
        let live = LiveData {
            devices: vec![
                device("Strip", RgbBackend::Wled, None),
                device("Ram", RgbBackend::Openrgb, None),
                device("Corsair H115i Platinum", RgbBackend::Openrgb, Some("Corsair H115i Platinum")),
                // Left out because a native backend drives it: not added, not offered.
                device("HyperX Quadcast S", RgbBackend::Openrgb, None),
            ],
            ..LiveData::default()
        };
        let configured = items(&[
            Value::Table(table("name = \"Strip\"\nbackend = \"wled\"\n")),
            Value::Table(table("name = \"Ram\"\nbackend = \"openrgb\"\n")),
        ]);
        let found: Vec<&str> = found_controllers(&live, &configured).iter().map(|d| d.name.as_str()).collect();
        assert_eq!(found, ["Corsair H115i Platinum"], "only OpenRGB controllers without a device");
        let m = monitors();
        // A keyboard below the primary monitor belongs to it (nearest), 100 px right of its edge.
        let (monitor, offset) = monitor_of(&m, &DesktopRect::new(100.0, 1500.0, 1200.0, 400.0)).unwrap();
        assert_eq!((monitor.name.as_str(), offset), ("Primary", [100.0, 1500.0]));
        // On the left monitor (negative coordinates).
        let (monitor, offset) = monitor_of(&m, &DesktopRect::new(-1000.0, 400.0, 100.0, 100.0)).unwrap();
        assert_eq!((monitor.name.as_str(), offset), ("Left", [920.0, 100.0]));
        assert!(monitor_of(&[], &DesktopRect::new(0.0, 0.0, 1.0, 1.0)).is_none());
    }

    fn doc(text: &str) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(
            disk,
            Arc::new(Schema::new(crate::backend::config::schema_json())),
            Arc::new(crate::backend::config::Layers::builtin_only()),
        )
    }

    /// A drag is one undo step: every move of the pointer replaces the same device table, and
    /// Undo restores the file exactly as it was, comments included; Redo brings the placement
    /// back. The saved text only changes the keys of that device.
    #[test]
    fn drags_are_one_undo_step_and_keep_the_comments() {
        let text = "[rgb]\nenabled = true\n\n# the strip under the desk\n[[rgb.devices]]\nname = \"Desk\"   # WLED\n\
                    backend = \"wled\"\nhost = \"10.0.0.2\"\nx = 0.0\ny = 0.9\nwidth = 1.0\nheight = 0.1\n\n\
                    [[rgb.devices]]\nname = \"Mouse\"\nbackend = \"roccat\"\nposition = [2700, 1500]\nsize = [250, 430]\n";
        let mut d = doc(text);
        let list = KeyPath::parse("rgb.devices");
        let path = list.index(0);
        let legacy = DesktopRect::new(0.0, 0.0, 2560.0, 1440.0);
        let item = items(&d.own_items(&list)).remove(0);
        let start = item.rect(&legacy);
        assert!(rect_close(&start, &DesktopRect::new(0.0, 1296.0, 2560.0, 144.0)), "{start:?}");
        let targets = SnapTargets::edges([legacy]);
        for step in 1..=10 {
            let (r, _) = moved(&start, 0.0, [0.0, 30.0 * step as f32], &targets, 8.0, Some(10.0));
            d.set(&path, Value::Table(placed_table(&item.table, &r, 0.0))).unwrap();
        }
        d.end_edit();
        let out = d.render().unwrap();
        assert!(out.contains("# the strip under the desk\n[[rgb.devices]]\nname = \"Desk\"   # WLED\n"), "{out}");
        assert!(out.contains("position = [0, 1600]") && out.contains("size = [2560, 144]"), "{out}");
        assert!(!out.contains("y = 0.9") && out.contains("position = [2700, 1500]"), "{out}");
        assert!(d.undo());
        assert_eq!(d.render().unwrap(), text, "one undo step brings back the file");
        assert!(!d.undo(), "nothing else to undo");
        assert!(d.redo());
        assert!(d.render().unwrap().contains("position = [0, 1600]"));
        // The next drag is a step of its own.
        let item = items(&d.own_items(&list)).remove(0);
        let r = resized(&item.rect(&legacy), 0.0, 2, [1000.0, 1700.0], false, None);
        d.set(&path, Value::Table(placed_table(&item.table, &r, 30.0))).unwrap();
        d.end_edit();
        assert!(d.render().unwrap().contains("rotation = 30"));
        assert!(d.undo());
        assert!(d.render().unwrap().contains("position = [0, 1600]") && !d.render().unwrap().contains("rotation"));
        // The edited configuration is valid for Tessera.
        let cfg = tessera_config::parse_str(&d.render().unwrap(), "test").unwrap();
        assert!(tessera_config::validate(&cfg).is_empty(), "{:?}", tessera_config::validate(&cfg));
    }

    /// C16: "Add device" names the device after its backend (with a number when the name is
    /// taken) and writes only the name and the backend; the device is valid as it is.
    #[test]
    fn added_devices_are_named_after_their_backend() {
        let list = table("[[d]]\nname = \"WLED\"\nbackend = \"wled\"\n[[d]]\nname = \"Desk\"\nbackend = \"wled\"\n");
        let items = items(list.get("d").and_then(Value::as_array).unwrap());
        let t = configured_device("  ", RgbBackend::Wled, &items);
        assert_eq!(toml::to_string(&t).unwrap(), "name = \"WLED 2\"\nbackend = \"wled\"\n");
        let t = configured_device(" Cooler ", RgbBackend::CorsairHydro, &items);
        assert_eq!(toml::to_string(&t).unwrap(), "name = \"Cooler\"\nbackend = \"corsair-hydro\"\n");
        assert!(Item::new(0, &Value::Table(t)).is_some(), "a valid device");
        let board = configured_device("", RgbBackend::GigabyteFusion2, &[]);
        assert_eq!(board.get("name").and_then(Value::as_str), Some("Gigabyte Fusion 2"));
    }

    #[test]
    fn the_status_of_a_device_is_read() {
        let v = serde_json::json!({ "monitors": [], "devices": [
            { "name": "Regal", "backend": "wled", "state": "connected", "error": "no answer",
              "problem": "unreachable", "since": 5, "last_frame": 7, "answered": 3 },
            { "name": "Old", "backend": "qmk", "state": "failed", "error": "no keyboard" },
        ] });
        let live = LiveData::from_json(&v).unwrap();
        let regal = &live.devices[0];
        assert_eq!(regal.problem, Some(Problem::Unreachable));
        assert_eq!(
            regal.activity,
            Activity { since: Some(5), last_frame: Some(7), answered: Some(3), ..Activity::default() }
        );
        assert_eq!(regal.status().state, ConnectionState::Connected);
        assert_eq!(regal.summary(10).title, "Not answering");
        // A service without the new fields: no kind, no timing, still a status.
        let old = &live.devices[1];
        assert_eq!((old.problem, old.activity), (None, Activity::default()));
        assert_eq!(old.summary(10).level, tessera_rgb::Level::Error);
    }
}

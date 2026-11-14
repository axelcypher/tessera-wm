//! USB HID access shared by the backends that talk to devices directly (QMK keyboards, Roccat
//! mice, Corsair coolers, HyperX microphones, Gigabyte RGB Fusion 2 controllers), and the device
//! listing behind `tesserac fx usb-devices`.
//!
//! A device is found by its HID interfaces (top-level collections): vendor and product id,
//! usage page and usage, USB interface number and report lengths. A backend asks the [`HidBus`]
//! for the interfaces a [`HidFilter`] accepts and opens one as a [`HidLink`], which sends and
//! receives input/output reports (with timeouts) and feature reports. Report buffers always
//! start with the report id (0 for devices without report ids), as on Windows.
//!
//! The Windows implementation lives in `hid_windows.rs`; elsewhere the system bus reports that
//! USB devices are only supported on Windows, and the tests substitute simulated devices.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tessera_config::fx::RgbBackend;

use crate::DeviceStatus;
use crate::mapping::AutoGeometry;
use crate::spec::DeviceSpec;
use crate::worker::{Derived, Discovered, Entry, Link, Sink, StatusKey, Target};

/// A HID interface (top-level collection) present on the system.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HidDevice {
    /// USB vendor id.
    pub vid: u16,
    /// USB product id.
    pub pid: u16,
    /// HID usage page of the collection.
    pub usage_page: u16,
    /// HID usage of the collection.
    pub usage: u16,
    /// USB interface number of a composite device (`None`: the device has one interface).
    pub interface: Option<u8>,
    /// Manufacturer string (empty if the device has none).
    pub manufacturer: String,
    /// Product string (empty if the device has none).
    pub product: String,
    /// Length of the input reports in bytes, report id included (0: none).
    pub input_len: u16,
    /// Length of the output reports in bytes, report id included (0: none).
    pub output_len: u16,
    /// Length of the feature reports in bytes, report id included (0: none).
    pub feature_len: u16,
    /// Platform path used to open it.
    pub path: String,
}

impl HidDevice {
    /// "Manufacturer Product (vid:pid)".
    pub(crate) fn label(&self) -> String {
        let name = format!("{} {}", self.manufacturer.trim(), self.product.trim());
        format!("{} ({:04x}:{:04x})", name.trim(), self.vid, self.pid)
    }

    /// Whether the device matches the configured `match` text: `vid:pid` in hex, or a
    /// case-insensitive part of "manufacturer product".
    pub(crate) fn matches(&self, matcher: &str) -> bool {
        let m = matcher.trim().to_lowercase();
        if let Some((v, p)) = m.split_once(':')
            && let (Ok(v), Ok(p)) = (u16::from_str_radix(v.trim(), 16), u16::from_str_radix(p.trim(), 16))
        {
            return (v, p) == (self.vid, self.pid);
        }
        format!("{} {}", self.manufacturer, self.product).to_lowercase().contains(&m)
    }

    /// What Tessera knows about this device (its model, or a QMK raw HID interface).
    pub fn known(&self) -> Option<Known> {
        identify(self.vid, self.pid).or_else(|| {
            (self.usage_page == crate::qmk::USAGE_PAGE && self.usage == crate::qmk::USAGE).then(|| Known {
                model: "QMK raw HID interface".into(),
                backend: Some(RgbBackend::Qmk),
                note: "supported if Tessera's or SignalRGB's RGB module is in the keyboard's firmware".into(),
            })
        })
    }
}

/// A USB device or interface present on the system, of any class (also devices that are not
/// HID, like the Asetek-made Corsair coolers).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct UsbDevice {
    /// USB vendor id.
    pub vid: u16,
    /// USB product id.
    pub pid: u16,
    /// Interface number for an interface of a composite device, `None` for the device itself.
    pub interface: Option<u8>,
    /// Name Windows shows for it.
    pub description: String,
    /// Its driver service (`HidUsb`, `WinUSB`, `usbccgp`, a vendor driver; empty: none).
    pub driver: String,
    /// Device instance id.
    pub instance: String,
}

impl UsbDevice {
    /// What Tessera knows about this device.
    pub fn known(&self) -> Option<Known> {
        identify(self.vid, self.pid)
    }
}

/// A device model Tessera recognises.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Known {
    /// Model name.
    pub model: String,
    /// The backend that drives it; `None`: recognised, but not supported.
    pub backend: Option<RgbBackend>,
    /// What to configure, or why it is not supported.
    pub note: String,
}

/// The model of a USB device by its vendor and product id, if Tessera recognises it.
pub fn identify(vid: u16, pid: u16) -> Option<Known> {
    crate::roccat::identify(vid, pid)
        .or_else(|| crate::corsair::identify(vid, pid))
        .or_else(|| crate::hyperx::identify(vid, pid))
        .or_else(|| crate::fusion2::identify(vid, pid))
}

/// Every HID interface present, with its strings (Windows only).
///
/// # Errors
///
/// When the devices cannot be listed (on other platforms: always).
pub fn hid_devices() -> io::Result<Vec<HidDevice>> {
    SystemBus.devices(&HidFilter::default())
}

/// Every USB device and interface present, of any class (Windows only).
///
/// # Errors
///
/// When the devices cannot be listed (on other platforms: always).
pub fn usb_devices() -> io::Result<Vec<UsbDevice>> {
    SystemBus.usb_devices()
}

/// Selects HID interfaces; `None` / empty fields accept anything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct HidFilter {
    pub vid: Option<u16>,
    /// Accepted product ids.
    pub pids: Vec<u16>,
    pub usage_page: Option<u16>,
    pub usage: Option<u16>,
    pub interface: Option<u8>,
}

impl HidFilter {
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    pub(crate) fn accepts(&self, d: &HidDevice) -> bool {
        self.vid.is_none_or(|v| v == d.vid)
            && (self.pids.is_empty() || self.pids.contains(&d.pid))
            && self.usage_page.is_none_or(|u| u == d.usage_page)
            && self.usage.is_none_or(|u| u == d.usage)
            && self.interface.is_none_or(|i| Some(i) == d.interface)
    }
}

/// The USB interface number in a Windows device path or instance id (`…&mi_02#…` → 2).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn interface_number(path: &str) -> Option<u8> {
    let lower = path.to_ascii_lowercase();
    let at = lower.find("&mi_")? + 4;
    u8::from_str_radix(lower.get(at..at + 2)?, 16).ok()
}

/// Vendor and product id from a Windows device path or instance id (`…vid_1b1c&pid_0c18…`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn ids_from_path(path: &str) -> Option<(u16, u16)> {
    let lower = path.to_ascii_lowercase();
    let hex = |key: &str| {
        let at = lower.find(key)? + key.len();
        u16::from_str_radix(lower.get(at..at + 4)?, 16).ok()
    };
    Some((hex("vid_")?, hex("pid_")?))
}

/// An open HID interface. Buffers start with the report id (0 if the device uses none).
pub(crate) trait HidLink: Send {
    /// Sends an output report, padded with zeros to the interface's output report length.
    fn write(&mut self, data: &[u8]) -> io::Result<()>;
    /// Receives the next input report, `None` after `timeout`.
    fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>>;
    /// Sends a feature report, padded with zeros to the interface's feature report length.
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        let _ = data;
        Err(io::Error::new(io::ErrorKind::Unsupported, "the interface has no feature reports"))
    }
    /// Reads feature report `id` (the buffer starts with the report id).
    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        let _ = id;
        Err(io::Error::new(io::ErrorKind::Unsupported, "the interface has no feature reports"))
    }
    /// Drops input reports that arrived but were not read.
    fn flush_input(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A device that answers every read at once with `0` (tests): a flood of reports that are not
/// the awaited reply. A wait for a reply must still end at its deadline.
#[cfg(test)]
pub(crate) struct Flood(pub Vec<u8>);

#[cfg(test)]
impl HidLink for Flood {
    fn write(&mut self, _data: &[u8]) -> io::Result<()> {
        Ok(())
    }

    fn read(&mut self, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        Ok(Some(self.0.clone()))
    }
}

/// Lists and opens HID interfaces.
pub(crate) trait HidBus: Send + Sync {
    /// The HID interfaces `filter` accepts. Strings are only read for those.
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>>;
    /// Every USB device and interface, of any class.
    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        Ok(Vec::new())
    }
    /// Opens one HID interface.
    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>>;
    /// The mainboard's product name from the firmware tables (e.g. `X570 AORUS ELITE`), for
    /// controllers whose zones depend on the board; `None` if unknown.
    fn mainboard(&self) -> Option<String> {
        None
    }
}

/// The HID bus the workers use (the system's; tests substitute simulated devices).
#[derive(Clone)]
pub(crate) struct BusHandle(pub Arc<dyn HidBus>);

impl BusHandle {
    /// The system's HID devices.
    pub(crate) fn system() -> Self {
        Self(Arc::new(SystemBus))
    }
}

impl fmt::Debug for BusHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BusHandle")
    }
}

/// The platform's HID devices.
struct SystemBus;

#[cfg(not(windows))]
fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "USB devices are only supported on Windows")
}

impl HidBus for SystemBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        #[cfg(windows)]
        {
            crate::hid_windows::devices(filter)
        }
        #[cfg(not(windows))]
        {
            let _ = filter;
            Err(unsupported())
        }
    }

    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        #[cfg(windows)]
        {
            crate::hid_windows::usb_devices()
        }
        #[cfg(not(windows))]
        {
            Err(unsupported())
        }
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        #[cfg(windows)]
        {
            crate::hid_windows::open(device)
        }
        #[cfg(not(windows))]
        {
            let _ = device;
            Err(unsupported())
        }
    }

    fn mainboard(&self) -> Option<String> {
        #[cfg(windows)]
        {
            crate::hid_windows::mainboard()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

/// The part of a HID interface path that all top-level collections of one USB interface share,
/// so that two collections count as one device. On Windows the collection shows in the ids
/// (`&col02`) and in the last part of the instance id (`#7&1a2b3c4d&0&0001#`).
pub(crate) fn device_key(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let mut parts: Vec<String> = lower.split('#').map(str::to_owned).collect();
    if parts.len() >= 4 {
        if let Some(at) = parts[1].find("&col") {
            let end = parts[1][at + 1..].find('&').map_or(parts[1].len(), |e| at + 1 + e);
            parts[1].replace_range(at..end, "");
        }
        if let Some((instance, _collection)) = parts[2].rsplit_once('&') {
            parts[2] = instance.to_owned();
        }
    }
    parts.join("#")
}

/// Which HID device each worker drives, shared by the workers of one manager: a physical device
/// (told apart by its path, see [`device_key`]) is driven by one session at a time, whatever the
/// configured devices are called; another one reports who has it.
#[derive(Clone, Default)]
pub(crate) struct Claims(Arc<Mutex<HashMap<String, (String, u64)>>>);

impl fmt::Debug for Claims {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Claims")
    }
}

/// Tells the claims apart.
static NEXT_CLAIM: AtomicU64 = AtomicU64::new(1);

impl Claims {
    /// Claims `device` for the configured device `owner` (its name, for messages); `Err` names
    /// the device that has it. A claim is only released when its session ends: a new worker for
    /// the same device (a changed `match`, a second device of the same name) waits for it.
    pub(crate) fn claim(&self, device: &HidDevice, owner: &str) -> Result<Claim, String> {
        let key = device_key(&device.path);
        let mut map = crate::worker::lock(&self.0);
        if let Some((other, _)) = map.get(&key) {
            return Err(other.clone());
        }
        let token = NEXT_CLAIM.fetch_add(1, Ordering::Relaxed);
        map.insert(key.clone(), (owner.to_owned(), token));
        Ok(Claim { claims: self.clone(), key, token })
    }
}

/// A claimed device; released when dropped (with the session that holds it).
pub(crate) struct Claim {
    claims: Claims,
    key: String,
    token: u64,
}

impl fmt::Debug for Claim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Claim").field("key", &self.key).finish()
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut map = crate::worker::lock(&self.claims.0);
        if map.get(&self.key).is_some_and(|(_, token)| *token == self.token) {
            map.remove(&self.key);
        }
    }
}

/// How a worker of a USB backend picks its device: by its `match` text, or the first device
/// found that no other configured device of the backend selects with its `match` (`exclude`)
/// and that no other worker drives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Selector {
    pub matcher: Option<String>,
    /// The `match` texts of the other configured devices of the backend (only without `match`).
    pub exclude: Vec<String>,
}

/// Why a device that would fit was skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Skipped {
    /// Another configured device selects it with its `match`.
    Reserved(String),
    /// Another configured device drives it.
    Driven(String),
}

impl Selector {
    /// Whether `device` passes the `match` text (if any).
    pub(crate) fn wants(&self, device: &HidDevice) -> bool {
        self.matcher.as_deref().is_none_or(|m| device.matches(m))
    }

    /// Claims `device` for `owner`, unless it belongs to another configured device.
    pub(crate) fn claim(&self, claims: &Claims, device: &HidDevice, owner: &str) -> Result<Claim, Skipped> {
        if let Some(m) = self.exclude.iter().find(|m| device.matches(m)) {
            return Err(Skipped::Reserved(m.clone()));
        }
        claims.claim(device, owner).map_err(Skipped::Driven)
    }
}

/// The message for devices that fit but were skipped (`label`: the device), `None` if none was.
pub(crate) fn skipped_message(skipped: &[(String, Skipped)]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for (label, why) in skipped {
        let text = match why {
            Skipped::Reserved(m) => format!("{label} is left to the device with match = \"{m}\""),
            Skipped::Driven(owner) => format!("{label} is already driven by device '{owner}'"),
        };
        if !parts.contains(&text) {
            parts.push(text);
        }
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// A device with a fixed LED layout found by a worker (a Roccat mouse, a Corsair cooler).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub label: String,
    /// LED positions in LED order (any unit, y down).
    pub points: Vec<[f32; 2]>,
}

/// Target and status of the (single) configured device of a worker that drives one HID
/// device with a fixed LED layout.
pub(crate) fn derive(backend: RgbBackend, specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let found = match discovered {
        Discovered::Hid(f) => Some(f),
        _ => None,
    };
    if let Some(f) = found.filter(|f| !f.points.is_empty()) {
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: f.points.len(),
            geometry: Arc::new(AutoGeometry::points(&f.points)),
            sink: Sink::Hid,
        });
    }
    out.statuses.push(Entry {
        key: StatusKey::Configured(spec.index),
        status: DeviceStatus {
            name: spec.name.clone(),
            backend,
            state: link.state,
            led_count: found.map(|f| u32::try_from(f.points.len()).unwrap_or(u32::MAX)),
            error: link.error.clone(),
            controller: None,
            problem: link.problem,
            activity: crate::Activity::default(),
        },
    });
    out
}

/// Points evenly spaced on a circle around `centre`, clockwise from the top (y down).
pub(crate) fn circle(centre: [f32; 2], radius: f32, count: usize) -> impl Iterator<Item = [f32; 2]> {
    (0..count).map(move |i| {
        #[allow(clippy::cast_precision_loss)]
        let angle = std::f32::consts::TAU * i as f32 / count.max(1) as f32;
        [centre[0] + radius * angle.sin(), centre[1] - radius * angle.cos()]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_match_by_name_or_id() {
        let d = HidDevice {
            path: "p".into(),
            vid: 0xFEED,
            pid: 0x6060,
            manufacturer: "Keebs Inc".into(),
            product: "Corne RGB".into(),
            ..HidDevice::default()
        };
        assert!(d.matches("corne"));
        assert!(d.matches("keebs inc corne"));
        assert!(d.matches("FEED:6060"));
        assert!(d.matches(" feed : 6060 "));
        assert!(!d.matches("feed:6061"));
        assert!(!d.matches("planck"));
        assert_eq!(d.label(), "Keebs Inc Corne RGB (feed:6060)");
    }

    #[test]
    fn filters_select_interfaces() {
        let d = HidDevice { vid: 0x1E7D, pid: 0x2E27, usage_page: 0x0B, interface: Some(0), ..HidDevice::default() };
        assert!(HidFilter::default().accepts(&d));
        let products =
            |vid: u16, pids: &[u16]| HidFilter { vid: Some(vid), pids: pids.to_vec(), ..HidFilter::default() };
        assert!(products(0x1E7D, &[0x2E2C, 0x2E27]).accepts(&d));
        assert!(!products(0x1E7D, &[0x2E2C]).accepts(&d));
        assert!(!products(0x1B1C, &[]).accepts(&d));
        let f = HidFilter { usage_page: Some(0x0B), interface: Some(0), ..HidFilter::default() };
        assert!(f.accepts(&d));
        assert!(!HidFilter { interface: Some(1), ..f.clone() }.accepts(&d));
        assert!(!HidFilter { usage: Some(1), ..f }.accepts(&d));
    }

    #[test]
    fn windows_paths_are_parsed() {
        let path = r"\\?\hid#vid_1e7d&pid_2e27&mi_00&col02#7&2a9c5f1&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(interface_number(path), Some(0));
        assert_eq!(ids_from_path(path), Some((0x1E7D, 0x2E27)));
        assert_eq!(interface_number(r"USB\VID_1B1C&PID_0C18&MI_0A\6&1"), Some(10));
        assert_eq!(ids_from_path(r"USB\VID_1B1C&PID_0C18\5&2"), Some((0x1B1C, 0x0C18)));
        assert_eq!(interface_number(r"\\?\hid#vid_feed&pid_6060#7&1"), None);
        assert_eq!(ids_from_path(r"USB\ROOT_HUB30\4&1"), None);
    }

    #[test]
    fn collections_of_one_interface_share_a_device_key() {
        let col = |c: u8| {
            format!(
                r"\\?\HID#VID_1E7D&PID_2E27&MI_00&Col0{c}#7&2a9c5f1&0&000{c}#{{4d1e55b2-f16f-11cf-88cb-001111000030}}"
            )
        };
        assert_eq!(device_key(&col(1)), device_key(&col(2)));
        assert_eq!(
            device_key(&col(1)),
            r"\\?\hid#vid_1e7d&pid_2e27&mi_00#7&2a9c5f1&0#{4d1e55b2-f16f-11cf-88cb-001111000030}"
        );
        let other = r"\\?\hid#vid_1e7d&pid_2e27&mi_00&col01#7&11aa22bb&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_ne!(device_key(&col(1)), device_key(other), "another mouse of the same model");
        assert_eq!(device_key("hid#feed&0001"), "hid#feed&0001");
    }

    #[test]
    fn claims_keep_one_owner_per_device() {
        let claims = Claims::default();
        let d = HidDevice { path: "hid#vid_1b1c&pid_0c04".into(), ..HidDevice::default() };
        let first = claims.claim(&d, "AIO").unwrap();
        assert_eq!(claims.claim(&d, "Other").unwrap_err(), "AIO");
        // P5v4-N2: the device is owned by the session, not by a name: a second device of the
        // same name (or a successor with another `match`) does not get it either.
        assert_eq!(claims.claim(&d, "AIO").unwrap_err(), "AIO");
        drop(first);
        let second = claims.claim(&d, "Other");
        assert!(second.is_ok());
        let select = Selector { matcher: None, exclude: vec!["1b1c:0c04".into()] };
        assert_eq!(
            select.claim(&Claims::default(), &HidDevice { vid: 0x1B1C, pid: 0x0C04, ..d }, "X").unwrap_err(),
            Skipped::Reserved("1b1c:0c04".into())
        );
    }

    #[test]
    fn known_devices() {
        let mouse = identify(0x1E7D, 0x2E27).unwrap();
        assert_eq!((mouse.model.as_str(), mouse.backend), ("Roccat Kone Aimo", Some(RgbBackend::Roccat)));
        let asetek = identify(0x1B1C, 0x0C07).unwrap();
        assert_eq!(asetek.backend, None);
        assert!(asetek.note.contains("USB bulk"), "{asetek:?}");
        assert!(identify(0x1B1C, 0x0C18).unwrap().backend == Some(RgbBackend::CorsairHydro));
        assert_eq!(identify(0xFEED, 0x6060), None);
        let raw = HidDevice { vid: 0xFEED, usage_page: 0xFF60, usage: 0x61, ..HidDevice::default() };
        assert_eq!(raw.known().unwrap().backend, Some(RgbBackend::Qmk));
    }

    #[test]
    fn circles_start_at_the_top_and_turn_clockwise() {
        let p: Vec<[f32; 2]> = circle([10.0, 10.0], 5.0, 4).collect();
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
        assert!(near(p[0], [10.0, 5.0]) && near(p[1], [15.0, 10.0]) && near(p[2], [10.0, 15.0]), "{p:?}");
    }
}

//! Turns an [`RgbConfig`] into worker plans: which connections are needed, which devices each
//! one serves, and the status of devices that get no worker (disabled or misconfigured).

use std::sync::Arc;
use std::time::Duration;

use tessera_config::RgbConfig;
use tessera_config::fx::{Fusion2Zone, RazerDevice, RgbBackend, RgbDevice};

use crate::color::Calibration;
use crate::hid::{HidDevice, Selector};
use crate::mapping::Placement;
use crate::this_pc::ThisPc;
use crate::{ConnectionState, DeviceStatus};

/// Default WLED realtime UDP port.
pub(crate) const WLED_DEFAULT_PORT: u16 = 21324;
/// Largest LED count accepted for a WLED strip (also enforced by the configuration validation).
pub(crate) const MAX_WLED_LEDS: u32 = 10_000;
/// Highest frame rate a worker sends at.
const MAX_FPS: u32 = 240;
/// Used when the configured OpenRGB host is empty.
const DEFAULT_OPENRGB_HOST: &str = "127.0.0.1";

/// A device credential (the Nanoleaf API token); `Debug` does not show it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Token(pub String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<token>")
    }
}

/// A configured device, normalized for the workers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DeviceSpec {
    /// Index in `RgbConfig::devices`.
    pub index: usize,
    pub name: String,
    pub placement: Placement,
    pub calibration: Calibration,
    /// OpenRGB: lower-case substring matched against controller names (`match`, or the name when
    /// it is missing or blank: [`tessera_config::openrgb::device_matcher`]).
    pub matcher: String,
    /// OpenRGB: zone name.
    pub zone: Option<String>,
    /// WLED: configured LED count.
    pub led_count: Option<u32>,
    /// Razer: device category.
    pub razer: Option<RazerDevice>,
    /// Nanoleaf: the API token.
    pub token: Option<Token>,
    /// QMK, Roccat, Corsair: the configured `match` text (without the fallback to the name).
    pub hid_match: Option<String>,
    /// QMK: the keyboard's `keyboard.json` (LED positions for SignalRGB's module).
    pub layout_file: Option<String>,
}

impl DeviceSpec {
    fn new(index: usize, d: &RgbDevice) -> Self {
        Self {
            index,
            name: d.name.clone(),
            placement: Placement::from_device(d),
            calibration: Calibration::from_device(d),
            matcher: tessera_config::openrgb::device_matcher(d),
            zone: d.zone.as_deref().map(str::trim).filter(|z| !z.is_empty()).map(str::to_owned),
            led_count: d.led_count,
            razer: d.razer_device,
            token: d.token.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(|t| Token(t.to_owned())),
            hid_match: d.matcher.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(str::to_lowercase),
            layout_file: d.layout_file.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned),
        }
    }
}

/// Worker-wide settings that can change without reconnecting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    /// Upper bound of frames per second.
    pub fps: u32,
    /// OpenRGB: add unmatched controllers automatically.
    pub auto_add: bool,
    /// OpenRGB on this PC: the configured devices that a native USB backend drives. OpenRGB
    /// lists them too when its own detection for them is on; such controllers are not added
    /// automatically and are reported (see [`crate::openrgb::derive`]).
    pub native: Arc<[NativeDevice]>,
}

/// A configured device of a native USB backend (QMK, Roccat, Corsair, HyperX, Gigabyte Fusion 2),
/// as an OpenRGB server on the same PC may list it as well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NativeDevice {
    /// The configured device's name.
    pub name: String,
    pub backend: RgbBackend,
    /// Its `match` text (lower case), if any.
    pub matcher: Option<String>,
}

impl NativeDevice {
    /// Whether this device may be the USB device `vid:pid` that an OpenRGB controller called
    /// `name` (lower case) stands for. `interfaces` are the HID interfaces of `vid:pid` with their
    /// strings as listed on this PC (`None`: not listed).
    ///
    /// * A `match` of `vid:pid`: exactly those ids.
    /// * Otherwise the device must be one the backend can drive: one of its models, or for QMK a
    ///   keyboard with a raw HID interface (usage page `ff60`, usage `61`; only known from the
    ///   interfaces).
    /// * A text `match` must then be part of the interfaces' manufacturer and product name, as
    ///   the backend picks its device by it. Without the interfaces, the controller's name must
    ///   contain it for QMK, and for the others every model counts (the safe side: OpenRGB's
    ///   controller is left out rather than driven twice).
    pub(crate) fn drives(&self, vid: u16, pid: u16, name: &str, interfaces: Option<&[HidDevice]>) -> bool {
        if let Some(ids) = self.matcher.as_deref().and_then(parse_ids) {
            return ids == (vid, pid);
        }
        let raw_hid = |d: &HidDevice| d.usage_page == crate::qmk::USAGE_PAGE && d.usage == crate::qmk::USAGE;
        let model = match self.backend {
            RgbBackend::HyperxMic => crate::hyperx::model(vid, pid).is_some(),
            RgbBackend::GigabyteFusion2 => crate::fusion2::Chip::from_ids(vid, pid).is_some(),
            RgbBackend::Roccat | RgbBackend::CorsairHydro => {
                crate::hid::identify(vid, pid).is_some_and(|k| k.backend == Some(self.backend))
            }
            RgbBackend::Qmk => match interfaces {
                Some(list) => list.iter().any(raw_hid),
                None => self.matcher.is_some(),
            },
            _ => false,
        };
        if !model {
            return false;
        }
        let Some(text) = self.matcher.as_deref() else { return true };
        match interfaces {
            Some(list) => list.iter().any(|d| d.matches(text) && (self.backend != RgbBackend::Qmk || raw_hid(d))),
            None => self.backend != RgbBackend::Qmk || name.contains(text),
        }
    }

    /// Whether this device may be an OpenRGB controller called `name` (lower case) whose
    /// location names no USB ids.
    pub(crate) fn has_name(&self, name: &str) -> bool {
        let words = || name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
        match self.backend {
            RgbBackend::HyperxMic => name.contains("quadcast") || name.contains("duocast"),
            RgbBackend::GigabyteFusion2 => name.contains("fusion"),
            RgbBackend::Roccat => name.contains("kone aimo"),
            // "Corsair Hydro …", "Corsair H115i Platinum"; not "Corsair K70 RGB Platinum".
            RgbBackend::CorsairHydro => {
                name.contains("corsair")
                    && words().any(|w| {
                        w == "hydro"
                            || (w.len() > 2
                                && w.starts_with('h')
                                && w.ends_with('i')
                                && w[1..w.len() - 1].bytes().all(|b| b.is_ascii_digit()))
                    })
            }
            RgbBackend::Qmk => self.matcher.as_deref().is_some_and(|m| parse_ids(m).is_none() && name.contains(m)),
            _ => false,
        }
    }
}

/// Why `spec` cannot join the devices `specs` of the WLED controller `key`, if it cannot: the
/// devices of one controller must each have a zone (a segment of its strip), and different ones.
/// Zones that name the same segment differently (its name and its number) or segments that
/// overlap are found once the segments are known ([`crate::wled::derive`]).
fn wled_conflict(key: &WorkerKey, specs: &[DeviceSpec], spec: &DeviceSpec) -> Option<String> {
    let label = key.label();
    let first = specs.first().map_or("", |s| s.name.as_str());
    match &spec.zone {
        None => Some(match specs.iter().find(|s| s.zone.is_none()) {
            Some(other) => format!(
                "{label} is already driven as a whole by device '{}': to split the strip, give both devices a \
                 zone (a segment of the controller)",
                other.name
            ),
            None => format!(
                "{label} is split into zones (device '{first}' drives one): give this device a zone as well, a \
                 segment of the controller"
            ),
        }),
        Some(zone) => {
            if let Some(whole) = specs.iter().find(|s| s.zone.is_none()) {
                return Some(format!(
                    "{label} is driven as a whole by device '{}': give it a zone as well to split the strip",
                    whole.name
                ));
            }
            specs
                .iter()
                .find(|s| s.zone.as_deref().is_some_and(|z| crate::wled::same_zone(z, zone)))
                .map(|other| format!("zone '{zone}' of {label} is already driven by device '{}'", other.name))
        }
    }
}

/// `vid:pid` in hex.
fn parse_ids(text: &str) -> Option<(u16, u16)> {
    let (v, p) = text.trim().split_once(':')?;
    Some((u16::from_str_radix(v.trim(), 16).ok()?, u16::from_str_radix(p.trim(), 16).ok()?))
}

impl Settings {
    /// Minimum time between two frames.
    pub(crate) fn frame_interval(&self) -> Duration {
        Duration::from_secs(1) / self.fps.clamp(1, MAX_FPS)
    }
}

/// Identifies a connection. Workers whose key is unchanged survive configuration changes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum WorkerKey {
    /// One OpenRGB SDK server (serves all of its controllers).
    OpenRgb { host: String, port: u16 },
    /// One WLED controller.
    Wled { host: String, port: u16 },
    /// The Razer Chroma session, announcing these device categories.
    Razer { devices: Vec<RazerDevice> },
    /// One Nanoleaf controller (the token is part of the key: a new token reconnects).
    Nanoleaf { host: String, port: u16, token: Token },
    /// One Govee light.
    Govee { host: String, port: u16 },
    /// One QMK keyboard (`match` text, or the first keyboard with a module); the layout file is
    /// part of the key, so changing it reconnects.
    Qmk { select: Selector, layout_file: Option<String> },
    /// One Roccat Kone Aimo mouse (`match` text, or the first one found).
    Roccat { select: Selector },
    /// One Corsair cooler: Hydro Platinum / Pro XT / Elite RGB, or a CoolIT-made one (`match`
    /// text, or the first one).
    CorsairHydro { select: Selector },
    /// One HyperX microphone's LED controller (`match` text, or the first one found).
    HyperxMic { select: Selector },
    /// One Gigabyte RGB Fusion 2 controller (`match` text, or the first one) with the zones and
    /// LED counts of its devices, in device order: changing them reconnects, so the controller
    /// is handed back and taken over again with the new zones.
    GigabyteFusion2 { select: Selector, zones: Vec<(Option<Fusion2Zone>, Option<u32>)> },
}

impl WorkerKey {
    pub(crate) fn backend(&self) -> RgbBackend {
        match self {
            Self::OpenRgb { .. } => RgbBackend::Openrgb,
            Self::Wled { .. } => RgbBackend::Wled,
            Self::Razer { .. } => RgbBackend::Razer,
            Self::Nanoleaf { .. } => RgbBackend::Nanoleaf,
            Self::Govee { .. } => RgbBackend::Govee,
            Self::Qmk { .. } => RgbBackend::Qmk,
            Self::Roccat { .. } => RgbBackend::Roccat,
            Self::CorsairHydro { .. } => RgbBackend::CorsairHydro,
            Self::HyperxMic { .. } => RgbBackend::HyperxMic,
            Self::GigabyteFusion2 { .. } => RgbBackend::GigabyteFusion2,
        }
    }

    /// Whether two workers talk to the same peer, so a new one must wait until the old one has
    /// let go of the devices. All Razer workers share the local Chroma SDK; USB workers are told
    /// apart by their `match` text.
    pub(crate) fn same_peer(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Razer { .. }, Self::Razer { .. }) => true,
            (Self::Qmk { select: s1, .. }, Self::Qmk { select: s2, .. })
            | (Self::Roccat { select: s1 }, Self::Roccat { select: s2 })
            | (Self::CorsairHydro { select: s1 }, Self::CorsairHydro { select: s2 })
            | (Self::HyperxMic { select: s1 }, Self::HyperxMic { select: s2 })
            | (Self::GigabyteFusion2 { select: s1, .. }, Self::GigabyteFusion2 { select: s2, .. }) => {
                s1.matcher == s2.matcher
            }
            (Self::Nanoleaf { host: h1, port: p1, .. }, Self::Nanoleaf { host: h2, port: p2, .. }) => {
                h1 == h2 && p1 == p2
            }
            _ => self == other,
        }
    }

    /// Whether a new worker must wait until `other`, a stopping one, has exited before it
    /// connects. A USB device can be driven by one worker at a time, and which device a USB
    /// worker opens is only known once it looks (another `match` may still find the same one):
    /// a new USB worker waits for every stopping worker of its backend.
    pub(crate) fn waits_for(&self, other: &Self) -> bool {
        if self.is_usb() && other.is_usb() {
            return self.backend() == other.backend();
        }
        self.same_peer(other)
    }

    /// Whether the worker drives a USB device directly.
    pub(crate) fn is_usb(&self) -> bool {
        matches!(
            self,
            Self::Qmk { .. }
                | Self::Roccat { .. }
                | Self::CorsairHydro { .. }
                | Self::HyperxMic { .. }
                | Self::GigabyteFusion2 { .. }
        )
    }

    /// Name of the worker thread.
    pub(crate) fn thread_name(&self) -> String {
        match self {
            Self::OpenRgb { host, port } => format!("rgb-openrgb-{}", crate::net::peer(host, *port)),
            Self::Wled { host, port } => format!("rgb-wled-{}", crate::net::peer(host, *port)),
            Self::Razer { .. } => "rgb-razer".into(),
            Self::Nanoleaf { host, port, .. } => format!("rgb-nanoleaf-{}", crate::net::peer(host, *port)),
            Self::Govee { host, port } => format!("rgb-govee-{}", crate::net::peer(host, *port)),
            Self::Qmk { .. } => "rgb-qmk".into(),
            Self::Roccat { .. } => "rgb-roccat".into(),
            Self::CorsairHydro { .. } => "rgb-corsair".into(),
            Self::HyperxMic { .. } => "rgb-hyperx-mic".into(),
            Self::GigabyteFusion2 { .. } => "rgb-fusion2".into(),
        }
    }

    /// Human-readable description used in logs.
    pub(crate) fn label(&self) -> String {
        match self {
            Self::OpenRgb { host, port } => format!("OpenRGB server {}", crate::net::peer(host, *port)),
            Self::Wled { host, port } => format!("WLED {}", crate::net::peer(host, *port)),
            Self::Razer { .. } => "Razer Chroma SDK".into(),
            Self::Nanoleaf { host, port, .. } => format!("Nanoleaf {}", crate::net::peer(host, *port)),
            Self::Govee { host, port } => format!("Govee light {}", crate::net::peer(host, *port)),
            Self::Qmk { select, .. } => labelled("QMK keyboard", select),
            Self::Roccat { select } => labelled("Roccat mouse", select),
            Self::CorsairHydro { select } => labelled("Corsair cooler", select),
            Self::HyperxMic { select } => labelled("HyperX microphone", select),
            Self::GigabyteFusion2 { select, .. } => labelled("Gigabyte Fusion 2 controller", select),
        }
    }
}

/// "What 'match'", or just "What".
fn labelled(what: &str, select: &Selector) -> String {
    select.matcher.as_deref().map_or_else(|| what.to_owned(), |m| format!("{what} '{m}'"))
}

/// One worker to run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WorkerPlan {
    pub key: WorkerKey,
    pub specs: Vec<DeviceSpec>,
    pub settings: Settings,
}

/// Everything the manager needs to apply a configuration.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Plan {
    pub workers: Vec<WorkerPlan>,
    /// Devices without a worker, by configuration index.
    pub statuses: Vec<(usize, DeviceStatus)>,
}

/// Trims a host name, strips IPv6 brackets and lower-cases it; `None` if empty.
fn normalize_host(host: &str) -> Option<String> {
    let host = host.trim();
    let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host).trim();
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// Razer categories in a fixed order (keys must not depend on configuration order).
pub(crate) const RAZER_DEVICES: [RazerDevice; 6] = [
    RazerDevice::Keyboard,
    RazerDevice::Mouse,
    RazerDevice::Mousepad,
    RazerDevice::Headset,
    RazerDevice::Keypad,
    RazerDevice::Chromalink,
];

/// Builds the plan for `config`.
///
/// * `enabled = false` (globally or per device) starts nothing: such devices are `Disabled`.
/// * OpenRGB devices connect to `[rgb.openrgb]` unless they override `host` and/or `port`
///   (each missing part falls back to `[rgb.openrgb]`). Devices on the `[rgb.openrgb]` server
///   are disabled when `[rgb.openrgb] enabled = false`; `auto_add` applies to that server only.
/// * WLED devices need a `host`; two devices on the same host and port are refused.
/// * All Razer devices share one Chroma session; each category may be configured once.
pub(crate) fn plan(config: &RgbConfig) -> Plan {
    let mut plan = Plan::default();
    let status = |d: &RgbDevice, state: ConnectionState, error: Option<String>| DeviceStatus {
        name: d.name.clone(),
        backend: d.backend,
        state,
        led_count: None,
        problem: error.as_ref().map(|_| crate::Problem::Config),
        error,
        controller: None,
        activity: crate::Activity::default(),
    };
    if !config.enabled {
        plan.statuses =
            config.devices.iter().enumerate().map(|(i, d)| (i, status(d, ConnectionState::Disabled, None))).collect();
        return plan;
    }

    // The devices native USB backends drive: an OpenRGB server on this PC may list them as well.
    let native: Arc<[NativeDevice]> = config
        .devices
        .iter()
        .filter(|d| {
            d.enabled
                && matches!(
                    d.backend,
                    RgbBackend::Qmk
                        | RgbBackend::Roccat
                        | RgbBackend::CorsairHydro
                        | RgbBackend::HyperxMic
                        | RgbBackend::GigabyteFusion2
                )
        })
        .map(|d| NativeDevice {
            name: d.name.clone(),
            backend: d.backend,
            matcher: d.matcher.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(str::to_lowercase),
        })
        .collect();
    let settings = |auto_add: bool| Settings { fps: config.fps, auto_add, native: Arc::new([]) };
    // Whether a server is on this PC: `localhost`, a loopback address, or (asked only when
    // needed, without any network traffic) one of this PC's addresses or its name.
    let this_pc = std::cell::OnceCell::new();
    let is_local =
        |host: &str| ThisPc::is_loopback(host) || (!native.is_empty() && this_pc.get_or_init(ThisPc::query).is(host));
    let openrgb_settings = |host: &str, auto_add: bool| Settings {
        native: if is_local(host) { native.clone() } else { Arc::new([]) },
        ..settings(auto_add)
    };
    let server = &config.openrgb;
    let default_host = normalize_host(&server.host).unwrap_or_else(|| DEFAULT_OPENRGB_HOST.into());
    let default_key = WorkerKey::OpenRgb { host: default_host.clone(), port: server.port };
    let mut openrgb: Vec<WorkerPlan> = Vec::new();
    if server.enabled && server.auto_add {
        openrgb.push(WorkerPlan {
            key: default_key.clone(),
            specs: Vec::new(),
            settings: openrgb_settings(&default_host, true),
        });
    }
    let mut wled: Vec<WorkerPlan> = Vec::new();
    let mut razer: Vec<DeviceSpec> = Vec::new();
    // Nanoleaf controllers and Govee lights: one worker per device.
    let mut single: Vec<WorkerPlan> = Vec::new();
    let failed = |d: &RgbDevice, message: String| status(d, ConnectionState::Failed, Some(message));

    for (index, d) in config.devices.iter().enumerate() {
        if !d.enabled {
            plan.statuses.push((index, status(d, ConnectionState::Disabled, None)));
            continue;
        }
        let spec = DeviceSpec::new(index, d);
        match d.backend {
            RgbBackend::Openrgb => {
                let host = d.host.as_deref().and_then(normalize_host).unwrap_or_else(|| default_host.clone());
                let key = WorkerKey::OpenRgb { host, port: d.port.unwrap_or(server.port) };
                if key == default_key && !server.enabled {
                    let note = "the OpenRGB connection is disabled ([rgb.openrgb] enabled = false)";
                    plan.statuses.push((index, status(d, ConnectionState::Disabled, Some(note.into()))));
                    continue;
                }
                match openrgb.iter_mut().find(|w| w.key == key) {
                    Some(worker) => worker.specs.push(spec),
                    None => {
                        let auto_add = key == default_key && server.auto_add;
                        let settings = match &key {
                            WorkerKey::OpenRgb { host, .. } => openrgb_settings(host, auto_add),
                            _ => settings(auto_add),
                        };
                        openrgb.push(WorkerPlan { key, specs: vec![spec], settings });
                    }
                }
            }
            RgbBackend::Wled => {
                let Some(host) = d.host.as_deref().and_then(normalize_host) else {
                    plan.statuses.push((index, failed(d, "WLED devices need a host".into())));
                    continue;
                };
                // With a zone the segment tells the LEDs and `led_count` is not used.
                if spec.zone.is_none()
                    && let Some(n) = d.led_count
                    && !(1..=MAX_WLED_LEDS).contains(&n)
                {
                    let message = format!("led_count must be between 1 and {MAX_WLED_LEDS}, not {n}");
                    plan.statuses.push((index, failed(d, message)));
                    continue;
                }
                let key = WorkerKey::Wled { host, port: d.port.unwrap_or(WLED_DEFAULT_PORT) };
                let Some(worker) = wled.iter_mut().find(|w| w.key == key) else {
                    wled.push(WorkerPlan { key, specs: vec![spec], settings: settings(false) });
                    continue;
                };
                // One controller, several devices: each drives a zone (segment) of the strip.
                if let Some(message) = wled_conflict(&worker.key, &worker.specs, &spec) {
                    plan.statuses.push((index, failed(d, message)));
                    continue;
                }
                worker.specs.push(spec);
            }
            RgbBackend::Razer => {
                let Some(category) = d.razer_device else {
                    let message =
                        "Razer devices need razer_device (keyboard, mouse, mousepad, headset, keypad or chromalink)";
                    plan.statuses.push((index, failed(d, message.into())));
                    continue;
                };
                if let Some(other) = razer.iter().find(|s| s.razer == Some(category)) {
                    let message = format!(
                        "the Razer {} is already driven by device '{}'",
                        crate::razer::category(category),
                        other.name
                    );
                    plan.statuses.push((index, failed(d, message)));
                    continue;
                }
                razer.push(spec);
            }
            RgbBackend::Nanoleaf | RgbBackend::Govee => {
                let nanoleaf = d.backend == RgbBackend::Nanoleaf;
                let Some(host) = d.host.as_deref().and_then(normalize_host) else {
                    let what = if nanoleaf { "Nanoleaf" } else { "Govee" };
                    plan.statuses.push((index, failed(d, format!("{what} devices need a host"))));
                    continue;
                };
                let key = if nanoleaf {
                    let Some(token) = spec.token.clone() else {
                        let message = "Nanoleaf devices need the token of the local API (see docs/rgb.md, pairing)";
                        plan.statuses.push((index, failed(d, message.into())));
                        continue;
                    };
                    if !token.0.bytes().all(|b| b.is_ascii_alphanumeric()) {
                        plan.statuses
                            .push((index, failed(d, "the Nanoleaf token may only contain letters and digits".into())));
                        continue;
                    }
                    WorkerKey::Nanoleaf { host, port: d.port.unwrap_or(crate::nanoleaf::DEFAULT_API_PORT), token }
                } else {
                    WorkerKey::Govee { host, port: d.port.unwrap_or(crate::govee::DEFAULT_PORT) }
                };
                if let Some(other) = single.iter().find(|w| w.key.same_peer(&key)) {
                    let message = format!("{} is already driven by device '{}'", key.label(), other.specs[0].name);
                    plan.statuses.push((index, failed(d, message)));
                    continue;
                }
                single.push(WorkerPlan { key, specs: vec![spec], settings: settings(false) });
            }
            RgbBackend::Qmk | RgbBackend::Roccat | RgbBackend::CorsairHydro | RgbBackend::HyperxMic => {
                let select = Selector { matcher: spec.hid_match.clone(), exclude: Vec::new() };
                let key = match d.backend {
                    RgbBackend::Qmk => WorkerKey::Qmk { select, layout_file: spec.layout_file.clone() },
                    RgbBackend::Roccat => WorkerKey::Roccat { select },
                    RgbBackend::HyperxMic => WorkerKey::HyperxMic { select },
                    _ => WorkerKey::CorsairHydro { select },
                };
                if let Some(other) = single.iter().find(|w| w.key.same_peer(&key)) {
                    let message = format!("{} is already driven by device '{}'", key.label(), other.specs[0].name);
                    plan.statuses.push((index, failed(d, message)));
                    continue;
                }
                single.push(WorkerPlan { key, specs: vec![spec], settings: settings(false) });
            }
            RgbBackend::GigabyteFusion2 => {
                // One worker per controller; each of its devices drives other zones.
                let zone = match crate::fusion2::zone_of(&spec) {
                    Ok(zone) => zone,
                    Err(message) => {
                        plan.statuses.push((index, failed(d, message)));
                        continue;
                    }
                };
                let select = Selector { matcher: spec.hid_match.clone(), exclude: Vec::new() };
                let worker = single.iter_mut().find(
                    |w| matches!(&w.key, WorkerKey::GigabyteFusion2 { select: s, .. } if s.matcher == select.matcher),
                );
                let Some(worker) = worker else {
                    let key = WorkerKey::GigabyteFusion2 { select, zones: vec![(zone, spec.led_count)] };
                    single.push(WorkerPlan { key, specs: vec![spec], settings: settings(false) });
                    continue;
                };
                if let Some(other) = worker.specs.iter().find(|s| crate::fusion2::zone_of(s) == Ok(zone)) {
                    let (what, verb) =
                        zone.map_or(("the fixed zones".to_owned(), "are"), |z| (format!("zone {z}"), "is"));
                    let message = format!(
                        "{what} of the {} {verb} already driven by device '{}'",
                        worker.key.label(),
                        other.name
                    );
                    plan.statuses.push((index, failed(d, message)));
                    continue;
                }
                if let WorkerKey::GigabyteFusion2 { zones, .. } = &mut worker.key {
                    zones.push((zone, spec.led_count));
                }
                worker.specs.push(spec);
            }
        }
    }

    reserve_matched_devices(&mut single);
    plan.workers.extend(openrgb);
    plan.workers.extend(wled);
    plan.workers.extend(single);
    if !razer.is_empty() {
        let devices = RAZER_DEVICES.into_iter().filter(|c| razer.iter().any(|s| s.razer == Some(*c))).collect();
        plan.workers.push(WorkerPlan { key: WorkerKey::Razer { devices }, specs: razer, settings: settings(false) });
    }
    plan
}

/// The `select` of a USB worker, mutably.
fn selector(key: &mut WorkerKey) -> Option<&mut Selector> {
    match key {
        WorkerKey::Qmk { select, .. }
        | WorkerKey::Roccat { select }
        | WorkerKey::CorsairHydro { select }
        | WorkerKey::HyperxMic { select }
        | WorkerKey::GigabyteFusion2 { select, .. } => Some(select),
        _ => None,
    }
}

/// A USB worker without `match` leaves the devices alone that another configured device of its
/// backend selects with its `match` (it takes the first other device found).
fn reserve_matched_devices(workers: &mut [WorkerPlan]) {
    let matched: Vec<(RgbBackend, String)> = workers
        .iter_mut()
        .filter_map(|w| {
            let backend = w.key.backend();
            selector(&mut w.key).and_then(|s| s.matcher.clone()).map(|m| (backend, m))
        })
        .collect();
    for w in workers.iter_mut() {
        let backend = w.key.backend();
        if let Some(select) = selector(&mut w.key)
            && select.matcher.is_none()
        {
            select.exclude = matched.iter().filter(|(b, _)| *b == backend).map(|(_, m)| m.clone()).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(json: &str) -> RgbConfig {
        serde_json::from_str(json).unwrap()
    }

    fn keys(plan: &Plan) -> Vec<String> {
        plan.workers.iter().map(|w| w.key.label()).collect()
    }

    #[test]
    fn disabled_globally_starts_nothing() {
        let plan = plan(&config(
            r#"{ "enabled": false, "devices": [{ "name": "strip", "backend": "wled", "host": "10.0.0.2" }] }"#,
        ));
        assert!(plan.workers.is_empty());
        assert_eq!(plan.statuses.len(), 1);
        assert_eq!(plan.statuses[0].1.state, ConnectionState::Disabled);
    }

    #[test]
    fn default_server_with_auto_add_and_overrides() {
        let plan = plan(&config(
            r#"{ "enabled": true, "devices": [
                { "name": "Ram", "backend": "openrgb" },
                { "name": "Remote", "backend": "openrgb", "host": "192.168.1.9" },
                { "name": "Other port", "backend": "openrgb", "port": 6800, "match": "Fan", "zone": " Ring " },
                { "name": "Off", "backend": "openrgb", "enabled": false }
            ] }"#,
        ));
        assert_eq!(
            keys(&plan),
            ["OpenRGB server 127.0.0.1:6742", "OpenRGB server 192.168.1.9:6742", "OpenRGB server 127.0.0.1:6800"]
        );
        assert!(plan.workers[0].settings.auto_add);
        assert!(!plan.workers[1].settings.auto_add);
        assert_eq!(plan.workers[0].specs[0].matcher, "ram");
        assert_eq!(plan.workers[2].specs[0].matcher, "fan");
        assert_eq!(plan.workers[2].specs[0].zone.as_deref(), Some("Ring"));
        assert_eq!(
            plan.statuses,
            [(
                3,
                DeviceStatus {
                    name: "Off".into(),
                    backend: RgbBackend::Openrgb,
                    state: ConnectionState::Disabled,
                    led_count: None,
                    error: None,
                    controller: None,
                    problem: None,
                    activity: crate::Activity::default(),
                }
            )]
        );
    }

    #[test]
    fn disabled_default_server() {
        let plan = plan(&config(
            r#"{ "enabled": true, "openrgb": { "enabled": false },
                 "devices": [{ "name": "Ram", "backend": "openrgb" },
                             { "name": "Remote", "backend": "openrgb", "host": "pc2" }] }"#,
        ));
        assert_eq!(keys(&plan), ["OpenRGB server pc2:6742"]);
        assert_eq!(plan.statuses[0].1.state, ConnectionState::Disabled);
        assert!(plan.statuses[0].1.error.as_deref().unwrap().contains("enabled = false"));
        // Without auto_add and devices, no connection is opened at all.
        let plan = super::plan(&config(r#"{ "enabled": true, "openrgb": { "auto_add": false } }"#));
        assert!(plan.workers.is_empty());
    }

    #[test]
    fn wled_and_razer_validation() {
        let plan = plan(&config(
            r#"{ "enabled": true, "openrgb": { "enabled": false }, "devices": [
                { "name": "a", "backend": "wled", "host": " 10.0.0.2 " },
                { "name": "b", "backend": "wled", "host": "10.0.0.2" },
                { "name": "c", "backend": "wled" },
                { "name": "d", "backend": "wled", "host": "10.0.0.3", "port": 4048, "led_count": 0 },
                { "name": "m", "backend": "razer", "razer_device": "mouse" },
                { "name": "k", "backend": "razer", "razer_device": "keyboard" },
                { "name": "k2", "backend": "razer", "razer_device": "keyboard" },
                { "name": "x", "backend": "razer" }
            ] }"#,
        ));
        assert_eq!(keys(&plan), ["WLED 10.0.0.2:21324", "Razer Chroma SDK"]);
        assert_eq!(plan.workers[1].key, WorkerKey::Razer { devices: vec![RazerDevice::Keyboard, RazerDevice::Mouse] });
        let errors: Vec<(usize, String)> =
            plan.statuses.iter().map(|(i, s)| (*i, s.error.clone().unwrap_or_default())).collect();
        assert_eq!(errors.len(), 5);
        assert!(errors[0].1.contains("already driven as a whole by device 'a'"), "{errors:?}");
        assert_eq!(errors[1], (2, "WLED devices need a host".into()));
        assert!(errors[2].1.contains("led_count"));
        assert!(errors[3].1.contains("keyboard is already driven by device 'k'"));
        assert!(errors[4].1.contains("razer_device"));
        assert!(plan.statuses.iter().all(|(_, s)| s.state == ConnectionState::Failed));
    }

    /// Devices with a zone each share one worker per WLED controller; a device without a zone
    /// next to zones, and a zone named twice, fail. `led_count` is not looked at with a zone.
    #[test]
    fn wled_zones_share_one_controller() {
        let plan = plan(&config(
            r#"{ "enabled": true, "openrgb": { "enabled": false }, "devices": [
                { "name": "bottom", "backend": "wled", "host": "10.0.0.2", "zone": "Zone 1" },
                { "name": "top", "backend": "wled", "host": "10.0.0.2", "zone": " 1 ", "led_count": 0 },
                { "name": "whole", "backend": "wled", "host": "10.0.0.2" },
                { "name": "again", "backend": "wled", "host": "10.0.0.2", "zone": "zone 1" },
                { "name": "other port", "backend": "wled", "host": "10.0.0.2", "port": 4048 },
                { "name": "strip", "backend": "wled", "host": "10.0.0.3" },
                { "name": "zone of strip", "backend": "wled", "host": "10.0.0.3", "zone": "0" },
                { "name": "copy of strip", "backend": "wled", "host": "10.0.0.3" },
                { "name": "ü", "backend": "wled", "host": "10.0.0.2", "zone": "ZONE Ü" },
                { "name": "ü again", "backend": "wled", "host": "10.0.0.2", "zone": "zone ü" }
            ] }"#,
        ));
        assert_eq!(keys(&plan), ["WLED 10.0.0.2:21324", "WLED 10.0.0.2:4048", "WLED 10.0.0.3:21324"]);
        let names = |w: &WorkerPlan| w.specs.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&plan.workers[0]), ["bottom", "top", "ü"]);
        assert_eq!(plan.workers[0].specs[1].zone.as_deref(), Some("1"));
        assert_eq!(names(&plan.workers[2]), ["strip"]);
        let errors: Vec<(usize, String)> =
            plan.statuses.iter().map(|(i, s)| (*i, s.error.clone().unwrap_or_default())).collect();
        assert_eq!(errors.len(), 5, "{errors:?}");
        assert_eq!(errors[0].0, 2);
        assert!(errors[0].1.contains("split into zones (device 'bottom' drives one)"), "{errors:?}");
        assert_eq!(errors[1].0, 3);
        assert!(errors[1].1.contains("zone 'zone 1' of WLED 10.0.0.2:21324 is already driven by device 'bottom'"));
        assert_eq!(errors[2].0, 6);
        assert!(errors[2].1.contains("driven as a whole by device 'strip'"), "{errors:?}");
        // A copy of a whole strip is told that both devices need a zone.
        assert_eq!(errors[3].0, 7);
        assert!(errors[3].1.contains("as a whole by device 'strip': to split the strip, give both devices a zone"));
        // Zone names ignore case beyond ASCII as well.
        assert_eq!(errors[4], (9, "zone 'zone ü' of WLED 10.0.0.2:21324 is already driven by device 'ü'".into()));
        assert!(plan.statuses.iter().all(|(_, s)| s.state == ConnectionState::Failed));
    }

    #[test]
    fn peers() {
        let openrgb = WorkerKey::OpenRgb { host: "127.0.0.1".into(), port: 6742 };
        let wled = WorkerKey::Wled { host: "127.0.0.1".into(), port: 6742 };
        let keyboard = WorkerKey::Razer { devices: vec![RazerDevice::Keyboard] };
        let mouse = WorkerKey::Razer { devices: vec![RazerDevice::Mouse] };
        assert!(openrgb.same_peer(&openrgb.clone()));
        assert!(!openrgb.same_peer(&wled));
        assert!(keyboard.same_peer(&mouse));
        assert_eq!(keyboard.thread_name(), "rgb-razer");
        assert_eq!(wled.thread_name(), "rgb-wled-127.0.0.1:6742");
        assert_eq!(openrgb.backend(), RgbBackend::Openrgb);

        let nano =
            |token: &str| WorkerKey::Nanoleaf { host: "10.0.0.5".into(), port: 16021, token: Token(token.into()) };
        assert!(nano("a").same_peer(&nano("b")), "a new token replaces the old connection");
        assert_ne!(nano("a"), nano("b"), "... and reconnects");
        assert_eq!(nano("secret").thread_name(), "rgb-nanoleaf-10.0.0.5:16021");
        assert!(!format!("{:?}", nano("secret")).contains("secret"));
        let govee = WorkerKey::Govee { host: "10.0.0.6".into(), port: 4003 };
        assert_eq!((govee.label(), govee.backend()), ("Govee light 10.0.0.6:4003".into(), RgbBackend::Govee));
    }

    #[test]
    fn nanoleaf_and_govee_plans() {
        let plan = plan(&config(
            r#"{ "enabled": true, "openrgb": { "enabled": false }, "devices": [
                { "name": "n", "backend": "nanoleaf", "host": "10.0.0.5", "token": " abc123 " },
                { "name": "g", "backend": "govee", "host": "10.0.0.6", "led_count": 8 }
            ] }"#,
        ));
        assert_eq!(keys(&plan), ["Nanoleaf 10.0.0.5:16021", "Govee light 10.0.0.6:4003"]);
        assert_eq!(
            plan.workers[0].key,
            WorkerKey::Nanoleaf { host: "10.0.0.5".into(), port: 16021, token: Token("abc123".into()) }
        );
        assert!(plan.statuses.is_empty());
    }

    #[test]
    fn usb_device_plans() {
        let plan = plan(&config(
            r#"{ "enabled": true, "openrgb": { "enabled": false }, "devices": [
                { "name": "Mouse", "backend": "roccat" },
                { "name": "Mouse 2", "backend": "roccat" },
                { "name": "Remastered", "backend": "roccat", "match": " 1E7D:2E2C " },
                { "name": "AIO", "backend": "corsair-hydro" },
                { "name": "AIO 2", "backend": "corsair-hydro", "match": "" }
            ] }"#,
        ));
        assert_eq!(keys(&plan), ["Roccat mouse", "Roccat mouse '1e7d:2e2c'", "Corsair cooler"]);
        assert_eq!(plan.workers[0].key.backend(), RgbBackend::Roccat);
        assert_eq!(plan.workers[2].key.thread_name(), "rgb-corsair");
        let errors: Vec<(usize, String)> =
            plan.statuses.iter().map(|(i, s)| (*i, s.error.clone().unwrap_or_default())).collect();
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(errors[0], (1, "Roccat mouse is already driven by device 'Mouse'".into()));
        assert_eq!(errors[1], (4, "Corsair cooler is already driven by device 'AIO'".into()));
        // The mouse without `match` leaves the Remastered to its device; the cooler has no
        // matched sibling.
        let select = |i: usize| match &plan.workers[i].key {
            WorkerKey::Roccat { select } | WorkerKey::CorsairHydro { select } => select.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(select(0), Selector { matcher: None, exclude: vec!["1e7d:2e2c".into()] });
        assert_eq!(select(1), Selector { matcher: Some("1e7d:2e2c".into()), exclude: Vec::new() });
        assert_eq!(select(2), Selector::default());
        assert!(plan.workers[0].key.same_peer(&WorkerKey::Roccat { select: Selector::default() }));
    }

    #[test]
    fn fusion2_plans() {
        let plan = plan(&config(
            r#"{ "enabled": true, "openrgb": { "enabled": false }, "devices": [
                { "name": "Board", "backend": "gigabyte-fusion2" },
                { "name": "Front", "backend": "gigabyte-fusion2", "zone": "D_LED1", "led_count": 30 },
                { "name": "Again", "backend": "gigabyte-fusion2", "zone": "d_led1", "led_count": 12 },
                { "name": "Bad", "backend": "gigabyte-fusion2", "zone": "ARGB" },
                { "name": "Rest", "backend": "gigabyte-fusion2" },
                { "name": "Other", "backend": "gigabyte-fusion2", "match": "048D:5711", "zone": "LED2" }
            ] }"#,
        ));
        assert_eq!(keys(&plan), ["Gigabyte Fusion 2 controller", "Gigabyte Fusion 2 controller '048d:5711'"]);
        let names: Vec<&str> = plan.workers[0].specs.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Board", "Front"], "one worker per controller");
        assert_eq!(plan.workers[0].key.thread_name(), "rgb-fusion2");
        let WorkerKey::GigabyteFusion2 { select, zones } = &plan.workers[0].key else { panic!("{plan:?}") };
        assert_eq!(zones, &[(None, None), (Some(Fusion2Zone::Strip(0)), Some(30))]);
        assert_eq!(select.exclude, ["048d:5711"], "the controller without match leaves the other one alone");
        let errors: Vec<(usize, String)> =
            plan.statuses.iter().map(|(i, s)| (*i, s.error.clone().unwrap_or_default())).collect();
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert_eq!(
            errors[0],
            (2, "zone D_LED1 of the Gigabyte Fusion 2 controller is already driven by device 'Front'".into())
        );
        assert!(errors[1].1.starts_with("unknown zone 'ARGB'"), "{errors:?}");
        assert_eq!(
            errors[2],
            (4, "the fixed zones of the Gigabyte Fusion 2 controller are already driven by device 'Board'".into())
        );
        // Other zones or LED counts are another connection to the same controller.
        let other = WorkerKey::GigabyteFusion2 { select: select.clone(), zones: vec![(None, None)] };
        assert!(plan.workers[0].key.same_peer(&other) && plan.workers[0].key != other);
    }

    #[test]
    fn hosts_are_normalized() {
        assert_eq!(normalize_host(" [::1] "), Some("::1".into()));
        assert_eq!(normalize_host("WLED.local"), Some("wled.local".into()));
        assert_eq!(normalize_host("  "), None);
        let s = Settings { fps: 0, ..Settings::default() };
        assert_eq!(s.frame_interval(), Duration::from_secs(1));
        let s = Settings { fps: 50, ..Settings::default() };
        assert_eq!(s.frame_interval(), Duration::from_millis(20));
    }
}

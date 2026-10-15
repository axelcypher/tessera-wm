//! OpenRGB SDK client.
//!
//! One worker per server drives all of the server's controllers over a single TCP connection:
//!
//! 1. connect, `REQUEST_PROTOCOL_VERSION` announcing 3 (protocol 0 servers never answer and
//!    are detected by a timeout), `SET_CLIENT_NAME` "Tessera";
//! 2. enumerate: `REQUEST_CONTROLLER_COUNT`, then `REQUEST_CONTROLLER_DATA` per controller;
//! 3. match the configured devices against the controllers ([`derive`](fn@derive)) and switch every
//!    controller that is driven to its "Direct" mode (`SETCUSTOMMODE`) once per enumeration;
//! 4. send `UPDATELEDS` (or `UPDATEZONELEDS`) for every driven controller (or zone) whose
//!    colours changed;
//! 5. drain unsolicited packets between frames; `DEVICE_LIST_UPDATED` triggers a new (debounced)
//!    enumeration.
//!
//! **Zones.** A device that covers a whole controller (no `zone`, or an auto-added controller)
//! is sent with `UPDATELEDS`. Devices restricted to a `zone` are sent with `UPDATEZONELEDS`, one
//! packet per changed zone, so zones that no device covers keep whatever OpenRGB shows there.
//! Colours are compared per controller (or per zone) and only changes are sent. LEDs that stop
//! being driven (their device was removed from the configuration) are set to black once.

pub(crate) mod protocol;

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tessera_config::fx::{LedLayout, RgbBackend};
use tracing::{debug, trace, warn};

use self::protocol::{ControllerData, HEADER_LEN, Header, ProtocolError, packet};
use crate::color::{BLACK, Calibration, Rgb};
use crate::mapping::{AutoGeometry, Matrix, Placement, Rect, ZoneGeometry};
use crate::net::{self, Service};
use crate::spec::{DeviceSpec, NativeDevice, Settings};
use crate::worker::{Backend, Ctx, Derived, Discovered, Entry, Frame, Link, Sink, StatusKey, Target, WorkerError};
use crate::{ConnectionState, DeviceStatus};

/// Enumeration attempts in a row that may be interrupted by `DEVICE_LIST_UPDATED`.
const MAX_ENUMERATION_ATTEMPTS: u32 = 4;
/// Unsolicited packets handled per housekeeping round.
const MAX_DRAIN: usize = 64;
/// How long a closing connection waits for the server to process the final packets.
const LINGER: Duration = Duration::from_millis(500);

/// A controller of the last enumeration.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Controller {
    pub name: String,
    name_lower: String,
    /// Where the server found it (`HID: <device path>`, `I2C: …`).
    pub location: String,
    /// Number of LEDs (`UPDATELEDS` always carries exactly this many colours).
    pub led_count: usize,
    pub zones: Vec<Zone>,
    /// Geometry of the whole controller for `layout = "auto"`.
    pub geometry: Arc<AutoGeometry>,
    /// Whether the controller offers a "Direct" mode (per-LED colours).
    pub direct: bool,
}

/// A zone of a [`Controller`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Zone {
    pub name: String,
    /// First LED of the zone in the controller.
    pub offset: usize,
    pub len: usize,
    /// Geometry of the zone alone for `layout = "auto"`.
    pub geometry: Arc<AutoGeometry>,
}

impl Controller {
    pub(crate) fn new(data: ControllerData) -> Self {
        let led_count = usize::from(data.num_colors);
        let mut offset = 0;
        let mut zones = Vec::with_capacity(data.zones.len());
        let mut layout = Vec::with_capacity(data.zones.len());
        for z in data.zones {
            // Zones are consecutive ranges of the controller's LEDs; clip inconsistent counts.
            let len = usize::try_from(z.leds_count).unwrap_or(usize::MAX).min(led_count - offset);
            let matrix = z.matrix.and_then(|m| Matrix::new(m.width as usize, m.height as usize, m.map));
            let own = match &matrix {
                Some(m) => AutoGeometry::Zones(vec![ZoneGeometry { leds: len, matrix: Some(m.clone()) }]),
                None => AutoGeometry::Line,
            };
            layout.push(ZoneGeometry { leds: len, matrix });
            zones.push(Zone { name: z.name, offset, len, geometry: Arc::new(own) });
            offset += len;
        }
        let geometry =
            if layout.iter().any(|z| z.matrix.is_some()) { AutoGeometry::Zones(layout) } else { AutoGeometry::Line };
        Self {
            name_lower: data.name.to_lowercase(),
            name: data.name,
            location: data.location,
            led_count,
            zones,
            geometry: Arc::new(geometry),
            direct: data.modes.iter().any(|m| m.eq_ignore_ascii_case("direct")),
        }
    }

    /// The configured device of a native USB backend that drives the device this controller
    /// stands for: by the USB ids in its location (`HID: \\?\hid#vid_03f0&pid_028c…`) or, for a
    /// HID device whose location names none, by its name.
    fn native<'a>(&self, native: &'a [NativeDevice]) -> Option<&'a NativeDevice> {
        let location = self.location.trim();
        let hid = location.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("hid:"));
        match crate::hid::ids_from_path(location) {
            Some((vid, pid)) => native.iter().find(|n| n.has_ids(vid, pid)),
            None if hid => native.iter().find(|n| n.has_name(&self.name_lower)),
            None => None,
        }
    }

    /// The zone called `needle` (lower case): exact match first, then substring.
    fn zone(&self, needle: &str) -> Option<usize> {
        let lower: Vec<String> = self.zones.iter().map(|z| z.name.to_lowercase()).collect();
        lower.iter().position(|z| z == needle).or_else(|| lower.iter().position(|z| z.contains(needle)))
    }
}

/// How much of a controller is taken by configured devices.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Claim {
    Free,
    Whole,
    Zones(Vec<usize>),
}

/// Up to eight names, comma separated.
fn list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for (i, name) in names.enumerate() {
        if i == 8 {
            out.push_str(", …");
            break;
        }
        if i > 0 {
            out.push_str(", ");
        }
        out.push('"');
        out.push_str(name);
        out.push('"');
    }
    if out.is_empty() { "none".into() } else { out }
}

/// The part of a controller a configured device is bound to.
#[derive(Debug)]
struct Binding {
    controller: usize,
    /// Zone index, when the device is restricted to one zone.
    zone: Option<usize>,
    offset: usize,
    len: usize,
    geometry: Arc<AutoGeometry>,
}

/// Binds a configured device to a controller (or one of its zones).
///
/// The device takes the first controller, in server order, whose name contains the device's
/// `match` (case-insensitive) and whose requested part is not taken by an earlier device. So
/// two devices with the same `match` bind to two identical controllers, and devices with
/// different zones can share a controller.
fn bind(spec: &DeviceSpec, controllers: &[Controller], claims: &mut [Claim], peer: &str) -> Result<Binding, String> {
    let candidates: Vec<usize> =
        (0..controllers.len()).filter(|&i| controllers[i].name_lower.contains(&spec.matcher)).collect();
    if candidates.is_empty() {
        return Err(format!(
            "no controller on {peer} matches \"{}\" (controllers: {})",
            spec.matcher,
            list(controllers.iter().map(|c| c.name.as_str()))
        ));
    }
    let Some(zone_name) = &spec.zone else {
        let free: Vec<usize> = candidates.iter().copied().filter(|&i| claims[i] == Claim::Free).collect();
        let Some(&index) = free.iter().find(|&&i| controllers[i].led_count > 0) else {
            return Err(match free.first() {
                Some(&i) => format!("controller \"{}\" has no LEDs", controllers[i].name),
                None => format!("every controller matching \"{}\" is already used by another device", spec.matcher),
            });
        };
        let c = &controllers[index];
        claims[index] = Claim::Whole;
        return Ok(Binding {
            controller: index,
            zone: None,
            offset: 0,
            len: c.led_count,
            geometry: c.geometry.clone(),
        });
    };
    let needle = zone_name.to_lowercase();
    let mut found = false;
    for &index in &candidates {
        let c = &controllers[index];
        let Some(zone) = c.zone(&needle) else { continue };
        found = true;
        let free = match &claims[index] {
            Claim::Free => true,
            Claim::Whole => false,
            Claim::Zones(taken) => !taken.contains(&zone),
        };
        if !free {
            continue;
        }
        let z = &c.zones[zone];
        if z.len == 0 {
            return Err(format!("zone \"{}\" of \"{}\" has no LEDs (resize it in OpenRGB)", z.name, c.name));
        }
        match &mut claims[index] {
            Claim::Zones(taken) => taken.push(zone),
            claim => *claim = Claim::Zones(vec![zone]),
        }
        return Ok(Binding {
            controller: index,
            zone: Some(zone),
            offset: z.offset,
            len: z.len,
            geometry: z.geometry.clone(),
        });
    }
    if found {
        Err(format!("zone \"{zone_name}\" of every controller matching \"{}\" is already used", spec.matcher))
    } else {
        let first = &controllers[candidates[0]];
        Err(format!(
            "controller \"{}\" has no zone \"{zone_name}\" (zones: {})",
            first.name,
            list(first.zones.iter().map(|z| z.name.as_str()))
        ))
    }
}

/// Derives render targets and statuses of an OpenRGB server.
///
/// Configured devices are bound in configuration order (see [`bind`]). With `auto_add`, every
/// controller that no configured device uses becomes a device of its own; these are stacked
/// in equal, non-overlapping full-width rows covering the canvas, in server order.
///
/// A controller that stands for a device a native USB backend drives (`settings.native`, only
/// for a server on this PC) is never added automatically: OpenRGB still talks to such a device
/// on its own (it keeps sending a HyperX microphone its colours, it resets a Fusion 2
/// controller when it starts), so it is reported as `disabled` with a warning instead, unless a
/// configured device uses it.
pub(crate) fn derive(
    peer: &str,
    specs: &[DeviceSpec],
    settings: &Settings,
    link: &Link,
    discovered: &Discovered,
) -> Derived {
    let controllers: &[Controller] = match discovered {
        Discovered::OpenRgb(c) => c,
        _ => &[],
    };
    let enumerated = matches!(discovered, Discovered::OpenRgb(_));
    let connected = link.state == ConnectionState::Connected;
    let mut claims = vec![Claim::Free; controllers.len()];
    let mut out = Derived::default();
    let status = |name: &str, led_count: Option<usize>| DeviceStatus {
        name: name.into(),
        backend: RgbBackend::Openrgb,
        state: link.state,
        led_count: led_count.and_then(|n| u32::try_from(n).ok()),
        error: link.error.clone(),
        controller: None,
    };

    for spec in specs {
        let mut entry = status(&spec.name, None);
        if enumerated {
            match bind(spec, controllers, &mut claims, peer) {
                Ok(b) => {
                    entry.led_count = u32::try_from(b.len).ok();
                    out.targets.push(Target {
                        name: spec.name.clone(),
                        placement: spec.placement.clone(),
                        calibration: spec.calibration,
                        led_count: b.len,
                        geometry: b.geometry,
                        // Zone indices come from a u16 count.
                        sink: Sink::OpenRgb {
                            controller: b.controller,
                            offset: b.offset,
                            zone: b.zone.map(|z| z as u32),
                        },
                    });
                }
                // While disconnected, the connection error is the more useful message.
                Err(message) if connected => {
                    entry.state = ConnectionState::Failed;
                    entry.error = Some(message);
                }
                Err(_) => {}
            }
        }
        out.statuses.push(Entry { key: StatusKey::Configured(spec.index), status: entry });
    }

    // Controllers of natively driven devices that no configured device uses.
    let native: Vec<(usize, &NativeDevice)> = (0..controllers.len())
        .filter(|&i| claims[i] == Claim::Free)
        .filter_map(|i| controllers[i].native(&settings.native).map(|n| (i, n)))
        .collect();
    if settings.auto_add && enumerated {
        let free: Vec<usize> = (0..controllers.len())
            .filter(|&i| {
                claims[i] == Claim::Free && controllers[i].led_count > 0 && native.iter().all(|(n, _)| *n != i)
            })
            .collect();
        let rows = free.len() as f32;
        let mut names: Vec<String> = Vec::with_capacity(free.len());
        for (row, &index) in free.iter().enumerate() {
            let c = &controllers[index];
            let duplicates =
                names.iter().filter(|n| n.as_str() == c.name || n.starts_with(&format!("{} #", c.name))).count();
            let name = if duplicates == 0 { c.name.clone() } else { format!("{} #{}", c.name, duplicates + 1) };
            out.targets.push(Target {
                name: name.clone(),
                placement: Placement::new(Rect::new(0.0, row as f32 / rows, 1.0, 1.0 / rows), LedLayout::Auto, false),
                calibration: Calibration::NEUTRAL,
                led_count: c.led_count,
                geometry: c.geometry.clone(),
                sink: Sink::OpenRgb { controller: index, offset: 0, zone: None },
            });
            let status = DeviceStatus { controller: Some(c.name.clone()), ..status(&name, Some(c.led_count)) };
            out.statuses.push(Entry { key: StatusKey::Auto(row), status });
            names.push(name);
        }
    }
    for (k, (index, device)) in native.into_iter().enumerate() {
        let c = &controllers[index];
        let error = format!(
            "OpenRGB still drives this device, which '{}' drives natively (backend = \"{}\"): Tessera leaves it out, \
             but OpenRGB keeps talking to it, so the two may fight over its lights – turn off the detection of \
             \"{}\" in OpenRGB (Settings → Supported Devices) and rescan (see docs/rgb.md, \"Native drivers next to \
             OpenRGB\")",
            device.name,
            backend_name(device.backend),
            c.name
        );
        out.statuses.push(Entry {
            key: StatusKey::Native(k),
            status: DeviceStatus {
                name: c.name.clone(),
                backend: RgbBackend::Openrgb,
                state: ConnectionState::Disabled,
                led_count: None,
                error: Some(error),
                controller: None,
            },
        });
    }
    out
}

/// The configuration name of a native backend.
fn backend_name(backend: RgbBackend) -> &'static str {
    match backend {
        RgbBackend::Qmk => "qmk",
        RgbBackend::Roccat => "roccat",
        RgbBackend::CorsairHydro => "corsair-hydro",
        RgbBackend::HyperxMic => "hyperx-mic",
        RgbBackend::GigabyteFusion2 => "gigabyte-fusion2",
        _ => "?",
    }
}

/// A received packet.
#[derive(Debug)]
struct Packet {
    header: Header,
    body: Vec<u8>,
}

/// A connection with packet framing.
#[derive(Debug)]
struct Conn {
    stream: TcpStream,
    peer: String,
    rbuf: Vec<u8>,
    wbuf: Vec<u8>,
    /// A `DEVICE_LIST_UPDATED` arrived since the flag was last cleared.
    list_updated: bool,
}

impl Conn {
    fn new(stream: TcpStream, peer: &str, timeout: Duration) -> Result<Self, WorkerError> {
        let setup = |s: &TcpStream| -> io::Result<()> {
            s.set_nodelay(true)?;
            s.set_write_timeout(Some(timeout))?;
            s.set_read_timeout(Some(timeout))
        };
        setup(&stream).map_err(|e| WorkerError::Failed(format!("cannot set up the connection to {peer}: {e}")))?;
        Ok(Self { stream, peer: peer.into(), rbuf: Vec::with_capacity(4096), wbuf: Vec::new(), list_updated: false })
    }

    fn io_error(&self, e: &io::Error) -> WorkerError {
        WorkerError::Failed(if net::is_timeout(e) {
            format!("OpenRGB server {} stopped responding", self.peer)
        } else {
            format!("connection to OpenRGB server {} lost: {e}", self.peer)
        })
    }

    fn closed(&self) -> WorkerError {
        WorkerError::Failed(format!("OpenRGB server {} closed the connection", self.peer))
    }

    fn protocol_error(&self, e: &ProtocolError) -> WorkerError {
        WorkerError::Failed(format!("unexpected data from OpenRGB server {}: {e}", self.peer))
    }

    /// Writes the packet in `wbuf`.
    fn flush(&mut self) -> Result<(), WorkerError> {
        self.stream.write_all(&self.wbuf).map_err(|e| self.io_error(&e))
    }

    /// Builds a packet into `wbuf` and writes it.
    fn send(&mut self, build: impl FnOnce(&mut Vec<u8>)) -> Result<(), WorkerError> {
        build(&mut self.wbuf);
        self.flush()
    }

    /// Takes one complete packet out of the receive buffer.
    fn parse(&mut self) -> Result<Option<Packet>, WorkerError> {
        let Some(head) = self.rbuf.first_chunk::<HEADER_LEN>() else {
            return Ok(None);
        };
        let header = Header::decode(head).map_err(|e| self.protocol_error(&e))?;
        // `size` is at most MAX_PACKET_SIZE, so this neither overflows nor grows unbounded.
        let total = HEADER_LEN + header.size as usize;
        if self.rbuf.len() < total {
            return Ok(None);
        }
        let body = self.rbuf[HEADER_LEN..total].to_vec();
        self.rbuf.drain(..total);
        if header.id == packet::DEVICE_LIST_UPDATED {
            self.list_updated = true;
        }
        Ok(Some(Packet { header, body }))
    }

    fn read_into_buffer(&mut self) -> Result<(), WorkerError> {
        let mut chunk = [0u8; 4096];
        match self.stream.read(&mut chunk) {
            Ok(0) => Err(self.closed()),
            Ok(n) => {
                self.rbuf.extend_from_slice(&chunk[..n]);
                Ok(())
            }
            Err(e) if net::is_timeout(&e) || e.kind() == io::ErrorKind::Interrupted => Ok(()),
            Err(e) => Err(self.io_error(&e)),
        }
    }

    /// Returns a packet if one is available, without blocking.
    fn poll(&mut self) -> Result<Option<Packet>, WorkerError> {
        if let Some(p) = self.parse()? {
            return Ok(Some(p));
        }
        self.stream.set_nonblocking(true).map_err(|e| self.io_error(&e))?;
        let read = self.read_into_buffer();
        let restored = self.stream.set_nonblocking(false);
        read?;
        restored.map_err(|e| self.io_error(&e))?;
        self.parse()
    }

    /// Waits for the next packet until `deadline` (`None` on timeout).
    fn recv(&mut self, deadline: Instant, stop: &AtomicBool) -> Result<Option<Packet>, WorkerError> {
        loop {
            if let Some(p) = self.parse()? {
                return Ok(Some(p));
            }
            if stop.load(Ordering::Acquire) {
                return Err(WorkerError::Stopped);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            // Short slices keep the stop request responsive.
            let slice = (deadline - now).clamp(Duration::from_millis(1), Duration::from_millis(250));
            self.stream.set_read_timeout(Some(slice)).map_err(|e| self.io_error(&e))?;
            self.read_into_buffer()?;
        }
    }

    /// Waits for reply `id` (from controller `dev_idx`, if given), skipping other packets.
    fn reply(
        &mut self,
        id: u32,
        dev_idx: Option<u32>,
        deadline: Instant,
        stop: &AtomicBool,
    ) -> Result<Option<Vec<u8>>, WorkerError> {
        while let Some(p) = self.recv(deadline, stop)? {
            if p.header.id == id && dev_idx.is_none_or(|i| i == p.header.dev_idx) {
                return Ok(Some(p.body));
            }
            trace!(id = p.header.id, "skipping OpenRGB packet while waiting for a reply");
        }
        Ok(None)
    }

    /// Lets the server process everything sent so far before the socket closes: shuts down the
    /// sending side and reads until the server closes too (bounded). Closing a socket with
    /// unread input would reset the connection and could drop the last frame.
    fn finish(mut self) {
        let _ = self.stream.shutdown(Shutdown::Write);
        let deadline = Instant::now() + LINGER;
        // The worker is stopping already; this wait is bounded by LINGER instead.
        let never = AtomicBool::new(false);
        while let Ok(Some(_)) = self.recv(deadline, &never) {}
    }
}

/// Outcome of one enumeration attempt.
enum Fetch {
    Done(Vec<Controller>),
    /// The device list changed while enumerating and a reply never came.
    Interrupted,
}

fn fetch(conn: &mut Conn, version: u32, ctx: &Ctx) -> Result<Fetch, WorkerError> {
    let stop = ctx.stop_flag();
    let no_reply = |conn: &Conn, what: &str| {
        if conn.list_updated {
            Ok(Fetch::Interrupted)
        } else {
            Err(WorkerError::Failed(format!("OpenRGB server {} did not answer the {what} request", conn.peer)))
        }
    };
    conn.send(protocol::request_controller_count)?;
    let deadline = Instant::now() + ctx.timing.reply;
    let Some(body) = conn.reply(packet::REQUEST_CONTROLLER_COUNT, None, deadline, stop)? else {
        return no_reply(conn, "controller count");
    };
    let count = protocol::parse_controller_count(&body).map_err(|e| conn.protocol_error(&e))?;
    let mut controllers = Vec::with_capacity(count as usize);
    for index in 0..count {
        conn.send(|b| protocol::request_controller_data(b, index, version))?;
        let deadline = Instant::now() + ctx.timing.reply;
        let Some(body) = conn.reply(packet::REQUEST_CONTROLLER_DATA, Some(index), deadline, stop)? else {
            return no_reply(conn, "controller data");
        };
        let data = protocol::parse_controller_data(&body, version).map_err(|e| conn.protocol_error(&e))?;
        controllers.push(Controller::new(data));
    }
    Ok(Fetch::Done(controllers))
}

/// The part of a controller this client drives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Owned {
    /// Not driven: the controller keeps whatever OpenRGB shows.
    #[default]
    Nothing,
    /// All LEDs, updated with one `UPDATELEDS`.
    Whole,
    /// These zones (ascending indices), each updated with `UPDATEZONELEDS`.
    Zones(Vec<u32>),
}

impl Owned {
    /// What the targets drive of controller `controller`.
    fn wanted(targets: &[Target], controller: usize) -> Self {
        let mut zones = Vec::new();
        for t in targets {
            match t.sink {
                Sink::OpenRgb { controller: c, zone: None, .. } if c == controller => return Self::Whole,
                Sink::OpenRgb { controller: c, zone: Some(z), .. } if c == controller => zones.push(z),
                _ => {}
            }
        }
        if zones.is_empty() {
            return Self::Nothing;
        }
        zones.sort_unstable();
        zones.dedup();
        Self::Zones(zones)
    }
}

/// Per-controller send state.
#[derive(Debug, Default)]
struct Slot {
    owned: Owned,
    /// `last` was sent on this connection (for the current ownership).
    sent: bool,
    /// Colours of all LEDs of the controller as last sent (LEDs outside owned zones are unused).
    last: Vec<Rgb>,
    /// Colours to send next.
    next: Vec<Rgb>,
}

/// An open connection to an OpenRGB server.
#[derive(Debug)]
pub(crate) struct Session {
    conn: Conn,
    version: u32,
    controllers: Arc<[Controller]>,
    slots: Vec<Slot>,
    enumerate_at: Option<Instant>,
}

impl Session {
    /// Enumerates the controllers, publishes them and takes over the targeted ones.
    fn enumerate(&mut self, ctx: &mut Ctx) -> Result<(), WorkerError> {
        let mut attempts = 0;
        let controllers = loop {
            attempts += 1;
            self.conn.list_updated = false;
            match fetch(&mut self.conn, self.version, ctx)? {
                Fetch::Done(list) if !self.conn.list_updated || attempts >= MAX_ENUMERATION_ATTEMPTS => break list,
                Fetch::Interrupted if attempts >= MAX_ENUMERATION_ATTEMPTS => {
                    let peer = &self.conn.peer;
                    return Err(WorkerError::Failed(format!(
                        "the controller list of OpenRGB server {peer} keeps changing"
                    )));
                }
                _ => {}
            }
            // The list changed while enumerating: wait for it to settle and start over.
            if !ctx.sleep_until(Instant::now() + ctx.timing.enumerate_debounce) {
                return Err(WorkerError::Stopped);
            }
        };
        debug!(
            "OpenRGB server {}: {} controller(s): {}",
            self.conn.peer,
            controllers.len(),
            list(controllers.iter().map(|c| c.name.as_str()))
        );
        self.controllers = controllers.into();
        self.slots = self.controllers.iter().map(|_| Slot::default()).collect();
        ctx.set_discovered(Discovered::OpenRgb(self.controllers.clone()));
        self.sync_ownership(ctx)
    }

    /// Switches newly driven controllers to direct mode (`SETCUSTOMMODE`, once per enumeration)
    /// and turns LEDs that are no longer driven off once.
    fn sync_ownership(&mut self, ctx: &Ctx) -> Result<(), WorkerError> {
        let (targets, _) = ctx.targets();
        let Self { conn, controllers, slots, .. } = self;
        for (index, (slot, controller)) in slots.iter_mut().zip(controllers.iter()).enumerate() {
            let wanted = Owned::wanted(&targets, index);
            if wanted == slot.owned {
                continue;
            }
            // The index is below MAX_CONTROLLERS.
            let dev_idx = index as u32;
            match (&slot.owned, &wanted) {
                (Owned::Nothing, _) => {
                    if !controller.direct {
                        warn!(
                            "OpenRGB controller \"{}\" has no Direct mode; it may not show per-LED colours",
                            controller.name
                        );
                    }
                    conn.send(|b| protocol::set_custom_mode(b, dev_idx))?;
                }
                (Owned::Whole, Owned::Whole) => {}
                (Owned::Whole, _) => {
                    let black = vec![BLACK; controller.led_count];
                    conn.send(|b| protocol::update_leds(b, dev_idx, &black))?;
                }
                (Owned::Zones(old), _) => {
                    for &zone in old {
                        let kept = match &wanted {
                            Owned::Whole => true,
                            Owned::Zones(new) => new.contains(&zone),
                            Owned::Nothing => false,
                        };
                        if let (false, Some(z)) = (kept, controller.zones.get(zone as usize)) {
                            let black = vec![BLACK; z.len];
                            conn.send(|b| protocol::update_zone_leds(b, dev_idx, zone, &black))?;
                        }
                    }
                }
            }
            slot.owned = wanted;
            slot.sent = false;
        }
        Ok(())
    }

    /// Fills each driven controller's `next` buffer from the frame (`None`: black).
    fn compose(&mut self, targets: &[Target], frame: Option<&Frame>) {
        for (slot, controller) in self.slots.iter_mut().zip(self.controllers.iter()) {
            slot.next.clear();
            if slot.owned != Owned::Nothing {
                slot.next.resize(controller.led_count, BLACK);
            }
        }
        let Some(frame) = frame else { return };
        let mut start = 0;
        for target in targets {
            let range = start..start + target.led_count;
            start = range.end;
            let Sink::OpenRgb { controller, offset, .. } = target.sink else { continue };
            let destination =
                self.slots.get_mut(controller).and_then(|s| s.next.get_mut(offset..offset + target.led_count));
            if let (Some(dst), Some(src)) = (destination, frame.colors.get(range)) {
                dst.copy_from_slice(src);
            }
        }
    }

    /// Sends the colours that changed: `UPDATELEDS` for whole controllers, `UPDATEZONELEDS` for
    /// each changed zone of controllers driven zone by zone.
    fn flush_changed(&mut self) -> Result<(), WorkerError> {
        let Self { conn, controllers, slots, .. } = self;
        for (index, (slot, controller)) in slots.iter_mut().zip(controllers.iter()).enumerate() {
            let dev_idx = index as u32;
            match &slot.owned {
                Owned::Nothing => continue,
                Owned::Whole => {
                    if slot.sent && slot.next == slot.last {
                        continue;
                    }
                    protocol::update_leds(&mut conn.wbuf, dev_idx, &slot.next);
                    conn.flush()?;
                }
                Owned::Zones(zones) => {
                    for &zone in zones {
                        let Some(z) = controller.zones.get(zone as usize) else { continue };
                        let range = z.offset..z.offset + z.len;
                        let Some(next) = slot.next.get(range.clone()) else { continue };
                        if slot.sent && slot.last.get(range) == Some(next) {
                            continue;
                        }
                        protocol::update_zone_leds(&mut conn.wbuf, dev_idx, zone, next);
                        conn.flush()?;
                    }
                }
            }
            std::mem::swap(&mut slot.next, &mut slot.last);
            slot.sent = true;
        }
        Ok(())
    }
}

/// The OpenRGB backend of one server.
#[derive(Debug)]
pub(crate) struct OpenRgb {
    host: String,
    port: u16,
    peer: String,
}

impl OpenRgb {
    pub(crate) fn new(host: String, port: u16) -> Self {
        let peer = net::peer(&host, port);
        Self { host, port, peer }
    }
}

impl Backend for OpenRgb {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let stream = net::connect(&self.host, self.port, ctx.timing.connect, Service::OpenRgb, ctx.stop_flag())?;
        let mut conn = Conn::new(stream, &self.peer, ctx.timing.io)?;
        conn.send(protocol::request_protocol_version)?;
        let deadline = Instant::now() + ctx.timing.version_reply;
        let server_version = match conn.reply(packet::REQUEST_PROTOCOL_VERSION, None, deadline, ctx.stop_flag())? {
            Some(body) => protocol::parse_u32(&body).map_err(|e| conn.protocol_error(&e))?,
            None => {
                debug!("OpenRGB server {}: no protocol version reply, assuming protocol 0", self.peer);
                0
            }
        };
        let version = server_version.min(protocol::CLIENT_PROTOCOL_VERSION);
        debug!("OpenRGB server {}: server protocol {server_version}, using {version}", self.peer);
        conn.send(protocol::set_client_name)?;
        let mut session = Session { conn, version, controllers: Arc::new([]), slots: Vec::new(), enumerate_at: None };
        session.enumerate(ctx)?;
        Ok(session)
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        if let Some(f) = frame {
            let total: usize = targets.iter().map(|t| t.led_count).sum();
            if f.topo_gen != generation || f.colors.len() != total {
                return Ok(()); // rendered for an outdated topology; the next frame will fit
            }
        }
        session.compose(&targets, frame);
        session.flush_changed()
    }

    fn tick(&mut self, session: &mut Session, ctx: &mut Ctx, specs_changed: bool) -> Result<(), WorkerError> {
        for _ in 0..MAX_DRAIN {
            match session.conn.poll()? {
                Some(p) if p.header.id != packet::DEVICE_LIST_UPDATED => {
                    trace!(id = p.header.id, "ignoring unsolicited OpenRGB packet");
                }
                Some(_) => {}
                None => break,
            }
        }
        if std::mem::take(&mut session.conn.list_updated) {
            session.enumerate_at.get_or_insert(Instant::now() + ctx.timing.enumerate_debounce);
        }
        if session.enumerate_at.is_some_and(|at| Instant::now() >= at) {
            session.enumerate_at = None;
            debug!("OpenRGB server {}: device list changed, enumerating again", self.peer);
            session.enumerate(ctx)?;
        } else if specs_changed {
            session.sync_ownership(ctx)?;
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        session.enumerate_at
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        session.compose(&[], None);
        if let Err(e) = session.flush_changed() {
            debug!("OpenRGB server {}: could not turn the LEDs off: {e}", self.peer);
        }
        session.conn.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::protocol::testing::TestController;
    use super::*;
    use crate::color::Calibration;

    fn controller(c: &TestController) -> Controller {
        Controller::new(protocol::parse_controller_data(&c.encode(3), 3).unwrap())
    }

    fn spec(index: usize, name: &str, matcher: &str, zone: Option<&str>) -> DeviceSpec {
        DeviceSpec {
            index,
            name: name.into(),
            placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), LedLayout::Horizontal, false),
            calibration: Calibration::NEUTRAL,
            matcher: matcher.into(),
            zone: zone.map(Into::into),
            led_count: None,
            razer: None,
            token: None,
            hid_match: None,
            layout_file: None,
        }
    }

    fn auto(auto_add: bool) -> Settings {
        Settings { auto_add, ..Settings::default() }
    }

    fn connected() -> Link {
        Link { state: ConnectionState::Connected, error: None }
    }

    fn discovered(cs: &[TestController]) -> Discovered {
        Discovered::OpenRgb(cs.iter().map(controller).collect())
    }

    #[test]
    fn controller_zones_and_geometry() {
        let mut t = TestController::new("Keyboard", &[("Keys", 4), ("Logo", 1), ("Empty", 0)]);
        t.zones[0].matrix = Some((2, 2, vec![0, 1, 2, 3]));
        let c = controller(&t);
        assert_eq!(c.led_count, 5);
        assert!(c.direct);
        assert_eq!(c.zones.iter().map(|z| (z.offset, z.len)).collect::<Vec<_>>(), [(0, 4), (4, 1), (5, 0)]);
        assert!(matches!(&*c.geometry, AutoGeometry::Zones(z) if z.len() == 3));
        assert!(matches!(&*c.zones[0].geometry, AutoGeometry::Zones(z) if z.len() == 1));
        assert_eq!(*c.zones[1].geometry, AutoGeometry::Line);
        // Without matrices the whole controller is a line.
        assert_eq!(*controller(&TestController::new("Strip", &[("A", 3)])).geometry, AutoGeometry::Line);
    }

    #[test]
    fn inconsistent_zone_counts_are_clipped() {
        let mut data = protocol::parse_controller_data(&TestController::new("X", &[("A", 3)]).encode(3), 3).unwrap();
        data.zones[0].leds_count = 1_000_000;
        data.zones.push(data.zones[0].clone());
        let c = Controller::new(data);
        assert_eq!(c.zones.iter().map(|z| (z.offset, z.len)).collect::<Vec<_>>(), [(0, 3), (3, 0)]);
    }

    #[test]
    fn configured_devices_bind_in_order() {
        let cs = [
            TestController::new("Corsair Vengeance", &[("Ram", 5)]),
            TestController::new("Corsair Vengeance", &[("Ram", 5)]),
            TestController::new("ASUS Aura Motherboard", &[("Header 1", 10), ("Header 2", 20)]),
        ];
        let specs = [
            spec(0, "Stick A", "vengeance", None),
            spec(1, "Stick B", "vengeance", None),
            spec(2, "Stick C", "vengeance", None),
            spec(3, "Fans", "aura", Some("header 2")),
            spec(4, "Pump", "aura", Some("header 1")),
            spec(5, "Fans again", "aura", Some("header 2")),
            spec(6, "Unknown", "razer", None),
            spec(7, "No zone", "aura", Some("argb")),
        ];
        let d = derive("127.0.0.1:6742", &specs, &auto(false), &connected(), &discovered(&cs));
        let sinks: Vec<(String, Sink, usize)> =
            d.targets.iter().map(|t| (t.name.clone(), t.sink, t.led_count)).collect();
        assert_eq!(
            sinks,
            [
                ("Stick A".into(), Sink::OpenRgb { controller: 0, offset: 0, zone: None }, 5),
                ("Stick B".into(), Sink::OpenRgb { controller: 1, offset: 0, zone: None }, 5),
                ("Fans".into(), Sink::OpenRgb { controller: 2, offset: 10, zone: Some(1) }, 20),
                ("Pump".into(), Sink::OpenRgb { controller: 2, offset: 0, zone: Some(0) }, 10),
            ]
        );
        let errors: Vec<Option<String>> = d.statuses.iter().map(|e| e.status.error.clone()).collect();
        assert_eq!(errors[..2], [None, None]);
        assert_eq!(
            errors[2].as_deref(),
            Some("every controller matching \"vengeance\" is already used by another device")
        );
        assert_eq!(
            errors[5].as_deref(),
            Some("zone \"header 2\" of every controller matching \"aura\" is already used")
        );
        assert_eq!(
            errors[6].as_deref(),
            Some(
                "no controller on 127.0.0.1:6742 matches \"razer\" (controllers: \"Corsair Vengeance\", \
                 \"Corsair Vengeance\", \"ASUS Aura Motherboard\")"
            )
        );
        assert_eq!(
            errors[7].as_deref(),
            Some("controller \"ASUS Aura Motherboard\" has no zone \"argb\" (zones: \"Header 1\", \"Header 2\")")
        );
        assert_eq!(d.statuses[3].status.led_count, Some(20));
        assert_eq!(d.statuses[3].status.state, ConnectionState::Connected);
        assert_eq!(d.statuses[2].status.state, ConnectionState::Failed);
    }

    #[test]
    fn whole_controller_devices_skip_controllers_without_leds() {
        let cs = [
            TestController::new("Strip", &[("A", 0)]),
            TestController::new("Strip", &[("A", 3)]),
            TestController::new("Dark", &[]),
        ];
        let specs = [spec(0, "Strip", "strip", None), spec(1, "Dark", "dark", None)];
        let d = derive("h:1", &specs, &auto(false), &connected(), &discovered(&cs));
        assert_eq!(d.targets.len(), 1);
        assert_eq!(d.targets[0].sink, Sink::OpenRgb { controller: 1, offset: 0, zone: None });
        assert_eq!(d.statuses[1].status.error.as_deref(), Some("controller \"Dark\" has no LEDs"));
    }

    #[test]
    fn ownership_is_whole_or_a_set_of_zones() {
        let target = |controller: usize, zone: Option<u32>| Target {
            name: String::new(),
            placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), LedLayout::Auto, false),
            calibration: Calibration::NEUTRAL,
            led_count: 1,
            geometry: Arc::new(AutoGeometry::Line),
            sink: Sink::OpenRgb { controller, offset: 0, zone },
        };
        let targets = [target(0, Some(3)), target(0, Some(1)), target(1, Some(2)), target(1, None), target(0, Some(1))];
        assert_eq!(Owned::wanted(&targets, 0), Owned::Zones(vec![1, 3]));
        assert_eq!(Owned::wanted(&targets, 1), Owned::Whole);
        assert_eq!(Owned::wanted(&targets, 2), Owned::Nothing);
    }

    #[test]
    fn auto_add_stacks_unclaimed_controllers_in_rows() {
        let cs = [
            TestController::new("Strip", &[("A", 4)]),
            TestController::new("Ram", &[("R", 2)]),
            TestController::new("Strip", &[("A", 3)]),
            TestController::new("Dark", &[("Z", 0)]),
            TestController::new("Strip", &[("A", 1)]),
        ];
        let specs = [spec(0, "My RAM", "ram", None)];
        let d = derive("h:1", &specs, &auto(true), &connected(), &discovered(&cs));
        let names: Vec<&str> = d.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["My RAM", "Strip", "Strip #2", "Strip #3"]);
        let rects: Vec<Rect> = d.targets[1..].iter().map(|t| t.placement.rect).collect();
        let third = 1.0 / 3.0;
        assert_eq!(
            rects,
            [Rect::new(0.0, 0.0, 1.0, third), Rect::new(0.0, third, 1.0, third), Rect::new(0.0, 2.0 / 3.0, 1.0, third)]
        );
        assert_eq!(d.statuses.len(), 4);
        assert_eq!(d.statuses[2].key, StatusKey::Auto(1));
        assert_eq!(d.statuses[2].status.led_count, Some(3));
        // Without auto_add only configured devices appear.
        assert_eq!(derive("h:1", &specs, &auto(false), &connected(), &discovered(&cs)).targets.len(), 1);
    }

    /// P5v5-M1: the controllers OpenRGB lists for devices that native backends drive are not
    /// added automatically but reported with a warning; the others are added as before.
    #[test]
    fn natively_driven_devices_are_not_added_but_reported() {
        let at = |name: &str, location: &str| TestController {
            location: location.into(),
            ..TestController::new(name, &[("Z", 2)])
        };
        let path =
            |ids: &str| format!(r"HID: \\?\hid#{ids}&mi_00#7&1a2b3c4d&0&0000#{{4d1e55b2-f16f-11cf-88cb-001111000030}}");
        let cs = [
            at("Trident Z Neo", "I2C: PIIX4 (0x2a)"),
            at("HyperX Quadcast S", &path("vid_03f0&pid_028c")),
            at("X570 AORUS ELITE", &path("vid_048d&pid_8297&col02")),
            at("Gigabyte RTX2070S Gaming OC", "I2C: NVIDIA GPU (0x47)"),
            at("ROCCAT Kone Aimo 16K", &path("vid_1e7d&pid_2e2c")),
            at("Corsair H115i Platinum", "HID: /dev/hidraw7"),
            at("Corsair K70 RGB Platinum", "HID: /dev/hidraw8"),
            at("Some Keyboard", &path("vid_feed&pid_6060")),
        ];
        let native = |name: &str, backend: RgbBackend, matcher: Option<&str>| NativeDevice {
            name: name.into(),
            backend,
            matcher: matcher.map(str::to_owned),
        };
        let settings = Settings {
            auto_add: true,
            native: vec![
                native("Mic", RgbBackend::HyperxMic, None),
                native("Board", RgbBackend::GigabyteFusion2, None),
                native("Mouse", RgbBackend::Roccat, Some("1e7d:2e27")),
                native("AIO", RgbBackend::CorsairHydro, None),
                native("Keys", RgbBackend::Qmk, Some("feed:6060")),
            ]
            .into(),
            ..Settings::default()
        };
        let d = derive("127.0.0.1:6742", &[], &settings, &connected(), &discovered(&cs));
        let added: Vec<&str> = d.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            added,
            ["Trident Z Neo", "Gigabyte RTX2070S Gaming OC", "ROCCAT Kone Aimo 16K", "Corsair K70 RGB Platinum"],
            "the mouse's match names another model"
        );
        let reported: Vec<(&str, ConnectionState, &str)> = d
            .statuses
            .iter()
            .filter(|e| matches!(e.key, StatusKey::Native(_)))
            .map(|e| (e.status.name.as_str(), e.status.state, e.status.error.as_deref().unwrap_or_default()))
            .collect();
        let names: Vec<&str> = reported.iter().map(|r| r.0).collect();
        assert_eq!(names, ["HyperX Quadcast S", "X570 AORUS ELITE", "Corsair H115i Platinum", "Some Keyboard"]);
        assert!(reported.iter().all(|r| r.1 == ConnectionState::Disabled));
        assert!(
            reported[0].2.contains("'Mic' drives natively (backend = \"hyperx-mic\")")
                && reported[0].2.contains("Supported Devices"),
            "{reported:?}"
        );
        // A configured OpenRGB device may still use such a controller (the user asked for it).
        let quadcast = spec(0, "Mic via OpenRGB", "quadcast", None);
        let d = derive("127.0.0.1:6742", &[quadcast], &settings, &connected(), &discovered(&cs));
        assert_eq!(d.targets[0].sink, Sink::OpenRgb { controller: 1, offset: 0, zone: None });
        assert!(!d.statuses.iter().any(|e| e.status.name == "HyperX Quadcast S"));
        // Without native devices (or with a remote server: see spec::plan) everything is added.
        assert_eq!(derive("h:1", &[], &auto(true), &connected(), &discovered(&cs)).targets.len(), cs.len());
    }

    #[test]
    fn statuses_follow_the_connection() {
        let specs = [spec(0, "Strip", "strip", None), spec(1, "Missing", "nothing", None)];
        // Before the first enumeration there are no targets.
        let failed = Link { state: ConnectionState::Failed, error: Some("connection refused".into()) };
        let d = derive("h:1", &specs, &auto(true), &failed, &Discovered::Nothing);
        assert!(d.targets.is_empty());
        assert!(d.statuses.iter().all(|e| e.status.error.as_deref() == Some("connection refused")));
        // After a disconnect the last enumeration is kept, but the connection error is shown.
        let cs = [TestController::new("Strip", &[("A", 4)])];
        let d = derive("h:1", &specs, &auto(true), &failed, &discovered(&cs));
        assert_eq!(d.targets.len(), 1);
        assert_eq!(d.statuses[0].status.led_count, Some(4));
        assert_eq!(d.statuses[1].status.error.as_deref(), Some("connection refused"));
        assert_eq!(d.statuses[1].status.state, ConnectionState::Failed);
    }

    #[test]
    fn names_are_listed_compactly() {
        assert_eq!(list(std::iter::empty()), "none");
        let many: Vec<String> = (0..10).map(|i| i.to_string()).collect();
        assert_eq!(list(many.iter().map(String::as_str)), "\"0\", \"1\", \"2\", \"3\", \"4\", \"5\", \"6\", \"7\", …");
    }
}

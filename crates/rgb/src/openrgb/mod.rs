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
#[cfg(test)]
mod review_p5a11;

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tessera_config::fx::{LedLayout, RgbBackend};
use tessera_config::openrgb as openrgb_names;
use tracing::{debug, trace, warn};

use self::protocol::{ControllerData, HEADER_LEN, Header, ProtocolError, packet};
use crate::color::{BLACK, Calibration, Rgb};
use crate::hid::{HidDevice, HidFilter};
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
/// The pause of [`Conn::recv`] while no data is waiting.
const RECV_PAUSE: Duration = Duration::from_millis(1);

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
    /// The HID interfaces of the USB device its location names, with their strings, as listed on
    /// this PC (`None`: not listed; only done for a server on this PC with natively driven
    /// devices, see [`Session::look_up_interfaces`]).
    pub interfaces: Option<Arc<[HidDevice]>>,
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
            interfaces: None,
        }
    }

    /// The USB ids its location names (`HID: \\?\hid#vid_03f0&pid_028c…`).
    fn usb_ids(&self) -> Option<(u16, u16)> {
        crate::hid::ids_from_path(self.location.trim())
    }

    /// The configured device of a native USB backend that drives the device this controller
    /// stands for: by the USB ids in its location and, for a device configured with a text
    /// `match` (or a QMK keyboard), the HID interfaces of those ids ([`NativeDevice::drives`]);
    /// for a HID device whose location names no ids, by its name.
    fn native<'a>(&self, native: &'a [NativeDevice]) -> Option<&'a NativeDevice> {
        let location = self.location.trim();
        let hid = location.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("hid:"));
        match self.usb_ids() {
            Some((vid, pid)) => {
                native.iter().find(|n| n.drives(vid, pid, &self.name_lower, self.interfaces.as_deref()))
            }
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

/// How the controller at `index` is listed when it is added automatically: its name, and for the
/// k-th of several controllers with the same name (in server order) "Name #k". A `match` of that
/// form binds exactly this controller (see [`candidates`]). The rules are those of
/// [`tessera_config::openrgb`], which the settings app follows as well.
fn listed_name(controllers: &[Controller], index: usize) -> String {
    let c = &controllers[index];
    let key = openrgb_names::name_key(&c.name);
    let k = 1 + controllers[..index].iter().filter(|o| openrgb_names::name_key(&o.name) == key).count();
    openrgb_names::listed_name(&c.name, k)
}

/// The controllers a device may bind, and whether its `match` picks one of several identical
/// controllers.
///
/// If `matcher` (lower case) is "Name #k" and no controller's name contains it, the k-th
/// controller called "Name" (trimmed, ignoring case) in server order
/// ([`openrgb_names::picked_copy`]): the one listed as "Name #k" when it is added automatically
/// ([`listed_name`]), so a device made from that entry drives that controller, whichever devices
/// come before it in the file. Otherwise every controller whose name contains `matcher`.
fn candidates(matcher: &str, controllers: &[Controller]) -> (Vec<usize>, bool) {
    match openrgb_names::picked_copy(matcher, controllers.iter().map(|c| c.name.as_str())) {
        Some((base, k)) => {
            let pick =
                (0..controllers.len()).filter(|&i| openrgb_names::name_key(&controllers[i].name) == base).nth(k - 1);
            (pick.into_iter().collect(), true)
        }
        None => ((0..controllers.len()).filter(|&i| controllers[i].name_lower.contains(matcher)).collect(), false),
    }
}

/// Binds a configured device to a controller (or one of its zones).
///
/// The device takes the first controller, in server order, whose name contains the device's
/// `match` (case-insensitive) and whose requested part is not taken by an earlier device. So
/// two devices with the same `match` bind to two identical controllers, and devices with
/// different zones can share a controller. A `match` "Name #k" takes the k-th controller called
/// "Name" (see [`candidates`]); [`derive`] binds such devices first.
fn bind(spec: &DeviceSpec, controllers: &[Controller], claims: &mut [Claim], peer: &str) -> Result<Binding, String> {
    let (candidates, pinned) = candidates(&spec.matcher, controllers);
    if candidates.is_empty() {
        if pinned && let Some((base, k)) = openrgb_names::copy_number(&spec.matcher) {
            let n = controllers.iter().filter(|c| openrgb_names::name_key(&c.name) == base).count();
            return Err(format!(
                "\"{}\" asks for controller #{k} called \"{base}\", but {peer} has {n} (controllers: {})",
                spec.matcher,
                list(controllers.iter().map(|c| c.name.as_str()))
            ));
        }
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
/// Configured devices are bound in configuration order (see [`bind`]), those whose `match` picks
/// one of several identical controllers ("Name #2") first. With `auto_add`, every controller
/// that no configured device uses becomes a device of its own, listed as [`listed_name`] says;
/// these are stacked in equal, non-overlapping full-width rows covering the canvas, in server
/// order.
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
        problem: link.problem,
        activity: crate::Activity::default(),
    };

    // Devices that pick one of several identical controllers ("Name #2") first, so that a device
    // before them in the file with a plain `match` cannot take their controller; then the others
    // in file order.
    let mut bound: Vec<Option<Result<Binding, String>>> = specs.iter().map(|_| None).collect();
    if enumerated {
        let pinned: Vec<bool> = specs.iter().map(|s| candidates(&s.matcher, controllers).1).collect();
        for pass in [true, false] {
            for (i, spec) in specs.iter().enumerate().filter(|&(i, _)| pinned[i] == pass) {
                bound[i] = Some(bind(spec, controllers, &mut claims, peer));
            }
        }
    }
    for (spec, result) in specs.iter().zip(bound) {
        let mut entry = status(&spec.name, None);
        match result {
            Some(Ok(b)) => {
                entry.led_count = u32::try_from(b.len).ok();
                out.targets.push(Target {
                    name: spec.name.clone(),
                    placement: spec.placement.clone(),
                    calibration: spec.calibration,
                    led_count: b.len,
                    geometry: b.geometry,
                    // Zone indices come from a u16 count.
                    sink: Sink::OpenRgb { controller: b.controller, offset: b.offset, zone: b.zone.map(|z| z as u32) },
                });
            }
            // While disconnected, the connection error is the more useful message.
            Some(Err(message)) if connected => {
                entry.state = ConnectionState::Failed;
                entry.error = Some(message);
                entry.problem = Some(crate::Problem::Config);
            }
            _ => {}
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
        for (row, &index) in free.iter().enumerate() {
            let c = &controllers[index];
            let name = listed_name(controllers, index);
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
                problem: Some(crate::Problem::Config),
                activity: crate::Activity::default(),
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

/// A wait for packets until a deadline ([`Conn::recv`]), over one or more calls.
#[derive(Debug)]
struct Wait {
    deadline: Instant,
    /// The read after the deadline was made: nothing more is read.
    over: bool,
}

impl Wait {
    const fn new(deadline: Instant) -> Self {
        Self { deadline, over: false }
    }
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
    /// Reads never use a timeout (`SO_RCVTIMEO`): on Windows a socket is in an undefined state
    /// after a receive timed out, and a later read failed with os error 997 or data sent by the
    /// server never arrived. Every read is non-blocking instead ([`Self::recv`], [`Self::poll`]).
    fn new(stream: TcpStream, peer: &str, timeout: Duration) -> Result<Self, WorkerError> {
        let setup = |s: &TcpStream| -> io::Result<()> {
            s.set_nodelay(true)?;
            s.set_write_timeout(Some(timeout))?;
            s.set_read_timeout(None)
        };
        setup(&stream).map_err(|e| {
            WorkerError::problem(crate::Problem::Internal, format!("cannot set up the connection to {peer}: {e}"))
        })?;
        Ok(Self { stream, peer: peer.into(), rbuf: Vec::with_capacity(4096), wbuf: Vec::new(), list_updated: false })
    }

    fn io_error(&self, e: &io::Error) -> WorkerError {
        if net::is_timeout(e) {
            WorkerError::problem(crate::Problem::NoReply, format!("OpenRGB server {} stopped responding", self.peer))
        } else {
            WorkerError::problem(
                crate::Problem::Unreachable,
                format!("connection to OpenRGB server {} lost: {e}", self.peer),
            )
        }
    }

    fn closed(&self) -> WorkerError {
        WorkerError::problem(crate::Problem::NoReply, format!("OpenRGB server {} closed the connection", self.peer))
    }

    fn protocol_error(&self, e: &ProtocolError) -> WorkerError {
        WorkerError::failed(format!("unexpected data from OpenRGB server {}: {e}", self.peer))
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

    /// Reads what the socket has (it is non-blocking while this runs); `false` if nothing was
    /// waiting.
    fn read_into_buffer(&mut self) -> Result<bool, WorkerError> {
        let mut chunk = [0u8; 4096];
        match self.stream.read(&mut chunk) {
            Ok(0) => Err(self.closed()),
            Ok(n) => {
                self.rbuf.extend_from_slice(&chunk[..n]);
                Ok(true)
            }
            Err(e) if net::is_timeout(&e) || e.kind() == io::ErrorKind::Interrupted => Ok(false),
            Err(e) => Err(self.io_error(&e)),
        }
    }

    /// Runs `read` with the socket non-blocking, and makes it blocking again for the writes.
    fn nonblocking<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, WorkerError>) -> Result<T, WorkerError> {
        self.stream.set_nonblocking(true).map_err(|e| self.io_error(&e))?;
        let result = read(self);
        let restored = self.stream.set_nonblocking(false);
        let value = result?;
        restored.map_err(|e| self.io_error(&e))?;
        Ok(value)
    }

    /// Returns a packet if one is available, without blocking.
    fn poll(&mut self) -> Result<Option<Packet>, WorkerError> {
        if let Some(p) = self.parse()? {
            return Ok(Some(p));
        }
        self.nonblocking(Self::read_into_buffer)?;
        self.parse()
    }

    /// Waits for the next packet until the deadline of `wait` (`None` on timeout). Reads are
    /// non-blocking, with a short pause while nothing is waiting, which also keeps the stop
    /// request responsive.
    ///
    /// Every read is followed by a look at the deadline. A read that began after it is the last
    /// one of `wait` ([`Wait::over`]): an answer that arrived while this thread stood still past
    /// the deadline (a loaded machine) is still taken, and a server that keeps sending other
    /// packets cannot make the wait last longer (later calls with the same `wait` only hand out
    /// the packets read already).
    fn recv(&mut self, wait: &mut Wait, stop: &AtomicBool) -> Result<Option<Packet>, WorkerError> {
        if let Some(p) = self.parse()? {
            return Ok(Some(p));
        }
        if wait.over {
            return Ok(None);
        }
        self.nonblocking(|conn| {
            loop {
                if let Some(p) = conn.parse()? {
                    return Ok(Some(p));
                }
                if stop.load(Ordering::Acquire) {
                    return Err(WorkerError::Stopped);
                }
                let expired = Instant::now() >= wait.deadline;
                let got = conn.read_into_buffer()?;
                if expired {
                    wait.over = true;
                    return conn.parse();
                }
                if !got {
                    std::thread::sleep(RECV_PAUSE);
                }
            }
        })
    }

    /// Waits for reply `id` (from controller `dev_idx`, if given), skipping other packets.
    fn reply(
        &mut self,
        id: u32,
        dev_idx: Option<u32>,
        deadline: Instant,
        stop: &AtomicBool,
    ) -> Result<Option<Vec<u8>>, WorkerError> {
        let mut wait = Wait::new(deadline);
        while let Some(p) = self.recv(&mut wait, stop)? {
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
        let mut wait = Wait::new(deadline);
        while let Ok(Some(_)) = self.recv(&mut wait, &never) {}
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
            Err(WorkerError::problem(
                crate::Problem::NoReply,
                format!("OpenRGB server {} did not answer the {what} request", conn.peer),
            ))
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
                    return Err(WorkerError::failed(format!(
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
        self.look_up_interfaces(ctx);
        ctx.set_discovered(Discovered::OpenRgb(self.controllers.clone()));
        self.sync_ownership(ctx)
    }

    /// Lists the HID interfaces (with their manufacturer and product strings) of the USB devices
    /// the controllers' locations name, for telling which controllers stand for natively driven
    /// devices ([`Controller::native`]). Only while the server is on this PC and native devices
    /// are configured (`Settings.native`), once per enumeration; reading the strings is a request
    /// to the device, so only the interfaces of those ids are read, and nothing is opened for
    /// writing. Returns whether anything was added.
    fn look_up_interfaces(&mut self, ctx: &Ctx) -> bool {
        if ctx.native().is_empty() || self.controllers.iter().all(|c| c.usb_ids().is_none() || c.interfaces.is_some()) {
            return false;
        }
        let mut ids: Vec<(u16, u16)> = self.controllers.iter().filter_map(Controller::usb_ids).collect();
        ids.sort_unstable();
        ids.dedup();
        let mut vids: Vec<u16> = ids.iter().map(|&(v, _)| v).collect();
        vids.dedup();
        let mut found: Vec<HidDevice> = Vec::new();
        for vid in vids {
            let pids = ids.iter().filter(|&&(v, _)| v == vid).map(|&(_, p)| p).collect();
            match ctx.timing.hid_bus.0.devices(&HidFilter { vid: Some(vid), pids, ..HidFilter::default() }) {
                Ok(list) => found.extend(list),
                Err(e) => {
                    debug!("OpenRGB server {}: cannot list the HID devices {vid:04x}: {e}", self.conn.peer);
                    return false;
                }
            }
        }
        let controllers: Vec<Controller> = self
            .controllers
            .iter()
            .map(|c| {
                let mut c = c.clone();
                if let Some((vid, pid)) = c.usb_ids() {
                    let own: Vec<HidDevice> = found.iter().filter(|d| (d.vid, d.pid) == (vid, pid)).cloned().collect();
                    c.interfaces = Some(own.into());
                }
                c
            })
            .collect();
        self.controllers = controllers.into();
        true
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
            // Native devices configured since the enumeration: look their interfaces up now.
            if session.look_up_interfaces(ctx) {
                ctx.set_discovered(Discovered::OpenRgb(session.controllers.clone()));
            }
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
        Link::connected()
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

    /// P12v2-N2: identical controllers are listed as "Name", "Name #2", … by their place among
    /// the controllers of that name (also when another one is configured), and `match = "Name
    /// #k"` binds exactly the k-th one, whatever comes before it in the file.
    #[test]
    fn identical_controllers_are_picked_by_their_copy_number() {
        let cs = [
            TestController::new("Trident Z Neo", &[("Stick", 4)]),
            TestController::new("Strip #2", &[("A", 2)]),
            TestController::new("Trident Z Neo", &[("Stick", 5)]),
            TestController::new("Trident Z Neo", &[("Stick", 6)]),
        ];
        let sinks = |specs: &[DeviceSpec]| {
            let d = derive("h:1", specs, &auto(true), &connected(), &discovered(&cs));
            let names: Vec<(String, usize)> = d
                .targets
                .iter()
                .map(|t| match t.sink {
                    Sink::OpenRgb { controller, .. } => (t.name.clone(), controller),
                    _ => (t.name.clone(), usize::MAX),
                })
                .collect();
            let errors: Vec<Option<String>> = d.statuses.iter().map(|e| e.status.error.clone()).collect();
            (names, errors)
        };
        // Nothing configured: the three sticks by their place, the strip under its own name.
        let (all, _) = sinks(&[]);
        assert_eq!(
            all,
            [
                ("Trident Z Neo".into(), 0),
                ("Strip #2".into(), 1),
                ("Trident Z Neo #2".into(), 2),
                ("Trident Z Neo #3".into(), 3)
            ]
        );
        // "#3" first in the file, then a plain match, then "#2": each takes its own stick, the
        // plain one the first free.
        let specs = [
            spec(0, "Third", "trident z neo #3", None),
            spec(1, "Plain", "trident", None),
            spec(2, "Second", "trident z neo #2", None),
        ];
        let (bound, errors) = sinks(&specs);
        assert_eq!(bound[..3], [("Third".into(), 3), ("Plain".into(), 0), ("Second".into(), 2)]);
        assert_eq!(errors, [None, None, None, None], "the strip is added automatically");
        assert_eq!(bound[3], ("Strip #2".into(), 1));
        // Only the second stick configured: the others keep the names they had.
        let (bound, _) = sinks(&[spec(0, "Mine", "Trident Z Neo #2".to_lowercase().as_str(), None)]);
        let names: Vec<&str> = bound.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(names, ["Mine", "Trident Z Neo", "Strip #2", "Trident Z Neo #3"]);
        // A controller whose name contains the whole `match` is matched as before ("Strip #2").
        let (bound, _) = sinks(&[spec(0, "S", "strip #2", None)]);
        assert_eq!(bound[0], ("S".into(), 1));
        // There is no fourth stick; "#0" is no copy number.
        let (_, errors) =
            sinks(&[spec(0, "Fourth", "trident z neo #4", None), spec(1, "Zero", "trident z neo #0", None)]);
        assert_eq!(
            errors[0].as_deref(),
            Some(
                "\"trident z neo #4\" asks for controller #4 called \"trident z neo\", but h:1 has 3 (controllers: \
                 \"Trident Z Neo\", \"Strip #2\", \"Trident Z Neo\", \"Trident Z Neo\")"
            )
        );
        assert!(errors[1].as_deref().is_some_and(|e| e.starts_with("no controller on h:1 matches")), "{errors:?}");
        // Two devices for the same stick: the second one finds it taken.
        let (_, errors) = sinks(&[spec(0, "A", "trident z neo #2", None), spec(1, "B", "trident z neo #2", None)]);
        assert_eq!(
            errors[1].as_deref(),
            Some("every controller matching \"trident z neo #2\" is already used by another device")
        );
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
        let failed = Link::failed(crate::Problem::Refused, "connection refused");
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

    /// A loopback pair: the client side as a [`Conn`], and the server side. On a loaded Windows
    /// machine a connection to a listening socket of this machine sometimes never completes;
    /// only that setup is tried again, and the server side is the one of the client that
    /// connected (an attempt given up may still be accepted).
    fn pair() -> (Conn, TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = (0..10)
            .find_map(|_| TcpStream::connect_timeout(&address, Duration::from_secs(5)).ok())
            .unwrap_or_else(|| panic!("no connection on {address}"));
        let server = loop {
            let (server, peer) = listener.accept().unwrap();
            if peer == client.local_addr().unwrap() {
                break server;
            }
        };
        (Conn::new(client, "test", Duration::from_secs(60)).unwrap(), server)
    }

    /// P5v9-N2: waiting for an answer never sets a receive timeout (`SO_RCVTIMEO`), after which
    /// a Windows socket is in an undefined state; the socket is blocking again for the writes.
    #[test]
    fn waiting_leaves_no_receive_timeout_behind() {
        let (mut conn, mut server) = pair();
        let never = AtomicBool::new(false);
        assert!(conn.recv(&mut Wait::new(Instant::now() + Duration::from_millis(30)), &never).unwrap().is_none());
        assert_eq!(conn.stream.read_timeout().unwrap(), None);
        // A packet that comes after many empty reads arrives whole.
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            server.write_all(&protocol::testing::packet(7, 9999, &[1, 2, 3])).unwrap();
            server
        });
        let p = conn.recv(&mut Wait::new(Instant::now() + Duration::from_secs(60)), &never).unwrap().unwrap();
        assert_eq!((p.header.dev_idx, p.header.id, p.body), (7, 9999, vec![1, 2, 3]));
        let mut server = writer.join().unwrap();
        assert_eq!(conn.stream.read_timeout().unwrap(), None);
        // Blocking for the writes: a large packet is written whole while the server reads.
        let reader = std::thread::spawn(move || {
            let mut got = vec![0u8; HEADER_LEN + (1 << 20)];
            server.read_exact(&mut got).map(|()| got.len())
        });
        let big = protocol::testing::packet(0, 9999, &vec![5; 1 << 20]);
        conn.send(|b| {
            b.clear();
            b.extend_from_slice(&big);
        })
        .unwrap();
        assert_eq!(reader.join().unwrap().unwrap(), HEADER_LEN + (1 << 20));
    }

    /// P5v9-N2: many waits that end without data, while packets come at random gaps, lose
    /// nothing (with `SO_RCVTIMEO` reads, Windows failed some with os error 997 or dropped data).
    #[test]
    fn short_waits_lose_no_packet() {
        waits_lose_no_packet(4, Duration::from_millis(1500));
    }

    /// [`short_waits_lose_no_packet`] as long as the measurement of the review
    /// (`tests::review_p5a9::info_p5a9_reads_with_a_timeout_lose_no_data`, which reads with
    /// `SO_RCVTIMEO` and lost data in 2–3 of 8 pairs): eight pairs for 20 s.
    #[test]
    #[ignore = "long: 20 s"]
    fn short_waits_lose_no_packet_for_20_s() {
        waits_lose_no_packet(8, Duration::from_secs(20));
    }

    /// `pairs` loopback pairs; for `span` the server sends numbered packets at random gaps of
    /// 0–2 ms while the client waits for each with a deadline of 1 ms.
    fn waits_lose_no_packet(pairs: u64, span: Duration) {
        let pairs: Vec<_> = (1..=pairs)
            .map(|seed| {
                std::thread::spawn(move || {
                    let (mut conn, mut server) = pair();
                    let writer = std::thread::spawn(move || {
                        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
                        let start = Instant::now();
                        let mut n = 0u32;
                        while start.elapsed() < span {
                            if server.write_all(&protocol::testing::packet(n, 9999, &[0; 48])).is_err() {
                                break;
                            }
                            n += 1;
                            x ^= x << 13;
                            x ^= x >> 7;
                            x ^= x << 17;
                            std::thread::sleep(Duration::from_micros(x % 2001));
                        }
                        n
                    });
                    let never = AtomicBool::new(false);
                    let (mut next, mut empty) = (0u32, 0u32);
                    let give_up = Instant::now() + span + Duration::from_secs(60);
                    let end = loop {
                        assert!(Instant::now() < give_up, "the connection did not end ({next} packets)");
                        match conn.recv(&mut Wait::new(Instant::now() + Duration::from_millis(1)), &never) {
                            Ok(Some(p)) => {
                                assert_eq!(p.header.dev_idx, next, "lost or reordered");
                                next += 1;
                            }
                            Ok(None) => empty += 1,
                            Err(e) => break e,
                        }
                    };
                    let sent = writer.join().unwrap();
                    (sent, next, empty, end)
                })
            })
            .collect();
        for p in pairs {
            let (sent, received, empty, end) = p.join().unwrap();
            eprintln!("sent {sent}, received {received}, {empty} waits without data, then {end:?}");
            assert!(matches!(&end, WorkerError::Failed(e) if e.message.ends_with("closed the connection")), "{end:?}");
            assert_eq!(received, sent, "{empty} waits without data");
            assert!(empty > 0, "the waits did end without data");
        }
    }

    /// P5v10-N3: an answer that is waiting is taken even if the deadline passed meanwhile (the
    /// worker thread stood still after its request).
    #[test]
    fn an_answer_that_came_is_taken_after_the_deadline() {
        let (mut conn, mut server) = pair();
        server.write_all(&protocol::testing::packet(3, 9999, &[1])).unwrap();
        // Until the packet is there (a blocking peek on a clone of the client's socket).
        conn.stream.try_clone().unwrap().peek(&mut [0u8; 1]).unwrap();
        let never = AtomicBool::new(false);
        let p = conn.recv(&mut Wait::new(Instant::now()), &never).unwrap().unwrap();
        assert_eq!((p.header.dev_idx, p.header.id, p.body), (3, 9999, vec![1]));
    }

    /// P5v11-N1: a wait that keeps getting other packets ends at its deadline: the packets read
    /// once it passed are handed out, then `recv` returns `None` without reading more.
    #[test]
    fn a_wait_reads_once_after_its_deadline() {
        let (mut conn, mut server) = pair();
        let flood = {
            let mut block = Vec::new();
            while block.len() < 64 * 1024 {
                block.extend_from_slice(&protocol::testing::packet(0, 9999, &[7; 100]));
            }
            std::thread::spawn(move || while server.write_all(&block).is_ok() {})
        };
        let never = AtomicBool::new(false);
        let mut wait = Wait::new(Instant::now() + Duration::from_millis(100));
        let t = Instant::now();
        let mut packets = 0u32;
        while conn.recv(&mut wait, &never).unwrap().is_some() {
            packets += 1;
            assert!(t.elapsed() < Duration::from_secs(5), "{packets} packets, still waiting");
        }
        assert!(wait.over);
        assert!(conn.recv(&mut wait, &never).unwrap().is_none(), "nothing is read after the last read");
        drop(conn);
        let _ = flood.join();
    }
}

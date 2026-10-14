//! QMK keyboards whose firmware contains Tessera's RGB module (`firmware/qmk/tessera_rgb.c`).
//!
//! The module speaks a small protocol over QMK's raw HID interface (usage page `0xFF60`, usage
//! `0x61`, 32-byte reports; numbers are little endian). The command bytes are outside the ranges
//! VIA and Vial use, so the module works next to them:
//!
//! | Request | Reply |
//! |---|---|
//! | `E0 'T' 'S' 'R' version` (hello) | `E0 'T' 'S' 'R' version count_lo count_hi per_packet` |
//! | `E1 start_lo start_hi` (LED info) | `E1 start_lo start_hi n (x y flags)×n` – QMK's `g_led_config` |
//! | `E2 start_lo start_hi n (r g b)×n` (set LEDs) | none |
//! | `E3` (release) | none |
//!
//! After the first `E2` the firmware shows the received colours instead of its own effect. It
//! returns to its own effect on `E3` and on its own after a short time without frames
//! (`TESSERA_RGB_TIMEOUT`, 2.5 s by default), so a crashed or stopped Tessera never leaves the
//! keyboard frozen. Tessera repeats the frame every [`KEEPALIVE`] while nothing changes.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::DeviceStatus;
use crate::color::Rgb;
use crate::mapping::AutoGeometry;
use crate::spec::DeviceSpec;
use crate::worker::{Backend, Ctx, Derived, Discovered, Entry, Frame, Link, Sink, StatusKey, Target, WorkerError};

/// Raw HID usage page of QMK's raw HID interface.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const USAGE_PAGE: u16 = 0xFF60;
/// Raw HID usage of QMK's raw HID interface.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const USAGE: u16 = 0x61;
/// Payload size of a raw HID report (QMK's `RAW_EPSIZE`).
pub(crate) const REPORT_LEN: usize = 32;
/// Version of the protocol this driver speaks.
pub(crate) const PROTOCOL_VERSION: u8 = 1;
/// LEDs per `E1`/`E2` report: 4 header bytes plus 3 bytes per LED fit into 32 bytes.
pub(crate) const PER_PACKET: usize = 9;
/// Largest LED count accepted from a keyboard.
pub(crate) const MAX_LEDS: u16 = 1024;
/// The frame is repeated this long after the last send while nothing changes (the firmware
/// gives the LEDs back after 2.5 s without frames).
pub(crate) const KEEPALIVE: Duration = Duration::from_millis(1000);
/// How long to wait for the reply to a request.
const REPLY_TIMEOUT: Duration = Duration::from_millis(300);

const HELLO: u8 = 0xE0;
const LED_INFO: u8 = 0xE1;
const SET_LEDS: u8 = 0xE2;
const RELEASE: u8 = 0xE3;
const MAGIC: [u8; 3] = *b"TSR";

/// One raw HID report (without the report id byte Windows adds).
pub(crate) type Report = [u8; REPORT_LEN];

/// The hello request.
pub(crate) fn hello() -> Report {
    let mut r = [0; REPORT_LEN];
    r[0] = HELLO;
    r[1..4].copy_from_slice(&MAGIC);
    r[4] = PROTOCOL_VERSION;
    r
}

/// What a keyboard answers to [`hello`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Hello {
    pub version: u8,
    pub led_count: u16,
    pub per_packet: u8,
}

/// Parses the reply to [`hello`]; `None` for any other report.
pub(crate) fn parse_hello(r: &Report) -> Option<Hello> {
    (r[0] == HELLO && r[1..4] == MAGIC).then(|| Hello {
        version: r[4],
        led_count: u16::from_le_bytes([r[5], r[6]]),
        per_packet: r[7],
    })
}

/// The LED info request for the LEDs from `start` on.
pub(crate) fn led_info(start: u16) -> Report {
    let mut r = [0; REPORT_LEN];
    r[0] = LED_INFO;
    r[1..3].copy_from_slice(&start.to_le_bytes());
    r
}

/// The position of one LED as QMK reports it: `x` 0..=224, `y` 0..=64, and its flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LedPoint {
    pub x: u8,
    pub y: u8,
    pub flags: u8,
}

/// Parses the reply to [`led_info`]`(start)`; `None` for any other report.
pub(crate) fn parse_led_info(r: &Report, start: u16) -> Option<Vec<LedPoint>> {
    if r[0] != LED_INFO || u16::from_le_bytes([r[1], r[2]]) != start {
        return None;
    }
    let n = usize::from(r[3]).min(PER_PACKET);
    Some((0..n).map(|i| LedPoint { x: r[4 + i * 3], y: r[5 + i * 3], flags: r[6 + i * 3] }).collect())
}

/// Sets the LEDs `start..start + colors.len()` (at most [`PER_PACKET`] colours).
pub(crate) fn set_leds(start: u16, colors: &[Rgb]) -> Report {
    let colors = &colors[..colors.len().min(PER_PACKET)];
    let mut r = [0; REPORT_LEN];
    r[0] = SET_LEDS;
    r[1..3].copy_from_slice(&start.to_le_bytes());
    r[3] = u8::try_from(colors.len()).unwrap_or(0);
    for (i, c) in colors.iter().enumerate() {
        r[4 + i * 3..7 + i * 3].copy_from_slice(c);
    }
    r
}

/// Gives the LEDs back to the keyboard's own effect.
pub(crate) fn release() -> Report {
    let mut r = [0; REPORT_LEN];
    r[0] = RELEASE;
    r
}

/// A raw HID interface on the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HidDevice {
    /// Platform path used to open it.
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub manufacturer: String,
    pub product: String,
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
}

/// An open raw HID interface.
pub(crate) trait HidLink: Send {
    /// Sends one report.
    fn write(&mut self, report: &Report) -> io::Result<()>;
    /// Receives the next report, `None` after `timeout`.
    fn read(&mut self, timeout: Duration) -> io::Result<Option<Report>>;
}

/// Lists and opens raw HID interfaces.
pub(crate) trait HidBus: Send + Sync {
    /// The raw HID interfaces of QMK keyboards (usage page/usage of [`USAGE_PAGE`]/[`USAGE`]).
    fn devices(&self) -> io::Result<Vec<HidDevice>>;
    /// Opens one of them.
    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>>;
}

/// The HID bus the workers use (the system's; tests substitute a simulated one).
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

impl HidBus for SystemBus {
    fn devices(&self) -> io::Result<Vec<HidDevice>> {
        #[cfg(windows)]
        {
            crate::qmk_hid::devices()
        }
        #[cfg(not(windows))]
        {
            Err(io::Error::new(io::ErrorKind::Unsupported, "QMK keyboards are only supported on Windows"))
        }
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        #[cfg(windows)]
        {
            crate::qmk_hid::open(device)
        }
        #[cfg(not(windows))]
        {
            let _ = device;
            Err(io::Error::new(io::ErrorKind::Unsupported, "QMK keyboards are only supported on Windows"))
        }
    }
}

/// A keyboard after the handshake.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Keyboard {
    pub label: String,
    /// LED positions in LED order (QMK units, y down).
    pub points: Vec<[f32; 2]>,
}

/// Computes the target and the status of the (single) configured keyboard.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let keyboard = match discovered {
        Discovered::Qmk(k) => Some(k),
        _ => None,
    };
    if let Some(k) = keyboard.filter(|k| !k.points.is_empty()) {
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: k.points.len(),
            geometry: Arc::new(AutoGeometry::points(&k.points)),
            sink: Sink::Qmk,
        });
    }
    out.statuses.push(Entry {
        key: StatusKey::Configured(spec.index),
        status: DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::Qmk,
            state: link.state,
            led_count: keyboard.map(|k| u32::try_from(k.points.len()).unwrap_or(u32::MAX)),
            error: link.error.clone(),
        },
    });
    out
}

/// An open keyboard.
pub(crate) struct Session {
    link: Box<dyn HidLink>,
    label: String,
    /// Colours last sent per LED (`None` until the first frame).
    sent: Option<Vec<Rgb>>,
    last_send: Option<Instant>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("label", &self.label).field("last_send", &self.last_send).finish()
    }
}

/// The worker of one configured keyboard.
#[derive(Debug)]
pub(crate) struct Qmk {
    matcher: Option<String>,
}

impl Qmk {
    pub(crate) fn new(matcher: Option<String>) -> Self {
        Self { matcher }
    }

    /// Opens the first matching keyboard that answers the handshake.
    fn connect(&self, bus: &dyn HidBus) -> Result<(Box<dyn HidLink>, Keyboard), WorkerError> {
        let all = bus.devices().map_err(|e| WorkerError::Failed(format!("cannot list the HID devices: {e}")))?;
        let candidates: Vec<&HidDevice> =
            all.iter().filter(|d| self.matcher.as_deref().is_none_or(|m| d.matches(m))).collect();
        let mut problems = Vec::new();
        for device in &candidates {
            match handshake(bus, device) {
                Ok(found) => return Ok(found),
                Err(e) => {
                    debug!("QMK keyboard {}: {e}", device.label());
                    problems.push(format!("{}: {e}", device.label()));
                }
            }
        }
        let wanted = self.matcher.as_deref().map(|m| format!(" matching '{m}'")).unwrap_or_default();
        Err(WorkerError::Failed(if problems.is_empty() {
            format!(
                "no QMK keyboard{wanted} with raw HID found – is it connected, and is Tessera's RGB module in its \
                 firmware (see docs/rgb.md)?"
            )
        } else {
            format!("no QMK keyboard{wanted} answered: {}", problems.join("; "))
        }))
    }

    /// Sends the LEDs whose colours differ from `sent` (all of them if `all`), packet by packet.
    fn send_colors(session: &mut Session, colors: &[Rgb], all: bool) -> Result<(), WorkerError> {
        let previous = session.sent.as_deref().filter(|p| p.len() == colors.len());
        for (chunk, part) in colors.chunks(PER_PACKET).enumerate() {
            let start = chunk * PER_PACKET;
            let unchanged = previous.is_some_and(|p| p[start..start + part.len()] == *part);
            if unchanged && !all {
                continue;
            }
            let start = u16::try_from(start).map_err(|_| WorkerError::Failed("too many LEDs".into()))?;
            session
                .link
                .write(&set_leds(start, part))
                .map_err(|e| WorkerError::Failed(format!("cannot send to {}: {e}", session.label)))?;
        }
        session.sent = Some(colors.to_vec());
        session.last_send = Some(Instant::now());
        Ok(())
    }
}

/// Opens `device`, checks the protocol and reads the LED positions.
fn handshake(bus: &dyn HidBus, device: &HidDevice) -> Result<(Box<dyn HidLink>, Keyboard), String> {
    let mut link = bus.open(device).map_err(|e| format!("cannot open it: {e}"))?;
    link.write(&hello()).map_err(|e| format!("cannot send to it: {e}"))?;
    let hello = request(link.as_mut(), parse_hello)?
        .ok_or_else(|| "no answer – Tessera's RGB module is not in its firmware".to_owned())?;
    if hello.version != PROTOCOL_VERSION {
        return Err(format!(
            "its firmware module speaks protocol {} (this Tessera speaks {PROTOCOL_VERSION}): update the module",
            hello.version
        ));
    }
    if hello.led_count == 0 || hello.led_count > MAX_LEDS {
        return Err(format!("it reports {} LEDs", hello.led_count));
    }
    let mut points = Vec::with_capacity(usize::from(hello.led_count));
    while points.len() < usize::from(hello.led_count) {
        let start = u16::try_from(points.len()).map_err(|_| "too many LEDs".to_owned())?;
        link.write(&led_info(start)).map_err(|e| format!("cannot send to it: {e}"))?;
        let batch = request(link.as_mut(), |r| parse_led_info(r, start))?
            .ok_or_else(|| "it did not report its LED positions".to_owned())?;
        if batch.is_empty() {
            return Err(format!("it reports no position for LED {start}"));
        }
        points.extend(batch.iter().map(|p| [f32::from(p.x), f32::from(p.y)]));
    }
    points.truncate(usize::from(hello.led_count));
    Ok((link, Keyboard { label: device.label(), points }))
}

/// Reads reports until `parse` accepts one or [`REPLY_TIMEOUT`] passes (other reports, e.g. VIA
/// replies, are skipped).
fn request<T>(link: &mut dyn HidLink, parse: impl Fn(&Report) -> Option<T>) -> Result<Option<T>, String> {
    let deadline = Instant::now() + REPLY_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        match link.read(left).map_err(|e| format!("cannot read from it: {e}"))? {
            Some(r) => {
                if let Some(v) = parse(&r) {
                    return Ok(Some(v));
                }
            }
            None => return Ok(None),
        }
    }
}

impl Backend for Qmk {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let bus = ctx.timing.qmk_bus.clone();
        let (link, keyboard) = self.connect(bus.0.as_ref())?;
        let label = keyboard.label.clone();
        ctx.set_discovered(Discovered::Qmk(Arc::new(keyboard)));
        Ok(Session { link, label, sent: None, last_send: None })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        let Some(target) = targets.first() else { return Ok(()) };
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == target.led_count => {
                Self::send_colors(session, &f.colors, false)
            }
            Some(_) => Ok(()),
            None => {
                let black = vec![[0; 3]; target.led_count];
                Self::send_colors(session, &black, false)
            }
        }
    }

    fn tick(&mut self, session: &mut Session, _ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        let due = session.last_send.is_some_and(|t| t.elapsed() >= KEEPALIVE);
        if due && let Some(colors) = session.sent.clone() {
            Self::send_colors(session, &colors, true)?;
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        session.sent.as_ref().and(session.last_send).map(|t| t + KEEPALIVE)
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        // The keyboard shows its own effect again.
        if let Err(e) = session.link.write(&release()) {
            debug!("{}: cannot give the LEDs back: {e}", session.label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_round_trip() {
        let h = hello();
        assert_eq!(&h[..5], &[0xE0, b'T', b'S', b'R', PROTOCOL_VERSION]);
        let mut reply = [0; REPORT_LEN];
        reply[..8].copy_from_slice(&[0xE0, b'T', b'S', b'R', 1, 0x2C, 0x01, 9]);
        assert_eq!(parse_hello(&reply), Some(Hello { version: 1, led_count: 300, per_packet: 9 }));
        assert_eq!(parse_hello(&led_info(0)), None);

        assert_eq!(&led_info(0x0102)[..3], &[0xE1, 0x02, 0x01]);
        let mut info = [0; REPORT_LEN];
        info[..10].copy_from_slice(&[0xE1, 9, 0, 2, 10, 20, 4, 30, 40, 1]);
        assert_eq!(
            parse_led_info(&info, 9),
            Some(vec![LedPoint { x: 10, y: 20, flags: 4 }, LedPoint { x: 30, y: 40, flags: 1 }])
        );
        assert_eq!(parse_led_info(&info, 0), None, "a reply for another start index");

        let colors: Vec<Rgb> = (0..12u8).map(|i| [i, i + 1, i + 2]).collect();
        let r = set_leds(18, &colors);
        assert_eq!(&r[..4], &[0xE2, 18, 0, 9], "at most nine LEDs per report");
        assert_eq!(&r[4..7], &[0, 1, 2]);
        assert_eq!(&r[28..31], &[8, 9, 10]);
        assert_eq!(release()[0], 0xE3);
    }

    #[test]
    fn devices_match_by_name_or_id() {
        let d = HidDevice {
            path: "p".into(),
            vid: 0xFEED,
            pid: 0x6060,
            manufacturer: "Keebs Inc".into(),
            product: "Corne RGB".into(),
        };
        assert!(d.matches("corne"));
        assert!(d.matches("keebs inc corne"));
        assert!(d.matches("FEED:6060"));
        assert!(d.matches(" feed : 6060 "));
        assert!(!d.matches("feed:6061"));
        assert!(!d.matches("planck"));
        assert_eq!(d.label(), "Keebs Inc Corne RGB (feed:6060)");
    }
}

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
//! keyboard frozen. Tessera repeats the frame [`KEEPALIVE`] after the last report it sent, also
//! while the frames it gets do not change.
//!
//! Keyboards with SignalRGB's QMK module (SRGBmods/QMK_Community_Module, protocol 1.0.x) work
//! too, so they need no new firmware: `22` (protocol version, reply `22 1 0 x`), `27` (LED count,
//! reply `27 n`), `25`/`26` (SignalRGB mode on/off: off reloads the keyboard's saved effect) and
//! `24 index n (r g b)×n` (at most nine LEDs, no reply). That module reports no LED positions
//! (they come from the keyboard's `keyboard.json`, see `layout_file`) and has no timeout, so
//! Tessera sends it no keepalive and always switches the mode off when it stops.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::DeviceStatus;
use crate::color::Rgb;
use crate::hid::{Claim, Claims, HidBus, HidDevice, HidFilter, HidLink, Selector, skipped_message};
use crate::mapping::AutoGeometry;
use crate::spec::DeviceSpec;
use crate::worker::{
    Backend, Ctx, Derived, Discovered, Entry, Failure, Frame, Link, Sink, StatusKey, Target, WorkerError,
};

/// Raw HID usage page of QMK's raw HID interface.
pub(crate) const USAGE_PAGE: u16 = 0xFF60;
/// Raw HID usage of QMK's raw HID interface.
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

const SRGB_PROTOCOL_VERSION: u8 = 0x22;
const SRGB_STREAM: u8 = 0x24;
const SRGB_ENABLE: u8 = 0x25;
const SRGB_DISABLE: u8 = 0x26;
const SRGB_TOTAL_LEDS: u8 = 0x27;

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

/// Which firmware module a keyboard has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocol {
    /// Tessera's module (`firmware/qmk/tessera_rgb.c`).
    Tessera,
    /// SignalRGB's module.
    SignalRgb,
}

/// A SignalRGB request without arguments (version, LED count, mode on/off).
pub(crate) fn srgb_command(command: u8) -> Report {
    let mut r = [0; REPORT_LEN];
    r[0] = command;
    r
}

/// The SignalRGB protocol version from the reply to `22`, if it is one Tessera speaks (1.x).
pub(crate) fn parse_srgb_version(r: &Report) -> Option<[u8; 3]> {
    (r[0] == SRGB_PROTOCOL_VERSION && r[1] == 1).then(|| [r[1], r[2], r[3]])
}

/// The LED count from the reply to `27`.
pub(crate) fn parse_srgb_total(r: &Report) -> Option<u8> {
    (r[0] == SRGB_TOTAL_LEDS).then_some(r[1])
}

/// SignalRGB's stream report for the LEDs `start..start + colors.len()` (at most [`PER_PACKET`]).
pub(crate) fn srgb_stream(start: u8, colors: &[Rgb]) -> Report {
    let colors = &colors[..colors.len().min(PER_PACKET)];
    let mut r = [0; REPORT_LEN];
    r[0] = SRGB_STREAM;
    r[1] = start;
    r[2] = u8::try_from(colors.len()).unwrap_or(0);
    for (i, c) in colors.iter().enumerate() {
        r[3 + i * 3..6 + i * 3].copy_from_slice(c);
    }
    r
}

/// The LED positions of a QMK `keyboard.json` / `info.json` (`rgb_matrix.layout`, in LED order,
/// QMK units). QMK reads these files leniently, so comments and trailing commas are accepted.
pub(crate) fn layout_points(text: &str) -> Result<Vec<[f32; 2]>, String> {
    let json: serde_json::Value =
        serde_json::from_str(&strict_json(text)).map_err(|e| format!("it is not valid JSON: {e}"))?;
    let layout = json
        .pointer("/rgb_matrix/layout")
        .and_then(serde_json::Value::as_array)
        .ok_or("it has no rgb_matrix.layout (if the keyboard defines g_led_config in C, use layout = \"custom\")")?;
    layout
        .iter()
        .enumerate()
        .map(|(i, led)| {
            let coord = |k: &str| led.get(k).and_then(serde_json::Value::as_f64);
            match (coord("x"), coord("y")) {
                #[allow(clippy::cast_possible_truncation)]
                (Some(x), Some(y)) => Ok([x as f32, y as f32]),
                _ => Err(format!("LED {i} of rgb_matrix.layout has no x/y")),
            }
        })
        .collect()
}

/// Removes `//` and `/* */` comments and trailing commas outside of strings.
fn strict_json(text: &str) -> String {
    drop_trailing_commas(&drop_comments(text))
}

/// Calls `f` for every character outside of a string literal, which decides what to keep; the
/// characters of strings are kept as they are. `f` gets the remaining characters and returns
/// how many it consumed (at least one) and what to emit.
fn outside_strings(text: &str, mut f: impl FnMut(&[char]) -> (usize, Option<char>)) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut in_string) = (0, false);
    while i < chars.len() {
        let c = chars[i];
        if in_string || c == '"' {
            out.push(c);
            if in_string && c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = !in_string;
            }
            i += 1;
            continue;
        }
        let (consumed, emit) = f(&chars[i..]);
        out.extend(emit);
        i += consumed.max(1);
    }
    out
}

fn drop_comments(text: &str) -> String {
    outside_strings(text, |rest| match rest {
        ['/', '/', ..] => (rest.iter().position(|c| *c == '\n').unwrap_or(rest.len()), None),
        ['/', '*', ..] => (rest.windows(2).position(|w| w == ['*', '/']).map_or(rest.len(), |p| p + 2), Some(' ')),
        [c, ..] => (1, Some(*c)),
        [] => (1, None),
    })
}

fn drop_trailing_commas(text: &str) -> String {
    outside_strings(text, |rest| match rest {
        [',', tail @ ..] if matches!(tail.iter().find(|c| !c.is_whitespace()), Some(']' | '}')) => (1, None),
        [c, ..] => (1, Some(*c)),
        [] => (1, None),
    })
}

/// A keyboard after the handshake.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Keyboard {
    pub label: String,
    pub protocol: Protocol,
    pub led_count: usize,
    /// LED positions in LED order (QMK units, y down); `None`: unknown (a row).
    pub points: Option<Vec<[f32; 2]>>,
}

/// Computes the target and the status of the (single) configured keyboard.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let keyboard = match discovered {
        Discovered::Qmk(k) => Some(k),
        _ => None,
    };
    if let Some(k) = keyboard.filter(|k| k.led_count > 0) {
        let geometry = k.points.as_deref().map_or(AutoGeometry::Line, AutoGeometry::points);
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: k.led_count,
            geometry: Arc::new(geometry),
            sink: Sink::Qmk,
        });
    }
    out.statuses.push(Entry {
        key: StatusKey::Configured(spec.index),
        status: DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::Qmk,
            state: link.state,
            led_count: keyboard.map(|k| u32::try_from(k.led_count).unwrap_or(u32::MAX)),
            error: link.error.clone(),
            controller: None,
            problem: link.problem,
            activity: crate::Activity::default(),
        },
    });
    out
}

/// An open keyboard.
pub(crate) struct Session {
    link: Box<dyn HidLink>,
    label: String,
    protocol: Protocol,
    /// SignalRGB: its mode is switched on.
    mode_on: bool,
    /// Colours last sent per LED (`None` until the first frame).
    sent: Option<Vec<Rgb>>,
    last_send: Option<Instant>,
    /// No other worker drives the keyboard while the session lasts.
    _claim: Claim,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("label", &self.label).field("last_send", &self.last_send).finish()
    }
}

/// The worker of one configured keyboard.
#[derive(Debug)]
pub(crate) struct Qmk {
    select: Selector,
}

impl Qmk {
    pub(crate) fn new(select: Selector) -> Self {
        Self { select }
    }

    /// Opens the first matching keyboard that answers the handshake. `layout`: LED positions from
    /// the configured `layout_file` (used for keyboards with SignalRGB's module).
    fn connect(
        &self,
        bus: &dyn HidBus,
        claims: &Claims,
        owner: &str,
        layout: Option<&[[f32; 2]]>,
    ) -> Result<(Box<dyn HidLink>, Keyboard, Claim), WorkerError> {
        let all = bus
            .devices(&HidFilter { usage_page: Some(USAGE_PAGE), usage: Some(USAGE), ..HidFilter::default() })
            .map_err(|e| WorkerError::problem(crate::Problem::Internal, format!("cannot list the HID devices: {e}")))?;
        let mut problems = Vec::new();
        let mut kinds = Vec::new();
        let mut skipped = Vec::new();
        for device in all.iter().filter(|d| self.select.wants(d)) {
            let claim = match self.select.claim(claims, device, owner) {
                Ok(claim) => claim,
                Err(why) => {
                    skipped.push((device.label(), why));
                    continue;
                }
            };
            match handshake(bus, device, layout) {
                Ok((link, keyboard)) => return Ok((link, keyboard, claim)),
                Err(e) => {
                    debug!("QMK keyboard {}: {e}", device.label());
                    kinds.push(e.problem);
                    problems.push(format!("{}: {e}", device.label()));
                }
            }
        }
        let wanted = self.select.matcher.as_deref().map(|m| format!(" matching '{m}'")).unwrap_or_default();
        Err(if !problems.is_empty() {
            WorkerError::problem(
                crate::worker::found_but_failed(&kinds),
                format!("no QMK keyboard{wanted} answered: {}", problems.join("; ")),
            )
        } else if let Some(skipped) = skipped_message(&skipped) {
            WorkerError::problem(crate::Problem::NotFound, format!("no other QMK keyboard{wanted} found: {skipped}"))
        } else {
            WorkerError::problem(
                crate::Problem::NotFound,
                format!(
                    "no QMK keyboard{wanted} with raw HID found – is it connected, and is Tessera's (or SignalRGB's) \
                     RGB module in its firmware (see docs/rgb.md)?"
                ),
            )
        })
    }

    /// Sends the LEDs whose colours differ from `sent` (all of them if `all`), packet by packet.
    fn send_colors(session: &mut Session, colors: &[Rgb], all: bool) -> Result<(), WorkerError> {
        let label = session.label.clone();
        let failed =
            |e: io::Error| WorkerError::problem(crate::worker::usb_problem(&e), format!("cannot send to {label}: {e}"));
        if session.protocol == Protocol::SignalRgb && !session.mode_on {
            send_report(session.link.as_mut(), &srgb_command(SRGB_ENABLE)).map_err(failed)?;
            session.mode_on = true;
        }
        let previous = session.sent.as_deref().filter(|p| p.len() == colors.len());
        let mut sent_any = false;
        for (chunk, part) in colors.chunks(PER_PACKET).enumerate() {
            let start = chunk * PER_PACKET;
            let unchanged = previous.is_some_and(|p| p[start..start + part.len()] == *part);
            if unchanged && !all {
                continue;
            }
            let report = match session.protocol {
                Protocol::Tessera => {
                    set_leds(u16::try_from(start).map_err(|_| WorkerError::failed("too many LEDs"))?, part)
                }
                Protocol::SignalRgb => {
                    srgb_stream(u8::try_from(start).map_err(|_| WorkerError::failed("too many LEDs"))?, part)
                }
            };
            send_report(session.link.as_mut(), &report).map_err(failed)?;
            sent_any = true;
        }
        session.sent = Some(colors.to_vec());
        // Only a report that went out restarts the keepalive: an unchanged frame sends nothing,
        // and the firmware's timeout keeps running.
        if sent_any {
            session.last_send = Some(Instant::now());
        }
        Ok(())
    }
}

/// Sends one raw HID report (report id 0, then the payload).
fn send_report(link: &mut dyn HidLink, report: &Report) -> io::Result<()> {
    let mut buf = [0u8; REPORT_LEN + 1];
    buf[1..].copy_from_slice(report);
    link.write(&buf)
}

/// Receives the next raw HID report (without its report id), `None` after `timeout`. Shorter
/// reports are passed on as empty ones, which no parser accepts.
fn receive_report(link: &mut dyn HidLink, timeout: Duration) -> io::Result<Option<Report>> {
    Ok(link
        .read(timeout)?
        .map(|r| r.get(1..=REPORT_LEN).and_then(|p| Report::try_from(p).ok()).unwrap_or([0; REPORT_LEN])))
}

/// Opens `device`, finds out which firmware module it has and reads the LED positions.
fn handshake(
    bus: &dyn HidBus,
    device: &HidDevice,
    layout: Option<&[[f32; 2]]>,
) -> Result<(Box<dyn HidLink>, Keyboard), Failure> {
    let min = u16::try_from(REPORT_LEN + 1).unwrap_or(u16::MAX);
    if device.input_len < min || device.output_len < min {
        return Err(format!("unexpected report sizes {}/{}", device.input_len, device.output_len).into());
    }
    let mut link =
        bus.open(device).map_err(|e| Failure::new(crate::worker::usb_problem(&e), format!("cannot open it: {e}")))?;
    send_report(link.as_mut(), &hello()).map_err(send_failed)?;
    if let Some(hello) = request(link.as_mut(), parse_hello)? {
        return tessera_keyboard(link, device, hello);
    }
    send_report(link.as_mut(), &srgb_command(SRGB_PROTOCOL_VERSION)).map_err(send_failed)?;
    if request(link.as_mut(), parse_srgb_version)?.is_some() {
        send_report(link.as_mut(), &srgb_command(SRGB_TOTAL_LEDS)).map_err(send_failed)?;
        let count = request(link.as_mut(), parse_srgb_total)?
            .ok_or_else(|| "its SignalRGB module did not report its LED count".to_owned())?;
        if count == 0 {
            return Err(String::from("its SignalRGB module reports no LEDs").into());
        }
        let points = match layout {
            Some(points) if points.len() == usize::from(count) => Some(points.to_vec()),
            Some(points) => {
                return Err(Failure::new(
                    crate::Problem::Config,
                    format!(
                        "layout_file lists {} LEDs, but the keyboard has {count}: is it the keyboard.json of this \
                         keyboard?",
                        points.len()
                    ),
                ));
            }
            None => None,
        };
        let keyboard =
            Keyboard { label: device.label(), protocol: Protocol::SignalRgb, led_count: usize::from(count), points };
        return Ok((link, keyboard));
    }
    Err(String::from("no answer – neither Tessera's nor SignalRGB's RGB module is in its firmware").into())
}

/// A report that cannot be written during the handshake: the keyboard went away, another
/// program holds it, or it does not take the report.
fn send_failed(e: io::Error) -> Failure {
    Failure::new(crate::worker::usb_problem(&e), format!("cannot send to it: {e}"))
}

/// Completes the handshake with Tessera's module: checks the version and reads the positions.
fn tessera_keyboard(
    mut link: Box<dyn HidLink>,
    device: &HidDevice,
    hello: Hello,
) -> Result<(Box<dyn HidLink>, Keyboard), Failure> {
    if hello.version != PROTOCOL_VERSION {
        return Err(format!(
            "its firmware module speaks protocol {} (this Tessera speaks {PROTOCOL_VERSION}): update the module",
            hello.version
        )
        .into());
    }
    if hello.led_count == 0 || hello.led_count > MAX_LEDS {
        return Err(format!("it reports {} LEDs", hello.led_count).into());
    }
    let mut points = Vec::with_capacity(usize::from(hello.led_count));
    while points.len() < usize::from(hello.led_count) {
        let start = u16::try_from(points.len()).map_err(|_| "too many LEDs".to_owned())?;
        send_report(link.as_mut(), &led_info(start)).map_err(send_failed)?;
        let batch = request(link.as_mut(), |r| parse_led_info(r, start))?
            .ok_or_else(|| "it did not report its LED positions".to_owned())?;
        if batch.is_empty() {
            return Err(format!("it reports no position for LED {start}").into());
        }
        points.extend(batch.iter().map(|p| [f32::from(p.x), f32::from(p.y)]));
    }
    points.truncate(usize::from(hello.led_count));
    let keyboard =
        Keyboard { label: device.label(), protocol: Protocol::Tessera, led_count: points.len(), points: Some(points) };
    Ok((link, keyboard))
}

/// Reads reports until `parse` accepts one or [`REPLY_TIMEOUT`] passes (other reports, e.g. VIA
/// replies, are skipped).
fn request<T>(link: &mut dyn HidLink, parse: impl Fn(&Report) -> Option<T>) -> Result<Option<T>, String> {
    let deadline = Instant::now() + REPLY_TIMEOUT;
    loop {
        // Read first, then judge the deadline: a reply that arrived while this thread stood
        // still past it (a loaded machine) is still taken, with one read of what is waiting.
        let left = deadline.saturating_duration_since(Instant::now());
        match receive_report(link, left).map_err(|e| format!("cannot read from it: {e}"))? {
            Some(r) => {
                if let Some(v) = parse(&r) {
                    return Ok(Some(v));
                }
                if left.is_zero() {
                    return Ok(None);
                }
            }
            None => return Ok(None),
        }
    }
}

/// Largest `layout_file` read.
const MAX_LAYOUT_FILE: u64 = 4 << 20;

/// Reads the LED positions of the configured `layout_file`.
fn read_layout_file(path: &str) -> Result<Vec<[f32; 2]>, WorkerError> {
    // The file is the configuration's: a missing or broken one is not the keyboard's fault.
    let failed = |e: String| WorkerError::problem(crate::Problem::Config, format!("layout_file '{path}': {e}"));
    let size = std::fs::metadata(path).map_err(|e| failed(e.to_string()))?.len();
    if size > MAX_LAYOUT_FILE {
        return Err(failed(format!("{size} bytes is too large for a keyboard.json")));
    }
    let text = std::fs::read_to_string(path).map_err(|e| failed(e.to_string()))?;
    let points = layout_points(&text).map_err(failed)?;
    if points.is_empty() {
        return Err(failed("its rgb_matrix.layout is empty".into()));
    }
    Ok(points)
}

impl Backend for Qmk {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let bus = ctx.timing.hid_bus.clone();
        let layout = match ctx.specs().first().and_then(|s| s.layout_file.clone()) {
            Some(path) => Some(read_layout_file(&path)?),
            None => None,
        };
        let owner = ctx.specs().first().map(|s| s.name.clone()).unwrap_or_default();
        let (link, keyboard, claim) =
            self.connect(bus.0.as_ref(), &ctx.timing.hid_claims, &owner, layout.as_deref())?;
        let (label, protocol) = (keyboard.label.clone(), keyboard.protocol);
        ctx.set_discovered(Discovered::Qmk(Arc::new(keyboard)));
        Ok(Session { link, label, protocol, mode_on: false, sent: None, last_send: None, _claim: claim })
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
        if self.next_tick(session).is_some_and(|at| Instant::now() >= at)
            && let Some(colors) = session.sent.clone()
        {
            Self::send_colors(session, &colors, true)?;
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        // Only Tessera's module has a timeout; SignalRGB's keeps the colours on its own.
        if session.protocol != Protocol::Tessera {
            return None;
        }
        session.sent.as_ref().and(session.last_send).map(|t| t + KEEPALIVE)
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        // The keyboard shows its own effect again (SignalRGB's module has no timeout: without
        // this it would keep the last frame).
        let report = match session.protocol {
            Protocol::Tessera => release(),
            Protocol::SignalRgb => srgb_command(SRGB_DISABLE),
        };
        if let Err(e) = send_report(session.link.as_mut(), &report) {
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
    fn signalrgb_reports() {
        assert_eq!(&srgb_command(0x22)[..2], &[0x22, 0]);
        let mut v = [0; REPORT_LEN];
        v[..4].copy_from_slice(&[0x22, 1, 0, 6]);
        assert_eq!(parse_srgb_version(&v), Some([1, 0, 6]));
        v[1] = 2;
        assert_eq!(parse_srgb_version(&v), None, "another major version");
        let mut t = [0; REPORT_LEN];
        t[..2].copy_from_slice(&[0x27, 87]);
        assert_eq!(parse_srgb_total(&t), Some(87));
        let colors: Vec<Rgb> = (0..12u8).map(|i| [i, i, i]).collect();
        let r = srgb_stream(9, &colors);
        assert_eq!(&r[..3], &[0x24, 9, 9], "nine LEDs at most (the module refuses ten)");
        assert_eq!(&r[3..6], &[0, 0, 0]);
        assert_eq!(&r[27..30], &[8, 8, 8]);
    }

    #[test]
    fn layout_files_are_read_leniently() {
        let text = r#"{ "rgb_matrix": { "layout": [ {"x": 1, "y": 2}, {"x": 3.5, "y": 4}, ], }, // end
        /* tail */ }"#;
        assert_eq!(layout_points(text), Ok(vec![[1.0, 2.0], [3.5, 4.0]]));
        assert!(layout_points(r#"{"rgb_matrix": {}}"#).unwrap_err().contains("no rgb_matrix.layout"));
        assert!(layout_points(r#"{"rgb_matrix": {"layout": [{"x": 1}]}}"#).unwrap_err().contains("LED 0"));
        assert_eq!(strict_json(r#"{"a": "x // y, ]", "b": [1,],}"#), r#"{"a": "x // y, ]", "b": [1]}"#);
    }

    /// P5v11-N1: reports that are no reply, without a pause, end the wait at its deadline.
    #[test]
    fn a_flood_of_other_reports_ends_at_the_deadline() {
        let mut link = crate::hid::Flood(vec![0; REPORT_LEN + 1]);
        let t = Instant::now();
        assert_eq!(request(&mut link, |_| None::<()>), Ok(None));
        assert!(t.elapsed() < REPLY_TIMEOUT + Duration::from_secs(2), "{:?}", t.elapsed());
    }
}

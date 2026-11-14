//! Corsair liquid coolers over USB.
//!
//! **Hydro Platinum, Pro XT and iCUE Elite RGB** coolers are driven over HID. The protocol is
//! documented by liquidctl (this is an independent implementation). Requests and replies are
//! 64-byte reports without report id:
//!
//! ```text
//! request: 3F  seq<<3 | cmd  [sub]  data …  crc
//! reply:   ??  …                            crc    CRC-8 of bytes 1..=63 is zero
//! ```
//!
//! `seq` counts 1..=31 and changes with every request (it starts at a varying value, because a
//! cooler may ignore a request that repeats the previous number); `crc` is a CRC-8 with the
//! polynomial `0x07` and initial value 0 (the SMBus PEC) of bytes 1..=62. Every request is
//! answered with one reply. Commands used:
//!
//! | cmd | sub | data | meaning |
//! |---|---|---|---|
//! | 0 | `FF` | – | status: firmware version, liquid temperature, fan and pump speeds |
//! | 1, 2, 3 | – | fixed tables ([`led_setup`]) | LED setup, needed once per power-on |
//! | 4, 5, 6 | – | `(b g r)` × 20 | colours of LEDs 0–19, 20–39, 40–59 |
//!
//! Tessera never sends cooling commands: pump and fans keep what the firmware (or iCUE) set.
//! The cooler keeps the colours it was sent, so there is no keepalive; on exit it is set to
//! black (it has no effect of its own to return to).
//!
//! **The CoolIT-made coolers** (H80i, H100i, H100i GT, H110i, H110i GT: product id `0c04`,
//! shared with other Corsair Link devices) speak the Corsair Link protocol: one colour for the
//! pump LED, see [`crate::coolit`]. The same `backend = "corsair-hydro"` drives them; the
//! family follows from the product id.
//!
//! **The Asetek-made coolers** (H80i GT, H100i GTX, H110i GTX, H80i v2, H100i v2, H115i and the
//! Pro series) are recognised by their product id and reported as unsupported: they talk over
//! USB bulk transfers, which need a WinUSB/libusb driver.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::color::Rgb;
use crate::coolit;
use crate::hid::{
    Claim, Claims, Found, HidBus, HidDevice, HidFilter, HidLink, Known, Selector, circle, skipped_message,
};
use crate::worker::{Backend, Ctx, Discovered, Failure, Frame, WorkerError};

/// Corsair's USB vendor id.
pub(crate) const VID: u16 = 0x1B1C;
/// Length of a request or reply (without the report id).
pub(crate) const REPORT_LEN: usize = 64;
/// First byte of every request.
const PREFIX: u8 = 0x3F;
/// LEDs per colour command.
pub(crate) const PER_PACKET: usize = 20;
/// LEDs of the pump head.
pub(crate) const PUMP_LEDS: usize = 16;
/// How long to wait for a reply.
const REPLY_TIMEOUT: Duration = Duration::from_millis(300);
/// Status requests tried before the handshake fails.
const ATTEMPTS: usize = 3;
/// Replies that may be missing in a row before the connection counts as broken.
const MAX_MISSED: u8 = 3;
/// Colours whose request got no reply are sent again after this long.
const RETRY: Duration = Duration::from_millis(50);

const CMD_STATUS: u8 = 0;
const SUB_STATUS: u8 = 0xFF;
const CMD_LED_SETUP: u8 = 1;
const CMD_COLORS: u8 = 4;

/// How Tessera relates to a Corsair cooler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    /// Hydro Platinum protocol (supported): the pump head, then `fan_leds` LEDs on each of
    /// `fans` fans.
    Platinum { fans: u8, fan_leds: u8 },
    /// Made by Asetek: USB bulk transfers (not supported).
    Asetek,
    /// Made by CoolIT, Corsair Link over HID: the pump LED ([`crate::coolit`]).
    CoolIt,
}

impl Family {
    /// Why a cooler of this family cannot be driven (`None`: it can).
    fn unsupported(self) -> Option<&'static str> {
        match self {
            Self::Platinum { .. } | Self::CoolIt => None,
            Self::Asetek => Some(
                "it is made by Asetek and talks over USB bulk transfers, not HID, which would need a WinUSB/libusb \
                 driver",
            ),
        }
    }
}

/// A cooler model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub family: Family,
}

impl Model {
    /// Number of LEDs (Platinum family).
    pub(crate) fn led_count(&self) -> usize {
        match self.family {
            Family::Platinum { fans, fan_leds } => PUMP_LEDS + usize::from(fans) * usize::from(fan_leds),
            _ => 0,
        }
    }

    /// LED positions in millimetres (y down, Platinum family): the pump head as a ring, then
    /// each fan's LEDs on a circle, the fans side by side to the right of the pump.
    pub(crate) fn points(&self) -> Vec<[f32; 2]> {
        let Family::Platinum { fans, fan_leds } = self.family else { return Vec::new() };
        let mut points: Vec<[f32; 2]> = circle([0.0, 0.0], 25.0, PUMP_LEDS).collect();
        let radius = if fan_leds > 4 { 50.0 } else { 15.0 };
        for fan in 0..fans {
            let centre = [110.0 + 140.0 * f32::from(fan), 0.0];
            points.extend(circle(centre, radius, usize::from(fan_leds)));
        }
        points
    }
}

const fn platinum(pid: u16, name: &'static str, fans: u8, fan_leds: u8) -> Model {
    Model { pid, name, family: Family::Platinum { fans, fan_leds } }
}

const fn other(pid: u16, name: &'static str, family: Family) -> Model {
    Model { pid, name, family }
}

/// The Corsair coolers Tessera recognises.
pub(crate) const MODELS: [Model; 24] = [
    platinum(0x0C17, "Corsair Hydro H115i Platinum", 2, 4),
    platinum(0x0C18, "Corsair Hydro H100i Platinum", 2, 4),
    platinum(0x0C19, "Corsair Hydro H100i Platinum SE", 2, 16),
    platinum(0x0C20, "Corsair Hydro H100i Pro XT", 0, 0),
    platinum(0x0C21, "Corsair Hydro H115i Pro XT", 0, 0),
    platinum(0x0C22, "Corsair Hydro H150i Pro XT", 0, 0),
    platinum(0x0C29, "Corsair Hydro H60i Pro XT", 0, 0),
    platinum(0x0C35, "Corsair iCUE H100i Elite RGB", 0, 0),
    platinum(0x0C36, "Corsair iCUE H115i Elite RGB", 0, 0),
    platinum(0x0C37, "Corsair iCUE H150i Elite RGB", 0, 0),
    platinum(0x0C40, "Corsair iCUE H100i Elite RGB (white)", 0, 0),
    platinum(0x0C41, "Corsair iCUE H150i Elite RGB (white)", 0, 0),
    other(0x0C02, "Corsair Hydro H80i GT", Family::Asetek),
    other(0x0C03, "Corsair Hydro H100i GTX", Family::Asetek),
    other(0x0C07, "Corsair Hydro H110i GTX", Family::Asetek),
    other(0x0C08, "Corsair Hydro H80i v2", Family::Asetek),
    other(0x0C09, "Corsair Hydro H100i v2", Family::Asetek),
    other(0x0C0A, "Corsair Hydro H115i", Family::Asetek),
    other(0x0C12, "Corsair Hydro H150i Pro", Family::Asetek),
    other(0x0C13, "Corsair Hydro H115i Pro", Family::Asetek),
    other(0x0C14, "Corsair Hydro H110i Pro", Family::Asetek),
    other(0x0C15, "Corsair Hydro H100i Pro", Family::Asetek),
    other(0x0C16, "Corsair Hydro H80i Pro", Family::Asetek),
    other(coolit::PID, "Corsair Link device (CoolIT cooler: H80i, H100i, H100i GT, H110i, H110i GT)", Family::CoolIt),
];

/// The model of a Corsair cooler.
pub(crate) fn model(vid: u16, pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| vid == VID && m.pid == pid)
}

/// What Tessera knows about a Corsair cooler.
pub(crate) fn identify(vid: u16, pid: u16) -> Option<Known> {
    model(vid, pid).map(|m| Known {
        model: m.name.into(),
        backend: m.family.unsupported().is_none().then_some(RgbBackend::CorsairHydro),
        note: match (m.family, m.family.unsupported()) {
            (_, Some(why)) => format!("not supported: {why}"),
            (Family::CoolIt, None) => "backend = \"corsair-hydro\" (one colour for the pump LED; Tessera reads \
                                       which model it is when it connects)"
                .into(),
            (_, None) => "backend = \"corsair-hydro\"".into(),
        },
    })
}

/// CRC-8 with the polynomial x⁸ + x² + x + 1 (`0x07`) and initial value 0 (the SMBus PEC).
pub(crate) fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |crc, &b| (0..8).fold(crc ^ b, |c, _| if c & 0x80 == 0 { c << 1 } else { (c << 1) ^ 0x07 }))
}

/// A request: `command` (3 bits) with sequence number `seq` (1..=31), the sub-command (if the
/// command has one) and `data` (cut to the space left), then the CRC.
pub(crate) fn request(seq: u8, command: u8, sub: Option<u8>, data: &[u8]) -> [u8; REPORT_LEN] {
    let mut r = [0u8; REPORT_LEN];
    r[0] = PREFIX;
    r[1] = ((seq & 0x1F) << 3) | (command & 0b111);
    let start = match sub {
        Some(s) => {
            r[2] = s;
            3
        }
        None => 2,
    };
    let n = data.len().min(REPORT_LEN - 1 - start);
    r[start..start + n].copy_from_slice(&data[..n]);
    r[REPORT_LEN - 1] = crc8(&r[1..REPORT_LEN - 1]);
    r
}

/// The three LED setup tables (commands 1, 2 and 3). Their meaning is not publicly documented
/// (they were observed in the traffic of Corsair's software, liquidctl sends the same); the
/// cooler needs them once per power-on before it shows colours. The first is mostly `FF` with
/// a fixed header, four `7F` and six zero bytes five apart; the other two count from 0 to 79,
/// forty values each, followed by `FF`.
pub(crate) fn led_setup() -> [[u8; 61]; 3] {
    let mut first = [0xFF; 61];
    first[..2].copy_from_slice(&[0x01, 0x01]);
    first[15..19].fill(0x7F);
    for i in 0..6 {
        first[20 + i * 5] = 0x00;
    }
    let (mut second, mut third) = ([0xFF; 61], [0xFF; 61]);
    for i in 0..40u8 {
        second[usize::from(i)] = i;
        third[usize::from(i)] = 40 + i;
    }
    [first, second, third]
}

/// The colour commands for `colors` (BGR, twenty LEDs per command).
pub(crate) fn color_packets(colors: &[Rgb]) -> impl Iterator<Item = (u8, Vec<u8>)> + '_ {
    colors
        .chunks(PER_PACKET)
        .zip(CMD_COLORS..)
        .map(|(chunk, cmd)| (cmd, chunk.iter().flat_map(|[r, g, b]| [*b, *g, *r]).collect()))
}

/// A reply: the 64 bytes after the report id and whether its CRC is right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reply {
    pub data: [u8; REPORT_LEN],
    pub crc_ok: bool,
}

/// Parses an input report (report id first); `None` for reports of another length.
pub(crate) fn parse_reply(report: &[u8]) -> Option<Reply> {
    let data: [u8; REPORT_LEN] = report.get(1..=REPORT_LEN)?.try_into().ok()?;
    Some(Reply { crc_ok: crc8(&data[1..]) == 0, data })
}

/// What the status reply tells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Status {
    pub firmware: (u8, u8, u8),
    /// Liquid temperature in °C.
    pub liquid: f32,
}

impl Status {
    pub(crate) fn parse(d: &[u8; REPORT_LEN]) -> Self {
        Self { firmware: (d[2] >> 4, d[2] & 0x0F, d[3]), liquid: f32::from(d[8]) + f32::from(d[7]) / 255.0 }
    }
}

/// The request/reply exchange with a cooler.
struct Channel {
    link: Box<dyn HidLink>,
    seq: u8,
}

impl Channel {
    fn new(link: Box<dyn HidLink>) -> Self {
        // Varies between connections, so the first request does not repeat the last one of a
        // previous session.
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        Self { link, seq: u8::try_from(nanos % 31).unwrap_or(0) + 1 }
    }

    /// Sends one request and waits for its reply; `Ok(None)`: none came.
    fn exchange(&mut self, command: u8, sub: Option<u8>, data: &[u8]) -> io::Result<Option<Reply>> {
        // A late reply to an earlier request must not be taken for this one.
        self.link.flush_input()?;
        self.seq = self.seq % 31 + 1;
        let mut buf = [0u8; REPORT_LEN + 1];
        buf[1..].copy_from_slice(&request(self.seq, command, sub, data));
        self.link.write(&buf)?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            // Read first, then judge the deadline: a reply that arrived while this thread stood
            // still past it (a loaded machine) is still taken, with one read of what is waiting.
            let left = deadline.saturating_duration_since(Instant::now());
            match self.link.read(left)? {
                Some(report) => {
                    if let Some(reply) = parse_reply(&report) {
                        return Ok(Some(reply));
                    }
                    if left.is_zero() {
                        return Ok(None);
                    }
                }
                None => return Ok(None),
            }
        }
    }

    /// Reads the status, retrying a missing or damaged reply.
    fn status(&mut self) -> Result<Status, String> {
        let mut problem = "no reply";
        for _ in 0..ATTEMPTS {
            match self.exchange(CMD_STATUS, Some(SUB_STATUS), &[]) {
                Ok(Some(reply)) if reply.crc_ok => return Ok(Status::parse(&reply.data)),
                Ok(Some(_)) => problem = "only replies with a wrong checksum",
                Ok(None) => problem = "no reply",
                Err(e) => return Err(format!("cannot talk to it: {e}")),
            }
        }
        Err(format!("{problem} to the status request (is iCUE or another program using the cooler?)"))
    }
}

/// An open Hydro Platinum cooler.
pub(crate) struct Platinum {
    channel: Channel,
    label: String,
    led_count: usize,
    /// Colours last sent and answered (`None` until the first frame, or after a request got no
    /// reply).
    sent: Option<Vec<Rgb>>,
    /// Colours whose request got no reply, sent again after [`RETRY`].
    retry: Option<Vec<Rgb>>,
    last_write: Option<Instant>,
    /// Replies missing in a row.
    missed: u8,
}

impl fmt::Debug for Platinum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Platinum").field("label", &self.label).field("led_count", &self.led_count).finish()
    }
}

/// An open cooler of either family.
#[derive(Debug)]
pub(crate) enum Kind {
    Platinum(Platinum),
    CoolIt(coolit::Session),
}

/// An open cooler.
#[derive(Debug)]
pub(crate) struct Session {
    kind: Kind,
    /// No other worker drives the cooler while the session lasts.
    claim: Claim,
}

impl Session {
    fn label(&self) -> &str {
        match &self.kind {
            Kind::Platinum(p) => &p.label,
            Kind::CoolIt(c) => &c.label,
        }
    }

    fn led_count(&self) -> usize {
        match &self.kind {
            Kind::Platinum(p) => p.led_count,
            Kind::CoolIt(c) => c.led_count(),
        }
    }

    /// Shows `colors` (all LEDs) unless they are shown already.
    fn show(&mut self, colors: &[Rgb]) -> Result<(), String> {
        match &mut self.kind {
            Kind::Platinum(p) => p.send_colors(colors),
            Kind::CoolIt(c) => c.show(colors),
        }
    }
}

impl Platinum {
    /// Sends one command; `Ok(false)`: no reply came. A missing reply is tolerated a few times
    /// in a row.
    fn command(&mut self, command: u8, data: &[u8]) -> Result<bool, String> {
        match self.channel.exchange(command, None, data) {
            Ok(Some(reply)) => {
                if !reply.crc_ok {
                    debug!("{}: a reply has a wrong checksum", self.label);
                }
                self.missed = 0;
                Ok(true)
            }
            Ok(None) => {
                self.missed += 1;
                if self.missed >= MAX_MISSED {
                    return Err(format!("{} stopped replying", self.label));
                }
                Ok(false)
            }
            Err(e) => Err(format!("cannot send to {}: {e}", self.label)),
        }
    }

    /// Sends `colors` (all LEDs) unless they were sent already. Colours a request of which got
    /// no reply do not count as shown (the request may have been lost): they are sent again
    /// after [`RETRY`], or with the next frame.
    fn send_colors(&mut self, colors: &[Rgb]) -> Result<(), String> {
        if self.sent.as_deref() == Some(colors) {
            self.retry = None;
            return Ok(());
        }
        self.sent = None;
        let mut answered = true;
        for (command, data) in color_packets(colors) {
            answered &= self.command(command, &data)?;
        }
        self.last_write = Some(Instant::now());
        if answered {
            self.sent = Some(colors.to_vec());
            self.retry = None;
        } else {
            debug!("{}: a colour request got no reply; sent again", self.label);
            self.retry = Some(colors.to_vec());
        }
        Ok(())
    }

    /// Sends colours again whose request got no reply.
    fn tick(&mut self) -> Result<(), String> {
        if self.next_tick().is_some_and(|at| Instant::now() >= at)
            && let Some(colors) = self.retry.take()
        {
            self.send_colors(&colors)?;
        }
        Ok(())
    }

    fn next_tick(&self) -> Option<Instant> {
        self.retry.as_ref().map(|_| self.last_write.map_or_else(Instant::now, |t| t + RETRY))
    }
}

/// The worker of one configured cooler.
#[derive(Debug)]
pub(crate) struct CorsairHydro {
    select: Selector,
    /// CoolIT coolers: the LED state from before Tessera took over, kept across reconnects.
    coolit_saved: coolit::Saved,
}

/// "Model (vid:pid)".
fn label(device: &HidDevice, model: &Model) -> String {
    format!("{} ({:04x}:{:04x})", model.name, device.vid, device.pid)
}

impl CorsairHydro {
    pub(crate) fn new(select: Selector) -> Self {
        Self { select, coolit_saved: coolit::Saved::new() }
    }

    /// Opens the first matching supported cooler that answers (with its LED positions);
    /// reports recognised but unsupported coolers otherwise.
    fn connect(
        &mut self,
        bus: &dyn HidBus,
        claims: &Claims,
        owner: &str,
    ) -> Result<(Session, Vec<[f32; 2]>), WorkerError> {
        let all = bus
            .devices(&HidFilter { vid: Some(VID), ..HidFilter::default() })
            .map_err(|e| WorkerError::problem(crate::Problem::Internal, format!("cannot list the HID devices: {e}")))?;
        let min = u16::try_from(REPORT_LEN + 1).unwrap_or(u16::MAX);
        let mut problems = Vec::new();
        let mut kinds = Vec::new();
        let mut skipped = Vec::new();
        for device in &all {
            let Some(model) = model(device.vid, device.pid).filter(|m| m.family.unsupported().is_none()) else {
                continue;
            };
            if !self.select.wants(device) || device.input_len < min || device.output_len < min {
                continue;
            }
            let claim = match self.select.claim(claims, device, owner) {
                Ok(claim) => claim,
                Err(why) => {
                    skipped.push((label(device, model), why));
                    continue;
                }
            };
            let opened = if model.family == Family::CoolIt {
                coolit::handshake(bus, device, &mut self.coolit_saved).map(|c| {
                    let points = c.points();
                    (Kind::CoolIt(c), points)
                })
            } else {
                handshake(bus, device, model).map(|p| (Kind::Platinum(p), model.points()))
            };
            match opened {
                Ok((kind, points)) => return Ok((Session { kind, claim }, points)),
                Err(e) => {
                    debug!("Corsair cooler {}: {e}", device.path);
                    kinds.push(e.problem);
                    problems.push(format!("{}: {e}", label(device, model)));
                }
            }
        }
        if !problems.is_empty() {
            return Err(WorkerError::problem(crate::worker::found_but_failed(&kinds), problems.join("; ")));
        }
        let matching = self.select.matcher.as_deref().map(|m| format!(" matching '{m}'")).unwrap_or_default();
        if let Some(skipped) = skipped_message(&skipped) {
            return Err(WorkerError::problem(
                crate::Problem::NotFound,
                format!("no other Corsair cooler{matching} found: {skipped}"),
            ));
        }
        // Not HID: the Asetek-made coolers only show up in the USB device list.
        let usb = bus.usb_devices().unwrap_or_default();
        let ids = all.iter().map(|d| (d.vid, d.pid)).chain(usb.iter().map(|d| (d.vid, d.pid)));
        let mut unsupported: Vec<String> = Vec::new();
        for (vid, pid) in ids {
            if let Some((m, why)) = model(vid, pid).and_then(|m| m.family.unsupported().map(|why| (m, why))) {
                let text = format!("{} ({vid:04x}:{pid:04x}) is recognised, but not supported: {why}", m.name);
                if !unsupported.contains(&text) {
                    unsupported.push(text);
                }
            }
        }
        if !unsupported.is_empty() {
            return Err(WorkerError::problem(crate::Problem::Config, unsupported.join("; ")));
        }
        Err(WorkerError::problem(
            crate::Problem::NotFound,
            format!(
                "no Corsair Hydro Platinum, Pro XT, Elite RGB or CoolIT-made cooler{matching} found – is its USB cable \
             connected to a motherboard header? `tesserac fx usb-devices` lists the USB devices"
            ),
        ))
    }
}

/// Opens `device`, reads its status and sets up its LEDs.
fn handshake(bus: &dyn HidBus, device: &HidDevice, model: &Model) -> Result<Platinum, Failure> {
    let link =
        bus.open(device).map_err(|e| Failure::new(crate::worker::usb_problem(&e), format!("cannot open it: {e}")))?;
    let mut channel = Channel::new(link);
    let status = channel.status()?;
    let label = label(device, model);
    let (major, minor, patch) = status.firmware;
    debug!("{label}: firmware {major}.{minor}.{patch}, liquid {:.1} °C", status.liquid);
    let mut session =
        Platinum { channel, label, led_count: model.led_count(), sent: None, retry: None, last_write: None, missed: 0 };
    for (command, table) in (CMD_LED_SETUP..).zip(led_setup()) {
        session.command(command, &table)?;
    }
    Ok(session)
}

impl Backend for CorsairHydro {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let bus = ctx.timing.hid_bus.clone();
        let owner = ctx.specs().first().map(|s| s.name.clone()).unwrap_or_default();
        let (session, points) = self.connect(bus.0.as_ref(), &ctx.timing.hid_claims, &owner)?;
        ctx.set_discovered(Discovered::Hid(Arc::new(Found { label: session.label().to_owned(), points })));
        Ok(session)
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        if targets.is_empty() {
            return Ok(());
        }
        let result = match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == session.led_count() => session.show(&f.colors),
            Some(_) => Ok(()),
            None => session.show(&vec![[0; 3]; session.led_count()]),
        };
        result.map_err(WorkerError::no_reply)
    }

    fn tick(&mut self, session: &mut Session, _ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        match &mut session.kind {
            Kind::Platinum(p) => p.tick().map_err(WorkerError::no_reply),
            Kind::CoolIt(c) => c.tick().map_err(WorkerError::no_reply),
        }
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        match &session.kind {
            Kind::Platinum(p) => p.next_tick(),
            Kind::CoolIt(c) => c.next_tick(),
        }
    }

    fn close(&mut self, session: Session, _ctx: &mut Ctx) {
        let Session { kind, claim } = session;
        match kind {
            Kind::Platinum(mut p) => {
                // The cooler has no effect of its own to return to: leave it dark.
                let black = vec![[0; 3]; p.led_count];
                if let Err(e) = p.send_colors(&black) {
                    debug!("{}: cannot turn the LEDs off: {e}", p.label);
                }
            }
            // Its mode and colours from before Tessera took over.
            Kind::CoolIt(mut c) => c.restore(),
        }
        // Released only after the last request.
        drop(claim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_is_the_smbus_pec() {
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc8(&[]), 0);
        let mut framed = b"123456789".to_vec();
        framed.push(0xF4);
        assert_eq!(crc8(&framed), 0, "data followed by its CRC checks to zero");
    }

    #[test]
    fn requests_are_framed() {
        let r = request(5, CMD_STATUS, Some(SUB_STATUS), &[]);
        assert_eq!(&r[..3], &[0x3F, 5 << 3, 0xFF]);
        assert!(r[3..63].iter().all(|b| *b == 0));
        assert_eq!(r[63], crc8(&r[1..63]));
        assert_eq!(crc8(&r[1..]), 0);
        let r = request(31, 6, None, &[0xAA; 70]);
        assert_eq!(&r[..3], &[0x3F, (31 << 3) | 6, 0xAA]);
        assert_eq!(r[62], 0xAA, "data fills bytes 2..=62");
        assert_eq!(crc8(&r[1..]), 0);
    }

    #[test]
    fn colours_are_bgr_twenty_per_packet() {
        let colors: Vec<Rgb> = (0..24u8).map(|i| [i, 100 + i, 200 + i]).collect();
        let packets: Vec<(u8, Vec<u8>)> = color_packets(&colors).collect();
        assert_eq!(packets.len(), 2);
        assert_eq!((packets[0].0, packets[0].1.len()), (4, 60));
        assert_eq!(&packets[0].1[..6], &[200, 100, 0, 201, 101, 1]);
        assert_eq!((packets[1].0, packets[1].1.len()), (5, 12));
        assert_eq!(&packets[1].1[..3], &[220, 120, 20]);
        assert_eq!(color_packets(&[[0; 3]; 48]).map(|(c, _)| c).collect::<Vec<_>>(), [4, 5, 6]);
    }

    #[test]
    fn led_setup_tables() {
        let [first, second, third] = led_setup();
        assert_eq!(&first[..2], &[1, 1]);
        assert_eq!(&first[13..21], &[0xFF, 0xFF, 0x7F, 0x7F, 0x7F, 0x7F, 0xFF, 0x00]);
        assert_eq!(first.iter().filter(|b| **b == 0).count(), 6);
        assert_eq!(first[45], 0);
        assert_eq!(&second[..3], &[0, 1, 2]);
        assert_eq!(&second[39..42], &[39, 0xFF, 0xFF]);
        assert_eq!(&third[..2], &[40, 41]);
        assert_eq!(&third[39..41], &[79, 0xFF]);
    }

    #[test]
    fn replies_and_status() {
        let mut data = [0u8; REPORT_LEN];
        data[2] = 0x11;
        data[3] = 15;
        data[7] = 128;
        data[8] = 31;
        data[63] = crc8(&data[1..63]);
        let mut report = vec![0];
        report.extend_from_slice(&data);
        let reply = parse_reply(&report).unwrap();
        assert!(reply.crc_ok);
        let status = Status::parse(&reply.data);
        assert_eq!(status.firmware, (1, 1, 15));
        assert!((status.liquid - 31.502).abs() < 0.01, "{status:?}");
        report[10] ^= 1;
        assert!(!parse_reply(&report).unwrap().crc_ok);
        assert_eq!(parse_reply(&report[..40]), None);
    }

    #[test]
    fn models() {
        assert_eq!(model(VID, 0x0C18).unwrap().led_count(), 24);
        assert_eq!(model(VID, 0x0C19).unwrap().led_count(), 48);
        assert_eq!(model(VID, 0x0C22).unwrap().led_count(), 16);
        for m in &MODELS {
            assert_eq!(m.points().len(), m.led_count(), "{}", m.name);
            assert_eq!(MODELS.iter().filter(|o| o.pid == m.pid).count(), 1, "{:04x} twice", m.pid);
        }
        assert_eq!(model(0x1E7D, 0x0C18), None);
        let gtx = identify(VID, 0x0C07).unwrap();
        assert_eq!((gtx.model.as_str(), gtx.backend), ("Corsair Hydro H110i GTX", None));
        assert!(gtx.note.contains("Asetek"));
        let coolit = identify(VID, 0x0C04).unwrap();
        assert!(coolit.model.contains("CoolIT") && coolit.note.contains("pump LED"), "{coolit:?}");
        assert_eq!(coolit.backend, Some(RgbBackend::CorsairHydro));
        assert_eq!(identify(VID, 0x0C21).unwrap().backend, Some(RgbBackend::CorsairHydro));
    }

    /// A link whose write takes longer than the reply may take (a worker thread that stood
    /// still): the reply is waiting when the exchange reads.
    struct Stalling(Option<Vec<u8>>);

    impl HidLink for Stalling {
        fn write(&mut self, _data: &[u8]) -> io::Result<()> {
            std::thread::sleep(REPLY_TIMEOUT + Duration::from_millis(30));
            self.0 = Some(vec![0; REPORT_LEN + 1]);
            Ok(())
        }

        fn read(&mut self, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
            Ok(self.0.take())
        }
    }

    /// P5v10-N3: a reply that came is read even if the deadline passed meanwhile.
    #[test]
    fn a_reply_that_came_is_read_after_the_deadline() {
        let mut channel = Channel::new(Box::new(Stalling(None)));
        assert!(channel.exchange(CMD_STATUS, Some(SUB_STATUS), &[]).unwrap().is_some());
    }

    /// P5v11-N1: reports that are no reply, without a pause, end the wait at its deadline.
    #[test]
    fn a_flood_of_other_reports_ends_at_the_deadline() {
        let mut channel = Channel::new(Box::new(crate::hid::Flood(vec![0; 2])));
        let t = Instant::now();
        assert!(channel.exchange(CMD_STATUS, Some(SUB_STATUS), &[]).unwrap().is_none());
        assert!(t.elapsed() < REPLY_TIMEOUT + Duration::from_secs(2), "{:?}", t.elapsed());
    }
}

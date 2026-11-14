//! HyperX microphones with RGB lighting – QuadCast S, DuoCast and QuadCast 2 S – driven over USB
//! HID with `backend = "hyperx-mic"`.
//!
//! The protocols are public knowledge from OpenRGB's HyperX microphone controllers and the Linux
//! tool quadcastrgb (this is an independent implementation). Kingston-made (`0951:…`) and
//! HP-made (`03f0:…`) microphones speak the same protocol. A microphone shows up as two USB
//! devices: the audio device (with the mute button) and an LED controller with a vendor HID
//! collection. Tessera only ever opens that collection of the LED controller, shared, never the
//! audio device, and only sends lighting reports: nothing about gain, mute or polar pattern, no
//! saving to the microphone, no firmware commands.
//!
//! **QuadCast S and DuoCast** (two LEDs: the upper and the lower zone). The LED controller's
//! collection (vendor usage page `0xFF90`, interface 0) takes 64-byte feature reports (report id
//! 0). Every frame is a pair of them:
//!
//! | report | bytes | meaning |
//! |---|---|---|
//! | display header | `04 F2 00 00 00 00 00 00 01`, zeros | one colour report follows |
//! | colours | `81 R G B 81 R G B`, zeros | the upper zone, then the lower zone |
//!
//! The microphone shows the colours only while they keep coming; without reports it returns to
//! its own lighting. Tessera sends the pair when the colours change (at most every
//! [`MIN_INTERVAL`]) and repeats it every [`ZONES_KEEPALIVE`] while nothing changes; when it stops
//! it stops sending, and the microphone returns to its own lighting.
//!
//! **QuadCast 2 S** (108 LEDs in 12 columns of 9 around the capsule). The LED controller's
//! collection (usage page `0xFF13`, usage `0xFF00`, interface 1) takes 64-byte output reports
//! with report id `0x44`; each one is answered by an input report that repeats its first two bytes
//! at offset [`ECHO_AT`]:
//!
//! | report | bytes | meaning |
//! |---|---|---|
//! | direct header | `44 01 06`, zeros | six colour reports follow |
//! | colours | `44 02 n 00`, then `R G B` × 20 | LEDs `20 n` to `20 n + 19` (report 5: the last 8) |
//!
//! A frame is the header and the six colour reports, each sent after the reply to the one
//! before; it is repeated every [`MATRIX_KEEPALIVE`] while nothing changes.
//!
//! What has not been verified on real hardware yet is listed in docs/rgb.md.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::color::Rgb;
use crate::hid::{Claim, Claims, Found, HidBus, HidDevice, HidFilter, HidLink, Known, Selector, skipped_message};
use crate::worker::{Backend, Ctx, Discovered, Frame, WorkerError};

/// Kingston's USB vendor id (the first HyperX microphones).
pub(crate) const VID_KINGSTON: u16 = 0x0951;
/// HP's USB vendor id (HyperX microphones made since HP bought HyperX).
pub(crate) const VID_HP: u16 = 0x03F0;
/// Length of every report without the report id byte.
pub(crate) const REPORT_LEN: usize = 64;
/// Shortest time between two frames.
pub(crate) const MIN_INTERVAL: Duration = Duration::from_millis(30);

/// QuadCast S, DuoCast: the usage page of the lighting collection (preferred; any vendor page on
/// interface 0 with feature reports is accepted).
pub(crate) const ZONES_USAGE_PAGE: u16 = 0xFF90;
/// QuadCast S, DuoCast: USB interface of the lighting collection.
const ZONES_INTERFACE: u8 = 0;
const ZONES_HEADER: u8 = 0x04;
const ZONES_DISPLAY: u8 = 0xF2;
const ZONES_COLOR: u8 = 0x81;
/// QuadCast S, DuoCast: the frame is repeated this long after the last one while nothing changes
/// (OpenRGB repeats after 50 ms, quadcastrgb every 55 ms; Windows timers may add up to 16 ms).
pub(crate) const ZONES_KEEPALIVE: Duration = Duration::from_millis(40);

/// QuadCast 2 S: usage page and usage of the lighting collection.
pub(crate) const MATRIX_USAGE_PAGE: u16 = 0xFF13;
pub(crate) const MATRIX_USAGE: u16 = 0xFF00;
/// QuadCast 2 S: USB interface of the lighting collection.
const MATRIX_INTERFACE: u8 = 1;
/// QuadCast 2 S: report id of the lighting reports.
pub(crate) const MATRIX_REPORT: u8 = 0x44;
pub(crate) const MATRIX_HEADER: u8 = 0x01;
pub(crate) const MATRIX_COLORS: u8 = 0x02;
/// QuadCast 2 S: number of LEDs, columns and rows.
pub(crate) const MATRIX_LEDS: usize = 108;
const MATRIX_COLUMNS: usize = 12;
const MATRIX_ROWS: usize = 9;
/// QuadCast 2 S: LEDs per colour report, and colour reports per frame.
pub(crate) const MATRIX_PER_REPORT: usize = 20;
pub(crate) const MATRIX_REPORTS: u8 = 6;
/// QuadCast 2 S: offset of the echoed first two bytes in a reply.
pub(crate) const ECHO_AT: usize = 14;
/// QuadCast 2 S: the frame is repeated this long after the last one while nothing changes (as
/// OpenRGB does).
pub(crate) const MATRIX_KEEPALIVE: Duration = Duration::from_secs(1);
/// QuadCast 2 S: how long to wait for a reply.
const REPLY_TIMEOUT: Duration = Duration::from_millis(300);
/// QuadCast 2 S: replies that may be missing in a row before the connection counts as broken.
const MAX_MISSED: u8 = 3;

/// How the lights of an LED controller are driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lights {
    /// QuadCast S, DuoCast: two LEDs, the upper and the lower zone.
    Zones,
    /// QuadCast 2 S: 108 LEDs.
    Matrix,
}

impl Lights {
    pub(crate) fn led_count(self) -> usize {
        match self {
            Self::Zones => 2,
            Self::Matrix => MATRIX_LEDS,
        }
    }

    fn keepalive(self) -> Duration {
        match self {
            Self::Zones => ZONES_KEEPALIVE,
            Self::Matrix => MATRIX_KEEPALIVE,
        }
    }
}

/// What a USB device of a HyperX microphone is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// The LED controller, which Tessera drives.
    Controller(Lights),
    /// The audio device of a microphone whose lights are on an LED controller of its own (whose
    /// ids are given).
    Audio(&'static str),
    /// A microphone whose light cannot be controlled (and why).
    Fixed(&'static str),
}

/// A HyperX microphone device by its ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Model {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub role: Role,
}

const fn controller(vid: u16, pid: u16, name: &'static str, lights: Lights) -> Model {
    Model { vid, pid, name, role: Role::Controller(lights) }
}

/// The HyperX microphone devices Tessera recognises. The LED controller ids come from OpenRGB
/// and quadcastrgb, `0951:16df` from the USB id list. OpenRGB also lists `03f0:0294` as an LED
/// controller; on the QuadCast S checked for Tessera it is the audio device, next to the LED
/// controller `03f0:028c`.
pub(crate) const MODELS: [Model; 12] = [
    controller(VID_KINGSTON, 0x171F, "HyperX QuadCast S", Lights::Zones),
    controller(VID_HP, 0x0F8B, "HyperX QuadCast S", Lights::Zones),
    controller(VID_HP, 0x028C, "HyperX QuadCast S", Lights::Zones),
    controller(VID_HP, 0x048C, "HyperX QuadCast S", Lights::Zones),
    controller(VID_HP, 0x068C, "HyperX QuadCast S", Lights::Zones),
    controller(VID_HP, 0x0D8B, "HyperX QuadCast S", Lights::Zones),
    controller(VID_HP, 0x098C, "HyperX DuoCast", Lights::Zones),
    controller(VID_HP, 0x02B5, "HyperX QuadCast 2 S", Lights::Matrix),
    Model { vid: VID_HP, pid: 0x0294, name: "HyperX QuadCast S", role: Role::Audio("03f0:028c and others") },
    Model { vid: VID_HP, pid: 0x0D84, name: "HyperX QuadCast 2 S", role: Role::Audio("03f0:02b5") },
    Model {
        vid: VID_KINGSTON,
        pid: 0x16DF,
        name: "HyperX QuadCast",
        role: Role::Fixed(
            "the QuadCast's LED is red and only shows whether it is muted (if this is the audio device of a \
             QuadCast S, its lights are on its LED controller 0951:171f)",
        ),
    },
    Model {
        vid: VID_HP,
        pid: 0x09AF,
        name: "HyperX QuadCast 2",
        role: Role::Fixed("only the brightness of its light can be set, not its colour"),
    },
];

/// The model of a HyperX microphone device.
pub(crate) fn model(vid: u16, pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.vid == vid && m.pid == pid)
}

/// What Tessera knows about a HyperX microphone device.
pub(crate) fn identify(vid: u16, pid: u16) -> Option<Known> {
    let m = model(vid, pid)?;
    Some(match m.role {
        Role::Controller(lights) => Known {
            model: format!("{}, LED controller", m.name),
            backend: Some(RgbBackend::HyperxMic),
            note: match lights {
                Lights::Zones => "backend = \"hyperx-mic\" (2 LEDs: the upper and the lower zone)".into(),
                Lights::Matrix => "backend = \"hyperx-mic\" (108 LEDs)".into(),
            },
        },
        Role::Audio(controllers) => Known {
            model: format!("{}, audio device", m.name),
            backend: None,
            note: format!(
                "no lights here; backend = \"hyperx-mic\" drives them through the microphone's LED controller, a \
                 USB device of its own ({controllers})"
            ),
        },
        Role::Fixed(why) => Known { model: m.name.into(), backend: None, note: format!("not controllable: {why}") },
    })
}

/// How the lights are driven if `d` is the lighting collection of a supported LED controller.
pub(crate) fn lighting(d: &HidDevice) -> Option<Lights> {
    let Role::Controller(lights) = model(d.vid, d.pid)?.role else { return None };
    let fits = match lights {
        Lights::Zones => {
            d.usage_page >= 0xFF00
                && d.interface.is_none_or(|i| i == ZONES_INTERFACE)
                && usize::from(d.feature_len) > REPORT_LEN
        }
        Lights::Matrix => {
            (d.usage_page, d.usage) == (MATRIX_USAGE_PAGE, MATRIX_USAGE)
                && d.interface.is_none_or(|i| i == MATRIX_INTERFACE)
                && usize::from(d.output_len) >= REPORT_LEN
                && usize::from(d.input_len) >= ECHO_AT + 2
        }
    };
    fits.then_some(lights)
}

/// QuadCast S, DuoCast: the display header (report id 0 first).
pub(crate) fn display_header() -> [u8; REPORT_LEN + 1] {
    let mut r = [0; REPORT_LEN + 1];
    r[1] = ZONES_HEADER;
    r[2] = ZONES_DISPLAY;
    // The number of colour reports that follow.
    r[9] = 1;
    r
}

/// QuadCast S, DuoCast: the colour report (report id 0 first).
pub(crate) fn zone_colors(upper: Rgb, lower: Rgb) -> [u8; REPORT_LEN + 1] {
    let mut r = [0; REPORT_LEN + 1];
    r[1] = ZONES_COLOR;
    r[2..5].copy_from_slice(&upper);
    r[5] = ZONES_COLOR;
    r[6..9].copy_from_slice(&lower);
    r
}

/// QuadCast 2 S: the direct header.
pub(crate) fn matrix_header() -> [u8; REPORT_LEN] {
    let mut r = [0; REPORT_LEN];
    r[..3].copy_from_slice(&[MATRIX_REPORT, MATRIX_HEADER, MATRIX_REPORTS]);
    r
}

/// QuadCast 2 S: colour report `n` (0–5) of `colors` (in LED order; missing LEDs are black).
pub(crate) fn matrix_colors(colors: &[Rgb], n: u8) -> [u8; REPORT_LEN] {
    let mut r = [0; REPORT_LEN];
    r[..3].copy_from_slice(&[MATRIX_REPORT, MATRIX_COLORS, n]);
    let first = usize::from(n) * MATRIX_PER_REPORT;
    let leds = colors.iter().take(MATRIX_LEDS).skip(first).take(MATRIX_PER_REPORT);
    for (i, c) in leds.enumerate() {
        r[4 + 3 * i..7 + 3 * i].copy_from_slice(c);
    }
    r
}

/// Whether `reply` answers `report` (repeats its first two bytes at [`ECHO_AT`]).
pub(crate) fn echoes(reply: &[u8], report: &[u8]) -> bool {
    reply.get(ECHO_AT..ECHO_AT + 2).is_some_and(|echo| report.get(..2) == Some(echo))
}

/// QuadCast 2 S: column (0–11) and row (0–8, top first) of LED `i`. The LEDs run around the
/// capsule in columns of nine, upwards and downwards in turn; columns 0–5 are the front half and
/// 6–11 the back, as OpenRGB arranges them.
pub(crate) fn matrix_cell(i: usize) -> (usize, usize) {
    let (strip, j) = (i / MATRIX_ROWS, i % MATRIX_ROWS);
    let column = (strip + MATRIX_COLUMNS - 2) % MATRIX_COLUMNS;
    let row = if strip % 2 == 0 { MATRIX_ROWS - 1 - j } else { j };
    (column, row)
}

/// LED positions (y down): the upper zone above the lower one; the QuadCast 2 S's LEDs as a
/// grid of 12 columns and 9 rows.
pub(crate) fn points(lights: Lights) -> Vec<[f32; 2]> {
    match lights {
        Lights::Zones => vec![[0.0, 0.0], [0.0, 1.0]],
        Lights::Matrix => (0..MATRIX_LEDS)
            .map(matrix_cell)
            .map(|(c, r)| [f32::from(u8::try_from(c).unwrap_or(0)), f32::from(u8::try_from(r).unwrap_or(0))])
            .collect(),
    }
}

/// "Model (vid:pid)".
fn label(device: &HidDevice) -> String {
    model(device.vid, device.pid)
        .map_or_else(|| device.label(), |m| format!("{} ({:04x}:{:04x})", m.name, device.vid, device.pid))
}

/// An open LED controller.
pub(crate) struct Session {
    link: Box<dyn HidLink>,
    label: String,
    lights: Lights,
    /// Colours last written (`None` until the first frame); repeated as the keepalive.
    shown: Option<Vec<Rgb>>,
    /// Colours waiting for [`MIN_INTERVAL`] to pass.
    pending: Option<Vec<Rgb>>,
    last_write: Option<Instant>,
    /// A reply to the last frame was missing (QuadCast 2 S): it is written again soon.
    unconfirmed: bool,
    /// Replies missing in a row (QuadCast 2 S).
    missed: u8,
    /// No other worker drives the microphone while the session lasts.
    _claim: Claim,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("label", &self.label).field("lights", &self.lights).finish()
    }
}

impl Session {
    fn new(link: Box<dyn HidLink>, label: String, lights: Lights, claim: Claim) -> Self {
        Self {
            link,
            label,
            lights,
            shown: None,
            pending: None,
            last_write: None,
            unconfirmed: false,
            missed: 0,
            _claim: claim,
        }
    }

    /// When the next frame may be written.
    fn ready_at(&self) -> Option<Instant> {
        self.last_write.map(|t| t + MIN_INTERVAL)
    }

    /// Whether `colors` are shown already (written and, for the QuadCast 2 S, answered).
    fn showing(&self, colors: &[Rgb]) -> bool {
        !self.unconfirmed && self.shown.as_deref() == Some(colors)
    }

    /// Shows `colors` unless they are shown already; a change that comes sooner than
    /// [`MIN_INTERVAL`] after the last frame waits for [`Self::tick`].
    fn show(&mut self, colors: &[Rgb]) -> Result<(), String> {
        if self.showing(colors) {
            self.pending = None;
            return Ok(());
        }
        if self.ready_at().is_some_and(|at| Instant::now() < at) {
            self.pending = Some(colors.to_vec());
            return Ok(());
        }
        self.write(colors)
    }

    /// Writes one frame.
    fn write(&mut self, colors: &[Rgb]) -> Result<(), String> {
        self.pending = None;
        let confirmed = match self.lights {
            Lights::Zones => self.write_zones(colors)?,
            Lights::Matrix => self.write_matrix(colors)?,
        };
        self.shown = Some(colors.to_vec());
        self.unconfirmed = !confirmed;
        self.last_write = Some(Instant::now());
        Ok(())
    }

    /// QuadCast S, DuoCast: the display header, then the colours of both zones.
    fn write_zones(&mut self, colors: &[Rgb]) -> Result<bool, String> {
        let upper = colors.first().copied().unwrap_or_default();
        let lower = colors.get(1).copied().unwrap_or_default();
        self.link
            .set_feature(&display_header())
            .and_then(|()| self.link.set_feature(&zone_colors(upper, lower)))
            .map_err(|e| format!("cannot send to {}: {e}", self.label))?;
        Ok(true)
    }

    /// QuadCast 2 S: the direct header, then the six colour reports; `Ok(false)` if a reply was
    /// missing.
    fn write_matrix(&mut self, colors: &[Rgb]) -> Result<bool, String> {
        let mut confirmed = self.request(&matrix_header())?;
        for n in 0..MATRIX_REPORTS {
            confirmed &= self.request(&matrix_colors(colors, n))?;
        }
        Ok(confirmed)
    }

    /// QuadCast 2 S: sends one report and waits for the reply that echoes it; `Ok(false)`: none
    /// came. A few missing replies in a row end the connection.
    fn request(&mut self, report: &[u8; REPORT_LEN]) -> Result<bool, String> {
        let replied =
            exchange(self.link.as_mut(), report).map_err(|e| format!("cannot send to {}: {e}", self.label))?;
        if replied {
            self.missed = 0;
            return Ok(true);
        }
        self.missed += 1;
        if self.missed >= MAX_MISSED {
            return Err(format!("{} stopped replying (is HyperX NGENUITY or another program using it?)", self.label));
        }
        debug!("{}: no reply to report {:02x} {:02x} {:02x}", self.label, report[0], report[1], report[2]);
        Ok(false)
    }

    /// Writes colours that waited, repeats an unanswered frame, and keeps the colours shown.
    fn tick(&mut self) -> Result<(), String> {
        if !self.next_tick().is_some_and(|at| Instant::now() >= at) {
            return Ok(());
        }
        if let Some(colors) = self.pending.take().or_else(|| self.shown.clone()) {
            self.write(&colors)?;
        }
        Ok(())
    }

    fn next_tick(&self) -> Option<Instant> {
        let last = self.last_write?;
        if self.pending.is_some() || self.unconfirmed {
            return Some(last + MIN_INTERVAL);
        }
        self.shown.as_ref().map(|_| last + self.lights.keepalive())
    }
}

/// Sends `report` as an output report and waits for its reply; `Ok(false)`: none came in time.
fn exchange(link: &mut dyn HidLink, report: &[u8]) -> io::Result<bool> {
    // A late reply to an earlier report must not be taken for this one.
    link.flush_input()?;
    link.write(report)?;
    let deadline = Instant::now() + REPLY_TIMEOUT;
    loop {
        // Read first, then judge the deadline: a reply that arrived while this thread stood
        // still past it (a loaded machine) is still taken, with one read of what is waiting.
        let left = deadline.saturating_duration_since(Instant::now());
        match link.read(left)? {
            Some(reply) if echoes(&reply, report) => return Ok(true),
            // Another input report of the collection (a button, say).
            Some(_) if !left.is_zero() => {}
            Some(_) | None => return Ok(false),
        }
    }
}

/// The worker of one configured microphone.
#[derive(Debug)]
pub(crate) struct HyperxMic {
    select: Selector,
}

impl HyperxMic {
    pub(crate) fn new(select: Selector) -> Self {
        Self { select }
    }

    /// Opens the lighting collection of the first matching LED controller.
    fn connect(&self, bus: &dyn HidBus, claims: &Claims, owner: &str) -> Result<Session, WorkerError> {
        let mut all = Vec::new();
        for vid in [VID_KINGSTON, VID_HP] {
            let found = bus.devices(&HidFilter { vid: Some(vid), ..HidFilter::default() }).map_err(|e| {
                WorkerError::problem(crate::Problem::Internal, format!("cannot list the HID devices: {e}"))
            })?;
            all.extend(found);
        }
        let mut candidates: Vec<(&HidDevice, Lights)> =
            all.iter().filter(|d| self.select.wants(d)).filter_map(|d| lighting(d).map(|l| (d, l))).collect();
        // The known lighting collections first.
        candidates.sort_by_key(|(d, _)| d.usage_page != ZONES_USAGE_PAGE && d.usage_page != MATRIX_USAGE_PAGE);
        let mut problems = Vec::new();
        let mut kinds = Vec::new();
        let mut skipped = Vec::new();
        for (device, lights) in candidates {
            let claim = match self.select.claim(claims, device, owner) {
                Ok(claim) => claim,
                Err(why) => {
                    skipped.push((label(device), why));
                    continue;
                }
            };
            match bus.open(device) {
                Ok(link) => return Ok(Session::new(link, label(device), lights, claim)),
                Err(e) => {
                    debug!("HyperX interface {} ({:04x}:{:04x}): {e}", device.path, device.usage_page, device.usage);
                    kinds.push(crate::worker::usb_problem(&e));
                    problems.push(format!("{}: {e}", label(device)));
                }
            }
        }
        let matching = self.select.matcher.as_deref().map(|m| format!(" matching '{m}'")).unwrap_or_default();
        if !problems.is_empty() {
            return Err(WorkerError::problem(
                crate::worker::found_but_failed(&kinds),
                format!("the HyperX microphone{matching} cannot be opened: {}", problems.join("; ")),
            ));
        }
        if let Some(skipped) = skipped_message(&skipped) {
            return Err(WorkerError::problem(
                crate::Problem::NotFound,
                format!("no other HyperX microphone{matching} found: {skipped}"),
            ));
        }
        Err(WorkerError::problem(
            crate::Problem::NotFound,
            format!(
                "no HyperX QuadCast S, DuoCast or QuadCast 2 S{matching} found{} – is it connected? `tesserac fx \
             usb-devices` lists the USB devices",
                others(&all)
            ),
        ))
    }
}

/// The HyperX microphone devices present that cannot be driven, for the "not found" message: audio
/// devices, microphones without controllable lights, LED controllers whose lighting collection is
/// missing.
fn others(all: &[HidDevice]) -> String {
    let mut found: Vec<String> = Vec::new();
    for d in all {
        let Some(m) = model(d.vid, d.pid) else { continue };
        let text = match m.role {
            // Its lighting collection is there (the device was left out by `match`).
            Role::Controller(_) if all.iter().any(|o| (o.vid, o.pid) == (d.vid, d.pid) && lighting(o).is_some()) => {
                continue;
            }
            Role::Controller(_) => format!("{} without its lighting collection", label(d)),
            Role::Audio(_) | Role::Fixed(_) => match identify(d.vid, d.pid) {
                Some(k) => format!("{} ({:04x}:{:04x}): {}", k.model, d.vid, d.pid, k.note),
                None => continue,
            },
        };
        if !found.contains(&text) {
            found.push(text);
        }
    }
    if found.is_empty() { String::new() } else { format!(" (found: {})", found.join("; ")) }
}

impl Backend for HyperxMic {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let bus = ctx.timing.hid_bus.clone();
        let owner = ctx.specs().first().map(|s| s.name.clone()).unwrap_or_default();
        let session = self.connect(bus.0.as_ref(), &ctx.timing.hid_claims, &owner)?;
        let points = points(session.lights);
        ctx.set_discovered(Discovered::Hid(Arc::new(Found { label: session.label.clone(), points })));
        Ok(session)
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        if targets.is_empty() {
            return Ok(());
        }
        let count = session.lights.led_count();
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == count => {
                session.show(&f.colors).map_err(WorkerError::no_reply)
            }
            Some(_) => Ok(()),
            None => {
                // Off: black now (after the shortest gap), so it was sent when this returns.
                let black = vec![[0; 3]; count];
                if session.showing(&black) {
                    session.pending = None;
                    return Ok(());
                }
                if let Some(at) = session.ready_at()
                    && !ctx.sleep_until(at)
                {
                    return Err(WorkerError::Stopped);
                }
                session.write(&black).map_err(WorkerError::no_reply)
            }
        }
    }

    fn tick(&mut self, session: &mut Session, _ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        session.tick().map_err(WorkerError::no_reply)
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        session.next_tick()
    }

    fn close(&mut self, session: Session, _ctx: &mut Ctx) {
        // Without reports the microphone returns to its own lighting; nothing needs to be sent.
        debug!("{}: no more lighting reports, the microphone returns to its own lighting", session.label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_reports() {
        let header = display_header();
        assert_eq!(header.len(), 65);
        assert_eq!(&header[..10], &[0x00, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 0x01]);
        assert!(header[10..].iter().all(|b| *b == 0));
        let colors = zone_colors([1, 2, 3], [4, 5, 6]);
        assert_eq!(&colors[..9], &[0x00, 0x81, 1, 2, 3, 0x81, 4, 5, 6]);
        assert!(colors[9..].iter().all(|b| *b == 0));
    }

    #[test]
    fn matrix_reports() {
        assert_eq!(&matrix_header()[..4], &[0x44, 0x01, 0x06, 0x00]);
        assert!(matrix_header()[3..].iter().all(|b| *b == 0));
        let colors: Vec<Rgb> = (0..MATRIX_LEDS).map(|i| [u8::try_from(i).unwrap(), 1, 2]).collect();
        let first = matrix_colors(&colors, 0);
        assert_eq!(&first[..10], &[0x44, 0x02, 0x00, 0x00, 0, 1, 2, 1, 1, 2]);
        assert_eq!(&first[61..64], &[19, 1, 2], "twenty LEDs fill the report");
        let last = matrix_colors(&colors, 5);
        assert_eq!(&last[..7], &[0x44, 0x02, 0x05, 0x00, 100, 1, 2]);
        assert_eq!(&last[25..28], &[107, 1, 2]);
        assert!(last[28..].iter().all(|b| *b == 0), "only eight LEDs in the last report");
        assert!(matrix_colors(&[[9; 3]], 1)[4..].iter().all(|b| *b == 0), "missing LEDs are black");
        let mut reply = vec![0xFF; 64];
        reply[14..16].copy_from_slice(&[0x44, 0x02]);
        assert!(echoes(&reply, &last));
        assert!(!echoes(&reply, &matrix_header()));
        assert!(!echoes(&reply[..15], &last));
    }

    #[test]
    fn matrix_cells_follow_the_columns_around_the_capsule() {
        // The corners and column starts of OpenRGB's map.
        assert_eq!(matrix_cell(0), (10, 8));
        assert_eq!(matrix_cell(8), (10, 0));
        assert_eq!(matrix_cell(9), (11, 0));
        assert_eq!(matrix_cell(18), (0, 8));
        assert_eq!(matrix_cell(26), (0, 0));
        assert_eq!(matrix_cell(27), (1, 0));
        assert_eq!(matrix_cell(80), (6, 0));
        assert_eq!(matrix_cell(107), (9, 8));
        let mut cells: Vec<(usize, usize)> = (0..MATRIX_LEDS).map(matrix_cell).collect();
        cells.sort_unstable();
        cells.dedup();
        assert_eq!(cells.len(), MATRIX_LEDS, "every cell holds one LED");
        assert_eq!(points(Lights::Matrix).len(), MATRIX_LEDS);
        assert_eq!(points(Lights::Zones), [[0.0, 0.0], [0.0, 1.0]]);
    }

    #[test]
    fn models() {
        for m in &MODELS {
            assert_eq!(MODELS.iter().filter(|o| (o.vid, o.pid) == (m.vid, m.pid)).count(), 1, "{:04x}", m.pid);
        }
        let s = identify(VID_HP, 0x028C).unwrap();
        assert_eq!((s.model.as_str(), s.backend), ("HyperX QuadCast S, LED controller", Some(RgbBackend::HyperxMic)));
        assert!(s.note.contains("upper and the lower zone"), "{s:?}");
        assert_eq!(identify(VID_KINGSTON, 0x171F).unwrap().backend, Some(RgbBackend::HyperxMic));
        assert!(identify(VID_HP, 0x02B5).unwrap().note.contains("108 LEDs"));
        let audio = identify(VID_HP, 0x0294).unwrap();
        assert_eq!((audio.model.as_str(), audio.backend), ("HyperX QuadCast S, audio device", None));
        assert!(audio.note.contains("03f0:028c"), "{audio:?}");
        let original = identify(VID_KINGSTON, 0x16DF).unwrap();
        assert_eq!(original.backend, None);
        assert!(original.note.starts_with("not controllable"), "{original:?}");
        assert_eq!(identify(VID_HP, 0x0001), None);
        assert_eq!(identify(0x1E7D, 0x028C), None);
    }

    #[test]
    fn only_the_lighting_collection_is_used() {
        let qs = |page: u16, interface: u8, feature: u16| HidDevice {
            vid: VID_HP,
            pid: 0x028C,
            usage_page: page,
            usage: 0xFF00,
            interface: Some(interface),
            feature_len: feature,
            ..HidDevice::default()
        };
        assert_eq!(lighting(&qs(0xFF90, 0, 65)), Some(Lights::Zones));
        assert_eq!(lighting(&qs(0x000C, 1, 0)), None, "the consumer collection");
        assert_eq!(lighting(&qs(0xFFFF, 1, 0)), None, "the other vendor collection");
        assert_eq!(lighting(&qs(0xFF90, 0, 0)), None, "no feature reports");
        let audio = HidDevice { pid: 0x0294, ..qs(0xFF90, 0, 65) };
        assert_eq!(lighting(&audio), None, "the audio device is never driven");
        let two_s = HidDevice {
            vid: VID_HP,
            pid: 0x02B5,
            usage_page: 0xFF13,
            usage: 0xFF00,
            interface: Some(1),
            input_len: 64,
            output_len: 64,
            ..HidDevice::default()
        };
        assert_eq!(lighting(&two_s), Some(Lights::Matrix));
        assert_eq!(lighting(&HidDevice { interface: Some(0), usage: 0x0001, ..two_s.clone() }), None);
        assert_eq!(lighting(&HidDevice { input_len: 0, ..two_s }), None);
    }

    /// P5v11-N1: reports that are no echo, without a pause, end the wait at its deadline.
    #[test]
    fn a_flood_of_other_reports_ends_at_the_deadline() {
        let mut link = crate::hid::Flood(vec![0; 64]);
        let t = Instant::now();
        assert!(!exchange(&mut link, &[0x01, 0x02]).unwrap());
        assert!(t.elapsed() < REPLY_TIMEOUT + Duration::from_secs(2), "{:?}", t.elapsed());
    }
}

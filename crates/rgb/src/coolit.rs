//! The pump LED of Corsair liquid coolers made by CoolIT (Hydro H80i, H100i, H100i GT, H110i,
//! H110i GT and the older H80 and H100), driven over USB HID through `backend = "corsair-hydro"`.
//!
//! These coolers share the product id `1b1c:0c04` with other Corsair Link devices and tell
//! which one they are by a device id register. The protocol is public knowledge from
//! OpenCorsairLink, liquidctl's `coolit` driver and CorsairLinkPlusPlus (this is an independent
//! implementation). A request is one 64-byte output report without report id: a length byte
//! (the number of bytes that follow), then one or more commands, each a command id (a counter),
//! an operation, a register and its data. The reply is one 64-byte input report holding, per
//! command, its id and operation and the data read:
//!
//! ```text
//! request: len  (id op register data…)…
//! reply:   (id op data…)…
//! ```
//!
//! | op | meaning | request data | reply data |
//! |---|---|---|---|
//! | `06` | write one byte | value | – |
//! | `07` | read one byte | – | value |
//! | `09` | read two bytes | – | low, high |
//! | `0A` | write a block | length, bytes | – |
//! | `0B` | read a block | length | length, bytes |
//!
//! Registers Tessera uses (it never writes any other; the cooling registers `0C`–`1A` are left
//! alone):
//!
//! | register | meaning |
//! |---|---|
//! | `00` | device id (read): which cooler, see [`model_name`] |
//! | `01` | firmware version (read, two bytes) |
//! | `04` | the LED the following LED commands address |
//! | `05` | number of LEDs (read) |
//! | `06` | LED mode: bits 7–6 static colour (0), two- or four-colour cycle (1, 2), temperature colours (3); bits 2–0 the temperature sensor |
//! | `0B` | the LED's four cycle colours (`r g b` × 4, 12 bytes); static mode shows the first |
//!
//! When Tessera connects it reads the device id, the firmware version, the LED count and, per
//! LED, the mode and the cycle colours; every colour change then sends one request per LED
//! (select it, static mode, the colour four times), at most ten per second. The cooler keeps
//! the colour, so there is no keepalive. On exit the mode and colours read at the start are
//! written back (a static white if they could not be read). The details marked in docs/rgb.md
//! have not been verified on real hardware yet.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tracing::debug;

use crate::color::Rgb;
use crate::hid::{HidBus, HidDevice, HidLink, device_key};
use crate::worker::Failure;

/// Product id of the CoolIT-made coolers (shared with other Corsair Link devices).
pub(crate) const PID: u16 = 0x0C04;
/// Length of a request or reply (without the report id).
pub(crate) const REPORT_LEN: usize = 64;
/// How long to wait for a reply.
const REPLY_TIMEOUT: Duration = Duration::from_millis(300);
/// Device id requests tried before the handshake fails.
const ATTEMPTS: usize = 3;
/// Replies that may be missing in a row before the connection counts as broken.
const MAX_MISSED: u8 = 3;
/// Shortest time between two colour changes: the cooler's controller also runs pump and fans.
pub(crate) const MIN_INTERVAL: Duration = Duration::from_millis(100);
/// Most LEDs driven (the coolers have one).
pub(crate) const MAX_LEDS: u8 = 4;

pub(crate) const WRITE_BYTE: u8 = 0x06;
pub(crate) const READ_BYTE: u8 = 0x07;
pub(crate) const READ_WORD: u8 = 0x09;
pub(crate) const WRITE_BLOCK: u8 = 0x0A;
pub(crate) const READ_BLOCK: u8 = 0x0B;

pub(crate) const REG_DEVICE_ID: u8 = 0x00;
pub(crate) const REG_FIRMWARE: u8 = 0x01;
pub(crate) const REG_LED_SELECT: u8 = 0x04;
pub(crate) const REG_LED_COUNT: u8 = 0x05;
pub(crate) const REG_LED_MODE: u8 = 0x06;
pub(crate) const REG_LED_COLORS: u8 = 0x0B;

/// LED mode: one static colour (the first cycle colour), no temperature sensor bits.
pub(crate) const MODE_STATIC: u8 = 0x00;
/// Length of the cycle colours (four colours).
pub(crate) const CYCLE_LEN: usize = 12;
/// Shown on exit when the colours from before could not be read.
const FALLBACK: Rgb = [255, 255, 255];

/// What a device id stands for: the name, and whether it is a cooler (the others are Corsair
/// Link hubs and nodes, which this backend leaves alone).
pub(crate) fn model_name(device_id: u8) -> Option<(&'static str, bool)> {
    Some(match device_id {
        0x37 => ("Corsair Hydro H80", true),
        0x38 => ("Corsair Link Cooling Node", false),
        0x39 => ("Corsair Link Lighting Node", false),
        0x3A => ("Corsair Hydro H100", true),
        0x3B => ("Corsair Hydro H80i", true),
        0x3C => ("Corsair Hydro H100i", true),
        0x3D => ("Corsair Link Commander Mini", false),
        0x3E | 0x42 => ("Corsair Hydro H110i", true),
        0x3F => ("Corsair Link hub", false),
        0x40 => ("Corsair Hydro H100i GT", true),
        0x41 => ("Corsair Hydro H110i GT", true),
        _ => return None,
    })
}

/// A request being built: the length byte, then the commands.
#[derive(Debug, Clone)]
pub(crate) struct Request {
    bytes: [u8; REPORT_LEN],
    len: usize,
}

impl Request {
    fn new() -> Self {
        Self { bytes: [0; REPORT_LEN], len: 1 }
    }

    /// Appends the command `id op register data…` (cut to the space left).
    fn push(&mut self, id: u8, op: u8, register: u8, data: &[u8]) -> &mut Self {
        let command = [&[id, op, register][..], data].concat();
        let n = command.len().min(REPORT_LEN - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&command[..n]);
        self.len += n;
        self
    }

    /// The report: the length byte counts the bytes after it.
    pub(crate) fn finish(&self) -> [u8; REPORT_LEN] {
        let mut bytes = self.bytes;
        bytes[0] = u8::try_from(self.len - 1).unwrap_or(u8::MAX);
        bytes
    }
}

/// The four cycle colours, all `color`.
pub(crate) fn cycle_colors(color: Rgb) -> [u8; CYCLE_LEN] {
    let mut out = [0; CYCLE_LEN];
    for chunk in out.chunks_mut(3) {
        chunk.copy_from_slice(&color);
    }
    out
}

/// The LED state before Tessera took over: mode register and cycle colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LedState {
    pub mode: u8,
    pub colors: [u8; CYCLE_LEN],
}

/// The request exchange with a device. Command ids count from 20 to 255 and wrap, as in
/// CorsairLinkPlusPlus.
struct Channel {
    link: Box<dyn HidLink>,
    next_id: u8,
}

impl Channel {
    fn new(link: Box<dyn HidLink>) -> Self {
        // Varies between connections, so the first id does not repeat the last one of a
        // previous session.
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        Self { link, next_id: u8::try_from(nanos % 200).unwrap_or(0) + 20 }
    }

    fn id(&mut self) -> u8 {
        let id = self.next_id;
        self.next_id = if id == u8::MAX { 20 } else { id + 1 };
        id
    }

    /// Sends `request` and waits for its reply (the 64 bytes after the report id); `Ok(None)`:
    /// none came.
    fn exchange(&mut self, request: &Request) -> io::Result<Option<[u8; REPORT_LEN]>> {
        // A late reply to an earlier request must not be taken for this one.
        self.link.flush_input()?;
        let mut buf = [0u8; REPORT_LEN + 1];
        buf[1..].copy_from_slice(&request.finish());
        self.link.write(&buf)?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            // Read first, then judge the deadline: a reply that arrived while this thread stood
            // still past it (a loaded machine) is still taken, with one read of what is waiting.
            let left = deadline.saturating_duration_since(Instant::now());
            match self.link.read(left)? {
                Some(report) => {
                    if let Some(reply) = report.get(1..=REPORT_LEN).and_then(|r| <[u8; REPORT_LEN]>::try_from(r).ok()) {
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

    /// One command in a request of its own; the reply (the data starts at byte 2, after the
    /// echoed id and operation).
    fn read(&mut self, op: u8, register: u8, data: &[u8]) -> io::Result<Option<[u8; REPORT_LEN]>> {
        let id = self.id();
        let reply = self.exchange(Request::new().push(id, op, register, data))?;
        if let Some(r) = &reply
            && (r[0], r[1]) != (id, op)
        {
            debug!("CoolIT reply {:02x} {:02x} does not echo command {id:02x} {op:02x}", r[0], r[1]);
        }
        Ok(reply)
    }

    /// Selects LED `led` (its own request, so the read that follows addresses it).
    fn select(&mut self, led: u8) -> io::Result<Option<[u8; REPORT_LEN]>> {
        let id = self.id();
        self.exchange(Request::new().push(id, WRITE_BYTE, REG_LED_SELECT, &[led]))
    }

    /// Reads the mode and cycle colours of LED `led`.
    fn led_state(&mut self, led: u8) -> io::Result<Option<LedState>> {
        if self.select(led)?.is_none() {
            return Ok(None);
        }
        let Some(mode) = self.read(READ_BYTE, REG_LED_MODE, &[])? else { return Ok(None) };
        let len = u8::try_from(CYCLE_LEN).unwrap_or(u8::MAX);
        let Some(colors) = self.read(READ_BLOCK, REG_LED_COLORS, &[len])? else { return Ok(None) };
        if usize::from(colors[2]) != CYCLE_LEN {
            debug!("CoolIT LED {led}: the colours read back have length {}", colors[2]);
            return Ok(None);
        }
        let mut state = LedState { mode: mode[2], colors: [0; CYCLE_LEN] };
        state.colors.copy_from_slice(&colors[3..3 + CYCLE_LEN]);
        Ok(Some(state))
    }
}

/// The request that shows `colors` on LED `led`: select it, set `mode`, write the cycle
/// colours.
fn led_request(ids: [u8; 3], led: u8, mode: u8, colors: &[u8; CYCLE_LEN]) -> Request {
    let len = u8::try_from(CYCLE_LEN).unwrap_or(u8::MAX);
    let mut r = Request::new();
    r.push(ids[0], WRITE_BYTE, REG_LED_SELECT, &[led]);
    r.push(ids[1], WRITE_BYTE, REG_LED_MODE, &[mode]);
    r.push(ids[2], WRITE_BLOCK, REG_LED_COLORS, &[&[len][..], colors].concat());
    r
}

/// The LED states read before Tessera took over, by device (kept across reconnects, when the
/// cooler shows Tessera's colours).
pub(crate) type Saved = HashMap<String, Vec<Option<LedState>>>;

/// An open cooler.
pub(crate) struct Session {
    channel: Channel,
    pub(crate) label: String,
    led_count: usize,
    /// Per LED, the colour last sent and answered (empty until the first frame; `None`: not
    /// known, e.g. its request got no reply).
    sent: Vec<Option<Rgb>>,
    /// Colours waiting for [`MIN_INTERVAL`] to pass (or to be sent again).
    pending: Option<Vec<Rgb>>,
    last_write: Option<Instant>,
    /// Replies missing in a row.
    missed: u8,
    /// Per LED, its state before Tessera took over.
    saved: Vec<Option<LedState>>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("label", &self.label).field("led_count", &self.led_count).finish()
    }
}

impl Session {
    pub(crate) fn led_count(&self) -> usize {
        self.led_count
    }

    /// LED positions in millimetres: one LED is the pump; more form a row.
    pub(crate) fn points(&self) -> Vec<[f32; 2]> {
        (0..self.led_count).map(|i| [30.0 * f32::from(u8::try_from(i).unwrap_or(0)), 0.0]).collect()
    }

    /// Writes one LED; `Ok(false)`: no reply came. A missing reply is tolerated a few times in a
    /// row.
    fn write_led(&mut self, led: u8, mode: u8, colors: &[u8; CYCLE_LEN]) -> Result<bool, String> {
        let ids = [self.channel.id(), self.channel.id(), self.channel.id()];
        match self.channel.exchange(&led_request(ids, led, mode, colors)) {
            Ok(Some(_)) => {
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

    /// Whether the cooler shows `colors` (each sent and answered).
    fn showing(&self, colors: &[Rgb]) -> bool {
        self.sent.len() == colors.len() && self.sent.iter().zip(colors).all(|(s, c)| *s == Some(*c))
    }

    /// Shows `colors` (one per LED) unless they are shown already; a change that comes sooner
    /// than [`MIN_INTERVAL`] after the last one waits for [`Self::tick`].
    pub(crate) fn show(&mut self, colors: &[Rgb]) -> Result<(), String> {
        if self.showing(colors) {
            self.pending = None;
            return Ok(());
        }
        if self.last_write.is_some_and(|t| t.elapsed() < MIN_INTERVAL) {
            self.pending = Some(colors.to_vec());
            return Ok(());
        }
        self.write_colors(colors)
    }

    /// Writes the LEDs whose colour is not shown yet. A colour whose request got no reply (it
    /// may have been lost) is not booked as shown: it is sent again after [`MIN_INTERVAL`].
    fn write_colors(&mut self, colors: &[Rgb]) -> Result<(), String> {
        self.pending = None;
        if self.sent.len() != colors.len() {
            self.sent = vec![None; colors.len()];
        }
        let mut missing = false;
        for (i, color) in colors.iter().enumerate() {
            if self.sent[i] == Some(*color) {
                continue;
            }
            self.sent[i] = None;
            let led = u8::try_from(i).unwrap_or(u8::MAX);
            if self.write_led(led, MODE_STATIC, &cycle_colors(*color))? {
                self.sent[i] = Some(*color);
            } else {
                missing = true;
            }
        }
        self.last_write = Some(Instant::now());
        if missing {
            debug!("{}: a colour request got no reply; sent again", self.label);
            self.pending = Some(colors.to_vec());
        }
        Ok(())
    }

    /// Sends colours that waited for [`MIN_INTERVAL`].
    pub(crate) fn tick(&mut self) -> Result<(), String> {
        if self.next_tick().is_some_and(|at| Instant::now() >= at)
            && let Some(colors) = self.pending.take()
        {
            self.write_colors(&colors)?;
        }
        Ok(())
    }

    pub(crate) fn next_tick(&self) -> Option<Instant> {
        self.pending.as_ref().map(|_| self.last_write.map_or_else(Instant::now, |t| t + MIN_INTERVAL))
    }

    /// Writes back the mode and colours from before Tessera took over (a static white for an
    /// LED whose state could not be read).
    pub(crate) fn restore(&mut self) {
        for i in 0..self.led_count {
            let led = u8::try_from(i).unwrap_or(u8::MAX);
            let (mode, colors) = match self.saved.get(i).copied().flatten() {
                Some(s) => (s.mode, s.colors),
                None => (MODE_STATIC, cycle_colors(FALLBACK)),
            };
            if let Err(e) = self.write_led(led, mode, &colors) {
                debug!("{}: cannot restore LED {led}: {e}", self.label);
            }
        }
    }
}

/// "Model (1b1c:0c04, device id 0x41)".
fn label(device: &HidDevice, device_id: u8) -> String {
    let name = model_name(device_id).map_or("Corsair Link device", |(name, _)| name);
    format!("{name} ({:04x}:{:04x}, device id {device_id:#04x})", device.vid, device.pid)
}

/// Opens `device`, checks that it is a cooler, reads its LEDs and their state (or takes the
/// state saved by an earlier session from `saved`).
pub(crate) fn handshake(bus: &dyn HidBus, device: &HidDevice, saved: &mut Saved) -> Result<Session, Failure> {
    let link =
        bus.open(device).map_err(|e| Failure::new(crate::worker::usb_problem(&e), format!("cannot open it: {e}")))?;
    let mut channel = Channel::new(link);
    let talk = |e: io::Error| Failure::new(crate::worker::usb_problem(&e), format!("cannot talk to it: {e}"));
    let mut device_id = None;
    for _ in 0..ATTEMPTS {
        if let Some(r) = channel.read(READ_BYTE, REG_DEVICE_ID, &[]).map_err(talk)? {
            device_id = Some(r[2]);
            break;
        }
    }
    let device_id = device_id.ok_or_else(|| {
        "no reply to the device id request (is Corsair Link, iCUE or another program using it?)".to_owned()
    })?;
    let label = label(device, device_id);
    if let Some((name, false)) = model_name(device_id) {
        return Err(Failure::new(
            crate::Problem::Config,
            format!("it is a {name}, not a cooler (this backend drives the pump LED of CoolIT coolers)"),
        ));
    }
    if let Some(r) = channel.read(READ_WORD, REG_FIRMWARE, &[]).map_err(talk)? {
        debug!("{label}: firmware {}.{}.{}", r[3] >> 4, r[3] & 0x0F, r[2]);
    }
    let led_count = match channel.read(READ_BYTE, REG_LED_COUNT, &[]).map_err(talk)? {
        Some(r) if r[2] == 0 => return Err(format!("{label} reports no LEDs").into()),
        Some(r) if r[2] > MAX_LEDS => {
            debug!("{label}: {} LEDs reported, driving {MAX_LEDS}", r[2]);
            MAX_LEDS
        }
        Some(r) => r[2],
        None => {
            debug!("{label}: no reply to the LED count request, assuming one LED");
            1
        }
    };
    let key = device_key(&device.path);
    let states = match saved.get(&key) {
        Some(states) if states.len() == usize::from(led_count) => states.clone(),
        _ => {
            let mut states = Vec::with_capacity(usize::from(led_count));
            for led in 0..led_count {
                let state = channel.led_state(led).map_err(talk)?;
                if state.is_none() {
                    debug!("{label}: cannot read the state of LED {led}; a static white is restored on exit");
                }
                states.push(state);
            }
            saved.insert(key, states.clone());
            states
        }
    };
    debug!("{label}: {led_count} LED(s), state before Tessera {states:?}");
    Ok(Session {
        channel,
        label,
        led_count: usize::from(led_count),
        sent: Vec::new(),
        pending: None,
        last_write: None,
        missed: 0,
        saved: states,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_framed() {
        let mut r = Request::new();
        r.push(0x81, READ_BYTE, REG_DEVICE_ID, &[]);
        assert_eq!(&r.finish()[..5], &[3, 0x81, 0x07, 0x00, 0]);
        let r = led_request([1, 2, 3], 0, MODE_STATIC, &cycle_colors([10, 20, 30]));
        let bytes = r.finish();
        assert_eq!(bytes[0], 24, "three commands, 24 bytes after the length");
        assert_eq!(&bytes[1..9], &[1, 0x06, 0x04, 0, 2, 0x06, 0x06, 0x00]);
        assert_eq!(&bytes[9..13], &[3, 0x0A, 0x0B, 12]);
        assert_eq!(&bytes[13..25], &[10, 20, 30, 10, 20, 30, 10, 20, 30, 10, 20, 30]);
        assert!(bytes[25..].iter().all(|b| *b == 0));
        // Data that does not fit is cut, the length stays within the report.
        let mut long = Request::new();
        long.push(1, WRITE_BLOCK, REG_LED_COLORS, &[0xAA; 80]);
        assert_eq!(long.finish()[0], 63);
    }

    #[test]
    fn models() {
        assert_eq!(model_name(0x41), Some(("Corsair Hydro H110i GT", true)));
        assert_eq!(model_name(0x42), Some(("Corsair Hydro H110i", true)));
        assert_eq!(model_name(0x3E), Some(("Corsair Hydro H110i", true)));
        assert_eq!(model_name(0x3D).map(|m| m.1), Some(false));
        assert_eq!(model_name(0x99), None);
        let d = HidDevice { vid: 0x1B1C, pid: PID, ..HidDevice::default() };
        assert_eq!(label(&d, 0x3C), "Corsair Hydro H100i (1b1c:0c04, device id 0x3c)");
        assert_eq!(label(&d, 0x99), "Corsair Link device (1b1c:0c04, device id 0x99)");
    }

    /// P5v11-N1: reports that are no reply, without a pause, end the wait at its deadline.
    #[test]
    fn a_flood_of_other_reports_ends_at_the_deadline() {
        let mut channel = Channel::new(Box::new(crate::hid::Flood(vec![0; 2])));
        let t = Instant::now();
        assert!(channel.exchange(&Request::new()).unwrap().is_none());
        assert!(t.elapsed() < REPLY_TIMEOUT + Duration::from_secs(2), "{:?}", t.elapsed());
    }
}

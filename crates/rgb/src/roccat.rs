//! Roccat Kone Aimo and Kone Aimo Remastered mice (Turtle Beach), driven over USB HID.
//!
//! The protocol is public knowledge from OpenRGB's Roccat controllers (this is an independent
//! implementation). The mouse's vendor collection (interface 0, usage page `0x0B`) takes two
//! feature reports:
//!
//! | report | bytes | meaning |
//! |---|---|---|
//! | control | `0E 06 01 m 00 FF` | `m = 1`: the LEDs show what the host sends; `m = 0`: the mouse's own effect |
//! | LEDs | `0D 2E` + `(r g b 00)` × 11 | the colours of the eleven LEDs (46 bytes) |
//! | status (read) | `04 s 00` | `s = 1`: ready, `3`: busy; Roccat's software reads it before taking control and after every LED report |
//!
//! Like OpenRGB (which follows Roccat Swarm here), Tessera reads the status report before it
//! takes the LEDs over and after every LED report; the answer only goes to the debug log, and a
//! mouse that does not answer it is driven all the same (the reads stop for the session).
//! LED order: scroll wheel, left strip (four LEDs), right strip (four), lower left, lower right.
//! Tessera takes the LEDs over when it connects, repeats the frame every [`KEEPALIVE`] while
//! nothing changes and gives them back to the mouse's own effect (`m = 0`) when it stops or
//! the connection fails. The `m = 0` report, the LED order within the strips and whether the
//! mouse needs the keepalive have not been verified on real hardware yet (see docs/rgb.md).

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::color::Rgb;
use crate::hid::{Claim, Claims, Found, HidBus, HidDevice, HidFilter, HidLink, Known, Selector, skipped_message};
use crate::worker::{Backend, Ctx, Discovered, Frame, WorkerError};

/// Roccat's (Turtle Beach's) USB vendor id.
pub(crate) const VID: u16 = 0x1E7D;
/// The supported mice by product id.
pub(crate) const MODELS: [(u16, &str); 2] = [(0x2E27, "Roccat Kone Aimo"), (0x2E2C, "Roccat Kone Aimo Remastered")];
/// Usage page of the vendor collection that takes the lighting reports.
pub(crate) const USAGE_PAGE: u16 = 0x0B;
/// USB interface of that collection.
const INTERFACE: u8 = 0;
const CONTROL: u8 = 0x0E;
const CONTROL_LEN: u8 = 6;
const LEDS: u8 = 0x0D;
/// The status report.
const STATUS: u8 = 0x04;
/// Status: ready for the next report.
const STATUS_READY: u8 = 1;
/// Status: still busy with the last report.
const STATUS_BUSY: u8 = 3;
/// Length of the LED report, report id included.
pub(crate) const LEDS_LEN: usize = 46;
/// Number of LEDs.
pub(crate) const LED_COUNT: usize = 11;
/// The frame is repeated this long after the last send while nothing changes.
pub(crate) const KEEPALIVE: Duration = Duration::from_secs(1);

/// The control report: host control of the LEDs (`true`) or the mouse's own effect.
pub(crate) fn control(host: bool) -> [u8; CONTROL_LEN as usize] {
    [CONTROL, CONTROL_LEN, 0x01, u8::from(host), 0x00, 0xFF]
}

/// The LED report for `colors` (in LED order; missing LEDs are black, extra ones ignored).
pub(crate) fn leds(colors: &[Rgb]) -> [u8; LEDS_LEN] {
    let mut r = [0; LEDS_LEN];
    r[0] = LEDS;
    r[1] = LEDS_LEN as u8;
    for (i, c) in colors.iter().take(LED_COUNT).enumerate() {
        r[2 + i * 4..5 + i * 4].copy_from_slice(c);
    }
    r
}

/// LED positions in millimetres, seen from above with the buttons at the top (y down): the
/// scroll wheel, the left strip front to back, the right strip front to back, the lower left
/// and lower right LEDs at the back.
pub(crate) const POINTS: [[f32; 2]; LED_COUNT] = [
    [38.0, 24.0],
    [5.0, 50.0],
    [4.0, 66.0],
    [4.0, 82.0],
    [6.0, 98.0],
    [71.0, 50.0],
    [72.0, 66.0],
    [72.0, 82.0],
    [70.0, 98.0],
    [20.0, 124.0],
    [56.0, 124.0],
];

/// The model name of a supported mouse.
fn model(vid: u16, pid: u16) -> Option<&'static str> {
    MODELS.iter().find(|(p, _)| vid == VID && *p == pid).map(|(_, name)| *name)
}

/// What Tessera knows about a Roccat device.
pub(crate) fn identify(vid: u16, pid: u16) -> Option<Known> {
    model(vid, pid).map(|name| Known {
        model: name.into(),
        backend: Some(RgbBackend::Roccat),
        note: "backend = \"roccat\"".into(),
    })
}

/// "Model (vid:pid)", or the device's own strings for an unknown model.
fn label(device: &HidDevice) -> String {
    model(device.vid, device.pid)
        .map_or_else(|| device.label(), |m| format!("{m} ({:04x}:{:04x})", device.vid, device.pid))
}

/// The status from a status report (`04 s 00`), `None` for another report.
pub(crate) fn parse_status(report: &[u8]) -> Option<u8> {
    match report {
        [STATUS, status, ..] => Some(*status),
        _ => None,
    }
}

/// Reads the status report: `Ok(None)` if the answer is no status report.
fn read_status(link: &mut dyn HidLink) -> io::Result<Option<u8>> {
    link.get_feature(STATUS).map(|r| parse_status(&r))
}

/// An open mouse.
pub(crate) struct Session {
    link: Box<dyn HidLink>,
    label: String,
    /// Colours last sent (`None` until the first frame).
    sent: Option<Vec<Rgb>>,
    last_send: Option<Instant>,
    /// The mouse answers the status report (the reads stop at the first failure).
    status_reads: bool,
    /// No other worker drives the mouse while the session lasts.
    _claim: Claim,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("label", &self.label).field("last_send", &self.last_send).finish()
    }
}

impl Session {
    /// Reads the status after a report, as Roccat's software does; only logged.
    fn check_status(&mut self) {
        if !self.status_reads {
            return;
        }
        match read_status(self.link.as_mut()) {
            Ok(Some(STATUS_READY)) => {}
            Ok(Some(STATUS_BUSY)) => debug!("{}: the mouse is busy", self.label),
            Ok(Some(status)) => debug!("{}: status {status} after a report", self.label),
            Ok(None) => debug!("{}: the status report has another layout", self.label),
            Err(e) => {
                debug!("{}: no status report ({e}); not read again", self.label);
                self.status_reads = false;
            }
        }
    }

    /// Gives the LEDs back to the mouse's own effect.
    fn release(&mut self) {
        if let Err(e) = self.link.set_feature(&control(false)) {
            debug!("{}: cannot give the LEDs back: {e}", self.label);
        }
    }
}

/// The worker of one configured mouse.
#[derive(Debug)]
pub(crate) struct Roccat {
    select: Selector,
}

/// An opened mouse: its lighting collection, label, claim and whether it answers the status.
type Opened = (Box<dyn HidLink>, String, Claim, bool);

impl Roccat {
    pub(crate) fn new(select: Selector) -> Self {
        Self { select }
    }

    /// Opens the first matching mouse whose lighting collection accepts host control.
    fn connect(&self, bus: &dyn HidBus, claims: &Claims, owner: &str) -> Result<Opened, WorkerError> {
        let all = bus
            .devices(&HidFilter { vid: Some(VID), ..HidFilter::default() })
            .map_err(|e| WorkerError::problem(crate::Problem::Internal, format!("cannot list the HID devices: {e}")))?;
        let wanted = |d: &&HidDevice| model(d.vid, d.pid).is_some() && self.select.wants(d);
        // The lighting collection: feature reports long enough for the LED report, the vendor
        // usage page and interface 0 first.
        let mut candidates: Vec<&HidDevice> =
            all.iter().filter(wanted).filter(|d| usize::from(d.feature_len) >= LEDS_LEN).collect();
        let preferred = |d: &HidDevice| d.usage_page == USAGE_PAGE && d.interface.is_none_or(|i| i == INTERFACE);
        // Other collections only for a model whose lighting collection did not show up (they are
        // other interfaces of the same mouse, which may be another worker's).
        let models_found: Vec<(u16, u16)> =
            candidates.iter().filter(|d| preferred(d)).map(|d| (d.vid, d.pid)).collect();
        candidates.retain(|d| preferred(d) || !models_found.contains(&(d.vid, d.pid)));
        candidates.sort_by_key(|d| (d.usage_page != USAGE_PAGE, d.interface.is_some_and(|i| i != INTERFACE)));
        let mut problems = Vec::new();
        // Another program holding the mouse is the likely reason it refuses; a mouse unplugged
        // meanwhile is not found.
        let mut kinds = Vec::new();
        let mut skipped = Vec::new();
        for device in candidates {
            let claim = match self.select.claim(claims, device, owner) {
                Ok(claim) => claim,
                Err(why) => {
                    skipped.push((label(device), why));
                    continue;
                }
            };
            let opened = bus.open(device).and_then(|mut link| {
                // Read before taking control, as Roccat's software does; a mouse without the
                // report is driven all the same.
                let status = read_status(link.as_mut());
                if let Ok(Some(s)) = status
                    && s != STATUS_READY
                {
                    debug!("{}: status {s} before taking control", label(device));
                }
                link.set_feature(&control(true)).map(|()| (link, status.is_ok()))
            });
            match opened {
                Ok((link, status_reads)) => return Ok((link, label(device), claim, status_reads)),
                Err(e) => {
                    debug!("Roccat interface {} ({:04x}:{:04x}): {e}", device.path, device.usage_page, device.usage);
                    kinds.push(crate::worker::usb_problem(&e));
                    problems.push(format!("{}: {e}", label(device)));
                }
            }
        }
        let matching = self.select.matcher.as_deref().map(|m| format!(" matching '{m}'")).unwrap_or_default();
        if let Some(skipped) = skipped_message(&skipped)
            && problems.is_empty()
        {
            return Err(WorkerError::problem(
                crate::Problem::NotFound,
                format!("no other Roccat Kone Aimo{matching} found: {skipped}"),
            ));
        }
        if !problems.is_empty() {
            let kind = if kinds.iter().all(|k| *k == crate::Problem::NotFound) {
                crate::Problem::NotFound
            } else {
                crate::Problem::InUse
            };
            return Err(WorkerError::problem(
                kind,
                format!(
                    "the Roccat Kone Aimo{matching} did not accept host control of its LEDs (is another program like \
                 Roccat Swarm or SignalRGB using it?): {}",
                    problems.join("; ")
                ),
            ));
        }
        let mut others: Vec<String> =
            all.iter().filter(|d| model(d.vid, d.pid).is_none()).map(HidDevice::label).collect();
        others.dedup();
        let others = if others.is_empty() {
            String::new()
        } else {
            format!(" (other Roccat devices, which are not supported: {})", others.join(", "))
        };
        Err(WorkerError::problem(
            crate::Problem::NotFound,
            format!(
                "no Roccat Kone Aimo{matching} found{others} – is it connected? `tesserac fx usb-devices` lists the USB \
             devices"
            ),
        ))
    }

    /// Sends `colors` unless they were sent already (`force`: always).
    fn send_colors(session: &mut Session, colors: &[Rgb], force: bool) -> Result<(), WorkerError> {
        if !force && session.sent.as_deref() == Some(colors) {
            return Ok(());
        }
        session.link.set_feature(&leds(colors)).map_err(|e: io::Error| {
            WorkerError::problem(crate::worker::usb_problem(&e), format!("cannot send to {}: {e}", session.label))
        })?;
        session.sent = Some(colors.to_vec());
        session.last_send = Some(Instant::now());
        session.check_status();
        Ok(())
    }
}

impl Backend for Roccat {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let bus = ctx.timing.hid_bus.clone();
        let owner = ctx.specs().first().map(|s| s.name.clone()).unwrap_or_default();
        let (link, label, claim, status_reads) = self.connect(bus.0.as_ref(), &ctx.timing.hid_claims, &owner)?;
        ctx.set_discovered(Discovered::Hid(Arc::new(Found { label: label.clone(), points: POINTS.to_vec() })));
        Ok(Session { link, label, sent: None, last_send: None, status_reads, _claim: claim })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        if targets.is_empty() {
            return Ok(());
        }
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == LED_COUNT => {
                Self::send_colors(session, &f.colors, false)
            }
            Some(_) => Ok(()),
            None => Self::send_colors(session, &[[0; 3]; LED_COUNT], false),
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
        session.release();
    }

    fn abort(&mut self, mut session: Session, _ctx: &mut Ctx) {
        // The mouse may still answer (a single failed report): do not leave it frozen.
        session.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports() {
        assert_eq!(control(true), [0x0E, 0x06, 0x01, 0x01, 0x00, 0xFF]);
        assert_eq!(control(false), [0x0E, 0x06, 0x01, 0x00, 0x00, 0xFF]);
        let colors: Vec<Rgb> = (0..12u8).map(|i| [i, i + 100, i + 200]).collect();
        let r = leds(&colors);
        assert_eq!(&r[..2], &[0x0D, 0x2E]);
        assert_eq!(&r[2..10], &[0, 100, 200, 0, 1, 101, 201, 0]);
        assert_eq!(&r[42..46], &[10, 110, 210, 0], "the twelfth colour is dropped");
        assert_eq!(leds(&[[9, 9, 9]])[6..], [0; 40], "missing LEDs are black");
        assert_eq!(parse_status(&[0x04, 0x01, 0x00]), Some(1));
        assert_eq!(parse_status(&[0x0D, 0x01, 0x00]), None);
        assert_eq!(parse_status(&[]), None);
    }

    #[test]
    fn models() {
        assert_eq!(model(0x1E7D, 0x2E27), Some("Roccat Kone Aimo"));
        assert_eq!(model(0x1E7D, 0x2E2C), Some("Roccat Kone Aimo Remastered"));
        assert_eq!(model(0x1E7D, 0x2DD2), None);
        assert_eq!(model(0x1B1C, 0x2E27), None);
        let d = HidDevice { vid: 0x1E7D, pid: 0x2E2C, product: "ROCCAT Kone AIMO 16K".into(), ..HidDevice::default() };
        assert_eq!(label(&d), "Roccat Kone Aimo Remastered (1e7d:2e2c)");
        // The left strip is left of the wheel, the right strip right of it, the rear LEDs last.
        assert!(POINTS[1..5].iter().all(|p| p[0] < POINTS[0][0]));
        assert!(POINTS[5..9].iter().all(|p| p[0] > POINTS[0][0]));
        assert!(POINTS[9][1] > POINTS[4][1] && POINTS[10][1] > POINTS[8][1]);
    }
}

//! Govee lights via the Govee LAN API ("LAN Control" must be enabled for the light in the
//! Govee Home app).
//!
//! Commands are JSON datagrams to UDP port 4003 of the light:
//!
//! * `{"msg":{"cmd":"turn","data":{"value":1}}}` — on (`0` = off),
//! * `{"msg":{"cmd":"brightness","data":{"value":100}}}` — the light's own brightness (1–100),
//! * `{"msg":{"cmd":"colorwc","data":{"color":{"r":255,"g":0,"b":0},"colorTemInKelvin":0}}}` —
//!   a colour.
//!
//! A light shows a single colour: the average of its sample points (`led_count`, default one
//! point in the centre of its rectangle, laid out like LEDs). Before the first colour of a
//! session the light is switched on and its own brightness set to 100 %, so the configured
//! brightness and calibration are the only dimming. Colours are sent at most ten times per
//! second ([`MIN_INTERVAL`]; the lights drop faster updates) and only when they change.
//! "All off" switches the light off; shutdown too. Switching on and off is sent three times
//! ([`POWER_REPEATS`] extra copies, [`POWER_REPEAT_INTERVAL`] apart) because UDP may drop a
//! datagram, and a lost "off" would leave the light on all night.
//!
//! The API answers on a fixed UDP port (4002) of the client, which other Govee software on the
//! same PC may hold, so answers are not awaited: the status shows `connected` once the socket
//! is set up, and a light that ignores the commands (LAN Control off, wrong address) shows no
//! error.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::DeviceStatus;
use crate::color::Rgb;
use crate::mapping::AutoGeometry;
use crate::net;
use crate::spec::DeviceSpec;
use crate::worker::{Backend, Ctx, Derived, Discovered, Entry, Frame, Link, Sink, StatusKey, Target, WorkerError};

/// Default UDP port of the Govee LAN API.
pub(crate) const DEFAULT_PORT: u16 = 4003;
/// Shortest gap between two colour commands.
pub(crate) const MIN_INTERVAL: Duration = Duration::from_millis(100);
/// Most sample points of a light.
pub(crate) const MAX_SAMPLES: u32 = 256;
/// Extra copies of a `turn` command (UDP may lose one).
pub(crate) const POWER_REPEATS: u8 = 2;
/// Gap between the copies of a `turn` command.
pub(crate) const POWER_REPEAT_INTERVAL: Duration = Duration::from_millis(100);

/// The `turn` command.
pub(crate) fn turn(on: bool) -> String {
    format!(r#"{{"msg":{{"cmd":"turn","data":{{"value":{}}}}}}}"#, u8::from(on))
}

/// The `brightness` command (1–100).
pub(crate) fn brightness(percent: u8) -> String {
    format!(r#"{{"msg":{{"cmd":"brightness","data":{{"value":{}}}}}}}"#, percent.clamp(1, 100))
}

/// The `colorwc` command.
pub(crate) fn color(c: Rgb) -> String {
    format!(
        r#"{{"msg":{{"cmd":"colorwc","data":{{"color":{{"r":{},"g":{},"b":{}}},"colorTemInKelvin":0}}}}}}"#,
        c[0], c[1], c[2]
    )
}

/// The average of `colors` (rounded; black for none).
pub(crate) fn average(colors: &[Rgb]) -> Rgb {
    if colors.is_empty() {
        return [0; 3];
    }
    let n = colors.len() as u64;
    let mut sum = [0u64; 3];
    for c in colors {
        for (s, v) in sum.iter_mut().zip(c) {
            *s += u64::from(*v);
        }
    }
    sum.map(|s| u8::try_from((s + n / 2) / n).unwrap_or(u8::MAX))
}

/// Derives the target and status of a Govee light.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link) -> Derived {
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let samples = spec.led_count.unwrap_or(1).clamp(1, MAX_SAMPLES);
    out.targets.push(Target {
        name: spec.name.clone(),
        placement: spec.placement.clone(),
        calibration: spec.calibration,
        led_count: samples as usize,
        geometry: Arc::new(AutoGeometry::Line),
        sink: Sink::Govee,
    });
    out.statuses.push(Entry {
        key: StatusKey::Configured(spec.index),
        status: DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::Govee,
            state: link.state,
            led_count: Some(1),
            error: link.error.clone(),
            controller: None,
            problem: link.problem,
            activity: crate::Activity::default(),
        },
    });
    out
}

/// An open UDP "connection" to a Govee light.
#[derive(Debug)]
pub(crate) struct Session {
    socket: UdpSocket,
    /// The light's power as last commanded (`None` = unknown, at the start).
    power: Option<bool>,
    /// Copies of the last `turn` command still to send, and when the last one was sent.
    power_repeats: u8,
    power_sent: Option<Instant>,
    /// The light's own brightness was set to 100 % in this session.
    brightness_set: bool,
    /// The colour the light shows.
    current: Option<Rgb>,
    /// A colour waiting for [`MIN_INTERVAL`] to pass.
    pending: Option<Rgb>,
    last_color: Option<Instant>,
}

/// The Govee backend of one light.
#[derive(Debug)]
pub(crate) struct Govee {
    host: String,
    port: u16,
    peer: String,
}

impl Govee {
    pub(crate) fn new(host: String, port: u16) -> Self {
        let peer = net::peer(&host, port);
        Self { host, port, peer }
    }

    fn send_raw(&self, session: &Session, command: &str) -> Result<(), WorkerError> {
        session.socket.send(command.as_bytes()).map(drop).map_err(|e| self.send_error(&e))
    }

    fn send_error(&self, e: &io::Error) -> WorkerError {
        match e.kind() {
            io::ErrorKind::ConnectionRefused => WorkerError::problem(
                crate::Problem::Ignored,
                format!(
                    "Govee light {} does not accept LAN commands – enable \"LAN Control\" for it in the Govee Home \
                     app",
                    self.peer
                ),
            ),
            _ => WorkerError::problem(
                crate::Problem::Unreachable,
                format!("cannot send to Govee light {}: {e}", self.peer),
            ),
        }
    }

    fn set_power(&self, session: &mut Session, on: bool) -> Result<(), WorkerError> {
        if session.power != Some(on) {
            self.send_raw(session, &turn(on))?;
            session.power = Some(on);
            session.power_repeats = POWER_REPEATS;
            session.power_sent = Some(Instant::now());
        }
        Ok(())
    }

    /// When the next copy of the last `turn` command is due.
    fn power_repeat_due(session: &Session) -> Option<Instant> {
        if session.power_repeats == 0 {
            return None;
        }
        session.power_sent.map(|t| t + POWER_REPEAT_INTERVAL)
    }

    /// Sends the next copy of the last `turn` command if it is due.
    fn repeat_power(&self, session: &mut Session, now: Instant) -> Result<(), WorkerError> {
        let (Some(on), Some(due)) = (session.power, Self::power_repeat_due(session)) else { return Ok(()) };
        if now < due {
            return Ok(());
        }
        session.power_repeats -= 1;
        session.power_sent = Some(now);
        self.send_raw(session, &turn(on))
    }

    /// Sends the pending colour if the rate limit allows it.
    fn flush(&self, session: &mut Session, now: Instant) -> Result<(), WorkerError> {
        let Some(c) = session.pending else { return Ok(()) };
        if session.last_color.is_some_and(|t| now.saturating_duration_since(t) < MIN_INTERVAL) {
            return Ok(());
        }
        self.send_raw(session, &color(c))?;
        session.pending = None;
        session.current = Some(c);
        session.last_color = Some(now);
        Ok(())
    }
}

impl Backend for Govee {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let addr = net::resolve(&self.host, self.port)?
            .into_iter()
            .next()
            .ok_or_else(|| WorkerError::failed(format!("'{}' did not resolve", self.host)))?;
        let local: SocketAddr =
            if addr.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (Ipv6Addr::UNSPECIFIED, 0).into() };
        let socket = UdpSocket::bind(local).map_err(|e| format!("cannot open a UDP socket: {e}"))?;
        socket.connect(addr).map_err(|e| format!("cannot reach Govee light {}: {e}", self.peer))?;
        socket.set_write_timeout(Some(ctx.timing.io)).map_err(|e| format!("cannot set up the UDP socket: {e}"))?;
        ctx.set_discovered(Discovered::Nothing);
        Ok(Session {
            socket,
            power: None,
            power_repeats: 0,
            power_sent: None,
            brightness_set: false,
            current: None,
            pending: None,
            last_color: None,
        })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        let Some(target) = targets.first() else { return Ok(()) };
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == target.led_count => {
                let c = average(&f.colors);
                self.set_power(session, true)?;
                if !session.brightness_set {
                    self.send_raw(session, &brightness(100))?;
                    session.brightness_set = true;
                }
                session.pending = (session.current != Some(c)).then_some(c);
                self.flush(session, Instant::now())
            }
            Some(_) => Ok(()),
            None => {
                session.pending = None;
                session.current = None;
                self.set_power(session, false)
            }
        }
    }

    fn tick(&mut self, session: &mut Session, _ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        let now = Instant::now();
        self.flush(session, now)?;
        self.repeat_power(session, now)
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        let color = session.pending.map(|_| session.last_color.map_or_else(Instant::now, |t| t + MIN_INTERVAL));
        [color, Self::power_repeat_due(session)].into_iter().flatten().min()
    }

    fn close(&mut self, session: Session, _ctx: &mut Ctx) {
        if session.power.is_none() {
            return;
        }
        for copy in 0..=POWER_REPEATS {
            if copy > 0 {
                std::thread::sleep(POWER_REPEAT_INTERVAL);
            }
            if let Err(e) = self.send_raw(&session, &turn(false)) {
                debug!("Govee light {}: cannot switch it off: {e}", self.peer);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(turn(true), r#"{"msg":{"cmd":"turn","data":{"value":1}}}"#);
        assert_eq!(turn(false), r#"{"msg":{"cmd":"turn","data":{"value":0}}}"#);
        assert_eq!(brightness(250), r#"{"msg":{"cmd":"brightness","data":{"value":100}}}"#);
        assert_eq!(brightness(0), r#"{"msg":{"cmd":"brightness","data":{"value":1}}}"#);
        assert_eq!(
            color([255, 8, 0]),
            r#"{"msg":{"cmd":"colorwc","data":{"color":{"r":255,"g":8,"b":0},"colorTemInKelvin":0}}}"#
        );
        for c in [turn(true), brightness(50), color([1, 2, 3])] {
            serde_json::from_str::<serde_json::Value>(&c).unwrap();
        }
    }

    #[test]
    fn averages_round_to_nearest() {
        assert_eq!(average(&[]), [0, 0, 0]);
        assert_eq!(average(&[[10, 0, 255]]), [10, 0, 255]);
        assert_eq!(average(&[[0, 1, 255], [1, 2, 0]]), [1, 2, 128]);
        assert_eq!(average(&[[255; 3]; 300]), [255; 3]);
    }
}

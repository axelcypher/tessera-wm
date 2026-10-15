//! WLED realtime UDP protocol.
//!
//! Frames go to the controller's realtime UDP port (21324 by default) as
//!
//! * **DRGB** (`[2, timeout, r, g, b, …]`) for up to 490 LEDs, or
//! * **DNRGB** (`[4, timeout, start_hi, start_lo, r, g, b, …]`), up to 489 LEDs per packet, for
//!   longer strips.
//!
//! The timeout byte is the number of seconds WLED stays in realtime mode without packets.
//! Tessera uses 2 s and repeats the last frame at least once per second while active, so the
//! strip keeps its colours when the canvas is static and returns to its own effects about two
//! seconds after Tessera disappears. On shutdown a final black frame with a 1 s timeout hands
//! the strip back quickly.
//!
//! "All off" (session locked, displays off, the PC suspending) sends black with the timeout
//! 255, which WLED documents as "stay in realtime mode until the next packet": the strip stays
//! dark without keepalives, also while the PC sleeps. The black is sent three times
//! ([`OFF_REPEATS`] extra copies, [`OFF_REPEAT_INTERVAL`] apart) because UDP may drop a
//! datagram; after that the worker sends nothing until the next frame.
//!
//! If `led_count` is not configured, it is read from `GET http://host/json/info` (`leds.count`)
//! on every (re)connect.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::DeviceStatus;
use crate::color::{BLACK, Rgb};
use crate::http::{HttpClient, Method, Url};
use crate::mapping::AutoGeometry;
use crate::net::{self, Service};
use crate::spec::{DeviceSpec, MAX_WLED_LEDS};
use crate::worker::{Backend, Ctx, Derived, Discovered, Entry, Frame, Link, Sink, StatusKey, Target, WorkerError};

/// DRGB protocol byte.
pub(crate) const DRGB: u8 = 2;
/// DNRGB protocol byte.
pub(crate) const DNRGB: u8 = 4;
/// Most LEDs in one DRGB packet.
pub(crate) const DRGB_MAX_LEDS: usize = 490;
/// Most LEDs in one DNRGB packet.
pub(crate) const DNRGB_MAX_LEDS: usize = 489;
/// Realtime timeout while streaming (seconds).
pub(crate) const TIMEOUT_ACTIVE: u8 = 2;
/// Realtime timeout of the final frame (seconds).
pub(crate) const TIMEOUT_RELEASE: u8 = 1;
/// Realtime "timeout" of black while off: 255 = no timeout (stay in realtime mode).
pub(crate) const TIMEOUT_OFF: u8 = 255;
/// Extra copies of the "off" packet (UDP may lose one).
pub(crate) const OFF_REPEATS: u8 = 2;
/// Gap between the copies of the "off" packet.
pub(crate) const OFF_REPEAT_INTERVAL: Duration = Duration::from_millis(100);

/// Encodes `colors` into realtime packets (reusing `buf`) and passes each to `send`.
pub(crate) fn for_each_packet(
    colors: &[Rgb],
    timeout: u8,
    buf: &mut Vec<u8>,
    mut send: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if colors.is_empty() {
        return Ok(());
    }
    if colors.len() <= DRGB_MAX_LEDS {
        buf.clear();
        buf.extend_from_slice(&[DRGB, timeout]);
        buf.extend(colors.iter().flatten());
        return send(buf);
    }
    for (i, chunk) in colors.chunks(DNRGB_MAX_LEDS).enumerate() {
        // Strips are limited to MAX_WLED_LEDS, far below the u16 start index limit.
        let start = u16::try_from(i * DNRGB_MAX_LEDS).unwrap_or(u16::MAX).to_be_bytes();
        buf.clear();
        buf.extend_from_slice(&[DNRGB, timeout, start[0], start[1]]);
        buf.extend(chunk.iter().flatten());
        send(buf)?;
    }
    Ok(())
}

/// Reads `leds.count` from a `/json/info` response.
pub(crate) fn parse_info(body: &[u8]) -> Result<u32, String> {
    #[derive(Deserialize)]
    struct Info {
        leds: Leds,
    }
    #[derive(Deserialize)]
    struct Leds {
        count: u32,
    }
    let info: Info = serde_json::from_slice(body).map_err(|e| format!("no LED count in the answer ({e})"))?;
    match info.leds.count {
        0 => Err("WLED reports 0 LEDs".into()),
        n if n > MAX_WLED_LEDS => Err(format!("WLED reports {n} LEDs, more than the supported {MAX_WLED_LEDS}")),
        n => Ok(n),
    }
}

/// Derives the target and status of a WLED device.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let queried = match discovered {
        Discovered::Wled(n) => Some(*n),
        _ => None,
    };
    let leds = spec.led_count.or(queried).filter(|n| (1..=MAX_WLED_LEDS).contains(n));
    if let Some(n) = leds {
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: n as usize,
            geometry: Arc::new(AutoGeometry::Line),
            sink: Sink::Wled,
        });
    }
    out.statuses.push(Entry {
        key: StatusKey::Configured(spec.index),
        status: DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::Wled,
            state: link.state,
            led_count: leds,
            error: link.error.clone(),
            controller: None,
        },
    });
    out
}

/// An open UDP "connection" to a WLED controller.
#[derive(Debug)]
pub(crate) struct Session {
    socket: UdpSocket,
    packet: Vec<u8>,
    /// Last frame sent (the keepalive repeats it).
    last: Vec<Rgb>,
    next: Vec<Rgb>,
    last_send: Option<Instant>,
    keepalive: Duration,
    /// The strip shows "off" (black with [`TIMEOUT_OFF`]): no keepalive, only the remaining
    /// redundant copies.
    off: bool,
    off_repeats: u8,
}

/// The WLED backend of one controller.
#[derive(Debug)]
pub(crate) struct Wled {
    host: String,
    port: u16,
    peer: String,
}

impl Wled {
    pub(crate) fn new(host: String, port: u16) -> Self {
        let peer = net::peer(&host, port);
        Self { host, port, peer }
    }

    /// Whether the configuration leaves the LED count to the controller.
    fn led_count_unknown(ctx: &Ctx) -> bool {
        ctx.specs().first().is_some_and(|s| s.led_count.is_none())
    }

    /// Reads the LED count from `/json/info` and publishes it.
    fn query_led_count(&self, ctx: &Ctx) -> Result<(), WorkerError> {
        let url = Url::new(&self.host, ctx.timing.wled_http_port, "/json/info");
        let mut client = HttpClient::new(ctx.timing.connect, ctx.timing.io, Service::Wled);
        let response =
            client.request(Method::Get, &url, None, ctx.stop_flag()).map_err(|e| match WorkerError::from(e) {
                WorkerError::Failed(m) => WorkerError::Failed(format!("cannot read the LED count from WLED: {m}")),
                stopped => stopped,
            })?;
        if response.status != 200 {
            return Err(WorkerError::Failed(format!("{url} answered with HTTP status {}", response.status)));
        }
        let count = parse_info(&response.body).map_err(|e| format!("unexpected answer from {url}: {e}"))?;
        debug!("WLED {}: {count} LEDs", self.peer);
        ctx.set_discovered(Discovered::Wled(count));
        Ok(())
    }

    fn send_error(&self, e: &io::Error) -> WorkerError {
        WorkerError::Failed(match e.kind() {
            io::ErrorKind::ConnectionRefused => format!(
                "WLED {} does not accept realtime UDP packets – check the port and that \"Receive UDP realtime\" \
                 is enabled in WLED's sync settings",
                self.peer
            ),
            _ => format!("cannot send to WLED {}: {e}", self.peer),
        })
    }

    /// Sends `session.last` with the given realtime timeout.
    fn transmit(&self, session: &mut Session, timeout: u8) -> Result<(), WorkerError> {
        let Session { socket, packet, last, .. } = session;
        for_each_packet(last, timeout, packet, |p| socket.send(p).map(drop)).map_err(|e| self.send_error(&e))?;
        session.last_send = Some(Instant::now());
        Ok(())
    }
}

impl Backend for Wled {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        if Self::led_count_unknown(ctx) {
            self.query_led_count(ctx)?;
        }
        let addr = net::resolve(&self.host, self.port)?
            .into_iter()
            .next()
            .ok_or_else(|| WorkerError::Failed(format!("'{}' did not resolve", self.host)))?;
        let local: SocketAddr =
            if addr.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (Ipv6Addr::UNSPECIFIED, 0).into() };
        let socket = UdpSocket::bind(local).map_err(|e| format!("cannot open a UDP socket: {e}"))?;
        socket.connect(addr).map_err(|e| format!("cannot reach WLED {}: {e}", self.peer))?;
        socket.set_write_timeout(Some(ctx.timing.io)).map_err(|e| format!("cannot set up the UDP socket: {e}"))?;
        Ok(Session {
            socket,
            packet: Vec::with_capacity(4 + 3 * DRGB_MAX_LEDS),
            last: Vec::new(),
            next: Vec::new(),
            last_send: None,
            keepalive: ctx.timing.wled_keepalive,
            off: false,
            off_repeats: 0,
        })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        let Some(target) = targets.first() else { return Ok(()) };
        session.next.clear();
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == target.led_count => {
                session.next.extend_from_slice(&f.colors);
            }
            Some(_) => return Ok(()), // rendered for an outdated LED count
            None => session.next.resize(target.led_count, BLACK),
        }
        let off = frame.is_none();
        // The timeout byte changes with the mode, so a mode change is always sent.
        if session.last_send.is_some() && session.next == session.last && session.off == off {
            return Ok(()); // unchanged; the keepalive refreshes it (or nothing does, while off)
        }
        std::mem::swap(&mut session.next, &mut session.last);
        session.off = off;
        session.off_repeats = if off { OFF_REPEATS } else { 0 };
        self.transmit(session, if off { TIMEOUT_OFF } else { TIMEOUT_ACTIVE })
    }

    fn tick(&mut self, session: &mut Session, ctx: &mut Ctx, specs_changed: bool) -> Result<(), WorkerError> {
        if specs_changed && Self::led_count_unknown(ctx) && !matches!(ctx.discovered(), Discovered::Wled(_)) {
            self.query_led_count(ctx)?;
        }
        if self.next_tick(session).is_some_and(|at| Instant::now() >= at) {
            if session.off {
                session.off_repeats = session.off_repeats.saturating_sub(1);
                self.transmit(session, TIMEOUT_OFF)?;
            } else {
                self.transmit(session, TIMEOUT_ACTIVE)?;
            }
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        let last = session.last_send?;
        if session.off {
            // Black with "no timeout" needs no keepalive; only the redundant copies are left.
            (session.off_repeats > 0).then(|| last + OFF_REPEAT_INTERVAL)
        } else {
            Some(last + session.keepalive)
        }
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        if session.last_send.is_none() {
            return; // never entered realtime mode
        }
        session.last.fill(BLACK);
        if let Err(e) = self.transmit(&mut session, TIMEOUT_RELEASE) {
            debug!("WLED {}: final frame failed: {e}", self.peer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConnectionState;
    use crate::color::Calibration;
    use crate::mapping::{Placement, Rect};

    fn packets(colors: &[Rgb], timeout: u8) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut buf = Vec::new();
        for_each_packet(colors, timeout, &mut buf, |p| {
            out.push(p.to_vec());
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn drgb_for_short_strips() {
        assert!(packets(&[], 2).is_empty());
        assert_eq!(packets(&[[1, 2, 3], [4, 5, 6]], 2), [vec![2, 2, 1, 2, 3, 4, 5, 6]]);
        let p = packets(&vec![[7, 8, 9]; DRGB_MAX_LEDS], 1);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].len(), 2 + 3 * DRGB_MAX_LEDS);
        assert_eq!(&p[0][..5], &[DRGB, 1, 7, 8, 9]);
    }

    #[test]
    fn dnrgb_splits_long_strips() {
        let colors: Vec<Rgb> = (0..1000u32).map(|i| [(i % 256) as u8, (i / 256) as u8, 0]).collect();
        let p = packets(&colors, 2);
        assert_eq!(p.len(), 3);
        let starts: Vec<u16> = p.iter().map(|p| u16::from_be_bytes([p[2], p[3]])).collect();
        assert_eq!(starts, [0, 489, 978]);
        assert_eq!(p.iter().map(|p| (p.len() - 4) / 3).collect::<Vec<_>>(), [489, 489, 22]);
        assert!(p.iter().all(|p| p[0] == DNRGB && p[1] == 2));
        // LED 489 (= 0x1e9) opens the second packet.
        assert_eq!(&p[1][4..7], &[0xe9, 1, 0]);
        assert_eq!(&p[2][p[2].len() - 3..], &[(999 % 256) as u8, 3, 0]);
        // 491 LEDs already need DNRGB.
        assert_eq!(packets(&vec![[0; 3]; 491], 2).len(), 2);
    }

    #[test]
    fn info_parsing() {
        let body = br#"{"ver":"0.14.4","leds":{"count":144,"pwr":0,"fps":42,"seglc":[1]},"name":"WLED"}"#;
        assert_eq!(parse_info(body), Ok(144));
        assert!(parse_info(br#"{"leds":{"count":0}}"#).unwrap_err().contains("0 LEDs"));
        assert!(parse_info(br#"{"leds":{"count":20000}}"#).is_err());
        assert!(parse_info(br#"{"leds":{}}"#).is_err());
        assert!(parse_info(b"<html>").is_err());
    }

    #[test]
    fn derive_prefers_the_configured_count() {
        let mut spec = DeviceSpec {
            index: 3,
            name: "Strip".into(),
            placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), Default::default(), false),
            calibration: Calibration::NEUTRAL,
            matcher: String::new(),
            zone: None,
            led_count: Some(30),
            razer: None,
            token: None,
            hid_match: None,
            layout_file: None,
        };
        let link = Link { state: ConnectionState::Connected, error: None };
        let d = derive(std::slice::from_ref(&spec), &link, &Discovered::Wled(60));
        assert_eq!(d.targets[0].led_count, 30);
        assert_eq!(d.statuses[0].key, StatusKey::Configured(3));
        spec.led_count = None;
        let d = derive(std::slice::from_ref(&spec), &link, &Discovered::Wled(60));
        assert_eq!(d.statuses[0].status.led_count, Some(60));
        let d = derive(std::slice::from_ref(&spec), &link, &Discovered::Nothing);
        assert!(d.targets.is_empty());
        assert_eq!(d.statuses[0].status.led_count, None);
    }
}

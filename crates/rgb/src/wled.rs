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
//! On shutdown the black hand-back frame is sent three times as well ([`RELEASE_REPEATS`]): if
//! the only copy were lost after an "off", the strip would stay dark until WLED restarts.
//!
//! If `led_count` is not configured, it is read from `GET http://host/json/info` (`leds.count`,
//! with a 3 s timeout: controllers on a weak Wi-Fi link answer slowly) before the first frame.
//! The count is kept across reconnects, so a controller that answers HTTP only now and then is
//! asked once.
//!
//! UDP gives no answer, so while connected a reachability check asks for `/json/info` now and
//! then on a thread of its own (see `Probe`). A controller that does not answer is reported as a
//! problem of the network or the device (Tessera keeps sending); one that answers but is not in
//! realtime mode while Tessera sends does not take the packets (a setting of WLED, or a
//! firewall); one that shows the realtime data of another address is driven by someone else.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tessera_config::fx::RgbBackend;
use tracing::{debug, info, warn};

use crate::color::{BLACK, Rgb};
use crate::http::{HttpClient, HttpError, Method, Url};
use crate::mapping::AutoGeometry;
use crate::net::{self, Service};
use crate::spec::{DeviceSpec, MAX_WLED_LEDS};
use crate::worker::{
    Backend, Ctx, Derived, Discovered, Entry, Failure, Frame, Link, ProbeTiming, Sink, StatusKey, Target, WorkerError,
};
use crate::{ConnectionState, DeviceStatus, Problem};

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
            problem: link.problem,
            activity: crate::Activity::default(),
        },
    });
    out
}

/// What the reachability check learned from `/json/info` (every field is optional: an answer
/// of any kind proves that the controller is there).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct State {
    /// `leds.count`.
    pub count: Option<u32>,
    /// `live`: the controller shows realtime data.
    pub live: Option<bool>,
    /// `lip`: the address the realtime data comes from.
    pub source: Option<IpAddr>,
}

/// Reads what the reachability check needs from a `/json/info` response; anything missing or
/// malformed is left out.
pub(crate) fn parse_state(body: &[u8]) -> State {
    #[derive(Deserialize)]
    struct Info {
        #[serde(default)]
        leds: Option<Leds>,
        #[serde(default)]
        live: Option<bool>,
        #[serde(default)]
        lip: Option<String>,
    }
    #[derive(Deserialize)]
    struct Leds {
        #[serde(default)]
        count: Option<u32>,
    }
    let Ok(info) = serde_json::from_slice::<Info>(body) else { return State::default() };
    State {
        count: info.leds.and_then(|l| l.count).filter(|n| (1..=MAX_WLED_LEDS).contains(n)),
        live: info.live,
        source: info.lip.and_then(|ip| ip.trim().parse().ok()),
    }
}

/// Consecutive checks that must agree before "not receiving" or "another source" is reported
/// (a lost packet or two must not raise it).
const ODD_CHECKS: u8 = 2;

/// How often a running reachability check is looked at.
const PROBE_POLL: Duration = Duration::from_millis(50);

/// The hand-back frame on shutdown is sent this many times more (UDP over Wi-Fi may lose one).
pub(crate) const RELEASE_REPEATS: u8 = 2;

/// Gap between the copies of the hand-back frame.
pub(crate) const RELEASE_REPEAT_INTERVAL: Duration = Duration::from_millis(40);

/// What a reachability check found.
type ProbeResult = Result<State, Failure>;

/// Asks the controller for `/json/info` (on the check's own thread).
fn fetch_state(host: &str, port: u16, timeout: Duration, cancel: &AtomicBool) -> ProbeResult {
    let url = Url::new(host, port, "/json/info");
    let mut client = HttpClient::new(timeout, timeout, Service::Wled);
    match client.request(Method::Get, &url, None, cancel) {
        Ok(r) if r.status == 200 => Ok(parse_state(&r.body)),
        // Busy (503) or anything else: the controller is there.
        Ok(_) => Ok(State::default()),
        // An answer, if a garbled one: the controller is there as well.
        Err(e @ HttpError::Malformed { .. }) => {
            debug!("WLED check: {e}");
            Ok(State::default())
        }
        Err(e) => match WorkerError::from(e) {
            WorkerError::Failed(f) => Err(f),
            WorkerError::Stopped => Err(Failure::new(Problem::Internal, "the check was cancelled")),
        },
    }
}

/// The reachability check of a session: UDP gives no answer, so `GET /json/info` tells whether
/// the controller is there and whether it shows Tessera's frames (`live`, `lip`). It runs on a
/// short-lived thread of its own, so a controller that does not answer never delays a frame:
/// [`ProbeTiming::first`] after the session starts, then every [`ProbeTiming::interval`], or
/// with a backoff from [`ProbeTiming::retry_min`] to [`ProbeTiming::retry_max`] while it fails.
/// Not while the LEDs are off.
#[derive(Debug)]
struct Probe {
    timing: Option<ProbeTiming>,
    running: Option<JoinHandle<ProbeResult>>,
    /// Ends a running check early (set when the session ends).
    cancel: Arc<AtomicBool>,
    next: Option<Instant>,
    /// The wait after a failed check.
    retry: Duration,
    /// Consecutive answers that do not show Tessera's frames, and the problem they suggest.
    odd: (u8, Option<Problem>),
}

impl Probe {
    fn new(timing: Option<ProbeTiming>) -> Self {
        Self {
            timing,
            running: None,
            cancel: Arc::new(AtomicBool::new(false)),
            next: timing.map(|t| Instant::now() + t.first),
            retry: timing.map_or(Duration::ZERO, |t| t.retry_min),
            odd: (0, None),
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        // A running check ends at its next poll of the flag; its thread is left to finish.
        self.cancel.store(true, Ordering::Release);
    }
}

/// An open UDP "connection" to a WLED controller.
#[derive(Debug)]
pub(crate) struct Session {
    socket: UdpSocket,
    /// This PC's address towards the controller (compared with `lip`).
    local: Option<IpAddr>,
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
    /// Since when frames are sent with the active timeout (`None` while off or before the
    /// first frame).
    active_since: Option<Instant>,
    probe: Probe,
}

/// The WLED backend of one controller.
#[derive(Debug)]
pub(crate) struct Wled {
    host: String,
    port: u16,
    peer: String,
    /// The verdict of the last reachability check (`None`: the controller answered and shows
    /// Tessera's frames, or nothing was checked yet). Kept across sessions, so that a reconnect
    /// ("Retry now") does not look like a success before the next check; not shown while the
    /// LEDs are off (nothing is sent or checked then). Logged once until its kind changes.
    verdict: Option<Failure>,
}

impl Wled {
    pub(crate) fn new(host: String, port: u16) -> Self {
        let peer = net::peer(&host, port);
        Self { host, port, peer, verdict: None }
    }

    /// Whether the configuration leaves the LED count to the controller.
    fn led_count_unknown(ctx: &Ctx) -> bool {
        ctx.specs().first().is_some_and(|s| s.led_count.is_none())
    }

    /// Reads the LED count from `/json/info` and publishes it.
    fn query_led_count(&self, ctx: &Ctx) -> Result<(), WorkerError> {
        let url = Url::new(&self.host, ctx.timing.wled_http_port, "/json/info");
        let mut client = HttpClient::new(ctx.timing.wled_http, ctx.timing.wled_http, Service::Wled);
        let response = client.request(Method::Get, &url, None, ctx.stop_flag()).map_err(|e| {
            WorkerError::from(e).map_message(|m| {
                format!("cannot read the LED count from WLED: {m} (with led_count set, Tessera does not need to ask)")
            })
        })?;
        if response.status != 200 {
            return Err(WorkerError::failed(format!("{url} answered with HTTP status {}", response.status)));
        }
        let count = parse_info(&response.body).map_err(|e| format!("unexpected answer from {url}: {e}"))?;
        debug!("WLED {}: {count} LEDs", self.peer);
        ctx.set_discovered(Discovered::Wled(count));
        Ok(())
    }

    fn send_error(&self, e: &io::Error) -> WorkerError {
        match e.kind() {
            io::ErrorKind::ConnectionRefused => WorkerError::problem(
                Problem::Ignored,
                format!(
                    "WLED {} does not accept realtime UDP packets – check the port and that \"Receive UDP realtime\" \
                     is enabled in WLED's sync settings",
                    self.peer
                ),
            ),
            _ => WorkerError::problem(Problem::Unreachable, format!("cannot send to WLED {}: {e}", self.peer)),
        }
    }

    /// Sends `session.last` with the given realtime timeout.
    fn transmit(&self, session: &mut Session, timeout: u8) -> Result<(), WorkerError> {
        let Session { socket, packet, last, .. } = session;
        for_each_packet(last, timeout, packet, |p| socket.send(p).map(drop)).map_err(|e| self.send_error(&e))?;
        session.last_send = Some(Instant::now());
        Ok(())
    }

    /// Looks at the reachability check: takes a finished one into account and starts the next
    /// one when it is due.
    fn check(&mut self, session: &mut Session, ctx: &mut Ctx) {
        let Some(timing) = session.probe.timing else { return };
        if session.probe.running.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(handle) = session.probe.running.take()
        {
            let result = handle.join().unwrap_or_else(|_| {
                Err(Failure::new(Problem::Internal, "internal error: the reachability check stopped unexpectedly"))
            });
            // While the LEDs are off, nothing is sent: the check starts again when they are on.
            if !session.off {
                self.evaluate(session, ctx, result, timing);
            }
        }
        let due = session.probe.next.is_some_and(|at| Instant::now() >= at);
        if session.probe.running.is_none() && due && !session.off {
            session.probe.next = None;
            let (host, port, timeout) = (self.host.clone(), ctx.timing.wled_http_port, ctx.timing.wled_http);
            let cancel = session.probe.cancel.clone();
            match std::thread::Builder::new()
                .name("rgb-wled-check".into())
                .spawn(move || fetch_state(&host, port, timeout, &cancel))
            {
                Ok(handle) => session.probe.running = Some(handle),
                Err(e) => {
                    debug!("WLED {}: cannot start the reachability check: {e}", self.peer);
                    session.probe.next = Some(Instant::now() + timing.interval);
                }
            }
        }
    }

    /// Takes the result of a reachability check into account: the controller answers (and
    /// shows Tessera's frames), or Tessera keeps sending but reports why it may be lost.
    fn evaluate(&mut self, session: &mut Session, ctx: &mut Ctx, result: ProbeResult, timing: ProbeTiming) {
        let now = Instant::now();
        let warning = match result {
            Ok(state) => {
                ctx.set_answered(crate::now_ms());
                session.probe.retry = timing.retry_min;
                session.probe.next = Some(now + timing.interval);
                if let (Some(n), true) = (state.count, Self::led_count_unknown(ctx))
                    && !matches!(ctx.discovered(), Discovered::Wled(known) if known == n)
                {
                    debug!("WLED {}: now {n} LEDs", self.peer);
                    ctx.set_discovered(Discovered::Wled(n));
                }
                let streaming = session.active_since.is_some_and(|t| now.saturating_duration_since(t) >= timing.grace);
                let odd = match (streaming, state.live, state.source) {
                    (true, Some(false), _) => Some(Problem::Ignored),
                    (true, Some(true), Some(source)) if session.local.is_some_and(|l| l != source) => {
                        Some(Problem::InUse)
                    }
                    _ => None,
                };
                session.probe.odd = match (odd, session.probe.odd) {
                    (Some(p), (n, Some(q))) if p == q => (n.saturating_add(1), Some(p)),
                    (Some(p), _) => (1, Some(p)),
                    (None, _) => (0, None),
                };
                match session.probe.odd {
                    (n, Some(Problem::Ignored)) if n >= ODD_CHECKS => Some(Failure::new(
                        Problem::Ignored,
                        format!(
                            "WLED {} answers, but does not show Tessera's frames – check that \"Receive UDP realtime\" \
                             is enabled in WLED's sync settings (port {}), that realtime is not overridden in WLED, \
                             and that no firewall drops outgoing UDP",
                            self.peer, self.port
                        ),
                    )),
                    (n, Some(Problem::InUse)) if n >= ODD_CHECKS => Some(Failure::new(
                        Problem::InUse,
                        format!(
                            "WLED {} shows realtime data from {}, not from Tessera – another program or device sends \
                             to it",
                            self.peer,
                            state.source.map_or_else(String::new, |s| s.to_string())
                        ),
                    )),
                    _ => None,
                }
            }
            Err(f) => {
                session.probe.next = Some(now + session.probe.retry);
                session.probe.retry = (session.probe.retry * 2).min(timing.retry_max);
                session.probe.odd = (0, None);
                Some(match f.problem {
                    // A refusal, a name that does not resolve or Tessera's own failure: said as it is.
                    Problem::Refused | Problem::NameNotResolved | Problem::Internal | Problem::Config => Failure::new(
                        f.problem,
                        format!("Tessera sends its frames, but the check of WLED {} failed: {}", self.peer, f.message),
                    ),
                    _ => Failure::new(
                        Problem::Unreachable,
                        format!("Tessera sends its frames, but WLED {} does not answer: {}", self.peer, f.message),
                    ),
                })
            }
        };
        if warning.as_ref().map(|w| w.problem) != self.verdict.as_ref().map(|v| v.problem) {
            match &warning {
                Some(w) => warn!("WLED {}: {}", self.peer, w.message),
                None => info!("WLED {}: answers again", self.peer),
            }
        }
        self.verdict = warning;
        ctx.set_link(ConnectionState::Connected, self.verdict.clone());
    }
}

impl Backend for Wled {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        // A count learned before (on an earlier connection) is kept: a controller with a weak
        // link need not answer HTTP before every reconnect. The reachability check updates it.
        if Self::led_count_unknown(ctx) && !matches!(ctx.discovered(), Discovered::Wled(_)) {
            self.query_led_count(ctx)?;
        }
        let addr = net::resolve(&self.host, self.port)?.into_iter().next().ok_or_else(|| {
            WorkerError::problem(Problem::NameNotResolved, format!("'{}' did not resolve", self.host))
        })?;
        let local: SocketAddr =
            if addr.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (Ipv6Addr::UNSPECIFIED, 0).into() };
        let socket = UdpSocket::bind(local)
            .map_err(|e| WorkerError::problem(Problem::Internal, format!("cannot open a UDP socket: {e}")))?;
        socket
            .connect(addr)
            .map_err(|e| WorkerError::problem(Problem::Unreachable, format!("cannot reach WLED {}: {e}", self.peer)))?;
        socket
            .set_write_timeout(Some(ctx.timing.io))
            .map_err(|e| WorkerError::problem(Problem::Internal, format!("cannot set up the UDP socket: {e}")))?;
        Ok(Session {
            local: socket.local_addr().ok().map(|a| a.ip()),
            socket,
            packet: Vec::with_capacity(4 + 3 * DRGB_MAX_LEDS),
            last: Vec::new(),
            next: Vec::new(),
            last_send: None,
            keepalive: ctx.timing.wled_keepalive,
            off: false,
            off_repeats: 0,
            active_since: None,
            probe: Probe::new(ctx.timing.wled_probe),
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
        if off && !session.off && self.verdict.is_some() {
            // Nothing is sent or checked while off: "Tessera keeps sending" would not be true.
            ctx.set_link(ConnectionState::Connected, None);
        } else if !off && session.off && self.verdict.is_some() {
            // The last verdict holds until the next check.
            ctx.set_link(ConnectionState::Connected, self.verdict.clone());
        }
        if off {
            session.active_since = None;
        } else if session.off || session.active_since.is_none() {
            session.active_since = Some(Instant::now());
            // Back from "off": check soon, the controller may have gone meanwhile.
            if session.off
                && let Some(t) = session.probe.timing
                && session.probe.running.is_none()
            {
                session.probe.next = Some(Instant::now() + t.first);
            }
        }
        session.off = off;
        session.off_repeats = if off { OFF_REPEATS } else { 0 };
        self.transmit(session, if off { TIMEOUT_OFF } else { TIMEOUT_ACTIVE })
    }

    fn tick(&mut self, session: &mut Session, ctx: &mut Ctx, specs_changed: bool) -> Result<(), WorkerError> {
        if specs_changed && Self::led_count_unknown(ctx) && !matches!(ctx.discovered(), Discovered::Wled(_)) {
            self.query_led_count(ctx)?;
        }
        self.check(session, ctx);
        let keepalive_due = session.last_send.is_some_and(|last| {
            let interval = if session.off { OFF_REPEAT_INTERVAL } else { session.keepalive };
            Instant::now() >= last + interval
        });
        if keepalive_due {
            if !session.off {
                self.transmit(session, TIMEOUT_ACTIVE)?;
            } else if session.off_repeats > 0 {
                session.off_repeats -= 1;
                self.transmit(session, TIMEOUT_OFF)?;
            }
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        let keepalive = session.last_send.and_then(|last| {
            if session.off {
                // Black with "no timeout" needs no keepalive; only the redundant copies are left.
                (session.off_repeats > 0).then(|| last + OFF_REPEAT_INTERVAL)
            } else {
                Some(last + session.keepalive)
            }
        });
        let probe = if session.probe.running.is_some() {
            Some(Instant::now() + PROBE_POLL)
        } else if session.off {
            None
        } else {
            session.probe.next
        };
        match (keepalive, probe) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn carried_problem(&self) -> Option<Failure> {
        self.verdict.clone()
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        if session.last_send.is_none() {
            return; // never entered realtime mode
        }
        session.last.fill(BLACK);
        // Several copies: if the only one were lost, the strip would stay in realtime mode, and
        // after an "off" (no timeout) dark until WLED restarts.
        for copy in 0..=RELEASE_REPEATS {
            if copy > 0 {
                std::thread::sleep(RELEASE_REPEAT_INTERVAL);
            }
            if let Err(e) = self.transmit(&mut session, TIMEOUT_RELEASE) {
                debug!("WLED {}: final frame failed: {e}", self.peer);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let link = Link::connected();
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

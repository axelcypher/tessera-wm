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
//! **Zones.** Several devices with the same controller and a `zone` each split one strip: a zone
//! names a segment of the controller (its name or its number), and `GET /json/si` (state and
//! info in one answer) gives the LED count of the strip and where each segment starts and stops.
//! Every zone is a render target of its own, placed on its own; the worker puts their colours
//! together into one frame of the whole strip (LEDs outside every zone stay black). The
//! realtime packets address the strip's LEDs directly, so WLED's own settings of a segment
//! (reverse, mirror, grouping) do not apply to them. That holds with WLED's default settings;
//! "Use main segment only", an LED map with "Respect LED maps" and a 2D matrix break it. The last
//! one is in the answer (`info.leds.matrix`) and refused; the others are documented. The
//! reachability check then asks `/json/si` as well and follows changed segments. When every zone
//! is lost at runtime (segments renamed, another preset), the strip is handed back to WLED like
//! on shutdown, until a zone is found again.
//!
//! UDP gives no answer, so while connected a reachability check asks for `/json/info` (with
//! zones `/json/si`) now and then on a thread of its own (see `Probe`). A controller that
//! does not answer is reported as a problem of the network or the device (Tessera keeps
//! sending); one that answers but is not in realtime mode while Tessera sends does not take
//! the packets (a setting of WLED, or a firewall); one that shows the realtime data of
//! another address is driven by someone else.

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
/// Extra copies of the "off" and the "handed back" packet (UDP may lose one).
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
    checked_count(info.leds.count)
}

/// The LED count of a strip, if Tessera can drive it.
fn checked_count(count: u32) -> Result<u32, String> {
    match count {
        0 => Err("WLED reports 0 LEDs".into()),
        n if n > MAX_WLED_LEDS => Err(format!("WLED reports {n} LEDs, more than the supported {MAX_WLED_LEDS}")),
        n => Ok(n),
    }
}

/// A segment of a WLED controller, as `/json/state` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Segment {
    /// The segment's number (`id`).
    pub id: u32,
    /// Its name (`n`), if it has one.
    pub name: Option<String>,
    /// The first LED of the segment on the strip.
    pub start: u32,
    /// One past its last LED.
    pub stop: u32,
    /// A two-dimensional segment (of an LED matrix): its LEDs are no range of the strip.
    pub matrix: bool,
}

/// What a controller reported about its LEDs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Strip {
    /// The LED count of the whole strip.
    pub count: u32,
    /// The segments (`None`: not asked, as no device of the controller has a zone).
    pub segments: Option<Arc<[Segment]>>,
    /// WLED runs the LEDs as a two-dimensional matrix (`info.leds.matrix`): segments are areas,
    /// no ranges of the strip.
    pub matrix: bool,
}

/// One entry of `state.seg`.
#[derive(Deserialize)]
struct SegmentJson {
    #[serde(default)]
    id: Option<u32>,
    #[serde(default)]
    start: Option<u32>,
    #[serde(default)]
    stop: Option<u32>,
    #[serde(default)]
    n: Option<String>,
    #[serde(default, rename = "startY")]
    start_y: Option<u32>,
    #[serde(default, rename = "stopY")]
    stop_y: Option<u32>,
}

/// The segments of a `state.seg` list: those with LEDs, numbered by their position where the
/// answer has no `id`.
fn segments(list: Vec<SegmentJson>) -> Vec<Segment> {
    list.into_iter()
        .zip(0u32..)
        .filter_map(|(s, index)| {
            let (start, stop) = (s.start?, s.stop?);
            (stop > start).then(|| Segment {
                id: s.id.unwrap_or(index),
                name: s.n.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()),
                start,
                stop,
                matrix: s.stop_y.unwrap_or(0).saturating_sub(s.start_y.unwrap_or(0)) > 1,
            })
        })
        .collect()
}

/// Reads the LED count and the segments from a `/json/si` response (state and info).
pub(crate) fn parse_si(body: &[u8]) -> Result<Strip, String> {
    #[derive(Deserialize)]
    struct Si {
        info: Info,
        state: StateJson,
    }
    #[derive(Deserialize)]
    struct Info {
        leds: Leds,
    }
    #[derive(Deserialize)]
    struct Leds {
        count: u32,
        /// Present (`{"w": …, "h": …}`) only when WLED runs a 2D matrix.
        #[serde(default)]
        matrix: Option<serde::de::IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct StateJson {
        seg: Vec<SegmentJson>,
    }
    let si: Si = serde_json::from_slice(body).map_err(|e| format!("no LED count and segments in the answer ({e})"))?;
    Ok(Strip {
        count: checked_count(si.info.leds.count)?,
        segments: Some(segments(si.state.seg).into()),
        matrix: si.info.leds.matrix.is_some(),
    })
}

/// Whether two zone names are the same, ignoring case (also beyond ASCII) and surrounding spaces.
pub(crate) fn same_zone(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// The segment number a zone gives: `1`, or `Segment 1` as WLED shows a segment without a name.
fn segment_number(zone: &str) -> Option<u32> {
    let zone = zone.trim();
    let number = match zone.get(..8) {
        Some(prefix) if prefix.eq_ignore_ascii_case("segment ") => &zone[8..],
        _ => zone,
    };
    number.trim().parse().ok()
}

/// The segment a zone names: a segment called `zone` (case-insensitive), or else the segment
/// numbered `zone` (`1` or `Segment 1`, as WLED shows a segment without a name). Returns its LEDs
/// on the strip, `start..stop`.
pub(crate) fn zone_leds(zone: &str, strip: &Strip) -> Result<std::ops::Range<usize>, String> {
    let list = strip.segments.as_deref().unwrap_or_default();
    let wanted = zone.trim();
    if strip.matrix {
        return Err(format!(
            "WLED runs its LEDs as a two-dimensional matrix, so segment '{wanted}' is no range of the strip: \
             drive the controller without a zone instead"
        ));
    }
    let segment = list
        .iter()
        .find(|s| s.name.as_deref().is_some_and(|n| same_zone(n, wanted)))
        .or_else(|| segment_number(wanted).and_then(|id| list.iter().find(|s| s.id == id)))
        .ok_or_else(|| {
            let known: Vec<String> = list
                .iter()
                .map(|s| match &s.name {
                    Some(name) => format!("{} \"{name}\"", s.id),
                    None => s.id.to_string(),
                })
                .collect();
            let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
            format!("WLED has no segment '{wanted}' (segments: {known})")
        })?;
    if segment.matrix {
        return Err(format!(
            "segment '{wanted}' is two-dimensional (an LED matrix): zones are ranges of a strip; drive the \
             controller without a zone instead"
        ));
    }
    let (start, stop) = (segment.start as usize, (segment.stop.min(strip.count)) as usize);
    if start >= stop {
        return Err(format!(
            "segment '{wanted}' (LEDs {}–{}) lies beyond the strip of {} LEDs",
            segment.start,
            segment.stop.saturating_sub(1),
            strip.count
        ));
    }
    Ok(start..stop)
}

/// Derives the targets and statuses of the devices of a WLED controller: the whole strip, or
/// one zone (segment) per device.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let strip = match discovered {
        Discovered::Wled(strip) => Some(strip),
        _ => None,
    };
    if specs.iter().any(|s| s.zone.is_some()) {
        return derive_zones(specs, link, strip);
    }
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let leds = spec.led_count.or(strip.map(|s| s.count)).filter(|n| (1..=MAX_WLED_LEDS).contains(n));
    if let Some(n) = leds {
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: n as usize,
            geometry: Arc::new(AutoGeometry::Line),
            sink: Sink::Wled { start: 0, strip: n as usize },
        });
    }
    let mut status = status_of(spec, link);
    status.led_count = leds;
    out.statuses.push(Entry { key: StatusKey::Configured(spec.index), status });
    out
}

/// The status of a device of the controller before its LEDs are known.
fn status_of(spec: &DeviceSpec, link: &Link) -> DeviceStatus {
    DeviceStatus {
        name: spec.name.clone(),
        backend: RgbBackend::Wled,
        state: link.state,
        led_count: None,
        error: link.error.clone(),
        controller: None,
        problem: link.problem,
        activity: crate::Activity::default(),
    }
}

/// The devices of a controller split into zones: each drives the LEDs of one segment. A zone
/// whose segment is missing, or overlaps the zone of an earlier device, fails on its own.
fn derive_zones(specs: &[DeviceSpec], link: &Link, strip: Option<&Strip>) -> Derived {
    let mut out = Derived::default();
    let connected = link.state == ConnectionState::Connected;
    // The LEDs taken so far, with the device that took them.
    let mut taken: Vec<(std::ops::Range<usize>, &str)> = Vec::new();
    for spec in specs {
        let mut status = status_of(spec, link);
        let leds = match (spec.zone.as_deref(), strip.filter(|s| s.segments.is_some())) {
            (None, _) => Some(Err("give it a zone as well: the other devices of this WLED controller each drive one \
                                   segment"
                .to_owned())),
            (Some(_), None) => None,
            (Some(zone), Some(strip)) => Some(zone_leds(zone, strip).and_then(|range| {
                match taken.iter().find(|(other, _)| other.start < range.end && range.start < other.end) {
                    Some((_, other)) => Err(format!(
                        "segment '{}' (LEDs {}–{}) overlaps the zone of device '{other}'",
                        zone.trim(),
                        range.start,
                        range.end - 1
                    )),
                    None => Ok((range, strip.count as usize)),
                }
            })),
        };
        match leds {
            Some(Ok((range, count))) => {
                taken.push((range.clone(), &spec.name));
                out.targets.push(Target {
                    name: spec.name.clone(),
                    placement: spec.placement.clone(),
                    calibration: spec.calibration,
                    led_count: range.len(),
                    geometry: Arc::new(AutoGeometry::Line),
                    sink: Sink::Wled { start: range.start, strip: count },
                });
                status.led_count = u32::try_from(range.len()).ok();
            }
            Some(Err(e)) if connected => {
                status.state = ConnectionState::Failed;
                status.error = Some(e);
                status.problem = Some(Problem::Config);
            }
            _ => {}
        }
        out.statuses.push(Entry { key: StatusKey::Configured(spec.index), status });
    }
    out
}

/// What the reachability check learned from `/json/info` or `/json/si` (every field is
/// optional: an answer of any kind proves that the controller is there).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct State {
    /// `leds.count`.
    pub count: Option<u32>,
    /// `live`: the controller shows realtime data.
    pub live: Option<bool>,
    /// `lip`: the address the realtime data comes from.
    pub source: Option<IpAddr>,
    /// The segments (`/json/si` only).
    pub segments: Option<Vec<Segment>>,
    /// `leds.matrix` is there: WLED runs a 2D matrix.
    pub matrix: bool,
}

/// Reads what the reachability check needs from a `/json/info` response, or from a `/json/si`
/// response (the info under `info`, the segments under `state.seg`); anything missing or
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
        #[serde(default)]
        matrix: Option<serde::de::IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct StateJson {
        seg: Vec<SegmentJson>,
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else { return State::default() };
    let (info, segments) = match value {
        serde_json::Value::Object(mut root) if root.contains_key("info") => {
            let state = root.remove("state").and_then(|s| serde_json::from_value::<StateJson>(s).ok());
            (root.remove("info"), state.map(|s| segments(s.seg)))
        }
        other => (Some(other), None),
    };
    let Some(info) = info.and_then(|i| serde_json::from_value::<Info>(i).ok()) else {
        return State { segments, ..State::default() };
    };
    let (count, matrix) = info.leds.map_or((None, false), |l| (l.count, l.matrix.is_some()));
    State {
        count: count.filter(|n| (1..=MAX_WLED_LEDS).contains(n)),
        live: info.live,
        source: info.lip.and_then(|ip| ip.trim().parse().ok()),
        segments,
        matrix,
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

/// Asks the controller for `path` (`/json/info`, or `/json/si` when zones need the segments; on
/// the check's own thread).
fn fetch_state(host: &str, port: u16, path: &str, timeout: Duration, cancel: &AtomicBool) -> ProbeResult {
    let url = Url::new(host, port, path);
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

/// The reachability check of a session: UDP gives no answer, so `GET /json/info` (with
/// zones `/json/si`, which also brings the segments) tells whether the controller is there
/// and whether it shows Tessera's frames (`live`, `lip`). It runs on a short-lived thread
/// of its own, so a controller that does not answer never delays a frame:
/// [`ProbeTiming::first`] after the session starts, then every [`ProbeTiming::interval`],
/// or with a backoff from [`ProbeTiming::retry_min`] to [`ProbeTiming::retry_max`] while it
/// fails. Not while the LEDs are off.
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

/// What a WLED strip shows while the worker is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Tessera's frames, repeated as a keepalive with [`TIMEOUT_ACTIVE`].
    Active,
    /// "All off": black with [`TIMEOUT_OFF`], the strip stays dark without keepalives.
    Off,
    /// Handed back to WLED: black with [`TIMEOUT_RELEASE`], after the controller lost every
    /// zone (its segments renamed or removed in WLED, or a preset with other segments loaded).
    /// WLED shows its own effects again; the reachability check goes on and takes a zone back.
    Released,
}

impl Mode {
    /// The realtime timeout byte of the mode's packets.
    fn timeout(self) -> u8 {
        match self {
            Mode::Active => TIMEOUT_ACTIVE,
            Mode::Off => TIMEOUT_OFF,
            Mode::Released => TIMEOUT_RELEASE,
        }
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
    /// What the strip shows. Only [`Mode::Active`] is kept alive; "off" and "handed back" get
    /// the remaining redundant copies (`repeats`) and nothing after them.
    mode: Mode,
    repeats: u8,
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

    /// Whether the devices of the controller are zones (segments).
    fn zoned(ctx: &Ctx) -> bool {
        ctx.specs().iter().any(|s| s.zone.is_some())
    }

    /// Whether the controller's answers tell something the configuration does not: the LED
    /// count (when `led_count` is not set) or the segments (when there are zones).
    fn reads_strip(ctx: &Ctx) -> bool {
        Self::zoned(ctx) || ctx.specs().first().is_some_and(|s| s.led_count.is_none())
    }

    /// Whether the controller has to be asked before frames can be sent: what it reports is
    /// needed and not known yet.
    fn needs_query(ctx: &Ctx) -> bool {
        match ctx.discovered() {
            Discovered::Wled(strip) => Self::zoned(ctx) && strip.segments.is_none(),
            _ => Self::reads_strip(ctx),
        }
    }

    /// Reads the LED count (`/json/info`), with zones also the segments (`/json/si`), and
    /// publishes them.
    fn query_strip(&self, ctx: &Ctx) -> Result<(), WorkerError> {
        let zoned = Self::zoned(ctx);
        let url = Url::new(&self.host, ctx.timing.wled_http_port, if zoned { "/json/si" } else { "/json/info" });
        let mut client = HttpClient::new(ctx.timing.wled_http, ctx.timing.wled_http, Service::Wled);
        let response = client.request(Method::Get, &url, None, ctx.stop_flag()).map_err(|e| {
            WorkerError::from(e).map_message(|m| {
                if zoned {
                    format!("cannot read the segments from WLED: {m} (zones need WLED's JSON API)")
                } else {
                    format!(
                        "cannot read the LED count from WLED: {m} (with led_count set, Tessera does not need to ask)"
                    )
                }
            })
        })?;
        if response.status != 200 {
            return Err(WorkerError::failed(format!("{url} answered with HTTP status {}", response.status)));
        }
        let strip = if zoned {
            parse_si(&response.body)
        } else {
            parse_info(&response.body).map(|count| Strip { count, segments: None, matrix: false })
        }
        .map_err(|e| format!("unexpected answer from {url}: {e}"))?;
        debug!(
            "WLED {}: {} LEDs, {} segment(s)",
            self.peer,
            strip.count,
            strip.segments.as_ref().map_or_else(|| "no".to_owned(), |s| s.len().to_string())
        );
        ctx.set_discovered(Discovered::Wled(strip));
        Ok(())
    }

    /// Takes what a reachability check read into account: a changed LED count, and with zones
    /// changed segments (an answer without them keeps the known ones, one without a usable
    /// count the known count).
    fn learned(&self, ctx: &Ctx, count: Option<u32>, segments: Option<Vec<Segment>>, matrix: bool) {
        if !Self::reads_strip(ctx) {
            return;
        }
        let known = match ctx.discovered() {
            Discovered::Wled(strip) => Some(strip),
            _ => None,
        };
        let Some(count) = count.or_else(|| known.as_ref().map(|k| k.count)) else { return };
        let segments = if Self::zoned(ctx) {
            segments.map(Arc::from).or_else(|| known.as_ref().and_then(|k| k.segments.clone()))
        } else {
            None
        };
        let strip = Strip { count, segments, matrix: matrix && Self::zoned(ctx) };
        if known.as_ref() != Some(&strip) {
            debug!(
                "WLED {}: now {count} LEDs, {} segment(s)",
                self.peer,
                strip.segments.as_ref().map_or_else(|| "no".to_owned(), |s| s.len().to_string())
            );
            ctx.set_discovered(Discovered::Wled(strip));
        }
    }

    /// Shows `session.next` in `mode`, unless the strip shows it already.
    fn show(&mut self, session: &mut Session, ctx: &mut Ctx, mode: Mode) -> Result<(), WorkerError> {
        if session.next.is_empty() {
            return Ok(()); // no zone known and nothing sent before: the strip stays WLED's
        }
        // The timeout byte changes with the mode, so a mode change is always sent.
        if session.last_send.is_some() && session.next == session.last && session.mode == mode {
            return Ok(()); // unchanged; the keepalive refreshes it (or nothing does, while not active)
        }
        std::mem::swap(&mut session.next, &mut session.last);
        let (was_off, off) = (session.mode == Mode::Off, mode == Mode::Off);
        if off && !was_off && self.verdict.is_some() {
            // Nothing is sent or checked while off: "Tessera keeps sending" would not be true.
            ctx.set_link(ConnectionState::Connected, None);
        } else if !off && was_off && self.verdict.is_some() {
            // The last verdict holds until the next check.
            ctx.set_link(ConnectionState::Connected, self.verdict.clone());
        }
        if mode != Mode::Active {
            session.active_since = None;
        } else if session.mode != Mode::Active || session.active_since.is_none() {
            session.active_since = Some(Instant::now());
            // Back from "off": check soon, the controller may have gone meanwhile.
            if was_off
                && let Some(t) = session.probe.timing
                && session.probe.running.is_none()
            {
                session.probe.next = Some(Instant::now() + t.first);
            }
        }
        session.mode = mode;
        session.repeats = if mode == Mode::Active { 0 } else { OFF_REPEATS };
        self.transmit(session, mode.timeout())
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
            if session.mode != Mode::Off {
                self.evaluate(session, ctx, result, timing);
            }
        }
        let due = session.probe.next.is_some_and(|at| Instant::now() >= at);
        if session.probe.running.is_none() && due && session.mode != Mode::Off {
            session.probe.next = None;
            let (host, port, timeout) = (self.host.clone(), ctx.timing.wled_http_port, ctx.timing.wled_http);
            let path = if Self::zoned(ctx) { "/json/si" } else { "/json/info" };
            let cancel = session.probe.cancel.clone();
            match std::thread::Builder::new()
                .name("rgb-wled-check".into())
                .spawn(move || fetch_state(&host, port, path, timeout, &cancel))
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
                self.learned(ctx, state.count, state.segments, state.matrix);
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
                // A strip handed back gets no frames: only the check is said to fail.
                let sending = if session.mode == Mode::Released { "" } else { "Tessera sends its frames, but " };
                Some(match f.problem {
                    // A refusal, a name that does not resolve or Tessera's own failure: said as it is.
                    Problem::Refused | Problem::NameNotResolved | Problem::Internal | Problem::Config => Failure::new(
                        f.problem,
                        format!("{sending}the check of WLED {} failed: {}", self.peer, f.message),
                    ),
                    _ => Failure::new(
                        Problem::Unreachable,
                        format!("{sending}WLED {} does not answer: {}", self.peer, f.message),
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
        if Self::needs_query(ctx) {
            self.query_strip(ctx)?;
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
            mode: Mode::Active,
            repeats: 0,
            active_since: None,
            probe: Probe::new(ctx.timing.wled_probe),
        })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        // The strip's length: from the zones, or (none left) from the frame sent last.
        let strip = match targets.first().map(|t| &t.sink) {
            Some(&Sink::Wled { strip, .. }) => strip,
            _ => session.last.len(),
        };
        session.next.clear();
        session.next.resize(strip, BLACK);
        let mode = match frame {
            None => Mode::Off,
            Some(_) if targets.is_empty() => Mode::Released,
            Some(f) => {
                let total: usize = targets.iter().map(|t| t.led_count).sum();
                if f.topo_gen != generation || f.colors.len() != total {
                    return Ok(()); // rendered for an outdated LED count
                }
                // The zones' colours (in target order) at their places on the strip.
                let mut at = 0;
                for target in targets.iter() {
                    let part = f.colors.get(at..at + target.led_count).unwrap_or_default();
                    at += target.led_count;
                    if let Sink::Wled { start, .. } = target.sink
                        && let Some(leds) = session.next.get_mut(start..start + part.len())
                    {
                        leds.copy_from_slice(part);
                    }
                }
                Mode::Active
            }
        };
        self.show(session, ctx, mode)
    }

    fn tick(&mut self, session: &mut Session, ctx: &mut Ctx, specs_changed: bool) -> Result<(), WorkerError> {
        if specs_changed && Self::needs_query(ctx) {
            self.query_strip(ctx)?;
        }
        self.check(session, ctx);
        // Every zone lost (the segments renamed or removed in WLED): no frame comes any more, so
        // the strip goes back to WLED instead of repeating the last one, also when "all off"
        // ends without a frame. A zone that returns brings the frames back.
        let leave = match session.mode {
            Mode::Active => true,
            Mode::Off => !ctx.off_requested(),
            Mode::Released => false,
        };
        if leave && session.last_send.is_some() && ctx.targets().0.is_empty() {
            info!("WLED {}: no zone of the strip is left, it goes back to WLED's own effects", self.peer);
            session.next.clear();
            session.next.resize(session.last.len(), BLACK);
            self.show(session, ctx, Mode::Released)?;
        }
        let keepalive_due = session.last_send.is_some_and(|last| {
            let interval = if session.mode == Mode::Active { session.keepalive } else { OFF_REPEAT_INTERVAL };
            Instant::now() >= last + interval
        });
        if keepalive_due {
            if session.mode == Mode::Active {
                self.transmit(session, TIMEOUT_ACTIVE)?;
            } else if session.repeats > 0 {
                session.repeats -= 1;
                self.transmit(session, session.mode.timeout())?;
            }
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        let keepalive = session.last_send.and_then(|last| match session.mode {
            Mode::Active => Some(last + session.keepalive),
            // Black with "no timeout" or handed back needs no keepalive; only the redundant
            // copies are left.
            Mode::Off | Mode::Released => (session.repeats > 0).then(|| last + OFF_REPEAT_INTERVAL),
        });
        let probe = if session.probe.running.is_some() {
            Some(Instant::now() + PROBE_POLL)
        } else if session.mode == Mode::Off {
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
        if session.last_send.is_none() || session.mode == Mode::Released {
            return; // never entered realtime mode, or handed back already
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
        let sixty = Discovered::Wled(Strip { count: 60, segments: None, matrix: false });
        let d = derive(std::slice::from_ref(&spec), &link, &sixty);
        assert_eq!(d.targets[0].led_count, 30);
        assert_eq!(d.targets[0].sink, Sink::Wled { start: 0, strip: 30 });
        assert_eq!(d.statuses[0].key, StatusKey::Configured(3));
        spec.led_count = None;
        let d = derive(std::slice::from_ref(&spec), &link, &sixty);
        assert_eq!(d.statuses[0].status.led_count, Some(60));
        assert_eq!(d.targets[0].sink, Sink::Wled { start: 0, strip: 60 });
        let d = derive(std::slice::from_ref(&spec), &link, &Discovered::Nothing);
        assert!(d.targets.is_empty());
        assert_eq!(d.statuses[0].status.led_count, None);
    }

    /// The answer of a controller with two named segments, as WLED 0.15 and 16 give it.
    const TWO_ZONES: &[u8] = br#"{"state":{"on":true,"bri":60,"mainseg":0,"seg":[
        {"id":0,"start":0,"stop":82,"len":82,"grp":1,"spc":0,"of":0,"n":"Zone 1","rev":false},
        {"id":1,"start":82,"stop":164,"len":82,"grp":1,"spc":0,"of":0,"n":"Zone 2","rev":false}]},
        "info":{"ver":"16.0.1","leds":{"count":164,"seglc":[1,1]},"live":true,"lip":"10.0.0.9","name":"WLED"}}"#;

    fn segment(id: u32, name: Option<&str>, start: u32, stop: u32) -> Segment {
        Segment { id, name: name.map(str::to_owned), start, stop, matrix: false }
    }

    #[test]
    fn segments_are_read_from_json_si() {
        let strip = parse_si(TWO_ZONES).unwrap();
        assert_eq!(strip.count, 164);
        assert_eq!(
            strip.segments.as_deref().unwrap(),
            [segment(0, Some("Zone 1"), 0, 82), segment(1, Some("Zone 2"), 82, 164)]
        );
        // Unnamed segments, segments without LEDs, a missing id (numbered by position) and a
        // two-dimensional segment.
        let body = br#"{"info":{"leds":{"count":20}},"state":{"seg":[
            {"id":0,"start":0,"stop":10,"n":" "},{"start":10,"stop":20},{"id":4,"start":5,"stop":5},
            {"id":5,"start":0,"stop":4,"startY":0,"stopY":4},{"id":6,"start":0,"stop":4,"startY":0,"stopY":1}]}}"#;
        let strip = parse_si(body).unwrap();
        let mut matrix = segment(5, None, 0, 4);
        matrix.matrix = true;
        assert_eq!(
            strip.segments.as_deref().unwrap(),
            [segment(0, None, 0, 10), segment(1, None, 10, 20), matrix, segment(6, None, 0, 4)]
        );
        assert!(parse_si(br#"{"info":{"leds":{"count":0}},"state":{"seg":[]}}"#).unwrap_err().contains("0 LEDs"));
        assert!(parse_si(br#"{"leds":{"count":5}}"#).unwrap_err().contains("segments"));
        // The reachability check reads both answers.
        let state = parse_state(TWO_ZONES);
        assert_eq!((state.count, state.live), (Some(164), Some(true)));
        assert_eq!(state.source, Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9))));
        assert_eq!(state.segments.map(|s| s.len()), Some(2));
        assert!(!state.matrix);
        let state = parse_state(br#"{"leds":{"count":7},"live":false}"#);
        assert_eq!((state.count, state.live, state.segments), (Some(7), Some(false), None));
        // WLED in 2D mode names the matrix under `leds`.
        let grid = br#"{"info":{"leds":{"count":64,"matrix":{"w":8,"h":8}}},"state":{"seg":[]}}"#;
        assert!(parse_si(grid).unwrap().matrix);
        assert!(parse_state(grid).matrix);
        assert!(!parse_si(TWO_ZONES).unwrap().matrix);
        assert_eq!(parse_state(b"<html>"), State::default());
    }

    #[test]
    fn zones_name_segments_by_name_or_number() {
        let strip = parse_si(TWO_ZONES).unwrap();
        assert_eq!(zone_leds("Zone 2", &strip), Ok(82..164));
        assert_eq!(zone_leds(" zone 1 ", &strip), Ok(0..82));
        assert_eq!(zone_leds("1", &strip), Ok(82..164));
        let e = zone_leds("Zone 3", &strip).unwrap_err();
        assert_eq!(e, r#"WLED has no segment 'Zone 3' (segments: 0 "Zone 1", 1 "Zone 2")"#);
        // A name wins over a number.
        let strip_of =
            |count: u32, segments: Vec<Segment>| Strip { count, segments: Some(segments.into()), matrix: false };
        let odd =
            strip_of(10, vec![segment(0, Some("1"), 0, 4), segment(1, None, 4, 10), segment(2, Some("Zone Ü"), 0, 2)]);
        assert_eq!(zone_leds("1", &odd), Ok(0..4));
        assert_eq!(zone_leds("0", &odd), Ok(0..4));
        // WLED shows a segment without a name as "Segment <number>"; names beyond ASCII ignore
        // case as well.
        assert_eq!(zone_leds("Segment 1", &odd), Ok(4..10));
        assert_eq!(zone_leds("segment  1", &odd), Ok(4..10));
        assert_eq!(zone_leds("zone ü", &odd), Ok(0..2));
        assert!(zone_leds("Segment", &odd).unwrap_err().contains("no segment 'Segment'"));
        // A segment beyond the strip is cut at its end, or refused when nothing is left.
        let short = strip_of(6, vec![segment(0, None, 4, 10), segment(1, None, 8, 10)]);
        assert_eq!(zone_leds("0", &short), Ok(4..6));
        assert!(zone_leds("1", &short).unwrap_err().contains("(LEDs 8–9) lies beyond the strip of 6 LEDs"));
        let mut matrix = segment(0, Some("Panel"), 0, 64);
        matrix.matrix = true;
        let panel = strip_of(64, vec![matrix]);
        assert!(zone_leds("Panel", &panel).unwrap_err().contains("two-dimensional"));
        // WLED in 2D mode: a segment of one row is no range of the strip either.
        let mut grid = strip_of(64, vec![segment(0, Some("Row"), 0, 8)]);
        grid.matrix = true;
        assert!(zone_leds("Row", &grid).unwrap_err().contains("two-dimensional matrix"));
        let none = strip_of(6, Vec::new());
        assert!(zone_leds("0", &none).unwrap_err().contains("(segments: none)"));
    }

    fn zone_spec(index: usize, name: &str, zone: Option<&str>) -> DeviceSpec {
        DeviceSpec {
            index,
            name: name.into(),
            placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), Default::default(), false),
            calibration: Calibration::NEUTRAL,
            matcher: String::new(),
            zone: zone.map(str::to_owned),
            led_count: Some(5),
            razer: None,
            token: None,
            hid_match: None,
            layout_file: None,
        }
    }

    #[test]
    fn zones_become_targets_of_their_segments() {
        let specs = [
            zone_spec(0, "Top", Some("Zone 2")),
            zone_spec(1, "Bottom", Some("0")),
            zone_spec(2, "Again", Some("Zone 1")),
            zone_spec(3, "Gone", Some("Zone 9")),
        ];
        let link = Link::connected();
        let strip = Discovered::Wled(parse_si(TWO_ZONES).unwrap());
        let d = derive(&specs, &link, &strip);
        let targets: Vec<(&str, usize, Sink)> =
            d.targets.iter().map(|t| (t.name.as_str(), t.led_count, t.sink)).collect();
        assert_eq!(
            targets,
            [("Top", 82, Sink::Wled { start: 82, strip: 164 }), ("Bottom", 82, Sink::Wled { start: 0, strip: 164 })]
        );
        let statuses: Vec<_> = d.statuses.iter().map(|e| (e.key, e.status.state, e.status.led_count)).collect();
        assert_eq!(
            statuses,
            [
                (StatusKey::Configured(0), ConnectionState::Connected, Some(82)),
                (StatusKey::Configured(1), ConnectionState::Connected, Some(82)),
                (StatusKey::Configured(2), ConnectionState::Failed, None),
                (StatusKey::Configured(3), ConnectionState::Failed, None),
            ]
        );
        let error = |i: usize| d.statuses[i].status.error.clone().unwrap_or_default();
        assert_eq!(error(2), "segment 'Zone 1' (LEDs 0–81) overlaps the zone of device 'Bottom'");
        assert!(error(3).contains("no segment 'Zone 9'"));
        assert_eq!(d.statuses[3].status.problem, Some(Problem::Config));
        // Before the segments are known: no targets and no errors.
        let d = derive(&specs, &link, &Discovered::Wled(Strip { count: 164, segments: None, matrix: false }));
        assert!(d.targets.is_empty());
        assert!(d.statuses.iter().all(|e| e.status.state == ConnectionState::Connected && e.status.error.is_none()));
        // A device without a zone among zones (the plan does not let it in; defensive).
        let mixed = [zone_spec(0, "Top", Some("Zone 2")), zone_spec(1, "Whole", None)];
        let d = derive(&mixed, &link, &strip);
        assert_eq!(d.targets.len(), 1);
        assert!(d.statuses[1].status.error.as_deref().unwrap_or_default().contains("give it a zone as well"));
    }
}

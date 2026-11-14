//! Razer Chroma SDK REST API.
//!
//! 1. `POST http://localhost:54235/razer/chromasdk` with the application info creates a
//!    session (if that path answers 404, `/razer/chromasdkapp` is tried; see
//!    [`SESSION_PATHS`]). The reply holds `sessionid` and `uri`, which points at another port
//!    on localhost and is used exactly as returned (only loopback URIs are accepted).
//! 2. `PUT {uri}/{device}` with `{"effect":"CHROMA_CUSTOM…","param":…}` sets the colours of one
//!    device category; colours are `0x00BBGGRR` integers. Reply: `{"result":0}` (any other
//!    value is a Windows-style error code).
//! 3. `PUT {uri}/heartbeat` every 5 s keeps the session alive (Synapse ends sessions after about
//!    15 s without requests).
//! 4. `DELETE {uri}` ends the session and hands the devices back to Synapse.
//!
//! | device       | effect           | `param`                   |
//! |--------------|------------------|---------------------------|
//! | `keyboard`   | `CHROMA_CUSTOM`  | 6 rows × 22 columns       |
//! | `mouse`      | `CHROMA_CUSTOM2` | 9 rows × 7 columns        |
//! | `mousepad`   | `CHROMA_CUSTOM`  | 15 LEDs                   |
//! | `headset`    | `CHROMA_CUSTOM`  | 5 LEDs                    |
//! | `keypad`     | `CHROMA_CUSTOM`  | 4 rows × 5 columns        |
//! | `chromalink` | `CHROMA_CUSTOM`  | 5 LEDs                    |
//!
//! Each device's canvas rectangle is mapped onto its grid (`layout = "auto"`) or line.
//!
//! Razer's samples wait a moment after creating a session before effects show; to be robust
//! against effects sent too early being ignored, the colours are sent again once per second
//! during the first three seconds of a session even if they did not change.
//!
//! **Uncertainties** (this backend is tested against a mock only): the session path (see
//! above), the exact heartbeat timeout of Synapse (documented as 15 s; 5 s is used) and the
//! result codes, which follow Razer's documentation of Windows error codes. Shutdown deletes the
//! session, which hands the devices back to Synapse's own lighting rather than leaving them
//! dark; while Tessera runs, `all_off` shows black.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tessera_config::fx::{RazerDevice, RgbBackend};
use tracing::debug;

use crate::color::{BLACK, Rgb, to_bgr};
use crate::http::{HttpClient, Method, Response, Url};
use crate::mapping::AutoGeometry;
use crate::net::Service;
use crate::spec::{DeviceSpec, RAZER_DEVICES};
use crate::worker::{Backend, Ctx, Derived, Discovered, Entry, Frame, Link, Sink, StatusKey, Target, WorkerError};
use crate::{ConnectionState, DeviceStatus};

/// The local Chroma SDK REST service.
pub(crate) const DEFAULT_SDK: &str = "http://localhost:54235";
/// Paths that create a session, tried in this order until one does not answer 404:
/// `/razer/chromasdk` is the path of Razer's REST documentation and samples,
/// `/razer/chromasdkapp` a variant this client also accepts.
pub(crate) const SESSION_PATHS: [&str; 2] = ["/razer/chromasdk", "/razer/chromasdkapp"];
/// Unchanged colours are re-sent this many times after a session starts.
const WARMUP_REFRESHES: u32 = 3;
pub(crate) const WARMUP_INTERVAL: Duration = Duration::from_secs(1);

/// The LED arrangement of a device category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A `rows × cols` grid, sent as a 2D array, LEDs numbered row by row.
    Grid { rows: usize, cols: usize },
    /// A 1D array.
    Line(usize),
}

impl Shape {
    pub(crate) fn leds(self) -> usize {
        match self {
            Self::Grid { rows, cols } => rows * cols,
            Self::Line(n) => n,
        }
    }

    fn geometry(self) -> AutoGeometry {
        match self {
            Self::Grid { rows, cols } => AutoGeometry::grid(rows, cols),
            Self::Line(_) => AutoGeometry::Line,
        }
    }
}

/// The REST path segment of a device category.
pub(crate) fn category(device: RazerDevice) -> &'static str {
    match device {
        RazerDevice::Keyboard => "keyboard",
        RazerDevice::Mouse => "mouse",
        RazerDevice::Mousepad => "mousepad",
        RazerDevice::Headset => "headset",
        RazerDevice::Keypad => "keypad",
        RazerDevice::Chromalink => "chromalink",
    }
}

/// The custom effect and LED shape of a device category.
pub(crate) fn effect(device: RazerDevice) -> (&'static str, Shape) {
    match device {
        RazerDevice::Keyboard => ("CHROMA_CUSTOM", Shape::Grid { rows: 6, cols: 22 }),
        RazerDevice::Mouse => ("CHROMA_CUSTOM2", Shape::Grid { rows: 9, cols: 7 }),
        RazerDevice::Mousepad => ("CHROMA_CUSTOM", Shape::Line(15)),
        RazerDevice::Headset => ("CHROMA_CUSTOM", Shape::Line(5)),
        RazerDevice::Keypad => ("CHROMA_CUSTOM", Shape::Grid { rows: 4, cols: 5 }),
        RazerDevice::Chromalink => ("CHROMA_CUSTOM", Shape::Line(5)),
    }
}

/// The JSON body that sets `colors` on `device` (missing colours are black).
pub(crate) fn payload(out: &mut String, device: RazerDevice, colors: &[Rgb]) {
    let (effect, shape) = effect(device);
    let color = |i: usize| to_bgr(colors.get(i).copied().unwrap_or(BLACK));
    out.clear();
    // Writing to a String cannot fail.
    let _ = write!(out, "{{\"effect\":\"{effect}\",\"param\":[");
    match shape {
        Shape::Line(n) => {
            for i in 0..n {
                let sep = if i == 0 { "" } else { "," };
                let _ = write!(out, "{sep}{}", color(i));
            }
        }
        Shape::Grid { rows, cols } => {
            for row in 0..rows {
                out.push_str(if row == 0 { "[" } else { ",[" });
                for col in 0..cols {
                    let sep = if col == 0 { "" } else { "," };
                    let _ = write!(out, "{sep}{}", color(row * cols + col));
                }
                out.push(']');
            }
        }
    }
    out.push_str("]}");
}

/// The application info that creates a session.
pub(crate) fn app_info(devices: &[RazerDevice]) -> Vec<u8> {
    let info = serde_json::json!({
        "title": "Tessera",
        "description": "Tessera window manager: lighting synchronized with the wallpaper and effects",
        "author": { "name": "Tessera", "contact": "https://github.com/axelcypher/windowmanager" },
        "device_supported": devices.iter().map(|d| category(*d)).collect::<Vec<_>>(),
        "category": "application",
    });
    serde_json::to_vec(&info).unwrap_or_default()
}

/// Describes a Chroma SDK result code (the SDK uses Windows error codes).
pub(crate) fn chroma_error(code: i64) -> String {
    let meaning = match code {
        5 => "access denied",
        50 => "not supported",
        87 => "invalid parameter",
        259 => "no more items",
        1062 => "the Chroma service is not active",
        1152 => "another application has exclusive access",
        1167 => "device not connected",
        1168 => "not found",
        1235 => "request aborted",
        1247 => "already initialized",
        4309 => "resource disabled",
        4319 => "device not available",
        5023 => "invalid state",
        -2_147_467_259 => "general failure",
        _ => "unknown error",
    };
    format!("Chroma SDK error {code} ({meaning})")
}

/// Checks the reply to an effect request; `None` means success.
fn check(response: &Response) -> Option<String> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        result: i64,
    }
    if response.status != 200 {
        return Some(format!("the Chroma SDK answered with HTTP status {}", response.status));
    }
    match serde_json::from_slice::<Reply>(&response.body) {
        Ok(Reply { result: 0 }) => None,
        Ok(Reply { result }) => Some(chroma_error(result)),
        Err(_) => Some("unexpected answer from the Chroma SDK".into()),
    }
}

/// Derives targets and statuses of the Razer devices.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let errors: &[(RazerDevice, String)] = match discovered {
        Discovered::Razer(errors) => errors,
        _ => &[],
    };
    let mut out = Derived::default();
    for spec in specs {
        let Some(device) = spec.razer else { continue };
        let (_, shape) = effect(device);
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: shape.leds(),
            geometry: Arc::new(shape.geometry()),
            sink: Sink::Razer(device),
        });
        let mut status = DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::Razer,
            state: link.state,
            led_count: u32::try_from(shape.leds()).ok(),
            error: link.error.clone(),
            controller: None,
            problem: link.problem,
            activity: crate::Activity::default(),
        };
        if link.state == ConnectionState::Connected
            && let Some((_, e)) = errors.iter().find(|(d, _)| *d == device)
        {
            status.state = ConnectionState::Failed;
            status.error = Some(e.clone());
            status.problem = Some(crate::Problem::Protocol);
        }
        out.statuses.push(Entry { key: StatusKey::Configured(spec.index), status });
    }
    out
}

#[derive(Debug)]
struct DeviceState {
    device: RazerDevice,
    url: Url,
    last: Vec<Rgb>,
    sent: bool,
}

/// An open Chroma SDK session.
#[derive(Debug)]
pub(crate) struct Session {
    client: HttpClient,
    uri: Url,
    heartbeat_url: Url,
    devices: Vec<DeviceState>,
    errors: Vec<(RazerDevice, String)>,
    body: String,
    next_heartbeat: Instant,
    warmup_left: u32,
    next_warmup: Instant,
}

impl Session {
    /// Sends `colors` to `device` unless they are what it shows already (or `force`).
    fn put(&mut self, ctx: &Ctx, device: RazerDevice, colors: &[Rgb], force: bool) -> Result<(), WorkerError> {
        let index = match self.devices.iter().position(|d| d.device == device) {
            Some(i) => i,
            None => {
                let url = self.uri.join(category(device));
                self.devices.push(DeviceState { device, url, last: Vec::new(), sent: false });
                self.devices.len() - 1
            }
        };
        let state = &mut self.devices[index];
        if !force && state.sent && state.last == colors {
            return Ok(());
        }
        payload(&mut self.body, device, colors);
        let response = self.client.request(Method::Put, &state.url, Some(self.body.as_bytes()), ctx.stop_flag())?;
        state.last.clear();
        state.last.extend_from_slice(colors);
        state.sent = true;
        let error = check(&response);
        let previous = self.errors.iter().position(|(d, _)| *d == device);
        let changed = match (previous, error) {
            (None, None) => false,
            (Some(i), None) => {
                self.errors.remove(i);
                true
            }
            (None, Some(e)) => {
                self.errors.push((device, e));
                true
            }
            (Some(i), Some(e)) if self.errors[i].1 != e => {
                self.errors[i].1 = e;
                true
            }
            (Some(_), Some(_)) => false,
        };
        if changed {
            ctx.set_discovered(Discovered::Razer(self.errors.clone()));
        }
        Ok(())
    }

    /// Ends the session (best effort). This runs while the worker stops, so it must not be cut
    /// short by the stop request: the connection and I/O timeouts bound it, and the manager's
    /// shutdown wait bounds the worker as a whole.
    fn delete(&mut self) {
        let proceed = AtomicBool::new(false);
        match self.client.request(Method::Delete, &self.uri, None, &proceed) {
            Ok(r) if r.status == 200 => debug!("Razer Chroma SDK session {} ended", self.uri),
            Ok(r) => debug!("Razer Chroma SDK: ending the session answered HTTP status {}", r.status),
            Err(e) => debug!("Razer Chroma SDK: could not end the session: {e}"),
        }
    }
}

/// The Razer backend (one session for all Razer devices).
#[derive(Debug, Default)]
pub(crate) struct Razer;

impl Razer {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl Backend for Razer {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        #[derive(Deserialize)]
        struct Reply {
            sessionid: Option<serde_json::Value>,
            uri: Option<String>,
            result: Option<i64>,
        }
        let sdk = Url::parse(&ctx.timing.razer_sdk)?;
        let mut client = HttpClient::new(ctx.timing.connect, ctx.timing.io, Service::Razer);
        let specs = ctx.specs();
        let devices: Vec<RazerDevice> =
            RAZER_DEVICES.into_iter().filter(|d| specs.iter().any(|s| s.razer == Some(*d))).collect();
        let info = app_info(&devices);
        let mut attempt = None;
        for path in SESSION_PATHS {
            let url = sdk.with_path(path);
            let response = client.request(Method::Post, &url, Some(&info), ctx.stop_flag())?;
            let not_found = response.status == 404;
            attempt = Some((url, response));
            if !not_found {
                break;
            }
        }
        let Some((base, response)) = attempt else {
            return Err(WorkerError::failed("no Chroma SDK session endpoint is configured"));
        };
        if response.status != 200 {
            return Err(WorkerError::failed(format!(
                "the Chroma SDK at {base} answered with HTTP status {}",
                response.status
            )));
        }
        let reply: Reply = serde_json::from_slice(&response.body)
            .map_err(|e| format!("unexpected answer from the Chroma SDK at {base}: {e}"))?;
        let Some(uri) = reply.uri else {
            return Err(WorkerError::failed(match reply.result {
                Some(code) if code != 0 => format!("the Chroma SDK refused the session: {}", chroma_error(code)),
                _ => "the Chroma SDK did not return a session uri".into(),
            }));
        };
        let uri = Url::parse(&uri).map_err(|e| format!("the Chroma SDK returned an unusable session uri: {e}"))?;
        if !uri.is_loopback() {
            return Err(WorkerError::failed(format!(
                "the Chroma SDK returned a session uri on another machine ({uri}); refusing to use it"
            )));
        }
        debug!("Razer Chroma SDK session {} at {uri}", reply.sessionid.unwrap_or_default());
        ctx.set_discovered(Discovered::Razer(Vec::new()));
        let now = Instant::now();
        Ok(Session {
            client,
            heartbeat_url: uri.join("heartbeat"),
            uri,
            devices: Vec::new(),
            errors: Vec::new(),
            body: String::new(),
            next_heartbeat: now + ctx.timing.razer_heartbeat,
            warmup_left: WARMUP_REFRESHES,
            next_warmup: now + WARMUP_INTERVAL,
        })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        if let Some(f) = frame {
            let total: usize = targets.iter().map(|t| t.led_count).sum();
            if f.topo_gen != generation || f.colors.len() != total {
                return Ok(());
            }
        }
        let mut start = 0;
        for target in targets.iter() {
            let range = start..start + target.led_count;
            start = range.end;
            let Sink::Razer(device) = target.sink else { continue };
            match frame {
                Some(f) => {
                    if let Some(colors) = f.colors.get(range) {
                        session.put(ctx, device, colors, false)?;
                    }
                }
                None => session.put(ctx, device, &vec![BLACK; target.led_count], false)?,
            }
        }
        Ok(())
    }

    fn tick(&mut self, session: &mut Session, ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        let now = Instant::now();
        if now >= session.next_heartbeat {
            let response = session.client.request(Method::Put, &session.heartbeat_url, None, ctx.stop_flag())?;
            if response.status != 200 {
                return Err(WorkerError::failed(format!(
                    "the Chroma SDK session ended (heartbeat answered HTTP status {})",
                    response.status
                )));
            }
            session.next_heartbeat = now + ctx.timing.razer_heartbeat;
        }
        if session.warmup_left > 0 && now >= session.next_warmup {
            session.warmup_left -= 1;
            session.next_warmup = now + WARMUP_INTERVAL;
            for i in 0..session.devices.len() {
                if session.devices[i].sent {
                    let (device, colors) = (session.devices[i].device, session.devices[i].last.clone());
                    session.put(ctx, device, &colors, true)?;
                }
            }
        }
        Ok(())
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        let warmup = (session.warmup_left > 0).then_some(session.next_warmup);
        Some(warmup.map_or(session.next_heartbeat, |w| w.min(session.next_heartbeat)))
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        session.delete();
    }

    fn abort(&mut self, mut session: Session, _ctx: &mut Ctx) {
        session.delete();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_shapes() {
        let mut out = String::new();
        payload(&mut out, RazerDevice::Headset, &[[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        assert_eq!(out, r#"{"effect":"CHROMA_CUSTOM","param":[255,65280,16711680,0,0]}"#);
        let mut check_grid = |device, effect_name: &str, rows: usize, cols: usize| {
            let colors: Vec<Rgb> = (0..rows * cols).map(|i| [i as u8, 0, 1]).collect();
            payload(&mut out, device, &colors);
            let v: serde_json::Value = serde_json::from_str(&out).unwrap();
            assert_eq!(v["effect"], effect_name);
            let param = v["param"].as_array().unwrap();
            assert_eq!(param.len(), rows);
            assert!(param.iter().all(|row| row.as_array().unwrap().len() == cols));
            // Row-major, BGR.
            assert_eq!(param[1][0], u64::from(to_bgr([cols as u8, 0, 1])));
        };
        check_grid(RazerDevice::Keyboard, "CHROMA_CUSTOM", 6, 22);
        check_grid(RazerDevice::Mouse, "CHROMA_CUSTOM2", 9, 7);
        check_grid(RazerDevice::Keypad, "CHROMA_CUSTOM", 4, 5);
        for (device, n) in [(RazerDevice::Mousepad, 15), (RazerDevice::Chromalink, 5)] {
            payload(&mut out, device, &[]);
            let v: serde_json::Value = serde_json::from_str(&out).unwrap();
            assert_eq!(v["param"].as_array().unwrap().len(), n);
            assert_eq!(effect(device).1.leds(), n);
        }
    }

    #[test]
    fn app_info_shape() {
        let v: serde_json::Value =
            serde_json::from_slice(&app_info(&[RazerDevice::Keyboard, RazerDevice::Chromalink])).unwrap();
        assert_eq!(v["title"], "Tessera");
        assert_eq!(v["category"], "application");
        assert_eq!(v["author"]["name"], "Tessera");
        assert!(v["author"]["contact"].is_string());
        assert!(v["description"].is_string());
        assert_eq!(v["device_supported"], serde_json::json!(["keyboard", "chromalink"]));
    }

    #[test]
    fn result_codes() {
        let ok = |body: &str| Response { status: 200, body: body.as_bytes().to_vec() };
        assert_eq!(check(&ok(r#"{"result":0}"#)), None);
        assert_eq!(check(&ok("{}")), None);
        assert_eq!(check(&ok(r#"{"result":1167}"#)).unwrap(), "Chroma SDK error 1167 (device not connected)");
        assert!(check(&ok("nope")).is_some());
        assert!(check(&Response { status: 500, body: Vec::new() }).unwrap().contains("500"));
        assert!(chroma_error(-2_147_467_259).contains("general failure"));
    }
}

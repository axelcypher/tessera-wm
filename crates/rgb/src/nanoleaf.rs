//! Nanoleaf panels via the local Nanoleaf OpenAPI and its UDP streaming mode ("external
//! control", version 2).
//!
//! 1. `GET http://host:16021/api/v1/{token}/panelLayout/layout` lists the panels with their
//!    ids and centre positions (`positionData`). Modules without LEDs (Rhythm module, Shapes
//!    and Lines controllers and connectors, shape types 1, 12, 16, 19 and 20) are skipped.
//!    Every remaining panel is one LED; with `layout = "auto"` it sits at its position in the
//!    arrangement (fitted into the device rectangle, y pointing up as in the Nanoleaf app).
//! 2. `GET …/effects/select` tells the current effect, so it can be selected again when
//!    Tessera lets go of the panels. It is remembered across reconnects: while Tessera streams,
//!    the controller reports `*ExtControl*`, which a reconnect must not take for the user's
//!    effect (only an effect the user chose meanwhile replaces the remembered one).
//! 3. `PUT …/effects` with `{"write":{"command":"display","animType":"extControl",
//!    "extControlVersion":"v2"}}` switches to external control.
//! 4. Frames go to UDP port 60222: `nPanels` (u16, big endian), then per panel `panelId`
//!    (u16), `R`, `G`, `B`, `W` (u8) and `transitionTime` (u16, in 100 ms; 1 is used, which
//!    smooths the steps between frames). Unchanged frames are not sent; the panels keep the
//!    last frame without keepalives (also black while "all off").
//! 5. On shutdown the remembered effect is selected again (`PUT …/effects`
//!    `{"select":"<name>"}`); for the special effects whose names start with `*` (solid
//!    colours, the app's temporary effects) the panels are set to black instead. So they are
//!    when Tessera started while the panels were still streaming after an unclean exit: the
//!    effect from before is not known then.
//!
//! The auth token comes from the configuration (`token`): hold the controller's power button
//! for 5–7 seconds until the LED flashes, then `POST http://host:16021/api/v1/new` within 30
//! seconds; the answer contains `auth_token`.
//!
//! **Uncertainties** (tested against a mock only): selecting external control again after
//! the user picked another effect in the Nanoleaf app is not done while streaming (only on
//! reconnect), and the y axis of `positionData` is taken to point up.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use serde::Deserialize;
use tessera_config::fx::RgbBackend;
use tracing::debug;

use crate::DeviceStatus;
use crate::color::{BLACK, Rgb};
use crate::http::{HttpClient, Method, Url};
use crate::mapping::AutoGeometry;
use crate::net::{self, Service};
use crate::spec::DeviceSpec;
use crate::worker::{Backend, Ctx, Derived, Discovered, Entry, Frame, Link, Sink, StatusKey, Target, WorkerError};

/// Default port of the Nanoleaf OpenAPI.
pub(crate) const DEFAULT_API_PORT: u16 = 16021;
/// UDP port of external control version 2.
pub(crate) const STREAM_PORT: u16 = 60222;
/// Shape types without LEDs: Rhythm module, Shapes controller, Lines connector, controller cap
/// and power connector.
const NO_LIGHT_SHAPES: [u32; 5] = [1, 12, 16, 19, 20];
/// Most panels accepted from a layout (a large Shapes installation has a few dozen).
pub(crate) const MAX_PANELS: usize = 500;
/// `transitionTime` of streamed frames (100 ms units).
const TRANSITION: u16 = 1;
/// Body that switches the panels to external control (UDP streaming, version 2).
const EXT_CONTROL: &[u8] = br#"{"write":{"command":"display","animType":"extControl","extControlVersion":"v2"}}"#;

/// One panel with LEDs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Panel {
    pub id: u16,
    /// Centre in the layout's units (y up).
    pub x: f32,
    pub y: f32,
}

/// Parses `panelLayout/layout`.
pub(crate) fn parse_layout(body: &[u8]) -> Result<Vec<Panel>, String> {
    #[derive(Deserialize)]
    struct Layout {
        #[serde(rename = "positionData")]
        position_data: Vec<Position>,
    }
    #[derive(Deserialize)]
    struct Position {
        #[serde(rename = "panelId")]
        panel_id: u32,
        x: f64,
        y: f64,
        #[serde(rename = "shapeType", default)]
        shape_type: u32,
    }
    let layout: Layout = serde_json::from_slice(body).map_err(|e| format!("no panel layout in the answer ({e})"))?;
    let mut panels = Vec::new();
    for p in layout.position_data.iter().filter(|p| !NO_LIGHT_SHAPES.contains(&p.shape_type)) {
        let id = u16::try_from(p.panel_id).map_err(|_| format!("panel id {} is out of range", p.panel_id))?;
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(format!("panel {id} has no valid position"));
        }
        panels.push(Panel { id, x: p.x as f32, y: p.y as f32 });
    }
    match panels.len() {
        0 => Err("the layout has no panels with LEDs".into()),
        n if n > MAX_PANELS => Err(format!("the layout has {n} panels, more than the supported {MAX_PANELS}")),
        _ => Ok(panels),
    }
}

/// Encodes one external control (v2) frame for `panels` (colours in panel order) into `buf`.
pub(crate) fn encode_frame(panels: &[Panel], colors: &[Rgb], buf: &mut Vec<u8>) {
    buf.clear();
    let n = u16::try_from(panels.len().min(colors.len())).unwrap_or(u16::MAX);
    buf.extend_from_slice(&n.to_be_bytes());
    for (panel, c) in panels.iter().zip(colors).take(usize::from(n)) {
        buf.extend_from_slice(&panel.id.to_be_bytes());
        buf.extend_from_slice(&[c[0], c[1], c[2], 0]);
        buf.extend_from_slice(&TRANSITION.to_be_bytes());
    }
}

/// The panel positions as canvas geometry (y flipped to point down).
fn geometry(panels: &[Panel]) -> AutoGeometry {
    let raw: Vec<[f32; 2]> = panels.iter().map(|p| [p.x, -p.y]).collect();
    AutoGeometry::points(&raw)
}

/// Derives the target and status of a Nanoleaf device.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let mut out = Derived::default();
    let Some(spec) = specs.first() else { return out };
    let panels = match discovered {
        Discovered::Nanoleaf(panels) => Some(panels),
        _ => None,
    };
    if let Some(panels) = panels {
        out.targets.push(Target {
            name: spec.name.clone(),
            placement: spec.placement.clone(),
            calibration: spec.calibration,
            led_count: panels.len(),
            geometry: Arc::new(geometry(panels)),
            sink: Sink::Nanoleaf,
        });
    }
    out.statuses.push(Entry {
        key: StatusKey::Configured(spec.index),
        status: DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::Nanoleaf,
            state: link.state,
            led_count: panels.and_then(|p| u32::try_from(p.len()).ok()),
            error: link.error.clone(),
            controller: None,
            problem: link.problem,
            activity: crate::Activity::default(),
        },
    });
    out
}

/// An open connection to a Nanoleaf controller.
#[derive(Debug)]
pub(crate) struct Session {
    client: HttpClient,
    base: Url,
    socket: UdpSocket,
    panels: Arc<[Panel]>,
    packet: Vec<u8>,
    /// Last colours sent (`None` before the first frame).
    last: Option<Vec<Rgb>>,
    next: Vec<Rgb>,
}

/// The Nanoleaf backend of one controller.
#[derive(Debug)]
pub(crate) struct Nanoleaf {
    host: String,
    port: u16,
    token: String,
    peer: String,
    /// The effect the panels showed before Tessera took over (kept across reconnects).
    previous: Option<String>,
}

impl Nanoleaf {
    pub(crate) fn new(host: String, port: u16, token: String) -> Self {
        let peer = net::peer(&host, port);
        Self { host, port, token, peer, previous: None }
    }

    fn api_error(&self, endpoint: &str, status: u16) -> WorkerError {
        match status {
            401 | 403 => WorkerError::problem(
                crate::Problem::Config,
                format!(
                    "Nanoleaf {} rejected the token – pair again (hold the power button for 5-7 s, then \
                     POST http://{}/api/v1/new) and update token",
                    self.peer, self.peer
                ),
            ),
            _ => WorkerError::failed(format!(
                "Nanoleaf {} answered the request for {endpoint} with HTTP status {status}",
                self.peer
            )),
        }
    }

    /// A request to `{base}/{endpoint}`. The token is part of the URL; error messages (which end
    /// up in the status and the log) show `<token>` instead.
    fn request(
        &self,
        client: &mut HttpClient,
        base: &Url,
        method: Method,
        endpoint: &str,
        body: Option<&[u8]>,
        ctx: &Ctx,
    ) -> Result<crate::http::Response, WorkerError> {
        client
            .request(method, &base.join(endpoint), body, ctx.stop_flag())
            .map_err(|e| WorkerError::from(e).map_message(|m| m.replace(&self.token, "<token>")))
    }

    fn send_frame(&self, session: &mut Session) -> Result<(), WorkerError> {
        let colors = session.last.as_deref().unwrap_or_default();
        encode_frame(&session.panels, colors, &mut session.packet);
        session.socket.send(&session.packet).map(drop).map_err(|e| self.send_error(&e))
    }

    fn send_error(&self, e: &io::Error) -> WorkerError {
        WorkerError::failed(format!("cannot send to Nanoleaf {}: {e}", self.peer))
    }
}

/// Whether the effect can be selected again (names starting with `*` are the app's special
/// effects such as `*Solid*`, `*Static*` or `*ExtControl*`).
fn restorable(effect: &str) -> bool {
    !effect.trim().is_empty() && !effect.starts_with('*')
}

impl Backend for Nanoleaf {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let mut client = HttpClient::new(ctx.timing.connect, ctx.timing.io, Service::Nanoleaf);
        let base = Url::new(&self.host, self.port, &format!("/api/v1/{}", self.token));
        let response = self.request(&mut client, &base, Method::Get, "panelLayout/layout", None, ctx)?;
        if response.status != 200 {
            return Err(self.api_error("the panel layout", response.status));
        }
        let panels: Arc<[Panel]> = parse_layout(&response.body)
            .map_err(|e| WorkerError::failed(format!("unexpected answer from Nanoleaf {}: {e}", self.peer)))?
            .into();
        let selected = match self.request(&mut client, &base, Method::Get, "effects/select", None, ctx)? {
            r if r.status == 200 => serde_json::from_slice::<String>(&r.body).ok(),
            _ => None,
        };
        // After a reconnect the controller still shows our stream (`*ExtControl*`): only an
        // effect the user chose meanwhile replaces the remembered one.
        if let Some(effect) = selected.filter(|e| restorable(e)) {
            self.previous = Some(effect);
        }
        let response = self.request(&mut client, &base, Method::Put, "effects", Some(EXT_CONTROL), ctx)?;
        if !matches!(response.status, 200 | 204) {
            return Err(self.api_error("external control", response.status));
        }
        let addr = net::resolve(&self.host, ctx.timing.nanoleaf_stream_port)?
            .into_iter()
            .next()
            .ok_or_else(|| WorkerError::failed(format!("'{}' did not resolve", self.host)))?;
        let local: SocketAddr =
            if addr.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (Ipv6Addr::UNSPECIFIED, 0).into() };
        let socket = UdpSocket::bind(local).map_err(|e| format!("cannot open a UDP socket: {e}"))?;
        socket.connect(addr).map_err(|e| format!("cannot reach Nanoleaf {}: {e}", self.peer))?;
        socket.set_write_timeout(Some(ctx.timing.io)).map_err(|e| format!("cannot set up the UDP socket: {e}"))?;
        debug!("Nanoleaf {}: {} panels, previous effect {:?}", self.peer, panels.len(), self.previous);
        ctx.set_discovered(Discovered::Nanoleaf(panels.clone()));
        Ok(Session {
            client,
            base,
            socket,
            panels,
            packet: Vec::with_capacity(2 + 8 * MAX_PANELS),
            last: None,
            next: Vec::new(),
        })
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        let Some(target) = targets.first() else { return Ok(()) };
        if target.led_count != session.panels.len() {
            return Ok(()); // the topology of another session
        }
        session.next.clear();
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == target.led_count => {
                session.next.extend_from_slice(&f.colors);
            }
            Some(_) => return Ok(()),
            None => session.next.resize(target.led_count, BLACK),
        }
        if session.last.as_ref() == Some(&session.next) {
            return Ok(());
        }
        let last = session.last.get_or_insert_with(Vec::new);
        std::mem::swap(last, &mut session.next);
        self.send_frame(session)
    }

    fn tick(&mut self, _session: &mut Session, _ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        Ok(())
    }

    fn next_tick(&self, _session: &Session) -> Option<std::time::Instant> {
        None
    }

    fn close(&mut self, mut session: Session, ctx: &mut Ctx) {
        if let Some(effect) = self.previous.clone() {
            let body = serde_json::json!({ "select": effect }).to_string();
            let base = session.base.clone();
            match self.request(&mut session.client, &base, Method::Put, "effects", Some(body.as_bytes()), ctx) {
                Ok(r) if matches!(r.status, 200 | 204) => return,
                Ok(r) => debug!("Nanoleaf {}: restoring '{effect}' answered HTTP {}", self.peer, r.status),
                Err(e) => debug!("Nanoleaf {}: cannot restore '{effect}': {e}", self.peer),
            }
        }
        if session.last.is_some() {
            session.last = Some(vec![BLACK; session.panels.len()]);
            if let Err(e) = self.send_frame(&mut session) {
                debug!("Nanoleaf {}: final frame failed: {e}", self.peer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = r#"{"numPanels":4,"sideLength":150,"positionData":[
        {"panelId":101,"x":0,"y":0,"o":0,"shapeType":7},
        {"panelId":0,"x":50,"y":-20,"o":0,"shapeType":12},
        {"panelId":102,"x":150,"y":0,"o":60,"shapeType":7},
        {"panelId":65535,"x":75,"y":130,"o":0,"shapeType":7}]}"#;

    #[test]
    fn layout_skips_modules_without_leds() {
        let panels = parse_layout(LAYOUT.as_bytes()).unwrap();
        assert_eq!(panels.iter().map(|p| p.id).collect::<Vec<_>>(), [101, 102, 65535]);
        assert_eq!(panels[2], Panel { id: 65535, x: 75.0, y: 130.0 });
        // The top panel (largest y) is drawn at the top of the device rectangle.
        let AutoGeometry::Points { points, .. } = geometry(&panels) else { panic!() };
        assert_eq!(points[2], [0.5, 0.0]);
        assert_eq!(points[0], [0.0, 1.0]);

        assert!(parse_layout(br#"{"positionData":[]}"#).unwrap_err().contains("no panels"));
        let controller_only = br#"{"positionData":[{"panelId":1,"x":0,"y":0,"o":0,"shapeType":12}]}"#;
        assert!(parse_layout(controller_only).is_err());
        assert!(parse_layout(br#"{"positionData":[{"panelId":70000,"x":0,"y":0}]}"#).unwrap_err().contains("70000"));
        assert!(parse_layout(b"not json").is_err());
    }

    #[test]
    fn frames_are_v2_packets() {
        let panels = [Panel { id: 0x0102, x: 0.0, y: 0.0 }, Panel { id: 7, x: 1.0, y: 0.0 }];
        let mut buf = Vec::new();
        encode_frame(&panels, &[[10, 20, 30], [40, 50, 60]], &mut buf);
        assert_eq!(buf, [0, 2, 1, 2, 10, 20, 30, 0, 0, 1, 0, 7, 40, 50, 60, 0, 0, 1]);
        // Never more entries than colours.
        encode_frame(&panels, &[[1, 1, 1]], &mut buf);
        assert_eq!(&buf[..2], &[0, 1]);
        assert_eq!(buf.len(), 2 + 8);
    }

    #[test]
    fn special_effects_are_not_restored() {
        assert!(restorable("Northern Lights"));
        assert!(!restorable("*Solid*"));
        assert!(!restorable("*ExtControl*"));
        assert!(!restorable(" "));
    }
}

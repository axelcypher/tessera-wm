//! Mock servers and helpers for the integration tests.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tessera_config::RgbConfig;

use crate::color::Rgb;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, UsbDevice};
use crate::openrgb::protocol::testing::{TestController, packet};
use crate::openrgb::protocol::{HEADER_LEN, Header, packet as id};
use crate::worker::Timing;
use crate::{ConnectionState, DeviceManager, DeviceStatus};

/// How long a test waits for something that should happen (polled, so only a failing test waits
/// that long). Generous, so that a loaded machine (a build next to the tests, many test threads)
/// does not fail them: with eight instances of the suite next to a release build, whole
/// processes stood still for 10–30 s (every instance of a round took that much longer), and a
/// handshake with a mock did not finish within 20 s.
pub(crate) const WAIT: Duration = Duration::from_secs(60);

/// Locks state shared with a mock or simulated device, also after a thread panicked while it
/// held the lock. The panic itself fails the test with its own message; without this every other
/// thread of the mock would panic as well (`PoisonError`) and bury that message.
pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Short delays so reconnects and keepalives happen within milliseconds.
///
/// Every limit for something the mocks do give is [`WAIT`] instead (connecting, an answer, the
/// protocol version reply, a predecessor stopping, the shutdown): on a loaded machine (parallel
/// builds, many test instances) a mock may stand still for many seconds, and a timeout then fails
/// the connection with an error the test does not expect (a "refused" connection, a missing
/// answer, a second connection or session, protocol 0), or the shutdown leaves a worker behind
/// before it handed its device back, which the test checks next. Tests of a server that never
/// answers, of protocol 0 or of a bounded shutdown set their short limits themselves.
pub(crate) fn fast_timing() -> Timing {
    Timing {
        // Not longer: on a loaded Windows machine a connection to a listening socket of this
        // machine sometimes never completes (seen as a timed-out connect); the worker then tries
        // again after its backoff.
        connect: Duration::from_secs(10),
        io: WAIT,
        reply: WAIT,
        // Waited for in full by servers of protocol 0, which never answer the version request:
        // their test sets a short one.
        version_reply: WAIT,
        backoff_min: Duration::from_millis(20),
        backoff_max: Duration::from_millis(200),
        stable_after: Duration::from_secs(10),
        idle_tick: Duration::from_millis(20),
        wled_keepalive: Duration::from_millis(150),
        razer_heartbeat: Duration::from_millis(100),
        enumerate_debounce: Duration::from_millis(20),
        predecessor: WAIT,
        shutdown: WAIT,
        razer_sdk: crate::razer::DEFAULT_SDK.into(),
        wled_http_port: 80,
        wled_http: WAIT,
        // Tests of the reachability check set their own; the others must not see it.
        wled_probe: None,
        nanoleaf_stream_port: crate::nanoleaf::STREAM_PORT,
        hid_bus: crate::hid::BusHandle::system(),
        hid_claims: crate::hid::Claims::default(),
    }
}

pub(crate) fn manager(config: &RgbConfig) -> DeviceManager {
    DeviceManager::with_timing(config, fast_timing())
}

pub(crate) fn config(json: serde_json::Value) -> RgbConfig {
    serde_json::from_value(json).unwrap()
}

/// Joins the thread of a mock server. Its panic fails the test, but not while the test fails
/// already: a second panic would abort the test binary and hide every result.
fn join(thread: JoinHandle<()>) {
    if thread.join().is_err() && !std::thread::panicking() {
        panic!("a thread of a mock server panicked");
    }
}

/// Polls `f` every few milliseconds until it returns `Some` or `timeout` passes.
pub(crate) fn wait_for<T>(what: &str, timeout: Duration, f: impl FnMut() -> Option<T>) -> T {
    poll(timeout, f).unwrap_or_else(|| panic!("timed out waiting for {what}"))
}

/// Polls `f` every few milliseconds until it returns `Some` (`None` after `timeout`), for tests
/// that tell more about the state when they time out ([`explain`]).
pub(crate) fn poll<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = f() {
            return Some(value);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// What the mock OpenRGB server received and what the manager reports, for the message of a test
/// that timed out.
pub(crate) fn explain(server: &MockOpenRgb, manager: &DeviceManager) -> String {
    let state = server.state();
    let events = &state.events;
    let shown: Vec<String> = events.iter().rev().take(12).rev().map(|e| format!("{e:?}")).collect();
    let devices: Vec<String> =
        manager.devices().into_iter().map(|d| format!("{} {:?} {:?}", d.name, d.state, d.error)).collect();
    format!("{} connection(s), {} event(s), the last: {shown:?}; devices: {devices:?}", state.connections, events.len())
}

/// The sampler used by most tests: red follows x, green follows y, blue is constant.
pub(crate) fn gradient(x: f32, y: f32) -> [f32; 3] {
    [x, y, 0.4]
}

/// `round(v * 255)` as the colour pipeline computes it for neutral calibration.
pub(crate) fn byte(v: f32) -> u8 {
    (v * 255.0).round() as u8
}

/// The status of the device called `name`.
pub(crate) fn status(manager: &DeviceManager, name: &str) -> DeviceStatus {
    manager.devices().into_iter().find(|d| d.name == name).unwrap_or_else(|| panic!("no device {name}"))
}

pub(crate) fn wait_state(manager: &DeviceManager, name: &str, state: ConnectionState) -> DeviceStatus {
    wait_for(&format!("{name} to be {state:?}"), WAIT, || {
        manager.devices().into_iter().find(|d| d.name == name && d.state == state)
    })
}

/// What the mock OpenRGB server received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    Version(u32),
    Name(String),
    Count,
    Data {
        index: u32,
        version: Option<u32>,
    },
    CustomMode(u32),
    Update(u32, Vec<Rgb>),
    /// `UPDATEZONELEDS`: controller, zone, colours.
    ZoneUpdate(u32, u32, Vec<Rgb>),
    Other(u32),
    Disconnected,
}

#[derive(Debug, Default)]
pub(crate) struct MockState {
    pub controllers: Vec<TestController>,
    /// `None`: never answer the protocol version request (a protocol 0 server).
    pub version: Option<u32>,
    /// Connections over which the client sent something. A connection that never sends is not
    /// counted, nor its end recorded: on a loaded Windows machine a connect attempt the client
    /// gave up (a timed-out connect) may still reach the listener later.
    pub connections: usize,
    pub events: Vec<Event>,
    /// Raw bytes to push to the client.
    pub push: Vec<Vec<u8>>,
    /// The server is "down" ([`MockOpenRgb::go_down`]): connections are closed at once.
    pub down: bool,
}

/// An OpenRGB SDK server on 127.0.0.1.
pub(crate) struct MockOpenRgb {
    port: u16,
    state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockOpenRgb {
    pub(crate) fn start(controllers: Vec<TestController>, version: Option<u32>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(MockState { controllers, version, ..MockState::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (state.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut connections = Vec::new();
            while !st.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) if lock(&s).down => drop(stream),
                    Ok((stream, _)) => {
                        let (s, st) = (s.clone(), st.clone());
                        connections.push(std::thread::spawn(move || serve_openrgb(stream, &s, &st)));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(2)),
                    Err(_) => break,
                }
            }
            drop(listener);
            let failed = connections.into_iter().map(JoinHandle::join).filter(Result::is_err).count();
            assert!(failed == 0, "{failed} connection(s) of the mock OpenRGB server panicked");
        });
        Self { port, state, stop, thread: Some(thread) }
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Whether a thread of the mock panicked while it held the state (a failed check of a
    /// connection).
    pub(crate) fn poisoned(&self) -> bool {
        self.state.is_poisoned()
    }

    /// The connections counted so far ([`MockState::connections`]); unlike `state()` it leaves
    /// the state unlocked (for a message that reads it as well).
    pub(crate) fn connections(&self) -> usize {
        self.state().connections
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, MockState> {
        lock(&self.state)
    }

    pub(crate) fn events(&self) -> Vec<Event> {
        self.state().events.clone()
    }

    /// All colour updates received for controller `index`.
    pub(crate) fn updates(&self, index: u32) -> Vec<Vec<Rgb>> {
        self.state()
            .events
            .iter()
            .filter_map(|e| match e {
                Event::Update(i, colors) if *i == index => Some(colors.clone()),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn last_update(&self, index: u32) -> Option<Vec<Rgb>> {
        self.updates(index).pop()
    }

    /// All colour updates received for zone `zone` of controller `index`.
    pub(crate) fn zone_updates(&self, index: u32, zone: u32) -> Vec<Vec<Rgb>> {
        self.state()
            .events
            .iter()
            .filter_map(|e| match e {
                Event::ZoneUpdate(i, z, colors) if *i == index && *z == zone => Some(colors.clone()),
                _ => None,
            })
            .collect()
    }

    /// Changes the controller list and tells the client (`DEVICE_LIST_UPDATED`).
    pub(crate) fn set_controllers(&self, controllers: Vec<TestController>) {
        let mut state = self.state();
        state.controllers = controllers;
        state.push.push(packet(0, id::DEVICE_LIST_UPDATED, &[]));
    }

    /// Stands for a server that stopped: closes every connection, and every new one at once.
    /// The port stays bound, unlike after closing the listener: a port given up could go to the
    /// mock of another test (in this process or another one running at the same time), which the
    /// reconnecting client would then talk to.
    pub(crate) fn go_down(&self) {
        self.state().down = true;
    }

    /// Stands for the server started again: connections are served again, and the events start
    /// over.
    pub(crate) fn come_back(&self) {
        let mut state = self.state();
        state.down = false;
        state.events.clear();
        state.connections = 0;
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            join(t);
        }
    }
}

impl Drop for MockOpenRgb {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Reads of the mocks' connections never block: on Windows a socket accepted from a non-blocking
/// listener is non-blocking too (on Unix it is made so here). A read without data returns at once
/// and the mock pauses briefly ([`idle`]); without the pause the connection threads spun and, on
/// a loaded machine, starved the threads under test until answers came too late (the flaky
/// network tests). Read timeouts are not used: after a timed-out read Windows leaves the
/// connection in an undefined state.
fn nonblocking(stream: &TcpStream) {
    stream.set_nonblocking(true).unwrap();
}

/// Writes all of `data` to a mock's non-blocking socket, waiting while the socket's buffer is
/// full (`WouldBlock`, possible on a loaded machine) instead of failing. `false`: the peer is gone,
/// the mock stops, or the peer read nothing for [`WAIT`] (so that the mock never blocks its own
/// shutdown on a client that no longer reads).
fn send_all(stream: &mut TcpStream, mut data: &[u8], stop: &AtomicBool) -> bool {
    let deadline = Instant::now() + WAIT;
    while !data.is_empty() {
        match stream.write(data) {
            Ok(0) => return false,
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::Interrupted => {
                if stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}

/// After a read found no data: a short pause instead of spinning.
fn idle(e: &io::Error) -> bool {
    let waiting = crate::net::is_timeout(e);
    if waiting {
        std::thread::sleep(Duration::from_millis(1));
    }
    waiting
}

fn serve_openrgb(mut stream: TcpStream, state_mutex: &Mutex<MockState>, stop: &AtomicBool) {
    nonblocking(&stream);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 65536];
    // Whether the client sent anything (see `MockState::connections`).
    let mut used = false;
    let ended = |used: bool| {
        if used {
            lock(state_mutex).events.push(Event::Disconnected);
        }
    };
    loop {
        if stop.load(Ordering::SeqCst) || lock(state_mutex).down {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        let pushes = std::mem::take(&mut lock(state_mutex).push);
        if !pushes.iter().all(|p| send_all(&mut stream, p, stop)) {
            ended(used);
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                ended(used);
                return;
            }
            Ok(n) => {
                if !used {
                    used = true;
                    lock(state_mutex).connections += 1;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) if idle(&e) => {}
            Err(_) => {
                ended(used);
                return;
            }
        }
        while let Some(head) = buf.first_chunk::<HEADER_LEN>() {
            let header = Header::decode(head).unwrap();
            let total = HEADER_LEN + header.size as usize;
            if buf.len() < total {
                break;
            }
            let body = buf[HEADER_LEN..total].to_vec();
            buf.drain(..total);
            // The answer is written after the lock is released, so that a slow socket never
            // holds up the test reading the state.
            let mut answer = None;
            let mut state = lock(state_mutex);
            let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
            match header.id {
                id::REQUEST_PROTOCOL_VERSION => {
                    state.events.push(Event::Version(u32_at(&body, 0)));
                    if let Some(v) = state.version {
                        answer = Some(packet(0, id::REQUEST_PROTOCOL_VERSION, &v.to_le_bytes()));
                    }
                }
                id::SET_CLIENT_NAME => {
                    let name = String::from_utf8(body.split(|&b| b == 0).next().unwrap().to_vec()).unwrap();
                    state.events.push(Event::Name(name));
                }
                id::REQUEST_CONTROLLER_COUNT => {
                    state.events.push(Event::Count);
                    let count = state.controllers.len() as u32;
                    answer = Some(packet(0, id::REQUEST_CONTROLLER_COUNT, &count.to_le_bytes()));
                }
                id::REQUEST_CONTROLLER_DATA => {
                    let version = (body.len() >= 4).then(|| u32_at(&body, 0));
                    state.events.push(Event::Data { index: header.dev_idx, version });
                    if let Some(c) = state.controllers.get(header.dev_idx as usize) {
                        let data = c.encode(version.unwrap_or(0));
                        answer = Some(packet(header.dev_idx, id::REQUEST_CONTROLLER_DATA, &data));
                    }
                }
                id::RGBCONTROLLER_SETCUSTOMMODE => state.events.push(Event::CustomMode(header.dev_idx)),
                id::RGBCONTROLLER_UPDATELEDS => {
                    assert_eq!(u32_at(&body, 0) as usize, body.len(), "UPDATELEDS data size");
                    let n = u16::from_le_bytes([body[4], body[5]]) as usize;
                    assert_eq!(body.len(), 6 + 4 * n);
                    let colors = body[6..].chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect();
                    assert!(body[6..].chunks_exact(4).all(|c| c[3] == 0));
                    state.events.push(Event::Update(header.dev_idx, colors));
                }
                id::RGBCONTROLLER_UPDATEZONELEDS => {
                    assert_eq!(u32_at(&body, 0) as usize, body.len(), "UPDATEZONELEDS data size");
                    let zone = u32_at(&body, 4);
                    let n = u16::from_le_bytes([body[8], body[9]]) as usize;
                    assert_eq!(body.len(), 10 + 4 * n);
                    let leds = state.controllers[header.dev_idx as usize].zones[zone as usize].leds as usize;
                    assert_eq!(n, leds, "a zone update carries exactly the zone's LEDs");
                    assert!(body[10..].chunks_exact(4).all(|c| c[3] == 0));
                    let colors = body[10..].chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect();
                    state.events.push(Event::ZoneUpdate(header.dev_idx, zone, colors));
                }
                other => state.events.push(Event::Other(other)),
            }
            drop(state);
            if let Some(answer) = answer
                && !send_all(&mut stream, &answer, stop)
            {
                ended(used);
                return;
            }
        }
    }
}

/// A UDP receiver standing in for a WLED controller.
pub(crate) struct UdpMock {
    socket: UdpSocket,
}

impl UdpMock {
    pub(crate) fn new() -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        Self { socket }
    }

    pub(crate) fn port(&self) -> u16 {
        self.socket.local_addr().unwrap().port()
    }

    /// The next datagram within `timeout`.
    /// (Read first, then judge the deadline, so that a datagram that arrived while the test
    /// stood still past it is still taken.)
    pub(crate) fn recv(&self, timeout: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 65536];
        loop {
            if let Ok(n) = self.socket.recv(&mut buf) {
                return Some(buf[..n].to_vec());
            }
            if Instant::now() >= deadline {
                return None;
            }
        }
    }

    /// Discards everything received so far.
    pub(crate) fn drain(&self) {
        while self.recv(Duration::from_millis(10)).is_some() {}
    }
}

/// A request received by [`HttpMock`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub body: String,
}

type Handler = dyn Fn(&Request) -> (u16, String) + Send + Sync;

/// An HTTP/1.1 server (keep-alive capable) answering with `handler`.
pub(crate) struct HttpMock {
    port: u16,
    pub requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HttpMock {
    pub(crate) fn start(handler: impl Fn(&Request) -> (u16, String) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handler: Arc<Handler> = Arc::new(handler);
        let (r, st) = (requests.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut connections = Vec::new();
            while !st.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (r, st, h) = (r.clone(), st.clone(), handler.clone());
                        connections.push(std::thread::spawn(move || serve_http(stream, &r, &st, &*h)));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(2)),
                    Err(_) => break,
                }
            }
            let failed = connections.into_iter().map(JoinHandle::join).filter(Result::is_err).count();
            assert!(failed == 0, "{failed} connection(s) of the HTTP mock panicked");
        });
        Self { port, requests, stop, thread: Some(thread) }
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn requests(&self) -> Vec<Request> {
        lock(&self.requests).clone()
    }

    /// Requests whose method and path match.
    pub(crate) fn find(&self, method: &str, path: &str) -> Vec<Request> {
        self.requests().into_iter().filter(|r| r.method == method && r.path == path).collect()
    }
}

impl Drop for HttpMock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            join(t);
        }
    }
}

/// Reads one complete line, waiting through read timeouts; `false` on EOF, error or stop.
fn read_line(reader: &mut BufReader<TcpStream>, line: &mut String, stop: &AtomicBool) -> bool {
    line.clear();
    loop {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        match reader.read_line(line) {
            Ok(0) => return false,
            Ok(_) if line.ends_with('\n') => return true,
            Ok(_) => {}
            Err(e) if idle(&e) => {}
            Err(_) => return false,
        }
    }
}

fn serve_http(stream: TcpStream, requests: &Mutex<Vec<Request>>, stop: &AtomicBool, handler: &Handler) {
    nonblocking(&stream);
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut header = String::new();
    while read_line(&mut reader, &mut line, stop) {
        let mut parts = line.split_whitespace();
        let (method, path) = (parts.next().unwrap().to_owned(), parts.next().unwrap().to_owned());
        let mut length = 0;
        loop {
            if !read_line(&mut reader, &mut header, stop) {
                return;
            }
            if header == "\r\n" {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        let mut read = 0;
        while read < length {
            match reader.read(&mut body[read..]) {
                Ok(0) => return,
                Ok(n) => read += n,
                Err(e) if idle(&e) => {}
                Err(_) => return,
            }
        }
        let request = Request { method, path, body: String::from_utf8(body).unwrap() };
        let (status, response) = handler(&request);
        lock(requests).push(request);
        let head = format!(
            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            response.len()
        );
        if !send_all(&mut writer, head.as_bytes(), stop) || !send_all(&mut writer, response.as_bytes(), stop) {
            return;
        }
    }
}

/// A TCP server that hands every connection to `serve` (one at a time) until dropped.
pub(crate) struct RawServer {
    port: u16,
    connections: Arc<Mutex<usize>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RawServer {
    pub(crate) fn start(serve: impl Fn(TcpStream, &AtomicBool) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let connections = Arc::new(Mutex::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (c, st) = (connections.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !st.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        *lock(&c) += 1;
                        stream.set_nonblocking(false).unwrap();
                        serve(stream, &st);
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        });
        Self { port, connections, stop, thread: Some(thread) }
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn connections(&self) -> usize {
        *lock(&self.connections)
    }
}

impl Drop for RawServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            join(t);
        }
    }
}

/// Keeps a connection open, discarding input, until the peer closes it or the server stops.
/// Non-blocking like the other mocks ([`nonblocking`]): with a read timeout, a loaded machine
/// could leave the socket broken after a timed-out read, and the connection closed early.
pub(crate) fn hold(mut stream: TcpStream, stop: &AtomicBool) {
    nonblocking(&stream);
    let mut buf = [0u8; 4096];
    while !stop.load(Ordering::SeqCst) {
        match stream.read(&mut buf) {
            Ok(0) => return,
            Ok(_) => {}
            Err(e) if idle(&e) => {}
            Err(_) => return,
        }
    }
}

/// A simulated HID device behind a [`SimBus`]: reacts to the reports a backend sends.
pub(crate) trait SimDevice: Send {
    /// An output report (report id first).
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        let _ = data;
        Err(io::Error::other("no output reports"))
    }
    /// The next input report (report id first), if one is waiting.
    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// A feature report (report id first).
    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        let _ = data;
        Err(io::Error::other("no feature reports"))
    }
    /// Reads feature report `id` (report id first).
    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        let _ = id;
        Err(io::Error::other("no such feature report"))
    }
    /// Drops waiting input reports.
    fn flush(&mut self) {}
}

/// One simulated device, shared between the test and the backend.
pub(crate) type SimHandle = Arc<Mutex<dyn SimDevice>>;

/// Simulated HID interfaces (several may lead to one device) and USB devices.
#[derive(Default)]
pub(crate) struct SimBus {
    pub hid: Vec<(HidDevice, SimHandle)>,
    pub usb: Vec<UsbDevice>,
}

impl HidBus for SimBus {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        Ok(self.hid.iter().map(|(d, _)| d.clone()).filter(|d| filter.accepts(d)).collect())
    }

    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        Ok(self.usb.clone())
    }

    fn open(&self, device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        let (_, sim) = self.hid.iter().find(|(d, _)| d == device).ok_or_else(|| io::Error::other("gone"))?;
        Ok(Box::new(SimLink(sim.clone())))
    }
}

struct SimLink(SimHandle);

impl HidLink for SimLink {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        lock(&self.0).write(data)
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if let Some(r) = lock(&self.0).read() {
            return Ok(Some(r));
        }
        std::thread::sleep(timeout.min(Duration::from_millis(5)));
        Ok(None)
    }

    fn set_feature(&mut self, data: &[u8]) -> io::Result<()> {
        lock(&self.0).set_feature(data)
    }

    fn get_feature(&mut self, id: u8) -> io::Result<Vec<u8>> {
        lock(&self.0).get_feature(id)
    }

    fn flush_input(&mut self) -> io::Result<()> {
        lock(&self.0).flush();
        Ok(())
    }
}

/// A manager for one device named "Device" of `backend` (over the whole canvas, plus the keys
/// of `extra`) on the simulated bus.
pub(crate) fn hid_manager(bus: SimBus, backend: &str, extra: serde_json::Value) -> DeviceManager {
    let mut device = serde_json::json!({
        "name": "Device", "backend": backend,
        "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
    });
    for (k, v) in extra.as_object().unwrap() {
        device[k] = v.clone();
    }
    let cfg = config(serde_json::json!({
        "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": [device]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(bus));
    DeviceManager::with_timing(&cfg, timing)
}

/// Whether the updates recorded at `times` came at most once per `min` (less `slack`); the
/// error names the gaps. A test that fails on it measures again: two late times in one series
/// can happen on a loaded machine, a broken limit fails every measurement.
///
/// A time is taken when a simulated device or a mock sees the update, so a thread that stood
/// still for a moment between the update and its record (a loaded machine) takes it late: the gap
/// before it grows and the gap after it shrinks by the same amount. One short gap in the series
/// therefore also counts if it and the gap before it add up to two intervals. Updates that came
/// too soon fail: a limit that sends with every frame makes both gaps short, and one that lets
/// bursts of two through (a token bucket of two) makes many such pairs.
pub(crate) fn spaced(times: &[Instant], min: Duration, slack: Duration) -> Result<(), String> {
    let gaps: Vec<Duration> = times.windows(2).map(|w| w[1] - w[0]).collect();
    let mut compensated = None;
    for (i, gap) in gaps.iter().enumerate() {
        if *gap + slack >= min {
            continue;
        }
        let with_previous = i > 0 && gaps[i - 1] + *gap + slack >= min * 2;
        if !with_previous {
            return Err(format!("{gaps:?}: gap {i} came sooner than {min:?} after the previous update"));
        }
        if let Some(first) = compensated {
            return Err(format!("{gaps:?}: gaps {first} and {i} came sooner than {min:?} (a burst?)"));
        }
        compensated = Some(i);
    }
    Ok(())
}

/// Waits until the device `name` failed with `expected`. On a loaded machine another failure may
/// come first (a connection the mock was slow to accept, say), and the worker tries again; the
/// timeout message names the errors seen.
pub(crate) fn wait_error(manager: &DeviceManager, name: &str, expected: &str) {
    let mut seen: Vec<Option<String>> = Vec::new();
    poll(WAIT, || {
        let s = status(manager, name);
        if s.state == ConnectionState::Failed && !seen.contains(&s.error) {
            seen.push(s.error.clone());
        }
        (s.error.as_deref() == Some(expected)).then_some(())
    })
    .unwrap_or_else(|| panic!("{name} never failed with '{expected}', only with {seen:?}"));
}

/// Waits until the device `name` failed and returns its error.
pub(crate) fn wait_failure(manager: &DeviceManager, name: &str) -> String {
    let error = wait_for("the failure", WAIT, || {
        let s = status(manager, name);
        (s.state == ConnectionState::Failed).then_some(s.error)
    });
    error.unwrap_or_default()
}

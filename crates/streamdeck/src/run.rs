//! The connection to the Stream Deck application and the plugin's loop.
//!
//! The plugin connects to `ws://127.0.0.1:<port>` (the port from the command line) and registers.
//! A thread of its own reads the socket (blocking, without a timeout) and hands the bytes over a
//! channel; the loop waits on that channel, on the results of the source and on the next check
//! of the configuration ([`CONFIG_CHECK`]) or redraw for the clock ([`TICK`]), whichever comes
//! first, and feeds the bytes to the WebSocket, which reads them without waiting ([`Pipe`]). So
//! the plugin sleeps while nothing happens, and no read is ever cut off by a timeout. Messages
//! are written to the socket directly. The loop ends when the Stream Deck application closes the
//! connection (it quits or stops the plugin); the application starts the plugin again when
//! needed.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select};
use tessera_homelab::{Fetch, Lang, Secrets, TileQuery, TileResult, TileSink, TileThread};
use tungstenite::handshake::HandshakeError;
use tungstenite::{Message, WebSocket};

use crate::args::Launch;
use crate::plugin::{Effect, Now, Plugin};
use crate::protocol::{Incoming, Outgoing};
use crate::tiles::TileSource;

/// How often the configuration files are checked for changes.
pub const CONFIG_CHECK: Duration = Duration::from_secs(3);
/// How often the keys are redrawn for texts that change with the time ("since 12 min").
pub const TICK: Duration = Duration::from_secs(15);
/// The longest wait for the connection to the Stream Deck application, for its handshake and
/// for a write.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The most bytes the reader hands over at once.
const CHUNK: usize = 16 * 1024;

/// Hands the source's results to the loop.
struct Sink(Sender<(TileQuery, TileResult)>);

impl TileSink for Sink {
    fn post(&self, query: TileQuery, result: TileResult) {
        let _ = self.0.send((query, result));
    }

    fn panicked(&self, name: &str) {
        tracing::error!("the thread {name} panicked");
    }
}

/// What the reader thread hands over: bytes, or `None` when the connection ended.
type Chunk = Option<Vec<u8>>;

/// The stream of the WebSocket: reads come from the bytes the reader thread handed over (or
/// [`ErrorKind::WouldBlock`] while there are none, the end once the connection ended), writes go
/// to the socket. Dropping it shuts the socket down, which ends the reader thread.
#[derive(Debug)]
pub struct Pipe {
    socket: TcpStream,
    incoming: VecDeque<u8>,
    ended: bool,
}

impl Pipe {
    fn take(&mut self, chunk: Chunk) {
        match chunk {
            Some(bytes) => self.incoming.extend(bytes),
            None => self.ended = true,
        }
    }
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.incoming.is_empty() {
            return if self.ended { Ok(0) } else { Err(ErrorKind::WouldBlock.into()) };
        }
        let n = buf.len().min(self.incoming.len());
        for (slot, byte) in buf.iter_mut().zip(self.incoming.drain(..n)) {
            *slot = byte;
        }
        Ok(n)
    }
}

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

/// Connects to the Stream Deck application of `launch` and serves the keys until it closes the
/// connection. Tiles are read from `source` and fetched with `fetch` and `secrets`; `lang` is the
/// language of the plugin's own messages.
///
/// # Errors
///
/// The application cannot be reached, the connection breaks, or the source cannot be started.
pub fn run(
    launch: &Launch,
    fetch: Arc<dyn Fetch>,
    secrets: Arc<dyn Secrets>,
    source: &dyn TileSource,
    lang: Lang,
) -> Result<(), String> {
    let (mut socket, bytes) = connect(launch.port)?;
    send(&mut socket, &Outgoing::Register { event: launch.register_event.clone(), uuid: launch.uuid.clone() })?;

    let (tx, results) = crossbeam_channel::unbounded();
    let source_thread = TileThread::spawn("streamdeck", fetch, secrets, Arc::new(Sink(tx)), Vec::new(), false)
        .map_err(|e| format!("cannot start the tile source: {e}"))?;
    let german = lang == Lang::De;
    let mut stamp = source.stamp();
    let loaded = source.load();
    if let Some(e) = &loaded.error {
        tracing::warn!("Tessera configuration: {e}");
        send(&mut socket, &Outgoing::Log(format!("Tessera configuration: {e}")))?;
    }
    source.publish(&loaded, german);
    let mut plugin = Plugin::new(lang, loaded);
    let (mut next_check, mut next_tick) = (Instant::now() + CONFIG_CHECK, Instant::now() + TICK);

    loop {
        // Messages that are already complete are handled first; then the loop sleeps.
        loop {
            match socket.read() {
                Ok(Message::Text(text)) => match Incoming::parse(text.as_str()) {
                    Some(event) => apply(&mut socket, &source_thread, plugin.handle(event, Now::current()))?,
                    None => tracing::debug!("a message that is not an event ({} bytes)", text.len()),
                },
                Ok(Message::Close(_)) => return Ok(()),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => break,
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => return Ok(()),
                Err(tungstenite::Error::Protocol(tungstenite::error::ProtocolError::ResetWithoutClosingHandshake)) => {
                    tracing::info!("the Stream Deck application ended the connection without closing it");
                    return Ok(());
                }
                Err(e) => return Err(format!("connection to the Stream Deck application: {e}")),
            }
        }
        let wake = next_check.min(next_tick);
        select! {
            recv(bytes) -> chunk => socket.get_mut().take(chunk.unwrap_or(None)),
            recv(results) -> result => {
                if let Ok((query, result)) = result {
                    apply(&mut socket, &source_thread, plugin.post(query, result, Now::current()))?;
                }
            }
            default(wake.saturating_duration_since(Instant::now())) => {}
        }
        let now = Instant::now();
        if now >= next_check {
            next_check = now + CONFIG_CHECK;
            let current = source.stamp();
            if current != stamp {
                stamp = current;
                tracing::info!("the configuration changed");
                let loaded = source.load();
                if let Some(e) = &loaded.error {
                    tracing::warn!("Tessera configuration: {e}");
                }
                source.publish(&loaded, german);
                apply(&mut socket, &source_thread, plugin.set_tiles(loaded, Now::current()))?;
            }
        }
        if now >= next_tick {
            next_tick = now + TICK;
            apply(&mut socket, &source_thread, plugin.tick(Now::current()))?;
        }
    }
}

/// Opens the WebSocket connection to the application on 127.0.0.1, with the reader thread.
fn connect(port: u16) -> Result<(WebSocket<Pipe>, Receiver<Chunk>), String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let socket = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
        .map_err(|e| format!("cannot connect to the Stream Deck application on port {port}: {e}"))?;
    let _ = socket.set_nodelay(true);
    // A write that the application does not take within the limit ends the plugin.
    socket.set_write_timeout(Some(CONNECT_TIMEOUT)).map_err(|e| format!("socket: {e}"))?;
    let reader = socket.try_clone().map_err(|e| format!("socket: {e}"))?;
    let bytes = spawn_reader(reader).map_err(|e| format!("cannot start the reader thread: {e}"))?;
    let pipe = Pipe { socket, incoming: VecDeque::new(), ended: false };
    // The handshake goes through the pipe too, with a limit, so that a server that never answers
    // cannot hold the plugin.
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let mut attempt = tungstenite::client(format!("ws://127.0.0.1:{port}"), pipe);
    loop {
        match attempt {
            Ok((socket, _)) => return Ok((socket, bytes)),
            Err(HandshakeError::Interrupted(mut mid)) => {
                let chunk = bytes
                    .recv_deadline(deadline)
                    .map_err(|_| "WebSocket handshake with the Stream Deck application: no answer".to_owned())?;
                mid.get_mut().get_mut().take(chunk);
                attempt = mid.handshake();
            }
            Err(HandshakeError::Failure(e)) => {
                return Err(format!("WebSocket handshake with the Stream Deck application: {e}"));
            }
        }
    }
}

/// Reads the socket until the connection ends and hands the bytes to the returned channel.
fn spawn_reader(mut socket: TcpStream) -> io::Result<Receiver<Chunk>> {
    let (tx, rx) = crossbeam_channel::unbounded();
    std::thread::Builder::new().name("streamdeck-read".into()).spawn(move || {
        let mut buf = vec![0; CHUNK];
        loop {
            match socket.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(Some(buf[..n].to_vec())).is_err() {
                        return;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => {
                    tracing::debug!("reading from the Stream Deck application: {e}");
                    break;
                }
            }
        }
        let _ = tx.send(None);
    })?;
    Ok(rx)
}

fn apply(socket: &mut WebSocket<Pipe>, source: &TileThread, effects: Vec<Effect>) -> Result<(), String> {
    for effect in effects {
        match effect {
            Effect::Send(message) => send(socket, &message)?,
            Effect::Plan(queries) => source.plan(queries),
            Effect::Refresh(query) => source.refresh(*query),
        }
    }
    Ok(())
}

fn send(socket: &mut WebSocket<Pipe>, message: &Outgoing) -> Result<(), String> {
    socket
        .send(Message::text(message.to_json()))
        .map_err(|e| format!("cannot send to the Stream Deck application: {e}"))
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    use serde_json::{Value, json};
    use tessera_config::secret::SecretRef;
    use tessera_config::widget::{TileLanguage, WallpaperWidget, WidgetKind};
    use tessera_homelab::SecretError;
    use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};

    use super::*;
    use crate::tiles::Loaded;

    /// Gatus with one endpoint up and one down.
    struct FakeGatus(AtomicUsize);

    impl Fetch for FakeGatus {
        fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if !request.url.starts_with("https://gatus.example.internal/api/v1/endpoints/statuses") {
                return Err(FetchError::Unreachable("unknown".into()));
            }
            let body =
                r#"[{"name":"nextcloud","results":[{"success":false}]},{"name":"a","results":[{"success":true}]}]"#;
            Ok(HttpResponse { status: 200, body: body.as_bytes().to_vec() })
        }
    }

    struct AnySecret;

    impl Secrets for AnySecret {
        fn read(&self, _: &SecretRef) -> Result<String, SecretError> {
            Ok("token".into())
        }
    }

    /// The tiles, and how many tiles were published to the app list.
    struct FixedSource(Mutex<Loaded>, Mutex<usize>);

    impl TileSource for FixedSource {
        fn load(&self) -> Loaded {
            self.0.lock().unwrap().clone()
        }

        fn stamp(&self) -> Vec<Option<(SystemTime, u64)>> {
            vec![None]
        }

        fn publish(&self, loaded: &Loaded, _: bool) {
            *self.1.lock().unwrap() += loaded.tiles.len();
        }
    }

    fn source() -> FixedSource {
        let gatus = WallpaperWidget {
            kind: WidgetKind::Gatus,
            name: "Gatus".into(),
            url: "https://gatus.example.internal".into(),
            language: TileLanguage::En,
            ..WallpaperWidget::default()
        };
        FixedSource(Mutex::new(Loaded { tiles: vec![gatus], error: None }), Mutex::new(0))
    }

    fn read_json(ws: &mut WebSocket<TcpStream>) -> Value {
        loop {
            match ws.read().unwrap() {
                Message::Text(t) => return serde_json::from_str(t.as_str()).unwrap(),
                _ => continue,
            }
        }
    }

    /// Reads messages until one satisfies `want` (at most 50).
    fn read_until(ws: &mut WebSocket<TcpStream>, want: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..50 {
            let v = read_json(ws);
            if want(&v) {
                return v;
            }
        }
        panic!("no such message");
    }

    fn image_text(v: &Value) -> String {
        let image = v["payload"]["image"].as_str().unwrap();
        let body = image.strip_prefix("data:image/svg+xml;charset=utf8,").unwrap();
        let mut bytes = Vec::new();
        let mut it = body.bytes();
        while let Some(b) = it.next() {
            if b == b'%' {
                let hex = [it.next().unwrap(), it.next().unwrap()];
                bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap());
            } else {
                bytes.push(b);
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn the_plugin_registers_draws_its_keys_and_ends_with_the_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let fetch = Arc::new(FakeGatus(AtomicUsize::new(0)));
        let plugin_fetch = Arc::clone(&fetch);
        let tiles = Arc::new(source());
        let plugin_tiles = Arc::clone(&tiles);
        let plugin = std::thread::spawn(move || {
            let launch = Launch { port, uuid: "PLUGIN".into(), register_event: "registerPlugin".into() };
            run(&launch, plugin_fetch, Arc::new(AnySecret), &*plugin_tiles, Lang::En)
        });
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        assert_eq!(read_json(&mut ws), json!({"event": "registerPlugin", "uuid": "PLUGIN"}));

        let appear = json!({"event": "willAppear", "action": "io.github.axelcypher.tessera.tile", "context": "k1",
            "device": "d", "payload": {"settings": {"tile": "Gatus"}, "coordinates": {"column": 0, "row": 0}}});
        ws.send(Message::text(appear.to_string())).unwrap();
        let first = read_until(&mut ws, |v| v["event"] == "setImage");
        assert_eq!(first["context"], "k1");
        let drawn = read_until(&mut ws, |v| v["event"] == "setImage" && image_text(v).contains(">1/2</text>"));
        assert!(image_text(&drawn).contains(">nextcloud</text>"));

        // A long press fetches again and confirms with the check mark.
        let press = |event: &str| {
            json!({"event": event, "action": "io.github.axelcypher.tessera.tile", "context": "k1", "payload": {"settings": {"tile": "Gatus"}}})
                .to_string()
        };
        ws.send(Message::text(press("keyDown"))).unwrap();
        std::thread::sleep(crate::plugin::LONG_PRESS + Duration::from_millis(50));
        ws.send(Message::text(press("keyUp"))).unwrap();
        assert_eq!(read_until(&mut ws, |v| v["event"] == "showOk"), json!({"event": "showOk", "context": "k1"}));
        let start = Instant::now();
        while fetch.0.load(Ordering::SeqCst) < 2 && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(fetch.0.load(Ordering::SeqCst), 2, "fetched again");

        ws.close(None).unwrap();
        // Drain until the close handshake completes.
        while ws.read().is_ok() {}
        assert_eq!(plugin.join().unwrap(), Ok(()));
        assert_eq!(*tiles.1.lock().unwrap(), 1, "the app list was kept with the one tile");
    }

    #[test]
    fn a_missing_application_is_an_error() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let launch = Launch { port, uuid: "u".into(), register_event: "registerPlugin".into() };
        let result = run(&launch, Arc::new(FakeGatus(AtomicUsize::new(0))), Arc::new(AnySecret), &source(), Lang::En);
        assert!(result.unwrap_err().starts_with("cannot connect to the Stream Deck application"));
    }
}

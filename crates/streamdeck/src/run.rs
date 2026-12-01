//! The connection to the Stream Deck application and the plugin's loop.
//!
//! The plugin connects to `ws://127.0.0.1:<port>` (the port from the command line), registers and
//! then waits for events, at most [`POLL`] at a time, so that results of the source, a changed
//! configuration (checked every [`CONFIG_CHECK`]) and the clock (every [`TICK`]) are handled in
//! between. The loop ends when the Stream Deck application closes the connection (it quits or
//! stops the plugin); the application starts the plugin again when needed.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_homelab::{Fetch, Lang, Secrets, TileQuery, TileResult, TileSink, TileThread};
use tungstenite::{Message, WebSocket};

use crate::args::Launch;
use crate::plugin::{Effect, Now, Plugin};
use crate::protocol::{Incoming, Outgoing};
use crate::tiles::TileSource;

/// The longest wait for an event before the other inputs are looked at.
pub const POLL: Duration = Duration::from_millis(50);
/// How often the configuration files are checked for changes.
pub const CONFIG_CHECK: Duration = Duration::from_secs(3);
/// How often the keys are redrawn for texts that change with the time ("since 12 min").
pub const TICK: Duration = Duration::from_secs(15);
/// The longest wait for the connection to the Stream Deck application.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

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
    let mut socket = connect(launch.port)?;
    send(&mut socket, &Outgoing::Register { event: launch.register_event.clone(), uuid: launch.uuid.clone() })?;

    let (tx, rx) = crossbeam_channel::unbounded();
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
    let (mut checked, mut ticked) = (Instant::now(), Instant::now());

    loop {
        match socket.read() {
            Ok(Message::Text(text)) => match Incoming::parse(text.as_str()) {
                Some(event) => apply(&mut socket, &source_thread, plugin.handle(event, Now::current()))?,
                None => tracing::debug!("a message that is not an event ({} bytes)", text.len()),
            },
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => return Ok(()),
            Err(e) => return Err(format!("connection to the Stream Deck application: {e}")),
        }
        for (query, result) in rx.try_iter() {
            apply(&mut socket, &source_thread, plugin.post(query, result, Now::current()))?;
        }
        if checked.elapsed() >= CONFIG_CHECK {
            checked = Instant::now();
            let now = source.stamp();
            if now != stamp {
                stamp = now;
                tracing::info!("the configuration changed");
                let loaded = source.load();
                source.publish(&loaded, german);
                apply(&mut socket, &source_thread, plugin.set_tiles(loaded, Now::current()))?;
            }
        }
        if ticked.elapsed() >= TICK {
            ticked = Instant::now();
            apply(&mut socket, &source_thread, plugin.tick(Now::current()))?;
        }
    }
}

/// Opens the WebSocket connection to the application on 127.0.0.1.
fn connect(port: u16) -> Result<WebSocket<TcpStream>, String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
        .map_err(|e| format!("cannot connect to the Stream Deck application on port {port}: {e}"))?;
    let _ = stream.set_nodelay(true);
    // The handshake is read with a limit too, so that a server that never answers cannot hold
    // the plugin; afterwards reads wait at most `POLL`.
    stream.set_read_timeout(Some(CONNECT_TIMEOUT)).map_err(|e| format!("socket: {e}"))?;
    let (socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}"), stream)
        .map_err(|e| format!("WebSocket handshake with the Stream Deck application: {e}"))?;
    socket.get_ref().set_read_timeout(Some(POLL)).map_err(|e| format!("socket: {e}"))?;
    Ok(socket)
}

fn apply(socket: &mut WebSocket<TcpStream>, source: &TileThread, effects: Vec<Effect>) -> Result<(), String> {
    for effect in effects {
        match effect {
            Effect::Send(message) => send(socket, &message)?,
            Effect::Plan(queries) => source.plan(queries),
            Effect::Refresh(query) => source.refresh(*query),
        }
    }
    Ok(())
}

fn send(socket: &mut WebSocket<TcpStream>, message: &Outgoing) -> Result<(), String> {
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

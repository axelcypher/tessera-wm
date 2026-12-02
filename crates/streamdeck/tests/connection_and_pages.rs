//! Page changes, cost of the key images and the WebSocket loop under awkward framing. Taken over
//! from the independent review of phase 17, attempt 2 (`docs/reviews/phase-17-attempt-2.md`,
//! `review-tests/phase-17-attempt-2/`); the test that documented its finding P17v2-N1 now checks
//! the fix.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout)]

use std::io::Write as _;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tessera_config::secret::SecretRef;
use tessera_config::widget::WallpaperWidget;
use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};
use tessera_homelab::view::{Icon, Metric, TileView, Tone};
use tessera_homelab::{Fetch, Lang, SecretError, Secrets, TileQuery, TileResult, TileSink, TileThread};
use tessera_streamdeck::applist::AppList;
use tessera_streamdeck::args::Launch;
use tessera_streamdeck::key::{message_svg, tile_svg};
use tessera_streamdeck::plugin::{Effect, Now, Plugin};
use tessera_streamdeck::protocol::{GlobalSettingsEvent, Incoming, KeyEvent, KeyPayload, Outgoing};
use tessera_streamdeck::run::run;
use tungstenite::{Message, WebSocket};

const ACTION: &str = "io.github.axelcypher.tessera.tile";

/// The settings of a Gatus key.
fn gatus() -> Value {
    json!({"kind": "gatus", "url": "https://gatus.example.internal", "language": "en"})
}

/// The global settings with the Gatus tile confirmed today.
fn confirmed() -> Value {
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    json!({"tiles": [{"tile": {"kind": "gatus", "url": "https://gatus.example.internal"}, "seen": today}]})
}

/// A plugin with the Gatus tile confirmed on this computer.
fn trusting() -> Plugin {
    let mut p = Plugin::new(Lang::En, "U");
    let global = GlobalSettingsEvent { payload: KeyPayload { settings: confirmed() } };
    p.handle(Incoming::DidReceiveGlobalSettings(global), Now::current());
    p
}

fn key(context: &str, settings: Value) -> KeyEvent {
    KeyEvent { action: ACTION.into(), context: context.into(), payload: KeyPayload { settings } }
}

fn decode(image: &str) -> String {
    let body = image.strip_prefix("data:image/svg+xml;charset=utf8,").expect("data URL prefix");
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

fn images(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Send(Outgoing::SetImage { image, .. }) => Some(decode(image)),
            _ => None,
        })
        .collect()
}

struct AnySecret;

impl Secrets for AnySecret {
    fn read(&self, _: &SecretRef) -> Result<String, SecretError> {
        Ok("token".into())
    }
}

/// Gatus that answers after 400 ms, counting the requests.
struct SlowGatus(AtomicUsize);

impl Fetch for SlowGatus {
    fn fetch(&self, _: &HttpRequest) -> Result<HttpResponse, FetchError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(400));
        let body = r#"[{"name":"a","results":[{"success":true}]},{"name":"b","results":[{"success":false}]}]"#;
        Ok(HttpResponse { status: 200, body: body.as_bytes().to_vec() })
    }
}

#[derive(Default)]
struct Collect(Mutex<Vec<(TileQuery, TileResult)>>);

impl TileSink for Collect {
    fn post(&self, q: TileQuery, r: TileResult) {
        self.0.lock().unwrap().push((q, r));
    }
}

fn wait(cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Carries out the plan and refresh effects like run.rs does.
fn apply(thread: &TileThread, effects: &[Effect]) {
    for e in effects {
        match e {
            Effect::Plan(p) => thread.plan(p.clone()),
            Effect::Refresh(q) => thread.refresh((**q).clone()),
            Effect::Send(_) | Effect::Publish(_) => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// P17v2-N1: the first answer of a tile that arrives while its key is out of view is kept by the
// plugin, as the source counts it as the query's last fetch: back on the page the key shows it
// at once instead of the loading image until the tile's next turn (`refresh`, up to an hour).

#[test]
fn a_first_answer_that_arrives_while_the_key_is_hidden_is_kept() {
    let mut plugin = trusting();
    let fetch = Arc::new(SlowGatus(AtomicUsize::new(0)));
    let sink = Arc::new(Collect::default());
    let thread = TileThread::spawn(
        "review",
        Arc::clone(&fetch) as Arc<dyn Fetch>,
        Arc::new(AnySecret),
        Arc::clone(&sink) as Arc<dyn TileSink>,
        Vec::new(),
        false,
    )
    .unwrap();
    let now = Now::current();
    // The key appears; the source starts the first request.
    let out = plugin.handle(Incoming::WillAppear(key("a", gatus())), now);
    apply(&thread, &out);
    wait(|| fetch.0.load(Ordering::SeqCst) == 1);
    // A folder is opened while the request runs.
    let out = plugin.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
    apply(&thread, &out);
    // The answer arrives while the key is hidden and is handed to the plugin (as run.rs does).
    wait(|| sink.0.lock().unwrap().len() == 1);
    let (q, r) = sink.0.lock().unwrap().remove(0);
    let out = plugin.post(q, r, Now::current());
    assert!(images(&out).is_empty());
    // The folder is closed again.
    let out = plugin.handle(Incoming::WillAppear(key("a", gatus())), Now::current());
    apply(&thread, &out);
    let shown = images(&out);
    std::thread::sleep(Duration::from_millis(600));
    let asked = fetch.0.load(Ordering::SeqCst);
    assert_eq!(asked, 1, "the source does not ask again before the tile's turn");
    assert!(
        shown.first().is_some_and(|svg| svg.contains(">1/2</text>")),
        "the answer that came while the key was hidden is lost: the key shows the loading image \
         until the next turn of the tile: {shown:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Confirmations of the fixes

/// P17-M1: long texts in every place (name, value, tag, list rows, message) are cheap, also with
/// wide and multi-byte characters.
#[test]
fn long_texts_everywhere_are_drawn_quickly() {
    let wide: String = "W\u{1F600}字é".repeat(250_000);
    let m = |v: &str, t: &str| Metric {
        value: v.into(),
        tag: t.into(),
        mini: None,
        tone: Tone::Critical,
        bar: None,
        long: true,
    };
    let start = Instant::now();
    for list in [false, true] {
        let v = TileView {
            icon: Icon::Pulse,
            columns: vec![vec![m(&wide, &wide), m(&wide, &wide), m(&wide, &wide)], vec![m(&wide, "")]],
            list,
            name: wide.clone(),
        };
        for column in [0, 1] {
            let svg = tile_svg(&v, column);
            assert!(svg.len() < 8192, "{}", svg.len());
        }
    }
    let svg = message_svg(&wide, &wide, Tone::Warn);
    assert!(svg.len() < 8192);
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
}

/// P17-N2: every character XML 1.0 forbids stays out; allowed noncharacters may pass.
#[test]
fn no_character_that_xml_forbids_reaches_the_svg() {
    let name: String = ('\u{0}'..='\u{20}').chain(['\u{7F}', '\u{85}', '\u{FFFE}', '\u{FFFF}', 'a']).collect();
    let svg = message_svg(&name, &name, Tone::Muted);
    for c in svg.chars() {
        let ok =
            matches!(c, '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..);
        assert!(ok, "U+{:04X} in the SVG", c as u32);
    }
}

/// Many page changes in a row: one request, and the plugin's result map does not grow beyond
/// the tiles of the configuration.
#[test]
fn rapid_page_changes_ask_once() {
    let mut plugin = trusting();
    let fetch = Arc::new(SlowGatus(AtomicUsize::new(0)));
    let sink = Arc::new(Collect::default());
    let thread = TileThread::spawn(
        "review",
        Arc::clone(&fetch) as Arc<dyn Fetch>,
        Arc::new(AnySecret),
        Arc::clone(&sink) as Arc<dyn TileSink>,
        Vec::new(),
        false,
    )
    .unwrap();
    for i in 0..50 {
        let ctx = format!("k{}", i % 3);
        let out = plugin.handle(Incoming::WillAppear(key(&ctx, gatus())), Now::current());
        apply(&thread, &out);
        let out = plugin.handle(Incoming::WillDisappear(key(&ctx, Value::Null)), Now::current());
        apply(&thread, &out);
    }
    let out = plugin.handle(Incoming::WillAppear(key("k0", gatus())), Now::current());
    apply(&thread, &out);
    wait(|| !sink.0.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(fetch.0.load(Ordering::SeqCst), 1);
    assert_eq!(sink.0.lock().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------------------------
// run.rs: the new reader thread and the pipe

struct NoList;

impl AppList for NoList {
    fn publish(&self, _: &[WallpaperWidget], _: bool) {}
}

struct InstantGatus;

impl Fetch for InstantGatus {
    fn fetch(&self, _: &HttpRequest) -> Result<HttpResponse, FetchError> {
        let body = r#"[{"name":"a","results":[{"success":true}]}]"#;
        Ok(HttpResponse { status: 200, body: body.as_bytes().to_vec() })
    }
}

fn start_plugin(listener: &TcpListener) -> std::thread::JoinHandle<Result<(), String>> {
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let launch = Launch { port, uuid: "U".into(), register_event: "registerPlugin".into() };
        run(&launch, Arc::new(InstantGatus), Arc::new(AnySecret), &NoList, Lang::En)
    })
}

fn accept(listener: &TcpListener) -> (WebSocket<TcpStream>, TcpStream) {
    let (stream, _) = listener.accept().unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut ws = tungstenite::accept(stream.try_clone().unwrap()).unwrap();
    let Some(Message::Text(_)) = next(&mut ws) else { panic!("no registration") };
    let Some(Message::Text(t)) = next(&mut ws) else { panic!("no request for the global settings") };
    assert!(t.as_str().contains("getGlobalSettings"), "{t}");
    let global = json!({"event": "didReceiveGlobalSettings", "payload": {"settings": confirmed()}});
    ws.send(Message::text(global.to_string())).unwrap();
    (ws, stream)
}

fn next(ws: &mut WebSocket<TcpStream>) -> Option<Message> {
    match ws.read() {
        Ok(m) => Some(m),
        Err(tungstenite::Error::Io(e))
            if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
        {
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn finished(plugin: &std::thread::JoinHandle<Result<(), String>>, within: Duration) -> bool {
    let start = Instant::now();
    while !plugin.is_finished() && start.elapsed() < within {
        std::thread::sleep(Duration::from_millis(10));
    }
    plugin.is_finished()
}

/// An unmasked server text frame (payload under 64 KiB).
fn frame(text: &str) -> Vec<u8> {
    let mut f = vec![0x81];
    match u8::try_from(text.len()) {
        Ok(n) if n < 126 => f.push(n),
        _ => {
            f.push(126);
            f.extend_from_slice(&u16::try_from(text.len()).unwrap().to_be_bytes());
        }
    }
    f.extend_from_slice(text.as_bytes());
    f
}

/// Frames that arrive byte by byte, and two frames in one segment, are put together by the pipe.
#[test]
fn frames_split_over_many_reads_and_joined_in_one_read_are_handled() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plugin = start_plugin(&listener);
    let (mut ws, mut raw) = accept(&listener);
    let appear = json!({"event":"willAppear","action":ACTION,"context":"k","payload":{"settings":gatus()}}).to_string();
    let f = frame(&appear);
    for b in &f {
        raw.write_all(&[*b]).unwrap();
        raw.flush().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut seen = 0;
    let start = Instant::now();
    while seen < 2 && start.elapsed() < Duration::from_secs(3) {
        if let Some(Message::Text(t)) = next(&mut ws) {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["event"] == "setImage" {
                seen += 1;
            }
        }
    }
    assert_eq!(seen, 2, "the key split over {} reads is drawn (loading, then the answer)", f.len());
    // Two key events in one write: a press of an unknown key and an unknown event, then a ping.
    let mut both = frame(r#"{"event":"keyUp","action":"x","context":"nope","payload":{}}"#);
    both.extend(frame(r#"{"event":"x"}"#));
    both.extend([0x89, 2, b'h', b'i']);
    raw.write_all(&both).unwrap();
    let mut pong = false;
    let start = Instant::now();
    while !pong && start.elapsed() < Duration::from_secs(3) {
        pong = matches!(next(&mut ws), Some(Message::Pong(p)) if p.as_ref() == b"hi");
    }
    assert!(pong);
    ws.close(None).unwrap();
    assert!(finished(&plugin, Duration::from_secs(3)), "a closing handshake ends the loop");
    assert_eq!(plugin.join().unwrap(), Ok(()));
}

/// A server that closes the connection during the handshake ends the plugin at once with an
/// error (no wait for the full time limit).
#[test]
fn a_connection_closed_during_the_handshake_ends_the_plugin_at_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plugin = start_plugin(&listener);
    let (stream, _) = listener.accept().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    drop(stream);
    assert!(finished(&plugin, Duration::from_secs(2)), "still waiting");
    assert!(plugin.join().unwrap().unwrap_err().contains("handshake"));
}

/// A large message (1 MiB of noise) arrives in many reads and does not disturb the loop.
#[test]
fn a_large_message_passes_through() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plugin = start_plugin(&listener);
    let (mut ws, stream) = accept(&listener);
    ws.send(Message::text("x".repeat(1 << 20))).unwrap();
    ws.send(Message::Ping(b"p".to_vec().into())).unwrap();
    let mut pong = false;
    let start = Instant::now();
    while !pong && start.elapsed() < Duration::from_secs(3) {
        pong = matches!(next(&mut ws), Some(Message::Pong(_)));
    }
    assert!(pong);
    drop(ws);
    stream.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(finished(&plugin, Duration::from_secs(3)));
    let _ = plugin.join().unwrap();
}

//! Review tests of phase 17, attempt 1 (Stream Deck plugin, commit 2822312), written by the
//! independent reviewer. Report: docs/reviews/phase-17-attempt-1.md.
//!
//! Run (Linux or Windows; nothing of the product is changed, the file is only copied in and
//! removed again):
//!
//! ```sh
//! cp review-tests/phase-17-attempt-1/review_p17a1.rs crates/streamdeck/tests/
//! cargo test -p tessera-streamdeck --test review_p17a1 -- --test-threads 1
//! rm crates/streamdeck/tests/review_p17a1.rs
//! ```
//!
//! Tests named `p17_bug_*` fail on purpose on 2822312: each documents a finding of the report
//! (P17-M1: `p17_bug_long_remote_values_are_fitted_in_quadratic_time`; P17-M2:
//! `p17_bug_returning_to_a_page_shows_loading_again`,
//! `p17_bug_a_page_change_during_a_request_runs_a_second_one`,
//! `p17_bug_a_page_change_resets_since_when_a_system_is_down`; P17-N2:
//! `p17_bug_noncharacters_reach_the_svg`). All other tests (12) confirm the behaviour and pass.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout)]

use std::io::Read as _;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use chrono::Utc;
use serde_json::{Value, json};
use tessera_config::Sources;
use tessera_config::credentials::parse_app_list;
use tessera_config::secret::SecretRef;
use tessera_config::widget::{TileLanguage, WallpaperWidget, WidgetKind};
use tessera_homelab::data::{Endpoints, TileData};
use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};
use tessera_homelab::view::{Icon, Metric, TileView, Tone};
use tessera_homelab::{Fetch, Lang, SecretError, Secrets, TileQuery, TileResult, TileSink, TileThread};
use tessera_streamdeck::args::Launch;
use tessera_streamdeck::key::{data_url, message_svg, tile_svg};
use tessera_streamdeck::plugin::{Effect, LONG_PRESS, Now, Plugin};
use tessera_streamdeck::protocol::{Incoming, KeyEvent, KeyPayload, Outgoing, Settings};
use tessera_streamdeck::run::run;
use tessera_streamdeck::tiles::{Loaded, TesseraConfig, TileSource};
use tungstenite::{Message, WebSocket};

// ---------------------------------------------------------------------------------------------
// Helpers

const ACTION: &str = "io.github.axelcypher.tessera.tile";

fn tile(kind: WidgetKind, name: &str, url: &str) -> WallpaperWidget {
    WallpaperWidget { kind, name: name.into(), url: url.into(), language: TileLanguage::En, ..Default::default() }
}

fn key(context: &str, settings: Value) -> KeyEvent {
    KeyEvent { action: ACTION.into(), context: context.into(), payload: KeyPayload { settings } }
}

fn metric(value: &str, tag: &str) -> Metric {
    Metric { value: value.into(), tag: tag.into(), mini: None, tone: Tone::Normal, bar: None, long: false }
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

fn gatus_result(up: u32, total: u32, down: Vec<String>) -> TileResult {
    TileResult {
        data: Ok(TileData::Endpoints(Endpoints { up, total, down, mean_ms: None })),
        at: Utc::now(),
        failing_since: None,
    }
}

/// Every `<` in the SVG opens one of the elements the plugin writes (no markup from text).
fn only_own_elements(svg: &str) {
    for (i, _) in svg.match_indices('<') {
        let rest = &svg[i + 1..];
        let ok = ["svg ", "rect ", "text ", "/text>", "g ", "/g>", "polyline ", "polygon ", "circle ", "/svg>"]
            .iter()
            .any(|p| rest.starts_with(p));
        assert!(ok, "foreign markup at {i}: {}", &svg[i..(i + 40).min(svg.len())]);
    }
    assert_eq!(svg.matches("<text ").count(), svg.matches("</text>").count());
}

// ---------------------------------------------------------------------------------------------
// key.rs: escaping, data URL, cost

#[test]
fn p17_hostile_names_and_values_cannot_break_out_of_the_svg() {
    let hostile = r#"</text><script>alert(1)</script><text x="0">"#;
    let v = TileView {
        icon: Icon::Pulse,
        columns: vec![vec![
            Metric { long: true, ..metric(r#""><image href="x" onerror="alert(1)"/>"#, "&amp;'\"") },
            metric("a&b<c>d", "]]><!--"),
        ]],
        list: false,
        name: hostile.into(),
    };
    for column in [0, 1] {
        let svg = tile_svg(&v, column);
        only_own_elements(&svg);
        assert!(!svg.contains("<script") && !svg.contains("<image") && !svg.contains("<!--"));
    }
    let svg = message_svg(hostile, "<b>bold</b> & \"quoted\"", Tone::Critical);
    only_own_elements(&svg);

    // The same through the plugin: a key whose setting names a tile that is not there shows the
    // name from the key's settings (written by the property inspector or an imported profile).
    let mut p = Plugin::new(Lang::En, Loaded::default());
    let out = p.handle(Incoming::WillAppear(key("a", json!({ "tile": hostile }))), Now::current());
    let svg = &images(&out)[0];
    only_own_elements(svg);
    // Control characters are dropped (not allowed in XML).
    let svg = tile_svg(
        &TileView {
            icon: Icon::Pulse,
            columns: vec![vec![metric("a\u{1}b\u{7f}c", "")]],
            list: false,
            name: "n".into(),
        },
        0,
    );
    assert!(svg.contains(">abc</text>"), "{svg}");
}

/// P17-N2: U+FFFE and U+FFFF are no XML characters either (XML 1.0, production `Char`); a name
/// with one of them (from a remote system: Gatus endpoints, Argo CD, Komodo, crontab-ui) makes
/// the key image an ill-formed document.
#[test]
fn p17_bug_noncharacters_reach_the_svg() {
    let v = TileView {
        icon: Icon::Pulse,
        columns: vec![vec![metric("a\u{FFFF}b", "")]],
        list: false,
        name: "x\u{FFFE}y".into(),
    };
    let svg = tile_svg(&v, 0);
    assert!(!svg.contains('\u{FFFF}') && !svg.contains('\u{FFFE}'), "not well-formed XML: {svg:?}");
}

#[test]
fn p17_data_urls_round_trip_and_use_only_safe_characters() {
    for s in
        ["<text>23 %</text>", "a#b?c&d=e+f g", "ä ö ü ß € 😀 \u{2028}", "100%25 literal", "'single' \"double\"", ""]
    {
        let url = data_url(s);
        let body = url.strip_prefix("data:image/svg+xml;charset=utf8,").unwrap();
        assert!(
            body.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.!~*'()%".contains(&b)),
            "unsafe character in {body}"
        );
        assert_eq!(decode(&url), s);
    }
}

/// P17-M1: the text fitting cuts one character at a time and measures the whole rest each time
/// (quadratic). A Gatus with many endpoints down (an outage) gives one long value
/// (`down.join(", ")`); every draw of every key showing it pays the cost again, also on each tick
/// (15 s), because the image is built before it is compared.
#[test]
fn p17_bug_long_remote_values_are_fitted_in_quadratic_time() {
    let cost = |n: usize| {
        let down: Vec<String> = (0..n).map(|i| format!("service-endpoint-{i:04}")).collect();
        let v = TileView {
            icon: Icon::Pulse,
            columns: vec![vec![
                Metric { tone: Tone::Critical, bar: Some(0.1), ..metric(&format!("1/{}", n + 1), "up") },
                Metric { tone: Tone::Critical, long: true, ..metric(&down.join(", "), "") },
            ]],
            list: false,
            name: "Gatus".into(),
        };
        let start = Instant::now();
        let svg = tile_svg(&v, 0);
        assert!(svg.contains('…'));
        start.elapsed()
    };
    let small = cost(250);
    let large = cost(1000);
    println!("250 endpoints down: {small:?}; 1000 endpoints down: {large:?}");
    // Linear work would grow about 4×; the cut-off loop grows about 16×.
    assert!(large < Duration::from_millis(50), "one key image took {large:?} for 1000 endpoints down");
}

// ---------------------------------------------------------------------------------------------
// protocol.rs: the SDK 2 shapes

#[test]
fn p17_sdk_events_are_read_as_documented() {
    // didReceiveSettings as the Stream Deck application sends it after setSettings of the
    // property inspector.
    let text = json!({
        "action": ACTION, "event": "didReceiveSettings", "context": "ctx", "device": "dev",
        "payload": {"settings": {"tile": "Gatus", "column": 2, "link": ""},
                    "coordinates": {"column": 3, "row": 1}, "isInMultiAction": false}
    })
    .to_string();
    let Some(Incoming::DidReceiveSettings(e)) = Incoming::parse(&text) else { panic!("{text}") };
    assert_eq!(Settings::of(&e.payload.settings), Settings { tile: "Gatus".into(), column: 2, link: String::new() });

    // sendToPlugin from the inspector (context = the key's context).
    let text = json!({"action": ACTION, "event": "sendToPlugin", "context": "ctx", "payload": {"request": "tiles"}})
        .to_string();
    assert!(matches!(Incoming::parse(&text), Some(Incoming::SendToPlugin(_))));

    // Events the plugin does not handle are `Other`, not errors.
    for event in [
        "titleParametersDidChange",
        "propertyInspectorDidAppear",
        "propertyInspectorDidDisappear",
        "deviceDidConnect",
        "deviceDidDisconnect",
        "applicationDidLaunch",
        "didReceiveGlobalSettings",
    ] {
        let text = json!({"event": event, "context": "c", "action": ACTION, "device": "d", "payload": {}}).to_string();
        assert_eq!(Incoming::parse(&text), Some(Incoming::Other), "{event}");
    }
    // Without an event, or a key event without context: no event.
    assert_eq!(Incoming::parse(r#"{"context":"c"}"#), None);
    assert_eq!(Incoming::parse(r#"{"event":"willAppear","action":"a"}"#), None);
    // keyUp without payload still counts (settings empty).
    assert!(matches!(Incoming::parse(r#"{"event":"keyUp","action":"a","context":"c"}"#), Some(Incoming::KeyUp(_))));
}

#[test]
fn p17_outgoing_messages_have_the_sdk_shape() {
    let parse = |m: Outgoing| serde_json::from_str::<Value>(&m.to_json()).unwrap();
    assert_eq!(parse(Outgoing::ShowOk("c".into())), json!({"event": "showOk", "context": "c"}));
    assert_eq!(parse(Outgoing::ShowAlert("c".into())), json!({"event": "showAlert", "context": "c"}));
    assert_eq!(parse(Outgoing::Log("x".into())), json!({"event": "logMessage", "payload": {"message": "x"}}));
    assert_eq!(
        parse(Outgoing::SendToPropertyInspector { action: "a".into(), context: "c".into(), payload: json!({"k": 1}) }),
        json!({"event": "sendToPropertyInspector", "action": "a", "context": "c", "payload": {"k": 1}})
    );
    // A context with quotes is encoded as JSON, not pasted.
    let v = parse(Outgoing::SetImage { context: "a\"b".into(), image: "data:x".into() });
    assert_eq!(v["context"], "a\"b");
}

#[test]
fn p17_command_line_with_info_json_and_unknown_flags() {
    let args = [
        "-port",
        "28196",
        "-pluginUUID",
        "ABC",
        "-registerEvent",
        "registerPlugin",
        "-info",
        r#"{"application":{"language":"de","platform":"windows","version":"6.8.0"},"devices":[]}"#,
        "-unknown",
    ];
    let l = Launch::parse(args.iter().map(|s| (*s).to_owned())).unwrap();
    assert_eq!((l.port, l.uuid.as_str(), l.register_event.as_str()), (28196, "ABC", "registerPlugin"));
}

// ---------------------------------------------------------------------------------------------
// plugin.rs: keys, presses, plan

#[test]
fn p17_presses_links_and_duplicate_names() {
    let tiles = vec![
        tile(WidgetKind::Gatus, "Gatus", "https://gatus-a.example.internal"),
        tile(WidgetKind::Gatus, "Gatus", "https://gatus-b.example.internal"),
    ];
    let mut p = Plugin::new(Lang::En, Loaded { tiles, error: None });
    let t0 = Now::current();
    let out = p.handle(Incoming::WillAppear(key("k", json!({"tile": "Gatus"}))), t0);
    // One query for the first of the two tiles with the same name.
    let plans: Vec<&Vec<TileQuery>> = out
        .iter()
        .filter_map(|e| match e {
            Effect::Plan(q) => Some(q),
            _ => None,
        })
        .collect();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].len(), 1);
    assert!(plans[0][0].url.starts_with("https://gatus-a."), "the first tile counts");

    // An own link with credentials in it is refused; the tile's page is opened instead.
    p.handle(
        Incoming::DidReceiveSettings(key(
            "k",
            json!({"tile": "Gatus", "link": "https://user:pw@evil.example.internal"}),
        )),
        t0,
    );
    p.handle(Incoming::KeyDown(key("k", Value::Null)), t0);
    let out = p.handle(Incoming::KeyUp(key("k", Value::Null)), t0);
    assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl("https://gatus-a.example.internal".into()))]);
    // javascript: and file: links are refused as well.
    for link in ["javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", " "] {
        p.handle(Incoming::DidReceiveSettings(key("k", json!({"tile": "Gatus", "link": link}))), t0);
        let out = p.handle(Incoming::KeyUp(key("k", Value::Null)), t0);
        assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl("https://gatus-a.example.internal".into()))], "{link}");
    }

    // A long press on a key without a tile: the warning triangle, nothing fetched.
    p.handle(Incoming::WillAppear(key("empty", json!({}))), t0);
    p.handle(Incoming::KeyDown(key("empty", Value::Null)), t0);
    let out = p.handle(Incoming::KeyUp(key("empty", Value::Null)), Now { mono: t0.mono + LONG_PRESS * 2, ..t0 });
    assert_eq!(out, vec![Effect::Send(Outgoing::ShowAlert("empty".into()))]);

    // Events of keys the plugin does not know change nothing.
    assert!(p.handle(Incoming::KeyDown(key("ghost", Value::Null)), t0).is_empty());
    assert!(p.handle(Incoming::KeyUp(key("ghost", Value::Null)), t0).is_empty());
    assert!(p.handle(Incoming::WillDisappear(key("ghost", Value::Null)), t0).is_empty());
}

#[test]
fn p17_a_broken_configuration_and_its_repair() {
    let good = Loaded { tiles: vec![tile(WidgetKind::Gatus, "Gatus", "https://gatus.example.internal")], error: None };
    let mut p = Plugin::new(Lang::En, good.clone());
    let now = Now::current();
    p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
    // Broken: nothing is fetched and the key says so.
    let out = p.set_tiles(Loaded { tiles: vec![], error: Some("TOML parse error".into()) }, now);
    assert!(out.contains(&Effect::Plan(vec![])));
    assert!(images(&out)[0].contains("broken"));
    // The same error again is not logged twice.
    let out = p.set_tiles(Loaded { tiles: vec![], error: Some("TOML parse error".into()) }, now);
    assert!(!out.iter().any(|e| matches!(e, Effect::Send(Outgoing::Log(_)))));
    assert!(images(&out).is_empty(), "nothing changed, nothing sent");
    // Repaired: fetched again, the key loads.
    let out = p.set_tiles(good, now);
    assert!(out.iter().any(|e| matches!(e, Effect::Plan(q) if q.len() == 1)));
    assert!(images(&out)[0].contains(">…</text>"));
}

#[test]
fn p17_the_inspector_list_holds_names_only() {
    let mut w = tile(WidgetKind::Kubernetes, "k3s", "https://k3s.example.internal:6443");
    w.token = Some(SecretRef::parse("vault:apps/server/k3s/api-tessera#TOKEN").unwrap());
    let mut p = Plugin::new(Lang::En, Loaded { tiles: vec![w], error: None });
    let out = p.handle(
        Incoming::SendToPlugin(tessera_streamdeck::protocol::InspectorEvent {
            action: ACTION.into(),
            context: "a".into(),
            payload: json!({"request": "tiles"}),
        }),
        Now::current(),
    );
    let text = format!("{out:?}");
    assert!(!text.contains("example.internal") && !text.contains("vault:") && !text.contains("api-tessera"), "{text}");
    // Other requests are ignored.
    let out = p.handle(
        Incoming::SendToPlugin(tessera_streamdeck::protocol::InspectorEvent {
            action: ACTION.into(),
            context: "a".into(),
            payload: json!({"request": "secrets"}),
        }),
        Now::current(),
    );
    assert!(out.is_empty());
}

/// P17-M2: a key that goes out of view (another page, a folder) loses the tile's result; when it
/// comes back, it shows the loading image again and the system is asked again at once, however
/// fresh the last answer was.
#[test]
fn p17_bug_returning_to_a_page_shows_loading_again() {
    let mut p = Plugin::new(
        Lang::En,
        Loaded { tiles: vec![tile(WidgetKind::Gatus, "Gatus", "https://gatus.example.internal")], error: None },
    );
    let now = Now::current();
    p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
    let q = p.plan()[0].clone();
    let out = p.post(q, gatus_result(41, 42, vec!["nextcloud".into()]), now);
    assert!(images(&out)[0].contains(">41/42</text>"));
    // Open a folder and close it again a second later.
    p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
    let later = Now { mono: now.mono + Duration::from_secs(1), ..now };
    let out = p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), later);
    let image = &images(&out)[0];
    assert!(
        image.contains(">41/42</text>"),
        "the answer of a second ago is forgotten: the key shows the loading image again"
    );
}

// ---------------------------------------------------------------------------------------------
// tessera-homelab: TileThread::refresh and replanning

struct SlowGatus {
    calls: AtomicUsize,
    in_flight: AtomicUsize,
    most: AtomicUsize,
}

impl Fetch for SlowGatus {
    fn fetch(&self, _: &HttpRequest) -> Result<HttpResponse, FetchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(400));
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        let body = r#"[{"name":"a","results":[{"success":true}]}]"#;
        Ok(HttpResponse { status: 200, body: body.as_bytes().to_vec() })
    }
}

struct AnySecret;

impl Secrets for AnySecret {
    fn read(&self, _: &SecretRef) -> Result<String, SecretError> {
        Ok("token".into())
    }
}

#[derive(Default)]
struct Count(Mutex<usize>);

impl TileSink for Count {
    fn post(&self, _: TileQuery, _: TileResult) {
        *self.0.lock().unwrap() += 1;
    }
}

fn wait(cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn p17_refresh_never_runs_two_requests_of_one_tile() {
    let q = TileQuery::of(&tile(WidgetKind::Gatus, "Gatus", "https://gatus.example.internal")).unwrap();
    let fetch =
        Arc::new(SlowGatus { calls: AtomicUsize::new(0), in_flight: AtomicUsize::new(0), most: AtomicUsize::new(0) });
    let sink = Arc::new(Count::default());
    let thread = TileThread::spawn(
        "review",
        Arc::clone(&fetch) as Arc<dyn Fetch>,
        Arc::new(AnySecret),
        Arc::clone(&sink) as Arc<dyn TileSink>,
        vec![q.clone()],
        false,
    )
    .unwrap();
    wait(|| fetch.in_flight.load(Ordering::SeqCst) == 1);
    // Long presses while the request runs: ignored.
    for _ in 0..5 {
        thread.refresh(q.clone());
    }
    wait(|| *sink.0.lock().unwrap() == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(fetch.most.load(Ordering::SeqCst), 1);
    assert_eq!(fetch.calls.load(Ordering::SeqCst), 1, "refreshes during the request are dropped");
    // Paused: a refresh waits for the resume.
    thread.pause(true);
    thread.refresh(q.clone());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(fetch.calls.load(Ordering::SeqCst), 1);
    thread.pause(false);
    wait(|| fetch.calls.load(Ordering::SeqCst) == 2);
    assert_eq!(fetch.calls.load(Ordering::SeqCst), 2);
}

/// P17-M2 (second part): the plugin replans on every page change. A tile that leaves the plan
/// while its request runs and comes back gets a second request at the same time, although
/// docs/streamdeck.md promises "never two requests of the same tile at the same time".
#[test]
fn p17_bug_a_page_change_during_a_request_runs_a_second_one() {
    let q = TileQuery::of(&tile(WidgetKind::Gatus, "Gatus", "https://gatus.example.internal")).unwrap();
    let fetch =
        Arc::new(SlowGatus { calls: AtomicUsize::new(0), in_flight: AtomicUsize::new(0), most: AtomicUsize::new(0) });
    let thread = TileThread::spawn(
        "review",
        Arc::clone(&fetch) as Arc<dyn Fetch>,
        Arc::new(AnySecret),
        Arc::new(Count::default()),
        vec![q.clone()],
        false,
    )
    .unwrap();
    wait(|| fetch.in_flight.load(Ordering::SeqCst) == 1);
    // willDisappear, then willAppear (back from a folder).
    thread.plan(vec![]);
    thread.plan(vec![q]);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(fetch.most.load(Ordering::SeqCst), 1, "two requests of the same tile at the same time");
}

struct Down;

impl Fetch for Down {
    fn fetch(&self, _: &HttpRequest) -> Result<HttpResponse, FetchError> {
        Err(FetchError::Unreachable("timeout".into()))
    }
}

#[derive(Default)]
struct Keep(Mutex<Vec<TileResult>>);

impl TileSink for Keep {
    fn post(&self, _: TileQuery, result: TileResult) {
        self.0.lock().unwrap().push(result);
    }
}

/// P17-M2 (third part): "since 12 min" on a key whose system is down starts again at 0 after
/// every page change: leaving the plan forgets since when the fetches fail.
#[test]
fn p17_bug_a_page_change_resets_since_when_a_system_is_down() {
    let q = TileQuery::of(&tile(WidgetKind::Gatus, "Gatus", "https://gatus.example.internal")).unwrap();
    let sink = Arc::new(Keep::default());
    let thread = TileThread::spawn(
        "review",
        Arc::new(Down),
        Arc::new(AnySecret),
        Arc::clone(&sink) as Arc<dyn TileSink>,
        vec![q.clone()],
        false,
    )
    .unwrap();
    wait(|| sink.0.lock().unwrap().len() == 1);
    let first = sink.0.lock().unwrap()[0].failing_since.unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    thread.plan(vec![]);
    thread.plan(vec![q]);
    wait(|| sink.0.lock().unwrap().len() == 2);
    let second = sink.0.lock().unwrap()[1].failing_since.unwrap();
    assert_eq!(second, first, "failing since {first}, after the page change since {second}");
}

// ---------------------------------------------------------------------------------------------
// tiles.rs: the app list for Castellan

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-p17-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn p17_app_list_has_every_offered_tile_is_written_on_change_only_and_kept_on_errors() {
    let dir = temp_dir("applist");
    let user = dir.join("tessera.toml");
    let list = dir.join("credentials").join("tessera-streamdeck.json");
    let config =
        TesseraConfig::with(Sources { machine_defaults: None, user: user.clone(), policy: None }, Some(list.clone()));
    std::fs::write(
        &user,
        r#"
[wallpaper]
enabled = false

[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"
enabled = false

[[wallpaper.widgets]]
kind = "backup-ui"
url = "https://backup.example.internal"

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"
url = "https://k3s.example.internal:6443"
token = "vault:apps/server/team/api-tessera#TOKEN"

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s-b"
url = "https://k3s-b.example.internal:6443"
token = "vault:apps/server/Team/api-tessera#TOKEN"

[[wallpaper.widgets]]
kind = "glances"
url = "http://docker.example.internal:61208"
token = "credman:my-own-entry"
"#,
    )
    .unwrap();
    let loaded = config.load();
    assert_eq!(loaded.error, None);
    assert_eq!(loaded.tiles.len(), 5, "every status tile, enabled or not, wallpaper on or off");
    config.publish(&loaded, false);
    let bytes = std::fs::read(&list).unwrap();
    let parsed = parse_app_list(&bytes).unwrap();
    assert_eq!((parsed.app.as_str(), parsed.display_name.as_str()), ("tessera-streamdeck", "Tessera Stream Deck"));
    let targets: Vec<&str> = parsed.credentials.iter().map(|e| e.target.as_str()).collect();
    assert_eq!(
        targets,
        [
            "apps/server/argocd/api-tessera/TOKEN",
            "apps/server/backup-ui/api-tessera/PASSWORD",
            "apps/server/backup-ui/api-tessera/USERNAME",
        ],
        "conflicting case pair, credman: name and the update token left out"
    );
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("example.internal"), "no addresses in the list");

    // Unchanged content: the file is not touched (same modification time).
    let modified = std::fs::metadata(&list).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    config.publish(&config.load(), false);
    assert_eq!(std::fs::metadata(&list).unwrap().modified().unwrap(), modified);

    // A broken file: the list stays as it is, and the stamp changes.
    let before = config.stamp();
    std::fs::write(&user, "[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\n").unwrap();
    assert_ne!(config.stamp(), before);
    let broken = config.load();
    assert!(broken.error.is_some());
    config.publish(&broken, false);
    assert_eq!(std::fs::read(&list).unwrap(), bytes);

    // No user file at all (Tessera never set up): no error, no tiles, an empty list.
    std::fs::remove_file(&user).unwrap();
    let none = config.load();
    assert_eq!((none.error.as_deref(), none.tiles.len()), (None, 0));
    config.publish(&none, false);
    assert!(parse_app_list(&std::fs::read(&list).unwrap()).unwrap().credentials.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------
// run.rs: the connection

struct Fixed(Loaded);

impl TileSource for Fixed {
    fn load(&self) -> Loaded {
        self.0.clone()
    }
    fn stamp(&self) -> Vec<Option<(SystemTime, u64)>> {
        vec![None]
    }
    fn publish(&self, _: &Loaded, _: bool) {}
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
        let source =
            Fixed(Loaded { tiles: vec![tile(WidgetKind::Gatus, "Gatus", "https://g.example.internal")], error: None });
        run(&launch, Arc::new(InstantGatus), Arc::new(AnySecret), &source, Lang::En)
    })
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

#[test]
fn p17_the_loop_survives_noise_answers_pings_is_quiet_when_idle_and_ends_when_dropped() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plugin = start_plugin(&listener);
    let (stream, _) = listener.accept().unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut ws = tungstenite::accept(stream.try_clone().unwrap()).unwrap();
    let Some(Message::Text(t)) = next(&mut ws) else { panic!("no registration") };
    assert_eq!(serde_json::from_str::<Value>(t.as_str()).unwrap(), json!({"event": "registerPlugin", "uuid": "U"}));

    // Idle (no key): nothing is sent for a second.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        assert!(next(&mut ws).is_none(), "an idle plugin sent something");
    }

    // Noise: binary, not JSON, JSON without event, an unknown event; then a ping.
    ws.send(Message::binary(vec![1, 2, 3])).unwrap();
    ws.send(Message::text("not json")).unwrap();
    ws.send(Message::text("{\"x\":1}")).unwrap();
    ws.send(Message::text(json!({"event": "deviceDidConnect", "device": "d"}).to_string())).unwrap();
    ws.send(Message::Ping(b"hi".to_vec().into())).unwrap();
    let mut pong = false;
    let start = Instant::now();
    while !pong && start.elapsed() < Duration::from_secs(3) {
        pong = matches!(next(&mut ws), Some(Message::Pong(p)) if p.as_ref() == b"hi");
    }
    assert!(pong, "the ping is answered");

    // A key still works afterwards.
    let appear = json!({"event": "willAppear", "action": ACTION, "context": "k", "device": "d",
        "payload": {"settings": {"tile": "Gatus"}}});
    ws.send(Message::text(appear.to_string())).unwrap();
    let mut images = 0;
    let start = Instant::now();
    while images < 2 && start.elapsed() < Duration::from_secs(3) {
        if let Some(Message::Text(t)) = next(&mut ws) {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["event"] == "setImage" {
                images += 1;
            }
        }
    }
    assert_eq!(images, 2, "loading, then the answer");

    // The application dies (no closing handshake): the loop ends.
    drop(ws);
    stream.shutdown(std::net::Shutdown::Both).unwrap();
    drop(stream);
    let start = Instant::now();
    while !plugin.is_finished() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(plugin.is_finished(), "the plugin keeps running without its application");
    let _ = plugin.join().unwrap();
}

#[test]
fn p17_a_server_that_never_answers_the_handshake_does_not_hold_the_plugin() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plugin = start_plugin(&listener);
    let (mut stream, _) = listener.accept().unwrap();
    // Read the request, answer nothing.
    stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let mut buf = [0u8; 1024];
    let _ = stream.read(&mut buf);
    let start = Instant::now();
    while !plugin.is_finished() && start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(plugin.is_finished(), "still waiting after 8 s");
    let result = plugin.join().unwrap();
    assert!(result.unwrap_err().contains("handshake"));
}

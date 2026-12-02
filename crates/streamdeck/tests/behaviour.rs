//! Behaviour of the plugin as a whole: escaping and cost of the key images, the SDK 2 shapes,
//! keys and presses, keys set up wrong, the tile source over page changes, the app list for
//! Castellan and the WebSocket loop. Taken over from the independent review of phase 17, attempt 1
//! (`docs/reviews/phase-17-attempt-1.md`, `review-tests/phase-17-attempt-1/`); the tests that
//! documented its findings P17-M1, P17-M2 and P17-N2 now check their fixes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout)]

use std::io::Read as _;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use serde_json::{Value, json};
use tessera_config::credentials::parse_app_list;
use tessera_config::secret::SecretRef;
use tessera_config::widget::{WallpaperWidget, WidgetKind};
use tessera_homelab::data::{Endpoints, TileData};
use tessera_homelab::fetch::{FetchError, HttpRequest, HttpResponse};
use tessera_homelab::view::{Icon, Metric, TileView, Tone};
use tessera_homelab::{Fetch, Lang, SecretError, Secrets, TileQuery, TileResult, TileSink, TileThread};
use tessera_streamdeck::applist::{AppList, CastellanList};
use tessera_streamdeck::args::Launch;
use tessera_streamdeck::key::{data_url, message_svg, tile_svg};
use tessera_streamdeck::plugin::{Effect, LONG_PRESS, Now, Plugin};
use tessera_streamdeck::protocol::{
    GlobalSettingsEvent, Incoming, InspectorEvent, KeyEvent, KeyPayload, Outgoing, Settings,
};
use tessera_streamdeck::run::run;
use tessera_streamdeck::setup;
use tungstenite::{Message, WebSocket};

// ---------------------------------------------------------------------------------------------
// Helpers

const ACTION: &str = "io.github.axelcypher.tessera.tile";

/// The settings of a Gatus key at `url`.
fn gatus_at(url: &str) -> Value {
    json!({"kind": "gatus", "url": url, "language": "en"})
}

fn gatus() -> Value {
    gatus_at("https://gatus.example.internal")
}

fn plans(effects: &[Effect]) -> Vec<&Vec<TileQuery>> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Plan(q) => Some(q),
            _ => None,
        })
        .collect()
}

fn today() -> String {
    chrono::Local::now().date_naive().format("%Y-%m-%d").to_string()
}

/// The global settings with `tiles` confirmed today.
fn confirmed(tiles: &[Value]) -> Incoming {
    let tiles: Vec<Value> = tiles.iter().map(|t| json!({"tile": t, "seen": today()})).collect();
    Incoming::DidReceiveGlobalSettings(GlobalSettingsEvent {
        payload: KeyPayload { settings: json!({ "tiles": tiles }) },
    })
}

/// A plugin with `tiles` confirmed on this computer.
fn trusting(tiles: &[Value]) -> Plugin {
    let mut p = Plugin::new(Lang::En, "U");
    p.handle(confirmed(tiles), Now::current());
    p
}

fn inspector(payload: Value) -> Incoming {
    inspector_of("a", payload)
}

fn inspector_of(context: &str, payload: Value) -> Incoming {
    Incoming::SendToPlugin(InspectorEvent { action: ACTION.into(), context: context.into(), payload })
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
fn hostile_names_and_values_cannot_break_out_of_the_svg() {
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

    // The same through the plugin: a key set up without an address shows the name from its
    // settings (written by the property inspector or an imported profile).
    let mut p = Plugin::new(Lang::En, "U");
    let out = p.handle(Incoming::WillAppear(key("a", json!({ "kind": "gatus", "name": hostile }))), Now::current());
    let svg = &images(&out)[0];
    only_own_elements(svg);
    let out = p.handle(Incoming::DidReceiveSettings(key("a", json!({ "kind": hostile }))), Now::current());
    only_own_elements(&images(&out)[0]);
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
/// with one of them (from a remote system: Gatus endpoints, Argo CD, Komodo, crontab-ui) would
/// make the key image an ill-formed document, so they are left out.
#[test]
fn noncharacters_never_reach_the_svg() {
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
fn data_urls_round_trip_and_use_only_safe_characters() {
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

/// P17-M1: the text fitting cuts one character at a time and measures the whole rest each time.
/// A Gatus with many endpoints down (an outage) gives one long value (`down.join(", ")`), which
/// is clipped before it is fitted, so a key image stays cheap however long the value is.
#[test]
fn long_remote_values_are_drawn_quickly() {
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
    // Without the clip the cut-off loop grew about 16× from 250 to 1000 endpoints.
    assert!(large < Duration::from_millis(50), "one key image took {large:?} for 1000 endpoints down");
}

// ---------------------------------------------------------------------------------------------
// protocol.rs: the SDK 2 shapes

#[test]
fn sdk_events_are_read_as_documented() {
    // didReceiveSettings as the Stream Deck application sends it after setSettings of the
    // property inspector.
    let text = json!({
        "action": ACTION, "event": "didReceiveSettings", "context": "ctx", "device": "dev",
        "payload": {"settings": {"kind": "gatus", "url": "https://g.example.internal", "column": 2, "link": ""},
                    "coordinates": {"column": 3, "row": 1}, "isInMultiAction": false}
    })
    .to_string();
    let Some(Incoming::DidReceiveSettings(e)) = Incoming::parse(&text) else { panic!("{text}") };
    let settings = Settings::of(&e.payload.settings);
    assert_eq!(
        (settings.kind.as_str(), settings.url.as_str(), settings.column, settings.link.as_str()),
        ("gatus", "https://g.example.internal", 2, "")
    );

    // sendToPlugin from the inspector (context = the key's context).
    let text = json!({"action": ACTION, "event": "sendToPlugin", "context": "ctx", "payload": {"request": "check"}})
        .to_string();
    assert!(matches!(Incoming::parse(&text), Some(Incoming::SendToPlugin(_))));

    // didReceiveGlobalSettings after getGlobalSettings (context = the plugin's UUID).
    let text = json!({"event": "didReceiveGlobalSettings", "context": "U", "payload": {"settings": {"tiles": []}}})
        .to_string();
    let Some(Incoming::DidReceiveGlobalSettings(e)) = Incoming::parse(&text) else { panic!("{text}") };
    assert_eq!(e.payload.settings, json!({"tiles": []}));

    // Events the plugin does not handle are `Other`, not errors.
    for event in [
        "titleParametersDidChange",
        "propertyInspectorDidAppear",
        "propertyInspectorDidDisappear",
        "deviceDidConnect",
        "deviceDidDisconnect",
        "applicationDidLaunch",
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
fn outgoing_messages_have_the_sdk_shape() {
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
fn command_line_with_info_json_and_unknown_flags() {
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
fn presses_links_and_keys_that_share_a_tile() {
    let a = "https://gatus-a.example.internal";
    let mut p = trusting(&[gatus_at(a), gatus_at("https://gatus-b.example.internal")]);
    let t0 = Now::current();
    let out = p.handle(Incoming::WillAppear(key("k", gatus_at(a))), t0);
    assert_eq!(plans(&out).len(), 1);
    assert!(plans(&out)[0][0].url.starts_with("https://gatus-a."));
    // A second key with the same tile is not fetched twice; one with another address is.
    let out = p.handle(Incoming::WillAppear(key("k2", gatus_at(&format!(" {a} ")))), t0);
    assert!(plans(&out).is_empty(), "the same tile, the same query");
    let out = p.handle(Incoming::WillAppear(key("k3", gatus_at("https://gatus-b.example.internal"))), t0);
    assert_eq!(plans(&out)[0].len(), 2);

    // An own link with credentials in it is refused; the tile's page is opened instead.
    let with_link = |link: &str| json!({"kind": "gatus", "url": a, "link": link});
    p.handle(Incoming::DidReceiveSettings(key("k", with_link("https://user:pw@evil.example.internal"))), t0);
    p.handle(Incoming::KeyDown(key("k", Value::Null)), t0);
    let out = p.handle(Incoming::KeyUp(key("k", Value::Null)), t0);
    assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl(a.into()))]);
    // javascript: and file: links are refused as well.
    for link in ["javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", " "] {
        p.handle(Incoming::DidReceiveSettings(key("k", with_link(link))), t0);
        let out = p.handle(Incoming::KeyUp(key("k", Value::Null)), t0);
        assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl(a.into()))], "{link}");
    }
    // A good own link wins.
    p.handle(Incoming::DidReceiveSettings(key("k", with_link("https://status.example.internal/page"))), t0);
    let out = p.handle(Incoming::KeyUp(key("k", Value::Null)), t0);
    assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl("https://status.example.internal/page".into()))]);

    // A long press on a key without a tile: the warning triangle, nothing fetched.
    p.handle(Incoming::WillAppear(key("empty", json!({}))), t0);
    p.handle(Incoming::KeyDown(key("empty", Value::Null)), t0);
    let out = p.handle(Incoming::KeyUp(key("empty", Value::Null)), Now { mono: t0.mono + LONG_PRESS * 2, ..t0 });
    assert_eq!(out, vec![Effect::Send(Outgoing::ShowAlert("empty".into()))]);
    // A short press on a Kubernetes key without an own link: no page to open.
    let k8s = json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": "k3s"});
    p.handle(Incoming::WillAppear(key("k8s", k8s)), t0);
    let out = p.handle(Incoming::KeyUp(key("k8s", Value::Null)), t0);
    assert_eq!(out, vec![Effect::Send(Outgoing::ShowAlert("k8s".into()))]);

    // Events of keys the plugin does not know change nothing.
    assert!(p.handle(Incoming::KeyDown(key("ghost", Value::Null)), t0).is_empty());
    assert!(p.handle(Incoming::KeyUp(key("ghost", Value::Null)), t0).is_empty());
    assert!(p.handle(Incoming::WillDisappear(key("ghost", Value::Null)), t0).is_empty());
}

#[test]
fn a_key_set_up_wrong_and_its_repair() {
    let mut p =
        trusting(&[json!({"kind": "gatus", "url": "https://gatus.example.internal", "token": "credman:my-gatus"})]);
    let now = Now::current();
    // A token itself instead of a reference: nothing is fetched and the key says so.
    let plain = json!({"kind": "gatus", "url": "https://gatus.example.internal", "token": "abc123"});
    let out = p.handle(Incoming::WillAppear(key("a", plain.clone())), now);
    assert!(plans(&out).is_empty());
    assert!(images(&out)[0].contains(">invalid credential</text>"), "{:?}", images(&out));
    assert!(!format!("{out:?}").contains("abc123"), "the value is never shown");
    // The same settings again: nothing changed, nothing sent.
    let out = p.handle(Incoming::DidReceiveSettings(key("a", plain)), now);
    assert!(out.is_empty(), "{out:?}");
    // Repaired: fetched, the key loads.
    let fixed = json!({"kind": "gatus", "url": "https://gatus.example.internal", "token": "credman:my-gatus"});
    let out = p.handle(Incoming::DidReceiveSettings(key("a", fixed)), now);
    assert!(out.iter().any(|e| matches!(e, Effect::Plan(q) if q.len() == 1)));
    assert!(images(&out)[0].contains(">…</text>"));
    // Changed to another kind without an address: dropped from the plan.
    let out = p.handle(Incoming::DidReceiveSettings(key("a", json!({"kind": "komodo"}))), now);
    assert!(out.contains(&Effect::Plan(vec![])));
    assert!(images(&out)[0].contains(">no address</text>"));
}

#[test]
fn the_settings_page_learns_names_and_entries_never_values() {
    let settings = json!({"kind": "kubernetes", "name": "k3s", "url": "https://k3s.example.internal:6443/x?y=z",
        "token": "vault:apps/server/k3s/api-tessera#TOKEN"});
    let mut p = trusting(std::slice::from_ref(&settings));
    let out = p.handle(inspector(json!({"request": "check", "settings": settings})), Now::current());
    let [Effect::Send(Outgoing::SendToPropertyInspector { action, context, payload })] = out.as_slice() else {
        panic!("{out:?}")
    };
    assert_eq!((action.as_str(), context.as_str()), (ACTION, "a"));
    let keys: Vec<&str> = payload.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["confirmed", "entries", "field", "hints", "host", "lang", "name", "problem", "sends"]);
    assert_eq!(payload["sends"], json!(["vault:apps/server/k3s/api-tessera#TOKEN"]), "references only");
    assert_eq!(payload["name"], "k3s");
    assert_eq!(payload["confirmed"], true);
    assert_eq!(payload["host"], "k3s.example.internal:6443", "only the host, for the confirmation");
    let text = payload.to_string();
    assert!(!text.contains("https://") && !text.contains("y=z") && !text.contains("/x"), "{payload}");
    // A key set up wrong learns what is wrong, never the value it typed.
    let out = p.handle(
        inspector(json!({"request": "check", "settings": {"kind": "argocd", "url": "https://a.example.internal",
            "token": "s3cret-value"}})),
        Now::current(),
    );
    let text = format!("{out:?}");
    assert!(text.contains("\"field\": String(\"token\")") && !text.contains("s3cret-value"), "{text}");
    // Other requests are ignored.
    for request in [json!({"request": "secrets"}), json!({"request": "tiles"}), json!({"check": true}), json!("x")] {
        assert!(p.handle(inspector(request.clone()), Now::current()).is_empty(), "{request}");
    }
}

/// P17-M2: a key that goes out of view (another page, a folder) and comes back shows the tile's
/// last answer at once instead of the loading image.
#[test]
fn returning_to_a_page_shows_the_last_answer() {
    let mut p = trusting(&[gatus()]);
    let now = Now::current();
    p.handle(Incoming::WillAppear(key("a", gatus())), now);
    let q = p.plan()[0].clone();
    let out = p.post(q, gatus_result(41, 42, vec!["nextcloud".into()]), now);
    assert!(images(&out)[0].contains(">41/42</text>"));
    // Open a folder and close it again a second later.
    p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
    let later = Now { mono: now.mono + Duration::from_secs(1), ..now };
    let out = p.handle(Incoming::WillAppear(key("a", gatus())), later);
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
fn refresh_never_runs_two_requests_of_one_tile() {
    let q = TileQuery::of(&setup::tile(&Settings::of(&gatus())).unwrap()).unwrap();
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
/// while its request runs and comes back gets no second request at the same time, as
/// docs/streamdeck.md promises ("never two requests of the same tile at the same time").
#[test]
fn a_page_change_during_a_request_runs_no_second_one() {
    let q = TileQuery::of(&setup::tile(&Settings::of(&gatus())).unwrap()).unwrap();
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

/// P17-M2 (third part): "since 12 min" on a key whose system is down goes on after a page
/// change: leaving the plan for a while keeps since when the fetches fail. The query comes back
/// at its usual turn; the long press asks at once, which the test uses to get the next answer.
#[test]
fn a_page_change_keeps_since_when_a_system_is_down() {
    let q = TileQuery::of(&setup::tile(&Settings::of(&gatus())).unwrap()).unwrap();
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
    thread.plan(vec![q.clone()]);
    thread.refresh(q);
    wait(|| sink.0.lock().unwrap().len() == 2);
    let second = sink.0.lock().unwrap()[1].failing_since.unwrap();
    assert_eq!(second, first, "failing since {first}, after the page change since {second}");
}

// ---------------------------------------------------------------------------------------------
// known.rs and applist.rs: the app list for Castellan

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-streamdeck-behaviour-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The tiles of the last `Publish` effect.
fn published(effects: &[Effect]) -> Option<Vec<WallpaperWidget>> {
    effects.iter().rev().find_map(|e| match e {
        Effect::Publish(tiles) => Some(tiles.clone()),
        _ => None,
    })
}

fn global(settings: Value) -> Incoming {
    Incoming::DidReceiveGlobalSettings(GlobalSettingsEvent { payload: KeyPayload { settings } })
}

#[test]
fn app_list_has_the_tiles_confirmed_here_and_is_written_on_change_only() {
    let dir = temp_dir("applist");
    let path = dir.join("credentials").join("tessera-streamdeck.json");
    let list = CastellanList::at(path.clone());
    let mut p = Plugin::new(Lang::En, "U");
    let now = Now::current();
    let keys = [
        json!({"kind": "backup-ui", "url": "https://backup.example.internal", "column": 2, "link": "https://x.example.internal"}),
        json!({"kind": "kubernetes", "name": "k3s", "url": "https://k3s.example.internal:6443",
            "token": "vault:apps/server/team/api-tessera#TOKEN"}),
        json!({"kind": "kubernetes", "name": "k3s-b", "url": "https://k3s-b.example.internal:6443",
            "token": "vault:apps/server/Team/api-tessera#TOKEN"}),
        json!({"kind": "glances", "url": "http://docker.example.internal:61208", "token": "credman:my-own-entry"}),
        json!({"kind": "gatus", "url": "https://gatus.example.internal", "token": "plain-value"}),
    ];
    // Keys before the stored tiles arrive: nothing is stored or published yet.
    for (i, settings) in keys.iter().enumerate() {
        let out = p.handle(Incoming::WillAppear(key(&format!("k{i}"), settings.clone())), now);
        assert!(published(&out).is_none(), "nothing published before the stored tiles are read");
        assert!(!out.iter().any(|e| matches!(e, Effect::Send(Outgoing::SetGlobalSettings { .. }))));
    }
    // The stored tiles arrive: Argo CD of 2026-01-01 is older than a month and forgotten; the keys
    // are not confirmed, so the list is empty.
    let stored = json!({"tiles": [{"tile": {"kind": "argocd", "url": "https://argocd.example.internal"}, "seen": "2026-01-01"}]});
    let out = p.handle(global(stored), now);
    assert!(out.iter().any(
        |e| matches!(e, Effect::Send(Outgoing::SetGlobalSettings { settings, .. }) if settings["tiles"] == json!([]))
    ));
    assert_eq!(published(&out), Some(vec![]));
    // Each key confirmed on its settings page; the one set up wrong cannot be.
    let mut tiles = Vec::new();
    for (i, settings) in keys.iter().enumerate() {
        let request = json!({"request": "check", "settings": settings, "confirm": true});
        let out = p.handle(inspector_of(&format!("k{i}"), request), now);
        if let Some(Effect::Send(Outgoing::SetGlobalSettings { settings, .. })) =
            out.iter().find(|e| matches!(e, Effect::Send(Outgoing::SetGlobalSettings { .. })))
        {
            let text = settings.to_string();
            assert!(!text.contains("plain-value") && !text.contains("column") && !text.contains("x.example"), "{text}");
        }
        if let Some(t) = published(&out) {
            tiles = t;
        }
    }
    let mut kinds: Vec<WidgetKind> = tiles.iter().map(|t| t.kind).collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(kinds, [WidgetKind::BackupUi, WidgetKind::Glances, WidgetKind::Kubernetes, WidgetKind::Kubernetes]);
    list.publish(&tiles, false);
    let bytes = std::fs::read(&path).unwrap();
    let parsed = parse_app_list(&bytes).unwrap();
    assert_eq!((parsed.app.as_str(), parsed.display_name.as_str()), ("tessera-streamdeck", "Tessera Stream Deck"));
    let targets: Vec<&str> = parsed.credentials.iter().map(|e| e.target.as_str()).collect();
    assert_eq!(
        targets,
        ["apps/server/backup-ui/api-tessera/PASSWORD", "apps/server/backup-ui/api-tessera/USERNAME"],
        "conflicting case pair, credman: name and the update token left out"
    );
    assert!(!String::from_utf8(bytes).unwrap().contains("example.internal"), "no addresses in the list");

    // Unchanged content: the file is not touched (same modification time).
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    list.publish(&tiles, false);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);

    // A key whose settings change to a tile not confirmed here: not stored, not published.
    let out = p.handle(Incoming::DidReceiveSettings(key("k4", gatus())), now);
    assert!(published(&out).is_none());
    assert!(!out.iter().any(|e| matches!(e, Effect::Send(Outgoing::SetGlobalSettings { .. }))));

    // No tiles at all: an empty list.
    list.publish(&[], false);
    assert!(parse_app_list(&std::fs::read(&path).unwrap()).unwrap().credentials.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------
// run.rs: the connection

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
fn the_loop_survives_noise_answers_pings_is_quiet_when_idle_and_ends_when_dropped() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let plugin = start_plugin(&listener);
    let (stream, _) = listener.accept().unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut ws = tungstenite::accept(stream.try_clone().unwrap()).unwrap();
    let Some(Message::Text(t)) = next(&mut ws) else { panic!("no registration") };
    assert_eq!(serde_json::from_str::<Value>(t.as_str()).unwrap(), json!({"event": "registerPlugin", "uuid": "U"}));
    let Some(Message::Text(t)) = next(&mut ws) else { panic!("no request for the global settings") };
    assert_eq!(
        serde_json::from_str::<Value>(t.as_str()).unwrap(),
        json!({"event": "getGlobalSettings", "context": "U"})
    );
    // The key's tile is confirmed on this computer (stored exactly so: nothing to store again).
    let global = json!({"event": "didReceiveGlobalSettings", "context": "U", "payload": {"settings": {"tiles": [
        {"tile": {"kind": "gatus", "url": "https://g.example.internal"}, "seen": today()}]}}});
    ws.send(Message::text(global.to_string())).unwrap();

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
        "payload": {"settings": gatus_at("https://g.example.internal")}});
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
fn a_server_that_never_answers_the_handshake_does_not_hold_the_plugin() {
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

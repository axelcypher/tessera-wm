//! The Razer backend against a mock Chroma SDK REST service.

use std::time::Duration;

use serde_json::{Value, json};

use super::support::*;
use crate::color::to_bgr;
use crate::{ConnectionState, DeviceManager};

const T: Duration = WAIT;

/// The session server (a different port, like the real SDK) and the SDK endpoint returning `uri`.
fn chroma(uri: impl Fn(u16) -> String + Send + Sync + 'static) -> (HttpMock, HttpMock) {
    let session = HttpMock::start(|r| match (r.method.as_str(), r.path.as_str()) {
        ("PUT", "/chromasdk/heartbeat") => (200, r#"{"tick":7}"#.into()),
        ("PUT", "/chromasdk/mouse") => (200, r#"{"result":1167}"#.into()),
        ("PUT", _) | ("DELETE", "/chromasdk") => (200, r#"{"result":0}"#.into()),
        _ => (404, String::new()),
    });
    let port = session.port();
    let sdk = HttpMock::start(move |r| match (r.method.as_str(), r.path.as_str()) {
        ("POST", "/razer/chromasdkapp") => (200, format!(r#"{{"sessionid":42,"uri":"{}"}}"#, uri(port))),
        _ => (404, String::new()),
    });
    (sdk, session)
}

fn razer_manager(sdk_port: u16, devices: Value) -> DeviceManager {
    let mut timing = fast_timing();
    timing.razer_sdk = format!("http://127.0.0.1:{sdk_port}");
    let cfg = config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }));
    DeviceManager::with_timing(&cfg, timing)
}

fn body(request: &Request) -> Value {
    serde_json::from_str(&request.body).unwrap()
}

#[test]
fn session_effects_heartbeat_and_delete() {
    let (sdk, session) = chroma(|port| format!("http://127.0.0.1:{port}/chromasdk"));
    let mut m = razer_manager(
        sdk.port(),
        json!([
            { "name": "Keyboard", "backend": "razer", "razer_device": "keyboard", "width": 1.0, "height": 1.0 },
            { "name": "Mouse", "backend": "razer", "razer_device": "mouse" },
            {
                "name": "Headset", "backend": "razer", "razer_device": "headset",
                "x": 0.0, "y": 0.5, "width": 0.8, "height": 0.5, "layout": "horizontal"
            }
        ]),
    );
    let keyboard = wait_for("a keyboard effect", T, || {
        m.render(&gradient, 1.0);
        session.find("PUT", "/chromasdk/keyboard").pop()
    });

    // Session creation: the documented path answers 404 on this mock, the variant works.
    assert_eq!(sdk.find("POST", "/razer/chromasdk").len(), 1);
    let posts = sdk.find("POST", "/razer/chromasdkapp");
    assert_eq!(posts.len(), 1);
    let info = body(&posts[0]);
    assert_eq!(info["title"], "Tessera");
    assert_eq!(info["category"], "application");
    assert_eq!(info["author"]["name"], "Tessera");
    assert_eq!(info["device_supported"], json!(["keyboard", "mouse", "headset"]));

    // Keyboard: CHROMA_CUSTOM, 6 rows x 22 columns of BGR colours sampled at the cell centres.
    let kb = body(&keyboard);
    assert_eq!(kb["effect"], "CHROMA_CUSTOM");
    let rows = kb["param"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|r| r.as_array().unwrap().len() == 22));
    let cell = |row: usize, col: usize| {
        let (x, y) = ((col as f32 + 0.5) / 22.0, (row as f32 + 0.5) / 6.0);
        u64::from(to_bgr([byte(x), byte(y), byte(0.4)]))
    };
    assert_eq!(rows[0][0], cell(0, 0));
    assert_eq!(rows[5][21], cell(5, 21));
    assert_eq!(rows[2][7], cell(2, 7));

    // Headset: CHROMA_CUSTOM with 5 values on a horizontal line.
    let headset = wait_for("a headset effect", T, || {
        m.render(&gradient, 1.0);
        session.find("PUT", "/chromasdk/headset").pop()
    });
    let hs = body(&headset);
    assert_eq!(hs["effect"], "CHROMA_CUSTOM");
    let expected: Vec<u64> =
        [0.08, 0.24, 0.4, 0.56, 0.72].iter().map(|&x| u64::from(to_bgr([byte(x), byte(0.75), byte(0.4)]))).collect();
    assert_eq!(hs["param"], json!(expected));

    // Mouse: CHROMA_CUSTOM2, 9 x 7; the SDK reports it as not connected.
    let mouse = wait_for("a mouse effect", T, || session.find("PUT", "/chromasdk/mouse").pop());
    let ms = body(&mouse);
    assert_eq!(ms["effect"], "CHROMA_CUSTOM2");
    assert_eq!(ms["param"].as_array().unwrap().len(), 9);
    assert_eq!(ms["param"][0].as_array().unwrap().len(), 7);
    wait_error(&m, "Mouse", "Chroma SDK error 1167 (device not connected)");
    let s = status(&m, "Keyboard");
    assert_eq!((s.state, s.led_count, s.error), (ConnectionState::Connected, Some(132), None));
    assert_eq!(status(&m, "Headset").led_count, Some(5));

    // Heartbeats keep the session alive.
    wait_for("heartbeats", T, || (session.find("PUT", "/chromasdk/heartbeat").len() >= 2).then_some(()));

    // Shutdown deletes the session. (On a loaded machine a request may fail and the worker set
    // up a new session meanwhile: every session is deleted exactly once.)
    drop(m);
    let sessions = sdk.find("POST", "/razer/chromasdk").len();
    assert!(sessions >= 1);
    assert_eq!(session.find("DELETE", "/chromasdk").len(), sessions);
    assert!(session.requests().iter().all(|r| r.path.starts_with("/chromasdk")));
}

#[test]
fn unchanged_colours_are_not_resent_after_the_warmup() {
    let (sdk, session) = chroma(|port| format!("http://127.0.0.1:{port}/chromasdk"));
    // The session starts after this; an upper bound of its age.
    let started = std::time::Instant::now();
    let mut m = razer_manager(sdk.port(), json!([{ "name": "Pad", "backend": "razer", "razer_device": "mousepad" }]));
    wait_for("an effect", T, || {
        m.render(&|_, _| [0.0, 0.0, 1.0], 1.0);
        session.find("PUT", "/chromasdk/mousepad").pop()
    });
    for _ in 0..20 {
        m.render(&|_, _| [0.0, 0.0, 1.0], 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let puts = session.find("PUT", "/chromasdk/mousepad");
    let age = started.elapsed();
    // Within the first second of the session only the first PUT was needed. On a loaded machine
    // the test may take longer; then one warm-up refresh per second is due, never one per frame.
    let allowed = 1 + (age.as_millis() / crate::razer::WARMUP_INTERVAL.as_millis()) as usize;
    assert!((1..=allowed).contains(&puts.len()), "{} PUTs in {age:?}: {puts:?}", puts.len());
    assert!(puts.iter().all(|p| body(p)["param"] == json!(vec![0x00ff_0000u32; 15])), "{puts:?}");
}

#[test]
fn missing_synapse_and_foreign_session_uris_are_reported() {
    let closed = crate::net::ClosedPort::new();
    let port = closed.port();
    let m = razer_manager(port, json!([{ "name": "Keyboard", "backend": "razer", "razer_device": "keyboard" }]));
    let s = wait_state(&m, "Keyboard", ConnectionState::Failed);
    assert_eq!(
        s.error.as_deref(),
        Some(
            format!(
                "connection refused by 127.0.0.1:{port} – is Razer Synapse with Chroma Connect (the Chroma SDK) running?"
            )
            .as_str()
        )
    );

    let (sdk, session) = chroma(|_| "http://192.168.1.20:55235/chromasdk".into());
    let m = razer_manager(sdk.port(), json!([{ "name": "Keyboard", "backend": "razer", "razer_device": "keyboard" }]));
    // The refusal, not a failed connection to the SDK on a loaded machine before it.
    wait_for("the refusal", T, || {
        let s = status(&m, "Keyboard");
        s.error.filter(|e| s.state == ConnectionState::Failed && e.contains("refusing to use it"))
    });
    assert!(session.requests().is_empty());
}

#[test]
fn a_changed_device_set_replaces_the_session_after_the_old_one_ended() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};

    // One server for the SDK endpoint and the sessions, so the request log shows the order.
    let port = Arc::new(AtomicU16::new(0));
    let sessions = Arc::new(AtomicU32::new(0));
    let (p, n) = (port.clone(), sessions.clone());
    let server = HttpMock::start(move |r| match (r.method.as_str(), r.path.as_str()) {
        ("POST", "/razer/chromasdk") => {
            let id = n.fetch_add(1, Ordering::SeqCst) + 1;
            let uri = format!("http://127.0.0.1:{}/session{id}", p.load(Ordering::SeqCst));
            (200, format!(r#"{{"sessionid":{id},"uri":"{uri}"}}"#))
        }
        ("PUT", _) | ("DELETE", _) => (200, r#"{"result":0}"#.into()),
        _ => (404, String::new()),
    });
    port.store(server.port(), Ordering::SeqCst);
    let keyboard = json!({ "name": "Keyboard", "backend": "razer", "razer_device": "keyboard" });
    let mouse = json!({ "name": "Mouse", "backend": "razer", "razer_device": "mouse" });
    let mut timing = fast_timing();
    timing.razer_sdk = format!("http://127.0.0.1:{}", server.port());
    let cfg = |devices: Value| {
        config(json!({ "enabled": true, "fps": 120, "openrgb": { "enabled": false }, "devices": devices }))
    };
    let mut m = DeviceManager::with_timing(&cfg(json!([keyboard.clone()])), timing);
    wait_for("the first session", T, || {
        m.render(&gradient, 1.0);
        server.find("PUT", "/session1/keyboard").pop()
    });

    // Adding a mouse announces a new device list, which needs a new session.
    m.update_config(&cfg(json!([keyboard, mouse])));
    wait_for("the second session", T, || {
        m.render(&gradient, 1.0);
        server.find("PUT", "/session2/mouse").pop()
    });
    let log: Vec<String> = server.requests().into_iter().map(|r| format!("{} {}", r.method, r.path)).collect();
    let deleted = log.iter().position(|r| r == "DELETE /session1").unwrap();
    let created = log.iter().rposition(|r| r == "POST /razer/chromasdk").unwrap();
    assert!(deleted < created, "{log:?}");
    // The documented session path answered right away; the variant was never tried.
    assert!(server.find("POST", "/razer/chromasdkapp").is_empty());
    let info = body(&server.find("POST", "/razer/chromasdk")[1]);
    assert_eq!(info["device_supported"], json!(["keyboard", "mouse"]));
    drop(m);
    assert_eq!(server.find("DELETE", "/session2").len(), 1);
}

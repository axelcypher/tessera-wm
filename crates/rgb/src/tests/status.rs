//! Device status: the WLED reachability check, "Retry now", the activity of a connection and the
//! kind of problem reported.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::worker::{ProbeTiming, Timing};
use crate::{Cause, ConnectionState, DeviceManager, DeviceStatus, Level, Problem, now_ms};

const T: Duration = WAIT;

fn strip(port: u16, extra: serde_json::Value) -> tessera_config::RgbConfig {
    let mut device = json!({
        "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": port,
        "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
    });
    for (k, v) in extra.as_object().unwrap() {
        device[k] = v.clone();
    }
    config(json!({ "enabled": true, "fps": 60, "openrgb": { "enabled": false }, "devices": [device] }))
}

/// Timing with a quick reachability check against the mock on `http_port`.
fn probing(http_port: u16) -> Timing {
    Timing {
        wled_http_port: http_port,
        wled_http: Duration::from_millis(300),
        wled_probe: Some(ProbeTiming {
            first: Duration::from_millis(30),
            interval: Duration::from_millis(60),
            retry_min: Duration::from_millis(30),
            retry_max: Duration::from_millis(120),
            grace: Duration::from_millis(200),
        }),
        ..fast_timing()
    }
}

/// What the mock controller does.
const SILENT: u8 = 0;
const LIVE: u8 = 1;
const NOT_LIVE: u8 = 2;
const OTHER_SOURCE: u8 = 3;

/// A `/json/info` endpoint whose behaviour `mode` selects (a silent one answers after the
/// check gave up).
fn controller(mode: Arc<AtomicU8>) -> HttpMock {
    HttpMock::start(move |r| {
        if r.path != "/json/info" {
            return (404, String::new());
        }
        let (live, lip) = match mode.load(Ordering::SeqCst) {
            SILENT => {
                std::thread::sleep(Duration::from_millis(900));
                (true, "127.0.0.1")
            }
            LIVE => (true, "127.0.0.1"),
            NOT_LIVE => (false, ""),
            _ => (true, "10.9.8.7"),
        };
        (200, json!({ "leds": { "count": 3 }, "live": live, "lip": lip }).to_string())
    })
}

fn wait_problem(m: &DeviceManager, problem: Option<Problem>) -> DeviceStatus {
    wait_for(&format!("the problem {problem:?}"), T, || {
        Some(status(m, "Strip")).filter(|s| s.state == ConnectionState::Connected && s.problem == problem)
    })
}

#[test]
fn a_controller_that_does_not_answer_is_reported_while_tessera_keeps_sending() {
    let udp = UdpMock::new();
    let mode = Arc::new(AtomicU8::new(SILENT));
    let http = controller(mode.clone());
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), probing(http.port()));
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    let s = wait_problem(&m, Some(Problem::Unreachable));
    let expected =
        format!("Tessera sends its frames, but WLED 127.0.0.1:{} does not answer: no answer from", udp.port());
    assert!(s.error.as_deref().unwrap().starts_with(&expected), "{s:?}");
    let summary = s.summary(now_ms());
    assert_eq!((summary.level, summary.title, summary.cause), (Level::Warning, "Not answering", Some(Cause::Network)));
    assert!(s.activity.last_frame.is_some() && s.activity.answered.is_none(), "{:?}", s.activity);
    // Frames keep going out (the keepalive), the check never holds them up.
    udp.drain();
    assert!(udp.recv(Duration::from_secs(5)).is_some());

    // The controller answers again: the problem clears.
    mode.store(LIVE, Ordering::SeqCst);
    let s = wait_problem(&m, None);
    assert_eq!(s.error, None);
    assert!(s.activity.answered.is_some());
    assert_eq!(s.summary(now_ms()).level, Level::Ok);
}

#[test]
fn a_refused_check_is_reported_as_such() {
    let udp = UdpMock::new();
    let closed = crate::net::ClosedPort::new();
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), probing(closed.port()));
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    let s = wait_problem(&m, Some(Problem::Refused));
    assert!(s.error.as_deref().unwrap().contains("the check of WLED 127.0.0.1:"), "{s:?}");
    let summary = s.summary(now_ms());
    assert_eq!((summary.level, summary.title), (Level::Warning, "Connection refused"));
}

#[test]
fn a_controller_that_ignores_the_frames_is_reported() {
    let udp = UdpMock::new();
    let mode = Arc::new(AtomicU8::new(NOT_LIVE));
    let http = controller(mode.clone());
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), probing(http.port()));
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    let s = wait_problem(&m, Some(Problem::Ignored));
    assert!(s.error.as_deref().unwrap().contains("\"Receive UDP realtime\""), "{s:?}");
    assert_eq!(s.summary(now_ms()).cause, Some(Cause::Device));
    // Shown in realtime mode from this PC: fine again.
    mode.store(LIVE, Ordering::SeqCst);
    wait_problem(&m, None);
    // Another sender.
    mode.store(OTHER_SOURCE, Ordering::SeqCst);
    let s = wait_problem(&m, Some(Problem::InUse));
    assert!(s.error.as_deref().unwrap().contains("realtime data from 10.9.8.7, not from Tessera"), "{s:?}");
    assert_eq!(s.summary(now_ms()).cause, Some(Cause::OtherProgram));
}

#[test]
fn not_live_before_the_grace_period_is_no_problem() {
    let udp = UdpMock::new();
    let mode = Arc::new(AtomicU8::new(NOT_LIVE));
    let http = controller(mode);
    let mut timing = probing(http.port());
    if let Some(p) = timing.wled_probe.as_mut() {
        p.grace = Duration::from_secs(3600);
    }
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), timing);
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    // Several checks answer "not live", but Tessera has not been sending long enough.
    wait_for("three checks", T, || (http.find("GET", "/json/info").len() >= 3).then_some(()));
    let s = status(&m, "Strip");
    assert_eq!((s.state, s.problem), (ConnectionState::Connected, None));
    assert!(s.activity.answered.is_some());
}

#[test]
fn no_check_while_the_leds_are_off() {
    let udp = UdpMock::new();
    let http = controller(Arc::new(AtomicU8::new(LIVE)));
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({ "led_count": 3 })), probing(http.port()));
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    wait_for("a check", T, || (!http.find("GET", "/json/info").is_empty()).then_some(()));
    m.all_off();
    assert!(m.wait_off(T));
    // A check that was running may still finish.
    std::thread::sleep(Duration::from_millis(500));
    let before = http.find("GET", "/json/info").len();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(http.find("GET", "/json/info").len(), before, "checked while off");
}

#[test]
fn the_learned_led_count_is_kept_across_reconnects() {
    let udp = UdpMock::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    // Answers once, then never again (a controller on a weak Wi-Fi link).
    let http = HttpMock::start(move |_| {
        if c.fetch_add(1, Ordering::SeqCst) == 0 {
            (200, r#"{"leds":{"count":4}}"#.into())
        } else {
            (503, String::new())
        }
    });
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    let mut m = DeviceManager::with_timing(&strip(udp.port(), json!({})), timing);
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    // A reconnect (here: "Retry now" on the working connection) does not ask again.
    assert_eq!(m.retry(Some("Strip")), 1);
    udp.drain();
    let packet = wait_for("a frame after the reconnect", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    assert_eq!(packet.len(), 2 + 3 * 4);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(status(&m, "Strip").state, ConnectionState::Connected);
}

#[test]
fn retry_now_ends_the_wait_after_a_failure() {
    let udp = UdpMock::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let http = HttpMock::start(move |_| {
        if c.fetch_add(1, Ordering::SeqCst) == 0 {
            (500, "busy".into())
        } else {
            (200, r#"{"leds":{"count":2}}"#.into())
        }
    });
    let mut timing = fast_timing();
    timing.wled_http_port = http.port();
    timing.backoff_min = Duration::from_secs(600);
    timing.backoff_max = Duration::from_secs(600);
    let m = DeviceManager::with_timing(&strip(udp.port(), json!({})), timing);
    let s = wait_state(&m, "Strip", ConnectionState::Failed);
    assert_eq!(s.activity.attempts, 1);
    let due = s.activity.retry_at.unwrap();
    assert!(due > now_ms() + 500_000, "the next attempt in about ten minutes: {due}");
    assert_eq!(s.summary(now_ms()).level, Level::Error, "never worked: not 'reconnecting'");

    assert_eq!(m.retry(None), 1, "the failed connection");
    let s = wait_state(&m, "Strip", ConnectionState::Connected);
    assert_eq!((s.activity.attempts, s.activity.retry_at, s.led_count), (0, None, Some(2)));
    // Nothing has a problem now: nothing to retry.
    assert_eq!(m.retry(None), 0);
    assert_eq!(m.retry(Some("Nobody")), 0);
}

#[test]
fn failures_are_counted_and_classified() {
    let udp = UdpMock::new();
    let closed = crate::net::ClosedPort::new();
    let mut timing = fast_timing();
    timing.wled_http_port = closed.port();
    let m = DeviceManager::with_timing(&strip(udp.port(), json!({})), timing);
    let s = wait_for("two failed attempts", T, || {
        Some(status(&m, "Strip")).filter(|s| s.state == ConnectionState::Failed && s.activity.attempts >= 2)
    });
    // Nothing listens: the controller's web server is off, or it is another device.
    assert_eq!(s.problem, Some(Problem::Refused));
    let error = s.error.unwrap();
    assert!(error.starts_with("cannot read the LED count from WLED: connection refused by 127.0.0.1:"), "{error}");
    assert!(error.ends_with("(with led_count set, Tessera does not need to ask)"), "{error}");
    let since = s.activity.since.unwrap();
    // The same failure again keeps the time it started.
    let later = wait_for("another attempt", T, || {
        Some(status(&m, "Strip")).filter(|l| l.activity.attempts > s.activity.attempts)
    });
    assert_eq!(later.activity.since, Some(since));
}

#[test]
fn the_hand_back_frame_is_sent_three_times() {
    let udp = UdpMock::new();
    let mut m = manager(&strip(udp.port(), json!({ "led_count": 2 })));
    wait_for("a frame", T, || {
        m.render(&|_, _| [1.0, 1.0, 1.0], 1.0);
        udp.recv(Duration::from_millis(5))
    });
    drop(m);
    let mut copies = 0;
    while let Some(p) = udp.recv(Duration::from_millis(300)) {
        if p == [vec![2, 1], vec![0; 6]].concat() {
            copies += 1;
        }
    }
    assert_eq!(copies, 3);
}

#[test]
fn a_disabled_device_and_a_misconfigured_one() {
    let m = manager(&config(json!({
        "enabled": true, "openrgb": { "enabled": false },
        "devices": [
            { "name": "Off", "backend": "wled", "host": "10.0.0.9", "enabled": false },
            { "name": "No host", "backend": "wled" },
        ]
    })));
    let off = status(&m, "Off");
    assert_eq!((off.state, off.problem, off.summary(now_ms()).title), (ConnectionState::Disabled, None, "Disabled"));
    let bad = status(&m, "No host");
    assert_eq!((bad.state, bad.problem), (ConnectionState::Failed, Some(Problem::Config)));
    let summary = bad.summary(now_ms());
    assert_eq!((summary.level, summary.cause), (Level::Error, Some(Cause::Configuration)));
}

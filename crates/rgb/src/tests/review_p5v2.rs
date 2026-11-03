//! Regression tests of the phase 5 review, attempt 2 (`docs/reviews/phase-5-attempt-2.md`),
//! against crate internals: the Nanoleaf effect survives a reconnect (P5v2-N3), and rendering a
//! frame for the devices does not allocate.

use std::cell::Cell;
use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::DeviceManager;

const T: Duration = WAIT;
const TOKEN: &str = "s3cretToken42";
const LAYOUT: &str = r#"{"numPanels":3,"sideLength":100,"positionData":[
    {"panelId":11,"x":0,"y":0,"o":0,"shapeType":7},
    {"panelId":22,"x":100,"y":0,"o":0,"shapeType":7},
    {"panelId":3,"x":200,"y":0,"o":0,"shapeType":7}]}"#;

fn nanoleaf_config(port: u16) -> tessera_config::RgbConfig {
    config(json!({
        "enabled": true,
        "fps": 120,
        "openrgb": { "enabled": false },
        "devices": [{
            "name": "Panels", "backend": "nanoleaf", "host": "127.0.0.1", "port": port, "token": TOKEN,
            "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0
        }]
    }))
}

fn recv(socket: &UdpSocket, timeout: Duration) -> Option<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 4096];
    // Read first, then judge the deadline (as `support::UdpMock::recv`).
    loop {
        if let Ok(n) = socket.recv(&mut buf) {
            return Some(buf[..n].to_vec());
        }
        if Instant::now() >= deadline {
            return None;
        }
    }
}

/// docs/rgb.md: "Nanoleaf panels get the effect they showed before Tessera took over". A
/// Nanoleaf controller reports `*ExtControl*` as the selected effect while it is streamed to.
/// After the stream fails once (Wi-Fi drop, resume from sleep: UDP sends fail), the worker
/// reconnects and reads the selected effect again; that must not replace the user's effect.
#[test]
// The reconnect is provoked by dropping the local UDP receiver: Linux reports the ICMP "port
// unreachable" on the next send, Windows does not (it reports it on a receive), so the test's
// trigger does not exist there.
#[cfg_attr(windows, ignore = "the reconnect trigger (send fails after ICMP port unreachable) is Linux behaviour")]
fn review2_nanoleaf_restores_the_users_effect_after_a_reconnect() {
    let selected = Arc::new(Mutex::new("Northern Lights".to_owned()));
    let sel = selected.clone();
    let http = HttpMock::start(move |r| match (r.method.as_str(), r.path.as_str()) {
        ("GET", p) if p.ends_with("/panelLayout/layout") => (200, LAYOUT.into()),
        ("GET", p) if p.ends_with("/effects/select") => (200, format!("\"{}\"", sel.lock().unwrap())),
        ("PUT", p) if p.ends_with("/effects") => {
            let body: serde_json::Value = serde_json::from_str(&r.body).unwrap_or_default();
            if r.body.contains("extControl") {
                *sel.lock().unwrap() = "*ExtControl*".into();
            } else if let Some(name) = body["select"].as_str() {
                *sel.lock().unwrap() = name.to_owned();
            }
            (204, String::new())
        }
        _ => (404, String::new()),
    });
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
    let port = udp.local_addr().unwrap().port();
    let mut timing = fast_timing();
    timing.nanoleaf_stream_port = port;
    let mut m = DeviceManager::with_timing(&nanoleaf_config(http.port()), timing);
    let frame = Cell::new(0u32);
    let render = |m: &mut DeviceManager| {
        frame.set(frame.get() + 1);
        let v = (frame.get() % 200) as f32 / 255.0;
        m.render(&|x, _| [x, v, 0.2], 1.0);
    };
    wait_for("the first frame", T, || {
        render(&mut m);
        recv(&udp, Duration::from_millis(5))
    });
    // The receiver goes away: sends fail, the worker reconnects.
    drop(udp);
    let ext_puts = || {
        http.find("PUT", &format!("/api/v1/{TOKEN}/effects")).iter().filter(|r| r.body.contains("extControl")).count()
    };
    wait_for("a reconnect", T, || {
        render(&mut m);
        std::thread::sleep(Duration::from_millis(2));
        (ext_puts() >= 2).then_some(())
    });
    // The network is back; the stream works again.
    let udp = UdpSocket::bind(("127.0.0.1", port)).unwrap();
    udp.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
    wait_for("frames after the reconnect", T, || {
        render(&mut m);
        recv(&udp, Duration::from_millis(5))
    });
    for _ in 0..20 {
        render(&mut m);
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(m);
    let puts = http.find("PUT", &format!("/api/v1/{TOKEN}/effects"));
    let selects: Vec<&str> = puts.iter().map(|r| r.body.as_str()).filter(|b| b.contains("select")).collect();
    assert!(
        selects.iter().any(|b| b.contains("Northern Lights")),
        "the user's effect is not selected again on exit (PUTs: {:?}); the panels stay {:?}",
        puts.iter().map(|r| r.body.as_str()).collect::<Vec<_>>(),
        selected.lock().unwrap()
    );
}

/// An effect the user picks in the Nanoleaf app while Tessera streams (the panels leave
/// external control) is the one restored after the next reconnect.
#[test]
// The reconnect is provoked by dropping the local UDP receiver: Linux reports the ICMP "port
// unreachable" on the next send, Windows does not (it reports it on a receive), so the test's
// trigger does not exist there.
#[cfg_attr(windows, ignore = "the reconnect trigger (send fails after ICMP port unreachable) is Linux behaviour")]
fn nanoleaf_restores_an_effect_chosen_while_streaming() {
    let selected = Arc::new(Mutex::new("Northern Lights".to_owned()));
    let sel = selected.clone();
    let http = HttpMock::start(move |r| match (r.method.as_str(), r.path.as_str()) {
        ("GET", p) if p.ends_with("/panelLayout/layout") => (200, LAYOUT.into()),
        ("GET", p) if p.ends_with("/effects/select") => (200, format!("\"{}\"", sel.lock().unwrap())),
        ("PUT", p) if p.ends_with("/effects") => {
            if r.body.contains("extControl") {
                *sel.lock().unwrap() = "*ExtControl*".into();
            }
            (204, String::new())
        }
        _ => (404, String::new()),
    });
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
    let port = udp.local_addr().unwrap().port();
    let mut timing = fast_timing();
    timing.nanoleaf_stream_port = port;
    let mut m = DeviceManager::with_timing(&nanoleaf_config(http.port()), timing);
    let mut v = 0u32;
    let mut render = |m: &mut DeviceManager| {
        v += 1;
        let g = (v % 200) as f32 / 255.0;
        m.render(&|x, _| [x, g, 0.2], 1.0);
    };
    wait_for("the first frame", T, || {
        render(&mut m);
        recv(&udp, Duration::from_millis(5))
    });
    // The user picks "Forest" in the app; then the stream fails and the worker reconnects.
    *selected.lock().unwrap() = "Forest".into();
    drop(udp);
    let ext_puts = || {
        http.find("PUT", &format!("/api/v1/{TOKEN}/effects")).iter().filter(|r| r.body.contains("extControl")).count()
    };
    wait_for("a reconnect", T, || {
        render(&mut m);
        std::thread::sleep(Duration::from_millis(2));
        (ext_puts() >= 2).then_some(())
    });
    drop(m);
    let puts = http.find("PUT", &format!("/api/v1/{TOKEN}/effects"));
    let last = puts.last().map(|r| r.body.clone()).unwrap_or_default();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&last).unwrap(), json!({ "select": "Forest" }));
}

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

/// Counts the allocations of the current thread.
struct Counting;

// SAFETY: forwards to the system allocator; only counts.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        ALLOCATIONS.with(|c| c.set(c.get() + 1));
        // SAFETY: forwarded unchanged.
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        // SAFETY: forwarded unchanged.
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.with(|c| c.set(c.get() + 1));
        // SAFETY: forwarded unchanged.
        unsafe { std::alloc::System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Performance: CPU time and allocations of `DeviceManager::render` (the per-frame work of the
/// render thread for RGB) with a 1000-LED WLED strip and a 300-LED ring, connected to mocks.
#[test]
fn review2_render_cost_per_frame() {
    let a = UdpMock::new();
    let b = UdpMock::new();
    let cfg = config(json!({
        "enabled": true, "fps": 120, "openrgb": { "enabled": false },
        "devices": [
            { "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": a.port(), "led_count": 1000 },
            { "name": "Ring", "backend": "wled", "host": "127.0.0.1", "port": b.port(), "led_count": 300,
              "layout": "ring", "width": 1.0, "height": 1.0, "rotation": 15.0, "gamma": 2.2 }
        ]
    }));
    let mut m = DeviceManager::with_timing(&cfg, fast_timing());
    wait_for("both strips", T, || {
        m.render(&gradient, 1.0);
        (a.recv(Duration::from_millis(5)).is_some() && b.recv(Duration::from_millis(5)).is_some()).then_some(())
    });
    for _ in 0..50 {
        m.render(&gradient, 1.0);
    }
    let n = 2000u32;
    let before = ALLOCATIONS.with(Cell::get);
    let started = Instant::now();
    for i in 0..n {
        let v = (i % 256) as f32 / 255.0;
        m.render(&|x, y| [x, y, v], 1.0);
    }
    let per_frame = started.elapsed() / n;
    let allocations = ALLOCATIONS.with(Cell::get) - before;
    eprintln!("render(): {per_frame:?} per frame for 1300 LEDs, {allocations} allocations in {n} frames");
    assert!(allocations <= u64::from(n) / 100, "{allocations} allocations in {n} frames");
}

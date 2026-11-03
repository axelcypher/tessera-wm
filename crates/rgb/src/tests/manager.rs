//! Manager behaviour across backends: configuration changes, rate limits, status, blocking.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::openrgb::protocol::testing::TestController;

const T: Duration = WAIT;

#[test]
fn update_config_keeps_unchanged_connections_and_replaces_changed_ones() {
    let server = MockOpenRgb::start(vec![TestController::new("Ram", &[("A", 2)])], Some(3));
    let (udp1, udp2) = (UdpMock::new(), UdpMock::new());
    let cfg = |openrgb: bool, wled_port: u16, brightness: f32, x: f32| {
        config(json!({
            "enabled": true,
            "fps": 120,
            "openrgb": { "enabled": openrgb, "host": "127.0.0.1", "port": server.port() },
            "devices": [{
                "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": wled_port,
                "led_count": 2, "brightness": brightness, "x": x
            }]
        }))
    };
    // The test timing waits long for answers: a stalled machine does not reconnect, so every
    // count of connections below shows that `update_config` kept the unchanged connection.
    let mut m = manager(&cfg(true, udp1.port(), 1.0, 0.0));
    poll(T, || {
        m.render(&gradient, 1.0);
        (server.last_update(0).is_some() && udp1.recv(Duration::from_millis(5)).is_some()).then_some(())
    })
    .unwrap_or_else(|| panic!("timed out waiting for both devices streaming: {}", explain(&server, &m)));

    // Placement and calibration changes are applied to the running connections.
    m.update_config(&cfg(true, udp1.port(), 0.5, 0.2));
    assert_eq!(status(&m, "Strip").state, ConnectionState::Connected, "no reconnect flicker");
    // LEDs at x = 0.45 and 0.95, y = 0.05, all at half brightness.
    let expected = [vec![2, 2], vec![57, 6, 51, 121, 6, 51]].concat();
    let mut seen = Vec::new();
    wait_for("the new placement", T, || {
        m.render(&gradient, 1.0);
        let p = udp1.recv(Duration::from_millis(5))?;
        seen.push(p.clone());
        (p == expected).then_some(())
    });
    assert!(seen.iter().all(|p| p[1] == 2), "the strip was released in between: {seen:?}");
    assert_eq!(server.connections(), 1, "{}", explain(&server, &m));

    // Another port is another controller: the old one is released, the new one takes over.
    m.update_config(&cfg(true, udp2.port(), 0.5, 0.2));
    wait_for("the release of the old controller", T, || {
        udp1.recv(Duration::from_millis(5)).filter(|p| *p == [vec![2, 1], vec![0; 6]].concat())
    });
    wait_for("frames on the new controller", T, || {
        m.render(&gradient, 1.0);
        udp2.recv(Duration::from_millis(5)).filter(|p| *p == expected)
    });
    assert_eq!(server.connections(), 1, "{}", explain(&server, &m));

    // Disabling the OpenRGB connection turns its controller off and disconnects.
    m.update_config(&cfg(false, udp2.port(), 0.5, 0.2));
    wait_for("the OpenRGB disconnect", T, || (server.events().last() == Some(&Event::Disconnected)).then_some(()));
    assert_eq!(server.last_update(0), Some(vec![[0, 0, 0]; 2]));
    assert_eq!(m.devices().len(), 1, "the auto-added controller is gone");
    assert_eq!(server.connections(), 1);
}

#[test]
fn frame_rate_is_capped_per_device() {
    let udp = UdpMock::new();
    let mut m = manager(&config(json!({
        "enabled": true,
        "fps": 10,
        "openrgb": { "enabled": false },
        "devices": [{ "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "led_count": 1 }]
    })));
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        udp.recv(Duration::from_millis(5))
    });
    // Packets are counted on another thread, so the render loop below never waits for the
    // socket (whose timeouts have a granularity of about 16 ms on Windows). A window counts only
    // if both loops ran throughout (on a loaded machine a thread may stand still for seconds):
    // otherwise only the measurement is made again. The cap is checked in every window.
    let window = Duration::from_millis(500);
    let mut udp = udp;
    // A worker that stood still in an otherwise undisturbed window sends too little: such a
    // window is measured again, up to five times (a limit that lets nothing through fails all).
    let mut short = Vec::new();
    for attempt in 1.. {
        udp.drain();
        let start = Instant::now();
        let receiver = std::thread::spawn(move || {
            let (mut packets, mut longest, mut last) = (0u32, Duration::ZERO, start);
            while start.elapsed() < window {
                if udp.recv(Duration::from_millis(20)).is_some() && start.elapsed() < window {
                    packets += 1;
                }
                longest = longest.max(last.elapsed());
                last = Instant::now();
            }
            (packets, longest, udp)
        });
        let (mut frames, mut longest, mut last) = (0u32, Duration::ZERO, start);
        while start.elapsed() < window {
            frames += 1;
            let v = (frames % 200) as f32 / 255.0;
            m.render(&move |_, _| [v, 0.0, 0.0], 1.0);
            longest = longest.max(last.elapsed());
            last = Instant::now();
            std::thread::yield_now();
        }
        let (packets, receiver_longest, back) = receiver.join().unwrap();
        udp = back;
        // Every frame differs, but at 10 fps only about 5 packets go out in 0.5 s, never more
        // than 7 (scheduling jitter at the edges, coarse timers).
        assert!(packets <= 7, "{packets} packets in 500 ms at fps = 10 ({frames} frames rendered)");
        let undisturbed =
            frames > 100 && longest < Duration::from_millis(40) && receiver_longest < Duration::from_millis(80);
        if undisturbed && packets >= 3 {
            return;
        }
        if undisturbed {
            short.push(format!("{packets} packets in 500 ms at fps = 10 ({frames} frames rendered)"));
            assert!(short.len() < 5, "{short:?}");
        }
        eprintln!(
            "attempt {attempt}: measured again ({packets} packets, {frames} frames, render gap {longest:?}, receiver \
             gap {receiver_longest:?})"
        );
        assert!(attempt < 50, "no undisturbed window of 500 ms in {attempt} attempts");
    }
}

#[test]
fn devices_are_listed_in_configuration_order_with_positions() {
    let udp = UdpMock::new();
    let mut m = manager(&config(json!({
        "enabled": true,
        "openrgb": { "enabled": false },
        "devices": [
            { "name": "Off", "backend": "wled", "host": "127.0.0.1", "enabled": false },
            { "name": "No host", "backend": "wled" },
            { "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "led_count": 2 },
            { "name": "Ram", "backend": "openrgb" }
        ]
    })));
    wait_state(&m, "Strip", ConnectionState::Connected);
    // Applying the configuration counts once; reaching `connected` took at least one more
    // change. (Reading the counter before waiting would race with a UDP device that connects
    // at once.)
    assert!(m.status_generation() >= 2, "{}", m.status_generation());
    let list: Vec<(String, ConnectionState)> = m.devices().into_iter().map(|d| (d.name, d.state)).collect();
    assert_eq!(
        list,
        [
            ("Off".into(), ConnectionState::Disabled),
            ("No host".into(), ConnectionState::Failed),
            ("Strip".into(), ConnectionState::Connected),
            ("Ram".into(), ConnectionState::Disabled),
        ]
    );
    assert_eq!(m.devices()[1].error.as_deref(), Some("WLED devices need a host"));

    let leds = m.led_positions();
    assert_eq!(leds.len(), 1);
    assert_eq!(leds[0].name, "Strip");
    assert_eq!(leds[0].positions, [[0.25, 0.05], [0.75, 0.05]]);

    // The aspect ratio only matters for rings.
    m.set_canvas_aspect(f32::NAN);
    m.set_canvas_aspect(1.0);
    assert_eq!(m.led_positions()[0].positions, [[0.25, 0.05], [0.75, 0.05]]);
    let g = m.status_generation();
    m.update_config(&config(json!({ "enabled": true, "openrgb": { "enabled": false } })));
    assert!(m.status_generation() > g);
    assert!(m.devices().is_empty());
}

/// Devices placed in desktop pixels are mapped onto the canvas through the frame the FX service
/// sets; devices with canvas coordinates map through the sampled monitor. The positions are
/// computed when the frame changes, and the device reports its geometry for previews.
#[test]
fn desktop_placements_follow_the_canvas_frame() {
    use tessera_config::desktop_space::DesktopRect;
    use tessera_config::rgb_layout::{AutoGeometry, CanvasFrame};

    let (below, canvas) = (UdpMock::new(), UdpMock::new());
    let mut m = manager(&config(json!({
        "enabled": true,
        "openrgb": { "enabled": false },
        "devices": [
            // A strip below the left monitor, 1000 x 20 px, two LEDs.
            { "name": "Desk", "backend": "wled", "host": "127.0.0.1", "port": below.port(), "led_count": 2,
              "position": [-1500.0, 1200.0], "size": [1000.0, 20.0] },
            // The old way: the top tenth of the sampled monitor.
            { "name": "Top", "backend": "wled", "host": "127.0.0.1", "port": canvas.port(), "led_count": 2 }
        ]
    })));
    wait_state(&m, "Desk", ConnectionState::Connected);
    wait_state(&m, "Top", ConnectionState::Connected);
    let positions = |m: &mut crate::DeviceManager, name: &str| {
        m.led_positions().into_iter().find(|l| l.name == name).map(|l| l.positions).unwrap_or_default()
    };
    // Without a frame a desktop placement has no place on the canvas: it samples the centre.
    assert_eq!(positions(&mut m, "Desk"), [[0.5, 0.5]; 2]);
    assert_eq!(positions(&mut m, "Top"), [[0.25, 0.05], [0.75, 0.05]]);

    // A wallpaper spanning two monitors; the right one is sampled by canvas coordinates.
    let left = DesktopRect::new(-2000.0, 0.0, 2000.0, 1000.0);
    let right = DesktopRect::new(0.0, 0.0, 2000.0, 1000.0);
    let frame =
        CanvasFrame { area: DesktopRect::new(-2000.0, 0.0, 4000.0, 1000.0), legacy: right, visible: vec![left, right] };
    m.set_canvas_frame(Some(&frame));
    // The strip's LEDs at x = -1250 and -750 sample the bottom edge of the left monitor.
    assert_eq!(positions(&mut m, "Desk"), [[0.1875, 1.0], [0.3125, 1.0]]);
    // The top strip stays on the right monitor: x 0.25 and 0.75 of it.
    assert_eq!(positions(&mut m, "Top"), [[0.625, 0.05], [0.875, 0.05]]);
    let leds = m.led_positions();
    assert!(leds.iter().all(|l| l.geometry == AutoGeometry::Line), "{leds:?}");
    // Removing the frame brings the canvas coordinates back.
    m.set_canvas_frame(None);
    assert_eq!(positions(&mut m, "Top"), [[0.25, 0.05], [0.75, 0.05]]);
}

#[test]
fn disabled_configurations_open_no_sockets() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let udp = UdpMock::new();
    let devices = |enabled: bool| {
        json!([
            { "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "led_count": 3, "enabled": enabled },
            { "name": "Ram", "backend": "openrgb", "enabled": enabled },
            { "name": "Keyboard", "backend": "razer", "razer_device": "keyboard", "enabled": enabled }
        ])
    };
    let mut timing = fast_timing();
    timing.razer_sdk = format!("http://127.0.0.1:{port}");
    let managers = [
        // RGB disabled as a whole.
        config(json!({ "enabled": false, "openrgb": { "host": "127.0.0.1", "port": port }, "devices": devices(true) })),
        // Every device disabled, OpenRGB auto-add off.
        config(json!({
            "enabled": true, "openrgb": { "host": "127.0.0.1", "port": port, "auto_add": false }, "devices": devices(false)
        })),
        // The OpenRGB connection disabled.
        config(json!({ "enabled": true, "openrgb": { "enabled": false, "host": "127.0.0.1", "port": port } })),
    ]
    .map(|cfg| crate::DeviceManager::with_timing(&cfg, timing.clone()));
    for mut m in managers {
        for _ in 0..10 {
            m.render(&gradient, 1.0);
        }
        m.all_off();
        assert!(m.devices().iter().all(|d| d.state == ConnectionState::Disabled), "{:?}", m.devices());
        drop(m);
    }
    std::thread::sleep(Duration::from_millis(50));
    assert!(listener.accept().is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock));
    assert!(udp.recv(Duration::from_millis(20)).is_none());
}

#[test]
fn render_and_update_config_never_wait_for_the_network() {
    // A server that accepts connections and never answers.
    let silent = RawServer::start(hold);
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": silent.port(), "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    // The answer that never comes is waited for a minute (the test timing).
    let mut m = crate::DeviceManager::with_timing(&cfg, fast_timing());
    wait_for("the connection", T, || (silent.connections() > 0).then_some(()));
    // The same calls on a manager whose server answers are the reference: they take as long as
    // the calls above should, also on a loaded machine. Taking 100 ms, or not more than four
    // times the reference measured right after, counts; a call that waited for the worker (even
    // a few milliseconds each time) does not. A round that misses is measured again, up to five
    // times, since a thread may stand still during one measurement but not the other.
    let server = MockOpenRgb::start(vec![TestController::new("Ram", &[("A", 4)])], Some(3));
    let reference_cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    let mut reference = manager(&reference_cfg);
    wait_state(&reference, "Ram", ConnectionState::Connected);
    let calls = |m: &mut crate::DeviceManager, cfg: &tessera_config::RgbConfig| {
        let start = Instant::now();
        for _ in 0..100 {
            m.render(&gradient, 1.0);
        }
        m.all_off();
        m.update_config(cfg);
        let _ = m.devices();
        start.elapsed()
    };
    let mut rounds = Vec::new();
    loop {
        let waiting = calls(&mut m, &cfg);
        let answered = calls(&mut reference, &reference_cfg);
        if waiting <= Duration::from_millis(100) || waiting <= answered * 4 {
            break;
        }
        rounds.push((waiting, answered));
        assert!(rounds.len() < 5, "(waiting for the network, reference) in each round: {rounds:?}");
    }
    drop(reference);
    // Shutdown is bounded even while a worker waits for a reply (a minute; the shutdown takes
    // `LINGER` at most).
    let start = Instant::now();
    m.shutdown();
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());

    // With an answer waited for 1 s, the device fails with a clear message. (On a loaded
    // machine another failure may come first, e.g. a reconnect the server is slow to accept.)
    let silent = RawServer::start(hold);
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": silent.port(), "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    let timing =
        crate::worker::Timing { reply: Duration::from_secs(1), version_reply: Duration::from_secs(1), ..fast_timing() };
    let m = crate::DeviceManager::with_timing(&cfg, timing);
    let expected = format!("OpenRGB server 127.0.0.1:{} did not answer the controller count request", silent.port());
    wait_error(&m, "Ram", &expected);
}

#[test]
fn the_manager_can_move_to_the_render_thread() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<crate::DeviceManager>();
    assert_send_sync::<crate::DeviceStatus>();
}

#[test]
fn source_off_keeps_the_leds_off_without_sampling() {
    let udp = UdpMock::new();
    let cfg = |source: &str| {
        config(json!({
            "enabled": true,
            "fps": 120,
            "source": source,
            "openrgb": { "enabled": false },
            "devices": [{ "name": "Strip", "backend": "wled", "host": "127.0.0.1", "port": udp.port(), "led_count": 2 }]
        }))
    };
    let mut m = manager(&cfg("off"));
    wait_state(&m, "Strip", ConnectionState::Connected);
    let sampled = std::cell::Cell::new(0);
    let sample = |x: f32, y: f32| {
        sampled.set(sampled.get() + 1);
        gradient(x, y)
    };
    // Black that WLED holds without keepalives (realtime timeout 255).
    let black = [vec![2, 255], vec![0; 6]].concat();
    wait_for("black", T, || {
        m.render(&sample, 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| *p == black)
    });
    for _ in 0..10 {
        m.render(&sample, 1.0);
    }
    assert_eq!(sampled.get(), 0);

    // Switching the source back resumes rendering on the same connection.
    m.update_config(&cfg("effect"));
    wait_for("colours", T, || {
        m.render(&sample, 1.0);
        udp.recv(Duration::from_millis(5)).filter(|p| p[2..] != black[2..])
    });
    assert!(sampled.get() > 0);
}

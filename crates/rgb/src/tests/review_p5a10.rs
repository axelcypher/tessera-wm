//! Review phase 5, attempt 10 (`docs/reviews/phase-5-attempt-10.md`): the OpenRGB client reads
//! non-blocking and switches the socket back to blocking for the writes (P5v9-N2); the mock tests
//! were made patient (P5v9-N1). Adopted from `review-tests/phase-5-attempt-10.rs`.
//!
//! Loopback sockets only; no real device, no Tessera program.
//!
//! Changed against the original:
//! - `info_p5a10_assert_spaced_lets_bursts_of_two_through` is
//!   `p5v10_n2_spaced_catches_bursts_of_two` (`spaced` forgives one late time, not bursts);
//! - `bug_p5a10_a_scoped_subscriber_misses_a_callsite_another_thread_registered` is
//!   `p5v10_n4_a_scoped_subscriber_sees_a_callsite_another_thread_registered`, with the quiet
//!   global subscriber of the test program (`crate::test_tracing`), and runs with the others;
//! - `ok_p5a10_a_replica_of_the_client_sees_resets_promptly` measures the system (no code of
//!   Tessera) and is ignored: on a machine with every core busy a reset came late once;
//! - `ok_p5a10_fragments_…` makes a run again (up to three in all) whose connection broke because
//!   the machine stood still, and `ok_p5a10_a_reset_or_a_close_…` waits 2 s for answers (a reset
//!   that never arrives then ends in "did not answer" and a new connection).

#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::openrgb::protocol::packet as id;
use crate::openrgb::protocol::testing::{TestController, packet};
use crate::openrgb::protocol::{HEADER_LEN, Header};
use crate::worker::Timing;

fn auto_config(port: u16) -> tessera_config::RgbConfig {
    config(json!({ "enabled": true, "fps": 120, "openrgb": { "host": "127.0.0.1", "port": port } }))
}

/// Writes all of `data` to a non-blocking socket.
fn put(s: &mut TcpStream, mut data: &[u8], stop: &AtomicBool) -> bool {
    while !data.is_empty() {
        match s.write(data) {
            Ok(0) => return false,
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if stop.load(Ordering::SeqCst) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}

/// Writes `data` in pieces of `piece` bytes with `gap` between them.
fn put_slowly(s: &mut TcpStream, data: &[u8], piece: usize, gap: Duration, stop: &AtomicBool) -> bool {
    for chunk in data.chunks(piece) {
        if !put(s, chunk, stop) {
            return false;
        }
        std::thread::sleep(gap);
    }
    true
}

const LEDS: u32 = 60_000;

#[derive(Debug, Default)]
struct Log {
    versions: usize,
    names: usize,
    counts: usize,
    datas: usize,
    updates: usize,
    /// Updates after the second enumeration.
    updates_after: usize,
    /// Updates whose size fields do not fit, or whose LEDs differ (the frames are uniform).
    torn: usize,
    stalls: usize,
    list_updates: usize,
    other: Vec<u32>,
    /// What the server did, with the time since the test started.
    timeline: Vec<String>,
    t0: Option<Instant>,
}

fn note(log: &Mutex<Log>, what: &str) {
    let mut l = lock(log);
    let at = l.t0.map(|t| t.elapsed()).unwrap_or_default();
    l.timeline.push(format!("{at:?}: {what}"));
}

/// An OpenRGB server that answers in fragments, lets the protocol version reply arrive only
/// after the client gave up waiting for it, stops reading twice for 0.8 s (the client's writes
/// of 240 kB frames block meanwhile) and announces a changed device list in two pieces.
fn fragmenting(mut s: TcpStream, stop: &AtomicBool, log: &Mutex<Log>) {
    s.set_nonblocking(true).unwrap();
    s.set_nodelay(true).unwrap();
    let controller = TestController::new("Big", &[("A", LEDS)]);
    note(log, "accepted");
    let mut buf = Vec::new();
    let mut chunk = vec![0u8; 1 << 16];
    let mut held: Option<Vec<u8>> = None;
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match s.read(&mut chunk) {
            Ok(0) => {
                note(log, "the client closed");
                return;
            }
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(1)),
            Err(e) => {
                note(log, &format!("read failed: {e}"));
                return;
            }
        }
        while let Some(head) = buf.first_chunk::<HEADER_LEN>() {
            let h = Header::decode(head).unwrap();
            let total = HEADER_LEN + h.size as usize;
            if buf.len() < total {
                break;
            }
            let body = buf[HEADER_LEN..total].to_vec();
            buf.drain(..total);
            if h.id != id::REQUEST_PROTOCOL_VERSION
                && let Some(rest) = held.take()
                && !put(&mut s, &rest, stop)
            {
                return;
            }
            let ok = match h.id {
                id::REQUEST_PROTOCOL_VERSION => {
                    lock(log).versions += 1;
                    note(log, "version request");
                    let p = packet(0, id::REQUEST_PROTOCOL_VERSION, &3u32.to_le_bytes());
                    held = Some(p[10..].to_vec());
                    put(&mut s, &p[..10], stop)
                }
                id::SET_CLIENT_NAME => {
                    lock(log).names += 1;
                    true
                }
                id::REQUEST_CONTROLLER_COUNT => {
                    lock(log).counts += 1;
                    note(log, "count request");
                    let p = packet(0, id::REQUEST_CONTROLLER_COUNT, &1u32.to_le_bytes());
                    put_slowly(&mut s, &p, 1, Duration::from_millis(2), stop)
                }
                id::REQUEST_CONTROLLER_DATA => {
                    lock(log).datas += 1;
                    let version = body.get(..4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
                    let p = packet(h.dev_idx, id::REQUEST_CONTROLLER_DATA, &controller.encode(version));
                    note(log, "data request");
                    let ok = put_slowly(&mut s, &p, 16 * 1024, Duration::from_millis(2), stop);
                    note(log, &format!("data reply of {} bytes written: {ok}", p.len()));
                    ok
                }
                id::RGBCONTROLLER_SETCUSTOMMODE => true,
                id::RGBCONTROLLER_UPDATELEDS => {
                    let size = u32::from_le_bytes(body[..4].try_into().unwrap()) as usize;
                    let n = usize::from(u16::from_le_bytes([body[4], body[5]]));
                    let leds = &body[6..];
                    let uniform = leds.chunks_exact(4).all(|c| c == &leds[..4]);
                    let (count, stall, announce) = {
                        let mut l = lock(log);
                        if size != body.len() || n != LEDS as usize || leds.len() != 4 * n || !uniform {
                            l.torn += 1;
                        }
                        l.updates += 1;
                        if l.counts >= 2 {
                            l.updates_after += 1;
                        }
                        let count = l.updates;
                        let stall = count == 3 || count == 6;
                        if stall {
                            l.stalls += 1;
                        }
                        let announce = count == 10;
                        if announce {
                            l.list_updates += 1;
                        }
                        (count, stall, announce)
                    };
                    let _ = count;
                    if stall {
                        // Reads nothing: the client's writes of the next frames block.
                        std::thread::sleep(Duration::from_millis(800));
                    }
                    if announce {
                        let p = packet(0, id::DEVICE_LIST_UPDATED, &[]);
                        put_slowly(&mut s, &p, 9, Duration::from_millis(30), stop)
                    } else {
                        true
                    }
                }
                other => {
                    lock(log).other.push(other);
                    true
                }
            };
            if !ok {
                note(log, "a write failed");
                return;
            }
        }
    }
}

/// P5v9-N2 end to end: answers in fragments (a version reply whose rest comes after the client
/// assumed protocol 0, a count reply byte by byte, 1 MB of controller data in 16 kB pieces),
/// writes that block while the server reads nothing, and a device list update in two pieces.
/// Everything happens on one connection, every frame arrives whole, the device stays connected.
///
/// A frame that arrives torn or a packet the server does not know fails at once. A run in which
/// the machine stood still so long that the connection broke (a second connection) or the run
/// took longer than 30 s is made again, up to three times in all: on a machine with every core
/// busy that happened now and then.
#[test]
fn ok_p5a10_fragments_blocking_writes_and_list_updates_on_one_connection() {
    let mut failed = Vec::new();
    while let Err(e) = fragments_run() {
        failed.push(e);
        assert!(failed.len() < 3, "{failed:#?}");
    }
}

fn fragments_run() -> Result<(), String> {
    let log = Arc::new(Mutex::new(Log { t0: Some(Instant::now()), ..Log::default() }));
    let server = RawServer::start({
        let log = Arc::clone(&log);
        move |s, stop| fragmenting(s, stop, &log)
    });
    let timing = Timing { version_reply: Duration::from_millis(40), ..fast_timing() };
    let mut m = crate::DeviceManager::with_timing(&auto_config(server.port()), timing);
    let start = Instant::now();
    let mut frame = 0u32;
    let mut errors: Vec<String> = Vec::new();
    loop {
        for d in m.devices() {
            if let Some(e) = d.error
                && !errors.contains(&e)
            {
                note(&log, &format!("client error: {e}"));
                errors.push(e);
            }
        }
        frame += 1;
        let v = (frame % 250) as f32 / 255.0;
        m.render(&move |_, _| [v, 0.0, 0.0], 1.0);
        std::thread::sleep(Duration::from_millis(4));
        let done = {
            let l = lock(&log);
            l.counts >= 2 && l.updates_after >= 5
        };
        if done {
            break;
        }
        {
            let l = lock(&log);
            assert!(l.torn == 0 && l.other.is_empty(), "{l:?}");
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err(format!("not done after 30 s: {:?}; devices {:?}", lock(&log), m.devices()));
        }
    }
    let took = start.elapsed();
    let devices = m.devices();
    drop(m);
    let l = lock(&log);
    println!("after {took:?}: {l:?}");
    assert!(l.torn == 0 && l.other.is_empty(), "{l:?}");
    if server.connections() != 1 || l.versions != 1 {
        return Err(format!("{} connections: {l:?}", server.connections()));
    }
    assert_eq!((l.names, l.stalls, l.list_updates), (1, 2, 1), "{l:?}");
    assert_eq!((l.counts, l.datas), (2, 2), "{l:?}");
    assert!(!devices.is_empty());
    assert!(devices.iter().all(|d| d.state == ConnectionState::Connected && d.error.is_none()), "{devices:?}");
    Ok(())
}

/// A connection reset (the server closes with unread input) and a closed connection while the
/// client waits for an answer: each fails the connection with its message, and the client
/// connects again.
#[test]
fn ok_p5a10_a_reset_or_a_close_while_waiting_fails_and_reconnects() {
    let attempt = Arc::new(Mutex::new(0usize));
    let t0 = Instant::now();
    let timeline: Arc<Mutex<Vec<String>>> = Arc::default();
    let server = RawServer::start({
        let attempt = Arc::clone(&attempt);
        let timeline = Arc::clone(&timeline);
        move |mut s, stop| {
            let n = {
                let mut a = lock(&attempt);
                *a += 1;
                *a
            };
            let peer = s.peer_addr().map(|a| a.port()).unwrap_or(0);
            lock(&timeline).push(format!("{:?}: accepted #{n} from port {peer}", t0.elapsed()));
            std::thread::sleep(Duration::from_millis(100));
            if n % 2 == 1 {
                // The version request stays unread: closing resets the connection.
                let mut probe = [0u8; 1];
                s.set_nonblocking(true).unwrap();
                let waiting =
                    s.peek(&mut probe).map_or_else(|e| format!("peek: {e}"), |k| format!("{k} byte(s) waiting"));
                drop(s);
                lock(&timeline).push(format!("{:?}: #{n} dropped ({waiting})", t0.elapsed()));
            } else {
                s.set_nonblocking(true).unwrap();
                let mut b = [0u8; 64];
                let _ = s.read(&mut b);
                let _ = s.shutdown(std::net::Shutdown::Write);
                lock(&timeline).push(format!("{:?}: #{n} shut down", t0.elapsed()));
                hold(s, stop);
                lock(&timeline).push(format!("{:?}: #{n} ended", t0.elapsed()));
            }
        }
    });
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    // Answers are waited for 2 s, not a minute: on a machine with every core busy a reset now
    // and then never reached the client, which then waits for the answer that cannot come.
    let timing = Timing { reply: Duration::from_secs(2), version_reply: Duration::from_secs(2), ..fast_timing() };
    let m = crate::DeviceManager::with_timing(&cfg, timing);
    let mut seen: Vec<String> = Vec::new();
    let mut states = Vec::new();
    let found = poll(WAIT, || {
        let s = status(&m, "Ram");
        if states.last() != Some(&s.state) {
            lock(&timeline).push(format!("{:?}: client {:?}", t0.elapsed(), s.state));
            states.push(s.state);
        }
        if let Some(e) = s.error
            && !seen.contains(&e)
        {
            lock(&timeline).push(format!("{:?}: client error {e}", t0.elapsed()));
            seen.push(e);
        }
        let lost = seen.iter().any(|e| e.contains("lost"));
        let closed = seen.iter().any(|e| e.ends_with("closed the connection"));
        (lost && closed && server.connections() >= 3).then_some(())
    });
    println!("{} connections; errors {seen:?}", server.connections());
    assert!(found.is_some(), "{seen:?}; timeline {:?}", lock(&timeline));
}

/// The stop request reaches a worker that waits for an answer within milliseconds.
#[test]
fn ok_p5a10_shutdown_while_waiting_for_an_answer_is_quick() {
    let server = RawServer::start(hold);
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": server.port(), "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    let m = crate::DeviceManager::with_timing(&cfg, fast_timing());
    wait_for("the connection", WAIT, || (server.connections() > 0).then_some(()));
    std::thread::sleep(Duration::from_millis(200));
    let start = Instant::now();
    m.shutdown();
    let took = start.elapsed();
    println!("shutdown while waiting for an answer: {took:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[cfg(windows)]
fn process_cpu() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the pseudo handle of this process and four valid out-pointers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &raw mut c, &raw mut e, &raw mut k, &raw mut u) }.unwrap();
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Duration::from_nanos((t(k) + t(u)) * 100)
}

/// The CPU time of this process while the OpenRGB worker waits 3 s for an answer (the 1 ms
/// pause of `Conn::recv`), and while a connected client idles. Run alone (`--test-threads 1`).
#[cfg(windows)]
#[test]
#[ignore = "measurement; run alone"]
fn info_p5a10_cpu_while_waiting_for_an_answer_and_while_idle() {
    let silent = RawServer::start(hold);
    let cfg = config(json!({
        "enabled": true,
        "openrgb": { "host": "127.0.0.1", "port": silent.port(), "auto_add": false },
        "devices": [{ "name": "Ram", "backend": "openrgb" }]
    }));
    let m = crate::DeviceManager::with_timing(&cfg, fast_timing());
    wait_for("the connection", WAIT, || (silent.connections() > 0).then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    let (c0, t0) = (process_cpu(), Instant::now());
    std::thread::sleep(Duration::from_secs(3));
    let waiting = (process_cpu() - c0).as_secs_f64() / t0.elapsed().as_secs_f64();
    drop(m);
    drop(silent);

    let server = MockOpenRgb::start(vec![TestController::new("Strip", &[("A", 4)])], Some(3));
    let mut m = manager(&auto_config(server.port()));
    wait_for("colours", WAIT, || {
        m.render(&gradient, 1.0);
        server.last_update(0)
    });
    std::thread::sleep(Duration::from_millis(300));
    let (c0, t0) = (process_cpu(), Instant::now());
    std::thread::sleep(Duration::from_secs(3));
    let idle = (process_cpu() - c0).as_secs_f64() / t0.elapsed().as_secs_f64();
    drop(m);
    println!(
        "CPU of the process: {:.2} % of a core while waiting for an answer, {:.2} % connected and idle (mock included)",
        waiting * 100.0,
        idle * 100.0
    );
    assert!(waiting < 0.05, "{waiting}");
}

/// P5v10-N2: a limiter that lets bursts of two through at half the rate (gaps of two intervals
/// and of none) fails `spaced`; one time taken late (one short gap after a long one) passes.
#[test]
fn p5v10_n2_spaced_catches_bursts_of_two() {
    let min = Duration::from_millis(100);
    let t0 = Instant::now();
    let times: Vec<Instant> = (0..10u32).map(|i| t0 + min * (2 * (i / 2 + i % 2))).collect();
    let gaps: Vec<Duration> = times.windows(2).map(|w| w[1] - w[0]).collect();
    println!("gaps {gaps:?}");
    assert!(gaps.contains(&Duration::ZERO));
    assert!(spaced(&times, min, Duration::from_millis(5)).is_err(), "bursts of two fail");
    // One time taken 60 ms late: the gap before it grows, the one after it shrinks.
    let mut late: Vec<Instant> = (0..10u32).map(|i| t0 + min * i).collect();
    late[4] += Duration::from_millis(60);
    assert!(spaced(&late, min, Duration::from_millis(5)).is_ok());
}

/// The cause of `worker::tests::device_errors_are_warned_once_across_reconnects` failing now and
/// then: with a single scoped subscriber (`with_default`) and no global one, `tracing-core`
/// computes the interest of a callsite that another thread registers first from *that* thread's
/// default (none), caches `never`, and the events of the scoped subscriber at this callsite are
/// lost. Here the other thread registers the callsite between the start of `with_default` and
/// the test's own event, as a parallel test (a worker that warns) can. Run alone: another scoped
/// subscriber alive at the same time hides it.
///
/// P5v10-N4: with the quiet global subscriber of the test program (`crate::test_tracing`), no
/// callsite stays at `never`, and the scoped subscriber sees its event.
#[test]
fn p5v10_n4_a_scoped_subscriber_sees_a_callsite_another_thread_registered() {
    crate::test_tracing::install();
    #[derive(Clone, Default)]
    struct Rec(Arc<Mutex<usize>>);
    impl tracing::Subscriber for Rec {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            *lock(&self.0) += 1;
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }
    fn warn_once() {
        tracing::warn!("review p5a10 probe");
    }
    let rec = Rec::default();
    let (ready, ready_rx) = std::sync::mpsc::channel::<()>();
    let (done, done_rx) = std::sync::mpsc::channel::<()>();
    let other = std::thread::spawn(move || {
        ready_rx.recv().unwrap();
        warn_once();
        done.send(()).unwrap();
    });
    tracing::subscriber::with_default(rec.clone(), || {
        ready.send(()).unwrap();
        done_rx.recv().unwrap();
        warn_once();
    });
    other.join().unwrap();
    assert_eq!(*lock(&rec.0), 1, "the event on the subscriber's own thread was lost");
}

/// Reads one 64-byte message; non-blocking sockets wait with a 1 ms pause.
fn read_msg(s: &mut TcpStream, buf: &mut [u8; 64], blocking: bool) -> bool {
    let mut got = 0;
    while got < buf.len() {
        match s.read(&mut buf[got..]) {
            Ok(0) => return false,
            Ok(n) => got += n,
            Err(e) if !blocking && e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}

/// Is a stall of loopback TCP a matter of the system? Eight loopback pairs play ping-pong with
/// 64-byte messages for `P5A10_PROBE_SECS` seconds (default 20): six read non-blocking with a
/// 1 ms pause (like `Conn::recv` and the mocks), two read blocking without a timeout. Every
/// round trip over 1 s is printed with the time of day. Run next to a loaded machine.
#[test]
#[ignore = "measurement of the system; long"]
fn info_p5a10_loopback_probe() {
    let secs: u64 = std::env::var("P5A10_PROBE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let span = Duration::from_secs(secs);
    let pairs: Vec<_> = (0..8)
        .map(|i| {
            let blocking = i >= 6;
            std::thread::spawn(move || {
                let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                let address = listener.local_addr().unwrap();
                let mut client = TcpStream::connect(address).unwrap();
                let (mut server, _) = listener.accept().unwrap();
                for s in [&client, &server] {
                    s.set_nodelay(true).unwrap();
                    s.set_nonblocking(!blocking).unwrap();
                }
                let echo = std::thread::spawn(move || {
                    let mut buf = [0u8; 64];
                    while read_msg(&mut server, &mut buf, blocking) {
                        if server.write_all(&buf).is_err() {
                            break;
                        }
                    }
                });
                let start = Instant::now();
                let (mut rounds, mut worst, mut slow) = (0u64, Duration::ZERO, 0u32);
                let mut buf = [7u8; 64];
                while start.elapsed() < span {
                    let t = Instant::now();
                    // A 64-byte write always fits the socket buffer, also when non-blocking.
                    client.write_all(&buf).unwrap();
                    assert!(read_msg(&mut client, &mut buf, blocking), "pair {i}: connection ended");
                    let rtt = t.elapsed();
                    rounds += 1;
                    worst = worst.max(rtt);
                    if rtt > Duration::from_secs(1) {
                        slow += 1;
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
                        println!(
                            "pair {i} (blocking {blocking}): a round trip of {rtt:?}, ended at unix {}",
                            now.as_secs()
                        );
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                drop(client);
                let _ = echo.join();
                (i, blocking, rounds, worst, slow)
            })
        })
        .collect();
    for p in pairs {
        let (i, blocking, rounds, worst, slow) = p.join().unwrap();
        println!("pair {i} (blocking {blocking}): {rounds} round trips, the longest {worst:?}, {slow} over 1 s");
    }
}

/// The socket calls of `openrgb::Conn` without the client around them: connect, a blocking write
/// with a write timeout, then a non-blocking read with a 1 ms pause (`blocking == false`) or a
/// blocking read without a timeout. The server closes 100 ms after the accept with the request
/// unread (a reset). Returns how long the client took to see the end, and what it saw.
fn replica_sees_a_reset(blocking: bool) -> (Duration, String) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        drop(s);
    });
    let mut client = TcpStream::connect_timeout(&address, Duration::from_secs(10)).unwrap();
    client.set_nodelay(true).unwrap();
    client.set_write_timeout(Some(WAIT)).unwrap();
    client.set_read_timeout(None).unwrap();
    client.write_all(&packet(0, id::REQUEST_PROTOCOL_VERSION, &3u32.to_le_bytes())).unwrap();
    let t = Instant::now();
    let mut buf = [0u8; 64];
    let seen = if blocking {
        // A watchdog ends a read that would wait for ever.
        let watch = client.try_clone().unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let watchdog = {
            let done = Arc::clone(&done);
            std::thread::spawn(move || {
                let end = Instant::now() + WAIT;
                while !done.load(Ordering::SeqCst) && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if !done.load(Ordering::SeqCst) {
                    let _ = watch.shutdown(std::net::Shutdown::Both);
                }
            })
        };
        let seen = match client.read(&mut buf) {
            Ok(n) => format!("Ok({n})"),
            Err(e) => format!("{:?}: {e}", e.kind()),
        };
        done.store(true, Ordering::SeqCst);
        watchdog.join().unwrap();
        seen
    } else {
        client.set_nonblocking(true).unwrap();
        let end = Instant::now() + WAIT;
        loop {
            match client.read(&mut buf) {
                Ok(n) => break format!("Ok({n})"),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => break format!("{:?}: {e}", e.kind()),
            }
        }
    };
    server.join().unwrap();
    (t.elapsed(), seen)
}

/// Does the system deliver a reset to the socket calls of the client promptly, also under load?
/// Ten resets each for the non-blocking reads of `Conn::recv` and for blocking reads.
#[test]
#[ignore = "measures the system; a reset came late once with every core busy"]
fn ok_p5a10_a_replica_of_the_client_sees_resets_promptly() {
    let mut slow = Vec::new();
    for blocking in [false, true] {
        let mut worst = Duration::ZERO;
        for _ in 0..10 {
            let (took, seen) = replica_sees_a_reset(blocking);
            worst = worst.max(took);
            if took > Duration::from_secs(2) {
                slow.push(format!("blocking {blocking}: {seen} after {took:?}"));
            }
        }
        println!("replica (blocking {blocking}): the slowest reset seen after {worst:?}");
    }
    assert!(slow.is_empty(), "{slow:?}");
}

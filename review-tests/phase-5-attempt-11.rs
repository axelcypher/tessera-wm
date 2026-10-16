//! Review phase 5, attempt 11: reading after the deadline (P5v10-N3, `Conn::recv`) and the
//! staggered connects of `net::connect` ("Happy Eyeballs"). Loopback sockets and 192.0.2.1
//! (TEST-NET-1, never answers) only; no device.
//!
//! Run temporarily as `crates/rgb/src/openrgb/review_p5a11.rs` (with `#[cfg(test)] mod
//! review_p5a11;` in `openrgb/mod.rs`, a child module sees the private `Conn`):
//!
//! ```text
//! cargo +1.97.0 test -p tessera-rgb --lib review_p5a11 -- --nocapture --test-threads 1
//! ```

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::Conn;
use super::protocol::testing::packet;
use crate::net::{self, Service};
use crate::worker::WorkerError;

fn pair() -> (Conn, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let client = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    let (server, _) = listener.accept().unwrap();
    (Conn::new(client, "test", Duration::from_secs(60)).unwrap(), server)
}

/// The threads of this process (Windows: `Get-Process`).
fn threads() -> Option<usize> {
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).Threads.Count", std::process::id())])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// A server that sends foreign packets without a pause (a broken or hostile peer) while the
/// client waits for a reply that never comes: before P5v10-N3 the wait ended at the deadline;
/// now `recv` reads first and checks the deadline only after a read that found nothing, so it
/// never ends while data keeps coming (only the stop flag ends it).
#[test]
fn bug_p5a11_a_flood_of_foreign_packets_outlasts_the_deadline() {
    let (mut conn, mut server) = pair();
    let flood = {
        let mut block = Vec::new();
        while block.len() < 64 * 1024 {
            block.extend_from_slice(&packet(0, 9999, &[7; 100]));
        }
        std::thread::spawn(move || while server.write_all(&block).is_ok() {})
    };
    let stop = Arc::new(AtomicBool::new(false));
    let watchdog = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            stop.store(true, Ordering::Release);
        })
    };
    let t = Instant::now();
    let result = conn.reply(40, None, Instant::now() + Duration::from_millis(200), &stop);
    let took = t.elapsed();
    drop(conn);
    let _ = flood.join();
    watchdog.join().unwrap();
    eprintln!("reply with a 200 ms deadline during a flood: {result:?} after {took:?}");
    assert!(matches!(result, Ok(None)) && took < Duration::from_secs(2), "{result:?} after {took:?}");
}

/// A server on 127.0.0.1 only, reached through `localhost` (`::1` first): every connect leaves
/// the attempt on `::1` running until Windows reports its refusal (about 2 s). Twenty connects
/// in a row: the threads that are left, right after and 3 s later (printed; they must be gone).
#[test]
fn info_p5a11_threads_left_by_connects_to_an_ipv4_only_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepted = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicBool::new(false));
    listener.set_nonblocking(true).unwrap();
    let acceptor = {
        let (accepted, done) = (Arc::clone(&accepted), Arc::clone(&done));
        std::thread::spawn(move || {
            let mut keep = Vec::new();
            while !done.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((s, _)) => {
                        accepted.fetch_add(1, Ordering::SeqCst);
                        keep.push(s);
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        })
    };
    let Some(before) = threads() else { return };
    let stop = AtomicBool::new(false);
    let t = Instant::now();
    let mut streams = Vec::new();
    for _ in 0..20 {
        streams.push(net::connect("localhost", port, Duration::from_secs(2), Service::OpenRgb, &stop).unwrap());
    }
    let took = t.elapsed();
    let right_after = threads().unwrap_or(0);
    std::thread::sleep(Duration::from_secs(3));
    let later = threads().unwrap_or(0);
    std::thread::sleep(Duration::from_millis(200));
    done.store(true, Ordering::SeqCst);
    acceptor.join().unwrap();
    eprintln!(
        "20 connects in {took:?}; threads: before {before}, right after {right_after}, 3 s later {later}; accepted {}",
        accepted.load(Ordering::SeqCst)
    );
    assert_eq!(accepted.load(Ordering::SeqCst), 20, "one connection per connect");
    assert!(later <= before + 1, "threads left: {before} -> {later}");
}

/// A host that never answers (TEST-NET-1): every connect lasts its limit, its attempt ends with
/// it; a stop request ends `connect` at once and leaves the attempt until its limit. Repeated
/// quickly (a worker stopped and started again by configuration changes): the threads that are
/// left (printed; bounded by the limit).
#[test]
fn info_p5a11_threads_with_an_unreachable_host_and_stop_requests() {
    let Some(before) = threads() else { return };
    let limit = Duration::from_millis(400);
    let stop = AtomicBool::new(false);
    let t = Instant::now();
    let err = net::connect("192.0.2.1", 9, limit, Service::Wled, &stop).unwrap_err();
    eprintln!("unreachable: {err:?} after {:?}", t.elapsed());
    // Stopped after 20 ms, twenty times in a row.
    let mut peak = 0;
    for _ in 0..20 {
        let stop = Arc::new(AtomicBool::new(false));
        let stopper = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                stop.store(true, Ordering::Release);
            })
        };
        let t = Instant::now();
        let r = net::connect("192.0.2.1", 9, limit, Service::Wled, &stop);
        let took = t.elapsed();
        stopper.join().unwrap();
        assert!(matches!(r, Err(WorkerError::Stopped)) || matches!(r, Err(WorkerError::Failed(_))), "{r:?}");
        assert!(took < Duration::from_millis(150), "stop answered after {took:?}");
    }
    if let Some(n) = threads() {
        peak = peak.max(n);
    }
    std::thread::sleep(limit + Duration::from_millis(600));
    let later = threads().unwrap_or(0);
    eprintln!(
        "threads: before {before}, after 20 stopped connects {peak}, {:?} later {later}",
        limit + Duration::from_millis(600)
    );
    assert!(later <= before + 1, "threads left: {before} -> {later}");
}

/// Listeners on 127.0.0.1 and ::1 with the same port: `localhost` connects once per call (the
/// first attempt wins at once, no second connection reaches the server).
#[test]
fn ok_p5a11_no_second_connection_when_both_families_listen() {
    let v4 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = v4.local_addr().unwrap().port();
    let Ok(v6) = TcpListener::bind(("::1", port)) else {
        eprintln!("[::1]:{port} not free; skipped");
        return;
    };
    let stop = AtomicBool::new(false);
    let mut streams = Vec::new();
    for _ in 0..30 {
        streams.push(net::connect("localhost", port, Duration::from_secs(2), Service::OpenRgb, &stop).unwrap());
    }
    std::thread::sleep(Duration::from_millis(500));
    let count = |l: &TcpListener| {
        l.set_nonblocking(true).unwrap();
        let mut n = 0;
        while l.accept().is_ok() {
            n += 1;
        }
        n
    };
    let (n4, n6) = (count(&v4), count(&v6));
    eprintln!("30 connects: {n4} on 127.0.0.1, {n6} on ::1");
    assert_eq!(n4 + n6, 30);
}

//! Review phase 5, attempt 9 (`docs/reviews/phase-5-attempt-9.md`): do the hardened test mocks
//! keep their teeth, and what does a read with a timeout do to a Windows socket (P5v9-N2)?
//! Adopted from `review-tests/phase-5-attempt-9.rs`.
//!
//! Loopback sockets and simulated HID devices only; no real device.
//!
//! The measurement `info_p5a9_reads_with_a_timeout_lose_no_data` reads with `SO_RCVTIMEO` as the
//! OpenRGB client did before P5v9-N2; it shows the behaviour of the system that made the client
//! read non-blocking instead, and stays ignored (it may fail, and takes 20 s). The client itself
//! is checked by `openrgb::tests::short_waits_lose_no_packet`.
//!
//! Changed against the original: `ok_p5a9_a_violation_in_the_openrgb_mock_still_fails_the_test`
//! waits until the mock's connection failed its check (`MockOpenRgb::poisoned`) instead of 300 ms.

#![allow(clippy::unwrap_used, clippy::print_stdout)]

use std::io::{self, Write};
use std::net::TcpStream;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::support::*;
use crate::hid::{HidBus, HidDevice};
use crate::openrgb::protocol::packet as id;
use crate::openrgb::protocol::testing::{TestController, packet};

/// A protocol violation the OpenRGB mock asserts on (an `UPDATELEDS` whose size field does not
/// match its body) still fails the test: the connection thread panics, the mock's state stays
/// readable for the test (no cascade of `PoisonError`s), and dropping the mock panics.
#[test]
fn ok_p5a9_a_violation_in_the_openrgb_mock_still_fails_the_test() {
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let server = MockOpenRgb::start(vec![TestController::new("Strip", &[("A", 3)])], Some(3));
        let mut s = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        s.write_all(&packet(0, id::RGBCONTROLLER_UPDATELEDS, &[99, 0, 0, 0, 0, 0])).unwrap();
        let deadline = Instant::now() + WAIT;
        // The connection thread dies on the assertion (it holds the state then, which poisons
        // it); the state stays readable meanwhile. Waited for instead of a fixed 300 ms, which a
        // loaded machine may not give the mock.
        while !server.poisoned() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let events = server.events().len();
        println!("the test still reads the mock after its panic: {events} event(s)");
        drop(s);
        drop(server);
    }));
    assert!(outcome.is_err(), "a panicking connection of the mock must fail the test");
}

/// Does a read with a timeout (`SO_RCVTIMEO`, as `openrgb::Conn::recv` uses it in slices of
/// 1–250 ms) lose data on Windows when it times out just as data arrives? Eight loopback pairs;
/// the writers send numbered 64-byte frames at random 0–2 ms gaps, the readers read with a
/// 1 ms timeout and check that every frame arrives, in order. Measured (attempt 9, no other
/// load): in 3 of 8 pairs a read failed after 5,000-9,000 timed-out reads with os error 997
/// (`ERROR_IO_PENDING`, "overlapped I/O operation is in progress"); in an earlier run one pair
/// stopped receiving (1,025 frames sent were never read in the remaining 2 s).
#[test]
#[ignore = "measures the socket behaviour of this machine for 20 s"]
fn info_p5a9_reads_with_a_timeout_lose_no_data() {
    use std::io::Read;
    use std::net::TcpListener;
    let span = Duration::from_secs(20);
    let pairs: Vec<_> = (0..8u64)
        .map(|seed| {
            std::thread::spawn(move || {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let port = listener.local_addr().unwrap().port();
                let writer = std::thread::spawn(move || {
                    let (mut s, _) = listener.accept().unwrap();
                    s.set_nodelay(true).unwrap();
                    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
                    let start = Instant::now();
                    let mut n: u32 = 0;
                    while start.elapsed() < span {
                        let mut frame = [0u8; 64];
                        frame[..4].copy_from_slice(&n.to_le_bytes());
                        if s.write_all(&frame).is_err() {
                            break;
                        }
                        n += 1;
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        let gap = x % 2001;
                        if gap > 0 {
                            std::thread::sleep(Duration::from_micros(gap));
                        }
                    }
                    n
                });
                let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (mut expected, mut gaps, mut timeouts) = (0u32, 0u32, 0u64);
                let mut error = None;
                let mut last_data = Duration::ZERO;
                let start = Instant::now();
                while start.elapsed() < span + Duration::from_secs(2) {
                    c.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
                    match c.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(k) => {
                            buf.extend_from_slice(&chunk[..k]);
                            last_data = start.elapsed();
                        }
                        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                            timeouts += 1;
                        }
                        Err(e) => {
                            error = Some(e.to_string());
                            break;
                        }
                    }
                    while buf.len() >= 64 {
                        let n = u32::from_le_bytes(buf[..4].try_into().unwrap());
                        if n != expected {
                            gaps += 1;
                        }
                        expected = n + 1;
                        buf.drain(..64);
                    }
                }
                drop(c);
                let sent = writer.join().unwrap();
                (sent, expected, gaps, timeouts, buf.len(), error, last_data)
            })
        })
        .collect();
    let mut lost = 0;
    for p in pairs {
        let (sent, received, gaps, timeouts, rest, error, last) = p.join().unwrap();
        println!(
            "sent {sent}, received up to {received}, gaps {gaps}, timed-out reads {timeouts}, rest {rest} bytes, last data after {last:?}, error {error:?}"
        );
        lost += gaps + u32::from(received != sent) + u32::from(rest != 0) + u32::from(error.is_some());
    }
    assert_eq!(lost, 0, "data was lost or reordered after timed-out reads");
}

/// A simulated HID device that panics on a report (as the simulators do on a forbidden command).
struct Strict;

impl super::support::SimDevice for Strict {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_ne!(data.first(), Some(&0xFF), "forbidden report");
        Ok(())
    }
}

fn device() -> HidDevice {
    HidDevice {
        vid: 0x1234,
        pid: 0x5678,
        usage_page: 0xFF00,
        usage: 1,
        interface: None,
        manufacturer: String::new(),
        product: "Strict".into(),
        input_len: 0,
        output_len: 65,
        feature_len: 0,
        path: "sim".into(),
    }
}

/// A forbidden report on a backend thread (through `SimLink`, which now locks poison-tolerant):
/// the simulator's mutex is still poisoned, so a test that reads the simulator with
/// `.lock().unwrap()` (all simulator tests do) fails; other writes through the link no longer
/// panic as a consequence (no cascade).
#[test]
fn ok_p5a9_a_forbidden_report_on_a_backend_thread_still_poisons_the_simulator() {
    let sim: Arc<Mutex<dyn super::support::SimDevice>> = Arc::new(Mutex::new(Strict));
    let bus = SimBus { hid: vec![(device(), sim.clone())], usb: Vec::new() };
    let mut link = bus.open(&device()).unwrap();
    let mut second = bus.open(&device()).unwrap();
    let backend = std::thread::spawn(move || {
        let _ = link.write(&[0xFF, 1, 2]);
    });
    assert!(backend.join().is_err(), "the forbidden report panics the backend thread");
    assert!(sim.lock().is_err(), "the simulator's mutex is poisoned for the test");
    assert!(second.write(&[0, 1, 2]).is_ok(), "the other link goes on without a PoisonError");
}

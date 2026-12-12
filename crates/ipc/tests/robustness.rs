//! Robustness of the IPC transport: timeouts, size limits, error handling and notifications.
//!
//! These tests use the Unix socket transport; the Windows named pipe transport shares the
//! connection handling (`handle_connection`) and is compiled and linted for Windows.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use tessera_ipc::{
    Client, ClientError, EVENT_LAGGED, Notification, Peer, Reply, Request, Response, ServeOptions, endpoint,
    serve_with_options,
};
use tokio::sync::broadcast;

struct Server {
    service: String,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
        let _ = std::fs::remove_file(endpoint(&self.service));
    }
}

/// Starts a server whose handler answers `ping`, echoes commands, panics on `command = "panic"`,
/// sleeps on `command = "sleep"`, reports the peer for `state` and subscribes on `subscribe`.
fn start(name: &str, options: ServeOptions, notifications: broadcast::Sender<Notification>) -> Server {
    let service = format!("robust-{name}-{}", std::process::id());
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let svc = service.clone();
    runtime.spawn(async move {
        let result = serve_with_options(
            &svc,
            options,
            |req: Request, peer: Peer| async move {
                match req {
                    Request::Ping => Reply::Response(Response::pong(env!("CARGO_PKG_VERSION"))),
                    Request::Subscribe => Reply::Subscribe,
                    Request::Command { command } if command == "panic" => panic!("handler panic (test)"),
                    Request::Command { command } if command == "sleep" => {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        Reply::Response(Response::ok())
                    }
                    Request::Command { command } => Reply::Response(Response::Text { text: command }),
                    Request::State => {
                        Reply::Response(Response::Text { text: format!("{:?}|{:?}", peer.pid, peer.elevated) })
                    }
                    Request::Query { .. }
                    | Request::CommunityRules
                    | Request::UpdateCommunityRules
                    | Request::DesktopIcons
                    | Request::UpdateStatus
                    | Request::CheckForUpdate
                    | Request::InstallUpdate { .. } => Reply::Response(Response::error("unsupported")),
                }
            },
            notifications,
        )
        .await;
        eprintln!("server stopped: {result:?}");
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while UnixStream::connect(endpoint(&service)).is_err() {
        assert!(Instant::now() < deadline, "server did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    Server { service, runtime: Some(runtime) }
}

fn channel() -> broadcast::Sender<Notification> {
    broadcast::channel(16).0
}

fn raw(server: &Server) -> UnixStream {
    let s = UnixStream::connect(endpoint(&server.service)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s
}

fn read_line(stream: &UnixStream) -> String {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

#[test]
fn client_requests_time_out() {
    // M8: a server that accepts but never answers must not block the client forever.
    let path = endpoint(&format!("robust-mute-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let accept = std::thread::spawn(move || listener.accept().map(|(s, _)| s));
    let mut client = Client::connect(&format!("robust-mute-{}", std::process::id()), Duration::from_secs(1)).unwrap();
    assert_eq!(client.timeout(), Some(tessera_ipc::DEFAULT_IO_TIMEOUT));
    client.set_timeout(Some(Duration::from_millis(300))).unwrap();
    let _held = accept.join().unwrap().unwrap();
    let started = Instant::now();
    let err = client.request(&Request::Ping).unwrap_err();
    assert!(matches!(err, ClientError::Timeout { .. }), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_late_response_is_never_taken_for_the_next_request() {
    // After a timeout the client reconnects, so the answer to the timed out request (which
    // arrives later on the old connection) cannot be mistaken for the next answer.
    let server = start("late", ServeOptions::default(), channel());
    let mut client = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    client.set_timeout(Some(Duration::from_millis(300))).unwrap();
    let err = client.request(&Request::Command { command: "sleep".into() }).unwrap_err();
    assert!(matches!(err, ClientError::Timeout { .. }), "{err:?}");
    client.set_timeout(Some(Duration::from_secs(10))).unwrap();
    assert_eq!(
        client.request(&Request::Command { command: "echo".into() }).unwrap(),
        Response::Text { text: "echo".into() }
    );
}

#[test]
fn silent_and_idle_connections_are_closed() {
    let options = ServeOptions {
        first_request_timeout: Duration::from_millis(300),
        idle_timeout: Duration::from_millis(600),
        ..ServeOptions::default()
    };
    let server = start("idle", options, channel());
    // No request at all: closed after the first request timeout.
    let mut silent = raw(&server);
    let started = Instant::now();
    let mut buf = [0u8; 16];
    assert_eq!(silent.read(&mut buf).unwrap(), 0, "the server closed the connection");
    assert!(started.elapsed() < Duration::from_secs(3));
    // A partial request does not keep the connection open either (slowloris).
    let mut partial = raw(&server);
    partial.write_all(b"{\"type\":").unwrap();
    assert_eq!(partial.read(&mut buf).unwrap(), 0);
    // After a request, the connection stays usable until it is idle for the idle timeout.
    let mut active = raw(&server);
    active.write_all(b"{\"type\":\"ping\"}\n").unwrap();
    assert!(read_line(&active).contains("pong"));
    let started = Instant::now();
    let mut rest = Vec::new();
    active.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty());
    assert!(started.elapsed() >= Duration::from_millis(400), "idle timeout, not first request timeout");
}

#[test]
fn oversized_requests_get_an_error_response() {
    let server = start("oversize", ServeOptions::default(), channel());
    let stream = raw(&server);
    let mut writer = stream.try_clone().unwrap();
    let big = std::thread::spawn(move || {
        let mut line = vec![b'x'; 2 * 1024 * 1024];
        line.push(b'\n');
        writer.write_all(&line)
    });
    let response: Response = serde_json::from_str(&read_line(&stream)).unwrap();
    assert!(matches!(&response, Response::Error { message } if message.contains("too large")), "{response:?}");
    big.join().unwrap().unwrap();
    // The client refuses to send such requests at all.
    let mut client = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    let err = client.request(&Request::Command { command: "x".repeat(100_000) }).unwrap_err();
    assert!(matches!(err, ClientError::Protocol(ref m) if m.contains("too large")), "{err:?}");
    assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
}

#[test]
fn server_survives_misbehaving_clients() {
    let server = start("survive", ServeOptions::default(), channel());
    // Many connections that hang up immediately or send garbage.
    for i in 0..300 {
        let mut s = raw(&server);
        match i % 3 {
            0 => drop(s),
            1 => {
                let _ = s.write_all(b"\xff\xfe\xfd\n");
            }
            _ => {
                let _ = s.write_all(b"{not json}\n");
            }
        }
    }
    // A panicking handler only ends its own connection.
    let mut panicking = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    panicking.set_timeout(Some(Duration::from_secs(2))).unwrap();
    assert!(panicking.request(&Request::Command { command: "panic".into() }).is_err());
    // Requests on other connections still work.
    let mut client = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
    assert_eq!(
        client.request(&Request::Command { command: "focus left".into() }).unwrap(),
        Response::Text { text: "focus left".into() }
    );
    // Invalid requests get an error but keep the connection usable.
    assert!(matches!(client.request(&serde_json::json!({"type": "bogus"})).unwrap(), Response::Error { .. }));
    assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
}

#[test]
fn slow_handlers_do_not_block_other_clients() {
    let server = start("slow", ServeOptions::default(), channel());
    let service = server.service.clone();
    let slow = std::thread::spawn(move || {
        let mut c = Client::connect(&service, Duration::from_secs(1)).unwrap();
        c.request(&Request::Command { command: "sleep".into() })
    });
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    let mut client = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(slow.join().unwrap().is_ok());
}

#[test]
fn handler_receives_the_peer() {
    let server = start("peer", ServeOptions::default(), channel());
    let mut client = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    let Response::Text { text } = client.request(&Request::State).unwrap() else { panic!("unexpected response") };
    // SAFETY: getuid has no preconditions.
    let root = unsafe { getuid() } == 0;
    assert_eq!(text, format!("{:?}|{:?}", Some(std::process::id()), Some(root)));
}

#[test]
fn notifications_reach_every_subscriber_and_lag_is_reported() {
    let (tx, _) = broadcast::channel(4);
    let server = start("notify", ServeOptions::default(), tx.clone());
    let mut fast =
        Client::connect(&server.service, Duration::from_secs(1)).unwrap().subscribe(&Request::Subscribe).unwrap();
    let mut slow =
        Client::connect(&server.service, Duration::from_secs(1)).unwrap().subscribe(&Request::Subscribe).unwrap();
    fast.set_timeout(Some(Duration::from_secs(5))).unwrap();
    slow.set_timeout(Some(Duration::from_secs(5))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while tx.receiver_count() == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    tx.send(Notification { event: "focus".into(), state: None, data: None }).unwrap();
    assert_eq!(fast.next_notification().unwrap().event, "focus");
    assert_eq!(slow.next_notification().unwrap().event, "focus");
    // Flood the channel faster than the forwarder can keep up (capacity 4).
    for i in 0..2000 {
        let _ = tx.send(Notification { event: format!("n{i}"), state: None, data: None });
    }
    let mut lagged = false;
    for n in slow.by_ref().take(2100) {
        let n = n.unwrap();
        if n.event == EVENT_LAGGED {
            assert!(n.data.unwrap()["skipped"].as_u64().unwrap() > 0);
            lagged = true;
            break;
        }
        if n.event == "n1999" {
            break;
        }
    }
    assert!(lagged, "a lagging subscriber is told that notifications were dropped");
}

unsafe extern "C" {
    fn getuid() -> u32;
}

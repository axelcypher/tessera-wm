//! Tests of the Windows named pipe transport (run on Windows, e.g. in CI on `windows-latest`).
//!
//! Every endpoint here is in a namespace of its own ([`isolate`]): a Tessera that runs on the same
//! machine is never reached.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

use tessera_ipc::{
    Client, ClientError, Notification, Peer, Reply, Request, Response, ServeOptions, endpoint, isolate,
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
    }
}

fn start(name: &str, options: ServeOptions, notifications: broadcast::Sender<Notification>) -> Server {
    assert!(isolate().is_some());
    let service = format!("wintest-{name}-{}", std::process::id());
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let svc = service.clone();
    runtime.spawn(async move {
        let _ = serve_with_options(
            &svc,
            options,
            |req: Request, peer: Peer| async move {
                match req {
                    Request::Ping => Reply::Response(Response::pong(env!("CARGO_PKG_VERSION"))),
                    Request::Subscribe => Reply::Subscribe,
                    Request::State => Reply::Response(Response::Text {
                        text: format!("{:?}|{:?}|{:?}", peer.pid, peer.elevated.is_some(), peer.integrity.is_some()),
                    }),
                    Request::Command { command } => Reply::Response(Response::Text { text: command }),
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
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if Client::connect(&service, Duration::from_millis(100)).is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "server did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    Server { service, runtime: Some(runtime) }
}

/// A raw client that uses the standard library (no identity check). Like every pipe client it
/// retries while all server instances are busy (`ERROR_PIPE_BUSY`): the server creates the next
/// instance only after it accepted the previous connection.
fn raw(server: &Server) -> std::fs::File {
    const PIPE_BUSY: i32 = 231;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(endpoint(&server.service)) {
            Ok(file) => return file,
            Err(e) if e.raw_os_error() == Some(PIPE_BUSY) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("cannot open the pipe: {e}"),
        }
    }
}

#[test]
fn pipe_name_contains_session_and_user() {
    let namespace = isolate().unwrap();
    let name = endpoint("wm");
    assert!(name.starts_with(&format!(r"\\.\pipe\tessera-{namespace}.wm-")), "{name}");
    assert!(name.contains("-S-1-5-"), "the user SID is part of the name: {name}");
}

#[test]
fn requests_peer_identity_and_subscriptions() {
    let (tx, _) = broadcast::channel(16);
    let server = start("basic", ServeOptions::default(), tx.clone());
    let mut client = Client::connect(&server.service, Duration::from_secs(1)).unwrap();
    assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
    assert_eq!(
        client.request(&Request::State).unwrap(),
        Response::Text { text: format!("{:?}|true|true", Some(std::process::id())) },
        "the server knows the client's pid, elevation and integrity"
    );
    let mut sub =
        Client::connect(&server.service, Duration::from_secs(1)).unwrap().subscribe(&Request::Subscribe).unwrap();
    sub.set_timeout(Some(Duration::from_secs(5))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while tx.receiver_count() == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    tx.send(Notification { event: "focus".into(), state: None, data: None }).unwrap();
    assert_eq!(sub.next_notification().unwrap().event, "focus");
}

#[test]
fn client_requests_time_out() {
    // A pipe server that accepts connections but never answers.
    assert!(isolate().is_some());
    let service = format!("wintest-mute-{}", std::process::id());
    let name = endpoint(&service);
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(1).build().unwrap();
    let server = runtime.block_on(async {
        tokio::net::windows::named_pipe::ServerOptions::new().first_pipe_instance(true).create(&name).unwrap()
    });
    let accept = runtime.spawn(async move {
        server.connect().await.unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(server);
    });
    let mut client = Client::connect(&service, Duration::from_secs(1)).unwrap();
    client.set_timeout(Some(Duration::from_millis(300))).unwrap();
    let started = Instant::now();
    let err = client.request(&Request::Ping).unwrap_err();
    assert!(matches!(err, ClientError::Timeout { .. }), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    accept.abort();
    runtime.shutdown_background();
}

#[test]
fn silent_connections_are_closed_and_the_server_keeps_serving() {
    let options = ServeOptions { first_request_timeout: Duration::from_millis(300), ..ServeOptions::default() };
    let server = start("silent", options, broadcast::channel(4).0);
    let mut silent = raw(&server);
    let mut buf = [0u8; 8];
    // The server closes the connection; std maps the broken pipe to end of file.
    assert_eq!(silent.read(&mut buf).unwrap_or(0), 0);
    // Many connections that disconnect immediately do not stop the server.
    for _ in 0..100 {
        drop(raw(&server));
    }
    let mut client = Client::connect(&server.service, Duration::from_secs(2)).unwrap();
    assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
}

#[test]
fn oversized_requests_get_an_error_response() {
    let server = start("oversize", ServeOptions::default(), broadcast::channel(4).0);
    let mut pipe = raw(&server);
    let mut line = vec![b'x'; 256 * 1024];
    line.push(b'\n');
    pipe.write_all(&line).unwrap();
    let mut response = String::new();
    BufReader::new(pipe).read_line(&mut response).unwrap();
    assert!(response.contains("too large"), "{response}");
}

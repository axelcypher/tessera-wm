//! TCP helpers: name resolution, connecting with timeouts and human-readable error messages.

use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::Problem;
use crate::worker::{Failure, WorkerError};

/// The kind of peer, which selects the troubleshooting hint of error messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Service {
    OpenRgb,
    Wled,
    Razer,
    Nanoleaf,
}

impl Service {
    fn refused_hint(self) -> &'static str {
        match self {
            Self::OpenRgb => "is the OpenRGB SDK server enabled?",
            Self::Wled => "is the WLED controller online?",
            Self::Razer => "is Razer Synapse with Chroma Connect (the Chroma SDK) running?",
            Self::Nanoleaf => "is the Nanoleaf controller online?",
        }
    }
}

/// `host:port`, with brackets around IPv6 addresses.
pub(crate) fn peer(host: &str, port: u16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

/// Resolves `host` (this may block in the system resolver; only workers call it).
pub(crate) fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, WorkerError> {
    match (host, port).to_socket_addrs() {
        Ok(addrs) => {
            let addrs: Vec<SocketAddr> = addrs.collect();
            if addrs.is_empty() {
                Err(WorkerError::problem(Problem::NameNotResolved, format!("'{host}' did not resolve to any address")))
            } else {
                Ok(addrs)
            }
        }
        Err(e) => Err(WorkerError::problem(Problem::NameNotResolved, format!("cannot resolve '{host}': {e}"))),
    }
}

/// How long a connection attempt runs alone before the next address is tried as well (RFC 8305,
/// "Happy Eyeballs", recommends 250 ms).
const ATTEMPT_DELAY: Duration = Duration::from_millis(250);

/// How often a waiting [`connect`] looks at the stop flag.
const STOP_POLL: Duration = Duration::from_millis(50);

/// Connects to the first address of `host` that accepts within `timeout` (for all addresses
/// together).
///
/// The addresses are tried in the resolver's order, each one [`ATTEMPT_DELAY`] after the one
/// before or as soon as that one failed, while the earlier ones keep trying ("Happy Eyeballs",
/// RFC 8305). `localhost` resolves to `::1` first on Windows, and a server that listens on IPv4
/// only (OpenRGB often does) refuses `::1` only after about two seconds of SYN retries: with the
/// attempts in a row, every connection to such a server took two seconds. An attempt that
/// succeeds after another one did is closed again.
pub(crate) fn connect(
    host: &str,
    port: u16,
    timeout: Duration,
    service: Service,
    stop: &AtomicBool,
) -> Result<TcpStream, WorkerError> {
    let addrs = resolve(host, port)?;
    let deadline = Instant::now() + timeout;
    let (tx, rx) = mpsc::channel::<(SocketAddr, io::Result<TcpStream>)>();
    let (mut started, mut finished) = (0, 0);
    let mut next_start = Instant::now();
    let mut last: Option<(io::Error, bool)> = None;
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(WorkerError::Stopped);
        }
        let now = Instant::now();
        let left = deadline.saturating_duration_since(now);
        if started < addrs.len() && now >= next_start && !left.is_zero() {
            let addr = addrs[started];
            let sender = tx.clone();
            let spawned = std::thread::Builder::new().name("tessera-rgb-connect".into()).spawn(move || {
                let _ = sender.send((addr, TcpStream::connect_timeout(&addr, left)));
            });
            if let Err(e) = spawned {
                // No thread for it: this address counts as failed.
                last = Some((e, addr.ip().is_loopback()));
                finished += 1;
            }
            started += 1;
            next_start = now + ATTEMPT_DELAY;
        }
        if finished == addrs.len() || left.is_zero() {
            break;
        }
        let mut wait = left.min(STOP_POLL);
        if started < addrs.len() {
            wait = wait.min(next_start.saturating_duration_since(now));
        }
        match rx.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok((_, Ok(stream))) => return Ok(stream),
            Ok((addr, Err(e))) => {
                last = Some((e, addr.ip().is_loopback()));
                finished += 1;
                // The next address need not wait any longer.
                next_start = Instant::now();
            }
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }
    let peer = peer(host, port);
    // Without any attempt that ended: the time ran out.
    let (e, loopback) = last.unwrap_or_else(|| {
        let loopback = addrs.iter().all(|a| a.ip().is_loopback());
        (io::Error::from(io::ErrorKind::TimedOut), loopback)
    });
    Err(WorkerError::Failed(connect_error(&e, &peer, timeout, service, loopback)))
}

/// Describes a failed connection attempt to `peer` (`loopback`: an address of this machine).
pub(crate) fn connect_error(e: &io::Error, peer: &str, timeout: Duration, service: Service, loopback: bool) -> Failure {
    let refused =
        || Failure::new(Problem::Refused, format!("connection refused by {peer} – {}", service.refused_hint()));
    match e.kind() {
        io::ErrorKind::ConnectionRefused => refused(),
        // Windows retries a refused connection for about two seconds before it reports the
        // refusal, so a connect timeout to this machine almost always means that nothing
        // listens on the port; firewalls do not drop loopback traffic.
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock if loopback => refused(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Failure::new(
            Problem::Unreachable,
            format!(
                "no answer from {peer} within {} ms – is the device on and the network working (and the port                  allowed by the firewall)?",
                timeout.as_millis()
            ),
        ),
        io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => {
            Failure::new(Problem::Unreachable, format!("{peer} is unreachable – check the address and the network"))
        }
        _ => Failure::new(Problem::Unreachable, format!("cannot connect to {peer}: {e}")),
    }
}

/// Whether a socket error means "no data within the timeout" rather than a broken connection
/// (`WouldBlock` on Unix, `TimedOut` on Windows).
pub(crate) fn is_timeout(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

/// A port of 127.0.0.1 that refuses connections for as long as this value lives (tests).
///
/// It is the local end of a connection: no listener can take the port meanwhile. A port that a
/// listener used and closed again (bound and dropped) is free for the next listener of any test
/// running in parallel, and on a loaded machine one did get it: the test that expected a refusal
/// then reached the server of another test, and that server got foreign requests.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct ClosedPort {
    port: u16,
    _ends: (std::net::TcpStream, std::net::TcpStream),
}

#[cfg(test)]
impl ClosedPort {
    pub(crate) fn new() -> Self {
        // On a loaded machine a test hung here once, in a blocking accept (the only call without
        // a bound): the accept is bounded now, and the pair is made again.
        for _ in 0..10 {
            if let Some(port) = Self::pair() {
                return port;
            }
        }
        panic!("cannot connect two sockets on 127.0.0.1");
    }

    fn pair() -> Option<Self> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
        let client = TcpStream::connect_timeout(&listener.local_addr().ok()?, Duration::from_secs(5)).ok()?;
        listener.set_nonblocking(true).ok()?;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let server = loop {
            match listener.accept() {
                Ok((server, _)) => break server,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return None,
            }
        };
        Some(Self { port: client.local_addr().ok()?.port(), _ends: (client, server) })
    }

    pub(crate) const fn port(&self) -> u16 {
        self.port
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn peer_brackets_ipv6() {
        assert_eq!(peer("127.0.0.1", 6742), "127.0.0.1:6742");
        assert_eq!(peer("::1", 80), "[::1]:80");
    }

    #[test]
    fn refused_connection_has_a_helpful_message() {
        let closed = ClosedPort::new();
        let port = closed.port();
        let stop = AtomicBool::new(false);
        let err = connect("127.0.0.1", port, Duration::from_secs(1), Service::OpenRgb, &stop).unwrap_err();
        assert_eq!(
            err,
            WorkerError::problem(
                Problem::Refused,
                format!("connection refused by 127.0.0.1:{port} – is the OpenRGB SDK server enabled?")
            )
        );
        let stop = AtomicBool::new(true);
        assert!(matches!(
            connect("127.0.0.1", port, Duration::from_secs(1), Service::Wled, &stop),
            Err(WorkerError::Stopped)
        ));
    }

    #[test]
    fn error_texts() {
        let t = Duration::from_millis(1000);
        let e = io::Error::from(io::ErrorKind::TimedOut);
        let remote = connect_error(&e, "h:1", t, Service::Wled, false);
        assert!(remote.message.starts_with("no answer from h:1 within 1000 ms"), "{remote}");
        assert_eq!(remote.problem, Problem::Unreachable);
        // A timeout on this machine is a refusal that Windows reports late.
        assert_eq!(
            connect_error(&e, "127.0.0.1:1", t, Service::OpenRgb, true),
            Failure::new(Problem::Refused, "connection refused by 127.0.0.1:1 – is the OpenRGB SDK server enabled?")
        );
        let e = io::Error::from(io::ErrorKind::WouldBlock);
        assert!(
            connect_error(&e, "[::1]:1", t, Service::Nanoleaf, true)
                .message
                .starts_with("connection refused by [::1]:1")
        );
        let e = io::Error::from(io::ErrorKind::ConnectionRefused);
        assert!(connect_error(&e, "h:1", t, Service::Razer, false).message.contains("Chroma"));
        let e = io::Error::from(io::ErrorKind::HostUnreachable);
        assert_eq!(connect_error(&e, "h:1", t, Service::Wled, false).problem, Problem::Unreachable);
        assert!(
            matches!(resolve("no-such-host.invalid", 1), Err(WorkerError::Failed(f)) if f.problem == Problem::NameNotResolved)
        );
        assert!(is_timeout(&io::Error::from(io::ErrorKind::WouldBlock)));
        assert!(!is_timeout(&io::Error::from(io::ErrorKind::ConnectionReset)));
    }

    /// Connects to `localhost` on a listener of one address family: a few attempts (a loaded
    /// machine may stall one), the fastest counts. `None` if the family has no loopback here.
    fn localhost_connect(bind: &str) -> Option<(SocketAddr, Duration)> {
        let listener = std::net::TcpListener::bind(bind).ok()?;
        let port = listener.local_addr().ok()?.port();
        listener.set_nonblocking(true).ok()?;
        let stop = AtomicBool::new(false);
        let mut best: Option<(SocketAddr, Duration)> = None;
        for _ in 0..3 {
            let t = Instant::now();
            let s = connect("localhost", port, Duration::from_secs(10), Service::OpenRgb, &stop).unwrap();
            let took = t.elapsed();
            let peer = s.peer_addr().unwrap();
            while listener.accept().is_ok() {}
            if best.is_none_or(|(_, b)| took < b) {
                best = Some((peer, took));
            }
        }
        best
    }

    /// A server on 127.0.0.1 only: `localhost` (`::1` first on Windows) reaches it without
    /// waiting for the refusal of `::1` (about 2 s on Windows, measured), and `connect` keeps
    /// its overall limit.
    #[test]
    fn localhost_reaches_a_server_on_ipv4_only_quickly() {
        let (peer, took) = localhost_connect("127.0.0.1:0").unwrap();
        assert!(peer.is_ipv4(), "{peer}");
        assert!(took < Duration::from_millis(1500), "{took:?}");
    }

    /// A server on `::1` only is still reached through `localhost`.
    #[test]
    fn localhost_reaches_a_server_on_ipv6_only() {
        let Some((peer, took)) = localhost_connect("[::1]:0") else {
            eprintln!("no IPv6 loopback on this machine");
            return;
        };
        assert!(peer.is_ipv6(), "{peer}");
        assert!(took < Duration::from_millis(1500), "{took:?}");
    }

    /// Nothing listens: the refusal of every address, within the overall limit, and the stop
    /// request ends a waiting `connect` at once.
    #[test]
    fn localhost_refuses_within_the_limit() {
        let closed = ClosedPort::new();
        let stop = AtomicBool::new(false);
        let t = Instant::now();
        let err = connect("localhost", closed.port(), Duration::from_secs(10), Service::Wled, &stop).unwrap_err();
        assert!(
            matches!(&err, WorkerError::Failed(e)
                if e.message.starts_with("connection refused by localhost:") && e.problem == Problem::Refused),
            "{err:?}"
        );
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
        let stop = Arc::new(AtomicBool::new(false));
        let stopper = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                stop.store(true, Ordering::Release);
            })
        };
        let t = Instant::now();
        let port = closed.port();
        let err = connect("localhost", port, Duration::from_secs(10), Service::Wled, &stop).unwrap_err();
        let took = t.elapsed();
        stopper.join().unwrap();
        match err {
            // Windows refuses only after about 2 s: the stop request came first.
            WorkerError::Stopped => assert!(took < Duration::from_secs(2), "{took:?}"),
            // Refused at once (other systems).
            WorkerError::Failed(e) => assert!(e.message.starts_with("connection refused"), "{e}"),
        }
    }

    /// How long `connect` to `localhost` takes when the server listens on IPv4 only (OpenRGB
    /// often does, the mocks bind 127.0.0.1); `localhost` resolves to `::1` first on Windows.
    /// Prints every attempt. Run next to a loaded machine as well.
    #[test]
    #[ignore = "measurement"]
    fn info_connect_to_localhost_on_ipv4_only() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        println!("localhost resolves to {:?}", resolve("localhost", port).unwrap());
        let accept = std::thread::spawn(move || {
            for _ in 0..10 {
                let _ = listener.accept();
            }
        });
        let stop = AtomicBool::new(false);
        let mut took = Vec::new();
        for _ in 0..10 {
            let t = std::time::Instant::now();
            let s = connect("localhost", port, Duration::from_secs(10), Service::OpenRgb, &stop).unwrap();
            took.push(t.elapsed());
            println!("connected to {:?} after {:?}", s.peer_addr().unwrap(), t.elapsed());
        }
        accept.join().unwrap();
        took.sort();
        println!("median {:?}, longest {:?}", took[took.len() / 2], took[took.len() - 1]);
    }
}

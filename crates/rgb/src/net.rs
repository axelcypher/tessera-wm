//! TCP helpers: name resolution, connecting with timeouts and human-readable error messages.

use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::worker::WorkerError;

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
                Err(WorkerError::Failed(format!("'{host}' did not resolve to any address")))
            } else {
                Ok(addrs)
            }
        }
        Err(e) => Err(WorkerError::Failed(format!("cannot resolve '{host}': {e}"))),
    }
}

/// Connects to the first address of `host` that accepts within `timeout`.
pub(crate) fn connect(
    host: &str,
    port: u16,
    timeout: Duration,
    service: Service,
    stop: &AtomicBool,
) -> Result<TcpStream, WorkerError> {
    let mut last = None;
    for addr in resolve(host, port)? {
        if stop.load(Ordering::Acquire) {
            return Err(WorkerError::Stopped);
        }
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last = Some((e, addr.ip().is_loopback())),
        }
    }
    let peer = peer(host, port);
    Err(WorkerError::Failed(match last {
        Some((e, loopback)) => connect_error(&e, &peer, timeout, service, loopback),
        None => format!("cannot connect to {peer}"),
    }))
}

/// Describes a failed connection attempt to `peer` (`loopback`: an address of this machine).
pub(crate) fn connect_error(e: &io::Error, peer: &str, timeout: Duration, service: Service, loopback: bool) -> String {
    let refused = || format!("connection refused by {peer} – {}", service.refused_hint());
    match e.kind() {
        io::ErrorKind::ConnectionRefused => refused(),
        // Windows retries a refused connection for about two seconds before it reports the
        // refusal, so a connect timeout to this machine almost always means that nothing
        // listens on the port; firewalls do not drop loopback traffic.
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock if loopback => refused(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => format!(
            "no answer from {peer} within {} ms – is the host reachable and the port allowed by the firewall?",
            timeout.as_millis()
        ),
        io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => {
            format!("{peer} is unreachable – check the address and the network")
        }
        _ => format!("cannot connect to {peer}: {e}"),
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
            WorkerError::Failed(format!("connection refused by 127.0.0.1:{port} – is the OpenRGB SDK server enabled?"))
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
        assert!(connect_error(&e, "h:1", t, Service::Wled, false).starts_with("no answer from h:1 within 1000 ms"));
        // A timeout on this machine is a refusal that Windows reports late.
        assert_eq!(
            connect_error(&e, "127.0.0.1:1", t, Service::OpenRgb, true),
            "connection refused by 127.0.0.1:1 – is the OpenRGB SDK server enabled?"
        );
        let e = io::Error::from(io::ErrorKind::WouldBlock);
        assert!(connect_error(&e, "[::1]:1", t, Service::Nanoleaf, true).starts_with("connection refused by [::1]:1"));
        let e = io::Error::from(io::ErrorKind::ConnectionRefused);
        assert!(connect_error(&e, "h:1", t, Service::Razer, false).contains("Chroma"));
        assert!(is_timeout(&io::Error::from(io::ErrorKind::WouldBlock)));
        assert!(!is_timeout(&io::Error::from(io::ErrorKind::ConnectionReset)));
    }
}

//! Asynchronous server used by the daemon and the FX service.
//!
//! Robustness rules:
//!
//! * The accept loop never ends because of a single failure: errors creating or connecting a pipe
//!   instance (all instances busy, a client that disconnected before it was accepted, ...) are
//!   logged and retried with a backoff. A replacement instance is always created *before* the
//!   previous one is released, so the pipe name never disappears (no squatting window).
//! * A connection must send its first complete request within
//!   [`ServeOptions::first_request_timeout`] and is closed after
//!   [`ServeOptions::idle_timeout`] without a request (subscriptions excepted).
//! * Requests longer than [`ServeOptions::max_request_size`] get an error response, after which
//!   the connection is closed.
//! * Notifications are serialized once and shared by all subscribers; a subscriber that falls
//!   behind receives a `lagged` notification.

use std::future::Future;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::{EVENT_LAGGED, MAX_MESSAGE_SIZE, Notification, Peer, Response, ServeOptions, endpoint};

/// What the handler wants to do with a request.
#[derive(Debug)]
pub enum Reply {
    /// Send this response.
    Response(Response),
    /// Acknowledge and stream notifications to the client.
    Subscribe,
}

/// Capacity of the channel of serialized notifications.
const FANOUT_CAPACITY: usize = 128;
/// Bounds of the backoff after accept errors.
const MIN_BACKOFF: Duration = Duration::from_millis(50);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

/// Serves a service until an unrecoverable error occurs (the endpoint cannot be created, e.g.
/// because another instance owns it).
///
/// Each connection is handled on its own task; `handler` is called for every request.
/// Subscribed clients receive every notification sent on `notifications`.
pub async fn serve<Req, H, Fut>(
    service: &str,
    handler: H,
    notifications: broadcast::Sender<Notification>,
) -> io::Result<()>
where
    Req: DeserializeOwned + Send + 'static,
    H: Fn(Req) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Reply> + Send + 'static,
{
    serve_with_options(service, ServeOptions::default(), move |req, _peer| handler(req), notifications).await
}

/// Like [`serve`], but the handler also receives the identity of the client ([`Peer`]): its
/// process id, whether it runs elevated and its integrity level. An elevated server uses this to
/// refuse requests that would hand elevation to unelevated processes.
pub async fn serve_with_peer<Req, H, Fut>(
    service: &str,
    handler: H,
    notifications: broadcast::Sender<Notification>,
) -> io::Result<()>
where
    Req: DeserializeOwned + Send + 'static,
    H: Fn(Req, Peer) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Reply> + Send + 'static,
{
    serve_with_options(service, ServeOptions::default(), handler, notifications).await
}

/// Like [`serve_with_peer`], with explicit timeouts and limits.
pub async fn serve_with_options<Req, H, Fut>(
    service: &str,
    options: ServeOptions,
    handler: H,
    notifications: broadcast::Sender<Notification>,
) -> io::Result<()>
where
    Req: DeserializeOwned + Send + 'static,
    H: Fn(Req, Peer) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Reply> + Send + 'static,
{
    let handler = Arc::new(handler);
    let fanout = Arc::new(Fanout::new(notifications));
    let name = endpoint(service);
    tracing::info!(endpoint = %name, "IPC server listening");
    imp::serve_loop(service, &name, move |stream, peer| {
        let handler = Arc::clone(&handler);
        let fanout = Arc::clone(&fanout);
        tokio::spawn(async move {
            if let Err(e) = handle_connection(stream, peer, handler, fanout, options).await {
                tracing::debug!(error = %e, "IPC connection ended with an error");
            }
        });
    })
    .await
}

/// Distributes serialized notifications to all subscribers.
///
/// The source channel is only subscribed to while at least one client is subscribed, so that
/// publishers can keep skipping the (expensive) state snapshot when nobody listens
/// (`Sender::receiver_count`).
struct Fanout {
    source: broadcast::Sender<Notification>,
    out: broadcast::Sender<Arc<[u8]>>,
    state: Mutex<FanoutState>,
}

#[derive(Default)]
struct FanoutState {
    subscribers: usize,
    forwarder: Option<JoinHandle<()>>,
}

/// A subscription to the fanout; unsubscribes when dropped.
struct FanoutReceiver {
    rx: broadcast::Receiver<Arc<[u8]>>,
    fanout: Arc<Fanout>,
}

impl Drop for FanoutReceiver {
    fn drop(&mut self) {
        let mut state = self.fanout.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.subscribers = state.subscribers.saturating_sub(1);
        if state.subscribers == 0
            && let Some(task) = state.forwarder.take()
        {
            task.abort();
        }
    }
}

fn notification_line(n: &Notification) -> Option<Arc<[u8]>> {
    match serde_json::to_vec(n) {
        Ok(mut line) if line.len() <= MAX_MESSAGE_SIZE => {
            line.push(b'\n');
            Some(Arc::from(line))
        }
        Ok(line) => {
            tracing::warn!(event = %n.event, size = line.len(), "notification exceeds the message size limit; dropped");
            None
        }
        Err(e) => {
            tracing::warn!(event = %n.event, error = %e, "cannot serialize notification");
            None
        }
    }
}

fn lagged_line(skipped: u64) -> Option<Arc<[u8]>> {
    notification_line(&Notification {
        event: EVENT_LAGGED.into(),
        state: None,
        data: Some(serde_json::json!({ "skipped": skipped })),
    })
}

impl Fanout {
    fn new(source: broadcast::Sender<Notification>) -> Self {
        let (out, _) = broadcast::channel(FANOUT_CAPACITY);
        Self { source, out, state: Mutex::new(FanoutState::default()) }
    }

    fn subscribe(self: &Arc<Self>) -> FanoutReceiver {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let rx = self.out.subscribe();
        state.subscribers += 1;
        if state.forwarder.as_ref().is_none_or(JoinHandle::is_finished) {
            // Subscribe to the source before returning, so that nothing published after the
            // client's `ok` is missed.
            let mut source = self.source.subscribe();
            let out = self.out.clone();
            state.forwarder = Some(tokio::spawn(async move {
                loop {
                    let line = match source.recv().await {
                        // Serialized once for all subscribers.
                        Ok(n) => notification_line(&n),
                        Err(broadcast::error::RecvError::Lagged(skipped)) => lagged_line(skipped),
                        Err(broadcast::error::RecvError::Closed) => return,
                    };
                    if let Some(line) = line {
                        let _ = out.send(line);
                    }
                }
            }));
        }
        FanoutReceiver { rx, fanout: Arc::clone(self) }
    }
}

/// Result of reading one request line.
enum Line {
    /// The connection was closed.
    Eof,
    /// A complete request (without the line break) is in the buffer.
    Request,
    /// The request exceeded the size limit (its remainder was discarded).
    TooLarge,
}

/// Upper bound of the bytes of an oversized request that are read and discarded so that the
/// error response reaches the client (the connection is closed afterwards in any case).
const MAX_DRAIN: usize = 4 * MAX_MESSAGE_SIZE;

/// Reads one request of at most `max` bytes. An oversized request is drained up to its line
/// break (at most [`MAX_DRAIN`] bytes) so that the error response reaches the client.
async fn read_request<R: AsyncBufRead + Unpin>(reader: &mut R, buf: &mut Vec<u8>, max: usize) -> io::Result<Line> {
    buf.clear();
    let n = (&mut *reader).take(max as u64 + 1).read_until(b'\n', buf).await?;
    if n == 0 {
        return Ok(Line::Eof);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        return Ok(Line::Request);
    }
    if n <= max {
        // The client closed the connection after an unterminated request.
        return Ok(Line::Request);
    }
    let mut drained = n;
    let mut chunk = Vec::with_capacity(8192);
    while drained <= MAX_DRAIN {
        chunk.clear();
        let m = (&mut *reader).take(64 * 1024).read_until(b'\n', &mut chunk).await?;
        if m == 0 || chunk.last() == Some(&b'\n') {
            break;
        }
        drained += m;
    }
    Ok(Line::TooLarge)
}

async fn handle_connection<S, Req, H, Fut>(
    stream: S,
    peer: Peer,
    handler: Arc<H>,
    fanout: Arc<Fanout>,
    options: ServeOptions,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    Req: DeserializeOwned + Send + 'static,
    H: Fn(Req, Peer) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Reply> + Send + 'static,
{
    let (read, mut write) = tokio::io::split(stream);
    let mut reader = BufReader::new(read);
    let mut buf = Vec::new();
    let mut first = true;
    loop {
        let limit = if first { options.first_request_timeout } else { options.idle_timeout };
        let line =
            match tokio::time::timeout(limit, read_request(&mut reader, &mut buf, options.max_request_size)).await {
                Ok(line) => line?,
                Err(_) => {
                    tracing::debug!(?peer, first, "closing an idle IPC connection");
                    return Ok(());
                }
            };
        first = false;
        let reply = match line {
            Line::Eof => return Ok(()),
            Line::TooLarge => {
                let message = format!("request too large (the limit is {} bytes)", options.max_request_size);
                write_json(&mut write, &Response::error(message)).await?;
                return Ok(());
            }
            Line::Request => match std::str::from_utf8(&buf).map(|s| serde_json::from_str::<Req>(s.trim_end())) {
                Ok(Ok(req)) => handler(req, peer).await,
                Ok(Err(e)) => Reply::Response(Response::error(format!("invalid request: {e}"))),
                Err(_) => Reply::Response(Response::error("request is not valid UTF-8")),
            },
        };
        match reply {
            Reply::Response(r) => write_json(&mut write, &r).await?,
            Reply::Subscribe => {
                let mut subscription = fanout.subscribe();
                write_json(&mut write, &Response::ok()).await?;
                // Anything the client sends from now on is ignored; reading it only serves to
                // notice a disconnect right away (instead of at the next notification).
                let mut discard = [0u8; 512];
                loop {
                    let received = tokio::select! {
                        received = subscription.rx.recv() => received,
                        read = reader.read(&mut discard) => match read {
                            Ok(0) | Err(_) => return Ok(()),
                            Ok(_) => continue,
                        },
                    };
                    let line = match received {
                        Ok(line) => Some(line),
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::debug!(skipped, "subscriber lagged; skipping notifications");
                            lagged_line(skipped)
                        }
                        Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    };
                    if let Some(line) = line {
                        write.write_all(&line).await?;
                        write.flush().await?;
                    }
                }
            }
        }
    }
}

async fn write_json<W: AsyncWrite + Unpin, T: serde::Serialize>(w: &mut W, value: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(value).map_err(io::Error::other)?;
    line.push(b'\n');
    w.write_all(&line).await?;
    w.flush().await
}

/// Runs `create` until it succeeds, sleeping with an exponential backoff between attempts.
#[cfg_attr(not(windows), allow(dead_code))]
async fn retry<T>(what: &str, mut create: impl FnMut() -> io::Result<T>) -> T {
    let mut backoff = MIN_BACKOFF;
    loop {
        match create() {
            Ok(v) => return v,
            Err(e) => {
                tracing::warn!(error = %e, retry_in = ?backoff, "{what} failed");
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
        }
    }
}

/// Whether the standard pipe name, which the server could not create, is held by a process of
/// another user, judged by opening it as a client (`probe`): the open is refused (that user's
/// access control list, or the check that the server runs as the current user) or every
/// instance stays busy. A pipe of this user (another instance) opens fine.
#[cfg_attr(not(windows), allow(dead_code))]
fn taken_by_another_user(probe: &io::Result<()>) -> bool {
    /// `ERROR_PIPE_BUSY`.
    const PIPE_BUSY: i32 = 231;
    match probe {
        Ok(()) => false,
        Err(e) => e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(PIPE_BUSY),
    }
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::io::AsRawHandle;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

    use super::{retry, taken_by_another_user};
    use crate::Peer;
    use crate::security::{PipeSecurity, client_peer};

    /// Upper bound of simultaneously open pipe instances (the Windows maximum is 255).
    const MAX_INSTANCES: usize = 254;

    fn create(name: &str, first: bool, security: &mut PipeSecurity) -> io::Result<NamedPipeServer> {
        let mut options = ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true).max_instances(MAX_INSTANCES);
        // SAFETY: `security.as_ptr()` points to a SECURITY_ATTRIBUTES structure (and its
        // descriptor) owned by `security`, which outlives this call.
        unsafe { options.create_with_security_attributes_raw(name, security.as_ptr()) }
    }

    /// Random bytes from the system's preferred generator.
    fn random_bytes() -> io::Result<[u8; 16]> {
        let mut bytes = [0u8; 16];
        // SAFETY: the buffer is a valid, writable slice; no algorithm handle is needed with
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG.
        let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status.is_ok() { Ok(bytes) } else { Err(io::Error::other(format!("BCryptGenRandom failed ({status:?})"))) }
    }

    /// Publishes the private name in the user's data directory (written to a temporary file
    /// first, so that clients never read half a name).
    fn publish(service: &str, name: &str) -> io::Result<()> {
        let file = crate::private_name_file(service);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temporary = file.with_extension("pipe.tmp");
        std::fs::write(&temporary, format!("{name}\n"))?;
        std::fs::rename(&temporary, &file)
    }

    /// Creates the first instance: under the standard name, or — when a process of another user
    /// holds that name (pipe name squatting) — under a private name that is published for the
    /// clients of this user. `first_pipe_instance` makes the creation fail when any other process
    /// owns the name, so the daemon never joins a pipe created by someone else; clients verify
    /// that the server runs as their user.
    fn first_instance(
        service: &str,
        standard: &str,
        security: &mut PipeSecurity,
    ) -> io::Result<(String, NamedPipeServer)> {
        let error = match create(standard, true, security) {
            Ok(server) => {
                // A private name of an earlier run is obsolete.
                let _ = std::fs::remove_file(crate::private_name_file(service));
                return Ok((standard.to_owned(), server));
            }
            Err(e) => e,
        };
        if !taken_by_another_user(&crate::client::probe(standard)) {
            // Another instance of this user, or a problem that a private name does not solve.
            return Err(error);
        }
        let name = crate::private_name(standard, random_bytes()?);
        let server = create(&name, true, security)?;
        publish(service, &name)?;
        tracing::warn!(
            standard,
            "the pipe name is held by a process of another user; serving under a private name published in {}",
            crate::private_name_file(service).display()
        );
        Ok((name, server))
    }

    pub(super) async fn serve_loop(
        service: &str,
        standard: &str,
        mut on_client: impl FnMut(NamedPipeServer, Peer),
    ) -> io::Result<()> {
        let mut security = PipeSecurity::current_user()?;
        let (name, mut server) = first_instance(service, standard, &mut security)?;
        let name = name.as_str();
        loop {
            match server.connect().await {
                Ok(()) => {
                    // Create the next instance before this one is handed out, so that the name
                    // never disappears.
                    let next = retry("creating a pipe instance", || create(name, false, &mut security)).await;
                    let connected = std::mem::replace(&mut server, next);
                    let peer = client_peer(HANDLE(connected.as_raw_handle()));
                    on_client(connected, peer);
                }
                Err(e) => {
                    // e.g. ERROR_NO_DATA: the client disconnected before it was accepted. The
                    // instance cannot be reused; replace it (the new one exists before the old
                    // one is dropped).
                    tracing::debug!(error = %e, "accepting an IPC connection failed");
                    server = retry("creating a pipe instance", || create(name, false, &mut security)).await;
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use tokio::net::{UnixListener, UnixStream};

    use super::{MAX_BACKOFF, MIN_BACKOFF};
    use crate::Peer;

    fn peer_of(stream: &UnixStream) -> Peer {
        match stream.peer_cred() {
            Ok(cred) => Peer {
                pid: cred.pid().and_then(|p| u32::try_from(p).ok()),
                elevated: Some(cred.uid() == 0),
                integrity: None,
            },
            Err(_) => Peer::unknown(),
        }
    }

    pub(super) async fn serve_loop(
        _service: &str,
        name: &str,
        mut on_client: impl FnMut(UnixStream, Peer),
    ) -> io::Result<()> {
        if std::path::Path::new(name).exists() {
            // A stale socket from a crashed process; a live server would accept connections.
            if std::os::unix::net::UnixStream::connect(name).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, "another instance is already running"));
            }
            std::fs::remove_file(name)?;
        }
        let listener = UnixListener::bind(name)?;
        std::fs::set_permissions(name, std::fs::Permissions::from_mode(0o600))?;
        let mut backoff = MIN_BACKOFF;
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    backoff = MIN_BACKOFF;
                    let peer = peer_of(&stream);
                    on_client(stream, peer);
                }
                Err(e) => {
                    // e.g. too many open files: keep serving the existing connections and retry.
                    tracing::warn!(error = %e, retry_in = ?backoff, "accepting an IPC connection failed");
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn a_squatted_pipe_name_is_recognized() {
        // N13 (phase 2, attempt 2): another user created the daemon's pipe name first.
        assert!(!taken_by_another_user(&Ok(())), "another instance of this user");
        assert!(taken_by_another_user(&Err(io::Error::new(io::ErrorKind::PermissionDenied, "served by S-1-5-21-..."))));
        assert!(taken_by_another_user(&Err(io::Error::from_raw_os_error(231))), "every instance stays busy");
        assert!(!taken_by_another_user(&Err(io::Error::new(io::ErrorKind::NotFound, "gone"))));
    }

    #[tokio::test]
    async fn oversized_requests_are_drained_and_reported() {
        let mut input = vec![b'x'; 100];
        input.extend_from_slice(b"\n{\"type\":\"ping\"}\n");
        let mut reader = BufReader::new(&input[..]);
        let mut buf = Vec::new();
        assert!(matches!(read_request(&mut reader, &mut buf, 10).await.unwrap(), Line::TooLarge));
        assert!(matches!(read_request(&mut reader, &mut buf, 64).await.unwrap(), Line::Request));
        assert_eq!(buf, b"{\"type\":\"ping\"}");
        assert!(matches!(read_request(&mut reader, &mut buf, 64).await.unwrap(), Line::Eof));
    }

    #[tokio::test]
    async fn requests_at_the_limit_are_accepted() {
        let mut reader = BufReader::new(&b"0123456789\n012345678\r\n"[..]);
        let mut buf = Vec::new();
        assert!(matches!(read_request(&mut reader, &mut buf, 10).await.unwrap(), Line::Request));
        assert_eq!(buf, b"0123456789");
        assert!(matches!(read_request(&mut reader, &mut buf, 10).await.unwrap(), Line::Request));
        assert_eq!(buf, b"012345678");
    }

    #[tokio::test]
    async fn notifications_are_serialized_once_and_only_subscribed_while_needed() {
        let (tx, _) = broadcast::channel(16);
        let fanout = Arc::new(Fanout::new(tx.clone()));
        assert_eq!(tx.receiver_count(), 0);
        let mut a = fanout.subscribe();
        let mut b = fanout.subscribe();
        assert_eq!(tx.receiver_count(), 1, "one forwarder for all subscribers");
        tx.send(Notification { event: "focus".into(), state: None, data: None }).unwrap();
        let la = a.rx.recv().await.unwrap();
        let lb = b.rx.recv().await.unwrap();
        assert!(Arc::ptr_eq(&la, &lb), "both subscribers share one serialized line");
        assert!(la.starts_with(b"{\"event\":\"focus\""));
        drop(a);
        drop(b);
        for _ in 0..100 {
            if tx.receiver_count() == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(tx.receiver_count(), 0, "the forwarder stops without subscribers");
        // A new subscriber starts a new forwarder.
        let mut c = fanout.subscribe();
        tx.send(Notification { event: "layout".into(), state: None, data: None }).unwrap();
        assert!(c.rx.recv().await.unwrap().starts_with(b"{\"event\":\"layout\""));
    }

    #[tokio::test]
    async fn subscribers_that_disconnect_are_released_immediately() {
        let (tx, _) = broadcast::channel(16);
        let fanout = Arc::new(Fanout::new(tx.clone()));
        let (client, server) = tokio::io::duplex(4096);
        let handler = Arc::new(|_req: crate::Request, _peer: Peer| async { Reply::Subscribe });
        let task = tokio::spawn(handle_connection(server, Peer::unknown(), handler, fanout, ServeOptions::default()));
        let (mut client_read, mut client_write) = tokio::io::split(client);
        client_write.write_all(b"{\"type\":\"subscribe\"}\n").await.unwrap();
        let mut ok = [0u8; 16];
        let n = client_read.read(&mut ok).await.unwrap();
        assert!(ok[..n].starts_with(b"{\"status\":\"ok\"}"));
        assert_eq!(tx.receiver_count(), 1);
        drop(client_write);
        drop(client_read);
        tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().unwrap();
        for _ in 0..100 {
            if tx.receiver_count() == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(tx.receiver_count(), 0, "no notification was needed to notice the disconnect");
    }

    #[tokio::test]
    async fn retry_backs_off_until_success() {
        let attempts = AtomicUsize::new(0);
        let v = retry("test", || {
            if attempts.fetch_add(1, Ordering::SeqCst) < 2 { Err(io::Error::other("busy")) } else { Ok(7) }
        })
        .await;
        assert_eq!(v, 7);
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }
}

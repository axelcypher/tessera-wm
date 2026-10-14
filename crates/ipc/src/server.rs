//! Asynchronous server used by the daemon and the FX service.

use std::future::Future;
use std::io;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::broadcast;

use crate::{MAX_MESSAGE_SIZE, Notification, Response, endpoint};

/// What the handler wants to do with a request.
#[derive(Debug)]
pub enum Reply {
    /// Send this response.
    Response(Response),
    /// Acknowledge and stream notifications to the client.
    Subscribe,
}

/// Serves a service until an unrecoverable error occurs.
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
    let handler = Arc::new(handler);
    let name = endpoint(service);
    tracing::info!(endpoint = %name, "IPC server listening");
    imp::serve_loop(&name, move |stream| {
        let handler = Arc::clone(&handler);
        let rx = notifications.subscribe();
        tokio::spawn(async move {
            if let Err(e) = handle_connection(stream, handler, rx).await {
                tracing::debug!(error = %e, "IPC connection ended with an error");
            }
        });
    })
    .await
}

async fn handle_connection<S, Req, H, Fut>(
    stream: S,
    handler: Arc<H>,
    mut notifications: broadcast::Receiver<Notification>,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    Req: DeserializeOwned + Send + 'static,
    H: Fn(Req) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Reply> + Send + 'static,
{
    let (read, mut write) = tokio::io::split(stream);
    let mut reader = BufReader::new(read);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = (&mut reader).take_limited(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        let reply = match std::str::from_utf8(&buf).ok().map(|s| serde_json::from_str::<Req>(s.trim_end())) {
            Some(Ok(req)) => handler(req).await,
            Some(Err(e)) => Reply::Response(Response::error(format!("invalid request: {e}"))),
            None => Reply::Response(Response::error("request is not valid UTF-8")),
        };
        match reply {
            Reply::Response(r) => write_json(&mut write, &r).await?,
            Reply::Subscribe => {
                write_json(&mut write, &Response::ok()).await?;
                loop {
                    match notifications.recv().await {
                        Ok(n) => write_json(&mut write, &n).await?,
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::debug!(skipped, "subscriber lagged; skipping notifications");
                        }
                        Err(broadcast::error::RecvError::Closed) => return Ok(()),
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

/// Reading a line with an upper bound on its size.
trait TakeLimited {
    async fn take_limited(self, buf: &mut Vec<u8>) -> io::Result<usize>;
}

impl<R: tokio::io::AsyncBufRead + Unpin + Send> TakeLimited for &mut R {
    async fn take_limited(self, buf: &mut Vec<u8>) -> io::Result<usize> {
        use tokio::io::AsyncReadExt;
        let n = self.take(MAX_MESSAGE_SIZE as u64 + 1).read_until(b'\n', buf).await?;
        if n > MAX_MESSAGE_SIZE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
        }
        Ok(n)
    }
}

#[cfg(windows)]
mod imp {
    use std::io;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    use crate::security::PipeSecurity;

    fn create(name: &str, first: bool, security: &mut PipeSecurity) -> io::Result<NamedPipeServer> {
        let mut options = ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true).max_instances(64);
        // SAFETY: `security.as_ptr()` points to a SECURITY_ATTRIBUTES structure (and its
        // descriptor) owned by `security`, which outlives this call.
        unsafe { options.create_with_security_attributes_raw(name, security.as_ptr()) }
    }

    pub(super) async fn serve_loop(name: &str, mut on_client: impl FnMut(NamedPipeServer)) -> io::Result<()> {
        let mut security = PipeSecurity::current_user()?;
        // `first_pipe_instance` fails if another process already owns the name, which also
        // prevents pipe squatting by other processes.
        let mut server = create(name, true, &mut security)?;
        loop {
            server.connect().await?;
            let connected = server;
            server = create(name, false, &mut security)?;
            on_client(connected);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use tokio::net::{UnixListener, UnixStream};

    pub(super) async fn serve_loop(name: &str, mut on_client: impl FnMut(UnixStream)) -> io::Result<()> {
        if std::path::Path::new(name).exists() {
            // A stale socket from a crashed process; a live server would accept connections.
            if std::os::unix::net::UnixStream::connect(name).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, "another instance is already running"));
            }
            std::fs::remove_file(name)?;
        }
        let listener = UnixListener::bind(name)?;
        std::fs::set_permissions(name, std::fs::Permissions::from_mode(0o600))?;
        loop {
            let (stream, _) = listener.accept().await?;
            on_client(stream);
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Client, Request};

    #[test]
    fn roundtrip_and_subscription() {
        let service = format!("test-{}", std::process::id());
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(1).build().unwrap();
        let (tx, _) = broadcast::channel(16);
        let tx2 = tx.clone();
        let svc = service.clone();
        rt.spawn(async move {
            serve(
                &svc,
                |req: Request| async move {
                    match req {
                        Request::Ping => Reply::Response(Response::pong()),
                        Request::Subscribe => Reply::Subscribe,
                        Request::Command { command } => Reply::Response(Response::Text { text: command }),
                        _ => Reply::Response(Response::error("unsupported")),
                    }
                },
                tx2,
            )
            .await
            .unwrap();
        });
        let mut client = None;
        for _ in 0..100 {
            if let Ok(c) = Client::connect(&service, Duration::from_millis(100)) {
                client = Some(c);
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut client = client.expect("server did not start");
        assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { .. }));
        assert_eq!(
            client.request(&Request::Command { command: "focus left".into() }).unwrap(),
            Response::Text { text: "focus left".into() }
        );
        // Garbage gets an error response but keeps the connection usable.
        assert!(matches!(client.request(&serde_json::json!({"type": "bogus"})).unwrap(), Response::Error { .. }));
        assert!(matches!(client.request(&Request::State).unwrap(), Response::Error { .. }));

        let sub_client = Client::connect(&service, Duration::from_secs(1)).unwrap();
        let mut sub = sub_client.subscribe(&Request::Subscribe).unwrap();
        // Give the server a moment to register the subscription, then publish.
        std::thread::sleep(Duration::from_millis(50));
        tx.send(Notification { event: "focus".into(), state: None, data: None }).unwrap();
        let n = sub.next_notification().unwrap();
        assert_eq!(n.event, "focus");
        drop(rt);
        let _ = std::fs::remove_file(crate::endpoint(&service));
    }
}

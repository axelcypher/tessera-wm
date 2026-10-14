//! The IPC thread: serves the daemon's named pipe and forwards requests to the manager.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::Sender;
use tessera_ipc::{Notification, Peer, Reply, Request, Response, SERVICE_DAEMON};
use tokio::sync::{broadcast, oneshot};

use crate::msg::{IpcCall, Msg};

/// How long a client waits for the manager before it gets an error (shorter than the client's
/// own timeout, `tessera_ipc::DEFAULT_IO_TIMEOUT`, so that clients see this explanation).
const MANAGER_TIMEOUT: Duration = Duration::from_secs(5);
const _: () = assert!(MANAGER_TIMEOUT.as_millis() < tessera_ipc::DEFAULT_IO_TIMEOUT.as_millis());

async fn handle(tx: Sender<Msg>, request: Request, peer: Peer) -> Reply {
    match request {
        Request::Subscribe => Reply::Subscribe,
        // Everything else, health checks included, is answered by the manager: a daemon whose
        // manager thread is stuck or gone must not look healthy.
        request => {
            let (reply, rx) = oneshot::channel();
            if tx.send(Msg::Ipc(IpcCall { request, peer, reply })).is_err() {
                return Reply::Response(Response::error("Tessera is shutting down"));
            }
            Reply::Response(match tokio::time::timeout(MANAGER_TIMEOUT, rx).await {
                Ok(Ok(response)) => response,
                Ok(Err(_)) => Response::error("Tessera is shutting down"),
                Err(_) => Response::error("timed out waiting for the window manager"),
            })
        }
    }
}

/// Starts the IPC thread. The server is restarted (with backoff) if it fails.
pub fn spawn(tx: Sender<Msg>, notifications: broadcast::Sender<Notification>) -> io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name("tessera-ipc".into()).spawn(move || {
        let mut backoff = Duration::from_millis(250);
        loop {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    tracing::error!(error = %e, "cannot create the IPC runtime");
                    return;
                }
            };
            let tx2 = tx.clone();
            let notifications2 = notifications.clone();
            let result = catch_unwind(AssertUnwindSafe(|| {
                // The handler receives the client's identity: the manager refuses commands that
                // would hand elevation to unelevated clients (see `Manager::authorize`).
                runtime.block_on(tessera_ipc::serve_with_peer(
                    SERVICE_DAEMON,
                    move |req: Request, peer: Peer| handle(tx2.clone(), req, peer),
                    notifications2,
                ))
            }));
            match result {
                Ok(Ok(())) => return,
                Ok(Err(e)) => tracing::error!(error = %e, "IPC server failed; restarting"),
                Err(_) => tracing::error!("IPC server panicked; restarting"),
            }
            drop(runtime);
            std::thread::sleep(backoff);
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    })
}

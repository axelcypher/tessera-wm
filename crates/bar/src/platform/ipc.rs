//! Communication with the window manager daemon.
//!
//! * The **subscriber** thread keeps a subscription open: it connects, requests the full state
//!   and subscribes on the same connection (the server queues every notification from the
//!   moment the connection is accepted, so nothing is missed between the two). It reconnects
//!   with exponential backoff (0.5 s → 5 s) and reports a disconnect, which hides the window
//!   manager widgets.
//! * The **command** thread sends clicked commands to the daemon, so a slow daemon never
//!   blocks the UI. `exec` commands run locally when the daemon is not reachable.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError};
use tessera_core::Command;
use tessera_ipc::{Client, ClientError, Request, Response, SERVICE_DAEMON};

use super::mailbox::Mailbox;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const BACKOFF_MIN: Duration = Duration::from_millis(500);
const BACKOFF_MAX: Duration = Duration::from_secs(5);

/// Next reconnect delay.
fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(BACKOFF_MAX)
}

/// Starts the subscriber thread (it runs for the life of the process).
pub(crate) fn spawn_subscriber(mailbox: Arc<Mailbox>) -> std::io::Result<()> {
    super::spawn_worker("tessera-bar-ipc", Arc::clone(&mailbox), move || subscribe_forever(&mailbox))?;
    Ok(())
}

fn subscribe_forever(mailbox: &Mailbox) {
    let mut backoff = BACKOFF_MIN;
    let mut logged_absent = false;
    loop {
        match session(mailbox) {
            Ok(()) => {
                tracing::info!("the daemon closed the connection");
                backoff = BACKOFF_MIN;
                logged_absent = false;
                mailbox.post_snapshot(None);
            }
            Err(Session::NotRunning) => {
                if !logged_absent {
                    tracing::info!("the window manager daemon is not running; waiting for it");
                    logged_absent = true;
                }
            }
            Err(Session::Failed { connected, error }) => {
                tracing::warn!("daemon connection failed: {error}");
                if connected {
                    backoff = BACKOFF_MIN;
                    mailbox.post_snapshot(None);
                }
            }
        }
        std::thread::sleep(backoff);
        backoff = next_backoff(backoff);
    }
}

enum Session {
    NotRunning,
    Failed { connected: bool, error: String },
}

/// One connection: state request, subscription, notifications until the connection ends.
fn session(mailbox: &Mailbox) -> Result<(), Session> {
    let mut client = match Client::connect(SERVICE_DAEMON, CONNECT_TIMEOUT) {
        Ok(c) => c,
        Err(ClientError::NotRunning { .. }) => return Err(Session::NotRunning),
        Err(e) => return Err(Session::Failed { connected: false, error: e.to_string() }),
    };
    let failed = |connected: bool, error: String| Session::Failed { connected, error };
    match client.request(&Request::State) {
        Ok(Response::State { state }) => mailbox.post_snapshot(Some(*state)),
        Ok(other) => return Err(failed(false, format!("unexpected response to a state request: {other:?}"))),
        Err(e) => return Err(failed(false, e.to_string())),
    }
    tracing::info!("connected to the window manager daemon");
    let subscription = client.subscribe(&Request::Subscribe).map_err(|e| failed(true, e.to_string()))?;
    for notification in subscription {
        match notification {
            Ok(n) => {
                if let Some(state) = n.state {
                    mailbox.post_snapshot(Some(state));
                }
            }
            Err(e) => return Err(failed(true, e.to_string())),
        }
    }
    Ok(())
}

/// Queue of command batches for the command thread.
#[derive(Debug, Clone)]
pub(crate) struct CommandSender {
    tx: Sender<Vec<Command>>,
}

impl CommandSender {
    /// Starts the command thread.
    pub(crate) fn spawn(mailbox: Arc<Mailbox>) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::bounded(32);
        super::spawn_worker("tessera-bar-commands", mailbox, move || send_loop(&rx))?;
        Ok(Self { tx })
    }

    /// Queues commands; never blocks (a full queue drops the batch with a warning).
    pub(crate) fn send(&self, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        match self.tx.try_send(commands) {
            Ok(()) => {}
            Err(TrySendError::Full(c)) => tracing::warn!("command queue full; dropped {c:?}"),
            Err(TrySendError::Disconnected(_)) => tracing::warn!("command thread is gone"),
        }
    }
}

fn send_loop(rx: &Receiver<Vec<Command>>) {
    while let Ok(batch) = rx.recv() {
        // A fresh connection per batch is never stale, so a failed request is never retried
        // (a retry could run a command twice if only the response was lost).
        let mut client = match Client::connect(SERVICE_DAEMON, CONNECT_TIMEOUT) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::debug!("cannot connect to the daemon: {e}");
                None
            }
        };
        for command in batch {
            let text = command.to_string();
            let Some(c) = client.as_mut() else {
                run_without_daemon(&command, &text);
                continue;
            };
            match c.request(&Request::Command { command: text.clone() }) {
                Ok(Response::Error { message }) => tracing::warn!("command '{text}' failed: {message}"),
                Ok(_) => tracing::debug!("command '{text}' sent"),
                Err(e) => {
                    tracing::warn!("sending '{text}' to the daemon failed: {e}");
                    client = None;
                }
            }
        }
    }
}

/// Fallback when the daemon is not reachable: `exec` runs locally, anything else is logged.
fn run_without_daemon(command: &Command, text: &str) {
    match command {
        Command::Exec(line) => {
            if let Err(e) = tessera_common::process::exec(line) {
                tracing::warn!("cannot run '{line}': {e}");
            }
        }
        _ => tracing::warn!("cannot run '{text}': the window manager daemon is not reachable"),
    }
}

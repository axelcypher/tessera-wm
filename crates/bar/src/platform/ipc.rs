//! Communication with the window manager daemon.
//!
//! * The **subscriber** thread keeps a subscription open: it connects, requests the full state
//!   and subscribes on the same connection (the server queues every notification from the
//!   moment the connection is accepted, so nothing is missed between the two). It reconnects
//!   with exponential backoff (0.5 s → 5 s), reports the connection status (the window manager
//!   widgets show an "offline" label while the daemon is not running) and logs only changes of
//!   the connection state ([`ConnectionLog`], P4-N6).
//! * The **command** thread sends clicked commands to the daemon, so a slow daemon never
//!   blocks the UI. Every request is bounded by [`COMMAND_TIMEOUT`] (P4-N5); a request that
//!   failed is never repeated (it may have run), the rest of its batch is dropped, and the next
//!   batch uses a new connection. `exec` commands run locally when the daemon is not reachable.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError};
use tessera_core::Command;
use tessera_ipc::{Client, ClientError, Request, Response, SERVICE_DAEMON};

use super::mailbox::Mailbox;
use crate::connection::{ConnectionEvent, ConnectionLog, Level};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Longest wait for the answer to a clicked command.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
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

/// Logs a connection event if it is news and hands a status change to the UI thread.
fn observe(log: &mut ConnectionLog, mailbox: &Mailbox, event: ConnectionEvent) {
    let outcome = log.observe(event);
    match outcome.log {
        Some((Level::Info, line)) => tracing::info!("{line}"),
        Some((Level::Warn, line)) => tracing::warn!("{line}"),
        None => {}
    }
    if let Some(status) = outcome.status {
        mailbox.post_status(status);
    }
}

fn subscribe_forever(mailbox: &Mailbox) {
    let mut backoff = BACKOFF_MIN;
    let mut log = ConnectionLog::new();
    loop {
        let event = match session(mailbox, &mut log) {
            Ok(()) => ConnectionEvent::Closed,
            Err(Session::NotRunning) => ConnectionEvent::NotRunning,
            Err(Session::Failed { connected, error }) => ConnectionEvent::Failed { connected, error },
        };
        let lost = matches!(event, ConnectionEvent::Closed | ConnectionEvent::Failed { connected: true, .. });
        if lost {
            backoff = BACKOFF_MIN;
            mailbox.post_snapshot(None);
        }
        observe(&mut log, mailbox, event);
        std::thread::sleep(backoff);
        backoff = next_backoff(backoff);
    }
}

enum Session {
    NotRunning,
    Failed { connected: bool, error: String },
}

/// One connection: state request, subscription, notifications until the connection ends.
fn session(mailbox: &Mailbox, log: &mut ConnectionLog) -> Result<(), Session> {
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
    let subscription = client.subscribe(&Request::Subscribe).map_err(|e| failed(true, e.to_string()))?;
    observe(log, mailbox, ConnectionEvent::Connected);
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

fn connect_for_commands() -> Option<Client> {
    match Client::connect(SERVICE_DAEMON, CONNECT_TIMEOUT) {
        Ok(mut c) => match c.set_timeout(Some(COMMAND_TIMEOUT)) {
            Ok(()) => Some(c),
            Err(e) => {
                tracing::debug!("cannot set the command timeout: {e}");
                None
            }
        },
        Err(e) => {
            tracing::debug!("cannot connect to the daemon: {e}");
            None
        }
    }
}

fn send_loop(rx: &Receiver<Vec<Command>>) {
    while let Ok(batch) = rx.recv() {
        // A fresh connection per batch is never stale, so a failed request is never retried
        // (a retry could run a command twice if only the response was lost).
        let mut client = connect_for_commands();
        let mut commands = batch.into_iter();
        while let Some(command) = commands.next() {
            let text = command.to_string();
            // `exec` runs in the bar itself: the bar has the user's normal rights, which are the
            // rights an elevated daemon would start the program with as well — and an elevated
            // daemon refuses `exec` from clients that are not elevated.
            if matches!(command, Command::Exec(_)) {
                run_without_daemon(&command, &text);
                continue;
            }
            let Some(c) = client.as_mut() else {
                run_without_daemon(&command, &text);
                continue;
            };
            match c.request(&Request::Command { command: text.clone() }) {
                Ok(Response::Error { message }) => tracing::warn!("command '{text}' failed: {message}"),
                Ok(_) => tracing::debug!("command '{text}' sent"),
                Err(e) => {
                    // The daemon is slow or gone: the command may or may not have run, so the
                    // rest of the batch (which may depend on it) is not sent either.
                    let rest: Vec<String> = commands.by_ref().map(|c| c.to_string()).collect();
                    if rest.is_empty() {
                        tracing::warn!("sending '{text}' to the daemon failed: {e}");
                    } else {
                        tracing::warn!("sending '{text}' to the daemon failed: {e}; not sent: {}", rest.join(", "));
                    }
                }
            }
        }
    }
}

/// Runs `exec` in the bar (always, see `send_loop`); other commands only reach this when the
/// daemon is not reachable, and are logged.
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

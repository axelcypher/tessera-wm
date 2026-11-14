//! Adapter for `tessera_ipc`.
//!
//! **Every** use of the `tessera_ipc` API in this crate goes through this module. All functions
//! block (they are only called from the worker thread) but never longer than their timeout.

use std::time::Duration;

use tessera_core::StateSnapshot;
use tessera_ipc::{Client, ClientError, DEFAULT_IO_TIMEOUT, FxRequest, Request, Response, SERVICE_DAEMON, SERVICE_FX};

/// Time to wait for a connection while the pipe is busy.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
/// Time to wait for the answer to a ping (the daemon answers immediately).
const PING_TIMEOUT: Duration = Duration::from_secs(2);

/// Whether the daemon runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonStatus {
    /// Not known yet (first check pending).
    Unknown,
    /// The daemon answered a ping.
    Running {
        /// Its version.
        version: String,
    },
    /// No daemon listens in this session.
    NotRunning,
    /// Something listens but did not answer properly.
    Unreachable(String),
}

impl DaemonStatus {
    /// Whether the daemon answered.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }
}

/// Error text of a failed request.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IpcError {
    /// The service is not running (in the IPC namespace of this process, if it has one).
    #[error("{0} is not running{note}", note = namespace_note())]
    NotRunning(&'static str),
    /// The service did not answer in time.
    #[error("{0} did not answer in time")]
    Timeout(&'static str),
    /// The service answered with an error.
    #[error("{0}")]
    Remote(String),
    /// Transport or protocol failure.
    #[error("{0}")]
    Other(String),
}

fn label(service: &str) -> &'static str {
    if service == SERVICE_FX { "tessera-fx" } else { "Tessera" }
}

/// ` in the IPC namespace "<name>" (TESSERA_IPC_NAMESPACE)` while the endpoints of this process
/// are in a namespace ([`tessera_ipc::namespace_note`]), otherwise nothing: for the messages that
/// say a service is not running. The tests isolate first, so that asking does not fix the standard
/// endpoints.
#[must_use]
pub fn namespace_note() -> String {
    #[cfg(test)]
    let _ = tessera_ipc::isolate();
    tessera_ipc::namespace_note()
}

/// Sends one request and waits at most `timeout` for the answer.
fn request<Q: serde::Serialize>(service: &'static str, request: &Q, timeout: Duration) -> Result<Response, IpcError> {
    let map = |e: ClientError| match e {
        ClientError::NotRunning { .. } => IpcError::NotRunning(label(service)),
        ClientError::Timeout { .. } => IpcError::Timeout(label(service)),
        other => IpcError::Other(other.to_string()),
    };
    // The tests never reach a Tessera that runs on this machine: their endpoints are in a random
    // namespace (`tessera_ipc::isolate`), where nothing runs unless a test serves it.
    #[cfg(test)]
    if tessera_ipc::isolate().is_none() {
        return Err(IpcError::Other("the test process is not isolated from a running Tessera".into()));
    }
    let mut client = Client::connect(service, CONNECT_TIMEOUT).map_err(map)?;
    client.set_timeout(Some(timeout)).map_err(map)?;
    client.request(request).map_err(map)
}

/// Checks whether the daemon runs.
#[must_use]
pub fn ping() -> DaemonStatus {
    match request(SERVICE_DAEMON, &Request::Ping, PING_TIMEOUT) {
        Ok(Response::Pong { version, .. }) => DaemonStatus::Running { version },
        Ok(other) => DaemonStatus::Unreachable(format!("unexpected answer {other:?}")),
        Err(IpcError::NotRunning(_)) => DaemonStatus::NotRunning,
        Err(e) => DaemonStatus::Unreachable(e.to_string()),
    }
}

/// The current window manager state (monitors, workspaces, windows).
pub fn state() -> Result<StateSnapshot, IpcError> {
    match request(SERVICE_DAEMON, &Request::State, DEFAULT_IO_TIMEOUT)? {
        Response::State { state } => Ok(*state),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

fn into_text(response: Response) -> Result<Option<String>, IpcError> {
    match response {
        Response::Ok { message } => Ok(message),
        Response::Text { text } => Ok(Some(text)),
        Response::Json { value } => Ok(Some(value.to_string())),
        Response::Pong { version, .. } => Ok(Some(format!("Tessera {version}"))),
        Response::State { .. } => Ok(None),
        Response::Error { message } => Err(IpcError::Remote(message)),
    }
}

/// Runs a window manager command such as `reload-configuration` or `stop`.
pub fn command(command: &str) -> Result<Option<String>, IpcError> {
    into_text(request(SERVICE_DAEMON, &Request::Command { command: command.to_owned() }, DEFAULT_IO_TIMEOUT)?)
}

/// The status of the community rules.
pub fn community_status() -> Result<tessera_config::community::CommunityStatus, IpcError> {
    match request(SERVICE_DAEMON, &Request::CommunityRules, DEFAULT_IO_TIMEOUT)? {
        Response::Json { value } => serde_json::from_value(value).map_err(|e| IpcError::Other(e.to_string())),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

/// What the daemon does with the desktop icons.
pub fn desktop_icons_status() -> Result<tessera_config::desktop_icons::DesktopIconsStatus, IpcError> {
    match request(SERVICE_DAEMON, &Request::DesktopIcons, DEFAULT_IO_TIMEOUT)? {
        Response::Json { value } => serde_json::from_value(value).map_err(|e| IpcError::Other(e.to_string())),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

/// Asks the daemon to check for a new version of the community rules (it answers at once).
pub fn update_community_rules() -> Result<Option<String>, IpcError> {
    into_text(request(SERVICE_DAEMON, &Request::UpdateCommunityRules, DEFAULT_IO_TIMEOUT)?)
}

/// The status of the automatic updates.
pub fn update_status() -> Result<tessera_config::update::UpdateStatus, IpcError> {
    match request(SERVICE_DAEMON, &Request::UpdateStatus, DEFAULT_IO_TIMEOUT)? {
        Response::Json { value } => serde_json::from_value(value).map_err(|e| IpcError::Other(e.to_string())),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

/// Asks the daemon to look for a new version of Tessera now (it answers at once).
pub fn check_for_update() -> Result<Option<String>, IpcError> {
    into_text(request(SERVICE_DAEMON, &Request::CheckForUpdate, DEFAULT_IO_TIMEOUT)?)
}

/// Asks the daemon to install `version`, which the user confirmed (it answers at once).
pub fn install_update(version: &str) -> Result<Option<String>, IpcError> {
    into_text(request(SERVICE_DAEMON, &Request::InstallUpdate { version: version.to_owned() }, DEFAULT_IO_TIMEOUT)?)
}

/// Which package list to ask the FX service for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    /// Wallpaper packages.
    Wallpapers,
    /// RGB effect packages.
    Effects,
}

/// The installed packages as reported by the FX service (a JSON array).
pub fn fx_packages(kind: PackageKind) -> Result<serde_json::Value, IpcError> {
    let req = match kind {
        PackageKind::Wallpapers => FxRequest::ListWallpapers,
        PackageKind::Effects => FxRequest::ListEffects,
    };
    match request(SERVICE_FX, &req, DEFAULT_IO_TIMEOUT)? {
        Response::Json { value } => Ok(value),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

/// The RGB canvas of the FX service for the live preview of the device layout (`rgb-preview`:
/// monitors, canvas frame and image, devices with their geometry).
pub fn rgb_preview() -> Result<serde_json::Value, IpcError> {
    match request(SERVICE_FX, &FxRequest::RgbPreview, DEFAULT_IO_TIMEOUT)? {
        Response::Json { value } => Ok(value),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

/// "Retry now" for the RGB device `device` (`None`: every device with a problem); the FX
/// service's message.
pub fn rgb_retry(device: Option<String>) -> Result<Option<String>, IpcError> {
    match request(SERVICE_FX, &FxRequest::RgbRetry { device }, DEFAULT_IO_TIMEOUT)? {
        Response::Ok { message } => Ok(message),
        Response::Error { message } => Err(IpcError::Remote(message)),
        other => Err(IpcError::Other(format!("unexpected answer {other:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests use endpoints of their own (see `request`): nothing answers there, even when
    /// Tessera runs on this machine. `tests/ipc_isolation.rs` serves a test daemon there.
    #[test]
    fn not_running_is_detected_quickly() {
        let started = std::time::Instant::now();
        assert_eq!(ping(), DaemonStatus::NotRunning);
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert!(!DaemonStatus::NotRunning.is_running());
        assert_eq!(fx_packages(PackageKind::Effects), Err(IpcError::NotRunning("tessera-fx")));
        let namespace = tessera_ipc::isolate().unwrap();
        assert!(tessera_ipc::endpoint(SERVICE_DAEMON).contains(namespace));
    }

    #[test]
    fn responses_to_text() {
        assert_eq!(into_text(Response::ok()), Ok(None));
        assert_eq!(into_text(Response::Text { text: "x".into() }), Ok(Some("x".into())));
        assert_eq!(into_text(Response::error("bad")), Err(IpcError::Remote("bad".into())));
    }
}

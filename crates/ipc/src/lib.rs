//! # tessera-ipc
//!
//! The protocol spoken between Tessera processes (`tessera` daemon, `tesserac` CLI, the bar,
//! the FX service and the settings UI) and its transport.
//!
//! * Transport: Windows named pipes (`\\.\pipe\tessera-<service>-<session>`), restricted to the
//!   current user (DACL with the user SID, medium integrity label, remote clients rejected).
//!   On other platforms (development and tests) Unix domain sockets with mode `0600` are used.
//! * Framing: one JSON document per line. Lines longer than [`MAX_MESSAGE_SIZE`] are rejected.
//! * Every request gets exactly one response. A `subscribe` request is answered with `ok` and
//!   then turns the connection into a stream of [`Notification`]s.

mod client;
#[cfg(windows)]
mod security;
mod server;

use serde::{Deserialize, Serialize};
use tessera_core::StateSnapshot;

pub use client::{Client, ClientError, Subscription};
pub use server::{Reply, serve};

/// Protocol version; bumped on incompatible changes.
pub const PROTOCOL_VERSION: u32 = 1;

/// Upper bound for a single message.
pub const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;

/// Service name of the window manager daemon.
pub const SERVICE_DAEMON: &str = "wm";
/// Service name of the wallpaper/RGB service.
pub const SERVICE_FX: &str = "fx";

/// Requests understood by the window manager daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Request {
    /// Execute a command (see `tesserac help`). The text is parsed by the daemon.
    Command { command: String },
    /// Answer a `tesserac query` question.
    Query { what: String },
    /// Return the complete state.
    State,
    /// Turn this connection into a notification stream.
    Subscribe,
    /// Health check.
    Ping,
}

/// Requests understood by the FX service (wallpapers and RGB).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum FxRequest {
    /// Show a wallpaper package on one monitor (or all monitors when `monitor` is `None`).
    SetWallpaper {
        monitor: Option<usize>,
        name: String,
    },
    /// List installed wallpaper packages.
    ListWallpapers,
    /// Switch the RGB effect.
    SetEffect {
        name: String,
    },
    /// List installed effect packages.
    ListEffects,
    /// List detected RGB devices with their LED counts.
    ListDevices,
    /// Pause or resume rendering.
    SetPaused {
        paused: bool,
    },
    /// Status overview.
    Status,
    /// Turn this connection into a notification stream.
    Subscribe,
    Ping,
}

/// A response to a request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Response {
    Ok {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    Error {
        message: String,
    },
    State {
        state: Box<StateSnapshot>,
    },
    Text {
        text: String,
    },
    Json {
        value: serde_json::Value,
    },
    Pong {
        version: String,
        protocol: u32,
    },
}

impl Response {
    #[must_use]
    pub const fn ok() -> Self {
        Self::Ok { message: None }
    }

    #[must_use]
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error { message: message.into() }
    }

    #[must_use]
    pub fn pong() -> Self {
        Self::Pong { version: env!("CARGO_PKG_VERSION").to_owned(), protocol: PROTOCOL_VERSION }
    }
}

/// A pushed state change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    /// What happened (`focus`, `workspace`, `layout`, `window-managed`, `monitors`, ...).
    pub event: String,
    /// The window manager state after the change (empty for FX notifications).
    #[serde(default)]
    pub state: Option<StateSnapshot>,
    /// Additional service specific payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// The address of a service for the current user session.
#[must_use]
pub fn endpoint(service: &str) -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\tessera-{service}-{}", security::session_id())
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, std::path::PathBuf::from);
        // SAFETY: getuid has no preconditions and cannot fail.
        let uid = unsafe { libc_getuid() };
        dir.join(format!("tessera-{service}-{uid}.sock")).display().to_string()
    }
}

#[cfg(not(windows))]
unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_format() {
        let r = Request::Command { command: "focus left".into() };
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, r#"{"type":"command","command":"focus left"}"#);
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), r);
        assert_eq!(serde_json::to_string(&Request::State).unwrap(), r#"{"type":"state"}"#);
        let fx = FxRequest::SetWallpaper { monitor: Some(1), name: "aurora".into() };
        assert_eq!(serde_json::from_str::<FxRequest>(&serde_json::to_string(&fx).unwrap()).unwrap(), fx);
    }

    #[test]
    fn response_wire_format() {
        assert_eq!(serde_json::to_string(&Response::ok()).unwrap(), r#"{"status":"ok"}"#);
        let e = Response::error("nope");
        assert_eq!(serde_json::from_str::<Response>(&serde_json::to_string(&e).unwrap()).unwrap(), e);
        let s = Response::State { state: Box::default() };
        assert!(serde_json::to_string(&s).unwrap().contains("\"monitors\":[]"));
    }

    #[test]
    fn endpoints_differ_per_service() {
        assert_ne!(endpoint(SERVICE_DAEMON), endpoint(SERVICE_FX));
    }
}

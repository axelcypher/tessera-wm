//! # tessera-ipc
//!
//! The protocol spoken between Tessera processes (`tessera` daemon, `tesserac` CLI, the bar,
//! the FX service and the settings UI) and its transport. `docs/ipc.md` is the complete protocol
//! reference with examples.
//!
//! * Transport: Windows named pipes (`\\.\pipe\tessera-<service>-<session>-<user SID>`),
//!   restricted to the current user (DACL with the user SID, medium integrity label, remote
//!   clients rejected). Clients connect with `SECURITY_IDENTIFICATION` quality of service (the
//!   server cannot impersonate them) and verify that the server runs as the same user. On other
//!   platforms (development and tests) Unix domain sockets with mode `0600` are used.
//! * Framing: one JSON document per line. Requests are limited to [`MAX_REQUEST_SIZE`]; larger
//!   requests are answered with an error and the connection is closed. Responses and
//!   notifications are limited to [`MAX_MESSAGE_SIZE`].
//! * Every request gets exactly one response. A `subscribe` request is answered with `ok` and
//!   then turns the connection into a stream of [`Notification`]s.
//! * Timeouts: the server closes connections that send no complete request within
//!   [`ServeOptions::first_request_timeout`] or stay idle longer than
//!   [`ServeOptions::idle_timeout`] (subscriptions excepted). Clients give up on a response after
//!   [`DEFAULT_IO_TIMEOUT`].

#![warn(missing_docs)]

mod client;
#[cfg(windows)]
mod security;
mod server;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tessera_core::StateSnapshot;

pub use client::{Client, ClientError, DEFAULT_IO_TIMEOUT, Subscription};
pub use server::{Reply, serve, serve_with_options, serve_with_peer};

/// Protocol version; bumped on incompatible changes.
pub const PROTOCOL_VERSION: u32 = 1;

/// Upper bound for a single response or notification.
pub const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;

/// Upper bound for a single request (a command line or a query is a few hundred bytes).
pub const MAX_REQUEST_SIZE: usize = 64 * 1024;

/// Service name of the window manager daemon.
pub const SERVICE_DAEMON: &str = "wm";
/// Service name of the wallpaper/RGB service.
pub const SERVICE_FX: &str = "fx";

/// Requests understood by the window manager daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Request {
    /// Execute a command (see `tesserac help`). The text is parsed by the daemon.
    Command {
        /// The command line, e.g. `focus left`.
        command: String,
    },
    /// Answer a `tesserac query` question.
    Query {
        /// The query key, e.g. `focused-workspace-name`.
        what: String,
    },
    /// Return the complete state.
    State,
    /// Turn this connection into a notification stream.
    Subscribe,
    /// Health check.
    Ping,
    /// The status of the community rules (answered with `json`, see `docs/ipc.md`).
    CommunityRules,
    /// Check for a new version of the community rules now (answered at once; the check runs in
    /// the background).
    UpdateCommunityRules,
    /// What Tessera does with the desktop icons (answered with `json`, see `docs/ipc.md`).
    DesktopIcons,
    /// The status of the automatic updates (answered with `json`, see `docs/ipc.md`).
    UpdateStatus,
    /// Look for a new version of Tessera now (answered at once; the check runs in the
    /// background).
    CheckForUpdate,
    /// Download, verify and install the release found by the last check. The client asked the
    /// user already; `version` must name the release offered (answered at once; the download
    /// runs in the background).
    InstallUpdate {
        /// The version the user confirmed (`0.2.1`).
        version: String,
    },
}

/// Requests understood by the FX service (wallpapers and RGB).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum FxRequest {
    /// Show a wallpaper package on one monitor (or all monitors when `monitor` is `None`).
    SetWallpaper {
        /// Monitor index, or `None` for every monitor.
        monitor: Option<usize>,
        /// Name of the wallpaper package.
        name: String,
    },
    /// List installed wallpaper packages.
    ListWallpapers,
    /// Switch the RGB effect.
    SetEffect {
        /// Name of the effect package.
        name: String,
    },
    /// List installed effect packages.
    ListEffects,
    /// List detected RGB devices with their LED counts and status.
    ListDevices,
    /// "Retry now": the RGB device `device` (`None`: every device with a problem) tries to
    /// connect again at once instead of waiting for its next attempt.
    RgbRetry {
        /// The device's name as `list-devices` reports it; `None` for every device with a
        /// problem.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<String>,
    },
    /// The RGB canvas for the live preview of the device layout: the monitors, where the canvas
    /// lies on the desktop, its last image and the devices with their geometry (answered with
    /// `json`, see `docs/ipc.md`).
    RgbPreview,
    /// Pause or resume rendering.
    SetPaused {
        /// `true` pauses, `false` resumes.
        paused: bool,
    },
    /// Status overview.
    Status,
    /// Turn this connection into a notification stream.
    Subscribe,
    /// Health check.
    Ping,
}

/// A response to a request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Response {
    /// The request succeeded.
    Ok {
        /// Optional human readable details.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// The request failed.
    Error {
        /// What went wrong.
        message: String,
    },
    /// The complete window manager state.
    State {
        /// The state.
        state: Box<StateSnapshot>,
    },
    /// A text answer (queries).
    Text {
        /// The answer.
        text: String,
    },
    /// A structured answer (FX service lists and status).
    Json {
        /// The answer.
        value: serde_json::Value,
    },
    /// Answer to `ping`.
    Pong {
        /// Version of the answering process.
        version: String,
        /// Its protocol version ([`PROTOCOL_VERSION`]).
        protocol: u32,
    },
}

impl Response {
    /// `{"status":"ok"}`.
    #[must_use]
    pub const fn ok() -> Self {
        Self::Ok { message: None }
    }

    /// An error response.
    #[must_use]
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error { message: message.into() }
    }

    /// The answer to `ping`, with the version of the answering process as it shows it to
    /// people (`tessera_common::display_version`, e.g. `0.6.0 (build 25)`); clients only show it.
    #[must_use]
    pub fn pong(version: impl Into<String>) -> Self {
        Self::Pong { version: version.into(), protocol: PROTOCOL_VERSION }
    }
}

/// A pushed state change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    /// What happened (`focus`, `workspace`, `layout`, `window-managed`, `monitors`, ...).
    ///
    /// The server itself sends `lagged` (with `data = {"skipped": n}`) when a subscriber was too
    /// slow and `n` notifications were dropped; the subscriber should then request the full state.
    pub event: String,
    /// The window manager state after the change (empty for FX notifications).
    #[serde(default)]
    pub state: Option<StateSnapshot>,
    /// Additional service specific payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// Name of the notification the server sends when a subscriber lagged behind.
pub const EVENT_LAGGED: &str = "lagged";

/// Mandatory integrity level of a process (Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Integrity {
    /// Untrusted (anonymous).
    Untrusted,
    /// Low (sandboxed processes, e.g. browser renderers).
    Low,
    /// Medium (normal user processes).
    Medium,
    /// High (elevated processes).
    High,
    /// System (services) and above.
    System,
}

impl Integrity {
    /// Whether a server process of the current user with this integrity level may serve a
    /// client: at least medium. A sandboxed (low integrity) process of the same user could create
    /// the pipe name first; clients refuse it like a pipe of another user and try the private
    /// name.
    #[must_use]
    pub fn may_serve(self) -> bool {
        self >= Self::Medium
    }

    /// Classifies a mandatory label RID (`SECURITY_MANDATORY_*_RID`).
    #[must_use]
    pub const fn from_rid(rid: u32) -> Self {
        match rid {
            0..0x1000 => Self::Untrusted,
            0x1000..0x2000 => Self::Low,
            0x2000..0x3000 => Self::Medium,
            0x3000..0x4000 => Self::High,
            _ => Self::System,
        }
    }
}

/// Identity of the process on the other end of a server connection. Fields are `None` when they
/// cannot be determined (e.g. the client exited, or querying it was denied).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Peer {
    /// Process id of the client.
    pub pid: Option<u32>,
    /// Whether the client runs elevated (Windows: `TokenElevation`; Unix: uid 0).
    pub elevated: Option<bool>,
    /// The client's mandatory integrity level (Windows only).
    pub integrity: Option<Integrity>,
}

impl Peer {
    /// A peer about which nothing is known.
    #[must_use]
    pub const fn unknown() -> Self {
        Self { pid: None, elevated: None, integrity: None }
    }

    /// Whether the client is known to run elevated (unknown counts as not elevated).
    #[must_use]
    pub const fn is_elevated(&self) -> bool {
        matches!(self.elevated, Some(true))
    }
}

/// Timeouts and limits of a server (see [`serve_with_options`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServeOptions {
    /// A new connection must deliver its first complete request within this time.
    pub first_request_timeout: Duration,
    /// A connection that is not subscribed is closed after this long without a complete request.
    pub idle_timeout: Duration,
    /// Requests longer than this are answered with an error and the connection is closed.
    pub max_request_size: usize,
}

/// Default of [`ServeOptions::first_request_timeout`].
pub const FIRST_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Default of [`ServeOptions::idle_timeout`].
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

impl Default for ServeOptions {
    fn default() -> Self {
        Self {
            first_request_timeout: FIRST_REQUEST_TIMEOUT,
            idle_timeout: IDLE_TIMEOUT,
            max_request_size: MAX_REQUEST_SIZE,
        }
    }
}

/// Environment variable that moves the endpoints of a process, and of the processes it starts
/// (they inherit it), into a namespace of their own: `<namespace>.<service>` takes the place of
/// the service name in the pipe name and in the file of a private name. Tests use it so that they
/// never reach a Tessera that runs on the same machine. Accepted are 1–64 ASCII letters, digits,
/// `-` and `_`; any other value (also an empty one) stands for a namespace derived from it, never
/// for the standard endpoints. Without it the endpoints are the standard ones.
pub const NAMESPACE_ENV: &str = "TESSERA_IPC_NAMESPACE";

/// The namespace of this process, fixed at the first use of an endpoint (or by [`isolate`]).
static NAMESPACE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// Whether `name` may be used as a namespace.
fn valid_namespace(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The namespace from [`NAMESPACE_ENV`], if it is set.
fn namespace_from_env() -> Option<String> {
    std::env::var_os(NAMESPACE_ENV).map(|value| namespace_for(value.as_encoded_bytes()))
}

/// The namespace for the value `value` of [`NAMESPACE_ENV`]: the value itself if it is valid,
/// otherwise one derived from it. An unusable value must still keep the process (and the processes
/// it starts with the same value) away from the standard endpoints.
fn namespace_for(value: &[u8]) -> String {
    match std::str::from_utf8(value) {
        Ok(name) if valid_namespace(name) => name.to_owned(),
        // FNV-1a: the same in every process, unlike the hashers of the standard library.
        _ => {
            let hash = value
                .iter()
                .fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
            format!("invalid-{hash:016x}")
        }
    }
}

/// The namespace of this process (`None`: the standard endpoints). The unit tests of this crate
/// are always isolated.
fn namespace() -> Option<&'static str> {
    if cfg!(test) {
        return isolate();
    }
    NAMESPACE.get_or_init(namespace_from_env).as_deref()
}

/// The namespace the endpoints of this process are in (`None`: the standard endpoints). It is
/// fixed at the first use of an endpoint; calling this fixes it as well.
#[must_use]
pub fn current_namespace() -> Option<&'static str> {
    namespace()
}

/// For a message that says a service is not running: ` in the IPC namespace "<name>"
/// (TESSERA_IPC_NAMESPACE)` while the endpoints of this process are in a namespace, otherwise
/// nothing. A Tessera started without the variable runs in the standard namespace and is not
/// reached from another one; the message has to say so.
#[must_use]
pub fn namespace_note() -> String {
    note_for(namespace())
}

fn note_for(namespace: Option<&str>) -> String {
    namespace.map_or_else(String::new, |name| format!(" in the IPC namespace \"{name}\" ({NAMESPACE_ENV})"))
}

/// Moves the endpoints of this process into a namespace of their own, for tests: the one from
/// [`NAMESPACE_ENV`] if it is set (a test started this process), otherwise a random one. Pass the
/// result to child processes in [`NAMESPACE_ENV`] so that they use the same endpoints.
///
/// Returns `None` when this process already used the standard endpoints; it is too late to
/// isolate it then, and the caller must not connect.
#[must_use]
pub fn isolate() -> Option<&'static str> {
    NAMESPACE.get_or_init(|| Some(namespace_from_env().unwrap_or_else(random_namespace))).as_deref()
}

/// A namespace that no other process uses: the process id and 64 random bits.
fn random_namespace() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    hasher.write_u128(nanos);
    format!("test-{}-{:016x}", std::process::id(), hasher.finish())
}

/// The name of `service` in `namespace` (the service itself without one). The dot cannot appear
/// in a namespace or a standard service name, so a namespaced name never equals a standard one.
fn scoped(namespace: Option<&str>, service: &str) -> String {
    match namespace {
        Some(namespace) => format!("{namespace}.{service}"),
        None => service.to_owned(),
    }
}

/// The address of a service for the current user session.
///
/// On Windows the pipe name contains the session id and the user SID, so that processes of other
/// users (e.g. started with "Run as different user" in the same session) never collide with it.
/// [`NAMESPACE_ENV`] and [`isolate`] put a namespace in front of the service name.
#[must_use]
pub fn endpoint(service: &str) -> String {
    endpoint_in(namespace(), service)
}

/// [`endpoint`] in the namespace `namespace`.
fn endpoint_in(namespace: Option<&str>, service: &str) -> String {
    let service = scoped(namespace, service);
    #[cfg(windows)]
    {
        match security::current_user_sid() {
            Ok(sid) => format!(r"\\.\pipe\tessera-{service}-{}-{sid}", security::session_id()),
            Err(_) => format!(r"\\.\pipe\tessera-{service}-{}", security::session_id()),
        }
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, std::path::PathBuf::from);
        // SAFETY: getuid has no preconditions and cannot fail.
        let uid = unsafe { libc_getuid() };
        dir.join(format!("tessera-{service}-{uid}.sock")).display().to_string()
    }
}

/// A private name for a service whose standard pipe name is held by a process of another user
/// (pipe name squatting): the standard name followed by 128 random bits. Other users cannot guess
/// it, and they cannot read the file it is published in ([`private_name_file`]).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn private_name(standard: &str, random: [u8; 16]) -> String {
    let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
    format!("{standard}-{suffix}")
}

/// Whether `name` is a private name derived from the standard endpoint `standard`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn is_private_name(standard: &str, name: &str) -> bool {
    name.strip_prefix(standard)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|suffix| suffix.len() == 32 && suffix.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The file in which a server publishes its private name: in the user's data directory, which
/// other (unprivileged) users can neither read nor write.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn private_name_file(service: &str) -> std::path::PathBuf {
    tessera_config::paths::data_dir().join("ipc").join(format!("{}.pipe", scoped(namespace(), service)))
}

/// The private name a running server of `service` published, if any (Windows only: Unix sockets
/// live in the user's own runtime directory, where nobody else can take the name).
pub(crate) fn private_endpoint(service: &str) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let text = std::fs::read_to_string(private_name_file(service)).ok()?;
    let name = text.trim();
    is_private_name(&endpoint(service), name).then(|| name.to_owned())
}

/// The Win32 error code inside an `HRESULT` built with `HRESULT_FROM_WIN32` (`0x8007xxxx`), if
/// it is one. (`windows::core::Error` converts to `io::Error` with the raw `HRESULT`, which yields
/// wrong messages and error kinds.)
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const fn win32_code_of_hresult(hr: i32) -> Option<i32> {
    let bits = hr as u32;
    if bits & 0xFFFF_0000 == 0x8007_0000 { Some((bits & 0xFFFF) as i32) } else { None }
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
    fn private_names_extend_the_standard_name() {
        let standard = r"\\.\pipe\tessera-wm-1-S-1-5-21-1-2-3-1001";
        let name = private_name(standard, [0xab; 16]);
        assert_eq!(name, format!("{standard}-{}", "ab".repeat(16)));
        assert!(is_private_name(standard, &name));
        assert!(!is_private_name(standard, standard));
        assert!(!is_private_name(standard, &format!("{standard}-xyz")), "not 32 hex digits");
        assert!(!is_private_name(standard, &format!(r"\\.\pipe\evil-{}", "ab".repeat(16))), "another name");
        assert!(!is_private_name(standard, &format!("{standard}-{}0", "ab".repeat(16))));
    }

    #[test]
    fn endpoints_differ_per_service() {
        assert_ne!(endpoint(SERVICE_DAEMON), endpoint(SERVICE_FX));
    }

    /// Without a namespace the endpoints are the standard ones (what the installed Tessera
    /// serves); with one they differ from every standard name.
    #[test]
    fn namespaces_never_reach_the_standard_endpoints() {
        let standard = endpoint_in(None, SERVICE_DAEMON);
        #[cfg(windows)]
        {
            let sid = security::current_user_sid().unwrap();
            assert_eq!(standard, format!(r"\\.\pipe\tessera-wm-{}-{sid}", security::session_id()));
        }
        #[cfg(not(windows))]
        {
            // SAFETY: getuid has no preconditions and cannot fail.
            let uid = unsafe { libc_getuid() };
            assert!(standard.ends_with(&format!("tessera-wm-{uid}.sock")), "{standard}");
        }
        let isolated = endpoint_in(Some("test-1-ab"), SERVICE_DAEMON);
        assert!(isolated.contains("tessera-test-1-ab.wm-"), "{isolated}");
        for service in [SERVICE_DAEMON, SERVICE_FX] {
            assert_ne!(isolated, endpoint_in(None, service));
            assert_ne!(endpoint_in(Some("x"), service), endpoint_in(Some("y"), service));
        }
        assert_eq!(scoped(None, "fx"), "fx", "the file of a private name keeps its standard name");
        assert_eq!(scoped(Some("ns"), "fx"), "ns.fx");
    }

    #[test]
    fn namespaces_are_checked() {
        assert!(valid_namespace("test-123-00ff_A"));
        assert!(valid_namespace(&"a".repeat(64)));
        for bad in ["", "a.b", r"a\b", "a/b", "a b", "ä", &"a".repeat(65)] {
            assert!(!valid_namespace(bad), "{bad:?}");
        }
        assert_eq!(namespace_for(b"dev"), "dev");
        for bad in [&b""[..], b"a.b", &[b'a'; 65], &[0xff]] {
            let derived = namespace_for(bad);
            assert!(valid_namespace(&derived) && derived.starts_with("invalid-"), "{bad:?} gives {derived}");
            assert_eq!(namespace_for(bad), derived, "the same value gives the same namespace");
        }
        assert_ne!(namespace_for(b"a.b"), namespace_for(b"a.c"));
        let (a, b) = (random_namespace(), random_namespace());
        assert!(valid_namespace(&a) && a.starts_with("test-"), "{a}");
        assert_ne!(a, b);
    }

    /// `isolate` fixes one namespace for the whole process; every endpoint then uses it.
    #[test]
    fn isolated_processes_use_their_namespace() {
        let Some(namespace) = isolate() else { panic!("an endpoint was used before the test isolated") };
        assert_eq!(isolate(), Some(namespace), "the namespace stays");
        assert!(endpoint(SERVICE_DAEMON).contains(&format!("tessera-{namespace}.wm-")));
        assert!(private_name_file(SERVICE_FX).ends_with(format!("{namespace}.fx.pipe")));
    }

    /// P2v5-N1: "not running" names the namespace when there is one (the variable works in
    /// release builds as well, so a forgotten one must show), and nothing without one.
    #[test]
    fn not_running_names_the_namespace() {
        assert_eq!(note_for(None), "");
        assert_eq!(note_for(Some("dev")), " in the IPC namespace \"dev\" (TESSERA_IPC_NAMESPACE)");
        let Some(namespace) = isolate() else { panic!("an endpoint was used before the test isolated") };
        assert_eq!(current_namespace(), Some(namespace));
        let err = ClientError::NotRunning { service: SERVICE_DAEMON.into() }.to_string();
        assert_eq!(
            err,
            format!("Tessera (wm) is not running in the IPC namespace \"{namespace}\" (TESSERA_IPC_NAMESPACE)")
        );
    }

    #[test]
    fn hresults_map_to_win32_codes() {
        // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
        assert_eq!(win32_code_of_hresult(0x8007_0002_u32 as i32), Some(2));
        // HRESULT_FROM_WIN32(ERROR_PIPE_BUSY)
        assert_eq!(win32_code_of_hresult(0x8007_00E7_u32 as i32), Some(231));
        // E_FAIL is not a Win32 error.
        assert_eq!(win32_code_of_hresult(0x8000_4005_u32 as i32), None);
        assert_eq!(win32_code_of_hresult(0), None);
    }

    #[test]
    fn integrity_levels() {
        assert_eq!(Integrity::from_rid(0x0000), Integrity::Untrusted);
        assert_eq!(Integrity::from_rid(0x1000), Integrity::Low);
        assert_eq!(Integrity::from_rid(0x2000), Integrity::Medium);
        assert_eq!(Integrity::from_rid(0x2100), Integrity::Medium, "medium plus");
        assert_eq!(Integrity::from_rid(0x3000), Integrity::High);
        assert_eq!(Integrity::from_rid(0x4000), Integrity::System);
        assert_eq!(Integrity::from_rid(0x5000), Integrity::System, "protected process");
        assert!(Integrity::Medium < Integrity::High);
        assert!(!Peer::unknown().is_elevated());
        assert!(Peer { elevated: Some(true), ..Peer::unknown() }.is_elevated());
    }

    #[test]
    fn sandboxed_processes_may_not_serve() {
        // N8 (phase 2, attempt 3): a low integrity process of the same user is refused as server.
        assert!(!Integrity::Untrusted.may_serve());
        assert!(!Integrity::Low.may_serve());
        assert!(Integrity::Medium.may_serve());
        assert!(Integrity::High.may_serve());
        assert!(Integrity::System.may_serve());
    }
}

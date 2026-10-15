//! Blocking client used by the CLI, the bar and the settings UI.
//!
//! Every read and write is bounded by a timeout ([`DEFAULT_IO_TIMEOUT`], see
//! [`Client::set_timeout`]), so a hung server never blocks a client forever. On Windows the pipe
//! is opened for overlapped I/O with `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` (the
//! server may identify, but not impersonate the client) and the server must run as the same user.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{IDLE_TIMEOUT, MAX_MESSAGE_SIZE, MAX_REQUEST_SIZE, Notification, Response, endpoint};

/// How long a client waits for a response by default. Slightly longer than the daemon's own
/// limit for commands (5 s), so that a slow window manager produces the daemon's error message.
pub const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(7);

/// A connection idle for longer than this is re-established before the next request, because
/// the server closes idle connections after [`IDLE_TIMEOUT`].
const RECONNECT_AFTER_IDLE: Duration = IDLE_TIMEOUT.saturating_sub(Duration::from_secs(10));

#[cfg(windows)]
type Stream = pipe::PipeStream;
#[cfg(not(windows))]
type Stream = std::os::unix::net::UnixStream;

/// Errors of the client.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The service is not running (no pipe / socket with its name exists); names the IPC
    /// namespace of this process if there is one ([`crate::namespace_note`]).
    #[error("Tessera ({service}) is not running{}", crate::namespace_note())]
    NotRunning {
        /// The service name.
        service: String,
    },
    /// The service did not accept the connection or did not answer in time.
    #[error("timed out waiting for Tessera ({service})")]
    Timeout {
        /// The service name.
        service: String,
    },
    /// A transport error (including a server that runs as another user).
    #[error("connection error: {0}")]
    Io(#[from] io::Error),
    /// The other end sent something that is not valid protocol.
    #[error("protocol error: {0}")]
    Protocol(String),
    /// The server closed the connection.
    #[error("connection closed by the server")]
    Closed,
}

/// A connection to a Tessera service.
#[derive(Debug)]
pub struct Client {
    service: String,
    connect_timeout: Duration,
    io_timeout: Option<Duration>,
    reader: BufReader<Stream>,
    /// Bytes of a line that was only partially received when a read timed out.
    partial: Vec<u8>,
    last_used: Instant,
    /// A request failed in the middle (e.g. timed out): a late response could still arrive, so the
    /// connection must not be used for the next request.
    broken: bool,
}

#[cfg(windows)]
mod pipe {
    //! A named pipe client handle with overlapped I/O, so that reads and writes can time out.

    use std::io::{self, Read, Write};
    use std::time::Duration;

    use windows::Win32::Foundation::{
        ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT, WriteFile,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
    use windows::core::{HSTRING, PCWSTR};

    use crate::security::{OwnedHandle, to_io, verify_server};

    /// The client end of a named pipe.
    #[derive(Debug)]
    pub(crate) struct PipeStream {
        handle: OwnedHandle,
        event: OwnedHandle,
        pub(crate) timeout: Option<Duration>,
    }

    /// Opens the pipe and verifies the identity of its server.
    pub(crate) fn open(path: &str) -> io::Result<PipeStream> {
        // SAFETY: the path is a valid wide string for the duration of the call; the returned
        // handle is owned by OwnedHandle.
        let handle = unsafe {
            CreateFileW(
                &HSTRING::from(path),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        }
        .map_err(to_io)?;
        let handle = OwnedHandle(handle);
        verify_server(handle.0)?;
        // SAFETY: an unnamed manual-reset event without security attributes.
        let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(to_io)?;
        Ok(PipeStream { handle, event: OwnedHandle(event), timeout: None })
    }

    fn millis(timeout: Option<Duration>) -> u32 {
        // INFINITE is u32::MAX; cap finite timeouts just below it.
        timeout.map_or(u32::MAX, |t| u32::try_from(t.as_millis()).unwrap_or(u32::MAX - 1).min(u32::MAX - 1))
    }

    impl PipeStream {
        /// Runs one overlapped operation and waits for it (at most `timeout`).
        fn overlapped(
            &mut self,
            start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
        ) -> io::Result<usize> {
            let mut ov = OVERLAPPED { hEvent: self.event.0, ..OVERLAPPED::default() };
            // SAFETY: the event handle is valid.
            unsafe { ResetEvent(self.event.0) }.map_err(to_io)?;
            if let Err(e) = start(self.handle.0, &raw mut ov) {
                let err = to_io(e);
                if err.raw_os_error() != Some(ERROR_IO_PENDING.0 as i32) {
                    return Err(err);
                }
                // SAFETY: the event handle is valid.
                let wait = unsafe { WaitForSingleObject(self.event.0, millis(self.timeout)) };
                if wait != WAIT_OBJECT_0 {
                    // Cancel and wait for the cancellation: `ov` and the buffer must stay valid
                    // until the operation has completed.
                    let mut n = 0u32;
                    // SAFETY: `ov` belongs to the pending operation on this handle.
                    let completed = unsafe {
                        let _ = CancelIoEx(self.handle.0, Some(&raw const ov));
                        GetOverlappedResult(self.handle.0, &raw const ov, &raw mut n, true)
                    };
                    // The operation can complete between the timeout and the cancellation; then
                    // its bytes are in the buffer and must reach the caller.
                    return super::settle_cancelled(completed.is_ok().then_some(n as usize), wait == WAIT_TIMEOUT);
                }
            }
            let mut n = 0u32;
            // SAFETY: the operation has completed (synchronously or signalled); `ov` is valid.
            unsafe { GetOverlappedResult(self.handle.0, &raw const ov, &raw mut n, false) }.map_err(to_io)?;
            Ok(n as usize)
        }
    }

    fn is_disconnect(e: &io::Error) -> bool {
        matches!(e.raw_os_error(), Some(c) if c == ERROR_BROKEN_PIPE.0 as i32 || c == ERROR_PIPE_NOT_CONNECTED.0 as i32)
    }

    impl Read for PipeStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let len = buf.len().min(1 << 20);
            let buf = &mut buf[..len];
            // SAFETY: `buf` stays borrowed (and valid) until `overlapped` returns, which only happens
            // after the operation completed or was cancelled.
            match self.overlapped(|h, ov| unsafe { ReadFile(h, Some(buf), None, Some(ov)) }) {
                Err(e) if is_disconnect(&e) => Ok(0),
                other => other,
            }
        }
    }

    impl Write for PipeStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let len = buf.len().min(1 << 20);
            let buf = &buf[..len];
            // SAFETY: as for reads, `buf` outlives the operation.
            self.overlapped(|h, ov| unsafe { WriteFile(h, Some(buf), None, Some(ov)) })
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

/// The outcome of an I/O operation that was cancelled because its wait timed out (or failed):
/// `completed` is its byte count if it completed before the cancellation took effect. Then the
/// operation counts as done — for a read, the bytes are already in the caller's buffer.
#[cfg_attr(not(windows), allow(dead_code))]
fn settle_cancelled(completed: Option<usize>, timed_out: bool) -> io::Result<usize> {
    match completed {
        Some(n) => Ok(n),
        None if timed_out => Err(io::Error::new(io::ErrorKind::TimedOut, "the pipe operation timed out")),
        None => Err(io::Error::other("waiting for the pipe failed")),
    }
}

#[cfg(windows)]
fn open(path: &str) -> io::Result<Stream> {
    pipe::open(path)
}

/// Opens `path` as a client (verifying that the server runs as the current user) and closes it
/// again. Used by a server to find out who holds its pipe name.
#[cfg(windows)]
pub(crate) fn probe(path: &str) -> io::Result<()> {
    open(path).map(drop)
}

#[cfg(not(windows))]
fn open(path: &str) -> io::Result<Stream> {
    Stream::connect(path)
}

#[cfg(windows)]
fn set_timeout(stream: &mut Stream, timeout: Option<Duration>) -> io::Result<()> {
    stream.timeout = timeout;
    Ok(())
}

#[cfg(not(windows))]
fn set_timeout(stream: &mut Stream, timeout: Option<Duration>) -> io::Result<()> {
    // A zero duration is rejected by the socket API; treat it as the smallest timeout.
    let timeout = timeout.map(|t| t.max(Duration::from_millis(1)));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)
}

/// `ERROR_PIPE_BUSY`: every server instance is busy; retry shortly.
const PIPE_BUSY: i32 = 231;

/// Opens an endpoint, retrying until `deadline` while every server instance is busy.
fn open_until(path: &str, service: &str, deadline: Instant) -> Result<Stream, ClientError> {
    loop {
        match open(path) {
            Ok(stream) => return Ok(stream),
            Err(e) if e.raw_os_error() == Some(PIPE_BUSY) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) if e.raw_os_error() == Some(PIPE_BUSY) => {
                return Err(ClientError::Timeout { service: service.to_owned() });
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {
                return Err(ClientError::NotRunning { service: service.to_owned() });
            }
            Err(e) => return Err(ClientError::Io(e)),
        }
    }
}

/// How long every instance of the standard name may stay busy before the private name is tried
/// as well: a squatter can keep its own instance busy forever (the server counts a name that
/// stays busy as taken, see `server.rs`).
const BUSY_BEFORE_PRIVATE: Duration = Duration::from_millis(500);

/// Whether a failure to open the standard name means that the server may be found under a
/// private name: the name does not exist, it belongs to another user, or it stayed busy for
/// [`BUSY_BEFORE_PRIVATE`] (a [`ClientError::Timeout`]).
fn standard_name_unusable(e: &ClientError) -> bool {
    match e {
        ClientError::NotRunning { .. } | ClientError::Timeout { .. } => true,
        ClientError::Io(e) => e.kind() == io::ErrorKind::PermissionDenied,
        ClientError::Closed | ClientError::Protocol(_) => false,
    }
}

impl Client {
    /// Connects to a service, retrying for up to `timeout` while the server is busy. Responses
    /// are awaited for at most [`DEFAULT_IO_TIMEOUT`] (see [`Client::set_timeout`]).
    ///
    /// When the standard name does not exist, is served by another user or stays busy (pipe name
    /// squatting), the private name the server published is tried (see `docs/ipc.md`). A server
    /// that is merely busy is still waited for until `timeout`.
    pub fn connect(service: &str, timeout: Duration) -> Result<Self, ClientError> {
        let deadline = Instant::now() + timeout;
        let standard = endpoint(service);
        let first = open_until(&standard, service, deadline.min(Instant::now() + BUSY_BEFORE_PRIVATE));
        let mut stream = match first {
            Ok(stream) => stream,
            Err(e) if standard_name_unusable(&e) => {
                let busy = matches!(e, ClientError::Timeout { .. });
                match crate::private_endpoint(service).map(|private| open_until(&private, service, deadline)) {
                    Some(Ok(stream)) => stream,
                    // No (usable) private name: a busy server is waited for until the deadline.
                    _ if busy => open_until(&standard, service, deadline)?,
                    _ => return Err(e),
                }
            }
            Err(e) => return Err(e),
        };
        set_timeout(&mut stream, Some(DEFAULT_IO_TIMEOUT))?;
        Ok(Self {
            service: service.to_owned(),
            connect_timeout: timeout,
            io_timeout: Some(DEFAULT_IO_TIMEOUT),
            reader: BufReader::new(stream),
            partial: Vec::new(),
            last_used: Instant::now(),
            broken: false,
        })
    }

    /// Sets how long reads and writes may take (`None` waits forever).
    pub fn set_timeout(&mut self, timeout: Option<Duration>) -> Result<(), ClientError> {
        set_timeout(self.reader.get_mut(), timeout)?;
        self.io_timeout = timeout;
        Ok(())
    }

    /// The current read/write timeout.
    #[must_use]
    pub const fn timeout(&self) -> Option<Duration> {
        self.io_timeout
    }

    fn reconnect(&mut self) -> Result<(), ClientError> {
        let mut fresh = Self::connect(&self.service, self.connect_timeout)?;
        fresh.set_timeout(self.io_timeout)?;
        *self = fresh;
        Ok(())
    }

    /// Sends a request and waits for its response.
    ///
    /// The connection is re-established first when it was idle long enough for the server to
    /// close it, or when the previous request failed midway (so that a late response is never
    /// taken for the answer to this request). Long-lived clients (the bar) therefore do not need
    /// to handle these cases.
    pub fn request<Q: Serialize>(&mut self, request: &Q) -> Result<Response, ClientError> {
        if self.broken || self.last_used.elapsed() >= RECONNECT_AFTER_IDLE {
            self.reconnect()?;
        }
        let response = self.send(request).and_then(|()| self.receive());
        self.last_used = Instant::now();
        if matches!(response, Err(ClientError::Timeout { .. } | ClientError::Io(_) | ClientError::Closed)) {
            self.broken = true;
        }
        response
    }

    fn timeout_error(&self, e: io::Error) -> ClientError {
        if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
            ClientError::Timeout { service: self.service.clone() }
        } else {
            ClientError::Io(e)
        }
    }

    fn send<Q: Serialize>(&mut self, request: &Q) -> Result<(), ClientError> {
        let mut line = serde_json::to_string(request).map_err(|e| ClientError::Protocol(e.to_string()))?;
        if line.len() > MAX_REQUEST_SIZE {
            return Err(ClientError::Protocol(format!(
                "request too large ({} bytes, the limit is {MAX_REQUEST_SIZE})",
                line.len()
            )));
        }
        line.push('\n');
        let stream = self.reader.get_mut();
        stream.write_all(line.as_bytes()).and_then(|()| stream.flush()).map_err(|e| self.timeout_error(e))
    }

    fn receive<T: DeserializeOwned>(&mut self) -> Result<T, ClientError> {
        let line = match read_line_limited(&mut self.reader, &mut self.partial) {
            Ok(line) => line.ok_or(ClientError::Closed)?,
            Err(ClientError::Io(e)) => return Err(self.timeout_error(e)),
            Err(e) => return Err(e),
        };
        serde_json::from_str(&line).map_err(|e| ClientError::Protocol(format!("{e}: {}", truncate(&line))))
    }

    /// Sends a subscribe request and returns the notification stream. Notifications are awaited
    /// without a timeout (see [`Subscription::set_timeout`]).
    pub fn subscribe<Q: Serialize>(mut self, request: &Q) -> Result<Subscription, ClientError> {
        match self.request(request)? {
            Response::Ok { .. } => {
                self.set_timeout(None)?;
                Ok(Subscription { client: self })
            }
            Response::Error { message } => Err(ClientError::Protocol(message)),
            other => Err(ClientError::Protocol(format!("unexpected response {other:?}"))),
        }
    }

    /// The service this client is connected to.
    #[must_use]
    pub fn service(&self) -> &str {
        &self.service
    }
}

/// A stream of notifications. Iteration ends when the server closes the connection.
#[derive(Debug)]
pub struct Subscription {
    client: Client,
}

impl Subscription {
    /// Blocks until the next notification arrives (or the timeout set with
    /// [`Subscription::set_timeout`] elapses, which yields [`ClientError::Timeout`]).
    pub fn next_notification(&mut self) -> Result<Notification, ClientError> {
        self.client.receive()
    }

    /// Sets how long [`Subscription::next_notification`] waits (`None` = forever, the default).
    pub fn set_timeout(&mut self, timeout: Option<Duration>) -> Result<(), ClientError> {
        self.client.set_timeout(timeout)
    }
}

impl Iterator for Subscription {
    type Item = Result<Notification, ClientError>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.next_notification() {
            Err(ClientError::Closed) => None,
            other => Some(other),
        }
    }
}

fn truncate(s: &str) -> &str {
    match s.char_indices().nth(200) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Reads one line, refusing lines longer than [`MAX_MESSAGE_SIZE`]. Returns `None` on EOF.
///
/// `partial` keeps the bytes of a line whose reading was interrupted by a timeout, so that the
/// next call continues the same line instead of starting in its middle.
fn read_line_limited<R: BufRead>(reader: &mut R, partial: &mut Vec<u8>) -> Result<Option<String>, ClientError> {
    let limit = (MAX_MESSAGE_SIZE + 1).saturating_sub(partial.len()) as u64;
    // On an error `read_until` leaves the bytes read so far in `partial`.
    let n = reader.by_ref().take(limit).read_until(b'\n', partial)?;
    if n == 0 && partial.is_empty() {
        return Ok(None);
    }
    let mut buf = std::mem::take(partial);
    if buf.last() != Some(&b'\n') {
        if buf.len() > MAX_MESSAGE_SIZE {
            return Err(ClientError::Protocol("message too large".into()));
        }
        return Err(ClientError::Closed);
    }
    buf.pop();
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    String::from_utf8(buf).map(Some).map_err(|_| ClientError::Protocol("message is not valid UTF-8".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_reader_limits() {
        let mut partial = Vec::new();
        let mut r = BufReader::new(&b"hello\r\nworld"[..]);
        assert_eq!(read_line_limited(&mut r, &mut partial).unwrap().as_deref(), Some("hello"));
        assert!(matches!(read_line_limited(&mut r, &mut partial), Err(ClientError::Closed)), "unterminated line");
        let mut empty = BufReader::new(&b""[..]);
        assert!(read_line_limited(&mut empty, &mut partial).unwrap().is_none());
        let mut bad = BufReader::new(&b"\xff\xfe\n"[..]);
        assert!(matches!(read_line_limited(&mut bad, &mut partial), Err(ClientError::Protocol(_))));
    }

    /// A reader that delivers a line in two parts with a timeout in between.
    struct Interrupted(Vec<io::Result<Vec<u8>>>);

    impl Read for Interrupted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            match self.0.remove(0) {
                Ok(data) => {
                    buf[..data.len()].copy_from_slice(&data);
                    Ok(data.len())
                }
                Err(e) => Err(e),
            }
        }
    }

    #[test]
    fn a_line_interrupted_by_a_timeout_is_continued() {
        let mut r = BufReader::new(Interrupted(vec![
            Ok(b"{\"event\":".to_vec()),
            Err(io::Error::new(io::ErrorKind::TimedOut, "timeout")),
            Ok(b"\"focus\"}\n".to_vec()),
        ]));
        let mut partial = Vec::new();
        assert!(matches!(read_line_limited(&mut r, &mut partial), Err(ClientError::Io(_))));
        assert_eq!(partial, b"{\"event\":");
        assert_eq!(read_line_limited(&mut r, &mut partial).unwrap().as_deref(), Some("{\"event\":\"focus\"}"));
        assert!(partial.is_empty());
    }

    #[test]
    fn not_running() {
        let err = Client::connect("does-not-exist-test", Duration::from_millis(10)).unwrap_err();
        assert!(matches!(err, ClientError::NotRunning { .. }), "{err:?}");
    }

    #[test]
    fn an_operation_completed_before_its_cancellation_counts() {
        // N13 (phase 2, attempt 2): data read between the timeout and the cancellation is kept.
        assert_eq!(settle_cancelled(Some(17), true).unwrap(), 17);
        assert_eq!(settle_cancelled(None, true).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(settle_cancelled(None, false).unwrap_err().kind(), io::ErrorKind::Other);
    }

    #[test]
    fn private_names_are_tried_when_the_standard_name_is_unusable() {
        assert!(standard_name_unusable(&ClientError::NotRunning { service: "wm".into() }));
        assert!(standard_name_unusable(&ClientError::Io(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "other user"
        ))));
        // N8 (phase 2, attempt 3): a name that stays busy counts as taken, as for the server.
        assert!(standard_name_unusable(&ClientError::Timeout { service: "wm".into() }));
        assert!(!standard_name_unusable(&ClientError::Io(io::Error::other("x"))));
        assert!(!standard_name_unusable(&ClientError::Closed));
    }

    #[test]
    fn reconnect_happens_before_the_server_closes_idle_connections() {
        assert!(RECONNECT_AFTER_IDLE < IDLE_TIMEOUT);
        assert!(RECONNECT_AFTER_IDLE > Duration::ZERO);
    }
}

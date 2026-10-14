//! Blocking client used by the CLI, the bar and the settings UI.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{MAX_MESSAGE_SIZE, Notification, Response, endpoint};

#[cfg(windows)]
type Stream = std::fs::File;
#[cfg(not(windows))]
type Stream = std::os::unix::net::UnixStream;

/// Errors of the client.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("Tessera ({service}) is not running")]
    NotRunning { service: String },
    #[error("timed out waiting for Tessera ({service})")]
    Timeout { service: String },
    #[error("connection error: {0}")]
    Io(#[from] io::Error),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("connection closed by the server")]
    Closed,
}

/// A connection to a Tessera service.
#[derive(Debug)]
pub struct Client {
    service: String,
    reader: BufReader<Stream>,
    writer: Stream,
}

#[cfg(windows)]
fn open(path: &str) -> io::Result<Stream> {
    std::fs::OpenOptions::new().read(true).write(true).open(path)
}

#[cfg(not(windows))]
fn open(path: &str) -> io::Result<Stream> {
    Stream::connect(path)
}

#[cfg(windows)]
fn clone_stream(s: &Stream) -> io::Result<Stream> {
    s.try_clone()
}

#[cfg(not(windows))]
fn clone_stream(s: &Stream) -> io::Result<Stream> {
    s.try_clone()
}

/// `ERROR_PIPE_BUSY`: every server instance is busy; retry shortly.
const PIPE_BUSY: i32 = 231;

impl Client {
    /// Connects to a service, retrying for up to `timeout` while the server is busy.
    pub fn connect(service: &str, timeout: Duration) -> Result<Self, ClientError> {
        let path = endpoint(service);
        let deadline = Instant::now() + timeout;
        loop {
            match open(&path) {
                Ok(stream) => {
                    let writer = clone_stream(&stream)?;
                    return Ok(Self { service: service.to_owned(), reader: BufReader::new(stream), writer });
                }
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

    /// Sends a request and waits for its response.
    pub fn request<Q: Serialize>(&mut self, request: &Q) -> Result<Response, ClientError> {
        self.send(request)?;
        self.receive()
    }

    fn send<Q: Serialize>(&mut self, request: &Q) -> Result<(), ClientError> {
        let mut line = serde_json::to_string(request).map_err(|e| ClientError::Protocol(e.to_string()))?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        self.writer.flush()?;
        Ok(())
    }

    fn receive<T: DeserializeOwned>(&mut self) -> Result<T, ClientError> {
        let line = read_line_limited(&mut self.reader)?.ok_or(ClientError::Closed)?;
        serde_json::from_str(&line).map_err(|e| ClientError::Protocol(format!("{e}: {}", truncate(&line))))
    }

    /// Sends a subscribe request and returns the notification stream.
    pub fn subscribe<Q: Serialize>(mut self, request: &Q) -> Result<Subscription, ClientError> {
        match self.request(request)? {
            Response::Ok { .. } => Ok(Subscription { client: self }),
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
    /// Blocks until the next notification arrives.
    pub fn next_notification(&mut self) -> Result<Notification, ClientError> {
        self.client.receive()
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
fn read_line_limited<R: BufRead>(reader: &mut R) -> Result<Option<String>, ClientError> {
    let mut buf = Vec::new();
    let n = reader.by_ref().take(MAX_MESSAGE_SIZE as u64 + 1).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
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
        let mut r = BufReader::new(&b"hello\r\nworld"[..]);
        assert_eq!(read_line_limited(&mut r).unwrap().as_deref(), Some("hello"));
        assert!(matches!(read_line_limited(&mut r), Err(ClientError::Closed)), "unterminated line");
        let mut empty = BufReader::new(&b""[..]);
        assert!(read_line_limited(&mut empty).unwrap().is_none());
        let mut bad = BufReader::new(&b"\xff\xfe\n"[..]);
        assert!(matches!(read_line_limited(&mut bad), Err(ClientError::Protocol(_))));
    }

    #[test]
    fn not_running() {
        let err = Client::connect("does-not-exist-test", Duration::from_millis(10)).unwrap_err();
        assert!(matches!(err, ClientError::NotRunning { .. }), "{err:?}");
    }
}

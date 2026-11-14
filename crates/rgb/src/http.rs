//! A minimal HTTP/1.1 client for the WLED JSON API and the Razer Chroma REST API.
//!
//! Plain `http://` only. Bodies framed by `Content-Length`, chunked encoding or connection
//! close are supported; headers and bodies are size-limited. Connections are kept alive and
//! reused; when a reused connection turns out to be closed before any response byte arrived,
//! an idempotent request is retried once on a fresh connection. Every socket operation has a
//! timeout and a whole response must arrive within twice the I/O timeout.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crate::Problem;
use crate::net::{self, Service};
use crate::worker::{Failure as WorkerFailure, WorkerError};

/// Largest accepted response head (status line and headers).
const MAX_HEAD: usize = 16 * 1024;
/// Largest accepted response body.
const MAX_BODY: usize = 1024 * 1024;
/// Largest accepted number of header (or trailer) lines.
const MAX_HEADER_LINES: usize = 100;

/// An `http://host[:port]/path` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Url {
    host: String,
    port: u16,
    path: String,
}

impl Url {
    /// Creates a URL from parts (`path` must start with `/`).
    pub(crate) fn new(host: &str, port: u16, path: &str) -> Self {
        Self { host: host.to_lowercase(), port, path: path.into() }
    }

    /// Parses an absolute `http://` URL.
    pub(crate) fn parse(text: &str) -> Result<Self, HttpError> {
        let err = |reason| HttpError::Url { url: text.into(), reason };
        let s = text.trim();
        let rest = match (s.get(..7), s.get(7..)) {
            (Some(scheme), Some(rest)) if scheme.eq_ignore_ascii_case("http://") => rest,
            _ => return Err(err("only http:// URLs are supported")),
        };
        let (authority, path) = match rest.find(['/', '?', '#']) {
            Some(i) => rest.split_at(i),
            None => (rest, "/"),
        };
        let path = path.split('#').next().unwrap_or_default();
        let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
        if authority.contains('@') {
            return Err(err("credentials in URLs are not supported"));
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(v6) => {
                let (host, tail) = v6.split_once(']').ok_or_else(|| err("unterminated IPv6 address"))?;
                match tail {
                    "" => (host, None),
                    _ => (host, Some(tail.strip_prefix(':').ok_or_else(|| err("invalid port"))?)),
                }
            }
            None => match authority.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            },
        };
        let port = match port {
            Some(p) => p.parse::<u16>().ok().filter(|&p| p != 0).ok_or_else(|| err("invalid port"))?,
            None => 80,
        };
        if host.is_empty() {
            return Err(err("missing host"));
        }
        let bad = |s: &str| s.chars().any(|c| c.is_whitespace() || c.is_control());
        if bad(host) || bad(&path) {
            return Err(err("invalid characters"));
        }
        Ok(Self::new(host, port, &path))
    }

    /// `host:port` (IPv6 in brackets).
    pub(crate) fn authority(&self) -> String {
        net::peer(&self.host, self.port)
    }

    /// The same host and port with another path (which must start with `/`).
    pub(crate) fn with_path(&self, path: &str) -> Self {
        Self { host: self.host.clone(), port: self.port, path: path.into() }
    }

    /// Appends a path segment.
    pub(crate) fn join(&self, segment: &str) -> Self {
        let base = self.path.trim_end_matches('/');
        Self { host: self.host.clone(), port: self.port, path: format!("{base}/{segment}") }
    }

    /// Whether the host is this machine.
    pub(crate) fn is_loopback(&self) -> bool {
        self.host == "localhost" || self.host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "http://{}{}", self.authority(), self.path)
    }
}

/// HTTP request methods used here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }

    fn idempotent(self) -> bool {
        self != Self::Post
    }
}

/// An HTTP failure. The messages end up in device statuses.
#[derive(Debug, thiserror::Error)]
pub(crate) enum HttpError {
    #[error("invalid URL \"{url}\": {reason}")]
    Url { url: String, reason: &'static str },
    #[error("{0}")]
    Connect(WorkerFailure),
    #[error("request to {url} failed: {source}")]
    Io { url: String, source: io::Error },
    #[error("no answer from {url} within {ms} ms")]
    Timeout { url: String, ms: u128 },
    #[error("invalid HTTP response from {url}: {reason}")]
    Malformed { url: String, reason: &'static str },
    #[error("stopped")]
    Stopped,
}

impl From<HttpError> for WorkerError {
    fn from(e: HttpError) -> Self {
        let problem = match &e {
            HttpError::Stopped => return Self::Stopped,
            HttpError::Connect(f) => return Self::Failed(f.clone()),
            // No answer in time, or the connection broke: the network or the device.
            HttpError::Timeout { .. } | HttpError::Io { .. } => Problem::Unreachable,
            HttpError::Malformed { .. } => Problem::Protocol,
            HttpError::Url { .. } => Problem::Config,
        };
        Self::problem(problem, e.to_string())
    }
}

/// A response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Why reading a response failed.
#[derive(Debug)]
enum ReadError {
    Io(io::Error),
    Timeout,
    /// The connection closed early.
    Eof,
    Malformed(&'static str),
}

/// Buffered reading with a deadline.
struct Input<'a, R> {
    reader: &'a mut R,
    buf: Vec<u8>,
    pos: usize,
    deadline: Instant,
    /// At least one byte arrived.
    received: bool,
    /// A read returned after the deadline: the next one is not made.
    late: bool,
}

impl<R: Read> Input<'_, R> {
    fn available(&self) -> &[u8] {
        &self.buf[self.pos..]
    }

    /// Reads more bytes; `false` at end of stream.
    ///
    /// The deadline is judged after a read, not before it: data that arrived while this thread
    /// stood still past the deadline (a loaded machine) is still taken, and only the read after
    /// that one is refused.
    fn fill(&mut self) -> Result<bool, ReadError> {
        if self.late {
            return Err(ReadError::Timeout);
        }
        let mut chunk = [0u8; 4096];
        loop {
            match self.reader.read(&mut chunk) {
                Ok(0) => return Ok(false),
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    self.received = true;
                    self.late = Instant::now() >= self.deadline;
                    return Ok(true);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if net::is_timeout(&e) => return Err(ReadError::Timeout),
                Err(e) => return Err(ReadError::Io(e)),
            }
        }
    }

    /// The next line without its CRLF.
    fn line(&mut self, max: usize) -> Result<Vec<u8>, ReadError> {
        let mut searched = 0;
        loop {
            if let Some(i) = self.available()[searched..].windows(2).position(|w| w == b"\r\n") {
                let end = self.pos + searched + i;
                let line = self.buf[self.pos..end].to_vec();
                self.pos = end + 2;
                return Ok(line);
            }
            if self.available().len() > max {
                return Err(ReadError::Malformed("header line too long"));
            }
            searched = self.available().len().saturating_sub(1);
            if !self.fill()? {
                return Err(ReadError::Eof);
            }
        }
    }

    /// Appends exactly `n` bytes to `out`.
    fn exact(&mut self, n: usize, out: &mut Vec<u8>) -> Result<(), ReadError> {
        while self.available().len() < n {
            if !self.fill()? {
                return Err(ReadError::Eof);
            }
        }
        out.extend_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(())
    }

    /// Appends everything up to the end of the stream to `out`.
    fn rest(&mut self, out: &mut Vec<u8>) -> Result<(), ReadError> {
        loop {
            if self.available().len() > MAX_BODY {
                return Err(ReadError::Malformed("response body too large"));
            }
            if !self.fill()? {
                break;
            }
        }
        out.extend_from_slice(self.available());
        self.pos = self.buf.len();
        Ok(())
    }
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|b| !b.is_ascii_whitespace()).map_or(start, |i| i + 1);
    &bytes[start..end.max(start)]
}

fn contains_token(value: &[u8], token: &str) -> bool {
    value.split(|&b| b == b',').any(|t| trim(t).eq_ignore_ascii_case(token.as_bytes()))
}

/// Reads one response. Returns it and whether the connection can be reused.
fn read_response<R: Read>(input: &mut Input<'_, R>) -> Result<(Response, bool), ReadError> {
    loop {
        let status_line = input.line(MAX_HEAD)?;
        let (version, status) = match status_line.get(..12) {
            Some(head) if head.starts_with(b"HTTP/1.") && head[8] == b' ' => {
                let code = std::str::from_utf8(&head[9..12]).ok().and_then(|c| c.parse::<u16>().ok());
                (head[7], code.filter(|c| (100..=999).contains(c)).ok_or(ReadError::Malformed("bad status code"))?)
            }
            _ => return Err(ReadError::Malformed("bad status line")),
        };
        let mut length = None;
        let mut chunked = false;
        // HTTP/1.0 closes by default, HTTP/1.1 keeps the connection open.
        let mut close = version == b'0';
        let mut head_size = status_line.len();
        for lines in 0.. {
            let line = input.line(MAX_HEAD)?;
            head_size += line.len() + 2;
            if head_size > MAX_HEAD || lines >= MAX_HEADER_LINES {
                return Err(ReadError::Malformed("response headers too large"));
            }
            if line.is_empty() {
                break;
            }
            let colon = line.iter().position(|&b| b == b':').ok_or(ReadError::Malformed("bad header line"))?;
            let name = trim(&line[..colon]);
            let value = trim(&line[colon + 1..]);
            if name.eq_ignore_ascii_case(b"content-length") {
                let n = std::str::from_utf8(value).ok().and_then(|v| v.parse::<usize>().ok());
                length = Some(n.ok_or(ReadError::Malformed("bad Content-Length"))?);
            } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
                chunked = contains_token(value, "chunked");
            } else if name.eq_ignore_ascii_case(b"connection") {
                if contains_token(value, "close") {
                    close = true;
                } else if contains_token(value, "keep-alive") {
                    close = false;
                }
            }
        }
        if (100..200).contains(&status) {
            continue; // interim response (100 Continue)
        }
        let mut body = Vec::new();
        let framed = if status == 204 || status == 304 {
            true
        } else if chunked {
            read_chunked(input, &mut body)?;
            true
        } else if let Some(n) = length {
            if n > MAX_BODY {
                return Err(ReadError::Malformed("response body too large"));
            }
            input.exact(n, &mut body)?;
            true
        } else {
            input.rest(&mut body)?;
            false
        };
        let reusable = framed && !close && input.available().is_empty();
        return Ok((Response { status, body }, reusable));
    }
}

fn read_chunked<R: Read>(input: &mut Input<'_, R>, body: &mut Vec<u8>) -> Result<(), ReadError> {
    loop {
        let line = input.line(1024)?;
        let size = line.split(|&b| b == b';').next().map(trim).unwrap_or_default();
        let size = std::str::from_utf8(size)
            .ok()
            .and_then(|s| usize::from_str_radix(s, 16).ok())
            .ok_or(ReadError::Malformed("bad chunk size"))?;
        if size == 0 {
            for _ in 0..MAX_HEADER_LINES {
                if input.line(MAX_HEAD)?.is_empty() {
                    return Ok(());
                }
            }
            return Err(ReadError::Malformed("too many trailers"));
        }
        if size > MAX_BODY - body.len() {
            return Err(ReadError::Malformed("response body too large"));
        }
        input.exact(size, body)?;
        if !input.line(2)?.is_empty() {
            return Err(ReadError::Malformed("bad chunk terminator"));
        }
    }
}

/// A failed exchange.
struct Failure {
    error: HttpError,
    /// The request could have hit a stale keep-alive connection: nothing was received.
    retryable: bool,
}

/// A small HTTP client with one persistent connection.
#[derive(Debug)]
pub(crate) struct HttpClient {
    connect_timeout: Duration,
    io_timeout: Duration,
    service: Service,
    /// Open connection and the authority it belongs to.
    conn: Option<(String, TcpStream)>,
    /// Reused request buffer.
    request: Vec<u8>,
    /// Reused receive buffer.
    response: Vec<u8>,
}

impl HttpClient {
    pub(crate) fn new(connect_timeout: Duration, io_timeout: Duration, service: Service) -> Self {
        Self { connect_timeout, io_timeout, service, conn: None, request: Vec::new(), response: Vec::new() }
    }

    /// Sends a request with an optional JSON body and reads the response.
    pub(crate) fn request(
        &mut self,
        method: Method,
        url: &Url,
        body: Option<&[u8]>,
        stop: &AtomicBool,
    ) -> Result<Response, HttpError> {
        let authority = url.authority();
        let reused = matches!(&self.conn, Some((a, _)) if *a == authority);
        if !reused {
            self.conn = None;
        }
        match self.exchange(method, url, &authority, body, stop) {
            Err(f) if f.retryable && reused && method.idempotent() => {
                self.conn = None;
                self.exchange(method, url, &authority, body, stop).map_err(|f| f.error)
            }
            result => result.map_err(|f| f.error),
        }
    }

    fn exchange(
        &mut self,
        method: Method,
        url: &Url,
        authority: &str,
        body: Option<&[u8]>,
        stop: &AtomicBool,
    ) -> Result<Response, Failure> {
        let mut stream = match self.conn.take() {
            Some((_, stream)) => stream,
            None => self.connect(url, stop).map_err(|error| Failure { error, retryable: false })?,
        };
        self.request.clear();
        let _ = write!(
            self.request,
            "{} {} HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: Tessera\r\nAccept: application/json\r\n\
             Connection: keep-alive\r\n",
            method.as_str(),
            url.path
        );
        if method != Method::Get {
            let length = body.map_or(0, <[u8]>::len);
            let _ = write!(self.request, "Content-Type: application/json\r\nContent-Length: {length}\r\n");
        }
        self.request.extend_from_slice(b"\r\n");
        if let Some(body) = body {
            self.request.extend_from_slice(body);
        }
        if let Err(source) = stream.write_all(&self.request) {
            let error = if net::is_timeout(&source) {
                HttpError::Timeout { url: url.to_string(), ms: self.io_timeout.as_millis() }
            } else {
                HttpError::Io { url: url.to_string(), source }
            };
            return Err(Failure { error, retryable: true });
        }
        let mut buf = std::mem::take(&mut self.response);
        buf.clear();
        let deadline = Instant::now() + 2 * self.io_timeout;
        let mut input = Input { reader: &mut stream, buf, pos: 0, deadline, received: false, late: false };
        let result = read_response(&mut input);
        let received = input.received;
        // Keep the buffer for the next request unless an unusually large response grew it.
        if input.buf.capacity() <= 64 * 1024 {
            self.response = input.buf;
        }
        match result {
            Ok((response, reusable)) => {
                if reusable {
                    self.conn = Some((authority.to_owned(), stream));
                }
                Ok(response)
            }
            Err(e) => {
                let error = match e {
                    ReadError::Timeout => HttpError::Timeout { url: url.to_string(), ms: self.io_timeout.as_millis() },
                    ReadError::Io(source) => HttpError::Io { url: url.to_string(), source },
                    ReadError::Eof => HttpError::Malformed { url: url.to_string(), reason: "connection closed early" },
                    ReadError::Malformed(reason) => HttpError::Malformed { url: url.to_string(), reason },
                };
                // A reused connection the server had already closed fails before any byte
                // arrives; a slow server (timeout) is not retried.
                let retryable = !received && !matches!(error, HttpError::Timeout { .. });
                Err(Failure { error, retryable })
            }
        }
    }

    fn connect(&self, url: &Url, stop: &AtomicBool) -> Result<TcpStream, HttpError> {
        let stream =
            net::connect(&url.host, url.port, self.connect_timeout, self.service, stop).map_err(|e| match e {
                WorkerError::Stopped => HttpError::Stopped,
                WorkerError::Failed(f) => HttpError::Connect(f),
            })?;
        let setup = |s: &TcpStream| -> io::Result<()> {
            s.set_nodelay(true)?;
            s.set_read_timeout(Some(self.io_timeout))?;
            s.set_write_timeout(Some(self.io_timeout))
        };
        setup(&stream).map_err(|source| HttpError::Io { url: url.to_string(), source })?;
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn parse(raw: &[u8]) -> Result<(Response, bool), ReadError> {
        let mut reader = raw;
        let mut input = Input {
            reader: &mut reader,
            buf: Vec::new(),
            pos: 0,
            deadline: Instant::now() + Duration::from_secs(5),
            received: false,
            late: false,
        };
        read_response(&mut input)
    }

    #[test]
    fn urls() {
        let u = Url::parse("http://localhost:54235/razer/chromasdkapp").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("localhost", 54235, "/razer/chromasdkapp"));
        assert!(u.is_loopback());
        assert_eq!(u.join("keyboard").to_string(), "http://localhost:54235/razer/chromasdkapp/keyboard");
        assert_eq!(u.with_path("/razer/chromasdk").to_string(), "http://localhost:54235/razer/chromasdk");
        let u = Url::parse("HTTP://WLED.local").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("wled.local", 80, "/"));
        assert!(!u.is_loopback());
        assert_eq!(u.join("json").to_string(), "http://wled.local:80/json");
        let u = Url::parse("http://[::1]:8080/chromasdk/").unwrap();
        assert_eq!((u.host.as_str(), u.port), ("::1", 8080));
        assert!(u.is_loopback());
        assert_eq!(u.join("heartbeat").to_string(), "http://[::1]:8080/chromasdk/heartbeat");
        let u = Url::parse("http://127.0.0.1:1?x=1#frag").unwrap();
        assert_eq!(u.path, "/?x=1");
        for bad in [
            "https://localhost/",
            "localhost:80",
            "http://",
            "http://:80/",
            "http://host:99999/",
            "http://host:0/",
            "http://user@host/",
            "http://host/a b",
            "http://host/a\r\nX: y",
            "http://[::1/",
            "http://[::1]x/",
        ] {
            assert!(Url::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn content_length_and_keep_alive() {
        let (r, reusable) = parse(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello").unwrap();
        assert_eq!(r, Response { status: 200, body: b"hello".to_vec() });
        assert!(reusable);
        let (_, reusable) = parse(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
        assert!(!reusable);
        let (_, reusable) = parse(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
        assert!(!reusable);
        let (_, reusable) = parse(b"HTTP/1.0 200 OK\r\nConnection: Keep-Alive\r\nContent-Length: 0\r\n\r\n").unwrap();
        assert!(reusable);
        // No framing: read to the end of the stream; the connection cannot be reused.
        let (r, reusable) = parse(b"HTTP/1.1 200 OK\r\n\r\n{\"a\":1}").unwrap();
        assert_eq!(r.body, b"{\"a\":1}");
        assert!(!reusable);
        // Interim responses are skipped; 204 has no body.
        let (r, _) = parse(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n").unwrap();
        assert_eq!(r, Response { status: 204, body: Vec::new() });
    }

    #[test]
    fn chunked_bodies() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n6;ext=1\r\npedia \r\nE\r\nin \r\n\r\nchunks.\r\n0\r\nX-Trailer: 1\r\n\r\n";
        let (r, reusable) = parse(raw).unwrap();
        assert_eq!(String::from_utf8(r.body).unwrap(), "Wikipedia in \r\n\r\nchunks.");
        assert!(reusable);
        assert!(matches!(
            parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n"),
            Err(ReadError::Malformed("bad chunk size"))
        ));
        assert!(matches!(
            parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabc\r\n0\r\n\r\n"),
            Err(ReadError::Malformed(_))
        ));
        assert!(matches!(
            parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFFFFFFFF\r\n"),
            Err(ReadError::Malformed("response body too large"))
        ));
    }

    #[test]
    fn malformed_responses_are_errors() {
        for raw in [
            &b"garbage\r\n\r\n"[..],
            b"HTTP/1.1 2x0 OK\r\n\r\n",
            b"HTTP/2 200 OK\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nNoColon\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\n\r\n",
        ] {
            assert!(matches!(parse(raw), Err(ReadError::Malformed(_))), "{}", String::from_utf8_lossy(raw));
        }
        assert!(matches!(parse(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort"), Err(ReadError::Eof)));
        assert!(matches!(parse(b""), Err(ReadError::Eof)));
        let long_header = [b"HTTP/1.1 200 OK\r\nX: ".as_slice(), &vec![b'a'; MAX_HEAD + 10], b"\r\n\r\n"].concat();
        assert!(matches!(parse(&long_header), Err(ReadError::Malformed(_))));
        let many = [b"HTTP/1.1 200 OK\r\n".as_slice(), &b"A: b\r\n".repeat(MAX_HEADER_LINES + 1), b"\r\n"].concat();
        assert!(matches!(parse(&many), Err(ReadError::Malformed("response headers too large"))));
    }

    /// A server answering every request on a connection; `close_after` closes the connection
    /// after that many responses without announcing it (a stale keep-alive connection).
    fn serve(close_after: usize) -> (u16, Arc<AtomicUsize>, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (c, r) = (connections.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                c.fetch_add(1, Ordering::SeqCst);
                let r = r.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut stream = stream;
                    for _ in 0..close_after {
                        let mut head = String::new();
                        let mut length = 0;
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            if let Some(v) = line.strip_prefix("Content-Length: ") {
                                length = v.trim().parse().unwrap();
                            }
                            head.push_str(&line);
                            if line == "\r\n" {
                                break;
                            }
                        }
                        let mut body = vec![0; length];
                        reader.read_exact(&mut body).unwrap();
                        r.lock().unwrap().push(format!("{head}{}", String::from_utf8_lossy(&body)));
                        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
                    }
                });
            }
        });
        (port, connections, requests)
    }

    /// Generous timeouts for a server that does answer: on a loaded machine (parallel builds and
    /// test instances) the test server may stand still for many seconds, and a timeout would fail
    /// the request.
    const PATIENT: Duration = Duration::from_secs(60);

    /// P5v10-N3: a response that is waiting is read even if the deadline passed meanwhile (the
    /// worker thread stood still after its request); only a further read is refused.
    #[test]
    fn a_response_that_came_is_read_after_the_deadline() {
        let mut reader: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let mut input = Input {
            reader: &mut reader,
            buf: Vec::new(),
            pos: 0,
            deadline: Instant::now(),
            received: false,
            late: false,
        };
        let (response, _) = read_response(&mut input).unwrap();
        assert_eq!(response, Response { status: 200, body: b"ok".to_vec() });
        assert!(matches!(input.fill(), Err(ReadError::Timeout)), "no read after a late one");
    }

    /// A body without a length that never ends, a byte every few milliseconds.
    struct Drip(&'static [u8]);

    impl Read for Drip {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if let Some((first, rest)) = self.0.split_first() {
                buf[0] = *first;
                self.0 = rest;
            } else {
                std::thread::sleep(Duration::from_millis(5));
                buf[0] = b'x';
            }
            Ok(1)
        }
    }

    /// P5v11-N1: data that keeps coming does not make a response wait longer than its deadline
    /// (one read after it).
    #[test]
    fn a_response_that_never_ends_ends_at_the_deadline() {
        let mut reader = Drip(b"HTTP/1.1 200 OK\r\n\r\n");
        let mut input = Input {
            reader: &mut reader,
            buf: Vec::new(),
            pos: 0,
            deadline: Instant::now() + Duration::from_millis(100),
            received: false,
            late: false,
        };
        let t = Instant::now();
        assert!(matches!(read_response(&mut input), Err(ReadError::Timeout)));
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    }

    #[test]
    fn client_reuses_connections_and_retries_stale_ones() {
        let stop = AtomicBool::new(false);
        let (port, connections, requests) = serve(usize::MAX);
        let mut client = HttpClient::new(PATIENT, PATIENT, Service::Razer);
        let url = Url::new("127.0.0.1", port, "/a");
        for _ in 0..3 {
            let r = client.request(Method::Put, &url, Some(b"{}"), &stop).unwrap();
            assert_eq!(r, Response { status: 200, body: b"ok".to_vec() });
        }
        assert_eq!(connections.load(Ordering::SeqCst), 1);
        let first = requests.lock().unwrap()[0].clone();
        assert!(first.starts_with(&format!("PUT /a HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n")), "{first}");
        assert!(first.ends_with("Content-Type: application/json\r\nContent-Length: 2\r\n\r\n{}"), "{first}");

        // The server drops each connection after one response: the second request finds the
        // kept connection closed and transparently retries on a new one.
        let (port, connections, _) = serve(1);
        let url = Url::new("127.0.0.1", port, "/b");
        for _ in 0..3 {
            client.request(Method::Get, &url, None, &stop).unwrap();
        }
        assert_eq!(connections.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn client_errors() {
        let stop = AtomicBool::new(false);
        let closed = crate::net::ClosedPort::new();
        let port = closed.port();
        // The connection to the silent server below must not time out: only its answer may.
        let mut client = HttpClient::new(PATIENT, Duration::from_millis(200), Service::Wled);
        let e = client.request(Method::Get, &Url::new("127.0.0.1", port, "/"), None, &stop).unwrap_err();
        assert!(e.to_string().starts_with("connection refused by 127.0.0.1:"), "{e}");
        // A server that accepts but never answers (the system accepts for it).
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::new("127.0.0.1", silent.local_addr().unwrap().port(), "/json/info");
        // On a loaded Windows machine a connection to a listening socket of this machine failed
        // now and then (with many test threads connecting at once); that is not what is tested
        // here, so it is tried again.
        let mut attempts = 0;
        let e = loop {
            attempts += 1;
            match client.request(Method::Get, &url, None, &stop).unwrap_err() {
                HttpError::Connect(_) if attempts < 5 => continue,
                e => break e,
            }
        };
        assert!(matches!(e, HttpError::Timeout { .. }), "{e}");
        assert_eq!(
            WorkerError::from(e),
            WorkerError::problem(Problem::Unreachable, format!("no answer from {url} within 200 ms"))
        );
        assert_eq!(WorkerError::from(HttpError::Stopped), WorkerError::Stopped);
    }
}

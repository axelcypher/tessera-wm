//! What a tile asks its system, and how: the [`TileQuery`] of a widget, the HTTP requests of each
//! kind, the credentials they carry and how the answers become [`TileData`].
//!
//! The transport ([`Fetch`]) and the secret store ([`Secrets`]) are traits, so that everything
//! here is tested without a network; on Windows they are WinHTTP and the Credential Manager
//! (`crate::win`). Secrets are read for every fetch and dropped right after it; they never
//! appear in an error, a log or the `Debug` output of a request.

use std::fmt;

use tessera_config::secret::SecretRef;
use tessera_config::widget::{WallpaperWidget, WidgetKind, is_web_address};

use crate::data::{self, ParseError, TileData};
use crate::view::Lang;

/// What a status tile fetches. Widgets with equal queries share one fetch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TileQuery {
    /// The kind of system.
    pub kind: WidgetKind,
    /// Its address, without a trailing `/`.
    pub url: String,
    /// Bearer token.
    pub token: Option<SecretRef>,
    /// User of basic authentication.
    pub username: String,
    /// Password of basic authentication.
    pub password: Option<SecretRef>,
    /// Komodo's API key.
    pub api_key: Option<SecretRef>,
    /// Komodo's API secret.
    pub api_secret: Option<SecretRef>,
    /// Kubernetes: ask Longhorn as well.
    pub longhorn: bool,
    /// Glances: the disks to show.
    pub mounts: Vec<String>,
    /// Milliseconds between two fetches.
    pub refresh_ms: u64,
}

impl TileQuery {
    /// The query of a status tile (`None`: not a tile, or no usable `url`).
    #[must_use]
    pub fn of(w: &WallpaperWidget) -> Option<Self> {
        // An address with credentials in it (`user:pw@`) is refused: it would reach logs.
        if !w.is_tile() || !is_web_address(&w.url) || Target::of(&w.url).is_none() {
            return None;
        }
        let (lo, hi) = tessera_config::widget::REFRESH_RANGE;
        let refresh =
            if w.refresh.is_finite() { w.refresh.clamp(lo, hi) } else { tessera_config::widget::DEFAULT_REFRESH };
        Some(Self {
            kind: w.kind,
            url: w.url.trim().trim_end_matches('/').to_owned(),
            token: w.token.clone(),
            username: w.username.trim().to_owned(),
            password: w.password.clone(),
            api_key: w.api_key.clone(),
            api_secret: w.api_secret.clone(),
            longhorn: w.kind == WidgetKind::Kubernetes && w.longhorn,
            mounts: if w.kind == WidgetKind::Glances {
                w.mounts.iter().map(|m| m.trim().to_owned()).collect()
            } else {
                Vec::new()
            },
            refresh_ms: (f64::from(refresh) * 1000.0).round() as u64,
        })
    }
}

/// Where a request goes: an address split for the transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// `https`.
    pub secure: bool,
    /// The host name or IP address (an IPv6 address without its brackets).
    pub host: String,
    /// The port (the scheme's default if the address has none).
    pub port: u16,
    /// Path and query, starting with `/`.
    pub object: String,
}

impl Target {
    /// Splits an `http://` or `https://` address; `None` for another scheme, no host, a bad port
    /// or credentials in the address.
    #[must_use]
    pub fn of(url: &str) -> Option<Self> {
        let url = url.trim();
        let (scheme, rest) = url.split_once("://")?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        if authority.contains('@') {
            return None;
        }
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (host, after) = v6.split_once(']')?;
            (host, after.strip_prefix(':'))
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        let port = match port {
            Some(p) => p.parse().ok().filter(|&p| p != 0)?,
            None if secure => 443,
            None => 80,
        };
        if host.is_empty() || host.contains(':') && !authority.starts_with('[') {
            return None;
        }
        let tail = tail.split('#').next().unwrap_or_default();
        let object = if tail.starts_with('/') { tail.to_owned() } else { format!("/{tail}") };
        Some(Self { secure, host: host.to_owned(), port, object })
    }
}

/// The HTTP method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET`.
    Get,
    /// `POST` with a JSON body.
    Post,
}

/// One HTTP request.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// The method.
    pub method: Method,
    /// The whole address.
    pub url: String,
    /// Header names and values; values may be secrets.
    pub headers: Vec<(&'static str, String)>,
    /// The body of a `POST` (JSON).
    pub body: Option<String>,
}

// Header values may be secrets: only their names are shown.
impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &self.headers.iter().map(|(k, _)| *k).collect::<Vec<_>>())
            .field("body", &self.body.as_ref().map(String::len))
            .finish()
    }
}

/// An HTTP answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The body.
    pub body: Vec<u8>,
}

/// Why a request got no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// No connection, a timeout, a name that does not resolve.
    Unreachable(String),
    /// The certificate was refused (untrusted, expired, issued for another name).
    Certificate(String),
    /// Anything else (an answer that is too large, a broken connection).
    Other(String),
}

/// Sends requests (WinHTTP on Windows; a fake in tests).
pub trait Fetch: Send + Sync {
    /// Sends `request` and waits for the whole answer.
    ///
    /// # Errors
    ///
    /// No answer, see [`FetchError`].
    fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError>;
}

/// Reads secrets (the Credential Manager and the environment on Windows; a fake in tests).
pub trait Secrets: Send + Sync {
    /// The secret `reference` names.
    ///
    /// # Errors
    ///
    /// It cannot be read; the message names the reference, never a secret.
    fn read(&self, reference: &SecretRef) -> Result<String, String>;
}

/// The text of a stored credential: UTF-16LE as `cmdkey` and the Credential Manager store it,
/// otherwise UTF-8; trailing NULs are dropped. `None` if it is neither.
#[must_use]
pub fn decode_credential(blob: &[u8]) -> Option<String> {
    let utf16 = |blob: &[u8]| {
        let units: Vec<u16> = blob.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16(&units).ok()
    };
    let even = blob.len().is_multiple_of(2);
    let text = if even && !blob.is_empty() && blob.iter().skip(1).step_by(2).all(|&b| b == 0) {
        utf16(blob)
    } else if let Ok(text) = std::str::from_utf8(blob) {
        Some(text.to_owned())
    } else if even {
        utf16(blob)
    } else {
        None
    }?;
    Some(text.trim_end_matches('\0').to_owned())
}

/// What went wrong with a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// No answer.
    Unreachable,
    /// The certificate was refused.
    Certificate,
    /// 401 or 403: the credentials were refused or are missing.
    Refused,
    /// Another status than 2xx.
    Http(u16),
    /// The answer could not be read.
    Answer,
    /// A credential could not be read.
    Credential,
}

/// Why a tile shows `Error`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TileError {
    /// What went wrong.
    pub kind: ErrorKind,
    /// The details for the status and the log (no secrets).
    pub detail: String,
}

impl TileError {
    fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self { kind, detail: detail.into() }
    }

    /// The short reason a tile shows below `Error`.
    #[must_use]
    pub fn reason(&self, lang: Lang) -> String {
        let de = lang == Lang::De;
        match self.kind {
            ErrorKind::Unreachable => if de { "keine Antwort" } else { "no answer" }.to_owned(),
            ErrorKind::Certificate => if de { "Zertifikat abgelehnt" } else { "certificate refused" }.to_owned(),
            ErrorKind::Refused => if de { "Zugang abgelehnt" } else { "access denied" }.to_owned(),
            ErrorKind::Http(code) => format!("HTTP {code}"),
            ErrorKind::Answer => if de { "Antwort unlesbar" } else { "unreadable answer" }.to_owned(),
            ErrorKind::Credential => if de { "Zugangsdaten fehlen" } else { "credential missing" }.to_owned(),
        }
    }
}

impl fmt::Display for TileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

impl From<ParseError> for TileError {
    fn from(e: ParseError) -> Self {
        Self::new(ErrorKind::Answer, e.0)
    }
}

/// Base64 (standard alphabet, with padding) for basic authentication.
#[must_use]
pub fn base64(input: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn secret(secrets: &dyn Secrets, r: &SecretRef, key: &str) -> Result<String, TileError> {
    secrets.read(r).map_err(|e| TileError::new(ErrorKind::Credential, format!("{key}: {e}")))
}

/// The headers that authenticate requests to this system.
fn auth_headers(q: &TileQuery, secrets: &dyn Secrets) -> Result<Vec<(&'static str, String)>, TileError> {
    let mut headers = vec![("Accept", "application/json".to_owned())];
    if let Some(token) = &q.token {
        let t = secret(secrets, token, "token")?;
        headers.push(("Authorization", format!("Bearer {}", t.trim())));
    } else if let Some(password) = &q.password
        && !q.username.is_empty()
    {
        let p = secret(secrets, password, "password")?;
        headers.push(("Authorization", format!("Basic {}", base64(format!("{}:{p}", q.username).as_bytes()))));
    }
    if q.kind == WidgetKind::Komodo {
        let missing = || TileError::new(ErrorKind::Credential, "komodo needs api_key and api_secret");
        let key = secret(secrets, q.api_key.as_ref().ok_or_else(missing)?, "api_key")?;
        let value = secret(secrets, q.api_secret.as_ref().ok_or_else(missing)?, "api_secret")?;
        headers.push(("X-Api-Key", key.trim().to_owned()));
        headers.push(("X-Api-Secret", value.trim().to_owned()));
        headers.push(("Content-Type", "application/json".to_owned()));
    }
    Ok(headers)
}

/// The paths a kind asks, in order (`(path, required)`).
#[must_use]
pub fn paths(q: &TileQuery) -> Vec<(&'static str, bool)> {
    match q.kind {
        WidgetKind::Kubernetes => {
            let mut p = vec![("/api/v1/nodes", true), ("/apis/metrics.k8s.io/v1beta1/nodes", false)];
            if q.longhorn {
                p.push(("/apis/longhorn.io/v1beta2/namespaces/longhorn-system/nodes", false));
            }
            p
        }
        WidgetKind::Glances => vec![("/api/4/cpu", true), ("/api/4/mem", true), ("/api/4/fs", true)],
        WidgetKind::CrontabUi => vec![("/api/upcoming", true)],
        WidgetKind::BackupUi => vec![("/api/summary", true)],
        // One result per endpoint is enough (the last one).
        WidgetKind::Gatus => vec![("/api/v1/endpoints/statuses?page=1&pageSize=1", true)],
        WidgetKind::ArgoCd => {
            vec![("/api/v1/applications?fields=items.metadata.name,items.status.sync.status,items.status.health", true)]
        }
        WidgetKind::Komodo => vec![("/read", true)],
        WidgetKind::AudioTrace | WidgetKind::Lyrics => Vec::new(),
    }
}

/// The body of Komodo's request.
pub const KOMODO_BODY: &str = r#"{"type":"GetStacksSummary","params":{}}"#;

/// The jobs a crontab-ui tile lists.
pub const MAX_JOBS: usize = 3;

fn send(
    q: &TileQuery,
    fetch: &dyn Fetch,
    headers: &[(&'static str, String)],
    path: &str,
) -> Result<Vec<u8>, TileError> {
    let komodo = q.kind == WidgetKind::Komodo;
    let request = HttpRequest {
        method: if komodo { Method::Post } else { Method::Get },
        url: format!("{}{path}", q.url),
        headers: headers.to_vec(),
        body: komodo.then(|| KOMODO_BODY.to_owned()),
    };
    let response = fetch.fetch(&request).map_err(|e| match e {
        FetchError::Unreachable(d) => TileError::new(ErrorKind::Unreachable, d),
        FetchError::Certificate(d) => TileError::new(ErrorKind::Certificate, d),
        FetchError::Other(d) => TileError::new(ErrorKind::Unreachable, d),
    })?;
    match response.status {
        200..=299 => Ok(response.body),
        code @ (401 | 403) => Err(TileError::new(ErrorKind::Refused, format!("{path}: HTTP {code}"))),
        code => Err(TileError::new(ErrorKind::Http(code), format!("{path}: HTTP {code}"))),
    }
}

/// Fetches and reads the figures of a tile.
///
/// # Errors
///
/// A credential cannot be read, a required request fails or its answer cannot be read.
pub fn fetch_tile(q: &TileQuery, fetch: &dyn Fetch, secrets: &dyn Secrets) -> Result<TileData, TileError> {
    let headers = auth_headers(q, secrets)?;
    let mut bodies: Vec<Option<Vec<u8>>> = Vec::new();
    for (path, required) in paths(q) {
        match send(q, fetch, &headers, path) {
            Ok(body) => bodies.push(Some(body)),
            Err(e) if required => return Err(e),
            Err(e) => {
                tracing::debug!(url = %q.url, "optional request failed: {e}");
                bodies.push(None);
            }
        }
    }
    drop(headers);
    let body = |i: usize| bodies.get(i).and_then(Option::as_deref);
    let first = body(0).unwrap_or_default();
    Ok(match q.kind {
        WidgetKind::Kubernetes => TileData::Cluster(data::cluster(first, body(1), body(2))?),
        WidgetKind::Glances => {
            TileData::Host(data::host(first, body(1).unwrap_or_default(), body(2).unwrap_or_default(), &q.mounts)?)
        }
        WidgetKind::CrontabUi => TileData::Jobs(data::jobs(first, MAX_JOBS)?),
        WidgetKind::BackupUi => TileData::Backups(data::backups(first)?),
        WidgetKind::Gatus => TileData::Endpoints(data::endpoints(first)?),
        WidgetKind::ArgoCd => TileData::Apps(data::apps(first)?),
        WidgetKind::Komodo => TileData::Stacks(data::stacks(first)?),
        WidgetKind::AudioTrace | WidgetKind::Lyrics => {
            return Err(TileError::new(ErrorKind::Answer, "not a status tile"));
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    /// Answers by path; records the requests.
    #[derive(Default)]
    pub(crate) struct FakeFetch {
        pub answers: HashMap<String, Result<HttpResponse, FetchError>>,
        pub seen: Mutex<Vec<HttpRequest>>,
    }

    impl FakeFetch {
        pub(crate) fn with(answers: &[(&str, u16, &str)]) -> Self {
            let answers = answers
                .iter()
                .map(|(url, status, body)| {
                    ((*url).to_owned(), Ok(HttpResponse { status: *status, body: body.as_bytes().to_vec() }))
                })
                .collect();
            Self { answers, seen: Mutex::new(Vec::new()) }
        }
    }

    impl Fetch for FakeFetch {
        fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
            self.seen.lock().unwrap().push(request.clone());
            self.answers.get(&request.url).cloned().unwrap_or_else(|| Err(FetchError::Unreachable("no route".into())))
        }
    }

    pub(crate) struct FakeSecrets;

    impl Secrets for FakeSecrets {
        fn read(&self, reference: &SecretRef) -> Result<String, String> {
            match reference {
                SecretRef::CredMan(name) if name == "missing" => Err(format!("no credential '{name}'")),
                SecretRef::CredMan(name) | SecretRef::Env(name) => Ok(format!("secret-of-{name}")),
                SecretRef::Invalid(e) => Err(e.to_string()),
            }
        }
    }

    fn query(kind: WidgetKind, f: impl FnOnce(&mut WallpaperWidget)) -> TileQuery {
        let mut w = WallpaperWidget { kind, url: "https://sys.example.internal/".into(), ..WallpaperWidget::default() };
        f(&mut w);
        TileQuery::of(&w).unwrap()
    }

    #[test]
    fn addresses_are_split() {
        let t = Target::of("https://k3s.example.internal:6443/api/v1/nodes?x=1#f").unwrap();
        assert_eq!(
            t,
            Target {
                secure: true,
                host: "k3s.example.internal".into(),
                port: 6443,
                object: "/api/v1/nodes?x=1".into()
            }
        );
        let t = Target::of("HTTP://10.0.0.5?q").unwrap();
        assert_eq!((t.secure, t.host.as_str(), t.port, t.object.as_str()), (false, "10.0.0.5", 80, "/?q"));
        let t = Target::of("https://[fd00::1]:8443/x").unwrap();
        assert_eq!((t.host.as_str(), t.port, t.object.as_str()), ("fd00::1", 8443, "/x"));
        assert_eq!(Target::of("https://h.example.internal").unwrap().port, 443);
        for bad in
            ["ftp://h", "https://", "https://h:0/", "https://h:99999/", "https://u:p@h/", "https://a:b:c/", "h/x"]
        {
            assert!(Target::of(bad).is_none(), "{bad}");
        }
        // Credentials in the address: no query, so they never reach a log.
        let w = WallpaperWidget {
            kind: WidgetKind::Gatus,
            url: "https://u:p@h.example.internal".into(),
            ..WallpaperWidget::default()
        };
        assert!(TileQuery::of(&w).is_none());
    }

    #[test]
    fn credentials_are_decoded() {
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(decode_credential(&utf16("geheim")).as_deref(), Some("geheim"));
        assert_eq!(decode_credential(&utf16("Grüße\0")).as_deref(), Some("Grüße"));
        assert_eq!(decode_credential(&utf16("鍵")).as_deref(), Some("鍵"));
        assert_eq!(decode_credential(b"token-123").as_deref(), Some("token-123"));
        assert_eq!(decode_credential(b"").as_deref(), Some(""));
        assert_eq!(decode_credential(&[0xff, 0xfe, 0xfd]), None);
    }

    #[test]
    fn base64_encodes() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"user:pass"), "dXNlcjpwYXNz");
    }

    #[test]
    fn queries_of_widgets() {
        let q = query(WidgetKind::Glances, |w| {
            w.refresh = 1.0;
            w.longhorn = true;
            w.mounts = vec![" /data ".into()];
        });
        assert_eq!((q.url.as_str(), q.refresh_ms, q.longhorn), ("https://sys.example.internal", 5000, false));
        assert_eq!(q.mounts, ["/data"]);
        assert!(TileQuery::of(&WallpaperWidget::default()).is_none(), "not a tile");
        assert!(TileQuery::of(&WallpaperWidget { kind: WidgetKind::Gatus, ..WallpaperWidget::default() }).is_none());
    }

    #[test]
    fn komodo_posts_with_its_keys() {
        let q = query(WidgetKind::Komodo, |w| {
            w.api_key = Some(SecretRef::CredMan("k".into()));
            w.api_secret = Some(SecretRef::Env("S".into()));
        });
        let fetch = FakeFetch::with(&[("https://sys.example.internal/read", 200, r#"{"total":2,"running":2}"#)]);
        let data = fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        assert!(matches!(data, TileData::Stacks(s) if s.running == 2));
        let seen = fetch.seen.lock().unwrap();
        let r = &seen[0];
        assert_eq!((r.method, r.body.as_deref()), (Method::Post, Some(KOMODO_BODY)));
        assert!(r.headers.contains(&("X-Api-Key", "secret-of-k".into())));
        assert!(r.headers.contains(&("X-Api-Secret", "secret-of-S".into())));
        assert!(!format!("{r:?}").contains("secret-of"), "secrets stay out of Debug");
        // Without keys: a credential error, no request.
        let q = query(WidgetKind::Komodo, |_| {});
        assert_eq!(fetch_tile(&q, &FakeFetch::default(), &FakeSecrets).unwrap_err().kind, ErrorKind::Credential);
    }

    #[test]
    fn tokens_and_basic_authentication() {
        let q = query(WidgetKind::ArgoCd, |w| w.token = Some(SecretRef::CredMan("argo".into())));
        let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
        let fetch = FakeFetch::with(&[(&url, 200, r#"{"items":[]}"#)]);
        fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        assert!(fetch.seen.lock().unwrap()[0].headers.contains(&("Authorization", "Bearer secret-of-argo".into())));
        let q = query(WidgetKind::Gatus, |w| {
            w.username = "u".into();
            w.password = Some(SecretRef::Env("P".into()));
        });
        let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
        let fetch = FakeFetch::with(&[(&url, 200, "[]")]);
        fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        let expected = format!("Basic {}", base64(b"u:secret-of-P"));
        assert!(fetch.seen.lock().unwrap()[0].headers.contains(&("Authorization", expected)));
        let q = query(WidgetKind::ArgoCd, |w| w.token = Some(SecretRef::CredMan("missing".into())));
        let e = fetch_tile(&q, &FakeFetch::default(), &FakeSecrets).unwrap_err();
        assert_eq!((e.kind, e.detail.as_str()), (ErrorKind::Credential, "token: no credential 'missing'"));
    }

    #[test]
    fn errors_of_requests() {
        let q = query(WidgetKind::BackupUi, |_| {});
        let url = "https://sys.example.internal/api/summary";
        let e = fetch_tile(&q, &FakeFetch::with(&[(url, 401, "")]), &FakeSecrets).unwrap_err();
        assert_eq!((e.kind, e.reason(Lang::De)), (ErrorKind::Refused, "Zugang abgelehnt".to_owned()));
        let e = fetch_tile(&q, &FakeFetch::with(&[(url, 502, "")]), &FakeSecrets).unwrap_err();
        assert_eq!(e.reason(Lang::En), "HTTP 502");
        let e = fetch_tile(&q, &FakeFetch::with(&[(url, 200, "<html>")]), &FakeSecrets).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Answer);
        let e = fetch_tile(&q, &FakeFetch::default(), &FakeSecrets).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unreachable);
    }

    #[test]
    fn kubernetes_needs_only_the_node_list() {
        let q = query(WidgetKind::Kubernetes, |w| w.token = Some(SecretRef::Env("T".into())));
        assert_eq!(paths(&q).len(), 3);
        let nodes = r#"{"items":[{"status":{"capacity":{"cpu":"2","memory":"1Gi"},"conditions":[{"type":"Ready","status":"True"}]}}]}"#;
        let fetch = FakeFetch::with(&[("https://sys.example.internal/api/v1/nodes", 200, nodes)]);
        let TileData::Cluster(c) = fetch_tile(&q, &fetch, &FakeSecrets).unwrap() else { panic!("cluster") };
        assert_eq!((c.nodes, c.nodes_ready, c.cpu_percent, c.longhorn), (1, 1, None, None));
        assert_eq!(fetch.seen.lock().unwrap().len(), 3, "metrics and Longhorn were asked");
    }
}

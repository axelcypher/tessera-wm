//! What a tile asks its system, and how: the [`TileQuery`] of a widget, the HTTP requests of each
//! kind, the credentials they carry and how the answers become [`TileData`].
//!
//! The transport ([`Fetch`]) and the secret store ([`Secrets`]) are traits, so that everything
//! here is tested without a network; on Windows they are WinHTTP and the Credential Manager
//! (`crate::win`). Secrets are read for every fetch and dropped right after it; they never
//! appear in an error, a log or the `Debug` output of a request.
//!
//! Which credentials a tile sends is decided by [`tessera_config::credentials::tile_auth`]: the
//! references written in the file, else the standard entries of its kind. A missing standard
//! entry of a system that answers without credentials (`gatus`, `backup-ui`, `crontab-ui`) leaves
//! the request without them; one of a system that needs them (`kubernetes`, `argocd`, `komodo`)
//! is an error that names the entry and where Castellan takes it from.

use std::fmt;

use tessera_config::credentials::{Authorization, BasicUser, Credential, TileAuth, missing_entry_text};
use tessera_config::secret::{SecretRef, SecretRefError, VaultSource};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::data::{self, ParseError, TileData};
use crate::view::Lang;

/// What a status tile fetches. Widgets with equal queries share one fetch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TileQuery {
    /// The kind of system.
    pub kind: WidgetKind,
    /// Its address, without a trailing `/`.
    pub url: String,
    /// The credentials it sends, with the standards of its kind applied.
    pub auth: TileAuth,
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
        if !w.is_tile() || Target::of(&w.url).is_none() {
            return None;
        }
        let (lo, hi) = tessera_config::widget::REFRESH_RANGE;
        let refresh =
            if w.refresh.is_finite() { w.refresh.clamp(lo, hi) } else { tessera_config::widget::DEFAULT_REFRESH };
        Some(Self {
            kind: w.kind,
            url: w.url.trim().trim_end_matches('/').to_owned(),
            auth: tessera_config::credentials::tile_auth(w),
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

/// Where a request goes: an address split for the transport (the same split as the
/// configuration check, [`tessera_config::widget::WebTarget`]).
pub use tessera_config::widget::WebTarget as Target;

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

// Header values may be secrets: they are wiped with the request.
impl Drop for HttpRequest {
    fn drop(&mut self) {
        for (_, value) in &mut self.headers {
            wipe(value);
        }
    }
}

/// Overwrites the bytes of `s` with zeros and empties it, so that a secret leaves no copy in
/// the memory it gives back.
pub(crate) fn wipe(s: &mut String) {
    // SAFETY: zero bytes are valid UTF-8, so the string stays valid; the writes are volatile so
    // that they are not left out as dead stores.
    unsafe {
        for b in s.as_bytes_mut() {
            std::ptr::write_volatile(b, 0);
        }
    }
    s.clear();
}

/// A secret read for a request, wiped when dropped.
struct SecretText(String);

impl Drop for SecretText {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// The headers of a tile's requests, wiped when dropped (also on an early return).
struct Headers(Vec<(&'static str, String)>);

impl Headers {
    /// Adds a header whose value is `parts` joined, built without reallocating (no stray copy).
    fn push(&mut self, name: &'static str, parts: &[&str]) {
        let mut value = String::with_capacity(parts.iter().map(|p| p.len()).sum());
        for p in parts {
            value.push_str(p);
        }
        self.0.push((name, value));
    }
}

impl Drop for Headers {
    fn drop(&mut self) {
        for (_, value) in &mut self.0 {
            wipe(value);
        }
    }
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

/// Why a secret cannot be read; the message names the reference, never a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// There is no such entry or variable, or it is empty.
    Missing(String),
    /// It exists but cannot be used (not text, an error of the store).
    Unreadable(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(m) | Self::Unreadable(m) => f.write_str(m),
        }
    }
}

/// Where a secret store looks a reference up ([`lookup`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// The generic credential of the Credential Manager with this name.
    Entry(String),
    /// The environment variable with this name.
    Env(String),
    /// Not a reference.
    Invalid(SecretRefError),
}

/// Where the secret of `reference` is read, the one mapping of the store on Windows: a `vault:`
/// reference (also a standard entry, and a `credman:` name under the naming rule, which
/// [`tessera_config::credentials::tile_auth`] turns into one) is the entry named after its Vault
/// field ([`VaultSource::target`]), another `credman:` name is that entry, `env:` the variable.
#[must_use]
pub fn lookup(reference: &SecretRef) -> Lookup {
    match reference {
        SecretRef::Vault(source) => Lookup::Entry(source.target()),
        SecretRef::CredMan(name) => Lookup::Entry(name.clone()),
        SecretRef::Env(name) => Lookup::Env(name.clone()),
        SecretRef::Invalid(e) => Lookup::Invalid(*e),
    }
}

/// Reads secrets (the Credential Manager and the environment on Windows; a fake in tests). A
/// `vault:` reference and a standard entry are read from the Credential Manager entry named
/// after the Vault field ([`VaultSource::target`], see [`lookup`]), never from Vault.
pub trait Secrets: Send + Sync {
    /// The secret `reference` names.
    ///
    /// # Errors
    ///
    /// It is missing or cannot be read, see [`SecretError`].
    fn read(&self, reference: &SecretRef) -> Result<String, SecretError>;
}

/// The text of a stored credential: UTF-16LE as `cmdkey` and the Credential Manager store it,
/// otherwise UTF-8; trailing NULs and a line break at the end are dropped. `None` if it is
/// neither.
#[must_use]
pub fn decode_credential(blob: &[u8]) -> Option<String> {
    let utf16 = |blob: &[u8]| {
        let mut units: Vec<u16> = blob.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let text = String::from_utf16(&units).ok();
        for unit in &mut units {
            // SAFETY: a valid, aligned element of the vector; volatile so the wipe stays.
            unsafe { std::ptr::write_volatile(unit, 0) };
        }
        text
    };
    let even = blob.len().is_multiple_of(2);
    let mut text = if even && !blob.is_empty() && blob.iter().skip(1).step_by(2).all(|&b| b == 0) {
        utf16(blob)
    } else if let Ok(text) = std::str::from_utf8(blob) {
        Some(text.to_owned())
    } else if even {
        utf16(blob)
    } else {
        None
    }?;
    text.truncate(text.trim_end_matches('\0').trim_end_matches(['\r', '\n']).len());
    Some(text)
}

/// Why a stored credential holds no value the tiles can send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unusable {
    /// Empty, or nothing but white space and line endings: the entry counts as missing.
    Empty,
    /// Neither UTF-16LE nor UTF-8.
    NotText,
}

/// The value of a stored credential ([`decode_credential`]) unless it is [`Unusable`]. This is the
/// one rule of the tiles, which send the value, and of the settings' page System › Credentials,
/// which shows *Present* only for a value the tiles would send: an empty value counts as
/// missing on both.
///
/// # Errors
///
/// The value is empty or not text, see [`Unusable`].
pub fn credential_value(blob: &[u8]) -> Result<String, Unusable> {
    match decode_credential(blob) {
        Some(text) if !text.trim().is_empty() => Ok(text),
        Some(mut text) => {
            wipe(&mut text);
            Err(Unusable::Empty)
        }
        None => Err(Unusable::NotText),
    }
}

/// [`credential_value`] when only the state matters: the decoded value is overwritten at once.
///
/// # Errors
///
/// The value is empty or not text, see [`Unusable`].
pub fn credential_state(blob: &[u8]) -> Result<(), Unusable> {
    credential_value(blob).map(|mut text| wipe(&mut text))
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
    /// The Vault field whose Credential Manager entry is missing ([`ErrorKind::Credential`] of a
    /// standard entry or a `vault:` reference).
    pub entry: Option<VaultSource>,
}

impl TileError {
    fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self { kind, detail: detail.into(), entry: None }
    }

    /// A missing entry of the shared rule: the detail is the uniform text of the Latinum
    /// applications (in English, like all of the status), the tile names the entry in its own
    /// language ([`Self::reason`]).
    fn missing(source: &VaultSource) -> Self {
        Self { kind: ErrorKind::Credential, detail: missing_entry_text(source), entry: Some(source.clone()) }
    }

    /// The short reason a tile shows below `Error`.
    #[must_use]
    pub fn reason(&self, lang: Lang) -> String {
        let de = lang == Lang::De;
        if let Some(source) = &self.entry {
            let entry = source.target();
            return if de { format!("Eintrag „{entry}“ fehlt") } else { format!("entry \"{entry}\" missing") };
        }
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

/// Reads the credential `c` of a tile with `auth`: `None` when it is a standard entry that may
/// be missing and is (the request goes without it).
fn secret(secrets: &dyn Secrets, auth: &TileAuth, c: &Credential) -> Result<Option<SecretText>, TileError> {
    match secrets.read(&c.reference) {
        Ok(value) => Ok(Some(SecretText(value))),
        Err(SecretError::Missing(e)) if auth.may_skip(c) => {
            tracing::debug!(key = c.key, "no standard entry, asking without it: {e}");
            Ok(None)
        }
        Err(SecretError::Missing(e)) => match c.source() {
            Some(source) => Err(TileError::missing(source)),
            None => Err(TileError::new(ErrorKind::Credential, format!("{}: {e}", c.key))),
        },
        Err(SecretError::Unreadable(e)) => Err(TileError::new(ErrorKind::Credential, format!("{}: {e}", c.key))),
    }
}

/// The headers that authenticate requests to this system.
fn auth_headers(q: &TileQuery, secrets: &dyn Secrets) -> Result<Headers, TileError> {
    let mut headers = Headers(Vec::new());
    headers.push("Accept", &["application/json"]);
    let auth = &q.auth;
    match &auth.authorization {
        Authorization::None => {}
        Authorization::Bearer(token) => {
            if let Some(t) = secret(secrets, auth, token)? {
                headers.push("Authorization", &["Bearer ", t.0.trim()]);
            }
        }
        Authorization::Basic { user, password } => {
            let user = match user {
                BasicUser::Name(name) => Some(SecretText(name.clone())),
                BasicUser::Entry(c) => secret(secrets, auth, c)?,
            };
            // Both are needed: missing optional standards (both halves empty) leave basic
            // authentication out; with one half written, the other is required
            // (`TileAuth::may_skip`), so `secret` names its entry instead.
            if let Some(user) = user
                && let Some(p) = secret(secrets, auth, password)?
            {
                let pair = SecretText([user.0.as_str(), ":", &p.0].concat());
                let encoded = SecretText(base64(pair.0.as_bytes()));
                headers.push("Authorization", &["Basic ", &encoded.0]);
            }
        }
    }
    if let Some((key, value)) = &auth.api_keys {
        let key = secret(secrets, auth, key)?;
        let value = secret(secrets, auth, value)?;
        if let (Some(key), Some(value)) = (key, value) {
            headers.push("X-Api-Key", &[key.0.trim()]);
            headers.push("X-Api-Secret", &[value.0.trim()]);
        }
    }
    if q.kind == WidgetKind::Komodo {
        headers.push("Content-Type", &["application/json"]);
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
        // Every planned job (crontab-ui's limit), so that one that failed is found even when
        // three others run before it.
        WidgetKind::CrontabUi => vec![("/api/upcoming?limit=50", true)],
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
    let response = fetch.fetch(&request).map_err(|e| {
        let (kind, detail) = match e {
            FetchError::Unreachable(d) | FetchError::Other(d) => (ErrorKind::Unreachable, d),
            FetchError::Certificate(d) => (ErrorKind::Certificate, d),
        };
        tracing::debug!(url = %request.url, "request failed: {detail}");
        TileError::new(kind, format!("{path}: {}", without_address(&detail, &request.url, &q.url)))
    })?;
    match response.status {
        200..=299 => Ok(response.body),
        code @ (401 | 403) => Err(TileError::new(ErrorKind::Refused, format!("{path}: HTTP {code}"))),
        code => Err(TileError::new(ErrorKind::Http(code), format!("{path}: HTTP {code}"))),
    }
}

/// `detail` without the address of the system: the status shows the path of the request and the
/// reason, never the host (internal names) or the query of the configured address.
fn without_address(detail: &str, request_url: &str, url: &str) -> String {
    let mut d = detail.replace(request_url, "").replace(url.trim(), "");
    if let Some(t) = Target::of(url)
        && !t.host.is_empty()
    {
        d = replace_ignoring_case(&d, &t.host, "the server");
    }
    d.trim_start_matches([':', ' ']).trim().to_owned()
}

/// `text` with every occurrence of `what` replaced by `with`, ignoring ASCII case (host names are
/// case-insensitive, and a transport may write them in capitals).
fn replace_ignoring_case(text: &str, what: &str, with: &str) -> String {
    let (lower, what) = (text.to_ascii_lowercase(), what.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    // ASCII lowercasing keeps every byte offset, so the matches in `lower` are char boundaries
    // of `text` as well.
    for (at, _) in lower.match_indices(&what) {
        if at >= rest {
            out.push_str(&text[rest..at]);
            out.push_str(with);
            rest = at + what.len();
        }
    }
    out.push_str(&text[rest..]);
    out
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
        match send(q, fetch, &headers.0, path) {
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
        // Asked, even when the optional request failed and there is no body.
        WidgetKind::Kubernetes => {
            TileData::Cluster(data::Cluster { longhorn_asked: q.longhorn, ..data::cluster(first, body(1), body(2))? })
        }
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

    /// Every entry exists (its value names it), except those named `missing` or with `missing`
    /// in their Vault path.
    pub(crate) struct FakeSecrets;

    impl Secrets for FakeSecrets {
        fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
            match reference {
                SecretRef::CredMan(name) if name == "missing" => {
                    Err(SecretError::Missing(format!("no credential '{name}'")))
                }
                SecretRef::Vault(s) if s.path().contains("missing") => {
                    Err(SecretError::Missing(format!("no credential '{}'", s.target())))
                }
                SecretRef::CredMan(name) | SecretRef::Env(name) => Ok(format!("secret-of-{name}")),
                SecretRef::Vault(s) => Ok(format!("secret-of-{}", s.target())),
                SecretRef::Invalid(e) => Err(SecretError::Unreadable(e.to_string())),
            }
        }
    }

    /// A Credential Manager without any entry (no Castellan, nothing stored by hand).
    pub(crate) struct NoEntries;

    impl Secrets for NoEntries {
        fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
            Err(SecretError::Missing(format!("no credential for {reference}")))
        }
    }

    fn query(kind: WidgetKind, f: impl FnOnce(&mut WallpaperWidget)) -> TileQuery {
        let mut w = WallpaperWidget { kind, url: "https://sys.example.internal/".into(), ..WallpaperWidget::default() };
        f(&mut w);
        TileQuery::of(&w).unwrap()
    }

    /// A transport that fails naming the address, as WinHTTP's messages may.
    struct Down;

    impl Fetch for Down {
        fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
            Err(FetchError::Unreachable(format!("{}: timeout talking to sys.example.internal", request.url)))
        }
    }

    #[test]
    fn errors_name_the_path_never_the_address() {
        let q = query(WidgetKind::Gatus, |w| w.url = "https://sys.example.internal:8443/gatus".into());
        let e = fetch_tile(&q, &Down, &FakeSecrets).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unreachable);
        assert!(!e.detail.contains("example.internal") && !e.detail.contains("8443"), "{}", e.detail);
        assert!(e.detail.starts_with("/api/v1/endpoints/statuses"), "the path of the request: {}", e.detail);
        assert!(e.detail.contains("timeout"), "the reason: {}", e.detail);
        // HTTP errors name the path too.
        let q = query(WidgetKind::Komodo, |w| {
            w.api_key = Some(SecretRef::CredMan("k".into()));
            w.api_secret = Some(SecretRef::CredMan("s".into()));
        });
        let fetch = FakeFetch::with(&[("https://sys.example.internal/read", 401, "")]);
        assert_eq!(fetch_tile(&q, &fetch, &FakeSecrets).unwrap_err().detail, "/read: HTTP 401");
        // A host in capitals is removed as well (P9v14-N5).
        let d = without_address("SYS.Example.Internal refused", "https://x/y", "https://sys.example.internal");
        assert_eq!(d, "the server refused");
        assert_eq!(replace_ignoring_case("ÄbcABC abc", "abc", "_"), "Äbc_ _");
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
        for bad in [
            "ftp://h",
            "https://",
            "https://h:0/",
            "https://h:99999/",
            "https://h:abc/",
            "https://u:p@h/",
            "https://a:b:c/",
        ] {
            assert!(Target::of(bad).is_none(), "{bad}");
        }
        for bad in ["h/x", "https://[fd00::1]x/", "https://h.example.internal/a b"] {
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
        // A line break at the end is dropped (UTF-16LE or UTF-8).
        assert_eq!(decode_credential(&utf16("token\r\n")).as_deref(), Some("token"));
        assert_eq!(decode_credential(b"token\n").as_deref(), Some("token"));
        assert_eq!(decode_credential(&utf16("鍵")).as_deref(), Some("鍵"));
        assert_eq!(decode_credential(b"token-123").as_deref(), Some("token-123"));
        assert_eq!(decode_credential(b"").as_deref(), Some(""));
        assert_eq!(decode_credential(&[0xff, 0xfe, 0xfd]), None);
        // The rule of the tiles and the settings' page: an empty value counts as missing.
        assert_eq!(credential_value(&utf16("token\r\n")).as_deref(), Ok("token"));
        let empties: [Vec<u8>; 7] =
            [Vec::new(), b"\n".to_vec(), b"\r\n".to_vec(), b"  ".to_vec(), utf16("\r\n"), utf16(" \t "), utf16("\0")];
        for empty in &empties {
            assert_eq!(credential_value(empty), Err(Unusable::Empty), "{empty:?}");
            assert_eq!(credential_state(empty), Err(Unusable::Empty), "{empty:?}");
        }
        assert_eq!(credential_state(&[0xff, 0xfe, 0xfd]), Err(Unusable::NotText));
        assert_eq!(credential_state(&utf16("geheim")), Ok(()));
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
        // Without keys in the file: the standard entries.
        drop(seen);
        let q = query(WidgetKind::Komodo, |_| {});
        let fetch = FakeFetch::with(&[("https://sys.example.internal/read", 200, r#"{"total":2,"running":2}"#)]);
        fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        let headers = fetch.seen.lock().unwrap()[0].headers.clone();
        assert!(headers.contains(&("X-Api-Key", "secret-of-apps/server/komodo/api-tessera/API_KEY".into())));
        assert!(headers.contains(&("X-Api-Secret", "secret-of-apps/server/komodo/api-tessera/API_SECRET".into())));
        // Missing: an error naming the first entry, no request.
        let fetch = FakeFetch::default();
        let e = fetch_tile(&q, &fetch, &NoEntries).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Credential);
        assert_eq!(e.entry.map(|s| s.target()).as_deref(), Some("apps/server/komodo/api-tessera/API_KEY"));
        assert!(fetch.seen.lock().unwrap().is_empty());
    }

    /// Systems that need credentials (`argocd`, `kubernetes`, `komodo`) name a missing standard
    /// entry with the uniform text; the others ask without credentials, as before.
    #[test]
    fn a_missing_standard_entry_is_an_error_only_where_credentials_are_needed() {
        let q = query(WidgetKind::ArgoCd, |_| {});
        let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
        let fetch = FakeFetch::with(&[(&url, 200, r#"{"items":[]}"#)]);
        fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        let expected = ("Authorization", "Bearer secret-of-apps/server/argocd/api-tessera/TOKEN".to_owned());
        assert!(fetch.seen.lock().unwrap()[0].headers.contains(&expected));
        let e = fetch_tile(&q, &FakeFetch::default(), &NoEntries).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Credential);
        assert_eq!(
            e.detail,
            "The entry \"apps/server/argocd/api-tessera/TOKEN\" is missing from the Windows Credential Manager. \
             Castellan creates it from Vault (apps/server/argocd/api-tessera#TOKEN); without Castellan, store it by \
             hand under Settings › Credentials."
        );
        assert_eq!(e.reason(Lang::De), "Eintrag „apps/server/argocd/api-tessera/TOKEN“ fehlt");
        assert_eq!(e.reason(Lang::En), "entry \"apps/server/argocd/api-tessera/TOKEN\" missing");
        // Kubernetes: the entry of its name.
        let q = query(WidgetKind::Kubernetes, |w| w.name = "k3s".into());
        let e = fetch_tile(&q, &FakeFetch::default(), &NoEntries).unwrap_err();
        assert_eq!(e.entry.map(|s| s.target()).as_deref(), Some("apps/server/k3s/api-tessera/TOKEN"));

        // gatus: the standard token if there is one, else no Authorization header and no error.
        let q = query(WidgetKind::Gatus, |_| {});
        let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
        let fetch = FakeFetch::with(&[(&url, 200, "[]")]);
        fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        fetch_tile(&q, &fetch, &NoEntries).unwrap();
        let seen = fetch.seen.lock().unwrap();
        assert!(
            seen[0].headers.contains(&("Authorization", "Bearer secret-of-apps/server/gatus/api-tessera/TOKEN".into()))
        );
        assert!(!seen[1].headers.iter().any(|(k, _)| *k == "Authorization"), "{:?}", seen[1]);
        drop(seen);

        // backup-ui and crontab-ui: basic authentication from the standard entries, or none.
        for kind in [WidgetKind::BackupUi, WidgetKind::CrontabUi] {
            let q = query(kind, |_| {});
            let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
            let body = if kind == WidgetKind::BackupUi { r#"{"ok":1}"# } else { "[]" };
            let fetch = FakeFetch::with(&[(&url, 200, body)]);
            fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
            fetch_tile(&q, &fetch, &NoEntries).unwrap();
            let k = kind.as_str();
            let pair = format!(
                "secret-of-apps/server/{k}/api-tessera/USERNAME:secret-of-apps/server/{k}/api-tessera/PASSWORD"
            );
            let seen = fetch.seen.lock().unwrap();
            assert!(seen[0].headers.contains(&("Authorization", format!("Basic {}", base64(pair.as_bytes())))));
            assert!(!seen[1].headers.iter().any(|(k, _)| *k == "Authorization"));
        }
        // A user written in the file with the standard password.
        let q = query(WidgetKind::BackupUi, |w| w.username = "backup".into());
        let fetch = FakeFetch::with(&[("https://sys.example.internal/api/summary", 200, "{}")]);
        fetch_tile(&q, &fetch, &FakeSecrets).unwrap();
        let pair = "backup:secret-of-apps/server/backup-ui/api-tessera/PASSWORD";
        assert!(
            fetch.seen.lock().unwrap()[0]
                .headers
                .contains(&("Authorization", format!("Basic {}", base64(pair.as_bytes()))))
        );

        // A `vault:` reference written in the file is never optional.
        let q = query(WidgetKind::Gatus, |w| {
            w.token = Some(SecretRef::parse("vault:apps/server/missing/x#TOKEN").unwrap())
        });
        let e = fetch_tile(&q, &FakeFetch::default(), &FakeSecrets).unwrap_err();
        assert_eq!(e.entry.map(|s| s.target()).as_deref(), Some("apps/server/missing/x/TOKEN"));
        // Other errors are not about an entry.
        assert_eq!(TileError::new(ErrorKind::Refused, "x").entry, None);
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
        assert!(c.longhorn_asked, "asked, so the tile says that Longhorn has no data");
        assert_eq!(fetch.seen.lock().unwrap().len(), 3, "metrics and Longhorn were asked");
    }
}

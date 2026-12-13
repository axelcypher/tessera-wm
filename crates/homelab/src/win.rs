//! Windows: the transport ([`WinHttp`]), the secret store ([`SystemSecrets`]) and the display
//! language.
//!
//! WinHTTP uses the system's proxy configuration and certificate store: a system with its own
//! certificate authority (k3s) needs that authority in the user's "Trusted Root Certification
//! Authorities". Redirects are not followed (a redirect would carry the credentials to another
//! address) and cookies are not kept.

use std::ffi::c_void;

use tessera_config::secret::SecretRef;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR, ERROR_WINHTTP_NAME_NOT_RESOLVED,
    ERROR_WINHTTP_SECURE_CERT_CN_INVALID, ERROR_WINHTTP_SECURE_CERT_DATE_INVALID, ERROR_WINHTTP_SECURE_CERT_REV_FAILED,
    ERROR_WINHTTP_SECURE_CERT_REVOKED, ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE, ERROR_WINHTTP_SECURE_FAILURE,
    ERROR_WINHTTP_SECURE_INVALID_CA, ERROR_WINHTTP_SECURE_INVALID_CERT, ERROR_WINHTTP_TIMEOUT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_CLIENT_CERT_CONTEXT, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
use windows::core::{PCWSTR, w};

use crate::fetch::{
    Fetch, FetchError, HttpRequest, HttpResponse, Lookup, Method, SecretError, Secrets, Target, Unusable,
    credential_value, lookup,
};
use crate::view::Lang;

/// Timeouts of name resolution, connecting, sending and receiving (milliseconds).
const TIMEOUT_MS: i32 = 10_000;
/// Largest answer accepted (a node list of Kubernetes is some hundred kilobytes).
const MAX_BODY: usize = 4 * 1024 * 1024;

/// NUL-terminated UTF-16 copy of a string.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, what: &str) -> Result<Self, FetchError> {
        if raw.is_null() {
            return Err(failure(what, &windows::core::Error::from_thread()));
        }
        Ok(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle returned by WinHTTP, closed exactly once (children before parents:
        // they are dropped in reverse order of creation).
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// The Win32 error code of a WinHTTP failure.
fn win32_code(e: &windows::core::Error) -> u32 {
    #[allow(clippy::cast_sign_loss)]
    let hr = e.code().0 as u32;
    // HRESULT_FROM_WIN32: facility 7.
    if hr & 0xffff_0000 == 0x8007_0000 { hr & 0xffff } else { hr }
}

/// A transport error, sorted by what the tile shows (the message names no secret).
fn failure(what: &str, e: &windows::core::Error) -> FetchError {
    let detail = format!("{what}: {}", e.message());
    match win32_code(e) {
        ERROR_WINHTTP_CANNOT_CONNECT
        | ERROR_WINHTTP_CONNECTION_ERROR
        | ERROR_WINHTTP_NAME_NOT_RESOLVED
        | ERROR_WINHTTP_TIMEOUT => FetchError::Unreachable(detail),
        ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE
        | ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_INVALID_CERT => FetchError::Certificate(detail),
        _ => FetchError::Other(detail),
    }
}

/// The headers of a request as one block, wiped when dropped (values may be secrets); the
/// values are copied into it without a temporary string.
struct HeaderBlock(Vec<u16>);

impl HeaderBlock {
    fn of(request: &HttpRequest) -> Self {
        // Room for every unit up front: a growing vector would leave copies of the secrets in
        // the memory it gives back (UTF-16 needs at most one unit per UTF-8 byte).
        let room = request.headers.iter().map(|(name, value)| name.len() + value.len() + 4).sum();
        let mut block = Self(Vec::with_capacity(room));
        for (name, value) in &request.headers {
            block.0.extend(name.encode_utf16());
            block.0.extend(": ".encode_utf16());
            // A line break in a value would start a new header.
            block.0.extend(value.chars().filter(|c| !matches!(c, '\r' | '\n')).flat_map(|c| {
                let mut units = [0u16; 2];
                let n = c.encode_utf16(&mut units).len();
                units.into_iter().take(n)
            }));
            block.0.extend("\r\n".encode_utf16());
        }
        block
    }
}

impl Drop for HeaderBlock {
    fn drop(&mut self) {
        for unit in &mut self.0 {
            // SAFETY: a valid, aligned element of the vector; volatile so the wipe stays.
            unsafe { std::ptr::write_volatile(unit, 0) };
        }
    }
}

/// HTTP over WinHTTP, one session for every request; usable from several threads at once.
pub struct WinHttp {
    session: Handle,
}

impl std::fmt::Debug for WinHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WinHttp")
    }
}

// SAFETY: a synchronous WinHTTP session handle may be used by several threads at once (every
// request gets its own connection and request handles); it is closed only when dropped.
unsafe impl Send for WinHttp {}
// SAFETY: see above; `WinHttp` has no other state.
unsafe impl Sync for WinHttp {}

impl WinHttp {
    /// A session with the system's proxy configuration.
    ///
    /// # Errors
    ///
    /// WinHTTP cannot be initialised.
    pub fn open() -> Result<Self, String> {
        // SAFETY: static NUL-terminated user agent; no explicit proxy.
        let raw = unsafe {
            WinHttpOpen(w!("tessera-fx"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)
        };
        let session = Handle::new(raw, "WinHttpOpen").map_err(|e| format!("{e:?}"))?;
        // SAFETY: valid session handle.
        unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) }
            .map_err(|e| format!("WinHttpSetTimeouts: {e}"))?;
        Ok(Self { session })
    }
}

impl Fetch for WinHttp {
    fn fetch(&self, request: &HttpRequest) -> Result<HttpResponse, FetchError> {
        let target = Target::of(&request.url).ok_or_else(|| FetchError::Other("not an http(s) address".into()))?;
        let host = wide(&target.host);
        let object = wide(&target.object);
        // SAFETY: valid session handle and NUL-terminated host name.
        let connection =
            Handle::new(unsafe { WinHttpConnect(self.session.0, PCWSTR(host.as_ptr()), target.port, 0) }, "connect")?;
        let flags = if target.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let verb = match request.method {
            Method::Get => w!("GET"),
            Method::Post => w!("POST"),
        };
        // SAFETY: valid connection handle, NUL-terminated verb and object name, default version,
        // referrer and accept types.
        let handle = Handle::new(
            unsafe {
                WinHttpOpenRequest(
                    connection.0,
                    verb,
                    PCWSTR(object.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    flags,
                )
            },
            "request",
        )?;
        let features = (WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS).to_ne_bytes();
        // SAFETY: valid request handle; the option takes a DWORD.
        unsafe { WinHttpSetOption(Some(handle.0.cast_const()), WINHTTP_OPTION_DISABLE_FEATURE, Some(&features)) }
            .map_err(|e| failure("options", &e))?;
        if target.secure {
            // No client certificate: a server that asks for one (the k3s API accepts them besides
            // tokens) would otherwise end the request with ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED
            // before anything is sent. An empty value is WINHTTP_NO_CLIENT_CERT_CONTEXT; on a plain
            // http:// request WinHTTP refuses the option (ERROR_WINHTTP_INCORRECT_HANDLE_STATE).
            // SAFETY: valid request handle; this option takes no buffer.
            unsafe { WinHttpSetOption(Some(handle.0.cast_const()), WINHTTP_OPTION_CLIENT_CERT_CONTEXT, None) }
                .map_err(|e| failure("options", &e))?;
        }
        let headers = HeaderBlock::of(request);
        let body = request.body.as_deref().unwrap_or_default().as_bytes();
        let len = u32::try_from(body.len()).map_err(|_| FetchError::Other("the request is too large".into()))?;
        let optional = (!body.is_empty()).then(|| body.as_ptr().cast::<c_void>());
        // SAFETY: valid request handle; the header block and the body outlive the call, and
        // `len` is the body's length.
        unsafe {
            WinHttpSendRequest(handle.0, (!headers.0.is_empty()).then_some(headers.0.as_slice()), optional, len, len, 0)
        }
        .map_err(|e| failure("sending the request", &e))?;
        drop(headers);
        // SAFETY: valid request handle.
        unsafe { WinHttpReceiveResponse(handle.0, std::ptr::null_mut()) }
            .map_err(|e| failure("receiving the answer", &e))?;
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut index = 0u32;
        // SAFETY: the status code is written as a number into `status` (`size` bytes).
        unsafe {
            WinHttpQueryHeaders(
                handle.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&raw mut status).cast()),
                &raw mut size,
                &raw mut index,
            )
        }
        .map_err(|e| failure("reading the status", &e))?;
        let body = read_body(&handle)?;
        Ok(HttpResponse { status: u16::try_from(status).unwrap_or(0), body })
    }
}

/// The answer, at most [`MAX_BODY`] bytes. Errors name the step, never the address (the caller
/// adds the path of the request).
fn read_body(request: &Handle) -> Result<Vec<u8>, FetchError> {
    let mut body = Vec::new();
    loop {
        let mut available = 0u32;
        // SAFETY: valid request handle and out pointer.
        unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available) }
            .map_err(|e| failure("reading the answer", &e))?;
        if available == 0 {
            return Ok(body);
        }
        let start = body.len();
        let len = usize::try_from(available).unwrap_or(usize::MAX);
        if start.saturating_add(len) > MAX_BODY {
            return Err(FetchError::Other(format!("the answer is larger than {} MiB", MAX_BODY >> 20)));
        }
        body.resize(start + len, 0);
        let mut read = 0u32;
        // SAFETY: `body[start..]` has room for `available` bytes.
        unsafe { WinHttpReadData(request.0, body[start..].as_mut_ptr().cast(), available, &raw mut read) }
            .map_err(|e| failure("reading the answer", &e))?;
        body.truncate(start + usize::try_from(read).unwrap_or(0));
        if read == 0 {
            return Ok(body);
        }
    }
}

/// Secrets from the Windows Credential Manager (generic credentials as `cmdkey` and Castellan
/// store them: `credman:` by their name, `vault:` references and standard entries by the name
/// the shared rule gives their Vault field, see [`lookup`]) and from environment variables
/// (`env:`). Vault itself is never asked.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemSecrets;

impl Secrets for SystemSecrets {
    fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
        match lookup(reference) {
            Lookup::Entry(name) => read_credential(&name),
            Lookup::Env(name) => match std::env::var(&name) {
                Ok(value) if !value.is_empty() => Ok(value),
                _ => Err(SecretError::Missing(format!("the environment variable {name} is not set"))),
            },
            Lookup::Invalid(e) => Err(SecretError::Unreadable(e.to_string())),
        }
    }
}

fn read_credential(name: &str) -> Result<String, SecretError> {
    let target = wide(name);
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: NUL-terminated target name; on success `credential` points to memory owned by the
    // system, freed with `CredFree` below.
    if let Err(e) = unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &raw mut credential) } {
        let message = format!("no generic credential '{name}' in the Credential Manager ({})", e.message());
        return Err(if e.code() == ERROR_NOT_FOUND.to_hresult() {
            SecretError::Missing(message)
        } else {
            SecretError::Unreadable(message)
        });
    }
    // SAFETY: `CredReadW` succeeded, so `credential` is valid until `CredFree`; the blob has
    // `CredentialBlobSize` bytes (or is null when empty) in memory allocated for this call, which
    // is wiped before it is freed.
    let text = unsafe {
        let c = &*credential;
        let blob = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
            &mut [][..]
        } else {
            std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize)
        };
        let text = credential_value(blob);
        for b in blob.iter_mut() {
            std::ptr::write_volatile(b, 0);
        }
        CredFree(credential.cast_const().cast());
        text
    };
    // The rule shared with the settings' page: an empty value counts as missing.
    text.map_err(|why| match why {
        Unusable::Empty => SecretError::Missing(format!("the credential '{name}' is empty")),
        Unusable::NotText => SecretError::Unreadable(format!("the credential '{name}' is not text")),
    })
}

/// The language of Windows' user interface: German if its primary language is German.
pub(crate) fn display_lang() -> Lang {
    // SAFETY: no arguments; returns a language identifier.
    let id = unsafe { GetUserDefaultUILanguage() };
    // PRIMARYLANGID: the low ten bits; 0x07 is LANG_GERMAN.
    if id & 0x3ff == 0x07 { Lang::De } else { Lang::En }
}

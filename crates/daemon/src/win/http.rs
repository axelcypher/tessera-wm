//! HTTPS downloads with WinHTTP (the community rules, see [`crate::community`], and the updater,
//! see [`crate::updater`]).
//!
//! WinHTTP is part of Windows: no TLS library is linked into Tessera, certificates are checked
//! against the Windows certificate store (including certificates an organisation deploys for
//! its TLS inspection), and the system's proxy configuration is used
//! (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`: the configured proxy, WPAD and PAC scripts). Only
//! `https://` addresses are requested; WinHTTP follows redirects but never from HTTPS to HTTP,
//! and not at all for a request with [`HttpRequest::no_redirects`] or a token (the updater: the
//! `Authorization` header must not reach the next host; a token is only sent to
//! [`crate::community::TOKEN_HOST`], see [`request_headers`]).
//! Every step has a timeout, the whole request a deadline ([`REQUEST_DEADLINE`], or the one a
//! download names: a server that sends slowly cannot hold the updater thread), and bodies larger than the request's limit are
//! not read. Errors name WinHTTP's message for the code (`FormatMessage` with `winhttp.dll`).

use std::time::{Duration, Instant};

use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_HEADER_NOT_FOUND, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_ETAG,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LAST_MODIFIED, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_HMODULE, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS, FormatMessageW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::{HRESULT, PCWSTR, PWSTR, w};

use crate::community::{Http, HttpRequest, HttpResponse, request_headers};

/// Timeouts of name resolution, connecting, sending and each receive (milliseconds).
const TIMEOUT_MS: i32 = 30_000;
/// Deadline of a whole request: checked between the steps and while the body is read, so a
/// request ends after at most this plus one step's timeout (two minutes; `tesserac rules update`
/// and the settings application wait 150 s).
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(90);

/// First and last code of WinHTTP's errors (`ERROR_WINHTTP_*`).
const WINHTTP_ERRORS: std::ops::RangeInclusive<u32> = 12_000..=12_200;

/// A WinHTTP error with its message: the system does not know WinHTTP's messages, they are in
/// `winhttp.dll` (e.g. "The operation timed out (0x80072EE2)").
fn error_text(e: &windows::core::Error) -> String {
    // HRESULT_FROM_WIN32: facility 7 with the Win32 code in the low word (the cast keeps the bits).
    #[allow(clippy::cast_sign_loss)]
    let code = e.code().0 as u32;
    let win32 = code & 0xFFFF;
    if code & 0xFFFF_0000 == 0x8007_0000 && WINHTTP_ERRORS.contains(&win32) {
        let mut buffer = [0u16; 512];
        // SAFETY: winhttp.dll is loaded (this module uses it); the module handle is only read.
        let module = unsafe { GetModuleHandleW(w!("winhttp.dll")) };
        if let Ok(module) = module {
            // SAFETY: the buffer is valid for its length; no inserts are used.
            let n = unsafe {
                FormatMessageW(
                    FORMAT_MESSAGE_FROM_HMODULE | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
                    Some(module.0.cast_const()),
                    win32,
                    0,
                    PWSTR(buffer.as_mut_ptr()),
                    buffer.len() as u32,
                    None,
                )
            };
            let text = String::from_utf16_lossy(&buffer[..(n as usize).min(buffer.len())]);
            let text = text.trim();
            if !text.is_empty() {
                return format!("{text} ({code:#010X})");
            }
        }
    }
    e.to_string()
}

/// Fails once the request's deadline has passed.
fn check_deadline(deadline: Instant, limit: Duration) -> Result<(), String> {
    if Instant::now() > deadline {
        return Err(format!("the download took longer than {} s", limit.as_secs()));
    }
    Ok(())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void, what: &str) -> Result<Self, String> {
        if raw.is_null() {
            return Err(format!("{what}: {}", error_text(&windows::core::Error::from_thread())));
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

// SAFETY: WinHTTP handles may be used from any thread; a session is only used by the thread
// that owns the client.
unsafe impl Send for Handle {}

/// The WinHTTP client. The session is opened on first use and dropped after a failure.
#[derive(Default)]
pub struct WinHttp {
    session: Option<Handle>,
}

impl std::fmt::Debug for WinHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinHttp").field("open", &self.session.is_some()).finish()
    }
}

impl WinHttp {
    fn session(&mut self) -> Result<&Handle, String> {
        if self.session.is_none() {
            let agent = wide(&format!("tessera/{}", env!("CARGO_PKG_VERSION")));
            // SAFETY: NUL-terminated user agent; the proxy comes from the system settings.
            let raw = unsafe {
                WinHttpOpen(
                    PCWSTR(agent.as_ptr()),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                )
            };
            let session = Handle::new(raw, "WinHttpOpen")?;
            // SAFETY: valid session handle.
            unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) }
                .map_err(|e| format!("WinHttpSetTimeouts: {}", error_text(&e)))?;
            self.session = Some(session);
        }
        self.session.as_ref().ok_or_else(|| "no HTTP session".to_owned())
    }

    fn request(
        &mut self,
        req: &HttpRequest,
        limit: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        let deadline = Instant::now() + limit;
        let url = tessera_config::community::parse_https_url(&req.url)?;
        let session = self.session()?;
        let host = wide(&url.host);
        let path = wide(&url.path);
        // SAFETY: valid session handle and NUL-terminated host name.
        let connection =
            Handle::new(unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), url.port, 0) }, "WinHttpConnect")?;
        // SAFETY: valid connection handle, NUL-terminated verb and path, default version,
        // referrer and accept types.
        let request = Handle::new(
            unsafe {
                WinHttpOpenRequest(
                    connection.0,
                    w!("GET"),
                    PCWSTR(path.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_SECURE,
                )
            },
            "WinHttpOpenRequest",
        )?;
        let headers = request_headers(req, &url.host)?;
        if req.no_redirects || req.token.is_some() {
            let option = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
            // SAFETY: valid request handle; the option's value is a DWORD passed with its length.
            unsafe { WinHttpSetOption(Some(request.0.cast_const()), WINHTTP_OPTION_DISABLE_FEATURE, Some(&option)) }
                .map_err(|e| format!("WinHttpSetOption: {}", error_text(&e)))?;
        }
        let headers: Vec<u16> = headers.encode_utf16().collect();
        let headers = (!headers.is_empty()).then_some(headers.as_slice());
        // SAFETY: valid request handle; the headers are passed with their length; no body.
        unsafe { WinHttpSendRequest(request.0, headers, None, 0, 0, 0) }
            .map_err(|e| format!("request failed: {}", error_text(&e)))?;
        check_deadline(deadline, limit)?;
        // SAFETY: valid request handle.
        unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
            .map_err(|e| format!("no answer: {}", error_text(&e)))?;
        check_deadline(deadline, limit)?;
        let status = query_number(&request, WINHTTP_QUERY_STATUS_CODE)?.ok_or("no status code")?;
        let status = u16::try_from(status).map_err(|_| format!("invalid status code {status}"))?;
        let mut response = HttpResponse {
            status,
            etag: query_text(&request, WINHTTP_QUERY_ETAG)?,
            last_modified: query_text(&request, WINHTTP_QUERY_LAST_MODIFIED)?,
            location: if (300..400).contains(&status) { query_text(&request, WINHTTP_QUERY_LOCATION)? } else { None },
            body: Vec::new(),
        };
        if status == 200 {
            let length = query_number(&request, WINHTTP_QUERY_CONTENT_LENGTH)?;
            if let Some(length) = length
                && usize::try_from(length).map_or(true, |l| l > req.max_size)
            {
                return Err(format!("the file is larger than {} MiB", req.max_size >> 20));
            }
            response.body = read_body(&request, req.max_size, deadline, limit, length.map(u64::from), progress)?;
        }
        Ok(response)
    }
}

impl Http for WinHttp {
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.download(request, REQUEST_DEADLINE, &mut |_, _| {})
    }

    fn download(
        &mut self,
        request: &HttpRequest,
        deadline: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        let result = self.request(request, deadline, progress);
        if result.is_err() {
            // A broken connection is not reused.
            self.session = None;
        }
        result
    }
}

/// A numeric header (`None` if it is missing).
fn query_number(request: &Handle, info: u32) -> Result<Option<u32>, String> {
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let mut index = 0u32;
    // SAFETY: the number is written into `value` (`size` bytes).
    let result = unsafe {
        WinHttpQueryHeaders(
            request.0,
            info | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut value).cast()),
            &raw mut size,
            &raw mut index,
        )
    };
    match result {
        Ok(()) => Ok(Some(value)),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_WINHTTP_HEADER_NOT_FOUND) => Ok(None),
        Err(e) => Err(format!("cannot read the answer's headers: {}", error_text(&e))),
    }
}

/// A text header (`None` if it is missing).
fn query_text(request: &Handle, info: u32) -> Result<Option<String>, String> {
    let mut size = 0u32;
    let mut index = 0u32;
    // SAFETY: asks for the size only (no buffer).
    let probe = unsafe { WinHttpQueryHeaders(request.0, info, PCWSTR::null(), None, &raw mut size, &raw mut index) };
    match probe {
        Ok(()) => return Ok(Some(String::new())),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_WINHTTP_HEADER_NOT_FOUND) => return Ok(None),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_INSUFFICIENT_BUFFER.0) => {}
        Err(e) => return Err(format!("cannot read the answer's headers: {}", error_text(&e))),
    }
    let mut buffer = vec![0u16; (size as usize).div_ceil(2) + 1];
    let mut size = u32::try_from(buffer.len() * 2).map_err(|_| "header too long".to_owned())?;
    let mut index = 0u32;
    // SAFETY: `buffer` has room for `size` bytes.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            info,
            PCWSTR::null(),
            Some(buffer.as_mut_ptr().cast()),
            &raw mut size,
            &raw mut index,
        )
    }
    .map_err(|e| format!("cannot read the answer's headers: {}", error_text(&e)))?;
    buffer.truncate(size as usize / 2);
    Ok(Some(String::from_utf16_lossy(&buffer)))
}

/// Reads the body, failing as soon as it exceeds `max` bytes or the deadline has passed.
/// `progress` is told the bytes read so far and the size (`Content-Length`).
fn read_body(
    request: &Handle,
    max: usize,
    deadline: Instant,
    limit: Duration,
    length: Option<u64>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        progress(body.len() as u64, length);
        check_deadline(deadline, limit)?;
        let mut available = 0u32;
        // SAFETY: valid request handle and out pointer.
        unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available) }
            .map_err(|e| format!("reading the answer failed: {}", error_text(&e)))?;
        if available == 0 {
            return Ok(body);
        }
        let start = body.len();
        let len = usize::try_from(available).unwrap_or(usize::MAX);
        if start.saturating_add(len) > max {
            return Err(format!("the file is larger than {} MiB", max >> 20));
        }
        body.resize(start + len, 0);
        let mut read = 0u32;
        // SAFETY: `body[start..]` has room for `available` bytes.
        unsafe { WinHttpReadData(request.0, body[start..].as_mut_ptr().cast(), available, &raw mut read) }
            .map_err(|e| format!("reading the answer failed: {}", error_text(&e)))?;
        body.truncate(start + usize::try_from(read).unwrap_or(0));
        if read == 0 {
            return Ok(body);
        }
    }
}

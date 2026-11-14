//! A small HTTPS client: percent encoding of query values and, on Windows, GET requests over
//! WinHTTP ([`Session`]). The bar's weather widget uses it as well as the lyrics.
//!
//! WinHTTP uses the system's proxy configuration (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`) and
//! certificate store. Every request has timeouts ([`TIMEOUT_MS`]), so a dead network delays
//! nothing but the request itself, and answers are limited to [`MAX_BODY`] bytes.

/// Timeouts of name resolution, connecting, sending and receiving (milliseconds).
pub const TIMEOUT_MS: i32 = 15_000;
/// Largest answer accepted (Open-Meteo's answers are about one kilobyte, a lyrics search of
/// LRCLIB some hundred kilobytes).
pub const MAX_BODY: usize = 1024 * 1024;

/// Percent-encodes a query value (everything but unreserved characters).
#[must_use]
pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(windows)]
pub use self::win::Session;

#[cfg(windows)]
mod win {
    use windows::Win32::Networking::WinHttp::{
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts,
    };
    use windows::core::{PCWSTR, w};

    use super::{MAX_BODY, TIMEOUT_MS};

    /// NUL-terminated UTF-16 copy of a string.
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// A WinHTTP handle, closed when dropped.
    struct Handle(*mut core::ffi::c_void);

    impl Handle {
        fn new(raw: *mut core::ffi::c_void, what: &str) -> Result<Self, String> {
            if raw.is_null() {
                return Err(format!("{what}: {}", windows::core::Error::from_thread()));
            }
            Ok(Self(raw))
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle returned by WinHTTP, closed exactly once (children before
            // parents: they are dropped in reverse order of creation).
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    /// A WinHTTP session, reused for every request of its owner.
    #[derive(Debug)]
    pub struct Session(Handle);

    impl std::fmt::Debug for Handle {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Handle")
        }
    }

    impl Session {
        /// A session that sends `agent` as its user agent.
        ///
        /// # Errors
        ///
        /// WinHTTP cannot be initialised.
        pub fn open_as(agent: &str) -> Result<Self, String> {
            let agent = wide(agent);
            // SAFETY: NUL-terminated user agent; no explicit proxy.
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
                .map_err(|e| format!("WinHttpSetTimeouts: {e}"))?;
            Ok(Self(session))
        }

        /// GETs `https://{host}{path}` and returns the status code and the body of any answer.
        ///
        /// # Errors
        ///
        /// A transport error (no network, timeout, TLS) or an answer over [`MAX_BODY`].
        pub fn request(&self, host: &str, path: &str) -> Result<(u32, String), String> {
            let host = wide(host);
            let path = wide(path);
            // SAFETY: valid session handle and NUL-terminated host name.
            let connection = Handle::new(
                unsafe { WinHttpConnect(self.0.0, PCWSTR(host.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0) },
                "WinHttpConnect",
            )?;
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
            // SAFETY: valid request handle; no headers and no body.
            unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }
                .map_err(|e| format!("request failed: {e}"))?;
            // SAFETY: valid request handle.
            unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
                .map_err(|e| format!("no answer: {e}"))?;
            let mut status = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let mut index = 0u32;
            // SAFETY: the status code is written as a number into `status` (`size` bytes).
            unsafe {
                WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some((&raw mut status).cast()),
                    &raw mut size,
                    &raw mut index,
                )
            }
            .map_err(|e| format!("no status code: {e}"))?;
            let body = read_body(&request)?;
            Ok((status, String::from_utf8_lossy(&body).into_owned()))
        }
    }

    fn read_body(request: &Handle) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            // SAFETY: valid request handle and out pointer.
            unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available) }
                .map_err(|e| format!("reading the answer failed: {e}"))?;
            if available == 0 {
                return Ok(body);
            }
            let start = body.len();
            let len = usize::try_from(available).unwrap_or(0);
            if start + len > MAX_BODY {
                return Err("the answer is too large".to_owned());
            }
            body.resize(start + len, 0);
            let mut read = 0u32;
            // SAFETY: `body[start..]` has room for `available` bytes.
            unsafe { WinHttpReadData(request.0, body[start..].as_mut_ptr().cast(), available, &raw mut read) }
                .map_err(|e| format!("reading the answer failed: {e}"))?;
            body.truncate(start + usize::try_from(read).unwrap_or(0));
            if read == 0 {
                return Ok(body);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_percent_encoded() {
        assert_eq!(url_encode("Zürich"), "Z%C3%BCrich");
        assert_eq!(url_encode("AC/DC & Co."), "AC%2FDC%20%26%20Co.");
        assert_eq!(url_encode("a-b_c.d~e"), "a-b_c.d~e");
    }
}

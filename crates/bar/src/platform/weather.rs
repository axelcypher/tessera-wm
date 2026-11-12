//! The weather source: HTTPS requests to Open-Meteo with WinHTTP on the weather poller thread.
//!
//! WinHTTP uses the system's proxy configuration (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`) and
//! certificate store. Every request has timeouts, so a dead network delays nothing but the
//! next weather reading; when and how often requests are made is decided by the platform
//! independent [`FetchPolicy`].

use std::time::{Duration, Instant};

use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

use super::poller::{Probe, Reading};
use super::util::wide;
use crate::sources::SourceUpdate;
use crate::weather::{self, FetchPolicy, Place, WeatherInfo, WeatherPlace, WeatherQuery};

/// Timeouts of name resolution, connecting, sending and receiving (milliseconds).
const TIMEOUT_MS: i32 = 15_000;
/// Largest answer accepted (Open-Meteo's answers are about one kilobyte, a lyrics search of LRCLIB
/// some hundred kilobytes).
const MAX_BODY: usize = 1024 * 1024;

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
        // SAFETY: a handle returned by WinHTTP, closed exactly once (children before parents:
        // they are dropped in reverse order of creation).
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// A WinHTTP session (one per poller, reused for every request).
pub(crate) struct Session(Handle);

impl Session {
    fn open() -> Result<Self, String> {
        Self::open_as(&format!("tessera-bar/{}", env!("CARGO_PKG_VERSION")))
    }

    /// A session that sends `agent` as its user agent.
    pub(crate) fn open_as(agent: &str) -> Result<Self, String> {
        let agent = wide(agent);
        // SAFETY: NUL-terminated user agent; no explicit proxy.
        let raw = unsafe {
            WinHttpOpen(PCWSTR(agent.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)
        };
        let session = Handle::new(raw, "WinHttpOpen")?;
        // SAFETY: valid session handle.
        unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) }
            .map_err(|e| format!("WinHttpSetTimeouts: {e}"))?;
        Ok(Self(session))
    }

    /// GETs `https://{host}{path}` and returns the body of a 200 answer.
    fn get(&self, host: &str, path: &str) -> Result<String, String> {
        let (status, text) = self.request(host, path)?;
        match status {
            200 => Ok(text),
            // Open-Meteo explains a rejected request in the body (see `parse_forecast`).
            400 => Err(weather::parse_forecast(&text, false).err().unwrap_or_else(|| "bad request".to_owned())),
            429 => Err("too many requests (Open-Meteo's daily limit)".to_owned()),
            s => Err(format!("HTTP status {s}")),
        }
    }

    /// GETs `https://{host}{path}` and returns the status code and the body of any answer.
    pub(crate) fn request(&self, host: &str, path: &str) -> Result<(u32, String), String> {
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
        unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }.map_err(|e| format!("request failed: {e}"))?;
        // SAFETY: valid request handle.
        unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }.map_err(|e| format!("no answer: {e}"))?;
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
        let body = Self::read_body(&request)?;
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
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

/// Fetches the weather of one query.
pub(crate) struct WeatherProbe {
    query: WeatherQuery,
    session: Option<Session>,
    /// The place of a query by name, once looked up.
    place: Option<Place>,
    policy: FetchPolicy,
    /// The last forecast (re-posted when a refresh comes too soon for a new request).
    last: Option<WeatherInfo>,
    /// The last error, logged once until the next success.
    error: Option<String>,
}

impl WeatherProbe {
    pub(crate) fn new(query: WeatherQuery) -> Self {
        Self { query, session: None, place: None, policy: FetchPolicy::default(), last: None, error: None }
    }

    fn fetch(&mut self) -> Result<WeatherInfo, String> {
        if self.session.is_none() {
            self.session = Some(Session::open()?);
        }
        let Some(session) = &self.session else { return Err("no HTTP session".to_owned()) };
        let (latitude, longitude, name) = match (&self.query.place, &self.place) {
            (WeatherPlace::Name(_), Some(place)) => (place.latitude, place.longitude, Some(place.name.clone())),
            (WeatherPlace::Name(name), None) => {
                let answer = session.get(weather::GEOCODING_HOST, &weather::geocoding_path(name))?;
                let place = weather::parse_geocoding(&answer, name)?;
                tracing::info!(place = %place.name, "weather location found");
                let found = (place.latitude, place.longitude, Some(place.name.clone()));
                self.place = Some(place);
                found
            }
            (coordinates, _) => match weather::coordinates(coordinates) {
                Some((lat, lon)) => (lat, lon, None),
                None => return Err("no coordinates".to_owned()),
            },
        };
        let path = weather::forecast_path(latitude, longitude, self.query.imperial);
        let answer = session.get(weather::FORECAST_HOST, &path)?;
        let mut info = weather::parse_forecast(&answer, self.query.imperial)?;
        info.place = name;
        Ok(info)
    }

    fn update(&self, info: Option<WeatherInfo>) -> Option<SourceUpdate> {
        Some(SourceUpdate::Weather { query: self.query.clone(), info })
    }
}

impl Probe for WeatherProbe {
    fn read(&mut self, interval: Duration) -> Reading {
        let interval = interval.max(weather::MIN_INTERVAL);
        let now = Instant::now();
        if let Some(next) = self.policy.deferred(now, interval) {
            // A refresh soon after the last forecast (or during the backoff): show that one
            // again; the next reading stays where it was planned.
            return Reading::new(self.update(self.last.clone()), next);
        }
        match self.fetch() {
            Ok(info) => {
                if self.error.take().is_some() {
                    tracing::info!("the weather is available again");
                }
                self.policy.succeeded(Instant::now());
                self.last = Some(info.clone());
                Reading::new(self.update(Some(info)), interval)
            }
            Err(e) => {
                if self.error.as_deref() != Some(e.as_str()) {
                    tracing::warn!("cannot get the weather: {e}");
                    self.error = Some(e);
                }
                // A broken connection is not reused.
                self.session = None;
                let retry = self.policy.failed(Instant::now(), interval);
                if retry.stale {
                    self.last = None;
                    return Reading::new(self.update(None), retry.after);
                }
                Reading::new(None, retry.after)
            }
        }
    }
}

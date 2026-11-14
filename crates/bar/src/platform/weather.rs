//! The weather source: HTTPS requests to Open-Meteo with WinHTTP on the weather poller thread.
//!
//! The HTTPS client is the one of `tessera-lyrics` ([`Session`]): WinHTTP with the system's
//! proxy configuration and certificate store and timeouts on every request, so a dead network
//! delays nothing but the next weather reading; when and how often requests are made is decided
//! by the platform independent [`FetchPolicy`].

use std::time::{Duration, Instant};

use tessera_lyrics::https::Session;

use super::poller::{Probe, Reading};
use crate::sources::SourceUpdate;
use crate::weather::{self, FetchPolicy, Place, WeatherInfo, WeatherPlace, WeatherQuery};

/// A session for the weather poller (reused for every request).
fn open_session() -> Result<Session, String> {
    Session::open_as(&format!("tessera-bar/{}", env!("CARGO_PKG_VERSION")))
}

/// GETs `https://{host}{path}` and returns the body of a 200 answer.
fn get(session: &Session, host: &str, path: &str) -> Result<String, String> {
    let (status, text) = session.request(host, path)?;
    match status {
        200 => Ok(text),
        // Open-Meteo explains a rejected request in the body (see `parse_forecast`).
        400 => Err(weather::parse_forecast(&text, false).err().unwrap_or_else(|| "bad request".to_owned())),
        429 => Err("too many requests (Open-Meteo's daily limit)".to_owned()),
        s => Err(format!("HTTP status {s}")),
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
            self.session = Some(open_session()?);
        }
        let Some(session) = &self.session else { return Err("no HTTP session".to_owned()) };
        let (latitude, longitude, name) = match (&self.query.place, &self.place) {
            (WeatherPlace::Name(_), Some(place)) => (place.latitude, place.longitude, Some(place.name.clone())),
            (WeatherPlace::Name(name), None) => {
                let answer = get(session, weather::GEOCODING_HOST, &weather::geocoding_path(name))?;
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
        let answer = get(session, weather::FORECAST_HOST, &path)?;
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

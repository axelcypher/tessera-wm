//! The weather widget's source, without the network: which place and units are asked for, the
//! [Open-Meteo](https://open-meteo.com) request URLs, the parsing of the answers and the texts
//! and icons of the WMO weather codes.
//!
//! Open-Meteo needs no API key. The widget is opt-in: nothing is requested unless a `weather`
//! widget is placed, and then at most every [`MIN_INTERVAL`]. A place given by name is looked up
//! once with Open-Meteo's geocoding service.

use std::time::{Duration, Instant};

use serde_json::Value;

/// Shortest interval between two forecasts.
pub const MIN_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Default interval between two forecasts.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// A refresh (resume, display on, a `refresh` click) fetches again only if the last forecast is
/// at least this old.
pub const MIN_REFETCH: Duration = Duration::from_secs(5 * 60);
/// First retry after a failed request; doubled after each further failure, up to the interval.
pub const FIRST_RETRY: Duration = Duration::from_secs(2 * 60);
/// The last forecast is dropped (the widget hides) when no request succeeded for this long.
pub const STALE_AFTER: Duration = Duration::from_secs(2 * 60 * 60);

/// When the weather source asks Open-Meteo again: at most every [`MIN_INTERVAL`] while things
/// work, sooner (but with exponential backoff) after a failure. However often the source is
/// refreshed (display on, unlock, resume, a `refresh` click), it asks no sooner than
/// [`MIN_REFETCH`] after the last forecast, and after a failure no sooner than the backoff or
/// [`MIN_REFETCH`] after that attempt, whichever comes first (V2-N4).
#[derive(Debug, Clone, Copy, Default)]
pub struct FetchPolicy {
    last_ok: Option<Instant>,
    /// The last failed attempt and the backoff after it (cleared by a success).
    last_failure: Option<(Instant, Duration)>,
    failures: u32,
}

/// What the source does after a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// Delay of the next attempt.
    pub after: Duration,
    /// The last forecast is too old to be shown.
    pub stale: bool,
}

impl FetchPolicy {
    /// `None` if a request may be made now, else how long to wait: the last forecast is still
    /// fresh (younger than [`MIN_REFETCH`]), or the last attempt failed and neither its backoff
    /// nor [`MIN_REFETCH`] has passed since.
    #[must_use]
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        let next = match self.last_failure {
            Some((at, backoff)) => at + backoff.min(MIN_REFETCH),
            None => self.last_ok? + MIN_REFETCH,
        };
        let wait = next.saturating_duration_since(now);
        (!wait.is_zero()).then_some(wait)
    }

    /// `None` if a request may be made now (see [`Self::wait`]), else when to read again: after a
    /// failure when a refresh may request (see [`Self::wait`]: during a backoff longer than
    /// [`MIN_REFETCH`] that is earlier than the next retry, P4v4-N3), otherwise when the regular
    /// `interval` after the last forecast has passed. A refresh shortly after a forecast must not
    /// turn into a request [`MIN_REFETCH`] later that the interval did not ask for (V3-N2).
    #[must_use]
    pub fn deferred(&self, now: Instant, interval: Duration) -> Option<Duration> {
        let wait = self.wait(now)?;
        match (self.last_failure, self.last_ok) {
            (None, Some(ok)) => Some((ok + interval).saturating_duration_since(now).max(wait)),
            _ => Some(wait),
        }
    }

    /// Records a successful request.
    pub fn succeeded(&mut self, now: Instant) {
        self.last_ok = Some(now);
        self.last_failure = None;
        self.failures = 0;
    }

    /// Records a failed request.
    pub fn failed(&mut self, now: Instant, interval: Duration) -> Retry {
        self.failures = self.failures.saturating_add(1);
        let factor = 1u32 << (self.failures - 1).min(8);
        let after = FIRST_RETRY.saturating_mul(factor).min(interval.max(MIN_INTERVAL));
        self.last_failure = Some((now, after));
        let stale = self.last_ok.is_none_or(|ok| now.saturating_duration_since(ok) >= STALE_AFTER);
        Retry { after, stale }
    }
}

/// Host of the forecast API.
pub const FORECAST_HOST: &str = "api.open-meteo.com";
/// Host of the geocoding API.
pub const GEOCODING_HOST: &str = "geocoding-api.open-meteo.com";

/// Where the weather is for (coordinates in 1/10000 degrees, so that queries can be compared and
/// sorted).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WeatherPlace {
    /// Latitude and longitude.
    Coordinates {
        /// Latitude × 10⁴.
        latitude: i32,
        /// Longitude × 10⁴.
        longitude: i32,
    },
    /// A place name, looked up with the geocoding service.
    Name(String),
}

/// A weather request: the place and the units.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WeatherQuery {
    /// The place.
    pub place: WeatherPlace,
    /// Fahrenheit and mph instead of Celsius and km/h.
    pub imperial: bool,
}

/// Converts degrees to the 1/10000 degree units of [`WeatherPlace`].
#[must_use]
pub fn degrees_e4(degrees: f64) -> i32 {
    // Clamped to valid coordinates first; the cast cannot overflow.
    #[allow(clippy::cast_possible_truncation)]
    let v = (degrees.clamp(-180.0, 180.0) * 10_000.0).round() as i32;
    v
}

fn e4_to_degrees(v: i32) -> f64 {
    f64::from(v) / 10_000.0
}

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

/// Path and query of the forecast request (to be sent to [`FORECAST_HOST`] over HTTPS).
#[must_use]
pub fn forecast_path(latitude: f64, longitude: f64, imperial: bool) -> String {
    let mut path = format!(
        "/v1/forecast?latitude={latitude:.4}&longitude={longitude:.4}\
         &current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m,is_day\
         &daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1"
    );
    if imperial {
        path.push_str("&temperature_unit=fahrenheit&wind_speed_unit=mph");
    }
    path
}

/// Path and query of the geocoding request (to be sent to [`GEOCODING_HOST`] over HTTPS).
#[must_use]
pub fn geocoding_path(name: &str) -> String {
    format!("/v1/search?name={}&count=1&language=en&format=json", url_encode(name.trim()))
}

/// The current weather.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherInfo {
    /// Temperature.
    pub temperature: f32,
    /// Lowest temperature of the day.
    pub temp_min: Option<f32>,
    /// Highest temperature of the day.
    pub temp_max: Option<f32>,
    /// WMO weather code.
    pub code: u8,
    /// Relative humidity in percent.
    pub humidity: Option<f32>,
    /// Wind speed.
    pub wind: Option<f32>,
    /// Daylight at the place.
    pub is_day: bool,
    /// Units: Fahrenheit and mph instead of Celsius and km/h.
    pub imperial: bool,
    /// Name of the place (from the geocoding service), if known.
    pub place: Option<String>,
}

impl WeatherInfo {
    /// The temperature unit (`°C` or `°F`).
    #[must_use]
    pub const fn temperature_unit(&self) -> &'static str {
        if self.imperial { "°F" } else { "°C" }
    }

    /// The wind speed unit (`km/h` or `mph`).
    #[must_use]
    pub const fn wind_unit(&self) -> &'static str {
        if self.imperial { "mph" } else { "km/h" }
    }
}

fn number(v: Option<&Value>) -> Option<f32> {
    // Display values; precision loss is irrelevant.
    #[allow(clippy::cast_possible_truncation)]
    v.and_then(Value::as_f64).filter(|f| f.is_finite()).map(|f| f as f32)
}

/// Parses a forecast answer.
///
/// # Errors
///
/// A description of what is missing or malformed (including Open-Meteo's own error message).
pub fn parse_forecast(json: &str, imperial: bool) -> Result<WeatherInfo, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("invalid answer: {e}"))?;
    if root.get("error").and_then(Value::as_bool) == Some(true) {
        let reason = root.get("reason").and_then(Value::as_str).unwrap_or("unknown error");
        return Err(format!("Open-Meteo: {reason}"));
    }
    let current = root.get("current").ok_or("the answer has no current weather")?;
    let temperature = number(current.get("temperature_2m")).ok_or("the answer has no temperature")?;
    let code = current.get("weather_code").and_then(Value::as_u64).and_then(|c| u8::try_from(c).ok()).unwrap_or(0);
    let daily = |key: &str| number(root.get("daily").and_then(|d| d.get(key)).and_then(|v| v.get(0)));
    Ok(WeatherInfo {
        temperature,
        temp_min: daily("temperature_2m_min"),
        temp_max: daily("temperature_2m_max"),
        code,
        humidity: number(current.get("relative_humidity_2m")),
        wind: number(current.get("wind_speed_10m")),
        is_day: current.get("is_day").and_then(Value::as_u64).is_none_or(|d| d != 0),
        imperial,
        place: None,
    })
}

/// A place found by the geocoding service.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Latitude in degrees.
    pub latitude: f64,
    /// Longitude in degrees.
    pub longitude: f64,
    /// Display name, e.g. `Berlin, Germany`.
    pub name: String,
}

/// Parses a geocoding answer.
///
/// # Errors
///
/// When nothing was found or the answer is malformed.
pub fn parse_geocoding(json: &str, query: &str) -> Result<Place, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("invalid answer: {e}"))?;
    let first = root
        .get("results")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .ok_or_else(|| format!("no place named '{query}' was found"))?;
    let latitude = first.get("latitude").and_then(Value::as_f64).ok_or("the place has no latitude")?;
    let longitude = first.get("longitude").and_then(Value::as_f64).ok_or("the place has no longitude")?;
    let name = first.get("name").and_then(Value::as_str).unwrap_or(query);
    let name = match first.get("country").and_then(Value::as_str) {
        Some(country) => format!("{name}, {country}"),
        None => name.to_owned(),
    };
    Ok(Place { latitude, longitude, name })
}

/// The coordinates of a place given by coordinates.
#[must_use]
pub fn coordinates(place: &WeatherPlace) -> Option<(f64, f64)> {
    match place {
        WeatherPlace::Coordinates { latitude, longitude } => {
            Some((e4_to_degrees(*latitude), e4_to_degrees(*longitude)))
        }
        WeatherPlace::Name(_) => None,
    }
}

/// English description of a WMO weather code.
#[must_use]
pub const fn condition(code: u8) -> &'static str {
    match code {
        0 => "clear",
        1 => "mainly clear",
        2 => "partly cloudy",
        3 => "overcast",
        45 | 48 => "fog",
        51 | 53 | 55 => "drizzle",
        56 | 57 => "freezing drizzle",
        61 | 63 | 65 => "rain",
        66 | 67 => "freezing rain",
        71 | 73 | 75 | 77 => "snow",
        80..=82 => "rain showers",
        85 | 86 => "snow showers",
        95 => "thunderstorm",
        96 | 99 => "thunderstorm with hail",
        _ => "unknown",
    }
}

/// A symbol for a WMO weather code (Unicode weather symbols, shown with the system's emoji or
/// symbol font).
#[must_use]
pub const fn icon(code: u8, is_day: bool) -> &'static str {
    match code {
        0 | 1 if is_day => "\u{2600}",
        0 | 1 => "\u{263E}",
        2 => "\u{26C5}",
        3 => "\u{2601}",
        45 | 48 => "\u{1F32B}",
        51..=67 | 80..=82 => "\u{1F327}",
        71..=77 | 85 | 86 => "\u{2744}",
        95..=99 => "\u{26C8}",
        _ => "\u{2601}",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORECAST: &str = r#"{"latitude":52.52,"longitude":13.419998,"generationtime_ms":0.05,
        "current_units":{"temperature_2m":"°C"},
        "current":{"time":"2026-10-14T21:00","interval":900,"temperature_2m":12.3,"relative_humidity_2m":81,
                   "weather_code":61,"wind_speed_10m":9.4,"is_day":0},
        "daily":{"time":["2026-10-14"],"temperature_2m_max":[15.1],"temperature_2m_min":[8.2]}}"#;

    #[test]
    fn requests_are_rate_limited_and_retried_with_backoff() {
        let t0 = Instant::now();
        let mut p = FetchPolicy::default();
        assert_eq!(p.wait(t0), None, "the first request goes out at once");
        let interval = Duration::from_secs(30 * 60);
        // Failures: 2, 4, 8, 16 minutes, then the interval.
        let delays: Vec<u64> = (0..6).map(|_| p.failed(t0, interval).after.as_secs() / 60).collect();
        assert_eq!(delays, [2, 4, 8, 16, 30, 30]);
        assert!(p.failed(t0, interval).stale, "nothing to show yet");
        p.succeeded(t0);
        assert_eq!(p.wait(t0 + Duration::from_secs(60)), Some(Duration::from_secs(4 * 60)), "refresh too soon");
        assert_eq!(p.wait(t0 + MIN_REFETCH), None);
        let retry = p.failed(t0 + Duration::from_secs(3600), interval);
        assert_eq!(retry, Retry { after: FIRST_RETRY, stale: false }, "backoff starts again; keep the forecast");
        assert!(p.failed(t0 + STALE_AFTER, interval).stale, "too old to be shown");
    }

    /// V2-N4: refreshes after a failure wait for the backoff (at most [`MIN_REFETCH`]); the
    /// scheduled retry goes out on time.
    #[test]
    fn refreshes_after_a_failure_are_rate_limited() {
        let t0 = Instant::now();
        let interval = Duration::from_secs(30 * 60);
        let mut p = FetchPolicy::default();
        let retry = p.failed(t0, interval);
        assert_eq!(retry.after, FIRST_RETRY);
        assert_eq!(p.wait(t0 + Duration::from_secs(30)), Some(FIRST_RETRY - Duration::from_secs(30)));
        assert_eq!(p.wait(t0 + retry.after), None, "the retry itself");
        // Later failures back off further; a refresh waits at most MIN_REFETCH after an attempt.
        let t1 = t0 + retry.after;
        for _ in 0..4 {
            p.failed(t1, interval);
        }
        assert!(p.wait(t1 + Duration::from_secs(60)).is_some());
        assert_eq!(p.wait(t1 + MIN_REFETCH), None);
        // A success ends the backoff.
        p.succeeded(t1 + MIN_REFETCH);
        assert_eq!(p.wait(t1 + 2 * MIN_REFETCH), None);
        assert!(p.wait(t1 + MIN_REFETCH + Duration::from_secs(1)).is_some());
    }

    /// V3-N2: a refresh a minute after a forecast shows that forecast again and reads next at
    /// the regular interval, not five minutes later; after a failure the backoff decides.
    #[test]
    fn a_refresh_shortly_after_a_forecast_keeps_the_interval() {
        let t0 = Instant::now();
        let interval = Duration::from_secs(30 * 60);
        let mut p = FetchPolicy::default();
        assert_eq!(p.deferred(t0, interval), None, "the first request");
        p.succeeded(t0);
        let minute = Duration::from_secs(60);
        assert_eq!(p.deferred(t0 + minute, interval), Some(interval - minute));
        assert_eq!(p.deferred(t0 + MIN_REFETCH, interval), None, "a refresh after five minutes asks");
        let t1 = t0 + interval;
        p.failed(t1, interval);
        assert_eq!(p.deferred(t1 + minute, interval), Some(FIRST_RETRY - minute));
    }

    #[test]
    fn forecasts_are_parsed() {
        let w = parse_forecast(FORECAST, false).unwrap();
        assert_eq!(w.temperature, 12.3);
        assert_eq!((w.temp_min, w.temp_max), (Some(8.2), Some(15.1)));
        assert_eq!((w.code, w.is_day), (61, false));
        assert_eq!((w.humidity, w.wind), (Some(81.0), Some(9.4)));
        assert_eq!((w.temperature_unit(), w.wind_unit()), ("°C", "km/h"));
        assert_eq!(condition(w.code), "rain");
        let err = parse_forecast(r#"{"error":true,"reason":"Latitude must be in range of -90 to 90°."}"#, false);
        assert!(err.unwrap_err().contains("Latitude must be"));
        assert!(parse_forecast("{}", false).unwrap_err().contains("no current weather"));
        assert!(parse_forecast("<html>", false).is_err());
        let minimal = parse_forecast(r#"{"current":{"temperature_2m":-3}}"#, true).unwrap();
        assert_eq!((minimal.temp_min, minimal.is_day, minimal.temperature_unit()), (None, true, "°F"));
    }

    #[test]
    fn places_are_looked_up() {
        let json = r#"{"results":[{"id":2950159,"name":"Berlin","latitude":52.52437,"longitude":13.41053,"country":"Germany"}]}"#;
        let p = parse_geocoding(json, "berlin").unwrap();
        assert_eq!(p, Place { latitude: 52.52437, longitude: 13.41053, name: "Berlin, Germany".into() });
        assert!(parse_geocoding(r#"{"generationtime_ms":0.3}"#, "Atlantis").unwrap_err().contains("Atlantis"));
    }

    #[test]
    fn urls() {
        assert_eq!(
            geocoding_path(" Los Angeles, CA "),
            "/v1/search?name=Los%20Angeles%2C%20CA&count=1&language=en&format=json"
        );
        assert_eq!(url_encode("Zürich"), "Z%C3%BCrich");
        let p = forecast_path(52.52, 13.41, true);
        assert!(p.starts_with("/v1/forecast?latitude=52.5200&longitude=13.4100&current="), "{p}");
        assert!(p.ends_with("&temperature_unit=fahrenheit&wind_speed_unit=mph"), "{p}");
        assert!(!forecast_path(0.0, 0.0, false).contains("fahrenheit"));
        let place = WeatherPlace::Coordinates { latitude: degrees_e4(52.52), longitude: degrees_e4(-13.41) };
        assert_eq!(coordinates(&place), Some((52.52, -13.41)));
        assert_eq!(degrees_e4(1000.0), 1_800_000, "clamped");
    }

    #[test]
    fn codes() {
        assert_eq!(icon(0, true), "\u{2600}");
        assert_eq!(icon(0, false), "\u{263E}");
        assert_eq!(icon(95, true), "\u{26C8}");
        assert_eq!(icon(250, true), "\u{2601}");
        assert_eq!(condition(96), "thunderstorm with hail");
        assert_eq!(condition(200), "unknown");
    }
}

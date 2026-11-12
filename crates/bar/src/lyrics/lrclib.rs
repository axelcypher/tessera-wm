//! Lyrics from LRCLIB (<https://lrclib.net>, free, no API key): the requests and the reading of
//! the answers. The transport is a [`Http`] implementation (WinHTTP in the Windows layer, a fake
//! in the tests), so nothing here touches the network.
//!
//! A lookup first asks for the exact track (`/api/get` with title, artist, album and length in
//! whole seconds; LRCLIB matches the length within two seconds). Without a match, or when the
//! match has no synchronized lyrics, it searches by title and artist (`/api/search`, with the
//! title cleaned of "(Official Video)" and the like) and takes the first result with
//! synchronized lyrics whose length fits. Only synchronized lyrics count; plain lyrics have no
//! times to follow.

use serde_json::Value;

use super::Track;
use crate::weather::url_encode;

/// The host asked.
pub const HOST: &str = "lrclib.net";
/// How far the length of a search result may differ from the track's, in seconds.
pub const DURATION_TOLERANCE_S: f64 = 3.0;

/// An answer of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// The body.
    pub body: String,
}

/// GET requests to [`HOST`] over HTTPS.
pub trait Http {
    /// GETs `https://lrclib.net{path}` (`path` starts with `/` and carries the query).
    ///
    /// # Errors
    ///
    /// A transport error (no network, timeout, TLS); HTTP error codes are answers.
    fn get(&self, path: &str) -> Result<HttpResponse, String>;
}

/// What LRCLIB knows about a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Synchronized lyrics (LRC text).
    Synced(String),
    /// The track is marked as instrumental.
    Instrumental,
    /// No synchronized lyrics.
    NotFound,
}

/// Removes decorations that video titles add to song titles: a trailing part in brackets that
/// mentions "official", "video", "lyrics", "audio", "visualizer", "HD", "4K", "remaster" or
/// "live" is dropped, and so is a trailing `| …` part.
#[must_use]
pub fn clean_title(title: &str) -> String {
    const NOISE: [&str; 10] =
        ["official", "video", "lyric", "audio", "visuali", "hd", "4k", "remaster", "live", "clip"];
    let mut t = title.split(" | ").next().unwrap_or(title).trim().to_owned();
    while let Some(last) = t.chars().last() {
        let open = match last {
            ')' => '(',
            ']' => '[',
            _ => break,
        };
        let Some(start) = t.rfind(open) else { break };
        let inner = t[start..].to_lowercase();
        // Whole words that start like a noise word ("(Alive)" is no live recording).
        let noisy = inner.split(|c: char| !c.is_alphanumeric()).any(|w| NOISE.iter().any(|n| w.starts_with(n)));
        if start == 0 || !noisy {
            break;
        }
        t = t[..start].trim_end().to_owned();
    }
    t
}

/// The artist without the " - Topic" that YouTube adds to music channels.
#[must_use]
pub fn clean_artist(artist: &str) -> String {
    artist.trim().trim_end_matches(" - Topic").trim().to_owned()
}

/// The title and artist to search for: cleaned, and taken from a title like "Artist - Song"
/// when the player reports no artist.
#[must_use]
pub fn search_terms(track: &Track) -> (String, String) {
    let title = clean_title(&track.title);
    let artist = clean_artist(&track.artist);
    if artist.is_empty()
        && let Some((a, t)) = title.split_once(" - ")
    {
        return (t.trim().to_owned(), a.trim().to_owned());
    }
    (title, artist)
}

/// The path of the exact lookup (`None` without title, artist or length: LRCLIB needs them).
#[must_use]
pub fn get_path(track: &Track) -> Option<String> {
    let seconds = track.duration_ms? / 1000;
    if track.title.trim().is_empty() || track.artist.trim().is_empty() || seconds == 0 {
        return None;
    }
    Some(format!(
        "/api/get?track_name={}&artist_name={}&album_name={}&duration={seconds}",
        url_encode(track.title.trim()),
        url_encode(track.artist.trim()),
        url_encode(track.album.trim()),
    ))
}

/// The path of the search (`None` without a title).
#[must_use]
pub fn search_path(track: &Track) -> Option<String> {
    let (title, artist) = search_terms(track);
    if title.is_empty() {
        return None;
    }
    let mut path = format!("/api/search?track_name={}", url_encode(&title));
    if !artist.is_empty() {
        path.push_str(&format!("&artist_name={}", url_encode(&artist)));
    }
    Some(path)
}

/// The synchronized lyrics or the instrumental flag of one LRCLIB record.
fn record(v: &Value) -> Option<Outcome> {
    if v.get("instrumental").and_then(Value::as_bool) == Some(true) {
        return Some(Outcome::Instrumental);
    }
    let synced = v.get("syncedLyrics").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
    Some(Outcome::Synced(synced.to_owned()))
}

/// Reads the answer of `/api/get`.
///
/// # Errors
///
/// When the body is not a JSON object.
pub fn parse_get(body: &str) -> Result<Outcome, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("unreadable answer: {e}"))?;
    if !v.is_object() {
        return Err("unexpected answer".to_owned());
    }
    Ok(record(&v).unwrap_or(Outcome::NotFound))
}

/// Reads the answer of `/api/search`: the first result with synchronized lyrics (or an
/// instrumental one) whose length is within [`DURATION_TOLERANCE_S`] of the track's (any length
/// when the track's is unknown).
///
/// # Errors
///
/// When the body is not a JSON array.
pub fn parse_search(body: &str, duration_ms: Option<u64>) -> Result<Outcome, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("unreadable answer: {e}"))?;
    let results = v.as_array().ok_or_else(|| "unexpected answer".to_owned())?;
    let fits = |r: &Value| match (duration_ms, r.get("duration").and_then(Value::as_f64)) {
        (Some(ms), Some(d)) => (d - ms as f64 / 1000.0).abs() <= DURATION_TOLERANCE_S,
        _ => true,
    };
    Ok(results.iter().filter(|r| fits(r)).find_map(record).unwrap_or(Outcome::NotFound))
}

/// Looks a track up: the exact lookup, then the search.
///
/// # Errors
///
/// Transport errors, server errors (5xx, 429) and unreadable answers; "not found" is an
/// [`Outcome`].
pub fn fetch(http: &dyn Http, track: &Track) -> Result<Outcome, String> {
    if let Some(path) = get_path(track) {
        let r = http.get(&path)?;
        match r.status {
            200 => {
                let outcome = parse_get(&r.body)?;
                if outcome != Outcome::NotFound {
                    return Ok(outcome);
                }
            }
            404 => {}
            s => return Err(status_error(s)),
        }
    }
    let Some(path) = search_path(track) else { return Ok(Outcome::NotFound) };
    let r = http.get(&path)?;
    match r.status {
        200 => parse_search(&r.body, track.duration_ms),
        404 => Ok(Outcome::NotFound),
        s => Err(status_error(s)),
    }
}

fn status_error(status: u16) -> String {
    match status {
        429 => "too many requests to LRCLIB".to_owned(),
        s => format!("LRCLIB answered with HTTP status {s}"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;

    /// Answers requests from a script and records the paths asked for.
    #[derive(Default)]
    struct FakeHttp {
        answers: RefCell<VecDeque<Result<HttpResponse, String>>>,
        asked: RefCell<Vec<String>>,
    }

    impl FakeHttp {
        fn new(answers: impl IntoIterator<Item = Result<(u16, &'static str), &'static str>>) -> Self {
            let answers = answers
                .into_iter()
                .map(|a| a.map(|(status, body)| HttpResponse { status, body: body.to_owned() }).map_err(str::to_owned))
                .collect();
            Self { answers: RefCell::new(answers), asked: RefCell::default() }
        }
    }

    impl Http for FakeHttp {
        fn get(&self, path: &str) -> Result<HttpResponse, String> {
            self.asked.borrow_mut().push(path.to_owned());
            self.answers.borrow_mut().pop_front().unwrap_or_else(|| Err("unexpected request".to_owned()))
        }
    }

    fn track() -> Track {
        Track {
            title: "Song & Dance".into(),
            artist: "The Band".into(),
            album: "Best Of".into(),
            duration_ms: Some(215_400),
        }
    }

    #[test]
    fn exact_lookup_with_encoded_terms() {
        let http = FakeHttp::new([Ok((200, r#"{"id":1,"syncedLyrics":"[00:01.00]Hi","plainLyrics":"Hi"}"#))]);
        assert_eq!(fetch(&http, &track()), Ok(Outcome::Synced("[00:01.00]Hi".into())));
        assert_eq!(
            http.asked.borrow().as_slice(),
            ["/api/get?track_name=Song%20%26%20Dance&artist_name=The%20Band&album_name=Best%20Of&duration=215"]
        );
    }

    #[test]
    fn not_found_falls_back_to_a_search_that_checks_the_length() {
        let results = r#"[
            {"duration": 180.0, "syncedLyrics": "[00:01.00]wrong length"},
            {"duration": 214.0, "syncedLyrics": null, "plainLyrics": "plain only"},
            {"duration": 216.5, "syncedLyrics": "[00:01.00]right"}
        ]"#;
        let http = FakeHttp::new([Ok((404, r#"{"code":404}"#)), Ok((200, results))]);
        assert_eq!(fetch(&http, &track()), Ok(Outcome::Synced("[00:01.00]right".into())));
        assert_eq!(http.asked.borrow()[1], "/api/search?track_name=Song%20%26%20Dance&artist_name=The%20Band");
        // Plain lyrics only, everywhere: not found.
        let http = FakeHttp::new([
            Ok((200, r#"{"syncedLyrics":null,"plainLyrics":"x"}"#)),
            Ok((200, r#"[{"duration":215,"plainLyrics":"x"}]"#)),
        ]);
        assert_eq!(fetch(&http, &track()), Ok(Outcome::NotFound));
        let http = FakeHttp::new([Ok((404, "")), Ok((200, "[]"))]);
        assert_eq!(fetch(&http, &track()), Ok(Outcome::NotFound));
    }

    #[test]
    fn instrumental_tracks() {
        let http = FakeHttp::new([Ok((200, r#"{"instrumental":true,"syncedLyrics":null}"#))]);
        assert_eq!(fetch(&http, &track()), Ok(Outcome::Instrumental));
    }

    #[test]
    fn errors_are_not_answers() {
        let http = FakeHttp::new([Err("no network")]);
        assert_eq!(fetch(&http, &track()), Err("no network".into()));
        let http = FakeHttp::new([Ok((429, ""))]);
        assert_eq!(fetch(&http, &track()), Err("too many requests to LRCLIB".into()));
        let http = FakeHttp::new([Ok((404, "")), Ok((503, ""))]);
        assert!(fetch(&http, &track()).unwrap_err().contains("503"));
        let http = FakeHttp::new([Ok((200, "<html>"))]);
        assert!(fetch(&http, &track()).unwrap_err().contains("unreadable"));
    }

    #[test]
    fn without_length_only_the_search_is_asked() {
        let t = Track { duration_ms: None, ..track() };
        assert_eq!(get_path(&t), None);
        let http = FakeHttp::new([Ok((200, r#"[{"duration":100,"syncedLyrics":"[00:01.00]any"}]"#))]);
        assert_eq!(fetch(&http, &t), Ok(Outcome::Synced("[00:01.00]any".into())));
        assert_eq!(http.asked.borrow().len(), 1);
        let empty = Track { title: " ".into(), ..t };
        assert_eq!(fetch(&FakeHttp::default(), &empty), Ok(Outcome::NotFound), "nothing to ask");
    }

    #[test]
    fn video_titles_are_cleaned_for_the_search() {
        assert_eq!(clean_title("Song (Official Music Video)"), "Song");
        assert_eq!(clean_title("Song [Lyrics] (HD)"), "Song");
        assert_eq!(clean_title("Song (feat. Someone)"), "Song (feat. Someone)", "not noise");
        assert_eq!(clean_title("Still (Alive)"), "Still (Alive)", "whole words only");
        assert_eq!(clean_title("Song | Live at Wembley"), "Song");
        assert_eq!(clean_title("(Live)"), "(Live)", "never empty");
        assert_eq!(clean_artist("The Band - Topic"), "The Band");
        let t = Track { title: "The Band - Song (Official Video)".into(), artist: String::new(), ..track() };
        assert_eq!(search_terms(&t), ("Song".to_owned(), "The Band".to_owned()));
    }
}

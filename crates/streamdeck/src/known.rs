//! The tiles set up on keys, as far as the plugin has seen them, kept in the plugin's global
//! settings (stored by the Stream Deck application with its profiles).
//!
//! The Stream Deck application tells the plugin about a key only while it is visible, so the
//! plugin remembers every tile it has seen on a key, with the day it saw it last. Its app list
//! for Castellan names the entries of all of them, also of keys on pages that are not open. A
//! tile that no key showed for [`FORGET_AFTER_DAYS`] days (its key was removed or set up
//! differently) is forgotten. Only what the entries depend on is kept: the kind, the address,
//! the name and the credential fields (references and a user name, never a value).

use chrono::{Duration, NaiveDate};
use serde_json::{Map, Value, json};
use tessera_config::widget::WallpaperWidget;

use crate::protocol::Settings;
use crate::setup;

/// After this many days without a key showing it, a tile is forgotten.
pub const FORGET_AFTER_DAYS: i64 = 30;
/// The most tiles kept (the ones seen last).
pub const MAX_KNOWN: usize = 100;

/// The fields of the settings the entries of a tile depend on.
const FIELDS: [&str; 8] = ["kind", "url", "name", "token", "username", "password", "api_key", "api_secret"];

#[derive(Debug, Clone, PartialEq)]
struct Known {
    /// The fields of [`FIELDS`] that are set, trimmed.
    tile: Map<String, Value>,
    /// The day a key showed it last.
    seen: NaiveDate,
}

/// The tiles seen on keys.
#[derive(Debug, Clone, Default)]
pub struct KnownTiles {
    entries: Vec<Known>,
    /// Whether the stored list has been read (before that nothing is stored or published).
    loaded: bool,
}

impl KnownTiles {
    /// No tiles, the stored list not read yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the stored list has been read.
    #[must_use]
    pub const fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Takes the stored list (the plugin's global settings) and adds the tiles seen before it
    /// arrived. Returns whether the list now differs from what is stored.
    pub fn load(&mut self, stored: &Value, today: NaiveDate) -> bool {
        let seen_before = std::mem::take(&mut self.entries);
        if let Some(list) = stored.get("tiles").and_then(Value::as_array) {
            for item in list {
                let tile = item
                    .get("tile")
                    .and_then(Value::as_object)
                    .map(|t| essence(&Settings::of(&Value::Object(t.clone()))));
                let seen = item
                    .get("seen")
                    .and_then(Value::as_str)
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
                if let (Some(Some(tile)), Some(seen)) = (tile, seen) {
                    self.add(tile, seen.min(today));
                }
            }
        }
        for known in seen_before {
            self.add(known.tile, known.seen);
        }
        self.forget_old(today);
        self.loaded = true;
        self.to_value() != *stored
    }

    /// Notes that a key shows the tile of `settings` today. Returns whether the list changed.
    pub fn note(&mut self, settings: &Settings, today: NaiveDate) -> bool {
        match essence(settings) {
            Some(tile) => self.add(tile, today),
            None => false,
        }
    }

    /// Forgets the tiles not seen for [`FORGET_AFTER_DAYS`] days. Returns whether any was.
    pub fn forget_old(&mut self, today: NaiveDate) -> bool {
        let before = self.entries.len();
        let oldest = today - Duration::days(FORGET_AFTER_DAYS);
        self.entries.retain(|k| k.seen > oldest);
        self.entries.len() != before
    }

    /// The list as it is stored.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let tiles: Vec<Value> = self
            .entries
            .iter()
            .map(|k| json!({ "tile": Value::Object(k.tile.clone()), "seen": k.seen.format("%Y-%m-%d").to_string() }))
            .collect();
        json!({ "tiles": tiles })
    }

    /// The tiles, for the app list.
    #[must_use]
    pub fn tiles(&self) -> Vec<WallpaperWidget> {
        self.entries.iter().filter_map(|k| setup::tile(&Settings::of(&Value::Object(k.tile.clone()))).ok()).collect()
    }

    /// Adds `tile` seen on `seen`, or moves the day of the same tile forward. Returns whether the
    /// list changed.
    fn add(&mut self, tile: Map<String, Value>, seen: NaiveDate) -> bool {
        if let Some(known) = self.entries.iter_mut().find(|k| k.tile == tile) {
            if known.seen >= seen {
                return false;
            }
            known.seen = seen;
        } else {
            self.entries.push(Known { tile, seen });
        }
        if self.entries.len() > MAX_KNOWN {
            // The ones seen last stay.
            self.entries.sort_by_key(|k| std::cmp::Reverse(k.seen));
            self.entries.truncate(MAX_KNOWN);
        }
        true
    }
}

/// The fields of the settings that the entries depend on, if they describe a tile.
fn essence(settings: &Settings) -> Option<Map<String, Value>> {
    setup::tile(settings).ok()?;
    let values = [
        &settings.kind,
        &settings.url,
        &settings.name,
        &settings.token,
        &settings.username,
        &settings.password,
        &settings.api_key,
        &settings.api_secret,
    ];
    Some(
        FIELDS
            .iter()
            .zip(values)
            .filter(|(_, v)| !v.trim().is_empty())
            .map(|(k, v)| ((*k).to_owned(), Value::String(v.trim().to_owned())))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn gatus() -> Settings {
        Settings::of(&json!({"kind": "gatus", "url": "https://gatus.example.internal", "column": 2, "link": "x"}))
    }

    #[test]
    fn tiles_seen_before_the_stored_list_arrives_are_kept_and_stored() {
        let mut known = KnownTiles::new();
        assert!(known.note(&gatus(), day("2026-12-02")));
        assert!(!known.is_loaded());
        let stored = json!({"tiles": [
            {"tile": {"kind": "komodo", "url": "https://komodo.example.internal"}, "seen": "2026-11-20"},
            {"tile": {"kind": "gatus", "url": "https://gatus.example.internal"}, "seen": "2026-11-01"}
        ]});
        assert!(known.load(&stored, day("2026-12-02")), "the day of Gatus moved forward");
        assert!(known.is_loaded());
        assert_eq!(
            known.to_value(),
            json!({"tiles": [
                {"tile": {"kind": "komodo", "url": "https://komodo.example.internal"}, "seen": "2026-11-20"},
                {"tile": {"kind": "gatus", "url": "https://gatus.example.internal"}, "seen": "2026-12-02"}
            ]}),
            "only what the entries depend on: no column, no link"
        );
        let mut again = KnownTiles::new();
        assert!(!again.load(&known.to_value(), day("2026-12-02")), "the same list is not stored again");
    }

    #[test]
    fn a_tile_seen_again_on_the_same_day_changes_nothing() {
        let mut known = KnownTiles::new();
        known.load(&Value::Null, day("2026-12-02"));
        assert!(known.note(&gatus(), day("2026-12-02")));
        assert!(!known.note(&gatus(), day("2026-12-02")));
        assert!(known.note(&gatus(), day("2026-12-03")), "a new day is stored");
        assert!(!known.note(&Settings::of(&json!({"kind": "gatus"})), day("2026-12-03")), "no tile: not noted");
    }

    #[test]
    fn tiles_not_seen_for_a_month_are_forgotten() {
        let mut known = KnownTiles::new();
        let stored = json!({"tiles": [
            {"tile": {"kind": "gatus", "url": "https://gatus.example.internal"}, "seen": "2026-11-02"},
            {"tile": {"kind": "komodo", "url": "https://komodo.example.internal"}, "seen": "2026-11-03"},
            {"tile": {"kind": "komodo"}, "seen": "2026-11-30"},
            {"tile": {"kind": "argocd", "url": "https://argocd.example.internal"}, "seen": "not a day"},
            "noise"
        ]});
        assert!(known.load(&stored, day("2026-12-02")));
        let kinds: Vec<_> = known.tiles().iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            [tessera_config::widget::WidgetKind::Komodo],
            "30 days back is forgotten, broken entries too"
        );
        assert!(known.forget_old(day("2026-12-03")));
        assert!(known.tiles().is_empty());
    }

    #[test]
    fn the_list_keeps_the_tiles_seen_last() {
        let mut known = KnownTiles::new();
        known.load(&Value::Null, day("2026-12-02"));
        for i in 0..=MAX_KNOWN {
            let settings = Settings::of(&json!({"kind": "gatus", "url": format!("https://g{i}.example.internal")}));
            known.note(&settings, day("2026-12-02") - Duration::days(i64::try_from(i % 20).unwrap()));
        }
        assert_eq!(known.tiles().len(), MAX_KNOWN);
    }
}

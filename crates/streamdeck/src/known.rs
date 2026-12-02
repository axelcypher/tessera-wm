//! The tiles confirmed on this computer, kept in the plugin's global settings (stored by the
//! Stream Deck application for the plugin, not in its profiles).
//!
//! The settings of a key can come from a profile someone else made: its address and its
//! credential references were not chosen here. So the plugin fetches a tile, and sends
//! credentials to its address, only once its tile is confirmed on this computer: on the key's
//! settings page, by entering the address there or with the button that names the address
//! ([`crate::plugin`]). The app list for Castellan names the entries of the confirmed tiles only.
//!
//! The Stream Deck application tells the plugin about a key only while it is visible, so the
//! plugin keeps every confirmed tile with the day a key showed it last; its app list also names
//! the entries of keys on pages that are not open. A tile that no key showed for
//! [`FORGET_AFTER_DAYS`] days (its key was removed or set up differently) is forgotten and must be
//! confirmed again. Only what the requests and the entries depend on is kept: the kind, the
//! address, the credential fields the kind reads (references and a user name, never a value) and,
//! for Kubernetes, the name.

use chrono::{Duration, NaiveDate};
use serde_json::{Map, Value, json};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::protocol::Settings;
use crate::setup;

/// After this many days without a key showing it, a tile is forgotten.
pub const FORGET_AFTER_DAYS: i64 = 30;
/// The most tiles kept (the ones seen last).
pub const MAX_KNOWN: usize = 100;

#[derive(Debug, Clone, PartialEq)]
struct Known {
    /// The tile's identity, see [`identity`].
    tile: Map<String, Value>,
    /// The day a key showed it last.
    seen: NaiveDate,
}

/// What [`KnownTiles::confirm`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmed {
    /// The settings make no tile: nothing to confirm.
    NotATile,
    /// The tile was not confirmed before.
    New,
    /// The tile was confirmed already; its day moved forward.
    Again,
    /// The tile was confirmed already today.
    Unchanged,
}

/// The tiles confirmed on this computer.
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

    /// Takes the stored list (the plugin's global settings) and adds the tiles confirmed before
    /// it arrived. Returns whether the list now differs from what is stored.
    pub fn load(&mut self, stored: &Value, today: NaiveDate) -> bool {
        let before = std::mem::take(&mut self.entries);
        if let Some(list) = stored.get("tiles").and_then(Value::as_array) {
            for item in list {
                let tile = item
                    .get("tile")
                    .and_then(Value::as_object)
                    .map(|t| identity(&Settings::of(&Value::Object(t.clone()))));
                let seen = item
                    .get("seen")
                    .and_then(Value::as_str)
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
                if let (Some(Some(tile)), Some(seen)) = (tile, seen) {
                    self.add(tile, seen.min(today));
                }
            }
        }
        for known in before {
            self.add(known.tile, known.seen);
        }
        self.forget_old(today);
        self.loaded = true;
        self.to_value() != *stored
    }

    /// Confirms the tile of `settings` on this computer, seen today.
    pub fn confirm(&mut self, settings: &Settings, today: NaiveDate) -> Confirmed {
        let Some(tile) = identity(settings) else { return Confirmed::NotATile };
        let new = !self.entries.iter().any(|k| k.tile == tile);
        match (new, self.add(tile, today)) {
            (true, _) => Confirmed::New,
            (false, true) => Confirmed::Again,
            (false, false) => Confirmed::Unchanged,
        }
    }

    /// Whether the tile of `settings` is confirmed.
    #[must_use]
    pub fn confirms(&self, settings: &Settings) -> bool {
        identity(settings).is_some_and(|tile| self.entries.iter().any(|k| k.tile == tile))
    }

    /// Notes that a key shows the tile of `settings` today, if it is confirmed. Returns whether
    /// the list changed.
    pub fn note(&mut self, settings: &Settings, today: NaiveDate) -> bool {
        match identity(settings) {
            Some(tile) if self.entries.iter().any(|k| k.tile == tile) => self.add(tile, today),
            _ => false,
        }
    }

    /// Forgets the tile of `settings`. Returns whether it was confirmed.
    pub fn forget(&mut self, settings: &Settings) -> bool {
        let Some(tile) = identity(settings) else { return false };
        let before = self.entries.len();
        self.entries.retain(|k| k.tile != tile);
        self.entries.len() != before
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

    /// The confirmed tiles, for the app list.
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

/// Whether two settings describe the same tile as far as the requests and the entries go (both
/// must make a tile).
#[must_use]
pub fn same_tile(a: &Settings, b: &Settings) -> bool {
    match (identity(a), identity(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// What the requests and the entries of a tile depend on, if the settings make one: the kind,
/// the address, the credential fields the kind reads and, for Kubernetes (whose standard entry
/// carries it), the name; the fields that are set, trimmed.
fn identity(settings: &Settings) -> Option<Map<String, Value>> {
    let tile = setup::tile(settings).ok()?;
    let kind = tile.kind;
    let mut fields: Vec<(&str, &str)> = vec![("kind", settings.kind.trim()), ("url", &tile.url)];
    if kind == WidgetKind::Kubernetes {
        fields.push(("name", &tile.name));
    }
    fields.push(("token", settings.token.trim()));
    if setup::reads_basic(kind) {
        fields.extend([("username", tile.username.as_str()), ("password", settings.password.trim())]);
    }
    if setup::reads_api_keys(kind) {
        fields.extend([("api_key", settings.api_key.trim()), ("api_secret", settings.api_secret.trim())]);
    }
    Some(
        fields
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (k.to_owned(), Value::String(v.to_owned())))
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
        Settings::of(&json!({"kind": "gatus", "url": "https://gatus.example.internal", "column": 2, "link": "x",
            "name": "Status", "password": "credman:p", "api_key": "credman:k"}))
    }

    #[test]
    fn tiles_confirmed_before_the_stored_list_arrives_are_kept_and_stored() {
        let mut known = KnownTiles::new();
        assert_eq!(known.confirm(&gatus(), day("2026-12-02")), Confirmed::New);
        assert!(!known.is_loaded());
        let stored = json!({"tiles": [
            {"tile": {"kind": "komodo", "url": "https://komodo.example.internal"}, "seen": "2026-11-20"},
            {"tile": {"kind": "gatus", "url": "https://gatus.example.internal", "password": "credman:p"}, "seen": "2026-11-01"}
        ]});
        assert!(known.load(&stored, day("2026-12-02")), "the day of Gatus moved forward");
        assert!(known.is_loaded());
        assert_eq!(
            known.to_value(),
            json!({"tiles": [
                {"tile": {"kind": "komodo", "url": "https://komodo.example.internal"}, "seen": "2026-11-20"},
                {"tile": {"kind": "gatus", "url": "https://gatus.example.internal", "password": "credman:p"}, "seen": "2026-12-02"}
            ]}),
            "only what the requests depend on: no column, no link, no name (not Kubernetes), no API key (not Komodo)"
        );
        let mut again = KnownTiles::new();
        assert!(!again.load(&known.to_value(), day("2026-12-02")), "the same list is not stored again");
    }

    #[test]
    fn only_confirmed_tiles_are_noted_and_a_new_day_is_stored() {
        let mut known = KnownTiles::new();
        known.load(&Value::Null, day("2026-12-02"));
        assert!(!known.note(&gatus(), day("2026-12-02")), "not confirmed: not noted");
        assert!(!known.confirms(&gatus()));
        assert_eq!(known.confirm(&gatus(), day("2026-12-02")), Confirmed::New);
        assert_eq!(known.confirm(&gatus(), day("2026-12-02")), Confirmed::Unchanged);
        assert!(known.confirms(&gatus()));
        assert!(!known.note(&gatus(), day("2026-12-02")));
        assert!(known.note(&gatus(), day("2026-12-03")), "a new day is stored");
        assert_eq!(known.confirm(&gatus(), day("2026-12-04")), Confirmed::Again);
        let gatus_b = Settings::of(&json!({"kind": "gatus", "url": "https://gatus.example.internal/", "name": "B"}));
        assert!(!known.confirms(&gatus_b), "another address is another tile");
        assert_eq!(known.confirm(&Settings::of(&json!({"kind": "gatus"})), day("2026-12-03")), Confirmed::NotATile);
        assert!(known.forget(&gatus()));
        assert!(!known.confirms(&gatus()) && !known.forget(&gatus()));
    }

    #[test]
    fn the_name_counts_for_kubernetes_only() {
        let named = |name: &str| {
            Settings::of(&json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": name}))
        };
        assert!(!same_tile(&named("a"), &named("b")), "the standard entry carries the name");
        let gatus_named =
            |name: &str| Settings::of(&json!({"kind": "gatus", "url": "https://g.example.internal", "name": name}));
        assert!(same_tile(&gatus_named("a"), &gatus_named("b")));
        assert!(!same_tile(&gatus_named("a"), &Settings::of(&json!({"kind": "gatus"}))));
    }

    #[test]
    fn tiles_not_seen_for_a_month_are_forgotten() {
        let mut known = KnownTiles::new();
        let stored = json!({"tiles": [
            {"tile": {"kind": "gatus", "url": "https://gatus.example.internal"}, "seen": "2026-11-02"},
            {"tile": {"kind": "komodo", "url": "https://komodo.example.internal"}, "seen": "2026-11-03"},
            {"tile": {"kind": "komodo"}, "seen": "2026-11-30"},
            {"tile": {"kind": "gatus", "url": "https://g.example.internal", "token": "plain-value"}, "seen": "2026-11-30"},
            {"tile": {"kind": "argocd", "url": "https://argocd.example.internal"}, "seen": "not a day"},
            "noise"
        ]});
        assert!(known.load(&stored, day("2026-12-02")));
        let kinds: Vec<_> = known.tiles().iter().map(|t| t.kind).collect();
        assert_eq!(kinds, [WidgetKind::Komodo], "30 days back is forgotten, broken entries and values too");
        assert!(!known.to_value().to_string().contains("plain-value"));
        assert!(known.forget_old(day("2026-12-03")));
        assert!(known.tiles().is_empty());
    }

    #[test]
    fn the_list_keeps_the_tiles_seen_last() {
        let mut known = KnownTiles::new();
        known.load(&Value::Null, day("2026-12-02"));
        for i in 0..=MAX_KNOWN {
            let settings = Settings::of(&json!({"kind": "gatus", "url": format!("https://g{i}.example.internal")}));
            known.confirm(&settings, day("2026-12-02") - Duration::days(i64::try_from(i % 20).unwrap()));
        }
        assert_eq!(known.tiles().len(), MAX_KNOWN);
    }
}

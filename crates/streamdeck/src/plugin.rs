//! The plugin's state without any I/O: the visible keys and their settings, the tiles of the
//! configuration and the latest result of each fetched tile. Every input (an event of the Stream
//! Deck application, a result of the source, a new configuration, the clock) returns the
//! [`Effect`]s to carry out: messages to send, the queries the source fetches, a query to fetch at
//! once.
//!
//! * Only the tiles of visible keys are fetched; with no key visible the source fetches nothing.
//!   The latest result of every tile of the configuration is kept, so a key that comes back into
//!   view (another page, a folder) shows it at once; the source asks its system again at its
//!   usual turn ([`tessera_homelab::source`]: a query that left the plan rests). A tile that was
//!   out of view for [`REST`] or longer comes back without its old result, as the source has
//!   forgotten it too and asks at once.
//! * A key's image is sent only when it differs from the one it shows.
//! * A short press (under [`LONG_PRESS`]) opens the key's page: its own `link` setting, else the
//!   tile's (`link`, else `url` for crontab-ui, backup-ui, Gatus, Argo CD and Komodo). A long
//!   press fetches the tile again and confirms it with the check mark. A key without a page or
//!   without a tile shows the warning triangle.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::json;
use tessera_config::widget::{WallpaperWidget, WebTarget};
use tessera_homelab::source::REST;
use tessera_homelab::tile::tile_view;
use tessera_homelab::view::Tone;
use tessera_homelab::{Lang, TileQuery, TileResult};

use crate::key::{data_url, message_svg, tile_svg};
use crate::protocol::{Incoming, KeyEvent, Outgoing, Settings};
use crate::tiles::Loaded;

/// From this long a press fetches the tile again instead of opening its page.
pub const LONG_PRESS: Duration = Duration::from_millis(500);

/// The time now: monotonic for presses, wall clock for what the tiles say ("since 12 min").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// Monotonic.
    pub mono: Instant,
    /// Wall clock.
    pub wall: DateTime<Utc>,
}

impl Now {
    /// The current time.
    #[must_use]
    pub fn current() -> Self {
        Self { mono: Instant::now(), wall: Utc::now() }
    }
}

/// Something to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Send this message.
    Send(Outgoing),
    /// Fetch exactly these queries from now on (empty: nothing).
    Plan(Vec<TileQuery>),
    /// Fetch this query now.
    Refresh(Box<TileQuery>),
}

#[derive(Debug, Clone)]
struct Key {
    action: String,
    settings: Settings,
    /// When the key was pressed (until it is released).
    down: Option<Instant>,
    /// The image it shows (as sent).
    image: Option<String>,
}

/// The plugin's state.
#[derive(Debug)]
pub struct Plugin {
    lang: Lang,
    tiles: Vec<WallpaperWidget>,
    error: Option<String>,
    keys: BTreeMap<String, Key>,
    results: HashMap<TileQuery, TileResult>,
    plan: Vec<TileQuery>,
    /// Since when each tile that left the plan is out of view.
    hidden: HashMap<TileQuery, Instant>,
}

impl Plugin {
    /// A plugin with these tiles and no keys yet; `lang` is the language of its own messages.
    #[must_use]
    pub fn new(lang: Lang, loaded: Loaded) -> Self {
        Self {
            lang,
            tiles: loaded.tiles,
            error: loaded.error,
            keys: BTreeMap::new(),
            results: HashMap::new(),
            plan: Vec::new(),
            hidden: HashMap::new(),
        }
    }

    /// The queries the source should fetch now.
    #[must_use]
    pub fn plan(&self) -> &[TileQuery] {
        &self.plan
    }

    /// Handles an event of the Stream Deck application.
    pub fn handle(&mut self, event: Incoming, now: Now) -> Vec<Effect> {
        let mut out = Vec::new();
        match event {
            Incoming::WillAppear(e) | Incoming::DidReceiveSettings(e) => {
                let settings = Settings::of(&e.payload.settings);
                let key = self.keys.entry(e.context.clone()).or_insert_with(|| Key {
                    action: e.action.clone(),
                    settings: Settings::default(),
                    down: None,
                    image: None,
                });
                key.settings = settings;
                key.action = e.action;
                self.replan(now.mono, &mut out);
                self.draw(&e.context, now, &mut out);
            }
            Incoming::WillDisappear(e) => {
                self.keys.remove(&e.context);
                self.replan(now.mono, &mut out);
            }
            Incoming::KeyDown(e) => {
                if let Some(key) = self.keys.get_mut(&e.context) {
                    key.down = Some(now.mono);
                }
            }
            Incoming::KeyUp(e) => self.released(&e, now, &mut out),
            Incoming::SendToPlugin(e) => {
                if e.payload.get("request").and_then(|r| r.as_str()) == Some("tiles") {
                    let names: Vec<String> = self.tiles.iter().map(WallpaperWidget::tile_name).collect();
                    let lang = if self.lang == Lang::De { "de" } else { "en" };
                    out.push(Effect::Send(Outgoing::SendToPropertyInspector {
                        action: e.action,
                        context: e.context,
                        payload: json!({ "tiles": names, "lang": lang, "error": self.error }),
                    }));
                }
            }
            Incoming::SystemDidWakeUp => {
                // The application may have lost the images while the computer slept.
                for key in self.keys.values_mut() {
                    key.image = None;
                }
                self.draw_all(now, &mut out);
            }
            Incoming::Other => {}
        }
        out
    }

    /// Takes the latest result of `query` and redraws the keys that show it.
    pub fn post(&mut self, query: TileQuery, result: TileResult, now: Now) -> Vec<Effect> {
        let mut out = Vec::new();
        // A result of a tile that left the configuration is dropped; one of a tile out of view
        // is kept for the key's return.
        if !self.tiles.iter().filter_map(TileQuery::of).any(|q| q == query) {
            return out;
        }
        self.results.insert(query.clone(), result);
        let shown: Vec<String> = self
            .keys
            .iter()
            .filter(|(_, k)| self.query_of(k).as_ref() == Some(&query))
            .map(|(c, _)| c.clone())
            .collect();
        for context in shown {
            self.draw(&context, now, &mut out);
        }
        out
    }

    /// Takes new tiles (the configuration changed) and redraws every key.
    pub fn set_tiles(&mut self, loaded: Loaded, now: Now) -> Vec<Effect> {
        let mut out = Vec::new();
        if let Some(e) = loaded.error.as_ref().filter(|e| self.error.as_ref() != Some(*e)) {
            out.push(Effect::Send(Outgoing::Log(format!("Tessera configuration: {e}"))));
        }
        self.tiles = loaded.tiles;
        self.error = loaded.error;
        let queries: Vec<TileQuery> = self.tiles.iter().filter_map(TileQuery::of).collect();
        self.results.retain(|q, _| queries.contains(q));
        self.hidden.retain(|q, _| queries.contains(q));
        self.replan(now.mono, &mut out);
        self.draw_all(now, &mut out);
        out
    }

    /// Redraws every key whose image changed with the time (for example "since 12 min").
    pub fn tick(&mut self, now: Now) -> Vec<Effect> {
        let mut out = Vec::new();
        self.draw_all(now, &mut out);
        out
    }

    fn released(&mut self, e: &KeyEvent, now: Now, out: &mut Vec<Effect>) {
        let Some(key) = self.keys.get_mut(&e.context) else { return };
        let held = key.down.take().map_or(Duration::ZERO, |at| now.mono.saturating_duration_since(at));
        let key = key.clone();
        let tile = self.tile_of(&key).cloned();
        let context = e.context.clone();
        if held >= LONG_PRESS {
            match tile.as_ref().and_then(TileQuery::of) {
                Some(query) => {
                    out.push(Effect::Refresh(Box::new(query)));
                    out.push(Effect::Send(Outgoing::ShowOk(context)));
                }
                None => out.push(Effect::Send(Outgoing::ShowAlert(context))),
            }
            return;
        }
        let own = key.settings.link.trim();
        let link = if WebTarget::of(own).is_some() {
            Some(own.to_owned())
        } else {
            tile.as_ref().and_then(WallpaperWidget::tile_link)
        };
        match link {
            Some(url) => out.push(Effect::Send(Outgoing::OpenUrl(url))),
            None => out.push(Effect::Send(Outgoing::ShowAlert(context))),
        }
    }

    fn tile_of(&self, key: &Key) -> Option<&WallpaperWidget> {
        let name = key.settings.tile.trim();
        if name.is_empty() {
            return None;
        }
        self.tiles.iter().find(|w| w.tile_name() == name)
    }

    fn query_of(&self, key: &Key) -> Option<TileQuery> {
        self.tile_of(key).and_then(TileQuery::of)
    }

    /// The image of a key for the current state.
    fn image(&self, key: &Key, now: Now) -> String {
        let words = Words::of(self.lang);
        let svg = match self.tile_of(key) {
            Some(w) => {
                let result = TileQuery::of(w).and_then(|q| self.results.get(&q));
                tile_svg(&tile_view(w, result, now.wall), key.settings.column_index())
            }
            None if key.settings.tile.trim().is_empty() => message_svg(words.choose, words.in_settings, Tone::Muted),
            None if self.error.is_some() => message_svg(&key.settings.tile, words.broken, Tone::Critical),
            None => message_svg(&key.settings.tile, words.missing, Tone::Warn),
        };
        data_url(&svg)
    }

    fn draw(&mut self, context: &str, now: Now, out: &mut Vec<Effect>) {
        let Some(key) = self.keys.get(context) else { return };
        let image = self.image(key, now);
        if key.image.as_ref() == Some(&image) {
            return;
        }
        if let Some(key) = self.keys.get_mut(context) {
            key.image = Some(image.clone());
        }
        out.push(Effect::Send(Outgoing::SetImage { context: context.to_owned(), image }));
    }

    fn draw_all(&mut self, now: Now, out: &mut Vec<Effect>) {
        let contexts: Vec<String> = self.keys.keys().cloned().collect();
        for context in contexts {
            self.draw(&context, now, out);
        }
    }

    /// Plans the queries of the visible keys (each once) if they changed. The results of the
    /// others are kept for when their keys come back.
    /// Plans the tiles of the visible keys. A tile that leaves the plan is out of view from `now`;
    /// one that comes back after [`REST`] or longer loses its old result.
    fn replan(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let mut plan: Vec<TileQuery> = Vec::new();
        for key in self.keys.values() {
            if let Some(q) = self.query_of(key).filter(|q| !plan.contains(q)) {
                plan.push(q);
            }
        }
        for q in self.plan.iter().filter(|q| !plan.contains(q)) {
            self.hidden.insert(q.clone(), now);
        }
        for q in &plan {
            if let Some(since) = self.hidden.remove(q)
                && now.saturating_duration_since(since) >= REST
            {
                self.results.remove(q);
            }
        }
        if plan != self.plan {
            self.plan = plan.clone();
            out.push(Effect::Plan(plan));
        }
    }
}

/// The plugin's own words.
struct Words {
    choose: &'static str,
    in_settings: &'static str,
    missing: &'static str,
    broken: &'static str,
}

impl Words {
    const fn of(lang: Lang) -> Self {
        match lang {
            Lang::De => Self {
                choose: "Kachel wählen",
                in_settings: "in den Einstellungen",
                missing: "nicht in tessera.toml",
                broken: "tessera.toml fehlerhaft",
            },
            Lang::En => Self {
                choose: "Choose a tile",
                in_settings: "in the settings",
                missing: "not in tessera.toml",
                broken: "tessera.toml is broken",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use tessera_config::widget::{TileLanguage, WidgetKind};
    use tessera_homelab::data::{Endpoints, TileData};

    use super::*;
    use crate::protocol::{InspectorEvent, KeyPayload};

    fn tile(kind: WidgetKind, name: &str, url: &str) -> WallpaperWidget {
        WallpaperWidget {
            kind,
            name: name.into(),
            url: url.into(),
            language: TileLanguage::En,
            ..WallpaperWidget::default()
        }
    }

    fn loaded() -> Loaded {
        Loaded {
            tiles: vec![
                tile(WidgetKind::Gatus, "Gatus", "https://gatus.example.internal"),
                tile(WidgetKind::Glances, "vm-docker-01", "http://docker.example.internal:61208"),
            ],
            error: None,
        }
    }

    fn key(context: &str, settings: Value) -> KeyEvent {
        KeyEvent {
            action: "io.github.axelcypher.tessera.tile".into(),
            context: context.into(),
            payload: KeyPayload { settings },
        }
    }

    fn images(effects: &[Effect]) -> Vec<(String, String)> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Send(Outgoing::SetImage { context, image }) => Some((context.clone(), image.clone())),
                _ => None,
            })
            .collect()
    }

    fn decoded(image: &str) -> String {
        let body = image.strip_prefix("data:image/svg+xml;charset=utf8,").unwrap();
        let mut bytes = Vec::new();
        let mut it = body.bytes();
        while let Some(b) = it.next() {
            if b == b'%' {
                let hex = [it.next().unwrap(), it.next().unwrap()];
                bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap());
            } else {
                bytes.push(b);
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    fn gatus_query() -> TileQuery {
        TileQuery::of(&loaded().tiles[0]).unwrap()
    }

    fn up(n: u32, of: u32) -> TileResult {
        let data = TileData::Endpoints(Endpoints { up: n, total: of, down: vec!["nextcloud".into()], mean_ms: None });
        TileResult { data: Ok(data), at: Utc::now(), failing_since: None }
    }

    #[test]
    fn only_the_tiles_of_visible_keys_are_fetched() {
        let mut p = Plugin::new(Lang::En, loaded());
        let now = Now::current();
        let out = p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
        assert!(out.contains(&Effect::Plan(vec![gatus_query()])));
        assert_eq!(images(&out).len(), 1, "the key is drawn at once (loading)");
        assert!(decoded(&images(&out)[0].1).contains(">…</text>"));
        // A second key with the same tile does not change the plan.
        let out = p.handle(Incoming::WillAppear(key("b", json!({"tile": "Gatus", "column": 2}))), now);
        assert!(!out.iter().any(|e| matches!(e, Effect::Plan(_))));
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
        let out = p.handle(Incoming::WillDisappear(key("b", Value::Null)), now);
        assert_eq!(out, vec![Effect::Plan(vec![])], "nothing visible: nothing fetched");
    }

    #[test]
    fn a_result_redraws_the_keys_that_show_it_and_only_changes_are_sent() {
        let mut p = Plugin::new(Lang::En, loaded());
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
        p.handle(Incoming::WillAppear(key("b", json!({"tile": "vm-docker-01"}))), now);
        let out = p.post(gatus_query(), up(41, 42), now);
        let drawn = images(&out);
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].0, "a");
        let svg = decoded(&drawn[0].1);
        assert!(svg.contains(">41/42</text>") && svg.contains(">nextcloud</text>"), "{svg}");
        // The same result again changes nothing.
        assert!(images(&p.post(gatus_query(), up(41, 42), now)).is_empty());
        assert!(images(&p.tick(now)).is_empty());
        // A result of a tile that is not fetched is dropped.
        let other = TileQuery::of(&tile(WidgetKind::Gatus, "x", "https://other.example.internal")).unwrap();
        assert!(p.post(other, up(1, 1), now).is_empty());
    }

    /// Back from another page or a folder, a key shows the tile's last result at once; a late
    /// result of a tile out of view is kept, and a tile that left the configuration is forgotten.
    #[test]
    fn a_key_that_comes_back_shows_the_last_result() {
        let mut p = Plugin::new(Lang::En, loaded());
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
        p.post(gatus_query(), up(41, 42), now);
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
        assert!(images(&p.post(gatus_query(), up(40, 42), now)).is_empty(), "no key shows it");
        let later = Now { mono: now.mono + Duration::from_secs(1), ..now };
        let out = p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), later);
        assert!(decoded(&images(&out)[0].1).contains(">40/42</text>"), "the latest result at once");
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), later);
        p.set_tiles(Loaded { tiles: vec![loaded().tiles[1].clone()], error: None }, later);
        assert!(p.post(gatus_query(), up(42, 42), later).is_empty());
        p.set_tiles(loaded(), later);
        let out = p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), later);
        assert!(decoded(&images(&out)[0].1).contains(">…</text>"), "forgotten with its tile");
    }

    /// The first answer of a tile that arrives while its key is out of view is kept; after
    /// [`REST`] out of view the key comes back without the old result.
    #[test]
    fn a_first_answer_out_of_view_is_kept_and_an_old_one_is_forgotten() {
        let mut p = Plugin::new(Lang::En, loaded());
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
        assert!(p.post(gatus_query(), up(41, 42), now).is_empty());
        let soon = Now { mono: now.mono + REST - Duration::from_secs(1), ..now };
        let out = p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), soon);
        assert!(decoded(&images(&out)[0].1).contains(">41/42</text>"), "the first answer is kept");
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), soon);
        let late = Now { mono: soon.mono + REST, ..now };
        let out = p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), late);
        assert!(decoded(&images(&out)[0].1).contains(">…</text>"), "too old to be shown");
    }

    #[test]
    fn keys_without_a_tile_say_why() {
        let mut p = Plugin::new(Lang::De, loaded());
        let now = Now::current();
        let out = p.handle(Incoming::WillAppear(key("a", json!({}))), now);
        assert!(decoded(&images(&out)[0].1).contains("Kachel wählen"));
        let out = p.handle(Incoming::DidReceiveSettings(key("a", json!({"tile": "Argo CD"}))), now);
        assert!(decoded(&images(&out)[0].1).contains("tessera.toml</text>"));
        let out = p.set_tiles(Loaded { tiles: vec![], error: Some("line 3: expected a string".into()) }, now);
        assert!(decoded(&images(&out)[0].1).contains(">fehlerhaft</text>"));
        assert!(out.contains(&Effect::Send(Outgoing::Log("Tessera configuration: line 3: expected a string".into()))));
    }

    #[test]
    fn a_short_press_opens_the_page_and_a_long_one_fetches_again() {
        let mut p = Plugin::new(Lang::En, loaded());
        let t0 = Now::current();
        p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), t0);
        p.handle(Incoming::KeyDown(key("a", Value::Null)), t0);
        let out =
            p.handle(Incoming::KeyUp(key("a", Value::Null)), Now { mono: t0.mono + Duration::from_millis(120), ..t0 });
        assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl("https://gatus.example.internal".into()))]);
        p.handle(Incoming::KeyDown(key("a", Value::Null)), t0);
        let out = p.handle(Incoming::KeyUp(key("a", Value::Null)), Now { mono: t0.mono + LONG_PRESS, ..t0 });
        assert_eq!(out, vec![Effect::Refresh(Box::new(gatus_query())), Effect::Send(Outgoing::ShowOk("a".into()))]);
        // Glances has no page of its own: the key's own link, else the warning triangle.
        p.handle(Incoming::WillAppear(key("g", json!({"tile": "vm-docker-01"}))), t0);
        p.handle(Incoming::KeyDown(key("g", Value::Null)), t0);
        assert_eq!(
            p.handle(Incoming::KeyUp(key("g", Value::Null)), t0),
            vec![Effect::Send(Outgoing::ShowAlert("g".into()))]
        );
        p.handle(
            Incoming::DidReceiveSettings(key(
                "g",
                json!({"tile": "vm-docker-01", "link": "https://glances.example.internal"}),
            )),
            t0,
        );
        p.handle(Incoming::KeyDown(key("g", Value::Null)), t0);
        assert_eq!(
            p.handle(Incoming::KeyUp(key("g", Value::Null)), t0),
            vec![Effect::Send(Outgoing::OpenUrl("https://glances.example.internal".into()))]
        );
        // Only http(s) pages are opened.
        p.handle(Incoming::DidReceiveSettings(key("g", json!({"tile": "vm-docker-01", "link": "file:///C:/x"}))), t0);
        assert_eq!(
            p.handle(Incoming::KeyUp(key("g", Value::Null)), t0),
            vec![Effect::Send(Outgoing::ShowAlert("g".into()))]
        );
    }

    #[test]
    fn the_property_inspector_gets_the_tiles_without_addresses() {
        let mut p = Plugin::new(Lang::De, loaded());
        let out = p.handle(
            Incoming::SendToPlugin(InspectorEvent {
                action: "act".into(),
                context: "a".into(),
                payload: json!({"request": "tiles"}),
            }),
            Now::current(),
        );
        let [Effect::Send(Outgoing::SendToPropertyInspector { payload, context, .. })] = out.as_slice() else {
            panic!("{out:?}")
        };
        assert_eq!(context, "a");
        assert_eq!(payload, &json!({"tiles": ["Gatus", "vm-docker-01"], "lang": "de", "error": null}));
    }

    #[test]
    fn a_new_configuration_replans_and_redraws() {
        let mut p = Plugin::new(Lang::En, loaded());
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
        p.post(gatus_query(), up(42, 42), now);
        let mut moved = loaded();
        moved.tiles[0].url = "https://status.example.internal".into();
        let out = p.set_tiles(moved.clone(), now);
        let new_query = TileQuery::of(&moved.tiles[0]).unwrap();
        assert!(out.contains(&Effect::Plan(vec![new_query])));
        assert!(decoded(&images(&out)[0].1).contains(">…</text>"), "the old result is forgotten");
    }

    #[test]
    fn waking_up_sends_every_image_again() {
        let mut p = Plugin::new(Lang::En, loaded());
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", json!({"tile": "Gatus"}))), now);
        assert_eq!(images(&p.handle(Incoming::SystemDidWakeUp, now)).len(), 1);
    }
}

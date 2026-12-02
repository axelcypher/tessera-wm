//! The plugin's state without any I/O: the visible keys with the tiles set up on them
//! ([`crate::setup`]), the latest result of each fetched tile and the tiles seen on keys
//! ([`KnownTiles`]). Every input (an event of the Stream Deck application, a result of the
//! source, the clock) returns the [`Effect`]s to carry out: messages to send, the queries the
//! source fetches, a query to fetch at once, the tiles for the app list.
//!
//! * Only the tiles of visible keys are fetched; with no key visible the source fetches nothing.
//!   The latest result of a tile out of view is kept, so a key that comes back into view
//!   (another page, a folder) shows it at once; the source asks its system again at its usual
//!   turn ([`tessera_homelab::source`]: a query that left the plan rests). A tile that was out of
//!   view for [`REST`] or longer comes back without its old result, as the source has forgotten
//!   it too and asks at once.
//! * A key's image is sent only when it differs from the one it shows.
//! * A short press (under [`LONG_PRESS`]) opens the key's page: its own `link` setting, else the
//!   tile's `url` for crontab-ui, backup-ui, Gatus, Argo CD and Komodo. A long press fetches the
//!   tile again and confirms it with the check mark. A key without a page or without a tile shows
//!   the warning triangle.
//! * The settings page asks with `{"request": "check", "settings": {…}}` and gets what the
//!   settings mean: the problem, the name the key shows and the entries Castellan fills.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use tessera_config::credentials::tile_needed;
use tessera_config::widget::{WallpaperWidget, WebTarget};
use tessera_homelab::source::REST;
use tessera_homelab::tile::tile_view;
use tessera_homelab::view::Tone;
use tessera_homelab::{Lang, TileQuery, TileResult};

use crate::key::{data_url, message_svg, tile_svg};
use crate::known::KnownTiles;
use crate::protocol::{Incoming, InspectorEvent, KeyEvent, Outgoing, Settings};
use crate::setup::{self, Field, Problem};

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

    /// The local day (for the tiles seen on keys).
    fn day(self) -> NaiveDate {
        self.wall.with_timezone(&chrono::Local).date_naive()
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
    /// Keep the app list for Castellan in step with these tiles.
    Publish(Vec<WallpaperWidget>),
}

#[derive(Debug, Clone)]
struct Key {
    settings: Settings,
    /// The tile its settings describe.
    tile: Result<WallpaperWidget, Problem>,
    /// When the key was pressed (until it is released).
    down: Option<Instant>,
    /// The image it shows (as sent).
    image: Option<String>,
}

impl Key {
    fn query(&self) -> Option<TileQuery> {
        self.tile.as_ref().ok().and_then(TileQuery::of)
    }
}

/// The plugin's state.
#[derive(Debug)]
pub struct Plugin {
    lang: Lang,
    /// `pluginUUID` from the command line (for the global settings).
    uuid: String,
    keys: BTreeMap<String, Key>,
    results: HashMap<TileQuery, TileResult>,
    plan: Vec<TileQuery>,
    /// Since when each tile that left the plan is out of view.
    hidden: HashMap<TileQuery, Instant>,
    known: KnownTiles,
    /// The day of the last forgetting of old tiles.
    day: Option<NaiveDate>,
}

impl Plugin {
    /// A plugin with no keys yet; `lang` is the language of its own messages, `uuid` the
    /// `pluginUUID` of the command line.
    #[must_use]
    pub fn new(lang: Lang, uuid: &str) -> Self {
        Self {
            lang,
            uuid: uuid.to_owned(),
            keys: BTreeMap::new(),
            results: HashMap::new(),
            plan: Vec::new(),
            hidden: HashMap::new(),
            known: KnownTiles::new(),
            day: None,
        }
    }

    /// What to do right after the registration: ask for the global settings (the tiles seen on
    /// keys).
    #[must_use]
    pub fn start(&self) -> Vec<Effect> {
        vec![Effect::Send(Outgoing::GetGlobalSettings { uuid: self.uuid.clone() })]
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
                let tile = setup::tile(&settings);
                if tile.is_ok() && self.known.note(&settings, now.day()) {
                    self.store_known(&mut out);
                }
                let key = self.keys.entry(e.context.clone()).or_insert_with(|| Key {
                    settings: Settings::default(),
                    tile: Err(Problem::NotSetUp),
                    down: None,
                    image: None,
                });
                key.settings = settings;
                key.tile = tile;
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
            Incoming::SendToPlugin(e) => self.answer(e, &mut out),
            Incoming::DidReceiveGlobalSettings(e) => {
                let first = !self.known.is_loaded();
                if self.known.load(&e.payload.settings, now.day()) {
                    out.push(self.set_global_settings());
                }
                if first {
                    out.push(Effect::Publish(self.known.tiles()));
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
        // A result of a tile no key shows any longer, nor showed a moment ago, is dropped; one of
        // a tile out of view is kept for the key's return.
        if !self.plan.contains(&query) && !self.hidden.contains_key(&query) {
            return out;
        }
        self.results.insert(query.clone(), result);
        let shown: Vec<String> =
            self.keys.iter().filter(|(_, k)| k.query().as_ref() == Some(&query)).map(|(c, _)| c.clone()).collect();
        for context in shown {
            self.draw(&context, now, &mut out);
        }
        out
    }

    /// Redraws every key whose image changed with the time (for example "since 12 min"); once a
    /// day forgets the tiles no key showed for a month.
    pub fn tick(&mut self, now: Now) -> Vec<Effect> {
        let mut out = Vec::new();
        let today = now.day();
        if self.day != Some(today) {
            self.day = Some(today);
            if self.known.forget_old(today) {
                self.store_known(&mut out);
            }
        }
        self.replan(now.mono, &mut out);
        self.draw_all(now, &mut out);
        out
    }

    /// Stores the tiles seen on keys and publishes them, once the stored ones have been read.
    fn store_known(&self, out: &mut Vec<Effect>) {
        if self.known.is_loaded() {
            out.push(self.set_global_settings());
            out.push(Effect::Publish(self.known.tiles()));
        }
    }

    fn set_global_settings(&self) -> Effect {
        Effect::Send(Outgoing::SetGlobalSettings { uuid: self.uuid.clone(), settings: self.known.to_value() })
    }

    /// Answers the settings page: what its settings mean.
    fn answer(&self, e: InspectorEvent, out: &mut Vec<Effect>) {
        if e.payload.get("request").and_then(Value::as_str) != Some("check") {
            return;
        }
        let settings = Settings::of(e.payload.get("settings").unwrap_or(&Value::Null));
        let words = Words::of(self.lang);
        let german = self.lang == Lang::De;
        let (problem, field, name, entries) = match setup::tile(&settings) {
            Ok(tile) => {
                let entries: Vec<Value> = tile_needed(std::slice::from_ref(&tile), german)
                    .into_iter()
                    .map(|n| json!({ "target": n.target, "purpose": n.purpose }))
                    .collect();
                (None, None, tile.tile_name(), entries)
            }
            Err(p) => (Some(words.problem(p)), field_name(p), fallback_name(&settings), Vec::new()),
        };
        out.push(Effect::Send(Outgoing::SendToPropertyInspector {
            action: e.action,
            context: e.context,
            payload: json!({
                "lang": if german { "de" } else { "en" },
                "problem": problem,
                "field": field,
                "name": name,
                "entries": entries,
            }),
        }));
    }

    fn released(&mut self, e: &KeyEvent, now: Now, out: &mut Vec<Effect>) {
        let Some(key) = self.keys.get_mut(&e.context) else { return };
        let held = key.down.take().map_or(Duration::ZERO, |at| now.mono.saturating_duration_since(at));
        let context = e.context.clone();
        if held >= LONG_PRESS {
            match key.query() {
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
            key.tile.as_ref().ok().and_then(WallpaperWidget::tile_link)
        };
        match link {
            Some(url) => out.push(Effect::Send(Outgoing::OpenUrl(url))),
            None => out.push(Effect::Send(Outgoing::ShowAlert(context))),
        }
    }

    /// The image of a key for the current state.
    fn image(&self, key: &Key, now: Now) -> String {
        let words = Words::of(self.lang);
        let svg = match &key.tile {
            Ok(w) => {
                let result = TileQuery::of(w).and_then(|q| self.results.get(&q));
                tile_svg(&tile_view(w, result, now.wall), key.settings.column_index())
            }
            Err(Problem::NotSetUp) => message_svg(words.set_up, words.in_settings, Tone::Muted),
            Err(p) => message_svg(&fallback_name(&key.settings), words.problem(*p), Tone::Warn),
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

    /// Plans the tiles of the visible keys. A tile that leaves the plan is out of view from `now`;
    /// one out of view for [`REST`] or longer is forgotten with its result.
    fn replan(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let mut plan: Vec<TileQuery> = Vec::new();
        for key in self.keys.values() {
            if let Some(q) = key.query().filter(|q| !plan.contains(q)) {
                plan.push(q);
            }
        }
        for q in self.plan.iter().filter(|q| !plan.contains(q)) {
            self.hidden.insert(q.clone(), now);
        }
        for q in &plan {
            self.hidden.remove(q);
        }
        let results = &mut self.results;
        self.hidden.retain(|q, since| {
            let keep = now.saturating_duration_since(*since) < REST;
            if !keep {
                results.remove(q);
            }
            keep
        });
        self.results.retain(|q, _| plan.contains(q) || self.hidden.contains_key(q));
        if plan != self.plan {
            self.plan = plan.clone();
            out.push(Effect::Plan(plan));
        }
    }
}

/// The name a key shows when its settings make no tile: its `name`, else its kind's.
fn fallback_name(settings: &Settings) -> String {
    let name = settings.name.trim();
    if !name.is_empty() {
        return name.chars().take(40).collect();
    }
    match setup::kind_of(&settings.kind) {
        Some(kind) => kind.tile_title().map_or_else(|| kind_label(&settings.kind), str::to_owned),
        None => "?".to_owned(),
    }
}

/// `kubernetes` → `Kubernetes`.
fn kind_label(kind: &str) -> String {
    let kind = kind.trim();
    let mut chars = kind.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The settings field a problem is about, for the settings page.
const fn field_name(problem: Problem) -> Option<&'static str> {
    match problem {
        Problem::NotSetUp | Problem::Kind => Some("kind"),
        Problem::NoAddress | Problem::Address => Some("url"),
        Problem::Credential(Field::Token) => Some("token"),
        Problem::Credential(Field::Password) => Some("password"),
        Problem::Credential(Field::ApiKey) => Some("api_key"),
        Problem::Credential(Field::ApiSecret) => Some("api_secret"),
    }
}

/// The plugin's own words.
struct Words {
    set_up: &'static str,
    in_settings: &'static str,
    choose: &'static str,
    kind: &'static str,
    no_address: &'static str,
    address: &'static str,
    credential: &'static str,
}

impl Words {
    const fn of(lang: Lang) -> Self {
        match lang {
            Lang::De => Self {
                set_up: "Einrichten",
                in_settings: "in den Einstellungen",
                choose: "Art wählen",
                kind: "Art unbekannt",
                no_address: "Adresse fehlt",
                address: "Adresse ungültig",
                credential: "Zugang ungültig",
            },
            Lang::En => Self {
                set_up: "Set up",
                in_settings: "in the settings",
                choose: "choose a kind",
                kind: "unknown kind",
                no_address: "no address",
                address: "invalid address",
                credential: "invalid credential",
            },
        }
    }

    const fn problem(&self, problem: Problem) -> &'static str {
        match problem {
            Problem::NotSetUp => self.choose,
            Problem::Kind => self.kind,
            Problem::NoAddress => self.no_address,
            Problem::Address => self.address,
            Problem::Credential(_) => self.credential,
        }
    }
}

#[cfg(test)]
mod tests {
    use tessera_homelab::data::{Endpoints, TileData};

    use super::*;
    use crate::protocol::KeyPayload;

    const GATUS: &str = "https://gatus.example.internal";

    fn gatus() -> Value {
        json!({"kind": "gatus", "url": GATUS, "language": "en"})
    }

    fn glances() -> Value {
        json!({"kind": "glances", "url": "http://docker.example.internal:61208", "name": "vm-docker-01", "language": "en"})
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

    fn query(settings: &Value) -> TileQuery {
        TileQuery::of(&setup::tile(&Settings::of(settings)).unwrap()).unwrap()
    }

    fn up(n: u32, of: u32) -> TileResult {
        let data = TileData::Endpoints(Endpoints { up: n, total: of, down: vec!["nextcloud".into()], mean_ms: None });
        TileResult { data: Ok(data), at: Utc::now(), failing_since: None }
    }

    fn plugin(lang: Lang) -> Plugin {
        Plugin::new(lang, "plugin-uuid")
    }

    #[test]
    fn only_the_tiles_of_visible_keys_are_fetched() {
        let mut p = plugin(Lang::En);
        let now = Now::current();
        let out = p.handle(Incoming::WillAppear(key("a", gatus())), now);
        assert!(out.contains(&Effect::Plan(vec![query(&gatus())])));
        assert_eq!(images(&out).len(), 1, "the key is drawn at once (loading)");
        assert!(decoded(&images(&out)[0].1).contains(">…</text>"));
        // A second key with the same tile does not change the plan.
        let mut second = gatus();
        second["column"] = json!(2);
        let out = p.handle(Incoming::WillAppear(key("b", second)), now);
        assert!(!out.iter().any(|e| matches!(e, Effect::Plan(_))));
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
        let out = p.handle(Incoming::WillDisappear(key("b", Value::Null)), now);
        assert_eq!(out, vec![Effect::Plan(vec![])], "nothing visible: nothing fetched");
    }

    #[test]
    fn a_result_redraws_the_keys_that_show_it_and_only_changes_are_sent() {
        let mut p = plugin(Lang::En);
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", gatus())), now);
        p.handle(Incoming::WillAppear(key("b", glances())), now);
        let out = p.post(query(&gatus()), up(41, 42), now);
        let drawn = images(&out);
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].0, "a");
        let svg = decoded(&drawn[0].1);
        assert!(svg.contains(">41/42</text>") && svg.contains(">nextcloud</text>"), "{svg}");
        // The same result again changes nothing.
        assert!(images(&p.post(query(&gatus()), up(41, 42), now)).is_empty());
        assert!(images(&p.tick(now)).is_empty());
        // A result of a tile no key shows is dropped.
        let other = json!({"kind": "gatus", "url": "https://other.example.internal"});
        assert!(p.post(query(&other), up(1, 1), now).is_empty());
    }

    /// Back from another page or a folder, a key shows the tile's last result at once, also one
    /// that arrived while it was out of view; after [`REST`] out of view it is forgotten.
    #[test]
    fn a_key_that_comes_back_shows_the_last_result() {
        let mut p = plugin(Lang::En);
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", gatus())), now);
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), now);
        assert!(images(&p.post(query(&gatus()), up(40, 42), now)).is_empty(), "no key shows it");
        let soon = Now { mono: now.mono + REST - Duration::from_secs(1), ..now };
        let out = p.handle(Incoming::WillAppear(key("a", gatus())), soon);
        assert!(decoded(&images(&out)[0].1).contains(">40/42</text>"), "the latest result at once");
        p.handle(Incoming::WillDisappear(key("a", Value::Null)), soon);
        let late = Now { mono: soon.mono + REST, ..now };
        p.tick(late);
        assert!(p.post(query(&gatus()), up(42, 42), late).is_empty(), "forgotten: a late result is dropped");
        let out = p.handle(Incoming::WillAppear(key("a", gatus())), late);
        assert!(decoded(&images(&out)[0].1).contains(">…</text>"), "too old to be shown");
    }

    #[test]
    fn keys_that_are_not_set_up_say_why() {
        let mut p = plugin(Lang::De);
        let now = Now::current();
        let out = p.handle(Incoming::WillAppear(key("a", json!({}))), now);
        let svg = decoded(&images(&out)[0].1);
        assert!(svg.contains(">Einrichten</text>") && svg.contains(">Einstellungen</text>"), "{svg}");
        let out = p.handle(Incoming::DidReceiveSettings(key("a", json!({"kind": "argocd"}))), now);
        let svg = decoded(&images(&out)[0].1);
        assert!(svg.contains(">Argo CD</text>") && svg.contains(">Adresse fehlt</text>"), "{svg}");
        let out = p.handle(Incoming::DidReceiveSettings(key("a", json!({"kind": "glances", "url": "x"}))), now);
        let svg = decoded(&images(&out)[0].1);
        assert!(svg.contains(">Glances</text>") && svg.contains(">Adresse ungültig</text>"), "{svg}");
        let plain = json!({"kind": "gatus", "url": GATUS, "token": "abc", "name": "Status"});
        let out = p.handle(Incoming::DidReceiveSettings(key("a", plain)), now);
        let svg = decoded(&images(&out)[0].1);
        assert!(svg.contains(">Status</text>") && svg.contains(">Zugang ungültig</text>"), "{svg}");
        assert!(p.plan().is_empty(), "nothing to fetch");
    }

    #[test]
    fn a_short_press_opens_the_page_and_a_long_one_fetches_again() {
        let mut p = plugin(Lang::En);
        let t0 = Now::current();
        p.handle(Incoming::WillAppear(key("a", gatus())), t0);
        p.handle(Incoming::KeyDown(key("a", Value::Null)), t0);
        let out =
            p.handle(Incoming::KeyUp(key("a", Value::Null)), Now { mono: t0.mono + Duration::from_millis(120), ..t0 });
        assert_eq!(out, vec![Effect::Send(Outgoing::OpenUrl(GATUS.into()))]);
        p.handle(Incoming::KeyDown(key("a", Value::Null)), t0);
        let out = p.handle(Incoming::KeyUp(key("a", Value::Null)), Now { mono: t0.mono + LONG_PRESS, ..t0 });
        assert_eq!(out, vec![Effect::Refresh(Box::new(query(&gatus()))), Effect::Send(Outgoing::ShowOk("a".into()))]);
        // Glances has no page of its own: the key's own link, else the warning triangle.
        p.handle(Incoming::WillAppear(key("g", glances())), t0);
        p.handle(Incoming::KeyDown(key("g", Value::Null)), t0);
        assert_eq!(
            p.handle(Incoming::KeyUp(key("g", Value::Null)), t0),
            vec![Effect::Send(Outgoing::ShowAlert("g".into()))]
        );
        let mut linked = glances();
        linked["link"] = json!("https://glances.example.internal");
        p.handle(Incoming::DidReceiveSettings(key("g", linked)), t0);
        p.handle(Incoming::KeyDown(key("g", Value::Null)), t0);
        assert_eq!(
            p.handle(Incoming::KeyUp(key("g", Value::Null)), t0),
            vec![Effect::Send(Outgoing::OpenUrl("https://glances.example.internal".into()))]
        );
        // Only http(s) pages are opened; a key without a tile cannot fetch.
        let mut file = glances();
        file["link"] = json!("file:///C:/x");
        p.handle(Incoming::DidReceiveSettings(key("g", file)), t0);
        assert_eq!(
            p.handle(Incoming::KeyUp(key("g", Value::Null)), t0),
            vec![Effect::Send(Outgoing::ShowAlert("g".into()))]
        );
        p.handle(Incoming::WillAppear(key("e", json!({}))), t0);
        p.handle(Incoming::KeyDown(key("e", Value::Null)), t0);
        let out = p.handle(Incoming::KeyUp(key("e", Value::Null)), Now { mono: t0.mono + LONG_PRESS, ..t0 });
        assert_eq!(out, vec![Effect::Send(Outgoing::ShowAlert("e".into()))]);
    }

    fn check(p: &mut Plugin, settings: Value) -> Value {
        let out = p.handle(
            Incoming::SendToPlugin(InspectorEvent {
                action: "act".into(),
                context: "a".into(),
                payload: json!({"request": "check", "settings": settings}),
            }),
            Now::current(),
        );
        let [Effect::Send(Outgoing::SendToPropertyInspector { payload, context, .. })] = out.as_slice() else {
            panic!("{out:?}")
        };
        assert_eq!(context, "a");
        payload.clone()
    }

    #[test]
    fn the_settings_page_learns_what_its_settings_mean() {
        let mut p = plugin(Lang::De);
        assert_eq!(
            check(&mut p, json!({"kind": "gatus", "url": GATUS})),
            json!({"lang": "de", "problem": null, "field": null, "name": "Gatus",
                "entries": [{"target": "apps/server/gatus/api-tessera/TOKEN", "purpose": "Gatus: Token"}]})
        );
        let answer = check(&mut p, json!({"kind": "kubernetes"}));
        assert_eq!((answer["problem"].as_str(), answer["field"].as_str()), (Some("Adresse fehlt"), Some("url")));
        assert_eq!(answer["name"], "Kubernetes");
        let answer = check(&mut p, json!({}));
        assert_eq!((answer["problem"].as_str(), answer["field"].as_str()), (Some("Art wählen"), Some("kind")));
        let answer = check(&mut p, json!({"kind": "komodo", "url": "https://k.example.internal", "api_key": "plain"}));
        assert_eq!(answer["field"], "api_key");
        assert_eq!(
            check(&mut p, json!({"kind": "glances", "url": "http://h.example.internal:61208"}))["entries"],
            json!([])
        );
        // Anything else is not answered.
        let out = p.handle(
            Incoming::SendToPlugin(InspectorEvent {
                action: "a".into(),
                context: "a".into(),
                payload: json!({"request": "tiles"}),
            }),
            Now::current(),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn the_tiles_seen_on_keys_are_stored_and_published_once_the_stored_ones_are_read() {
        let mut p = plugin(Lang::En);
        let now = Now::current();
        assert_eq!(p.start(), vec![Effect::Send(Outgoing::GetGlobalSettings { uuid: "plugin-uuid".into() })]);
        let out = p.handle(Incoming::WillAppear(key("a", gatus())), now);
        assert!(
            !out.iter().any(|e| matches!(e, Effect::Publish(_) | Effect::Send(Outgoing::SetGlobalSettings { .. })))
        );
        let stored = json!({"tiles": [{"tile": {"kind": "komodo", "url": "https://komodo.example.internal"},
            "seen": now.day().format("%Y-%m-%d").to_string()}]});
        let out = p.handle(
            Incoming::DidReceiveGlobalSettings(crate::protocol::GlobalSettingsEvent {
                payload: KeyPayload { settings: stored },
            }),
            now,
        );
        let [Effect::Send(Outgoing::SetGlobalSettings { uuid, settings }), Effect::Publish(tiles)] = out.as_slice()
        else {
            panic!("{out:?}")
        };
        assert_eq!(uuid, "plugin-uuid");
        assert_eq!(settings["tiles"].as_array().map(Vec::len), Some(2), "the stored tile and the one seen before");
        assert_eq!(tiles.len(), 2);
        // The same tile again on the same day: nothing to store.
        let out = p.handle(Incoming::DidReceiveSettings(key("a", gatus())), now);
        assert!(!out.iter().any(|e| matches!(e, Effect::Publish(_))));
        // A new tile: stored and published.
        let out = p.handle(Incoming::DidReceiveSettings(key("a", glances())), now);
        assert!(out.iter().any(|e| matches!(e, Effect::Publish(t) if t.len() == 3)));
        // A key that is not set up is not noted.
        let out = p.handle(Incoming::WillAppear(key("b", json!({"kind": "gatus"}))), now);
        assert!(!out.iter().any(|e| matches!(e, Effect::Publish(_))));
    }

    #[test]
    fn waking_up_sends_every_image_again() {
        let mut p = plugin(Lang::En);
        let now = Now::current();
        p.handle(Incoming::WillAppear(key("a", gatus())), now);
        assert_eq!(images(&p.handle(Incoming::SystemDidWakeUp, now)).len(), 1);
    }
}

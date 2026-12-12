//! Review phase 17, attempt 4: attempts to get around the confirmation of a tile (P17v3-H1) and
//! checks of N1. Tests named p17v4_bug_* document a finding and fail on purpose. Run:
//! `cp review-tests/phase-17-attempt-4/review_p17a4.rs crates/streamdeck/tests/ && cargo test -p tessera-streamdeck --test review_p17a4`,
//! then delete the copy.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout)]

use serde_json::{Value, json};
use tessera_config::widget::WallpaperWidget;
use tessera_homelab::{Lang, TileQuery};
use tessera_streamdeck::known::KnownTiles;
use tessera_streamdeck::plugin::{Effect, Now, Plugin};
use tessera_streamdeck::protocol::{
    GlobalSettingsEvent, Incoming, InspectorEvent, KeyEvent, KeyPayload, Outgoing, Settings,
};
use tessera_streamdeck::setup;

const ACTION: &str = "io.github.axelcypher.tessera.tile";

fn key(context: &str, settings: Value) -> KeyEvent {
    KeyEvent { action: ACTION.into(), context: context.into(), payload: KeyPayload { settings } }
}

fn global(settings: Value) -> Incoming {
    Incoming::DidReceiveGlobalSettings(GlobalSettingsEvent { payload: KeyPayload { settings } })
}

fn page(context: &str, settings: Value, confirm: bool) -> Incoming {
    Incoming::SendToPlugin(InspectorEvent {
        action: ACTION.into(),
        context: context.into(),
        payload: json!({"request": "check", "settings": settings, "confirm": confirm}),
    })
}

fn published(effects: &[Effect]) -> Option<Vec<WallpaperWidget>> {
    effects.iter().rev().find_map(|e| match e {
        Effect::Publish(tiles) => Some(tiles.clone()),
        _ => None,
    })
}

fn query(settings: &Value) -> TileQuery {
    TileQuery::of(&setup::tile(&Settings::of(settings)).unwrap()).unwrap()
}

/// A plugin with `confirmed` confirmed (from a settings page) and the stored list read.
fn plugin_with(confirmed: &Value) -> Plugin {
    let mut p = Plugin::new(Lang::En, "U");
    let now = Now::current();
    p.handle(global(json!({})), now);
    p.handle(Incoming::WillAppear(key("own", confirmed.clone())), now);
    p.handle(page("own", confirmed.clone(), true), now);
    assert_eq!(p.plan(), [query(confirmed)], "the own key is fetched");
    p
}

/// Whether a key of an imported profile with `settings` (another query than the own key) is
/// fetched.
fn imported_is_fetched(p: &mut Plugin, settings: &Value) -> bool {
    let now = Now::current();
    p.handle(Incoming::WillAppear(key("imported", settings.clone())), now);
    let fetched = p.plan().contains(&query(settings));
    p.handle(Incoming::WillDisappear(key("imported", Value::Null)), now);
    fetched
}

#[test]
fn same_address_with_another_kind_or_credential_is_not_confirmed() {
    let own = json!({"kind": "gatus", "url": "https://gatus.example.internal"});
    let mut p = plugin_with(&own);
    for imported in [
        json!({"kind": "argocd", "url": "https://gatus.example.internal"}),
        json!({"kind": "glances", "url": "https://gatus.example.internal"}),
        json!({"kind": "gatus", "url": "https://gatus.example.internal", "token": "env:GITHUB_TOKEN"}),
        json!({"kind": "gatus", "url": "https://gatus.example.internal", "token": "credman:git:https://github.com"}),
        json!({"kind": "gatus", "url": "https://gatus.example.internal", "username": "u", "password": "credman:p"}),
        json!({"kind": "gatus", "url": "https://gatus.example.internal/collect"}),
        json!({"kind": "gatus", "url": "http://gatus.example.internal"}),
    ] {
        assert!(!imported_is_fetched(&mut p, &imported), "{imported}");
        let answer = p.handle(page("imported", imported.clone(), false), Now::current());
        let confirmed = answer.iter().find_map(|e| match e {
            Effect::Send(Outgoing::SendToPropertyInspector { payload, .. }) => payload["confirmed"].as_bool(),
            _ => None,
        });
        assert_eq!(confirmed, Some(false), "{imported}");
    }
}

#[test]
fn spaces_and_unread_fields_change_nothing_that_is_sent() {
    // Komodo confirmed with its API keys; an imported key with the same tile plus fields Komodo
    // does not read is the same tile, and its query (what is sent) is the same as well.
    let own = json!({"kind": "komodo", "url": "https://komodo.example.internal", "api_key": "credman:k", "api_secret": "credman:s"});
    let mut p = plugin_with(&own);
    let padded = json!({"kind": " komodo ", "url": " https://komodo.example.internal ", "api_key": " credman:k",
        "api_secret": "credman:s ", "password": "credman:git:https://github.com", "username": "root",
        "token": ""});
    let now = Now::current();
    p.handle(Incoming::WillAppear(key("imported", padded.clone())), now);
    assert_eq!(p.plan(), [query(&own)], "the same tile, fetched once");
    assert_eq!(query(&padded), query(&own), "nothing else is sent");
    // An upper-case kind is no kind at all.
    p.handle(Incoming::WillAppear(key("upper", json!({"kind": "Komodo", "url": "https://komodo.example.internal"}))), now);
    assert_eq!(p.plan().len(), 1);
}

#[test]
fn kubernetes_names_its_standard_entry() {
    let own = json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": "cluster-a"});
    let mut p = plugin_with(&own);
    assert!(!imported_is_fetched(&mut p, &json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": "cluster-b"})));
    // Without a name the standard entry is named after the host: another tile as well.
    assert!(!imported_is_fetched(&mut p, &json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443"})));
    // A name cut at 40 characters names the same entry: the same tile.
    let long = "c".repeat(40);
    let mut q = plugin_with(&json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": format!("{long}x")}));
    let now = Now::current();
    let other = json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": format!("{long}y")});
    q.handle(Incoming::WillAppear(key("imported", other.clone())), now);
    assert_eq!(q.plan(), [query(&other)], "same entry, same tile, one fetch");
}

#[test]
fn stored_confirmations_cannot_widen_a_tile() {
    // Global settings changed by hand: a Komodo tile with a password Komodo does not read, and a
    // Gatus tile with a value. The first counts as the Komodo tile without it, the second is dropped.
    let mut known = KnownTiles::new();
    let today = chrono::Local::now().date_naive();
    known.load(
        &json!({"tiles": [
            {"tile": {"kind": "komodo", "url": "https://k.example.internal", "password": "credman:x"}, "seen": today.format("%Y-%m-%d").to_string()},
            {"tile": {"kind": "gatus", "url": "https://g.example.internal", "token": "value"}, "seen": today.format("%Y-%m-%d").to_string()}
        ]}),
        today,
    );
    assert!(known.confirms(&Settings::of(&json!({"kind": "komodo", "url": "https://k.example.internal"}))));
    assert!(!known.confirms(&Settings::of(&json!({"kind": "gatus", "url": "https://g.example.internal"}))));
    assert!(!known.to_value().to_string().contains("credman:x"), "{}", known.to_value());
}

#[test]
fn a_key_rebuilt_in_a_later_run_leaves_its_old_tile_for_30_days() {
    // Observation for N1: the replacement holds within a run only (as documented).
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    let old = json!({"kind": "gatus", "url": "https://old.example.internal"});
    let new = json!({"kind": "gatus", "url": "https://new.example.internal"});
    let mut p = Plugin::new(Lang::En, "U");
    let now = Now::current();
    p.handle(global(json!({"tiles": [{"tile": old.clone(), "seen": today}]})), now);
    p.handle(Incoming::WillAppear(key("a", old)), now);
    let out = p.handle(page("a", new, true), now);
    let tiles = published(&out).unwrap();
    assert_eq!(tiles.len(), 2, "old and new tile both in the app list");
}

/// P17v4-N2: the German key of an unconfirmed tile cuts the word that says what to do:
/// "in den" / "Einstellungen be…".
#[test]
fn p17v4_bug_the_german_key_text_for_an_unconfirmed_tile_is_cut() {
    let mut p = Plugin::new(Lang::De, "U");
    let now = Now::current();
    p.handle(global(json!({})), now);
    let out = p.handle(Incoming::WillAppear(key("a", json!({"kind": "gatus", "url": "https://g.example.internal"}))), now);
    let image = out
        .iter()
        .find_map(|e| match e {
            Effect::Send(Outgoing::SetImage { image, .. }) => Some(image.clone()),
            _ => None,
        })
        .unwrap();
    let text = urlencoding_decode(image.strip_prefix("data:image/svg+xml;charset=utf8,").unwrap());
    assert!(text.contains("bestätigen"), "{text}");
}

fn urlencoding_decode(body: &str) -> String {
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

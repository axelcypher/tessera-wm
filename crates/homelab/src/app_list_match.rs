//! The consistency test of the credentials rule shared by the Latinum applications (the
//! specification's *Abgleichstest*): every entry the reading code asks the Credential Manager for
//! is in the app list ([`needed`]), with the same entry name and the same Vault source.
//!
//! The test goes through the reader, not through the table of standards: a tile's query
//! ([`TileQuery::of`], which applies [`tessera_config::credentials::tile_auth`]) is fetched with
//! a store that records what it is asked, through [`lookup`], the mapping the store on Windows
//! uses to turn a reference into an entry name. It covers every kind of [`DEFAULTS`] and every
//! credential key of it (a kind added there is covered without a change here), each as the empty
//! field (standard), as a `vault:` reference and as `credman:` names under the naming rule, and
//! the update token. Fields without a standard (`token` of `glances`, and of `backup-ui`,
//! `crontab-ui` and `komodo` behind a proxy) are covered as `vault:` references and `credman:`
//! names under the naming rule.
//!
//! Exceptions, named in [`EXCEPTIONS`] and checked as such: references Castellan cannot fill
//! (`credman:` names outside the naming rule, `env:`) are read but not in the list, and
//! `username` is plain text in the file, so it has no reference variants (only its standard).

use std::sync::Mutex;

use tessera_config::Config;
use tessera_config::credentials::{DEFAULTS, UPDATE_TOKEN_SOURCE, default_source, needed, needs_name, tile_auth};
use tessera_config::secret::{SecretRef, VaultSource};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::fetch::tests::FakeFetch;
use crate::fetch::{ErrorKind, Lookup, SecretError, Secrets, TileQuery, fetch_tile, lookup};

/// The references the app list leaves out on purpose: Castellan cannot fill them. Each is read by
/// the tile and checked not to be in the list.
const EXCEPTIONS: [&str; 3] = [
    // Kept by hand: names outside the naming rule (a name under `apps/` that does not follow it
    // is no reference at all, see `SecretRef::parse`).
    "credman:tessera/argocd",
    "credman:apps-old/server/argocd/TOKEN",
    // Environment variables.
    "env:TESSERA_TOKEN",
];

/// The key whose field is plain text, not a reference: it is checked as the empty field only.
const PLAIN_KEYS: [&str; 1] = ["username"];

/// The name of a tile of a kind whose standard path needs one.
const TILE_NAME: &str = "k3s";

/// A store in which every entry and variable exists; it records what it is asked, through the
/// mapping of the store on Windows ([`lookup`]), with the reference it was asked for.
#[derive(Default)]
struct Recording {
    asked: Mutex<Vec<(SecretRef, Lookup)>>,
    /// An entry that is missing.
    missing: Option<String>,
}

impl Secrets for Recording {
    fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
        let at = lookup(reference);
        self.asked.lock().unwrap().push((reference.clone(), at.clone()));
        match at {
            Lookup::Entry(name) if self.missing.as_deref() == Some(name.as_str()) => {
                Err(SecretError::Missing(format!("no credential '{name}'")))
            }
            Lookup::Entry(_) | Lookup::Env(_) => Ok("value".to_owned()),
            Lookup::Invalid(e) => Err(SecretError::Unreadable(e.to_string())),
        }
    }
}

/// How the field under test is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    /// Left empty: the standard.
    Empty,
    /// `vault:apps/check/<kind>/vault#<FIELD>`.
    Vault,
    /// `credman:` with exactly the standard entry: counts as empty.
    CredmanStandard,
    /// `credman:apps/check/<kind>/credman/<FIELD>`: counts as the `vault:` reference.
    CredmanRule,
}

const VARIANTS: [Variant; 4] = [Variant::Empty, Variant::Vault, Variant::CredmanStandard, Variant::CredmanRule];

/// The source the field reads in `variant`, and the reference written for it (`None`: empty).
fn written(kind: WidgetKind, standard: &VaultSource, variant: Variant) -> (VaultSource, Option<SecretRef>) {
    let own =
        |tag: &str| VaultSource::new("apps", &format!("check/{}/{tag}", kind.as_str()), standard.field()).unwrap();
    match variant {
        Variant::Empty => (standard.clone(), None),
        Variant::Vault => {
            let s = own("vault");
            let r = SecretRef::parse(&format!("vault:{}", s.display())).unwrap();
            (s, Some(r))
        }
        Variant::CredmanStandard => {
            (standard.clone(), Some(SecretRef::parse(&format!("credman:{}", standard.target())).unwrap()))
        }
        Variant::CredmanRule => {
            let s = own("credman");
            let r = SecretRef::parse(&format!("credman:{}", s.target())).unwrap();
            (s, Some(r))
        }
    }
}

/// Writes `reference` into the field `key` of `w`. A key unknown here fails the test: a new
/// credential key of [`DEFAULTS`] has to be added.
fn set(w: &mut WallpaperWidget, key: &str, reference: Option<SecretRef>) {
    let field = match key {
        "token" => &mut w.token,
        "password" => &mut w.password,
        "api_key" => &mut w.api_key,
        "api_secret" => &mut w.api_secret,
        "username" => {
            assert!(reference.is_none(), "username is plain text, it has no reference");
            w.username.clear();
            return;
        }
        other => panic!("the consistency test does not know the credential key {other:?}"),
    };
    *field = reference;
}

fn tile(kind: WidgetKind) -> WallpaperWidget {
    WallpaperWidget {
        kind,
        name: if needs_name(kind) { TILE_NAME.to_owned() } else { String::new() },
        url: "https://sys.example.internal".into(),
        ..WallpaperWidget::default()
    }
}

fn config_of(w: &WallpaperWidget) -> Config {
    let mut c = Config::default();
    c.wallpaper.enabled = true;
    c.wallpaper.widgets = vec![w.clone()];
    c
}

/// What the reader of `w` asks the store for (every entry present).
fn asked(w: &WallpaperWidget, store: &Recording) -> Result<Vec<(SecretRef, Lookup)>, crate::fetch::TileError> {
    let q = TileQuery::of(w).unwrap();
    // The fake transport has no answers: the request fails after the credentials were read.
    let result = fetch_tile(&q, &FakeFetch::default(), store);
    let asked = store.asked.lock().unwrap().clone();
    match result {
        Err(e) if e.kind == ErrorKind::Credential => Err(e),
        _ => Ok(asked),
    }
}

/// Every entry the reader asks for is in the app list with the same name and the same Vault
/// source, and the list holds nothing else of the tile; returns the entry names read.
fn assert_read_entries_are_listed(w: &WallpaperWidget, what: &str) -> Vec<String> {
    let c = config_of(w);
    let list = needed(&c, false);
    let asked = asked(w, &Recording::default()).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert!(!asked.is_empty(), "{what}: the reader asked for nothing");
    let mut names = Vec::new();
    for (reference, at) in &asked {
        let Lookup::Entry(name) = at else { panic!("{what}: {reference} is not read from the Credential Manager") };
        // The Vault source the reader names when the entry is missing.
        let source = reference.vault().unwrap_or_else(|| panic!("{what}: {reference} has no Vault source"));
        assert_eq!(&source.target(), name, "{what}: the entry is not named after its source");
        let listed = list.iter().find(|n| &n.target == name);
        let listed = listed.unwrap_or_else(|| panic!("{what}: {name} is read but not in the app list {list:#?}"));
        assert_eq!(&listed.source, source, "{what}: {name} has another Vault source in the app list");
        names.push(name.clone());
    }
    // Conversely: the list holds what the tile reads, and the update token.
    for n in list.iter().filter(|n| !n.is_update_token()) {
        assert!(names.contains(&n.target), "{what}: {} is in the app list but not read", n.target);
    }
    names
}

/// Every credential field of every kind with standards, empty, as a `vault:` reference and as
/// `credman:` names under the naming rule: what the reader asks for is in the app list.
#[test]
fn every_entry_the_reader_asks_for_is_in_the_app_list() {
    let mut checked = 0;
    for d in &DEFAULTS {
        for (key, _) in d.fields {
            let standard = default_source(d.kind, if needs_name(d.kind) { TILE_NAME } else { "" }, key).unwrap();
            for variant in VARIANTS {
                if PLAIN_KEYS.contains(key) && variant != Variant::Empty {
                    continue;
                }
                let what = format!("{} {key} {variant:?}", d.kind.as_str());
                let (source, reference) = written(d.kind, &standard, variant);
                let mut w = tile(d.kind);
                set(&mut w, key, reference);

                let names = assert_read_entries_are_listed(&w, &what);
                assert!(names.contains(&source.target()), "{what}: {} is not read: {names:?}", source.target());

                // As the reader sees it: the field reads `source`, as its standard where it is one.
                let auth = tile_auth(&w);
                let c = auth.credentials().into_iter().find(|c| c.key == *key).unwrap();
                assert_eq!(c.source(), Some(&source), "{what}");
                assert_eq!(c.standard, matches!(variant, Variant::Empty | Variant::CredmanStandard), "{what}");

                // A missing entry names the Vault source, as for a `vault:` reference (unless an
                // optional standard is left out).
                let store = Recording { missing: Some(source.target()), ..Recording::default() };
                match asked(&w, &store) {
                    Err(e) => assert_eq!(e.entry.as_ref(), Some(&source), "{what}: {e:?}"),
                    Ok(_) => assert!(auth.may_skip(c), "{what}: a missing entry is not reported"),
                }
                checked += 1;
            }
        }
    }
    // Two variants of `username` are left out per kind that has one (it is plain text).
    let fields: usize = DEFAULTS.iter().map(|d| d.fields.len()).sum();
    let plain = DEFAULTS.iter().flat_map(|d| d.fields).filter(|(k, _)| PLAIN_KEYS.contains(k)).count();
    assert_eq!(checked, fields * VARIANTS.len() - plain * (VARIANTS.len() - 1));
}

/// The update token: the entry the updater reads ([`tessera_config::update::CREDENTIAL`], which
/// `win/update.rs` of the daemon passes to the Credential Manager) is in the app list with its
/// source `apps` / `extern/github/latinum-releases-read` / `TOKEN`, with tiles or without.
#[test]
fn the_update_token_is_in_the_app_list() {
    let read = tessera_config::update::CREDENTIAL;
    let source = VaultSource::new("apps", "extern/github/latinum-releases-read", "TOKEN").unwrap();
    assert_eq!(UPDATE_TOKEN_SOURCE, ("apps", "extern/github/latinum-releases-read", "TOKEN"));
    assert_eq!(source.display(), tessera_config::update::CREDENTIAL_SOURCE);
    for c in [Config::default(), config_of(&tile(WidgetKind::ArgoCd))] {
        let list = needed(&c, false);
        let listed = list.iter().find(|n| n.target == read).unwrap_or_else(|| panic!("{read} missing: {list:#?}"));
        assert_eq!(listed.source, source);
    }
}

/// The exceptions: read by the tile, never in the app list.
#[test]
fn references_castellan_cannot_fill_are_read_but_not_listed() {
    for text in EXCEPTIONS {
        let reference = SecretRef::parse(text).unwrap();
        let mut w = tile(WidgetKind::ArgoCd);
        w.token = Some(reference.clone());
        let asked = asked(&w, &Recording::default()).unwrap();
        assert_eq!(asked, [(reference.clone(), lookup(&reference))], "{text}");
        let list = needed(&config_of(&w), false);
        assert!(list.iter().all(|n| n.is_update_token()), "{text}: {list:#?}");
    }
}

/// Fields without a standard, written as a `vault:` reference or as a `credman:` name under the
/// naming rule: listed with their source, read from that entry, and a missing entry names it
/// (adopted from the review test of phase 9, attempt 20).
#[test]
fn fields_without_a_standard_are_listed_as_read() {
    let source = VaultSource::new("apps", "server/proxy/api", "TOKEN").unwrap();
    for kind in [WidgetKind::Glances, WidgetKind::BackupUi, WidgetKind::CrontabUi, WidgetKind::Komodo] {
        assert!(tessera_config::credentials::field_default(kind, "token").is_none(), "{kind:?} has a standard token");
        for text in [format!("vault:{}", source.display()), format!("credman:{}", source.target())] {
            let what = format!("{} token {text}", kind.as_str());
            let mut w = tile(kind);
            w.token = Some(SecretRef::parse(&text).unwrap());
            let names = assert_read_entries_are_listed(&w, &what);
            assert!(names.contains(&source.target()), "{what}: {names:?}");
            let store = Recording { missing: Some(source.target()), ..Recording::default() };
            let e = asked(&w, &store).expect_err(&what);
            assert_eq!(e.entry.as_ref(), Some(&source), "{what}: {e:?}");
        }
    }
}

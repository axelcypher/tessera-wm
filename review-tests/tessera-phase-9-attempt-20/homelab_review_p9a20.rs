//! Review tests of phase 9 (addendum "credentials of the tiles": `credman:` names under the
//! naming rule, placeholder with the Vault source), attempt 20.
//!
//! Mount: copy to `crates/homelab/src/review_p9a20.rs` and add `#[cfg(test)] mod review_p9a20;`
//! to `crates/homelab/src/lib.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::Config;
use tessera_config::credentials::{Authorization, BasicUser, conflicts, empty_field_source, needed, tile_auth};
use tessera_config::secret::{SecretRef, VaultSource};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::fetch::tests::FakeFetch;
use crate::fetch::{ErrorKind, Lookup, SecretError, Secrets, TileQuery, fetch_tile, lookup};

fn tile(kind: WidgetKind, f: impl FnOnce(&mut WallpaperWidget)) -> WallpaperWidget {
    let mut w = WallpaperWidget { kind, url: "https://sys.example.internal".into(), ..WallpaperWidget::default() };
    f(&mut w);
    w
}

fn config(tiles: Vec<WallpaperWidget>) -> Config {
    let mut c = Config::default();
    c.wallpaper.enabled = true;
    c.wallpaper.widgets = tiles;
    c
}

fn r(text: &str) -> Option<SecretRef> {
    Some(SecretRef::parse(text).unwrap())
}

fn targets(c: &Config) -> Vec<String> {
    needed(c, false).into_iter().map(|n| n.target).collect()
}

fn errors(c: &Config) -> Vec<String> {
    tessera_config::validate(c)
        .into_iter()
        .filter(|d| d.severity == tessera_config::Severity::Error)
        .map(|d| d.path)
        .collect()
}

/// A store in which the named entries are missing; the value of every other one is "secret-value".
struct Store(Vec<&'static str>);

impl Secrets for Store {
    fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
        match lookup(reference) {
            Lookup::Entry(n) if self.0.contains(&n.as_str()) => {
                Err(SecretError::Missing(format!("no credential '{n}'")))
            }
            Lookup::Entry(_) | Lookup::Env(_) => Ok("secret-value".to_owned()),
            Lookup::Invalid(e) => Err(SecretError::Unreadable(e.to_string())),
        }
    }
}

/// The `Authorization` header the tile sends (`None`: none), or the error.
fn sent(w: &WallpaperWidget, store: &Store) -> Result<Option<String>, crate::fetch::TileError> {
    let q = TileQuery::of(w).unwrap();
    let fetch = FakeFetch::default();
    match fetch_tile(&q, &fetch, store) {
        Err(e) if e.kind == ErrorKind::Credential => Err(e),
        _ => {
            let seen = fetch.seen.lock().unwrap();
            let first = seen.first().expect("a request");
            Ok(first.headers.iter().find(|(k, _)| *k == "Authorization").map(|(_, v)| v.clone()))
        }
    }
}

/// `vault:` and `credman:` spellings of one field are one entry with one source: one row, both
/// purposes, no conflict.
#[test]
fn both_spellings_of_one_field_share_one_row() {
    let c = config(vec![
        tile(WidgetKind::Gatus, |w| w.token = r("vault:apps/server/x/api#TOKEN")),
        tile(WidgetKind::ArgoCd, |w| w.token = r("credman:apps/server/x/api/TOKEN")),
    ]);
    assert!(conflicts(&c).is_empty());
    let list = needed(&c, false);
    let row = list.iter().find(|n| n.target == "apps/server/x/api/TOKEN").unwrap();
    assert_eq!(row.source.display(), "apps/server/x/api#TOKEN");
    assert!(row.purpose.contains("Gatus") && row.purpose.contains("Argo CD"), "{}", row.purpose);
    assert!(errors(&c).is_empty(), "{:?}", errors(&c));
}

/// A `credman:` name under the rule conflicts with a `vault:` reference that differs only in case,
/// at both fields, and neither is listed.
#[test]
fn a_rule_name_conflicts_like_a_vault_reference() {
    let c = config(vec![
        tile(WidgetKind::Gatus, |w| w.token = r("credman:apps/server/x/api/TOKEN")),
        tile(WidgetKind::ArgoCd, |w| w.token = r("vault:apps/server/X/api#TOKEN")),
    ]);
    assert_eq!(conflicts(&c).len(), 1);
    let e = errors(&c);
    assert!(
        e.contains(&"wallpaper.widgets[0].token".to_owned()) && e.contains(&"wallpaper.widgets[1].token".to_owned())
    );
    assert_eq!(targets(&c), ["latinum/github/releases"]);
}

/// Observation: a case variant of the standard entry (`…/token`) is not "exactly" the standard:
/// it is a reference to the Vault field `token` of its own. Next to a tile that reads the standard,
/// both fields conflict (errors), and the standard entry drops out of the list. Before 9218f24 the
/// `credman:` field was kept by hand and the configuration had no error.
#[test]
fn observation_a_case_variant_of_the_standard_conflicts_with_it() {
    let variant = tile(WidgetKind::ArgoCd, |w| w.token = r("credman:apps/server/argocd/api-tessera/token"));
    let auth = tile_auth(&variant);
    let Authorization::Bearer(c) = &auth.authorization else { panic!("{auth:?}") };
    assert!(!c.standard);
    assert_eq!(c.source().unwrap().field(), "token");
    let c = config(vec![tile(WidgetKind::ArgoCd, |_| {}), variant]);
    assert_eq!(conflicts(&c).len(), 1);
    assert_eq!(errors(&c).len(), 2, "{:?}", errors(&c));
    assert_eq!(targets(&c), ["latinum/github/releases"]);
}

/// Observation: a token written as the standard entry counts as the empty field, so a written
/// user and password win (basic authentication), as they would over an empty token. Before
/// 9218f24 the written token was sent (`Bearer`).
#[test]
fn observation_a_standard_token_yields_to_written_basic() {
    let w = tile(WidgetKind::ArgoCd, |w| {
        w.token = r("credman:apps/server/argocd/api-tessera/TOKEN");
        w.username = "admin".into();
        w.password = r("env:ARGO_PASSWORD");
    });
    let auth = tile_auth(&w);
    assert!(
        matches!(&auth.authorization, Authorization::Basic { user: BasicUser::Name(n), .. } if n == "admin"),
        "{auth:?}"
    );
    assert!(sent(&w, &Store(vec![])).unwrap().unwrap().starts_with("Basic "));
}

/// The standard entry written as `credman:` of an optional kind may be missing like the empty
/// field (no error, no header); another rule name is required and names its own entry.
#[test]
fn an_optional_standard_written_as_credman_may_be_missing() {
    let std = "apps/server/gatus/api-tessera/TOKEN";
    let w = tile(WidgetKind::Gatus, |w| w.token = r(&format!("credman:{std}")));
    assert_eq!(sent(&w, &Store(vec![std])).unwrap(), None);
    assert_eq!(sent(&w, &Store(vec![])).unwrap().as_deref(), Some("Bearer secret-value"));

    let own = "apps/server/gatus/own/TOKEN";
    let w = tile(WidgetKind::Gatus, |w| w.token = r(&format!("credman:{own}")));
    let e = sent(&w, &Store(vec![own])).unwrap_err();
    assert_eq!(e.entry, VaultSource::from_rule_target(own));
    assert!(e.detail.contains(own) && e.detail.contains("apps/server/gatus/own#TOKEN"), "{}", e.detail);
    assert!(!e.detail.contains("secret-value"));
}

/// Basic: the password written as its standard entry next to a written user stays required
/// (half written), as before.
#[test]
fn a_standard_password_next_to_a_written_user_stays_required() {
    let std = "apps/server/backup-ui/api-tessera/PASSWORD";
    let w = tile(WidgetKind::BackupUi, |w| {
        w.username = "admin".into();
        w.password = r(&format!("credman:{std}"));
    });
    let e = sent(&w, &Store(vec![std])).unwrap_err();
    assert_eq!(e.entry.as_ref().map(VaultSource::target).as_deref(), Some(std));
    // Both halves as standards, written or empty: optional.
    let w = tile(WidgetKind::BackupUi, |w| w.password = r(&format!("credman:{std}")));
    assert_eq!(sent(&w, &Store(vec![std])).unwrap(), None);
}

/// No rule name can take the update token's entry; a hand-kept `credman:` name of it is read but
/// neither listed nor a conflict; a rule name of the token's Vault field is a separate entry.
#[test]
fn rule_names_and_the_update_token() {
    let c = config(vec![tile(WidgetKind::ArgoCd, |w| w.token = r("credman:latinum/github/releases"))]);
    assert!(conflicts(&c).is_empty());
    assert_eq!(targets(&c), ["latinum/github/releases"]);
    let c = config(vec![tile(WidgetKind::ArgoCd, |w| w.token = r("credman:LATINUM/github/releases"))]);
    assert!(conflicts(&c).is_empty());
    let c = config(vec![tile(WidgetKind::ArgoCd, |w| {
        w.token = r("credman:apps/extern/github/latinum-releases-read/TOKEN")
    })]);
    assert!(conflicts(&c).is_empty());
    assert_eq!(targets(&c), ["apps/extern/github/latinum-releases-read/TOKEN", "latinum/github/releases"]);
}

/// Prefix case and white space around the name do not change the result; a name of a kubernetes
/// tile counts as its standard only with the same spelling of the tile name.
#[test]
fn spelling_of_the_reference() {
    let w = tile(WidgetKind::ArgoCd, |w| w.token = r("  CredMan:  apps/server/argocd/api-tessera/TOKEN "));
    let Authorization::Bearer(c) = tile_auth(&w).authorization else { panic!() };
    assert!(c.standard);
    let k = |name: &str| {
        tile(WidgetKind::Kubernetes, |w| {
            w.name = name.into();
            w.token = r("credman:apps/server/k3s/api-tessera/TOKEN");
        })
    };
    let Authorization::Bearer(c) = tile_auth(&k("k3s")).authorization else { panic!() };
    assert!(c.standard);
    let Authorization::Bearer(c) = tile_auth(&k("K3S")).authorization else { panic!() };
    assert!(!c.standard);
    assert_eq!(c.source().unwrap().target(), "apps/server/k3s/api-tessera/TOKEN");
    // A kubernetes tile without a usable name has no standard: the rule name is a reference.
    let Authorization::Bearer(c) = tile_auth(&k("")).authorization else { panic!() };
    assert!(!c.standard && c.source().is_some());
}

/// The placeholder shows the Vault source, also for the named cluster and the Basic user; a
/// written `credman:` standard does not change the placeholder of another field.
#[test]
fn placeholders_name_the_vault_source() {
    let k = tile(WidgetKind::Kubernetes, |w| w.name = "k3s".into());
    assert_eq!(empty_field_source(&k, "token").unwrap().display(), "apps/server/k3s/api-tessera#TOKEN");
    let b = tile(WidgetKind::CrontabUi, |w| w.password = r("credman:apps/server/crontab-ui/api-tessera/PASSWORD"));
    assert_eq!(empty_field_source(&b, "username").unwrap().display(), "apps/server/crontab-ui/api-tessera#USERNAME");
    let komodo = tile(WidgetKind::Komodo, |w| w.api_key = r("credman:apps/server/komodo/api-tessera/API_KEY"));
    assert_eq!(
        empty_field_source(&komodo, "api_secret").unwrap().display(),
        "apps/server/komodo/api-tessera#API_SECRET"
    );
}

/// Fields without a standard (the `token` of glances, and of backup-ui, crontab-ui and komodo
/// behind a proxy) as `vault:` and as a rule name: the reader asks for exactly the listed entry.
/// The consistency test of the commit covers only the keys of `DEFAULTS`.
#[test]
fn fields_without_a_standard_are_listed_as_read() {
    for kind in [WidgetKind::Glances, WidgetKind::BackupUi, WidgetKind::CrontabUi, WidgetKind::Komodo] {
        for text in ["vault:apps/server/proxy/api#TOKEN", "credman:apps/server/proxy/api/TOKEN"] {
            let w = tile(kind, |w| w.token = r(text));
            let list = needed(&config(vec![w.clone()]), false);
            let row = list.iter().find(|n| n.target == "apps/server/proxy/api/TOKEN");
            assert_eq!(
                row.map(|n| n.source.display()).as_deref(),
                Some("apps/server/proxy/api#TOKEN"),
                "{kind:?} {text}"
            );
            let missing = Store(vec!["apps/server/proxy/api/TOKEN"]);
            let e = sent(&w, &missing).unwrap_err();
            assert_eq!(e.entry.map(|s| s.target()).as_deref(), Some("apps/server/proxy/api/TOKEN"), "{kind:?} {text}");
        }
    }
}

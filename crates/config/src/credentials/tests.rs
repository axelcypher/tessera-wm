use std::cell::Cell;

use super::*;
use crate::parse_str;

fn config(widgets: &str) -> Config {
    parse_str(&format!("[wallpaper]\nenabled = true\n{widgets}"), "test").unwrap()
}

fn widget(kind: WidgetKind, f: impl FnOnce(&mut WallpaperWidget)) -> WallpaperWidget {
    let mut w = WallpaperWidget { kind, url: "https://sys.example.internal".into(), ..WallpaperWidget::default() };
    f(&mut w);
    w
}

fn targets(needed: &[Needed]) -> Vec<&str> {
    needed.iter().map(|n| n.target.as_str()).collect()
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-credentials-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// The table of standard paths, as confirmed for the homelab (the specification of the Latinum
/// applications, "Standardpfade › Tessera").
#[test]
fn the_standard_paths_follow_the_specification() {
    let cases = [
        (WidgetKind::ArgoCd, "", "token", Some("apps/server/argocd/api-tessera/TOKEN")),
        (WidgetKind::Kubernetes, "k3s", "token", Some("apps/server/k3s/api-tessera/TOKEN")),
        (WidgetKind::Komodo, "", "api_key", Some("apps/server/komodo/api-tessera/API_KEY")),
        (WidgetKind::Komodo, "", "api_secret", Some("apps/server/komodo/api-tessera/API_SECRET")),
        (WidgetKind::Gatus, "", "token", Some("apps/server/gatus/api-tessera/TOKEN")),
        (WidgetKind::BackupUi, "", "username", Some("apps/server/backup-ui/api-tessera/USERNAME")),
        (WidgetKind::BackupUi, "", "password", Some("apps/server/backup-ui/api-tessera/PASSWORD")),
        (WidgetKind::CrontabUi, "", "username", Some("apps/server/crontab-ui/api-tessera/USERNAME")),
        (WidgetKind::CrontabUi, "", "password", Some("apps/server/crontab-ui/api-tessera/PASSWORD")),
        // No standard for these.
        (WidgetKind::Glances, "nas", "password", None),
        (WidgetKind::Gatus, "", "password", None),
        (WidgetKind::BackupUi, "", "token", None),
        (WidgetKind::ArgoCd, "", "url", None),
    ];
    for (kind, name, key, expected) in cases {
        assert_eq!(default_source(kind, name, key).map(|s| s.target()).as_deref(), expected, "{kind:?} {key}");
    }
    let s = default_source(WidgetKind::ArgoCd, "", "token").unwrap();
    assert_eq!(s.display(), "apps/server/argocd/api-tessera#TOKEN");
    // The Kubernetes path needs a name that can be a path segment; a fixed path does not.
    for bad in ["", ".", "..", "my cluster", "a/b", "Grüße"] {
        assert_eq!(default_source(WidgetKind::Kubernetes, bad, "token"), None, "{bad:?}");
    }
    assert!(default_source(WidgetKind::ArgoCd, "my argo", "token").is_some());
    assert!(needs_name(WidgetKind::Kubernetes) && !needs_name(WidgetKind::ArgoCd));
    // Every standard is mount `apps` and follows the rule.
    for d in &DEFAULTS {
        for (key, _) in d.fields {
            let s = default_source(d.kind, "k3s", key).unwrap();
            assert_eq!(s.mount(), MOUNT);
            assert!(s.path().ends_with("/api-tessera"), "{s:?}");
        }
    }
    // Required where the system answers only with credentials.
    let required: Vec<WidgetKind> = DEFAULTS.iter().filter(|d| d.required).map(|d| d.kind).collect();
    assert_eq!(required, [WidgetKind::ArgoCd, WidgetKind::Kubernetes, WidgetKind::Komodo]);
}

/// The update token: its name, the Vault field and the `cmdkey` hint agree.
#[test]
fn the_update_token_keeps_its_name() {
    let t = update_token(false).unwrap();
    assert_eq!(t.target, "latinum/github/releases");
    assert_eq!(t.source.display(), crate::update::CREDENTIAL_SOURCE);
    assert_eq!(t.source.display(), "apps/extern/github/latinum-releases-read#TOKEN");
    assert!(crate::update::CREDENTIAL_COMMAND.contains("/generic:latinum/github/releases /user:latinum /pass"));
    assert!(t.is_update_token());
}

/// Empty fields read the standard; a field written in the file wins; `vault:` references are read
/// from their entry.
#[test]
fn tiles_read_their_standard_entries() {
    let auth = tile_auth(&widget(WidgetKind::ArgoCd, |_| {}));
    let Authorization::Bearer(token) = &auth.authorization else { panic!("{auth:?}") };
    assert!(token.standard && auth.required && !auth.may_skip(token));
    assert_eq!(token.source().unwrap().target(), "apps/server/argocd/api-tessera/TOKEN");

    // Written references win, also over a standard of another kind of authentication.
    let auth = tile_auth(&widget(WidgetKind::ArgoCd, |w| w.token = Some(SecretRef::CredMan("argo".into()))));
    assert_eq!(
        auth.authorization,
        Authorization::Bearer(Credential::written("token", &SecretRef::CredMan("argo".into())))
    );
    let auth = tile_auth(&widget(WidgetKind::Gatus, |w| {
        w.username = "u".into();
        w.password = Some(SecretRef::Env("P".into()));
    }));
    assert!(
        matches!(&auth.authorization, Authorization::Basic { user: BasicUser::Name(u), password } if u == "u" && !password.standard)
    );
    assert!(auth.credentials().iter().all(|c| !c.standard), "the standard token is not read");

    // gatus: the standard token, optional.
    let auth = tile_auth(&widget(WidgetKind::Gatus, |_| {}));
    let Authorization::Bearer(token) = &auth.authorization else { panic!("{auth:?}") };
    assert!(!auth.required && auth.may_skip(token));

    // backup-ui and crontab-ui: basic authentication, user and password each written or standard.
    for kind in [WidgetKind::BackupUi, WidgetKind::CrontabUi] {
        let auth = tile_auth(&widget(kind, |_| {}));
        let Authorization::Basic { user: BasicUser::Entry(user), password } = &auth.authorization else {
            panic!("{auth:?}")
        };
        assert!(user.standard && password.standard && !auth.required);
        assert!(auth.may_skip(user) && auth.may_skip(password), "both empty: asked without them");
        assert_eq!(user.source().unwrap().field(), "USERNAME");
        let auth = tile_auth(&widget(kind, |w| w.username = " backup ".into()));
        let Authorization::Basic { user: BasicUser::Name(u), password } = &auth.authorization else {
            panic!("{auth:?}")
        };
        assert!(u == "backup" && password.standard);
        assert!(!auth.may_skip(password), "a written user needs the standard password");
        let auth = tile_auth(&widget(kind, |w| w.password = Some(SecretRef::Env("P".into()))));
        let Authorization::Basic { user: BasicUser::Entry(user), password } = &auth.authorization else {
            panic!("{auth:?}")
        };
        assert!(!password.standard);
        assert!(!auth.may_skip(user), "a written password needs the standard user");
        // A token written in the file replaces basic authentication.
        let auth = tile_auth(&widget(kind, |w| w.token = Some(SecretRef::Env("T".into()))));
        assert!(matches!(auth.authorization, Authorization::Bearer(_)));
        assert_eq!(auth.credentials().len(), 1);
    }

    // komodo: key and secret, each written or standard, required.
    let auth = tile_auth(&widget(WidgetKind::Komodo, |w| w.api_key = Some(SecretRef::Env("K".into()))));
    let (key, secret) = auth.api_keys.clone().unwrap();
    assert!(!key.standard && secret.standard && auth.required);
    assert_eq!(secret.source().unwrap().target(), "apps/server/komodo/api-tessera/API_SECRET");
    assert_eq!(auth.authorization, Authorization::None);

    // kubernetes: the name fills the path; without a usable name no standard.
    let auth = tile_auth(&widget(WidgetKind::Kubernetes, |w| w.name = "k3s".into()));
    assert_eq!(auth.credentials()[0].source().unwrap().target(), "apps/server/k3s/api-tessera/TOKEN");
    let auth = tile_auth(&widget(WidgetKind::Kubernetes, |w| w.name = "my cluster".into()));
    assert_eq!(auth.authorization, Authorization::None);

    // glances: nothing standard.
    assert_eq!(tile_auth(&widget(WidgetKind::Glances, |_| {})), TileAuth::default());

    // vault: references.
    let r = SecretRef::parse("vault:apps/server/other/api-tessera#TOKEN").unwrap();
    let auth = tile_auth(&widget(WidgetKind::Glances, |w| w.token = Some(r.clone())));
    let c = auth.credentials()[0];
    assert!(!c.standard && !auth.may_skip(c));
    assert_eq!(c.source().unwrap().target(), "apps/server/other/api-tessera/TOKEN");
}

/// The placeholder of an empty field: the Vault field of its standard entry, if it would be read.
#[test]
fn placeholders_name_the_standard_source() {
    let shown = |w: &WallpaperWidget, key: &str| empty_field_source(w, key).map(|s| s.display());
    let argo = widget(WidgetKind::ArgoCd, |w| w.token = Some(SecretRef::CredMan("x".into())));
    assert_eq!(shown(&argo, "token").as_deref(), Some("apps/server/argocd/api-tessera#TOKEN"));
    let backup = widget(WidgetKind::BackupUi, |_| {});
    assert_eq!(shown(&backup, "username").as_deref(), Some("apps/server/backup-ui/api-tessera#USERNAME"));
    assert_eq!(shown(&backup, "password").as_deref(), Some("apps/server/backup-ui/api-tessera#PASSWORD"));
    assert_eq!(shown(&backup, "token"), None);
    // A written token: user and password are not read, so no standard is shown for them.
    let backup = widget(WidgetKind::BackupUi, |w| w.token = Some(SecretRef::Env("T".into())));
    assert_eq!(shown(&backup, "username"), None);
    let komodo = widget(WidgetKind::Komodo, |_| {});
    assert_eq!(shown(&komodo, "api_secret").as_deref(), Some("apps/server/komodo/api-tessera#API_SECRET"));
    let k8s = widget(WidgetKind::Kubernetes, |w| w.name = "k3s".into());
    assert_eq!(shown(&k8s, "token").as_deref(), Some("apps/server/k3s/api-tessera#TOKEN"));
    assert_eq!(
        empty_field_source(&k8s, "token").map(|s| s.target()).as_deref(),
        Some("apps/server/k3s/api-tessera/TOKEN")
    );
    assert_eq!(shown(&widget(WidgetKind::Kubernetes, |w| w.url = String::new()), "token"), None);
    // Without a name: the name the tile shows from the host of its address, never an IP.
    let host = widget(WidgetKind::Kubernetes, |w| w.url = "https://k3s-a.example.internal:6443".into());
    assert_eq!(shown(&host, "token").as_deref(), Some("apps/server/k3s-a/api-tessera#TOKEN"));
    assert_eq!(standard_name(&host), host.tile_name());
    for ip in ["https://192.0.2.10:6443", "https://[2001:db8::1]:6443"] {
        let k8s = widget(WidgetKind::Kubernetes, |w| w.url = ip.into());
        assert_eq!(shown(&k8s, "token"), None, "{ip}");
        assert_eq!(standard_name(&k8s), "", "{ip}");
    }
    // A written name wins over the host, also when it cannot be part of a path.
    let named = widget(WidgetKind::Kubernetes, |w| {
        w.name = "my cluster".into();
        w.url = "https://k3s-a.example.internal:6443".into();
    });
    assert_eq!(shown(&named, "token"), None);
    assert_eq!(shown(&widget(WidgetKind::Glances, |_| {}), "token"), None);
}

/// A `credman:` name under the naming rule counts as the `vault:` reference it stands for; the
/// field's own standard entry counts as the empty field; any other `credman:` name is kept by hand.
#[test]
fn credman_names_under_the_rule_count_as_vault_references() {
    // The standard entry named by hand: the field counts as empty.
    let argo = widget(WidgetKind::ArgoCd, |w| {
        w.token = Some(SecretRef::lenient("credman:apps/server/argocd/api-tessera/TOKEN"))
    });
    assert_eq!(tile_auth(&argo), tile_auth(&widget(WidgetKind::ArgoCd, |_| {})));
    // backup-ui: a password naming its standard entry is the empty password, so both halves are
    // standards and the authentication stays optional.
    let backup = widget(WidgetKind::BackupUi, |w| {
        w.password = Some(SecretRef::lenient("credman:apps/server/backup-ui/api-tessera/PASSWORD"));
    });
    let auth = tile_auth(&backup);
    assert_eq!(auth, tile_auth(&widget(WidgetKind::BackupUi, |_| {})));
    assert!(auth.credentials().iter().all(|c| c.standard && auth.may_skip(c)));
    // gatus with a written user and password and a token naming the standard: basic
    // authentication, as with the token left empty.
    let gatus = widget(WidgetKind::Gatus, |w| {
        w.token = Some(SecretRef::lenient("credman:apps/server/gatus/api-tessera/TOKEN"));
        w.username = "u".into();
        w.password = Some(SecretRef::lenient("env:P"));
    });
    assert!(matches!(tile_auth(&gatus).authorization, Authorization::Basic { .. }));
    // Another entry under the rule: read like `vault:apps/server/other/api#TOKEN`.
    let other =
        widget(WidgetKind::ArgoCd, |w| w.token = Some(SecretRef::lenient("credman:apps/server/other/api/TOKEN")));
    let auth = tile_auth(&other);
    let c = auth.credentials()[0];
    assert!(!c.standard && !auth.may_skip(c));
    assert_eq!(c.reference, SecretRef::lenient("vault:apps/server/other/api#TOKEN"));
    // Outside the rule: kept by hand, no source.
    for name in ["credman:tessera/argocd", "credman:applications/x/TOKEN", "credman:latinum/github/releases"] {
        let w = widget(WidgetKind::ArgoCd, |w| w.token = Some(SecretRef::lenient(name)));
        let auth = tile_auth(&w);
        assert_eq!(auth.credentials()[0].source(), None, "{name}");
        assert!(matches!(auth.credentials()[0].reference, SecretRef::CredMan(_)), "{name}");
    }

    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"
token = "credman:apps/server/argocd/api-tessera/TOKEN"

[[wallpaper.widgets]]
kind = "glances"
url = "https://nas.example.internal"
password = "credman:apps/server/nas/api-tessera/PASSWORD"
username = "glances"

[[wallpaper.widgets]]
kind = "gatus"
url = "https://gatus.example.internal"
token = "credman:tessera/gatus"
"#,
    );
    let n = needed(&c, false);
    assert_eq!(
        targets(&n),
        ["apps/server/argocd/api-tessera/TOKEN", "apps/server/nas/api-tessera/PASSWORD", "latinum/github/releases"]
    );
    assert_eq!(n[0].source.display(), "apps/server/argocd/api-tessera#TOKEN");
    assert_eq!(n[1].source.display(), "apps/server/nas/api-tessera#PASSWORD");
    assert!(conflicts(&c).is_empty());

    // Conflicts as for `vault:` references: one entry name ignoring case with different fields.
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"
url = "https://k3s.example.internal:6443"

[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"
token = "credman:apps/server/K3s/api-tessera/TOKEN"
"#,
    );
    let found = conflicts(&c);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].sources(), ["apps/server/k3s/api-tessera#TOKEN", "apps/server/K3s/api-tessera#TOKEN"]);
    assert_eq!(targets(&needed(&c, false)), ["latinum/github/releases"]);
}

#[test]
fn the_missing_entry_text_is_the_uniform_one() {
    let source = VaultSource::new("apps", "server/argocd/api-tessera", "TOKEN").unwrap();
    assert_eq!(
        missing_entry_text(&source),
        "The entry \"apps/server/argocd/api-tessera/TOKEN\" is missing from the Windows Credential Manager. \
         Castellan creates it from Vault (apps/server/argocd/api-tessera#TOKEN); without Castellan, store it by hand \
         under Settings › Credentials."
    );
}

/// The list holds the standards and `vault:` references of the enabled tiles and the update
/// token, sorted ordinally, each entry once; `credman:`/`env:` and disabled tiles are not in it.
#[test]
fn needed_lists_standards_vault_references_and_the_update_token() {
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"
url = "https://k3s.example.internal:6443"

[[wallpaper.widgets]]
kind = "kubernetes"
url = "https://k3s2.example.internal:6443"
token = "credman:tessera/k3s2"

[[wallpaper.widgets]]
kind = "glances"
url = "http://nas.example.internal:61208"
username = "glances"
password = "vault:apps/server/nas/api-tessera#PASSWORD"

[[wallpaper.widgets]]
kind = "komodo"
url = "https://komodo.example.internal"
api_key = "env:KOMODO_KEY"

[[wallpaper.widgets]]
kind = "gatus"
enabled = false
url = "https://gatus.example.internal"
"#,
    );
    let n = needed(&c, true);
    assert_eq!(
        targets(&n),
        [
            "apps/server/argocd/api-tessera/TOKEN",
            "apps/server/k3s/api-tessera/TOKEN",
            "apps/server/komodo/api-tessera/API_SECRET",
            "apps/server/nas/api-tessera/PASSWORD",
            "latinum/github/releases",
        ]
    );
    assert_eq!(n[0].purpose, "Argo CD: Token");
    assert_eq!(n[1].purpose, "Kubernetes „k3s“: Token");
    assert_eq!(n[3].purpose, "Glances „nas“: Passwort");
    assert_eq!(n[4].source.display(), "apps/extern/github/latinum-releases-read#TOKEN");
    assert_eq!(needed(&c, false)[2].purpose, "Komodo: API secret");
    // Without the wallpaper nothing of the tiles is read.
    let mut off = c.clone();
    off.wallpaper.enabled = false;
    assert_eq!(targets(&needed(&off, false)), ["latinum/github/releases"]);
    // Nothing at all: the update token alone.
    assert_eq!(targets(&needed(&Config::default(), false)), ["latinum/github/releases"]);
}

#[test]
fn one_entry_serves_several_tiles() {
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "gatus"
name = "a"
url = "https://a.example.internal"

[[wallpaper.widgets]]
kind = "gatus"
name = "b"
url = "https://b.example.internal"
token = "vault:apps/server/gatus/api-tessera#TOKEN"
"#,
    );
    let n = needed(&c, false);
    assert_eq!(targets(&n), ["apps/server/gatus/api-tessera/TOKEN", "latinum/github/releases"]);
    assert_eq!(n[0].purpose, "Gatus \"a\": token; Gatus \"b\": token");
    assert!(conflicts(&c).is_empty());
}

/// Ordinal order: upper case before lower case (bytes).
#[test]
fn the_order_is_ordinal() {
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "glances"
url = "https://a.example.internal"
token = "vault:apps/server/b#TOKEN"

[[wallpaper.widgets]]
kind = "glances"
url = "https://b.example.internal"
token = "vault:Apps/server/z#TOKEN"
"#,
    );
    assert_eq!(targets(&needed(&c, false)), ["Apps/server/z/TOKEN", "apps/server/b/TOKEN", "latinum/github/releases"]);
}

/// Entry names ignore case: different Vault fields under one name, or a field naming the update
/// token's entry, are conflicts at each field and are not in the list.
#[test]
fn names_differing_only_in_case_are_a_conflict() {
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "kubernetes"
name = "K3s"
url = "https://k3s.example.internal:6443"

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"
url = "https://k3s2.example.internal:6443"

[[wallpaper.widgets]]
kind = "glances"
url = "https://nas.example.internal"
token = "vault:Latinum/github#releases"

[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"
"#,
    );
    let found = conflicts(&c);
    assert_eq!(found.len(), 2, "{found:#?}");
    let paths: Vec<Vec<String>> = found.iter().map(|c| c.uses.iter().map(FieldUse::path).collect()).collect();
    assert_eq!(
        paths,
        [vec!["wallpaper.widgets[0].token", "wallpaper.widgets[1].token"], vec!["wallpaper.widgets[2].token"]]
    );
    assert!(!found[0].is_update_token() && found[1].is_update_token());
    assert_eq!(found[0].sources(), ["apps/server/K3s/api-tessera#TOKEN", "apps/server/k3s/api-tessera#TOKEN"]);
    // Neither is listed; the update token always is.
    assert_eq!(targets(&needed(&c, false)), ["apps/server/argocd/api-tessera/TOKEN", "latinum/github/releases"]);
}

/// The written list follows every rule of the format.
#[test]
fn the_app_list_follows_the_rules() {
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "backup-ui"
url = "https://backup.example.internal"

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"
url = "https://k3s.example.internal:6443"
"#,
    );
    let built = app_list(needed(&c, true));
    assert!(built.left_out.is_empty());
    let text = String::from_utf8(built.bytes.clone()).unwrap();
    assert!(!text.starts_with('\u{feff}'));
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format"], 1);
    assert_eq!(value["app"], "tessera");
    assert_eq!(value["displayName"], "Tessera");
    assert_eq!(
        value["credentials"][0],
        serde_json::json!({
            "target": "apps/server/backup-ui/api-tessera/PASSWORD",
            "mount": "apps",
            "path": "server/backup-ui/api-tessera",
            "field": "PASSWORD",
            "purpose": "backup-ui „Backups“: Passwort",
        })
    );
    let list = parse_app_list(&built.bytes).unwrap();
    assert_eq!(list, built.list);
    assert_eq!(list.credentials.len(), 4);
    assert_eq!(list.credentials[3].target, "latinum/github/releases");
    assert_eq!(list.credentials[3].path, "extern/github/latinum-releases-read");
    // The same configuration gives the same bytes.
    assert_eq!(app_list(needed(&c, true)).bytes, built.bytes);
    assert!(is_app_name(APP) && DISPLAY_NAME.len() <= MAX_DISPLAY_NAME);
}

/// Another program's list (the Stream Deck plugin): the entries of the tiles it is given, enabled
/// or not and whatever the wallpaper says, without the update token and without conflicts.
#[test]
fn a_list_of_given_tiles_names_their_entries_under_another_app() {
    let c = config(
        r#"
[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"
enabled = false

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"
url = "https://k3s.example.internal:6443"
token = "vault:apps/server/team/api-tessera#TOKEN"

[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s-b"
url = "https://k3s-b.example.internal:6443"
token = "vault:apps/server/Team/api-tessera#TOKEN"

[[wallpaper.widgets]]
kind = "lyrics"
"#,
    );
    let wanted = tile_needed(&c.wallpaper.widgets, false);
    let targets: Vec<&str> = wanted.iter().map(|n| n.target.as_str()).collect();
    assert_eq!(targets, ["apps/server/argocd/api-tessera/TOKEN"], "the conflicting pair is left out");
    assert_eq!(wanted[0].purpose, "Argo CD: token");
    assert!(
        needed(&c, false).iter().all(|n| n.target != "apps/server/argocd/api-tessera/TOKEN"),
        "Tessera reads it not"
    );

    let built = app_list_of("tessera-streamdeck", "Tessera Stream Deck", wanted);
    let list = parse_app_list(&built.bytes).unwrap();
    assert_eq!((list.app.as_str(), list.display_name.as_str()), ("tessera-streamdeck", "Tessera Stream Deck"));
    assert_eq!(list.credentials.len(), 1);
    assert_eq!(app_list_of("x", &"y".repeat(50), Vec::new()).list.display_name.chars().count(), MAX_DISPLAY_NAME);
    assert!(parse_app_list(&app_list_of("x", "y", Vec::new()).bytes).is_ok(), "an empty list is a list");
}

/// The checker of the format refuses what breaks a rule (it guards the tests of the writer).
#[test]
fn broken_app_lists_are_refused() {
    let entry = |target: &str, mount: &str, path: &str, field: &str| serde_json::json!({ "target": target, "mount": mount, "path": path, "field": field, "purpose": "p" });
    let list = |entries: Vec<serde_json::Value>| {
        serde_json::to_vec(&serde_json::json!({ "format": 1, "app": "tessera", "displayName": "Tessera", "credentials": entries, "extra": true }))
            .unwrap()
    };
    assert!(parse_app_list(&list(vec![entry("a/b/C", "a", "b", "C")])).is_ok(), "unknown fields are ignored");
    let cases = [
        (list(vec![entry("a/b/c", "a", "b", "C")]), "is not"),
        (list(vec![entry("a/b/C", "a", "data/b", "C")]), "not a valid Vault field"),
        (list(vec![entry("a/c/C", "a", "c", "C"), entry("a/b/C", "a", "b", "C")]), "not sorted"),
        (list(vec![entry("A/b/C", "A", "b", "C"), entry("a/b/C", "a", "b", "C")]), "twice"),
        (list(vec![entry("latinum/github/releases", "apps", "x", "TOKEN")]), "is not"),
    ];
    for (bytes, expected) in cases {
        let e = parse_app_list(&bytes).unwrap_err();
        assert!(e.contains(expected), "{expected}: {e}");
    }
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend(list(Vec::new()));
    assert!(parse_app_list(&bom).unwrap_err().contains("byte order mark"));
    let v2 = br#"{"format":2,"app":"tessera","displayName":"Tessera","credentials":[]}"#;
    assert!(parse_app_list(v2).unwrap_err().contains("format 2"));
    let bad_app = br#"{"format":1,"app":"Tessera","displayName":"Tessera","credentials":[]}"#;
    assert!(parse_app_list(bad_app).is_err());
    assert!(!is_app_name("1x") && !is_app_name("") && !is_app_name(&"a".repeat(33)) && is_app_name("castellan"));
}

/// Over the limits entries are left out from the end of the order, never the update token.
#[test]
fn a_long_list_is_cut_but_keeps_the_update_token() {
    let entry = |i: usize| {
        let source = VaultSource::new("apps", &format!("server/s{i:03}/api-tessera"), "TOKEN").unwrap();
        Needed { target: source.target(), source, purpose: "p".into() }
    };
    let mut many: Vec<Needed> = (0..150).map(entry).collect();
    many.extend(update_token(false));
    // "z…" sorts after the update token: cutting from the end must still keep the token.
    let late = VaultSource::new("zz", "server/late", "TOKEN").unwrap();
    many.push(Needed { target: late.target(), source: late, purpose: "p".into() });
    let built = app_list(many);
    assert_eq!(built.list.credentials.len(), MAX_ENTRIES);
    assert!(built.list.credentials.iter().any(|e| e.target == UPDATE_TOKEN_TARGET));
    assert_eq!(built.left_out.len(), 152 - MAX_ENTRIES);
    assert!(built.left_out.contains(&"zz/server/late/TOKEN".to_owned()));
    parse_app_list(&built.bytes).unwrap();

    // The size: long names and purposes reach 64 KB before 128 entries.
    let long = |i: usize| {
        let source = VaultSource::new("apps", &format!("{}/{i:03}", "p".repeat(200)), "TOKEN").unwrap();
        Needed { target: source.target(), source, purpose: "x".repeat(250) }
    };
    let mut big: Vec<Needed> = (0..120).map(long).collect();
    big.extend(update_token(false));
    let built = app_list(big);
    assert!(built.bytes.len() <= MAX_BYTES, "{}", built.bytes.len());
    assert!(!built.left_out.is_empty());
    assert!(built.list.credentials.iter().any(|e| e.target == UPDATE_TOKEN_TARGET));
    assert!(
        built
            .list
            .credentials
            .iter()
            .filter(|e| e.target != UPDATE_TOKEN_TARGET)
            .all(|e| e.purpose.chars().count() == MAX_PURPOSE),
        "purpose is cut to 200"
    );
    parse_app_list(&built.bytes).unwrap();
}

/// The file is written only when its content changes, atomically, into a folder created on
/// demand, and the repeated attempt replaces a first one that failed.
#[test]
fn the_app_list_is_written_only_when_it_changes() {
    let dir = tmp("write");
    let path = dir.join("Latinum").join("credentials").join(APP_LIST_FILE);
    let one = app_list(needed(&Config::default(), false)).bytes;
    assert_eq!(write_app_list(&path, &one).unwrap(), Written::Written);
    assert_eq!(fs::read(&path).unwrap(), one);
    assert_eq!(write_app_list(&path, &one).unwrap(), Written::Unchanged);
    let two = app_list(needed(
        &config("[[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://a.example.internal\"\n"),
        false,
    ))
    .bytes;
    assert_eq!(write_app_list(&path, &two).unwrap(), Written::Written);
    assert_eq!(fs::read(&path).unwrap(), two);
    // Only the list is left in the folder: no temporary file, and none that ends in .json.
    let names: Vec<String> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [APP_LIST_FILE]);
    assert!(temp_path(&path).to_string_lossy().ends_with(".tmp"));

    // The first attempt fails (Castellan reads the file): the second one writes it.
    let tries = Cell::new(0);
    let flaky = |from: &Path, to: &Path| {
        tries.set(tries.get() + 1);
        if tries.get() == 1 { Err(io::Error::other("sharing violation")) } else { fs::rename(from, to) }
    };
    assert_eq!(write_app_list_with(&path, &one, &flaky, Duration::ZERO).unwrap(), Written::Written);
    assert_eq!((tries.get(), fs::read(&path).unwrap()), (2, one.clone()));
    // Both attempts fail: an error, the old file stays whole and no temporary file is left.
    let broken = |_: &Path, _: &Path| Err(io::Error::other("denied"));
    assert!(write_app_list_with(&path, &two, &broken, Duration::ZERO).is_err());
    assert_eq!(fs::read(&path).unwrap(), one);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    let _ = fs::remove_dir_all(&dir);
}

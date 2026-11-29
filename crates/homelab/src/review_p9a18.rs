//! Review tests of phase 9 (addendum "credentials from standard paths"), attempt 18.
//!
//! Adopted from `review-tests/phase-9-attempt-18.rs`. Eleven tests check the target state; the
//! one about finding P9v18-N1 now checks the fix: a `username` or `password` written in the file
//! needs the standard entry of the other half, and without it the tile names that entry instead
//! of asking without authentication.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::Config;
use tessera_config::credentials::{
    self as rule, APP, Authorization, BasicUser, Conflict, FORMAT, MAX_BYTES, MAX_ENTRIES, Needed, UPDATE_TOKEN_TARGET,
    app_list, conflicts, needed, parse_app_list, tile_auth, write_app_list,
};
use tessera_config::secret::{SecretRef, VaultSource};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::fetch::tests::FakeFetch;
use crate::fetch::{SecretError, Secrets, TileQuery, fetch_tile, paths};

fn config(text: &str) -> Config {
    tessera_config::parse_str(text, "review").unwrap()
}

fn tile(kind: WidgetKind, f: impl FnOnce(&mut WallpaperWidget)) -> WallpaperWidget {
    let mut w = WallpaperWidget { kind, url: "https://sys.example.internal".into(), ..WallpaperWidget::default() };
    f(&mut w);
    w
}

fn targets(n: &[Needed]) -> Vec<String> {
    n.iter().map(|e| e.target.clone()).collect()
}

/// The table of the specification ("Standardpfade › Tessera"), written down here independently
/// of `DEFAULTS`: kind, key, path (with `{name}`), field.
#[test]
fn the_standard_table_is_the_one_of_the_specification() {
    let spec: [(WidgetKind, &str, &str, &str); 9] = [
        (WidgetKind::ArgoCd, "token", "server/argocd/api-tessera", "TOKEN"),
        (WidgetKind::Kubernetes, "token", "server/{name}/api-tessera", "TOKEN"),
        (WidgetKind::Komodo, "api_key", "server/komodo/api-tessera", "API_KEY"),
        (WidgetKind::Komodo, "api_secret", "server/komodo/api-tessera", "API_SECRET"),
        (WidgetKind::Gatus, "token", "server/gatus/api-tessera", "TOKEN"),
        (WidgetKind::BackupUi, "username", "server/backup-ui/api-tessera", "USERNAME"),
        (WidgetKind::BackupUi, "password", "server/backup-ui/api-tessera", "PASSWORD"),
        (WidgetKind::CrontabUi, "username", "server/crontab-ui/api-tessera", "USERNAME"),
        (WidgetKind::CrontabUi, "password", "server/crontab-ui/api-tessera", "PASSWORD"),
    ];
    for (kind, key, path, field) in spec {
        assert_eq!(rule::field_default(kind, key), Some((path, field)), "{kind:?} {key}");
    }
    let pairs: usize = rule::DEFAULTS.iter().map(|d| d.fields.len()).sum();
    assert_eq!(pairs, spec.len(), "no standard beyond the table");
    assert!(rule::kind_defaults(WidgetKind::Glances).is_none());
    assert_eq!(rule::MOUNT, "apps");
    // The one exception of the rule and its source.
    assert_eq!(UPDATE_TOKEN_TARGET, "latinum/github/releases");
    assert_eq!(rule::UPDATE_TOKEN_SOURCE, ("apps", "extern/github/latinum-releases-read", "TOKEN"));
    assert_eq!(rule::CREDMAN_USER, "latinum");
}

/// `vault:` follows the character rules of the app list; `data/` only at the start of the path.
#[test]
fn vault_references_follow_the_rule() {
    let ok = [
        ("vault:apps/server/argocd/api-tessera#TOKEN", "apps/server/argocd/api-tessera/TOKEN"),
        ("VAULT:kv/a.b/c_d-e#F.1", "kv/a.b/c_d-e/F.1"),
        ("vault:apps/x/data/y#T", "apps/x/data/y/T"),
        ("vault:apps/Data/y#T", "apps/Data/y/T"),
        // `data` as the mount is allowed; the rule is about the start of the path.
        ("vault:data/x#T", "data/x/T"),
        ("  vault:  apps/x#T  ", "apps/x/T"),
    ];
    for (text, target) in ok {
        let r = SecretRef::parse(text).unwrap();
        assert_eq!(r.vault().unwrap().target(), target, "{text}");
        // Round trip through the file.
        assert_eq!(SecretRef::parse(&r.to_string()).unwrap(), r);
    }
    for bad in [
        "vault:apps/data/y#T",
        "vault:.#x/T",
        "vault:apps/x#..",
        "vault:apps/x#.",
        "vault:apps/x\\y#T",
        "vault:apps/x#T\0",
        "vault:apps/x y#T",
        "vault:apps/ x#T",
        "vault:apps/x#",
        "vault:#T",
    ] {
        assert!(SecretRef::parse(bad).is_err(), "{bad}");
    }
    // A mount alone without a path is not a field.
    assert!(VaultSource::new("apps", "", "T").is_none());
    assert!(VaultSource::new("..", "x", "T").is_none());
}

/// Everything an enabled tile reads under the rule, and nothing else: a written token or a written
/// user with password replaces the standard, `credman:`/`env:` are not listed, disabled tiles
/// and a disabled wallpaper read nothing, a Kubernetes tile without a `name` reads the standard of
/// the name it shows from its host (`k`).
#[test]
fn the_list_is_exactly_what_the_enabled_tiles_read() {
    let c = config(
        "[wallpaper]\nenabled = true\n\
         [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://a.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"argocd\"\nname = \"second\"\nurl = \"https://a2.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://g.example.internal\"\ntoken = \"credman:tessera/gatus\"\n\
         [[wallpaper.widgets]]\nkind = \"backup-ui\"\nurl = \"https://b.example.internal\"\nusername = \"u\"\npassword = \"env:BACKUP\"\n\
         [[wallpaper.widgets]]\nkind = \"crontab-ui\"\nurl = \"https://c.example.internal\"\nusername = \"cron\"\n\
         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nurl = \"https://k.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"k3s\"\nurl = \"https://k3s.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://m.example.internal\"\napi_key = \"vault:apps/server/komodo/api-reader#API_KEY\"\n\
         [[wallpaper.widgets]]\nkind = \"glances\"\nurl = \"https://n.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"gatus\"\nname = \"off\"\nenabled = false\nurl = \"https://g2.example.internal\"\n",
    );
    let n = needed(&c, false);
    assert_eq!(
        targets(&n),
        [
            "apps/server/argocd/api-tessera/TOKEN",
            "apps/server/crontab-ui/api-tessera/PASSWORD",
            "apps/server/k/api-tessera/TOKEN",
            "apps/server/k3s/api-tessera/TOKEN",
            "apps/server/komodo/api-reader/API_KEY",
            "apps/server/komodo/api-tessera/API_SECRET",
            "latinum/github/releases",
        ]
    );
    // Two Argo CD tiles share one entry; both are named in the purpose.
    assert_eq!(n[0].purpose, "Argo CD: token; Argo CD \"second\": token");
    // A Kubernetes tile without a name reads the standard of its host's name; with an address
    // (IP) it has none.
    let mut k = c.clone();
    k.wallpaper.widgets.retain(|w| w.kind == WidgetKind::Kubernetes && w.name.is_empty());
    assert_eq!(targets(&needed(&k, false)), ["apps/server/k/api-tessera/TOKEN", "latinum/github/releases"]);
    k.wallpaper.widgets[0].url = "https://192.0.2.10:6443".into();
    assert_eq!(targets(&needed(&k, false)), ["latinum/github/releases"]);
    // The wallpaper switched off: the update token alone, and the file is not empty.
    let mut off = c.clone();
    off.wallpaper.enabled = false;
    let built = app_list(needed(&off, true));
    assert_eq!(built.list.credentials.len(), 1);
    assert_eq!(built.list.credentials[0].purpose, "Update-Token (GitHub-Releases)");
}

/// The bytes the daemon writes pass every rule of the format and are what the specification shows.
#[test]
fn the_written_list_passes_every_rule() {
    let c = config(
        "[wallpaper]\nenabled = true\n\
         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"Zeta\"\nurl = \"https://k.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"alpha\"\nurl = \"https://k2.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"Alpha2\"\nurl = \"https://k3.example.internal\"\n\
         [[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://m.example.internal\"\n",
    );
    let built = app_list(needed(&c, true));
    assert!(built.left_out.is_empty());
    let text = std::str::from_utf8(&built.bytes).unwrap();
    assert!(!text.starts_with('\u{feff}'));
    let parsed = parse_app_list(&built.bytes).unwrap();
    assert_eq!(parsed, built.list);
    assert_eq!((parsed.format, parsed.app.as_str(), parsed.display_name.as_str()), (FORMAT, APP, "Tessera"));
    let t: Vec<&str> = parsed.credentials.iter().map(|e| e.target.as_str()).collect();
    // Ordinal: upper case before lower case (`Alpha2`, `Zeta` before `alpha`).
    assert_eq!(
        t,
        [
            "apps/server/Alpha2/api-tessera/TOKEN",
            "apps/server/Zeta/api-tessera/TOKEN",
            "apps/server/alpha/api-tessera/TOKEN",
            "apps/server/komodo/api-tessera/API_KEY",
            "apps/server/komodo/api-tessera/API_SECRET",
            "latinum/github/releases",
        ]
    );
    // The JSON keys of the format.
    let v: serde_json::Value = serde_json::from_slice(&built.bytes).unwrap();
    assert_eq!(v["format"], 1);
    assert_eq!(v["displayName"], "Tessera");
    let e = &v["credentials"][3];
    assert_eq!(e["mount"], "apps");
    assert_eq!(e["path"], "server/komodo/api-tessera");
    assert_eq!(e["field"], "API_KEY");
    assert_eq!(e["purpose"], "Komodo: API-Schlüssel");
}

/// Broken lists are refused: unknown fields are ignored, format 2, a byte order mark, too large,
/// too many, unsorted, twice ignoring case, a target that is not the field, a forged update
/// token.
#[test]
fn the_parser_checks_every_rule() {
    let entry = |t: &str, m: &str, p: &str, f: &str| serde_json::json!({"target": t, "mount": m, "path": p, "field": f, "purpose": "x"});
    let list = |entries: Vec<serde_json::Value>| {
        serde_json::to_vec(&serde_json::json!({"format": 1, "app": "tessera", "displayName": "Tessera",
            "credentials": entries, "future": true}))
        .unwrap()
    };
    let good = entry("apps/x/T", "apps", "x", "T");
    assert!(parse_app_list(&list(vec![good.clone()])).is_ok(), "unknown fields are ignored");
    let mut v: serde_json::Value = serde_json::from_slice(&list(vec![good.clone()])).unwrap();
    v["format"] = 2.into();
    assert!(parse_app_list(&serde_json::to_vec(&v).unwrap()).is_err());
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend(list(vec![good.clone()]));
    assert!(parse_app_list(&bom).is_err());
    let unsorted = list(vec![entry("apps/y/T", "apps", "y", "T"), good.clone()]);
    assert!(parse_app_list(&unsorted).unwrap_err().contains("sorted"));
    let twice = list(vec![entry("apps/X/T", "apps", "X", "T"), entry("apps/x/T", "apps", "x", "T")]);
    assert!(parse_app_list(&twice).unwrap_err().contains("twice"));
    let wrong = list(vec![entry("apps/x/U", "apps", "x", "T")]);
    assert!(parse_app_list(&wrong).is_err());
    let data = list(vec![entry("apps/data/x/T", "apps", "data/x", "T")]);
    assert!(parse_app_list(&data).is_err());
    let forged = list(vec![entry("latinum/github/releases", "apps", "server/argocd/api-tessera", "TOKEN")]);
    assert!(parse_app_list(&forged).is_err(), "the exception holds only with its own source");
    let real = list(vec![entry("latinum/github/releases", "apps", "extern/github/latinum-releases-read", "TOKEN")]);
    assert!(parse_app_list(&real).is_ok());
    let many: Vec<serde_json::Value> =
        (0..=MAX_ENTRIES).map(|i| entry(&format!("apps/x{i:04}/T"), "apps", &format!("x{i:04}"), "T")).collect();
    assert!(parse_app_list(&list(many)).unwrap_err().contains("entries"));
    assert!(parse_app_list(&vec![b' '; MAX_BYTES + 1]).unwrap_err().contains("bytes"));
}

/// Over the limits, entries leave from the end of the order, the update token never; the
/// result passes the parser.
#[test]
fn a_cut_list_keeps_the_update_token_and_its_order() {
    let mut n: Vec<Needed> = rule::update_token(false).into_iter().collect();
    for i in 0..300 {
        let path = format!("server/z{i:03}/{}", "p".repeat(150));
        let source = VaultSource::new("apps", &path, "TOKEN").unwrap();
        n.push(Needed { target: source.target(), source, purpose: "é".repeat(200) });
    }
    let built = app_list(n);
    assert!(built.list.credentials.len() <= MAX_ENTRIES);
    assert!(built.bytes.len() <= MAX_BYTES);
    assert!(built.list.credentials.iter().any(|e| e.target == UPDATE_TOKEN_TARGET));
    assert!(!built.left_out.is_empty());
    assert!(!built.left_out.iter().any(|t| t == UPDATE_TOKEN_TARGET));
    // The kept ones are the first of the order.
    assert_eq!(built.list.credentials[0].target, format!("apps/server/z000/{}/TOKEN", "p".repeat(150)));
    assert!(parse_app_list(&built.bytes).is_ok());
}

/// Case conflicts and the update token's name are reported at every field and kept out of the
/// list; a disabled tile has no conflict.
#[test]
fn conflicts_are_reported_at_both_fields() {
    let text = "[wallpaper]\nenabled = true\n\
        [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"Lab\"\nurl = \"https://a.example.internal\"\n\
        [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://g.example.internal\"\ntoken = \"vault:apps/server/lab/api-tessera#TOKEN\"\n\
        [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://r.example.internal\"\ntoken = \"vault:LATINUM/github#releases\"\n";
    let c = config(text);
    let found = conflicts(&c);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|x| x.uses.len() == 2 && !x.is_update_token()));
    assert!(found.iter().any(Conflict::is_update_token));
    assert_eq!(targets(&needed(&c, false)), ["latinum/github/releases"]);
    let errors: Vec<String> = tessera_config::validate(&c)
        .into_iter()
        .filter(|d| d.severity == tessera_config::Severity::Error)
        .map(|d| d.path)
        .collect();
    for path in ["wallpaper.widgets[0].token", "wallpaper.widgets[1].token", "wallpaper.widgets[2].token"] {
        assert!(errors.iter().any(|p| p == path), "{path}: {errors:?}");
    }
}

/// Secrets for the requests: entries that exist give a value naming them; all others are missing.
struct Store(&'static [&'static str]);

impl Secrets for Store {
    fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
        let name = match reference {
            SecretRef::Vault(s) => s.target(),
            SecretRef::CredMan(n) | SecretRef::Env(n) => n.clone(),
            SecretRef::Invalid(e) => return Err(SecretError::Unreadable(e.to_string())),
        };
        if self.0.contains(&name.as_str()) {
            Ok(format!("value-of-{name}"))
        } else {
            Err(SecretError::Missing(format!("no credential '{name}'")))
        }
    }
}

fn first_request(w: &WallpaperWidget, body: &str, secrets: &dyn Secrets) -> Vec<(&'static str, String)> {
    let q = TileQuery::of(w).unwrap();
    let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
    let fetch = FakeFetch::with(&[(&url, 200, body)]);
    let _ = fetch_tile(&q, &fetch, secrets);
    let seen = fetch.seen.lock().unwrap();
    seen.first().map(|r| r.headers.clone()).unwrap_or_default()
}

/// Required standards (Kubernetes, Argo CD, Komodo) fail with the entry named and send nothing;
/// optional ones (Gatus, backup-ui, crontab-ui) ask without credentials and without an error.
#[test]
fn missing_entries_by_kind() {
    let none = Store(&[]);
    for w in [
        tile(WidgetKind::ArgoCd, |_| {}),
        tile(WidgetKind::Kubernetes, |w| w.name = "k3s".into()),
        tile(WidgetKind::Komodo, |_| {}),
    ] {
        let q = TileQuery::of(&w).unwrap();
        let fetch = FakeFetch::default();
        let e = fetch_tile(&q, &fetch, &none).unwrap_err();
        assert!(e.entry.is_some(), "{w:?}");
        assert!(e.detail.contains("Castellan creates it from Vault"), "{}", e.detail);
        assert!(fetch.seen.lock().unwrap().is_empty(), "no request without the required entry");
    }
    for (kind, body) in [(WidgetKind::Gatus, "[]"), (WidgetKind::BackupUi, "{}"), (WidgetKind::CrontabUi, "[]")] {
        let headers = first_request(&tile(kind, |_| {}), body, &none);
        assert!(!headers.is_empty(), "{kind:?} asked");
        assert!(!headers.iter().any(|(k, _)| *k == "Authorization"), "{kind:?}");
    }
    // An existing but empty or unreadable entry is not skipped silently for a required kind.
    struct Broken;
    impl Secrets for Broken {
        fn read(&self, _: &SecretRef) -> Result<String, SecretError> {
            Err(SecretError::Unreadable("access denied".into()))
        }
    }
    let q = TileQuery::of(&tile(WidgetKind::Gatus, |_| {})).unwrap();
    assert!(fetch_tile(&q, &FakeFetch::default(), &Broken).is_err());
}

/// Basic authentication: a written token replaces the standard user and password, written user
/// and password replace both standards, a written user combines with the standard password.
#[test]
fn basic_authentication_combines_written_and_standard_fields() {
    let w = tile(WidgetKind::CrontabUi, |w| w.token = Some(SecretRef::parse("credman:cron-token").unwrap()));
    assert!(matches!(tile_auth(&w).authorization, Authorization::Bearer(ref c) if !c.standard));
    let w = tile(WidgetKind::CrontabUi, |w| {
        w.username = "me".into();
        w.password = Some(SecretRef::parse("env:CRON").unwrap());
    });
    let auth = tile_auth(&w);
    assert!(auth.credentials().iter().all(|c| !c.standard && c.source().is_none()));
    let w = tile(WidgetKind::CrontabUi, |w| w.username = "me".into());
    match tile_auth(&w).authorization {
        Authorization::Basic { user: BasicUser::Name(n), password } => {
            assert_eq!(n, "me");
            assert_eq!(password.source().unwrap().target(), "apps/server/crontab-ui/api-tessera/PASSWORD");
        }
        other => panic!("{other:?}"),
    }
    // The request with the standard password.
    let store = Store(&["apps/server/crontab-ui/api-tessera/PASSWORD"]);
    let headers = first_request(&w, "[]", &store);
    let pair = "me:value-of-apps/server/crontab-ui/api-tessera/PASSWORD";
    assert!(headers.contains(&("Authorization", format!("Basic {}", crate::fetch::base64(pair.as_bytes())))));
}

/// Values never reach `Debug` of the credentials or the text of an error.
#[test]
fn values_stay_out_of_debug_and_errors() {
    let w = tile(WidgetKind::Komodo, |_| {});
    let auth = tile_auth(&w);
    let debug = format!("{auth:?}");
    assert!(debug.contains("api-tessera") && !debug.contains("value-of"));
    let store = Store(&["apps/server/komodo/api-tessera/API_KEY"]);
    let e = fetch_tile(&TileQuery::of(&w).unwrap(), &FakeFetch::default(), &store).unwrap_err();
    assert!(!format!("{e:?}").contains("value-of"), "{e:?}");
    assert_eq!(e.entry.unwrap().target(), "apps/server/komodo/api-tessera/API_SECRET");
}

/// The file is written atomically into a new folder, then left untouched while the content is
/// the same; no temporary file stays behind.
#[test]
fn the_file_is_written_only_on_change() {
    let dir = std::env::temp_dir().join(format!("tessera-review-p9a18-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("Latinum").join("credentials").join("tessera.json");
    let bytes = app_list(needed(&Config::default(), false)).bytes;
    assert_eq!(write_app_list(&path, &bytes).unwrap(), rule::Written::Written);
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert_eq!(write_app_list(&path, &bytes).unwrap(), rule::Written::Unchanged);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
    let names: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["tessera.json"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding P9v18-N1 (fixed): a `password` written as a `vault:` reference on a backup-ui tile
/// whose user is the standard entry. When the user entry is missing, the tile names it and sends
/// nothing, instead of dropping the written reference and asking without authentication. The
/// same holds for a written `username` without the standard password. Only with both fields
/// empty does a missing standard leave the tile asking without authentication.
#[test]
fn a_written_password_needs_the_standard_user() {
    let w = tile(WidgetKind::BackupUi, |w| {
        w.password = Some(SecretRef::parse("vault:apps/server/backup-ui/api-reader#PASSWORD").unwrap());
    });
    let q = TileQuery::of(&w).unwrap();
    let fetch = FakeFetch::with(&[("https://sys.example.internal/api/summary", 200, "{}")]);
    let e = fetch_tile(&q, &fetch, &Store(&["apps/server/backup-ui/api-reader/PASSWORD"])).unwrap_err();
    assert_eq!(e.entry.unwrap().target(), "apps/server/backup-ui/api-tessera/USERNAME");
    assert!(e.detail.contains("Castellan creates it from Vault"), "{}", e.detail);
    assert!(fetch.seen.lock().unwrap().is_empty(), "no request without the user");
    // With the user entry, both halves are sent.
    let store = Store(&["apps/server/backup-ui/api-tessera/USERNAME", "apps/server/backup-ui/api-reader/PASSWORD"]);
    let headers = first_request(&w, "{}", &store);
    let pair = "value-of-apps/server/backup-ui/api-tessera/USERNAME:value-of-apps/server/backup-ui/api-reader/PASSWORD";
    assert!(headers.contains(&("Authorization", format!("Basic {}", crate::fetch::base64(pair.as_bytes())))));

    // A written user without the standard password.
    let w = tile(WidgetKind::CrontabUi, |w| w.username = "cron".into());
    let e = fetch_tile(&TileQuery::of(&w).unwrap(), &FakeFetch::default(), &Store(&[])).unwrap_err();
    assert_eq!(e.entry.unwrap().target(), "apps/server/crontab-ui/api-tessera/PASSWORD");

    // Both empty and both standards missing: asked without authentication, no error.
    let headers = first_request(&tile(WidgetKind::BackupUi, |_| {}), "{}", &Store(&[]));
    assert!(!headers.is_empty() && !headers.iter().any(|(k, _)| *k == "Authorization"));

    // The configuration check still says nothing (it cannot know whether the entry exists), but
    // the credentials are now sent for sure, so `http://` is warned about.
    let c = config(
        "[[wallpaper.widgets]]\nkind = \"backup-ui\"\nurl = \"http://b.example.internal\"\n\
         password = \"vault:apps/server/backup-ui/api-reader#PASSWORD\"\n",
    );
    let found = tessera_config::validate(&c);
    assert!(!found.iter().any(|d| d.path.contains("widgets[0].password")), "{found:?}");
    assert!(
        found.iter().any(|d| d.path == "wallpaper.widgets[0].url" && d.message.contains("unencrypted")),
        "{found:?}"
    );
}

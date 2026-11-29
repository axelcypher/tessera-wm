//! Review tests of phase 9 (addendum "credentials from standard paths"), attempt 19.
//!
//! Written by the independent reviewer against commit `d534e8a`; product code unchanged.
//! Adoption: as `crates/homelab/src/review_p9a19.rs` with `#[cfg(test)] mod review_p9a19;` in
//! `crates/homelab/src/lib.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::credentials::{Authorization, BasicUser, missing_entry_text, tile_auth};
use tessera_config::secret::{SecretRef, VaultSource};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::fetch::tests::FakeFetch;
use crate::fetch::{SecretError, Secrets, TileQuery, Unusable, credential_state, credential_value, fetch_tile, paths};

fn tile(kind: WidgetKind, f: impl FnOnce(&mut WallpaperWidget)) -> WallpaperWidget {
    let mut w = WallpaperWidget { kind, url: "https://sys.example.internal".into(), ..WallpaperWidget::default() };
    f(&mut w);
    w
}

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

fn first_request(w: &WallpaperWidget, body: &str, secrets: &dyn Secrets) -> (bool, Vec<(&'static str, String)>) {
    let q = TileQuery::of(w).unwrap();
    let url = format!("https://sys.example.internal{}", paths(&q)[0].0);
    let fetch = FakeFetch::with(&[(&url, 200, body)]);
    let ok = fetch_tile(&q, &fetch, secrets).is_ok();
    let seen = fetch.seen.lock().unwrap();
    (ok, seen.first().map(|r| r.headers.clone()).unwrap_or_default())
}

/// P9v18-N1: the written half itself is required too (a missing `vault:` password names its own
/// entry, not the standard user), and a user of white space only counts as empty.
#[test]
fn n1_written_half_and_blank_user() {
    // Standard user present, written `vault:` password missing: its own entry is named.
    let w = tile(WidgetKind::BackupUi, |w| {
        w.password = Some(SecretRef::parse("vault:apps/server/backup-ui/api-reader#PASSWORD").unwrap());
    });
    let q = TileQuery::of(&w).unwrap();
    let fetch = FakeFetch::default();
    let e = fetch_tile(&q, &fetch, &Store(&["apps/server/backup-ui/api-tessera/USERNAME"])).unwrap_err();
    assert_eq!(e.entry.unwrap().target(), "apps/server/backup-ui/api-reader/PASSWORD");
    assert!(fetch.seen.lock().unwrap().is_empty());

    // A user of white space only is no written user: both halves are optional standards.
    let w = tile(WidgetKind::CrontabUi, |w| w.username = "   ".into());
    let auth = tile_auth(&w);
    let Authorization::Basic { user: BasicUser::Entry(user), password } = &auth.authorization else {
        panic!("{auth:?}")
    };
    assert!(auth.may_skip(user) && auth.may_skip(password));
    let (ok, headers) = first_request(&w, "[]", &Store(&[]));
    assert!(ok && !headers.iter().any(|(k, _)| *k == "Authorization"));

    // Both written: no standard is read at all, nothing to skip.
    let w = tile(WidgetKind::CrontabUi, |w| {
        w.username = "me".into();
        w.password = Some(SecretRef::parse("credman:cron-pass").unwrap());
    });
    let (ok, headers) = first_request(&w, "[]", &Store(&["cron-pass"]));
    assert!(ok);
    let pair = "me:value-of-cron-pass";
    assert!(headers.contains(&("Authorization", format!("Basic {}", crate::fetch::base64(pair.as_bytes())))));

    // A written token on a basic kind: the halves do not matter, a missing written token fails.
    let w = tile(WidgetKind::BackupUi, |w| {
        w.username = "me".into();
        w.token = Some(SecretRef::parse("credman:bu-token").unwrap());
    });
    assert!(matches!(tile_auth(&w).authorization, Authorization::Bearer(_)));
    assert!(fetch_tile(&TileQuery::of(&w).unwrap(), &FakeFetch::default(), &Store(&[])).is_err());

    // Gatus (bearer standard) is unaffected by a stray written username.
    let w = tile(WidgetKind::Gatus, |w| w.username = "me".into());
    let auth = tile_auth(&w);
    if let Authorization::Bearer(token) = &auth.authorization {
        assert!(auth.may_skip(token), "gatus' optional token stays optional");
    }
}

/// Observation (no finding): both halves empty, only the standard user exists: the tile asks
/// without authentication and names nothing (the password's standard is optional).
#[test]
fn observation_one_standard_half_present() {
    let w = tile(WidgetKind::BackupUi, |_| {});
    let (ok, headers) = first_request(&w, "{}", &Store(&["apps/server/backup-ui/api-tessera/USERNAME"]));
    assert!(ok);
    assert!(!headers.iter().any(|(k, _)| *k == "Authorization"));
}

/// P9v18-N3: one rule for the tiles and the page. `credential_state` agrees with
/// `credential_value` for every blob, and only blobs a tile cannot send count as missing.
#[test]
fn n3_one_rule_for_tile_and_page() {
    fn utf16(t: &str) -> Vec<u8> {
        t.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }
    let cases: Vec<(Vec<u8>, Result<(), Unusable>)> = vec![
        (Vec::new(), Err(Unusable::Empty)),
        (utf16(""), Err(Unusable::Empty)),
        (utf16("\0\0"), Err(Unusable::Empty)),
        (utf16("\u{a0}\t\r\n"), Err(Unusable::Empty)),
        (b"\r\n\r\n".to_vec(), Err(Unusable::Empty)),
        (b" \0".to_vec(), Err(Unusable::Empty)),
        (utf16("x"), Ok(())),
        (utf16(" x \r\n"), Ok(())),
        (b"token".to_vec(), Ok(())),
        (vec![0xff, 0xfe, 0xfd], Err(Unusable::NotText)),
        // Odd length that is not UTF-8.
        (vec![0x80], Err(Unusable::NotText)),
    ];
    for (blob, expected) in &cases {
        assert_eq!(credential_state(blob), *expected, "{blob:?}");
        assert_eq!(credential_value(blob).map(|_| ()), *expected, "{blob:?}");
    }
    assert_eq!(credential_value(&utf16("token\r\n")).as_deref(), Ok("token"));
}

/// P9v18-N4: one uniform long text (English), naming entry and Vault field.
#[test]
fn n4_the_long_text_names_entry_and_source() {
    let s = VaultSource::new("apps", "server/komodo/api-tessera", "API_SECRET").unwrap();
    let t = missing_entry_text(&s);
    assert!(t.starts_with("The entry \"apps/server/komodo/api-tessera/API_SECRET\" is missing"));
    assert!(t.contains("(apps/server/komodo/api-tessera#API_SECRET)"));
    assert!(t.ends_with("Settings › Credentials."));
    let w = tile(WidgetKind::Komodo, |_| {});
    let e = fetch_tile(
        &TileQuery::of(&w).unwrap(),
        &FakeFetch::default(),
        &Store(&["apps/server/komodo/api-tessera/API_KEY"]),
    )
    .unwrap_err();
    assert_eq!(e.detail, t);
}

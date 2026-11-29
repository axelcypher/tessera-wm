//! Reviewer-Tests Phase 9 (Nachtrag Zugangsdaten), Versuch 21, übernommen aus
//! `review-tests/tessera-phase-9-attempt-21/homelab_review_p9a21.rs` (schließt P9v21-N2: der
//! Host-Rückfall läuft durch den Leser). Geprüfter Stand: 9c3b2cc. Nur Attrappen, kein Tresor,
//! kein Vault.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use tessera_config::Config;
use tessera_config::credentials::{conflicts, needed, standard_name, tile_auth};
use tessera_config::secret::{SecretRef, SecretRefError};
use tessera_config::widget::{WallpaperWidget, WidgetKind};

use crate::fetch::tests::FakeFetch;
use crate::fetch::{ErrorKind, Lookup, SecretError, Secrets, TileQuery, fetch_tile, lookup};

#[derive(Default)]
struct Recording {
    asked: Mutex<Vec<String>>,
    missing: bool,
}

impl Secrets for Recording {
    fn read(&self, reference: &SecretRef) -> Result<String, SecretError> {
        match lookup(reference) {
            Lookup::Entry(name) => {
                self.asked.lock().unwrap().push(name.clone());
                if self.missing { Err(SecretError::Missing(format!("no credential '{name}'"))) } else { Ok("v".into()) }
            }
            Lookup::Env(_) => Ok("v".into()),
            Lookup::Invalid(e) => Err(SecretError::Unreadable(e.to_string())),
        }
    }
}

fn k8s(name: &str, url: &str) -> WallpaperWidget {
    WallpaperWidget { kind: WidgetKind::Kubernetes, name: name.into(), url: url.into(), ..WallpaperWidget::default() }
}

fn config_of(ws: &[WallpaperWidget]) -> Config {
    let mut c = Config::default();
    c.wallpaper.enabled = true;
    c.wallpaper.widgets = ws.to_vec();
    c
}

fn targets(c: &Config) -> Vec<String> {
    needed(c, false).into_iter().filter(|n| !n.is_update_token()).map(|n| n.target).collect()
}

/// Abgleich über den Leser: Eine Kachel ohne Namen fragt genau den Eintrag ihres Hosts an, und
/// genau der steht in der App-Liste; fehlt er, nennt der Fehler ihn samt Vault-Quelle.
#[test]
fn ohne_namen_liest_der_leser_den_gelisteten_eintrag_des_hosts() {
    for (url, want) in [
        ("https://k3s-a.example.internal:6443", "apps/server/k3s-a/api-tessera/TOKEN"),
        ("https://k3s-b.example.internal/api", "apps/server/k3s-b/api-tessera/TOKEN"),
        ("https://localhost:6443", "apps/server/localhost/api-tessera/TOKEN"),
    ] {
        let w = k8s("", url);
        let q = TileQuery::of(&w).unwrap_or_else(|| panic!("{url}"));
        let store = Recording::default();
        let _ = fetch_tile(&q, &FakeFetch::default(), &store);
        assert_eq!(*store.asked.lock().unwrap(), [want.to_owned()], "{url}");
        assert_eq!(targets(&config_of(std::slice::from_ref(&w))), [want.to_owned()], "{url}");
        let missing = Recording { missing: true, ..Recording::default() };
        let e = fetch_tile(&q, &FakeFetch::default(), &missing).expect_err(url);
        assert_eq!(e.kind, ErrorKind::Credential, "{url}");
        assert_eq!(e.entry.as_ref().map(tessera_config::secret::VaultSource::target).as_deref(), Some(want), "{url}");
    }
}

/// IP-Adressen (v4, v6), leerer Host und ein Host, der kein Pfadsegment ist: kein Standard,
/// nichts gelesen, nichts gelistet.
#[test]
fn ohne_namen_und_ohne_hostnamen_kein_standard() {
    for url in
        ["https://192.0.2.10:6443", "https://[2001:db8::1]:6443", "https://:6443", "", "https://kü.example.internal"]
    {
        let w = k8s("", url);
        assert!(tile_auth(&w).credentials().is_empty(), "{url}");
        assert!(targets(&config_of(&[w])).is_empty(), "{url}");
    }
    // `standard_name` für einen Host mit Umlaut: der Name entsteht, `default_source` verwirft ihn.
    assert_eq!(standard_name(&k8s("", "https://kü.example.internal")), "kü");
}

/// Ein Name, der kein Pfadsegment ist, fällt nicht auf den Host zurück (wie die Spezifikation).
#[test]
fn ungueltiger_name_faellt_nicht_auf_den_host_zurueck() {
    let w = k8s("my cluster", "https://k3s.example.internal");
    assert!(tile_auth(&w).credentials().is_empty());
    let w = k8s("   ", "https://k3s.example.internal");
    assert_eq!(standard_name(&w), "k3s");
}

/// Zwei Kacheln ohne Namen mit gleichem erstem Host-Teil teilen sich einen Eintrag (kein
/// Konflikt); ein Host in Großbuchstaben neben einem Namen in Kleinbuchstaben ist ein Konflikt
/// (gleicher Tresor-Name ohne Groß/Klein, andere Vault-Quelle) und wird nicht gelistet.
#[test]
fn hostnamen_mit_app_liste_und_konflikten() {
    let c = config_of(&[k8s("", "https://k3s.a.example.internal"), k8s("", "https://k3s.b.example.internal")]);
    assert!(conflicts(&c).is_empty());
    let n = needed(&c, false);
    let k = n.iter().find(|n| n.target == "apps/server/k3s/api-tessera/TOKEN").unwrap();
    assert_eq!(k.purpose, "Kubernetes \"k3s\": token");

    let c = config_of(&[k8s("", "https://K3S.example.internal"), k8s("k3s", "https://k3s.example.internal")]);
    assert_eq!(conflicts(&c).len(), 1, "{:#?}", conflicts(&c));
    assert!(targets(&c).is_empty(), "{:?}", targets(&c));
}

/// Neue Fehlervariante: in der Konfigurationsprüfung, im Leser (unlesbar statt still ein Eintrag)
/// und nie als Name in der App-Liste.
#[test]
fn credman_apps_ist_ueberall_ein_fehler() {
    let r = SecretRef::lenient("credman:apps/server/argocd/api-tessera#TOKEN");
    assert_eq!(r.error(), Some(SecretRefError::CredManApps));
    let mut w = WallpaperWidget {
        kind: WidgetKind::ArgoCd,
        url: "https://argocd.example.internal".into(),
        ..WallpaperWidget::default()
    };
    w.token = Some(r);
    // Der geschriebene (ungültige) Wert ersetzt den Standard: nichts gelistet.
    assert!(targets(&config_of(&[w.clone()])).is_empty());
    let q = TileQuery::of(&w).unwrap();
    let store = Recording::default();
    let e = fetch_tile(&q, &FakeFetch::default(), &store).expect_err("invalid");
    assert!(store.asked.lock().unwrap().is_empty());
    assert!(format!("{e:?}").contains("vault:apps/<path>#<FIELD>"), "{e:?}");
    let text = "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"argocd\"\n\
                url = \"https://argocd.example.internal\"\ntoken = \"credman:Apps/server/argocd/api-tessera/TOKEN\"\n";
    let c = tessera_config::parse_str(text, "review").unwrap();
    let report = tessera_config::validate(&c);
    let shown = format!("{report:?}");
    assert!(shown.contains("widgets[0].token") && shown.contains("apps/<path>/<FIELD>"), "{shown}");
}

/// Beobachtung: Eine Adresse mit Zugangsdaten (`user@host`) zeichnet keine Kachel; ob ihr
/// Host-Eintrag trotzdem in der App-Liste steht, hält dieser Test fest.
#[test]
fn adresse_mit_userinfo() {
    let w = k8s("", "https://user@k3s-b.example.internal/api");
    assert!(TileQuery::of(&w).is_none());
    assert_eq!(targets(&config_of(&[w])), ["apps/server/k3s-b/api-tessera/TOKEN".to_owned()]);
}

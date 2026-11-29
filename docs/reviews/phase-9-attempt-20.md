# Phase 9 – Wallpaper-Widgets (Nachtrag: Zugangsdaten der Kacheln), Versuch 20
**Note: 9.2 / 10** — BESTANDEN (Schwelle 8.5) · Schulnote 1,3

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln: „Zugangsdaten der Kacheln“, also Platzhalter mit Vault-Quelle, `credman:`-Namen nach der Namensregel und Abgleichstest), Versuch 20
- **Geprüfter Commit:** `9218f24` („feat: Zugangsdaten-Regel, Platzhalter mit Vault-Quelle, credman-Namen nach der Namensregel und Abgleichstest“). Geprüft als `git diff 08a37bf..9218f24` in einem eigenen Worktree (detached).
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Maßstab:** Spezifikation „Zugangsdaten der Latinum-Apps“, Abschnitte „Namensregel im Tresor“, „Verweise in den Apps“ (mit der Ergänzung vom 29.11. nachmittags), „Einstellungsbereich ‚Zugangsdaten‘“, „Standardpfade › Tessera / Alle Apps“ und „Abgleichstest“. Kriterien und Gewichte wie in den Versuchen 18 und 19.
- **Eigene Tests:** `review-tests/tessera-phase-9-attempt-20/homelab_review_p9a20.rs` (10 Tests, Inhalt unten). Produktcode nicht geändert.

## Zusammenfassung

`9218f24` setzt die drei Punkte der gemeinsamen Spezifikation um:

1. **Platzhalter:** `credentials::empty_field_source` ersetzt `standard_target` und liefert die `VaultSource`. Der Kachel-Editor zeigt deshalb `Default: apps/server/argocd/api-tessera#TOKEN` (`VaultSource::display`). Die Übersicht System › Credentials ist unverändert und zeigt weiter Tresor-Name und Quelle. Das gilt auch für den Benutzer bei Basic und für den Cluster mit Namen (mein Test).
2. **`credman:` nach der Namensregel:**
   - `VaultSource::from_rule_target` erkennt `apps/<pfad>/<FELD>`. Bedingungen: erstes Segment genau `apps`, mindestens drei Segmente, gültig für `VaultSource::new` und ein exakter Rückweg `target() == name`.
   - `Credential::written` macht aus einem solchen Namen den `vault:`-Verweis. Damit landet er in `needed()`, im fehlenden Fall in `TileError::missing` und bei Konflikten in `uses_by_target`.
   - `as_read` behandelt einen Namen, der genau dem Standard-Eintrag des Felds entspricht, als leeres Feld. Das geschieht vor `tile_auth`, so gelten dieselbe Reihenfolge und dasselbe `may_skip` wie beim leeren Feld.
   - Andere `credman:`-Namen und `env:` bleiben unverändert und stehen nicht in der Liste.
3. **Abgleichstest** (`crates/homelab/src/app_list_match.rs`):
   - Er geht über den echten Leser: `TileQuery::of` → `fetch_tile` → `auth_headers` → `Secrets::read`. Ein aufzeichnender Tresor bildet die Eintragsnamen über `fetch::lookup`. Das ist dieselbe Abbildung, die `SystemSecrets` unter Windows jetzt nutzt.
   - Er vergleicht in beide Richtungen mit `needed()`, und zwar für jede Art in `DEFAULTS` und jeden Schlüssel in vier Varianten.
   - Dazu kommen das Update-Token und die benannten Ausnahmen.

Mit fünf Mutationen habe ich geprüft, dass der Test bei einer Abweichung wirklich fehlschlägt (siehe „Geprüft“). Unter Windows ändert sich am Lesen nichts: `lookup` ist eine Eins-zu-eins-Abbildung des früheren `match`. Ein umgedeuteter `credman:`-Name liest wegen des exakten Rückwegs genau denselben Eintrag wie vorher.

Neu sind zwei niedrige Befunde. Der Abgleichstest deckt nur die Schlüssel aus `DEFAULTS` ab (N1). Die Doku nennt die Regel nur am Feld `token` (N2). Dazu kommen drei Hinweise ohne Abzug.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (mit Sicherheit) | 35 % | 9.3 | **Positiv:**<br>• **Namensprüfung:** streng und sauber. `Apps/…`, `apps/TOKEN`, führender oder abschließender `/`, leere Segmente, `..`, `data/` am Pfadanfang, Leerzeichen, Umlaute, mehr als 8 Pfadsegmente und Felder über 64 Zeichen werden alle abgelehnt (Test in `secret.rs`).<br>• **Schreibweise:** Präfix in anderer Schreibweise und Leerraum (`"  CredMan:  apps/… "`) ändern nichts.<br>• **Exakter Standard:** „Genau der Standard“ heißt exakte Gleichheit der `VaultSource`. Eine Groß/Klein-Variante ist ein eigener Verweis.<br>• **Halbes Basic:** Bleibt richtig. Ein Passwort als `credman:`-Standard neben einem geschriebenen Benutzer ist weiterhin Pflicht. Sind beide Hälften Standard, ist es optional (mein Test).<br>• **Optionale Arten:** Bei gatus darf ein als `credman:` geschriebener Standard fehlen wie das leere Feld. Ein anderer Name nach der Regel ist Pflicht und nennt seinen eigenen Eintrag samt Vault-Quelle.<br>• **Update-Token:** Kein Name nach der Regel kann den Eintrag des Update-Tokens treffen, weil er mit `apps/` beginnen muss. `credman:latinum/github/releases` bleibt von Hand gepflegt und ist weder gelistet noch ein Konflikt. Ein Name nach der Regel für das Vault-Feld des Tokens ist ein eigener Eintrag ohne Konflikt (mein Test).<br>• **Konflikte:** `vault:` und `credman:` für dasselbe Feld ergeben eine Zeile mit beiden Zwecken. Ein `credman:`-Name und ein `vault:`-Verweis, die sich nur in Groß/Klein unterscheiden, sind ein Konflikt an beiden Feldern.<br>• **Sicherheit:** Fehlertexte und Liste enthalten nur Namen und Quellen, nie Werte (geprüft). Kein neues `unsafe`, kein `unwrap`/`expect` außerhalb von Tests. `SecretRefError` ist `Copy`, `*e` ist also korrekt (Windows-Clippy ist sauber).<br><br>**Abzug:** keiner im Code. Die Hinweise H1 und H2 sind Verhaltensänderungen nach dem Wortlaut der Spezifikation (siehe unten). |
| Feature-Vollständigkeit | 20 % | 9.2 | Alle drei Punkte sind umgesetzt: Platzhalter nach dem Wortlaut, Übersicht unverändert, `credman:`-Regel mit allen Folgen der Spezifikation, Abgleichstest über den Leser mit benannten Ausnahmen. **Abzug:** Laut Spezifikation soll der Test „jedes Zugangsfeld jeder Integration“ prüfen. Felder ohne Standard prüft er aber nicht: `token` bei glances sowie bei backup-ui, crontab-ui und komodo hinter einem Proxy (N1). Das Verhalten dort ist richtig (mein Test). |
| Testqualität & Abdeckung | 15 % | 9.0 | **Stark:** Der Abgleichstest wächst mit `DEFAULTS` mit, prüft die Gesamtzahl der Fälle und deckt beide Richtungen ab (gelesen ⇒ gelistet, gelistet ⇒ gelesen). Er prüft auch den Text bei fehlendem Eintrag beziehungsweise `may_skip`. Mutationen M1 bis M5 schlagen fehl. Dazu kommen der Grenzfalltest von `from_rule_target` und die angepassten UI-Tests (die alte Form `…/TOKEN` ist ausdrücklich ausgeschlossen).<br><br>**Schwächen:**<br>• Lücke N1.<br>• Der Test zum Update-Token vergleicht `update::CREDENTIAL` mit `UPDATE_TOKEN_TARGET`, das als genau diese Konstante definiert ist (`credentials.rs:62`). Der Name ist damit trivial gleich, nur die Quelle wird wirklich geprüft. Der eigentliche Leser (`daemon/src/win/update.rs:203`) läuft auf Linux nicht.<br>• Der Ausnahmetest vergleicht das Gefragte mit `lookup(&reference)`, also mit sich selbst. Mutation M6 (von Hand gepflegte Namen klein geschrieben) bleibt deshalb unentdeckt. Für Einträge außerhalb der Liste ist das hinnehmbar. |
| Performance / geringe Last | 10 % | 9.4 | `as_read` klont das Widget nur, wenn ein Feld den Standard nennt (`Cow`). `from_rule_target` wird nur bei `credman:` aufgerufen und kostet ein paar Zeichenkettenschnitte. `lookup` alloziert dieselbe Zeichenkette wie vorher. Alles läuft nur beim Abruf oder beim Aufbau der Liste, nicht im Takt. |
| Codequalität | 10 % | 9.1 | Die Umdeutung sitzt an einer Stelle (`Credential::written` und `as_read`), und Leser, Liste, Konflikte und Platzhalter folgen ihr automatisch. `lookup` ist die einzige Abbildung, die der Windows-Tresor und der Test teilen. Die Rustdoc-Kommentare sind genau. **Klein:** Die vier Schlüssel stehen jetzt an drei Stellen von Hand (`as_read`, `empty_field_source`, `set` im Test). Ein neuer Schlüssel muss überall nachgezogen werden. Der Test fängt das nur für `set` ab (`panic!` bei unbekanntem Schlüssel). |
| Dokumentation | 10 % | 9.0 | `wallpapers.md` hat Verweistabelle, App-Liste, Konflikte und Fehlertexte. Nachgezogen sind auch `settings.md` (Platzhalter, Übersicht), die Hilfe im Editor, die Modul-Doku von `credentials.rs` und `secret.rs` sowie der CHANGELOG. **Abzug:** `configuration.md` nennt die Regel nur in der Zeile `token`, nicht bei `password` und `api_key`/`api_secret`. Die Schema-Beschreibungen (Rustdoc der Felder in `widget.rs` und Beschreibung von `SecretRef`) erwähnen sie gar nicht (N2). |

**Rechnung:**
0.35 × 9.3 + 0.20 × 9.2 + 0.15 × 9.0 + 0.10 × 9.4 + 0.10 × 9.1 + 0.10 × 9.0
= 3.255 + 1.840 + 1.350 + 0.940 + 0.910 + 0.900 = **9.195 ≈ 9.2** (kaufmännisch gerundet)

**Schulnote: 1,3 (sehr gut).** Die Regel ist eng, exakt und an einer Stelle umgesetzt. Leser und App-Liste können nicht auseinanderlaufen, und der neue Test fällt bei einer Abweichung nachweislich auf. Unter Windows liest Tessera dieselben Einträge wie vorher. Abzüge gibt es nur für die Abdeckung der Felder ohne Standard und für zwei Doku-Stellen.

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v19-N1 (Niedrig) | **behoben** (vor diesem Commit, laut `docs/reviews/README.md`). Der Fix-Code ist nicht Gegenstand dieses Diffs. | Der übernommene Test `crates/settings/src/ui/review_p9a19_ui.rs::enter_stores` prüft die Behebung und ist grün (Lauf von `tessera-settings` in diesem Versuch). `credentials_page.rs` ist in `9218f24` unverändert. |
| P9v18-N1 bis N5 (Niedrig) | behoben (Versuch 19), weiter grün | `review_p9a18.rs` und `review_p9a19.rs` laufen grün mit. `tile_auth`/`may_skip` verhalten sich durch `as_read` für geschriebene Felder unverändert (meine Tests zum halben Basic). |
| P9v17-N2 (Niedrig) | nicht betroffen, offen | `crates/homelab/src/layout.rs` ist unverändert. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
- `cargo clippy -p tessera-homelab -p tessera-config -p tessera-settings --all-targets --target x86_64-pc-windows-gnu -- -D warnings`: sauber (darunter `win.rs` mit `lookup`).
- `cargo test -p tessera-config -p tessera-homelab -p tessera-settings`: alle grün.
  - Unit-Tests: `tessera-config` 324, `tessera-homelab` 51 (mit den 3 neuen Abgleichstests), `tessera-settings` 479 (1 ignoriert, wie vorher).
  - Integrationstests alle grün (`review_p2v3` 3 ignoriert, wie vorher). `large_file_costs` lief diesmal grün.
  - Wegen vollem Datenträger lief der Build mit `CARGO_TARGET_DIR=/home/user/windowmanager/target`. Am Quellstand ändert das nichts.
- **Mutationen am Abgleichstest** (je einzeln, danach zurückgesetzt, der Worktree ist sauber):
  - M1: `lookup` bildet `vault:` auf `display()` statt `target()` ab → **schlägt fehl** (`app_list_match.rs:162`).
  - M2: `Credential::written` deutet `credman:` nicht mehr um → **schlägt fehl** (`:161`, keine Vault-Quelle).
  - M3: Der Leser fragt für `api_secret` einen anderen Eintrag an → **schlägt fehl** (`:161`).
  - M4: `as_read` ist abgeschaltet (Standardname zählt nicht als leer) → **schlägt fehl** (`:199`).
  - M5: `needed()` listet bei geschriebenen Feldern den Tabellen-Standard → **schlägt fehl** (`:244` und Haupttest).
  - M6: Der Leser schreibt von Hand gepflegte `credman:`-Namen klein → bleibt grün. Erwartbar, weil diese Namen außerhalb der Liste liegen (siehe Testqualität).
- **Von Hand nachvollzogen:**
  - `SystemSecrets::read` vorher und nachher: gleiche Fälle, gleiche Fehlerarten.
  - `from_rule_target` mit Rückweg: der gelesene Eintrag ist bytegleich zum geschriebenen Namen.
  - Konflikterkennung: über `uses_by_target` auch für umgedeutete Namen; der Konflikt mit dem Update-Token ist für Namen nach der Regel unerreichbar.
  - Commit-Nachricht und Diff enthalten keine Modellnamen.
- **Eigene Tests** (`review-tests/tessera-phase-9-attempt-20/homelab_review_p9a20.rs`): vorübergehend als `crates/homelab/src/review_p9a20.rs` mit `#[cfg(test)] mod review_p9a20;` in `lib.rs` eingehängt, danach entfernt. **10 grün**, `cargo fmt` und Clippy (`--lib --tests -D warnings`) sauber.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v20-N1 | Niedrig | `crates/homelab/src/app_list_match.rs:180-182` (auch Modul-Doku `:8-11`) | Der Abgleichstest läuft nur über die Schlüssel aus `DEFAULTS`. Zugangsfelder ohne Standard prüft er weder als `vault:`-Verweis noch als `credman:`-Name nach der Regel: `token` bei glances sowie `token` bei backup-ui, crontab-ui und komodo hinter einem Proxy. Die Spezifikation verlangt „jedes Zugangsfeld jeder Integration“. Das Verhalten ist richtig (gelistet, gelesen, fehlender Eintrag mit Quelle; mein Test `fields_without_a_standard_are_listed_as_read`). Ein späterer Fehler genau in diesem Zweig fiele aber nicht auf. Vorschlag: zusätzlich über alle Kachelarten und alle Zugangsschlüssel laufen, die die Art liest (`token` immer, `password` mit `username`, `api_key`/`api_secret` bei komodo), jeweils mit den Varianten `vault:` und `credman:` nach der Regel. Meinen Test übernehmen. |
| P9v20-N2 | Niedrig | `docs/configuration.md:1599-1600`, `crates/config/src/widget.rs:661-684` (erzeugt `schema/tessera.schema.json:3876, 3887, 4044, 4124`), `crates/config/src/secret.rs:160-165` (Schema-Beschreibung von `SecretRef`, `schema/tessera.schema.json:3100`) | Die Regel „`credman:apps/<pfad>/<FELD>` gilt als `vault:apps/<pfad>#<FELD>`“ steht in `configuration.md` nur in der Zeile `token`. Bei `password` und `api_key`/`api_secret` fehlt sie. In den Schema-Beschreibungen, also der Hover-Hilfe im Editor, fehlt sie ganz. Dort steht weiter nur „a generic credential of the Windows Credential Manager“. Inhaltlich ist das nicht falsch, aber unvollständig an genau der Stelle, an der man den Namen tippt. Vorschlag: denselben Halbsatz in die beiden Zeilen und die vier Feld-Kommentare übernehmen, danach das Schema mit `TESSERA_BLESS=1 cargo test -p tessera-config` neu erzeugen. |

**Hinweise ohne Abzug:**

- **H1 – Groß/Klein-Variante des Standards:** `credman:apps/server/argocd/api-tessera/token` ist nicht „genau“ der Standard. Er gilt als Verweis auf das Vault-Feld `token`, das es in Vault meist nicht gibt. Neben einer Kachel, die den Standard liest, entsteht ein Konflikt an beiden Feldern (Fehler der Prüfung), und der Standard-Eintrag fällt aus der Liste. Vor `9218f24` war diese Konfiguration fehlerfrei. Das folgt dem Wortlaut der Spezifikation („Konflikte wie bei `vault:`“) und ist in `wallpapers.md` beschrieben. Eine Fehlermeldung ist hier ohnehin besser als ein still nicht gefüllter Eintrag. Die Kacheln sind noch unveröffentlicht (`[Unreleased]`), es gibt also keinen Migrationsfall. Beleg: `observation_a_case_variant_of_the_standard_conflicts_with_it`.
- **H2 – Standard-Token gegen geschriebenes Basic:** Ein `token`, der den Standard-Eintrag nennt, zählt als leer. Stehen daneben `username` und `password`, sendet die Kachel Basic statt wie vorher Bearer. Das ist folgerichtig nach „gilt als leer“, und die Konfiguration ist ohnehin widersprüchlich. Ebenso darf bei gatus ein als `credman:` geschriebener Standard jetzt fehlen. Beleg: `observation_a_standard_token_yields_to_written_basic`, `an_optional_standard_written_as_credman_may_be_missing`.
- **H3 – Namen, die die Spezifikation wörtlich zuließe:** Die Implementierung lässt nur Namen zu, die auch eine gültige `VaultSource` ergeben. `apps/data/x/TOKEN`, mehr als 8 Pfadsegmente und Felder über 64 Zeichen fallen deshalb unter „von Hand gepflegt“, obwohl die Spezifikation wörtlich nur „erstes Segment `apps`, mindestens drei Segmente, Zeichensatz“ verlangt. Bei einem fehlenden Eintrag zeigt die Kachel dann „credential missing“ statt des einheitlichen Texts. Das ist vertretbar, weil solche Einträge die Regeln der App-Liste ohnehin nicht bestehen. `wallpapers.md` sagt das („the parts valid as for `vault:`“).

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v20-N1 (Abgleichstest auf Felder ohne Standard erweitern, Review-Test übernehmen) und P9v20-N2 (Doku- und Schema-Texte zu `password`, `api_key`/`api_secret` und `SecretRef`).

## Nicht ausgeführt

- **Windows-Laufzeit:** `SystemSecrets` mit `lookup` gegen den echten Tresor. Nur für `x86_64-pc-windows-gnu` gebaut und mit Clippy geprüft. Die Abbildung ist eins zu eins nachvollzogen.
- **Echter Tresor, Vault und Castellan:** nicht berührt, nach Vorgabe. Alle Tests nutzen Fakes.
- **Darstellung des Platzhalters unter Windows:** nur über die UI-Tests (`tile_editor.rs`) geprüft.

## Anhang: Inhalt von `review-tests/tessera-phase-9-attempt-20/homelab_review_p9a20.rs`

```rust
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
```

---
*Hinweis an den Auftraggeber (nicht Teil des Berichts):*
- Der Worktree `/tmp/claude-0/review-tessera-9218f24` ist entfernt. Eine Kopie der Testdatei liegt unter `/tmp/claude-0/-home-user/bdb3db1e-1f50-51f3-94b6-b882ab1322cb/scratchpad/homelab_review_p9a20.rs`.
- Der Datenträger war voll (nur noch wenige MB frei). Deshalb liefen Build und Tests mit `CARGO_TARGET_DIR=/home/user/windowmanager/target` statt in einem eigenen Zielordner.
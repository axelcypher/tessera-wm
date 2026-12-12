# Phase 9 – Wallpaper-Widgets (Nachtrag: Zugangsdaten aus Standardpfaden), Versuch 18
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5) · Schulnote 1,7

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln: „Zugangsdaten aus Standardpfaden“), Versuch 18
- **Geprüfter Commit:** `4fe0f3f` („feat: Zugangsdaten aus Standardpfaden und App-Liste für
  Castellan“), geprüft als `git diff ecb2b19 4fe0f3f` in einem eigenen Worktree
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Maßstab:** Spezifikation „Zugangsdaten der Latinum-Apps“ (Stand 29.11.2026), Abschnitte
  „Namensregel im Tresor“, „Verweise in den Apps“, „App-Liste (Manifest)“, „Einstellungsbereich
  ‚Zugangsdaten‘“, „Standardpfade › Tessera“ und „Alle Apps“
- **Eigene Tests:** `review-tests/phase-9-attempt-18.rs` (Produktcode nicht geändert)

## Zusammenfassung

`4fe0f3f` stellt die Homelab-Kacheln auf die gemeinsame Regel der Latinum-Apps um:

- **Namensregel und Verweise:** `VaultSource` (`secret.rs`) bildet `<mount>/<pfad>#<FELD>` auf den
  Eintrag `<mount>/<pfad>/<FELD>` ab und lässt nur Werte nach den Regeln der App-Liste zu (ein
  Segment als Mount, 1–8 Pfadsegmente, kein `data/` am Pfadanfang, Feld 1–64 Zeichen, alles aus
  `[A-Za-z0-9_.-]`, nie `.`/`..`, Eintrag höchstens 256 Zeichen). `vault:` ist ein neuer Verweis.
  `credman:` und `env:` bleiben unverändert und stehen nicht in der App-Liste.
- **Standards:** Die Tabelle `DEFAULTS` (`credentials.rs:91-128`) ist die einzige Stelle mit den
  Pfaden. Mein Test vergleicht sie mit einer unabhängig abgeschriebenen Fassung der
  Spezifikation; sie stimmt Zeile für Zeile. `tile_auth` legt die Standards erst beim Abruf an und
  schreibt sie nie in die Datei. Ein geschriebenes Feld gewinnt immer.
- **Fehlende Einträge:** Kubernetes, Argo CD und Komodo melden einen fehlenden Standard mit dem
  einheitlichen Text und senden nichts. Gatus, backup-ui und crontab-ui fragen ohne Anmeldung und
  ohne Fehler. Die Kachel zeigt kurz *Eintrag „…“ fehlt*, `tesserac fx status` den langen Text
  auf Englisch. `SecretError` trennt „fehlt“ (auch leer) von „nicht lesbar“; nur „fehlt“ darf bei
  optionalen Standards übergangen werden.
- **App-Liste:** `needed`/`app_list`/`write_app_list` bauen genau die gelesenen Einträge
  eingeschalteter Kacheln plus Update-Token. Die Liste ist ordinal sortiert und ohne
  Groß/Klein-Dubletten, gekürzt wird vom Ende, das Update-Token bleibt immer. Geschrieben wird
  atomar (temporäre Datei `tessera.json.<pid>.tmp`, dann Umbenennen, ein zweiter Versuch nach
  250 ms) und nur bei geändertem Inhalt. Der Daemon schreibt beim Start und nach jeder
  angewendeten Konfiguration, auf einem eigenen Thread, und protokolliert Fehler nur.
- **Konflikte:** Namen, die sich nur in Groß/Klein unterscheiden, und ein Feld, das den Namen des
  Update-Tokens trifft, sind ein Fehler der Konfigurationsprüfung an jedem beteiligten Feld. Sie
  stehen nicht in der Liste.
- **Einstellungen:** Die neue Seite System › Credentials zeigt die Liste mit Zweck, Name
  (Monospace), Vault-Quelle (gedämpft) und „Present“/„Missing“. „Store value…“ öffnet eine
  maskierte Eingabe und schreibt mit `CredWriteW` den Benutzer `latinum` und den Wert als
  UTF-16LE. Der Name wird im schreibenden Code (`credentials::store`, auf dem Worker) gegen die
  Liste der gespeicherten Datei geprüft. Leere Felder im Kachel-Editor zeigen „Default: …“.
- **Update-Token:** Der `cmdkey`-Hinweis nennt jetzt `/user:latinum`, und alle Meldungen nennen
  die Vault-Quelle `apps/extern/github/latinum-releases-read#TOKEN`.

Neu sind nur niedrige Befunde (N1 bis N5). Am schwersten wiegt N1: Ein geschriebenes Passwort
fällt still weg, wenn der Standard-Benutzer fehlt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (mit Sicherheit) | 35 % | 9.0 | **Positiv:** Standardtabelle, Namensregel, `vault:`-Parsing und die Regeln der App-Liste sind vollständig umgesetzt. Mein Parser-Test prüft unbekannte Felder (ignoriert), `format` 2, BOM, > 64 KB, 129 Einträge, unsortiert, doppelt ohne Groß/Klein, `target` ≠ Feld, `data/` am Anfang und ein gefälschtes Update-Token mit fremder Quelle: Alle werden abgelehnt. Die erzeugte Datei besteht ihren eigenen Parser. Groß vor Klein (`Alpha2`, `Zeta` vor `alpha`). Gekürzt wird vom Ende, das Update-Token bleibt, das Ergebnis ist ≤ 128 Einträge und ≤ 64 KB. Konflikte stehen an jedem Feld, eine ausgeschaltete Kachel hat keinen. Geschrieben wird nur bei Änderung: Der Manager vergleicht mit dem zuletzt übergebenen Inhalt, `write_app_list` mit der Datei (mtime bleibt). Keine Restdatei, der Ordner wird angelegt. Werte stehen nie in `Debug`, Fehlern, Status oder UI: `SecretValue` ist maskiert und wird beim Drop überschrieben, `TileAuth` enthält nur Verweise. Alle neuen `unsafe`-Blöcke (`CredReadW`/`CredFree`, `CredWriteW`, `GetUserDefaultUILanguage`) haben `// SAFETY:`, kein `unwrap`/`expect` außerhalb von Tests. „Store value…“ schreibt nur exakt gelistete Namen; die Prüfung liegt im schreibenden Code, nicht nur in der Oberfläche. Bestehende `credman:`/`env:`-Konfigurationen gehen unverändert. **Abzüge:** Ein geschriebenes `vault:`-Passwort bei backup-ui/crontab-ui fällt still weg, wenn der Standard-Benutzer fehlt (N1). Ein fehlgeschlagener Schreibversuch wird bis zur nächsten Änderung nicht wiederholt (N2). Die Seite meldet einen leeren Eintrag als „Present“, die Kachel behandelt ihn als fehlend (N3). |
| Feature-Vollständigkeit | 20 % | 9.1 | Alles aus den Abschnitten der Spezifikation ist da: Standardpfade an einer Stelle, `vault:`, App-Liste mit allen Regeln, Update-Token als einzige Ausnahme, Einstellungsbereich mit Einleitung im Wortlaut, Zuständen, maskiertem „Store value…“, „Check again“ (auch beim Öffnen, nach dem Speichern eines Werts und der Datei) und dem Platzhalter „Default: …“. Der lange Text bei fehlendem Eintrag liegt aber nur auf Englisch im Status. Die deutsche Fassung (`missing_text`) wird nur in Tests aufgerufen; die Kachel zeigt die Kurzform (N4). Die Auslegungen bewerte ich unten; alle sind vertretbar. |
| Testqualität & Abdeckung | 15 % | 9.0 | Sehr gründlich: `credentials/tests.rs` (17 Tests) deckt Tabelle, Update-Token, Auth-Auflösung, Platzhalter, Text, Liste, Ordinalordnung, Konflikte, Format, Ablehnungen, Kürzen und Schreiben ab, einschließlich zweitem Versuch mit fehlschlagendem Umbenennen. Dazu kommen `secret.rs` (Grenzfälle von `vault:`), `validate.rs`, `fetch.rs` (Pflicht/optional je Art, Basic aus Standards, geschriebenes `vault:` ist Pflicht), Daemon (`credential_list`, Manager: Start, Reload, abgelehnte Konfiguration), Einstellungen (Zeilen, nur gelistete Namen, UTF-16LE ohne Zeilenende, Maskierung, Liste aus Datei, Platzhalter). **Lücken:** Die Kombination aus N1 prüft niemand. Die Windows-Pfade (`credential_exists`, `write_credential`, `read_credential` mit `ERROR_NOT_FOUND`) sind ohne Test, auf Linux nicht anders möglich. Meine 12 Tests ergänzen die unabhängige Tabelle, das Parser-Gegenstück und den Befund N1. |
| Performance / geringe Last | 10 % | 9.3 | Die Liste entsteht nur beim Start und bei angewendeten Konfigurationen (höchstens 32 Kacheln, also ≤ 97 Einträge). Der Schreiber ist ein eigener, blockierend wartender Thread und übernimmt nur den neuesten Stand. Der Manager wartet nie auf die Platte. Es gibt keine Abfrage im Takt. Die Einstellungen lesen die Zustände auf dem Worker. |
| Codequalität | 10 % | 9.0 | Klare Trennung: Die Regel liegt UI-unabhängig in `tessera-config`, Homelab, Daemon und Einstellungen sind dünn. `TileAuth`/`Credential` machen die Entscheidung „geschrieben oder Standard, Pflicht oder optional“ an einer Stelle, Renderer und Prüfung nutzen sie gemeinsam. Der Store ist als Trait testbar. **Abzüge:** `TileError::missing_text` ist öffentliche API ohne Aufrufer außerhalb von Tests (N4). Die Zusage „memory is overwritten when dropped“ gilt für `SecretValue`, nicht für die Kopien im Undo-Speicher von egui (N5). |
| Dokumentation | 10 % | 9.0 | `wallpapers.md` erklärt Verweise, Regel, Standardtabelle mit dem Verhalten ohne Eintrag, App-Liste, Konflikte und Vertrauensmodell. `settings.md` hat einen neuen Abschnitt „Credentials“. `installation.md`, `configuration.md`, `daemon.md`, `SECURITY.md`, `README.md`, `CHANGELOG.md` und `HANDOFF.md` sind nachgezogen, das Schema ist aktuell. **Klein:** Die Doku sagt nicht, dass ein geschriebenes Passwort ohne vorhandenen Standard-Benutzer nicht gesendet wird (N1). |

**Rechnung:**
0.35 × 9.0 + 0.20 × 9.1 + 0.15 × 9.0 + 0.10 × 9.3 + 0.10 × 9.0 + 0.10 × 9.0
= 3.150 + 1.820 + 1.350 + 0.930 + 0.900 + 0.900 = **9.05 ≈ 9.1** (kaufmännisch gerundet)

**Schulnote: 1,7 (gut).** Die Spezifikation ist vollständig und sorgfältig umgesetzt,
sicherheitsrelevant sauber (Schreiben nur gelisteter Namen, keine Werte in Ausgaben) und breit
getestet. Für eine glatte 1 fehlen die Ränder: das still wegfallende geschriebene Passwort (N1),
kein Wiederholen nach einem Schreibfehler (N2) und die Uneinigkeit über leere Einträge (N3).
Außerdem ist die Windows-Laufzeit hier nicht prüfbar.

## Bewertung der Auslegungen

| Auslegung | Urteil |
|---|---|
| Einstellungsoberfläche nur Englisch, App-Liste in der Anzeigesprache von Windows | Vertretbar. Die ganze Einstellungsanwendung ist englisch; die Spezifikation nennt „Credentials“ als en-Titel und gibt die en-Einleitung wörtlich vor, die hier genau so steht. Die Sprache der `purpose`-Texte legt die Spezifikation nicht fest; Castellan zeigt sie dem Nutzer, die Anzeigesprache von Windows passt dazu. Die Prüfung beim Speichern vergleicht nur `target`, die Sprache ist dort gleichgültig. |
| Kachel eingeschaltet = `wallpaper.enabled` und `enabled` | Richtig. Nur dann liest die FX-Seite die Kachel. Andere Wege, die Konfiguration zur Laufzeit zu ändern, gibt es im Manager nicht (`self.config` wird nur in `apply` gesetzt). Kleine Unschärfe ohne Folgen: Eine Kachel mit unbrauchbarer `url` oder bei `daemon.start_fx = false` steht in der Liste, obwohl sie nie abgefragt wird. |
| Kubernetes-Standard nur mit `name` aus der Datei | Richtig. `{name}` ist laut Spezifikation der Name der Instanz; der angezeigte Ersatzname „Kubernetes“ wäre ein erfundener Pfad. Ohne brauchbaren Namen warnt die Prüfung mit Begründung, der Editor zeigt „Name the tile to read its default entry“. |
| Leerer Wert gilt als fehlend | Sinnvoll (ein leerer Token ist nie gültig), konsequent in `read_credential` (`win.rs:309-310`). Die Einstellungsseite folgt dem aber nicht (N3). |
| Basic-Auth: geschriebenes Token oder Benutzer+Passwort ersetzt die Standards | Richtig und je Feld folgerichtig: Ein geschriebener Benutzer nimmt das Standard-Passwort, ein geschriebenes Passwort den Standard-Benutzer. Die Schwachstelle ist nur der Fall N1. |
| Komodo ohne `api_key`/`api_secret` ist kein Konfigurationsfehler mehr | Richtig. Leer heißt laut Spezifikation „Standard“; das Fehlen zeigt die Kachel zur Laufzeit mit Name und Quelle an. Die Warnung zu `http://` greift bei Pflicht-Standards weiterhin. |

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v17-N1 (Niedrig) | nicht betroffen, offen | `crates/homelab/src/layout.rs` ist in `4fe0f3f` unverändert. |
| P9v17-N2 (Niedrig, optional) | nicht betroffen, offen | ebenso. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` unverändert. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
- `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`: sauber
  (alle Crates, einschließlich `tessera-settings`, `tessera-daemon`, `tessera-fx`,
  `tessera-homelab`).
- `cargo test` für `tessera-config` (321 + Integrationstests), `tessera-homelab` (32),
  `tessera-fx` (274 + Integrationstests), `tessera-daemon` (296 + weitere), `tessera-cli`,
  `tessera-settings` (474) und `tessera-core` (448): alle grün. Der früher bekannte Fehlschlag
  in `tessera-fx` trat diesmal nicht auf.
- **Generierte Dateien:** Schema (`tessera-config`), `docs/commands.md` (`tessera-core`) und
  `docs/cli.md` (`tessera-cli`) sind aktuell. Die Tests sind ohne `TESSERA_BLESS` grün.
- **Von Hand nachvollzogen:**
  - `rename` ersetzt auf Windows die Zieldatei (`MoveFileExW` mit `REPLACE_EXISTING`).
  - Die temporäre Datei endet nicht auf `.json`, Castellan liest sie also nicht.
  - `ERROR_NOT_FOUND.to_hresult()` ist der Code, den `CredReadW` bei fehlendem Eintrag liefert.
  - `CredWriteW` bekommt `CRED_TYPE_GENERIC`, `CRED_PERSIST_LOCAL_MACHINE` und den Benutzer
    `latinum`; der Puffer wird danach genullt.
  - Der Undo-Speicher von egui wird nicht auf Platte geschrieben (`serde(skip)`, keine
    eframe-Persistenz), bleibt aber im Arbeitsspeicher (N5).
- **Eigene Tests:** `review-tests/phase-9-attempt-18.rs`, vorübergehend als
  `crates/homelab/src/review_p9a18.rs` mit `#[cfg(test)] mod review_p9a18;` in
  `crates/homelab/src/lib.rs` eingehängt, danach wieder entfernt. **12 grün**, Clippy
  (`--lib --tests -D warnings`) und `cargo fmt --check` sauber. Übernahme: als
  `crates/homelab/src/review_p9a18.rs` mit `#[cfg(test)] mod review_p9a18;`.
  - Elf prüfen das Soll:
    - unabhängige Standardtabelle
    - `vault:`-Regeln (auch `data` als Mount erlaubt, `data/` am Pfadanfang nicht)
    - Liste genau gleich den gelesenen Einträgen (geschriebene Felder ersetzen Standards,
      `credman:`/`env:` fehlen, ausgeschaltet heißt nicht gelistet, Kubernetes nur mit eigenem
      Namen)
    - Format, JSON-Schlüssel, Ordinalordnung und Parser-Rundlauf
    - jede Ablehnungsregel des Parsers
    - Kürzen mit Update-Token
    - Konflikte an allen Feldern
    - fehlende Einträge je Art (ohne Anfrage bei Pflicht)
    - Basic-Kombinationen
    - keine Werte in `Debug`/Fehlern
    - Schreiben nur bei Änderung
  - Einer belegt P9v18-N1 (`finding_a_written_password_is_dropped_without_the_standard_user`).

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v18-N1 | Niedrig | `crates/homelab/src/fetch.rs:375-388`, `crates/config/src/credentials.rs:286-298`, `crates/config/src/validate.rs:1491-1496` | backup-ui/crontab-ui mit leerem `username` und geschriebenem `password` (z. B. `vault:…`): Fehlt der Standard-Benutzer, liest Tessera das geschriebene Passwort gar nicht. Die Anfrage geht ohne Anmeldung, kein Fehler nennt etwas, und die Prüfung warnt nicht (`has_standard("username")` unterdrückt die Warnung). Das widerspricht der eigenen Zusage „a `vault:` reference written in the file is never optional“. Folge: höchstens ein später, unklarer 401 statt „Eintrag … fehlt“. Vorschlag: Bei einem geschriebenen Gegenstück den Standard-Partner als Pflicht behandeln (fehlt er, `TileError::missing`), oder wenigstens warnen. Beleg: mein Test. |
| P9v18-N2 | Niedrig | `crates/daemon/src/credential_list.rs:66-69`, `crates/daemon/src/credential_list.rs:104-109` | `last` wird gesetzt, bevor der Schreiber Erfolg hatte. Scheitern beide Versuche (z. B. Castellan hält die Datei länger als 250 ms offen), bleibt die alte Liste bis zur nächsten Konfigurationsänderung oder zum Neustart stehen. Spezifikationsgemäß („Fehler nur protokollieren“), aber nicht robust. Vorschlag: Nach einem Fehler beim nächsten `publish` (oder einmal verzögert) erneut versuchen. |
| P9v18-N3 | Niedrig | `crates/settings/src/platform/windows.rs:31-50`, `crates/homelab/src/win.rs:309-310` | `credential_exists` meldet jeden vorhandenen Eintrag als „Present“, auch mit leerem Wert oder nur Leerzeichen. Die Kacheln behandeln genau diesen Fall als fehlend und zeigen *Eintrag „…“ fehlt*. Die Seite sagt dann „Present“, die Kachel „fehlt“. Vorschlag: Bei `CredentialBlobSize == 0` (oder einem Blob aus Leerzeichen) „Missing“ melden. Der Wert muss dafür nicht weitergegeben werden. |
| P9v18-N4 | Niedrig | `crates/homelab/src/fetch.rs:291-295`, `crates/homelab/src/tile.rs:30` | Den langen einheitlichen Text gibt es auf Deutsch nur in `TileError::missing_text`, das außerhalb von Tests niemand aufruft. Die Kachel zeigt die Kurzform, der Status immer Englisch (dokumentiert). Die Spezifikation gibt den Text als Beispiel („z. B.“), daher nur niedrig. Vorschlag: entweder nutzen (etwa im Status der Einstellungen) oder entfernen. |
| P9v18-N5 | Niedrig | `crates/settings/src/ui/credentials_page.rs:124-130`, `crates/settings/src/credentials.rs:37-38` | Das maskierte Feld ist ein egui-`TextEdit`. Dessen Undo-Speicher hält Zwischenstände des getippten Werts im Speicher des Einstellungsprozesses, bis er endet. Dazu kommen freigegebene Puffer beim Wachsen des `String`. Nichts davon erreicht Platte, Log oder Anzeige. Die Doku von `SecretValue` verspricht aber mehr, als die Oberfläche hält. Vorschlag: Doku einschränken („best effort“) oder den `TextEditState` der Id beim Schließen des Dialogs entfernen. |

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v18-N1 (geschriebenes Passwort nicht still
verwerfen) und P9v18-N3 (leere Einträge auf der Seite als „Missing“). Optional: P9v18-N2, N4, N5.

## Nicht ausgeführt

- **Windows-Laufzeit:**
  - `CredReadW`/`CredWriteW` gegen eine echte Anmeldeinformationsverwaltung
  - `GetUserDefaultUILanguage`
  - Umbenennen auf NTFS, während Castellan die Datei liest
  - Darstellung der Seite und des Dialogs unter Windows

  Nur für `x86_64-pc-windows-gnu` gebaut und mit Clippy geprüft.
- **Echter Tresor, Vault und Castellan:** nicht berührt, nach Vorgabe. Alle Tests nutzen Fakes
  und temporäre Ordner. Das Zusammenspiel mit Castellan (Lesen der Liste, Füllen der Einträge)
  ist nicht geprüft.

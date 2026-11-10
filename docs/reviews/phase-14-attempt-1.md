# Review Phase 14 – Automatische Updates (Versuch 1)
**Note: 8.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird das neue Auto-Update: Commit `7fc61a2` auf `feat/auto-update`, Basis `3f72853`
(`dev`), 47 Dateien, rund +3000/−40 Zeilen. Der Review beschränkt sich auf die Änderung.

Was gut ist:
- **Aufbau wie bei arch-tools, sauber getrennt.** Reine Logik in `crates/config/src/update.rs`
  (Semver, `select_release`, `expected_sha256`), die Zustandsmaschine in
  `crates/daemon/src/updater.rs` über die Traits `Http`/`Clock`/`System` (ohne Netz getestet),
  Windows-Teile klein in `win/update.rs`. Der Start wird nie blockiert: Thread-Start ist das
  Einzige im Manager, `update.json` und die Registry werden im Update-Thread gelesen.
- **Leise Fehler, sparsame Abfragen.** Netz-/API-Fehler landen nur im Log (`info`) und in
  `last_error`; Wiederholung mit wachsender Pause wie bei den Community-Regeln; ETag pro Kanal,
  304 wird korrekt behandelt; Ankündigung genau einmal pro Version, nach Neustart nur der
  Menüeintrag.
- **Download-Pfad bei frischen Daten solide:** nur Assets unter
  `https://github.com/axelcypher/tessera-wm/releases/download/`, nur HTTPS (WinHTTP folgt nie zu
  HTTP), Größenlimit, Gesamtfrist 15 min mit Fortschritt, Größenvergleich und SHA-256 gegen
  `SHA256SUMS.txt`, `msiexec` über den vollen System32-Pfad, Installation nur nach Bestätigung
  (Tray-Dialog, Modal in den Einstellungen, `tesserac update install` mit Rückfrage bzw. `--yes`).
  Kopien ohne MSI-Installation bekommen die Release-Seite.
- **Gegen die echte Release-Liste geprüft:** Die tatsächliche Antwort für `v0.1.0` (per `gh`
  gelesen) und die echte `SHA256SUMS.txt` mit CRLF werden richtig verstanden (eigener Test).
- **Policy-Sperre** wirkt auf Tray, Ankündigung, IPC und Einstellungen; Einstellungs-Änderungen
  bleiben auf den Update-Teil beschränkt (neue Datei plus kleine Verdrahtung).

Was offen bleibt:
- **P14-H1 (Hoch):** Bei erhöht laufendem Tessera kann ein nicht erhöhter Prozess des Nutzers
  über `update.json` (ungeprüft wieder eingelesen) und `install-update` (nicht autorisiert) ein
  beliebiges MSI mit Administratorrechten und ohne UAC-Abfrage installieren lassen.
- **P14-M1 (Mittel):** Das Repository `axelcypher/tessera-wm` ist privat; unangemeldete
  API-Abfragen liefern 404. So findet das Update in der Praxis nie etwas, und die Doku nennt die
  Voraussetzung nicht.
- **Niedrig:** P14-N1 (zwei schnelle Bestätigungen installieren zweimal), P14-N2 (Warte-Logik
  der CLI), P14-N3 (manuelle Prüfung ohne Release-Seite bei Fehlern), P14-N4 (Testlücken).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Zustandsmaschine stimmt in den geprüften Randfällen: Kanalwechsel (Prerelease wird sofort zurückgezogen, kein ETag des anderen Kanals), nach dem Upgrade (gespeichertes Angebot fällt weg, 304 bietet nichts an), Fehler/Retry, abgeschaltete Prüfungen, Exit-Codes 0/1602/3010. Startpfad blockiert nicht, Panik im Thread wird gefangen. Abzug: P14-N1 (Doppel-Installation), P14-N2 (CLI meldet unter Umständen „installed“ zu früh). |
| Erfüllung des Auftrags | 20 % | 8.6 | Alle Teile vorhanden: Prüfung nach Start und alle `interval_hours`, Tray-Ankündigung mit Klick, Dialog mit Release-Notes, Download mit Fortschritt und Frist, Prüfsumme, `/passive`-Installation mit Neustart durch das MSI, `[update]` mit Schema, Einstellungen (an/aus, Kanal, Intervall), Policy, CLI, Doku, CHANGELOG. Startverzögerung 60 s statt 5 s ist begründet. Abzug: P14-M1 (gegen das private Repository funktioniert es nicht), P14-N3. |
| Testqualität & Abdeckung | 15 % | 8.3 | 13 Updater-Tests mit Fakes, 3 Manager-Tests (Tray, Status ohne Thread, Policy), Config-, Settings- und Dialogtext-Tests. Es fehlen manipulierter gespeicherter Zustand, nebenläufige Anfragen, der Windows-Download mit Fortschritt, der Balloon-Klick und der Ablauf von `tesserac update install` (P14-N4). |
| Codequalität / Wartbarkeit | 10 % | 9.0 | Klar gegliedert, gut kommentiert, testbare Traits, keine `unwrap`/`expect` im Produktcode, `// SAFETY:` an allen neuen `unsafe`-Blöcken, Clippy sauber. |
| Sicherheit | 10 % | 6.5 | Frische Daten sind gut abgesichert (Präfix, HTTPS, Größe, SHA-256, voller `msiexec`-Pfad, Bestätigung, Policy). Aber P14-H1: gespeicherter Zustand ungeprüft, `install-update` nicht in `Manager::authorize`, `msiexec` erbt die Erhöhung, MSI liegt bis zum Start in einem vom Nutzer beschreibbaren Ordner. |
| Konfiguration & Doku | 10 % | 8.5 | Ausführlich und überwiegend genau (configuration, installation, daemon, ipc, cli, releasing, README, CHANGELOG). Fehlt: Repository muss öffentlich sein (P14-M1); „Windows asks for administrator rights“ stimmt bei erhöhtem Tessera nicht, und `install-update` fehlt in der Liste der für nicht erhöhte Clients gesperrten Anfragen (P14-H1). |

Gewichtet: 0.35·8.8 + 0.20·8.6 + 0.15·8.3 + 0.10·9.0 + 0.10·6.5 + 0.10·8.5 = 3.080 + 1.720 + 1.245 + 0.900 + 0.650 + 0.850 = **8.445 ≈ 8.4**

## Status der Befunde aus früheren Versuchen
Keine; dies ist der erste Versuch der Phase.

## Gefundene Probleme

### Hoch

**P14-H1 – Erhöhtes Tessera installiert auf Zuruf eines nicht erhöhten Prozesses ein fremdes MSI**
- Fundstellen:
  - `crates/daemon/src/updater.rs:224-238`: `update.json` (im Datenordner, für jeden nicht
    erhöhten Prozess des Nutzers beschreibbar) wird geladen; geprüft wird nur, ob die Version
    neuer ist. `installer_url`, `checksums_url`, `installer` und `page` werden übernommen, ohne sie
    wie `select_release` gegen `DOWNLOAD_PREFIX` bzw. `installer_name(version)` zu prüfen.
  - `crates/daemon/src/updater.rs:517`: `dir.join(name)` mit dem ungeprüften Namen (`..\evil.msi`
    schreibt außerhalb von `updates\`).
  - `crates/daemon/src/manager.rs:1250`: `Request::InstallUpdate` läuft an `Manager::authorize`
    (`manager.rs:1372-1388`) vorbei, der `peer` wird nicht angesehen.
  - `crates/daemon/src/win/update.rs:115-127`: `msiexec` erbt das Token des Daemons; bei
    erhöhtem Tessera gibt es keine UAC-Abfrage, `/passive` stellt keine Fragen.
  - `crates/daemon/src/updater.rs:485-489`: das geprüfte MSI liegt danach in einem vom Nutzer
    beschreibbaren Ordner und wird per Pfad gestartet (Austausch zwischen Prüfung und Start
    möglich, auch bei echtem Release).
- **BESTÄTIGT** (`p14_bug_a_saved_release_is_checked_again`): mit präpariertem `update.json`
  lädt der Updater von `https://evil.example/…`, die Prüfsumme kommt vom selben Host, und das MSI
  wird als `…\updates\..\evil.msi` installiert.
- Folge: Das Projekt behandelt „nicht erhöhter Prozess → erhöhter Daemon“ ausdrücklich als
  Grenze (`exec`, `load`, `save`, `reload-configuration` werden verweigert,
  `docs/configuration.md:339-342`). Hier wird sie umgangen: Datei schreiben, beim nächsten Start
  `{"type":"install-update","version":"9.9.9"}` senden, und ein beliebiges Paket läuft mit
  Administratorrechten. Ohne Erhöhung bleibt es bei einer UAC-Abfrage für ein fremdes Paket.
  Auch `page` wird ungeprüft per `explorer.exe` geöffnet (Daemon und Einstellungen).
- Behebung: gespeicherte Releases beim Laden (und vor der Installation) wie in `select_release`
  prüfen (Name = `installer_name(version)`, Adressen unter `DOWNLOAD_PREFIX` + `tag/`, Seite
  unter `https://github.com/`), sonst verwerfen; `install-update` (und `check-for-update`) für
  nicht erhöhte Clients bei erhöhtem Daemon verweigern oder `msiexec` wie `exec` mit den normalen
  Rechten des Nutzers starten (dann fragt Windows wirklich); das MSI bis zum Start ohne
  Schreibfreigabe geöffnet halten oder in einen geschützten Ordner legen. Doku anpassen
  (`docs/configuration.md:322` und `:339-342`, `docs/installation.md`).

### Mittel

**P14-M1 – Gegen das private Repository findet das Update nie etwas**
- Fundstellen: `crates/config/src/update.rs:17-23`, `crates/daemon/src/updater.rs:388`,
  `docs/releasing.md:43`.
- `axelcypher/tessera-wm` ist privat (per `gh api` gelesen, `private=true`); unangemeldet
  antworten API und Downloads mit 404. Jede Prüfung endet still mit „GitHub answered with status
  404“; die Einstellungen zeigen nur diesen Text. Kein Code-Fehler im engeren Sinn, aber das
  Abnahmekriterium „Tessera bemerkt ein neueres Release“ ist so nicht erreichbar, und weder
  `releasing.md` noch `installation.md` nennen die Voraussetzung. Behebung: Repository (bzw. die
  Releases) öffentlich machen oder die Voraussetzung dokumentieren; 404 mit einem Hinweis melden.

### Niedrig

**P14-N1 – Zwei schnelle Bestätigungen laufen zweimal durch** —
`crates/daemon/src/updater.rs:574-615`. `Handle::idle` prüft nur den veröffentlichten Status;
zwei `install`/`ask`, bevor der Thread die erste übernommen hat, landen beide in der Warteschlange.
**BESTÄTIGT** (`p14_bug_two_quick_confirmations_install_once`): Nach Abbruch an der UAC-Abfrage
(1602) startet sofort der zweite Download samt Installer. Behebung: Status beim Annehmen auf
„beschäftigt“ setzen oder doppelte Kommandos im Thread verwerfen.

**P14-N2 – Warte-Logik der CLI** — `crates/cli/src/main.rs:640-646`, `:565`. `update install`
wertet „idle ohne `install_error`“ als „was installed“. Liest die CLI den Status, bevor der
Thread das Kommando übernommen hat (z. B. direkt nach einer laufenden Prüfung, die `idle()`
zulässt), meldet sie Erfolg oder einen alten Fehler. `update check` wertet jede beendete Prüfung,
auch eine schon laufende. Behebung: Zähler bzw. Kennung pro Installationsversuch im Status.

**P14-N3 – Manuelle Prüfung ohne Release-Seite bei Fehlern** — `crates/cli/src/main.rs:573`,
`crates/settings/src/ui/updates.rs:107`. arch-tools zeigt bei einer fehlgeschlagenen manuellen
Prüfung die Release-Seite an; hier gibt es nur den Fehlertext.

**P14-N4 – Testlücken** — kein Test für manipulierten gespeicherten Zustand, nebenläufige
Anfragen, `WinHttp::download` mit Fortschritt/Frist, den Balloon-Klick und den Ablauf von
`tesserac update install`; die Einstellungsseite ist nur über ihre Textzeilen getestet.

## Ausgeführte Prüfungen
- **Basis:** Worktree `F:\Repositories\GitHub\tessera-wm-update`, `7fc61a2`, gegen `3f72853`.
- `cargo +1.97.0 fmt --all -- --check` → sauber.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` → Exit 0.
- `cargo +1.97.0 test -p tessera-config -p tessera-daemon -p tessera-ipc -p tessera-cli -p tessera-settings`
  → alle grün (u. a. Daemon-Lib 284 bestanden/2 ignoriert, Config 272, Settings 311), Exit 0.
- `cargo +1.97.0 check --workspace --all-targets --target x86_64-pc-windows-gnu` → Exit 0 (nur
  die bekannten `windres`-Warnungen).
- **GitHub (nur lesend):** unangemeldete API-Abfrage für `axelcypher/tessera-wm` → 404; per
  `gh api` (angemeldet) Release-Liste und `SHA256SUMS.txt` von `v0.1.0` gelesen (Asset-Namen,
  Größen, CRLF-Format) und als Testdaten verwendet.
- **Eigene Tests:** `review-tests/phase-14-attempt-1.rs`, temporär per `include!` am Ende von
  `crates/daemon/src/updater/tests.rs` eingebunden, danach zurückgesetzt. 5 Tests: 3 bestehen
  (echte Release-Daten, Kanalwechsel zu `stable`, 304 nach dem Upgrade), 2 `p14_bug_*` schlagen
  erwartungsgemäß fehl (P14-H1, P14-N1).
- **Code gelesen:** der gesamte Diff, dazu `packaging/wix/Tessera.wxs` (Registry-Wert `Path` ist
  `integer`, passt zu `RRF_RT_REG_DWORD`; Restart-Manager-Verhalten), `Manager::authorize`,
  `docs/configuration.md` (Running elevated), Release-Workflow (Format der Prüfsummen).
- **Windows-API:** `MessageBoxW` ohne Besitzer im Update-Thread (eigene Nachrichtenschleife,
  `MB_TOPMOST | MB_SETFOREGROUND`) ist zulässig; `NIN_BALLOONUSERCLICK` wird mit
  `NOTIFYICON_VERSION_4` korrekt aus dem Low-Word gelesen und nur bei der Update-Meldung
  ausgewertet; `msiexec` ist kein Mitglied eines Job-Objekts und überlebt das Beenden von Tessera.
- **Nicht durchgeführt:** echte Installation, Browser.
- **Aufräumen:** Produktcode unverändert (`git status` zeigt nur die neue Review-Testdatei und
  diesen Bericht).

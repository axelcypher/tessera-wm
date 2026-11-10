# Review Phase 14 – Automatische Updates (Versuch 2)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird das Auto-Update auf `feat/auto-update`: der ganze Diff `3f72853..a3cf911`, mit
Schwerpunkt auf den Korrekturen in `a3cf911` (15 Dateien, davon 6 mit Produktcode). Der Review
beschränkt sich auf die Änderung.

Die Befunde aus Versuch 1 sind sauber behoben:
- **P14-H1:** Ein Release aus `update.json` wird nur noch genutzt, wenn er genau die Dateien
  seines Tags nennt (`ReleaseInfo::is_genuine`, beim Laden und vor der Installation);
  `select_release` verlangt die exakte Asset-Adresse des Tags; `install-update` von nicht
  erhöhten Clients wird bei erhöhtem Tessera verweigert; `msiexec` startet dann über die Shell
  mit normalen Rechten (Windows fragt); das MSI wird vor dem Start neu gehasht und bleibt bis zum
  Ende des Installers ohne Schreib-/Löschfreigabe offen. Eigener Test: Datei, `updates\` und der
  Datenordner lassen sich währenddessen nicht umbenennen.
- **P14-N1/N2/N3:** ein Installationsauftrag zur Zeit, Zähler `installs` für die CLI,
  Release-Seite bei fehlgeschlagener Prüfung in CLI und Einstellungen.
- **P14-M1:** 404 wird erklärt, die Voraussetzung „Releases öffentlich“ steht in
  `configuration.md`, `installation.md` und `releasing.md`. Das Repository ist weiterhin privat
  (heute geprüft) – das ist eine Entscheidung des Auftraggebers, Code und Doku tun, was sie können.

Neu offen bleibt vor allem **P14v2-M1 (Mittel):** Der Download-Ordner liegt im vom Nutzer
beschreibbaren Datenordner und wird auch dann verfolgt, wenn er eine Verzeichnis-Junction ist;
ein erhöhtes Tessera schreibt und löscht dann außerhalb (bestätigt). Dazu zwei Kleinigkeiten in
der Doku bzw. Bedienung.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Doppelte Bestätigungen werden per `compare_exchange` abgewiesen (auch eine Prüfung, solange ein Auftrag wartet), `installs` zählt jeden ausgeführten Auftrag, die CLI wartet auf ihren eigenen (bei laufender Prüfung auf die nächste). Ein früherer Fehler zählt nicht für eine neue Bestätigung. Alle Tests grün. |
| Erfüllung des Auftrags | 20 % | 8.8 | Alle Teile des Auftrags vorhanden; P14-N3 erledigt. Abzug, weil das Update gegen das private Repository weiterhin nichts findet (P14-M1, Ursache außerhalb des Codes, jetzt klar gemeldet). |
| Testqualität & Abdeckung | 15 % | 8.7 | Neu: Echtheitsprüfung (7 Manipulationen, fremdes Tag), Zähler, 404, Sperre der Datei (Schreiben/Löschen verweigert, Lesen erlaubt, Austausch erkannt), Verweigerung für nicht erhöhte und unbekannte Clients; die Review-Tests aus Versuch 1 sind übernommen. Weiter ohne Test: `WinHttp::download`, Balloon-Klick, Ablauf der CLI (Rest von P14-N4). |
| Codequalität / Wartbarkeit | 10 % | 9.0 | Kleine, gut kommentierte Änderungen; `download_url` als eine Quelle für Auswahl und Prüfung; `try_install`/`install` trennt Ergebnis und Zählung sauber. Clippy sauber. |
| Sicherheit | 10 % | 7.8 | P14-H1 vollständig behoben (gespeicherter Zustand, Autorisierung, keine geerbte Erhöhung, Sperre gegen Austausch). Abzug für P14v2-M1: Schreiben/Löschen mit den Rechten eines erhöhten Tessera durch eine Junction im Nutzerordner (braucht erhöhtes Tessera und eine Bestätigung im Tray). |
| Konfiguration & Doku | 10 % | 8.8 | Erhöhter Betrieb, IPC-Tabelle, `installs`, 404 und die Voraussetzung öffentlicher Releases sind beschrieben. Kleinigkeiten: P14v2-N1, P14v2-N2. |

Gewichtet: 0.35·9.0 + 0.20·8.8 + 0.15·8.7 + 0.10·9.0 + 0.10·7.8 + 0.10·8.8 = 3.150 + 1.760 + 1.305 + 0.900 + 0.780 + 0.880 = **8.775 ≈ 8.8**

## Status früherer Befunde
| Befund | Status | Nachweis |
|---|---|---|
| P14-H1 (Hoch) | behoben | `crates/config/src/update.rs:240` (`is_genuine`: normalisierte Version, Tag, Name, beide Adressen exakt, Seite unter `…/releases/` ohne Leer-/Anführungszeichen), `:318` (exakte Asset-Adresse); `crates/daemon/src/updater.rs:250-256` (verworfen beim Laden), `:424` (erneut vor der Installation), `:549-551` (Name ohne Pfadanteile); `crates/daemon/src/manager.rs:1739` (`authorize_update`, unbekannter Peer zählt als nicht erhöht); `crates/daemon/src/win/update.rs:51`, `:147` (Hash über offenes Handle, nur Lesefreigabe, gehalten bis `msiexec` endet), `:152-165` (`spawn_companion` über die Shell bei erhöhtem Tessera). Tests `p14_a_saved_release_is_checked_again`, `only_genuine_releases_are_trusted`, `the_installer_is_checked_and_locked`, `an_elevated_tessera_refuses_installations_from_unelevated_clients`, eigener `p14v2_the_locked_installer_cannot_be_moved_away`. Rest-Risiko im selben Ordner siehe P14v2-M1. |
| P14-M1 (Mittel) | behoben (soweit Code/Doku) | `crates/daemon/src/updater.rs` 404-Zweig nennt Repository und Ursache; `docs/configuration.md:323-326`, `docs/installation.md:289-290`, `docs/releasing.md:43-45`. `gh api` heute: `private=true`, unangemeldet 404 – die Freigabe liegt beim Auftraggeber. Für die Lage angemessen. |
| P14-N1 (Niedrig) | behoben | `crates/daemon/src/updater.rs:633` (`send_install` mit `compare_exchange`), `idle()` prüft das Flag, Rücksetzen nach `Cmd::Install`. Tests `p14_two_quick_confirmations_install_once`, `p14v2_a_queued_installation_blocks_other_requests`. |
| P14-N2 (Niedrig) | behoben | `UpdateStatus::installs`; `crates/cli/src/main.rs:565-567` (laufende Prüfung wird übersprungen), `:630-649` (Warten auf `installs > before` oder `installing`). Test `installation_requests_are_counted`; `docs/ipc.md` angepasst. |
| P14-N3 (Niedrig) | behoben | `crates/cli/src/main.rs:575`, `crates/settings/src/ui/updates.rs:108-113`. |
| P14-N4 (Niedrig) | teilweise | Gespeicherter Zustand, Nebenläufigkeit, 404, Dateisperre und Verweigerung sind jetzt getestet. Ohne Test bleiben `WinHttp::download` (Fortschritt/Frist), Balloon-Klick und der CLI-Ablauf; bei der gewünschten moderaten Testmenge vertretbar. |

## Neue Befunde

### Mittel

**P14v2-M1 – Erhöhtes Tessera schreibt und löscht durch eine Junction im Download-Ordner**
- Fundstellen: `crates/daemon/src/updater.rs:536-553` (`create_dir_all`, `remove_file` für
  `Tessera-*.msi`/`install-*.log`, `std::fs::write`), `crates/config/src/paths.rs:91-92`
  (`%LOCALAPPDATA%\Tessera\updates`).
- Der Ordner ist für jeden nicht erhöhten Prozess des Nutzers beschreibbar; eine
  Verzeichnis-Junction braucht keine Rechte. Ist `updates` eine Junction, löscht ein erhöhtes
  Tessera dort passende Dateien und schreibt das MSI in den Zielordner, mit seinen
  Administratorrechten. Mit dem bekannten Trick Junction → `\RPC Control` plus
  Objekt-Manager-Symlink (ebenfalls ohne Rechte) wird daraus das Überschreiben einer beliebigen
  Datei (Inhalt: das echte MSI) – also Zerstörung von Systemdateien über die Grenze „nicht
  erhöht → erhöht“, die das Projekt sonst schützt. Voraussetzung: Tessera läuft erhöht und der
  Nutzer bestätigt ein echtes Update im Tray (über IPC ist es seit P14-H1 gesperrt).
- **BESTÄTIGT** (`p14v2_bug_the_download_folder_is_not_followed_through_a_junction`): Das MSI
  landet im Ziel der Junction, eine fremde `install-keep.log` dort wird gelöscht.
- Behebung (eine davon): bei erhöhtem Tessera den Ordner per `FILE_FLAG_OPEN_REPARSE_POINT |
  FILE_FLAG_BACKUP_SEMANTICS` öffnen, Reparse-Punkte ablehnen und das Handle ohne
  `FILE_SHARE_DELETE` bis zum Ende halten (auch für `updates` selbst und den Datenordner); oder
  das MSI in einen nur für Administratoren beschreibbaren Ordner legen; oder Aufräumen/Schreiben
  dem nicht erhöhten Pfad überlassen. Test übernehmen.

### Niedrig

**P14v2-N1 – Satz unter dem falschen Listenpunkt** — `docs/configuration.md:351`. „The file
watcher still applies a changed configuration.“ gehörte zum Punkt über nicht erhöhte Clients
(`reload-configuration` wird verweigert, der Watcher lädt trotzdem) und hängt jetzt am neuen
Punkt über `update.json`. Zurück an den vorigen Punkt schieben.

**P14v2-N2 – Einstellungen bieten bei erhöhtem Tessera eine Installation an, die nie gelingt** —
`crates/settings/src/ui/updates.rs:179`, `docs/installation.md:288`. Ein erhöhtes Tessera startet
die Einstellungen immer mit normalen Rechten (`docs/configuration.md:334-337`); nach der
Rückfrage im Modal wird `install-update` daher stets verweigert. Die Fehlermeldung nennt den
Tray, der Hinweis in `installation.md` („the settings application need to run elevated too“)
beschreibt aber einen Weg, den Tessera selbst nicht anbietet. Besser: in den Einstellungen bei
erhöhtem Tessera statt „Install“ direkt auf den Tray verweisen, oder die Doku so formulieren.

## Ausgeführte Prüfungen
- **Basis:** Worktree `F:\Repositories\GitHub\tessera-wm-update`, `a3cf911`, gegen `3f72853`;
  Korrekturen einzeln gelesen (`git diff 7fc61a2..a3cf911`), dazu `tessera_common::process::unelevated`
  (`spawn`, `ShellChild::try_wait`) und `Peer::is_elevated`.
- `cargo +1.97.0 fmt --all -- --check` → Exit 0.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` → Exit 0.
- `cargo +1.97.0 test -p tessera-config -p tessera-daemon -p tessera-ipc -p tessera-cli -p tessera-settings`
  → alle grün (u. a. Daemon-Lib 293 bestanden/2 ignoriert, Config 273, Settings 311), Exit 0.
- `cargo +1.97.0 check --workspace --all-targets --target x86_64-pc-windows-gnu` → Exit 0 (nur
  die bekannten `windres`-Warnungen).
- **GitHub (nur lesend):** `gh api repos/axelcypher/tessera-wm` → `private=true`; unangemeldete
  Abfrage der Releases → 404.
- **Eigene Tests:** `review-tests/phase-14-attempt-2.rs`, temporär per `include!` am Ende von
  `crates/daemon/src/updater/tests.rs` eingebunden, danach zurückgesetzt. 3 Tests: 2 bestehen
  (Sperre verhindert Umbenennen von Datei, `updates\` und Datenordner; wartender Auftrag sperrt
  weitere Anfragen), 1 `p14v2_bug_*` schlägt erwartungsgemäß fehl (P14v2-M1).
- **Nicht durchgeführt:** echte Installation (auch nicht der Start von `msiexec` über die Shell
  und dessen Lesen des gesperrten MSI), Browser.
- **Aufräumen:** Produktcode unverändert (`git status` zeigt nur die neue Review-Testdatei und
  diesen Bericht).

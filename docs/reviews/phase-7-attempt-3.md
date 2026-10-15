# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 3, Nachtrag vor dem ersten Release)
**Note: 8.9 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde der Stand `c04396e` (`dev`, per `git merge --ff-only dev`). Gegenstand sind die
Commits, die mit `238c483` gemergt wurden:
- `f3e91fd`: Versionsressource und Icon in jeder EXE. Neues Crate `crates/build`
  (`tessera-build`), dazu `build.rs` in daemon, cli, bar, fx und settings.
- `8c3e74b`: Upgrade bei laufendem Tessera (V2-M1).
  - `tessera_common::end_session` und `register_restart`;
  - Daemon, fx, Einstellungen und Bar reagieren auf `WM_QUERYENDSESSION`/`WM_ENDSESSION` mit
    `ENDSESSION_CLOSEAPP`;
  - die Einstellungen haben dafür ein verstecktes Top-Level-Fenster auf eigenem Thread.
- `3462770`: CI läuft für Pushes auf `main`/`dev` und für jeden Pull Request mit allen Jobs.
  Dependabot zielt auf `dev`. Ein Release-Tag muss auf `main` liegen. Dazu `docs/releasing.md`,
  reparierte `cargo doc`-Links und Doku-Reste.

Kriterien, Gewichte und Strenge sind die aus den Versuchen 1 und 2. Bewusste Entscheidungen des
Umsetzers, die ich als solche bewerte:
- kein `util:CloseApplication` in WiX;
- kein `winresource`, sondern ein eigenes `.rc` mit `rc.exe`/`windres`.

### Zusammenfassung

Der Nachtrag schließt die beiden mittleren Befunde aus Versuch 2 weitgehend:
- **V2-M1:** Alle vier Programme mit Fenster unterscheiden jetzt sauber zwischen Installer und
  Sitzungsende:
  - Der Daemon blockiert seine Fensterprozedur nur noch am Sitzungsende.
  - fx beendet sich beim Installer regulär, statt weiterzulaufen.
  - Die Einstellungsanwendung lehnt bei ungespeicherten Änderungen ab.
- **Selbst nachgeprüft mit dem echten Restart Manager** (`RmStartSession`/`RmShutdown`, ohne
  MSI, gegen einen eigenen Testprozess mit dem versteckten Fenster):
  - Ablehnen führt nach 0,2 s zu `ERROR_FAIL_SHUTDOWN`.
  - Zustimmen setzt das Schließ-Flag nach 0,4 s, der Prozess endet, `RmShutdown` liefert 0.
- **N10:** sauber umgesetzt. Alle fünf EXEs tragen Version, Hersteller, Beschreibung und Icon.
  Die Build-Nummer kommt durch, Release und CI prüfen die Ressource.
- **V2-N3 und V2-N4:** vollständig behoben.
- **V2-M2:** Die Doku ist richtiggestellt; eine Attestierung fehlt weiterhin.

Neu sind nur niedrige Befunde:
- Der Installer-Pfad der Einstellungen prüft weniger als das normale Schließen. Eine gerade
  getippte Tastenkombination geht verloren, und es gibt einen Wettlauf innerhalb eines Frames
  (N1).
- Zwei Fälle sind nicht dokumentiert (N2):
  - erzwungenes Herunterfahren;
  - fx oder Bar werden allein von einem fremden Installer geschlossen.
- `tessera-build` scheitert auf Netzwerkpfaden (N3).
- Rest von V2-M2 (N4) und Kleinigkeiten (N5).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.9 | **Stark:** `installation.md:246-264` beschreibt das Upgrade bei laufendem Tessera jetzt pro Programm. Der Text ist ehrlich als „not verified with a real upgrade“ gekennzeichnet und empfiehlt bis dahin den sicheren Weg; dazu kommt `MSIRESTARTMANAGERCONTROL=Disable`. `docs/releasing.md` ist neu und gut: Branches, Ablauf eines Releases, Versionsnummern und ein realistischer Vergleich der Signaturdienste. Der Abschnitt „Version information“ (`:76-79`) stimmt mit den gebauten EXEs überein (geprüft). `daemon.md:36-39` und `settings.md:491-494` sind nachgeführt, V2-N4 ist vollständig behoben, alle neuen Anker lösen auf. **Abzüge:** `settings.md:492-493` verspricht „unsaved changes (also typed text)“; eine gerade getippte Tastenkombination geht aber verloren (N1). Nicht beschrieben ist, dass ein erzwungenes Herunterfahren (`MSIRMSHUTDOWN=1`) die Einstellungen trotz ungespeicherter Änderungen nach etwa 30 s beendet, und dass fx/Bar nach einem fremden Installer aus bleiben (N2). |
| CI-Qualität | 20 % | 9.3 | **Stark:** V2-N3 ist richtig gelöst. Die `if`-Bedingungen sind weg, `pull_request` läuft mit allen Jobs, `push` nur noch auf `main`/`dev`. Concurrency bricht PR-Läufe ab, `main` nicht. Der Smoke-Test prüft jetzt `ProductName`, `ProductVersion` und `FileDescription` jeder EXE. Im Nightly lädt der Upload-Schritt die Fälle des berichtenden rv4-Schritts korrekt hoch (`steps.rv4-report.outcome == 'failure'` neben `failure()`). Der `cargo doc`-Schritt ist wieder grün (lokal mit 1.97.0 nachvollzogen). `actionlint` 1.7.7 findet nichts, die SHA-Pins sind unverändert. **Abzüge:** Der GNU- und Cross-Pfad von `tessera-build` (`windres`) läuft nirgends; er warnt nur, das ist akzeptabel. |
| Release/Paketierung | 20 % | 8.8 | **Stark:** Die Versionsressource ist vollständig: `FILEVERSION` = MSI-Version, `ProductVersion` mit Vorabkennung, `VS_FF_PRERELEASE`, Icon-Gruppe 1. Ein eigener `.rc` hält `THIRD-PARTY-NOTICES.html` frei; erzeugt mit dem gepinnten `cargo-about` 0.9.2, kein Eintrag für `tessera-build`, alle IDs eindeutig. Release prüft `FileVersion == MSI-Version`. Der Tag-auf-`main`-Check ist korrekt: `fetch-depth: 0` holt `refs/remotes/origin/*`, `merge-base --is-ancestor` mit sauberer Fehlerunterscheidung. Fehlerbilder des Build-Skripts sind gut (MSVC hart mit Hinweis auf `TESSERA_RC`, GNU als Warnung). **Abzüge:** Build auf UNC- und Netzlaufwerk-Pfaden bricht ab (N3). Weiterhin keine Attestierung (N4). Der echte WiX- und MSI-Lauf mit den jetzt versionierten EXEs ist ungeprüft. |
| Enterprise-Readiness | 15 % | 8.7 | **Stark:** Der Restart-Manager-Pfad ist umgesetzt und im Kern belegt (eigene RM-Probe, siehe Testlauf). Die Unterscheidung von Sitzungsende und Installer erfolgt über `ENDSESSION_CLOSEAPP`, mit Tests. `RegisterApplicationRestart` gilt für Daemon und Einstellungen; `--config` wird absolut übergeben, der Roundtrip durch `CommandLineToArgvW` ist geprüft. Version und Hersteller stehen für Inventar und AppLocker-Dateiregeln bereit, `MSIRESTARTMANAGERCONTROL` ist dokumentiert. **Abzüge:** Der echte MSI-Lauf fehlt (andere Sitzung, `SYSTEM`, Rechte des neu gestarteten Daemons). Erzwungenes Herunterfahren und Teil-Schließen sind undokumentiert (N2). Keine Signatur und keine Attestierung (N4). |
| Migration von komorebi | 5 % | 9.0 | Unverändert. |
| Konsistenz & Feinschliff | 10 % | 8.8 | **Positiv:** CHANGELOG (Unreleased) vollständig und richtig einsortiert (Added/Changed/Fixed). Commit-Texte beschreiben Entscheidungen und Grenzen ehrlich („The real MSI upgrade is not run here“). README-Tabelle und Crate-Liste nachgeführt; `releasing.md` stimmt mit `CLAUDE.md` („Branches und Releases“) überein. **Abzüge:** Commit `8c3e74b` und `settings.md` versprechen „nothing typed is lost“ (N1). Kleinigkeiten (N5). |

**Rechnung:** 0.30·8.9 + 0.20·9.3 + 0.20·8.8 + 0.15·8.7 + 0.05·9.0 + 0.10·8.8
= 2.670 + 1.860 + 1.760 + 1.305 + 0.450 + 0.880 = **8.925 ≈ 8.9**

## Note und Ergebnis

**8.9 / 10 — BESTANDEN** (Schwelle 8.5).

## Status der offenen früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| V2-M1 Upgrade bei laufendem Tessera | **weitgehend behoben** (Rest: echter MSI-Lauf; neu N1, N2) | `common/src/end_session.rs` (Unterscheidung, getestet); Daemon `daemon/src/win/ui.rs:931-955` (wartet nur bei `terminates_process`); fx `fx/src/win/ui.rs:210-231` (regulärer Shutdown mit 0); Bar `bar/src/platform/window.rs:299-312`; Einstellungen `settings/src/session_end.rs` und `ui/mod.rs:676-684, 1281`. Doku `installation.md:246-264`, `daemon.md:36-39`, `settings.md:491-494`, `Tessera.wxs:20-30`. Mechanismus mit dem echten Restart Manager nachgeprüft (Testlauf). |
| V2-M2 Signaturweg/Attestierung | **teilweise behoben**, Rest auf Niedrig herabgestuft (N4) | Falsche Zusage entfernt; `releasing.md:51-81` beschreibt Artifact Signing, SignPath und Cloud-HSM korrekt; `sign.ps1:7-9`, `release.yml:9-13`, `installation.md:69-74`. Nicht umgesetzt: zweiter Modus in `sign.ps1` und `attest-build-provenance`. |
| V2-N3 übersprungene PR-Jobs | **behoben** | `ci.yml:9-13` (`push: [main, dev]`, `pull_request` ohne `if`), alle sechs `if`-Zeilen entfernt; Concurrency `ci.yml:18-22`. |
| V2-N4 Kleinigkeiten | **behoben** | `installation.md:32` (SECURITY.md), `:324-325` („installed build“); `about.hbs:28-30` (`first_of_kind`, mit cargo-about 0.9.2 erzeugt: jede ID genau einmal, alle 9 Übersichtslinks lösen auf); `nightly.yml:52-62`. |
| N10 Versionsressource | **behoben** | `crates/build/src/lib.rs`, fünf `build.rs`. Gebaute Debug-EXEs mit `TESSERA_BUILD_NUMBER=777`: alle fünf mit Tessera / 0.1.0 / 0.1.0.777 / Beschreibung / Hersteller / Copyright / OriginalFilename, `RT_GROUP_ICON` 1 und `RT_VERSION` 1 vorhanden (als Daten geladen, nicht ausgeführt). |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P7v3-N1 – Einstellungen: Der Installer-Pfad prüft weniger als das normale Schließen**
- **Fundstellen:**
  - `crates/settings/src/ui/mod.rs:1281` meldet dem End-Session-Thread nur
    `doc.is_dirty() || raw.has_unapplied()`.
  - Das normale Schließen (`:687-696`) speichert vorher getippte Tastenkombinationen und
    vollständige neue Bindungszeilen (`commit_typed_keys`, `:691`) und fragt dann nach.
  - `installer_requests` (`:676-684`) setzt `allow_close = true`. Damit kehrt
    `close_requests` sofort zurück, und `commit_typed_keys` läuft nie.
- **Folge 1:** Eine Tastenkombination, die im fokussierten Feld getippt, aber noch nicht
  übernommen ist, geht beim Upgrade still verloren. Ebenso eine fertige, noch nicht
  hinzugefügte Bindungszeile.
  - `settings.md:492-493` („also typed text“) und der Commit (`nothing typed is lost`)
    versprechen anderes.
  - Test `installer_drops_a_key_combination_being_typed_bug` schlägt fehl.
- **Folge 2:** Die Entscheidung fällt auf dem End-Session-Thread mit dem Stand des letzten
  Frames. Im nächsten Frame wird sie nicht erneut geprüft.
  - Eine Änderung im Frame, in dem die Nachrichten eintreffen, wird erst am Ende dieses Frames
    gemeldet; das zuvor gesetzte Schließ-Flag gilt trotzdem.
  - Test `close_is_not_rechecked_on_the_ui_thread_bug` schlägt fehl. Das Fenster ist kurz (ein
    Frame), aber es ist genau der Fall, den die Funktion ausschließen soll.
- **Positiv:** Der 10-s-Notausgang ist sicher. `may_exit_now` liest den Zustand neu und feuert
  weder bei ungespeicherten Änderungen noch während eines Speichervorgangs (geprüft).
- **Fix:** In `installer_requests` vor dem Schließen auf dem UI-Thread dieselbe Prüfung wie in
  `close_requests` ausführen: `commit_typed_keys()`, dann `doc.is_dirty() || raw.has_unapplied()`.
  Ist etwas offen, nicht schließen und `INSTALLER_WAITS` zeigen. Zusätzlich
  `!state.typed_keys.is_empty()` in den gemeldeten Zustand aufnehmen, damit schon
  `WM_QUERYENDSESSION` ablehnt.

**P7v3-N2 – Erzwungenes Herunterfahren und Teil-Schließen sind nicht dokumentiert**
- **Erzwungenes Herunterfahren:**
  - Mit `RmForceShutdown` (Windows Installer mit `MSIRMSHUTDOWN=1`) hilft die Ablehnung nicht.
    Meine Probe mit ungespeicherten Änderungen: `RmShutdown` liefert 0 nach 30,1 s, der Prozess
    ist beendet, die Änderungen wären verloren.
  - `installation.md:246-264` nennt `MSIRESTARTMANAGERCONTROL`, aber nicht diesen Fall. Für
    Verteilungen ist das die relevante Eigenschaft.
- **Teil-Schließen:**
  - Schließt ein *fremder* Installer nur fx oder nur die Bar (er ersetzt eine Datei, die nur
    dieser Prozess geladen hat), enden sie mit 0 (`fx/src/win/ui.rs:212-220`,
    `bar/src/platform/window.rs:309`).
  - Der weiterlaufende Daemon startet sie nicht wieder (`supervisor.rs:1-5`, `daemon.md:321`):
    Wallpaper und RGB bleiben aus, bis sich die Konfiguration ändert oder jemand „Restart bar
    and FX“ wählt.
  - Vorher lief fx in diesem Fall ohne Rendering weiter, das war auch nicht besser. Für das
    eigene MSI ist es richtig, weil der Daemon mitgeschlossen und neu gestartet wird.
- **Fix:**
  - Zwei Sätze in `installation.md`.
  - Optional einen eigenen Exit-Code „von einem Installer geschlossen“, den der Supervisor nach
    einer längeren Wartezeit (z. B. 30–60 s) erneut startet.

**P7v3-N3 – `tessera-build` scheitert auf Netzwerkpfaden**
- **Fundstelle:** `crates/build/src/lib.rs:293-295` kanonisiert den Icon-Pfad und entfernt dann
  das Präfix `\\?\`.
  - Für Netzwerkpfade liefert `canonicalize` `\\?\UNC\server\share\…`. Das gilt auch für
    zugeordnete Netzlaufwerke, die es zu UNC auflöst, und für `\\wsl.localhost\…`.
  - Nach dem Entfernen bleibt `UNC\server\share\…`, ein relativer Pfad.
  - `rc.exe` meldet `RC2135 file not found`, und ein MSVC-Build unter Windows bricht hart ab.
- **Nachweis:** reproduziert über `\\localhost\c$` (Test `unc_paths_bug`).
- **Fix:** `\\?\UNC\` auf `\\` abbilden, oder statt `canonicalize` `std::path::absolute`
  verwenden. Der Pfad muss nur absolut sein, nicht kanonisch.

**P7v3-N4 – Rest von V2-M2: keine Attestierung, Signatur weiter nur über PFX**
- **Fundstellen:**
  - `releasing.md:77-81` begründet den Verzicht auf `attest-build-provenance`: Windows werte sie
    nicht aus. Das stimmt.
  - Die Attestierung wäre aber der einzige Herkunftsnachweis gegen ein manipuliertes Release,
    solange nichts signiert ist. Sie wurde in Versuch 1 und 2 empfohlen und kostet etwa zehn
    Zeilen.
  - Die falsche Zusage ist entfernt, deshalb herabgestuft.
- **Fix:** `actions/attest-build-provenance` (SHA-gepinnt, `id-token: write`,
  `attestations: write`) im Publish-Job, Prüfanleitung unter „Verifying a download“.

**P7v3-N5 – Kleinigkeiten**
- **Log-Meldung geht verloren:** `settings/src/lib.rs:113` registriert den Neustart vor der
  Initialisierung des Loggings (`:128`). Ein Fehlschlag (`end_session.rs:106`, nur `debug`)
  landet nirgends.
- **Länge der Befehlszeile:** `register_restart` prüft `RESTART_MAX_CMD_LINE` (1024 Zeichen)
  nicht. Ein sehr langer `--config`-Pfad führt still dazu, dass nichts registriert wird. Eine
  Warnung wäre ehrlicher.
- **ARM64:** `newest_rc` sucht nur im Verzeichnis der Host-Architektur
  (`build/src/lib.rs:182-191, 226-232`). Auf ARM64 mit nur x64-Werkzeugen gibt es keinen
  Rückfall auf `x64`. Der Notausgang `TESSERA_RC` existiert und wird im Fehlertext genannt.
- **Fehlermeldung:** Der fehlgeschlagene `rc.exe`-Aufruf erscheint im `Debug`-Format mit
  verdoppelten Backslashes (`lib.rs:240-244`). Kosmetisch.

## Weitere Prüfpunkte (ohne Befund)

- **Daemon:**
  - Beim Installer kehrt die Fensterprozedur sofort zurück. Die Stopp-Anforderung hat Vorrang
    (`STOP.request`).
  - `Manager::shutdown` stellt die Fenster wieder her, speichert die Sitzung, wartet begrenzt
    auf Stil-Rückgaben und beendet dann die Nachrichtenschleife. Das erledigt der normale
    Stopp-Pfad, die Reihenfolge stimmt.
  - Kein Hänger in der Fensterprozedur. Am Sitzungsende bleibt das bestehende Warten (4 s).
- **fx:** `EndAction::Exit` stößt nur `UiEvent::Shutdown(EXIT_OK)` an, die Prozedur blockiert
  nicht. Am Sitzungsende bleibt der synchrone Pfad (LEDs aus).
- **Bar:** Das Verhalten ist unverändert richtig: AppBar freigeben, `post_quit(OK)`.
- **Einstellungen:**
  - Das versteckte Fenster ist ein echtes Top-Level-Fenster (kein Message-only-Fenster) mit
    eigener Nachrichtenschleife.
  - Sein Titel „Tessera Settings (session)“ kollidiert nicht mit der Einzelinstanz-Suche, die
    den Titel exakt vergleicht (`platform/windows.rs:133`).
  - winit 0.30.13 behandelt die Nachrichten nicht (keine Fundstelle im Quelltext). Das Fenster
    von eframe stimmt per `DefWindowProc` zu, die Ablehnung kommt also allein vom versteckten
    Fenster. Das reicht, wie die RM-Probe zeigt.
- **`EndSession`:**
  - Die Flags entsprechen dem SDK: `ENDSESSION_CLOSEAPP` 0x1, `ENDSESSION_CRITICAL` 0x40000000,
    `ENDSESSION_LOGOFF` 0x80000000.
  - Die obere Hälfte des `LPARAM` wird ignoriert; `wParam == 0` bedeutet abgebrochen.
- **Build-Skript:**
  - Keine Netzwerk- und keine Registry-Schreibzugriffe; gelesen wird nur per `reg query`
    (32-Bit-Ansicht, `KitsRoot10`).
  - `rerun-if-env-changed` für `TESSERA_BUILD_NUMBER` und `TESSERA_RC`; die Version löst über
    die Paket-ID einen Neulauf aus.
  - Auf Nicht-Windows-Zielen geschieht nichts.
  - UTF-8 mit `#pragma code_page(65001)` funktioniert mit Umlauten in Pfad und Beschreibung
    (geprüft).
- **Workflows:**
  - `contents: read` global, `write` nur im Publish-Job.
  - Kein `pull_request_target`, Forks laufen ohne Secrets.
  - Der Hinweis „Security updates always target the default branch“ in `dependabot.yml` ist
    korrekt.

## Testlauf

- **Arbeitskopie:** `git merge --ff-only dev` → `c04396e`.
- **Statische Prüfungen:**
  - `cargo fmt --all -- --check`: ok.
  - `cargo +1.97.0 clippy --workspace --all-targets --locked -- -D warnings`: ok. Die
    `build.rs` liefen dabei mit; `rc.exe` wurde ohne Entwickler-Prompt über die Registry
    gefunden (SDK 10.0.22621.0).
  - `RUSTDOCFLAGS=-D warnings cargo +1.97.0 doc --workspace --no-deps --locked`: ok.
- **Tests der betroffenen Crates:**
  - `cargo test -p tessera-build`: 7 Unit-Tests ok.
  - `cargo test -p tessera-settings -- --skip not_running_is_detected_quickly --skip jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`:
    184 Unit-Tests und alle Integrationstests (75) ok.
  - `cargo test -p tessera-common --lib -- --skip autostart::tests::registry`: 27 ok, darunter
    6 zu `end_session`.
  - `cargo test -p tessera-daemon --lib -- win::ui::tests supervisor`: 8 ok.
  - `cargo test -p tessera-fx --lib -- win::ui::tests`: 1 ok.
- **Eigene Tests** (vorübergehend eingehängt, danach entfernt):
  - `review-tests/phase-7-attempt-3-build.rs`:
    - `scenarios` ok: Umlaute und Leerzeichen in den Pfaden, `FILEVERSION`/`FILEFLAGS` in der
      `.res` geprüft, fehlender Compiler unter MSVC mit Fehler, unter GNU nur Warnung, andere
      Betriebssysteme, ungültige Version.
    - `unc_paths_bug` schlägt fehl (N3).
  - `review-tests/phase-7-attempt-3-settings.rs`:
    - ok: Roundtrip der Neustartzeile durch `CommandLineToArgvW` (Umlaute, Leerzeichen,
      abschließender Backslash, Anführungszeichen, UNC, relativ) und Win32-End-to-End über das
      versteckte Fenster (`SendMessageW` nur an das eigene Fenster).
    - zwei `_bug`-Tests schlagen fehl (N1).
  - **Restart-Manager-Probe** (`review-tests/phase-7-attempt-3-rm.ps1`, nur gegen den eigenen
    Testprozess; `RmShutdown` erst, nachdem `RmGetList` genau diesen Prozess meldete):

    | Fall | `RmShutdown` | Beobachtung |
    |---|---|---|
    | nichts ungespeichert | 0 nach 10,1 s | Schließ-Flag nach 0,4 s; der Notausgang beendet den Prozess nach 10 s mit 0 |
    | ungespeichert | 351 (`ERROR_FAIL_SHUTDOWN`) nach 0,2 s | abgelehnt, der Prozess läuft weiter |
    | ungespeichert, `RmForceShutdown` | 0 nach 30,1 s | der Prozess wird beendet (N2) |

    Der Testprozess ist eine Konsolenanwendung (RM-Typ 5). Die echte `tessera-settings.exe`
    ist eine GUI-Anwendung. Die Nachrichten erreichten das versteckte Fenster trotzdem; für die
    GUI-Anwendung gilt das erst recht.
- **Versionsressourcen:** `cargo build --workspace` mit `TESSERA_BUILD_NUMBER=777`;
  `(Get-Item).VersionInfo` aller fünf EXEs; `FindResource(RT_GROUP_ICON/RT_VERSION, 1)` mit
  `LOAD_LIBRARY_AS_DATAFILE`. Alles vorhanden und korrekt, nichts ausgeführt.
- **`actionlint` 1.7.7:** Windows-Archiv gegen die veröffentlichte Prüfsumme geprüft; über alle
  drei Workflows keine Befunde. `Tessera.wxs` ist wohlgeformtes XML.
- **`cargo-about` 0.9.2:** Das Archiv entspricht dem gepinnten SHA-256 aus `release.yml`.
  `generate --locked --fail`: 172 KB, jede `id` genau einmal, alle 9 Übersichtslinks haben ein
  Ziel, kein `tessera-build`.
- **Nicht ausgeführt** (Vorgaben des Auftraggebers): kein MSI, kein Start der Tessera-Programme,
  keine Nachrichten an laufende Tessera-Fenster, kein Pipe-Zugriff, keine Registry-Tests. Kein
  GNU-Toolchain installiert, `windres` daher ungeprüft.

## Nur mit echtem MSI- oder CI-Lauf prüfbar

1. **Upgrade per MSI bei laufendem Tessera** (Checkliste in `HANDOFF.md`):
   - volle Oberfläche und `/qn`;
   - Einstellungen offen, mit und ohne ungespeicherte Änderungen (gibt es „Retry“?);
   - zwei angemeldete Benutzer; Installation als `SYSTEM` (`psexec -s`);
   - ein laufendes `tesserac log -f`: Es ist eine Konsolenanwendung ohne Fenster und gibt
     `tesserac.exe` nicht von selbst frei.
2. **Rechte nach dem Neustart:** Mit welchen Rechten startet Windows Daemon und Einstellungen
   neu, wenn das MSI erhöht läuft? Ein ungewollt erhöhter Daemon würde Companions und
   `exec`-Befehle erhöht starten.
3. **Dateiversionsregeln:** Seit N10 sind die EXEs versionierte Dateien, Windows Installer
   wendet jetzt seine Dateiversionsregeln an. Zu prüfen:
   - ein lokal gebautes MSI (Build-Feld 0) über einem CI-Build derselben Version;
   - zweimal dieselbe Dateiversion.

   Bei `RemoveExistingProducts` nach `InstallValidate` (Standard von `MajorUpgrade`) können
   Dateien mit gleicher oder niedrigerer Version beim Kosten ausgelassen werden (vermutet, nicht
   belegt). CI-Builds sind wegen der steigenden Run-Nummer nicht betroffen.
4. **Neustartfähige Apps:** Startet Windows mit der Option „Neustartfähige Apps automatisch
   speichern …“ die neu registrierte Einstellungsanwendung nach der Anmeldung wieder? Setzt es
   dabei `ENDSESSION_CLOSEAPP`? Dann nähme der Daemon beim Herunterfahren den Weg ohne Warten.
5. **CI:**
   - Tag-auf-`main`-Prüfung im echten Release-Lauf;
   - PR `dev` → `main` mit allen Jobs als Required Checks;
   - Dependabot-PRs auf `dev`;
   - WiX-Build mit den versionierten EXEs.

## Was für eine höhere Note nötig wäre

1. **N1:** dieselbe Prüfung wie beim normalen Schließen im Installer-Pfad, auf dem UI-Thread.
2. **N2, N4:** zwei Doku-Sätze und die Attestierung.
3. **N3:** UNC-Präfix korrekt behandeln.
4. **Upgrade:** den echten MSI-Lauf durchführen und die Doku vom Vorbehalt befreien.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Umsetzung gegen die verbleibenden
  Befunde abgewogen und gewichtet gemittelt (8.925).
- **Warum nicht niedriger:**
  - Beide mittleren Befunde aus Versuch 2 sind im Kern erledigt. V2-M1 ist in Code und Doku
    umgesetzt, der Mechanismus ist mit dem echten Restart Manager belegt. Bei V2-M2 ist die
    irreführende Zusage beseitigt.
  - N10, V2-N3 und V2-N4 sind vollständig behoben und nachgeprüft: EXE-Ressourcen,
    `actionlint`, `cargo-about`.
  - Statische Prüfungen und Tests sind grün.
- **Warum nicht höher:**
  - Ein dokumentiertes Versprechen („nothing typed is lost“) hält in einem kleinen Fall nicht
    (N1).
  - Zwei für Verteilungen relevante Fälle fehlen in der Doku (N2).
  - Das Build-Skript bricht auf Netzwerkpfaden (N3).
  - Die Attestierung fehlt weiter (N4).
  - Der echte MSI-Lauf steht noch aus.
- **Ergebnis:** 8.9, über der Schwelle von 8.5, also **BESTANDEN**.

# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 7, Nachprüfung: Buildnummer in der Versionsanzeige)
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde der Commit `ea8149b` („fix: findings of review phase 7 attempt 6 (build number
everywhere)“) als `git diff a80ce4d ea8149b`, im Arbeitsbaum `/home/user/windowmanager`
(HEAD = `ea8149b`). Die Berichtsdateien selbst habe ich nicht bewertet. Reviewer: unabhängiger
Review-Agent, Reasoning high. Kriterien, Gewichte und Strenge sind die aus den Versuchen 1 bis 6.
Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-7-attempt-7.rs`.

**Die Behebung:**

- `Response::pong` nimmt die Version als Parameter (`crates/ipc/src/lib.rs:191-196`). Daemon
  (`crates/daemon/src/manager.rs:1213`) und fx (`crates/fx/src/control.rs:392`,
  `crates/fx/src/service.rs:1449`) antworten mit `tessera_common::display_version()`.
- Der Updater füllt `UpdateStatus::build` selbst (`crates/daemon/src/updater.rs:270`) und gibt
  dem Dialog `self.status.installed()` (`:454`). Der Doc-Kommentar von `System::confirm`
  (`:92-94`) sagt das.
- `docs/ipc.md:158-160,168,275` beschreibt `build` mit Beispiel und das Feld `version` von
  `pong`.
- Die Review-Tests aus Versuch 6 laufen als `crates/common/src/review_p7a6.rs`.

### Zusammenfassung

- **N1 ist behoben.** Alle Anzeigen, die aus `Pong.version` stammen, zeigen jetzt die
  Buildnummer:
  - der Statusknopf der Titelleiste (`settings/src/ui/chrome.rs:217-218`);
  - der Status-Badge (`settings/src/ui/mod.rs:226-227`);
  - „Tessera … started“ (`settings/src/worker.rs:503`);
  - `tesserac ping` (`cli/src/main.rs:424`).
  - Der Daemon-Test `ipc_commands_queries_and_errors` (`manager/tests.rs:727-728`) vergleicht
    den Text des Ping mit `display_version()`. Er ist grün, auch mit `TESSERA_BUILD_NUMBER=25`.
- **IPC-Kompatibilität ist gegeben.**
  - Form und Typ von `Pong` sind unverändert (`version: String`). `protocol` bleibt
    `PROTOCOL_VERSION` = 1, und das ist richtig, weil sich nur ein freier Text ändert.
  - Ein alter Client liest `"0.6.0 (build 25)"` ohne Fehler. Ein neuer Client zeigt bei einem
    alten Daemon `0.6.0`. Belegt mit `ok_pong_is_compatible_in_both_directions`.
  - Ich habe alle Leser von `Pong.version` geprüft: `settings/src/backend/ipc.rs:94,115`,
    `cli/src/main.rs:424` und die Tests. Keiner parst die Version, keiner vergleicht sie, alle
    zeigen sie nur an. Es gibt keinen Semver-Vergleich zwischen Einstellungen und Daemon.
  - `scry-toolbar` hat ein eigenes IPC (`scry_ipc`) und ist nicht betroffen.
- **Der Updater vergleicht weiter die Cargo-Version.**
  - `manager.rs:1726` übergibt `CARGO_PKG_VERSION`. `offered`/`select_release` arbeiten mit
    `self.current` (geparst aus diesem Text, `updater.rs:245,365,408,413`).
  - `status.current` bleibt `0.2.0` bzw. `0.6.0`. Nur der Text für den Dialog trägt die
    Buildnummer. Belegt mit
    `ok_the_dialog_names_the_build_and_the_comparison_keeps_the_cargo_version`: Release 0.2.1
    wird über 0.2.0 angeboten, der Dialog erhält `0.2.0 (build 25)` bzw. `0.2.0`.
- **N2 ist behoben.**
  - `UpdateStatus::installed()` (`config/src/update.rs:427-432`) ergibt für den laufenden
    Build denselben Text wie `display_version()` (`ok_installed_matches_display_version`, ohne
    und mit 25).
  - `manager.rs:1791` setzt `build` weiterhin auch selbst. Das ist nötig für den Fall, dass
    der Updater nicht läuft (Ersatzstatus `:1779-1785`).
- **N3 ist behoben.** Feld, Bedeutung, `null` für lokale Builds und das Beispiel `"build":57`
  stehen in `docs/ipc.md`, dazu die Tabellenzeile von `pong`.
- **Keine für Nutzer sichtbare Versionsanzeige ohne Buildnummer ist übrig.**
  - `CARGO_PKG_VERSION` bleibt nur im Vergleich des Updaters, in `status.current` und in den
    User-Agents (`daemon/src/win/http.rs:126`, `bar/src/platform/weather.rs:18`,
    `bar/src/platform/lyrics.rs:31`, `fx/src/win/mod.rs:167`). Alles bewusst.
  - Die Meldung „Tessera {v} is available“ nennt die neue Version, nicht die installierte.
- **Rest:** drei kleine Punkte.
  - Die Liste der Anzeigen in `releasing.md` und im CHANGELOG ist nicht nachgezogen (N1).
  - Im Status-Badge entstehen doppelte Klammern (N2).
  - Der Text an `confirm` und der Ping von fx sind in den regulären Tests nicht abgedeckt (N3).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.9 | **Stark:** <ul><li>`docs/ipc.md` beschreibt `build` genau: vierte Stelle der Dateiversion, `null` bei lokalem Build, Anzeige `current (build N)`. Dazu das Beispiel und die Zeile von `pong` mit `0.2.0 (build 57)`.</li><li>Die Doc-Kommentare von `Response::pong` und `System::confirm` sagen, was übergeben wird und dass Clients den Text nur anzeigen.</li></ul>**Abzug:** <ul><li>Die Tabelle „Version numbers“ in `docs/releasing.md:60` und der CHANGELOG-Eintrag (`CHANGELOG.md:49-52`) zählen die Stellen mit Buildnummer auf. Titelleiste und Badge der Einstellungen, „… started“ und `tesserac ping` fehlen dort, obwohl sie jetzt dazugehören (N1).</li></ul> |
| CI-Qualität | 20 % | 9.2 | <ul><li>Der Workflow ist unverändert. Die neuen Prüfungen sind build-unabhängig: Vergleich mit `display_version()`, nicht mit einem festen Text.</li><li>Mit `TESSERA_BUILD_NUMBER=25`, wie im Release-Workflow gesetzt, sind alle Tests grün.</li><li>Die Tests aus Versuch 6 sind in die reguläre Suite übernommen.</li></ul>**Abzug:** Der Release-Workflow ist weiter nie gelaufen (privates Repository). |
| Release/Paketierung | 20 % | 9.2 | <ul><li>Die Anzeige folgt an allen Stellen der FileVersion bzw. der MSI-Version.</li><li>Der Updater vergleicht unverändert die Cargo-Version, nur der Dialogtext trägt den Build.</li><li>`protocol` bleibt richtigerweise 1.</li></ul>**Abzug:** Der echte MSI-Lauf fehlt weiter. |
| Enterprise-Readiness | 15 % | 9.1 | <ul><li>Der Anlass ist jetzt vollständig gelöst: Der Auftraggeber sieht den Testbuild an der sichtbarsten Stelle (Titelleiste der Einstellungen), außerdem im Tray, im Update-Dialog des Trays, bei `tesserac ping`, `--version` und `update status`.</li><li>Die Änderung ist rückwärtskompatibel, in beide Richtungen.</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Nicht betroffen. |
| Konsistenz & Feinschliff | 10 % | 8.8 | **Positiv:** <ul><li>Eine Quelle für den Text (`display_version`). `installed()` ergibt nachweislich denselben Text.</li><li>Kleiner, gezielter Diff. `fmt` und Clippy (Linux und `x86_64-pc-windows-gnu`) sind sauber.</li></ul>**Abzüge:** <ul><li>Der Badge zeigt „Tessera is running (0.6.0 (build 25))“ mit doppelten Klammern (N2).</li><li>Kein regulärer Test prüft den Text, den `confirm` bekommt: Die Attrappe ignoriert `_current`. Der Ping von fx wird nur auf `Pong { .. }` geprüft (N3).</li></ul> |

**Rechnung:** 0.30·8.9 + 0.20·9.2 + 0.20·9.2 + 0.15·9.1 + 0.05·9.0 + 0.10·8.8
= 2.670 + 1.840 + 1.840 + 1.365 + 0.450 + 0.880 = **9.045 ≈ 9.0**

## Status der Befunde aus Versuch 6

| Befund | Status | Beleg |
|---|---|---|
| P7v6-N1 (Mittel): Titelleiste der Einstellungen und `tesserac ping` ohne Buildnummer | **behoben** | `ipc/src/lib.rs:194-196`, `manager.rs:1213`, `fx/src/control.rs:392`, `fx/src/service.rs:1449`. Test `manager/tests.rs:727-728`. Alle vier Anzeigen lesen `Pong.version`. Kompatibilität mit `ok_pong_is_compatible_in_both_directions` belegt. |
| P7v6-N2 (Niedrig): Update-Dialog des Trays ohne Buildnummer | **behoben** | `updater.rs:270,454`. `win/update.rs:104` bekommt jetzt `installed()`. Belegt mit `ok_the_dialog_names_the_build_and_the_comparison_keeps_the_cargo_version` und `ok_installed_matches_display_version`. Der Dialog selbst ist Windows-Code; unter Linux nur über die Attrappe prüfbar. |
| P7v6-N3 (Niedrig): `build` fehlt in `docs/ipc.md` | **behoben** | `docs/ipc.md:158-160` (Beschreibung), `:168` (Beispiel), `:275` (`pong`). |

Weiter offen aus früheren Versuchen: der echte MSI-Lauf (Upgrade bei laufendem Tessera, Rechte,
`SYSTEM`, Abgleich der Anzeige mit der MSI-Version) und die Attestierung nach der ersten
Veröffentlichung.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P7v7-N1 – Die Aufzählung der Anzeigen mit Buildnummer ist nicht nachgezogen**
  (`docs/releasing.md:60`, `CHANGELOG.md:49-52`).
  - Beide nennen nur Tray, `--version`, `tesserac update status` und die Seite Updates.
  - Seit `ea8149b` gehören dazu auch:
    - Statusknopf und Badge der Einstellungen;
    - die Meldung „Tessera … started“;
    - `tesserac ping`;
    - der Update-Dialog des Trays;
    - die Antwort `pong` (auch von `tessera-fx`).
  - Gerade die Titelleiste war der Anlass. Ein Halbsatz in beiden Stellen reicht, z. B. „the
    status in the settings app's title bar, `tesserac ping`, the tray's update dialog“.
- **P7v7-N2 – Doppelte Klammern im Status-Badge** (`crates/settings/src/ui/mod.rs:227`).
  - `format!("⏺ {} ({version})", …)` ergibt bei einem nummerierten Build „⏺ Tessera is running
    (0.6.0 (build 25))“.
  - Der Statusknopf (`chrome.rs:218`, „Running 0.6.0 (build 25)“), `ping` und „… started“ sind
    ohne Klammerung um die Version und lesen sich sauber.
  - Vorschlag: „Tessera {version} is running“ wie bei `tesserac ping` oder ein Trenner statt
    der äußeren Klammern. Rein kosmetisch.
- **P7v7-N3 – Der Text an `confirm` und der Ping von fx sind nicht regulär getestet**
  (`crates/daemon/src/updater/tests.rs:86`, `crates/fx/src/service/tests.rs:662`,
  `crates/fx/src/control.rs:587-590`).
  - Die Attrappe `FakeSystem::confirm` ignoriert `_current`. Ein Rückfall auf
    `&self.status.current` bliebe unbemerkt.
  - Die beiden fx-Tests prüfen nur `Response::Pong { .. }`, nicht den Text.
  - Mein Test `ok_the_dialog_names_the_build_and_the_comparison_keeps_the_cargo_version` deckt
    den Updater ab und kann übernommen werden. Für fx reicht ein
    `assert_eq!(version, tessera_common::display_version())`.

### Hinweise (kein Befund)

- `manager.rs:1791` setzt `build` zusätzlich zum Updater. Das ist kein Doppel, sondern nötig
  für den Ersatzstatus ohne laufenden Updater (`:1779-1785`).
- Die Testserver in `ipc/tests/robustness.rs:45` und `windows_pipe.rs:42` übergeben
  `env!("CARGO_PKG_VERSION")`. Das ist passend, weil `tessera-ipc` nicht von `tessera-common`
  abhängt und die Tests den Text nicht auswerten.
- Der Statusknopf der Titelleiste wird mit „(build 25)“ etwa 60 px breiter. Die Breite wird aus
  dem Galley berechnet (`chrome.rs:233-234`), es wird also nichts abgeschnitten. Sichtprüfung
  unter Windows steht aus.

## Testlauf

- **Arbeitsbaum:** `ea8149b`; danach außer den zwei neuen Dateien unverändert (`git status`).
- **Statische Prüfungen:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy -j 2 --no-deps -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-ipc -p tessera-fx --lib --tests -- -D warnings`:
    sauber.
  - `cargo clippy -j 2 --no-deps -p tessera-common --lib --tests -- -D warnings -A clippy::needless_return`:
    sauber.
  - `cargo clippy -j 2 --no-deps --target x86_64-pc-windows-gnu -p tessera-common -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-settings -p tessera-ipc -p tessera-fx --all-targets -- -D warnings`:
    sauber (nur die bekannten Warnungen der Build-Skripte zu fehlendem `windres`).
- **Tests:**
  - `cargo test -j 2 -p tessera-common -p tessera-ipc -p tessera-daemon -p tessera-cli -p tessera-config`:
    895 grün, 0 rot, 6 ignoriert; mit `TESSERA_BUILD_NUMBER=25` ebenso. Darin enthalten sind
    die 4 übernommenen Tests `review_p7a6`.
  - `cargo test -j 2 -p tessera-fx --lib`: 273 grün, 1 rot. Rot ist nur der bekannte,
    vorbestehende `service::tests::deciding_never_waits_for_media_files`.
  - `cargo test -j 2 -p tessera-settings --lib`: 465 grün, 1 ignoriert.
- **Programm:** `TESSERA_BUILD_NUMBER=25 cargo run -p tessera-cli -- --version` ergibt
  `tesserac 0.6.0 (build 25)`.
- **Eigene Tests:**
  - **Einbindung:** `review-tests/phase-7-attempt-7.rs`, vorübergehend als
    `crates/daemon/src/updater/review_p7a7.rs` mit `#[cfg(test)] mod review_p7a7;` am Ende von
    `updater.rs`, danach entfernt. Clippy (`-p tessera-daemon --tests -D warnings`) war damit
    sauber.
  - **Ergebnis:** 3 grün, ohne Variable und mit `TESSERA_BUILD_NUMBER=25`:
    - `ok_the_dialog_names_the_build_and_the_comparison_keeps_the_cargo_version`;
    - `ok_installed_matches_display_version`;
    - `ok_pong_is_compatible_in_both_directions`.
- **Nicht ausgeführt:**
  - kein MSI und kein Start von Daemon oder Einstellungen, also keine Sicht auf Titelleiste,
    Badge und Tray-Dialog;
  - kein Release-Workflow.

## Was für 8.5 fehlt

Keine Punkte offen; die Note liegt mit 9.0 über der Schwelle. Empfohlen:

1. **N1:** `releasing.md:60` und den CHANGELOG-Eintrag um Titelleiste/Badge der Einstellungen,
   `tesserac ping` und den Update-Dialog des Trays ergänzen.
2. **N2:** im Badge die doppelte Klammer vermeiden.
3. **N3:** `review-tests/phase-7-attempt-7.rs` übernehmen und den fx-Ping-Test auf den Text
   erweitern.

## Begründung der Note

- **Warum bestanden:**
  - Alle drei Befunde aus Versuch 6 sind behoben, gezielt und mit kleinem Diff.
  - Die Titelleiste der Einstellungen, der eigentliche Anlass, zeigt den Build.
  - Das IPC bleibt in beide Richtungen kompatibel. Kein Client wertet `Pong.version` aus.
  - Der Updater vergleicht unverändert die Cargo-Version.
- **Warum nicht höher:**
  - Die Aufzählung in `releasing.md` und im CHANGELOG ist nicht nachgezogen.
  - Im Badge stehen doppelte Klammern.
  - Zwei der neuen Wege (Dialogtext, fx-Ping) sind in den regulären Tests nicht abgedeckt.
- **Ergebnis:** 9.0 liegt über der Schwelle von 8.5, also **BESTANDEN**.

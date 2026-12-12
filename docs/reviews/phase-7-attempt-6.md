# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 6, Nachtrag: Buildnummer in der Versionsanzeige)
**Note: 8.9 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde der Commit `a80ce4d` („feat: show the build number with the version“) im
Arbeitsbaum `/home/user/windowmanager` (HEAD = `a80ce4d`). Reviewer: unabhängiger
Review-Agent, Reasoning high. Kriterien, Gewichte und Strenge sind die aus den Versuchen 1 bis 5.
Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-7-attempt-6.rs`.

**Anlass:** Der Auftraggeber hat den Testbuild 0.6.0.25 installiert, Tessera zeigte aber nur
„0.6.0“. Die Cargo-Version bleibt bis zum Release 0.6.0. Testbuilds unterscheiden sich nur in
`TESSERA_BUILD_NUMBER`, der vierten Stelle von FileVersion und MSI-Version.

**Die Änderung:**

- `tessera_common::display_version()` (`crates/common/src/lib.rs:24-29`) ergibt
  `0.6.0 (build 25)`, bei einem lokalen Build nur `0.6.0`.
- `build_number()` (`:33-36`) liefert die Buildnummer allein. `version()` (`:41-43`) hängt
  zusätzlich die Revision an.
- Die Anzeige erscheint an diesen Stellen:
  - im Tray: Tooltip (`manager.rs:2035`, `win/tray.rs:100`) und Menükopf (`win/tray.rs:185`);
  - bei `--version` von `tessera`, `tesserac` und `tessera-settings`;
  - in `tesserac update status` und `update check` (`cli/src/main.rs:607-613`,
    `cli/src/format.rs:184`);
  - auf der Seite Updates der Einstellungen (`settings/src/ui/updates.rs:163,183`).
- `UpdateStatus` (IPC) bekommt das Feld `build: Option<u16>` (`config/src/update.rs:381-383`)
  und `installed()` (`:423-433`).

### Zusammenfassung

- **Die Buildnummer stimmt mit `tessera_build::file_version` überein.**
  - Für alle Zahlen gilt dieselbe Rechnung: modulo 65536, Leerraum wird entfernt, ein `+` ist
    erlaubt, 0 heißt lokaler Build.
  - Belegt mit dem echten `file_version`, das ich per `#[path]` eingebunden habe
    (`ok_numbers_agree_with_the_file_version`).
  - Werte, die keine Zahl sind, bricht `file_version` mit einem Fehler ab (auf MSVC schlägt der
    Build fehl). `parse_build` liefert dafür `None`. Das ist folgenlos.
- **Cargo baut bei geändertem `TESSERA_BUILD_NUMBER` neu.**
  - Die Dep-Info von `tessera-common` enthält `# env-dep:TESSERA_BUILD_NUMBER`.
  - `tesserac --version` ergab nacheinander `0.6.0`, `0.6.0 (build 25)`, `0.6.0 (build 26)`,
    `(build 1)` bei 65537 und wieder `0.6.0` bei 0 bzw. ohne Variable, jeweils ohne `cargo clean`.
  - `tessera --version` und `tessera-settings --version` zeigen mit 25 `… 0.6.0 (build 25)`.
- **IPC-Kompatibilität ist gegeben.**
  - `UpdateStatus` hat `#[serde(default)]` auf der Struktur und kein `deny_unknown_fields`.
  - Ein alter Client ignoriert `build`. Ein neuer Client liest von einem alten Daemon `None`
    und zeigt nur die Version.
- **Updater und User-Agents bleiben richtigerweise unverändert:**
  - `manager.rs:1726` übergibt dem Updater weiter `CARGO_PKG_VERSION`. `0.6.0 (build 25)` ließe
    sich nicht als Version parsen.
  - Die User-Agents (`daemon/src/win/http.rs:126`, `bar/src/platform/weather.rs:18`,
    `bar/src/platform/lyrics.rs:31`, `fx/src/win/mod.rs:167`) behalten die Cargo-Version.
- **Release-CI:** `release.yml` setzt `TESSERA_BUILD_NUMBER` vor `cargo test --workspace`. Ich
  habe die Tests der fünf betroffenen Crates auch mit `TESSERA_BUILD_NUMBER=25` laufen lassen:
  alle grün.
- **Nicht vollständig: Eine dauernd sichtbare Versionsanzeige zeigt die Buildnummer weiter
  nicht.**
  - Gemeint ist der Knopf „Running 0.6.0“ in der Titelleiste der Einstellungen. Ebenso fehlt
    die Nummer im Status-Badge, in „Tessera 0.6.0 started“ und in `tesserac ping`.
  - Alle diese Anzeigen stammen aus `Pong.version`, und das ist weiter `CARGO_PKG_VERSION`
    (P7v6-N1, Mittel).
- Dazu kommen zwei kleinere Punkte: der Dialog des Trays (N2) und `docs/ipc.md` (N3).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.8 | **Stark:** <ul><li>`docs/releasing.md:56-63` trennt sauber zwei Gruppen. Die erste sind Tag, `Cargo.toml`, ProductVersion und der Vergleich des Updaters. Die zweite sind Tray, `--version`, `update status` und die Seite Updates mit `(build <run number>)`. Dazu: „a local build shows `0.2.0-rc.1`“.</li><li>Der CHANGELOG-Eintrag unter *Unreleased → Changed* ist genau.</li><li>Die Doc-Kommentare in `common/src/lib.rs` nennen Modulo 65536 und den Bezug zu `tessera-build`.</li></ul>**Abzüge:** <ul><li>`docs/ipc.md:153-175` beschreibt die Felder von `update-status` und gibt ein JSON-Beispiel. Das neue Feld `build` fehlt in beiden (N3).</li><li>Die Tabelle in `releasing.md` erwähnt den Ping (Titelleiste der Einstellungen, `tesserac ping`) nicht. Sie stimmt damit zwar zum Code, aber gerade dort fehlt die Buildnummer (N1).</li></ul> |
| CI-Qualität | 20 % | 9.2 | <ul><li>Der Workflow ist unverändert und passt: `TESSERA_BUILD_NUMBER=$build` mit `$build = run_number % 65536` (`release.yml:90-96`) ist dieselbe Rechnung wie in `parse_build`.</li><li>Der Testschritt läuft mit gesetzter Variable. Die Tests vertragen das; ich habe das mit `TESSERA_BUILD_NUMBER=25` nachgeprüft.</li><li>`this_build_shows_the_cargo_version_first` prüft für beide Fälle nur Beziehungen, also nichts, was vom Build abhängt.</li></ul>**Abzug:** Der Release-Workflow ist weiter nie gelaufen (privates Repository). |
| Release/Paketierung | 20 % | 9.1 | <ul><li>Die Anzeige folgt der FileVersion bzw. der MSI-Version: 0.6.0.25 ergibt `0.6.0 (build 25)`, 0 ergibt keinen Zusatz.</li><li>Das Rebuild-Tracking über `option_env!` ist belegt (env-dep in der Dep-Info, Versuch mit 25/26/65537/0).</li><li>`display_version` wird einmal berechnet (`LazyLock`, MSRV 1.89 reicht) und ist `&'static str`, wie es `clap` für `version =` braucht.</li></ul>**Abzug:** Der echte MSI-Lauf fehlt weiter (Abgleich der Programme- und Features-Anzeige mit dem Tray). |
| Enterprise-Readiness | 15 % | 8.6 | **Stark:** Support und Tester erkennen den Build jetzt an diesen Stellen: Tray, `--version` aller fünf Programme (bar/fx über `version()`), `tesserac update status --json` (`build`) und Seite Updates. **Abzug:** <ul><li>Die Titelleiste der Einstellungen zeigt dauerhaft „Running 0.6.0“. Laut `docs/settings.md:42` ist das „a small button with its version“.</li><li>Die Anzeige stammt aus dem Ping des Daemons, ohne Buildnummer. Gerade dort schaut ein Nutzer zuerst. Das ist die Lage, die den Nachtrag ausgelöst hat (N1).</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Nicht betroffen. |
| Konsistenz & Feinschliff | 10 % | 8.6 | **Positiv:** <ul><li>Eine zentrale Funktion mit Unit-Tests (Modulo, 0, Nicht-Zahlen, Revision).</li><li>`UpdateStatus::installed()` ist getestet, auch das Lesen ohne Feld.</li><li>Ein CLI-Format-Test und eine Prüfung im Daemon-Test (`tests_update.rs:36`).</li><li>Clippy (Linux und `x86_64-pc-windows-gnu`) und `fmt` sind sauber.</li></ul>**Abzüge:** <ul><li>Uneinheitliche Texte. Die Bestätigung in den Einstellungen sagt „Installed is Tessera 0.6.0 (build 25)“. Der gleichwertige Dialog des Trays sagt „Installed is Tessera 0.6.0“ (N2).</li><li>Die Seite Updates zeigt den Build, der Statusknopf derselben Anwendung nicht (N1).</li></ul> |

**Rechnung:** 0.30·8.8 + 0.20·9.2 + 0.20·9.1 + 0.15·8.6 + 0.05·9.0 + 0.10·8.6
= 2.640 + 1.840 + 1.820 + 1.290 + 0.450 + 0.860 = **8.900 ≈ 8.9**

## Status früherer offener Punkte

Versuch 5 hatte keine Befunde. Die Hinweise und die offenen Prüfungen von dort:

| Punkt | Status | Beleg |
|---|---|---|
| Hinweis: Wortlaut `INSTALLER_WAITS` und Doku verschieden | nicht betroffen, unverändert | `a80ce4d` ändert weder `strings.rs` noch die Installationsdoku. |
| Hinweis: zwei Installer-Versuche kurz nacheinander | nicht betroffen, unverändert | `session_end.rs` ist unverändert. |
| Echter MSI-Lauf (Upgrade bei laufendem Tessera, Rechte, `SYSTEM`) | offen | Nur auf Windows mit MSI prüfbar. Neu dazu: Tray und `--version` gegen die MSI-Version des installierten Builds abgleichen. |
| Attestierung erst nach Veröffentlichung prüfbar | offen | Unverändert. |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

- **P7v6-N1 – Die Titelleiste der Einstellungen und `tesserac ping` zeigen weiter nur „0.6.0“**
  (`crates/ipc/src/lib.rs:194`; Anzeige in `crates/settings/src/ui/chrome.rs:217-218`,
  `crates/settings/src/ui/mod.rs:226-227`, `crates/settings/src/worker.rs:503`,
  `crates/cli/src/main.rs:424`).
  - **Ursache:** `Response::pong()` antwortet mit `env!("CARGO_PKG_VERSION")`. Daraus entstehen
    vier Anzeigen:
    - der dauernd sichtbare Statusknopf „Running 0.6.0“ in der Titelleiste der Einstellungen;
    - der Status-Badge „Tessera is running (0.6.0)“;
    - die Meldung „Tessera 0.6.0 started“;
    - `tesserac ping` mit „Tessera 0.6.0 is running“.
  - **Folge:**
    - Auf der Seite Updates derselben Anwendung steht zugleich „Installed: Tessera 0.6.0
      (build 25)“.
    - Der Auftrag des Nachtrags war, dass der Nutzer den Testbuild erkennt. Das ist an der
      sichtbarsten Stelle der Einstellungen nicht erfüllt.
    - Der CHANGELOG nennt diese Stelle nicht, ein Nutzer erwartet sie aber.
  - **Behebung:**
    - Der Daemon (und `tessera-fx`) beantwortet `Ping` mit `tessera_common::display_version()`.
      Ein Weg ist, dass `Response::pong` die Version als Parameter bekommt, weil `tessera-ipc`
      nicht von `tessera-common` abhängt. Ein anderer ist, dass `tessera-ipc` selbst
      `option_env!` liest.
    - `Pong.version` ist laut `docs/ipc.md:273` die Version „of the answering process“, frei als
      Text. Kein Client parst sie; ich habe alle Leser geprüft, alle zeigen sie nur an. Die
      Änderung ist also IPC-kompatibel.
    - Dazu ein Test, der den Text des Ping mit `display_version()` vergleicht.

### Niedrig

- **P7v6-N2 – Der Update-Dialog des Trays nennt die installierte Version ohne Buildnummer**
  (`crates/daemon/src/win/update.rs:104`).
  - Der Dialog sagt „… is available. Installed is Tessera {current}.“, und `current` ist die
    Cargo-Version des Updaters.
  - Der gleichwertige Bestätigungsdialog der Einstellungen sagt seit dem Commit „Installed is
    Tessera 0.6.0 (build 25)“ (`crates/settings/src/ui/updates.rs:163,266`).
  - Der Vergleich muss bei der Cargo-Version bleiben. Nur der angezeigte Text sollte
    `display_version()` nutzen.
- **P7v6-N3 – `docs/ipc.md` kennt das neue Feld `build` nicht** (`docs/ipc.md:153-175`).
  - Der Absatz zu `update-status` erklärt `current`, `available`, `checks`, `installable` und
    `elevated`, und das JSON-Beispiel zeigt alle Felder. `build` fehlt in beiden.
  - Ein Satz würde reichen: „`build` is the build number of the running version (the fourth
    field of its file version), `null` for a local build“. Dazu `"build":25` im Beispiel.

### Hinweise (kein Befund)

- **bar/fx:** `tessera-bar --version`, `tessera-fx --version` und das Feld `version` von
  `tesserac fx status` (`crates/fx/src/service.rs:1677`) nutzen `version()`. Bei nummerierten
  Builds enthalten sie jetzt auch `(build N)`. Das passt zur Absicht. Das Feld in `fx status` ist
  nicht dokumentiert, und kein Client wertet es aus.
- **`TESSERA_GIT_SHA`** setzt kein Workflow. Die Revision in `version()` erscheint also nie.
  Das ist vorbestehend und unschädlich.
- **Updater und Testbuilds:** Weil der Updater die Cargo-Version vergleicht, bietet er Build 26
  derselben Version nie als Update über Build 25 an. Das ist gewollt und in `releasing.md:58`
  („the updater's comparison“) angedeutet. Testbuilds installiert man also von Hand.
- **Tooltip-Länge:** Der längste Tooltip, z. B. „Tessera 0.6.0 (build 65535) (paused)
  [resize]\nUpdate 0.6.1 available“, bleibt deutlich unter den 128 Zeichen von `szTip`.
  `copy_wide` kürzt ohnehin (`win/tray.rs:119`).

## Testlauf

- **Arbeitsbaum:** `a80ce4d`; danach außer den zwei neuen Dateien unverändert (`git status`).
- **Statische Prüfungen:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy -j 2 --no-deps -p tessera-config -p tessera-daemon -p tessera-cli --lib --tests -- -D warnings`:
    sauber.
  - `cargo clippy -j 2 --no-deps -p tessera-common --lib --tests -- -D warnings -A clippy::needless_return`:
    sauber.
  - `cargo clippy -j 2 --no-deps --target x86_64-pc-windows-gnu -p tessera-common -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-settings --all-targets -- -D warnings`:
    sauber (nur die bekannten Warnungen der Build-Skripte zu fehlendem `windres`).
- **Tests:**
  - `cargo test -j 2 -p tessera-common -p tessera-config -p tessera-cli -p tessera-daemon`:
    850 grün, 0 rot, 6 ignoriert; mit `TESSERA_BUILD_NUMBER=25` ebenso.
  - `cargo test -j 2 -p tessera-settings --lib`: 465 grün, 1 ignoriert; mit
    `TESSERA_BUILD_NUMBER=25` ebenso.
- **Programme:**
  - `cargo run -p tessera-cli -- --version` ohne Variable, mit 25, 26, 65537 und 0:
    `0.6.0`, `0.6.0 (build 25)`, `0.6.0 (build 26)`, `0.6.0 (build 1)`, `0.6.0`; danach ohne
    Variable wieder `0.6.0`.
  - `tessera --version` und `tessera-settings --version` mit 25: `… 0.6.0 (build 25)`.
  - `target/debug/deps/tessera_common-*.d` enthält `# env-dep:TESSERA_BUILD_NUMBER`.
- **Eigene Tests:**
  - **Einbindung:** `review-tests/phase-7-attempt-6.rs`, vorübergehend als
    `crates/common/src/review_p7a6.rs` mit `#[cfg(test)] mod review_p7a6;` am Ende von
    `common/src/lib.rs`, danach entfernt. `tessera-build/src/lib.rs` ist darin per `#[path]`
    eingebunden.
  - **Ergebnis:** 4 grün, ohne Variable und mit `TESSERA_BUILD_NUMBER=25`:
    - `ok_numbers_agree_with_the_file_version`;
    - `ok_what_breaks_the_file_version_shows_no_build_number`;
    - `ok_this_build_is_shown_as_its_file_version_says`;
    - `ok_prerelease_and_revision`.
- **Nicht ausgeführt:**
  - kein MSI und kein Start des Daemons oder der Einstellungsoberfläche, also keine Sicht auf
    den echten Tray;
  - kein Release-Workflow.

## Was für 8.5 fehlt

Keine Punkte offen; die Note liegt mit 8.9 über der Schwelle. Für eine vollständige Lösung des
Anlasses empfohlen:

1. **N1:** den Ping mit `display_version()` beantworten. Danach zeigen Titelleiste und Badge der
   Einstellungen, „… started“ und `tesserac ping` den Build. Dazu ein Test.
2. **N2:** im Tray-Dialog `display_version()` für den angezeigten Text nutzen.
3. **N3:** `build` in `docs/ipc.md` beschreiben und ins Beispiel aufnehmen.

## Begründung der Note

- **Warum bestanden:**
  - Die Kernaufgabe ist sauber gelöst und getestet: Die Buildnummer erscheint richtig und im
    Einklang mit der FileVersion an den meisten Anzeigen.
  - Der Updater und die User-Agents bleiben bewusst bei der Cargo-Version.
  - Das IPC ist in beide Richtungen kompatibel.
  - Cargo baut bei geänderter Buildnummer zuverlässig neu.
- **Warum nicht höher:**
  - Die dauernd sichtbare Versionsanzeige in der Titelleiste der Einstellungen und
    `tesserac ping` zeigen den Build weiter nicht. Der Auftraggeber sähe dort also weiter nur
    „0.6.0“.
  - Dazu kommen ein uneinheitlicher Dialogtext und eine Lücke in `docs/ipc.md`.
- **Ergebnis:** 8.9 liegt über der Schwelle von 8.5, also **BESTANDEN**.

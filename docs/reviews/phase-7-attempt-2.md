# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 2)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde der Stand `cfe7762`. Die Korrekturen liegen in `cc2a427`, `90142fb`, `597dd40`,
`678b2f7`, `1835efa` und `25fed2a`. Kriterien, Gewichte und Format sind die aus Versuch 1.

Der Versuch behebt fast alle Befunde aus Versuch 1, und zwar überwiegend gründlich:
- **H1 behoben:** `docs/installation.md` deckt jetzt Folgendes ab:
  - Zip und MSI im Vergleich, Prüfsummen, stille Installation mit Exit-Codes, Upgrade- und
    Produktcode;
  - Autostart für alle Benutzer, Upgrade (MSI und Zip), Zurückrollen, Kompatibilität der
    Konfiguration;
  - Deinstallation getrennt nach MSI und Zip.

  Der Daemon registriert sich mit `RegisterApplicationRestart`.
- **MSI und Release:**
  - Upgrade bei gleicher Version (M2);
  - Firmware (M3) und `THIRD-PARTY-NOTICES.html` (M7) in Zip und MSI;
  - einheitliche Artefaktnamen;
  - veröffentlicht wird nur bei einem gepushten Tag;
  - kein Cache im Release-Job;
  - optionale Signatur.
- **CI:**
  - alle Actions per SHA gepinnt (gegen die Tags geprüft);
  - Dependabot;
  - `cargo deny` mit gepinntem, per SHA-256 geprüftem Binary (lokal: alle vier Prüfungen
    grün);
  - Laufzeitgrenzen und Concurrency;
  - nächtliche `rv4_*`-Läufe;
  - ein Host-Test des QMK-Moduls (lokal mit ASan/UBSan grün).
- **README, CHANGELOG, SECURITY, `review-tests/README.md`:** vorhanden und korrekt. Die
  README-Listen stimmen jetzt exakt mit dem Code überein: 24 Widget-Arten, 8 RGB-Backends.

Es bleiben bzw. neu:
- **Upgrade bei laufendem Tessera:** als Tatsache dokumentiert, unter Windows aber nicht
  ausprobiert. Die Einstellungsanwendung reagiert nachweislich nicht auf
  `WM_QUERYENDSESSION`/`WM_ENDSESSION`, die Doku sagt aber, sie werde geschlossen (V2-M1).
- **Signaturweg nur über eine PFX-Datei:** Öffentlich vertrauenswürdige
  Code-Signing-Zertifikate gibt es seit 2023 nur mit Schlüssel in einem HSM. Der vorbereitete
  Weg ist für ein echtes Release daher eine Sackgasse; eine Provenienz-Attestierung fehlt
  weiter (V2-M2, Rest von M1).
- **Kleinere Punkte:**
  - Das HKLM-Run-Rezept funktioniert in PowerShell nicht (V2-N1).
  - Der Review-Index ist an zwei Stellen unvollständig (V2-N2).
  - Übersprungene PR-Jobs zählen als grün (V2-N3).
  - Kleinigkeiten (V2-N4).
  - N10 (Versionsressource) ist bewusst offen.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.8 | **Stark:** Die Installationsdoku ist jetzt die Betriebsdoku eines MSI-Produkts: Vergleichstabelle, `msiexec` mit Log, Exit-Codes 0/3010/1603/1618, `/norestart`, `INSTALLFOLDER` mit Hinweis auf Wiederholung beim Upgrade, Upgrade-/Produktcode, Downgrade, Deinstallation auch ohne MSI-Datei. Dazu der Abschnitt „Configuration across versions“ (gegen `load.rs` geprüft: unbekannte Schlüssel in Maschinendateien sind nur Warnungen). Die README ist vollständig und exakt (24 Widgets = `WidgetKind::ALL`, 8 Backends = `RgbBackend`). N11, N12, N14 und N16 sind behoben. Alle relativen Links und Anker lösen auf, auch im Layout des Zips. **Abzüge:** Das Verhalten bei laufendem Tessera (Restart Manager, andere Sitzungen, `SYSTEM`) steht als Tatsache da, ist aber nicht verifiziert; für die Einstellungsanwendung ist es nachweislich so nicht belegt (V2-M1). Das HKLM-Rezept ist in PowerShell kaputt (V2-N1). Kleinigkeiten (V2-N4). |
| CI-Qualität | 20 % | 9.2 | **Stark:** Alle sechs SHA-Pins entsprechen exakt den genannten Tags (`git ls-remote`). Dependabot gruppiert die Updates; der Resolver 3 respektiert die MSRV. `cargo deny` (bans/licenses/sources blockierend, advisories nachts blockierend) läuft mit gepinnter Version und Hash. `actionlint` 1.7.7 findet nichts. Laufzeitgrenzen gibt es an jedem Job; Concurrency bricht ab, außer auf dem Default-Branch. `rv4_*` läuft nachts, blockierend ohne das bekannte Orakel; ein QMK-Host-Test mit `-Werror` und Sanitizern für beide QMK-Generationen. **Abzüge:** Übersprungene PR-Jobs aus demselben Repository melden „Success“ (V2-N3). Der QMK-Test läuft gegen Stand-ins, nicht gegen echtes QMK (akzeptabel). Die Fehlerfälle des Bericht-Schritts werden nicht hochgeladen (V2-N4). |
| Release/Paketierung | 20 % | 8.5 | **Stark:** `AllowSameVersionUpgrades` plus Build-Nummer als viertes Feld. Die Versionsprüfung bricht ab, statt abzuschneiden. Die Drittlizenzen werden mit gepinntem `cargo-about` erzeugt (Hash geprüft, lokal mit `--fail` erfolgreich: 202 Crates, 9 Lizenzarten inklusive der Schriften). Firmware in Zip und MSI. Einheitliche Namen `Tessera-<v>-windows-x64.*`. Veröffentlicht wird nur bei `push` eines Tags; kein Cache; Signaturschritte sind sauber an Secrets gekoppelt, mit `verify /pa`. `ARPHELPLINK` zeigt auf den Tag. **Abzüge:** Der Signaturweg setzt eine exportierbare PFX voraus, die es für öffentliche Zertifikate nicht mehr gibt. Keine Attestierung als Ersatz (V2-M2). N10 offen. Den Windows-Teil (WiX, signtool, Upgrade) konnte ich nicht ausführen. |
| Enterprise-Readiness | 15 % | 8.4 | **Stark:** Stille Installation und Deinstallation, Exit-Codes, Erkennung über den Produktcode, Verteilung der Maschinendateien. Autostart für alle Benutzer samt Wechselwirkung mit dem Benutzer-Eintrag (Sperrdatei pro Benutzer, geprüft). Verhalten in Mehrbenutzer- und `SYSTEM`-Szenarien beschrieben. SECURITY.md, Drittlizenzen, ehrliche Aussage zu SmartScreen/AppLocker/WDAC. **Abzüge:** weiterhin keine Signatur, und der vorbereitete Weg trägt nicht (V2-M2). Die Aussagen zu `SYSTEM` und anderen Sitzungen sind unverifiziert (V2-M1). Das HKLM-Rezept scheitert in einem Intune-PowerShell-Skript (V2-N1). Keine Versionsressource (N10). |
| Migration von komorebi | 5 % | 9.0 | N16 ist behoben: Die README nennt yasb mit Beispiel (`README.md:37-39`, `:65`). Sonst unverändert vollständig. Laut Auftraggeber nachrangig. |
| Konsistenz & Feinschliff | 10 % | 8.5 | **Positiv:** CHANGELOG mit Abschnitt „Configuration“, SECURITY.md, `review-tests/README.md` (korrekt: Dateiname = Bericht), `publish = false` in allen Crates, einheitliche Artefaktnamen. Der Review-Index ist nachgeführt: R3-Status mit Commits, Phasen in Reihenfolge, Eintrag „Nach-Review“, der zu den Berichten 5/3 und 6/4 geführt hat. **Abzüge:** Der Eintrag „Nach-Review“ widerspricht inzwischen der Tabelle. Der Eintrag zu Phase 7 verschweigt N10 und die fehlende Windows-Prüfung des Upgrades und verspricht eine Signatur „sobald ein Zertifikat hinterlegt ist“ (V2-N2, V2-M2). |

**Rechnung:** 0.30·8.8 + 0.20·9.2 + 0.20·8.5 + 0.15·8.4 + 0.05·9.0 + 0.10·8.5
= 2.640 + 1.840 + 1.700 + 1.260 + 0.450 + 0.850 = **8.740 ≈ 8.7**

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only claude/windows-window-manager-multimonitor-c4z0gh`;
  bereits auf `cfe7762`.
- **Generierte Referenzen und Schema:**
  - `cargo test -p tessera-core commands_reference`: ok.
  - `cargo test -p tessera-cli cli_reference`: ok.
  - `cargo test -p tessera-config`: grün (166 Unit-Tests plus alle Integrationstests,
    3 bewusst ignoriert).
- **Workflows:**
  - `actionlint` 1.7.7 (Release-Archiv, Prüfsumme gegen die veröffentlichte Liste geprüft) über
    alle drei Workflows: keine Befunde.
  - PyYAML parst die Workflows und `dependabot.yml`, `Tessera.wxs` ist wohlgeformtes XML.
- **SHA-Pins** (`git ls-remote`), alle sechs stimmen:
  - `actions/checkout` `11d5960` = `v4.4.0`;
  - `dtolnay/rust-toolchain` `e2a55d2` = `v1` = `master`;
  - `Swatinem/rust-cache` `6323deb` = `v2.9.2`;
  - `upload-artifact` `ea165f8` = `v4.6.2`;
  - `download-artifact` `d3f86a1` = `v4.3.0`;
  - `softprops/action-gh-release` `3bb1273` = `v2.6.2`.
- **cargo-deny 0.20.2:**
  - Das Archiv entspricht dem gepinnten SHA-256.
  - `cargo deny --locked check bans licenses sources`: ok (11 Warnungen zu Duplikaten).
  - `check advisories`: ok; `time` steht auf 0.3.55.
- **cargo-about 0.9.2:**
  - Das Windows-Archiv entspricht dem gepinnten SHA-256 und enthält
    `cargo-about-0.9.2-x86_64-pc-windows-msvc/cargo-about.exe`, so wie der Workflow es erwartet.
  - Mit dem Linux-Build und der `about.toml` des Repos: `generate --locked --fail
    packaging/licenses/about.hbs` endet mit 0. Ergebnis: 173 KB HTML, 202 Crates; MIT,
    Apache-2.0, BSL, CC0, ISC, Unicode-3.0, Zlib, OFL-1.1, Ubuntu-font-1.0.
- **QMK-Host-Test:** Beide Varianten (`""`, `-DTEST_LEGACY_QMK`) mit `-Werror` und
  ASan/UBSan: „all checks passed“.
- **rv4 im Nightly:** Release-Build, `PROPTEST_CASES=4000 RV4_NO_MAXFILL=1 … --ignored`:
  beide Tests ok in 0,98 s. 200 000 Fälle passen damit bequem in die 120 Minuten.
- **Links:** Eigenes Skript über README, CHANGELOG, SECURITY, `review-tests/README.md` und
  `docs/*.md`: 0 tote Links oder Anker. Nur `docs/rgb.md:339-340` verlassen `docs/`; das Ziel
  liegt jetzt im Zip (`release.yml:116, 123-124`).
- **Stichproben** (✓ = stimmt mit dem Code überein):
  - ✓ README-Widgets: 24 = `WidgetKind::ALL` (`config/src/bar.rs:767`).
  - ✓ README-Backends: 8 = `RgbBackend` (`config/src/fx.rs:383-404`).
  - ✓ Roccat-Modelle (`rgb/src/roccat.rs:33`) und Corsair-Familien (`rgb/src/corsair.rs:3`).
  - ✓ „second instance exits“: Die Sperre liegt im Datenordner des Benutzers
    (`common/src/instance.rs:37`). HKLM- und HKCU-Eintrag stören sich also nicht.
  - ✓ Unbekannte Schlüssel in Maschinendateien werden entfernt und gemeldet
    (`config/src/load.rs:46-47, 458-471`).
  - ✓ `publish = false` (`Cargo.toml:34`, 10 × `publish.workspace = true`).
  - ✓ Neustartargumente: nur `--config` (absolut) und `--no-companions`
    (`daemon/src/win/mod.rs:137-167`, Aufruf `:202`).
  - ✓ SDDL und Ordnerrechte unverändert.
  - ✓ `review-tests/`: Die Dateinamen entsprechen den Berichten.
  - ✗ Die Einstellungsanwendung schließt sich nicht auf Anfrage des Restart Managers (V2-M1).
  - ✗ HKLM-Rezept in PowerShell (V2-N1).
- **Nicht möglich:**
  - WiX-Build, signtool und ein echtes MSI-Upgrade unter Windows.
  - Das Ergebnis des angestoßenen `workflow_dispatch`-Laufs ist für mich nicht sichtbar.

## Status der Befunde aus Versuch 1

| Befund | Status | Beleg |
|---|---|---|
| H1 Upgrade/MSI-Betrieb | **behoben** (Rest: V2-M1) | `installation.md:25-62` (Vergleich), `:100-143` (still, Exit-Codes, Codes, Autostart für alle), `:199-270` (Upgrade MSI/Zip, Downgrade, Konfiguration über Versionen), `:272-313` (Deinstallation getrennt). `RegisterApplicationRestart` in `daemon/src/win/mod.rs:154-167` mit `RESTART_NO_CRASH/HANG/REBOOT`. |
| M1 Signatur | **teilweise** | Aussage zu SmartScreen/AppLocker/WDAC und Prüfanleitung (`installation.md:64-87`), optionale Signatur (`release.yml:82-95, 140-146`, `packaging/sign.ps1`). Es wird nicht signiert (Zertifikat fehlt, akzeptiert). Keine Attestierung; der PFX-Weg trägt nicht (V2-M2). |
| M2 gleiche Version | **behoben** | `Tessera.wxs:43-44` (`AllowSameVersionUpgrades`), `release.yml:62-74` (Grenzen geprüft, viertes Feld = Run-Nummer), dokumentiert in `installation.md:235-237`. Unter Windows nicht nachgeprüft. |
| M3 Firmware | **behoben** | Zip: `release.yml:116, 123-124`. MSI: `Tessera.wxs:55-57, 78-82`. Doku: `rgb.md:341-342`. Die relativen Links lösen im Zip-Layout auf. |
| M4 README | **behoben** | `README.md:21-36`; Listen gegen den Code geprüft (siehe Stichproben). |
| M5 Lieferkette | **behoben** | SHA-Pins verifiziert; `.github/dependabot.yml`; `deny.toml` und `deny`-Job (`ci.yml:143-171`), Advisories nachts blockierend (`nightly.yml:66-86`); `time` 0.3.55. |
| M6 Review-Index | **weitgehend behoben** (Rest: V2-N2) | R3-1/R3-2/R3-4/R3-6 mit Commits als „nicht nachgeprüft“ (`docs/reviews/README.md:49-63`); Phase 5 vor 6 (`:66-86`); Eintrag „Nach-Review“ (`:87-89`), der zu `phase-5-attempt-3.md` und `phase-6-attempt-4.md` führte. |
| M7 Drittlizenzen | **behoben** | `about.toml`, `packaging/licenses/about.hbs`, `release.yml:97-108`; in Zip (`:120`) und MSI (`Tessera.wxs:75`). Lokal erzeugt (siehe oben). |
| N1 Dispatch auf Tag | behoben | `release.yml:166-167` |
| N2 ungenutzter Output | behoben | `release.yml:181` |
| N3 Artefaktnamen | behoben | `release.yml:114, 137, 159`; `installation.md:31-32` |
| N4 Release-Cache | behoben | `release.yml:50` |
| N5 Laufzeit/Concurrency | behoben | `timeout-minutes` an allen 10 Jobs; `ci.yml:9-21`; `release.yml:21-23` |
| N6 rv4 nie ausgeführt | behoben | `nightly.yml:44-57` |
| N7 QMK nie kompiliert | behoben (Alternative) | `ci.yml:126-141`, `firmware/qmk/test/*`. Host-Test gegen Stand-ins statt echtem QMK-Build; lokal grün. |
| N8 CHANGELOG/SECURITY | behoben | `CHANGELOG.md`, `SECURITY.md`, beide im Zip (`release.yml:120`) |
| N9 `review-tests/` | behoben | `review-tests/README.md` |
| N10 Versionsressource | **offen** | kein `build.rs` in `crates/*`; bewusst zurückgestellt, aber nicht in „Offene Punkte“ (V2-N2) |
| N11 Links auf `main` | behoben | `ARPHELPLINK` auf den Tag (`Tessera.wxs:50`); Hinweis und lokales Schema in `configuration.md:31-35` |
| N12 „Default hotkeys“ | behoben | `README.md:70-73` |
| N13 Autostart für alle | behoben (Rest: V2-N1) | `installation.md:133-143` |
| N14 Abschnittsname | behoben | `firmware/qmk/tessera_rgb.h:2` |
| N15 `publish = false` | behoben | `Cargo.toml:34`, alle `crates/*/Cargo.toml:8` |
| N16 yasb in README | behoben | `README.md:37-39, 65` |

## Stärken

- **Installationsdoku auf Admin-Niveau:**
  - Stille Installation mit Log, Exit-Codes und dem Fallstrick „`msiexec` kehrt in PowerShell
    sofort zurück“.
  - `INSTALLFOLDER` mit dem Hinweis, dass er bei jedem Upgrade erneut anzugeben ist.
  - Deinstallation ohne MSI-Datei über den Uninstall-Schlüssel.
  - Die Kompatibilitätsregel der Konfiguration, ehrlich formuliert (unbekannte Schlüssel sind
    beim Zurückrollen Fehler).
- **Lieferkette:**
  - Jedes heruntergeladene Werkzeug (`cargo-deny`, `cargo-about`) ist auf Version und SHA-256
    gepinnt, jede Action auf einen Commit. Die Pins stimmen.
  - Die Lizenzliste von `deny.toml` und `about.toml` ist identisch und wird blockierend geprüft.
    Damit kann keine Abhängigkeit mit unerfüllbarer Lizenz unbemerkt ins Release kommen.
- **Release-Workflow:**
  - Er ist ein echter Trockenlauf; veröffentlicht wird nur bei einem gepushten Tag.
  - Die Version wird geprüft statt abgeschnitten.
  - Die Signatur ist so eingehängt, dass das MSI die bereits signierten EXEs enthält.
  - Die Prüfsummen werden nach der Signatur berechnet.
- **QMK-Host-Test:** Er spielt das Protokoll durch (Handshake, Positionen, Frames, Clipping,
  Timeout, fremde Reports), mit Sanitizern und für beide QMK-Generationen. Für Firmware, die
  der Auftraggeber selbst flasht, ist das ein echter Gewinn.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**V2-M1 – Upgrade bei laufendem Tessera: als Tatsache dokumentiert, nicht verifiziert,
für die Einstellungsanwendung nicht belegt**
- **Fundstellen:**
  - `docs/installation.md:217-223` beschreibt den Ablauf als Tatsache:
    - Windows Installer schließt Tessera über den Restart Manager;
    - „the bar, the wallpaper/RGB service and the settings application close as well“;
    - Windows startet Tessera danach neu.
  - `:224-231` sagt, wann das nicht geht: in einer anderen Sitzung oder als `SYSTEM`.
    Dann ersetze das MSI die Dateien trotzdem und ende mit 3010.
  - Der Kommentar in `Tessera.wxs:19-21` behauptet dasselbe.
  - Der Commit `90142fb` sagt selbst: „the behaviour under a real MSI upgrade still needs a
    Windows run“.
  - `crates/settings` behandelt weder `WM_QUERYENDSESSION` noch `WM_ENDSESSION`. Auch winit
    0.30.13 und eframe tun das nicht (keine Fundstelle im Quelltext). Ein `ENDSESSION_CLOSEAPP`
    des Restart Managers beendet die Einstellungsanwendung also nicht.
  - `docs/reviews/README.md:90-92` nennt als offen nur die Signatur.
- **Folge:**
  - Administratoren planen Verteilungen nach dieser Beschreibung: Neustart von Tessera,
    3010-Fall, Verhalten als `SYSTEM`. Ob der Restart Manager GUI-Prozesse fremder Sitzungen
    aus Sitzung 0 schließt und ob er sie neu startet, ist nicht belegt.
  - Ist die Einstellungsanwendung offen, scheitert das Herunterfahren ohne
    `MSIRMSHUTDOWN=1` mindestens für diesen Prozess. Ob der Daemon dann geschlossen, aber nicht
    neu gestartet wird, ist ungeklärt.
  - Der empfohlene Weg (`tesserac stop`, installieren, `tesserac start`, `:209-215`) ist davon
    nicht betroffen. Das begrenzt das Risiko.
- **Fix:**
  - In einer Windows-VM prüfen: Upgrade mit voller UI, mit `/qn`, als `SYSTEM`
    (`psexec -s`), mit offener Einstellungsanwendung und mit zwei angemeldeten Benutzern.
    Danach `:217-231` anpassen.
  - Bis dahin die Absätze als „nicht verifiziert“ kennzeichnen und den Punkt in
    „Offene Punkte“ aufnehmen.
  - Die Einstellungsanwendung schließt sich bei `WM_ENDSESSION` (Fenster-Subclassing oder ein
    eigenes verstecktes Fenster). Oder die Doku verlangt, sie vor dem Upgrade zu schließen,
    wie schon beim Zip (`:253`).

**V2-M2 – Der Signaturweg setzt eine PFX-Datei voraus, die es für öffentliche Zertifikate
nicht mehr gibt; keine Attestierung**
- **Fundstellen:**
  - `packaging/sign.ps1:3-4, 24-28` erwartet das Zertifikat mit privatem Schlüssel als
    Base64-PFX (`WINDOWS_CERT_PFX`) und signiert mit `signtool /f`. Ebenso
    `release.yml:7-9, 41, 82-95`.
  - `docs/reviews/README.md:91-92` verspricht: „der Release-Workflow signiert, sobald ein
    Zertifikat als Secret hinterlegt ist“. `installation.md:69-70` sagt dasselbe.
- **Folge:**
  - Seit dem 1. 6. 2023 verlangen die Baseline Requirements des CA/Browser Forums für
    Code-Signing-Zertifikate, dass der Schlüssel in einem HSM bzw. Token erzeugt und gehalten
    wird. Eine öffentlich vertrauenswürdige `.pfx` (OV wie EV) bekommt man nicht mehr.
  - Der vorbereitete Weg funktioniert damit nur mit selbst signierten Zertifikaten oder solchen
    einer internen CA. Das hilft weder bei SmartScreen noch bei Herausgeberregeln außerhalb der
    eigenen Organisation.
  - Für ein echtes Release ist ein Umbau nötig, etwa:
    - Azure Trusted Signing / Artifact Signing (signtool mit `/dlib`);
    - SignPath (kostenlos für OSS);
    - ein Cloud-HSM-Dienst.
  - Die günstige Alternative ohne Zertifikat aus Versuch 1, `actions/attest-build-provenance`
    mit `gh attestation verify`, wurde nicht umgesetzt. Die Doku sagt richtig, dass die
    Prüfsummen nur vor Übertragungsfehlern schützen (`installation.md:86-87`). Gegen ein
    manipuliertes Release gibt es damit weiter keinen Nachweis.
- **Fix:**
  - `sign.ps1` um Trusted Signing oder SignPath erweitern, den PFX-Weg nur für interne
    Zertifikate behalten und die Formulierungen in Doku und Index anpassen.
  - Im Publish-Job `attest-build-provenance` (SHA-gepinnt, `id-token: write`,
    `attestations: write`) für Zip und MSI ergänzen und die Prüfung in
    `installation.md#verifying-a-download` dokumentieren.

### Niedrig

**V2-N1 – Das HKLM-Run-Rezept funktioniert in PowerShell nicht.** `installation.md:137-139`
steht in einem `powershell`-Block:
`reg add … /d "\"C:\Program Files\Tessera\tessera.exe\"" /f`.
- In PowerShell ist `\` kein Escape-Zeichen. `"\"` ist ein vollständiger String.
- Das Argument zerfällt am Leerzeichen in `\C:\Program` und `Files\Tessera\tessera.exe\`.
  `reg.exe` meldet dann einen Syntaxfehler.
- Die Zeile funktioniert nur in `cmd.exe`. Ein Intune-Skript (PowerShell) scheitert genau
  damit.
- Ein geändertes `INSTALLFOLDER` ist nicht berücksichtigt.

Fix:
`New-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Tessera -Value '"C:\Program Files\Tessera\tessera.exe"' -PropertyType String -Force`,
oder den Block als `cmd` kennzeichnen.

**V2-N2 – Review-Index an zwei Stellen unvollständig.**
- `docs/reviews/README.md:87-89` („wird gerade nachträglich begutachtet; die Befunde werden
  hier ergänzt“) widerspricht der Tabelle (`:27`, `:31`: 8.2 nicht bestanden, 8.6
  bestanden). Entstanden ist das mit `a78bea1`, nach den Korrekturen; die Korrekturen zu
  Phase 5 laufen. Der Eintrag ist ehrlich gemeint, aber der Stand fehlt.
- Der Eintrag zu Phase 7 (`:90-92`) nennt nicht:
  - N10 (bewusst offen);
  - die fehlende Windows-Prüfung des Upgrades (V2-M1);
  - dass das MSI selbst noch auf den Lauf wartet.

Fix: Beide Einträge mit dem nächsten Index-Update nachführen.

**V2-N3 – Übersprungene PR-Jobs zählen als bestanden.**
- Für Pull Requests aus demselben Repository werden alle Jobs per `if` übersprungen
  (`ci.yml:34, 47, 87, 112, 128, 145`).
- GitHub wertet übersprungene Jobs bei Required Status Checks als „Success“. Der PR zeigt
  grüne Checks des `pull_request`-Laufs, auch wenn der `push`-Lauf auf demselben Commit rot
  ist.
- Mit Branch-Schutz kann so ein PR mit roter CI gemergt werden.
- Zudem prüft der `push`-Lauf den Branch, nicht den Merge-Commit.

Fix: Den Branch-Schutz auf einen Job stützen, der in beiden Fällen läuft und das Ergebnis
spiegelt, oder `pull_request` für interne Branches laufen lassen und stattdessen den
`push`-Lauf auf PR-Branches sparen. Mindestens im Kopfkommentar dokumentieren.

**V2-N4 – Kleinigkeiten.**
- `installation.md:32` zählt die Zusatzdateien des Zips ohne `SECURITY.md` auf.
- `installation.md:283`: „With the MSI file of the installed version“ muss „build“ heißen.
  Laut `:127` hat jeder Build einen eigenen Produktcode, ein anderes MSI derselben Version
  deinstalliert also nicht.
- In `THIRD-PARTY-NOTICES.html` haben alle 70 MIT-Abschnitte `id="MIT"`
  (`packaging/licenses/about.hbs:55`). Die Übersicht springt nur zum ersten, und die IDs sind
  doppelt.
- `nightly.yml:58-64` lädt Fehlerfälle nur bei `failure()` hoch. Die neuen Fälle des
  berichtenden rv4-Schritts (`continue-on-error`) landen nur im Log.

## Was für eine höhere Note nötig wäre

1. **V2-M1:** Das Upgrade-Verhalten unter Windows ausprobieren (UI, `/qn`, `SYSTEM`, offene
   Einstellungen, zwei Sitzungen). Danach die Doku anpassen und die Einstellungsanwendung auf
   `WM_ENDSESSION` reagieren lassen.
2. **V2-M2:** Einen tragfähigen Signaturweg vorbereiten (Trusted Signing oder SignPath) und
   sofort `attest-build-provenance` samt Prüfanleitung ergänzen.
3. **V2-N1:** HKLM-Rezept in PowerShell-Form (Minuten).
4. **V2-N2:** „Nach-Review“ und Phase 7 im Index nachführen (Minuten).
5. **V2-N3, V2-N4, N10:** nach Aufwand.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  verbleibenden Befunde abgewogen, dann gewichtet gemittelt (8.74).
- **Warum nicht niedriger:**
  - Alle Befunde aus Versuch 1 außer der Signatur selbst und N10 sind behoben, meist über
    das geforderte Maß hinaus: gepinnte und geprüfte Werkzeuge, Host-Test der Firmware,
    Abschnitt zur Konfiguration über Versionen.
  - Was sich ohne Windows prüfen ließ, habe ich nachgeprüft, und es stimmt: SHA-Pins,
    Archiv-Hashes, `cargo deny`, Erzeugung der Drittlizenzen, Firmware-Test, Links,
    README-Listen, Konfigurationsregeln.
- **Warum nicht höher:**
  - Das Upgrade bei laufendem Tessera ist als Tatsache dokumentiert, aber unverifiziert und
    für die Einstellungsanwendung nachweislich nicht so implementiert (V2-M1).
  - Die Release-Signatur bleibt offen. Ihr vorbereiteter Weg passt nicht zu heutigen
    Zertifikaten, und eine Attestierung fehlt (V2-M2).
  - Dazu kommen ein kaputtes Rezept für Verteilungen (V2-N1) und kleinere Lücken im Index
    (V2-N2).
- **Ergebnis:** Der gewichtete Mittelwert ist 8.7 und liegt über der Schwelle von 8.5, also
  **BESTANDEN**.

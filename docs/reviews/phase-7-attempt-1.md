# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 1)
**Note: 7.8 / 10** — **NICHT BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde der Stand `350e165`. Gegenstand sind README, `docs/*.md`, die Workflows in
`.github/workflows/`, `packaging/wix/Tessera.wxs` und die Release-Bereitschaft insgesamt. Den Code
der Phasen 1–6 habe ich nicht erneut vertieft geprüft.

- **Referenzdokumentation:** sehr gut und weitgehend korrekt.
  - `docs/commands.md` und `docs/cli.md` sind aktuell (die Generator-Tests sind grün).
  - Jeder Schlüssel des Schemas kommt in der Doku vor.
  - Alle 78 skalaren Standardwerte der Tabellen in `docs/configuration.md` stimmen mit dem Schema
    überein (eigener Abgleich).
  - Von 27 Stichproben gegen den Code waren 23 richtig. Die Abweichungen betreffen die
    README-Übersicht und Kleinigkeiten.
- **CI:** solide.
  - Windows und Linux, `fmt`, `clippy -D warnings`, Tests, `rustdoc -D warnings`, Smoke-Test
    aller fünf Binärdateien, MSRV-Job.
  - Property-Tests mit 20 000 Fällen bei jedem Push, nächtlich 200 000 bzw. 25 000.
  - Minimale Rechte (`contents: read`, `write` nur im Publish-Job).
- **Release:** Zip, MSI und `SHA256SUMS.txt`. Tag und Workspace-Version werden abgeglichen,
  Vorabversionen erkannt, ein manueller Lauf baut nur.

Für ein Release fehlt aber Wesentliches:
- **Kein dokumentierter Upgrade-Pfad und kein MSI-Betrieb** (H1):
  - kein stilles Installieren;
  - keine Deinstallation per MSI;
  - nichts zum laufenden Tessera während eines Upgrades;
  - nichts zur Kompatibilität der Konfiguration zwischen Versionen.
- **Keine Signatur und keine Aussage dazu** (M1).
- **MSI-Upgrade bei gleicher Version:** Eine Vorabversion und das Release mit gleicher
  `x.y.z` werden nebeneinander installiert (M2).
- **Die QMK-Firmware fehlt im Paket**, die Doku im Zip verlinkt ins Leere (M3).
- **Die README-Übersicht ist veraltet:** Gerade die RGB-Treiber des Auftraggebers fehlen (M4).
- **Lieferkette:** Die Actions sind nicht per SHA gepinnt, es gibt keine Abhängigkeitsprüfung
  (M5).
- **„Offene Punkte“ ist veraltet und unvollständig.** Rund 9 500 Zeilen in `rgb`, `fx`,
  `firmware` und `settings` kamen erst nach den bestandenen Reviews ihrer Phasen hinzu und sind
  unbegutachtet (M6).
- **Lizenzhinweise der Drittabhängigkeiten fehlen** (M7).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 7.8 | **Stark:** Konfigurationsreferenz vollständig und mit dem Schema deckungsgleich; Policy- und Schichtenmodell präzise; `daemon.md` mit Dateien, Recovery, Ressourcen und Troubleshooting; `rgb.md` mit Troubleshooting und ehrlichem Hinweis „Needs hardware verification“; generierte Referenzen aktuell; keine toten Links und Anker innerhalb von `docs/`. **Abzüge:** Upgrade fehlt vollständig. Installation und Deinstallation sind nur für das Zip beschrieben, Betrieb des MSI gar nicht (H1). README-Funktionsliste veraltet (M4). Firmware-Links brechen im Release-Zip (M3). Kleinere Unschärfen (N11, N12, N14). |
| CI-Qualität | 20 % | 8.3 | **Stark:** Windows- und Linux-Abdeckung, Lint, Tests, Doku-Build, Smoke-Test, MSRV 1.89 auf Windows, Caching, `--locked`, gepinnter Toolchain, Nightly mit Upload der Regressionsfälle. **Abzüge:** Actions nur per Tag gepinnt, `dtolnay/rust-toolchain@master` ist ein Branch, kein Dependabot, kein `cargo audit`/`cargo deny` (M5). Keine `timeout-minutes` in CI und Release (N5). Die erweiterten Property-Tests `rv4_*` laufen nirgends, auch nicht nachts (N6). Das QMK-Modul wird nie kompiliert (N7). |
| Release/Paketierung | 20 % | 7.4 | **Stark:** alle fünf Binärdateien in Zip und MSI; Versionsabgleich Tag ↔ `Cargo.toml`; numerische MSI-Version; Checksummen; Trennung von Build (Dispatch) und Veröffentlichung (Tag); MSI per Maschine mit korrekt geschütztem `ProgramData\Tessera` (SDDL über `MsiLockPermissionsEx`), PATH, Startmenü, `MajorUpgrade`. **Abzüge:** keine Signatur und keine Aussage dazu (M1). Upgrade bei gleicher `x.y.z` fehlerhaft (M2). Firmware fehlt (M3). Keine Drittlizenzen (M7). Dispatch auf einem Tag veröffentlicht doch (N1). Ungenutzter Output (N2), uneinheitliche Artefaktnamen (N3), Cache im Release-Build (N4), keine Versionsressource in den EXEs (N10). |
| Enterprise-Readiness | 15 % | 7.5 | **Stark:** Defaults und Policy sind hervorragend dokumentiert (fail closed, Rechteprüfung, `icacls`-Rezept, Hinweis auf GPP/Intune). Das MSI legt den Maschinenordner mit genau diesen Rechten an. Logs und `TESSERA_LOG` sind dokumentiert. **Abzüge:** Nicht dokumentiert sind die stille Installation (`msiexec /qn`), das Upgrade, das Verhalten bei laufenden Sitzungen, eine Pro-Benutzer-Alternative zum MSI und Autostart für alle Benutzer (H1, N13). Keine Signatur für AppLocker/WDAC und SmartScreen (M1). Keine Drittlizenzen (M7). Keine Versionsressource für Inventarisierung (N10). |
| Migration von komorebi | 5 % | 8.8 | `docs/migration.md` beschreibt jede Quelle und jede Option. Dazu Bericht in drei Gruppen, `--dry-run`, Validierung gegen die Maschinendateien und yasb. `docs/cli.md` stimmt damit überein. Der Fallback „keine Bindung migriert → Vorlagenbindungen“ ist im Code so umgesetzt (`migrate/mod.rs:225-263`). Kleinigkeit: Die README nennt yasb nicht (N16). |
| Konsistenz & Feinschliff | 10 % | 7.2 | **Positiv:** keine TODO/FIXME im Code, einheitliche Workspace-Version und -Lizenz, MIT-`LICENSE`, `.gitattributes` für LF. **Abzüge:** „Offene Punkte“ veraltet und unvollständig; unbegutachtete Änderungen nach den Phasen-Reviews nicht vermerkt (M6). Kein CHANGELOG, keine SECURITY.md (N8). `review-tests/` ohne Erklärung (N9). Veraltete README (M4). Uneinheitliche Artefaktnamen (N3). |

**Rechnung:** 0.30·7.8 + 0.20·8.3 + 0.20·7.4 + 0.15·7.5 + 0.05·8.8 + 0.10·7.2
= 2.340 + 1.660 + 1.480 + 1.125 + 0.440 + 0.720 = **7.765 ≈ 7.8**

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only claude/windows-window-manager-multimonitor-c4z0gh`;
  bereits auf `350e165`.
- **Generierte Referenzen:**
  - `cargo test -p tessera-core commands_reference`: `commands_reference_is_current` ok.
  - `cargo test -p tessera-cli cli_reference`: `cli_reference_is_current` ok.
- **Schema:** `cargo test -p tessera-config` ist grün: 166 Unit-Tests plus alle
  Integrationstests, darunter `committed_schema_is_up_to_date` und
  `bar_reference_lists_exactly_the_keys_of_the_schema`; 3 Tests sind bewusst ignoriert.
- **Doku gegen Schema (eigene Skripte):**
  - Jede Eigenschaft von `schema/tessera.schema.json` kommt in `docs/*.md` vor (0 fehlend).
  - Standardwerte aus den Tabellen von `[daemon]`, `[general]`, `[layout]`, `[border]`,
    `[transparency]`, `[animation]`, `[stackbar]`, `[scratchpad]`, `[wallpaper]` und `[rgb]`
    stimmen mit `default` im Schema überein: 78 Werte, 0 Abweichungen. Drei Tabellenwerte
    verweisen auf die Vorlage.
- **Links:** Alle relativen Links und Anker in README und `docs/*.md` lösen auf. Nur
  `docs/rgb.md:339-340` verlassen `docs/`, siehe M3.
- **Workflows:** YAML-Syntax mit PyYAML geprüft, alle drei Dateien parsen. `actionlint` ist
  nicht installiert.
- **Stichproben** (✓ = stimmt mit dem Code überein):
  - ✓ Standard-Hotkeys der README (`crates/config/assets/tessera.toml:131-193`).
  - ✓ Exit-Codes 0/1/2/3 (`crates/cli/src/main.rs:1004-1017`).
  - ✓ „already running“ → 2 (`crates/daemon/src/win/mod.rs:155-157`).
  - ✓ Run-Schlüssel des Autostarts (`crates/common/src/autostart.rs:23`).
  - ✓ `TESSERA_CONFIG_HOME` und `TESSERA_DATA_HOME` (`crates/config/src/paths.rs`).
  - ✓ `TESSERA_MACHINE_HOME` nur in Debug-Builds (`paths.rs:88-90`).
  - ✓ Policy-Grenze 4 MiB (`load.rs:45`).
  - ✓ `TESSERA_LOG` (`logging.rs:37`).
  - ✓ `log_retention_days = 7`.
  - ✓ IPC-Pipe-Name (`ipc/src/lib.rs:285`).
  - ✓ `TESSERA_RGB_TIMEOUT 2500` (`tessera_rgb.c:16-17`).
  - ✓ Corsair-ID `0c17` (`corsair.rs:138`).
  - ✓ Roccat-Modelle (`roccat.rs:33`).
  - ✓ „Eight backends“ (`RgbBackend`).
  - ✓ Settings: nur der OpenGL-Renderer glow (`settings/Cargo.toml:40`).
  - ✓ `tessera-bar --log-level` (`bar/src/cli.rs:106`).
  - ✓ `tesserac log --app` (`cli/src/log.rs`).
  - ✓ Fallback der Migration auf die Vorlagenbindungen.
  - ✓ SDDL des MSI = „read for Users“ (`0x1200a9` = Lesen und Ausführen).
  - ✓ `--version` aller fünf Binärdateien für den Smoke-Test.
  - ✓ Gefundene Fehlerfälle landen in `crates/*/proptest-regressions/`.
  - ✓ Daemon beendet sich auf `WM_ENDSESSION` (`daemon/src/win/ui.rs:776-792`).
  - ✓ Assets von FX sind eingebettet (`fx/src/package/builtin.rs:32-35`), das Paket braucht sie
    also nicht.
  - ✗ RGB-Liste der README (M4).
  - ✗ Widget-Liste der README unvollständig (M4).
  - ✗ Firmware-Links im Zip (M3).
  - ✗ Abschnittsname in `tessera_rgb.h:2` (N14).
- **Historie:**
  - Nach `f8e0b70` (Review Phase 3, Versuch 3) beheben `83561b7`, `1c51084`, `0e3312c` und
    `350e165` R3-1, R3-2, R3-4 und R3-6.
  - `411ac0e` (nach `10517ec`, Review Phase 6, Versuch 3) behebt P6-N20 und P6-N21.
  - Seit `cae66a7` (Review Phase 5, Versuch 2) kamen 6 728 Zeilen in `crates/rgb`, `crates/fx`
    und `firmware` hinzu: QMK, Roccat, Corsair Hydro und Szenen.
  - Seit `10517ec` kamen 2 813 Zeilen in `crates/settings` hinzu.
- Den Windows-Teil der Workflows konnte ich nicht ausführen. Die erfolgreichen Dispatch-Läufe
  sind laut Auftraggeber belegt.

## Stärken

- **Generierte Referenzen mit Prüftests:** `commands.md`, `cli.md`, Schema, die Tabelle der
  gesperrten Schlüssel und der `[bar]`-Teil. Drift wird damit zum Testfehler.
- **Maschinen-Policy:** Die Doku beschreibt Bedrohungsmodell, Rechteprüfung, fail-closed-Fälle
  und Deployment. Sie ist präzise und deckt sich mit dem Installer (`Tessera.wxs:66-80`).
- **CI:** Sie testet die heikelste Logik (Zustandsautomat, simulierter asynchroner Desktop) bei
  jedem Push mit 20 000 Fällen und nachts mit 200 000. Gefundene Fälle werden als Artefakt
  gesichert.
- **Release-Workflow:**
  - Tag und Version müssen übereinstimmen (`release.yml:38-43`).
  - Vorabversionen werden als Prerelease veröffentlicht.
  - Ein manueller Lauf ist ein echter Trockenlauf der Paketierung.
  - Die Tests laufen vor dem Bau.
- **Hardware-Doku (`rgb.md`):** Sie ist ehrlich, z. B. bei der H110i-Frage mit
  Produkt-ID-Tabelle und `tesserac fx usb-devices`.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch

**H1 – Upgrade-Pfad und MSI-Betrieb sind nicht dokumentiert**
- **Fundstellen:**
  - `docs/installation.md` hat keinen Abschnitt zum Upgrade; `upgrad` kommt in README und
    `docs/` nicht vor.
  - Das MSI ist nur in drei Zeilen beschrieben (`installation.md:19-24`). Es fehlen:
    - `msiexec /i Tessera-<v>-x64.msi /qn /l*v log.txt`;
    - die Deinstallation per MSI (`msiexec /x`, Apps & Features);
    - der Hinweis, dass es kein Pro-Benutzer-MSI gibt (für Installationen ohne Adminrechte
      das Zip verwenden).
  - „Uninstall“ (`installation.md:94-107`) beschreibt nur die portable Installation:
    `Remove-Item "$env:LOCALAPPDATA\Programs\Tessera"`, PATH von Hand.
  - Das Verhalten bei einem Upgrade steht nur im Kommentar der WiX-Datei
    (`Tessera.wxs:11-12`, „closed through the Restart Manager“).
- **Folge:**
  - **Upgrade:** Ein Benutzer weiß nicht, dass er erst `tesserac stop` ausführen oder den
    Restart Manager das tun lassen kann. Er erfährt auch nicht, dass Tessera danach nicht neu
    startet (kein `RegisterApplicationRestart`), also bis zur nächsten Anmeldung oder
    `tesserac start` nicht läuft. Der Fall „Upgrade per Intune/SCCM, während mehrere Benutzer
    angemeldet sind“ ist nicht beschrieben.
  - **Zurückrollen:** Unbekannte Schlüssel in der Benutzerdatei sind Fehler
    (`configuration.md:35`). Nach dem Zurückrollen auf eine ältere Version (oder bei geteilten
    Dotfiles) läuft Tessera deshalb ohne die ganze Benutzerdatei (`configuration.md:92`). Das
    ist sicher, überrascht aber und gehört in einen Abschnitt zum Upgrade.
  - **Portable Installation:** Zum Upgrade (stoppen, ersetzen, starten) steht nichts da.
- **Fix:** In `installation.md` die Abschnitte „Upgrade“ und „Silent install / software
  distribution“ ergänzen und „Uninstall“ nach MSI und Zip trennen. Das Verhalten laufender
  Instanzen festhalten, nach Möglichkeit unter Windows ausprobiert. Die Kompatibilitätsregel der
  Konfiguration nennen: neuere Schlüssel werden in einer älteren Version zu Fehlern, Policies
  dagegen zu Warnungen.

### Mittel

**M1 – Keine Code-Signatur und keine Aussage dazu**
- **Fundstellen:**
  - `release.yml:56-89` baut und hasht, signiert aber weder EXEs noch MSI.
  - Die Doku sagt dazu nichts, auch nicht, wie man `SHA256SUMS.txt` prüft.
- **Folge:**
  - SmartScreen warnt beim MSI aus dem Internet.
  - AppLocker/WDAC-Umgebungen können keine Herausgeber-Regel verwenden.
  - Die Prüfsummen liegen im selben Release wie die Dateien und schützen daher nur gegen
    Übertragungsfehler.
- **Fix:**
  - Mindestens eine Aussage zur Signatur und eine Anleitung zur Prüfung mit `Get-FileHash`
    dokumentieren.
  - Günstig und ohne Zertifikat: `actions/attest-build-provenance` für Zip und MSI, mit
    `gh attestation verify` in der Doku.
  - Langfristig Authenticode signieren, z. B. mit Azure Trusted Signing oder SignPath für OSS.

**M2 – MSI: gleiche `x.y.z` wird nicht ersetzt, sondern parallel installiert**
- **Fundstellen:**
  - `release.yml:44-46` streicht die Vorabkennung: `0.2.0-rc.1` und `0.2.0` ergeben beide die
    MSI-Version `0.2.0`.
  - `Tessera.wxs:15-23`: Ohne `ProductCode` erzeugt WiX bei jedem Build einen neuen.
    `<MajorUpgrade>` hat kein `AllowSameVersionUpgrades="yes"`.
- **Folge:**
  - Das Release `0.2.0` über `0.2.0-rc.1` und jeder neu gebaute Dispatch-Stand mit gleicher
    Version werden nicht als Upgrade erkannt.
  - In „Apps & Features“ stehen danach zwei Einträge im selben Ordner. Deinstalliert man einen,
    entfernt die Referenzzählung der Komponenten Dateien des anderen erst beim zweiten.
- **Fix:** Entweder `AllowSameVersionUpgrades="yes"` setzen (ICE61-Warnung akzeptieren) oder
  Vorabversionen auf eine eigene Nummer abbilden (z. B. `0.1.99xx`). Das Verhalten in
  `installation.md` dokumentieren.

**M3 – QMK-Firmware nicht im Release, Doku verlinkt ins Leere**
- **Fundstellen:**
  - Das Zip enthält EXEs, `LICENSE`, `README.md`, Schema und `docs/*.md`
    (`release.yml:63-68`); das MSI nur EXEs, Lizenz und Schema (`Tessera.wxs:41-49`).
  - `firmware/qmk/tessera_rgb.{c,h}` fehlen in beiden.
  - `docs/rgb.md:339-340` verlinkt `../firmware/qmk/tessera_rgb.c` bzw. `.h`; im entpackten
    Zip gibt es diesen Ordner nicht.
- **Folge:** Der Auftraggeber betreibt eine QMK-Tastatur. Mit dem Release allein kann er das
  Modul nicht einbauen, die Anleitung („Copy both files into your keymap folder“) läuft ins
  Leere.
- **Fix:** `firmware/` ins Zip aufnehmen (und optional ins MSI unter `Program Files\Tessera\firmware`),
  oder die Links auf die Dateien des Tags (`…/blob/v<version>/firmware/qmk/…`) umstellen.

**M4 – README-Übersicht veraltet**
- **Fundstellen:**
  - `README.md:23-25` nennt als RGB-Geräte „OpenRGB, WLED, Razer Chroma, Nanoleaf and Govee“.
    Es fehlen die nativen Treiber `qmk`, `roccat` und `corsair-hydro` (`docs/rgb.md:7-16`),
    also genau die Hardware des Auftraggebers. Die beiden laut Auftraggeber irrelevanten
    Hersteller stehen dagegen vorn.
  - `README.md:21-22` nennt 11 von 20 Widget-Arten. Es fehlen disk, keyboard layout, uptime,
    power, microphone, wifi, bluetooth, text und separator (`config/src/bar.rs:716-754`).
  - Parallax-Szenen und die Einstellungsanwendung fehlen in „Features“.
- **Folge:** Die README ist die erste und oft einzige gelesene Seite und verkauft die
  Anwendung unter Wert. Für den Auftraggeber sieht es so aus, als fehle seine Hardware.
- **Fix:** Die Feature-Liste aus den Doku-Seiten aktualisieren. Die RGB-Zeile wie in
  `rgb.md:7-16` ordnen.

**M5 – Lieferkette der Workflows**
- **Fundstellen:**
  - Alle Actions sind nur per Major-Tag gepinnt (`@v4`, `@v2`).
  - `dtolnay/rust-toolchain@master` ist ein Branch (`ci.yml:30, 41, 79, 106`;
    `nightly.yml:28`; `release.yml:29`).
  - Die Drittanbieter-Action `softprops/action-gh-release@v2` läuft mit `contents: write`
    (`release.yml:101-109`).
  - Es gibt keine `.github/dependabot.yml` und keinen `cargo audit`/`cargo deny`-Job.
- **Folge:** Ein kompromittiertes oder verschobenes Tag ändert unbemerkt den Release-Build bzw.
  bekommt Schreibrechte am Repository. Bekannte Schwachstellen in Abhängigkeiten
  (RUSTSEC) fallen nicht auf.
- **Fix:**
  - Actions auf Commit-SHAs pinnen (Tag als Kommentar).
  - Dependabot für `github-actions` und `cargo` einrichten.
  - Einen `cargo deny check advisories licenses`-Job ergänzen; der deckt M7 mit ab.

**M6 – „Offene Punkte“ veraltet und unvollständig; unbegutachtete Änderungen nicht vermerkt**
- **Fundstellen:** `docs/reviews/README.md:31-87`.
  - R3-1 und R3-2 (`:47-52`) stehen als offen da, obwohl `1c51084`, `83561b7` und `0e3312c`
    sie beheben. R3-4 und R3-6 sind laut `350e165` behoben.
  - P6-N20 und P6-N21 sowie die Vorschläge zur Übersichtlichkeit (`:62-65`) sind in `411ac0e`
    umgesetzt.
  - Phase 5 fehlt als eigener Eintrag: M1 und N1–N8 aus `phase-5-attempt-2.md` werden nicht
    geführt. Dafür steht „Phase 5 (Windows)“ nach Phase 6.
  - Nicht vermerkt ist, dass nach den bestandenen Reviews etwa 6 700 Zeilen in
    `rgb`/`fx`/`firmware` (QMK, Roccat, Corsair Hydro, Parallax-Szenen) und etwa 2 800 Zeilen
    in `settings` (Suche, Seitenumbau) hinzukamen. Diese hat kein Reviewer gesehen.
- **Folge:** Der Auftraggeber kann aus dem Index weder ablesen, was wirklich offen ist, noch,
  welcher Code ungeprüft ins Release geht. Darunter sind die Treiber für seine eigene Hardware.
- **Fix:** Den Status je Befund nachführen (z. B. „behoben in `1c51084`, nicht nachgeprüft“).
  Die Phasen in Reihenfolge bringen. Einen Eintrag „Nach dem Review hinzugekommen“ mit den
  Commits anlegen und ein Nach-Review der RGB-Treiber einplanen.

**M7 – Lizenzhinweise der Drittabhängigkeiten fehlen in der Distribution**
- **Fundstellen:**
  - Zip und MSI enthalten nur die eigene MIT-`LICENSE` (`release.yml:66`, `Tessera.wxs:47`).
  - Die Binärdateien bündeln Hunderte Crates unter MIT/Apache-2.0/BSD/Zlib u. a. Deren
    Bedingungen verlangen bei Binärverteilung den Copyright- und Lizenzhinweis.
- **Folge:** formaler Lizenzverstoß bei jeder Weitergabe. In Unternehmen ist das ein typisches
  Ausschlusskriterium bei der Softwarefreigabe.
- **Fix:** `cargo about generate` (oder `cargo deny` + Vorlage) im Release-Workflow und
  `THIRD-PARTY-NOTICES.html` in Zip und MSI aufnehmen.

### Niedrig

**N1 – Ein manueller Lauf auf einem Tag veröffentlicht.** Der Kopfkommentar sagt „running
the workflow manually only builds“ (`release.yml:3-5`). `if: github.ref_type == 'tag'`
(`:100`) gilt aber auch für `workflow_dispatch` mit einem Tag als Ref. Fix: Bedingung um
`github.event_name == 'push'` ergänzen oder den Kommentar anpassen.

**N2 – Ungenutzter Output.** `prerelease` wird berechnet (`release.yml:48`), Publish
berechnet es neu mit `contains(..., '-')` (`:113`). Eine Quelle verwenden.

**N3 – Uneinheitliche Artefaktnamen:** `Tessera-<v>-windows-x64.zip` (`release.yml:60`)
gegenüber `Tessera-<v>-x64.msi` (`:79`). Die Doku nennt nur das MSI-Muster
(`installation.md:19`).

**N4 – Release-Build aus dem Cache.** `Swatinem/rust-cache@v2` im Release-Job
(`release.yml:32`). Tag-Läufe stellen Caches des Default-Branches wieder her. Das Risiko ist
gering, Release-Builds sollten aber ohne Cache laufen (reproduzierbar, keine Cache-Vergiftung).

**N5 – Keine Laufzeitgrenze.** Keine `timeout-minutes` in `ci.yml` und `release.yml` (Standard
6 h). `push` auf alle Branches plus `pull_request` (`ci.yml:3-8`) lässt PR-Branches doppelt
laufen. `cancel-in-progress: true` bricht auch Läufe auf `main` ab.

**N6 – Erweiterte Property-Tests laufen nie.** `rv4_random_sessions_ext_hide`/`_minimize` sind
`#[ignore]` (`crates/core/src/wm/tests_rv4.rs:928-937`). Weder CI noch Nightly ruft
`--ignored` auf (`nightly.yml:32-39`), so bleibt T-3 aus Phase 1 unsichtbar. Fix: im Nightly
mit `continue-on-error: true` und Upload der Fälle laufen lassen.

**N7 – QMK-Modul wird nie kompiliert.** `firmware/qmk/*.c` wird in keiner CI gebaut. Fix: ein
Job mit dem `qmkfm/qmk_cli`-Container, der das Modul in eine Beispiel-Keymap einbaut.

**N8 – Kein CHANGELOG, keine SECURITY.md.** Release-Notes kommen nur aus
`generate_release_notes` (`release.yml:112`). Für Anwender und Administratoren fehlen ein
kuratiertes Änderungsprotokoll (vor allem zu Konfigurations-Änderungen, siehe H1) und ein Weg
für Sicherheitsmeldungen.

**N9 – `review-tests/` ohne Einordnung.** Sieben Dateien auf oberster Ebene ohne README,
nicht kompiliert und nicht in CI. Sie verweisen auf alte Commits und Pfade, einige `_bug`-Tests
scheitern absichtlich. Fix: eine kurze `review-tests/README.md` („Archiv der Reviewer-Tests,
nicht Teil des Builds; übernommene Fassungen liegen in `crates/*/tests/review_*`“), oder
verschieben nach `docs/reviews/tests/`.

**N10 – EXEs ohne Versionsressource und Icon.** Es gibt kein `build.rs` mit
`winresource`/`embed-resource`. Explorer-Eigenschaften, Software-Inventar und
AppLocker-Dateiregeln sehen keine Version und keinen Hersteller. Die Verknüpfungen bekommen ihr
Icon nur aus dem MSI.

**N11 – Links auf `main` statt auf die Version.** `#:schema …/main/schema/tessera.schema.json`
(`crates/config/assets/tessera.toml:1`, `configuration.md:29`) und `ARPHELPLINK …/tree/main/docs`
(`Tessera.wxs:28-29`) zeigen auf den aktuellen Stand, nicht auf die installierte Version. Ein
neuer Schlüssel auf `main` erscheint im Editor als gültig, die installierte Version lehnt ihn
ab. Fix: Tag-URL in Vorlage und MSI (Version ist beim Build bekannt) oder ein Hinweis in der
Doku.

**N12 – „Default hotkeys“ in der README.** `README.md:54-56` nennt Standardbelegungen, laut
`configuration.md:126` haben die eingebauten Standards keine. Gemeint ist die Vorlage von
`tesserac quickstart`/`init`. Fix: „The quickstart template binds …“.

**N13 – Autostart für alle Benutzer nicht vorgesehen.** Das MSI installiert per Maschine, der
Autostart ist nur per Benutzer (`HKCU\…\Run`, `installation.md:64`). Für eine Verteilung fehlt
ein Rezept (HKLM-Run, geplante Aufgabe für Gruppe, GPO) oder eine MSI-Eigenschaft
`AUTOSTART=1`.

**N14 – Falscher Abschnittsname.** `firmware/qmk/tessera_rgb.h:2` verweist auf „QMK
keyboards“; der Abschnitt heißt „A QMK keyboard“ (`docs/rgb.md:335`).

**N15 – Crates nicht als unveröffentlicht markiert.** Kein `publish = false` in den
`crates/*/Cargo.toml`. Ein versehentliches `cargo publish` würde die Namen `tessera-core` usw.
auf crates.io belegen.

**N16 – Migration (Kleinigkeit).** Die README führt bei `tesserac migrate` yasb nicht auf
(`README.md:26-28`), obwohl `migration.md:11` und `cli.md:167` es nennen. Sonst ist die Doku
zur Migration vollständig.

## Was für eine höhere Note nötig wäre

1. **H1:** Abschnitte zu Upgrade, stiller Installation und Deinstallation (MSI und Zip),
   Verhalten laufender Instanzen und Kompatibilität der Konfiguration.
2. **M2:** Upgrade bei gleicher Version im MSI lösen und dokumentieren.
3. **M3 + M4:** Firmware ins Zip oder Tag-Links verwenden; README-Features aktualisieren (RGB:
   QMK, Roccat, Corsair Hydro).
4. **M1 + M7:** Signatur bzw. Provenienz-Attestierung und Prüfanleitung; Drittlizenzen
   generieren und beilegen.
5. **M5:** Actions per SHA pinnen, Dependabot und `cargo deny`.
6. **M6:** „Offene Punkte“ nachführen und unbegutachtete Änderungen samt Nach-Review der
   RGB-Treiber vermerken.
7. **Niedrige Befunde nach Aufwand:** N1, N2, N3, N12, N14 (Minuten); N6, N8, N9, N11 (klein);
   N4, N5, N7, N10, N13, N15.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  Befunde abgewogen, dann gewichtet gemittelt (7.765).
- **Warum nicht niedriger:**
  - Die Referenzdokumentation ist umfangreich, präzise und in großen Teilen durch Tests gegen
    Drift abgesichert.
  - Die CI ist für ein Projekt dieser Größe überdurchschnittlich: Windows plus Linux, MSRV,
    Smoke-Tests und lange Property-Läufe.
  - Die Paketierung funktioniert und enthält alle fünf Programme. Das MSI setzt die
    sicherheitsrelevanten Ordnerrechte der Policy korrekt.
- **Warum nicht höher:**
  - Für ein Release fehlen Upgrade- und Verteilungs-Doku (H1) und eine Aussage zu
    Vertrauen und Signatur (M1).
  - Das MSI-Upgrade bei gleicher Version ist fehlerhaft (M2).
  - Das Paket ist für die Hardware des Auftraggebers unvollständig (M3), und die README stellt
    diese Hardware nicht dar (M4).
  - Bei Lieferkette und Lizenzen fehlen Grundlagen (M5, M7).
  - Der Review-Index gibt den Stand nicht korrekt wieder (M6).
- **Ergebnis:** Der gewichtete Mittelwert ist 7.8 und liegt unter der Schwelle von 8.5, also
  **NICHT BESTANDEN**.

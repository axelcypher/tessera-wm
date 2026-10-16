# Review Phase 11 – Wallpaper-Canvas über alle Monitore, Bild- und Video-Hintergründe (Versuch 4, Nachprüfung)
**Note: 9.2 / 10** — BESTANDEN (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Nachgeprüft werden die Korrekturen der drei niedrigen Befunde aus Versuch 3 (P11v3-N1 bis N3).
Geprüfter Stand ist `dev` auf `28e2418`, darin `b7e1ab3`:

- **P11v3-N1:** `fx wallpapers`, `fx effects`, `fx wallpaper <name>` und `fx effect <name>`
  warten auf den Scan, den sie anstoßen. Der Controller stellt die Anfrage zurück (`Parked`),
  ohne zu blockieren, und antwortet spätestens nach `SCAN_WAIT` = 2 s aus dem letzten Scan.
  Scans tragen die Nummer ihrer Anfrage (`PackageScan::generation`).
- **P11v3-N2:** `Service::new` scannt nicht mehr. Vor dem ersten Scan gibt es keinen Plan, der
  Desktop behält sein normales Hintergrundbild. Die Konfiguration wird beim Start ohne
  Datei-Prüfungen der Medien geladen (`LoadOptions::without_file_checks`, `validate_with`).
- **P11v3-N3:** billigere Sternregel. Bis 6 Leinwandpixel pro Render-Pixel werden 2 × 2 Zellen
  ausgerollt geprüft, darüber höchstens 4 × 4. Bis 3 Leinwandpixel bleibt das Bild bitgleich.

Kriterien und Gewichte sind die aus Versuch 1 bis 3. Am Produktcode habe ich nichts geändert.
Meine Tests:

- `review-tests/phase-11-attempt-4.rs`: Controller und Service über die öffentliche API
  (vorübergehend als `crates/fx/tests/review_p11a4.rs`);
- `review-tests/phase-11-attempt-4-gpu.rs`: Offscreen-GPU-Prüfung der Sternregel
  (vorübergehend über `#[path]` in `crates/fx/src/win/mod.rs` eingehängt).

Für nicht erreichbare Pfade habe ich nur `\\192.0.2.1\share` verwendet.

**Ergebnis:** Alle drei Befunde sind behoben. Die zurückgestellten Antworten halten den
geprüften Wettläufen stand:

- mehrere gleichzeitige Anfragen;
- ein Scan, der nie kommt;
- Beenden während einer wartenden Anfrage;
- ein Scan, der nur Kaputtes findet.

Beim Start wird auf dem Hauptthread nur noch die Konfigurationsdatei gelesen.
`tesserac check` und das Neuladen prüfen die Medien weiter. Die Sternregel kostet auf WARP bei
einem 4K-Monitor nur noch +6–7 % statt +23–50 % und ist bei normalen Skalen auf GPU und WARP
bitgleich.

Neu ist ein niedriger Befund: Auch die LEDs und die Built-ins warten auf den ersten
*vollständigen* Scan. Mit einem nicht erreichbaren Paketverzeichnis starten Wallpaper **und** RGB
also etwa 21 s später; die Doku nennt nur die Wallpaper.

**Was gut gelungen ist:**

- **Zurückgestellte Antworten** (`control.rs:194-203, 256-266`, `service.rs:483-499`):
  - Die Anfrage bekommt die Nummer *ihres* Scans. Der Scanner fasst wartende Aufträge zusammen
    und nimmt den neuesten, also beantwortet ein Scan alle Anfragen bis zu seiner Nummer.
  - Die Reihenfolge bleibt erhalten: Nummer und Frist wachsen mit der Ankunft, die erste wartende
    Anfrage ist immer die erste, die fertig wird.
  - Gemessen: Sechs gleichzeitige Anfragen bei angehaltenem Scan bleiben alle liegen, `Status`
    antwortet in < 100 ms. 5 ms nach dem Freigeben des Scans sind alle beantwortet, mit dem eben
    installierten Paket, aus nur zwei Scans.
  - Beim Beenden fallen die wartenden Antworten weg: Der Client bekommt sofort „tessera-fx is
    shutting down“ (über `route_request`), der Controller endet in 0.2 ms.
- **Start ohne Lesen auf dem Hauptthread** (`service.rs:367-407, 465-476`, `win/mod.rs:153-167`):
  - `Service::new` liest nichts; der erste Scan läuft auf dem Scanner.
  - `emit` gibt bis dahin keinen Plan aus (`service.rs:1121-1125`), die Benachrichtigungen aber
    schon. Ein `wallpaper set` vor dem ersten Scan geht nicht verloren: Der erste Plan zeigt es
    (mein Test).
  - Ohne Scanner (Thread startet nicht) scannt `ensure_scanned` beim ersten Input wie bisher.
  - Gemessen: Laden der Konfiguration mit Video und Ebenenbild auf der Freigabe ohne
    Datei-Prüfung **6.2 ms** (mit Prüfung 21.0 s und zwei Warnungen).
  - Die einzigen Medienprüfungen der Validierung (`validate.rs:1110, 1169`) hängen an
    `check_files`. Alle anderen Aufrufer (`tesserac check`, Einstellungen, Daemon, Neuladen in
    `standard_loader`) laden mit `check_files = true` (mein Test: Das Neuladen warnt vor einem
    fehlenden Video).
- **Sternregel** (`aurora/shader.hlsl:86-126`, `nebula/shader.hlsl:83-123`):
  - Nur noch der Hash der Zellen wird verglichen, `star_at` und das Funkeln laufen nur dort, wo
    ein Stern ist.
  - Ein Vergleich mit der ersten Fassung zeigt: Bei 4 und 8 Leinwandpixeln zeigt sie Sterne an
    genau denselben Render-Pixeln (0 Abweichungen in der Sternmaske, 3–18 Pixel mit anderer
    Helligkeit, wenn zwei Sterne in einen Pixel fallen).

## Kriterien und Gewichte

Wie in Versuch 1 bis 3.

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Leinwand (Nahtlosigkeit) | 20 % | 9.3 | **Selbst geprüft:** <ul><li>Bitgleich zu den Shadern vor der Regel in voller Größe, auf WARP **und** der RTX 2070 SUPER, drei Zeitpunkte: 1080p eigene Leinwand, 1080p `"desktop"`, 4K bei 1080 Zeilen (2 px), 4K bei 720 Zeilen (genau 3 px); 0 abweichende Pixel.</li><li>Dichte bei 5/6/7/12 Leinwandpixeln: 92–112 %, wie die erste Fassung.</li></ul> **Grenze:** Ab 16 Leinwandpixeln fällt die Dichte auf 57 % (erste Fassung 95–97 %). Das ist in `wallpapers.md:671-672` dokumentiert („enough up to 12“) und tritt nur bei extrem kleinem `render_scale` auf; ohne Abzug. |
| Robustheit Bild/Video | 15 % | 9.2 | **Behoben:** N1 und N2, Wettläufe wie oben geprüft. **Neu:** <ul><li>P11v4-N1: Wallpaper und LEDs warten auf den ersten vollständigen Scan, mit nicht erreichbarem Verzeichnis 21 s.</li></ul> **Kleinigkeit:** Vor dem ersten Scan meldet `wallpaper set` „showing 'plasma' on all monitors“, obwohl noch nichts gezeigt wird. |
| Kompatibilität | 10 % | 9.2 | Unverändert. `LoadOptions` hat ein neues öffentliches Feld `check_files`; ein Struct-Literal von außen bräche. Im Workspace baut keiner es so, `Default`, `standard()` und `unverified()` setzen es. |
| Performance / geringe Last | 15 % | 9.3 | **Behoben:** P11v3-N3. **Gemessen** (M2): <ul><li>WARP, 4K bei 540 Zeilen: +7 % (`aurora`) und +6 % (`nebula`) gegen die Shader vor der Regel; die erste Fassung kostete +50 % bzw. +23 %.</li><li>RTX 2070 SUPER: +3–6 % bei 4 und 6 px, absolut ≤ 0.004 ms.</li></ul> **Rest ohne Abzug:** Im Schleifenfall (> 6 px, z. B. 4K bei 300 oder 270 Zeilen) bleiben auf WARP +36–43 %. Das betrifft nur einen sehr kleinen `render_scale` neben Software-Rendering und ist noch halb so teuer wie die erste Fassung. |
| Feature-Vollständigkeit | 15 % | 9.1 | Neu installierte Pakete werden von der ersten Anfrage gefunden. Unverändert vollständig. |
| Testqualität & Abdeckung | 10 % | 9.2 | **Gut:** <ul><li>Meine Tests aus Versuch 3 sind übernommen, der rote `bug_`-Test prüft jetzt das richtige Verhalten.</li><li>Neu: `ok_requests_wait_for_a_slow_scan_at_most_two_seconds`, `ok_p11v3_n2_the_start_does_not_scan_on_the_caller`, `file_checks_can_be_left_out`.</li><li>Der GPU-Test vergleicht mit dem Stand vor der Regel und mit der ersten Fassung.</li></ul> **Lücken:** Beenden mit wartender Anfrage, mehrere gleichzeitige Anfragen und ein Scan, der nie kommt, sind nur in meinen Tests geprüft. `ok_requests_wait_for_a_slow_scan…` fordert 1.9–3.5 s, das ist unter Last eng. |
| Codequalität & Sicherheit | 5 % | 9.2 | <ul><li>Klein und lesbar: `scan_for`/`has_scan` im Service, das Warten im Controller.</li><li>`ensure_scanned` hält den Fall ohne Scanner einfach.</li><li>Kleinigkeit: Eine Anfrage, die die Richtlinie ohnehin ablehnt (gesperrter Schlüssel), wartet trotzdem bis zum Scan.</li></ul> |
| Dokumentation | 10 % | 9.0 | **Korrigiert:** CHANGELOG (umgebrochen, Start, Warten bis 2 s), `wallpapers.md:891-894` (Start, nur die Konfigurationsdatei), Dichte bis 12 px. **Ungenau:** <ul><li>`CHANGELOG.md:73-74` nennt `fx effects` nicht unter den wartenden Befehlen.</li><li>`wallpapers.md` erwähnt das Warten der Listen nicht.</li><li>P11v4-N1: „the wallpapers appear once the package directories are scanned“ verschweigt, dass auch die LEDs warten.</li></ul> |

**Rechnung:**
0.20 × 9.3 + 0.15 × 9.2 + 0.10 × 9.2 + 0.15 × 9.3 + 0.15 × 9.1 + 0.10 × 9.2 + 0.05 × 9.2 + 0.10 × 9.0
= 1.860 + 1.380 + 0.920 + 1.395 + 1.365 + 0.920 + 0.460 + 0.900 = **9.200 ≈ 9.2**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P11v3-N1: Listen und `wallpaper set` antworten aus dem vorigen Scan | **BEHOBEN** | <ul><li>`control.rs:38, 194-203, 256-266`, `service.rs:483-499`, `offload.rs:136-140, 182-216`.</li><li>Übernommen: `ok_p11v3_n1_a_package_installed_just_before_is_found`.</li><li>Meine Tests: `ok_concurrent_requests_wait_for_the_same_scan` (sechs Anfragen, alle nach dem Scan, 5 ms danach), `ok_a_first_scan_that_does_not_come` (je 2.0 s, Built-ins), `ok_shutdown_while_requests_wait_for_a_scan` („shutting down“, 0.2 ms).</li></ul> |
| P11v3-N2: Start liest Paketverzeichnisse und Medienpfade auf dem Hauptthread | **BEHOBEN** (Rest: P11v4-N1) | <ul><li>`service.rs:402-407, 465-476, 1121-1125`, `win/mod.rs:153-167`, `load.rs:131-161`, `validate.rs:98-110, 1110, 1169`.</li><li>Übernommen: `ok_p11v3_n2_the_start_does_not_scan_on_the_caller`, `ok_the_start_is_not_held_up_by_an_unreachable_directory` (ignoriert).</li><li>Meine Tests: `info_start_options_skip_the_unreachable_media` (6.2 ms gegen 21.0 s), `ok_the_reload_still_checks_the_media_files`, `ok_the_first_plan_without_user_packages_and_with_a_failing_scan` (6 ms bzw. 11 ms bis zum ersten Plan).</li></ul> |
| P11v3-N3: Sternregel teuer beim Software-Rendering auf 4K | **BEHOBEN** | `aurora/shader.hlsl:86-126`, `nebula/shader.hlsl:83-123`; Messung M2; bitgleich bis 3 px (M3). |
| Kleinigkeit `CHANGELOG.md:71` (142 Zeichen) | **BEHOBEN** | Der Absatz ist neu umbrochen. |

## Neue Befunde

### Kritisch, Hoch, Mittel
Keine gefunden.

### P11v4-N1 (Niedrig, Lektüre und Test): Auch die LEDs und die Built-ins warten auf den ersten vollständigen Scan

**Ursache:**

- `emit` gibt vor dem ersten Scan gar keine Ausgaben zurück (`service.rs:1121-1125`). Zum Plan
  gehören auch die RGB-Ausgabe (`RenderPlan::rgb`) und die Built-in-Wallpaper.
- Der erste Scan liest alle Suchverzeichnisse zusammen (`offload.rs:146-159`). Ist eines davon
  nicht erreichbar, kommt er erst nach dessen Zeitüberschreitung.

**Folge:**

- Mit `directories = ['\\NAS\wallpapers']` bei ausgeschaltetem NAS bleiben nach dem Anmelden
  etwa 21 s lang alle Monitore beim Windows-Hintergrund und **alle LEDs** im Zustand des
  Herstellers, auch wenn nur Built-ins und lokale Effekte benutzt werden.
- In meinem Test mit einem Scan, der nie kommt, gab es keinen Plan, solange der Scan ausstand.
- Vorher stand der ganze Dienst diese 21 s. Das ist also eine Verbesserung (IPC antwortet), aber
  `wallpapers.md:893-894` und der CHANGELOG sagen nur „the wallpapers appear once the packages
  are scanned“.

**Korrektur:** Den ersten Plan schon mit dem Ergebnis der lokalen Verzeichnisse ausgeben (ein
schneller erster Scan ohne die Zusatzverzeichnisse der Konfiguration, danach der vollständige).
Oder wenigstens in der Doku sagen, dass auch RGB bis dahin wartet.

**Bewertung:** Niedrig. Einmalig beim Start, nur mit nicht erreichbarem Paketverzeichnis.

### Beobachtungen ohne Befund

- **Antwort vor dem ersten Scan:** `wallpaper set` meldet „showing …“, gezeigt wird es erst mit
  dem ersten Plan. Nach höchstens einem Scan stimmt es.
- **Gesperrte Schlüssel:** Eine `wallpaper set`-Anfrage, die die Richtlinie ablehnt, wartet
  trotzdem bis zu 2 s auf den Scan.
- **Reihenfolge gegenüber anderen Anfragen:** Eine wartende `wallpaper set` kann von einer später
  gestellten, nicht wartenden Anfrage eines anderen Clients überholt werden. `tesserac` wartet je
  Aufruf auf die Antwort, für einen einzelnen Client bleibt die Reihenfolge also erhalten.

## Messwerte

Release-Build, offscreen, eigene D3D11-Geräte. Das installierte Tessera rendert nebenher.

### M1: Controller und Start

| Messung | Ergebnis |
|---|---|
| Sechs gleichzeitige Anfragen (Listen, `wallpaper set`), Scan 300 ms angehalten | alle nach der Freigabe, letzte 5.4 ms danach; 6 Suchaufrufe (2 Scans) |
| `Status` währenddessen | < 100 ms |
| Beenden bei wartenden Anfragen | Controller 0.2 ms; Antwort „tessera-fx is shutting down“ |
| Erster Scan kommt nie: `wallpaper set`, `fx wallpapers`, `fx effects` | je 2.000 s, aus den Built-ins; kein Plan |
| Erster Plan ohne Nutzerpakete / mit kaputten Paketen | 6.0 ms / 11.2 ms |
| Konfiguration mit Medien auf `\\192.0.2.1`: ohne / mit Datei-Prüfung | 6.2 ms (0 Warnungen) / 21.0 s (2 Warnungen) |

### M2: Kosten der Sternregel (ms pro Frame, bestes von 5, 4K-Monitor in der Desktop-Leinwand)

| Gerät, Fall | aurora vorher / 1. Fassung / jetzt | nebula vorher / 1. Fassung / jetzt |
|---|---|---|
| WARP, 540 Zeilen (4 px) | 4.284 / 6.429 / 4.565 (+7 %) | 4.580 / 5.649 / 4.859 (+6 %) |
| WARP, 360 Zeilen (6 px) | 1.785 / 2.952 / 1.948 (+9 %) | 1.931 / 2.554 / 2.009 (+4 %) |
| WARP, 300 Zeilen (7.2 px, Schleife) | 1.258 / 2.545 / 1.741 (+38 %) | 1.345 / 2.053 / 1.836 (+36 %) |
| WARP, 270 Zeilen (8 px, Schleife) | 1.099 / 2.378 / 1.569 (+43 %) | 1.178 / 1.809 / 1.634 (+39 %) |
| RTX 2070 SUPER, 540 / 360 Zeilen | 0.069 / 0.088 / 0.071; 0.031 / 0.039 / 0.032 | 0.082 / 0.094 / 0.086; 0.037 / 0.042 / 0.039 |
| RTX 2070 SUPER, 300 / 270 Zeilen | 0.021 / 0.036 / 0.026; 0.018 / 0.030 / 0.022 | 0.026 / 0.034 / 0.030; 0.021 / 0.028 / 0.025 |

„Vorher“ ist `580798a^`, „1. Fassung“ `9d532cd`.

### M3: Bild und Dichte

- **Bitgleich zu `580798a^`** in voller Größe, Bilder 0, 45 und 300, auf WARP und der RTX 2070
  SUPER: 1080p eigene Leinwand, 1080p `"desktop"`, 4K bei 1080 Zeilen, 4K bei 720 Zeilen;
  jeweils 0 Pixel verschieden.
- **Dichte** (Anteil der Sterne der vollen Auflösung):

  | Leinwandpixel pro Render-Pixel | aurora jetzt / 1. Fassung | nebula jetzt / 1. Fassung |
  |---|---|---|
  | 5 | 112 % / 112 % | 107 % / 107 % |
  | 6 | 100 % / 100 % | 101 % / 101 % |
  | 7 | 100 % / 100 % | 100 % / 100 % |
  | 12 | 97 % / 97 % | 92 % / 92 % |
  | 16 | 57 % / 97 % | 57 % / 95 % |

- **Gleiche Sterne wie die erste Fassung** bei 4 und 8 px: Sternmaske identisch; 3–18 Pixel
  mit anderer Helligkeit.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` auf `28e2418`. Am Ende `cargo clean`.
- **Formatierung und Clippy:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug), alle grün:
  - `tessera-fx`: 289 bestanden, 31 ignoriert (Lib und Integrationstests);
  - `tessera-config`: 377 bestanden;
  - `tessera-settings`: 289 bestanden, mit den drei üblichen `--skip`.
- **Eigene Tests**, grün, danach aus der Crate entfernt:
  - `review-tests/phase-11-attempt-4.rs` (Release, `--include-ignored`): 6 von 6;
  - `review-tests/phase-11-attempt-4-gpu.rs` (Release): 4 von 4.
- **Nicht ausgeführt:** Prüfung mit `--target x86_64-pc-windows-gnu` (Ziel nicht installiert).
- **Code-Lektüre:** vollständiger Diff von `b7e1ab3`, dazu im Kontext `Controller::run/step`,
  `Service::new/start/handle/request/emit/apply_scan`, `PackageScanner`, `win/mod.rs`,
  `load.rs` und `validate.rs` (alle Dateizugriffe).

## Nur an echter Hardware prüfbar

Ich habe kein Tessera-Programm gestartet und nicht mit dem laufenden Tessera gesprochen. Offen:

- **Echtes NAS beim Anmelden** mit Paketverzeichnis darauf: Wie lange bleiben Desktop und LEDs
  beim Hersteller-Zustand (P11v4-N1)?
- **Neues Paket** über den Explorer kopieren, sofort `tesserac fx wallpaper set` (sollte jetzt
  beim ersten Mal gelingen).
- Weiter aus Versuch 1 bis 3: Gerätverlust mit laufendem Video, HEVC/VP9/AV1, HDR, gemischte DPI.

## Priorisierte Korrekturliste

1. **P11v4-N1:** erster Plan mit den lokalen Paketen, oder Doku um „auch RGB wartet“ ergänzen.
2. Kleinigkeiten: `fx effects` im CHANGELOG nennen. In `wallpapers.md` sagen, dass Listen und
   `set` bis zu 2 s auf den Scan warten. Die Antwort von `wallpaper set` vor dem ersten Scan
   anpassen.

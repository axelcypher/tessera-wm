# Review Phase 11 – Wallpaper-Canvas über alle Monitore, Bild- und Video-Hintergründe (Versuch 3, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Nachgeprüft werden die Korrekturen der Befunde aus Versuch 2 (P11v2-M1, N1–N3 und die
Kleinigkeiten) auf `dev`, Stand `9ae6702`:

- `580798a`: Existenzprüfung des Videos auf dem Dekoder-Thread (`VideoPlayer::open_checked`),
  `ShaderCache::invalidate` im Worker, `VideoRetry` (Backoff ab jedem Fehlschlag,
  Stabilitätsfenster 60 s, Meldung einmal pro Serie), `Surface.holding`, Sternregel für grobe
  Render-Pixel in `aurora`/`nebula` (`star_at`), Kommentar in `release_gpu`, Doku;
- `09c5977`: Der Controller-Thread wartet nicht mehr auf Nutzerpfade. Neues Modul
  `crates/fx/src/offload.rs` mit `FileVersions` (Änderungszeiten auf `fx-file-versions`) und
  `PackageScanner` (Scan, Lesen aller Paketquellen und Hot-Reload-Watcher auf `fx-packages`);
  Laden der Konfiguration auf `fx-config`; `Input::FilesChanged`, `Input::Packages`,
  `ControlEvent::ConfigLoaded`.

Geprüft habe ich die Korrekturen und ihre Wechselwirkungen: Bleiben Render- **und**
Controller-Thread bei nicht erreichbaren Pfaden frei, gibt es Wettläufe durch die asynchronen
Ergebnisse, enden die Hilfsthreads, stimmt „never stalls“, kostet etwas Leistung. Kriterien und
Gewichte sind die aus Versuch 1 und 2. Am Produktcode habe ich nichts geändert. Meine Tests:

- `review-tests/phase-11-attempt-3.rs`: Controller und Service über die öffentliche API
  (vorübergehend als `crates/fx/tests/review_p11a3.rs`);
- `review-tests/phase-11-attempt-3-gpu.rs`: Offscreen-GPU-Messung der Sternregel (vorübergehend
  über `#[path]` in `crates/fx/src/win/mod.rs` eingehängt).

Für nicht erreichbare Pfade habe ich nur `\\192.0.2.1\share` (RFC 5737) verwendet.

**Ergebnis:** Der mittlere Befund ist behoben, und zwar gründlicher als verlangt: Nicht nur der
Render-Thread, auch der Controller (IPC-Antworten, Pausieren, Playlist) wartet nicht mehr auf
Bilder, Videos, Paketverzeichnisse oder die Konfiguration. Auch N1–N3 sind behoben. Gemessen:

- `VideoPlayer::open` auf `\\192.0.2.1\share\video.mp4` kehrt nach **0.12 ms** zurück; der
  Dekoder meldet „does not exist“ nach 21.0 s.
- Controller mit Video, Bild und Paketverzeichnis auf der Freigabe und einem Neuladen der
  Konfiguration: langsamste `Status`-Antwort **6.3 ms** über 33 s; Beenden in 1.7 ms.
- Ein leerlaufender Controller mit allen drei Hilfsthreads kostet **0 ns CPU in 10 s**.
- Die Built-ins kosten mit und ohne `span = "desktop"` so viel wie vorher; bis 3 Leinwandpixel pro
  Render-Pixel zeichnen sie bitgleich.

Neu sind drei niedrige Befunde:

- **P11v3-N1:** Listen und `wallpaper set` antworten aus dem vorigen Scan; ein gerade installiertes
  Paket wird von der ersten Anfrage nicht gefunden.
- **P11v3-N2:** Beim Start scannt `Service::new` die Paketverzeichnisse und `load_config` prüft die
  Medienpfade auf dem Hauptthread; ein nicht erreichbarer Pfad verzögert den Start um 21 s. Doku
  und CHANGELOG sagen „only read on helper threads“.
- **P11v3-N3:** Die neue Sternregel kostet bei Software-Rendering eines 4K-Monitors (540 Zeilen)
  24–41 % mehr Zeit pro Frame.

**Was gut gelungen ist:**

- **M1 auf dem Render-Thread** (`video.rs:183-213`): `open` legt nur noch den Player an, die
  Prüfung `exists` läuft als erstes auf dem Dekoder-Thread. Wird der Player während der Prüfung
  verworfen, meldet er keinen Fehler mehr (`stop`). Der Fehler weckt den Render-Thread
  (`set_failed`, `:698-701`). Tests mit blockierender Prüfung und echtem UNC-Pfad.
- **M1 auf dem Controller** (`offload.rs`, `service.rs:407-427`, `control.rs:140-146, 244-268`):
  - `FileVersions::version` antwortet sofort aus dem letzten Ergebnis und stellt höchstens eine
    Prüfung pro Datei in die Warteschlange (`pending`). Der erste Befund zählt nicht als
    Änderung; eine Datei wird also nicht doppelt geladen.
  - Nebeneffekt, der gut ist: Fällt ein NAS weg, ändert sich der Schlüssel einer nie ersetzten
    Datei nicht (Version bleibt `None`), das gehaltene letzte Bild bleibt. Kommt das NAS zurück,
    bekommt die Datei sofort einen neuen Plan und wird ohne Warten auf den Backoff neu geöffnet.
    Vorher kippte der Schlüssel bei jedem Wegfall auf `(path, None)`.
  - `PackageScanner` fasst wartende Anfragen zusammen (nur die neueste) und erneuert den Watcher
    selbst. Die Programme aller Pakete werden auf dem Hilfsthread gelesen; der Controller baut
    nur noch aus `scanned`.
  - Der Lader der Konfiguration ist ein einzelner Thread mit Warteschlange: Änderungen während
    eines Ladevorgangs ergeben genau einen weiteren, die Ergebnisse kommen in Reihenfolge. Eine
    ältere Konfiguration kann eine neuere nicht überholen (mein Test: 5 Änderungen während eines
    1.5-s-Ladevorgangs → 2 Ladevorgänge, die neueste gilt).
- **Kein Hängen, kein Leck beim Beenden:** Der Controller endet sofort, auch wenn Scanner und Lader
  blockieren (gemessen 0.55 ms). Die Hilfsthreads enden, sobald ihr Aufruf zurückkehrt, und geben
  ihre Closures frei (geprüft über die Referenzzähler).
- **N1:** `VideoRetry` (`render.rs:404-470`) verdoppelt ab jedem Fehlschlag, auch wenn das Video
  dazwischen kurz spielte; erst 60 s Spielen beenden die Serie. Warnung und `media-error` einmal
  pro Serie. Getestet als reine Zustandsmaschine und über `update_media`
  (`a_missing_video_is_retried_quietly`: 2, 4, 8, 16, 32 s, eine Meldung).
- **N2:** `holding` (`render.rs:594, 647-664, 2113, 2236-2239, 2317-2320`): Beim ersten Laden steht
  das vorige Wallpaper still; muss trotzdem gezeichnet werden (neue Größe, neue Ebenen), erscheint
  ab dann `color`. So dokumentiert.
- **N3:** Ab mehr als 3 Leinwandpixeln pro Render-Pixel nimmt jeder Render-Pixel den hellsten
  Stern der Zellen, die in ihm beginnen (höchstens 8 × 8). Der übernommene Test fordert 85–115 %
  der Sterne bei 4 und 8 Pixeln.
- **Kleinigkeiten:** Kommentar in `release_gpu` (`render.rs:1807-1809`) und Videokosten in der Doku
  stimmen jetzt.

## Kriterien und Gewichte

Wie in Versuch 1 und 2.

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Leinwand (Nahtlosigkeit) | 20 % | 9.3 | **Behoben:** P11v2-N3; Dichte bei groben Render-Pixeln gehalten. **Selbst geprüft:** Bis 3 Leinwandpixel pro Render-Pixel ist das Bild bitgleich zu vorher (1080p eigene Leinwand, 1080p `"desktop"`: 0 abweichende Pixel; `ok_p11a3_stars_unchanged_up_to_three_canvas_pixels`). Nahtlosigkeitstests unverändert grün. |
| Robustheit Bild/Video | 15 % | 9.1 | **Behoben:** M1 (Render-Thread und Controller), N1, N2. Asynchrone Ergebnisse in richtiger Reihenfolge, keine hängenden Threads. **Neu:** <ul><li>P11v3-N1: Anfragen antworten aus dem vorigen Scan; nach einer Konfiguration mit neuem Paketverzeichnis kann bis zum Eintreffen des Scans kurz „there is no wallpaper named …“ gelten (Lektüre: `service.rs:583, 633-638`).</li><li>P11v3-N2: Start blockiert 21 s bei einem nicht erreichbaren Pfad.</li></ul> |
| Kompatibilität | 10 % | 9.2 | Unverändert. `SearchFn` und `ConfigLoader` sind jetzt `Arc` statt `Box` (öffentliche API von `tessera-fx`; nur intern genutzt). |
| Performance / geringe Last | 15 % | 9.1 | **Behoben:** M1, kein Stillstand mehr. **Gemessen:** Built-ins auf der RTX 2070 SUPER vorher/nachher im Rauschen (Verhältnis 0.92–1.11, M2); Leerlauf mit Hilfsthreads 0 % CPU; Status-Antworten ≤ 6.3 ms mit nicht erreichbaren Pfaden. **Abzug:** P11v3-N3 (WARP, 4K: +24–41 % pro Frame). Kleinigkeit: Jeder Scan liest jetzt alle Paketquellen, nicht nur die benutzten (wenige KB je Paket). |
| Feature-Vollständigkeit | 15 % | 9.0 | Unverändert vollständig. Neu: Ein Video auf einem zurückkehrenden NAS wird sofort neu geöffnet. |
| Testqualität & Abdeckung | 10 % | 9.2 | **Gut:** Regressionstest zu jedem Befund, blockierende Prüffunktionen statt Netzwerk (`versions_never_wait_for_the_file_system`, `the_scanner_scans_on_its_own_thread`, `deciding_never_waits_for_media_files`, `opening_never_waits_for_the_file_system`), ein ignorierter Test mit echtem UNC-Pfad, `a_missing_video_is_retried_quietly` über `update_media`, meine Tests aus Versuch 2 übernommen. **Lücken:** kein Test für Antworten direkt nach einer Paketinstallation (N1), keiner für die Reihenfolge der Konfigurationsladevorgänge und das Beenden mit blockierten Helfern (meine Tests decken das ab). |
| Codequalität & Sicherheit | 5 % | 9.1 | <ul><li>`offload.rs` ist klein, gut dokumentiert, ohne `unwrap`; Rückfall auf synchrone Arbeit, wenn ein Thread nicht startet.</li><li>`VideoStep` macht die Entscheidungen lesbar.</li><li>Kleinigkeit: Im Controller bleiben `package_watcher`/`watched_dirs` nur noch für den Rückfall ohne Scanner.</li></ul> |
| Dokumentation | 10 % | 8.9 | **Korrigiert:** Neuversuch, Laden, Dichte der Sterne, Videokosten, Thread-Tabelle in `lib.rs`. **Ungenau:** <ul><li>„files the configuration names … are only read on helper threads“ (`CHANGELOG.md:54-60`, `wallpapers.md:886-890`) gilt nicht für den Start (N2).</li><li>`CHANGELOG.md:71` ist 142 Zeichen lang (sonst Umbruch bei 100).</li></ul> |

**Rechnung:**
0.20 × 9.3 + 0.15 × 9.1 + 0.10 × 9.2 + 0.15 × 9.1 + 0.15 × 9.0 + 0.10 × 9.2 + 0.05 × 9.1 + 0.10 × 8.9
= 1.860 + 1.365 + 0.920 + 1.365 + 1.350 + 0.920 + 0.455 + 0.890 = **9.125 ≈ 9.1**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P11v2-M1: Stillstand des Render-Threads bei Videos auf nicht erreichbaren Netzpfaden | **BEHOBEN**, auf Render-Thread und Controller | <ul><li>`video.rs:183-213` (`open_checked`), `compile.rs:524-527` (`invalidate` im Worker).</li><li>`offload.rs`, `service.rs:407-427, 596-614, 708-713, 733-737`, `control.rs:140-146, 244-268`.</li><li>`opening_a_video_on_an_unreachable_share_returns_at_once` (ignoriert, ausgeführt): `open` 0.12 ms, Antwort des Dekoders 21.0 s.</li><li>Mein `ok_the_controller_answers_while_user_paths_are_unreachable`: langsamste Antwort 1.7 ms (Video) bzw. 6.3 ms (Neuladen mit Bild und Paketverzeichnis auf der Freigabe).</li><li>Rest: Start (P11v3-N2).</li></ul> |
| P11v2-N1: kein Backoff für ein Video, das immer wieder bricht | **BEHOBEN** | `render.rs:99, 404-470, 1989-2011`; Tests `a_video_that_breaks_again_after_playing_backs_off` (4 … 300 s), `broken_videos_are_retried_with_backoff`, `a_missing_video_is_retried_quietly` (eine Meldung bei fünf Versuchen). |
| P11v2-N2: voriges Programm mit den Eingaben der neuen Szene | **BEHOBEN** | `render.rs:594, 651, 659-664, 2113, 2236-2239, 2317-2320`; Test `a_held_wallpaper_stands_still_while_the_picture_loads`; `wallpapers.md:883-886`. |
| P11v2-N3: Sterne dünner bei groben Render-Pixeln | **BEHOBEN** (Kosten: P11v3-N3) | `aurora/shader.hlsl:56-61, 78-98`, `nebula/shader.hlsl:52-56, 73-94`; `stars_keep_their_density_at_coarse_render_scales` (85–115 %); `wallpapers.md:669-671`. |
| Kleinigkeiten (Kommentar `release_gpu`, Videokosten) | **BEHOBEN** | `render.rs:1807-1809`; `wallpapers.md:423-426`. |

## Neue Befunde

### P11v3-N1 (Niedrig, gemessen): Listen und `wallpaper set` antworten aus dem vorigen Scan

**Ursache:** `ListWallpapers`, `ListEffects`, `SetWallpaper` und `SetEffect` rufen `rescan()` und
lesen danach sofort `self.wallpapers`/`self.effects` (`service.rs:1268, 1277, 1298, 1342`). Mit dem
Scanner stellt `rescan` nur eine Anfrage; das Ergebnis kommt später als `Input::Packages`. Vor
`09c5977` war der Scan synchron, die Antwort enthielt das neue Paket.

**Gemessen** (`bug_p11v3_n1_a_package_installed_just_before_is_not_found`, rot): Ein Paket wird
angelegt, direkt danach:

- `ListWallpapers` listet es nicht;
- `SetWallpaper mine` antwortet „there is no wallpaper named 'mine' (available: aurora, …)“;
- nach dem Eintreffen des Scans findet die nächste Anfrage es.

**Folge:** `tesserac fx wallpaper set <neu>` kurz nach dem Kopieren eines Pakets schlägt fehl,
wenn der Hot-Reload-Watcher den Scan noch nicht ausgelöst hat (oder nicht läuft). Ähnlich nach
einer Konfiguration mit neuem Paketverzeichnis: Bis der Scan kommt, baut `build_program` für ein
dort liegendes Wallpaper ein „unavailable“-Programm (Lektüre).

**Korrektur:** Bei diesen Anfragen auf einen laufenden Scan warten (Antwort zurückstellen, mit
Obergrenze), oder nur bei „nicht gefunden“ einmal synchron mit kurzer Frist scannen; alternativ in
der Doku sagen, dass neue Pakete nach dem Hot Reload erscheinen.

**Bewertung:** Niedrig. Meist ist der Watcher schneller als der Nutzer, und die zweite Anfrage
gelingt.

### P11v3-N2 (Niedrig, gemessen): Der Start liest Paketverzeichnisse und Medienpfade auf dem Hauptthread

**Ursache:**

- `Service::new` ruft `rescan()` ohne Scanner, also synchron (`service.rs:398`); erst
  `Controller::run` startet die Hilfsthreads (`control.rs:142`).
- `win/mod.rs:166` lädt die Konfiguration mit Validierung (`is_file` auf Medienpfade) vor allem
  anderen; `win/mod.rs:226` erzeugt den Service auf dem Hauptthread, vor dem Start des
  IPC-Servers und der Nachrichtenschleife.

**Gemessen** (`info_the_start_scans_on_the_caller`): `Service::new` mit
`directories = ['\\192.0.2.1\share\wallpapers']` braucht **21.0 s**.

**Folge:** Mit einem nicht erreichbaren Paketverzeichnis oder Medienpfad startet `tessera-fx`
rund 21 s später (je nicht erreichbarem Server); so lange antwortet `tesserac fx` „not running“.
Der CHANGELOG (`:54-60`) und `wallpapers.md:886-890` sagen, diese Pfade würden „only … on helper
threads“ gelesen.

**Korrektur:** `Service::new` ohne Scan beginnen (nur Built-ins) und den ersten Scan dem Scanner
überlassen, oder die Doku auf „after the start“ einschränken. Die Validierung beim Start könnte die
Medienprüfung überspringen und sie dem Lader überlassen.

**Bewertung:** Niedrig. Einmalig, betrifft nur den Start; Monitore und RGB stehen danach nicht.

### P11v3-N3 (Niedrig, gemessen): Die Sternregel kostet beim Software-Rendering auf 4K mehr

**Ursache:** Ab mehr als 3 Leinwandpixeln pro Render-Pixel durchläuft jeder Pixel bis zu 8 × 8
Zellen (`aurora/shader.hlsl:82-97`, `nebula/shader.hlsl:79-94`). Das ist genau der Fall eines
4K-Monitors auf WARP (höchstens 540 Zeilen: 4 Leinwandpixel).

**Gemessen** (M2, `info_p11a3_star_rule_cost_on_warp`): WARP, 4K-Monitor bei 540 Zeilen:
`aurora` 11.1 → 15.6 ms pro Frame (+41 %), `nebula` 8.0 → 9.8 ms (+24 %). Bei 5 fps auf WARP sind
das etwa 2 % eines Kerns mehr pro 4K-Monitor. Auf der GPU bei groben Skalen +0.01–0.04 ms; bei
normalen Skalen keine Mehrkosten.

**Korrektur:** Statt der Schleife eine Zelle in der Größe des Render-Pixels mit entsprechend
erhöhter Wahrscheinlichkeit würfeln (gleiche Dichte, O(1)), oder die Schleife auf die Zellen
beschränken, die der Pixel wirklich überdeckt (bei 4 Pixeln höchstens 2 × 2).

**Bewertung:** Niedrig. Software-Rendering ist ein Notbetrieb; die absoluten Kosten sind klein. Der
Auftraggeber verlangt aber ausdrücklich keine Leistungseinbuße.

### Beobachtungen ohne Befund

- **Eine blockierte Prüfung hält die anderen auf:** `FileVersions` prüft nacheinander. Liegt ein
  Video auf einem nicht erreichbaren NAS, bemerkt der Helfer eine ersetzte lokale Bilddatei erst
  nach dessen Zeitüberschreitung (bis 21 s). Unkritisch.
- **Veralteter Scan nach Konfigurationswechsel:** Lief beim Wechsel noch ein Scan mit den alten
  Verzeichnissen, wird er erst angewandt und kurz darauf vom neuen ersetzt. Vorübergehend.
- **Verworfener Dekoder während der Prüfung:** Jeder Neuversuch auf einen nicht erreichbaren Pfad
  startet einen Dekoder-Thread, der bis zu 21 s blockiert; durch den Backoff (Fehlschlag erst nach
  21 s) laufen höchstens ein bis zwei gleichzeitig.

## Messwerte

Release-Build, offscreen, eigene D3D11-Geräte. Das installierte Tessera rendert nebenher.

### M1: Nicht erreichbare Pfade (`\\192.0.2.1\share`)

| Messung | Ergebnis |
|---|---|
| `VideoPlayer::open`, Rückkehr / Antwort des Dekoders | 0.12 ms / 21.0 s |
| Controller, Video auf der Freigabe: langsamste `Status`-Antwort (3 s, alle 50 ms) | 1.7 ms |
| Controller, Neuladen mit Bild und Paketverzeichnis auf der Freigabe (30 s) | 6.3 ms |
| Beenden des Controllers dabei | 1.7 ms |
| `Service::new` mit Paketverzeichnis auf der Freigabe (Start) | 21.0 s |
| Controller beenden, Scanner und Lader blockiert (1.5 s, simuliert) | 0.55 ms; Helfer nach 2.8 s beendet |
| Leerlauf mit Scanner, Versionshelfer und Lader, 10 s | 0 ns CPU |

### M2: GPU-Zeit von `aurora` und `nebula` vor (`580798a^`) und nach der Sternregel (ms, bestes von 5, drei Läufe)

| Fall | aurora vorher → nachher | nebula vorher → nachher |
|---|---|---|
| 1080p, eigene Leinwand | 0.345–0.365 → 0.321–0.354 | 0.456–0.480 → 0.451–0.478 |
| 1080p, `"desktop"` | 0.323–0.352 → 0.324–0.358 | 0.471–0.473 → 0.472–0.525 |
| 4K bei 1080 Zeilen, `"desktop"` (2 px) | 0.343–0.355 → 0.338–0.351 | 0.467–0.501 → 0.463–0.477 |
| 4K bei 540 Zeilen (4 px) | 0.064–0.084 → 0.098–0.114 | 0.102–0.116 → 0.115–0.138 |
| 4K bei 270 Zeilen (8 px) | 0.016 → 0.027 | 0.021–0.022 → 0.032–0.035 |
| **WARP**, 4K bei 540 Zeilen (4 px) | 11.09 → 15.65 | 7.96 → 9.85 |
| WARP, 1080p eigene Leinwand / `"desktop"` | 33.1 / 30.8 → 31.0 / 31.6 | 33.0 / 29.4 → 34.0 / 29.9 |

NVIDIA GeForce RTX 2070 SUPER bzw. Microsoft Basic Render Driver. Bei normalen Skalen wechseln die
Vorzeichen (Rauschen).

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` auf `9ae6702`.
- **Formatierung und Clippy:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug), grün: `tessera-fx` 228 (13 ignoriert) plus alle Integrationstests;
  `tessera-config` 258 plus Integrationstests; `tessera-settings` 201 mit den drei üblichen
  `--skip`.
- **Release:** `review_p11a2` (2 Tests), `opening_a_video_on_an_unreachable_share_returns_at_once`
  (ignoriert, ausgeführt): grün.
- **Eigene Tests:**
  - `review-tests/phase-11-attempt-3.rs`: `ok_reloads_coalesce_and_the_newest_wins`,
    `ok_shutdown_does_not_wait_for_blocked_helpers_and_they_end`,
    `ok_the_controller_answers_while_user_paths_are_unreachable`,
    `info_the_start_scans_on_the_caller`, `info_idle_controller_with_helpers_costs_nothing`: grün;
    `bug_p11v3_n1_a_package_installed_just_before_is_not_found`: **rot** (Befund).
  - `review-tests/phase-11-attempt-3-gpu.rs`: `ok_p11a3_stars_unchanged_up_to_three_canvas_pixels`,
    `info_p11a3_star_rule_cost`, `info_p11a3_star_rule_cost_on_warp`: grün.

  Danach aus der Crate entfernt.
- **Nicht ausgeführt:** Prüfung mit `--target x86_64-pc-windows-gnu` (Ziel nicht installiert).
- **Code-Lektüre:** vollständige Diffs von `580798a` (fx-Teile, Shader, Doku) und `09c5977`; im
  Kontext `Controller::run/step`, `Service::new/handle/request/apply_config/emit`, `win/mod.rs`
  (Start und Beenden), `render.rs` (`update_media`, `render_surface`), Dateizugriffe aller
  Module von `crates/fx/src`.

## Nur an echter Hardware prüfbar

Ich habe kein Tessera-Programm gestartet und nicht mit dem laufenden Tessera gesprochen. Offen:

- **Echtes NAS:** ausgeschaltet beim Start (N2), während des Spielens (gehaltenes Bild,
  Neuversuch), wieder erreichbar (sofortiger Neuversuch über die neue Version); gemappte
  Laufwerke, SMB-Zeitlimits.
- **Neues Paket bei laufendem Dienst** über den Explorer kopiert, dann sofort `tesserac fx wallpaper
  set` (N1).
- **4K-Monitor ohne GPU-Treiber** (Basic Display Adapter): CPU-Last von `aurora` (N3).
- Weiter aus Versuch 1 und 2: Gerätverlust und Treiber-Update mit laufendem Video, Beenden während
  ein Dekoder öffnet, Sterne auf gemischten Monitoren mit echtem DPI, HEVC/VP9/AV1, HDR.

## Priorisierte Korrekturliste

1. **P11v3-N1:** Antworten auf Listen und `set` nach dem laufenden Scan.
2. **P11v3-N2:** Erster Scan auf dem Scanner oder Doku einschränken.
3. **P11v3-N3:** Sternregel in O(1) oder nur über die überdeckten Zellen.
4. Kleinigkeit: `CHANGELOG.md:71` umbrechen.

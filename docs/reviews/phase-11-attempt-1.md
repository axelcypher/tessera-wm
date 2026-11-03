# Review Phase 11 – Wallpaper-Canvas über alle Monitore, Bild- und Video-Hintergründe (Versuch 1)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde das neue Feature der Phase 11 auf `dev`, Stand `13cd48d` (Merge von Phase 11). Die
Commits:

- `c560be6`: Offscreen-Benchmark der eingebauten Wallpaper;
- `273c23b`: Teil A, eine nahtlose Leinwand über alle Monitore (`span = "desktop"`);
- `65f17a4`: Teil B, Bild- und Video-Hintergründe für Szenen;
- `3d132f3`: Vereinheitlichung mit `tessera_config::desktop_space`;
- `c9c06fd`: Messwerte in der Doku.

Der Diff gegenüber dem vorherigen `dev` (`adf924c..13cd48d`) umfasst 43 Dateien und rund 5 000
Zeilen. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-11-attempt-1.rs` (tessera-fx, crate-intern, offscreen) und
`review-tests/phase-11-attempt-1-config.rs` (tessera-config, öffentliche API). Zum Ausführen habe
ich sie vorübergehend eingehängt und danach wieder entfernt; `git status` zeigt nur
`review-tests/` und diesen Bericht.

**Wünsche des Auftraggebers und Ergebnis:**

| Wunsch | Ergebnis |
|---|---|
| Effekte fangen an Monitorübergängen nicht neu an | Erfüllt. Jeder Monitor rendert seinen Ausschnitt einer Leinwand in physischen Desktop-Pixeln, mit gemeinsamer Zeit pro Programm und gemeinsamem Frame-Raster. Mathematisch exakt (20 000 Zufallsanordnungen, Fehler 2·10⁻¹³ px), auf WARP für alle sieben Built-ins bis auf ≤ 2 Stufen Dithering identisch mit dem Gesamtbild. Rest: Sterne bei unterschiedlicher interner Auflösung (N1). |
| Ohne Performance-Einbuße | Erfüllt und nachgemessen. GPU-Zeit alt (`adf924c`) gegen neu gegen `"desktop"` auf der RTX 2070 SUPER bei 1080p im Rauschen gleich. Ohne `"desktop"` gibt es keinen Mehraufwand im Render-Pfad. |
| Bild als Hintergrund | Erfüllt: WIC, fünf Füllmodi, stehendes Bild ohne Dauer-Rendering, 0,024 ms pro gezeichnetem Frame. |
| Video als Hintergrund | Erfüllt: Media Foundation mit GPU-Dekodierung und Software-Rückfall, ein Dekoder pro Datei, Endlosschleife, stumm, Pause, Rückfall bei Fehlern, `media-error`. 1080p30 belegt hier 1–5 % eines Kerns; pausiert 0 %. |

**Was gut gelungen ist:**

- **Eine Koordinatendefinition.** `tessera_config::desktop_space` beschreibt den Raum vollständig:
  - Ursprung, negative Koordinaten, gedrehte Monitore, gemischte Skalierung, Lücken;
  - warum physische Pixel;
  - RGB-Layout und Wallpaper-Leinwand nutzen dieselben Typen.

  `DesktopCanvas::view` und `CanvasView::point` sind klein, in `f64` gerechnet und korrekt.
- **Rückwärtskompatible Shader-Schnittstelle.**
  - `canvas_rect` und `canvas_size` hängen hinter `params` (Offsets 416/432, Puffer 448 Byte, per
    Test gegen die HLSL-Packregeln geprüft).
  - Ohne Leinwand ist die Fläche ihre eigene Leinwand (`canvas_uv(uv) == uv`).
  - Die angepassten Built-ins weichen bei realistischen Größen (≥ 540 Zeilen) um höchstens
    1 Stufe von den alten Shadern ab (mein Test mit den Quellen aus `adf924c`).
  - `CACHE_FORMAT_VERSION` ist erhöht, alte Bytecodes werden also neu übersetzt.
- **Gemeinsame Zeit und Raster.**
  - `SharedClock`: der erste Verbraucher eines Moments rückt vor, alle anderen lesen denselben
    Wert. Ein fortgesetzter Monitor übernimmt die Zeit der anderen.
  - `Pacer::set_anchor`: alle Flächen der Leinwand sind zu denselben Zeitpunkten fällig.
  - Beides mit Unit-Tests, sauber an Render-Thread und RGB-Proxy angebunden.
- **Kein Mehraufwand ohne `"desktop"`.** Anker `None`, keine geteilte Uhr; ein stehendes Bild
  plant keinen Frame mehr (`Showing::Still`, `next_due = None`).
- **Video sauber gekapselt** (`win/video.rs`):
  - ein Dekoder-Thread mit begrenzter Queue (3 Frames), wartet pausiert auf einer Condvar;
  - Frames bleiben auf der GPU (Kopie per `CopySubresourceRegion`, auf die Apertur zugeschnitten,
    nicht-quadratische Pixel korrigiert);
  - Multithread-Schutz des Geräts nur, wenn ein Video läuft;
  - Fehlertexte für fehlende Codecs, defekte Dateien und Windows N;
  - beim Gerätverlust werden die Player vor dem Gerät verworfen (`render.rs:1663`).
- **Gemessen ohne Lecks:**
  - 300 Schleifen eines kurzen Videos: +0,7 MB bzw. −8 MB private Bytes, +5 bzw. 0 Handles
    (GPU bzw. WARP);
  - 30 Player öffnen und verwerfen: +2 MB, +5 Handles;
  - kein Ruckeln an der Schleifengrenze (größter Frameabstand 0,1 s bei 10 fps).
- **Editor.** Art des Hintergrunds, Datei mit „Browse…“ (Windows-Dateidialog auf eigenem Thread),
  Fit, Farbe und Fallback. Beim Wechsel der Art bleibt erhalten, was passt (ein Paket wird zum
  Fallback und zurück). Bildvorschau mit derselben Geometrie wie der Renderer
  (`tessera_config::media`). Span-Auswahl global und pro Monitor.
- **Prüfungen grün:** fmt, Clippy mit der CI-Toolchain 1.97.0 (`--workspace --all-targets
  -D warnings`), alle Tests von config, fx und settings sowie die vier ignorierten
  Offscreen-Tests und Benchmarks.

**Was gefunden wurde:** keine hohen und keine mittleren Befunde, sieben niedrige (N1–N7).

## Kriterien und Gewichte

Die Kriterien folgen den Phasen 5 und 9 (Korrektheit, Features, Tests, Performance, Code,
Doku). Die Gewichte sind an die Vorgaben des Auftraggebers angepasst:

- **Korrektheit** ist geteilt: die Leinwand (der Kern des Wunsches „nahtlos“) und die
  Robustheit des neuen nativen Medien-Codes (Threads, COM, Media Foundation, GPU-Ressourcen).
  Zusammen 35 % wie in Phase 5/9.
- **Kompatibilität** ist ein eigenes Kriterium (10 %): Der Auftrag verlangt ausdrücklich, dass
  bestehende Konfigurationen und eigene Shader-Pakete weiterlaufen.
- **Performance** zählt 15 % statt 10 %: „ohne Performance-Einbuße“ war eine ausdrückliche
  Vorgabe.
- **Feature-Vollständigkeit** sinkt dafür von 20 auf 15 %.
- **Codequalität** sinkt auf 5 % und schließt die Sicherheit (Dateipfade) ein: fmt und Clippy
  erzwingen viel davon.
- **Testqualität** und **Doku** bleiben bei je 10 %.

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Leinwand (Nahtlosigkeit) | 20 % | 8.9 | **Gut:** <ul><li>Die Mathematik der Ausschnitte ist exakt: 20 000 Zufallsanordnungen mit 2–5 Monitoren (hoch und quer, negative Ursprünge, Versatz, Lücken), 49 771 gemeinsame Kanten, Fehler 2·10⁻¹³ px; die Texturkoordinaten aller fünf Fits stimmen an den Kanten auf < 0,17 Leinwandpixel überein (`f32`).</li><li>Auf WARP sind die Ausschnitte von vier Monitoren in L-Form mit Lücke, Hochkant-Monitor und Monitoren links von bzw. über dem primären für alle sieben Built-ins bis auf ≤ 2 Stufen der passende Ausschnitt des Gesamtbilds.</li><li>Gemeinsame Zeit und gemeinsames Raster, auch für den RGB-Proxy; Parallax-Ebenen liegen auf der Leinwand und folgen dem Cursor über alle Monitore.</li><li>Hotplug und Umordnen erzeugen eine neue Leinwand (Service-Test).</li></ul> **Abzug:** <ul><li>N1: Sterne von `aurora` und `nebula` liegen in Zellen aus Render-Pixeln. Bei Nachbarn mit unterschiedlicher interner Auflösung (Standard `max_render_height = 1080` mit 1440p, 4K oder Hochkant-Monitor neben 1080p) setzen sie sich nicht fort, und die Dichte springt an der Kante.</li></ul> |
| Robustheit Bild/Video | 15 % | 8.4 | **Gut:** <ul><li>Fehlerpfade mit klaren Meldungen (fehlende Datei, Codec, defekte Datei, Windows N); `is_file` vor dem Öffnen, also keine URLs.</li><li>Begrenzte Queue; pausiert 0 % CPU (gemessen).</li><li>Keine Lecks in 300 Schleifen und 30 Öffnen/Verwerfen-Zyklen (gemessen).</li><li>Apertur und Padding korrekt (130 × 74, in Software als 144 × 80 dekodiert: die Ränder sind Bildfarbe).</li><li>Player werden vor dem Gerät freigegeben; ein ersetztes Bild bleibt sichtbar, bis das neue geladen ist.</li></ul> **Abzüge:** <ul><li>N2: Das Verwerfen eines Players während des Öffnens blockiert den Render-Thread (gemessen 216 ms, bis 2 s).</li><li>N3: Ein Video, das mitten im Spielen bricht, tickt weiter mit seiner Rate und wird nie neu versucht.</li><li>N4: Der GPU-Pfad setzt für jedes Sample einen DXGI-Puffer voraus (vermutet).</li><li>N5: Beim Laden eines Bildes blitzt der Fallback auf.</li><li>Gerätverlust und TDR mit laufendem Video sind nur durch Lesen geprüft.</li></ul> |
| Kompatibilität | 10 % | 8.7 | **Gut:** <ul><li>Alte Dateien lesen und schreiben sich wie zuvor: `span = true/false` bleibt bool, ein String-Hintergrund bleibt String, Rundreisen über TOML und JSON.</li><li>Built-ins ohne Leinwand ≤ 1 Stufe Abweichung bei ≥ 540 Zeilen. Nur bei winzigen Flächen (unter 200 Zeilen, z. B. dem RGB-Proxy) weicht `starfield` an Zellgrenzen in 0,4 % der Kanäle ab.</li><li>Offsets der alten Uniforms unverändert.</li><li>`span = true` ist unverändert: ein Fenster, keine Leinwand.</li></ul> **Abzug:** <ul><li>N6: Eigene Shader, die eine Hilfsfunktion `canvas_uv(float2)` oder eine globale Variable `canvas_size`/`canvas_rect` definieren, übersetzen nicht mehr (X3003, gemessen).</li><li>`wallpaper-changed` liefert `span` jetzt auch als String.</li><li>Beides steht nicht als Bruch im CHANGELOG.</li></ul> |
| Performance / geringe Last | 15 % | 9.1 | **Nachgemessen** (Release, RTX 2070 SUPER, 1080p, offscreen; das Live-Wallpaper lief nebenher): <ul><li>alte gegen neue Shader im Rauschen gleich, `"desktop"` ebenso;</li><li>Bild 0,024 ms pro gezeichnetem Frame, danach nichts;</li><li>Video 1080p30 auf der GPU: Kopie 0,07–0,09 ms + Zeichnen 0,04–0,05 ms pro Frame; der Benchmark meldet 1,3 ms (enthält vermutlich Arbeit von Media Foundation auf dem gemeinsamen Kontext); CPU 1–5 % eines Kerns;</li><li>pausiert 0 %;</li><li>Dekodierung einmal pro Datei (ein Player pro Pfad und Änderungszeit).</li></ul> **Abzüge:** <ul><li>Software-Dekodierung (WARP) kostet 77–140 % eines Kerns (dokumentiert).</li><li>N2: Stocken des Render-Threads beim Verwerfen eines Players.</li><li>N3: ein gebrochenes Video weckt den Render-Thread weiter mit seiner Rate.</li></ul> |
| Feature-Vollständigkeit | 15 % | 8.9 | <ul><li>Leinwand mit Override pro Monitor (auch nur einzelne Monitore in einer Leinwand).</li><li>Fünf Füllmodi über Monitor oder Leinwand.</li><li>Video mit Schleife, stumm, Pause, Fallback (Paket oder Farbe), Status (`background`, `canvas`) und Benachrichtigung.</li><li>Editor mit Dateidialog und Bildvorschau.</li></ul> **Grenzen** (dokumentiert, vertretbar): <ul><li>Widgets bleiben pro Monitor.</li><li>RGB sampelt bei `"desktop"` nur `sample_monitor`.</li><li>GIF zeigt nur das erste Frame.</li><li>Die Vorschau zeigt Videos nur als Platzhalter.</li></ul> **Abzug:** N7: Die Vorschau ignoriert Monitor-Overrides der Leinwand. |
| Testqualität & Abdeckung | 10 % | 8.5 | **Vorhanden:** <ul><li>Koordinaten (negative Ursprünge, DPI, Rotation, Lücken, Kanten), Fit-Geometrie (auch über die Leinwand und gedreht), Uhr und Raster, Service-Pläne (Hotplug, Overrides, Status, Benachrichtigungen, Audio, RGB);</li><li>WIC-Dekodierung erzeugter PNG/JPEG/BMP/GIF, alle Fits auf WARP, Nahtlosigkeit aller Built-ins auf WARP;</li><li>fehlende und defekte Videos;</li><li>ignoriert: ein erzeugtes Video auf GPU und WARP (Rate, Schleife, Pause), Benchmarks.</li></ul> **Lücken:** <ul><li>Die Verdrahtung im Render-Thread (Anker und geteilte Uhr in `render_surface`, Zustandsmaschine der Medien, Meldungen aus `update_media`) ist nur durch Lesen prüfbar.</li><li>Kein Test für gemischte interne Auflösung (N1), Verwerfen beim Öffnen (N2), Bruch im Spiel (N3), Gerätverlust.</li><li>Kein Vergleich mit den alten Built-ins (ich habe ihn ergänzt).</li></ul> |
| Codequalität & Sicherheit | 5 % | 8.8 | <ul><li>Klare Schichten: Geometrie in `tessera-config` (geteilt mit dem Editor), Planung im Service, D3D/MF gekapselt.</li><li>`SAFETY`-Kommentare überall, Clippy sauber.</li><li>Pfade: nur existierende Dateien, keine URL-Schemata; Bilder auf 128 MiB und 8192 px begrenzt; Dekodierung mit den Systemcodecs im Benutzerkontext (wie Explorer-Vorschauen).</li></ul> **Kleinigkeiten:** <ul><li>`layers::view_transform` und `media::texture_transform` sind dieselbe Rechnung in `f32` und `f64`.</li><li>`SharedClock::continue_from` (`schedule.rs:231`) wird nicht benutzt.</li></ul> |
| Dokumentation | 10 % | 8.6 | **Gut:** <ul><li>`wallpapers.md` erklärt Leinwand, Koordinaten, Shader-Hilfen mit Beispiel, Kosten, Bild/Video mit allen Schlüsseln, Status und Problemen.</li><li>`configuration.md`, `settings.md`, Schema, CHANGELOG und `rgb.md` sind nachgezogen; die Messwerte stimmen (nachgemessen).</li></ul> **Ungenau:** <ul><li>„continue seamlessly“ und „look the same on every monitor“ (`wallpapers.md:596`, `:648`) gelten für Sterne nicht bei gemischter interner Auflösung (N1).</li><li>Die 1,4 ms GPU-Zeit pro Videoframe sind als „copying and drawing“ beschrieben (`:406`); Kopie und Zeichnen kosten zusammen etwa 0,13 ms.</li><li>Der Kompatibilitätsbruch für eigene Shader fehlt (N6).</li></ul> |

**Rechnung:**
0.20 × 8.9 + 0.15 × 8.4 + 0.10 × 8.7 + 0.15 × 9.1 + 0.15 × 8.9 + 0.10 × 8.5 + 0.05 × 8.8 + 0.10 × 8.6
= 1.780 + 1.260 + 0.870 + 1.365 + 1.335 + 0.850 + 0.440 + 0.860 = **8.760 ≈ 8.8**

## Status früherer Befunde

Entfällt: Dies ist der erste Versuch der Phase 11.

## Neue Befunde

### P11-N1 (Niedrig, BESTÄTIGT): Sterne setzen sich bei gemischter interner Auflösung nicht fort

- **Ursache:** `aurora/shader.hlsl:64/70` und `nebula/shader.hlsl:68` legen die Sterne in Zellen
  von 3 *Render*-Pixeln (`3.0 * canvas_rect.w / resolution.y` Leinwandpixel).
  - Mit `max_render_height = 1080` (Standard) ist ein Render-Pixel auf einem 1440p-Monitor
    1,33 Leinwandpixel, auf 4K 2 und auf einem Hochkant-Monitor mit 1920 Zeilen 1,78.
  - Die Zellen der Nachbarn haben also verschiedene Raster (4 gegen 3 Leinwandpixel: nur 30 von
    120 Zellursprüngen stimmen überein, `info_star_cells_at_mixed_render_scales`).
- **Folge:**
  - Die Sterne setzen sich an der Kante nicht fort.
  - Die Sterndichte pro Fläche springt (Hochkant 1920 neben 1080p: 3,2-mal weniger Sterne).
  - Alles andere (Vorhänge, Wellen, Nebel, Bergkamm) läuft nahtlos weiter.
- **Doku:** `wallpapers.md:596` und `:648` versprechen Nahtlosigkeit und gleiches Aussehen.
- **Korrektur:** Zellen in Leinwandpixeln bemessen (fest, z. B. 3 Leinwandpixel, bzw. relativ zu
  `canvas_size.y`) und nur die Mindestgröße eines Sterns an `texel` koppeln, wie `starfield` es
  schon tut.

### P11-N2 (Niedrig, gemessen): Verwerfen eines Players blockiert den Render-Thread

- **Ursache:** `VideoPlayer::drop` (`video.rs:348-371`) wartet bis `STOP_TIMEOUT` (2 s) auf den
  Dekoder-Thread. Das Stopp-Flag prüft der Thread aber erst in der Dekodierschleife
  (`video.rs:659-666`), nicht während `open` (`MFCreateSourceReaderFromURL`, Aushandlung des
  Hardware-Dekoders).
- **Gemessen** (`ok_players_are_released`): Verwerfen während des Öffnens blockiert auf der RTX
  2070 SUPER bis zu 216 ms, auf WARP 59 ms.
- **Wann:** Der Render-Thread verwirft Player in `update_media` (`render.rs:1838`):
  - beim Wechsel des Wallpapers oder der Szene;
  - wenn sich die Änderungszeit der Datei ändert (z. B. während sie noch kopiert wird);
  - beim Gerätverlust (`render.rs:1663`).

  Alle Monitore stehen so lange still. Bei einer Datei auf einem langsamen Netzlaufwerk sind es
  bis zu 2 s.
- **Korrektur:** Den Thread nicht joinen, sondern abkoppeln (er räumt selbst auf) oder das Joinen
  einem Aufräum-Thread übergeben, wie `fx-rgb-off` es für RGB tut.

### P11-N3 (Niedrig, Code): Ein gebrochenes Video tickt weiter und wird nicht neu versucht

- **Ursache:** Bricht ein Video nach dem ersten Frame (`fail` im Dekoder-Thread, `video.rs:627-631`,
  oder ein Kopierfehler), bleibt `VideoStatus::Ready` mit dem letzten Frame. Die Fläche gilt
  weiter als animiert (`render.rs:521-523`, `Showing::Program`).
- **Folge:**
  - Der Render-Thread wacht dauerhaft mit der Rate des Videos auf und tut nichts (`render.rs:2057-2061`).
  - Ein Neuversuch kommt nur durch einen neuen Plan mit anderer Datei oder Änderungszeit. Ein
    vorübergehender Fehler (Dekoder-Reset nach einem fremden TDR, getrenntes Netzlaufwerk)
    bleibt also bis zum Neustart oder Konfigurationswechsel.
- **Korrektur:** Nach einem Fehler `Showing::Still` melden und den Player mit Backoff neu öffnen
  (wie `Retry` bei Swap-Chains).

### P11-N4 (Niedrig, VERMUTET): GPU-Pfad ohne Rückfall pro Sample

- **Ursache:** `frame_data` (`video.rs:566-577`) verlangt bei `info.hardware` von jedem Sample einen
  `IMFDXGIBuffer`.
- **Risiko:** Liefert Media Foundation trotz Device-Manager Systemspeicher (ein Codec ohne
  D3D-Unterstützung; je nach Treiber), scheitert das ganze Video mit „no such interface“, statt
  in Software weiterzulaufen.
- **Stand:** Mit H.264 auf NVIDIA nicht aufgetreten; HEVC/VP9/AV1 und andere GPUs sind ungeprüft.
- **Korrektur:** Bei fehlgeschlagenem Cast auf den CPU-Pfad dieses Samples ausweichen.

### P11-N5 (Niedrig, Code): Der Fallback blitzt beim Laden eines Bildes auf

- **Ursache:** Solange ein Bild zum ersten Mal dekodiert wird, ist `surface.media` leer
  (`render.rs:1936`). `use_program` ist dann wahr (`render.rs:1949`), und die Fläche zeigt das
  Fallback-Paket.
- **Folge:** Beim Start und beim Szenenwechsel erscheint für die Dauer der WIC-Dekodierung (bei
  großen JPEGs Zehntelsekunden) der Fallback. Ohne Fallback bleibt das vorige Wallpaper stehen.
- **Doku:** Laut Doku zeigt `fallback` nur, „while the picture cannot be shown“.
- **Korrektur:** Während `Pending` beim ersten Laden `Show::Keep` bzw. die Farbe zeigen und den
  Fallback erst bei `Failed` starten.

### P11-N6 (Niedrig, gemessen): Eigene Shader mit den neuen Namen brechen

- **Gemessen** (`info_own_shaders_that_use_the_new_names_break`): Die neuen Namen der Präambel
  sind wie `audio_band` global.
  - Ein Paket mit einer eigenen Hilfsfunktion `float2 canvas_uv(float2)` übersetzt nicht mehr
    (`X3003: redefinition of 'canvas_uv'`).
  - Ebenso eine globale Konstante `canvas_size`.
  - Vor der Phase übersetzten beide; lokale Variablen gleichen Namens sind unkritisch.
  - Parameter-IDs mit diesen Namen lehnt das Manifest jetzt ab (`manifest.rs:52-55`).
- **Benachrichtigung:** `wallpaper-changed` liefert `span` jetzt als `false`, `true` oder
  `"desktop"` (`service.rs:1107`). Ein Abonnent, der ein bool erwartet, bricht.
- **Bewertung:** Die Namen sind spezifisch, das Risiko ist klein. Es ist aber ein Bruch für
  eigene Pakete, und der CHANGELOG nennt ihn nicht.
- **Korrektur:** Unter „Changed“ im CHANGELOG und in `wallpapers.md` vermerken. Optional die
  Hilfen mit einem Präfix versehen, das Nutzer nicht verwenden (etwa `tessera_canvas_uv`), und
  die kurzen Namen als `#define` anbieten.

### P11-N7 (Niedrig, Code/Doku): Kleine Reste in Editor und Doku

- **Editor:** `preview_area` (`settings/src/ui/scene.rs:786`) nimmt bei `[wallpaper] span =
  "desktop"` alle Monitore. Monitore mit `span = "monitor"` und Leinwände, die nur über Einträge
  pro Monitor entstehen, ignoriert sie. Die Vorschau zeigt dann ein anderes Seitenverhältnis als
  der Desktop.
- **Doku Videokosten:** „about 1.4 ms per frame on the render device (copying and drawing;
  decoding runs on the video engine)“ (`wallpapers.md:406`). Gemessen kosten Kopie und Zeichnen
  zusammen 0,13 ms (`info_video_gpu_time_split`). Die 1,3 ms des Benchmarks messen zwischen den
  Zeitstempeln vermutlich auch die Farbumwandlung, die Media Foundation auf dem gemeinsamen
  Kontext ausführt. Als Gesamtkosten plausibel, die Zuordnung stimmt aber nicht.
- **Code:** Doppelte Transformationsrechnung (`layers.rs:192` und `media.rs:60`). Unbenutztes
  `SharedClock::continue_from` (`schedule.rs:231`). Bei fehlendem `MEDIA_PS` meldet der Status
  `failed` ohne Fehlertext (`render.rs` `media_telemetry`).

## Priorisierte Korrekturliste

1. **P11-N2:** Player nicht auf dem Render-Thread joinen (abkoppeln oder Aufräum-Thread).
2. **P11-N3:** Ein gebrochenes Video als still behandeln und mit Backoff neu öffnen.
3. **P11-N1:** Sternzellen in Leinwandpixeln; Doku-Aussagen anpassen.
4. **P11-N6:** Bruch für eigene Shader und den Typ von `span` in der Benachrichtigung im
   CHANGELOG nennen.
5. **P11-N5:** Fallback erst bei `Failed` zeigen.
6. **P11-N4:** Rückfall pro Sample auf den CPU-Pfad.
7. **P11-N7:** Vorschaufläche aus `monitor_span`; Doku der Videokosten; Kleinigkeiten.

## Messwerte

Release-Build, offscreen, NVIDIA GeForce RTX 2070 SUPER bzw. WARP auf dem Rechner des
Auftraggebers. Das installierte Tessera rendert dabei weiter sein Wallpaper; die Werte sind also
eher obere Schranken.

**GPU-Zeit der Built-ins** (1920 × 1080, ms pro Frame, bestes von drei Läufen):

| Wallpaper | alt (`adf924c`) | neu | neu mit `"desktop"` |
|---|---|---|---|
| aurora | 0.289 | 0.288 | 0.241 |
| plasma | 0.035 | 0.037 | 0.037 |
| waves | 0.130 | 0.134 | 0.133 |
| starfield | 0.150 | 0.152 | 0.152 |
| gradient | 0.036 | 0.038 | 0.038 |
| spectrum | 0.049 | 0.053 | 0.053 |
| nebula | 0.328 | 0.328 | 0.333 |

Die Unterschiede liegen im Rauschen; ein zweiter Lauf zeigte `aurora` mit 0.277/0.248/0.249.

**Benchmarks der Umsetzung** (`bench_*`, nachgefahren):

- Built-ins: Werte wie in der Doku (aurora 0.293, nebula 0.375 ms, `"desktop"` gleich).
- WARP bei 960 × 540: 0.5–5.1 ms, mit und ohne `"desktop"` gleich.
- Bild (4K, cover): 0.024 ms (WARP 2.8 ms).
- Video 1080p30 H.264 auf der GPU: 1.31 ms, 4.7 % eines Kerns. In Software auf WARP: 140 %.

**Eigene Videomessungen:**

| Messung | GPU (Hardware-Dekoder) | WARP (Software) |
|---|---|---|
| CPU beim Spielen, 1080p30 | 1.0–3.1 % eines Kerns | 77–79 % |
| CPU pausiert | 0.00 % | 0.5 % (nur der Testtakt) |
| Kopie bzw. Zeichnen pro Frame | 0.07–0.09 bzw. 0.04–0.05 ms | – |
| 300 Schleifen | +0.04 bis +0.71 MB, +2 bis +5 Handles | −8.2 bis +0.06 MB, 0 Handles |
| 30 Player öffnen/verwerfen | +2 bis +4 MB, +5 Handles, Verwerfen bis 216 ms | +0.2 bis +12 MB, 0 Handles, bis 59 ms |

## Testlauf

- **Arbeitskopie:** `git merge --ff-only dev` auf `13cd48d`.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber, auch mit
    eingehängten Review-Tests.
- **Tests:**
  - `cargo test -p tessera-config -p tessera-fx`: alles grün. config 248 + 97 Integrationstests;
    fx 205 + 49 Integrationstests, 4 ignoriert.
  - `cargo test -p tessera-fx --release --lib -- --ignored`: 4 von 4 grün. Das sind
    `videos_play_loop_and_pause` (GPU und WARP) und die drei Benchmarks; sie sind rein offscreen
    (Render-Texturen, kein Fenster) und vorher geprüft.
  - `cargo test -p tessera-settings -- --skip not_running_is_detected_quickly --skip
    jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`:
    175 + 55 grün.
- **Eigene Tests:**
  - `review-tests/phase-11-attempt-1-config.rs` (als `crates/config/tests/review_p11.rs`): 5 von
    5 grün. Zufallsanordnungen für Leinwand und Fits, Fit-Eigenschaften (50 000 Fälle), Kacheln
    auf 15 360 px, alte Dateien, leere Datei im Editor als Fehler (Speichern ist dann gesperrt,
    das ist vertretbar).
  - `review-tests/phase-11-attempt-1.rs` (eingehängt in `crates/fx/src/win/mod.rs`, Release,
    `--include-ignored`): 11 von 11 grün.
    - `ok_*`: Built-ins wie vorher, Nähte in unregelmäßigen Anordnungen, Zuschnitt, Schleifen
      ohne Lecks, Freigabe der Player, Pause ohne CPU, Schleife ohne Lücke.
    - `info_*`: N1, N6, Kostenvergleich alt/neu, Aufteilung der Video-GPU-Zeit.
- **Code-Lektüre:**
  - `desktop_space.rs`, `media.rs`, `fx.rs` (Konfiguration), `validate.rs`;
  - `plan.rs`, `schedule.rs`, `layers.rs`, `shader.rs`, `service.rs` samt Tests;
  - `win/render.rs` (Medien-Zustand, Anker, geteilte Uhr, RGB-Proxy, `update_media`,
    Freigabe), `win/video.rs` vollständig, `win/gpu.rs`, `win/compile.rs`;
  - die sieben Built-in-Shader;
  - der Editor (`ui/fx.rs`, `ui/scene.rs`, `platform/windows.rs`);
  - die Doku (`wallpapers.md`, `configuration.md`, `settings.md`, `rgb.md`, CHANGELOG, README).
- **Aufgeräumt:**
  - Einhängung in `mod.rs` und die kopierte Testdatei sind entfernt.
  - Temporäre Verzeichnisse haben die Tests selbst gelöscht.
  - `cargo clean` im Worktree.
  - `git status` zeigt nur `review-tests/` und diesen Bericht.

## Nur an echter Hardware prüfbar

Gemäß den Vorgaben habe ich kein selbst gebautes Tessera-Programm gestartet, keine Fenster
geöffnet und nicht mit dem laufenden Tessera gesprochen. Offen bleibt deshalb:

- **Nahtlosigkeit auf echten Monitoren:** gemischte DPI, Hochkant-Monitor, unterschiedliche
  Bildwiederholraten und Präsentationszeitpunkte. Bei `frame_slot`-Verzögerungen einer
  Swap-Chain kann eine Kante einen Frame lang zwei Zeitpunkte zeigen.
- **Parallax über mehrere Monitore** mit echtem Cursor.
- **Gerätverlust/TDR und Treiber-Update mit laufendem Video:** Player-Freigabe, Neustart auf dem
  neuen Gerät, keine Meldungsflut.
- **Ruhezustand und Fortsetzen** mit dem Hardware-Dekoder; stundenlanges Abspielen (Speicher
  über Tage).
- **HEVC, VP9, AV1** mit den Store-Erweiterungen; Hybrid-GPUs (Dekoder auf einem anderen
  Adapter); HDR-Monitore (RGB32-Ausgabe, Farbraum).
- **Der Dateidialog** (`Browse…`) und das Verhalten des Editors in der laufenden
  Einstellungsanwendung (nur per Code und Unit-Tests geprüft).
- **Abonnenten der Benachrichtigung `wallpaper-changed`** außerhalb des Repositorys (N6).

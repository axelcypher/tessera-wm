# Review Phase 11 – Wallpaper-Canvas über alle Monitore, Bild- und Video-Hintergründe (Versuch 2, Nachtrag)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurden die Korrekturen der sieben niedrigen Befunde aus Versuch 1 auf `dev`, Stand
`ee82d69`:

- `fc6b4c4`: N1–N7, Code, Doku und übernommene Review-Tests;
- `8ae1c69`: Spanne der Video-GPU-Zeit in der Doku.

Dazu kamen ihre Wechselwirkungen mit dem Rest des Render-Threads. Kriterien und Gewichte sind die
aus Versuch 1. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-11-attempt-2.rs` (tessera-fx, crate-intern, offscreen). Zum Ausführen habe
ich sie vorübergehend in `crates/fx/src/win/mod.rs` eingehängt und danach wieder entfernt.

**Ergebnis:** Alle sieben Befunde sind behoben, die meisten gründlich und mit Regressionstest.
Neu ist ein mittlerer Befund. Er entsteht aus N3 zusammen mit einer Dateiprüfung, die schon in
Versuch 1 auf dem Render-Thread lag:

- **P11v2-M1 (Mittel):** Ein Video auf einem nicht erreichbaren Netzlaufwerk lässt den
  Render-Thread jetzt **periodisch** rund 21 s hängen. Betroffen sind alle Monitore, Widgets und
  das RGB-Bild.

Dazu kommen drei niedrige Befunde.

**Was gut gelungen ist:**

- **N2 sauber gelöst, ohne Lecks.** `VideoPlayer::drop` (`video.rs:380-423`) setzt `stop`, weckt
  den Dekoder und übergibt das Joinen einem kurzlebigen Hilfsthread. Der Hilfsthread endet
  spätestens nach 2 s, auch wenn der Dekoder hängt; dann ist der Dekoder abgekoppelt und endet
  nach seinem Lesevorgang. Der Dekoder prüft `stop` nach dem Start von Media Foundation und vor
  `open` (`video.rs:694-697`) sowie vor jedem Frame. Gemessen (`ok_rapid_drops_leave_no_threads`,
  60 Player direkt nach `open` verworfen):

  | | langsamstes Verwerfen | Threads | Handles |
  |---|---|---|---|
  | RTX 2070 SUPER | 4.0 ms (vorher bis 216 ms) | 59 → Spitze 99 → nach 0.5 s wieder 59 | +0 |
  | WARP | 0.8 ms | 30 → 30 | +0 |

  `players_are_released` ist grün (Verwerfen ≤ 1.2 ms).
- **N3 mit klarer Zustandsmaschine.**
  - `VideoStatus::Ready { live }` und `MediaShown::is_moving`: Ein gebrochenes Video ist
    `Showing::Still` und weckt nicht mehr mit seiner Rate.
  - `media_retry` (`render.rs:407-430`): 2 s, Verdopplung bis 5 min, Neubeginn nach Erfolg.
  - `next_due` weckt nur für Player, die wirklich `failed` sind (`render.rs:2648-2656`).
  - Beim Neuöffnen bleibt das gehaltene Bild stehen, `choose_media` zeigt bei `Pending` das
    aktuelle.
  - Unit-Tests: `a_video_that_breaks_holds_its_last_frame`, `broken_videos_are_retried_with_backoff`,
    `a_broken_video_stands_still`.
- **N4 minimal und richtig.** `frame_data` fällt bei fehlendem `IMFDXGIBuffer` auf den
  CPU-Pfad zurück. Beide Pfade liefern RGB32. `show` legt die Zieltextur bei Formatwechsel neu
  an. Der Test baut ein Sample im Systemspeicher.
- **N5 als reine Entscheidungsfunktion** (`choose_media`, `render.rs:383-399`), vollständig
  getestet. Der Fallback erscheint nur noch bei `Failed`.
- **N1 richtig gelöst.** Die Sternzellen haben 3 Leinwandpixel. Ohne Leinwand ist
  `canvas_rect.zw` die Render-Auflösung, die Built-ins sehen also aus wie vorher; das prüft
  `builtins_without_canvas_look_as_before` (≤ 1 Stufe bei realen Größen). Mit Leinwand stimmen
  ein auf ein Drittel reduzierter Monitor und das Gesamtbild auf 1 Stufe überein
  (`stars_continue_at_mixed_render_scales`). Mit dem alten Raster schlägt derselbe Test fehl.
- **N6 elegant.**
  - Die Eingaben heißen jetzt `tessera_canvas_*`; die kurzen Namen sind `#define`s.
  - Diese `#define`s entfallen, wenn der Shader oder ein Parameter den Namen selbst deklariert.
    Das erkennt ein kleiner Tokenizer, der Kommentare und Strings überspringt.
  - `RESERVED_PREFIX` schützt künftige Namen.
  - Der Cache ist versioniert (`CACHE_FORMAT_VERSION` 4).
  - Getestet: eigene Hilfsfunktion, globale Variable, lokale Variable, Makro, Parameter, kurze
    und lange Namen nebeneinander. Alle übersetzen auf D3DCompile.
  - Die Grenze (Deklaration nach Komma) ist dokumentiert. `#include` gibt es nicht
    (`compile.rs:200`), es fehlt also kein Fall.
- **N7 vollständig.**
  - `WallpaperConfig::desktop_canvas` wird von Service und Editor geteilt.
  - `preview_area_of` ist mit fünf Anordnungen getestet.
  - `media::texture_transform` ersetzt `layers::view_transform`.
  - `continue_from` ist entfernt.
  - Der Status nennt den Grund, wenn die GPU keine Medien zeichnen kann.
  - Die Doku zur Video-GPU-Zeit ist korrigiert.
  - `wallpaper-changed` und `media-error` sind in `ipc.md` beschrieben.
- **Keine Performance-Einbuße.**
  - Die Built-ins kosten mit altem, neuem Shader und `"desktop"` gleich viel, alle Unterschiede
    liegen im Rauschen (M2).
  - Die neuen Mutex-Zugriffe (`failed()` in `status`/`advance`) sind unbelastet und pro Frame
    und Video nur wenige.
  - Kopie und Zeichnen eines 1080p-Videoframes: 0.044 + 0.034 ms.
  - Pausiert 0.00 % CPU, Schleifen ohne Leck.
- **Prüfungen grün:**
  - fmt;
  - Clippy 1.97.0 für fx, config und settings (`--all-targets --locked -D warnings`, auch mit
    eingehängtem Review-Test);
  - alle Tests von config (inkl. `review_p11a1`), fx (219 + Integrationstests) und settings
    (195 + 66, mit den drei üblichen `--skip`);
  - `review_p11` in Release mit `--include-ignored`: 11 von 11.

## Kriterien und Gewichte

Wie in Versuch 1.

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Leinwand (Nahtlosigkeit) | 20 % | 9.1 | **Behoben:** N1. Sterne setzen sich bei gemischter interner Auflösung fort (WARP: 1 Stufe). Die übrige Nahtlosigkeit ist unverändert, `seams_in_irregular_arrangements` grün. **Rest** (P11v2-N3): Ist ein Render-Pixel größer als 3 Leinwandpixel, werden Sternzellen übersprungen, die Dichte sinkt. Das betrifft 4K auf WARP (540 Zeilen): 56 % der Zellen, oder `render_scale` 0.25: 14 %. Mit dem Standard `max_render_height = 1080` ist es bis 4K exakt. |
| Robustheit Bild/Video | 15 % | 8.4 | **Behoben:** N2 (gemessen, keine Thread- oder Handle-Lecks), N3, N4, N5. **Neu:** <ul><li>P11v2-M1: periodische 21-s-Hänger des Render-Threads bei einem Video auf einem nicht erreichbaren Netzlaufwerk (Folge von N3).</li><li>P11v2-N1: ein Video, das reproduzierbar mitten in der Datei bricht, wird ohne Backoff alle paar Sekunden neu geöffnet und jedes Mal gemeldet.</li><li>P11v2-N2: Während des ersten Ladens zeichnet die Fläche das vorige Programm mit den Parametern und der geteilten Uhr der neuen Szene.</li></ul> Gerätverlust mit laufendem Video ist weiter nur durch Lesen geprüft. |
| Kompatibilität | 10 % | 9.2 | **Behoben:** N6. Ältere eigene Shader mit `canvas_uv`, `canvas_size` usw. übersetzen wieder (6 Muster auf D3DCompile). Parameter-IDs mit diesen Namen sind wieder erlaubt. `span` als String steht im CHANGELOG unter „Changed“ und in `ipc.md`. **Rest:** Deklaration nach Komma (dokumentiert); neue Parameter-IDs mit `tessera_` sind gesperrt (dokumentiert). |
| Performance / geringe Last | 15 % | 9.0 | **Behoben:** <ul><li>N2: Verwerfen ≤ 4 ms statt bis 216 ms.</li><li>N3: Ein gebrochenes Video weckt nicht mehr.</li></ul> **Nachgemessen:** Built-ins alt, neu und `"desktop"` gleich (M2); Video-Kopie und Zeichnen 0.08 ms; pausiert 0 %. **Abzug:** P11v2-M1 (Stillstand aller Flächen statt eines Frames). |
| Feature-Vollständigkeit | 15 % | 9.0 | **Behoben:** N7. Die Vorschau folgt der Leinwand des Renderers, auch bei Einträgen pro Monitor. Neu sind Neuversuch mit Backoff und Status `failed`/`loading` für ein gehaltenes Bild. Die Grenzen aus Versuch 1 bleiben dokumentiert. |
| Testqualität & Abdeckung | 10 % | 8.9 | **Gut:** <ul><li>Review-Tests als `review_p11` und `review_p11a1` in die Suiten übernommen.</li><li>Zu jedem Befund ein Regressionstest; `stars_continue_*` schlägt mit dem alten Raster fehl.</li></ul> **Lücken:** <ul><li>Die Verdrahtung in `update_media`/`render_surface` (Neuversuch, `media_reported`, `Keep`) ist nur über die reinen Funktionen geprüft.</li><li>Kein Test, dass auf dem Render-Thread kein Dateisystemzugriff liegt (M1).</li><li>Kein Test für ein Video, das wiederholt nach kurzem Spielen bricht (N1).</li></ul> |
| Codequalität & Sicherheit | 5 % | 9.0 | <ul><li>Doppelte Rechnung entfernt, toter Code entfernt, Entscheidungen als reine Funktionen.</li><li>`SAFETY`-Kommentare vollständig.</li><li>Kleinigkeit: Der Kommentar in `release_gpu` („they stop first“, `render.rs:1753`) beschreibt das frühere Warten. Die Dekoder halten das alte Gerät jetzt noch kurz.</li></ul> |
| Dokumentation | 10 % | 8.8 | **Korrigiert:** <ul><li>Shader-Präambel, Regel für Muster auf Leinwandpixeln, `ipc.md`.</li><li>Laden ohne Fallback, Neuversuch, Videokosten als Spanne.</li></ul> **Ungenau:** <ul><li>„Opening and closing videos never stalls the other monitors“ (`CHANGELOG.md:53`) gilt nicht für Netzpfade (M1).</li><li>„the density stays the same“ (`wallpapers.md:668`) gilt nur bis 3 Leinwandpixel pro Render-Pixel (N3).</li><li>„Copying and drawing 0.1–0.3 ms“: gemessen 0.08 ms; neben „0.1–1.4 ms“ gesamt ist das knapp widersprüchlich.</li></ul> |

**Rechnung:**
0.20 × 9.1 + 0.15 × 8.4 + 0.10 × 9.2 + 0.15 × 9.0 + 0.15 × 9.0 + 0.10 × 8.9 + 0.05 × 9.0 + 0.10 × 8.8
= 1.820 + 1.260 + 0.920 + 1.350 + 1.350 + 0.890 + 0.450 + 0.880 = **8.920 ≈ 8.9**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P11-N1: Sterne bei gemischter interner Auflösung | **BEHOBEN** (Rest: P11v2-N3) | <ul><li>`aurora/shader.hlsl:69-71`, `nebula/shader.hlsl:67-69`: `floor(canvas_pos(uv) / 3.0)`.</li><li>`stars_continue_at_mixed_render_scales`: 1 Stufe (aurora, nebula); mit altem Raster > 10.</li><li>Ohne Leinwand unverändert (`builtins_without_canvas_look_as_before`: ≤ 1).</li></ul> |
| P11-N2: Verwerfen blockiert den Render-Thread | **BEHOBEN** | <ul><li>`video.rs:380-423`, `:694-697`.</li><li>Verwerfen ≤ 4 ms (GPU) bzw. 0.8 ms (WARP) bei 60 Playern im Öffnen.</li><li>Threads und Handles nach 0.5 s wieder auf dem Ausgangswert.</li><li>Der Hilfsthread endet nach höchstens 2 s.</li></ul> |
| P11-N3: Gebrochenes Video tickt weiter, kein Neuversuch | **BEHOBEN**; neue Wechselwirkungen P11v2-M1 und P11v2-N1 | <ul><li>`video.rs:227-252` (`live`, `failed`, `is_live`), `:273-276`.</li><li>`render.rs:308-311` (`is_moving`), `:407-430` (`media_retry`), `:1934-1949`, `:2648-2655`.</li><li>Telemetrie `failed`/`loading` für das gehaltene Bild (`render.rs:2806-2811`).</li></ul> |
| P11-N4: GPU-Pfad ohne Rückfall pro Sample | **BEHOBEN** | `video.rs:618-632`; Test `frames_in_system_memory_on_the_gpu_path_are_copied`. |
| P11-N5: Fallback blitzt beim Laden auf | **BEHOBEN** (Nebenwirkung P11v2-N2) | `choose_media` (`render.rs:383-399`), `render_surface` (`:2044-2066`); Test `the_fallback_only_shows_for_pictures_that_fail`. |
| P11-N6: Eigene Shader mit den neuen Namen brechen | **BEHOBEN** | <ul><li>`shader.rs:266-305`, `:338-445`; `manifest.rs:29-31`, `:548-550`.</li><li>Tests `short_canvas_names_yield_to_own_declarations` und `own_shaders_with_the_canvas_names_compile` (D3DCompile).</li><li>`ipc.md:290-296`, `CHANGELOG.md` „Changed“.</li></ul> |
| P11-N7: Reste in Editor, Doku und Code | **BEHOBEN** | <ul><li>`config/src/fx.rs:712-726`; `settings/src/ui/scene.rs:785-811` mit Test `preview_area_follows_the_canvas_of_the_renderer`.</li><li>`layers.rs:160-186` nutzt `media::texture_transform`.</li><li>`continue_from` entfernt; Fehlertext bei `!can_draw_media` (`render.rs:2798-2802`).</li><li>Videokosten `wallpapers.md:421-427`.</li></ul> |

## Neue Befunde

### P11v2-M1 (Mittel, gemessen): Periodischer Stillstand des Render-Threads bei Videos auf nicht erreichbaren Netzpfaden

**Ursache:**

- `VideoPlayer::open` prüft `path.is_file()` (`video.rs:182`) auf dem **Render-Thread**. Es
  wird aus `update_media` aufgerufen (`render.rs:1950-1953`).
- Bis Versuch 1 geschah das nur bei einer Planänderung.
- Seit N3 öffnet `media_retry` (`render.rs:1938-1948`) einen fehlgeschlagenen Player nach 2, 4,
  8 … bis 300 s erneut, also auch mit `is_file()`. Das gilt auch für ein Video, das nie geöffnet
  werden konnte („a video that cannot be opened is retried the same way“, `wallpapers.md:892`).

**Gemessen:**

- `File.Exists` auf einen nicht erreichbaren UNC-Pfad (`\\192.0.2.1\share\video.mp4`) blockiert
  **21.0 s**.
- Windows merkt sich den nicht erreichbaren Server nur kurz: sofort danach 0 ms, nach 20 s
  0 ms, nach 41 s wieder 21.0 s.

**Folge:** Ein Video auf einem NAS, das ausgeschaltet ist, oder auf einem Netzlaufwerk unterwegs
ohne Heimnetz:

- Ab dem dritten oder vierten Neuversuch (≥ 30 s Abstand) steht der Render-Thread bei jedem
  Neuversuch etwa 21 s, am Ende alle 5 Minuten, ohne Ende.
- In dieser Zeit stehen alle Monitore (auch Shader-Wallpaper auf anderen Monitoren), Widgets,
  das Audio-Trace und das RGB-Bild (`render_canvas` läuft im selben Thread). Gerätverlust und
  Pläne werden nicht bearbeitet.
- Die Doku nennt genau diesen Fall als Grund für den Neuversuch („a network drive that went
  away“, `wallpapers.md:890`). Der CHANGELOG verspricht „Opening and closing videos never stalls
  the other monitors“ (`CHANGELOG.md:53`).

**Abgrenzung:** Der einmalige Hänger beim Planwechsel bestand schon in Versuch 1. Der Service
liest die Änderungszeit (`service.rs:651`) auf seinem eigenen Thread, auch das blockiert bei
jedem Plan. Neu und gravierend ist die Wiederholung.

**Korrektur:** Die Existenzprüfung in den Dekoder-Thread verlegen. Dort wird die Datei ohnehin
geöffnet; der Fehlertext „does not exist“ kann bleiben. `open` legt dann auf dem Render-Thread
nur noch den Player an. Dazu ein Test, der `open` mit einem Pfad aufruft, dessen Prüfung
blockiert, und die Rückkehrzeit misst. Ein Dekoder-Stand-in über `VideoPlayer::spawn` genügt.

**Bewertung:** Mittel. Die Konfiguration ist selten, die Wirkung aber groß: alle Monitore und das
RGB-Bild stehen 21 s, wiederkehrend und ohne Ende. Der Auftraggeber verlangt ausdrücklich keine
Performance-Einbuße.

### P11v2-N1 (Niedrig, Code): Kein Backoff für ein Video, das reproduzierbar nach kurzem Spielen bricht

**Ursache:** `media_retry` setzt die Serie zurück, sobald ein Player `live` ist (`render.rs:407-411`).
Zugleich wird `media_reported` geleert (`render.rs:1942-1944`).

**Folge:** Ein Video, das an derselben Stelle immer wieder einen Lesefehler hat (beschädigter
Abschnitt, `MF_SOURCE_READERF_ERROR`), läuft so ab:

- es spielt bis zur Stelle;
- es hält 2 s;
- es öffnet neu und spielt von vorn;
- es bricht wieder.

Das wiederholt sich ohne Ende, jeweils mit einer Warnung im Log (`video.rs:682`) und einer
`media-error`-Benachrichtigung. Der Test `broken_videos_are_retried_with_backoff` legt dieses
Verhalten fest („It plays again: a later break starts with the short delay“).

**Korrektur:** Die Serie erst zurücksetzen, wenn das Video eine Weile gespielt hat (z. B. 30 s
oder eine volle Schleife). Oder bei einem Bruch an derselben Stelle weiter verdoppeln. Die
Meldung nur einmal pro Serie senden.

**Bewertung:** Niedrig. Echte Lesefehler mitten im Video sind selten. Abgeschnittene Dateien
enden meist sauber.

### P11v2-N2 (Niedrig, Code): Beim ersten Laden läuft das vorige Programm mit den Eingaben der neuen Szene

**Ursache:** Mit N5 behält eine Fläche beim ersten Laden eines Bildes oder Videos ihr Programm
(`MediaChoice::Keep`, `render.rs:2055`; `Show::Keep`, `:2166`). Sie zeichnet weiter, denn
`showing` ist `Program`. `Surface::draw` nimmt die Eingaben aber aus dem **neuen** Plan
(`render.rs:690-696`):

- `ShaderInputs::of(plan)`, also die `params` der Szene. Das sind die Parameter des Fallbacks
  oder keine.
- `shared` ist die geteilte Uhr unter dem Namen des Fallback-Pakets (`render.rs:2321-2322`).

**Folge:** Für die Ladezeit (WIC-Dekodierung oder Öffnen des Videos, typischerweise
0.05–0.3 s, auf langsamen Laufwerken länger):

- Das vorige Wallpaper kann mit falschen Farben oder Geschwindigkeiten erscheinen; Parameter mit
  anderer Belegung lesen fremde Werte oder Nullen.
- Auf der Leinwand kann es in der Zeit springen.

Ohne Fallback-Paket gab es das schon in Versuch 1. Seit N5 gilt es auch mit Fallback. Das
Aufblitzen des Fallbacks ist also ersetzt durch ein kurzes, meist unauffälligeres Verfälschen.

**Korrektur:** Bei `Keep` keine neuen Frames zeichnen, sondern das zuletzt gezeigte Bild stehen
lassen. Dafür reicht `Showing::Still` oder ein Überspringen in `render_surface`, solange `Keep`
gilt. Oder die Eingaben des vorigen Plans für das gehaltene Programm aufheben.

**Bewertung:** Niedrig. Die Dauer ist kurz, und es ist kein Absturz.

### P11v2-N3 (Niedrig, Doku/Shader): Sterne werden bei sehr grober Render-Auflösung dünner

**Ursache:** Die Zellen haben 3 Leinwandpixel (`aurora/shader.hlsl:71`, `nebula/shader.hlsl:69`).
Jedes Render-Pixel sampelt eine Zelle. Ist ein Render-Pixel größer als 3 Leinwandpixel, bleiben
Zellen ungesampelt.

**Gemessen** (`info_star_cells_shown_at_coarse_render_scales`): Anteil der gezeigten Zellen.

| Fall | Leinwandpixel pro Render-Pixel | gezeigte Zellen |
|---|---|---|
| 1080p, 1440p und 4K mit `max_render_height` 1080, 4K mit 720 Zeilen | ≤ 3 | 100 % |
| 4K auf WARP (540 Zeilen) | 4 | 56 % |
| 4K mit `render_scale` 0.25 | 8 | 14 % |

**Doku:** `wallpapers.md:668` sagt „the density stays the same“.

**Korrektur:** Die Doku auf „up to 3 canvas pixels per render pixel“ einschränken, oder die
Zellgröße mit `max(3.0, texel)` nach unten begrenzen. Das ist der Vorschlag aus Versuch 1: die
Mindestgröße an `texel` koppeln. Dann fallen die Raster nur in diesen seltenen Fällen
auseinander.

**Bewertung:** Niedrig. Mit Standardwerten ist es auf GPUs bis 4K exakt.

### Beobachtungen ohne Befund

- **Gerätverlust und Prozessende:** Die Dekoder halten das alte D3D-Gerät und den
  DXGI-Gerätemanager jetzt noch, bis sie ihren Lesevorgang beendet haben (meist < 1 Frame). Das
  ist unkritisch, aber der Kommentar in `release_gpu` (`render.rs:1753`) beschreibt das frühere
  Warten. Beim Beenden des Prozesses kann ein Dekoder, der noch öffnet, abgebrochen werden. Unter
  echten Bedingungen prüfen.
- **„under 1 ms“** in der Commit-Nachricht: Unter Last (20 Player in schneller Folge) gemessen
  bis 4 ms auf der GPU, wegen des Thread-Starts des Helfers. Unkritisch.
- **Sternbild mit Leinwand auf 4K:** Ein Stern sind jetzt 3 × 3 Leinwandpixel statt 3 × 3
  Render-Pixel. Mit `"desktop"` sind die Sterne auf einem 4K-Monitor (1080 Zeilen intern) also
  halb so groß und viermal so dicht wie ohne Leinwand. Gewollt (gleiches Aussehen über die
  Monitore) und dokumentiert („a pattern of a fixed size in canvas pixels looks physically
  smaller“).

## Messwerte

Release-Build, offscreen, NVIDIA GeForce RTX 2070 SUPER bzw. WARP. Das installierte Tessera
rendert nebenher sein Wallpaper; die Werte sind eher obere Schranken.

### M1: Verwerfen von Playern (`ok_rapid_drops_leave_no_threads`, `players_are_released`)

| Messung | GPU | WARP |
|---|---|---|
| 60 Player, direkt bzw. 20 ms nach `open` verworfen: langsamstes Verwerfen | 4.0 ms | 0.8 ms |
| Threads vorher → Spitze → danach | 59 → 99 → 59 (nach 0.53 s) | 30 → 30 |
| Handles danach | +0 | +0 |
| 30 Player (`players_are_released`): langsamstes Verwerfen, Speicher, Handles | 1.2 ms, −4.7 MB, −201 | 0.2 ms, −13.6 MB, −198 |
| 300 Schleifen (`video_loops_do_not_leak`) | −12.1 MB, +4 Handles | −1.1 MB, +0 |
| CPU spielend / pausiert, 1080p30 | 2.1 % / 0.00 % | 111 % / 0.00 % |

### M2: GPU-Zeit der Built-ins (1920 × 1080, ms, bestes von drei)

| Wallpaper | alt (`adf924c`) | neu | neu mit `"desktop"` |
|---|---|---|---|
| aurora | 0.336 | 0.351 | 0.366 |
| plasma | 0.047 | 0.045 | 0.055 |
| waves | 0.157 | 0.159 | 0.193 |
| starfield | 0.223 | 0.192 | 0.198 |
| gradient | 0.047 | 0.045 | 0.046 |
| spectrum | 0.064 | 0.070 | 0.062 |
| nebula | 0.488 | 0.466 | 0.470 |

Die Unterschiede liegen im Rauschen, die Vorzeichen wechseln. Der ganze Lauf war wegen der
Grundlast etwas langsamer als in Versuch 1. Video 1080p30: Kopie 0.044 ms, Zeichnen 0.034 ms
pro Frame.

### M3: Dateiprüfung auf einem nicht erreichbaren UNC-Pfad

| Zeitpunkt | Dauer von `File.Exists` |
|---|---|
| 0 s | 21 044 ms |
| sofort danach | 0 ms |
| +20 s | 0 ms |
| +41 s | 21 007 ms |

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` auf `ee82d69`.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-fx -p tessera-config -p tessera-settings --all-targets --locked -- -D warnings`:
    sauber, mit eingehängtem Review-Test.
- **Tests:**
  - `cargo +1.97.0 test -p tessera-fx -p tessera-config --locked`: grün. config 252 + 4 + 6 + 5
    (`review_p11a1`) + weitere Integrationstests; fx 219 (12 ignoriert) + Integrationstests.
  - `cargo test -p tessera-settings` mit den drei üblichen `--skip`: grün (195 + 66).
  - `cargo +1.97.0 test --release -p tessera-fx --lib review_p11 -- --include-ignored --test-threads 1`:
    13 von 13 grün, davon 11 aus `review_p11` und 2 aus meinem `review_p11a2`.
- **Eigene Tests** (`review-tests/phase-11-attempt-2.rs`):
  - `ok_rapid_drops_leave_no_threads`: grün;
  - `info_star_cells_shown_at_coarse_render_scales`: grün.

  Danach ist die Einhängung in `mod.rs` entfernt (`git checkout`).
- **UNC-Messung:** `File.Exists` aus PowerShell auf eine Adresse aus dem Dokumentationsnetz
  (192.0.2.1). Kein Tessera-Programm, keine Pipe, kein Gerät.
- **Nicht ausgeführt:** Prüfung mit `--target x86_64-pc-windows-gnu` (Plattenplatz;
  Clippy und Tests mit MSVC grün).
- **Code-Lektüre:**
  - der vollständige Diff `fc6b4c4`: `video.rs`, `render.rs`, `shader.rs`, `manifest.rs`,
    `layers.rs`, `schedule.rs`, `service.rs`, `config/src/fx.rs`, `settings/src/ui/scene.rs`,
    beide Shader, Doku, CHANGELOG;
  - `8ae1c69`;
  - `review_p11.rs` gegen `review-tests/phase-11-attempt-1.rs`.
- **Aufgeräumt:** `cargo clean` im Worktree. `git status` zeigt nur die Berichte und
  `review-tests/`.

## Nur an echter Hardware prüfbar

Ich habe kein Tessera-Programm gestartet, kein Fenster geöffnet und nicht mit dem laufenden
Tessera gesprochen. Offen bleibt deshalb:

- **Video auf einem echten Netzlaufwerk:**
  - NAS ausgeschaltet beim Start bzw. während des Spielens: P11v2-M1 unter echten Bedingungen,
    mit SMB-Zeitlimits und gemappten Laufwerken.
  - Wieder erreichbar: Neuversuch und Fortsetzen.
- **Gerätverlust/TDR und Treiber-Update mit laufendem Video:**
  - Dekoder, die das alte Gerät noch kurz halten;
  - kein Absturz beim Beenden, während ein Dekoder öffnet.
- **Video, das mitten im Spielen bricht** (beschädigte Datei, fremder TDR): gehaltenes Bild,
  `media-error`, Neuversuch, Zahl der Meldungen (P11v2-N1).
- **Szenenwechsel auf ein großes Bild bzw. Video** auf echten Monitoren: kein Aufblitzen des
  Fallbacks, Aussehen des vorigen Wallpapers während des Ladens (P11v2-N2).
- **Sterne auf gemischten Monitoren** (1080p neben 1440p/4K/hochkant) mit echtem DPI.
- **Eigene Shader-Pakete** von Nutzern mit den kurzen Namen; Abonnenten von `wallpaper-changed`
  außerhalb des Repositorys.
- Weiter aus Versuch 1: Nahtlosigkeit bei verschiedenen Bildwiederholraten, Parallax mit echtem
  Cursor, Ruhezustand mit Hardware-Dekoder, HEVC/VP9/AV1, Hybrid-GPUs, HDR, Dateidialog.

## Priorisierte Korrekturliste

1. **P11v2-M1:** `is_file()` aus `VideoPlayer::open` in den Dekoder-Thread verlegen; den
   CHANGELOG-Satz dann belassen.
2. **P11v2-N1:** Backoff erst nach längerem Spielen zurücksetzen; Meldung einmal pro Serie.
3. **P11v2-N2:** Bei `Keep` nicht weiterzeichnen (oder die alten Eingaben behalten).
4. **P11v2-N3:** Doku einschränken oder `max(3.0, texel)`.
5. **Kleinigkeiten:** Kommentar in `release_gpu`; Videokosten „0.1–0.3 ms“ an die Messung
   angleichen.

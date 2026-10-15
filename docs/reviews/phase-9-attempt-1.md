# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 1)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde das neue Widget-System für Wallpaper mit dem ersten Widget, der Audio-Spur
(„Herzmonitor“). Stand: `8defdb7` auf `claude/windows-window-manager-multimonitor-c4z0gh`, mit
den Commits `ecb08b3` (Feature) und `8defdb7` (Doku). Kriterien und Gewichte sind die der
bisherigen Code-Phasen. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-9-attempt-1.rs`.

**Wunsch des Auftraggebers und Ergebnis:**

| Wunsch | Ergebnis |
|---|---|
| Widgets auf bestimmten Monitoren | Erfüllt: `[[wallpaper.widgets]]` mit `monitors` (Index, `"primary"`, Name wie `bar.monitors`), bis 16 Widgets, im Span-Modus pro Monitorbereich. |
| Ein Punkt zeichnet bei Audio eine Linie in einstellbarer Richtung | Erfüllt: `left`/`right`/`up`/`down` oder ein beliebiger Winkel. |
| Die Linie springt im Takt wie ein Herzmonitor, 90° zur Linie | Erfüllt: EKG-Puls von 0.36 s (Q-Senke, R-Zacke, S-Unterschwinger, T-Welle). Mein Test prüft 14 Winkel, auch schräge und `765°`: Der Punkt bewegt sich nur senkrecht zur Laufrichtung, die Spur läuft entlang der Richtung. |
| Die Linie läuft über den Bildschirmrand hinaus | Erfüllt bei üblichen Werten. Bei sehr langsamer Geschwindigkeit endet die Linie mitten im Bild (P9-N1). |
| Ohne Audio steht der Punkt still, die Linie wird flach | Erfüllt: Ein Gate führt den Punkt mit τ = 0.12 s auf die Grundlinie. |
| Nach 3–5 s Stille keine neue Linie, der Rest läuft hinaus | Erfüllt: Der Standard ist 4 s, einstellbar von 1 bis 30 s. Der Zustand wechselt auf den Frame genau. Danach ist nichts mehr zu zeichnen (`idle`). |

**Was gut gelungen ist:**

- **Eine reine Simulation für Renderer und Vorschau.** `crates/config/src/trace.rs` hängt nur
  von der übergebenen Zeit ab. Die Einstellungs-App zeigt deshalb genau, was der Renderer
  zeichnet. Unter Xvfb geprüft: Die Vorschau zeigt den Herzschlag, geht in der Stille flach und
  meldet die Phase.
- **Die Zustandsmaschine stimmt.** Mein Test `ok_state_machine_timings_for_every_direction`
  prüft 14 Richtungen × 4 Timeouts (1, 3, 4.5, 30 s) × Quer- und Hochformat:
  - die Reihenfolge `drawing → silent → stopped → idle`;
  - `stopped` genau nach `silence_timeout` (±1 Frame);
  - `idle`, sobald der Rest die fernste Ecke passiert hat.
- **Kein Leerlauf auf der GPU.** Ein Widget ohne Linie zeichnet nichts. Seine GPU-Objekte werden
  freigegeben. Eine Fläche, die sonst schliefe, tickt mit 15 Hz und rendert dabei nichts
  (`plan_tick`, mein Test `ok_tick_plan_of_widget_surfaces`).
- **Flächen ohne Widget sind unverändert.** Den Szenenpfad nimmt nur eine Fläche mit mindestens
  einem Widget (`render.rs:1642`).
- **Pausieren und Aufwachen.** Widgets pausieren mit dem Wallpaper und wecken es nie.
  Die Audioaufnahme stoppt, sobald keine ungepausierte Fläche ein Audio-Widget zeigt
  (Service-Test).
- **RGB ohne Widgets.** Das RGB-Sampling läuft über das Composite-Ziel, bevor die Widgets in den
  Backbuffer kommen (`render.rs` `draw_layered`, dann `draw_widgets`).
- **Grenzen.** Ring (8192 Punkte), Pulse (8), Widgets (16) und Instanzpuffer (nächste
  Zweierpotenz, `u32`-geprüft) sind begrenzt. Mein Extremtest mit 16 Widgets bei 400 %
  Skalierung ergibt höchstens 131 072 Kapseln. Alle Koordinaten sind endlich, alle Grenzen liegen
  im Monitorbereich.
- **Gerätverlust und Zustände.**
  - Bei einem Gerätverlust gibt `Surface::release` die Widget-Ziele frei.
  - Blend- und Rasterizer-Zustand werden nach dem Zeichnen zurückgesetzt.
  - `ResizeBuffers` ruft vorher `ClearState` auf.
- **Beat-Erkennung auf synthetischen Signalen** (meine Messung, `info_beat_detection_…`):
  - eine Bassdrum allein, und in einer ausgewogenen Mischung mit Bass, Pad und Hi-Hats: 100 % der
    Schläge gefunden;
  - eine leise Bassdrum, 12 dB unter dem Bass: 86 %;
  - stetiges und langsam an- und abschwellendes Rauschen: keine Beats.
- **Prüfungen grün:** fmt, Clippy (Linux und `x86_64-pc-windows-gnu`) und alle Tests der drei
  Crates.

**Was gefunden wurde:** sieben niedrige Befunde, kein hoher oder mittlerer.

- **P9-N1:** Bei sehr langsamer Geschwindigkeit wird die Linie mitten im Bild abgeschnitten (Ring
  zu kurz).
- **P9-N2:** Der Glow-Radius wächst mit dem Quadrat der DPI-Skalierung, und die Vorschau rechnet
  anders.
- **P9-N3:** Füllrate und Clears des Coverage-Passes. Mit den Standardwerten ist das billig, bei
  Extremwerten oder vielen Widgets teuer.
- **P9-N4:** Eine Fläche mit Widget nimmt immer den Szenenpfad. Mit `audio = false` fragt sie
  15-mal pro Sekunde umsonst.
- **P9-N5:** Ein höherer `silence_timeout` lässt eine flache Linie ohne Audio entstehen. Eine
  `[wallpaper] fps` unter 4 bremst die Spur.
- **P9-N6:** Im Fehlerpfad von `draw_widgets` bleibt der Blend-Zustand gesetzt.
- **P9-N7:** Die Erkennung findet Onsets, keine Beats: Sprache macht etwa 3 Pulse pro Sekunde,
  trockene Off-Beat-Hi-Hats doppelte Pulse. Dazu kommen Ungenauigkeiten in der Doku.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | **Gut gelöst:** <ul><li>Zustandsmaschine und Zeiten stimmen für alle Richtungen und Timeouts (eigener Test, 56 Kombinationen pro Format).</li><li>Die Auslenkung steht exakt senkrecht; bei benannten Richtungen sind die Vektoren exakt.</li><li>Der Puls ist nach 0.36 s zurück auf der Grundlinie.</li><li>Beim Abschneiden bleibt der älteste Punkt stehen, solange sein Nachbar sichtbar ist; die Linie läuft also über den Rand hinaus.</li><li>Neue Linien nach Stille sind nicht mit dem alten Rest verbunden.</li><li>Ein Zählerwert, den die Spur zum ersten Mal sieht, und Beats in der Stille erzeugen keinen Puls.</li><li>NaN, ∞ und negative Schritte sind abgefangen; `MAX_STEP` verhindert Sprünge nach Hängern.</li><li>D3D11: Kapazität geprüft, `Map`/`Unmap` balanciert, SRV vor dem RTV-Wechsel gelöst, Zustände zurückgesetzt, Freigabe bei Gerätverlust.</li></ul> **Abzüge:** <ul><li>P9-N1: der Ring bei langsamer Geschwindigkeit.</li><li>P9-N5: Wiederbelebung ohne Audio und Zeitlupe unter 4 fps.</li><li>P9-N6: Zustand im Fehlerpfad.</li><li>P9-N2: Glow bei HiDPI.</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.0 | <ul><li>Jeder Punkt des Wunsches ist umgesetzt (siehe Tabelle oben).</li><li>Dazu kommen ein Lautstärkemodus, Jitter, Glow, das Verhalten des Punkts nach der Stille (bleibt, verblasst, verschwindet), Deckkraft und DPI-Skalierung.</li><li>Span-Modus, Status in `tesserac fx status` mit `audio_problem`.</li><li>Einstellungen: Tab „Widgets“ mit ⋯-Menü (Duplizieren, Verschieben, Entfernen), Zeile „New widget“ (Art und Monitor), Schieberegler mit Hilfetexten, Live-Vorschau mit simuliertem Takt, Klick setzt den Punkt. Unter Xvfb geprüft, die Datei nach Ctrl+S kontrolliert.</li></ul> **Abzug:** <ul><li>Die Erkennung reagiert auf jeden Einsatz, nicht nur auf den Takt (P9-N7). Bei Sprache und trockenen Hi-Hats wirkt die Spur weniger wie ein Herzmonitor.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.6 | **Vorhanden:** <ul><li>Trace (13 Tests): Pulsform, senkrechte Auslenkung (6 Richtungen), Scrollen, Empfindlichkeit, Lautstärkemodus, Zustandsmaschine für 3, 4 und 5 s, flache Linie, Abschneiden und leerer Puffer, Leerlauf, Verblassen, neue Linie, Schrittgrenzen, simuliertes Signal.</li><li>Onset (6 Tests mit Klicks über Rauschen und Akkord, Rauschen, Ton, Stille).</li><li>Widgets (4), `plan_tick`, Service (Planung, Span, Konfigurationswechsel, Status, Pause), Validierung, Dokument-Roundtrip, Editor.</li></ul> **Lücken:** <ul><li>Kein Test mit langsamer Geschwindigkeit oder Hochformat (P9-N1).</li><li>Keiner für `set_settings` im Leerlauf (P9-N5).</li><li>Keiner für DPI beim Glow (P9-N2).</li><li>Kein Onset-Test mit Schlagzeugmischung oder Sprache (P9-N7).</li><li>Der GPU-Pfad ist nur unter Windows prüfbar; die Shader werden dort per `D3DCompile` übersetzt, DXC fehlt hier.</li></ul> |
| Performance / geringe Last | 10 % | 8.5 | **Gut:** <ul><li>Im Leerlauf keine GPU-Arbeit; eine sonst schlafende Fläche tickt mit 15 Hz.</li><li>Gezeichnet wird nur, solange sich etwas bewegt.</li><li>Composite nur innerhalb der Bounds.</li><li>Der Instanzpuffer wächst in Zweierpotenzen.</li><li>Gemessene Füllrate mit Standardwerten: 0.6 Mpx/Frame bei 1080p, 3.3 Mpx/Frame bei 4K/200 %.</li></ul> **Abzüge:** <ul><li>P9-N3: ein voller Clear pro Widget und starkes Overdraw. Bei Dicke 20 und 200 % sind es 46 Mpx/Frame (1.4 Gpx/s bei 30 fps); 16 Widgets auf 4K löschen 133 Mpx pro Frame.</li><li>P9-N4: dauerhaft der Szenenpfad (Offscreen-Textur und ein Vollbild-Pass pro Hintergrund-Frame); 15-Hz-Ticks auch bei `audio = false`.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>Klare Schichten: Konfiguration und Simulation in `tessera-config`, plattformunabhängige Planung und Zeichenlisten in `fx/widgets.rs`, die D3D11-Pipeline gekapselt in `TracePipeline`.</li><li>Das Konstanten-Layout ist gegen HLSL getestet; der Kapsel-Layout gegen das Input-Layout.</li><li>Alle `unsafe`-Blöcke haben `SAFETY`-Kommentare; Clippy ist auf beiden Zielen sauber.</li></ul> **Kleinigkeiten:** <ul><li>Die Glow-Formel ist in Vorschau und Renderer verschieden (P9-N2).</li><li>Der Fehlerpfad setzt den Zustand nicht zurück (P9-N6).</li><li>`Widgets::draw` legt pro Frame einen neuen `Vec` an.</li></ul> |
| Dokumentation | 10 % | 8.6 | <ul><li>`wallpapers.md` beschreibt Verhalten, Formeln (Pulshöhe, Schwelle), Ressourcen und Probleme.</li><li>`configuration.md` hat eine vollständige Schlüsseltabelle; das Schema ist neu erzeugt.</li><li>Dazu `settings.md`, README und die Beispielkonfiguration.</li></ul> **Ungenau** (P9-N7): <ul><li>„small coverage texture“: Sie ist monitorgroß.</li><li>„1000 times per monitor width“ stimmt nur zwischen 0.1 und 0.48 Breiten/s.</li><li>„within about a tenth of a second“: τ = 0.12 s, 95 % erst nach 0.36 s.</li><li>Dass jeder Einsatz zählt, auch Sprache, fehlt.</li><li>Der dauerhafte Composite-Pass einer Fläche mit Widget steht nicht da.</li></ul> |

**Rechnung:**
0.35 × 8.7 + 0.20 × 9.0 + 0.15 × 8.6 + 0.10 × 8.5 + 0.10 × 8.8 + 0.10 × 8.6
= 3.045 + 1.800 + 1.290 + 0.850 + 0.880 + 0.860 = **8.725 ≈ 8.7**

## Status früherer Befunde

Entfällt: Dies ist der erste Versuch der Phase 9.

## Neue Befunde

### P9-N1 (Niedrig, BESTÄTIGT): Langsame Linien enden mitten im Bild

- **Ursache:**
  - `trace.rs:37-41`, `151-153`: Abgetastet wird alle `0.001 / speed` s, aber höchstens 100-mal
    pro Sekunde.
  - `trace.rs:376-378`: Der Ring fasst 8192 Punkte; ist er voll, fällt der älteste Punkt weg.
  - Bei `speed` < 0.1 reicht der Ring also nur `81.92 × speed` Monitorbreiten weit.
- **Folge:** Braucht die Linie länger bis zum Rand, wird ihr Ende im sichtbaren Bild abgeschnitten.
  Das Ende kriecht dann mit, statt hinauszulaufen.
- **Bestätigt** (`bug_slow_lines_end_in_the_middle_of_the_monitor`):

  | Monitor | Richtung | `position` | `speed` | Linie endet bei | Erreichbar über |
  |---|---|---|---|---|---|
  | Hochformat 1080×1920 | `down` | y = 0 | 0.02 | y = 1769 | Untergrenze des Schiebereglers |
  | Hochformat 1080×1920 | `down` | y = 0.1 | 0.015 | y = 1519 | Konfigurationsdatei |
  | Querformat 1920×1080 | `left` | x = 1.0 | 0.01 | x = 347 | Konfigurationsdatei |

- **Doku:** Sie verspricht „1000 times per monitor width“ (`docs/wallpapers.md:694`).
- **Korrektur:** Das Intervall an die Lebensdauer koppeln (`interval ≥ max_age / MAX_SAMPLES`),
  oder die Untergrenze anheben.

### P9-N2 (Niedrig, BESTÄTIGT): Glow wächst mit dem Quadrat der Skalierung

- **Renderer** (`widgets.rs:201-203`): `glow_radius = (8 + 2 × half) × scale`, wobei `half`
  schon skaliert ist.
- **Bestätigt** (`bug_glow_radius_scales_once_with_dpi`): Bei Dicke 10 hat der Glow 18 px bei
  100 % und 56 px bei 200 %, also das 3.1-Fache statt des 2-Fachen.
- **Vorschau** (`widget_editor.rs:413`): Sie rechnet `(8 + thickness) × k`. Auf HiDPI-Monitoren
  sieht sie also anders aus als der Renderer.
- Zusammen mit P9-N3 treibt das die Füllrate.

### P9-N3 (Niedrig, gemessen): Coverage-Pass mit vollem Clear und starkem Overdraw

- **Ursache:**
  - `gpu.rs:1122`: Pro Widget wird die ganze monitorgroße RG8-Coverage gelöscht.
  - `shader.rs:673`: Jedes Segment von 2–4 px zeichnet ein Quad von `2 × (r + glow + 1)` px
    Kantenlänge. Das ergibt bei den Standardwerten etwa 15- bis 30-faches Overdraw.
- **Gemessen** (`info_coverage_fill_per_frame`, Summe der Quads; die Pixel-Shader rechnen `exp`):

  | Fall | Coverage-Pass | Bei 30 fps | Clears |
  |---|---|---|---|
  | Standard, 1080p | 0.6 Mpx/Frame | – | 2.1 Mpx/Frame |
  | Standard, 4K/200 % | 3.3 Mpx/Frame | – | 8.3 Mpx/Frame |
  | Dicke 10 (Maximum des Reglers), 200 % | 15.5 Mpx/Frame | – | – |
  | Dicke 20 (Maximum der Konfiguration), 200 % | 45.9 Mpx/Frame | 1.4 Gpx/s | – |
  | 16 Standard-Widgets, 4K | 52.6 Mpx/Frame | – | 133 Mpx/Frame |

- **Bewertung:** Mit den Standardwerten ist das unkritisch, bei Extremwerten auf iGPUs spürbar.
  Die Doku spricht von einer „small coverage texture“ (`wallpapers.md:725`).
- **Vorschläge:**
  - nur die Bounds löschen (`ClearView` mit Rechteck) oder alle Widgets in eine Coverage
    zeichnen;
  - Glow-Radius und Dicke deckeln;
  - auf schwacher Hardware den Glow abschalten.

### P9-N4 (Niedrig, Code): Szenenpfad dauerhaft, Abfrage ohne Audio

- **Szenenpfad** (`render.rs:1642-1646`): Eine Fläche mit Widget nimmt immer den Szenenpfad, auch
  wenn die Widgets ruhen. Das bedeutet:
  - eine zusätzliche Hintergrundtextur in voller Größe (4K: 33 MB);
  - ein Vollbild-Composite pro Hintergrund-Frame.

  Die Doku sagt nur „like under the layers of a scene“.
- **Abfrage ohne Audio:** `Widgets::listening` (`widgets.rs:174-176`) prüft weder
  `[wallpaper] audio` noch, ob die Aufnahme läuft. Mit `audio = false` tickt eine statische
  Fläche deshalb dauerhaft mit 15 Hz (`layers.rs:145`), obwohl nie Audio kommen kann.
- **Kosten:** gering (keine GPU-Arbeit), aber unnötig.

### P9-N5 (Niedrig, BESTÄTIGT): Linie ohne Audio und Zeitlupe

- **Linie ohne Audio:**
  - **Ursache:** `trace.rs:247` setzt `silent_for` beim Start auf `silence_timeout + 1`.
    `trace.rs:363` entscheidet „zeichnen“ allein über `silent_for < silence_timeout`.
  - **Folge:** Wird der Timeout erhöht (Datei oder Schieberegler „Stop after“), beginnt eine
    ruhende Spur eine flache Linie, obwohl nie Audio kam
    (`bug_raising_the_timeout_revives_a_line_without_audio`: `Silent` mit 400 Punkten). Das
    widerspricht „sobald Audio spielt, zeichnet der Punkt“.
  - **Korrektur:** Im Leerlauf nur durch Audio aufwachen, etwa über ein Flag „hat seit dem
    Stopp Audio gehört“.
- **Zeitlupe:**
  - **Ursache:** `trace.rs:33/334` begrenzt jeden Schritt auf 0.25 s. `[wallpaper] fps` darf
    1–240 sein.
  - **Folge:** Unter 4 fps läuft die Spur in Zeitlupe; bei 2 fps dauert der 4-s-Timeout 8 s
    (`bug_low_frame_rates_slow_the_trace_down`).
  - **Korrektur:** Lange Schritte in Teilschritte zerlegen, statt sie zu kappen. Nach einer Pause
    setzt `Widgets::pause` die Zeit ohnehin zurück.

### P9-N6 (Niedrig, Code): Fehlerpfad lässt Blend-Zustand stehen

- **Ursache:** In `gpu.rs:1105` kehrt `self.upload(...)?` mitten in der Schleife zurück. Ab dem
  zweiten Widget sind dann `over_blend` und der Rasterizer-Zustand gesetzt; zurückgesetzt wird
  nur am Ende (`gpu.rs:1148-1152`).
- **Folge:** Die nächsten Programm-Draws laufen mit vormultipliziertem Blending, bis ein
  Widget-Frame gelingt. Bei Wallpapern mit Alpha < 1 ist das sichtbar.
- **Wahrscheinlichkeit:** gering, weil `Map` praktisch nur bei Gerätverlust scheitert.
- **Korrektur:** Den Zustand in einem Guard bzw. vor dem `?` zurücksetzen.

### P9-N7 (Niedrig, gemessen/Doku): Onsets statt Beats, Doku-Ungenauigkeiten

**Messung** (`onset.rs`, synthetische Signale, `info_beat_detection_on_synthetic_signals`):

- **Sprache:** 3.1–3.5 „Beats“ pro Sekunde, also Pulse auf fast jeder Silbe.
- **Off-Beat-Hi-Hats ohne Höhenteppich** (etwa −20 dB zur Bassdrum): 19 von 22 erkannt, 16
  davon stark genug für einen Puls bei Empfindlichkeit 0.5. Die Spur pulst dann doppelt so oft
  wie der Takt.
- **Mit einem realistischen Höhenteppich** (−12 dB oder −6 dB zu den Hi-Hats): keine Fehlbeats.
  In produzierter Musik ist das also seltener.
- **Rauschen mit 4-Hz-Tremolo (±10 dB):** 19 Beats in 11 s.

`sensitivity` filtert nur die relative Stärke. Die Erkennung selbst (`DEADZONE`, `MIN_RISE`,
`BASS_WEIGHT`, `onset.rs:22-35`) ist nicht einstellbar.

**Doku-Ungenauigkeiten:**

- „small coverage texture“ (`wallpapers.md:725`);
- „1000 times per monitor width“ (`:694`, siehe P9-N1);
- „within about a tenth of a second“ (`:709`; τ = 0.12 s);
- dass Sprache und jeder Einsatz zählen, fehlt (`:717-720`);
- dass die Zacke bei 90°/270° die Seite wechselt (89.9° links, 90.1° rechts, `trace.rs:82-91`),
  steht nicht da.

**Bedienung:** Bei der Standardfenstergröße sind Vorschau und Schieberegler nicht gleichzeitig
sichtbar (Screenshot unter Xvfb).

## Priorisierte Korrekturliste

1. **P9-N1:** Abtastintervall an `max_age / MAX_SAMPLES` koppeln (oder `MAX_SAMPLES` und die
   Untergrenze von `speed` abstimmen). Test für langsame Geschwindigkeit im Hochformat.
2. **P9-N5:** Eine ruhende Spur nur durch Audio wecken, nicht durch einen höheren Timeout. Lange
   Schritte in Teilschritten simulieren statt sie zu kappen.
3. **P9-N2:** Glow-Radius einmal skalieren (`(8 + thickness) × scale`) und die Vorschau dieselbe
   Formel nutzen lassen. Test über zwei Skalierungen.
4. **P9-N6:** Blend- und Rasterizer-Zustand auch im Fehlerpfad zurücksetzen.
5. **P9-N3:** Nur die Bounds löschen oder eine gemeinsame Coverage nutzen; Glow-Radius deckeln.
6. **P9-N4:** `listening` nur bei `[wallpaper] audio = true` (bzw. laufender Aufnahme); den
   dauerhaften Composite-Pass in „Resource use“ nennen.
7. **P9-N7:** Doku präzisieren: Onsets, Sprache, Coverage-Größe, Abtastrate, Gate-Zeit,
   Seitenwechsel bei 90°/270°. Optional einen Onset-Test mit Schlagzeugmischung und Sprache
   aufnehmen.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only claude/windows-window-manager-multimonitor-c4z0gh`
  (bereits auf `8defdb7`). Ein eigenes `target`-Verzeichnis, am Ende gelöscht.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-fx -p tessera-settings --all-targets -- -D warnings`:
    sauber.
- **Tests:** `cargo test -p tessera-fx -p tessera-config -p tessera-settings` ist grün:
  - config 193 + 104 Integrationstests;
  - fx 179 + 10;
  - settings 151 + 51.
- **Eigene Tests** (`review-tests/phase-9-attempt-1.rs`, vorübergehend als
  `crates/fx/tests/review_p9a1.rs`):
  - 11 `ok_*` und 2 `info_*` grün;
  - 4 `bug_*` rot wie erwartet (P9-N1, P9-N2, zweimal P9-N5).
  - Die Datei ist mit `rustfmt` formatiert und clippy-sauber.
- **Shader:** DXC ist hier nicht verfügbar. `TRACE_VS`, `TRACE_PS` und `TRACE_COMPOSITE_PS`
  habe ich gelesen:
  - Signatur zum Fullscreen-VS passend;
  - `nointerpolation` auf beiden Seiten;
  - Strip-Reihenfolge der Quad-Ecken korrekt.

  Die Übersetzung mit `D3DCompile` prüft der Windows-Test `compile.rs` (hier nicht ausführbar).
- **GUI unter Xvfb** (eigenes Display `:91`, Debug-Build, `xdotool`, Screenshots mit `import`,
  isolierte `TESSERA_CONFIG_HOME`/`DATA_HOME`/`MACHINE_HOME`):
  - Seite Wallpaper, Tab Widgets;
  - Vorschau mit 30°-Richtung (Zacken senkrecht zur Laufrichtung);
  - Phase „silent“ mit flacher Linie;
  - „Add widget“ und ⋯-Menü (Move up deaktiviert);
  - Ctrl+S: Die Datei behält Kommentare und bekommt einen zweiten
    `[[wallpaper.widgets]]`-Eintrag.
- **Code-Lektüre:** `widget.rs`, `trace.rs`, `validate.rs`, `onset.rs`, `analysis.rs`,
  `widgets.rs`, `layers.rs`, `service.rs` (Planung, Status, Audio), `shader.rs`, `win/gpu.rs`
  (`TracePipeline`, `draw_widgets`), `win/render.rs` (Overlay, Ticks, `draw_widgets`, Freigabe),
  `widget_editor.rs`, `document.rs`-Test; die Doku `wallpapers.md`, `configuration.md`,
  `settings.md` und README.
- **Nicht durchgeführt:**
  - Ausführung unter Windows (D3D11-Pfad, echtes Loopback-Audio, GPU-Last);
  - Beat-Erkennung mit echter Musik;
  - DXC.
- **Aufräumen:**
  - Die temporäre Testdatei ist entfernt; der Produktcode ist unverändert.
  - Die Einstellungs-App und Xvfb `:91` wurden über ihre eigenen PIDs beendet.
  - `target` ist gelöscht.

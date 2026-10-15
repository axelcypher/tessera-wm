# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 2)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurden die Korrekturen nach Versuch 1. Stand: `e7dbe08` auf `dev` mit dem
Korrektur-Commit `a6930f7`. Kriterien und Gewichte sind die aus Versuch 1. Am Produktcode habe
ich nichts geändert. Meine Tests liegen in `review-tests/phase-9-attempt-2.rs`.

**Ergebnis:** Alle sieben Befunde aus Versuch 1 sind bearbeitet. Sechs sind vollständig behoben,
P9-N2 nur im Renderer. Ich habe keine Regression gefunden: weder beim Zusammenfassen der
Segmente, noch bei Clear und Scissor (DPI, Span-Versatz, Glow-Rand), beim Umschalten in den
Leerlauf oder beim Zustands-Guard. Neu sind vier niedrige Befunde. Der wichtigste betrifft den
Zielkonflikt der Beat-Erkennung.

**Was gut gelungen ist:**

- **Abtastung (P9-N1).** Das Abtastintervall richtet sich jetzt nach der Lebensdauer der Spur.
  Mein Test prüft 528 Kombinationen: 11 Richtungen, 4 Geschwindigkeiten (0.01 bis 2), 3
  Monitorformate (quer, hoch, 21:9) und 4 Ankerpositionen, auch außerhalb des Monitors. Das
  Ergebnis:
  - Die Linie endet immer außerhalb des Monitors.
  - Der Ring bleibt bei höchstens 8192 Punkten.
  - Die Linie stoppt nach 4.0–4.1 s.
  - Ihr Ende kriecht beim Hinauslaufen nie zurück ins Bild.
  - Sie ist weg, sobald ihr jüngster Punkt den Monitor samt Rand verlassen hat.

  Das längste Intervall beträgt 40.3 ms.
- **Zeit bei niedriger Bildrate (P9-N5).** Das Ende der Linie lässt sich aus ihrem Abstand zum
  Punkt zurückrechnen. Bei 8 Bildraten (1–240 fps) und 4 Timeouts (1–30 s) liegt es höchstens
  einen 50-ms-Teilschritt vor dem Timeout. Eine ruhende Spur wacht nur durch Audio auf.
- **Kapseln (P9-N3).** Ich habe `Widgets::draw` mit einer parallel gerechneten `Trace`
  verglichen, in 6 Fällen: Span-Versatz bis (3840, 360), Skalierung 1–2, Dicke bis 20, Jitter 1,
  Level-Modus, 89.9°, langsam. Das Ergebnis:
  - Die Kapseln zerlegen die Linie exakt: Ihre Endpunkte sind Punkte der Linie, sie folgen in
    derselben Reihenfolge, und die Lücken bleiben offen.
  - Kein Punkt liegt weiter als 0.25 px von seiner Kapsel entfernt, und auch umgekehrt.
  - Die Bounds sind exakt die Hülle aller Kapseln mit Radius, Glow und 1 px, beschnitten auf
    den Monitorbereich.
  - Das Scissor- und Clear-Rechteck liegt im Coverage-Ziel.
  - Die Reduktion: 760 → 185 Kapseln bei den Standardwerten, im Level-Modus 387 → 30.
- **Kosten (P9-N3).** Gemessen nach 10 s Musik:

  | Fall | Coverage-Pass vorher → jetzt | Clear vorher → jetzt |
  |---|---|---|
  | Standard, 1080p | 0.6 → 0.25 Mpx/Frame | 2.1 → 0.27 Mpx/Frame |
  | Standard, 4K/200 % | 3.3 → 1.1 | 8.3 → 1.1 |
  | Dicke 10, 200 % | 15.5 → 3.4 | – → 1.2 |
  | Dicke 20, 200 % | 45.9 → 8.3 | – → 1.4 |
  | 16 Widgets, 4K | 52.6 → 17.9 | 133 → 17.2 |
  | Jitter 1, Dicke 20, 200 % (ungünstigster Fall) | – → 16.0 | – → 1.5 |
- **Leerlauf (P9-N4).** `wants_overlay` (`widgets.rs:276`) braucht den Szenen-Composite nur,
  solange ein Widget sich bewegt. Ausnahme: Es wartet auf Audio über einem Hintergrund unter
  15 fps. Mein Test prüft die drei Varianten von `dot_after_silence`:
  - `keep`: Im Leerlauf wird der Punkt über die Frames des Hintergrunds gezeichnet.
  - `fade`: Der Composite bleibt, bis der Punkt verblasst ist.
  - `hide`: Im Leerlauf wird nichts gezeichnet.

  Wird die Aufnahme während einer Linie abgeschaltet, läuft die Linie hinaus; danach fragt
  nichts mehr nach Audio.
- **Zustände (P9-N6).** Der RAII-Guard `RestoreStates` (`gpu.rs:344-357`, angelegt in `:1140`)
  setzt Blend, Rasterizer und SRV auf jedem Weg zurück. Clear (`ClearView` mit
  Feature-Prüfung, sonst ein voller Clear), Scissor und Composite nutzen dasselbe gerundete
  Rechteck. Der Composite liest also nie veraltete Coverage.
- **Beat-Erkennung (P9-N7).** Off-Beat-Hi-Hats verdoppeln die Pulse nicht mehr. In allen meinen
  Schlagzeugmustern gibt es 0 Fehlbeats (vorher 3.6–10.7 pro 10 s). Sprache pulst 2.1–2.4 statt
  3.4–3.6 Mal pro Sekunde. Die Doku sagt, was pulst und was verloren geht.
- **Review-Tests übernommen:** Die Tests aus Versuch 1 laufen jetzt als
  `crates/fx/tests/review_p9a1.rs` (19 Tests, alle grün).
- **Prüfungen grün:**
  - fmt;
  - Clippy auf Linux und für `x86_64-pc-windows-gnu`;
  - alle Tests von config, fx und settings.

**Der Zielkonflikt der Beat-Erkennung gegenüber dem Wunsch des Auftraggebers.** Gewünscht ist
ein Punkt, der „im Takt wie ein Herzmonitor“ springt. Ich habe den Detektor vor (`a6930f7^`) und
nach den Korrekturen mit denselben synthetischen Stücken verglichen. Gemessen ab Sekunde 2 von
16:

- **Gefunden:** Anteil der Schläge mit einem Beat 0–100 ms danach.
- **Extra:** Beats ohne Schlag, pro 10 s.
- **Vorschlag:** ein Prototyp, siehe P9v2-N1.

| Stück | vorher | jetzt | Vorschlag |
|---|---|---|---|
| House 128, Bass mit Sidechain, Kick +6 dB | 90 %, 9.3 extra | 90 %, 0 extra | 93 %, 0 |
| House, gehaltener Bass ohne Sidechain, Kick 0 dB | 79 %, 9.3 | 69 %, 0 | 79 %, 0 |
| dasselbe, Kick −6 dB | 66 %, 9.3 | 52 %, 0 | 69 %, 0 |
| dasselbe, Kick −12 dB | 62 %, 9.3 | 41 %, 0 | 59 %, 0 |
| House mit Sidechain, Kick −6 dB | 79 %, 9.3 | 52 %, 0 | 79 %, 0 |
| Mix des Projekts „quiet kick“ (−12 dB) | 86 % | 36 % (Projektangabe) | 68 %, 0 |
| Trance 138, Bass auf den Off-Beats (−4 dB) | Kicks 78 % **und** Bass 100 %: 4.1 Beats/s | Kicks **0 %**, Bass 100 %: 2.4/s | unverändert |
| dasselbe, Bass −9 dB | – | Kicks 38 %, Bass 100 %: 3.2/s | Kicks 56 %, 1.9/s |
| Drum and Bass 174 | 92 %, 3.6 | 98 %, 0 | 98 %, 0 |
| Rock 120 (Kick, Snare, Bass in Achteln, Gitarren) | 100 %, 3.6 (2.9/s) | 80 %, 0: genau jede Viertel (2.0/s) | gleich |
| Boom Bap 90 | 100 %, 0 | 100 %, 0 | gleich |
| Trap 140 halbes Tempo: 808 / Clap ohne Bassanteil | 100 % / 100 %, 10.7 | 67 % / **0 %**, 0 | 67 % / 0 %, 1.4 |
| House mit Sidechain bei −20 / −30 / −35 dB | 69 % / – / 3 % | 83 % / 41 % / 7 % | gleich |
| Sprache, tiefe / hohe Stimme | 3.6 / 3.4 pro s | 2.4 / 2.3 pro s | 2.3 / 2.1 |
| Podcast: Stimme über House bei −18 dB | 25.7 extra | 7.1 extra | 8.6 extra |

**Mein Urteil:** Der Zielkonflikt passt zum Wunsch besser als vorher. Ein Herzmonitor lebt von
einem sauberen Puls pro Schlag. Die doppelten Pulse des alten Detektors zerstörten dieses Bild:
Ein Hi-Hat zwischen jeden zwei Kicks, 3.5 Pulse pro Sekunde bei Sprache. Ein ausgelassener Puls
stört weniger. Die häufigsten klaren Muster pulsen jetzt einmal pro Schlag ohne Fehlbeat:

- House mit Sidechain;
- Drum and Bass;
- Boom Bap;
- Rock auf den Vierteln.

Drei verbreitete Fälle leiden aber (P9v2-N1):

- **Gehaltener Bass ohne Sidechain.** Schon bei gleich lauter Kick fehlen rund 30 % der
  Schläge, nicht erst „etwa 12 dB“ darunter, wie die Doku sagt.
- **Off-Beat-Bass** (Trance, mancher House): Der Puls kann auf den Off-Beat einrasten.
- **Trap mit halbem Tempo:** Der Clap-Backbeat ohne Bassanteil pulst nie. Ein Vorschlag (eine
  Antizipation kurz vor der Eins) verschluckt die Eins.

Der vorgeschlagene Prototyp holt die Hälfte der verlorenen Kicks zurück, ohne die Hi-Hat-Doppler
zurückzubringen. Mit ihm bleiben alle Onset-Tests des Projekts grün.

**Was gefunden wurde:** vier niedrige Befunde, kein hoher oder mittlerer.

- **P9v2-N1:** Die Beat-Erkennung verliert verdeckte Kicks, rastet auf Off-Beat-Bässe ein und
  ignoriert Claps ohne Bassanteil. Die Doku untertreibt das.
- **P9v2-N2:** Bei grober Abtastung langsamer Linien werden die Zacken gekappt (bis auf 31 %).
  Die Doku sagt „a little lower“.
- **P9v2-N3:** Die Vorschau ignoriert die DPI des Monitors. Das ist der Rest von P9-N2.
- **P9v2-N4:** Kleine Doku-Ungenauigkeiten.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.2 | **Behoben:** <ul><li>P9-N1, P9-N5 und P9-N6 vollständig, P9-N2 im Renderer.</li><li>Mein Test der Spur: Sie läuft in allen 528 Kombinationen über den Rand hinaus, stoppt nach dem Timeout und ist zur erwarteten Zeit weg.</li><li>Das Stoppen ist bei 1–240 fps auf einen Teilschritt genau.</li><li>Die Kapseln zerlegen die Linie exakt, mit 0.25 px Toleranz in beide Richtungen.</li><li>Bounds, Scissor und Clear passen auch mit Span-Versatz und DPI.</li><li>Der Guard setzt die Zustände auf jedem Weg zurück.</li></ul> **Abzüge:** <ul><li>P9v2-N2: Zacken bei grober Abtastung.</li><li>Der D3D11-Pfad (`ClearView`, Scissor, Guard) ist nur gelesen, nicht unter Windows ausgeführt.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.9 | <ul><li>Der Wunsch „im Takt wie ein Herzmonitor“ ist bei klaren Mustern jetzt besser getroffen: ein Puls pro Schlag, keine Doppler, weniger Sprachpulse.</li><li>Der Hinweis zu `audio = false` steht in der Einstellungs-App und im Status.</li></ul> **Abzug** (P9v2-N1): <ul><li>Verdeckte Kicks unter gehaltenem Bass: 41–69 % statt 62–79 %.</li><li>Einrasten auf Off-Beat-Bässe.</li><li>Claps ohne Bassanteil im Trap.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.9 | **Neu:** <ul><li>Trace: langsame Linien, nur Audio startet, niedrige Bildrate, linearer Glow.</li><li>Widgets: Toleranz der Kapseln (5 Fälle), Leerlauf-Overlay, `widget_audio` im Service.</li><li>Onset: Hi-Hats zwischen den Kicks.</li><li>Die Review-Tests aus Versuch 1 sind übernommen, mit Regressionstests für jeden Befund.</li></ul> **Lücken:** <ul><li>Kein Onset-Test mit gehaltenem Bass, Off-Beat-Bass, leiser Passage oder Clap-Backbeat.</li><li>Kein Test der Vorschau-Skalierung.</li><li>GPU-Pfad nur unter Windows.</li></ul> |
| Performance / geringe Last | 10 % | 9.2 | <ul><li>Coverage-Pass 2.4- bis 5.6-mal billiger, Clears 7- bis 8-mal kleiner (Tabelle oben).</li><li>Im Leerlauf kein Szenen-Composite mehr über einem Hintergrund ab 15 fps; mit `audio = false` keine Abfrage.</li><li>`Widgets::draw` behält seinen Puffer.</li></ul> **Kleinigkeiten:** <ul><li>Der ungünstigste Fall (Jitter 1, Dicke 20, 200 %) liegt noch bei 16 Mpx/Frame.</li><li>Bei jedem Musikstart wird die Hintergrundtextur des Overlays neu angelegt (4K: 33 MB), am Ende freigegeben.</li></ul> |
| Codequalität | 10 % | 9.0 | <ul><li>Eine gemeinsame Glow-Formel (`trace.rs:243`).</li><li>RAII-Guard statt Aufräumen am Ende.</li><li>`push_merged` ist ein klarer Ein-Pass-Algorithmus mit Begründung im Kommentar.</li><li>`wants_overlay` ist plattformunabhängig und getestet.</li><li>Die neuen Regeln in `onset.rs` sind kommentiert.</li></ul> **Kleinigkeiten:** <ul><li>Die Vorschau nutzt die DPI aus dem Snapshot nicht (P9v2-N3).</li><li>Die Ausnahme „on tempo“ gilt für jede Periode, auch für Achtel (P9v2-N1).</li></ul> |
| Dokumentation | 10 % | 8.8 | <ul><li>Viel genauer als vorher: Abtastung, Gate-Zeit, Seitenwechsel bei 90°/270°, was pulst und was fehlt, Kosten von Composite und Coverage, `audio = false`.</li></ul> **Ungenau** (P9v2-N1, N2, N3, N4): <ul><li>„about 12 dB“: Verluste schon ab 0 dB.</li><li>Off-Beat-Bass, Claps und leise Passagen fehlen.</li><li>„a little lower“: Zacken fallen bis auf 31 %.</li><li>„10 to 13 ms on a landscape monitor“: mit Punkt außerhalb bis 22 ms.</li><li>„the same in the preview“: ohne Monitor-DPI.</li><li>„40–253 Hz“: es sind 40–260 Hz.</li></ul> |

**Rechnung:**
0.35 × 9.2 + 0.20 × 8.9 + 0.15 × 8.9 + 0.10 × 9.2 + 0.10 × 9.0 + 0.10 × 8.8
= 3.220 + 1.780 + 1.335 + 0.920 + 0.900 + 0.880 = **9.035 ≈ 9.0**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P9-N1: langsame Linien enden mitten im Bild | **BEHOBEN** | <ul><li>`trace.rs:169-173`: Das Intervall ist mindestens `max_age / (8192 − 8)`.</li><li>Mein Test `ok_the_trail_runs_out_for_every_direction_speed_and_monitor` (528 Kombinationen, Punkt auch bei −0.5/1.5): Ende immer außerhalb, höchstens 8192 Punkte, Stoppen nach 4.0–4.1 s, Hinauslaufen in der erwarteten Zeit.</li><li>Nebenwirkung: P9v2-N2.</li></ul> |
| P9-N2: Glow wächst mit dem Quadrat der Skalierung | **TEILWEISE BEHOBEN** | <ul><li>Renderer: `glow_radius = (8 + Dicke) × scale` (`trace.rs:243`, `widgets.rs:304-307`). Mein Test bei 1.0, 1.25, 1.5 und 2.0: Glow und Radius exakt linear.</li><li>Die Vorschau setzt den Zoom für `scale` ein, aber nicht die Monitor-DPI (P9v2-N3).</li></ul> |
| P9-N3: Coverage-Pass mit vollem Clear und Overdraw | **BEHOBEN** | <ul><li>`push_merged` (`widgets.rs:121`).</li><li>`ClearView` und Scissor auf die Bounds (`gpu.rs:1177`, `:1184`, `:1197`).</li><li>Messung siehe Tabelle oben.</li><li>Die Doku nennt die Größe der Coverage-Textur jetzt richtig.</li></ul> |
| P9-N4: Szenenpfad dauerhaft, Abfrage ohne Audio | **BEHOBEN** | <ul><li>`render.rs:1647-1649` mit `wants_overlay`; `listening` prüft `widget_audio`.</li><li>Service-Test: `widget_audio = false` und `audio_problem`.</li><li>Hinweis im Editor (`widget_editor.rs:282-289`).</li><li>Mein Test `ok_the_overlay_follows_the_widget_state`.</li></ul> |
| P9-N5: Linie ohne Audio, Zeitlupe | **BEHOBEN** | <ul><li>`emitting = loud \|\| (emitting && silent_for < timeout)` (`trace.rs:414`).</li><li>Teilschritte von 50 ms, `MAX_STEP` 2 s.</li><li>Mein Test `ok_the_stop_is_exact_at_every_frame_rate`: 8 Bildraten × 4 Timeouts. Der Zustand wechselt innerhalb eines Frames; der letzte Punkt liegt höchstens einen Teilschritt vor dem Timeout.</li></ul> |
| P9-N6: Fehlerpfad lässt den Blend-Zustand stehen | **BEHOBEN** (gelesen) | <ul><li>Der Guard `RestoreStates` (`gpu.rs:344-357`) wird vor der Schleife angelegt (`:1140`).</li><li>Er setzt Blend, Rasterizer (damit auch den Scissor-Test) und SRV 0 zurück.</li><li>Unter Windows nicht ausgeführt.</li></ul> |
| P9-N7: Onsets statt Beats, Doku | **BEHOBEN**, mit neuem Zielkonflikt | <ul><li>Off-Beat-Hi-Hats: 0 statt 9.3 Fehlbeats pro 10 s.</li><li>Sprache 2.1–2.4 statt 3.4–3.6 pro s.</li><li>Die Doku zu Gate-Zeit, Seitenwechsel, Coverage und Abtastung ist ergänzt.</li><li>Die Kosten auf der anderen Seite: P9v2-N1.</li><li>Der Bedienhinweis (Vorschau und Schieberegler bei der Standardgröße nicht zugleich sichtbar) ist laut Diff unverändert; ich habe ihn nicht erneut unter Xvfb geprüft.</li></ul> |

## Neue Befunde

### P9v2-N1 (Niedrig, gemessen): Verdeckte Kicks, Off-Beat-Einrasten und Claps ohne Bass

**Ursache** (`crates/fx/src/audio/onset.rs`):

- **Bassanstieg Pflicht:** `:125` verlangt `low >= MIN_LOW_RISE` (`:51`), also 3 dB jenseits
  der Totzone von 5 dB. Eine Kick unter einem gehaltenen Bass hebt die tiefen Bänder kaum. Bei
  gleichem Pegel schwanken sie je nach Phasenlage nur um wenige dB.
- **Refraktärzeit:** Sie gilt nach jedem Beat (`:55-57`, `:124`). Eine Kick braucht dann das
  1.5-Fache des vorigen Onsets.
  - Ist einmal der Off-Beat-Bass angenommen, landet jede Kick in dessen Refraktärzeit. Der Puls
    bleibt auf dem Off-Beat.
  - Die Ausnahme `on_tempo` (`:121-123`) gilt für jede Periode, auch für 0.22 s. Sind zwei
    Onsets im Achtelabstand einmal angenommen, rastet sie auf doppeltes Tempo ein: Trance bei
    −9 dB ergibt 3.2 Beats/s.
- **Antizipation:** Ein Vorschlag weniger als 0.32 s vor der Eins verschluckt die Eins. Im Trap
  werden so 67 % der 808 gefunden.
- **Claps:** Ein Clap ohne Anteil unter 260 Hz kann nie ein Beat sein. Der Backbeat im Trap pulst
  nicht.
- **Leise Passagen** (nicht neu): `MIN_RISE = 0.5` ist absolut (30 dB Summenanstieg). Bei −30 dB
  werden 41 % gefunden, bei −35 dB 7 %; vorher waren es bei −35 dB 3 %.

**Messung:** siehe die Tabelle in der Zusammenfassung (`info_beat_detection_by_style`).

**Doku** (`docs/wallpapers.md:744-746`, `onset.rs:20-22`): Sie nennt nur eine Kick „far below …
(about 12 dB)“. Off-Beat-Bass, Antizipationen, Claps und leise Passagen fehlen.

**Vorschlag, als Prototyp gemessen** (drei kleine Änderungen in `push`, mit dem Ergebnis in der
Spalte „Vorschlag“ der Tabelle):

```rust
let near = |m: f32| (self.since - m * self.period).abs() <= TEMPO_TOLERANCE * self.period;
// B: a beat period, not eighth notes (at most about 220 BPM)
let beat_period = self.period >= 0.27;
let on_tempo = beat_period && self.since >= MIN_INTERVAL && near(1.0);
// A: on the beat grid the low bands need not rise
let on_grid = beat_period && self.since >= MIN_INTERVAL && (near(1.0) || near(2.0));
// ... `free` as before, with this on_tempo ...
let onset = found.is_none() && self.candidate.is_none() && flux > threshold;
if onset && (low >= MIN_LOW_RISE || on_grid) && free {
    self.candidate = Some(flux);
    if !(self.period > 0.0 && near(2.0)) {
        self.period = if self.since < 2.0 { self.since } else { 0.0 };
    }
    self.since = 0.0;
} else if onset && low >= MIN_LOW_RISE && self.since >= MIN_INTERVAL && flux > self.last {
    // C: a stronger onset soon after the last beat: no pulse, but the beat moves here
    self.since = 0.0;
    self.last = flux;
}
```

Wirkung der drei Teile:

- **A** holt verdeckte Kicks über das Taktraster zurück:
  - der Mix des Projekts 36 → 68 %;
  - gehaltener Bass 41–69 → 59–79 %;
  - jeweils ohne Fehlbeat.
- **B** verhindert das Einrasten auf Achtel (Trance bei −9 dB: 3.2 → 1.9 Beats/s).
- **C** verschiebt die Phase zur stärkeren Kick. Das hilft nur, wenn die Kick klar stärker ist.

Mit dem Prototyp bleiben grün:

- die 18 Audio-Unit-Tests;
- `p9_n7_beats_need_the_bass`, `ok_kicks_in_a_balanced_mix_are_found` und
  `ok_slow_swells_make_no_beats`.

Sprache bleibt bei 2.1–2.3 Pulsen pro Sekunde, ein Klangteppich ohne Schläge bei 0.14 pro
Sekunde.

Offen bleiben bei diesem Vorschlag:

- **Claps ohne Bassanteil.** Denkbar wäre, Onsets ohne Bassanstieg genau auf dem Raster
  zuzulassen, wenn das Raster stabil ist. Das ist mit A teilweise erfüllt.
- **Leise Passagen.** `MIN_RISE` sollte relativ zum laufenden Pegel bzw. zu `peak` sein statt
  absolut.

Eine zweite, verworfene Variante habe ich ebenfalls geprüft: eine kleinere Totzone für die
Bassbänder (0.03). Sie bringt verdeckte Kicks nur auf 55 %. Dafür erzeugt sie Rausch-Beats, und
`steady_noise_and_silence_make_no_beats` wird rot.

**Bewertung:** Niedrig. Der Zielkonflikt ist insgesamt richtig gewählt. Die verdeckten Kicks und
das Einrasten betreffen aber verbreitete Stile und gehören wenigstens in die Doku.

### P9v2-N2 (Niedrig, gemessen): Grobe Abtastung kappt die Zacken langsamer Linien

- **Ursache:** Das Intervall wächst mit der Lebensdauer (`trace.rs:169-173`). Die Spur tastet
  die Auslenkung punktweise ab. Die R-Zacke ist nur 29 ms breit (0.08 × 0.36 s).
- **Messung** (`info_spike_heights_of_slow_lines`, volle Stärke, 1.0 = geplante Höhe):

  | Fall | Intervall | Zackenhöhe |
  |---|---|---|
  | Querformat, Standard 0.2 | 5 ms | 0.92–0.98 |
  | Querformat, 0.02 | 10 ms | 0.85–0.98 |
  | Hochformat, 0.02, Punkt oben (Untergrenze des Schiebereglers) | 11.4 ms | 0.76–1.00 |
  | Querformat, 0.01, Punkt bei x = 1.5 | 19 ms | 0.62–1.00 |
  | Hochformat, 0.01, Punkt bei (1.5, 1.5), 120° | 38.9 ms | **0.31–0.99**, Mittel 0.67 |

  Mit dem Schieberegler erreichbare Werte ändern sich kaum (vorher bei 10 ms: 0.77–1.00). Die
  Extremfälle sind nur über die Datei erreichbar.
- **Doku** (`docs/wallpapers.md:702-704`):
  - „10 to 13 ms on a landscape monitor“ gilt nur für einen Punkt im Monitor; außerhalb sind es
    19–22 ms.
  - „a spike may look a little lower“ untertreibt: bis auf ein Drittel.
- **Korrektur:** Bei jedem Puls einen zusätzlichen Punkt genau auf die R-Spitze legen
  (`Start + 0.14 × PULSE_SECONDS`). Das macht die Zacken bei jeder Abtastung exakt. Sonst die
  Doku anpassen.

### P9v2-N3 (Niedrig, Code/Doku): Die Vorschau ignoriert die DPI des Monitors (Rest von P9-N2)

- **Ursache:** `widget_editor.rs:416-424` skaliert Dicke, Glow und Punkt nur mit dem Zoom
  `k = Vorschaubreite / Monitorbreite`. Die Monitorbreite ist in physischen Pixeln.
- **Renderer:** Er multipliziert zusätzlich mit der DPI-Skalierung.
- **Folge:** Auf einem 200-%-Monitor zeigt die Vorschau Linie, Glow und Punkt relativ zum Monitor
  halb so groß wie das Wallpaper. Das ist dieselbe Abweichung, die P9-N2 für die Vorschau nannte.
- **Lösung:** `MonitorSnapshot` hat `dpi` (`crates/core/src/snapshot.rs:78`). `k × dpi / 96`
  wäre die Lösung.
- **Doku:** `docs/settings.md:165-166` und `docs/wallpapers.md:758` („the same in the preview“)
  versprechen Gleichheit.

### P9v2-N4 (Niedrig, Doku): Kleinigkeiten

- **Bassbänder:** `onset.rs:5`, `:45` und `docs/wallpapers.md:734` nennen „40–253 Hz“. Die
  Bandgrenze ist `band_edge(5)` = 260 Hz; `analysis.rs:40` sagt ebenfalls 40–260 Hz.
- **Fallback ohne `ClearView`:** Ohne D3D11.1 wird weiter die ganze Coverage-Textur gelöscht.
  Die Doku sagt nur „Only the rectangle … is cleared“.

## Priorisierte Korrekturliste

1. **P9v2-N1:**
   - Auf dem Taktraster den Bassanstieg nicht verlangen (A).
   - Die Tempo-Ausnahme auf Perioden ab etwa 0.27 s beschränken (B).
   - Optional die Phase auf den stärkeren Onset verschieben (C).
   - Dazu Onset-Tests mit gehaltenem Bass, Off-Beat-Bass und leiser Passage.
   - Die Doku um Off-Beat-Bass, Antizipationen, Claps und leise Passagen ergänzen und die
     Pegelangabe korrigieren.
2. **P9v2-N2:** Einen Punkt auf die R-Spitze legen oder die Doku korrigieren.
3. **P9v2-N3:** Die Vorschau mit `dpi / 96` skalieren; die Doku bleibt dann richtig.
4. **P9v2-N4:** Die Doku-Kleinigkeiten.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only dev` (bereits auf `e7dbe08`). Eigenes `target`, am Ende
  gelöscht.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-fx -p tessera-settings --all-targets -- -D warnings`:
    sauber.
- **Tests:** `cargo test -p tessera-fx -p tessera-config -p tessera-settings` ist grün:
  - config 197 + 104 Integrationstests;
  - fx 182 + 29 (darunter `review_p9a1` mit 19);
  - settings 151 + 51.
- **Eigene Tests** (`review-tests/phase-9-attempt-2.rs`, vorübergehend als
  `crates/fx/tests/review_p9a2.rs`):
  - 4 `ok_*` und 3 `info_*` grün;
  - die Datei ist mit `rustfmt` formatiert und clippy-sauber.
- **Vergleich und Prototypen** (jeweils vorübergehend):
  - `crates/fx/src/audio/onset.rs` durch den Stand von `a6930f7^` ersetzt, für den Vergleich in
    der Tabelle;
  - zwei Prototypen des Vorschlags, jeweils mit den Audio-Unit-Tests und den Onset-Tests aus
    `review_p9a1`.

  Danach wurde die Datei wiederhergestellt. `git status` zeigt nur meine Testdatei.
- **Code-Lektüre des Diffs `a6930f7`:**
  - `trace.rs`: Intervall, Teilschritte, Stopp-Uhr, Glow-Formel;
  - `widgets.rs`: `push_merged`, `wants_overlay`, Bounds;
  - `gpu.rs`: Guard, `ClearView` mit Feature-Prüfung, Scissor; die Composite-Shader lesen bei
    `pos − origin`;
  - `render.rs`: Overlay-Entscheidung vor dem Programmwechsel, `sync` davor;
  - `onset.rs`, `plan.rs`, `service.rs`, `widget_editor.rs`;
  - `docs/wallpapers.md`, `docs/settings.md`.
- **Nicht durchgeführt:**
  - Ausführung unter Windows (D3D11-Pfad mit `ClearView`, Scissor und Guard, echtes
    Loopback-Audio, GPU-Last);
  - Beat-Erkennung mit echter Musik;
  - erneute GUI-Prüfung unter Xvfb (am Layout hat sich laut Diff nichts geändert).

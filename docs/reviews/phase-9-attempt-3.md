# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 3)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurden die Korrekturen nach Versuch 2. Stand: `a80ec55` auf `dev` mit dem
Korrektur-Commit `bf53964`. Kriterien und Gewichte sind die aus Versuch 2. Am Produktcode habe
ich nichts geändert. Meine Tests liegen in `review-tests/phase-9-attempt-3.rs`.

**Ergebnis:** Alle vier Befunde aus Versuch 2 sind bearbeitet. P9v2-N2, N3 und N4 sind
vollständig behoben. P9v2-N1 ist umgesetzt wie vorgeschlagen (A, B, C) und bringt die
versprochenen Gewinne. Das Taktraster hat aber eine Nebenwirkung, die die Projekt-Messungen
nicht abdecken: Bei 90–108 BPM und nach einem Tempowechsel pulsen wieder Hi-Hats (P9v3-N1,
Mittel). Dazu kommen zwei niedrige Befunde.

**Was gut gelungen ist:**

- **Alle Zahlen des Commits sind nachgemessen** (`review_p9a1`, `review_p9a2`, aktueller Code).
  Sie stimmen exakt:

  | Stück | Ergebnis |
  |---|---|
  | Gehaltener Bass, Kick 0 / −3 dB | 79 / 79 % |
  | Gehaltener Bass, Kick −6 dB | 69 % |
  | Gehaltener Bass, Kick −9 / −12 dB | 59 / 59 % |
  | Mit Sidechain, Kick −6 dB | 79 % |
  | Mix des Projekts „quiet kick“ | 64 % |
  | Trance 138, Off-Beat-Bass −4 dB / −9 dB | 0 % (2.36/s) / 56 % (1.93/s) |
  | Drum and Bass | 98 % |
  | Rock 120 | 80 %, genau jede Viertel |
  | Boom Bap | 100 % |
  | Trap, 808 / Claps | 67 / 0 % |
  | Leise Passagen (−20 / −30 / −35 dB) | 83 / 41 / 7 % |
  | Sprache, tief / hoch | 2.14 / 2.21 pro s |
  | Leise Sprache | 0.8 pro s |
  | Podcast | 45 %, 7.9 extra |

  In allen Fällen des Projekts gibt es 0 Fehlbeats.
- **Zacken exakt (P9v2-N2).** Mein Test prüft 1344 Linien:
  - 6 Monitorformate, auch gedrehtes 21:9 und 32:9;
  - Geschwindigkeiten 0.01 bis 2;
  - 7 Richtungen und 4 Punktpositionen, auch außerhalb;
  - 2 und 4 Beats pro Sekunde.

  Jede Zacke erreicht 1.000. Bis 3.7 Beats/s läuft keine Linie im Bild aus. Weil eine Ecke den
  nächsten regulären Punkt ersetzt, ist die Lücke danach größer:
  - langsame Linien: bis 3.7 reguläre Abstände, also unter 4 px;
  - `speed` 2: knapp 2 Abstände, also 16 statt 8 px.

  Diese Lücken liegen im geraden Stück nach einer Ecke und sind unsichtbar.
- **Das Raster driftet nicht.** Ich habe 60 s House mit gehaltenem Bass bei −6 dB gemessen:
  74 / 69 / 71 % gefunden (vorher 47 / 36 / 45 %). Die Verzögerung hinter der Kick bleibt bei
  45–47 ms.
- **Pausen, Fills und Halbtempo machen keine Bursts und keine Fehlbeats.**
  - In einer Pause von 4 s ohne Kick pulsen die Claps auf 2 und 4 und die Basswechsel auf der
    Eins weiter, kein Hi-Hat.
  - Nach der Pause werden 82 % der Kicks gefunden (vorher 76 %).
  - Der Basswechsel eine Achtel vor der Eins nimmt keinen Puls.
- **Die Vorschau (P9v2-N3)** rechnet `Zoom × Monitor-DPI` (`widget_editor.rs:423`). Die DPI ist
  wie im Renderer auf 0.5–4 begrenzt (`:178`, `widgets.rs:302`). Der Fall ohne Window Manager ist
  getestet.
- **Prüfungen grün:**
  - fmt;
  - Clippy auf Linux und für `x86_64-pc-windows-gnu`;
  - alle Tests von config, fx und settings.

**Urteil zum Wunsch „Punkt im Takt wie ein Herzmonitor“ und zu den dokumentierten Grenzen:**

- **Trance mit Off-Beat-Bass.** Die Linie pulst im richtigen Tempo, nur eine halbe Zählzeit
  versetzt. Für den Eindruck eines Herzmonitors im Takt ist das vertretbar.
- **Trap.** Die Linie folgt den 808 (zwei Drittel), nur die Claps fehlen. Das ist ebenfalls
  vertretbar und richtig dokumentiert.
- **Ein Band-Schalter hilft nicht.** Gemessen ist der Prototyp „Beats ohne Bass-Bedingung“
  (`MIN_LOW_RISE = 0`):
  - Die Trap-Claps bleiben bei 0 %, weil die Refraktärzeit nach der 808 sie sperrt (0.21 s
    davor).
  - Die Fehlbeats steigen: gehaltener Bass 0 → 3.6–7.1 pro 10 s, Trap 0 → 4.3, Podcast 7.9 →
    20, Sprache 2.1 → 2.4–2.6 pro s.

  Davon rate ich ab.
- **Passende, billige Abhilfe.** Ein Hinweis in der Doku und im Editor: Für Musik, bei der die
  Pulse nicht passen (Trap, Trance mit Off-Beat-Bass), gibt es `mode = "level"`. Das kostet keinen
  Code. Die Schwelle `sensitivity` filtert nur nach Stärke und ändert an diesen Fällen nichts.

**Was gefunden wurde:** ein mittlerer und zwei niedrige Befunde.

- **P9v3-N1 (Mittel):** Das Raster lässt Hi-Hats pulsen.
  - Bei 90–108 BPM gilt die Achtel als Beat-Periode.
  - Nach einem Tempowechsel bleibt das alte Raster stehen.
  - Im Trap kommt ein Hi-Hat eine Sechzehntel vor der 808.

  Das widerspricht „no new extra beats, hi-hats still 0“ und der Doku.
- **P9v3-N2 (Niedrig):** Die Ecken-Punkte können den Ring überlaufen lassen, wenn sie häufiger
  sind als die regulären Punkte. Die Doku-Angabe „40 ms“ gilt nur für 16:9 hochkant.
- **P9v3-N3 (Niedrig, Doku):** Die Zahlen zum gehaltenen Bass gelten nur mit Claps auf 2 und 4.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.5 | **Behoben:** <ul><li>P9v2-N2: Zacken exakt in 1344 Linien.</li><li>P9v2-N3: die Vorschau-DPI wie im Renderer.</li><li>Alle Projektzahlen nachgemessen.</li><li>Raster ohne Drift, ohne Bursts in Pausen, Fills und Halbtempo.</li></ul> **Abzüge:** <ul><li>P9v3-N1: Hi-Hat-Pulse bei 90–108 BPM (1.1–5.0 pro 10 s), nach Tempowechseln und im Trap, dort auch Bursts.</li><li>P9v3-N2: Ringüberlauf, wenn die Ecken häufiger sind als die regulären Punkte; nur theoretisch erreichbar.</li><li>D3D11-Pfad weiter nicht unter Windows ausgeführt.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.7 | **Gewonnen:** <ul><li>Verdeckte Kicks: House −6 dB 47 → 74 %.</li><li>Nach Tempowechseln (12–20 s, 0 dB) 38–56 → 62–75 %.</li><li>In Pausen pulsen Claps im Takt.</li><li>Trance −9 dB 38 → 56 % bei 1.9 statt 3.2 Beats/s.</li></ul> **Abzug:** <ul><li>Off-Beat-Pulse bei verbreiteten Pop- und Hip-Hop-Tempi (P9v3-N1).</li></ul> Trance −4 dB und die Trap-Claps sind dokumentierte, vertretbare Grenzen. |
| Testqualität & Abdeckung | 15 % | 8.7 | **Neu:** <ul><li>`p9v2_n1_*`: gehaltener Bass, Achtel, klare Muster, Sprache, Klangteppich.</li><li>`p9v2_n2_spikes_keep_their_height`.</li><li>`coarse_sampling_keeps_the_spikes`.</li><li>`the_preview_uses_the_monitor_size_and_dpi`.</li><li>Review-Tests aus Versuch 2 übernommen.</li></ul> **Lücken:** <ul><li>Kein Onset-Test unter 120 BPM mit Achtel-Hi-Hats.</li><li>Keiner mit Tempowechsel oder synkopiertem Muster.</li><li>Kein Spur-Test mit mehr als 2 Beats/s.</li></ul> |
| Performance / geringe Last | 10 % | 9.2 | <ul><li>`next_corner` kostet pro Punkt höchstens 8 × 4 Vergleiche.</li><li>Sonst unverändert gegenüber Versuch 2.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>Klare, kommentierte Regeln (`steady`, `skipped`, C).</li><li>`PULSE_KEYS` geteilt zwischen Form und Abtastung.</li><li>`monitor_geometry` plattformunabhängig und getestet.</li></ul> **Kleinigkeiten:** <ul><li>„the ring budget holds“ (`trace.rs:428-430`) gilt nicht bedingungslos.</li><li>„shorter ones are eighth notes“ (`onset.rs:68`) gilt erst ab 111 BPM.</li><li>C setzt `last` auf den Fluss des ersten Hops statt auf die Spitze (`onset.rs:160`).</li></ul> |
| Dokumentation | 10 % | 8.6 | <ul><li>Neue Liste „works well / less well“ mit Zahlen, die sich nachmessen lassen.</li><li>Abtastung, `ClearView`-Fallback, 40–260 Hz und Vorschau-DPI korrigiert.</li></ul> **Ungenau:** <ul><li>„do not double the pulses“ und „shorter intervals are eighth notes“ (P9v3-N1).</li><li>Die Zahlen zum gehaltenen Bass gelten nur mit Claps (P9v3-N3).</li><li>„40 ms“ statt bis 70 ms (P9v3-N2).</li></ul> |

**Rechnung:**
0.35 × 8.5 + 0.20 × 8.7 + 0.15 × 8.7 + 0.10 × 9.2 + 0.10 × 8.8 + 0.10 × 8.6
= 2.975 + 1.740 + 1.305 + 0.920 + 0.880 + 0.860 = **8.680 ≈ 8.7**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P9v2-N1: verdeckte Kicks, Off-Beat-Einrasten, Claps | **BEHOBEN** (umgesetzt wie vorgeschlagen), mit neuer Nebenwirkung P9v3-N1 | <ul><li>Umsetzung in `onset.rs:134-165`:<ul><li>A mit Bestätigung des Rasters (`steady`);</li><li>B: `MIN_BEAT_PERIOD` 0.27 s;</li><li>C;</li><li>bis zu drei verpasste Schläge.</li></ul></li><li>Alle Zahlen des Commits nachgemessen (Tabelle oben).</li><li>Meine harten Fälle, je vorher (`bf53964^`) → jetzt, Kick 0 / −6 dB:<ul><li>Pause: 76 → 82 % / 47 → 71 %;</li><li>Fills: 63 → 76 % / 45 → 58 %;</li><li>60 s: 47 → 74 %;</li><li>nach 128 → 174 BPM: 52 → 74 % / 30 → 65 %.</li></ul></li><li>Die Doku nennt jetzt Off-Beat-Bass, Antizipation, Claps, leise Passagen und Sprache.</li><li>Trance −4 dB und die Trap-Claps bleiben; beides ist dokumentiert und aus meiner Sicht vertretbar (siehe Zusammenfassung).</li></ul> |
| P9v2-N2: grobe Abtastung kappt die Zacken | **BEHOBEN** | <ul><li>`trace.rs:428-446`, `:462-470`: Jede Ecke (Senke, Spitze, Überschwinger, Ende) bekommt einen Punkt anstelle des nächsten regulären.</li><li>Mein Test `info_ring_budget_with_corner_samples` (1344 Linien): Zacken 1.000–1.000; bis 3.7 Beats/s läuft keine Linie im Bild aus.</li><li>Die Doku nennt 10–13 / 22 ms richtig.</li><li>Rest: P9v3-N2.</li></ul> |
| P9v2-N3: Vorschau ohne Monitor-DPI | **BEHOBEN** | <ul><li>`widget_editor.rs:172-180`, `:423-446`: Dicke, Glow und Punkt mit `k × dpi/96`, begrenzt auf 0.5–4 wie `widgets.rs:302`.</li><li>Test `the_preview_uses_the_monitor_size_and_dpi` mit 200 %, 125 %, ohne DPI, begrenzt und ohne Window Manager.</li><li>`docs/settings.md:165-168` und `docs/wallpapers.md:786-788` stimmen.</li></ul> |
| P9v2-N4: Doku-Kleinigkeiten | **BEHOBEN** | <ul><li>40–260 Hz in `onset.rs:5`, `:50` und `wallpapers.md:737`.</li><li>Kein „253“ mehr außerhalb der Berichte.</li><li>Der `ClearView`-Fallback ist dokumentiert (`wallpapers.md:783-785`).</li></ul> |

## Neue Befunde

### P9v3-N1 (Mittel, gemessen): Das Raster lässt Hi-Hats pulsen (90–108 BPM, nach Tempowechseln, Trap)

**Ursache** (`crates/fx/src/audio/onset.rs`):

- **Die Achtel gilt als Periode.** `MIN_BEAT_PERIOD` = 0.27 s (`:69`, `:137`) schließt Achtel nur
  ab 111 BPM aus. Bei 90–108 BPM dauert eine Achtel 0.28–0.33 s und gilt als Beat-Periode.
- **Wie die Achtel-Periode entsteht.** Zwei Beats im Achtelabstand setzen sie (`:152-154`), zum
  Beispiel:
  - eine Kick auf dem „und“, die per 1.5-fach-Regel angenommen wird;
  - ein Hi-Hat-Beat, dem eine Kick eine Achtel später folgt.
- **Bestätigung.** Ein Onset auf dem Raster bestätigt es (`:162-164`).
- **Folge.** Danach pulst jedes Onset auf dem Raster ohne Bassanstieg (`:148`), also auch das
  Off-Beat-Hi-Hat. Vor `bf53964` konnte ein Hi-Hat nie ein Beat sein.
- **Tempowechsel.** Danach gilt das alte Raster noch bis zu vier Perioden lang und lässt Hi-Hats
  des neuen Tempos zu, die zufällig darauf fallen.

**Messung:** `info_eighth_note_grid_at_slow_tempos`, `info_the_beat_grid_in_hard_cases` und
`bug_p9v3_n1_hats_on_the_grid_pulse_at_slow_tempos`. Gemessen ab Sekunde 2 von 20. Haupttreffer
sind Kick und Snare; Hi-Hats und Bassnoten daneben zählen als Fehlbeat.

| Stück | vorher (`bf53964^`) | jetzt |
|---|---|---|
| Pop 90 BPM, Achtel-Hi-Hats, gehaltener Bass | 91 %, 0 extra | 91 %, **3.3 extra/10 s** |
| Pop 100 BPM, dasselbe | 72 %, 0 | 89 %, **2.8** |
| Pop 108 BPM, dasselbe | 75 %, 0 | 85 %, **1.1** |
| Pop 100 / 108 BPM, Bass in Achteln | 86 / 80 %, 0 | 94 / 90 %, **5.0 / 2.8** |
| Pop 120 BPM (beide Varianten) | 82–84 %, 0 | 80–82 %, 0 |
| Schnitt 128 → 100 BPM, die ersten 2 s / danach (0 dB) | 0 / 0 extra | **10.0 / 2.5 extra** |
| Schnitt 100 → 128 BPM, die ersten 2 s | 0 | **5.0** |
| Schnitt 128 → 174 BPM, −6 dB, die ersten 2 s | 0 | **5.0 extra, 5.0 Bursts** |
| Trap 140 mit Sechzehntel-Hi-Hats | 68 %, 0 | 68 %, **1.7 extra, 1.7 Bursts** |
| Dembow 95 | 0.6 extra | **2.2** |
| Breakbeat 128 mit punktierter Kick | 0 extra | **0.6–1.1** |

- **Pop.** Die Fehlbeats liegen auf einem Off-Beat-Hi-Hat, etwa einmal pro Takt (Pop 100:
  5.15, 7.56, 9.95, 12.36 s). Bei 90–110 BPM, dem häufigsten Tempo von Pop und Hip-Hop, stolpert
  der Puls also einmal pro Takt.
- **Trap.** Der Burst ist ein Hi-Hat-Puls und eine Sechzehntel (0.11 s) später die 808 (z. B.
  8.30 s und 8.41 s).
- **Nicht neu.** Die übrigen Bursts im Breakbeat (Kick auf dem „a“, Snare 0.12 s später) gab es
  schon vorher (1.5-fach-Regel).

**Doku:**

- `docs/wallpapers.md:739-740`: „Off-beat hi-hats therefore do not double the pulses.“
- `docs/wallpapers.md:741-742`: „shorter intervals are eighth notes“.
- Commit `bf53964`: „no new extra beats, hi-hats still 0“.

Alle drei gelten nur ab etwa 112 BPM.

**Zwei billige Korrekturen, als Prototyp gemessen.** Jeweils bleiben die 21 Audio-Unit-Tests und
`p9v2_n1_*` grün.

- **(a) Die 1.5-fach-Regel setzt keine Periode.** Ein Beat, der nur wegen seiner Stärke vor der
  Refraktärzeit kommt (`since < REFRACTORY && !on_tempo`), setzt die Periode auf 0, statt auf
  `since`.
  - **Besser:** Pop 100 und 108 mit gehaltenem Bass 0 extra; Pop 108 mit Achtel-Bass 0; nach
    128 → 100 0 extra.
  - **Unverändert:** gehaltener Bass 79 / 69 / 59 %; 60 s 74 / 69 / 71 %; Pause, Fills und
    Halbtempo.
  - **Bleibt:** Pop 90 (3.3); Achtel-Bass bei 90 / 100 BPM (5.6 / 3.3); Trap 1.7 extra und 1.7
    Bursts; Dembow 2.2; je ein Fehlbeat in den ersten 2 s nach einem Schnitt.
- **(b) Zusätzlich gilt die Raster-Ausnahme nur für Onsets ab der Hälfte des letzten Beats**
  (`flux >= 0.5 × last`).
  - **Besser:** Pop 90, 100 und 108 mit gehaltenem Bass alle 0; Trap 0.6 extra und 0.6 Bursts;
    Dembow 0.6; Breakbeat 0; keine Bursts nach Schnitten.
  - **Kosten:** Der Langlauf bei −6 dB fällt von 74 auf 61 %. Im Halbtempo pulsen die Claps
    nicht mehr. Der Achtel-Bass bei 90 und 100 BPM bleibt.

**Empfehlung:**

- (a) übernehmen.
- Danach die Doku auf „ab etwa 110 BPM“ einschränken und den Rest nennen.
- Den Test `bug_p9v3_n1_*` (Pop 90–108, Schnitt auf 100 BPM, Trap) in die Suite übernehmen,
  mit den Grenzen, die man nach der Korrektur erreicht.

**Bewertung:** Mittel. Teilweise kehrt das zurück, was P9-N7 behoben hatte: Off-Beat-Hi-Hats
pulsen, wenn auch nur etwa einmal pro Takt statt bei jedem Hi-Hat. Das betrifft ein verbreitetes
Tempo, und Commit und Doku sagen das Gegenteil. Nicht höher bewertet, weil in denselben Stücken
deutlich mehr Schläge pulsen (Pop 100: 72 → 89 %), Bursts selten sind und (a) die häufigsten Fälle
ohne Verlust behebt.

### P9v3-N2 (Niedrig, gemessen): Ecken-Punkte können den Ring überlaufen lassen

**Ursache** (`crates/config/src/trace.rs`):

- Jeder Punkt schiebt `next_sample` um ein Intervall weiter (`:445`), auch ein Ecken-Punkt
  (`:433`).
- Solange die Ecken seltener sind als die regulären Punkte, ersetzen sie diese. Die Zusage „the
  ring budget holds“ (`:428-430`) stimmt dann.
- Kommen mehr als `1 / Intervall` Ecken pro Sekunde (4 pro Beat), gibt es so viele Punkte wie
  Ecken. Der Ring läuft über, und die ältesten sichtbaren Punkte fallen weg. Genau das hatte P9-N1
  behoben.

**Messung** (`info_corners_outnumber_the_regular_samples`,
`bug_p9v3_n2_corner_samples_overflow_the_ring`):

- **Aufbau:** gedrehter 32:9-Monitor (1440×5120), `speed` 0.01, der Punkt außerhalb oder am
  unteren Rand. Das Intervall beträgt 67–70 ms, also 14.2 reguläre Punkte pro Sekunde.
- **Bei 4 Beats/s:** 16 Ecken pro Sekunde. Alle drei Richtungen laufen über: 8192 Punkte, und
  die Linie endet im Bild.
- **Bei 3.7 Beats/s:** 8192 Punkte, die Linie läuft gerade noch hinaus.
- **Bei 2 und 3 Beats/s:** kein Überlauf.

Der Detektor hält höchstens etwa 3.7 Beats/s durch (Periode ab 0.27 s). Mit echtem Audio ist der
Fall daher kaum erreichbar. Er braucht ohnehin `speed` 0.01 und einen Punkt außerhalb, was nur
über die Datei geht. Die Zusage hängt aber an einer Grenze des Detektors, nicht an der Spur;
`Trace` nimmt jede `AudioInput`.

**Doku** (`docs/wallpapers.md:704-705`): „up to about every 40 ms in the most extreme case (a
portrait monitor …)“. Das gilt für 16:9 hochkant. Gemessen:

- 1440×3440: 49 ms;
- 1440×5120: 70 ms.

**Kosmetisch:** Der Pulsbeginn (`PULSE_KEYS[0]`, `:467`) bekommt keinen Punkt. Bei 70 ms Intervall
beginnt die Senke bis zu 70 ms zu früh. Das ist unsichtbar, unter 1 px.

**Korrektur**, eine von beiden:

- Das Intervall so begrenzen, dass `1 / Intervall` mindestens 4 Ecken × 4 Beats/s erlaubt, und
  den Rest des Budgets darauf abstimmen.
- Bei einem Intervall über etwa 60 ms nur die Spitze als Ecke setzen.

Dazu die Doku-Zahl auf „bis etwa 70 ms auf einem gedrehten 32:9-Monitor“ ändern.

### P9v3-N3 (Niedrig, Doku/gemessen): Die Zahlen zum gehaltenen Bass gelten nur mit Claps auf 2 und 4

**Was die Doku sagt** (`docs/wallpapers.md:758-760`): „79 % …, 69 % …, 59 %“. Gemessen ist das
mit dem House-Stück aus Versuch 2, das Claps auf 2 und 4 hat.

**Wie die Ausnahme wirkt:** Sie lässt ein Onset auf dem Raster ohne Bassanstieg zu. Eine
verdeckte Kick allein ist aber oft gar kein Onset. Das Raster hilft also dort, wo ein Clap, eine
Snare oder ein Hi-Hat mit der Kick zusammenfällt.

**Messung** (House 120, gehaltener Bass, sonst gleich):

| Fall | Kick 0 dB | Kick −6 dB |
|---|---|---|
| Mit Claps, vorher → jetzt | 67 → 75 % | 39 → 58 % |
| Ohne Claps | 50 → **50 %** | 31 → **31 %** |
| Tempo-Rampe 120 → 132 BPM (ohne Claps) | 42 / 53 % (unverändert) | 23–27 % (unverändert) |

**Korrektur:** in einem Satz ergänzen, dass die Zahlen mit Claps gelten. Eine Kick unter
gehaltenem Bass ohne begleitenden Schlag wird weiter in etwa der Hälfte der Fälle oder seltener
gefunden.

## Priorisierte Korrekturliste

1. **P9v3-N1:**
   - Korrektur (a): Ein Beat nur wegen der 1.5-fach-Regel setzt keine Periode.
   - Optional (b) abwägen, mit den gemessenen Kosten.
   - Die Doku bei `wallpapers.md:739-745` korrigieren und die Einschränkung (90–108 BPM, nach
     Tempowechseln, Trap) nennen.
   - Den Test `bug_p9v3_n1_*` mit erreichbaren Grenzen übernehmen.
2. **P9v3-N2:** Die Ecken auf das Budget anrechnen oder bei grobem Intervall nur die Spitze
   setzen; die Doku-Zahl auf 70 ms.
3. **P9v3-N3:** Ein Satz zur Bedingung „mit Claps“.
4. **Optional:** Hinweis auf `mode = "level"` für Trap und Off-Beat-Trance in Doku und Editor.
   Keinen Band-Schalter einbauen (gemessen: hilft den Claps nicht, bringt die Hi-Hats zurück).

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only dev` (bereits auf `a80ec55`). Eigenes `target`, am Ende
  gelöscht.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-fx -p tessera-settings --all-targets -- -D warnings`:
    sauber.
- **Tests:** `cargo test -p tessera-fx -p tessera-config -p tessera-settings` ist grün:
  - config 203 + Integrationstests;
  - fx 182 + `review_p5v2` 10 + `review_p9a1` 19 + `review_p9a2` 11;
  - settings 152 + 51.

  Darunter sind `coarse_sampling_keeps_the_spikes`, `the_preview_uses_the_monitor_size_and_dpi`
  und `p9v2_n1_*`.
- **Eigene Tests** (`review-tests/phase-9-attempt-3.rs`, vorübergehend als
  `crates/fx/tests/review_p9a3.rs`, mit `rustfmt` formatiert und clippy-sauber):
  - grün: `ok_the_grid_survives_breaks_fills_half_time_and_tempo_changes` und
    `ok_the_corner_samples_keep_the_budget_and_the_spikes`;
  - vier `info_*` grün;
  - zwei `bug_*` schlagen erwartungsgemäß fehl (P9v3-N1, P9v3-N2).
- **Vergleich und Prototypen** (jeweils vorübergehend, danach `git checkout`):
  - `onset.rs` durch den Stand von `bf53964^` ersetzt, für die Spalte „vorher“;
  - die Prototypen (a), (a)+(b), (b) allein und `MIN_LOW_RISE = 0`, je mit den Audio-Unit-Tests,
    `review_p9a1`, `review_p9a2` und meinen Tests.

  `git status` zeigt am Ende nur meine Testdatei und diesen Bericht.
- **Code-Lektüre des Diffs `bf53964`:**
  - `onset.rs`: A, B, C, `steady`, `skipped`;
  - `trace.rs`: `PULSE_KEYS`, `next_corner`, Ersatz des regulären Punkts;
  - `widget_editor.rs`: `monitor_geometry`, Skalierung der Vorschau;
  - `docs/wallpapers.md`, `docs/settings.md`;
  - `review_p9a2.rs`: übernommene und neue Tests.
- **Nicht durchgeführt:**
  - Ausführung unter Windows (D3D11-Pfad, echtes Loopback-Audio);
  - Beat-Erkennung mit echter Musik;
  - GUI-Prüfung der Vorschau unter Xvfb (nur Code und Unit-Test).

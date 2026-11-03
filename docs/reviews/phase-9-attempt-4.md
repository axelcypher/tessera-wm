# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 4, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurden die Korrekturen nach Versuch 3. Stand: `7eaee1c` auf `dev` (Merge der Korrekturen)
mit den Commits `f1296bb` (Code und Tests für P9v3-N1/N2) und `08bd6e9` (Doku, Hinweis im
Widget-Editor, CHANGELOG). Kriterien, Gewichte und Messmethodik sind die aus Versuch 3: dieselben
synthetischen Stücke, gemessen ab Sekunde 2 von 20, „gefunden“ = Anteil der Haupttreffer mit
einem Beat 0–100 ms danach, „extra“ = Beats auf keinem zulässigen Treffer pro 10 s, „Bursts“ =
zwei Beats unter 0.2 s Abstand pro 10 s. Am Produktcode habe ich nichts geändert. Meine Tests
liegen in `review-tests/phase-9-attempt-4.rs`.

**Ergebnis:** Alle drei Befunde aus Versuch 3 sind behoben. P9v3-N1 ist innerhalb der
dokumentierten Grenzen behoben: Ab 100 BPM pulst in meinen Stücken kein Hi-Hat mehr, auch mit
anderen Rausch-Seeds und Hi-Hat-Pegeln. Mit menschlichem Timing gilt das ab 104 BPM; bei genau
100 BPM bleiben 0.2–0.7 pro 10 s. Im Trap mit Sechzehntel-Hi-Hats pulst ebenfalls keins mehr. P9v3-N2 ist vollständig behoben: Der Ring hält bei jeder Beat-Rate. P9v3-N3
ist behoben. Regressionen habe ich keine gefunden. Neu sind zwei niedrige Befunde: ein
Rest-Fall im Trap (Triolen-Hi-Hats vor der 808) und ungenaue Doku-Zahlen.

**Was gut gelungen ist:**

- **Alle Zahlen der beiden Commits sind nachgemessen und stimmen exakt** (Tabelle M1). Die 23
  Messungen der Projekt-Suite `review_p9a2` (House, Trance, Drum and Bass, Rock, Boom Bap, Trap,
  leise Passagen, Sprache, Podcast) sind vor und nach `f1296bb` **zeichengleich**.
- **Ursachen sauber getrennt.** Ich habe den Detektor im Test nachgebaut, mit zwei Schaltern:
  Korrektur (a) und `GRID_SNAP`. Mit `NOW` liefert die Kopie bit-genau dieselben Beats wie das
  Produkt; der Test `ok_the_copy_matches_the_product` prüft das an fünf Stücken. Ergebnis
  (Tabelle M2):
  - Die Pop-Änderungen kommen allein von (a).
  - Die Trap-Korrektur kommt allein von `GRID_SNAP`.
  - Sonst ändert keiner der beiden Schalter etwas, auch nicht bei langsamen Tempi.
- **Robust über die Testfälle hinaus** (Tabellen M3, M5):
  - Pop 100–130 BPM mit 4 Seeds × 3 Hi-Hat-Pegeln: 0 extra, 0 Bursts.
  - Mit zurückgelehnter Snare (+15/+30 ms) und mit menschlichem Timing (±10/±20 ms) ab 104 BPM
    0 extra; bei genau 100 BPM bleiben 0.2–0.7 pro 10 s (vorher 1.3–1.5).
  - Trap 120–160 BPM ohne Triolen-Roll: 0 extra bei allen Pegeln.
- **`GRID_SNAP` kostet bei langsamer Musik so gut wie nichts.**
  - Four on the floor 70–95 BPM, Boom Bap 80–100, Halbtempo-Hip-Hop 130–160, je mit gehaltenem
    Bass, Kick 0 und −6 dB: unverändert.
  - Mit ±10/±20 ms menschlichem Timing unverändert, bis auf einen Fall: 80 BPM, ±20 ms, −6 dB,
    60 → 54 %.
- **Ringbudget (P9v3-N2).** 6 Monitorformate, `speed` 0.01 und 0.05, 5 Richtungen, 4
  Punktpositionen, Bildzeiten 1/240 s bis 50 ms und 8 Beat-Muster: höchstens 8181 von 8192
  Punkten, keine Linie im Bild abgeschnitten.
  - Die Muster: alle 0.5 / 0.27 / 0.2 / 0.15 / 0.1 / 0.05 s, Paare im Abstand von 0.12 s und
    zufällig 0.1–0.6 s.
  - Zacken 1.000 bis 10 Beats/s, erst bei 20 Beats/s (überlappende Pulse) 0.964.
  - Die Rechnung im Code geht auf: Eine Ecke wird nur genommen, solange der nächste reguläre
    Punkt höchstens 3 (Spitze: 4) Intervalle später liegt. `next_sample` läuft also höchstens
    5 Intervalle vor, die Reserve von 16 reicht.
- **Laufzeit unverändert gering.** Die alte und die neue Regel kosten im selben Build gleich
  viel: 30–42 ns pro Analyse-Hop von 21.3 ms. Die ganze Analyse braucht 15–18 µs pro
  10-ms-Paket, also unter 0.2 % eines Kerns. Die Schwankung kommt von der Last auf dem Rechner.
- **Die übernommenen Tests haben Zähne.** Mit `onset.rs` aus `f1296bb^` schlagen
  `p9v3_n1_hats_do_not_pulse_on_the_grid` und `p9v3_n1_known_limits_stay_bounded` fehl, wie sie
  sollen.
- **Prüfungen grün:**
  - fmt;
  - Clippy mit Toolchain 1.97.0 (wie die CI);
  - alle Tests von config, fx und settings (settings mit den drei vorgegebenen `--skip`).

**Urteil zur Frage des Auftraggebers: Weicht `known_limits` den Befund auf, sind die Kosten bei
Pop vertretbar?**

- **Keine Aufweichung.**
  - Der Original-Test verlangte 0 extra bei Pop 90, 100 und 108 BPM, nach dem Schnitt auf
    100 BPM und im Trap.
  - Die Fälle, die (a) erreicht, prüft `p9v3_n1_hats_do_not_pulse_on_the_grid` weiter auf
    exakt 0, jetzt auch bei −6 dB und mit Mindestanteilen. Das sind Pop 100/108, der Schnitt ab
    Sekunde 12 und Trap.
  - Pop 90 und die ersten 2 s nach einem Schnitt begrenzt `p9v3_n1_known_limits_stay_bounded`.
    Genau diese Reste hatte Versuch 3 für Korrektur (a) vorhergesagt und so empfohlen („mit den
    Grenzen, die man nach der Korrektur erreicht“).
  - Schwach ist nur die Breite: Unter 100 BPM bewacht der Test ein Tempo mit einem Seed. Die
    Spannweite bei anderen Pegeln ist größer als dokumentiert (P9v4-N2).
- **Die Kosten sind vertretbar.**
  - Bei 100–112 BPM sinkt der gefundene Anteil im Mittel um etwa 7 Punkte, z. B. Pop 100 von
    89 auf 81 % und Pop 108 von 85 auf 78 %.
  - Das ist genau das Niveau von 115–130 BPM (74–83 %), wo die Achtel-Periode nie galt.
  - Die verlorenen Treffer sind strukturell immer dieselben: die Snare auf 4 nach einer Kick
    auf dem „und“ von 3, die stärker ist und deshalb die Refraktärzeit bricht. Die alten
    höheren Anteile hatte die falsche Achtel-Periode gebracht, die zugleich die Hi-Hats pulsen
    ließ.
  - Für den Eindruck eines Herzmonitors stört ein fehlender Schlag weniger als ein Puls auf dem
    Off-Beat-Hi-Hat. So hatten schon Versuch 2 und 3 abgewogen.
  - Gegenüber dem Stand vor dem Raster (`bf53964^`: 72 / 67 / 75 %) bleibt ein Gewinn.
  - Einziger Ausreißer: Pop 100 bei −6 dB mit 69 %. Bei 101–106 BPM sind es 77–82 %.

**Was gefunden wurde:** zwei niedrige Befunde.

- **P9v4-N1 (Niedrig):** Im Trap mit Triolen-Hi-Hat-Roll pulst bei 130 BPM weiter ein Hi-Hat
  kurz vor der 808. Das letzte Roll-Hi-Hat liegt 77 ms vor der Eins, sein Beat 60 ms vor dem
  Raster, also innerhalb von `GRID_SNAP`. Das betrifft 3 von 72 Trap-Varianten und ist keine
  Regression. Der CHANGELOG verallgemeinert.
- **P9v4-N2 (Niedrig, Doku):** Mehrere neue Doku-Zahlen gelten nur für das eine Referenzstück,
  und der Satz „`sensitivity` hilft nicht“ stimmt für langsame Songs mit vielen Hi-Hats nicht.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | **Behoben:** <ul><li>P9v3-N1 ab 100 BPM, über Seeds, Pegel und menschliches Timing (M3, M5).</li><li>Trap mit Sechzehnteln 120–160 BPM (M4).</li><li>Nach Tempowechseln ab Sekunde 2 keine Fehlbeats mehr.</li><li>P9v3-N2 bei jeder Beat-Rate, jedem Format und jeder Bildzeit (M6).</li><li>Keine Regression: 23 Projektmessungen zeichengleich, langsame Tempi unverändert.</li></ul> **Abzüge:** <ul><li>P9v4-N1: Triolen-Roll bei 130 BPM.</li><li>Unter 100 BPM bleibt die dokumentierte Grenze: 2.2–6.1, mit anderen Pegeln bis 9.4 Fehlbeats pro 10 s, davon bei Standard-Empfindlichkeit meist ein Drittel bis die Hälfte sichtbar.</li><li>Ein Schnitt 128 → 174 BPM bei −6 dB gibt einen Doppelpuls.</li><li>D3D11-Pfad weiter nicht unter Windows ausgeführt.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.8 | <ul><li>Der Puls im Takt ist bei den häufigsten Pop- und Hip-Hop-Tempi ab 100 BPM wieder frei von Off-Beat-Pulsen.</li><li>Der Hinweis auf `mode = "level"` steht in Doku und Editor.</li></ul> **Preis:** etwa 7 Punkte weniger Treffer bei 100–112 BPM, zurück auf das Niveau von 115–130 BPM (vertretbar, siehe oben). |
| Testqualität & Abdeckung | 15 % | 8.8 | <ul><li>Bug-Tests aus Versuch 3 übernommen, mit erreichbaren Grenzen; sie scheitern am alten Code.</li><li>Neuer Unit-Test `corner_samples_keep_the_ring_budget_at_any_beat_rate`.</li><li>`p9v3_n2_*` auch bei 6.7 Beats/s.</li></ul> **Lücken:** <ul><li>Je ein Seed und ein Hi-Hat-Pegel.</li><li>Unter 100 BPM nur 90 BPM.</li><li>Kein Triolen-Roll, kein menschliches Timing.</li><li>Der Doppelpuls nach 128 → 174 bei −6 dB ist nicht bewacht.</li></ul> |
| Performance / geringe Last | 10 % | 9.2 | <ul><li>Alte und neue Regel gleich teuer (30–42 ns pro Hop).</li><li>Analyse 15–18 µs pro 10-ms-Paket.</li><li>`next_corner` filtert nur einen Vergleich mehr.</li><li>Ringgröße unverändert.</li></ul> |
| Codequalität | 10 % | 8.9 | <ul><li>Klar benannt: `within`, `snap`, `early`; `free` ist logisch gleich geblieben (De Morgan, bit-genau nachgeprüft).</li><li>`CORNER_LEAD` mit Herleitung der Reserve.</li><li>Die Ungenauigkeiten aus Versuch 3 sind behoben: „the ring budget holds“ gilt jetzt, `MIN_BEAT_PERIOD` „excludes eighth notes only above about 110 BPM“.</li></ul> **Kleinigkeit:** Der Abstand zwischen `GRID_SNAP` (75 ms) und den Kicks unter gehaltenem Bass (bis 64 ms) ist knapp. Das Triolen-Hi-Hat liegt genau dazwischen (P9v4-N1). |
| Dokumentation | 10 % | 8.6 | **Korrigiert:** <ul><li>Gehaltener Bass mit und ohne Claps (P9v3-N3).</li><li>40 / 49 / 70 ms (P9v3-N2).</li><li>Raster-Abschnitt, Grenzen bei langsamem Pop, Tempowechsel.</li><li>Hinweis auf `mode = "level"` in Doku und Editor.</li><li>Sprache 0.7–2.2 pro s.</li></ul> **Ungenau** (P9v4-N2): <ul><li>„1 to 6“, „up to 8“, „up to 3“ gelten nur für das Referenzstück.</li><li>„one extra pulse“ kann ein Doppelpuls sein.</li><li>„`sensitivity` does not help“ stimmt für langsame Songs nicht.</li><li>Der CHANGELOG verallgemeinert die Trap-Korrektur.</li></ul> |

**Rechnung:**
0.35 × 8.9 + 0.20 × 8.8 + 0.15 × 8.8 + 0.10 × 9.2 + 0.10 × 8.9 + 0.10 × 8.6
= 3.115 + 1.760 + 1.320 + 0.920 + 0.890 + 0.860 = **8.865 ≈ 8.9**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P9v3-N1 (Mittel): Hi-Hats pulsen auf dem Raster (90–108 BPM, nach Tempowechseln, Trap) | **BEHOBEN** innerhalb der dokumentierten Grenzen; Rest P9v4-N1 | <ul><li>Korrektur (a), `onset.rs:157-171`: Ein Beat nur über die 1.5-fach-Regel (`early`) setzt die Periode auf 0.</li><li>`GRID_SNAP`, `onset.rs:72-76`, `:155-156`, `:163`: Ein Onset ohne Bassanteil zählt nur bis 75 ms neben dem Raster.</li><li>Gemessen (M1, M2):<ul><li>Pop 100/108: 2.8/1.1 → 0 extra;</li><li>Schnitt 128 → 100 ab Sekunde 12: 2.5 → 0;</li><li>Trap 140: 1.7 extra und 1.7 Bursts → 0.</li></ul></li><li>Über die Testfälle hinaus robust (M3–M5).</li><li>Rest, dokumentiert:<ul><li>unter 100 BPM (M3);</li><li>je ein Fehlbeat in den ersten 2 s nach einem Schnitt;</li><li>Dembow 2.2.</li></ul></li><li>Nicht erreicht: Triolen-Roll bei 130 BPM (P9v4-N1).</li></ul> |
| P9v3-N2 (Niedrig): Ecken-Punkte lassen den Ring überlaufen | **BEHOBEN** | <ul><li>`trace.rs:58-68` (`SAMPLE_RESERVE` 16, `CORNER_LEAD` 3) und `:477-492` (`next_corner` mit Vorlauf-Grenze).</li><li>Höchstens 8181 Punkte bei allen Formaten, Beat-Raten bis 20/s, unregelmäßigen Beats und Bildzeiten von 1/240 s bis 50 ms; keine Linie abgeschnitten (M6).</li><li>Unit-Test `trace.rs:957`, `p9v3_n2_corner_samples_keep_the_ring_budget` (`review_p9a3.rs:782`).</li><li>Doku `wallpapers.md:703-711`: 40 / 49 / 70 ms nachgemessen (39.0 / 49.2 / 68.7–70.5 ms), „ab etwa 3.5 Beats/s“ stimmt rechnerisch (4 Ecken × 3.5 = 14 pro s, 70 ms = 14.3 pro s).</li></ul> |
| P9v3-N3 (Niedrig, Doku): Zahlen zum gehaltenen Bass nur mit Claps | **BEHOBEN** | <ul><li>`wallpapers.md:765-770`: „house at 128 BPM with claps on 2 and 4“, ohne Claps „about half the time or less“.</li><li>Die Zahlen 120 BPM mit Claps 75 / 58 %, ohne 50 / 31 % sind nachgemessen (M4).</li></ul> |
| Optional aus Versuch 3: Hinweis auf `mode = "level"` | **UMGESETZT** | <ul><li>`widget_editor.rs:705-708` („better for music whose pulses do not match the beat (trap, trance with an off-beat bass)“).</li><li>`docs/settings.md:175-176`, `docs/wallpapers.md:797-799`.</li><li>Ein Band-Schalter wurde wie empfohlen nicht eingebaut.</li></ul> |

## Neue Befunde

### P9v4-N1 (Niedrig, gemessen): Triolen-Hi-Hat-Roll im Trap pulst bei 130 BPM vor der 808

**Ursache** (`crates/fx/src/audio/onset.rs:72-76`, `:155-156`, `:163`):

- Ein Triolen-Roll auf Zählzeit 4 setzt sein letztes Hi-Hat ein Sechstel Schlag vor die Eins.
  Bei 130 BPM sind das 77 ms.
- Der Beat des Hi-Hats wird später gemeldet als der der 808. Er liegt deshalb nur etwa 60 ms
  vor dem Raster, innerhalb von `GRID_SNAP` (75 ms).
- Das Raster ist bestätigt, also pulst das Hi-Hat ohne Bassanteil. 0.06–0.15 s später folgt die
  808: ein Doppelpuls.

**Messung** (`info_trap_rolls`, `info_where_the_extra_beats_fall`, `info_variants`,
`bug_p9v4_n1_a_triplet_roll_pulses_before_the_808`):

- **Wo es auftritt:** Trap 120–160 BPM in 5-BPM-Schritten, 4 Hi-Hat-Pegel, mit und ohne Roll,
  das sind 72 Varianten. Betroffen sind nur 130 BPM mit Roll ab Pegel 0.08: 1.7 extra und
  1.7 Bursts pro 10 s.
- **Wo die Fehlbeats liegen:** 3.44, 5.21 und 8.90 s, je 55 ms nach einem Roll-Hi-Hat und
  0.06–0.15 s vor der 808.
- **Keine Regression:** Vor `f1296bb` war es dasselbe (1.7 / 1.7). Die Korrektur erreicht den
  Fall nur nicht.
- **Andere Bursts:** Die Bursts bei 145–160 BPM ohne Fehlbeat sind zwei echte 808-Schläge im
  Abstand von 0.2 s (3.5 und die nächste Eins). Sie sind kein Fehler.

**Doku:**

- `docs/wallpapers.md:777-778` ist genau („the sixteenth hi-hats of the synthetic trap track“).
- `CHANGELOG.md:141-142` verallgemeinert: „in trap a hi-hat no longer pulses right before the
  808“.

**Korrektur**, eine von beiden:

- Im CHANGELOG auf Sechzehntel-Hi-Hats einschränken und Triolen-Rolls als Grenze nennen.
- Oder `GRID_SNAP` auf 60 ms senken. Als Variante gemessen, behebt das den Fall. Kosten in
  meiner Variantentabelle: nur der Schnitt 128 → 64 BPM bei −6 dB, 68 → 64 %. Der Abstand zu den
  Kicks unter gehaltenem Bass (bis 64 ms) wird dann aber noch knapper. Vorher mit menschlichem
  Timing nachmessen.

**Bewertung:** Niedrig. Ein enger Tempobereich, ein bestimmtes Muster, kein Rückschritt, und die
Doku-Seite ist korrekt formuliert.

### P9v4-N2 (Niedrig, Doku, gemessen): Doku-Zahlen gelten nur für das Referenzstück; der Satz zur `sensitivity` stimmt für langsame Songs nicht

| Stelle | Doku | Gemessen |
|---|---|---|
| `wallpapers.md:782-783`, `CHANGELOG.md:146-147`, `onset.rs:32-33` | Pop 75–95 BPM: „1 to 6 extra pulses per 10 s“ | <ul><li>Referenzstück (Seed und Pegel aus Versuch 3): 2.2–6.1.</li><li>4 Seeds × 3 Hi-Hat-Pegel: im Mittel 2.7–5.4, höchstens 9.4 (75 BPM) und 7.8 (80 und 90 BPM).</li><li>70 BPM 5.6; 96–99 BPM 0.6–3.9 (passt zu „from about 100 BPM“).</li></ul> |
| `wallpapers.md:783-784` | Achtel-Bass „up to 8 extra pulses per 10 s“ | 8.9 bei 88 BPM, 8.3 bei 70 und 80 BPM |
| `wallpapers.md:786-787` | Breakbeat „up to 3 times in 10 s two pulses close together“ | 3.3 bei 128 BPM, 4.4 bei 135, 5.0 bei 120 BPM (Kick und Snare, beide Haupttreffer) |
| `wallpapers.md:788-790` | Tempowechsel: „one extra pulse may come in the first two seconds“ | Schnitt 128 → 174 bei −6 dB: Der Fehlbeat (10.91 s, auf einem Hi-Hat) kommt 0.17 s vor der Kick, ein **Doppelpuls**; so schon vor `f1296bb` |
| `wallpapers.md:797-799` | „slow songs with busy hi-hats … A higher or lower `sensitivity` does not help there“ | Die Hi-Hat-Beats sind schwach (Stärke 0.14–0.44). Mit Standard-Empfindlichkeit 0.5 (Mindeststärke 0.25) werden bei 80–98 BPM von 2.2–6.1 Fehlbeats nur 1.1–1.7 pro 10 s gezeichnet (bei 75 BPM alle 3.3); mit 0.3 noch 0–1.7, bei 3–13 Punkten weniger Treffern als mit 0.5 (M7). Für Trap und Off-Beat-Trance stimmt der Satz. |
| `CHANGELOG.md:141-142` | „in trap a hi-hat no longer pulses right before the 808“ | siehe P9v4-N1 |

**Bewertung:** Niedrig. Die Zählungen sind eher vorsichtig, denn die Doku zählt Beats, nicht
gezeichnete Pulse. Falsch ist aber der Rat zur `sensitivity` für langsame Songs.

**Korrektur:**

- Die Spannen als „etwa 2 bis 9, je nach Hi-Hat-Lautstärke“ angeben, oder dazuschreiben, dass
  sie für ein Stück gelten.
- „up to 8“ → „up to 9“, „up to 3“ → „up to 5“.
- Beim Tempowechsel „one extra pulse, possibly right before a beat“.
- Für langsame Songs nennen, dass eine niedrigere `sensitivity` (0.3) die meisten Hi-Hat-Pulse
  ausblendet, auf Kosten einiger Treffer.

### Beobachtung ohne Befund

Die Commit-Angabe „gaps under 4 spacings“ gilt für regelmäßige Beats. Mit unregelmäßigen Beats
werden die Lücken etwas größer (Paare im Abstand von 0.12 s, zufällige Abstände):

| Monitor | Größte Lücke |
|---|---|
| 1080×1920 | 4.0 Abstände |
| 1440×3440 | 4.4 Abstände |
| 1440×5120 | 4.6 Abstände |

Das sind unter 5 px bei `speed` 0.01, unsichtbar.

## Messtabellen

### M1: Angaben der Commits, nachgemessen (vorher = `f1296bb^`, jetzt = `7eaee1c`)

| Stück | vorher | jetzt (gemessen) | Commit |
|---|---|---|---|
| Pop 100 BPM, gehaltener Bass, 0 dB | 89 %, 2.8 extra | 81 %, 0 | 81 %, 0 ✓ |
| Pop 100 BPM, −6 dB | 86 %, 2.8 | 69 %, 0 | 69 %, 0 ✓ |
| Pop 108 BPM, 0 dB | 85 %, 1.1 | 78 %, 0 | 78 %, 0 ✓ |
| Pop 100 / 108, Bass in Achteln | 94 / 90 %, 5.0 / 2.8 | 92 / 80 %, 3.3 / 0 | ✓ |
| Schnitt 128 → 100, erste 2 s / danach | 10.0 / 2.5 extra | 5.0 / 0 | ✓ |
| Trap 140 (Sechzehntel) | 68 %, 1.7 extra, 1.7 Bursts | 68 %, 0, 0 | ✓ |
| Pop 90, Dembow 95 | 91 % 3.3 / 64 % 2.2 | unverändert | ✓ |
| `review_p9a2` (House 79/79/69/59/59 %, Sidechain 79 %, Trance 0/56 %, DnB 98 %, Rock 80 %, Boom Bap 100 %, Trap 67/0 %, leise 83/41/7 %, Sprache 2.14/2.21 pro s, Podcast 45 % 7.9 extra) | – | zeichengleich vorher/jetzt | ✓ |
| 60 s House, −6 dB | 74 / 69 / 71 % | unverändert, Verzögerung 45–47 ms | ✓ |
| Leise Sprache (`review_p9a1`) | – | 0.7 pro s | ✓ |
| Ring, 1440×5120, 0.25 / 0.05 s | – | höchstens 8180 / 8181 Punkte | ✓ |

### M2: Welche Änderung was bewirkt (Kopie des Detektors, bit-genau zum Produkt)

| Stück | alt | nur (a) | jetzt (a + 75 ms) | Snap 60 ms |
|---|---|---|---|---|
| Pop 90, 0 / −6 dB | 91 % 3.3 / 79 % 2.2 | gleich | gleich | gleich |
| Pop 100, 0 / −6 dB | 89 % 2.8 / 86 % 2.8 | 81 % 0 / 69 % 0 | 81 % 0 / 69 % 0 | gleich |
| Pop 104, 0 / −6 dB | 79 % 1.1 / 68 % 1.1 | 82 % 0 / 79 % 0 | 82 % 0 / 79 % 0 | gleich |
| Pop 108, 0 dB | 85 % 1.1 | 78 % 0 | 78 % 0 | gleich |
| Pop 120 | 82 % 0 | gleich | gleich | gleich |
| Trap 130, Sechzehntel | 86 %, 1.1 x, 1.1 b | 1.1 x, 1.1 b | 0 / 0 | 0 / 0 |
| Trap 130, Roll, Pegel 0.1 | 1.7 x, 1.7 b | 1.7 / 1.7 | **1.7 / 1.7** | 0 / 0 |
| Trap 140, Sechzehntel / Roll | 1.7 / 0.6 x | 1.7 / 0.6 | 0 / 0 | 0 / 0 |
| House 128, gehaltener Bass, 0 / −6 / −12 dB | 84 / 74 / 68 % | gleich | gleich | gleich |
| Four on the floor 80 (0 / −6 dB), 90 und 95 (−6 dB), mit Claps | 79 / 67 / 63 / 71 % | gleich | gleich | gleich |
| Boom Bap 90, Halbtempo-Hip-Hop 150 (−6 dB) | 82 / 82 % | gleich | gleich | gleich |
| Dembow 95, Breakbeat 128 | 2.2 x / 0.6 x, 3.3 b | gleich | gleich | gleich |
| Schnitt 128 → 100 (2–20 s) | 74 %, 2.2 x | 76 %, 0.6 | 76 %, 0.6 | gleich |
| Schnitt 128 → 64, −6 dB | 68 % | 68 % | 68 % | 64 % |

### M3: Pop-Tempo-Sweep (gehaltener Bass 0 dB, Referenzstück; dazu 4 Seeds × 3 Hi-Hat-Pegel)

| BPM | vorher: gefunden, extra | jetzt: gefunden, extra | jetzt −6 dB | Achtel-Bass jetzt | 12 Varianten jetzt: Ø / max extra |
|---|---|---|---|---|---|
| 70–95 | identisch mit jetzt | 91–100 %, 2.2–6.1 | 79–100 %, 1.1–5.6 | 100 %, 5.6–8.9 | 2.7–5.4 / 9.4 |
| 96–98 | identisch mit jetzt | 94–100 %, 0.6–3.9 | 81–97 %, 0–3.3 | 100 %, 4.4–7.2 | 1.4–2.8 / 3.9 |
| 99 | 89 %, 3.3 | 78 %, 0.6 | 72 %, 0.6 | 100 %, 4.4 | 1.4 / 2.8 |
| 100 | 89 %, 2.8 | 81 %, 0 | 69 %, 0 | 92 %, 3.3 | 0 / 0 |
| 101–106 | 79–100 %, 1.1–3.9 | 78–85 %, 0 | 77–82 %, 0 | 79–85 %, 0 | 0 / 0 |
| 108–112 | 85–90 %, 1.1–3.3 | 76–83 %, 0 | 75–83 %, 0 | 80–83 %, 0 | 0 / 0 |
| 115–130 | 74–82 %, 0 | 74–82 %, 0 | 78–84 %, 0 | 80–88 %, 0–0.6 | 0 / 0 |

### M4: Weitere Muster (jetzt; wo nicht anders vermerkt, identisch mit vorher)

| Stück | 0 dB | −6 dB |
|---|---|---|
| Boom Bap 80–100 BPM, Swing-Hi-Hats | 86–92 %, 0 extra | 80–86 %, 0 |
| Pop 85–108, Kicks nur auf 1 und 3 | 96–100 %, 0 | 94–100 %, 0 |
| Four on the floor 70–100, mit Claps / ohne | 74–88 % / 48–69 %, 0 | 63–72 % / 26–35 %, 0 |
| Four on the floor 120, mit Claps / ohne | 75 / 50 %, 0 | 58 / 31 %, 0 |
| Halbtempo-Hip-Hop 130–160 (Kick 1, Snare 3) | 88–91 %, 0 | 75–89 %, 0 |
| Dembow 88 / 92 / 95 / 100 | 0 / 1.1 / 2.2 / 0.6 extra | 0 / 2.2 / 2.2 / 0.6 |
| Breakbeat 120 / 128 / 135 | 0 / 0.6 / 0 extra; 5.0 / 3.3 / 4.4 Bursts | 2.2 / 1.1 / 0 extra |
| Trap 120–160, ohne Roll, Pegel 0.05–0.12 | **0 extra** (vorher bei 130/140: 1.1–2.2) | – |
| Trap 120–160, mit Roll | 0 extra, außer **130 BPM ab Pegel 0.08: 1.7 extra, 1.7 Bursts** (P9v4-N1) | – |
| Schnitte 128↔100, 128 → 174/64, 120↔90, 140 → 70, 110 → 95, 124 → 104 | danach (ab Sekunde 12) überall 0 extra; erste 2 s höchstens 1 Fehlbeat | ebenso; 128 → 174 mit Doppelpuls |
| Pop-Schnitte 120 → 100, 128 → 104, 100 → 120, 108 → 100 | danach 0 extra (vorher 0–3.8); erste 2 s höchstens 1 | – |

### M5: Menschliches Timing (Mittel aus 3 Seeds; alt / nur (a) / jetzt)

| Stück | Ergebnis |
|---|---|
| Pop 100, Snare +15 / +30 ms | 0 extra bei allen drei |
| Pop 100, ±10 / ±20 ms | alt 1.5 / 1.3 extra → jetzt 0.2 / 0.7 |
| Pop 104–112, Snare +15 / +30 ms, ±10 / ±20 ms | alt 0–2.2 extra → jetzt 0 |
| Four on the floor 70–120 BPM, ±10 / ±20 ms, 0 / −6 dB | gefunden gleich, 0 extra; einzige Abweichung 80 BPM ±20 ms −6 dB: 60 → 54 % (durch `GRID_SNAP`) |
| Boom Bap 85 / 90, ±10 / ±20 ms | gleich (78–92 %, 0 extra) |

### M6: Ringbudget mit den Ecken-Punkten (jetzt)

| Monitor | Linien je Muster | Höchstens Punkte | Abgeschnitten | Zacken | Größte Lücke |
|---|---|---|---|---|---|
| 1920×1080 | 14–42 | 8179 | 0 | 1.000 (0.964 bei 20 Beats/s) | 2.5 Abstände |
| 1080×1920 | 18–54 | 8181 | 0 | ebenso | 4.0 |
| 3440×1440 | 14–42 | 8108 | 0 | ebenso | 2.5 |
| 1440×3440 | 18–54 | 8181 | 0 | ebenso | 4.4 |
| 5120×1440 | 14–42 | 6133 | 0 | ebenso | 2.5 |
| 1440×5120 | 16–48 | 8181 | 0 | ebenso | 4.6 |

Dazu `ok_the_ring_budget_holds_at_every_beat_rate`. Er prüft 6 Formate × 6 Beat-Raten (0.5 s
bis 0.05 s) × 2 Geschwindigkeiten × 2 Bildzeiten × 5 Richtungen × 4 Positionen: nie 8192
Punkte, nie abgeschnitten, bis 4 Beats/s alle Zacken 1.000.

### M7: Was die Empfindlichkeit filtert (gefunden, extra pro 10 s; jetzt)

| Stück | alle Beats | `sensitivity` 0.5 (Standard) | 0.3 | 0.2 |
|---|---|---|---|---|
| Pop 80, gehaltener Bass | 93 %, 6.1 | 90 %, 1.7 | 79 %, 0.6 | 79 %, 0 |
| Pop 90 | 91 %, 3.3 | 79 %, 1.7 | 76 %, 0 | 76 %, 0 |
| Pop 95 / 98 | 100 %, 2.2 / 3.9 | 91–92 %, 1.1–1.7 | 80–86 %, 0–0.6 | 72–77 %, 0–0.6 |
| Pop 100 / 120 | 81–82 %, 0 | 78 %, 0 | 64–72 %, 0 | 60–64 %, 0 |
| Pop 80 / 90, Bass in Achteln | 100 %, 8.3 / 5.6 | 100 %, 3.9 | 94–97 %, 2.2–2.8 | 82–93 %, 1.7–2.8 |
| Dembow 95 | 64 %, 2.2 | 61 %, 0.6 | 54 %, 0 | 54 %, 0 |

### M8: Laufzeit

| Messung | Ergebnis |
|---|---|
| Ganze Analyse (FFT alle 1024 Samples, Bänder, Onset) | 15.4–18.3 µs pro 10-ms-Paket (480 Samples) |
| Onset-Regel, alt / neu (Kopie, derselbe Build) | 29.5 / 29.5 ns pro Hop; im zweiten Lauf unter Last 42.0 / 37.7 ns |
| Produkt-`OnsetDetector` | 34.5–52.4 ns pro Hop von 21.3 ms |

## Ausgeführte Prüfungen

- **Arbeitskopie:**
  - `git merge --ff-only dev` auf `7eaee1c`. Der Merge der Phase 9 (`7eaee1c`, mit `f1296bb` und
    `08bd6e9`) ist enthalten.
  - Eigenes `target`, am Ende mit `cargo clean` gelöscht.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber, auch mit meinem Test eingehängt.
  - `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber.
  - Mit meinem Test eingehängt: `cargo +1.97.0 clippy -p tessera-fx --all-targets -- -D warnings`
    sauber.
- **Tests:**
  - `cargo test -p tessera-config -p tessera-fx` grün:
    - config 233 + Integrationstests;
    - fx 190 + `review_p5v2` 10 + `review_p9a1` 19 + `review_p9a2` 11 + `review_p9a3` 9.

    Darunter `corner_samples_keep_the_ring_budget_at_any_beat_rate`, `p9v3_n1_*` und
    `p9v3_n2_*`.
  - `cargo test -p tessera-settings -- --skip not_running_is_detected_quickly --skip jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`
    grün: 173 + 7 + 23 + 18 + 3 + 4.
- **Eigene Tests** (`review-tests/phase-9-attempt-4.rs`, vorübergehend als
  `crates/fx/tests/review_p9a4.rs`, Release-Build):
  - grün: `ok_the_copy_matches_the_product`, `ok_the_fixed_cases_hold_for_other_seeds_and_hat_levels`
    und `ok_the_ring_budget_holds_at_every_beat_rate`;
  - zwölf `info_*` grün;
  - `bug_p9v4_n1_a_triplet_roll_pulses_before_the_808` schlägt erwartungsgemäß fehl.
- **Vergleich „vorher“:**
  - `onset.rs` vorübergehend durch den Stand von `f1296bb^` ersetzt; damit `review_p9a2`,
    `review_p9a3` und meine Messungen gefahren, danach `git checkout`.
  - Die Varianten (nur (a), Snap 60/65 ms) liefen nur als Kopie im Test, der Produktcode blieb
    unberührt.
  - `git status` zeigt am Ende nur meine Testdatei und diesen Bericht.
- **Code-Lektüre:**
  - `f1296bb`: `onset.rs`, `trace.rs`, `review_p9a3.rs` (Diff gegen `review-tests/phase-9-attempt-3.rs`);
  - `08bd6e9`: `wallpapers.md`, `settings.md`, `widget_editor.rs`, CHANGELOG.
- **Nicht durchgeführt** (Vorgabe: Tessera läuft live auf dem Rechner):
  - kein Start selbst gebauter Programme;
  - kein echtes Loopback-Audio, keine echte Musik;
  - kein D3D11-Pfad.

## Was offen bleibt

1. **P9v4-N1:** CHANGELOG zur Trap-Korrektur einschränken, oder `GRID_SNAP` 60 ms mit
   Nachmessung bei menschlichem Timing.
2. **P9v4-N2:** Doku-Spannen und den Satz zur `sensitivity` korrigieren.
3. **Tests übernehmen:**
   - `ok_the_fixed_cases_hold_for_other_seeds_and_hat_levels`;
   - `ok_the_ring_budget_holds_at_every_beat_rate`;
   - `bug_p9v4_n1_*` mit der Grenze, die man nach der Korrektur erreicht;
   - die Kopie `Proto` kann als Werkzeug für künftige Varianten dienen.
4. **Dokumentierte Grenze, vertretbar:** Unter 100 BPM pulsen Off-Beat-Hi-Hats weiter, bei
   Standard-Empfindlichkeit etwa 1–3 sichtbare Pulse pro 10 s. Abhilfe ist `mode = "level"` oder
   eine niedrigere `sensitivity`.
5. **Weiter offen aus den früheren Versuchen:**
   - Prüfung unter Windows: D3D11-Pfad mit `ClearView`, Scissor und Guard;
   - echtes Loopback-Audio;
   - GPU-Last;
   - Beat-Treue mit echter Musik.

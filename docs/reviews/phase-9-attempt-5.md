# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 5, Nachtrag)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde der Nachtrag `44915bc` auf `dev` (Stand `ee82d69`): die Korrekturen der beiden
niedrigen Befunde aus Versuch 4.

- **P9v4-N1:** `GRID_SNAP` bleibt bei 75 ms. Die Triolen-Roll bei 130 BPM ist als Grenze
  dokumentiert, im CHANGELOG steht jetzt „sixteenth hi-hats“.
- **P9v4-N2:** Die Doku-Zahlen sind als Spannen angegeben (`docs/wallpapers.md`, CHANGELOG,
  `onset.rs`), dazu der korrigierte Satz zur `sensitivity`.
- **Tests:** Meine Review-Tests sind als `crates/fx/tests/review_p9a4.rs` übernommen. Der
  Bug-Test ist jetzt ein Grenz-Test (`limit_*`), die `info_*`-Messungen sind `#[ignore]`. Neu
  ist `info_human_timing_with_snap_60`.

Der Produktcode des Detektors ist unverändert; nur Kommentare in `onset.rs` haben sich geändert.
Kriterien, Gewichte und Messmethodik sind die aus Versuch 4. Am Produktcode habe ich nichts
geändert. Meine Tests liegen in `review-tests/phase-9-attempt-5.rs`. Die Datei enthält
`review_p9a4.rs` unverändert und drei neue Messungen dahinter.

**Ergebnis:** Beide Befunde sind im Sinne der Korrekturvorschläge erledigt. Die Zahlen der
Commit-Nachricht stimmen exakt. Die Begründung für 75 ms trägt aber nur zum Teil:

- „60 ms kostet überall Schläge“ gilt nur bei ±20 ms Timing.
- „spart nirgends Fehlbeats“ stimmt für Trap mit menschlichem Timing nicht. Diese Fälle hat der
  Commit nicht gemessen.

Die Entscheidung selbst bleibt vertretbar, denn beide Seiten bezahlen nur in seltenen Fällen
(P9v5-N1). Die neuen Doku-Spannen stimmen im Mittel, ihre Ränder sind teils zu eng (P9v5-N2).
Regressionen habe ich keine gefunden.

**Was gut gelungen ist:**

- **Die Messung der Commit-Nachricht ist nachvollziehbar und stimmt.** Ich habe
  `info_human_timing_with_snap_60` nachgefahren und denselben Fall mit meiner eigenen Variante
  gemessen (Tabelle M1). Alle Zahlen sind zeichengleich:
  - Four on the floor 80 BPM ±20 ms: 0 dB 74 → 71 %, −6 dB 54 → 47 %;
  - Boom Bap 85 BPM ±20 ms −6 dB 83 → 81 %, 90 BPM 78 → 74 %;
  - der Schnitt 128 → 64 BPM bei −6 dB 68 → 64 % (Versuch 4, M2).
- **Saubere Übernahme der Tests.** `ok_the_copy_matches_the_product` belegt weiter, dass die
  Kopie `Proto` bit-genau dem Produkt entspricht. Die Varianten messen also das Produkt. Die
  `info_*`-Tests sind ignoriert, die Suite bleibt schnell. Der Grenz-Test erlaubt genau die
  gemessene Grenze (130 BPM, Hi-Hats ab 0.08, höchstens 1.7 pro 10 s) und sonst 0.
- **Der Grenz-Test hat Zähne für grobe Regressionen.** Ich habe seine Kriterien auf die Kopie
  mit anderem `GRID_SNAP` angewandt (`info_p9a5_the_limit_test_catches_a_wider_snap`):
  - mit 100 ms schlagen 8 Zellen fehl;
  - ohne `GRID_SNAP` schlagen 11 Zellen fehl (120, 135 und 140 BPM).
- **Die Doku ist ehrlicher.**
  - Die Grenze bei Triolen steht in `wallpapers.md` und im CHANGELOG.
  - Beim Tempowechsel ist der mögliche Doppelpuls genannt.
  - Der Breakbeat ist mit „3 to 5“ angegeben.
  - Der Rat zur niedrigeren `sensitivity` für langsame Songs mit vielen Hi-Hats ist korrekt und
    nennt seinen Preis.
- **Prüfungen grün:**
  - fmt;
  - Clippy 1.97.0 (`-p tessera-fx --all-targets --locked -D warnings`);
  - alle Tests von tessera-fx und tessera-config;
  - `review_p9a4` mit `limit_*` und `ok_*` in Release.

**Urteil zur Frage des Auftraggebers: Trägt die Begründung, bei 75 ms zu bleiben?**

- **Teilweise.** Die Kosten von 60 ms entstehen nur bei ±20 ms Timing:
  - Bei ±10 ms sind alle 34 Zeilen der Four-on-the-floor-, Boom-Bap- und Pop-Fälle mit 60 und
    75 ms gleich (M1).
  - Mit ±20 ms verliert 60 ms 1–7 Punkte bei Four on the floor 80 BPM und Boom Bap 85/90 BPM.
  - Sonst bleibt alles gleich.
- **Der Gewinn von 60 ms wurde nicht gemessen.** Beim Trap mit menschlichem Timing (M2):
  - Mit 75 ms gibt es auch **ohne** Triolen-Roll bei 120–160 BPM 0.2–0.9 Fehlbeats pro 10 s.
  - Mit 60 ms sind es 0–0.7, im Mittel etwa die Hälfte (±10 ms: Summe über 14 Zeilen 4.7 → 2.2).
  - Bei ±10 ms ist 60 ms damit in meinen Fällen **nirgends schlechter und im Trap besser**.
- **Zwischenwerte helfen nicht.** 65 und 68 ms verhalten sich in allen 120 Zeilen exakt wie
  75 ms, auch bei der Triolen-Roll (1.7). Der Fehlbeat der Roll liegt also 60–65 ms vor dem
  Raster. Eine Stellschraube zwischen 60 und 65 ms wäre Überanpassung an synthetische Stücke.
- **Fazit:** Beide Werte sind vertretbar.
  - Trap wird meist quantisiert produziert. Bei exaktem Timing ist der einzige Unterschied die
    Roll bei 130 BPM.
  - Die Kosten von 60 ms treffen leise Kicks unter gehaltenem Bass bei ±20 ms, auch das ist
    eher selten.
  - Die Entscheidung für 75 ms akzeptiere ich. Ihre schriftliche Begründung (Commit,
    Testkommentar `review_p9a4.rs:619-623`) ist aber unvollständig und sollte den Trap-Gewinn
    nennen (P9v5-N1).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | **Unverändert gegenüber Versuch 4:** Der Detektor ist bit-gleich (nur Kommentare), `ok_the_copy_matches_the_product` und `ok_the_fixed_cases_*` sind grün. P9v4-N1 bleibt als dokumentierte Grenze. **Neu gemessen:** <ul><li>Trap mit menschlichem Timing: 0.2–0.9 Fehlbeats pro 10 s bei 75 ms (M2), auch ohne Roll.</li><li>Das ist keine Regression; vorher galt dasselbe.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.8 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 8.9 | **Gut:** <ul><li>Review-Tests übernommen; `ok_*` und `limit_*` laufen in der normalen Suite.</li><li>Die Messungen sind reproduzierbar (ignoriert, mit Aufruf im Dateikopf).</li><li>Der Grenz-Test scheitert bei 100 ms oder ohne Raster.</li></ul> **Lücken:** <ul><li>Eine Verbreiterung auf 85 ms erkennt der Grenz-Test nicht (0 Zellen, M3).</li><li>`info_human_timing_with_snap_60` deckt weder Pop noch Trap ab, obwohl der Kommentar Pop nennt.</li><li>Im Debug-Build braucht `review_p9a4` 88 s, davon über 60 s `ok_the_fixed_cases_*` (72 Stücke à 20 s). Das verlängert die normale Suite spürbar.</li></ul> |
| Performance / geringe Last | 10 % | 9.2 | Unverändert (keine Codeänderung). |
| Codequalität | 10 % | 8.9 | <ul><li>Der Kommentar an `GRID_SNAP` (`onset.rs:72-78`) nennt die Roll und den Grund für 75 ms.</li><li>Er gibt die Begründung so verkürzt wieder wie der Commit (P9v5-N1).</li></ul> |
| Dokumentation | 10 % | 8.7 | **Korrigiert:** <ul><li>Triolen-Grenze in Doku und CHANGELOG.</li><li>Spannen statt Einzelwerten.</li><li>Doppelpuls beim Tempowechsel.</li><li>Breakbeat 3–5.</li><li>`sensitivity`-Rat für langsame Songs.</li></ul> **Zu eng** (P9v5-N2): <ul><li>„up to 9“ beim Achtel-Bass (gemessen bis 10.6).</li><li>„3 to 13 percentage points“ (gemessen 0–17).</li><li>„0 to 3“ bei 0.3 (bis 3.9 bei 75 BPM).</li><li>`wallpapers.md:1054` ist länger als 100 Zeichen.</li></ul> |

**Rechnung:**
0.35 × 8.9 + 0.20 × 8.8 + 0.15 × 8.9 + 0.10 × 9.2 + 0.10 × 8.9 + 0.10 × 8.7
= 3.115 + 1.760 + 1.335 + 0.920 + 0.890 + 0.870 = **8.890 ≈ 8.9**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P9v4-N1 (Niedrig): Triolen-Roll bei 130 BPM pulst vor der 808 | **ERLEDIGT** als dokumentierte Grenze (Vorschlag 1 aus Versuch 4) | <ul><li>`CHANGELOG.md:248-250`: „sixteenth hi-hats … (a triplet roll right before the downbeat still does at about 130 BPM)“.</li><li>`wallpapers.md:1025-1028`: 1.7 pro 10 s, Doppelpuls; nachgemessen.</li><li>`onset.rs:72-78`: Begründung im Kommentar.</li><li>Grenz-Test `review_p9a4.rs:608-619` grün.</li><li>Die Begründung trägt nur teilweise (P9v5-N1).</li></ul> |
| P9v4-N2 (Niedrig, Doku): Zahlen nur für das Referenzstück; `sensitivity`-Satz falsch | **BEHOBEN**, mit kleinen Resten (P9v5-N2) | <ul><li>Langsamer Pop 70–95 BPM: „about 2 to 9 … on average 3 to 5“. Über 12 Varianten gemessen: Einzelwerte 1.1–9.4, Mittel je Tempo 2.9–5.4 ✓.</li><li>„1 to 4 drawn“ bei Standard-Empfindlichkeit: Mittel je Tempo 1.2–4.4 ✓; Einzelwerte 0–8.3.</li><li>Breakbeat „3 to 5“ ✓.</li><li>Doppelpuls beim Tempowechsel ✓.</li><li>`sensitivity`-Satz korrigiert ✓.</li><li>Zu eng: Achtel-Bass und Trefferverlust (P9v5-N2).</li></ul> |
| Übernahme der Review-Tests (Versuch 4, „Was offen bleibt“ 3) | **ERLEDIGT** | <ul><li>`crates/fx/tests/review_p9a4.rs`: `ok_the_fixed_cases_*`, `ok_the_ring_budget_*` und `ok_the_copy_matches_the_product` laufen regulär.</li><li>`limit_p9v4_n1_*` läuft regulär.</li><li>`Proto` dient als Werkzeug für Varianten.</li></ul> |

## Neue Befunde

### P9v5-N1 (Niedrig, gemessen): Die Begründung für `GRID_SNAP` = 75 ms ist unvollständig

**Stellen:**

- Commit `44915bc`;
- `crates/fx/tests/review_p9a4.rs:619-623` („the cases of … `info_pop_with_human_timing`.
  60 ms finds fewer kicks at ±20 ms (up to 7 points) and no fewer extra beats“);
- verkürzt in `crates/fx/src/audio/onset.rs:76-77`.

**Gemessen** (`info_p9a5_snap_variants_with_human_timing`, je 3 Seeds; Tabellen M1 und M2):

- `info_human_timing_with_snap_60` misst nur Four on the floor und Boom Bap, Pop fehlt trotz
  Kommentar. Mit Pop bei 96–112 BPM sind 60 und 75 ms praktisch gleich. Die einzige Abweichung
  ist 100 BPM ±20 ms mit 81 → 80 %.
- Bei ±10 ms kostet 60 ms nirgends etwas.
- Trap mit menschlichem Timing (±10/±20 ms, 120–160 BPM, mit und ohne Roll) hat mit 75 ms
  0.2–0.9 Fehlbeats pro 10 s. Mit 60 ms sind es 0–0.7, im Mittel etwa die Hälfte. Beispiele:

  | Fall | 75 ms | 60 ms |
  |---|---|---|
  | 130 BPM, Roll, ±10 ms | 0.9 extra, 0.7 Bursts | 0.2, 0 |
  | 125 BPM ohne Roll, ±20 ms | 0.7 | 0.2 |
  | 135 BPM, Roll, ±20 ms | 0.7 | 0 |

- „Spart nirgends Fehlbeats“ stimmt also nicht.

**Bewertung:** Niedrig. Die Wahl ist eine Abwägung, und beide Seiten betreffen seltene Fälle:
quantisierter Trap gegen leise Kicks mit ±20 ms Timing. Die Doku-Seite für Anwender ist korrekt.
Falsch ist nur die schriftliche Begründung für künftige Entscheidungen.

**Korrektur:** eine von beiden.

- Im Testkommentar und im Kommentar an `GRID_SNAP` den Trap-Gewinn von 60 ms nennen und die
  Messung um Pop und Trap mit menschlichem Timing ergänzen. Die Funktion `trap_human` aus
  meiner Testdatei kann man übernehmen.
- Oder 60 ms wählen, wenn man Trap höher gewichtet.

### P9v5-N2 (Niedrig, Doku, gemessen): Einige neue Spannen sind zu eng

Gemessen über 4 Seeds × 3 Hi-Hat-Pegel (`info_p9a5_slow_pop_numbers_over_variants`, M4):

| Stelle | Doku | Gemessen |
|---|---|---|
| `wallpapers.md:1036` | Achtel-Bass „up to 9 extra beats per 10 s“ | bis 10.6 (85 BPM), 10.0 (80 und 90 BPM) |
| `wallpapers.md:1052-1054` | `sensitivity` 0.3: „0 to 3 per 10 s“, „3 to 13 percentage points fewer hits“ | 0–3.9 (75 BPM: Mittel 2.0, höchstens 3.9); Trefferverlust 0–17 Punkte bei 70–95 BPM (98 BPM bis 22) |
| `wallpapers.md:1033-1035`, `CHANGELOG.md:255-256` | „only about 1 to 4 of them are drawn“ | Mittel je Tempo 1.2–4.4 ✓, einzelne Varianten 0–8.3 (75 BPM) |
| `wallpapers.md:1054` | – | Zeile mit 118 Zeichen; die übrige Datei bricht bei 100 um |

**Korrektur:**

- „up to about 10“;
- „0 to 4“;
- „up to about 15 to 20 percentage points“;
- oder überall „on average“ dazuschreiben.

## Messtabellen

### M1: 75 gegen 60 ms bei menschlichem Timing (Mittel aus 3 Seeds; gefunden, extra)

| Stück | ±10 ms: 75 / 60 | ±20 ms: 75 / 60 |
|---|---|---|
| Four on the floor 70 / 90 / 95 / 120, 0 und −6 dB | gleich | gleich (95 −6 dB: 65 / 64 %) |
| Four on the floor 80, 0 dB | 79 / 79 % | **74 / 71 %** |
| Four on the floor 80, −6 dB | 62 / 62 % | **54 / 47 %** |
| Boom Bap 85, 0 / −6 dB | 92 / 85 % gleich | 90 → 89 %, **83 → 81 %** |
| Boom Bap 90, 0 / −6 dB | 88 / 81 % gleich | 85 → 84 %, **78 → 74 %** |
| Pop 96–112, 0 / −6 dB | gleich (96: 2.0 / 1.3 extra; 100: 0.2 / 0) | gleich bis auf 100 0 dB 81 → 80 %, 112 −6 dB Bursts 0 → 0.2 |
| alle Fälle mit 65 und 68 ms | wie 75 ms | wie 75 ms |

### M2: Trap mit menschlichem Timing (Hi-Hats 0.1; extra pro 10 s, 75 / 60 ms)

| BPM | ohne Roll ±10 | mit Roll ±10 | ohne Roll ±20 | mit Roll ±20 |
|---|---|---|---|---|
| 120 | 0 / 0 | 0.6 / 0.2 | 0.4 / 0.2 | 0.6 / 0.4 |
| 125 | 0 / 0 | 0 / 0 | 0.7 / 0.2 | 0.6 / 0.4 |
| 130 | 0.4 / 0.2 | 0.9 / 0.2 | 0.4 / 0 | 0.7 / 0.6 |
| 135 | 0 / 0 | 0.7 / 0.6 | 0.7 / 0.4 | 0.7 / 0 |
| 140 | 0.2 / 0 | 0.7 / 0.6 | 0.4 / 0.2 | 0.7 / 0.4 |
| 150 | 0.4 / 0 | 0.2 / 0 | 0.7 / 0.6 | 0.7 / 0.2 |
| 160 | 0.2 / 0.2 | 0.4 / 0.2 | 0.9 / 0.4 | 0.9 / 0.7 |

**Exaktes Timing:**

- Alles ist gleich bis auf 130 BPM mit Roll: 1.7 / 0 (65 und 68 ms: 1.7).
- Die Bursts bei 150/160 BPM ohne Fehlbeat sind echte 808-Paare (wie in Versuch 4).
- Gefunden ist bei allen Werten gleich (±1 Punkt).

### M3: Zähne des Grenz-Tests (Kriterien von `limit_p9v4_n1_*`, auf die Kopie angewandt)

| `GRID_SNAP` | fehlschlagende Zellen |
|---|---|
| 75 ms (jetzt) | 0 |
| 85 ms | 0 |
| 100 ms | 8 (120 BPM ab Pegel 0.08: 1.7; 135/0.05: 1.1; 140: 0.6) |
| keins (nur Korrektur (a)) | 11 |

### M4: Langsamer Pop über 12 Varianten (min / Mittel / max pro 10 s; Treffer in Punkten)

| BPM | extra, alle Beats | gezeichnet bei 0.5 | gezeichnet bei 0.3 | Verlust 0.5 → 0.3 |
|---|---|---|---|---|
| 70 | 2.8 / 5.1 / 6.7 | 1.1 / 2.6 / 4.4 | 0 / 1.3 / 2.2 | 4–11 |
| 75 | 3.3 / 5.4 / 9.4 | 1.7 / 4.4 / 8.3 | 1.1 / 2.0 / 3.9 | 0–4 |
| 80 | 1.7 / 5.0 / 7.8 | 0 / 2.4 / 5.0 | 0 / 0.7 / 1.7 | 7–17 |
| 85 | 1.7 / 3.9 / 6.7 | 0 / 1.2 / 3.3 | 0 / 0.2 / 0.6 | 3–12 |
| 90 | 3.3 / 4.9 / 7.8 | 0 / 1.5 / 3.3 | 0 / 0.1 / 0.6 | 3–12 |
| 95 | 1.1 / 2.9 / 5.6 | 0 / 1.2 / 2.2 | 0 / 0.5 / 1.1 | 6–14 |
| 100 / 120 | 0 | 0 | 0 | 3–11 / 11–18 |
| Achtel-Bass 70–98 | 2.8–10.6 (Mittel 5.1–8.6) | 1.7–8.9 | 1.1–6.7 | 0–17 |

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git reset --hard dev` auf `ee82d69`, das `44915bc` enthält. Eigenes
  `target`, am Ende mit `cargo clean` gelöscht.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-fx -p tessera-config -p tessera-settings --all-targets --locked -- -D warnings`:
    sauber, auch mit eingehängten Review-Tests.
- **Tests:**
  - `cargo +1.97.0 test -p tessera-fx -p tessera-config --locked`: grün.
  - `review_p9a4` in Release mit `--include-ignored` (Filter `limit_`, `ok_`,
    `human_timing_with_snap_60`): grün.
- **Eigene Tests** (`review-tests/phase-9-attempt-5.rs`, vorübergehend als
  `crates/fx/tests/review_p9a5.rs`, Release): 8 von 8 grün. Das sind die übernommenen
  `ok_*`/`limit_*` und die drei Messungen `info_p9a5_*`. Die Datei ist danach wieder aus der
  Crate entfernt.
- **Code-Lektüre:**
  - Diff `44915bc`: CHANGELOG, `onset.rs`, `wallpapers.md`;
  - `review_p9a4.rs` gegen `review-tests/phase-9-attempt-4.rs`: nur `#[ignore]`, Kommentare, der
    Grenz-Test und die neue Messung.
- **Nicht durchgeführt** (Vorgabe: Tessera läuft live):
  - kein Start eigener Programme;
  - kein echtes Loopback-Audio, keine echte Musik.

## Was offen bleibt

1. **P9v5-N1:** Begründung im Test- und Code-Kommentar um den Trap-Gewinn von 60 ms ergänzen und
   Pop und Trap mit menschlichem Timing in die Messung aufnehmen. Alternativ 60 ms wählen.
2. **P9v5-N2:** Die drei Spannen weiten; Zeile 1054 umbrechen.
3. **Weiter offen aus den früheren Versuchen:** D3D11-Pfad unter Windows (`ClearView`, Scissor,
   Guard), echtes Loopback-Audio, GPU-Last, Beat-Treue mit echter Musik.

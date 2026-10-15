# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 6, Nachprüfung)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft werden die Korrekturen der zwei niedrigen Befunde aus Versuch 5, enthalten in
`580798a` auf `dev` (Stand `9ae6702`):

- **P9v5-N1:** Die Messung zu `GRID_SNAP` ist vollständig (`info_human_timing_snap_variants`: Four
  on the floor, Boom Bap, Pop 96–112 BPM, Trap 120–160 BPM mit und ohne Triolen-Roll; 75, 68, 65
  und 60 ms; exakt, ±10 und ±20 ms). Die Begründung in `onset.rs`, im Testkommentar und im
  CHANGELOG nennt jetzt beide Seiten. Neu ist ein deterministischer Grenz-Test, der `GRID_SNAP`
  zwischen 74.7 und 80 ms festhält (Hops bei 192 kHz), mit einem Zähne-Test an der Kopie.
- **P9v5-N2:** Die Doku-Spannen sind geweitet, die überlange Zeile ist umbrochen.

Der Detektor selbst ist unverändert (`GRID_SNAP` bleibt 75 ms, nur Kommentare). Kriterien,
Gewichte und Messmethodik sind die aus Versuch 4 und 5. Am Produktcode habe ich nichts geändert;
einen eigenen Test brauchte ich nicht, ich habe die Messung des Umsetzers in Release nachgefahren.

**Ergebnis:** Beide Befunde sind behoben. Alle Zahlen der neuen Begründung stimmen mit meinem
Nachlauf zeichengleich überein. Neue Befunde habe ich nicht gefunden.

**Was gut gelungen ist:**

- **Die Begründung ist jetzt ehrlich und vollständig** (`onset.rs:72-83`,
  `tests/review_p9a4.rs:649-669`, `CHANGELOG.md:265-267`):
  - 65 und 68 ms verhalten sich überall wie 75 ms; Abstände zählen in Hops zu 21.3 ms, und 64 ms
    (3 Hops) ist die einzige Stufe zwischen 60 und 85 ms.
  - 60 ms kostet Kicks nur bei ±20 ms; 60 ms spart Fehlbeats im Trap (Triolen-Roll und etwa die
    Hälfte bei menschlichem Timing).
  - Die Entscheidung für 75 ms wird als Abwägung zweier seltener Fälle begründet.
- **Der neue Grenz-Test schließt die Lücke aus Versuch 5** (`review_p9a4.rs:1511-1606`). Bei 48 kHz
  ist 85 ms von 75 ms nicht zu unterscheiden; bei 192 kHz (Hop 5.3 ms) liegen 74.7 und 80.0 ms
  auf beiden Seiten. Der Test speist Bandpegel direkt ein, ist schnell und deterministisch und
  prüft zuerst, dass sich das Beat-Raster gebildet hat. `ok_the_snap_limit_test_has_teeth` zeigt
  an der Kopie, dass 70, 82 und 85 ms durchfallen.
- **Die Spannen der Doku stimmen** mit meinen Messungen aus Versuch 5 (M4): „on average only about
  1 to 4 … (up to 8 in single tracks)“ (gemessen höchstens 8.3), „up to about 10“ beim
  Achtel-Bass (10.6), „0 to 4“ bei `sensitivity` 0.3 (3.9), „up to 17 … at 98 BPM up to 22“.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | Unverändert gegenüber Versuch 5: Detektor bit-gleich, `ok_the_copy_matches_the_product` grün. P9v4-N1 bleibt dokumentierte Grenze (Triolen-Roll bei 130 BPM), ebenso Trap mit menschlichem Timing (0.2–0.9 Fehlbeats pro 10 s bei 75 ms). |
| Feature-Vollständigkeit | 20 % | 8.8 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 9.2 | **Behoben:** <ul><li>Die Messung deckt Pop und Trap mit menschlichem Timing ab (die Lücke aus Versuch 5).</li><li>Grenz-Test für die Breite von `GRID_SNAP` mit Zähne-Test; eine Verbreiterung auf 85 ms fällt jetzt auf.</li></ul> **Rest:** `review_p9a4` braucht im Debug-Build weiter rund 110 s (meist `ok_the_fixed_cases_*`). |
| Performance / geringe Last | 10 % | 9.2 | Unverändert (keine Codeänderung am Detektor). |
| Codequalität | 10 % | 9.1 | Der Kommentar an `GRID_SNAP` erklärt Hop-Raster, beide Seiten der Abwägung und den Test, der den Wert festhält. |
| Dokumentation | 10 % | 9.0 | **Korrigiert:** alle drei Spannen, Zeilenumbruch, Abwägung im CHANGELOG. **Kleinigkeiten:** Die Liste der Kosten von 60 ms nennt bei Boom Bap nur −6 dB (bei 0 dB 1 Punkt weniger, 90 → 89 und 85 → 84 %) und nicht Four on the floor 95 BPM −6 dB (65 → 64 %); eine Kommentarzeile in `review_p9a4.rs:627` ist länger als 100 Zeichen. |

**Rechnung:**
0.35 × 8.9 + 0.20 × 8.8 + 0.15 × 9.2 + 0.10 × 9.2 + 0.10 × 9.1 + 0.10 × 9.0
= 3.115 + 1.760 + 1.380 + 0.920 + 0.910 + 0.900 = **8.985 ≈ 9.0**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P9v5-N1 (Niedrig): Begründung für `GRID_SNAP` = 75 ms unvollständig | **BEHOBEN** | <ul><li>`onset.rs:72-83`, `review_p9a4.rs:625-669`, `CHANGELOG.md:265-267`.</li><li>Nachlauf von `info_human_timing_snap_variants` (Release, 257 s): alle Zahlen zeichengleich, siehe M1.</li><li>`limit_grid_snap_lies_between_75_and_80_ms` und `ok_the_snap_limit_test_has_teeth` grün.</li></ul> |
| P9v5-N2 (Niedrig, Doku): Spannen zu eng, Zeile zu lang | **BEHOBEN** | `wallpapers.md:1045-1047` („up to 8“, „up to about 10“), `:1064-1065` („0 to 4“, „up to 17 … 22“); keine Zeile über 100 Zeichen im Abschnitt. |

## Neue Befunde

Keine. Die zwei Kleinigkeiten der Doku (oben) ändern nichts an der Aussage und gehen nur in die
Teilnote ein.

## Messtabellen

### M1: Nachlauf von `info_human_timing_snap_variants` (Release; gefunden %, Fehlbeats und Doppelpulse pro 10 s; 75 / 60 ms)

| Fall | 75 ms | 60 ms |
|---|---|---|
| Four on the floor 80 ±20 ms, 0 / −6 dB | 74 % / 54 % | 71 % / 47 % |
| Boom Bap 85 ±20 ms −6 dB | 83 % | 81 % |
| Boom Bap 90 ±20 ms −6 dB | 78 % | 74 % |
| Pop 100 ±20 ms 0 dB | 81 % | 80 % |
| Pop 112 ±20 ms −6 dB, Doppelpulse | 0 | 0.2 |
| Trap 130 mit Roll, exakt | 1.7 x, 1.7 b | 0 x, 0 b |
| Trap, Summe der Fehlbeats über 14 Fälle, ±10 ms | 4.7 | 2.2 |
| Trap, Summe der Fehlbeats über 14 Fälle, ±20 ms | 9.1 | 4.7 |
| 65 und 68 ms | in allen 120 Zeilen wie 75 ms | |

Alle übrigen Zeilen sind bei 75 und 60 ms gleich (bis auf je 1 Punkt bei Boom Bap 0 dB ±20 ms,
Four on the floor 95 −6 dB ±20 ms und Trap 160 ±20 ms).

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `9ae6702`. Am Ende `cargo clean`.
- **Formatierung und Clippy:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber.
- **Tests:** `cargo +1.97.0 test -p tessera-fx -p tessera-config --locked` grün, darin
  `review_p9a4` mit 6 regulären Tests (13 ignoriert) in 112 s, `review_p9a1`–`review_p9a3` grün.
- **Messung:** `info_human_timing_snap_variants` in Release mit `--include-ignored`: grün,
  Ausgabe wie oben.
- **Code-Lektüre:** Diff von `580798a` für `onset.rs`, `review_p9a4.rs`, `wallpapers.md` und
  CHANGELOG.
- **Nicht durchgeführt** (Vorgabe: Tessera läuft live): kein echtes Loopback-Audio, keine echte
  Musik.

## Was offen bleibt

1. Kleinigkeiten der Doku (Boom Bap 0 dB, Four on the floor 95 BPM in der Liste der Kosten).
2. **Weiter offen aus den früheren Versuchen:** D3D11-Pfad unter Windows (`ClearView`, Scissor,
   Guard) am echten Monitor, echtes Loopback-Audio, GPU-Last, Beat-Treue mit echter Musik.

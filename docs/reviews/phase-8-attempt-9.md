# Review Phase 8 – Community-Regeln (Versuch 9, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird, wie zwei Commits auf die Community-Regeln wirken, auf `dev` zusammengeführt (Stand
`c863fe7`):
- **`80c288f`:** P8v8-N1 und P8v8-N2. Jede passende `manage`-Regel jeder Schicht erzwingt die
  Verwaltung. Das Bild-im-Bild-Beispiel greift jetzt für Chromium und Firefox.
- **`f5be433`:** Nur `manage` erzwingt, `tile` nicht mehr. Ziehbilder, Fenster mit
  `WS_EX_TRANSPARENT` und Fenster unter 8 px werden nie verwaltet.

Den Kern bewertet `phase-1-attempt-11.md`. Kriterien, Gewichte und Format sind die von Versuch 8.
Am Produktcode habe ich nichts geändert.

Ergebnis:
- **P8v8-N1 und P8v8-N2 sind behoben.**
  - Eine eigene `float`-Regel über einem Community-`manage` lässt das Fenster schweben, statt es
    fallen zu lassen.
  - Das Beispiel nennt Chromiums Titel „Picture in picture“. Für Firefox deckt es `exe`,
    `class` und `title` ab. `picture_in_picture_example` prüft das Beispiel aus der Doku gegen die
    Community-Einträge.
- **Die Community-Datei ist von `f5be433` kaum berührt.**
  - Sie enthält keine `tile`-Aktion. Ihre `manage`-Einträge erzwingen weiter.
  - Eine eigene `tile`-Regel über einem Community-`manage` kachelt das Fenster weiter erzwungen
    (`rules_tests_p8v8.rs:133-136`).
  - Eine eigene `tile`-Regel, die ein Community-`ignore` abdeckt, hebt es auf. Danach
    entscheidet die Heuristik, wie bei `float` seit Versuch 8.
  - Die Migration (`applications.json` → `manage`/`float`/`ignore`/`layered`) erzeugt kein
    `tile`.
  - Die neuen Ausschlüsse (Klick-Durchlass, Ziehbild, unter 8 px) gelten auch für
    Community-`manage`. Unter den Anwendungen der Datei kenne ich keine, deren Hauptfenster
    darunter fällt.
- **Neu, Niedrig (P8v9-N1):** `overridden` meldet ein Community-`manage` als von einem eigenen
  `tile`/`float` überschrieben, obwohl es die Verwaltung weiter erzwingt.

Rechnerisch **8.91 ≈ 8.9**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | `forced` aus allen Schichten ist unabhängig von der Reihenfolge, ein `ignore` gewinnt weiter. `layered_rules_with_coverage` mit 20 000 Fällen grün, `review_p8a1` bis `review_p8a6` grün. |
| Feature-Vollständigkeit | 20 % | 9.0 | `manage_rules` + `floating_applications` verhalten sich wie bei komorebi. `tile` hat jetzt dieselbe Bedeutung wie `float`. |
| Testqualität & Abdeckung | 15 % | 8.9 | Meine Tests aus Versuch 8 sind übernommen (`rules_tests_p8v8.rs`), dazu ein Test, der das Beispiel aus `configuration.md` liest. Lücke: Kein Test prüft `overridden` gegen die tatsächliche Wirkung eines Community-`manage`. |
| Performance / geringe Last | 10 % | 9.0 | Ein boolesches Feld mehr je Auswertung. |
| Codequalität | 10 % | 8.9 | Klein und kommentiert. |
| Dokumentation | 10 % | 8.7 | „Precedence“ und der Absatz zu `forced` stimmen. Abzug: P8v9-N1. Die Liste „overridden“ (`configuration.md:882-883`) erklärt nicht, dass ein überschriebenes Community-`manage` weiter erzwingt. |

Rechnung: 0.35·8.9 + 0.20·9.0 + 0.15·8.9 + 0.10·9.0 + 0.10·8.9 + 0.10·8.7
= 3.115 + 1.800 + 1.335 + 0.900 + 0.890 + 0.870 = **8.91 ≈ 8.9**

## Status der Befunde aus Versuch 8
| ID | Status | Nachweis |
|---|---|---|
| P8v8-N1 (Niedrig) | **behoben** (`80c288f`) | `RuleOutcome::forced` (`rules.rs:1366`) wird von jeder passenden `manage`-Regel jeder Schicht gesetzt. Seit `f5be433` gilt das nur noch für `manage`, nicht mehr für `tile`. `p8v8_a_float_rule_of_yours_floats_a_window_the_community_manages` ist grün. |
| P8v8-N2 (Niedrig) | **behoben** (`80c288f`) | `docs/configuration.md:1449-1467`: Chromium mit „Picture in picture“, Firefox mit `exe`, `class` und `title`. `crates/daemon/tests/picture_in_picture_example.rs` ist grün. |

## Ausgeführte Prüfungen
- `git show 80c288f f5be433` (`rules.rs`, `community.rs`, `configuration.md`, CHANGELOG).
- `cargo +1.97.0 test -p tessera-config --release` grün, das Schema ist aktuell.
- `PROPTEST_CASES=20000` `layered_rules_with_coverage_follow_the_oracle` grün (4,7 s).
- `cargo +1.97.0 test -p tessera-daemon --release`: `review_p8a1` bis `review_p8a6`
  (11, 6, 10, 9, 7 + 1 ignoriert, 5) und `picture_in_picture_example` grün.
- Lints: siehe `phase-1-attempt-11.md`.

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine.

### Niedrig

**P8v9-N1 – `overridden` nennt ein Community-`manage` überschrieben, das weiter die Verwaltung erzwingt**
- Fundstelle: `crates/config/src/community.rs:804-809`. Ein Eintrag gilt als überschrieben,
  sobald `d.action != d.base`. `forced` wird dabei nicht beachtet.
- Zu sehen in `tesserac rules community` und auf der Seite *App rules* der Einstellungen.
- Fall des eigenen Tests der Umsetzung (`community.rs:1167-1168`): Die Community verwaltet
  IntelliJ mit `manage`, eine eigene Regel sagt `exe = "idea64.exe"`, `action = "tile"`. Der
  Bericht meldet „manage … instead tile“.
- Tatsächlich erzwingt das Community-`manage` die Verwaltung weiter (seit `80c288f`). Seit
  `f5be433` ist es oft der einzige Grund, dass ein Fenster, das die Heuristik ablehnt, überhaupt
  verwaltet wird. Ein eigenes `tile` oder `float` würde es allein nicht nehmen.
- Folge: Wer der Liste glaubt und den Eintrag per `exclude` abschaltet, weil er „überschrieben“
  sei, verliert das Fenster.
- Fix: Bei Community-`manage` mit eigenem `tile`/`float` „instead tile (still managed by the
  community rule)“ melden, oder den Eintrag nicht als überschrieben führen. In
  `configuration.md:882-883` erklären.

## Begründung der Note
Die beiden Befunde aus Versuch 8 sind behoben und durch übernommene Tests abgesichert. Für die
Community-Datei ändert `f5be433` nichts Wesentliches: keine `tile`-Aktionen, ihre
`manage`-Einträge erzwingen weiter, die Migration ist unberührt. Abzug gibt es für die irreführende
Meldung „overridden“ bei einem Community-`manage` (N1).

Rechnerisch **8.91 ≈ 8.9**. **BESTANDEN.**

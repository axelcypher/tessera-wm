# Phase 9 – Wallpaper-Widgets (Nachprüfung: P9v11-N1 bis N3), Versuch 12
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachprüfung der Korrekturen aus Commit `70c6fea` („fix(fx): review findings of phase 9, attempt
11“, `git diff 6467269..70c6fea`) zu den Befunden aus Versuch 11. Kriterien und Gewichte wie in
Versuch 11. Produktcode habe ich nicht geändert. Meine Tests liegen in
`review-tests/phase-9-attempt-12.rs`.

**Ergebnis:** Alle drei Befunde sind behoben. `Line::over_ms` lässt eine Zeile, die erst mit der
nächsten endet, 250 ms vorher „vorbei“ sein (frühestens nach der Hälfte der Zeit des letzten
Wortes). `lrc::show` und `Engine::info` nutzen denselben Zeitpunkt, und er liegt nie nach
`end_ms`. Deshalb bleiben Musikpausen und das Nachklingen (`LINGER_MS`) unverändert. Die
Wort-Kennung (`ShownText::piece`) trennt wiederholte Zeilen sauber, auch im Bild-Cache von
`update_texts`. Die Seite, an der ein Wort an der Zeile hing, ergibt sich jetzt aus der Lage
des Leerzeichens davor. Beginnt das Wort eine umbrochene Zeile, greift richtig die Leserichtung.
Es bleibt ein kleiner Rest von N1: Endet eine Zeile knapp *vor* der nächsten, gilt die Vorlaufzeit
nicht, und sie ist dann nur wenige Millisekunden lang „vorbei“ (P9v12-N1, Niedrig).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | `over_ms` ist richtig und liegt immer zwischen dem Beginn des letzten Wortes und `end_ms`. Bei einer Zeile mit `end_ms >= next` liegt er immer echt vor der nächsten Zeile. Beginnt die nächste Zeile mit dem letzten Wort, ist `over_ms` `None` (wie vorher, nie vorbei). `show` und `Engine::info` nehmen dieselbe nächste Zeile (`index + 1` = `current`). Die Kennungen sind eindeutig, auch über zwei Widgets einer Fläche hinweg (gemeinsamer Zähler). Eine Zeile behält Kennung 0, `r.text != text` ist davon nicht betroffen. Abzug: Endet die Zeile 1 bis 249 ms vor der nächsten, ist das Zeitfenster nur so lang wie diese Lücke (P9v12-N1). |
| Feature-Vollständigkeit | 20 % | 9.3 | Das Abbrechen funktioniert jetzt auch bei Enhanced-LRC mit Endstempel auf dem Beginn der nächsten Zeile, bei Endstempeln nach diesem Beginn (Überlappung, vorher ebenfalls nie vorbei) und ohne Endstempel bei knappem Abstand. Die RTL-/LTR-Mischung kippt zur richtigen Seite. |
| Testqualität & Abdeckung | 15 % | 9.2 | Ein neuer Test `lines_ending_at_the_next_line_are_over_before_it` deckt Endstempel, fehlenden Endstempel, „nächste Zeile beginnt mit dem letzten Wort“, leere Zeilen und die letzte Zeile ab. Die übernommenen Review-Tests prüfen jetzt die Korrekturen (Fenster, getrennte Alter, Drehpunkt links bei „Hello שלום“). Es fehlt ein Test für das Band knapp oberhalb von `MIN_SUNG_MS` (P9v12-N1). |
| Performance / geringe Last | 10 % | 9.3 | Pro abgebrochenem Wort gibt es einen zusätzlichen `HitTestTextRange`, das fällt nicht ins Gewicht. Der neue Änderungszeitpunkt ersetzt `end_ms` und kommt nicht dazu. Mit `"stay"` und in der Leiste malt nichts zusätzlich neu, weil `over` nur in `shown_text` (`crates/fx/src/lyrics.rs:230`) gelesen wird. Ein wiederholtes Wort wird einmal mehr gerastert (eigene `TextRequest`), das ist gewollt. |
| Codequalität | 10 % | 9.2 | `over_ms` ist klein und gut dokumentiert. `RangeBox` hat jetzt `head`/`centre` statt einer vorberechneten Ecke, das ist übersichtlicher. Der Zähler mit `wrapping_add(1).max(1)` hält die 0 für Zeilen frei. Kein `unwrap`/`expect`, kein neuer `unsafe`-Block. |
| Dokumentation | 10 % | 9.0 | `wallpapers.md` nennt die Regel (0.25 s vor der nächsten Zeile, nicht vor der halben Wortzeit) und die Seite („on the side the rest of the line is“). Die Doku zu `LyricsInfo::over` und `show` ist angepasst. Dass eine Zeile, die knapp vor der nächsten endet, nur kurz vorbei ist, steht nirgends. |

**Rechnung:**
0.35 × 9.0 + 0.20 × 9.3 + 0.15 × 9.2 + 0.10 × 9.3 + 0.10 × 9.2 + 0.10 × 9.0
= 3.150 + 1.860 + 1.380 + 0.930 + 0.920 + 0.900 = **9.140 ≈ 9.1**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v11-N1 (Mittel) | behoben (Rest siehe P9v12-N1) | `crates/lyrics/src/lrc.rs:84-92` `over_ms`, verwendet in `lrc.rs:410` (`show`) und `crates/lyrics/src/lib.rs:471-472` (`Engine::info`). Mein Test `over_window_by_gap`: Ohne Endstempel ist das Fenster bei Abständen von 100 bis 600 ms zwischen letztem Wort und nächster Zeile 50 bis 250 ms lang (vorher 0). `show_change_points_with_the_lead`: Der Änderungszeitpunkt liegt 250 ms vor der nächsten Zeile, die Pause nach dem Nachklingen ist unverändert. |
| P9v11-N2 (Niedrig) | behoben | `crates/fx/src/lyrics.rs:120` (`piece`), `crates/fx/src/widgets.rs:353-355`. `TextRequest` vergleicht den ganzen `ShownText` mit Kennung, deshalb bekommt jedes Wort in `render.rs:969-988` ein eigenes Bild. `piece_age` findet das richtige Wort. Übernommener Test `a_repeated_line_gives_two_pieces_with_their_own_age` (Alter 1.0 s und 0.5 s). Mein Test `piece_ids_differ_across_widgets`: zwei Widgets einer Abfrage ergeben die Kennungen 1 und 2, die Zeilen haben 0. |
| P9v11-N3 (Niedrig) | behoben | `crates/fx/src/win/text.rs:282-291`: Das Leerzeichen davor (UTF-16-Offset, gleiche Zeilenoberkante ± 0.5 px) bestimmt die Seite. Übernommener Test `a_hebrew_word_after_latin_text_pivots_towards_the_line`. Mein Test `a_word_starting_a_wrapped_row_falls_back_to_its_direction`: Bei umbrochenem letztem Wort liegt der Drehpunkt in LTR links und in RTL rechts. |

## Geprüft

- `cargo +1.97.0 fmt --all -- --check`: sauber.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber. Ebenso
  `-p tessera-fx -p tessera-lyrics` mit `--target x86_64-pc-windows-gnu` (nur die bekannten
  windres-Warnungen) und `tessera-fx` mit eingebundenen Review-Tests.
- `cargo +1.97.0 test -p tessera-lyrics -p tessera-fx -p tessera-bar`: grün (577 Tests,
  0 Fehler, mit meinen 4 Tests).
- Eigene Tests `review-tests/phase-9-attempt-12.rs`, vorübergehend per `#[path]` in
  `crates/fx/src/win/mod.rs` eingebunden und danach zurückgesetzt: 4 grün. `over_window_by_gap`
  belegt P9v12-N1.
- Durchgesehen: Bei Musikpausen und Nachklingen gilt `over_ms <= end_ms`, `linger_end` ist
  unverändert. Bei gemeinsamem Zeilenbeginn nehmen `parse` (`next` = nächste spätere Zeile) und
  `show`/`info` dieselbe nächste Zeile. Ein Wort am Anfang einer umbrochenen Zeile wurde geprüft,
  ebenso das Überlaufen des Zählers (überspringt 0) und der Cache in `update_texts`. Weg der
  Lyrics-Ergebnisse: `source.rs:331-343` schickt nur Änderungen, `render.rs:1290-1293` behält je
  Abfrage nur das letzte Ergebnis.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v12-N1 | Niedrig | `crates/lyrics/src/lrc.rs:87` | Die Vorlaufzeit gilt nur bei `end_ms >= next`. Endet die Zeile knapp davor, ist sie nur `next - end_ms` Millisekunden lang „vorbei“. Das betrifft Zeilen ohne Endstempel, wenn die nächste Zeile 601 bis 849 ms nach dem letzten Wort beginnt (Fenster 1 bis 249 ms, bei 601 ms nur 1 ms), und Endstempel kurz vor der nächsten Zeile (z. B. 20 ms). Der Lyrics-Thread weckt mit Timer-Ungenauigkeit (`recv_timeout`), und der Render-Thread behält je Abfrage nur das letzte Ergebnis. Ein Fenster von wenigen Millisekunden geht so oft verloren, und das Wort verschwindet mit dem Zeilenwechsel, statt abzubrechen (Beleg: `over_window_by_gap`). Vorschlag: Bei bekannter nächster Zeile `min(end_ms, max(next − OVER_LEAD_MS, last + (next − last) / 2))` nehmen. |

# Phase 9 – Wallpaper-Widgets (Nachtrag: letztes Wort bricht ab), Versuch 11
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachtrags-Review zu Commit `36b584b` („feat(fx): let the last word of a lyrics line break off and
fall“, `git diff 85c3e79..36b584b`). Neu ist der Schlüssel `last_word = "stay" | "break-off"` für
Lyrics-Widgets auf dem Wallpaper. Ist das letzte Wort einer Zeile vorbei (`LyricsInfo::over`), wird
die Zeile ohne dieses Wort gezeichnet. Das Wort wird ein eigenes Bild, kippt um die Ecke, an der es
an der Zeile hing, löst sich und fällt in 1.2 s ausblendend weg. Kriterien und Gewichte wie in
Versuch 10. Produktcode habe ich nicht geändert. Meine Tests liegen in
`review-tests/phase-9-attempt-11.rs`.

**Ergebnis:** Saubere, gut getestete Umsetzung. Der Übergang wird pro Widget genau einmal erkannt
(gleicher Text, vorher nicht gebrochen, jetzt gebrochen), auch mit `reveal = "line"`, beim
Spulen innerhalb der Zeile und mit zwei Widgets derselben Abfrage. Pause und geänderte
Einstellungen verwerfen fallende Wörter. Die nächste Zeile unterbricht den Fall nicht. Die
Transformation (Rückabbildung über die inverse 2×3-Matrix, Pixelmitten über `SV_Position`) und
die Deckkraft auf vormultiplizierten Farben stimmen, auch bei beliebigem Winkel und gebrochenem
Drehpunkt (eigener WARP-Test). Die Frames laufen nur während des Falls in der Widget-Rate, danach
folgt genau ein Frame zum Aufräumen. Mit `"stay"` entstehen keine zusätzlichen Frames: Der neue
Änderungszeitpunkt pro Zeile ändert dort den gezeigten Text nicht, und die Leiste malt nur bei
geändertem Inhalt neu. Abzug gibt es für eine Lücke bei Enhanced-LRC (N1, Mittel) und zwei kleine
Randfälle (N2, N3).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Übergangserkennung, Alterung (erstes Update zählt 0, lange Pausen über Standbild zählen nicht), Pause, Planwechsel und nächste Zeile während des Falls sind korrekt. Transformation und Shader sind exakt (Schwerpunkt der Tinte im WARP-Test < 1 px vom erwarteten Punkt, Deckkraft 0.5 ± 0.05). Abzug: Endet eine Enhanced-LRC-Zeile erst mit dem Beginn der nächsten, bricht ihr Wort nie ab (N1). Eine wiederholte Zeile teilt sich die Pose (N2). Ein einzelnes RTL-Wort am Ende einer LTR-Zeile kippt zur falschen Seite (N3). |
| Feature-Vollständigkeit | 20 % | 9.0 | Schlüssel, Schema, Einstellungs-App (Zeile „Last word“ mit Hilfe) und RTL-Unterstützung sind vorhanden, ebenso Schatten im ausgeschnittenen Wort, Begrenzung auf 4 Wörter pro Widget und Einzelwortzeilen, die ganz bleiben. Die Anforderung „jede Zeile“ gilt für Enhanced-LRC ohne Lücke vor der nächsten Zeile nicht (N1). |
| Testqualität & Abdeckung | 15 % | 9.2 | Gute Tests auf allen Ebenen: `shown_text`, `break_pose` (Stetigkeit beim Lösen, RTL, NaN), `moved_picture`, `piece_crop`/`crop_rgba`, Widget-Lebenszyklus, Ausschnitt per DirectWrite (auch Hebräisch und Schatten), WARP-Zeichnung (ruhend = Originalbild, verschoben, gedreht nur im abgedeckten Bereich), Konstantenlayout und Shader-Kompilierung. Es fehlt ein Test für Zeilen, die erst mit der nächsten enden (N1), und für wiederholte Zeilen (N2). |
| Performance / geringe Last | 10 % | 9.3 | Das Wort wird einmal gerastert, dann ist es pro Frame ein Draw-Call mit kleinem Viewport. Die Widget-Rate gilt nur für 1.2 s pro Zeile, mit `"stay"` gibt es keine zusätzliche Last. Die Zeile wird beim Abbrechen einmal zusätzlich gerastert (ganze Zeile plus Ausschnitt), das ist vertretbar. |
| Codequalität | 10 % | 9.1 | Reine Funktionen (`break_pose`, `moved_picture`, `piece_crop`) sind gut dokumentiert und getrennt. `ShownText::whole`/`prefix` entfernen Doppelcode. Kein `unwrap`/`expect` im Produktcode, alle neuen `unsafe`-Blöcke haben `SAFETY`. Die Zuordnung `piece_age` über Textgleichheit ist fragil (N2). |
| Dokumentation | 10 % | 8.9 | `wallpapers.md`, `settings.md`, CHANGELOG (auch zum Zurückgehen auf 0.5.0) und Modul-Doku sind genau und nennen die Grenzen (Einzelwort, zuerst schon vorbei gesehen). Es fehlt der Hinweis, dass Zeilen mit Endstempel gleich dem Beginn der nächsten Zeile (oder ohne Endstempel bei knappem Abstand) nicht abbrechen. |

**Rechnung:**
0.35 × 8.5 + 0.20 × 9.0 + 0.15 × 9.2 + 0.10 × 9.3 + 0.10 × 9.1 + 0.10 × 8.9
= 2.975 + 1.800 + 1.380 + 0.930 + 0.910 + 0.890 = **8.885 ≈ 8.9**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v10-N1 (Niedrig) | behoben (früher) | Unverändert in Ordnung, von diesem Commit nicht berührt. |
| P9v10-N2 (Niedrig) | behoben (früher) | `render.rs:935-938`: Der Trace-Fehler wird weitergereicht, der Lyrics-Fehler bleibt im Status (`text_error`). |

## Geprüft

- `cargo +1.97.0 fmt --all -- --check`: sauber.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber. Ebenso `tessera-fx`
  mit `--target x86_64-pc-windows-gnu`, und `tessera-fx` mit eingebundenen Review-Tests.
- `cargo +1.97.0 test -p tessera-lyrics -p tessera-fx -p tessera-config -p tessera-settings`:
  grün (1354 Tests, 0 Fehler).
- Eigene Tests `review-tests/phase-9-attempt-11.rs`, vorübergehend per `#[path]` in
  `crates/fx/src/win/mod.rs` eingebunden und danach zurückgesetzt: 6 grün. Sie prüfen
  geschätzte Wortzeiten (Abstände 0.7–20 s: die Zeile ist vor der nächsten mindestens 60 ms
  „vorbei“), Enhanced-LRC mit frühem Endstempel, eine wiederholte Zeile, einen um 30° gedrehten,
  verschobenen und halb transparenten Ausschnitt auf WARP (auch teils außerhalb des Ziels) und
  ein gemischt gerichtetes Zeilenende. Drei der Tests belegen N1 bis N3.
- Durchgesehen: Frame-Steuerung (`render.rs:2325-2360`, `plan_tick` mit `overlay_animating`,
  `settled`), die Leiste (`sources.rs:606` `replace_entry`, `app.rs:898` malt nur bei geändertem
  Modell neu), Spulen und Musikpausen (Text wechselt, nichts fällt neu), zwei Widgets derselben
  Abfrage (je eigenes `Running`).

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v11-N1 | Mittel | `crates/lyrics/src/lrc.rs:324-325`, `crates/lyrics/src/lib.rs:471` | `over` wird nur wahr, solange die Zeile noch angezeigt wird. Bei Enhanced-LRC ist `end_ms` aber gleich dem Beginn der nächsten Zeile, wenn die nächste Zeile weniger als `MIN_SUNG_MS` nach dem letzten Wort beginnt (ohne Endstempel) oder wenn der Endstempel auf den Beginn der nächsten Zeile fällt. Das ist in solchen Dateien üblich. Dann bricht das letzte Wort nie ab und verschwindet einfach mit dem Zeilenwechsel (Beleg: `enhanced_lines_ending_at_the_next_line_are_never_over`). Vorschlag: Beim Zeilenwechsel ein noch nicht abgebrochenes letztes Wort fallen lassen oder `over` kurz vor `end_ms` setzen. Mindestens sollte es dokumentiert werden. |
| P9v11-N2 | Niedrig | `crates/fx/src/widgets.rs:392` | `piece_age` sucht das Wort über `ShownText`-Gleichheit. Kommt dieselbe Zeile innerhalb von 1.2 s zweimal (wiederholte Refrainzeile), sind beide Wörter gleich: Das jüngere wird mit der Pose des älteren gezeichnet (deckungsgleich, doppelt deckend) und springt zurück, sobald das ältere weg ist (Beleg: `a_repeated_line_gives_two_pieces_with_one_age`). Eine Kennung pro Wort statt Textvergleich würde das beheben. |
| P9v11-N3 | Niedrig | `crates/fx/src/win/text.rs:88` | Die Richtung kommt aus der Bidi-Ebene des Wortes, nicht aus seiner Lage zur Zeile. Ein einzelnes RTL-Wort am Ende einer LTR-Zeile („Hello שלום“) liegt rechts und hängt links an der Zeile, bekommt aber den Drehpunkt rechts und kippt von der Zeile weg (Beleg: `a_hebrew_word_after_latin_text_pivots_away_from_the_line`). Ein seltener Randfall. |

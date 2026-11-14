# Phase 6 – Einstellungsanwendung (Nachtrag, kurz: Lyrics-Widget auf der Wallpaper-Seite), Versuch 19
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Branch `dev`, Commit `8b055bc` (feat(settings): edit lyrics widgets on the wallpaper page) und die
Einstellungs-Teile von `f4a072d` (`docs/settings.md`, CHANGELOG). Geprüft: `widget_editor.rs`
(Zeile „New widget“ mit beiden Arten, Gruppen *Text* und *Lyrics*, Vorschau mit Beispielzeile),
die geteilten Zeilen `bar::lyrics_rows`, der Eintrag in `choices.rs` und die Doku. Die
Konfigurationsseite (`crates/config/src/widget.rs`) prüft ein anderer Reviewer; hier nur, ob die
Oberfläche gültige Schlüssel schreibt und die richtigen Vorgaben zeigt.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-19.rs`. Sie liefen vorübergehend über ein `#[path]`-Modul
`review_p6a19` in `ui/mod.rs`; der Eintrag ist wieder entfernt, `mod.rs` ist unverändert.

| Prüfung | Ergebnis |
|---|---|
| `cargo +1.97.0 fmt --all -- --check` | sauber (auch mit meiner Testdatei) |
| `cargo +1.97.0 clippy -p tessera-settings --all-targets -- -D warnings` | sauber (auch mit meiner Testdatei) |
| `cargo +1.97.0 test -p tessera-settings` | grün (Bibliothek 465 mit meinen 6, 2 ignoriert; Integrationstests grün) |
| meine 6 Review-Tests | grün |

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.0 | Ein neues Lyrics-Widget schreibt nur `kind` (und ggf. `monitors`). Ein Klick in die Vorschau schreibt nur `position`, ein Ziehen ist ein Undo-Schritt. Gesperrte Widgets (Richtlinie) bewegen sich nicht. Schlüssel der anderen Art bleiben unangetastet und unsichtbar. Das Zeichnen schreibt nichts. Die Vorgaben in `lyrics_rows` (0 ms, online an, `word`, `title`) stimmen mit `WallpaperWidget::default` überein, ebenso der Offset-Bereich. |
| Feature-Vollständigkeit | 20 % | 9.0 | Alles Verlangte ist da: beide Arten mit Beschreibung in der Liste, als Tooltip und in der Zeile darunter, die Gruppen *Text* und *Lyrics*, je Art nur die eigenen Optionen, eine verschiebbare Beispielzeile, Schrift-Vorschläge. Die Art eines bestehenden Widgets lässt sich nicht wechseln; das wurde nicht verlangt und fehlt deshalb nicht. |
| Testqualität & Abdeckung | 15 % | 8.8 | Die neuen Tests decken Sichtbarkeit je Art, das Einlesen, Umbruch/Verkleinern und Hinzufügen samt Platzieren ab. Nicht abgedeckt sind Sperre, Undo eines Ziehens und das graue Kursiv ungesetzter Werte. Das prüfen meine Tests (zur Übernahme). |
| Performance / geringe Last | 10 % | 9.0 | Die Lyrics-Vorschau ist still (kein `request_repaint`), die Spurvorschau wird dabei verworfen. Je Frame ein bis wenige Galley-Layouts der Beispielzeile. |
| Codequalität | 10 % | 9.0 | `preview_canvas`, `place_on_click`, `position_editor` und `color_row` sind sauber herausgezogen. Die Lyrics-Zeilen der Leiste werden geteilt statt kopiert. Kein `unwrap`/`expect` im Produktcode. |
| Dokumentation | 10 % | 9.0 | `docs/settings.md` und CHANGELOG beschreiben Zeile, Vorschau und beide Gruppen zutreffend (Bereiche, Vorgaben, LRCLIB-Hinweis, „pausiert = nichts spielt“ passt zum Renderer). Keine Namen anderer Programme in der Oberfläche. |

**Rechnung:** 0.35·9.0 + 0.20·9.0 + 0.15·8.8 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 3.150 + 1.800 + 1.320 + 0.900 + 0.900 + 0.900 = **8.97 ≈ 9.0**

## Status früherer Befunde

Versuch 18 hatte keine offenen Befunde.

## Neue Befunde

| ID | Schwere | Ort | Befund |
|---|---|---|---|
| P6v19-N1 | Niedrig | `crates/settings/src/ui/widget_editor.rs:351-354` | Die Zeile „New widget“ ist ein `ui.horizontal` ohne Umbruch. Seit der Arten-Combo eine feste Breite von 220 pt gegeben wurde, braucht die Zeile rund 665 pt. Darunter wird **Add widget** abgeschnitten (gemessen: bei 560 pt Panelbreite fehlt der Knopf). Bei der Mindestfenstergröße (760 pt, etwa 732 pt Inhalt) passt sie. Mit der Tastatur-Zoomstufe von egui (Strg + „+“, nicht abgeschaltet) wird der Platz aber ab etwa 110 % knapp. `horizontal_wrapped` würde das beheben. |

## Meine Tests (`review-tests/phase-6-attempt-19.rs`)

- `unset_lyrics_choices_are_grey_italics_and_set_ones_are_not`: Ungesetzte Werte (Ausrichtung,
  Reveal, Fallback) erscheinen grau und kursiv. Zahlen, Farbe und Position zeigen die Vorgabe der
  Art in Grau („32 px“, „0.60“, „#ffffff“, „y 0.820“). Gesetzte Werte erscheinen normal.
- `placing_lyrics_writes_only_the_position_and_one_drag_is_one_undo_step`
- `a_locked_lyrics_widget_is_not_moved_by_the_preview`: Richtlinie mit gesperrtem
  `wallpaper.widgets`.
- `keys_of_the_other_kind_stay_hidden_and_untouched`
- `the_lyrics_font_has_suggestions`: Das Muster `wallpaper.widgets[].font_family` greift.
- `the_lyrics_editor_fits_narrow_and_wide_windows` (740 und 1600 pt).

## Nicht geprüft

Keine Programme gestartet, keine Bedienung des Desktops (Vorgabe). Die Optik der Vorschau habe
ich nur im kopflosen egui-Kontext geprüft. Ob sie zum echten Renderer passt (Schrift des Widgets
statt der App-Schrift, Schatten), sieht der Auftraggeber am Bildschirm.

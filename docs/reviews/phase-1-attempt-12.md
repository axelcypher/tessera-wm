# Review Phase 1 – tessera-core (Versuch 12, Nachtrag: eigene Layouts mit Zeilen)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

Kurzes Review von `05bdafa` (Merge `e8c921e`). Geprüft wurden:
- `rows` in `[layouts.<name>]` und der gemeinsame Code beider Achsen (`layout/custom.rs`);
- das neue Resize eigener Layouts (`resize_custom`, `custom_tracks`/`custom_cells`);
- der Editor mit der Wahl Columns/Rows (`settings/src/ui/custom_layout.rs`);
- Doku, Schema und CHANGELOG.

Kriterien und Gewichte wie in Versuch 10. Am Produktcode habe ich nichts geändert.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Spalten-Layouts sind unverändert. Zufällige Resize-Folgen mit wechselnder Fensterzahl und Spiegelung laufen ohne Absturz und ohne Lücken. Abzug für N1 (Resize sehr schmaler Spalten in falscher Richtung) und N2 (Faktoren wirken auf andere eigene Layouts). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 9.0 | Die Spalten bleiben komorebi-kompatibel. Zeilen und Resize gehen über komorebi hinaus; `balance` setzt beides zurück. |
| Testqualität & Abdeckung | 15 % | 9.0 | Spiegeltests Zeile/Spalte, Validierung, Resize an äußeren Kanten, Property-Test mit 20 000 Fällen, WM-Test und Editor-Test. Es fehlen Tests mit konfigurierten Größen unter dem Mindestgewicht und mit dem Wechsel zwischen zwei eigenen Layouts. |
| Performance / geringe Last | 10 % | 9.0 | `plan` wird pro Anordnung neu berechnet; vernachlässigbar. |
| Codequalität | 10 % | 9.0 | Durch `Track`/`Plan` gibt es eine Implementierung für beide Achsen; sie ist klar kommentiert. |
| Dokumentation | 10 % | 8.9 | `configuration.md`, Schema und CHANGELOG stimmen. Abzug: Der Doc-Kommentar von `LayoutParams` verspricht weiter ein eigenes Feld pro Layout-Familie (siehe N2). |

Rechnung: 0.35·8.8 + 0.20·9.0 + 0.15·9.0 + 0.10·9.0 + 0.10·9.0 + 0.10·8.9
= 3.080 + 1.800 + 1.350 + 0.900 + 0.900 + 0.890 = **8.92 ≈ 8.9**

## Status der Befunde aus Versuch 10
P1v10-N1 (Niedrig) war nicht Gegenstand dieses Reviews und ist unverändert.

## Geprüft
1. **Rückwärtskompatibilität:** Die alte `arrange`-Logik aus `c863fe7` habe ich nachgebaut. Für
   20 000 zufällige Spalten-Layouts ohne Faktoren liefert sie dieselben Rechtecke wie der neue
   Code. `split_even` ist `split_weighted` mit Gewichten 1.0.
2. **Grenzen:** Kapazität, Überlauf ohne Tertiär-Spalte und eingeklappte Spalten oder Zeilen
   verhalten sich wie vorher. An den äußeren Kanten ändert ein Resize nichts. Eine Kante zwischen
   Zellen wird erkannt und fällt sonst auf die Kante zwischen Spalten oder Zeilen zurück. `balance`
   setzt `ws.params` ganz zurück (`commands.rs:239-246`). Ausnahme: N1.
3. **`custom_tracks`/`custom_cells`:**
   - Lesezugriffe gehen über `factor()` mit `get`. Ungültige Werte werden zu 1.0, ein falscher
     Index führt also nicht zum Absturz.
   - Schreibzugriffe vergrößern den Vektor vorher.
   - Mein Property-Test mit 20 000 Folgen aus je bis zu 25 Resizes (bei wechselnder Fensterzahl,
     mit Spiegelung) findet keine Lücke, keine Überlappung und keinen nicht endlichen Faktor.
   - Bei geänderter Fensterzahl bleiben die Werte an ihren Positionen stehen. Das ist harmlos.
     Beim Wechsel des Layouts dagegen nicht: N2.
4. **Editor:**
   - Hin und zurück wird verlustfrei konvertiert: `capacity`, `split` und unbekannte Schlüssel
     bleiben erhalten.
   - Die Standardwerte von `split` werden korrekt gespiegelt.
   - Der Wechsel ist ein einziger Undo-Schritt. Undo stellt den Text samt Kommentar exakt wieder
     her, Redo funktioniert.
   - Ausnahme: N3.

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P1v12-N1 – Resize einer sehr schmalen Spalte oder Zeile wirkt in die falsche Richtung**
  (`crates/core/src/layout/resize.rs:237-240`, `:209`).
  - Ursache: `transfer` begrenzt jedes Gewicht nach unten auf ein Zehntel des Durchschnitts.
    Konfigurierte Größen dürfen aber ab 1 % klein sein.
  - Beispiel: `[primary, secondary width = 2]`, Fläche 1000 px. Wer die primäre Spalte um 10 px
    vergrößert, verkleinert sie um 30 px (980 → 950 px); die 2-%-Spalte springt auf 5 %.
  - Abhilfe: das Mindestgewicht auf das kleinere Gewicht des Paars begrenzen.
  - Test: `p1v12_resize_of_a_narrow_track_goes_the_wrong_way`.
- **P1v12-N2 – Resize-Faktoren eines eigenen Layouts verzerren ein anderes**
  (`crates/core/src/layout/mod.rs:239-240`, `:258-263`; `crates/core/src/wm/commands.rs:746-756`).
  - Ursache: Alle eigenen Layouts teilen sich `custom_tracks` und `custom_cells`, indiziert nach
    Position. `set_layout` behält die Werte.
  - Folge: Wer `custom:a` verändert und dann zu `custom:b` wechselt, sieht `b` nicht mehr wie
    konfiguriert. Erst `balance` hilft.
  - Das widerspricht dem Doc-Kommentar „Each layout family has its own field so that switching
    layouts does not distort the proportions of another layout“.
  - Abhilfe: Faktoren beim Wechsel auf ein anderes eigenes Layout zurücksetzen oder nach dem
    Layout-Namen ablegen.
  - Test: `p1v12_factors_of_one_custom_layout_distort_another`.
- **P1v12-N3 – Wechsel bei einer fehlerhaften Datei mit beiden Listen verwirft die vorhandenen
  Zeilen** (`crates/settings/src/ui/custom_layout.rs:77`, `:100`).
  - Folge: Steht beides in der Datei und wählt man „Rows“, ersetzen die konvertierten Spalten die
    vorhandenen `rows`. Undo stellt sie wieder her.
  - Abhilfe: In diesem Fall nur die andere Liste entfernen.
  - Test: `p1v12_switch_with_both_lists_drops_the_rows`.

## Ausgeführte Prüfungen
Toolchain `cargo +1.97.0`:
- `cargo test -p tessera-core -p tessera-settings -p tessera-config`: alles grün.
- `PROPTEST_CASES=20000 cargo test --release -p tessera-core`: grün. Das umfasst
  `random_layouts_tile_area` (fest 20 000 Fälle), `random_sessions_*`, `rv3_*`/`rv4_random_sessions_*`
  und `stack_group_random_sessions_*`. Dass die Fallzahl greift, habe ich geprüft (300 Fälle:
  0.13 s, 20 000 Fälle: 6.6 s).
- Eigene Tests: `review-tests/phase-1-attempt-12.rs` (4 Tests, zwei davon Property-Tests mit je
  20 000 Fällen) und `review-tests/phase-1-attempt-12-settings.rs` (2 Tests). Sie waren
  vorübergehend eingebunden und sind alle grün; die Tests zu N1–N3 belegen das Fehlverhalten.

## Begründung der Note
Die Zeilen sind sauber als zweite Achse desselben Codes umgesetzt. Bestehende Spalten-Layouts
bleiben nachweislich gleich. Das Resize ist robust, auch bei veralteten oder fehlenden Faktoren.
Die drei Befunde sind Randfälle ohne Absturz oder bleibenden Datenverlust, daher **8.9**,
bestanden.

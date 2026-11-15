# Phase 9 – Wallpaper-Widgets (Nachprüfung: P9v9-N1 bis N5), Versuch 10
**Note: 9.2 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachprüfung der Korrekturen zu Versuch 9 (Lyrics als Wallpaper-Widget, Crate `tessera-lyrics`):
Commits `56ae3f1`, `05146ba` und `23a38a9` (`git diff 0bbda7b..23a38a9`). Kriterien und Gewichte
wie in Versuch 9. Produktcode habe ich nicht geändert; meine Tests liegen in
`review-tests/phase-9-attempt-10.rs`.

**Ergebnis:** Alle fünf Befunde sind behoben. Der mittlere Befund N1 ist sauber gelöst: Der Rand
des Bildes richtet sich jetzt nach `GetOverhangMetrics` (Tinte) und nicht mehr nur nach dem
Textblock, dazu kommt ein Zuschlag für Kantenglättung. Die Platzierung bleibt exakt, weil `place`
weiter nur den Block positioniert und der Ursprung im Bild ganzzahlig ist (Fehler höchstens
0.5 px, vorher bis 1 px). Die Fehlerpfade in `draw_widgets` sind richtig getrennt. Status und
Telemetrie bleiben kompatibel: Das Feld `problem` kommt neu hinzu, und `unavailable` ist ein
neuer Zustand. Andere Programme lesen den Zustand nicht aus (geprüft). Es gibt zwei kleine
Restpunkte.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.2 | Überhang bei allen geprüften Schriften, Größen, Skalierungen und Ausrichtungen vollständig im Bild, Platzierung exakt. Ein Geräteverlust beendet den Frame weiterhin sofort, ein Trace-Fehler verdeckt die Lyrics nicht mehr. Temp-Dateien sind eindeutig und werden bei Fehlern entfernt. Abzug: Die erste Anfrage stellen Leiste und Dienst weiter doppelt (N1), und ein gleichzeitiger Trace-Fehler wird nicht geloggt (N2). |
| Feature-Vollständigkeit | 20 % | 9.3 | `fx status` meldet `unavailable` mit Grund (Shader fehlt, Rasterizer fehlt, Bild nicht erzeugt). Der Grund gilt nur für Lyrics-Widgets, Pause hat Vorrang. |
| Testqualität & Abdeckung | 15 % | 9.2 | Neue Unit-Tests für `picture_frame` (auch NaN und Kappung), `clean` an der Grenze, Cache-Neulesen beim Retry, parallele Schreibzugriffe, Telemetrie und Status-JSON. Die Review-Tests aus Versuch 9 sind unverändert übernommen und auf `MAX_CHARS` verschärft. Für `draw_widgets` gibt es keinen Test (braucht eine Surface). |
| Performance / geringe Last | 10 % | 9.3 | Die Bilder sind nur um den Überhang größer. Den Cache liest die Engine nur vor einem Retry erneut, nicht bei jedem Aufruf. |
| Codequalität | 10 % | 9.1 | Die Rahmenrechnung ist als reine Funktion herausgelöst und dokumentiert, `from_cache` entfernt Doppelcode. Kein `unwrap`/`expect` im Produktcode, keine neuen `unsafe`-Blöcke ohne `SAFETY`. |
| Dokumentation | 10 % | 9.1 | `wallpapers.md` nennt `unavailable` und `problem`. Nicht erwähnt ist, dass Leiste und Dienst einen neuen Titel beide bei LRCLIB anfragen. |

**Rechnung:**
0.35 × 9.2 + 0.20 × 9.3 + 0.15 × 9.2 + 0.10 × 9.3 + 0.10 × 9.1 + 0.10 × 9.1
= 3.220 + 1.860 + 1.380 + 0.930 + 0.910 + 0.910 = **9.21 ≈ 9.2**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v9-N1 (Mittel) | behoben | `text.rs:152-164` rechnet die Tinte aus `DWRITE_OVERHANG_METRICS` (`lyrics.rs:299-311` `picture_frame`). Meine Tests: 144 Bilder (Segoe UI, Gabriola, Segoe Script, Palatino × 14/40/96 px × 100 %/175 % × links/mitte/rechts × mit/ohne Schatten) plus umbrochene Skriptschrift bei 200 %. Der Bildrand hat überall Alpha 0. Die gemessene Tinte auf der Surface weicht von der DirectWrite-Tinte um den Block aus `place` horizontal höchstens 0.7 px ab und vertikal höchstens 1.6 px (Hinting). |
| P9v9-N2 (Niedrig) | behoben | `store.rs:160-166`: eigene Temp-Datei je Prozess und Schreibvorgang. Bei einem Fehler wird sie entfernt, verwaiste Dateien räumt `prune` mit ab. Vor einem Retry liest die Engine den Cache neu (`lib.rs:363-368`). Ein Rest bleibt, siehe P9v10-N1. Die Signatur von `due_fetch` hat nur einen Aufrufer (`source.rs:327`), die Leiste nutzt die Quelle unverändert. |
| P9v9-N3 (Niedrig) | behoben | `render.rs:2248-2254`, `widgets.rs:453`, `service.rs:1571/1583`: `unavailable` und `problem`. Getestet in `service/tests.rs`. |
| P9v9-N4 (Niedrig) | behoben | `lyrics.rs:115-125`. Eigener Test über Wortlängen 1–6, verschiedene Leerräume und Präfixe: höchstens `MAX_CHARS`, mindestens `MAX_CHARS - 1`, Präfix des normalisierten Textes, kein Leerzeichen am Ende. |
| P9v9-N5 (Niedrig) | behoben | `render.rs:920-934`: Die Lyrics werden auch nach einem `Failed` der Traces gezeichnet, `Lost` beendet den Frame sofort. Fehlt der Text-Shader, werden umgekehrt die Traces trotzdem gezeichnet. |

## Geprüft

- `cargo +1.97.0 fmt --all -- --check`: sauber.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber. Ebenso `tessera-fx`,
  `tessera-lyrics` und `tessera-bar` mit `--target x86_64-pc-windows-gnu`.
- `cargo +1.97.0 test -p tessera-lyrics -p tessera-fx -p tessera-bar -p tessera-config`: grün
  (971 Tests, 0 Fehler; fx-lib 260 einschließlich `review_p9a9`, lyrics 34).
- Eigene Tests `review-tests/phase-9-attempt-10.rs`, vorübergehend per `#[path]` in
  `crates/fx/src/win/mod.rs` eingebunden und danach zurückgesetzt: 4 grün.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v10-N1 | Niedrig | `crates/lyrics/src/lib.rs:363` | Den Cache liest die Engine nur vor einem Retry neu. Laufen Leiste und Wallpaper-Widget gleichzeitig, fragen beide einen neuen Titel bei LRCLIB an (eine zusätzliche Anfrage je Titel). Das ist harmlos, steht aber nicht in `wallpapers.md`. |
| P9v10-N2 | Niedrig | `crates/fx/src/win/render.rs:931-932` | Scheitern Traces und Lyrics im selben Frame, wird nur der Lyrics-Fehler gemeldet (`texts?` vor `traces?`). Der Trace-Fehler erscheint erst im Log, wenn der Lyrics-Fehler weg ist. |

# Phase 9 – Wallpaper-Widgets (Nachtrag: Homelab-Statuskacheln), Versuch 15
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln), Versuch 15
- **Geprüfter Commit:** `60d13ab` („feat(homelab): tiles look like the homepage's info bar, without a
  card“), geprüft als `git diff 18fd830 60d13ab`
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Eigene Tests:** `review-tests/phase-9-attempt-15.rs` (Produktcode nicht geändert)

## Zusammenfassung

Der Commit setzt die Vorgabe des Auftraggebers um: Die Kacheln sehen aus wie die Info-Leiste der
Homepage (`#hl-info`) und haben keine Hintergrundkarte mehr. Ich habe Layout und Inhalt mit dem CSS
und JS der Info-Leiste (`gitops-homelab/apps/k3s/homepage/values.yaml`, Zeilen 241–368 und
470–620) und mit dem Screenshot verglichen.

- **Maße:** Sie stimmen mit der Info-Leiste überein.
  - Icon 20 px, Abstand 12 px, Spalten 104 px (die zweite mit 1 px Strich und 12 px Einzug).
  - Schrift 12/16 px, Wert 2 px eingerückt, Abstand Wert–Tag 8 px, Mini-Icon 12 px.
  - Balken 4 px mit 2 px Abstand, Zeilenabstand 2 px, Name 4 px unter dem Körper.
  - Crontab-Liste 182 px breit, Zeit 56 px, Zeilenabstand 3,2 px.
- **Farben:** wie auf der Homepage.
  - Text `#e2e8f0`: Die Homepage nutzt `color: slate`, also `--color-200` = slate-200.
  - Tag 60 %, Spur 20 %, Füllung 50 %.
  - Gelb `#fbbf24` (Balken `#f59e0b` bei 85 %), Rot `#f87171` (Balken `#ef4444` bei 85 %).
- **Inhalt je Art:** Er folgt den `RENDER`-Funktionen der Homepage, Zeile für Zeile.
  - Cluster und Glances mit Chip und Modul, „Disks – keine Daten“ in Gelb.
  - Backups: „N überfällig“ mit dem letzten Erfolg als Tag, „keine Warnung“ mit „o. Doku“.
  - Gatus: „alles ok / Ø ms“ oder die Namen in Rot.
  - Argo CD synced/healthy, Komodo „N gestört“ und „N aus“. Dafür ist `down` in `Stacks` jetzt
    von `stopped` getrennt.
- **Trennstriche:** Sie sind wie gewünscht einheitlich. Jeder Strich ist zwei Zeilen hoch
  (46 px · Skalierung) und mittig zum Körper, auch neben drei oder vier Zeilen. Der Körper ist
  mindestens zwei Zeilen hoch. Mein Test prüft das für alle Arten und sechs Skalierungen.
- **Weiterhin gültige Vorgaben:** Jede Kachel bleibt ein eigenes Widget. Gelb ab 85 % und rot ab
  95 % sind unverändert, ebenso Abruf, Klick und Fehlertexte ohne Adresse.
- **Renderer und Vorschau:** Direct2D-Renderer und egui-Vorschau setzen `Shape::Pair` gleich um.
  - Der Wert bleibt ganz, der Tag wird gekürzt. Mit `cut_value` bleibt der Tag ganz (höchstens
    die halbe Breite) und der Wert wird gekürzt.
  - Die Schwelle ist 1 px.
  - Das Wal-Icon füllt Direct2D nativ (`FillGeometry`), egui über `triangles` (Ear Clipping).
  - `Align::Center` ist in beiden umgesetzt.

Neu sind nur niedrige Befunde:

- Eine angefragte, aber unlesbare Longhorn-Abfrage lässt die rechte Spalte wortlos wegfallen. Die
  Homepage zeigt dort „Longhorn – keine Daten“ (N1).
- Der Strich ist nicht auf das Pixelraster gelegt (N2).
- Die Vorschau hat einen festen dunklen Grund, obwohl die Doku eine dunkle Textfarbe empfiehlt
  (N3).
- Englische Wochentage passen voraussichtlich knapp nicht in die 56-px-Zeitspalte (N4).
- Zwei kleine Ungenauigkeiten in der Doku (N5).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | Positiv: Alle Formen liegen bei allen Arten innerhalb der Kachel, geprüft bei Skalierungen 0,5–3 × DPI 1–1,75, mit überlangem Namen, vier Disks, 39 ausgefallenen Endpunkten und im Ladezustand (`shapes_stay_inside_the_tile_at_every_scale`). Werte von Kennzahlen werden nie gekürzt, nur Namenslisten (Gatus, Fehlergrund) geben nach. Ear Clipping ist korrekt: Sterne mit 5–24 Zacken, ein Kamm mit zehn Einkerbungen und der Wal werden in beiden Umlaufrichtungen genau einmal überdeckt (n−2 Dreiecke, gleiche Orientierung, Fläche = Schuhbändel). Entartete Eingaben (0–2 Punkte, kollinear, NaN) führen nicht zu Panik. Der Fehlerzustand ist rot „–/Fehler“, darunter Grund und „seit“, ohne Adresse (unverändert). Laden: „…“ und eine leere Zeile, wie auf der Homepage. Alle `unsafe`-Blöcke in `tiles.rs` haben `// SAFETY:`, kein `unwrap`/`expect` außerhalb von Tests. Abzüge: Der Strich liegt bei manchen Skalierungen zwischen zwei Pixeln und wirkt dort blasser (N2). Englische Zeiten mit „Mon“/„Wed“ werden voraussichtlich mit „…“ gekürzt (N4). `draw_layout` verwirft einen Fehler beim Anlegen des Pinsels stillschweigend (`tiles.rs:370`, unbedeutend). |
| Feature-Vollständigkeit | 20 % | 8.9 | Keine Karte. Maße, Farben, Icons (aus den SVG-Pfaden der Homepage, Bögen als Polygone, Wal mit richtigem Seitenverhältnis 1252 : 754,7) und Inhalte je Art entsprechen der Info-Leiste. Die Trennstriche sind einheitlich, wie verlangt. Jede Kachel bleibt ein eigenes Widget; der Name steht mittig unter der ganzen Kachel. Bewusste und vertretbare Abweichungen: „2 Warnungen“ (Homepage: „2 Warnung“), Fehlergrund in der zweiten Zeile, englische Texte. Abzug: Fehlende Longhorn-Daten werden nicht wie auf der Homepage als „Longhorn – keine Daten“ in Gelb gezeigt. Die Kachel wird dann ohne Hinweis schmaler (N1). |
| Testqualität & Abdeckung | 15 % | 8.7 | Neue Layout-Tests prüfen Größe, Strichlage (auch neben drei Zeilen), Balken, Farben, Mini-Icons, Liste, `cut_value`, Icon-Grenzen und das Ear Clipping am L und am Wal. Die View-Tests decken jede Art ab, dazu Fehler und Laden. Der Direct2D-Test prüft „größtenteils durchsichtig, etwas gezeichnet“. Lücken: Die gleiche Umsetzung von `Pair` in Direct2D und egui ist nur durch Lesen belegt. Die egui-Vorschau wird nur mit Komodo gerendert, den gefüllten Wal zeichnet dort kein Test. Ein Test über alle Skalierungen und Grenzen fehlte; das holen meine Tests nach. |
| Performance / geringe Last | 10 % | 9.2 | Gerastert wird weiter nur bei Änderungen; ohne Karte gibt es weniger deckende Pixel. Direct2D füllt den Wal nativ. Die egui-Vorschau trianguliert ihn je Frame, bei 95 Punkten vernachlässigbar. Die Textformate werden je `Pair` neu angelegt, aber nur beim Rastern. |
| Codequalität | 10 % | 9.0 | `Metric` ist schlanker (`tag`, `mini`, `long`); `hint` und `label_tone` entfallen, ebenso die ungenutzten Wörter. `Shape::Pair` beschreibt die Regel einmal, und beide Maler setzen sie gleich um. Die Konstanten in `layout.rs` sind benannt und kommentiert, die Modul-Doku nennt die Quelle (`#hl-info`). `triangles` ist knapp und erklärt den Grenzfall (Punkt auf Kante blockiert). Kleinigkeit: `text_layout` mit `trim: bool` und die Fehlerbehandlung in `draw_layout` wirken nicht ganz einheitlich. |
| Dokumentation | 10 % | 8.6 | `wallpapers.md` hat den neuen Absatz „Look“, die Tabelle „What each tile asks“ je Art, Breiten 136/252/214, Farben und `opacity`, Laden und Fehler. `configuration.md`, Schema-Beschreibung, CHANGELOG und HANDOFF (Prüfpunkt „sieht aus wie die Info-Leiste“) sind gepflegt. Abzüge: „columns of two or three rows“, obwohl eine Glances-Kachel bis zu vier Disks zeigt. Die Modul-Doku sagt, die Namen lägen „unless a column has more rows“ auf einer Linie; eine Crontab-Liste mit drei Jobs ist aber 86 statt 78 px hoch (N5). Die Empfehlung `#1e293b` ist in der Vorschau nicht prüfbar (N3). |

**Rechnung:**
0.35 × 8.9 + 0.20 × 8.9 + 0.15 × 8.7 + 0.10 × 9.2 + 0.10 × 9.0 + 0.10 × 8.6
= 3.115 + 1.780 + 1.305 + 0.920 + 0.900 + 0.860 = **8.880 ≈ 8.9**

## Status früherer Befunde

Die Befunde von Versuch 14 sind in `9176832` (vor dem geprüften Commit) behoben. Ich habe sie im
aktuellen Stand nachgesehen.

| ID | Status | Beleg |
|---|---|---|
| P9v14-N1 (Niedrig) | behoben | `docs/wallpapers.md:1385-1393`: Die Tabelle „What each tile asks“ ist wieder zusammenhängend. Der Absatz zu backup-ui steht dahinter (`:1395`). |
| P9v14-N2 (Niedrig) | behoben | `crates/fx/src/homelab.rs:31-35`: Eine Kachel mit `opacity = 0` wird weder gezeichnet noch abgefragt. Der Status meldet „opacity is 0“ (`wallpapers.md:1426`, `:1448`), mit Test in `homelab.rs:250`. |
| P9v14-N3 (Niedrig) | behoben | `crates/config/src/widget.rs:78-79`: „three jobs, those that failed or were missed first (in red), then the next ones“, auch im Schema. |
| P9v14-N4 (Niedrig) | behoben | `crates/homelab/src/view.rs:277-278`: Der Kommentar von `ago_en` sagt jetzt „in whole units of the largest unit that fits“. |
| P9v14-N5 (Niedrig) | weitgehend behoben | `crates/homelab/src/fetch.rs:399-426`: Der Host wird ohne Beachtung der Groß- und Kleinschreibung ersetzt. Nicht umgesetzt ist das Ersetzen nur an Wortgrenzen; ein sehr kurzer Host könnte also Wörter des Grundes treffen. Heute ohne Wirkung, weil WinHTTP-Fehler den Host nicht nennen. Nicht weiter bewertet. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert; der Befund bleibt wie in Versuch 12 offen. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -j 2 --no-deps -p tessera-fx -p tessera-homelab -p tessera-config --lib --tests -- -D warnings`:
  sauber.
- `cargo clippy -j 2 --no-deps -p tessera-settings --lib -- -D warnings`: sauber.
- `cargo clippy -j 2 --no-deps --target x86_64-pc-windows-gnu -p tessera-settings -p tessera-fx
  -p tessera-homelab -p tessera-config --all-targets -- -D warnings`: sauber, nur die bekannten
  windres-Hinweise.
- `cargo test -j 2 -p tessera-homelab -p tessera-config`: grün (config 303 Tests und die
  Integrationstests, homelab grün).
- `cargo test -j 2 -p tessera-fx --lib`: 252 grün, 1 bekannter Fehlschlag
  (`service::tests::deciding_never_waits_for_media_files`).
- `cargo test -j 2 -p tessera-settings --lib`: 464 grün, 1 ignoriert.
- **Direct2D-Renderer** (`crates/fx/src/win/tiles.rs`): gelesen und für das Windows-Ziel gebaut,
  nicht ausgeführt.
  - `Pair` mit und ohne `cut_value` passt zu `put_pair` in `tile_editor.rs:97-120`.
  - `FillGeometry` mit `D2D1_FIGURE_BEGIN_FILLED`, geschlossene Figur.
  - `DWRITE_TEXT_ALIGNMENT_CENTER` für den Namen.
  - `GetMetrics` für die Breite des Werts. Ein zu breiter Wert lässt keinen Platz für den Tag und
    wird abgeschnitten, in beiden Malern gleich.
- **Vergleich mit der Info-Leiste:** CSS `#hl-info` (`values.yaml:241-368`) und `RENDER`
  (`values.yaml:479-612`) Zeile für Zeile, dazu Screenshot und das PIL-Bild der neuen Layouts. Die
  Icon-Polygone habe ich gegen die SVG-Pfade geprüft (Bogen von backup, Rundungen von argo,
  Wal-Umriss ohne Löcher, Seitenverhältnis).
- **Eigene Tests:** `review-tests/phase-9-attempt-15.rs`, vorübergehend per `#[path]` in
  `crates/fx/src/lib.rs` eingehängt und danach zurückgesetzt. 7 grün, Clippy und rustfmt sauber.
  Übernahme: als `crates/fx/src/review_p9a15.rs` mit `#[cfg(test)] mod review_p9a15;` in
  `crates/fx/src/lib.rs`. Die Tests brauchen nur die öffentliche API von `tessera-homelab` und
  passen daher auch nach `crates/homelab/tests/`.
  - Fünf prüfen das Soll:
    - Striche sind zwei Zeilen hoch und mittig, bei allen Arten und Skalierungen.
    - Das Raster der Info-Leiste mit genauen Rechtecken.
    - Alle Formen liegen innerhalb der Kachel.
    - Nur Namenslisten werden gekürzt.
    - Ear Clipping an Sternen, Kamm und Wal in beiden Richtungen.
  - Zwei belegen P9v15-N1 und N2.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v15-N1 | Niedrig | `crates/homelab/src/view.rs:328` | Ist `longhorn = true` (Standard) und die Longhorn-Abfrage scheitert oder ist unlesbar, ist `Cluster::longhorn` `None`. Die rechte Spalte fällt dann wortlos weg, und die Kachel wird von 252 auf 136 px schmaler; bei einem Anker rechts oder in der Mitte verschiebt sie sich. Die Homepage zeigt hier „Longhorn – keine Daten“ in Gelb (`values.yaml:542-544`), Tessera tut das bei Glances ohne Disks schon genauso. Beleg: `finding_a_missing_longhorn_drops_its_column`. Vorschlag: In `Cluster` unterscheiden, ob Longhorn angefragt war (etwa `Option<Result<Storage, _>>` oder ein Merker), und dann „Longhorn / keine Daten“ in `Tone::Warn` zeigen. |
| P9v15-N2 | Niedrig | `crates/homelab/src/layout.rs:274-275` | Der Strich ist `max(1, s)` px breit, aber `x * s` wird nicht auf ganze Pixel gerundet. Bei Skalierung 0,625 (0,5 × 125 % DPI) liegt er bei x = 92,5 und wird über zwei Pixelspalten mit halber Deckkraft verteilt. Bei 1,25 ist er 1,25 px breit. Da die Spur nur 20 % deckt, wirkt der Strich dann blasser oder breiter als in anderen Kacheln; das widerspricht leicht dem Wunsch „einheitlich“. Beleg: `finding_rules_can_fall_between_pixels`. Vorschlag: `x` und die Breite des Strichs auf ganze Pixel runden, ebenso y und Höhe. |
| P9v15-N3 | Niedrig | `crates/settings/src/ui/widget_editor/tile_editor.rs:224`, `crates/settings/src/ui/widget_editor.rs:495`, `docs/wallpapers.md:1358`, `crates/config/src/widget.rs:597-598` | Die Doku empfiehlt für helle Wallpaper eine dunkle Textfarbe wie `#1e293b`. Beide Vorschauen (Monitor und „At its real size“) haben aber einen festen dunklen Grund (`#1b233a` bis `#0b0d14`). Mit der empfohlenen Farbe ist die Kachel dort kaum sichtbar (Kontrast etwa 1,1 : 1). Vorschlag: Den Grund der Vorschau nach der Helligkeit von `color` wählen (hell bei dunkler Schrift) oder umschaltbar machen. |
| P9v15-N4 | Niedrig | `crates/homelab/src/layout.rs:42`, `crates/homelab/src/view.rs:209` | Die Zeitspalte der Liste ist wie auf der Homepage 56 px breit, die Homepage zeigt aber nur deutsche Kürzel und lässt die Zeit überlaufen (`overflow` sichtbar). Tessera kürzt mit „…“. Nach den Breiten von Segoe UI bei 12 px ergeben „Mon 14:53“ und „Wed 14:53“ etwa 57–58 px, würden also zu „Mon 14:5…“. Deutsch („Mi 14:53“, etwa 47 px) passt. Nicht ausgeführt, nur rechnerisch. Vorschlag: Die Zeit nicht kürzen (wie den Wert eines `Pair`) oder die Spalte für Englisch etwas breiter machen. |
| P9v15-N5 | Niedrig | `docs/wallpapers.md:1303`, `crates/homelab/src/layout.rs:8-9` | (a) „columns of two or three rows“: Eine Glances-Kachel zeigt bis zu vier Disks (`MAX_DISKS = 4`, `data.rs:393`), also bis zu vier Zeilen. (b) Laut Modul-Doku liegen die Namen nebeneinander stehender Kacheln auf einer Linie, „unless a column has more rows“. Eine Crontab-Liste mit drei Jobs (3 × 16 + 2 × 3,2 = 54,4 px) ist aber auch ohne mehr Zeilen höher als 46 px: Die Kachel ist 86 statt 78 px hoch, ihr Name liegt 8 px tiefer. Vorschlag: „two to four rows“ und den Crontab-Fall in Doku oder Modulkommentar nennen. Alternativ die Liste auf 46 px bringen; drei Zeilen à 14 px mit 2 px Abstand ergäben 46 px. |

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v15-N1 (Longhorn „keine Daten“ wie auf der
Homepage) und P9v15-N2 (Strich auf ganze Pixel), weil beide die Vorgabe „sieht aus wie die
Info-Leiste, Trennstriche einheitlich“ unmittelbar betreffen. Die übrigen sind Doku und Komfort.

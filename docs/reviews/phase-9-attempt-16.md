# Phase 9 – Wallpaper-Widgets (Nachtrag: Homelab-Statuskacheln), Versuch 16
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln), Versuch 16
- **Geprüfte Commits:** geprüft als `git diff 60d13ab 1a2a2f7`
  - `cb667be` („fix(homelab): findings of review phase 9 attempt 15“)
  - `1a2a2f7` („feat(homelab): rules as high as the body, tiles of a surface equally tall“)
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Eigene Tests:** `review-tests/phase-9-attempt-16.rs` (Produktcode nicht geändert)

## Zusammenfassung

**`cb667be`** behebt die fünf niedrigen Befunde aus Versuch 15, alle sauber:

- **N1:** Longhorn „keine Daten“ in Gelb. Die Kachel behält ihre zwei Spalten.
- **N2:** Der Strich liegt auf ganzen Pixeln, in x und in der Breite.
- **N3:** Die Vorschau hat einen hellen Grund, wenn die Schrift dunkel ist.
- **N4:** Englische Wochentage sind zweistellig.
- **N5:** Die Doku sagt jetzt „two to four rows“. Der Crontab-Fall erledigt sich durch die
  gemeinsame Höhe.

Die Review-Tests von Versuch 15 sind als `crates/fx/src/review_p9a15.rs` übernommen. Die Belege
für die Befunde prüfen jetzt die Korrekturen.

**`1a2a2f7`** zieht die Änderung der Homepage nach (gitops-homelab #129). Auf der Homepage
gilt:

- Die Spalten strecken sich auf die Höhe der Kachel (`.hl-body { align-items: stretch }`).
- Die Werte stehen mittig (`.hl-col { justify-content: center }`).
- Das Icon steht mittig (`align-self: center`).
- Die Kacheln einer Zeile sind so hoch wie die höchste (`.hl-slot { display: flex }`,
  `#hl-info { align-items: stretch }`).

Tessera setzt das so um:

- **Gemeinsame Höhe:** `tile_requests` bestimmt den höchsten Körper (`tile_body`) über alle
  gezeichneten Kacheln einer Oberfläche. Das sind die Kacheln, die aktiviert, nicht durchsichtig
  und mit brauchbarer `url` sind.
- **Layout:** Jede Kachel bekommt die gemeinsame Höhe über `TileRequest::within` →
  `tile_layout_in` → `layout_in`.
- **Strich:** Er beginnt bei `PAD_Y` und spannt den ganzen Körper.
- **Mittig:** Spalten und Icon sind im Körper zentriert. Der Name liegt auf einer Linie.
- **Robust:** Fremde Höhen werden begrenzt. NaN, negative und unendliche Werte zählen als 0,
  Werte über `MAX_BODY` (238 px) werden gekappt. Die eigene Höhe ist immer die Untergrenze.

Ich habe gegen das CSS (`values.yaml:241-345`) und den Diff von #129 geprüft. Das Verhalten
stimmt überein, mit einer bewussten und dokumentierten Abweichung:

- Tessera teilt die Höhe je Oberfläche, die Homepage je Flex-Zeile.
- Die Vorschau der Einstellungs-App zeigt eine Kachel allein in eigener Höhe.

Der Direct2D-Renderer braucht keine Änderung, weil er die Rechtecke so zeichnet, wie sie kommen
(`FillRectangle`). Die Positionen (`place`) sind ganzzahlig, der Strich bleibt also scharf.

Neu sind nur niedrige Befunde:

- **N1:** Die Doku verspricht „every line on the monitor has the same length“. Das gilt nur bei
  gleicher `scale`, weil die Höhe bei 100 % geteilt wird.
- **N2:** Ein veralteter Kommentar und eine ungenaue Begründung in `layout.rs`, dazu zwei nicht
  umbrochene Doku-Zeilen.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | **Positiv:** Die gemeinsame Höhe kommt nur aus gezeichneten Kacheln. Mein Test belegt: Ein deaktivierter, durchsichtiger oder adressloser Host mit vier Disks streckt die Gatus-Kachel nicht. Begrenzung: `body.clamp(0, MAX_BODY)`, NaN und ∞ zählen als 0, die eigene Höhe (`body_of`) ist die Untergrenze (Tests mit `1e9` und `NaN` in `layout.rs`). `MAX_BODY` (zehn Zeilen) begrenzt nie einen echten Inhalt; das Maximum sind vier Disks mit 94 px. Alle Kacheln einer Oberfläche sind gleich hoch, bei allen Arten, im Ladezustand, im Fehler und neben einer Crontab-Liste von 54,4 px. Der Strich spannt `PAD_Y … PAD_Y + body`, die Namen liegen auf einer Linie, das Icon und kürzere Spalten sitzen mittig (meine Tests, DPI 1,0–1,75). Der Strich liegt in x und Breite auf ganzen Pixeln, die Kachel selbst auf ganzen Pixeln (`place` rundet). Die Korrekturen von N1 und N4 sind richtig: `longhorn_asked` kommt aus `q.longhorn` und gilt auch, wenn die Anfrage scheitert (`fetch.rs:452`); „We 14:53“ hat 8 Zeichen. Kein `unwrap`/`expect` außerhalb von Tests, kein neuer `unsafe`-Code. **Abzug (gering):** y und Höhe des Strichs sind nicht gerundet. Bei 125 % liegen die Enden auf halben Pixeln (7,5 bzw. 65), für alle Kacheln gleicher Skalierung gleich. |
| Feature-Vollständigkeit | 20 % | 9.1 | Die Änderung der Homepage ist vollständig nachgezogen: gestreckte Spalten, Werte und Icon mittig, gemeinsame Höhe der Kacheln, Strich über den ganzen Körper. Jede Kachel bleibt ein eigenes, frei platzierbares Widget; die Höhe wird nur beim Zeichnen abgeglichen. Die Trennstriche sind einheitlich: gleich lang auf einer Oberfläche, gleich scharf. Longhorn „keine Daten“ entspricht `values.yaml:537`. Es gibt keine Hintergrundkarte. Vertretbare Abweichungen: Die Höhe wird je Oberfläche geteilt statt je Flex-Zeile. Die Einstellungs-Vorschau zeigt die eigene Höhe, wie dokumentiert; sie kennt die anderen Kacheln nicht. |
| Testqualität & Abdeckung | 15 % | 8.8 | **Vorhanden:** `layout.rs` prüft geteilte Höhe, Strich, Zentrierung, Kappung und NaN. `homelab.rs` prüft zwei Kacheln einer Oberfläche (Gatus wird neben einem Host mit drei Disks so hoch wie er, allein bleibt sie bei eigener Höhe). Dazu kommen der View-Test für Longhorn „keine Daten“ und „nicht angefragt“, der Fetch-Test für `longhorn_asked` bei gescheiterter Anfrage, der Test für zweistellige Wochentage und `dark_figures`. Der Strich-Test aus Versuch 15 ist sinnvoll angepasst: Er prüft Start bei `PAD_Y` und Mitte am Icon, das ergibt genau die Körperhöhe. **Lücken:** Ein Test, dass nicht gezeichnete Kacheln die Höhe nicht beeinflussen, fehlte. Ebenso fehlten alle Arten gemeinsam, Laden und Fehler in der gemeinsamen Höhe sowie die Zentrierung kürzerer Spalten. Meine Tests holen das nach. Dass die Vorschau den hellen Grund wirklich malt, prüft kein Render-Test, nur die Entscheidung `dark_figures`. |
| Performance / geringe Last | 10 % | 9.1 | Gerastert wird weiter nur bei Änderung, je Kachel gecacht (`draw_tiles` vergleicht `TileRequest`). Ändert sich der höchste Körper, etwa durch eine Disk mehr, einen Fehler oder einen Knoten, werden alle Kacheln der Oberfläche neu gerastert. Mein Test belegt: Bleibt die Höhe gleich, behalten die anderen ihr Bild. Das ist selten und bei einer Handvoll Kacheln vertretbar; die Homepage verhält sich ebenso. `tile_view` wird je Kachel zweimal gebaut (Höhe und Layout), aber nur bei `tiles_dirty`. Das ist vernachlässigbar. |
| Codequalität | 10 % | 9.0 | Klar gegliedert. `drawn` fasst die Bedingung „wird gezeichnet“ einmal zusammen und dient Höhe und Anfrage gleichermaßen. `layout`/`tile_layout`/`TileRequest::of` delegieren an die `…_in`-Varianten mit 0, es gibt keine doppelte Logik. `body_of` ersetzt den inline berechneten Körper. Die Vorschau-Hilfe `preview_caption` nimmt jetzt eine Farbe, die anderen Vorschauen sind mitgezogen. Kleinigkeiten: Der Kommentar von `BODY` (`layout.rs:53`) sagt noch, die Striche seien zwei Zeilen hoch. „At most a screen's height“ (`layout.rs:277`) beschreibt 238 px bei 100 % ungenau (N2). |
| Dokumentation | 10 % | 8.7 | `wallpapers.md` erklärt im Absatz „Look“ die gemeinsame Höhe, die Spannweite (alle Monitore bei einem überspannenden Wallpaper), die eigene Höhe in der Vorschau und Longhorn „no data“. Modul-Doku von `layout.rs`, Doku von `tile_requests`, `tile_layout_in` und `layout_in`, CHANGELOG und `docs/reviews/README.md` (Versuch 15 eingetragen, Offene Punkte) sind gepflegt. **Abzüge:** „every line on the monitor has the same length“ gilt nur bei gleicher `scale` (N1). Zwei Zeilen sind nicht umbrochen (147 und 135 Zeichen), dazu der veraltete Kommentar (N2). |

**Rechnung:**
0.35 × 9.1 + 0.20 × 9.1 + 0.15 × 8.8 + 0.10 × 9.1 + 0.10 × 9.0 + 0.10 × 8.7
= 3.185 + 1.820 + 1.320 + 0.910 + 0.900 + 0.870 = **9.005 ≈ 9.0**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v15-N1 (Niedrig) | behoben | Es gibt ein neues Feld `Cluster::longhorn_asked` (`data.rs:49-50`). In `fetch.rs:452` kommt es aus `q.longhorn`, also auch bei gescheiterter Longhorn-Anfrage ohne Body. `view.rs:329-334` zeigt dann „Longhorn / keine Daten“ in `Tone::Warn`, wie `values.yaml:537`. Ist Longhorn nicht angefragt, gibt es weiter keine Spalte. Die Kachel bleibt 252 px breit (`review_p9a15::a_missing_longhorn_is_said_in_yellow`, Fetch-Test `fetch.rs:685`). |
| P9v15-N2 (Niedrig) | behoben | `layout.rs:295`: `(x * s).round()` und `(RULE * s).round().max(1.0)`. Der Test `rules_lie_on_whole_pixels` prüft alle Arten und Skalierungen (bei 0,625 jetzt x = 93). Nicht umgesetzt ist das ebenfalls vorgeschlagene Runden von y und Höhe. Bei 125 % liegen die Enden auf halben Pixeln, für alle Kacheln gleich. Nicht weiter bewertet. |
| P9v15-N3 (Niedrig) | behoben | `tile_editor.rs:62-65`: `dark_figures` nach relativer Helligkeit unter 128. Dann bekommt die Monitor-Vorschau `LIGHT_GROUND` `#cbd5e1` (`:212-215`), ebenso „At its real size“ (`:241`). Ring und Beschriftung werden dunkel. Mit `#1e293b` ergibt das etwa 10 : 1 Kontrast. Test `dark_figures_get_a_light_ground`. |
| P9v15-N4 (Niedrig) | behoben | `view.rs:210`: Die englischen Tage sind zweistellig („Mo“, „Tu“, „We“ …), wie die deutschen. „We 14:53“ hat 8 Zeichen, rechnerisch etwa 51 px statt 58 px, und passt in 56 px. Tests in `view.rs` und in meinem Testmodul für alle sieben Tage. |
| P9v15-N5 (Niedrig) | behoben | (a) `wallpapers.md:1303`: „two to four rows“. (b) Ist durch die gemeinsame Höhe gegenstandslos: Eine Crontab-Liste mit drei Jobs (54,4 px) macht die anderen Kacheln gleich hoch, die Namen liegen auf einer Linie (mein Test `loading_error_and_list_tiles_share_the_height`). |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -j 2 --no-deps -p tessera-fx -p tessera-homelab -p tessera-config --lib --tests -- -D warnings`:
  sauber.
- `cargo clippy -j 2 --no-deps -p tessera-settings --lib -- -D warnings`: sauber.
- `cargo clippy -j 2 --no-deps --target x86_64-pc-windows-gnu -p tessera-settings -p tessera-fx
  -p tessera-homelab -p tessera-config --all-targets -- -D warnings`: sauber, nur die bekannten
  windres-Hinweise.
- `cargo test -j 2 -p tessera-homelab -p tessera-config`: grün (homelab 31, config 303 und die
  Integrationstests).
- `cargo test -j 2 -p tessera-fx --lib`: 260 grün, 1 bekannter Fehlschlag
  (`service::tests::deciding_never_waits_for_media_files`).
- `cargo test -j 2 -p tessera-settings --lib`: 465 grün, 1 ignoriert.
- **Vergleich mit der Homepage:**
  - CSS `#hl-info` (`values.yaml:241-345`) und Diff von gitops-homelab `36aac68` (#129).
  - Der Strich der Homepage (`border-left` an `.hl-col + .hl-col`) spannt die gestreckte Spalte,
    also von der Polsterung der Kachel (6 px) bis zum Namen. Das entspricht
    `[PAD_Y, PAD_Y + body]`.
- **Direct2D-Renderer** (`crates/fx/src/win/tiles.rs`, `render.rs:2556-2568`, `:1016-1043`):
  gelesen, für das Windows-Ziel gebaut, nicht ausgeführt.
  - `tile_requests` wird je Oberfläche mit deren `sp.widgets` gerufen.
  - Neu gerastert werden nur geänderte `TileRequest`s.
  - Der Strich wird als `FillRectangle` gezeichnet. Eine Anpassung ist nicht nötig.
- **Einstellungs-App:** Die Vorschau nutzt `tile_layout` mit eigener Höhe, so dokumentiert. Den
  dunklen Grund malt `preview_canvas`, darüber bei dunkler Schrift `LIGHT_GROUND`. Die anderen
  Vorschauen (Trace, Lyrics) übergeben die bisherigen Weißtöne unverändert.
- **Secrets:** In Logs, Status und Fehlern nichts Neues. `longhorn_asked` ist ein Merker ohne
  Inhalt.
- **Eigene Tests:** `review-tests/phase-9-attempt-16.rs`, in einem eigenen Worktree als
  `crates/fx/src/review_p9a16.rs` eingehängt. Der Arbeitsbaum des Repos blieb unverändert.
  **7 grün**, Clippy (`--lib --tests -D warnings`) und `cargo fmt --check` sauber. Übernahme: als
  `crates/fx/src/review_p9a16.rs` mit `#[cfg(test)] mod review_p9a16;` in `crates/fx/src/lib.rs`.
  - Sechs prüfen das Soll:
    - Alle Arten und ein Host mit vier Disks auf einer Oberfläche, bei vier DPI-Stufen: gleiche
      Höhe, Strich über den Körper auf ganzen Pixeln, Namen auf einer Linie.
    - Nicht gezeichnete Kacheln strecken nicht.
    - Laden, Fehler und Crontab-Liste in der gemeinsamen Höhe, Icon mittig.
    - Kürzere Spalten sitzen mittig.
    - Englische Tage sind zweistellig.
    - Neu gerastert wird nur, wenn sich die Höhe ändert.
  - Einer belegt P9v16-N1 (`finding_tiles_of_other_scale_have_rules_of_other_length`).

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v16-N1 | Niedrig | `docs/wallpapers.md:1306-1308`, `crates/homelab/src/layout.rs:10`, `crates/fx/src/homelab.rs:113-115` | Die Doku verspricht: „every line on the monitor has the same length and the names line up“. Geteilt wird aber die Körperhöhe bei 100 %. Jede Kachel multipliziert sie mit ihrer eigenen `scale` (und im Span-Modus mit der DPI ihres Monitors). Eine Kachel mit `scale = 1.5` neben einer mit 1.0 hat 69 statt 46 px lange Striche, und ihr Name liegt woanders (Beleg: `finding_tiles_of_other_scale_have_rules_of_other_length`). Das Verhalten ist vertretbar, denn eine größere Kachel soll größer sein; die Aussage ist aber zu absolut. Vorschlag: „at the same `scale`“ ergänzen. |
| P9v16-N2 | Niedrig | `crates/homelab/src/layout.rs:53`, `crates/homelab/src/layout.rs:277`, `docs/wallpapers.md:1308`, `docs/wallpapers.md:1311` | (a) Der Kommentar von `BODY` sagt noch „the rules between columns are that high“. Seit `1a2a2f7` sind die Striche so hoch wie der (geteilte) Körper. (b) „At most a screen's height“ begründet `MAX_BODY` ungenau: Er ist zehn Zeilen, also 238 px bei 100 %. Gemeint ist eine Obergrenze gegen fehlerhafte Werte. (c) Zwei Zeilen im Absatz „Look“ sind nach dem Einfügen nicht umbrochen (147 und 135 Zeichen, der Rest der Datei bricht bei etwa 100 um). |

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v16-N1 (Doku-Aussage auf gleiche `scale`
einschränken) und P9v16-N2 (Kommentare und Umbruch). Optional: y und Höhe des Strichs ebenfalls
auf ganze Pixel legen (Rest von P9v15-N2).

# Phase 9 – Wallpaper-Widgets (Nachtrag: Vorschau neben den Einstellungen, alle Widgets, Überlappungen), Versuch 22
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5) · Schulnote 1,7

- **Phase:** 9 (Nachtrag Widget-Editor: „Positionieren und Vorschau gleichzeitig sichtbar, die
  Vorschau zeigt alle anderen Widgets, Überlappungen erkennbar“), Versuch 22
- **Geprüfter Commit:** `cac66f6` („feat(settings): widget preview beside the settings, with
  every widget and overlaps“) auf `claude/project-thread-pshc4m`, geprüft als
  `git diff 08a37bf cac66f6` (Basis `dev`).
- **Reviewer:** Claude-Review-Agent, Reasoning high
- **Maßstab:** Auftrag des Nutzers (übersetzt): „Die Oberfläche zum Konfigurieren der Widgets ist
  schlecht. Ich muss nach unten scrollen, um die Kachel zu positionieren, und sehe dann die
  Vorschau nicht. Andere Widgets sind nicht sichtbar, ich sehe also keine Überlappungen.“
  Kriterien und Gewichte wie in den früheren Berichten der Phase 9.
- **Eigene Tests:** `review-tests/tessera-phase-9-attempt-22/` (zwei Dateien, 14 Tests).
  Produktcode nicht geändert.

## Zusammenfassung

Der Commit erfüllt den Auftrag. Ab etwa 1070 Punkten Breite hat die Seite zwei Spalten, die
jeweils selbst scrollen. Links stehen die Liste und die Einstellungen, rechts die Vorschau. Die
Zeilen zum Platzieren (Position, Anker und Größe, Richtung und Höhe, Ausrichtung und
Maximalbreite) stehen direkt unter der Vorschau. Darunter ist alles eine Spalte, mit der
Vorschau zwischen Liste und Einstellungen. Die Vorschau zeigt alle Widgets des gewählten
Monitors: das gewählte voll, die anderen gedimmt. Jede Fläche ist umrandet. Überlappungen sind
rot gefüllt, ihre Ränder rot. Die Zeile unter der Vorschau nennt die Überlappungen, die Liste
markiert sie mit ⚠ und einem Tooltip. Ein Klick wählt ein anderes Widget, Ziehen verschiebt es
in einem Undo-Schritt. Ohne Fenstermanager stehen Platzhalter von 1920 × 1080 für Monitor 0
und jede genannte Nummer.

Die neue reine Logik `widget_area` ist sauber und robust. Der Schnitt nach Sutherland–Hodgman
stimmt mit Referenzflächen überein, auch bei verschachtelten, gedrehten und entarteten Polygonen.
Werte wie `nan` oder `inf` aus der Datei ergeben endliche Flächen. Die Flächen folgen den
Renderern: Kacheln über dieselbe Funktion `tessera_homelab::layout::place`, Lyrics nach den
Regeln von `tessera_fx::lyrics::place`, die Spur über `TraceSettings` und dieselbe Begrenzung
der Auslenkung (±`amplitude` × Monitorhöhe).

Eine mittlere Schwäche betrifft genau das Verschieben, um das es dem Nutzer geht. Das Ziehen
rechnet mit der gespeicherten Position, nicht mit der Stelle, an der die Kachel gezeichnet wird.
Eine Kachel am rechten oder unteren Rand folgt dem Zeiger deshalb erst nach bis zu einer
Kachelbreite (P9v22-N1). Dazu kommen fünf niedrige Befunde.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.4 | **Positiv:** Der Schnitt ist richtig. Die Orientierung des Schnittpolygons ist egal, und ein Polygon ohne Fläche schneidet nichts aus, weil `f32::signum(0.0)` 1 ist. `cross` teilt nie durch 0, denn es wird nur bei verschiedenen Seiten aufgerufen. `MIN_OVERLAP` von 1 px² schließt Kacheln aus, die nur eine Kante teilen. Nicht endliche Werte: `place` setzt 0 ein, Lyrics und Spur nehmen den Standard. Bei `thickness = nan` gibt `max` den Punkt zurück, eine Spur ohne Fläche überlappt nichts (meine Tests). Die Lyrics-Fläche ist eine obere Schranke für den echten, schmaleren Textblock: Bei allen drei Ausrichtungen liegt der eingeschobene schmale Block im eingeschobenen breiten. Treffertest: das gewählte Widget zuerst, dann die anderen von oben, mit 3 Punkten Spielraum und mindestens 16 Punkten Greiffläche. Gesperrte Position wird nicht geschrieben. Ein Klick, der nur wählt, schreibt nichts. Das Ziehen ist ein Undo-Schritt. **Abzüge:** Das Ziehen verliert den Greifpunkt am Rand (P9v22-N1, mittel). Ein Klick auf das gewählte Widget verschiebt es (P9v22-N2). Der Lyrics-Text der Vorschau wird nicht in den Monitor geschoben, Umriss und Treffertest aber schon (P9v22-N4). |
| Feature-Vollständigkeit | 20 % | 9.2 | Alle drei Ziele sind erreicht: Platzieren und Vorschau sind gleichzeitig sichtbar, alle Widgets des Monitors erscheinen, Überlappungen sind in der Vorschau, in der Zeile darunter und in der Liste erkennbar. Dazu kommen: Wahl des Monitors, Platzhalter ohne Fenstermanager, Hinweis bei einem Widget auf keinem der Monitore, Kachel in echter Größe unter den Zeilen. Die Vorschau zeigt, wie der Nutzer wollte, auch Widgets, die der Dienst gerade nicht zeichnet (Kachel ohne `url`, Deckkraft 0). Das ist fürs Einrichten sinnvoll. |
| Testqualität & Abdeckung | 15 % | 8.6 | Gut: fünf Unit-Tests für `widget_area` (Schnitt, Kachel, Lyrics, Spur, Überlappungen, Monitore). Drei UI-Tests: zwei Spalten bei 1100 und 1600 Punkten und eine Spalte bei 900, Überlappungen in Zeile und Liste, Wählen ohne Schreiben, Ziehen mit Greifpunkt, ein Undo-Schritt. **Lücken:** Kein Test zieht eine Kachel, die am Rand anliegt. Sonst wäre N1 aufgefallen. Kein Test klickt auf das gewählte Widget (N2). Der Test der Spalten prüft nur die Beschriftungen einer Kachel, nicht die Karten von Spur und Lyrics (N3). Die gesperrte Position und `nan` aus der Datei sind in der UI nicht getestet. |
| Performance / geringe Last | 10 % | 8.9 | Die Flächen werden jedes Frame neu berechnet: für die Liste auf allen Monitoren, für die Vorschau noch einmal auf einem. Gemessen sind es bei 32 Kacheln auf drei Monitoren etwa 1,3–1,9 ms im Debug-Build, also unkritisch. Neu gezeichnet wird nur bei Eingaben. Im Takt (33 ms) läuft es nur, solange eine Spur gewählt, sichtbar und das Fenster im Fokus ist. Kleiner Abzug: Liste und Vorschau rechnen dasselbe doppelt, `example_tile` läuft je Frame bis zu dreimal pro Kachel. |
| Codequalität | 10 % | 8.9 | Die Logik liegt UI-unabhängig in `widget_area` mit klaren Typen (`Footprint`, `Overlap`, `PreviewMonitor`). Die UI ordnet nur zu. Die Konstanten für das Layout sind benannt und begründet. Kein `unwrap`/`expect` außerhalb von Tests, kein `unsafe`. **Kleinigkeiten:** `Footprint::grips` ist `pub`, wird aber nur in Tests genutzt (`Scene::hit` hat eine eigene Prüfung). Der Kommentar an `Scene::selected` ist falsch (P9v22-N6). Die Logik von Kachel und Monitorwahl steht doppelt in `Scene::new` und `overlaps_by_widget`. |
| Dokumentation | 10 % | 8.8 | `docs/settings.md` beschreibt Spalten, Vorschau, Flächen, Klick, Ziehen, Sperre und Platzhalter genau und ehrlich: Eine echte Kachel kann höher sein. `wallpapers.md` und `CHANGELOG.md` sind nachgezogen. **Abweichungen:** „it keeps the point where it was grabbed“ gilt am Rand nicht (N1). „click … on the free area“ verschweigt, dass auch ein Klick auf das gewählte Widget es verschiebt (N2). Der Schein der Spur fehlt in der Beschreibung des Bandes (N5). |

**Rechnung:**
0.35 × 8.4 + 0.20 × 9.2 + 0.15 × 8.6 + 0.10 × 8.9 + 0.10 × 8.9 + 0.10 × 8.8
= 2.940 + 1.840 + 1.290 + 0.890 + 0.890 + 0.880 = **8.73 ≈ 8.7** (kaufmännisch gerundet)

**Schulnote: 1,7 (gut).** Der Auftrag ist vollständig umgesetzt, die Geometrie ist richtig und
gut getestet. Abzüge gibt es für das Verhalten beim Ziehen am Rand, für den Klick auf das
gewählte Widget und für Karten, die die linke Spalte überragen.

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v19-N1 (Niedrig) | nicht betroffen | `crates/settings/src/ui/credentials_page.rs` ist unverändert. |
| P9v17-N1, P9v17-N2 (Niedrig) | nicht betroffen, N2 offen | `crates/homelab/src/layout.rs` ist unverändert. Der Commit nutzt dort nur `place`. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert. |
| PR #23 (Zugangsdaten-Felder der Kacheln, nicht bewertet) | keine Berührung | Der Diff von `tile_editor.rs` entfernt nur die Vorschau und die drei Zeilen zum Platzieren aus der Gruppe „Tile“. `secret_row`, `edit_optional` und die Gruppe „Source“ sind unverändert. `git merge-tree cac66f6 origin/claude/project-thread-sffooa` läuft ohne Konflikt. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -p tessera-settings --all-targets -- -D warnings`: sauber, auch mit
  `--target x86_64-pc-windows-gnu`. Dort gibt es nur die bekannte Warnung des Build-Skripts,
  weil `windres` fehlt.
- `cargo test -p tessera-settings`: alle grün. Lib 488 (1 ignoriert, wie vorher), dazu alle
  Integrationstests.
- Regeln: kein `unwrap`/`expect` außerhalb von Tests, kein `unsafe`, keine Modellnamen im Diff.
- **Von Hand nachvollzogen:**
  - Flächen gegen die Renderer: `crates/fx/src/homelab.rs:84-89` (`place` mit `w.position()`
    und Anker), `crates/fx/src/lyrics.rs:268-287` und `:352-365` (`TextLayout::of`, `place`),
    `crates/config/src/trace.rs:575-628` (Auslenkung auf ±1 begrenzt, `point`),
    `crates/fx/src/widgets.rs:498-518` (Linie `thickness × scale / 2`, Punkt
    `dot_size × scale / 2`, Schein `glow_radius`).
  - Aufteilung der Spalten (`SETTINGS_MIN_WIDTH` 650, `SPLIT_GAP` 17, `PANE_MIN_WIDTH` 400,
    also ab 1067 Punkten nutzbarer Breite).
  - Undo-Zusammenfassung über `last_edit` und `end_edit` beim Loslassen.
- **Eigene Tests** (`review-tests/tessera-phase-9-attempt-22/`). Vorübergehend eingehängt,
  danach wieder entfernt. `git status` zeigt nur den Testordner und diesen Bericht. **14 grün**,
  rustfmt und Clippy (`--all-targets -D warnings`) sauber.
  - `widget_area_review.rs` → `crates/settings/tests/review_p9a22_area.rs`, ausführen mit
    `cargo test -p tessera-settings --test review_p9a22_area` (8 Tests):
    - Referenzflächen des Schnitts: Dreieck, Raute (82), verschachtelt, gleich, nur eine Ecke,
      symmetrisch
    - ein entartetes Schnittpolygon schneidet nichts aus
    - flache Spur ohne Linie überlappt nichts, mit der dünnsten Linie nur, was auf ihrem Weg
      liegt
    - `nan`/`±inf` in allen Feldern ergeben endliche Flächen
    - Lyrics-Block nach den Regeln des Renderers (Ausrichtung, Einschieben, DPI)
    - Kachel am Rand ignoriert kleine Änderungen der Position (Hintergrund zu N1)
    - Monitor-Namen auf Platzhaltern
    - Last bei 32 Kacheln auf drei Monitoren
  - `settings_review_p9a22_ui.rs` → `crates/settings/src/ui/widget_editor/review_p9a22_ui.rs`
    mit `#[cfg(test)] mod review_p9a22_ui;` am Ende von `widget_editor.rs`, ausführen mit
    `cargo test -p tessera-settings --lib review_p9a22_ui` (6 Tests):
    - `finding_a_tile_at_the_edge_does_not_follow_the_drag` (N1)
    - `finding_a_click_on_the_selected_tile_moves_it` (N2)
    - `finding_trace_and_lyrics_cards_reach_past_the_left_column` (N3)
    - Ziehen auf freier Fläche: auf 0–1 begrenzt, ein Undo-Schritt
    - Einstellungen der Kacheln passen in die linke Spalte (1084, 1200, 1400 Punkte)
    - ausgeschaltetes Widget wird unter der Vorschau benannt

    Die drei `finding_`-Tests belegen das heutige Verhalten und sind bei der Behebung
    umzudrehen.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v22-N1 | Mittel | `crates/settings/src/ui/widget_editor.rs:904-907`, `:930`, `:911` | Beim Ziehen gilt als Greifpunkt der Abstand zur **gespeicherten** `position`, nicht zur Stelle, an der das Widget gezeichnet wird. Kacheln (und Lyrics) werden aber in den Monitor geschoben. Liegt eine Kachel mit Anker oben links am rechten Rand (Position nahe 1.0, was schon ein Ziehen über den Rand hinaus ergibt, weil `place` bis 1.0 schreibt), bewegt ein Zug nach links zuerst nur die gespeicherte Position. Die Kachel bleibt stehen, bis die Position eine Kachelbreite innen liegt: bis zu 11 % der Monitorbreite. Beleg: Mein Test bewegt den Zeiger um 97 px, die Kachel um 0 px. Das widerspricht der Doku („it keeps the point where it was grabbed“) und trifft genau das Verschieben, um das der Nutzer gebeten hat. Außerdem ergibt eine Position `nan` aus der Datei einen Greifpunkt `nan`, und das Ziehen schreibt dann `nan` in die Datei. Vorschlag: Greifpunkt und Schreiben von der wirksamen Position ableiten, also bei Kacheln `grip`-Ursprung + Anker × Größe, bei Lyrics den eingeschobenen Block zurückrechnen. Oder beim Start des Zugs die wirksame Position übernehmen. Dazu ein Test mit einer Kachel am Rand. |
| P9v22-N2 | Niedrig | `crates/settings/src/ui/widget_editor.rs:950-956`, `docs/settings.md:366-367` | Ein Klick ohne Bewegung auf das **gewählte** Widget setzt dessen Position auf den Zeiger. Bei einer Kachel springt die linke obere Ecke dorthin (Test: Ecke 192 → 259 px). Die Doku nennt nur den Klick auf die freie Fläche, und das neue Bedienkonzept (Klick wählt, Ziehen verschiebt mit Greifpunkt) lässt erwarten, dass ein Klick auf das Widget nichts verschiebt. Vorschlag: `Some(index) if index == scene.selected => {}` (nichts tun) oder die Doku anpassen. |
| P9v22-N3 | Niedrig | `crates/settings/src/ui/widget_editor.rs:359-375` (Spalte mit Clip), Inhalt aus `trace_settings`/`lyrics_settings` | Die Karten von Audio-Spur und Lyrics sind bei jeder Teilung etwa 11 Punkte breiter als die linke Spalte (gemessen bei 1084, 1200 und 1400 Punkten), die Host-Kachel (glances) etwa 3 Punkte. Der Clip der Spalte schneidet den rechten Rand der Karten ab, beim Lyrics-Intro „Shows the current line …“ die letzten etwa 7 Punkte der Zeilen. In die Vorschau ragt nichts. Der Test der Entwicklung prüft nur Beschriftungen einer Kachel. Vorschlag: das zu breite Element finden (die Spalte wird vor den Karten verbreitert, die Karten nehmen dann `available_width`), oder die Breite der Spalte mit `set_max_width` und `shrink_clip` festlegen. Dazu ein Test über alle Formen der linken Spalte je Art. |
| P9v22-N4 | Niedrig | `crates/settings/src/ui/widget_editor.rs:1117-1140` | Die Vorschau zeichnet den Lyrics-Text am Anker, ohne ihn in den Monitor zu schieben. Der Renderer schiebt ihn (`tessera_fx::lyrics::place`), ebenso Umriss und Treffertest (`lyrics_block`). Nahe am Rand (z. B. Ausrichtung rechts bei x = 0.1) liegen der Text und sein gestrichelter Block deshalb an verschiedenen Stellen. Der Text ist abgeschnitten, der Block steht richtig. Das Zeichnen ist älter als der Commit, fällt mit dem neuen Umriss aber auf. Vorschlag: die Galerie mit derselben Regel wie `lyrics_block` platzieren. |
| P9v22-N5 | Niedrig | `crates/settings/src/widget_area.rs:169`, `docs/settings.md:362-364` | Das Band der Spur enthält den Schein nicht, den der Renderer um Linie und Punkt zeichnet (`glow_radius`, (8 + thickness) × scale, bei 100 % etwa 10 px). Eine Kachel knapp neben der Spur gilt als frei, obwohl der Schein sie berührt. Vorschlag: `glow_radius` zu `half` addieren, wenn `glow > 0`, oder die Grenze in Doku und Modulkommentar nennen. |
| P9v22-N6 | Niedrig | `crates/settings/src/ui/widget_editor.rs:651` | Der Kommentar an `Scene::selected` sagt „drawn also when it is off“. `Scene::new` nimmt nur eingeschaltete Widgets auf (`:664`), und die Doku sagt richtig, dass ein ausgeschaltetes Widget nicht gezeichnet wird. Vorschlag: Kommentar korrigieren. |

**Hinweis ohne Abzug:** Die Vorschau zählt auch Widgets, die der Dienst nicht zeichnet: eine
Kachel ohne `url`, Deckkraft 0. Fürs Einrichten ist das gewollt (frisch hinzugefügte Kacheln
haben noch keine Adresse), steht aber nicht in der Doku. Alle neuen Kacheln beginnen bei
`[0.02, 0.05]` und überlappen sich deshalb sofort. Das macht die neue Anzeige nützlich, ein
Versatz beim Hinzufügen wäre ein Komfortgewinn.

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v22-N1 (Greifpunkt am Rand), danach
N2 und N3.

## Nicht ausgeführt

- **Windows-Laufzeit:** Darstellung, Zeigerverhalten und Scrollen der beiden Spalten unter
  Windows, bei DPI-Skalierung und mit echtem Fenstermanager (mehrere Monitore). Nur für
  `x86_64-pc-windows-gnu` gebaut und mit Clippy geprüft. Die UI-Tests laufen headless mit
  egui unter Linux.

# Review Phase 6 – Einstellungsanwendung (Nachtrag: appweites Design – nicht gesetzt, Pflichtfelder, Mehr-Optionen, Akkordeons, Zeilenhöhen) (Versuch 12)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `ab53301`, und zwar nur der Design-Teil von „feat(settings): app-wide
design pass“ in `crates/settings`:

- `theme.rs`, `widgets.rs`, `generic.rs`, `pages.rs`, `monitors.rs`, `fx.rs`, `scene.rs`,
  `bar.rs`, `mod.rs`
- `schema.rs` (`is_required`), `strings.rs`, `test_support.rs`
- `docs/settings.md` (Abschnitt „Look“)

Die Bedingungs-Editoren der Regelseite prüft ein anderer Agent. Maßstab sind die fünf Punkte des
Auftraggebers:

1. „nicht gesetzt“ ausgegraut
2. rotes „*“ an Pflichtfeldern
3. „More options“ als echter Button
4. kräftigere Akkordeon-Titel
5. feste Zeilenhöhen

Die Optik soll Scry folgen und kompakt sein. Kriterien und Gewichte sind die aus Versuch 9–11.
Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-12-settings.rs` und liefen vorübergehend als
`crates/settings/src/ui/review_p6a12.rs`. Danach habe ich beides wieder entfernt; der Arbeitsbaum
ist unverändert.

**Prüfungen mit `+1.97.0`:**

| Prüfung | Ergebnis |
|---|---|
| `cargo clippy -p tessera-settings --all-targets -- -D warnings` | sauber |
| `cargo test -p tessera-settings` | 347 + 33 Tests grün, 2 ignoriert |
| meine 5 Review-Tests | grün |

Grün sind auch `text_has_enough_contrast_in_both_themes` und die älteren Dichte-Tests
(`rows_of_real_pages_are_compact`).

### Zusammenfassung

- **Punkte 2–5 sind umgesetzt und gut gebaut.**
  - Es gibt einen gemeinsamen Baustein `widgets::accordion`, über den jetzt **jede**
    `CollapsingHeader` der Einstellungen läuft (`grep`: keine direkte Verwendung mehr).
    `collapsing_with_menu` nutzt denselben Titel und denselben Pfeil.
  - „More options“ ist ein selbst gezeichneter Button: Fläche und Rand eines Buttons, 26 px hoch,
    mit Pfeil, Tooltip und `WidgetInfo`. Er steht auf *General*, bei den Workspaces und auf der
    Regelseite.
  - Die Zeilenhöhen sind Tokens (`ROW_HEIGHT` 26, `HELP_LINE_HEIGHT` 16, `ROW_HELP_HEIGHT` 42,
    mit `ROW_GAP` also 32 bzw. 48 px). `field_row` und `grid` setzen sie durch.
  - Das Pflicht-„*“ kommt aus dem `required` des Schemas, automatisch über jede `row`.
- **Punkt 1 gilt nur für die generischen Editoren.**
  - Ausgegraut werden: Zahl, Text, Enum, Choice, Ja/Nein, Länge, Befehl, Farbe-Hex, „not set“
    und „Default“.
  - **Nicht** ausgegraut sind die eigenen Editoren mehrerer Seiten: Wallpaper- und
    Effekt-Parameter mit Manifest-Default, Wallpaper-Widgets, Szenen-Regler, LED-Form, Span.
    Dort sieht ein ungesetzter Wert weiter wie ein gesetzter aus (P6v12-M1). Das ist genau die
    Klage des Auftraggebers („jedes Feld sieht ausgefüllt aus“), nur auf weniger Seiten.
- Zwei Pflichtschlüssel des Schemas stehen außerhalb von `row` und haben deshalb kein „*“
  (P6v12-N1).
- Kontrollkästchen haben keinen „ungesetzt“-Zustand (P6v12-N2).
- Ein Feld-Grid der Hotkeys nutzt eigene Abstände (P6v12-N3).
- **Darstellung ändert nichts:** Sieben Seiten habe ich leer und befüllt gezeichnet, dazu die
  Parameter-Editoren. Das Dokument blieb jedes Mal unverändert.
- **Kontrast:**
  - Schwacher Text auf Combo/Button ist ≥ 4,5:1 (neuer Teil des Kontrasttests).
  - Mein Test ergänzt den Fall unter dem Zeiger: ≥ 4,5:1 auf `hovered.weak_bg_fill` und
    ≥ 3:1 auf `active` in beiden Themes. `RichText::weak` behält seine Farbe auch unter dem
    Zeiger.
  - Das rote „*“ hat die Fehlerfarbe; die ist schon mit ≥ 4,5:1 auf Seite, Feld und Karte
    geprüft.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.0 | <ul><li>Darstellen schreibt nichts: Sieben Seiten leer und befüllt, `fx::params` mit Manifest-Default, alle mit `!is_dirty()`.</li><li>`add_value` legt das Zahlenfeld immer in einen eigenen `scope`. Die Id bleibt also gleich, wenn der Wert beim Tippen gesetzt wird; der Fokus geht nicht verloren.</li><li>`is_required` gibt nur für Schlüssel einer Tabelle `true` (Test: `rgb.devices` allein → `false`).</li><li>Die Pfeil-Geometrie (`chevron_points`) stimmt: zu → rechts, offen → unten; beim Button unten/oben.</li><li>Kontrast in beiden Themes erfüllt.</li></ul>Keine Abzüge für Datenintegrität. |
| Feature-Vollständigkeit | 20 % | 8.0 | <ul><li>Punkt 2 (Pflicht-„*“), 3 (Button), 4 (ein Akkordeon-Stil, 15 px halbfett, Pfeil 10 px) und 5 (Höhen-Tokens) sind vollständig.</li></ul>**Abzüge:**<ul><li>**P6v12-M1 (mittel):** Punkt 1 fehlt auf den Seiten mit eigenen Editoren (Wallpaper, RGB-Effekt, Widgets, Szenen, Geräte-Inspektor).</li><li>**P6v12-N1 (niedrig):** zwei Pflichtschlüssel ohne „*“.</li><li>**P6v12-N2 (niedrig):** Kontrollkästchen ohne „ungesetzt“-Zustand.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.7 | **Gut:**<ul><li>`unset_values_are_drawn_in_the_weak_colour` prüft Zahl, Text und Ja/Nein in **beiden** Themes, gesetzt gegen ungesetzt.</li><li>`more_options_is_a_button_that_shows_its_options` prüft Fläche, Rand, Höhe, Pfeil, beide Klicks und den Sprung.</li><li>`rows_have_fixed_heights_and_required_marks` misst den Zeilenabstand 32/48 px, die Lage des Labels und Farbe und Lage des „*“.</li><li>`unset_choices_are_weak_and_tables_are_accordions` prüft Choice und Akkordeongröße.</li><li>Der Kontrasttest ist erweitert.</li></ul>**Lücken:**<ul><li>Getestet sind nur die generischen Editoren. Ein Test über die Seiten mit eigenen Editoren hätte M1 gefunden.</li><li>„Hovered“-Kontrast für schwachen Text fehlt (mein Test ergänzt ihn).</li></ul> |
| Performance / geringe Last | 10 % | 8.9 | <ul><li>`is_required` (ein `node_at` je Label und Frame) und `is_unset` (ein `source` je Editor) sind billig.</li><li>Die Frame-Kosten-Tests aus Versuch 10 sind grün.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>Gemeinsame Bausteine (`accordion`, `accordion_title`, `more_options`, `value_text`/`unset_text`, `required_mark`, `label_marked`) und Tokens in `theme.rs`. Die vier alten Kopien von `CollapsingHeader` + `strong().size(SECTION_SIZE)` sind ersetzt.</li><li>`drawn_texts` und `drawn_color` in `test_support` sind sauber und wiederverwendbar.</li></ul>**Kleinigkeiten:**<ul><li>`field_row` braucht `#[allow(clippy::too_many_arguments)]` (`widgets.rs:559`); ein kleines Struct für Hilfe, Beschreibung und Pflicht wäre klarer.</li><li>Ob ein Wert ungesetzt ist, entscheidet jeder Editor selbst. Deshalb fehlt die Prüfung in den eigenen Editoren (M1).</li></ul> |
| Dokumentation | 10 % | 8.6 | <ul><li>`docs/settings.md` beschreibt alle fünf Punkte mit Tokens und Scry-Gegenstück. Die Zahlen stimmen mit `theme.rs` überein (26 + 6 = 32, + 16 = 48; „*“ 11,5 px; Akkordeon 15 px; Pfeil 10 px).</li></ul>**Ungenau:**<ul><li>„a value that is not set in your file … is drawn in the weak colour“ und „The keys the schema requires“ (`settings.md:182-185`) gelten nicht überall (M1, N1).</li><li>Die Ausnahme der Kontrollkästchen (N2) ist nicht genannt.</li></ul> |

**Rechnung:** 0.35·9.0 + 0.20·8.0 + 0.15·8.7 + 0.10·8.9 + 0.10·8.8 + 0.10·8.6
= 3.150 + 1.600 + 1.305 + 0.890 + 0.880 + 0.860 = **8.685 ≈ 8.7**

## Status früherer Befunde (nur berührte)

| Befund | Status | Beleg |
|---|---|---|
| P6v10-N2 – Hilfezeilen einzeilig | **weiter behoben** | `row_help_line` (`widgets.rs:606-616`) hat jetzt die feste Höhe `HELP_LINE_HEIGHT`; die Kürzung mit „…“ und Tooltip bleibt. `help_lines_do_not_wrap` ist grün. |
| P6v10-N7 – „Default (x)“ ohne doppeltes Suffix | **weiter behoben** | `choice_editor` (`generic.rs:490-500`) zeigt denselben Text, jetzt schwach. |
| Versuch 11 – Dichte „nicht zu luftig“ | **erfüllt** | Feste Höhen 32/48 px statt bisher 41–47 px mit Hilfezeile. `rows_of_real_pages_are_compact` ist grün (≤ 48,5 / ≤ 32,5 px). |
| P6v11-N1/N2 (Längen) | **nicht berührt** | `edit_length` bekommt nur die schwache Einheit (`widgets.rs:1308`). Die Zahl läuft über `buffered_text`/`value_field`. |

## Neue Befunde

### P6v12-M1 (mittel) – „nicht gesetzt“ fehlt bei den eigenen Editoren mehrerer Seiten

Diese Editoren zeigen einen ungesetzten Wert (Default aus Manifest, Schema oder Struct) in
normaler Farbe. Sie fragen `widgets::is_unset` nicht ab:

- `fx.rs:148-230` (`param_editor`): Slider und Zahlenfelder der Wallpaper-Parameter, der
  Effekt-Parameter (`rgb.effect_params`), der Parameter je Monitor und je Szene. Auch Bool und
  Vektor.
  - Mein Test `finding_unset_package_parameter_is_not_weak` zeigt für einen Parameter mit
    `default = 0.25`: ungesetzt und gesetzt haben dieselbe Farbe, in beiden Themes.
  - Nur `edit_color` (Hex) ist schwach.
- `widget_editor.rs:137` (`slider`), `:159-161` (`choice`), `:578-580` (Richtung): alle
  Einstellungen der Wallpaper-Widgets.
- `scene.rs:488-498` (`slider`: Tiefe, Deckkraft, Skalierung, Glättung) und `:1068` (Stärke der
  Parallaxe).
- `device_layout.rs:1172`: Die LED-Form zeigt den Default „Strip“ normal.
- `fx.rs:330-334` (`span_combo`): „spanned like the others“ entfernt den Schlüssel, steht aber
  normal da. Das globale `span` zeigt seinen Default ebenfalls normal.

Der Commit heißt „app-wide“, und `docs/settings.md:182` sagt es allgemein. Der Auftraggeber
bemängelte genau, dass man ungesetzte Felder nicht erkennt.

**Vorschlag:** `value_text`/`add_value` auch in diesen Editoren nutzen. Für Slider (deren Zahl
ein `DragValue` ist) die `fg_stroke`-Farbe wie in `add_value` setzen. Dazu ein Test über die
Seiten.

### P6v12-N1 (niedrig) – zwei Pflichtschlüssel ohne „*“

Das Schema verlangt `monitor` in `[[wallpaper.monitors]]` und `enter` in einem Hotkey-Modus.
Beide stehen nicht in einer `row`:

- `fx.rs:467`: `ui.label("Monitor")` in einer horizontalen Zeile. Mein Test
  `finding_wallpaper_monitor_has_no_required_mark` bestätigt: `is_required` liefert `true`, es
  wird aber kein „*“ gezeichnet.
- `hotkeys_page.rs:605`: `ui.label("Enter with")` in einem eigenen Grid.

Praktisch schreibt das Hinzufügen beide Werte, daher niedrig. Für die Aussage „the keys the
schema requires“ fehlt aber `widgets::required_mark` oder `label_marked`.

Die übrigen Pflichtschlüssel sind markiert, weil sie über `widgets::row` oder die generischen
Abschnitte laufen: `RgbDevice` `name`/`backend`, `WallpaperScene.background`,
`WallpaperLayer.image`, `LayoutRule` und `CustomColumn`/`CustomRow`. Falsche Markierungen habe
ich nicht gefunden.

### P6v12-N2 (niedrig) – Kontrollkästchen ohne „ungesetzt“-Zustand

`widgets.rs:1022` (`edit_bool`) und `fx.rs:200-205` zeigen einen ungesetzten Wahrheitswert
genauso wie einen gesetzten. Gerade die vielen `enabled`-Schalter sind meist ungesetzt. Ein
schwaches Label daneben oder ein schwacher Rand würde reichen. Mindestens sollte
`docs/settings.md:182` die Ausnahme nennen.

### P6v12-N3 (niedrig) – Feld-Grid ohne Zeilen-Tokens

`hotkeys_page.rs:604` zeichnet die Einstellungen eines Modus („Enter with“, „Leave with“, …) in
einem eigenen `egui::Grid` mit `spacing([12.0, 6.0])`. Es nutzt weder `widgets::grid` noch
`row`, also weder `ROW_HEIGHT` noch die Label-Spalte noch Trennlinien. Damit weicht es von der
festen Zeilenstruktur der anderen Seiten ab.

Tabellen sind als Ausnahme in Ordnung: die Workspace-Tabelle (`monitors.rs:306`), Bindings,
Import und Community-Regeln.

## Nicht geprüft

Keine Programme gestartet und keine Bedienung der Oberfläche (Vorgabe). Optisches nur über die
Headless-Zeichnung. Die Bedingungs-Editoren der Regelseite habe ich nicht geprüft (anderer
Reviewer).

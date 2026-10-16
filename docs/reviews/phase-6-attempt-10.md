# Review Phase 6 – Einstellungsanwendung (Versuch 10, Nachprüfung: P6v9-N1 bis N10, Scry-Design kompakt)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `96ef94a` (eigener Worktree, per `git reset --hard dev`). Gegenstand sind
zwei Änderungen seit Versuch 9 (`82f7ad6`):

- **`59ca8a0` (Merge `383b8dc`): Korrekturen der Befunde P6v9-N1 bis N10.**
  - Ungesetzte Zahlen zeigen den Wert, den Tessera verwendet (`unset_integer`/`unset_number`).
  - Schreibweisen fester Werte (`choices::Spelling`).
  - Migration schreibt `interval_ms` nur für Widget-Typen, die es lesen.
  - Ein Monitorlisten-Editor `ui/monitor_list.rs`; die Liste bleibt beim Moduswechsel erhalten.
  - Label-Index in `strings.rs`, Doppelungen aufgelöst, Test der String-Literale
    (`tests/message_texts.rs`), Feldfilter für `wallpaper.schedule[]`, Doku zum USB-Job.
  - `ui/theme.rs` mit Kontrast-Test.
- **`958cb13`, `b768f37` (Merge `96ef94a`): das Design von Scry, kompakt.**
  - Palette, Formularelemente, Schrift aus `%WINDIR%\Fonts`, Radien, Navigation mit Pillen.
  - Karten für Listen, Gruppen für verschachtelte Tabellen, Kasten mit gestricheltem Rand für
    *Set, but not used*.
  - Save (primary) und Discard (ghost) nur bei Änderungen, Danger-Buttons, *Default (x)* für
    ungesetzte Auswahlfelder, *Back to list*.
  - Vergleichstabelle in `docs/settings.md` (Abschnitt „Look“).

Als Vorlage dienten Scrys Tokens in `F:\Repositories\GitHub\scry-ui\ui\src\styles\base.css` und
`ui\src\settings\settings.css`; dort habe ich nur gelesen. Kriterien, Gewichte und Strenge sind die
aus Versuch 9. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-10-settings.rs` und `review-tests/phase-6-attempt-10-pages.rs`.

### Zusammenfassung

- **Alle zehn Befunde aus Versuch 9 sind behoben.** Bei N7 bleiben vier eigene `doc()`-Helfer in
  Testmodulen übrig; das ist kein neuer Befund.
- **Die Übertragung von Scry stimmt.**
  - Jeder Token der Tabelle in `docs/settings.md` ist richtig umgerechnet. Ich habe die
    durchscheinenden Scry-Farben nachgerechnet, über Seite bzw. Feld gemischt; alle Werte stimmen
    auf ±1.
  - Die Abweichungen sind begründet und dokumentiert: hellere bzw. dunklere Abstufungen für
    4,5:1, ein fester Akzent, keine Navigations-Icons, Labels im normalen Schriftgewicht.
- **Die Dichte stimmt für Zeilen ohne Hilfezeile.** Gemessen auf echten Seiten sind diese Zeilen
  genau 32 px hoch.
  - Felder 26 px, Abstände 6 × 4 px, Gruppen 12 px, Label-Spalte 200 px.
  - **Aber:** Hilfezeilen unter dem Feld brechen in der schmalen Editorspalte (170–230 px) auf zwei
    bis drei Zeilen um. Auf *General* sind alle gemessenen Zeilen deshalb 66–81 px hoch, also
    höher als Scrys 52 px (P6v10-N2, mittel).
- **Kontrast:** Der Theme-Test deckt Text, Hinweise, Fehler-, Warn-, OK- und Info-Farben,
  Popups, Auswahl, Pillen, Primary/Danger, Häkchen, Fokusring und Syntax-Farben in beiden Themes
  ab. Ich habe nachgerechnet. Nirgends steht hellgrauer Text auf Weiß.
  - **Lücken:**
    - eine Navigationszeile mit Fehlern unter dem Mauszeiger (hell 4,31:1);
    - das leere Radio der Monitorlisten (1,75:1 bzw. 1,39:1);
    - keine sichtbare Tastaturfokus-Markierung an *Save* und an den Navigationszeilen.
- **Schrift:**
  - Fehlende und gesperrte Dateien fallen sauber zurück (Test mit `share_mode(0)`).
  - Lizenz in Ordnung: keine Schriftdatei im Repository, kein `include_bytes!`.
  - Startzeit vernachlässigbar: 1–2 ms Lesen, 1–2 ms mehr für den ersten Frame.
  - **Eine beschädigte Datei bringt die Anwendung aber zum Absturz.** Die Prüfung `is_font`
    schaut nur ins Tabellenverzeichnis. Eine `segoeui.ttf` mit genulltem `head`-Inhalt besteht
    sie, und egui bricht dann im ersten Frame mit einem Panic ab (P6v10-N1, mittel).
- **Verhalten unverändert:**
  - Save und Discard erscheinen nur bei Änderungen und verschwinden nach Undo wieder (mein
    App-Test).
  - Ctrl+S ist unabhängig vom Button, die Nachfrage beim Schließen und das Ablehnen beim
    Installer funktionieren weiter (die Tests aus Phase 7, Versuch 4 und 5, laufen grün).
  - Ein Vorher-nachher-Abgleich der angezeigten Texte auf 27 Seitenansichten (`383b8dc` gegen
    `96ef94a`) zeigt: Keine Seite hat Bedienelemente verloren. Geändert sind nur die Anzeige
    ungesetzter Auswahlfelder (*Default (x)*) und leere Beschriftungen von Kontrollkästchen.
  - Rendern ändert auf keiner Seite etwas.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.6 | <ul><li>**N1, N2, N5 behoben und getestet:**<ul><li>ungesetzte Zahlen über alle Listen des Schemas gegen das, was die Konfiguration liest (`unset_numbers_show_the_value_tessera_uses`);</li><li>`d_led1` als `D_LED1`, die Datei behält die Schreibweise;</li><li>verlassene Monitorlisten kommen mit *these:* zurück (`a_left_list_comes_back`).</li></ul></li><li>***Default (x)* schreibt nichts beim Anzeigen:** Die Wahl von *Default (x)* entfernt den Wert, die Wahl von x schreibt ihn. Ein Wert der Maschinen-Defaults wird nicht ungefragt in die Datei übernommen (`generic.rs:473-528`).</li><li>**Datenerhalt:** Auf 27 Seitenansichten mit einer reichen Konfiguration ändert Rendern nichts (mein Test, alter und neuer Stand).</li><li>**Toolbar:** Save/Discard nur bei `typed \|\| dirty \|\| origin != Disk` (`mod.rs:829-852`); Ctrl+S (`mod.rs:699`), Undo und die Close-Pfade sind unverändert.</li></ul>**Abzug P6v10-N1 (mittel):** Eine beschädigte Windows-Schriftdatei, die `is_font` besteht, lässt egui beim Start abstürzen, obwohl der Code genau das verhindern will (`theme.rs:534-561`). |
| Feature-Vollständigkeit | 20 % | 8.4 | <ul><li>**Scry-Design vollständig übertragen:** Palette beider Themes, deckende Felder und Listen, Chevron, Akzent-Kontrollkästchen, Navigation mit Auswahlfläche und Pillen, Karten mit Aktionen rechts, Gruppen, *More options* unter einer Linie, gestrichelter *Set, but not used*-Kasten, Primary/Ghost/Danger, Seitentitel in Semibold, Cascadia Mono.</li><li>**Dichte:** Zeilen ohne Hilfezeile 32 px, Felder 26 px, Label-Spalte 200 px, Gruppen 12 px, Sidebar 200 px, Inhaltsrand 10 × 14 px.</li></ul>**Abzüge:**<ul><li>**P6v10-N2 (mittel):** Hilfezeilen brechen in der Editorspalte um; Zeilen mit Hilfe sind 66–81 px hoch, gegen die ausdrückliche Vorgabe „nicht zu luftig“.</li><li>**N5:** Das Autostart-Kontrollkästchen ist noch egui-eigen.</li><li>**N4:** Das Radio der Monitorlisten ist nicht an das Design angepasst.</li><li>**N3:** keine Fokusmarkierung an Save und an der Navigation (Scry: `:focus-visible`).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.7 | <ul><li>**Stark:**<ul><li>`text_has_enough_contrast_in_both_themes` (alle Textfarben gegen alle Hintergründe, Zustände, Pillen, Primary/Danger, Häkchen, Fokus, Syntax);</li><li>`input_widgets_have_the_same_height` (auch mit Segoe UI);</li><li>`spacing_is_compact` mit gemessener Zeilenhöhe;</li><li>`font_falls_back_without_file`;</li><li>`widgets::tests` gleicht die Palette gegen Scrys Tokens ab;</li><li>der Schema-Durchlauf für N1;</li><li>`tests/message_texts.rs` für N8.</li></ul></li><li>Die Review-Tests aus Versuch 9 sind in die regulären Suiten übernommen.</li></ul>**Lücken:**<ul><li>Die Schrift-Tests prüfen nur `is_font`, nicht, ob egui die Datei lesen kann. Das selbstgebaute Test-Font in `theme.rs:852-866` würde egui abstürzen lassen (N1).</li><li>Die Dichte wird nur an einem Grid ohne Hilfezeilen gemessen (N2).</li><li>Der Kontrast-Test lässt Hover der Navigation und das Radio aus (N4, N6).</li><li>Kein Test für die Fokus-Sichtbarkeit (N3).</li></ul> |
| Performance / geringe Last | 10 % | 8.9 | <ul><li>**N6 behoben:** Label-Suche 0,6–0,9 µs statt 9 µs (Release).</li><li>**Normalfall:** General 0,3–0,4 ms, Appearance 0,4–0,9 ms, „All settings“ < 0,1 ms pro Frame.</li><li>**Extremfall 40 offene Geräte:** 15–25 ms (vor dem Umbau: 13 ms). Die Messung schwankt auf diesem Rechner stark, der Aufschlag durch Karten, Gruppen und Zeilenlinien ist aber erkennbar. Unkritisch, weil egui nur bei Eingaben neu zeichnet.</li><li>**Schrift:** 3,2 MB, einmal gelesen in 1,4 ms (warm); der erste Frame mit ihnen kostet 1–2 ms mehr.</li></ul> |
| Codequalität | 10 % | 8.8 | <ul><li>`theme.rs` ist gut dokumentiert. Jede Abweichung von Scry steht mit Zahl und Grund am Wert.</li><li>Formularelemente als ein Block; `widgets::field`/`combo`/`checkbox` als einzige Fabriken; `coloured_button` für Primary/Ghost/Danger; `palette()` per Thread-Local je Frame.</li><li>N7 ist aufgelöst: eine Filtertabelle, ein ⓘ, eine Schweregrad-Farbe, `assign_monitors` aus dem Kern.</li><li>Clippy und `fmt` sind sauber.</li></ul>**Abzug P6v10-N8 (niedrig):** `theme.rs` ist nicht die einzige Stelle für Maße:<ul><li>etwa 35 `add_space`-Literale, darunter 14 px statt `GROUP_GAP` (12 px);</li><li>die Pillenmaße;</li><li>der Abstand der Navigation.</li></ul>Die Doku sagt „Everything is defined in theme.rs“. |
| Dokumentation | 10 % | 8.9 | <ul><li>`docs/settings.md` „Look“: eine vollständige Tabelle Scry ↔ Tessera mit Werten beider Themes und Begründungen, nachgerechnet und richtig.</li><li>Der CHANGELOG nennt das Design, die Schriftquelle und die Kontrast-Anpassungen; N10 ist richtig formuliert (`settings.md:102`, `CHANGELOG.md:242`).</li><li>Die Migrationsdoku nennt den Umgang mit `interval_ms`.</li></ul>**Kleine Ungenauigkeiten:**<ul><li>„focus: 2 px accent shade“ gilt nur für Textfelder; Buttons und Combos haben 1 px, Save und die Navigation keinen (N3).</li><li>„Everything is defined in theme.rs“ (N8).</li><li>Dass Zeilen mit Hilfezeile höher sind als 32 px, steht nicht da (N2).</li></ul> |

**Rechnung:** 0.35·8.6 + 0.20·8.4 + 0.15·8.7 + 0.10·8.9 + 0.10·8.8 + 0.10·8.9
= 3.010 + 1.680 + 1.305 + 0.890 + 0.880 + 0.890 = **8.655 ≈ 8.7**

## Status der Befunde aus Versuch 9

| Befund | Status | Beleg |
|---|---|---|
| P6v9-N1 (mittel) – ungesetztes `rotation` als −360° | **behoben** | <ul><li>`generic.rs:434-445` (`unset_integer`/`unset_number`: 0 in den Bereich gerückt).</li><li>`unset_numbers_show_the_value_tessera_uses` vergleicht über alle Listen des Schemas mit dem, was `tessera_config::Config` für ein minimales Element liest.</li><li>`review_p6a9::an_unset_rotation_is_shown_as_zero` ist grün.</li></ul> |
| P6v9-N2 – Fusion-2-Zone „not in the list“ | **behoben** | <ul><li>`choices.rs:75-98` (`Spelling::Fusion2Zone` über `Fusion2Zone::parse`), genutzt in `generic.rs:472` und beim Schreiben.</li><li>Die Datei behält `d_led1`; Test grün.</li></ul> |
| P6v9-N3 – Migration schreibt `interval_ms` für clock/volume | **behoben** | <ul><li>`migrate/yasb.rs:605-610` und `migrate/bar.rs:105-110` übernehmen den Wert nur bei `kind.uses("interval_ms")`, sonst Eintrag im Bericht.</li><li>Doku in `docs/migration.md`.</li><li>`crates/config/tests/review_p6a9.rs` ist grün.</li></ul> |
| P6v9-N4 – drei Monitorlisten-Editoren | **behoben** | <ul><li>`ui/monitor_list.rs`: ein Editor (`editor`), ein Parser (`parse`), eine Zusammenfassung; genutzt von der Bar, ihren Overrides, den Wallpaper-Widgets und generisch (`Editor::Monitors`, `generic.rs:267`).</li><li>`typed_monitor`/`parse_monitor` sind entfernt.</li></ul> |
| P6v9-N5 – Moduswechsel verwirft die Liste | **behoben** | <ul><li>`UiState::monitor_lists`, `monitor_list.rs:170-190`.</li><li>Test `a_left_list_comes_back`.</li></ul> |
| P6v9-N6 – Kosten der Label-Suche | **behoben** | <ul><li>Index nach letztem Schlüssel (`strings.rs:577-599`).</li><li>Gemessen 0,6–0,9 µs pro Label im Release-Build (vorher 9 µs).</li></ul> |
| P6v9-N7 – Doppelungen | **behoben** | <ul><li>Eine `FIELD_FILTERS`-Tabelle (`choices.rs:673`), ein `note_icon` (`widgets.rs:427`), `severity_color` (`widgets.rs:409`), `tessera_core::wm::assign_monitors` (`monitors.rs:250`); `bar.rs`, `generic.rs`, `monitors.rs` nutzen `test_support`.</li><li>Rest ohne Gewicht: eigene `doc()` in den Tests von `desktop_icons.rs`, `hotkeys_page.rs`, `rules_page.rs`, `startup.rs`.</li></ul> |
| P6v9-N8 – Leerzeichenblock im Tooltip | **behoben** | `tests/message_texts.rs` durchsucht alle Quellen nach String-Literalen mit Leerzeichenblöcken oder verlorener Zeilenfortsetzung. |
| P6v9-N9 – Zeitplan zeigt Playlist-Felder | **behoben** | <ul><li>`choices.rs:675`, `schedule_fields` (`:692-704`).</li><li>Test `schedule_fields_follow_the_playlist`.</li></ul> |
| P6v9-N10 – „nothing is sent“ | **behoben** | `settings.md:102`, `CHANGELOG.md:242`, `backend/usb.rs:5-12` nennen die Abfrage der String-Deskriptoren. |

## Prüfung der Scry-Angleichung

**Übertragung.** Ich habe jeden Token der Tabelle gegen `base.css`/`settings.css` nachgerechnet.
Die durchscheinenden Scry-Farben sind über den Untergrund gemischt, auf dem Scry sie zeichnet
(Fensterhintergrund bzw. Feld). Beispiele:

- `--surface` dunkel: 5 % Weiß über `#1c1c20` = `#27272b`;
- `--selected` dunkel: 22 % `#7c5cff` über `#1c1c20` = `#312a51`;
- `--field-border` dunkel: 14 % Weiß über `#26262b` = `#444449`;
- `--text-dim` hell: 62 % ergäbe `#6e6e70`, verwendet wird `#6d6d6f`, wie dokumentiert.

Alle Werte stimmen. Die Abweichungen und ihre Begründungen habe ich nachgerechnet und halte sie
für richtig:

- **Hell `--ok`/`--error`/`--warning`:** Scrys Werte haben auf einer Karte 2,9:1, 4,2:1 und
  4,4:1, die verwendeten Abstufungen jeweils ≥ 4,5:1 (mein Test `the_light_shades_are_needed`).
- **Primary `#6a4bf0`:** Weiß auf Scrys Akzent hat 4,35:1, auf der Abstufung 5,42:1.
- **`accent_fg` für Text, Links und Fokus:** Der Akzent selbst hat auf einem Feld 3,5:1 bzw.
  4,3:1.
- **Pillen:** Dunkle oder weiße Schrift je nach Hintergrund (`text_on`). Scry nimmt immer Weiß,
  das auf dem dunklen Fehlerrot nur 2,8:1 hat. Die Begründung steht im Code, nicht in der Tabelle.
- **Fester Akzent statt Windows-Akzentfarbe:** dokumentiert. Folgerichtig, weil alle Abstufungen
  auf diesen Akzent hin getestet sind. Den Grund nennt die Tabelle nicht ausdrücklich.
- **Keine Navigations-Icons:** dokumentiert. egui hat keine passende Icon-Schrift; ein Mangel ist
  das nicht.
- **Labels im normalen Gewicht statt 500:** begründet. egui zeichnet nur die Standardinstanz einer
  variablen Schrift, und Windows liefert keine statische Segoe UI Medium.

**Dichte.** Gemessen auf echten Seiten (Abstand der Zeilenlinien innerhalb eines Grids, Testlauf
mit egui- und mit Windows-Schriften):

| Seite | Zeilen ohne Hilfezeile | Zeilen mit Hilfezeile |
|---|---|---|
| General | — | 66 px (5×), 81 px (3×) |
| Layout | 32 px | 51 px, 66 px (4×) |
| Appearance | 32 px (14×) | 51–106 px (7×) |
| Bar | 30–32 px | — |
| RGB-Gerät (Lighting) | 30–32 px (15×) | 51–94 px (12×) |

- **Ohne Hilfezeile:** wie verlangt 32 px.
- **Eine Hilfezeile in einer Zeile:** 51 px, vertretbar (Scry: 52 px plus Hilfe).
- **Umgebrochene Hilfezeilen:** 66–81 px. Alle zwölf Hilfezeilen der Seite General brechen bei
  einem 1400 px breiten Fenster in 168–226 px Breite auf zwei bis drei Zeilen um. Ursache ist die
  Breite der Editorspalte (P6v10-N2).

**Kontrast** (eigene Rechnung, ergänzend zum Theme-Test):

- **Dunkel:** Fehler auf Hover der Navigation 4,89:1, Fehler auf ausgewählter Fläche 4,80:1,
  `accent_fg` auf Auswahl 5,37:1.
- **Hell:** Fehler auf Hover der Navigation **4,31:1** (N6), schwacher Text auf Feld 5,16:1,
  Text auf Primary 5,42:1.
- **Kontrollkästchen** im Akzent auf der Seite 3,91:1 bzw. 4,17:1, auf einer Karte 3,42:1 bzw.
  3,82:1. Das Häkchen hat 4,35:1, der leere Rand (schwache Farbe) ≥ 4,5:1.
- **Danger-Buttons** ändern unter dem Zeiger nur den Rand: Fehlerrot auf der Feldfläche 5,44:1
  bzw. 5,13:1.
- **Popups und Listen der Combos** sind in beiden Themes deckend, ohne helle Schrift auf Weiß.
- **Feldränder** haben wie bei Scry nur 1,4–1,75:1 gegen die Fläche; das ist eine bewusste
  Übernahme (siehe Hinweise).

**Schrift.**

- **Fehlende Datei:** egui-Schriften. Getestet im Projekt und in meinem Test.
- **Gesperrte Datei:** `std::fs::read` schlägt fehl, die nächste Datei wird genommen. Mein Test
  `a_locked_font_file_is_skipped` ist grün.
- **Kaputte Datei:**
  - Eine Datei ohne gültigen Kopf oder mit einer Tabelle hinter dem Dateiende wird übersprungen.
  - Eine Datei mit intaktem Verzeichnis, aber beschädigtem Inhalt der Pflichttabellen (`head`,
    `hhea`, `maxp`) wird genommen, und epaint bricht ab:
    `Error parsing "SegUIVar.ttf" TTF/OTF font file: InvalidFont`, `epaint fonts.rs:212`
    (P6v10-N1).
- **Startzeit:** gering (siehe Performance).
- **Lizenz:** in Ordnung.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

- **P6v10-N1 – Eine beschädigte Windows-Schrift lässt die Einstellungen beim Start abstürzen.**
  - **Ort:** `crates/settings/src/ui/theme.rs:534-561` (`is_font`), aufgerufen über `read_font`
    (`:503-508`) beim Start (`mod.rs:217`).
  - **Ursache:** Die Prüfung verlangt nur einen gültigen Kopf und die Tabellen `cmap`, `head` und
    `hhea` innerhalb der Datei.
    - ttf-parser (über ab_glyph in epaint) braucht zusätzlich `maxp` und gültige Inhalte, etwa
      einen `head` ≥ 54 Bytes mit `unitsPerEm` 16–16384.
    - epaint behandelt einen Lesefehler mit `panic!` (`epaint-0.33.3/src/text/fonts.rs:212`).
    - Die Schriften werden erst beim ersten Text ihrer Familie geladen. Eine beschädigte
      Cascadia Mono stürzt daher erst beim Öffnen des Texteditors ab.
  - **Folge:** Ist eine der drei Dateien beschädigt (z. B. nach einem Plattenfehler), endet die
    Anwendung bei jedem Start im ersten Frame. Der Kommentar sagt das Gegenteil („a damaged file
    is skipped instead“). Selten, aber ohne Ausweg in der Anwendung.
  - **Beleg:**
    - Meine Tests `a_font_with_a_damaged_table_does_not_stop_the_app` (eine Kopie von
      `segoeui.ttf` mit genulltem `head`) und `a_font_with_too_short_tables_does_not_stop_the_app`
      sind rot.
    - Das selbstgebaute Test-Font des Projekts (`theme.rs:852-866`) besteht `is_font`, würde egui
      aber ebenso abstürzen lassen. Der Test übergibt es nie an egui.
  - **Behebung:**
    - Die Datei mit demselben Parser prüfen, den egui benutzt. Das geht mit
      `ab_glyph::FontRef::try_from_slice` (bereits im Abhängigkeitsbaum) oder ttf-parser in
      derselben Version, sonst mindestens `maxp` und die Mindestlängen von `head`/`hhea`/`maxp`
      mit `unitsPerEm`.
    - Ein Test, der eine solche Datei wirklich an egui übergibt und einen Frame zeichnet.
- **P6v10-N2 – Hilfezeilen brechen in der Editorspalte um; Zeilen mit Hilfe sind 66–81 px hoch.**
  - **Ort:** `crates/settings/src/ui/widgets.rs:459-480` (`row_with_help`: `help_line` im
    `ui.vertical` der Editorspalte), `help_line` (`:356`), Grid mit drei Spalten
    (`widgets.rs:490-494`).
  - **Ursache:** Die Hilfezeile steht in der zweiten Grid-Spalte. Deren Breite ist die des
    breitesten Editors, meist eine Combo von 220 px. Bei Scry spannt `.help` über die ganze
    restliche Breite (`grid-column: 2` in einem Grid `240px 1fr`).
  - **Folge:**
    - Auf *General* brechen alle zwölf Hilfezeilen bei einem 1400 px breiten Fenster auf zwei bis
      drei Zeilen um (168–226 px breit). Die Zeilen sind dort 66 px und 81 px hoch, also höher
      als Scrys 52 px.
    - Ebenso auf *Layout* und bei Teilen von *Appearance* und den RGB-Geräten.
    - Das widerspricht der ausdrücklichen Vorgabe „nicht zu luftig“ gerade auf der ersten Seite.
  - **Beleg:**
    - Meine Tests `wrapped_help_lines` (rot: 12 Hilfezeilen umgebrochen) und
      `the_rows_of_real_pages` (rot: Median 49/51 px über fünf Seiten; ohne Hilfezeile genau
      32 px).
    - `theme::tests::spacing_is_compact` misst nur ein Grid ohne Hilfezeilen.
  - **Behebung:**
    - Die Hilfezeile über die Editor- und die Statusspalte bis zur Seitenbreite laufen lassen,
      etwa mit einer Breite bis etwa 560 px. Alternativ eine eigene Zeile unter dem Editor
      außerhalb der Spaltenbreite.
    - Ein Test, der die Zeilenhöhe einer echten Seite mit Hilfezeilen misst.

### Niedrig

- **P6v10-N3 – Kein sichtbarer Tastaturfokus an Save und an den Navigationszeilen.**
  - **Ort:**
    - `widgets.rs:707-712`: `primary_button` setzt den Rand in allen Zuständen auf die Füllfarbe,
      auch im Zustand `active`, den egui für den Fokus nimmt.
    - `widgets.rs:595-640`: `nav_item` ist per `Sense::click()` fokussierbar, zeichnet aber
      keinen Fokus.
  - **Folge:** Wer mit Tab durch die Seite geht, sieht nicht, wann *Save* oder ein Seiteneintrag
    den Fokus hat. Scry zeichnet ihn (`button:focus-visible`).
  - **Doku:** `settings.md:188` nennt „2 px accent shade“ für den Fokus. Das gilt nur für
    Textfelder (`selection.stroke`); Buttons und Combos haben 1 px (`theme.rs:406` mit
    `widget()`, `:353-361`).
  - **Beleg:** mein Test `keyboard_focus_is_visible` (rot für Save und die Navigation in beiden
    Themes; die Kontrolle mit einem normalen Button ist grün).
- **P6v10-N4 – Das leere Radio der Monitorlisten hebt sich kaum ab.**
  - **Ort:** `monitor_list.rs:157` (`ui.radio`) mit `theme.rs:411` (`inactive.bg_fill =
    f.border`).
  - **Folge:** egui füllt den leeren Kreis mit `bg_fill` und umrandet ihn mit `bg_stroke`, beides
    die Randfarbe der Felder. Das ergibt 1,75:1 (dunkel) bzw. 1,39:1 (hell) gegen die Seite. Das
    leere Kontrollkästchen hat dagegen eigens die schwache Textfarbe (≥ 3:1).
  - **Beleg:** mein Test `an_empty_radio_button_stands_out` (rot, 1,75:1).
- **P6v10-N5 – Das Autostart-Kontrollkästchen ist noch das von egui.**
  - **Ort:** `crates/settings/src/ui/startup.rs:29` (`egui::Checkbox::new`).
  - **Folge:** Auf der Daemon-Seite steht ein 14-px-Kasten in der Randfarbe (1,75:1 bzw. 1,39:1)
    mit grauem Häkchen. Alle anderen Ja/Nein-Einstellungen haben das 18-px-Kästchen im Akzent.
    `settings.md` verspricht „check boxes in the accent colour for true/false settings“.
  - **Beleg:** mein Test `the_autostart_check_box_is_the_accent_check_box` (rot: Kasten 14 × 14).
- **P6v10-N6 – Eine Seite mit Fehlern unter dem Mauszeiger: 4,31:1 im hellen Theme.**
  - **Ort:** `widgets.rs:615-617`: Die Fehlerfarbe bleibt auch auf `surface_hover`.
  - **Folge:** `#d42525` auf `#ebebed` hat 4,31:1, im dunklen Theme sind es 4,89:1. Der
    Kontrast-Test prüft die Fehlerfarbe auf Seite, Feld, Popup und Karte, nicht auf
    `surface_hover`.
  - **Beleg:** mein Test `a_page_with_errors_under_the_pointer` (rot, hell).
  - **Behebung:** unter dem Zeiger normale Schrift, wie bei Einträgen ohne Fehler, oder die Pille
    allein tragen lassen.
- **P6v10-N7 – „Default (1080 px (default))“.**
  - **Ort:** `choices.rs:261` (Label „1080 px (default)“) mit `generic.rs:547-558`
    (`default_label` übernimmt das Label des Eintrags).
  - **Folge:** Unter *Wallpaper → Options* zeigt `max_render_height` ohne Wert die doppelte
    Angabe.
  - **Beleg:** Vorher-nachher-Abgleich `wallpaper-options`.
- **P6v10-N8 – `theme.rs` ist nicht die einzige Stelle für Maße.**
  - **Ort:**
    - rund 35 `add_space`-Literale in den Seiten, darunter 14 px statt `GROUP_GAP` (12 px) in
      `bar.rs:46`, `bar.rs:259` und `monitors.rs:35`;
    - die Pillenmaße in `widgets.rs:628` und `:635`;
    - der Abstand der Navigation in `mod.rs:881`.
  - **Doku:** `settings.md:150` sagt „Everything is defined in `crates/settings/src/ui/theme.rs`“.
  - **Bewertung:** Farben liegen tatsächlich nur dort; Ausnahmen sind die Vorschau-Inhalte von
    Szene, Widget und Gerätelayout, und die sind kein Design. Die verstreuten Abstände machen
    künftige Dichte-Änderungen aber unvollständig.

### Hinweise (kein Befund)

- **Feldränder:** Scrys Randfarben haben gegen Seite bzw. Feld nur 1,4–1,75:1 (WCAG 1.4.11 fordert
  3:1 für Bedienelement-Grenzen). Tessera übernimmt das wie verlangt; Felder bleiben durch die
  deckende Fläche und die Position erkennbar.
- **Hellgrauer Text im hellen Theme auf `selected`:** Schwacher Text hätte dort 4,07:1. Ich habe
  keine Stelle gefunden, die ihn so zeichnet; ausgewählte Einträge nutzen `accent_fg` (5,29:1)
  oder normale Schrift.
- **Messrauschen:** Die Frame-Messungen schwankten zwischen drei Läufen um den Faktor 2 (andere
  Last auf dem Rechner). Die Zahlen oben sind Bereiche, kein exakter Vorher-nachher-Vergleich.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` → `96ef94a`; eigenes `target`, am Ende per
  `cargo clean` gelöscht.
- **Statische Prüfungen:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-settings -p tessera-config --all-targets --locked -- -D warnings`:
    sauber.
  - `--target x86_64-pc-windows-gnu`: nicht geprüft, das Ziel ist für 1.97.0 nicht installiert.
- **Tests:** `cargo +1.97.0 test -p tessera-settings -p tessera-config --locked --no-fail-fast`:
  745 grün, 0 rot, 6 ignoriert. Darunter sind `text_has_enough_contrast_in_both_themes`,
  `input_widgets_have_the_same_height`, `windows_font_is_used_when_present`,
  `font_falls_back_without_file`, `unset_numbers_show_the_value_tessera_uses`,
  `unset_choices_show_the_default`, die übernommenen Tests `review_p6a9`, `review_p7a3/4` und
  `tests/message_texts.rs`.
- **Eigene Tests**, vorübergehend eingehängt und danach wieder entfernt:
  - `review-tests/phase-6-attempt-10-settings.rs` als `crates/settings/src/ui/review_p6a10.rs`:
    13 Tests, 5 grün, 8 rot.
    - **Rot:** N1 (zwei Tests), N2 (zwei Tests), N3, N4, N5, N6.
    - **Grün:** gesperrte Schriftdatei, Schriftkosten, Notwendigkeit der hellen Abstufungen,
      Save/Discard nur bei Änderungen samt Undo, Frame-Kosten.
  - `review-tests/phase-6-attempt-10-pages.rs` als `crates/settings/src/ui/review_p6a10_pages.rs`:
    - schreibt die Texte von 27 Seitenansichten;
    - einmal auf `96ef94a` und einmal mit `crates/settings/src` aus `383b8dc` ausgeführt
      (vorübergehend ausgecheckt, danach wiederhergestellt);
    - Ergebnis: keine verlorenen Beschriftungen, Buttons oder Menüs; nichts geändert.
- **Messungen** (Release-Build, ein egui-Kontext, 10 Frames nach einem Aufwärm-Frame):

  | Messgröße | `383b8dc` (vor Scry) | `96ef94a` |
  |---|---|---|
  | Label je Aufruf | 0,6 µs | 0,6–0,9 µs |
  | Frame mit 40 offenen Geräten (`review_p6a9`) | 12,9 ms | 15–33 ms (3 Läufe, Median 18 ms) |
  | Frame mit 24 offenen Widgets | 14,2 ms | 18–40 ms (Median 19 ms) |
  | Seite General / Appearance | — | 0,3–0,4 ms / 0,4–0,9 ms |
  | „All settings“ zugeklappt | < 0,1 ms | < 0,1 ms |
  | Schriften lesen (3 Dateien, 3,2 MB) | — | 1,4 ms (Debug, warm) bis 14 ms (kalt) |
  | erster Frame mit Windows-Schriften / mit egui-Schriften | — | 2,0–2,4 ms / 0,4–1,4 ms |

- **Nicht ausgeführt** (Vorgaben): keine Tessera-Programme gestartet, auch nicht die
  Einstellungen; kein `tesserac`, keine Named Pipes außerhalb des Test-Namespace, keine Registry.

## Was nur mit der laufenden Anwendung prüfbar ist

- Wie Segoe UI Variable bei 125 % und 150 % Skalierung gerendert wird (egui rastert selbst; kein
  ClearType).
- Ob die Standardinstanz von `SegUIVar.ttf` wirklich die optische Größe „Text“ ist. Laut Code und
  Doku ja; geprüft habe ich nur, dass egui die Datei liest.
- Das Umschalten von Hell und Dunkel zur Laufzeit (`ThemePreference::System`, `theme::follow` je
  Frame).
- Die Tab-Reihenfolge und Fokusführung im echten Fenster (N3).

## Begründung der Note

- **Warum bestanden:**
  - Alle zehn Befunde aus Versuch 9 sind sauber behoben, meist mit Tests über das ganze Schema.
  - Die Angleichung an Scry ist gründlich. Jeder Token ist nachvollziehbar übertragen, die
    Abweichungen sind dokumentiert und mit Zahlen begründet, der Kontrast ist in beiden Themes
    weitgehend getestet.
  - Zeilen ohne Hilfezeile treffen die verlangte Dichte genau.
  - Kein Bedienelement ging verloren, kein Datenerhalt-Versprechen ist gebrochen, das
    Speicherverhalten ist unverändert.
- **Warum nicht höher:**
  - Ein Absturzpfad bei beschädigter Schrift, den der Code ausdrücklich abfangen will (N1).
  - Umgebrochene Hilfezeilen machen ausgerechnet die erste Seite luftiger als Scry (N2).
  - Mehrere kleine Lücken an Rändern des Designs: Fokus, Radio, Autostart-Kästchen, Hover-Kontrast
    (N3–N6).
- **Ergebnis:** 8.7 liegt über der Schwelle von 8.5, also **BESTANDEN**. N1 und N2 sollten vor
  dem nächsten Release behoben werden.

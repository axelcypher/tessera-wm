# Review Phase 6 – Einstellungsanwendung (Versuch 9, Nachtrag: Politur der Einstellungsoberfläche)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `82f7ad6` (eigener Worktree, per `git reset --hard dev`). Gegenstand ist
die vom Auftraggeber vorgezogene Politur der Einstellungsoberfläche in drei Stufen, gegen die
Basis `53f163a`:

- **`b206705` (Fundament):**
  - `crates/settings/src/choices.rs` (Optionsquellen, Feldfilter);
  - `generic::editor_for` mit `Editor::Choice` und „Set, but not used“;
  - keine Klemmung beim Anzeigen;
  - `RgbBackend::fields()/uses()` und eine Warnung in `validate.rs`;
  - 48 Wertebereiche im Schema.
- **`86d0a2a` (FX/RGB-Seiten):**
  - Inspector je Backend;
  - USB-Job `backend/usb.rs`;
  - Slider ohne Klemm-Falle, `Editor::Param`;
  - Geräteliste mit „New device“, Browse-Dialoge.
- **`e5c515e` (Fenster-Manager-Seiten):**
  - Bar-Monitore ohne Datenverlust;
  - `WidgetKind::fields()` mit Test gegen `tessera-bar`;
  - Aktions- und Regel-Editor;
  - Hotkeys („New mode“), Monitore, Laufwerke.

Dazu kommen die Wechselwirkungen mit Undo/Redo, dem Neuladen der Datei und `tesserac check`. Die
Befundliste des Audits (52 Punkte, Gruppen A, B, C) habe ich Punkt für Punkt gegen den Code
geprüft.

Kriterien, Gewichte und Strenge sind die aus Versuch 8. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-6-attempt-9-settings.rs` und
`review-tests/phase-6-attempt-9-config.rs`.

### Zusammenfassung

- **Die drei Vorgaben sind im Kern erfüllt.**
  - Ein RGB-Gerät zeigt im generischen Editor (Lighting-Tab, „All settings“) und im Inspector
    nur die Felder seines Backends. Die Zuordnung `RgbBackend::fields()` stimmt mit dem Code von
    `crates/rgb` überein (`spec.rs:418-553`, `DeviceSpec::new`).
  - Ein Bar-Widget zeigt nur die Optionen seines Typs. `WidgetKind::fields()` wird durch einen
    empirischen Test gegen die echten Widgets geprüft: Jede Option wird gesetzt und die Ausgabe
    verglichen. Das ist die stärkste Absicherung dieser Art im Projekt.
  - Alle Enums und Unions mit festen Werten sind Auswahlfelder. Das prüft ein Test, der das ganze
    Schema durchläuft.
- **Datenerhalt ist durchgängig gut.**
  - Werte außerhalb einer Liste bleiben sichtbar und erhalten.
  - Nichts wird beim Anzeigen geklemmt.
  - Beim Umschalten von Backend oder Widget-Typ werden die alten Werte nicht gelöscht, sondern
    unter „Set, but not used“ mit **Remove** gezeigt. Undo und Redo funktionieren; das habe ich
    eigens getestet.
- **USB-Job und Laufwerksliste sind sicher.**
  - Es wird kein Report gesendet. Die Geräte werden ohne Zugriffsrechte geöffnet, gelesen werden
    nur Attribute, Fähigkeiten und String-Deskriptoren.
  - `GetLogicalDrives` spricht kein Laufwerk an.
  - Die USB-Aufzählung läuft auf dem Worker-Thread, nicht im UI-Thread.
- **`tesserac check` gibt bei typischen Konfigurationen keine Fehlalarme.** Geprüft habe ich die
  Geräte des Auftraggebers und 58 vollständige TOML-Beispiele der Doku. Eine Ausnahme sind
  migrierte yasb- und komorebi-bar-Konfigurationen (P6v9-N3, Migration also höchstens niedrig).
- **Neue Befunde:**
  - ein mittlerer: Ein nicht gesetztes `rotation` erscheint als −360°, eine Folge der neuen
    Wertebereiche;
  - mehrere niedrige: eine gültige Zonen-Schreibweise gilt als „not in the list“, drei
    verschiedene Editoren für Monitorlisten, Kosten der Label-Suche pro Frame, Doppelungen nach
    den drei parallelen Stufen, ungenaue Doku-Formulierung zum USB-Job.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.7 | <ul><li>**Keine Klemmung beim Anzeigen:** `clamp_existing_to_range(false)` und `SliderClamping::Edits`; geschrieben wird nur bei echter Änderung (`v != current`), auch in `fx.rs`, `scene.rs`, `widget_editor.rs` und `device_layout.rs`. Belegt durch die Tests „rendering changes nothing“ auf allen Seiten und durch meinen Test ohne laufende Dienste.</li><li>**Choice-Editor erhält Werte:** Ein nicht gelisteter Wert wird mit „(not in the list)“ bzw. dem Textfeld von „Other value…“ gezeigt und bleibt erhalten (`generic.rs:474-524`).</li><li>**Umschalten löscht nichts:** Nach dem Wechsel von Backend oder Widget-Typ bleiben `host`/`led_count` bzw. `path` in der Datei und erscheinen unter *Set, but not used* (meine Tests `switching_the_backend_keeps_the_other_keys`, `changing_a_widget_type_keeps_its_options`, mit Undo/Redo). Eine Ausnahme ist der Moduswechsel der Bar-Monitore (N5).</li><li>**Bereichsfehler einmal:** Ein Wert außerhalb des Bereichs wird trotz Schema- und Validierungsprüfung nur einmal gemeldet (gleiche Meldung, `Problems::new` entfernt Duplikate; mein Test).</li><li>**Zuordnungen stimmen:**<ul><li>`RgbBackend::fields()` gegen `crates/rgb/src/spec.rs` (OpenRGB `host`/`port`/`match`/`zone`; WLED/Govee `host`/`port`/`led_count`; Nanoleaf `token`; QMK `layout_file`; Fusion 2 `zone`/`led_count`; USB `hid_match`);</li><li>die Sonderregel „`led_count` nur bei D_LED“ gegen `fusion2_device` in `validate.rs:1019-1046`;</li><li>`assigned_monitors` gegen `tessera_core::wm::assign_monitors`;</li><li>`BarAction::applies_to` gegen `Widget::action` (Test im Bar-Crate).</li></ul></li></ul>**Abzüge:**<ul><li>**N1 (mittel):** Ein nicht gesetztes `rotation` eines Geräts erscheint als −360,0° (neuer Bereich ohne Schema-Default, `generic.rs:424` fällt auf `min` zurück).</li><li>**N2:** `zone = "d_led1"` (gültig) heißt „not in the list“.</li><li>**N5:** Der Moduswechsel der Bar-Monitore verwirft die Liste (nur Undo bringt sie zurück).</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.9 | <ul><li>Alle 52 Audit-Punkte sind umgesetzt (Tabelle unten), auch die kleinen: Hinweistexte neuer Map-Einträge, `options` ohne Doppelte, ⋯-Menüs für Modi und Widgets, Browse-Dialoge, Gruppen der Daemon-Seite, Alltagslabels.</li><li>**Ohne Tessera/FX-Dienst:** keine erfundenen Monitore mehr (Bar, Regel-Builder, Wallpaper-Widgets, neue Monitorzuordnung); Quellen ohne Daten werden zum Textfeld mit ⓘ und Hinweis. Mein Test rendert neun Seiten ohne Dienste: nichts ändert sich, kein „Monitor 2“.</li><li>Die Vorgabe „Felder nur, wo sie gelten“ ist über RGB hinaus auf Bar-Widgets, `[rgb]` (Effekt nur bei `source = "effect"`), die Fusion-2-LED-Zahl und *Dot after silence* übertragen.</li></ul>**Offen:**<ul><li>**N4:** drei verschiedene Editoren für dieselbe Monitorliste.</li><li>**N9:** Einträge von `wallpaper.schedule` zeigen `interval_minutes`/`shuffle` auch ohne Playlist.</li><li>`bar.widgets.*.interface` bleibt Freitext, obwohl Windows die Adapter kennt (im Audit so empfohlen; kein eigener Befund).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.8 | <ul><li>Herausragend:<ul><li>`widget_kind_fields_match_the_widgets` (`crates/bar/src/widget.rs`: jede Option, jeder Typ, jede Geste, gegen echte Widgets);</li><li>`listed_values_are_never_text_fields` (das ganze Schema, unabhängig vom Schema-Leser der App);</li><li>die Doku-Tabellen per Test gegen `fields()`;</li><li>der USB-Job gegen einen simulierten Bus mit den Geräten des Auftraggebers;</li><li>„Rendern ändert nichts“ auf jeder umgebauten Seite, mit und ohne Daten und mit geöffnetem „Other value…“.</li></ul></li><li>Die kopflosen Seitentests (`test_support::render`) prüfen auch angezeigte Texte, nicht nur fehlende Schreibzugriffe.</li></ul>**Abzüge:**<ul><li>Kein Test für ungesetzte Werte mit neuem Bereich (N1).</li><li>Kein Test für alternative Schreibweisen fester Werte (N2).</li><li>Kein Test für das Zusammenspiel Migration → Check (N3).</li><li>Die Tests in `bar.rs`, `generic.rs` und `monitors.rs` bauen `doc()`/`show()` selbst nach, statt `test_support` zu nutzen.</li></ul> |
| Performance / geringe Last | 10 % | 8.5 | <ul><li>Die Optionslisten werden pro Frame neu berechnet, sind aber billig (gemessen 7 µs pro Liste im Debug-Build).</li><li>USB-Aufzählung im Worker, einmal je Besuch der RGB-Seite.</li><li>`GetLogicalDrives` einmal je Seitenwechsel (Bitmaske, kein Laufwerkszugriff).</li><li>„All settings“ zugeklappt: 0,9 ms pro Frame.</li></ul>**Abzug (N6):** Die Label-Suche ist der größte Einzelposten pro Feld. `setting_text` durchsucht bis zu dreimal die Tabelle `SETTINGS` mit jetzt rund 250 Einträgen und baut mit `map_pattern` einen Pfad über das Schema, je Feld zweimal (Label und Hilfe). Gemessen: 9 µs pro Aufruf im Release-Build, etwa 60 % eines Frames mit vielen offenen Abschnitten; 40 offene Geräte kosten 26 ms pro Frame (Zahlen unter „Testlauf“). |
| Codequalität | 10 % | 8.4 | <ul><li>`choices.rs` ist sauber dokumentiert; Quellen, Filter und Tabellen sind per Test gegen das Schema abgeglichen (jedes Muster ist ein Schlüssel).</li><li>`RgbBackend::fields()` und `WidgetKind::fields()` sind die eine Quelle für UI, Validierung und Doku.</li><li>Die `debug_assert!` in `validate.rs` sichern die Vollständigkeit der Schlüssellisten.</li><li>Clippy 1.97.0 mit `-D warnings` und `fmt` sind sauber.</li></ul>**Abzüge (N7):** Doppelungen nach den drei parallelen Stufen:<ul><li>zwei Filtertabellen mit verschiedener Signatur;</li><li>drei Kopien des ⓘ-Hinweises;</li><li>zwei Parser für eingetippte Monitore mit verschiedener Semantik;</li><li>eine Nachbildung von `assign_monitors`;</li><li>die Farbwahl nach Schweregrad achtmal.</li></ul>Dazu ein Meldungstext mit eingebetteten Leerzeichen (N8). |
| Dokumentation | 10 % | 8.9 | <ul><li>`docs/settings.md` beschreibt die Auswahlfelder als Tabelle (Feld → angebotene Werte), *Other value…*, ⓘ, *Set, but not used* und jede Seite.</li><li>`docs/bar.md` und `docs/rgb.md` haben die Tabellen „Optionen je Typ/Backend“, per Test abgeglichen.</li><li>Der CHANGELOG ist ausführlich und nennt die behobenen Datenverluste.</li></ul>**Abzug (N10):** `settings.md:100` und `CHANGELOG.md:223` sagen „nothing is sent to the devices“. Tatsächlich fragt die Aufzählung bei jedem HID-Gerät die String-Deskriptoren ab: keine Reports und nichts an den LEDs, aber eine Anfrage an das Gerät. Das Modul `backend/usb.rs` formuliert es richtig. |

**Rechnung:** 0.35·8.7 + 0.20·8.9 + 0.15·8.8 + 0.10·8.5 + 0.10·8.4 + 0.10·8.9
= 3.045 + 1.780 + 1.320 + 0.850 + 0.840 + 0.890 = **8.725 ≈ 8.7**

## Status der Audit-Befunde (zusammengefasst)

| Gruppe | Punkte | Status | Belege / Anmerkungen |
|---|---|---|---|
| (a) Fundament/generisch: A1–A11 | 11 | **alle behoben** | <ul><li>A1, A4: `Editor::Choice`; Test über das ganze Schema.</li><li>A2: `FIELD_FILTERS`.</li><li>A3, A5: keine Klemmung; 48 Bereiche, aber N1 als Nebenwirkung.</li><li>A6: `unused_backend_keys` ohne Fehlalarme bei typischen Konfigurationen (mein Test).</li><li>A7: Paketliste und Snapshot auch für All/Other.</li><li>A8, A11: Labels für `[]` und `<name>`, aber N6 als Kosten.</li><li>A9, A10: erledigt.</li></ul> |
| (b) Fenster-Manager-Seiten: B1–B23 | 23 | **alle behoben** | <ul><li>B1/B6: `toggled` erhält alle Einträge (Test), keine erfundenen Monitore; der Moduswechsel verwirft die Liste (N5).</li><li>B2: `WidgetKind::fields()` mit empirischem Test.</li><li>B3: `action_editor` mit `BarAction::applies_to`.</li><li>B4: Typ-Auswahl.</li><li>B5/B15: ⋯-Menüs.</li><li>B7: `GetLogicalDrives`.</li><li>B8: `icons` über `KEY_SOURCES`.</li><li>B9: `choices` statt `monitor_choices`.</li><li>B10/B12: ▾ und Bedingungslisten.</li><li>B11: `generic::fields`.</li><li>B13/B14: offene Programme, „New mode“ mit gültiger Kombination.</li><li>B16/B17: Layout generisch, Bereiche aus dem Schema, *Now:* nach Tessera-Logik.</li><li>B18: Combo-Breite nur im laufenden Programm prüfbar.</li><li>B19–B23: Labels, Daemon-Gruppen, Browse, Hinweise, `unchosen_values`.</li></ul> |
| (c) FX/RGB-Seiten: C1–C18 | 18 | **alle behoben** | <ul><li>C1–C3: Inspector mit `simple_editor` je Backend-Feld; N2 betrifft die Zonen-Schreibweise.</li><li>C4: USB-Job.</li><li>C5: `request_controllers`.</li><li>C6/C7/C12: Slider über den ganzen Bereich, ohne Klemmung (Tests).</li><li>C8/C9: Monitor über `MonitorIndex`, `next_monitor`.</li><li>C10: Zeiten und Render-Höhen.</li><li>C11/C17: Browse.</li><li>C13: `Editor::Param`.</li><li>C14: Effekt nur bei `source = "effect"`.</li><li>C15: Labels.</li><li>C16: „New device“ mit Backend zuerst.</li><li>C18: Monitore der Wallpaper-Widgets aus `Source::Monitors`.</li></ul> |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

- **P6v9-N1 – Ein nicht gesetztes `rotation` erscheint als −360°.**
  - **Ort:** `crates/settings/src/ui/generic.rs:423-426` mit dem neuen Bereich in
    `crates/config/src/fx.rs:1016`.
  - **Ursache:** `rotation` hat `skip_serializing_if = "is_zero"`, deshalb schreibt schemars
    keinen Default ins Schema. `Editor::Number` zeigt ohne Wert `min`, und der ist seit dem
    neuen Bereich −360 statt bisher 0.
  - **Folge:** Jedes nicht gedrehte Gerät zeigt im Lighting-Tab und auf „All settings“
    *Rotation −360.0*. Wer daran zieht, schreibt −359,5 statt 0,5.
  - **Beleg:** mein Test `an_unset_rotation_is_shown_as_zero` (rot). Laut Schema-Durchlauf ist
    das das einzige Feld mit Bereich, Untergrenze ≠ 0 und ohne Default. Der Inspector ist nicht
    betroffen, er nutzt `item.rotation()`.
  - **Behebung:**
    - Ohne Wert 0 zeigen, wenn 0 im Bereich liegt (`min.max(0)` wie bei `Editor::Integer`),
      oder der Schema-Knoten bekommt einen Default.
    - Ein Test, dass kein ungesetztes Feld mit Bereich einen anderen Wert als seinen Default
      zeigt.

### Niedrig

- **P6v9-N2 – Eine gültige Fusion-2-Zone heißt „not in the list“.**
  - **Ort:** `crates/settings/src/choices.rs:608-622` (geschlossene Liste) mit dem exakten
    Vergleich in `generic.rs:474`.
  - **Folge:** `zone = "d_led1"` ist gültig (`Fusion2Zone::parse` ignoriert Groß- und
    Kleinschreibung, `_` und `-`, und so steht es auch in der Doku). Der Editor zeigt aber
    „d_led1 (not in the list)“ mit Textfeld. `rgb_device_fields` erkennt die Zone dagegen richtig.
  - **Beleg:** mein Test `a_valid_zone_spelling_is_not_called_unlisted` (rot).
  - **Behebung:** den Wert über `Fusion2Zone::parse` dem Listeneintrag zuordnen.
- **P6v9-N3 – Migrierte Bar-Konfigurationen erzeugen neue Warnungen (Migration).**
  - **Ort:** `crates/config/src/migrate/yasb.rs:680-682` (yasb `update_interval` bei jedem Typ)
    und `crates/config/src/migrate/bar.rs:100-110` (komorebi-bar `data_refresh_interval`).
  - **Folge:** Beide schreiben `interval_ms` auch für `clock` und `volume`. `tesserac check`
    meldet danach „interval_ms is not used by clock widgets“.
  - **Beleg:** mein Test `a_migrated_yasb_clock_is_not_warned_about` (rot, zwei Warnungen).
  - **Schweregrad:** nach Vorgabe des Auftraggebers höchstens niedrig.
  - **Behebung:** `interval_ms` nur übernehmen, wenn `kind.uses("interval_ms")`, sonst als
    übergangen berichten.
- **P6v9-N4 – Drei Editoren für dieselbe Monitorliste.**
  - **Ort:** `bar.rs:123-245` (`monitor_selection`), `widget_editor.rs:556-634`
    (`monitors_editor`) und die generische Liste auf „All settings“.
  - **Folge:** `bar.monitors`/`bar.overrides[].monitors` und `wallpaper.widgets[].monitors`
    haben denselben Typ (`BarMonitor`), sehen aber verschieden aus und verhalten sich verschieden:
    - Die Bar hat Radio *all/primary/these* mit ✖-Chips und **➕ Add**.
    - Das Widget hat ein Kontrollkästchen *every monitor*, „primary“ als Kontrollkästchen und
      ein Textfeld mit Add.
  - **Parser:** `typed_monitor` (`bar.rs:89`) und `parse_monitor` (`widget_editor.rs:209`)
    unterscheiden sich bei `"Primary"` und `"-1"`.
  - **Bewertung:** widerspricht Vorgabe 3 („konsistent“).
- **P6v9-N5 – Der Moduswechsel der Bar-Monitore verwirft die Liste.**
  - **Ort:** `bar.rs:133-145` und `first_list` (`:80`).
  - **Folge:** Ein Klick auf *all* oder *primary* überschreibt `[0, "left", "DELL"]`. Zurück zu
    *these:* beginnt mit den verbundenen Monitoren, nur Undo bringt die Namen zurück.
  - **Behebung:** die letzte Liste im `UiState` merken.
- **P6v9-N6 – Die Label-Suche kostet pro Feld und Frame mehr als alles andere außer egui.**
  - **Ort:** `generic.rs:39-84`, aufgerufen in `render_fields` (`:189-190`) je Feld zweimal.
  - **Ursache:** Bis zu drei lineare Suchen in `SETTINGS` (rund 250 Einträge) und ein
    `map_pattern`, der das Schema abläuft.
  - **Messung:** 9 µs pro Label im Release-Build (61 µs im Debug-Build), etwa 60 % eines Frames
    mit 40 offenen Geräten (26 ms im Release-Build). Im Normalfall (ein, zwei offene Abschnitte)
    unkritisch.
  - **Behebung:** Labels pro Muster cachen oder `SETTINGS` einmal in eine `HashMap` legen.
- **P6v9-N7 – Doppelungen nach drei parallelen Stufen.**
  - **Filtertabellen:** `FIELD_FILTERS` und `NAMED_FIELD_FILTERS` (`choices.rs:641-661`) mit zwei
    Signaturen; eine Tabelle mit `fn(&str, &Table)` genügte.
  - **ⓘ-Hinweis:** dreimal (`generic.rs:529`, `rules_page.rs:466`, `widget_editor.rs:610`).
  - **Monitorzuordnung:** `assigned_monitors` (`monitors.rs:230`) bildet
    `tessera_core::wm::assign_monitors` nach, statt sie aufzurufen (Drift-Gefahr).
  - **Schweregrad-Farbe:** die Titelfärbung nach Schweregrad in acht Kopien.
  - **Test-Helfer:** `doc()`/`show()` in `bar.rs`, `generic.rs` und `monitors.rs` trotz
    `test_support`.
- **P6v9-N8 – Meldung mit eingebetteten Leerzeichen.**
  - **Ort:** `choices.rs:597`.
  - **Folge:** „… or a part of the product                      name.“ Die Zeilenfortsetzung
    fehlt (`\`), daher steht ein Block Leerzeichen im Tooltip.
- **P6v9-N9 – Zeitplan-Einträge zeigen Felder, die nicht gelten.**
  - **Ort:** generisch (`wallpaper.schedule[]` hat keinen Eintrag in `FIELD_FILTERS`).
  - **Folge:** `interval_minutes` und `shuffle` gelten nur für eine Playlist; die Validierung
    warnt sonst (`validate.rs:1258`). `wallpaper` und `playlist` schließen sich aus. Der Editor
    zeigt trotzdem alle vier.
  - **Bewertung:** Vorgabe 1 sinngemäß auf eine weitere Tabelle übertragen.
- **P6v9-N10 – „Nothing is sent to the devices“ ist zu stark formuliert.**
  - **Ort:** `docs/settings.md:100`, `CHANGELOG.md:223`.
  - **Folge:** `HidD_GetManufacturerString`/`HidD_GetProductString`
    (`crates/rgb/src/hid_windows.rs:186-187`) fragen bei jedem HID-Gerät die String-Deskriptoren
    ab, weil der Filter alle annimmt. Kein Report und nichts an den LEDs, aber eine Anfrage an
    das Gerät, die auch ein schlafendes USB-Gerät weckt. `backend/usb.rs:5-11` sagt es richtig;
    die Doku sollte es übernehmen.

### Hinweise (kein Befund)

- **Feldreihenfolge der Geräte:** Im Lighting-Tab stehen erst die gesetzten Schlüssel, dann die
  übrigen alphabetisch nach Schlüssel. *Host* und *Port* liegen so weit auseinander, *X*, *Y* und
  *Width* stehen am Ende. Das Verhalten des generischen Editors ist nicht neu, fällt aber jetzt
  auf, weil die Geräteliste der Haupteditor ist.
- **Leere Bedingung:** ➕ neben einer Bedingung fügt `""` an („equals ''“). Solange nichts
  eingetragen ist, passt die Regel auf kein Fenster, und die Validierung sagt dazu nichts.
- **Dateidialog und Neuladen:** Das Ergebnis eines offenen Dateidialogs ist an einen `KeyPath`
  mit Index gebunden. Wird die Datei währenddessen neu geladen und die Liste umsortiert, landet
  der Pfad beim falschen Element. Das ist ein Randfall.
- **OpenRGB-Controller:** `match` bietet nur die Controller an, die der FX-Dienst selbst
  hinzugefügt hat. Der eigene Controller eines Geräts erscheint daher als „Other value…“. Das ist
  dokumentiert und folgerichtig.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` → `82f7ad6`; eigenes `target`, am Ende per
  `cargo clean` gelöscht.
- **Statische Prüfungen:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-settings -p tessera-config -p tessera-bar -p tessera-cli -p tessera-rgb --all-targets --locked -- -D warnings`:
    sauber.
  - `--target x86_64-pc-windows-gnu`: nicht geprüft, das Ziel ist auf diesem Rechner nicht
    installiert.
- **Tests:** `cargo +1.97.0 test -p tessera-settings -p tessera-config -p tessera-bar -p tessera-cli -p tessera-rgb --locked --no-fail-fast`
  mit meinen vorübergehend eingehängten Tests: 1164 Tests der Projekt-Suites grün, 0 rot,
  9 ignoriert. Darunter sind `widget_kind_fields_match_the_widgets`,
  `listed_values_are_never_text_fields`, `backend_fields`, `widget_kind_fields`,
  `keys_other_backends_read` und `the_recognised_devices_of_a_simulated_bus`.
- **Eigene Tests**, vorübergehend eingehängt und danach wieder entfernt:
  - `review-tests/phase-6-attempt-9-settings.rs` als `crates/settings/src/ui/review_p6a9.rs`:
    8 Tests, davon 6 grün und 2 rot (N1, N2).
    - Grün: Bereichsfehler einmal; Backend-Wechsel mit Undo/Redo; Wechsel des Widget-Typs; neun
      Seiten ohne Dienste; Neuladen bei offenem „Other value…“; Messung.
  - `review-tests/phase-6-attempt-9-config.rs` als `crates/config/tests/review_p6a9.rs`:
    3 Tests, davon 2 grün und 1 rot (N3).
    - Grün: keine Fehlalarme bei der Konfiguration des Auftraggebers und bei 58 Doku-Beispielen.
- **Messung** (`frame_costs_with_many_fields`, ein egui-Kontext, 10 Frames nach einem
  Aufwärm-Frame), Debug-Build / Release-Build:

  | Messgröße | Debug | Release |
  |---|---|---|
  | Frame mit 40 offenen Geräteabschnitten | 188 ms | 26 ms |
  | Frame mit 24 offenen Widget-Abschnitten | 275 ms | 39 ms |
  | „All settings“ zugeklappt | 0,9 ms | < 0,1 ms |
  | eine Optionsliste | 7 µs | 2 µs |
  | Label, Schema-Knoten und Filter je Feld | 102 µs | 15 µs |
  | davon das Label (je Aufruf, zwei pro Feld) | 61 µs | 9 µs |

  Die Label-Suche (N6) macht bei vielen offenen Feldern also rund 60 % des Frames aus. Im
  Normalfall mit einem oder zwei offenen Abschnitten bleibt der Frame im Release-Build unter 2 ms.
- **Nicht ausgeführt** (Vorgaben):
  - keine Tessera-Programme gestartet, kein `tesserac`;
  - keine echte USB-Aufzählung: Der ignorierte Test `the_devices_of_this_pc` liefe ohne Reports,
    ich habe ihn trotzdem nicht ausgeführt;
  - keine Named Pipes.

## Was nur mit der laufenden Anwendung prüfbar ist

- Breite und Umbruch der Combos in den Zeilen (B18, Inspector, *New device*) bei 100 % und 150 %
  Skalierung.
- Die echte USB-Liste auf dem Rechner des Auftraggebers: ob GMMK, Kone Aimo, H115i, QuadCast S
  und die ITE-8297 mit dem richtigen Backend erscheinen, und wie lange die Aufzählung den
  Worker-Thread belegt, während SignalRGB läuft.
- `Now:` der Monitorseite mit echten Monitoren und echter Tessera-Reihenfolge.
- Die OpenRGB-Controller-Abfrage des Lighting-Tabs mit laufendem FX-Dienst.
- Das Verhalten der Browse-Dialoge (Fokus, Abbrechen, zweiter Dialog gesperrt).

## Begründung der Note

- **Warum bestanden:**
  - Der Umfang ist groß (rund 6 200 Zeilen) und sorgfältig umgesetzt.
  - Alle 52 Audit-Punkte sind behoben.
  - Die beiden Vorgaben „nur geltende Felder“ und „feste Werte als Auswahl“ sind über Tabellen
    umgesetzt, die UI, Validierung und Doku teilen, und durch ungewöhnlich starke Tests
    abgesichert.
  - Kein Datenverlust beim Anzeigen oder Umschalten von Backend und Typ.
  - Der USB-Job sendet keine Reports.
- **Warum nicht höher:**
  - Ein angezeigter Falschwert (N1) als direkte Nebenwirkung der neuen Bereiche.
  - Kleinere Inkonsistenzen (N2, N4, N5, N9) gegen Vorgabe 3.
  - Messbare Kosten der Label-Suche (N6).
  - Doppelungen aus den drei parallelen Stufen (N7).
- **Ergebnis:** 8.7 liegt über der Schwelle von 8.5, also **BESTANDEN**. N1 sollte vor dem
  nächsten Release behoben werden.

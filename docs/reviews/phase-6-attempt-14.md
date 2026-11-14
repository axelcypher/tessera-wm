# Review Phase 6 – Einstellungsanwendung (Nachtrag: Lyrics-Widget auffindbar, Musik-Einstellungen der Audiospur) (Versuch 14)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Kurzer Nachtrag zur Rückmeldung des Auftraggebers zu v0.3.0. Er fand das Lyrics-Widget nicht. Beim
Heartbeat konnte er nur zwischen Lautstärke und Beat wählen, nicht die Frequenzbänder usw. Geprüft
wurde die nicht committete Behebung auf `dev` (Basis `d7f7a8c`), und nur in diesen Dateien:
`settings/src/ui/bar.rs`, `settings/src/choices.rs`, `settings/src/ui/widget_editor.rs`,
`config/src/bar.rs`, `bar/src/widget.rs`, das Schema, `docs/bar.md`, `docs/configuration.md`,
`docs/settings.md` und `CHANGELOG.md`. Fremde Änderungen anderer Sitzungen im Arbeitsbaum (`core`,
`rgb`, `settings/src/rules.rs` u. a.) habe ich nicht bewertet. Am Produktcode habe ich nichts
geändert. Meine Tests liegen in `review-tests/phase-6-attempt-14.rs`. Sie liefen vorübergehend als
`ui/review_p6a14.rs`. Modul und Eintrag in `ui/mod.rs` sind wieder entfernt.

| Prüfung | Ergebnis |
|---|---|
| `cargo +1.97.0 test -p tessera-settings -p tessera-bar -p tessera-config` | grün (settings 369, 2 ignoriert; bar und config grün) |
| `cargo +1.97.0 clippy -p tessera-settings -p tessera-bar -p tessera-config --all-targets -- -D warnings` | sauber |
| `cargo fmt --all -- --check` (nur lesend) | sauber |
| meine 5 Review-Tests | 3 grün, 2 rot (P6v14-N1, P6v14-N2) |

### Zusammenfassung

- **Die Rückmeldung ist behoben.**
  - **Lyrics:** Die Typliste von „New widget“ sagt jetzt, was jeder Typ zeigt (`bar_kind_summary`).
    Die Wahl eines Typs schlägt einen Namen vor. **➕ Add lyrics** steht da, solange kein
    Lyrics-Widget in der Leiste ist. Die Optionen haben eine eigene Gruppe: Offset-Slider, LRCLIB
    mit Hinweis, was gesendet wird, Ordner, Reveal und Fallback als lesbare Auswahl. Die
    generischen Zeilen dieser Schlüssel erscheinen nicht doppelt.
  - **Audiospur:** „Listens to“ folgt direkt auf „Reacts to“. Danach kommen nur die Slider des
    Modus (`music_rows`). Das passt zum Modell in `config/src/trace.rs:496,576-583`: Im Beat-Modus
    wirkt `smoothing` nur über den Jitter. Ausgeblendete Werte bleiben in der Datei, denn das
    Zeichnen schreibt nichts (getestet). **Output device** schreibt das globale
    `wallpaper.audio_device`, nicht in das Widget (getestet).
- **Fallback-Default `title`:** Bar-Logik (`widget.rs:1218`), Enum-Default, Schema, beide
  Referenzen, das Beispiel in `bar.md` und CHANGELOG (*Configuration*, mit dem Weg zurück) stimmen
  überein. Ohne Künstler und Titel bleibt das Widget verborgen (getestet).
- **Schnell-Hinzufügen:**
  - Ein definiertes, aber nicht platziertes Lyrics-Widget wird wiederverwendet.
  - Ein belegter Name wird umgangen (`lyrics2`).
  - Ohne `[bar]` bleibt das Default-Center (`clock`) erhalten.
  - Gesperrte Schlüssel blenden den Knopf aus.
- **Schwächen:** Der Namensvorschlag zählt platzierte eingebaute Widgets ohne Tabelle nicht als
  belegt (N1). „One undo step“ stimmt nicht (N2).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.6 | Ausgeblendete Werte bleiben. Zeichnen schreibt nichts. `audio_device` landet global. Der Fallback ist richtig. **Abzug:** N1 (doppelte Platzierung durch den Vorschlag), N2 (zwei Undo-Schritte). |
| Feature-Vollständigkeit | 20 % | 9.0 | Beide Beschwerden sind vollständig adressiert, auch über das Verlangte hinaus: Gerät, Gruppierung, Hilfetexte je Modus. |
| Testqualität & Abdeckung | 15 % | 8.6 | Gute Klick-Tests mit dem Headless-Harness (Add lyrics, Output device), Modus-Zeilen, `is_dirty`-Prüfungen. **Lücken:** kein Undo-Test, und der Namensvorschlag in `new_widget_row` (Typwahl → Name) ist nicht durch die Oberfläche getestet. `free_name` ist nur mit definierten Tabellen geprüft. |
| Performance / geringe Last | 10 % | 8.9 | `quick_add` bestimmt je Frame die platzierten Widgets und deren Art (kleine Klone). Das ist vernachlässigbar. |
| Codequalität | 10 % | 8.7 | Klar geschnitten: `add_widget` ist gemeinsam für „New widget“ und „Add lyrics“, `MusicRow` hat `key` und `help`. Kein `unwrap` im Produktcode. **Abzug:** N3. |
| Dokumentation | 10 % | 8.8 | `settings.md`, `bar.md`, `configuration.md` und CHANGELOG sind konsistent, der Anker `#lyrics-05-s` passt. „suggests a free name“ (`settings.md:276`) und „one undo step“ (`bar.rs:226`) stimmen nicht ganz. |

**Rechnung:** 0.35·8.6 + 0.20·9.0 + 0.15·8.6 + 0.10·8.9 + 0.10·8.7 + 0.10·8.8
= 3.010 + 1.800 + 1.290 + 0.890 + 0.870 + 0.880 = **8.74 ≈ 8.7**

## Status früherer Befunde

Die Änderung berührt keinen früheren Befund. P6v13-N1 (Tastenfelder eines Modus aus den
Maschinen-Defaults) war nicht Gegenstand und bleibt offen.

## Geprüft (kurz)

Diff der genannten Dateien. Die Semantik von `smoothing`, `jitter` und `sensitivity` in
`config/src/trace.rs`. Die Undo-Gruppierung in `document.rs` (`snapshot`, `set`, `edit_array`).
`own_items` mit Default-Sektionen. Der Sperrstatus in `row_with`. Theme-Tokens: `GAP_M`, `GAP_L`,
`widgets::grid` und `row_with_help`, Combo-Breite 220 wie bei `edit_enum`, `s::ADD`.

## Neue Befunde

### P6v14-N1 (mittel) – Namensvorschlag nicht frei bei platzierten eingebauten Widgets
`free_name` (`crates/settings/src/ui/bar.rs:201-208`) zählt einen Namen nur als belegt, wenn
`[bar.widgets.<name>]` existiert. Eingebaute Widgets stehen aber oft ohne Tabelle in der Leiste,
etwa `clock` im Default-Center. In einer leeren Konfiguration schlägt die Typwahl `clock` daher
„clock“ vor. **Add** legt dann `[bar.widgets.clock]` an und setzt dasselbe Widget ein zweites Mal
rechts ein. Es entsteht keine zweite Uhr `clock2`, und Optionen wirken auf beide. Mein Test
`suggested_name_is_not_a_placed_builtin` schlägt fehl. Behebung: In `taken` auch die Namen aus
`placed_widgets` (und den Overrides) als belegt zählen.

### P6v14-N2 (niedrig) – „Add lyrics“/„Add“ sind zwei Undo-Schritte
`add_widget` (`crates/settings/src/ui/bar.rs:226-238`) verspricht „one undo step“. `set` und
`insert` legen aber je einen Schnappschuss an (`document.rs:490-498`). Ein Strg+Z entfernt nur die
Platzierung, die leere Tabelle `[bar.widgets.lyrics]` bleibt (Test `add_lyrics_is_one_undo_step`
rot). Das Verhalten gab es schon im alten „New widget“-Code. Daten gehen nicht verloren.
Behebung: Beide Änderungen in einem Schritt (z. B. eine Gruppierungs-API im `Document`), dazu ein
Undo-Test.

### P6v14-N3 (niedrig) – Kleinigkeiten im Code
- `choice` in `crates/settings/src/ui/bar.rs:396` dupliziert `choice` aus `widget_editor.rs:166`
  (gleiche Signatur, gleiches Verhalten).
- `output_device_row` umschließt den Editor zusätzlich mit `add_enabled_ui(!locked, …)`
  (`widget_editor.rs:774`). Das tut `row_with` schon.

## Nicht geprüft

Keine Programme gestartet, keine Bedienung des Desktops (Vorgabe). Das Aussehen nur über die
Headless-Zeichnung der vorhandenen Tests, die Breite der Typliste mit `TextWrapMode::Extend` nicht
optisch.

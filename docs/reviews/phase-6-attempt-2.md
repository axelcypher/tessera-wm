# Review Phase 6 – Einstellungsanwendung (Versuch 2)
**Note: 8.2 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Die Nachbesserung ist gründlich. Alle 17 Befunde aus Versuch 1 sind behoben, P6-N8 nur teilweise.
- **Neue Bausteine:**
  - `raw_text::plan_save` ist ein testbarer Zustandsautomat für das Speichern mit Text im TOML-Editor.
  - Zeilenenden werden pro Zeile erhalten und *vor* der Verifikation wiederhergestellt (`line_endings`).
  - `storage` folgt symbolischen Links, schreibt Hardlinks an Ort und Stelle (mit Rückschreiben bei Fehlern) und hält fünf Backup-Generationen.
  - Hotkeys werden kanonisiert, Policy-Sperren gelten auch unterhalb von Bindungen. Ein Differenztest gegen den Loader gehört jetzt zum Projekt.
  - Speichern läuft auf einem eigenen Datei-Thread.
- **Bestätigung im GUI:** Unter Xvfb sind P6-H1, P6-M5 und P6-N4 behoben. Ctrl+S speichert getippten Text, der Editor behält beim Tippen den Fokus, und ein zweites Ctrl+S schreibt nichts.
- **Eigene Tests:** 10 + 2 `ok_*`-Tests bestanden. Darunter sind ein Zufallstest mit gemischten Zeilenenden, ein Zufalls-Differenztest über Defaults, Benutzerdatei und Policy, ein Test aller TOML-Beispiele der Doku gegen den Loader, das Rückschreiben bei vollem Datenträger sowie Symlink-Schleifen und Backup-Rotation über Links.
- **Prüfungen:** Clippy (Linux und Windows), rustdoc und alle 136 Tests der Crate sind grün.

Für 8.5 reicht es knapp nicht. Die Schwelle verlangt null bekannte Fehler der Stufe Mittel, und ein mittlerer Fehler ist bestätigt:
- **P6-M7 – Undo nach „Apply text“ oder Import stellt nur die Werte wieder her, nicht den Text.** Die Kommentare der Datei sind danach weg, die Datei gilt als ungespeichert, und das nächste Speichern schreibt sie ohne Kommentare. Bestätigt durch zwei fehlschlagende Tests und einen GUI-Lauf. Das trifft das Kernversprechen der Anwendung („keeps … comments“).

Dazu kommen neun niedrige Befunde, acht davon bestätigt (P6-N11 bis P6-N19):
- Text, der während eines laufenden Speicherns übernommen wird, geht verloren.
- Der Merge meldet einen Wert als „kept“, der verworfen wurde.
- Eine leere Bindungstabelle der Policy weicht vom Loader ab.
- Im TOML-Editor einer CRLF-Datei hinterlässt Backspace ein unsichtbares `\r`, und getippte Zeilen bekommen LF.
- Ein `nan` blockiert jedes Speichern.
- „Reload from disk“ verwirft ungespeicherte Änderungen ohne Rückfrage und ohne Undo.
- Eine getippte Tastenkombination wird von Ctrl+S nicht erfasst.
- Ein Doku-Versprechen zu schreibgeschützten Ordnern stimmt nicht.
- Beim Beenden während eines Speicherns wird der Datei-Thread abgebrochen (vermutet).

Der Windows-Code (Konsole, Aktivierung, Hardlink-Zählung) wurde gelesen und mit Clippy für `x86_64-pc-windows-gnu` geprüft, nicht ausgeführt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.0 | Alle Integritätsbefunde aus Versuch 1 sind behoben und mit Tests belegt. Der Patch-Pfad hält 3000 + 1500 Zufallsbearbeitungen stand, auch mit gemischten Zeilenenden. Links, Hardlinks und Rückschreiben funktionieren, das Rückschreiben ist mit Dateigrößenlimit getestet. Die Effektivwerte stimmen in 300 zufälligen Schichtkombinationen mit dem Loader überein. Abzug: P6-M7 verliert Kommentare. Dazu Randfälle mit stillem Verlust (P6-N11 übernommener Text, P6-N12 Merge) und eine Abweichung vom Loader (P6-N13). |
| Feature-Vollständigkeit | 20 % | 8.5 | Alle Einstellungen sind erreichbar. Neu: yasb-Import, Kanonisierung, tiefe Policy-Sperren mit „partly locked“, „same everywhere“ mit Hinweis, eindeutige Monitornamen und Rückfrage bei veraltetem Editortext. Weiterhin fehlen eine Dateiauswahl im Import (nur getippte Pfade) und eine Suche über alle Einstellungen. Der TOML-Editor ist für CRLF-Dateien unhandlich (P6-N14). |
| Testqualität & Abdeckung | 15 % | 8.0 | 136 Tests statt 92. Neu sind ein fester Differenztest gegen den Loader mit Maschinen- und Policy-Dateien, der Zufallstest der Patch-Engine, `plan_save`-Tests, Link-, Hardlink- und Generationentests sowie Tests für Bearbeitungen während des Speicherns. Es fehlen Tests für Undo über `replace_text`, für die Ablaufsteuerung von `App` (Dialoge, `saving`-Flag, Apply während des Speicherns), für Merge-Randfälle und für das Rückschreiben. Acht neue Fehler fielen erst durch die eigenen Tests auf. |
| Performance / geringe Last | 10 % | 8.5 | 0 CPU-Ticks in 30 s Leerlauf, Fenster nach 76 ms, eine zweite Instanz endet nach 4 ms. RSS 122–124 MB unter Mesa llvmpipe, auch nach allen Seiten; 16 Threads. Speichern wartet nicht mehr auf Start/Stopp. Binary 14,1 MB (Linux/x11, +7 % durch den yasb-Import). Kleiner Abzug: Der Import-Dialog macht Dateisystemzugriffe im UI-Thread (`discover_*`, `is_file` je Frame bei eingetragenem yasb-Pfad). |
| Codequalität | 10 % | 8.5 | Klare Module, gute Moduldoku, keine `unwrap`/`expect` im Produktivcode, Clippy (Linux und Windows) und rustdoc mit `-D warnings` sind sauber. `has_locks_inside` wird jetzt genutzt. Abzug: Das Undo-Modell sichert nur `edited`, nicht `base_text`/`base`/`origin` (Ursache von P6-M7). Das Ergebnis von `value::apply` wird in `rebase` ignoriert. Während des Speicherns wird der Import blockiert, „Apply text“ und „Merge“ aber nicht. |
| Dokumentation | 10 % | 8.3 | `docs/settings.md` ist umfassend und deckt die neuen Abläufe ab: Text beim Speichern, Backups, Links, Zeilenenden, Speicherbedarf, Konsole. Einige Aussagen stimmen nicht: neue Zeilen bekämen die Mehrheits-Zeilenenden (nicht für den Texteditor, P6-N14); in einem Ordner ohne Schreibrecht werde an Ort und Stelle geschrieben (P6-N16); „You can go on editing while the file is written; those changes stay unsaved“ (nicht für übernommenen Text, P6-N11). Dass „Reload from disk“ ungespeicherte Änderungen verwirft, steht nirgends. |

**Rechnung:** 0.35·8.0 + 0.20·8.5 + 0.15·8.0 + 0.10·8.5 + 0.10·8.5 + 0.10·8.3 = 2.800 + 1.700 + 1.200 + 0.850 + 0.850 + 0.830 = **8.23 ≈ 8.2**

## Status der Befunde aus Versuch 1

| Befund | Status | Beleg |
|---|---|---|
| P6-H1 Ctrl+S / „Save and close“ verwerfen Text des TOML-Editors | **behoben** | `raw_text.rs:158-178` (`plan_save`), `ui/mod.rs:288-317`, Dialog `ui/mod.rs:713-736`, `close_if_requested` `ui/mod.rs:320-331`. Tests `raw_text::tests::unapplied_text_is_saved`, `invalid_text_blocks_saving_and_stays`, `review_regressions::ctrl_s_saves_unapplied_text_of_the_toml_editor`. GUI-Lauf (adv4–adv6): getippte Zeile per Ctrl+S gespeichert, zweites Ctrl+S meldet „Nothing to save“, kein neues Backup. |
| P6-M1 Hotkeys nicht kanonisiert | **behoben** | `document.rs:334-378` (`respellings`, `recompute_effective`), `document.rs:270-293` (`effective_path`/`user_path`), `backend/config.rs:277-324`. Tests `hotkey_spelled_differently_than_in_the_machine_defaults_is_the_same_binding`, `…_policy_does_not_block_saving`, `binding_spelled_differently_is_edited_in_place`, `effective_configuration_matches_the_daemons_loader`; eigener Test `ok_random_layers_like_the_loader` (300 Runden). |
| P6-M2 Policy-Sperren unter Bindungen | **behoben** (Restfall P6-N13) | `backend/config.rs:156-167, 218-256` (`locked_paths` über den Policy-Baum, `policy_values`), `document.rs:305-308, 421-429` (`lock_inside` in `check_editable`), `ui/hotkeys_page.rs:101-118`. Tests `partly_locked_binding_cannot_be_replaced`, `policy_lock_of_an_exe_entry_is_recognised`, `per_app_binding_of_the_policy_has_the_daemons_effective_value`, `unlocked_parts_of_a_partly_locked_binding_are_editable`; eigener Test `ok_partly_locked_mode_binding`. |
| P6-M3 CRLF-Umwandlung nach der Verifikation | **behoben** | `patch.rs:92-93` (erst `line_endings::restore`, dann `verify`), `patch.rs:206-227` (neue Strings mit Umbruch als `"a\nb"`), `line_endings.rs:326-387` (Umbrüche in Strings bleiben). Test `crlf_conversion_never_changes_values`; eigener Test `ok_random_mixed_line_endings_and_tricky_strings` (1500 Runden). |
| P6-M4 Merge auf Basis der Vorlage | **behoben** (Restfall P6-N12) | `document.rs:87-89` (`loaded`), `document.rs:762-791` (`mine` gegen `loaded`). Tests `merge_from_template_keeps_the_values_of_the_other_program`, `merge_of_replaced_text_is_three_way`; eigener Test `ok_merge_keeps_both_sides`. |
| P6-M5 TOML-Editor verliert den Fokus | **behoben** | `ui/advanced.rs:16-45` (Zeilen fester Höhe über dem Editor), `:55` (feste ID), `:65-68` (Meldung unter dem Editor). GUI-Lauf (adv4): `"alt+j" = "focus down"   # typed` kam trotz Wechsel gültig/ungültig vollständig an. |
| P6-M6 Symlink/Hardlink wird ersetzt | **behoben**; ACL unter Windows dokumentiert | `storage.rs:185-200` (`resolve_links`), `:305-318` (Link folgen, Hardlinks an Ort und Stelle, Rückschreiben). Tests `storage::tests::symbolic_links_are_followed`, `hard_links_are_written_in_place`, `save_keeps_a_symlinked_configuration`; eigene Tests `ok_symbolic_link_loop_is_refused`, `ok_backups_of_a_linked_file_rotate_next_to_the_link`, `ok_in_place_write_failure_restores_the_previous_content` (mit 16-KiB-Limit). Unter Windows erhält die neue Datei die Rechte des Ordners (`docs/settings.md:290-292`). |
| P6-N1 Gemischte Zeilenenden | **behoben** (Restfall Texteditor, P6-N14) | `line_endings.rs:413-453` (pro Zeile). Tests `mixed_line_endings_are_kept`, `line_endings::tests::*`, eigener Zufallstest. |
| P6-N2 Kommentar des letzten Array-Elements | **behoben** | `patch.rs:535-562`. Test `comment_of_last_array_element_stays_with_it`. |
| P6-N3 „New binding“ überschreibt | **behoben** | `document.rs:489-495` (`add_binding`), `ui/widgets.rs:167-173`, `ui/hotkeys_page.rs:66`. Test `new_binding_with_a_bound_combination_is_refused`. |
| P6-N4 Nur ein Backup; Speichern ohne Änderung | **behoben** | `storage.rs:246-266` (5 Generationen), `:302-304` und `raw_text.rs:174` (nichts zu schreiben). Tests `several_backup_generations`, `unchanged_content_is_not_written`, `backup_of_the_pre_import_file_survives_the_next_save`; GUI-Lauf (adv6). |
| P6-N5 Undokumentierte Ausnahme der Prüfung | **behoben** | `docs/settings.md:205-210`, Meldung `ui/mod.rs:354-362`, Test `pre_save_check_with_machine_files`. |
| P6-N6 Konsole bleibt angehängt | **behoben** (nur gelesen) | `platform/windows.rs:123-136` (`AttachConsole` → Ausgabe → `FreeConsole`), `lib.rs:82, 93, 98`; `docs/settings.md:20-22`. |
| P6-N7 Doppelte Monitornamen | **behoben** | `ui/monitors.rs:103-110, 146, 190-197`. Tests `monitors::tests::slugs`, `unique_names`. |
| P6-N8 Änderungen während des Speicherns | **teilweise** | Werte bleiben erhalten (`document.rs:741-755`, Test `edits_made_while_saving_are_kept`); Speichern wartet nicht mehr auf den Daemon (eigener Datei-Thread, `worker.rs:4-12, 223-232`). Mit „Apply text“ übernommener Text geht weiterhin verloren (P6-N11). |
| P6-N9 Veralteter Text im TOML-Editor | **behoben** | `raw_text.rs:73-75` (`is_stale`), Dialog `ui/mod.rs:761-776`, Hinweis `ui/advanced.rs:37-45`. Test `stale_text_is_not_applied_without_asking`. |
| P6-N10 Ungenauigkeiten der Doku | **behoben** | `--page other` (`docs/settings.md:17`), „reload it and say so“ (`:267-268`), „same everywhere“ mit Hinweis (`:136-137`, `ui/hotkeys_page.rs:131-141`), Speicherbedarf (`:34-35`). |

## Ausgeführte Prüfungen

- **Arbeitskopie:** Worktree auf Commit `188c129`, `CARGO_TARGET_DIR=/tmp/review-p6v2-target`, danach gelöscht.
- **Tests:** `cargo test -p tessera-settings` ergibt 136 bestanden, 0 fehlgeschlagen (112 Unit-Tests, 24 in `review_regressions.rs`).
- **Clippy Linux:** `cargo clippy -p tessera-settings --all-targets -- -D warnings` ist sauber.
- **Clippy Windows:** `cargo clippy -p tessera-settings --all-targets --target x86_64-pc-windows-gnu -- -D warnings` ist sauber.
- **Doku:** `RUSTDOCFLAGS="-D warnings" cargo doc -p tessera-settings --no-deps` ist sauber.
- **Release-Build:** `cargo build --release -p tessera-settings` dauert 6 min 2 s und liefert ein 14 136 544 Byte großes Binary (Linux/x11). Versuch 1: 13 181 128 Byte.
- **Code-Lektüre:** Alle Quelldateien der Crate (`lib`, `storage`, `document`, `raw_text`, `line_endings`, `patch`, `value`, `worker`, `backend/*`, `platform/*`, `ui/*`) und `tests/review_regressions.rs`. Dazu die Integration:
  - `crates/daemon/src/manager.rs:825-834` (`TrayCommand::OpenSettings` reicht `--config` durch);
  - `.github/workflows/ci.yml:52-72` (Smoke-Test `--version`, Artefakt) und `release.yml:56-80` (Zip, MSI);
  - `packaging/wix/Tessera.wxs:41, 55-56` (Datei und Startmenü-Verknüpfung);
  - vom Loader `crates/config/src/load.rs:213-480` und `trust.rs`.
- **Eigene Tests** in `review-tests/phase-6-attempt-2.rs`, für den Lauf als `crates/settings/tests/review_p6a2.rs` kopiert und danach entfernt. Ergebnis: 10 bestanden, 7 fehlgeschlagen (alle `bug_*`), 3 ignoriert. Die ignorierten liefen in eigener Umgebung:
  - Mit 16-KiB-Dateigrößenlimit und ignoriertem SIGXFSZ (Python-Starter): `ok_in_place_write_failure_restores_the_previous_content` und `ok_failed_temporary_file_leaves_the_file_alone` bestanden.
  - Als unprivilegierter Benutzer (`setpriv --reuid=65534 …`): `bug_read_only_folder_is_not_written_in_place` schlug erwartungsgemäß fehl.
- **GUI unter Xvfb** (`:97`, Release-Build, `xdotool`, Screenshots mit `import`):
  - Getippte Zeile im TOML-Editor, dann Ctrl+S (P6-H1, P6-M5); zweites Ctrl+S (P6-N4).
  - Kommentarzeile löschen, Wert ändern, „Apply text“, Undo, Save. Die Datei verlor die Kommentarzeile (P6-M7).
  - CRLF-Datei, Backspace am Zeilenanfang (P6-N14).
  - „File → Reload from disk“ mit ungespeicherter Änderung (P6-N17).
  - „New binding“ tippen, dann Ctrl+S (P6-N19).
  - Leerlauf-CPU über 30 s, RSS nach allen Seiten, Start bis Fenster, zweite Instanz.
- **Nicht durchgeführt:** Die GUI-Reproduktion von P6-N11 (Apply während des Speicherns). Sie hätte den Datei-Thread über eine FIFO als Maschinendatei in `/etc/tessera` anhalten müssen; das Schreiben nach `/etc` war in dieser Umgebung nicht erlaubt. Der Befund ist durch einen Test belegt, der genau die Aufrufe der UI nachbildet.
- **Aufräumen:** Das Produkt bleibt unverändert; `git status` zeigt nur `review-tests/` und diesen Bericht.

## Stärken

- **Speichern mit Text im Editor ist ein geprüfter Zustandsautomat** (`raw_text::plan_save`). Gültiger Text wird übernommen, ungültiger blockiert und bleibt stehen, veralteter löst eine Rückfrage aus, und ohne Änderung wird nichts geschrieben. Ein GUI-Lauf bestätigt den Ablauf.
- **Zeilenenden auf dem verifizierten Pfad:** Die Wiederherstellung erkennt Strings, Kommentare und mehrzeilige Literale und läuft vor `verify`. In 1500 Zufallsdateien mit gemischten Enden, `#` in Strings, `"""…""""` und `'''…'''''` scheiterte kein Rendern; jede unveränderte Zeile behielt ihr Ende (`ok_random_mixed_line_endings_and_tricky_strings`).
- **Gleiche Semantik wie der Daemon:**
  - Kanonisierung pro Schicht mit derselben Regel wie `load.rs:268-280`.
  - Sperrpfade werden über den Baum der Policy aufgelöst, sodass auch `apps."WindowsTerminal.exe"` gefunden wird; `policy_values` werden wie im Loader gemischt.
  - Belegt durch den Differenztest des Teams und meinen Zufalls-Differenztest: 300 Kombinationen aus Defaults, Benutzerdatei und Policy mit Schreibweisen, Bindungen pro Anwendung, Modi, Sperren und Append. Effektivwerte, Fehler und erkannte Sperren stimmen überein.
  - Alle TOML-Beispiele der Doku, die der Loader akzeptiert, zeigen im Editor keinen Fehler und denselben Effektivwert (`ok_documentation_examples_like_the_loader`).
- **Robustes Schreiben:**
  - Symlinks werden aufgelöst, auch relativ und als Kette, mit Schutz gegen Schleifen. Hardlinks werden an Ort und Stelle geschrieben.
  - Fünf Backup-Generationen liegen neben dem Link.
  - Schlägt das Schreiben an Ort und Stelle mittendrin fehl, wird der alte Inhalt zurückgeschrieben (mit Dateigrößenlimit belegt). Scheitert die temporäre Datei, bleibt die Datei unberührt und keine Temp-Datei zurück.
  - Konflikte werden auch bei gleicher Länge erkannt.
- **Eigener Datei-Thread:** Speichern wartet nicht mehr auf Start/Stopp. Die Reihenfolge von Save, Read und Layers ist durch eine gemeinsame Queue garantiert.
- **Ressourcen:** Kein CPU-Verbrauch im Leerlauf, schneller Start, die Einzelinstanz reagiert in Millisekunden.
- **Doku:** Die neuen Abläufe sind beschrieben: Backups, Links, Zeilenenden, Konsole, Speicherbedarf, das Merge-Verhalten und die Ausnahme der Prüfung vor dem Speichern.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**P6-M7 – Undo nach „Apply text“ oder Import stellt die Werte wieder her, nicht den Text: beim nächsten Speichern fehlen die Kommentare der Datei** — BESTÄTIGT (`bug_undo_after_import_loses_the_comments_of_the_file`, `bug_undo_after_apply_text_does_not_restore_the_text`, GUI-Lauf und1–und4)
- **Fundstellen:**
  - `crates/settings/src/document.rs:726-736`: `replace_text` ersetzt `base_text`, `base` und `origin`, sichert aber nur `edited` (`snapshot`, `:404-416`).
  - `document.rs:592-608`: `undo`/`redo` tauschen nur `edited`.
  - `document.rs:623-632`: `is_dirty` vergleicht mit dem ersetzten `base`.
- **Szenario (GUI):**
  1. Datei mit Kommentaren. Auf „Advanced (TOML)“ eine Kommentarzeile löschen und `resize_delta` von 80 auf 90 ändern, dann „Apply text“.
  2. Undo: Der Wert ist wieder 80, die Kommentarzeile kommt nicht zurück. Die Kopfzeile zeigt „unsaved changes“, obwohl alle Werte der Datei entsprechen.
  3. Save: Die Datei verliert `# bigger steps for my 4k screen`.
  - Beim Import ist es schlimmer: Nach „Load into editor“ und Undo wird die Datei mit den alten Werten, aber in der Formatierung der Migration gespeichert. **Alle** Kommentare der handgeschriebenen Datei sind weg, auch über „Save and close“.
- **Folge:** Gerade das Versprechen der Anwendung („keeps … comments, blank lines …“) bricht bei einem normalen Bedienschritt. Das Backup mildert den Schaden.
- **Fix:** Undo-Schritte als Snapshot aus `edited`, `base_text`, `base` und `origin` speichern, mindestens für `replace_text` und `rebase`. Test: `replace_text` → `undo` → `render() == ursprünglicher Text` und `!is_dirty()`.

### Niedrig

**P6-N11 – Mit „Apply text“ während eines laufenden Speicherns übernommener Text verschwindet, wenn das Speichern fertig ist** — BESTÄTIGT (`bug_text_applied_while_saving_is_dropped_when_the_save_completes`; als Test, der die UI-Aufrufe nachbildet)
- **Fundstellen:**
  - `document.rs:741-755`: `saved` setzt `base_text` auf den gespeicherten Text und behält nur Wert-Unterschiede.
  - `ui/mod.rs:684-686`: Die Seiten bleiben während des Speicherns bearbeitbar.
  - `ui/advanced.rs:19-23`: „Apply text“ ist nicht gesperrt. Zum Vergleich blockiert `ui/mod.rs:846` den Import.
- **Folge:** Ein während des Speicherns übernommener Kommentar ist danach weder gespeichert noch ungespeichert noch im Editor. Das Zeitfenster ist das Speichern selbst: Prüfung, zwei `fsync`, unter Windows mit Virenscanner etwa 0,1–0,5 s. `docs/settings.md:224` („those changes stay unsaved“) stimmt hier nicht. Dasselbe Muster gilt für „Merge“ aus dem Banner während des Speicherns.
- **Fix:** „Apply text“ und „Merge“ während `saving` sperren wie den Import, oder in `saved` einen inzwischen ersetzten `base_text` behalten.

**P6-N12 – Der Merge meldet „your value was kept“ für einen Wert, der verworfen wurde** — BESTÄTIGT (`bug_merge_reports_a_kept_value_that_was_dropped`)
- **Fundstellen:** `document.rs:778-779` ignoriert die Rückgabe von `value::apply` (`value.rs:194-209`: Änderungen, die nicht gesetzt werden können).
- **Szenario:** Hier wurde `apps."b.exe"` zur Bindung `alt+h` ergänzt, das andere Programm machte aus `alt+h` einen einfachen String. Der Pfad wird als Konflikt mit „your value was kept“ gelistet, der Wert fehlt aber im Ergebnis.
- **Fix:** Nicht anwendbare Änderungen als „their value was kept“ melden, oder die Elterntabelle von „mine“ übernehmen.

**P6-N13 – Eine leere Bindungstabelle der Policy wird nicht angezeigt (Abweichung vom Loader)** — BESTÄTIGT (`bug_empty_binding_table_of_the_policy_is_not_shown`)
- **Fundstellen:** `backend/config.rs:160-167` (`policy_values` nur aus gesperrten Blättern), `document.rs:361`.
- **Szenario:** Die Policy setzt `[hotkeys.bindings."alt+h"]` mit `apps = {}` (oder ganz ohne Schlüssel), etwa um eine Tastenkombination für alle Anwendungen freizugeben. Der Loader mischt die leere Tabelle über die Bindung des Benutzers (`load.rs:303-313`), meldet aber kein gesperrtes Blatt. Der Editor zeigt `alt+h = "close"` des Benutzers als wirksam und bearbeitbar.
- **Fix:** Die Policy wie der Loader vollständig mischen (Rohtabelle ohne `[policy]` und ohne Append-Arrays) statt nur die gesperrten Blätter.

**P6-N14 – TOML-Editor mit CRLF-Datei: Backspace am Zeilenanfang hinterlässt ein unsichtbares `\r`; getippte Zeilen bekommen LF** — BESTÄTIGT (GUI-Lauf crlf1–crlf3, `bug_lines_typed_in_the_text_editor_of_a_crlf_file_get_lf`)
- **Fundstellen:** `raw_text.rs:35-36` und `ui/advanced.rs:52-60`: Der Text mit `\r\n` geht unverändert in die `TextEdit`, die `\r` und `\n` als getrennte Zeichen behandelt und bei Enter `\n` einfügt.
- **Folge:**
  - Das Löschen einer Leerzeile mit Backspace ergibt „carriage return must be followed by newline“ an einer Stelle ohne sichtbares Zeichen; erst ein zweites Backspace behebt es.
  - Getippte Zeilen werden mit LF gespeichert, entgegen `docs/settings.md:262-264`.
  - Keine Datenverluste, denn ungültiger Text wird nicht gespeichert.
- **Fix:** Den Editortext mit LF zeigen und beim Übernehmen `line_endings::restore(base_text, text)` anwenden.

**P6-N15 – Ein `nan` in der Datei blockiert jedes Speichern** — BESTÄTIGT (`bug_a_nan_parameter_blocks_every_save`)
- **Fundstellen:** `patch.rs:88` und `:98-105` sowie `document.rs:624` vergleichen mit `==`, und NaN ≠ NaN.
- **Szenario:** `[wallpaper.params.aurora] speed = nan` lädt im Daemon (`ParamValue::Number`). Danach endet jedes Speichern, auch ohne Änderung, im Dialog „could not be updated in place“, und „Save reformatted“ scheitert an derselben Prüfung. Die Datei gilt immer als ungespeichert.
- **Fix:** NaN-taugliche Gleichheit, z. B. Bitvergleich für Floats.

**P6-N16 – „In einem Ordner ohne Schreibrecht wird an Ort und Stelle geschrieben“ stimmt nicht** — BESTÄTIGT (`bug_read_only_folder_is_not_written_in_place`, als UID 65534)
- **Fundstellen:** `storage.rs:14-17` und `docs/settings.md:284-289` versprechen es. `storage.rs:246-266` schreibt das Backup aber über eine temporäre Datei im selben Ordner, bevor `replace_atomically` (`:270-277`) überhaupt zum Ausweichen kommt.
- **Folge:** Das Speichern scheitert mit „cannot back up …: Permission denied“. Das ist sicher, aber anders als dokumentiert; der Pfad ist nur für Symlinks in einen schreibgeschützten Ordner erreichbar.
- **Fix:** Doku korrigieren, oder das Backup in einen beschreibbaren Ort schreiben.

**P6-N17 – „File → Reload from disk“ verwirft ungespeicherte Änderungen ohne Rückfrage, und Undo ist danach leer** — BESTÄTIGT (GUI-Lauf rel1–rel3)
- **Fundstellen:** `ui/mod.rs:433-437`, `:256-260`; `document.rs:794-796` (`reload` baut das Dokument neu, ohne Verlauf).
- **Folge:** Der Menüpunkt lädt auch die Maschinendateien neu. Wer neue Sperren des Administrators sehen will, verliert dabei alle ungespeicherten Änderungen unwiderruflich. Die Doku (`docs/settings.md:39-41`) erwähnt das nicht; anders als bei „Discard changes“ deutet der Name es nicht an.
- **Fix:** Bei `is_dirty() || raw.has_unapplied()` nachfragen, oder nur die Maschinendateien neu laden und den Verlauf behalten.

**P6-N18 – Beenden während eines laufenden Speicherns bricht den Datei-Thread ab** — VERMUTET (Code-Lektüre)
- **Fundstellen:** `worker.rs:158-166, 182-194`: Die Threads werden nie gejoint, `Worker` hat kein `Drop`. Dazu `ui/mod.rs:727-731` („Close without saving“ ist auch während `saving` möglich, weil das Dokument bis zum Ergebnis „dirty“ ist).
- **Folge:** Beim atomaren Pfad bleibt höchstens eine `.tessera.toml.new-<pid>` liegen. Beim Schreiben an Ort und Stelle (Hardlinks) kann eine halb geschriebene Datei entstehen; das Backup existiert.
- **Fix:** Vor dem Schließen auf ein laufendes Speichern warten.

**P6-N19 – Eine getippte Tastenkombination wird erst beim Verlassen des Feldes übernommen; Ctrl+S und Schließen übergehen sie** — BESTÄTIGT für Ctrl+S (GUI-Lauf hk3–hk4), VERMUTET für Alt+F4
- **Fundstellen:** `ui/hotkeys_page.rs:57-69` übernimmt erst bei `lost_focus`. `ui/mod.rs:388-391, 407-415` prüfen nur `doc.is_dirty()` und `raw.has_unapplied()`.
- **Folge:** Mit „alt+k“ im Feld „New binding“ meldet Ctrl+S „Nothing to save“. Schließen mit Alt+F4 oder dem Fensterknopf, während das Feld den Fokus hat, fragt nicht nach.
- **Fix:** Offene `buffers` vor dem Speichern übernehmen bzw. als ungespeichert werten.

## Was für eine höhere Note nötig wäre

1. **P6-M7 beheben:** Undo/Redo müssen auch `base_text`, `base` und `origin` wiederherstellen. Dazu Tests für Undo nach `replace_text` (Editor und Import) und nach `rebase`. Allein damit wäre die Schwelle frei von bekannten mittleren Fehlern.
2. **Ablaufsteuerung während des Speicherns:** „Apply text“ und „Merge“ sperren oder in `saved` berücksichtigen (P6-N11). Vor dem Beenden auf das Speichern warten (P6-N18). Offene Eingabefelder vor dem Speichern und Schließen übernehmen (P6-N19).
3. **Merge:** Nicht anwendbare Änderungen korrekt melden (P6-N12). Die Policy wie der Loader vollständig mischen, damit auch leere Tabellen stimmen (P6-N13); der Zufalls-Differenztest sollte leere Tabellen enthalten.
4. **TOML-Editor und CRLF:** Editortext mit LF, Zeilenenden beim Übernehmen wiederherstellen (P6-N14).
5. **Kleinigkeiten:** NaN-taugliche Gleichheit (P6-N15), Rückfrage bei „Reload from disk“ (P6-N17).
6. **Doku:** Schreibgeschützter Ordner (P6-N16), Zeilenenden getippter Zeilen, „go on editing while the file is written“ und das Verhalten von „Reload from disk“ korrigieren.
7. **Tests:** Die `bug_*`-Fälle übernehmen, das Rückschreiben mit Dateigrößenlimit oder einem Fehler-Hook fest testen, und die Ablaufsteuerung von `App` (Dialoge, `saving`) in eine testbare Funktion ziehen wie bei `plan_save`.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die bestätigten Fehler abgewogen, dann gewichtet gemittelt (8.23).
- **Fortschritt:** Die Nachbesserung ist gründlich und gut belegt.
  - Alle 17 Befunde aus Versuch 1 sind behoben bzw. teilweise behoben (P6-N8), jeweils mit Regressionstests.
  - Die Kernpfade sind jetzt nachweislich robust: Patchen mit Verifikation, Zeilenenden, Kanonisierung, tiefe Policy-Sperren, Links, Hardlinks, Rückschreiben und Backups. Meine Zufalls- und Differenztests (4800 Patch-Runden, 300 Schichtkombinationen, alle Doku-Beispiele) fanden dort keinen Fehler.
  - Performance, Codequalität und Doku liegen bei 8.3–8.5.
- **Warum nicht höher:**
  - P6-M7 ist ein bestätigter mittlerer Fehler. Ein gewöhnlicher Bedienschritt (Undo nach Import oder „Apply text“) führt beim nächsten Speichern zum stillen Verlust der Kommentare, also genau dessen, was die Anwendung zu bewahren verspricht. Die Schwelle verlangt null bekannte Fehler der Stufe Mittel.
  - Dazu kommen neun niedrige Befunde. Drei davon verlieren still Eingaben oder melden falsch (P6-N11, P6-N12, P6-N19), einer weicht vom Loader ab (P6-N13), zwei Doku-Aussagen stimmen nicht.
  - Die Tests decken die Ablaufsteuerung der UI und Undo über Textersetzungen nicht ab.
- **Warum nicht niedriger:**
  - Kein Befund zerstört Werte der Datei oder schreibt eine Datei, die der Daemon ablehnt.
  - Gegen den Kommentarverlust gibt es fünf Backup-Generationen.
  - Die niedrigen Befunde sind Randfälle mit engen, klar lokalisierten Ursachen.
  - Gegenüber Versuch 1 (7.4) hat sich die Datenintegrität deutlich verbessert.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.2 und liegt unter der Schwelle von 8.5, also **NICHT BESTANDEN**. Mit P6-M7 behoben und den Niedrig-Befunden zu Speichern und Merge adressiert wäre die Schwelle erreichbar.

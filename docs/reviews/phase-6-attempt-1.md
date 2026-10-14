# Review Phase 6 – Einstellungsanwendung (Versuch 1)
**Note: 7.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

`tessera-settings` ist sauber aufgebaut.
- **Aufbau:** Die Logik liegt in plattformunabhängigen Modulen (`document`, `patch`, `storage`, `schema`, `rules`, `hotkeys`). Die egui-Seiten rendern diese Module nur. Alle Aufrufe von `tessera_config` und `tessera_ipc` laufen über `backend/config.rs` und `backend/ipc.rs`.
- **Speichern:** Das Format bleibt erhalten, weil `toml_edit` nur die geänderten Werte patcht. Das Ergebnis wird gegengelesen und mit dem Loader des Daemons geprüft, dann atomar mit Backup geschrieben. Konflikte mit anderen Programmen werden erkannt.
  - Ein eigener Zufallstest mit 3000 Bearbeitungsfolgen auf einer reich formatierten Datei lief ohne einen Fehlschlag.
  - Im Leerlauf verbraucht die Anwendung nachweislich keine CPU.
- **Prüfungen:** Clippy ist für Linux und Windows sauber, rustdoc ebenfalls. Alle 92 Tests laufen grün.

Für 8.5 reicht das nicht. Ich habe einen hohen und sechs mittlere Fehler bestätigt, alle durch fehlschlagende Tests oder einen reproduzierbaren GUI-Lauf unter Xvfb:
1. **Datenverlust im Texteditor (P6-H1).** Ctrl+S oder „Save and close“ verwirft nicht übernommenen Text auf der Seite „Advanced (TOML)“ und meldet trotzdem „Saved“.
2. **Abweichung vom Loader des Daemons:**
   - Hotkeys werden nicht kanonisiert (P6-M1). Ein Hotkey, der anders geschrieben ist als in den Maschinen-Defaults oder der Policy, erzeugt einen falschen Fehler, der jedes Speichern blockiert.
   - Policy-Sperren unterhalb einer Hotkey-Bindung greifen nicht (P6-M2). Das betrifft anwendungsspezifische Bindungen und `.exe`-Schlüssel; zudem zeigt der Editor dort einen anderen effektiven Wert als der Daemon.
3. **Integritätslücken beim Schreiben:**
   - Die CRLF-Umwandlung läuft erst nach der Verifikation und verändert Werte mit Zeilenumbruch (P6-M3).
   - „Merge“ auf Basis der Vorlage überschreibt fremde Abschnitte (P6-M4).
   - Ein Symlink auf `tessera.toml` (Dotfiles) wird durch eine normale Datei ersetzt (P6-M6).
4. **Bedienbarkeit (P6-M5).** Der Texteditor verliert bei jedem Wechsel zwischen gültigem und ungültigem TOML den Tastaturfokus; die folgenden Tastendrücke gehen verloren.

Der Windows-Code (Konsole, Aktivierung der laufenden Instanz, MessageBox) wurde nur gelesen und mit Clippy für `x86_64-pc-windows-gnu` geprüft, nicht ausgeführt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 6.5 | Sehr gut: Patch-Engine mit Gegenprüfung, atomares Schreiben mit Backup, Fingerprint-Konflikterkennung, BOM und UTF-16, Prüfung mit dem Loader des Daemons, Einzelinstanz, kein Panic-Pfad. Abzug für einen hohen und sechs mittlere bestätigte Fehler. Zwei davon verändern Inhalte ohne Warnung (P6-M3, P6-M4), einer verwirft Benutzereingaben trotz Erfolgsmeldung (P6-H1), zwei verfehlen die Semantik von Loader und Policy (P6-M1, P6-M2). |
| Feature-Vollständigkeit | 20 % | 8.0 | Alle Schlüssel sind über „All settings“ aus dem Schema erreichbar. Dazu eigene Seiten für Regeln (aus offenen Fenstern, mit Live-Vorschau), Hotkeys (Aufnahme, Befehlspalette, pro Anwendung, Modi), Monitore, Bar, Wallpaper, RGB und Daemon. Policy- und Maschinenwerte werden angezeigt, der komorebi-Import hat Vorschau und Report, Start und Stopp des Daemons sind möglich, Undo und Redo auch. Abzug: Der Texteditor ist wegen P6-M5 kaum benutzbar. „same everywhere“ fehlt bei Bindungen ohne `default`. Der Import hat keine Dateiauswahl, nur getippte Pfade, und es gibt keine Suche über alle Einstellungen. |
| Testqualität & Abdeckung | 15 % | 7.0 | 92 Tests mit guten Patch-Fällen (Kommentare, Umbenennen, `[[rules]]` umsortieren, Inline-Tabellen, gepunktete Schlüssel, CRLF) und einem Test, der das Doku-Beispiel prüft. Es fehlen Property- oder Zufallstests, Tests gegen den echten Loader mit Maschinen-/Policy-Dateien (Kanonisierung, tiefe Sperren), Tests für das Zusammenspiel von Speichern und Texteditor sowie Merge- und Symlink-Fälle. Keiner der gefundenen Fehler wäre aufgefallen. |
| Performance / geringe Last | 10 % | 8.5 | 0 CPU-Ticks in 30 s Leerlauf; das Fenster ist nach etwa 150 ms sichtbar, eine zweite Instanz endet nach 5 ms. Bei 150 KB / 2000 Regeln kostet eine Prüfung nach einer Bearbeitung 12 ms, das Rendern 28 ms, `is_dirty` pro Frame 2,3 ms. Abzug: RSS 124–129 MB unter Mesa llvmpipe; unter Windows mit Hardware-Treiber nicht gemessen. Binary 13,2 MB (Linux, x11). Ein einzelner Worker-Thread lässt ein Speichern hinter Start/Stopp (bis 6 s) warten. |
| Codequalität | 10 % | 8.5 | Klare Module und Adaptergrenzen, gute Moduldoku, keine `unwrap`/`expect` im Produktivcode, `SAFETY`-Kommentare. Clippy (Linux und Windows) und rustdoc mit `-D warnings` sind sauber. Abzug: `has_locks_inside` ist dokumentiert („compound editors must not replace it“), wird aber nirgends benutzt. Die CRLF-Umwandlung liegt außerhalb des verifizierten Pfads. Der Zustand des Texteditors ist nicht mit Speichern und Schließen gekoppelt. |
| Dokumentation | 10 % | 8.0 | `docs/settings.md` ist umfassend und gut gegliedert: Seiten, Symbole, Speichern Schritt für Schritt mit Beispiel, Import, Fehlerbehebung; README, `installation.md` und `daemon.md` verlinken darauf. Einige Aussagen stimmen nicht: Schritt 2 („read back … nothing is written“) gilt nicht für die CRLF-Umwandlung. Schritt 3 („If Tessera would refuse it, nothing is written“) hat eine nicht dokumentierte Ausnahme. Gemischte Zeilenenden bleiben nicht erhalten. Das Neuladen ist nicht „silently“. Das Backup-Versprechen beim Import hält nur bis zum nächsten Speichern. `--page other` fehlt. |

**Rechnung:** 0.35·6.5 + 0.20·8.0 + 0.15·7.0 + 0.10·8.5 + 0.10·8.5 + 0.10·8.0 = 2.275 + 1.600 + 1.050 + 0.850 + 0.850 + 0.800 = **7.425 ≈ 7.4**

## Ausgeführte Prüfungen

- **Arbeitskopie:** Worktree auf Commit `e3f3dc5`, `CARGO_TARGET_DIR=/tmp/review-p6v1-target`, danach gelöscht.
- **Tests:** `cargo test -p tessera-settings` ergibt 92 bestanden, 0 fehlgeschlagen.
- **Clippy Linux:** `cargo clippy -p tessera-settings --all-targets -- -D warnings` ist sauber.
- **Clippy Windows:** `cargo clippy -p tessera-settings --all-targets --target x86_64-pc-windows-gnu -- -D warnings` ist sauber.
- **Doku:** `RUSTDOCFLAGS="-D warnings" cargo doc -p tessera-settings --no-deps` ist sauber.
- **Release-Build:** `cargo build --release -p tessera-settings` (LTO fat, strip) liefert ein 13 181 128 Byte großes Binary für Linux/x11. Ein Windows-Binary ließ sich mangels Linker nicht bauen.
- **Code-Lektüre:** Alle 31 Quelldateien der Crate vollständig gelesen. Dazu die Integration:
  - `crates/daemon/src/manager.rs:825-834` (`TrayCommand::OpenSettings`, Test in `manager/tests.rs:864`), `win/ui.rs:702` (Doppelklick), `win/platform.rs:578`.
  - `.github/workflows/ci.yml:56` (`--version`-Smoke-Test) und `release.yml:63` (Zip).
  - `packaging/wix/Tessera.wxs:41,55` (Datei und Startmenü-Verknüpfung).
  - Vom Loader: `crates/config/src/load.rs` (`parse_layer`, `canonicalize_hotkeys`, `merge_layer`, `dotted`) sowie `hotkey.rs` (`Binding`, `AppBindings`).
- **Eigene Tests** in `review-tests/phase-6-attempt-1.rs`, für den Lauf als Integrationstest kopiert und danach entfernt. Ergebnis: 6 bestanden, 11 fehlgeschlagen (alle `bug_*`).
- **GUI unter Xvfb** (Release-Build, `xdotool`, Screenshots mit `import`), Schritte in der Kopfdoku der Testdatei:
  - Ctrl+S mit nicht übernommenem Text (P6-H1).
  - Fokusverlust des Texteditors (P6-M5).
  - „New binding“ überschreibt eine bestehende Bindung (P6-N3).
  - Leerlauf-CPU, Startzeit, Speicher und zweite Instanz.
- **Aufräumen:** Das Produkt bleibt unverändert; `git status` zeigt nur `review-tests/` und den Bericht.

## Stärken

- **Formaterhaltendes Patchen** (`patch.rs`):
  - Die Unterschiede zwischen geladenen und bearbeiteten Werten werden auf das originale `toml_edit`-Dokument angewendet.
  - Elemente von Arrays werden zugeordnet: identische zuerst, sonst nach Ähnlichkeit. Dadurch wandern Kommentare mit verschobenen `[[rules]]`, und Untertabellen bleiben beim Element.
  - Umbenannte Hotkeys bleiben an ihrer Stelle.
  - Nach dem Patchen wird das Ergebnis neu geparst und verglichen (`verify`); bei Abweichung wird nichts geschrieben.
  - Belegt durch `ok_random_edits_never_fail_or_corrupt` (3000 zufällige Bearbeitungsfolgen, auch an verschachtelten `[[monitors.workspaces]]`) und `ok_dotted_inline_and_interleaved_forms`.
- **Sicheres Schreiben** (`storage.rs`):
  - Ein Fingerprint aus Länge und FNV-Hash erkennt fremde Änderungen.
  - Geschrieben wird in eine temporäre Datei mit `sync_all`, das Backup per Kopie und nicht per Rename, danach folgt der Rename mit Retry gegen Virenscanner. Zum Schluss wird gegengelesen.
  - Belegt durch `ok_conflict_detection_and_atomic_save` und `ok_bom_utf16_roundtrip`: UTF-16 wird als UTF-8 mit BOM zurückgeschrieben, das Backup enthält die Originalbytes.
- **Autoritative Prüfung:** Vor dem Schreiben wird mit `load_from_str` exakt wie im Daemon geprüft. Werte, die der Loader ablehnt, werden nicht geschrieben (Worker-Test).
- **Ressourcen:**
  - Gezeichnet wird nur bei Eingaben oder wenn der Worker ein Ergebnis meldet. Gemessen: 0 Ticks in 30 s.
  - IPC hat Timeouts (Ping 2 s, Verbindungsaufbau 500 ms).
  - Die Konfiguration wird per Watcher statt per Polling beobachtet.
  - Die Einzelinstanz ist ein Datei-Lock; unter Windows holt der zweite Start das laufende Fenster nach vorn.
- **Policy-Modell:** Gesperrte Blattschlüssel sind schreibgeschützt; per `[policy] append` angehängte Einträge werden nur angezeigt und nie in die Benutzerdatei geschrieben (eigener Test des Teams). Maschinen-Defaults sind als „admin default“ markiert. Ohne Benutzerdatei, aber mit Maschinen-Defaults entsteht eine minimale Datei.
- **Abdeckung aller Schlüssel:** Der generische Editor wird aus dem JSON-Schema erzeugt; auch künftige Schlüssel sind editierbar („All settings“, „Other settings“).
- **Regeln aus offenen Fenstern:** Live-Vorschau mit dem echten `RuleSet` von `tessera_core`, Matcher-Editor, Duplizieren und Sortieren.
- **Hotkeys:** Aufnahme, Kanonisierung beim Umbenennen, Prüfung mit dem Befehlsparser des Daemons, durchsuchbare Befehlsliste, Bindungen pro Anwendung (Round-Trip mit dem Loader geprüft in `ok_per_app_binding_written_and_loaded`) und Modi.
- **Integration:** Tray-Menü und Doppelklick, `--config` wird durchgereicht, CI-Smoke-Test, MSI mit Startmenü-Eintrag, Fehlerdialog bei fehlendem OpenGL, Panic-Hook mit Log.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch

**P6-H1 – Ctrl+S und „Save and close“ verwerfen nicht übernommenen Text des TOML-Editors und melden „Saved“** — BESTÄTIGT (GUI-Lauf `gui_ctrl_s_discards_unapplied_text`)
- **Fundstellen:**
  - `crates/settings/src/ui/mod.rs:271-293`: `save()` ignoriert `raw.has_unapplied()` und prüft auch nicht, ob die Datei geändert ist.
  - `ui/mod.rs:305`: `self.raw.reset()` nach dem Speichern.
  - `ui/mod.rs:345-347`: Ctrl+S wird global abgefangen.
  - `ui/mod.rs:655-663`: Der Dialog „Save and close“ ruft dasselbe `save()` auf.
  - `ui/advanced.rs:23-33`.
- **Szenario:**
  1. Der Nutzer tippt auf „Advanced (TOML)“ eine neue Zeile `"alt+j" = "focus down"`.
  2. Er drückt Ctrl+S, wie in jedem Texteditor, ohne vorher „Apply text“ zu klicken.
  3. Die App schreibt die **unveränderte** Datei neu, legt dabei ein `tessera.toml.bak` an und meldet „Saved. The changes apply when Tessera starts.“
  4. Der getippte Text ist aus dem Editor verschwunden und steht nicht in der Datei.
  5. Dasselbe passiert beim Schließen: Der Dialog fragt „Save your changes … before closing?“, „Save and close“ speichert ohne den Text und schließt.
- **Fix:**
  - Beim Speichern mit nicht übernommenem Text diesen zuerst übernehmen (wenn er gültig ist) oder das Speichern mit einem Hinweis ablehnen. Niemals `raw.reset()` auf ungespeicherten Text anwenden.
  - Den Dialog beim Schließen ebenso behandeln.
  - Ctrl+S ohne Änderungen nicht schreiben.
  - Die Logik testbar machen, zum Beispiel als `fn save_plan(doc, raw) -> …`.

### Mittel

**P6-M1 – Hotkey-Schlüssel werden nicht wie im Loader kanonisiert; ein falscher Fehler blockiert jedes Speichern** — BESTÄTIGT (`bug_hotkey_spelling_differs_from_machine_defaults_blocks_saving`, `bug_hotkey_spelling_differs_from_policy_blocks_saving`)
- **Fundstellen:**
  - `crates/settings/src/document.rs:260-283`: `recompute_effective` mischt mit `merge_tables` ohne Kanonisierung.
  - Im Loader dagegen `crates/config/src/load.rs:244` und `252-280` (`canonicalize_hotkeys` pro Schicht).
  - Dokumentiert in `docs/configuration.md:59`.
- **Szenario:**
  - Die Maschinen-Defaults oder die Policy binden `"alt+h"`, die Benutzerdatei schreibt `"Alt + H"`. Genau dieses Beispiel nennt die Doku.
  - Der Daemon lädt die Datei; bei der Policy gewinnt sie mit einer Warnung.
  - Der Editor zeigt dagegen zwei Bindungen und den Fehler `hotkeys.bindings."alt+h": same key combination as "Alt + H"`. Dieser Fehler steht an der gesperrten Policy-Zeile, und Speichern ist für **alle** Änderungen gesperrt.
- **Fix:** Die Benutzerschicht vor dem Mischen mit derselben Funktion kanonisieren. Dazu `canonicalize_hotkeys` über den Adapter exportieren und für die Anzeige auf den Originalschlüssel abbilden. Test mit Maschinen- und Policy-Datei.

**P6-M2 – Policy-Sperren unterhalb einer Hotkey-Bindung werden nicht durchgesetzt; der Editor zeigt einen anderen effektiven Wert als der Daemon** — BESTÄTIGT (`bug_policy_per_app_binding_can_be_replaced_in_the_editor`, `bug_policy_lock_of_an_exe_entry_is_not_recognised`, `bug_policy_per_app_binding_effective_value_differs_from_the_daemon`)
- **Fundstellen:**
  - `crates/settings/src/backend/config.rs:146`: `KeyPath::parse` auf die ungequoteten Pfade des Loaders (`load.rs:291-293` `dotted` = `join(".")`).
  - `document.rs:240-242`: `has_locks_inside` wird nirgends aufgerufen.
  - `document.rs:321-329`: `check_editable` prüft nur Sperren von Elternpfaden.
  - `document.rs:263-272`: `value::set` scheitert still (`let _`).
  - `ui/hotkeys_page.rs:113-126`.
- **Szenario:** Die Policy setzt eine Bindung pro Anwendung, wie im Doku-Beispiel `[hotkeys.bindings."alt+h"] default = …, apps = { "WindowsTerminal.exe" = "pass" }`.
  1. Die gesperrten Schlüssel heißen `hotkeys.bindings.alt+h.default` und `…apps.WindowsTerminal.exe`. Der zweite wird zu den Segmenten `WindowsTerminal`, `exe` und passt auf keinen Pfad. Der Eintrag für die Anwendung ist im Editor frei änderbar.
  2. Die Zeile der Bindung gilt nicht als gesperrt. „same everywhere“ oder ein Löschen ersetzt die ganze Bindung in der Benutzerdatei, und `set` akzeptiert das (`Ok(())`).
  3. Hat die Benutzerdatei selbst `"alt+h" = "focus right"`, zeigt der Editor `focus right` als wirksam. Der Daemon verwendet die Tabelle der Policy.
- **Folge:** Der Editor schreibt gesperrte Werte in die Benutzerdatei, und die Policy gewinnt trotzdem. Der Nutzer sieht eine falsche Konfiguration.
- **Fix:** Der Loader sollte Pfade mit Sonderzeichen quoten (gleiches Format wie die Diagnosen) oder Segmentlisten liefern. Im Editor zusätzlich `has_locks_inside` in `set`/`reset` prüfen. Der Effektiv-Wert sollte aus dem Ergebnis des Loaders kommen, statt ihn nachzubauen.

**P6-M3 – Die CRLF-Umwandlung läuft nach der Verifikation und verändert Werte** — BESTÄTIGT (`bug_crlf_conversion_changes_values_after_verification`)
- **Fundstellen:**
  - `crates/settings/src/document.rs:560-567`: `to_crlf` nach `patch::render`, das in `patch.rs:79-86` bereits verifiziert hat.
  - `document.rs:678-680`.
- **Szenario:**
  - Die Datei hat CRLF, unter Windows der Normalfall (Notepad).
  - Ein über die GUI gesetzter Wert enthält einen Zeilenumbruch. Wege dahin: der Inline-TOML-Editor (`"a\nb"`), das Duplizieren einer Regel (📋, sie wird neu kodiert) oder ein Fenstertitel.
  - `toml_edit` schreibt dann einen mehrzeiligen String, `to_crlf` macht aus dessen `\n` ein `\r\n`. Die Datei enthält `"two\r\nlines"` statt `"two\nlines"`. Das fällt nicht auf, weil die Prüfung vor der Umwandlung lief.
  - Die Doku verspricht in Schritt 2, dass genau das nicht passiert.
- **Fix:** Zeilenenden auf Ebene von `toml_edit` setzen oder nach der Umwandlung erneut `verify` aufrufen. Alternativ neue Strings mit Umbruch als Basic-String mit `\n`-Escape schreiben.

**P6-M4 – „Merge“ auf Basis der Vorlage überschreibt die Werte des anderen Programms abschnittsweise** — BESTÄTIGT (`bug_merge_from_template_overwrites_values_the_user_never_touched`)
- **Fundstelle:** `crates/settings/src/document.rs:606-638`. `mine = diff(disk_values, edited)` mit leerem `disk_values` ergibt alle Abschnitte der Vorlage als ganze Tabellen.
- **Szenario:**
  1. Ohne `tessera.toml` öffnet der Editor die kommentierte Vorlage.
  2. Der Nutzer ändert einen Wert.
  3. Währenddessen erzeugt ein anderes Programm die Datei, etwa `tesserac migrate` im Terminal oder ein Dotfiles-Sync.
  4. Banner oder Konfliktdialog: „Merge“. Ergebnis: `[layout]`, `[hotkeys]` usw. des neuen Files werden komplett durch die Vorlage ersetzt, `layout.default` steht wieder auf `bsp` statt `rows`. Gemeldet wird nur „your value was kept: layout, hotkeys“.
- **Fix:** Bei `Origin::Template` nur die tatsächlich bearbeiteten Blätter als „mine“ werten, also den Diff gegen die Werte der Vorlage bilden, nicht gegen eine leere Tabelle.

**P6-M5 – Der TOML-Editor verliert bei jedem Wechsel zwischen gültig und ungültig den Tastaturfokus** — BESTÄTIGT (GUI-Lauf `gui_raw_editor_loses_focus`)
- **Fundstelle:** `crates/settings/src/ui/advanced.rs:87-107`. Der Fehlerblock wird vor der `ScrollArea` eingefügt, die `TextEdit` hat keine feste ID und erhält dadurch eine neue automatische ID.
- **Szenario:**
  - Das Tippen von `"alt+j" = "focus down"` macht den Text beim ersten `"` ungültig. Nur dieses Zeichen kommt an, der Rest geht verloren.
  - Nach erneutem Klicken kommen die Zeichen an, bis der Text wieder gültig ist; danach geht weiterer Text (`   # comment`) wieder verloren.
  - Beim Tippen wechselt der Zustand ständig, daher ist der Editor praktisch unbenutzbar.
- **Fix:** `TextEdit::id_source`/`id_salt` setzen und die Fehlermeldung unter dem Editor oder mit fester Höhe anzeigen.

**P6-M6 – Speichern ersetzt einen Symlink (oder Hardlink) auf `tessera.toml` durch eine normale Datei** — BESTÄTIGT unter Linux (`bug_save_replaces_a_symlinked_configuration`); für Windows VERMUTET, weil `MoveFileExW` mit `REPLACE_EXISTING` den Link selbst ersetzt
- **Fundstelle:** `crates/settings/src/storage.rs:173-212` (Rename auf den Pfad, nicht auf das Ziel des Links).
- **Szenario:**
  - Nutzer von Tiling-Window-Managern verwalten ihre Konfiguration oft in einem Dotfiles-Repository und verlinken sie (`New-Item -ItemType SymbolicLink`).
  - Nach dem ersten Speichern ist `tessera.toml` eine eigenständige Datei. Das Repository bleibt unverändert, und alle weiteren Änderungen laufen ohne Hinweis am Repository vorbei.
  - Ebenso gehen Dateirechte bzw. die explizite ACL der Originaldatei verloren.
- **Fix:** Den Pfad vor dem Schreiben auflösen (`canonicalize`/`GetFinalPathNameByHandle`) und temporäre Datei sowie Rename im Zielverzeichnis anlegen. Bei Hardlinks in place schreiben, mit Backup, oder warnen. Attribute und ACL übernehmen, etwa mit `ReplaceFileW`.

### Niedrig

**P6-N1 – Gemischte Zeilenenden: eine einzige CRLF-Zeile macht die ganze Datei zu CRLF** — BESTÄTIGT (`bug_mixed_line_endings_are_rewritten_completely`)
- **Fundstelle:** `document.rs:566`.
- **Folge:** Eine Änderung erzeugt einen Diff über die ganze Datei. Die Doku (`docs/settings.md:204`) sagt „are kept“.
- **Fix:** Pro Zeile das ursprüngliche Ende beibehalten, oder nur bei überwiegendem CRLF umwandeln.

**P6-N2 – Der Kommentar hinter dem letzten Element eines mehrzeiligen Arrays wandert zum neuen Element** — BESTÄTIGT (`bug_comment_of_last_array_element_moves_to_new_element`)
- **Fundstelle:** `patch.rs:442-485`; `arr.trailing` bleibt hinter dem neuen Element.
- **Folge:** `"memory", # RAM usage` wird zu `"clock", # RAM usage`.

**P6-N3 – „New binding“ mit einer bestehenden Kombination überschreibt deren Befehl** — BESTÄTIGT (GUI-Lauf `gui_new_binding_overwrites_existing`)
- **Fundstelle:** `ui/hotkeys_page.rs:66`. Die Aufnahme prüft auf Existenz (`:284`), das Tippen nicht.
- **Folge:** `Alt+H` macht aus `alt+h = "focus left"` einen leeren Befehl. Ein Fehler wird angezeigt, der alte Befehl ist nur per Undo zurückzuholen.

**P6-N4 – Nur eine Backup-Generation; Speichern ohne Änderung ersetzt das Backup** — BESTÄTIGT (`bug_backup_of_the_pre_import_file_is_lost_on_the_next_save`; im GUI-Lauf erzeugte Ctrl+S ohne Änderung ein neues `.bak`)
- **Fundstellen:** `storage.rs:192-202`, `ui/mod.rs:271`.
- **Szenario:** Die Meldung nach dem Import verspricht: „the previous file is kept as tessera.toml.bak“. Nach dem zweiten Speichern ist die handgeschriebene Datei weg.
- **Fix:** Datierte Backups (z. B. die letzten 5) oder ein eigenes `tessera.toml.pre-import.bak`. Ohne Änderung nicht schreiben.

**P6-N5 – Die Prüfung vor dem Speichern hat eine nicht dokumentierte Ausnahme** — VERMUTET (Code-Lektüre)
- **Fundstelle:** `backend/config.rs:220-240`.
- **Szenario:** Scheitert die Datei nur zusammen mit den Maschinendateien, wird sie trotzdem geschrieben; es gibt nur eine Log-Warnung. `docs/settings.md:156-157` sagt „nothing is written“.
- **Fix:** Die Ausnahme dokumentieren und dem Nutzer anzeigen.

**P6-N6 – Die Konsole des Elternprozesses wird immer angehängt** — VERMUTET (Win32-Semantik, gleiches Muster wie H1 in Phase 3)
- **Fundstelle:** `lib.rs:71`, `platform/windows.rs:236-239`.
- **Szenario:** Wird die App aus einem Terminal oder einem Daemon mit `--foreground` gestartet, beenden Ctrl+C oder das Schließen des Terminals sie ohne Nachfrage, und ungespeicherte Änderungen gehen verloren.
- **Fix:** Nur für `--help`, `--version` und Parse-Fehler anhängen, danach `FreeConsole()`.

**P6-N7 – „Add the connected monitors“ vergibt bei gleichen Modellen doppelte Namen** — VERMUTET (Code-Lektüre)
- **Fundstelle:** `ui/monitors.rs:138` (`slug(label)`).
- **Szenario:** Zwei „DELL U2720Q“ ergeben zweimal `dell-u2720q`. Die Validierung meldet „duplicate monitor name“, der Nutzer muss nacharbeiten.

**P6-N8 – Änderungen während eines laufenden Speichervorgangs gehen verloren** — VERMUTET
- **Fundstellen:** `ui/mod.rs:300-305`, `416-422`, `806`, `762`.
- **Szenario:** Nur der zentrale Bereich ist deaktiviert. Undo/Redo, Shortcuts, Befehlspalette, Hotkey-Aufnahme und „Load into editor“ des Imports bleiben aktiv, und `saved()` überschreibt ihre Wirkung.
- Der einzige Worker-Thread kann das Speichern hinter einem Start/Stopp (bis 6 s) oder einer Migration verzögern; so lange bleibt die Seite gesperrt.

**P6-N9 – Veralteter Text im TOML-Editor** — VERMUTET
- **Fundstelle:** `ui/advanced.rs:49-55`.
- **Szenario:** Nicht übernommener Text bleibt beim Seitenwechsel stehen. „Apply text“ übernimmt später diesen alten Stand und setzt dazwischen gemachte Änderungen auf anderen Seiten zurück (Undo möglich).

**P6-N10 – Kleinere Ungenauigkeiten der Doku**
- `--page other` fehlt (`docs/settings.md:17`).
- Externe Änderungen werden nicht „silently“ neu geladen, sondern mit einem Hinweis.
- „same everywhere“ fehlt, wenn eine Bindung pro Anwendung kein `default` hat.
- Zum Speicherbedarf gibt es keine Angabe.

## Was für eine höhere Note nötig wäre

1. **P6-H1 beheben:** Text beim Speichern und Schließen übernehmen oder ablehnen, nie verwerfen; ohne Änderung nicht schreiben. Dazu einen testbaren Zustandsautomaten mit Tests.
2. **Gleiche Semantik wie der Loader:**
   - Hotkeys kanonisieren (P6-M1).
   - Gequotete oder segmentierte Sperrpfade verwenden und `has_locks_inside` in `set`/`reset` prüfen (P6-M2).
   - Den Effektiv-Wert am Loader messen: ein Test, der für zufällige Kombinationen aus Benutzer-, Default- und Policy-Datei `Document::effective()` mit `Table::try_from(load_from_str(...).config)` vergleicht.
3. **Integrität beim Schreiben:**
   - Nach der CRLF-Umwandlung erneut verifizieren (P6-M3).
   - Merge gegen die Vorlage korrigieren (P6-M4).
   - Links auflösen sowie Attribute und ACL übernehmen (P6-M6).
   - Mehr als eine Backup-Generation (P6-N4).
4. **TOML-Editor:** feste Widget-ID (P6-M5) und Warnung bei veraltetem Text (P6-N9).
5. **Tests:** die `bug_*`-Fälle übernehmen. Dazu der Zufallstest für Patches als festen Bestandteil sowie Tests mit echten Maschinen- und Policy-Dateien gegen den Loader.
6. **Doku:** Schritte 2 und 3 des Speicherns, Zeilenenden, Backup und `--page other` korrigieren; Speicherbedarf und OpenGL-Software-Fallback beziffern.

## Begründung der Note

- **Code:** Die Anwendung ist technisch durchdacht. Der Kern, das formaterhaltende Speichern mit Gegenprüfung, Konflikterkennung und atomarem Schreiben, ist robust; 3000 Zufallsbearbeitungen liefen ohne einen Fehlschlag.
- **Ressourcen:** Leerlauf ohne CPU-Last und schneller Start sind gemessen.
- **Umfang:** Alle Einstellungen sind erreichbar, auch über das Schema.
- **Warum nicht höher:**
  - P6-H1 verwirft Benutzereingaben, obwohl die App „Saved“ meldet. Das darf eine Anwendung, die ausdrücklich Datenverlust vermeiden soll, nicht.
  - Sechs mittlere Fehler sind bestätigt. Zwei verändern Inhalte ohne Warnung (P6-M3, P6-M4). Zwei lassen den Editor vom Daemon abweichen und treffen gerade die Policy- und Default-Szenarien, die für Unternehmen gedacht sind (P6-M1, P6-M2). Einer macht den Texteditor kaum benutzbar (P6-M5), einer bricht Dotfiles-Setups (P6-M6).
  - Die Schwelle verlangt null bekannte Fehler der Schwere Kritisch, Hoch oder Mittel.
- **Warum nicht niedriger:**
  - Keiner der Fehler zerstört die Datei unbemerkt in großem Umfang. Die Verifikation fängt Fehler der Patch-Engine ab, ein Backup existiert, und Konflikte mit anderen Programmen werden nie still überschrieben.
  - Die meisten Fehler haben enge, gut lokalisierte Ursachen mit klarem Fix.
  - Codequalität, Performance und Doku liegen nahe oder über 8.5.
- **Ergebnis:** Der gewichtete Mittelwert ist 7.4 und liegt unter der Schwelle von 8.5, also **NICHT BESTANDEN**.

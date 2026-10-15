# Review Phase 6 – Einstellungsanwendung (Versuch 3)
**Note: 8.6 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Alle Befunde aus Versuch 2 sind behoben: der mittlere Befund P6-M7 und die neun niedrigen P6-N11 bis P6-N19. Die Behebungen sind sauber umgesetzt und belegt.
- **Undo-Modell:** Ein Undo-Schritt enthält jetzt die bearbeiteten Werte und den Arbeitstext (`Step { edited, working: Arc<Working> }`). Undo nach „Apply text“, Import, Merge und Neuladen bringt den Text mit seinen Kommentaren zurück. Ein laufendes Speichern merkt sich seinen Arbeitstext (`begin_save`); wurde dieser inzwischen ersetzt, bleibt der neue Text erhalten (Vergleich über `Arc::ptr_eq`).
- **TOML-Editor:** Er zeigt reine LF-Zeilenumbrüche (`line_endings::to_lf`). Übernommener Text erhält die Zeilenenden der Datei zurück.
- **Merge und Policy:** Der Merge übernimmt die ganze eigene Tabelle, wenn die andere Version sie in einen Einzelwert verwandelt hat. Leere Tabellen der Policy werden wie im Loader gemischt.
- **Weitere Korrekturen:**
  - `value::same` macht `nan` mit sich selbst gleich.
  - „Reload from disk“ fragt nach und lässt sich rückgängig machen.
  - Beim Beenden wartet die Anwendung auf den Datei-Thread (`Worker::finish`, `Drop`, `on_exit`).
  - Getippte Tastenkombinationen werden vor dem Speichern und Schließen übernommen.
  - Die Doku zum schreibgeschützten Ordner ist korrigiert.
- **Bestätigung im GUI** (Xvfb, Debug-Build): P6-M7, P6-N14, P6-N17 und P6-N19 sind behoben.
- **Eigene Tests:** 8 von 9 bestanden. Darunter ist ein modellbasierter Zufallstest über 120 Sitzungen mit je 60 Operationen und mehr als 2000 geprüften Undo/Redo-Paaren. Er deckt Werte, „Apply text“, Import, Speichern (auch mit Text, der während des Speicherns übernommen wird), Neuladen, Merge sowie externe Änderungen ab. Dazu kommen 500 Runden Texteditor mit gemischten Zeilenenden, jeweils mit exakt erwartetem Ergebnis.
- **Prüfungen:** Clippy (Workspace und Windows-Ziel), rustdoc und alle Tests sind grün: 168 + 3 ignorierte in `tessera-settings`, 236 in `tessera-config`. Die drei ignorierten Tests bestehen in ihrer Umgebung (Dateigrößenlimit, UID 65534).

Ich habe zwei neue niedrige Befunde gefunden, keinen mittleren:
- **P6-N20:** Nach einem *automatischen* Neuladen (eine andere Anwendung hat die Datei geändert, nichts war ungespeichert) nimmt das erste Undo die letzte eigene Änderung *und* die fremde Änderung in einem Schritt zurück. Ein folgendes Speichern überschreibt die fremde Version ohne Konfliktmeldung. Ein eigener Test belegt das.
- **P6-N21:** Die Rückfrage „Reload from disk?“ verspricht „Undo brings them back“ auch dann, wenn nur getippter Text verworfen wird.

Zur Bedienbarkeit, die der Auftraggeber „funktional, aber etwas überladen“ nennt: Die Anwendung ist konsistent und vollständig. Viele Zeilen tragen aber Gruppen aus vier bis sechs Symbolknöpfen ohne Beschriftung. Lange flache Listen haben Beschriftungen, die aus den Schlüsselnamen abgeleitet sind, und Erklärungen nur im Tooltip. Eine Suche fehlt weiterhin. Konkrete Vorschläge stehen im Abschnitt „Bedienbarkeit und Übersichtlichkeit“; sie fließen maßvoll in das Kriterium Feature-Vollständigkeit ein.

Den Windows-Code habe ich gelesen und mit Clippy für `x86_64-pc-windows-gnu` geprüft, aber nicht ausgeführt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.8 | Alle Integritätsbefunde aus Versuch 2 sind behoben und durch Tests belegt; die mit Text verbundenen Fälle sind auch im GUI bestätigt. Undo/Redo folgen in einem Zufallsmodell mit mehr als 2000 Schritten exakt dem erwarteten Verlauf, auch über Speichern, Neuladen, Merge und Text, der während des Speicherns übernommen wird. Ein nicht als ungespeichert markiertes Dokument würde immer genau den Dateitext schreiben. Der Texteditor erhält Zeilenenden in 500 Zufallsrunden exakt. Gespeicherte UTF-16- und BOM-Dateien gelten danach nicht als ungespeichert. Abzug: P6-N20 (Undo über ein automatisches Neuladen nimmt zwei Änderungen zurück; Speichern verwirft dann die fremde Version). |
| Feature-Vollständigkeit | 20 % | 8.5 | Neu sind Undo für Import, Merge und Neuladen, eine Rückfrage bei „Reload from disk“, ein CRLF-tauglicher Texteditor und die Übernahme getippter Tastenkombinationen. Weiterhin fehlen eine Suche über alle Einstellungen und eine Dateiauswahl im Import. Die Bedienoberfläche ist funktional, aber dicht: Symbolgruppen ohne Beschriftung, flache Listen und Erklärungen nur im Tooltip (siehe „Bedienbarkeit und Übersichtlichkeit“). Deshalb keine Anhebung gegenüber Versuch 2. |
| Testqualität & Abdeckung | 15 % | 8.5 | 168 Tests statt 136, dazu 3 ignorierte. Für jeden Befund aus Versuch 2 gibt es einen Regressionstest, und die Tests des Reviewers wurden übernommen (`review_regressions_2.rs`). Neu sind Tests für Undo über `replace_text`, `rebase`, `reload` und Speichern, für `begin_save`/`saved`, das Beenden des Workers und `commit_typed_keys`. Abzug: <ul><li>Die drei umgebungsabhängigen Tests laufen in keiner CI (`ci.yml:49, 87` rufen nur `cargo test` auf).</li><li>Die Ablaufsteuerung von `App` (Rückfrage, `close_requests`, `on_exit`) ist nur auf Logikebene getestet.</li><li>Das Verhalten von Undo nach einem automatischen Neuladen fiel erst durch meinen Modelltest auf.</li></ul> |
| Performance / geringe Last | 10 % | 8.5 | 0 CPU-Ticks in 20 s Leerlauf, 16 Threads, RSS 140 MB (Debug-Build, llvmpipe). Undo-Schritte teilen den Arbeitstext über `Arc` und kosten damit nicht mehr als zuvor. `is_dirty` vergleicht zusätzlich nur zwei Strings. Ein Speichern läuft beim Beenden zu Ende (Join). Unverändert seit Versuch 2: ein geringer Abzug für Dateisystemzugriffe des Import-Dialogs im UI-Thread. |
| Codequalität | 10 % | 8.7 | Das Undo-Modell ist jetzt in sich geschlossen: `Working` ist unveränderlich und wird geteilt, `Step` und `restore` sind symmetrisch. Ein ersetzter Text wird über `Arc::ptr_eq` erkannt, ohne Zähler oder Flags. `value::same` wird überall dort verwendet, wo zuvor `==` stand. Clippy (Linux und Windows) und rustdoc mit `-D warnings` sind sauber. Kleinigkeiten: `begin_save` wird doppelt aufgerufen (`raw_text.rs:181` und `ui/mod.rs:361`). Die Ablaufsteuerung von `App` ist weiterhin nicht als testbare Funktion herausgezogen. |
| Dokumentation | 10 % | 8.6 | Alle vier Doku-Ungenauigkeiten aus Versuch 2 sind korrigiert (schreibgeschützter Ordner, Zeilenenden getippter Zeilen, Bearbeiten während des Speicherns, „Reload from disk“). Neu dokumentiert sind Undo über Text, Import, Merge und Reload, die Übernahme getippter Kombinationen sowie `nan`/`inf`. Abzug: „Undo takes back one change at a time“ (`docs/settings.md:47`) gilt nach einem automatischen Neuladen nicht (P6-N20). Der Text der Rückfrage stimmt im Fall „nur getippter Text“ nicht (P6-N21). |

**Rechnung:** 0.35·8.8 + 0.20·8.5 + 0.15·8.5 + 0.10·8.5 + 0.10·8.7 + 0.10·8.6 = 3.080 + 1.700 + 1.275 + 0.850 + 0.870 + 0.860 = **8.635 ≈ 8.6**

## Status der Befunde aus Versuch 2

| Befund | Status | Beleg |
|---|---|---|
| P6-M7 Undo nach „Apply text“/Import stellt nur Werte her | **behoben** | <ul><li>**Code:** `document.rs:84-112` (`Working`, `Step`), `:439-450` (`step`, `restore`), `:641-660` (Undo/Redo tauschen beides), `:674-685` (`is_dirty` vergleicht auch den Arbeitstext mit der Datei), `:785-800` (`replace_text` legt einen Schritt an, keinen bei unverändertem Text).</li><li>**Tests:** `document::tests::undo_restores_the_replaced_text`, `undo_restores_the_text_before_a_merge`, `undo_after_saving_is_unsaved`; `review_regressions_2::undo_after_an_import_brings_back_the_comments_of_the_file`, `undo_after_apply_text_brings_back_the_text`; eigener `ok_random_undo_redo_sessions_follow_the_model`.</li><li>**GUI-Lauf (m7):** Kommentarzeile im Editor gelöscht, „Apply text“, Ctrl+Z, Ctrl+S ergibt „Nothing to save“. Die Datei ist unverändert, es entsteht kein Backup.</li></ul> |
| P6-N11 Während des Speicherns übernommener Text verschwindet | **behoben** | <ul><li>**Code:** `document.rs:802-833` (`begin_save`, `saved` behält einen inzwischen ersetzten Arbeitstext), `raw_text.rs:177-184`, `ui/mod.rs:359-363`. Reload/Merge im Banner sind während des Speicherns gesperrt (`ui/mod.rs:636-650`). Der Import ist bewusst wieder erlaubt.</li><li>**Tests:** `document::tests::text_replaced_while_saving_stays_unsaved`, `review_regressions_2::text_applied_while_saving_stays_when_the_save_completes`; eigene Tests `ok_undo_and_redo_while_saving` (Undo/Redo während des Speicherns) und Operation 5 des Modelltests.</li><li>**Nicht im GUI geprüft:** Das Zeitfenster ist unter Linux zu kurz.</li></ul> |
| P6-N12 Merge meldet „kept“ für verworfenen Wert | **behoben** | <ul><li>**Code:** `document.rs:843-886`: Bei nicht anwendbaren Änderungen ersetzt die eigene Tabelle am äußersten Nicht-Tabellen-Elternteil die andere und wird gemeldet.</li><li>**Doku:** `docs/settings.md:223-225`.</li><li>**Tests:** `document::tests::merge_keeps_my_table_that_they_turned_into_a_value`, `review_regressions_2::merge_keeps_the_value_it_reports_as_kept`; eigener `ok_merge_keeps_my_table_two_levels_up` (zwei Ebenen höher, Array statt Tabelle, Undo des Merge).</li></ul> |
| P6-N13 Leere Bindungstabelle der Policy | **behoben** | <ul><li>**Code:** `backend/config.rs:170-178, 212-231` (`empty_tables`). Eine Policy-Bindung gilt jetzt wie im Loader als Ganzes gesperrt (Commit `6a4918e`).</li><li>**Tests:** `backend::config::tests::empty_tables_of_the_policy`, `review_regressions_2::empty_binding_table_of_the_policy_is_shown`, `empty_table_of_the_policy_is_merged_like_the_loader`. Der Zufalls-Differenztest enthält jetzt leere Tabellen.</li><li>**Eigener Test:** `ok_empty_tables_of_the_policy_like_the_loader`: 45 Kombinationen (Abschnitte, `hotkeys.bindings`, `hotkeys.modes`, `wallpaper.params`, `layouts`, eine leere Bindung); Effektivwerte und Fehler stimmen mit dem Loader überein.</li></ul> |
| P6-N14 CRLF im TOML-Editor | **behoben** | <ul><li>**Code:** `line_endings.rs:121-133` (`to_lf`), `raw_text.rs:37-45`, `document.rs:785-800` (`restore` beim Übernehmen).</li><li>**Tests:** `line_endings::tests::plain_line_breaks_for_the_text_editor`, `raw_text::tests::line_endings_of_typed_text`, `review_regressions_2::lines_typed_in_the_text_editor_of_a_crlf_file_get_crlf`; eigener `ok_random_text_editor_edits_keep_the_line_endings` (500 Runden, exaktes Ergebnis).</li><li>**GUI-Lauf (n14):** In einer CRLF-Datei entfernt *ein* Backspace die Leerzeile. Ctrl+S schreibt die Datei vollständig mit CRLF (`od -c`).</li></ul> |
| P6-N15 `nan` blockiert jedes Speichern | **behoben** | <ul><li>**Code:** `value.rs:158-176` (`same`, `same_table`), verwendet in `patch.rs:88, 102, 238-241, 315, 357, 423, 436-437`, `document.rs:507, 679` und `raw_text.rs:78`.</li><li>**Tests:** `value::tests::nan_is_the_same_as_itself`, `document::tests::nan_values_do_not_block_saving`, `review_regressions_2::a_nan_parameter_does_not_block_saving`; eigener `ok_special_floats_are_compared_like_values` (`inf` → `-inf` und `nan` in Arrays werden weiterhin als Änderung erkannt).</li></ul> |
| P6-N16 Doku zum schreibgeschützten Ordner | **behoben** (Doku korrigiert) | <ul><li>**Doku:** `storage.rs:14-22`, `docs/settings.md:306-314`.</li><li>**Test:** `review_regressions_2::read_only_folder_fails_to_save_and_keeps_the_file` (ignoriert). Als UID 65534 mit `setpriv` bestanden.</li></ul> |
| P6-N17 „Reload from disk“ ohne Rückfrage und Undo | **behoben** (Restfall P6-N20) | <ul><li>**Code:** `ui/mod.rs:462-468` (Rückfrage bei ungespeicherten Änderungen oder getipptem Text), `:773-788` (Dialog), `document.rs:889-902` (`reload` behält den Verlauf; ungespeicherte Änderungen werden ein Undo-Schritt).</li><li>**Tests:** `review_regressions_2::reload_with_unsaved_changes_can_be_undone`, `undo_of_a_reload_of_a_changed_file_is_unsaved`.</li><li>**GUI-Lauf (n17a–d):** Häkchen gesetzt, „Reload from disk“ öffnet die Rückfrage. Nach „Reload (discard my changes)“ ist der Wert zurückgesetzt; Ctrl+Z bringt ihn zurück, und die Kopfzeile zeigt „unsaved changes“.</li></ul> |
| P6-N18 Beenden bricht den Datei-Thread ab | **behoben** | <ul><li>**Code:** `worker.rs:242-265` (`finish` beendet die Queue und joint, `Drop` ruft `finish`), `ui/mod.rs:915-918` (`on_exit`).</li><li>**Tests:** `worker::tests::dropping_the_worker_completes_the_save_in_progress`; eigener `ok_worker_finish_then_drop` (doppeltes `finish`, Senden nach `finish`, kein Hängen).</li><li>**Nicht im GUI geprüft.**</li></ul> |
| P6-N19 Getippte Tastenkombination wird von Ctrl+S/Schließen übergangen | **behoben** | <ul><li>**Code:** `ui/hotkeys_page.rs:57-109` (`typed_keys`, `store_key`, `commit_typed_keys`), `ui/mod.rs:307-311` (vor dem Speichern), `:435-444` (vor dem Schließen).</li><li>**Test:** `hotkeys_page::tests::typed_key_combinations_are_stored_before_saving`.</li><li>**GUI-Lauf (n19):** „alt+u“ ins Feld „New binding“ getippt, dann Ctrl+S. Die Bindung wird angelegt und gilt als ungespeichert. Das Speichern wird korrekt gesperrt, weil der Befehl leer ist; früher hieß es „Nothing to save“.</li><li>**Nicht geprüft:** Der Weg über Alt+F4 (nur gelesen).</li></ul> |

## Ausgeführte Prüfungen

- **Arbeitskopie:** Worktree auf Commit `dcd94c8` (enthält `c568978` und `a141a2c`); `CARGO_TARGET_DIR=/home/user/windowmanager/target`, sodass die Abhängigkeiten wiederverwendet wurden.
- **Clippy Workspace:** `cargo clippy --workspace --all-targets -- -D warnings` ist sauber.
- **Clippy Windows:** `cargo clippy -p tessera-settings --all-targets --target x86_64-pc-windows-gnu -- -D warnings` ist sauber.
- **Doku:** `RUSTDOCFLAGS="-D warnings" cargo doc -p tessera-settings --no-deps` ist sauber.
- **Tests:** `cargo test -p tessera-settings -p tessera-config`:
  - `tessera-settings`: 124 Unit-Tests, 24 in `review_regressions.rs` und 20 + 3 ignorierte in `review_regressions_2.rs` bestanden.
  - `tessera-config`: 236 bestanden.
- **Ignorierte Tests in ihrer Umgebung:**
  - Mit `ulimit -f 16` und ignoriertem SIGXFSZ bestanden `in_place_write_failure_restores_the_previous_content` und `failed_temporary_file_leaves_the_file_alone`.
  - Mit `setpriv --reuid=65534 --regid=65534 --clear-groups` bestand `read_only_folder_fails_to_save_and_keeps_the_file`.
- **Eigene Tests** in `review-tests/phase-6-attempt-3.rs`, für den Lauf als `crates/settings/tests/review_p6a3.rs` kopiert und danach entfernt. Ergebnis: 8 bestanden (`ok_*`), 1 fehlgeschlagen (`bug_*`, P6-N20).
- **Code-Lektüre:**
  - Alle Änderungen seit Versuch 2 an `document.rs`, `raw_text.rs`, `line_endings.rs`, `value.rs`, `patch.rs`, `storage.rs`, `worker.rs`, `backend/config.rs`, `ui/mod.rs`, `ui/hotkeys_page.rs`, `ui/widgets.rs`, `strings.rs` und `docs/settings.md`.
  - `review_regressions_2.rs` vollständig.
  - Für Dialoge und Bedienbarkeit `ui/pages.rs`, `ui/bar.rs` und `.github/workflows/ci.yml`.
- **GUI unter Xvfb** (Debug-Build, `xdotool`, Screenshots mit `import`):
  - m7: Undo nach „Apply text“, dann Ctrl+S.
  - n14: CRLF-Datei, Backspace in einer Leerzeile, Ctrl+S.
  - n17: Rückfrage, Reload, Undo.
  - n19: getippte Bindung, dann Ctrl+S.
  - Zur Beurteilung der Bedienbarkeit Screenshots der Seiten General, Hotkeys, Bar, Rules, All settings und Advanced.
  - Leerlauf: 0 Ticks in 20 s.
- **Nicht durchgeführt:**
  - Release-Build und Binärgröße; an den Abhängigkeiten hat sich nichts geändert.
  - GUI-Reproduktion von P6-N11 und P6-N18; das Zeitfenster ist zu kurz, belegt ist beides durch Tests.
  - Ausführung unter Windows.
- **Aufräumen:** Das Produkt ist unverändert. `git status` zeigt vor dem Commit nur `review-tests/phase-6-attempt-3.rs`, diesen Bericht und die neue Zeile in `README.md`.

## Stärken

- **Undo als vollständiger Zustand:** Ein Schritt besteht aus den Werten und einem geteilten, unveränderlichen Arbeitstext. Damit sind Undo/Redo über Textersetzung, Import, Merge, Neuladen und Speichern hinweg symmetrisch.
  - Der Modelltest prüft für jede Operation, dass genau ein Undo sie zurücknimmt und ein Redo sie wiederholt, und dass das Zurückspulen die aufgezeichneten Zustände in Reihenfolge trifft.
  - Er prüft außerdem, dass ein Dokument ohne Markierung „ungespeichert“ genau den Dateitext schreiben würde.
  - Keiner dieser Fälle schlug fehl.
- **Speichern und gleichzeitiges Bearbeiten:** `begin_save` und `Arc::ptr_eq` erkennen ohne zusätzlichen Zustand, ob der Text inzwischen ersetzt wurde. Auch Undo/Redo während des Speicherns verhalten sich richtig (`ok_undo_and_redo_while_saving`).
- **Zeilenenden ohne Sonderfälle im Editor:** Der Editor zeigt LF, `restore` stellt die Enden wieder her. Unveränderte Zeilen behalten ihr Ende, neue und geänderte erhalten das häufigste. In 500 Zufallsrunden mit gemischten Enden war das Ergebnis exakt wie erwartet; im GUI ist das unsichtbare `\r` verschwunden.
- **Loader-Treue:** Leere Tabellen der Policy werden wie im Loader behandelt; Policy-Bindungen sind wie dort als Ganzes gesperrt. Effektivwerte und Fehler stimmen in 45 weiteren Kombinationen mit dem Loader überein.
- **Sauberes Beenden:** Der Datei-Thread wird gejoint (`finish`, `Drop`, `on_exit`); ein laufendes Speichern wird nicht mehr abgebrochen.
- **Tests des Reviewers als Regressionstests:** Die umgebungsabhängigen Tests sind mit dem genauen Aufruf dokumentiert und bestehen in ihrer Umgebung.
- **Doku:** Die Doku ist auf dem Stand der neuen Abläufe (Undo, Reload, Speichern während des Bearbeitens, getippte Kombinationen, `nan`).

## Bedienbarkeit und Übersichtlichkeit

Der Auftraggeber beschreibt das Menü als „funktional, aber etwas überladen“. Die Screenshots bestätigen das. Funktional ist die Oberfläche konsistent:
- Statussymbole und Tooltips sind überall gleich, und das Problemfeld springt zur Einstellung.
- Ungespeicherte Änderungen sind deutlich markiert, und Undo/Redo sind global.

Überladen wirken vor allem folgende Stellen:

1. **Symbolgruppen ohne Beschriftung pro Zeile.**
   - **Befund:**
     - Hotkeys: je Bindung ⏺, `…`, `+`, 🗑, „per app“ und ↺ (`ui/hotkeys_page.rs:68, 154, 159`, `ui/widgets.rs:244`).
     - Bar: je Widget ◀ ▶ ↑ ↓ 🗑 (`ui/bar.rs:142-147`).
     - Regeln: ↑ ↓ 🗑 und ein Etikett-Symbol.
     - Die Bedeutung erschließt sich nur über Tooltips. Bei einer eigenen Bindung tun 🗑 (`ctx.reset`) und ↺ (`RESET`, „Remove from tessera.toml“) dasselbe. ↺ (Zurücksetzen, `strings.rs:68`) und ⟲ (Undo in der Kopfleiste, `strings.rs:34`) sind kaum zu unterscheiden.
   - **Vorschläge:**
     - Zeilenaktionen in einem „⋯“-Menü bündeln (Entfernen, Pro Anwendung, Zurücksetzen) oder erst bei Hover bzw. Auswahl zeigen.
     - Reihenfolge per Ziehen statt ↑↓◀▶.
     - ↺ nur zeigen, wenn es einen geerbten Wert gibt, und mit einem anderen Symbol als Undo.
2. **Lange, flache Listen mit Schlüsselnamen als Beschriftung.**
   - **Befund:** Die Seite General zeigt 15 Einstellungen und eine Gruppe ohne Zwischenüberschriften. Beschriftungen wie „Float override“, „Float non resizable“, „Cross monitor move“ oder „Unmanaged window operation“ sind aus den Schlüsseln abgeleitet. Erklärungen gibt es nur im Tooltip („Hover a setting for its description“, `ui/pages.rs:140`). Die ↺-Knöpfe stehen weit rechts von schmalen Feldern.
   - **Vorschläge:**
     - Zwischenüberschriften (Fokus, Neue Fenster, Floating, Erweitert).
     - Eine kurze Hilfezeile unter nicht selbsterklärenden Optionen.
     - Selten genutzte Optionen unter „Weitere Optionen“ einklappen.
     - Beschriftungen in Alltagssprache („Fenster mit fester Größe schweben lassen“).
3. **Keine Suche** (seit Versuch 1 offen).
   - **Befund:** „All settings“ ist ein Baum aus 15 eingeklappten Abschnitten.
   - **Vorschlag:** Ein Suchfeld in der Seitenleiste, das Treffer aller Seiten nach Beschriftung, Schlüssel und Beschreibung listet und dorthin springt. Damit wird „All settings“ nachrangig.
4. **„New binding“ erzeugt sofort einen Fehler.**
   - **Befund:** Nach dem Tippen der Kombination entsteht eine Bindung mit leerem Befehl. Die Seitenleiste zeigt „⛔ 1“, und das Speichern ist gesperrt, bis der Befehl eingetragen ist (GUI-Lauf n19).
   - **Vorschlag:** Eine Eingabezeile aus Kombination, Befehl und „Hinzufügen“, die erst bei vollständiger Eingabe eine Bindung anlegt.
5. **Hinweise verschieben den Inhalt.**
   - **Befund:** Meldungen oben im Inhaltsbereich verschieben die Seite um etwa 35 px (n17-c, n19). Ein Klickziel kann dadurch unter dem Mauszeiger wegrutschen.
   - **Vorschlag:** Meldungen als Toast unten oder in der Statusleiste anzeigen und nach einigen Sekunden ausblenden. Fehler bleiben stehen.

Keiner dieser Punkte ist ein Fehler. Sie sind Grund dafür, dass die Teilnote der Feature-Vollständigkeit trotz der neuen Funktionen bei 8.5 bleibt.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P6-N20 – Undo nach einem automatischen Neuladen nimmt die letzte eigene Änderung und die Änderung der anderen Anwendung in einem Schritt zurück** — BESTÄTIGT (`bug_undo_after_an_automatic_reload_also_reverts_the_other_programs_change`)
- **Fundstellen:**
  - `crates/settings/src/ui/mod.rs:270-279`: Ändert eine andere Anwendung die Datei und ist nichts ungespeichert, ruft die Anwendung `Document::reload` ohne Rückfrage auf.
  - `crates/settings/src/document.rs:889-902`: `reload` behält den Undo-Verlauf. Einen Schritt legt es nur bei ungespeicherten Änderungen an.
  - Der oberste Schritt enthält deshalb noch den Arbeitstext von *vor* dem letzten Speichern.
- **Szenario:**
  1. `resize_delta` auf 5 setzen und speichern.
  2. Ein Skript oder Editor ändert `layout.default` auf `bsp` und ergänzt einen Kommentar. Die Anwendung lädt automatisch neu („…has been reloaded“).
  3. Ctrl+Z: Die Datei erscheint wieder wie beim Öffnen, mit `resize_delta = 80` und `columns`, ohne den neuen Kommentar.
  4. Ctrl+S schreibt diese alte Fassung ohne Konfliktmeldung, weil die Datei auf dem Stand des letzten Lesens ist.
- **Folge:** Der Benutzer will seine letzte Änderung zurücknehmen und verwirft dabei still die Änderung der anderen Anwendung. Die Markierung „unsaved changes“ und das Backup mildern das. `docs/settings.md:47` („Undo takes back one change at a time“) stimmt hier nicht. Der Fall erfordert eine externe Änderung, deshalb niedrig.
- **Fix:** Beim automatischen Neuladen den Zustand davor als eigenen Undo-Schritt anlegen, wie es Texteditoren tun; das erste Undo kehrt dann nur zur Fassung vor der fremden Änderung zurück. Alternativ den Verlauf beim automatischen Neuladen verwerfen. In beiden Fällen die Doku anpassen und den Test übernehmen.

**P6-N21 – Die Rückfrage „Reload from disk?“ verspricht Undo auch für getippten Text** — BESTÄTIGT (Code-Lektüre)
- **Fundstellen:**
  - `crates/settings/src/ui/mod.rs:462-468` öffnet die Rückfrage auch, wenn nur `raw.has_unapplied()` gilt.
  - `:773-780` zeigt dann `RELOAD_TEXT` („Reloading drops your unsaved changes. Undo brings them back.“, `strings.rs:93`) und darunter `RELOAD_TEXT_RAW`.
  - Ist das Dokument nicht ungespeichert, legt `reload` keinen Undo-Schritt an, und getippter Text gehört nie zum Verlauf.
- **Folge:** Der erste Satz stimmt in diesem Fall nicht. Kein Datenverlust, denn der zweite Satz sagt, dass der Text verloren geht.
- **Fix:** Den ersten Satz nur bei `doc.is_dirty()` zeigen.

## Was für eine höhere Note nötig wäre

1. **P6-N20:** Ein automatisches Neuladen wird ein eigener Undo-Schritt, oder der Verlauf wird dabei verworfen. Den Test übernehmen; den Modelltest dieses Berichts übernehmen, der die Erwartung danach ohne Sonderfall prüft.
2. **Bedienbarkeit:** Zeilenaktionen bündeln, Suchfeld, Gruppierung und Hilfetexte auf General, eine vollständige Eingabezeile für neue Bindungen und Meldungen, die das Layout nicht verschieben (siehe oben). Das hebt die Feature-Note am deutlichsten.
3. **Tests in CI:** Die drei umgebungsabhängigen Tests in einem Linux-Job ausführen (`ulimit -f 16` mit ignoriertem SIGXFSZ; `setpriv`/`sudo -u nobody`), oder das Rückschreiben über einen Fehler-Hook ohne Umgebung testen.
4. **Ablaufsteuerung von `App`:** Speichern, Schließen, Neuladen und Rückfragen als testbaren Zustandsautomaten herausziehen, wie `raw_text::plan_save`.
5. **Weiterhin offen:** Dateiauswahl im Import-Dialog; Dateisystemzugriffe des Import-Dialogs aus dem UI-Thread nehmen.
6. **Kleinigkeiten:** P6-N21, doppeltes `begin_save`.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die bestätigten Fehler abgewogen, dann gewichtet gemittelt (8.635).
- **Fortschritt:** Die Nachbesserung ist vollständig und gut belegt.
  - Der einzige mittlere Befund aus Versuch 2 (P6-M7) ist an der Wurzel behoben: Das Undo-Modell wurde umgebaut, statt den Einzelfall zu flicken.
  - Alle neun niedrigen Befunde sind behoben, jeweils mit Regressionstest. Vier davon sind zusätzlich im GUI bestätigt.
  - Meine Zufalls- und Modelltests (mehr als 2000 Undo/Redo-Paare, 500 Editor-Runden, 45 Policy-Kombinationen) fanden in den geänderten Pfaden keinen Fehler.
- **Warum nicht höher:**
  - P6-N20 kann in einem plausiblen Ablauf (Undo, dann Speichern) die Änderung einer anderen Anwendung verwerfen.
  - Die Bedienoberfläche ist dicht und ohne Suche.
  - Die umgebungsabhängigen Tests und die Ablaufsteuerung von `App` sind nicht automatisiert geprüft.
- **Warum nicht niedriger:**
  - Es gibt keinen bekannten Fehler der Stufe Mittel oder höher.
  - Kein Befund verändert ungefragt Werte der Datei oder schreibt eine Datei, die der Daemon ablehnt.
  - Gegen P6-N20 schützen die Markierung „unsaved changes“ und fünf Backup-Generationen.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.6 und liegt über der Schwelle von 8.5, also **BESTANDEN**.

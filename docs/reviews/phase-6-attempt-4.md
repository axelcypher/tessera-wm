# Review Phase 6 – Einstellungsanwendung (Versuch 4, Nachtrag)
**Note: 8.6 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Dieser Nachtrag prüft die etwa 2 800 Zeilen in `crates/settings`, die nach dem bestandenen
Versuch 3 hinzukamen (Befund M6 aus `phase-7-attempt-1.md`). Geprüft wurde der Stand `c429a8f`.
Im Umfang sind:
- der Szenen-Editor (`7f30dc7`: `ui/scene.rs`, Reiter der Seite Wallpaper);
- der Umbau zur Übersichtlichkeit (`411ac0e`):
  - „⋯“-Menüs pro Zeile;
  - die gruppierte Seite General mit `strings::SETTINGS`;
  - die globale Suche `ui/search.rs`;
  - die Eingabezeile für neue Bindungen;
  - Hinweise als Toasts;
  - Gruppen in der Seitenleiste;
- die Behebung von P6-N20 und P6-N21 (`Document::edited_against`, Konflikt beim Speichern).

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-6-attempt-4.rs`.

**Ergebnis der Prüfung:**

- **P6-N20 ist behoben.** Gewählt wurde die erste der beiden vorgeschlagenen Varianten: Jedes
  Neuladen, das den Zustand ändert, ist ein eigener Undo-Schritt. Jeder Zustand merkt sich die
  Dateiversion, gegen die er bearbeitet wurde. Speichern prüft gegen diese Version; ein Stand von
  vor dem Neuladen führt daher zum Konfliktdialog statt zum stillen Überschreiben.
  - Im GUI unter Xvfb bestätigt: Eine fremde Änderung wird automatisch geladen. Ctrl+Z zeigt die
    eigene Fassung, Ctrl+S öffnet den Dialog „The file was changed by another program“, und die
    Datei bleibt unverändert.
- **P6-N21 ist behoben.** Der Text der Rückfrage hängt jetzt vom Fall ab (`reload_question`, mit
  Test).
- **Die Vorschläge zur Übersichtlichkeit sind umgesetzt** und im GUI bestätigt:
  - beschriftete „⋯“-Menüs statt Symbolgruppen;
  - General in vier Gruppen mit Beschriftungen in Alltagssprache, Hilfezeilen und „More options“;
  - Suchfeld mit Ctrl+F;
  - die Eingabezeile „New binding“ lehnt doppelte Kombinationen (in jeder Schreibweise) und
    ungültige Befehle direkt in der Zeile ab;
  - Toasts unten rechts, die das Layout nicht verschieben;
  - Seitenleiste in Gruppen.
  Die Anwendung ist deutlich klarer als in Versuch 3.
- **Kommentare bleiben erhalten:** Neue Bindung, Szene mit Ebene und Merge haben die Kommentare
  der Datei im GUI behalten. Mit Tests bestätigt: Szenen-Änderungen lassen sich per Undo exakt
  bis zum Dateitext zurücknehmen.
- **Leerlauf:** 0 CPU-Ticks in 10 s auf dem Reiter mit der Szenenvorschau, 16 Threads,
  RSS 146 MB (Debug-Build).

**Neu gefunden habe ich fünf niedrige Befunde:**
- **P6v4-N1 (BESTÄTIGT, GUI und Test):** Geht man per Undo hinter ein automatisches Neuladen
  zurück und wählt im Konfliktdialog **Merge**, wird die Änderung der anderen Anwendung still
  zurückgenommen, ohne als Konflikt gelistet zu werden. Ihr Kommentar bleibt neben dem
  zurückgesetzten Wert stehen.
- **P6v4-N2, N3 (BESTÄTIGT):** Die Suche findet bei „gaps“ die beiden Abstandswerte nicht. Bei
  „workspace padding“ steht ein Feld pro Monitor vor der globalen Einstellung.
- **P6v4-N4 (BESTÄTIGT, GUI):** „Add layer“ legt sofort eine ungültige Ebene an. Die Folgen sind
  ein Fehler, gesperrtes Speichern und die Meldung „Is a directory (os error 21)“. Das ist
  dasselbe Muster, das für „New binding“ behoben wurde.
- **P6v4-N5 (VERMUTET):** Die Szenenvorschau dekodiert Bilder bis 128 MiB im UI-Thread.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.7 | Die Behebung von P6-N20 ist schlüssig. `edited_against` gehört zum Undo-Schritt, und `saved` überträgt die Version auf alle Schritte, die gegen dieselbe Datei bearbeitet wurden; Undo über eigene Speicherungen ist daher kein Konflikt. Ein Neuladen ohne Änderung erhält Redo. Im GUI bestätigt: Konflikt statt Überschreiben. Bindungen werden in jeder Schreibweise (`Alt+H`, `ALT + h`) als vorhanden erkannt. Eine abgelehnte Bindung ändert nichts, eine neue ist ein Undo-Schritt. Die Kommentare der Datei bleiben bei allen geprüften Bearbeitungen erhalten. Das Modell aus `review_regressions_3.rs` ist grün. **Abzug:** P6v4-N1 (Merge nach Undo über ein Neuladen verwirft die fremde Änderung ohne Hinweis). |
| Feature-Vollständigkeit | 20 % | 8.8 | Alle fünf Vorschläge aus Versuch 3 sind umgesetzt (Zeilenmenüs, Gruppierung mit Hilfetexten, Suche mit Sprung, vollständige Eingabezeile, Toasts). Dazu kommen Seitengruppen, beschriftete Undo/Redo-Knöpfe und „Reset“ statt eines Undo-ähnlichen Symbols. Neu ist der Szenen-Editor mit Live-Vorschau, die dieselbe Parallax-Mathematik wie der Renderer nutzt, mit Drag & Drop und „Use as the default wallpaper“. **Offen:** Die Suche kennt keine Plural- oder Teilworttreffer und gewichtet Felder pro Monitor zu hoch (N2, N3). „Add layer“ erzeugt einen Fehler (N4). Es gibt keine Dateiauswahl für Ebenenbilder und Import. |
| Testqualität & Abdeckung | 15 % | 8.4 | Regressionstests für P6-N20 (Undo, Konflikt, Redo) und für die Rückfrage. Das Undo-Modell des Reviewers wurde übernommen und auf „Neuladen ist ein Schritt“ angepasst. Die Suche hat 2 Tests, die jede Beschriftung aus `SETTINGS` prüfen, Toasts einen. **Lücken:** <ul><li>Der Szenen-Editor hat einen einzigen Test (Lesen der Tabellen).</li><li>Die Suche ist nicht gegen typische Anfragen getestet (N2, N3).</li><li>Der vorhandene Test `saving_a_version_from_before_an_automatic_reload_is_a_conflict` legt das Verhalten aus N1 fest, ohne es zu hinterfragen („puts the user's version on top of theirs“).</li></ul> |
| Performance / geringe Last | 10 % | 8.5 | 0 Ticks im Leerlauf, auch auf dem Reiter mit der Vorschau; diese zeichnet nur neu, solange die Glättung läuft. Vorschaubilder werden auf höchstens 1024 px verkleinert und pro Pfad und Änderungszeit zwischengespeichert. Der Suchindex wird einmal aufgebaut. **Abzüge:** <ul><li>N5: Bilder werden im UI-Thread dekodiert.</li><li>`SceneEditor::image` ruft pro Frame und Ebene `metadata` auf.</li><li>Unverändert offen sind die Dateisystemzugriffe des Import-Dialogs im UI-Thread.</li></ul> |
| Codequalität | 10 % | 8.7 | `Fingerprint` als Teil des Zustands ist eine schlanke Lösung ohne Sonderfälle. Die Texte liegen zentral in `strings::SETTINGS` und werden von Seite und Suche gemeinsam genutzt. Der Suchindex wird aus dem Schema erzeugt, die Zeilenmenüs einheitlich über `widgets::menu`. Clippy ist auf Linux und für das Windows-Ziel sauber. **Kleinigkeiten:** <ul><li>`loaded` und `disk_values` gehören nicht zum Undo-Schritt; das ist die Ursache von N1.</li><li>Die Fehlermeldung zu Befehlen verdoppelt ihren Text („invalid direction 'sideways': invalid direction 'sideways'“).</li><li>Tooltips der Suche zeigen rohe Schema-Texte („(`None` uses `layout.workspace_padding`)“).</li></ul> |
| Dokumentation | 10 % | 8.6 | `settings.md` beschreibt Suche, Zeilenmenüs, Szenen-Editor, Undo über Neuladen und den Konflikt danach zutreffend; die Szenen-Doku in `wallpapers.md` passt dazu. **Abzug:** Laut `settings.md:278-284` übernimmt ein Merge die geänderten Werte und listet beidseitig geänderte. Nach Undo über ein Neuladen gilt das nicht (N1). |

**Rechnung:** 0.35·8.7 + 0.20·8.8 + 0.15·8.4 + 0.10·8.5 + 0.10·8.7 + 0.10·8.6 = 3.045 + 1.760 + 1.260 + 0.850 + 0.870 + 0.860 = **8.645 ≈ 8.6**

## Status der Befunde aus Versuch 3

| Befund | Status | Beleg |
|---|---|---|
| P6-N20 Undo nach automatischem Neuladen nimmt zwei Änderungen zurück; Speichern überschreibt die fremde Version | **behoben** (Rest: P6v4-N1) | <ul><li>**Code:** `document.rs:110-117` (`Step` mit `edited_against`), `:822-824` (`edited_against`), `:841-870` (`saved` überträgt die Version auf passende Schritte), `:932-949` (`reload` ist ein Schritt, wenn sich der Zustand ändert), `ui/mod.rs:331-344` (automatisches Neuladen), `:378` (Speichern erwartet `edited_against`).</li><li>**Tests:** `review_regressions_3::undo_after_an_automatic_reload_takes_back_only_the_reload`, `saving_a_version_from_before_an_automatic_reload_is_a_conflict`, `random_undo_redo_sessions_follow_the_model`.</li><li>**GUI-Lauf:** Datei per `sed` geändert, dann Toast „…has been reloaded. Undo goes back to your version.“ Ctrl+Z zeigt `columns` und „unsaved changes“; Ctrl+S öffnet den Konfliktdialog, und die Datei bleibt die fremde Version.</li><li>**Hinweis:** Meine Tests aus Versuch 3 (`bug_undo_after_an_automatic_reload…`, Modelltest) erwarteten die zweite Variante, in der der Verlauf erhalten bleibt. Sie sind durch die angepasste Fassung in `review_regressions_3.rs` ersetzt und schlagen erwartungsgemäß fehl.</li></ul> |
| P6-N21 Rückfrage verspricht Undo für getippten Text | **behoben** | <ul><li>**Code:** `ui/mod.rs:107-117` (`reload_question`), `:875-879`.</li><li>**Test:** `ui::tests` prüft alle drei Fälle und dass `RELOAD_TEXT_RAW` kein Undo verspricht.</li></ul> |
| Vorschlag: Zeilenaktionen bündeln | **umgesetzt** | Ein „⋯“-Menü pro Zeile für Bindungen, Anwendungen, Widgets, Regeln, Listenelemente, Monitore und Ebenen. Bei einer Bindung: „Run another command after this one“, „Different commands per application“, „Remove binding“ (GUI-Lauf). |
| Vorschlag: General gruppieren, Alltagssprache, Hilfezeilen | **umgesetzt** | Gruppen: Focus and mouse, New windows, Floating windows, Moving/resizing/hiding, More options. Beschriftungen wie „Float windows of fixed size“, Hilfezeile unter jeder Einstellung (GUI-Lauf). |
| Vorschlag: Suche über alle Einstellungen | **umgesetzt** (Rest: N2, N3) | `ui/search.rs`, Ctrl+F. Treffer nach Beschriftung, Schlüssel und Beschreibung; der Sprung öffnet die Seite, klappt Abschnitte auf und scrollt hin (GUI-Lauf). |
| Vorschlag: vollständige Eingabezeile für neue Bindungen | **umgesetzt** | Kombination, Befehl und „Add binding“. Doppelte Kombinationen und ungültige Befehle werden in der Zeile gemeldet, ohne etwas anzulegen; erst eine gültige Eingabe legt die Bindung an (GUI-Lauf, eigener Test). |
| Vorschlag: Hinweise ohne Layoutsprung | **umgesetzt** | Toasts unten rechts; Information verschwindet nach 8 s, Fehler bleiben (`NOTICE_TIME`, Test `notices_disappear_unless_they_need_attention`). |

## Ausgeführte Prüfungen

- **Arbeitskopie:** Worktree auf `c429a8f`, eigenes `target`, am Ende gelöscht.
- **Clippy:** `cargo clippy --workspace --all-targets -- -D warnings` und `--target x86_64-pc-windows-gnu`
  für `tessera-settings` (zusammen mit rgb, fx und cli) sind sauber.
- **Tests:** `tessera-settings` 134 Unit-Tests plus 24 + 20 + 3 Regressionstests (3 ignoriert),
  alle grün; `tessera-config` 166 + 101 grün.
- **Eigene Tests** in `review-tests/phase-6-attempt-4.rs`:
  - **Teil A** als `crates/settings/tests/review_p6a4.rs`:
    - `ok_add_binding_refuses_other_spellings_and_keeps_comments`;
    - `ok_scene_edits_keep_comments_and_undo_exactly`;
    - **rot:** `bug_merge_after_undo_past_an_automatic_reload_keeps_or_lists_their_change` (N1:
      `layout.default = "columns"`, `conflicts []`).
  - **Teil B**, vorübergehend an `ui/search.rs` angehängt:
    - `ok_every_entry_has_a_reachable_target`;
    - **rot:** `bug_search_for_gaps_finds_the_gap_sizes` (N2);
    - **rot:** `bug_key_search_puts_the_global_setting_first` (N3).
  - Die Tests aus Versuch 3 liefen als Regressionsprüfung erneut. 7 sind grün; die 2 roten
    erwarten die nicht gewählte Variante von P6-N20 (siehe Statustabelle).
- **GUI unter Xvfb** (eigenes Display `:73`, Debug-Build, `xdotool`, Screenshots mit `import`,
  isolierte `TESSERA_CONFIG_HOME`/`DATA_HOME`/`MACHINE_HOME`):
  - Startseite General;
  - Suche nach „gaps“ und „workspace padding“ mit Sprung;
  - Hotkeys: doppelte Bindung, ungültiger Befehl, gültige Bindung, Ctrl+S, Datei mit
    Kommentaren;
  - fremde Änderung, automatisches Neuladen, Ctrl+Z, Ctrl+S, Konfliktdialog, Merge, Datei;
  - Wallpaper: Szene anlegen, „Add layer“, Bildpfad, Vorschau mit Maus, Ctrl+S, Datei;
  - Zeilenmenü einer Bindung;
  - Leerlauf 10 s.
- **Code-Lektüre:** die Änderungen von `411ac0e` und `7f30dc7` an `document.rs`, `ui/mod.rs`,
  `ui/search.rs`, `ui/scene.rs`, `ui/hotkeys_page.rs`, `ui/widgets.rs`, `ui/pages.rs` und
  `strings.rs`; `review_regressions_3.rs`; `docs/settings.md`.
- **Nicht durchgeführt:** Ausführung unter Windows, Release-Build, Drag & Drop von Dateien
  unter Xvfb.
- **Aufräumen:** Testdateien entfernt, `ui/search.rs` per `git checkout` wiederhergestellt,
  Xvfb `:73` und die Anwendung über ihre eigenen PIDs beendet, `target` gelöscht.

## Stärken

- **Konflikte richtig verortet:** Statt den Verlauf beim Neuladen zu verwerfen, merkt sich jeder
  Zustand seine Basisversion. Damit bleiben Undo und Redo vollständig, und das Speichern erkennt
  jede veraltete Basis mit derselben Prüfung wie eine fremde Änderung. Speichern über eigene
  Speicherungen hinweg bleibt konfliktfrei.
- **Klarere Oberfläche:** Die Seite General liest sich wie eine Einstellungsseite und nicht mehr
  wie ein Schlüsselbaum. Zeilen tragen ein einziges, beschriftetes Menü. Die Eingabezeile für
  Bindungen prüft mit demselben Parser wie der Daemon, und die Fehlermeldung steht direkt
  darunter.
- **Suche aus dem Schema:** Weil der Index aus dem Schema erzeugt wird, fehlt keine Einstellung.
  Für Listenelemente und frei benannte Tabellen springt die Suche zur Liste bzw. Tabelle. Ein
  Test stellt sicher, dass jede Beschriftung aus `SETTINGS` gefunden wird.
- **Szenen-Editor:** Die Vorschau nutzt dieselbe Parallax-Mathematik wie der Renderer und lädt
  Bilder neu, wenn sich die Datei ändert. Schieberegler erzeugen pro Zug einen Undo-Schritt und
  runden die Werte, damit kein `0.5199999809265137` in der Datei landet.

## Bedienbarkeit und Übersichtlichkeit

Der Auftraggeber fand die alte Oberfläche überladen. Die Screenshots zeigen, dass sie jetzt klar
gegliedert ist:
- Seitenleiste in Gruppen (Windows, Look, System, Whole file) mit Suchfeld;
- Seiten mit Titel und Untertitel;
- Gruppen mit Erklärung;
- eine Hilfezeile unter jeder Einstellung;
- ein Menü pro Zeile.

Konkrete Restpunkte, nach Wirkung sortiert:

1. **Suche (N2, N3):**
   - „gaps“ findet die Abstände nicht, weil die Beschriftung „Gap …“ lautet.
   - Bei „workspace padding“ steht zuerst ein Feld pro Monitor (`monitors[].workspaces[]…`). Ohne
     konfigurierten Monitor springt die Suche auf eine Seite, die dieses Feld gar nicht zeigt.
   - **Vorschlag:** Einfache Stammformen (Plural-s), Treffer auf globale Schlüssel vor
     verschachtelten, und verschachtelte Treffer als „pro Monitor“ kennzeichnen.
2. **„Add layer“ (N4):**
   - Die leere Ebene erzeugt sofort einen Fehler, und die Seitenleiste zeigt „⛔ 1“.
   - **Vorschlag:** Wie bei den Bindungen erst nach Wahl eines Bildes anlegen, über eine
     Eingabezeile oder eine Dateiauswahl.
3. **Lesbarkeit der Hilfezeilen:** Die Hilfezeilen sind sehr klein (etwa 9 px) und kontrastarm.
   **Vorschlag:** Schriftgröße der normalen Beschriftung, nur schwächer gefärbt.
4. **„Reset“-Knöpfe weit weg:** Sie stehen in einer festen Spalte rechts, bei schmalen Zahlfeldern
   (Resize step) über 200 px vom Feld entfernt. **Vorschlag:** Direkt neben das Feld setzen.
5. **Fehlertexte:**
   - Der Befehlsfehler wiederholt sich („invalid direction 'sideways': invalid direction
     'sideways'“).
   - Die Ebene meldet „Is a directory (os error 21)“.
   - Tooltips der Suche zeigen Schema-Interna („`None` uses …“).
6. **Dateiauswahl fehlt** für Ebenenbilder und den Import; es gibt nur Pfad tippen oder Datei
   ziehen.

Keiner dieser Punkte blockiert die Bedienung. Gegenüber Versuch 3 ist die Oberfläche deutlich
übersichtlicher; die Teilnote der Feature-Vollständigkeit steigt deshalb von 8.5 auf 8.8.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P6v4-N1 – Merge nach Undo über ein automatisches Neuladen nimmt die fremde Änderung still zurück** — BESTÄTIGT (`bug_merge_after_undo_past_an_automatic_reload_keeps_or_lists_their_change`, GUI-Lauf)
- **Fundstellen:**
  - `crates/settings/src/document.rs:882-912` (`rebase`): „mine“ ist der Unterschied zwischen
    `loaded` und `edited`.
  - `document.rs:110-117, 455-461`: Ein Undo-Schritt stellt `edited`, den Arbeitstext und
    `edited_against` her, nicht aber `loaded` und `disk_values`.
- **Szenario (GUI):**
  1. `resize_delta` ändern und speichern.
  2. Ein Skript setzt `layout.default = "bsp"` und schreibt einen Kommentar dazu; die Anwendung
     lädt automatisch neu.
  3. Ctrl+Z zeigt wieder `columns`.
  4. Ctrl+S öffnet den Konfliktdialog. Dort „Merge: apply my changes to the new file“ wählen.
  5. Ergebnis: `default = "columns"   # changed by another program`. Die Meldung lautet „Merged
     your changes into the new version“, ohne Konflikt.
- **Folge:**
  - Als „meine Änderung“ zählt hier nur das Undo der fremden Änderung. Der Merge setzt sie
    zurück, und `settings.md:278-284` („values changed on both sides keep your value and are
    listed“) trifft nicht zu.
  - Wer einen echten Merge erwartet, also „fremde Änderung behalten, meine dazu“, verliert sie.
    Der stehen gebliebene fremde Kommentar ist dann falsch.
  - Niedrig, weil vorher ein bewusstes Undo nötig ist und ein Backup existiert.
- **Fix (eine von zwei Varianten):**
  - `loaded` und `disk_values` zum Undo-Schritt nehmen, damit der Merge gegen die Basis des
    Zustands rechnet. Ergebnis: die fremde Version plus die eigenen Änderungen.
  - Oder die vom Merge überschriebenen fremden Änderungen als Konflikt listen.
  - In beiden Fällen den Test `saving_a_version_from_before_an_automatic_reload_is_a_conflict`
    anpassen.

**P6v4-N2 – Die Suche findet Singular-Beschriftungen nicht über den Plural** — BESTÄTIGT (`bug_search_for_gaps_finds_the_gap_sizes`, GUI-Lauf)
- **Fundstelle:** `crates/settings/src/ui/search.rs:125-160`. `find` vergleicht ganze Wörter
  der Anfrage als Teilstrings.
- **Folge:** „gaps“, das Wort aus dem Seitentitel „Layout & gaps“, findet „Gap around each window
  (px)“ und „Gap at the monitor edges (px)“ nicht. Gefunden werden nur `smart_gaps`,
  `scale_with_dpi` und die Seite.
- **Fix:** Endungen (`s`, `es`) für den Vergleich abschneiden oder Präfixtreffer erlauben;
  Test übernehmen.

**P6v4-N3 – Die Rangfolge der Suche bevorzugt Felder pro Monitor vor globalen Einstellungen** — BESTÄTIGT (`bug_key_search_puts_the_global_setting_first`, GUI-Lauf)
- **Fundstelle:** `search.rs:140-150`: Rang 0 für eine exakt gleiche Beschriftung. Die
  abgeleitete Beschriftung „Workspace padding“ von `monitors[].workspaces[].workspace_padding`
  schlägt die eigene Beschriftung „Gap at the monitor edges (px)“ des globalen Schlüssels
  (Rang 3).
- **Folge:** Der erste Treffer springt auf „Monitors & workspaces“. Ohne konfigurierten Monitor
  ist das Feld dort nicht zu sehen. Der Tooltip zeigt Schema-Text mit `None`.
- **Fix:** Globale Schlüssel vor verschachtelten, wenn die Anfrage einem Schlüssel entspricht;
  verschachtelte Treffer als „(per monitor)“ kennzeichnen; Tooltips ohne Code-Formatierung.

**P6v4-N4 – „Add layer“ legt eine ungültige Ebene an** — BESTÄTIGT (GUI-Lauf)
- **Fundstelle:** `crates/settings/src/ui/scene.rs:563`: `layer_table("")`. Die Vorschau löst
  den leeren Pfad zum Konfigurationsordner auf (`:223-225`).
- **Folge:**
  - Sofort „⛔ 1“ in der Seitenleiste, „Problems: 1 error“, Speichern gesperrt.
  - Die Warnung „Layer 1: …/cfg/: Is a directory (os error 21)“ ist schwer verständlich.
  - Für „New binding“ wurde genau dieses Muster in `411ac0e` beseitigt.
- **Fix:** Eine Ebene erst mit einem Bild anlegen (Eingabezeile, Dateiauswahl oder Ziehen). Ein
  leerer Pfad soll in der Vorschau „no image yet“ zeigen statt eines Fehlers.

**P6v4-N5 – Die Szenenvorschau dekodiert Bilder im UI-Thread** — VERMUTET
- **Fundstelle:** `scene.rs:120-142` (`load_preview`), aufgerufen beim Zeichnen
  (`:146-157`). Erlaubt sind Dateien bis 128 MiB (`MAX_PREVIEW_FILE`).
- **Folge:** Ein großes PNG, etwa ein Bild über 8K für einen Span, friert das Fenster beim Laden
  für Sekunden ein. Auch jede Dateiänderung löst die Dekodierung erneut aus. Gemessen habe ich
  das nicht.
- **Fix:** Wie beim Import im Datei-Thread dekodieren und solange „loading…“ zeigen.

## Was für eine höhere Note nötig wäre

1. **N1:** Den Merge gegen die Basis des Zustands rechnen oder überschriebene fremde Änderungen
   listen; Doku und Test anpassen.
2. **Suche (N2, N3):** Stammformen, Rangfolge global vor verschachtelt, Kennzeichnung „pro
   Monitor“; meine Tests übernehmen und um typische Anfragen ergänzen („gaps“, „border“,
   „startup“, „transparency“).
3. **Szenen-Editor:** Ebenen erst mit Bild anlegen (N4), Dekodierung im Hintergrund (N5),
   Dateiauswahl, und Tests für die Bearbeitungen des Editors (Ebene, Reihenfolge, Drop, Undo).
4. **Kleinigkeiten:** Größere Hilfezeilen, „Reset“ neben dem Feld, doppelten Fehlertext
   entfernen.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die
  bestätigten Fehler abgewogen und dann gewichtet gemittelt (8.645).
- **Fortschritt:**
  - Beide offenen Befunde aus Versuch 3 sind behoben, P6-N20 grundsätzlich: Ein fremder Stand
    wird nie mehr ohne Rückfrage überschrieben.
  - Alle Vorschläge zur Übersichtlichkeit sind umgesetzt und im GUI sichtbar wirksam.
  - Der neue Szenen-Editor fügt sich in Undo, Speichern und die Kommentarerhaltung ein.
- **Warum nicht höher:**
  - Im Konfliktdialog kann „Merge“ eine fremde Änderung ohne Hinweis verwerfen (N1).
  - Die neue Suche verfehlt naheliegende Anfragen (N2, N3).
  - Der Szenen-Editor wiederholt das alte Muster „sofort ungültiger Eintrag“ (N4) und ist kaum
    getestet.
- **Warum nicht niedriger:**
  - Kein Befund ist mittel oder höher.
  - Datenverlust ist nur nach bewusstem Undo und Merge möglich; das Backup bleibt.
  - Clippy und alle Tests sind grün, der Leerlauf kostet nichts.
- **Ergebnis:** Der gewichtete Mittelwert ist 8.6 und liegt über der Schwelle von 8.5, also
  **BESTANDEN**.

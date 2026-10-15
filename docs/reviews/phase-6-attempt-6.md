# Review Phase 6 – Einstellungsanwendung (Versuch 6, Nachprüfung des Nachtrags Autostart)
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Geprüft ist der Korrektur-Commit `e7f59ab` „Autostart: fix the findings of review phase 6,
attempt 5 (P6v5-N1 to N4)“, gemergt in `31933ac`. Grundlage ist `git diff e7f59ab^ e7f59ab`
(14 Dateien, +1188/−87) im Zusammenhang des Autostart-Features auf `dev` `15dbd4c`. Nach
`e7f59ab` hat kein Commit die Autostart-Dateien geändert. Laut Umsetzer:
- **N1:** `same_path` behandelt `\\?\UNC\server\share\…` als `\\server\share\…`.
- **N2:** neues Modul `crates/common/src/autostart/task.rs` mit `find_elevated_task()`. Es fragt
  die Aufgabenplanung über COM ab, nur im Stammordner und nur lesend. Der Worker ruft es beim
  Betreten der Daemon-Seite auf; die Gruppe *Startup* zeigt dann einen Hinweis.
- **N3:** Werte werden mit `RRF_NOEXPAND` gelesen und nach `ExpandEnvironmentStringsW`
  verglichen. `enable` lehnt Pfade ab, die die Ersetzung verändern würde. `expand_variables`
  bildet das Verhalten von Windows für `MemoryRunKey` nach.
- **N4:** `RegistryRunKey::run()` und `::at(subkey)`; die Windows-Tests arbeiten unter
  `HKCU\Software\Tessera\Test-<name>-<pid>` mit einem Drop-Guard.
- Die Reviewer-Tests sind als `crates/settings/tests/review_p6a5.rs` übernommen.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-6.rs` (8 Tests) und `review-tests/phase-6-attempt-6-race.rs`
(Stresstest zu P6v6-N1).

**Ergebnis:**

- **Alle vier Befunde aus Versuch 5 sind behoben.** N3 ist konservativ gelöst; ob der Explorer
  auch `REG_SZ` ersetzt, bleibt unbelegt (siehe „Was offen bleibt“).
- **N1, UNC:** Alle Schreibweisen gelten als derselbe Pfad, auch in beliebiger Groß- und
  Kleinschreibung von Präfix, Server und Freigabe, mit `/`, mit Anführungszeichen, mit
  abschließendem Trenner und als Freigabe-Wurzel. Ganze Einträge in der langen Form (alle
  Schreibweisen von `--config`) zeigen im Schalter „On“. **Fix** schreibt den Eintrag in der
  kurzen Form.
- **N3, Ersetzung:** Das Modell `expand_variables` liefert bei 30 000 Zufallstexten genau
  dasselbe wie `ExpandEnvironmentStringsW`. Die Texte enthielten:
  - definierte und undefinierte Namen, auch in anderer Schreibweise;
  - eine Variable mit leerem Wert und eine mit `%` im Wert;
  - nicht-ASCII-Namen und `ProgramFiles(x86)`;
  - `%%`, `=`, Anführungszeichen und Emoji.

  `enable` lehnt in einem privaten Registry-Schlüssel ab:
  - `%SystemRoot%` in beliebiger Schreibweise, im Programm wie in der Datei;
  - die Eigenheit `x%y%SystemRoot%`.

  Dabei wird nichts geschrieben. Geschrieben und als „On“ gelesen werden dagegen:
  - `100% sure`, `%NOPE%`, `%%` und `a%b%c`;
  - ein `%` im Programm, das mit einem `%` der Datei ein Paar bildet.

  Ein Wert über 1 024 Zeichen mit Variablen wird wie gespeichert gelesen und ersetzt verglichen.
  Sicherheitsrelevant ist die Ersetzung nicht: Sie dient nur dem Vergleich, die Puffer sind
  korrekt bemessen, und bei einem Fehler bleibt der Text unverändert.
- **N2, Aufgabenplanung:** Getestet auf einem frischen Thread, in einem STA und im MTA. Die Suche
  lässt das Apartment des Aufrufers unverändert (`S_FALSE` bzw. `RPC_E_CHANGED_MODE` danach) und
  den frischen Thread uninitialisiert zurück. Die COM-Objekte werden vor `CoUninitialize`
  freigegeben, denn die Reihenfolge der Deklaration stimmt.

  Auf diesem Rechner (nicht erhöht) dauert die Suche 10–17 ms; sie läuft im Worker, nicht im
  UI-Thread. Alle 5 Aufgaben im Stammordner sind unerhöht lesbar, auch zwei mit höchsten Rechten,
  die Installer angelegt haben.
- **N4, Testschlüssel:** Der Run-Schlüssel wird nicht mehr beschrieben. Nach jedem Testlauf
  existiert `HKCU\Software\Tessera` nicht mehr, auch nach rot gewordenen Läufen. Der Drop-Guard
  hat aber einen neuen wackligen Test erzeugt (P6v6-N1).

**Neu gefunden habe ich zwei niedrige Befunde:**
- **P6v6-N1 (BESTÄTIGT):** Die Registry-Tests von `tessera-common` sind wacklig (Wettlauf beim
  Löschen des Elternschlüssels, `os error 1018`). Das ist sehr wahrscheinlich der vom
  Auftraggeber beobachtete, nicht reproduzierbare Fehlschlag.
- **P6v6-N2:** Kleinigkeiten:
  - Die CLI kennt die erhöhte Aufgabe nicht.
  - Lesefehler einzelner Aufgaben erscheinen nur im Debug-Log.
  - Die Doku stellt die `REG_SZ`-Ersetzung als Tatsache dar.
  - `\\.\`-Pfade werden nicht normalisiert.
  - Texte stehen außerhalb von `strings.rs`.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.2 | <ul><li>N1 vollständig: Groß-/Kleinschreibung, `//?/`, Anführungszeichen, Trenner und Freigabe-Wurzel; eine lokale Ordner-`UNC` bleibt lokal.</li><li>N3: Die Entscheidung beim Schreiben trifft Windows selbst (`ExpandEnvironmentStringsW` auf der ganzen Zeile, wie beim Start). Das Modell stimmt in 30 000 Zufallsfällen mit Windows überein. Gelesen wird mit `RRF_NOEXPAND`, auch bei `ERROR_MORE_DATA`. `REG_EXPAND_SZ` wird nicht doppelt ersetzt.</li><li>N2: COM-Initialisierung und Freigabe sind in allen Apartment-Zuständen korrekt; Fehler werden geloggt und ergeben „kein Hinweis“.</li><li>Kein neuer Fehler im Produktcode.</li></ul>**Abzüge:** <ul><li>Die Annahme, dass der Explorer `REG_SZ` und Argumente ersetzt, ist unbelegt.</li><li>`\\.\`-Gerätepfade sind nicht normalisiert (Grenze).</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.0 | <ul><li>N2 ist wie empfohlen umgesetzt: Suche im Hintergrund, Hinweis „Leave this switch off.“ bei ausgeschaltetem Schalter, Warnung mit ⚠ bei eingeschaltetem.</li><li>Hilfezeile, `settings.md`, `installation.md` und `daemon.md` sind ergänzt.</li><li>`enable` nennt die betroffenen Variablen in der Fehlermeldung.</li></ul>**Offen:** <ul><li>`tesserac autostart enable` weist nicht auf die Aufgabe hin.</li><li>Gesucht wird nur im Stammordner (dokumentiert).</li><li>Aus Versuch 5: `autostart status` nutzt `read`; der Schalter steht nicht im Suchindex.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.3 | <ul><li>Neue Tests: UNC (Einheit und ganzer Eintrag); Modell gegen Windows (14 Fälle); `REG_SZ` und `REG_EXPAND_SZ` in der echten Registry; Ablehnung ohne Schreiben.</li><li>Der Drop-Guard ist mit `catch_unwind` getestet.</li><li>Regeln der Aufgabe, Texte, Lage des Hinweises im UI, `Job::ElevatedTask` im Worker und ein Rauchtest gegen die echte Aufgabenplanung.</li><li>Meine Tests übernommen.</li></ul>**Abzüge:** <ul><li>Der neue Guard macht zwei Registry-Tests wacklig: 13 von 3000 Läufen rot (P6v6-N1).</li><li>Der App-Pfad (`page_entered` sendet den Job, `Event::ElevatedTask` setzt den Hinweis) ist ungetestet.</li><li>Das Modell ist nur an einer festen Liste gegen Windows geprüft (mein Zufallstest ist grün).</li></ul> |
| Performance / geringe Last | 10 % | 9.1 | <ul><li>Aufgabenplanung: 10–17 ms je Betreten der Daemon-Seite, im Daemon-Thread des Workers. Je Aufgabe im Stammordner kommt ein `Definition()`-Aufruf hinzu.</li><li>Im UI-Thread nur `RegGetValueW` und `ExpandEnvironmentStringsW` (Mikrosekunden), pro Bild ein `format!` des Hinweises.</li><li>Kein Polling.</li></ul>**Restrisiko:** Eine hängende Aufgabenplanung hielte die übrigen Jobs des Daemon-Threads (IPC, Start/Stop) auf; das ist theoretisch. |
| Codequalität | 10 % | 8.9 | <ul><li>Saubere Nähte: `RunKey::expand` mit Windows-Implementierung und Modell, `RegistryRunKey::at`, eigenes Modul `task.rs` mit reiner Regel `starts_tessera_elevated`.</li><li>COM-Guard mit dokumentierter Freigabereihenfolge, `// SAFETY:` überall.</li><li>Clippy 1.97.0 sauber, kein `unwrap` im Produktcode.</li></ul>**Kleinigkeiten:** <ul><li>VARIANT von Hand über die Union gebaut (`task.rs:85-95`).</li><li>`describe` ist ein einziger großer `unsafe`-Block.</li><li>Die Texte des Hinweises stehen in `autostart.rs` statt in `strings.rs`.</li><li>Der Kommentar am Guard (`autostart.rs:765`) bedenkt parallele Tests, aber nicht das Anlegen.</li></ul> |
| Dokumentation | 10 % | 8.9 | <ul><li>`settings.md` (Schalter, Aufgabe, zwei neue Zeilen zur Fehlersuche), `installation.md` (Running elevated), `daemon.md` und CHANGELOG beschreiben das Verhalten zutreffend: nur Stammordner, Name `Tessera` oder `tessera.exe`, nur lesend, Ablehnung von `%NAME%`.</li><li>Der veraltete Satz „elevated scheduled task is not shown here“ ist entfernt.</li></ul>**Abzüge:** <ul><li>`installation.md:183`, `daemon.md:45`, `settings.md:465` und `CHANGELOG.md:43` stellen die Ersetzung in `REG_SZ` als Tatsache dar; der Code sagt „as observed“ (`autostart.rs:11-12`).</li></ul> |

**Rechnung:** 0.35·9.2 + 0.20·9.0 + 0.15·8.3 + 0.10·9.1 + 0.10·8.9 + 0.10·8.9 = 3.220 + 1.800 + 1.245 + 0.910 + 0.890 + 0.890 = **8.955 ≈ 9.0**

## Status der Befunde aus Versuch 5

| Befund | Status | Beleg |
|---|---|---|
| P6v5-N1 `\\?\UNC\` im Pfadvergleich | **behoben** | `autostart.rs:626-637`. `normalize` macht aus `\\?\unc\` (nach Kleinschreibung, nach `/`→`\`) `\\`. Tests: `long_unc_paths_are_the_same_path`, `review_p6a5::bug_long_unc_prefix_is_the_same_path` (jetzt grün), meine Tests `ok_long_unc_forms_are_the_same_path` und `ok_long_unc_entries_read_as_on_in_the_switch`, darunter `\\?\Unc\SERVER\Share\…`, `//?/unc\…`, Freigabe-Wurzel, `--config=` und `-c`, Standarddatei in langer Form, „Fix“. |
| P6v5-N2 Schalter neben der erhöhten Aufgabe | **behoben** | `autostart/task.rs` (nur lesend, Stammordner, inkl. versteckter Aufgaben), `worker.rs:349-351` (Daemon-Thread), `ui/mod.rs:382-388` und `:953-958` (einmal je Betreten), `ui/startup.rs:61-69`. Hinweis bei „Off“, Warnung bei „On“, Hilfezeile und Doku ergänzt. Gegen die echte Aufgabenplanung geprüft: 10–17 ms, Apartment des Aufrufers bleibt erhalten. |
| P6v5-N3 `%…%` im Eintrag | **behoben** (konservativ) | `autostart.rs:285-319` (`RRF_NOEXPAND`), `:323-343` (`ExpandEnvironmentStringsW`), `:654-660` (`read` ersetzt vor dem Zerlegen, zeigt wie gespeichert), `:679-706` (`enable` lehnt ab). Modell gegen Windows: 30 000 Zufallsfälle gleich. Ob der Explorer `REG_SZ` (und dort auch die Argumente) ersetzt, ist weiter nicht unter Windows nachgewiesen; für die Einträge, die Tessera selbst schreibt, ist die Lösung in beiden Fällen richtig. |
| P6v5-N4 Windows-Test im echten Run-Schlüssel | **behoben**, mit Folgefehler | `autostart.rs:725-800`: privater Schlüssel, Guard, `registration_roundtrip` prüft lesend, dass `Run` unberührt bleibt. Nach allen Läufen (auch roten) existiert `HKCU\Software\Tessera` nicht. Der Guard löscht aber den gemeinsamen Elternschlüssel im Wettlauf mit anderen Tests: P6v6-N1. |

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, per `git merge --ff-only dev` auf `15dbd4c` gebracht;
  eigenes `target`, am Ende gelöscht.
- **Formatierung:** `cargo fmt --all -- --check`: sauber.
- **Clippy:** `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber.
- **Tests:** `cargo +1.97.0 test -p tessera-common -p tessera-settings -p tessera-cli`, alles grün:
  - `tessera-common`: 25;
  - `tesserac`: 21 + 16 + 5 + 4;
  - `tessera-settings`: 162 Unit-Tests sowie `review_p6a5` 7 und die Regressionstests 23 + 18 +
    3 + 4.
- **Echtes Windows** (dieser Rechner, Windows 11 Pro 10.0.26200, Prozess nicht erhöht):
  - Die Registry-Tests schreiben nur unter `HKCU\Software\Tessera\Test-…` bzw. `…\Review6-…`
    und `…\Test-race-…`. Nach jedem Lauf habe ich geprüft, dass `HKCU\Software\Tessera` nicht
    existiert; vorher existierte er auch nicht.
  - Den Run-Schlüssel habe ich nicht verändert. Lesend habe ich `HKCU`/`HKLM`-`Run` nach Werten
    mit `%` durchsucht: Es gibt nur `REG_EXPAND_SZ` (Windows Defender), also keinen Beleg für
    `REG_SZ`.
  - Aufgabenplanung nur lesend, per COM aus PowerShell: 5 Aufgaben im Stammordner, alle lesbar,
    2 mit höchsten Rechten, keine startet Tessera.
- **Wiederholungen der Registry-Tests** (`tessera_common-….exe registry`):
  - 300 Läufe: 0 rot;
  - 3000 Läufe: **13 rot** (`autostart.rs:778` und `:818`);
  - ein weiterer roter Lauf nach 2546 Wiederholungen, mit `os error 1018` (`ERROR_KEY_DELETED`).
- **Eigene Tests** in `review-tests/phase-6-attempt-6.rs`, als
  `crates/settings/tests/review_p6a6.rs` ausgeführt, alle 8 grün, Clippy sauber:
  - `ok_long_unc_forms_are_the_same_path`, `ok_long_unc_entries_read_as_on_in_the_switch`;
  - `obs_device_namespace_paths_are_not_normalised` (Grenze, kein Befund);
  - `ok_elevated_task_rules`;
  - `ok_expand_model_does_not_expand_values_again`;
  - `ok_expand_model_matches_windows_on_random_text` (30 000 Fälle);
  - `ok_enable_in_a_private_key_refuses_what_windows_would_change`;
  - `ok_elevated_task_search_keeps_com_of_the_thread`.
- **Stresstest** `review-tests/phase-6-attempt-6-race.rs`, als
  `crates/common/tests/review_p6a6_race.rs` ausgeführt, **rot**: 31 von 20 000 Schreibvorgängen
  scheitern mit 1018. Er bildet das Muster des Guards eine Ebene tiefer nach, ganz in
  `HKCU\Software\Tessera\Test-race-<pid>`, und räumt danach auf.
- **Code-Lektüre:** `e7f59ab` vollständig. Dazu der Daemon-Thread des Workers (keine andere
  COM-Nutzung im Settings-Crate), `page_entered` und die Doku-Abschnitte.
- **Nicht durchgeführt:**
  - eine Anmeldung mit einem Run-Eintrag (verboten und nicht möglich), also kein Nachweis der
    Explorer-Ersetzung;
  - eine Aufgabe anlegen oder ändern (verboten);
  - ein Linux-Build (Ziel nicht installiert);
  - Tests von `tessera-daemon` und `tessera-config`: nicht betroffen, und die Daemon-Tests
    können echte Fenster berühren.
- **Aufräumen:** temporäre Testdateien in `crates/` entfernt, `target` gelöscht. `git status`
  zeigt nur `review-tests/` und diesen Bericht.

## Stärken

- **Windows entscheidet selbst:** `enable` vergleicht die Zeile mit dem Ergebnis von
  `ExpandEnvironmentStringsW`, nicht mit einem Modell. Das Modell dient nur den Tests und der
  Nennung der Variablen in der Meldung. Es stimmt trotzdem mit Windows überein, einschließlich
  der Eigenheit `a%b%X%`.
- **Ehrliche Anzeige:** Die Zeile zeigt den Eintrag wie gespeichert, verglichen wird er wie
  ausgeführt. Ein `REG_EXPAND_SZ` wird nicht mehr doppelt ersetzt.
- **COM sauber gekapselt:** Initialisierung nur, wo nötig. Ein vorhandenes STA wird mitbenutzt,
  der Abbau ist ausgeglichen, und die Freigabereihenfolge ist durch die Deklaration gesichert und
  kommentiert. Dauer und Thread sind passend gewählt.
- **Tests gegen das echte System**, aber nur in privaten Schlüsseln und nur lesend in der
  Aufgabenplanung; der Guard ist selbst getestet.

## Bedienbarkeit

- Der Hinweis zur Aufgabe steht unter dem Status: bei „Off“ zurückhaltend („Leave this switch
  off.“), bei „On“ als Warnung mit ⚠ und Begründung. Der Schalter bleibt bedienbar, und die
  Aufgabe wird nicht angefasst. Das passt zu „Windows-Einstellung, sofort wirksam“.
- Die Ablehnung eines `%NAME%`-Pfads erscheint als Fehler-Toast. Er nennt die Variable und sagt,
  was zu tun ist; die Fehlersuche-Tabelle in `settings.md` hat die passende Zeile.
- **Kleinigkeit:** Der Hinweis erscheint erst nach der Antwort des Workers (einige Millisekunden
  nach dem Betreten der Seite). Ein sehr schneller Klick auf den Schalter kommt ihm zuvor; danach
  erscheint sofort die Warnung.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P6v6-N1 – Die Registry-Tests von `tessera-common` sind wacklig: Der Guard löscht den gemeinsamen Elternschlüssel, während ein anderer Test seinen Schlüssel anlegt** — BESTÄTIGT (13 von 3000 Läufen, Stresstest 31/20 000)
- **Fundstellen:**
  - `crates/common/src/autostart.rs:765-768`: `Drop for TestKey` löscht `Software\Tessera`,
    wenn er leer ist.
  - Es scheitern `:778` (`registration_roundtrip`, `key.set(name, &line).unwrap()`) und `:818`
    (`variables_in_entries_are_replaced_once`, `key.set(VALUE_NAME, stored).unwrap()`).
- **Mechanismus:**
  - Die vier Registry-Tests laufen parallel im selben Prozess.
  - Fehlt `Software\Tessera`, legt `RegSetKeyValueW` ihn und den Testschlüssel in zwei
    Schritten an.
  - Prüft ein anderer Test in seinem Drop genau dazwischen `contents(PARENT) == (0, 0)`, löscht
    er den frisch angelegten, noch leeren Elternschlüssel. Am schnellsten fertig ist
    `the_test_key_is_deleted_when_a_test_fails`.
  - Das Anlegen des Testschlüssels scheitert dann mit `ERROR_KEY_DELETED` („Es wurde versucht,
    einen Registrierungsschlüssel einem unzulässigen Vorgang zu unterziehen, der zum Löschen
    markiert wurde.“, `os error 1018`).
  - Dasselbe gilt zwischen zwei gleichzeitig laufenden Testprozessen, etwa aus zwei Worktrees auf
    demselben Rechner.
- **Folge:**
  - `cargo test` unter Windows und die CI auf `windows-latest` werden gelegentlich rot, etwa
    0.4 % je Lauf von `tessera-common`. Das passt zu dem vom Auftraggeber gemeldeten einmaligen,
    nicht reproduzierbaren Fehlschlag in config/cli/common/settings/daemon. Dass es genau dieser
    war, ist plausibel, aber nicht bewiesen.
  - Am Produkt ändert sich nichts. Es bleibt auch nichts zurück: Nach jedem roten Lauf existierte
    `HKCU\Software\Tessera` nicht mehr.
- **Fix:**
  - Am einfachsten ein Testschlüssel ohne gemeinsamen Elternschlüssel, z. B.
    `HKCU\Software\Tessera-Test-<name>-<pid>`, im Drop als Ganzes gelöscht.
  - Alternativ eine prozessweite `Mutex`, die der Guard bis nach dem Löschen hält. Das hilft
    nicht zwischen Prozessen.
  - Oder `set` bei 1018 wiederholen.
  - Meinen Stresstest übernehmen.

**P6v6-N2 – Kleinigkeiten** — BESTÄTIGT (Code und Doku)
- **CLI ohne Hinweis auf die Aufgabe** (`crates/cli/src/main.rs:956-961`): `tesserac autostart
  enable` schreibt den Eintrag auch neben der erhöhten Aufgabe, ohne Hinweis. Die Doku nennt die
  Regel nur für den Schalter. Aus Versuch 5 offen: `autostart status` nutzt `read` statt
  `status`.
- **Lesefehler einzelner Aufgaben nur im Debug-Log** (`crates/common/src/autostart/task.rs:121-125`):
  - Eine Tessera-Aufgabe, die der Benutzer nicht lesen darf, ergäbe still keinen Hinweis. Das
    wäre etwa eine Aufgabe, die ein anderes Administratorkonto angelegt hat („Als anderer
    Benutzer ausführen“ beim Erhöhen).
  - Hier waren alle 5 Stamm-Aufgaben unerhöht lesbar, auch zwei mit höchsten Rechten. Praktisch
    ist das also unkritisch.
- **Doku-Wahrheit:**
  - `docs/installation.md:183`, `docs/daemon.md:45`, `docs/settings.md:465` und
    `CHANGELOG.md:43` sagen ohne Einschränkung, dass Windows `%NAME%` ersetzt, auch in `REG_SZ`.
  - Der Code sagt „(as observed)“ (`crates/common/src/autostart.rs:11-12`). Ein Nachweis fehlt;
    für die Argumente eines `REG_SZ` ist das Verhalten besonders unsicher.
- **Gerätepfade** `\\.\UNC\…` und `\\.\C:\…` werden nicht normalisiert (`autostart.rs:626-637`,
  mein `obs_`-Test). In Run-Einträgen kommen sie praktisch nicht vor; das ist eine Grenze, kein
  Fehler.
- **Texte des Hinweises** stehen als `format!`-Literale in `crates/settings/src/autostart.rs:124-134`
  statt in `strings.rs`, wie schon in Versuch 5 für andere Texte bemerkt.

## Was offen bleibt

- **Nachweis der Ersetzung durch den Explorer**, auf einem Testkonto oder in einer VM, nicht auf
  dem Arbeitsrechner:
  - einen `REG_SZ`-Wert `"%SystemRoot%\System32\notepad.exe" %TEMP%\run-test.txt` in den
    Run-Schlüssel schreiben und neu anmelden;
  - öffnet Notepad die Datei im Temp-Ordner, ersetzt der Explorer auch Argumente in `REG_SZ`;
  - startet nichts, ersetzt er in `REG_SZ` gar nicht;
  - meldet Notepad `%TEMP%\run-test.txt`, ersetzt er nur das Programm.

  Für die Einträge, die Tessera selbst schreibt, ist die jetzige Lösung in allen drei Fällen
  richtig, weil `enable` ablehnt, was Windows ändern könnte. Betroffen wäre nur die Anzeige
  handgeschriebener `REG_SZ`-Einträge mit Variablen.
- **Anmeldung mit Run-Eintrag und erhöhter Aufgabe zugleich:** Reihenfolge und Verhalten der
  zweiten Instanz. Das ist weiter nur aus dem Code abgeleitet.
- **Prozess:** In `HANDOFF.md` (Schritt 4) und unter „Offene Punkte“ der Review-Übersicht stehen
  P6v5-N1 bis N4 noch als offen.

## Was für eine höhere Note nötig wäre

1. **P6v6-N1** beheben: Testschlüssel ohne gemeinsamen Elternschlüssel, meinen Stresstest
   übernehmen.
2. Die Ersetzung durch den Explorer wie oben nachweisen und die Doku daran anpassen. Ersetzt er
   Argumente in `REG_SZ` nicht, auch `read` anpassen.
3. **Kleinigkeiten:**
   - einen Test des App-Pfads (`page_entered` → `Job::ElevatedTask` → `Event::ElevatedTask` →
     Hinweis);
   - in `tesserac autostart enable` den Hinweis auf die Aufgabe;
   - `autostart status` über `autostart::status`;
   - Texte nach `strings.rs`.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die Befunde
  abgewogen und dann gewichtet gemittelt (8.955).
- **Warum hoch:**
  - Alle vier Befunde aus Versuch 5 sind behoben, mit sauberen Nähten und ohne neuen Fehler im
    Produktcode.
  - Die heiklen Stellen sind gegen das echte Windows geprüft: Ersetzung (30 000 Fälle),
    `RRF_NOEXPAND` mit langen Werten, COM-Apartments und Aufgabenplanung.
  - Die Doku ist bis auf eine nicht belegte Formulierung zutreffend.
  - Clippy (1.97.0), Formatierung und alle Tests der betroffenen Crates sind grün.
- **Warum nicht höher:**
  - Der Guard aus N4 hat einen wackligen Test erzeugt; er ist reproduzierbar und trifft auch die
    CI.
  - Die `REG_SZ`-Annahme bleibt unbelegt.
  - Kleinere Lücken: CLI, Test des App-Pfads, Texte.
- **Ergebnis:** Kein Befund ist mittel oder höher. Der gewichtete Mittelwert ist 9.0 und liegt
  über der Schwelle von 8.5, also **BESTANDEN**.

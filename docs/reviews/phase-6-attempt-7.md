# Review Phase 6 – Einstellungsanwendung (Versuch 7, Nachtrag: Korrekturen P6v6-N1 und N2)
**Note: 9.1 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `d247904` (eigener Worktree, per `git reset --hard dev`). Gegenstand sind
die beiden Korrektur-Commits nach Versuch 6 und ihre Wechselwirkungen:

- `0a1d506` (P6v6-N1): Jeder Registry-Test von `tessera-common` hat seinen eigenen Schlüssel
  `HKCU\Software\Tessera-Test-<name>-<pid>` direkt unter `Software`. Den gemeinsamen
  Elternschlüssel `Software\Tessera` und sein Löschen im Drop-Guard gibt es nicht mehr.
- `79b109a` (P6v6-N2):
  - `find_elevated_task()` liefert `TaskSearch { elevated, unreadable }`.
  - `TaskSearch::unknown()` nennt die nicht lesbaren Aufgaben nur, wenn keine lesbare Aufgabe
    Tessera erhöht startet.
  - `tesserac autostart enable` und `status` weisen auf stderr auf die erhöhte Aufgabe oder auf
    nicht lesbare Aufgaben hin.
  - Der Schalter in den Einstellungen nennt nicht lesbare Aufgaben ebenfalls. Seine Texte stehen
    jetzt in `strings.rs`.
  - Die Doku beschreibt die `%…%`-Ersetzung in `REG_SZ` als beobachtet, nicht als belegt.

Kriterien, Gewichte und Strenge sind die aus Versuch 6. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-6-attempt-7.rs` (3 Tests); den Stresstest zu N1 habe ich
über die vorhandenen Unit-Tests gefahren (siehe Testlauf).

### Zusammenfassung

- **P6v6-N1 ist behoben.** Vorher waren 13 von 3000 Läufen rot. Jetzt sind 13 000 Läufe der
  Registry-Tests grün, davon 10 000 in zwei gleichzeitig laufenden Prozessen (wie zwei
  Worktrees). Danach existiert kein Schlüssel `HKCU\Software\Tessera*`.
- **P6v6-N2 ist behoben**, soweit es sich prüfen lässt:
  - Die CLI weist bei `enable` und bei `status` (nur wenn der Eintrag existiert) auf die Aufgabe
    hin.
  - Nicht lesbare Aufgaben erscheinen als Warnung im Log und im Hinweis, auch wenn ihr Pfad
    nicht lesbar ist („number {i} of the root folder“).
  - Die Texte stehen in `strings.rs`, die Doku ist an allen vier Stellen eingeschränkt.
  - Die Suche gegen die echte Aufgabenplanung (nicht erhöht) dauert 20 ms und liefert hier
    `TaskSearch { elevated: None, unreadable: [] }`.
- **Neu ist nur ein niedriger Sammelbefund (P6v7-N1):**
  - Der alte Setter `set_elevated_task` ist geblieben und setzt die Liste nicht zurück.
  - Ob die Aufgabenplanung nicht lesbare Aufgaben überhaupt aufzählt, ist unbelegt.
  - `autostart status` nutzt weiter `read` (aus Versuch 5).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.3 | <ul><li>N1: Der Wettlauf ist an der Wurzel beseitigt. Kein Test löscht mehr einen Schlüssel, den ein anderer gerade anlegt; Schlüssel aus abgebrochenen Läufen mit derselben PID werden beim Anlegen gelöscht. 13 000 Läufe ohne Fehler, auch prozessübergreifend.</li><li>N2: `root_tasks` unterscheidet jetzt lesbare und nicht lesbare Aufgaben. `get_Item` und `describe` werden getrennt ausgewertet, der Pfad wird nur bei lebender Schnittstelle gelesen (`task.rs:146-153`). Fehler der Suche führen weiter zu „kein Hinweis“, nicht zu einem Abbruch.</li><li>Kein neuer Fehler im Produktcode.</li></ul>**Abzüge:** <ul><li>Ob `GetTasks` Aufgaben ohne Leserecht überhaupt aufzählt, ist nicht belegt (hier alle 5 lesbar, eine Aufgabe anlegen ist verboten). Zählt Windows sie nicht auf, bleibt die neue Liste immer leer; das wäre harmlos, aber die Doku verspräche zu viel.</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.1 | <ul><li>Der in Versuch 6 fehlende CLI-Hinweis ist da, mit derselben Regel wie im Schalter (`TaskSearch::unknown`).</li><li>Nicht lesbare Aufgaben werden genannt, in CLI und Schalter.</li><li>Fehler der Suche: die CLI meldet „cannot look for…“, der Schalter loggt eine Warnung.</li></ul>**Offen:** <ul><li>`autostart status` liest weiter mit `read` statt `status` (`cli/src/main.rs:1128`, aus Versuch 5).</li><li>Gesucht wird weiter nur im Stammordner (dokumentiert).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.9 | <ul><li>Der wacklige Test ist weg (13 000 Läufe grün).</li><li>Neue Tests: `TaskSearch::unknown`, CLI-Text (`the_elevated_task_is_pointed_out`), Schaltertext mit nicht lesbaren Aufgaben und Vorrang der erhöhten Aufgabe, Worker-Pfad (`worker.rs:550`).</li><li>Meine Tests: Suche gegen die echte Aufgabenplanung, Texte über die Suche, Beobachtung zum alten Setter.</li></ul>**Abzüge:** <ul><li>Der Zweig „Aufgabe nicht lesbar“ ist nur über konstruierte `TaskSearch`-Werte getestet, nicht gegen Windows (ohne angelegte Aufgabe nicht möglich).</li><li>Die UI-Tests in `startup.rs` nutzen noch den alten Setter statt `set_task_search`.</li></ul> |
| Performance / geringe Last | 10 % | 9.1 | <ul><li>Einstellungen: unverändert im Worker-Thread, 20 ms je Betreten der Daemon-Seite.</li><li>CLI: dieselbe Suche synchron nach `enable` und `status` (etwa 20 ms, COM im MTA). Für einen einmaligen Befehl angemessen.</li></ul> |
| Codequalität | 10 % | 9.0 | <ul><li>`TaskSearch` ist ein schlichter, getesteter Datentyp; die Regel „nur ohne bekannte Aufgabe“ liegt an einer Stelle (`unknown`).</li><li>Texte in `strings.rs` mit `{task}`/`{tasks}`-Platzhaltern; `// SAFETY:` am neuen `Path()`-Aufruf.</li><li>Clippy 1.97.0 sauber, Formatierung sauber.</li></ul>**Kleinigkeiten:** <ul><li>`set_elevated_task` (`settings/src/autostart.rs:114-118`) ist nur noch für Tests da und setzt `unreadable_tasks` nicht zurück (P6v7-N1).</li></ul> |
| Dokumentation | 10 % | 9.1 | <ul><li>Die `REG_SZ`-Ersetzung ist an allen Stellen als beobachtet gekennzeichnet: `installation.md:199-205`, `daemon.md:48-49`, `settings.md:552-554`, `CHANGELOG.md:106`; das passt zu `autostart.rs:12`.</li><li>`installation.md`, `daemon.md`, `settings.md` und CHANGELOG nennen CLI-Hinweis und nicht lesbare Aufgaben.</li></ul>**Abzüge:** <ul><li>„`enable` and `status` say so“ (`daemon.md:52`): `status` sagt es nur bei vorhandenem Eintrag. Das ist sinnvoll, steht aber nicht da.</li><li>Das Versprechen, nicht lesbare Aufgaben würden genannt, ist unbelegt (siehe oben).</li></ul> |

**Rechnung:** 0.35·9.3 + 0.20·9.1 + 0.15·8.9 + 0.10·9.1 + 0.10·9.0 + 0.10·9.1
= 3.255 + 1.820 + 1.335 + 0.910 + 0.900 + 0.910 = **9.130 ≈ 9.1**

## Status der Befunde aus Versuch 6

| Befund | Status | Beleg |
|---|---|---|
| P6v6-N1 Wackelige Registry-Tests (gemeinsamer Elternschlüssel) | **behoben** | `crates/common/src/autostart.rs:725-767`: Schlüssel `Software\Tessera-Test-<name>-<pid>`, der Drop löscht nur den eigenen Schlüssel. Wiederholungen: 2 × 1500 und 2 × 5000 Läufe von `autostart::tests::registry`, je zwei Prozesse gleichzeitig, **0 rot** (vorher 13 von 3000). Danach kein `HKCU\Software\Tessera*`. Mein Stresstest aus Versuch 6 bildete das Muster des alten Guards nach; er ist mit dem neuen Muster gegenstandslos. |
| P6v6-N2 Kleinigkeiten | **behoben** (Rest siehe P6v7-N1) | <ul><li>CLI: `cli/src/main.rs:962`, `:966-998` (`note_elevated_task`, `elevated_task_note`), `:1128-1134` (`status`), Test `the_elevated_task_is_pointed_out`.</li><li>Lesefehler: `common/src/autostart/task.rs:43-70` (`TaskSearch`, `unknown`), `:141-155` (Warnung und Liste).</li><li>Doku-Wahrheit: siehe Kriterium Dokumentation.</li><li>Texte: `settings/src/strings.rs:34-41`.</li><li>`\\.\`-Gerätepfade: unverändert, in Versuch 6 als Grenze eingestuft, kein Befund.</li></ul> |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P6v7-N1 – Kleinigkeiten zu N2**
- **Alter Setter:** `crates/settings/src/autostart.rs:114-118` `set_elevated_task` setzt nur
  `elevated_task`. Nach `set_task_search` mit nicht lesbaren Aufgaben lässt
  `set_elevated_task(None)` den Hinweis stehen (mein Test
  `obs_set_elevated_task_keeps_the_unreadable_tasks`). Kein Produktpfad ruft ihn auf, nur
  `ui/startup.rs:169, 189` und Tests in `autostart.rs:310, 321`. **Fix:** entfernen und die Tests
  auf `set_task_search` umstellen.
- **Unbelegte Grundlage:** `crates/common/src/autostart/task.rs:141-155` erwartet, dass
  `ITaskFolder::GetTasks(TASK_ENUM_HIDDEN)` auch Aufgaben aufzählt, deren `Definition` der
  Benutzer nicht lesen darf. Hier waren alle 5 Stammaufgaben lesbar; ob Windows Aufgaben ohne
  Leserecht überhaupt aufzählt, ist nicht nachgewiesen. Werden sie nicht aufgezählt, ist der
  Hinweis nie zu sehen. Harmlos, aber `installation.md:223-225` und `settings.md:568-569`
  versprechen ihn. **Fix:** auf einem Testkonto nachprüfen (siehe „Was offen bleibt“) oder die
  Doku vorsichtiger formulieren.
- **Aus Versuch 5 offen:** `tesserac autostart status` liest mit `autostart::read`
  (`crates/cli/src/main.rs:1128`) und erkennt daher keinen veralteten Eintrag (anderer Pfad,
  andere Konfiguration), anders als der Schalter.
- **Doku:** `docs/daemon.md:52` „`enable` and `status` say so“: `status` nur, wenn der Eintrag
  existiert.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` → `d247904`; eigenes `target`, am Ende gelöscht.
- **Statische Prüfungen:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-common -p tessera-settings -p tessera-cli -p tessera-build --all-targets --locked -- -D warnings`:
    sauber, auch mit meinen vorübergehend eingehängten Tests.
  - Ziel `x86_64-pc-windows-gnu` ist nicht installiert, daher nicht geprüft.
- **Tests:** `cargo +1.97.0 test -p tessera-common -p tessera-cli -p tessera-build -p tessera-settings --locked`,
  alles grün:
  - `tessera-common` 33;
  - `tesserac` 23 + 18 + 5 + 4;
  - `tessera-build` 10 + 2;
  - `tessera-settings` 198 Unit-Tests (1 ignoriert: `rm_probe`) und alle Integrationstests.
- **Stresstest N1** (`tessera_common-*.exe autostart::tests::registry`, je zwei Prozesse
  gleichzeitig, Skript im Scratchpad): 2 × 1500 und 2 × 5000 Läufe, **0 rot**. Vorher und
  nachher existierte kein Schlüssel `HKCU\Software\Tessera*`.
- **Eigene Tests** `review-tests/phase-6-attempt-7.rs`, vorübergehend als
  `crates/settings/tests/review_p6a7.rs`, alle 3 grün:
  - `ok_real_task_search_on_this_machine`: echte Aufgabenplanung, 20 ms, keine erhöhte und keine
    unlesbare Aufgabe;
  - `ok_task_texts_follow_the_search`;
  - `obs_set_elevated_task_keeps_the_unreadable_tasks` (P6v7-N1).
- **Aufgabenplanung nur lesend** (PowerShell, COM, nicht erhöht): 5 Aufgaben im Stammordner,
  alle mit lesbarer `Definition`, 2 mit höchsten Rechten, keine startet Tessera.
- **Nicht ausgeführt** (Vorgaben): kein `tesserac`-Aufruf (auch nicht `autostart status`), keine
  Aufgabe angelegt, kein Schreiben in den Run-Schlüssel, keine Tessera-Programme gestartet.
- **Aufräumen:** temporäre Testdateien aus `crates/` entfernt, `cargo clean`.

## Was offen bleibt

- **Nicht lesbare Aufgabe:** Auf einem Testkonto oder in einer VM mit einem zweiten
  Administratorkonto eine Aufgabe im Stammordner anlegen, deren Sicherheitsbeschreibung dem
  Benutzer das Lesen verweigert. Dann `tesserac autostart status` mit einem vorhandenen Eintrag
  aufrufen: Erscheint „scheduled tasks that cannot be read: …“?
- **Aus Versuch 6 weiter offen:**
  - der Nachweis, ob der Explorer `%…%` in `REG_SZ` ersetzt (die Doku sagt jetzt ehrlich
    „observed“);
  - die Anmeldung mit Run-Eintrag und erhöhter Aufgabe zugleich.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Umsetzung gegen die verbleibenden Punkte
  abgewogen und gewichtet gemittelt (9.13).
- **Warum höher als Versuch 6:**
  - Der einzige bestätigte Befund (wacklige Tests, auch in der CI) ist an der Ursache behoben
    und mit 13 000 Läufen belegt.
  - Die Kleinigkeiten aus N2 sind vollständig umgesetzt, mit Tests und ohne neue Fehler.
- **Warum nicht höher:**
  - Der Zweig „nicht lesbar“ beruht auf einer unbelegten Annahme über die Aufgabenplanung.
  - Kleine Reste: alter Setter, `status` über `read`.
- **Ergebnis:** Kein Befund ist mittel oder höher. 9.1 liegt über der Schwelle von 8.5, also
  **BESTANDEN**.

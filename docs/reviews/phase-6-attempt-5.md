# Review Phase 6 – Einstellungsanwendung (Versuch 5, Nachtrag: Autostart-Schalter)
**Note: 8.9 / 10** — **BESTANDEN** (Schwelle 8.5)

## Zusammenfassung

Dieser Nachtrag prüft den Schalter „Start Tessera when I sign in“ der Einstellungsanwendung
(Commit `eb6fbec`, geprüft auf `fa3da12`). Der Auftraggeber wollte einen Schalter, der Tessera
bei der Anmeldung startet. Im Umfang sind:
- der gemeinsame Code in `crates/common/src/autostart.rs`:
  - `RunKey` mit `RegistryRunKey` und `MemoryRunKey`;
  - Lesen, Einschalten (mit optionalem `--config`), Ausschalten und Status;
  - Pfadvergleich und ein Parser für Windows-Kommandozeilen;
- `crates/settings/src/autostart.rs` und `ui/startup.rs` (Gruppe *Startup* auf der Seite Daemon);
- `tesserac autostart` (Status meldet Lesefehler, `enable --config`), `docs/cli.md`;
- die Doku: `settings.md`, `daemon.md`, `installation.md`, README und CHANGELOG.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-6-attempt-5.rs`.

**Ergebnis der Prüfung:**

- **Quoting und Rundlauf sind korrekt.** Geprüft habe ich 7 Programmpfade × 14
  Konfigurationspfade, darunter:
  - Leerzeichen, Tabs, Anführungszeichen und abschließende Backslashes;
  - UNC-Pfade (`\\server\share\…`, auch mit Leerzeichen) und `\\?\`;
  - `%`, `&`, `^`, `|`, Apostroph, Umlaute, Japanisch, Emoji, `-c` und `--config=` im Pfad;
  - der leere Pfad.

  Jeder geschriebene Eintrag wird unverändert gelesen und gilt als „On“. Dazu kommt ein
  Zufallstest mit 20 000 Argumentlisten aus `"`, `\`, Leerzeichen und Tab, ebenfalls grün.
- **Keine Injektion über den Konfigurationspfad.** Pfade wie `C:\x" --clean --no-companions "y`,
  `C:\x\" --foreground ` oder `" & calc.exe & "` bleiben ein einziges Argument nach `--config`.
  Es gibt außerdem keine Rechtegrenze: Geschrieben wird der Run-Schlüssel des eigenen Benutzers,
  und ein erhöht laufendes Tessera startet die Einstellungen ohne erhöhte Rechte.
- **Fremde Einträge** werden wie behauptet verstanden. Getestet sind:
  - Pfade ohne Anführungszeichen mit Leerzeichen;
  - `--config=`, `-c <datei>`, `-c<datei>` und `-c=<datei>`;
  - Schreibweisen mit `/`, anderer Groß- und Kleinschreibung oder `\\?\`;
  - `--config` mit der Standarddatei, wie `tesserac autostart enable --config <standard>` es
    schreibt.

  Eine Ausnahme ist die lange UNC-Form `\\?\UNC\…` (N1).
- **Einstellungen:**
  - Der Schalter wirkt sofort, zeigt einen Toast und ändert das Dokument nie. Das zeigen die
    Klicktests in `ui/startup.rs` und meine Tests.
  - Off Windows ist er ausgegraut mit „Only on Windows.“, im GUI unter Xvfb bestätigt.
  - Die Suche nach „autostart“ findet die Seite Daemon.
  - Gelesen wird beim Start, beim Öffnen der Seite (`ui/mod.rs:927-930`, einmal pro Betreten)
    und nach jeder Aktion. Pro Bild gibt es keinen Registry-Zugriff.
- **CLI:**
  - `autostart status` gibt Lesefehler jetzt als Fehler aus statt „disabled“.
  - `autostart enable -c/--config` funktioniert und prüft wie bisher, ob die Datei existiert.
  - `enable-autostart` und `disable-autostart` verhalten sich unverändert.
  - `docs/cli.md` ist aktuell; der Test `cli_reference` ist grün.

**Neu gefunden habe ich vier niedrige Befunde:**
- **P6v5-N1 (BESTÄTIGT):** Die lange UNC-Form wird nicht als gleicher Pfad erkannt.
- **P6v5-N2 (VERMUTET):** Neben der erhöhten geplanten Aufgabe kann der Schalter Tessera ohne
  erhöhte Rechte starten lassen.
- **P6v5-N3 (VERMUTET):** `%…%` im Eintrag wird beim Vergleich anders behandelt als
  möglicherweise vom Explorer.
- **P6v5-N4 (BESTÄTIGT, Code):** Der Windows-Test schreibt in den echten Run-Schlüssel und
  räumt bei einem Fehlschlag nicht auf.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.0 | <ul><li>`quote_argument` und `split_arguments` sind zueinander invers (7×14 ungewöhnliche Pfade, 20 000 Zufallsfälle).</li><li>Der Parser folgt den Regeln von `CommandLineToArgvW` bzw. der Rust-Standardbibliothek: `2n`/`2n+1` Backslashes vor `"` und `""` in einem quotierten Teil.</li><li>Keine Injektion über `--config`.</li><li>Lesefehler erscheinen als „Cannot read the sign-in entry“, nicht als „Off“.</li><li>Das Lesen wiederholt sich bei `ERROR_MORE_DATA` mit der gemeldeten Größe (dreimal).</li><li>`REG_EXPAND_SZ` wird expandiert gelesen.</li><li>`--config` mit der Standarddatei gilt in beide Richtungen als Standard.</li></ul>**Abzüge:** N1 (UNC lang), N3 (vermutet). |
| Feature-Vollständigkeit | 20 % | 8.9 | Der Wunsch des Auftraggebers ist erfüllt: Schalter, Hilfezeilen, Statuszeile mit dem Eintrag, Warnung mit **Fix** bei anderer Installation oder anderer Datei, `--config` nur für eine andere als die Standarddatei. Die CLI kann jetzt `autostart enable --config`. **Offen:** <ul><li>Der Schalter weiß nichts von der erhöhten geplanten Aufgabe (N2).</li><li>`tesserac autostart status` nutzt `read` statt `status` und meldet einen veralteten Eintrag als „enabled“.</li><li>Die Suche findet nur die Seite, nicht den Schalter selbst.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.6 | <ul><li>6 neue Tests in `tessera-common`, dazu ein Windows-Test gegen die echte Registry, auch mit einem Wert über 1 024 Zeichen; die CI führt ihn auf `windows-latest` aus.</li><li>3 Tests der Logik in `settings/autostart.rs`, 2 Klicktests der Gruppe mit egui-Eingaben.</li><li>Ein CLI-Parse-Test.</li></ul>**Lücken:** <ul><li>Kein Eigenschaftstest für Quoting und Parser (meiner ist grün).</li><li>`\\?\UNC\` ist nicht getestet (N1).</li><li>Das Neulesen beim Öffnen der Seite ist nicht getestet.</li><li>Der Windows-Test hinterlässt bei einem Fehlschlag einen echten Autostart-Eintrag (N4).</li></ul> |
| Performance / geringe Last | 10 % | 9.0 | <ul><li>Ein `RegGetValueW` beim Start, beim Betreten der Seite und nach einer Aktion; kein Polling, nichts pro Bild.</li><li>Ein Zugriff auf HKCU dauert Mikrosekunden, und HKCU liegt immer lokal (geladene `NTUSER.DAT`). Ein Worker-Thread wäre unverhältnismäßig.</li></ul>**Restrisiko:** Sicherheitssoftware, die Schreibzugriffe auf Run-Schlüssel mit einer Rückfrage anhält, friert das Fenster bis zur Antwort ein. Das passiert nur nach einem Klick des Benutzers. |
| Codequalität | 10 % | 8.9 | Saubere Trennung: `RunKey` als Naht, die Logik in `tessera-common` geteilt, `Autostart` als kleines Zustandsobjekt, die Aktion über das bestehende `Action`-System. Kein `unwrap`/`expect` im Produktcode, `// SAFETY:` an allen `unsafe`-Blöcken, Clippy sauber (Linux und `x86_64-pc-windows-gnu`). **Kleinigkeiten:** <ul><li>`Entry::config` nimmt jedes Argument, das mit `-c` beginnt (`autostart.rs:324`); beim heutigen Daemon ohne weitere `-c…`-Optionen ist das richtig, aber zerbrechlich.</li><li>„Process settings“ und die `--config`-Hilfezeile stehen als Literale in `pages.rs:286` bzw. `startup.rs:38` statt in `strings.rs`.</li></ul> |
| Dokumentation | 10 % | 8.8 | `settings.md` („Start at sign-in“), `daemon.md`, `installation.md`, README und CHANGELOG beschreiben das Verhalten zutreffend: Run-Schlüssel, `--config` nur für eine andere Datei, Fix, Neulesen beim Öffnen der Seite, „Only on Windows“, HKLM und geplante Aufgabe nicht angezeigt. Die Anker stimmen; `cli.md` ist neu erzeugt. **Abzüge:** <ul><li>Kein Hinweis, den Schalter bei der erhöhten geplanten Aufgabe ausgeschaltet zu lassen (N2).</li><li>Keine Zeile zur Fehlersuche für „Cannot read the sign-in entry“.</li></ul> |

**Rechnung:** 0.35·9.0 + 0.20·8.9 + 0.15·8.6 + 0.10·9.0 + 0.10·8.9 + 0.10·8.8 = 3.150 + 1.780 + 1.290 + 0.900 + 0.890 + 0.880 = **8.890 ≈ 8.9**

## Status der Befunde aus Versuch 4

Die Befunde aus Versuch 4 liegen außerhalb dieses Nachtrags. Ich habe nur geprüft, ob ihre
Behebung und die übernommenen Tests vorhanden und grün sind.

| Befund | Status | Beleg |
|---|---|---|
| P6v4-N1 Merge nach Undo über ein automatisches Neuladen | behoben (laut Commit) | `2b5f5dd`; `tests/review_regressions_4.rs::merge_after_undo_past_an_automatic_reload_keeps_or_lists_their_change` grün |
| P6v4-N2 Suche „gaps“ | behoben (laut Commit) | `494311a`; `ui/search.rs::search_for_gaps_finds_the_gap_sizes` grün |
| P6v4-N3 Rangfolge der Suche | behoben (laut Commit) | `494311a`; `key_search_puts_the_global_setting_first`, `typical_queries_find_the_global_setting_first` grün |
| P6v4-N4 „Add layer“ legt eine ungültige Ebene an | behoben (laut Commit) | `de93c58` (Ebene aus einer Pfadzeile); nicht erneut im GUI geprüft |
| P6v4-N5 Bilddekodierung im UI-Thread | behoben (laut Commit) | `de93c58`; `ui/scene.rs::preview_images_are_decoded_in_the_background_and_scaled_down` grün |

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree auf `fa3da12` (enthält `eb6fbec`), eigenes `target`, am
  Ende gelöscht.
- **Clippy:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-common -p tessera-settings -p
    tessera-cli --all-targets -- -D warnings`: sauber.
- **Tests:** `cargo test -p tessera-common -p tessera-cli -p tessera-settings`, alles grün:
  - `tessera-common`: 16;
  - `tesserac`: 20 + 17 + 5 + 4;
  - `tessera-settings`: 159 Unit-Tests sowie 24 + 20 (3 ignoriert) + 3 + 4 Regressionstests.
- **Eigene Tests** in `review-tests/phase-6-attempt-5.rs`, als `crates/settings/tests/review_p6a5.rs`
  ausgeführt:
  - `ok_unusual_paths_round_trip` (7×14 Pfadpaare, auch über `enable`/`status`);
  - `ok_random_arguments_round_trip` (20 000 Fälle);
  - `ok_config_path_cannot_inject_arguments`;
  - `ok_entries_of_the_cli_and_other_spellings_read_as_on`;
  - `ok_unreadable_entry_is_reported_and_recovers`;
  - **rot:** `bug_long_unc_prefix_is_the_same_path` (N1).
- **CLI unter Linux** (Debug-Build):
  - `tesserac autostart status` ergibt „disabled“, Rückgabe 0;
  - `autostart enable --config /nonexistent.toml` ergibt „does not exist“, 1;
  - `autostart enable` ergibt „autostart is only supported on Windows“, 1;
  - `autostart enable --help` zeigt `-c, --config <CONFIG>`.
- **GUI unter Xvfb** (eigenes Display `:75`, isolierte `TESSERA_CONFIG_HOME`/`DATA_HOME`/
  `MACHINE_HOME`, `--page daemon`): Gruppe *Startup* über *Process settings*, Schalter
  ausgegraut, „Only on Windows.“; die Suche „autostart“ findet „Daemon · page“.
- **Code-Lektüre:**
  - `eb6fbec` vollständig;
  - dazu `process::quote_argument`/`companion_path`, die Argumente des Daemons
    (`daemon/src/main.rs`), `TrayCommand::OpenSettings` (`manager.rs:1224-1230`, übergibt
    `--config`) und den Single-Instance-Pfad (`daemon/src/win/mod.rs:194`).
- **Nicht durchgeführt:**
  - Ausführung unter Windows: Registry, Start durch den Explorer bei der Anmeldung, Reihenfolge
    gegenüber der geplanten Aufgabe;
  - Release-Build.
- **Aufräumen:** temporäre Testdatei entfernt; Anwendung (PID über `xdotool getwindowpid`) und
  Xvfb `:75` über ihre eigenen PIDs beendet; `target` gelöscht.

## Stärken

- **Eine Quelle für CLI und GUI:** Beide schreiben, lesen und vergleichen über dieselben
  Funktionen. Die Abstraktion `RunKey` macht die ganze Logik ohne Windows testbar, auch die
  Fehlerpfade (`fail`, `unavailable`).
- **Ehrlicher Status:** Ein unlesbarer Eintrag ist kein „aus“, und ein Eintrag einer alten
  Installation oder mit einer anderen Datei ist kein „an“. Die Meldung sagt, was abweicht, und
  **Fix** schreibt genau den Eintrag, den der Schalter schreiben würde.
- **Datei und Dokument getrennt:** Der Schalter ist ausdrücklich eine Windows-Einstellung. Undo,
  Verwerfen und Speichern berühren ihn nicht, und er markiert das Dokument nie als geändert.
- **Kompatibilität nach außen:** Fremde Schreibweisen (`-c`, `--config=`, ohne Anführungszeichen,
  `/`, `\\?\`) werden verstanden, die eigene ist eindeutig quotiert.

## Bedienbarkeit

- Die Gruppe ist klar: ein Schalter, eine Hilfezeile, bei einer anderen Datei eine Zeile mit dem
  `--config`, darunter der Status. Fix erscheint nur, wenn es etwas zu reparieren gibt.
- **Kleinigkeiten:**
  - „Tessera is started with --config …“ steht auch bei ausgeschaltetem Schalter da;
    „would be started“ oder „is started … when on“ wäre genauer.
  - Die Suche springt zur Seite, nicht zum Schalter, weil er nicht im Suchindex steht.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P6v5-N1 – Die lange UNC-Form `\\?\UNC\server\share` gilt nicht als derselbe Pfad wie `\\server\share`** — BESTÄTIGT (`bug_long_unc_prefix_is_the_same_path`)
- **Fundstelle:** `crates/common/src/autostart.rs:430-433`. `normalize` entfernt nur das Präfix
  `\\?\`. Aus `\\?\UNC\server\share\…` wird so `unc\server\share\…`, nicht `\\server\share\…`.
- **Folge:** Ein Eintrag einer Installation auf einer Netzwerkfreigabe in der langen Form, von
  Hand oder von einem Werkzeug geschrieben, erscheint als „The entry starts another program“
  mit **Fix**, obwohl er dieselbe Datei startet. Dasselbe gilt für `--config`. Die Doku und der
  Kommentar versprechen „without a `\\?\` prefix“.
- **Fix:** `\\?\UNC\` vor dem Entfernen von `\\?\` durch `\\` ersetzen; meinen Test übernehmen.

**P6v5-N2 – Der Schalter kann neben der erhöhten geplanten Aufgabe einen nicht erhöhten Start auslösen** — VERMUTET (Code und Doku; Reihenfolge bei der Anmeldung nicht unter Windows geprüft)
- **Fundstellen:**
  - `crates/settings/src/ui/startup.rs:21-58`: Der Schalter kennt nur den Run-Schlüssel.
  - `docs/settings.md:467-468`: Die Doku sagt nur „is not shown here“.
  - `docs/installation.md:183-193`: Wer die Aufgabe anlegt, soll vorher
    `tesserac autostart disable` ausführen.
- **Szenario:** Tessera wird über die Aufgabe aus „Running elevated“ erhöht gestartet. In den
  Einstellungen steht der Schalter auf „Off“, und der Benutzer schaltet ihn ein.
- **Folge:** Bei der Anmeldung starten zwei Instanzen. Die zweite beendet sich mit „already
  running“ (`daemon/src/win/mod.rs:194`). Gewinnt der Run-Eintrag, läuft Tessera ohne erhöhte
  Rechte und kann erhöhte Fenster nicht verwalten, ohne dass etwas darauf hinweist.
  Wahrscheinlich startet die Aufgabe meist zuerst; garantiert ist das nicht.
- **Fix:**
  - Mindestens in `settings.md` und in der Hilfezeile sagen: „Wenn Tessera über die erhöhte
    geplante Aufgabe startet, den Schalter aus lassen.“
  - Besser im Hintergrund nach einer Aufgabe `Tessera` suchen und den Schalter dann mit einem
    Hinweis versehen.

**P6v5-N3 – Umgebungsvariablen (`%…%`) im Eintrag** — VERMUTET (nicht unter Windows geprüft)
- **Fundstellen:**
  - `crates/common/src/autostart.rs:187-196`: Gelesen wird mit `RRF_RT_REG_SZ`; expandiert wird
    nur ein `REG_EXPAND_SZ`.
  - `:272-279`: Geschrieben wird `REG_SZ` mit dem Pfad wörtlich.
- **Folge:** Ob der Explorer `%…%` auch in `REG_SZ`-Werten des Run-Schlüssels expandiert, ist
  nicht dokumentiert. In der Praxis wird es oft beobachtet. Trifft es zu, gibt es zwei Fälle:
  - Ein Eintrag eines Skripts mit `%LOCALAPPDATA%\…\tessera.exe` als `REG_SZ` wird unexpandiert
    verglichen und erscheint fälschlich als „another program“.
  - Ein legaler Konfigurationspfad, der zufällig `%NAME%` einer definierten Variablen enthält,
    etwa ein Ordner `%USERNAME%`, startet bei der Anmeldung eine andere Datei, als die Anzeige
    „On“ behauptet.

  Beides ist selten.
- **Fix:** Unter Windows prüfen. Expandiert der Explorer, dann gelesene Einträge vor dem
  Vergleich mit `ExpandEnvironmentStringsW` expandieren und einen Konfigurationspfad mit `%`
  ablehnen oder vor ihm warnen. Andernfalls nichts ändern.

**P6v5-N4 – Der Windows-Test schreibt in den echten Run-Schlüssel und räumt bei einem Fehlschlag nicht auf** — BESTÄTIGT (Code)
- **Fundstelle:** `crates/common/src/autostart.rs:497-513` (`registration_roundtrip`). Der Test
  schreibt `TesseraTest<pid>` in `HKCU\…\Run` und entfernt den Wert erst am Ende.
- **Folge:** Scheitert ein `assert_eq!` oder `unwrap()` dazwischen, bleibt ein echter
  Autostart-Eintrag stehen, etwa `"C:\Program Files\Tessera\tessera.exe" --config "C:\My
  Files\tessera.toml"` oder `"xxxx…"`. Windows führt ihn bei jeder Anmeldung des Entwicklers aus
  und zeigt dann einen Fehler. Betroffen sind Entwickler, die `cargo test` unter Windows
  ausführen; die CI-Runner sind kurzlebig.
- **Fix:**
  - Ein Drop-Guard, der den Wert in jedem Fall entfernt.
  - Oder `RegistryRunKey` mit einem einstellbaren Unterschlüssel, damit der Test unter
    `HKCU\Software\Tessera\Test` statt unter `Run` arbeitet.

## Was für eine höhere Note nötig wäre

1. **N1** beheben und meinen Test übernehmen; den Eigenschaftstest für Quoting und Parser in die
   reguläre Suite aufnehmen.
2. **N2:** Hinweis in Doku und Hilfezeile, besser eine Erkennung der geplanten Aufgabe.
3. **N3** unter Windows klären, **N4** mit einem Drop-Guard oder einem Testschlüssel absichern.
4. **Kleinigkeiten:**
   - `tesserac autostart status` über `autostart::status` mit „enabled (another installation:
     …)“;
   - eine Zeile zur Fehlersuche für „Cannot read the sign-in entry“;
   - den Schalter in den Suchindex aufnehmen;
   - Literale nach `strings.rs` verschieben.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Stärke der Umsetzung gegen die Befunde
  abgewogen und dann gewichtet gemittelt (8.89).
- **Warum hoch:**
  - Der Kern, das Schreiben und Lesen einer Kommandozeile im Run-Schlüssel, ist für alle
    geprüften ungewöhnlichen Pfade und 20 000 Zufallsfälle korrekt und injektionssicher.
  - Der Status ist ehrlich: Lesefehler, alte Installation und andere Datei werden erkannt.
  - CLI und GUI teilen den Code. Die Einbindung in die Anwendung respektiert die Trennung von
    Datei und Windows-Einstellung.
  - Tests, Clippy (beide Ziele) und Doku sind in Ordnung.
- **Warum nicht höher:**
  - Vier niedrige Befunde, davon zwei vermutet, die unter Windows zu klären sind.
  - Kleinere Lücken bei Tests und CLI-Status.
- **Ergebnis:** Kein Befund ist mittel oder höher. Der gewichtete Mittelwert ist 8.9 und liegt
  über der Schwelle von 8.5, also **BESTANDEN**.

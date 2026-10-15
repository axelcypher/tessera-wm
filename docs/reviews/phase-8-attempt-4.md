# Review Phase 8 – Community-Regeln (Versuch 4, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird `7d197cb` („Community rules: coverage names the application, exclude takes it out,
status shows what stays ignored“), zusammengeführt in `2afe2ef` auf `dev`. Die Änderung behebt
die sechs niedrigen Befunde aus `phase-8-attempt-3.md` (P8v3-N1 bis N6). Sie umfasst 24 Dateien
mit +1 952/−197 Zeilen. Geprüfter Stand ist `dev` bei `7eaee1c` (enthält `2afe2ef`; die danach
gemergte Phase 9 ist nicht Gegenstand). Kriterien, Gewichte und Format sind dieselben wie in den
Versuchen 1 bis 3.

Was gut ist:
- **P8v3-N4 ist sauber gelöst.** `RuleSet::decide` entscheidet die Aktion aus der ganzen Liste
  der passenden Regeln. `evaluate` nutzt dieselbe Funktion, die zweite Kopie der Vorrangregeln
  (`deciding_rule`, Kritik aus Versuch 3) ist weg. Mein erschöpfender Test prüft 205 Reihenfolgen
  aus fünf Regelformen: Wird das `ignore` aufgehoben, ist das Ergebnis dasselbe wie ohne
  Community-Schicht, sonst `ignore`. Auch inkrementell (Laufzeitregeln) stimmt es.
- **P8v3-N3 ist für `exe` und `path` behoben.** Negierte und alles treffende Bedingungen zählen
  nicht mehr: Die fünf breiten Regeln aus Versuch 3 heben auf der echten Datei 0 von 168
  `ignore`s auf (vorher 63, 63, 63, 18, 54). Weitere Formen (`regex = "."`, `contains = "."`,
  `ends_with = ".EXE"`, Laufwerksbuchstabe per Regex, `path contains ":"`) halten ebenfalls.
- **P8v3-N2 ist behoben.** `exclude = ["IntelliJ IDEA"]` und `exclude = ["idea64.exe"]` (auch
  mit Leerzeichen und anderer Schreibweise) nehmen die IDE aus allen Community-Regeln, auch aus
  der geteilten Klassenregel; CLion behält seine. Alle 191 Einträge der echten Datei, die eine
  `exe` nennen, nehmen sie beim Ausschluss heraus. Der Updater ersetzt die Schicht auch, wenn
  sich nur die Ausnahmen ändern (Manager-Test am Fenster).
- **P8v3-N1 ist behoben.** `uncovered` steht in IPC, CLI („still ignored“), auf der Seite „App
  rules“, im Regeleditor und im Info-Log. Den Unity-Fall, den der Status nicht vorhersehen kann,
  meldet der Fenster-Manager einmal je Programm und Klasse. Auch Regeln nach `path`, nach
  `exe`-Regex oder in Großschreibung werden gefunden; eine Regel nur für das Hauptfenster wird
  nicht fälschlich gelistet.
- **P8v3-N5 ist behoben.** `overrides` wertet mit allen Community-Regeln aus; Firefox' Bild im
  Bild wird nicht mehr fälschlich gelistet, eine Benutzerregel mit Titel-Regex schon. Für die
  migrierte Datei als eigene Regeln listete die alte Fassung 39 Überschreibungen, die es nicht
  gibt; jetzt 0, und das ist richtig (die eigenen Kopien der `ignore`s gewinnen).
- **P8v3-N6 ist behoben** (eigene Messung, Release): `overridden_by` für die migrierte Datei
  387–426 ms → 13–18 ms, für 100 Platzierungen 55–61 ms → 1.6–1.9 ms. Das Wachstum ist jetzt
  etwa linear (1 472 Regeln: 94 ms). Der Startpfad (Kompilieren der Datei plus `overrides`)
  kostet mit der migrierten Datei etwa 25–35 ms. Die Auswertung je Fenster ist nicht langsamer,
  das Kompilieren eigener Regeln auch nicht messbar.
- **Die übernommenen Reviewer-Tests sind nicht aufgeweicht.** Der Rumpf aller `bug_*`-Tests ist
  unverändert; hinzugekommen sind schärfere Prüfungen (`uncovered`, `lifted == 0`) und
  Messungen.

Was offen bleibt, alles **niedrig**:
- P8v4-N1: Negierte Klassen- oder Titelbedingungen zählen immer als Abdeckung, auch wenn jedes
  Fenster sie erfüllt (`class != ""`, `class != "Shell_TrayWnd"`, `title != ""`). Eine globale
  Stilregel hebt damit wie in P8v3-N3 54 bzw. 18 von 168 `ignore`s auf; die Doku sagt das
  Gegenteil.
- P8v4-N2: Die Probe kennt nur `C:\Program Files` und `AppData\Local`. Eine Ordnerbedingung für
  andere übliche Orte gilt als „nennt die Anwendung“: `path starts_with "D:\"` hebt für dort
  installierte Programme alle 63 Ganz-Anwendungs-`ignore`s auf.
- P8v4-N3: `exclude` eines Eintrags nimmt jede `exe` heraus, die er nennt, auch einen geteilten
  Host-Prozess. `exclude = ["MaxxAudioPro"]` nimmt `ApplicationFrameHost.exe` und damit alle
  Store-Apps aus den Community-Regeln; der Rechner wird nicht mehr ignoriert.

Ohne Befund sind:
- `cargo fmt --all -- --check`;
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`;
- 1 079 Tests der fünf betroffenen Crates (0 fehlgeschlagen, 8 ignoriert), mit `REVIEW_ASC`
  gegen eine lokale Kopie der echten Datei;
- der Property-Test der Schichten mit 20 000 Fällen und die Simulations-Property-Tests des
  Daemons mit 400 Fällen.

Rechnerisch ergibt sich 8.92 ≈ **8.9**. Die Phase bleibt bestanden.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | `decide` ist richtig und unabhängig von der Reihenfolge (205 Reihenfolgen, inkrementell gleich). `exe`/`path`-Abdeckung hält gegen alle geprüften breiten Formen; `exclude` wirkt auch gegen geteilte Klassenregeln; `overrides` stimmt mit der Auswertung des Fenster-Managers überein. Keine Regression im Fensterverhalten (Simulation, Manager-Tests). Abzug: negierte Klassen-/Titelbedingungen, die jedes Fenster erfüllt, zählen weiter als Abdeckung (N1, derselbe Effekt wie P8v3-N3 für `class`/`title`); die Probe kennt nur zwei Ordner (N2); `exclude` trifft Host-Prozesse (N3). |
| Feature-Vollständigkeit | 20 % | 9.1 | Alle sechs Befunde sind angegangen. Sichtbarkeit ist jetzt vollständig: Status, CLI, Seite, Regeleditor, Log beim Start und beim Auftauchen eines Fensters. `exclude` ist ein echter Ausweg. Laufzeitregeln fehlen im Status, das ist dokumentiert. |
| Testqualität & Abdeckung | 15 % | 8.9 | Der Property-Test hat jetzt breite und negierte Bedingungen und das neue Verhalten ohne Reihenfolge-Abhängigkeit; je Befund gibt es Unit-, Konfig- und Manager-Tests am Fenster (auch: Schicht wird bei nur geänderten Ausnahmen ersetzt; Log einmal je Programm/Klasse); die Reviewer-Tests sind unverändert übernommen und verschärft. Lücken: Das Orakel bildet „negierte Klasse deckt immer ab“ nach (N1 ungeprüft); breite Pfade werden nur mit `C:`-Pfaden getestet (N2); die Messungen haben keine Schranke, eine Laufzeit-Regression von `overrides` fiele nicht auf. |
| Performance / geringe Last | 10 % | 9.2 | `overrides` ist etwa 25-mal schneller und wächst linear; Start mit migrierter Datei ≈ 25–35 ms statt ≈ 400 ms. Je Fenster unverändert (5–8 µs ohne eigene Regeln, 12–20 µs mit 736 Regeln, vorher wie nachher im Rauschen). `decide` mit Details 0.26 µs. Kompilieren eigener Regeln: Die Probe kostet nicht messbar (Migration 9–11 ms, 200 Regex-Regeln 300 ms, beides wie vorher). |
| Codequalität | 10 % | 8.6 | Gut: `Decision`/`decide` als einzige Quelle der Vorrangregeln, Abdeckung als Bitmaske im kompilierten Regelwerk, `matches_once` ohne dauerhaften Regex-Cache, `set_exempt` klein und sortiert. Abzüge: `Compiled::overrides` ist eine Funktion von etwa 120 Zeilen mit mehreren eigenen Heuristiken (`for_app`, `names`, `wins_for_siblings`, `consistent`); `Rule::covers` ist öffentlich und kompiliert bei jedem Aufruf beide Regeln (verborgene Kosten, im Produktcode nur noch in Tests genutzt); die Probe-Werte sind fest verdrahtet. |
| Dokumentation | 10 % | 8.7 | Ausführlich und ehrlich: Probe-Verfahren, Reihenfolge, `exclude` mit geteilten Klassen, `uncovered`, Grenzen von `overrides` (Laufzeitregeln, Regex). CHANGELOG-Zahlen stimmen. Ungenau: „except one that every window satisfies“ gilt nicht für Negationen (N1); „in the usual installation folders“ sind zwei Ordner (N2); die Wirkung von `exclude` auf Host-Prozesse fehlt (N3). |

Gewichtet: 0.35·8.9 + 0.20·9.1 + 0.15·8.9 + 0.10·9.2 + 0.10·8.6 + 0.10·8.7 = 3.115 + 1.820 + 1.335 + 0.920 + 0.860 + 0.870 = **8.92 ≈ 8.9**

## Prüfung der Projektangaben (`7d197cb`)
| Angabe | Ergebnis | Beleg |
|---|---|---|
| N3: Nur eingrenzende `exe`/`path`-Bedingungen zählen; Probe mit zwei erfundenen Programmen; breite Regeln heben 0 von 168 `ignore`s auf (vorher 63) | **stimmt für `exe`/`path` in `C:\Program Files` und `AppData\Local`.** Fünf Formen aus Versuch 3 und zehn weitere: 0 aufgehoben. **Nicht** für negierte Klassen/Titel, die jedes Fenster erfüllt (54 bzw. 18, P8v4-N1), und für Ordner außerhalb der Probe (63 bei `D:\`, P8v4-N2). | `crates/core/src/rules.rs:505-516`, `617-631`; `review_p8a3.rs` (`probe_broad_rules_on_the_real_file`); eigene Tests `ok_broad_exe_and_path_conditions_do_not_name_the_application`, `probe_negated_catch_all_rules_on_the_real_file`, `probe_broad_folders_outside_the_probe_folders` |
| N4: `RuleSet::decide`, Aufhebung über alle passenden eigenen Regeln, danach eigene Aktionen in Reihenfolge, auch für Laufzeitregeln | **stimmt** | `rules.rs:1201-1250`, `evaluate_from` `1183`; eigener Test `ok_lifting_is_independent_of_the_order` (205 Reihenfolgen, Vergleich mit der Auswertung ohne Community-Schicht); Projekttest `lifting_a_base_ignore_does_not_depend_on_the_order_of_your_rules` (inkrementell) |
| N2: `exclude` nimmt eine Anwendung ganz heraus (`RuleLayer::set_exempt`), auch gegen geteilte Klassenregeln; Updater ersetzt die Schicht auch bei geänderten Ausnahmen | **stimmt.** Nebenwirkung bei Host-Prozessen (P8v4-N3). | `rules.rs:891-910`, `1137-1138` (Start der Auswertung); `crates/config/src/community.rs:247-259`, `351-354`; `crates/daemon/src/community.rs:522-523`; Tests `exclude_takes_the_application_out_of_all_community_rules`, `an_exclude_that_only_exempts_a_program_applies`, eigener `ok_exclude_takes_the_application_out` (auch echte Datei: 191/191) |
| N1: Statusfeld `uncovered` (CLI „still ignored“, Seite „App rules“, Info-Log); Log beim Auftauchen von Fenstern für nicht vorhersehbare Fälle | **stimmt** | `community.rs:681-800`; `crates/cli/src/format.rs:180-192`; `crates/settings/src/ui/rules_page.rs` (Status, Liste, Editor); `crates/daemon/src/manager.rs:1534-1544`; `crates/core/src/wm/mod.rs:1146-1177`, `1197-1199`; eigener Test `ok_uncovered_for_other_spellings_of_the_application`; Projekttest `a_window_kept_ignored_by_a_community_rule_is_noted` |
| N5: `overridden` mit allen Community-Regeln, Regex-Beispielwerte über `regex-syntax`, Laufzeitregeln als fehlend dokumentiert | **stimmt** | `community.rs:502-560` (`regex_example`), `563-580` (`consistent`), `807-841` (`wins_for_siblings`); `docs/configuration.md:734-743`; `bug_overridden_lists_an_ignore_another_community_ignore_keeps` und `bug_overridden_misses_a_user_rule_with_a_title_regex` bestehen; migrierte Datei: 39 falsche Einträge → 0 |
| N6: `overridden_by` 300–600 ms → ≈ 12 ms (Release, 468 Regeln), Auswertung je Fenster nicht langsamer | **stimmt** (468 Regeln: 12.4 ms; migrierte Datei 13–18 ms gegen 387–426 ms vorher; je Fenster im Rauschen gleich) | eigene Vorher/Nachher-Messung (`review-tests/phase-8-attempt-4-measure.rs`, beide Stände mit derselben Datei); `review_p8a3.rs` (`measure_overridden_cost`, `measure_evaluation_cost`) |
| Reviewer-Tests übernommen als `crates/daemon/tests/review_p8a3.rs`, Abweichungen im Dateikopf | **stimmt, nichts aufgeweicht.** Der Rumpf aller `bug_*`- und `ok_*`-Tests ist gleich; dazu kommen zwei Prüfungen (`uncovered` gelistet, breite Regeln heben 0 auf) und Messungen. Die Messungen geben nur Zahlen aus. | `diff review-tests/phase-8-attempt-3.rs crates/daemon/tests/review_p8a3.rs` |

## Bewertung der Semantik
**`decide`.** Das dokumentierte Verhalten ist: Ein eigenes `ignore` gewinnt; ohne Community-`ignore`
ersetzt eine eigene Aktion die der Community; ein Community-`ignore` fällt, wenn irgendeine
passende eigene Regel, die Verwaltung will, alle passenden Community-`ignore`s abdeckt, und dann
gelten die eigenen Aktionen wie ohne Community. Genau das tut `decision` (`rules.rs:1206-1250`).
Bemerkenswert und dokumentiert: Ist das `ignore` aufgehoben, gilt auch die Aktion einer Regel,
die es selbst nicht abdeckt (`exe = "photoshop.exe", action = "tile"` zusammen mit einer
abdeckenden Platzierung kachelt den Dialog). Das ist die Folge des Fixes für N4 und konsistent.
Unverändert gegenüber Versuch 3: Eine Community-Aktion (z. B. `float`) neben dem aufgehobenen
`ignore` gilt nicht; die Heuristik entscheidet.

**Probe.** Für `exe` ist die Heuristik gut: Ein Programmname, den zwei erfundene Namen nicht
beide erfüllen, ist in der Praxis ein Name. Für `path` hängt sie an den zwei Ordnern
`C:\Program Files` und `C:\Users\Public\AppData\Local` (P8v4-N2). Groß/Klein: Die Probe-Werte
sind klein geschrieben; eine `case_sensitive`-Bedingung wie `ends_with = ".EXE"` gilt deshalb als
Name und trifft nur Programme mit großgeschriebener Endung (Office). Das ist ein Randfall ohne
eigenen Befund. UNC-Pfade (`\\server\share\…`) gelten als Name eines Programms (Teil von N2).

**Negierte Klassen.** Gewollt ist `exe = "idea64.exe", class != "SunAwtFrame"` (alle Fenster der
IDE außer dem Hauptfenster). Ohne Programmbedingung ist eine negierte Klasse aber fast immer eine
Regel für alle Fenster, und eine Regel braucht mindestens eine Bedingung. Wer „keine Rahmen
außer für die Taskleiste“ schreibt, hebt alle 54 reinen Klassen-`ignore`s auf (P8v4-N1).

**`exclude` und bestehende Konfigurationen.** Die Bedeutung wird weiter: Früher fielen nur die
Regeln des Eintrags bzw. die auf die `exe` beschränkten Regeln weg, jetzt bleibt die `exe` von
allen Community-Regeln unberührt. Für die JetBrains-IDEs ist das der richtige Ausweg. Für
bestehende `exclude`-Listen bedeutet es: Auch fremde Klassen- und Titelregeln gelten für das
Programm nicht mehr, z. B. das `#32770`-`ignore` („Microsoft Active Accessibility“) für den
Ausführen-Dialog des Explorers, wenn „Windows Explorer“ ausgeschlossen ist. Das steht so im
CHANGELOG und in der Doku. Nicht bedacht ist der Host-Prozess (P8v4-N3). Eine Migration von
komorebi ist nicht betroffen (`tesserac migrate` schreibt kein `exclude`).

## Status der Befunde aus Versuch 3
| Befund | Status | Beleg |
|---|---|---|
| **P8v3-N1**: Nicht aufgehobene schmale `ignore`s sind unsichtbar | **behoben** | `uncovered` in Status/IPC, CLI, Seite, Regeleditor, Info-Log; Log beim Auftauchen (Unity). Eigener Test: Pfad-, Regex- und Großschreibungs-Regeln werden gelistet, die Hauptfenster-Regel nicht. 100 Platzierungen auf der echten Datei: 19 Einträge. |
| **P8v3-N2**: `exclude` hilft bei geteilten Klassenregeln nicht | **behoben** | `RuleLayer::set_exempt`; JetBrains-Fall auf der echten Datei bestanden. Neue Nebenwirkung: P8v4-N3. |
| **P8v3-N3**: Negiertes oder alles treffendes `exe`/`path` zählt als Abdeckung | **weitgehend behoben** | Für `exe`/`path` behoben (0 von 168). Offen: negierte Klassen-/Titelbedingungen, die jedes Fenster erfüllt (der in N3 genannte Fall „ähnlich bei anderen Feldern“, jetzt über Negation statt `.*`), und breite Ordner außerhalb der Probe: P8v4-N1, N2. |
| **P8v3-N4**: Reihenfolge eigener Regeln entscheidet | **behoben** | `decide`; 205 Reihenfolgen geprüft. |
| **P8v3-N5**: Restfehler in `overridden` | **behoben** | (a) und (b) behoben und getestet, (c) dokumentiert (`docs/configuration.md:742-743`). |
| **P8v3-N6**: `overridden_by` quadratisch, auf dem Startpfad | **behoben** | ≈ 25-mal schneller, linear; Startpfad mit migrierter Datei ≈ 25–35 ms. Liegt weiter vor `initial_tx`, ist dort aber unkritisch. |
| Zugegeben aus Versuch 2/3 (WinHTTP nicht unter Windows ausgeführt, Simulation ohne Community-Schicht, Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend) | **unverändert** | — |

## Messwerte
Alle Werte Release, auf dem laufenden Arbeitsrechner (Rauschen etwa ±20 %), echte Datei vom
15.10.2026 (226 Einträge, 368 Regeln, 168 `ignore`s). „Vorher“ ist `7d197cb^` (`06d604a`, enthält
die Korrekturen aus Versuch 3), „nachher“ `7d197cb`; dieselbe Testdatei, abwechselnd je zweimal.

| Messung | vorher | nachher |
|---|---|---|
| `overridden_by`, 100 Platzierungen | 55–61 ms | 1.6–1.9 ms |
| `overridden_by`, migrierte Datei (368 eigene Regeln) | 387–426 ms (39 falsche Einträge) | 13–18 ms (0) |
| `overrides`, 468 / 736 / 1 472 eigene Regeln | – | 12 / 49 / 94 ms |
| Kompilieren der Community-Datei | 9–15 ms | 9–20 ms |
| Kompilieren eigener Regeln: migrierte Datei / 200 Regeln mit Titel-Regex | 7–10 ms / 224–314 ms | 9–11 ms / 275–331 ms |
| Auswertung je Fenster, ohne eigene Regeln | 5.5–9.6 µs | 5.2–8.0 µs |
| Auswertung je Fenster, 20 Platzierungen | 6.4–10.5 µs | 5.8–10.3 µs |
| Auswertung je Fenster, migrierte Datei (736 Regeln) | 15–23 µs | 12–21 µs |
| `decide` mit Details (IDE-Dialog, 12 Treffer) | – | 0.26 µs |

Startpfad mit migrierter Datei als eigenen Regeln: Kompilieren der Datei (≈ 10–15 ms) plus
`overrides` (≈ 13–18 ms) im Updater-Thread vor der ersten Schicht; die 500 ms des Starts werden
nicht mehr annähernd erreicht.

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `7eaee1c` (`dev`, enthält `2afe2ef` mit `7d197cb`). Für die
  Vorher-Messung vorübergehend `06d604a` (`7d197cb^`) ausgecheckt und wieder zurück.
- **Lints:**
  - `cargo fmt --all -- --check` → sauber;
  - `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` → Exit 0;
  - die eigenen Testdateien: rustfmt sauber, clippy (1.97.0) sauber.
- **Tests** (Debug, `REVIEW_ASC` auf eine lokale Kopie der echten Datei):
  - `cargo test -p tessera-core -p tessera-config -p tessera-daemon -p tessera-cli` →
    **851 bestanden**, 0 fehlgeschlagen, 8 ignoriert;
  - `cargo test -p tessera-settings -- --skip not_running_is_detected_quickly --skip
    jobs_produce_events_and_wake_the_ui --skip dropping_the_worker_completes_the_save_in_progress`
    → **228 bestanden**, 0 fehlgeschlagen (3 ausgefiltert, sie sprechen die echten Pipes an).
- **Property-Tests:**
  - `PROPTEST_CASES=20000 cargo test -p tessera-core --release layered_rules_with_coverage`
    → bestanden;
  - `PROPTEST_CASES=400 cargo test -p tessera-daemon --release random_desktop_sessions`
    → 2 bestanden.
- **Release mit echter Datei:** `review_p8a2.rs` (6 bestanden), `review_p8a3.rs` (10 bestanden,
  Zahlen siehe oben).
- **Echte Datei:** lokale Kopie im Scratchpad (`applications.json`, SHA-256 `35d12503…bb0f`),
  einmal heruntergeladen; kein Test lädt etwas herunter. Ausgewertet: Nur `ApplicationFrameHost.exe`
  wird von zwei Einträgen genannt (`ApplicationFrameHost`, `MaxxAudioPro`); 73 `ignore`s ohne
  `exe`/`path`.
- **Eigene Tests:**
  - `review-tests/phase-8-attempt-4.rs` (für den Lauf `crates/daemon/tests/review_p8a4.rs`),
    nur öffentliche Schnittstellen. **9 Tests:**
    - 4 `ok_*` bestehen (breite `exe`/`path`-Formen, `exclude` samt echter Datei 191/191,
      `uncovered` für andere Schreibweisen, Reihenfolge-Unabhängigkeit);
    - 2 `bug_*` schlagen erwartungsgemäß fehl (P8v4-N1, P8v4-N3);
    - `probe_broad_folders_outside_the_probe_folders`, `probe_negated_catch_all_rules_on_the_real_file`
      und `measure_decide_and_start` geben Zahlen aus.
  - `review-tests/phase-8-attempt-4-measure.rs` (für den Lauf
    `crates/daemon/tests/review_p8a4_measure.rs`): Vorher/Nachher-Messung, nur Schnittstellen,
    die es in beiden Ständen gibt.
- **Code gelesen:**
  - `rules.rs` (Probe, `covers`, `decide`, `evaluate_from`, `set_exempt`, Orakel);
  - `config/src/community.rs` (`exempt_executables`, `overrides`, `regex_example`,
    `consistent`, `wins_for_siblings`);
  - `core/src/wm/mod.rs` (`note_kept_ignored`, `try_manage`);
  - `daemon/src/community.rs` (`prepare`), `daemon/src/manager.rs` (Log, Status);
  - CLI-Format, Seite „App rules“, Regeleditor, Doku, CHANGELOG, Schema.
- **Aufräumen:** Produktcode unverändert, temporäre Testdateien entfernt, Target-Verzeichnis
  gelöscht.

## Stärken
- **Eine Entscheidung für alles:** Auswertung, Status, Log und Regeleditor beruhen auf
  `RuleSet::decide`. Was die CLI als „still ignored“ meldet, ist genau das, was der
  Fenster-Manager tut.
- **Abdeckung im kompilierten Regelwerk:** `looks_at`/`narrows` als Bitmasken, einmal beim
  Kompilieren bestimmt; die Prüfung je Fenster bleibt eine Bitoperation.
- **`exclude` wirkt jetzt so, wie man es erwartet**, und der Updater erkennt auch reine
  Ausnahmeänderungen.
- **`overrides` ist schnell und richtiger als vorher:** vorgefiltert nach Programm, Entscheidungen
  je gebautem Fenster gecacht, ausgewertet mit allen Community-Regeln.
- **Gute Tests je Befund**, auch am simulierten Desktop, und unverändert übernommene
  Reviewer-Tests.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P8v4-N1 – Negierte Klassen- oder Titelbedingungen zählen immer als Abdeckung, auch für alle Fenster**
- Fundstelle: `crates/core/src/rules.rs:630`
  (`Field::Class | Field::Title => patterns.iter().any(|p| p.negate) || !every_program`);
  Doku `docs/configuration.md:683-685`, CHANGELOG `115-119`.
- **BESTÄTIGT** (`bug_a_negated_catch_all_class_or_title_lifts_class_ignores`,
  `probe_negated_catch_all_rules_on_the_real_file`):
  - `class != ""` (jedes Fenster hat eine Klasse) mit `border = false` hebt **54 von 168**
    Community-`ignore`s der echten Datei auf: die Dialoge aller neun JetBrains-IDEs, alle
    `#32770`-Dialoge („Microsoft Active Accessibility“), Ableton-, Photoshop-, Premiere-Fenster …;
  - `class != "Shell_TrayWnd"` (Rahmen aus außer für die Taskleiste) ebenso 54;
  - `title != ""` mit `titlebar = false` hebt **18** auf (Rechner, Teams-Benachrichtigung, Bild
    im Bild von Arc …);
  - `class ~ ".*"`, der Fall aus P8v3-N3, hebt jetzt 0 auf.
- Das sind dieselben Zahlen wie in P8v3-N3 für `.*`. Eine Regel braucht mindestens eine
  Bedingung; für eine globale Stilregel ist eine negierte Bedingung naheliegend.
- Die Doku sagt „any condition counts, a negated one included …, except one that every window
  satisfies (`regex = ".*"`)“. `class != ""` erfüllt jedes Fenster und zählt trotzdem.
- Fix: Eine negierte Klassen- oder Titelbedingung nur zusammen mit einer Bedingung zählen, die
  die Anwendung nennt (der gewollte Fall `exe = "idea64.exe", class != "SunAwtFrame"`); oder
  zusätzlich prüfen, ob die negierte Bedingung beide Probe-Werte annimmt *und* die Regel kein
  Programm nennt. Oder den Fall dokumentieren.

**P8v4-N2 – Die Probe kennt nur zwei Ordner; breite Ordnerbedingungen gelten als Programmname**
- Fundstelle: `crates/core/src/rules.rs:505-516` (`probes`: `C:\Program Files\…` und
  `C:\Users\Public\AppData\Local\…`); Doku `docs/configuration.md:679-681` („two made-up
  programs in the usual installation folders“).
- **BESTÄTIGT** (`probe_broad_folders_outside_the_probe_folders`, `probe_negated_catch_all_rules_on_the_real_file`):
  - Eine Stilregel mit `path contains …` hebt Zooms Ganz-Anwendungs-`ignore` auf, wenn Zoom dort
    liegt, für alle sechs geprüften Orte: `C:\Program Files (x86)\`, `\AppData\Roaming\`
    (Zooms Standardort), `\AppData\Local\Programs\`, `\WindowsApps\`, `D:\` und `\\` (Netzfreigabe).
  - Auf der echten Datei: `path starts_with "D:\"` mit `border = false` hebt für Programme auf
    `D:` **alle 63** Ganz-Anwendungs-`ignore`s auf, also wieder den Effekt von P8v3-N3.
- Häufigkeit gering: Ordnerweite Stilregeln sind selten, und die Wirkung beschränkt sich auf
  Programme in diesem Ordner. Man kann argumentieren, ein Ordner „nenne“ eine Gruppe von
  Programmen; die Doku verspricht aber, dass alles treffende Bedingungen in den üblichen Ordnern
  nicht zählen.
- Fix: weitere Probe-Pfade (`Program Files (x86)`, `AppData\Roaming`, `AppData\Local\Programs`,
  `WindowsApps`, ein anderes Laufwerk, ein UNC-Pfad) oder eine `path`-Bedingung nur dann als
  Name zählen, wenn sie den Dateinamen oder einen Ordner unterhalb der bekannten Wurzeln
  einschränkt; mindestens die Grenze in der Doku nennen.

**P8v4-N3 – `exclude` eines Eintrags nimmt geteilte Host-Prozesse ganz heraus**
- Fundstelle: `crates/config/src/community.rs:247-259` (`exempt_executables`: jede
  `exe`-Gleichheit in jeder Regel des Eintrags), `261-275` (`rule_executables`); Doku
  `docs/configuration.md:707-712`, CHANGELOG `123-126`.
- **BESTÄTIGT** (`bug_excluding_an_app_of_a_host_process_exempts_every_app_of_it`, auch auf der
  echten Datei):
  - Der Eintrag „MaxxAudioPro“ ignoriert `exe = "ApplicationFrameHost.exe"` **und**
    `title = "MaxxAudioPro"`. Wer die App verwalten will, folgt der Doku:
    `exclude = ["MaxxAudioPro"]`.
  - Ergebnis: `exempt = ["applicationframehost.exe"]`. **Alle Store-Apps** fallen aus den
    Community-Regeln: Das `ignore` des Rechners (`title = "Calculator"`) gilt nicht mehr
    (`Some(Ignore)` → `None`), ebenso die Optionen des Eintrags „ApplicationFrameHost“.
- In der echten Datei ist das der einzige von zwei Einträgen genannte Prozess. Dieselbe Gefahr
  besteht für jeden künftigen Eintrag, der eine App über einen Host-Prozess (`javaw.exe`,
  `ApplicationFrameHost.exe`, `msedgewebview2.exe`) mit Titel oder Klasse beschreibt.
- Fix: Nur `exe`s herausnehmen, die der Eintrag als ganze Anwendung nennt (eine Regel nur mit
  `exe`), oder keine, die ein anderer, nicht ausgeschlossener Eintrag ebenfalls nennt; sonst
  nur die Regeln des Eintrags weglassen und im Status darauf hinweisen. Dazu ein Satz in der Doku.

## Priorisierte Fix-Liste
1. **P8v4-N1:** Negierte Klassen-/Titelbedingungen nur mit programmnennender Bedingung als
   Abdeckung zählen, oder die Doku („except one that every window satisfies“) korrigieren; Fall
   ins Orakel des Property-Tests aufnehmen.
2. **P8v4-N3:** `exclude` nicht auf Host-Prozesse ausdehnen, die der Eintrag nur zusammen mit
   Titel oder Klasse nennt.
3. **P8v4-N2:** Probe-Pfade erweitern (x86, Roaming, Programs, WindowsApps, anderes Laufwerk,
   UNC) oder die Grenze dokumentieren.
4. Optional: eine Laufzeitschranke für `overrides` mit einigen hundert Regeln als Test, damit die
   Verbesserung aus N6 erhalten bleibt.

## Begründung der Note
Der Versuch behebt alle sechs Befunde aus Versuch 3 an der richtigen Stelle:
- eine einzige Entscheidungsfunktion statt nachgebauter Vorrangregeln (N4, und damit auch die
  Codekritik aus Versuch 3);
- Sichtbarkeit auf allen Wegen, einschließlich des Logs für nicht vorhersehbare Fälle (N1);
- ein `exclude`, das bei geteilten Klassenregeln wirkt (N2);
- `overrides` richtig und etwa 25-mal schneller (N5, N6);
- für `exe`/`path` eine Abdeckungsregel, die breite Bedingungen erkennt (N3).

Die Tests sind gründlich, die übernommenen Reviewer-Tests unverändert, Lints und alle 1 079 Tests
sauber, und das Fensterverhalten zeigt keine Regression.

Gegen eine höhere Note stehen drei niedrige Befunde, zwei davon Reste von P8v3-N3: negierte
Klassen- und Titelbedingungen, die alles treffen (N1), Ordner außerhalb der Probe (N2), und
eine zu weite Wirkung von `exclude` bei Host-Prozessen (N3). Keiner verfälscht den Normalfall.

Rechnerisch ergibt sich **8.92 ≈ 8.9**, über der Schwelle von 8.5. Die Phase bleibt bestanden.

## Was offen bleibt
- P8v4-N1 bis N3 (niedrig, siehe oben).
- Laufzeitregeln fehlen in `overridden`/`uncovered` (dokumentiert).
- Zugegeben aus früheren Versuchen: WinHTTP nicht unter Windows ausgeführt, Simulation ohne
  Community-Schicht, Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend.
- Prüfung am echten Desktop: Info-Log beim Auftauchen eines dauerhaft ignorierten Fensters und
  die Warnfarbe auf der Seite „App rules“ sind nur in Tests gesehen.

# Review Phase 8 – Community-Regeln (Versuch 3)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird `682d9c1` („Community rules: a community ignore gives way only to rules that cover
it“), zusammengeführt in `c3edfdf` auf `dev`. Die Änderung behebt die Befunde aus
`phase-8-attempt-2.md`: P8v2-M1 sowie P8v2-N1 bis N3. Sie umfasst 10 Dateien mit +1 036/−55
Zeilen. Kriterien, Gewichte und Format sind dieselben wie in Versuch 2.

Was gut ist:
- **P8v2-M1 ist behoben**, und zwar an der richtigen Stelle. `Rule::covers` ist eine kleine,
  syntaktische und gut erklärbare Regel. `evaluate_from` wendet sie einheitlich an: auf
  ausdrückliche Aktionen, `geometry`/`sticky` und Eigenschaften, die Verwaltung voraussetzen.
  Passen mehrere Community-`ignore`s, muss die Regel alle abdecken.
- **Die Zahlen des Projekts zur echten Datei stimmen** (eigener Lauf, Stand 15.10.2026):
  - Von 69 schmalen `ignore`s mit bekannter `exe` hebt eine Platzierung nach `exe` keines mehr
    auf (vorher 69).
  - Alle 63 `ignore`s ganzer Anwendungen werden aufgehoben und stehen in `overridden`.
  - Neun JetBrains-IDEs und Photoshop behalten alle ihre Dialog-`ignore`s.
- **Die Verhaltensänderung ist bestätigt.** Mit `exe = "idea64.exe", action = "tile"` (auch mit
  `"manage"` oder `"float"`) bleiben `SunAwtDialog`-Fenster ignoriert, das Hauptfenster folgt
  der Regel.
- **Die Randfälle verhalten sich wie dokumentiert:**
  - Negierte und Regex-Bedingungen zählen als Abdeckung.
  - Ein `path` deckt `exe` ab, umgekehrt nicht.
  - Abdeckung gilt je Regel, nicht für mehrere Benutzerregeln zusammen.
  - Ein `ignore` des Benutzers oder der Policy gewinnt immer.
  - Maschinen- und Policy-Regeln liegen in derselben oberen Schicht und folgen derselben Regel.
- **P8v2-N1 bis N3 sind behoben:**
  - `overridden` bewertet jetzt Paare aus Community-Regel und Benutzerregel mit
    `RuleSet::evaluate`.
  - `enabled = false` bietet die ignorierten Fenster erneut an.
  - Eine Schicht, die beim Abschalten noch unterwegs ist, wird verworfen.
- **Die Tests sind gut:** ein Property-Test der Schichtenregel mit unabhängigem Orakel
  (2 000 Fälle, auch inkrementell), meine Tests aus Versuch 2 übernommen und verschärft,
  Manager-Tests prüfen jetzt die Fenster.

Was offen bleibt, alles **niedrig**:
- P8v3-N1: Nicht aufgehobene schmale `ignore`s sind unsichtbar. `overridden`, CLI und der
  Regeltester der Einstellungen zeigen nicht, dass eine Regel für eine Anwendung deren Dialoge
  (oder bei Unity sogar das Hauptfenster) nicht erfasst.
- P8v3-N2: Der dokumentierte Ausweg „add the entry to `exclude`“ hilft bei den JetBrains-IDEs
  nicht.
- P8v3-N3: Ein negiertes oder alles treffendes `exe` zählt als Abdeckung. Eine breite Stilregel
  hebt damit alle 63 Ganz-Anwendungs-`ignore`s auf.
- P8v3-N4: Die Reihenfolge der eigenen Regeln entscheidet, ob eine nicht abdeckende Aktion gilt.
- P8v3-N5: Restfehler in `overridden`: ein falscher Treffer bei mehreren passenden `ignore`s,
  Benutzer-Regex wird nicht erkannt, Laufzeitregeln fehlen.
- P8v3-N6: `overridden_by` wächst quadratisch mit der Zahl der Benutzerregeln und liegt auf dem
  Startpfad.

Ohne Befund sind:
- `cargo clippy --workspace --all-targets -- -D warnings`;
- clippy für `x86_64-pc-windows-gnu`;
- `cargo fmt --check`;
- 1 008 Tests der sechs Crates (0 fehlgeschlagen, 11 ignoriert), mit `REVIEW_ASC` gegen die
  echte Datei;
- die Simulations-Property-Tests des Daemons mit 400 Fällen.

Rechnerisch ergibt sich 8.73 ≈ **8.7**. Die Phase ist bestanden, und die Bedingung aus Versuch 2
(P8v2-M1 vor dem Release beheben) ist erfüllt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | P8v2-M1 ist sauber gelöst: `covers` wird für alle passenden Community-`ignore`s geprüft, gilt für Aktionen, Geometrie und Darstellung gleich, und ein eigenes `ignore` gewinnt weiter. Auf der echten Datei bestätigt (69 → 0, 63/63). Mein Orakel und das neue des Projekts stimmen mit der Implementierung überein, auch beim inkrementellen Anhängen. N2 und N3 sind behoben und am Fenster getestet. Abzug: Die Reihenfolge eigener Regeln ändert das Ergebnis (N4). Negierte oder alles treffende `exe`-Bedingungen heben alle Ganz-Anwendungs-`ignore`s auf (N3). Dazu kleine Fehlanzeigen in `overridden` (N5). |
| Feature-Vollständigkeit | 20 % | 8.9 | Alles Geforderte ist da: die Abdeckungsregel für alle Formen von „your rules win“, `overridden` über die echte Auswertung, Abschalten mit erneutem Anbieten, Verwerfen veralteter Schichten. Abzug: Wer eine Anwendung ausdrücklich kacheln will, erfährt nirgends, dass schmale Community-`ignore`s weiter greifen (N1). Der dokumentierte Ausweg über `exclude` wirkt bei geteilten Klassen-Regeln nicht (N2). |
| Testqualität & Abdeckung | 15 % | 8.8 | Stark: `covers_compares_the_properties_rules_look_at`, `configured_rules_lift_only_the_base_ignores_they_cover` mit allen Formen, der Property-Test `layered_rules_with_coverage_follow_the_oracle` (2 000 Fälle, Orakel unabhängig von `covers`), meine Tests übernommen und verschärft (echte Datei: 0 schmale aufgehoben, 63/63 ganze aufgehoben und gelistet), Manager-Tests mit Fenstern für N2/N3. Lücken: Das Orakel bildet die Reihenfolge-Abhängigkeit (N4) bewusst nach, prüft sie also nicht. Breite negierte Bedingungen, mehrere passende `ignore`s in `overridden` und die Laufzeit von `overridden_by` bei vielen Regeln sind nicht getestet. |
| Performance / geringe Last | 10 % | 8.3 | Die Auswertung je Fenster bleibt unverändert billig (5.7 µs, echte Datei, Release); `covers` ist `const` und wird nur bei einem passenden Community-`ignore` aufgerufen. Abzug: `overridden_by` ist O(Community-Regeln · Benutzerregeln²). Gemessen (Release): 22 ms für 100 Regeln, 248 ms für 368 Regeln (die migrierte Community-Datei), 316–357 ms für 468; im Debug-Build 108 ms, 1.6 s und 2.0 s. Die Rechnung liegt vor der ersten Schicht, auf die der Start bis zu 500 ms wartet (N6). |
| Codequalität | 10 % | 8.7 | Klein und lesbar: `covers` als `const fn`, `covers_base_ignores`, `RuleSet::matches`/`rebased`, `RuleLayer::single` ohne erneutes Kompilieren. Clippy ist auf beiden Targets sauber. Abzüge: `deciding_rule` leitet die entscheidende Regel aus dem Ergebnis nach, statt sie aus der Auswertung zu übernehmen. Das ist eine zweite Kopie der Vorrangregeln. `RuleLayer::single` rechnet die Statistik der Schicht von Hand nach. `common_window` probiert bis zu 4⁴ Fenster durch. |
| Dokumentation | 10 % | 8.5 | Die neue Regel ist klar beschrieben: Beispiele, Ausweg, Verhaltensänderung im CHANGELOG, `overridden` erklärt. Ungenau: „or add the entry to `exclude`“ (N2). „A rule of yours that does not name the application … does not lift“ passt nicht zu negierten `exe`-Bedingungen (N3). Die Aktionstabelle („Manage the window even if …“) verweist nicht auf die Community-Ausnahme (N1). Die Grenze von `overridden` für Benutzer-Regex und Laufzeitregeln fehlt (N5). |

Gewichtet: 0.35·8.8 + 0.20·8.9 + 0.15·8.8 + 0.10·8.3 + 0.10·8.7 + 0.10·8.5 = 3.080 + 1.780 + 1.320 + 0.830 + 0.870 + 0.850 = **8.73 ≈ 8.7**

## Prüfung der Projektangaben (`682d9c1`)
| Angabe | Ergebnis | Beleg |
|---|---|---|
| U hebt ein Community-`ignore` B nur auf oder ersetzt es, wenn U B abdeckt: für jedes Feld von B (exe, class, title, path) hat U eine Bedingung, auch negiert oder als Regex; `path` zählt auch für `exe` | **stimmt** | `crates/core/src/rules.rs:353-358` (`covers`), `999-1003` (`decides`); Projekttest `covers_compares_the_properties_rules_look_at`; eigene Tests `ok_tile_by_exe_keeps_the_dialogs_ignored` (negierte Klasse deckt ab), `ok_coverage_is_per_rule_and_path_covers_exe` |
| Bei mehreren passenden Community-`ignore`s muss U alle abdecken | **stimmt** | `rules.rs:1055-1061` (`covers_base_ignores` über `out.matched`); eigener Test `ok_several_matching_ignores_must_all_be_covered` (Firefox: Klasse und Bild im Bild) |
| Gilt für `manage`/`tile`/`float`, `geometry`/`sticky` und Eigenschaften, die Verwaltung voraussetzen | **stimmt**. Ein eigenes `ignore` gewinnt immer, auch inkrementell. | `rules.rs:999-1013`; Projekttest `configured_rules_lift_only_the_base_ignores_they_cover` (sieben Formen); Property-Test `layered_rules_with_coverage_follow_the_oracle` (`rules.rs:1693-1750`) |
| Verhaltensänderung: `exe = "idea64.exe", action = "tile"` kachelt `SunAwtDialog`-Fenster nicht mehr | **stimmt**. Gilt auch für `manage` und `float` und damit für das Laufzeit-Kommando `manage-rule exe idea64.exe`. | eigener Test `ok_tile_by_exe_keeps_the_dialogs_ignored` |
| Echte Datei: 69 schmale `ignore`s mit bekannter `exe`, vorher 69 aufgehoben, jetzt 0; 63 von 63 Ganz-Anwendungs-`ignore`s aufgehoben und gelistet | **stimmt** (Release, `--nocapture`): „narrow … 69; lifted: 0; listed: 0“, „whole applications: 63; lifted: 63; listed: 63“; JetBrains und Photoshop: alle schmalen `ignore`s bleiben in Kraft | `crates/daemon/tests/review_p8a2.rs` (`measure_narrow_ignores_of_the_real_file`) |
| N1: `overridden_by` baut aus jedem Paar ein Fenster und wertet mit `RuleSet::evaluate` aus; nur durch Regex beschriebene Regeln werden nicht geprüft | **stimmt** für Community-Regeln. Für **Benutzer**regeln, deren zusätzliche Bedingung nur ein Regex ist, fehlt der Eintrag. Das steht nicht in der Doku (P8v3-N5). | `crates/config/src/community.rs:416-437`, `444-479`, `510-560`; Projekttests `narrow_ignores_are_overridden_only_by_rules_that_cover_them`, `bug_overridden_misses_a_rule_with_more_conditions` |
| N2: `enabled = false` bietet zuvor ignorierte sichtbare Fenster erneut an | **stimmt** | `crates/daemon/src/manager.rs:1436-1451`, `1523-1535`; Test `bug_disabling_leaves_ignored_windows_unmanaged` prüft jetzt das Fenster |
| N3: eine Schicht, die bei abgeschalteter Funktion eintrifft, wird verworfen | **stimmt**. Die leere Folgeversion des Updaters gilt weiter, der Status ist danach `enabled = false, rules = 0`. | `manager.rs:1486-1494`; Test `bug_a_layer_in_flight_applies_after_disabling` |
| `overridden_by` ≈ 120 ms im Debug-Build für 100 Benutzerregeln, im Updater-Thread | **stimmt** (108–116 ms Debug, 22–27 ms Release). Die Laufzeit wächst aber quadratisch und liegt vor der ersten Schicht beim Start (P8v3-N6). | eigener Test `measure_overridden_cost`; `crates/daemon/src/community.rs:512`, `657-664`; `manager.rs:47`, `316` |

## Bewertung der Semantik
**Ist „covers“ intuitiv, und passt es zu „meine Regel gewinnt“?** Für den häufigsten Fall ja. Wer
eine Anwendung mit `exe = …` auf einen Workspace legt, meint ihre Hauptfenster. Dass die
Community ihre Dialoge, Popups und Plug-in-Fenster weiter ignoriert, ist das, was die meisten
erwarten. Es ist auch das, was komorebi tut (dort gewinnt `ignore` immer). Die Regel ist
syntaktisch und lässt sich in einem Satz erklären. Die Doku tut das mit einem passenden Beispiel.

Das Projekt geht über meinen Vorschlag aus Versuch 2 hinaus: Auch ausdrückliche Aktionen
(`manage`, `tile`) brauchen die Abdeckung. Das ist konsequent und einfacher zu erklären, als für
Aktionen eine Ausnahme zu machen. Es schwächt aber die stärkste Aussage des Benutzers. Die
Aktionstabelle verspricht „Manage the window even if the heuristics would not“. Bei einer schmalen
Community-Regel stimmt das ohne Klassenbedingung nicht mehr. Ich halte die Entscheidung für
vertretbar. Dann muss sie aber sichtbar sein (P8v3-N1).

**Häufige Fälle, die jetzt die Klasse brauchen:**
- **JetBrains-Dialoge** (gewollt).
- **Firefox und Zen:** Bild im Bild ist in der echten Datei mit `exe` und Titel ignoriert,
  zusätzlich `MozillaDialogClass` nur über die Klasse. Eine verbreitete Regel wie
  `title = "Picture-in-Picture", sticky = true` wirkt nicht mehr. Unbedenklich, weil ignorierte
  Fenster ohnehin auf jedem Workspace sichtbar bleiben.
- **Klassen-Regeln, die praktisch das Hauptfenster treffen:** `UnityWndClass` (Unity) und
  `UnrealWindow` (Unreal Engine). Wer ein Unity-basiertes Werkzeug mit
  `exe = "X.exe", action = "tile"` kacheln will, bekommt ein ignoriertes Fenster. `overridden`
  ist dabei leer, und der Regeltester der Einstellungen meldet „passt“.

Auffindbar ist das nur über die Doku und das CHANGELOG, nicht über `overridden`, CLI,
Einstellungen oder Log (P8v3-N1).

**Randfälle:**
- **Negierte Bedingungen:** Bei `class` sinnvoll, z. B.
  `exe = "idea64.exe", class != "SunAwtFrame", action = "float"` floatet die Dialoge, so geprüft.
  Bei `exe` überraschend: `exe != "x.exe"` mit `titlebar = false` hebt alle 63
  Ganz-Anwendungs-`ignore`s auf (P8v3-N3).
- **Regex statt Literal:** gleich behandelt. `exe ~ ".*"` deckt ab, mit derselben Folge.
- **`path` für `exe`:** richtig, auch mit `ends_with`. `path contains "\"` deckt aber ebenfalls
  jedes `exe` ab.
- **Mehrere passende `ignore`s:** richtig ausgewertet. `overridden` sieht sie aber einzeln
  (P8v3-N5).
- **Maschinen- und Policy-Regeln:** Sie sind Teil von `config.rules`, also derselben oberen
  Schicht, und werden in `overridden` berücksichtigt. Laufzeitregeln wirken gleich, fehlen aber
  in `overridden`.

**Kosten von `overridden_by`:** Für normale Konfigurationen (≤ 100 Regeln) sind 22 ms im
Release-Build unkritisch. Problematisch ist das quadratische Wachstum zusammen mit dem Startpfad
(P8v3-N6). `tesserac migrate` übernimmt standardmäßig die Datei aus
`app_specific_configuration_path`, und das ist bei komorebi-Nutzern meist die Community-Datei
selbst. Das ergibt 368 Benutzerregeln und 250 ms zusätzliche Startzeit im Release-Build.

## Status der Befunde aus Versuch 2
| Befund | Status | Beleg |
|---|---|---|
| **P8v2-M1** (Mittel): Platzierungsregel hebt schmale Community-`ignore`s auf | **behoben** | `rules.rs:353-358`, `999-1003`, `1055-1061`. Mein Test `bug_placement_rule_lifts_a_narrow_community_ignore` besteht in der verschärften Fassung (`crates/daemon/src/manager/tests_p8a2.rs`). Echte Datei: 69 → 0 aufgehoben, 63/63 Ganz-Anwendungs-`ignore`s aufgehoben und gelistet. Doku `docs/configuration.md:666-677`, CHANGELOG `55-62`. Restpunkte ohne Einfluss auf den Status: P8v3-N1 bis N4. |
| **P8v2-N1**: `overridden` unvollständig | **weitgehend behoben** | Paarweise Auswertung mit `RuleSet::evaluate` (`community.rs:510-560`). `bug_overridden_misses_a_rule_with_more_conditions` besteht. Offen: Benutzer-Regex, mehrere passende `ignore`s, Laufzeitregeln (P8v3-N5). |
| **P8v2-N2**: `enabled = false` bietet ignorierte Fenster nicht erneut an | **behoben** | `manager.rs:1436-1451` (`rescan` → `manage_unmanaged_windows`), `1523-1535`. Der Test prüft das Fenster. |
| **P8v2-N3**: Schicht im Flug wird nach dem Abschalten angewendet | **behoben** | `manager.rs:1486-1494`. Der Test spielt die Nachricht ein und prüft Schicht, Fenster, Generation und Status. |
| Zugegeben aus Versuch 2 (WinHTTP nicht unter Windows ausgeführt, Simulation ohne Community-Schicht, Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend) | **unverändert** | — |

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `c3edfdf` (`dev`, enthält `682d9c1`).
- **Lints:**
  - `cargo clippy --workspace --all-targets -- -D warnings` → Exit 0;
  - `cargo clippy -p tessera-daemon -p tessera-settings -p tessera-cli -p tessera-core -p tessera-config --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → Exit 0;
  - `cargo fmt --all -- --check` → sauber.
- **Tests:** `REVIEW_ASC=<applications.json> cargo test -p tessera-core -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-ipc -p tessera-settings` → **1 008 passed**, 0 failed, 11 ignored. Darin enthalten sind der Property-Test der Schichten mit 2 000 Fällen und die übernommenen Real-File-Tests.
- **Property-Tests:** `PROPTEST_CASES=400 cargo test -p tessera-daemon --lib random_desktop_sessions` → 2 bestanden.
- **Release-Messungen** (`--release --nocapture --test-threads 1`):
  - `crates/daemon/tests/review_p8a2.rs`: 6 bestanden. Echte Datei: 10.6 ms Kompilieren, 5.7 µs je Fenster, `overridden` für 100 Regeln 27 ms.
  - Meine Tests, Werte siehe oben.
- **Echte Datei:** `git clone --depth 1` des Community-Repos (Stand 15.10.2026): 226 Einträge,
  368 Regeln, 424 Bedingungen, 37 Regex, 168 `ignore`-Regeln, davon 63 für ganze Anwendungen.
- **Eigene Tests:** `review-tests/phase-8-attempt-3.rs`. Für den Lauf war die Datei vorübergehend
  `crates/daemon/tests/review_p8a3.rs`; sie nutzt nur die öffentlichen Schnittstellen. **9 Tests:**
  - 3 `ok_*` bestehen:
    - Verhaltensänderung samt negierter Klasse und Unity-Fall;
    - Abdeckung je Regel und `path` für `exe`;
    - mehrere passende `ignore`s.
  - 4 `bug_*` schlagen erwartungsgemäß fehl (P8v3-N2, N4, N5 zweimal).
  - `probe_broad_rules_on_the_real_file` (P8v3-N3) und `measure_overridden_cost` (P8v3-N6)
    geben Zahlen aus.
  - rustfmt ist für die Datei sauber.
- **Code gelesen:**
  - `rules.rs` (Abdeckung, Auswertung, Orakel);
  - `config/src/community.rs` (`overridden_by`, `common_window`, `deciding_rule`);
  - `daemon/src/manager.rs` (Reload, Abschalten, Start);
  - `daemon/src/community.rs` (`prepare`, Start des Updaters);
  - Regeltester der Einstellungen;
  - Doku und CHANGELOG.
- **Aufräumen:** Der Produktcode ist unverändert, die temporäre Testdatei ist entfernt, das
  Target-Verzeichnis ist gelöscht.

## Stärken
- **Eine Regel für alle Wege:** Aktionen, Geometrie, `sticky` und Darstellung folgen derselben
  Abdeckungsregel. Das eigene `ignore` gewinnt immer, und das inkrementelle Anhängen von
  Laufzeitregeln liefert dasselbe Ergebnis (Property-Test).
- **Unabhängiges Orakel:** Der neue Property-Test rechnet die Abdeckung aus Bitmasken, nicht mit
  `covers`. Er prüft volle und inkrementelle Auswertung in 2 000 Fällen.
- **`overridden` aus der echten Auswertung:** keine zweite, abweichende Logik für die Frage, ob
  überschrieben wird. Ein Beispiel-Fenster wird je Paar gebaut, sodass Regeln mit zusätzlichen
  Bedingungen erkannt werden.
- **Saubere Korrektur des Abschaltpfads:** Erneutes Anbieten und Verwerfen veralteter Schichten
  sind klein, kommentiert und am Fenster getestet.
- **Ehrliche Doku:** Die Verhaltensänderung steht mit konkreten Anwendungen im CHANGELOG, dazu
  der Ausweg mit Beispiel.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P8v3-N1 – Nicht aufgehobene schmale Community-`ignore`s sind für den Benutzer unsichtbar**
- Fundstelle:
  - `crates/config/src/community.rs:510-560`: `overridden` listet nur, was überschrieben wird;
  - `crates/settings/src/rules.rs:337-353`: Der Regeltester wertet nur die einzelne Regel aus,
    ohne Community-Schicht;
  - `crates/core/src/wm/mod.rs:1153`: Ein ignoriertes Fenster wird nur auf `trace` geloggt,
    ohne die Regel zu nennen;
  - `docs/configuration.md:595-598`: Die Aktionstabelle verweist nicht auf die Ausnahme.
- **BESTÄTIGT** (`ok_tile_by_exe_keeps_the_dialogs_ignored`):
  - `exe = "MyUnityTool.exe", action = "tile"` lässt das Fenster mit der Klasse `UnityWndClass`
    ignoriert. In der echten Datei ignoriert der Eintrag „Unity“ diese Klasse für alle
    Anwendungen.
  - `overridden` ist leer, und der Regeltester zeigt die Regel als passend an.
  - Dasselbe gilt für `UnrealWindow`, `MozillaDialogClass`, `_WwB`, die Dialoge von Total
    Commander und `ChatWnd` von WeChat.
- Der Benutzer hat ausdrücklich „tile“ geschrieben und bekommt ohne jeden Hinweis ein
  unverwaltetes Fenster. Die Doku erklärt es nur im Abschnitt über die Community-Regeln.
- Fix, eine der Möglichkeiten:
  - im Status die Community-`ignore`s auflisten, die für Fenster gelten, die eine eigene Regel
    trifft, ohne sie abzudecken („still in force for some windows“);
  - im Regeltester das Gesamtergebnis mit Community-Schicht zeigen;
  - beim Ignorieren auf `debug` die Community-Regel nennen.
  - Dazu ein Satz in der Aktionstabelle.

**P8v3-N2 – „add the entry to `exclude`“ hilft bei geteilten Klassen-Regeln nicht**
- Fundstelle: `docs/configuration.md:674-675`, `CHANGELOG.md:59-60`.
- **BESTÄTIGT** auf der echten Datei (`bug_excluding_the_entry_keeps_the_jetbrains_dialogs_ignored`):
  - `exclude = ["IntelliJ IDEA"]` und `exclude = ["idea64.exe"]` lassen die Dialoge von IntelliJ
    ignoriert.
  - Acht weitere Einträge tragen dieselbe reine Klassen-Regel `SunAwtDialog`: CLion, GoLand,
    JetBrains Client, PhpStorm, PyCharm, Rider, RustRover und WebStorm. Diese Regel trifft jeden
    Java-Dialog.
  - Ebenso geteilt sind `_WwB` (vier Office-Einträge), `MozillaDialogClass` (Firefox, Zen) und
    `Chrome_RenderWidgetHostHWND` (GOG Galaxy, Slack).
- Fix: In Doku und CHANGELOG als Ausweg die Regel mit Klasse nennen. `exclude` nur für Einträge
  empfehlen, deren Regeln die Anwendung selbst nennen, oder den Hinweis ergänzen, dass eine
  Klassen-Regel in mehreren Einträgen stehen kann.

**P8v3-N3 – Negierte oder alles treffende `exe`/`path`-Bedingungen zählen als Abdeckung**
- Fundstelle: `crates/core/src/rules.rs:353-358`; Doku `docs/configuration.md:668`, `675-677`.
- **BESTÄTIGT** auf der echten Datei (`probe_broad_rules_on_the_real_file`). Jede dieser Regeln
  hebt 63 von 168 Community-`ignore`s auf, also alle `ignore`s ganzer Anwendungen (1Password,
  Affinity, AutoHotkey, Bloxstrap, Zoom, …):
  - `exe != "x.exe"` mit `titlebar = false` („keine Titelleisten außer bei X“);
  - `exe ~ ".*"` mit `border = false`;
  - `path contains "\"` mit `transparency = true`.
- Ähnlich bei anderen Feldern: `class ~ ".*"` hebt 54 auf, `title ~ ".*"` hebt 18 auf.
- Diese Fenster werden dann nach Heuristik verwaltet, für die Ganz-Anwendungs-`ignore`s also
  derselbe Effekt wie P8v2-M1.
- Die Doku sagt zwar „any condition“, aber auch „A rule of yours that does not name the
  application … does not lift a community `ignore` of an application“. Eine negierte
  `exe`-Bedingung nennt die Anwendung nicht.
- Häufigkeit gering: Breite Stilregeln haben meist gar keine Bedingung und decken damit nichts ab.
- Fix: Für `exe`/`path` nur nicht negierte Bedingungen als Abdeckung zählen. Bei `class`/`title`
  ist die Negation sinnvoll (`class != "SunAwtFrame"`). Alternativ den Fall mit Beispiel
  dokumentieren.

**P8v3-N4 – Die Reihenfolge eigener Regeln entscheidet, ob eine nicht abdeckende Aktion gilt**
- Fundstelle: `crates/core/src/rules.rs:999-1013`; das Orakel `rules.rs:1693-1713` bildet das
  Verhalten nach („from there on, your actions apply“).
- **BESTÄTIGT** (`bug_an_earlier_action_of_yours_is_lost_when_a_later_rule_lifts_the_ignore`):
  - Die Community ignoriert Photoshop-Dialoge über `exe` und `class`.
  - Regel A: `class` beginnt mit `PSDialogBox`, `action = "float"` (deckt nicht ab).
  - Regel B: `exe` und `class`, `workspace = "art"` (deckt ab, ohne Aktion).
  - B vor A ergibt `Float`, A vor B ergibt `None`: Die Heuristik entscheidet, die Aktion von A
    geht verloren.
  - Ohne Community-Schicht ergeben beide Reihenfolgen `Float`.
- Innerhalb der eigenen Regeln gilt sonst: Eine spätere Regel ersetzt nur, was sie setzt.
- Fix: Erst über alle passenden eigenen Regeln entscheiden, ob das `ignore` aufgehoben ist. Dann
  die eigenen Aktionen in Reihenfolge wie üblich zusammenführen. Orakel und Doku entsprechend
  anpassen. Oder das Verhalten dokumentieren.

**P8v3-N5 – Restfehler in `overridden`**
- Fundstelle:
  - `crates/config/src/community.rs:533`: Jede Community-Regel wird allein ausgewertet
    (`self.layer.single(i)`);
  - `community.rs:416-437`, `516-521`: Eine Benutzerbedingung, die nur aus Regex besteht,
    bekommt keinen Wert;
  - `crates/daemon/src/manager.rs:1442-1444`: Der Updater bekommt nur `config.rules`.
- **BESTÄTIGT:**
  - (a) **Falscher Treffer** (`bug_overridden_lists_an_ignore_another_community_ignore_keeps`):
    - Die Regel `exe = "firefox.exe", title = "Picture-in-Picture", action = "float"` steht als
      Überschreibung von Firefox' Bild-im-Bild-`ignore` in der Liste.
    - Das Fenster (Klasse `MozillaDialogClass`) bleibt aber ignoriert, weil das Klassen-`ignore`
      desselben Eintrags ebenfalls passt.
  - (b) **Fehlender Eintrag** (`bug_overridden_misses_a_user_rule_with_a_title_regex`):
    - `exe = "zoom.exe"`, `title ~ "^Zoom Meeting( \d+)?$"`, `workspace = "chat"` hebt das
      Zoom-`ignore` auf, steht aber nicht in der Liste.
    - Die Doku (`docs/configuration.md:686`) nennt nur Community-Regeln mit Regex.
  - (c) **Laufzeitregeln** (`manage-rule`, `workspace-rule` …) heben `ignore`s ebenso auf,
    fehlen aber in `overridden`.
- Fix:
  - (a) als Hinweis dokumentieren („für die Fenster, die keine andere Community-Regel ignoriert“),
    oder in `common_window` die übrigen passenden Community-`ignore`s mitprüfen;
  - (b) als Regex-Fall dokumentieren oder ein Beispiel aus dem Literal-Präfix des Regex bilden;
  - (c) dokumentieren.

**P8v3-N6 – `overridden_by` wächst quadratisch und verzögert den Start**
- Fundstelle:
  - `crates/config/src/community.rs:527-545`: Je Community-Regel und je entscheidender
    Benutzerregel mit gemeinsamem Fenster werden alle Benutzerregeln ausgewertet;
    `user.rebased` klont die kompilierten Benutzerregeln je Community-Regel.
  - `crates/daemon/src/community.rs:657-664`: `prepare("cache")` samt `overridden` läuft vor
    `initial_tx`.
  - `crates/daemon/src/manager.rs:47`, `316`: Der Start wartet bis zu 500 ms.
- **GEMESSEN** (`measure_overridden_cost`, echte Datei):

  | Benutzerregeln | Release | Debug |
  |---|---|---|
  | 100 Platzierungen | 22 ms | 108 ms |
  | 368 (die migrierte Community-Datei) | 248 ms | 1.6 s |
  | 468 | 316–357 ms | 2.0 s |

- Folgen:
  - Der Start mit einer solchen Konfiguration wartet die Zeit ab.
  - Hochgerechnet verpasst die Schicht ab etwa 600 Regeln das Startfenster. Die Fenster werden dann zuerst
    ohne Community-Regeln verwaltet und danach neu bewertet (Freigabe, Schweben).
  - Jede Konfigurationsänderung an `[[rules]]` kostet dieselbe Zeit im Updater; das ist
    unkritisch.
- Einordnung: Große Regelmengen entstehen vor allem durch die Migration. `tesserac migrate`
  übernimmt standardmäßig `app_specific_configuration_path`, also meist die Community-Datei
  selbst. Darum nur Niedrig, wie für Migrationsfolgen vorgegeben.
- Fix, eine der Möglichkeiten:
  - die Schicht senden, bevor `overridden` berechnet ist, und den Status nachreichen;
  - Paare vorab nach `covers` und Aktion filtern;
  - nur die Benutzerregeln auswerten, die das gebaute Fenster treffen;
  - dazu ein Mess-Test mit einigen hundert Regeln.

## Priorisierte Fix-Liste
1. **P8v3-N1:** Sichtbar machen, welche Community-`ignore`s eine eigene Regel nicht abdeckt: im
   Status, im Regeltester oder im Log, dazu ein Satz in der Aktionstabelle.
2. **P8v3-N2:** Den Ausweg „exclude“ in Doku und CHANGELOG korrigieren (geteilte Klassen-Regeln).
3. **P8v3-N4:** Die Aufhebung unabhängig von der Reihenfolge der eigenen Regeln machen, oder
   dokumentieren.
4. **P8v3-N3:** Negierte `exe`/`path`-Bedingungen nicht als Abdeckung zählen, oder dokumentieren.
5. **P8v3-N6:** `overridden` vom Startpfad lösen und vorfiltern; Mess-Test mit vielen Regeln.
6. **P8v3-N5:** Grenzen von `overridden` dokumentieren (mehrere `ignore`s, Benutzer-Regex,
   Laufzeitregeln).

## Begründung der Note
Der Versuch behebt den einzigen mittleren Befund aus Versuch 2 gründlich:
- eine kleine, erklärbare Abdeckungsregel, die für alle Formen von „your rules win“ gleich gilt;
- auf der echten Datei belegt (69 → 0 schmale aufgehoben, 63/63 ganze aufgehoben und gelistet);
- abgesichert durch einen Property-Test mit unabhängigem Orakel.

Auch die drei niedrigen Befunde sind behoben, mit Tests, die jetzt die Fenster prüfen. Die
Semantik halte ich für eine gute Wahl. Sie folgt der Absicht der Community, ohne die
Platzierungsregeln der Benutzer zu brechen.

Gegen eine höhere Note stehen sechs niedrige Befunde:
- Die neue Ausnahme ist für den Benutzer kaum auffindbar (N1), und ihr dokumentierter Ausweg
  ist teilweise falsch (N2).
- Die Abdeckung hat zwei semantische Kanten: negierte `exe` (N3) und Reihenfolge (N4).
- `overridden` hat Restfehler (N5).
- Die Statusberechnung ist bei großen Regelmengen teuer und liegt auf dem Startpfad (N6).

Keiner dieser Befunde verfälscht den Normalfall.

Rechnerisch ergibt sich **8.73 ≈ 8.7**, über der Schwelle von 8.5. Die Phase ist bestanden, und
die Release-Bedingung aus Versuch 2 ist erfüllt.

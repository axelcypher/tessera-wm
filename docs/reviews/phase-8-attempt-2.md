# Review Phase 8 – Community-Regeln (Versuch 2)
**Note: 8.6 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird `9efe4f3` („Community rules: budget, compiled off the manager thread, your rules
win“), zusammengeführt in `ebcda12` auf `dev`. Die Änderung behebt die Befunde aus
`phase-8-attempt-1.md` und umfasst 32 Dateien mit +2 766/−424 Zeilen. Kriterien, Gewichte und
Format sind dieselben wie in Versuch 1.

Was gut ist:
- **P8-H1 ist behoben.** Die Community-Schicht hat ein Budget (`tessera_config::community::BUDGET`).
  Gezählte Grenzen prüft `Budget::check_layer` vor jedem Kompilieren, die übrigen prüft
  `RuleLayer::push_within` je Regel. Das gilt für Downloads und den Cache gleichermaßen.
- **Kompiliert wird einmal, im Updater-Thread.** Der Manager bekommt eine fertige
  `Arc<RuleLayer>` (`Msg::CommunityRules(Arc<Prepared>)`). Reload, Laufzeitregeln und der
  Neustart nach einem Panic verwenden dieselbe Schicht wieder; das prüfe ich per `Arc::ptr_eq`.
- **Die Messwerte des Projekts stimmen** (Release, eigene Messung):
  - echte Datei: 6 ms Kompilieren, 5 µs je Fenster;
  - größte zugelassene Schicht seines Tests: 23 ms Kompilieren, erste Auswertung 1.3 ms, danach 28 µs, +6 MiB;
  - 625 Regeln mit je 32 erfüllten Bedingungen: 0.93 ms je Auswertung.
- **P8-M1 ist für den gemeldeten Fall behoben.** `exe = "Zoom.exe"` mit `workspace = "chat"`
  verwaltet und platziert Zoom trotz Community-`ignore`. Die überschriebenen Community-Regeln
  stehen in IPC, CLI und Einstellungsanwendung.
- **Der Wechsel auf `regex-automata` ist ohne Regression.** Mein Differenztest gegen das
  bisherige `regex::RegexBuilder` umfasst 798 feste Fälle (Unicode-Faltung, Anker, Flags, `\b`,
  Emoji, ungültige Muster) und 3 000 zufällige Muster mit Titeln. Die Grenze von 1 MiB für
  konfigurierte Regeln ist unverändert: Die größte Wiederholung `\w{n}`, die kompiliert, ist
  vorher wie nachher `n = 20`.
- **Die niedrigen Befunde N2–N5 sind erledigt:**
  - Gesamtfrist von 90 s, Panic-Schutz, Backoff nur aus regulären Prüfungen;
  - WinHTTP-Fehlertexte, Aufräumen verwaister `.tmp`-Dateien;
  - Pfeil, Spalten und Status nach dem Speichern in der Oberfläche;
  - Doku-Korrekturen;
  - Tests für die Thread-Schleife mit Fake-Uhr, für den Panic-Pfad, feindliche Dateien und eine echte `policy.toml`.
- **P8-N1 ist weitgehend behoben.** Eine neue Schicht gibt neu ignorierte Fenster frei, lässt
  neu schwebende schweben und bietet sichtbare Fenster erneut an.

Was offen bleibt:
- **P8v2-M1 (Mittel):** Die Aufhebung des `ignore` ist zu breit. Eine Platzierungsregel nach
  `exe` hebt auch die *schmalen* Community-`ignore`s derselben Anwendung auf: Dialoge, Popups,
  Plug-in- und Bild-im-Bild-Fenster. Diese Fenster werden dann gekachelt. In der echten Datei
  betrifft das 69 Regeln, z. B. die JetBrains-IDEs (`SunAwtDialog`), Photoshop (`PSDialogBox`),
  Ableton, AutoCAD und Google Earth. Nur 32 davon erscheinen in `overridden`.
- **Niedrig:**
  - P8v2-N1: `overridden` ist unvollständig.
  - P8v2-N2: `enabled = false` bietet die zuvor ignorierten Fenster nicht erneut an.
  - P8v2-N3: Eine Schicht, die beim Abschalten schon unterwegs war, wird angewendet.

Ohne Befund sind:
- `cargo clippy --workspace --all-targets -- -D warnings`;
- clippy für `x86_64-pc-windows-gnu` (siehe *Ausgeführte Prüfungen*);
- `cargo fmt --check`;
- 965 Tests der sechs Crates (0 fehlgeschlagen, 11 ignoriert);
- die Simulations-Property-Tests des Daemons mit 600 Fällen.

Die Note liegt rechnerisch bei 8.60. Damit ist die Phase bestanden, knapp und unter der
Bedingung, dass P8v2-M1 behoben wird.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.2 | P8-H1 ist sauber gelöst. Das Budget greift beim Download und beim Cache, kompiliert wird nur im Updater-Thread, und die Schicht wird bei Reload und Panic-Neustart wiederverwendet. Der Startwartepunkt ist begrenzt, und die Generationen verhindern doppelte Anwendung. Die Vorrangregeln stimmen weiter mit meinem Orakel aus Versuch 1 überein (`ok_layered_actions_follow_the_oracle`, Release). Abzug: P8v2-M1 hebt schmale Community-`ignore`s mit auf, im Daemon nachgewiesen. Dazu kommen die Randfälle P8v2-N2 (Abschalten ohne erneutes Anbieten) und P8v2-N3 (Wettlauf beim Abschalten). |
| Feature-Vollständigkeit | 20 % | 9.0 | Alles Geforderte ist da: Budget, Kompilieren außerhalb des Manager-Threads, „your rules win“ für Platzierung und Darstellung, `overridden` in IPC, CLI und UI, Neubewertung verwalteter Fenster, Statusfeld `preparing`, Fehlertexte und Gesamtfrist. Abzug: `overridden` ist unvollständig (P8v2-N1). Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend (zugegeben). Abschalten bietet keine Fenster an (P8v2-N2). |
| Testqualität & Abdeckung | 15 % | 8.6 | Deutlich besser als in Versuch 1. Neu sind Thread-Schleife mit Fake-Uhr und Fake-HTTP, Panic in `check`, Cache über den Grenzen, Wiederverwendung der Kompilierung, Panic-Neustart des Managers mit `Arc::ptr_eq`, echte `policy.toml` und Budget-Tests in Kern und Konfiguration. Meine Tests aus Versuch 1 sind übernommen und an das Budget angepasst. Lücken: Der Test zum Abschalten prüft nur die leere Schicht, nicht die Fenster. Die Semantik „implies management“ ist nur mit Ganz-Anwendungs-Regeln getestet. WinHTTP läuft weiter nicht unter Windows, und die Simulation läuft ohne Community-Schicht (beides zugegeben). |
| Performance / geringe Last | 10 % | 9.0 | Der Manager-Thread tauscht nur noch einen `Arc`. Gemessen: echte Datei 6 ms (Updater) und 5 µs je Fenster; größte zugelassene Schicht des Projekttests 23 ms, 1.3 ms zuerst, 28 µs danach; 20 000 Bedingungen 0.93 ms. Der Leerlauf ist unverändert sparsam. Kleiner Abzug: Das Budget begrenzt Größen und Anzahlen, die Matching-Zeit je Fenster nur mittelbar. Der Doku-Satz „a few milliseconds the first time“ ist nur mit einer Musterfamilie belegt. |
| Codequalität | 10 % | 8.8 | `RuleLayer` und `Budget` sind sauber getrennt. `RuleSet::with_base` teilt die Basisschicht, `Prepared` hat Generationen, `guarded` fängt Panics, `Clock` ist ein Trait, und die Debug-Ausgabe ist nach Schicht getrennt. Clippy ist auf beiden Targets sauber. Kleine Abzüge: `clear_community_rules` ist ein zweiter Pfad neben dem Updater, mit eigener Generationslogik. Daraus entstehen P8v2-N2 und N3. `Updater::new` kompiliert den Cache auch bei `enabled = false`. |
| Dokumentation | 10 % | 8.6 | Gründlich: Grenzen-Tabelle, Threading, Startwartezeit, Vorrangregeln mit Beispiel, Verhaltensänderung im CHANGELOG, `preparing`/`overridden` in `ipc.md`, Fehlertexte in `daemon.md`. Ungenau: „a visible window they no longer ignore … is managed“ gilt nicht für `enabled = false` (P8v2-N2). Dass eine Platzierungsregel auch Dialog- und Popup-`ignore`s der Anwendung aufhebt, steht nirgends (P8v2-M1). |

Gewichtet: 0.35·8.2 + 0.20·9.0 + 0.15·8.6 + 0.10·9.0 + 0.10·8.8 + 0.10·8.6 = 2.870 + 1.800 + 1.290 + 0.900 + 0.880 + 0.860 = **8.60 ≈ 8.6**

## Prüfung der Projektangaben (`9efe4f3`)
| Angabe | Ergebnis | Beleg |
|---|---|---|
| Budget je Bedingung 1 KiB, je Regex 64 KiB (Lazy DFA 256 KiB), je Regel 32 Bedingungen, je Datei 20 000 Bedingungen, 256 Regex, 4 MiB kompiliert | **stimmt**. `nfa_size_limit`, `onepass_size_limit`, `hybrid_cache_capacity` und `dfa_size_limit` sind gesetzt. Gezählt wird vor dem Kompilieren (`check_layer`), gemessen per `memory_usage()` je Regel (`push_within`). Regeln über eigenen Grenzen werden übersprungen, Dateien über Schichtgrenzen abgelehnt. | `crates/config/src/community.rs:185-193`, `292`, `310-322`; `crates/core/src/rules.rs:526-568`, `588-606`, `659-724` |
| Grenzen gelten vor der Annahme eines Downloads und beim Laden des Caches | **stimmt**. Der Download wird vor dem Schreiben kompiliert; ein Cache über den Grenzen wird verworfen und neu geladen (Test `a_cache_over_the_limits_is_not_used`). | `crates/daemon/src/community.rs:264-300`, `440-452` |
| Einmal im Updater kompiliert, als `Arc<RuleLayer>` übergeben, bei Reload und nach Panic wiederverwendet | **stimmt**. Bei einem Reload mit geänderten `[[rules]]` bleibt der `Arc` gleich (eigener Test `ok_reload_and_runtime_rules_reuse_the_layer`). Der Panic-Neustart setzt die Schicht vor `take_over` (Projekttest mit `Arc::ptr_eq`). | `crates/core/src/wm/mod.rs:208-218`, `538-571`; `crates/daemon/src/manager.rs:1398-1427`, `1768-1777` |
| Start wartet höchstens 500 ms | **stimmt**. Ohne Cache kommt sofort Generation 0, es gibt also keine Wartezeit. Kommt die Schicht später, wird sie auf die verwalteten Fenster angewendet. | `manager.rs:46`, `291-300`; `community.rs:654-666` |
| Regex jetzt über `regex-automata`; konfigurierte Regeln behalten 1 MiB | **stimmt**. Differenztest ohne Abweichung; gleiche Größengrenze (`\w{20}` ja, `\w{21}` nein). | `rules.rs:526`, `571-606`; eigene Tests `ok_regex_automata_matches_like_regex`, `ok_random_patterns_match_like_regex`, `ok_configured_regex_size_limit_unchanged` |
| Gemessen: echte Datei ≈ 6 ms / ≈ 5 µs; größte Schicht 23 ms, 1.4 ms, 27 µs | **stimmt** (Release): 5.9 ms / 4.8 µs; 23.4 ms, 1.30 ms, 27.9 µs, +6 MiB | `crates/daemon/tests/review_p8a1.rs` (`measure_real_file`, `ok_largest_layer_within_the_budget`) |
| P8-M1: Benutzer- oder Maschinenregel mit Platzierung oder Darstellung hebt ein Community-`ignore` auf; `overridden` in IPC, CLI und UI über ein Beispiel-Fenster | **stimmt**, hebt aber auch schmale `ignore`s auf (P8v2-M1). Das Beispiel-Fenster übersieht Fälle (P8v2-N1). | `rules.rs:327-339`, `964-967`; `config/src/community.rs:403-468` |
| P8-N1: neu ignorierte frei, neu schwebende schweben, sichtbare unverwaltete werden erneut angeboten; erste Prüfung ohne Cache nach 3 s | **stimmt** für Download und `exclude`. **Nicht** für `enabled = false` (P8v2-N2). | `wm/mod.rs:538-571`; `manager.rs:739-744`, `1442-1457`; `community.rs:49` |
| P8-N2 bis N5 | **stimmen** (Code gelesen, Tests vorhanden). Unter Windows nicht ausgeführt: Fehlertexte über `winhttp.dll` und die Frist von 90 s. Die Frist wird zwischen den Schritten geprüft, eine Anfrage endet also nach höchstens 90 s plus einem Schritt-Timeout (wie dokumentiert). | `crates/daemon/src/win/http.rs:35-80`, `146`, `180-190`, `273-300`; `store.rs:67-88`; `community.rs:381-410`, `654-691` |
| Zugegebene Lücken | **bestätigt:** WinHTTP nicht unter Windows ausgeführt; Simulation ohne Community-Schicht; Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend | — |

## Status der Befunde aus Versuch 1
| Befund | Status | Beleg |
|---|---|---|
| **P8-H1** (Hoch): Datei blockiert Manager-Thread und Speicher, dauerhaft über den Cache | **behoben** | Budget, Kompilieren im Updater, Wiederverwendung (siehe oben). Mein damaliger Test `bug_regex_heavy_file_is_bounded` besteht jetzt: 200 Regeln `\w{20}` werden in 102 ms im Updater übersprungen, es bleibt nichts im Speicher. Mehr als 256 Regex werden ohne Kompilieren abgelehnt. Restrisiko ohne eigenen Befund: Das Budget begrenzt Größen und Anzahlen; die Zeit je Fensterauswertung ist dadurch nur mittelbar begrenzt. Gemessen sind nur die Musterfamilien der Tests (≤ 1.3 ms zuerst). Ein Zeitbudget je Auswertung oder ein Mess-Test mit ungünstigeren Mustern würde die Doku-Aussage absichern. |
| **P8-M1** (Mittel): Platzierungsregeln werden still überschattet | **behoben**, mit neuem Folgebefund | `bug_placement_rule_is_shadowed_by_a_community_ignore` besteht. Die Aufhebung ist aber zu breit (P8v2-M1), und die Liste `overridden` ist unvollständig (P8v2-N1). |
| **P8-N1**: verwaltete Fenster folgen neuen Versionen nicht | **weitgehend behoben** | Projekttests `community_rules_apply_below_the_configured_rules` und `community_rules_without_cache_or_with_broken_configuration`. Offen: Abschalten ohne erneutes Anbieten (P8v2-N2); Fenster, die nicht mehr schweben sollen (zugegeben). Nebenwirkung laut Code: `release` zeigt ein Fenster eines inaktiven Workspaces wieder (`wm/mod.rs:1053-1057`). Es erscheint dann unverwaltet auf dem aktuellen Desktop. Das passt zu „stays where it is, visible“, kann aber überraschen. |
| **P8-N2**: Mängel der Oberfläche | **behoben** (Code gelesen, Render-Tests vorhanden; diesmal nicht unter Xvfb gesichtet) | ASCII `->`, `min_col_width(160)`, `TextWrapMode::Extend`, `follow_community_status` nach dem Speichern, Hinweis statt Liste bei fremder `source`: `crates/settings/src/ui/rules_page.rs`, `crates/settings/src/ui/mod.rs` |
| **P8-N3**: Randfälle des Updater-Threads | **behoben** (Windows-Teil nur gelesen und mit clippy geprüft) | Frist 90 s (`http.rs:35-80`, `146`), `catch_unwind`/`guarded` mit Fehlerstatus (`community.rs:654-691`, `714-718`, Test `a_panic_during_a_check_is_caught`), manuelle Fehlschläge ohne Backoff (`finish`, `if due`), `FormatMessageW` mit `winhttp.dll`, `remove_stale_temp_files` mit Test |
| **P8-N4**: Doku- und Kommentarfehler | **behoben** | Alphabetische Reihenfolge (Test umbenannt, Datei unsortiert), „never delays“ ersetzt, `NOT_RUNNING` in `ipc.md`, Debug-Log nach Schicht (`matched_by_layer`) |
| **P8-N5**: Testlücken | **weitgehend behoben** | Thread-Schleife (`the_thread_follows_the_clock_and_the_requests`), Panic, Panic-Neustart, feindliche Dateien, echte `policy.toml`, meine Tests übernommen. Offen (zugegeben): WinHTTP unter Windows; Property-Test der Simulation mit Community-Schicht. |

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `ebcda12` (`dev`, enthält `9efe4f3`).
- **Lints:**
  - `cargo clippy --workspace --all-targets -- -D warnings` → Exit 0;
  - `cargo clippy -p tessera-daemon -p tessera-settings -p tessera-cli --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → Exit 0;
  - `cargo fmt --all -- --check` → sauber.
- **Tests:** `cargo test -p tessera-core -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-ipc -p tessera-settings` → **965 passed**, 0 failed, 11 ignored.
- **Property-Tests:** `PROPTEST_CASES=600 cargo test -p tessera-daemon --lib random_desktop_sessions` → bestanden.
- **Release-Messungen** (`--release --test-threads 1`):
  - die übernommenen Tests `crates/daemon/tests/review_p8a1.rs`: 11 bestanden, Werte siehe oben;
  - meine `measure_*`-Tests.
- **Echte Datei:** `git clone --depth 1` des Community-Repos (Stand 15.10.2026):
  - 63 127 Byte, 226 Anwendungen, 368 Regeln, 0 übersprungen;
  - 424 Bedingungen, 37 Regex, 414 KiB kompiliert;
  - Kompilieren 5.9 ms (Projekttest) bzw. 9.4 ms mit Konvertierung (eigener Test), Auswertung 5.0 µs je Fenster;
  - 105 `ignore`-Regeln betreffen nur einen Teil einer Anwendung (Klasse oder Titel), 69 davon bei Anwendungen mit bekannter `exe`.
- **Eigene Tests:** `review-tests/phase-8-attempt-2.rs`, für den Lauf temporär als Kindmodul von
  `crates/daemon/src/manager/tests.rs` eingebunden, dazu `regex` als temporäre Dev-Abhängigkeit
  des Daemons für den Vergleich. **10 Tests:**
  - 4 `ok_*` bestehen:
    - Wiederverwendung der Schicht bei Reload samt `overridden`;
    - Differenztest gegen `regex` (798 feste Fälle);
    - Zufallsmuster (3 000 Fälle);
    - unveränderte Größengrenze.
  - 4 `bug_*` schlagen erwartungsgemäß fehl (P8v2-M1, P8v2-N1, P8v2-N2, P8v2-N3).
  - 2 `measure_*`: die echte Datei und die schmalen `ignore`s der echten Datei.
  - rustfmt ist für die Datei sauber.
- **Code gelesen:** Kern (`rules.rs`, `wm/mod.rs`, `wm/commands.rs`), Konfiguration
  (`community.rs`, Migration), Daemon (`community.rs`, `manager.rs`, `store.rs`, `win/http.rs`),
  Settings, CLI, Doku und CHANGELOG. Die Windows-Teile habe ich nur gelesen und für Windows mit
  clippy geprüft.
- **Aufräumen:** Der Produktcode ist unverändert (`Cargo.lock`, `crates/daemon/Cargo.toml` und
  `manager/tests.rs` zurückgesetzt), das Target-Verzeichnis ist gelöscht.

## Stärken
- **Saubere Lösung von P8-H1 an der richtigen Stelle:**
  - Was zählbar ist, wird vor jeder Arbeit gezählt.
  - Was nur kompiliert messbar ist, wird je Regel gemessen und gedeckelt.
  - Download und Cache durchlaufen denselben Pfad.
  - Der Manager tauscht nur einen `Arc`.
- **Geteilte Basisschicht:** `RuleSet::with_base` macht Reload, Laufzeitregeln und Panic-Neustart
  billig. Die Generationen schützen vor doppelter oder veralteter Anwendung im Normalfall.
- **Transparenz für den Benutzer:**
  - `overridden` in IPC, CLI, UI und Log;
  - `preparing` im Status;
  - übersprungene Regeln mit Grund;
  - die Verhaltensänderung steht ausdrücklich im CHANGELOG.
- **Robuster Updater:** Panic-Schutz mit Fehlerstatus, Gesamtfrist, Backoff nur aus regulären
  Prüfungen, verwaiste Temporärdateien werden gelöscht. Uhr und HTTP sind Traits, die
  Thread-Schleife ist ohne Netz getestet.
- **Kein Regressionsrisiko beim Regex-Wechsel:** gleiche Syntax-Optionen und gleiche Grenze für
  konfigurierte Regeln. Mein Differenztest belegt das.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**P8v2-M1 – Eine Platzierungsregel hebt auch schmale Community-`ignore`s der Anwendung auf (Dialoge, Popups, Plug-in-Fenster)**
- Fundstelle:
  - `crates/core/src/rules.rs:964-967`: die Aufhebung in `evaluate_from`, unabhängig davon, was die Community-Regel eingrenzt;
  - `crates/core/src/rules.rs:327-339`: `implies_management`;
  - Doku `docs/configuration.md:659-664`, `CHANGELOG.md:36-43`.
- **BESTÄTIGT** (`bug_placement_rule_lifts_a_narrow_community_ignore`):
  - Die Community ignoriert bei „IntelliJ IDEA“ nur die Dialoge (`class = "SunAwtDialog"`).
  - Die häufigste Benutzerregel ist `exe = "idea64.exe"` mit `workspace = "code"`. Sie hebt dieses `ignore` mit auf.
  - Im Daemon wird ein solches Dialogfenster gekachelt, wenn die Heuristik es annimmt (nicht besessen, mit Titelleiste, größenveränderbar). Gerade für solche Fenster gibt es die Community-Regel.
  - `overridden` nennt es nicht, weil das Beispiel-Fenster der Community-Regel keine `exe` hat.
- **Echte Datei** (`measure_narrow_ignores_of_the_real_file`):
  - 105 `ignore`-Regeln betreffen nur Klassen oder Titel einer Anwendung.
  - Bei 69 davon kennt die Datei die `exe`. Alle 69 hebt eine Regel `exe = "<exe>", workspace = …` auf.
  - Nur 32 davon stehen in `overridden`: die, deren Community-Regel selbst eine `exe`-Bedingung hat.
  - Beispiele: CLion, GoLand, IntelliJ, JetBrains Client (`SunAwtDialog`), Photoshop (`PSDialogBox`), Ableton (Plug-in-Fenster), AutoCAD (`Afx:` u. a.), Google Earth Pro, Fork, HxD, FreeTube (Bild im Bild).
- Einordnung:
  - Gegenüber Tessera *ohne* Community-Regeln ist das keine Verschlechterung.
  - Gegenüber Versuch 1 schon, und für eine sehr häufige Konfiguration: Anwendung auf ihren Workspace. Die Korrekturen der Community für Dialoge gehen dort still verloren.
  - Die Doku verspricht nur, dass die Regel „the window“ verwaltet. Dass alle Fenster der Anwendung gemeint sind, auch die von der Community ausdrücklich ausgenommenen, steht nirgends.
- Fix: Ein `ignore` nur aufheben, wenn es die ganze Anwendung betrifft. Das heißt: Die
  Benutzerregel grenzt jedes Feld ein, das die Community-Regel eingrenzt (z. B. hat die
  Community-Regel nur eine `exe`-Bedingung). Schmalere Community-`ignore`s bleiben; wer sie
  aufheben will, nutzt `action = "manage"` oder `exclude`. Dazu einen Test mit einer
  Dialog-Regel und einen Satz in der Doku.

### Niedrig

**P8v2-N1 – `overridden` ist unvollständig: Das Beispiel-Fenster übersieht Benutzerregeln mit weiteren Bedingungen**
- Fundstelle: `crates/config/src/community.rs:403-468` (`example_window`, `overridden_by`, insbesondere `449-450`).
- **BESTÄTIGT** (`bug_overridden_misses_a_rule_with_more_conditions`):
  - Die Benutzerregel ist `exe = "zoom.exe"`, Titel enthält „Meeting“, `workspace = "chat"`.
  - Sie hebt das Zoom-`ignore` für Meeting-Fenster auf, steht aber nicht in `overridden`. Das Beispiel-Fenster hat einen leeren Titel.
  - Dasselbe gilt für die 37 nicht gelisteten Fälle aus P8v2-M1.
- Der Status, auf den Doku, CLI und UI für „your rules win“ verweisen, ist damit lückenhaft. Er
  zeigt nicht alle Community-Regeln, die tatsächlich überschrieben werden.
- Fix: Statt eines einzelnen Beispiels prüfen, ob sich die Bedingungen beider Regeln
  überschneiden können. Mindestens sollte das Beispiel-Fenster die leeren Felder mit den Werten
  aus der Benutzerregel füllen, und zwar je Benutzerregel.

**P8v2-N2 – `enabled = false` bietet die zuvor ignorierten Fenster nicht erneut an**
- Fundstelle: `crates/daemon/src/manager.rs:1357-1361` (`clear_community_rules` beim Reload), `1428-1438`, `739-744` (`rescan` nur bei nicht leerer vorheriger Schicht).
- **BESTÄTIGT** (`bug_disabling_leaves_ignored_windows_unmanaged`):
  - Nach dem Abschalten ist die Schicht leer.
  - Das sichtbare Fenster, das die Community ignoriert hatte, bleibt unverwaltet, bis es neu angezeigt wird.
  - `clear_community_rules` ruft `manage_unmanaged_windows` nicht auf. Die leere Schicht, die der Updater danach schickt, gilt als „unverändert“ und löst ebenfalls nichts aus.
- Bei `exclude` funktioniert dasselbe (Projekttest).
- Die Doku sagt allgemein „a visible window they no longer ignore … is managed“ (`docs/configuration.md:681-682`).
- Der Projekttest prüft nach dem Abschalten nur `community_rules().is_empty()`.
- Fix: In `clear_community_rules` die unverwalteten Fenster anbieten, wenn die alte Schicht nicht leer war, und den Test um die Fenster ergänzen.

**P8v2-N3 – Eine Schicht, die beim Abschalten schon unterwegs war, wird danach angewendet**
- Fundstelle: `crates/daemon/src/manager.rs:1399` (Generationsvergleich), `1428-1438` (`clear_community_rules` behält die Generation).
- **BESTÄTIGT** mit einer eingespielten Nachricht (`bug_a_layer_in_flight_applies_after_disabling`):
  - Der Updater hat eine neue Version geschickt (Download fertig), bevor er `Configure(enabled = false)` sieht.
  - Der Manager hat beim Reload schon abgeschaltet und wendet sie trotzdem an, weil ihre Generation neuer ist.
  - Die nächste, leere Version des Updaters entfernt sie wieder, mit Neuangebot.
  - Dazwischen werden Fenster freigegeben und neu verwaltet; ihre Anordnung geht verloren.
- Das Zeitfenster ist klein: Ein Download muss während des Reloads fertig werden.
- Fix: `Msg::CommunityRules` verwerfen, solange die Konfiguration die Regeln abschaltet. Oder
  der Manager merkt sich, für welche `Configure`-Anfrage eine Version gebaut wurde (es gibt schon
  `configures`/`configured`).

## Priorisierte Fix-Liste
1. **P8v2-M1:** Platzierungs- und Darstellungsregeln heben nur `ignore`s auf, die die ganze Anwendung betreffen. Dazu Test (Dialog-Regel) und Doku.
2. **P8v2-N1:** `overridden` über die Überschneidung der Bedingungen bestimmen, oder das Beispiel-Fenster mit den Werten der Benutzerregel ergänzen.
3. **P8v2-N2:** Beim Abschalten unverwaltete sichtbare Fenster erneut anbieten; Test um die Fenster ergänzen.
4. **P8v2-N3:** Versionen ignorieren, die vor dem Abschalten gebaut wurden.
5. **Optional:** ein Mess-Test der Zeit je Fensterauswertung mit ungünstigeren Mustern als `\w+ {i}`, oder die Doku-Aussage „a few milliseconds“ auf das Gemessene beschränken. Dazu der zugegebene Windows-Test für WinHTTP und eine Simulation mit Community-Schicht.

## Begründung der Note
Der Versuch behebt den Befund, an dem Versuch 1 gescheitert ist, gründlich und an der richtigen
Stelle:
- ein Budget, das Download und Cache gleich behandelt;
- Kompilieren nur im Updater;
- eine geteilte, unveränderliche Schicht, die Reload, Laufzeitregeln und Panic-Neustart
  wiederverwenden;
- ein begrenzter Startwartepunkt.

Meine Messungen bestätigen alle Zahlen des Projekts. Mein Differenztest zeigt, dass der Wechsel
auf `regex-automata` die konfigurierten Regeln nicht verändert. Auch die niedrigen Befunde sind
abgearbeitet, und die Tests sind erheblich besser.

Gegen eine höhere Note steht vor allem P8v2-M1. Die Lösung von P8-M1 hebt auch die gezielten
Community-Ausnahmen für Dialoge und Popups auf, sobald der Benutzer eine Anwendung auf einen
Workspace legt. Das betrifft in der echten Datei 69 Regeln, mehr als die Hälfte davon still.
Dazu kommen drei niedrige Befunde, zwei davon im Abschaltpfad.

Rechnerisch ergibt sich **8.60 ≈ 8.6**, knapp über der Schwelle von 8.5. Die Phase ist
bestanden. P8v2-M1 sollte vor dem Release behoben werden, da die Funktion standardmäßig an ist.

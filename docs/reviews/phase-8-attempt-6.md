# Review Phase 8 – Community-Regeln (Versuch 6, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Phase-8-Teil von `ee8907f` („Close the low findings of phases 1, 3, 8 and 10“) auf
`dev` (Stand `9ae6702`): P8v5-N1 und P8v5-N2 aus `phase-8-attempt-5.md`. Geändert sind
`crates/core/src/rules.rs` (`compile_rule`, `PROFILE_PLACES`, `place_probes`, `profile_root`,
`profile_probes`, `Probes::new`, zwei Unit-Tests, das Orakel des Property-Tests),
`docs/configuration.md` und CHANGELOG; die Reviewer-Tests aus Versuch 5 sind als
`crates/daemon/tests/review_p8a5.rs` übernommen. Kriterien, Gewichte und Format sind die der
Versuche 1 bis 5. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **P8v5-N1 ist behoben.** Auf der echten Datei hebt eine Kopie der Bedingungen jedes der 168
  `ignore`s es jetzt auf (vorher blieb Ableton Live); vor dem Commit schlug der übernommene Test
  fehl, danach ist er grün.
- **P8v5-N2 ist behoben.** Die Probe installiert ihre Programme zusätzlich im Profil des
  angemeldeten Nutzers (`USERPROFILE`, `APPDATA`, `LOCALAPPDATA`) und in jedem Profil, das eine
  `path`-Bedingung nennt. Ordner von Profilen heben Zooms `ignore` für jeden Nutzernamen nicht
  mehr auf; ein Ordner von Zoom im Profil nennt die Anwendung weiter.
- **P8v4-N1 hält für alle Formen aus Versuch 4 und 5:** `class != ""`, `class != "Shell_TrayWnd"`,
  `title != ""`, `class ~ ".*"`, zwei Negationen, negierte `exe` mit negiertem Titel heben 0 von
  168 auf.

Neu gefunden habe ich **einen niedrigen Befund**, eine Nebenwirkung des Fixes von P8v5-N1:
- **P8v6-N1:** Die neue Regel gilt in beide Richtungen. Eine **eingegrenzte Titelbedingung**
  lässt jetzt eine **negierte Klasse** zählen. Eine Stilregel „Fenster mit ` - ` im Titel, außer
  Chrome“ hebt damit 66 von 143 geprüften `ignore`s auf (vorher 11, so viele wie ohne die
  Ausnahme), darunter alle `ignore`s nur nach Klasse (JetBrains-Dialoge, `#32770`, Office-`_WwB`).
  Eine Ausnahme macht die Regel also enger und lässt sie zugleich mehr aufheben.

Rechnerisch **8.81 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.6 | Beide Befunde behoben und auf der echten Datei bestätigt (Kopien: 0 von 168 bleiben; Profilordner: kein Aufheben für `me`, `Some One` und den echten Nutzer). P8v4-N1 hält für alle negierten Formen ohne positive Bedingung. Abzug: P8v6-N1, eine neue Lücke in derselben Heuristik, die erst der Fix öffnet (vorher 11, jetzt 66 aufgehobene `ignore`s für dieselbe Regel). |
| Feature-Vollständigkeit | 20 % | 9.1 | Unverändert vollständig; Kopien von Community-Regeln wirken jetzt ausnahmslos, Programme im eigenen Profil (Zoom, Discord, VS Code User) sind als Anwendung erkennbar. |
| Testqualität & Abdeckung | 15 % | 8.8 | Je Befund ein Unit-Test im Kern, Reviewer-Tests übernommen und zu Positivtests umgebaut (Zusicherungen der Gegenrichtung), alle früheren Tests (`review_p8a1` bis `p8a5`) grün, Property-Test mit 20 000 Fällen grün. Lücken: Das Orakel des Property-Tests wurde der neuen Regel nachgeführt (`narrow & 0b1101`, `rules.rs` Test-Modul) und kann P8v6-N1 deshalb nicht finden; kein Test mit eingegrenztem Titel und negierter Klasse gegen ein `ignore` nur nach Klasse. |
| Performance / geringe Last | 10 % | 9.0 | Siehe Messwerte: Kompilieren und `overridden_by` im Rauschen gleich. Die Probe kennt je nach Umgebung bis zu sechs Orte mehr (Pfade des eigenen Profils), `profile_probes` baut je Pfadbedingung höchstens sechs Werte. |
| Codequalität | 10 % | 8.7 | `place_probes` und `PROFILE_PLACES` vermeiden doppelte Listen; `profile_root` ist klein und getestet (Laufwerk, ohne Laufwerk, ohne führenden Backslash, Groß/Klein). Abzüge: Das Ergebnis der Kompilierung hängt jetzt von Umgebungsvariablen ab (`Probes` liest `USERPROFILE` u. a. einmal pro Prozess); die Bedingung `narrowed != 0` ist eine Zeile, die mehr freigibt, als ihr Kommentar beschreibt (P8v6-N1). |
| Dokumentation | 10 % | 8.9 | `configuration.md:689-712`, Doc-Kommentar von `Rule::covers` und CHANGELOG beschreiben beide Änderungen genau und mit Beispielen. Die Doku beschreibt die Regel sogar korrekt („a condition on the class or title“), nennt aber nicht, dass damit ein Titel eine negierte Klasse trägt. |

Gewichtet: 0.35·8.6 + 0.20·9.1 + 0.15·8.8 + 0.10·9.0 + 0.10·8.7 + 0.10·8.9
= 3.010 + 1.820 + 1.320 + 0.900 + 0.870 + 0.890 = **8.81 ≈ 8.8**

## Status der Befunde aus Versuch 5
| Befund | Status | Beleg |
|---|---|---|
| **P8v5-N1**: Kopie eines `ignore`s aus Klasse und negiertem Titel hebt es nicht auf | **behoben** (Nebenwirkung P8v6-N1) | `rules.rs:957-963` (`narrowed != 0` statt nur `exe`/`path`); Unit-Test `a_negated_condition_counts_next_to_a_narrowed_class_or_title`; `review_p8a5.rs` `a_copy_of_an_ignore_with_a_negated_title_and_a_class_lifts_it` und `probe_copies_of_the_community_ignores_on_the_real_file` (echte Datei: 0 von 168 bleiben). Gegen `ee8907f~1` gemessen: beide Tests rot (1 von 168 bleibt, Ableton Live). |
| **P8v5-N2**: Ordner im Profil des echten Nutzers gelten als Name einer Anwendung | **behoben** | `rules.rs:566-620` (`PROFILE_PLACES`, `place_probes`, `profile_root`, `profile_probes`), `:644-666` (Profil des Nutzers aus der Umgebung), `:784-785` (Profil-Probe je Pfadbedingung); Unit-Test `a_folder_of_a_user_profile_does_not_name_an_application`; `review_p8a5.rs` `a_folder_of_a_users_profile_does_not_name_an_application` (`me`, `Some One`, `tobia`); mein `ok_folders_of_profiles_do_not_name_an_application` (auch `C:\Users\`, `\Users\`, kleingeschrieben ohne Laufwerk). Gegen `ee8907f~1`: rot. |
| **P8v4-N1** (Versuch 4): negierte Catch-alls heben `ignore`s auf | **bleibt behoben** für alle rein negierten Formen | `review_p8a4.rs` `probe_negated_catch_all_rules_on_the_real_file`: 0 von 168 für alle fünf Formen; `review_p8a5.rs` `ok_negated_catch_alls_stay_broad_also_combined` grün; mein `ok_the_copy_of_ableton_lifts_and_broad_negations_stay_broad` grün. Neue Lücke mit positiver Titelbedingung: P8v6-N1. |
| Zugegeben aus früheren Versuchen (WinHTTP nicht unter Windows ausgeführt, Simulation ohne Community-Schicht, Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend; Laufzeitregeln fehlen in `overridden`/`uncovered`) | **unverändert** | — |

## Messwerte
Release, `measure_compile_and_overridden` aus `review_p8a5.rs` (Median), echte Datei. „Vorher“:
`rules.rs` aus `ee8907f~1` in der Kopie des Workspace; die Läufe „vorher“ lagen unter Fremdlast
(Builds anderer Agenten), die Läufe „nachher“ auf ruhigem Rechner. Zum Vergleich die Werte
„nachher“ aus Versuch 5 (Stand `9b46f1c`).

| Messung | Versuch 5 | vorher, unter Last (3 Läufe) | nachher, ruhig (2 Läufe) |
|---|---|---|---|
| Kompilieren, 200 Regeln mit Pfad-Regex | 47–106 ms | 69–107 ms | 46–49 ms |
| Kompilieren, 200 Regeln mit `path contains` | 0.4–0.9 ms | 0.58–0.60 ms | 0.38–0.39 ms |
| Kompilieren, 200 Regeln mit Titel-Regex | 277–514 ms | 377–513 ms | 273–280 ms |
| Kompilieren, migrierte Datei (368 Regeln) | 8–25 ms | 11–15 ms | 6.7–7.6 ms |
| Kompilieren der Community-Datei | 10–13 ms | 13–17 ms | 9.6 ms |
| `overridden_by`, migrierte Datei | 17–28 ms | 26–35 ms | 16–17 ms |
| `overridden_by`, 200 Pfad-Regex-Regeln | 645–876 ms | 794–1 317 ms | 650–680 ms |
| Auswertung je Fenster, migrierte Datei | 13–28 µs | 22–29 µs | 17 µs |

Eine Regression ist nicht messbar; die Werte „nachher“ liegen im Bereich von Versuch 5. Die
zusätzlichen Probe-Orte (eigenes Profil) und `profile_probes` fallen nicht ins Gewicht.
`overridden_by` mit 200 Pfad-Regexen bleibt bei ~0.65 s (Beobachtung aus Versuch 5, unverändert).

## Ausgeführte Prüfungen
- **Basis:** Worktree mit `git reset --hard dev` auf `9ae6702`; `git show ee8907f` für `rules.rs`,
  `configuration.md`, CHANGELOG und `review_p8a5.rs` (gegen `review-tests/phase-8-attempt-5.rs`)
  gelesen.
- **Echte Datei:** lokale Kopie im Scratchpad (SHA-256 `35d12503…bb0f`, dieselbe wie in Versuch 4
  und 5; nichts heruntergeladen). 73 der 168 `ignore`s haben nur Klassen- und/oder
  Titelbedingungen.
- **Tests im Worktree:**
  - `cargo +1.97.0 test -p tessera-core --locked` → 289 bestanden, 1 ignoriert (`rv3_perf`);
  - `cargo +1.97.0 test -p tessera-daemon --locked` → alle Integrationstests `review_p8a1` bis
    `review_p8a5` grün (11 + 6 + 10 + 9 + 7, 1 ignoriert);
  - `PROPTEST_CASES=20000 … layered_rules_with_coverage_follow_the_oracle` (Release) → grün.
- **Vorher/nachher:** In einer Kopie des Workspace außerhalb des Repositorys (nur `core` und
  `config`) liefen `review_p8a4.rs`, `review_p8a5.rs` und meine
  `review-tests/phase-8-attempt-6.rs` (als `crates/config/tests/…`, Release, `REVIEW_ASC` gesetzt,
  `--include-ignored`) einmal mit `rules.rs` aus `ee8907f` und einmal aus `ee8907f~1`:
  - nachher: `review_p8a4` 9/9, `review_p8a5` 8/8, meine Tests 4 von 5 grün,
    `bug_a_narrowed_title_lets_a_negated_class_lift_ignores_by_class` rot (P8v6-N1);
  - vorher: `review_p8a5` 3 rot (die Befunde N1/N2), mein `bug_*`-Test grün, meine
    `ok_*`-Tests zu N1/N2 rot.
- **Clippy/Format:** `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config
  --all-targets --locked -- -D warnings` sauber; `cargo fmt --all -- --check` sauber.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P8v6-N1 – Eine eingegrenzte Titelbedingung lässt eine negierte Klasse zählen; Stilregeln mit Ausnahme heben `ignore`s nach Klasse auf**
- Fundstelle: `crates/core/src/rules.rs:957-963` (`if narrowed != 0 { narrowed |= if_named; }`)
  zusammen mit `:803` (jede Klassen- oder Titelbedingung, die nicht beide erfundenen Programme
  erfüllt, gilt als eingegrenzt: Probe-Titel sind „Probe“ und „ZZ9 window“, also zählt schon
  `title contains "e"`).
- **BESTÄTIGT** (`review-tests/phase-8-attempt-6.rs`):
  - `bug_a_narrowed_title_lets_a_negated_class_lift_ignores_by_class`: Die Stilregel
    `title contains " - "`, `class != "Chrome_WidgetWin_1"`, `border = false` hebt die
    `ignore`s nach Klasse von IntelliJ (`SunAwtDialog`) und von `#32770` auf, für einen Dialog
    „Settings - my-project“. Dieselbe Regel ohne die Ausnahme hebt keines auf.
  - `probe_narrowed_title_with_negated_class_on_the_real_file` (je `ignore` ein Beispielfenster
    mit ` - ` im Titel): `title contains " - "` allein hebt 11 von 143 auf (nur `ignore`s nach
    Titel), mit `class != "Chrome_WidgetWin_1"` **66 von 143**, mit `title contains "e"` statt
    `" - "` ebenfalls 66. Vor `ee8907f` waren es in allen drei Fällen 11.
- Folge: Für Fenster, auf die beide Bedingungen passen, verwaltet Tessera Dialoge und Popups, die
  die Community ignorieren lässt (Kacheln von JetBrains-Dialogen, Office-Fenstern `_WwB`,
  Standarddialogen). Der Status listet sie als „overridden“, der Nutzer kann es also sehen.
  Niedrig, weil es eine Stilregel mit **positiver** Titelbedingung und einer Klassen-Ausnahme
  braucht; reine Negationen bleiben breit.
- Ursache: Die Regel von P8v5-N1 ist symmetrisch formuliert. Für Ableton reicht „eine
  eingegrenzte **Klasse** trägt einen negierten Titel“; die Gegenrichtung („ein eingegrenzter
  Titel trägt eine negierte Klasse“) ist viel schwächer, weil Titelbedingungen viel leichter als
  eingegrenzt gelten.
- Fix (Vorschlag), eine von zwei Varianten:
  - Ein `ignore` gilt nur als abgedeckt, wenn mindestens eine seiner Bedingungen von einer
    **nicht negierten** Bedingung der Regel eingegrenzt wird; eine negierte Bedingung deckt nur
    ein Feld ab, das im `ignore` ebenfalls negiert oder neben einem positiv abgedeckten Feld steht.
    Für Ableton: Klasse positiv abgedeckt, Titel beidseitig negiert → abgedeckt. Für
    `#32770`: einziges Feld nur durch Negation abgedeckt → nicht abgedeckt.
  - Oder asymmetrisch: `IfNamed` zählt neben `exe`, `path` oder einer eingegrenzten **Klasse**,
    nicht neben einem Titel.
  - Dazu das Orakel des Property-Tests unabhängig von der Implementierung formulieren und einen
    Test „eingegrenzter Titel + negierte Klasse gegen `ignore` nur nach Klasse“ aufnehmen.

### Hinweise ohne Befund
- **Profile in anderer Schreibweise:** Ein regulärer Ausdruck auf das Profil eines **anderen**
  Nutzers (`(?i)^C:\\Users\\other\\AppData\\Roaming\\`) und ein Profil außerhalb von `\Users\`
  (`D:\Profiles\other\AppData\Roaming\`) gelten weiter als Name einer Anwendung
  (`probe_profile_folders_in_other_forms`); das eigene Profil als Regex und
  `\\Users\\[^\\]+\\AppData\\Roaming\\` zählen richtig nicht. `profile_root` liest nur
  wörtliche Bedingungen. Sehr selten, der Status zeigt es.
- **Abhängigkeit von der Umgebung:** Welche Pfade die Probe kennt, hängt jetzt von `USERPROFILE`,
  `APPDATA` und `LOCALAPPDATA` des Prozesses ab, der kompiliert (Daemon, `tesserac check`,
  Einstellungen). Für denselben Nutzer gleich; ein unter einem anderen Konto laufender Prozess
  käme bei Regeln auf das Profil zu einem anderen Ergebnis. Kein praktischer Fall bekannt.

## Begründung der Note
Beide Befunde aus Versuch 5 sind behoben und an der echten Datei vorher/nachher belegt; die
übernommenen Tests sind zu Positivtests mit unveränderter Aussage geworden, die Kompilierzeit
bleibt im Rauschen. Gegen eine höhere Note steht P8v6-N1: Der Fix von N1 öffnet in derselben
Heuristik, die P8v4-N1 schließen sollte, eine neue Lücke, und das nachgeführte Orakel des
Property-Tests kann sie nicht sehen.

Rechnerisch **8.81 ≈ 8.8**, über der Schwelle von 8.5. **BESTANDEN.**

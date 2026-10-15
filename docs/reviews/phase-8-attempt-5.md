# Review Phase 8 – Community-Regeln (Versuch 5, Nachtrags-Review)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird `9b46f1c` („Community rules: negated catch-alls, usual places and shared hosts“) auf
`dev` (Stand `ee82d69`). Der Commit behebt die drei niedrigen Befunde aus
`phase-8-attempt-4.md` (P8v4-N1 bis N3). Geändert sind `crates/core/src/rules.rs` (Probe,
`Narrowing`), `crates/config/src/community.rs` (`exempt_executables`, `HOST_PROCESSES`), Doku,
Schema und CHANGELOG; die Reviewer-Tests aus Versuch 4 sind als `crates/daemon/tests/review_p8a4.rs`
übernommen. Kriterien, Gewichte und Format sind die der Versuche 1 bis 4.

Was gut ist:
- **P8v4-N1 ist behoben.** Eine negierte Klassen- oder Titelbedingung, die beide erfundenen
  Programme erfüllt, zählt nur noch neben einer `exe`/`path`-Bedingung, die die Anwendung nennt
  (`Narrowing::IfNamed`, `rules.rs:727`, `:880`). Auf der echten Datei heben `class != ""`,
  `class != "Shell_TrayWnd"` und `title != ""` keine der 168 `ignore`s mehr auf (vorher 54/54/18).
  Auch Kombinationen zweier Negationen und eine negierte `exe` neben einem negierten Titel bleiben
  breit (eigener Test).
- **P8v4-N2 ist behoben.** Die Probe kennt jetzt neun übliche Orte, alle Laufwerkswurzeln und eine
  Netzfreigabe (`rules.rs:557-600`). Ordnerbedingungen in anderer Schreibweise (klein, ohne
  abschließenden Backslash, als Regex mit `(?i)`, Laufwerks-Regex) zählen nicht; ein Ordner von
  Zoom zählt (eigener Test).
- **P8v4-N3 ist behoben.** Auf der echten Datei ergibt `exclude = ["MaxxAudioPro"]` eine leere
  Ausnahmeliste: MaxxAudioPro wird verwaltet, der Rechner bleibt ignoriert;
  `exclude = ["ApplicationFrameHost.exe"]` nimmt den Host wie dokumentiert ganz heraus.
- **Die übernommenen Reviewer-Tests sind nicht aufgeweicht:** Die `bug_*`-Rümpfe sind unverändert,
  hinzugekommen sind die Prüfungen `lifted == 0` bzw. `lifted.is_empty()` und die angepasste Zählung
  geteilter Hosts.
- **Kompilieren bleibt schnell:** Ein Matching-Cache pro Bedingung für alle Probe-Werte; die
  Probe bricht ab, sobald beide Programme akzeptiert sind.

Neu gefunden habe ich **zwei niedrige Befunde** und eine Beobachtung zur Performance, die schon
vor dem Commit bestand:
- **P8v5-N1:** Eine eigene Regel mit genau den Bedingungen eines Community-`ignore`s aus Klasse
  und negiertem Titel (Ableton Live) hebt es nicht mehr auf, weil eine Klasse nicht als „nennt
  die Anwendung“ zählt.
- **P8v5-N2:** Die Probe liegt im Profil `C:\Users\Public`. Ein Ordner im Profil des echten
  Nutzers (`C:\Users\me\AppData\Roaming\`) gilt als Name einer Anwendung.

Rechnerisch ergibt sich 8.99 ≈ **9.0**. Die Phase bleibt bestanden.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Alle drei Befunde an der richtigen Stelle behoben und auf der echten Datei bestätigt (0 von 168 aufgehoben für alle breiten Formen aus Versuch 4; `exclude` für MaxxAudioPro richtig). Keine Regression im Fensterverhalten (Daemon-Suite und Simulation grün). Abzug: zwei niedrige Ränder der Heuristik (P8v5-N1: Klasse plus negierter Titel; P8v5-N2: Profil des Nutzers). |
| Feature-Vollständigkeit | 20 % | 9.1 | Unverändert vollständig; `exclude` hat jetzt eine klare Regel für Host-Prozesse, mit dokumentiertem Ausweg (Host-`exe` nennen). Laufzeitregeln fehlen weiter im Status (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 9.0 | Je Befund ein Unit-Test im Kern bzw. in `community.rs`, das Orakel des Property-Tests folgt der neuen Regel für negierte Klassen, die Reviewer-Tests sind übernommen und verschärft. Lücken: kein Test für eine Kopie eines `ignore`s mit Klasse und negiertem Titel (P8v5-N1), Ordner nur unterhalb von `C:\Users\Public` (P8v5-N2), weiterhin keine Laufzeitschranke für `overrides`. |
| Performance / geringe Last | 10 % | 9.1 | Kompilieren eigener Regeln im Rauschen gleich: 200 Pfad-Regexe 47–58 ms vorher, 47–106 ms nachher; 200 `path contains` 0.15 ms → 0.4–0.9 ms (mehr Probe-Pfade, absolut vernachlässigbar); 200 Titel-Regexe 280–340 ms vorher wie nachher; migrierte Datei 8–25 ms. Auswertung je Fenster unverändert (13–28 µs mit 368 eigenen Regeln). Beobachtung (schon vorher so, kein neuer Befund): `overridden_by` mit 200 Pfad-Regex-Regeln dauert 0.65–0.88 s, vor wie nach dem Commit. |
| Codequalität | 10 % | 8.7 | `Narrowing` macht die drei Fälle explizit, die Probe-Werte werden einmal gebaut (`OnceLock`) und vorab kleingeschrieben, der Cache je Bedingung ist sauber. Abzüge: `HOST_PROCESSES` ist eine fest verdrahtete Liste; die Nachbarprüfung in `exempt_executables` (`i.wrapping_sub(1)`) ist knapp lesbar; die Probe-Pfade bleiben Konstanten statt aus der Umgebung abgeleitet (P8v5-N2). |
| Dokumentation | 10 % | 8.9 | `configuration.md`, Schema und CHANGELOG beschreiben alle drei Änderungen genau, auch die Grenze „ein eigener Ordner mit mehreren Programmen zählt“. Ungenau: Die Liste „AppData\Local, AppData\Roaming …“ legt nahe, dass auch der volle Pfad im eigenen Profil nicht zählt (P8v5-N2); dass eine Klasse den negierten Titel nicht „trägt“, folgt nur indirekt aus „names the application (`exe = …`)“ (P8v5-N1). |

Gewichtet: 0.35·9.0 + 0.20·9.1 + 0.15·9.0 + 0.10·9.1 + 0.10·8.7 + 0.10·8.9 = 3.150 + 1.820 + 1.350 + 0.910 + 0.870 + 0.890 = **8.99 ≈ 9.0**

## Status der Befunde aus Versuch 4
| Befund | Status | Beleg |
|---|---|---|
| **P8v4-N1**: Negierte Klassen-/Titelbedingungen zählen immer als Abdeckung | **behoben** (Nebenwirkung P8v5-N1) | `rules.rs:702-729` (`narrows` → `IfNamed`), `:880-882`; Kern-Test `a_negated_class_or_title_counts_only_with_the_application_named`; `review_p8a4.rs` (`bug_a_negated_catch_all_…` grün, `probe_negated_catch_all_rules_on_the_real_file` mit `lifted == 0`); eigener `ok_negated_catch_alls_stay_broad_also_combined`. |
| **P8v4-N2**: Probe kennt nur zwei Ordner | **behoben** (Rest P8v5-N2) | `rules.rs:557-600` (9 Orte, `C:\`–`Z:\`, `\\server\share`); Kern-Test `a_path_condition_for_a_usual_place_does_not_name_an_application`; `probe_broad_folders_outside_the_probe_folders` grün; eigener `ok_usual_places_in_other_spellings_do_not_name_an_application`. |
| **P8v4-N3**: `exclude` nimmt geteilte Host-Prozesse heraus | **behoben** | `community.rs:244-290` (`HOST_PROCESSES`, Mehrfachnennung); Test `excluding_an_entry_does_not_exempt_a_shared_host_process`; eigener `ok_excluding_maxxaudiopro_on_the_real_file` (echte Datei: `exempt = []`, Rechner `Some(Ignore)`, MaxxAudioPro `None`). |
| Zugegeben aus früheren Versuchen (WinHTTP nicht unter Windows ausgeführt, Simulation ohne Community-Schicht, Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend) | **unverändert** | — |

## Messwerte
Release, Arbeitsrechner mit parallel laufenden Builds anderer Agenten (Rauschen deutlich über
±20 %). Echte Datei vom 15.10.2026 (SHA-256 `35d12503…bb0f`, dieselbe wie in Versuch 4).
„Vorher“: `rules.rs` und `community.rs` vorübergehend auf `9b46f1c^` zurückgesetzt, danach
wiederhergestellt; dieselbe Testdatei.

| Messung | vorher (2 Läufe) | nachher (3 Läufe) |
|---|---|---|
| Kompilieren, 200 Regeln mit Pfad-Regex | 47–58 ms | 47–106 ms |
| Kompilieren, 200 Regeln mit `path contains` | 0.15 ms | 0.4–0.9 ms |
| Kompilieren, 200 Regeln mit Titel-Regex | 282–337 ms | 277–514 ms |
| Kompilieren, migrierte Datei (368 Regeln) | 8–10 ms | 8–25 ms |
| Kompilieren der Community-Datei | 10–11 ms | 10–13 ms |
| `overridden_by`, migrierte Datei | 17–20 ms | 17–28 ms |
| `overridden_by`, 200 Pfad-Regex-Regeln | 645–706 ms | 645–876 ms |
| Auswertung je Fenster, migrierte Datei | 17–21 µs | 13–28 µs |

Die Ausreißer nach oben liegen in einem einzigen Lauf mit hoher Fremdlast (alle Zeilen dieses
Laufs, auch die unveränderten Titel-Regexe, waren 1.5–2-mal langsamer). Eine messbare Regression
gibt es nicht.

## Ausgeführte Prüfungen
- **Basis:** Worktree mit `git reset --hard dev` auf `ee82d69`.
- **Diff gelesen:** `git show 9b46f1c` vollständig (Kern, Config, Doku, Schema, CHANGELOG,
  `review_p8a4.rs` gegen `review-tests/phase-8-attempt-4.rs`).
- **Echte Datei:** lokale Kopie im Scratchpad (nichts heruntergeladen). Ausgewertet:
  `ApplicationFrameHost.exe` ist das einzige von zwei Einträgen genannte Programm; kein weiterer
  Eintrag nennt einen der `HOST_PROCESSES`. 17 Bedingungen sind negiert (`DoesNot…`), davon nur
  eine ohne `exe` (Ableton Live).
- **Tests:**
  - `cargo +1.97.0 test -p tessera-daemon` (Debug) → 207 + 11 + 6 + 10 + 9 bestanden, 0
    fehlgeschlagen (die Review-Tests dieser Runde ausgefiltert);
  - `REVIEW_ASC=… cargo +1.97.0 test -p tessera-daemon --test review_p8a4` (echte Datei) → 9
    bestanden: alle breiten Formen heben 0 von 168 auf; 189 von 189 Einträgen mit eigener `exe`
    nehmen sie beim Ausschluss heraus, 2 Einträge nennen nur einen geteilten Host;
  - `PROPTEST_CASES=20000 cargo +1.97.0 test -p tessera-core --release layered_rules_with_coverage`
    → bestanden (Orakel mit der neuen Regel für negierte Klassen);
  - Simulation des Daemons `random_desktop_sessions_{hide,minimize}` mit je 25 000 Fällen
    (Release) → bestanden;
  - `cargo +1.97.0 clippy -p tessera-daemon -p tessera-config -p tessera-core -p tessera-settings
    --all-targets --locked -- -D warnings` → sauber; `cargo fmt --all -- --check` sauber;
  - eigene Tests `review-tests/phase-8-attempt-5.rs` (für den Lauf
    `crates/config/tests/review_p8a5.rs`, Release, `REVIEW_ASC` gesetzt): 7 bestanden, 1 `bug_*`
    schlägt erwartungsgemäß fehl (P8v5-N1).
- **Aufräumen:** temporäre Testdatei aus der Crate entfernt, Produktcode unverändert.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P8v5-N1 – Eine Kopie eines `ignore`s aus Klasse und negiertem Titel hebt es nicht auf**
- Fundstelle: `crates/core/src/rules.rs:727` (`Field::Class | Field::Title if negated =>
  Narrowing::IfNamed`), `:880` (nur `exe`/`path` machen `IfNamed` gültig).
- **BESTÄTIGT** (`bug_a_copy_of_an_ignore_with_a_negated_title_and_a_class_does_not_lift_it`,
  `probe_copies_of_the_community_ignores_on_the_real_file`):
  - Der Eintrag „Ableton Live“ ignoriert `class = "Ableton Live Window Class"` mit
    `title` *does not contain* „Ableton“ (alle Dialoge der App). Eine eigene Regel mit genau diesen
    Bedingungen und `action = "float"` lässt das `ignore` stehen: Die Klasse ist eingegrenzt
    (`Yes`), der negierte Titel nur `IfNamed`, und eine Klasse zählt nicht als Nennung der
    Anwendung.
  - Auf der echten Datei hebt für **167 von 168** `ignore`s eine Kopie ihrer Bedingungen sie auf;
    die Ausnahme ist Ableton Live.
  - Mit zusätzlicher `exe` klappt es; der Status listet den Fall als „still ignored“, der Nutzer
    sieht ihn also.
- Die Regel „negiert zählt nur mit Nennung der Anwendung“ ist für Stilregeln richtig. Eine
  eingegrenzte Klasse nennt die Anwendung aber genauso gut wie eine `exe`.
- Fix: `IfNamed` gelten lassen, sobald irgendein anderes Feld der Regel eingegrenzt ist (`narrowed
  != 0` vor dem Zusammenführen), oder die Grenze in der Doku nennen.

**P8v5-N2 – Ordner im Profil des echten Nutzers gelten als Name einer Anwendung**
- Fundstelle: `crates/core/src/rules.rs:568-571` (Probe-Pfade unter `C:\Users\Public\…`);
  Doku `docs/configuration.md:689-696`.
- **BESTÄTIGT** (`probe_a_folder_of_the_users_profile_counts_as_an_application`): Eine Stilregel
  mit `path starts_with` `C:\Users\me\`, `C:\Users\me\AppData\` oder
  `C:\Users\me\AppData\Roaming\` hebt Zooms Ganz-Anwendungs-`ignore` auf, wenn Zoom an seinem
  Standardort `AppData\Roaming` liegt. `contains "\AppData\Roaming\"` hält dagegen.
- Gering: Stilregeln für alle Programme eines Profils sind selten. Die Doku zählt `AppData\Roaming`
  aber zu den „usual places“, und der volle Pfad ist die naheliegende Schreibweise.
- Fix: die Probe zusätzlich im Profil des angemeldeten Nutzers anlegen (`%USERPROFILE%`,
  `%LOCALAPPDATA%`, `%APPDATA%` beim ersten Gebrauch lesen), oder in der Doku sagen, dass ein
  Pfad mit dem eigenen Profil wie ein eigener Ordner zählt.

### Hinweise ohne Befund
- **Zwei ausgeschlossene Einträge, die dasselbe Programm nennen:** `exclude = ["Tool", "Tool
  Pro"]` nimmt `tool.exe` nicht heraus (es gilt als geteilt), eine Klassenregel eines dritten
  Eintrags bleibt für seine Fenster. Das entspricht der Doku („unless it is named itself“), und
  die echte Datei hat keinen solchen Fall; der Ausweg ist `exclude = ["tool.exe"]`.
- **`overridden_by` mit vielen Pfad-Regexen** (0.65–0.88 s für 200 Regeln) war schon vor dem
  Commit so. Es läuft im Updater-Thread und verzögert nur die erste Schicht; mit üblichen
  Konfigurationen (migrierte Datei: 17–28 ms) unkritisch.

## Begründung der Note
Der Commit behebt alle drei Befunde aus Versuch 4 so, wie es der Bericht vorgeschlagen hatte, und
bestätigt jede Behebung an der echten Datei. Tests, Doku, Schema und CHANGELOG sind nachgezogen,
die übernommenen Reviewer-Tests verschärft statt aufgeweicht, die Kompilierzeit bleibt im
Rauschen. Gegen eine höhere Note stehen zwei niedrige Ränder der Abdeckungsheuristik (P8v5-N1,
N2), die jeweils einen seltenen, im Status sichtbaren Fall betreffen.

Rechnerisch **8.99 ≈ 9.0**, über der Schwelle von 8.5. Die Phase bleibt bestanden.

## Was offen bleibt
- P8v5-N1 und N2 (niedrig).
- Laufzeitregeln fehlen in `overridden`/`uncovered` (dokumentiert).
- Zugegeben aus früheren Versuchen: WinHTTP nicht unter Windows ausgeführt, Simulation ohne
  Community-Schicht, Fenster, die eine neue Version nicht mehr schweben lässt, bleiben schwebend.

# Review Phase 1 – tessera-core (Versuch 10, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Kernteile von `dbc1382`, auf `dev` zusammengeführt (Stand `03af3c6`):
- die Verhaltensänderung bei Regeln nach der Meldung des Nutzers: `action = "float"` legt nur
  noch fest, *wie* ein Fenster verwaltet wird, nicht *ob*; `manage` mit `geometry` oder
  `sticky = true` verwaltet ein sonst abgelehntes Fenster schwebend;
- P1v9-N1 (`maximized_in_guard`, `apply_positions`);
- P1v9-N2 (`run_ops4_delays`, die neuen Property-Tests `rv4_random_sessions_delays_*`, ein
  nächtlicher Schritt mit `RV4_DELAYS`).

Die Daemon-Seite bewertet `phase-3-attempt-8.md`, die Stapel-Gruppen `phase-13-attempt-4.md`,
die Community-Regeln `phase-8-attempt-8.md`. Kriterien, Gewichte und Format sind die der Versuche 5
bis 9. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **Die Verhaltensänderung bei `float` ist richtig.**
  - Sie behebt den gemeldeten Fall: Bei der Regel des Nutzers (`exe = "chrome.exe"`, `float`,
    Geometrie 99 × 99 px bei 1/1, Monitor „Media“, Arbeitsbereich „Chrome“, `enforce = "initial"`)
    schwebt das Hauptfenster. Download-Blase, Menüs und Benachrichtigungen bleiben unverwaltet und
    unberührt.
  - Sie entspricht komorebi: `floating_applications` erzwingt dort keine Verwaltung, nur
    `manage_rules` (`managed_override` in `window_is_eligible`).
  - Die Migration (`floating_applications` → `float`, `manage_rules` → `manage`) bildet die
    Bedeutung jetzt genauer ab als vorher.
  - Vor der Änderung zog `float` jedes passende Fenster in die Verwaltung, auch geschichtete
    Fenster ohne die Option `layered`.
- **Bild im Bild:** Nach den bekannten Fensterstilen schweben die Fenster von Chrome und Firefox
  auch mit `float` allein. Das Doku-Beispiel mit `manage` ist eine Absicherung, siehe den eigenen
  Abschnitt.
- **P1v9-N1 und P1v9-N2 sind behoben.**
- **Alle 14 Property-Läufe mit je 300 000 Fällen sind grün:** die 10 regulären Tests, darunter
  die neuen `rv4_random_sessions_delays_*`, und 4 Läufe mit `RV4_DELAYS`. Dazu ist
  `layered_rules_with_coverage` mit 20 000 Fällen grün.
- **Neu, Niedrig (P1v10-N1):** `manage` und eine spätere Regel mit `float`, nur `geometry` oder
  nur `sticky = true` für dasselbe Fenster lassen ein Fenster, das die Heuristik ablehnt,
  unverwaltet. In umgekehrter Reihenfolge schwebt es. Betroffen ist auch eine migrierte
  komorebi-Konfiguration mit `manage_rules` und `floating_applications` für dasselbe Fenster;
  komorebi verwaltet es schwebend. Die Community-Variante ist P8v8-N1.

Rechnerisch **8.86 ≈ 8.9**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Der gemeldete Fehler ist an der Ursache behoben (`classify`); P1v9-N1 sauber gelöst. 14 × 300 000 Fälle grün, mit und ohne Verzögerungen. Abzug: P1v10-N1 (`float` aus einer späteren Regel hebt die erzwungene Verwaltung eines `manage` auf; Ergebnis abhängig von der Reihenfolge). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | `float` hat jetzt die Bedeutung von komorebis `floating_applications`. `manage` + `geometry`/`sticky` ersetzt, was `float` vorher nebenbei konnte. Kleiner Abzug: Die Kombination aus `manage_rules` und `floating_applications` bildet Tessera nur in einer Regel ab (P1v10-N1). |
| Testqualität & Abdeckung | 15 % | 8.8 | P1v9-N2 behoben: Die acht Regressionstests und die übernommenen `p1v9_*` laufen mit festen Verzögerungen, die Property-Tests mit Verzögerungen laufen in jedem Lauf, nachts zusätzlich `rv4_random_sessions_ext` mit `RV4_DELAYS`. `tests_float.rs` prüft den Fall des Nutzers. Abzug: Kein Test kombiniert `manage` mit einer zweiten Regel, die `float` setzt. |
| Performance / geringe Last | 10 % | 9.0 | Eine Menge mehr (`maximized_in_guard`) und eine Bedingung in `apply_positions`; vernachlässigbar. |
| Codequalität | 10 % | 8.9 | `maximized_in_guard` wird an allen Stellen gepflegt (`update_info`, `restore_native`, `forget`) und ist kommentiert. In `classify` kommen `forced` und `floating` aus verschiedenen Quellen: die Aktion aus der letzten Regel, `geometry`/`sticky` aus allen. Das ist die Ursache von P1v10-N1. |
| Dokumentation | 10 % | 8.9 | Aktionstabelle, Absatz mit dem Chrome-Beispiel, Doc-Kommentare von `RuleAction` und Schema stimmen überein; CHANGELOG unter „Behaviour of existing configurations“ und „Fixed“. Abzug: Dass `manage` mit einer `geometry` aus einer *anderen* Regel jetzt schwebt statt gekachelt wird und dass eine spätere Float-Regel ein `manage` aufhebt, steht nirgends. |

Rechnung: 0.35·8.8 + 0.20·8.9 + 0.15·8.8 + 0.10·9.0 + 0.10·8.9 + 0.10·8.9
= 3.080 + 1.780 + 1.320 + 0.900 + 0.890 + 0.890 = **8.86 ≈ 8.9**

## Status der Befunde aus Versuch 9
| ID | Status | Nachweis |
|---|---|---|
| P1v9-N1 (Niedrig) | **behoben** | `update_info` merkt sich ein Fenster, das während der Wächterzeit sichtbar maximiert gemeldet wird (`crates/core/src/wm/events.rs:87-97`); `apply_positions` positioniert es während der Wächterzeit nicht (`wm/mod.rs:1616-1626`). Aufgeräumt bei einer Meldung „nicht maximiert“ (`events.rs:79`), in `restore_native` (`mod.rs:927`) und in `forget` (`mod.rs:1083`). Kommt die Meldung des Entmaximierens, setzt der Zweig „war maximiert, jetzt nicht“ (`events.rs:144-150`) das Fenster neu. Bleibt es maximiert, bekommt es nach der Wächterzeit den Marker. Test `p1v9_rv4_delays_maximized_again_during_the_guard_is_not_moved_into_a_tile` (mein Fall aus Versuch 9) grün. |
| P1v9-N2 (Niedrig) | **behoben** | `run_ops4_delays` schaltet die Verzögerungen fest ein (`tests_rv4.rs:810-812`); alle acht `p1v8_rv4_delays_*` und die `p1v9_*`-Fälle nutzen es. Ein Skript über alle Kerntests findet keinen Test mehr, der `Delay`, `TimeJump` oder `SpawnBatched` über `run_ops4` ohne Verzögerungen laufen lässt. Neue Property-Tests `rv4_random_sessions_delays_hide/_minimize` (`tests_rv4.rs:974-982`) laufen in jedem `cargo test`. Nachts zusätzlich ein Schritt mit `RV4_DELAYS` (`.github/workflows/nightly.yml:42-48`). |
| `check_invariants` nur in Tests | **unverändert** | nicht Gegenstand. |

## Besonders geprüft: die neue Bedeutung von `float`
- **Code** (`crates/core/src/rules.rs:1656-1700`):
  - `forced` gilt nur noch für `manage`/`tile` und den Befehl `manage`.
  - `floating` gilt für `float` oder für `manage` mit `geometry`/`sticky`.
  - Die Heuristik läuft für alles, was nicht erzwungen ist. Erst danach schwebt das Fenster.
  - Dialoge bleiben schwebend, wie vorher.
  - Die Prüfungen vor der Heuristik (Systemfenster, Kindfenster, erhöhte Rechte, verhüllt,
    unsichtbar, minimiert) sind unverändert.
- **komorebi:** In `window_is_eligible` setzt ein Treffer in `FLOATING_APPLICATIONS` nur
  `debug.matches_floating_applications`. Die Rückgabe hängt von den Stilen und `managed_override`
  ab. Tessera folgt dem jetzt. Unterschiede bleiben bei der Heuristik selbst: Tessera lehnt
  Tool-Fenster, `WS_EX_NOACTIVATE`, Fenster mit Besitzer und Fenster ohne Titel ab. komorebi prüft
  stattdessen `WS_CAPTION` + `WS_EX_WINDOWEDGE`.
- **Der Fall des Nutzers:**
  - Mit dem neuen Code schwebt das Hauptfenster auf „Media“ mit der Regel-Geometrie
    (`tests_float.rs`).
  - Die Blase (Besitzer, kein Aktivieren), Menüs (Tool-Fenster), Benachrichtigungen und
    geschichtete Popups bleiben unverwaltet (`tests_float.rs`, mein
    `p8v8_ok_the_float_rule_of_the_report_leaves_popups_alone`).
  - Nebenbefund außerhalb dieser Prüfung: Die Regel des Nutzers macht auch Chromes Hauptfenster
    99 × 99 px groß. Vermutlich waren Prozent gemeint. `tesserac check` warnt davor
    (`configuration.md:712-715`).
- **Bestehende Konfigurationen** (CHANGELOG, „Behaviour of existing configurations“):
  - Eine Float-Regel für ein Popup, ein Tool-Fenster, ein Fenster ohne Titel oder ein
    geschichtetes Fenster wirkt nicht mehr. Abhilfe ist `manage` mit `geometry`/`sticky`.
  - Nicht genannt: `manage` mit `geometry` oder `sticky = true` schwebt jetzt statt gekachelt
    zu werden, auch wenn die Geometrie aus einer anderen Regel kommt.
- **Migration:** `floating_applications` → `float` und `manage_rules` → `manage` sind
  unverändert, ebenso `applications.json` → `floating`/`manage` (`docs/migration.md:121-122`,
  `:156`). Die Bedeutung passt jetzt besser als vorher. Ausnahme: ein Fenster in beiden Listen
  (P1v10-N1, Migration, daher höchstens Niedrig).
- **Schema:** Die Beschreibungen von `manage`, `tile` und `float` sind neu erzeugt;
  `cargo test -p tessera-config` ist grün, das Schema also aktuell.

## Bild im Bild
Einschätzung nach den bekannten Fensterstilen, nur unter Windows sicher prüfbar:
- **Chrome/Edge:** Das Fenster ist ein Views-Widget vom Typ `TYPE_WINDOW` mit
  `WS_OVERLAPPEDWINDOW`, `remove_standard_frame` und „immer oben“. Es ist kein Tool-Fenster,
  hat keinen Besitzer, ist aktivierbar und in der Größe änderbar. Der Titel ist
  „Picture in picture“. Tesseras Heuristik verwaltet es, also schwebt es auch mit `float` allein.
  Bestätigt wird das indirekt durch komorebi: Dort wirkt eine reine `floating_applications`-Regel
  für Bild im Bild nur, wenn das Fenster komorebis Prüfung besteht.
- **Firefox/Zen:** Ein Fenster der Klasse `MozillaDialogClass` mit dem Titel
  „Picture-in-Picture“, in der Größe änderbar, ohne Besitzer. Es ist kein Popup im Sinne der
  Heuristik, also schwebt es mit `float`, als Dialog ohnehin.
- **Folge:** `manage` im Doku-Beispiel schadet nicht und deckt Browser ab, die das Fenster als
  Tool-Fenster anlegen. Mit den Standard-Einstellungen greift das Beispiel aber bei keinem
  Browser: Firefox ist durch die Community ignoriert, Chromium hat einen anderen Titel
  (P8v8-N2 in `phase-8-attempt-8.md`).

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `03af3c6`; Windows 11, `cargo +1.97.0`, 24
  logische Kerne. Freier Platz auf F: vor den Builds 110 GB.
- **Diffs gelesen:** `git show dbc1382` (Kern: `rules.rs`, `wm/events.rs`, `wm/mod.rs`,
  `tests_float.rs`, `tests_rv4.rs`, `tests_rv8.rs`, `tests_rv9.rs`, `tests_p13v3.rs`; Doku,
  CHANGELOG, Schema, `nightly.yml`); dazu `update_info` (`events.rs:74-158`), `apply_positions`
  (`mod.rs:1590-1640`), `RuleSet::decision`, die Migration.
- **komorebi:** `komorebi/src/window.rs` und `applications.json` vom `master` geladen und gelesen.
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings`
  sauber.
- `tessera-core` (Release, Standardgröße): 363 bestanden, 0 fehlgeschlagen, 1 ignoriert
  (`rv3_perf`). `tessera-config`: alle grün (Schema aktuell).
- **Property-Tests** (Release, `PROPTEST_CASES=300000`, ein Prozess je Test, 14 parallel):
  - `random_sessions_hide` (148 s) und `_minimize` (148 s);
  - `rv3_random_sessions_ext_hide` (131 s) und `_minimize` (137 s);
  - `rv4_random_sessions_ext_hide` (114 s) und `_minimize` (115 s);
  - `rv4_random_sessions_delays_hide` (122 s) und `_minimize` (123 s), neu;
  - `stack_group_random_sessions_hide` (232 s) und `_minimize` (242 s);
  - mit `RV4_DELAYS=1`: `rv4_random_sessions_ext_hide` (118 s), `_minimize` (123 s),
    `rv4_random_sessions_delays_hide` (118 s), `_minimize` (124 s).

  Alle 14 Läufe grün, also 4,2 Mio. Fälle. Dazu
  `layered_rules_with_coverage_follow_the_oracle` mit 20 000 Fällen grün (1,5 s).
- **Eigene Tests:** `review-tests/phase-8-attempt-8.rs`. Dazu gehört der Test zu P1v10-N1,
  `p8v8_bug_manage_and_a_later_float_rule_leave_the_window_unmanaged`. Er ist rot; Ausgabe:
  „manage, geometry: Ignore("tool window"); geometry, manage: Float; manage, float (migrated):
  Ignore("tool window")“. Einbindung und Aufräumen siehe `phase-8-attempt-8.md`.
- **Aufräumen:** `rules.rs` und `tests.rs` zurückgesetzt, `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P1v10-N1 – Eine spätere Regel mit `float` (auch nur `geometry` oder `sticky`) hebt die erzwungene Verwaltung eines `manage` auf**
- Fundstelle: `crates/core/src/rules.rs:1659-1667` (`classify`: `forced` aus der Ergebnis-Aktion,
  `floating` aus `outcome.geometry`/`outcome.sticky` aller Regeln); `:367`
  (`effective_action`); `:1419-1438` (die Aktion der letzten passenden Regel gewinnt).
- **BESTÄTIGT** (`p8v8_bug_manage_and_a_later_float_rule_leave_the_window_unmanaged`), mit einem
  Tool-Fenster von `x.exe`:
  - `manage`, dann eine Regel nur mit `geometry`: `Ignore("tool window")`;
  - eine Regel nur mit `geometry`, dann `manage`: `Float`;
  - `manage`, dann `float`: `Ignore("tool window")`. So sieht eine migrierte
    komorebi-Konfiguration mit dem Fenster in `manage_rules` und `floating_applications` aus.
    komorebi verwaltet es schwebend.
- Vor `dbc1382` schwebte das Fenster in allen drei Fällen. Die Doku beschreibt `manage` mit
  Geometrie in *einer* Regel. Für zwei Regeln gilt „last wins“, das Ergebnis hängt also von der
  Reihenfolge ab. Das widerspricht dem Grundsatz, dass `float` nur das Wie festlegt.
- Folge: Das Fenster bleibt unverwaltet. Abhilfe: `geometry` in die `manage`-Regel schreiben.
- Fix: wie P8v8-N1. Ob ein Fenster erzwungen wird, aus allen passenden Regeln bestimmen (eine
  `manage`/`tile`-Regel genügt). `float` legt nur noch die Art fest. Dazu ein Test mit zwei
  Regeln und eine Zeile im CHANGELOG.

## Nur unter echtem Windows prüfbar
- Die Fensterstile der Bild-im-Bild-Fenster von Chrome, Edge und Firefox (siehe oben).
- Unverändert aus Versuch 9: wie lange Meldungen im beschäftigten Daemon unterwegs sind (Grenze (b)).

## Begründung der Note
`dbc1382` behebt die Meldung des Nutzers an der richtigen Stelle. Die neue Bedeutung von `float`
entspricht komorebi und verhindert, dass Popups, Menüs und Tooltips ganzer Anwendungen verwaltet
werden. P1v9-N1 ist sauber gelöst. P1v9-N2 ist vollständig behoben: Die Fälle mit Verzögerungen
laufen jetzt in jedem Testlauf. 4,2 Mio. Property-Fälle sind grün. Abzug gibt es für einen Randfall
der neuen Bedeutung: `manage` plus eine spätere `float`/`geometry`-Regel (P1v10-N1). Dazu kommt
eine kleine Lücke im CHANGELOG.

Rechnerisch **8.86 ≈ 8.9**. **BESTANDEN.**

# Review Phase 1 – tessera-core (Versuch 5)
**Note: 8.5 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wurde der kommittierte Stand `b7720c3`. Für `crates/core` ist das der Fix-Commit `5afeca9`. Seit dem in Versuch 4 geprüften Stand `9378d26` kamen außerdem `3cf1e36` (Races aus der Desktop-Simulation des Daemons) und `1206a73` (Befehlsreferenz, Alias `eager-focus`) hinzu. Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-1-attempt-5.rs`. Zum Ausführen habe ich sie vorübergehend per `include!` am Ende von `crates/core/src/wm/tests.rs` eingebunden und die Datei danach wiederhergestellt.

**Was die Nachbesserung erreicht hat:**
- **Alle 11 Befunde aus Versuch 4 sind behoben** (1 hoher, 3 mittlere, 7 niedrige), jeweils an der Ursache. Meine 19 Tests aus Versuch 4 sind als Regressionstests übernommen (`tests_rv4.rs`) und grün, ebenso mein erweiterter Harness `run_ops4`.
- **Die Maximize-Marker werden jetzt zentral nachgeführt** (`sync_maximized`). Damit sind der häufige Ablauf aus RV4-2 (maximiertes Fenster minimieren und über die Taskleiste zurückholen), Neustarts mit sichtbaren und versteckten maximierten Fenstern, Workspace-Wechsel und Desktop-Rundreisen in beiden Hiding-Modi korrekt. Das habe ich mit zusätzlichen Tests geprüft.
- clippy (`-D warnings`), 241 Tests und rustdoc (`-D warnings`, auch private Items) sind grün. Der Property-Test in Nightly-Größe (200 000 Fälle; Basis und erweiterter Test aus Versuch 3, je Modus) ist grün. T-2 aus Versuch 4 ist damit erledigt.
- Mein erweiterter Harness besteht **300 000 Fälle je Modus ohne jede Invariantenverletzung, ohne verlorene Fenster und ohne Panics**, wenn man nur das Orakel „ein maximiertes Fenster füllt seinen Monitor“ abschaltet. In Versuch 4 fand er nach 9 bis 3 700 Fällen vier Fehlerklassen.

**Was offen bleibt:**
Mit allen Orakeln findet `rv4_random_sessions_ext_*` (vom Projekt auf `#[ignore]` gesetzt) noch eine Fehlerklasse: ein maximiertes Fenster, das in einer Kachel landet. Die Minimalfälle fallen in zwei Gruppen:
- **Harness-Artefakte:** Fälle, in denen ein Fenster gleichzeitig maximiert *und* im Vollbild ist. Diesen Zustand meldet der Daemon nie (`crates/daemon/src/win/info.rs:126`). Auch das Beispiel, das das Projekt in `docs/reviews/README.md` nennt (Vollbild → native Maximierung → `toggle-maximize`), gehört dazu.
- **Echte Fälle:** Sie brauchen alle einen Neustart von Tessera oder einen Reload, während das betroffene Fenster versteckt ist. Daraus wird **RV5-1 (Niedrig)**.

Dazu kommen zwei kleine Restlücken beim Parken (RV5-2, RV5-3), ein Doku-Rest (D-3) und Testlücken (T-3). **Hohe oder mittlere Befunde habe ich nicht gefunden.**

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Alle Befunde aus Versuch 4 sind an der Ursache behoben. Nightly-Größe grün, 300 000 erweiterte Fälle je Modus ohne Invariantenbruch und ohne Fensterverlust, keine Panics. Alltägliche Maximize-Abläufe sind durch eigene Tests abgesichert. **Rest:** RV5-1 (maximiert in Kachel nach Neustart/Reload, selten, behebbar mit einem Klick), RV5-2 (Minimize-Modus + Desktop + Tray-App), RV5-3 (Parken über Neustart/Monitor-Rundreise). Alle drei sind niedrig. Die in Versuch 4 verlangte strukturelle Garantie „nie ein maximiertes Fenster positionieren“ gilt nur für sichtbare Fenster. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.7 | Neu: Minimierte Fenster sind Teil der Session, das Parken ist vollständiger, `eager-focus` ist als Alias da. Es fehlen weiterhin u. a. `workspace-layout-rule`, `toggle-workspace-float-override`, `workspace-work-area-offset`/fensterbasierte Offsets, `cycle-empty-workspace` und `ensure-workspaces`. Über komorebi hinaus gehen das Parken bei virtuellen Desktops, die Monitor-Rückkehr und die Crash-Recovery. |
| Testqualität & Abdeckung | 15 % | 8.2 | 241 Tests (+32), jeder Befund hat einen Regressionstest, der erweiterte Harness ist übernommen, Nightly-Größe grün. **Aber:** `rv4_random_sessions_ext_*` ist `#[ignore]` und läuft damit weder in CI noch nightly. Dabei würde der Harness mit `RV4_NO_MAXFILL` 300 000 Fälle bestehen. Die README nennt „50 000+ Fälle“, ich fand den ersten Fehler nach 447 bis 161 565 Fällen (Median etwa 25 000). Der Harness erlaubt „maximiert + Vollbild“ gleichzeitig (Artefakte, T-3). `arrangement()` ignoriert weiterhin `scratchpad_visible`. |
| Performance / geringe Last | 10 % | 9.0 | Unverändert gut (Release, 300 Fenster, 200 Regex-Regeln): Titeländerung 29–32 µs, Workspace-Wechsel 40–44 µs, Fokus-Event 5,7–6,3 µs, Laufzeitregel 68–79 µs, `snapshot()` 43–44 µs, `session()` 29–31 µs. `sync_maximized` ist O(Container) pro Reconcile, die Snapshot-Neuberechnung beim Parken O(Fenster²) pro Workspace und damit vernachlässigbar. |
| Codequalität | 10 % | 8.2 | Die Fixes sind gut geschnitten: zentrales `sync_maximized` statt verstreuter Sonderfälle, `park_snapshot`/`locked_order`/`insert_into_arrangement`, `Workspace::reorder_containers`, defensives `place_back`. clippy pedantisch sauber, kein `unwrap` im Produktivcode. **Schwächen:** verrutschter Doc-Kommentar (`update_info` ohne Doku, `note_visibility` mit falscher erster Zeile; `events.rs:61-70`). `check_invariants` läuft weiterhin nur in Tests. Das Zusammenspiel von `parked`/`minimized`/`app_hidden`/`self_hidden` hängt an der Reihenfolge der Verzweigungen in `on_shown` (RV5-2). |
| Dokumentation | 10 % | 8.6 | D-2 ist vollständig behoben: `docs/daemon.md` beschreibt das Parken und die Titelleisten in der Recovery, die Effekt-Reihenfolge in `wm/mod.rs` stimmt. rustdoc ist sauber. **Rest (D-3):** Die Doku von `sync_maximized` verspricht „never positions a window that is still maximized“ (`wm/mod.rs:820-821`), was für versteckte Fenster nicht gilt. `docs/daemon.md:153-158` nennt „same container, stack position“ ohne die Ausnahmen Monitor-Rundreise und Neustart. Der Doc-Kommentar ist verrutscht. Die README untertreibt die Häufigkeit der offenen Fälle. |

Rechnung: 0.35·8.5 + 0.20·8.7 + 0.15·8.2 + 0.10·9.0 + 0.10·8.2 + 0.10·8.6
= 2.975 + 1.740 + 1.230 + 0.900 + 0.820 + 0.860 = **8.525 ≈ 8.5**

## Status der Befunde aus Versuch 4
| ID | Status | Nachweis |
|---|---|---|
| RV4-1 (Hoch) | behoben | `away_from_origin`/`take_if_origin` lassen minimierte und geparkte Fenster außerhalb des Baums (`wm/monitors.rs:429-441`). Ihr Rückkehrort wird auf den wiederhergestellten Workspace umgeschrieben (`monitors.rs:407-425`). `place_back` fügt nie doppelt ein (`events.rs:477-481`). `rv4_returning_monitor_leaves_parked_window_parked` und `rv4_returning_monitor_does_not_duplicate_parked_window` sind grün. `run_ops4` (inkl. Monitorwechsel während des Parkens) läuft 300 000 Fälle je Modus ohne Invariantenverletzung. Nicht umgesetzt: `check_invariants` als `debug_assert`. Rest: Der Stapelplatz geht bei der Monitor-Rundreise verloren (RV5-3). |
| RV4-2 (Mittel) | behoben für die beschriebenen Abläufe (Rest RV5-1) | `sync_maximized` (`wm/mod.rs:820-889`) markiert das vordere, nativ maximierte Fenster jedes Containers, auch versteckte. Ein sichtbares Fenster ohne Marker wird zum Entmaximieren aufgefordert. Grün sind die drei RV4-2-Tests sowie meine `rv5_verify_toggle_maximized_window_minimize_restore_and_restart`, `rv5_verify_fullscreen_and_maximized_window_survive_switches` und `rv5_verify_fullscreen_and_maximized_window_desktop_round_trip_while_away` (beide Modi). Rest: Versteckte maximierte Fenster ohne Marker werden nicht entmaximiert (`mod.rs:864`), siehe RV5-1. |
| RV4-3 (Mittel) | behoben | `update_info` übernimmt bei Meldungen minimierter Fenster weder Rechteck noch Maximize-/Vollbild-Zustand (`events.rs:88-96`). Die drei RV4-3-Tests sind grün; `run_ops4` mit `IconicReport`-Ops ist grün (ohne Maxfill-Orakel 300 000 Fälle). |
| RV4-4 (Mittel) | behoben | Der Park-Snapshot wird bei jedem Parken aus dem aktuellen Baum plus den noch geparkten Fenstern neu gebildet (`events.rs:549-570`). `rv4_two_desktops_keep_the_current_order` ist grün. |
| RV4-5 (Niedrig) | behoben (Rest RV5-2) | Alle vier Teilpunkte sind adressiert: Show eines gecloakten Fensters parkt es (`events.rs:139-148`); eine Minimierung während des Parkens führt zu „minimiert“ (`events.rs:345-356`); `MinimizedFrom::Scratchpad { visible }` (`events.rs:483-490`); Sichtbarkeit nach dem Uncloak (`events.rs:581-582`). Die vier Tests sind grün. Rest: App-Hide/Show eines geparkten Fensters im Minimize-Modus (RV5-2). |
| RV4-6 (Niedrig) | behoben | `restore_locked_from_snapshot`/`locked_order` (`events.rs:948-980`), `Workspace::reorder_containers` (`model.rs:398-413`). `rv4_window_back_from_other_desktop_keeps_locked_neighbour` ist grün. |
| RV4-7 (Niedrig) | behoben | Das Echo des eigenen Hide setzt die gespeicherte Sichtbarkeit (`events.rs:232`, `265`). Grün sind `rv4_own_show_of_a_hidden_window_is_expected`, `rv4_project_property_minimal_case_ext_hide` und der Projekt-Test `rv3_random_sessions_ext_*` mit 200 000 Fällen je Modus. |
| RV4-8 (Niedrig) | behoben | `forget` behält eine entfernte Titelleiste (`wm/mod.rs:940-945`). `toggle-title-bars` gibt sie auch nicht verwalteten Fenstern zurück (`commands.rs:149-166`). `on_destroyed` und `release` verwerfen den Eintrag. `rv4_titlebar_comes_back_after_app_hide_show_cycle` ist grün. |
| RV4-9 (Niedrig) | behoben | `update_info` vergibt den Marker nur an gekachelte Fenster (`events.rs:101-102`). `rv4_maximizing_a_floating_window_keeps_the_tiled_one_maximized` ist grün. |
| RV4-10 (Niedrig) | behoben | Workspaces, auf die minimierte oder geparkte Fenster zeigen, bleiben erhalten (`monitors.rs:101-110`, `489-495`). `rv4_reload_keeps_workspace_of_parked_window` ist grün. |
| RV4-11 (Niedrig) | behoben (Rest RV5-3) | `SessionState::minimized` mit `SessionPlace` (`snapshot.rs:225-261`), `adopt_minimized` (`session.rs:266-308`). `rv4_user_minimized_window_keeps_its_workspace_across_restart` ist grün, ebenso mein `rv5_verify_minimized_window_monitor_round_trip_and_restart` (Monitor-Rundreise plus Neustart). Geparkte Fenster sind weiterhin nicht Teil der Session (RV5-3). |
| D-2 | behoben (Rest D-3) | `docs/daemon.md:149-158` beschreibt das Parken und `docs/daemon.md:106-108` die Titelleisten in der Recovery. Die Effekt-Reihenfolge in `wm/mod.rs:43-44` stimmt mit `reconcile` überein. |
| T-2 | weitgehend behoben (Rest T-3) | Nightly-Größe (200 000 Fälle, Basis plus `rv3_…_ext`, je Modus) ist grün, 51 s. `run_ops4` ist mit Ikon-Rechtecken, Zustandsmeldungen, Cloak-Einzelops, Monitorwechsel während des Parkens und dem Maxfill-Orakel übernommen. Aber `rv4_random_sessions_ext_*` ist `#[ignore]` und `arrangement()` ignoriert `scratchpad_visible`. |

## Ausgeführte Prüfungen
- **Basis-Checks** (sauberer Baum, eigenes `CARGO_TARGET_DIR`):
  - `cargo clippy -p tessera-core --all-targets -- -D warnings` → sauber.
  - `cargo test -p tessera-core` → **241 passed**, 0 failed, 3 ignored (`rv3_perf`, `rv4_random_sessions_ext_hide/_minimize`).
  - `RUSTDOCFLAGS="-D warnings" cargo doc -p tessera-core --no-deps` → sauber. Zusätzlich mit `--document-private-items -D rustdoc::private_intra_doc_links -W missing_docs` → 0 Warnungen.
- **Property-Tests** (Release):
  - `PROPTEST_CASES=200000 … random_sessions` (wie Nightly: `random_sessions_hide/_minimize`, `rv3_random_sessions_ext_hide/_minimize`) → **grün**, 51 s.
  - `PROPTEST_CASES=20000 … rv4_random_sessions_ext_* -- --ignored` → grün (beide Modi).
  - Mit 300 000 bzw. 500 000 Fällen schlägt nur das Maxfill-Orakel fehl. Ich habe acht Läufe gemacht; der erste Fehler kam nach 447, 5 284, 20 636, 24 762, 43 260, 55 646 bzw. 161 565 Fällen. Die Minimalfälle:

    | Minimalfall | Einordnung |
    |---|---|
    | `[Spawn(2), toggle-maximize, Fullscreen(2), Spawn(3), toggle-maximize]` | Artefakt (Fenster maximiert + Vollbild) |
    | `[Spawn(3), Fullscreen(3), NativeMaximize(3), Spawn(4), toggle-maximize]` | Artefakt (der Fall aus der README) |
    | `[Spawn(0), Fullscreen(0), Spawn(10), close-workspace, Monitors(1), NativeMaximize(0), toggle-maximize]` | Artefakt |
    | `[Spawn(0), Spawn(5), Fullscreen(0), NativeMaximize(5), new-workspace, Restart, Reload]` | RV5-1 |
    | `[Spawn(5), Spawn(9), NativeMaximize(5), Spawn(0), stack left, Restart, NativeMaximize(9), unmanage]` | RV5-1 |
    | `[Spawn(11), NativeMaximize(11), Spawn(3), Spawn(5), stack left, Restart, NativeMaximize(5), stack right]` | RV5-1 |
    | `[Spawn(3), Spawn(2), Fullscreen(2), Spawn(0), NativeMaximize(3), new-workspace, DesktopRoundTrip, Reload]` | RV5-1 |
    | `[Spawn(1), Spawn(2), stack left, Cloak(1), AppHide(1), AppShow(1), DesktopRoundTrip]` (Minimize-Modus, Orakel „von Tessera minimiert, aber nicht verwaltet“) | RV5-2 |

  - `RV4_NO_MAXFILL=1`, 300 000 Fälle je Modus → **grün** (61 s).
  - Mit Verzögerungen (`RV4_DELAYS=1`) bleiben nur bekannte Fälle:
    - App-Hide mit ausstehenden Echos im Hide-Modus und Nutzer-Minimierung mit ausstehenden Echos im Minimize-Modus. Beide sind dokumentierte Mehrdeutigkeiten aus Versuch 4.
    - Ein Restart-Fall, der daran liegt, dass `run_ops4` die Recovery-Liste (`tessera_hidden`) bei ausstehenden Echos nicht nachführt. Das ist ein Artefakt meines Harness.
- **Eigene Tests** (`review-tests/phase-1-attempt-5.rs`, vorübergehend eingebunden): 9 Bestätigungen rot, 1 Artefakt-Demonstration (`#[ignore]`, rot), 4 Verifikationen grün. Die Datei nutzt nur vorhandene Hilfsfunktionen und `run_ops4`.
- **Mikro-Benchmark** `rv3_perf` (Release, zwei Läufe, Load-Average etwa 2,4 auf 4 Kernen): Werte siehe Tabelle oben. Gegenüber Versuch 4 gleich bis leicht besser.
- **Daemon gelesen** (nicht bewertet), um Annahmen zu prüfen:
  - Vollbild wird nur gemeldet, wenn das Fenster nicht gezoomt ist (`win/info.rs:126`, `306-316`).
  - `unmaximize` versteckter Fenster wird bis zum Zeigen zurückgestellt (`win/platform.rs:357-371`, `299`, `318-320`).
  - `alive` für die Session-Wiederherstellung enthält alle Fenster der Session, also auch minimierte (`manager.rs:337-344`).

## Stärken
- **Vollständige und gründliche Abarbeitung:** Alle elf Befunde aus Versuch 4 sind an der Ursache behoben, jeder mit dem Test des Reviewers als Regressionstest. Der erweiterte Harness ist übernommen, die Nightly-Größe ist grün.
- **Strukturelle statt punktueller Fix beim Maximieren:** `sync_maximized` gleicht die Marker bei jedem Reconcile mit dem gemeldeten Zustand ab. Das deckt Taskleiste, Desktop-Rückkehr, Neustart und Workspace-Verschiebung gemeinsam ab, und Floating-Fenster bleiben außen vor.
- **Parken ist jetzt belastbar:** Snapshots sind immer aktuell, gesperrte Container kehren an ihren Index zurück, und Minimieren, Verstecken und Scratchpad während des Parkens werden korrekt behandelt. 300 000 Zufalls-Sessions mit einzelnen Cloak-Ops, Monitorwechseln während des Parkens und App-Hides laufen ohne Invariantenbruch.
- **Session vollständiger:** Vom Nutzer minimierte Fenster überleben einen Neustart an ihrem Platz, auch nach einer Monitor-Rundreise.
- **Robustheit im Kernpfad:** Keine Panics, kein `unwrap`, kein Fensterverlust in 1,2 Mio. Zufalls-Sessions dieses Reviews. Die Performance ist unverändert sehr gut.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig
**RV5-1 – Ein maximiertes Fenster kann nach einem Neustart oder Reload weiterhin maximiert in einer Kachel landen (Rest von RV4-2).**
- Fundstellen:
  - `wm/mod.rs:861-865`: `sync_maximized` fordert nur *sichtbare* maximierte Fenster ohne Marker zum Entmaximieren auf. Für versteckte Fenster entscheidet die gespeicherte Sichtbarkeit.
  - `wm/mod.rs:1348`: `desired_layout` positioniert dasselbe Fenster in derselben Reconciliation, in der es gezeigt wird.
  - `events.rs:111-124`: Die Show-Meldung gibt ihm danach den Marker („wer zuletzt meldet, gewinnt“). Der bisherige Inhaber wird entmaximiert, und das neue bleibt in Kachelgröße. Als Markierter wird es nie mehr positioniert.
  - `session.rs:246-256` und `sync_maximized` markieren nach einem Neustart nur sichtbare bzw. vordere Fenster.
- **BESTÄTIGT:**
  - `rv5_stacked_maximized_window_after_restart`: `a` ist maximiert, liegt aber bei `(0, 28, 500×772)`. Der Marker zeigt auf `a`, `b` ist nicht mehr maximiert.
  - `rv5_case_hide_fullscreen_restart_reload`, `rv5_case_minimize_stack_restart_unmanage`, `rv5_case_minimize_fullscreen_desktop_reload`: Minimalfälle von `run_ops4`.
- Szenario:
  1. Ein mit `toggle-maximize` maximiertes Fenster liegt versteckt hinter einem anderen im Stack.
  2. Tessera wird neu gestartet (Crash-Recovery, Update).
  3. Der Nutzer maximiert ein anderes Fenster desselben Workspace und holt danach das gestapelte nach vorn.

  Ein ähnlicher Weg: ein Reload oder Neustart, während ein Workspace mit einem Vollbild- und einem maximierten Fenster versteckt ist.
- Warum nur „Niedrig“:
  - Jeder echte Minimalfall braucht einen Neustart oder Reload *und* zwei maximierte bzw. Vollbild-Fenster auf einem Workspace.
  - Alltägliche Abläufe sind grün: Minimieren/Wiederherstellen, Workspace-Wechsel, Desktop-Rundreisen in beiden Modi, `toggle-maximize` über einen Neustart.
  - Es gibt keinen Invariantenbruch und keinen Fensterverlust. Ein Doppelklick auf die Titelleiste oder `toggle-maximize` behebt den Zustand.
- **VERMUTET (Plattform):** Ohne Neustart könnte derselbe Weg je nach Timing der zurückgestellten Entmaximierung im Daemon auftreten (`platform.rs:318-320`). Der Harness wendet `Unmaximize` sofort an und deckt das nicht ab.
- Fix:
  - In `sync_maximized` auch versteckte, nativ maximierte Fenster ohne Marker entmaximieren, denn der Daemon stellt das ohnehin zurück. Alternativ im `(false, true)`-Zweig von `update_info` ein Fenster, das gerade in eine Kachel positioniert wurde (`applied`), entmaximieren statt markieren.
  - Den Wächter (`unmaximizing`) für zurückgestellte Entmaximierungen nicht nach 400 ms verfallen lassen, solange das Fenster versteckt ist.

**RV5-2 – Minimize-Modus: App-Hide und App-Show eines geparkten Fensters führen zur Freigabe des von Tessera minimierten Fensters.**
- Fundstellen:
  - `events.rs:258-279`: `on_hidden` trägt das geparkte, von Tessera minimierte Fenster in `app_hidden` ein.
  - `events.rs:132-137`: `on_shown` kehrt bei geparkten, gecloakten Fenstern früh zurück, bevor `app_hidden` geleert wird (`events.rs:149-152`).
  - `wm/mod.rs:894-910`: Kommt das Fenster zurück und ist vorn in seinem Container, gibt `release_app_hidden` es frei. Es bleibt minimiert und unverwaltet.
- **BESTÄTIGT:** `rv5_minimize_hiding_app_show_while_on_other_desktop` und `rv5_case_minimize_app_hide_show_while_parked` (Orakel „window 0x2 was minimized by Tessera but is no longer managed“, nach 1 155 Fällen).
- Folge: Das Fenster verliert seinen Platz und bleibt minimiert in der Taskleiste. Wiederherstellen verwaltet es neu. Das betrifft nur den Nicht-Standardmodus zusammen mit virtuellen Desktops und Tray-Apps.
- Fix: Im Park-Zweig von `on_shown` bei `info.flags.visible` `app_hidden` (und `known_visible`) nachführen, bevor zurückgekehrt wird.

**RV5-3 – Parken: Der Platz geht über einen Neustart und eine Monitor-Rundreise verloren.**
- **Neustart:** `session()` speichert geparkte Fenster nicht (`session.rs:89-115`). Nach einem Neustart wird ein Fenster eines anderen Desktops beim Uncloak wie ein neues Fenster verwaltet. **BESTÄTIGT:** `rv5_parked_window_keeps_its_place_across_restart`: `[[a],[b],[c]]` statt `[[a,c],[b]]`.
- **Monitor-Rundreise:** `reattach_monitor` merkt sich für das zweite Fenster eines Containers den Index des *gerade gebauten* Containers (`monitors.rs:343`), und für den neuen Workspace gibt es keinen Park-Snapshot. Das Fenster kommt als eigener Container an Index 0 zurück. **BESTÄTIGT:** `rv5_parked_stack_window_returns_to_its_stack_after_monitor_round_trip`: `[[c],[a],[b]]` statt `[[a,c],[b]]`. Der Monitor stimmt, wie dokumentiert.
- **Rückkehr bei abgestecktem Monitor:** Kommt ein geparktes Fenster zurück, während sein Monitor fehlt, landet es auf dem fokussierten Monitor ohne `origin`. Beim Wiederanstecken bleibt es dort, während die Fenster seines Workspace zurückkehren. **BESTÄTIGT:** `rv5_parked_window_back_while_monitor_away_follows_its_workspace`.

**D-3 – Doku-Reste.**
- `events.rs:61-70`: Der Doc-Kommentar von `update_info` steht jetzt über `note_visibility`. `update_info` ist undokumentiert, und `note_visibility` beginnt mit „Stores fresh window information …“.
- `wm/mod.rs:820-821`: „so that Tessera never positions a window that is still maximized“ gilt nicht für versteckte Fenster (RV5-1).
- `docs/daemon.md:153-158`: „the same workspace, container, stack position and order“ gilt nicht nach einem Neustart oder einer Monitor-Rundreise (RV5-3). Das sollte als Einschränkung erwähnt werden.
- `docs/reviews/README.md:29`: „findet bei 50 000+ Fällen“ untertreibt die Häufigkeit (erster Fehler nach 447 bis 161 565 Fällen). Das genannte Beispiel ist ein Harness-Artefakt (siehe T-3).

**T-3 – Testlücken.**
- `rv4_random_sessions_ext_*` ist als Ganzes `#[ignore]` (`tests_rv4.rs:929`, `935`) und läuft damit weder in CI noch nightly. Regressionen der RV4-Klassen (Invarianten, Parken, Ikon-Rechtecke) würden nicht automatisch gefunden. Mit `RV4_NO_MAXFILL=1` wäre der Test grün und CI-tauglich.
- Der Harness erlaubt einen Zustand, den der Daemon nie meldet: `NativeMaximize` auf ein Vollbildfenster und `Fullscreen` auf ein maximiertes (`tests_rv4.rs:828-842`, `tests.rs:3522-3536`). Drei von sieben Maxfill-Minimalfällen sind solche Artefakte. Sie verdecken die echten Fälle; der Harness sollte die Flags exklusiv halten.
- `Effect::Unmaximize` wirkt im Harness auch auf versteckte Fenster sofort. Die Zurückstellung im Daemon und damit die Variante von RV5-1 ohne Neustart ist nicht abgebildet.
- `arrangement()` vergleicht `scratchpad_visible` weiterhin nicht (offen aus T-2). `check_invariants` läuft nicht als `debug_assert` im Produktivpfad.

## Empfehlungen (nicht bestehensrelevant)
1. RV5-1: auch versteckte, nativ maximierte Fenster ohne Marker entmaximieren (oder positionierte Fenster nicht markieren); den Wächter für zurückgestellte Entmaximierungen an die Sichtbarkeit koppeln.
2. RV5-2: `app_hidden` im Park-Zweig von `on_shown` nachführen.
3. RV5-3: geparkte Fenster wie minimierte in die Session aufnehmen; in `reattach_monitor` für geparkte Stapelfenster einen Park-Snapshot des wiederhergestellten Workspace anlegen.
4. T-3: Den Harness exklusiv „maximiert xor Vollbild“ halten, `rv4_random_sessions_ext_*` ohne `#[ignore]` in die Nightly-CI aufnehmen (bis RV5-1 behoben ist, mit `RV4_NO_MAXFILL`) und die README korrigieren.
5. D-3: den Doc-Kommentar von `update_info` wiederherstellen und die Garantien in `sync_maximized` und `docs/daemon.md` präzisieren.

## Begründung der Note
**Warum 8.5 (bestanden):**
- Alle Befunde aus Versuch 4 sind nachweislich und an der Ursache behoben, darunter der hohe Invariantenbruch RV4-1 und die drei mittleren Befunde.
- Die Nachbesserung ist strukturell: Maximize-Marker werden zentral abgeglichen, Park-Snapshots sind immer aktuell, minimierte Fenster sind Teil der Session.
- Der Property-Test des Projekts ist in Nightly-Größe grün. Mein schärferer Harness läuft 300 000 Fälle je Modus ohne Invariantenbruch, Fensterverlust oder Panic, sobald das Maxfill-Orakel aus ist.
- Die verbleibenden Befunde sind niedrig:
  - RV5-1 braucht einen Neustart oder Reload plus zwei maximierte bzw. Vollbild-Fenster auf einem Workspace und ist mit einer Aktion behebbar.
  - RV5-2 betrifft nur den Minimize-Modus zusammen mit virtuellen Desktops und Tray-Apps.
  - RV5-3 betrifft Komfort über Neustart und Monitor-Rundreise hinweg.
- clippy, rustdoc und die Performance sind auf hohem Niveau.

**Warum nicht höher:**
- Die in Versuch 4 geforderte Garantie „nie ein maximiertes Fenster in eine Kachel“ ist nur für sichtbare Fenster erreicht (RV5-1).
- Der erweiterte Property-Test ist nicht in CI, und seine Restfälle sind in der README zu optimistisch beschrieben.
- Der Harness erzeugt unrealistische Zustände, die echte Fälle verdecken.
- Bei der Feature-Abdeckung gegenüber komorebi fehlen weiterhin einige Befehle.

Die gewichtete Rechnung ergibt 8.525, gerundet **8.5**. Das erreicht die Schwelle von 8.5: **BESTANDEN**.

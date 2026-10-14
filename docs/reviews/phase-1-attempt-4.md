# Review Phase 1 – tessera-core (Versuch 4)
**Note: 8.0 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wurde der kommittierte Stand `9378d26` (Branch `claude/windows-window-manager-multimonitor-c4z0gh`). Für `crates/core` ist das der Fix-Commit `90529a9`; dazu kommen die seit dem in Versuch 3 geprüften Stand `d62e291` hinzugekommenen Commits `594ff32` (Vollbild) und `4ebf0cd` (Titelleisten). Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-1-attempt-4.rs`. Zum Ausführen habe ich sie vorübergehend per `include!` in `crates/core/src/wm/tests.rs` eingebunden und die Datei danach wiederhergestellt.

**Was die Nachbesserung erreicht hat:**
- **Alle 15 Befunde aus Versuch 3 sind im Code adressiert**, jeweils mit Regressionstest. Meine Tests aus Versuch 3 wurden unverändert übernommen, die Ausnahmen im Harness entfernt.
- Der Basis-Property-Test besteht **1 000 000 Fälle je Hiding-Modus** (289 s). clippy (`-D warnings`), 209 Tests und rustdoc (`-D warnings`) sind grün.
- Laufzeitregeln werden jetzt inkrementell kompiliert: 8,3 ms → ca. 0,1 ms pro `float-rule` bei 200 Regex-Regeln und 300 Fenstern.
- Neu hinzugekommen sind die Titelleisten-Entfernung (`titlebar = false`, `toggle-title-bars`), die Behandlung von Vollbildfenstern und das Parken von Fenstern auf anderen virtuellen Desktops.

**Was neu gefunden wurde:**
Ich habe den erweiterten Harness des Projekts nochmals erweitert (`run_ops4`). Neu sind:
- einzelne Cloak/Uncloak-Ops (ein Fenster wird auf einen anderen Desktop verschoben und zurückgeholt);
- App-Hides geparkter Fenster;
- die Ikon-Rechtecke, die Windows für minimierte Fenster meldet;
- die Zustandsmeldungen, die der Daemon nach einer Maximierung schickt;
- optional verzögerte Echos.

Drei neue Orakel prüfen:
- Ein von der Anwendung verstecktes Fenster wird nie von Tessera gezeigt.
- Floating-Fenster behalten eine plausible Größe.
- Ein nativ maximiertes, gekacheltes Fenster füllt seinen Monitor.

Der erweiterte Harness findet vier Fehlerklassen, jede nach höchstens etwa 3 700 Fällen. Mit gezielten Unit-Tests habe ich **1 hohen, 3 mittlere und 7 niedrige** neue Befunde bestätigt (20 rote Unit-Tests, 1 roter Property-Test).

**Zusätzlich scheitert der eigene erweiterte Property-Test des Projekts** (`rv3_random_sessions_ext_hide`) nach 160 196 erfolgreichen Fällen eines 300 000-Fälle-Laufs. Der Nightly-Lauf mit 200 000 Fällen wird daher oft rot sein.

Die Schwerpunkte:
- **RV4-1 (Hoch):** Ein Monitor, der zurückkommt, holt geparkte Fenster zurück in den Baum. Das bricht die Invariante: Das Fenster steht doppelt im Baum, und nach dem Schließen bleibt eine leere Geisterkachel.
- **RV4-2 (Mittel, Standardmodus):** Ein maximiertes Fenster, das der Nutzer minimiert und wiederherstellt, wird maximiert in eine Kachel geschoben.
- **RV4-3 (Mittel, Minimize-Modus):** Das Ikon-Rechteck (-32000, -32000) wird als Fensterrechteck gespeichert.
- **RV4-4 (Mittel):** Park-Snapshots veralten und stellen alte Anordnungen wieder her.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 7.3 | Alle Befunde aus Versuch 3 sind behoben, 1 Mio. Basisfälle je Modus sind grün, es gibt keine Panics. **Neu:** 1 hoher Befund (Invariantenbruch bei Monitor-Rückkehr und geparkten Fenstern), 3 mittlere (maximiert in Kachel im Standardmodus, Ikon-Rechteck im Minimize-Modus, veraltete Park-Snapshots), 7 niedrige. Die neuen Fehler sitzen in den neuen Pfaden (Parken, Maximize-Tracking) und teilweise in den Fixes selbst (`release_misplaced_maximized` vertraut `info.rect`). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.7 | Neu: Titelleisten-Entfernung inkl. Toggle, Vollbild-Erkennung, Parken bei virtuellen Desktops (über komorebi hinaus), Reload nach Namen. Es fehlen weiterhin u. a. Layout-Regeln zur Laufzeit (`workspace-layout-rule`), `toggle-workspace-float-override`, `workspace-work-area-offset`/fensterbasierte Offsets, `cycle-empty-workspace`, `ensure-workspaces` und `eager-focus`. |
| Testqualität & Abdeckung | 15 % | 7.8 | 209 Tests, Regressionstest zu jedem Befund aus Versuch 3, Nightly-CI. **Aber:** Der eigene erweiterte Property-Test ist bei Nightly-Größe rot (siehe T-2). Der Harness bildet weder Ikon-Rechtecke noch die Zustandsmeldung nach `Effect::Maximize`, Monitorwechsel während des Parkens oder das Cloaking versteckter Fenster ab. Mein Harness findet RV4-1/2/3/5 nach 9 bis 3 718 Fällen. |
| Performance / geringe Last | 10 % | 9.0 | P-1 ist behoben (ca. 0,1 ms statt 8,3 ms pro Laufzeitregel). Gemessen unter Fremdlast (Load-Average 9 auf 4 Kernen): Titeländerung 32–46 µs, Workspace-Wechsel 38–44 µs, No-op 0,01–0,02 µs. Die Mehrarbeit pro Reconcile (Maximize-/App-Hidden-Scan, Titelleisten) ist O(n). |
| Codequalität | 10 % | 8.0 | clippy pedantisch sauber, kein `unwrap` im Produktivcode, saubere Hilfsfunktionen (`place_back`, `insert_by_snapshot`). **Schwächen:** Der neue Zustand `parked` wird nicht überall berücksichtigt (`take_if_origin`). Maximize-Tracking hängt an der Event-Reihenfolge (`update_info` vor `restore_minimized`). `check_invariants` läuft nur in Tests (kein `debug_assert` im Daemon). `#[allow(clippy::too_many_arguments)]` ist geblieben. |
| Dokumentation | 10 % | 8.2 | rustdoc mit `-D warnings` (auch private Items, `missing_docs`) ist sauber, D-1 ist behoben. **Neu falsch (D-2):** `docs/daemon.md:142-148` beschreibt noch das alte Verhalten bei virtuellen Desktops. Die Effekt-Reihenfolge in `wm/mod.rs:43-44` stimmt für Stackbars nicht. Die Recovery-Beschreibung nennt die Titelleisten nicht. |

Rechnung: 0.35·7.3 + 0.20·8.7 + 0.15·7.8 + 0.10·9.0 + 0.10·8.0 + 0.10·8.2
= 2.555 + 1.740 + 1.170 + 0.900 + 0.800 + 0.820 = **7.985 ≈ 8.0**

## Status der Befunde aus Versuch 3
| ID | Status | Nachweis |
|---|---|---|
| NEU-1 | behoben (Nebenwirkung RV4-3) | `release_misplaced_maximized` (`wm/mod.rs:816-842`) läuft bei jedem Reconcile. `rv3_move_workspace_to_monitor_with_maximized_window`, `rv3_swap_workspaces_with_maximized_window` und `maximized_window_on_no_monitor_is_released` sind grün, mein `rv4_verify_fullscreen_window_follows_moved_workspace` ebenfalls. Weil die Prüfung `info.rect` vertraut, verliert der Minimize-Modus Maximierungen (RV4-3). |
| NEU-2 | behoben | `adopt` prüft mit `minimized = false` (`wm/session.rs:251`), App-Hides werden übernommen (`session.rs:272`). `rv3_session_restore_with_minimize_hiding` und mein `rv4_verify_restart_minimize_hiding` sind grün. |
| NEU-3 | behoben, mit neuen Lücken (RV4-1, RV4-4, RV4-5, RV4-6) | Parken statt Vergessen (`events.rs:188-192`, `433-471`), Rückkehr per `place_back`/`insert_by_snapshot` (`events.rs:395-429`, `790-819`). `rv3_virtual_desktop_switch_minimize_hiding`, `rv3_virtual_desktop_switch_keeps_layout` und `desktop_round_trip_keeps_locked_container_index` sind grün. |
| NEU-4 | behoben (Nebenwirkung RV4-10) | `reconcile_workspaces` ordnet nach Namen zu und behält nicht leere, nicht konfigurierte Workspaces (`wm/monitors.rs:408-450`). `rv3_reload_after_move_workspace_keeps_names` ist grün. |
| NEU-5 | behoben | `hidden_windows` und `shutdown_effects` schließen vom Nutzer minimierte Fenster aus (`wm/mod.rs:431-433`, `543-549`). `rv3_shutdown_keeps_user_minimized_windows_minimized` ist grün. |
| NEU-6 | behoben | `UNMAXIMIZE_GUARD_MS = 400` (`wm/mod.rs:81`), `update_info` speichert den gemeldeten Zustand (`events.rs:65-72`). `rv3_user_maximize_shortly_after_unmaximize_is_tracked` ist grün. |
| NEU-7 | behoben | `MinimizedFrom::Sticky/Scratchpad` (`wm/mod.rs:151-167`). `rv3_minimized_sticky_window_stays_sticky` ist grün. |
| NEU-8 | behoben | `elsewhere` in `desired_layout` (`wm/mod.rs:1261-1275`), Drag ohne Tiling (`events.rs:641-661`). `rv3_window_on_non_tiling_workspace_of_other_monitor` und `drag_from_non_tiling_workspace_to_another_monitor` sind grün. |
| NEU-9 | behoben | Stabile `WorkspaceUid` (`model.rs`, `events.rs:403-413`). `rv3_minimized_window_restores_on_its_own_monitor` ist grün. |
| N-6 | behoben | `app_hidden`, `release_app_hidden` und `released_minimized` (`events.rs:214-221`, `123-134`, `wm/mod.rs:847-863`). `rv3_n6_app_hide_show_of_tessera_minimized_window` und `released_app_hidden_window_is_restored_when_shown_again` sind grün, die Ausnahme im Harness ist entfernt. |
| D-1 | behoben (neue Mängel D-2) | Der Kommentar in `expect_show` nennt jetzt `SW_SHOWNA` (`wm/mod.rs:936-940`). Die Doku von `hidden_windows` und `restore_session` ist korrigiert. Die Race-Condition im Minimize-Modus ist in `docs/daemon.md` beschrieben. Die *Logik* von `expect_show` ist allerdings fehlerhaft (RV4-7). |
| P-1 | behoben | `RuleSet::push`/`evaluate_from` (`rules.rs`), `cmd_add_rule` (`commands.rs:597-616`): 8 323 µs → ca. 90–112 µs. Mein `rv4_verify_incremental_rules_match_full_evaluation` zeigt, dass das Ergebnis der vollständigen Auswertung entspricht, auch mit Titelregeln nach Titeländerungen. |
| R-1 | behoben | `clear-workspace-rules` entfernt auch Regeln mit Namensziel (`commands.rs:155-163`). `clear_workspace_rules_removes_named_rules_too` ist grün. |
| T-1 | weitgehend behoben (Rest T-2) | Erweiterter Property-Test mit nativer Maximierung, Reload, Restart und Desktop-Rundreise, Orakel für von Tessera minimierte Fenster, realistisches `SW_MAXIMIZE` und realistische Drags. Nightly-CI läuft mit 200 000 Fällen. Der erweiterte Test ist aber bei dieser Größe rot (T-2). |

## Ausgeführte Prüfungen
- **Basis-Checks** (sauberer Baum, `CARGO_TARGET_DIR=/tmp/review-p1v4-target`):
  - `cargo clippy -p tessera-core --all-targets -- -D warnings` → sauber.
  - `cargo test -p tessera-core` → **209 passed**, 0 failed, 1 ignored (`rv3_perf`).
  - `RUSTDOCFLAGS="-D warnings" cargo doc -p tessera-core --no-deps` → sauber. Zusätzlich mit `--document-private-items -D rustdoc::private_intra_doc_links -W missing_docs` → 0 Warnungen.
- **Property-Tests des Projekts** (Release-Binary, Fehler-Persistenz außerhalb des Repos):
  - `PROPTEST_CASES=1000000 … random_sessions_` (Basis, beide Modi) → **grün**, 289 s.
  - `PROPTEST_CASES=300000 … random_sessions` → **`rv3_random_sessions_ext_hide` rot nach 160 196 Fällen**. Minimalfall: `[Spawn(6), Monitors(1), Cmd(74) workspace-rule, Monitors(2), Spawn(0), Cmd(8) stack left, Cmd(33) move-to-monitor 1, DesktopRoundTrip]` (siehe RV4-7).
  - Zweiter Lauf `rv3_random_sessions_ext_minimize` 300 000 → grün (68 s).
  - Der erste Lauf hat seinen Seed in `crates/core/proptest-regressions/wm/tests.txt` geschrieben. Ich habe die Datei zurückgesetzt.
- **Eigene Tests** (`review-tests/phase-1-attempt-4.rs`, vorübergehend eingebunden):
  - 20 Unit-Tests rot (Bestätigungen) und 3 Verifikationstests grün.
  - `rv4_random_sessions_ext_hide` rot schon bei 300 Fällen; `_minimize` grün bei 300, rot bei größeren Läufen.
  - Der Harness bleibt unverändert. Die Datei nutzt nur die vorhandenen Hilfsfunktionen.
- **Erweiterter Property-Test `run_ops4`:**
  - Neue Ops: `Cloak(n)`, `Uncloak(n)`, `IconicReport(n)`. Zustandsmeldungen werden wie im Daemon (`LocationChanged`-Filter) nach jeder Op modelliert. Optional (`RV4_DELAYS`) laufen verzögerte Echos, `TimeJump` und `SpawnBatched` mit.
  - Neue Orakel: siehe Zusammenfassung.
  - Ausschalter für bekannte Auslöser: `RV4_NO_RESTART`, `_ICONIC`, `_CLOAK`, `_PARKED_APPHIDE`, `_MONITORS_WHILE_PARKED`, `_PAUSE`, `_MAXFILL`.
  - Gefundene Minimalfälle:

    | Minimalfall | Befund | Fälle bis zum Fund |
    |---|---|---|
    | `[Spawn(2), Monitors(1), Cloak(2), Monitors(0)]` | RV4-1, Invariante „minimized or parked window is still located“ | 9 bis 2 162 |
    | `[Spawn(9), NativeMaximize(9), Spawn(0), Minimize(9), Restore(9)]` | RV4-2, Hide-Modus | 3 718 |
    | `[Spawn(1), NativeMaximize(1), Spawn(2), new-workspace, Restart, Reload]` | RV4-2, Restart | – |
    | `[Spawn(4), Cloak(4), AppHide(4), Uncloak(4)]` | RV4-5, Geisterfenster | 154 |

  - Mit allen bekannten Auslösern ausgeschlossen: 100 000 Fälle je Modus grün (ohne das Maximize-Orakel). Mit Verzögerungen bleiben nur zwei Fälle, beide bekannte und dokumentierte Mehrdeutigkeiten bzw. Artefakte meines Orakels: App-Hide eines Fensters mit ausstehenden Echos im Hide-Modus, Nutzer-Minimierung mit ausstehenden Echos im Minimize-Modus.
  - Als Harness-Artefakt aussortiert: Der Basis-Harness meldet nach `Effect::Maximize` keinen `WindowStateChanged`. Das habe ich durch `rv4_report_state_changes` nachgebildet.
- **Mikro-Benchmark** `rv3_perf` (Release, 300 Fenster, 3 Monitore, 200 Regex-Regeln; Maschine unter Fremdlast, Load-Average 9 auf 4 Kernen, drei Läufe):

  | Vorgang | Zeit |
  |---|---|
  | Titeländerung, verwaltetes Fenster | 32–46 µs |
  | Titeländerung, nicht verwaltetes Fenster | 2,2–4,0 µs |
  | `MouseEnteredWindow` (no-op) | 0,01–0,02 µs |
  | Workspace-Wechsel | 38–44 µs |
  | Fokus-Event | 4,8–7,5 µs |
  | Laufzeitregel hinzufügen | 87–112 µs (Versuch 3: 8 323 µs) |
  | `snapshot()` / `session()` | 56–70 µs / 40–51 µs |

- **Daemon gelesen** (nicht bewertet), um Annahmen zu prüfen:
  - Cloak/Uncloak werden auf `WindowHidden`/`WindowShown` abgebildet (`manager.rs:661-665`).
  - Der `LocationChanged`-Filter vergleicht `IsZoomed`/Vollbild mit dem gespeicherten Zustand (`manager.rs` `on_raw`).
  - `frame_rect` liefert auch für minimierte Fenster ein Rechteck (`win/info.rs:148,268`).
  - `position()` verschiebt auch maximierte Fenster und verschiebt nur ikonische (`win/platform.rs:192-240`).
  - Titelleisten werden unabhängig vom Kern verfolgt (`tracked.captionless`).
  - `check_invariants` wird im Daemon nie aufgerufen.

## Stärken
- **Konsequente Abarbeitung:** Jeder Befund aus Versuch 3 ist an der Ursache angegangen und mit Regressionstest abgesichert. Die Ausnahmen im Harness sind entfernt, mein erweiterter Harness ist übernommen und in die Nightly-CI eingebunden.
- **Stabile Workspace-Identität** (`WorkspaceUid`): Rückkehrorte von minimierten und geparkten Fenstern überleben Umbenennen und Verschieben.
- **Reload nach Namen**, der nichts hinter dem Rücken des Nutzers verschiebt.
- **Parken statt Vergessen** bei virtuellen Desktops ist ein über komorebi hinausgehendes Feature. Für einen einzelnen Desktop-Wechsel stellt es Stacks, Reihenfolge, Floating-, Sticky- und Scratchpad-Zustand wieder her, auch um gesperrte Container herum.
- **Titelleisten** werden bei Unmanage, Toggle und Stop zuverlässig wiederhergestellt, solange der Kern das Fenster kennt. Der Daemon sichert zusätzlich über die Recovery-Liste ab.
- **Inkrementelle Regeln:** Kosten O(neue Regel × Fenster) statt O(alle Regeln), bei nachweislich gleichem Ergebnis.
- **Robustheit im Kernpfad:** 1 Mio. Zufalls-Sessions je Modus mit Verzögerungen, Zeitsprüngen, DPI-Drags, Batching und Hot-Plug ohne Invariantenverletzung. Keine Panics, kein `unwrap` im Produktivcode, rustdoc vollständig.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
**RV4-1 – Ein zurückkehrender Monitor holt geparkte Fenster in den Baum: Invariantenbruch, doppelte Einträge, Geisterkachel.**
- Fundstellen:
  - `wm/monitors.rs:386-398`: `take_if_origin` schließt nur `minimized`-Fenster aus, nicht `parked`.
  - `reattach_monitor` (`monitors.rs:315-383`) setzt das geparkte Fenster damit in den Baum.
  - Beim Uncloak fügt `unpark` es ein zweites Mal ein (`events.rs:461-471`).
  - `forget` entfernt nur das erste Vorkommen (`Workspace::remove_window`).
- **BESTÄTIGT:**
  - `rv4_returning_monitor_leaves_parked_window_parked`: Harness-Invariante „minimized or parked window 0x1 is still located“.
  - `rv4_returning_monitor_does_not_duplicate_parked_window`: Vorkommen im Baum geparkt/zurück/geschlossen = **(1, 2, 1)** statt (0, 1, 0); `check_invariants` meldet „window 0x1 in container has no registry entry“.
  - `run_ops4` findet den Fall in allen Varianten nach 9 bis 2 162 Fällen.
- Szenario (Laptop mit Dock):
  1. Abdocken: Die Fenster des externen Monitors wandern auf den Laptop und tragen `origin`.
  2. Wechsel auf Desktop 2: Die Fenster werden geparkt.
  3. Andocken: `reattach_monitor` setzt die geparkten Fenster in den Baum. Auf Desktop 2 entstehen unsichtbare Kacheln.
  4. Zurück auf Desktop 1: Jedes Fenster steht doppelt im Baum.
  5. Schließen: Eine leere Kachel bleibt, die nur ein Neustart entfernt.
- Der Daemon prüft die Invarianten nie, die Korruption bleibt also still.
- Fix:
  - In `take_if_origin` auch `parked` ausschließen; für diese Fenster nur `origin` aktualisieren bzw. den Rückkehrort umschreiben.
  - `place_back` defensiv machen (nicht einfügen, wenn `locate(w)` schon etwas findet).
  - `check_invariants` als `debug_assert` nach jedem Reconcile einbauen.

### Mittel
**RV4-2 – Nativ maximierte Fenster werden maximiert in eine Kachel geschoben (auch im Standardmodus).**
- Fundstellen:
  - `events.rs:348-376`: `on_restored` ruft `update_info` (Zeile 363) auf, solange das minimierte Fenster noch keinen Ort hat. Dadurch wird kein Maximize-Marker gesetzt; erst danach legt `restore_minimized` (Zeile 366) es zurück.
  - `session.rs:219-227`: `restore_session` markiert nur *sichtbare* maximierte Fenster.
  - `events.rs:461-471` mit `78-80`: `unpark` → `update_info` bricht bei minimierten Fenstern ab.
  - Der Kern positioniert jedes gekachelte Fenster ohne `ws.maximized`, egal ob es nativ maximiert ist. Der Daemon meldet danach nichts mehr, weil der gespeicherte Zustand schon „maximized“ sagt.
- **BESTÄTIGT:**
  - `rv4_restored_maximized_window_stays_maximized` (Hide-Modus): `a` ist maximiert, liegt aber bei `500×800`.
  - `rv4_restart_keeps_hidden_maximized_window_maximized`: `Position` für das maximierte Fenster beim Zurückwechseln.
  - `rv4_minimize_hiding_desktop_round_trip_keeps_maximized_window_maximized`.
  - `run_ops4`-Orakel „maximized window … was moved into a tile“.
- Szenario: Der Nutzer minimiert seinen maximierten Browser und holt ihn über die Taskleiste zurück. Windows stellt ihn maximiert wieder her, Tessera setzt ihn per `SetWindowPos` auf Kachelgröße. Danach ist das Fenster maximiert (`WS_MAXIMIZE`), aber halb so groß, und es gibt keine Selbstheilung. Das ist ein häufiger Bedienablauf im Standardmodus.
- **VERMUTET (Plattform):** dass `SetWindowPos` auf ein maximiertes Fenster dessen Maximiert-Stil erhält. Das ist Standardverhalten von Win32.
- Fix:
  - `update_info` in `restore_minimized`/`unpark`/`restore_session` *nach* dem Einsetzen aufrufen und auch für versteckte maximierte Fenster.
  - Strukturell: Vor jedem `Position` eines gekachelten Fensters, das als maximiert gemeldet ist, entweder den Marker setzen oder `Unmaximize` ausgeben.

**RV4-3 – Minimize-Hiding speichert das Ikon-Rechteck (-32000, -32000) als Fensterrechteck.**
- Fundstellen:
  - `events.rs:65-77`: `update_info` übernimmt jedes nicht leere Rechteck, auch das eines minimierten Fensters.
  - `wm/mod.rs:821-829`: `release_misplaced_maximized` hält das Fenster deshalb für „auf keinem Monitor“.
  - `monitors.rs:279-309`: `rescue_offscreen_windows` „rettet“ Floating-Fenster mit Ikon-Größe; `migrate_to_fallback` ist analog betroffen.
- **BESTÄTIGT:**
  - `rv4_minimize_hiding_maximized_window_survives_workspace_switch`: Marker verloren; beim Zurückwechseln `Position { 0,0,500,800 }` für das maximierte Fenster.
  - `rv4_minimize_hiding_maximized_window_title_change_while_minimized`: Eine Titeländerung erzeugt `Unmaximize`.
  - `rv4_minimize_hiding_floating_window_keeps_its_size_after_monitor_change`: Das Floating-Fenster kommt mit **160×28** zurück statt mit 500×640.
- **VERMUTET (Plattform):**
  - `GetWindowRect`/`DWMWA_EXTENDED_FRAME_BOUNDS` liefern für minimierte Fenster das Ikon-Rechteck bei -32000.
  - `IsZoomed` ist für minimierte Fenster `FALSE`; damit meldet der Daemon beim Minimieren einen `WindowStateChanged`.
  - Beides ist Win32-Standardverhalten.
- Szenario (Minimize-Modus):
  - Jedes maximierte Fenster auf einem verlassenen Workspace verliert seinen Marker und kommt als maximiertes Fenster in Kachelgröße zurück.
  - Floating-Fenster inaktiver Workspaces, deren Titel sich ändert (Player, Chat), schrumpfen nach dem nächsten Monitor-Event (Aufwachen, Taskleiste, DPI) auf einen Streifen.
- Fix: Rechtecke minimierter (bzw. nicht sichtbarer) Fenster in `update_info` nicht übernehmen, oder Rechtecke außerhalb jedes Monitors bei minimierten Fenstern verwerfen. Den Harness so erweitern, dass `info()` für minimierte Fenster das Ikon-Rechteck meldet.

**RV4-4 – Veraltete Park-Snapshots stellen alte Anordnungen wieder her.**
- Fundstelle: `events.rs:438-444`. Der Snapshot eines Workspace wird beim *ersten* geparkten Fenster erzeugt (`or_insert`) und erst verworfen, wenn kein geparktes Fenster mehr darauf verweist (`prune_park_snapshots`).
- **BESTÄTIGT:** `rv4_two_desktops_keep_the_current_order`. Nach dem Umordnen auf Desktop 1 (`[[b],[a],[c]]`) und einer weiteren Rundreise steht wieder `[[a],[b],[c]]` da.
- **VERMUTET (Plattform):** die Ereignisreihenfolge „alter Desktop wird gecloakt, bevor der neue entcloakt wird“. So modelliert sie auch `rv3_virtual_desktop_round_trip` des Projekts. Bei umgekehrter Reihenfolge wird der Snapshot erneuert.
- Szenario: Beide Desktops haben Fenster auf demselben (fokussierten) Tessera-Workspace. Dann verweist immer ein geparktes Fenster auf den Workspace, der Snapshot vom ersten Wechsel lebt ewig. Jede Rückkehr macht Umordnungen, Un-/Stacking und Promotes des Nutzers rückgängig.
- Fix: Den Snapshot bei jedem Park-Vorgang aus dem aktuellen Baum plus den noch geparkten Fenstern neu bilden, oder Snapshots pro „Park-Generation“ führen.

### Niedrig
- **RV4-5 – Weitere Lücken beim Parken.**
  - **Geisterfenster** (Hide-Modus): Eine App versteckt ein geparktes Fenster, z. B. über das desktopübergreifende Tray-Icon. `on_hidden` vermerkt nur `known_visible = false`; beim Uncloak entparkt `on_shown` ohne Blick auf `visible` (`events.rs:112-118`), und das Reconcile zeigt das Fenster. **BESTÄTIGT:** `rv4_window_hidden_by_its_app_on_another_desktop_stays_hidden`; `run_ops4` nach 154 Fällen. **VERMUTET:** dass die Shell versteckte Fenster entcloakt.
  - **Lücke im Layout:** Ein während des Parkens minimiertes Fenster kehrt als sichtbare Kachel zurück. **BESTÄTIGT:** `rv4_window_minimized_while_on_another_desktop_leaves_no_gap`.
  - **Unsichtbare Kacheln:** Von Tessera versteckte Fenster (Stack-Mitglieder, andere Workspaces) werden nie geparkt. Zeigt Tessera sie auf dem neuen Desktop, bleiben sie gecloakt, belegen aber Kachel und Fokus (`on_shown` parkt nur über `WindowHidden`). **BESTÄTIGT (Kern):** `rv4_window_of_another_desktop_shown_by_tessera_is_parked`. **VERMUTET:** dass die Shell auch versteckte Fenster mitcloakt.
  - **Scratchpad springt auf** (Minimize-Modus): Nach einer Desktop-Rundreise wird ein versteckter Scratchpad-Fenster sichtbar (`place_back` setzt `scratchpad_visible`, `events.rs:398-402`). **BESTÄTIGT:** `rv4_minimize_hiding_scratchpad_stays_hidden_after_desktop_round_trip`. Das Projekt-Orakel `arrangement()` vergleicht `scratchpad_visible` nicht.
- **RV4-6 – `insert_by_snapshot` mit gesperrten Containern.** Kommt ein einzelnes Fenster zurück, ist die aktuelle Reihenfolge wegen `restore_locked` nicht mehr nach Snapshot-Index sortiert. `position(… > ci)` liefert dann die falsche Stelle (`events.rs:810-818`). **BESTÄTIGT:** `rv4_window_back_from_other_desktop_keeps_locked_neighbour`: `[[a],[c],[b]]` statt `[[a],[b],[c]]`, der gesperrte Container verlässt seinen Index.
- **RV4-7 – Eigene Shows gelten im Hide-Modus als Selbst-Show.**
  - Ursache: `expect_show` (`wm/mod.rs:941-946`) erwartet die Show-Meldung nur, wenn `info.flags.visible == false`. Das Echo des eigenen Hide wird aber ohne `update_info` konsumiert (`events.rs:193-195`), das Flag bleibt `true`.
  - Folge: Tesseras eigene Show läuft durch den Pfad „das Fenster hat sich selbst gezeigt“, inkl. `enforce_rules` (`events.rs:161`). `always`-Regeln greifen damit bei jedem Workspace-Wechsel und reißen Stacks auseinander.
  - **BESTÄTIGT:** `rv4_own_show_of_a_hidden_window_is_expected`, und `rv4_project_property_minimal_case_ext_hide` als Minimalfall des roten Projekt-Property-Tests.
  - Fix: Bei konsumiertem eigenen Hide `info.flags.visible = false` setzen, oder `self_hidden` statt `info.flags.visible` verwenden.
- **RV4-8 – Titelleisten-Zustand geht verloren, wenn ein Fenster vergessen und wieder verwaltet wird.** `forget` löscht `titlebar_state` (`wm/mod.rs:893`), z. B. beim Schließen in den Tray oder in `release_app_hidden`. Beim Wiedererscheinen meldet die Plattform `caption = false`, der Kern hält das Fenster für titelleistenlos. `toggle-title-bars`, `unmanage` und ein Regel-Reload geben die Titelleiste dann nicht zurück; nur der Daemon stellt sie beim Beenden über `tracked.captionless` wieder her. **BESTÄTIGT:** `rv4_titlebar_comes_back_after_app_hide_show_cycle` (Effekte: nur `StateChanged`). Verwandt: Setzt eine App `WS_CAPTION` selbst wieder (z. B. nach Vollbild), entfernt Tessera die Leiste nicht erneut (**VERMUTET**).
- **RV4-9 – Ein maximiertes Floating-Fenster entmaximiert das gekachelte.** `update_info` vergibt den einen `ws.maximized`-Platz auch an Floating-Fenster und ruft für den Vorgänger `restore_native` auf (`events.rs:91-102`); `try_manage` ebenso. **BESTÄTIGT:** `rv4_maximizing_a_floating_window_keeps_the_tiled_one_maximized`.
- **RV4-10 – Reload entfernt „leere“ Workspaces, auf die geparkte oder minimierte Fenster zeigen.** `reconcile_workspaces` behält nicht konfigurierte Workspaces nur, wenn sie Fenster enthalten (`monitors.rs:441`). Geparkte und minimierte Fenster zählen nicht. **BESTÄTIGT:** `rv4_reload_keeps_workspace_of_parked_window`: Fenster landet auf „5“ statt „x“.
- **RV4-11 – Vom Nutzer minimierte Fenster sind nicht Teil der Session.** `session()` speichert nur den Baum, minimierte Fenster sind ausgehängt. Nach einem Neustart landen sie beim Wiederherstellen auf dem fokussierten Workspace statt an ihrem festen Platz. **BESTÄTIGT:** `rv4_user_minimized_window_keeps_its_workspace_across_restart`: `(0, 0)` statt `(0, 2)`.
- **D-2 – Doku-Mängel.**
  - `docs/daemon.md:142-148` sagt, gecloakte Fenster würden „released … and managed again“ und die Anordnung bleibe nicht erhalten. Seit `90529a9` werden sie geparkt und an ihren Platz zurückgesetzt.
  - `wm/mod.rs:43-44` ordnet die Stackbars den Dekorationen nach dem Fokus zu. `reconcile` gibt sie aber direkt nach den Positionen und vor den Shows aus (`wm/mod.rs:1230-1234`).
  - Die Recovery-Beschreibung (`docs/daemon.md:103-115`) erwähnt die Titelleisten nicht.
- **T-2 – Testlücken.**
  - Der eigene erweiterte Property-Test ist bei Nightly-Größe rot (RV4-7). Die 200 000 Fälle des Nightly-Laufs wurden offenbar vor dem Commit nicht ausgeführt.
  - Der Harness bildet nicht ab:
    - Ikon-Rechtecke und `IsZoomed = false` minimierter Fenster;
    - die Zustandsmeldung nach `Effect::Maximize`/`Unmaximize`;
    - Cloaking versteckter Fenster;
    - einzelne Desktop-Verschiebungen;
    - Monitorwechsel während des Parkens.
  - Das Orakel `arrangement()` ignoriert `scratchpad_visible`. Ein Orakel „maximierte Fenster füllen ihren Monitor“ fehlt.

## Was für eine höhere Note nötig wäre
1. **RV4-1 beheben:** `parked` in `take_if_origin`/`reattach_monitor` berücksichtigen, `place_back` gegen Doppeleinträge absichern, Invarianten per `debug_assert` prüfen.
2. **Maximize-Tracking robust machen (RV4-2, RV4-3, RV4-9):**
   - Den Marker nach dem Einsetzen setzen und auch für versteckte Fenster wiederherstellen.
   - Keine Rechtecke minimierter Fenster übernehmen.
   - Nie ein als maximiert gemeldetes Fenster positionieren, ohne es vorher zu entmaximieren oder als maximiert zu führen.
   - Floating-Fenster aus dem Maximize-Platz heraushalten.
3. **Park-Snapshots aktuell halten (RV4-4)**, die Parken-Lücken (RV4-5, RV4-6) schließen und den Zusammenhang dokumentieren (D-2).
4. **`expect_show` korrigieren (RV4-7)**, sodass der eigene Property-Test auch bei 1 Mio. Fällen grün ist. Diese Größe vor jedem Fix-Commit lokal laufen lassen.
5. **Harness schärfen:** Ikon-Rechtecke, Zustandsmeldungen, Cloak-Einzelops, Monitorwechsel während des Parkens und das Orakel „maximiert füllt Monitor“. `review-tests/phase-1-attempt-4.rs` (`run_ops4`) eignet sich als Ausgangspunkt.
6. Die Niedrig-Punkte RV4-8, RV4-10 und RV4-11 abarbeiten.

## Begründung der Note
**Warum nicht 8.5 oder höher:** Die Schwelle verlangt, dass keine Fehler der Stufen Hoch oder Mittel bekannt sind. Ich habe vier davon mit fehlschlagenden Tests belegt:
- **RV4-1 (Hoch)** bricht die zentrale Invariante „ein Fenster steht genau einmal im Baum“. Auslöser ist ein realistischer Ablauf (An-/Abdocken plus Wechsel des virtuellen Desktops). Ergebnis sind doppelte Einträge und eine Geisterkachel, die nur ein Neustart entfernt.
- **RV4-2 (Mittel)** trifft den Standardmodus bei einem alltäglichen Ablauf: maximiertes Fenster minimieren und wiederherstellen.
- **RV4-3 (Mittel)** macht maximierte und Floating-Fenster im Minimize-Modus unzuverlässig.
- **RV4-4 (Mittel)** lässt das neue Desktop-Feature bei zwei genutzten Desktops alte Anordnungen zurückholen.

Dazu kommen sieben niedrige Befunde, und der eigene erweiterte Property-Test des Projekts ist bei der Nightly-Größe rot. Für „bug proof“ fehlt vor allem, dass neue Zustände (`parked`, Maximize-Marker) an *allen* Stellen berücksichtigt werden, die Fenster bewegen. Der Harness bildet die dafür relevanten Plattformdetails noch nicht ab.

**Warum nicht 7.6 oder schlechter:** Alle 15 Befunde aus Versuch 3 sind nachweislich und überwiegend an der Ursache behoben, jeweils mit Regressionstest. Der Basis-Property-Test besteht 1 Mio. Fälle je Modus. Es gibt keine Panics, kein `unwrap` und keinen Fensterverlust. clippy und rustdoc sind sauber, und die Performance-Schwachstelle P-1 ist um zwei Größenordnungen verbessert. Funktionsumfang (Titelleisten, Vollbild, Parken) und CI sind gewachsen. Die neuen Fehler sind lokal und mit überschaubarem Aufwand zu beheben.

Gegenüber Versuch 3 (8.2) sinkt die Note leicht: Der eine hohe und die drei mittleren neuen Befunde wiegen in Korrektheit und Testqualität schwerer als die behobenen drei mittleren. Die gewichtete Rechnung ergibt 7.985, gerundet **8.0**. Das liegt unter der Schwelle von 8.5, also **NICHT BESTANDEN**.

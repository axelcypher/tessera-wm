# Review Phase 1 – tessera-core (Versuch 3)
**Note: 8.2 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wurde der kommittierte Stand `d62e291` (saubere Kopie). Während des Reviews hat eine andere Sitzung das Live-Repository verändert: zuerst unkommittierte `fullscreen`-Änderungen in `crates/core`, inzwischen steht HEAD auf `38bfca4`. Diese Änderungen sind nicht Teil dieser Bewertung.

**Was die Nachbesserung erreicht hat:**
- **Alle Befunde aus Versuch 2 der Stufen Hoch und Mittel sind behoben** (H-A, H-B, M-A bis M-D), jeweils mit Regressionstest.
- Die Trennung `Effect::Unmaximize` / `Effect::Restore` ist sauber. `detach()` hat keine Seiteneffekte mehr.
- Der Aufrufvertrag ist jetzt ehrlich: Bündeln ist nicht Teil des Vertrags, und der Daemon wendet die Effekte nach jedem Input an.
- Der Property-Test besteht jetzt **1 000 000 Fälle je Hiding-Modus**. In Versuch 2 scheiterte er bei 200 000.
- Neu hinzugekommen sind die Laufzeitregeln, `named-workspace-*`, `promote-window`, `cycle-stack-index`, Work-Area-Offsets, `toggle-float-override` und die Fensteridentität in Sessions.

**Was neu gefunden wurde:**
Ich habe eigene Tests geschrieben und den Property-Harness erweitert: native Maximierung durch den Nutzer, Konfig-Reload, Neustart mit Session-Restore und zwei schärfere Orakel. Dabei sind **14 rote Tests** entstanden. Sie belegen 3 neue mittlere und 6 neue niedrige Befunde sowie einen weiterhin offenen Altbefund (N-6).

Die mittleren Befunde liegen in Bereichen, die der Harness des Projekts nicht abdeckt:
- **NEU-1:** Ein maximiertes Fenster folgt seinem Workspace nicht auf einen anderen Monitor.
- **NEU-2:** Session-Restore verwirft im Minimize-Modus alle versteckten Fenster.
- **NEU-3:** Ein Wechsel des virtuellen Desktops baut das Layout neu auf. Im Minimize-Modus verlieren dabei die Fenster ihren Workspace.

Abstürze oder echte Fensterverluste im Standardmodus (`hide`) habe ich nicht gefunden.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 7.8 | Alle Hoch- und Mittel-Befunde aus Versuch 2 sind behoben, 1 Mio. Property-Fälle je Modus sind grün, keine Panics. Neu sind 3 mittlere Fehler (NEU-1 bis NEU-3) und 6 niedrige. N-6 ist weiter offen. Im Standardmodus geht kein Fenster verloren. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.5 | Die Lücken aus Versuch 2 sind weitgehend geschlossen (siehe Zusammenfassung). Es fehlen weiterhin: `cloak`-Hiding (bewusst und begründet, `settings.rs:14-18`), Behandlung virtueller Desktops (komorebi ignoriert Events fremder Desktops), Titelleisten-Entfernung (`toggle-title-bars`/`remove-title-bar`), fensterbasierte Work-Area-Offsets und u. a. `toggle-workspace-float-override`. |
| Testqualität & Abdeckung | 15 % | 8.0 | 182 Tests. Die Regressionstests `review2_*` prüfen, was sie behaupten, und die Orakel (verlorene Fenster, Nutzerabsicht) sind echt. **Lücken:** Der Property-Test kennt keine native Maximierung, keinen Reload, keinen Neustart und kein Cloaking. Mein erweiterter Harness findet NEU-1 und NEU-2 in unter einer Sekunde. `assert_no_lost_windows` prüft nur `!visible`, Verluste im Minimize-Modus bleiben daher unsichtbar (N-6, NEU-2, NEU-3). Weiterhin kein CI, Standardlauf 300 Fälle. |
| Performance / geringe Last | 10 % | 9.0 | Voller Reconcile bei 300 Fenstern ca. 18–20 µs, No-op-Events 0.01 µs. Einziger Ausreißer: Eine Laufzeitregel kompiliert alle Regeln neu (8.3 ms mit 200 Regex-Regeln), bei Startskripten mit vielen Regeln ergibt das O(n²). |
| Codequalität | 10 % | 8.2 | Idiomatisch, clippy `-D warnings` sauber, kein `unwrap` außerhalb von Tests, klare Module, `detach`/`detach_for_move` gut getrennt. Schwäche: Die Maximize-Logik ist punktuell über 8 Aufrufstellen von `restore_native` verteilt statt als Invariante im Reconcile. Genau daraus entsteht NEU-1. Dazu ein veralteter Kommentar (`mod.rs:807-809`) und `#[allow(clippy::too_many_arguments)]` (`events.rs:528`). |
| Dokumentation | 10 % | 8.4 | 0 `missing_docs`-Warnungen, keine kaputten Links. Aufrufvertrag, Effekt-Reihenfolge und die Semantik von `Restore`/`Unmaximize` sind korrekt beschrieben. Mängel: `hidden_windows()` und `restore_session` (Rückgabe „muss gezeigt werden“) behaupten falsche Semantik. `mod.rs:807-809` widerspricht dem Daemon. Die Einschränkung bei virtuellen Desktops ist nirgends dokumentiert. |

Rechnung: 0.35·7.8 + 0.20·8.5 + 0.15·8.0 + 0.10·9.0 + 0.10·8.2 + 0.10·8.4
= 2.730 + 1.700 + 1.200 + 0.900 + 0.820 + 0.840 = **8.190 ≈ 8.2**

## Status der Befunde aus Versuch 2
Die in Versuch 2 noch offenen Punkte aus Versuch 1 gehen in dieser Tabelle auf: M4 → M-D, M6 → H-B/M-B, N3 → N-2, N4 → N-1. Alle vier sind behoben.

| ID | Status | Nachweis |
|---|---|---|
| H-A | behoben | `detach()` gibt keinen Effekt mehr aus (`wm/mod.rs:715-734`). `detach_for_move`/`restore_native` geben `Unmaximize` aus (`mod.rs:738-758`). `review2_user_minimize_of_maximized_window_stays_minimized` und `review2_hide_or_destroy_…` sind grün. Eigener Test `rv3_verify_h_a_minimize_hiding` (Minimize-Modus, Ende-zu-Ende inkl. Wiederherstellen) ist grün. |
| H-B | behoben | `on_hidden` wertet jedes Hide eines `self_hidden`-Fensters als eigenes Echo, und zwar vor dem Zweig für vom Nutzer minimierte Fenster (`events.rs:170-176`). `review2_batched_late_hide_echo_keeps_window`, `…_without_commands` und `review2_lost_window_after_time_jump` sind grün, dazu 1 Mio. Fälle je Modus. |
| M-A | behoben | `resize_edges` wird zuerst ausgewertet, mit `still_here` (`events.rs:541-575`). `review2_resize_overshooting_monitor_edge_is_not_a_move` ist grün. |
| M-B | behoben (Vertrag eingeschränkt) | `mod.rs:19-33`: Bündeln ist nicht Teil des Vertrags. Der Daemon ruft `flush()` nach jedem Input auf (`daemon/src/manager.rs:463-479`). Die Handler sind fail-safe. |
| M-C | behoben | Die Heuristik gilt nur noch im Minimize-Modus (`events.rs:243-251`). `expect_show` unterscheidet Restore/Show (`mod.rs:806-822`). `review2_user_minimize_while_paused_is_respected` und `review2_paused_scratchpad_ghost` sind grün. |
| M-D | behoben (gleiche Fehlerklasse besteht weiter, siehe NEU-1) | (a) `try_manage` gibt für gekachelte Fenster `Unmaximize` aus, dazu der Filter `unmaximizing` (`mod.rs:917-925`, `events.rs:62-66`). (b) Behoben für close-workspace (`commands.rs:1411-1425`), Monitor-Abzug (`monitors.rs:257-270`) und Reload (`monitors.rs:130,156-160`). Eigener Test `rv3_verify_m_d_monitor_removal_and_reload` ist grün. Nicht abgedeckt: `move-workspace-to-monitor` und `swap-workspaces-with-monitor`. |
| N-1 | behoben (mit Nebenwirkung NEU-9) | `restore_minimized` sucht den Namen auf allen Monitoren (`events.rs:343-352`). `review2_minimized_restore_after_workspace_moved` ist grün. |
| N-2 | behoben | `Geometry::resolve` rechnet saturierend (`rules.rs:248-259`). `resize_delta` ist auf 1..2000 begrenzt (`mod.rs:83,311,453`, `commands.rs:125`). `review2_extreme_values_do_not_overflow` ist grün. |
| N-3 | behoben | `unique_workspace_name` (`model.rs:527-536`), Prüfung in `workspace-name` und `new-workspace`. Test grün. Rest: Ein Reload benennt nach Index um (NEU-4). |
| N-4 | behoben | Exakter Alias zuerst (`mod.rs:936-940`). `review2_monitor_alias_beats_name_substring` ist grün. |
| N-5 | behoben | `SlowStart::Waiting { deadline_ms }` (`mod.rs:891-906`). `review2_slow_start_without_recheck` ist grün. |
| N-6 | **offen** | `rv3_n6_app_hide_show_of_tessera_minimized_window` ist rot. Der erweiterte Property-Test findet den Fall ebenfalls (Minimalfall `[Spawn(7), AppHide(7), AppShow(7)]`). |
| N-7 | behoben (neue Inkonsistenz D-1) | Die Effekt-Reihenfolge ist vollständig (`mod.rs:35-51`), die Semantik von `Restore`/`Unmaximize` ist festgelegt (`mod.rs:47-51`, `event.rs`). |
| N-8 | teilweise | `container_lock_command` ist bereinigt. Weiterhin gibt es kein `.github/workflows`, und der Standardlauf hat 300 Fälle. |

## Ausgeführte Prüfungen
- **Basis-Checks:**
  - `cargo test -p tessera-core` → **182 passed**, 0 failed (0 Doctests).
  - `cargo clippy -p tessera-core --all-targets -- -D warnings` → sauber.
  - `cargo doc -p tessera-core --no-deps` mit `-D rustdoc::broken_intra_doc_links -D rustdoc::private_intra_doc_links -W missing_docs` → 0 Warnungen.
- **Property-Tests des Projekts:**
  - `PROPTEST_CASES=200000 … random_sessions` (Release) → beide grün, 39 s.
  - `PROPTEST_CASES=1000000` → **beide grün**, 208 s.
- **Eigene Tests** (in `crates/core/src/wm/tests.rs` der Kopie, abgelegt unter **`/tmp/review-p1v3-tests.rs`**):
  - 12 Unit-Tests rot (Bestätigungen) und 2 erweiterte Property-Tests rot.
  - 2 Verifikationstests grün, 1 Benchmark (`#[ignore]`).
  - Gesamtlauf in der Kopie: 184 passed, 14 failed, 1 ignored.
- **Erweiterter Property-Test** (`rv3_random_sessions_ext_*`):
  - Neue Ops: `NativeMaximize`, `NativeRestore`, `Reload`, `Restart`. `Restart` heißt: `session()` → neue `WindowManager`-Instanz → `restore_session` → Enumeration → Recovery wie im Daemon.
  - Neue Orakel: (1) Ein sichtbares, maximiertes, gekacheltes Fenster liegt auf dem Monitor seines Workspace. (2) Ein von Tessera minimiertes Fenster ist noch verwaltet.
  - Dafür bildet der Harness `SW_MAXIMIZE` realistisch nach: Das Fenster füllt den Monitor, auf dem es liegt. Der Diff steht in der Testdatei; die Suite des Projekts bleibt damit grün.
  - Minimalfälle:
    - `[Spawn(8), NativeMaximize(8), Cmd(61) cycle-move-workspace-to-monitor]` → NEU-1
    - `[Spawn(0), Spawn(1), Cmd(20) toggle-monocle, Restart, Restart]` (Minimize) → NEU-2
    - `[Spawn(7), AppHide(7), AppShow(7)]` (Minimize) → N-6
    - `[Cmd(35), Cmd(22) toggle-tiling, Spawn(3), NativeMaximize(3)]` → NEU-8
    - `[Spawn(2), toggle-float, NativeMaximize, Minimize, Cmd(62) workspace-name 0 0 renamed, Restore]` → NEU-9
  - Mit den bekannten Auslösern ausgeschlossen (`RV3_NO_KNOWN=1 RV3_NO_MOVEWS=1 RV3_NO_RESTART=1`):
    - Minimize-Modus: 200 000 Fälle grün.
    - Hide-Modus: nur noch Varianten von NEU-1 (veralteter Maximize-Marker nach einem Drag während einer Pause).
  - Als Harness-Artefakte aussortiert und behoben:
    - Drag-Ops aktualisierten das OS-Rechteck nicht.
    - `Effect::Maximize` verschob das Fenster nicht.
    - Das Op `focus-app` leerte `user_minimized` global.
    - Fehler in meiner eigenen Ausnahmelogik.
- **Mikro-Benchmark** `rv3_perf` (Release, 300 Fenster, 3 Monitore, 200 Regex-Titelregeln):

  | Vorgang | Zeit |
  |---|---|
  | Titeländerung, verwaltetes Fenster | 18.1 µs |
  | Titeländerung, nicht verwaltetes Fenster (sichtbar) | 1.5 µs |
  | `MouseEnteredWindow` (no-op) | 0.01 µs |
  | Workspace-Wechsel | 19.3 µs |
  | Fokus-Event | 3.6 µs |
  | Laufzeitregel hinzufügen (`float-rule`) | 8 323 µs |
  | `snapshot()` / `session()` | 33.8 µs / 21.5 µs |

- **Daemon gelesen** (nicht bewertet):
  - `flush()` nach jedem Input (`manager.rs:463-479`).
  - `Cloaked` wird für verwaltete Fenster zu `WindowHidden` (`manager.rs:637`).
  - `restore_desktop` wendet `shutdown_effects` an (`manager.rs:412-421`).
  - `Show` im Minimize-Modus stellt das Fenster wieder her (`win/platform.rs:249`).
  - Keine Erkennung virtueller Desktops.
- `/home/user/windowmanager` habe ich nicht verändert. `/tmp/review-copy-p1v3` und `/tmp/review-target-p1v3` sind gelöscht.

## Stärken
- **Fixes an der Wurzel statt Symptombehandlung:**
  - `self_hidden` macht eigene Hide-Echos unabhängig von der TTL erkennbar.
  - `detach` und `detach_for_move` trennen sauber zwischen „Fenster verschwindet“ und „Tessera verschiebt es“.
  - `Unmaximize` stellt nie ein minimiertes Fenster wieder her.
  - Der Filter `unmaximizing` verwirft veraltete Maximize-Meldungen.
- **Ehrlicher Aufrufvertrag**, den der Daemon nachweislich einhält. Die Handler sind trotzdem fail-safe gegen gebündelte Events.
- **Robustheit im Standardmodus:** 1 Mio. Zufalls-Sessions je Modus mit verzögerten Echos, Zeitsprüngen, DPI-Drags, Batching und Monitor-Hot-Plug, ohne Invariantenverletzung, ohne verlorenes Fenster und mit gewahrter Nutzerabsicht.
- **Session-Identität** (`SessionWindow::matches`, `snapshot.rs:191-206`): Wiederverwendete Handles nach einem Reboot werden nicht übernommen.
- **Laufzeitregeln** mit komorebis Legacy-Matching (Präfix/Suffix, escaped). Sie überleben einen Reload. Die Kommandosprache hat einen vollständigen Display/Parse-Roundtrip-Test.
- **Performance:** Dirty-Flag und Diff-Reconcile, ca. 20 µs pro vollem Reconcile bei 300 Fenstern.
- **Codehygiene:** kein `unwrap` im Produktivcode, clippy pedantisch sauber, 0 `missing_docs`.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
**NEU-1 – Ein nativ maximiertes Fenster folgt seinem Workspace nicht auf einen anderen Monitor.**
- Fundstellen:
  - `wm/mod.rs:1146-1148`: `desired_layout` überspringt `ws.maximized` vollständig.
  - `wm/commands.rs:1273-1300` (`cmd_move_workspace_to_monitor`, auch `cycle-move-workspace-to-monitor`) und `1302-1321` (`cmd_swap_workspaces`) behandeln `ws.maximized` nicht.
  - `wm/events.rs:502-504`: Ein Drag während einer Pause lässt den Marker stehen.
- **BESTÄTIGT:** `rv3_move_workspace_to_monitor_with_maximized_window`, `rv3_swap_workspaces_with_maximized_window`, erweiterter Property-Test.
- Szenario: Fenster a ist auf Monitor A maximiert, der Nutzer führt `move-workspace-to-monitor 1` aus.
  - Der Workspace liegt danach auf B, a bleibt aber maximiert auf A, über den Fenstern des neuen Workspace von A.
  - a wird mit den Workspace-Wechseln auf B versteckt und gezeigt, obwohl es auf A liegt.
  - Variante: Pause, Drag eines maximierten Fensters, Fortsetzen. Der Marker ist veraltet, das Fenster wird nie wieder gekachelt.
- Fix:
  - Beim Verschieben oder Tauschen von Workspaces über Monitore hinweg `restore_native` aufrufen und den Marker löschen, wie in `close-workspace`.
  - Strukturell besser: Im Reconcile prüfen, dass ein `ws.maximized`-Fenster auf dem Monitor seines Workspace liegt, sonst `Unmaximize` und `Position`.
  - Dazu ein Property-Op für native Maximierung samt diesem Orakel aufnehmen.

**NEU-2 – Session-Restore im Minimize-Modus verwirft alle Fenster, die Tessera zum Verstecken minimiert hat.**
- Fundstellen: `wm/session.rs:233-246`. `adopt` ruft `classify` auf, und `rules.rs:721-724` lehnt `minimized` ab. Es wird nur `probe.flags.visible` gesetzt, nicht `minimized`.
- **BESTÄTIGT:** `rv3_session_restore_with_minimize_hiding`; im erweiterten Property-Test mit `Restart` reproduzierbar.
- Szenario: Im Minimize-Modus liegt b auf Workspace 2. Der Daemon wird neu gestartet (Update, Absturz, `stop`/`start`).
  - b wird nicht übernommen und als Waise gemeldet.
  - Die Recovery des Daemons stellt b wieder her (`daemon/src/manager.rs:345-353`), und b landet auf dem fokussierten Workspace.
  - Nach jedem Neustart stapeln sich so alle Fenster inaktiver Workspaces auf dem sichtbaren Workspace. Das Session-Feature ist in diesem Modus für versteckte Fenster wirkungslos.
- Fix: In `adopt` bei `hidden_before` die Prüfung mit `minimized = false` durchführen und `known_visible = false` setzen. Den Fall im Session-Test für beide Hiding-Modi prüfen.

**NEU-3 – Ein Wechsel des virtuellen Desktops zerstört das Layout; im Minimize-Modus fallen die versteckten Fenster aus ihren Workspaces.**
- Fundstellen:
  - `wm/events.rs:159-164`: Ein gecloaktes Fenster gilt als versteckt.
  - `events.rs:187-195`: Danach folgt `forget`.
  - `events.rs:109-116`: Ein beim Uncloak minimiertes Fenster wird nicht wieder verwaltet.
  - Der Daemon bildet jedes `EVENT_OBJECT_CLOAKED` eines verwalteten Fensters auf `WindowHidden` ab (`daemon/src/manager.rs:637`). Eine Erkennung virtueller Desktops gibt es nirgends.
- **BESTÄTIGT (Kernlogik):** `rv3_virtual_desktop_switch_minimize_hiding`, `rv3_virtual_desktop_switch_keeps_layout`. **VERMUTET (Plattform):** dass Windows beim Desktop-Wechsel jedes Fenster des alten Desktops cloakt, minimierte eingeschlossen.
- Szenario: Der Nutzer wechselt auf Desktop 2 und zurück.
  - Hide-Modus: Alle sichtbaren Fenster werden vergessen und in Event-Reihenfolge neu verwaltet. Stacks, Floating-, Sticky- und Scratchpad-Zustand sowie die Reihenfolge gehen verloren.
  - Minimize-Modus: Zusätzlich bleiben alle Fenster inaktiver Workspaces minimiert und unverwaltet. Sie kehren nie in ihren Workspace zurück.
  - komorebi ignoriert in dieser Lage die Events fremder Desktops und behält seinen Zustand.
- Fix:
  - Cloaking nicht als App-Hide werten: Den Platz merken (das Fenster aus dem Layout nehmen, aber nicht vergessen) und beim Uncloak wieder einsetzen.
  - Im Daemon `IVirtualDesktopManager::IsWindowOnCurrentVirtualDesktop` nutzen bzw. Events ignorieren, solange ein fremder Desktop aktiv ist.
  - Die Einschränkung dokumentieren.

### Niedrig
- **NEU-4 – Ein Reload benennt verschobene Workspaces um.** `wm/monitors.rs:119-143` wendet die Konfiguration per Index an (`model.rs:247` überschreibt den Namen), überzählige Workspaces werden in den letzten verschmolzen. **BESTÄTIGT** (`rv3_reload_after_move_workspace_keeps_names`):
  - Nach `move-workspace-to-monitor` und einem Reload steht b nicht mehr auf „3“, sondern auf „2“; a steht auf „5“ statt auf „2 (2)“.
  - Mit `new-workspace` angelegte Workspaces verschwinden beim Reload.
  - Folge: Regeln per Name zielen auf andere Workspaces. Der Daemon lädt bei jeder Dateiänderung neu.
  - Fix: Workspaces per Namen zuordnen und dynamische bzw. verschobene Workspaces behalten.
- **NEU-5 – Vom Nutzer minimierte Fenster gelten als „von Tessera versteckt“.** `record_user_minimize` setzt `known_visible = false` (`events.rs:274`). Daraus folgt:
  - `hidden_windows()` (`mod.rs:388-391`) und `session.hidden` (`session.rs:104`) enthalten sie.
  - `shutdown_effects` (`mod.rs:497-503`) gibt für sie `Show` aus.
  - `restore_session` meldet sie als Waisen, die „gezeigt werden müssen“ (`session.rs:116-117,219`).
  - Im Minimize-Modus stellt `Show` sie wieder her (`daemon/src/win/platform.rs:249`). Bei jedem Beenden springen alle vom Nutzer minimierten Fenster auf.
  - **BESTÄTIGT:** `rv3_shutdown_keeps_user_minimized_windows_minimized`.
  - Fix: Fenster mit `minimized.is_some()` aus `hidden_windows`, `shutdown_effects` und der Waisenliste ausschließen.
- **NEU-6 – Eine Maximierung des Nutzers innerhalb von 2.5 s nach einem `Unmaximize` von Tessera wird verworfen.** `events.rs:62-66` mit `mod.rs:754-758`. `unmaximizing` wird nur durch eine Meldung „nicht maximiert“ gelöscht. Die kommt nicht, weil der `LocationChanged`-Filter des Daemons gegen das bereits maskierte Flag vergleicht. **BESTÄTIGT:** `rv3_user_maximize_shortly_after_unmaximize_is_tracked`. Die Folge (Fenster maximiert, Kern hält es für gekachelt) heilt erst bei der nächsten Aktivierung. Fix: Nach dem Anwenden von `Unmaximize` den Zustand melden oder `unmaximizing` an die erste passende Meldung binden.
- **NEU-7 – Ein minimiertes Sticky- oder Scratchpad-Fenster verliert seine Rolle.** Es wird freigegeben bzw. vergessen (`events.rs:261-271`) und beim Wiederherstellen normal gekachelt. **BESTÄTIGT:** `rv3_minimized_sticky_window_stays_sticky`. Die Absicht steht im Code, ist für Nutzer aber nicht dokumentiert. Fix: Die Rolle in `MinimizedFrom` speichern.
- **NEU-8 – Fenster auf Workspaces mit `tiling = false` werden nicht auf den Monitor ihres Workspace gebracht.** Betroffen sind `move-to-monitor`, neue Fenster auf dem fokussierten Fremdmonitor und Drags (`events.rs:536-540` bricht ohne Monitorwechsel ab; `mod.rs:1138-1141` positioniert nicht). Das Fenster bleibt auf A, wird aber mit dem Workspace von B versteckt und gezeigt. **BESTÄTIGT:** `rv3_window_on_non_tiling_workspace_of_other_monitor`. Fix: Beim Monitorwechsel wie bei Floating-Fenstern eine Position auf dem Zielmonitor setzen (`floating_target_rect`) und in `tiled_drag_end` den Monitorwechsel auch ohne Tiling auswerten.
- **NEU-9 – Nebenwirkung des N-1-Fixes.** `restore_minimized` sucht den Namen auf allen Monitoren (`events.rs:347`). Die Standardnamen „1“…„5“ gibt es auf jedem Monitor. Nach `close-workspace` oder `workspace-name` landet ein minimiertes Fenster deshalb auf dem gleichnamigen Workspace des anderen Monitors. **BESTÄTIGT:** `rv3_minimized_window_restores_on_its_own_monitor` (Ergebnis `(1, 2)` statt Monitor 0). Fix: eine stabile Workspace-ID statt des Namens; sonst zuerst der Index-Fallback auf dem eigenen Monitor.
- **N-6 (alt, offen) – Minimize-Modus: Eine App versteckt ein von Tessera minimiertes Fenster und zeigt es wieder.** `events.rs:184-195` vergisst das Fenster, `events.rs:109-116` verwaltet es nicht wieder. Es bleibt minimiert und kehrt nie in seinen Workspace zurück. **BESTÄTIGT:** `rv3_n6_app_hide_show_of_tessera_minimized_window`.
- **D-1 – Doku-Inkonsistenzen.**
  - `mod.rs:807-809` behauptet „the platform uses SW_SHOWNOACTIVATE“. Der Daemon nutzt im Hide-Modus `SW_SHOWNA` (`daemon/src/win/platform.rs:247`), ebenso der Harness.
  - `expect_show` erwartet für ein minimiertes Fenster ein `Restore`, das so nie eintrifft. Die verwaiste Erwartung könnte 2.5 s lang ein echtes Restore verschlucken (**VERMUTET**, nur konstruierte Abfolge).
  - Die Doku von `hidden_windows` und `restore_session` ist falsch, siehe NEU-5.
  - Der Harness verweist auf „user docs“, die es für dieses Verhalten nicht gibt.
- **P-1 – Laufzeitregeln kompilieren alle Regeln neu.** `commands.rs:600-604`, 8.3 ms pro `float-rule` bei 200 Regex-Regeln. komorebi-artige Startskripte mit Hunderten Regeln brauchen O(n²) und blockieren den Manager-Thread für Sekunden. Fix: inkrementell anhängen.
- **R-1 – `clear-workspace-rules m w` entfernt nur indexbasierte Laufzeitregeln.** Named-Workspace-Regeln auf denselben Workspace bleiben stehen (`commands.rs:150-156`). Das ist als „runtime rules“ dokumentiert, weicht aber von komorebi ab.
- **T-1 – Testlücken.**
  - Keine Property-Ops für native Maximierung, Reload, Neustart/Session und Cloaking.
  - `assert_no_lost_windows` erkennt Verluste im Minimize-Modus nicht.
  - `Effect::Maximize` und die Drag-Ops des Harness verändern das OS-Rechteck nicht.
  - Kein CI (`.github` ohne Workflows), Standardlauf 300 Fälle.

## Was für eine höhere Note nötig wäre
1. **NEU-1 bis NEU-3 beheben**, jeweils mit Regressionstest:
   - Maximize-Marker als Invariante im Reconcile (Fenster auf dem Monitor seines Workspace), `move-workspace-to-monitor` und `swap` eingeschlossen.
   - `adopt` im Minimize-Modus korrigieren.
   - Cloaking vom App-Hide trennen und virtuelle Desktops im Daemon erkennen.
2. **Harness verschärfen:**
   - Ops für native Maximierung, Reload, Neustart mit Session und Cloak-Rundreise.
   - Ein Orakel für von Tessera minimierte Fenster.
   - Realistische Nachbildung von `SW_MAXIMIZE` und des OS-Rechtecks nach Drags.
   - Meine Datei `/tmp/review-p1v3-tests.rs` als Ausgangspunkt übernehmen.
3. **Die Niedrig-Punkte abarbeiten**, vor allem NEU-5 (Nutzerabsicht beim Beenden), NEU-9 und N-6. Dazu die Doku-Korrekturen aus D-1.
4. **CI einrichten** mit nächtlichem Property-Lauf (≥ 1 Mio. Fälle), der den erweiterten Harness enthält.

## Begründung der Note
**Warum nicht 8.5 oder höher:** Die Schwelle verlangt, dass keine Fehler der Schwere Mittel bekannt sind. Ich habe drei neue mittlere Fehler mit fehlschlagenden Tests belegt:
- **NEU-1** trifft auch den Standardmodus: Ein maximiertes Fenster bleibt nach einer Workspace-Verschiebung auf dem falschen Monitor stehen.
- **NEU-2** macht den Session-Restore im Minimize-Modus für versteckte Fenster wirkungslos.
- **NEU-3** baut das Layout bei jedem Wechsel des virtuellen Desktops neu auf und verliert im Minimize-Modus die Workspace-Zuordnung.

Hinzu kommen sechs niedrige neue Befunde und der offene Altbefund N-6. Ein Teil davon sind Nebenwirkungen der Fixes (NEU-9 aus N-1) oder Lücken der neuen Funktionen (NEU-4, NEU-6). Der Property-Test des Projekts übt die betroffenen Zustände nicht. Mein erweiterter Harness findet NEU-1 und NEU-2 sofort. Für „bug proof“ fehlt die Testabdeckung der Maximize-, Session- und Cloak-Pfade.

**Warum nicht 7.6 oder schlechter (Stand Versuch 2):** Alle hohen und mittleren Befunde aus Versuch 2 sind nachweislich und an der Ursache behoben, und es gibt keinen Fehler der Stufe Hoch mehr. Der Property-Test besteht 1 Mio. Fälle je Modus. Im Standardmodus habe ich keinen Fensterverlust und keine Panic gefunden. Funktionsumfang, Doku und Performance sind deutlich besser als in Versuch 2. Die gefundenen Fehler sind lokal und mit überschaubarem Aufwand zu beheben.

Die gewichtete Rechnung ergibt 8.19, gerundet **8.2**. Das liegt unter der Schwelle von 8.5, also **NICHT BESTANDEN**.

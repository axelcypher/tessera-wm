# Review Phase 1 – tessera-core (Versuch 2)
**Note: 7.6 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Die Nachbesserung ist ernsthaft. H1, H2, M1, M2, M3 und M5 sind mit Regressionstests behoben, ebenso der Großteil der Niedrig-Befunde. Die Doku hat jetzt 0 `missing_docs`-Warnungen (vorher 422), ein Dirty-Flag macht No-op-Events praktisch kostenlos (0.03 µs), und der Property-Test deckt jetzt auch Zeitsprünge, Drag-Resize, DPI-Drags und gebündelte Events ab. Alle 155 Tests, clippy und 2×5000 Property-Fälle sind grün.

Gezielte Tests in der Kopie zeigen aber **neue, teils durch die Fixes eingeführte Fehler**:
- **Hoch, Regression aus dem M4-Fix:** Ein nativ maximiertes Fenster lässt sich nicht mehr minimieren. Es springt sofort wieder hoch.
- **Hoch:** Der neu dokumentierte Batching-Vertrag („gives the same result“) gilt nicht. Unter Last führt er zu einem **verlorenen Fenster** (versteckt mit `SW_HIDE`, nicht mehr verwaltet). Genau diese Fehlerklasse soll das Design verhindern.
- **Regression aus dem H1-Fix:** Ein Kanten-Resize über die Monitorgrenze wird als Verschieben auf den anderen Monitor gewertet.
- **Der unveränderte Property-Test des Projekts schlägt mit 200 000 Fällen fehl** (Konsistenzverletzung im Hide-Modus).
- Mit einem stärkeren Orakel (verlorene Fenster) findet derselbe Harness in unter einer Sekunde verlorene Fenster.

Insgesamt habe ich 17 Abweichungen mit fehlschlagenden Tests belegt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35% | 6.8 | 6 von 8 schweren/mittleren Altbefunden sind wirklich behoben. Dafür gibt es 2 neue hohe Fehler: Minimieren maximierter Fenster wird rückgängig gemacht, und bei gebündelter Verarbeitung nach TTL-Ablauf geht ein Fenster verloren. Dazu kommen 4 mittlere Fehler, drei davon Regressionen bzw. Nebenwirkungen der Fixes: Resize-Überschuss, falscher Batching-Vertrag, Geisterfenster nach Pause, Maximize-Zustand weiterhin inkonsistent. Im Release-Build tritt keine Panic auf. |
| Feature-Vollständigkeit vs. komorebi | 20% | 8.0 | Neu hinzugekommen sind Container-Lock, Floating-Layer-Toggle, Move/Send zum letzten Workspace, dynamische Workspaces (new/close/rename), Laufzeit-Setter (Padding, `resize-delta`, ffm/mff, cross-monitor), `unmanaged_window_operation` und `focus-monitor-at-cursor` (über den Daemon). Weiterhin fehlen: Hiding-Modus `cloak` (komorebi-Default), Regel-Befehle zur Laufzeit, `named-workspace-*`-Setter, `toggle-float-override`, `promote-window`/`cycle-stack-index` und Setter für Work-Area-Offsets. |
| Testqualität & Abdeckung | 15% | 7.5 | Die Suite ist breiter: 155 Tests, neue Ops (`TimeJump`, `DragResize`, `DpiDrag`, `SpawnBatched`), ein Regressionstest pro Altbefund. Aber der unveränderte Property-Test scheitert bei 200k Fällen. Es fehlt ein Orakel für verlorene Fenster und für die Nutzerabsicht (bleibt eine Minimierung bestehen?). Befehle werden nie mit verspäteten Echos gebündelt. Der Simulator kennt keinen Maximize-Zustand beim Start und keine `SW_RESTORE`-Semantik. Es gibt keinen CI-Workflow, Standardlauf sind 300 Fälle. |
| Performance / geringe Last | 10% | 9.0 | Das Dirty-Flag wirkt: Mausbewegung 0.03 µs, Titeländerung eines nicht verwalteten Fensters 7.4 µs. Ein voller Reconcile bei 300 Fenstern, 3 Monitoren und 200 Regex-Regeln kostet etwa 50–60 µs. Aufwand O(N) pro Event. |
| Codequalität | 10% | 8.0 | Idiomatisch, clippy `-D warnings` sauber, kein `unwrap`, klare Module. Schwächen: Der Seiteneffekt `Effect::Restore` steckt im generischen Helfer `detach()` und erzeugt so die Hoch-Regression. Dazu ein irreführender Variablenname (`title_changed` in `on_focused`), `#[allow(clippy::too_many_arguments)]` und toter Code in einem Test. |
| Dokumentation | 10% | 8.0 | 0 `missing_docs`-Warnungen, rustdoc ohne kaputte Links, sehr gute Modul-Doku, Aufrufvertrag und `RuleOption`-Doku korrigiert. Aber die Batching-Garantie in `wm/mod.rs:19-24` ist nachweislich falsch und führt einen Daemon-Autor direkt in H-B. Die Effekt-Reihenfolge in `event.rs:70-71` ist unvollständig, und die Semantik von `Restore` bei versteckten Fenstern ist nicht spezifiziert. |

Rechnung: 0.35·6.8 + 0.20·8.0 + 0.15·7.5 + 0.10·9.0 + 0.10·8.0 + 0.10·8.0
= 2.380 + 1.600 + 1.125 + 0.900 + 0.800 + 0.800 = **7.605 ≈ 7.6**

## Status der Befunde aus Versuch 1
| ID | Status | Nachweis |
|---|---|---|
| H1 | behoben (mit Regression, siehe M-A) | `review_cross_monitor_drag_with_dpi_size_change` grün, `DpiDrag` im Proptest. Neu: Ein Kanten-Resize mit Cursor auf dem Nachbarmonitor wird zum Move (`rv2_resize_overshooting_monitor_edge_is_not_a_move` rot). |
| H2 | behoben | `review_scrolling_directional_focus_and_move` grün. Eigener Test `rv2_scrolling_flip_and_edges` grün (mit `flip-layout horizontal` und Rand ohne Nachbarmonitor). |
| M1 | behoben (mit Nebenwirkung, siehe M-C) | `review_minimize_hiding_late_own_minimize_event` grün. Die Heuristik in `wm/events.rs:226-231` greift aber auch im Hide-Modus. |
| M2 | behoben | `review_slow_start_not_bypassed_by_focus_event` grün (Zustände `Waiting`/`Done`). Rest: kein Timeout, siehe N-5. |
| M3 | behoben | `review_close_does_not_target_dialog_owner` grün. `UnmanagedForeground`, konfigurierbar über `unmanaged_window_operation`. |
| M4 | teilweise | Drag, Transfer und Titelleisten-Tracking sind gelöst. Offen bzw. neu: Restore beim Minimieren (H-A), Marker geht bei `close-workspace` und Monitor-Abzug ohne Restore verloren, maximiert startende Fenster (M-D). Belegt durch `rv2_close_workspace_with_maximized_window` und `rv2_window_maximized_at_manage_time` (beide rot). |
| M5 | behoben | `validate_settings` in `new`/`update_settings`, BSP-Fallback in `layout/mod.rs:366-371`. `review_invalid_custom_layout_is_rejected` grün. |
| M6 | teilweise | Vertrag dokumentiert, `placed_hidden` deckt den Regel-Fall ab (Test grün). Die dokumentierte Äquivalenz gilt aber nicht: `rv2_batched_command_and_stale_activation` und `rv2_batched_late_hide_echo_loses_window` sind rot (H-B, M-B). |
| N1 | behoben | `rv2_cycle_move_workspace_to_monitor_parses` grün |
| N2 | behoben | `rv2_save_roundtrip` grün (abschließender Backslash, Anführungszeichen, `'q' r`) |
| N3 | teilweise | `Sides`/`Rect` rechnen saturierend. `rules.rs:251-252` und `wm/commands.rs:735-740` laufen im Debug-Build weiter über (`rv2_geometry_rule_overflow` und `rv2_extreme_resize_delta_floating_nudge` panicken). |
| N4 | teilweise | Wiederherstellung per Name funktioniert, aber nur auf dem ursprünglichen Monitor. `rv2_minimized_restore_after_own_workspace_moved` ist rot: das Fenster landet auf „4“ statt „3“. |
| N5 | behoben | `review_sticky_on_disconnected_monitor` grün (`rescue_offscreen_windows`) |
| N6 | behoben | Die Doku beschreibt jetzt das eingebaute Verhalten. Geprüft: `on_title_changed` bewertet nicht verwaltete Fenster neu, `on_hidden` gibt sie frei. |
| N7 | behoben | Eigene `ultrawide`-Gewichte. `stack` wird bewusst geteilt und ist dokumentiert. |
| N8 | behoben | `layout_state_roundtrip_overrides_layout_rules` grün |
| N9 | behoben | `release()` ohne `expect_show`, `LayoutContext.focused` entfernt, `supports_resize` wird in `resize()` genutzt, Dirty-Flag vorhanden, öffentliche Felder von `Workspace` begründet dokumentiert. |

## Ausgeführte Prüfungen
- `cargo test -p tessera-core` → **155 passed**, 0 failed (0 Doctests).
- `cargo clippy -p tessera-core --all-targets -- -D warnings` → sauber.
- `PROPTEST_CASES=5000 cargo test --release -p tessera-core random_sessions` → 2 passed (1.5 s).
- **`PROPTEST_CASES=200000` mit unverändertem Harness** → `random_sessions_hide` **FAILED**, `random_sessions_minimize` ok.
  - Minimaler Fall: `[Cmd(44) toggle-pause, Spawn(9), Spawn(0), Monitors(3), Spawn(10), Minimize(9), Monitors(1), Cmd(44), Cmd(42) send-to-scratchpad, AppShow(9)]`
  - Fehlermeldung: `visibility of 0xa (desired false, os true)`
  - Mit der Original-`tests.rs` aus `HEAD` und nur diesem angehängten Fall reproduziert.
- **Erweitertes Orakel** (nur in der Kopie): Ein OS-Fenster, das versteckt ist, ohne dass die App es versteckt hat, muss noch verwaltet sein.
  - Hide-Modus scheitert sofort. Minimaler Fall: `[Spawn(0), Monitors(3), Spawn(0), SpawnBatched(1), Spawn(0), Delay(false), Cmd(50) minimize, Drag(1,0,0), Monitors(0), Cmd(20) toggle-monocle, TimeJump]` → Fenster 0x1 verloren.
  - Drei Fehlalarme habe ich als Harness-Artefakte (Wiederverwendung von HWNDs bei ausstehenden Echos) bzw. als Minimize-Fall (Fenster bleibt über die Taskleiste erreichbar) aussortiert.
  - Ohne `TimeJump` bleibt nur der Pause-Fall (M-C) übrig.
  - Ein Kandidaten-Fix (Hide-Event bei `known_visible == false` als eigenes Echo werten) beseitigt den Fall. Der Zweig `wm/events.rs:159-165` hat dieselbe Schwäche.
- `cargo doc -p tessera-core --no-deps` mit `-D rustdoc::broken_intra_doc_links -D rustdoc::private_intra_doc_links` → sauber. `#![warn(missing_docs)]` aktiv, 0 Warnungen.
- **Eigene Tests** (`rv2_*`, angehängt an `wm/tests.rs` in `/tmp/review-copy-p1`):
  - 26 Tests: 17 schlagen erwartungsgemäß fehl und bestätigen die Befunde. 9 sind grün (Altbefunde verifiziert bzw. nur mit Orakel-Variable aktiv).
  - Gesamtlauf: 164 passed, 17 failed, 1 ignored (Benchmark).
- **Mikro-Benchmark** `rv2_perf` (Release, 300 Fenster, 3 Monitore, 200 Regex-Titelregeln):

  | Vorgang | Zeit |
  |---|---|
  | Titeländerung, verwaltetes Fenster | 57.4 µs |
  | Titeländerung, nicht verwaltetes Fenster | 7.4 µs |
  | Workspace-Wechsel | 60.4 µs |
  | `MouseEnteredWindow` (no-op) | 0.03 µs |
  | Fokus-Event | 47.7 µs |

- `/home/user/windowmanager` nicht verändert. Kopie und Target-Verzeichnis gelöscht.

## Stärken
- **Architektur bleibt vorbildlich.** Der Baum ist die einzige Wahrheitsquelle, der deklarative Reconcile gibt minimale Diffs aus, Events tragen den Zustand zum Verarbeitungszeitpunkt, `check_invariants()` läuft nach jedem Simulationsschritt.
- **Saubere Fixes für H2, M2, M3 und M5.** Scrolling-Navigation über Index ±1, berücksichtigt auch Flip (`wm/commands.rs:517-539`). SlowStart als Zustandsmaschine. `UnmanagedForeground` mit komorebi-kompatibler Option. Validierung von Custom Layouts mit BSP-Fallback.
- **Dirty-Flag:** häufige No-op-Events kosten praktisch nichts, `take_effects` ohne Änderung ist leer.
- **Locked Container** halten ihren Index über Einfügen und Entfernen (`model.rs:318-370`), mit Unit-Test.
- **Doku formal vollständig.** Keine `missing_docs`-Warnungen, Begründungen für Heuristiken stehen im Code.
- **Kommandosprache:** Tokenizer folgt den `CommandLineToArgvW`-Regeln, Roundtrip ist robust, Werte werden beim Parsen geprüft.
- **Property-Harness** simuliert verzögerte Echos, Zeitsprünge, DPI-Drags und Batching. Er ist stark genug, um mit mehr Fällen bzw. einem schärferen Orakel echte Fehler zu finden.

## Gefundene Probleme

### Kritisch
Keine. Im Release-Build tritt keine Panic auf. Im ungebündelten Normalbetrieb (`take_effects` und Anwenden nach jedem Event) habe ich keinen Fensterverlust gefunden.

### Hoch
**H-A – Ein nativ maximiertes Fenster lässt sich nicht minimieren (Regression aus dem M4-Fix).**
- Fundstellen: `wm/mod.rs:611-614` (`detach()` gibt bei jedem Entfernen eines maximierten Fensters `Effect::Restore` aus). Aufgerufen aus `on_minimized` (`wm/events.rs:240`) sowie über `forget` aus `on_hidden` (`events.rs:174`) und `on_destroyed` (`events.rs:198`).
- **BESTÄTIGT:** `rv2_user_minimize_of_title_bar_maximized_window_end_to_end`, `rv2_user_minimize_of_maximized_window_is_undone`.
- Szenario: Der Nutzer maximiert ein Fenster über die Titelleiste (erkannt in `update_info`) oder mit `toggle-maximize` und klickt dann auf „Minimieren“.
  - Der Kern sendet `Restore(a)`, der Daemon stellt das Fenster wieder her.
  - Das `Restored`-Echo führt zu `restore_minimized`: Das Fenster ist zurück im Baum und fokussiert.
  - Endzustand: `minimized=false`, `maximized=false`, sichtbar, fokussiert. Die Aktion des Nutzers ist komplett rückgängig gemacht.
- Gleiche Ursache, weitere Fälle:
  - Eine App versteckt ihr maximiertes Fenster in den Tray: Der Kern sendet `Restore(w)` (`rv2_app_hide_of_maximized_window_emits_restore`). Mit `SW_RESTORE` würde das versteckte Fenster wieder angezeigt (**VERMUTET**, hängt von der Daemon-Implementierung ab).
  - Ein Fenster wird zerstört: `Restore` auf ein totes Handle (`rv2_destroy_of_maximized_window_emits_restore`).
- Fix: `Restore` nur dort ausgeben, wo Tessera das Fenster aktiv umsetzt (transfer, toggle-float, scratchpad, cross-monitor move, enforce_rules). Bei Minimize, App-Hide, Destroy und Forget nur den Marker löschen. Regressionstest mit Nutzerabsicht ergänzen.

**H-B – Verlorenes Fenster bei gebündelter Verarbeitung nach TTL-Ablauf.**
- Fundstellen: `wm/events.rs:166-181` (`on_hidden`: Ist das Fenster gewünscht sichtbar, folgt `forget`). Der Vertrag in `wm/mod.rs:19-24` erlaubt Batching ausdrücklich.
- **BESTÄTIGT:** `rv2_batched_late_hide_echo_loses_window`, zusätzlich der minimale Fall des Orakels im Projekt-Harness (oben).
- Szenario 1:
  - Hide-Modus, Wechsel von Workspace 0 auf 1 erzeugt `Hide(a)`. Das System hängt länger als 2.5 s, das Echo ist noch unterwegs.
  - Der Nutzer drückt `focus-workspace 0`. Der Daemon leert seine Queue: Befehl und verspätetes `Hidden(a)` landen in einem Batch. Die Info sagt „versteckt“, weil `Show` noch nicht angewendet ist.
  - Die Erwartung ist abgelaufen, `a` ist gewünscht sichtbar. Also gilt das Event als „App hat sich selbst versteckt“, es folgt `forget(a)`.
  - Ergebnis: `a` bleibt per `SW_HIDE` versteckt, ist nicht in der Taskleiste und nicht verwaltet. Auch `shutdown_effects` zeigt es nicht mehr an.
- Szenario 2 (nur Events, kein Befehl):
  - Fenster 1 ist per Monocle versteckt, Fenster 2 per `minimize` minimiert. Beide Echos kommen nach der TTL gemeinsam an.
  - `Minimized(2)` macht Fenster 1 wieder gewünscht sichtbar, `Hidden(1)` wird als App-Hide gewertet. Fenster 1 ist verloren.
- Ungebündelt tritt es nicht auf (`rv2_diag_late_hide_echo_states`). Gerade unter Last stauen sich aber die Events, Batching ist dann der wahrscheinlichste Fall.
- Fix: Im Hide-Modus ist jedes `Hidden`-Event bei `known_visible[w] == false` ein eigenes Echo. Dasselbe für den Zweig `events.rs:159-165` (minimiertes und dann von Tessera verstecktes Fenster). Allgemein offene Gegen-Erwartungen (ausstehendes `Show`) berücksichtigen.

### Mittel
**M-A – Kanten-Resize über die Monitorgrenze wird als Verschieben gewertet (Regression aus dem H1-Fix).**
- Fundstelle: `wm/events.rs:491-498`. Bei einem anderen Monitor unter dem Cursor wird `resize_edges` gar nicht ausgewertet.
- **BESTÄTIGT:** `rv2_resize_overshooting_monitor_edge_is_not_a_move`.
- Szenario: Fenster b liegt bei 500..1000 auf Monitor A. Der Nutzer zieht die rechte Kante bis 1050, der Cursor landet bei (1050,400). b wandert auf Monitor B.
- Fix: Zuerst `resize_edges` auswerten. Ist pro Achse eine Kante verankert, handelt es sich um einen Resize, unabhängig vom Monitor. Den Monitorwechsel nur prüfen, wenn sich alle Kanten bewegt haben (DPI-Fall).

**M-B – Der dokumentierte Batching-Vertrag gilt nicht: Befehl plus verspätete Aktivierung.**
- Fundstellen: `wm/mod.rs:19-24`, `wm/events.rs:351-367`.
- **BESTÄTIGT:** `rv2_batched_command_and_stale_activation`. Ungebündelt bleibt Workspace 1 aktiv, gebündelt springt der Monitor auf Workspace 0 zurück (`follow_activation` ist standardmäßig `true`).
- Szenario: Der Nutzer klickt ein Fenster und drückt sofort einen Workspace-Hotkey. Das FOREGROUND-Event wird erst nach dem Hotkey verarbeitet, der Hotkey wirkt also nicht.
- Variante im Minimize-Modus: Ein verspätetes eigenes Minimize-Echo im Batch hängt das Fenster als „vom Nutzer minimiert“ aus seinem Workspace aus (`rv2_batched_late_minimize_echo_detaches_window`).
- Fix: Entweder die Garantie streichen und „take_effects und anwenden nach jedem Event bzw. Befehl“ vorschreiben, oder Sichtbarkeitsentscheidungen in den Handlern gegen den zuletzt abgeglichenen Soll-Zustand treffen, z. B. `execute` sofort reconcilen lassen und offene Erwartungen beachten.

**M-C – Hide-Modus: Die Nutzer-Minimierung eines sichtbaren, aber nicht gewünschten Fensters wird als eigene gewertet. Ergebnis ist ein „Geisterfenster“.**
- Fundstellen: `wm/events.rs:226-231` (Heuristik aus dem M1-Fix, gilt in beiden Modi), `events.rs:99-101` (eine veraltete `Show`-Erwartung verschluckt ein echtes Show), `wm/mod.rs:675-680`.
- **BESTÄTIGT** durch den unveränderten Property-Test mit 200k Fällen.
- Ablauf:
  1. Pause ist aktiv. Eine Regel mit `follow` wechselt den Workspace, das alte Fenster bleibt sichtbar.
  2. Der Nutzer minimiert es. Der Kern verbucht das als eigenes Minimize.
  3. Nach Resume gibt der Kern `Show` aus, der Daemon stellt das Fenster wieder her. Die Absicht des Nutzers geht verloren.
  4. Statt `Shown` kommt nur `Restored`, die `Show`-Erwartung bleibt also offen.
  5. Das spätere echte Show der App wird von dieser Erwartung verschluckt.
  6. Endzustand: Das Fenster ist sichtbar, der Kern hält es für versteckt (Scratchpad). Es bleibt auf jedem Workspace stehen.
- Fix: Die Heuristik nur bei `window_hiding == Minimize` anwenden. Für minimierte Fenster eine `Restore`-Erwartung statt einer `Show`-Erwartung führen. Den Fall als Regression aufnehmen.

**M-D – Maximize-Zustand weiterhin inkonsistent (Rest von M4).**
- (a) Maximiert startende Fenster: `wm/mod.rs:765-769` (`try_manage`/`place_new` ignorieren `flags.maximized`), `wm/events.rs:75-91`. **BESTÄTIGT** (Kernlogik): `rv2_window_maximized_at_manage_time`.
  - Das Fenster wird ohne `Restore` gekachelt. Schon das nächste Event mit `IsZoomed`, z. B. das `WindowFocused` direkt nach dem Erzeugen, setzt `ws.maximized`.
  - Danach steht es in einer Kachel, gilt aber als maximiert und wird nicht mehr positioniert.
  - Häufig, denn Browser, Office und IDEs merken sich den maximierten Zustand.
- (b) Der Marker geht ohne `Restore` verloren: `close-workspace` (`wm/commands.rs:1253`), Monitor-Abzug (`wm/monitors.rs:250-257`) und entfernte konfigurierte Workspaces (`monitors.rs:128-129`), jeweils über `Workspace::drain` (`model.rs:415-421`).
  - **BESTÄTIGT** für `close-workspace` (`rv2_close_workspace_with_maximized_window`: Position ohne `Restore`). Für die beiden anderen Stellen analytisch.
- Fix: Beim Verwalten `Restore` vor `Position` ausgeben oder den Zustand konsistent übernehmen. `drain()` muss maximierte Fenster melden, damit der Aufrufer `Restore` ausgeben kann.

### Niedrig
- **N-1 – Rest von N4.** `wm/events.rs:300-304` sucht den Namen nur auf dem ursprünglichen Monitor. Wurde der eigene Workspace auf einen anderen Monitor verschoben, landet das Fenster auf dem falschen Workspace („4“ statt „3“). **BESTÄTIGT.** Fix: Namen zuerst auf allen Monitoren suchen.
- **N-2 – Rest von N3.** Beides **BESTÄTIGT** (Debug-Panic „attempt to add with overflow“); im Release-Build stiller Wraparound.
  - `rules.rs:251-252` (`Geometry::resolve`, nicht saturierend). Geometrie wird auch von `tessera-config` nicht auf Wertebereiche geprüft.
  - `wm/commands.rs:735-740` und `920-929`: `resize_delta` aus `WmSettings` wird im Kern nicht begrenzt; nur `tessera-config` prüft 1..2000.
- **N-3 – Doppelte Workspace-Namen.** `move-workspace-to-monitor` und `swap-workspaces-with-monitor` (`wm/commands.rs:1119-1163`) erzeugen Dubletten (`["1","2","3","4","5","2"]`), obwohl `model.rs:165` „unique per monitor“ dokumentiert. **BESTÄTIGT.** Regeln und `MinimizedFrom` per Name treffen dann den ersten Treffer.
- **N-4 – Monitor-Alias in Regeln.** `wm/mod.rs:779-782` prüft `alias == n || name.contains(n)` in einem Durchlauf. Ein Monitor „Dell Inside 27“ schnappt sich die Regel für den Alias `side`. **BESTÄTIGT** (`rv2_monitor_alias_substring`). Fix: erst Alias exakt, dann Namens-Teilstring.
- **N-5 – SlowStart ohne Timeout.** `wm/mod.rs:749-760`. Geht der Recheck verloren, wird das Fenster nie verwaltet, auch nicht 60 s später durch Fokus- oder Titel-Events. **BESTÄTIGT** (`rv2_slow_start_without_recheck`). Fix: Deadline speichern.
- **N-6 – Minimize-Modus: App versteckt ein von Tessera minimiertes Fenster und zeigt es wieder.** Das Fenster bleibt minimiert und unverwaltet (`wm/events.rs:103-110`), ist aber über die Taskleiste erreichbar. **BESTÄTIGT** (Harness).
- **N-7 – Doku.**
  - Die Effekt-Reihenfolge in `event.rs:70-71` ist unvollständig: `Restore`, `Close`, `Recheck` und Positionen aus `queue_position` stehen davor.
  - Die Semantik von `Effect::Restore` für versteckte Fenster ist nicht festgelegt (relevant für H-A).
- **N-8 – Tests und Infrastruktur.**
  - `container_lock_command` (`wm/tests.rs:1948-1952`) enthält toten Code und verändert `h.wm.settings` direkt.
  - `.github/workflows` ist leer. Die Property-Tests laufen standardmäßig nur mit 300 Fällen.

## Was für eine höhere Note nötig wäre
1. **H-A und H-B beheben**, mit Regressionstests aus Sicht der Nutzerabsicht (eine Minimierung bleibt bestehen; ein von Tessera verstecktes Fenster wird nie vergessen).
2. **Batching-Vertrag klären.** Entweder Äquivalenz garantieren und testen (Property-Op: Befehle zusammen mit verspäteten Echos ohne `take_effects`) oder den Vertrag auf „nach jedem Input anwenden“ einschränken.
3. **M-A bis M-D beheben**: Resize vor Monitorwechsel prüfen, M1-Heuristik nur im Minimize-Modus, Erwartungen für minimierte Fenster, Maximize-Zustand beim Verwalten und bei `drain()`.
4. **Testtiefe erhöhen:**
   - Orakel für verlorene Fenster (App-Hide und Nutzer-Minimize im Harness mitführen).
   - Orakel für die Nutzerabsicht.
   - Simulator: Maximize-Zustand beim Start, `SW_RESTORE`-Semantik, Location-Change-Events nach `Position`.
   - Den 200k-Fall als Regressions-Seed aufnehmen.
   - CI mit nächtlichem Lauf über 100k oder mehr Fälle.
5. **Feature-Lücken schließen:** `cloak`-Hiding, Regel-Befehle zur Laufzeit, `named-workspace-*`, `toggle-float-override`, `cycle-stack-index`/`promote-window`.
6. Die Niedrig-Punkte N-1 bis N-8 abarbeiten.

## Begründung der Note
**Warum nicht 8.0 oder höher:** Die Fix-Runde hat drei Regressionen eingeführt. Die schwerste ist Fehler H-A: Ein maximiertes Fenster lässt sich nicht minimieren, und das ist eine Alltagsaktion. Der neu dokumentierte Aufrufvertrag verspricht eine Äquivalenz, die nicht gilt. Wer ihm folgt, verliert unter Last Fenster (H-B), also genau die Fehlerklasse, gegen die Tessera antritt. Der eigene Property-Test des Projekts scheitert, sobald man ihn mit 200 000 statt 5 000 Fällen laufen lässt. Ein strengeres Orakel findet in Sekunden verlorene Fenster. Für „enterprise-grade / bug proof“ sind das zu viele bestätigte Abweichungen (17 rote Tests).

**Warum nicht 7.0 oder schlechter:** Die meisten Altbefunde sind sauber und mit Tests behoben (H1, H2, M1, M2, M3, M5, N1, N2, N5–N9). Die Doku ist formal vollständig, die Performance dank Dirty-Flag sehr gut, und der Funktionsumfang ist deutlich erweitert. Im Release-Build gibt es keine Panic. Ungebündelt habe ich keinen dauerhaften Fensterverlust gefunden. Alle gefundenen Fehler sind lokal und mit überschaubarem Aufwand zu beheben.

Die gewichtete Rechnung ergibt 7.605, gerundet **7.6**. Das liegt unter der Schwelle von 8.5, also **NICHT BESTANDEN**.

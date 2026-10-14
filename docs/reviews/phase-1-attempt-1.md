# Review Phase 1 – tessera-core
**Note: 7.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
`tessera-core` ist architektonisch stark. Der Baum ist die einzige Wahrheitsquelle, ein deklarativer Reconcile gibt nur Diffs aus, und selbst ausgelöste Hide/Show/Minimize-Events werden zuverlässig herausgefiltert. Der Code ist frei von `unwrap`, clippy läuft mit `-D warnings` sauber durch, und ein sehr guter Property-Test-Harness simuliert ein Betriebssystem mit verzögerten Echo-Events. Alle 132 Tests und 2×5000 Property-Fälle bestehen. Mit gezielten Tests (Kopie unter `/tmp/review-copy`) habe ich trotzdem **16 reale Fehler bzw. Abweichungen bestätigt**, darunter zwei schwere: Ein Drag über Monitorgrenzen bei gemischter DPI zerstört das Layout, und im Scrolling-Layout lassen sich Spalten außerhalb des sichtbaren Bereichs nicht per Richtungsbefehl erreichen. Dazu kommt, dass die Klasse der „verschwindenden Fenster“ im Minimize-Modus weiterhin existiert. Für den Anspruch „enterprise-grade, bug proof, weniger buggy als komorebi“ reicht das noch nicht.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35% | 6.5 | Invarianten halten unter 10k Zufalls-Sessions, und im normalen Betrieb tritt keine Panic auf. Bestätigt sind aber 2 schwere und 6 mittlere Logikfehler (DPI-Drag, Scrolling-Navigation, verspätetes Minimize-Event, SlowStart wirkungslos, Befehle auf das falsche Fenster, Maximize-Zustand, ungeprüfte Custom Layouts, Batching-Vertrag). |
| Feature-Vollständigkeit vs. komorebi | 20% | 7.5 | Alle 9 komorebi-Layouts plus Custom, Flip, Layout-Rules, Stacks, Monocle, Float, Maximize, Workspace-/Monitor-Operationen, Regeln mit Initial/Always und Slot, Hot-Plug, Session-Restore; Scratchpad und Sticky als Mehrwert. Es fehlen: Container-Lock, Floating-Layer-Toggle, Hiding-Behaviour `cloak` (komorebi-Default), Verschieben/Senden zum letzten Workspace, dynamische Workspaces, mehrere Laufzeit-Toggles und -Setter, `unmanaged_window_operation_behaviour`. |
| Testqualität & Abdeckung | 15% | 8.0 | Hervorragender OS-Simulator mit verzögerten Echos und 13 Regressions-Seeds. Lücken: Der TTL-Ablauf wird nie getestet (die Zeit steigt nur um 10 ms pro Tick), Drags testen keine Größenänderung, gemischte DPI, Scrolling-Navigation, Custom Layouts im WM, Event-Batching und realistisches SlowStart-Timing fehlen. |
| Performance / geringe Last | 10% | 8.5 | Etwa 47 µs pro Event inklusive Reconcile bei 300 Fenstern, 3 Monitoren und 200 Regeln (Release). Die Komplexität ist O(N) pro Event. Allerdings wird bei jedem `take_effects` voll neu berechnet, auch wenn sich nichts geändert hat (es gibt kein Dirty-Flag). |
| Codequalität | 10% | 8.0 | Idiomatisch, klare Module, strenge Lints. Kleinere Mängel: öffentliche mutable Felder in `Workspace` widersprechen der eigenen Doku, eine Tupel-API, toter Code (`LayoutContext.focused`, `supports_resize`), doppelte Migrationslogik in `monitors.rs` und `session.rs`. |
| Dokumentation | 10% | 7.5 | Sehr gute Modul-Dokumentation und Begründungen (stale Notifications, Design-Prinzipien). Aber 422 `missing_docs`-Warnungen, ein undokumentierter Aufrufvertrag für `take_effects`, und die Doku zu `RuleOption` beschreibt Verhalten, das nicht implementiert ist. |

Gewichtet: 2.275 + 1.5 + 1.2 + 0.85 + 0.8 + 0.75 = **7.375 ≈ 7.4**

## Ausgeführte Prüfungen
- `CARGO_TARGET_DIR=/tmp/review-target cargo test -p tessera-core` → **132 passed**, 0 failed (Doctests: 0).
- `cargo clippy -p tessera-core --all-targets -- -D warnings` → **sauber** (Exit 0).
- `PROPTEST_CASES=5000 cargo test --release -p tessera-core wm::tests::random_sessions` → **2 passed** (`random_sessions_hide` und `_minimize`, je 5000 Fälle, 1.35 s).
- `cargo doc` mit `-D rustdoc::broken_intra_doc_links` → sauber; mit `-W missing_docs` → 422 Warnungen (viele davon triviale Enum-Varianten und Felder).
- **Eigene Bestätigungstests** (angehängt an `/tmp/review-copy/crates/core/src/wm/tests.rs`, Abschnitt „REVIEW CONFIRMATION TESTS“, Präfix `review_`): 18 Tests, davon **16 schlagen erwartungsgemäß fehl** und bestätigen die unten genannten Probleme. 2 bestehen (`review_hide_hiding_late_own_hide_event` und ein rein informativer Monocle-Test).
- Mikro-Benchmark `review_perf_reconcile` (Release, `--ignored`):
  - Titeländerung eines verwalteten Fensters plus Reconcile: 46.7 µs
  - Titeländerung eines nicht verwalteten Fensters: 50.8 µs
  - Workspace-Wechsel: 60.7 µs
- Am Repository `/home/user/windowmanager` habe ich nichts verändert.

## Stärken
- **Deklarativer Reconcile.** `known_visible`, `applied`, `alpha_state` und `border_state` erzeugen nur minimale Effekt-Diffs. Die Reihenfolge der Effekte ist dokumentiert.
- **Filter für selbst verursachte Events** mit Zähler und TTL. Dazu kommt die Regel, dass ein Event den Fensterzustand zum Zeitpunkt der Verarbeitung beschreibt. Das löst die meisten Race-Conditions elegant; im Hide-Modus sind sogar Events nach Ablauf der TTL abgesichert (`wm/events.rs:127-142`).
- **Hot-Plug mit Blueprint und `Origin`.** Fenster kommen auf ihren Monitor zurück; Fenster, die der Nutzer selbst verschoben hat, bleiben, wo sie sind (`monitors.rs:242-372`).
- **`check_invariants()`** wird nach jedem Simulationsschritt geprüft; die Property-Tests decken Hide- und Minimize-Modus ab.
- **Rechteckberechnung exakt:** gewichtete Splits ohne Rundungslücken, per Proptest nachgewiesen (`geometry.rs:274-306`, `layout/mod.rs:624-648`). Die Layouts stimmen mit komorebi überein (BSP-Spirale, Ultrawide-Reihenfolge).
- **Kommandosprache:** komorebic-kompatibel, Tippfehler-Vorschläge per Editierdistanz, Serde-Roundtrip, Help-Tabelle als Single Source.
- **Regeln:** kompilierte Matcher, Regex mit `size_limit`, `negate`, Zusammenführung mehrerer Regeln, `Enforce::Initial/Always`, `slot` für feste Plätze, Geometrie in px oder %.

## Gefundene Probleme

### Kritisch
Keine. Ich habe keine Panic im normalen Betrieb und keinen endgültigen Fensterverlust gefunden.

### Hoch
**H1 – Drag über Monitorgrenzen bei unterschiedlicher DPI wird als Resize gewertet** (`wm/events.rs:411-453`; die Resize-Prüfung in Z. 418-419 läuft vor der Monitorprüfung in Z. 455). **BESTÄTIGT** (`review_cross_monitor_drag_with_dpi_size_change`).
- Szenario: Ein Fenster wird von einem 100%- auf einen 125%-Monitor gezogen. Die App skaliert sich per `WM_DPICHANGED` von 500×800 auf 625×1000. Das gilt als `resized`, und die Kantendeltas von etwa 700 px landen im BSP-Split.
- Ergebnis: `splits=[0.95]`, das Nachbarfenster schrumpft auf 50 px, das gezogene Fenster springt auf den Ursprungsmonitor zurück.
- Gleiches passiert beim Ziehen eines maximierten Fensters mit Größenänderung (`splits=[0.7]`).
- Fix: Liegt `monitor_at(cursor)` auf einem anderen Monitor als `mi`, immer als Move behandeln (komorebi macht das so). Als Resize nur werten, wenn die gegenüberliegende Kante innerhalb der Toleranz stehen bleibt.

**H2 – Scrolling-Layout: Richtungsfokus und -verschieben erreichen keine Spalten außerhalb des sichtbaren Bereichs** (`wm/commands.rs:459-480`, `507-522`; `layout/mod.rs:466-472`; `navigation.rs:27`). **BESTÄTIGT** (`review_scrolling_directional_focus_reaches_offscreen_columns`, `review_scrolling_directional_move`).
- Ursache: Unsichtbare Container haben das Rechteck `None` und werden von `find_neighbor` übersprungen.
- Szenario: 4 Fenster, 2 sichtbare Spalten. Dreimal `focus left` bleibt auf Spalte 3 hängen, `move left` bleibt bei Index 2. Am Rand des sichtbaren Bereichs springt der Fokus auf den Nachbarmonitor, statt weiterzuscrollen. Damit ist die primäre Navigation eines Layouts im Stil von PaperWM/niri kaputt.
- Fix: Für Scrolling links/rechts als Index ±1 behandeln (dann scrollt der Reconcile mit) und erst am Ende der Spaltenreihe den Monitor wechseln.

### Mittel
**M1 – Minimize-Hiding: Ein verspätetes eigenes Minimize-Event (> TTL von 2.5 s, `wm/mod.rs:41`) wird als Nutzer-Minimierung gewertet** (`wm/events.rs:168-216`). **BESTÄTIGT** (`review_minimize_hiding_late_own_minimize_event`: danach liefert `locate(a)` den Wert `None`).
- Szenario: System unter Last, Workspace-Wechsel. Das Fenster fällt aus seinem Workspace und taucht beim Zurückwechseln nicht wieder auf. Das ist genau die Bug-Klasse, die das Design verhindern soll.
- Der Hide-Modus hat dafür die Heuristik `ours_possible`, der Minimize-Modus nicht.
- Fix: Ist das Fenster gerade nicht gewünscht sichtbar und `window_hiding == Minimize`, nur `known_visible=false` setzen und zurückkehren.

**M2 – `SlowStart` wird durch die unmittelbar folgende Aktivierung ausgehebelt** (`wm/mod.rs:658-663`, `wm/events.rs:284-288`). **BESTÄTIGT** (`review_slow_start_bypassed_by_focus_event`).
- Nach `WindowShown` steht das Fenster in `rechecking`. Das wenige ms später folgende `WindowFocused` ruft `try_manage` auf, und `!rechecking.contains(&w)` ist false. Das Fenster wird also sofort verwaltet, die Option ist praktisch wirkungslos.
- Fix: Solange ein Recheck läuft und das Fenster nicht erzwungen verwaltet wird, `false` zurückgeben. Den Zustand „schon neu geprüft“ getrennt markieren.

**M3 – Befehle wirken auf das im Baum fokussierte Fenster, auch wenn ein nicht verwaltetes Fenster im Vordergrund ist** (`wm/mod.rs:251-263`, `wm/commands.rs:189-198`). **BESTÄTIGT** (`review_close_targets_foreground_dialog_owner`).
- Szenario: Ein modaler, vom Hauptfenster besessener Dialog ist im Vordergrund (er wird ignoriert). Der Hotkey `close` erzeugt `Effect::Close(owner)` und schließt das Hauptfenster hinter dem Dialog.
- Dasselbe gilt für `minimize`, `toggle-float` und die move/send-Befehle.
- Fix: Ist das Vordergrundfenster bekannt, sichtbar und nicht verwaltet, `NoFocusedWindow` zurückgeben. Alternativ eine konfigurierbare Option wie komorebis `unmanaged_window_operation_behaviour`.

**M4 – Der native Maximierungszustand driftet** (`wm/commands.rs:807-825`; `wm/mod.rs:876`; `wm/events.rs:504-514`; `model.rs:326-341`). **BESTÄTIGT** (`review_drag_of_maximized_tiled_window`, `..._same_size`, `review_transfer_maximized_window`).
- (a) Der Nutzer zieht ein per `toggle-maximize` maximiertes Fenster. `ws.maximized` bleibt gesetzt, das Fenster wird nie wieder gekachelt und liegt frei über dem Nachbarn.
- (b) `send-to-workspace`, `toggle-float` und `take_container` löschen `maximized`, ohne `Effect::Restore` zu senden. Das Fenster bleibt nativ maximiert und wird gleichzeitig vom Layout positioniert.
- Fix: Beim Entfernen des Fensters `Restore` ausgeben, den Drag eines maximierten Fensters als Ende der Maximierung werten, `flags.maximized` in `update_info` auswerten.

**M5 – Custom Layouts werden im Core nie validiert** (`layout/custom.rs:441-470`, Z. 455 überschreibt `counts[primary]`; der Vertrag steht in `layout/mod.rs:325`; `wm/mod.rs:167-169` und `wm/commands.rs:399-404` prüfen nur, ob der Name existiert). **BESTÄTIGT** (`review_invalid_custom_layout_hides_windows`).
- Ohne Primary-Spalte liefert `arrange` weniger Rechtecke als Container. Das dritte Fenster wird versteckt und ist per Richtungsnavigation nicht mehr erreichbar.
- Zusätzlich widersprechen sich `is_desired_visible` und `desired_layout`.
- Fix: `CustomLayout::validate()` in `WindowManager::new` und `update_settings` aufrufen, und `arrange` defensiv auf `count` Einträge auffüllen (z. B. mit BSP als Fallback).

**M6 – Undokumentierter Aufrufvertrag: Nach jedem Event muss `take_effects()` aufgerufen werden** (`wm/events.rs:295-310` verlässt sich auf `known_visible`, das erst im Reconcile in `wm/mod.rs:917-938` gesetzt wird). **BESTÄTIGT** (`review_batched_events_rule_placement_does_not_switch_workspace`).
- Szenario: Der Daemon verarbeitet `WindowShown` und `WindowFocused` gebündelt. Ein per Regel auf einen inaktiven Workspace platziertes Fenster (ohne `follow`) zieht den Fokus mit, und der Monitor wechselt auf diesen Workspace.
- Fix: `known_visible` bzw. einen Platzierungsmarker direkt in `place_new` setzen, oder den Vertrag in `handle_event` und `take_effects` dokumentieren.

### Niedrig
- **N1 – komorebic-Alias falsch.** `cycle-move-workspace-to-monitor` wird auf einen Index-Befehl abgebildet, `... next` scheitert beim Parsen (`command.rs:737`). **BESTÄTIGT.**
- **N2 – Display/Parse-Roundtrip kaputt.** `save "C:\my dir\"` ergibt „unterminated double quote“ (`command.rs:314-318`, `352-358`). **BESTÄTIGT.** Fix: Backslash vor einem Anführungszeichen und am Stringende escapen.
- **N3 – Integer-Overflow bei extremen Konfigurationswerten.** Im Debug-Build eine Panic in `Sides::add` (`geometry.rs:56`), im Release-Build stiller Wraparound. Weitere Stellen: `geometry.rs:170, 222-224, 237-240`, `rules.rs:227-228`, `commands.rs:307`. **BESTÄTIGT.** Fix: saturierende Arithmetik bzw. Wertebereiche beim Laden der Settings prüfen.
- **N4 – `MinimizedFrom.workspace` speichert einen Index** (`wm/mod.rs:76-82`). Nach `move-workspace-to-monitor` wird das Fenster im falschen Workspace wiederhergestellt („4“ statt „3“). **BESTÄTIGT.** Fix: den Workspace-Namen speichern.
- **N5 – Sticky-Fenster werden beim Abziehen ihres Monitors nicht migriert** (`monitors.rs:242-285` ignoriert `self.sticky`). Das Rechteck bleibt auf dem entfernten Monitor. **BESTÄTIGT** auf Core-Ebene.
- **N6 – Wirkungslose Regel-Optionen.** `RuleOption::ObjectNameChange` und `TrayAndMultiWindow` sind dokumentiert, haben aber keine Wirkung (`rules.rs:77-88`; ausgewertet werden nur `SlowStart` und `Layered`). Die Doku ist irreführend. Analytisch.
- **N7 – `LayoutParams.columns` wird von Columns, HorizontalStack und Ultrawide gemeinsam genutzt** (`layout/mod.rs:240`, `resize.rs:135-138`). Ein Resize im Ultrawide-Layout verzerrt nach einem Layoutwechsel die Spalten. Vermutet.
- **N8 – `apply_layout_state` setzt `layout_overridden` nicht** (`commands.rs:1052-1062`). Mit `layout_rules` wird ein per Quick-Load geladenes Layout ignoriert. Analytisch.
- **N9 – Kleinkram.**
  - `release()` registriert ein `expect_show`, das `forget()` sofort wieder löscht (`mod.rs:570-582`).
  - `LayoutContext.focused` und `Layout::supports_resize` werden nie benutzt.
  - `Workspace` hat öffentliche mutable Felder, obwohl die Doku sagt „callers cannot corrupt the state“ (`model.rs:4-5`, `149-169`).
  - `reconcile` rechnet bei jedem Aufruf alles neu, auch wenn kein Zustand geändert wurde (`mod.rs:810-848`). Ein Dirty-Flag würde Titel- und Fokus-Events auf O(1) bringen.

## Was für eine höhere Note nötig wäre
1. H1 und H2 beheben, mit Regressionstests: Drag mit Größenänderung über Monitorgrenzen, Navigation im Scrolling-Layout.
2. M1 bis M6 beheben. Besonders wichtig sind die TTL-Heuristik im Minimize-Modus, das SlowStart-Gating, die Behandlung nicht verwalteter Vordergrundfenster, saubere Übergänge des Maximize-Zustands und die Validierung von Custom Layouts im Core.
3. Den Property-Test erweitern:
   - Zeitsprünge über die TTL (`h.now += 3000`)
   - Drags mit Größenänderung und gemischte DPI
   - Custom Layouts, Regeln, Scrolling
   - gebündelte Events ohne `settle()` dazwischen
   - Oracle-Prüfung: Jedes nicht minimierte, verwaltete Fenster ist nach dem Flush genau dann sichtbar, wenn es gewünscht ist (`assert_consistent` pro Schritt).
4. Fehlende Kernfunktionen nachziehen: Container-Lock, Floating-Layer-Toggle, Modellierung von Cloak-Hiding, Verschieben/Senden zum letzten Workspace, `focus-monitor-at-cursor`, dynamische Workspaces, Laufzeit-Toggles und -Setter.
5. Den Aufrufvertrag zu `take_effects` dokumentieren, die Doku zu `RuleOption` korrigieren, `#![warn(missing_docs)]` einführen und saturierende Geometrie-Arithmetik verwenden.

## Begründung der Note
**Warum nicht 7.9:** Die zwei schweren Fehler treffen genau die Kernversprechen: Multi-Monitor-Robustheit bei gemischter DPI, was bei Laptop plus externem Monitor der Normalfall ist, und ein beworbenes Layout. Dazu bleibt im Minimize-Modus die „verschwindende Fenster“-Klasse offen, die das Design ausdrücklich verhindern will. Eine dokumentierte Option (SlowStart) ist wirkungslos, und `close` kann das falsche Fenster schließen. In wenigen Stunden ließen sich 16 Abweichungen mit Tests belegen. Die Testsuite ist also elegant, aber nicht erschöpfend genug für „bug proof“.

**Warum nicht 6.9:** Es gibt keine Panic und keinen dauerhaften Fensterverlust im Normalbetrieb. Die Invarianten halten unter 10.000 Zufalls-Sessions mit verzögerten Events. Die Architektur ist durchdacht, alle Fixes sind lokal und klein, die Performance ist sehr gut (unter 50 µs pro Event bei 300 Fenstern), und die Feature-Abdeckung der Kernschicht ist breit.

Die gewichtete Rechnung ergibt 7.375, gerundet **7.4**. Das ist deutlich unter der Schwelle von 8.5, also **NICHT BESTANDEN**.

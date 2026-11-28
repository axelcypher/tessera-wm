# Review Phase 3 – Windows-Daemon (Versuch 16, Nachprüfung: P3v15-N1 bis N5)
**Note: 8.5 / 10** — BESTANDEN (Schwelle 8.5)

Nachprüfung des Commits `e1ed94b` auf `dev`, der auf `952e78a` aufbaut. Mit `952e78a` werden
Fenster, die bei gedrückter primärer Maustaste erscheinen, erst nach dem Loslassen eingeordnet.
`e1ed94b` behebt die Befunde P3v15-N1 bis N5. Der Kern ist das neue
`Event::HeldReleased { info, cursor }`. Diese Meldung schickt der Daemon statt `Event::Recheck`,
wenn das Fenster gehalten wurde (`WindowManager::was_held`). Der Core prüft das Fenster dann in
`on_recheck` neu. Wird es dabei verwaltet, platziert er es über `on_move_resize_end` am Ablageort
und merkt es in `dropped`. So zählt ein spätes `MoveResizeEnded` nicht als zweiter Drop.
`MoveResizeStarted`, `on_destroyed` und `forget` räumen den Eintrag weg. Kommt ein `MoveSizeEnd`
für ein gehaltenes, nicht verwaltetes Fenster, plant der Daemon den Recheck sofort ein. Dazu
kommen Doku (`docs/configuration.md`, CHANGELOG), ein Punkt in der Test-Checkliste von
`HANDOFF.md` und die übernommenen Review-Tests. Kriterien und Gewichte sind dieselben wie in
Versuch 15.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-16.rs` (eine Makro-Gruppe). Zum Ausführen habe ich sie temporär
per `include!` an `crates/daemon/src/manager/tests.rs` angehängt. Diese Datei und die vier
Mutationen in `wm/events.rs` und `manager.rs` (siehe unten) habe ich danach aus
Sicherungskopien zurückgesetzt. `git status` zeigt nur die neue Testdatei und diesen Bericht.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.3 | Der Hauptfall stimmt jetzt in beiden Reihenfolgen. Beim Ziehen auf den zweiten Monitor landet das Fenster dort, und ein spätes `MoveSizeEnd` bewegt nichts mehr. Kommt `MoveSizeEnd` zuerst, wird das Fenster sofort eingeordnet. Beim Andocken endet der Move-Loop, während die Taste noch gedrückt ist; dann pollt der Timer weiter. Ein veralteter Eintrag in `dropped` verschluckt keinen späteren echten Drag, weil `MoveResizeStarted` ihn löscht (eigener Test). Abzug: Die Ablage-Platzierung gilt für jedes gehaltene Fenster, auch für eines, das nie gezogen wurde. Ein Fenster, das beim Doppelklick schon vor dem Loslassen erscheint, tauscht deshalb den Platz mit der Kachel unter dem Mauszeiger (P3v16-N1, Mittel). Dazu kommen Randfälle, in denen der Ablageort falsch oder gar nicht zählt: `append` und Stapel-Gruppen (N2), Monocle (N3), `slow-start` (N4) und Ziehen über 30 s (N5). |
| Feature-Vollständigkeit | 20 % | 8.6 | Tab herausziehen, andocken, wieder herausziehen und auf einem Monitor ablegen sind vollständig umgesetzt. Ein schwebendes Fenster (Regel), ein maximiert startendes Fenster, das Scratchpad und der pausierte Betrieb verhalten sich richtig (eigene Tests). P3v15-N2 ist als Grenze dokumentiert. Bei Monocle und `slow-start` zählt der Ablageort nicht (N3, N4). |
| Testqualität & Abdeckung | 15 % | 8.2 | Die acht Review-Tests sind übernommen, darunter zwei Monitore, die Reihenfolge von Poll und `MoveSizeEnd` sowie `manage` während des Haltens. Zwei der neuen Mechanismen prüft aber kein Test des Commits. Ohne `dropped.remove` in `MoveResizeStarted` und ohne den sofortigen Recheck bei `MoveSizeEnd` bleiben alle regulären Tests grün; erst meine Tests scheitern (P3v16-N6). Im Core gibt es keinen Test für `HeldReleased`/`dropped` (die Core-Lib hat weiterhin 452 Tests). |
| Performance / geringe Last | 10 % | 9.3 | Unverändert sparsam. Dazu kommen ein Aufruf von `cursor_position` je Freigabe und eine `BTreeSet`. Gepollt wird wie bisher nur, solange ein Fenster gehalten wird. |
| Codequalität | 10 % | 8.8 | `on_recheck` fasst `Recheck` und `HeldReleased` gut zusammen, die Kommentare sind klar. `was_held` und `is_held` sind sauber getrennt. Abzug: Der Kommentar „Dragged … and dropped“ (`events.rs:98-103`) behauptet eine Voraussetzung, die der Code nicht prüft (N1). Außerdem nutzt der neue Pfad `tiled_drag_end` auch für ein frisch eingefügtes Fenster. Das übernimmt Annahmen eines echten Drags (ganzer Container, Monocle), die für ein neues Fenster nicht passen (N2, N3). |
| Dokumentation | 10 % | 8.6 | P3v15-N3 (Chrome/Edge, Anwendungen, die das Fenster erst beim Loslassen erzeugen) und N4 (Checkliste) sind sauber behoben, die Grenze aus N2 ist genannt, der CHANGELOG ist angepasst. Abzug: Nicht erwähnt sind das Verhältnis zu den Regeln (ein `workspace`/`monitor`-Ziel verliert gegen den Ablageort auf einem anderen Monitor; der Hinweis „following the rules above“ ist entfallen), Monocle und die Platzierung von Fenstern, die nur unter gedrückter Taste erschienen sind (P3v16-N7). |

Rechnung: 0.35·8.3 + 0.20·8.6 + 0.15·8.2 + 0.10·9.3 + 0.10·8.8 + 0.10·8.6
= 2.905 + 1.720 + 1.230 + 0.930 + 0.880 + 0.860 = **8.525 ≈ 8.5**

Bestanden, knapp. Die Meldung des Auftraggebers ist im Hauptablauf gelöst. Das Layout bleibt
beim Ziehen ruhig, und das Fenster landet dort, wo man es fallen lässt, unabhängig vom Timing.
Offen ist N1: Ein Fenster, das gar nicht gezogen wurde, wird trotzdem „abgelegt“. Das tritt
seltener auf, bringt aber genau das Springen des Layouts zurück, über das sich der Auftraggeber
beschwert hat. Die Behebung ist klein. Ich empfehle sie zeitnah, zusammen mit N6.

## Status früherer Befunde
| Befund | Schweregrad | Status | Nachweis |
|---|---|---|---|
| P3v15-N1 – Ablageort zählt nicht, je nach Timing doch | Mittel | **behoben** für den Hauptfall | `on_recheck` (`events.rs:79-106`) platziert über `on_move_resize_end`; `dropped` (`events.rs:61-67`) verschluckt das späte `MoveSizeEnd`; sofortiger Recheck bei `MoveSizeEnd` (`manager.rs:1132-1137`). Tests `torn_tab_dropped_on_the_second_monitor_lands_there`, `torn_tab_placement_does_not_depend_on_when_the_move_end_comes`, eigene `p3v16_ok_*`. Randfälle siehe N1 bis N5. |
| P3v15-N2 – Einzeltab-Fenster: Layout springt beim Andocken | Niedrig | **behoben** (als Grenze dokumentiert) | `docs/configuration.md:895-897`; Test `single_tab_window_attached_and_detached_during_the_drag`. |
| P3v15-N3 – Beispiele in der Doku gehen zu weit | Niedrig | **behoben** | `docs/configuration.md:888-894` nennt Chrome/Edge und erklärt, warum andere Anwendungen nicht betroffen sind. |
| P3v15-N4 – kein Punkt in der Test-Checkliste | Niedrig | **behoben** | `HANDOFF.md:182-185` (andocken, ablegen, zweiter Monitor, Einzeltab, vertauschte Tasten). Touch, Touchpad und der Doppelklick-Fall fehlen (siehe N1). |
| P3v15-N5 – Tests bilden den Move-Loop nicht ab | Niedrig | **teilweise behoben** | Die Review-Tests sind übernommen und die `bug`-Tests umgedreht (`manager/tests.rs:805-1015`). Die neuen Mechanismen des Commits sind nicht vollständig abgedeckt (N6). |

P3v12-N1 (Niedrig) und R3-7 bleiben offen. Diese Nachprüfung berührt sie nicht.

## Geprüft
1. **Platzierung über `on_move_resize_end` (Sonderfälle).** `try_manage` → `place_new` fügt das
   Fenster nach Regeln und `new_window_position` ein. Danach wird es behandelt wie ein dorthin
   gezogenes Fenster:
   - *Tiled, `create` (Standard):* Auf einem anderen Monitor nimmt es `take_container` von der
     Standardstelle und fügt es auf dem Ziel-Monitor an der Kachel unter dem Cursor ein
     (`events.rs:1050-1063`). Auf demselben Monitor tauscht es den Platz mit der Kachel unter dem
     Cursor (`:1066-1072`). `applied` kennt das neue Fenster noch nicht, deshalb kann
     `resize_edges` nie fälschlich ein Resize erkennen. Richtig.
   - *Schwebend (Regel, `float_non_resizable`):* Wechselt bei Bedarf auf den Monitor unter dem
     Cursor (eigener Test). Auf demselben Monitor bleibt ein `pending_rect` aus der
     `geometry` der Regel gültig. Das Fenster springt dann auf die Regelgeometrie. Für ein neues
     Fenster ist das vertretbar.
   - *Scratchpad und sticky:* `on_move_resize_end` ändert nichts, das Scratchpad-Fenster bleibt
     verborgen (eigener Test). Richtig.
   - *Maximiert startend:* `restore_native` in `try_manage`, danach normal gekachelt am Ablageort
     (eigener Test). Fullscreen und schwebend maximiert bleiben, wie sie sind.
   - *Workspace ohne Kachelung:* Das Fenster bleibt am abgelegten Rechteck. Der Ziel-Monitor kommt
     aus dem Rechteck, nicht aus dem Cursor, genau wie beim normalen Drag.
   - *Pausiert:* `on_move_resize_end` merkt sich nur das Rechteck, nichts wird bewegt (eigener
     Test).
   - *Regel mit `workspace`/`monitor`:* Liegt der Ablageort auf einem anderen Monitor, gewinnt er
     gegen die Regel. Das Fenster kommt auf den fokussierten Workspace dort (eigener Test). Liegt
     er auf dem Monitor der Regel, bleibt es auf dem Workspace der Regel, also unsichtbar, wenn
     dieser nicht aktiv ist. Vor `952e78a` war es genauso (sofort verwaltet, dann
     `tiled_drag_end`). Die Doku sagt dazu nichts (N7).
   - *Monocle, `append`, Stapel-Gruppen:* siehe N2 und N3.
   - `placed_hidden` kann nach einem Wechsel auf einen sichtbaren Workspace stehen bleiben.
     Unschädlich: Es wirkt nur bei unsichtbaren Fenstern, und `reconcile` leert es.
2. **Aufräumen von `dropped`.** Der Eintrag entsteht nur in `on_recheck` und nur dann, wenn das
   Fenster wirklich verwaltet und mit Cursor platziert wurde. `MoveResizeEnded` (verbraucht),
   `MoveResizeStarted`, `on_destroyed` und `forget` entfernen ihn. Veraltet ist er immer dann,
   wenn `MoveSizeEnd` vor dem Recheck kam (der Hauptweg seit diesem Commit) oder wenn das Fenster
   nie gezogen wurde (N1). Ein späterer echter Drag beginnt mit `MoveSizeStart`, wird zu
   `MoveResizeStarted` und löscht den Eintrag, ist also nicht betroffen
   (`p3v16_ok_stale_dropped_entry_does_not_swallow_a_later_drag`). `MoveResizeEnded` entsteht
   nur an einer Stelle (`manager.rs:1140`), immer nach einem `MoveSizeStart` desselben Move-Loops.
   Ein `MoveSizeEnd` ohne vorheriges `MoveSizeStart` ist mir unter Windows nicht bekannt. Einzige
   Ausnahme ist N5: Dort steht der Eintrag für den *laufenden* Drag. `self.dragging = None` im
   verschluckten Zweig ist unschädlich, weil es nur einen Move-Loop zur Zeit gibt.
3. **Daemon.** `MoveSizeEnd` eines gehaltenen Fensters plant `TimerKey::Recheck` sofort ein
   (`manager.rs:1132-1137`). Der Timer prüft weiterhin `is_held && is_window &&
   primary_button_down` (`:1348`). Beendet Chrome den Move-Loop beim Andocken bei noch gedrückter
   Taste, wird also weiter gepollt. Danach entscheidet `was_held` zwischen `HeldReleased` und
   `Recheck` (`:1353-1359`). Ist das Fenster nicht mehr vorhanden, gibt es wie bisher
   `WindowDestroyed`.
4. **slow-start.** Ein slow-start-Fenster, das gehalten wurde, startet nach dem Loslassen seine
   Verzögerung neu. Das ist richtig und bleibt so. Den Cursor merkt sich dabei aber niemand. Der
   spätere einfache Recheck platziert das Fenster wie ein neues (N4).
5. **Doku.** `configuration.md:888-897` ist richtig für Chromium und nennt die Grenze beim
   Einzeltab-Fenster. Der CHANGELOG-Eintrag (`CHANGELOG.md:32-35`) passt. Der Checklistenpunkt in
   `HANDOFF.md:182-185` deckt die Windows-Abläufe ab.
6. **Prüfungen.** `cargo fmt --all -- --check` ist sauber.
   `cargo clippy -p tessera-core -p tessera-daemon --all-targets --no-deps -- -D warnings` ist
   sauber, ebenso mit `--target x86_64-pc-windows-gnu` (nur die bekannte `windres`-Warnung des
   Build-Skripts). `cargo test -p tessera-core -p tessera-daemon`: Core-Lib 452 (1 ignoriert),
   Daemon-Lib 282 (2 ignoriert), alle Integrationstests grün.
7. **Mutationen** (zurückgesetzt):
   - M1: ohne `self.dropped.insert(w)` (`events.rs:103`) scheitert
     `torn_tab_placement_does_not_depend_on_when_the_move_end_comes`. Gut.
   - M2: ohne `self.dropped.remove(&w)` in `MoveResizeStarted` (`events.rs:54`) bleiben alle
     regulären Tests grün. Nur `p3v16_ok_stale_dropped_entry_does_not_swallow_a_later_drag`
     scheitert.
   - M3: ohne den sofortigen Recheck bei `MoveSizeEnd` (`manager.rs:1136`) bleiben alle
     regulären Tests grün. Die Tests rücken nach `MoveSizeEnd` immer um `HELD_RECHECK_MS` vor.
     Nur meine Tests scheitern.
   - M4: `HeldReleased` nie geschickt (`manager.rs:1355`): zwei reguläre Tests und sieben meiner
     Tests scheitern. Gut.
8. **Eigene Tests** (`review-tests/phase-3-attempt-16.rs`), alle 12 grün. Sie halten das heutige
   Verhalten fest; die `bug`-Tests sind zum Umdrehen nach der Behebung gedacht:
   `p3v16_bug_window_opened_under_a_click_swaps_with_the_tile_under_the_cursor`,
   `p3v16_info_window_opened_without_a_click_goes_to_the_end`,
   `p3v16_bug_append_drop_takes_the_source_window_along`,
   `p3v16_bug_monocle_drop_on_the_second_monitor_is_ignored`,
   `p3v16_bug_slow_start_window_loses_the_drop_position`,
   `p3v16_bug_drag_longer_than_the_limit_swallows_the_real_drop`,
   `p3v16_ok_stale_dropped_entry_does_not_swallow_a_later_drag`,
   `p3v16_ok_move_end_places_without_waiting_for_the_poll`,
   `p3v16_ok_floating_rule_follows_the_drop`, `p3v16_ok_maximized_torn_window_tiled_where_dropped`,
   `p3v16_info_workspace_rule_is_overridden_by_a_drop_on_another_monitor`,
   `p3v16_ok_paused_release_does_not_move_anything`.

## Befunde
### Kritisch / Hoch
Keine.

### Mittel
- **P3v16-N1 – Auch ein Fenster, das nie gezogen wurde, wird am Mauszeiger „abgelegt“**
  (`crates/core/src/wm/events.rs:98-104`; `crates/daemon/src/manager.rs:1355`, `:1118-1125`).
  „Gehalten“ ist jedes Fenster, das bei gedrückter Taste erscheint, aktiviert oder umbenannt wird.
  Ob es mitgezogen wurde, prüft niemand. Nach dem Loslassen schickt der Daemon für jedes solche
  Fenster `HeldReleased`, und `on_recheck` platziert es über `on_move_resize_end` am Cursor. Ein
  Beispiel: Ein Doppelklick öffnet ein Fenster. Windows meldet den Doppelklick nach meinem
  Kenntnisstand beim zweiten Drücken, nicht beim Loslassen, und das Fenster erscheint, bevor die
  Taste oben ist. Dann tauscht das neue Fenster den Platz mit der Kachel unter dem Mauszeiger,
  und das angeklickte Fenster wandert ans Ende. Liegt der Cursor auf einem anderen Monitor, kommt
  das Fenster dorthin, entgegen `new_window_monitor = "focused"`. Bis Versuch 15 kam es an die
  Standardstelle (Tests `p3v16_bug_window_opened_under_a_click_swaps_with_the_tile_under_the_cursor`
  und `p3v16_info_window_opened_without_a_click_goes_to_the_end`). Das ist seltener als der
  Tab-Fall, bringt aber das Springen des Layouts zurück. Zudem bleibt in diesem Fall ein
  veralteter `dropped`-Eintrag stehen. Vorschlag (wie schon in Versuch 15): Der Daemon merkt sich
  ein `MoveSizeStart` des gehaltenen, nicht verwalteten Fensters, etwa in einer Menge `held_moved`
  oder als Flag im Core über ein Ereignis. `HeldReleased` mit Cursor gibt es nur dann; sonst
  bleibt es bei `Recheck`.

### Niedrig
- **P3v16-N2 – Mit `new_window = "append"` oder einer Stapel-Gruppe nimmt der Drop den ganzen
  Stapel mit** (`crates/core/src/wm/mod.rs:1522-1536`, `crates/core/src/wm/events.rs:1050-1072`).
  `place_new` legt das neue Fenster auf den Stapel des fokussierten Fensters (bei `append` ist das
  meist das Quellfenster des Tabs) oder auf den Stapel seiner Gruppe. `tiled_drag_end` bewegt dann
  den ganzen Container: auf den anderen Monitor (`take_container`) oder an die Stelle unter dem
  Cursor (`swap_containers`). Das Quellfenster wandert mit
  (`p3v16_bug_append_drop_takes_the_source_window_along`). Bei echten Drags ist das bestehendes
  Verhalten, und `append` ist nicht der Standard. Für ein frisch abgelegtes Fenster passt es
  trotzdem nicht. Vorschlag: Ein mit Cursor freigegebenes Fenster bekommt in `place_new` immer
  einen eigenen Container, oder es wird vor dem Verschieben aus dem Stapel gelöst.
- **P3v16-N3 – Bei Monocle zählt der Ablageort nicht** (`crates/core/src/wm/events.rs:987`,
  `:1011-1013`). `tiled_drag_end` kehrt bei `!tiling` (Monocle) zurück, bevor es den Monitor
  unter dem Cursor prüft. Ist der fokussierte Monitor im Monocle-Modus, landet ein auf dem zweiten
  Monitor abgelegter Tab trotzdem auf dem ersten, wie in P3v15-N1
  (`p3v16_bug_monocle_drop_on_the_second_monitor_is_ignored`). Für echte Drags ist das
  bestehendes Verhalten.
- **P3v16-N4 – Ein slow-start-Fenster verliert den Ablageort** (`crates/core/src/wm/events.rs:85-91`).
  `on_recheck` entfernt `held` und startet die Verzögerung neu, ohne sich den Cursor zu merken.
  Der spätere `Recheck` platziert das Fenster wie ein neues
  (`p3v16_bug_slow_start_window_loses_the_drop_position`). Selten, weil Browser kein
  `slow-start` brauchen.
- **P3v16-N5 – Ein Drag über 30 s: Der echte Drop wird verschluckt**
  (`crates/daemon/src/manager.rs:1348-1356`, `crates/core/src/wm/events.rs:61-67`). Nach Ablauf
  der Grenze schickt der Timer `HeldReleased`, obwohl die Taste noch gedrückt ist. Das Fenster
  wird an der Cursorposition dieses Moments platziert und in `dropped` gemerkt. Das echte
  `MoveSizeEnd` beim späteren Loslassen gilt dann als „spätes Ende“ und wird ignoriert
  (`p3v16_bug_drag_longer_than_the_limit_swallows_the_real_drop`). In Versuch 15 korrigierte
  dieses `MoveSizeEnd` die Platzierung noch. Vorschlag: Nach Ablauf der Grenze bei gedrückter
  Taste `Recheck` statt `HeldReleased` schicken.
- **P3v16-N6 – Zwei neue Mechanismen sind nicht getestet**
  (`crates/daemon/src/manager/tests.rs:805-1015`). Ohne `dropped.remove` in `MoveResizeStarted`
  (`events.rs:54`) und ohne den sofortigen Recheck bei `MoveSizeEnd` (`manager.rs:1136`) bleiben
  alle regulären Tests grün (Mutationen M2, M3). Im Core fehlen Tests für `HeldReleased` und
  `dropped`. Meine Tests `p3v16_ok_stale_dropped_entry_does_not_swallow_a_later_drag` und
  `p3v16_ok_move_end_places_without_waiting_for_the_poll` decken beides ab und sind zur Übernahme
  gedacht.
- **P3v16-N7 – Die Doku verschweigt Regeln, Monocle und nicht gezogene Fenster**
  (`docs/configuration.md:888-894`). Der Hinweis „following the rules above“ ist entfallen. Dass
  ein Ablageort auf einem anderen Monitor ein `workspace`/`monitor`-Ziel der Regel überstimmt,
  dass der Ablageort bei Monocle nicht zählt (N3) und dass auch ein nur unter gedrückter Taste
  erschienenes Fenster am Cursor platziert wird (N1), steht nirgends. Vorschlag: einen Satz zu den
  Regeln ergänzen und die Doku nach N1 und N3 anpassen.

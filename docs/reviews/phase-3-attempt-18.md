# Review Phase 3 – Windows-Daemon (Versuch 18, Nachtrag, kurz: Befunde des Code-Reviews zu PR #14)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

Nachtrags-Review der Commits nach dem bestandenen Versuch 17 (`git diff 5578043..5554498`):

- `178ae5e` behebt P3v17-N1 bis N3. Der Eintrag in `held_drags` endet jetzt bei jedem Recheck
  (`manager.rs:1377`) und wird in `recover_from_panic` geleert (`:2320`). Die Review-Tests sind
  übernommen, Doku, CHANGELOG und Checkliste nachgezogen.
- `5554498` behebt die Befunde eines Code-Reviews:
  - Ein spätes `MoveSizeEnd` eines schon abgelegten Fensters ruft `moved_by_user` nicht mehr
    auf (`manager.rs:1145`, `WindowManager::just_dropped`, `wm/mod.rs:504`).
  - Ein abgelegtes Fenster kommt über `drop_at` (`wm/mod.rs:312`, `events.rs:103-105`) in
    `place_new` auf den sichtbaren Workspace des Monitors unter dem Mauszeiger, in eine eigene
    Kachel (`wm/mod.rs:1502-1543`).
  - Ein slow-start-Fenster behält den Ablageort über `pending_drop` (`events.rs:86-115`).
  - Ein gehaltenes Fenster wird im Move-Loop auch nach der 30-s-Grenze nicht vom Timer
    gekachelt (`in_move_loop`, `manager.rs:1369-1370`).
  - Der Mauszeiger für den Drop wird beim `MoveSizeEnd` gelesen (`drop_cursor`, `:1154`,
    `:1378-1385`).

Kriterien und Gewichte sind dieselben wie in Versuch 17.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-18.rs` (eine Makro-Gruppe, 11 Tests). Zum Ausführen habe ich sie
temporär per `include!` an `crates/daemon/src/manager/tests.rs` angehängt. Die Mutationen (siehe
unten) habe ich in `manager.rs`, `wm/events.rs` und `wm/mod.rs` vorgenommen. Alle Dateien habe ich
danach aus Sicherungskopien zurückgesetzt. `git status` zeigt nur die neue Testdatei und diesen
Bericht.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | Alle fünf Punkte des Code-Reviews sind in der Sache behoben. P3v17-N1 ist behoben. Als Nebeneffekt von `drop_at` ist auch P3v16-N3 behoben, und ein sticky-Fenster wird beim Ablegen nicht mehr auf den fokussierten Monitor zurückgeholt (eigene Tests). Abzüge für drei neue Randfälle, alle niedrig: Nach der 30-s-Grenze kachelt jeder andere Weg in `try_manage`, etwa ein Titelwechsel, das Fenster doch mitten im Ziehen (P3v18-N1). Ein `drop_cursor` aus einem früheren Move-Loop bleibt bei einem zweiten Move-Loop stehen (P3v18-N2). Ein `pending_drop` bleibt stehen, wenn der verzögerte Recheck das Fenster nicht verwaltet (P3v18-N3). |
| Feature-Vollständigkeit | 20 % | 9.0 | Die offenen Randfälle P3v16-N2, N3 und N4 sind jetzt alle erledigt, N3 ohne eigenen Eingriff. Regeln mit `workspace`, `monitor`, `append` und `stack` weichen dem Ablageort. `sticky` und `float` bleiben am Ablageort. Eine `scratchpad`-Regel gewinnt gegen den Drop (eigener `info`-Test). Das ist vertretbar, aber nicht dokumentiert. |
| Testqualität & Abdeckung | 15 % | 8.2 | Vier neue reguläre Tests. Sie fangen die Mutationen M1 (`just_dropped`), M3 (`in_move_loop`), M5 (`drop_at`) und M7 (`pending_drop` nach dem Recheck). P3v17-N2 ist behoben: `contains` statt `remove` beim Recheck fällt auf. Lücken: Kein regulärer Test prüft `drop_cursor` (M2), das Leeren in `recover_from_panic` (M4), die Stapel-Gruppe (M8), den `append`-Schutz auf einem belegten Zielmonitor (M9) und den `pending_drop`-Zweig „slow-start lief schon vor dem Halten“ (M6). Für `drop_at` und `pending_drop` gibt es keinen Core-Test (P3v18-N4). |
| Performance / geringe Last | 10 % | 9.3 | Unverändert sparsam: eine zusätzliche `BTreeMap`, je Ereignis höchstens ein Zugriff. Gepollt wird nur bei gedrückter Taste. Im Move-Loop gilt dabei keine Zeitgrenze mehr (siehe „Geprüft“, Punkt 4). |
| Codequalität | 10 % | 8.7 | Der Abzug aus Versuch 17 ist behoben: Das Aufräumen ist kein Seiteneffekt im Match-Guard mehr (`let dragged = self.held_drags.remove(&w)`). Die Kommentare sind gut. Abzug: `drop_at` ist ein vorübergehendes Feld, das als versteckter Parameter um `try_manage` gesetzt und zurückgesetzt wird. Ein Parameter wäre klarer. `pending_drop` wird mit `get` gelesen statt mit `remove` entnommen. Daraus folgt P3v18-N3. |
| Dokumentation | 10 % | 8.2 | P3v17-N3 ist behoben. Abzüge: Laut dem Monocle-Halbsatz bleibt das Fenster dort, das stimmt seit diesem Commit nicht mehr (P3v16-N3 ist behoben). Die Klammer „(while you still drag it, not before you drop it)“ ist schwer verständlich. Die `scratchpad`-Regel ist nicht erwähnt. Eine Zeile ist überlang (P3v18-N5). |

Rechnung: 0.35·8.7 + 0.20·9.0 + 0.15·8.2 + 0.10·9.3 + 0.10·8.7 + 0.10·8.2
= 3.045 + 1.800 + 1.230 + 0.930 + 0.870 + 0.820 = **8.695 ≈ 8.7**

Bestanden. Der Hauptablauf ist jetzt geschlossen: Ein abgelegtes Fenster landet sichtbar und in
einer eigenen Kachel unter dem Mauszeiger, auch gegen Regeln, bei `append`, mit Stapel-Gruppen,
mit `slow-start` und mit Monocle auf dem anderen Monitor. Ein spätes `MoveSizeEnd` hebt die
Platzierung nicht mehr auf. Die neuen Befunde sind niedrig und nur über lange Ketten erreichbar.

## Status früherer Befunde
| Befund | Schweregrad | Status | Nachweis |
|---|---|---|---|
| P3v17-N1 – veraltete Einträge in `held_drags` | Niedrig | **behoben** | `let dragged = self.held_drags.remove(&w)` bei jedem Recheck, der nicht weiterpollt (`manager.rs:1377`). `held_drags.clear()` in `recover_from_panic` (`:2320`). Regulärer Test `held_drag_mark_ends_with_the_recheck` (`manager/tests.rs:1339`), eigener `p3v18_ok_restart_after_an_internal_error_forgets_the_drag`. Die Entfernung bei `Destroyed` (`:1101`) und beim verwalteten `MoveSizeEnd` (`:1149`) ist jetzt doppelte Absicherung: Ohne sie bleibt alles grün, weil der ausstehende Recheck aufräumt. |
| P3v17-N2 – Aufräumen von `held_drags` ungetestet | Niedrig | **behoben** | Mutation `contains` statt `remove` (`:1377`) lässt `held_drag_mark_ends_with_the_recheck` scheitern. Die Tests aus Versuch 17 sind übernommen (`manager/tests.rs:1240-1424`), der `bug`-Test ist umgedreht. |
| P3v17-N3 – Doku-Reste | Niedrig | **behoben** | „the drop then decides“ ist ersetzt (`configuration.md:892`). Monocle war dokumentiert (inzwischen überholt, siehe P3v18-N5). CHANGELOG „(a dragged one where it was dropped)“ (`CHANGELOG.md:34`), Doppelklick in der Checkliste (`HANDOFF.md:186`). |
| P3v16-N2 – `append`/Stapel-Gruppe: Drop nimmt den Stapel mit | Niedrig | **behoben** | `group` und `append` gelten nicht bei `drop_at` (`wm/mod.rs:1538`, `:1543`). Test `append_drop_leaves_the_source_window_in_place` (`manager/tests.rs:1454`), eigener `p3v18_ok_stack_group_drop_gets_a_tile_of_its_own`. Testlücke M8/M9 siehe P3v18-N4. |
| P3v16-N3 – Monocle ignoriert den Ablageort | Niedrig | **behoben (Nebeneffekt)** | `place_new` setzt das Fenster direkt auf den Monitor unter dem Mauszeiger (`wm/mod.rs:1502-1510`). `tiled_drag_end` muss den Monitor nicht mehr wechseln. Eigener `p3v18_ok_monocle_on_the_focused_monitor_keeps_the_drop_on_the_other`, das Gegenstück zu `p3v16_bug_monocle_drop_on_the_second_monitor_is_ignored`. `docs/reviews/README.md` führt N3 noch als offen, und die Doku beschreibt noch das alte Verhalten (P3v18-N5). |
| P3v16-N4 – slow-start verliert den Ablageort | Niedrig | **behoben** | `pending_drop` (`events.rs:86-115`). Test `slow_start_window_keeps_the_drop_position` (`manager/tests.rs:1500`). Rest: P3v18-N3. |

P3v12-N1 (Niedrig) und R3-7 bleiben offen. Dieser Nachtrag berührt sie nicht.

## Geprüft
1. **`drop_at`.** Das Feld wird nur in `on_recheck` um `try_manage` gesetzt und direkt danach
   zurückgesetzt (`events.rs:103-105`). `place_new` ist der einzige Leser. Ein Panic dazwischen
   ist unschädlich, weil `recover_from_panic` den Core neu erzeugt. Liegt der Mauszeiger außerhalb
   aller Monitore (praktisch nicht möglich, `monitor_at` nutzt das volle Monitor-Rechteck), gilt
   wie bisher das Regelziel.
   - *Scratchpad:* Die Regel gewinnt, das Fenster verschwindet beim Loslassen (`info`-Test).
   - *Sticky:* `floating_target_rect` rechnet jetzt mit dem Monitor unter dem Mauszeiger. Das
     Fenster bleibt also am Ablageort und wird nicht mehr in die Mitte des fokussierten Monitors
     gesetzt (`ok`-Test).
   - *Float:* Das Fenster schwebt auf dem Ablagemonitor und wird nicht bewegt (`ok`-Test).
   - *`follow`:* Weil das Ziel immer sichtbar ist, greift der Zweig für verborgene Workspaces
     nicht.
2. **`pending_drop`.** Es gibt zwei Einfügestellen: Die slow-start-Verzögerung lief schon vor dem
   Halten (`:92`), oder sie beginnt erst mit `try_manage` (`:111`). Entfernt wird der Eintrag nach
   erfolgreicher Verwaltung (`:115`), in `on_destroyed` (`:418`) und in `forget` (`wm/mod.rs:1217`).
   Er bleibt stehen, wenn der verzögerte Recheck das Fenster nicht verwaltet, etwa weil es
   inzwischen verborgen ist. Der Eintrag wirkt dann beim nächsten `on_recheck` desselben Fensters
   (P3v18-N3).
3. **`drop_cursor`.**
   - *Eintragen:* nur beim `MoveSizeEnd` eines nicht verwalteten, gehaltenen Fensters, zusammen
     mit einem sofortigen Recheck (`manager.rs:1154-1156`).
   - *Austragen:* bei jedem Recheck, der nicht weiterpollt (`:1378`), und in
     `recover_from_panic` (`:2321`). `Destroyed` trägt nicht aus. Der ausstehende Recheck räumt
     aber auf, weil Recheck-Timer nicht abgebrochen werden.
   - *Lücke:* Endete der Move-Loop bei gedrückter Taste (Andocken) und pollt der Timer weiter,
     bleibt der Eintrag stehen. Ein zweites `MoveSizeStart` desselben Fensters löscht ihn nicht
     (P3v18-N2).
4. **`in_move_loop` und Polling.**
   - Weitergepollt wird nur bei `pressed`. Das verlangt `was_held`, `is_window` und
     `primary_button_down`. Ohne gedrückte Taste wird also nichts endlos gepollt.
   - Bei gedrückter Taste pollt der Timer im Move-Loop (`MoveSizeStart` gesehen, noch kein
     `MoveSizeEnd`) jetzt ohne Zeitgrenze, alle 100 ms.
   - Die 30-s-Sicherung gegen eine scheinbar hängende Taste greift damit nur noch außerhalb eines
     Move-Loops. Bliebe ein `MoveSizeEnd` aus und meldete `GetAsyncKeyState` die Taste dauerhaft
     gedrückt, bliebe das Fenster unverwaltet. Das System-Move-Loop meldet sein Ende aber
     zuverlässig, deshalb ist das nur ein Hinweis ohne Befund.
   - Endete der Move-Loop vor der Grenze bei gedrückter Taste, gilt wie in Versuch 17 die Grenze
     (`held_limit_after_the_move_end_manages_like_a_new_window`).
5. **`just_dropped`.**
   - `moved_by_user` wird nur übersprungen, wenn das Fenster verwaltet ist und in `dropped`
     steht.
   - Der nächste echte Drag beginnt mit `MoveSizeStart`. `MoveResizeStarted` leert `dropped`,
     also zählt dieser Drag wieder (Test `late_move_end_does_not_cancel_the_drop_placement`).
   - Ein veralteter `dropped`-Eintrag, wenn das späte `MoveSizeEnd` nie kommt, wirkt nur bis zum
     nächsten `MoveSizeStart`.
6. **Prüfungen.**
   - `cargo fmt --all -- --check` ist sauber.
   - `cargo clippy -p tessera-core -p tessera-daemon --all-targets --no-deps -- -D warnings` ist
     sauber, ebenso mit `--target x86_64-pc-windows-gnu` (nur die bekannte `windres`-Warnung des
     Build-Skripts).
   - `cargo test -p tessera-core -p tessera-daemon`: Core-Lib 453 (1 ignoriert), Daemon-Lib 301
     (2 ignoriert), alle Integrationstests grün. Mit meinen Tests sind es 312.
7. **`community_rules_apply_below_the_configured_rules`.**
   - Einzeln lief der Test 25-mal grün. In zehn vollen Läufen der Daemon-Lib ohne Änderung schlug
     er einmal fehl, in den Mutationsläufen noch einmal (M11, `pending_drop` in `forget`, hat mit
     diesem Test nichts zu tun).
   - Er scheitert an `manager/tests.rs:2696` (`status.last_check`), also am Status des
     Updater-Threads. Der Test liest ihn, während der Thread wegen des alten `checked_at` des
     Caches sofort eine Prüfung beginnt.
   - Die Commits berühren weder `community.rs` noch den Updater. Der Fehler ist ein
     Zeitabhängigkeitsproblem des Tests und hängt nicht mit dieser Änderung zusammen.
8. **Mutationen** (zurückgesetzt; „gefangen“ heißt: ein regulärer Test scheitert):
   - M1: `moved_by_user` immer aufrufen (`manager.rs:1145`). Gefangen von
     `late_move_end_does_not_cancel_the_drop_placement`.
   - M2: `drop_cursor` nicht verwenden, Mauszeiger beim Recheck lesen (`:1385`). Nur mein Test
     scheitert.
   - M3: `in_move_loop = false` (`:1369`). Gefangen von
     `drag_longer_than_the_limit_ends_where_it_is_dropped`.
   - M4: ohne `held_drags.clear()` und `drop_cursor.clear()` (`:2320-2321`). Nur mein Test
     scheitert.
   - M5: `drop_at` nie setzen (`events.rs:103`). Gefangen von zwei regulären Tests (Regel,
     `append`) und drei eigenen.
   - M6: kein `pending_drop` im Zweig „slow-start lief schon“ (`events.rs:92`). Alles grün.
   - M7: kein `pending_drop` nach dem Recheck (`:111`). Gefangen von
     `slow_start_window_keeps_the_drop_position`.
   - M8: Stapel-Gruppe auch beim Drop (`wm/mod.rs:1538`). Nur mein Test scheitert.
   - M9: `append` auch beim Drop (`:1543`). Alles grün, weil der reguläre Test auf einen leeren
     Monitor ablegt, auf dem `append` nichts zum Anhängen findet.
   - M10/M11: ohne `pending_drop.remove` in `on_destroyed` bzw. `forget`. Alles grün (M11: nur der
     zeitabhängige Community-Test).
   - Versuch-17-Mutationen: `contains` statt `remove` beim Recheck wird gefangen. Ohne die
     Entfernung bei `Destroyed` oder beim verwalteten `MoveSizeEnd` bleibt alles grün, weil der
     Recheck aufräumt.
9. **Eigene Tests** (`review-tests/phase-3-attempt-18.rs`), alle 11 grün:
   `p3v18_ok_drop_uses_the_cursor_of_the_move_end`,
   `p3v18_ok_monocle_on_the_focused_monitor_keeps_the_drop_on_the_other`,
   `p3v18_info_monocle_on_the_drop_monitor_takes_the_window`,
   `p3v18_ok_stack_group_drop_gets_a_tile_of_its_own`,
   `p3v18_ok_sticky_drop_stays_on_the_drop_monitor`,
   `p3v18_ok_float_drop_floats_on_the_drop_monitor`,
   `p3v18_info_scratchpad_rule_wins_over_the_drop`,
   `p3v18_bug_title_change_after_the_limit_tiles_during_the_drag`,
   `p3v18_bug_stale_drop_cursor_tiles_a_second_move_loop_after_the_limit`,
   `p3v18_bug_stale_pending_drop_places_a_later_click_window_at_the_old_drop`,
   `p3v18_ok_restart_after_an_internal_error_forgets_the_drag`.

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P3v18-N1 – Nach der 30-s-Grenze kachelt ein Titelwechsel das Fenster mitten im Ziehen**
  (`crates/core/src/wm/mod.rs:1371-1380`, `crates/core/src/wm/events.rs:879`, `:835`,
  `crates/daemon/src/manager.rs:1369-1370`). `in_move_loop` hält nur den Timer zurück. Der Core
  verwaltet ein gehaltenes Fenster nach Ablauf von `held` bei jedem anderen Weg in `try_manage`.
  Das sind ein Titelwechsel (`NameChanged` wird auch für nicht verwaltete Fenster weitergegeben),
  eine Aktivierung oder ein `Shown`. Ändert die Seite im gezogenen Tab ihren Titel, etwa ein
  Zähler für ungelesene Nachrichten, wird das Fenster nach 30 s doch unter dem Mauszeiger
  gekachelt (`p3v18_bug_title_change_after_the_limit_tiles_during_the_drag`). Das echte
  `MoveSizeEnd` legt es danach richtig ab, nur das Layout springt. Die Zusage des Commits gilt
  also nur für den Timer. Der Fall verlangt einen Drag über 30 s und einen Titelwechsel, deshalb
  niedrig. Vorschlag: Der Core lässt die Grenze in `try_manage` außer Acht, solange der Daemon
  das Fenster als im Move-Loop gemeldet hat (z. B. ein Merker über `MoveResizeStarted` für
  gehaltene Fenster). Alternativ ruft der Daemon für Fenster mit `in_move_loop` keine
  verwaltenden Ereignisse auf.
- **P3v18-N2 – Ein veralteter `drop_cursor` hebt den Schutz eines zweiten Move-Loops auf**
  (`crates/daemon/src/manager.rs:1127-1133`, `:1154`, `:1369`). Endet der Move-Loop bei gedrückter
  Taste (angedockt), steht der Eintrag in `drop_cursor`, während der Timer weiterpollt. Startet
  die Anwendung für dasselbe Fenster einen neuen Move-Loop (wieder herausgezogen), löscht
  `MoveSizeStart` den Eintrag nicht. Dann ist `in_move_loop` falsch, und nach Ablauf der Grenze
  wird das Fenster mitten im zweiten Ziehen gekachelt
  (`p3v18_bug_stale_drop_cursor_tiles_a_second_move_loop_after_the_limit`). Den Ablageort
  verfälscht das nicht, weil das nächste `MoveSizeEnd` den Eintrag überschreibt. Der Fall setzt
  voraus, dass die Anwendung das Fenster wiederverwendet, deshalb niedrig. Vorschlag:
  `self.drop_cursor.remove(&w)` beim `MoveSizeStart`. Der Einheitlichkeit halber auch bei
  `Destroyed` entfernen (`:1101`).
- **P3v18-N3 – `pending_drop` bleibt stehen, wenn der verzögerte Recheck nicht verwaltet**
  (`crates/core/src/wm/events.rs:86`, `:106-113`). `on_recheck` liest den Eintrag mit `get` und
  entfernt ihn nur nach erfolgreicher Verwaltung. Ist das slow-start-Fenster beim verzögerten
  Recheck verborgen oder nicht verwaltbar, bleibt der Eintrag bis `forget` oder `Destroyed`. Ein
  Beispiel: Das Fenster wird später unter einem Klick wieder gezeigt, ohne Drag. Dann liefert der
  `Recheck` nach dem Loslassen den alten Ablageort. Das Fenster landet auf dem damaligen Monitor
  an der damaligen Kachel statt an der Stelle für neue Fenster, also das Symptom von P3v16-N1
  (`p3v18_bug_stale_pending_drop_places_a_later_click_window_at_the_old_drop`). Die Kette ist
  lang, deshalb niedrig. Vorschlag: `self.pending_drop.remove(&w)` statt `get` in `:86` und den
  Eintrag nur in den beiden Wartefällen wieder einfügen (das tun `:92` und `:111` schon).
- **P3v18-N4 – Testlücken bei den neuen Mechanismen** (`crates/daemon/src/manager/tests.rs:1426-1520`,
  `crates/core/src/wm/tests.rs`). Ohne `drop_cursor` (M2), ohne das Leeren in
  `recover_from_panic` (M4), mit Stapel-Gruppe beim Drop (M8), mit `append` beim Drop (M9) und
  ohne `pending_drop` im Zweig „slow-start lief schon“ (M6) bleiben alle regulären Tests grün.
  `append_drop_leaves_the_source_window_in_place` legt auf einen leeren Monitor ab und prüft den
  `append`-Schutz deshalb nicht. Für `drop_at`, `pending_drop` und `just_dropped` gibt es keinen
  Core-Test. Vorschlag: Meine Tests übernehmen (die drei `bug`-Tests nach der Behebung umdrehen)
  und den `append`-Test auf einen Monitor mit einem fokussierten Fenster ablegen lassen.
- **P3v18-N5 – Doku nach dem Nebeneffekt veraltet** (`docs/configuration.md:892`, `:895-896`).
  - Der Halbsatz „(with `monocle` on the focused monitor it stays there)“ beschreibt P3v16-N3.
    Das ist seit `drop_at` behoben: Der Tab kommt auf den Monitor unter dem Mauszeiger, auch wenn
    der fokussierte Monitor im Monocle-Modus ist. Ist der Ablagemonitor selbst im Monocle-Modus,
    kommt das Fenster dort in die Monocle-Ansicht.
  - „after 30 seconds if the button seems to stay pressed (while you still drag it, not before you
    drop it)“ ist schwer verständlich. Gemeint ist: Solange das Fenster gezogen wird, gilt die
    Grenze nicht.
  - Dass eine `scratchpad`-Regel gegen den Drop gewinnt, steht nirgends.
  - Zeile 896 ist mit rund 120 Zeichen überlang.
  - `docs/reviews/README.md` führt P3v16-N3 noch als offen.

  Vorschlag: Doku in je einem Halbsatz anpassen und den README-Eintrag beim nächsten Nachtrag
  korrigieren.

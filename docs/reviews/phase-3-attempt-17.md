# Review Phase 3 – Windows-Daemon (Versuch 17, Nachprüfung, kurz: P3v16-N1, N5 bis N7)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

Nachprüfung des Commits `5578043` auf `dev`. Er behebt die Befunde P3v16-N1, N5, N6 und N7 aus
Versuch 16. Der Daemon führt dafür eine neue Menge `held_drags` (`manager.rs:205-208`). Darin steht
ein gehaltenes, nicht verwaltetes Fenster, sobald für es ein `MoveSizeStart` kommt
(`:1128-1130`). Nach dem Loslassen bekommt nur ein solches Fenster `Event::HeldReleased` mit
Mauszeiger, also die Platzierung am Ablageort. Alle anderen bekommen ein normales `Event::Recheck`
(`:1359-1373`). Läuft die 30-s-Grenze bei noch gedrückter Taste ab, schickt der Timer `Recheck`.
Das Fenster wird dann normal verwaltet, und das spätere `MoveSizeEnd` entscheidet als echter
Drop. Aufgeräumt wird bei `Destroyed` (`:1098`), beim `MoveSizeEnd` eines verwalteten Fensters
(`:1141-1143`) und bei der Freigabe mit Mauszeiger (`:1371`). Dazu kommen neun übernommene
Review-Tests in `crates/daemon/src/manager/tests.rs:1017-1232`, ein Core-Test
(`crates/core/src/wm/tests.rs:4743`) und der neue Absatz in `docs/configuration.md:888-899`.
Kriterien und Gewichte sind dieselben wie in Versuch 16.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-17.rs` (eine Makro-Gruppe). Zum Ausführen habe ich sie temporär per
`include!` an `crates/daemon/src/manager/tests.rs` angehängt. Diese Datei und die Mutationen in
`manager.rs` und `wm/events.rs` (siehe unten) habe ich danach aus Sicherungskopien zurückgesetzt.
`git status` zeigt nur die neue Testdatei und diesen Bericht.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | N1 ist behoben. Ein Fenster, das per Doppelklick erscheint, kommt an die Stelle für neue Fenster, auch wenn der Mauszeiger auf dem anderen Monitor liegt (eigener Test). Ein Fenster, das während des Ziehens eines *anderen* Fensters erscheint, gilt nicht als gezogen (eigener Test). N5 ist behoben: Nach Ablauf der Grenze verwaltet `Recheck` das Fenster, und das echte `MoveSizeEnd` legt es ab. Ein wiederverwendetes Handle erbt keinen Eintrag, weil `Destroyed` aufräumt (eigener Test). Abzug: Ein Eintrag kann veraltet stehen bleiben. Der Guard entfernt ihn nur, wenn `!pressed` gilt. Endet der Move-Loop vor Ablauf der Grenze (Andocken bei gedrückter Taste), räumt kein `MoveSizeEnd` mehr auf. Auch `recover_from_panic` leert die Menge nicht. Wird das Fenster später erneut gehalten, ohne gezogen zu werden, kehrt das Symptom von N1 zurück (P3v17-N1, Niedrig, nur über eine lange Kette erreichbar). |
| Feature-Vollständigkeit | 20 % | 8.7 | Der Hauptablauf (herausziehen, andocken, ablegen, zweiter Monitor) ist vollständig umgesetzt, und der Doppelklick-Fall verhält sich jetzt wie erwartet. Weiter offen sind die niedrigen Randfälle P3v16-N2 (`append`/Stapel), N3 (Monocle) und N4 (`slow-start`). |
| Testqualität & Abdeckung | 15 % | 8.6 | N6 ist behoben. Die beiden in Versuch 16 nicht abgedeckten Mechanismen fallen jetzt durch reguläre Tests auf: ohne `dropped.remove` in `MoveResizeStarted` scheitert `held_stale_dropped_entry_does_not_swallow_a_later_drag`, ohne den sofortigen Recheck scheitern zwei Tests. Der neue Core-Test deckt `HeldReleased` und das späte `MoveResizeEnded` ab. Auch ohne `held_drags.insert` scheitern sieben Tests und ohne `!pressed` einer. Lücke: Wie `held_drags` aufgeräumt wird, prüft kein regulärer Test. Ohne das Entfernen bei der Freigabe und ohne das Entfernen beim verwalteten `MoveSizeEnd` bleibt alles grün (P3v17-N2). |
| Performance / geringe Last | 10 % | 9.3 | Unverändert sparsam: eine `BTreeSet` und je Ereignis höchstens ein Zugriff darauf. |
| Codequalität | 10 % | 8.6 | Die Änderung ist klein und gut kommentiert, und der Feld-Kommentar erklärt den Unterschied zwischen gezogen und nur erschienen. Abzug: Das Aufräumen steckt als Seiteneffekt in einem Match-Guard (`… && !pressed && self.held_drags.remove(&w)`). Durch den Kurzschluss läuft es nur unter Bedingungen, die man beim Lesen leicht übersieht. Das ist die Ursache von P3v17-N1. Außerdem gibt es drei verstreute Aufräumstellen statt einer am Ende der Haltezeit. |
| Dokumentation | 10 % | 8.6 | N7 ist weitgehend behoben. Das Verhältnis zu `monitor`-/`workspace`-Regeln und der Doppelklick-Fall sind beschrieben (`configuration.md:891-896`). Abzug: Monocle (N3) fehlt. „the drop then decides“ stimmt nicht, wenn der Move-Loop vor Ablauf der Grenze endete. Der CHANGELOG verspricht den Ablageort weiterhin für jedes gehaltene Fenster, und in der Checkliste von `HANDOFF.md` fehlt der Doppelklick-Fall (P3v17-N3). |

Rechnung: 0.35·8.7 + 0.20·8.7 + 0.15·8.6 + 0.10·9.3 + 0.10·8.6 + 0.10·8.6
= 3.045 + 1.740 + 1.290 + 0.930 + 0.860 + 0.860 = **8.725 ≈ 8.7**

Bestanden. Das Springen des Layouts nach einem Doppelklick ist weg. Platziert wird am Ablageort
jetzt nur ein Fenster, das wirklich gezogen wurde. Ein Drag über die Grenze hinaus verliert den
Drop nicht mehr. Die neuen Befunde sind niedrig. P3v17-N1 ist mit einer Zeile behoben (den
Eintrag am Ende der Haltezeit immer entfernen und in `recover_from_panic` leeren).

## Status früherer Befunde
| Befund | Schweregrad | Status | Nachweis |
|---|---|---|---|
| P3v16-N1 – auch ein nie gezogenes Fenster wird am Mauszeiger „abgelegt“ | Mittel | **behoben** | `held_drags` wird nur bei `MoveSizeStart` eines gehaltenen, nicht verwalteten Fensters gefüllt (`manager.rs:1128-1130`); `HeldReleased` gibt es nur mit Eintrag (`:1371`). Tests `window_opened_under_a_click_goes_where_new_windows_go` (`manager/tests.rs:1045`), eigene `p3v17_ok_double_click_window_ignores_the_cursor_monitor`, `p3v17_ok_window_shown_during_another_drag_goes_where_new_windows_go`. Rest siehe P3v17-N1. |
| P3v16-N2 – `append`/Stapel-Gruppe: Drop nimmt den Stapel mit | Niedrig | offen | nicht Gegenstand des Commits |
| P3v16-N3 – Monocle ignoriert den Ablageort | Niedrig | offen | nicht Gegenstand des Commits; auch nicht dokumentiert (P3v17-N3) |
| P3v16-N4 – slow-start verliert den Ablageort | Niedrig | offen | nicht Gegenstand des Commits |
| P3v16-N5 – Drag über 30 s verschluckt den echten Drop | Niedrig | **behoben** | `pressed` mit abgelaufener Grenze führt zu `Recheck` statt `HeldReleased` (`manager.rs:1360-1373`); Test `drag_longer_than_the_limit_ends_where_it_is_dropped` (`manager/tests.rs:1086`). Mutation ohne `!pressed` macht ihn rot. |
| P3v16-N6 – zwei Mechanismen ungetestet | Niedrig | **behoben** | `held_stale_dropped_entry_does_not_swallow_a_later_drag` (`:1113`) und `held_move_end_places_without_waiting_for_the_poll` (`:1139`) übernommen, Core-Test `held_release_places_the_window_where_it_was_dropped_once` (`wm/tests.rs:4743`). Beide Mutationen aus Versuch 16 werden jetzt erkannt. Neue Lücke beim Aufräumen von `held_drags`: P3v17-N2. |
| P3v16-N7 – Doku verschweigt Regeln, Monocle, nicht gezogene Fenster | Niedrig | **weitgehend behoben** | `docs/configuration.md:891-896` (Regeln, Doppelklick). Monocle fehlt, CHANGELOG/HANDOFF nicht nachgezogen: P3v17-N3. |

P3v12-N1 (Niedrig) und R3-7 bleiben offen. Diese Nachprüfung berührt sie nicht.

## Geprüft
1. **Zustandsführung von `held_drags`.**
   - *Eintragen:* nur bei `MoveSizeStart`, wenn das Fenster nicht verwaltet ist und `was_held`
     gilt. Kommt das `MoveSizeStart` vor dem Halten (kein Show/Foreground unter gedrückter
     Taste vorher), gibt es keinen Eintrag. Das Fenster kommt dann an die Stelle für neue Fenster
     (eigener `info`-Test). Bei Chromium wird das Fenster gezeigt, bevor der Move-Loop beginnt.
     Das Fenster gilt also zuerst als gehalten.
   - *Austragen:* bei `Destroyed` (`:1098`), beim `MoveSizeEnd` eines verwalteten Fensters
     (`:1141-1143`, der Fall N5) und im Guard der Freigabe (`:1371`). Der Guard entfernt nur, wenn
     `was_held && !pressed` gilt. Nicht entfernt wird der Eintrag also, wenn (a) die Grenze bei
     gedrückter Taste abläuft (`Recheck`), (b) `window_info` `None` liefert (`WindowDestroyed`)
     oder (c) der Core das Fenster schon anders verwaltet hat (`!was_held`). Bei (b) folgt unter
     Windows das rohe `Destroyed`, unschädlich. Bei (a) räumt das folgende `MoveSizeEnd` des
     dann verwalteten Fensters auf, solange der Move-Loop noch läuft. Lief er schon vorher aus
     (Andocken bei gedrückter Taste, länger als 30 s), bleibt der Eintrag bis `Destroyed` stehen.
     Ebenso, wenn das Fenster bei (a) nicht verwaltbar ist. `recover_from_panic`
     (`:2282-2306`) setzt Core, `moving` und Timer zurück, `held_drags` aber nicht. Siehe
     P3v17-N1.
   - *Wiederverwendete Handles:* `Destroyed` räumt auf
     (`p3v17_ok_destroyed_window_leaves_no_drag_mark_for_a_reused_handle`).
2. **N1.** Ein Fenster, das nur unter gedrückter Taste erscheint, bekommt `Recheck` und kommt an
   die Stelle für neue Fenster. Das gilt auch dann, wenn der Mauszeiger auf dem zweiten Monitor
   liegt, `new_window_monitor` gilt weiter. Ein Fenster, das während des Drags eines verwalteten
   Fensters erscheint, wird nicht markiert, weil `held_drags` nach Fenster geführt wird.
3. **N5.** `pressed && is_held` pollt weiter. Ist die Grenze abgelaufen, gibt es `Recheck`, der
   Core verwaltet das Fenster, und `MoveSizeEnd` liefert das echte `MoveResizeEnded`. `dropped`
   ist dabei leer, der Drop zählt also. Der Fall „Move-Loop endete schon vorher“ ist in
   `p3v17_info_limit_after_the_move_end_manages_like_a_new_window` festgehalten: Das Fenster
   bleibt an der Stelle für neue Fenster, das Loslassen ändert nichts mehr. In der Praxis ist
   das Fenster beim Andocken verborgen und wird dann gar nicht verwaltet.
4. **Doku** (`configuration.md:888-899`): richtig für den Hauptfall, siehe P3v17-N3.
5. **Prüfungen.** `cargo fmt --all -- --check` ist sauber.
   `cargo clippy -p tessera-core -p tessera-daemon --all-targets --no-deps -- -D warnings` ist
   sauber, ebenso mit `--target x86_64-pc-windows-gnu` (nur die bekannte `windres`-Warnung des
   Build-Skripts). `cargo test -p tessera-core -p tessera-daemon`: Core-Lib 453 (1 ignoriert),
   Daemon-Lib 291 (2 ignoriert), alle Integrationstests grün. In einem der Mutationsläufe schlug
   `community_rules_apply_below_the_configured_rules` einmal fehl. Einzeln dreimal wiederholt
   und im Lauf ohne Mutation war er grün. Er hat mit diesem Commit nichts zu tun.
6. **Mutationen** (zurückgesetzt):
   - M1: ohne `self.held_drags.insert(w)` (`manager.rs:1129`) scheitern sieben reguläre Tests. Gut.
   - M2: `held_drags.contains` statt `remove` im Guard (`:1371`, also nie Aufräumen bei der
     Freigabe): alle Tests grün, auch meine.
   - M3: ohne `!pressed` (`:1371`): `drag_longer_than_the_limit_ends_where_it_is_dropped` und zwei
     meiner Tests scheitern. Gut.
   - M4: ohne `held_drags.remove` bei `Destroyed` (`:1098`): nur mein Test zu wiederverwendeten
     Handles scheitert.
   - M5: ohne das Entfernen beim verwalteten `MoveSizeEnd` (`:1141-1143`): alle Tests grün.
   - Versuch-16-M2 (ohne `dropped.remove` in `MoveResizeStarted`, `events.rs:54`): scheitert
     jetzt in `held_stale_dropped_entry_does_not_swallow_a_later_drag`. Der neue Core-Test merkt
     es nicht, weil sein letzter Abschnitt `dropped` schon leer vorfindet.
   - Versuch-16-M3 (ohne den sofortigen Recheck bei `MoveSizeEnd`): zwei reguläre Tests scheitern.
   - Ohne `self.dropped.insert(w)` (`events.rs:103`) scheitert der neue Core-Test. Gut.
7. **Eigene Tests** (`review-tests/phase-3-attempt-17.rs`), alle 6 grün:
   `p3v17_ok_double_click_window_ignores_the_cursor_monitor`,
   `p3v17_ok_window_shown_during_another_drag_goes_where_new_windows_go`,
   `p3v17_ok_destroyed_window_leaves_no_drag_mark_for_a_reused_handle`,
   `p3v17_bug_stale_drag_entry_places_a_later_click_window_at_the_cursor`,
   `p3v17_info_limit_after_the_move_end_manages_like_a_new_window`,
   `p3v17_info_move_start_before_the_hold_is_not_a_drag`.

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P3v17-N1 – Veraltete Einträge in `held_drags` bringen das Symptom von N1 zurück**
  (`crates/daemon/src/manager.rs:1371`, `:2305-2306`). Der Eintrag wird nur im Guard entfernt, und
  der Guard kommt durch den Kurzschluss nur bei `was_held && !pressed` bis zu
  `held_drags.remove`. Ein Beispiel: Ein Tab wird herausgezogen und bei gedrückter Taste
  angedockt. Der Move-Loop endet, und nach 30 s verwaltet `Recheck` das Fenster. Weil kein
  `MoveSizeEnd` mehr kommt, bleibt der Eintrag stehen. Verbirgt die Anwendung das Fenster später
  und zeigt es unter einem Klick wieder, bekommt es `HeldReleased` und tauscht den Platz mit der
  Kachel unter dem Mauszeiger, obwohl es nicht gezogen wurde
  (`p3v17_bug_stale_drag_entry_places_a_later_click_window_at_the_cursor`). Dasselbe gilt für ein
  Fenster, das nach Ablauf der Grenze nicht verwaltbar war, und für alle Einträge nach
  `recover_from_panic`, das Core und Timer neu aufsetzt, `held_drags` aber nicht leert. Die Kette
  ist lang, deshalb niedrig. Vorschlag: Nach dem Poll-Zweig immer
  `let dragged = self.held_drags.remove(&w);` ausführen und im Guard `dragged && !pressed`
  verwenden. Das spätere `MoveSizeEnd` braucht den Eintrag im Fall N5 nicht. Zusätzlich
  `self.held_drags.clear()` in `recover_from_panic`.
- **P3v17-N2 – Das Aufräumen von `held_drags` ist nicht getestet**
  (`crates/daemon/src/manager/tests.rs:1017-1232`). Ohne das Entfernen bei der Freigabe (M2) und
  ohne das Entfernen beim verwalteten `MoveSizeEnd` (M5) bleiben alle regulären Tests grün. Das
  Entfernen bei `Destroyed` (M4) prüft nur mein Test. Vorschlag: einen Test „abgelegt, später
  verborgen und per Klick wieder gezeigt → an die Stelle für neue Fenster“ ergänzen (deckt M2 und
  nach der Behebung von P3v17-N1 auch den Fall N5 ab) und meine Tests übernommen (den `bug`-Test
  umgedreht).
- **P3v17-N3 – Doku-Reste** (`docs/configuration.md:891-892`, `CHANGELOG.md:32-35`,
  `HANDOFF.md:182-185`). Laut „after 30 seconds … (the drop then decides where it goes)“
  entscheidet nach Ablauf der Grenze der Drop. Das gilt nur, solange der Move-Loop noch läuft
  (siehe `p3v17_info_limit_after_the_move_end_manages_like_a_new_window`). Dass der Ablageort bei
  Monocle nicht zählt (P3v16-N3), steht nirgends. Der CHANGELOG verspricht „where it was dropped“
  weiterhin für jedes gehaltene Fenster. Der Checklistenpunkt in `HANDOFF.md` nennt den
  Doppelklick-Fall nicht, den nur der echte Rechner zeigen kann: Erscheint das Fenster wirklich
  vor dem Loslassen, und kommt es an die Stelle für neue Fenster? Vorschlag: je einen Halbsatz
  ergänzen.

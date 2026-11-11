# Review Phase 1 – tessera-core (Versuch 14, Nachtrag: Minimieren erhält Stacks)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

Kurzes Review der uncommitteten Änderungen auf `dev` (Stand 11.11.2026):
`MinimizedFrom::Workspace.stack` (`wm/mod.rs`), `minimized_from`, `place_back` und `join_stack`
(`wm/events.rs`), Sitzung (`snapshot.rs`, `wm/session.rs`), Monitor-Wiedereinstecken
(`wm/monitors.rs`), vier Tests in `wm/tests_stack.rs`, `docs/configuration.md` und CHANGELOG.
Kriterien und Gewichte wie in Versuch 13. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-1-attempt-14.rs`; zum Ausführen habe ich sie vorübergehend am Ende von
`wm/tests_stack.rs` eingehängt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Einfügeposition, Fokus und Sichtbarkeit stimmen, auch auf einem anderen Workspace oder Monitor, mit Monocle, gesperrtem Container und nativ maximiertem Partner. Dasselbe gilt, wenn ein Fenster minimiert wurde, während es geparkt war. Abzug für N1 und N2. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 9.0 | Geht über komorebi hinaus: Dort kommt ein wiederhergestelltes Fenster als eigene Kachel zurück. Der Stapel bleibt auch über einen Neustart erhalten. |
| Testqualität & Abdeckung | 15 % | 8.6 | Die vier Tests decken den Kernfall, einen verschobenen Stapel, die Rückfälle und den Neustart ab. Es fehlen: anderer Monitor, Monocle, Parken, nativ maximierter Partner, wiederverwendete Handles in der Sitzung und das Sitzungsformat. Meine Nachträge dazu sind grün. |
| Performance / geringe Last | 10 % | 9.0 | `join_stack` durchsucht kurze Listen; das Kopieren des Stapels beim Minimieren fällt nicht ins Gewicht. |
| Codequalität | 10 % | 9.0 | Klein und klar kommentiert. Die doppelte Snapshot-Prüfung ist zu einem Filter zusammengezogen. |
| Dokumentation | 10 % | 8.8 | `configuration.md` und CHANGELOG beschreiben das Verhalten treffend. Abzug: Die Aussage „the window follows it“ gilt nicht, solange ein Park-Snapshot greift (N1). |

Rechnung: 0.35·9.0 + 0.20·9.0 + 0.15·8.6 + 0.10·9.0 + 0.10·9.0 + 0.10·8.8
= 3.150 + 1.800 + 1.290 + 0.900 + 0.900 + 0.880 = **8.92 ≈ 8.9**

## Status früherer Befunde
Die Befunde P1v13-N1 bis N3 sind von dieser Änderung nicht berührt.

## Geprüft
1. **`join_stack` und Einfügeposition:** Das Fenster kommt hinter das letzte Fenster, das im
   alten Stapel vor ihm lag, oder an den Anfang. Bei `[a, b, c]` ohne `b` ergibt das wieder
   `[a, b, c]`. `Container::insert` lässt den Fokus unverändert; `restore_minimized` holt das
   Fenster danach mit `focus_location_of` nach vorne. Schwebende, Sticky- und
   Scratchpad-Partner zählen nicht (nur `Location::Tiled`). Hat der Workspace kein Tiling, gibt
   es wie dokumentiert eine eigene Kachel.
2. **Fokus, Sichtbarkeit, Workspace-Wechsel:** Liegt der Stapel auf einem inaktiven Workspace
   oder auf dem anderen Monitor, wird dorthin gewechselt. Das Fenster ist dann fokussiert und
   sichtbar, der Partner versteckt (Tests `p1v14_restore_into_stack_on_other_*`). Mit Monocle
   auf einem anderen Container zeigt die Monocle-Ansicht danach den Stapel. Ein gesperrter
   Container nimmt das Fenster auf und bleibt gesperrt. Liegt ein nativ maximierter Partner
   vorne, ist danach das wiederhergestellte Fenster vorne.
3. **Parken und Minimieren zugleich:** Ein geparktes Fenster, das danach minimiert wird, nimmt
   seinen Platz mit. Der Park-Snapshot setzt es in den Stapel zurück. Ohne passenden Snapshot
   greift `join_stack`, auch beim Entparken; das ist vertretbar. Die Ausnahme beschreibt N1.
4. **Sitzung:** `stack` hat `serde(default)` und wird leer nicht geschrieben. Ein älterer
   Eintrag ohne das Feld wird gelesen, die Rundreise stimmt. Partner, deren Handle beim
   Wiederherstellen einem anderen Prozess gehört, werden entfernt; das Fenster bekommt dann eine
   eigene Kachel (`p1v14_session_drops_mates_with_reused_handles`). Geparkte Fenster werden nach
   dem Filter frisch geparkt und brauchen ihn nicht. `monitors.rs` übernimmt `stack` beim
   Wiedereinstecken.
5. **Prüfungen:** `cargo fmt --check` ist grün, ebenso `clippy +1.97.0 -p tessera-core
   --all-targets -D warnings` für das Host-Ziel und für `x86_64-pc-windows-gnu`. Die Tests von
   `tessera-core` sind grün, alle Property-Tests `random_sessions` auch mit 20 000 Fällen im
   Release-Build. Einmal ist `layout::custom::tests::random_layouts_tile_area` mit einer Panik
   im Float-Sampler von proptest gescheitert. Das hängt nicht mit der Änderung zusammen; beim
   erneuten Lauf war der Test grün.

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P1v14-N1 – Ein älterer Park-Snapshot hat Vorrang vor dem verschobenen Stapel**
  (`crates/core/src/wm/events.rs:584-590`; Doku `docs/configuration.md:908-909`). Wurde vor dem
  Minimieren ein anderes Fenster desselben Workspaces geparkt (anderer virtueller Desktop), dann
  enthält dessen Snapshot das Fenster noch. `place_back` nimmt diesen Snapshot und ruft
  `join_stack` nicht auf. Hat der Nutzer den Stapel inzwischen verschoben, kommt das Fenster
  auf den alten Workspace zurück und folgt dem Stapel nicht, anders als dokumentiert
  (`p1v14_finding_park_snapshot_of_another_window_beats_the_moved_stack`). Vorschlag: den
  Snapshot nur für Fenster nehmen, die selbst geparkt waren, oder `join_stack` vorziehen, wenn
  der Partner nicht mehr auf diesem Workspace liegt.
- **P1v14-N2 – Geschlossene Partner bleiben während der Laufzeit in `stack`**
  (`crates/core/src/wm/events.rs:612-617`, `crates/core/src/wm/mod.rs:1141`). `forget` entfernt
  ein geschlossenes Fenster nicht aus den `stack`-Listen der minimierten Fenster. Bekommt ein
  neues Fenster dasselbe Handle, zieht es das wiederhergestellte Fenster in seinen Container
  (`p1v14_finding_reused_handle_at_runtime_draws_the_window_into_a_strangers_container`). Für
  die Sitzung ist genau dieser Fall abgefangen (`session.rs:268`). Zur Laufzeit ist er bei
  Windows-Handles unwahrscheinlich. Vorschlag: in `forget` das Fenster aus allen `stack`-Listen
  entfernen.

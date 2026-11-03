# Review Phase 3 – Windows-Daemon (Versuch 8, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Daemon-Teile von `dbc1382`, auf `dev` zusammengeführt (Stand `03af3c6`):
- P3v7-N1: Das Zeigen wird wieder direkt an das Fenster gepostet. Die Weiterleitung über den
  Stil-Worker ist entfernt (`placement_pending`, `StyleCmd::ShowNoActivate`,
  `StyleCmd::EndMaximization`).
- `restore_to_normal` liest den Zustand vor dem Schreiben erneut.
- Die Simulation führt `RestoreToNormal` auf ihrem Stil-Worker aus, mit hängenden Fenstern. Das
  ist das Modell aus dem Patch von Versuch 7.

Kriterien, Gewichte und Format sind die der Versuche 5 bis 7. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **P3v7-N1 ist behoben, beide Teile.**
  - Zeigen und Verstecken laufen wieder durch dieselbe Warteschlange, die des Fensters. Ein
    späteres Verstecken kann ein wartendes Zeigen also nicht mehr überholen (Teil 2).
  - Beim Stopp geht kein Zeigen verloren: Die Anfrage steht in der Warteschlange des Fensters und
    läuft, sobald die Anwendung wieder antwortet, auch nach dem Ende von Tessera (Teil 1).
  - Der übernommene Test `show_of_a_window_with_a_waiting_placement_change_runs_after_a_stop`
    (früher mein `bug_…`) ist grün.
- **Kein Fenster bleibt beim Stopp versteckt oder minimiert, auch bei hängenden Anwendungen.**
  Die Simulation prüft das nach jedem Stopp (`check_restored`). Dabei verwirft sie, was der
  Stil-Worker nicht mehr geschafft hat (`process_ended`), und lässt die Anwendungen ihre
  geposteten Anfragen abarbeiten. Beide Modi sind mit je 10 000 Fällen grün.
- **Der Preis ist bewusst und dokumentiert.** Ist die Anwendung beschäftigt, kommt ein im Modus
  `minimize` verstecktes, maximiertes Fenster kurz maximiert zurück. Danach beendet das gepostete
  `SW_SHOWNOACTIVATE` die Maximierung. Das CHANGELOG sagt es, der neue Test
  `minimize_hidden_maximized_window_shown_before_the_placement_change_ends_normal` prüft den
  Endzustand.
- **Keine neuen Befunde.**

Rechnerisch **8.875 ≈ 8.9**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | P3v7-N1 auf dem vorgeschlagenen Weg behoben; der Wettlauf aus Versuch 6 bleibt durch die zweite Prüfung in `restore_to_normal` geschlossen. Simulation 2 × 10 000 grün, mit hängenden Fenstern im Stil-Worker. Unverändert offen: R3-4 (dokumentiert). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Unverändert; weiter ohne Hiding-Modus Cloak (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 8.8 | Das Stil-Worker-Modell mit `Step::Hang` ist übernommen (`sim.rs:1255`, `:1269`, `:1351-1364`), damit stimmt die Reihenfolge von Worker und Fensterwarteschlange. Reviewer-Test übernommen, dazu ein Test für den Fall „Platzierung noch nicht geändert“. Weiter kein Integrationstest des echten Executors (R3-7). |
| Performance / geringe Last | 10 % | 9.0 | Zwei Worker-Befehle und eine Menge weniger; das Zeigen wartet nicht mehr auf den Worker und auf andere hängende Fenster. |
| Codequalität | 10 % | 8.9 | Die Rücknahme vereinfacht den Executor (`placement_pending` und zwei `StyleCmd`-Varianten entfernt). Zeigen und Verstecken haben wieder einen Weg. Unverändert viele Executor-Mengen. |
| Dokumentation | 10 % | 8.9 | Kommentare an `unmaximize` und `restore_to_normal` erklären den Rückfall über `unmaximize_now`. Das CHANGELOG nennt das kurze Aufblitzen und dass beim Stopp kein Zeigen verloren geht. |

Rechnung: 0.35·8.9 + 0.20·8.8 + 0.15·8.8 + 0.10·9.0 + 0.10·8.9 + 0.10·8.9
= 3.115 + 1.760 + 1.320 + 0.900 + 0.890 + 0.890 = **8.875 ≈ 8.9**

## Status der Befunde aus Versuch 7
| Befund | Status | Beleg |
|---|---|---|
| **P3v7-N1** (Niedrig): Zeigen über den Stil-Worker geht beim Stopp verloren oder wird überholt | **behoben** | `crates/daemon/src/win/platform.rs:315-374` (`show`: immer `show_async`, bei `deferred_unmaximize` dahinter `unmaximize_now`); `:395-411` (`unmaximize`: `RestoreToNormal` auf dem Worker, Fenster bleibt markiert); `:422-447` (`unmaximize_now` beendet eine Maximierung hinter dem Wiederherstellen, auch wenn der Worker die Platzierung noch nicht geändert hat); `win/worker.rs:407-440` (erneutes Lesen nach `responsive`). Simulation `sim.rs:1349-1364`; Tests `tests_p3v7.rs`, `tests_p3v5.rs:133-146`. |
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert) | — |
| R3-7 Kein Integrationstest des echten Executors | **offen** | — |

## Besonders geprüft: Stopp mit hängender Anwendung
Ablauf im Modus `minimize` für ein nativ maximiertes Fenster, dessen Anwendung nicht antwortet:
1. Beim Verstecken wird `SW_SHOWMINNOACTIVE` gepostet. Der Kern verlangt das Ende der Maximierung.
   `unmaximize` schickt `RestoreToNormal` an den Worker und markiert das Fenster
   (`deferred_unmaximize`). Der Worker wartet auf die Anwendung.
2. Beim Stopp zeigt `release` das Fenster:
   - `show` postet `SW_SHOWNOACTIVATE`.
   - `unmaximize_now(…, restoring = true)` sieht `IsIconic` und `WPF_RESTORETOMAXIMIZED` und
     postet ein zweites `SW_SHOWNOACTIVATE` dahinter.
   - Der Stil-Worker gibt nach `flush` auf, der Prozess endet.
3. Antwortet die Anwendung wieder, arbeitet sie ihre Warteschlange ab: Wiederherstellen
   (maximiert), dann Ende der Maximierung, also normal und sichtbar.

Nichts bleibt versteckt oder minimiert. Statt der normalen Größe nach Tesseras Ziel bekommt das
Fenster die Größe, die es vor der Maximierung hatte. Das ist nach einem Stopp richtig.

Weitere Reihenfolgen:
- **Ein späteres Verstecken, solange die Anwendung hängt:** Wiederherstellen, Entmaximieren und
  Minimieren stehen in dieser Reihenfolge in der Fensterwarteschlange. Läuft `RestoreToNormal`
  danach, findet es kein `WPF_RESTORETOMAXIMIZED` mehr und ändert nichts. Läuft es vorher (die
  Antwort auf `WM_NULL` kommt vor den geposteten Anfragen), schreibt es die Platzierung eines
  noch minimierten Fensters. Das Wiederherstellen danach ergibt dann gleich die normale Größe.
- **Absturz:** Der Panic-Hook zeigt, was die Wiederherstellungsliste hat. Das Zeigen ist
  gepostet, also gilt dasselbe wie beim Stopp.
- **Restfenster:** Zwischen der zweiten Prüfung von `IsIconic` und `SetWindowPlacement`
  (`worker.rs:425-436`) bleiben Mikrosekunden. Ein dort laufendes Wiederherstellen würde wieder
  minimiert. Das war schon in Versuch 7 bekannt und akzeptiert; der Kern sieht es als Minimieren
  durch den Nutzer, das Fenster geht nicht verloren.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `03af3c6`; Windows 11, `cargo +1.97.0`, 24
  logische Kerne. Freier Platz auf F: vor den Builds 110 GB.
- **Diffs gelesen:** `git show dbc1382 -- crates/daemon` (`win/platform.rs`, `win/worker.rs`,
  `manager/sim.rs`, `tests_p3v5.rs`, `tests_p3v7.rs`); dazu `World::stop`, `check_restored`
  (`sim.rs:2084-2148`) und `unmaximize_now`.
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings`
  sauber.
- `cargo +1.97.0 test -p tessera-daemon --release`: Bibliothek 227 bestanden, 0 fehlgeschlagen,
  3 ignoriert; `review_p8a1` bis `review_p8a6` grün (11, 6, 10, 9, 7 + 1 ignoriert, 5).
- **Simulation** (Release, `PROPTEST_CASES=10000`, je Modus ein Prozess, die Seeds laufen zuerst):
  `random_desktop_sessions_hide` grün (409 s), `random_desktop_sessions_minimize` grün (409 s).
  Die Simulation reiht `RestoreToNormal` jetzt auf ihrem Stil-Worker ein. Mit diesem Modell fand
  sie in Versuch 7 den Verlust des Zeigens nach 1 466 Fällen; jetzt bleibt sie über 10 000 Fälle
  grün.
- **Aufräumen:** `cargo clean` am Ende; von proptest angelegte Seed-Einträge: keine.

## Gefundene Probleme

### Kritisch, Hoch, Mittel, Niedrig
Keine neuen Befunde.

## Nur unter echtem Windows prüfbar
- Wie lange ein im Modus `minimize` verstecktes, maximiertes Fenster bei einer beschäftigten
  Anwendung maximiert zu sehen ist, und wie `ShowWindowAsync` auf ein nicht antwortendes Fenster
  wirkt (Geisterfenster des DWM).
- Unverändert: R3-4, R3-7.

## Begründung der Note
`dbc1382` behebt P3v7-N1 auf dem einfacheren der beiden vorgeschlagenen Wege. Zeigen und
Verstecken laufen wieder in einer Warteschlange. Beim Stopp bleibt auch bei hängenden Anwendungen
nichts versteckt oder minimiert. Der Executor ist dadurch kleiner geworden. Die Simulation bildet
den Stil-Worker jetzt für alle Platzierungsänderungen mit hängenden Fenstern ab und ist grün. Das
kurze Aufblitzen bei beschäftigten Anwendungen ist ein bewusster, dokumentierter Kompromiss.

Rechnerisch **8.875 ≈ 8.9**. **BESTANDEN.**

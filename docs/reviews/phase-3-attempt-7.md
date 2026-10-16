# Review Phase 3 – Windows-Daemon (Versuch 7, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Daemon-Teile von `ea1d40a`, auf `dev` zusammengeführt (Stand `9b1a5aa`):
- P3v6-N2: `motion::EarlierTargets`, mit Seed in `crates/daemon/proptest-regressions/manager/sim.txt`;
- P3v6-N1: Zeigen über den Stil-Worker, wenn eine Platzierungsänderung eingereiht ist
  (`StyleCmd::ShowNoActivate`, `StyleCmd::EndMaximization`, `placement_pending`), und
  `restore_to_normal`, das den Zustand vor dem Schreiben erneut liest;
- P3v6-N3: der Policy-Test in Release;
- die Daemon-Seite von P1v8-N2 (Zustandsmeldungen des nicht verwalteten Vordergrundfensters) und
  P1v8-N4 (`update_settings` mit Zeit).

Kriterien, Gewichte und Format sind die der Versuche 5 und 6. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **P3v6-N2 ist behoben**, wie vorgeschlagen und sauber umgesetzt:
  - `moved_elsewhere` verwirft ein Ziel nicht mehr, wenn der gemeldete Rahmen eines der letzten drei
    eigenen Ziele der letzten Sekunde ist.
  - Win+Pfeil wird weiter erkannt.
  - Der Minimalfall läuft als Seed vor jedem Simulationslauf und als Test.
- **P3v6-N1 ist behoben**: Das Zeigen läuft hinter der Platzierungsänderung, und
  `restore_to_normal` liest `IsIconic` nach dem Warten erneut. Der Wettlauf aus Versuch 6 ist damit
  zu.
- **Neu, Niedrig (P3v7-N1):** Der neue Weg hängt das Zeigen eines Fensters an den Stil-Worker,
  das Verstecken bleibt direkt. Antwortet die Anwendung nicht, geht das Zeigen bei einem Stopp
  verloren. Das Fenster bleibt nach dem Ende von Tessera minimiert und steht auf keiner
  Wiederherstellungsliste. Das belegt die Simulation, sobald sie diese beiden Befehle wie den echten
  Stil-Worker einreiht: rot nach 1 466 Fällen. Vermutet, nach dem Code: Ein späteres Verstecken
  kann das noch wartende Zeigen überholen.
- **P3v6-N3 ist richtig gelöst.** `TESSERA_MACHINE_HOME` gilt absichtlich nur in Debug-Builds
  (Sicherheitsbefund H1 der Phase 2, `crates/config/tests/review_regressions.rs:43-47`). In Release
  kann der Test also nicht funktionieren, ohne die Policy-Sperre aufzuweichen. Ein `ignore` mit
  Begründung ist die richtige Lösung.
- **Läufe:** `cargo test -p tessera-daemon --release` ist grün (225 bestanden, 3 ignoriert, dazu
  die Integrationstests), die Simulation mit 10 000 Fällen je Modus ebenfalls.

Rechnerisch **8.76 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | P3v6-N2 (echter Fehler) und P3v6-N1 behoben, P1v8-N2 auf Daemon-Seite richtig angebunden. Simulation 2 × 10 000 grün. Abzug: P3v7-N1, eine neue Schwäche des N1-Fixes bei Anwendungen, die nicht antworten. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Unverändert; weiter ohne Hiding-Modus Cloak (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 8.6 | Reviewer-Tests übernommen (`tests_p3v6.rs`), Seed eingecheckt, die Simulation folgt `EarlierTargets` und `placement_pending`. Abzüge: Die Simulation reiht `RestoreToNormal` und `ShowNoActivate` in die Warteschlange des Fensters ein (`sim.rs:1214-1215`). Dabei modelliert sie den Stil-Worker mit hängenden Fenstern für die anderen Stilbefehle schon (`StyleOp`, `run_styles`, `Step::Hang`). So findet sie P3v7-N1 nicht. Die Daemon-Seite von P1v8-N2 (`LocationChanged` des nicht verwalteten Vordergrundfensters) hat keinen Test. Weiter kein Integrationstest des echten Executors (R3-7). |
| Performance / geringe Last | 10 % | 8.9 | `EarlierTargets` hält höchstens drei Rahmen je Fenster. `LocationChanged` des nicht verwalteten Vordergrundfensters kostet zwei Zustandsabfragen ohne Nachricht an das Fenster. Vernachlässigbar. |
| Codequalität | 10 % | 8.8 | `EarlierTargets` ist klein, getestet über die Simulation und gut kommentiert. `moved_elsewhere` unterscheidet jetzt eigene und fremde Bewegungen. Abzug wie zuvor: noch eine Executor-Menge (`placement_pending`). Zeigen und Verstecken laufen jetzt teils über zwei Wege, deren Reihenfolge nicht mehr eine Warteschlange festlegt (P3v7-N1). |
| Dokumentation | 10 % | 8.9 | Kommentare an `show`, `unmaximize`, `release_hidden` und `restore_to_normal` erklären Reihenfolge und Rückfall. Das CHANGELOG nennt beide Korrekturen. Unverändert: Dass ein Ziel nach Win+Pfeil verfällt, steht nur im Trait. |

Rechnung: 0.35·8.7 + 0.20·8.8 + 0.15·8.6 + 0.10·8.9 + 0.10·8.8 + 0.10·8.9
= 3.045 + 1.760 + 1.290 + 0.890 + 0.880 + 0.890 = **8.755 ≈ 8.8**

## Status der Befunde aus Versuch 6
| Befund | Status | Beleg |
|---|---|---|
| **P3v6-N1** (Niedrig): `RestoreToNormal` kann ein gerade gezeigtes Fenster wieder minimieren | **behoben** (mit neuer Schwäche P3v7-N1) | `win/platform.rs:328-340` (Zeigen über den Worker, wenn `placement_pending`), `:422`; `win/worker.rs:260-276` (`ShowNoActivate`, `EndMaximization`), `:451-464` (`IsIconic` nach `responsive` erneut gelesen, dann Platzierung neu gelesen); `release_hidden` `platform.rs:856-868`; Simulation `sim.rs:1214-1224`. |
| **P3v6-N2** (Niedrig): veraltetes `LocationChanged` löscht das neue Ziel | **behoben** | `motion.rs:25-54` (`EarlierTargets`, 3 Rahmen, 1 s); `win/platform.rs:269-274`, `:899-915`; beim Freigeben bleibt das Ziel als früheres bekannt (`:846-852`). Seed in `proptest-regressions/manager/sim.txt`; Tests `tests_p3v6.rs` (beide Reviewer-Tests, unveränderte Zusicherungen) grün. Win+Pfeil (Tests aus `c8e6f7d`, `tests_p3v4`) weiter grün. |
| **P3v6-N3** (Niedrig): Policy-Test in Release rot | **behoben**, richtige Lösung | `manager/policy_tests.rs:238` (`cfg_attr(not(debug_assertions), ignore = …)`). Begründung siehe Zusammenfassung; `cargo test -p tessera-daemon --release` ist grün. |
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert) | — |
| R3-7 Kein Integrationstest des echten Executors | **offen** | — |

Daemon-Seite der Kernbefunde:
- **P1v8-N2:** `RawKind::LocationChanged` gilt jetzt auch für das nicht verwaltete
  Vordergrundfenster. Verglichen wird mit `wm.foreground_info()`, gemeldet nur bei geändertem
  Zustand (`manager.rs:1109-1122`). `moved_elsewhere` bleibt auf verwaltete Fenster beschränkt.
  Richtig. Ein Test fehlt (siehe Testqualität).
- **P1v8-N4:** beide Aufrufer übergeben `self.now()` (`manager.rs:463`, `:1463`).

## Besonders geprüft: Zeigen und Entmaximieren über den Stil-Worker
- **Deadlocks:** keine. Der Manager schickt nur über einen unbeschränkten Kanal (`send` blockiert
  nicht). Der Worker wartet nie auf den Manager. `flush` ist begrenzt (`STYLE_FLUSH_TIMEOUT` 2 s).
  `ShowNoActivate` und `EndMaximization` rufen nur `ShowWindowAsync`, `IsZoomed` und `IsIconic`
  auf, also nichts Blockierendes.
- **Wettlauf aus Versuch 6:** geschlossen. Das Zeigen steht in derselben Warteschlange hinter
  `RestoreToNormal`, und `restore_to_normal` prüft nach dem Warten erneut. Zwischen der zweiten
  Prüfung und `SetWindowPlacement` bleiben nur noch Mikrosekunden, und nur für Wiederherstellungen
  durch den Nutzer oder die Anwendung.
- **Hängende Anwendung:** Antwortet das Fenster nicht innerhalb von 200 ms auf `WM_NULL`, wartet
  `RestoreToNormal` und das Zeigen dahinter, bei Wiederholung im Sekundentakt
  (`worker.rs:38`). Vor `ea1d40a` stand das Zeigen in der Nachrichtenschlange des Fensters selbst.
  Daraus folgen:
  - während Tessera läuft: das Fenster erscheint bis zu 1 s nach seiner Erholung, nicht sofort;
    harmlos;
  - bei einem Stopp: das Zeigen geht verloren (P3v7-N1, bestätigt);
  - bei einem späteren Verstecken: das wartende Zeigen kann es überholen (P3v7-N1, vermutet);
  - ein Fenster, das den Worker mitten in einer Änderung blockiert (`SetWindowPlacement` oder
    `SetWindowLongPtrW` nach erfolgreichem `responsive`), hält jetzt auch das Zeigen *anderer*
    Fenster mit wartender Platzierungsänderung auf. Vorher hielt es nur Stilbefehle auf.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `9b1a5aa`; Windows 11, `cargo +1.97.0`, 24
  logische Kerne. Freier Platz auf F: vor den Builds 82 GB.
- **Diffs gelesen:** `git show ea1d40a` (`manager.rs`, `motion.rs`, `win/platform.rs`,
  `win/worker.rs`, `manager/sim.rs`, `manager/tests_p3v6.rs`, `manager/policy_tests.rs`,
  Seed-Datei); dazu `style_queue.rs`, `WinPlatform::hide`/`position`/`window_restored`,
  `Manager::shutdown` und die Pflege der Wiederherstellungsliste (`manager.rs:590-620`, `:860-985`).
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon --all-targets --locked -- -D warnings`
  sauber.
- `cargo +1.97.0 test -p tessera-daemon --release`: Bibliothek 225 bestanden, 0 fehlgeschlagen,
  3 ignoriert (darunter der Policy-Test); `review_p8a1` bis `review_p8a6` grün (11, 6, 10, 9, 7 + 1
  ignoriert, 5).
- **Simulation** (Release, `PROPTEST_CASES=10000`, je Modus ein Prozess, der Seed läuft zuerst):
  `random_desktop_sessions_hide` grün (421 s), `random_desktop_sessions_minimize` grün (416 s).
- **Simulation mit dem Stil-Worker für `RestoreToNormal`/`ShowNoActivate`:**
  - Patch `review-tests/phase-3-attempt-7-sim-style-worker.patch`, nur Testcode, per
    `REVIEW_STYLE_SHOW` schaltbar. Er schickt beide Befehle wie `WinPlatform` durch den simulierten
    Stil-Worker (wartet bei hängendem Fenster, postet beim Ausführen).
  - Modus `minimize`, 6 parallele Läufe zu je 10 000 Fällen: einer rot nach 1 466 Fällen
    (P3v7-N1 (1)), fünf grün (je etwa 720 s). Teil (2) des Befunds trat dabei nicht auf.
- **Eigene Tests:** `review-tests/phase-3-attempt-7.rs` (Kindmodul der Simulation, braucht den
  Patch): `bug_show_behind_a_waiting_placement_change_is_lost_at_a_stop`. Rot mit
  `REVIEW_STYLE_SHOW=1`, grün ohne.
- **Aufräumen:** `sim.rs` zurückgesetzt, von proptest angelegte Seed-Einträge entfernt,
  `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P3v7-N1 – Das Zeigen über den Stil-Worker kann bei nicht antwortenden Anwendungen verloren gehen oder überholt werden**
- Fundstelle: `crates/daemon/src/win/platform.rs:328-340` (`show`: Zeigen über den Worker, wenn
  `placement_pending`); `:394-411` (`hide`: Minimieren direkt mit `ShowWindowAsync`);
  `crates/daemon/src/win/worker.rs:38` (Wiederholung im Sekundentakt), `:260-266`;
  `crates/daemon/src/manager.rs:600` (`flush_styles` beim Stopp, 2 s).
- **(1) Stopp – BESTÄTIGT im Modell**
  (`bug_show_behind_a_waiting_placement_change_is_lost_at_a_stop`; die Simulation mit
  Worker-Modell fand den Fall nach 1 466 Fällen):
  1. Ein nativ maximiertes Fenster, dessen Anwendung nicht antwortet, wird im Modus `minimize`
     versteckt. Der Kern verlangt das Ende der Maximierung, `RestoreToNormal` wartet im Worker.
  2. Tessera stoppt. Das Zeigen des Stopps wird hinter `RestoreToNormal` eingereiht, `flush`
     gibt nach 2 s auf, der Prozess endet.
  3. Das Fenster bleibt minimiert („after a stop: windows left changed by Tessera: 0x118 is still
     minimized“).
  - `Effect::Show` hat es schon von der Wiederherstellungsliste genommen (`manager.rs:880-899`).
    Auch der nächste Start zeigt es nicht.
  - Vor `ea1d40a` stand das Zeigen per `ShowWindowAsync` in der Warteschlange des Fensters. Es lief
    also, sobald die Anwendung wieder antwortete, auch nach dem Ende von Tessera.
  - Dasselbe gilt für den Absturzpfad: Der Panic-Hook zeigt nur, was die Liste noch hat.
  - Folge: Das Fenster bleibt in der Taskleiste und lässt sich dort wiederherstellen. Es geht nicht
    verloren.
- **(2) Überholen – vermutet (Code-Lesung)**:
  1. Steht das Zeigen noch im Worker (Anwendung antwortet nicht innerhalb von 200 ms, oder der
     Worker ist mit einem anderen Fenster beschäftigt), dann postet ein folgendes `Hide`
     `SW_SHOWMINNOACTIVE` direkt.
  2. Läuft danach das wartende `ShowNoActivate`, holt es das Fenster auf einen Arbeitsbereich, der
     nicht sichtbar ist. Der Kern hält es für versteckt.
  3. Die Wiederherstellen-Meldung kann er als Echo seines eigenen früheren Zeigens verbuchen
     (`consume(Restore)`). Dann bleibt das Fenster über dem aktuellen Arbeitsbereich stehen, bis der
     nächste Wechsel es versteckt.
  - Voraussetzung: Modus `minimize`, ein maximiertes, per Minimieren verstecktes Fenster mit
    wartender Platzierungsänderung, und ein Wechsel hin und zurück, solange die Anwendung nicht
    antwortet.
  - Die Simulation reiht beide Befehle in die Warteschlange des Fensters ein und kann den Fall so
    nicht finden.
- Fix (eine der Möglichkeiten):
  - Das Zeigen wieder direkt posten. Die neue zweite Prüfung in `restore_to_normal`
    (`worker.rs:451-458`) deckt den Wettlauf aus Versuch 6 schon ab: Ist das Fenster inzwischen
    wiederhergestellt, schreibt der Worker die Platzierung nicht mehr. Kam es maximiert zurück,
    beendet er die Maximierung. Schlimmstenfalls ist bei langsamen Anwendungen ein Fenster kurz
    maximiert zu sehen, wie vor P3v5-N1.
  - Oder, solange ein Zeigen im Worker wartet, auch das Minimieren über den Worker schicken. Beim
    Stopp Fenster, deren Zeigen nach `flush` noch wartet, direkt zeigen (`show_async`).
- Dazu die Simulation: `RestoreToNormal`, `ShowNoActivate` und `EndMaximization` über den
  simulierten Stil-Worker (`run_styles`) laufen lassen, wie im Patch dieses Reviews.

## Nur unter echtem Windows prüfbar
- P3v7-N1: wie `ShowWindowAsync` auf ein nicht antwortendes Fenster wirkt (Geisterfenster des
  DWM). Ob ein Wechsel hin und zurück während einer kurzen Pause der Anwendung (über 200 ms) in der
  Praxis vorkommt.
- P3v6-N2: wie oft veraltete `LocationChanged` bei echten Anwendungen auftreten (Animationen,
  mehrere Korrekturzüge des Movers). Mit `EarlierTargets` sind sie harmlos.
- Unverändert: R3-7.

## Begründung der Note
`ea1d40a` behebt alle drei Befunde aus Versuch 6. P3v6-N2 ist mit `EarlierTargets` genau so
gelöst, dass Win+Pfeil weiter erkannt wird. P3v6-N3 ist die richtige, sicherheitsbewusste Lösung.
Der Fix für P3v6-N1 schließt den Wettlauf, verschiebt aber das Zeigen in den Stil-Worker. Bei
Anwendungen, die nicht antworten, kann es dort beim Stopp verloren gehen oder von einem späteren
Verstecken überholt werden (P3v7-N1, niedrig). Die Simulation bildet diesen Weg nicht ab, obwohl sie
den Worker sonst modelliert. Alle Läufe sind grün.

Rechnerisch **8.755 ≈ 8.8**. **BESTANDEN.**

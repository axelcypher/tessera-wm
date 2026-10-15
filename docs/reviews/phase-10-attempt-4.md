# Review Phase 10 – Desktop-Icons (Versuch 4, Nachtrags-Review)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Korrekturen der drei niedrigen Befunde aus `phase-10-attempt-3.md` auf `dev`
(Stand `ee82d69`):
- `ae5ef05` „Desktop icons: modifier before a hotkey, observe only the known view“ (P10v3-N1 und
  N2; Daemon: `desktop_icons/activity.rs`, `manager.rs`, `win/icons.rs`, `win/worker.rs`,
  `win/ui.rs`, Doku);
- aus `f1c6798` der Teil der Einstellungsanwendung (P10v3-N3: `crates/settings/src/worker.rs`,
  `crates/settings/src/backend/ipc.rs`, `docs/settings.md`). Die IPC-Isolation der Tests aus
  demselben Commit habe ich nur so weit gelesen, wie sie die Tests der Einstellungen betrifft.

Kriterien und Gewichte sind die der Versuche 1 bis 3. Am Produktcode habe ich nichts geändert.

Was gut ist:
- **P10v3-N1 ist für den beschriebenen Fall behoben.** Eingabe ohne Mausbewegung über dem
  fokussierten Desktop wird zurückgehalten, solange ein Modifikator gedrückt ist
  (`ActivityWatch::hold`, `activity.rs:155-162`; `GetAsyncKeyState` nur nach solcher Eingabe,
  `win/ui.rs:704-709`). Ein Hotkey verwirft sie (`hotkey`, `:116-121`). Der übernommene Bug-Test
  (Alt 150 ms vor der Taste, 25 Phasen) zählt 0 von 25 statt 15; der neue Test mit 10–900 ms
  Vorlauf in allen Phasen ebenfalls 0. Strg+A auf dem Desktop zählt beim Loslassen (eigener Test).
- **P10v3-N2 ist an der Ursache behoben.** Der Style-Worker veröffentlicht Handle und PID der
  Ansicht, die er kennt (`win/icons.rs:46-53`, `:208-214`); `current_look` liest nur diese
  (`:132-139`). Eine neue Ansicht vor `TaskbarCreated` wird damit nicht gelesen. „Vom Nutzer
  gezeigt“ gilt erst, wenn Tessera das Verstecken wirksam gesehen hat (`icons_hide_seen`,
  `manager.rs` `observe_icons`/`check_icons_hidden`, bis zu fünf Nachlesungen im 2-s-Takt). Beide
  Bug-Tests aus Versuch 3 sind grün.
- **P10v3-N3 ist behoben.** Der Daemon-Thread des Workers prüft den Status nach Frist statt nach
  Leerlauf (`worker.rs` `run`, `StatusCheck`), nur Ping/Start/Stop verschieben die Frist. Ein
  `NotRunning` aus einem IPC-Auftrag wird sofort als Status gemeldet (`noticed`), einmal.
  Der Reviewer-Test ist übernommen und skaliert grün.
- **Testisolation:** Die Tests der Einstellungen erreichen keinen laufenden Tessera mehr
  (`#[cfg(test)]`-Sperre in `backend/ipc.rs` `request`, zufälliger Namespace). Ich konnte die
  Worker- und IPC-Tests deshalb auf dem Rechner mit laufendem Tessera ausführen.

Neu gefunden habe ich **einen niedrigen Befund** und einen vermuteten Rest:
- **P10v4-N1:** Zurückgehaltene Eingabe wird nicht verworfen, wenn die folgende Eingabe nicht
  zählt (Fokus weg, Maus über einem Fenster). Sie wird beim ersten Look ohne neue Eingabe
  gemeldet, auch Sekunden später, während der Nutzer in einem anderen Programm arbeitet.
- Vermutet, sehr klein: ein Zeitfenster zwischen dem Veröffentlichen einer neuen Ansicht durch den
  Worker und der Verarbeitung von `Found` im Manager (siehe unten).

Rechnerisch ergibt sich 8.975 ≈ **9.0**. Die Phase bleibt bestanden.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | Alle drei Befunde behoben und durch Tests belegt; die Lösung von N2 ist die in Versuch 2 und 3 vorgeschlagene (bekannte Ansicht, bestätigtes Verstecken) und hält auch den Fall „Explorer versteckt spät“. N3 sauber: Frist statt Leerlauf, sofortige Meldung von `NotRunning`. Abzug: P10v4-N1 (zurückgehaltene Eingabe wird spät und ohne Bezug zum Desktop gemeldet; vorher zählte derselbe Tastendruck sofort, die Häufigkeit ist also nicht schlechter, der Zeitpunkt schon) und der vermutete Rest bei `Found`. |
| Feature-Vollständigkeit | 20 % | 9.0 | Wünsche unverändert erfüllt. „Tessera's hotkeys do not count“ stimmt jetzt auch für den Modifikator. Kopfzeile und **Start** folgen dem Daemon wieder, auch bei offenem Tab. Offen wie zuvor: Vollbild auf einem Monitor, Testmatrix der Deckkraft. |
| Testqualität & Abdeckung | 15 % | 9.0 | Neue Unit-Tests für den Modifikator (fester Ablauf und 8 × 25 Vorläufe), Manager-Tests für die bekannte Ansicht und das späte Verstecken, Worker-Tests mit gezähltem Status-Probe (Leerlauf, Aufträge im 200-ms-Takt, `NotRunning` aus Auftrag), ein Integrationstest mit Test-Daemon im eigenen Namespace. Reviewer-Tests übernommen, Abweichungen begründet. Lücken: kein Test, in dem nach dem Zurückhalten Eingabe außerhalb des Desktops folgt (P10v4-N1); `IconView`/`current_look` weiter nur unter Windows. |
| Performance / geringe Last | 10 % | 9.1 | `GetAsyncKeyState` (5 Aufrufe) nur bei Eingabe ohne Bewegung mit fokussiertem Desktop; ohne Eingabe weiter ein Systemaufruf pro Look. Nach dem Verstecken höchstens fünf lesende Blicke auf die Ansicht. Der Worker pingt alle 4 s, auch unter Aufträgen; keine zusätzliche Last. |
| Codequalität | 10 % | 9.0 | `Published` bündelt, was der Worker veröffentlicht; `icons_hidden_in_place` vermeidet doppelte Bedingungen; `StatusCheck` mit austauschbarer Probe macht den Takt testbar; `noticed` ist klein. Kleinigkeit: `held` wird an mehreren Stellen zurückgesetzt, aber nicht dort, wo Eingabe nicht zählt (P10v4-N1). |
| Dokumentation | 10 % | 9.0 | `daemon.md` beschreibt Modifikator, Strg+A, bekannte Ansicht und das Nachlesen genau; `settings.md` nennt den 4-s-Takt und die sofortige Meldung; CHANGELOG nachgezogen. Ungenau: „counts only once the modifiers are released … (or after a second at most)“ – tatsächlich zählt es erst beim nächsten Look ohne Eingabe (P10v4-N1). |

**Rechnung:**
0.35 × 8.9 + 0.20 × 9.0 + 0.15 × 9.0 + 0.10 × 9.1 + 0.10 × 9.0 + 0.10 × 9.0
= 3.115 + 1.800 + 1.350 + 0.910 + 0.900 + 0.900 = **8.975 ≈ 9.0**

## Status früherer Befunde
| Befund | Status | Beleg |
|---|---|---|
| **P10v3-N1**: Modifikator vor dem Hotkey zählt als Aktivität | **behoben**; Rest P10v4-N1 | `activity.rs:124-162` (`hold`, Ablauf nach `HOTKEY_KEYS_MS`), `:116-121` (`hotkey` verwirft); `win/ui.rs:704-709`. Tests `the_modifier_pressed_before_a_hotkey_is_no_activity`, `no_lead_of_the_modifier_lets_a_hotkey_count`, `tests_p10a3::bug_a_modifier_pressed_before_a_hotkey_counts_as_activity` (0 von 25). Die Anpassung des Reviewer-Tests (Alt gehalten bis zum Loslassen) bildet nur die im Original beschriebenen Eingaben ab, sie schwächt nichts. |
| **P10v3-N2**: `observe_icons` deutet die aktuelle Ansicht | **behoben**; vermuteter Rest siehe unten | `win/icons.rs:132-139` (nur Handle+PID des Workers), `:208-214`; `manager.rs` `observe_icons`, `icons_hidden_in_place`, `check_icons_hidden`, `ICON_HIDE_CHECKS`; `icons_hide_seen` wird bei `TaskbarCreated`, `Found`, `NotFound` und jedem neuen Look zurückgesetzt. Beide Bug-Tests aus Versuch 3 in `tests_p10a3.rs` grün; der Fake liest wie die Plattform nur die bekannte Ansicht. |
| **P10v3-N3**: Polling des Tabs hält die Statusprüfung an | **behoben** | `settings/src/worker.rs` `run` (Frist `due`, Ping nach jedem Auftrag, wenn fällig), `noticed`/`stopped`; Tests `an_idle_worker_checks_the_status`, `jobs_more_often_than_the_check_interval_do_not_stop_the_status_checks`, `a_request_that_finds_the_daemon_gone_reports_it`; `docs/settings.md:529-531`. |
| Testisolation (Pipes eines laufenden Tessera) | **behoben** | `backend/ipc.rs` (`#[cfg(test)]`-Sperre ohne Namespace), `tests/ipc_isolation.rs`; im Lauf keine Verbindung zum installierten Tessera. |
| **P10-M1** (aus Versuch 1): Testmatrix der Deckkraft | **offen** (vor dem Release) | unverändert, ehrlich dokumentiert. |

## Neue Befunde

### P10v4-N1 (Niedrig, BESTÄTIGT in der Logik): Zurückgehaltene Eingabe wird spät und ohne Bezug zum Desktop gemeldet
- **Ursache:** `held` wird nur bei einer Meldung, einem Hotkey, Start/Stopp oder dem Ablauf
  gelöscht (`activity.rs:103`, `:110`, `:120`, `:130`, `:149`). Zählt die folgende Eingabe nicht
  (Desktop nicht mehr fokussiert, Maus über einem Fenster), bleibt `held` stehen. Der Ablauf wird
  nur in einem Look **ohne** neue Eingabe geprüft (`:129-132`) und meldet dann Aktivität, ohne
  Fokus oder Cursor erneut anzusehen.
- **Folge:**
  - Auf einem leeren Arbeitsbereich drückt der Nutzer Win, startet im Startmenü ein Programm und
    tippt darin zehn Sekunden: Die Aktivität wird bei der ersten Tipp-Pause gemeldet, also nach
    zehn Sekunden, mitten in der Arbeit im anderen Programm (mein Test: Meldung bei 20 100 ms).
  - Shift gedrückt mit dem Cursor auf dem Desktop, dann die Maus über ein Fenster bewegt und dort
    bewegt: Meldung, sobald die Maus ruht, mit dem Cursor über dem Fenster (Meldung bei 15 350 ms).
  - Sichtbar wird das als Einblenden der Icons zu einem unerwarteten Zeitpunkt (auf Monitoren, auf
    denen der Desktop frei liegt). Vor dem Fix zählte derselbe Tastendruck sofort; neu ist nur der
    Zeitpunkt.
  - Die Doku sagt „counts only once the modifiers are released … (or after a second at most)“
    (`docs/daemon.md:199-203`).
- **Bestätigt:** `review-tests/phase-10-attempt-4.rs`,
  `bug_held_input_is_reported_much_later_after_input_elsewhere` und
  `bug_held_input_is_reported_after_the_mouse_moved_to_a_window` (beide rot).
- **Korrektur (Vorschlag):** `held` verwerfen, sobald eine spätere Eingabe nicht zählt (im
  `!active`-Zweig von `look`), und beim Ablauf `under`/`desktop_focused` erneut prüfen. Alternativ
  den Ablauf auch in Looks mit Eingabe auswerten.

### Vermuteter Rest von P10v3-N2 (ohne eigene Nummer, sehr selten)
- `IconView::window` (`win/icons.rs` `window`, aufgerufen aus `apply`, `:157-163`) setzt bei einer
  neuen Ansicht `view` und veröffentlicht sie (`publish`), **bevor** der Manager das gemeldete
  `Found` verarbeitet. Fragt in diesem Moment ein Status (der Tab alle 2 s) die Ansicht ab, liest
  `current_look` die neue, sichtbare Ansicht, und `icons_hide_seen` stammt noch von der alten
  (`Found` setzt es erst danach zurück). Das setzt voraus, dass der Worker vor `TaskbarCreated`
  einen Look anwendet (Fade, Anzeigeänderung) und eine Statusfrage genau zwischen Veröffentlichen
  und `Found` liegt. Nicht getestet; vermutlich Mikrosekunden.
- Abhilfe: Bei `Lookup::New` die neue Ansicht erst veröffentlichen, wenn ihr ein Look gegeben
  wurde, oder `icons_hide_seen` an Handle/PID binden.

## Ausgeführte Prüfungen
- **Basis:** `git reset --hard dev` auf `ee82d69`; Diffs von `ae5ef05` und `f1c6798` (Teil
  Einstellungen) gelesen, dazu `activity.rs`, `win/icons.rs`, `win/worker.rs`, die betroffenen
  Teile von `manager.rs` und `win/ui.rs`, `settings/src/worker.rs`, `backend/ipc.rs`,
  `tests/ipc_isolation.rs`, Doku und CHANGELOG. Die übernommenen Tests `tests_p10a3.rs` mit
  `review-tests/phase-10-attempt-3.rs` verglichen.
- **Tests:**
  - `cargo +1.97.0 test -p tessera-daemon` (Debug): 207 bestanden, 2 ignoriert (Lib), dazu die
    Integrationstests; die Review-Tests dieser Runde ausgefiltert.
  - Einstellungen: `cargo +1.97.0 test -p tessera-settings --lib -- worker backend::ipc` → 7 bestanden (darunter die drei Status-Tests des Workers); `--test ipc_isolation` → 1 bestanden. Die Registry-Tests (`autostart`) habe ich nicht ausgeführt.
  - Eigene Tests `review-tests/phase-10-attempt-4.rs` (für den Lauf als
    `crates/daemon/src/desktop_icons/review_p10a4.rs` in `activity.rs` eingehängt): 1 `ok_*`
    grün, 2 `bug_*` rot (P10v4-N1).
- **Clippy:** `cargo +1.97.0 clippy -p tessera-daemon -p tessera-config -p tessera-core -p tessera-settings --all-targets --locked -- -D warnings` → sauber, auch mit den eingehängten Review-Tests; `cargo fmt --all -- --check` sauber.
- **Pipes:** Kein Test hat `\\.\pipe\tessera-*` ohne Namespace angesprochen; der installierte
  Tessera lief unberührt weiter.
- **Aufräumen:** eingehängte Testmodule entfernt, `activity.rs` zurückgesetzt.

## Was offen bleibt
- P10v4-N1 (niedrig) und der vermutete Rest von N2.
- **Nur am echten System prüfbar, nicht ausgeführt:** die Testmatrix der Deckkraft (P10-M1);
  `GetAsyncKeyState` aus dem UI-Thread bei fokussiertem Desktop (auch mit erhöhtem
  Vordergrundprogramm); die Reihenfolge von `TaskbarCreated` und neuer Ansicht; die Zeit, die ein
  beschäftigter Explorer für `SW_HIDE` braucht (ob fünf Nachlesungen im 2-s-Takt reichen); die
  Kopfzeile der Einstellungsanwendung beim Beenden von Tessera bei offenem Tab.

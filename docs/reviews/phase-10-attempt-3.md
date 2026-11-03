# Review Phase 10 – Desktop-Icons (Versuch 3)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde die Nachprüfung zu Versuch 2 (8.8, bestanden mit vier niedrigen Befunden): der
Korrektur-Commit `585a4e4` „Desktop icons: fix the findings of review phase 10, attempt 2“
(gemergt in `9b0b8d6`), also `git diff 585a4e4^ 585a4e4`. Er soll P10v2-N1 bis N4 beheben. Die
Prüfung lief im Kontext des ganzen Desktop-Icons-Features auf dem aktuellen `dev`, Stand
`15dbd4c`. Kriterien und Gewichte sind die von Versuch 1 und 2. Am Produktcode habe ich nichts
geändert. Meine Tests liegen in `review-tests/phase-10-attempt-3.rs` (Daemon) und
`review-tests/phase-10-attempt-3-settings.rs` (Einstellungsanwendung).

Geprüft wurde erstmals auf dem echten Windows-11-Rechner des Auftraggebers (bisher unter Linux und
mit `x86_64-pc-windows-gnu`). Tessera lief dort während der Prüfung. Ich habe es weder gestartet
noch gesteuert. Die Tests sprechen die laufenden Prozesse nur lesend an: `Ping` an den Daemon (wie
der vorhandene Test `not_running_is_detected_quickly`, und einmal aus meinem Worker-Test) und die
Paketliste von `tessera-fx` (vorhandener Worker-Test). Die Registry-Tests von `common` habe ich
ausgelassen, weil sie unter `HKCU\Software\Tessera\Test-…` schreiben.

**Wunsch des Auftraggebers und Ergebnis:**

| Wunsch | Ergebnis |
|---|---|
| 1. Deckkraft einstellbar | Erfüllt (API-seitig), unverändert seit Versuch 2. Die Testmatrix auf echten Systemen steht weiter aus (offener Punkt, kein Befund). |
| 2. Aus-/Einblenden per Befehl oder Hotkey, ohne die Shell-Einstellung zu ändern | Erfüllt. Eine Statusabfrage während eines Explorer-Neustarts verwirft das Verstecken nicht mehr (P10v2-N1); Rest siehe P10v3-N2. |
| 3. Auto-Hide nach N s ohne Mausaktivität über dem Desktop; zurück bei Maus auf dem sichtbaren Desktop, Klick oder Win+D | **Erfüllt, jetzt nah am Wortlaut.** Eingabe ohne Mausbewegung zählt nur noch mit dem Cursor über dem fokussierten Desktop. Mausrad über anderen Monitoren, Klicks auf die Leiste und Tippen mit der Maus auf einem Fenster halten die Icons nicht mehr. Bei 1 s Verzögerung flackert nichts mehr. Rest: Tessera-Hotkeys zählen oft doch (P10v3-N1). |
| Harte Grenze: nichts in den Explorer laden | Eingehalten. Neu sind nur lesende Aufrufe im eigenen Prozess (`GetLastInputInfo`, `WindowFromPoint`, `GetForegroundWindow`). |

**Was gut gelungen ist:**

- **P10v2-N3 an der Ursache behoben.** `ActivityWatch` (`desktop_icons/activity.rs`) meldet bei
  anhaltender Bewegung jeden zweiten Look (`REPORT_MS` = 400 ms). Was ein Look gefunden, aber nicht
  gemeldet hat, meldet der nächste (`pending`, `flush`, `:128-133`, `:149-151`). Meldungen liegen
  damit höchstens zwei Ticks auseinander, das Ende kommt höchstens einen Look zu spät, und die
  Verzögerung läuft nie zu früh ab. Die Untergrenze von 1 s und der Schieberegler bleiben.
  - Mein Zufallstest bestätigt das: 200 Fälle × 120 Looks, Ticks 230–300 ms, Bewegung, Tasten,
    Fokus und Hotkeys gemischt.
  - Geprüft wurde dabei: Gefundene Bewegung wird spätestens vom nächsten Look gemeldet, Meldungen
    bei anhaltender Bewegung liegen höchstens 600 ms auseinander, und ohne Eingabe kommt keine
    Meldung.
- **P10v2-N2 als reine, testbare Logik.** Die Entscheidungen stehen jetzt portabel in
  `ActivityWatch`, hinter dem Trait `DesktopProbe`. Der UI-Thread liest nur noch Windows
  (`WinProbe`, `win/ui.rs:662-677`). Damit ist die Testlücke aus Versuch 2 geschlossen
  („Entscheidungslogik nicht als reine Funktion herausgelöst“).
  - `Under::Window` schließt jede Eingabe ohne Bewegung über einem fremden Top-Level-Fenster aus
    (`activity.rs:122-123`).
  - Mein End-to-End-Test: Bei fokussiertem Desktop dreht sich das Mausrad über einem Fenster auf
    dem anderen Monitor ständig. Die Icons blenden trotzdem genau nach 1 s aus.
- **P10v2-N1 für den geprüften Ablauf behoben.** `observe_icons` schaut nicht hin, solange ein
  Versuch aussteht oder die Ansicht fehlt (`manager.rs:1776-1777`). `TaskbarCreated` plant immer
  einen Versuch nach 3 s (`:807`). Das sperrt die Beobachtung, bis der Worker die neue Ansicht kennt.
  - Mein Test fragt den Status wie der Tab alle 2 s ab, quer durch einen Explorer-Neustart. Die neue
    Ansicht erscheint nach 0 ms bis 21 s, mit vier Phasen der Abfragen, mit und ohne Fade (96
    Fälle). Danach sind die Icons immer versteckt, und der Status sagt das.
  - Die eigentliche Aufgabe von `observe_icons` (P10-N3) bleibt erhalten: Schaltet der Nutzer nach
    dem Neustart „Desktopsymbole anzeigen“ ein, gilt das als gezeigt, und ein Toggle versteckt
    wieder (mein Test).
- **P10v2-N4 sauber.** `IconChanges` liest und schreibt das Recovery-Format selbst
  (`common/desktop.rs:26-83`, `true` liest als beides). `IconsRecord` und das JSON-Lesen von Hand in
  der CLI sind weg. `RestoreOutcome::Restored { shown }` macht `IconView::reset` genau
  (`win/icons.rs:173-174`). README, Tab-Texte und CHANGELOG (alle Zeilen ≤ 100) sind nachgezogen.
  Die Statuszeile folgt dem laufenden Tessera, aber mit einer Nebenwirkung (P10v3-N3).
- **Reviewer-Tests übernommen** (`manager/tests_p10a2.rs`). Die Anpassung von
  `bug_a_one_second_delay_fades_out_while_the_mouse_moves_over_the_desktop` weicht nichts auf:
  - Der Originaltest meldete alle 1250 ms. Mit der gewählten Korrektur (die ich in Versuch 2
    selbst vorgeschlagen hatte) kann er nicht grün werden, weil die Garantie jetzt in der
    Plattform liegt, nicht im Manager.
  - Der angepasste Test meldet im schlechtesten Abstand der Plattform plus 16 ms und prüft
    zusätzlich das Ausblenden danach.
  - Dass die Plattform diesen Abstand einhält, prüfen die Tests in `activity.rs`, und zwar mit
    unregelmäßigen Ticks und End-to-End mit `DesktopIcons`.
- **Prüfungen grün:** `cargo fmt --check`, Clippy mit 1.97.0 (Workspace, alle Targets, `-D
  warnings`). Die Tests der fünf betroffenen Crates liefen sechsmal hintereinander ohne einen
  einzigen Fehlschlag.

**Was gefunden wurde:** keine hohen oder mittleren Befunde, drei niedrige.

- **P10v3-N1:** Ein Tessera-Hotkey zählt doch als Aktivität, wenn ein Look zwischen dem Drücken
  der Modifikatortaste und der eigentlichen Taste liegt. Bei 150 ms Vorlauf trifft das 60 % der
  Tastendrücke.
- **P10v3-N2:** `observe_icons` deutet weiterhin die Ansicht, die Explorer gerade hat. Zwei Fälle
  bleiben: die neue Ansicht entsteht vor `TaskbarCreated`, oder Explorer setzt ein Verstecken
  erst nach mehr als 2 s um. Das neue 2-s-Polling des Tabs macht beide wahrscheinlicher.
- **P10v3-N3 (Regression aus N4):** Das 2-s-Polling des Tabs verhindert die Statusprüfung des
  Daemons (4 s). Solange der Tab offen ist, bemerkt die Einstellungsanwendung nicht, dass Tessera
  beendet wurde oder abgestürzt ist.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | **Gut gelöst:** <ul><li>N3 an der Ursache: Meldungen höchstens zwei Ticks auseinander, das Ende höchstens einen Look spät (Zufallstest).</li><li>N2: Eingabe über fremden Fenstern zählt nie (Zufallstest).</li><li>N1: Beobachtung gesperrt, solange ein Versuch aussteht oder die Ansicht fehlt (96 Fälle mit Tab-Polling).</li><li>`reset` setzt `show_posted` nur nach gepostetem Zeigen.</li></ul> **Abzüge:** <ul><li>P10v3-N3: Regression in der Einstellungsanwendung (Daemon-Status bleibt stehen, „Start“ gesperrt).</li><li>P10v3-N2: Die Heuristik bleibt bei anderer Reihenfolge und bei beschäftigtem Explorer falsch und läuft jetzt dauernd.</li><li>P10v3-N1: Hotkeys zählen oft doch.</li><li>Die sichtbare Wirkung unter Windows ist weiter unbelegt (dokumentiert).</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.0 | <ul><li>Alle drei Wünsche erfüllt. „Aktivität über dem Desktop“ entspricht jetzt weitgehend dem Wortlaut: Maus über dem Desktop, oder Eingabe mit dem Cursor auf dem fokussierten Desktop.</li><li>Die Statuszeile folgt Auto-Hide, Hotkeys und `tesserac`.</li><li>Bleibt: Mit einer Vollbild-App auf einem Monitor holt die Maus allein die Icons auf dem anderen nicht zurück (dokumentiert).</li><li>Keep-Awake-Tasten zählen mit dem Cursor auf dem fokussierten Desktop (dokumentiert).</li><li>Hotkeys teilweise (P10v3-N1).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.9 | **Vorhanden:** <ul><li>`ActivityWatch` portabel, 7 Tests: keine Lesezugriffe ohne Eingabe, Eintritt sofort, Eingabe nur über dem Desktop, Hotkeys mit Überlauf des Tick-Zählers, unregelmäßige Ticks, Nachmelden beim Verlassen und Verwerfen beim Stopp, End-to-End mit `DesktopIcons`.</li><li>`view_missing` in der Zustandsmaschine.</li><li>7 übernommene Manager-Tests und ein neuer für „Ansicht erst nach allen Versuchen“.</li><li>`StatusRefresh` des Tabs.</li><li>Die Anpassung des Reviewer-Tests ist sachlich begründet und schwächt die Abdeckung nicht.</li></ul> **Lücken:** <ul><li>Kein Test mit Modifikator vor dem Hotkey (P10v3-N1).</li><li>Keiner mit Ansicht vor `TaskbarCreated` oder spät verstecktem View (P10v3-N2).</li><li>Keiner zum Zusammenspiel von Polling und Status-Ping (P10v3-N3).</li><li>`IconView` und `WinProbe` sind weiter nur unter Windows prüfbar und ohne Test.</li></ul> |
| Performance / geringe Last | 10 % | 9.1 | **Gut:** <ul><li>Der Timer bleibt bei 4 Hz und läuft nur, solange Auto-Hide beobachtet.</li><li>Ohne Eingabe gibt es pro Look genau einen Systemaufruf (Test zählt die Lesezugriffe).</li><li>An den Manager gehen bei Bewegung über dem Desktop jetzt etwa 2 Meldungen/s statt 1, beim Betreten sofort. Jede kostet einen Zeitgeber-Eintrag.</li></ul> **Neu:** <ul><li>Der Tab fragt alle 2 s per IPC und zeichnet dafür neu, nur solange er gezeigt wird und Tessera läuft. Im Daemon kostet das `observe_icons` (meist sofortiger Rücksprung) und JSON. Vernachlässigbar.</li></ul> |
| Codequalität | 10 % | 9.1 | <ul><li>Saubere Trennung: `ActivityWatch` mit `DesktopProbe`, der UI-Thread nur noch als Leser.</li><li>Eine einzige Darstellung von `IconChanges`; `RestoreOutcome::Restored { shown }` statt der Ableitung aus `changes.hidden`.</li><li>`with_desktop_watch` schützt vor Reentranz.</li><li>Clippy 1.97 sauber.</li></ul> **Kleinigkeiten:** <ul><li>Die Hotkey-Heuristik ist zeitbasiert und kennt keine Modifikatoren (P10v3-N1).</li><li>`observe_icons` vergleicht weiterhin nicht mit der Ansicht, die der Worker kennt (Handle/PID), siehe P10v3-N2.</li></ul> |
| Dokumentation | 10 % | 8.9 | **Genau:** <ul><li>`daemon.md` nennt die Regeln für Eingabe ohne Bewegung samt Gegenbeispielen.</li><li>Meldetakt („about twice per second … its end at most one look later“).</li><li>Das Verhalten während eines Neustarts.</li><li>`configuration.md`, Schema, Hilfe im Tab, `settings.md` (Polling), README und CHANGELOG stimmen.</li></ul> **Zu weit:** <ul><li>„Tessera's own hotkeys do not count either“ (`daemon.md:190-191`, `configuration.md:1088`, CHANGELOG) stimmt nur teilweise (P10v3-N1).</li><li>`settings.md:443` „checked every few seconds“ stimmt nicht, solange der Desktop-Icons-Tab offen ist (P10v3-N3).</li></ul> |

**Rechnung:**
0.35 × 8.8 + 0.20 × 9.0 + 0.15 × 8.9 + 0.10 × 9.1 + 0.10 × 9.1 + 0.10 × 8.9
= 3.080 + 1.800 + 1.335 + 0.910 + 0.910 + 0.890 = **8.925 ≈ 8.9**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| **P10v2-N1**: Statusabfrage nach Explorer-Neustart verwirft das Verstecken | **Behoben** für den beschriebenen Ablauf (`TaskbarCreated` vor der neuen Ansicht); Rest siehe P10v3-N2 | <ul><li>`desktop_icons.rs:265`: `found` führt `view_missing`, auch wenn ein anderes Problem (Deckkraft) angezeigt wird.</li><li>`manager.rs:1776-1777`: keine Beobachtung bei `view_missing()` oder ausstehendem `DesktopIconsRetry`. `TaskbarCreated` plant den Versuch nach 3 s immer (`:807`), das deckt das Fenster bis zum ersten Look ab.</li><li>Der Bug-Test aus Versuch 2 ist grün. Neu: `a_status_query_while_the_view_is_still_missing_keeps_the_hiding` (Ansicht erst nach allen zehn Versuchen).</li><li>Mein `ok_the_settings_tab_polling_through_an_explorer_restart_keeps_the_hiding` (96 Fälle) und `ok_icons_the_shell_shows_after_a_restart_are_still_taken_as_shown`.</li><li>Den Vergleich mit Handle/PID der vom Worker bekannten Ansicht (erster Vorschlag aus Versuch 2) gibt es nicht. Deshalb bleibt der umgekehrte Ablauf offen.</li></ul> |
| **P10v2-N2**: Bei fokussiertem Desktop zählt jede Eingabe ohne Mausbewegung | **Weitgehend behoben**; Rest P10v3-N1 | <ul><li>`activity.rs:122-123`: Ohne Bewegung zählt Eingabe nur bei `under != Under::Window`, nicht innerhalb des Hotkey-Fensters und nur bei fokussiertem Desktop.</li><li>`win/ui.rs:632-644`: Jedes Top-Level-Fenster außer dem Desktop ist `Window`, auch Leiste und Taskleiste.</li><li>Tests `input_without_movement_counts_only_with_the_cursor_on_the_focused_desktop` und `tesseras_hotkeys_are_no_activity`.</li><li>Meine Tests `ok_input_over_another_window_never_counts` (100 × 100 zufällige Eingaben) und `ok_the_wheel_over_another_monitor_lets_the_icons_fade`.</li><li>Keep-Awake: zählt nur noch mit dem Cursor auf dem fokussierten Desktop; dokumentiert und vertretbar.</li></ul> |
| **P10v2-N3**: Flackern bei 1 s Verzögerung | **Behoben** | <ul><li>`activity.rs:28-32`: Looks alle 250 ms, Meldungen ab 400 ms.</li><li>`:128-133` und `:149-151`: Nicht gemeldete Aktivität meldet der nächste Look.</li><li>Tests: `continuing_activity_is_reported_often_enough_and_the_end_at_most_one_look_late` (unregelmäßige Ticks), `the_smallest_delay_holds_the_icons_while_the_mouse_moves_over_the_desktop` (End-to-End), der angepasste Manager-Test.</li><li>Mein Zufallstest `ok_random_looks_report_in_time` (24 000 Looks).</li><li>Voraussetzung: Der 250-ms-Timer tickt unter Windows ungefähr regelmäßig. Ein `WM_TIMER`, der wegen eines beschäftigten UI-Threads mehr als etwa 0.9 s ausbleibt, ließe die Icons wieder ausblenden. Plausibel selten, nicht gemessen.</li></ul> |
| **P10v2-N4**: Kleinigkeiten | **Behoben**; Nebenwirkung P10v3-N3 | <ul><li>README `:39-42` und Intro des Tabs (`ui/desktop_icons.rs:101`).</li><li>CHANGELOG umbrochen (keine Zeile > 100).</li><li>`IconChanges` mit Serde (`common/desktop.rs:26-83`), `recovery.rs:50` und CLI `main.rs:423-425` nutzen sie. Die alten Formate lesen weiter (Tests in `recovery.rs` und CLI).</li><li>`IconView::reset` (`win/icons.rs:173-174`) mit `Restored { shown: true }`.</li><li>Statuszeile: `StatusRefresh` fragt beim Zeigen, nach Speichern und Knöpfen sofort, sonst alle 2 s, höchstens eine Frage zugleich (Test). Das hält aber die Statusprüfung des Daemons an (P10v3-N3).</li></ul> |
| **P10-M1** (aus Versuch 1): Testmatrix der Deckkraft | **Offen** (vor dem Release) | Unverändert; die Doku sagt es ehrlich. |

## Neue Befunde

### P10v3-N1 (Niedrig, BESTÄTIGT in der Logik): Ein Modifikator vor dem Hotkey zählt als Aktivität

- **Ursache:**
  - `ActivityWatch::hotkey` (`activity.rs:102-108`) merkt sich beim `WM_HOTKEY` die Zeit der
    letzten Eingabe (`win/ui.rs:830-833`). `hotkey_keys` (`activity.rs:137-146`) nimmt Eingabe ab
    diesem Zeitpunkt bis 1 s danach aus.
  - Die Modifikatortaste (Alt, Win, Strg) wird aber **vor** der Taste gedrückt. Liegt ein Look
    dazwischen, sieht er Eingabe ohne Bewegung. Ist dabei der Desktop fokussiert und steht der
    Cursor auf ihm (ein leerer Arbeitsbereich), meldet er Aktivität, bevor der Hotkey bekannt ist.
- **Folge:** Auf einem leeren Arbeitsbereich mit ausgeblendeten Icons blenden viele Hotkeys (App
  starten, Layout umschalten, `toggle-pause` …) die Icons kurz ein, entgegen der Doku.
  - Ein Look kommt alle 250 ms. Bei einem Vorlauf von L ms trifft das etwa L/250 der Drücke:
    bei 50 ms 20 %, bei 150 ms 60 %.
  - Ein Arbeitsbereichswechsel auf einen leeren Bereich zählt ohnehin (der Desktop bekommt den
    Fokus); das ist gewollt.
- **Bestätigt:** `bug_a_modifier_pressed_before_a_hotkey_counts_as_activity`. Alt 150 ms vor der
  Taste, Looks in 25 Phasen: 15 von 25 Drücken melden Aktivität.
- **Doku:** `daemon.md:190-191` („Tessera's own hotkeys do not count either“),
  `configuration.md:1088` und `CHANGELOG.md:53` („not Tessera's hotkeys“) sagen mehr, als die
  Heuristik leistet.
- **Korrektur (Vorschlag):**
  - Eingabe ohne Bewegung erst einen Look später melden, und nur, wenn bis dahin kein `WM_HOTKEY`
    kam. Kostet höchstens 250 ms beim Tippen auf dem Desktop.
  - Oder beim Look gedrückte Modifikatoren (`GetAsyncKeyState` für Alt, Strg, Win) als „vielleicht
    ein Hotkey“ werten und erst beim nächsten Look entscheiden.
  - Alternativ die Doku auf „mostly“ abschwächen.

### P10v3-N2 (Niedrig, BESTÄTIGT im Modell): `observe_icons` deutet weiterhin den aktuellen View, und das Polling des Tabs macht Fehldeutungen wahrscheinlich

- **Ursache:**
  - `observe_icons` (`manager.rs:1771-1788`) liest mit `desktop_icons_look` die Ansicht, die
    `find_icon_view` *jetzt* findet (`win/icons.rs:121-125`). Ist sie sichtbar, gilt das zwei
    Sekunden nach dem Verstecken als „vom Nutzer per Windows-Einstellung gezeigt“.
  - Die Korrektur von P10v2-N1 sperrt das nur, solange ein Versuch aussteht oder der Worker die
    Ansicht als fehlend gemeldet hat.
  - Die Statuszeile des Tabs fragt jetzt alle 2 s (`ui/desktop_icons.rs:22`, `ui/mod.rs:452-460`).
    Damit läuft die Heuristik ständig, solange der Tab offen ist, statt nur bei einer bewussten
    Abfrage.
- **Fall a, die Ansicht vor `TaskbarCreated` (vermutet):**
  - Erzeugt der neu gestartete Explorer seine (sichtbare) Ansicht, bevor Tessera `TaskbarCreated`
    verarbeitet hat, steht kein Versuch aus, und der Worker hat nichts gemeldet.
  - Eine Abfrage in diesem Moment verwirft das Verstecken. Das anschließende `TaskbarCreated`
    blendet die neue Ansicht von „normal“ zum jetzt sichtbaren Ziel. Die Icons bleiben sichtbar,
    obwohl `hidden = true` gilt.
  - Ob Explorer diese Reihenfolge je hat, ist nicht bekannt (unter Windows nicht ausprobiert).
- **Fall b, Explorer beschäftigt:**
  - Tessera versteckt die Icons, Explorer bearbeitet das gepostete `SW_HIDE` aber erst nach mehr
    als 2 s. Bei einem Fade kann auch der Worker auf `responds` warten.
  - Eine Abfrage in dieser Zeit sieht die Ansicht noch sichtbar und nimmt sie als gezeigt.
  - Danach versteckt Explorer die Icons doch, Tessera hält sie für gezeigt. Statuszeile und Toggle
    passen nicht mehr (zweimal drücken). Die nächste Anzeigeänderung oder ein `TaskbarCreated`
    zeigt sie wieder.
- **Bestätigt im Fake-Modell:**
  - `bug_a_status_query_before_taskbar_created_drops_the_hiding`: Danach gilt `hidden: false`, und
    die neue Ansicht bleibt sichtbar.
  - `bug_the_status_polling_takes_a_late_hide_for_icons_the_shell_showed`: Explorer ist 3 s
    beschäftigt, der Tab fragt alle 2 s. Danach meldet der Status `hidden: false, visible: true`,
    die Icons sind aber versteckt.
- **Korrektur (Vorschlag):**
  - Der erste Vorschlag aus Versuch 2: Der Worker veröffentlicht Handle und PID der Ansicht, die er
    kennt, und dazu, ob er sein Verstecken schon wirksam gesehen hat (`WS_VISIBLE` aus bei einem
    späteren Look). `observe_icons` beobachtet nur, wenn die gefundene Ansicht diese ist und das
    Verstecken bestätigt war.
  - Einfacher: Die periodischen Abfragen des Tabs lösen `observe_icons` nicht aus. Nur Befehle,
    `tesserac desktop-icons` und das erste Zeigen des Tabs tun es.

### P10v3-N3 (Niedrig, BESTÄTIGT): Das Polling des Tabs hält die Statusprüfung des Daemons an

- **Ursache:** Der Daemon-Thread des Workers prüft nur dann, ob Tessera läuft, wenn
  `PING_INTERVAL` = 4 s lang kein Auftrag kam: `recv_timeout(interval)` beginnt mit jedem Auftrag
  neu (`settings/src/worker.rs:32`, `:296-309`). Der Tab schickt alle 2 s `DesktopIconsStatus`.
  Solange er gezeigt wird, läuft der Ping also nie.
- **Folge:** Wird Tessera beendet, während der Tab offen ist, bemerkt die Einstellungsanwendung es
  nicht. Das gilt für Beenden über das Tray-Menü, `tesserac stop` und einen Absturz, nicht für den
  eigenen Stop-Knopf, der selbst pingt.
  - Die Kopfzeile zeigt weiter „running“. **Start** bleibt gesperrt, **Stop** aktiv.
  - Die Knöpfe des Tabs bleiben aktiv und scheitern mit „Tessera is not running“. Die Statuszeile
    sagt „Status unknown: Tessera is not running“.
  - Speichern versucht `reload-configuration` und meldet einen Fehler.
  - Der Tab fragt weiter alle 2 s einen Daemon, den es nicht mehr gibt. Erst wenn man Tab oder
    Seite wechselt, kommt der Ping nach 4 s wieder.
  - `settings.md:443` („checked every few seconds“) stimmt dann nicht.
- **Bestätigt:** `bug_jobs_more_often_than_the_ping_interval_stop_the_status_checks`. Mit der
  skalierten Schleife (Ping-Intervall 400 ms, ein Auftrag ohne IPC alle 200 ms) gibt es in 3 s
  keine einzige Statusprüfung. Ohne Aufträge kommt sie (`ok_an_idle_worker_checks_the_status`).
- **Korrektur (Vorschlag):**
  - Den Ping nach Frist statt nach Leerlauf auslösen: Zeit des letzten Pings merken, und
    `recv_timeout` nur bis zur nächsten Frist warten lassen.
  - Zusätzlich jeden `NotRunning`/`Timeout`-Fehler eines IPC-Auftrags als
    `Event::Status(NotRunning/Unreachable)` melden.

## Priorisierte Korrekturliste

1. **P10v3-N3:** Status-Ping nach Frist statt nach Leerlauf. Fehler eines IPC-Auftrags als
   Statusänderung melden. Den Bug-Test übernehmen.
2. **P10v3-N2:** `observe_icons` nur gegen die vom Worker bekannte Ansicht mit bestätigtem
   Verstecken, oder nicht bei den periodischen Abfragen des Tabs. Beide Bug-Tests übernehmen.
3. **P10v3-N1:** Eingabe ohne Bewegung einen Look zurückhalten (oder Modifikatoren prüfen), oder die
   Doku abschwächen. Den Bug-Test übernehmen.
4. **Vor dem Release (aus P10-M1):** die Testmatrix auf echten Systemen (10, 11 23H2, 11 24H2;
   mit und ohne Live-Wallpaper; Klick, Drag & Drop, Auswahl, Umbenennen). Dazu am echten System:
   die Tick-Abstände des 250-ms-Timers und die Reihenfolge von `TaskbarCreated` und neuer Ansicht
   beim Explorer-Start.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only dev` von `ae0664b` auf `15dbd4c`. Eigenes `target` im
  Worktree, `CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=4`.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber. Das Ziel ist
    `x86_64-pc-windows-msvc`, der Windows-Code ist also abgedeckt. Ein Linux-Ziel ist auf dem
    Rechner nicht installiert; die Nicht-Windows-Pfade prüft die CI.
  - Mit meinen eingehängten Testmodulen: `cargo +1.97.0 clippy -p tessera-daemon -p
    tessera-settings --all-targets -- -D warnings` sauber, `rustfmt` ohne Abweichung in den
    Testdateien.
- **Tests** (Toolchain 1.97.0, `PROPTEST_CASES=300`):
  `cargo test -p tessera-config -p tessera-common -p tessera-daemon -p tessera-cli -p tessera-settings -- --skip autostart::tests::registry`.
  - Grün: config 198 + 4 + 6 + 13 + 19 (3 ignoriert) + 4 + 19 + 3 + 26; common 21 (4
    Registry-Tests ausgelassen); daemon 189 (2 ignoriert) + 11 + 6; cli 21 + 16 + 5 + 4; settings
    162 + 7 + 23 + 18 + 3 + 4.
  - Die Bless-Tests für Schema, `commands.md` und `cli.md` sind grün.
- **Wackelige Tests:** Derselbe Lauf wiederholt, insgesamt sechs Läufe nacheinander: kein einziger
  Fehlschlag. Den einmal beobachteten, nicht reproduzierbaren Fehlschlag konnte ich nicht
  nachstellen; ein wackeliger Test ist damit nicht belegt. Nachtrag der koordinierenden Session:
  Er war ein Wettlauf um die Registry in den Autostart-Tests (P6v6-N1, inzwischen behoben). Diese
  Tests hatte ich ausgelassen; Phase 10 ist nicht betroffen.
  - Zeitabhängig und damit Kandidaten unter Last sind die Tests mit echtem Warten: die
    Einstellungs-Regressionstests (≈ 30 s), der Worker mit `PING_INTERVAL` und die Manager-Tests
    mit `writer.flush(10 s)`.
- **Eigene Tests**, vorübergehend eingehängt als `crates/daemon/src/manager/review_p10a3.rs` und
  `crates/settings/src/worker/review_p10a3.rs`:
  - 7 `ok_*` grün:
    - Zufallstest des Meldetakts (24 000 Looks);
    - Eingabe über fremden Fenstern zählt nie (10 000 Eingaben);
    - Mausrad über anderem Monitor: Ausblenden nach genau der Verzögerung;
    - Tippen nach Ablauf des Hotkey-Fensters zählt, auch nach Stop und Start;
    - Tab-Polling quer durch Explorer-Neustarts (96 Fälle);
    - `observe_icons` nach einem Neustart weiter wirksam;
    - der Worker prüft im Leerlauf den Status.
  - 4 `bug_*` rot wie erwartet: P10v3-N1, zweimal P10v3-N2, P10v3-N3.
- **Code-Lektüre:**
  - der vollständige Diff von `585a4e4`;
  - `desktop_icons/activity.rs`, `desktop_icons.rs`, `win/icons.rs`, `common/desktop.rs`;
  - aus `win/ui.rs` der Timer, `WinProbe`, `under_point`, `WM_HOTKEY`, `TaskbarCreated` und
    `force_foreground` (injizierte Eingabe);
  - im Manager `ShellRestarted`, `DesktopIconsRetry`, `on_icons_report`, `observe_icons`,
    `drive_icons`, Neustart nach internem Fehler;
  - `recovery.rs` und CLI;
  - in der Einstellungsanwendung `StatusRefresh`, `icons_tick`, die Ereignisbehandlung, Worker
    (`run`, `handle`) und IPC-Adapter;
  - die Doku in `daemon.md`, `configuration.md`, `settings.md`, README, CHANGELOG und Schema;
  - die übernommenen Reviewer-Tests im Vergleich mit `review-tests/phase-10-attempt-2.rs`.
- **Hinweis zu den Pipes:** Auf dem Rechner läuft die installierte Tessera-Version produktiv. Die
  oben genannten lesenden Verbindungen (`Ping` an `\\.\pipe\tessera-*`, Paketliste von
  `tessera-fx`) kamen aus den Test-Suites, bevor die Vorgabe bekannt war, sich nicht mit diesen
  Pipes zu verbinden. Befehle, die etwas ändern, gingen nicht dorthin. Die Settings-Testdatei
  dieses Reviews pingt den Daemon der Sitzung, wenn die Statusprüfung stattfindet. Sie darf auf
  einem Rechner mit laufendem Tessera nicht ausgeführt werden; dasselbe gilt für
  `cargo test -p tessera-settings`.
- **Aufräumen:** Die temporären Testmodule und die Einhänge-Zeilen sind entfernt. `manager.rs` und
  `worker.rs` sind zurückgesetzt, der Produktcode ist unverändert. `git status` zeigt nur
  `review-tests/` und diesen Bericht.

## Was offen bleibt

- **Nur am echten System prüfbar, nicht ausgeführt** (Arbeitsrechner des Auftraggebers; kein
  Start von Tessera, kein Verstecken oder Ändern der Icons, kein Explorer-Neustart):
  - die sichtbare Wirkung der Deckkraft (Testmatrix aus P10-M1);
  - `GetLastInputInfo` mit echter Eingabe, Keep-Awake-Werkzeugen und Hotkeys;
  - die tatsächlichen Tick-Abstände des 250-ms-Timers unter Last (Voraussetzung von N3);
  - die Reihenfolge von `TaskbarCreated` und neuer Ansicht beim Explorer-Start (P10v3-N2, Fall a);
  - die Bearbeitungszeit von `SW_HIDE` durch einen beschäftigten Explorer (Fall b).
- **Die Einstellungsanwendung habe ich nur gelesen und getestet, nicht bedient.** Die Wirkung von
  P10v3-N3 auf die Kopfzeile folgt aus dem Code (`status_badge`, `ui/mod.rs:166-181` und
  `:747-754`).
- **Aus Versuch 2 übernommen:** Mit einer Vollbild-App auf einem Monitor holt die Maus allein die
  Icons auf dem anderen nicht zurück (dokumentiert).

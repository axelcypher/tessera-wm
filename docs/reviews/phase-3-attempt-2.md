# Review Phase 3 – Windows-Daemon (Versuch 2)
**Note: 8.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Der Daemon hat seit Versuch 1 einen großen Schritt gemacht. Alle drei hohen und alle fünf mittleren Befunde sind behoben, die niedrigen bis auf einen Rest ebenfalls:
- Die Konsole wird nur noch im Foreground-Modus angehängt.
- Alles, was Nachrichten an fremde Fenster sendet, läuft auf einem eigenen Style-Worker.
- Crash-Recovery und Session-Restore prüfen die Identität der Fenster (Handle, EXE, PID, Prozess-Startzeit).
- MFF verwendet die Zielgeometrie, Rahmen-Offsets werden nicht mehr an maximierten Fenstern gemessen.
- Bei Panic-Recovery werden Transparenz, Rahmen und Titelleisten zurückgesetzt.
- Ein toter Manager-Thread beendet den Prozess (`QuitOnDrop`), und Ping läuft über den Manager.
- Gecloakte Fenster werden „geparkt“.

Neu sind eine asynchrone Desktop-Simulation mit Property-Test (`manager/sim.rs`), ein Windows-CI-Runner und eine vollständige Nutzer- und Betriebsdoku (`docs/daemon.md`). Clippy (`--workspace --all-targets -D warnings`) ist sauber. `cargo test -p tessera-daemon` ist grün: 80 Tests bestanden, 1 ignoriert (Benchmark).

Für „enterprise-grade“ reicht es knapp noch nicht. Gezielte Tests (14 eigene, davon 12 rot) und die Win32-Analyse zeigen **0 hohe, 4 mittlere und 7 niedrige Befunde**:
- **M1:** Bei ausgeschalteten Animationen (Standard) setzt der verzögerte Fix-up nach einem Monitorwechsel das Fenster auf eine veraltete Position zurück. Auslöser ist schon eine gehaltene `move`-Taste über die Monitorgrenze. Das Fenster liegt danach über seinem Nachbarn.
- **M2:** Der Executor vergisst Fenster nicht, die der Kern im Minimize-Modus freigegeben hat. Die dokumentierte Wiederherstellung („when the application shows it again Tessera restores it“) bleibt deshalb aus, und spätere Restore/Unmaximize-Aufträge werden verschluckt.
- **M3:** Ein sauberer Stopp wartet nicht auf den Style-Worker. Steht dort ein langsames oder hängendes Fenster an, gehen die Rücksetzungen für Titelleisten und Transparenz anderer Fenster beim Prozessende verloren. Titelleisten fallen dabei auch aus der Recovery-Liste.
- **M4:** Der eigene Property-Test ist auf HEAD bei 5000 Fällen nicht grün (Minimize-Modus). Ein Fenster, das beim Uncloak schon von seiner Anwendung versteckt wurde, wird angezeigt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.1 | Alle Befunde aus Versuch 1 mit hoher und mittlerer Schwere sind behoben, mit Regressionstests. Hängesicherheit, Identitätsprüfung und Stopp-Signal sind sauber gelöst. Dagegen stehen 4 neue mittlere Fehler: M1 tritt in der Standardkonfiguration bei einer normalen Tastenbedienung auf, M2 bricht eine dokumentierte Zusage im Minimize-Modus, M3 bricht die Zusage „nach einem Stopp bleibt nichts verändert“ genau im Fall hängender Fenster, M4 zeigt ein Fenster, das seine Anwendung versteckt hat. Dazu kommen 7 niedrige Fehler. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.6 | Neu: anwendungsspezifische Hotkeys mit Pass-through (whkd), Tastenwiederholung, Titelleisten entfernen, Vollbild-Erkennung, virtuelle Desktops (Parken), unelevierte Starts aus einem elevierten Daemon. Es fehlt weiterhin der Hiding-Modus **Cloak** (komorebi-Default). Die Begründung (undokumentierte COM-Schnittstellen) ist nachvollziehbar und dokumentiert. Pass-through funktioniert in Oneshot-Modi nicht (N4). |
| Testqualität & Abdeckung | 15 % | 8.3 | Stark verbessert: 80 Tests, darunter eine asynchrone Simulation mit Executor-Spiegel, Echo-Events, beiden Hiding-Modi, Crashes und Reboots, präzisen Orakeln und einer Regressionstabelle. CI mit Windows-Runner (Clippy, Tests, Smoke-Test), nächtlich 25 000 Fälle. Abzüge: Der Property-Test ist auf HEAD nicht stabil grün (M4). Der Spiegel bildet Mover-Fix-ups, `targets`, Titelleisten und die Asynchronität des Style-Workers nicht ab; die Anwendung zeigt Fenster in der Simulation immer mit Restore. Gerade dort liegen M1–M3. Der echte Executor hat nur Unit-Tests für Offsets und Interpolation, keinen Integrationstest mit echten (auch hängenden) Fenstern. |
| Performance / geringe Last | 10 % | 8.8 | Ereignisgetrieben. Nur noch ein Wartungstimer pro Minute; Companion-Ende kommt als Ereignis. Dateien schreibt ein eigener Thread, WS_EX_LAYERED wird nur einmal gesetzt. Abzüge: Jede Titeländerung, jedes Show- und Foreground-Ereignis *jedes* Top-Level-Fensters sammelt die volle Fensterinfo (rund 15 Win32-Aufrufe, alle 5 s pro Prozess auch `OpenProcess` und mehr). `GetFileVersionInfoW` liest beim Hotkey auf dem Manager-Thread von der Platte (N6). |
| Codequalität | 10 % | 8.6 | Klare Module, strikte Lints, gute SAFETY-Kommentare, RAII. Worker und Mover sind sauber abgegrenzt. Abzüge: Der Executor-Zustand liegt in 8 Maps, die nur ad hoc bereinigt werden (Ursache von M2). Die Executor-Logik ist in `sim.rs` von Hand dupliziert („keep the two in sync“). Fehler beim Schreiben werden nur geloggt (N2). |
| Dokumentation | 10 % | 8.5 | `docs/daemon.md` deckt jetzt Start/Stopp, Hiding-Modi, Crash-Recovery, Elevation, DPI, virtuelle Desktops, Dateien, Ressourcen, Troubleshooting und Grenzen ab. Die Doku in Modulen und Crates ist sehr gut. Mehrere Aussagen sind nachweislich falsch oder zu stark: daemon.md:66-68 (M2), :55-56 und :102-103 (M3), :79-81 (N3), :193-196 (N7). |

Rechnung: 0.35·8.1 + 0.20·8.6 + 0.15·8.3 + 0.10·8.8 + 0.10·8.6 + 0.10·8.5
= 2.835 + 1.720 + 1.245 + 0.880 + 0.860 + 0.850 = **8.390 ≈ 8.4**

## Ausgeführte Prüfungen
- **Arbeitskopie:** Worktree `agent-a53309ebea3564cdc`, per Fast-Forward auf **HEAD b7720c3** gebracht. Der Entwurf meines unterbrochenen Vorgängers bezog sich auf 932dd98.
  - `crates/daemon` ist zwischen beiden Commits unverändert.
  - Der Kern hat sich mit 5afeca9 geändert (Phase-1-Fixes, u. a. Parken).
- `cargo clippy --workspace --all-targets -- -D warnings` → sauber.
- `cargo test -p tessera-daemon` → **80 passed, 1 ignored**. Darunter sind alle `review3_*`-Regressionstests aus Versuch 1; sie prüfen jetzt das korrigierte Verhalten.
- **Property-Tests** `random_desktop_sessions_{hide,minimize}` mit `PROPTEST_CASES=5000`, zwei Läufe (je rund 1 min CPU):
  - Lauf 1: Hide grün. Minimize **rot nach 4335 erfolgreichen Fällen**, „foreign window shown“; minimale Eingabe siehe M4.
  - Lauf 2: beide grün.
  - Insgesamt also 1 Fehlschlag in 20 000 Fällen.
- **14 eigene Tests** in `review-tests/phase-3-attempt-2.rs`. Sie werden vorübergehend per `#[path]` als Modul in `manager.rs` eingebunden; danach wurde die Produktdatei wiederhergestellt (`git status` sauber).
  - Der Fake `Desk` spiegelt die Teile von `WinPlatform`, auf die es ankommt: `hidden`, `deferred_unmaximize`, `deferred_restore`, `targets`, `forget_window` und die Hiding-Modi.
  - Clippy mit eingebundenen Tests ist sauber.
  - **rot (Fehler):**
    - `review_p3v2_fixup_after_cross_monitor_move_reverts_a_later_position_bug` (M1)
    - `review_p3v2_held_move_key_across_monitors_is_reverted_by_the_fixup_bug` (M1)
    - `review_p3v2_window_shown_again_by_its_application_stays_minimized_bug` (M2)
    - `review_p3v2_released_window_is_not_forgotten_by_the_executor_bug` (M2)
    - `review_p3v2_reused_handle_stays_maximized_bug` (M2)
    - `review_p3v2_uncloaked_window_hidden_by_its_application_is_shown_bug` (M4)
    - `review_p3v2_manage_adopts_a_minimized_window_bug` (N1)
    - `review_p3v2_window_minimized_by_the_user_is_restored_at_stop_bug` (N1)
    - `review_p3v2_window_hidden_by_its_application_is_shown_bug` (N1)
    - `review_p3v2_failed_recovery_write_is_not_retried_bug` (N2)
    - `review_p3v2_mouse_follows_focus_targets_stale_frame_of_dragged_floating_window_bug` (N3)
    - `review_p3v2_pass_through_in_a_oneshot_mode_bug` (N4)
  - **grün (Belege):**
    - `review_p3v2_window_hidden_on_another_virtual_desktop_stays_hidden`: Ohne den Wettlauf aus M4 bleibt das Fenster versteckt. Damit ist M4 auf das Zeitfenster eingegrenzt.
    - `review_p3v2_unrelated_notifications_query_the_window`: Je ein `window_info` für NameChanged, Shown und Foreground eines nie verwalteten Fensters (N7).
- **Manuelle Prüfung des `cfg(windows)`-Codes:**
  - `win/platform.rs`, `worker.rs`, `mover.rs`, `ui.rs`, `mod.rs`, `info.rs`, `tray.rs`, `border.rs` (DPI).
  - Dazu `main.rs`, `ipc.rs`, `store.rs`, `recovery.rs` und der Ablauf beim Stopp und Prozessende.
  - Die Simulation (`sim.rs`): Modellumfang, Orakel, akzeptierte Grenzen.
  - Die CI-Workflows (`ci.yml`, `nightly.yml`).

## Status der Befunde aus Versuch 1
| Befund | Status | Beleg |
|---|---|---|
| H1 Konsole des Terminals | **behoben** | `main.rs:37-52` (Anhängen nur bei Parse-Fehlern oder `--foreground`), `win/mod.rs:212-221` (Ctrl-Handler nur im Foreground-Modus), `common/src/process.rs:49` (`CREATE_NEW_CONSOLE` für Konsolenprogramme). |
| H2 Synchrones `SetWindowLongPtrW` | **behoben** | `win/worker.rs` (eigener Thread für Stil- und Placement-Änderungen), `platform.rs:398-400`. WS_EX_LAYERED wird nur einmal gesetzt (`worker.rs:81-83`, `:126-135`). Rest: Der Worker wird beim Stopp nicht geleert (M3). |
| H3 Nackte HWNDs | **behoben** | `recovery.rs` (Identität pro Eintrag), `manager.rs:280-305` und `:386-418`. Grün: `review3_reboot_reused_handle_*`, `review3_stale_crash_recovery_list_shows_unrelated_window`, `reused_handles_from_a_crashed_instance_are_left_alone`. |
| M1 MFF mit alter Geometrie | **behoben** (Rest: N3) | `platform.rs:153-155`, `:235`, `:393` (`targets`). |
| M2 Messung an maximierten Fenstern | **behoben** | `platform.rs:216-225` (`IsZoomed`/`IsIconic`/sichtbar), `:246-250` (Fix-up, wenn die Ränder unbekannt sind). |
| M3 Transparenz nach Panic/Absturz | **behoben** | `manager.rs:465-490` (`restore_desktop` auch bei Panic), `:280-288` plus `worker.rs:149-170` (`reset_alpha`). Grün: `panic_recovery_resets_decorations_of_the_old_state_machine`, `transparency_left_by_a_crashed_instance_is_reset`. |
| M4 Zombie-Prozess | **behoben** | `win/mod.rs:111-118`, `:227-241` (`QuitOnDrop`, `catch_unwind`); `ipc.rs:19-35` (Ping über den Manager); `manager.rs:548-556`. |
| M5 Cloak ignoriert | **behoben** (Rest: M4) | `info.rs:127` (`cloaked` über `DWMWA_CLOAKED`), Parken im Kern. Grün: `review3_cloaked_window_keeps_its_tile`, `sim_stale_cloak_notification_is_not_the_echo_of_tesseras_hide`. |
| N1 Hotkey-Spam | **behoben** | `manager.rs:823-843`. Grün: `hotkey_conflicts_are_reported_once`. |
| N2 Maps im Executor | **teilweise** | `forget_window` (`platform.rs:702-715`) wird nur für verwaltete oder getrackte Fenster aufgerufen (`manager.rs:740-742`), siehe M2. |
| N3 Aufgeschobene Positionen ohne DPI-Fix-up | **behoben** | `platform.rs:238-239`, `:326-334`. |
| N4 `restore()` mit `IsWindowVisible` | **behoben** | `platform.rs:376` prüft den eigenen `hidden`-Satz. |
| N5 `FocusDesktop` ohne Lock-Workaround | **behoben** | `platform.rs:599-608` (`force_foreground`). |
| N6 Tray bei Elevation | **behoben** | `ui.rs:234-237` (`ChangeWindowMessageFilterEx`). |
| N7 Periodische Wakeups | **behoben** | `manager.rs:46` (1/min), `platform.rs:481-509` (Prozessende als Ereignis); dokumentiert in daemon.md:191-193. |
| N8 `fsync` auf dem Manager-Thread | **behoben** | `store.rs:77-166` (Writer-Thread); die Recovery-Liste wird ohne `fsync` geschrieben. |
| N9 `GetMessageW == -1` | **behoben** | `ui.rs:272-280`. |
| N10 Keine Tastenwiederholung | **behoben** | `hotkeys.rs:26-28`, `ui.rs:411-418`. |
| N11 Stopp verzögert | **behoben** | `manager.rs:498-501`, `:529-533` (Stopp-Signal überholt die Queue), `ui.rs:744-759`. |
| N12 Rahmenbreite bei DPI-unaware Fenstern | **behoben** | `border.rs:63-70`, `:206-209` (Monitor-DPI). |
| N13 Reentranz-Updates verloren | **behoben** (Tray) | `ui.rs:769-786` (Retry-Timer). Andere `try_borrow`-Fehlschläge (Rahmen, Stackbar) verwerfen weiterhin still; unkritisch. |
| N14 Tray-Icon Maske/Alpha | **behoben** | `tray.rs:65-68` (Nullmaske), `icon.rs:44` (Straight Alpha, getestet). |
| N15 Falsche Doku-Aussagen | **behoben** | Alle fünf Stellen korrigiert. Es gibt neue falsche Aussagen, siehe Dokumentation. |
| N16 DPI-Wechsel ohne Taskleiste | **behoben** | `ui.rs:711-721` (`WM_SETTINGCHANGE`, `WM_DPICHANGED`). |
| N17 `focus()` pollt mit `sleep` | **behoben** | `platform.rs:384-396` (kein Warten mehr). |

## Stärken
- **Hängesicherheit konsequent:** Stil- und Placement-Änderungen laufen auf dem Style-Worker, Positionen asynchron, Animationen und Fix-ups im Mover. Kein `sleep` auf dem Manager-Thread. Die Moduldoku in `platform.rs:1-8` stimmt jetzt.
- **Recovery mit Identität:**
  - Jeder Eintrag speichert Handle, EXE, PID und Prozess-Startzeit sowie die Art des Versteckens.
  - Einträge werden vor dem Verstecken geschrieben. Der Spiegel für den Panic-Hook kennt die Art des Versteckens.
  - Transparenz und Titelleisten sind abgedeckt.
  - Eine veraltete Session überschreibt die neuere Recovery-Datei nicht.
- **Lebenszyklus:**
  - `QuitOnDrop` und `catch_unwind` um den ganzen Manager-Thread.
  - Ping läuft über den Manager.
  - Das Stopp-Signal überholt die Queue (Abmelden, Ctrl-Events).
  - `shutdown` ist gegen Panics geschützt.
- **Simulation:** Die Simulation in `sim.rs` modelliert Asynchronität, Echos, Handle-Wiederverwendung, Crashes mit verlorenen Schreibvorgängen, Reboots, Reloads mit Moduswechsel und Monitor-Hot-Plug. Die akzeptierten Grenzen sind präzise begründet. Die Regressionstabelle hat mehrere echte Daemon-Fehler gefunden und behoben (Commit ed9f770).
- **Sicherheit:** Ein elevierter Daemon startet `exec`, Bar, FX und Settings unelevated. Privilegierte IPC-Befehle unelevierter Clients werden abgewiesen.
- **Doku:** `docs/daemon.md` ist eine gute Betriebsdoku mit Troubleshooting und ehrlichen Grenzen.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**M1 – Der Fix-up eines Monitorwechsels setzt eine spätere Position zurück (Animationen aus = Standard)**
- **Fundstellen:**
  - `crates/daemon/src/win/platform.rs:267-277`: `MoveCmd::Cancel` nur bei `animation.enabled`; Z. 276 plant den Fix-up mit dem Rahmen *dieses* Moves.
  - `win/mover.rs:140-148`: Ein anstehender Fix-up wird nur durch `Animate`/`Cancel` bzw. einen neuen Fix-up ersetzt.
  - `mover.rs:159-175`: Der fällige Fix-up setzt den alten Rahmen.
  - Default `enabled: false` in `crates/core/src/settings.rs:343-346`.
  - `move` wiederholt sich bei gehaltener Taste (`hotkeys.rs:26-28`, `core/src/command.rs:846-861`).
- **BESTÄTIGT:**
  - `review_p3v2_held_move_key_across_monitors_is_reverted_by_the_fixup_bug`: Drei `move right` im Abstand von 33 ms erzeugen `Position{x=1936, cross_monitor:true}` (t=1000) und `Position{x=2888}` (t=1033). Der Fix-up bei t=1150 setzt das Fenster auf x=1936 zurück, also über das Nachbarfenster.
  - `review_p3v2_fixup_after_cross_monitor_move_reverts_a_later_position_bug`: dasselbe mit `move-to-monitor` und einem 60 ms später geöffneten Fenster.
- **Szenario:**
  1. Der Nutzer hält Mod+Shift+→. Das Fenster wechselt auf den rechten Monitor, die nächste Wiederholung schiebt es dort eine Kachel weiter.
  2. 150 ms nach dem Wechsel führt der Mover den Fix-up aus und setzt das Fenster auf die erste Kachel zurück.
  3. Folge: Zwei Fenster überlappen, eine Kachel ist leer. Der Kern hält die Position für korrekt, weil Bewegungen nicht gemeldet werden. Der Zustand bleibt bis zur nächsten Neuanordnung.
  4. Ebenso nach `move-to-monitor`, wenn innerhalb von 150 ms ein Fenster auf dem Zielmonitor öffnet oder schließt.
- **Fix:**
  - Bei jedem `position()` (und in `forget_window`) unabhängig von den Animationen einen anstehenden Fix-up verwerfen bzw. durch den neuen Rahmen ersetzen.
  - Alternativ `MoveCmd::Cancel` immer senden.

**M2 – Der Executor vergisst Fenster nicht, die der Kern im Minimize-Modus freigegeben hat**
- **Fundstellen:**
  - `crates/daemon/src/win/platform.rs:157`: Der Satz `hidden` wird nur in `show()` (Z. 296) und `forget_window()` (Z. 702-715) bereinigt.
  - `manager.rs:694-700`: Der Manager streicht das Fenster nur aus `tracked`.
  - `manager.rs:740-742`: `forget_window` nur für verwaltete oder getrackte Fenster.
  - `platform.rs:373-382` bzw. `:357-371`: `restore`/`unmaximize` werden für Fenster in `hidden` aufgeschoben, bis ein `Show` kommt.
  - Kern `events.rs:155-163` fordert genau dieses `Restore` an.
  - Zusage in `docs/daemon.md:66-68`.
- **BESTÄTIGT:**
  - `review_p3v2_window_shown_again_by_its_application_stays_minimized_bug`: Effekte `[Restore(w)]`, der Executor hält `w` weiter für versteckt, das Fenster bleibt minimiert.
  - `review_p3v2_released_window_is_not_forgotten_by_the_executor_bug`: Nach dem Destroy steht `w` noch in `hidden`.
  - `review_p3v2_reused_handle_stays_maximized_bug`: Ein fremdes Fenster mit dem wiederverwendeten Handle öffnet maximiert; das `Unmaximize` wird aufgeschoben und kommt nie an.
- **Szenario (`window_hiding = "minimize"`):**
  1. Ein Chat-Programm liegt auf Workspace 2 (von Tessera minimiert). Der Nutzer schließt es per Tray-Menü in den Infobereich.
  2. Beim Wechsel auf Workspace 2 gibt der Kern das Fenster frei, ohne es zu zeigen. Das ist korrekt.
  3. Später holt der Nutzer es über das Tray-Icon zurück (`ShowWindow(SW_SHOW)`: sichtbar, noch minimiert). Der Kern fordert `Restore` an, der Executor schiebt es auf. Das Fenster bleibt in der Taskleiste minimiert statt gekachelt.
  4. Bis zum nächsten Hide/Show-Zyklus werden auch Restore-Aufträge von `focus-app` und Unmaximize-Aufträge für dieses Fenster verschluckt. Nach dem Ende des Fensters bleibt der Eintrag liegen und trifft ein späteres Fenster mit demselben Handle.
- **Warum die Simulation es nicht findet:** `app_show` macht immer auch das Minimieren rückgängig (`sim.rs:2076-2078`).
- **Fix:**
  - Den Executor bei jeder Freigabe durch den Kern informieren, also immer dann, wenn ein Fenster aus `tracked.hidden` fällt, ohne gezeigt zu werden (`hidden.remove`).
  - `forget_window` bei jedem Destroy aufrufen; das ist billig.
  - In der Simulation `SW_SHOW` ohne Restore modellieren.

**M3 – Ein sauberer Stopp wartet nicht auf den Style-Worker: Titelleisten bzw. Transparenz bleiben verändert**
- **Fundstellen:**
  - `crates/daemon/src/win/worker.rs:56-74`: kein Flush und kein Join; die Queue wird strikt seriell abgearbeitet (Z. 87-111).
  - `manager.rs:465-490`: `restore_desktop` reiht `SetAlpha None` und `SetTitlebar visible` ein. In Z. 481 wird `captionless` geleert und ohne diese Fenster gespeichert (Z. 489).
  - `manager.rs:448-460`: `shutdown` wartet nur auf den Datei-Writer.
  - `win/mod.rs:250-266`: Danach endet `run`, und mit dem Prozess enden alle Threads.
  - Zusagen in `docs/daemon.md:55-56` („at worst its own transparency changes late“), `:102-103` und im Orakel „No window permanently hidden/changed after a clean stop“ (`sim.rs:47`).
- **BESTÄTIGT** durch Codeanalyse. Der Auslöser (ein langsames oder hängendes Fenster in der Queue) ist **VERMUTET** als selten, aber genau der Fall, für den der Worker gebaut wurde.
  - Die Simulation kann es nicht finden: Transparenz wirkt dort synchron (`sim.rs:1091-1115`), Titelleisten werden nicht modelliert (`sim.rs:1034`).
- **Szenario:**
  1. Regeln mit `titlebar = false` sind aktiv, ein Programm mit entfernter Titelleiste hängt.
  2. Der Nutzer wählt im Tray „Beenden“.
  3. Der Worker blockiert in `SetWindowLongPtrW`/`SWP_FRAMECHANGED` des hängenden Fensters. Alle dahinter eingereihten Rücksetzungen anderer Fenster laufen nicht mehr, weil der Prozess endet.
  4. Folge: Diese Fenster bleiben ohne Titelleiste. Da sie aus `recovery.json` entfernt wurden, gibt auch der nächste Start sie nicht zurück.
  5. Transparente Fenster bleiben bis zum nächsten Start von Tessera transparent. Sie stehen noch in der Recovery-Liste; wer Tessera beendet, um es nicht mehr zu nutzen, behält sie also transparent.
- **Fix:**
  - `StyleWorker::flush(timeout)` beim Stopp, analog zum Writer.
  - Einträge erst aus der Recovery-Liste nehmen, wenn der Worker sie ausgeführt hat.
  - Hängende Fenster überspringen: `IsHungAppWindow` oder `SendMessageTimeout`-artige Vorprüfung, alternativ ein Worker pro Zielprozess.

**M4 – Property-Test auf HEAD nicht grün: Ein beim Uncloak schon von der Anwendung verstecktes Fenster wird angezeigt**
- **Fundstellen:**
  - `crates/daemon/src/manager.rs:722`: `Uncloaked` wird ohne Prüfung von `info.flags.visible` zu `WindowShown`.
  - Kern `crates/core/src/wm/events.rs:128-136`: Ein geparktes Fenster wird ausgeparkt, sobald es nicht mehr gecloakt ist, auch wenn es unsichtbar ist. Die Abgleichlogik zeigt es danach.
  - `sim.rs:2294-2317`; nächtlicher Lauf mit 25 000 Fällen je Modus (`.github/workflows/nightly.yml:36-39`).
- **BESTÄTIGT:**
  - `PROPTEST_CASES=5000`, Minimize-Modus, minimale Eingabe: `Spawn{slot 6, Tray, variant 1, share 4}, Deliver(2), Cloak(6), Deliver(1), Cloak(6), AppHide(6), Deliver(2), Run(0)`. Ergebnis: „ShowNa made 0x118 visible, which App hid“.
  - Nachgestellt im Standardmodus mit `review_p3v2_uncloaked_window_hidden_by_its_application_is_shown_bug` (Effekte `[Position…, Show(2)]`).
  - Ohne Wettlauf (Hide-Notification noch im gecloakten Zustand verarbeitet) bleibt das Fenster versteckt (`…_hidden_on_another_virtual_desktop_stays_hidden`, grün).
- **Szenario:**
  1. Der Nutzer wechselt den virtuellen Desktop zurück.
  2. Ein Programm darauf schließt sich im selben Moment in den Infobereich. Bei einem Desktopwechsel stauen sich viele Cloak-Events, das Zeitfenster ist also nicht nur Mikrosekunden lang.
  3. Tessera verarbeitet das Uncloak, sieht ein unsichtbares Fenster und zeigt es trotzdem.
- **Bewertung:**
  - Das ist laut den eigenen Orakeln kein akzeptierter Fall, denn die Information zum Verarbeitungszeitpunkt war richtig.
  - Der nächtliche Lauf dürfte damit regelmäßig rot sein (**VERMUTET**: 1 Fehlschlag in 20 000 Fällen).
  - Möglicherweise ist der Fehler erst mit den Kernänderungen in 5afeca9 entstanden (**VERMUTET**, nicht geprüft). Das Commit 594ff32 meldet noch 200 000 grüne Fälle.
- **Fix:**
  - Im Kern bzw. im Daemon ein unsichtbares, nicht gecloaktes, geparktes Fenster wie „von der Anwendung versteckt“ behandeln (freigeben statt ausparken).
  - Den minimalen Fall in die Regressionstabelle aufnehmen.
  - Property-Tests nicht mit `failure_persistence: None` und zufälligem Seed allein lassen: Fehlschläge der nächtlichen Läufe müssen reproduzierbar abgelegt werden.

### Niedrig
- **N1 – Veraltete Vordergrund-Info: `manage` übernimmt ein minimiertes oder von der Anwendung verstecktes Fenster**
  - Fundstellen: `manager.rs:745-748`, `:779-783` (MinimizeStart/Hidden nicht verwalteter Fenster werden verworfen); Kern `events.rs:596-599` (Foreground eines unsichtbaren Fensters wird ignoriert); `commands.rs:1219-1224` (`cmd_manage` nutzt die gespeicherte Info).
  - **BESTÄTIGT** (`review_p3v2_manage_adopts_a_minimized_window_bug`, `…_window_minimized_by_the_user_is_restored_at_stop_bug`, `…_window_hidden_by_its_application_is_shown_bug`).
  - Auslöser selten: Das nicht verwaltete Vordergrundfenster wird minimiert oder versteckt, das als Nächstes aktivierte Fenster ist bei der Verarbeitung schon unsichtbar, und danach folgt ein expliziter `manage`-Befehl.
  - Folgen: Im Minimize-Modus stellt ein Stopp das vom Nutzer minimierte Fenster wieder her; im Hide-Modus zeigt ein Workspace-Wechsel ein Tray-Fenster an.
  - Fix: MinimizeStart/Hidden des aktuellen Vordergrundfensters immer an den Kern geben, oder vor `manage` die Fensterinfo neu lesen.
- **N2 – Ein fehlgeschlagener Schreibvorgang der Recovery-Datei wird nie wiederholt**
  - Fundstellen: `manager.rs:1163-1171` (`tracked_saved` wird gesetzt, bevor der Writer geschrieben hat); `store.rs:134-138`, `:159-161` (Fehler werden nur geloggt).
  - **BESTÄTIGT** (`review_p3v2_failed_recovery_write_is_not_retried_bug`: Nach einem Absturz bleibt das versteckte Fenster dauerhaft unsichtbar).
  - Auf Windows scheitert `rename` über eine geöffnete Datei z. B. durch Virenscanner oder Indexer. Es braucht zusätzlich einen Absturz, bevor sich die versteckten Fenster ändern.
  - Fix: Den Schreiberfolg zurückmelden und erst dann `tracked_saved` setzen; sonst beim nächsten `flush` erneut schreiben.
- **N3 – MFF zielt bei vom Nutzer verschobenen Floating-Fenstern auf den alten Rahmen**
  - Fundstellen: `platform.rs:235`, `:393`; `docs/daemon.md:79-81`.
  - **BESTÄTIGT** (`review_p3v2_mouse_follows_focus_targets_stale_frame_of_dragged_floating_window_bug`: Der Cursor geht auf (960,520), das Fenster liegt bei (1500,800)).
  - Fix: `targets` bei MoveSizeEnd bzw. LocationChanged verwerfen oder nur verwenden, solange ein Move unterwegs ist.
- **N4 – Pass-through in Oneshot-Modi verschluckt die Taste**
  - Fundstellen: `manager.rs:805-811` (`set_hotkeys` des Basissatzes vor `pass_through`); `ui.rs:456-458` (nicht registrierte Taste → Abbruch ohne Injektion).
  - **BESTÄTIGT** (`review_p3v2_pass_through_in_a_oneshot_mode_bug`: `["set_hotkeys(1)", "pass_through(1, registered: false)"]`).
  - Fix: Erst durchreichen, dann neu registrieren; bzw. eine nicht registrierte Taste direkt injizieren.
- **N5 – Pass-through injiziert nur die Taste, nicht die Modifier**
  - Fundstellen: `ui.rs:453-491`, `manager.rs:791-811`.
  - Zwischen WM_HOTKEY und Injektion liegen zwei Thread-Wechsel, die Fensterinfo und beim ersten Mal das Lesen der Versionsressource von der Platte. Lässt der Nutzer die Modifier vorher los, bekommt die Anwendung die nackte Taste (z. B. „w“ statt Ctrl+W im Terminal). **VERMUTET.**
  - Fix: Den Modifier-Zustand zum Zeitpunkt des Hotkeys mitgeben und bei Bedarf mit injizieren, oder Pass-through-Entscheidungen im Plattform-Thread treffen.
- **N6 – Plattenzugriff auf dem Manager-Thread bei App-Hotkeys**
  - Fundstellen: `platform.rs:542-552`, `info.rs:380` (`GetFileVersionInfoW`).
  - Liegt die EXE auf einem Netzlaufwerk oder einer schlafenden Platte, blockiert der erste Hotkey pro Pfad die Fensterverwaltung, ebenso jeder Hotkey nach dem Leeren des Caches bei 256 Einträgen. **VERMUTET.**
  - Fix: Beschreibung beim ersten Fokus asynchron im Hintergrund ermitteln.
- **N7 – Doku zur Last stimmt nicht**
  - Fundstellen: `docs/daemon.md:193-196` („Handling an unrelated desktop notification costs well under a microsecond“) gegen `manager.rs:722`, `:748`, `:768`.
  - NameChanged, Shown und Foreground *jedes* Top-Level-Fensters sammeln die volle Fensterinfo (rund 15 Win32-Aufrufe, alle 5 s pro Prozess auch `OpenProcess`, Token und Zeiten).
  - **BESTÄTIGT** als Aufrufzahl (`review_p3v2_unrelated_notifications_query_the_window`). Die Kosten sind fachlich nötig (Regeln nach Titel), die Aussage aber falsch.
  - Fix: Doku korrigieren; optional NameChanged nicht verwalteter Fenster nur bei aktiven Titelregeln auswerten.

## Was für eine höhere Note nötig wäre
1. **M1–M4 beheben**, jeweils mit Regressionstest. Die 12 roten Tests in `review-tests/phase-3-attempt-2.rs` können übernommen werden.
   - Fix-up bei jeder Position verwerfen.
   - Den Executor bei jeder Freigabe bereinigen.
   - Den Style-Worker beim Stopp leeren (mit Timeout und Überspringen hängender Fenster); Recovery-Einträge erst nach Ausführung entfernen.
   - Unsichtbare Uncloaks nicht anzeigen.
2. **Simulation an den Executor angleichen:**
   - Mover-Fix-ups und `targets` mit einem Geometrie-Orakel („das Fenster steht da, wo der Kern es glaubt“).
   - `SW_SHOW` ohne Restore.
   - Asynchroner Style-Worker inklusive Prozessende.
   - Titelleisten.
3. **Property-Test-Fehlschläge reproduzierbar machen** (Seeds bzw. Regressionsdatei) und den nächtlichen Lauf grün bekommen.
4. **N1–N7 beheben bzw. dokumentieren**, insbesondere N2 (Wiederholen von Schreibvorgängen) und N4/N5 (Pass-through).
5. Einen **Integrationstest des echten Executors** auf dem Windows-Runner (Testfenster im eigenen Prozess, eines davon hängend): Hide/Show in beiden Modi, Transparenz, Titelleiste, Stopp.

## Begründung der Note
**Was für die Note spricht:**
- Die Korrekturen sind gründlich und gehen über die Befunde hinaus. Alle hohen und mittleren Fehler aus Versuch 1 sind behoben und mit Regressionstests abgesichert.
- Die neue Simulation ist ein ungewöhnlich starkes Testwerkzeug: Sie hat selbst mehrere echte Fehler gefunden, und ihre Grenzen sind ehrlich dokumentiert.
- Hängesicherheit, Identitätsprüfung, Lebenszyklus und Elevation sind jetzt auf einem Niveau, das man von einem produktiven Window-Manager erwartet.
- Nutzer- und Betriebsdoku sind vorhanden und überwiegend korrekt. Clippy und Tests sind grün, CI läuft auch auf Windows.

**Warum (knapp) nicht bestanden:**
- M1 trifft die Standardkonfiguration bei einer alltäglichen Bedienung (gehaltene `move`-Taste über die Monitorgrenze, `move-to-monitor`). Das Ergebnis sind überlappende Fenster, die der Kern nicht bemerkt.
- M2 und M3 brechen dokumentierte Zusagen, und zwar genau in den Fällen, für die die neue Infrastruktur (Minimize-Freigabe, Style-Worker) gebaut wurde.
- Der eigene Property-Test findet auf HEAD bei moderater Größe ein angezeigtes Fremdfenster (M4). Das ist die Fehlerklasse, gegen die Tessera antritt.
- Die Fehler liegen fast alle an Stellen, die der Executor-Spiegel der Simulation nicht abbildet. Die Testabdeckung ist dort dünner, als die Simulation vermuten lässt.

Die gewichtete Rechnung ergibt **8.4**, knapp unter der Schwelle von 8.5. Mit M1–M4 behoben wäre die Phase nach meiner Einschätzung bestanden.

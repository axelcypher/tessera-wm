# Review Phase 3 – Windows-Daemon (Versuch 1)
**Note: 7.2 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Der Daemon ist sauber aufgebaut. Das `Platform`-Trait macht den Manager unter Linux testbar, und die Entscheidungen fallen an einer Stelle (ein Manager-Thread, eine Nachricht nach der anderen). Die Callbacks des Plattform-Threads leiten Ereignisse nur weiter, nutzen durchgehend `try_borrow` und halten während modaler Schleifen keinen Borrow. Fremdfenster werden fast nur asynchron angesprochen (`SWP_ASYNCWINDOWPOS`, `ShowWindowAsync`, `PostMessageW`). Die Fensterinfos kommen ohne Nachrichten an das Fenster aus (`InternalGetWindowText`). Die Crash-Recovery hat mehrere Ebenen: Spiegel für den Panic-Hook, sofort geschriebene `hidden.json`, `catch_unwind` mit Panic-Budget.

Commit 203a71f behebt die wichtigste strukturelle Abweichung, die ich vor dem Container-Neustart gefunden hatte. Die Run-Loop bündelte bis zu 257 Nachrichten vor einem `flush()` und verstieß damit gegen den Aufrufvertrag des Kerns. Jetzt wird nach jeder Nachricht, jedem Timer und jedem Hotkey-Befehl geflusht. Clippy (Linux und Windows-Target, `-D warnings`) und rustdoc (`-D warnings`) sind sauber, alle 35 Tests grün.

Gezielte Tests und die Win32-Analyse zeigen aber **3 hohe und 5 mittlere Fehler**:
- **H1:** Wer den Daemon wie vorgesehen per `tesserac start` aus einem Terminal startet, beendet ihn beim Schließen dieses Terminals. Ursache ist das bedingungslose `AttachConsole`.
- **H2:** Transparenz ruft bei jedem Fokuswechsel synchron `SetWindowLongPtrW(GWL_EXSTYLE)` auf Fremdfenstern auf. Ein hängendes Programm friert damit den ganzen Window-Manager ein. Das widerspricht der eigenen Moduldoku.
- **H3:** Session-Restore und Crash-Recovery vertrauen nackten HWND-Werten. Nach einem Neustart des Rechners zeigt Tessera fremde versteckte Fenster an oder übernimmt sie in das Layout. Belegt mit 3 roten Tests.
- **Mittel:**
  - Mouse-follows-focus (Standard: an) liest die alte Fenstergeometrie.
  - Der Rahmenausgleich wird an noch maximierten Fenstern gemessen.
  - Transparenz bleibt nach Panic oder Absturz hängen.
  - Ein toter Manager-Thread hinterlässt einen Zombie-Prozess, der auf Ping antwortet.
  - Cloak-Ereignisse bzw. virtuelle Desktops werden faktisch ignoriert.

Insgesamt sind 6 von 16 eigenen Tests rot.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 6.3 | Gut gelöst: Vertrag „ein Input, dann Effects“ (seit 203a71f), Hot-Plug mit Debounce, Resume, Sperre/Entsperren, Echo-Behandlung in beiden Hiding-Modi, TaskbarCreated, WM_ENDSESSION mit Warten auf den Manager, Panic-Recovery. Dagegen stehen 3 hohe Fehler: Terminal schließen beendet den Daemon (H1), Einfrieren an hängenden Fenstern (H2), fremde Fenster werden nach einem Reboot gezeigt bzw. übernommen (H3). Dazu kommen 5 mittlere Fehler, darunter MFF mit veralteter Geometrie in der Standardkonfiguration. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 7.8 | Vorhanden: Hooks, System- und Overlay-Rahmen, Transparenz mit Regel-Opt-out, Bewegungsanimationen, Stackbar, Hotkeys mit Modi und Oneshot, Tray, Session-Restore, Quick-/Datei-Save/-Load, FFM, MFF, Companions, Autostart, Hide/Minimize. Es fehlen: Hiding-Modus **Cloak** (komorebi-Default, erhält Taskleisten-Einträge), Umgang mit virtuellen Desktops, whkd-App-Bindings bzw. Pass-through, Tastenwiederholung in Modi, Titelleisten entfernen, Vollbild-Erkennung (VERMUTET). |
| Testqualität & Abdeckung | 15 % | 6.8 | 19 sinnvolle Szenario-Tests am Manager (Start, Crash-Recovery, Session, Reload, Debounce, Companions, Panic). Der `Desktop`-Fake ist aber synchron: keine Echo-Events, keine Hiding-Modi, kein Maximize/Cloak, keine Asynchronität. `proptest` ist Dev-Dependency, wird aber nicht genutzt. Die 2 Windows-Unit-Tests laufen nie, CI gibt es nicht. Eigene Tests fanden in Minuten 6 Fehler. |
| Performance / geringe Last | 10 % | 8.3 | Ereignisgetrieben. LOCATIONCHANGE nur für Prozesse mit verwalteten Fenstern. Gemessen (Release): 0,11 µs Manager-Overhead pro Roh-Event, 18 µs pro Titeländerung eines verwalteten Fensters mit Abonnent. Abzüge: 2-s-Polling der Companions, 30-s-Prune, `fsync` bei jedem Workspace-Wechsel, Umschalten von WS_EX_LAYERED bei jedem Fokuswechsel (Neuzeichnen), Maps ohne Bereinigung. |
| Codequalität | 10 % | 8.2 | Klare Module, strikte Lints (`unwrap_used`, `undocumented_unsafe_blocks`) auf beiden Targets sauber, korrekte Struct-Größen und Signaturen, gute RAII-Wrapper. Abzüge: einige falsche SAFETY- bzw. Doku-Behauptungen, `GetMessageW == -1` unbehandelt, Fehlschläge werden still verworfen (`try_borrow`, Rückgabewerte von `SetWindowLongPtrW`). |
| Dokumentation | 10 % | 7.5 | Sehr gute Crate- und Modul-Doku (Thread-Architektur, Aufrufvertrag), rustdoc ohne Warnungen. Es fehlt Nutzer- und Betriebsdoku: Start/Autostart, Recovery-Verhalten, Grenzen (Win10-Rahmen, Elevation, virtuelle Desktops). Mehrere nachweislich falsche Aussagen (siehe N15). |

Rechnung: 0.35·6.3 + 0.20·7.8 + 0.15·6.8 + 0.10·8.3 + 0.10·8.2 + 0.10·7.5
= 2.205 + 1.560 + 1.020 + 0.830 + 0.820 + 0.750 = **7.185 ≈ 7.2**

## Ausgeführte Prüfungen
- **Arbeitskopie:** in `/tmp/review-copy-p3`, per `tar`, da `rsync` nicht installiert ist. Nach dem Container-Neustart neu erstellt aus **HEAD 203a71f**.
  - Das Original-Arbeitsverzeichnis enthält inzwischen uncommittete WIP-Änderungen in 8 Dateien (u. a. `crates/daemon/src/win/platform.rs`, Kern). Diese sind **nicht** Gegenstand dieses Reviews. Alle Fundstellen beziehen sich auf 203a71f.
- **Diff von 203a71f geprüft:** `start()`, `run()`, `fire_timers()` und `on_hotkey()` flushen jetzt nach jedem Input (`manager.rs:247/274/298/322`, `:390-402`, `:463-469`, `:582-590`).
  - Einzige Rest-Stelle mit mehreren Inputs ohne Flush: der Prune-Timer (`manager.rs:694-701`). Unkritisch, weil `WindowDestroyed` keine Info trägt.
- `cargo test -p tessera-daemon` → **35 passed** (vor und nach 203a71f).
- `cargo clippy -p tessera-daemon --all-targets -- -D warnings` → sauber.
- `cargo clippy … --target x86_64-pc-windows-msvc -- -D warnings` → sauber.
- `RUSTDOCFLAGS=-D warnings cargo doc -p tessera-daemon --no-deps --document-private-items` → sauber, für Linux und Windows-Target.
- **16 eigene Tests** in `manager/tests.rs` der Kopie (mit dem `Desktop`-Fake):
  - **rot (Fehler):**
    - `rv3_reboot_reused_handle_of_other_program_is_not_shown`
    - `rv3_reboot_reused_handle_of_same_program_is_not_adopted`
    - `rv3_stale_crash_recovery_list_shows_unrelated_window`
    - `rv3_panic_recovery_leaves_focused_window_transparent` (`left: Some(200)`)
    - `rv3_hotkey_errors_are_reported_on_every_mode_exit` (4 statt 1 Ballon)
    - `rv3_cloaked_window_keeps_its_tile`
  - **grün (Robustheit bestätigt):**
    - `rv3_own_hide_echoes_keep_window_managed` (auch nach TTL)
    - `rv3_late_echoes_after_quick_switch_back`
    - `rv3_minimize_hiding_echoes` (späte eigene Minimize-/Restore-Echos)
    - `rv3_hotplug_roundtrip_and_resume` (Burst, Abzug, Rückkehr nach Resume)
    - `rv3_odd_session_file_does_not_crash_start` (3 handeditierte Session-Dateien)
    - `rv3_reload_with_ignore_rule_for_hidden_window`
    - `rv3_restore_of_window_hidden_by_minimizing`
  - **Belege für die Effekt-Reihenfolge (grün):**
    - `rv3_mouse_follows_focus_after_move_targets_the_new_rect` → `[Position{2,links}, Position{1,rechts}, Focus{1, move_cursor:true}]`
    - `rv3_window_opening_maximized_gets_restore_then_position` → `[Restore(1), Position{1,…}, …]`
  - **Benchmark** `rv3_bench_event_load` (Release, `--ignored`):
    - 200 000 gemischte Roh-Events: 22 ms (0,11 µs/Msg).
    - 20 000 Titeländerungen verwalteter Fenster mit Abonnent: 362 ms (18 µs/Msg).
- **Manuelle Win32-Prüfung** aller Dateien in `win/`: Signaturen, Struct-Größen (`RAWINPUTDEVICE`, `INPUT`, `NOTIFYICONDATAW`, `TOKEN_ELEVATION`, `RECT`/`u32` bei DWM), Handle-Lebensdauern, SAFETY-Kommentare, Reentranz der thread-lokalen Zustände, blockierende Aufrufe.
- **Aufräumen:** Kopie und beide Target-Verzeichnisse gelöscht. Die Testdatei liegt zur Nachvollziehbarkeit im Scratchpad der Sitzung.

## Stärken
- **Architektur:** Plattform-Abstraktion plus ein Single-Thread-Manager machen die gesamte Daemon-Logik deterministisch und unter Linux testbar. `msg.rs` und `platform.rs` sind klare Verträge.
- **Vertragstreue (seit 203a71f):**
  - Effects werden nach jedem Input angewendet.
  - Fensterinfo wird zum Verarbeitungszeitpunkt gesammelt (`on_raw`).
  - Mehrere Hotkey-Befehle sehen jeweils die Effects des vorherigen.
- **Hängesicherheit:**
  - Positionieren, Zeigen, Verstecken und Schließen laufen asynchron.
  - `info.rs` nutzt nur nachrichtenfreie APIs.
  - `WindowFromPoint` schickt WM_NCHITTEST nur an Fenster des eigenen Threads.
  - Animationen laufen in einem eigenen Thread.
- **Reentranz:** Callbacks leiten nur weiter. Alle Borrows sind `try_borrow`. Während `TrackPopupMenu` wird kein Borrow gehalten. Panics in `extern "system"` führen zum Abort, vorher stellt der Panic-Hook versteckte Fenster wieder her.
- **Crash-Recovery mit mehreren Ebenen:**
  - `hidden.json` wird atomar geschrieben, sofort bei jeder Änderung.
  - Spiegel für den Panic-Hook.
  - `catch_unwind` mit Neustart der Zustandsmaschine und Panic-Budget.
  - `shutdown()` zeigt auch Fenster, die der Kern „verloren“ hat.
- **Systemereignisse:**
  - Display-Änderungen werden entprellt (`WM_DISPLAYCHANGE`, `SPI_SETWORKAREA`, `DBT_DEVNODES_CHANGED`).
  - Resume löst Display-Check und Prune aus.
  - Sperren/Entsperren beendet Hotkey-Modi.
  - Nach `TaskbarCreated` wird das Tray-Icon neu angelegt.
  - `WM_ENDSESSION` wartet auf den Manager.
- **Fenster-Details:**
  - Ausgleich der unsichtbaren Ränder über `DWMWA_EXTENDED_FRAME_BOUNDS`.
  - DPI-Fix-up bei Monitorwechsel.
  - Aufgeschobene Positionen für minimierte Fenster.
  - Foreground-Lock-Workaround per `SendInput`.
  - UWP-Auflösung und Elevation-Erkennung.
- **Last:** LOCATIONCHANGE-Hooks nur pro überwachtem Prozess, FFM-Timer nur während Mausbewegung, Timer-Queue mit Kompaktierung, Prozess-Cache mit TTL und Obergrenze.
- **Companions:** Supervisor mit exponentiellem Backoff, Reset nach gesunder Laufzeit, sauberer Exit wird respektiert.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch

**H1 – Der Daemon hängt an der Konsole des startenden Terminals: Schließen des Terminals beendet Tessera, und `exec`-Konsolenprogramme laufen in diesem Terminal**
- **Fundstellen:**
  - `crates/daemon/src/main.rs:37` (`attach_console()` bedingungslos)
  - `crates/daemon/src/win/mod.rs:49-54` (`AttachConsole(ATTACH_PARENT_PROCESS)`)
  - `win/mod.rs:90-102` (`console_ctrl` behandelt `CTRL_CLOSE_EVENT`/`CTRL_BREAK_EVENT` als Shutdown)
  - `win/mod.rs:196-199`
  - `crates/cli/src/main.rs:230-237` (`tesserac start` startet mit `DETACHED_PROCESS` und lebt danach bis zu 5 s weiter)
  - `crates/common/src/process.rs:21-27`
- **BESTÄTIGT** durch Analyse der Win32-Semantik (unter Linux nicht ausführbar).
- **Szenario:**
  1. Der Nutzer startet in Windows Terminal `tesserac start`. `tessera.exe` ist ein Kind von `tesserac` und hat dank `DETACHED_PROCESS` noch keine Konsole.
  2. `AttachConsole(ATTACH_PARENT_PROCESS)` hängt den Daemon an die Konsole des noch laufenden `tesserac`, also an das Terminal.
  3. Schließt der Nutzer später den Tab oder das Fenster, sendet die Konsole `CTRL_CLOSE_EVENT` an alle angehängten Prozesse. Der Handler stoppt Tessera, danach terminiert Windows den Prozess.
  4. Ebenso wirkt Ctrl+Break in diesem Terminal.
  5. Folge 1: Ein per Hotkey `exec` gestartetes Konsolenprogramm erbt diese Konsole, weil `CREATE_NEW_PROCESS_GROUP` keine neue Konsole erzeugt. Es läuft im fremden Terminal statt in einem eigenen Fenster. Der Kommentar in `process.rs:21` ist damit falsch.
  6. Folge 2: Das Verhalten hängt davon ab, wie der Daemon gestartet wurde. Per Autostart gibt es keine Elternkonsole.
- **Fix:**
  - Nur bei `--foreground` bzw. für `--help`/`--version`/Parse-Fehler anhängen, sonst `FreeConsole()`.
  - `CTRL_CLOSE_EVENT` nur im Foreground-Modus als Stopp werten.
  - `exec` für Konsolenprogramme mit `CREATE_NEW_CONSOLE` starten.

**H2 – Transparenz blockiert den Manager synchron an (hängenden) Fremdfenstern**
- **Fundstellen:**
  - `crates/daemon/src/win/platform.rs:286-315`: `SetWindowLongPtrW(GWL_EXSTYLE)` in Z. 299/310. Schutz ist nur `IsHungAppWindow` in Z. 291.
  - Moduldoku `platform.rs:3-6` („a hung application cannot block window management“).
  - Kern: `apply_decorations` in `crates/core/src/wm/mod.rs` gibt bei jedem Fokuswechsel `SetAlpha None` (neu fokussiert) und `SetAlpha Some` (bisher fokussiert) aus.
- **BESTÄTIGT** durch Win32-Semantik:
  - `SetWindowLong(Ptr)` mit `GWL_EXSTYLE` **sendet** `WM_STYLECHANGING`/`WM_STYLECHANGED` synchron an den Fenster-Thread.
  - `IsHungAppWindow` meldet erst nach 5 s ohne Message-Pumpe.
  - Der Code entfernt WS_EX_LAYERED beim Fokussieren und setzt es beim Defokussieren wieder (`self.layered.remove` → nächstes `Some` setzt neu). Das sind zwei synchrone Cross-Process-Sends pro Fokuswechsel.
- **Szenario:**
  1. `transparency.enabled = true`.
  2. Der Nutzer klickt ein Programm an, das seit 2 s hängt (z. B. „Keine Rückmeldung“ steht kurz bevor).
  3. Der Manager-Thread blockiert, bis das Programm antwortet. Hängt es dauerhaft (Deadlock), blockiert er dauerhaft.
  4. Folge: Hotkeys, Events, IPC-Befehle (Timeout 10 s) und Tray-„Beenden“ sind tot. Nur das Abschießen des hängenden Programms hilft.
  5. Zusätzlich erzwingt jedes Umschalten von WS_EX_LAYERED ein volles Neuzeichnen und neue Umleitungsflächen (Flackern, Last).
- **Fix:**
  - WS_EX_LAYERED einmal setzen und danach nur `SetLayeredWindowAttributes(255/alpha)` verwenden; das sendet nicht.
  - Stiländerungen auf einen eigenen Worker-Thread verlagern, nicht blockierend mit Timeout, oder ganz vermeiden.
  - Moduldoku korrigieren.
  - Gleiches Muster prüfen für das im WIP neu hinzukommende `SetWindowPlacement`.

**H3 – Session-Restore und Crash-Recovery vertrauen nackten HWND-Werten: fremde Fenster werden nach einem Reboot gezeigt bzw. übernommen**
- **Fundstellen:**
  - `crates/daemon/src/manager.rs:256-317`:
    - Z. 264: `session.hidden` ungeprüft in `recover`.
    - Z. 266-273: `alive` ohne Sichtbarkeits- und Identitätsprüfung.
    - Z. 280: `orphans`.
    - Z. 304-313: `Show` für jedes versteckte oder minimierte Fenster.
  - `manager.rs:880-889`: `hidden.json` speichert nur `Vec<WindowId>`.
  - `crates/core/src/wm/session.rs:113` (Doku: Handle-Wiederverwendung wird ignoriert) im Widerspruch zu `:216` (`orphans` enthält auch Fenster mit anderer EXE).
  - `session.rs:220-233`: `adopt` übernimmt jedes Fenster mit gleicher EXE, auch unsichtbare Tool-Fenster.
- **BESTÄTIGT:**
  - `rv3_reboot_reused_handle_of_other_program_is_not_shown`: Das Handle aus der alten Session gehört jetzt einem versteckten `trayapp.exe`-Fenster. Es wird angezeigt.
  - `rv3_reboot_reused_handle_of_same_program_is_not_adopted`: Ein unsichtbares Tool-Fenster von `b.exe` wird übernommen **und sichtbar gemacht**.
  - `rv3_stale_crash_recovery_list_shows_unrelated_window`: `hidden.json` enthält Handle 5. Ein Programm, das sich selbst in den Tray versteckt hat, wird angezeigt.
- **Szenario:**
  1. Abmelden oder Herunterfahren mit Fenstern auf anderen Workspaces. Die Session wird mit `hidden` gespeichert.
  2. Nach dem Neustart startet Tessera per Autostart. Die Session-Datei enthält HWND-Werte des alten Boots.
  3. HWNDs werden über Handle-Tabellen-Index und Zähler früh in der Sitzung oft wieder vergeben. Die meisten Top-Level-Fenster sind unsichtbar (Message-, IME-, GDI+- und Tray-Fenster).
  4. Folge: Zufällige leere Fenster tauchen auf, in den Tray minimierte Programme poppen auf, Explorer- oder Browser-Hilfsfenster werden gekachelt.
  5. Dasselbe passiert nach Absturz plus Neustart (`hidden.json`) und bei einem alten Session-File im selben Boot.
- **Fix:**
  - Pro Fenster Identität speichern (PID plus Prozess-Startzeit, EXE, Klasse) und vor `Show`/`adopt` prüfen.
  - Boot- bzw. Logon-ID speichern und HWND-basierte Daten eines anderen Boots verwerfen.
  - `adopt` nur für Fenster, die die normalen Management-Heuristiken bestehen und sichtbar sind oder von Tessera versteckt wurden.
  - `orphans` nur mit passender EXE zurückgeben.

### Mittel

**M1 – Mouse-follows-focus (Standard: an) setzt den Cursor auf die alte Fensterposition**
- **Fundstellen:**
  - `crates/daemon/src/win/platform.rs:245-284`, Z. 281: `frame_rect(h)` liest die aktuelle OS-Geometrie.
  - Effekt-Reihenfolge laut Kern-Doku `crates/core/src/wm/mod.rs:37-43` (Positionen vor Fokus).
  - Default `mouse_follows_focus: true` (`crates/core/src/settings.rs:128`).
- **BESTÄTIGT:** Analyse plus Beleg-Test `rv3_mouse_follows_focus_after_move_targets_the_new_rect`. Nach `move right` kommt `Position{1, x=968}`, danach `Focus{1, move_cursor:true}`.
- **Szenario:**
  1. `Position` geht asynchron raus (`SWP_ASYNCWINDOWPOS`) oder per Animation über ca. 160 ms.
  2. `focus()` liest Mikrosekunden später noch das alte Rechteck.
  3. Liegt der Cursor im alten Rechteck, bewegt er sich nicht. Er steht dann über dem Nachbarfenster, das jetzt dort liegt. Sonst springt er an die alte Stelle.
  4. Mit FFM wechselt der Fokus bei der nächsten Mausbewegung auf das falsche Fenster.
- **Fix:** Die Zielgeometrie mit dem Effekt übergeben (z. B. `Focus { rect }` im Kern), oder im Executor das zuletzt angewendete `Position`-Ziel des Fensters verwenden.

**M2 – Ausgleich der unsichtbaren Ränder wird an noch maximierten Fenstern gemessen**
- **Fundstellen:**
  - `win/platform.rs:153-162`: `measure_offsets` ohne `IsZoomed`-Prüfung.
  - `platform.rs:178` und `:234-243`: `restore()` läuft asynchron.
- **VERMUTET** (Timing). Effektreihenfolge belegt mit `rv3_window_opening_maximized_gets_restore_then_position` → `[Restore(1), Position{1,…}]`. Seit 203a71f werden maximiert startende Fenster so gekachelt.
- **Szenario:**
  1. Ein Browser oder Office-Programm öffnet maximiert.
  2. `restore()` stellt per `ShowWindowAsync` nur in die Queue.
  3. `position()` misst sofort danach: Das Fenster ist noch maximiert, die Offsets sind 8/8/8/8 statt 7/0/7/7 (bei 96 DPI).
  4. Das Fenster sitzt ca. 8 px zu hoch (überlappt Lücke bzw. Stackbar) und 2 px zu breit, bis zur nächsten Neuanordnung.
- **Fix:** Bei `IsZoomed`/`IsIconic` nicht messen (Cache oder Default je DPI verwenden), oder nach dem Restore ein Fix-up wie bei `cross_monitor` einplanen.

**M3 – Transparenz bleibt nach Panic-Recovery bzw. Absturz dauerhaft hängen**
- **Fundstellen:**
  - `crates/daemon/src/manager.rs:983-1018`: `recover_from_panic` zeigt nur versteckte Fenster.
  - `win/platform.rs:286-315`: Der `layered`-Satz liegt nur im Speicher. Die Heuristik in Z. 301-303 („von der App selbst layered“) greift danach.
  - `win/mod.rs:105-114`: Der Panic-Hook stellt nur Sichtbarkeit wieder her.
- **BESTÄTIGT:** `rv3_panic_recovery_leaves_focused_window_transparent`. Nach der Recovery bleibt das jetzt fokussierte Fenster b bei Alpha 200. Die neue Zustandsmaschine glaubt, es sei deckend, und gibt kein `SetAlpha None` aus.
- **Absturzvariante:**
  1. Nach einem echten Absturz (Abort, Taskkill) kennt die neue Instanz `layered` nicht.
  2. `set_alpha(None)` ist ein No-op, `set_alpha(Some)` kehrt früh zurück.
  3. Die Fenster bleiben transparent, bis das jeweilige Programm neu startet.
- **Fix:**
  - Vor dem Neustart der Zustandsmaschine `shutdown_effects()` der alten anwenden (Alpha, Rahmen, Stackbars), soweit möglich.
  - Den gesetzten Layered/Alpha-Satz mit `hidden.json` persistieren und beim Start zurücksetzen. Alternativ beim Start Fenster mit `GetLayeredWindowAttributes` = konfiguriertes Alpha erkennen.

**M4 – Ein toter Manager-Thread hinterlässt einen Zombie-Daemon, der auf Ping antwortet**
- **Fundstellen:**
  - `crates/daemon/src/win/mod.rs:205-213`: Der erste `manager.start()` ist ungeschützt. Endet der Thread, bekommt der UI-Thread kein Signal.
  - `win/mod.rs:222`: `ui.run()` läuft bis `Quit`.
  - `crates/daemon/src/ipc.rs:21`: Ping beantwortet der IPC-Thread selbst.
  - `manager.rs:340-360`: `shutdown()` ist nicht geschützt.
- **BESTÄTIGT** als Struktur, Auslöser VERMUTET.
- **Szenario:**
  1. Eine Panic beim ersten `start()` (Kernfehler bei einem bestimmten Desktop-Zustand) oder in `shutdown()` beendet den Manager-Thread.
  2. Der Prozess bleibt: Hotkeys bleiben registriert und werden verschluckt, das Instanz-Lock bleibt gehalten.
  3. `tesserac start` meldet „already running“, ein Neustart ist ohne Task-Manager unmöglich.
- **Fix:**
  - Thread-Rumpf komplett in `catch_unwind` packen.
  - Bei Thread-Ende immer `UiCmd::Quit` senden (Drop-Guard).
  - Ping über den Manager beantworten oder eine Liveness-Prüfung einbauen.

**M5 – Cloak-Ereignisse werden faktisch ignoriert (virtuelle Desktops)**
- **Fundstellen:**
  - `crates/daemon/src/manager.rs:521-525`: `Cloaked` → `WindowHidden(info)`.
  - `win/info.rs:116-119`: `visible = IsWindowVisible`, bleibt bei Cloak `true`.
  - Kern `events.rs:158-161`: „visible → stale“.
- **BESTÄTIGT:** `rv3_cloaked_window_keeps_its_tile`. Das gecloakte Fenster bleibt verwaltet, das andere Fenster behält die halbe Breite.
- **Szenario:**
  1. Ein Fenster wird auf einen anderen virtuellen Desktop verschoben, oder der Nutzer wechselt den Desktop.
  2. Die Kacheln bleiben reserviert, im Layout entstehen Löcher.
  3. Beim Uncloak von Fenstern des anderen Desktops werden sie in den aktuellen Workspace gezogen.
- **Fix:**
  - Den Cloak-Grund (`DWMWA_CLOAKED`-Wert, `DWM_CLOAKED_SHELL`) bzw. `IVirtualDesktopManager::IsWindowOnCurrentVirtualDesktop` auswerten.
  - Fenster anderer Desktops konsistent behandeln: ausblenden aus dem Layout, nicht vergessen.

### Niedrig
- **N1 – Hotkey-Fehler-Spam**
  - Fundstellen: `manager.rs:593-606`, `win/ui.rs:479-484`.
  - **BESTÄTIGT** (`rv3_hotkey_errors_are_reported_on_every_mode_exit`: 4 Ballons für denselben Konflikt).
  - Szenario: Jedes Neu-Registrieren des Basis-Satzes (z. B. beim Verlassen eines Modus) meldet einen dauerhaft belegten Hotkey erneut.
  - Fix: Bereits gemeldete Konflikte merken.
- **N2 – Unbegrenzt wachsende Maps im Executor**
  - Fundstelle: `win/platform.rs:117-123`. `layered`, `offsets`, `deferred` und `deferred_restore` werden bei Destroy nie bereinigt.
  - Bei HWND-Wiederverwendung wirken veraltete Daten: z. B. wird WS_EX_LAYERED von einer App entfernt, die selbst Layering nutzt. **BESTÄTIGT** (Analyse).
  - Fix: Bereinigung über einen `forget(window)`-Hook.
- **N3 – Aufgeschobene Positionen verlieren den DPI-Fix-up**
  - Fundstelle: `win/platform.rs:172-176`, `:216-220`. `cross_monitor` geht verloren, es werden alte Offsets genutzt.
  - Folge: Falsche Größe nach Monitorwechsel minimierter bzw. Minimize-versteckter Fenster bei gemischter DPI. **VERMUTET.**
- **N4 – `restore()` prüft „versteckt“ mit `IsWindowVisible`**
  - Fundstelle: `win/platform.rs:234-243`.
  - Im Minimize-Hiding-Modus sind versteckte Fenster sichtbar und ikonisch. Ein `Restore` für ein so verstecktes Fenster würde es anzeigen. **VERMUTET**; im getesteten Hot-Plug-Fall folgt ohnehin `Show`.
  - Fix: Gegen den eigenen Hidden-Satz prüfen.
- **N5 – `FocusDesktop` ohne Foreground-Lock-Workaround**
  - Fundstelle: `win/platform.rs:442-454`.
  - Folge: `SetForegroundWindow(GetShellWindow())` wird oft verweigert, und die Tastatur landet in einem zufällig aktivierten Fenster. **VERMUTET.**
- **N6 – Elevated: Tray verschwindet nach Explorer-Neustart**
  - Fundstellen: `win/ui.rs:213`, `:636-647`; `win/tray.rs:210`.
  - Es fehlt `ChangeWindowMessageFilterEx` für `TaskbarCreated` und `WM_TRAY`. Läuft Tessera elevated, blockiert UIPI die Nachrichten von Explorer. **VERMUTET.**
- **N7 – Periodische Wakeups**
  - Fundstellen: `manager.rs:39-41`; Doku `timers.rs:4-5` behauptet das Gegenteil.
  - Prune alle 30 s, Companion-Polling alle 2 s, solange die Bar läuft (Bar ist Default).
  - Fix: Prozessende ereignisgetrieben abwarten (`RegisterWaitForSingleObject`).
- **N8 – `fsync` auf dem Manager-Thread**
  - Fundstellen: `store.rs:26`, `manager.rs:880-889`.
  - `sync_all` (FlushFileBuffers) bei jedem Workspace-Wechsel verzögert die folgende Event-Verarbeitung (HDD: 10-30 ms).
- **N9 – `GetMessageW == -1` unbehandelt**
  - Fundstelle: `win/ui.rs:248`.
  - Folge: Endlosschleife im Fehlerfall.
- **N10 – Keine Tastenwiederholung**
  - Fundstelle: `win/ui.rs:392`.
  - `MOD_NOREPEAT` für alle Hotkeys verhindert gehaltene Tasten in Modi wie Resize.
- **N11 – Stopp wird verzögert**
  - Fundstellen: `manager.rs:390-402`, `win/ui.rs:618-628`.
  - Der Shutdown wird nicht priorisiert, und die innere Schleife verarbeitet nach dem Stopp noch bis zu 256 Nachrichten. Beim Abmelden kann die Event-Flut das 4-s-Fenster von `WM_ENDSESSION` aufbrauchen.
- **N12 – Rahmenbreite bei DPI-unaware Zielfenstern nicht skaliert**
  - Fundstelle: `win/border.rs:193`.
  - `GetDpiForWindow(target)` liefert dort 96. Fix: Monitor-DPI verwenden.
- **N13 – Reentranz-Updates gehen still verloren**
  - Fundstellen: `win/ui.rs:487-493`, `:637-645`.
  - Kommt `TaskbarCreated` während eines `Shell_NotifyIconW` (TRAY ausgeliehen), schlägt `try_borrow_mut` fehl. Das Icon wird bis zum nächsten Status-Update nicht neu angelegt.
- **N14 – Tray-Icon**
  - Fundstellen: `win/tray.rs:254-255`, `icon.rs:367-372`.
  - Die Maske aus `CreateBitmap(…, None)` ist undefiniert. Premultiplied Alpha wird an `CreateIconIndirect` übergeben, das Straight Alpha erwartet; die Kanten werden leicht dunkler. **VERMUTET.**
- **N15 – Falsche Doku-Aussagen**
  - `win/platform.rs:3-6` (nicht blockierend, vgl. H2).
  - `hotkeys.rs:1` („whkd's app specific blocks“, nicht implementiert).
  - `common/src/process.rs:21` (eigene Konsole, vgl. H1).
  - `timers.rs:4-5` (keine periodischen Wakeups, vgl. N7).
  - `core/src/wm/session.rs:113` (vgl. H3).
- **N16 – Reine DPI-Wechsel auf Monitoren ohne Taskleiste werden nicht erkannt**
  - Fundstelle: `win/ui.rs:586-601`.
  - Es gibt keine Behandlung von `WM_DPICHANGED` bzw. allgemeinem `WM_SETTINGCHANGE`. **VERMUTET.**
- **N17 – `focus()` pollt mit `sleep`**
  - Fundstelle: `win/platform.rs:253-258`.
  - Bis zu 50 ms Blockade des Managers pro Fokus auf ein langsames oder hängendes Fenster.

## Was für eine höhere Note nötig wäre
1. **H1–H3 beheben**, jeweils mit Regressionstest:
   - Konsole nur im Foreground-Modus.
   - Kein synchrones `SetWindowLongPtrW` auf dem Manager-Thread.
   - Identität (PID+Startzeit, EXE, Klasse) bzw. Boot-ID für Session und `hidden.json`; `adopt` nur für manageable Fenster.
2. **M1–M5 beheben:**
   - Zielgeometrie für MFF.
   - Nicht an maximierten Fenstern messen.
   - Dekorationen bei Recovery und nach Absturz zurücksetzen.
   - Thread-Supervision mit garantiertem Quit, ehrlicher Ping.
   - Cloak-Grund bzw. virtuelle Desktops behandeln.
3. **Fake realistischer machen:**
   - Asynchrone Effects und Echo-Events (verzögert, umsortiert).
   - Beide Hiding-Modi, Maximize/Cloak, Handle-Wiederverwendung.
   - Einen **Property-Test auf Manager-Ebene** ergänzen (proptest ist schon Dependency), mit Orakel „kein Fenster dauerhaft versteckt, kein fremdes Fenster gezeigt“.
4. **CI mit Windows-Runner:** Clippy, Tests und mindestens ein Smoke-Test des echten Executors (z. B. mit Testfenstern im eigenen Prozess, inkl. hängendem Fenster).
5. **Feature-Lücken schließen:** Cloak-Hiding (komorebi-Default), Umgang mit virtuellen Desktops, App-spezifische Hotkeys/Pass-through, Tastenwiederholung, Titelleisten entfernen, Vollbild-Erkennung.
6. **Nutzer- und Betriebsdoku** (Start/Autostart, Recovery, Elevation, Win10-Rahmen, Grenzen) und Korrektur der Aussagen aus N15.

## Begründung der Note
**Was für die Note spricht:** Architektur und Handwerk des Daemons sind überdurchschnittlich: testbare Plattform-Abstraktion, konsequent asynchrone Win32-Aufrufe, reentranzfeste Callbacks, Crash-Recovery mit mehreren Ebenen, strikte Lints und SAFETY-Kommentare auf beiden Targets. Der Vertragsbruch beim Batching ist mit 203a71f korrekt behoben. Meine Robustheitstests zu Echos, Minimize-Hiding, Hot-Plug/Resume, Reload und kaputten Session-Dateien sind grün.

**Warum nicht bestanden:**
- Für „enterprise-grade / bug proof“ reichen drei hohe Fehler. Jeder trifft eine Kernzusage:
  - Der dokumentierte Startweg macht die Lebensdauer des Daemons vom Terminal abhängig (H1).
  - Ein einzelnes hängendes Programm kann den ganzen Window-Manager einfrieren, entgegen der eigenen Zusicherung (H2).
  - Nach einem Reboot kann Tessera fremde, absichtlich versteckte Fenster anzeigen oder kacheln (H3). Das ist genau die Fehlerklasse „Fenster tauchen auf bzw. verschwinden“, gegen die Tessera antritt.
- Dazu kommen fünf mittlere Fehler. Einer davon (M1) trifft die Standardkonfiguration bei jeder Verschiebung.
- Die Tests prüfen den Manager nur gegen einen synchronen Fake ohne Echos und Asynchronität. Die Windows-Schicht ist ungetestet, CI gibt es nicht.
- Gegenüber komorebi fehlen spürbare Daemon-Features: Cloak-Hiding als Default-Modus, virtuelle Desktops, App-spezifische Hotkeys.

Die gewichtete Rechnung ergibt **7.2**. Das ist ein solides Fundament, aber noch nicht produktionsreif.

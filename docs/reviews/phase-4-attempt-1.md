# Review Phase 4 – Statusleiste tessera-bar (Versuch 1)
**Note: 7.7 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

`tessera-bar` ist sorgfältig gebaut.
- **Aufbau:** Der plattformunabhängige Kern trägt die Logik und ist gut getestet. Die Windows-Schicht ist dünn und mit Sinn für Win32-Semantik geschrieben (Reentranz der Fensterprozedur, AppBar-Protokoll, Device-Lost, Per-Monitor-DPI v2, TaskbarCreated, ABN_FULLSCREENAPP, Sleep/Resume, Aufräumen nach Panic, Job-Objekte mit Timeout).
- **Prüfungen:** Alle 81 Tests laufen grün. Clippy ist mit `-D warnings` für Linux und `x86_64-pc-windows-msvc` sauber. Alle 117 `unsafe`-Blöcke haben einen `SAFETY`-Kommentar.
- **Laufzeitfehler:** Ich habe keinen hohen oder kritischen Fehler gefunden.

Für eine Note über 8.5 reicht das aus drei Gründen nicht:
1. **Feature-Abstand zu yasb.** Es fehlen Systray, WLAN, Bluetooth, Helligkeit, Mikrofon, GPU, Wetter, Kalender und Popups. Workspace-Labels hängen nicht vom Zustand ab. Pro Monitor lassen sich keine eigenen Widgets oder Positionen festlegen. Das Styling ist eingeschränkt, und eine Migration von yasb gibt es nicht.
2. **Fehler in der Migration** (`tesserac migrate --bar`, nur für komorebi-bar), bestätigt durch Tests: Standard-Widgets werden untergemischt, die Uhr erscheint doppelt, und die Position wird nicht übernommen, obwohl die Doku das zusagt.
3. **Vermutete Probleme unter Windows mittlerer Schwere:** Läuft die Leiste mit erhöhten Rechten, werden Nachrichten von Explorer per UIPI blockiert. Außerdem holt sich der Medien-Thread eine Medien-Session nicht nach, wenn ein Ereignis ausbleibt.

Der Code wurde nie unter Windows ausgeführt; Speicher- und CPU-Ziel sind daher nicht gemessen.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | Reentranz, AppBar, Device-Lost, DPI, Hot-Plug, Explorer-Neustart, Vollbild, Resume, Panic-Cleanup, Timeouts und Kill von Prozessbäumen sind durchdacht. Abzug für vermutete mittlere Probleme (P4-M1 UIPI, P4-M2 Medien), einen bestätigten kleinen Layoutfehler (P4-N1), einige Kanten (P4-N5 bis P4-N10) und das Restrisiko, dass nie unter Windows getestet wurde. |
| Feature-Vollständigkeit vs. yasb | 20 % | 6.0 | Der Kern ist da: 17 Widget-Arten, `on_*`-Aktionen mit beliebigen `tesserac`-Befehlen, `alt_format`, Schwellwerte, Tooltips, robuste eigene Befehle, Farbthemen, Multi-Monitor mit Index-Abgleich zum WM. Es fehlen viele gängige yasb-Widgets, Popups, zustandsabhängige Workspace-Labels, Layout-Icon-Mapping, Stack- und Control-Widgets für komorebi sowie Konfiguration pro Monitor. Das Styling ist dünn (keine Schrift, Rahmen, Hover oder Blur pro Widget). Keine yasb-Migration, die komorebi-bar-Migration ist fehlerhaft (P4-M3, P4-N3, P4-N4). |
| Testqualität & Abdeckung | 15 % | 7.5 | Sehr gute Logiktests, darunter Property-Tests für Layout, Format und Text sowie Tests, die die Doku gegen den Code prüfen. Ungetestet bleiben extrahierbare Plattformlogik (Mailbox-Koaleszenz, Sampler-Scheduling und -Deduplizierung, Medien-Koaleszenz, AppBar-Requery). Der Layoutfehler P4-N1 und die Migrationsfehler sind trotz der Tests durchgerutscht. |
| Performance / geringe Last | 10 % | 8.5 | Ereignisgetrieben, Mailbox behält nur den neuesten Wert, Uhr tickt nur bei Bedarf jede Sekunde, Dirty-Flags pro Leiste, Text-Layout-Cache pro Zelle, kein Busy-Loop. Abzüge: Jedes Daemon-Ereignis wird als voller JSON-Snapshot geparst. Jeder Lauf eines eigenen Befehls macht einen systemweiten Toolhelp-Thread-Snapshot (P4-N12). Gleiche Intervalle werden nicht gebündelt. Das RAM-Ziel ist mit Hardware-D3D11 nicht nachgewiesen. |
| Codequalität | 10 % | 9.0 | Klare Modulgrenzen, RAII-Wrapper, durchgängige `SAFETY`-Kommentare, keine `unwrap`/`expect` im Produktivcode, ausführliche Moduldoku. Kleinigkeiten: `ComGuard` ist doppelt vorhanden, die Toolhelp-Lösung zum Fortsetzen des Prozesses ist umständlich. |
| Dokumentation | 10 % | 8.0 | `docs/bar.md` ist umfassend und stimmt mit dem Code überein; das wird durch Tests erzwungen. Abzug: Die Zusage zur Migration ist falsch (Position, Farben), für yasb-Umsteiger gibt es nichts, und die fehlende Konfiguration pro Monitor wird nicht erwähnt. |

**Rechnung:** 0.35·8.0 + 0.20·6.0 + 0.15·7.5 + 0.10·8.5 + 0.10·9.0 + 0.10·8.0 = 2.800 + 1.200 + 1.125 + 0.850 + 0.900 + 0.800 = **7.675 ≈ 7.7**

## Ausgeführte Prüfungen

- **Arbeitskopie:** Kopie nach `/tmp/review-copy-p4` über `tar`, weil `rsync` nicht installiert ist; `target` und `.claude` wurden ausgeschlossen. Das Original blieb unverändert (`git status` leer).
- **Tests:** `cargo test -p tessera-bar` ergibt 81 bestanden, 0 fehlgeschlagen.
- **Clippy Linux:** `cargo clippy -p tessera-bar --all-targets -- -D warnings` ist sauber.
- **Clippy Windows:** `cargo clippy -p tessera-bar --all-targets --target x86_64-pc-windows-msvc -- -D warnings` ist sauber, mit Workspace-Lints `undocumented_unsafe_blocks`, `unwrap_used` und `expect_used`.
- **Code-Lektüre:** Alle 13 plattformunabhängigen Module und alle 17 Module unter `src/platform/` vollständig gelesen. Dazu `crates/config/src/bar.rs`, `validate.rs` (Abschnitt bar), `migrate/bar.rs`, `crates/ipc` (Client und Typen) sowie die Companion-Überwachung im Daemon (`supervisor.rs`, `manager.rs`) und `tessera_common::process::spawn_companion`.
- **Eigene Tests**, alle 6 schlagen fehl, abgelegt in `/tmp/review-p4-tests.rs`:
  - `space_freed_by_dropping_is_given_back_to_truncated_cells`: Titel bleibt 55 statt 600 DIP breit, obwohl 984 DIP frei sind.
  - `portrait_monitor_with_default_widgets`: Titel 55 DIP (natürlich 420), 35 DIP bleiben ungenutzt.
  - `bar_position_is_converted_or_reported`: Position weder übernommen noch im Report erwähnt.
  - `focused_container_becomes_the_title_widget`: Ergebnis ist `left = ["workspaces","layout"]`, ohne `title`.
  - `sections_missing_in_komorebi_bar_are_empty_after_migration`: `center = ["clock"]` und `right = ["clock"]`, also zwei Uhren.
  - `missing_right_section_does_not_add_default_widgets`: Es entstehen die Standard-Widgets `media, cpu, memory, network, volume, battery, power`.
- **Aufräumen:** `/tmp/review-target-p4`, `/tmp/review-target-p4-win` und `/tmp/review-copy-p4` sind gelöscht.

## Stärken

- **Reentranz-Konzept** (`platform/window.rs`): Die `App` liegt in einem `RefCell`. Gesendete Nachrichten, die während eines Borrows ankommen, werden korrekt behandelt:
  - Sie werden neu gepostet: `WM_DPICHANGED`, `ABN_*`, `TaskbarCreated`, `SPI_SETWORKAREA`.
  - `WM_DPICHANGED` wird dabei ohne den nur kurz gültigen `RECT`-Zeiger gepostet.
  - Modale Schleifen (Power-Menü, MessageBox) laufen erst nach dem Borrow (`Deferred`).
  - Nach einem Panic wird die `App` nicht mehr angefasst.
- **AppBar-Protokoll** (`appbar.rs`, `bar.rs`):
  - `ABM_WINDOWPOSCHANGED` und `ABM_ACTIVATE` werden gesendet.
  - Der Requery konvergiert und erzeugt keinen Ping-Pong.
  - Ein unbrauchbares Shell-Band wird verworfen (`usable_band`).
  - Nach `TaskbarCreated` wird erst abgemeldet und dann neu angemeldet.
  - Die Registrierungen liegen in einer prozessweiten Liste. `WM_ENDSESSION`, der Konsolen-Handler und der Panic-Hook (`try_lock`, ohne Deadlock) melden sie alle ab.
- **Grafik** (`gfx.rs`): Composition-Swapchain mit Premultiplied Alpha, DComp-Visual pro Fenster. Device-Lost wird über `D2DERR_RECREATE_TARGET` und `DXGI_ERROR_DEVICE_REMOVED/RESET` erkannt. Danach werden Device und Surfaces neu erstellt, Text-Layouts überleben. Fallback auf WARP.
- **Threading:** Die UI blockiert nie.
  - IPC, Befehle, Sampler, Audio (MTA, Callbacks leiten nur weiter) und Medien (MTA, jeder WinRT-Aufruf mit 3-s-Timeout und `Cancel`) laufen auf eigenen Threads.
  - Die Mailbox koalesziert ohne Race; ich habe die Reihenfolge Flag vor Lock geprüft.
  - Der Sampler wartet über `recv_deadline` statt per Busy-Loop und richtet die Uhr an Sekunde oder Minute aus.
  - Nach Resume und `WM_TIMECHANGE` richtet er sie neu aus.
- **Eigene Befehle** (`command.rs`):
  - Der Prozess startet suspendiert und kommt in ein Job-Objekt mit `KILL_ON_JOB_CLOSE`, erst danach wird er fortgesetzt.
  - Nach 10 s wird der ganze Prozessbaum beendet.
  - Höchstens ein Lauf pro Widget ist gleichzeitig aktiv.
  - Die Ausgabe wird als UTF-8 oder in der OEM-Codepage dekodiert und von ANSI- und Bidi-Steuerzeichen bereinigt.
- **Unicode:** Kürzen nach Grapheme-ähnlichen Clustern (Emoji-ZWJ, Flaggen, kombinierende Zeichen); Fenstertitel werden bereinigt (Bidi-Overrides, Steuerzeichen).
- **Layout:** Water-Filling-Kürzung, definierte Reihenfolge beim Weglassen, Zentrum weicht aus, Hit-Testing inklusive der Lücken beim Scrollen. Abgedeckt durch einen Property-Test mit 3000 Zufallsfällen.
- **Doku-Konsistenz per Test** (`doc_examples.rs`): Alle TOML-Beispiele müssen gültig sein. Jede `[bar]`- und Widget-Option sowie jede Widget-Art mit Standardformat muss dokumentiert sein.
- **Multi-Monitor:** Monitore werden per ID dem Index des WM zugeordnet; ohne Daemon gilt eine konsistente Fallback-Reihenfolge. Anzeigeänderungen werden 300 ms entprellt, DPI pro Leiste, Tooltips skalieren mit der DPI.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**P4-M1 – Mit erhöhten Rechten blockiert UIPI `TaskbarCreated` und die AppBar-Callbacks** — VERMUTET
- **Fundstellen:** `crates/bar/src/platform/window.rs:120`, `crates/bar/src/platform/appbar.rs:61`, `crates/bar/src/platform/app.rs:237`, `crates/common/src/process.rs:63`
- **Szenario:**
  - Der Daemon kann erhöht laufen; er wertet `platform.elevated()` aus.
  - `spawn_companion` startet die Leiste mit demselben Token, sie läuft also auch mit hoher Integrität.
  - Explorer (mittlere Integrität) schickt `TaskbarCreated` (eine registrierte Nachricht ≥ 0xC000) und den `uCallbackMessage` `WM_APP+2` (`ABN_POSCHANGED`/`ABN_FULLSCREENAPP`). UIPI verwirft beides stillschweigend.
  - Folge: Nach einem Explorer-Neustart wird die Leiste nicht neu registriert. Die Work-Area wird wieder voll, der Daemon kachelt Fenster über die nicht-topmost AppBar, und `hide_on_fullscreen` wirkt nicht.
  - `ChangeWindowMessageFilterEx` kommt in der Crate nicht vor.
- **Fix:** Für jedes Leistenfenster und den Controller `ChangeWindowMessageFilterEx(hwnd, TASKBAR_CREATED, MSGFLT_ALLOW)` und dasselbe für `WM_APP_APPBAR` aufrufen. Alternativ die Companions vom erhöhten Daemon mit nicht erhöhtem Token starten; dann laufen auch eigene Befehle nicht als Admin.

**P4-M2 – Eine neue Medien-Session wird ohne `CurrentSessionChanged` nie aufgegriffen** — VERMUTET
- **Fundstellen:** `crates/bar/src/platform/media.rs:259-264` und `:297`
- **Szenario:**
  - Beim Start spielt nichts, also ist `session` gleich `None`.
  - Der Sicherheits-Poll (≥ 15 s) liest im Zweig `Err(Timeout)` nur die bereits abonnierte Session neu. `manager.GetCurrentSession()` wird nicht erneut abgefragt.
  - Dasselbe passiert, wenn die Registrierung von `CurrentSessionChanged` fehlschlägt (`token = None`, nur geloggt) oder das als unzuverlässig bekannte Ereignis ausbleibt. Dann bleibt das Medien-Widget dauerhaft leer, oder es zeigt eine tote Session.
  - Die Moduldoku verspricht ein „safety net“; es deckt diesen Fall nicht ab.
- **Fix:** Im Timeout-Zweig `GetCurrentSession()` mit der abonnierten Session vergleichen, etwa über `SourceAppUserModelId`, und bei Abweichung neu abonnieren. Zusätzlich `SessionsChanged` abonnieren.

**P4-M3 – Die komorebi-bar-Migration mischt Tessera-Standard-Widgets unter (Uhr doppelt)** — BESTÄTIGT (Tests `sections_missing_in_komorebi_bar_are_empty_after_migration`, `missing_right_section_does_not_add_default_widgets`)
- **Fundstelle:** `crates/config/src/migrate/bar.rs:116-127`
- **Szenario:**
  - Die Abschnitte werden nur ersetzt, wenn sie in `komorebi.bar.json` vorhanden sind. Häufig fehlt `center_widgets`.
  - Dann bleibt `center = ["clock"]` stehen, und mit einem `Time`-Widget rechts zeigt die migrierte Leiste die Uhr zweimal, beide mit dem migrierten Format.
  - Fehlt `right_widgets`, erscheinen ungefragt `media, cpu, memory, network, volume, battery, power`.
  - Der Report erwähnt das nicht.
- **Fix:** Bei vorhandener `komorebi.bar.json` alle drei Abschnitte mit `[]` initialisieren. Für Namenskollisionen (`clock` mehrfach) eindeutige Namen erzeugen, zum Beispiel `clock-2`.

### Niedrig

**P4-N1 – Platz, der durch Weglassen frei wird, geht nicht an gekürzte Zellen zurück** — BESTÄTIGT (2 Tests)
- **Fundstelle:** `crates/bar/src/layout.rs:271-281`
- **Szenario:**
  - `water_fill` kürzt alle kürzbaren Zellen auf ihr Minimum, danach werden Zellen weggelassen. Der dadurch freie Platz bleibt ungenutzt.
  - Hochkant-Monitor (720 DIP) mit Standard-Widgets: Der Titel bleibt 55 DIP breit (etwa 3 Zeichen), obwohl 35 DIP frei sind.
  - Mit breiter Uhr: Der Titel bleibt bei 55 DIP, obwohl 984 DIP frei sind.
- **Fix:** Nach dem Weglassen `water_fill` mit dem verbleibenden Überschuss von den natürlichen Breiten aus erneut ausführen.

**P4-N2 – `backdrop = "mica"/"acrylic"` wirkt bei einem nie aktivierten Fenster wohl nur als Füllfarbe** — VERMUTET
- **Fundstellen:** `crates/bar/src/platform/system.rs:202-230`, `crates/bar/src/platform/window.rs:158`
- **Szenario:** DWM-Systembackdrops zeigen bei inaktiven Fenstern den Fallback. Die Leiste ist `WS_EX_NOACTIVATE` und daher nie aktiv. Den Blur von yasb (`SetWindowCompositionAttribute`) gibt es nicht.
- **Fix:** Unter Windows prüfen. Gegebenenfalls `ACCENT_ENABLE_ACRYLICBLURBEHIND` nutzen oder die Doku anpassen.

**P4-N3 – Die Doku verspricht eine Konvertierung von Position und Farben, die nicht stattfindet** — BESTÄTIGT (Test `bar_position_is_converted_or_reported`)
- **Fundstellen:** `docs/bar.md:425-428`, `crates/config/src/migrate/bar.rs:86-115`
- **Szenario:** `position` wird ignoriert. Von den Farben werden nur `background` und `transparency_alpha` übernommen, `theme` nicht. Der Report schweigt zur Position.
- **Fix:** Position grob ableiten (oben/unten) oder als „approximated“ melden. Die Doku korrigieren.

**P4-N4 – `focused_container` wird nicht erkannt** — VERMUTET zum komorebi-Schema; der Test bestätigt, dass der Schlüssel ignoriert wird
- **Fundstelle:** `crates/config/src/migrate/bar.rs:60`
- **Szenario:** Neuere komorebi-bar-Versionen nennen das Fenster-Widget `focused_container` (Alias `focused_window`). Nach der Migration fehlt der Titel.
- **Fix:** Beide Schlüssel akzeptieren.

**P4-N5 – Der Befehls-Thread hat keinen Request-Timeout**
- **Fundstellen:** `crates/bar/src/platform/ipc.rs:125-151`, `crates/ipc/src/client.rs:88`
- **Szenario:** Hängt der Daemon, blockiert `request` den Befehls-Thread für immer. Nach 32 Batches werden Klicks still verworfen. Die UI hängt dabei nicht.
- **Fix:** Lese-Timeout (overlapped I/O oder ein Watchdog-Thread), danach eine neue Verbindung.

**P4-N6 – Log-Spam bei dauerhaftem IPC-Fehler** — BESTÄTIGT (Analyse)
- **Fundstelle:** `crates/bar/src/platform/ipc.rs:252-253`
- **Szenario:** Bei Protokoll-Mismatch oder einer verweigerten Pipe entsteht alle 5 s eine `warn`-Zeile, also rund 17 000 pro Tag.
- **Fix:** Wie bei `NotRunning` nur Zustandswechsel loggen.

**P4-N7 – Vollbild: Verstecken nur beim Ereignis, die Nachkontrolle macht nur sichtbar** — VERMUTET
- **Fundstellen:** `crates/bar/src/platform/app.rs:581-587`, `crates/bar/src/platform/bar.rs:289-293`
- **Szenario:** Ist das Vollbildfenster beim Eintreffen von `ABN_FULLSCREENAPP(TRUE)` noch nicht Vordergrundfenster, bleibt die Leiste sichtbar. Im Topmost-Modus liegt sie dann über Spiel oder Video.
- **Fix:** Kurz nach dem Ereignis erneut prüfen, oder `recheck_fullscreen` symmetrisch machen, solange eine Vollbild-Meldung aktiv ist.

**P4-N8 – Nach Device-Lost committet der Retry das falsche DComp-Device** — VERMUTET
- **Fundstelle:** `crates/bar/src/platform/gfx.rs:188-194`
- **Szenario:** Bei `WINDOW_ALREADY_COMPOSED` wird das neue Device committet, während das alte Target noch am alten Device hängt. Die Leiste bleibt dann leer, bis sich etwas ändert.
- **Fix:** Das alte DComp-Device vor dem Neuaufbau explizit committen oder freigeben; einen Retry-Timer setzen statt `dirty = false`.

**P4-N9 – Ohne Explorer (eigene Shell) ist eine `reserve_space`-Leiste weder reserviert noch topmost**
- **Fundstellen:** `crates/bar/src/platform/bar.rs:81-82`, `:121-128`
- **Szenario:** `topmost` wird aus der Konfiguration abgeleitet, nicht daraus, ob die Registrierung gelang. Fenster überdecken die Leiste.
- **Fix:** Wenn die Registrierung scheitert, `HWND_TOPMOST` setzen.

**P4-N10 – Harter Absturz (SEH, abort) hinterlässt die reservierte Fläche**
- **Fundstelle:** `crates/bar/src/platform/mod.rs:107-114`
- **Szenario:** Nur Panics werden behandelt. Das ist dokumentiert, für „bug proof“ aber dünn.
- **Fix:** Einen Vectored- oder Unhandled-Exception-Filter mit `ABM_REMOVE` einrichten; alternativ prüft der Daemon nach einem Absturz stale AppBars.

**P4-N11 – Sleep über `SetSuspendState`** — VERMUTET
- **Fundstelle:** `crates/bar/src/platform/power.rs:130-142`
- **Szenario:** Auf Modern-Standby-Geräten funktioniert der Aufruf oft nicht; der Fehler landet nur im Log. Die Menütexte sind fest auf Englisch und nicht konfigurierbar.
- **Fix:** Ein Fallback auf Modern-Standby-Geräten (z. B. Bildschirm aus), Rückmeldung an den Nutzer statt nur Log, konfigurierbare Menüeinträge.

**P4-N12 – Systemweiter Toolhelp-Thread-Snapshot pro Lauf eines eigenen Befehls**
- **Fundstelle:** `crates/bar/src/platform/command.rs:77-107`
- **Szenario:** Unnötig teuer.
- **Fix:** `CreateProcessW` direkt mit `PROC_THREAD_ATTRIBUTE_JOB_LIST` aufrufen oder den Thread-Handle behalten.

**P4-N13 – Tastaturlayout des Vordergrund-Threads** — VERMUTET
- **Fundstelle:** `crates/bar/src/platform/sampler.rs:319-331`
- **Szenario:** Bei UWP-Apps (ApplicationFrameHost) und Konsolen ist der Wert ungenau.

**P4-N14 – Polling läuft weiter, während die Sitzung gesperrt oder der Bildschirm aus ist**
- **Szenario:** Es gibt keine WTS-Session-Benachrichtigung. Das betrifft nur den Energieverbrauch.

## Was für eine höhere Note nötig wäre

1. **Robustheit:** P4-M1 (UIPI-Filter oder nicht erhöhter Start) und P4-M2 (Medien-Session nachholen) beheben. Dazu P4-N5, P4-N6, P4-N8 und P4-N9.
2. **Migration:** P4-M3, P4-N3 und P4-N4 beheben und mit Tests absichern. Für die Zielgruppe yasb zusätzlich `tesserac migrate --yasb config.yaml [styles.css]` mit Report anbieten.
3. **Features gegenüber yasb**, mindestens:
   - Systray.
   - WLAN und Bluetooth.
   - Helligkeit und Mikrofon.
   - Kalender-Popup an der Uhr.
   - Lautstärke-Popup oder -Slider.
   - Zustandsabhängige Workspace-Labels (`active`/`populated`/`empty`).
   - Layout-Icon-Mapping.
   - Konfiguration pro Monitor (eigene `left`/`center`/`right`, Position und Höhe pro Monitor).
   - Styling pro Widget (Schrift, Rahmen, Padding, Hover).
   - Ein „offline“-Label statt verschwindender WM-Widgets.
4. **Tests:** Plattformlogik so herauslösen, dass sie unter Linux testbar ist: Mailbox-Koaleszenz, `build_jobs`/Deadlines des Samplers, Medien-Koaleszenz, Requery-Entscheidung. Eine Layout-Eigenschaft ergänzen: „Freier Platz und gleichzeitig gekürzte Zellen kommen nicht vor.“
5. **Nachweis der Ressourcenziele:** Messung unter Windows (Working Set und Private Bytes mit Hardware-Device, CPU im Leerlauf), etwa mit einer optionalen Selbstmessung im Log.

## Begründung der Note

- **Code:** Technisch gehört die Leiste zum Besten im Projekt. Die schwierigen Win32-Themen (Reentranz, AppBar-Lebenszyklus, Device-Lost, DPI, Prozessbäume) sind bewusst und dokumentiert gelöst. Die Logik ist mit guten Property- und Doku-Tests abgesichert.
- **Fehler:** Bestätigt sind nur Fehler niedriger Schwere in der Laufzeit (Layout) und mittlerer Schwere in der Migration. Hinzu kommen zwei plausible mittlere Probleme in der Windows-Integration (UIPI bei erhöhtem Daemon, Medien-Session ohne Nachholen).
- **Hauptgrund für die Note:** Das Kriterium „Feature-Vollständigkeit vs. yasb“ zählt 20 %. Wer von yasb kommt, findet einen soliden Grundbestand, aber weder viele vertraute Widgets und Popups noch Konfiguration pro Monitor, noch eine Migration seiner yasb-Konfiguration. Die vorhandene komorebi-bar-Migration erzeugt nachweislich eine andere Leiste als das Original.
- **Ergebnis:** Der gewichtete Mittelwert ist 7.7 und liegt damit unter der Schwelle von 8.5, also **NICHT BESTANDEN**.

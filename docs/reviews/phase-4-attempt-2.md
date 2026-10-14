# Review Phase 4 – Statusleiste tessera-bar (Versuch 2)
**Note: 8.2 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Der Merge 2f9c2e3 hat die Leiste deutlich vorangebracht.
- **Befunde aus Versuch 1:** Alle drei mittleren und alle vierzehn niedrigen Befunde sind behoben, ebenso fast alle Punkte aus „Was für eine höhere Note nötig wäre“. Die Windows-Fixes (UIPI-Filter, Device-Lost, Crash-Filter, Medien-Session) sind nur durch Lektüre geprüft, weil der Code hier nicht unter Windows läuft.
- **Funktionsumfang:** 24 Widget-Arten, Popups (Kalender, Slider, Power-Menü), Bar-Aktionen, Konfiguration pro Monitor (`[[bar.overrides]]`), Styling pro Widget mit Hover, zustandsabhängige Workspace-Labels, Layout-Icons, Offline-Label, `--stats` und eine yasb-Migration. Gegenüber yasb fehlen vor allem echte Tray-Icons (bewusst als Knopf gelöst und begründet), Medien-Steuerknöpfe, Taskleiste, Benachrichtigungen und Diagramme.
- **Robustheit der Laufzeit:** Die neuen Plattformmodule sind sorgfältig: WinHTTP mit Timeouts und Größenlimit, WinRT/WMI mit Timeouts und `Cancel`, Job-Objekte ohne Toolhelp-Snapshot, Poller pro Quelle, Pausieren bei Sperre und Display aus. Clippy ist auf Linux und `x86_64-pc-windows-gnu` mit `-D warnings` sauber, alle 302 vorhandenen Tests sind grün, und meine Fuzz-Tests (rund 90 000 Eingaben für Formate, Uhrformate, CSS, YAML, yasb- und komorebi-bar-Konfigurationen) finden keinen Panic.

Für 8.5 reicht das aus drei Gründen nicht:
1. **Zwei bestätigte mittlere Fehler in der yasb-Migration.**
   - V2-M1: Ein yasb-Setup mit `screens: ['primary']` und einer zweiten Leiste auf einem benannten Monitor (oder `['primary', 'DELL …']`) verliert nach der Migration die Leiste auf einem Monitor.
   - V2-M2: Bei `windows_app_bar: false` reserviert die migrierte Leiste keinen Platz, der Work-Area-Offset von komorebi wird trotzdem um die Leistenhöhe gekürzt. Die Leiste verdeckt dann 24 px jedes gekachelten Fensters.
2. **Die Referenz `docs/configuration.md` ist für `[bar]` veraltet.** Es fehlen 32 Einträge, darunter `overrides`, alle neuen Widget-Optionen und sieben Widget-Arten. Einige Aussagen sind falsch (`backdrop` ohne `blur`, `on_*` nur als Befehle). `docs/migration.md` nennt diese Datei aber „die vollständige Referenz“.
3. **Eine Reihe kleiner, bestätigter Fehler,** vor allem im CSS-Leser der yasb-Migration und an Kanten der Laufzeit (siehe V2-N1 bis V2-N19).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | Alle Befunde aus Versuch 1 sind behoben. Die neuen Windows-Module sind sauber gebaut: Timeouts, Abbruch, RAII für Handles, keine `unwrap`. Die Parser sind gegen Fuzzing robust. Abzug für zwei bestätigte mittlere Migrationsfehler (V2-M1, V2-M2), mehrere bestätigte kleine Fehler (V2-N2 bis V2-N10) und das Restrisiko, dass nichts unter Windows ausgeführt wurde. |
| Feature-Vollständigkeit (vs. yasb) | 20 % | 8.5 | Punkt 3 aus Versuch 1 ist vollständig umgesetzt: WLAN, Bluetooth, Helligkeit, Mikrofon, GPU, Wetter, Kalender, Slider, Power-Menü, Konfiguration pro Monitor, Styling pro Widget, Hover, Zustands-Labels, Layout-Icons, Offline-Label, yasb-Migration. Abzug: Tray nur als Knopf „ausgeblendete Symbole“, keine Medien-Steuerknöpfe oder Thumbnails, keine Taskleiste, keine Benachrichtigungen, keine Diagramme oder Histogramme, keine zweite Leiste pro Monitor, kein Auto-Hide. |
| Testqualität & Abdeckung | 15 % | 8.0 | Die Plattformlogik ist herausgelöst und getestet: Mailbox inklusive Nebenläufigkeit, Scheduler, Shell-Entscheidungen, Medien-Koaleszenz, Verbindungslog, Popups, Power-Menü, Wetter-Policy. Dazu 134 Unit-Tests und eine Layout-Eigenschaft „kein freier Platz bei Kürzung“. Lücken: Die yasb-Migration (1 573 Zeilen) hat nur 8 Tests und keinen Fuzz-Test; meine Tests finden dort zwei mittlere Fehler. Der Layout-Property-Test lässt Widget-Ränder und mehrzellige Widgets aus (V2-N2). Kein Test hält `configuration.md` aktuell. |
| Performance / geringe Last | 10 % | 8.5 | Ereignisgetrieben, Deduplizierung, Pausieren bei Sperre und Display aus, ein Thread pro Poller-Art nur bei Bedarf, Wetter selten und mit Backoff, keine Textkopien pro Frame. `--stats` misst die Ziele. Abzug: keine Messdaten unter Windows. Jedes Daemon-Ereignis wird weiterhin als voller JSON-Snapshot geparst und löst zusätzlich `reconcile` aus (135 Allokationen bei 2 Monitoren, V2-N19). Die GPU-Zähler sind teuer (dokumentiert). |
| Codequalität | 10 % | 9.0 | Klare Trennung von reinem Kern und dünner Windows-Schicht, ausführliche Modul-Doku, durchgängige `SAFETY`-Kommentare (Clippy-Lint `undocumented_unsafe_blocks` auf dem Windows-Ziel grün), RAII-Wrapper für WinHTTP, WLAN, PDH, WMI-`VARIANT` und Menüs. Kleinigkeiten: `yasb.rs` ist sehr lang (mehrere `too_many_lines`), ein rustdoc-Lint mit `--document-private-items`. |
| Dokumentation | 10 % | 7.5 | `docs/bar.md` ist umfassend, durch Tests an den Code gebunden und erklärt auch Grenzen (Tray, Mica, Wi-Fi-Standortrecht, Modern Standby). `docs/migration.md` beschreibt die yasb-Abbildung genau. Abzug: Der `[bar]`-Teil von `docs/configuration.md` ist veraltet und teilweise falsch (V2-N1). Kleinere Unstimmigkeiten bei der Wetter-Policy (V2-N4) und bei der Offset-Aussage der Migration (V2-M2). |

**Rechnung:** 0.35·8.0 + 0.20·8.5 + 0.15·8.0 + 0.10·8.5 + 0.10·9.0 + 0.10·7.5 = 2.800 + 1.700 + 1.200 + 0.850 + 0.900 + 0.750 = **8.20 ≈ 8.2**

## Status der Befunde aus Versuch 1

| ID | Befund | Status | Beleg |
|---|---|---|---|
| P4-M1 | UIPI blockiert `TaskbarCreated` und AppBar-Callbacks bei erhöhter Leiste | **behoben** (unter Windows nicht ausgeführt) | `platform/window.rs:146-156` (`ChangeWindowMessageFilterEx` für `TaskbarCreated` und `WM_APP_APPBAR`), aufgerufen für Controller (`:180`) und jede Leiste (`:214`). Doku: `docs/bar.md` Troubleshooting „The bar runs as administrator“. |
| P4-M2 | Neue Medien-Session ohne `CurrentSessionChanged` | **behoben** | `media.rs:73-80` (`session_switched`), `platform/media.rs:261-270` (Sicherheitsnetz vergleicht die aktuelle Session und abonniert neu). Tests `media::tests::session_identity`, `bursts_of_events_become_one_reread`. |
| P4-M3 | komorebi-bar-Migration mischt Standard-Widgets unter, Uhr doppelt | **behoben** | `migrate/bar.rs:305-308` (alle Abschnitte leer), `:84-98` (`Names::unique` → `clock-2`). Tests `repeated_kinds_get_unique_names`, `sections_missing_in_komorebi_bar_are_empty_after_migration`, `missing_right_section_does_not_add_default_widgets`. |
| P4-N1 | Freier Platz geht nach dem Weglassen nicht an gekürzte Zellen zurück | **behoben** | `layout.rs:309-318` (zweiter Water-Fill ab natürlicher Breite). Tests `review_p4::space_freed_by_dropping_is_given_back_to_truncated_cells`, `portrait_monitor_with_default_widgets`; Eigenschaft in `arrange_invariants_hold_for_random_inputs`. Neuer Randfall mit Rundung: V2-N2. |
| P4-N2 | Mica bei nie aktivierter Leiste nur Füllfarbe | **behoben** | Neue Option `backdrop = "blur"`, Blur und Acrylic über die Accent-Policy (`platform/system.rs:258-303`). Mica-Verhalten in `docs/bar.md` („Backdrops“) und `config/src/bar.rs` dokumentiert. Wirkung unter Windows nicht geprüft. |
| P4-N3 | Doku verspricht Positions- und Farbkonvertierung | **behoben** | `migrate/bar.rs:246-288` (`convert_position`), Doku `docs/bar.md` und `docs/migration.md` angepasst. Tests `positions_are_approximated`, `bar_position_is_converted_or_reported`. Restpunkt für Zweitmonitore: V2-N11. |
| P4-N4 | `focused_container` nicht erkannt | **behoben** | `migrate/bar.rs:197`. Test `focused_container_becomes_the_title_widget`. |
| P4-N5 | Kein Request-Timeout im Befehls-Thread | **behoben** | `platform/ipc.rs:24-26` und `:134-148` (`COMMAND_TIMEOUT` 5 s über `Client::set_timeout`, Overlapped-Pipe in `ipc/src/client.rs:207-263`). Fehlgeschlagene Anfragen werden nicht wiederholt, eine neue Verbindung pro Batch. |
| P4-N6 | Log-Spam bei dauerhaftem IPC-Fehler | **behoben** | `connection.rs:49-90` (`ConnectionLog`), `platform/ipc.rs:41-52`. Tests `repeated_failures_are_logged_once`, `status_transitions`. |
| P4-N7 | Vollbild: Verstecken nur beim Ereignis | **behoben** | `shell.rs:29-92` (symmetrische Nachkontrolle, solange eine Meldung aktiv ist), Nachkontrollen nach 250 ms, 1 s und 3 s (`app.rs:548-559`). Tests `fullscreen_hides_and_shows_symmetrically_while_a_notice_is_active`, `a_missed_closing_notice_is_repaired_by_a_recheck`. |
| P4-N8 | Device-Lost: Retry committet das falsche DComp-Device | **behoben** (unter Windows nicht ausgeführt) | `platform/gfx.rs:299-316` (Drop löst das Ziel und committet das eigene Device), `:196-200` (`WINDOW_ALREADY_COMPOSED` → Fehler statt Zeichnen ins Leere), `app.rs:845-857` (Surfaces vor dem Device freigeben) und Retry über `TIMER_RENDER` mit Backoff. |
| P4-N9 | Ohne Explorer weder reserviert noch topmost | **behoben** | `shell.rs:16-18` (`wants_topmost`), `platform/bar.rs:136-147`. Test `topmost_when_the_band_is_not_reserved`. |
| P4-N10 | Harter Absturz hinterlässt reservierte Fläche | **weitgehend behoben** | `platform/system.rs:333-347` (`SetUnhandledExceptionFilter` → `ABM_REMOVE`), `platform/mod.rs:124-126`. `__fastfail` und `taskkill /f` bleiben offen, das ist dokumentiert. |
| P4-N11 | Sleep über `SetSuspendState`, feste Menütexte | **behoben**, Restrisiko VERMUTET | `power.rs:23-31` (`sleep_method` aus `SystemS3`/`AoAc`), konfigurierbares `menu` (`power.rs:109-155`), Fehlermeldung per Message-Box (`platform/power.rs:124-132`). Tests `sleep_follows_the_power_capabilities`, `default_menu`, `configured_menu`. Ob „Display aus“ auf jedem Modern-Standby-Gerät den Standby auslöst, ist ohne Hardware nicht prüfbar. |
| P4-N12 | Toolhelp-Snapshot pro Befehlslauf | **behoben** | `platform/command.rs:298-306` (`ResumeThread` mit dem Thread-Handle aus `CreateProcessW`). |
| P4-N13 | Tastaturlayout bei UWP und Konsolen | **behoben** | `platform/sampler.rs:296-333` (Fokus-Thread über `GetGUIThreadInfo`, `CoreWindow` unter `ApplicationFrameWindow`). |
| P4-N14 | Polling während Sperre und Display aus | **weitgehend behoben** | `shell.rs:94-128` (`Activity`), `platform/system.rs:349-383` (WTS- und `GUID_CONSOLE_DISPLAY_STATE`-Meldungen), `app.rs:561-570` (Sampler und Poller pausieren). Test `activity_follows_lock_and_display_state`, `pausing_stops_everything_and_resuming_refreshes`. Rest: V2-N3 und V2-N18. |
| Punkt 2 | yasb-Migration `tesserac migrate --yasb` | **umgesetzt**, mit Fehlern | `migrate/yasb.rs`, CLI `cli/src/main.rs:518-537`, Test `cli::migrate_converts_a_yasb_bar`. Fehler: V2-M1, V2-M2, V2-N6 bis V2-N10. |
| Punkt 3 | Features gegenüber yasb | **umgesetzt** | Siehe Zusammenfassung. Der Tray ist bewusst ein Knopf (Begründung in `docs/bar.md`). |
| Punkt 4 | Plattformlogik testbar machen | **umgesetzt** | Module `mailbox`, `schedule`, `shell`, `connection`, `media`, `cmdline`, `stats`, `popup`, `power`, `weather` mit eigenen Tests, darunter `concurrent_producers_never_lose_data_or_wake_twice_per_drain`. |
| Punkt 5 | Nachweis der Ressourcenziele | **teilweise** | `--stats` (`stats.rs`, `platform/stats.rs`) misst Working Set, Private Bytes, CPU und Handles. Messwerte unter Windows liegen nicht vor. |

## Ausgeführte Prüfungen

- **Tests der Crates:** `cargo test -p tessera-bar -p tessera-config` (Target `/tmp/review-p4v2-target`): 134 + 2 bar-Tests, 129 + 6 + 4 + 27 config-Tests, alle grün. Zusätzlich `cargo test -p tessera-cli --test cli migrate`: 7 grün, darunter `migrate_converts_a_yasb_bar`.
- **Clippy Linux:** `cargo clippy -p tessera-bar -p tessera-config --all-targets -- -D warnings` ist sauber.
- **Clippy Windows:** `cargo clippy -p tessera-bar --all-targets --target x86_64-pc-windows-gnu -- -D warnings` ist sauber, mit den Workspace-Lints `undocumented_unsafe_blocks`, `unwrap_used` und `expect_used`.
- **Rustdoc:** `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p tessera-bar` ist sauber, auf Linux und auf dem Windows-Ziel. Nur mit `--document-private-items` auf dem Windows-Ziel meldet rustdoc einen redundanten Link (`platform/sampler.rs:4`).
- **Code-Lektüre:**
  - Vollständig: alle neuen und geänderten Kernmodule (`layout`, `format`, `schedule`, `shell`, `media`, `weather`, `power`, `popup`, `cmdline`, `monitors`, `sources`, Teile von `widget`).
  - Plattformmodule: `app`, `bar`, `gfx`, `ipc`, `poller`, `weather`, `power`, `popup`, `tray`, `command`, `wifi`, `bluetooth`, `brightness`, `gpu`, Teile von `system`, `audio`, `media`, `sampler`, `window`, `tooltip`.
  - Konfiguration und Migration: `config/src/bar.rs`, `validate.rs` (Abschnitt bar), `migrate/bar.rs`, `migrate/yasb.rs`, `migrate/mod.rs` (`reconcile_bar`), CLI `migrate --yasb`, Supervisor des Daemons.
  - Doku: `docs/bar.md` vollständig, die bar-Teile von `docs/migration.md` und `docs/configuration.md`.
  - Abhängigkeit: `yaml-rust2` 0.13 auf Rekursions- und Alias-Verhalten geprüft.
- **Eigene Tests** in `review-tests/phase-4-attempt-2.rs`, zum Ausführen vorübergehend als `crates/bar/tests/review_p4v2.rs` und `crates/config/tests/review_p4v2.rs` angelegt und danach wieder entfernt.
  - **bar-Teil (11 Tests, 4 schlagen fehl):**
    - `layout_invariants_with_margins_and_multi_cell_widgets` (10 000 Fälle; Fehlschlag bei Fall 8738). Mit 200 000 Fällen im Release-Build gelten alle anderen Invarianten, auch „kein freier Platz bei Kürzung“.
    - `poller_started_while_paused_takes_no_reading_model` (Fehlschlag).
    - `weather_refresh_during_backoff_is_rate_limited` (Fehlschlag).
    - `batch_files_with_a_trailing_dot_are_refused` (Fehlschlag).
    - Grün: `template_parse_and_render_survive_random_input` (20 000 Formate), `clock_formats_survive_random_input` (30 000 strftime-Formate, mehr als 1 000 davon gültig, gerendert für die Jahre 1, 2026 und 9999), `truncation_respects_the_maximum`, `calendar_weeks_cover_every_month_exactly` (1900–2100, alle Wochenanfänge), `popups_stay_on_their_monitor` (20 000 Fälle), `clock_format_with_windows_no_padding_flag_is_invalid`, `reconcile_path_allocations_per_event` (Messung).
  - **config-Teil (19 Tests, 12 schlagen fehl):** die Fehlschläge stehen bei den Befunden.
    - Grün sind `yasb_css_reader_survives_random_input` (3 000 Stylesheets unter 30 s) und `yasb_yaml_reader_survives_random_input` (5 000 Dokumente).
    - Ebenfalls grün: `yasb_widgets_with_random_option_values` (4 000 strukturell gültige yasb-Konfigurationen mit Optionen falschen Typs; jedes Ergebnis lädt und validiert fehlerfrei) und `komorebi_bar_migration_survives_random_json` (5 000 Dokumente, jedes Ergebnis lädt).
    - Grün sind außerdem `yasb_deeply_nested_flow_yaml_does_not_overflow_the_stack` und `yasb_deeply_nested_block_yaml_does_not_overflow_the_stack` (`yaml-rust2` hat eine Rekursionsgrenze) sowie `overrides_merge_property`.
- **Ressourcen (Lektüre und Messung):**
  - **Threads:** UI, IPC, Befehle, Sampler, Konfig-Watcher, Parent-Watcher; Audio und Medien nur bei Bedarf; je ein Poller pro WLAN, Bluetooth, Helligkeit und GPU sowie pro Wetter-Ort; kurzlebige Threads für Disk, eigene Befehle, Sleep und Tray.
  - **Weckungen im Leerlauf (Standardleiste):** Sampler alle 2 s (CPU, Speicher, Netz), Akku alle 30 s, Uhr einmal pro Minute, Medien-Sicherheitsnetz höchstens alle 15 s. Keine Timer der UI im Leerlauf, nur der Popup-Timer (400 ms), solange ein nicht aktiviertes Popup offen ist.
  - **Pro Frame:** wenige `Vec` für Stile, Items, Boxen und Ops; Texte werden nicht kopiert, die Text-Layouts sind gecacht.
  - **Pro Daemon-Ereignis:** 135 Allokationen in `reconcile` (V2-N19).
- **Aufräumen:** Die temporären Testdateien in den Crates und `/tmp/review-p4v2-target` sind gelöscht. Der Produktcode ist unverändert.

## Stärken

- **Saubere Behebung aller Befunde aus Versuch 1.** Wo möglich ist die Logik in reine Module gezogen und getestet:
  - `Fullscreen`- und `Activity`-Zustandsautomaten,
  - die konvergente Requery-Entscheidung,
  - die Medien-Koaleszenz und der Session-Vergleich,
  - das Verbindungslog.
- **Poller-Architektur:** Jede teure oder langsame Quelle (WLAN-Handle, PDH-Query, WMI, WinRT, HTTP) läuft auf einem eigenen Thread. Er startet mit dem ersten Widget der Art und endet mit dem letzten. Er nutzt denselben getesteten `Scheduler` (Deduplizierung, Pause, Refresh) wie der Sampler, und der Plan-Diff (`schedule::diff`) startet, stoppt oder ändert nur, was sich geändert hat.
- **Wetter:** Opt-in und ohne API-Schlüssel. WinHTTP nutzt den System-Proxy, hat 15-s-Timeouts und ein Antwortlimit von 256 KiB. Fehlerhafte Verbindungen werden nicht wiederverwendet. Der Backoff von 2 bis 30 Minuten und das Verwerfen nach 2 h stecken im getesteten `FetchPolicy`. Fehler werden nur einmal geloggt.
- **Eigene Befehle:** `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` vererbt nur drei Handles. Der Prozess startet suspendiert und kommt vor dem Fortsetzen in ein Job-Objekt mit `KILL_ON_JOB_CLOSE`. Nach 10 s wird der ganze Baum beendet, die Ausgabe ist auf 64 KiB begrenzt. Das aktuelle Verzeichnis wird nicht durchsucht, Batch-Dateien werden abgelehnt (mit einer Lücke, V2-N17).
- **Konfiguration pro Monitor:**
  - Die Semantik von `[[bar.overrides]]` ist einfach und dokumentiert: spätere Einträge gewinnen, die Widget-Tabellen sind gemeinsam.
  - `needs_new_window` unterscheidet Fenster-Eigenschaften von Inhalten.
  - Nur Quellen der tatsächlich platzierten Widgets laufen (`plan_all` über die effektiven Konfigurationen).
- **yasb-Migration:**
  - Umfangreich, mit exakter Platzhalter-Übersetzung je Widget-Klasse.
  - Sie liest UTF-16-Surrogat-Escapes, die Python, aber nicht YAML 1.2 akzeptiert.
  - Sie meldet jeden nicht übernommenen Schlüssel.
  - Das Ergebnis ist robust: 4 000 zufällig verfälschte yasb-Konfigurationen ergeben stets eine gültige `tessera.toml`.
- **Tray-Knopf statt Tray-Ersatz:** Die Begründung (Explorer behält `Shell_TrayWnd`) ist richtig und dokumentiert. Enter wird erst gesendet, wenn die Taskleiste Vordergrund ist, und der Fall „Hidden icon menu aus“ ist dokumentiert.
- **Doku `docs/bar.md`:** vollständig, mit Beispielen, die per Test gültig sein müssen, und mit ehrlichen Grenzen (Wi-Fi-Standortrecht unter 24H2, Mica inaktiv, Modern Standby, Kosten der GPU-Zähler, Messanleitung mit `--stats`).

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

**V2-M1 – yasb: Leisten auf `primary` und auf benannten Monitoren gehen verloren** — BESTÄTIGT
- **Tests:** `yasb_second_bar_on_a_named_screen_next_to_a_primary_bar_is_shown`, `yasb_second_bar_on_the_primary_screen_next_to_a_named_bar_is_shown`, `yasb_primary_next_to_a_screen_name`
- **Fundstellen:** `crates/config/src/migrate/yasb.rs:845-858` (`screens`), `:1533-1544` (Zusammenführen der Monitore)
- **Szenario 1:** Die erste Leiste hat `screens: ['primary']`, eine zweite `screens: ['DELL U2720Q']`.
  - Die zweite Leiste wird zu einem `[[bar.overrides]]`-Eintrag.
  - `bar.monitors` bleibt `"primary"`, denn Monitore werden nur übernommen, wenn beide Seiten Listen sind.
  - Der DELL-Monitor bekommt keine Leiste. Dasselbe gilt umgekehrt: erste Leiste auf einem Namen, zweite auf `primary` ergibt `bar.monitors = ["DELL U2720Q"]`.
- **Szenario 2:** `screens: ['primary', 'DELL U2720Q']`. Daraus wird `BarMonitor::Name("primary")`. Das passt auf keinen Monitor, also verliert der primäre Monitor seine Leiste.
- **Report:** Er meldet nur „monitors are matched by name“, nicht den Verlust.
- **Fix:**
  - `primary` als eigenen Listeneintrag zulassen, etwa `BarMonitor::Primary`.
  - Andernfalls `bar.monitors` beim Zusammenführen auf `"all"` heben und nicht abgedeckte Monitore über ein Override mit leeren Abschnitten ausschließen.
  - Tests für die drei Kombinationen ergänzen.

**V2-M2 – Work-Area-Offset wird gekürzt, obwohl die migrierte Leiste keinen Platz reserviert** — BESTÄTIGT
- **Test:** `yasb_floating_bar_keeps_the_work_area_offset`
- **Fundstelle:** `crates/config/src/migrate/mod.rs:318-347` (`reconcile_bar`)
- **Szenario:**
  - komorebi-Nutzer mit yasb und `window_flags.windows_app_bar: false` halten Fenster über komorebis `global_work_area_offset.top` frei, z. B. 40 px.
  - Die Migration setzt `reserve_space = false`, die Leiste schwebt also topmost über dem Arbeitsbereich.
  - Trotzdem kürzt `reconcile_bar` den Offset um die Leistenhöhe auf 8 px und schreibt in den Report „Tessera's bar reserves its own space“.
  - Ergebnis: Die Leiste verdeckt die oberen 24 px jedes gekachelten Fensters, meist die Titelleisten. `docs/migration.md` („Bar and work area offsets“) beschreibt dasselbe falsche Verhalten.
- **Fix:** Nur bei `cfg.bar.reserve_space` kürzen. Sonst den Offset behalten und im Report erklären, warum.

### Niedrig

**V2-N1 – `docs/configuration.md` (`[bar]`) ist veraltet und teilweise falsch** — BESTÄTIGT
- **Test:** `configuration_md_documents_every_bar_option`
- **Fundstelle:** `docs/configuration.md:554-622`
- **Fehlende Einträge (32):**
  - `[bar]`: `overrides`, `widget_hover_background`.
  - Widget-Tabelle: `active_format`, `populated_format`, `empty_format`, `icons`, `offline_label`, `font_family`, `font_size`, `font_weight`, `padding`, `margin`, `corner_radius`, `border_width`, `border_color`, `hover_background`, `week_start`, `week_numbers`, `step`, `menu`, `latitude`, `longitude`, `location`, `units`.
  - `type`: `microphone`, `wifi`, `bluetooth`, `brightness`, `gpu`, `weather`, `tray`.
- **Falsche Aussagen:**
  - `backdrop` nennt `blur` nicht.
  - `monitors` heißt dort „list of indices“, Namen sind aber erlaubt.
  - `on_*` heißt „command or list of commands“; Bar-Aktionen fehlen.
  - `font_size` steht als „points“ da, tatsächlich sind es DIPs (`CreateTextFormat`).
  - Es gibt keinen Abschnitt `[[bar.overrides]]`.
- **Gewicht:** `docs/migration.md:320` nennt die Datei „the complete configuration reference“.
- **Fix:** Den Abschnitt aus dem Schema erzeugen oder per Test prüfen, wie `doc_examples.rs` es für `bar.md` tut.

**V2-N2 – Layout: Rundung lässt Zentrum und rechten Abschnitt um bis zu 1 DIP überlappen** — BESTÄTIGT
- **Test:** `layout_invariants_with_margins_and_multi_cell_widgets`, Fall 8738
- **Fundstelle:** `crates/bar/src/layout.rs:326-333`
- **Szenario:**
  - `center_start` wird nach dem Klemmen an `hi` gerundet, ebenso der Start des rechten Abschnitts, unabhängig voneinander.
  - Liegt das Zentrum am rechten Abschnitt an, entsteht ein Fehler von bis zu ±0,5 + 0,5 DIP. Im Testfall (Abstand 0,1 DIP) überlappt der Rand des rechten Widgets das Zentrum um 0,63 DIP.
  - Ohne Ränder überlappen die Pillen bei `widget_spacing < 1`. Beim Standardabstand von 6 DIP schrumpft nur die Lücke.
  - Der vorhandene Property-Test erzeugt weder Ränder noch mehrzellige Widgets und erlaubt 0,51 DIP Toleranz.
- **Fix:** Den rechten Start zuerst runden und `hi` daraus ableiten, oder `floor`/`ceil` richtungsabhängig wählen. Ränder in den Property-Test aufnehmen.

**V2-N3 – Ein Poller, der bei gesperrter Sitzung oder ausgeschaltetem Display startet, liest einmal (Wetter: HTTPS-Anfrage)** — BESTÄTIGT
- **Test:** Modelltest `poller_started_while_paused_takes_no_reading_model`
- **Fundstelle:** `crates/bar/src/platform/poller.rs:72-73`, `:119-131`
- **Szenario:**
  - `Poller::spawn` legt `Pause(true)` in den Kanal.
  - `run` ruft `set_plan` (Job sofort fällig) und arbeitet `schedule.due(now)` ab, bevor die Nachricht gelesen wird.
  - Das passiert z. B., wenn bei Sperre eine Konfigurationsänderung oder ein neuer Monitor einen Poller startet. Ergebnis: eine WMI-, PDH-, WinRT- oder HTTPS-Abfrage, obwohl niemand die Leiste sieht.
- **Fix:** `paused` als Parameter an `run` übergeben und vor dem ersten `due` `set_paused(true)` aufrufen.

**V2-N4 – Wetter: Refresh während des Backoffs ist nicht begrenzt; die Moduldoku verspricht das Gegenteil** — BESTÄTIGT
- **Test:** `weather_refresh_during_backoff_is_rate_limited` (10 von 10 Refreshes innerhalb von 100 s nach einem Fehler dürfen anfragen)
- **Fundstelle:** `crates/bar/src/weather.rs:26-28` (Doku: „never more than once per MIN_REFETCH however often the source is refreshed“), `:48-51` (`wait` betrachtet nur `last_ok`)
- **Szenario:**
  - Ohne erfolgreiche Antwort, etwa bei einem Netzwerkausfall oder einem nie gefundenen Ort, löst jeder Refresh sofort eine Anfrage aus: Entsperren, Display an, Resume, Klick auf `refresh`.
  - Jede Anfrage verdoppelt zudem den Backoff, der dadurch keinen Sinn mehr ergibt.
  - Die Last ist gering, weil Refreshes vom Nutzer ausgehen.
- **Fix:** In `wait` auch den letzten Versuch berücksichtigen, z. B. `last_attempt` mit `FIRST_RETRY`.

**V2-N5 – `weather` (und `custom`) ohne Widget-Tabelle: keine Diagnose, das Widget bleibt still unsichtbar** — BESTÄTIGT
- **Test:** `weather_widget_without_a_table_is_reported`
- **Fundstelle:** `crates/config/src/validate.rs:345-412` (prüft nur Einträge in `bar.widgets`)
- **Szenario:**
  - `right = ["weather"]` ohne `[bar.widgets.weather]` besteht `tesserac check` ohne Meldung.
  - Ohne Ort entsteht kein Poller (`sources.rs:137-149`), das Widget zeigt nie etwas, und auch `Widget::new` warnt nicht.
  - Dasselbe gilt für `custom` ohne `command`.
- **Fix:** Platzierte Namen in `validate` mit `BarConfig::widget` auflösen und dieselben Pflichtprüfungen anwenden.

**V2-N6 – yasb-CSS: `var(--x, rgb(…))` mit definierter Variable wird verworfen** — BESTÄTIGT
- **Test:** `yasb_css_variable_with_a_function_fallback`
- **Fundstelle:** `crates/config/src/migrate/yasb.rs:1064-1074`
- **Szenario:** Das erste `)` nach `var(` gilt als Ende, auch wenn es zum Fallback `rgb(…)` gehört. Mit definierter Variable bleibt ein `)` übrig (`#112233)`), die Farbe wird als „not migrated“ gemeldet. Das Muster ist in yasb-Themes verbreitet.
- **Fix:** Klammern zählen.

**V2-N7 – yasb-CSS: Labelfarbe wird verworfen, aber als „migrated“ gemeldet** — BESTÄTIGT
- **Test:** `yasb_label_colour_is_not_reported_as_migrated_when_ignored`
- **Fundstelle:** `crates/config/src/migrate/yasb.rs:1320-1326`
- **Szenario:**
  - Nach `.yasb-bar { color }` wird `.widget .label { color }` ignoriert, weil `foreground_set` gesetzt ist.
  - Der Rückgabewert `css_color(value).is_some()` lässt die Eigenschaft trotzdem als übernommen erscheinen.
  - In CSS gilt für die Widget-Texte die spezifischere `.label`-Regel.
- **Fix:** `.label` vor `.yasb-bar` priorisieren und ignorierte Werte als „skipped“ melden.

**V2-N8 – yasb-CSS: Klassennamen mit Großbuchstaben werden nie gefunden** — BESTÄTIGT
- **Test:** `yasb_bar_class_name_with_capitals`
- **Fundstellen:** `crates/config/src/migrate/yasb.rs:1055` (Selektoren werden kleingeschrieben), `:886`, `:1203` und `:1469` (Klassen aus `config.yaml` nicht)
- **Szenario:** `class_name: 'TopBar'` mit `.TopBar { … }` landet unter „no Tessera equivalent“.
- **Fix:** Beide Seiten gleich normalisieren, oder gar nicht, da CSS-Klassen case-sensitiv sind.

**V2-N9 – yasb-Uhr: Windows-strftime-Flag `%#` wird unverändert übernommen** — BESTÄTIGT
- **Tests:** `yasb_windows_strftime_flags_are_converted_or_reported`, `clock_format_with_windows_no_padding_flag_is_invalid`
- **Fundstelle:** `crates/config/src/migrate/yasb.rs:197-226`
- **Szenario:**
  - yasb läuft mit Python unter Windows. Tage ohne führende Null schreibt man dort als `{%#d}` (`%-d` wirft in Python unter Windows einen Fehler).
  - chrono kennt `%#` nicht. Die migrierte Uhr ist ungültig, die Leiste zeigt zur Laufzeit `%H:%M` und schreibt das nur ins Log.
  - Weder der Report noch `tesserac check` merken es: `validate` prüft keine Uhrformate.
- **Fix:** `%#` in `%-` übersetzen. Uhrformate in `validate` prüfen, etwa mit dem strftime-Parser von chrono.

**V2-N10 – YAML-Aliase werden exponentiell expandiert („billion laughs“)** — BESTÄTIGT
- **Test:** `yasb_yaml_alias_expansion_is_bounded`
- **Fundstellen:** `crates/config/src/migrate/yasb.rs:94-104`, `yaml-rust2` 0.13 `yaml.rs:189-195` (Aliase klonen den Ankerknoten)
- **Szenario:**
  - Eine Datei von 424 Byte mit sieben Alias-Ebenen erzeugt 2 Mio. Knoten und braucht 1,7–2,7 s (Debug).
  - Jede weitere Ebene vervielfacht das um 8. Neun Ebenen (≈ 134 Mio. Knoten) dürften den Speicher von `tesserac migrate` erschöpfen; das ist hochgerechnet.
  - Die Eingabe ist die eigene Datei des Nutzers, daher nur Niedrig.
- **Fix:** Aliase ablehnen oder die Knotenzahl begrenzen, z. B. in `yaml_to_json` mitzählen und abbrechen.

**V2-N11 – komorebi-bar `position` auf Zweitmonitoren wird zu einem riesigen linken Rand** — VERMUTET
- **Test:** `komorebi_bar_on_a_secondary_monitor_keeps_its_width` (`margin.left = 1920`)
- **Fundstelle:** `crates/config/src/migrate/bar.rs:246-288`
- **Annahme:** komorebi-bar verwendet Bildschirmkoordinaten; ihr Standard ist das Rechteck des Monitors.
- **Szenario:** Eine Leiste mit `monitor.index = 1` und `start.x = 1920` wird zu `margin.left = 1920`. Auf einem 1920 px breiten Monitor bleibt eine 1 px breite Leiste. Analog führt `start.y` eines unteren Monitors zu `position = "bottom"`.
- **Fix:** `start` relativ zum Monitor der Leiste deuten. Bei Werten über etwa der halben Monitorbreite den Rand nicht übernehmen und den Fall melden.

**V2-N12 – Popup-Slider: Das Mausrad nutzt den Standardschritt statt `step`** — VERMUTET (Code eindeutig, Windows-Code)
- **Fundstelle:** `crates/bar/src/platform/popup.rs:263`
- **Szenario:** `s.level.default_step()` ignoriert den konfigurierten `step` des Widgets, den `widget.rs:934-936` beim Scrollen über dem Widget verwendet. Dazu kommt: Fehlt der Wert noch (`s.value == None`), startet das Rad bei 0.

**V2-N13 – Helligkeits-Slider: Werte werden nicht zusammengefasst** — VERMUTET
- **Fundstellen:** `crates/bar/src/platform/poller.rs:144-149`, `platform/brightness.rs` (`set_brightness`)
- **Szenario:** Jede Mausbewegung beim Ziehen erzeugt ein `SetLevel`. Der Poller arbeitet jedes einzeln ab: `ExecQuery`, `GetObject`, `GetMethod`, `ExecMethod`, danach ein Lesevorgang. Bei langsamem WMI läuft die Helligkeit dem Slider sekundenlang hinterher.
- **Fix:** Im Poller nur den letzten `SetLevel` im Kanal ausführen.

**V2-N14 – WLAN-Handle wird nach Fehlern nie neu geöffnet** — VERMUTET
- **Fundstelle:** `crates/bar/src/platform/wifi.rs:79-90`, `:165-173`
- **Szenario:** Nur ein fehlgeschlagenes `WlanOpenHandle` führt zu einem neuen Versuch. Scheitert `WlanEnumInterfaces`, etwa nach einem Neustart des Dienstes WLAN AutoConfig bei einem Treiber-Update, bleibt das ungültige Handle. Das Widget ist dann bis zum Neustart der Leiste verborgen.
- **Fix:** Nach Fehlern von `WlanEnumInterfaces` den Client verwerfen.

**V2-N15 – Tray-Knopf: Enter kann ein anderes Taskleistenelement auslösen** — VERMUTET
- **Fundstelle:** `crates/bar/src/platform/tray.rs:53-77`
- **Szenario:**
  - War die Taskleiste schon Vordergrundfenster (die Leiste ist `WS_EX_NOACTIVATE`), besteht `taskbar_focused()` sofort, bevor Explorer Win+B verarbeitet hat.
  - Enter könnte dann das zuvor fokussierte Taskleistenelement auslösen, z. B. den Start-Knopf.
  - Da `WM_HOTKEY` (gepostet) vor Eingabenachrichten desselben Threads zugestellt wird, ist das unwahrscheinlich. Die App des Nutzers erreicht Enter nur, wenn sich der Fokus zwischen Prüfung und `SendInput` ändert (Mikrosekunden).
- **Fix:** Zusätzlich prüfen, dass das fokussierte Element der Überlauf-Knopf ist (UI Automation), oder vor Win+B einen anderen Vordergrund verlangen.

**V2-N16 – Power-Menü: `&` in Labels wird als Mnemonic gelesen** — VERMUTET
- **Fundstelle:** `crates/bar/src/platform/power.rs:60-62`
- **Szenario:** Labels aus `menu` gehen unverändert an `AppendMenuW`. Aus „Restart & update“ wird ein unterstrichenes Leerzeichen, das `&` fehlt.
- **Fix:** `&` zu `&&` verdoppeln.

**V2-N17 – Die Sperre für Batch-Dateien lässt sich mit einem Punkt am Ende umgehen** — BESTÄTIGT (reine Funktion), Wirkung unter Windows VERMUTET
- **Test:** `batch_files_with_a_trailing_dot_are_refused`
- **Fundstelle:** `crates/bar/src/cmdline.rs:85`
- **Szenario:** `run.bat.` hat die Endung `""`. Windows entfernt den Punkt beim Öffnen, und `CreateProcessW` startet die Batch-Datei über `cmd.exe` mit den abweichenden Quoting-Regeln, die die Sperre verhindern soll. Rust std behandelt diesen Fall seit 1.81. Nur die eigene Konfiguration ist betroffen, daher keine Sicherheitslücke.
- **Fix:** Punkte und Leerzeichen am Ende vor der Endungsprüfung entfernen.

**V2-N18 – Pausieren (P4-N14) unvollständig** — VERMUTET
- **Fundstellen:** `crates/bar/src/platform/app.rs:561-570`, `shell.rs:96-100`
- **Szenario:**
  - Der Medien-Thread fragt bei Sperre weiter mindestens alle 15 s die Session ab (`TryGetMediaPropertiesAsync`).
  - Startet die Leiste bei schon gesperrter Sitzung, etwa nach einem Absturz mit Neustart durch den Daemon, beginnt `Activity` mit „entsperrt“, und alles läuft bis zum nächsten Wechsel.
- **Fix:** Beim Start `WTSQuerySessionInformation(WTSSessionInfoEx)` abfragen und die Pause an den Medien-Thread weitergeben.

**V2-N19 – Jedes Daemon-Ereignis löst `reconcile` mit Klonen der Konfiguration aus** — BESTÄTIGT (Messung)
- **Test:** `reconcile_path_allocations_per_event`
- **Fundstellen:** `crates/bar/src/platform/app.rs:651-670` (`on_snapshot` → `reconcile`), `:907-946` (`reconcile`: `for_monitor` je Leiste, `update_sources` → `plan_all`, ab `:713`)
- **Szenario:** Bei jeder Fokus- oder Fensteränderung entstehen 135 Allokationen (2 Monitore, Standardkonfiguration plus 6 Widget-Tabellen), nur um festzustellen, dass sich nichts geändert hat. Hinzu kommt das Parsen des vollen JSON-Snapshots. In absoluten Zahlen ist das klein; es widerspricht aber dem Ziel „geringe Last“ ohne Not.
- **Fix:** `reconcile` nur aufrufen, wenn sich die Monitor-Indizes oder Aliase des Snapshots geändert haben.

**Restrisiken ohne Windows (VERMUTET, kein Befund im Code)**
- Ob `SC_MONITORPOWER` auf jedem Modern-Standby-Gerät den Standby auslöst, ist offen; eine Mausbewegung direkt nach dem Klick kann das Display wieder einschalten.
- Ob die Accent-Policy (Blur, Acrylic) bei `WS_EX_NOREDIRECTIONBITMAP` und DirectComposition-Inhalt wirkt, ist ungeprüft.
- Die Ziele 0,5 % CPU und 40 MB sind nicht gemessen.

## Was für eine höhere Note nötig wäre

1. **Mittlere Fehler beheben und absichern:**
   - V2-M1: `primary` neben Namen; Monitore zweiter Leisten.
   - V2-M2: Offset nur kürzen, wenn die Leiste Platz reserviert.
   - Meine Tests als Regressionstests übernehmen.
2. **`docs/configuration.md`:** den `[bar]`-Teil erzeugen oder per Test gegen das Schema prüfen (V2-N1), und die Offset-Aussage in `docs/migration.md` korrigieren.
3. **yasb-Migration härten:**
   - V2-N6 bis V2-N10: Klammern in `var()`, Priorität von `.label`, Groß- und Kleinschreibung der Klassen, `%#` → `%-`, Alias-Limit.
   - Uhrformate in `validate` prüfen.
   - Den Fuzz-Test `yasb_widgets_with_random_option_values` in die Suite aufnehmen.
4. **Kleine Laufzeitfehler:**
   - V2-N2: Rundung im Layout und Ränder im Property-Test.
   - V2-N3: Poller startet pausiert.
   - V2-N4: Refresh-Limit nach Fehlern.
   - V2-N5: Diagnose für platzierte Widgets ohne Tabelle.
   - V2-N12 bis V2-N17.
5. **Last:** `reconcile` nur bei Monitor-Änderungen (V2-N19).
6. **Nachweis unter Windows:** Ein `--stats`-Protokoll (Leerlauf, mit GPU-, Wetter- und Medien-Widget) im Repository oder in der CI würde die Ressourcenziele belegen.

## Begründung der Note

- **Fortschritt:** Gegenüber Versuch 1 (7.7) hat sich die Phase in allen Kriterien verbessert. Am stärksten bei den Features (6.0 → 8.5): Die Leiste deckt jetzt praktisch alles ab, was ein yasb-Nutzer im Alltag braucht, bis auf echte Tray-Icons, für die die Lösung gut begründet ist. Alle Befunde aus Versuch 1 sind nachvollziehbar behoben, meist mit herausgelöster, getesteter Logik.
- **Warum nicht höher:**
  - Die Vorgabe für 8.5 verlangt, dass kein mittlerer Fehler bekannt ist. Mit V2-M1 und V2-M2 gibt es zwei, beide durch fehlschlagende Tests belegt. Beide liegen in einem Pfad, den der Auftraggeber ausdrücklich fordert: der Migration bestehender Leisten. Beide führen ohne Hinweis im Report zu einer sichtbar falschen Leiste: ein Monitor ohne Leiste, oder Fenster unter der Leiste.
  - Die Doku ist an zentraler Stelle unvollständig. `configuration.md` gilt als vollständige Referenz, kennt aber sieben Widget-Arten und 24 Optionen nicht und enthält falsche Aussagen.
  - Dazu kommen 19 kleine Befunde, davon 12 bestätigt (V2-N17 nur als reine Funktion).
  - Der Windows-Code wurde nie ausgeführt.
- **Warum nicht niedriger:**
  - Die Laufzeit der Leiste selbst hat keinen bekannten mittleren oder schweren Fehler. Die bestätigten Laufzeitfehler sind kosmetisch oder betreffen Kanten: Sub-DIP-Rundung, eine einzelne Abfrage beim Start während der Sperre, Refresh-Limit nach Fehlern.
  - Die Parser haben rund 90 000 Fuzz-Eingaben ohne Panic überstanden, und jede zufällig verfälschte Migration ergibt eine gültige Konfiguration.
  - Code- und Testqualität sind hoch, Clippy ist auf beiden Zielen sauber.
- **Ergebnis:** Der gewichtete Mittelwert ist **8.2** und liegt unter der Schwelle von 8.5, also **NICHT BESTANDEN**. Mit V2-M1, V2-M2 und V2-N1 behoben, ohne neue mittlere Befunde, wäre die Phase nach meiner Einschätzung bei etwa 8.6 bis 8.8.

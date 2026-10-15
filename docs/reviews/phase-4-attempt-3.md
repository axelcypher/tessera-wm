# Review Phase 4 – Statusleiste tessera-bar (Versuch 3)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

Geprüft wurde der kommittierte Stand `b7720c3` (Branch `claude/windows-window-manager-multimonitor-c4z0gh`). Die Fixes für Phase 4 kamen mit dem Merge `d11fd3f`. Am Produktcode habe ich nichts geändert.

## Zusammenfassung

Der Merge d11fd3f behebt die Befunde aus Versuch 2 bis auf zwei kleine Reste, meist mit herausgelöster und getesteter Logik.
- **Befunde aus Versuch 2:**
  - Beide mittleren Befunde (V2-M1, V2-M2) sind behoben und durch die übernommenen Tests abgesichert. Mein Fuzz-Test über 3 000 zufällige yasb-Konfigurationen findet keinen Monitor ohne Leiste mehr.
  - 17 der 19 niedrigen Befunde sind ganz behoben.
  - V2-N2 (Rundung im Layout) ist weitgehend behoben. Es bleibt ein Rest von unter 0,5 DIP bei `widget_spacing < 0.5`.
  - V2-N13 (Helligkeits-Slider) ist teilweise behoben, siehe V3-N1.
  - `docs/configuration.md` ist für `[bar]` vollständig und wird jetzt per Test gegen das Schema geprüft.
  - Die Review-Tests aus Versuch 2 sind als Regressionstests übernommen. Inhaltlich sind sie unverändert, nur angepasst, wo sie den alten Fehler nachgebildet hatten.
- **Laufzeit:**
  - Das Pausieren ist jetzt vollständig: Sampler, Poller und Medien-Thread pausieren, auch wenn sie während einer Sperre starten oder die Leiste in einer gesperrten Sitzung startet.
  - `reconcile` läuft nur noch, wenn sich die Monitorzuordnung ändert. Die Prüfung dafür allokiert nicht, und mein Property-Test mit 50 000 Fällen bestätigt sie.
  - Der Tray-Knopf drückt Enter nur noch auf dem Überlauf-Knopf (UI Automation).
- **Werkzeuge:**
  - Clippy mit `-D warnings` ist für den ganzen Workspace unter Linux sauber, ebenso für `tessera-bar` auf `x86_64-pc-windows-gnu`.
  - Rustdoc mit `--document-private-items` ist jetzt auch auf dem Windows-Ziel sauber.
  - Alle 393 vorhandenen Tests der beiden Crates sind grün.

Neu gefunden habe ich sechs **niedrige** Befunde, keinen mittleren oder hohen:
- **Laufzeit:**
  - V3-N1: Nach dem Setzen der Helligkeit überholt der zurückgelesene Wert neuere Anforderungen.
  - V3-N2: Ein Wetter-Refresh kurz nach einer Vorhersage löst nach fünf Minuten eine zusätzliche Anfrage aus.
- **Prüfung und Doku:**
  - V3-N3: Die neue Prüfung „schwebende Leiste“ in `tesserac check` übersieht `scale_with_dpi = false` und `[[bar.overrides]]`.
  - V3-N4: `docs/bar.md` behauptet noch, die Leiste laufe mit einem erhöhten Daemon ebenfalls erhöht.
- **Migration** (laut Auftraggeber nachrangig, kaum gewichtet):
  - V3-N5: Die neue Positionsheuristik für komorebi-bar macht schwebende untere Leisten auf 1080p-Monitoren zu oberen.
  - V3-N6: Bei yasb-AppBars wird ein komorebi-Offset gekürzt, der dort ein zusätzlicher Abstand war.

Der Windows-Code wurde weiterhin nur gelesen und für das Windows-Ziel geprüft, nicht ausgeführt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | Die Befunde aus Versuch 2 sind bis auf zwei kleine Reste behoben, die beiden mittleren nachweislich. Die neuen Windows-Teile sind sorgfältig: WTS-Abfrage mit `read_unaligned` und `WTSFreeMemory`, UIA auf einem eigenen MTA-Thread, das WLAN-Handle wird nach Fehlern neu geöffnet. Abzug: Zwei kleine Laufzeitfehler an Kanten (V3-N1, V3-N2), eine unvollständige neue Prüfung (V3-N3), ein Rest von V2-N2 unter 0,5 DIP und das Restrisiko, dass nichts unter Windows ausgeführt wurde (Automation-ID des Überlauf-Knopfs, Sitzungsflags). Die Migrationsbefunde V3-N5 und V3-N6 sind nach Vorgabe des Auftraggebers kaum gewichtet. |
| Feature-Vollständigkeit (vs. yasb) | 20 % | 8.5 | Unverändert breit: 24 Widget-Arten, Popups, Bar-Aktionen, Konfiguration pro Monitor, Styling pro Widget. Neu sind `"primary"` in Monitorlisten und der Slider-Schritt. Weiter fehlen echte Tray-Icons (begründet), Medien-Steuerknöpfe und Thumbnails, Taskleiste, Benachrichtigungen, Diagramme, Auto-Hide und eine zweite Leiste pro Monitor. |
| Testqualität & Abdeckung | 15 % | 8.5 | Jeder Fix hat eigene Unit-Tests. Die Review-Tests aus Versuch 2 sind übernommen, `configuration_doc.rs` bindet die Referenz an das Schema, und der yasb-Fuzz-Test läuft in der Suite. Lücken: Die Schleife der Poller (`platform/poller.rs::run`) ist nicht herausgelöst. V3-N1 und V3-N2 liegen im Zusammenspiel von Probe und Scheduler und sind nur mit meinen Modelltests sichtbar. Der übernommene Layout-Test erlaubt weiterhin 0,51 DIP Überlappung und verdeckt so den Rest von V2-N2. |
| Performance / geringe Last | 10 % | 8.8 | V2-N19 behoben: Daemon-Ereignisse aktualisieren nur noch die Widgets. Pausieren gilt jetzt auch für den Medien-Thread und für Starts während der Sperre. Helligkeitswerte werden zusammengefasst. Abzug: keine Messdaten unter Windows (Punkt 6 aus Versuch 2 ist offen), jedes Ereignis wird weiterhin als voller JSON-Snapshot geparst, dazu die zusätzliche Wetteranfrage aus V3-N2 (gering). |
| Codequalität | 10 % | 9.0 | Konsequente Trennung von reinem Kern (`schedule`, `weather`, `shell`, `popup`, `power`, `cmdline`, `monitors`) und dünner Windows-Schicht. `SAFETY`-Kommentare auch im neuen Code, Clippy und Rustdoc auf beiden Zielen sauber. Kleinigkeit: `migrate/yasb.rs` ist auf 1 789 Zeilen gewachsen. |
| Dokumentation | 10 % | 8.6 | `docs/configuration.md` ist für `[bar]` vollständig und durch Tests an das Schema gebunden. `docs/bar.md` und `docs/migration.md` beschreiben die neuen Regeln genau (Pausieren, Overrides, Offsets, Tray, Batch-Dateien, `%#`). Abzug: Der Abschnitt zur Erhöhung widerspricht dem Daemon und der eigenen Aktions-Doku (V3-N4). Die Aussage zum Wetter-Refresh stimmt nicht ganz (V3-N2). Die Aussagen zu Offset-Einheiten und Mindest-Offset schwebender Leisten gelten nur mit `scale_with_dpi = true` (V3-N3). |

**Rechnung:** 0.35·8.7 + 0.20·8.5 + 0.15·8.5 + 0.10·8.8 + 0.10·9.0 + 0.10·8.6 = 3.045 + 1.700 + 1.275 + 0.880 + 0.900 + 0.860 = **8.66 ≈ 8.7**

## Status der Befunde aus Versuch 2

| ID | Befund | Status | Beleg |
|---|---|---|---|
| V2-M1 | yasb: Leisten auf `primary` und auf benannten Monitoren gehen verloren | **behoben** | `config/src/bar.rs:31-38` (`BarMonitor::Primary`), `:94-96` (Deserialisierung), `:126` (`matches`), `:222-233` (`BarMonitors::union`); `migrate/yasb.rs:983` und `:1757` (Monitore aller Leisten werden vereinigt). Tests: `primary_in_a_list`, `monitor_selections_are_united`, die drei übernommenen `yasb_*`-Tests in `config/tests/review_p4v2.rs`. Mein Fuzz-Test `yasb_every_screen_of_every_bar_gets_a_bar` prüft 3 000 Konfigurationen mit 1–3 Leisten auf `*`, `primary`, `Primary`, Namen und Geräte-IDs. Jeder genannte Monitor hat eine Leiste, jedes Ergebnis lädt, validiert und übersteht einen Round-Trip. |
| V2-M2 | Offset gekürzt, obwohl die Leiste keinen Platz reserviert | **behoben** | `migrate/mod.rs:329-333` (nur bei `reserve_space` kürzen), `:429-459` (`floating_bar_offsets`: Offsets bleiben, der Report warnt bei zu kleinem Offset). `docs/migration.md` („Bar and work area offsets“) ist korrigiert. Test: `yasb_floating_bar_keeps_the_work_area_offset`. Neuer Randfall bei yasb-AppBars: V3-N6 (Migration). |
| V2-N1 | `docs/configuration.md` (`[bar]`) veraltet und falsch | **behoben** | Neuer Abschnitt mit allen Schlüsseln, `[[bar.overrides]]`, `[bar.widgets.<name>]` und den Bar-Aktionen; `blur`, Namen in `monitors`, DIPs statt Punkte. `config/tests/configuration_doc.rs` (4 Tests) prüft Schlüssel, Enumerationen, Aktionen und Standardwerte gegen das Schema. Übernommener Test `configuration_md_documents_every_bar_option` ist grün. |
| V2-N2 | Rundung lässt Abschnitte um bis zu 1 DIP überlappen | **weitgehend behoben** | `layout.rs:330-341`: Der rechte Start wird zuerst gerundet, das Zentrum wird innerhalb seiner Grenzen gerundet. Mein Test `sections_never_overlap_with_the_usual_spacing` (40 000 Layouts mit Rändern und mehrzelligen Widgets, `widget_spacing` ≥ 0,5) findet keine Überlappung, ohne Toleranz. **Rest:** Bei `widget_spacing < 0.5` (erlaubt sind 0–100) kann der gerundete rechte Start bis zu 0,5 DIP in den linken Abschnitt oder das Zentrum ragen, wenn die Leiste voll ist. Tests: `sections_never_overlap_with_a_tiny_spacing` (0,44 DIP), `left_and_right_pills_that_fill_the_bar` (0,3 DIP bei `widget_spacing = 0`). Der übernommene Property-Test erlaubt weiterhin 0,51 DIP und bemerkt das nicht. |
| V2-N3 | Poller, der pausiert startet, liest einmal | **behoben** | `schedule.rs:74-84` (`Scheduler::started`), `platform/poller.rs:104-107`, `platform/sampler.rs:211-213`, `platform/app.rs:621` (Poller) und `:753` (Sampler) mit `!activity.active()`. Tests: `a_scheduler_started_paused_waits_for_the_resume`, übernommener `poller_started_while_paused_takes_no_reading_model`. Mein Test `a_paused_poller_never_reads_whatever_it_is_sent` prüft 5 000 zufällige Folgen von `Refresh`, `Interval`, `Pause` und `SetLevel`: keine Lesung vor dem Fortsetzen, danach sofort eine. |
| V2-N4 | Wetter: Refresh im Backoff nicht begrenzt | **behoben** | `weather.rs:53-60` (`wait` berücksichtigt den letzten Fehlversuch), `:74`. Tests: `refreshes_after_a_failure_are_rate_limited`, übernommener `weather_refresh_during_backoff_is_rate_limited`. Neuer, schon vorher bestehender Randfall nach einer *erfolgreichen* Vorhersage: V3-N2. |
| V2-N5 | `weather`/`custom` ohne Tabelle ohne Diagnose | **behoben** | `validate.rs:344-362` (Fehler mit Hinweis auf die fehlende Tabelle). Test: `weather_widget_without_a_table_is_reported`. Hinweis: Es ist ein *Fehler*, die Benutzerdatei wird dann beim Start verworfen. Das entspricht der bestehenden Regel für `custom` ohne `command`. |
| V2-N6 | yasb-CSS: `var(--x, rgb(…))` | **behoben** | `migrate/yasb.rs:1202-1230` (`resolve_vars` zählt die Klammertiefe). Übernommener Test `yasb_css_variable_with_a_function_fallback`. |
| V2-N7 | yasb-CSS: Labelfarbe verworfen, aber „migrated“ | **behoben** | `.label` vor `*` vor der Leistenregel, Verlierer werden gemeldet (`docs/migration.md`). Übernommener Test `yasb_label_colour_is_not_reported_as_migrated_when_ignored`. |
| V2-N8 | yasb-CSS: Klassennamen mit Großbuchstaben | **behoben** | Klassen und Variablen sind case-sensitiv wie in yasb. Übernommener Test `yasb_bar_class_name_with_capitals`. |
| V2-N9 | yasb-Uhr: `%#` unverändert | **behoben** | `migrate/yasb.rs:253-291` (`%#d` → `%-d` usw.), `config/src/bar.rs:1023-1037` (`clock_format_error`), `validate.rs:397-405` (Warnung für `format`, `alt_format`, `tooltip`). Übernommene Tests sind grün. Mein Test `clock_format_validation_matches_the_bar_broad` vergleicht 60 000 Formate (über 2 000 gültig): `tesserac check` und die Leiste sind sich immer einig. |
| V2-N10 | YAML-Aliase exponentiell | **behoben** | `migrate/yasb.rs:96` (`MAX_YAML_NODES = 100_000`). Übernommener Test grün. Meine Tests `yasb_billion_laughs_is_refused_quickly` (9 Ebenen à 8: sofort abgelehnt) und `yasb_yaml_with_random_aliases` (3 000 Dokumente, keines über 5 s) sind grün. |
| V2-N11 | komorebi-bar `position` auf Zweitmonitoren | **behoben**, mit Regression | `migrate/bar.rs:244-335` (Bildschirmkoordinaten, Abstand zu gängigen Monitorkanten, Ränder über der halben Breite werden nicht übernommen). Übernommener Test `komorebi_bar_on_a_secondary_monitor_keeps_its_width` und mein `bars_of_other_monitors_are_recognised` sind grün. Regression für schwebende untere Leisten auf 1080p: V3-N5 (Migration). |
| V2-N12 | Popup-Slider: Mausrad ignoriert `step` | **behoben** | `popup.rs:312-318` (`Slider::wheel`, `None` bei unbekanntem Wert), `platform/popup.rs:264`, `platform/app.rs:312-315`. Test: `slider_wheel_uses_the_step`. |
| V2-N13 | Helligkeits-Slider: Werte nicht zusammengefasst | **teilweise behoben** | `schedule.rs:203-212` (`coalesce_levels`), `platform/poller.rs:128-130`, `platform/app.rs:381-395` (Wert wird sofort angezeigt). Test: `queued_levels_are_coalesced`. Das Rücklesen nach jedem `SetLevel` überholt aber neuere Werte: V3-N1. |
| V2-N14 | WLAN-Handle wird nie neu geöffnet | **behoben** (Windows-Code) | `platform/wifi.rs:81-100` (`Err` bei `WlanEnumInterfaces`), `:180-190` (Client verwerfen, nächster Lauf öffnet neu). |
| V2-N15 | Tray: Enter kann ein anderes Element treffen | **behoben** (unter Windows nicht ausgeführt) | `shell.rs:91-118` (`is_overflow_button`), `platform/tray.rs:74-107` (UIA: Prozess der Taskleiste, Automation-ID `SystemTrayIcon` bzw. `Button` in `TrayNotifyWnd`), Prüfung unmittelbar vor Enter (`:135`). Test: `only_the_overflow_button_gets_enter`. Restrisiko: Die Automation-ID unter Windows 11 25H2 ist nicht geprüft; stimmt sie nicht, öffnet der Knopf nie (mit Warnung im Log), er löst aber nichts Falsches aus. |
| V2-N16 | Power-Menü: `&` als Mnemonic | **behoben** | `power.rs:46-48` (`menu_text`), `platform/power.rs:60-61`. Test: `menu_texts_keep_ampersands`. |
| V2-N17 | Batch-Sperre mit Punkt am Ende umgehbar | **behoben** | `cmdline.rs:78-89` (`is_batch_file`: Punkte und Leerzeichen am Ende, Streams, Laufwerkspräfix), `:134` (auch der gefundene Pfad wird geprüft). Test: `batch_files_in_disguise_are_refused`. Mein Fuzz-Test `batch_file_disguises_are_refused` (20 000 Namen mit Verzeichnissen, `\\?\`, Groß- und Kleinschreibung, `::$DATA`, `:s.`) ist grün. |
| V2-N18 | Pausieren unvollständig (Medien, Start bei Sperre) | **behoben** (Windows-Code) | `media.rs` (`MediaCmd::Pause`, `Burst::pause`), `platform/media.rs:73-77` und `run` (ab `:254`) (keine Abfragen, kein Sicherheitsnetz in der Pause, Vergleich beim Fortsetzen), `platform/app.rs:590`; `platform/system.rs:406-441` (`session_locked` über `WTSSessionInfoEx`), `platform/app.rs:235-240`. Die Benachrichtigungen werden vor der Abfrage registriert (`app.rs:216`), es geht also kein Wechsel verloren. Test: `pause_requests_are_folded`. |
| V2-N19 | `reconcile` bei jedem Daemon-Ereignis | **behoben** | `monitors.rs:92-101` (`same_assignment`, allokationsfrei), `platform/app.rs:679-688`. Die Widgets werden weiter über `drain` aktualisiert (`app.rs:657-660`). Tests: `monitor_assignment_changes`, übernommener `reconcile_path_allocations_per_event`. Mein Property-Test `same_assignment_implies_the_same_targets` (50 000 Snapshot-Paare): Wenn `same_assignment` gilt, liefert `resolve` für beliebige Displays dieselben Ziele. |
| Punkt 6 | Nachweis der Ressourcenziele unter Windows | **offen** | Kein `--stats`-Protokoll im Repository. Die CI baut und testet unter `windows-latest`, misst aber nicht. |

## Ausgeführte Prüfungen

- **Stand:** Worktree per Fast-Forward auf `b7720c3`.
- **Tests der Crates:** `cargo test -p tessera-bar -p tessera-config` (Target `/tmp/review-p4v3-target`), alle 393 grün:
  - bar: 143 Unit-Tests, 2 (`review_p4`) und 12 (`review_p4v2`).
  - config: 158 Unit-Tests, dazu die Testdateien `configuration_doc` (4), `properties` (6), `review_p2v2` (18), `review_p4_migrate` (4), `review_p4v2` (19) und `review_regressions` (27).
- **Clippy:**
  - Linux: `cargo clippy --workspace --all-targets -- -D warnings` ist sauber.
  - Windows: `cargo clippy -p tessera-bar --all-targets --target x86_64-pc-windows-gnu -- -D warnings` ist sauber, mit den Workspace-Lints `undocumented_unsafe_blocks`, `unwrap_used` und `expect_used`.
- **Rustdoc:** `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items -p tessera-bar --target x86_64-pc-windows-gnu` ist sauber. Der redundante Link aus Versuch 2 ist mit `e9ad3ef` behoben.
- **Code-Lektüre** (Diff seit dem Bericht zu Versuch 2, `e1c1d45..b7720c3`):
  - bar, vollständig: alle geänderten Module, rein (`layout`, `cmdline`, `schedule`, `weather`, `monitors`, `popup`, `power`, `shell`, `media`, `widget`) und Windows (`app`, `poller`, `sampler`, `media`, `system`, `tray`, `wifi`, `popup`, `power`, `ipc`, `weather`, `mod`).
  - config: `bar.rs`, `validate.rs` (bar-Teil), `migrate/mod.rs` (`reconcile_bar` und Helfer), `migrate/bar.rs` (`convert_position`); `migrate/yasb.rs` nur an den Stellen der Fixes.
  - Daemon und Core, soweit die Leiste betroffen ist: `daemon/src/win/platform.rs` (`exec`, `spawn_companion`), `core/src/wm/mod.rs` (`monitor_area`, `scale_for`).
  - Doku: die Diffs von `docs/bar.md` und `docs/migration.md`, der `[bar]`-Teil von `docs/configuration.md`.
- **Übernommene Tests aus Versuch 2:** Mit dem Original verglichen. Sie sind inhaltlich unverändert, bis auf rustfmt, einen Thread-lokalen Allokationszähler und zwei Modelltests, die jetzt den echten Code (`Scheduler::started`, `same_assignment`) statt des alten Fehlers ausführen. Der Layout-Test behält 0,51 DIP Toleranz (siehe V2-N2).
- **Eigene Tests** in `review-tests/phase-4-attempt-3.rs`. Zum Ausführen lagen sie vorübergehend als `crates/bar/tests/review_p4v3.rs` und `crates/config/tests/review_p4v3.rs` vor und sind wieder entfernt. Ein Teil geht auf einen unterbrochenen Review-Lauf zurück; ich habe alle Tests gegen den Code geprüft, ausgeführt und zwei ergänzt (`floating_bar_check_ignores_overrides`, `bar_md_does_not_say_the_bar_runs_elevated_with_the_daemon`).
  - **bar-Teil (10 Tests, 5 schlagen fehl):**
    - Fehlschläge: `sections_never_overlap_with_a_tiny_spacing`, `left_and_right_pills_that_fill_the_bar` (Rest V2-N2), `brightness_read_back_does_not_undo_newer_requests_model` (V3-N1), `a_refresh_shortly_after_a_forecast_does_not_cause_a_request_model` (V3-N2), `bar_md_does_not_say_the_bar_runs_elevated_with_the_daemon` (V3-N4).
    - Grün: `sections_never_overlap_with_the_usual_spacing`, `clock_format_validation_matches_the_bar_broad`, `batch_file_disguises_are_refused`, `a_paused_poller_never_reads_whatever_it_is_sent`, `same_assignment_implies_the_same_targets`.
  - **config-Teil (9 Tests, 4 schlagen fehl):**
    - Fehlschläge: `floating_bar_check_ignores_unscaled_offsets`, `floating_bar_check_ignores_overrides` (V3-N3), `floating_bottom_bar_on_a_1080p_monitor_stays_at_the_bottom` (V3-N5), `yasb_app_bar_keeps_the_komorebi_offset` (V3-N6).
    - Grün: `yasb_every_screen_of_every_bar_gets_a_bar`, `yasb_yaml_with_random_aliases`, `yasb_billion_laughs_is_refused_quickly`, `bars_of_other_monitors_are_recognised`, `yasb_app_bar_offsets_depend_on_how_the_screens_are_written` (dokumentiert die Uneinheitlichkeit aus V3-N6).
- **Aufräumen:** Die temporären Testdateien in den Crates sind gelöscht. Der Produktcode ist unverändert. Neu sind nur `review-tests/phase-4-attempt-3.rs`, dieser Bericht und eine Zeile in `docs/reviews/README.md`.

## Stärken

- **Gründliche Behebung:** Alle 21 Befunde aus Versuch 2 sind bearbeitet. Wo es ging, ist die Logik in reine Funktionen gezogen und getestet:
  - `Scheduler::started`, `coalesce_levels`, `FetchPolicy::wait`,
  - `is_batch_file`, `is_overflow_button`, `menu_text`, `Slider::wheel`,
  - `same_assignment`, `BarMonitors::union`, `clock_format_error`.
- **Tests des Reviews als Regressionstests:** Beide Teile aus Versuch 2 laufen in der Suite, auch die Fuzz-Tests für yasb, CSS, YAML und komorebi-bar.
- **Referenz gegen Drift gesichert:** `configuration_doc.rs` prüft Schlüssel, Enumerationswerte, Bar-Aktionen und Standardwerte von `[bar]`, `[[bar.overrides]]` und `[bar.widgets.<name>]` gegen das Schema.
- **Pausieren durchgängig:** Sampler, Poller und Medien-Thread pausieren, auch beim Start in einer gesperrten Sitzung. Die WTS-Abfrage ist sauber umgesetzt: Kopie per `read_unaligned`, `WTSFreeMemory` genau einmal, Level geprüft, `None` bei Unklarheit.
- **Weniger Last pro Ereignis:** Die Prüfung `same_assignment` vergleicht nur Index, ID und Alias und allokiert nicht. Die Aktualisierung der Widgets bleibt über `drain` erhalten.
- **Tray-Knopf strikt:** Enter geht nur an den Überlauf-Knopf im Prozess der Taskleiste. Im Zweifel passiert nichts, und eine Warnung nennt die wahrscheinlichen Ursachen.
- **Konfiguration:** `"primary"` in Listen, mit eigenem `Serialize` und JSON-Schema; ein Round-Trip ist getestet. `tesserac check` prüft jetzt Uhrformate, platzierte Widgets ohne Pflichtoptionen und schwebende Leisten (mit Lücken, V3-N3).

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**V3-N1 – Helligkeit: Das Rücklesen nach `SetLevel` überholt neuere Werte, Widget und Slider springen zurück** — BESTÄTIGT (Modelltest der Poller-Schleife)
- **Test:** `brightness_read_back_does_not_undo_newer_requests_model` (angezeigt: 55, 60, 65, **55**, 65 bei den Anforderungen 55, 60, 65)
- **Fundstellen:**
  - `crates/bar/src/platform/poller.rs:141-146`: Nach `set_level` folgt `refresh`, der `last` löscht, sodass die Lesung immer gepostet wird.
  - `poller.rs:110-117`: Die fälligen Lesungen laufen vor dem Lesen des Kanals.
  - `platform/app.rs:381-395`: Der angeforderte Wert wird sofort angezeigt.
  - `app.rs:403-406`: `step_level` rechnet vom angezeigten Wert aus.
- **Szenario:**
  - Drei schnelle Mausrad-Rasten über dem Helligkeits-Widget (Schritt 5, ab 50). `SetLevel(55)` läuft sofort. Während des langsamen WMI-Aufrufs kommen 60 und 65 in den Kanal, und die Leiste zeigt 65.
  - Danach liest der Poller 55 zurück, noch bevor er die wartenden Werte sieht. Widget und offener Slider springen auf 55.
  - Eine Raste in diesem Moment ergibt 55 + 5 = 60. Sie wird hinter 65 eingereiht, und `coalesce_levels` behält den letzten Wert: Die Helligkeit endet bei 60 statt 70.
  - Beim Ziehen des Sliders springt der Knopf zwischen den Bewegungen zurück. Das ist ein Rest von V2-N13.
- **Fix:** Vor dem Rücklesen prüfen, ob weitere Nachrichten warten (`rx.is_empty()`), und nur dann lesen; sonst zuerst die Warteschlange abarbeiten. Alternativ in der UI Lesungen ignorieren, die älter als das letzte `SetLevel` sind (Sequenznummer).

**V3-N2 – Wetter: Ein Refresh kurz nach einer Vorhersage löst nach fünf Minuten eine zusätzliche Anfrage aus** — BESTÄTIGT (Modelltest mit `Scheduler` und `FetchPolicy`)
- **Test:** `a_refresh_shortly_after_a_forecast_does_not_cause_a_request_model` (Anfragen bei 0 s und 300 s statt nur bei 0 s innerhalb von 29 Minuten)
- **Fundstellen:** `crates/bar/src/platform/weather.rs:203-206` (gibt `wait` als nächste Verzögerung zurück), `crates/bar/src/weather.rs:53-60`; Doku `docs/bar.md:397-399` und `:529`.
- **Szenario:**
  - Nach einer Vorhersage um t0 kommt bei t0 + 1 min ein Refresh, etwa beim Entsperren, beim Einschalten des Displays oder über die Aktion `refresh`.
  - `read` liefert die alte Vorhersage und plant die nächste Lesung in `wait` = 4 min. Bei t0 + 5 min geht dann eine neue Anfrage hinaus, und der 30-Minuten-Takt beginnt dort neu.
  - Die Doku sagt dagegen, Refreshes fragen erst wieder an, wenn die letzte Vorhersage älter als fünf Minuten ist.
  - Folge: Jedes Entsperren kurz nach einer Vorhersage kostet eine HTTPS-Anfrage. Die Last ist gering. Das Verhalten bestand schon in Versuch 2 und blieb dort unbemerkt.
- **Fix:** Wenn `wait` einen Refresh abweist, die Zeit bis zur regulären nächsten Lesung zurückgeben (`last_ok + interval`), nicht `wait`. Nach einem Fehlschlag gilt weiter der Backoff.

**V3-N3 – `tesserac check`: Die Prüfung schwebender Leisten übersieht `scale_with_dpi = false` und `[[bar.overrides]]`** — BESTÄTIGT
- **Tests:** `floating_bar_check_ignores_unscaled_offsets`, `floating_bar_check_ignores_overrides`
- **Fundstellen:**
  - `crates/config/src/validate.rs:467-496` (`floating_bar`).
  - `crates/core/src/wm/mod.rs:659-669`: Offsets werden nur mit `scale_with_dpi` skaliert.
  - `docs/configuration.md:289`: Offsets heißen dort „plain insets in logical pixels“.
  - `docs/configuration.md:685`, `reserve_space`: „at least `margin.top + height + margin.bottom`“.
- **Szenario 1, Einheiten:**
  - Jede komorebi-Migration schreibt `layout.scale_with_dpi = false`. Dann wendet der Fenstermanager die Offsets in physischen Pixeln an, die Leistenhöhe ist aber logisch.
  - Auf einem 150-%-Monitor ist eine schwebende 32-px-Leiste 48 px hoch, ein Offset von 32 hält aber nur 32 px frei. Die Leiste verdeckt 16 px jedes gekachelten Fensters.
  - `tesserac check` schweigt, und beide Doku-Stellen versprechen, dass der Offset reicht.
- **Szenario 2, Overrides:** Die Prüfung liest nur `[bar]`. Ein Override, das die Leiste eines Monitors nach unten setzt, sie höher macht oder einen Rand gibt, wird nicht betrachtet; der Test prüft alle drei Fälle. Dazu kommt: Ein einziger Monitor mit ausreichendem Offset unterdrückt die Warnung für alle anderen.
- **Fix:**
  - Pro Monitor die effektive Konfiguration prüfen (Overrides mit Index und `primary`, soweit ohne Hardware auflösbar).
  - Bei `scale_with_dpi = false` darauf hinweisen, dass Offsets physische Pixel sind und auf skalierten Monitoren entsprechend größer sein müssen.
  - `docs/configuration.md:289` korrigieren.

**V3-N4 – `docs/bar.md`: Der Abschnitt „The bar runs as administrator“ ist überholt und widerspricht der Aktions-Doku** — BESTÄTIGT
- **Test:** `bar_md_does_not_say_the_bar_runs_elevated_with_the_daemon`
- **Fundstellen:** `docs/bar.md:866-868` („When the daemon runs elevated, the bar does too“); dagegen `crates/daemon/src/win/platform.rs:671-679` (`spawn_companion` startet die Leiste seit `d005b06` mit normalen Rechten) und `docs/bar.md:512` (`exec` „with the user's normal rights, also when Tessera runs elevated“).
- **Szenario:** Ein Nutzer mit erhöhtem Daemon liest, die Leiste sei erhöht. Er sucht dann z. B. bei einem nicht angewandten `exec` oder einer UIPI-Frage an der falschen Stelle. Der UIPI-Filter bleibt nur für eine von Hand erhöht gestartete Leiste relevant.
- **Fix:** Den Absatz umschreiben: Die Leiste läuft mit den normalen Rechten des Nutzers, auch bei erhöhtem Daemon. Der Filter greift, wenn sie selbst erhöht gestartet wird.

**V3-N5 – komorebi-bar: Schwebende untere Leisten auf 1080p-Monitoren werden zu oberen Leisten (Regression der V2-N11-Korrektur)** — BESTÄTIGT; Migration, nachrangig
- **Test:** `floating_bottom_bar_on_a_1080p_monitor_stays_at_the_bottom`
- **Fundstellen:** `crates/config/src/migrate/bar.rs:244-247` (`COMMON_HEIGHTS` mit 1024 und 1050), `:288-300`
- **Szenario:**
  - Eine 32 px hohe Leiste mit 16 px Abstand zum unteren Rand eines 1080p-Monitors beginnt bei `start.y = 1032`.
  - Der Abstand zur „Oberkante eines Monitors unter einem 1024er“ (8) ist kleiner als der zur Unterkante des eigenen Monitors (16), also wird die Leiste zur oberen Leiste. Dasselbe gilt für `(1052, 24)`, `(1026, 50)` und `(1030, 40)`.
  - Versuch 2 hatte diese Fälle richtig als untere Leiste übernommen. Der Report nennt die Annahme, die Leiste steht aber am falschen Rand.
- **Fix:** Nur ein `start.y`, das *genau* einer gängigen Monitorhöhe entspricht, als Oberkante eines anderen Monitors deuten. Sonst die untere Kante bevorzugen, wenn die Leiste innerhalb von `EDGE_GAP` vor ihr endet.

**V3-N6 – yasb-AppBar: Der komorebi-Offset wird gekürzt, obwohl er dort ein zusätzlicher Abstand war** — BESTÄTIGT (Code), Annahme zur Absicht des Nutzers VERMUTET; Migration, nachrangig
- **Tests:** `yasb_app_bar_keeps_the_komorebi_offset` (Fehlschlag), `yasb_app_bar_offsets_depend_on_how_the_screens_are_written` (dokumentiert)
- **Fundstellen:** `crates/config/src/migrate/mod.rs:329-333`, `:365-424` (`reduce_top_offsets`), `migrate/yasb.rs:1104-1108`
- **Szenario:**
  - yasb mit `windows_app_bar: true` ist eine AppBar: Windows hat den Arbeitsbereich schon verkleinert, komorebi kachelt darin. Ein `global_work_area_offset.top = 10` war also ein gewollter Abstand unter der Leiste.
  - Tessera's Leiste ist ebenfalls eine AppBar, der Offset bedeutet also dasselbe wie vorher. Die Migration kürzt ihn trotzdem um die Leistenhöhe auf 0, mit der Begründung „doubled gap“; die gilt nur für komorebi-bar, die keine AppBar ist.
  - Das Ergebnis ist zudem uneinheitlich. Mit `screens: ['*']` wird gekürzt. Mit `['primary']` bleibt der globale Offset (als „skipped“ gemeldet). Ein Offset nur in `[[monitors]]` ohne globalen Offset wird gar nicht erwähnt.
  - Einschränkung: komorebi liest den Arbeitsbereich nicht bei jeder Änderung neu. Manche Nutzer setzen den Offset deshalb trotz AppBar als Platz für die Leiste.
- **Fix:** Bei yasb-Leisten mit `windows_app_bar: true` die Offsets behalten und im Report erklären; nur für `komorebi.bar.json` kürzen.

**Restrisiken ohne Windows (VERMUTET, kein Befund im Code)**
- **Tray-Knopf:** Die Automation-ID `SystemTrayIcon` des Überlauf-Knopfs unter Windows 11 25H2 ist ungeprüft (`shell.rs:114-118`). Weicht sie ab, öffnet der Knopf nie, löst aber nichts Falsches aus.
- **`session_locked`:** Die Werte von `WTSSessionInfoEx` für die Konsolensitzung sind ungeprüft. Ein falscher Wert würde die Quellen bis zum nächsten Sperrwechsel pausieren oder laufen lassen.
- **`Media::pause`:** Die Methode wartet bei voller Warteschlange bis zu 200 ms auf dem UI-Thread (`platform/media.rs:73-77`). Das passiert nur, wenn der Medien-Thread in einem WinRT-Aufruf hängt und dabei 64 Ereignisse auflaufen.
- **Aus Versuch 2 offen:** die Wirkung der Accent-Policy (Blur, Acrylic) bei DirectComposition-Inhalt, `SC_MONITORPOWER` bei Modern Standby und die Ziele 0,5 % CPU und 40 MB.

## Was für eine höhere Note nötig wäre

1. **Laufzeit:**
   - V3-N1: Rücklesen erst nach den wartenden Werten. Die Poller-Schleife herauslösen und mit einer Fake-Probe testen.
   - V3-N2: Abgewiesene Refreshes nicht in eine Anfrage nach fünf Minuten verwandeln.
2. **Layout:** Den Rest von V2-N2 schließen, damit der rechte Start nie vor dem Ende des linken Abschnitts liegt, auch bei `widget_spacing < 0.5`. Die Toleranz von 0,51 DIP im übernommenen Property-Test auf 0 senken.
3. **Prüfung und Doku:**
   - V3-N3: Overrides und `scale_with_dpi = false` in `floating_bar` berücksichtigen; die Einheiten der Offsets in `configuration.md` richtigstellen.
   - V3-N4: Abschnitt zur Erhöhung in `bar.md` korrigieren.
4. **Nachweis unter Windows:**
   - Ein `--stats`-Protokoll (Leerlauf, mit GPU-, Wetter- und Medien-Widget) ablegen (Punkt 6 aus Versuch 2).
   - Einmal von Hand prüfen: Tray-Knopf unter Windows 11 25H2, Start der Leiste in gesperrter Sitzung, Helligkeits-Slider an einem Laptop.
5. **Migration** (nachrangig): V3-N5 und V3-N6, jeweils mit den Tests aus `review-tests/phase-4-attempt-3.rs`.

## Begründung der Note

- **Fortschritt:** Gegenüber Versuch 2 (8.2) sind beide mittleren Befunde und die Doku-Lücke behoben, ebenso alle kleinen Befunde bis auf zwei Teilreste (V2-N2 unter 0,5 DIP, V2-N13). Fast jeder Fix steckt in reiner, getesteter Logik. Die Review-Tests sind Teil der Suite. Die Referenz ist gegen Drift gesichert. Clippy und Rustdoc sind auf beiden Zielen sauber.
- **Warum nicht höher:**
  - Der Windows-Code wurde nie ausgeführt, und die neuen Windows-Teile (UIA, WTS) beruhen auf Annahmen über Automation-IDs und Sitzungsflags.
  - Zwei kleine Laufzeitfehler (V3-N1, V3-N2) liegen in der Poller-Schleife, die nicht testbar herausgelöst ist.
  - Die neue Prüfung schwebender Leisten ist lückenhaft (V3-N3), und `bar.md` enthält einen Widerspruch (V3-N4).
  - Die Feature-Lücken gegenüber yasb (Tray-Icons, Medien-Knöpfe, Taskleiste, Benachrichtigungen, Diagramme, Auto-Hide) bestehen weiter.
- **Warum nicht niedriger:**
  - Es ist kein mittlerer oder schwerer Fehler bekannt. Alle sechs neuen Befunde sind niedrig: zwei betreffen die Migration, die der Auftraggeber als nachrangig eingestuft hat, die übrigen Kanten der Bedienung, eine Prüfung und die Doku.
  - Die Fuzz- und Property-Tests (zusammen rund 220 000 Fälle in diesem Versuch) finden in den behobenen Bereichen nichts mehr.
- **Ergebnis:** Der gewichtete Mittelwert ist **8.7** und liegt über der Schwelle von 8.5, also **BESTANDEN**.

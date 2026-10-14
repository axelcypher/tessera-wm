# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 2)
**Note: 8.5 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde der kommittierte Stand `8611a6a` (Branch `claude/windows-window-manager-multimonitor-c4z0gh`). Die Fixes für Phase 5 kamen mit dem Merge `deb6ef5`. Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-2.rs`. Zum Ausführen habe ich sie vorübergehend in `crates/fx/tests/` und `crates/rgb/src/tests/` eingehängt und danach wieder entfernt; `git status` zeigt nur `review-tests/`.

**Was die Nachbesserung erreicht hat:**

- **Alle Befunde aus Versuch 1 sind adressiert.** Beide hohen und alle sechs mittleren Befunde sind behoben; nur P5-M5 (Leistung nicht gemessen) ist bewusst als Schätzung dokumentiert. Die vier roten Regressionstests aus Versuch 1 stehen jetzt grün im Repository.
- **GPU-Schutz** (`gpu_guard.rs`): Jedes neue Programm muss zuerst einen 16×16-Probe-Frame bestehen. Danach greifen Quarantäne, Sperre nach wiederholten Device-Losts und das Verbot fremder Shader auf WARP. Die Entscheidungslogik ist eine reine, getestete Funktion.
- **Vereinbarter Umfang ergänzt:**
  - Shader-Eingaben `workspace_index`, `workspace_count`, `workspace_changed`, `local_time` und `date`. Das Layout des Konstantenpuffers habe ich mit DXC-Reflection byte-genau bestätigt.
  - Zeitpläne und Playlists (`[[wallpaper.schedule]]`), die der lokalen Wanduhr folgen; der Controller schläft bis zur nächsten Änderung.
  - Die Leinwandquelle `screen` (DXGI Desktop Duplication auf eigenem Device).
- **RGB:**
  - Neue Backends Nanoleaf (OpenAPI + UDP-Streaming v2) und Govee (LAN-API); beide Paketformate stimmen mit der Hersteller-Dokumentation überein.
  - Neue Layouts `circle` und `custom`, dazu `rotation`.
  - WLED bleibt im Aus-Zustand mit Timeout 255 dunkel, ohne Keepalive.
- **Lebenszyklus:**
  - Package-Shader werden in einem Kindprozess mit Job Object kompiliert (30 s, 1 GiB).
  - „Companions neu starten“ fragt tessera-fx zuerst per `WM_CLOSE` und beendet es erst nach 5 s hart.
  - Der Suspend wartet synchron, bis die LEDs aus sind.
  - Der Sperrzustand wird beim Start abgefragt.
- **Prüfungen grün:** 389 Tests (config 146, fx 142, rgb 101) und 6 Supervisor-Tests; clippy (Linux und `x86_64-pc-windows-gnu`, `-D warnings`) und rustdoc (`-D warnings`) sauber; alle 17 Shader und die Doku-Beispiele kompilieren mit DXC ohne Warnung.

**Was neu gefunden wurde:** Keine kritischen oder hohen Befunde, kein bestätigter mittlerer.

- **Bestätigt, alle Niedrig** (mit 5 roten Tests):
  - Ein gemischter Playlist-Durchlauf mit zwei Wallpapern wiederholt an der Rundengrenze in fast jeder zweiten Runde dasselbe Wallpaper (die Doku verspricht das Gegenteil).
  - An Sommerzeit-Wechseln kommen geplante Wechsel 30 bzw. 60 Minuten zu spät.
  - Nanoleaf verliert nach einem Reconnect den Effekt des Nutzers; beim Beenden bleiben die Paneele schwarz.
- **Mittleres Risiko (VERMUTET):** Treiber-Updates und Adapterwechsel. Drei `DEVICE_REMOVED` in 10 Minuten schalten Wallpaper und Effekte ab, ohne dass die Sperre je abläuft. Ein vorübergehender Rückfall auf WARP ist endgültig und rendert die eingebauten Wallpaper ungedrosselt auf der CPU.
- **Weitere vermutete Niedrig-Risiken:**
  - Der Backoff der Bildschirmaufnahme wird bei jedem erfolgreichen Öffnen zurückgesetzt.
  - Eine nicht erzeugbare Canvas-Textur führt zu einer Warn-Schleife ohne Pause.
  - Govee bekommt „aus“ nur als einzelnes UDP-Paket.
  - Fehlgeschlagene isolierte Kompilierungen werden nicht gecacht.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.4 | **Gut gelöst:** Alle H/M-Befunde aus Versuch 1 sind behoben und mit Tests abgesichert. Der GPU-Schutz ist durchdacht (Probe, Quarantäne, Sperre, kein Fremdcode auf WARP). Die Zeitbasis stimmt bei jeder Frame-Rate. WLED bleibt im Aus-Zustand dunkel. Paketformate von WLED, Nanoleaf und Govee sind korrekt. Isolierte Kompilierung, sauberer Companion-Neustart, Retry-Klassen der Aufnahme. **Abzüge:** 3 bestätigte Niedrig-Fehler im neuen Code (N1–N3). Das mittlere Risiko M1 (Treiber-Update/WARP). 4 vermutete Niedrig-Risiken (N4–N6, N8). Die Plattformannahmen (24H2, Rotation der Aufnahme, Nanoleaf-y-Achse) sind auf echter Hardware unbestätigt, was die Doku offen sagt. |
| Feature-Vollständigkeit | 20 % | 8.7 | **Neu:** Workspace-Eingaben und Uhrzeit/Datum im Paketformat, Zeitpläne und Playlists, Bildschirm-Quelle („Screen Ambience“), Wallpaper-Sync auch bei verdecktem Desktop (Proxy), Nanoleaf, Govee, `circle`, `custom`, `rotation`. Damit ist der vereinbarte Umfang (Wallpaper Engine als Shader-Plattform, SignalRGB mit Effekten, Wallpaper-Sync und Bildschirm-Sync) erfüllt. **Fehlt:** ein grafischer Layout-Editor bzw. eine Vorschau (`DeviceManager::led_positions` wird nirgends genutzt; Geräte platziert man nur über Zahlen in TOML). Außerdem fehlen Philips Hue. Nanoleaf und Govee wurden nur gegen Mocks getestet. |
| Testqualität & Abdeckung | 15 % | 8.3 | Sehr breit: GPU-Guard-Entscheidungen, Playlist/Zeitplan, Retry-Verzögerungen und Rotation der Aufnahme, Host-Wahl samt Neuprüfung, Service mit Fake-Uhr, Controller-Wakeup, Mock-Server für alle 5 Protokolle, Supervisor-Neustart. Die Regressionstests aus Versuch 1 sind übernommen. **Lücken:** Sommerzeit (`SystemClock::until` wird nur auf Plausibilität geprüft), Shuffle mit zwei Einträgen und Nanoleaf-Reconnect. Genau dort sitzen N1–N3. Die Verdrahtung des Render-Threads (Probe→Quarantäne, Proxy, Aufnahme-Zustandsmaschine) ist nur durch Lesen prüfbar. |
| Performance / geringe Last | 10 % | 8.5 | `DeviceManager::render` mit 1 300 LEDs braucht 47 µs pro Frame (Release) und 0 Allokationen in 2 000 Frames, bei 30 fps also ≈ 0,14 % eines Kerns. Im Leerlauf gibt es keine Wakeups (Render-Thread, RGB-Worker, Controller), nur den Razer-Heartbeat. `aurora` ist auf 20 fps begrenzt, `max_render_height = 1080` deckelt 4K. `gpu_ms` wird per Timestamp-Queries gemessen. Die Lastzahlen in der Doku sind ehrlich als Schätzung markiert (meine DXC-Zählung bestätigt sie). **Abzüge:** keine Messung auf Referenz-Hardware; WARP läuft ungedrosselt (M1); Churn-Risiko bei der Aufnahme (N4); 30-s-Kompilierung wiederholt sich (N8). |
| Codequalität | 10 % | 8.8 | Klare Trennung von reiner Logik und Windows-Schicht (`gpu_guard`, `playlist`, `capture`, `host`, `schedule`). Konsequente `SAFETY`-Kommentare. Clippy ist auf beiden Targets sauber. Gute Fehlermeldungen; das Nanoleaf-Token wird nie geloggt. Zwei Kommentare widersprechen dem Verhalten (`playlist.rs:157`, `render.rs:1359`). |
| Dokumentation | 10 % | 8.5 | Vollständig und ehrlich: Präambel byte-genau, Uniform-Tabelle (per DXC geprüft), GPU-Schutz, Zeitpläne, Bildschirm-Quelle, Protokollversionen, Grenzen („nicht auf Hardware getestet“), Fehlerbehebung. **Falsche Aussagen:** Shuffle-Garantie (N1), Sommerzeit (N2), „keine periodische Arbeit“ ohne Window Manager, „einmal pro Dateiversion“ (N8), Wertebereiche in `configuration.md` (N9). |

**Rechnung:**
0.35 × 8.4 + 0.20 × 8.7 + 0.15 × 8.3 + 0.10 × 8.5 + 0.10 × 8.8 + 0.10 × 8.5
= 2.940 + 1.740 + 1.245 + 0.850 + 0.880 + 0.850 = **8.505 ≈ 8.5**

## Status der Befunde aus Versuch 1

| ID | Befund | Status | Nachweis |
|---|---|---|---|
| P5-H1 | TDR-Schleife ohne Quarantäne | **behoben** | `crates/fx/src/gpu_guard.rs` (Probe 16×16 mit Event-Query und Timestamps, Quarantäne, Sperre nach 3 Losts in 10 min, `may_run` nur Built-ins auf WARP). Verdrahtung: `render.rs:902` (`check_probes`), `render.rs:1005` (`handle_gpu_error` mit `GetDeviceRemovedReason`), `render.rs:735` (Quarantäne vor dem Kompilieren). Tests: `gpu_guard::tests::*` (6), `service::tests::repeated_gpu_losses_disable_rendering_until_resume`. Rest: Der erste TDR lässt sich nicht verhindern; siehe M1 und N7. |
| P5-H2 | Umfang: Workspace-Ereignisse, Zeitpläne, Bildschirm-Quelle | **behoben** | (a) `shader.rs` `FrameConstants` mit Workspace- und Zeitfeldern; DXC-Reflection: 416 Byte, Offsets 120/124/128/132/144/160 wie dokumentiert; Test `shaders_get_the_workspace_of_their_monitor`. (b) `playlist.rs`, `[[wallpaper.schedule]]` mit Validierung; Tests `schedules_choose_wallpapers_by_time_and_rotate_playlists`, `the_controller_wakes_up_for_schedule_changes`. (c) `capture.rs` und `win/capture.rs`; Test `the_screen_source_captures_the_sample_monitor`. Rest: N1, N2. |
| P5-M1 | Shader-Zeit bei fps < 10 zu langsam | **behoben** | `schedule.rs:122` `set_interval`: Lücken zählen bis `max(100 ms, 2 × Intervall)`. Test `review_low_frame_rates_keep_real_time` (`schedule.rs:618`) grün; mein `review2_one_fps_keeps_real_time` (1 fps, 10 s → `time = 10`) grün. |
| P5-M2 | Wallpaper-Sync friert bei verdecktem Desktop ein | **behoben** | `service.rs:608` (Proxy-Plan), `render.rs:1248` (`render_canvas` rendert das Wallpaper in ein kleines Ziel; die Uhr wird zwischen Fläche und Leinwand übergeben). Tests `review_rgb_wallpaper_source_keeps_animating_while_the_desktop_is_covered`, `a_covered_sampled_wallpaper_is_rendered_into_the_canvas`, `a_spanned_wallpaper_proxy_keeps_the_sampled_region`. |
| P5-M3 | WLED leuchtet im Ruhezustand | **behoben** | `wled.rs:50-58` (`TIMEOUT_OFF = 255`, 2 Zusatzkopien im Abstand von 100 ms, danach Stille). Laut WLED-Quelltext (`realtimeLock`: 255 = kein Timeout) korrekt. `ui.rs:293` `suspend_render` wartet bis 600 ms, `render.rs:547` `wait_off(400 ms)`. Tests `review_all_off_keeps_wled_dark_without_keepalives`, `all_off_keeps_the_strip_black_until_the_next_render`, `an_idle_worker_does_not_wake_up_while_off`. |
| P5-M4 | WorkerW-Host: Fallback und Version unsicher | **behoben (Code); auf Hardware unbestätigt** | `host.rs:98` (24H2 an einem `WorkerW`-Kind von Progman oder an `WS_EX_NOREDIRECTIONBITMAP` erkannt; `settled`; `recheck_delay` 1–32 s), `ui.rs:729` `recheck_host`, `SPI_SETDESKWALLPAPER` löst eine Neuprüfung aus, Bitblt auf 24H2 → `WS_EX_LAYERED` (`ui.rs:699`). Tests `host::tests::*`. |
| P5-M5 | Leistungsziel nicht belegt | **teilweise** | Keine Messung auf Referenz-Hardware. Die Doku nennt jetzt ausdrücklich Schätzungen. `aurora` läuft mit 20 fps, `max_render_height = 1080` ist Standard, `gpu_ms` (Timestamp-Queries) steht im Status. Meine DXC-Zählung (722 Instruktionen, 330 fmul, 171 fadd, 98 frac) bestätigt die Doku-Zahlen. |
| P5-M6 | Controller hängt beim Stoppen der Audioaufnahme | **behoben** | `win/audio.rs:110` `stop()` signalisiert nur und legt den Thread ab. Ein neuer Capture-Thread wartet auf seinen Vorgänger (`audio.rs:78-104`). |
| P5-N1 | RGB-Worker wachen im Aus-Zustand auf | **behoben** | `worker.rs:610` `quiet()`; ohne Inhalt keine Deadline. Der Render-Thread hat ohne Leinwand keinen Geräte-Wakeup. Test `an_idle_worker_does_not_wake_up_while_off`. Doku: siehe N9 (Wakeup ohne Window Manager). |
| P5-N2 | Fallback mit voller fps präsentiert | **behoben** | `schedule.rs:198` `SurfaceFrame::due`: Fallback nur bei `needs_frame`. |
| P5-N3 | Sperrzustand beim Start | **behoben** | `ui.rs:302` `session_locked()` (`WTSQuerySessionInformationW`, `WTSINFOEXW`). |
| P5-N4 | RGB-Abschalten blockiert den Render-Thread | **behoben** | `render.rs:619-640`: Thread `fx-rgb-off`; beim Beenden wird bis zu 3 s gejoint. |
| P5-N5 | `uv`/`pos` als Parameter-ID | **behoben** | `manifest.rs:60-61`, Test `review_entry_point_argument_names_are_reserved`. |
| P5-N6 | `D3DCompile` ohne Grenzen | **behoben** | `compile.rs:309-378`: Kindprozess `--compile-shader` im Job Object (`PROCESS_MEMORY` 1 GiB, `KILL_ON_JOB_CLOSE`, 30 s); Ausgabe wird in einem eigenen Thread gelesen. Rest: N8. |
| P5-N7 | „Companions neu starten“ beendet hart | **behoben** | `supervisor.rs:159-188` (`Stopping`, Kill nach 5 s), `daemon/src/win/platform.rs:633` (`WM_CLOSE` an `TesseraFxControl` des eigenen Kindprozesses). Tests `restart_asks_first_and_starts_again_after_the_exit`, `restart_terminates_a_companion_that_does_not_exit`. |
| P5-N8 | Doku-Inkonsistenzen | **behoben** | „LEDs turn off“ → „handed back“, „dimming while fading out“ entfernt, Doc-Kommentar von `Pacer::set_fps` korrigiert. Neue kleine Ungenauigkeiten: N9. |
| P5-N9 | Geräte und Layouts schmal | **teilweise** | Neu: Nanoleaf, Govee, `circle`, `custom`, `rotation`. Weiterhin fehlen Hue und ein grafischer Layout-Editor bzw. eine Vorschau (N10). |

## Ausgeführte Prüfungen

- **Arbeitskopie:** Worktree auf `8611a6a`; `CARGO_TARGET_DIR=/tmp/review-p5v2-target`, am Ende gelöscht.
- **`cargo test -p tessera-fx -p tessera-rgb -p tessera-config`:** 146 + 142 + 101 Tests, alle grün.
- **`cargo test -p tessera-daemon supervisor`:** 6 grün.
- **Clippy** mit `--all-targets -- -D warnings`:
  - Linux für `tessera-fx`, `tessera-rgb` und `tessera-config`: sauber;
  - `--target x86_64-pc-windows-gnu` für `tessera-fx` und `tessera-rgb`: sauber;
  - dasselbe Target für `tessera-daemon`: sauber.
- **`RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p tessera-fx -p tessera-rgb`:** sauber.
- **Shader (DXC 1.8.2407):**
  - Zusammengesetzte Quellen per `TESSERA_FX_DUMP_SHADERS` exportiert: 7 Wallpaper, 6 Effekte und 4 interne Shader, darunter der neue `capture`-Shader. Mit `-T ps_6_0`/`vs_6_0 -O3 -Gis -HV 2016` kompilieren alle 17 ohne Fehler und Warnungen.
  - Ebenso mit der echten Präambel: das Workspace-Beispiel, der Quickstart und das Audio-Beispiel aus `docs/wallpapers.md`.
  - Reflection von `cbuffer Frame`: 416 Byte, Offsets 0/4/8/16/24/32/36/40/44/48/112/116/120/124/128/132/144/160, identisch mit `FrameConstants` und der Doku.
- **Protokolle gegen die Hersteller-Dokumentation geprüft:**
  - WLED: DRGB/DNRGB, 490/489 LEDs, Timeout-Byte, 255 = kein Timeout;
  - Nanoleaf: `extControl` v2 mit 204, UDP 60222, `nPanels`/`panelId` u16 BE, RGBW, `transitionTime` in 100 ms, Shape-Typen 1/12/16/19/20 ohne LEDs;
  - Govee: Port 4003, `turn`/`brightness`/`colorwc` mit `colorTemInKelvin: 0`.
- **Eigene Tests** in `review-tests/phase-5-attempt-2.rs`, 12 Tests:
  - **Teil A** (öffentliche API, als `crates/fx/tests/review_p5v2.rs`): 10 Tests, davon 4 rot. Die Sommerzeit-Tests liefen mit `TZ=Europe/Berlin`. Die Herbst-Tests liefen zusätzlich mit einem `LD_PRELOAD`-Shim, der nur `CLOCK_REALTIME` auf 2026-10-25 00:10 bzw. 01:10 UTC verschiebt.
  - **Teil B** (Interna von `tessera-rgb`, als `crates/rgb/src/tests/review_p5v2.rs`): 2 Tests, davon 1 rot, dreimal reproduziert.
  - Rote Tests:
    - `review2_two_entry_shuffle_never_repeats_across_rounds`: 95 Wiederholungen in 400 Slots;
    - `review2_spring_forward_change_happens_when_the_clock_jumps`: 1 800 s zu spät;
    - `review2_fall_back_first_pass_change_is_on_time`: 4 799 s statt 1 199 s;
    - `review2_fall_back_schedule_wakes_for_the_next_step`: Controller-Wakeup nach 4 799 s statt 1 199 s;
    - `review2_nanoleaf_restores_the_users_effect_after_a_reconnect`: kein `select` beim Beenden.
  - Grün:
    - `review2_three_entry_shuffle_never_repeats`, `review2_ranges_across_midnight_and_playlists_inside_them`, `review2_fall_back_second_pass_change_is_on_time`, `review2_one_fps_keeps_real_time`;
    - als Belege für Verhalten: `review2_driver_removals_lock_out_gpu_work` und `review2_a_hang_after_start_up_quarantines_every_new_program`;
    - `review2_render_cost_per_frame`: 47 µs pro Frame (Release; Debug 179 µs) für 1 300 LEDs, 0 Allokationen in 2 000 Frames, gemessen mit einem Thread-lokalen Zähl-Allocator.
- **Manuelle Analyse (Windows-Code, nicht ausführbar):**
  - `win/render.rs` vollständig: Programmzustände, Probe, Device-Lost, Proxy, Leinwand, Geräte, Wakeups;
  - `win/capture.rs`, `win/compile.rs` (Job Object, Pipes, Timeout), `win/gpu.rs` (Queries, `GetData` mit `DONOTFLUSH`, WARP/Basic Render Driver);
  - die neuen Teile von `win/ui.rs` (Suspend, Sperrzustand, Neuprüfung des Hosts, Layered-Bitblt, `WM_TIMECHANGE`), `win/desktop.rs`, `win/audio.rs`;
  - `daemon/src/supervisor.rs` und `daemon/src/win/platform.rs`.
- **Aufgeräumt:** Eingehängte Testdateien entfernt, `crates/rgb/src/tests/mod.rs` wiederhergestellt, `/tmp/review-p5v2-target` gelöscht. Im Repository ist nur `review-tests/phase-5-attempt-2.rs` und dieser Bericht neu.

## Stärken

- **Robustheit als reine Logik:**
  - GPU-Guard, Playlist, Retry-Klassen der Aufnahme, Host-Wahl und Frame-Pacing sind reine Funktionen mit Tests. Die Windows-Schicht führt sie nur aus.
  - `next_deadline` und `SurfaceFrame::next_due` machen „schlafen statt pollen“ prüfbar.
- **GPU-Schutz:**
  - Probe-Frame mit Event-Query und Timestamps, ohne den Thread zu blockieren.
  - Ursache über `GetDeviceRemovedReason`.
  - Quarantäne über den Hash, d. h. ein Datei-Edit oder `tesserac fx resume` startet einen neuen Versuch.
  - Die Sperre entfernt die Wallpaper-Fenster, sodass Windows sein normales Wallpaper zeigt.
  - Auf WARP laufen nur Built-ins; auch der Basic Render Driver wird als Software erkannt.
- **Isolierte Kompilierung:**
  - Job Object mit `KILL_ON_JOB_CLOSE`. Der Kindprozess wird zugewiesen, bevor er Eingaben liest.
  - Die Ausgabe wird in einem eigenen Thread gelesen, sodass volle Pipes nichts blockieren; die Ausgabe ist auf 16 MiB begrenzt.
  - Ohne Kindprozess wird sauber auf In-Process-Kompilierung zurückgefallen.
- **Zeitpläne:**
  - Rotation nach Wanduhr, daher einig über Monitore und Neustarts.
  - `next_change` berücksichtigt nur Monitore, die dem Zeitplan folgen.
  - Der Controller schläft bis zur Änderung; mindestens 0,5 s Abstand verhindern Hot-Loops.
  - `WM_TIMECHANGE` und Resume lösen eine Neuberechnung aus.
  - Die Validierung erkennt unvollständige oder gleiche Zeitbereiche und überschattete Einträge.
- **Bildschirm-Quelle:**
  - Eigenes Device auf dem Adapter des Monitors, unabhängig vom Render-Device.
  - Aufgenommen wird nur, wenn sich das Bild ändert (`LastPresentTime`).
  - Fehlerarten mit eigenen Backoffs; HDR über `DuplicateOutput1`; Hinweis auf geschützte Inhalte; Rotation.
- **RGB:**
  - Fünf Backends hinter derselben Worker-Schleife; „latest value wins“.
  - Keine Allokationen pro Frame (gemessen).
  - Das Nanoleaf-Token ist auf Buchstaben und Ziffern beschränkt und taucht in keiner Meldung und keiner `Debug`-Ausgabe auf.
  - Govee ist auf 10 Farben/s begrenzt.
  - Ehrliche Statusanzeige bei UDP (`connected` heißt nur „Pakete gehen raus“).
- **Lebenszyklus:**
  - Suspend wartet synchron bis zu 600 ms auf „LEDs aus“.
  - `WM_ENDSESSION` stoppt den Render-Thread synchron.
  - „Restart companions“ beendet tessera-fx sauber.
  - Wird RGB abgeschaltet, gehen die LEDs im Hintergrund aus.
- **Dokumentation:**
  - Für Paketautoren vollständig: Präambel, Uniform-Tabelle mit Offsets, Beispiele, die kompilieren.
  - Benutzerhandbuch für fünf Backends mit Kopplung, Kalibrierung, Fehlertabelle und Protokollversionen.
  - Ehrlich über Schätzungen und ungetestete Hardware.

## Gefundene Probleme

### Kritisch

Keine.

### Hoch

Keine.

### Mittel

**P5v2-M1 – Treiber-Updates und Adapterwechsel schalten Wallpaper und Effekte dauerhaft ab; ein Rückfall auf WARP ist endgültig und ungedrosselt**

- **Fundstellen:**
  - `crates/fx/src/gpu_guard.rs:184-195`: Die Sperre zählt alle Losts, auch `LossCause::Removed`, und läuft nie ab.
  - `crates/fx/src/win/gpu.rs:371-381`: Schlägt `D3D_DRIVER_TYPE_HARDWARE` fehl, wird ein reines WARP-Device erzeugt.
  - `crates/fx/src/win/render.rs:952-985`: Ein vorhandenes Device wird nie gegen Hardware getauscht.
  - `render.rs:968-971`: Auf Software gibt es nur eine Log-Zeile, keine Drosselung.
- **Status:**
  - Das Verhalten ist BESTÄTIGT (`review2_driver_removals_lock_out_gpu_work`: drei `Removed` in 60 s sperren, auch 100 min später noch).
  - Die Auslöser sind VERMUTET (Treiberverhalten nicht prüfbar).
- **Szenario:**
  - Windows Update oder der Hersteller-Installer aktualisiert den Grafiktreiber. Laut Microsoft liefert jedes Austauschen des Treibers `DXGI_ERROR_DEVICE_REMOVED`; der Bildschirm flackert typischerweise zwei- bis viermal.
  - Weil das Device nach 1–2 s neu erstellt wird, zählt jeder Wechsel. Ein Device auf dem zwischenzeitlichen „Microsoft Basic Render Driver“ geht beim Laden des neuen Treibers ebenfalls verloren.
  - Nach drei Losts schreibt der Guard „the GPU device was lost 3 times …“. Wallpaper verschwinden, die LEDs gehen aus, bis der Nutzer `tesserac fx resume` ausführt oder neu startet. Dasselbe gilt für Strg+Win+Shift+B (Treiber-Neustart) oder RDP-Wechsel.
  - Scheitert die Hardware-Erzeugung im falschen Moment, entsteht ein reines WARP-Device. Es geht nie verloren, sodass tessera-fx bis zum Neustart auf der CPU rendert.
  - Folgen auf WARP: Eigene Pakete werden abgelehnt. Das Standard-Wallpaper `aurora` kostet bei 1080p20 rund 25·10⁹ Operationen/s auf der CPU, also eher mehrere Kerne als „low resources“.
  - Dasselbe gilt dauerhaft in VMs ohne GPU, die die Doku als WARP-Fall nennt.
  - Die Sperre soll TDR-Schleifen durch eigene Shader verhindern. Dafür reichen Losts mit `maybe_ours()`; Ursachen außerhalb von Tessera zu zählen bringt keinen Schutz, nur Ausfälle.
- **Fix:**
  - Für die Sperre nur `Hung`/`Reset`/`Other` zählen, oder die Sperre nach `HISTORY` mit wachsendem Backoff selbst aufheben.
  - Auf einem Software-Device periodisch (z. B. alle 60 s), bei `WM_DISPLAYCHANGE` oder bei `IDXGIFactory7::RegisterAdaptersChangedEvent` erneut Hardware versuchen.
  - Auf WARP Wallpaper drosseln (z. B. 5 fps, `max_render_height` 540) und das im Status melden.

### Niedrig

- **P5v2-N1 – Gemischte Playlist mit zwei Wallpapern wiederholt sich an Rundengrenzen**
  - **Fundstellen:**
    - `crates/fx/src/playlist.rs:216-220`: verglichen wird mit der *unkorrigierten* Reihenfolge der Vorrunde. Bei zwei Einträgen ist die gezeigte Runde immer die Rohreihenfolge der Vorrunde, die Korrektur greift ins Leere.
    - Zusage: `docs/wallpapers.md:519` („never the same wallpaper twice in a row at the boundary between rounds“).
  - **Status:** BESTÄTIGT (`review2_two_entry_shuffle_never_repeats_across_rounds`: 95 Wiederholungen in 400 Slots). Ab drei Einträgen gilt die Zusage (`review2_three_entry_shuffle_never_repeats` grün).
  - **Szenario:** `playlist = ["a", "b"]`, `shuffle = true`. In fast jeder zweiten Runde bleibt ein Wallpaper für zwei Intervalle stehen.
  - **Fix:** gegen die tatsächlich gezeigte Vorrunde vergleichen (rekursiv oder per Regel); bei `n = 2` einfach abwechseln.
- **P5v2-N2 – Zeitplanwechsel an Sommerzeit-Umstellungen kommen zu spät**
  - **Fundstelle:** `crates/fx/src/playlist.rs:157-160` (`SystemClock::until`).
  - **Status:**
    - BESTÄTIGT unter Linux mit chrono 0.4.45 (`TZ=Europe/Berlin`, Uhr-Shim): `review2_spring_forward_change_happens_when_the_clock_jumps` (1 800 s zu spät), `review2_fall_back_first_pass_change_is_on_time` und `review2_fall_back_schedule_wakes_for_the_next_step` (4 799 s statt 1 199 s).
    - Für Windows VERMUTET: chronos Reihenfolge von `Ambiguous` kann dort anders sein.
  - **Szenario Frühjahr:** Eine übersprungene Wanduhrzeit (02:30 am 28.03.2027) wird um ganze Stunden verschoben, also 03:30 statt 03:00. Das widerspricht dem eigenen Kommentar „happens when the clock jumps past it“.
  - **Szenario Herbst:**
    - Bei der doppelten Stunde nimmt `.earliest()` stets dieselbe der beiden Instanzen, hier die CET-Instanz, unabhängig von „jetzt“.
    - Im ersten Durchlauf kommt der Wechsel um 02:30 deshalb eine Stunde zu spät.
    - Bei umgekehrter Reihenfolge läge die Instanz im zweiten Durchlauf in der Vergangenheit. `until` lieferte dann 0, und der Controller würde bis zu 30 min lang alle 0,5 s geweckt (`MIN_SCHEDULE_WAKE`).
    - Betrifft zwei Nächte pro Jahr. Die Doku verspricht „Times are local and follow daylight saving changes“ (`docs/wallpapers.md:532`).
  - **Fix:** von den Kandidaten den ersten Zeitpunkt nach „jetzt“ wählen; für übersprungene Zeiten den Umstellungszeitpunkt. Test mit fester Zeitzone und Uhr.
- **P5v2-N3 – Nanoleaf: Der Effekt des Nutzers geht nach einem Reconnect verloren**
  - **Fundstellen:**
    - `crates/rgb/src/nanoleaf.rs:237-240`: Jedes `open` liest `effects/select` neu. Während Tessera streamt, meldet der Controller `*ExtControl*`.
    - `nanoleaf.rs:218-222` und `:298-313`: `*…*` gilt als nicht wiederherstellbar, also wird beim Beenden Schwarz gesendet.
    - Zusage: `docs/rgb.md` („Nanoleaf panels get the effect they showed before Tessera took over“).
  - **Status:** BESTÄTIGT (`review2_nanoleaf_restores_the_users_effect_after_a_reconnect`, mit zustandsbehaftetem Mock; drei `extControl`-PUTs, kein `select`).
  - **Szenario:**
    - Ein WLAN-Aussetzer oder das Aufwachen aus dem Ruhezustand (UDP-Sends schlagen fehl) lösen einen Reconnect aus.
    - Ebenso ein unsauberer Neustart von tessera-fx.
    - Danach bleiben die Paneele beim Beenden schwarz statt „Northern Lights“ zu zeigen.
  - **Fix:** den ersten wiederherstellbaren Effekt im Backend (`Nanoleaf`) über Sessions hinweg merken; `*ExtControl*` nie als „vorher“ übernehmen.
- **P5v2-N4 – Der Backoff der Bildschirmaufnahme wird bei jedem erfolgreichen Öffnen zurückgesetzt**
  - **Fundstelle:** `crates/fx/src/win/capture.rs:282-290` (`attempts = 0` nach `DuplicateOutput`), `:322-336`.
  - **Status:** VERMUTET.
  - **Szenario:** Gelingt `DuplicateOutput`, aber `AcquireNextFrame` meldet sofort wieder `ACCESS_LOST` (Modus-Wechsel, exklusives Vollbild je nach Treiber), wird alle 100 ms ein neues D3D11-Device samt Duplication und Shader erzeugt, so lange der Zustand anhält, also ggf. während eines ganzen Spiels.
  - **Fix:** `attempts` erst nach dem ersten erfolgreich aufgenommenen Bild zurücksetzen.
- **P5v2-N5 – Warn-Schleife ohne Pause, wenn ein Canvas-Ziel nicht erzeugt werden kann**
  - **Fundstellen:**
    - `crates/fx/src/win/render.rs:1301`: `?` kehrt vor `pacer.frame_done` zurück. Der Kommentar in `:1359` sagt das Gegenteil.
    - `render.rs:1086`: die Leinwand wird bei jedem Geräte-Update neu versucht.
  - **Status:** Codepfad BESTÄTIGT (Lesen); der Auslöser (`E_OUTOFMEMORY` bei knappem VRAM) ist VERMUTET.
  - **Szenario:** `next_due` meldet „jetzt fällig“, der Render-Thread läuft ohne Pause und schreibt pro Durchlauf eine Warnung ins Log.
  - **Fix:** auch im Fehlerfall neu planen, mit Backoff.
- **P5v2-N6 – Govee: „aus“ und „an“ als einzelnes UDP-Paket**
  - **Fundstelle:** `crates/rgb/src/govee.rs:147-153`, `:201-205`.
  - **Status:** VERMUTET.
  - **Szenario:** Geht das `turn off` beim Sperren verloren, leuchtet die Lampe die ganze Nacht. Für WLED wurde genau dafür eine dreifache Sendung eingebaut.
  - **Fix:** wie bei WLED zwei Zusatzkopien senden.
- **P5v2-N7 – Die Heuristik des GPU-Schutzes stellt auch unschuldige Programme unter Quarantäne**
  - **Fundstelle:** `crates/fx/src/gpu_guard.rs:159-171`.
  - **Status:** BESTÄTIGT (Verhalten, dokumentiert; `review2_a_hang_after_start_up_quarantines_every_new_program`).
  - **Szenario:**
    - Ein Hang in den ersten 15 s nach dem Start trifft Wallpaper *und* Effekt. Die LEDs bleiben dunkel, bis zu `resume` oder einer Dateiänderung.
    - Zwei TDRs eines anderen Programms (`DEVICE_RESET`) innerhalb von 10 min stellen auch eingebaute Wallpaper unter Quarantäne.
  - **Fix:** nur das zuletzt gestartete Programm beschuldigen; bei `Reset` keine Built-ins.
- **P5v2-N8 – Fehlgeschlagene isolierte Kompilierungen werden nicht gecacht**
  - **Fundstellen:** `crates/fx/src/win/compile.rs:143-145` (nur Bytecode wird gespeichert), `render.rs:997` (`programs.clear()` bei jedem Device-Lost).
  - **Zusage:** `docs/wallpapers.md:186` („the result is cached, so this happens once per version of the file“).
  - **Status:** BESTÄTIGT (Lesen).
  - **Szenario:** Ein Paket, das an die Grenze von 30 s bzw. 1 GiB stößt, wird nach jedem Device-Lost, jedem `resume` und jeder Playlist-Rotation erneut 30 s lang kompiliert. Der einzige Worker ist so lange blockiert, auch für andere Pakete.
  - **Fix:** Negativ-Cache-Eintrag (Schlüssel und Fehlermeldung).
- **P5v2-N9 – Doku-Ungenauigkeiten**
  - **Status:** BESTÄTIGT.
  - `docs/configuration.md:718-719` (erzeugt aus `crates/config/src/fx.rs:378-389`): `x`, `y`, `width`, `height` „0.0–1.0“. Die Validierung erlaubt −1–2 bzw. 0–4, und `docs/rgb.md` nennt das korrekt. Bei `fps` fehlen die Bereiche.
  - `docs/wallpapers.md:449-451`: „no periodic work“. Ohne laufenden Window Manager versucht `fx-daemon` alle 5 s eine Verbindung (`control.rs:315-333`).
  - N1, N2 und N8 betreffen Doku-Zusagen.
  - Kommentare `playlist.rs:157` und `render.rs:1359` widersprechen dem Verhalten.
- **P5v2-N10 – Funktionslücken gegenüber SignalRGB; Hardware ungeprüft**
  - **Status:** BESTÄTIGT.
  - Kein grafischer Layout-Editor und keine Vorschau. `DeviceManager::led_positions` wird außerhalb von `tessera-rgb` nicht genutzt; Geräte platziert man nur über Koordinaten in TOML. Bei SignalRGB ist das das zentrale Bedienelement.
  - Philips Hue fehlt.
  - Nur gegen Mocks bzw. Annahmen geprüft (offen dokumentiert): Nanoleaf und Govee, der 24H2-Host, Layered-Bitblt-Fenster und die Zuordnung der Aufnahme-Rotation.

## Was für eine höhere Note nötig wäre

1. **P5v2-M1:**
   - Die Sperre nur durch selbstverschuldete Losts auslösen oder selbst ablaufen lassen.
   - Auf WARP periodisch bzw. bei Adapterwechsel zur Hardware zurückkehren und WARP-Wallpaper drosseln.
   - Ein Test für die Entscheidungslogik (Removed-Losts sperren nicht).
2. **P5v2-N1 bis N3** beheben, sodass die fünf roten Tests aus `review-tests/phase-5-attempt-2.rs` grün werden (ggf. angepasst):
   - Shuffle mit zwei Einträgen;
   - Sommerzeit mit fester Zeitzone und injizierbarer Uhr in `SystemClock`;
   - Nanoleaf-Effekt über Reconnects merken.
3. **P5v2-N4 bis N8:**
   - Backoff der Aufnahme erst nach dem ersten erfolgreich aufgenommenen Bild zurücksetzen;
   - Fehlerpfade des Render-Threads immer neu planen;
   - Govee-„aus“ redundant senden;
   - Quarantäne-Heuristik schärfen;
   - Negativ-Cache für fehlgeschlagene isolierte Kompilierungen.
4. **Doku (N9)** an das Verhalten anpassen.
5. **Hardware-Verifikation:**
   - 24H2, Windows 10 und 11 23H2 (Autostart, Explorer-Neustart, Bitblt-Fall);
   - Bildschirm-Quelle mit gedrehtem Monitor, HDR und exklusivem Vollbild;
   - Nanoleaf und Govee an echten Geräten;
   - `gpu_ms` von `aurora` auf einer UHD 620/630 und einer aktuellen iGPU.
6. **Layout-Vorschau** (z. B. `tesserac fx leds` mit `led_positions` oder eine Ansicht in `tessera-settings`), um den SignalRGB-Arbeitsablauf abzudecken.

## Begründung der Note

**Warum 8.5 (bestanden):**

- Die Schwelle verlangt drei Dinge: keine bekannten kritischen, hohen oder mittleren Fehler; gute Tests der riskanten Pfade; genaue und vollständige Doku. Diesmal ist das knapp erfüllt.
- **Alle** hohen und mittleren Befunde aus Versuch 1 sind behoben, jeweils mit Regressionstest; meine vier roten Tests von damals sind grün.
- Der neue Code ist sorgfältig:
  - Entscheidungen sind als reine Funktionen getestet.
  - Die Paketformate entsprechen den Herstellerangaben.
  - Konstantenpuffer und Shader sind mit DXC verifiziert.
  - Im Leerlauf gibt es keine Wakeups; der Frame-Pfad der RGB-Ausgabe allokiert nicht.
- Jeder Fehler, den ich *bestätigen* konnte (N1–N3, N8, N9), ist niedrig. Er trifft Randfälle: zwei Nächte im Jahr, Playlists mit genau zwei Einträgen, Nanoleaf nach einem Netzwerkaussetzer. Kein Datenverlust, kein Hänger, kein Absturz.
- Der gewichtete Mittelwert ist 8.505.

**Warum nicht höher:**

- **P5v2-M1** ist ein realistisches Robustheitsrisiko gegenüber Routine-Ereignissen (Treiber-Updates). Es widerspricht der Vorgabe „enterprise level“: Die Funktion fällt still aus und kommt ohne Nutzeraktion nicht zurück. Auf WARP wird die geforderte geringe Last verfehlt.
  - Es zählt hier nur als vermutetes Risiko, weil die Zahl der Losts pro Treiber-Update und das WARP-Verhalten ohne echte Hardware nicht nachweisbar sind.
  - Der Code tut, was die Doku sagt; ein „bekannter Fehler“ im Sinne der Schwelle ist es nicht.
- **Lücken bei den Tests:**
  - Genau die neuen Pfade mit Zeit- und Protokollzustand (Sommerzeit, Shuffle mit zwei Einträgen, Reconnect) hatten keine Tests, und dort saßen die bestätigten Fehler.
  - Die Windows-Verdrahtung (Probe → Quarantäne, Zustandsmaschine der Aufnahme) ist nur durch Lesen geprüft.
- **Doku:** Sie enthält einige falsche Zusagen (Shuffle, Sommerzeit, „no periodic work“, „once per version“).
- **Funktionsumfang:** Ein Layout-Editor bzw. eine Vorschau fehlt.

**Warum nicht niedriger:**

- Gegenüber Versuch 1 (7.1) fällt jeder hohe und jeder bestätigte mittlere Fehler weg, und der vereinbarte Umfang ist vollständig.
- Zum Vergleich: Die Kalibrierung früherer Phasen gab 8.0 bei einem hohen und drei bestätigten mittleren Fehlern.
- Ein Abzug unter 8.5 ließe sich nur mit vermuteten Risiken begründen. Laut Vorgabe sollen solche Risiken nicht wie bestätigte Fehler zählen.
- Die Phase gilt daher als **bestanden mit Auflagen**: M1 und N1–N3 sollten vor dem Release behoben werden.

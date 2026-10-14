# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 1)
**Note: 7.1 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Phase 5 ist technisch sorgfältig gebaut. Alles, was entscheidet, *was* gezeigt wird, steckt in reinen, getesteten Modulen: Paketformat, Präambel, Konstantenpuffer, Pausenlogik, Service-Zustandsmaschine, Audioanalyse, Abtastung und Host-Wahl. Die Windows-Schicht führt nur einen deklarativen `RenderPlan` aus. Das Thread-Modell ist durchdacht: Der UI-Thread blockiert nie, Swapchains werden vor dem Zerstören der Fenster freigegeben, und jeder Shutdown hat eine Zeitgrenze. Das RGB-Crate ist robust: „latest value wins“, ein Thread pro Verbindung, defensive Protokoll-Parser und Mock-Integrationstests für OpenRGB, WLED und Razer. Alle 187 Tests sind grün. Clippy läuft auf Linux und `x86_64-pc-windows-msvc` ohne Warnungen. Alle 16 Shader (13 eingebaute, 3 interne) kompilieren mit DXC fehlerfrei. Die Reflection bestätigt das Layout des Konstantenpuffers byte-genau.

Für „produktionsreif“ fehlt aber noch einiges:

- **GPU-Hang-Schleife:** Ein Shader mit Endlosschleife löst nach jedem Device-Lost erneut einen TDR aus. Es gibt keine Quarantäne für das schuldige Programm.
- **Vereinbarter Umfang unvollständig:** Es fehlen Workspace-Ereignisse im Paketformat, Zeitpläne bzw. Playlists und die Leinwandquelle „Bildschirm“.
- **Bestätigte Fehler mittlerer Schwere:**
  - Bei fps < 10 läuft die Shader-Zeit zu langsam.
  - WLED leuchtet während des Ruhezustands wieder auf.
  - Die Wallpaper-Kopplung der LEDs friert im Tiling-Alltag ein, weil die Arbeitsfläche fast immer abgedeckt und damit pausiert ist.
- **Ungeprüfte Annahmen:** Der WorkerW-Host wird nach einer Fallback-Entscheidung nie erneut geprüft. Das Leistungsziel (< 3 % iGPU) ist für das Standard-Wallpaper nicht belegt; meine Abschätzung liegt auf verbreiteten iGPUs deutlich darüber.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 6.6 | **Gut gelöst:** Paketvalidierung und Pfad-Traversal-Schutz; Device-Lost samt Backoff; Swapchain-Lebenszyklus; begrenzter Shutdown; Protokoll-Parser; Audiogerätewechsel. **Probleme:** TDR-Schleife ohne Quarantäne (Hoch), falsche Zeitbasis bei niedrigen fps (bestätigt), WLED im Ruhezustand an (bestätigt), Host-Fallback ohne erneute Prüfung (vermutet), blockierendes Audio-Join im Controller (vermutet). |
| Feature-Vollständigkeit | 20 % | 6.0 | **Vorhanden:** Parameter (7 Typen), Texturen, Audio, Zeit, Maus, Hot-Reload, Pro-Monitor, Span, Pausenregeln, RGB mit Effekten, Wallpaper-Sampling, Helligkeit, Gamma, Weißpunkt und Workspace-Flash. **Fehlt:** Workspace-Ereignisse im Paketformat, Zeitpläne bzw. Playlists, Bildschirm-Quelle. **Eingeschränkt:** Wallpaper-Sync friert bei abgedecktem Desktop ein; nur 3 Backends und 4 Layout-Arten (keine Rotation, keine eigenen LED-Maps). |
| Testqualität & Abdeckung | 15 % | 8.0 | Sehr breit: Paketvalidierung, Parameterauflösung, Entscheidungstabelle der Pausen, Audioanalyse mit Sinus- und Stille-Tests, bilineare Abtastung, Konstantenpuffer gegen eine unabhängige Packing-Implementierung, Doku-Präambel-Test, Mock-Server für alle drei Protokolle. Nicht abgedeckt: Render-Scheduling, Device-Lost-Pfad und Host-Fallback. Diese Logik ist nicht als reine Funktion herausgelöst, daher ist der Zeitbasis-Fehler (M1) durchgerutscht. |
| Performance / geringe Last | 10 % | 7.0 | **Gutes Design:** kein Wakeup des Render-Threads, wenn alles pausiert ist; kein GPU-Device, wenn nichts zu tun ist; Audio nur bei Bedarf; Readback-Ring mit `DO_NOT_WAIT`; unveränderte Frames werden nicht erneut gesendet. **Aber:** Das Standard-Wallpaper `aurora` liegt bei 1080p30 geschätzt bei 10–20 % einer UHD-620/630, bei 4K etwa viermal so viel. Defekte Pakete werden mit voller fps „präsentiert“. RGB-Worker wachen auch im Aus-Zustand 2× pro Sekunde auf. |
| Codequalität | 10 % | 8.5 | Klare Modulgrenzen, ein Schreiber für den Zustand, konsequente `SAFETY`-Kommentare, RAII-Wrapper, Panic-Guards an FFI-Grenzen, Clippy sauber auf beiden Targets. Kleine Doc-Kommentar-Abweichungen (z. B. `Pacer::set_fps`). |
| Dokumentation | 10 % | 8.0 | Hervorragend für Autoren: Quickstart, exakte Präambel, Uniform-Tabelle mit Offsets, Debugging, Troubleshooting, Kalibrierung. Abzüge für unbelegte bzw. falsche Aussagen: „< 3 % iGPU“, „wacht gar nicht auf“, widersprüchliches Verhalten beim Beenden, „dimming while fading out“. |

**Rechnung:**
0.35 × 6.6 + 0.20 × 6.0 + 0.15 × 8.0 + 0.10 × 7.0 + 0.10 × 8.5 + 0.10 × 8.0
= 2.31 + 1.20 + 1.20 + 0.70 + 0.85 + 0.80 = **7.06 ≈ 7.1**

## Ausgeführte Prüfungen

- **Kopie:** nach `/tmp/review-copy-p5`. `rsync` ist nicht installiert, daher `tar` mit Ausschluss von `target` und `.claude`. Die Phase-5-Dateien (`crates/fx`, `crates/rgb`, `docs/{wallpapers,effects,rgb}.md`, `crates/config/src/fx.rs`) sind identisch zwischen Review-Start (d62e291) und dem aktuellen HEAD (`git diff --stat` leer).
- **`cargo test -p tessera-fx -p tessera-rgb`:** 104 + 83 Tests, alle grün.
- **`cargo clippy -p tessera-fx -p tessera-rgb --all-targets -- -D warnings`:** sauber.
- **Dasselbe mit `--target x86_64-pc-windows-msvc`:** sauber.
- **Shader-Prüfung:** Zusammengesetzte Quellen per `TESSERA_FX_DUMP_SHADERS` exportiert und mit DXC 1.8 kompiliert (`-T ps_6_0`/`vs_6_0 -O3 -Gis`, zusätzlich `-HV 2016`): 16/16 ohne Fehler und Warnungen.
  - Reflection von `cbuffer Frame`: 384 Byte, Offsets 0/4/8/16/24/32/36/40/44/48/112/116/128, identisch mit `FrameConstants` und `docs/wallpapers.md`.
  - SM-5.0-Eigenheiten von fxc manuell geprüft: kein `Sample` in dynamischen Schleifen, nur konstante `[unroll]`-Schleifen, keine Konstrukte von HLSL 2021.
- **Lastabschätzung:** DXIL-Instruktionen gezählt (z. B. `aurora` ≈ 726, darunter 330 fmul, 171 fadd, 98 frac, 19 floor, 6 exp, 4 sin).
- **Manuelle Analyse:**
  - alle Win32-, D3D11/DXGI-, WIC- und WASAPI-Aufrufe in `crates/fx/src/win/*`: Signaturen, Struct-Größen, COM-Lebensdauern, Apartments, Thread-Eigentum;
  - Host-Wahl für Windows 10, 11 und 24H2;
  - Device-Lost, Sleep/Resume, Hot-Plug;
  - RGB-Worker und alle drei Protokolle;
  - Abgleich der Doku mit dem Code.
- **Neue Regressionstests:** 4 Tests, alle **fehlschlagend**, abgelegt in `/tmp/review-p5-tests.rs`:
  - `review_low_frame_rates_keep_real_time` (fx/schedule): `time = 1` statt 2 nach 2 s bei 5 fps.
  - `review_rgb_wallpaper_source_keeps_animating_while_the_desktop_is_covered` (fx/service): Die LED-Quelle ist eine pausierte Fläche.
  - `review_entry_point_argument_names_are_reserved` (fx/manifest): Parameter-ID `uv` wird akzeptiert. DXC meldet dann „expected ')'“ in der `main`-Signatur.
  - `review_all_off_keeps_wled_dark_without_keepalives` (rgb/wled): Das Timeout-Byte ist 2 statt 255.
- **Aufgeräumt:** `/tmp/review-copy-p5`, `/tmp/review-target-p5` und `/tmp/review-target-p5-win` sind gelöscht. Im Repository wurde nichts verändert.

## Stärken

- **Architektur:** Der Service ist eine reine Zustandsmaschine mit einem einzigen Schreiber (Controller). Plans sind Werte, und eine reine Parameteränderung aktualisiert nur den Konstantenpuffer, ohne neu zu kompilieren. Die Windows-Schicht entscheidet nichts selbst.
- **Paketvalidierung:**
  - `deny_unknown_fields`, alle Fehler werden auf einmal gemeldet.
  - Pfadprüfung gegen `..`, `.`, Laufwerksbuchstaben, ADS, Wildcards und Komponenten mit Punkt oder Leerzeichen am Ende.
  - `canonicalize` gegen Symlinks und Junctions.
  - Größenlimits für Manifest, Shader und Texturen; Texturkanten ≤ 4096 werden vor der Allokation geprüft.
  - Reservierte Parameter-IDs inklusive HLSL-Vektortypen.
  - Ungültige Pakete bleiben sichtbar und werden nicht still verworfen.
- **Shader-Pipeline:**
  - `FIELDS` ist die einzige Quelle für Rust-Layout und HLSL-Deklaration, abgesichert durch eine Compile-Zeit-Prüfung der Offsets, einen unabhängigen Packing-Test und einen Test, der die Präambel in der Doku prüft.
  - Fehlermeldungen werden über `#line` und Rewrite auf die Zeilen des Autors abgebildet und gekürzt.
  - Bytecode-Cache: atomisch geschrieben, gepruned, abgelehnte Einträge werden neu kompiliert. Kein `#include`.
- **D3D11/DXGI:**
  - Flip-Discard mit Frame-Latency-Waitable und Latenz 1, Bitblt- und WARP-Fallback.
  - `ClearState` und `Flush` vor Swapchain-Freigabe bzw. `ResizeBuffers`, die Flags bleiben dabei erhalten.
  - Readback-Ring mit `D3D11_MAP_FLAG_DO_NOT_WAIT` ohne Stalls.
  - Device-Lost mit Unterscheidung zwischen isoliertem und wiederholtem Verlust.
- **Fenster und Threads:**
  - Der UI-Thread blockiert nie; der Teardown pumpt Nachrichten (`MsgWaitForMultipleObjectsEx`).
  - Fenster werden erst nach dem `RELEASED` des Render-Threads zerstört (oder nach Timeout).
  - Explorer-Neustart über `TaskbarCreated` und `WM_DESTROY` der Kinder; Retry mit Backoff.
  - Per-Monitor-v2-DPI.
  - Panic-Guards in WndProc und WinEvent; lokal begrenzte LOCATIONCHANGE-Hooks.
- **Audio:** MTA, Event mit Polling-Fallback, Prüfung des Mix-Formats inklusive `WAVEFORMATEXTENSIBLE`, `AUDCLNT_E_DEVICE_INVALIDATED` und Wechsel des Standardgeräts, Abklingen bei Stille, Capture nur bei sichtbarem Verbraucher.
- **RGB:**
  - `render()` blockiert nie, Puffer werden wiederverwendet, Topologie-Generationen verhindern Frames für veraltete LED-Zahlen.
  - Unveränderte Farben werden nicht gesendet; Logs pro Zustandsänderung statt Flut.
  - OpenRGB-Parser prüft Mengenangaben vor jeder Allokation.
  - HTTP mit Keep-Alive und Retry; Razer-Session mit Heartbeat und `DELETE`.
  - Begrenzter Shutdown, der die LEDs auf Schwarz setzt.
- **Doku:** Ein Autor kann mit `docs/wallpapers.md` und `docs/effects.md` ohne Blick in den Code ein Wallpaper oder einen Effekt schreiben. `docs/rgb.md` ist ein vollständiges Benutzerhandbuch mit Kalibrierung und Fehlertabelle.

## Gefundene Probleme

### Kritisch

Keine.

### Hoch

**P5-H1 – Endlosschleife im Shader führt zu einer TDR-Schleife; es gibt keine Quarantäne des schuldigen Programms**

- **Fundstellen:**
  - `crates/fx/src/win/render.rs:688-711` (`handle_gpu_error`)
  - `crates/fx/src/win/render.rs:673-686` (`release_gpu`, `programs.clear()` in Zeile 680)
  - `crates/fx/src/win/render.rs:641-670` (`ensure_gpu` → `request_programs`)
  - `crates/fx/src/win/render.rs:529-551`
  - `crates/fx/src/win/gpu.rs:345-354` (WARP-Fallback)
- **Status:** BESTÄTIGT für den Codepfad. Die konkreten Folgen hängen von der TDR-Policy von Windows ab und sind VERMUTET.
- **Szenario:**
  - Ein Autor speichert beim Hot-Reload z. B. `for (int i = 0; i < n; i--)`, oder ein fremdes Paket enthält absichtlich eine Endlosschleife.
  - Nach etwa 2 s greift TDR, das Device ist verloren. `release_gpu` verwirft alle Programme, `ensure_gpu` erzeugt nach 1/2/4/8/16/30 s Backoff ein neues Device. `request_programs` schickt *dasselbe* Programm erneut; es kommt aus dem Cache, also sofort.
  - Weder Service noch Renderer markieren das Programm als Ursache. Zeitachse ungefähr: TDR bei t ≈ 3, 6, 10, 16, 27, 46 s, also sechs TDRs in unter 60 s.
  - Jeder TDR friert den gesamten Desktop ein und setzt die GPU aller Anwendungen zurück (Browser, Spiele).
  - Laut `TdrLimitCount` (5) und `TdrLimitTime` (60 s) droht ein Bugcheck VIDEO_TDR_FAILURE; neuere Windows-Versionen sperren stattdessen den GPU-Zugriff des Prozesses.
  - Wird der Zugriff gesperrt, fällt `Gpu::new` auf WARP zurück. WARP hat kein TDR, die Endlosschleife blockiert dann Render-Thread und CPU dauerhaft, die LEDs werden nicht mehr bedient.
  - Effekte (128×64) sind genauso betroffen.
- **Fix:**
  - Programme protokollieren, die zum Zeitpunkt eines Device-Lost aktiv waren oder gerade neu waren.
  - Ein Lost kurz nach der Aktivierung eines neuen Programms markiert dieses als `Failed` („GPU-Timeout“), und es wird erst bei geändertem Hash erneut versucht.
  - Neue Programme zuerst einmal auf einem kleinen Ziel ausführen (z. B. 16×16, mit Timestamp-Query) und erst danach auf voller Fläche.
  - Nach wiederholten Device-Losts Wallpaper bzw. Effekte global deaktivieren und melden.
  - Unbekannte Programme nicht auf WARP ausführen.

**P5-H2 – Vereinbarter Funktionsumfang unvollständig**

- **Fundstellen:**
  - `crates/fx/src/shader.rs:47-79` (`FrameConstants` ohne Workspace-Felder)
  - `crates/fx/src/plan.rs:75-80` (`FlashPlan` nur für RGB)
  - `crates/config/src/fx.rs:104-112` (`RgbSource`: nur effect, wallpaper, off)
  - `crates/config/src/fx.rs:55-81` (`WallpaperConfig` ohne Zeitplan)
- **Status:** BESTÄTIGT
- **Szenario:**
  - (a) Laut Auftrag umfasst das Paketformat „Workspace-Ereignisse“. Shader erhalten aber weder Workspace-Index noch Zeitpunkt des letzten Wechsels; Workspace-Wechsel erzeugen nur einen auf der CPU eingeblendeten RGB-Flash.
  - (b) „Zeitpläne“ (Wallpaper-Playlists, Wechsel nach Tageszeit, wie bei Wallpaper Engine) existieren nicht; `schedule.rs` ist nur das Frame-Pacing. Shader haben außerdem keine Uhrzeit bzw. kein Datum (vergleichbar mit `iDate`).
  - (c) Laut Auftrag wird die Leinwand optional „vom Bildschirm gespeist“ (SignalRGB Screen Ambience). Eine Bildschirmaufnahme (Desktop Duplication oder `Windows.Graphics.Capture`) fehlt vollständig.
- **Fix:**
  - Konstanten `workspace_index`, `workspace_count`, `workspace_changed` (Sekunden seit dem Wechsel), `local_time` und `date` in den Konstantenpuffer aufnehmen; Präambel und Doku ergänzen.
  - `[[wallpaper.schedule]]` bzw. Playlist mit Intervall oder Uhrzeit.
  - `source = "screen"` über `IDXGIOutputDuplication`, auf 128×64 heruntergerechnet, mit Pause bei geschützten Inhalten.

### Mittel

**P5-M1 – Shader-Zeit läuft bei fps < 10 zu langsam**

- **Fundstellen:**
  - `crates/fx/src/schedule.rs:9` und `:96`: `delta` wird pauschal auf `MAX_DELTA` = 100 ms begrenzt.
  - Erlaubte Werte: `crates/config/src/validate.rs:339` (`wallpaper.fps` 1–240), `:351` (`rgb.fps` 1–120), Manifest-`fps` 1–240.
  - Eingebauter Effekt mit niedriger Rate: `crates/fx/assets/effects/static/effect.toml:5` (`fps = 5`).
- **Status:** BESTÄTIGT (Test `review_low_frame_rates_keep_real_time`: `time = 1` nach 2 s bei 5 fps)
- **Szenario:** Die Doku empfiehlt niedrige fps als „single biggest saving“. Bei `fps = 5` laufen alle Animationen mit halber Geschwindigkeit, bei `fps = 1` mit einem Zehntel; `breathing` mit `[rgb] fps = 5` „atmet“ halb so schnell. Auch die Aussage „Schleifen periodisch zu 14 400 s“ stimmt dann nicht mehr.
- **Fix:** Nur echte Lücken begrenzen, z. B. `delta.min(MAX_DELTA.max(2 × interval))`, oder das Pacer-Intervall an `tick` übergeben. Pausen setzen `last` ohnehin schon zurück.

**P5-M2 – `rgb.source = "wallpaper"` friert im Tiling-Alltag ein**

- **Fundstellen:**
  - `crates/fx/src/win/render.rs:956-963`: Die Leinwand ist nur „dynamisch“, solange die Fläche nicht pausiert ist.
  - `crates/fx/src/service.rs:397-431` und `:447-459`: Die Pausenentscheidung gilt auch für die abgetastete Fläche.
  - Dokumentiert in `docs/effects.md:107`.
- **Status:** BESTÄTIGT (Test `review_rgb_wallpaper_source_keeps_animating_while_the_desktop_is_covered`)
- **Szenario:** Mit `pause_when_covered = true` (Standard) und dem Daemon gilt ein Monitor als abgedeckt, sobald der sichtbare Workspace einen gekachelten Container hat, in einem Tiling-WM also fast immer. Das abgetastete Wallpaper pausiert, und die LEDs zeigen bei 2 fps Keepalive dauerhaft das letzte Bild. Dasselbe gilt bei Vollbild. SignalRGB-Wallpaper-Sync animiert weiter.
- **Fix:** Bei pausierter Quellfläche das Wallpaper-Programm direkt in die 128×64-Leinwand rendern (mit `resolution` und `aspect` des Monitors; Kosten vernachlässigbar). Alternativ offscreen in sehr niedriger Auflösung weiterrendern, ohne zu präsentieren.

**P5-M3 – WLED leuchtet im Ruhezustand wieder auf (`off_when_idle`)**

- **Fundstellen:**
  - `crates/rgb/src/wled.rs:44` (`TIMEOUT_ACTIVE = 2`)
  - `crates/rgb/src/wled.rs:220-245`: Schwarz wird mit 2-s-Timeout gesendet und per Keepalive gehalten.
  - `crates/rgb/src/manager.rs:258-263`
  - `crates/fx/src/win/ui.rs:228-231`: `PBT_APMSUSPEND` wird nur in die Warteschlange gestellt, die Nachricht kehrt sofort zurück.
  - Zugesagtes Verhalten: `docs/effects.md:126-127` („… or the PC suspends“).
- **Status:** BESTÄTIGT (Test `review_all_off_keeps_wled_dark_without_keepalives`; Folge aus der WLED-Realtime-Semantik)
- **Szenario:** Der PC geht in den Ruhezustand, die Keepalives enden, und WLED kehrt nach 2 s zu seinem eigenen Effekt zurück. Der Streifen leuchtet die ganze Nacht. Zusätzlich kann der Suspend vor dem ersten Schwarz-Paket greifen, weil der Handler nicht wartet.
- **Fix:**
  - „Aus“ wegen Leerlauf mit Timeout-Byte 255 senden, also Realtime ohne Ablauf, oder per JSON-API `{"on":false}` bzw. `{"live":false}` und beim Fortsetzen wiederherstellen.
  - Im `PBT_APMSUSPEND`-Handler das Ausschalten synchron mit kurzer Zeitgrenze auslösen.

**P5-M4 – WorkerW-Host: Fallback und Windows-Version werden nicht sicher erkannt; keine erneute Prüfung**

- **Fundstellen:**
  - `crates/fx/src/win/desktop.rs:87-128`, insbesondere `:100-103`: Das Timeout von `SendMessageTimeoutW` wird nur geloggt.
  - `crates/fx/src/host.rs:63-66`: „DefView in Progman“ wird als raised Desktop gewertet.
  - `crates/fx/src/win/ui.rs:721`: Neuaufbau nur, wenn der Host tot ist.
  - `crates/fx/src/win/ui.rs:969-998`: Fenstererzeugung.
- **Status:** VERMUTET (auf Windows nicht ausführbar)
- **Szenario:**
  - Beim Autostart nach der Anmeldung antwortet der beschäftigte Explorer nicht innerhalb von 1 s auf `0x052C`. Unter Windows 10 bzw. Windows 11 vor 24H2 ist `SHELLDLL_DefView` dann noch Kind von Progman, und `choose_host` wählt „raised desktop (24H2)“.
  - Verarbeitet Explorer die bereits zugestellte `0x052C`-Nachricht später, entstehen die WorkerW-Ebenen *über* Progman, und das Wallpaper ist unsichtbar.
  - Weder dieser Fall noch `ProgmanFallback` wird je erneut bewertet, weil der Host weiterlebt.
  - 24H2-spezifisch: Die Wallpaper-Fenster sind gewöhnliche, nicht geschichtete Kinder eines Progman mit `WS_EX_NOREDIRECTIONBITMAP`. Bekannte Implementierungen (z. B. Lively) setzen `WS_EX_LAYERED`, und der Bitblt-Swapchain-Fallback zeichnet in eine nicht vorhandene Redirection-Surface.
- **Fix:**
  - 24H2 an einem WorkerW-*Kind* von Progman nach `0x052C` (oder an `WS_EX_NOREDIRECTIONBITMAP` von Progman) erkennen.
  - Bei Timeout oder Fallback mit Backoff erneut `0x052C` senden und das Layout einige Sekunden lang neu bewerten.
  - Bei `SPI_SETDESKWALLPAPER` das Layout auch bei lebendem Host prüfen.
  - Auf echter 24H2-Installation verifizieren; ggf. `WS_EX_LAYERED` mit `LWA_ALPHA 255`.

**P5-M5 – Leistungsziel für das Standard-Wallpaper nicht belegt; die Abschätzung liegt deutlich darüber**

- **Fundstellen:**
  - Zusage: `docs/wallpapers.md:309-311` („aurora … 1080p, 30 fps … under 3 % of an iGPU“).
  - Shader: `crates/fx/assets/wallpapers/aurora/shader.hlsl`.
  - Standardwerte: `crates/config/src/fx.rs:84-99` (fps 30, `render_scale` 1.0, `default = "aurora"`).
- **Status:** VERMUTET (Abschätzung)
- **Szenario:**
  - `aurora` hat ≈ 726 DXIL-Instruktionen pro Pixel (330 fmul, 171 fadd, 98 frac, 19 floor, 6 exp, 4 sin), selbst nach FMA-Fusion etwa 550–600 Operationen.
  - 1080p30 = 62 Mpx/s, also ≈ 35·10⁹ Ops/s. UHD 620/630 schafft ≈ 0.2·10¹² Lane-Ops/s, das ergibt ca. 15–20 %; bei 4K das Vierfache.
  - Unter 3 % bleibt nur auf aktuellen iGPUs (Iris Xe ≈ 3–4 %, 680M ≈ 2 %).
  - Eine GPU-Zeitmessung (Timestamp-Queries) zur Überprüfung gibt es nicht; `frame_ms` misst nur die CPU.
- **Fix:** Auf einer Referenz-iGPU messen und GPU-Timestamps in die Telemetrie aufnehmen. Standardwerte anpassen: `aurora` mit `fps = 20` oder günstiger, adaptives `render_scale` bei hoher Auflösung. Die Doku-Zahl nur mit Messung angeben.

**P5-M6 – Controller-Thread kann beim Stoppen der Audioaufnahme hängen**

- **Fundstellen:** `crates/fx/src/win/audio.rs:84-87` (`handle.join()` ohne Zeitgrenze), Aufruf über `Platform::audio` aus dem Controller (`crates/fx/src/win/mod.rs:66-68`).
- **Status:** VERMUTET
- **Szenario:** Der Capture-Thread steckt in einem WASAPI- oder MMDevice-Aufruf (`Activate`, `Initialize`, `GetDefaultAudioEndpoint`; bekannt bei Bluetooth-Endpunkten oder Neustarts von audiosrv). Wechselt dann das Wallpaper weg vom audioreaktiven Paket, blockiert der einzige Zustands-Schreiber. IPC-Anfragen laufen in den 5-s-Timeout, und Plans werden nicht mehr verteilt.
- **Fix:** Stop signalisieren und asynchron joinen (Handle in einen Aufräum-Thread oder eine Retire-Liste verschieben); den Neustart erst nach Ende des alten Threads zulassen.

### Niedrig

- **P5-N1 – RGB-Worker wachen auch im Aus-Zustand auf**
  - **Fundstellen:** `crates/rgb/src/worker.rs:768` (`idle_tick` 500 ms, `:88`); WLED-Keepalive jede Sekunde; Doku `docs/wallpapers.md:365-366` („does not wake up at all“).
  - **Status:** BESTÄTIGT (Code)
  - **Szenario:** Bei gesperrter Sitzung oder ausgeschalteten Displays bleibt der `DeviceManager` aktiv. Jeder Worker wacht 2× pro Sekunde auf, der OpenRGB-Worker pollt den Socket, WLED sendet jede Sekunde ein Paket. Die Doku-Aussage stimmt daher nur ohne RGB.
  - **Fix:** Im Aus-Zustand ohne Keepalive-Bedarf unbegrenzt auf die Condvar warten. Das setzt P5-M3 voraus (Timeout 255).
- **P5-N2 – Defekte Pakete werden mit voller fps neu präsentiert**
  - **Fundstellen:** `crates/fx/src/win/render.rs:797` (`due` gilt auch für den Fallback), `:248-251`.
  - **Status:** BESTÄTIGT (Code)
  - **Szenario:** Bei einer Fallback-Fläche (Kompilierfehler) wird 30× pro Sekunde eine graue Fläche gecleart und präsentiert, inklusive Wakeups.
  - **Fix:** Fallback nur bei `needs_frame` zeichnen.
- **P5-N3 – Sperrzustand wird beim Start nicht abgefragt**
  - **Fundstelle:** `crates/fx/src/win/ui.rs:469` (nur Notifications)
  - **Status:** VERMUTET
  - **Szenario:** Startet der Supervisor tessera-fx bei gesperrter Sitzung neu, werden Wallpaper gerendert und LEDs eingeschaltet, bis der nächste Lock- oder Unlock-Wechsel eintrifft.
  - **Fix:** Initial z. B. per `WTSQuerySessionInformationW(WTSSessionInfoEx)` bzw. `OpenInputDesktop` prüfen.
- **P5-N4 – Deaktivieren von RGB blockiert den Render-Thread**
  - **Fundstelle:** `crates/fx/src/win/render.rs:443` (`rgb_ext::shutdown` joint die Worker)
  - **Status:** BESTÄTIGT (Code)
  - **Szenario:** Die Wallpaper stehen bis zu 3 s, wenn `[rgb] enabled = false` gesetzt wird.
  - **Fix:** Den Manager in einen Hintergrund-Thread verschieben (die Worker schalten die LEDs ohnehin selbst ab).
- **P5-N5 – Parameter-IDs `uv` und `pos` werden akzeptiert**
  - **Fundstelle:** `crates/fx/src/package/manifest.rs:514`
  - **Status:** BESTÄTIGT (Test `review_entry_point_argument_names_are_reserved`; DXC meldet „expected ')'“)
  - **Szenario:** Diese IDs werden zu `#define`s und brechen die festgelegte Signatur von `main`. Die Fehlermeldung zeigt auf Zeile 1 des Autors, nicht auf das Manifest.
  - **Fix:** `uv`, `pos` und die skalaren `min16float`, `min10float`, `min16int`, `min12int`, `min16uint` reservieren.
- **P5-N6 – `D3DCompile` ohne Zeit- oder Speichergrenze**
  - **Fundstelle:** `crates/fx/src/win/compile.rs:160`
  - **Status:** VERMUTET
  - **Szenario:** Ein `[unroll]` über zehntausende Iterationen kann fxc minuten- und gigabyteweise beschäftigen. Der einzige Worker blockiert dabei auch die Effekt-Kompilierung, und der Prozess wächst weit über 60 MB.
  - **Fix:** Kompilierung in einem Kindprozess mit Zeit- und Speicherlimit (Job Object), oder mindestens ein Watchdog mit Fehlermeldung.
- **P5-N7 – „Companions neu starten“ beendet tessera-fx hart**
  - **Fundstelle:** `crates/daemon/src/manager.rs:802` (`Child::kill` = `TerminateProcess`)
  - **Status:** BESTÄTIGT (Code, Daemon-Seite)
  - **Szenario:** Es gibt kein LED-Aus, kein Ende der Razer-Session und kein Desktop-Repaint.
  - **Fix:** Zuerst `WM_CLOSE` an das Kontrollfenster (Klasse `TesseraFxControl`) bzw. einen IPC-Shutdown senden und erst nach einer Zeitgrenze `kill`.
- **P5-N8 – Doku-Inkonsistenzen**
  - **Status:** BESTÄTIGT
  - `docs/effects.md:128` sagt „LEDs turn off when tessera-fx exits“, `docs/rgb.md` dagegen, dass WLED zum eigenen Effekt zurückkehrt und Razer an Synapse zurückgegeben wird.
  - `docs/rgb.md:72-73` beschreibt „the service's own dimming (for example while fading out)“. Ein Ausblenden gibt es nicht; `render(…, 1.0)` steht in `crates/fx/src/win/render.rs:993`.
  - Der Doc-Kommentar von `Pacer::set_fps` (`crates/fx/src/schedule.rs:33`) widerspricht der Implementierung (der Termin wird zurückgesetzt).
  - Zu `wallpapers.md:366` siehe P5-N1.
- **P5-N9 – Geräte und Layouts gegenüber SignalRGB schmal**
  - **Fundstellen:** `crates/config/src/fx.rs` (`RgbBackend`, `LedLayout`)
  - **Status:** BESTÄTIGT
  - **Szenario:** Es gibt nur OpenRGB, WLED und Razer; Hue (Entertainment), Nanoleaf, Govee LAN, Corsair iCUE und Logitech fehlen. Layouts sind nur horizontal, vertikal, Ring und Matrix: keine Drehung, keine eigenen LED-Koordinaten (z. B. Lüfterringe mit Versatz), kein grafischer Layout-Editor (`led_positions` existiert nur als API).

## Was für eine höhere Note nötig wäre

1. **P5-H1:** Quarantäne für Programme, die einen Device-Lost bzw. TDR auslösen, eine Probe-Ausführung neuer Programme, ein globaler Stopp nach wiederholten Verlusten und kein Ausführen fremder Programme auf WARP. Dazu ein Test für die Entscheidungslogik, die dafür als reine Funktion herausgelöst werden sollte.
2. **P5-H2:**
   - Workspace-Eingaben im Konstantenpuffer (`workspace_index`, `workspace_changed`) plus `local_time`/`date`, in Präambel, Doku und Test.
   - Wallpaper-Zeitpläne bzw. Playlists.
   - `source = "screen"` über Desktop Duplication.
3. **P5-M1 bis M3 beheben**, sodass die vier Regressionstests aus `/tmp/review-p5-tests.rs` (ggf. angepasst) grün werden:
   - Zeitbasis bei niedrigen fps,
   - LED-Wallpaper-Sync bei pausierter Fläche,
   - WLED „aus“ ohne Keepalive bzw. synchron beim Suspend.
4. **P5-M4:** Robuste Unterscheidung zwischen 24H2 und dem Zustand vor der Teilung, erneute Prüfung nach Timeout oder Fallback, Verifikation auf Windows 10, Windows 11 23H2 und 24H2 (auch mit Explorer-Neustart und Autostart bei der Anmeldung).
5. **P5-M5:** GPU-Timestamp-Telemetrie, Messung auf einer Referenz-iGPU (1080p und 4K), konservativere Standardwerte, eine Leistungsangabe in der Doku nur mit Messung.
6. **P5-M6** und **P5-N1 bis N4:** Controller und Render-Thread nie auf Joins blockieren lassen; im Aus-Zustand keine Wakeups.
7. **Tests:** Render-Scheduling (`next_deadline`, Token, Fallback) und Host-Neubewertung als reine Logik herauslösen und testen; Doku-Inkonsistenzen (N8) bereinigen.

## Begründung der Note

Die Ingenieursqualität ist hoch:

- saubere Architektur, konsequent getestete reine Logik;
- korrektes und verifiziertes Layout des Konstantenpuffers, gültige Shader;
- durchdachtes Thread- und Lebenszyklus-Management unter Windows;
- ein RGB-Crate, das Netzwerkausfälle sauber verkraftet;
- eine Dokumentation, mit der Autoren tatsächlich arbeiten können.

Die Schwelle 8.5 verlangt jedoch „keine bekannten Fehler der Schwere hoch oder mittel“, und hier stehen dagegen:

- ein Robustheitsproblem hoher Schwere genau in einem ausdrücklich geprüften Szenario (Endlosschleife im Shader bzw. GPU-Timeout);
- drei fehlende Bestandteile des vereinbarten Umfangs (Workspace-Ereignisse im Paketformat, Zeitpläne, Bildschirm-Quelle);
- drei bestätigte Fehler mittlerer Schwere (Zeitbasis, WLED im Ruhezustand, eingefrorener Wallpaper-Sync);
- drei vermutete Probleme mittlerer Schwere (Host-Fallback, unbelegtes Leistungsziel, blockierendes Audio-Join).

Der gewichtete Mittelwert von 7.06 ergibt **7.1 / 10 – nicht bestanden**.

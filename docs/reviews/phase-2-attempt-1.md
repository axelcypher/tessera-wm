# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 1)
**Note: 6.7 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Phase 2 ist handwerklich sauber gebaut. `cargo clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings` läuft ohne Befund durch, ebenso mit `--all-targets` und unter Linux. Jeder unsafe-Block trägt einen SAFETY-Kommentar. Die TOML-Konfiguration ist durchdacht: `deny_unknown_fields`, Zeilennummern in Fehlermeldungen, ein JSON-Schema mit Befehls-Pattern, ein Bless-Test und ein Minimal-TOML-Roundtrip. Der kommentierte Standard-Config-Template ist vorbildlich. Bei 3 × 3000 Proptest-Fällen trat im Release-Build keine Panic auf; die zufällig erzeugten Migrationen ließen sich stets verlustfrei serialisieren.

Für „enterprise-grade“ und „weniger Bugs als komorebi“ reicht der Stand aber nicht. Ich habe **3 Probleme hoher Schwere** gefunden:
- **Policy-Umgehung:** Die Maschinen-Policy lässt sich mit einer einzigen Benutzer-Umgebungsvariable abschalten. Außerdem wird sie aus einem Verzeichnis gelesen, das standardmäßig jeder Benutzer anlegen darf.
- **Monitorzuordnung:** `display_index_preferences` mit Seriennummern (die von komorebi empfohlene Form) werden falsch migriert. Dadurch gehen alle Monitor- und Workspace-Einstellungen verloren.
- **`layered_applications`:** Diese Regeln werden zu einem erzwungenen `manage`, sodass z. B. Steam-Popups und Tool-Fenster gekachelt werden.

Dazu kommen **zahlreiche mittlere Fehler**:
- Migrationssemantik: `float_rules`, `floating`/`float`, `Legacy`-Matching.
- Der Bericht verschweigt verworfene Schlüssel.
- Hotkeys aus mehrzeiligen AHK-Bindungen gehen still verloren.
- IPC-Robustheit: Der Server-Loop endet bei jedem Fehler, Clients haben kein Timeout, ebenso Idle-Verbindungen; SQOS-Flags und eine Prüfung der Server-Identität fehlen.
- Bei der häufigsten Konfigurationsfehler-Klasse ist die Fehlermeldung nutzlos.

Die Tests (48 Stück) decken den Umfang nur dünn ab und schreiben teilweise falsche Semantik fest. Es fehlt jede Benutzerdokumentation, und es gibt 5 tote Verweise auf `docs/*.md`.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 6.0 | 3 hohe Befunde: Policy-Umgehung, Seriennummer-Präferenzen, layered → forced manage. Rund 11 mittlere: Migrationssemantik, stiller Hotkey-Verlust, IPC-DoS/Timeouts/Impersonation, unbrauchbare Fehlermeldung bei Befehls-Tippfehlern. Positiv: keine Panic im Release-Fuzzing, robuste Größenlimits, BOM-Behandlung, Fail-closed bei fehlerhafter Policy. |
| Feature-Vollständigkeit | 20 % | 7.0 | Alle 5 komorebi-Quelldateien plus Markdown-Bericht, Custom Layouts, Workspace-/Layout-Regeln, Schichtung mit gesperrten Schlüsseln, Modi, Bar/Wallpaper/RGB, IPC mit Subscriptions. Es fehlen: `float_rules`-Alias, ASC-Schlüssel `floating`, `theme`, `layout_options`, per-Workspace-/per-Monitor-Optionen, Bibliotheks-AHK (`Focus("left")`), `.pause`, komorebic-Kompatibilität (`start --whkd/--bar`, `enable-autostart`, `quickstart`, `monitor-information`, `visible-windows`, `log` mit Follow). |
| Testqualität & Abdeckung | 15 % | 6.0 | 48 Tests (config 34, ipc 6, common 5, cli 3) für etwa 4 300 Zeilen. Gute Fixture-Tests der Migration und ein Schema-Bless-Test. `proptest` ist Dev-Dependency, wird aber nicht benutzt. Watcher ungetestet, keine Tests des Named-Pipe-/Security-/Display-/Autostart-Codes, keine CI-Workflows. Bestehende Tests schreiben Fehler fest (`migrate/tests.rs:214`, `:217-218`, `:236`). |
| Performance / geringe Last | 10 % | 8.0 | Release: Migration von 600 Apps (1200 Regeln, davon 600 Regex) in 4,8 ms, Validierung 72 ms, Template-Parse 0,3 ms. Watcher und IPC sind ereignisgetrieben. Nachteile: Jede Notification (voller State) wird pro Subscriber geklont und serialisiert; 16 MiB Lesepuffer pro Verbindung; der RuleSet wird doppelt kompiliert (Validierung und WM). |
| Codequalität | 10 % | 8.0 | Strenge Lints, clippy sauber (Linux und Windows, alle Targets), saubere Fehlertypen, SAFETY-Kommentare. Abzüge: untypisierte `serde_json::Value`-Migration in einer 470-Zeilen-Funktion mit manueller „handled“-Liste; falscher HRESULT→Win32-Mapping (`security.rs:26-28`); toter Code (`komorebi.rs:411`); irreführender Kommentar zu Pipe-Squatting (`server.rs:135-136`). |
| Dokumentation | 10 % | 6.5 | Sehr gutes kommentiertes Template, gute Modul-Docs und Schema-Beschreibungen. Kein README, keine Benutzerdoku. 5 tote Verweise (`docs/configuration.md`, `bar.md`, `installation.md`, `wallpapers.md`, `rgb.md`), 178 `missing_docs`-Warnungen (config 148, ipc 30). IPC-Protokoll nur im Kopf von `lib.rs` beschrieben. |

Gewichtet: 0.35·6.0 + 0.20·7.0 + 0.15·6.0 + 0.10·8.0 + 0.10·8.0 + 0.10·6.5 = 2.10 + 1.40 + 0.90 + 0.80 + 0.80 + 0.65 = **6.65 ≈ 6.7**

## Ausgeführte Prüfungen
- **Kopie:** `/tmp/review-copy-p2` (per `tar`, da `rsync` fehlt). Target-Verzeichnisse waren `/tmp/review-target-p2` und `/tmp/review-target-p2-win`. Alle drei habe ich am Ende gelöscht. In `/home/user/windowmanager` ist nichts verändert (`git status` leer).
- **Bestehende Tests:** `cargo test -p tessera-config -p tessera-ipc -p tessera-common -p tessera-cli` → **48 passed**, 0 failed.
- **Clippy:**
  - `cargo clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings` → **Exit 0**.
  - Dasselbe mit `--all-targets` für die vier Crates (Windows und Linux) → **Exit 0**.
- **Format und Doku:**
  - `cargo fmt --all --check` → sauber.
  - `cargo doc` mit `-D rustdoc::broken_intra_doc_links` → sauber.
  - `cargo doc` mit `-W missing_docs` → config 148, ipc 30, common 0 Warnungen.
- **CLI manuell** (`tesserac`, mit `TESSERA_*_HOME` auf das Scratch-Verzeichnis umgelenkt): Hilfe, Exit-Codes (0/1/2/3), `check`, `init`, `paths`, `log`, `migrate`, `migrate --dry-run`, Argumentfehler, Tippfehlervorschläge.
- **Realistische Migration** (komorebi.json 0.1.38 mit `theme`, `float_rules`, `display_index_preferences` per Seriennummer, `layout_options`, Animation sowie whkdrc) über die CLI. Ergebnis: Die Datei wird geschrieben, `tesserac check` lehnt sie danach ab.
- **komorebi-Quickstart-Beispiele** (whkdrc mit 62 Bindungen, komorebi.ahk v2): Bis auf 4 in Phase 1 fehlende Befehle und `!+_` wurde alles migriert.
- **Eigene Bestätigungstests** (`crates/config/tests/review_p2.rs`): **22 Tests, 20 schlagen erwartungsgemäß fehl**: `review_ahk_multiline_hotkeys_are_reported`, `review_all_rule_errors_are_reported`, `review_applications_float_key_means_ignore`, `review_applications_floating_key`, `review_bar_alpha_survives_background`, `review_bar_unknown_keys_are_reported`, `review_builtin_bar_not_enabled_silently`, `review_custom_layout_name_collision`, `review_display_preference_with_serial_number`, `review_duplicate_mode_enter_keys_are_detected`, `review_float_rules_alias_is_migrated`, `review_layered_applications_do_not_force_manage`, `review_legacy_class_matching_is_prefix_or_suffix`, `review_legacy_title_does_not_overmatch`, `review_policy_and_user_hotkey_spelling`, `review_policy_location_not_user_controlled`, `review_unknown_command_in_binding_has_helpful_message`, `review_unknown_workspace_and_monitor_keys_are_reported`, `review_whkd_hash_inside_command`, `review_workspace_rules_follow_renamed_workspace`.
- **Fuzz/Proptest** (`review_fuzz.rs`):
  - Zufällige komorebi.json → Migration → Minimal-TOML → Parse → Gleichheit: 3000 Fälle (Release) und 2000 (Debug), **bestanden**.
  - whkd/AHK/Bar/ASC mit beliebigem Text: **keine Panic**.
  - Zufälliges TOML durch Parse und Validierung: **keine Panic**.
  - 50 000-fach verschachteltes TOML: kein Stack-Overflow.
  - **Fehlgeschlagen:** Overflow-Panic in `komorebi.rs:27` (Debug); eine migrierte Konfiguration besteht die Validierung nicht.
- **IPC-Tests über Unix-Sockets** (`crates/ipc/tests/review_ipc.rs`):
  - Hängender Server → `Client::request` blockiert nach 8 s noch → **BESTÄTIGT**.
  - 16-MiB-Anfrage → Verbindung wird kommentarlos geschlossen (in 40 ms).
  - Idle-Verbindung nach 6 s noch offen → **BESTÄTIGT**.
  - Ein nicht lesender Subscriber blockiert andere nicht (bestanden). Der schnelle Subscriber erhielt im Debug-Build nur 272 von 2001 Notifications (Lag); das ist erwartetes broadcast-Verhalten, wird dem Client aber nicht gemeldet.
- **Watcher** (`review_watch.rs`): Debounce funktioniert (5 Schreibvorgänge → 1 Reload). Eine Datei in einem beim Start fehlenden Verzeichnis wird nie bemerkt → **BESTÄTIGT**.
- **Performance** (Release, ignorierter Test): Migration 4,8 ms, Validierung 72 ms bei 1200 Regeln, Serialisierung 4,4 ms (103 KiB), Parse 4,7 ms, Template 0,3 ms.
- **Windows-Code** nur gelesen: `security.rs`, `server.rs` (imp), `client.rs`, `display.rs`, `autostart.rs`, `process.rs`.

## Stärken
- **Konfigurationsmodell.** Klare Abschnitte, `deny_unknown_fields` überall. Jede Datei wird zuerst einzeln geparst, sodass Fehler auf die richtige Datei und Zeile zeigen (`load.rs:107-112`). Größenlimit 4 MiB, BOM-Toleranz.
- **JSON-Schema** mit Regex-Pattern für Befehle und Farben, dazu ein Bless-Mechanismus mit Test (`lib.rs:248-260`).
- **Minimal-TOML** (`lib.rs:147-207`) entfernt Defaults auch in Arrays of Tables. Per Proptest geprüft: Der Roundtrip ist verlustfrei.
- **Validierung** mit Pfadangaben (`monitors[0].workspaces[2].layout`), Bereichsprüfungen (auch NaN/∞), Kollisionsprüfung kanonisierter Hotkeys und Warnungen für Hotkeys ohne Modifier.
- **Migrationsbericht** in drei Stufen (migrated/approximated/skipped). Unbekannte Top-Level-Schlüssel werden aufgefangen. `global_work_area_offset` wird korrekt von komorebis Breiten-/Höhen-Subtraktion in Insets umgerechnet (`komorebi.rs:21-29`). Doppelte Workspace-Namen werden aufgelöst, Custom Layouts konvertiert und validiert.
- **IPC:** zeilenweises JSON mit Größenlimit auf beiden Seiten. Eine kaputte Anfrage bekommt eine Fehlerantwort, ohne dass die Verbindung abbricht. DACL `D:P(A;;GA;;;<user>)(A;;GA;;;SY)` ist korrekt, `reject_remote_clients` und `first_pipe_instance` sind gesetzt. Subscriber-Lag ist über `broadcast` begrenzt.
- **Windows-unsafe-Code** ist sorgfältig: korrekte Puffergrößen (`GetTokenInformation` mit u64-Alignment, `QueryDisplayConfig` mit `take(np)`, `RegGetValueW` mit Byte-Größen), `LocalFree` genau einmal, Handle-Wrapper mit Drop.
- **CLI:** gute Fehlermeldungen mit Tippfehlervorschlag, Exit-Code 3 für „läuft nicht“, komorebic-Präfix-Toleranz, `--dry-run` und `--force`. Der Bericht wird neben die Konfiguration geschrieben.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch

**H1 – Maschinen-Policy per Benutzer-Umgebungsvariable abschaltbar; Policy-Verzeichnis für jeden Benutzer beschreibbar**
- Fundstelle: `crates/config/src/paths.rs:76-81`, `load.rs:153-159`. **BESTÄTIGT** (`review_policy_location_not_user_controlled`; zudem zeigt `tesserac paths` den umgelenkten Pfad).
- Szenario Umgehung: Der Benutzer setzt `TESSERA_MACHINE_HOME` (oder `ProgramData`) in `HKCU\Environment` auf ein leeres Verzeichnis. Die Policy wird nicht mehr gefunden, und alle „gesperrten“ Schlüssel sind frei.
- Szenario fremde Policy (VERMUTET, Standard-ACL von `C:\ProgramData`: Users dürfen Ordner anlegen, CREATOR OWNER hat Vollzugriff): Solange kein Installer `%ProgramData%\Tessera` mit restriktiver ACL anlegt, kann jeder Benutzer dort `policy.toml` bzw. `defaults.toml` ablegen. Diese Dateien gelten dann für **alle** Benutzer der Maschine. Über `exec`-Hotkeys oder `[bar.widgets.*] command` entsteht so Codeausführung im Kontext anderer Benutzer, etwa auf Terminalservern.
- Zusätzlich gilt: Gesperrte Schlüssel lassen sich zur Laufzeit per IPC überschreiben (`focus-follows-mouse enable`, `container-padding`, `resize-delta`, …). Der Server-Handler bekommt keinerlei Information, die das verhindern könnte (VERMUTET, der Daemon fehlt noch). Arrays werden außerdem nur ganz ersetzt, sodass ein Admin keine Pflichtregeln *zusätzlich* zu Benutzerregeln erzwingen kann.
- Fix:
  - Policy-Pfad nicht aus Benutzer-Umgebungsvariablen ableiten: `SHGetKnownFolderPath(FOLDERID_ProgramData)` oder `HKLM\SOFTWARE\Policies\Tessera`; `TESSERA_MACHINE_HOME` nur in Debug-Builds oder für Tests zulassen.
  - Owner und DACL von Datei und Verzeichnis prüfen (nur Administrators/SYSTEM dürfen schreiben), sonst die Policy ignorieren und warnen.
  - Für Laufzeitbefehle eine Zuordnung Befehl → Konfigurationsschlüssel definieren und gesperrte Befehle ablehnen.

**H2 – `display_index_preferences` mit Seriennummer wird zu `match.id`: die Monitor-Konfiguration greift nie**
- Fundstelle: `crates/config/src/migrate/komorebi.rs:426-428`; Abgleich in `crates/core/src/wm/monitors.rs:16-21`. **BESTÄTIGT** (`review_display_preference_with_serial_number`: `assign_monitors` liefert `[(0, None)]`).
- Szenario: komorebi vergleicht Präferenzwerte mit `serial_number_id` **oder** `device_id`, und die komorebi-Doku empfiehlt die Seriennummer. Tessera schreibt jeden Wert nach `match.id`, also in einen Teilstring-Vergleich gegen den Gerätepfad. Für jede so migrierte Monitorzeile gibt es dann keinen Treffer. Alle Workspaces, Namen, Layouts und Paddings dieses Monitors fallen auf die Defaults zurück, und Workspace-Regeln laufen ins Leere. Der Bericht meldet trotzdem „migrated“.
- Fix: Das Format erkennen (Geräte-IDs enthalten `&`/`UID`) und je nachdem `match.id` oder `match.serial` setzen. Besser wäre ein `match.any`, das ID **oder** Seriennummer akzeptiert. Dazu ein Test mit Seriennummer.

**H3 – `layered_applications` / ASC `layered` werden zu `action = "manage"` und hebeln damit alle Fenster-Heuristiken aus**
- Fundstelle: `crates/config/src/migrate/komorebi.rs:552-562`, `migrate/applications.rs:47-49`; Wirkung in `crates/core/src/rules.rs:720-723`. **BESTÄTIGT** (`review_layered_applications_do_not_force_manage`: Ein titelloses, layered Tool-Fenster von `steamwebhelper.exe` wird als `Tile` klassifiziert).
- Szenario: In komorebi hebt `layered` nur den Ausschluss von `WS_EX_LAYERED` auf. Steam ist dort das ausdrücklich genannte Beispiel. `Manage` setzt in Tessera `forced = true`, wodurch auch Prüfungen auf leeren Titel, Tool-Fenster, `no_activate`, owned Dialoge und fehlende Caption entfallen. Steam-Tooltips, Kontextmenüs und Benachrichtigungen würden gekachelt. Der bestehende Test `migrate/tests.rs:217-218` schreibt dieses Verhalten fest.
- Fix: Nur `options = ["layered"]` setzen, ohne `action`. Test anpassen.

### Mittel

**M1 – `float_rules` (komorebi-Alias für `ignore_rules`) wird nicht migriert**
- Fundstelle: `komorebi.rs:541-542`, `603-617`, `638-641`. **BESTÄTIGT** (`review_float_rules_alias_is_migrated`; Bericht: „option 'float_rules' has no Tessera equivalent“).
- Szenario: Viele bestehende komorebi.json (Quickstart vor 0.1.31) verwenden `float_rules`, und komorebi akzeptiert den Alias weiterhin. Nach der Migration werden Launcher, Peek-Fenster usw. plötzlich gekachelt.
- Fix: `float_rules` wie `ignore_rules` behandeln (und `float_rules` sowie `ignore_rules` zusammenführen).

**M2 – applications.json: `floating` wird verworfen, `float` falsch als Float gedeutet**
- Fundstelle: `migrate/applications.rs:43-57`.
- `floating` wird als „unknown category“ übersprungen: **BESTÄTIGT** (`review_applications_floating_key`).
- `float` ist bei komorebi der Altname von `ignore` (Fenster bleibt unverwaltet und auf allen Workspaces sichtbar). Tessera macht daraus verwaltete Float-Fenster, die beim Workspace-Wechsel versteckt werden: **VERMUTET** (Alias laut komorebi-Quelle `AscApplicationRules`; `review_applications_float_key_means_ignore` zeigt `Float`). Auch `migrate/tests.rs:236` schreibt das fest.
- Fix: `floating` → `Float`, `float` → `Ignore`.

**M3 – `Legacy`-Matching falsch übersetzt**
- Fundstelle: `crates/config/src/migrate/rules.rs:23-29`. **BESTÄTIGT** (`review_legacy_class_matching_is_prefix_or_suffix`, `review_legacy_title_does_not_overmatch`).
- Szenario: komorebi prüft bei `Legacy` (auch ohne `matching_strategy`) für Class und Title `starts_with || ends_with`, für Exe und Path `eq`. Tessera macht aus Class ein `Equals`, sodass etwa `Chrome_WidgetWin` nicht mehr auf `Chrome_WidgetWin_1` passt. Aus Title wird `contains`, was zu viel matcht („Meeting“ trifft „Zoom Meeting Window“).
- Fix: Für Class/Title `Matcher::Any([starts_with, ends_with])` erzeugen (bzw. eine äquivalente Regex `^(?:id).*|.*(?:id)$` mit escaptem `id`).

**M4 – Unbekannte Monitor-, Workspace- und Bar-Schlüssel verschwinden ohne Berichtseintrag**
- Fundstelle: `komorebi.rs:424-515` (kein Catch-all auf Monitor-/Workspace-Ebene), `migrate/bar.rs:86-140`. **BESTÄTIGT** (`review_unknown_workspace_and_monitor_keys_are_reported`, `review_bar_unknown_keys_are_reported`).
- Szenario: `layout_options` (z. B. Spaltenzahl beim Scrolling-Layout), `window_container_behaviour_rules`, `floating_layer_behaviour`, Workspace-`work_area_offset`, Monitor-`container_padding`/`wallpaper` und in der Bar `position`, `frame`, `grouping`, `max_label_width` gehen still verloren. Das widerspricht dem Moduldokument („Every decision is recorded“).
- Fix: Die Catch-all-Logik von der Top-Ebene auf Monitor-, Workspace- und Bar-Objekte übertragen; besser typisierte serde-Strukturen mit `#[serde(flatten)] rest: Map`.

**M5 – AHK: mehrzeilige Hotkeys gehen still verloren, und alle Default-Hotkeys werden trotzdem gelöscht**
- Fundstelle: `crates/config/src/migrate/ahk.rs:42`, `48`, `55`. **BESTÄTIGT** (`review_ahk_multiline_hotkeys_are_reported`: 0 Bindungen, Bericht leer).
- Szenario: `!h::` mit Rumpf `{ … }` in den Folgezeilen (v2) oder `Run …` / `return` (v1) passt nicht auf `line_re`. Es entsteht weder eine Bindung noch ein Berichtseintrag. Die CLI meldet nur, wenn Bindungen existieren, und der Benutzer hat nach der Migration keine Hotkeys. Ebenfalls nicht erkannt werden Hotkeys im Stil der komorebic-Bibliothek (`!h::Focus("left")`); diese werden immerhin als „skipped“ gemeldet.
- Fix: Mehrzeilige Rümpfe bis `}` bzw. `return` einlesen; nicht erkannte `::`-Zeilen immer melden; CamelCase-Bibliotheksaufrufe nach kebab-case abbilden; die CLI soll warnen, wenn eine Hotkey-Datei gelesen, aber 0 Bindungen erzeugt wurden.

**M6 – Tippfehler in Hotkey-Befehlen erzeugen eine nutzlose Fehlermeldung**
- Fundstelle: `crates/config/src/hotkey.rs:225-230` (`#[serde(untagged)] enum Actions`, ebenso `on_click` u. a. in `bar.rs`). **BESTÄTIGT** (`tesserac check` gibt „data did not match any variant of untagged enum Actions“ aus; `review_unknown_command_in_binding_has_helpful_message`).
- Szenario: Das ist die häufigste Fehlerklasse in der Konfiguration. Die gute Meldung aus `Command::parse` („unknown command 'focuss' (did you mean 'focus'?)“) geht verloren.
- Fix: `Deserialize` für `Actions` von Hand implementieren (String oder Sequenz, mit Weitergabe des inneren Fehlers).

**M7 – Windows-IPC-Server endet dauerhaft bei jedem Fehler von `connect`/`create`**
- Fundstelle: `crates/ipc/src/server.rs:127`, `139`, `141`. **VERMUTET** (Codeanalyse; Windows nicht ausführbar).
- Szenario: `max_instances(64)`. Kein Idle-Timeout (siehe M8). 64 offene Verbindungen, etwa von einem Bar-Leak, hängenden Clients oder einem bösartigen Prozess desselben Benutzers, lassen `CreateNamedPipeW` mit `ERROR_PIPE_BUSY` scheitern. `?` beendet dann `serve_loop` und damit die gesamte IPC des Daemons: CLI und Bar sind tot, bis Tessera neu startet. Dasselbe passiert bei `ERROR_NO_DATA`, wenn ein Client zwischen Erzeugen und `ConnectNamedPipe` verbindet und gleich wieder schließt.
- Fix: Fehler von `connect`/`create` loggen, kurz warten und weiterlaufen (Backoff). Instanzlimit höher oder unbegrenzt plus eigenes Verbindungslimit.

**M8 – Keine Timeouts: Clients hängen ewig, Idle-Verbindungen bleiben ewig offen**
- Fundstelle: `crates/ipc/src/client.rs:39-42`, `101-104`; `server.rs:65-67`. **BESTÄTIGT** auf dem Unix-Transport (`review_client_has_read_timeout`: blockiert nach 8 s noch; `review_idle_connections_are_closed`: nach 6 s offen). Windows nutzt synchrones `File` ebenfalls ohne Timeout.
- Szenario: Ein hängender Daemon lässt jedes `tesserac`-Kommando und jedes Hotkey-Skript unbegrenzt blockieren; `TIMEOUT` (5 s) gilt nur für `PIPE_BUSY`. Serverseitig belegen stumme Verbindungen Instanzen (verschärft M7). Eine zu große Anfrage wird kommentarlos geschlossen, nachdem der Server bis zu 16 MiB gepuffert hat.
- Fix: Lese-Timeout im Client (Overlapped I/O bzw. tokio-`ClientOptions` mit `timeout`, Unix `set_read_timeout`). Serverseitig `tokio::time::timeout` für die erste Anfrage und ein Idle-Timeout für Nicht-Subscriber. Anfragelimit auf etwa 64 KiB senken und mit einer Fehlerantwort quittieren.

**M9 – Client öffnet die Pipe ohne SQOS-Flags und prüft die Server-Identität nicht**
- Fundstelle: `crates/ipc/src/client.rs:39-42`; Kommentar `server.rs:135-136`. **VERMUTET** (Codeanalyse).
- Szenario: Pipe-Namen (`tessera-wm-<Sitzungs-ID>`) sind vorhersagbar. Auf Mehrbenutzer- oder RDS-Systemen kann ein anderer Prozess den Namen vor dem Daemon belegen. Folge 1: Der Daemon startet nicht (`first_pipe_instance` schlägt fehl, DoS über Benutzergrenzen). Folge 2: `tesserac` und die Bar sprechen mit dem Angreifer. Weil `std::fs::OpenOptions` kein `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` setzt, kann ein Angreifer mit `SeImpersonatePrivilege` (z. B. ein Dienstkonto) den Benutzer voll impersonieren. tokio setzt diesen Default genau deshalb. Der Kommentar „prevents pipe squatting“ stimmt nur für die Serverseite.
- Fix: Mit `OpenOptionsExt::security_qos_flags(SECURITY_IDENTIFICATION)` öffnen (oder tokio `ClientOptions`). Nach dem Verbinden Pipe-Owner bzw. `GetNamedPipeServerProcessId` und Token-SID gegen den eigenen Benutzer prüfen. Die Benutzer-SID in den Pipe-Namen aufnehmen.

**M10 – Erhöhter Daemon nimmt `exec` von Medium-IL-Prozessen an (UAC-Umgehung)**
- Fundstelle: `crates/ipc/src/security.rs:70-81` (bewusst gesetztes `S:(ML;;NW;;;ME)`); `server.rs:26-35` (der Handler erhält keine Client-Identität). **VERMUTET** (Design; Daemon noch leer).
- Szenario: Laut `autostart.rs:3-4` ist ein erhöhter Betrieb vorgesehen. Dann kann jeder nicht erhöhte Prozess des Benutzers `{"type":"command","command":"exec …"}` senden und erhält einen erhöhten Prozess. Gleiches gilt für `reload-configuration` mit einer vom Benutzer beschreibbaren Konfiguration.
- Fix: Dem Handler Client-PID, Integrity-Level und Elevation übergeben (`GetNamedPipeClientProcessId`). Im erhöhten Modus `exec` nur von erhöhten Clients annehmen oder mit dem verknüpften, nicht erhöhten Token starten.

**M11 – Migration aktiviert still die eingebaute Bar zusätzlich zum übernommenen Work-Area-Offset**
- Fundstelle: `crates/config/src/bar.rs:278`, `297` (`enabled = true`, `reserve_space = true`); `komorebi.rs:236-243`. **BESTÄTIGT** auf Konfigurationsebene (`review_builtin_bar_not_enabled_silently`), Laufzeitwirkung **VERMUTET**.
- Szenario: Ein yasb- oder komorebi-bar-Nutzer hat `global_work_area_offset {top: 40}`. Nach der Migration läuft Tessera mit eigener Bar (32 px reserviert) **plus** 40 px Offset. Das ergibt doppelten Rand und zwei Bars, und der Bericht erwähnt die Bar nicht.
- Fix: Ohne migrierte `komorebi.bar.json` `bar.enabled = false` setzen oder im Bericht deutlich warnen. Bei migrierter Bar den Offset in Höhe der Bar nicht zusätzlich übernehmen.

### Niedrig

**N1 – Migration schreibt eine ungültige Konfiguration und endet mit Exit 0**
- Fundstelle: `crates/cli/src/main.rs:321`, `334-355`. **BESTÄTIGT**: komorebi.json mit leerem Workspace-Namen → `wrote …`, Exit 0, danach meldet `tesserac check` einen Fehler.
- Fix: Bei Validierungsfehlern nicht schreiben, außer mit `--force`; Exit ≠ 0.

**N2 – `--dry-run` mischt Statuszeilen und Markdown-Bericht in stdout**
- Fundstelle: `main.rs:280`, `330-332`, `347-355`. **BESTÄTIGT**: `tesserac migrate --dry-run > tessera.toml` erzeugt eine ungültige Datei.
- Fix: Status auf stderr ausgeben; den Bericht nur mit `--report` ausgeben.

**N3 – Discovery von applications.json ignoriert den angegebenen komorebi.json-Pfad**
- Fundstelle: `migrate/mod.rs:150-162`, `komorebi.rs:620-626`. **BESTÄTIGT**: `--komorebi other/komorebi.json` liest `$HOME/applications.json` statt der Datei daneben. `app_specific_configuration_path` wird nie ausgewertet, steht aber unter „Migrated“, und die Meldung „auto-detected next to komorebi.json“ ist falsch.
- Fix: `app_specific_configuration_path` (String oder Array) auflösen; danach im Verzeichnis der angegebenen Datei suchen.

**N4 – Workspace-Regeln zeigen nach dem Umbenennen doppelter Namen auf den falschen Workspace**
- Fundstelle: `komorebi.rs:501` vs. `519-537`. **BESTÄTIGT** (`review_workspace_rules_follow_renamed_workspace`: Regel zeigt auf „dev“ statt auf „dev (2)“).
- Fix: Erst disambiguieren, dann Regeln erzeugen.

**N5 – Kollision bei Custom-Layout-Namen**
- Fundstelle: `komorebi.rs:98-116`. **BESTÄTIGT** (`review_custom_layout_name_collision`): `C:/a/wide.json` und `C:/b/wide.json` werden beide zu `wide`, und der zweite Workspace bekommt das falsche Layout.
- Fix: Nach Pfad deduplizieren und bei Namenskonflikten ein Suffix anhängen.

**N6 – Bar: `transparency_alpha` geht verloren, wenn `background` gesetzt ist**
- Fundstelle: `migrate/bar.rs:110-115`. **BESTÄTIGT** (`review_bar_alpha_survives_background`: a = 255 statt 200).
- Fix: Alpha nach der Hintergrundfarbe anwenden.

**N7 – whkd: ` #` innerhalb eines Befehls wird als Kommentar abgeschnitten**
- Fundstelle: `migrate/whkd.rs:31-33`, `88`. **BESTÄTIGT** (`review_whkd_hash_inside_command`: „unterminated double quote“).
- Fix: Kommentare nur außerhalb von Anführungszeichen erkennen.

**N8 – Integer-Overflow in `offset()`**
- Fundstelle: `komorebi.rs:27` (`r - l`, `b - t`). **BESTÄTIGT**: Panic „attempt to subtract with overflow“ im Debug-Build (`review_offset_overflow`); im Release wird still gewrappt.
- Fix: `saturating_sub`.

**N9 – Validierung meldet nur den ersten Regelfehler**
- Fundstelle: `validate.rs:184-186`. **BESTÄTIGT** (`review_all_rule_errors_are_reported`).
- Fix: Jede Regel einzeln kompilieren.

**N10 – Mehrere Modi mit derselben `enter`-Taste werden nicht erkannt**
- Fundstelle: `validate.rs:251-260`. **BESTÄTIGT** (`review_duplicate_mode_enter_keys_are_detected`).

**N11 – Benutzerbindung in anderer Schreibweise eines Policy-Hotkeys macht die ganze Konfiguration ungültig**
- Fundstelle: `load.rs:116-132` mit `validate.rs:244`. **BESTÄTIGT** (`review_policy_and_user_hotkey_spelling`).
- Fix: Hotkey-Schlüssel vor dem Mergen kanonisieren; bei Konflikt gewinnt die Policy mit einer Warnung.

**N12 – Watcher übersieht Dateien in Verzeichnissen, die beim Start fehlten**
- Fundstelle: `watch.rs:139-146`. **BESTÄTIGT** (`review_watch_basic_and_missing_dir`).
- Szenario: Weder eine nach `tesserac init` neu angelegte Benutzerdatei noch eine später verteilte Policy wird ohne Neustart geladen.
- Fix: Den nächsten existierenden Vorfahren beobachten.

**N13 – CLI-UX und komorebic-Kompatibilität**
- Fundstelle: `main.rs:4-5`, `211-216`, `506`; `main.rs:41-46`, `132-137`. **BESTÄTIGT**.
- Ein unbekannter WM-Befehl ergibt Exit 1, obwohl Exit 2 als „usage error“ dokumentiert ist.
- Der Hinweis „run `tesserac help` for a list“ verweist auf die falsche Liste (richtig wäre `tesserac commands`).
- `start --whkd/--bar`, `enable-autostart`, `quickstart`, `static-config-schema`, `monitor-information`, `visible-windows` und `log` mit Follow fehlen.

**N14 – Kleinere Mängel im Windows-Code**
- `to_io` behandelt ein HRESULT als Win32-Code (falsche Meldungstexte, `security.rs:26-28`). **BESTÄTIGT** durch Lesen.
- `exec` startet Konsolenprogramme ohne `CREATE_NO_WINDOW`. Migrierte whkd-Befehle (`pwsh -WindowStyle Hidden …`, `process.rs:23-27`, `whkd.rs:24-25`) lassen daher bei jedem Tastendruck kurz ein Konsolenfenster aufblitzen und starten jedes Mal eine neue pwsh (~0,3–0,7 s). **VERMUTET**.
- Fix: Einfache Programmaufrufe direkt ausführen statt über die Shell.

**N15 – Weitere Migrationsdetails**
- Unbekannte Zeitformate (`BinaryCircle`) werden als strftime-String durchgereicht (`migrate/bar.rs:28`).
- `theme` wird nicht konvertiert (nur als „approximated“ gemeldet).
- Ohne `display_index_preferences` ordnet Tessera Monitore von links nach rechts zu, komorebi nach Enumerationsreihenfolge. Das steht nicht im Bericht.
- Fehlen Paddings in komorebi.json, gelten Tessera-Defaults (8 px, DPI-skaliert) statt komorebis 10 px physisch, ebenfalls ohne Hinweis.

**N16 – Performance**
- Jede Notification mit vollem `StateSnapshot` wird pro Subscriber geklont und einzeln serialisiert (`server.rs:41`, `81-82`). Besser einmal serialisieren und als `Arc<[u8]>` verteilen.
- 16 MiB Lesepuffer pro Verbindung (`lib.rs:28`).

**N17 – Dokumentation**
- Kein README.
- Tote Verweise: `assets/tessera.toml:8`, `:240`, `:251`, `bar.rs:168`, `autostart.rs:4`.
- 178 `missing_docs`-Warnungen.
- Kein Hinweis auf UTF-16-Dateien (PowerShell 5 `Out-File`); die Fehlermeldung lautet dann nur „stream did not contain valid UTF-8“.

## Was für eine höhere Note nötig wäre
1. **H1–H3 beheben:**
   - Policy-Pfad fest und nur von Admins beschreibbar; ACL-Prüfung; Durchsetzung gesperrter Schlüssel auch zur Laufzeit.
   - Seriennummern bzw. Geräte-IDs korrekt zuordnen.
   - `layered` nur als Option migrieren.
2. **Migrationssemantik an komorebi angleichen und mit Tests absichern** (M1–M5): `float_rules`, `floating` und `float`, `Legacy` mit starts_with/ends_with, vollständiger Bericht auf allen Ebenen, mehrzeiliges und Bibliotheks-AHK. Die bestehenden Tests korrigieren, die falsches Verhalten festschreiben.
3. **IPC härten** (M7–M10): Server-Loop übersteht Fehler, Client- und Idle-Timeouts, kleines Anfragelimit mit Fehlerantwort, SQOS plus Server-Identitätsprüfung, Client-Identität und Integrity-Level im Handler, Schutz von `exec` bei erhöhtem Daemon.
4. **Brauchbare Fehlermeldung bei Befehls-Tippfehlern** (M6) und Aufräumen der CLI-UX (N1, N2, N13).
5. **Tests:** Proptests tatsächlich nutzen (Roundtrip, Migration, Validierung), Watcher-Tests, CLI-Integrationstests mit Exit-Codes, Windows-Tests für Pipe, Security, Display und Autostart in einer CI mit `windows-latest`.
6. **Dokumentation:** README, `docs/configuration.md` (inklusive Policy und Schichtung), `docs/migration.md` mit Mapping-Tabelle, IPC-Protokoll-Referenz, fehlende Rustdoc-Kommentare.

## Begründung der Note
Die technische Basis ist solide: sauberes Typsystem, strenge Lints, sorgfältiger unsafe-Code, keine Panics im Release-Fuzzing, ein lückenloser Serialisierungs-Roundtrip und ein gutes Template. Deshalb liegen Codequalität und Performance bei 8.0.

Gemessen an den Schwerpunkten dieses Reviews bleiben aber zu viele bestätigte Fehler:
- Die Enterprise-Policy lässt sich trivial umgehen (H1). Das ist genau die Eigenschaft, die „enterprise-grade“ ausmachen soll.
- Die komorebi-Migration, das zentrale Umstiegsversprechen, liefert bei verbreiteten Eingaben falsche Ergebnisse, ohne es im Bericht zu sagen: Seriennummer-Präferenzen (H2), Steam und andere layered Apps (H3), `float_rules`, `Legacy`-Matching, `floating`, verschwiegene Schlüssel, verlorene AHK-Hotkeys.
- Die IPC-Schicht ist gegen hängende Gegenstellen, Ressourcenerschöpfung und Pipe-Squatting nicht abgesichert.

Insgesamt habe ich 20 von 22 gezielten Bestätigungstests, 2 Fuzz-Befunde, 3 IPC-Befunde und einen Watcher-Befund reproduziert. Die eigene Testsuite ist dafür zu klein und bestätigt teils das Fehlverhalten. Nach Gewichtung ergibt sich **6.65 ≈ 6.7**, deutlich unter der Schwelle von 8.5.

*Anmerkung: Die Verzeichnisse `/tmp/review-copy-p2`, `/tmp/review-target-p2` und `/tmp/review-target-p2-win` sind gelöscht. Noch vorhanden sind `/tmp/review-copy`, `/tmp/review-target` und `/tmp/review-target-copy` aus dem Phase-1-Review; ich habe sie nicht angelegt und deshalb nicht angefasst.*

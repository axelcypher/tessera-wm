# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 2)
**Note: 8.0 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Gegenüber Versuch 1 (6.7) ist Phase 2 deutlich besser geworden. Von den 31 Befunden aus Versuch 1 sind 29 behoben und mit Regressionstests abgesichert. H1 ist im Kern behoben, mit Restlücken (neu M1, M2, M4), M10 teilweise (Details in der Statustabelle):
- **Policy:** Das Maschinenverzeichnis kommt aus `SHGetKnownFolderPath` statt aus der Umgebung. Owner und DACL von Datei und Verzeichnis werden geprüft. Gesperrte Schlüssel werden auch zur Laufzeit geprüft, und mit `[policy] append` kann ein Admin Pflichtregeln ergänzen.
- **Migration:** Seriennummern, `layered`, `float_rules`/`float`/`floating` und das Legacy-Matching entsprechen jetzt komorebi. Jeder nicht übernommene Schlüssel steht im Bericht. Mehrzeiliges AHK und die AHK-Bibliothek werden erkannt.
- **IPC:** Der Server übersteht Fehler mit Backoff. Client-, Erstanfrage- und Idle-Timeouts sind gesetzt, das Anfragelimit liegt bei 64 KiB mit Fehlerantwort. Clients öffnen mit `SECURITY_IDENTIFICATION`, prüfen die Server-Identität, und die Benutzer-SID steht im Pipe-Namen. Der Handler kennt den Peer, und ein erhöhter Daemon lehnt `exec`/`reload`/`load`/`save` von nicht erhöhten Clients ab.
- **Dokumentation:** README und vollständige Benutzerdoku (Konfiguration, Migration, IPC, Installation) sind da, ohne tote Links.
- **Prüfungen:** clippy ist auf Linux und Windows sauber, `missing_docs` meldet 0. Die vier Crates haben 196 Tests, darunter Property-Tests und Windows-Pipe-Tests in der CI.

Für „enterprise level, bug proof“ reicht es noch nicht. Ich habe **4 neue mittlere Befunde** bestätigt, alle mit fehlschlagenden Tests:
- **M1:** Maschinendateien werden gelesen und dekodiert, *bevor* ihre Vertrauenswürdigkeit geprüft wird. Jeder lokale Benutzer kann so die Konfiguration aller anderen Benutzer lahmlegen. Das ist im Auslieferungszustand möglich, weil kein Installer `C:\ProgramData\Tessera` geschützt anlegt.
- **M2:** Neun Laufzeitbefehle umgehen gesperrte Policy-Schlüssel. Ein Beispiel ist `named-workspace-container-padding`, das denselben Wert ändert wie das gesperrte `container-padding`.
- **M3:** Die Prozessnamen in whkds anwendungsspezifischen Blöcken sind *FileDescriptions* (z. B. „Google Chrome“), Tessera vergleicht sie aber mit Exe-Namen. Schon das README-Beispiel von whkd wird falsch migriert (Alt+Q schließt Chrome, statt ignoriert zu werden), und der Bericht nennt es „migrated“.
- **M4:** Eine fehlerhafte oder neuere Policy führt beim Start zu einem Fail-open. Der Daemon läuft dann mit den eingebauten Defaults, ohne jede Sperre und ohne die Benutzerkonfiguration.

Dazu kommen 13 niedrige Befunde, vor allem bei CLI-Bedienung, Watcher, Policy-Merge der Per-App-Bindungen und Migrationsdetails.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 7.5 | 29 von 31 Befunden aus Versuch 1 sind behoben; H1 im Kern (Restlücken neu M1, M2, M4), M10 teilweise. IPC hält in meinen Tests 400 offenen Verbindungen, 20 000-fach verschachteltem JSON, NUL-Bytes, Pipelining und exakten Größengrenzen stand. Neu: 4 mittlere Befunde, alle bestätigt (Trust-Reihenfolge, Laufzeit-Policy-Lücken, whkd-App-Semantik, Fail-open bei defekter Policy), und 13 niedrige (11 bestätigt, 2 vermutet). |
| Feature-Vollständigkeit | 20 % | 8.5 | Neu: komorebic-Kompatibilität (`start --whkd/--bar`, `enable-autostart`, `quickstart`, `static-config-schema`, `monitor-information`, `visible-windows`, `log -f`), Per-App-Hotkeys, Policy-`append`, UTF-16, Catppuccin-Themes, `layout_options.scrolling`, `remove_titlebar_applications`. Es fehlen: Base16-Themes, Per-Workspace-Overrides, `.pause_hook`, eine Umsetzung von `$wshell`-App-Shortcuts (z. B. auf `focus-app`). |
| Testqualität & Abdeckung | 15 % | 8.0 | 196 Tests (config 142, ipc 22, common 9, cli 23), davon 9 Proptests. Dazu die Regression-Suite aus Versuch 1, CLI-Integrationstests mit Exit-Codes und Windows-Pipe-Tests in der CI. Lücken: Trust-Reihenfolge ungetestet; kein vollständiger Test „jeder Befehl → Sperrschlüssel“; whkd-Fixtures schreiben Exe-Semantik fest (`WindowsTerminal : ignore`); ein flakiger Test (`instance::tests::second_acquire_fails`). |
| Performance / geringe Last | 10 % | 8.5 | Jede Notification wird einmal serialisiert und als `Arc<[u8]>` geteilt. Snapshots entstehen nur, solange Subscriber existieren. Der Lesepuffer ist auf 64 KiB begrenzt. `.exe`-Hotkeys laufen direkt statt über pwsh. Release-Messung (`review2_perf_large_configuration`, 1200 Regeln, davon 600 Regex): Migration 281 ms, Laden + Validierung 167 ms, Serialisierung 3,4 ms (89 KiB). Abzug: Seit dem N9-Fix wird jede Regel einzeln kompiliert, in der Migration zusätzlich schon bei der Konvertierung, und im WM ein weiteres Mal. In Versuch 1 lagen die Werte bei 4,8 ms bzw. 72 ms. Für übliche Konfigurationen ist das unkritisch, bei jedem Hot-Reload großer Regelsätze kostet es aber spürbar CPU. Nicht-`.exe`-Befehle aus whkd starten bei jedem Tastendruck eine neue pwsh. |
| Codequalität | 10 % | 8.5 | clippy `-D warnings` ist auf Linux und Windows sauber (alle Targets), rustdoc `-D warnings` auf beiden Targets ebenso, `fmt` sauber, `missing_docs` = 0. Der unsafe-Code trägt SAFETY-Kommentare und hat korrekte Puffer- und Freigabepfade. Der `Obj`-Tracker ersetzt die manuelle „handled“-Liste. Abzüge: Heuristiken wie `raw.contains("whkd")`, `strip_prefix(".pause")`, fragile Exe-Erkennung; `komorebi::monitors` mit `allow(too_many_lines)`. |
| Dokumentation | 10 % | 8.0 | Umfangreich und überwiegend genau: Mapping-Tabellen, Policy-ACL-Rezept, IPC mit Beispielen. Falsche Aussagen: README „neither in their file nor at runtime“ (M2), „also files that did not exist when Tessera started“ (N2), whkd-App-Namen (M3), `"data":null` im IPC-Beispiel. Eine eigene CLI-Referenz fehlt (nur README-Tabelle und `--help`). |

Gewichtet: 0.35·7.5 + 0.20·8.5 + 0.15·8.0 + 0.10·8.5 + 0.10·8.5 + 0.10·8.0 = 2.625 + 1.70 + 1.20 + 0.85 + 0.85 + 0.80 = **8.025 ≈ 8.0**

## Status der Befunde aus Versuch 1
| ID | Befund | Status | Beleg |
|---|---|---|---|
| H1 | Policy per Umgebungsvariable abschaltbar, Verzeichnis beschreibbar, Laufzeit-Umgehung, keine additiven Arrays | **weitgehend behoben**, Restbefunde M1, M2, M4 | `paths.rs:88-95` (Override nur in Debug-Builds), `paths.rs:135-143` (`SHGetKnownFolderPath`), `trust.rs:77-115` (Owner/DACL), `load.rs:427-461` (`[policy] append`), `policy.rs:16-57` + `daemon/src/manager.rs:908-911`. Tests: `review_policy_location_not_user_controlled`, `review_policy_files_writable_by_users_are_ignored`, `trust::tests::*`, `policy::tests::*`, `policy_arrays_can_be_appended`. |
| H2 | `display_index_preferences` mit Seriennummer | **behoben** | `komorebi.rs:538-547` (`monitor_match_for`); `display_preference_with_serial_number`, `review_display_preference_with_serial_number` |
| H3 | `layered` → erzwungenes `manage` | **behoben** | `komorebi.rs` `rule_lists`, `applications.rs:35`; `review_layered_applications_do_not_force_manage` |
| M1 | `float_rules` | **behoben** | `komorebi.rs` `rule_lists`; `review_float_rules_alias_is_migrated` |
| M2 | `floating` / `float` in applications.json | **behoben** | `applications.rs:27-32`; `review_applications_floating_key`, `review_applications_float_key_means_ignore` |
| M3 | Legacy-Matching | **behoben** | `rules.rs:25-46` (Regex `^(?:id)\|(?:id)$`); `review_legacy_*` |
| M4 | Unbekannte Monitor-/Workspace-/Bar-Schlüssel | **behoben** | `migrate/mod.rs:128-216` (`Obj` meldet jeden ungelesenen Schlüssel und falsche Typen); `review_unknown_workspace_and_monitor_keys_are_reported`, `review_bar_unknown_keys_are_reported`, `values_of_unexpected_types_are_reported` |
| M5 | Mehrzeiliges AHK / Bibliotheksaufrufe | **behoben** | `ahk.rs` `multi_line_body`, `library`-Regex; CLI-Warnung bei 0 Bindungen (`main.rs:578-590`); `review_ahk_multiline_hotkeys_are_reported`, `migrate_warns_when_a_hotkey_file_yields_nothing` |
| M6 | Nutzlose Fehlermeldung bei Befehls-Tippfehlern | **behoben** | `hotkey.rs:251-280` (eigenes `Deserialize`); `unknown_command_in_binding_has_helpful_message` |
| M7 | Server-Loop endet bei Fehlern | **behoben** | `server.rs:327-391` (`retry` mit Backoff, Ersatzinstanz vor Freigabe); `retry_backs_off_until_success`, `server_survives_misbehaving_clients`, Windows: `silent_connections_are_closed_and_the_server_keeps_serving` |
| M8 | Keine Timeouts, 16-MiB-Anfragen | **behoben** | `client.rs:127-163` (Overlapped I/O mit Timeout), `server.rs:262-279`, `lib.rs:44` (64 KiB); `client_requests_time_out`, `silent_and_idle_connections_are_closed`, `oversized_requests_get_an_error_response`, eigene: `review2_ipc_request_size_boundary` |
| M9 | Kein SQOS, keine Server-Prüfung | **behoben** (Rest-DoS durch Namensbesetzung, N13) | `client.rs:100-120`, `security.rs:177-196`, `lib.rs:272-279`; Windows-Test `pipe_name_contains_session_and_user` |
| M10 | Erhöhter Daemon nimmt `exec` von Medium-IL an | **teilweise** | IPC-Weg geschlossen (`daemon/src/manager.rs:886-900`, `Peer`). Der Dateiweg bleibt offen: Die vom Benutzer beschreibbare Konfiguration wird vom Watcher automatisch neu geladen, und die vom erhöhten Daemon gestartete Bar führt `custom`-Befehle aus. Dokumentiert in `configuration.md` („Running elevated“), siehe N13. |
| M11 | Bar still aktiviert | **behoben** | `migrate/mod.rs:271-329` (`reconcile_bar`); `review_builtin_bar_not_enabled_silently`, `builtin_bar_not_enabled_silently` |
| N1 | Ungültige Migration geschrieben, Exit 0 | **behoben** | `main.rs:507-617` (`cmd_migrate`); `migrate_refuses_to_write_an_invalid_configuration` |
| N2 | `--dry-run` mischt Streams | **behoben** | `migrate_dry_run_prints_only_toml` |
| N3 | applications.json-Erkennung | **behoben** | `migrate/mod.rs:398-408`, `main.rs:460-505`; `migrate_resolves_files_relative_to_komorebi_json` |
| N4 | Workspace-Regeln nach Umbenennung | **behoben** | `komorebi.rs` `PendingRules`; `review_workspace_rules_follow_renamed_workspace` |
| N5 | Custom-Layout-Namenskollision | **behoben** | `komorebi.rs` `resolve_custom`; `review_custom_layout_name_collision` |
| N6 | Bar-Alpha geht verloren | **behoben** | `review_bar_alpha_survives_background` |
| N7 | `#` in whkd-Befehlen | **behoben** | `whkd.rs:36-50`; `review_whkd_hash_inside_command` |
| N8 | Overflow in `offset()` | **behoben** | `komorebi.rs:38-46` (`saturating_sub`); `review_offset_overflow` |
| N9 | Nur erster Regelfehler | **behoben** | `validate.rs:187-197`; `rules_are_compiled` |
| N10 | Doppelte Modus-`enter`-Tasten | **behoben** | `validate.rs:262-276`; `review_duplicate_mode_enter_keys_are_detected` |
| N11 | Hotkey-Schreibweise Policy/Benutzer | **behoben** für einfache Bindungen; Rest bei Per-App-Bindungen (neu N1) | `load.rs:248-280`; `policy_and_user_hotkey_spelling` |
| N12 | Watcher übersieht spätere Verzeichnisse | **behoben** im Watcher; der Daemon übergibt fehlende Maschinendateien aber gar nicht (neu N2) | `watch.rs:37-146`; `files_in_directories_created_later_are_noticed` |
| N13 | CLI-UX / komorebic-Kompatibilität | **behoben**; neue Kleinigkeiten N6–N9 | `main.rs` (Exit 2 bei `UsageError`, Hinweis auf `tesserac commands`, Kompatibilitätsbefehle); `unknown_commands_are_usage_errors`, `komorebic_process_commands_are_accepted` |
| N14 | HRESULT-Mapping, Konsolenfenster, pwsh pro Tastendruck | **behoben** | `security.rs:42-48`, `lib.rs:293-296`; `process.rs:59-101` (`CREATE_NO_WINDOW`); `whkd.rs:58-67` (direkter Aufruf von `.exe`) |
| N15 | Zeitformate, Theme, Monitorreihenfolge, Paddings | **behoben** (Base16 wird weiterhin nur gemeldet) | `migrate/theme.rs`, `komorebi.rs` `paddings`; `review_theme_is_converted_or_reported`, `missing_paddings_keep_komorebi_defaults` |
| N16 | Notification pro Subscriber serialisiert, 16-MiB-Puffer | **behoben** | `server.rs:106-197` (`Fanout`); `notifications_are_serialized_once_and_only_subscribed_while_needed` |
| N17 | README, Doku, tote Links, `missing_docs`, UTF-16 | **behoben** (Ungenauigkeiten siehe N12 unten) | README, `docs/*.md`; Linkprüfung: 0 tote Links; `#![warn(missing_docs)]` + clippy `-D warnings`; `utf16_files_are_decoded` |

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `9378d26`. Diff gegen `15ebfec` (Versuch 1 nennt keinen Commit): 45 Dateien, +9538/−889 Zeilen in den Phase-2-Crates und Docs.
- **Bestehende Tests:** `cargo test -p tessera-config -p tessera-ipc -p tessera-common -p tessera-cli` → **196 passed**. Im ersten von vier Läufen schlug einmal `instance::tests::second_acquire_fails` fehl (siehe N11), die drei Wiederholungen waren grün.
- **Clippy:**
  - `cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` → **Exit 0**.
  - `cargo clippy --workspace --all-targets -- -D warnings` (Linux) → **Exit 0**.
- **Format und Doku:**
  - `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p tessera-config -p tessera-ipc -p tessera-common -p tessera-cli` → **Exit 0**, ebenso mit `--target x86_64-pc-windows-msvc`.
  - `cargo fmt --all --check` → sauber.
- **Property-Tests in Release:** `PROPTEST_CASES=5000` für die 9 Proptests von `tessera-config` (Roundtrip, Validierung, Parser, Hotkeys, Migration) → alle bestanden.
- **Eigene Tests:** `review-tests/phase-2-attempt-2.rs`, für den Lauf temporär als `[[test]]` an `tessera-cli` gehängt (mit `tokio`, `proptest`, `toml`, `tessera-daemon` als Dev-Dependencies; danach zurückgesetzt). Ergebnis: **31 Tests, 16 `review2_finding_*` schlagen erwartungsgemäß fehl, 13 Regressionstests bestehen, 2 ignoriert** (Server-Hilfsprozess, Performance).
  - Fehlschlagend: `..._untrusted_policy_with_invalid_utf8_breaks_loading`, `..._untrusted_policy_directory_breaks_loading`, `..._untrusted_oversized_policy_breaks_loading`, `..._runtime_commands_bypass_locked_settings`, `..._broken_policy_fails_open_at_startup`, `..._user_overrides_policy_app_binding`, `..._missing_machine_files_are_not_watched`, `..._watcher_misses_symlinked_config`, `..._duplicate_app_entries_are_not_reported`, `..._whkd_app_names_are_not_executables`, `..._whkd_pause_hook_is_misparsed`, `..._whkd_wshell_shortcuts_lose_their_session`, `..._cli_panics_on_broken_pipe`, `..._log_follow_reprints_other_logs`, `..._check_with_missing_explicit_file_succeeds`, `..._subcommand_typos_suggest_wm_commands`.
  - Bestehend:
    - IPC über Unix-Sockets: 400 stille Verbindungen, 20 000-fach verschachteltes JSON, NUL-Bytes, 50 Anfragen per Pipelining, exakte 64-KiB-Grenze.
    - CLI gegen einen echten Server in einem Hilfsprozess: Anführungszeichen und Backslashes kommen unverändert an, Exit 1 bei Daemon-Fehler.
    - Exit-Codes 2 und 3.
    - Proptest „CLI-Text → Befehl → Text → Befehl“ mit 2000 Fällen.
    - Realistische Eingaben (komorebis Beispieldateien nachgebildet, nicht wörtlich aus dem komorebi-Repository übernommen): Beispiel-whkdrc (47 Bindungen, nichts übersprungen), AHK-v2-Beispiel (34 Bindungen, `!+_` gemeldet), eine Power-User-komorebi.json (Seriennummer und Geräte-ID, Workspace-Regeln, Composite-Regeln, Scrolling, Animation, Catppuccin) → gültige Konfiguration, verlustfreier Roundtrip, kein unberichteter Schlüssel.
- **Performance** (Release, `--ignored review2_perf_large_configuration`): 600 Anwendungen mit 1200 Regeln (600 Regex) plus 47 Hotkeys. Migration 281 ms, Serialisierung 3,4 ms, Laden + Validierung 167 ms, Validierung allein 172 ms. Im Debug-Build sind es 3,0 s bzw. 2,7 s.
- **Quellenvergleich whkd:** `README.md`, `src/main.rs`, `parser/src/lib.rs` von LGUG2Z/whkd sowie `src/win/platform_api.rs` von active-win-pos-rs, per raw.githubusercontent.com gelesen.
- **Manuelle CLI-Läufe** im Sandbox-Verzeichnis: `commands | head`, `schema | head -c 10` (Panik, Exit 101), Tippfehler, `check --config <fehlt>`, Exit-Codes bei nicht laufendem Daemon.
- **Linkprüfung:** Ein Skript prüft alle relativen Links und Anker in README und `docs/*.md` → 0 Fehler. Alle `docs/*.md`-Verweise im Code der vier Crates existieren.
- **Windows-Code** gelesen: `security.rs`, `client.rs` (Overlapped I/O), `server.rs` (imp), `trust.rs` (imp), `paths.rs` (imp), `display.rs`, `autostart.rs`, `process.rs`, außerdem `daemon/src/manager.rs` (Policy-Durchsetzung, `authorize`, `load_config`, Watcher-Liste).
- **Aufräumen:** `crates/cli/Cargo.toml` und `Cargo.lock` sind zurückgesetzt. Produktcode ist unverändert. Neu sind nur `review-tests/phase-2-attempt-2.rs` und dieser Bericht. Temporäre Verzeichnisse lagen unter `/tmp/rv2-*` bzw. im Scratchpad. Target-Verzeichnis: `/tmp/review-p2v2-target`.

## Stärken
- **Policy-Modell:** Pfad über die Shell, Debug-only-Override, ACL-Auswertung als reine Funktion mit guten Tests (vererbt/inherit-only, Deny, NULL-DACL, unlesbare ACEs, `FILE_EXECUTE` vs. `FILE_DELETE_CHILD`), präzise Warnung mit Doku-Anker, ein korrektes `icacls`-Rezept in der Doku. `[policy] append` mit Warnungen für unsinnige Einträge.
- **Migration:** Der `Obj`-Tracker macht „nichts geht still verloren“ strukturell wahr; auch falsche Werttypen werden gemeldet. Die Regeln entsprechen komorebis Semantik (Legacy, Composite, alte Array-Form), dazu Bar-/Offset-Abgleich, Seriennummer-Erkennung, Workspace-Regeln nach Umbenennung, UTF-16-Eingaben. Die komorebi- und AHK-Beispiele laufen ohne Verlust durch.
- **IPC:** saubere Trennung von Transport und Verbindungslogik, Timeouts auf beiden Seiten, Fehlerantwort statt Abbruch, Fanout mit einmaliger Serialisierung und `lagged`-Meldung, Wiederverbindung des Clients nach Idle oder Fehler (keine späten Antworten), Peer-Identität für den Handler. Der Windows-Client mit Overlapped I/O wartet nach `CancelIoEx` korrekt auf die Fertigstellung.
- **CLI:** klare Exit-Codes (0/1/2/3), Statusausgaben auf stderr, `migrate` validiert gegen die echten Maschinendateien und schreibt nichts Ungültiges, komorebic-Kompatibilität.
- **Qualität:** clippy, rustdoc und fmt sind auf zwei Targets sauber, `missing_docs` = 0, gute Fehlermeldungen mit Zeilennummern und Tippfehlervorschlägen.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**M1 – Nicht vertrauenswürdige Maschinendateien werden gelesen, bevor sie geprüft werden: lokaler DoS gegen alle Benutzer**
- Fundstelle: `crates/config/src/load.rs:363` (`read_file(path)?` vor `trust::verify_machine_file` in Zeile 365), `load.rs:196-210`. **BESTÄTIGT** (`review2_finding_untrusted_policy_with_invalid_utf8_breaks_loading`, `review2_finding_untrusted_policy_directory_breaks_loading`, `review2_finding_untrusted_oversized_policy_breaks_loading`).
- Szenario: Das MSI (`packaging/wix/Tessera.wxs`) legt `C:\ProgramData\Tessera` nicht an; das geschützte Anlegen ist ein manueller Admin-Schritt (`configuration.md`). Unter `C:\ProgramData` darf laut derselben Doku jeder Benutzer Ordner anlegen. Ein beliebiger lokaler Benutzer legt das Verzeichnis an und darin eine `policy.toml` mit ungültigem UTF-8, eine Datei über 4 MiB oder ein *Verzeichnis* namens `policy.toml`. Die Datei wäre wegen des falschen Owners ignoriert worden. Lesen bzw. Dekodieren schlägt aber vorher fehl, und `load` bricht für **jeden** Benutzer der Maschine ab. `tesserac check` meldet einen Fehler. Der Daemon fällt auf die eingebauten Defaults zurück und verwirft die Benutzerkonfiguration (siehe M4). Auf Terminalservern ist das ein benutzerübergreifender Angriff.
- Fix: Erst prüfen, dann lesen. Jeder Fehler bei einer nicht vertrauenswürdigen oder unlesbaren Maschinendatei wird zur Warnung „ignoriert“. Zusätzlich sollte der Installer `%ProgramData%\Tessera` mit der dokumentierten ACL anlegen.

**M2 – Laufzeitbefehle umgehen gesperrte Policy-Schlüssel**
- Fundstelle: `crates/config/src/policy.rs:16-38` (`settings_changed_by`), Durchsetzung in `daemon/src/manager.rs:908-911`. **BESTÄTIGT** (`review2_finding_runtime_commands_bypass_locked_settings`).
- Szenario: Nicht abgelehnt werden:
  - `named-workspace-container-padding` / `named-workspace-padding`: dieselben Workspace-Werte wie die abgelehnten `container-padding` / `workspace-padding`;
  - `global-work-area-offset`, `monitor-work-area-offset`;
  - `toggle-float-override` (`general.float_override`);
  - `float-rule`/`manage-rule`/`workspace-rule`/`named-workspace-rule` bei gesperrten `rules`: Spätere Regeln gewinnen außer bei `ignore`, Pflicht-Floats und -Workspaces lassen sich also überschreiben;
  - `toggle-title-bars` (schaltet `titlebar = false`-Regeln ab);
  - `named-workspace-tiling`.
- Das README verspricht „a policy whose settings users cannot change — neither in their file nor at runtime“. Die Tabelle in `configuration.md#locked-keys` ist ehrlich, aber unvollständig.
- Fix: Die Zuordnung Befehl → Schlüssel vollständig machen und mit einem Test absichern, der **jede** Variante von `Command` aufzählt (`match` ohne `_`-Arm, damit neue Befehle nicht durchrutschen).

**M3 – whkd-Anwendungsblöcke: Namen sind FileDescriptions, Tessera vergleicht mit Exe-Namen**
- Fundstelle: `crates/config/src/migrate/whkd.rs:137-187` (`app_block` übernimmt den Namen unverändert), Abgleich `crates/config/src/hotkey.rs:382-416` (`same_exe`). **BESTÄTIGT** (`review2_finding_whkd_app_names_are_not_executables`).
- Beleg: whkd vergleicht `active_win_pos_rs::get_active_window().app_name == proc` (whkd `src/main.rs`). Unter Windows ist `app_name` die *FileDescription* der Exe und nur ersatzweise der Dateistamm (active-win-pos-rs `get_process_name`). Der whkd-Parser erlaubt nur Bezeichner mit Leerzeichen (`text::ident().repeated()`), also keine `.exe`-Namen.
- Szenario: Das README-Beispiel von whkd `alt + q [ Default : komorebic close / Google Chrome : Ignore ]` wird zu `apps = { "Google Chrome" = "pass" }`. Das passt nie auf `chrome.exe`, also **schließt Alt+Q das Chrome-Fenster**, statt ignoriert zu werden. Ebenso betroffen sind „Windows Terminal“ (`WindowsTerminal.exe`), „Visual Studio Code“ (`Code.exe`), „Microsoft Edge“ (`msedge.exe`) usw. Der Bericht meldet „migrated“, und `migration.md`/`configuration.md` erwähnen den Unterschied nicht. Die eigenen Tests (`migrate/tests.rs:83-90`, `WindowsTerminal : ignore`) schreiben die Exe-Semantik fest.
- Fix: Tessera sollte zusätzlich auf die FileDescription matchen (z. B. `apps` mit `description = ...` oder ein Fallback). Mindestens müssen Namen, die keinen `.exe`-Namen darstellen oder Leerzeichen enthalten, im Bericht als „approximated, bitte Exe-Namen eintragen“ markiert und dokumentiert werden.

**M4 – Defekte oder neuere Policy: Fail-open beim Start und Verlust der Benutzerkonfiguration**
- Fundstelle: `crates/daemon/src/manager.rs:104-127` (`load_config`: Fallback `load_from(...)`, scheitert erneut, dann `Config::default()` mit leeren `locked_keys`). Der Code liegt im Daemon, betrifft aber direkt den Policy-Vertrag aus Phase 2. **BESTÄTIGT** (`review2_finding_broken_policy_fails_open_at_startup`: `resize_delta` = Default, `locked_keys` = `[]`).
- Szenario: Ein Admin verteilt eine `policy.toml` mit einem Tippfehler. Oder, in Unternehmen häufig, eine Policy mit einem Schlüssel, den erst eine neuere Tessera-Version kennt (`deny_unknown_fields`), auf Maschinen mit der alten Version. Tessera startet dann mit den eingebauten Defaults: **keine einzige Sperre** und **keine Benutzereinstellung**. Gesperrte Einstellungen sind zur Laufzeit frei änderbar. Zusammen mit M1 kann das jeder lokale Benutzer auslösen.
- Fix: Bei einer fehlerhaften Policy entweder fail-closed (Fehler anzeigen und nur die eingebauten Defaults *plus* „alles gesperrt“, oder den Start verweigern) oder die gültigen Teile anwenden. Unbekannte Schlüssel in Maschinendateien sollten Warnungen sein, nicht Fehler (Vorwärtskompatibilität). Die Benutzerdatei nicht verwerfen, nur weil die Policy defekt ist.

### Niedrig

**N1 – Per-App-Bindungen der Policy lassen sich über andere Schreibweisen aushebeln**
- Fundstelle: `load.rs:248-280` (nur die Tastenschlüssel werden kanonisiert, nicht die `apps`-Schlüssel), `load.rs:295-330` (Tabellen werden schlüsselweise gemischt), `hotkey.rs:408` (die erste passende `apps`-Zeile in BTreeMap-Reihenfolge gewinnt). **BESTÄTIGT** (`review2_finding_user_overrides_policy_app_binding`: Policy `"kiosk.exe" = "pass"`, Benutzer `"Kiosk" = "close"` → `Run([Close])`).
- Zusätzlich ergänzt der Benutzer ein fehlendes `default` einer Policy-Bindung. Gesperrte Schlüssel wie `hotkeys.bindings.alt+q.apps.kiosk.exe` sind als Punktpfad mehrdeutig.
- Fix: Eine Per-App-Bindung als Einheit ersetzen; `apps`-Schlüssel kanonisieren (klein, ohne `.exe`).

**N2 – Maschinendateien, die beim Start fehlen, werden nicht beobachtet**
- Fundstelle: `daemon/src/manager.rs:193-196`, `985-995` (beobachtet werden nur `loaded.files` und die Benutzerdatei); `load.rs:409-461` (`files` enthält nur gelesene Dateien). **BESTÄTIGT** (`review2_finding_missing_machine_files_are_not_watched`).
- Szenario: Eine später verteilte Policy gilt erst nach Neustart oder Abmeldung. `configuration.md:13-15` sagt das Gegenteil („also files that did not exist when Tessera started“). Ebenso wird eine wegen falscher ACL ignorierte Policy nach Korrektur der ACL nicht neu geladen.
- Fix: Immer `Sources` (alle drei Pfade) beobachten.

**N3 – Doppelte Anwendungseinträge einer Bindung werden nicht gemeldet**
- Fundstelle: `validate.rs:243-302` (keine Prüfung von `apps`), `hotkey.rs:382-389`, `408`. **BESTÄTIGT** (`review2_finding_duplicate_app_entries_are_not_reported`: `"Code"` und `"code.exe"` → keine Diagnose; es gilt der alphabetisch erste Eintrag).

**N4 – `.pause_hook` wird als `.pause` mit Tasten `_hook …` gelesen**
- Fundstelle: `migrate/whkd.rs:210` (`strip_prefix(".pause")`). **BESTÄTIGT** (`review2_finding_whkd_pause_hook_is_misparsed`).
- Der Bericht enthält die falsche Aussage „'.pause _hook echo …' suspended whkd's hotkeys“ und einen „invalid hotkey“-Eintrag statt „Direktive nicht unterstützt“. `.pause_hook` steht im README-Beispiel von whkd.

**N5 – whkds persistente Shell geht verloren (`$wshell`-App-Shortcuts)**
- Fundstelle: `migrate/whkd.rs:24-31`, `69-89`. Die Konvertierung ist **BESTÄTIGT** (`review2_finding_whkd_wshell_shortcuts_lose_their_session`), die Wirkung in pwsh **VERMUTET** (pwsh nicht verfügbar).
- Szenario: whkd schreibt alle Befehle in *eine* Shell-Sitzung, in der `$wshell = New-Object -ComObject wscript.shell` gesetzt ist. komorebis Beispiel-whkdrc dokumentiert `alt + f : if ($wshell.AppActivate('Firefox') -eq $False) { start firefox }`. Tessera startet pro Druck eine frische pwsh ohne `$wshell`, und der Bericht sagt „migrated“.
- Fix: `$wshell` im erzeugten Befehl definieren, solche Zeilen auf `focus-app` abbilden oder sie im Bericht als „approximated“ markieren.

**N6 – `tesserac` panikt bei geschlossener Ausgabe-Pipe**
- Fundstelle: alle `println!`/`print!` in `crates/cli/src/main.rs` (z. B. `734`), `log.rs:79`. **BESTÄTIGT** (`review2_finding_cli_panics_on_broken_pipe`; manuell `tesserac schema | head -c 10` → „failed printing to stdout: Broken pipe“, Exit 101).
- Betrifft typische Skripte wie `tesserac subscribe | Select-Object -First 1` oder `… | head`. Exit 101 ist nicht dokumentiert.

**N7 – `tesserac log -f` druckt fremde Logdateien wiederholt komplett**
- Fundstelle: `crates/cli/src/log.rs:17-24`, `46-51`. **BESTÄTIGT** (`review2_finding_log_follow_reprints_other_logs`: Die Ausgabe enthält „daemon-old“ zweimal, dazwischen das Bar-Log).
- Daemon, Bar und FX schreiben `tessera.*.log`, `tessera-bar.*.log` und `tessera-fx.*.log` in dasselbe Verzeichnis. „Neueste Datei nach mtime“ springt bei jedem Schreibvorgang eines anderen Prozesses um und beginnt bei Offset 0. Auch `log -n` zeigt das Log des zuletzt schreibenden Prozesses, das muss nicht das des Daemons sein.
- Fix: Präfix `tessera.` filtern (bzw. `--app`) und Offsets pro Datei merken.

**N8 – `tesserac check --config <nicht vorhanden>` meldet „valid“ mit Exit 0**
- Fundstelle: `main.rs:381-401`. **BESTÄTIGT** (`review2_finding_check_with_missing_explicit_file_succeeds`).
- Ein Tippfehler im explizit angegebenen Pfad wird zu „note: … does not exist; the defaults are used / configuration is valid“. Dasselbe passiert vermutlich bei `start --config`.

**N9 – Tippfehler in CLI-Unterbefehlen werden gegen WM-Befehle geprüft**
- Fundstelle: `main.rs` `parse_command`/`run_external`. **BESTÄTIGT** (`review2_finding_subcommand_typos_suggest_wm_commands`: `tesserac chek` → „did you mean 'exec'?“; `migrte` ohne Vorschlag).

**N10 – Watcher bemerkt keine Änderungen an einer verlinkten Konfiguration**
- Fundstelle: `watch.rs:37-46`, `166-178` (beobachtet wird das Verzeichnis des Link-Pfads). Unter Linux **BESTÄTIGT** (`review2_finding_watcher_misses_symlinked_config`: 0 Reloads), unter Windows **VERMUTET**.
- Betrifft Dotfile-Manager, die `tessera.toml` verlinken. Fix: zusätzlich das Verzeichnis des aufgelösten Ziels beobachten.

**N11 – Flakiger Test, Test nutzt echtes Datenverzeichnis**
- Fundstelle: `crates/common/src/instance.rs:53-60`. Fehlschlag in 1 von 4 Läufen **beobachtet**; Ursache **VERMUTET**: Der parallel laufende Test `exec_starts_programs` forkt, und das Kind hält den `flock` kurz zwischen fork und exec.
- Der Test schreibt nach `~/.local/share/tessera/locks` und räumt nicht auf (über 17 verwaiste `tessera-test-*.lock` auf dieser Maschine).
- Fix: `TESSERA_DATA_HOME` auf ein Temp-Verzeichnis setzen, aufräumen, nicht parallel zu Prozessstarts laufen.

**N12 – Dokumentation: einzelne falsche Aussagen**
- Die ersten drei Punkte sind **BESTÄTIGT** durch die Tests zu M2, N2 und M3; der vierte ist **VERMUTET** (Codelesen):
  - README „neither in their file nor at runtime“ (M2);
  - `configuration.md:13-15` (N2);
  - `configuration.md` „Application specific bindings“ und `migration.md` Zeile „application specific blocks“: kein Hinweis auf whkds FileDescription-Semantik (M3);
  - `ipc.md` zeigt `"data":null`, der Server lässt `data` aber weg (`lib.rs:179`, `skip_serializing_if`).
- Eine eigene CLI-Referenz (alle Unterbefehle mit Optionen, Exit-Codes) fehlt; es gibt nur die README-Tabelle und `--help`.

**N13 – Restrisiken der Windows-Sicherheit (VERMUTET, Codeanalyse)**
- *Erhöhter Betrieb:* Die vom Benutzer beschreibbare `tessera.toml` wird vom Watcher automatisch neu geladen. Die vom erhöhten Daemon per `spawn_companion` gestartete Bar erbt dessen Token und führt `[bar.widgets.*] command` periodisch aus (`bar/src/platform/command.rs:144`). Ein nicht erhöhter Prozess erreicht so ohne Benutzerinteraktion Codeausführung mit hoher Integrität. Die Ablehnung von `reload-configuration` (`manager.rs:886-900`) schützt deshalb nicht. Teilweise dokumentiert („protect it like the machine files“).
- *Pipe-Namen* sind vorhersagbar (`tessera-wm-<Session>-<SID>`). Ein anderer Benutzer kann den Namen zuerst belegen. Clients lehnen ihn dann zwar ab (`security.rs:177-196`), aber der Daemon startet wegen `first_pipe_instance` nicht (DoS).
- *Client-Timeout-Race:* Hat ein `ReadFile` zwischen Timeout und `CancelIoEx` doch Daten geliefert, verwirft `overlapped()` sie (`client.rs:143-157`). Für Anfragen ist das harmlos (Neuverbindung). Es widerspricht aber der Zusicherung von `Subscription::set_timeout`, die Zeile werde fortgesetzt.

## Was für eine höhere Note nötig wäre
1. **M1–M4 beheben:**
   - Maschinendateien erst prüfen, dann lesen; jeder Fehler bei unsicheren Dateien wird zur Warnung. Der Installer legt `%ProgramData%\Tessera` geschützt an.
   - Die Laufzeit-Sperrliste vollständig machen, mit einem erschöpfenden `match` über `Command` und einem Test je Variante.
   - whkd-App-Namen korrekt behandeln (FileDescription-Matching oder klare Meldung) und dokumentieren.
   - Eine defekte Policy fail-closed oder teilweise anwenden; unbekannte Schlüssel in Maschinendateien als Warnung; die Benutzerkonfiguration nicht verwerfen.
2. **Policy-Merge der Per-App-Bindungen** (N1) und **Watcher-Liste** (N2) korrigieren, `apps`-Duplikate validieren (N3).
3. **Migrationsdetails:** `.pause_hook` (N4), `$wshell`/persistente Shell (N5), `!+_` → `alt+shift+minus`.
4. **CLI:** Broken Pipe still beenden (N6), `log -f` nur für das Daemon-Log (N7), fehlende explizite Datei als Fehler (N8), Unterbefehle in die Tippfehlervorschläge aufnehmen (N9).
5. **Tests:** den flakigen Instanz-Test isolieren (N11) und Tests für Trust-Reihenfolge, Laufzeitsperren aller Befehle und whkd-Semantik ergänzen.
6. **Doku** korrigieren (N12) und eine CLI-Referenz ergänzen.

## Begründung der Note
Die Arbeit zwischen den Versuchen ist beeindruckend: 29 von 31 Befunden aus Versuch 1 sind vollständig behoben, die übrigen zwei (H1, M10) im Kern bzw. zum Teil. Alle Korrekturen sind mit Tests belegt, die Doku wurde von null auf ein sehr gutes Niveau gebracht, und Codequalität sowie Lints sind auf zwei Plattformen einwandfrei. Meine Robustheitstests für IPC und Migration mit realistischen komorebi-, whkd- und AHK-Dateien liefen fehlerfrei. Deshalb steigt die Note deutlich, von 6.7 auf 8.0.

Zu 8.5 reicht es nicht: Die Schwelle verlangt „keine bekannten Kritisch/Hoch/Mittel-Bugs“, und ich habe vier mittlere Befunde mit fehlschlagenden Tests belegt. Drei davon betreffen genau das Enterprise-Versprechen der Policy:
- Ein beliebiger lokaler Benutzer kann über M1 die Konfiguration aller anderen Benutzer lahmlegen.
- Neun Laufzeitbefehle umgehen Sperren (M2), obwohl das README das Gegenteil verspricht.
- Eine defekte oder versionsfremde Policy führt zu Fail-open und dem Verlust der Benutzerkonfiguration (M4).

Der vierte (M3) trifft den zweiten Schwerpunkt, die verlustfreie Migration: Das offizielle whkd-Beispiel wird still in falsches Verhalten übersetzt. Dazu kommen elf bestätigte niedrige Befunde in CLI, Watcher, Policy-Merge und Migration.

Niedriger als 8.0 ist nicht gerechtfertigt: Es gibt keinen kritischen oder hohen Befund. Die mittleren Befunde sind lokal begrenzt und mit kleinen Änderungen behebbar. Die Kernfunktionen (Laden, Validieren, Migrieren, IPC) sind robust und gut getestet. Rechnerisch ergibt sich **8.025 ≈ 8.0**.
